//! Pure CPU-side live-Vulkan temporal stability, motion continuity & LOD sweep auditor (`S6-7`).
//!
//! 100% domain-agnostic (humans, vehicles, foliage, architecture). Consumes multi-frame GPU
//! readbacks (`pbr_rgba`, `draw_ids`, reversed-Z `depth`, camera matrices, and `lod_histogram`)
//! and evaluates:
//! 1. [`audit_temporal_orbit`]: reversed-Z reprojection consistency, shadow crawl, and 3-frame
//!    temporal + 3x3 spatial firefly impulses.
//! 2. [`audit_temporal_motion`]: static-surface stability, per-`draw_id` 2D silhouette continuity,
//!    and 3D posed-vertex jerk / teleport detection via [`evaluate_temporal_positions`].
//! 3. [`audit_temporal_lod_sweep`]: ground-truth `lod_histogram` uniqueness (never passes 1-LOD
//!    recipes silently), silhouette IoU drop, and overlapping luma pop across LOD steps.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, SubmeshIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::surface_continuity::unproject_reversed_z;
use crate::passes::temporal_sight::evaluate_temporal_positions;

/// Default near clip plane in metres (matches `specula::sight::NEAR`).
pub const DEFAULT_NEAR_M: f32 = 0.05;
/// Default orthographic far plane in metres (matches `specula::sight::ORTHO_FAR`).
pub const ORTHO_FAR_M: f32 = 10_000.0;

/// One captured Vulkan frame handed to the temporal worker auditor.
#[derive(Clone, Debug)]
pub struct TemporalFrameInput {
    pub time_s: f64, pub width: u32, pub height: u32, pub pbr_rgba: Vec<u8>, pub draw_ids: Vec<u32>,
    pub depth: Vec<f32>, pub view_proj: [[f32; 4]; 4], pub inv_view_proj: [[f32; 4]; 4],
    pub near_m: f32, pub ortho_far_m: Option<f32>, pub lod_histogram: [u32; 4],
}

/// Thresholds for [`audit_temporal_orbit`].
#[derive(Clone, Debug)]
pub struct TemporalOrbitConfig {
    pub depth_tol_m: f32, pub max_mean_reproj_luma_err: f32, pub max_p99_reproj_luma_err: f32,
    pub max_shadow_crawl_score: f32, pub firefly_luma_jump: f32, pub max_firefly_px: u32,
}
impl Default for TemporalOrbitConfig {
    fn default() -> Self {
        Self { depth_tol_m: 0.02, max_mean_reproj_luma_err: 0.06, max_p99_reproj_luma_err: 0.20, max_shadow_crawl_score: 0.08, firefly_luma_jump: 0.22, max_firefly_px: 2 }
    }
}

