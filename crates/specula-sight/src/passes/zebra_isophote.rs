//! Class-A Zebra Stripes, Spherical Isophote & Multi-Scale Curvature Sensor (`S7-1`).
//!
//! Operates purely on CPU over `GeoNormals` + reversed-Z `Depth` + optional `DrawID` buffers:
//! 1. Reconstructs exact view vectors `V` (`Projection::Ortho` parallel ray vs `Perspective` via
//!    reversed-Z unprojection + `inv_view_proj`) and orients decoded `geo_normals` toward `V`.
//! 2. Erodes host masks adaptively away from hair/beard (`4 px`) vs lashes (`1-2 px`, `0-1 px` on
//!    `eye_macro`) so narrow eyelid and ear ROIs stay intact.
//! 3. Applies a continuous draw-ID & tangent-plane masked separable Gaussian pre-filter
//!    (`sigma_px = clamp(0.022 * minor_axis, 1.0, 1.55)` over `r = 3` where outer tap weights taper
//!    smoothly to `0` as `sigma_px -> 1.0`) to suppress 8-bit normal quantization with zero `64 px`
//!    step discontinuity and without smearing across silhouettes or draw boundaries.
//! 4. Evaluates `R = reflect(-V, N)` across 4 stripe families (H `R.y`, V `R.x`, `±45°`, and
//!    3-elevation spherical isophotes `dot(N, L_k)`) over whichever chords in `{3, 6, 12, 24} px`
//!    fit cleanly inside the valid continuous surface at each pixel, strictly above an explicit
//!    quantization floor (`local_turn >= 2.0 deg` and (`chord_turn >= 6.0 deg` or `|dH| >= 12 m^-1`)).
//! 5. Renders a deterministic 3-panel RGBA visualization (`H-ZEBRA | V/45 ISOPHOTE | CURVATURE KINK`).
//!
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`, zero prints).

use core::f32::consts::{FRAC_1_SQRT_2, PI};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::surface_continuity::{clamp_roi, unproject_reversed_z};
use crate::raster::{heatmap_bgr, Canvas, Projection, Rgba8};

const CHORDS: [usize; 4] = [3, 6, 12, 24];
const PREFILTER_RADIUS: i32 = 3;
const PAD_PX: u32 = 28;
const MAX_HOTSPOTS: usize = 6;
const FAMILY_NAMES: [&str; 4] = ["h_zebra", "v_zebra", "diag45_zebra", "isophote_3el"];
const BG: Rgba8 = [16, 18, 24, 255];
const BAR_BG: Rgba8 = [12, 14, 20, 255];
const DIVIDER: Rgba8 = [68, 78, 96, 255];
const BADGE_BG: Rgba8 = [10, 12, 18, 215];
const BADGE_FG: Rgba8 = [240, 245, 252, 255];

/// Configuration for [`audit_zebra_isophote`] and [`render_zebra_isophote_sheet`].
#[derive(Clone, Debug)]
pub struct ZebraIsophoteConfig {
    pub eye: [f32; 3], pub target: [f32; 3], pub projection: Projection, pub roi: Option<[u32; 4]>,
    pub allowed_draw_ids: Option<Vec<u32>>, pub hair_beard_draw_ids: Vec<u32>, pub lash_draw_ids: Vec<u32>,
    pub hair_beard_erode_px: u32, pub lash_erode_px: u32, pub depth_jump_mm: f32, pub stripe_frequency: f32,
    pub min_local_turn_deg: f32, pub min_chord_turn_deg: f32, pub min_delta_h_m_inv: f32,
    pub max_kink_deg_limit: f32, pub p99_kink_deg_limit: f32, pub max_spacing_collapse_limit: f32,
    pub max_delta_h_p99_limit: f32, pub max_kink_area_pct: f32,
    pub exempt_mask: Option<Vec<bool>>,
}
impl Default for ZebraIsophoteConfig {
    fn default() -> Self {
        Self {
            eye: [0.0, 0.0, 1.0], target: [0.0; 3],
            projection: Projection::Perspective { fov_y_deg: 35.0, near: 0.05, far: 100.0 },
            roi: None, allowed_draw_ids: None, hair_beard_draw_ids: Vec::new(), lash_draw_ids: Vec::new(),
            hair_beard_erode_px: 4, lash_erode_px: 2, depth_jump_mm: 8.0, stripe_frequency: 12.0,
            min_local_turn_deg: 2.0, min_chord_turn_deg: 6.0, min_delta_h_m_inv: 12.0,
            max_kink_deg_limit: 16.0, p99_kink_deg_limit: 8.0, max_spacing_collapse_limit: 4.5,
            max_delta_h_p99_limit: 48.0, max_kink_area_pct: 3.0, exempt_mask: None,
        }
    }
}
impl ZebraIsophoteConfig {
    /// Preset tuned for narrow eyelid / eye-macro ROIs (`lash_erode_px = 1`).
    pub fn eye_macro(eye: [f32; 3], target: [f32; 3], projection: Projection) -> Self {
        Self { eye, target, projection, lash_erode_px: 1, ..Self::default() }
    }
}

/// One localized Zebra / Isophote / Curvature kink hotspot.
#[derive(Clone, Debug, PartialEq)]
pub struct ZebraHotspot {
    pub pixel: [u32; 2], pub uv: [f32; 2], pub world_pos: [f32; 3], pub draw_id: u32,
    pub kink_deg: f32, pub delta_h_m_inv: f32, pub spacing_collapse: f32, pub chord_px: u32, pub family: String,
}
impl ZebraHotspot {
    pub fn to_json(&self) -> Json {
        Json::obj([("pixel", Json::arr([Json::from(self.pixel[0]), Json::from(self.pixel[1])])), ("uv", Json::arr([Json::from(rn(self.uv[0], 1e4)), Json::from(rn(self.uv[1], 1e4))])), ("world_pos", Json::arr(self.world_pos.map(|v| Json::from(rn(v, 1e4))))), ("draw_id", Json::from(self.draw_id)), ("kink_deg", Json::from(rn(self.kink_deg, 100.0))), ("delta_h_m_inv", Json::from(rn(self.delta_h_m_inv, 100.0))), ("spacing_collapse", Json::from(rn(self.spacing_collapse, 100.0))), ("chord_px", Json::from(self.chord_px)), ("family", Json::from(self.family.as_str()))])
    }
}

/// Quantitative report returned by [`audit_zebra_isophote`] and [`render_zebra_isophote_sheet`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZebraIsophoteReport {
    pub evaluated_px: u64, pub exempt_crease_px: u64, pub valid_roi_minor_axis_px: u32, pub prefilter_sigma: f32, pub prefilter_radius: u32,
    pub flipped_normal_px: u64, pub chords_evaluated: [u64; 4], pub max_kink_deg: f32, pub p99_kink_deg: f32,
    pub max_delta_h_m_inv: f32, pub p99_delta_h_m_inv: f32, pub max_spacing_collapse: f32, pub kink_area_pct: f32,
    pub family_peak_scores: [f32; 4], pub hotspots: Vec<ZebraHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl ZebraIsophoteReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("evaluated_px", Json::from(self.evaluated_px)), ("exempt_crease_px", Json::from(self.exempt_crease_px)), ("valid_roi_minor_axis_px", Json::from(self.valid_roi_minor_axis_px)), ("prefilter_sigma", Json::from(rn(self.prefilter_sigma, 1e4))), ("prefilter_radius", Json::from(self.prefilter_radius)), ("flipped_normal_px", Json::from(self.flipped_normal_px)), ("chords_evaluated", Json::arr(self.chords_evaluated.map(Json::from))), ("max_kink_deg", Json::from(rn(self.max_kink_deg, 100.0))), ("p99_kink_deg", Json::from(rn(self.p99_kink_deg, 100.0))), ("max_delta_h_m_inv", Json::from(rn(self.max_delta_h_m_inv, 100.0))), ("p99_delta_h_m_inv", Json::from(rn(self.p99_delta_h_m_inv, 100.0))), ("max_spacing_collapse", Json::from(rn(self.max_spacing_collapse, 100.0))), ("kink_area_pct", Json::from(rn(self.kink_area_pct, 1000.0))), ("family_peak_scores", Json::obj([("h_zebra", Json::from(rn(self.family_peak_scores[0], 100.0))), ("v_zebra", Json::from(rn(self.family_peak_scores[1], 100.0))), ("diag45_zebra", Json::from(rn(self.family_peak_scores[2], 100.0))), ("isophote_3el", Json::from(rn(self.family_peak_scores[3], 100.0)))])), ("hotspots", Json::arr(self.hotspots.iter().map(ZebraHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str()))))])
    }
}

struct ZebraField {
    bx0: u32, by0: u32, bw: usize, bh: usize, valid: Vec<bool>,
    smooth_n: Vec<[f32; 3]>, refl_xy: Vec<[f32; 2]>, iso: Vec<[f32; 3]>, kink_map: Vec<f32>,
}

/// Audits `geo_normals` + reversed-Z `depth` for Zebra / Isophote / multi-scale curvature kinks.
pub fn audit_zebra_isophote(
    width: u32, height: u32, geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: Option<&[u32]>, inv_view_proj: &[[f32; 4]; 4], cfg: &ZebraIsophoteConfig,
) -> ZebraIsophoteReport {
    audit_zebra_isophote_with_exempt(width, height, geo_normals_rgba, depth, draw_ids, inv_view_proj, cfg.exempt_mask.as_deref(), cfg)
}

/// Audits `geo_normals` + reversed-Z `depth` with an optional pixel-level intentional-crease
/// `exempt_mask` (populated from `EXEMPT_CREASE_LOOPS` so anatomical creases are exempt from
/// smoothness ceilings while non-exempt regions are audited at full sensitivity).
#[allow(clippy::too_many_arguments)]
pub fn audit_zebra_isophote_with_exempt(
    width: u32, height: u32, geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: Option<&[u32]>, inv_view_proj: &[[f32; 4]; 4], exempt_mask: Option<&[bool]>, cfg: &ZebraIsophoteConfig,
) -> ZebraIsophoteReport {
    analyze_zebra(width, height, geo_normals_rgba, depth, draw_ids, inv_view_proj, exempt_mask, cfg).0
}

/// Pure-CPU renderer producing the 3-panel RGBA visualization (`H-ZEBRA | V/45 ISOPHOTE |
/// CURVATURE KINK HEATMAP`) alongside the exact [`ZebraIsophoteReport`].
#[allow(clippy::too_many_arguments)]
pub fn render_zebra_isophote_sheet(
    width: u32, height: u32, geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: Option<&[u32]>, inv_view_proj: &[[f32; 4]; 4], cfg: &ZebraIsophoteConfig, title: &str,
) -> (Canvas, ZebraIsophoteReport) {
    let (rep, field) = analyze_zebra(width, height, geo_normals_rgba, depth, draw_ids, inv_view_proj, cfg.exempt_mask.as_deref(), cfg);
    let (pw, ph, header_h) = (width.clamp(1, 1365), height.clamp(1, 2048), 22u32);
    let (mut p_h, mut p_vi, mut p_kink) = (Canvas::new(pw, ph, BG), Canvas::new(pw, ph, BG), Canvas::new(pw, ph, BG));
    let (freq, kink_scale) = (cfg.stripe_frequency.clamp(2.0, 48.0), cfg.max_kink_deg_limit.max(4.0));
    if let Some(f) = field {
        let l_key = math3::normalize([0.28, 0.72, 0.64]);
        for ly in 0..f.bh {
            let py = f.by0 + ly as u32; if py >= ph { continue; }
            for lx in 0..f.bw {
                let (px, bi) = (f.bx0 + lx as u32, ly * f.bw + lx);
                if px >= pw || !f.valid[bi] { continue; }
                let (rx, ry) = (f.refl_xy[bi][0], f.refl_xy[bi][1]);
                let (hb, vb, db) = (zebra_band(ry * freq), zebra_band(rx * freq), zebra_band((rx + ry) * FRAC_1_SQRT_2 * freq * 0.85));
                let iso_l = f.iso[bi].iter().fold(0.0f32, |m, &v| m.max(1.0 - (dmath::sin(v * 6.0 * PI).abs() * 5.0).min(1.0)));
                p_h.put_pixel(px as i32, py as i32, rgb_f(hb, hb * 0.98, hb * 0.94));
                p_vi.put_pixel(px as i32, py as i32, rgb_f(0.58 * vb + 0.30 * db + 0.12 * iso_l, 0.56 * vb + 0.34 * db + 0.20 * iso_l, 0.64 * vb + 0.24 * db + 0.28 * iso_l));
                let k = f.kink_map[bi];
                let kc = if k <= 0.01 { let s = (0.28 + 0.58 * math3::dot(f.smooth_n[bi], l_key).abs()).clamp(0.18, 0.90); rgb_f(s * 0.86, s * 0.88, s * 0.92) } else { heatmap_bgr((k / kink_scale).clamp(0.0, 1.0)) };
                p_kink.put_pixel(px as i32, py as i32, kc);
            }
        }
    }
    p_h.draw_label_badge(4, 4, "01 H-ZEBRA", BADGE_FG, BADGE_BG);
    p_vi.draw_label_badge(4, 4, "02 V/45 ISOPHOTE", BADGE_FG, BADGE_BG);
    p_kink.draw_label_badge(4, 4, "03 CURVATURE KINK", BADGE_FG, BADGE_BG);
    let (out_w, out_h) = (pw.saturating_mul(3), header_h.saturating_add(ph));
    let mut board = Canvas::new(out_w, out_h, BAR_BG);
    board.blit(0, header_h, &p_h); board.blit(pw, header_h, &p_vi); board.blit(pw * 2, header_h, &p_kink);
    board.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);
    board.draw_line_2d(pw as i32, header_h as i32, pw as i32, out_h as i32 - 1, DIVIDER);
    board.draw_line_2d((pw * 2) as i32, header_h as i32, (pw * 2) as i32, out_h as i32 - 1, DIVIDER);
    board.draw_text(6, 7, if title.trim().is_empty() { "ZEBRA / ISOPHOTE / CURVATURE" } else { title }, BADGE_FG, 1);
    let st = format!("KINK:{:.1} P99:{:.1} DH:{:.0} {}", rep.max_kink_deg, rep.p99_kink_deg, rep.p99_delta_h_m_inv, if rep.passed { "PASS" } else { "FAIL" });
    board.draw_text((out_w as i32 - (st.chars().count() as i32) * 6 - 6).max(6), 7, &st, if rep.passed { [120, 230, 150, 255] } else { [245, 110, 100, 255] }, 1);
    (board, rep)
}

#[allow(clippy::too_many_arguments)]
fn analyze_zebra(
    width: u32, height: u32, geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: Option<&[u32]>, inv_vp: &[[f32; 4]; 4], exempt_mask: Option<&[bool]>, cfg: &ZebraIsophoteConfig,
) -> (ZebraIsophoteReport, Option<ZebraField>) {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || geo_normals_rgba.len() < n_px.saturating_mul(4) || depth.len() < n_px || draw_ids.is_some_and(|d| d.len() < n_px) || exempt_mask.is_some_and(|m| m.len() < n_px) {
        return (fail_report("invalid_buffer_dimensions"), None);
    }
    if !cfg_is_finite(cfg) { return (fail_report("non_finite_config"), None); }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return (fail_report("empty_or_oob_roi"), None); }
    let ((cam_r, cam_u, cam_b), is_ortho) = (camera_basis(cfg.eye, cfg.target), matches!(cfg.projection, Projection::Ortho { .. }));
    let ((bx0, by0), (bx1, by1)) = ((rx0.saturating_sub(PAD_PX), ry0.saturating_sub(PAD_PX)), (rx1.saturating_add(PAD_PX).min(width), ry1.saturating_add(PAD_PX).min(height)));
    let ((bw, bh), b_len) = (((bx1 - bx0) as usize, (by1 - by0) as usize), ((bx1 - bx0) * (by1 - by0)) as usize);
    let (mut hair_s, mut lash_s) = (vec![false; b_len], vec![false; b_len]);
    if let Some(darr) = draw_ids {
        for ly in 0..bh { for lx in 0..bw {
            let (d, bi) = (darr[(by0 as usize + ly) * width as usize + bx0 as usize + lx], ly * bw + lx);
            if d == 0 { continue; }
            hair_s[bi] = cfg.hair_beard_draw_ids.contains(&d);
            lash_s[bi] = cfg.lash_draw_ids.contains(&d);
        } }
    }
    let (hair_ex, lash_ex) = (
        dilate_disk(&hair_s, bw, bh, cfg.hair_beard_erode_px.min(64) as usize),
        dilate_disk(&lash_s, bw, bh, cfg.lash_erode_px.min(64) as usize),
    );
    let (mut valid, mut raw_n, mut view_v, mut wpos, mut dids) = (vec![false; b_len], vec![[0.0f32; 3]; b_len], vec![cam_b; b_len], vec![[0.0f32; 3]; b_len], vec![0u32; b_len]);
    let (mut flipped_px, mut exempt_px, mut vx0, mut vy0, mut vx1, mut vy1, mut any_roi) = (0u64, 0u64, width, height, 0u32, 0u32, false);
    for ly in 0..bh {
        let py = by0 + ly as u32;
        for lx in 0..bw {
            let (px, bi) = (bx0 + lx as u32, ly * bw + lx);
            if hair_ex[bi] || lash_ex[bi] { continue; }
            let gi = py as usize * width as usize + px as usize; let d = depth[gi];
            if exempt_mask.is_some_and(|m| m[gi]) {
                if px >= rx0 && px < rx1 && py >= ry0 && py < ry1 && d.is_finite() && d > 1e-6 && d <= 1.0 { exempt_px += 1; }
                continue;
            }
            if !d.is_finite() || d <= 1e-6 || d > 1.0 { continue; }
            let did = draw_ids.map_or(1, |arr| arr[gi]);
            if (draw_ids.is_some() && did == 0) || cfg.allowed_draw_ids.as_ref().is_some_and(|a| !a.contains(&did)) { continue; }
            let o = gi * 4;
            let n0 = [f32::from(geo_normals_rgba[o]) / 255.0 * 2.0 - 1.0, f32::from(geo_normals_rgba[o + 1]) / 255.0 * 2.0 - 1.0, f32::from(geo_normals_rgba[o + 2]) / 255.0 * 2.0 - 1.0];
            let nl = math3::length(n0); if !nl.is_finite() || nl < 0.05 { continue; }
            let Some(wp) = unproject_reversed_z(px, py, width, height, d, inv_vp) else { continue };
            let v = if is_ortho { cam_b } else { let dv = math3::sub(cfg.eye, wp); let vl = math3::length(dv); if !vl.is_finite() || vl <= 1e-6 { continue; } math3::scale(dv, 1.0 / vl) };
            let (mut n, in_roi) = (math3::scale(n0, 1.0 / nl), px >= rx0 && px < rx1 && py >= ry0 && py < ry1);
            let ndv = math3::dot(n, v);
            if ndv < -0.15 {
                n = math3::scale(n, -1.0);
                if in_roi { flipped_px += 1; }
                if -ndv < 0.28 { continue; }
            } else if ndv < 0.28 { continue; }
            valid[bi] = true; raw_n[bi] = n; view_v[bi] = v; wpos[bi] = wp; dids[bi] = did;
            if in_roi { any_roi = true; vx0 = vx0.min(px); vy0 = vy0.min(py); vx1 = vx1.max(px + 1); vy1 = vy1.max(py + 1); }
        }
    }
    let minor_axis = if any_roi { (vx1 - vx0).min(vy1 - vy0) } else { 0 };
    let (sigma, radius) = (continuous_prefilter_sigma(minor_axis), PREFILTER_RADIUS);
    let steps: Vec<f32> = (0..b_len).map(|bi| if !valid[bi] { cfg.depth_jump_mm } else { local_step_mm(bi % bw, bi / bw, bw, bh, &valid, &wpos, &dids, cfg.depth_jump_mm) }).collect();
    let smooth_n = prefilter_normals(bw, bh, &valid, &raw_n, &view_v, &wpos, &dids, &steps, sigma, radius, cfg.depth_jump_mm);
    let iso_lights = build_isophote_lights(cam_r, cam_u, cam_b);
    let (mut refl_xy, mut iso) = (vec![[0.0f32; 2]; b_len], vec![[0.0f32; 3]; b_len]);
    for bi in 0..b_len {
        if !valid[bi] { continue; }
        let (n, v) = (smooth_n[bi], view_v[bi]);
        let r = math3::normalize(math3::sub(math3::scale(n, 2.0 * math3::dot(n, v)), v));
        refl_xy[bi] = [math3::dot(r, cam_r), math3::dot(r, cam_u)];
        iso[bi] = [math3::dot(n, iso_lights[0]), math3::dot(n, iso_lights[1]), math3::dot(n, iso_lights[2])];
    }

    let step_ok = precompute_axis_runs(bw, bh, &valid, &smooth_n, &wpos, &dids, &steps, cfg.depth_jump_mm);
    let (mut kink_map, mut kinks, mut dhs, mut cands) = (vec![0.0f32; b_len], Vec::new(), Vec::new(), Vec::new());
    let (mut eval_px, mut kink_px, mut chords_eval, mut max_kink, mut max_dh, mut max_coll, mut fam_peaks) = (0u64, 0u64, [0u64; 4], 0.0f32, 0.0f32, 1.0f32, [0.0f32; 4]);
    const AXES: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (1, -1)];
    for py in ry0..ry1 {
        let ly = (py - by0) as usize;
        for px in rx0..rx1 {
            let (lx, bi) = ((px - bx0) as usize, ly * bw + (px - bx0) as usize);
            if !valid[bi] { continue; }
            let (mut any_ch, mut pk_k, mut pk_dh, mut pk_col, mut pk_c, mut pk_fam) = (false, 0.0f32, 0.0f32, 1.0f32, 0u32, 0usize);
            for (ci, &ch) in CHORDS.iter().enumerate() {
                if ci == 3 && steps[bi] < 0.50 { continue; }
                let mut ch_hit = false;
                for (ai, &(dx, dy)) in AXES.iter().enumerate() {
                    let s = if ai < 2 { ch } else { dmath::round(ch as f32 * FRAC_1_SQRT_2).max(2.0) as usize };
                    if step_ok[ai].0[bi] < s || step_ok[ai].1[bi] < s { continue; }
                    let sh = (s / 2).max(1);
                    let at = |k: i32| ((ly as i32 + dy * k) as usize) * bw + ((lx as i32 + dx * k) as usize);
                    let (im2, im1, ip1, ip2) = (at(-(s as i32)), at(-(sh as i32)), at(sh as i32), at(s as i32));
                    let Some((dh, local_turn, d_m1, d_p1, asym)) = kink_delta_h(&wpos, &smooth_n, [im2, im1, bi, ip1, ip2]) else { continue };
                    let chord_turn = angle_deg(smooth_n[im2], smooth_n[im1]) + angle_deg(smooth_n[im1], smooth_n[bi])
                        + angle_deg(smooth_n[bi], smooth_n[ip1]) + angle_deg(smooth_n[ip1], smooth_n[ip2]);
                    // Reject asymmetric grazing foreshortening on every chord; on coarser chords
                    // (`ch = 6/12/24`) bound total stencil turn so macro smooth features don't alias.
                    let ct_lim = match ci { 1 => 36.0, 2 => 16.0, 3 => 14.0, _ => 999.0 };
                    if asym > 2.2 || (ci > 0 && chord_turn > ct_lim) { continue; }
                    ch_hit = true; any_ch = true;
                    if local_turn < cfg.min_local_turn_deg || (chord_turn < cfg.min_chord_turn_deg && dh < cfg.min_delta_h_m_inv) { continue; }
                    // Reflection vector R doubles normal discontinuities; normalize macro `dh` to 1 mm ref pixel.
                    let (z_kink, dh_eff) = ((2.0 * local_turn).min(180.0), dh * (steps[bi] / 1.0).min(1.0));
                    let (coll, fam, f_scores) = eval_stripe_families(im1, bi, ip1, d_m1, d_p1, &refl_xy, &iso);
                    for k in 0..4 { fam_peaks[k] = fam_peaks[k].max(f_scores[k] * z_kink); }
                    if z_kink > pk_k { pk_k = z_kink; pk_c = ch as u32; pk_fam = fam; }
                    pk_dh = pk_dh.max(dh_eff);
                    if z_kink >= cfg.p99_kink_deg_limit { pk_col = pk_col.max(coll); }
                }
                if ch_hit { chords_eval[ci] += 1; }
            }
            if !any_ch { continue; }
            eval_px += 1; kink_map[bi] = pk_k; kinks.push(pk_k); dhs.push(pk_dh);
            max_kink = max_kink.max(pk_k); max_dh = max_dh.max(pk_dh); max_coll = max_coll.max(pk_col);
            if pk_k >= cfg.p99_kink_deg_limit * 0.75 { kink_px += 1; cands.push((px, py, bi, pk_k, pk_dh, pk_col, pk_c, pk_fam)); }
        }
    }

    kinks.sort_by(f32::total_cmp); dhs.sort_by(f32::total_cmp);
    let (p99_kink, p99_dh, kink_area_pct) = (percentile(&kinks, 0.99), percentile(&dhs, 0.99), if eval_px > 0 { (kink_px as f32 / eval_px as f32) * 100.0 } else { 0.0 });
    cands.sort_by(|a, b| b.3.total_cmp(&a.3).then_with(|| a.1.cmp(&b.1)).then_with(|| a.0.cmp(&b.0)));
    let mut hotspots: Vec<ZebraHotspot> = Vec::new();
    for (px, py, bi, kd, dh, col, ch, fam) in cands {
        if hotspots.len() >= MAX_HOTSPOTS { break; }
        if !hotspots.iter().any(|h| { let (dx, dy) = (h.pixel[0] as i64 - px as i64, h.pixel[1] as i64 - py as i64); dx * dx + dy * dy < 36 }) {
            hotspots.push(ZebraHotspot { pixel: [px, py], uv: [(px as f32 + 0.5) / width as f32, (py as f32 + 0.5) / height as f32], world_pos: wpos[bi], draw_id: dids[bi], kink_deg: kd, delta_h_m_inv: dh, spacing_collapse: col, chord_px: ch, family: FAMILY_NAMES[fam].into() });
        }
    }
    let mut failures = Vec::new();
    if eval_px == 0 { failures.push("insufficient_subject_coverage: evaluated_px == 0".into()); }
    if max_kink > cfg.max_kink_deg_limit { failures.push(format!("max_kink_deg {max_kink:.2} > {:.2}", cfg.max_kink_deg_limit)); }
    if p99_kink > cfg.p99_kink_deg_limit { failures.push(format!("p99_kink_deg {p99_kink:.2} > {:.2}", cfg.p99_kink_deg_limit)); }
    if p99_dh > cfg.max_delta_h_p99_limit { failures.push(format!("p99_delta_h_m_inv {p99_dh:.2} > {:.2}", cfg.max_delta_h_p99_limit)); }
    if max_coll > cfg.max_spacing_collapse_limit && max_kink >= cfg.p99_kink_deg_limit { failures.push(format!("max_spacing_collapse {max_coll:.2} > {:.2}", cfg.max_spacing_collapse_limit)); }
    if kink_area_pct > cfg.max_kink_area_pct { failures.push(format!("kink_area_pct {kink_area_pct:.2} > {:.2}", cfg.max_kink_area_pct)); }
    let rep = ZebraIsophoteReport {
        evaluated_px: eval_px, exempt_crease_px: exempt_px, valid_roi_minor_axis_px: minor_axis, prefilter_sigma: sigma, prefilter_radius: radius as u32,
        flipped_normal_px: flipped_px, chords_evaluated: chords_eval, max_kink_deg: max_kink, p99_kink_deg: p99_kink,
        max_delta_h_m_inv: max_dh, p99_delta_h_m_inv: p99_dh, max_spacing_collapse: max_coll, kink_area_pct,
        family_peak_scores: fam_peaks, hotspots, passed: failures.is_empty(), failures,
    };
    (rep, Some(ZebraField { bx0, by0, bw, bh, valid, smooth_n, refl_xy, iso, kink_map }))
}

#[inline]
fn continuous_prefilter_sigma(minor_axis_px: u32) -> f32 {
    (0.022 * minor_axis_px as f32).clamp(1.0, 1.55)
}

fn separable_gaussian_taps_r3(sigma: f32) -> [f32; 4] {
    let inv_2s2 = 0.5 / (sigma * sigma);
    let mut w = [1.0f32, dmath::exp(-inv_2s2), dmath::exp(-4.0 * inv_2s2), dmath::exp(-9.0 * inv_2s2)];
    let sum = w[0] + 2.0 * (w[1] + w[2] + w[3]);
    for tap in &mut w { *tap /= sum; }
    w
}

#[allow(clippy::too_many_arguments)]
fn prefilter_normals(
    bw: usize, bh: usize, valid: &[bool], raw_n: &[[f32; 3]], view_v: &[[f32; 3]],
    wpos: &[[f32; 3]], dids: &[u32], steps: &[f32], sigma: f32, r: i32, depth_jump_mm: f32,
) -> Vec<[f32; 3]> {
    let (mut out, taps, r_clamped) = (raw_n.to_vec(), separable_gaussian_taps_r3(sigma), r.clamp(1, 3));
    let w0 = taps[0] * taps[0];
    for ly in 0..bh { for lx in 0..bw {
        let bi = ly * bw + lx; if !valid[bi] { continue; }
        let (p0, n0, d0, lim_base, mut acc) = (wpos[bi], raw_n[bi], dids[bi], 3.5 * steps[bi], math3::scale(raw_n[bi], w0));
        let check = |nx: i32, ny: i32, dist_px: f32| -> Option<(usize, f32)> {
            if nx < 0 || ny < 0 || nx >= bw as i32 || ny >= bh as i32 { return None; }
            let ni = ny as usize * bw + nx as usize;
            if !valid[ni] || dids[ni] != d0 { return None; }
            let dp = math3::sub(wpos[ni], p0);
            let dmm = math3::length(dp) * 1000.0;
            let oop_lim = depth_jump_mm.min(2.0 * steps[bi].min(steps[ni]));
            (math3::dot(dp, n0).abs() * 1000.0 <= oop_lim && dmm <= lim_base * dist_px).then_some((ni, dmm))
        };
        // Normalized separable kernel w(|dx|)*w(|dy|) with symmetric-pair 3D chord-ratio interpolation.
        for dy in 0..=r_clamped {
            for dx in -r_clamped..=r_clamped {
                if dy == 0 && dx <= 0 { continue; }
                let pair_w = 2.0 * taps[dx.unsigned_abs() as usize] * taps[dy.unsigned_abs() as usize];
                if pair_w <= 1e-7 { continue; }
                let dist_px = ((dx * dx + dy * dy) as f32).sqrt().max(1.0);
                let (Some((np, dp)), Some((nm, dm))) = (check(lx as i32 + dx, ly as i32 + dy, dist_px), check(lx as i32 - dx, ly as i32 - dy, dist_px)) else { continue };
                let t = if dm + dp > 1e-6 { dm / (dm + dp) } else { 0.5 };
                let n_interp = math3::normalize(math3::lerp(raw_n[nm], raw_n[np], t));
                acc = math3::add(acc, math3::scale(n_interp, pair_w));
            }
        }
        let al = math3::length(acc);
        if al > 1e-6 && al.is_finite() { let sn = math3::scale(acc, 1.0 / al); out[bi] = if math3::dot(sn, view_v[bi]) < 0.0 { raw_n[bi] } else { sn }; }
    } }
    out
}

#[allow(clippy::too_many_arguments)]
fn precompute_axis_runs(
    bw: usize, bh: usize, valid: &[bool], normals: &[[f32; 3]], wpos: &[[f32; 3]], dids: &[u32], steps: &[f32], depth_jump_mm: f32,
) -> [(Vec<usize>, Vec<usize>); 4] {
    let n = bw * bh;
    let link = |a: usize, b: usize| -> bool {
        if !valid[a] || !valid[b] || dids[a] != dids[b] { return false; }
        let dp = math3::sub(wpos[b], wpos[a]);
        let s_min = steps[a].min(steps[b]);
        let oop_lim = depth_jump_mm.min(2.0 * s_min);
        math3::length(dp) * 1000.0 <= 3.5 * s_min
            && math3::dot(dp, normals[a]).abs() * 1000.0 <= oop_lim && math3::dot(dp, normals[b]).abs() * 1000.0 <= oop_lim
    };
    let sweep = |dx: i32, dy: i32| -> (Vec<usize>, Vec<usize>) {
        let (mut neg, mut pos) = (vec![0usize; n], vec![0usize; n]);
        for yi in 0..bh {
            let ly = if dy >= 0 { yi } else { bh - 1 - yi };
            for lx in 0..bw {
                let (px, py) = (lx as i32 - dx, ly as i32 - dy);
                if px >= 0 && py >= 0 && (px as usize) < bw && (py as usize) < bh && link(py as usize * bw + px as usize, ly * bw + lx) {
                    neg[ly * bw + lx] = neg[py as usize * bw + px as usize] + 1;
                }
            }
        }
        for yi in 0..bh {
            let ly = if dy >= 0 { bh - 1 - yi } else { yi };
            for lx in (0..bw).rev() {
                let (nx, ny) = (lx as i32 + dx, ly as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh && link(ly * bw + lx, ny as usize * bw + nx as usize) {
                    pos[ly * bw + lx] = pos[ny as usize * bw + nx as usize] + 1;
                }
            }
        }
        (neg, pos)
    };
    [sweep(1, 0), sweep(0, 1), sweep(1, 1), sweep(1, -1)]
}

/// 4-subsegment linear-curvature-invariant kink detector over `[im2, im1, bi, ip1, ip2]`:
/// cancels both constant curvature (spheres/cylinders) AND smooth linear curvature gradients
/// (triaxial ellipsoids/cheeks/fenders) while keeping full sensitivity on C0/C1 creases & shelves.
fn kink_delta_h(wpos: &[[f32; 3]], nrms: &[[f32; 3]], idx: [usize; 5]) -> Option<(f32, f32, f32, f32, f32)> {
    let dpc = math3::sub(wpos[idx[3]], wpos[idx[1]]);
    let lc = math3::length(dpc);
    let t_ref = (lc > 1e-6).then(|| {
        let uc = math3::scale(dpc, 1.0 / lc);
        let tc = math3::sub(uc, math3::scale(nrms[idx[2]], math3::dot(uc, nrms[idx[2]])));
        (math3::length(tc) > 1e-4).then(|| math3::normalize(tc))
    }).flatten();
    let seg = |a: usize, b: usize| -> Option<(f32, f32, f32)> {
        let dp = math3::sub(wpos[b], wpos[a]); let d = math3::length(dp);
        if d <= 1e-6 || !d.is_finite() { return None; }
        let (dir, nm, dn) = (t_ref.unwrap_or_else(|| math3::scale(dp, 1.0 / d)), math3::normalize(math3::add(nrms[a], nrms[b])), math3::sub(nrms[b], nrms[a]));
        let tm = math3::normalize(math3::sub(dir, math3::scale(nm, math3::dot(dir, nm))));
        let bm = math3::normalize(math3::cross(nm, tm));
        let k = if math3::dot(tm, tm) > 0.5 { math3::dot(dn, tm) / d } else { 0.0 };
        let t = if math3::dot(bm, bm) > 0.5 { math3::dot(dn, bm) / d } else { 0.0 };
        Some((d, k, t))
    };
    let ((dm2, km2, tm2), (dm1, km1, tm1), (dp1, kp1, tp1), (dp2, kp2, tp2)) =
        (seg(idx[0], idx[1])?, seg(idx[1], idx[2])?, seg(idx[2], idx[3])?, seg(idx[3], idx[4])?);
    let (span_in, span_out) = (0.5 * (dm1 + dp1), dm1 + dp1 + 0.5 * (dm2 + dp2));
    if span_out <= 1e-6 { return None; }
    let r = span_in / span_out;
    let (dk, dt) = ((kp1 - km1) - (kp2 - km2) * r, (tp1 - tm1) - (tp2 - tm2) * r);
    let dh = (dk * dk + dt * dt).sqrt();
    let asym = (dm2.max(dp2) / dm2.min(dp2).max(1e-6)).max(dm1.max(dp1) / dm1.min(dp1).max(1e-6));
    Some((dh, (dh * span_in) * (180.0 / PI), dm1, dp1, asym))
}

fn eval_stripe_families(im: usize, bi: usize, ip: usize, dl: f32, dr: f32, refl_xy: &[[f32; 2]], iso: &[[f32; 3]]) -> (f32, usize, [f32; 4]) {
    let half_span = 0.5 * (dl + dr);
    let sc = |fm: f32, f0: f32, fp: f32| -> (f32, f32) {
        // Dimensionless chord-normalized slopes: scale-invariant and bounded == 1.0 at smooth extrema.
        let (gl, gr) = ((f0 - fm) * (half_span / dl), (fp - f0) * (half_span / dr));
        let (al, ar, jump) = (gl.abs(), gr.abs(), (gr - gl).abs());
        let (peak, trough) = (al.max(ar), al.min(ar));
        let coll = if peak >= 0.12 { peak / (trough + 0.08) } else { 1.0 };
        (coll.max(1.0), (jump / (peak + 0.25)).clamp(0.0, 2.0))
    };
    let ((ch, sh), (cv, sv)) = (sc(refl_xy[im][1], refl_xy[bi][1], refl_xy[ip][1]), sc(refl_xy[im][0], refl_xy[bi][0], refl_xy[ip][0]));
    let dp = |i: usize| (refl_xy[i][0] + refl_xy[i][1]) * FRAC_1_SQRT_2;
    let dm = |i: usize| (refl_xy[i][0] - refl_xy[i][1]) * FRAC_1_SQRT_2;
    let ((cp, sp), (cm, sm)) = (sc(dp(im), dp(bi), dp(ip)), sc(dm(im), dm(bi), dm(ip)));
    let (cd, sd, mut ci, mut si) = (cp.max(cm), sp.max(sm), 1.0f32, 0.0f32);
    for k in 0..3 { let (ck, sk) = sc(iso[im][k], iso[bi][k], iso[ip][k]); ci = ci.max(ck); si = si.max(sk); }
    let (scores, colls, mut bf, mut bs, mut bc) = ([sh, sv, sd, si], [ch, cv, cd, ci], 0usize, -1.0f32, 1.0f32);
    for k in 0..4 { bc = bc.max(colls[k]); if scores[k] > bs { bs = scores[k]; bf = k; } }
    (bc, bf, scores)
}

#[allow(clippy::too_many_arguments)]
fn local_step_mm(lx: usize, ly: usize, bw: usize, bh: usize, valid: &[bool], wpos: &[[f32; 3]], dids: &[u32], fallback: f32) -> f32 {
    let (bi, mut ds, mut n) = (ly * bw + lx, [0.0f32; 4], 0usize);
    for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
        let (nx, ny) = (lx as i32 + dx, ly as i32 + dy);
        if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
            let ni = ny as usize * bw + nx as usize;
            if valid[ni] && dids[ni] == dids[bi] { ds[n] = math3::length(math3::sub(wpos[ni], wpos[bi])) * 1000.0; n += 1; }
        }
    }
    if n == 0 { fallback } else { ds[..n].sort_by(f32::total_cmp); ds[0] }
}

fn dilate_disk(src: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let r = r.min(64);
    if r == 0 || !src.iter().any(|&b| b) { return src.to_vec(); }
    let (mut out, ri, r2) = (vec![false; w * h], r as i32, (r * r) as i32);
    for y in 0..h as i32 { for x in 0..w as i32 {
        if !src[y as usize * w + x as usize] { continue; }
        for dy in -ri..=ri { let ny = y + dy; if ny < 0 || ny >= h as i32 { continue; }
            for dx in -ri..=ri { let nx = x + dx; if dx * dx + dy * dy <= r2 && nx >= 0 && nx < w as i32 { out[ny as usize * w + nx as usize] = true; } }
        }
    } }
    out
}

fn camera_basis(eye: [f32; 3], target: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let back = { let d = math3::sub(eye, target); let l = math3::length(d); if l.is_finite() && l > 1e-6 { math3::scale(d, 1.0 / l) } else { [0.0, 0.0, 1.0] } };
    let right = math3::normalize(math3::cross(if back[1].abs() > 0.99 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] }, back));
    (right, math3::normalize(math3::cross(back, right)), back)
}

fn build_isophote_lights(right: [f32; 3], up: [f32; 3], back: [f32; 3]) -> [[f32; 3]; 3] {
    let mk = |az: f32, el: f32| {
        let ((sa, ca), (se, ce)) = (dmath::sin_cos(az.to_radians()), dmath::sin_cos(el.to_radians()));
        math3::normalize(math3::add(math3::scale(math3::add(math3::scale(back, ca), math3::scale(right, sa)), ce), math3::scale(up, se)))
    };
    [mk(20.0, 15.0), mk(-25.0, 45.0), mk(10.0, 75.0)]
}

fn cfg_is_finite(c: &ZebraIsophoteConfig) -> bool {
    c.eye.iter().all(|v| v.is_finite()) && c.target.iter().all(|v| v.is_finite())
        && [c.depth_jump_mm, c.stripe_frequency, c.min_local_turn_deg, c.min_chord_turn_deg, c.min_delta_h_m_inv, c.max_kink_deg_limit, c.p99_kink_deg_limit, c.max_spacing_collapse_limit, c.max_delta_h_p99_limit, c.max_kink_area_pct].iter().all(|v| v.is_finite())
}

fn fail_report(msg: &str) -> ZebraIsophoteReport { ZebraIsophoteReport { passed: false, failures: vec![msg.into()], ..Default::default() } }
#[inline] fn angle_deg(a: [f32; 3], b: [f32; 3]) -> f32 { dmath::acos(math3::dot(a, b).clamp(-1.0, 1.0)) * (180.0 / PI) }
#[inline] fn zebra_band(phase: f32) -> f32 { ((dmath::sin(phase * PI) * 4.5).clamp(-1.0, 1.0) * 0.5 + 0.5) * 0.84 + 0.10 }
#[inline] fn rgb_f(r: f32, g: f32, b: f32) -> Rgba8 { [dmath::round(r.clamp(0.0, 1.0) * 255.0) as u8, dmath::round(g.clamp(0.0, 1.0) * 255.0) as u8, dmath::round(b.clamp(0.0, 1.0) * 255.0) as u8, 255] }
fn percentile(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "zebra_isophote_tests.rs"]
mod tests;
