#![forbid(unsafe_code)]

use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_sight::{
    audit_character_seams, audit_live_scene_semantic_optical, audit_part_pair,
    audit_semantic_optical, compare_against_reference, default_human_rules, diff_calipers,
    evaluate_contours, evaluate_temporal_motion, frame_target_camera, parse_live_pose_snapshot,
    skin_positions_live, CaliperEntry, CaliperReport, JointOverride, MetricRule, PoseSpec,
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

#[test]
fn upgrade1_live_pose_snapshot_and_multi_actor_semantic_audit() {
    let (p_body, i_body) = quad(0.0, 0.10, 0.14, 0.0, 0);
    let mut body = AssetIR::new("hero");
    body.materials.push(MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() });
    body.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; 4],
        positions: p_body,
        indices: i_body,
        submeshes: vec![SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None }],
        ..GeometryIR::default()
    };
    let (p_prop, i_prop) = quad(0.0, 0.03, 0.14, 0.0, 0);
    let mut prop = AssetIR::new("spear");
    prop.materials.push(MaterialSlotIR { name: "bronze".into(), ..MaterialSlotIR::default() });
    prop.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; 4],
        positions: p_prop,
        indices: i_prop,
        submeshes: vec![SubmeshIR { name: "spear_shaft".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None }],
        ..GeometryIR::default()
    };

    let snap = specula_core::Json::parse(r#"{
      "schema": "specula.pose_snapshot.v1",
      "time_s": 0.25,
      "entities": [
        { "id": 1, "name": "hero", "recipe": "recipes/hero.json", "world_mat": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1], "skin_matrices": [], "morph_weights": {} },
        { "id": 2, "name": "spear", "recipe": "recipes/spear.json", "world_mat": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0.04,0,0.02,1], "skin_matrices": [], "morph_weights": {} }
      ]
    }"#).expect("parse pose snapshot");
    let ents = parse_live_pose_snapshot(&snap);
    assert_eq!(ents.len(), 2);
    let wb = skin_positions_live(&body, &ents[0].skin_matrices, ents[0].world_mat);
    let wp = skin_positions_live(&prop, &ents[1].skin_matrices, ents[1].world_mat);

    let (w, h) = (96u32, 96u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            // Textured skin pattern (checker micro-texture) vs glossy specular pixel highlight.
            let tex = if (x + y) % 2 == 0 { 16 } else { 0 };
            let r = (150 + tex).min(255) as u8;
            let g = (112 + tex).min(255) as u8;
            let b = (92 + tex).min(255) as u8;
            rgba[o..o + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    let frame = RealtimeFrame { width: w, height: h, rgba: &rgba, caption: "live_multi" };
    let rep = audit_live_scene_semantic_optical(&[(&body, &wb), (&prop, &wp)], frame, [0.0, 0.0, 0.45], [0.0, 0.0, 0.0], 45.0);
    assert!(rep.skin_pixel_count > 400);
    assert!(rep.prop_pixel_count > 100);
    assert!(rep.skin_micro_texture > 8.0, "checker micro-texture must register > 8.0, got {}", rep.skin_micro_texture);
    assert!(rep.skin_mean_saturation > 0.25, "skin sat={}", rep.skin_mean_saturation);
}

#[test]
fn upgrade2_seam_audit_separates_inner_lining_and_detects_host_poke_through() {
    // Skin at z=0 (+Z normal); outer cloth shell at z=-0.003 (host skin pokes +3 mm OUT through cloth!);
    // plus an intentional inner lining face at z=-0.005 with -Z normal (reversed winding).
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let (p_skin, i_skin) = quad(0.0, 0.062, 0.062, 0.0, 0);
    let (p_outer, i_outer) = quad(-0.003, 0.06, 0.06, 0.0, 4);
    let (p_inner, _) = quad(-0.005, 0.06, 0.06, 0.0, 8);
    // Reversed winding for inner lining -> -Z normal!
    let i_inner = vec![8, 10, 9, 8, 11, 10];
    positions.extend(p_skin);
    positions.extend(p_outer);
    positions.extend(p_inner);
    indices.extend(i_skin);
    indices.extend(i_outer);
    indices.extend(i_inner);

    let mut ir = AssetIR::new("lining_test");
    ir.materials.push(MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() });
    ir.materials.push(MaterialSlotIR { name: "cloth".into(), ..MaterialSlotIR::default() });
    ir.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; positions.len()],
        positions: positions.clone(),
        indices,
        submeshes: vec![
            SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None },
            SubmeshIR { name: "loincloth".into(), material_index: 1, first_index: 6, index_count: 12, zone_bit: None },
        ],
        ..GeometryIR::default()
    };

    let rep = audit_part_pair(&ir, &positions, "cloth_over_skin", |sn, _| sn.contains("cloth"), |sn, _| sn == "body", None);
    assert_eq!(rep.outer_sample_count, 4);
    assert_eq!(rep.inner_lining_count, 4);
    assert!(rep.outer_buried_pct > 90.0, "outer shell buried={}", rep.outer_buried_pct);
    assert!(rep.host_poking_out_pct > 50.0, "host skin poking out={}", rep.host_poking_out_pct);
    assert!(rep.host_max_poke_mm > 2.5, "host max poke={}", rep.host_max_poke_mm);
}

