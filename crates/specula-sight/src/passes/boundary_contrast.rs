//! `albedo_no_alpha` material-boundary step, shingle periodicity & skin roughness realism sensor (`S5-2`).
//!
//! 1. [`audit_pre_seam_boundary`]: marches outward from `base_ids`/`overlay_ids` `DrawID`
//!    transitions (after `fringe_guard_px`) over `albedo_no_alpha` + reversed-Z depth, measuring
//!    anomalous bare-surface pre-seam darkening (`pre_seam_band_mm`, `albedo_step_delta`) with
//!    zero false positives on wispy translucent hair fringes.
//! 2. [`audit_shingle_periodicity`]: 1D normalized autocorrelation along vertical scanlines inside
//!    `target_ids` to quantify periodic horizontal shingle steps (`shingle_periodicity_score`).
//! 3. [`audit_skin_roughness_realism`]: samples `Orm.G` across forehead and cheek ROIs to enforce
//!    matte living skin (`forehead >= 0.46`, `cheek >= 0.54`, `cheek > forehead`, `std >= 0.018`).
//!
//! Strictly deterministic (`specula_core::dmath`, no `HashMap`/`HashSet`, `#![forbid(unsafe_code)]`).

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::surface_continuity::{clamp_roi, unproject_reversed_z};

/// Configuration for [`audit_pre_seam_boundary`] and [`audit_shingle_periodicity`].
#[derive(Clone, Debug)]
pub struct BoundaryContrastConfig {
    pub roi: Option<[u32; 4]>,
    pub fringe_guard_px: u32,
    pub scan_depth_mm: f32,
    pub max_pre_seam_band_mm: f32,
    pub max_albedo_step_delta: f32,
    pub max_shingle_periodicity: f32,
}

impl Default for BoundaryContrastConfig {
    fn default() -> Self {
        Self {
            roi: None,
            fringe_guard_px: 2,
            scan_depth_mm: 20.0,
            max_pre_seam_band_mm: 3.5,
            max_albedo_step_delta: 0.14,
            max_shingle_periodicity: 0.38,
        }
    }
}

/// One localized pre-seam contrast hotspot along a `base -> overlay` boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundaryHotspot {
    pub pixel: [u32; 2],
    pub world_pos: [f32; 3],
    pub band_mm: f32,
    pub albedo_step: f32,
}

impl BoundaryHotspot {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pixel", Json::arr([Json::from(self.pixel[0]), Json::from(self.pixel[1])])),
            ("world_pos", Json::arr(self.world_pos.map(|v| Json::from(rn(v, 10000.0))))),
            ("band_mm", Json::from(rn(self.band_mm, 100.0))),
            ("albedo_step", Json::from(rn(self.albedo_step, 10000.0))),
        ])
    }
}

/// Quantitative report for pre-seam contrast, shingle periodicity, and roughness realism.
#[derive(Clone, Debug)]
pub struct BoundaryContrastReport {
    pub boundary_samples: u64,
    pub pre_seam_band_mm: f32,
    pub albedo_step_delta: f32,
    pub shingle_periodicity_score: f32,
    pub forehead_roughness_mean: Option<f32>,
    pub cheek_roughness_mean: Option<f32>,
    pub roughness_std: Option<f32>,
    pub hotspots: Vec<BoundaryHotspot>,
    pub passed: bool,
    pub failures: Vec<String>,
}

impl BoundaryContrastReport {
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("boundary_samples", Json::from(self.boundary_samples)),
            ("pre_seam_band_mm", Json::from(rn(self.pre_seam_band_mm, 100.0))),
            ("albedo_step_delta", Json::from(rn(self.albedo_step_delta, 10000.0))),
            ("shingle_periodicity_score", Json::from(rn(self.shingle_periodicity_score, 10000.0))),
            ("hotspots", Json::arr(self.hotspots.iter().map(BoundaryHotspot::to_json))),
            ("passed", Json::from(self.passed)),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ]);
        if let Some(v) = self.forehead_roughness_mean { obj.set("forehead_roughness_mean", Json::from(rn(v, 10000.0))); }
        if let Some(v) = self.cheek_roughness_mean { obj.set("cheek_roughness_mean", Json::from(rn(v, 10000.0))); }
        if let Some(v) = self.roughness_std { obj.set("roughness_std", Json::from(rn(v, 10000.0))); }
        obj
    }
}

