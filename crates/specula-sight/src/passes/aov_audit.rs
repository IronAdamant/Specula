//! GPU AOV / Material-Channel Decomposition Sheet & Numeric Audit (`aov_audit`).
//!
//! Composes a deterministic 2×3 labeled contact sheet (`Albedo | World Normal | Roughness` over
//! `Cavity AO | Diffuse+SSS | Specular`) via [`Canvas`] + 5×7 bitmap text, and computes per-zone
//! roughness variance, upper-lid-to-eyeball AO darkening drop, corneal specular catchlight peak,
//! and interior skin normal-gradient detail energy (`specula_core::dmath`, `BTreeMap` only).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};

use crate::geom::resolve_socket_world;
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};
use crate::raster::{Camera, Canvas, Rgba8};

const BG: Rgba8 = [14, 16, 22, 255];
const DIVIDER: Rgba8 = [72, 82, 100, 255];
const BADGE_BG: Rgba8 = [10, 12, 18, 220];
const BADGE_FG: Rgba8 = [240, 245, 252, 255];

/// Six aligned RGBA8 AOV frames (`width × height`) matching Specula's `form.spesh` AOV modes.
#[derive(Clone, Copy, Debug)]
pub struct AovChannelSet<'a> {
    pub width: u32,
    pub height: u32,
    pub albedo: &'a [u8],
    pub normal: &'a [u8],
    pub roughness: &'a [u8],
    pub cavity_ao: &'a [u8],
    pub diffuse_sss: &'a [u8],
    pub specular: &'a [u8],
}

impl<'a> AovChannelSet<'a> {
    fn is_valid(&self) -> bool {
        let need = (self.width as usize).saturating_mul(self.height as usize).saturating_mul(4);
        self.width >= 4 && self.height >= 4
            && [self.albedo, self.normal, self.roughness, self.cavity_ao, self.diffuse_sss, self.specular]
                .iter().all(|b| b.len() >= need)
    }
}

/// Numeric per-zone material-channel audit metrics and Phase 6A gate verdicts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AovAuditReport {
    pub forehead_roughness_mean: f32,
    pub forehead_roughness_std: f32,
    pub cheek_roughness_mean: f32,
    pub cheek_roughness_std: f32,
    pub upper_lid_eyeball_ao_drop: f32,
    pub corneal_spec_peak_luma: f32,
    pub skin_normal_grad_energy: f32,
    pub skin_pixel_count: u32,
    pub eye_pixel_count: u32,
    pub passed_roughness_variance_gate: bool,
    pub passed_eye_ao_gate: bool,
    pub passed_corneal_spec_gate: bool,
    pub passed_normal_detail_gate: bool,
    pub passed_aov_gate: bool,
}

impl AovAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("forehead_roughness_mean", Json::from(rn(self.forehead_roughness_mean, 10000.0))),
            ("forehead_roughness_std", Json::from(rn(self.forehead_roughness_std, 10000.0))),
            ("cheek_roughness_mean", Json::from(rn(self.cheek_roughness_mean, 10000.0))),
            ("cheek_roughness_std", Json::from(rn(self.cheek_roughness_std, 10000.0))),
            ("upper_lid_eyeball_ao_drop", Json::from(rn(self.upper_lid_eyeball_ao_drop, 10000.0))),
            ("corneal_spec_peak_luma", Json::from(rn(self.corneal_spec_peak_luma, 100.0))),
            ("skin_normal_grad_energy", Json::from(rn(self.skin_normal_grad_energy, 10000.0))),
            ("skin_pixel_count", Json::from(self.skin_pixel_count)),
            ("eye_pixel_count", Json::from(self.eye_pixel_count)),
            ("passed_roughness_variance_gate", Json::from(self.passed_roughness_variance_gate)),
            ("passed_eye_ao_gate", Json::from(self.passed_eye_ao_gate)),
            ("passed_corneal_spec_gate", Json::from(self.passed_corneal_spec_gate)),
            ("passed_normal_detail_gate", Json::from(self.passed_normal_detail_gate)),
            ("passed_aov_gate", Json::from(self.passed_aov_gate)),
        ])
    }
}

