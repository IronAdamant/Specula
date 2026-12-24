use super::translucent_fringe::*;
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::dmath;
use specula_model::math3;

fn make_revz_camera(w: u32, h: u32) -> (Mat4, [[f32; 4]; 4]) {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 0.40), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), w as f32 / h as f32, 0.02);
    let vp = proj * view;
    let inv = vp.inverse().expect("invertible vp");
    (vp, inv.cols)
}

fn revz_depth_at_z(vp: &Mat4, z: f32) -> f32 {
    let h = vp.mul_vec4(Vec4::new(0.0, 0.0, z, 1.0));
    h.z / h.w
}

#[test]
fn clean_wisp_feathering_has_zero_speckle_false_positives() {
    let (w, h) = (64u32, 64u32);
    let (vp, inv) = make_revz_camera(w, h);
    let d_surf = revz_depth_at_z(&vp, 0.0);
    let n = (w * h) as usize;
    let mut albedo = vec![0u8; n * 4];
    let mut albedo_no_alpha = vec![0u8; n * 4];
    let mut draw_ids = vec![0u32; n];
    let mut depth = vec![0.0f32; n];

    for py in 4..60 {
        for px in 4..60 {
            let i = (py * w + px) as usize;
            depth[i] = d_surf;
            let o = i * 4;
            albedo_no_alpha[o..o + 4].copy_from_slice(&[210, 175, 150, 255]);
            if py < 30 {
                // Opaque translucent core (alpha >= 0.35 writes target draw_id = 2)
                draw_ids[i] = 2;
                albedo[o..o + 4].copy_from_slice(&[40, 32, 26, 255]);
            } else if py < 34 {
                // Soft outer wisp feathering (alpha 0.04..0.35 over host draw_id = 1)
                draw_ids[i] = 1;
                let a = 0.25f32 * (34 - py) as f32 / 4.0;
                albedo[o] = dmath::round(40.0 * a + 210.0 * (1.0 - a)) as u8;
                albedo[o + 1] = dmath::round(32.0 * a + 175.0 * (1.0 - a)) as u8;
                albedo[o + 2] = dmath::round(26.0 * a + 150.0 * (1.0 - a)) as u8;
                albedo[o + 3] = 255;
            } else {
                draw_ids[i] = 1;
                albedo[o..o + 4].copy_from_slice(&[210, 175, 150, 255]);
            }
        }
    }

    let cfg = TranslucentFringeConfig {
        target_draw_ids: vec![2],
        host_draw_ids: vec![1],
        max_speckle_px: 0,
        ..TranslucentFringeConfig::default()
    };
    let rep = audit_translucent_fringe(w, h, &albedo, &albedo_no_alpha, &draw_ids, &depth, &inv, &cfg);
    assert!(rep.passed, "clean wisp feathering must pass: {:?}", rep.failures);
    assert_eq!(rep.edge_speckle_px, 0);
    assert_eq!(rep.speckle_components, 0);
    assert!(rep.excluded_wisp_px > 100, "expected wisp pixels excluded, got {}", rep.excluded_wisp_px);
    assert_eq!(rep.ascii_heatmap.lines().count(), 16);
}

