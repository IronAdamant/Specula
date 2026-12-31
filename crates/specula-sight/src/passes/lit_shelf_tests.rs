use super::*;
use crate::passes::surface_continuity::{audit_surface_continuity, SurfaceContinuityConfig};
use specula_core::math::{Mat4, Vec3, Vec4};

fn encode_normal(n: [f32; 3]) -> [u8; 4] {
    let u = math3::normalize(n);
    [
        dmath::round((u[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        255,
    ]
}

fn gray_rgba(luma: f32) -> [u8; 4] {
    let v = dmath::round(luma.clamp(0.0, 1.0) * 255.0) as u8;
    [v, v, v, 255]
}

type ShelfBuffers = (Vec<u8>, Vec<u8>, Vec<f32>, Vec<u32>, [[f32; 4]; 4]);

fn make_overhead_scene(
    w: u32, h: u32, sun: [f32; 3],
    eval: impl Fn(u32, u32) -> Option<([f32; 3], f32, u32)>,
) -> ShelfBuffers {
    let n = (w as usize) * (h as usize);
    let (mut pbr, mut geo, mut depth, mut dids) = (vec![0u8; n * 4], vec![0u8; n * 4], vec![0.0f32; n], vec![0u32; n]);
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.5), Vec3::ZERO, Vec3::Y);
    let vp = Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), w as f32 / h as f32, 0.05) * view;
    let inv = vp.inverse().expect("inv").cols;
    let _ = sun;
    for y in 0..h {
        for x in 0..w {
            if let Some((normal, luma, did)) = eval(x, y) {
                let i = (y * w + x) as usize;
                geo[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(normal));
                pbr[i * 4..i * 4 + 4].copy_from_slice(&gray_rgba(luma));
                depth[i] = 0.25;
                dids[i] = did;
            }
        }
    }
    (pbr, geo, depth, dids, inv)
}

#[test]
fn smooth_lit_sphere_passes_with_zero_shelf_false_positives() {
    let (w, h) = (160u32, 160u32);
    let sun = math3::normalize([0.10, 0.92, 0.38]);
    let (pbr, geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        let nx = (x as f32 - 80.0) / 68.0;
        let ny = (80.0 - y as f32) / 68.0;
        let r2 = nx * nx + ny * ny;
        if r2 >= 0.92 { return None; }
        let nz = (1.0 - r2).sqrt();
        let n = [nx, ny, nz];
        let ndl = math3::dot(n, sun).max(0.0);
        Some((n, 0.12 + 0.78 * ndl, 1))
    });
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    let rep = audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &cfg);
    assert!(rep.evaluated_px > 8000, "eval={}", rep.evaluated_px);
    assert!(rep.passed, "smooth lit sphere must pass: {:?}", rep.failures);
    assert!(rep.max_geo_shelf_contrast < 0.05, "contrast={}", rep.max_geo_shelf_contrast);
    assert!(rep.p99_coarse_geo_grad < 0.05, "p99_geo={}", rep.p99_coarse_geo_grad);
}

#[test]
fn geometric_shadow_shelf_correlates_and_fails_cleanly() {
    let (w, h) = (160u32, 160u32);
    let sun = math3::normalize([0.08, 0.96, 0.26]);
    let (pbr, geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 10 || x >= w - 10 || y < 10 || y >= h - 10 { return None; }
        // Upper torso slopes gently toward overhead sun; sharp geometric shelf at y = 80 drops N.L & Luma together.
        let t = ((y as f32 - 80.0) / 3.0).clamp(-1.0, 1.0);
        let s = 0.5 + 0.5 * t;
        let n = math3::normalize([0.0, 0.72 * (1.0 - s) + 0.05 * s, 0.69 * (1.0 - s) + 0.998 * s]);
        let ndl = math3::dot(n, sun).max(0.0);
        Some((n, 0.14 + 0.78 * ndl, 1))
    });
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    let rep = audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &cfg);
    assert!(!rep.passed, "correlated geometric shelf must FAIL");
    assert!(rep.max_correlation > 0.75, "corr={}", rep.max_correlation);
    assert!(rep.max_geo_shelf_contrast > cfg.max_geo_shelf_contrast_limit, "c={}", rep.max_geo_shelf_contrast);
    assert!(rep.shelf_area_pct > cfg.max_shelf_area_pct, "area={}", rep.shelf_area_pct);
    assert!(rep.p99_coarse_geo_grad > cfg.max_p99_coarse_geo_grad, "p99={}", rep.p99_coarse_geo_grad);
    assert!(!rep.hotspots.is_empty());
    assert_eq!(rep.to_json().get("passed").and_then(Json::as_bool), Some(false));
}

