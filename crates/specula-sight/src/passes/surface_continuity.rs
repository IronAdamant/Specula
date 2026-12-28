//! View-independent `GeoNormals` 4-azimuth ridge & multi-scale surface continuity sensor (`S5-1`).
//!
//! Decodes world-space geometric normals, unprojects reversed-Z depth pixels, masks out
//! background, cross-`DrawID` seams, within-draw 3D tangent-plane silhouettes (zero false
//! positives on smooth 70° grazing slopes), and intentional hard-surface dihedral creases, then
//! measures fine-vs-coarse normal-divergence `ridge_jump` across 4 virtual raking azimuths
//! (`0°, 45°, 90°, 135°`) and builds a 36-bin (`5°`) ridge-orientation histogram.
//! Strictly deterministic (`specula_core::dmath`, no `HashMap`/`HashSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;

use specula_asset_ir::AssetIR;
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::raster::{heatmap_bgr, Canvas, Rgba8};
use crate::SightPassOutput;

const NORMAL_QUANT_EPS: f32 = 0.010;
const EXCESS_BASELINE: f32 = 1.5;
const ASCII_W: usize = 48;
const ASCII_H: usize = 24;
const ASCII_RAMP: &[u8; 10] = b" .:-=+*#%@";

/// Configuration for [`audit_surface_continuity`].
#[derive(Clone, Debug)]
pub struct SurfaceContinuityConfig {
    pub roi: Option<[u32; 4]>,
    pub forbidden_angle_band_deg: Option<(f32, f32)>,
    pub depth_jump_mm: f32,
    pub dihedral_crease_deg: f32,
    pub max_ridge_jump_limit: f32,
    pub linear_band_limit: f32,
    pub allowed_draw_ids: Option<Vec<u32>>,
    pub max_interior_crease_ratio: Option<f32>,
}

impl Default for SurfaceContinuityConfig {
    fn default() -> Self {
        Self {
            roi: None,
            forbidden_angle_band_deg: None,
            depth_jump_mm: 8.0,
            dihedral_crease_deg: 35.0,
            max_ridge_jump_limit: 4.5,
            linear_band_limit: 0.42,
            allowed_draw_ids: None,
            max_interior_crease_ratio: None,
        }
    }
}

/// One localized worst surface-continuity ridge hotspot.
#[derive(Clone, Debug, PartialEq)]
pub struct RidgeHotspot {
    pub pixel: [u32; 2],
    pub world_pos: [f32; 3],
    pub draw_id: u32,
    pub ridge_jump: f32,
    pub orientation_deg: f32,
}

impl RidgeHotspot {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pixel", Json::arr([Json::from(self.pixel[0]), Json::from(self.pixel[1])])),
            ("world_pos", Json::arr(self.world_pos.map(|v| Json::from(rn(v, 10000.0))))),
            ("draw_id", Json::from(self.draw_id)),
            ("ridge_jump", Json::from(rn(self.ridge_jump, 1000.0))),
            ("orientation_deg", Json::from(rn(self.orientation_deg, 100.0))),
        ])
    }
}

/// Quantitative multi-scale surface-continuity audit report.
#[derive(Clone, Debug)]
pub struct SurfaceContinuityReport {
    pub evaluated_px: u64,
    pub max_ridge_jump: f32,
    pub p99_ridge_jump: f32,
    pub linear_band_score: f32,
    pub dominant_ridge_angle_deg: f32,
    pub forbidden_band_energy_ratio: f32,
    pub orientation_histogram_36: [f32; 36],
    pub hotspots: Vec<RidgeHotspot>,
    pub ascii_heatmap: String,
    pub excluded_crease_px: u64, pub excluded_crease_ratio: f32, pub max_crease_run_px: u32,
    pub passed: bool,
    pub failures: Vec<String>,
}