/// Quantitative report returned by [`audit_temporal_orbit`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemporalOrbitReport {
    pub frame_count: usize, pub matched_samples: u64, pub mean_reproj_luma_err: f32,
    pub p99_reproj_luma_err: f32, pub shadow_crawl_score: f32, pub firefly_px: u32,
    pub passed: bool, pub failures: Vec<String>,
}
impl TemporalOrbitReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("frame_count", Json::from(self.frame_count)), ("matched_samples", Json::from(self.matched_samples)), ("mean_reproj_luma_err", Json::from(rn(self.mean_reproj_luma_err, 1e4))), ("p99_reproj_luma_err", Json::from(rn(self.p99_reproj_luma_err, 1e4))), ("shadow_crawl_score", Json::from(rn(self.shadow_crawl_score, 1e4))), ("firefly_px", Json::from(self.firefly_px)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Thresholds for [`audit_temporal_motion`].
#[derive(Clone, Debug)]
pub struct TemporalMotionConfig {
    pub static_depth_tol_m: f32, pub max_static_luma_drift: f32, pub firefly_luma_jump: f32,
    pub max_static_firefly_px: u32, pub max_centroid_accel_px: f32, pub max_area_jump_ratio: f32,
    pub max_vertex_jerk_m: f32, pub max_teleport_count: u32,
}
impl Default for TemporalMotionConfig {
    fn default() -> Self {
        Self { static_depth_tol_m: 0.001, max_static_luma_drift: 0.04, firefly_luma_jump: 0.22, max_static_firefly_px: 2, max_centroid_accel_px: 12.0, max_area_jump_ratio: 0.35, max_vertex_jerk_m: 0.08, max_teleport_count: 0 }
    }
}

/// Quantitative report returned by [`audit_temporal_motion`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemporalMotionReport {
    pub frame_count: usize, pub static_sample_count: u64, pub static_luma_drift: f32,
    pub static_firefly_px: u32, pub max_centroid_accel_px: f32, pub max_area_jump_ratio: f32,
    pub max_vertex_jerk_m: f32, pub teleport_count: u32, pub passed: bool, pub failures: Vec<String>,
}
impl TemporalMotionReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("frame_count", Json::from(self.frame_count)), ("static_sample_count", Json::from(self.static_sample_count)), ("static_luma_drift", Json::from(rn(self.static_luma_drift, 1e4))), ("static_firefly_px", Json::from(self.static_firefly_px)), ("max_centroid_accel_px", Json::from(rn(self.max_centroid_accel_px, 1e3))), ("max_area_jump_ratio", Json::from(rn(self.max_area_jump_ratio, 1e4))), ("max_vertex_jerk_m", Json::from(rn(self.max_vertex_jerk_m, 1e4))), ("teleport_count", Json::from(self.teleport_count)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Thresholds for [`audit_temporal_lod_sweep`].
#[derive(Clone, Debug)]
pub struct TemporalLodConfig {
    pub min_unique_lods: u32, pub fail_on_single_lod: bool, pub max_silhouette_iou_drop: f32, pub max_luma_pop: f32,
}
impl Default for TemporalLodConfig {
    fn default() -> Self { Self { min_unique_lods: 2, fail_on_single_lod: true, max_silhouette_iou_drop: 0.12, max_luma_pop: 0.08 } }
}

/// Per-LOD step metrics relative to LOD 0 (`frames[0]`).
#[derive(Clone, Debug, PartialEq)]
pub struct LodStepMetric {
    pub frame_idx: usize, pub lod_histogram: [u32; 4], pub dominant_lod: Option<u8>,
    pub overlap_px: u64, pub silhouette_iou: f32, pub silhouette_iou_drop: f32, pub luma_pop: f32,
}
impl LodStepMetric {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("frame_idx", Json::from(self.frame_idx)), ("lod_histogram", Json::arr(self.lod_histogram.map(Json::from))), ("overlap_px", Json::from(self.overlap_px)), ("silhouette_iou", Json::from(rn(self.silhouette_iou, 1e4))), ("silhouette_iou_drop", Json::from(rn(self.silhouette_iou_drop, 1e4))), ("luma_pop", Json::from(rn(self.luma_pop, 1e4)))]);
        if let Some(d) = self.dominant_lod { o.set("dominant_lod", Json::from(u64::from(d))); }
        o
    }
}

/// Quantitative report returned by [`audit_temporal_lod_sweep`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemporalLodReport {
    pub frame_count: usize, pub unique_lods_rendered: u32, pub combined_lod_histogram: [u32; 4],
    pub max_silhouette_iou_drop: f32, pub max_luma_pop: f32, pub steps: Vec<LodStepMetric>,
    pub warnings: Vec<String>, pub failures: Vec<String>, pub passed: bool,
}
impl TemporalLodReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("frame_count", Json::from(self.frame_count)), ("unique_lods_rendered", Json::from(self.unique_lods_rendered)), ("combined_lod_histogram", Json::arr(self.combined_lod_histogram.map(Json::from))), ("max_silhouette_iou_drop", Json::from(rn(self.max_silhouette_iou_drop, 1e4))), ("max_luma_pop", Json::from(rn(self.max_luma_pop, 1e4))), ("steps", Json::arr(self.steps.iter().map(LodStepMetric::to_json))), ("warnings", jstrs(&self.warnings)), ("failures", jstrs(&self.failures)), ("passed", Json::from(self.passed))])
    }
}

