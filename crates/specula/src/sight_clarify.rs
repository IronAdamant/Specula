//! Off-axis cropped-frustum projection builder and 5-way orthogonal signal-vs-noise differential
//! classifier (`sight_clarify`).
//!
//! Pure CPU data/math: zero GPU calls, zero disk I/O, zero PNG encoding. The engine thread
//! renders bounded ROI passes (`<= 64×64` at 1×, `<= 128×128` at 2× SSAA) using
//! [`cropped_subfrustum_view_proj`] and [`cone_offset_camera`], then offloads [`analyze_clarify`]
//! to a worker.

use crate::sight::{Camera, NEAR, ORTHO_FAR};
use specula_core::math::{Mat4, Quat, Vec3};
use specula_core::Json;
use std::collections::BTreeSet;

/// Maximum 1× ROI width/height in pixels (2× SSAA renders at most `128×128`).
pub const MAX_CLARIFY_ROI: u32 = 64;

/// Builds a cropped-frustum `view_proj` mapping pixel rectangle `roi = [x0, y0, rw, rh]` inside
/// a `full_w × full_h` image cleanly onto full Vulkan NDC `[-1, 1] × [-1, 1]` (x right, y down),
/// preserving reversed-Z depth unchanged.
pub fn cropped_subfrustum_view_proj(full_view_proj: &Mat4, full_w: u32, full_h: u32, roi: [u32; 4]) -> Mat4 {
    let [x0, y0, rw, rh] = roi;
    if full_w == 0 || full_h == 0 || rw == 0 || rh == 0 {
        return *full_view_proj;
    }
    let (fw, fh, rw_f, rh_f) = (full_w as f32, full_h as f32, rw as f32, rh as f32);
    let crop = Mat4 {
        cols: [
            [fw / rw_f, 0.0, 0.0, 0.0],
            [0.0, fh / rh_f, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [(fw - 2.0 * x0 as f32 - rw_f) / rw_f, (fh - 2.0 * y0 as f32 - rh_f) / rh_f, 0.0, 1.0],
        ],
    };
    crop * *full_view_proj
}

/// Orbits `base.eye` around `base.target` by `yaw_deg` (world +Y) and `pitch_deg` (camera local
/// right axis) at constant orbit radius for `±8°` cone parallax checks.
pub fn cone_offset_camera(base: &Camera, pitch_deg: f32, yaw_deg: f32) -> Camera {
    cone_offset_camera_around(base, base.target, pitch_deg, yaw_deg)
}

/// Orbits `base.eye` and `base.target` rigidly around an arbitrary 3D `pivot` (e.g. the
/// unprojected 3D point under the ROI center) by `yaw_deg` (world +Y) and `pitch_deg` (local
/// right axis) so the inspected point stays centered in the cropped ROI during cone parallax.
pub fn cone_offset_camera_around(base: &Camera, pivot: Vec3, pitch_deg: f32, yaw_deg: f32) -> Camera {
    let off_eye = base.eye - pivot;
    if off_eye.length() <= 1e-6 {
        return *base;
    }
    let off_tgt = base.target - pivot;
    let q_yaw = Quat::from_axis_angle(Vec3::Y, yaw_deg.to_radians());
    let e1 = q_yaw.rotate(off_eye);
    let t1 = q_yaw.rotate(off_tgt);
    let side = (-e1).normalize().cross(Vec3::Y);
    let right = if side.length() > 1e-6 { side.normalize() } else { Vec3::X };
    let q_pitch = Quat::from_axis_angle(right, pitch_deg.to_radians());
    Camera { eye: pivot + q_pitch.rotate(e1), target: pivot + q_pitch.rotate(t1), ..*base }
}

/// Captured ROI buffers for orthogonal signal-vs-noise differential analysis.
#[derive(Clone, Copy, Debug)]
pub struct ClarifyInputs<'a> {
    pub roi_w: u32,
    pub roi_h: u32,
    pub is_ortho: bool,
    pub lit_1x: &'a [u8],
    pub lit_no_shadows_1x: &'a [u8],
    pub geo_clay_1x: &'a [u8],
    pub clay_1x: &'a [u8],
    pub clay_no_alpha_1x: Option<&'a [u8]>,
    pub albedo_1x: &'a [u8],
    pub orm_1x: &'a [u8],
    pub lit_2x_ssaa: &'a [u8],
    pub center_ids: &'a [u32],
    pub center_depth: &'a [f32],
    pub cone_ids: &'a [&'a [u32]],
    pub cone_depths: &'a [&'a [f32]],
}

