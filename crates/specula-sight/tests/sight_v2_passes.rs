//! Integration & edge-case test suite for all 6 Phase 6 Superhuman Sight v2 passes:
//! `aov_audit`, `curvature_sight`, `topo_flow_audit`, `macro_audit`, `envelope_audit`,
//! and `frequency_audit`.

use std::collections::BTreeMap;

use specula_asset_ir::{
    AssetIR, GeometryIR, HandleKind, ProvenanceEntry, ProvenanceTableIR, SocketIR, SubmeshIR,
};
use specula_core::{dmath, png, Json};
use specula_sight::{
    audit_aov_channels, audit_curvature_fairness, audit_deformation_envelope, audit_eye_macro,
    audit_hairline_brow_macro, audit_hand_knuckle_macro, audit_mouth_teeth_macro,
    audit_spatial_frequency, audit_topo_flow, compose_aov_sheet, compose_macro_quad_sheet,
    frame_all_macro_cameras, render_five_angle_blueprint, AovChannelSet, BlueprintOptions, Camera,
    EnvelopePoseRow, EyeMacroReport, FrequencyTargetBand, MacroAuditSuite, MacroQuadFrames,
    MouthTeethMacroReport, Projection,
};

fn ortho_cam() -> Camera {
    Camera::look_at(
        [0.0, 0.0, 1.0],
        [0.0; 3],
        [0.0, 1.0, 0.0],
        Projection::Ortho { half_height: 0.1, near: 0.01, far: 5.0 },
    )
}

#[test]
fn macro_eye_and_mouth_audits_distinguish_realistic_vs_defective() {
    let (w, h, cam, asset) = (128u32, 128u32, ortho_cam(), AssetIR::new("macro_face"));

    // Realistic eye: upper-lid shadow, dark pupil, brown stroma, crisp dark limbal ring, corneal catchlight, tear line.
    let mut eye_ok = vec![215u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            let d = ((x as f32 - 64.0) * (x as f32 - 64.0) + (y as f32 - 68.0) * (y as f32 - 68.0)).sqrt();
            let mut col = if y <= 49 { [110, 108, 105, 255] }
                else if d < 6.0 { [18, 18, 20, 255] }
                else if d < 14.0 { [112, 82, 58, 255] }
                else if d <= 18.5 { [28, 24, 22, 255] }
                else { [222, 218, 214, 255] };
            if (x as i32 - 60).abs() <= 2 && (y as i32 - 62).abs() <= 2 { col = [252, 252, 255, 255]; }
            if (87..=92).contains(&y) && (x as i32 - 64).abs() <= 30 { col = [215, 218, 222, 255]; }
            eye_ok[o..o + 4].copy_from_slice(&col);
        }
    }
    let re_ok = audit_eye_macro(&asset, &[], &eye_ok, w, h, &cam, "l");
    assert!(re_ok.passed, "expected eye pass: {}", re_ok.to_json().to_pretty());
    assert!(re_ok.corneal_catchlight_peak >= 240.0 && re_ok.upper_lid_shadow_drop >= 0.25);
    assert!(re_ok.tear_line_spec_luma >= 180.0 && re_ok.limbal_ring_contrast >= 0.50);

    // Flat sticker eye with 3D eyelid gap > 0.6mm fails.
    let mut gap_asset = AssetIR::new("gap_eye");
    gap_asset.geometry = GeometryIR {
        positions: vec![[0.0, 0.0, 0.0], [0.005, 0.0, 0.0], [0.0, 0.005, 0.0], [0.0, 0.0, 0.002], [0.005, 0.0, 0.002], [0.0, 0.005, 0.002]],
        indices: vec![0, 1, 2, 3, 4, 5],
        submeshes: vec![
            SubmeshIR { name: "eye_l".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None },
            SubmeshIR { name: "head_skin".into(), material_index: 0, first_index: 3, index_count: 3, zone_bit: None },
        ],
        ..GeometryIR::default()
    };
    let re_gap = audit_eye_macro(&gap_asset, &gap_asset.geometry.positions, &eye_ok, w, h, &cam, "l");
    assert!(!re_gap.passed && (re_gap.eyelid_cornea_gap_mm - 2.0).abs() < 0.2);
    assert!(!audit_eye_macro(&asset, &[], &vec![140u8; (w * h * 4) as usize], w, h, &cam, "l").passed);

    // Open mouth with 6 tooth crowns, scalloped pink gingiva, dark recessed cavity.
    let mut mouth_open = vec![18u8; (w * h * 4) as usize];
    for y in 34..46 { for x in 32..96 { mouth_open[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[178, 96, 98, 255]); } }
    for x in 32..96 {
        let rel = (x - 32) as f32;
        let cell = 64.0 / 6.0;
        let col = if rel >= cell && (rel % cell) < 1.8 { [60, 48, 46, 255] } else { [228, 224, 215, 255] };
        for y in 46..64 { mouth_open[((y * w + x) * 4) as usize..][..4].copy_from_slice(&col); }
    }
    let rm_open = audit_mouth_teeth_macro(&asset, &[], &mouth_open, w, h, &cam, false);
    assert!(rm_open.passed && rm_open.visible_tooth_crowns == 6 && rm_open.gingiva_contrast >= 0.15 && rm_open.oral_interior_darkness >= 0.85);

    // Neutral closed lips vs red cavity slit leak.
    let lips_ok: Vec<u8> = (0..(w * h)).flat_map(|_| [178u8, 128, 118, 255]).collect();
    assert!(audit_mouth_teeth_macro(&asset, &[], &lips_ok, w, h, &cam, true).passed);
    let mut lips_leak = lips_ok;
    for x in 50..78 { lips_leak[((64 * w + x) * 4) as usize..][..4].copy_from_slice(&[90, 22, 20, 255]); }
    let rm_leak = audit_mouth_teeth_macro(&asset, &[], &lips_leak, w, h, &cam, true);
    assert!(!rm_leak.passed && rm_leak.rest_lip_cavity_leak_px >= 20);
}