/// Converts Vulkan reversed-Z depth `(0, 1]` to linear view-space depth in metres.
pub fn linear_depth_m(depth: f32, near_m: f32, ortho_far_m: Option<f32>) -> Option<f32> {
    if !depth.is_finite() || depth <= 1e-6 || depth > 1.0 || !near_m.is_finite() || near_m <= 0.0 { return None; }
    let z = match ortho_far_m {
        Some(far) if far.is_finite() && far > near_m => near_m + (1.0 - depth) * (far - near_m),
        Some(_) => return None,
        None => near_m / depth,
    };
    (z.is_finite() && z > 0.0).then_some(z)
}

/// Audits multi-frame static-scene camera orbits via reversed-Z reprojection and 3-frame fireflies.
pub fn audit_temporal_orbit(frames: &[TemporalFrameInput], cfg: &TemporalOrbitConfig) -> TemporalOrbitReport {
    if frames.len() < 2 { return TemporalOrbitReport { frame_count: frames.len(), failures: vec!["fewer_than_two_frames".into()], ..Default::default() }; }
    if frames.iter().any(|f| !frame_valid(f)) { return TemporalOrbitReport { frame_count: frames.len(), failures: vec!["invalid_frame_buffers".into()], ..Default::default() }; }

    let (mut all_errs, mut err_sum, mut matched, mut crawl_max) = (Vec::new(), 0.0f64, 0u64, 0.0f32);
    for k in 0..(frames.len() - 1) {
        let (f0, f1) = (&frames[k], &frames[k + 1]);
        let eroded = eroded_foreground_mask(f0, 2);
        let (mut p_sum, mut p_sq, mut p_n) = (0.0f64, 0.0f64, 0u64);
        for py in 2..f0.height.saturating_sub(2) {
            for px in 2..f0.width.saturating_sub(2) {
                let gi = py as usize * f0.width as usize + px as usize;
                if !eroded[gi] || linear_depth_m(f0.depth[gi], f0.near_m, f0.ortho_far_m).is_none() { continue; }
                let Some(wp) = unproject_reversed_z(px, py, f0.width, f0.height, f0.depth[gi], &f0.inv_view_proj) else { continue };
                let Some(l1) = reproject_sample_luma(wp, f0.draw_ids[gi], f1, cfg.depth_tol_m) else { continue };
                let diff = f64::from(l1 - rgba_luma(&f0.pbr_rgba, gi));
                all_errs.push(diff.abs() as f32); err_sum += diff.abs(); matched += 1;
                p_sum += diff; p_sq += diff * diff; p_n += 1;
            }
        }
        if p_n >= 4 {
            let mean = p_sum / p_n as f64;
            crawl_max = crawl_max.max((p_sq / p_n as f64 - mean * mean).max(0.0).sqrt() as f32);
        }
    }

    let mut firefly_px = 0u32;
    for k in 1..frames.len().saturating_sub(1) {
        let (fp, fc, fnx) = (&frames[k - 1], &frames[k], &frames[k + 1]);
        let eroded = eroded_foreground_mask(fc, 2);
        for py in 2..fc.height.saturating_sub(2) {
            for px in 2..fc.width.saturating_sub(2) {
                let gi = py as usize * fc.width as usize + px as usize;
                if !eroded[gi] { continue; }
                let lc = rgba_luma(&fc.pbr_rgba, gi);
                if lc - neighbor_median_luma(&fc.pbr_rgba, fc.width, px, py) < cfg.firefly_luma_jump { continue; }
                let Some(wp) = unproject_reversed_z(px, py, fc.width, fc.height, fc.depth[gi], &fc.inv_view_proj) else { continue };
                let (Some(lp), Some(ln)) = (reproject_sample_luma(wp, fc.draw_ids[gi], fp, cfg.depth_tol_m), reproject_sample_luma(wp, fc.draw_ids[gi], fnx, cfg.depth_tol_m)) else { continue };
                if lc - lp >= cfg.firefly_luma_jump && lc - ln >= cfg.firefly_luma_jump { firefly_px += 1; }
            }
        }
    }

    all_errs.sort_by(f32::total_cmp);
    let (mean_err, p99_err) = (if matched > 0 { (err_sum / matched as f64) as f32 } else { 0.0 }, percentile(&all_errs, 0.99));
    let mut failures = Vec::new();
    if matched == 0 { failures.push("no_matched_reprojected_samples".into()); }
    if !cfg.depth_tol_m.is_finite() || !cfg.firefly_luma_jump.is_finite() { failures.push("non_finite_config_threshold".into()); }
    if exceeds(mean_err, cfg.max_mean_reproj_luma_err) { failures.push(format!("mean_reproj_luma_err {mean_err:.4} > {:.4}", cfg.max_mean_reproj_luma_err)); }
    if exceeds(p99_err, cfg.max_p99_reproj_luma_err) { failures.push(format!("p99_reproj_luma_err {p99_err:.4} > {:.4}", cfg.max_p99_reproj_luma_err)); }
    if exceeds(crawl_max, cfg.max_shadow_crawl_score) { failures.push(format!("shadow_crawl_score {crawl_max:.4} > {:.4}", cfg.max_shadow_crawl_score)); }
    if firefly_px > cfg.max_firefly_px { failures.push(format!("firefly_px {firefly_px} > {}", cfg.max_firefly_px)); }
    TemporalOrbitReport { frame_count: frames.len(), matched_samples: matched, mean_reproj_luma_err: mean_err, p99_reproj_luma_err: p99_err, shadow_crawl_score: crawl_max, firefly_px, passed: failures.is_empty(), failures }
}

