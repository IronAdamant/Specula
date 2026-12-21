//! Feature-level proportions & boundary continuity audit (`feature_audit`).
//!
//! Measures rendered eye scleral show & iris vertical fill, anterior dental crown count &
//! central incisor width, 3D mustache-to-beard corner gap, and 10%–90% skin-to-hair
//! transition widths along the frontal hairline and cheek beard line.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, zero `unsafe`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::resolve_socket_world;
use crate::raster::Camera;

/// Feature-level proportion and boundary continuity audit results.
#[derive(Clone, Debug, Default)]
pub struct FeatureContinuityReport {
    pub superior_sclera_show_px: u32,
    pub iris_vertical_fill_ratio: f32,
    pub visible_tooth_crowns: u32,
    pub central_incisor_width_px: f32,
    pub mustache_to_beard_gap_mm: f32,
    pub hairline_edge_gradient_px: f32,
    pub beard_cheek_edge_gradient_px: f32,
    pub passed_neutral_eye_gate: bool,
    pub passed_beard_continuity_gate: bool,
}

impl FeatureContinuityReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("superior_sclera_show_px", Json::from(self.superior_sclera_show_px)),
            ("iris_vertical_fill_ratio", Json::from(round_n(self.iris_vertical_fill_ratio, 1000.0))),
            ("visible_tooth_crowns", Json::from(self.visible_tooth_crowns)),
            ("central_incisor_width_px", Json::from(round_n(self.central_incisor_width_px, 100.0))),
            ("mustache_to_beard_gap_mm", Json::from(round_n(self.mustache_to_beard_gap_mm, 100.0))),
            ("hairline_edge_gradient_px", Json::from(round_n(self.hairline_edge_gradient_px, 100.0))),
            ("beard_cheek_edge_gradient_px", Json::from(round_n(self.beard_cheek_edge_gradient_px, 100.0))),
            ("passed_neutral_eye_gate", Json::from(self.passed_neutral_eye_gate)),
            ("passed_beard_continuity_gate", Json::from(self.passed_beard_continuity_gate)),
        ])
    }
}

/// Audits facial feature proportions on `frame_rgba` (`width × height`) using projected
/// landmarks and measures 3D mustache-to-beard corner continuity directly on `posed_pos`.
pub fn audit_features_3d_and_pixels(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    frame_rgba: &[u8],
    width: u32,
    height: u32,
    camera: &Camera,
) -> FeatureContinuityReport {
    let lm: BTreeMap<String, [f32; 3]> =
        asset.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(asset, s).0)).collect();
    let img = width >= 4 && height >= 4 && frame_rgba.len() >= (width as usize) * (height as usize) * 4;
    let (superior_sclera_show_px, iris_vertical_fill_ratio) =
        if img { measure_eyes(&lm, frame_rgba, width, height, camera) } else { (0, 0.0) };
    let (visible_tooth_crowns, central_incisor_width_px) =
        if img { measure_teeth(&lm, frame_rgba, width, height, camera) } else { (0, 0.0) };
    let mustache_to_beard_gap_mm = measure_mustache_beard_gap_mm(asset, posed_pos, &lm);
    let hairline_edge_gradient_px =
        if img { measure_hairline_gradient_px(&lm, frame_rgba, width, height, camera) } else { 0.0 };
    let beard_cheek_edge_gradient_px =
        if img { measure_beard_cheek_gradient_px(&lm, frame_rgba, width, height, camera) } else { 0.0 };
    FeatureContinuityReport {
        superior_sclera_show_px, iris_vertical_fill_ratio,
        visible_tooth_crowns, central_incisor_width_px,
        mustache_to_beard_gap_mm, hairline_edge_gradient_px, beard_cheek_edge_gradient_px,
        passed_neutral_eye_gate: superior_sclera_show_px == 0,
        passed_beard_continuity_gate: mustache_to_beard_gap_mm <= 4.5,
    }
}