/// Audits bare-surface pre-seam luminance bands along `base_ids` adjacent to `overlay_ids`
/// using `albedo_no_alpha_rgba` (so translucent hair wisps never create false skin bands).
#[allow(clippy::too_many_arguments)]
pub fn audit_pre_seam_boundary(
    width: u32, height: u32, albedo_no_alpha_rgba: &[u8], depth: &[f32], draw_ids: &[u32],
    inv_view_proj: &[[f32; 4]; 4], base_ids: &[u32], overlay_ids: &[u32], cfg: &BoundaryContrastConfig,
) -> BoundaryContrastReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || albedo_no_alpha_rgba.len() < n_px.saturating_mul(4)
        || depth.len() < n_px || draw_ids.len() < n_px
    {
        return empty_report(vec!["invalid_buffer_dimensions".into()]);
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return empty_report(Vec::new()); }

    let is_base = |id: u32| id != 0 && base_ids.contains(&id);
    let is_overlay = |id: u32| id != 0 && overlay_ids.contains(&id);
    let (anom_thresh, scan_mm, max_steps) = ((cfg.max_albedo_step_delta * 0.45).max(0.05), cfg.scan_depth_mm.max(4.0), width.max(height).min(256) as i32);
    let (mut band_s, mut step_s, mut cand_spots, mut boundary_samples) = (Vec::new(), Vec::new(), Vec::new(), 0u64);

    for py in ry0..ry1 {
        for px in rx0..rx1 {
            let idx = py as usize * width as usize + px as usize;
            if !is_base(draw_ids[idx]) || !has_overlay_neighbor(px, py, width, height, draw_ids, &is_overlay) { continue; }
            let Some(p_seam) = unproject_reversed_z(px, py, width, height, depth[idx], inv_view_proj) else { continue };
            let Some((ox, oy)) = estimate_outward_normal(px, py, width, height, draw_ids, &is_base, &is_overlay) else { continue };

            let (mut pts, mut prev_p) = (Vec::new(), p_seam);
            for step in 1..=max_steps {
                let (sx, sy) = (dmath::round(px as f32 + ox * step as f32) as i32, dmath::round(py as f32 + oy * step as f32) as i32);
                if sx < 0 || sy < 0 || sx >= width as i32 || sy >= height as i32 { break; }
                let sidx = sy as usize * width as usize + sx as usize;
                if !is_base(draw_ids[sidx]) { break; }
                let Some(ps) = unproject_reversed_z(sx as u32, sy as u32, width, height, depth[sidx], inv_view_proj) else { break };
                if math3::length(math3::sub(ps, prev_p)) * 1000.0 > 8.0 { break; }
                prev_p = ps;
                let dist_mm = math3::length(math3::sub(ps, p_seam)) * 1000.0;
                if dist_mm > scan_mm { break; }
                if (step as u32) > cfg.fringe_guard_px { pts.push((dist_mm, rgba_luma(albedo_no_alpha_rgba, sidx))); }
            }
            if pts.len() < 4 { continue; }
            let mut far: Vec<f32> = pts.iter().filter(|&&(d, _)| d >= scan_mm * 0.5).map(|&(_, l)| l).collect();
            if far.len() < 2 { far = pts[(pts.len() * 3) / 5..].iter().map(|&(_, l)| l).collect(); }
            if far.is_empty() { continue; }
            far.sort_by(f32::total_cmp);
            let far_luma = far[far.len() / 2];

            let (mut band_mm, mut peak_step, mut clean_streak) = (0.0f32, 0.0f32, 0u32);
            for &(d, l) in &pts {
                if d > scan_mm * 0.75 { break; }
                let delta = (far_luma - l).abs();
                peak_step = peak_step.max(delta);
                if delta >= anom_thresh { band_mm = d; clean_streak = 0; } else { clean_streak += 1; if clean_streak >= 2 { break; } }
            }
            boundary_samples += 1; band_s.push(band_mm); step_s.push(peak_step);
            if band_mm > 0.0 && peak_step >= anom_thresh {
                cand_spots.push(BoundaryHotspot { pixel: [px, py], world_pos: p_seam, band_mm, albedo_step: peak_step });
            }
        }
    }

    band_s.sort_by(f32::total_cmp); step_s.sort_by(f32::total_cmp);
    let (pre_seam_band_mm, albedo_step_delta) = (percentile(&band_s, 0.90), percentile(&step_s, 0.90));
    cand_spots.sort_by(|a, b| (b.band_mm * b.albedo_step).total_cmp(&(a.band_mm * a.albedo_step)).then(a.pixel[1].cmp(&b.pixel[1])).then(a.pixel[0].cmp(&b.pixel[0])));
    let mut hotspots: Vec<BoundaryHotspot> = Vec::new();
    for h in cand_spots {
        if hotspots.len() >= 3 { break; }
        if !hotspots.iter().any(|k| { let (dx, dy) = (k.pixel[0] as i64 - h.pixel[0] as i64, k.pixel[1] as i64 - h.pixel[1] as i64); dx * dx + dy * dy < 36 }) {
            hotspots.push(h);
        }
    }

    let mut failures = Vec::new();
    if pre_seam_band_mm > cfg.max_pre_seam_band_mm && albedo_step_delta > cfg.max_albedo_step_delta {
        failures.push(format!("pre_seam_band_mm {:.2} > {:.2} with albedo_step_delta {:.3} > {:.3}", pre_seam_band_mm, cfg.max_pre_seam_band_mm, albedo_step_delta, cfg.max_albedo_step_delta));
    } else if albedo_step_delta > cfg.max_albedo_step_delta * 1.5 {
        failures.push(format!("albedo_step_delta {:.3} > {:.3} (1.5x limit)", albedo_step_delta, cfg.max_albedo_step_delta * 1.5));
    }

    BoundaryContrastReport {
        boundary_samples, pre_seam_band_mm, albedo_step_delta, shingle_periodicity_score: 0.0,
        forehead_roughness_mean: None, cheek_roughness_mean: None, roughness_std: None,
        hotspots, passed: failures.is_empty(), failures,
    }
}