/// Audits animated/time-stepped frames for static-surface drift, 2D silhouette jumps, and 3D jerk.
pub fn audit_temporal_motion(frames: &[TemporalFrameInput], posed_positions: Option<&[Vec<[f32; 3]>]>, cfg: &TemporalMotionConfig) -> TemporalMotionReport {
    if frames.len() < 2 { return TemporalMotionReport { frame_count: frames.len(), failures: vec!["fewer_than_two_frames".into()], ..Default::default() }; }
    let (w, h) = (frames[0].width, frames[0].height);
    if frames.iter().any(|f| !frame_valid(f) || f.width != w || f.height != h) {
        return TemporalMotionReport { frame_count: frames.len(), failures: vec!["invalid_or_mismatched_frames".into()], ..Default::default() };
    }
    let (n_px, mut drift_sum, mut static_n, mut static_ff) = ((w as usize) * (h as usize), 0.0f64, 0u64, 0u32);
    for k in 0..(frames.len() - 1) {
        let (f0, f1) = (&frames[k], &frames[k + 1]);
        for i in 0..n_px {
            let did = f0.draw_ids[i];
            if did == 0 || f1.draw_ids[i] != did { continue; }
            let (Some(z0), Some(z1)) = (linear_depth_m(f0.depth[i], f0.near_m, f0.ortho_far_m), linear_depth_m(f1.depth[i], f1.near_m, f1.ortho_far_m)) else { continue };
            if (z1 - z0).abs() < cfg.static_depth_tol_m { drift_sum += f64::from((rgba_luma(&f1.pbr_rgba, i) - rgba_luma(&f0.pbr_rgba, i)).abs()); static_n += 1; }
        }
    }
    for k in 1..frames.len().saturating_sub(1) {
        let (fp, fc, fnx) = (&frames[k - 1], &frames[k], &frames[k + 1]);
        for py in 1..h.saturating_sub(1) {
            for px in 1..w.saturating_sub(1) {
                let i = py as usize * w as usize + px as usize;
                let did = fc.draw_ids[i];
                if did == 0 || fp.draw_ids[i] != did || fnx.draw_ids[i] != did { continue; }
                let (Some(zp), Some(zc), Some(zn)) = (linear_depth_m(fp.depth[i], fp.near_m, fp.ortho_far_m), linear_depth_m(fc.depth[i], fc.near_m, fc.ortho_far_m), linear_depth_m(fnx.depth[i], fnx.near_m, fnx.ortho_far_m)) else { continue };
                if (zc - zp).abs() >= cfg.static_depth_tol_m || (zn - zc).abs() >= cfg.static_depth_tol_m { continue; }
                let lc = rgba_luma(&fc.pbr_rgba, i);
                if lc - rgba_luma(&fp.pbr_rgba, i) >= cfg.firefly_luma_jump && lc - rgba_luma(&fnx.pbr_rgba, i) >= cfg.firefly_luma_jump && lc - neighbor_median_luma(&fc.pbr_rgba, w, px, py) >= cfg.firefly_luma_jump { static_ff += 1; }
            }
        }
    }
    let stats: Vec<BTreeMap<u32, (u64, f64, f64)>> = frames.iter().map(silhouette_stats).collect();
    let (mut max_area_jump, mut max_accel) = (0.0f32, 0.0f32);
    for k in 0..(stats.len() - 1) {
        for (&did, &(a0, _, _)) in &stats[k] {
            if let Some(&(a1, _, _)) = stats[k + 1].get(&did) { max_area_jump = max_area_jump.max((a1 as f64 - a0 as f64).abs() as f32 / a0.max(a1).max(1) as f32); }
        }
    }
    for k in 1..stats.len().saturating_sub(1) {
        for (&did, &(_, cx1, cy1)) in &stats[k] {
            if let (Some(&(_, cx0, cy0)), Some(&(_, cx2, cy2))) = (stats[k - 1].get(&did), stats[k + 1].get(&did)) {
                let (ax, ay) = (cx2 - 2.0 * cx1 + cx0, cy2 - 2.0 * cy1 + cy0);
                max_accel = max_accel.max((ax * ax + ay * ay).sqrt() as f32);
            }
        }
    }

    let mut failures = Vec::new();
    if stats.iter().all(BTreeMap::is_empty) { failures.push("no_foreground_pixels".into()); }
    if !cfg.static_depth_tol_m.is_finite() || !cfg.firefly_luma_jump.is_finite() { failures.push("non_finite_config_threshold".into()); }
    let (max_jerk_m, teleports) = match posed_positions.map(|p| eval_posed_positions(p, cfg.max_vertex_jerk_m)) {
        Some(Ok(v)) => v,
        Some(Err(e)) => { failures.push(e); (0.0, 0) }
        None => (0.0, 0),
    };
    let drift = if static_n > 0 { (drift_sum / static_n as f64) as f32 } else { 0.0 };
    if exceeds(drift, cfg.max_static_luma_drift) { failures.push(format!("static_luma_drift {drift:.4} > {:.4}", cfg.max_static_luma_drift)); }
    if static_ff > cfg.max_static_firefly_px { failures.push(format!("static_firefly_px {static_ff} > {}", cfg.max_static_firefly_px)); }
    if exceeds(max_accel, cfg.max_centroid_accel_px) { failures.push(format!("max_centroid_accel_px {max_accel:.2} > {:.2}", cfg.max_centroid_accel_px)); }
    if exceeds(max_area_jump, cfg.max_area_jump_ratio) { failures.push(format!("max_area_jump_ratio {max_area_jump:.4} > {:.4}", cfg.max_area_jump_ratio)); }
    if exceeds(max_jerk_m, cfg.max_vertex_jerk_m) { failures.push(format!("max_vertex_jerk_m {max_jerk_m:.4} > {:.4}", cfg.max_vertex_jerk_m)); }
    if teleports > cfg.max_teleport_count { failures.push(format!("teleport_count {teleports} > {}", cfg.max_teleport_count)); }
    TemporalMotionReport { frame_count: frames.len(), static_sample_count: static_n, static_luma_drift: drift, static_firefly_px: static_ff, max_centroid_accel_px: max_accel, max_area_jump_ratio: max_area_jump, max_vertex_jerk_m: max_jerk_m, teleport_count: teleports, passed: failures.is_empty(), failures }
}