fn measure_eyes(lm: &BTreeMap<String, [f32; 3]>, rgba: &[u8], w: u32, h: u32, cam: &Camera) -> (u32, f32) {
    let (mut total_sclera, mut fill_sum, mut eye_n) = (0u32, 0.0f32, 0u32);
    for side in ["l", "r"] {
        let pup = lm.get(&format!("head.eye_{side}.pupil")).or_else(|| lm.get(&format!("head.eye_{side}.center")));
        let (Some(&pup), Some(&up), Some(&lo)) = (pup, lm.get(&format!("head.eye_{side}.upper")), lm.get(&format!("head.eye_{side}.lower"))) else { continue };
        let (Some(pp), Some(pu), Some(pl)) = (cam.project(pup, w, h), cam.project(up, w, h), cam.project(lo, w, h)) else { continue };
        let (y_top, y_bot) = (pu.y.min(pl.y), pu.y.max(pl.y));
        let (x_l, x_r) = match (
            lm.get(&format!("head.eye_{side}.inner")).and_then(|&p| cam.project(p, w, h)),
            lm.get(&format!("head.eye_{side}.outer")).and_then(|&p| cam.project(p, w, h)),
        ) {
            (Some(a), Some(b)) => (a.x.min(b.x), a.x.max(b.x)),
            _ => { let hw = (y_bot - y_top).max(2.0) * 1.35; (pp.x - hw, pp.x + hw) }
        };
        if let Some((sup, fill)) = audit_single_eye(rgba, w, h, x_l, x_r, y_top, y_bot) {
            total_sclera = total_sclera.saturating_add(sup); fill_sum += fill; eye_n += 1;
        }
    }
    (total_sclera, if eye_n > 0 { fill_sum / eye_n as f32 } else { 0.0 })
}

fn audit_single_eye(rgba: &[u8], w: u32, h: u32, x_l: f32, x_r: f32, y_top: f32, y_bot: f32) -> Option<(u32, f32)> {
    let (x0, x1) = (dmath::floor(x_l).clamp(0.0, (w - 1) as f32) as usize, dmath::ceil(x_r).clamp(0.0, (w - 1) as f32) as usize);
    let (y0, y1) = (dmath::floor(y_top).clamp(0.0, (h - 1) as f32) as usize, dmath::ceil(y_bot).clamp(0.0, (h - 1) as f32) as usize);
    if x1 <= x0 + 1 || y1 <= y0 + 1 { return None; }
    let (cx, cy) = (0.5 * (x0 + x1) as f32, 0.5 * (y0 + y1) as f32);
    let (rx, ry) = ((0.5 * (x1 - x0) as f32).max(1.0) + 0.5, (0.5 * (y1 - y0) as f32).max(1.0) + 0.5);
    let (mut sx, mut sy, mut n_iris) = (0.0f32, 0.0f32, 0u32);
    let (mut iy0, mut iy1, mut ix0, mut ix1) = (usize::MAX, 0usize, usize::MAX, 0usize);
    let mut col_top: BTreeMap<usize, usize> = BTreeMap::new();
    for y in y0..=y1 {
        let ny = (y as f32 - cy) / ry;
        for x in x0..=x1 {
            let nx = (x as f32 - cx) / rx;
            if nx * nx + ny * ny > 1.0 || nx.abs() > 0.72 { continue; }
            let rgb = sample_rgb(rgba, w as usize, x, y);
            let l = luma(rgb);
            if l < 105.0 && !(rgb[0] > rgb[1] + 24.0 && l > 75.0) {
                sx += x as f32; sy += y as f32; n_iris += 1;
                iy0 = iy0.min(y); iy1 = iy1.max(y); ix0 = ix0.min(x); ix1 = ix1.max(x);
                let top = col_top.entry(x).or_insert(usize::MAX);
                if y < *top { *top = y; }
            }
        }
    }
    if n_iris == 0 { return None; }
    let (iris_cx, iris_cy) = (sx / n_iris as f32, sy / n_iris as f32);
    let col_span = (0.5 * (ix1 - ix0) as f32 * 0.65).max(1.0);
    let mut sup_sclera = 0u32;
    for y in y0..=y1 {
        if (y as f32) >= iris_cy { continue; }
        let ny = (y as f32 - cy) / ry;
        for x in x0..=x1 {
            let nx = (x as f32 - cx) / rx;
            if ((x as f32) - iris_cx).abs() > col_span || nx * nx + ny * ny > 1.0 || y >= col_top.get(&x).copied().unwrap_or(iy0) { continue; }
            let rgb = sample_rgb(rgba, w as usize, x, y);
            if luma(rgb) >= 125.0 && saturation(rgb) <= 0.28 { sup_sclera += 1; }
        }
    }
    Some((sup_sclera, ((iy1.saturating_sub(iy0) + 1) as f32 / (y1.saturating_sub(y0) + 1) as f32).clamp(0.0, 1.0)))
}

