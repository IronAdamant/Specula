#![forbid(unsafe_code)]

use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_sight::{
    audit_character_seams, audit_part_pair, audit_semantic_optical, default_human_rules,
    diff_calipers, evaluate_contours, frame_target_camera, CaliperEntry, CaliperReport, MetricRule,
    RealtimeFrame,
};

fn quad(z: f32, hx: f32, hy: f32, cy: f32, base: u32) -> (Vec<[f32; 3]>, Vec<u32>) {
    let pos = vec![
        [-hx, cy - hy, z],
        [hx, cy - hy, z],
        [hx, cy + hy, z],
        [-hx, cy + hy, z],
    ];
    let idx = vec![base, base + 1, base + 2, base, base + 2, base + 3];
    (pos, idx)
}

#[test]
fn pillar1_semantic_optical_segments_eye_teeth_and_skin_without_rgb_bias() {
    // Skin plane at z=0, dark shadowed eye quad at z=0.01 (upper shadow vs lower bounce),
    // and enamel teeth quad at z=0.01 below it.
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut submeshes = Vec::new();

    let (p_skin, i_skin) = quad(0.0, 0.14, 0.16, 0.0, 0);
    positions.extend(p_skin);
    indices.extend(i_skin);
    submeshes.push(SubmeshIR {
        name: "head_skin".into(),
        material_index: 0,
        first_index: 0,
        index_count: 6,
        zone_bit: None,
    });

    let (p_eye, i_eye) = quad(0.01, 0.05, 0.04, 0.05, 4);
    positions.extend(p_eye);
    indices.extend(i_eye);
    submeshes.push(SubmeshIR {
        name: "eye_l".into(),
        material_index: 1,
        first_index: 6,
        index_count: 6,
        zone_bit: None,
    });

    let (p_teeth, i_teeth) = quad(0.01, 0.05, 0.025, -0.06, 8);
    positions.extend(p_teeth);
    indices.extend(i_teeth);
    submeshes.push(SubmeshIR {
        name: "teeth_upper".into(),
        material_index: 2,
        first_index: 12,
        index_count: 6,
        zone_bit: None,
    });

    let mut ir = AssetIR::new("semantic_test");
    ir.materials.push(MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() });
    ir.materials.push(MaterialSlotIR { name: "eye".into(), ..MaterialSlotIR::default() });
    ir.materials.push(MaterialSlotIR { name: "teeth".into(), ..MaterialSlotIR::default() });
    ir.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; positions.len()],
        positions: positions.clone(),
        indices,
        submeshes,
        ..GeometryIR::default()
    };

    // Synthetic 128x128 RGBA8 frame: upper half of eye shadowed (luma ~55), lower half brighter (~110),
    // teeth bright (~215), skin mid (~145). Notice eye is <120 everywhere (old heuristic failed!).
    let (w, h) = (128u32, 128u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            // Upper region is shadowed eye band, mid-upper is lit eye band, lower is teeth/skin.
            let rgb = if y < 44 {
                [52, 54, 58]
            } else if y < 68 {
                [108, 112, 116]
            } else if y > 76 && y < 104 {
                [215, 212, 204]
            } else {
                [160, 128, 110]
            };
            rgba[o..o + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    let frame = RealtimeFrame { width: w, height: h, rgba: &rgba, caption: "synthetic_portrait" };
    let r1 = audit_semantic_optical(&ir, &positions, frame, [0.0, 0.0, 0.45], [0.0, 0.0, 0.0], 45.0);
    let r2 = audit_semantic_optical(&ir, &positions, frame, [0.0, 0.0, 0.45], [0.0, 0.0, 0.0], 45.0);

    assert_eq!(r1.to_json().to_string(), r2.to_json().to_string(), "deterministic");
    assert!(r1.skin_pixel_count > 1000, "skin px={}", r1.skin_pixel_count);
    assert!(r1.eye_pixel_count > 200, "eye px={}", r1.eye_pixel_count);
    assert!(r1.teeth_pixel_count > 100, "teeth px={}", r1.teeth_pixel_count);
    let ratio = r1.eye_upper_shadow_ratio.expect("eye shadow ratio must emit even under dark sclera");
    assert!(ratio < 0.70, "expected strong upper eye cast shadow ratio < 0.70, got {ratio}");
    assert!(r1.teeth_mean_luma.unwrap_or(0.0) > 180.0);
    assert!(r1.per_submesh.contains_key("eye_l"));
    assert!(r1.per_submesh.contains_key("teeth_upper"));
}

#[test]
fn pillar2_seam_audit_detects_buried_vs_floating_parts() {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let (p_skin, i_skin) = quad(0.0, 0.10, 0.10, 0.0, 0);
    let (p_brow_buried, i_brow) = quad(-0.004, 0.04, 0.02, 0.02, 4);
    let (p_hair_float, i_hair) = quad(0.008, 0.05, 0.03, 0.05, 8);
    positions.extend(p_skin);
    positions.extend(p_brow_buried);
    positions.extend(p_hair_float);
    indices.extend(i_skin);
    indices.extend(i_brow);
    indices.extend(i_hair);

    let mut ir = AssetIR::new("seam_test");
    ir.materials.push(MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() });
    ir.materials.push(MaterialSlotIR { name: "beard".into(), ..MaterialSlotIR::default() });
    ir.materials.push(MaterialSlotIR { name: "hair".into(), ..MaterialSlotIR::default() });
    ir.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; positions.len()],
        positions: positions.clone(),
        indices,
        submeshes: vec![
            SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None },
            SubmeshIR { name: "brow_cards".into(), material_index: 1, first_index: 6, index_count: 6, zone_bit: None },
            SubmeshIR { name: "hair_cards".into(), material_index: 2, first_index: 12, index_count: 6, zone_bit: None },
        ],
        ..GeometryIR::default()
    };

    let brow = audit_part_pair(
        &ir,
        &positions,
        "brows_over_skin",
        |sn, _| sn.contains("brow"),
        |sn, _| sn == "body",
        None,
    );
    assert!(brow.buried_pct > 90.0, "expected buried brows, got {}", brow.buried_pct);
    assert!(brow.max_penetration_mm > 3.5, "got {}", brow.max_penetration_mm);

    let seams = audit_character_seams(&ir, &positions);
    let hair = seams.iter().find(|s| s.pair_name == "hair_over_skin").expect("hair seam");
    assert_eq!(hair.buried_pct, 0.0);
    assert!(hair.mean_signed_clear_mm > 7.0, "got {}", hair.mean_signed_clear_mm);
}