/// Ranked orthogonal differential classification for a suspicious ROI.
#[derive(Clone, Debug, PartialEq)]
pub struct ClarifyReport {
    pub shadow_delta: f32,
    pub geo_normal_delta: f32,
    pub normal_map_delta: f32,
    pub albedo_delta: f32,
    pub alpha_edge_ratio: f32,
    pub ssaa_alias_delta: f32,
    pub cone_class_leak_px: u32,
    pub cone_depth_jump_mm: f32,
    pub ranked_causes: Vec<(String, f32)>,
    pub primary_cause: String,
    pub secondary_cause: Option<String>,
    pub diff_field: Vec<f32>,
}

impl ClarifyReport {
    /// Serializes this differential report to deterministic JSON (raw `diff_field` is rendered via `sight_ascii`).
    pub fn to_json(&self) -> Json {
        let ranked = self
            .ranked_causes
            .iter()
            .map(|(c, s)| Json::obj([("cause", Json::from(c.as_str())), ("score", Json::from(round4(*s)))]));
        let mut obj = Json::obj([
            ("primary_cause", Json::from(self.primary_cause.as_str())),
            ("shadow_delta", Json::from(round4(self.shadow_delta))),
            ("geo_normal_delta", Json::from(round4(self.geo_normal_delta))),
            ("normal_map_delta", Json::from(round4(self.normal_map_delta))),
            ("albedo_delta", Json::from(round4(self.albedo_delta))),
            ("alpha_edge_ratio", Json::from(round4(self.alpha_edge_ratio))),
            ("ssaa_alias_delta", Json::from(round4(self.ssaa_alias_delta))),
            ("cone_class_leak_px", Json::from(u64::from(self.cone_class_leak_px))),
            ("cone_depth_jump_mm", Json::from(round3(self.cone_depth_jump_mm))),
            ("ranked_causes", Json::arr(ranked)),
        ]);
        if let Some(ref sec) = self.secondary_cause {
            obj.set("secondary_cause", Json::from(sec.as_str()));
        }
        obj
    }
}