fn measure_teeth(lm: &BTreeMap<String, [f32; 3]>, rgba: &[u8], w: u32, h: u32, cam: &Camera) -> (u32, f32) {
    let (Some(&cl), Some(&cr)) = (lm.get("head.mouth.corner_l"), lm.get("head.mouth.corner_r")) else { return (0, 0.0) };
    let (Some(pl), Some(pr)) = (cam.project(cl, w, h), cam.project(cr, w, h)) else { return (0, 0.0) };
    let (x_lo, x_hi) = (pl.x.min(pr.x), pl.x.max(pr.x));
    let mw = (x_hi - x_lo).max(4.0);
    let x0 = dmath::floor(x_lo + mw * 0.06).clamp(0.0, (w - 1) as f32) as usize;
    let x1 = dmath::ceil(x_hi - mw * 0.06).clamp(0.0, (w - 1) as f32) as usize;
    let stom = lm.get("head.mouth.stomion").and_then(|&p| cam.project(p, w, h)).map_or(0.5 * (pl.y + pr.y), |s| s.y);
    let (y_lo, y_hi) = match (
        lm.get("head.mouth.upper_mid").and_then(|&p| cam.project(p, w, h)),
        lm.get("head.mouth.lower_mid").and_then(|&p| cam.project(p, w, h)),
    ) {
        (Some(u), Some(d)) if (d.y - u.y).abs() >= 2.0 => (u.y.min(d.y), u.y.max(d.y)),
        _ => (stom - mw * 0.25, stom + mw * 0.25),
    };
    let (y0, y1) = (dmath::floor(y_lo).clamp(0.0, (h - 1) as f32) as usize, dmath::ceil(y_hi).clamp(0.0, (h - 1) as f32) as usize);
    if x1 <= x0 + 2 || y1 <= y0 { return (0, 0.0); }

    let (mut ex0, mut ex1, mut ey0, mut ey1, mut enamel) = (usize::MAX, 0usize, usize::MAX, 0usize, 0u32);
    for y in y0..=y1 { for x in x0..=x1 {
        let rgb = sample_rgb(rgba, w as usize, x, y);
        if luma(rgb) >= 120.0 && saturation(rgb) <= 0.30 {
            enamel += 1; ex0 = ex0.min(x); ex1 = ex1.max(x); ey0 = ey0.min(y); ey1 = ey1.max(y);
        }
    }}
    if enamel < 6 || ex1 <= ex0 + 2 { return (0, 0.0); }
    let band_y1 = ey0 + ((ey1 - ey0) * 55 / 100).max(1).min(ey1 - ey0);
    let raw: Vec<f32> = (ex0..=ex1).map(|x| {
        let s: f32 = (ey0..=band_y1).map(|y| luma(sample_rgb(rgba, w as usize, x, y))).sum();
        s / (band_y1 - ey0 + 1) as f32
    }).collect();
    let prof = if raw.len() < 5 { raw } else {
        (0..raw.len()).map(|i| if i == 0 || i + 1 == raw.len() { raw[i] } else { 0.25 * raw[i - 1] + 0.5 * raw[i] + 0.25 * raw[i + 1] }).collect()
    };
    extract_tooth_peaks(&prof)
}