impl SurfaceContinuityReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("evaluated_px", Json::from(self.evaluated_px)),
            ("max_ridge_jump", Json::from(rn(self.max_ridge_jump, 1000.0))),
            ("p99_ridge_jump", Json::from(rn(self.p99_ridge_jump, 1000.0))),
            ("linear_band_score", Json::from(rn(self.linear_band_score, 10000.0))),
            ("dominant_ridge_angle_deg", Json::from(rn(self.dominant_ridge_angle_deg, 100.0))),
            ("forbidden_band_energy_ratio", Json::from(rn(self.forbidden_band_energy_ratio, 10000.0))),
            ("orientation_histogram_36", Json::arr(self.orientation_histogram_36.iter().map(|&v| Json::from(rn(v, 1000.0))))),
            ("hotspots", Json::arr(self.hotspots.iter().map(RidgeHotspot::to_json))),
            ("ascii_heatmap", Json::from(self.ascii_heatmap.as_str())),
            ("excluded_crease_px", Json::from(self.excluded_crease_px)), ("excluded_crease_ratio", Json::from(rn(self.excluded_crease_ratio, 10000.0))), ("max_crease_run_px", Json::from(self.max_crease_run_px)),
            ("passed", Json::from(self.passed)),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Unprojects Vulkan reversed-Z screen pixel `(px + 0.5, py + 0.5, depth)` to world metres.
pub(crate) fn unproject_reversed_z(
    px: u32, py: u32, width: u32, height: u32, depth: f32, inv_vp: &[[f32; 4]; 4],
) -> Option<[f32; 3]> {
    if width == 0 || height == 0 || !depth.is_finite() || depth <= 1e-6 || depth > 1.0 { return None; }
    let (nx, ny) = (((px as f32 + 0.5) / width as f32) * 2.0 - 1.0, ((py as f32 + 0.5) / height as f32) * 2.0 - 1.0);
    let hx = inv_vp[0][0] * nx + inv_vp[1][0] * ny + inv_vp[2][0] * depth + inv_vp[3][0];
    let hy = inv_vp[0][1] * nx + inv_vp[1][1] * ny + inv_vp[2][1] * depth + inv_vp[3][1];
    let hz = inv_vp[0][2] * nx + inv_vp[1][2] * ny + inv_vp[2][2] * depth + inv_vp[3][2];
    let hw = inv_vp[0][3] * nx + inv_vp[1][3] * ny + inv_vp[2][3] * depth + inv_vp[3][3];
    if !hw.is_finite() || hw.abs() <= 1e-12 { return None; }
    let p = [hx / hw, hy / hw, hz / hw];
    (p[0].is_finite() && p[1].is_finite() && p[2].is_finite()).then_some(p)
}

/// Audits a `GeoNormals` + reversed-Z `Depth` (+ optional `DrawID`) frame for unnatural sharp
/// surface ridges and linear bands across 4 virtual raking azimuths (`0°, 45°, 90°, 135°`).
pub fn audit_surface_continuity(
    width: u32,
    height: u32,
    geo_normals_rgba: &[u8],
    depth: &[f32],
    draw_ids: Option<&[u32]>,
    inv_view_proj: &[[f32; 4]; 4],
    cfg: &SurfaceContinuityConfig,
) -> SurfaceContinuityReport {
    audit_with_map(width, height, geo_normals_rgba, depth, draw_ids, inv_view_proj, cfg).0
}

