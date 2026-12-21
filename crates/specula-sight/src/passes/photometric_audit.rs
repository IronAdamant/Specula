//! Per-zone skin photometric realism & clay plane-break dihedral audit (`photometric_audit`).
//!
//! Quantifies three-zone facial chromatic variation (forehead, vascular cheek/nose, jaw/chin,
//! ears), warm hemoglobin subsurface-scattering terminator red-shift, and p90 adjacent-triangle
//! dihedral plane-break angles across six sculpted facial landmark zones.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, zero `unsafe`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::{bounds_of_positions, resolve_socket_world};
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};
use crate::raster::Camera;

/// Per-zone chromatic and luminance statistics over visible skin pixels.
#[derive(Clone, Debug, Default)]
pub struct ZoneColorStats {
    pub zone: String,
    pub pixel_count: u32,
    pub mean_rgb: [f32; 3],
    pub mean_luma: f32,
    pub redness_rg: f32,
    pub warmth_rb: f32,
}

impl ZoneColorStats {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("zone", Json::from(self.zone.as_str())),
            ("pixel_count", Json::from(self.pixel_count)),
            ("mean_rgb", Json::arr(self.mean_rgb.map(|c| Json::from(round_n(c, 100.0))))),
            ("mean_luma", Json::from(round_n(self.mean_luma, 100.0))),
            ("redness_rg", Json::from(round_n(self.redness_rg, 10000.0))),
            ("warmth_rb", Json::from(round_n(self.warmth_rb, 10000.0))),
        ])
    }
}

/// Complete skin photometric realism and sculpted plane-break dihedral report.
#[derive(Clone, Debug, Default)]
pub struct PhotometricAuditReport {
    pub zones: BTreeMap<String, ZoneColorStats>,
    pub cheek_vs_forehead_redness_delta: f32,
    pub forehead_vs_jaw_warmth_delta: f32,
    pub sss_terminator_red_shift: f32,
    pub clay_plane_break_deg: BTreeMap<String, f32>,
}

impl PhotometricAuditReport {
    pub fn to_json(&self) -> Json {
        let zones: Vec<(&str, Json)> = self.zones.iter().map(|(k, v)| (k.as_str(), v.to_json())).collect();
        let breaks: Vec<(&str, Json)> = self.clay_plane_break_deg.iter().map(|(k, &v)| (k.as_str(), Json::from(round_n(v, 100.0)))).collect();
        Json::obj([
            ("zones", Json::obj(zones)),
            ("cheek_vs_forehead_redness_delta", Json::from(round_n(self.cheek_vs_forehead_redness_delta, 10000.0))),
            ("forehead_vs_jaw_warmth_delta", Json::from(round_n(self.forehead_vs_jaw_warmth_delta, 10000.0))),
            ("sss_terminator_red_shift", Json::from(round_n(self.sss_terminator_red_shift, 10000.0))),
            ("clay_plane_break_deg", Json::obj(breaks)),
        ])
    }
}

