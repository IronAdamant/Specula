use super::contact_graph::*;
use specula_core::{dmath, Json};

fn make_box(name: &str, lo: [f32; 3], hi: [f32; 3]) -> ContactPartMesh {
    let (x0, y0, z0) = (lo[0], lo[1], lo[2]);
    let (x1, y1, z1) = (hi[0], hi[1], hi[2]);
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0]),
        ([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
        ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0]),
        ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0]),
    ];
    let (mut positions, mut normals, mut indices) = (Vec::with_capacity(24), Vec::with_capacity(24), Vec::with_capacity(36));
    for (verts, n) in faces {
        let base = positions.len() as u32;
        positions.extend_from_slice(&verts);
        normals.extend_from_slice(&[n; 4]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    ContactPartMesh { name: name.to_owned(), positions, normals, indices }
}

fn rotate_part_x(part: &mut ContactPartMesh, deg: f32) {
    let (s, c) = dmath::sin_cos(deg.to_radians());
    let rot = |v: [f32; 3]| [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c];
    for p in &mut part.positions { *p = rot(*p); }
    for n in &mut part.normals { *n = rot(*n); }
}

fn rotate_part_z(part: &mut ContactPartMesh, deg: f32) {
    let (s, c) = dmath::sin_cos(deg.to_radians());
    let rot = |v: [f32; 3]| [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]];
    for p in &mut part.positions { *p = rot(*p); }
    for n in &mut part.normals { *n = rot(*n); }
}