#[test]
fn upgrade4_temporal_sight_catches_mid_motion_strain_and_acceleration_pop() {
    use specula_asset_ir::{JointIR, SkeletonIR, SkinWeightsIR};
    let (positions, indices) = quad(0.0, 0.05, 0.05, 0.0, 0);
    let mut inv = [0.0f32; 16];
    inv[0] = 1.0; inv[5] = 1.0; inv[10] = 1.0; inv[15] = 1.0;
    let mut ir = AssetIR::new("temporal_test");
    ir.materials.push(MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() });
    ir.geometry = GeometryIR {
        normals: vec![[0.0, 0.0, 1.0]; 4],
        positions,
        indices,
        submeshes: vec![SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None }],
        skin: Some(SkinWeightsIR::Four {
            joints: vec![[0, 0, 0, 0], [0, 0, 0, 0], [1, 0, 0, 0], [1, 0, 0, 0]],
            weights: vec![[1.0, 0.0, 0.0, 0.0]; 4],
        }),
        ..GeometryIR::default()
    };
    ir.skeleton = Some(SkeletonIR {
        joints: vec![
            JointIR { name: "root".into(), parent: None, bind_translation: [0.0; 3], bind_rotation: [0.0, 0.0, 0.0, 1.0], bind_scale: [1.0; 3], inverse_bind_matrix: inv, tail_hint: None },
            JointIR { name: "top".into(), parent: Some(0), bind_translation: [0.0; 3], bind_rotation: [0.0, 0.0, 0.0, 1.0], bind_scale: [1.0; 3], inverse_bind_matrix: inv, tail_hint: None },
        ],
    });
    let mk_pose = |name: &str, dy: f32| {
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("top".into(), JointOverride { translation: [0.0, dy, 0.0], rotation_euler_deg: [0.0; 3], scale: [1.0; 3] });
        PoseSpec { name: name.into(), overrides }
    };
    // Frame 1 suddenly spikes +40 mm then snaps back at Frame 2 -> huge strain & acceleration pop!
    let frames = vec![mk_pose("f0", 0.0), mk_pose("f1_pop", 0.040), mk_pose("f2", 0.0)];
    let rep = evaluate_temporal_motion(&ir, &frames, None);
    assert_eq!(rep.frame_count, 3);
    assert!(rep.peak_edge_strain_pct > 30.0, "strain={}", rep.peak_edge_strain_pct);
    assert!(rep.peak_vertex_accel_mm > 60.0, "accel pop={}", rep.peak_vertex_accel_mm);
    assert_eq!(rep.worst_strain_frame, 1);
    assert_eq!(rep.worst_accel_frame, 1);
}

#[test]
fn upgrade5_reference_sight_scores_perfect_match_vs_widened_mismatch() {
    let make_rect = |w: u32, h: u32, rx0: u32, rx1: u32, ry0: u32, ry1: u32, bg: [u8; 3], fg: [u8; 3]| {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let o = ((y * w + x) * 4) as usize;
                let c = if x >= rx0 && x <= rx1 && y >= ry0 && y <= ry1 { fg } else { bg };
                rgba[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        rgba
    };
    // Dark-studio render vs white-paper reference of identical silhouette proportions -> IoU ~ 1.0!
    let dark_ren = make_rect(128, 128, 40, 88, 16, 112, [22, 24, 30], [180, 140, 115]);
    let paper_ref = make_rect(160, 160, 50, 110, 20, 140, [252, 252, 252], [45, 45, 45]);
    let wide_ren = make_rect(128, 128, 22, 106, 16, 112, [22, 24, 30], [180, 140, 115]);

    let r_match = compare_against_reference(
        RealtimeFrame { width: 128, height: 128, rgba: &dark_ren, caption: "ren" },
        RealtimeFrame { width: 160, height: 160, rgba: &paper_ref, caption: "ref" },
        Some(235.0),
    );
    let r_wide = compare_against_reference(
        RealtimeFrame { width: 128, height: 128, rgba: &wide_ren, caption: "wide" },
        RealtimeFrame { width: 160, height: 160, rgba: &paper_ref, caption: "ref" },
        Some(235.0),
    );
    assert!(r_match.silhouette_iou > 0.92, "expected near-1.0 IoU across dark/white backgrounds, got {}", r_match.silhouette_iou);
    assert!(r_match.hausdorff_p95_mm.unwrap_or(99.0) < 8.0);
    assert!(r_wide.silhouette_iou < 0.72, "widened mismatch should drop IoU, got {}", r_wide.silhouette_iou);
    assert!(r_wide.aspect_ratio_delta_pct > 50.0, "aspect delta={}", r_wide.aspect_ratio_delta_pct);

    // Dual-tone studio (dark blue wall top half + brown floor bottom half) must segment ONLY the subject!
    let mut dual_bg = vec![0u8; (128 * 128 * 4) as usize];
    for y in 0..128usize {
        for x in 0..128usize {
            let o = (y * 128 + x) * 4;
            let in_subj = (44..=84).contains(&x) && (16..=112).contains(&y);
            let c = if in_subj {
                [185u8, 140, 110]
            } else if y < 78 {
                [34, 40, 50]
            } else {
                [102, 84, 58]
            };
            dual_bg[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let r_dual = compare_against_reference(
        RealtimeFrame { width: 128, height: 128, rgba: &dual_bg, caption: "dual" },
        RealtimeFrame { width: 160, height: 160, rgba: &paper_ref, caption: "ref" },
        Some(235.0),
    );
    assert!(r_dual.aspect_ratio_rendered < 0.55, "dual-tone studio leaked frame bg: aspect={}", r_dual.aspect_ratio_rendered);
    assert!(r_dual.silhouette_iou > 0.78, "dual-tone IoU={}", r_dual.silhouette_iou);
}