#[test]
fn cast_shadow_and_specular_band_on_flat_geo_do_not_false_trigger() {
    let (w, h) = (160u32, 160u32);
    let sun = math3::normalize([0.05, 0.95, 0.30]);
    // Flat geometric normals [0, 0, 1] everywhere, sharp cast shadow drop at y = 80.
    let (pbr, geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 10 || x >= w - 10 || y < 10 || y >= h - 10 { return None; }
        let luma = if y < 80 { 0.78 } else { 0.18 };
        Some(([0.0, 0.0, 1.0], luma, 1))
    });
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    let rep = audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &cfg);
    assert!(rep.passed, "cast shadow on flat geo must pass: {:?}", rep.failures);
    assert_eq!(rep.shelf_px, 0);
    assert_eq!(rep.max_geo_shelf_contrast, 0.0);
    assert!(rep.cast_shadow_band_score > 0.25, "cast shadow must report informational score: {}", rep.cast_shadow_band_score);

    // Glossy specular highlight stripe on smooth curved surface: rises then falls (non-monotonic dark-drop).
    let (pbr_s, geo_s, depth_s, dids_s, inv_s) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 10 || x >= w - 10 || y < 10 || y >= h - 10 { return None; }
        let n = [0.0, 0.25, 0.968];
        let u = (y as f32 - 80.0) / 6.0;
        let spec = 0.55 * dmath::exp(-0.5 * u * u);
        Some((n, (0.35 + spec).clamp(0.0, 1.0), 1))
    });
    let rep_s = audit_lit_shadow_shelf(w, h, &pbr_s, &geo_s, &depth_s, &dids_s, &inv_s, &cfg);
    assert!(rep_s.passed, "glossy specular band must not fail geo shelf: {:?}", rep_s.failures);
    assert_eq!(rep_s.shelf_px, 0);
    assert!(rep_s.cast_shadow_band_score > 0.10, "specular band should report informational score: {}", rep_s.cast_shadow_band_score);
}

#[test]
fn grazing_rim_vertical_ridge_fails_and_depth_step_does_not_inflate_crease_ratio() {
    let (w, h) = (160u32, 160u32);
    // Grazing rim light from +X (right side): -L_screen points left (-x).
    let sun = math3::normalize([0.95, 0.20, 0.24]);
    let (pbr, geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 10 || x >= w - 10 || y < 10 || y >= h - 10 { return None; }
        // Right side (x > 80) faces grazing sun; sharp vertical shelf at x = 80 turns away.
        let s = 0.5 + 0.5 * ((80.0 - x as f32) / 3.0).clamp(-1.0, 1.0);
        let n = math3::normalize([0.75 * (1.0 - s) - 0.15 * s, 0.0, 0.66 * (1.0 - s) + 0.988 * s]);
        let ndl = math3::dot(n, sun).max(0.0);
        Some((n, 0.12 + 0.80 * ndl, 1))
    });
    let rep = audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &LitShelfConfig { sun_dir: sun, ..Default::default() });
    assert!(!rep.passed && rep.max_geo_shelf_contrast > 0.22 && rep.max_correlation > 0.70, "grazing vertical ridge must fail");

    // 25 mm 3D silhouette depth step must NOT count as an interior crease in surface_continuity.
    let (sw, sh) = (96u32, 96u32);
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO, Vec3::Y);
    let vp = Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), 1.0, 0.05) * view;
    let inv2 = vp.inverse().expect("inv").cols;
    let (mut nrms, mut dp, mut ids) = (vec![0u8; (sw * sh * 4) as usize], vec![0.0f32; (sw * sh) as usize], vec![0u32; (sw * sh) as usize]);
    for py in 0..sh { for px in 0..sw {
        let p0 = unproject_reversed_z(px, py, sw, sh, 1.0, &inv2).unwrap();
        let p1 = unproject_reversed_z(px, py, sw, sh, 0.5, &inv2).unwrap();
        let d = math3::sub(p1, p0); let t = -p0[2] / d[2];
        let (x, y) = (p0[0] + d[0] * t, p0[1] + d[1] * t);
        if x.abs() > 0.16 || y.abs() > 0.16 { continue; }
        let (z, n) = if x < 0.0 { (0.025, [0.75, 0.0, 0.66]) } else { (0.0, [0.0, 0.0, 1.0]) };
        let i = (py * sw + px) as usize;
        let hv = vp.mul_vec4(Vec4::new(x, y, z, 1.0));
        dp[i] = hv.z / hv.w; ids[i] = 1; nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
    } }
    let sc_rep = audit_surface_continuity(sw, sh, &nrms, &dp, Some(&ids), &inv2, &SurfaceContinuityConfig { max_interior_crease_ratio: Some(0.001), ..Default::default() });
    assert!(sc_rep.passed && sc_rep.excluded_crease_px == 0, "depth step must not inflate excluded_crease_px: {:?}", sc_rep.failures);
}