/// Detects regular horizontal shingle-tier periodicity inside `target_ids` via 1D normalized
/// autocorrelation of vertical normal/clay gradient scanlines.
pub fn audit_shingle_periodicity(
    width: u32, height: u32, geo_normals_or_clay_rgba: &[u8], draw_ids: &[u32],
    target_ids: &[u32], roi: Option<[u32; 4]>, max_shingle_periodicity: f32,
) -> (f32, bool, Vec<String>) {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || geo_normals_or_clay_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px {
        return (0.0, false, vec!["invalid_buffer_dimensions".into()]);
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, roi);
    if rx0 >= rx1 || ry0 >= ry1 { return (0.0, true, Vec::new()); }

    let (mut run_scores, mut vals) = (Vec::new(), Vec::new());
    for px in rx0..rx1 {
        vals.clear();
        for py in ry0..ry1 {
            let idx = py as usize * width as usize + px as usize;
            let did = draw_ids[idx];
            if did != 0 && target_ids.contains(&did) {
                let o = idx * 4;
                vals.push((0.25 * f32::from(geo_normals_or_clay_rgba[o]) + 0.55 * f32::from(geo_normals_or_clay_rgba[o + 1]) + 0.20 * f32::from(geo_normals_or_clay_rgba[o + 2])) / 255.0);
            } else {
                if vals.len() >= 16 { run_scores.push(vertical_run_periodicity(&vals)); }
                vals.clear();
            }
        }
        if vals.len() >= 16 { run_scores.push(vertical_run_periodicity(&vals)); }
    }
    if run_scores.is_empty() { return (0.0, true, Vec::new()); }
    run_scores.sort_by(f32::total_cmp);
    let score = percentile(&run_scores, 0.85);
    let mut failures = Vec::new();
    if score > max_shingle_periodicity {
        failures.push(format!("shingle_periodicity_score {:.3} exceeds limit {:.3}", score, max_shingle_periodicity));
    }
    (score, failures.is_empty(), failures)
}

/// Audits matte living skin roughness realism from `Orm.G / 255.0` over forehead and cheek ROIs.
/// Enforces `forehead >= 0.46`, `cheek >= 0.54`, `cheek > forehead`, and `std >= 0.018`.
pub fn audit_skin_roughness_realism(
    width: u32, height: u32, orm_rgba: &[u8], draw_ids: &[u32],
    skin_ids: &[u32], forehead_roi: [u32; 4], cheek_roi: [u32; 4],
) -> (f32, f32, f32, bool, Vec<String>) {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || orm_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px {
        return (0.0, 0.0, 0.0, false, vec!["invalid_buffer_dimensions".into()]);
    }
    let fh = sample_roughness_roi(width, height, orm_rgba, draw_ids, skin_ids, forehead_roi);
    let ch = sample_roughness_roi(width, height, orm_rgba, draw_ids, skin_ids, cheek_roi);
    if fh.is_empty() || ch.is_empty() {
        return (0.0, 0.0, 0.0, false, vec!["insufficient_skin_roughness_samples".into()]);
    }
    let fh_mean = (fh.iter().map(|&v| f64::from(v)).sum::<f64>() / fh.len() as f64) as f32;
    let ch_mean = (ch.iter().map(|&v| f64::from(v)).sum::<f64>() / ch.len() as f64) as f32;
    let total_n = (fh.len() + ch.len()) as f64;
    let all_mean = fh.iter().chain(ch.iter()).map(|&v| f64::from(v)).sum::<f64>() / total_n;
    let var = fh.iter().chain(ch.iter()).map(|&v| { let d = f64::from(v) - all_mean; d * d }).sum::<f64>() / total_n;
    let std = var.sqrt() as f32;

    let mut failures = Vec::new();
    if fh_mean < 0.46 { failures.push(format!("forehead_roughness_mean {:.3} < 0.460", fh_mean)); }
    if ch_mean < 0.54 { failures.push(format!("cheek_roughness_mean {:.3} < 0.540", ch_mean)); }
    if ch_mean <= fh_mean { failures.push(format!("cheek_roughness_mean {:.3} must exceed forehead_roughness_mean {:.3}", ch_mean, fh_mean)); }
    if std < 0.018 { failures.push(format!("skin_roughness_std {:.4} < 0.0180", std)); }
    (fh_mean, ch_mean, std, failures.is_empty(), failures)
}