#[test]
fn isolated_high_contrast_host_speckles_fail_with_components_and_world_pins() {
    let (w, h) = (64u32, 64u32);
    let (vp, inv) = make_revz_camera(w, h);
    let d_surf = revz_depth_at_z(&vp, 0.0);
    let n = (w * h) as usize;
    let mut albedo = vec![0u8; n * 4];
    let mut albedo_no_alpha = vec![0u8; n * 4];
    let mut draw_ids = vec![0u32; n];
    let mut depth = vec![0.0f32; n];

    for py in 4..60 {
        for px in 4..60 {
            let i = (py * w + px) as usize;
            depth[i] = d_surf;
            draw_ids[i] = 2;
            let o = i * 4;
            albedo[o..o + 4].copy_from_slice(&[36, 28, 24, 255]);
            albedo_no_alpha[o..o + 4].copy_from_slice(&[225, 195, 170, 255]);
        }
    }
    // Component 1: 1x1 isolated bright host speckle at (20, 20)
    let p1 = (20 * w + 20) as usize;
    draw_ids[p1] = 1;
    albedo[p1 * 4..p1 * 4 + 4].copy_from_slice(&[225, 195, 170, 255]);
    // Component 2: 2x2 isolated bright host speckle pocket at (40..42, 36..38)
    for py in 36..38 {
        for px in 40..42 {
            let p = (py * w + px) as usize;
            draw_ids[p] = 1;
            albedo[p * 4..p * 4 + 4].copy_from_slice(&[225, 195, 170, 255]);
        }
    }

    let cfg = TranslucentFringeConfig {
        target_draw_ids: vec![2],
        host_draw_ids: vec![1],
        max_speckle_px: 2,
        ..TranslucentFringeConfig::default()
    };
    let rep = audit_translucent_fringe(w, h, &albedo, &albedo_no_alpha, &draw_ids, &depth, &inv, &cfg);
    assert!(!rep.passed, "isolated host speckles must fail");
    assert_eq!(rep.edge_speckle_px, 5);
    assert_eq!(rep.speckle_components, 2);
    assert_eq!(rep.max_speckle_component_px, 4);
    assert_eq!(rep.hotspots.len(), 2);
    assert_eq!(rep.hotspots[0].defect_class, "translucent_edge_speckle");
    assert_eq!(rep.hotspots[0].component_px, 4);
    assert!(math3::length(rep.hotspots[0].world_pos) > 1e-4, "world pin must be unprojected");
    assert_eq!(rep.to_json().get("speckle_components").and_then(|v| v.as_u64()), Some(2));
}

#[test]
fn bridged_cavity_intrusion_catches_disjoint_target_cutting_across_cavity() {
    let (w, h) = (80u32, 80u32);
    let (vp, inv) = make_revz_camera(w, h);
    let d_cav = revz_depth_at_z(&vp, -0.02);
    let d_front = revz_depth_at_z(&vp, 0.01);
    assert!(d_front > d_cav, "reversed-Z must make shallower surface have larger depth");

    let build_scene = |with_intrusion: bool, intrusion_behind: bool| {
        let n = (w * h) as usize;
        let mut albedo = vec![0u8; n * 4];
        let mut draw_ids = vec![1u32; n];
        let mut depth = vec![revz_depth_at_z(&vp, 0.0); n];
        for i in 0..n { albedo[i * 4..i * 4 + 4].copy_from_slice(&[200, 170, 150, 255]); }
        // Cavity ellipse centered at (40, 40), rx = 18, ry = 10 -> draw_id = 3
        for py in 25..55 {
            for px in 18..62 {
                let dx = (px as f32 - 40.0) / 18.0;
                let dy = (py as f32 - 40.0) / 10.0;
                if dx * dx + dy * dy <= 1.0 {
                    let i = (py * w + px) as usize;
                    draw_ids[i] = 3;
                    depth[i] = d_cav;
                    albedo[i * 4..i * 4 + 4].copy_from_slice(&[25, 18, 18, 255]);
                }
            }
        }
        if with_intrusion {
            // Vertical translucent strip (width 5 px) cutting across the cavity center (disjoint draw_id = 2)
            for py in 22..58 {
                for px in 38..43 {
                    let i = (py * w + px) as usize;
                    draw_ids[i] = 2;
                    depth[i] = if intrusion_behind { revz_depth_at_z(&vp, -0.04) } else { d_front };
                    albedo[i * 4..i * 4 + 4].copy_from_slice(&[75, 55, 42, 255]);
                }
            }
        }
        (albedo, draw_ids, depth)
    };

    let cfg = ApertureFringeConfig {
        target_draw_ids: vec![2],
        cavity_draw_ids: vec![3],
        roi: Some([10, 10, 60, 60]),
        max_intrusion_px: 0,
        max_tear_slit_px: 0,
    };

    let (a0, d0, z0) = build_scene(false, false);
    let rep_clean = audit_aperture_fringe_tears(w, h, &a0, &d0, &z0, &inv, &cfg);
    assert!(rep_clean.passed, "clean cavity must pass: {:?}", rep_clean.failures);
    assert_eq!(rep_clean.aperture_intrusion_px, 0);
    assert_eq!(rep_clean.tear_slit_px, 0);

    let (a1, d1, z1) = build_scene(true, false);
    let rep_intr = audit_aperture_fringe_tears(w, h, &a1, &d1, &z1, &inv, &cfg);
    assert!(!rep_intr.passed, "foreground strip cutting across cavity must FAIL");
    assert!(rep_intr.aperture_intrusion_px >= 40, "expected >=40 intrusion px, got {}", rep_intr.aperture_intrusion_px);
    assert!(rep_intr.hotspots.iter().any(|h| h.defect_class == "aperture_fringe_intrusion"));

    let (a2, d2, z2) = build_scene(true, true);
    let rep_behind = audit_aperture_fringe_tears(w, h, &a2, &d2, &z2, &inv, &cfg);
    assert_eq!(rep_behind.aperture_intrusion_px, 0, "deeper target behind cavity must not flag intrusion");
}