fn make_open_quad_z(name: &str, x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> ContactPartMesh {
    ContactPartMesh {
        name: name.to_owned(),
        positions: vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

#[test]
fn touching_box_on_ground_passes_with_zero_hover_and_zero_tilt() {
    let crate_box = make_box("crate_base", [-0.15, 0.0, -0.15], [0.15, 0.20, 0.15]);
    let cfg = ContactGraphConfig {
        ground_y: Some(0.0),
        expected_contacts: vec![ExpectedContactRule {
            part_a: "crate_base".into(),
            part_b: GROUND_PART_NAME.into(),
            min_contact_pct: 95.0,
            max_gap_mm: 1.0,
            max_pen_mm: 0.5,
            max_support_tilt_deg: Some(1.0),
        }],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[crate_box], &cfg);
    assert!(rep.passed, "seated box on ground must pass: {:?}", rep.failures);
    assert_eq!(rep.pair_count, 1);
    assert!(rep.pins.is_empty());
    let pair = &rep.pairs[0];
    assert_eq!(pair.status, "ok");
    assert!(pair.contact_area_pct >= 99.0, "pct={}", pair.contact_area_pct);
    assert!(pair.mean_gap_mm < 0.05 && pair.max_gap_mm < 0.05);
    assert!(pair.max_pen_mm < 0.05);
    assert!(pair.support_tilt_deg.unwrap_or(99.0) < 0.1);
    assert_eq!(rep.to_json().get("passed").and_then(Json::as_bool), Some(true));
}

#[test]
fn floating_cloth_and_floating_box_fail_with_contact_hover_pins() {
    let host_panel = make_box("chassis_panel", [-0.12, 0.0, -0.10], [0.12, 0.24, 0.0]);
    // Open sheet hovering 22mm (> proximity_band_mm = 12mm!) in front of chassis_panel
    let floating_cover = make_open_quad_z("panel_cover", -0.08, 0.08, 0.04, 0.20, 0.022);
    // Box hovering 25mm above ground
    let floating_tire = make_box("wheel_fr", [0.40, 0.025, -0.10], [0.60, 0.225, 0.10]);

    let cfg = ContactGraphConfig {
        ground_y: Some(0.0),
        proximity_band_mm: 12.0,
        expected_contacts: vec![
            ExpectedContactRule {
                part_a: "panel_cover".into(),
                part_b: "chassis_panel".into(),
                min_contact_pct: 60.0,
                max_gap_mm: 5.0,
                max_pen_mm: 1.0,
                max_support_tilt_deg: None,
            },
            ExpectedContactRule {
                part_a: "wheel_fr".into(),
                part_b: GROUND_PART_NAME.into(),
                min_contact_pct: 80.0,
                max_gap_mm: 2.0,
                max_pen_mm: 0.5,
                max_support_tilt_deg: Some(2.0),
            },
        ],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[host_panel, floating_cover, floating_tire], &cfg);
    assert!(!rep.passed, "hovering parts must fail");
    let cover_pair = rep.pairs.iter().find(|p| p.part_a == "panel_cover" && p.part_b == "chassis_panel").expect("cover pair");
    assert_eq!(cover_pair.status, "hover");
    assert!((cover_pair.mean_gap_mm - 22.0).abs() < 0.5, "mean_gap={}", cover_pair.mean_gap_mm);
    assert_eq!(cover_pair.contact_area_pct, 0.0);

    let tire_pair = rep.pairs.iter().find(|p| p.part_a == "wheel_fr" && p.part_b == GROUND_PART_NAME).expect("tire pair");
    assert_eq!(tire_pair.status, "hover");
    assert!((tire_pair.mean_gap_mm - 25.0).abs() < 0.5, "tire gap={}", tire_pair.mean_gap_mm);
    let hover_pins: Vec<&ContactPin> = rep.pins.iter().filter(|p| p.defect_class == "contact_hover").collect();
    assert_eq!(hover_pins.len(), 2, "expected 2 contact_hover pins, got {:?}", rep.pins);
}

#[test]
fn deep_interpenetration_and_clearance_breach_emit_contact_penetration_pins() {
    let base = make_box("support_block", [-0.10, -0.10, -0.10], [0.10, 0.0, 0.10]);
    // Pushed 15mm down into support_block
    let embedded = make_box("inserted_post", [-0.04, -0.015, -0.04], [0.04, 0.12, 0.04]);
    // Separate neighbor sitting only 2mm away when 5mm clearance is required
    let near_guard = make_box("guard_rail", [0.102, -0.08, -0.08], [0.16, 0.0, 0.08]);

    let cfg = ContactGraphConfig {
        forbidden_penetrations: vec![
            ForbiddenPenRule { part_a: "inserted_post".into(), part_b: "support_block".into(), max_pen_mm: 1.0, min_clearance_mm: 0.0 },
            ForbiddenPenRule { part_a: "guard_rail".into(), part_b: "support_block".into(), max_pen_mm: 0.5, min_clearance_mm: 5.0 },
        ],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[base, embedded, near_guard], &cfg);
    assert!(!rep.passed);
    let emb = rep.pairs.iter().find(|p| p.part_a == "inserted_post" && p.part_b == "support_block").expect("embedded pair");
    assert_eq!(emb.status, "penetration");
    assert!((emb.max_pen_mm - 15.0).abs() < 0.5, "max_pen_mm={}", emb.max_pen_mm);
    assert!(emb.min_signed_mm <= -14.5);

    let pen_pins: Vec<&ContactPin> = rep.pins.iter().filter(|p| p.defect_class == "contact_penetration").collect();
    assert_eq!(pen_pins.len(), 2, "expected penetration + clearance pins, got {:?}", rep.pins);
}

#[test]
fn tilted_sole_on_flat_ground_fails_support_tilt_pin() {
    let mut sole = make_box("support_sole", [-0.05, 0.0, 0.0], [0.05, 0.04, 0.22]);
    rotate_part_x(&mut sole, 12.0);
    // Shift so lowest vertex rests exactly on y = 0
    let min_y = sole.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    for p in &mut sole.positions { p[1] -= min_y; }

    let cfg = ContactGraphConfig {
        ground_y: Some(0.0),
        expected_contacts: vec![ExpectedContactRule {
            part_a: "support_sole".into(),
            part_b: GROUND_PART_NAME.into(),
            min_contact_pct: 10.0,
            max_gap_mm: 60.0,
            max_pen_mm: 0.5,
            max_support_tilt_deg: Some(3.0),
        }],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[sole], &cfg);
    assert!(!rep.passed, "12-degree tilted sole must fail support_tilt");
    let pair = &rep.pairs[0];
    let tilt = pair.support_tilt_deg.expect("tilt reported");
    assert!((tilt - 12.0).abs() < 0.5, "expected ~12 deg tilt, got {tilt}");
    assert_eq!(pair.status, "tilt");
    assert!(rep.pins.iter().any(|p| p.defect_class == "support_tilt"), "missing support_tilt pin: {:?}", rep.pins);
}

#[test]
fn aligned_base_on_20_deg_sloped_terrain_passes() {
    let slope_deg = 20.0f32;
    let (s, c) = dmath::sin_cos(slope_deg.to_radians());
    // Terrain sloped +20 deg about Z: tangent along +X is (cos, sin, 0), upward normal is (-sin, cos, 0)
    let mut trunk_base = make_box("tree_root_base", [-0.15, 0.0, -0.15], [0.15, 0.30, 0.15]);
    rotate_part_z(&mut trunk_base, slope_deg);

    let cfg = ContactGraphConfig {
        ground_y: Some(0.0),
        ground_normal: [-s, c, 0.0],
        expected_contacts: vec![ExpectedContactRule {
            part_a: "tree_root_base".into(),
            part_b: GROUND_PART_NAME.into(),
            min_contact_pct: 95.0,
            max_gap_mm: 1.0,
            max_pen_mm: 0.5,
            max_support_tilt_deg: Some(1.0),
        }],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[trunk_base], &cfg);
    assert!(rep.passed, "base aligned with 20 deg terrain must pass: {:?}", rep.failures);
    let pair = &rep.pairs[0];
    assert_eq!(pair.status, "ok");
    assert!(pair.contact_area_pct >= 99.0);
    assert!(pair.max_gap_mm < 0.1 && pair.max_pen_mm < 0.1);
    assert!(pair.support_tilt_deg.unwrap_or(99.0) < 0.2);
}

#[test]
fn ignore_pairs_and_max_part_cap_are_enforced_cleanly() {
    let a = make_box("part_a", [0.0, 0.0, 0.0], [0.1, 0.1, 0.1]);
    let b = make_box("part_b", [0.02, 0.02, 0.02], [0.12, 0.12, 0.12]);
    let cfg = ContactGraphConfig {
        forbidden_penetrations: vec![ForbiddenPenRule { part_a: "part_a".into(), part_b: "part_b".into(), max_pen_mm: 0.1, min_clearance_mm: 0.0 }],
        ignore_pairs: vec![("part_a".into(), "part_b".into())],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[a, b], &cfg);
    assert!(rep.passed && rep.pair_count == 0, "ignored pair should be skipped");

    let many: Vec<ContactPartMesh> = (0..(MAX_GRAPH_PARTS + 4))
        .map(|i| make_box(&format!("p_{i}"), [i as f32 * 2.0, 0.0, 0.0], [i as f32 * 2.0 + 0.1, 0.1, 0.1]))
        .collect();
    let capped = audit_contact_graph(&many, &ContactGraphConfig::default());
    assert!(!capped.passed);
    assert_eq!(capped.part_count, MAX_GRAPH_PARTS);
    assert!(capped.failures.iter().any(|f| f.contains("MAX_GRAPH_PARTS")));
}

#[test]
fn open_sheet_draped_outside_taller_closed_host_reports_zero_false_penetration() {
    let host = make_box("tall_body", [-0.15, 0.0, -0.10], [0.15, 1.75, 0.10]);
    // Open apron sheet sitting cleanly 8mm in front of +Z face at hip height (y = 0.6..1.0)
    let apron = make_open_quad_z("hip_apron", -0.12, 0.12, 0.60, 1.00, 0.108);
    let cfg = ContactGraphConfig {
        proximity_band_mm: 15.0,
        contact_threshold_mm: 12.0,
        expected_contacts: vec![ExpectedContactRule {
            part_a: "hip_apron".into(),
            part_b: "tall_body".into(),
            min_contact_pct: 90.0,
            max_gap_mm: 12.0,
            max_pen_mm: 0.5,
            max_support_tilt_deg: None,
        }],
        ..ContactGraphConfig::default()
    };
    let rep = audit_contact_graph(&[apron, host], &cfg);
    assert!(rep.passed, "draped open sheet must not get false reverse penetration from tall host: {:?}", rep.failures);
    let pair = &rep.pairs[0];
    assert!(pair.max_pen_mm < 0.05, "max_pen_mm={}", pair.max_pen_mm);
    assert!((pair.mean_gap_mm - 8.0).abs() < 0.5, "mean_gap={}", pair.mean_gap_mm);
}

#[test]
fn closed_host_first_then_open_sheet_is_symmetric_with_zero_false_penetration() {
    let host = make_box("tall_body", [-0.15, 0.0, -0.10], [0.15, 1.75, 0.10]);
    let apron = make_open_quad_z("hip_apron", -0.12, 0.12, 0.60, 1.00, 0.108);
    let cfg_ab = ContactGraphConfig {
        proximity_band_mm: 15.0,
        contact_threshold_mm: 12.0,
        expected_contacts: vec![ExpectedContactRule {
            part_a: "tall_body".into(),
            part_b: "hip_apron".into(),
            min_contact_pct: 90.0,
            max_gap_mm: 12.0,
            max_pen_mm: 0.5,
            max_support_tilt_deg: None,
        }],
        ..ContactGraphConfig::default()
    };
    let rep_ba = audit_contact_graph(&[host.clone(), apron.clone()], &cfg_ab);
    assert!(rep_ba.passed, "host-then-apron order must pass symmetrically: {:?}", rep_ba.failures);
    let p_ba = &rep_ba.pairs[0];
    assert_eq!((p_ba.part_a.as_str(), p_ba.part_b.as_str()), ("tall_body", "hip_apron"));
    assert!(p_ba.max_pen_mm < 0.05, "max_pen_mm={}", p_ba.max_pen_mm);
    assert!((p_ba.mean_gap_mm - 8.0).abs() < 0.5, "mean_gap={}", p_ba.mean_gap_mm);

    let rep_ab = audit_contact_graph(&[apron, host], &cfg_ab);
    assert!((rep_ab.pairs[0].mean_gap_mm - p_ba.mean_gap_mm).abs() < 1e-4);
    assert!((rep_ab.pairs[0].max_pen_mm - p_ba.max_pen_mm).abs() < 1e-4);
}

#[test]
fn nan_ground_y_fails_closed_without_panic() {
    let crate_box = make_box("crate_base", [-0.15, 0.0, -0.15], [0.15, 0.20, 0.15]);
    let cfg = ContactGraphConfig { ground_y: Some(f32::NAN), ..ContactGraphConfig::default() };
    let rep = audit_contact_graph(&[crate_box], &cfg);
    assert!(!rep.passed, "NaN ground_y must fail closed");
    assert!(rep.failures.iter().any(|f| f.contains("non_finite_ground_y")), "failures={:?}", rep.failures);
    let js = rep.to_json().to_string();
    assert!(!js.contains("NaN") && !js.contains("inf"));
}

#[test]
fn far_from_origin_ground_support_tilt_is_accurate_and_centered() {
    let mut flat = make_box("far_flat", [-0.10, 0.0, -0.12], [0.10, 0.08, 0.12]);
    let mut tilted = make_box("far_tilted", [-0.05, 0.0, 0.0], [0.05, 0.04, 0.22]);
    rotate_part_x(&mut tilted, 12.0);
    let min_y = tilted.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    for p in &mut tilted.positions { p[1] -= min_y; }
    for part in [&mut flat, &mut tilted] {
        for p in &mut part.positions { p[0] += 500.0; p[2] -= 300.0; }
    }
    let rep = audit_contact_graph(&[flat, tilted], &ContactGraphConfig { ground_y: Some(0.0), ..Default::default() });
    let t_flat = rep.pairs.iter().find(|p| p.part_a == "far_flat").unwrap().support_tilt_deg.unwrap();
    let t_tilt = rep.pairs.iter().find(|p| p.part_a == "far_tilted").unwrap().support_tilt_deg.unwrap();
    assert!(t_flat < 0.2, "far flat box tilt should be ~0 deg, got {t_flat}");
    assert!((t_tilt - 12.0).abs() < 0.5, "far tilted box tilt should be ~12 deg, got {t_tilt}");
}

#[test]
fn expected_contact_catches_floating_foot_hover_while_allowing_grounded_curved_arch() {
    // Curved sole: heel & ball touch y=0, midfoot arch rises to 10mm (inside 12mm proximity band).
    let make_arch_sole = |y_off: f32| ContactPartMesh {
        name: "arch_foot".into(),
        positions: vec![
            [-0.04, y_off, 0.00], [0.04, y_off, 0.00], [0.04, y_off, 0.08], [-0.04, y_off, 0.08],
            [-0.04, y_off + 0.010, 0.14], [0.04, y_off + 0.010, 0.14],
            [-0.04, y_off, 0.20], [0.04, y_off, 0.20],
        ],
        normals: vec![[0.0, -1.0, 0.0]; 8],
        indices: vec![
            0, 1, 2, 0, 2, 3,   // flat heel at y_off
            3, 2, 5, 3, 5, 4,   // arch rise up to y_off + 10mm
            4, 5, 7, 4, 7, 6,   // ball landing back to y_off
        ],
    };
    let rule = ExpectedContactRule {
        part_a: "arch_foot".into(), part_b: GROUND_PART_NAME.into(),
        min_contact_pct: 40.0, max_gap_mm: 3.5, max_pen_mm: 0.5, max_support_tilt_deg: None,
    };
    let grounded = audit_contact_graph(&[make_arch_sole(0.0)], &ContactGraphConfig {
        ground_y: Some(0.0), expected_contacts: vec![rule.clone()], ..Default::default()
    });
    assert!(grounded.passed, "grounded arched foot must pass tight max_gap_mm: {:?}", grounded.failures);
    assert!(grounded.pairs[0].max_gap_mm > 9.0, "arch peak should remain visible in max_gap_mm: {}", grounded.pairs[0].max_gap_mm);

    // Floating foot lifted 4mm -> MUST fail contact_hover even if min_contact_pct is 0!
    let mut loose_rule = rule;
    loose_rule.min_contact_pct = 0.0;
    let floating = audit_contact_graph(&[make_arch_sole(0.004)], &ContactGraphConfig {
        ground_y: Some(0.0), expected_contacts: vec![loose_rule], ..Default::default()
    });
    assert!(!floating.passed, "floating foot with min_signed_mm > max_gap_mm must fail");
    assert!(floating.pins.iter().any(|p| p.defect_class == "contact_hover"), "pins={:?}", floating.pins);
}