fn audit_with_map(
    width: u32, height: u32, geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: Option<&[u32]>, inv_vp: &[[f32; 4]; 4], cfg: &SurfaceContinuityConfig,
) -> (SurfaceContinuityReport, Vec<f32>) {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || geo_normals_rgba.len() < n_px.saturating_mul(4)
        || depth.len() < n_px || draw_ids.is_some_and(|d| d.len() < n_px)
    {
        return (empty_report(vec!["invalid_buffer_dimensions".into()]), Vec::new());
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return (empty_report(Vec::new()), vec![0.0; n_px]); }

    let (bx0, by0) = (rx0.saturating_sub(12), ry0.saturating_sub(12));
    let (bx1, by1) = (rx1.saturating_add(12).min(width), ry1.saturating_add(12).min(height));
    let (bw, bh) = ((bx1 - bx0) as usize, (by1 - by0) as usize);
    let b_len = bw * bh;
    let (mut valid, mut normals, mut world_pos, mut dids) =
        (vec![false; b_len], vec![[0.0f32; 3]; b_len], vec![[0.0f32; 3]; b_len], vec![0u32; b_len]);

    for ly in 0..bh {
        let py = by0 + ly as u32;
        for lx in 0..bw {
            let px = bx0 + lx as u32;
            let (gi, bi) = (py as usize * width as usize + px as usize, ly * bw + lx);
            let d = depth[gi];
            if !d.is_finite() || d <= 1e-6 || d > 1.0 { continue; }
            let did = draw_ids.map_or(1, |arr| arr[gi]);
            if (draw_ids.is_some() && did == 0) || cfg.allowed_draw_ids.as_ref().is_some_and(|a| !a.contains(&did)) { continue; }
            let o = gi * 4;
            let raw = [
                (f32::from(geo_normals_rgba[o]) / 255.0) * 2.0 - 1.0,
                (f32::from(geo_normals_rgba[o + 1]) / 255.0) * 2.0 - 1.0,
                (f32::from(geo_normals_rgba[o + 2]) / 255.0) * 2.0 - 1.0,
            ];
            let nlen = math3::length(raw);
            if !nlen.is_finite() || nlen < 0.05 { continue; }
            let Some(wp) = unproject_reversed_z(px, py, width, height, d, inv_vp) else { continue };
            valid[bi] = true; normals[bi] = math3::scale(raw, 1.0 / nlen); world_pos[bi] = wp; dids[bi] = did;
        }
    }

    let cos_crease = dmath::cos(cfg.dihedral_crease_deg.clamp(1.0, 179.0).to_radians());
    let (mut interior, mut crease_mask) = (vec![false; b_len], vec![false; b_len]);
    for ly in 1..bh.saturating_sub(1) {
        for lx in 1..bw.saturating_sub(1) {
            let bi = ly * bw + lx;
            if !valid[bi] { continue; }
            let nbrs = [bi - 1, bi + 1, bi - bw, bi + bw];
            if nbrs.iter().any(|&ni| !valid[ni] || dids[ni] != dids[bi]) { continue; }
            let (p0, n0) = (world_pos[bi], normals[bi]);
            let (mut dists, mut poff, mut crease) = ([0.0f32; 4], [0.0f32; 4], false);
            for (k, &ni) in nbrs.iter().enumerate() {
                let dp = math3::sub(world_pos[ni], p0);
                dists[k] = math3::length(dp) * 1000.0;
                poff[k] = math3::dot(dp, n0).abs() * 1000.0;
                if math3::dot(n0, normals[ni]) <= cos_crease { crease = true; }
            }
            let max_d = cfg.depth_jump_mm.max(3.0 * median4(dists));
            if (0..4).any(|k| poff[k] > cfg.depth_jump_mm || dists[k] > max_d) { continue; }
            if crease { crease_mask[bi] = true; } else { interior[bi] = true; }
        }
    }

    let raking = build_raking_lights(width, height, inv_vp);
    let (mut fine_grad, mut orient_deg) = (vec![0.0f32; b_len], vec![0.0f32; b_len]);
    for ly in 1..bh.saturating_sub(1) {
        for lx in 1..bw.saturating_sub(1) {
            let bi = ly * bw + lx;
            if !interior[bi] { continue; }
            let dnx = finite_diff_n(bi, bi - 1, bi + 1, &interior, &normals);
            let dny = finite_diff_n(bi, bi - bw, bi + bw, &interior, &normals);
            let gn = (math3::dot(dnx, dnx) + math3::dot(dny, dny)).sqrt();
            let (mut best_g, mut bdx, mut bdy) = (0.0f32, 0.0f32, 0.0f32);
            for &l in &raking {
                let (ix, iy) = (math3::dot(dnx, l), math3::dot(dny, l));
                let g = (ix * ix + iy * iy).sqrt();
                if g > best_g { best_g = g; bdx = ix; bdy = iy; }
            }
            fine_grad[bi] = gn.max(best_g);
            if best_g > 1e-6 { orient_deg[bi] = fold_angle_180(dmath::atan2(-bdx, bdy) * (180.0 / PI)); }
        }
    }

    let (mut rmap, mut jumps, mut cands, mut hist) = (vec![0.0f32; n_px], Vec::new(), Vec::new(), [0.0f32; 36]);
    let (mut max_jump, mut eval_px) = (0.0f32, 0u64);
    for py in ry0..ry1 {
        let ly = (py - by0) as usize;
        for px in rx0..rx1 {
            let (lx, gi) = ((px - bx0) as usize, py as usize * width as usize + px as usize);
            let bi = ly * bw + lx;
            if !interior[bi] { continue; }
            let Some(bg) = sample_coarse_bg(lx, ly, bw, bh, &interior, &fine_grad) else { continue };
            eval_px += 1;
            let rj = fine_grad[bi] / (bg + NORMAL_QUANT_EPS);
            rmap[gi] = rj;
            jumps.push(rj);
            max_jump = max_jump.max(rj);
            let excess = (rj - EXCESS_BASELINE).max(0.0);
            if excess > 0.0 {
                let ang = orient_deg[bi];
                hist[(dmath::floor(ang / 5.0) as usize).min(35)] += excess;
                cands.push((px, py, bi, rj, ang));
            }
        }
    }

    jumps.sort_by(f32::total_cmp);
    let p99 = percentile(&jumps, 0.99);
    let (linear_band, dom_angle, forb_ratio) = summarize_histogram(&hist, cfg.forbidden_angle_band_deg);
    cands.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.1.cmp(&b.1)).then(a.0.cmp(&b.0)));
    let mut hotspots: Vec<RidgeHotspot> = Vec::new();
    for (px, py, bi, rj, ang) in cands {
        if hotspots.len() >= 3 { break; }
        if !hotspots.iter().any(|h| {
            let (dx, dy) = (h.pixel[0] as i64 - px as i64, h.pixel[1] as i64 - py as i64);
            dx * dx + dy * dy < 36
        }) {
            hotspots.push(RidgeHotspot { pixel: [px, py], world_pos: world_pos[bi], draw_id: dids[bi], ridge_jump: rj, orientation_deg: ang });
        }
    }

    let ascii_heatmap = build_ascii_heatmap(width, &rmap, (rx0, ry0, rx1, ry1), cfg.max_ridge_jump_limit.max(1.0));
    let mut failures = Vec::new();
    if max_jump > cfg.max_ridge_jump_limit {
        failures.push(format!("max_ridge_jump {:.2} exceeds limit {:.2}", max_jump, cfg.max_ridge_jump_limit));
    }
    if max_jump > 2.5 && linear_band > cfg.linear_band_limit {
        failures.push(format!("linear_band_score {:.2} exceeds limit {:.2} at {:.1} deg", linear_band, cfg.linear_band_limit, dom_angle));
    }
    if let Some((center, hw)) = cfg.forbidden_angle_band_deg {
        if max_jump > 2.5 && forb_ratio > cfg.linear_band_limit {
            failures.push(format!("forbidden_band_energy_ratio {:.2} exceeds limit {:.2} in {:.1}+/-{:.1} deg", forb_ratio, cfg.linear_band_limit, center, hw));
        }
    }

    let (excluded_crease_px, max_crease_run_px) = crate::passes::lit_shelf::crease_roi_stats(&crease_mask, bw, bx0, by0, (rx0, ry0, rx1, ry1));
    let excluded_crease_ratio = excluded_crease_px as f32 / (eval_px + excluded_crease_px).max(1) as f32;
    if let Some(lim) = cfg.max_interior_crease_ratio.filter(|&l| !l.is_finite() || excluded_crease_ratio > l) { failures.push(format!("excluded_crease_ratio {excluded_crease_ratio:.4} exceeds limit {lim:.4}")); }
    (SurfaceContinuityReport {
        evaluated_px: eval_px, max_ridge_jump: max_jump, p99_ridge_jump: p99, linear_band_score: linear_band,
        dominant_ridge_angle_deg: dom_angle, forbidden_band_energy_ratio: forb_ratio, orientation_histogram_36: hist,
        hotspots, ascii_heatmap, excluded_crease_px, excluded_crease_ratio, max_crease_run_px, passed: failures.is_empty(), failures,
    }, rmap)
}