/// Audits forced-LOD transitions from ground-truth `lod_histogram`, silhouette IoU drop, and luma pop.
pub fn audit_temporal_lod_sweep(frames: &[TemporalFrameInput], cfg: &TemporalLodConfig) -> TemporalLodReport {
    if frames.len() < 2 { return TemporalLodReport { frame_count: frames.len(), failures: vec!["fewer_than_two_frames".into()], ..Default::default() }; }
    let (w, h) = (frames[0].width, frames[0].height);
    if frames.iter().any(|f| !frame_valid(f) || f.width != w || f.height != h) {
        return TemporalLodReport { frame_count: frames.len(), failures: vec!["invalid_or_mismatched_frames".into()], ..Default::default() };
    }
    let mut combined = [0u32; 4];
    for f in frames { for b in 0..4 { combined[b] = combined[b].saturating_add(f.lod_histogram[b]); } }
    let unique = combined.iter().filter(|&&c| c > 0).count() as u32;
    let n_px = (w as usize) * (h as usize);
    let fg0: Vec<bool> = (0..n_px).map(|i| is_fg(&frames[0], i)).collect();
    let (mut steps, mut max_drop, mut max_pop, mut empty_union) = (Vec::with_capacity(frames.len()), 0.0f32, 0.0f32, false);
    for (k, f) in frames.iter().enumerate() {
        let (mut inter, mut uni, mut lsum) = (0u64, 0u64, 0.0f64);
        for (i, &b0) in fg0.iter().enumerate() {
            let bk = is_fg(f, i);
            if b0 || bk { uni += 1; }
            if b0 && bk { inter += 1; lsum += f64::from((rgba_luma(&f.pbr_rgba, i) - rgba_luma(&frames[0].pbr_rgba, i)).abs()); }
        }
        if uni == 0 { empty_union = true; }
        let iou = if uni > 0 { inter as f32 / uni as f32 } else { 0.0 };
        let (drop, pop) = ((1.0 - iou).clamp(0.0, 1.0), if inter > 0 { (lsum / inter as f64) as f32 } else { 0.0 });
        if k > 0 { max_drop = max_drop.max(drop); max_pop = max_pop.max(pop); }
        let dom = f.lod_histogram.iter().enumerate().filter(|&(_, &c)| c > 0).max_by_key(|&(_, &c)| c).map(|(b, _)| b as u8);
        steps.push(LodStepMetric { frame_idx: k, lod_histogram: f.lod_histogram, dominant_lod: dom, overlap_px: inter, silhouette_iou: iou, silhouette_iou_drop: drop, luma_pop: pop });
    }
    let (mut warnings, mut failures) = (Vec::new(), Vec::new());
    if empty_union { failures.push("no_foreground_pixels".into()); }
    if unique < cfg.min_unique_lods {
        let msg = format!("unique_lods_rendered {unique} < {} (single-LOD sweep cannot validate multi-LOD transitions)", cfg.min_unique_lods);
        warnings.push(msg.clone());
        if cfg.fail_on_single_lod { failures.push(msg); }
    }
    if exceeds(max_drop, cfg.max_silhouette_iou_drop) { failures.push(format!("max_silhouette_iou_drop {max_drop:.4} > {:.4}", cfg.max_silhouette_iou_drop)); }
    if exceeds(max_pop, cfg.max_luma_pop) { failures.push(format!("max_luma_pop {max_pop:.4} > {:.4}", cfg.max_luma_pop)); }
    TemporalLodReport { frame_count: frames.len(), unique_lods_rendered: unique, combined_lod_histogram: combined, max_silhouette_iou_drop: max_drop, max_luma_pop: max_pop, steps, warnings, passed: failures.is_empty(), failures }
}