/// Counts luminance-peak anterior crowns via plateau maxima + interproximal valley prominence.
fn extract_tooth_peaks(prof: &[f32]) -> (u32, f32) {
    let n = prof.len();
    if n < 3 { return (0, 0.0); }
    let (p_min, p_max) = prof.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    if p_max < 115.0 { return (0, 0.0); }
    let min_prom = ((p_max - p_min) * 0.08).max(4.0);
    let (mut peaks, mut i) = (Vec::new(), 0usize);
    while i < n {
        let mut j = i;
        while j + 1 < n && (prof[j + 1] - prof[i]).abs() <= 0.5 { j += 1; }
        if (i == 0 || prof[i - 1] < prof[i] - 0.5) && (j + 1 == n || prof[j + 1] < prof[i] - 0.5) && prof[i] >= 115.0 {
            peaks.push(((i + j) / 2, prof[i]));
        }
        i = j + 1;
    }
    while peaks.len() > 1 {
        let mut merge: Option<(usize, f32)> = None;
        for k in 0..peaks.len() - 1 {
            let (a, va) = peaks[k];
            let (b, vb) = peaks[k + 1];
            let depth = va.min(vb) - prof[a..=b].iter().copied().fold(f32::INFINITY, f32::min);
            if depth < min_prom && merge.is_none_or(|(_, d)| depth < d) { merge = Some((k, depth)); }
        }
        let Some((k, _)) = merge else { break };
        peaks.remove(if peaks[k].1 >= peaks[k + 1].1 { k + 1 } else { k });
    }
    if peaks.is_empty() { return (0, 0.0); }
    let mid = 0.5 * (n - 1) as f32;
    let bk = peaks.iter().enumerate()
        .min_by(|(_, a), (_, b)| (a.0 as f32 - mid).abs().total_cmp(&(b.0 as f32 - mid).abs())).map_or(0, |(k, _)| k);
    let argmin = |a: usize, b: usize| (a..=b).min_by(|&u, &v| prof[u].total_cmp(&prof[v])).unwrap_or(a) as f32;
    let left = if bk == 0 { 0.0 } else { argmin(peaks[bk - 1].0, peaks[bk].0) };
    let right = if bk + 1 == peaks.len() { (n - 1) as f32 } else { argmin(peaks[bk].0, peaks[bk + 1].0) };
    (peaks.len() as u32, (right - left).max(1.0))
}

/// 3D minimum gap (mm) between mustache-zone hair vertices near mouth corners and cheek/jaw beard.
fn measure_mustache_beard_gap_mm(asset: &AssetIR, posed_pos: &[[f32; 3]], lm: &BTreeMap<String, [f32; 3]>) -> f32 {
    let nv = posed_pos.len();
    if nv == 0 { return 0.0; }
    let (mut stache, mut beard, mut unified) = (Vec::new(), Vec::new(), Vec::new());
    let (mut fm, mut fb, mut fu) = (vec![false; nv], vec![false; nv], vec![false; nv]);
    let idx = &asset.geometry.indices;
    for sm in &asset.geometry.submeshes {
        let sn = sm.name.to_ascii_lowercase();
        let mn = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()).to_ascii_lowercase();
        let is_st = sn.contains("mustache") || sn.contains("stache") || mn.contains("mustache");
        let is_bd = (sn.contains("beard") || sn.contains("barba") || mn.contains("beard")) && !is_st;
        if !is_st && !is_bd { continue; }
        let s = sm.first_index as usize;
        for &vi in &idx[s..(s + sm.index_count as usize).min(idx.len())] {
            let v = vi as usize;
            if v >= nv { continue; }
            if is_st && !fm[v] { fm[v] = true; stache.push(posed_pos[v]); }
            if is_bd && !fb[v] { fb[v] = true; beard.push(posed_pos[v]); }
            if !fu[v] { fu[v] = true; unified.push(posed_pos[v]); }
        }
    }
    if !stache.is_empty() && !beard.is_empty() { return min_corner_gap_mm(&stache, &beard); }
    let (Some(&cl), Some(&cr)) = (lm.get("head.mouth.corner_l"), lm.get("head.mouth.corner_r")) else { return 0.0 };
    let (mouth_y, corner_z, hw) = (
        lm.get("head.mouth.stomion").map_or(0.5 * (cl[1] + cr[1]), |s| s[1]),
        0.5 * (cl[2] + cr[2]),
        0.5 * (cl[0] - cr[0]).abs().max(0.016),
    );
    let (mut st_z, mut bd_z) = (Vec::new(), Vec::new());
    for &p in &unified {
        let in_st = p[1] >= mouth_y - 0.004 && p[1] <= mouth_y + 0.026 && p[0].abs() <= hw + 0.008 && p[2] >= corner_z - 0.018;
        if in_st && p[0].abs() >= hw * 0.50 { st_z.push(p); }
        else if !in_st && (p[0].abs() > hw + 0.009 || (p[1] < mouth_y - 0.006 && p[0].abs() > hw * 0.55)) { bd_z.push(p); }
    }
    if st_z.is_empty() || bd_z.is_empty() { 0.0 } else { min_corner_gap_mm(&st_z, &bd_z) }
}