/// Pure-CPU deterministic `PassKind::SurfaceContinuity` pass (handles unrigged props gracefully).
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let (pw, header_h, pos) = ((size / 2).clamp(64, 512), 22u32, &asset.geometry.positions);
    let (_, _, center, radius) = bounds_of_positions(pos);
    let dist = (radius / dmath::sin(17.5f32.to_radians())).max(0.25) * 1.28;
    let cfg = SurfaceContinuityConfig::default();
    let (front_c, front_rep) = render_panel(asset, pos, center, dist, 0.0, pw, "FRONT", &cfg);
    let (back_c, back_rep) = render_panel(asset, pos, center, dist, 180.0, pw, "BACK", &cfg);
    let worst = if back_rep.max_ridge_jump > front_rep.max_ridge_jump { &back_rep } else { &front_rep };
    let (out_w, out_h) = (pw.saturating_mul(2), header_h.saturating_add(pw));
    let mut board = Canvas::new(out_w, out_h, [12, 14, 20, 255]);
    board.blit(0, header_h, &front_c);
    board.blit(pw, header_h, &back_c);
    board.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, [68, 78, 96, 255]);
    board.draw_line_2d(pw as i32, header_h as i32, pw as i32, out_h as i32 - 1, [68, 78, 96, 255]);
    board.draw_text(6, 7, "SURFACE CONTINUITY", [240, 245, 252, 255], 1);
    let stats = format!("MAX:{:.2} P99:{:.2} {}", worst.max_ridge_jump, worst.p99_ridge_jump, if worst.passed { "PASS" } else { "FAIL" });
    let col = if worst.passed { [120, 230, 150, 255] } else { [245, 110, 100, 255] };
    board.draw_text((out_w as i32 - (stats.chars().count() as i32) * 6 - 6).max(6), 7, &stats, col, 1);
    let mut metrics = worst.to_json();
    metrics.set("front", front_rep.to_json());
    metrics.set("back", back_rep.to_json());
    SightPassOutput::from_canvas("surface_continuity", &board, metrics)
}