#[test]
fn surface_continuity_opt_in_crease_ratio_preserves_default_backcompat() {
    let (w, h) = (96u32, 96u32);
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO, Vec3::Y);
    let vp = Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), 1.0, 0.05) * view;
    let inv = vp.inverse().expect("inv").cols;
    let n_px = (w as usize) * (h as usize);
    let (mut nrms, mut depth, mut dids) = (vec![0u8; n_px * 4], vec![0.0f32; n_px], vec![0u32; n_px]);
    let (s45, c45) = dmath::sin_cos(45.0f32.to_radians());
    for py in 0..h {
        for px in 0..w {
            let p0 = unproject_reversed_z(px, py, w, h, 1.0, &inv).unwrap();
            let p1 = unproject_reversed_z(px, py, w, h, 0.5, &inv).unwrap();
            let d = math3::sub(p1, p0);
            let t = -p0[2] / d[2];
            let (x, y) = (p0[0] + d[0] * t, p0[1] + d[1] * t);
            if x.abs() > 0.16 || y.abs() > 0.16 { continue; }
            let (z, n) = if y >= 0.0 { (-y * (s45 / c45), [0.0, s45, c45]) } else { (0.0, [0.0, 0.0, 1.0]) };
            let i = (py * w + px) as usize;
            let hv = vp.mul_vec4(Vec4::new(x, y, z, 1.0));
            depth[i] = hv.z / hv.w;
            dids[i] = 1;
            nrms[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
        }
    }
    let def_rep = audit_surface_continuity(w, h, &nrms, &depth, Some(&dids), &inv, &SurfaceContinuityConfig::default());
    assert!(def_rep.passed, "default config must remain 100% backwards-compatible");
    assert!(def_rep.excluded_crease_px > 40, "excl={}", def_rep.excluded_crease_px);
    assert!(def_rep.excluded_crease_ratio > 0.01, "ratio={}", def_rep.excluded_crease_ratio);
    assert!(def_rep.max_crease_run_px >= 30, "run={}", def_rep.max_crease_run_px);

    let strict = SurfaceContinuityConfig { max_interior_crease_ratio: Some(0.005), ..Default::default() };
    let strict_rep = audit_surface_continuity(w, h, &nrms, &depth, Some(&dids), &inv, &strict);
    assert!(!strict_rep.passed, "opt-in max_interior_crease_ratio must fail on sharp interior crease");
    assert!(strict_rep.failures.iter().any(|f| f.contains("excluded_crease_ratio")));
}

#[test]
fn lit_shelf_is_deterministic_and_masks_draw_id_boundaries() {
    let (w, h) = (128u32, 128u32);
    let sun = math3::normalize([0.10, 0.95, 0.25]);
    // Two distinct draw_ids meeting at y = 64 with completely different brightness/normals: must NOT bleed across draw_id.
    let (pbr, geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 8 || x >= w - 8 || y < 8 || y >= h - 8 { return None; }
        if y < 64 { Some(([0.0, 0.8, 0.6], 0.85, 1)) } else { Some(([0.0, 0.0, 1.0], 0.15, 2)) }
    });
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    let r1 = audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &cfg);
    let r2 = audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &cfg);
    assert_eq!(r1, r2);
    assert!(r1.passed && r1.shelf_px == 0, "draw_id boundary must never trigger false shelf: {:?}", r1.failures);
}