fn min_corner_gap_mm(stache: &[[f32; 3]], beard: &[[f32; 3]]) -> f32 {
    let side_gap = |sign: f32| -> Option<f32> {
        let ms: Vec<[f32; 3]> = stache.iter().copied().filter(|p| p[0] * sign >= -0.001).collect();
        let bs: Vec<[f32; 3]> = beard.iter().copied().filter(|p| p[0] * sign >= -0.001).collect();
        if ms.is_empty() || bs.is_empty() { return None; }
        let mut best_d2 = f32::INFINITY;
        for &m in ms.iter().step_by((ms.len() / 600).max(1)) {
            for &b in bs.iter().step_by((bs.len() / 1200).max(1)) {
                let d = math3::sub(m, b);
                best_d2 = best_d2.min(math3::dot(d, d));
            }
        }
        best_d2.is_finite().then(|| best_d2.sqrt() * 1000.0)
    };
    match (side_gap(1.0), side_gap(-1.0)) {
        (Some(l), Some(r)) => l.max(r),
        (Some(g), None) | (None, Some(g)) => g,
        (None, None) => 0.0,
    }
}

fn measure_hairline_gradient_px(lm: &BTreeMap<String, [f32; 3]>, rgba: &[u8], w: u32, h: u32, cam: &Camera) -> f32 {
    let Some(&glab) = lm.get("head.face.glabella") else { return 0.0 };
    let trich = lm.get("head.hair.trichion").copied().unwrap_or([glab[0], glab[1] + 0.062, glab[2] - 0.015]);
    let (Some(pg), Some(pt)) = (cam.project(glab, w, h), cam.project(trich, w, h)) else { return 0.0 };
    let span_y = (pg.y - pt.y).abs().max(6.0);
    let hw = match (lm.get("head.eye_l.outer").and_then(|&p| cam.project(p, w, h)), lm.get("head.eye_r.outer").and_then(|&p| cam.project(p, w, h))) {
        (Some(a), Some(b)) => 0.42 * (a.x - b.x).abs().max(6.0),
        _ => span_y * 0.55,
    };
    mean_transect_width(rgba, w, h, pg.x, hw, (pg.y - span_y * 0.15).clamp(0.0, (h - 1) as f32), (pt.y - span_y * 0.45).clamp(0.0, (h - 1) as f32), 7, 25.0)
}

fn measure_beard_cheek_gradient_px(lm: &BTreeMap<String, [f32; 3]>, rgba: &[u8], w: u32, h: u32, cam: &Camera) -> f32 {
    let (mut sum, mut cnt) = (0.0f32, 0u32);
    for (ck, jk) in [("head.cheek_l.apex", "head.jaw.gonion_l"), ("head.cheek_r.apex", "head.jaw.gonion_r")] {
        let (Some(&c3), Some(&j3)) = (lm.get(ck), lm.get(jk)) else { continue };
        let (Some(pc), Some(pj)) = (cam.project(c3, w, h), cam.project(j3, w, h)) else { continue };
        let tw = mean_transect_width(rgba, w, h, 0.5 * (pc.x + pj.x), ((pc.y - pj.y).abs() * 0.28).max(3.0), pc.y, pj.y, 5, 20.0);
        if tw > 0.0 { sum += tw; cnt += 1; }
    }
    if cnt > 0 { sum / cnt as f32 } else { 0.0 }
}

/// Mean 10%–90% luminance transition width (px) across `n_lines` vertical transects.
#[allow(clippy::too_many_arguments)]
fn mean_transect_width(rgba: &[u8], w: u32, h: u32, cx: f32, hw: f32, y_from: f32, y_to: f32, n: usize, min_d: f32) -> f32 {
    let steps = dmath::ceil((y_to - y_from).abs()).clamp(4.0, 256.0) as usize;
    let (mut total, mut hits) = (0.0f32, 0u32);
    for k in 0..n {
        let u = if n <= 1 { 0.0 } else { (k as f32 / (n - 1) as f32) * 2.0 - 1.0 };
        let x = dmath::round(cx + u * hw).clamp(0.0, (w - 1) as f32) as usize;
        let line: Vec<f32> = (0..=steps).map(|s| {
            let y = dmath::round(y_from + (y_to - y_from) * (s as f32 / steps as f32)).clamp(0.0, (h - 1) as f32) as usize;
            luma(sample_rgb(rgba, w as usize, x, y))
        }).collect();
        if let Some(ew) = edge_width_10_90(&line, min_d) { total += ew; hits += 1; }
    }
    if hits > 0 { total / hits as f32 } else { 0.0 }
}