#[test]
fn macro_hairline_hand_quad_sheet_and_camera_framers_work() {
    let (w, h, cam) = (128u32, 128u32, ortho_cam());
    let mut hl_ok = vec![20u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 24..104 {
            let v = dmath::round(36.0 + 160.0 * ((y as f32 - 34.0) / 22.0).clamp(0.0, 1.0)) as u8;
            hl_ok[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[v, v.saturating_sub(18), v.saturating_sub(28), 255]);
        }
    }
    let mut a = AssetIR::new("brow_test");
    a.geometry = GeometryIR {
        positions: vec![[0.0, 0.0, 0.0], [0.02, 0.0, 0.0], [0.0, 0.02, 0.0], [0.0, 0.0, 0.001], [0.01, 0.0, 0.005], [0.0, 0.01, 0.005]],
        indices: vec![0, 1, 2, 3, 4, 5],
        submeshes: vec![
            SubmeshIR { name: "head_skin".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None },
            SubmeshIR { name: "brows".into(), material_index: 0, first_index: 3, index_count: 3, zone_bit: None },
        ],
        ..GeometryIR::default()
    };
    let pos_ok = a.geometry.positions.clone();
    let rh_ok = audit_hairline_brow_macro(&a, &pos_ok, &hl_ok, w, h, &cam);
    assert!(rh_ok.passed && rh_ok.hairline_alpha_ramp_px >= 12.0 && rh_ok.silhouette_spike_count == 0 && rh_ok.brow_root_max_float_mm <= 1.2);

    // Stray poking silhouette card spike + floating brow (>3mm) must fail.
    let mut hl_bad = hl_ok.clone();
    for y in 60..64 { for x in 10..24 { hl_bad[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[190, 160, 140, 255]); } }
    let mut pos_bad = pos_ok.clone();
    for p in &mut pos_bad[3..6] { p[2] += 0.006; }
    let rh_bad = audit_hairline_brow_macro(&a, &pos_bad, &hl_bad, w, h, &cam);
    assert!(!rh_bad.passed && rh_bad.silhouette_spike_count >= 1 && rh_bad.brow_root_max_float_mm > 5.0);

    // Arched hand knuckles + dorsal tendon relief vs flat slab with dark thumb-web seam.
    let mut hand_ok = vec![20u8; (w * h * 4) as usize];
    for y in 0..h { for x in 24..104 {
        let dx = (x as f32 - 64.0) / 40.0;
        if (y as f32) >= 22.0 + 18.0 * dx * dx {
            let r = dmath::round(176.0 + dmath::sin(x as f32 * 0.45) * 26.0).clamp(110.0, 230.0) as u8;
            hand_ok[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[r, r.saturating_sub(24), r.saturating_sub(36), 255]);
        }
    }}
    let rhand_ok = audit_hand_knuckle_macro(&AssetIR::new("hand"), &[], &hand_ok, w, h, &cam, "r");
    assert!(rhand_ok.passed && rhand_ok.knuckle_arch_monotonic && rhand_ok.dorsal_tendon_contrast >= 0.08 && rhand_ok.thumb_web_seam_dark_ratio <= 0.01);

    let mut hand_bad = hand_ok.clone();
    for y in 72..120 { for x in 32..80 { hand_bad[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[24, 24, 24, 255]); } }
    let rhand_bad = audit_hand_knuckle_macro(&AssetIR::new("hand"), &[], &hand_bad, w, h, &cam, "r");
    assert!(!rhand_bad.passed && rhand_bad.thumb_web_seam_dark_ratio > 0.10);

    let suite = MacroAuditSuite::new(EyeMacroReport::default(), MouthTeethMacroReport::default(), rh_ok, rhand_ok);
    let frames = MacroQuadFrames { width: w, height: h, eye_rgba: &hl_ok, mouth_rgba: &hl_ok, hairline_rgba: &hl_ok, hand_rgba: &hand_ok };
    let (q1, q2) = (compose_macro_quad_sheet(&frames, Some(&suite), 128), compose_macro_quad_sheet(&frames, Some(&suite), 128));
    assert_eq!(q1.rgba, q2.rgba);
    let dec = png::decode(&q1.to_png()).expect("valid quad PNG");
    assert_eq!((dec.width, dec.height), (256, 278));
    assert_eq!(suite.to_json().get("all_passed").and_then(Json::as_bool), Some(false));
    let rig = frame_all_macro_cameras(&a, &pos_ok);
    assert!(rig.eye.eye[2] > rig.eye.target[2] && rig.mouth.eye[2] > rig.mouth.target[2]);
}