/// Runs the 5-way orthogonal differential classifier on the captured ROI slices.
pub fn analyze_clarify(inputs: &ClarifyInputs<'_>) -> ClarifyReport {
    let (w, h) = (inputs.roi_w as usize, inputs.roi_h as usize);
    let n_px = w.saturating_mul(h);
    let need_1x = n_px.saturating_mul(4);
    let need_2x = (w * 2).saturating_mul(h * 2).saturating_mul(4);
    let ids_opt = (inputs.center_ids.len() >= n_px).then_some(inputs.center_ids);

    let shadow_raw = pair_diff(inputs.lit_1x, inputs.lit_no_shadows_1x, n_px, need_1x);
    let shadow_field = scalar_laplacian_field(&shadow_raw, w, h, ids_opt);
    let shadow_delta = combined_energy(&shadow_raw).min(combined_energy(&shadow_field));

    let nmap_field = pair_diff(inputs.clay_1x, inputs.geo_clay_1x, n_px, need_1x);
    let normal_map_delta = combined_energy(&nmap_field);

    let geo_field = if inputs.geo_clay_1x.len() >= need_1x { interior_laplacian_field(inputs.geo_clay_1x, w, h, ids_opt) } else { vec![0.0; n_px] };
    let geo_normal_delta = combined_energy(&geo_field);

    let (alpha_field, alpha_edge_ratio) = match inputs.clay_no_alpha_1x {
        Some(no_alpha) if inputs.clay_1x.len() >= need_1x && no_alpha.len() >= need_1x && n_px > 0 => {
            let f = rgba_diff_field(inputs.clay_1x, no_alpha, n_px);
            let changed = f.iter().filter(|&&d| d > 0.04).count();
            (f.clone(), (changed as f32 / n_px as f32) * 0.5 + combined_energy(&f) * 0.5)
        }
        _ => (vec![0.0; n_px], 0.0),
    };

    let mut albedo_field = if inputs.albedo_1x.len() >= need_1x { interior_laplacian_field(inputs.albedo_1x, w, h, ids_opt) } else { vec![0.0; n_px] };
    if inputs.orm_1x.len() >= need_1x {
        for (a, o) in albedo_field.iter_mut().zip(interior_laplacian_field(inputs.orm_1x, w, h, ids_opt)) {
            *a = a.max(o * 0.5);
        }
    }
    let albedo_delta = combined_energy(&albedo_field);

    let ssaa_field = if inputs.lit_1x.len() >= need_1x && inputs.lit_2x_ssaa.len() >= need_2x && w > 0 && h > 0 {
        rgba_diff_field(inputs.lit_1x, &downsample_2x_linear(inputs.lit_2x_ssaa, w, h), n_px)
    } else {
        vec![0.0; n_px]
    };
    let ssaa_alias_delta = combined_energy(&ssaa_field);

    let (cone_class_leak_px, cone_depth_jump_mm, cone_field) = analyze_cone_leaks(
        inputs.center_ids, inputs.center_depth, inputs.cone_ids, inputs.cone_depths, w, h, inputs.is_ortho,
    );
    let leak_frac = if n_px > 0 { cone_class_leak_px as f32 / n_px as f32 } else { 0.0 };
    let cone_score = if cone_class_leak_px == 0 {
        0.0
    } else {
        (0.35 + leak_frac * 2.0).min(1.0) + 0.25 * (cone_depth_jump_mm / 100.0).min(1.0)
    };

    let mut ranked: Vec<(String, f32)> = vec![
        ("shadow_acne".into(), shadow_delta),
        ("normal_map_artifact".into(), normal_map_delta),
        ("mesh_dent".into(), geo_normal_delta),
        ("alpha_card_or_undershell".into(), alpha_edge_ratio),
        ("texture_chroma_spill".into(), albedo_delta),
        ("subpixel_aliasing".into(), ssaa_alias_delta),
        ("perspective_seam_leak".into(), cone_score),
    ];
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let top = ranked[0].1;
    let primary_cause = if top >= 0.015 { ranked[0].0.clone() } else { "clean_no_artifact".into() };
    let secondary_cause = (top >= 0.015 && ranked[1].1 >= 0.015 && ranked[1].1 >= top * 0.25).then(|| ranked[1].0.clone());
    let diff_field = match primary_cause.as_str() {
        "shadow_acne" => shadow_field,
        "normal_map_artifact" => nmap_field,
        "mesh_dent" => geo_field,
        "alpha_card_or_undershell" => alpha_field,
        "texture_chroma_spill" => albedo_field,
        "subpixel_aliasing" => ssaa_field,
        "perspective_seam_leak" => cone_field,
        _ => vec![0.0; n_px],
    };

    ClarifyReport {
        shadow_delta,
        geo_normal_delta,
        normal_map_delta,
        albedo_delta,
        alpha_edge_ratio,
        ssaa_alias_delta,
        cone_class_leak_px,
        cone_depth_jump_mm,
        ranked_causes: ranked,
        primary_cause,
        secondary_cause,
        diff_field,
    }
}

fn pair_diff(a: &[u8], b: &[u8], n_px: usize, need: usize) -> Vec<f32> {
    if a.len() >= need && b.len() >= need { rgba_diff_field(a, b, n_px) } else { vec![0.0; n_px] }
}

fn rgba_diff_field(a: &[u8], b: &[u8], n_px: usize) -> Vec<f32> {
    (0..n_px)
        .map(|i| {
            let o = i * 4;
            let dr = (f32::from(a[o]) - f32::from(b[o])).abs();
            let dg = (f32::from(a[o + 1]) - f32::from(b[o + 1])).abs();
            let db = (f32::from(a[o + 2]) - f32::from(b[o + 2])).abs();
            dr.max(dg).max(db) / 255.0
        })
        .collect()
}

fn scalar_laplacian_field(f: &[f32], w: usize, h: usize, ids: Option<&[u32]>) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    if w < 3 || h < 3 || f.len() < w * h {
        return out;
    }
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if let Some(id) = ids {
                let c = id[i];
                if id[i - 1] != c || id[i + 1] != c || id[i - w] != c || id[i + w] != c {
                    continue;
                }
            }
            let avg = 0.25 * (f[i - 1] + f[i + 1] + f[i - w] + f[i + w]);
            out[i] = (f[i] - avg).abs();
        }
    }
    out
}

