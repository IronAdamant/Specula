use super::*;
use specula_core::math::{Mat4, Vec3, Vec4};

fn make_forehead_scene(
    w: u32,
    h: u32,
    pre_seam_band_mm: f32,
    darkening_delta: f32,
) -> (Vec<u8>, Vec<f32>, Vec<u32>, [[f32; 4]; 4]) {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 0.22), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(30.0f32.to_radians(), w as f32 / h as f32, 0.02);
    let vp = proj * view;
    let inv = vp.inverse().expect("inv").cols;
    let n_px = (w as usize) * (h as usize);
    let mut rgba = vec![0u8; n_px * 4];
    let mut depth = vec![0.0f32; n_px];
    let mut dids = vec![0u32; n_px];

    let seam_y_m = 0.015f32;
    let band_m = pre_seam_band_mm * 0.001;
    for py in 0..h {
        for px in 0..w {
            let p_near = unproject_reversed_z(px, py, w, h, 1.0, &inv).unwrap();
            let p_mid = unproject_reversed_z(px, py, w, h, 0.5, &inv).unwrap();
            let dir = math3::sub(p_mid, p_near);
            let t = -p_near[2] / dir[2];
            let x = p_near[0] + dir[0] * t;
            let y = p_near[1] + dir[1] * t;
            if x.abs() > 0.09 || y.abs() > 0.09 {
                continue;
            }
            let idx = py as usize * w as usize + px as usize;
            let hpos = vp.mul_vec4(Vec4::new(x, y, 0.0, 1.0));
            depth[idx] = hpos.z / hpos.w;

            if y >= seam_y_m {
                // Hair overlay (draw_id = 2)
                dids[idx] = 2;
                rgba[idx * 4..idx * 4 + 4].copy_from_slice(&[42, 30, 22, 255]);
            } else {
                // Bare skin (draw_id = 1)
                dids[idx] = 1;
                let dist_below_seam = seam_y_m - y;
                let base = [0.76f32, 0.60, 0.50];
                let factor = if band_m > 0.0 && dist_below_seam < band_m {
                    (1.0 - darkening_delta).clamp(0.1, 1.0)
                } else {
                    1.0
                };
                rgba[idx * 4..idx * 4 + 4].copy_from_slice(&[
                    dmath::round(base[0] * factor * 255.0) as u8,
                    dmath::round(base[1] * factor * 255.0) as u8,
                    dmath::round(base[2] * factor * 255.0) as u8,
                    255,
                ]);
            }
        }
    }
    (rgba, depth, dids, inv)
}

#[test]
fn clean_bare_skin_and_hair_passes_pre_seam_boundary() {
    let (w, h) = (128, 128);
    let (rgba, depth, dids, inv) = make_forehead_scene(w, h, 0.0, 0.0);
    let cfg = BoundaryContrastConfig::default();
    let rep = audit_pre_seam_boundary(w, h, &rgba, &depth, &dids, &inv, &[1], &[2], &cfg);
    assert!(rep.boundary_samples > 20, "samples={}", rep.boundary_samples);
    assert!(rep.passed, "clean skin+hair must pass: {:?}", rep.failures);
    assert!(rep.pre_seam_band_mm < 1.0, "band={}", rep.pre_seam_band_mm);
    assert!(rep.albedo_step_delta < 0.03, "delta={}", rep.albedo_step_delta);
}

#[test]
fn seven_point_five_mm_darkened_forehead_band_fails() {
    let (w, h) = (128, 128);
    let (rgba, depth, dids, inv) = make_forehead_scene(w, h, 7.5, 0.35);
    let cfg = BoundaryContrastConfig::default();
    let rep = audit_pre_seam_boundary(w, h, &rgba, &depth, &dids, &inv, &[1], &[2], &cfg);
    assert!(!rep.passed, "7.5mm pre-seam tan band must FAIL");
    assert!(rep.pre_seam_band_mm > 5.0, "expected band > 5.0mm, got {}", rep.pre_seam_band_mm);
    assert!(rep.albedo_step_delta > 0.15, "delta={}", rep.albedo_step_delta);
    assert!(!rep.hotspots.is_empty());
}