#[test]
fn sight_v2_empty_and_boundary_edge_cases_are_safe_and_deterministic() {
    let empty = AssetIR::new("empty");
    let cam = ortho_cam();

    let empty_aov = AovChannelSet { width: 0, height: 0, albedo: &[], normal: &[], roughness: &[], cavity_ao: &[], diffuse_sss: &[], specular: &[] };
    assert!(!audit_aov_channels(&empty, &[], &empty_aov, &cam).passed_aov_gate);
    assert!(!compose_aov_sheet(&empty_aov, 64).to_png().is_empty());

    assert!(!audit_curvature_fairness(&empty, &[]).passed_fairness_gate);
    assert!(audit_topo_flow(&empty, &[]).passed_topo_flow_gate);
    assert!(audit_deformation_envelope(&empty, &[], &[]).all_passed);
    assert!(!render_five_angle_blueprint(&empty, &[], &BlueprintOptions { tile_size: 96, ..BlueprintOptions::default() }).to_png().is_empty());

    let freq_empty = audit_spatial_frequency(&[], 0, 0, None, FrequencyTargetBand::photographic_skin());
    assert!(!freq_empty.passed_frequency_gate && freq_empty.plasticity_score_0_100 == 100.0);

    // Neck collar pole necklace (>8 poles on face.neck) fails topo-flow pole gate.
    let (mut neck, mut pn, mut idx) = (AssetIR::new("neck"), Vec::new(), Vec::new());
    for k in 0..10 {
        let (cx, b) = (k as f32 * 0.04, pn.len() as u32);
        pn.push([cx, 0.0, 0.0]);
        for i in 0..5 { let (s, c) = dmath::sin_cos((i as f32 / 5.0) * 2.0 * core::f32::consts::PI); pn.push([cx + 0.012 * c, 0.012 * s, 0.0]); }
        for i in 0..5u32 { idx.extend_from_slice(&[b, b + 1 + i, b + 1 + (i + 1) % 5]); }
    }
    neck.geometry.positions = pn.clone();
    neck.geometry.indices = idx;
    neck.provenance = Some(ProvenanceTableIR {
        entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("loop::face.neck".into()),
            triangle_ranges: vec![(0, 50)], vertex_ranges: vec![], triangle_count: 50, vertex_count: 60,
        }],
    });
    let r_neck = audit_topo_flow(&neck, &pn);
    assert_eq!(r_neck.pole_zone_audit.neck_collar_pole_count, 10);
    assert!(!r_neck.pole_zone_audit.passed_pole_zone_gate);

    // Envelope with single empty pose slice stays well-defined.
    let single = [EnvelopePoseRow::new("neutral", &[], 5.0, 0.95)];
    let mut sock_asset = empty;
    sock_asset.sockets.push(SocketIR {
        name: "head.mouth.stomion".into(), parent_joint: None, position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new(),
    });
    assert!(audit_deformation_envelope(&sock_asset, &[], &single).all_passed);
}