#[test]
fn pillar3_camera_framing_evades_blocking_occluder_on_posed_mesh() {
    // Target at origin; solid blocker wall right in front of preferred +Z camera at z = +0.25.
    let (p_wall, i_wall) = quad(0.25, 0.20, 0.20, 0.0, 0);
    let mut ir = AssetIR::new("occluder_test");
    ir.materials.push(MaterialSlotIR { name: "blocker".into(), ..MaterialSlotIR::default() });
    ir.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; 4],
        positions: p_wall.clone(),
        indices: i_wall,
        submeshes: vec![SubmeshIR {
            name: "wall".into(),
            material_index: 0,
            first_index: 0,
            index_count: 6,
            zone_bit: None,
        }],
        ..GeometryIR::default()
    };

    let framed = frame_target_camera(&ir, &p_wall, [0.0, 0.0, 0.0], 0.08, [0.0, 0.0, 1.0], 35.0, 0.55);
    assert_eq!(framed.occluded_pct, 0.0, "solver should evade front blocker: {framed:?}");
    assert!(
        framed.azimuth_shift_deg.abs() > 1.0 || framed.elev_shift_deg.abs() > 1.0,
        "camera should have shifted away from occluded +Z direction"
    );
}

#[test]
fn pillar4_contour_sight_detects_symmetry_and_seeded_asymmetry() {
    let mut sym_pts = Vec::new();
    let mut asym_pts = Vec::new();
    for i in 0..24 {
        let y = i as f32 * 0.02;
        let r = 0.10 + 0.02 * specula_core::dmath::sin(i as f32 * 0.3);
        sym_pts.push([-r, y, 0.08]);
        sym_pts.push([r, y, -0.08]);
        asym_pts.push([-r, y, 0.08]);
        let r_bad = if i == 12 { r + 0.045 } else { r };
        asym_pts.push([r_bad, y, -0.08]);
    }
    let ir = AssetIR::new("contour_test");
    let c_sym = evaluate_contours(&ir, &sym_pts, None, 16);
    let c_asym = evaluate_contours(&ir, &asym_pts, None, 16);
    assert!(c_sym.front_sym_rms_mm < 0.5, "clean sym rms={}", c_sym.front_sym_rms_mm);
    assert!(c_asym.front_sym_max_mm > 30.0, "seeded asym max={}", c_asym.front_sym_max_mm);
    assert!(c_asym.front_max_kink_deg > c_sym.front_max_kink_deg);
}

#[test]
fn pillar5_regression_diff_flags_bound_and_drift_regressions() {
    let base = CaliperReport {
        calipers: vec![
            CaliperEntry { name: "brow_buried_pct".into(), measured_mm: 0.0, target_mm: None, delta_mm: None },
            CaliperEntry { name: "temporal_fossa_recess_mm".into(), measured_mm: 3.5, target_mm: None, delta_mm: None },
        ],
        ..CaliperReport::default()
    };
    let regressed = CaliperReport {
        calipers: vec![
            CaliperEntry { name: "brow_buried_pct".into(), measured_mm: 14.0, target_mm: None, delta_mm: None },
            CaliperEntry { name: "temporal_fossa_recess_mm".into(), measured_mm: -2.0, target_mm: None, delta_mm: None },
        ],
        ..CaliperReport::default()
    };
    let rules = vec![
        MetricRule { name: "brow_buried_pct".into(), min: Some(0.0), max: Some(5.0), max_drift: Some(3.0) },
        MetricRule { name: "temporal_fossa_recess_mm".into(), min: Some(0.5), max: Some(12.0), max_drift: Some(2.0) },
    ];
    let rep = diff_calipers(Some(&base), &regressed, &rules);
    assert!(!rep.passed);
    assert!(rep.alerts.len() >= 4, "expected min/max + drift alerts, got {:?}", rep.alerts);
    assert!(!default_human_rules().is_empty());
}