/// Audits per-zone skin chromaticity, SSS terminator red-shift, and sculpted clay dihedral
/// plane breaks across six anatomical landmark zones.
pub fn audit_skin_photometry(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    frame_rgba: &[u8],
    width: u32,
    height: u32,
    camera: &Camera,
) -> PhotometricAuditReport {
    let lm: BTreeMap<String, [f32; 3]> = asset
        .sockets
        .iter()
        .map(|s| (s.name.clone(), resolve_socket_world(asset, s).0))
        .collect();
    let mut rep = PhotometricAuditReport {
        clay_plane_break_deg: compute_clay_plane_breaks(asset, posed_pos, &lm),
        ..PhotometricAuditReport::default()
    };
    let (w, h) = (width as usize, height as usize);
    if w < 4 || h < 4 || frame_rgba.len() < w * h * 4 { return rep; }

    let skin_mask = rasterize_skin_mask(asset, posed_pos, width, height, camera);
    let cuts = projected_zone_cuts(&lm, width, height, camera, skin_pixel_bounds(&skin_mask, w, h, frame_rgba));

    #[derive(Default)]
    struct Acc { n: u32, r: f64, g: f64, b: f64, luma: f64, rg: f64, rb: f64 }
    let mut accs: BTreeMap<&'static str, Acc> = ["forehead", "cheek_nose", "jaw_chin", "ears"]
        .into_iter().map(|z| (z, Acc::default())).collect();
    let (mut term_rg, mut term_n, mut core_rg, mut core_n) = (0.0f64, 0u32, 0.0f64, 0u32);

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if !skin_mask[row + x] { continue; }
            let o = (row + x) * 4;
            if frame_rgba[o + 3] < 128 { continue; }
            let rgb = [frame_rgba[o] as f32, frame_rgba[o + 1] as f32, frame_rgba[o + 2] as f32];
            let l = luma(rgb);
            if !(18.0..=250.0).contains(&l) { continue; }
            let (rg, rb) = (chromatic_rg(rgb), chromatic_rb(rgb));
            if (40.0..=120.0).contains(&l) { term_rg += rg as f64; term_n += 1; }
            else if (140.0..=220.0).contains(&l) { core_rg += rg as f64; core_n += 1; }
            if let Some(a) = accs.get_mut(classify_skin_pixel_zone(x as f32, y as f32, &cuts)) {
                a.n += 1; a.r += rgb[0] as f64; a.g += rgb[1] as f64; a.b += rgb[2] as f64;
                a.luma += l as f64; a.rg += rg as f64; a.rb += rb as f64;
            }
        }
    }
    for (name, a) in accs {
        let inv = if a.n > 0 { 1.0 / a.n as f64 } else { 0.0 };
        rep.zones.insert(name.to_owned(), ZoneColorStats {
            zone: name.to_owned(), pixel_count: a.n,
            mean_rgb: [(a.r * inv) as f32, (a.g * inv) as f32, (a.b * inv) as f32],
            mean_luma: (a.luma * inv) as f32, redness_rg: (a.rg * inv) as f32, warmth_rb: (a.rb * inv) as f32,
        });
    }
    if let (Some(f), Some(c)) = (rep.zones.get("forehead"), rep.zones.get("cheek_nose")) {
        if f.pixel_count > 0 && c.pixel_count > 0 { rep.cheek_vs_forehead_redness_delta = c.redness_rg - f.redness_rg; }
    }
    if let (Some(f), Some(j)) = (rep.zones.get("forehead"), rep.zones.get("jaw_chin")) {
        if f.pixel_count > 0 && j.pixel_count > 0 { rep.forehead_vs_jaw_warmth_delta = f.warmth_rb - j.warmth_rb; }
    }
    if term_n > 0 && core_n > 0 {
        rep.sss_terminator_red_shift = (term_rg / term_n as f64 - core_rg / core_n as f64) as f32;
    }
    rep
}

struct ZoneCuts { y_brow: f32, y_mouth: f32, ear_x_lo: f32, ear_x_hi: f32, ear_y_lo: f32, ear_y_hi: f32 }

fn projected_zone_cuts(lm: &BTreeMap<String, [f32; 3]>, w: u32, h: u32, cam: &Camera, b: (f32, f32, f32, f32)) -> ZoneCuts {
    let (x0, x1, y0, y1) = b;
    let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let py = |k: &str| lm.get(k).and_then(|&p| cam.project(p, w, h)).map(|s| s.y);
    let px = |k: &str| lm.get(k).and_then(|&p| cam.project(p, w, h)).map(|s| s.x);
    let y_brow = py("head.face.glabella").or_else(|| py("head.brow_l.peak")).unwrap_or(y0 + bh * 0.35);
    let y_mouth = py("head.mouth.stomion").or_else(|| py("head.mouth.upper_mid")).unwrap_or(y0 + bh * 0.68);
    let ex_a = px("head.face.zygion_r").or_else(|| px("head.face.tragion_r")).unwrap_or(x0 + bw * 0.12);
    let ex_b = px("head.face.zygion_l").or_else(|| px("head.face.tragion_l")).unwrap_or(x1 - bw * 0.12);
    let ey_a = py("head.ear_l.top").unwrap_or(y_brow);
    let ey_b = py("head.ear_l.bottom").unwrap_or(y_mouth);
    ZoneCuts {
        y_brow, y_mouth,
        ear_x_lo: ex_a.min(ex_b), ear_x_hi: ex_a.max(ex_b),
        ear_y_lo: ey_a.min(ey_b), ear_y_hi: ey_a.max(ey_b),
    }
}