fn eval_posed_positions(posed: &[Vec<[f32; 3]>], jerk_limit_m: f32) -> Result<(f32, u32), String> {
    if posed.is_empty() { return Ok((0.0, 0)); }
    let nv = posed[0].len();
    if posed.iter().any(|p| p.len() != nv) { return Err("mismatched_posed_vertex_counts".into()); }
    if posed.iter().any(|p| p.iter().any(|v| !v.iter().all(|c| c.is_finite()))) { return Err("non_finite_posed_vertex".into()); }
    if posed.len() < 3 || nv == 0 { return Ok((0.0, 0)); }
    let mut asset = AssetIR::new("temporal_subject");
    asset.geometry.positions = posed[0].clone();
    let mut indices: Vec<u32> = (0..nv as u32).collect();
    while !indices.len().is_multiple_of(3) { indices.push(0); }
    let ic = indices.len() as u32;
    asset.geometry.indices = indices;
    asset.geometry.submeshes.push(SubmeshIR { name: "shape".into(), material_index: 0, first_index: 0, index_count: ic, zone_bit: None });
    let seq: Vec<(String, Vec<[f32; 3]>)> = posed.iter().enumerate().map(|(i, p)| (format!("f{i}"), p.clone())).collect();
    let max_jerk_m = evaluate_temporal_positions(&asset, &seq, None).peak_vertex_accel_mm * 0.001;
    let teleports = (1..(posed.len() - 1)).filter(|&fi| (0..nv).any(|vi| {
        let (p0, p1, p2) = (posed[fi - 1][vi], posed[fi][vi], posed[fi + 1][vi]);
        exceeds(math3::length([p2[0] - 2.0 * p1[0] + p0[0], p2[1] - 2.0 * p1[1] + p0[1], p2[2] - 2.0 * p1[2] + p0[2]]), jerk_limit_m)
    })).count() as u32;
    Ok((max_jerk_m, teleports))
}