#[test]
fn external_fringe_tear_slit_fails_while_clean_band_passes() {
    let (w, h) = (80u32, 80u32);
    let (vp, inv) = make_revz_camera(w, h);
    let d_host = revz_depth_at_z(&vp, 0.0);
    let d_tgt = revz_depth_at_z(&vp, 0.004);
    let d_cav = revz_depth_at_z(&vp, -0.02);

    let build = |with_tear: bool| {
        let n = (w * h) as usize;
        let mut albedo = vec![0u8; n * 4];
        let mut draw_ids = vec![1u32; n];
        let mut depth = vec![d_host; n];
        for i in 0..n { albedo[i * 4..i * 4 + 4].copy_from_slice(&[215, 180, 155, 255]); }
        // Continuous surrounding target ring around cavity
        for py in 12..68 {
            for px in 12..68 {
                let i = (py * w + px) as usize;
                draw_ids[i] = 2;
                depth[i] = d_tgt;
                albedo[i * 4..i * 4 + 4].copy_from_slice(&[45, 34, 28, 255]);
            }
        }
        // Central cavity (must be excluded by dilated bridged cavity so it never flags as a tear)
        for py in 24..38 {
            for px in 30..50 {
                let i = (py * w + px) as usize;
                draw_ids[i] = 3;
                depth[i] = d_cav;
                albedo[i * 4..i * 4 + 4].copy_from_slice(&[20, 15, 15, 255]);
            }
        }
        if with_tear {
            // 2-px wide, 12-px tall vertical tear slit strictly outside cavity (y = 46..58, x = 39..41)
            for py in 46..58 {
                for px in 39..41 {
                    let i = (py * w + px) as usize;
                    draw_ids[i] = 1;
                    depth[i] = d_host;
                    albedo[i * 4..i * 4 + 4].copy_from_slice(&[215, 180, 155, 255]);
                }
            }
        }
        (albedo, draw_ids, depth)
    };

    let cfg = ApertureFringeConfig {
        target_draw_ids: vec![2],
        cavity_draw_ids: vec![3],
        roi: Some([8, 8, 64, 64]),
        max_intrusion_px: 0,
        max_tear_slit_px: 0,
    };

    let (a0, d0, z0) = build(false);
    let rep_ok = audit_aperture_fringe_tears(w, h, &a0, &d0, &z0, &inv, &cfg);
    assert!(rep_ok.passed, "clean band around cavity must pass: {:?}", rep_ok.failures);
    assert_eq!(rep_ok.tear_slit_px, 0);
    assert_eq!(rep_ok.tear_count, 0);

    let (a1, d1, z1) = build(true);
    let rep_tear = audit_aperture_fringe_tears(w, h, &a1, &d1, &z1, &inv, &cfg);
    assert!(!rep_tear.passed, "perioral tear slit must FAIL");
    assert_eq!(rep_tear.tear_count, 1);
    assert!(rep_tear.tear_slit_px >= 20, "expected >=20 tear px, got {}", rep_tear.tear_slit_px);
    assert!(rep_tear.hotspots.iter().any(|h| h.defect_class == "fringe_tear_slit"));
}