#[allow(clippy::too_many_arguments)]
fn render_panel(
    asset: &AssetIR, pos: &[[f32; 3]], center: [f32; 3], dist: f32,
    az_deg: f32, sz: u32, label: &str, cfg: &SurfaceContinuityConfig,
) -> (Canvas, SurfaceContinuityReport) {
    let (s_az, c_az) = dmath::sin_cos(az_deg.to_radians());
    let view = Mat4::look_at_rh(Vec3::new(center[0] + dist * s_az, center[1], center[2] + dist * c_az), Vec3::new(center[0], center[1], center[2]), Vec3::Y);
    let vp = Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), 1.0, (dist * 0.02).clamp(0.02, 0.25)) * view;
    let inv_vp = vp.inverse().unwrap_or(Mat4::IDENTITY);
    let n_px = (sz as usize) * (sz as usize);
    let (mut n_rgba, mut rev_d, mut dids) = (vec![0u8; n_px * 4], vec![0.0f32; n_px], vec![0u32; n_px]);
    let vnorms = compute_smooth_vertex_normals(pos, &asset.geometry.indices);
    rasterize_geonormals_revz(sz, &vp, pos, &vnorms, &asset.geometry.indices, &mut n_rgba, &mut rev_d, &mut dids);
    let (rep, rmap) = audit_with_map(sz, sz, &n_rgba, &rev_d, Some(&dids), &inv_vp.cols, cfg);
    let (mut canvas, lim) = (Canvas::new(sz, sz, [16, 18, 24, 255]), cfg.max_ridge_jump_limit.max(1.0));
    for py in 0..sz {
        for px in 0..sz {
            let idx = py as usize * sz as usize + px as usize;
            if dids[idx] == 0 { continue; }
            let t = (rmap[idx] / lim).clamp(0.0, 1.0);
            let c: Rgba8 = if t < 0.25 { let g = 90 + (t * 160.0) as u8; [g, g, g.saturating_add(12), 255] } else { heatmap_bgr(t) };
            canvas.put_pixel(px as i32, py as i32, c);
        }
    }
    canvas.draw_label_badge(4, 4, label, [240, 245, 252, 255], [10, 12, 18, 215]);
    (canvas, rep)
}