fn edge_width_10_90(line: &[f32], min_delta: f32) -> Option<f32> {
    if line.len() < 4 { return None; }
    let best_i = (0..line.len() - 1).max_by(|&a, &b| (line[a] - line[a + 1]).total_cmp(&(line[b] - line[b + 1]))).unwrap_or(0);
    let lo_hi = line[..=best_i].iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let hi_lo = line[best_i + 1..].iter().copied().fold(f32::INFINITY, f32::min);
    let delta = lo_hi - hi_lo;
    if delta < min_delta { return None; }
    let (t90, t10, mut i_hi, mut i_lo) = (hi_lo + 0.90 * delta, hi_lo + 0.10 * delta, best_i, best_i + 1);
    while i_hi > 0 && line[i_hi] < t90 { i_hi -= 1; }
    while i_lo + 1 < line.len() && line[i_lo] > t10 { i_lo += 1; }
    let lx = |a: usize, b: usize, thr: f32| { let d = line[a] - line[b]; if d.abs() < 1e-4 { a as f32 } else { a as f32 + ((line[a] - thr) / d).clamp(0.0, 1.0) } };
    let p90 = if i_hi + 1 < line.len() && line[i_hi] >= t90 && line[i_hi + 1] < t90 { lx(i_hi, i_hi + 1, t90) } else { i_hi as f32 };
    let p10 = if i_lo > 0 && line[i_lo - 1] > t10 && line[i_lo] <= t10 { lx(i_lo - 1, i_lo, t10) } else { i_lo as f32 };
    Some((p10 - p90).max(1.0))
}