#[test]
fn intentional_crease_exempt_mask_exempts_anatomical_sulcus_while_catching_unexempt_shelf() {
    let (w, h) = (160u32, 220u32);
    let sun = math3::normalize([0.08, 0.96, 0.26]);
    // Anatomical sulcus at y = 140 (sharp normal step across y = 137..=143).
    let (mut pbr, mut geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 10 || x >= w - 10 || y < 10 || y >= h - 10 { return None; }
        let s = 0.5 + 0.5 * ((y as f32 - 140.0) / 3.0).clamp(-1.0, 1.0);
        let n = math3::normalize([0.0, 0.72 * (1.0 - s) + 0.05 * s, 0.69 * (1.0 - s) + 0.998 * s]);
        Some((n, 0.14 + 0.78 * math3::dot(n, sun).max(0.0), 1))
    });
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    assert!(!audit_lit_shadow_shelf(w, h, &pbr, &geo, &depth, &dids, &inv, &cfg).passed, "unexempt shelf must fail");

    // Exempt the intentional sulcus band (e.g. body.pec_sulcus at y = 136..=144): PASSES!
    let mut exempt = vec![false; (w * h) as usize];
    for y in 136..=144 { for x in 0..w { exempt[(y * w + x) as usize] = true; } }
    let ok = audit_lit_shadow_shelf_with_exempt(w, h, &pbr, &geo, &depth, &dids, &inv, Some(&exempt), &cfg);
    assert!(ok.passed && ok.exempt_crease_px > 500 && ok.evaluated_px > 5000, "exempt sulcus must pass: {ok:?}");

    // Add a SECOND unexempt shelf at y = 60 (well outside exempt sulcus) -> MUST FAIL!
    for y in 10..136 { for x in 10..(w - 10) {
        let s = 0.5 + 0.5 * ((y as f32 - 60.0) / 3.0).clamp(-1.0, 1.0);
        let n = math3::normalize([0.0, 0.72 * (1.0 - s) + 0.05 * s, 0.69 * (1.0 - s) + 0.998 * s]);
        let l = 0.14 + 0.78 * math3::dot(n, sun).max(0.0);
        let i = (y * w + x) as usize;
        geo[i * 4..i * 4 + 4].copy_from_slice(&encode_normal(n));
        pbr[i * 4..i * 4 + 4].copy_from_slice(&gray_rgba(l));
    } }
    let bad = audit_lit_shadow_shelf_with_exempt(w, h, &pbr, &geo, &depth, &dids, &inv, Some(&exempt), &cfg);
    assert!(!bad.passed && bad.max_geo_shelf_contrast > cfg.max_geo_shelf_contrast_limit,
        "unexempt shelf must fail: {bad:?}");
}