fn sample_roughness_roi(width: u32, height: u32, orm: &[u8], dids: &[u32], skin_ids: &[u32], roi: [u32; 4]) -> Vec<f32> {
    let ((x0, y0, x1, y1), mut out) = (clamp_roi(width, height, Some(roi)), Vec::new());
    for py in y0..y1 {
        for px in x0..x1 {
            let idx = py as usize * width as usize + px as usize;
            if dids[idx] != 0 && skin_ids.contains(&dids[idx]) { out.push(f32::from(orm[idx * 4 + 1]) / 255.0); }
        }
    }
    out
}

fn vertical_run_periodicity(vals: &[f32]) -> f32 {
    let n = vals.len().saturating_sub(1);
    if n < 12 { return 0.0; }
    let (mut grad, mut sum) = (Vec::with_capacity(n), 0.0f64);
    for i in 0..n { let g = vals[i + 1] - vals[i]; grad.push(g); sum += f64::from(g); }
    let (mean, mut e0) = ((sum / n as f64) as f32, 0.0f64);
    for g in &mut grad { *g -= mean; e0 += f64::from(*g) * f64::from(*g); }
    if e0 < 2.5e-4 * (n as f64) { return 0.0; }
    let max_lag = (n / 2).min(48);
    if max_lag < 4 { return 0.0; }
    let mut acf = vec![0.0f32; max_lag + 1];
    acf[0] = 1.0;
    for lag in 1..=max_lag {
        let mut num = 0.0f64;
        for i in 0..(n - lag) { num += f64::from(grad[i]) * f64::from(grad[i + lag]); }
        acf[lag] = (num / e0) as f32;
    }
    let (mut left_main, mut peak) = (false, 0.0f32);
    for lag in 1..max_lag {
        if acf[lag] <= 0.15 { left_main = true; }
        if left_main && lag >= 4 && acf[lag] > 0.0 && acf[lag] >= acf[lag - 1] && acf[lag] >= acf[lag + 1] {
            peak = peak.max(acf[lag]);
        }
    }
    peak.clamp(0.0, 1.0)
}

fn has_overlay_neighbor(px: u32, py: u32, w: u32, h: u32, dids: &[u32], is_ov: &impl Fn(u32) -> bool) -> bool {
    let (wu, x, y) = (w as usize, px as usize, py as usize);
    (x > 0 && is_ov(dids[y * wu + (x - 1)])) || (x + 1 < wu && is_ov(dids[y * wu + (x + 1)]))
        || (y > 0 && is_ov(dids[(y - 1) * wu + x])) || (y + 1 < h as usize && is_ov(dids[(y + 1) * wu + x]))
}

fn estimate_outward_normal(
    px: u32, py: u32, w: u32, h: u32, dids: &[u32],
    is_base: &impl Fn(u32) -> bool, is_ov: &impl Fn(u32) -> bool,
) -> Option<(f32, f32)> {
    let (mut nx, mut ny) = (0.0f32, 0.0f32);
    for dy in -2i32..=2 {
        let sy = py as i32 + dy;
        if sy < 0 || sy >= h as i32 { continue; }
        for dx in -2i32..=2 {
            if dx == 0 && dy == 0 { continue; }
            let sx = px as i32 + dx;
            if sx < 0 || sx >= w as i32 { continue; }
            let id = dids[sy as usize * w as usize + sx as usize];
            if is_base(id) { nx += dx as f32; ny += dy as f32; } else if is_ov(id) { nx -= dx as f32; ny -= dy as f32; }
        }
    }
    let len = (nx * nx + ny * ny).sqrt();
    (len > 1e-4).then(|| (nx / len, ny / len))
}

#[inline] fn rgba_luma(rgba: &[u8], idx: usize) -> f32 {
    let o = idx * 4;
    (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])) / 255.0
}

fn empty_report(failures: Vec<String>) -> BoundaryContrastReport {
    BoundaryContrastReport {
        boundary_samples: 0, pre_seam_band_mm: 0.0, albedo_step_delta: 0.0, shingle_periodicity_score: 0.0,
        forehead_roughness_mean: None, cheek_roughness_mean: None, roughness_std: None,
        hotspots: Vec::new(), passed: failures.is_empty(), failures,
    }
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
}
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
#[path = "boundary_contrast_tests.rs"]
mod tests;