fn classify_skin_pixel_zone(x: f32, y: f32, c: &ZoneCuts) -> &'static str {
    if (x < c.ear_x_lo || x > c.ear_x_hi) && y >= c.ear_y_lo && y <= c.ear_y_hi { "ears" }
    else if y < c.y_brow { "forehead" }
    else if y <= c.y_mouth { "cheek_nose" }
    else { "jaw_chin" }
}

/// Z-buffered software skin mask aligned with `camera` (falls back to full frame if geometry is empty).
fn rasterize_skin_mask(asset: &AssetIR, posed_pos: &[[f32; 3]], w: u32, h: u32, cam: &Camera) -> Vec<bool> {
    let n = (w as usize) * (h as usize);
    if posed_pos.is_empty() || asset.geometry.indices.len() < 3 { return vec![true; n]; }
    let proj: Vec<Option<[f32; 3]>> = posed_pos.iter().map(|&p| cam.project(p, w, h).map(|s| [s.x, s.y, s.depth])).collect();
    let (mut depth, mut is_skin) = (vec![f32::INFINITY; n], vec![false; n]);
    let tri_skin = skin_triangle_flags(asset);
    for (ti, &t) in asset.geometry.indices.as_chunks::<3>().0.iter().enumerate() {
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
                if z < depth[row + x] { depth[row + x] = z; is_skin[row + x] = tri_skin[ti]; }
            }
        }
    }
    if is_skin.iter().any(|&b| b) { is_skin } else { vec![true; n] }
}

fn skin_pixel_bounds(mask: &[bool], w: usize, h: usize, rgba: &[u8]) -> (f32, f32, f32, f32) {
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

/// Computes p90 adjacent-triangle normal dihedral angles (deg) for 6 sculpted facial zones.
fn compute_clay_plane_breaks(asset: &AssetIR, posed_pos: &[[f32; 3]], lm: &BTreeMap<String, [f32; 3]>) -> BTreeMap<String, f32> {
    let mut out = BTreeMap::new();
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if tris.is_empty() || posed_pos.is_empty() { return out; }
    let tri_skin = skin_triangle_flags(asset);
    let mut face_nrm = vec![[0.0f32; 3]; tris.len()];
    let mut edge_tris: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (ti, &t) in tris.iter().enumerate() {
        if !tri_skin[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= posed_pos.len() || b >= posed_pos.len() || c >= posed_pos.len() { continue; }
        let n = math3::normalize(math3::tri_normal(posed_pos[a], posed_pos[b], posed_pos[c]));
        if math3::dot(n, n) < 0.5 { continue; }
        face_nrm[ti] = n;
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edge_tris.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(ti);
        }
    }
    let zones = build_landmark_zones(lm, posed_pos);
    let mut buckets: BTreeMap<&'static str, Vec<f32>> = zones.iter().map(|&(n, _, _)| (n, Vec::new())).collect();
    for ((u, v), inc) in &edge_tris {
        if inc.len() < 2 { continue; }
        let mid = math3::scale(math3::add(posed_pos[*u as usize], posed_pos[*v as usize]), 0.5);
        let deg = dmath::acos(math3::dot(face_nrm[inc[0]], face_nrm[inc[1]]).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
        for &(name, centers, rad) in &zones {
            let r2 = rad * rad;
            if centers.iter().flatten().any(|&c| { let d = math3::sub(mid, c); math3::dot(d, d) <= r2 }) {
                if let Some(v) = buckets.get_mut(name) { v.push(deg); }
            }
        }
    }
    for (name, mut vals) in buckets {
        if !vals.is_empty() {
            vals.sort_by(f32::total_cmp);
            out.insert(name.to_owned(), percentile(&vals, 0.90));
        }
    }
    out
}

type LandmarkZone = (&'static str, [Option<[f32; 3]>; 2], f32);

fn build_landmark_zones(lm: &BTreeMap<String, [f32; 3]>, pos: &[[f32; 3]]) -> Vec<LandmarkZone> {
    let get = |k: &str| lm.get(k).copied();
    let mid2 = |a: Option<[f32; 3]>, b: Option<[f32; 3]>| match (a, b) {
        (Some(p), Some(q)) => Some(math3::scale(math3::add(p, q), 0.5)),
        _ => None,
    };
    if get("head.face.glabella").is_some() || get("head.eye_l.pupil").is_some() || get("head.mouth.stomion").is_some() {
        return vec![
            ("eyelids", [get("head.eye_l.pupil").or_else(|| get("head.eye_l.center")), get("head.eye_r.pupil").or_else(|| get("head.eye_r.center"))], 0.020),
            ("nasolabial", [mid2(get("head.nose.ala_l"), get("head.mouth.corner_l")), mid2(get("head.nose.ala_r"), get("head.mouth.corner_r"))], 0.018),
            ("lips", [get("head.mouth.stomion").or_else(|| mid2(get("head.mouth.corner_l"), get("head.mouth.corner_r"))), None], 0.024),
            ("brow_ridge", [get("head.brow_l.peak").or_else(|| get("head.face.glabella")), get("head.brow_r.peak")], 0.020),
            ("nose_bridge", [mid2(get("head.face.sellion").or_else(|| get("head.face.glabella")), get("head.nose.tip")).or_else(|| get("head.nose.tip")), None], 0.018),
            ("cheek_zygoma", [get("head.cheek_l.apex").or_else(|| get("head.face.zygion_l")), get("head.cheek_r.apex").or_else(|| get("head.face.zygion_r"))], 0.026),
        ];
    }
    let (_, _, c, rad) = bounds_of_positions(pos);
    let r = rad.max(0.05);
    vec![
        ("eyelids", [Some([c[0] + r * 0.28, c[1] + r * 0.14, c[2] + r * 0.72]), Some([c[0] - r * 0.28, c[1] + r * 0.14, c[2] + r * 0.72])], r * 0.35),
        ("nasolabial", [Some([c[0] + r * 0.22, c[1] - r * 0.20, c[2] + r * 0.72]), Some([c[0] - r * 0.22, c[1] - r * 0.20, c[2] + r * 0.72])], r * 0.35),
        ("lips", [Some([c[0], c[1] - r * 0.32, c[2] + r * 0.78]), None], r * 0.35),
        ("brow_ridge", [Some([c[0], c[1] + r * 0.30, c[2] + r * 0.76]), None], r * 0.35),
        ("nose_bridge", [Some([c[0], c[1] + r * 0.02, c[2] + r * 0.85]), None], r * 0.35),
        ("cheek_zygoma", [Some([c[0] + r * 0.45, c[1] - r * 0.04, c[2] + r * 0.62]), Some([c[0] - r * 0.45, c[1] - r * 0.04, c[2] + r * 0.62])], r * 0.40),
    ]
}

fn skin_triangle_flags(asset: &AssetIR) -> Vec<bool> {
    let tc = asset.geometry.triangle_count();
    if asset.geometry.submeshes.is_empty() { return vec![true; tc]; }
    let (mut flags, mut any) = (vec![false; tc], false);
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if classify_semantic_submesh(&sm.name, mat) == SemanticClass::Skin || mat.to_ascii_lowercase().contains("clay") {
            let s = (sm.first_index as usize) / 3;
            let e = ((sm.first_index as usize + sm.index_count as usize) / 3).min(tc);
            for slot in &mut flags[s..e] { *slot = true; any = true; }
        }
    }
    if any { flags } else { vec![true; tc] }
}

#[inline]
fn edge_fn(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 { (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]) }
#[inline]
fn luma(rgb: [f32; 3]) -> f32 { 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] }
/// Intensity-invariant redness `(R-G)/(R+G+B)`: zero under pure Lambertian shading, positive under hemoglobin SSS.
#[inline]
fn chromatic_rg(rgb: [f32; 3]) -> f32 { (rgb[0] - rgb[1]) / (rgb[0] + rgb[1] + rgb[2]).max(1.0) }
#[inline]
fn chromatic_rb(rgb: [f32; 3]) -> f32 { (rgb[0] - rgb[2]) / (rgb[0] + rgb[1] + rgb[2]).max(1.0) }
fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
}
fn round_n(v: f32, scale: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * scale) / scale) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::ir::GeometryIR;
    use crate::raster::Projection;

    fn front_cam() -> Camera {
        Camera::look_at([0.0, 0.0, 1.0], [0.0; 3], [0.0, 1.0, 0.0], Projection::Ortho { half_height: 0.12, near: 0.01, far: 5.0 })
    }

    fn build_sphere(stacks: usize, slices: usize, r: f32, crease: bool) -> (AssetIR, Vec<[f32; 3]>) {
        let mut g = GeometryIR::default();
        for i in 0..=stacks {
            let (sp, cp) = dmath::sin_cos((i as f32 / stacks as f32) * core::f32::consts::PI);
            for j in 0..=slices {
                let (st, ct) = dmath::sin_cos((j as f32 / slices as f32) * 2.0 * core::f32::consts::PI);
                let (mut x, y, mut z) = (r * sp * st, r * cp, r * sp * ct);
                if crease && z > 0.0 && (y.abs() < r * 0.18 || x.abs() < r * 0.14) {
                    z += if (i + j) % 2 == 0 { r * 0.22 } else { -r * 0.12 };
                    x *= 0.92;
                }
                g.positions.push([x, y, z]);
            }
        }
        let s = slices + 1;
        for i in 0..stacks { for j in 0..slices {
            let a = (i * s + j) as u32;
            g.indices.extend_from_slice(&[a, a + s as u32, a + 1, a + 1, a + s as u32, a + s as u32 + 1]);
        }}
        let pos = g.positions.clone();
        let mut a = AssetIR::new("sphere");
        a.geometry = g;
        (a, pos)
    }

    #[test]
    fn flat_beige_vs_living_three_zone_warm_terminator_skin() {
        let (w, h, cam, asset) = (96u32, 96u32, front_cam(), AssetIR::new("skin"));
        let mut flat = vec![0u8; (w * h * 4) as usize];
        let mut living = vec![0u8; (w * h * 4) as usize];
        for y in 0..h { for x in 0..w {
            let o = (y as usize * w as usize + x as usize) * 4;
            let sh = if x < w / 2 { 1.0f32 } else { 0.45f32 };
            flat[o..o + 4].copy_from_slice(&[dmath::round(200.0 * sh) as u8, dmath::round(160.0 * sh) as u8, dmath::round(130.0 * sh) as u8, 255]);
            let lc = if x >= (w * 3) / 4 { [128, 66, 52, 255] }
                else if y < h / 3 { [205, 175, 132, 255] }
                else if y < (h * 2) / 3 { [214, 152, 128, 255] }
                else { [182, 158, 144, 255] };
            living[o..o + 4].copy_from_slice(&lc);
        }}
        let r_flat = audit_skin_photometry(&asset, &[], &flat, w, h, &cam);
        assert!(r_flat.cheek_vs_forehead_redness_delta.abs() < 0.005);
        assert!(r_flat.sss_terminator_red_shift.abs() < 0.008);

        let r_live = audit_skin_photometry(&asset, &[], &living, w, h, &cam);
        assert!(r_live.cheek_vs_forehead_redness_delta > 0.03);
        assert!(r_live.forehead_vs_jaw_warmth_delta > 0.02);
        assert!(r_live.sss_terminator_red_shift > 0.05);
        assert!(r_live.to_json().get("sss_terminator_red_shift").is_some());
    }

    #[test]
    fn clay_plane_break_distinguishes_smooth_sphere_from_sharp_crease() {
        let cam = front_cam();
        let (a_sm, p_sm) = build_sphere(20, 24, 0.10, false);
        let (a_sh, p_sh) = build_sphere(20, 24, 0.10, true);
        let sm = audit_skin_photometry(&a_sm, &p_sm, &[], 0, 0, &cam).clay_plane_break_deg["nose_bridge"];
        let sh = audit_skin_photometry(&a_sh, &p_sh, &[], 0, 0, &cam).clay_plane_break_deg["nose_bridge"];
        assert!(sm > 0.0 && sm < 22.0 && sh > 45.0, "smooth={sm}, sharp={sh}");
    }
}