#[test]
fn card_host_clip_ignores_roots_and_catches_distal_high_dihedral_slice() {
    // Opaque host plane at z = 0 spanning x,y in [-0.1, 0.1]
    let host_pos = [[-0.1, -0.1, 0.0], [0.1, -0.1, 0.0], [0.1, 0.1, 0.0], [-0.1, 0.1, 0.0]];
    let host_idx = [0u32, 1, 2, 0, 2, 3];

    // Card 1: planted root triangle piercing host at 90 deg, BUT uv.y in [0.0, 0.12] < 0.20 (MUST IGNORE!)
    let root_pos = [[0.0, -0.02, -0.005], [0.0, 0.02, -0.005], [0.0, 0.0, 0.015]];
    let root_uv = [[0.0, 0.0], [1.0, 0.0], [0.5, 0.12]];
    let card_idx = [0u32, 1, 2];

    let cfg = CardHostClipConfig::default();
    let rep_root = audit_alpha_card_host_clip(&root_pos, &root_uv, &card_idx, &host_pos, &host_idx, &cfg);
    assert!(rep_root.passed, "planted root must be ignored: {:?}", rep_root.failures);
    assert_eq!(rep_root.excluded_root_tris, 1);
    assert_eq!(rep_root.evaluated_card_tris, 0);
    assert_eq!(rep_root.clip_tri_count, 0);

    // Card 2: distal card lying parallel (dihedral = 0 deg) at z = 0.0005m (MUST IGNORE — low dihedral)
    let tan_pos = [[-0.02, -0.02, 0.0005], [0.02, -0.02, 0.0005], [0.0, 0.02, 0.0005]];
    let distal_uv = [[0.0, 0.40], [1.0, 0.40], [0.5, 0.80]];
    let rep_tan = audit_alpha_card_host_clip(&tan_pos, &distal_uv, &card_idx, &host_pos, &host_idx, &cfg);
    assert!(rep_tan.passed, "parallel tangent card must pass");
    assert_eq!(rep_tan.clip_tri_count, 0);

    // Card 3: distal card (uv.y = 0.53 >= 0.20) slicing perpendicularly (90 deg > 55 deg) 4mm into host!
    let clip_pos = [[0.0, -0.02, -0.004], [0.0, 0.02, -0.004], [0.0, 0.0, 0.012]];
    let rep_clip = audit_alpha_card_host_clip(&clip_pos, &distal_uv, &card_idx, &host_pos, &host_idx, &cfg);
    assert!(!rep_clip.passed, "distal high-dihedral host slice must FAIL");
    assert_eq!(rep_clip.evaluated_card_tris, 1);
    assert_eq!(rep_clip.clip_tri_count, 1);
    assert!((rep_clip.max_pen_mm - 4.0).abs() < 0.2, "max_pen_mm={}", rep_clip.max_pen_mm);
    assert_eq!(rep_clip.hotspots[0].defect_class, "alpha_card_host_clip");
    assert_eq!(rep_clip.to_json().get("clip_tri_count").and_then(|v| v.as_u64()), Some(1));
}