#[test]
fn narrow_60px_patch_next_to_exempt_crease_detects_areal_shelf_instead_of_dropping() {
    let (w, h) = (160u32, 160u32);
    let sun = math3::normalize([0.0, 0.96, 0.28]);
    // 60x60 px patch (x in 50..110, y in 50..110, < 71 px unbroken sigma=20 span!) bounded below by
    // an exempt crease band (y in 110..=118) with an areal geometric shadow shelf across y = 80.
    let (pbr, geo, depth, dids, inv) = make_overhead_scene(w, h, sun, |x, y| {
        if !(50..110).contains(&x) || !(50..130).contains(&y) { return None; }
        let s = 0.5 + 0.5 * ((y as f32 - 80.0) / 4.0).clamp(-1.0, 1.0);
        let n = math3::normalize([0.0, 0.74 * (1.0 - s) + 0.04 * s, 0.67 * (1.0 - s) + 0.999 * s]);
        Some((n, 0.14 + 0.78 * math3::dot(n, sun).max(0.0), 1))
    });
    let mut exempt = vec![false; (w * h) as usize];
    for y in 110..130 { for x in 50..110 { exempt[(y * w + x) as usize] = true; } }
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    let rep = audit_lit_shadow_shelf_with_exempt(w, h, &pbr, &geo, &depth, &dids, &inv, Some(&exempt), &cfg);
    assert!(!rep.passed, "60 px shelf patch next to exempt crease must be detected, not dropped: {rep:?}");
    assert!(rep.shelf_px > 100 && rep.shelf_area_pct > cfg.max_shelf_area_pct, "area={}", rep.shelf_area_pct);
    assert!(rep.max_geo_shelf_contrast > cfg.max_geo_shelf_contrast_limit, "contrast={}", rep.max_geo_shelf_contrast);
    assert!(rep.per_scale_max_contrast[2] > 0.0, "sigma=20 probe must fire via >=0.65 masked support: {:?}", rep.per_scale_max_contrast);

    // Smooth curved 60x60 px control patch next to the same exempt crease must PASS with zero false shelves.
    let (pbr_ok, geo_ok, depth_ok, dids_ok, inv_ok) = make_overhead_scene(w, h, sun, |x, y| {
        if !(50..110).contains(&x) || !(50..130).contains(&y) { return None; }
        let nx = (x as f32 - 80.0) / 85.0;
        let ny = (80.0 - y as f32) / 85.0;
        let n = math3::normalize([nx, ny, (1.0 - nx * nx - ny * ny).max(0.2).sqrt()]);
        Some((n, 0.14 + 0.78 * math3::dot(n, sun).max(0.0), 1))
    });
    let rep_ok = audit_lit_shadow_shelf_with_exempt(w, h, &pbr_ok, &geo_ok, &depth_ok, &dids_ok, &inv_ok, Some(&exempt), &cfg);
    assert!(rep_ok.passed && rep_ok.shelf_px == 0, "smooth 60 px patch must pass cleanly: {rep_ok:?}");
}

#[test]
fn smooth_grazing_78deg_form_terminator_passes_while_grazing_shelf_fails() {
    let (w, h) = (180u32, 180u32);
    let sun = math3::normalize([-0.9491, 0.256, 0.1835]);
    // Smooth C^inf cosine dome crossing N.L = 0 into Lambert form shadow (ndl clamped at 0 in PBR): must PASS!
    let (pbr_s, geo_s, dep_s, did_s, inv_s) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 12 || x >= w - 12 || y < 12 || y >= h - 12 { return None; }
        let nx = ((x as f32 - 90.0) / 88.0).clamp(-0.82, 0.82);
        let n = math3::normalize([nx, 0.05, (1.0 - nx * nx).sqrt()]);
        let ndl = math3::dot(n, sun).max(0.0);
        Some((n, 0.07 + 0.78 * dmath::pow(ndl, 0.65), 1))
    });
    let cfg = LitShelfConfig { sun_dir: sun, ..Default::default() };
    let ok = audit_lit_shadow_shelf(w, h, &pbr_s, &geo_s, &dep_s, &did_s, &inv_s, &cfg);
    assert!(ok.passed && ok.shelf_px == 0, "smooth 78-deg grazing terminator must never false-trigger: {ok:?}");

    // True 6-px geometric normal shelf crossing N.L = 0 into a flat shadowed shelf: MUST STILL FAIL!
    let (pbr_b, geo_b, dep_b, did_b, inv_b) = make_overhead_scene(w, h, sun, |x, y| {
        if x < 12 || x >= w - 12 || y < 12 || y >= h - 12 { return None; }
        let s = 0.5 + 0.5 * ((x as f32 - 90.0) / 3.0).clamp(-1.0, 1.0);
        let n = math3::normalize([-0.42 * (1.0 - s) + 0.35 * s, 0.05, 0.90 * (1.0 - s) + 0.93 * s]);
        let ndl = math3::dot(n, sun).max(0.0);
        Some((n, 0.07 + 0.78 * dmath::pow(ndl, 0.65), 1))
    });
    let bad = audit_lit_shadow_shelf(w, h, &pbr_b, &geo_b, &dep_b, &did_b, &inv_b, &cfg);
    assert!(!bad.passed && bad.max_geo_shelf_contrast > cfg.max_geo_shelf_contrast_limit, "grazing geometric shelf must fail: {bad:?}");
}