#[inline]
fn sample_rgb(rgba: &[u8], w: usize, x: usize, y: usize) -> [f32; 3] { let o = (y * w + x) * 4; [rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32] }
#[inline]
fn luma(rgb: [f32; 3]) -> f32 { 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] }
#[inline]
fn saturation(rgb: [f32; 3]) -> f32 { let (mx, mn) = (rgb[0].max(rgb[1]).max(rgb[2]), rgb[0].min(rgb[1]).min(rgb[2])); if mx < 1.0 { 0.0 } else { (mx - mn) / mx } }
fn round_n(v: f32, scale: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * scale) / scale) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::ir::{GeometryIR, SocketIR, SubmeshIR};
    use crate::raster::Projection;

    fn mk_sock(name: &str, position: [f32; 3]) -> SocketIR {
        SocketIR { name: name.into(), parent_joint: None, position, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() }
    }
    fn ortho_cam() -> Camera { Camera::look_at([0.0, 0.0, 1.0], [0.0; 3], [0.0, 1.0, 0.0], Projection::Ortho { half_height: 0.10, near: 0.01, far: 5.0 }) }
    fn paint_circle(buf: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, c: [u8; 4]) {
        for y in 0..h { for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            if dx * dx + dy * dy <= r * r { buf[(y as usize * w as usize + x as usize) * 4..][..4].copy_from_slice(&c); }
        }}
    }

    #[test]
    fn superior_sclera_detects_startled_vs_covered_eye() {
        let (w, h, cam) = (128u32, 128u32, ortho_cam());
        let mut asset = AssetIR::new("eye_test");
        asset.sockets = vec![
            mk_sock("head.eye_l.pupil", [0.0, 0.0, 0.0]), mk_sock("head.eye_l.upper", [0.0, 0.025, 0.0]),
            mk_sock("head.eye_l.lower", [0.0, -0.025, 0.0]), mk_sock("head.eye_l.inner", [-0.04, 0.0, 0.0]), mk_sock("head.eye_l.outer", [0.04, 0.0, 0.0]),
        ];
        let mut startled = vec![235u8; (w * h * 4) as usize];
        paint_circle(&mut startled, w, h, 64.0, 64.0, 7.0, [30, 35, 45, 255]);
        let r_bad = audit_features_3d_and_pixels(&asset, &[], &startled, w, h, &cam);
        assert!(r_bad.superior_sclera_show_px > 10 && !r_bad.passed_neutral_eye_gate && r_bad.iris_vertical_fill_ratio < 0.70);

        let mut neutral = vec![235u8; (w * h * 4) as usize];
        paint_circle(&mut neutral, w, h, 64.0, 61.0, 17.0, [35, 42, 52, 255]);
        let r_ok = audit_features_3d_and_pixels(&asset, &[], &neutral, w, h, &cam);
        assert_eq!(r_ok.superior_sclera_show_px, 0);
        assert!(r_ok.passed_neutral_eye_gate && r_ok.iris_vertical_fill_ratio > 0.85);
    }

    #[test]
    fn tooth_crown_counter_distinguishes_picket_fence_from_broad_crowns() {
        let (w, h, cam) = (160u32, 160u32, ortho_cam());
        let mut asset = AssetIR::new("teeth_test");
        asset.sockets = vec![
            mk_sock("head.mouth.corner_l", [0.05, 0.0, 0.0]), mk_sock("head.mouth.corner_r", [-0.05, 0.0, 0.0]),
            mk_sock("head.mouth.stomion", [0.0, 0.0, 0.0]), mk_sock("head.mouth.upper_mid", [0.0, 0.015, 0.0]), mk_sock("head.mouth.lower_mid", [0.0, -0.015, 0.0]),
        ];
        let paint = |count: usize| -> Vec<u8> {
            let mut buf = vec![30u8; (w * h * 4) as usize];
            for x in 48..112 {
                let rel = (x - 48) as f32;
                let cell = 64.0 / count as f32;
                let col = if rel >= cell && (rel % cell) < 1.5 { [70, 55, 55, 255] } else { [225, 222, 215, 255] };
                for y in 72..88 { buf[(y * w as usize + x) * 4..][..4].copy_from_slice(&col); }
            }
            buf
        };
        let r_broad = audit_features_3d_and_pixels(&asset, &[], &paint(5), w, h, &cam);
        let r_picket = audit_features_3d_and_pixels(&asset, &[], &paint(10), w, h, &cam);
        assert_eq!(r_broad.visible_tooth_crowns, 5);
        assert_eq!(r_picket.visible_tooth_crowns, 10);
        assert!(r_broad.central_incisor_width_px > r_picket.central_incisor_width_px);
    }

    #[test]
    fn mustache_to_beard_3d_gap_and_hairline_gradient() {
        let build = |bx: f32| -> (AssetIR, Vec<[f32; 3]>) {
            let g = GeometryIR {
                positions: vec![
                    [-0.026, 0.0, 0.05], [0.0, 0.004, 0.055], [0.026, 0.0, 0.05],
                    [bx, -0.002, 0.048], [bx + 0.015, -0.015, 0.04], [bx, -0.02, 0.042],
                    [-bx, -0.002, 0.048], [-bx - 0.015, -0.015, 0.04], [-bx, -0.02, 0.042],
                ],
                indices: vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
                submeshes: vec![
                    SubmeshIR { name: "mustache".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None },
                    SubmeshIR { name: "beard".into(), material_index: 0, first_index: 3, index_count: 6, zone_bit: None },
                ],
                ..GeometryIR::default()
            };
            let pos = g.positions.clone();
            let mut a = AssetIR::new("beard_test");
            a.geometry = g;
            a.sockets = vec![mk_sock("head.face.glabella", [0.0, 0.0, 0.0]), mk_sock("head.hair.trichion", [0.0, 0.06, 0.0])];
            (a, pos)
        };
        let cam = ortho_cam();
        let (a_ok, p_ok) = build(0.028);
        let r_ok = audit_features_3d_and_pixels(&a_ok, &p_ok, &[], 0, 0, &cam);
        assert!(r_ok.mustache_to_beard_gap_mm < 4.0 && r_ok.passed_beard_continuity_gate);

        let (w, h) = (100u32, 100u32);
        let make_hl = |ramp: f32| -> Vec<u8> {
            let mut buf = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                let v = dmath::round(35.0 + 165.0 * ((y as f32 - 20.0) / ramp).clamp(0.0, 1.0)) as u8;
                for x in 0..w { buf[(y as usize * w as usize + x as usize) * 4..][..4].copy_from_slice(&[v, v, v, 255]); }
            }
            buf
        };
        let (a_det, p_det) = build(0.042);
        let r_hard = audit_features_3d_and_pixels(&a_det, &p_det, &make_hl(0.5), w, h, &cam);
        let r_soft = audit_features_3d_and_pixels(&a_det, &p_det, &make_hl(7.0), w, h, &cam);
        assert!(r_hard.mustache_to_beard_gap_mm > 14.0 && !r_hard.passed_beard_continuity_gate);
        assert!(r_soft.hairline_edge_gradient_px > r_hard.hairline_edge_gradient_px + 2.5);
        assert!(r_soft.to_json().get("mustache_to_beard_gap_mm").is_some());
    }
}