#[test]
fn soft_blended_wisp_flanked_by_target_is_excluded_while_opaque_host_pinhole_fails() {
    let (w, h) = (32u32, 32u32);
    let (vp, inv) = make_revz_camera(w, h);
    let d_surf = revz_depth_at_z(&vp, 0.0);
    let n = (w * h) as usize;
    let mut albedo = vec![0u8; n * 4];
    let mut albedo_no_alpha = vec![0u8; n * 4];
    let mut draw_ids = vec![2u32; n];
    let depth = vec![d_surf; n];
    for i in 0..n {
        albedo[i * 4..i * 4 + 4].copy_from_slice(&[36, 28, 24, 255]);
        albedo_no_alpha[i * 4..i * 4 + 4].copy_from_slice(&[225, 195, 170, 255]);
    }
    // Single pixel at (16, 16) flanked on all 4 cardinal sides by dark hair, with host draw_id = 1
    // BUT strongly blended toward dark hair (alpha ~ 0.55) so albedo differs strongly from albedo_no_alpha!
    let p = (16 * w + 16) as usize;
    draw_ids[p] = 1;
    albedo[p * 4..p * 4 + 4].copy_from_slice(&[121, 103, 90, 255]);

    let cfg = TranslucentFringeConfig { target_draw_ids: vec![2], host_draw_ids: vec![1], max_speckle_px: 0, ..Default::default() };
    let rep_wisp = audit_translucent_fringe(w, h, &albedo, &albedo_no_alpha, &draw_ids, &depth, &inv, &cfg);
    assert!(rep_wisp.passed && rep_wisp.edge_speckle_px == 0 && rep_wisp.excluded_wisp_px == 1,
        "soft blended hair wisp must be excluded, got {:?}", rep_wisp.failures);

    // Same pixel exposing bare opaque host skin (albedo == albedo_no_alpha) MUST fail!
    albedo[p * 4..p * 4 + 4].copy_from_slice(&[225, 195, 170, 255]);
    let rep_pin = audit_translucent_fringe(w, h, &albedo, &albedo_no_alpha, &draw_ids, &depth, &inv, &cfg);
    assert!(!rep_pin.passed && rep_pin.edge_speckle_px == 1);
}

#[test]
fn card_host_clip_flags_shallow_real_intersection_and_allows_positive_air_clearance() {
    let host_pos = [[-0.1, -0.1, 0.0], [0.1, -0.1, 0.0], [0.1, 0.1, 0.0], [-0.1, 0.1, 0.0]];
    let host_idx = [0u32, 1, 2, 0, 2, 3];
    let distal_uv = [[0.0, 0.40], [1.0, 0.40], [0.5, 0.80]];
    let card_idx = [0u32, 1, 2];
    let cfg = CardHostClipConfig::default();

    // 1. Shallow-angle (~22 deg < 55 deg) distal card physically intersecting z=0 -> MUST FAIL!
    let shallow_clip = [[0.0, -0.02, -0.003], [0.0, 0.02, -0.003], [0.022, 0.0, 0.006]];
    let rep_shallow = audit_alpha_card_host_clip(&shallow_clip, &distal_uv, &card_idx, &host_pos, &host_idx, &cfg);
    assert!(!rep_shallow.passed && rep_shallow.clip_tri_count == 1, "shallow real intersection must FAIL");
    assert!((rep_shallow.max_pen_mm - 3.0).abs() < 0.2, "pen={}", rep_shallow.max_pen_mm);

    // 2. Non-intersecting positive air clearance at +1.8mm (both parallel AND steep 90 deg) -> MUST PASS!
    let par_clear = [[-0.02, -0.02, 0.0018], [0.02, -0.02, 0.0018], [0.0, 0.02, 0.0018]];
    let steep_clear = [[0.0, -0.02, 0.0018], [0.0, 0.02, 0.0018], [0.0, 0.0, 0.015]];
    assert!(audit_alpha_card_host_clip(&par_clear, &distal_uv, &card_idx, &host_pos, &host_idx, &cfg).passed);
    assert!(audit_alpha_card_host_clip(&steep_clear, &distal_uv, &card_idx, &host_pos, &host_idx, &cfg).passed);

    // 3. Non-intersecting steep stabbing card within < proximity_mm * 0.5 (+0.4mm < 1.0mm) -> MUST FAIL!
    let steep_near = [[0.0, -0.02, 0.0004], [0.0, 0.02, 0.0004], [0.0, 0.0, 0.015]];
    let rep_near = audit_alpha_card_host_clip(&steep_near, &distal_uv, &card_idx, &host_pos, &host_idx, &cfg);
    assert!(!rep_near.passed && rep_near.clip_tri_count == 1);
}