/// Composes the 2×3 labeled AOV contact sheet (`ALBEDO | WORLD NORMAL | ROUGHNESS` over
/// `CAVITY AO | DIFFUSE+SSS | SPECULAR`) onto a deterministic [`Canvas`] (`.to_png()` for PNG).
pub fn compose_aov_sheet(channels: &AovChannelSet<'_>, tile_size: u32) -> Canvas {
    let tw = tile_size.clamp(64, 1024);
    let th = if channels.width > 0 && channels.height > 0 {
        ((u64::from(tw) * u64::from(channels.height)) / u64::from(channels.width)).clamp(64, 1024) as u32
    } else { tw };
    let (header_h, out_w) = (22u32, tw.saturating_mul(3));
    let out_h = header_h.saturating_add(th.saturating_mul(2));
    let mut sheet = Canvas::new(out_w, out_h, BG);
    sheet.draw_text(8, 7, "AOV MATERIAL DECOMPOSITION SHEET (2X3)", BADGE_FG, 1);
    sheet.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);

    let panels: [(&str, &[u8]); 6] = [
        ("01 ALBEDO", channels.albedo), ("02 WORLD NORMAL", channels.normal),
        ("03 ROUGHNESS", channels.roughness), ("04 CAVITY AO", channels.cavity_ao),
        ("05 DIFFUSE+SSS", channels.diffuse_sss), ("06 SPECULAR", channels.specular),
    ];
    for (idx, (label, buf)) in panels.into_iter().enumerate() {
        let (ox, oy) = (((idx % 3) as u32) * tw, header_h + ((idx / 3) as u32) * th);
        blit_scaled_rgba(&mut sheet, ox, oy, tw, th, buf, channels.width, channels.height);
        sheet.draw_label_badge(ox as i32 + 6, oy as i32 + 6, label, BADGE_FG, BADGE_BG);
    }
    for c in 1..3 {
        let x = (c * tw) as i32;
        sheet.draw_line_2d(x, header_h as i32, x, out_h as i32 - 1, DIVIDER);
    }
    sheet.draw_line_2d(0, (header_h + th) as i32, out_w as i32 - 1, (header_h + th) as i32, DIVIDER);
    sheet
}

/// Audits all 6 AOV channels against projected semantic masks & facial landmarks.
pub fn audit_aov_channels(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    channels: &AovChannelSet<'_>,
    camera: &Camera,
) -> AovAuditReport {
    if !channels.is_valid() { return AovAuditReport::default(); }
    let (w, h) = (channels.width as usize, channels.height as usize);
    let lm: BTreeMap<String, [f32; 3]> =
        asset.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(asset, s).0)).collect();
    let (skin_mask, mut eye_mask) = rasterize_skin_and_eye_masks(asset, posed_pos, channels.width, channels.height, camera);
    if !eye_mask.iter().any(|&b| b) {
        mark_eye_mask_from_sockets(&lm, channels.width, channels.height, camera, &mut eye_mask);
    }
    let bounds = mask_bounds(&skin_mask, w, h, channels.albedo);
    let (y_brow, y_mouth, ex_lo, ex_hi) = zone_cuts(&lm, channels.width, channels.height, camera, bounds);

    let (mut fh_s, mut fh_q, mut fh_n) = (0.0f64, 0.0f64, 0u32);
    let (mut ck_s, mut ck_q, mut ck_n) = (0.0f64, 0.0f64, 0u32);
    let (mut skin_n, mut grad_s, mut grad_n) = (0u32, 0.0f64, 0u32);
    let (mut all_eye_pixels, mut wet_eye_pixels) = (Vec::new(), Vec::new());

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let (pidx, o) = (row + x, (row + x) * 4);
            if channels.albedo[o + 3] < 128 { continue; }
            if eye_mask[pidx] {
                let rough = sample_luma(channels.roughness, o) / 255.0;
                let ao = sample_luma(channels.cavity_ao, o) / 255.0;
                // Sample max specular within a 1-px wet/eye neighborhood so pinpoint catchlights
                // at full-head portrait distance are never missed on sub-pixel mask edges.
                let mut spec = sample_luma(channels.specular, o);
                for dy in -1i32..=1 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 { continue; }
                    for dx in -1i32..=1 {
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 { continue; }
                        let np = ny as usize * w + nx as usize;
                        if eye_mask[np] || sample_luma(channels.roughness, np * 4) / 255.0 < 0.28 {
                            spec = spec.max(sample_luma(channels.specular, np * 4));
                        }
                    }
                }
                all_eye_pixels.push((y, ao, spec));
                // Filter to actual wet eyeball cornea/sclera pixels (roughness 0.04-0.14 < 0.28),
                // excluding white-AO Hair eyelashes (rough >= 0.45) and skin lids (rough >= 0.34).
                if rough < 0.28 { wet_eye_pixels.push((y, ao, spec)); }
                continue;
            }
            if !skin_mask[pidx] { continue; }
            skin_n += 1;
            let rough = f64::from(sample_luma(channels.roughness, o)) / 255.0;
            let (fx, fy) = (x as f32, y as f32);
            if fx >= ex_lo && fx <= ex_hi {
                if fy < y_brow { fh_s += rough; fh_q += rough * rough; fh_n += 1; }
                else if fy <= y_mouth { ck_s += rough; ck_q += rough * rough; ck_n += 1; }
            }
            if x + 1 < w && y + 1 < h && skin_mask[pidx + 1] && skin_mask[pidx + w]
                && !eye_mask[pidx + 1] && !eye_mask[pidx + w]
            {
                let n0 = decode_normal(channels.normal, o);
                let dx2 = dist_sq3(decode_normal(channels.normal, (pidx + 1) * 4), n0);
                let dy2 = dist_sq3(decode_normal(channels.normal, (pidx + w) * 4), n0);
                grad_s += (dx2 + dy2).sqrt();
                grad_n += 1;
            }
        }
    }

    let (fh_mean, fh_std) = mean_and_std(fh_s, fh_q, fh_n);
    let (ck_mean, ck_std) = mean_and_std(ck_s, ck_q, ck_n);
    let normal_grad = if grad_n > 0 { (grad_s / f64::from(grad_n)) as f32 } else { 0.0 };
    let eye_pixels = if wet_eye_pixels.len() >= 8 { &wet_eye_pixels } else { &all_eye_pixels };
    let (ao_drop, spec_peak, eye_span_y) = summarize_eye_aov(eye_pixels);

    let rough_ok = (fh_n > 0 || ck_n > 0) && (fh_n == 0 || fh_std >= 0.015) && (ck_n == 0 || ck_std >= 0.015);
    let eye_ao_ok = !eye_pixels.is_empty() && ao_drop >= 0.25;
    // Isolated specular AOV has zero diffuse base; full-head portraits (< 32 px eye height)
    // filter micro-glints to ~95-120 luma vs <= 35 for matte/plastic eyes.
    let spec_min = if eye_span_y < 32 { 90.0 } else { 120.0 };
    let spec_ok = !eye_pixels.is_empty() && spec_peak >= spec_min;
    let norm_ok = skin_n > 0 && normal_grad >= 0.012;

    AovAuditReport {
        forehead_roughness_mean: fh_mean, forehead_roughness_std: fh_std,
        cheek_roughness_mean: ck_mean, cheek_roughness_std: ck_std,
        upper_lid_eyeball_ao_drop: ao_drop, corneal_spec_peak_luma: spec_peak,
        skin_normal_grad_energy: normal_grad, skin_pixel_count: skin_n, eye_pixel_count: eye_pixels.len() as u32,
        passed_roughness_variance_gate: rough_ok, passed_eye_ao_gate: eye_ao_ok,
        passed_corneal_spec_gate: spec_ok, passed_normal_detail_gate: norm_ok,
        passed_aov_gate: rough_ok && eye_ao_ok && spec_ok && norm_ok,
    }
}

fn summarize_eye_aov(eye_pixels: &[(usize, f32, f32)]) -> (f32, f32, usize) {
    if eye_pixels.is_empty() { return (0.0, 0.0, 0); }
    let (y_min, y_max) = eye_pixels.iter().fold((usize::MAX, 0usize), |(lo, hi), &(y, _, _)| (lo.min(y), hi.max(y)));
    let span = y_max.saturating_sub(y_min);
    let cut = y_min + (span * 25 / 100).max(1);
    let (mut up_s, mut up_n, mut lo_s, mut lo_n) = (0.0f64, 0u32, 0.0f64, 0u32);
    let mut peak = 0.0f32;
    for &(y, ao, spec) in eye_pixels {
        peak = peak.max(spec);
        if y <= cut { up_s += f64::from(ao); up_n += 1; } else { lo_s += f64::from(ao); lo_n += 1; }
    }
    let drop = if up_n > 0 && lo_n > 0 {
        let (um, lm) = (up_s / f64::from(up_n), lo_s / f64::from(lo_n));
        if lm > 1e-4 { ((lm - um) / lm).clamp(-1.0, 1.0) as f32 } else { 0.0 }
    } else { 0.0 };
    (drop, peak, span)
}

#[allow(clippy::too_many_arguments)]
fn blit_scaled_rgba(dst: &mut Canvas, ox: u32, oy: u32, tw: u32, th: u32, src: &[u8], sw: u32, sh: u32) {
    let need = (sw as usize).saturating_mul(sh as usize).saturating_mul(4);
    if sw == 0 || sh == 0 || src.len() < need {
        dst.fill_rect(ox as i32, oy as i32, tw as i32, th as i32, [24, 26, 34, 255]);
        return;
    }
    for py in 0..th {
        let sy = ((u64::from(py) * u64::from(sh)) / u64::from(th)).min(u64::from(sh - 1)) as usize;
        for px in 0..tw {
            let sx = ((u64::from(px) * u64::from(sw)) / u64::from(tw)).min(u64::from(sw - 1)) as usize;
            let o = (sy * sw as usize + sx) * 4;
            dst.put_pixel((ox + px) as i32, (oy + py) as i32, [src[o], src[o + 1], src[o + 2], 255]);
        }
    }
}

fn rasterize_skin_and_eye_masks(asset: &AssetIR, posed_pos: &[[f32; 3]], w: u32, h: u32, cam: &Camera) -> (Vec<bool>, Vec<bool>) {
    let n = (w as usize) * (h as usize);
    if posed_pos.is_empty() || asset.geometry.indices.len() < 3 { return (vec![true; n], vec![false; n]); }
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let mut tri_cls = vec![SemanticClass::Skin; tris.len()];
    if !asset.geometry.submeshes.is_empty() {
        tri_cls.fill(SemanticClass::Other);
        for sm in &asset.geometry.submeshes {
            let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
            let cls = classify_semantic_submesh(&sm.name, mat);
            let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len()));
            for slot in &mut tri_cls[s..e] { *slot = cls; }
        }
    }
    let proj: Vec<Option<[f32; 3]>> = posed_pos.iter().map(|&p| cam.project(p, w, h).map(|s| [s.x, s.y, s.depth])).collect();
    let (mut depth, mut cls_buf) = (vec![f32::INFINITY; n], vec![SemanticClass::Background; n]);
    for (ti, &t) in tris.iter().enumerate() {
        let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) = (proj.get(t[0] as usize), proj.get(t[1] as usize), proj.get(t[2] as usize)) else { continue };
        let area = edge_fn(p0, p1, p2);
        if area.abs() < 1e-4 || !area.is_finite() { continue; }
        let inv = 1.0 / area;
        let x0 = dmath::floor(p0[0].min(p1[0]).min(p2[0])).max(0.0) as usize;
        let x1 = (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as usize).min(w as usize - 1);
        let y0 = dmath::floor(p0[1].min(p1[1]).min(p2[1])).max(0.0) as usize;
        let y1 = (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as usize).min(h as usize - 1);
        for y in y0..=y1 {
            let (py, row) = (y as f32 + 0.5, y * w as usize);
            for x in x0..=x1 {
                let pt = [x as f32 + 0.5, py, 0.0];
                let w0 = edge_fn(p1, p2, pt) * inv;
                if w0 < -1e-4 { continue; }
                let w1 = edge_fn(p2, p0, pt) * inv;
                if w1 < -1e-4 || 1.0 - w0 - w1 < -1e-4 { continue; }
                let z = w0 * p0[2] + w1 * p1[2] + (1.0 - w0 - w1) * p2[2];
                if z < depth[row + x] { depth[row + x] = z; cls_buf[row + x] = tri_cls[ti]; }
            }
        }
    }
    let (mut skin, mut eye, mut any_skin) = (vec![false; n], vec![false; n], false);
    for (i, &c) in cls_buf.iter().enumerate() {
        if c == SemanticClass::Skin { skin[i] = true; any_skin = true; }
        else if c == SemanticClass::Eye { eye[i] = true; }
    }
    if !any_skin { skin.fill(true); }
    (skin, eye)
}

fn mark_eye_mask_from_sockets(lm: &BTreeMap<String, [f32; 3]>, w: u32, h: u32, cam: &Camera, eye_mask: &mut [bool]) {
    for side in ["l", "r"] {
        let pup = lm.get(&format!("head.eye_{side}.pupil")).or_else(|| lm.get(&format!("head.eye_{side}.center")));
        let (Some(&pup), Some(&up), Some(&lo)) = (pup, lm.get(&format!("head.eye_{side}.upper")), lm.get(&format!("head.eye_{side}.lower"))) else { continue };
        let (Some(pp), Some(pu), Some(pl)) = (cam.project(pup, w, h), cam.project(up, w, h), cam.project(lo, w, h)) else { continue };
        let ry = (0.5 * (pu.y - pl.y).abs()).max(2.0);
        let rx = match (
            lm.get(&format!("head.eye_{side}.inner")).and_then(|&p| cam.project(p, w, h)),
            lm.get(&format!("head.eye_{side}.outer")).and_then(|&p| cam.project(p, w, h)),
        ) { (Some(a), Some(b)) => (0.5 * (a.x - b.x).abs()).max(2.0), _ => ry * 1.45 };
        let (x0, x1) = (dmath::floor(pp.x - rx).clamp(0.0, (w - 1) as f32) as usize, dmath::ceil(pp.x + rx).clamp(0.0, (w - 1) as f32) as usize);
        let (y0, y1) = (dmath::floor(pp.y - ry).clamp(0.0, (h - 1) as f32) as usize, dmath::ceil(pp.y + ry).clamp(0.0, (h - 1) as f32) as usize);
        for y in y0..=y1 {
            let ny = (y as f32 - pp.y) / ry;
            for x in x0..=x1 {
                let nx = (x as f32 - pp.x) / rx;
                if nx * nx + ny * ny <= 1.0 { eye_mask[y * w as usize + x] = true; }
            }
        }
    }
}

fn mask_bounds(mask: &[bool], w: usize, h: usize, rgba: &[u8]) -> (f32, f32, f32, f32) {
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0usize, h, 0usize);
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if mask[row + x] && rgba[(row + x) * 4 + 3] >= 128 {
                x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y);
            }
        }
    }
    if x0 <= x1 && y0 <= y1 { (x0 as f32, x1 as f32, y0 as f32, y1 as f32) } else { (0.0, (w - 1) as f32, 0.0, (h - 1) as f32) }
}

fn zone_cuts(lm: &BTreeMap<String, [f32; 3]>, w: u32, h: u32, cam: &Camera, b: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let (x0, x1, y0, y1) = b;
    let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let py = |k: &str| lm.get(k).and_then(|&p| cam.project(p, w, h)).map(|s| s.y);
    let px = |k: &str| lm.get(k).and_then(|&p| cam.project(p, w, h)).map(|s| s.x);
    let y_brow = py("head.face.glabella").or_else(|| py("head.brow_l.peak")).unwrap_or(y0 + bh * 0.35);
    let y_mouth = py("head.mouth.stomion").or_else(|| py("head.mouth.upper_mid")).unwrap_or(y0 + bh * 0.68);
    let ex_a = px("head.face.zygion_r").or_else(|| px("head.face.tragion_r")).unwrap_or(x0 + bw * 0.10);
    let ex_b = px("head.face.zygion_l").or_else(|| px("head.face.tragion_l")).unwrap_or(x1 - bw * 0.10);
    (y_brow, y_mouth, ex_a.min(ex_b), ex_a.max(ex_b))
}

fn mean_and_std(sum: f64, sum_sq: f64, n: u32) -> (f32, f32) {
    if n == 0 { return (0.0, 0.0); }
    let m = sum / f64::from(n);
    (m as f32, (sum_sq / f64::from(n) - m * m).max(0.0).sqrt() as f32)
}

#[inline] fn edge_fn(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 { (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]) }
#[inline] fn sample_luma(rgba: &[u8], o: usize) -> f32 { 0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2]) }
#[inline] fn decode_normal(rgba: &[u8], o: usize) -> [f64; 3] {
    let v = [f64::from(rgba[o]) / 127.5 - 1.0, f64::from(rgba[o + 1]) / 127.5 - 1.0, f64::from(rgba[o + 2]) / 127.5 - 1.0];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}
#[inline] fn dist_sq3(a: [f64; 3], b: [f64; 3]) -> f64 { let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]); dx * dx + dy * dy + dz * dz }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::ir::SocketIR;
    use crate::raster::Projection;

    fn mk_sock(name: &str, position: [f32; 3]) -> SocketIR {
        SocketIR { name: name.into(), parent_joint: None, position, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() }
    }
    fn face_fixture() -> (AssetIR, Camera) {
        let mut a = AssetIR::new("aov_face");
        a.sockets = vec![
            mk_sock("head.face.glabella", [0.0, 0.03, 0.0]), mk_sock("head.mouth.stomion", [0.0, -0.04, 0.0]),
            mk_sock("head.eye_l.pupil", [0.03, 0.015, 0.0]), mk_sock("head.eye_l.upper", [0.03, 0.030, 0.0]),
            mk_sock("head.eye_l.lower", [0.03, 0.000, 0.0]), mk_sock("head.eye_l.inner", [0.012, 0.015, 0.0]),
            mk_sock("head.eye_l.outer", [0.048, 0.015, 0.0]),
        ];
        (a, Camera::look_at([0.0, 0.0, 1.0], [0.0; 3], [0.0, 1.0, 0.0], Projection::Ortho { half_height: 0.10, near: 0.01, far: 5.0 }))
    }

    #[test]
    fn realistic_aov_passes_and_plastic_sticker_eyes_fail() {
        let (asset, cam) = face_fixture();
        let (w, h) = (96u32, 96u32);
        let n = (w * h * 4) as usize;
        let (mut albedo, mut normal, mut rough, mut ao, mut diff, mut spec) =
            (vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n]);
        for y in 0..h { for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            albedo[o..o + 4].copy_from_slice(&[198, 152, 128, 255]);
            let nx = (128i32 + (((x * 13 + y * 7) % 19) as i32 - 9) * 3).clamp(40, 215) as u8;
            let ny = (128i32 + (((x * 5 + y * 11) % 17) as i32 - 8) * 3).clamp(40, 215) as u8;
            normal[o..o + 4].copy_from_slice(&[nx, ny, 240, 255]);
            let r = (135u32 + ((x * 7 + y * 11) % 45)) as u8;
            rough[o..o + 4].copy_from_slice(&[r, r, r, 255]);
            let a = if y <= 38 { 110u8 } else { 235u8 };
            ao[o..o + 4].copy_from_slice(&[a, a, a, 255]);
            diff[o..o + 4].copy_from_slice(&[180, 130, 110, 255]);
            let s = if (x as i32 - 62).abs() <= 2 && (y as i32 - 40).abs() <= 2 { 245u8 } else { 22u8 };
            spec[o..o + 4].copy_from_slice(&[s, s, s, 255]);
        }}
        let set = AovChannelSet { width: w, height: h, albedo: &albedo, normal: &normal, roughness: &rough, cavity_ao: &ao, diffuse_sss: &diff, specular: &spec };
        let rep = audit_aov_channels(&asset, &[], &set, &cam);
        assert!(rep.passed_aov_gate && rep.forehead_roughness_std >= 0.04 && rep.upper_lid_eyeball_ao_drop > 0.40 && rep.corneal_spec_peak_luma >= 200.0 && rep.skin_normal_grad_energy > 0.05);
        let (c1, c2) = (compose_aov_sheet(&set, 96), compose_aov_sheet(&set, 96));
        assert_eq!(c1.rgba, c2.rgba);
        let dec = specula_core::png::decode(&c1.to_png()).expect("valid PNG");
        assert_eq!((dec.width, dec.height), (288, 214));

        let flat = |c: [u8; 4]| (0..(w * h)).flat_map(|_| c).collect::<Vec<u8>>();
        let (fa, fnm, fr, fao, fd, fs) = (flat([190, 150, 125, 255]), flat([128, 128, 255, 255]), flat([160, 160, 160, 255]), flat([240, 240, 240, 255]), flat([175, 135, 115, 255]), flat([25, 25, 25, 255]));
        let bad = audit_aov_channels(&asset, &[], &AovChannelSet { width: w, height: h, albedo: &fa, normal: &fnm, roughness: &fr, cavity_ao: &fao, diffuse_sss: &fd, specular: &fs }, &cam);
        assert!(!bad.passed_aov_gate && !bad.passed_roughness_variance_gate && !bad.passed_eye_ao_gate && !bad.passed_corneal_spec_gate && !bad.passed_normal_detail_gate);
    }

    #[test]
    fn wet_eyeball_filter_ignores_white_eyelashes_and_catches_full_head_glint() {
        let (asset, cam) = face_fixture();
        let (w, h) = (96u32, 96u32);
        let n = (w * h * 4) as usize;
        let (mut albedo, mut normal, mut rough, mut ao, mut diff, mut spec) =
            (vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n]);
        for y in 0..h { for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            albedo[o..o + 4].copy_from_slice(&[198, 152, 128, 255]);
            let nx = (128i32 + (((x * 13 + y * 7) % 19) as i32 - 9) * 3).clamp(40, 215) as u8;
            normal[o..o + 4].copy_from_slice(&[nx, 128, 240, 255]);
            let in_eye = (54..=71).contains(&x) && (34..=48).contains(&y);
            // Top 2 rows of eye are covered by white-AO hair eyelashes (rough = 0.65 -> 166, ao = 255).
            let is_lash = in_eye && y <= 35;
            let r = if is_lash { 166u8 } else if in_eye { 20u8 } else { (120u32 + ((x * 7 + y * 11) % 45)) as u8 };
            rough[o..o + 4].copy_from_slice(&[r, r, r, 255]);
            let a = if is_lash { 255u8 } else if in_eye && y <= 39 { 135u8 } else { 252u8 };
            ao[o..o + 4].copy_from_slice(&[a, a, a, 255]);
            diff[o..o + 4].copy_from_slice(&[180, 130, 110, 255]);
            // Realistic full-head 2x2 pinpoint corneal catchlight (~106 luma in isolated specular AOV).
            let s = if (61..=62).contains(&x) && (41..=42).contains(&y) { 106u8 } else { 28u8 };
            spec[o..o + 4].copy_from_slice(&[s, s, s, 255]);
        }}
        let set = AovChannelSet { width: w, height: h, albedo: &albedo, normal: &normal, roughness: &rough, cavity_ao: &ao, diffuse_sss: &diff, specular: &spec };
        let rep = audit_aov_channels(&asset, &[], &set, &cam);
        assert!(rep.passed_aov_gate, "expected wet-eye filtered AOV pass: {}", rep.to_json().to_pretty());
        assert!(rep.upper_lid_eyeball_ao_drop >= 0.35, "eyelash pollution must be excluded: {}", rep.upper_lid_eyeball_ao_drop);
        assert!((rep.corneal_spec_peak_luma - 106.0).abs() < 1.0);
    }
}