fn reproject_sample_luma(wp: [f32; 3], src_did: u32, dst: &TemporalFrameInput, depth_tol_m: f32) -> Option<f32> {
    let (sx, sy, d_proj) = project_world(wp, &dst.view_proj, dst.width, dst.height)?;
    let z_exp = linear_depth_m(d_proj, dst.near_m, dst.ortho_far_m)?;
    let (fx, fy) = (sx - 0.5, sy - 0.5);
    let (x0, y0) = (dmath::floor(fx) as i32, dmath::floor(fy) as i32);
    if x0 < 0 || y0 < 0 || x0 + 1 >= dst.width as i32 || y0 + 1 >= dst.height as i32 { return None; }
    let (tx, ty, tol, wu) = ((fx - x0 as f32).clamp(0.0, 1.0), (fy - y0 as f32).clamp(0.0, 1.0), depth_tol_m.max(0.015 * z_exp), dst.width as usize);
    let mut tap = [0.0f32; 4];
    for (k, (dx, dy)) in [(0, 0), (1, 0), (0, 1), (1, 1)].iter().enumerate() {
        let idx = (y0 + dy) as usize * wu + (x0 + dx) as usize;
        if dst.draw_ids[idx] != src_did { return None; }
        if (linear_depth_m(dst.depth[idx], dst.near_m, dst.ortho_far_m)? - z_exp).abs() > tol { return None; }
        tap[k] = rgba_luma(&dst.pbr_rgba, idx);
    }
    Some((tap[0] * (1.0 - tx) + tap[1] * tx) * (1.0 - ty) + (tap[2] * (1.0 - tx) + tap[3] * tx) * ty)
}