#[test]
fn wispy_hair_excluded_from_albedo_no_alpha_passes_with_fringe_guard() {
    // Only a 1.5mm (~1.5px) fringe artifact right at the seam while bare skin in albedo_no_alpha is clean.
    let (w, h) = (128, 128);
    let (rgba, depth, dids, inv) = make_forehead_scene(w, h, 1.5, 0.25);
    let cfg = BoundaryContrastConfig {
        fringe_guard_px: 2,
        ..BoundaryContrastConfig::default()
    };
    let rep = audit_pre_seam_boundary(w, h, &rgba, &depth, &dids, &inv, &[1], &[2], &cfg);
    assert!(rep.passed, "2px guarded wispy fringe must pass: {:?}", rep.failures);
}

#[test]
fn periodic_shingle_stripes_fail_while_smooth_hair_passes() {
    let (w, h) = (64, 96);
    let n_px = (w as usize) * (h as usize);
    let dids = vec![3u32; n_px];

    // Periodic horizontal shingle steps every 10 pixels.
    let mut shingled = vec![0u8; n_px * 4];
    let mut smooth = vec![0u8; n_px * 4];
    for py in 0..h {
        let phase = (py as f32 / 10.0) * 2.0 * core::f32::consts::PI;
        let step_val = 0.5 + 0.35 * dmath::sin(phase);
        let smooth_val = 0.25 + 0.50 * (py as f32 / h as f32);
        let sv = dmath::round(step_val * 255.0) as u8;
        let smv = dmath::round(smooth_val * 255.0) as u8;
        for px in 0..w {
            let off = (py as usize * w as usize + px as usize) * 4;
            shingled[off..off + 4].copy_from_slice(&[sv, sv, sv, 255]);
            smooth[off..off + 4].copy_from_slice(&[smv, smv, smv, 255]);
        }
    }

    let (sh_score, sh_pass, sh_fail) =
        audit_shingle_periodicity(w, h, &shingled, &dids, &[3], None, 0.38);
    assert!(!sh_pass, "periodic shingles must FAIL: score={sh_score}");
    assert!(sh_score > 0.60, "expected strong periodicity, got {sh_score}");
    assert!(!sh_fail.is_empty());

    let (sm_score, sm_pass, sm_fail) =
        audit_shingle_periodicity(w, h, &smooth, &dids, &[3], None, 0.38);
    assert!(sm_pass, "smooth hair must PASS: score={sm_score}, {:?}", sm_fail);
    assert!(sm_score < 0.15, "expected low periodicity, got {sm_score}");
}

#[test]
fn matte_skin_roughness_passes_and_glossy_plastic_fails() {
    let (w, h) = (64, 64);
    let n_px = (w as usize) * (h as usize);
    let dids = vec![1u32; n_px];
    let forehead_roi = [8, 8, 48, 16];
    let cheek_roi = [8, 36, 48, 16];

    // Matte living skin: forehead ~0.50, cheek ~0.58 -> std ~0.04 >= 0.018.
    let mut orm_matte = vec![0u8; n_px * 4];
    for py in 0..h {
        for px in 0..w {
            let off = (py as usize * w as usize + px as usize) * 4;
            let r = if py < 30 { 0.50 } else { 0.58 };
            let g = dmath::round(r * 255.0) as u8;
            orm_matte[off..off + 4].copy_from_slice(&[255, g, 0, 255]);
        }
    }
    let (fh, ch, std, ok, fails) =
        audit_skin_roughness_realism(w, h, &orm_matte, &dids, &[1], forehead_roi, cheek_roi);
    assert!(ok, "matte skin must pass: fh={fh}, ch={ch}, std={std}, {:?}", fails);
    assert!(fh >= 0.46 && ch >= 0.54 && ch > fh && std >= 0.018);

    // Glossy uniform waxy skin: 0.32 everywhere -> fails forehead, cheek, ordering, and std.
    let mut orm_glossy = vec![0u8; n_px * 4];
    for px in orm_glossy.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[255, 82, 0, 255]);
    }
    let (gfh, gch, gstd, gok, gfails) =
        audit_skin_roughness_realism(w, h, &orm_glossy, &dids, &[1], forehead_roi, cheek_roi);
    assert!(!gok, "glossy skin must FAIL: fh={gfh}, ch={gch}, std={gstd}");
    assert!(gfails.len() >= 3, "expected multiple roughness failures: {:?}", gfails);
}