fn compute_smooth_vertex_normals(pos: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; pos.len()];
    for t in indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let n = math3::tri_normal(pos[a], pos[b], pos[c]);
        for i in [a, b, c] { acc[i] = math3::add(acc[i], n); }
    }
    acc.into_iter().map(|n| { let l = math3::length(n); if l > 1e-12 { math3::scale(n, 1.0 / l) } else { [0.0, 1.0, 0.0] } }).collect()
}

#[allow(clippy::too_many_arguments)]
fn rasterize_geonormals_revz(
    sz: u32, vp: &Mat4, pos: &[[f32; 3]], vnorms: &[[f32; 3]], indices: &[u32],
    normals_rgba: &mut [u8], rev_depth: &mut [f32], draw_ids: &mut [u32],
) {
    let fsz = sz as f32;
    let project = |p: [f32; 3]| -> Option<[f32; 3]> {
        let h = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0));
        if h.w <= 1e-5 || !h.w.is_finite() { return None; }
        let (inv_w, z) = (1.0 / h.w, h.z / h.w);
        (0.0..=1.0).contains(&z).then_some([((h.x * inv_w) * 0.5 + 0.5) * fsz, ((h.y * inv_w) * 0.5 + 0.5) * fsz, z])
    };
    for t in indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let (Some(s0), Some(s1), Some(s2)) = (project(pos[a]), project(pos[b]), project(pos[c])) else { continue };
        let area = edge2(s0, s1, s2);
        if area.abs() < 1e-5 || !area.is_finite() { continue; }
        let (p0, p1, p2, n0, n1, n2, inv_a) = if area > 0.0 {
            (s0, s1, s2, vnorms[a], vnorms[b], vnorms[c], 1.0 / area)
        } else {
            (s0, s2, s1, vnorms[a], vnorms[c], vnorms[b], -1.0 / area)
        };
        let min_x = dmath::floor(p0[0].min(p1[0]).min(p2[0])).max(0.0) as i32;
        let max_x = dmath::ceil(p0[0].max(p1[0]).max(p2[0])).min(fsz - 1.0) as i32;
        let min_y = dmath::floor(p0[1].min(p1[1]).min(p2[1])).max(0.0) as i32;
        let max_y = dmath::ceil(p0[1].max(p1[1]).max(p2[1])).min(fsz - 1.0) as i32;
        for py in min_y..=max_y {
            let (fy, row) = (py as f32 + 0.5, py as usize * sz as usize);
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = edge2(p1, p2, [fx, fy, 0.0]);
                if w0 < 0.0 { continue; }
                let w1 = edge2(p2, p0, [fx, fy, 0.0]);
                if w1 < 0.0 { continue; }
                let w2 = edge2(p0, p1, [fx, fy, 0.0]);
                if w2 < 0.0 { continue; }
                let (l0, l1, l2) = (w0 * inv_a, w1 * inv_a, w2 * inv_a);
                let (z, idx) = (l0 * p0[2] + l1 * p1[2] + l2 * p2[2], row + px as usize);
                if z <= rev_depth[idx] { continue; }
                rev_depth[idx] = z; draw_ids[idx] = 1;
                let n = math3::normalize([l0 * n0[0] + l1 * n1[0] + l2 * n2[0], l0 * n0[1] + l1 * n1[1] + l2 * n2[1], l0 * n0[2] + l1 * n1[2] + l2 * n2[2]]);
                let o = idx * 4;
                normals_rgba[o] = dmath::round((n[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                normals_rgba[o + 1] = dmath::round((n[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                normals_rgba[o + 2] = dmath::round((n[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                normals_rgba[o + 3] = 255;
            }
        }
    }
}

fn build_raking_lights(width: u32, height: u32, inv_vp: &[[f32; 4]; 4]) -> [[f32; 3]; 4] {
    let (cx, cy) = (width / 2, height / 2);
    let [right, up, back] = unproject_reversed_z(cx, cy, width, height, 0.5, inv_vp).and_then(|p0| {
        let px = unproject_reversed_z((cx + 1).min(width - 1), cy, width, height, 0.5, inv_vp)?;
        let py = unproject_reversed_z(cx, (cy + 1).min(height - 1), width, height, 0.5, inv_vp)?;
        let pn = unproject_reversed_z(cx, cy, width, height, 0.9, inv_vp)?;
        let (r, u, b) = (math3::normalize(math3::sub(px, p0)), math3::normalize(math3::sub(p0, py)), math3::normalize(math3::sub(pn, p0)));
        (math3::dot(r, r) > 0.5 && math3::dot(u, u) > 0.5 && math3::dot(b, b) > 0.5).then_some([r, u, b])
    }).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let mut dirs = [[0.0f32; 3]; 4];
    for (k, deg) in [0.0f32, 45.0, 90.0, 135.0].iter().enumerate() {
        let (s, c) = dmath::sin_cos(deg.to_radians());
        dirs[k] = math3::normalize(math3::add(math3::add(math3::scale(right, 0.96 * c), math3::scale(up, 0.96 * s)), math3::scale(back, 0.28)));
    }
    dirs
}

fn finite_diff_n(bi: usize, lo: usize, hi: usize, ok: &[bool], normals: &[[f32; 3]]) -> [f32; 3] {
    match (ok[lo], ok[hi]) {
        (true, true) => math3::scale(math3::sub(normals[hi], normals[lo]), 0.5),
        (true, false) => math3::sub(normals[bi], normals[lo]),
        (false, true) => math3::sub(normals[hi], normals[bi]),
        (false, false) => [0.0; 3],
    }
}

fn sample_coarse_bg(lx: usize, ly: usize, bw: usize, bh: usize, ok: &[bool], fine: &[f32]) -> Option<f32> {
    for rad in [9i32, 6i32, 3i32] {
        let diag = (rad * 7) / 10;
        let offs = [(rad, 0), (-rad, 0), (0, rad), (0, -rad), (diag, diag), (-diag, diag), (diag, -diag), (-diag, -diag)];
        let (mut vals, mut n) = ([0.0f32; 8], 0usize);
        for (dx, dy) in offs {
            let (nx, ny) = (lx as i32 + dx, ly as i32 + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
                let ni = ny as usize * bw + nx as usize;
                if ok[ni] { vals[n] = fine[ni]; n += 1; }
            }
        }
        if n >= 3 { vals[..n].sort_by(f32::total_cmp); return Some(vals[n / 2]); }
    }
    None
}

fn summarize_histogram(hist: &[f32; 36], forbidden: Option<(f32, f32)>) -> (f32, f32, f32) {
    let total: f32 = hist.iter().copied().sum();
    if total <= 1e-6 { return (0.0, 0.0, 0.0); }
    let (mut best_b, mut best_w) = (0usize, -1.0f32);
    for b in 0..36 {
        let w = hist[(b + 35) % 36] + hist[b] + hist[(b + 1) % 36];
        if w > best_w { best_w = w; best_b = b; }
    }
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    for off in [35usize, 0, 1] {
        let b = (best_b + off) % 36;
        let (s, c) = dmath::sin_cos((2.0 * (b as f32 + 0.5) * 5.0).to_radians());
        sx += hist[b] * c; sy += hist[b] * s;
    }
    let dom = fold_angle_180(dmath::atan2(sy, sx) * (90.0 / PI));
    let forb = forbidden.map_or(0.0, |(center, hw)| {
        let (c, hw) = (fold_angle_180(center), hw.max(0.0));
        let sum: f32 = hist.iter().enumerate().filter(|(b, _)| circ_dist_180((*b as f32 + 0.5) * 5.0, c) <= hw).map(|(_, &v)| v).sum();
        (sum / total).clamp(0.0, 1.0)
    });
    ((best_w / total).clamp(0.0, 1.0), dom, forb)
}

fn build_ascii_heatmap(width: u32, map: &[f32], roi: (u32, u32, u32, u32), scale: f32) -> String {
    let ((rx0, ry0, rx1, ry1), mut out) = (roi, String::with_capacity((ASCII_W + 1) * ASCII_H));
    let (rw, rh) = ((rx1 - rx0).max(1) as usize, (ry1 - ry0).max(1) as usize);
    for row in 0..ASCII_H {
        if row > 0 { out.push('\n'); }
        let y0 = ry0 as usize + (row * rh) / ASCII_H;
        let y1 = (ry0 as usize + ((row + 1) * rh) / ASCII_H).max(y0 + 1).min(ry1 as usize);
        for col in 0..ASCII_W {
            let x0 = rx0 as usize + (col * rw) / ASCII_W;
            let x1 = (rx0 as usize + ((col + 1) * rw) / ASCII_W).max(x0 + 1).min(rx1 as usize);
            let mut peak = 0.0f32;
            for y in y0..y1 { for x in x0..x1 { peak = peak.max(map[y * width as usize + x]); } }
            out.push(ASCII_RAMP[(dmath::round((peak / scale).clamp(0.0, 1.0) * 9.0) as usize).min(9)] as char);
        }
    }
    out
}

fn empty_report(failures: Vec<String>) -> SurfaceContinuityReport {
    SurfaceContinuityReport {
        evaluated_px: 0, max_ridge_jump: 0.0, p99_ridge_jump: 0.0, linear_band_score: 0.0,
        dominant_ridge_angle_deg: 0.0, forbidden_band_energy_ratio: 0.0, orientation_histogram_36: [0.0; 36],
        hotspots: Vec::new(), ascii_heatmap: String::new(), excluded_crease_px: 0, excluded_crease_ratio: 0.0, max_crease_run_px: 0, passed: failures.is_empty(), failures,
    }
}

pub(crate) fn clamp_roi(width: u32, height: u32, roi: Option<[u32; 4]>) -> (u32, u32, u32, u32) {
    match roi {
        Some([x0, y0, rw, rh]) => {
            let (xs, ys) = (x0.min(width), y0.min(height));
            (xs, ys, xs.saturating_add(rw).min(width), ys.saturating_add(rh).min(height))
        }
        None => (0, 0, width, height),
    }
}

#[inline]
fn fold_angle_180(deg: f32) -> f32 {
    let mut a = deg % 180.0;
    if a < 0.0 {
        a += 180.0;
    }
    if a >= 180.0 { 0.0 } else { a }
}
#[inline] fn circ_dist_180(a: f32, b: f32) -> f32 { let d = (a - b).abs() % 180.0; d.min(180.0 - d) }
#[inline] fn median4(mut v: [f32; 4]) -> f32 { v.sort_by(f32::total_cmp); 0.5 * (v[1] + v[2]) }
#[inline] fn edge2(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> f32 { (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0]) }
fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
}
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
#[path = "surface_continuity_tests.rs"]
mod tests;