fn interior_laplacian_field(rgba: &[u8], w: usize, h: usize, ids: Option<&[u32]>) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    if w < 3 || h < 3 {
        return out;
    }
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if let Some(id) = ids {
                let c = id[i];
                if id[i - 1] != c || id[i + 1] != c || id[i - w] != c || id[i + w] != c {
                    continue;
                }
            }
            let mut max_d = 0.0f32;
            for ch in 0..3 {
                let c = f32::from(rgba[i * 4 + ch]);
                let avg = 0.25
                    * (f32::from(rgba[(i - 1) * 4 + ch]) + f32::from(rgba[(i + 1) * 4 + ch])
                        + f32::from(rgba[(i - w) * 4 + ch]) + f32::from(rgba[(i + w) * 4 + ch]));
                max_d = max_d.max((c - avg).abs() / 255.0);
            }
            out[i] = max_d;
        }
    }
    out
}

fn downsample_2x_linear(src: &[u8], dst_w: usize, dst_h: usize) -> Vec<u8> {
    let src_w = dst_w * 2;
    let mut out = vec![255u8; dst_w * dst_h * 4];
    for y in 0..dst_h {
        for x in 0..dst_w {
            let mut acc = [0.0f32; 3];
            for dy in 0..2 {
                for dx in 0..2 {
                    let o = ((y * 2 + dy) * src_w + (x * 2 + dx)) * 4;
                    for c in 0..3 {
                        acc[c] += srgb_u8_to_linear(src[o + c]);
                    }
                }
            }
            let dst_o = (y * dst_w + x) * 4;
            for c in 0..3 {
                out[dst_o + c] = linear_to_srgb_u8(acc[c] * 0.25);
            }
        }
    }
    out
}

fn analyze_cone_leaks(
    center_ids: &[u32],
    center_depth: &[f32],
    cone_ids: &[&[u32]],
    cone_depths: &[&[f32]],
    w: usize,
    h: usize,
    is_ortho: bool,
) -> (u32, f32, Vec<f32>) {
    let n_px = w.saturating_mul(h);
    let mut field = vec![0.0f32; n_px];
    if n_px == 0 || center_ids.len() < n_px {
        return (0, 0.0, field);
    }
    let center_set: BTreeSet<u32> = center_ids[..n_px].iter().copied().collect();
    let has_bg = center_set.contains(&0);
    let c_idx = (h / 2) * w + (w / 2);
    let c_ref = roi_center_depth_mm(center_depth, n_px, c_idx, is_ortho);
    let base_spread = max_rel_depth_mm(center_depth, n_px, c_ref, is_ortho);
    let (mut max_leak, mut max_jump) = (0u32, 0.0f32);
    for (vi, &c_ids) in cone_ids.iter().enumerate() {
        if c_ids.len() < n_px {
            continue;
        }
        let c_dep = cone_depths.get(vi).copied().filter(|d| d.len() >= n_px);
        let cone_ref = c_dep.and_then(|d| roi_center_depth_mm(d, n_px, c_idx, is_ortho)).or(c_ref);
        let mut leaks = 0u32;
        for (i, &id) in c_ids[..n_px].iter().enumerate() {
            if (id != 0 && !center_set.contains(&id)) || (id == 0 && !has_bg) {
                leaks += 1;
                field[i] = 1.0;
                if let (Some(dep), Some(ref_mm)) = (c_dep, cone_ref) {
                    if let Some(dm) = depth_to_mm(dep[i], is_ortho) {
                        max_jump = max_jump.max((dm - ref_mm).max(0.0));
                    }
                }
            }
        }
        if leaks == 0 {
            if let Some(dep) = c_dep {
                let spread = max_rel_depth_mm(dep, n_px, cone_ref, is_ortho);
                max_jump = max_jump.max((spread - base_spread).max(0.0));
            }
        }
        max_leak = max_leak.max(leaks);
    }
    (max_leak, max_jump, field)
}

fn depth_to_mm(d: f32, is_ortho: bool) -> Option<f32> {
    if !d.is_finite() || d <= 1e-4 || d > 1.0 {
        return None;
    }
    Some(if is_ortho { (NEAR + (1.0 - d) * (ORTHO_FAR - NEAR)) * 1000.0 } else { (NEAR * 1000.0) / d })
}

fn roi_center_depth_mm(depth: &[f32], n_px: usize, c_idx: usize, is_ortho: bool) -> Option<f32> {
    if let Some(mm) = depth.get(c_idx).copied().and_then(|d| depth_to_mm(d, is_ortho)) {
        return Some(mm);
    }
    let mut vals: Vec<f32> = depth.iter().take(n_px).filter_map(|&d| depth_to_mm(d, is_ortho)).collect();
    if vals.is_empty() { return None; }
    vals.sort_by(f32::total_cmp);
    Some(vals[vals.len() / 2])
}

fn max_rel_depth_mm(depth: &[f32], n_px: usize, ref_mm: Option<f32>, is_ortho: bool) -> f32 {
    let Some(r) = ref_mm else { return 0.0 };
    depth.iter().take(n_px).filter_map(|&d| depth_to_mm(d, is_ortho)).map(|m| (m - r).max(0.0)).fold(0.0f32, f32::max)
}

fn combined_energy(field: &[f32]) -> f32 {
    if field.is_empty() {
        return 0.0;
    }
    let mean = (field.iter().map(|&v| f64::from(v)).sum::<f64>() / field.len() as f64) as f32;
    let mut sorted = field.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p95 = sorted[((sorted.len() - 1) as f32 * 0.95).round() as usize];
    0.5 * mean + 0.5 * p95
}

fn srgb_u8_to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb_u8(lin: f32) -> u8 {
    let c = lin.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn round3(v: f32) -> f64 { (f64::from(v) * 1e3).round() / 1e3 }
fn round4(v: f32) -> f64 { (f64::from(v) * 1e4).round() / 1e4 }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::{project_to_screen, Vec4};

    fn solid(n: usize, px: [u8; 4]) -> Vec<u8> {
        px.into_iter().cycle().take(n * 4).collect()
    }

    fn run_case(lit: &[u8], no_sh: &[u8], geo: &[u8], clay: &[u8], lit_2x: &[u8], c_ids: &[u32], c_d: &[f32]) -> ClarifyReport {
        let flat = solid(256, [140, 140, 140, 255]);
        let ids = vec![1u32; 256];
        let depth = vec![0.05f32; 256];
        analyze_clarify(&ClarifyInputs {
            roi_w: 16, roi_h: 16, is_ortho: false, lit_1x: lit, lit_no_shadows_1x: no_sh, geo_clay_1x: geo, clay_1x: clay,
            clay_no_alpha_1x: None, albedo_1x: &flat, orm_1x: &flat, lit_2x_ssaa: lit_2x,
            center_ids: &ids, center_depth: &depth, cone_ids: &[c_ids], cone_depths: &[c_d],
        })
    }

    #[test]
    fn cropped_subfrustum_maps_roi_corners_to_exact_vulkan_ndc() {
        let (fw, fh, roi) = (640u32, 480u32, [160u32, 120u32, 64u32, 64u32]);
        let cam = Camera::new(Vec3::new(0.0, 1.5, 3.0), Vec3::new(0.0, 1.4, 0.0), 50.0);
        let full_vp = cam.view_proj(fw, fh);
        let inv_vp = full_vp.inverse().expect("invertible");
        let sub_vp = cropped_subfrustum_view_proj(&full_vp, fw, fh, roi);
        let unproj = |px: f32, py: f32| {
            let h = inv_vp.mul_vec4(Vec4::new((px / fw as f32) * 2.0 - 1.0, (py / fh as f32) * 2.0 - 1.0, 0.05, 1.0));
            h.truncate() * (1.0 / h.w)
        };
        let c_tl = sub_vp.mul_vec4(unproj(160.0, 120.0).extend(1.0));
        let c_br = sub_vp.mul_vec4(unproj(224.0, 184.0).extend(1.0));
        assert!((c_tl.x / c_tl.w + 1.0).abs() < 1e-4 && (c_tl.y / c_tl.w + 1.0).abs() < 1e-4);
        assert!((c_br.x / c_br.w - 1.0).abs() < 1e-4 && (c_br.y / c_br.w - 1.0).abs() < 1e-4);
        assert!((c_tl.z / c_tl.w - 0.05).abs() < 1e-5);
        let (sx, sy, _) = project_to_screen(&sub_vp, unproj(192.0, 152.0), 64, 64).expect("center");
        assert!((sx - 32.0).abs() < 1e-3 && (sy - 32.0).abs() < 1e-3);
        let cone = cone_offset_camera(&cam, 8.0, -8.0);
        assert!(((cone.eye - cone.target).length() - (cam.eye - cam.target).length()).abs() < 1e-4);
    }

    #[test]
    fn classifies_shadow_acne_normal_map_aliasing_and_cone_seam_leaks() {
        let flat = solid(256, [140, 140, 140, 255]);
        let flat_2x = solid(1024, [140, 140, 140, 255]);
        let ids = vec![1u32; 256];
        let depth = vec![0.05f32; 256];

        // (b) Shadow acne surviving 2x SSAA.
        let (mut lit, mut lit_2x) = (flat.clone(), flat_2x.clone());
        for y in 4..12 {
            for x in 4..12 {
                if (x + y) % 2 == 0 {
                    lit[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4].copy_from_slice(&[40, 35, 30, 255]);
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let o2 = ((y * 2 + dy) * 32 + (x * 2 + dx)) * 4;
                            lit_2x[o2..o2 + 4].copy_from_slice(&[40, 35, 30, 255]);
                        }
                    }
                }
            }
        }
        let r_sh = run_case(&lit, &flat, &flat, &flat, &lit_2x, &ids, &depth);
        assert_eq!(r_sh.primary_cause, "shadow_acne");
        assert!(r_sh.ssaa_alias_delta < 0.01);

        // (c) Normal-map artifact (`geo_clay` smooth, `clay` noisy).
        let mut noisy_clay = flat.clone();
        for i in (0..256).step_by(3) {
            noisy_clay[i * 4..i * 4 + 4].copy_from_slice(&[60, 55, 50, 255]);
        }
        let r_nm = run_case(&flat, &flat, &flat, &noisy_clay, &flat_2x, &ids, &depth);
        assert_eq!(r_nm.primary_cause, "normal_map_artifact");
        assert!(r_nm.geo_normal_delta < 0.01);

        // (d) 1x vs 2x subpixel aliasing shimmer.
        let mut shimmer = flat.clone();
        for i in (0..256).step_by(2) {
            shimmer[i * 4..i * 4 + 4].copy_from_slice(&[240, 240, 240, 255]);
        }
        assert_eq!(run_case(&shimmer, &shimmer, &flat, &flat, &flat_2x, &ids, &depth).primary_cause, "subpixel_aliasing");

        // (e) ±8° cone ID leak + depth jump.
        let (mut c_ids, mut c_depth) = (ids.clone(), depth.clone());
        for i in 64..80 {
            c_ids[i] = 2;
            c_depth[i] = 0.04;
        }
        let r_cone = run_case(&flat, &flat, &flat, &flat, &flat_2x, &c_ids, &c_depth);
        assert_eq!(r_cone.primary_cause, "perspective_seam_leak");
        assert_eq!(r_cone.cone_class_leak_px, 16);
        assert!(r_cone.cone_depth_jump_mm > 200.0);

        // (f) Clean solid object with 0 leak px and normal 3D parallax is NEVER a seam leak.
        let parallax_depth: Vec<f32> = (0..256).map(|i| 0.05 - (i % 16) as f32 * 0.0005).collect();
        let r_clean = run_case(&flat, &flat, &flat, &flat, &flat_2x, &ids, &parallax_depth);
        assert_eq!(r_clean.cone_class_leak_px, 0);
        assert_eq!(r_clean.primary_cause, "clean_no_artifact");

        // (g) Smooth uniform cast shadow is NOT shadow acne.
        let shaded = solid(256, [70, 70, 70, 255]);
        let shaded_2x = solid(1024, [70, 70, 70, 255]);
        let r_cast = run_case(&shaded, &flat, &flat, &flat, &shaded_2x, &ids, &depth);
        assert_eq!(r_cast.primary_cause, "clean_no_artifact");
        assert!(r_cast.shadow_delta < 0.01);
    }
}