fn project_world(p: [f32; 3], vp: &[[f32; 4]; 4], w: u32, h: u32) -> Option<(f32, f32, f32)> {
    let cx = vp[0][0] * p[0] + vp[1][0] * p[1] + vp[2][0] * p[2] + vp[3][0];
    let cy = vp[0][1] * p[0] + vp[1][1] * p[1] + vp[2][1] * p[2] + vp[3][1];
    let cz = vp[0][2] * p[0] + vp[1][2] * p[1] + vp[2][2] * p[2] + vp[3][2];
    let cw = vp[0][3] * p[0] + vp[1][3] * p[1] + vp[2][3] * p[2] + vp[3][3];
    if !cw.is_finite() || cw <= 1e-12 { return None; }
    let (nx, ny, nz) = (cx / cw, cy / cw, cz / cw);
    if !nx.is_finite() || !ny.is_finite() || !nz.is_finite() || nz <= 1e-6 || nz > 1.0 + 1e-4 { return None; }
    Some(((nx + 1.0) * 0.5 * w as f32, (ny + 1.0) * 0.5 * h as f32, nz.min(1.0)))
}

fn eroded_foreground_mask(f: &TemporalFrameInput, rad: i32) -> Vec<bool> {
    let (wu, hu, r) = (f.width as usize, f.height as usize, rad as usize);
    let mut out = vec![false; wu * hu];
    for py in r..hu.saturating_sub(r) {
        for px in r..wu.saturating_sub(r) {
            let gi = py * wu + px;
            if !is_fg(f, gi) { continue; }
            let did = f.draw_ids[gi];
            let ok = (-rad..=rad).all(|dy| (-rad..=rad).all(|dx| {
                let ni = (py as i32 + dy) as usize * wu + (px as i32 + dx) as usize;
                is_fg(f, ni) && f.draw_ids[ni] == did
            }));
            out[gi] = ok;
        }
    }
    out
}

fn silhouette_stats(f: &TemporalFrameInput) -> BTreeMap<u32, (u64, f64, f64)> {
    let mut acc: BTreeMap<u32, (u64, f64, f64)> = BTreeMap::new();
    for py in 0..f.height { for px in 0..f.width {
        let i = py as usize * f.width as usize + px as usize;
        if is_fg(f, i) { let e = acc.entry(f.draw_ids[i]).or_insert((0, 0.0, 0.0)); e.0 += 1; e.1 += f64::from(px); e.2 += f64::from(py); }
    } }
    for v in acc.values_mut() { v.1 /= v.0 as f64; v.2 /= v.0 as f64; }
    acc
}

fn neighbor_median_luma(rgba: &[u8], w: u32, px: u32, py: u32) -> f32 {
    let (mut vals, mut n) = ([0.0f32; 8], 0usize);
    for dy in -1i32..=1 { for dx in -1i32..=1 {
        if dx != 0 || dy != 0 { vals[n] = rgba_luma(rgba, (py as i32 + dy) as usize * w as usize + (px as i32 + dx) as usize); n += 1; }
    } }
    vals.sort_by(f32::total_cmp);
    0.5 * (vals[3] + vals[4])
}

#[inline] fn frame_valid(f: &TemporalFrameInput) -> bool { let n = (f.width as usize).saturating_mul(f.height as usize); f.width > 0 && f.height > 0 && f.pbr_rgba.len() >= n.saturating_mul(4) && f.draw_ids.len() >= n && f.depth.len() >= n }
#[inline] fn is_fg(f: &TemporalFrameInput, i: usize) -> bool { f.draw_ids[i] != 0 && f.depth[i].is_finite() && f.depth[i] > 1e-6 && f.depth[i] <= 1.0 }
#[inline] fn rgba_luma(rgba: &[u8], i: usize) -> f32 { let o = i * 4; (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])) / 255.0 }
fn percentile(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] } }
#[inline] fn jstrs(v: &[String]) -> Json { Json::arr(v.iter().map(|s| Json::from(s.as_str()))) }
#[inline] fn exceeds(v: f32, lim: f32) -> bool { !v.is_finite() || !lim.is_finite() || v > lim }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }
