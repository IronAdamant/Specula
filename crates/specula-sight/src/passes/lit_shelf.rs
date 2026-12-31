//! Cross-Modal Multi-Scale Lit-Luminance Shadow-Shelf Detector (`S7-2`).
//!
//! Builds a 3-scale normalized masked Gaussian pyramid (`sigma in {4, 10, 20} px`, accepting
//! same-`draw_id` non-exempt support whenever valid weight fraction `>= 0.65`) over live `pbr_rgba`
//! luma and co-located geometric shading `max(dot(N, L), 0)`. Flags a geometric shadow-shelf failure
//! ONLY where coarse lit dark-drop bands correlate with geometric normal steps (`corr(grad_sigma Luma,
//! grad_sigma(N.L)) > 0.55 && |grad_sigma(N.L)| >= 0.12`, monotonic along `-L_screen`), subtracting
//! smooth global curvature so spheres and smooth terminators never false-trigger. Uncorrelated cast
//! shadows and specular bands are reported separately as informational `cast_shadow_band_score`.
//!
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`, zero prints).

use std::collections::VecDeque;

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::surface_continuity::{clamp_roi, unproject_reversed_z};

const PYRAMID_SIGMAS: [usize; 3] = [4, 10, 20];
const MIN_SUPPORT_WEIGHT_FRAC: f32 = 0.65;
const MIN_SHELF_CLUSTER_PX: usize = 6;
const MAX_HOTSPOTS: usize = 6;

/// Configuration for [`audit_lit_shadow_shelf`].
#[derive(Clone, Debug)]
pub struct LitShelfConfig {
    pub sun_dir: [f32; 3], pub camera_right: [f32; 3], pub camera_up: [f32; 3], pub camera_back: Option<[f32; 3]>,
    pub roi: Option<[u32; 4]>, pub allowed_draw_ids: Option<Vec<u32>>, pub min_corr: f32, pub min_geo_grad: f32,
    pub min_lit_shelf_contrast: f32, pub max_geo_shelf_contrast_limit: f32, pub max_shelf_area_pct: f32,
    pub max_p99_coarse_geo_grad: f32, pub exempt_mask: Option<Vec<bool>>,
}

impl Default for LitShelfConfig {
    fn default() -> Self {
        Self {
            sun_dir: [0.17, 0.98, 0.10], camera_right: [1.0, 0.0, 0.0], camera_up: [0.0, 1.0, 0.0],
            camera_back: None, roi: None, allowed_draw_ids: None, min_corr: 0.55, min_geo_grad: 0.12,
            min_lit_shelf_contrast: 0.08, max_geo_shelf_contrast_limit: 0.22, max_shelf_area_pct: 1.5,
            max_p99_coarse_geo_grad: 0.18, exempt_mask: None,
        }
    }
}

/// One localized geometric shadow-shelf hotspot.
#[derive(Clone, Debug, PartialEq)]
pub struct LitShelfHotspot {
    pub pixel: [u32; 2], pub uv: [f32; 2], pub world_pos: [f32; 3], pub draw_id: u32,
    pub scale_sigma_px: u32, pub geo_shelf_contrast: f32, pub geo_grad: f32, pub correlation: f32,
}

impl LitShelfHotspot {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pixel", Json::arr([Json::from(self.pixel[0]), Json::from(self.pixel[1])])),
            ("uv", Json::arr([Json::from(rn(self.uv[0], 1e4)), Json::from(rn(self.uv[1], 1e4))])),
            ("world_pos", Json::arr(self.world_pos.map(|v| Json::from(rn(v, 1e4))))),
            ("draw_id", Json::from(self.draw_id)), ("scale_sigma_px", Json::from(self.scale_sigma_px)),
            ("geo_shelf_contrast", Json::from(rn(self.geo_shelf_contrast, 1e4))),
            ("geo_grad", Json::from(rn(self.geo_grad, 1e4))), ("correlation", Json::from(rn(self.correlation, 1e4))),
        ])
    }
}

/// Quantitative cross-modal shadow-shelf report returned by [`audit_lit_shadow_shelf`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LitShelfReport {
    pub evaluated_px: u64, pub exempt_crease_px: u64, pub shelf_px: u64, pub max_geo_shelf_contrast: f32, pub shelf_area_pct: f32,
    pub p99_coarse_geo_grad: f32, pub max_correlation: f32, pub cast_shadow_band_score: f32,
    pub cast_shadow_area_pct: f32, pub per_scale_max_contrast: [f32; 3],
    pub hotspots: Vec<LitShelfHotspot>, pub passed: bool, pub failures: Vec<String>,
}

impl LitShelfReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("evaluated_px", Json::from(self.evaluated_px)), ("exempt_crease_px", Json::from(self.exempt_crease_px)), ("shelf_px", Json::from(self.shelf_px)),
            ("max_geo_shelf_contrast", Json::from(rn(self.max_geo_shelf_contrast, 1e4))),
            ("shelf_area_pct", Json::from(rn(self.shelf_area_pct, 1000.0))),
            ("p99_coarse_geo_grad", Json::from(rn(self.p99_coarse_geo_grad, 1e4))),
            ("max_correlation", Json::from(rn(self.max_correlation, 1e4))),
            ("cast_shadow_band_score", Json::from(rn(self.cast_shadow_band_score, 1e4))),
            ("cast_shadow_area_pct", Json::from(rn(self.cast_shadow_area_pct, 1000.0))),
            ("per_scale_max_contrast", Json::obj([
                ("sigma_4", Json::from(rn(self.per_scale_max_contrast[0], 1e4))),
                ("sigma_10", Json::from(rn(self.per_scale_max_contrast[1], 1e4))),
                ("sigma_20", Json::from(rn(self.per_scale_max_contrast[2], 1e4))),
            ])),
            ("hotspots", Json::arr(self.hotspots.iter().map(LitShelfHotspot::to_json))),
            ("passed", Json::from(self.passed)),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Audits live `pbr_rgba` luma paired with `geo_normals_rgba` across `sigma in {4, 10, 20} px`
/// for geometric shadow shelves while separating cast shadows and glossy specular bands.
#[allow(clippy::too_many_arguments)]
pub fn audit_lit_shadow_shelf(
    width: u32, height: u32, pbr_rgba: &[u8], geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: &[u32], inv_view_proj: &[[f32; 4]; 4], cfg: &LitShelfConfig,
) -> LitShelfReport {
    audit_lit_shadow_shelf_with_exempt(width, height, pbr_rgba, geo_normals_rgba, depth, draw_ids, inv_view_proj, cfg.exempt_mask.as_deref(), cfg)
}

/// Audits live `pbr_rgba` + `geo_normals_rgba` with an optional pixel-level intentional-crease
/// `exempt_mask` (populated from `EXEMPT_CREASE_LOOPS`) so anatomical creases are exempt from
/// smoothness ceilings while non-exempt regions are audited at full sensitivity.
#[allow(clippy::too_many_arguments)]
pub fn audit_lit_shadow_shelf_with_exempt(
    width: u32, height: u32, pbr_rgba: &[u8], geo_normals_rgba: &[u8], depth: &[f32],
    draw_ids: &[u32], inv_view_proj: &[[f32; 4]; 4], exempt_mask: Option<&[bool]>, cfg: &LitShelfConfig,
) -> LitShelfReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || pbr_rgba.len() < n_px.saturating_mul(4)
        || geo_normals_rgba.len() < n_px.saturating_mul(4) || depth.len() < n_px || draw_ids.len() < n_px
        || exempt_mask.is_some_and(|m| m.len() < n_px)
    {
        return LitShelfReport { passed: false, failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    if !cfg_is_finite(cfg) { return LitShelfReport { passed: false, failures: vec!["non_finite_config".into()], ..Default::default() }; }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return LitShelfReport { passed: false, failures: vec!["empty_or_oob_roi".into()], ..Default::default() }; }

    let sun = { let l = math3::length(cfg.sun_dir); if l > 1e-6 { math3::scale(cfg.sun_dir, 1.0 / l) } else { [0.0, 1.0, 0.0] } };
    let (cam_r, cam_u) = orthonormal_ru(cfg.camera_right, cfg.camera_up);
    let l_scr_raw = [math3::dot(sun, cam_r), -math3::dot(sun, cam_u)];
    let l_scr_len = (l_scr_raw[0] * l_scr_raw[0] + l_scr_raw[1] * l_scr_raw[1]).sqrt();
    let neg_l_screen = (l_scr_len > 0.08).then_some([-l_scr_raw[0] / l_scr_len, -l_scr_raw[1] / l_scr_len]);

    let pad = 52u32;
    let (bx0, by0) = (rx0.saturating_sub(pad), ry0.saturating_sub(pad));
    let (bx1, by1) = (rx1.saturating_add(pad).min(width), ry1.saturating_add(pad).min(height));
    let ((bw, bh), b_len) = (((bx1 - bx0) as usize, (by1 - by0) as usize), ((bx1 - bx0) * (by1 - by0)) as usize);
    let (mut mask_did, mut nrm_buf, mut luma_raw, mut ndl_raw, mut sndl_raw, mut exempt_px) =
        (vec![0u32; b_len], vec![[0.0f32; 3]; b_len], vec![0.0f32; b_len], vec![0.0f32; b_len], vec![0.0f32; b_len], 0u64);

    for ly in 0..bh {
        let py = by0 as usize + ly;
        for lx in 0..bw {
            let px = bx0 as usize + lx;
            let (gi, bi) = (py * width as usize + px, ly * bw + lx);
            let (d, did) = (depth[gi], draw_ids[gi]);
            if exempt_mask.is_some_and(|m| m[gi]) {
                if px >= rx0 as usize && px < rx1 as usize && py >= ry0 as usize && py < ry1 as usize && d.is_finite() && d > 1e-6 && d <= 1.0 && did != 0 { exempt_px += 1; }
                continue;
            }
            if !d.is_finite() || d <= 1e-6 || d > 1.0 || did == 0 || cfg.allowed_draw_ids.as_ref().is_some_and(|a| !a.contains(&did)) { continue; }
            let o = gi * 4;
            let n0 = [f32::from(geo_normals_rgba[o]) / 255.0 * 2.0 - 1.0, f32::from(geo_normals_rgba[o + 1]) / 255.0 * 2.0 - 1.0, f32::from(geo_normals_rgba[o + 2]) / 255.0 * 2.0 - 1.0];
            let nl = math3::length(n0);
            if !nl.is_finite() || nl < 0.05 { continue; }
            let mut n = math3::scale(n0, 1.0 / nl);
            if let Some(cb) = cfg.camera_back {
                let ndv = math3::dot(n, cb);
                if ndv < 0.0 { n = math3::scale(n, -1.0); }
                if ndv.abs() < 0.22 { continue; }
            }
            mask_did[bi] = did;
            nrm_buf[bi] = n;
            luma_raw[bi] = (0.2126 * f32::from(pbr_rgba[o]) + 0.7152 * f32::from(pbr_rgba[o + 1]) + 0.0722 * f32::from(pbr_rgba[o + 2])) / 255.0;
            let ndl_s = math3::dot(n, sun);
            ndl_raw[bi] = ndl_s.max(0.0);
            sndl_raw[bi] = ndl_s;
        }
    }
    let (cos_hard_crease, raw_did) = (dmath::cos(27.0f32.to_radians()), mask_did.clone());
    for ly in 0..bh {
        for lx in 0..bw {
            let bi = ly * bw + lx;
            let did = raw_did[bi];
            if did == 0 { continue; }
            if lx == 0 || ly == 0 || lx + 1 == bw || ly + 1 == bh || [bi - 1, bi + 1, bi - bw, bi + bw].iter().any(|&ni| raw_did[ni] != did) {
                mask_did[bi] = 0;
                continue;
            }
            let nbr8 = [bi - bw - 1, bi - bw, bi - bw + 1, bi - 1, bi + 1, bi + bw - 1, bi + bw, bi + bw + 1];
            if nbr8.iter().any(|&ni| raw_did[ni] == did && math3::dot(nrm_buf[bi], nrm_buf[ni]) <= cos_hard_crease) {
                mask_did[bi] = 0;
            }
        }
    }

    let (mut per_c, mut per_g, mut per_corr, mut per_s, mut per_cast) =
        (vec![0.0f32; b_len], vec![0.0f32; b_len], vec![0.0f32; b_len], vec![0u32; b_len], vec![0.0f32; b_len]);
    let mut scale_max = [0.0f32; 3];
    for (si, &sigma) in PYRAMID_SIGMAS.iter().enumerate() {
        let l_sm = masked_gaussian_separable(bw, bh, &mask_did, &luma_raw, sigma);
        let g_sm = masked_gaussian_separable(bw, bh, &mask_did, &ndl_raw, sigma);
        let gs_sm = masked_gaussian_separable(bw, bh, &mask_did, &sndl_raw, sigma);
        let (gl_v, gg_v) = (compute_coarse_grads(bw, bh, &mask_did, &l_sm, sigma), compute_coarse_grads(bw, bh, &mask_did, &g_sm, sigma));
        let (mut cand_c, mut cand_g, mut cand_corr) = (vec![0.0f32; b_len], vec![0.0f32; b_len], vec![0.0f32; b_len]);
        for py in ry0..ry1 {
            let ly = (py - by0) as usize;
            for px in rx0..rx1 {
                let (lx, bi) = ((px - bx0) as usize, ly * bw + (px - bx0) as usize);
                let did = mask_did[bi];
                if did == 0 { continue; }
                let (l_dir, g_dir) = (gl_v[bi], gg_v[bi]);
                let (g_mag, l_mag) = ((g_dir[0] * g_dir[0] + g_dir[1] * g_dir[1]).sqrt(), (l_dir[0] * l_dir[0] + l_dir[1] * l_dir[1]).sqrt());
                if l_mag < 1e-4 && g_mag < 1e-4 { continue; }
                let u = neg_l_screen.unwrap_or_else(|| if l_mag > 1e-5 { [-l_dir[0] / l_mag, -l_dir[1] / l_mag] } else { [0.0, 1.0] });
                let (Some((lit_ex, lit_m)), Some((geo_ex, geo_m))) = (
                    directional_band_excess(lx, ly, bw, bh, did, &mask_did, &l_sm, u, sigma),
                    directional_band_excess(lx, ly, bw, bh, did, &mask_did, &gs_sm, u, sigma),
                ) else { continue };
                let corr = local_grad_corr(lx, ly, bw, bh, did, &mask_did, &gl_v, &gg_v, (sigma / 2).max(2));
                let eff_g = geo_ex.min(g_mag);
                let geo_c = lit_ex.min(eff_g * 1.25);
                if corr > cfg.min_corr && eff_g >= cfg.min_geo_grad && lit_m && geo_m && geo_c >= cfg.min_lit_shelf_contrast {
                    cand_c[bi] = geo_c; cand_g[bi] = eff_g; cand_corr[bi] = corr;
                } else if lit_ex >= cfg.min_lit_shelf_contrast && (corr <= cfg.min_corr || eff_g < cfg.min_geo_grad) {
                    per_cast[bi] = per_cast[bi].max(lit_ex);
                }
            }
        }
        suppress_speckle_clusters(bw, bh, &mask_did, &mut cand_c, MIN_SHELF_CLUSTER_PX);
        for bi in 0..b_len {
            let lit_ex = cand_c[bi];
            if lit_ex > 0.0 {
                scale_max[si] = scale_max[si].max(lit_ex);
                if lit_ex > per_c[bi] { per_c[bi] = lit_ex; per_g[bi] = cand_g[bi]; per_corr[bi] = cand_corr[bi]; per_s[bi] = sigma as u32; }
            }
        }
    }

    let (mut eval_px, mut shelf_px, mut cast_px, mut max_c, mut max_corr, mut cast_score) = (0u64, 0u64, 0u64, 0.0f32, 0.0f32, 0.0f32);
    let (mut geo_grads, mut cands) = (Vec::new(), Vec::new());
    for py in ry0..ry1 {
        let ly = (py - by0) as usize;
        for px in rx0..rx1 {
            let bi = ly * bw + (px - bx0) as usize;
            if mask_did[bi] == 0 { continue; }
            eval_px += 1; geo_grads.push(per_g[bi]);
            if per_c[bi] > 0.0 { shelf_px += 1; max_c = max_c.max(per_c[bi]); max_corr = max_corr.max(per_corr[bi]); cands.push((px, py, bi, per_c[bi])); }
            if per_cast[bi] > 0.0 { cast_px += 1; cast_score = cast_score.max(per_cast[bi]); }
        }
    }
    geo_grads.sort_by(f32::total_cmp);
    let (p99_geo, shelf_area_pct, cast_area_pct) = (
        percentile(&geo_grads, 0.99),
        if eval_px > 0 { (shelf_px as f32 / eval_px as f32) * 100.0 } else { 0.0 },
        if eval_px > 0 { (cast_px as f32 / eval_px as f32) * 100.0 } else { 0.0 },
    );
    cands.sort_by(|a, b| b.3.total_cmp(&a.3).then_with(|| a.1.cmp(&b.1)).then_with(|| a.0.cmp(&b.0)));
    let mut hotspots: Vec<LitShelfHotspot> = Vec::new();
    for (px, py, bi, c) in cands {
        if hotspots.len() >= MAX_HOTSPOTS { break; }
        if !hotspots.iter().any(|h| { let (dx, dy) = (h.pixel[0] as i64 - px as i64, h.pixel[1] as i64 - py as i64); dx * dx + dy * dy < 64 }) {
            let gi = py as usize * width as usize + px as usize;
            hotspots.push(LitShelfHotspot {
                pixel: [px, py], uv: [(px as f32 + 0.5) / width as f32, (py as f32 + 0.5) / height as f32],
                world_pos: unproject_reversed_z(px, py, width, height, depth[gi], inv_view_proj).unwrap_or([0.0; 3]),
                draw_id: mask_did[bi], scale_sigma_px: per_s[bi], geo_shelf_contrast: c, geo_grad: per_g[bi], correlation: per_corr[bi],
            });
        }
    }
    let mut failures = Vec::new();
    if eval_px == 0 { failures.push("insufficient_subject_coverage: evaluated_px == 0".into()); }
    if max_c > cfg.max_geo_shelf_contrast_limit { failures.push(format!("max_geo_shelf_contrast {max_c:.4} > {:.4}", cfg.max_geo_shelf_contrast_limit)); }
    if shelf_area_pct > cfg.max_shelf_area_pct { failures.push(format!("shelf_area_pct {shelf_area_pct:.3} > {:.3}", cfg.max_shelf_area_pct)); }
    if p99_geo > cfg.max_p99_coarse_geo_grad { failures.push(format!("p99_coarse_geo_grad {p99_geo:.4} > {:.4}", cfg.max_p99_coarse_geo_grad)); }
    LitShelfReport {
        evaluated_px: eval_px, exempt_crease_px: exempt_px, shelf_px, max_geo_shelf_contrast: max_c, shelf_area_pct,
        p99_coarse_geo_grad: p99_geo, max_correlation: max_corr, cast_shadow_band_score: cast_score,
        cast_shadow_area_pct: cast_area_pct, per_scale_max_contrast: scale_max, hotspots,
        passed: failures.is_empty(), failures,
    }
}

/// Counts interior excluded crease pixels and the longest contiguous crease run (H/V/±45°) inside
/// `roi` for [`crate::passes::surface_continuity`].
pub(crate) fn crease_roi_stats(mask: &[bool], bw: usize, bx0: u32, by0: u32, roi: (u32, u32, u32, u32)) -> (u64, u32) {
    let (rx0, ry0, rx1, ry1) = roi;
    let (rw, rh) = ((rx1.saturating_sub(rx0)) as usize, (ry1.saturating_sub(ry0)) as usize);
    if rw == 0 || rh == 0 { return (0, 0); }
    let (mut excl, mut best, mut vrun, mut d1p, mut d2p, mut d1c, mut d2c) =
        (0u64, 0u32, vec![0u32; rw], vec![0u32; rw], vec![0u32; rw], vec![0u32; rw], vec![0u32; rw]);
    for ry in 0..rh {
        let (ly, mut hrun) = ((ry0 - by0) as usize + ry, 0u32);
        for rx in 0..rw {
            if mask[ly * bw + (rx0 - bx0) as usize + rx] {
                excl += 1; hrun += 1; vrun[rx] += 1;
                d1c[rx] = if rx > 0 { d1p[rx - 1] + 1 } else { 1 };
                d2c[rx] = if rx + 1 < rw { d2p[rx + 1] + 1 } else { 1 };
                best = best.max(hrun).max(vrun[rx]).max(d1c[rx]).max(d2c[rx]);
            } else { hrun = 0; vrun[rx] = 0; d1c[rx] = 0; d2c[rx] = 0; }
        }
        core::mem::swap(&mut d1p, &mut d1c); core::mem::swap(&mut d2p, &mut d2c);
    }
    (excl, best)
}

fn gaussian_taps_1d(sigma: usize) -> (usize, Vec<f32>, f32) {
    let r = dmath::ceil(1.75 * sigma.max(1) as f32) as usize;
    let inv_2s2 = 0.5 / ((sigma.max(1) * sigma.max(1)) as f32);
    let w: Vec<f32> = (0..=r).map(|k| dmath::exp(-((k * k) as f32) * inv_2s2)).collect();
    let total_w = w[0] + 2.0 * w[1..].iter().copied().sum::<f32>();
    (r, w, total_w)
}

/// Separable normalized masked Gaussian filter (`R = ceil(1.75 * sigma)`) strictly segmented by
/// contiguous same-`draw_id` (non-exempt) runs using symmetric support clamping so smooth curved
/// spheres and ramps incur zero boundary-flattening sigmoid distortion.
fn masked_gaussian_separable(bw: usize, bh: usize, dids: &[u32], src: &[f32], sigma: usize) -> Vec<f32> {
    let (r, w, _) = gaussian_taps_1d(sigma);
    let (mut tmp, mut out) = (vec![0.0f32; bw * bh], vec![0.0f32; bw * bh]);
    gaussian_pass_1d(bh, bw, bw, 1, dids, src, &w, r, &mut tmp);
    gaussian_pass_1d(bw, bh, 1, bw, dids, &tmp, &w, r, &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn gaussian_pass_1d(
    outer: usize, inner: usize, so: usize, si: usize, dids: &[u32], src: &[f32],
    w: &[f32], r: usize, dst: &mut [f32],
) {
    for o in 0..outer {
        let (base, mut i) = (o * so, 0usize);
        while i < inner {
            let did = dids[base + i * si];
            if did == 0 { dst[base + i * si] = 0.0; i += 1; continue; }
            let st = i;
            while i < inner && dids[base + i * si] == did { i += 1; }
            let len = i - st;
            for k in 0..len {
                let rs = r.min(k).min(len - 1 - k);
                let c_idx = base + (st + k) * si;
                let (mut sum_wi, mut sum_w) = (f64::from(w[0]) * f64::from(src[c_idx]), f64::from(w[0]));
                for d in 1..=rs {
                    let wd = f64::from(w[d]);
                    sum_wi += wd * (f64::from(src[base + (st + k - d) * si]) + f64::from(src[base + (st + k + d) * si]));
                    sum_w += 2.0 * wd;
                }
                dst[c_idx] = (sum_wi / sum_w) as f32;
            }
        }
    }
}

fn compute_coarse_grads(bw: usize, bh: usize, dids: &[u32], field: &[f32], sigma: usize) -> Vec<[f32; 2]> {
    let (mut out, s) = (vec![[0.0f32; 2]; bw * bh], sigma as i32);
    for y in 0..bh { for x in 0..bw {
        let (bi, did) = (y * bw + x, dids[y * bw + x]);
        if did == 0 { continue; }
        out[bi] = [
            axis_step_diff(x as i32, y as i32, 1, 0, s, bw, bh, did, dids, field),
            axis_step_diff(x as i32, y as i32, 0, 1, s, bw, bh, did, dids, field),
        ];
    } }
    out
}

#[allow(clippy::too_many_arguments)]
fn axis_step_diff(x: i32, y: i32, dx: i32, dy: i32, s: i32, bw: usize, bh: usize, did: u32, dids: &[u32], f: &[f32]) -> f32 {
    let min_k = (s / 2).max(1);
    let ray_end = |sg: i32| -> Option<(f32, f32)> {
        let mut best_k = 0i32;
        for k in 1..=s {
            let (nx, ny) = (x + dx * sg * k, y + dy * sg * k);
            if nx < 0 || ny < 0 || (nx as usize) >= bw || (ny as usize) >= bh || dids[ny as usize * bw + nx as usize] != did { break; }
            best_k = k;
        }
        (best_k >= min_k).then(|| (f[(y + dy * sg * best_k) as usize * bw + (x + dx * sg * best_k) as usize], best_k as f32))
    };
    let (c, sf) = (f[y as usize * bw + x as usize], s as f32);
    match (ray_end(-1), ray_end(1)) {
        (Some((a, ka)), Some((b, kb))) => (b - a) * (2.0 * sf / (ka + kb)),
        (Some((a, ka)), None) => (c - a) * (2.0 * sf / ka),
        (None, Some((b, kb))) => (b - c) * (2.0 * sf / kb),
        (None, None) => 0.0,
    }
}

/// Evaluates directional dark-drop band excess along `u = -L_screen`: compares the `±0.75*sigma`
/// core drop against outer flanking slopes (`[±1.25*sigma..±1.75*sigma]`) using a peakedness ratio
/// (`>= 1.35`) over contiguous same-`draw_id` non-exempt support whenever Gaussian weight support
/// `sum_valid_w / sum_total_w >= 0.65` (preventing narrow `60..69 px` patches from dropping out).
#[allow(clippy::too_many_arguments)]
fn directional_band_excess(lx: usize, ly: usize, bw: usize, bh: usize, did: u32, dids: &[u32], f: &[f32], u: [f32; 2], sigma: usize) -> Option<(f32, bool)> {
    let bi = ly * bw + lx;
    if dids[bi] != did { return None; }
    let s = sigma as f32;
    let (r, w, total_w) = gaussian_taps_1d(sigma);
    let step_valid = |k: i32| -> Option<usize> {
        let (nx, ny) = (dmath::round(lx as f32 + u[0] * k as f32) as i32, dmath::round(ly as f32 + u[1] * k as f32) as i32);
        if nx < 0 || ny < 0 || (nx as usize) >= bw || (ny as usize) >= bh { return None; }
        let ni = ny as usize * bw + nx as usize;
        (dids[ni] == did).then_some(ni)
    };
    let (mut k_neg, mut k_pos, mut valid_w) = (0usize, 0usize, w[0]);
    for (k, &wk) in w.iter().enumerate().take(r + 1).skip(1) { if step_valid(-(k as i32)).is_some() { k_neg = k; valid_w += wk; } else { break; } }
    for (k, &wk) in w.iter().enumerate().take(r + 1).skip(1) { if step_valid(k as i32).is_some() { k_pos = k; valid_w += wk; } else { break; } }
    let min_flank_k = if sigma <= 4 { r } else { (dmath::ceil(1.25 * s) as usize).max(2) };
    if valid_w < total_w * MIN_SUPPORT_WEIGHT_FRAC || k_neg < min_flank_k || k_pos < min_flank_k { return None; }
    let probe = |m: f32| {
        let (nx, ny) = (dmath::round(lx as f32 + u[0] * s * m) as i32, dmath::round(ly as f32 + u[1] * s * m) as i32);
        (nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh && dids[ny as usize * bw + nx as usize] == did).then(|| f[ny as usize * bw + nx as usize])
    };
    let (m_up2, m_dn2) = ((k_neg as f32 / s).min(1.75), (k_pos as f32 / s).min(1.75));
    let (p_up2, p_up1, p_mid, p_dn1, p_dn2) = (probe(-m_up2)?, probe(-0.75)?, f[bi], probe(0.75)?, probe(m_dn2)?);
    let drop_c = p_up1 - p_dn1;
    let mono = drop_c > 0.02 && p_up1 >= p_mid - 0.012 && p_mid >= p_dn1 - 0.012;
    let slope_up = (p_up2 - p_up1) * (1.5 / (m_up2 - 0.75));
    let slope_dn = (p_dn1 - p_dn2) * (1.5 / (m_dn2 - 0.75));
    let bg = slope_up.max(slope_dn).max(0.0);
    let peak_ratio = drop_c / (bg + 0.025);
    if peak_ratio < 1.35 { return Some((0.0, mono)); }
    // Calibrate erf-attenuated excess back to physical contrast, capped by observed [p_up2, p_dn2] drop.
    let est = ((drop_c - bg) / 0.267).min((p_up2 - p_dn2).max(0.0));
    Some((est.max(0.0), mono))
}

fn suppress_speckle_clusters(bw: usize, bh: usize, dids: &[u32], vals: &mut [f32], min_px: usize) {
    let (mut seen, mut q, mut comp) = (vec![false; vals.len()], VecDeque::new(), Vec::new());
    for st in 0..vals.len() {
        if seen[st] || vals[st] <= 0.0 { continue; }
        seen[st] = true; q.push_back(st); comp.clear();
        let did = dids[st];
        while let Some(cur) = q.pop_front() {
            comp.push(cur);
            let (cx, cy) = ((cur % bw) as isize, (cur / bw) as isize);
            for dy in -1..=1isize {
                for dx in -1..=1isize {
                    if dx == 0 && dy == 0 { continue; }
                    let (nx, ny) = (cx + dx, cy + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
                        let ni = ny as usize * bw + nx as usize;
                        if !seen[ni] && vals[ni] > 0.0 && dids[ni] == did { seen[ni] = true; q.push_back(ni); }
                    }
                }
            }
        }
        if comp.len() < min_px { for &i in &comp { vals[i] = 0.0; } }
    }
}

#[allow(clippy::too_many_arguments)]
fn local_grad_corr(lx: usize, ly: usize, bw: usize, bh: usize, did: u32, dids: &[u32], gl: &[[f32; 2]], gg: &[[f32; 2]], step: usize) -> f32 {
    let (st, mut dot_s, mut l2, mut g2) = (step as i32, 0.0f64, 0.0f64, 0.0f64);
    for (dx, dy) in [(0, 0), (-st, 0), (st, 0), (0, -st), (0, st)] {
        let (nx, ny) = (lx as i32 + dx, ly as i32 + dy);
        if nx < 0 || ny < 0 || (nx as usize) >= bw || (ny as usize) >= bh { continue; }
        let ni = ny as usize * bw + nx as usize;
        if dids[ni] != did { continue; }
        let (a, b) = (gl[ni], gg[ni]);
        dot_s += f64::from(a[0]) * f64::from(b[0]) + f64::from(a[1]) * f64::from(b[1]);
        l2 += f64::from(a[0]) * f64::from(a[0]) + f64::from(a[1]) * f64::from(a[1]);
        g2 += f64::from(b[0]) * f64::from(b[0]) + f64::from(b[1]) * f64::from(b[1]);
    }
    let den = (l2 * g2).sqrt();
    if den <= 1e-10 { 0.0 } else { (dot_s / den).clamp(-1.0, 1.0) as f32 }
}

fn orthonormal_ru(raw_r: [f32; 3], raw_u: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let unit = |v: [f32; 3], fb: [f32; 3]| { let l = math3::length(v); if v.iter().all(|c| c.is_finite()) && l > 1e-6 { math3::scale(v, 1.0 / l) } else { fb } };
    let (r, u0) = (unit(raw_r, [1.0, 0.0, 0.0]), unit(raw_u, [0.0, 1.0, 0.0]));
    let fb_u = if r[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    (r, unit(math3::sub(u0, math3::scale(r, math3::dot(u0, r))), math3::normalize(math3::sub(fb_u, math3::scale(r, math3::dot(fb_u, r))))))
}

fn cfg_is_finite(c: &LitShelfConfig) -> bool {
    c.sun_dir.iter().all(|v| v.is_finite()) && c.camera_right.iter().all(|v| v.is_finite())
        && c.camera_up.iter().all(|v| v.is_finite()) && c.camera_back.is_none_or(|b| b.iter().all(|v| v.is_finite()))
        && [c.min_corr, c.min_geo_grad, c.min_lit_shelf_contrast, c.max_geo_shelf_contrast_limit,
            c.max_shelf_area_pct, c.max_p99_coarse_geo_grad].iter().all(|v| v.is_finite())
}

fn percentile(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "lit_shelf_tests.rs"]
mod tests;
