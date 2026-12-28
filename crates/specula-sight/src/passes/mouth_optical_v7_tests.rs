use core::f32::consts::PI;

use specula_core::math::{Mat4, Vec3};
use specula_core::{dmath, Json};
use specula_model::math3;

use super::loop_buckling::*;
use super::mouth_optical_v7::*;

fn encode_n(n: [f32; 3]) -> [u8; 4] {
    let u = math3::normalize(n);
    [
        dmath::round((u[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round((u[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        255,
    ]
}

fn fill_px(rgba: &mut [u8], w: u32, x: u32, y: u32, col: [u8; 4]) {
    let o = ((y * w + x) * 4) as usize;
    rgba[o..o + 4].copy_from_slice(&col);
}

#[test]
fn aperture_circularity_passes_round_oo_and_rejects_slit_and_concave_bowtie() {
    let (w, h, n) = (96u32, 96u32, 96 * 96);
    let cfg = ApertureCircularityConfig { cavity_draw_ids: vec![3], ..Default::default() };

    // 1. Round Viseme OO ellipse (rx=20, ry=17) -> PASSES circularity >= 0.65 & solidity >= 0.80
    let (mut did_o, mut dep_o) = (vec![1u32; n], vec![0.5f32; n]);
    for py in 0..h { for px in 0..w {
        let (dx, dy) = ((px as f32 - 48.0) / 20.0, (py as f32 - 48.0) / 17.0);
        if dx * dx + dy * dy <= 1.0 { did_o[(py * w + px) as usize] = 3; dep_o[(py * w + px) as usize] = 0.45; }
    } }
    let rep_o = audit_aperture_circularity(w, h, &did_o, &dep_o, &cfg);
    assert!(rep_o.passed && rep_o.circularity > 0.80 && rep_o.solidity > 0.94, "rep={rep_o:?}");

    // 2. Narrow horizontal slit (rx=34, ry=6) -> FAILS circularity < 0.65
    let mut did_s = vec![1u32; n];
    for py in 0..h { for px in 0..w {
        let (dx, dy) = ((px as f32 - 48.0) / 34.0, (py as f32 - 48.0) / 6.0);
        if dx * dx + dy * dy <= 1.0 { did_s[(py * w + px) as usize] = 3; }
    } }
    let rep_s = audit_aperture_circularity(w, h, &did_s, &dep_o, &cfg);
    assert!(!rep_s.passed && rep_s.circularity < 0.65, "slit={rep_s:?}");

    // 3. Deeply pinched concave hourglass/bowtie -> FAILS solidity < 0.80
    let mut did_b = vec![1u32; n];
    for py in 24..72 { for px in 18..78 {
        let (dx, dy) = ((px as f32 - 48.0).abs(), (py as f32 - 48.0).abs());
        let half_h = 3.0 + 0.72 * dx;
        if dy <= half_h { did_b[(py * w + px) as usize] = 3; }
    } }
    let rep_b = audit_aperture_circularity(w, h, &did_b, &dep_o, &cfg);
    assert!(!rep_b.passed && rep_b.solidity < 0.80, "bowtie={rep_b:?}");
}

#[test]
fn bearded_open_arc_hann_dft_avoids_endpoint_ringing_and_catches_masked_corrugation() {
    let (w, h, n) = (96u32, 96u32, 96 * 96);
    let render = |low_amp: f32, pleat_amp: f32| -> (Vec<u8>, Vec<f32>, Vec<u32>) {
        let (mut nrm, mut dep, mut did) = (vec![0u8; n * 4], vec![0.5f32; n], vec![1u32; n]);
        for py in 0..h { for px in 0..w {
            let i = (py * w + px) as usize;
            let (dx, dy) = (px as f32 + 0.5 - 48.0, py as f32 + 0.5 - 48.0);
            let e = ((dx / 16.0) * (dx / 16.0) + (dy / 12.0) * (dy / 12.0)).sqrt();
            if e <= 1.0 { did[i] = 3; dep[i] = 0.4; nrm[i * 4..i * 4 + 4].copy_from_slice(&encode_n([0.0, 0.0, 1.0])); continue; }
            let ang = dmath::atan2(dy, dx);
            // Heavy 45% beard mask over lower semicircle -> drops valid_fraction well below 0.75!
            if ang > 0.12 * PI && ang < 0.92 * PI { did[i] = 9; continue; }
            let (sa, ca) = dmath::sin_cos(ang);
            let tan_v = low_amp * dmath::cos(ang) + pleat_amp * dmath::cos(7.0 * ang);
            let (nx, ny) = (0.20 * ca + tan_v * (-sa), -(0.20 * sa + tan_v * ca));
            nrm[i * 4..i * 4 + 4].copy_from_slice(&encode_n([nx, ny, 0.88]));
        } }
        (nrm, dep, did)
    };
    // Relax sign_flips and pleat_jump so open-arc Hann DFT + second-diff energy is strictly proved!
    let cfg = AnnularBucklingConfig {
        cavity_draw_ids: vec![3], mask_draw_ids: vec![9], mask_erode_px: 3,
        ring_inner_px: 3.0, ring_outer_px: 12.0, angular_bins: 72,
        max_sign_flips: 30, max_pleat_jump: 0.90, max_hf_harmonic_ratio: 0.30, ..Default::default()
    };
    let (ns, zs, ds) = render(0.24, 0.0);
    let rep_ok = audit_annular_normal_buckling(w, h, &ns, &zs, &ds, &cfg);
    assert!(rep_ok.valid_fraction < 0.75 && !rep_ok.dft_valid && rep_ok.open_arc_dft_valid, "vf={}", rep_ok.valid_fraction);
    assert!(rep_ok.passed && rep_ok.hf_harmonic_ratio < 0.15 && rep_ok.open_arc_second_diff_energy < 0.001, "smooth bearded lip must not ring: {rep_ok:?}");

    let (nb, zb, db) = render(0.0, 0.24);
    let rep_bad = audit_annular_normal_buckling(w, h, &nb, &zb, &db, &cfg);
    assert!(rep_bad.valid_fraction < 0.75 && !rep_bad.dft_valid && rep_bad.open_arc_dft_valid);
    assert!(!rep_bad.passed && rep_bad.hf_harmonic_ratio > 0.50, "corrugated bearded lip must FAIL via open-arc Hann DFT: {rep_bad:?}");

    // Bin-count scale invariance of open_arc_second_diff_energy:
    // nbins=24 must NOT false-fail smooth bearded lip (81x unnormalized inflation),
    // and nbins=144 must NOT go 16x blind on corrugated bearded lip!
    let (ns_hi, zs_hi, ds_hi) = render(0.55, 0.0);
    let cfg_24 = AnnularBucklingConfig { angular_bins: 24, max_hf_harmonic_ratio: 0.99, ..cfg.clone() };
    let rep_24 = audit_annular_normal_buckling(w, h, &ns_hi, &zs_hi, &ds_hi, &cfg_24);
    assert!(rep_24.open_arc_dft_valid && rep_24.passed && rep_24.open_arc_second_diff_energy < 0.001, "nbins=24 smooth must pass: {rep_24:?}");

    let cfg_144 = AnnularBucklingConfig { angular_bins: 144, max_hf_harmonic_ratio: 0.99, ..cfg };
    let rep_144 = audit_annular_normal_buckling(w, h, &nb, &zb, &db, &cfg_144);
    assert!(rep_144.open_arc_dft_valid && !rep_144.passed && rep_144.open_arc_second_diff_energy > 0.003, "nbins=144 corrugated must FAIL via normalized d2: {rep_144:?}");
}

#[test]
fn commissure_white_spikes_passes_clean_shout_and_flags_corner_teeth_skin_web_and_central_intrusion() {
    let (w, h, n) = (100u32, 60u32, 100 * 60);
    let cfg = CommissureSpikeConfig {
        oral_ids: vec![2], teeth_ids: vec![3], mouth_tongue_ids: vec![4], skin_ids: vec![1], ..Default::default()
    };
    let make_clean = || -> (Vec<u8>, Vec<u32>, Vec<f32>) {
        let (mut rgba, mut did, dep) = (vec![120u8; n * 4], vec![1u32; n], vec![0.5f32; n]);
        for py in 15..45 { for px in 15..85 {
            let (dx, dy) = ((px as f32 - 50.0) / 34.0, (py as f32 - 30.0) / 14.0);
            if dx * dx + dy * dy <= 1.0 {
                did[(py * w + px) as usize] = 2;
                fill_px(&mut rgba, w, px, py, [12, 8, 10, 255]);
            }
        } }
        // Bright teeth strictly inside central 60% (`x in 34..66`)
        for py in 20..26 { for px in 34..66 {
            did[(py * w + px) as usize] = 3; fill_px(&mut rgba, w, px, py, [225, 220, 210, 255]);
        } }
        (rgba, did, dep)
    };
    let (rgba0, did0, dep0) = make_clean();
    let r0 = audit_commissure_white_spikes(w, h, &rgba0, &did0, &dep0, &cfg);
    assert!(r0.passed && r0.commissure_spike_px == 0, "clean shout must pass: {r0:?}");

    // 1. Bright teeth poking into outer-20% left corner (`x in 19..24`)
    let (mut rgba1, mut did1, dep1) = make_clean();
    for py in 28..32 { for px in 19..24 { did1[(py * w + px) as usize] = 3; fill_px(&mut rgba1, w, px, py, [215, 210, 205, 255]); } }
    let r1 = audit_commissure_white_spikes(w, h, &rgba1, &did1, &dep1, &cfg);
    assert!(!r1.passed && r1.commissure_teeth_spike_px > 0 && r1.commissure_spike_px > 0);

    // 2. Pale skin web bridging across outer-20% right corner (`x in 76..79`)
    let (mut rgba2, mut did2, dep2) = make_clean();
    for py in 26..34 { for px in 76..79 { did2[(py * w + px) as usize] = 1; fill_px(&mut rgba2, w, px, py, [160, 120, 105, 255]); } }
    let r2 = audit_commissure_white_spikes(w, h, &rgba2, &did2, &dep2, &cfg);
    assert!(!r2.passed && r2.commissure_skin_web_px > 0);

    // 3. Bright non-tooth skin/hair intrusion in central 60% (`x in 47..53`)
    let (mut rgba3, mut did3, dep3) = make_clean();
    for py in 28..33 { for px in 47..53 { did3[(py * w + px) as usize] = 1; fill_px(&mut rgba3, w, px, py, [170, 130, 115, 255]); } }
    let r3 = audit_commissure_white_spikes(w, h, &rgba3, &did3, &dep3, &cfg);
    assert!(!r3.passed && r3.central_intrusion_px > 0);
}

#[test]
fn gingival_chromaticity_isolates_arches_and_rejects_anterior_and_posterior_dark_tongue() {
    assert!(is_mouth_tongue_name("__specula_mouth_tongue", "__specula_mouth_tongue+atlas"));
    assert!(!is_mouth_tongue_name("__specula_oral", "__specula_oral"));
    assert!(!is_mouth_tongue_name("__specula_teeth", "__specula_teeth"));

    let (w, h, n) = (128u32, 128u32, 128 * 128);
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 0.25), Vec3::ZERO, Vec3::Y);
    let vp = Mat4::perspective_vk_reverse_z(24.0f32.to_radians(), 1.0, 0.02) * view;
    let inv_vp = vp.inverse().expect("inv_vp").cols;
    let proj_d = |z_world: f32| -> f32 {
        let h4 = vp.mul_vec4(specula_core::math::Vec4::new(0.0, 0.0, z_world, 1.0));
        h4.z / h4.w
    };
    let (d_teeth, d_gum, d_deep) = (proj_d(0.0), proj_d(-0.0012), proj_d(-0.0085));
    let cfg = GingivaChromaticityConfig { teeth_ids: vec![3], mouth_tongue_ids: vec![4], ..Default::default() };

    let mut rgba = vec![15u8; n * 4];
    let mut did = vec![2u32; n];
    let mut dep = vec![d_deep; n];
    // Upper teeth (y=46..54) & lower teeth (y=74..82), x=40..88
    for px in 40..88 {
        for py in 46..54 { let i = (py * w + px) as usize; did[i] = 3; dep[i] = d_teeth; fill_px(&mut rgba, w, px, py, [225, 220, 210, 255]); }
        for py in 74..82 { let i = (py * w + px) as usize; did[i] = 3; dep[i] = d_teeth; fill_px(&mut rgba, w, px, py, [225, 220, 210, 255]); }
        // HUGE dark anterior tongue filling inter-arch gap (y=55..73) at SAME shallow depth as teeth!
        for py in 55..73 { let i = (py * w + px) as usize; did[i] = 4; dep[i] = d_teeth; fill_px(&mut rgba, w, px, py, [25, 18, 20, 255]); }
        // Living rose-pink gums strictly ABOVE upper teeth (y=43..46) and BELOW lower teeth (y=82..85)
        for py in 43..46 { let i = (py * w + px) as usize; did[i] = 4; dep[i] = d_gum; fill_px(&mut rgba, w, px, py, [155, 84, 86, 255]); }
        for py in 82..85 { let i = (py * w + px) as usize; did[i] = 4; dep[i] = d_gum; fill_px(&mut rgba, w, px, py, [155, 84, 86, 255]); }
    }
    let rep_ok = audit_gingival_chromaticity(w, h, &rgba, &did, &dep, &inv_vp, &cfg);
    assert!(rep_ok.passed && rep_ok.gingiva_px >= 100 && rep_ok.rejected_inter_arch_px > 500, "ok={rep_ok:?}");
    assert!(rep_ok.r_minus_g > 0.20 && rep_ok.r_minus_b > 0.20 && rep_ok.mean_luma > 0.35);

    // Push gums 8.5mm posteriorly behind teeth -> must reject by depth and fail closed (< 12 px)!
    let mut dep_far = dep.clone();
    for px in 40..88 { for py in (43..46).chain(82..85) { dep_far[(py * w + px) as usize] = d_deep; } }
    let rep_far = audit_gingival_chromaticity(w, h, &rgba, &did, &dep_far, &inv_vp, &cfg);
    assert!(!rep_far.passed && rep_far.gingiva_px == 0 && rep_far.rejected_depth_px > 100, "far={rep_far:?}");

    // Dead grey gums above/below teeth -> must FAIL chroma gate!
    let mut rgba_dead = rgba;
    for px in 40..88 { for py in (43..46).chain(82..85) { fill_px(&mut rgba_dead, w, px, py, [70, 68, 70, 255]); } }
    let rep_dead = audit_gingival_chromaticity(w, h, &rgba_dead, &did, &dep, &inv_vp, &cfg);
    assert!(!rep_dead.passed && rep_dead.r_minus_g < 0.02, "dead={rep_dead:?}");

    // Single upper-only arch (y=46..54) + anterior dark tongue immediately below (y=54..66):
    // must NOT split the single upper arch in half or accept the tongue below as "lower gingiva"!
    let (mut rgba_u, mut did_u, mut dep_u) = (vec![15u8; n * 4], vec![2u32; n], vec![d_deep; n]);
    for px in 40..88 {
        for py in 43..46 { let i = (py * w + px) as usize; did_u[i] = 4; dep_u[i] = d_gum; fill_px(&mut rgba_u, w, px, py, [155, 84, 86, 255]); }
        for py in 46..54 { let i = (py * w + px) as usize; did_u[i] = 3; dep_u[i] = d_teeth; fill_px(&mut rgba_u, w, px, py, [225, 220, 210, 255]); }
        for py in 54..66 { let i = (py * w + px) as usize; did_u[i] = 4; dep_u[i] = d_teeth; fill_px(&mut rgba_u, w, px, py, [25, 18, 20, 255]); }
    }
    let rep_u = audit_gingival_chromaticity(w, h, &rgba_u, &did_u, &dep_u, &inv_vp, &cfg);
    assert!(rep_u.passed && rep_u.lower_arch_px == 0 && rep_u.upper_arch_px > 300, "upper-only={rep_u:?}");
    assert!(rep_u.gingiva_px == 48 * 3 && rep_u.rejected_inter_arch_px >= 48 * 12, "tongue below upper-only teeth must be rejected: {rep_u:?}");
    // Without upper gums, upper-only teeth + anterior dark tongue must fail closed (0 gingiva_px)!
    for px in 40..88 { for py in 43..46 { did_u[(py * w + px) as usize] = 2; } }
    let rep_u0 = audit_gingival_chromaticity(w, h, &rgba_u, &did_u, &dep_u, &inv_vp, &cfg);
    assert!(!rep_u0.passed && rep_u0.gingiva_px == 0 && rep_u0.rejected_inter_arch_px >= 48 * 12, "no-gum upper-only={rep_u0:?}");
}

#[test]
fn corneal_catchlight_is_eye_color_invariant_and_rejects_bright_caruncle_and_sclera() {
    type EyeBufs = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u32>, Vec<f32>);
    let (w, h, n) = (96u32, 96u32, 96 * 96);
    let cfg = CornealCatchlightConfig { eye_ids: vec![5], ..Default::default() };
    let build_eye = |iris_rgb: [u8; 3], has_catchlight: bool, bright_caruncle: bool| -> EyeBufs {
        let (mut pbr, mut alb, mut spec) = (vec![40u8; n * 4], vec![40u8; n * 4], vec![10u8; n * 4]);
        let (mut did, dep) = (vec![1u32; n], vec![0.5f32; n]);
        for py in 24..72 { for px in 12..84 {
            let i = (py * w + px) as usize;
            let (dx, dy) = (px as f32 - 48.0, py as f32 - 48.0);
            if (dx / 34.0) * (dx / 34.0) + (dy / 20.0) * (dy / 20.0) > 1.0 { continue; }
            did[i] = 5;
            let r = (dx * dx + dy * dy).sqrt();
            if r <= 6.5 {
                fill_px(&mut alb, w, px, py, [10, 10, 12, 255]);
                fill_px(&mut pbr, w, px, py, [14, 14, 16, 255]);
                fill_px(&mut spec, w, px, py, [22, 22, 24, 255]);
            } else if r <= 15.0 {
                fill_px(&mut alb, w, px, py, [iris_rgb[0], iris_rgb[1], iris_rgb[2], 255]);
                fill_px(&mut pbr, w, px, py, [(f32::from(iris_rgb[0]) * 0.6) as u8, (f32::from(iris_rgb[1]) * 0.6) as u8, (f32::from(iris_rgb[2]) * 0.6) as u8, 255]);
                fill_px(&mut spec, w, px, py, [26, 26, 28, 255]);
            } else if bright_caruncle && px >= 74 && (44..=52).contains(&py) {
                fill_px(&mut alb, w, px, py, [175, 102, 108, 255]);
                fill_px(&mut pbr, w, px, py, [250, 240, 242, 255]);
                fill_px(&mut spec, w, px, py, [252, 252, 252, 255]);
            } else {
                fill_px(&mut alb, w, px, py, [225, 222, 218, 255]);
                fill_px(&mut pbr, w, px, py, [230, 226, 222, 255]);
                fill_px(&mut spec, w, px, py, [35, 35, 35, 255]);
            }
        } }
        if has_catchlight {
            for py in 42..=45 { for px in 51..=54 {
                fill_px(&mut pbr, w, px, py, [235, 238, 245, 255]);
                fill_px(&mut spec, w, px, py, [215, 220, 228, 255]);
            } }
        }
        (pbr, alb, spec, did, dep)
    };
    // Brown, blue, green, and bright cyan anime eyes MUST all PASS with both Specular AOV & PBR fallback!
    for (name, rgb) in [("brown", [95, 58, 34]), ("blue", [70, 145, 215]), ("green", [72, 160, 96]), ("anime_cyan", [75, 215, 235])] {
        let (pbr, alb, spec, did, dep) = build_eye(rgb, true, true);
        let rs = audit_corneal_catchlight(w, h, &pbr, &alb, Some(&spec), &did, &dep, &cfg);
        let rp = audit_corneal_catchlight(w, h, &pbr, &alb, None, &did, &dep, &cfg);
        assert!(rs.passed && rs.used_specular_aov, "{name} spec failed: {rs:?}");
        assert!(rp.passed && !rp.used_specular_aov, "{name} pbr failed: {rp:?}");
    }
    // Matte cornea WITH blazing pink caruncle & bright sclera must FAIL in BOTH modes!
    let (pbr_m, alb_m, spec_m, did_m, dep_m) = build_eye([70, 145, 215], false, true);
    assert!(!audit_corneal_catchlight(w, h, &pbr_m, &alb_m, Some(&spec_m), &did_m, &dep_m, &cfg).passed);
    assert!(!audit_corneal_catchlight(w, h, &pbr_m, &alb_m, None, &did_m, &dep_m, &cfg).passed);
}

#[test]
fn hairline_alpha_veil_is_skin_tone_invariant_across_fitzpatrick_i_and_vi() {
    let (w, h, n) = (64u32, 64u32, 64 * 64);
    let cfg = HairlineAlphaVeilConfig { skin_ids: vec![1], scalp_hair_ids: vec![7], ..Default::default() };
    for skin_rgb in [[236u8, 204, 182], [58u8, 36, 26]] {
        let (mut alb, mut no_a, mut did, dep) = (vec![0u8; n * 4], vec![0u8; n * 4], vec![1u32; n], vec![0.5f32; n]);
        for py in 0..h { for px in 8..56 {
            let i = (py * w + px) as usize;
            if py < 22 {
                did[i] = 7;
                fill_px(&mut alb, w, px, py, [45, 34, 28, 255]);
                fill_px(&mut no_a, w, px, py, [45, 34, 28, 255]);
            } else {
                did[i] = 1;
                fill_px(&mut alb, w, px, py, [skin_rgb[0], skin_rgb[1], skin_rgb[2], 255]);
                fill_px(&mut no_a, w, px, py, [skin_rgb[0], skin_rgb[1], skin_rgb[2], 255]);
            }
        } }
        let ok = audit_hairline_alpha_veil(w, h, &alb, &no_a, &did, &dep, &cfg);
        assert!(ok.passed && ok.median_veil_delta < 0.001 && ok.to_json().get("passed").and_then(Json::as_bool) == Some(true));

        // Blend a grey-tan alpha veil into the 6..20 px forehead band below hairline
        for py in 27..42 { for px in 8..56 {
            let v: [u8; 4] = [
                dmath::round(f32::from(skin_rgb[0]) * 0.78 + 115.0 * 0.22) as u8,
                dmath::round(f32::from(skin_rgb[1]) * 0.78 + 108.0 * 0.22) as u8,
                dmath::round(f32::from(skin_rgb[2]) * 0.78 + 98.0 * 0.22) as u8,
                255,
            ];
            fill_px(&mut alb, w, px, py, v);
        } }
        let bad = audit_hairline_alpha_veil(w, h, &alb, &no_a, &did, &dep, &cfg);
        assert!(!bad.passed && bad.median_veil_delta > 0.035 && bad.p75_veil_delta > 0.035, "veil must FAIL on {skin_rgb:?}: {bad:?}");

        // Layered alpha hair cards with a 3 px interior skin gap (y=10..13) above true hairline (y=22):
        // must skip the interior gap and still detect the real forehead hairline veil!
        for py in 10..13 { for px in 8..56 { did[(py * w + px) as usize] = 1; } }
        let layered = audit_hairline_alpha_veil(w, h, &alb, &no_a, &did, &dep, &cfg);
        assert!(!layered.passed && layered.hairline_columns == 48 && layered.median_veil_delta > 0.035, "layered gap must not drop columns: {layered:?}");
    }
}

#[test]
fn non_finite_config_thresholds_fail_closed_across_s7_5_detectors() {
    let (w, h, n) = (16u32, 16u32, 256);
    let (rgba, did, dep, id) = (vec![128u8; n * 4], vec![1u32; n], vec![0.5f32; n], Mat4::IDENTITY.cols);
    assert!(!audit_commissure_white_spikes(w, h, &rgba, &did, &dep, &CommissureSpikeConfig { teeth_corner_luma: f32::NAN, ..Default::default() }).passed);
    assert!(!audit_gingival_chromaticity(w, h, &rgba, &did, &dep, &id, &GingivaChromaticityConfig { min_r_minus_g: f32::NAN, ..Default::default() }).passed);
    assert!(!audit_corneal_catchlight(w, h, &rgba, &rgba, Some(&rgba), &did, &dep, &CornealCatchlightConfig { min_specular_peak: f32::NAN, ..Default::default() }).passed);
    assert!(!audit_hairline_alpha_veil(w, h, &rgba, &rgba, &did, &dep, &HairlineAlphaVeilConfig { max_p75_veil_delta: f32::NAN, ..Default::default() }).passed);
}
