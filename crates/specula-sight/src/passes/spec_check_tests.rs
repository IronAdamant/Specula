use std::collections::BTreeMap;

use super::spec_check::*;
use specula_core::Json;

fn build_rover_subject() -> SpecSubjectMesh {
    // Domain-agnostic test vehicle/rover geometry:
    // - frame box: x in [-0.20, 0.20] (400mm), y in [0.10, 0.30] (200mm), z in [-0.40, 0.40] (800mm)
    // - wheel_fl box: x in [-0.30, -0.212] (12mm gap from frame!), y in [0.0, 0.20], z in [0.20, 0.36]
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut add_box = |lo: [f32; 3], hi: [f32; 3]| -> Vec<usize> {
        let base = positions.len();
        let (x0, y0, z0, x1, y1, z1) = (lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]);
        let corners = [
            [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
            [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
        ];
        positions.extend_from_slice(&corners);
        let b = base as u32;
        let tris = [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7,
            0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6,
            0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5,
        ];
        indices.extend(tris.iter().map(|&t| b + t));
        (base..base + 8).collect()
    };

    let frame_v = add_box([-0.20, 0.10, -0.40], [0.20, 0.30, 0.40]);
    let wheel_v = add_box([-0.30, 0.00, 0.20], [-0.212, 0.20, 0.36]);

    // Loop subset: top-front rim of frame (y = 0.30, z = 0.40 -> vertices 6, 7)
    let arch_loop = vec![frame_v[6], frame_v[7]];
    // Intersection subset: lower tire contact patch on axle_fl (y = 0.0 -> wheel_v[0, 1, 4, 5])
    let wheel_axle_v = vec![wheel_v[0], wheel_v[1], wheel_v[4], wheel_v[5]];

    let mut landmarks = BTreeMap::new();
    landmarks.insert("nose_sensor".into(), [0.0, 0.20, 0.40]);
    landmarks.insert("tail_beacon".into(), [0.0, 0.20, -0.40]);

    let mut bones = BTreeMap::new();
    bones.insert("hub_origin".into(), [0.0, 0.20, 0.0]);
    bones.insert("mast_tip".into(), [0.0, 0.60, 0.0]);
    bones.insert("axle_fl".into(), [-0.256, 0.10, 0.28]);

    let mut part_verts = BTreeMap::new();
    part_verts.insert("frame".into(), frame_v);
    part_verts.insert("wheel_fl".into(), wheel_v);

    let mut loop_verts = BTreeMap::new();
    loop_verts.insert("front_roof_rail".into(), arch_loop);

    let mut part_bone_verts = BTreeMap::new();
    part_bone_verts.insert(("wheel_fl".into(), "axle_fl".into()), wheel_axle_v);

    SpecSubjectMesh {
        name: "rover_chassis".into(),
        positions,
        indices,
        landmarks,
        bones,
        part_verts,
        loop_verts,
        loop_tris: BTreeMap::new(),
        part_bone_verts,
    }
}

#[test]
fn endpoint_grammar_resolves_all_six_forms_and_rejects_invalid() {
    let sub = build_rover_subject();

    let lm = resolve_endpoint(&sub, "landmark:nose_sensor").expect("landmark");
    assert_eq!(lm.point, [0.0, 0.20, 0.40]);

    let bn = resolve_endpoint(&sub, "bone:mast_tip").expect("bone");
    assert_eq!(bn.point, [0.0, 0.60, 0.0]);

    let py = resolve_endpoint(&sub, "part:wheel_fl:min_y").expect("part:min_y");
    assert!((py.point[1] - 0.0).abs() < 1e-6 && py.vertices.len() == 8);

    let px = resolve_endpoint(&sub, "part:frame:max_x").expect("part:max_x");
    assert!((px.point[0] - 0.20).abs() < 1e-6);

    let pc = resolve_endpoint(&sub, "part:frame").expect("part centroid");
    assert!((pc.point[0]).abs() < 1e-6 && (pc.point[1] - 0.20).abs() < 1e-6 && (pc.point[2]).abs() < 1e-6);

    let lp = resolve_endpoint(&sub, "loop:front_roof_rail:centroid").expect("loop");
    assert!((lp.point[1] - 0.30).abs() < 1e-6 && (lp.point[2] - 0.40).abs() < 1e-6 && lp.vertices.len() == 2);

    let pb = resolve_endpoint(&sub, "part:wheel_fl@bone:axle_fl:min_y").expect("part@bone");
    assert!((pb.point[1] - 0.0).abs() < 1e-6 && pb.vertices.len() == 4);

    let pt = resolve_endpoint(&sub, "point:0.25, 0.50, -0.10").expect("point");
    assert_eq!(pt.point, [0.25, 0.50, -0.10]);

    assert!(resolve_endpoint(&sub, "landmark:missing").is_err());
    assert!(resolve_endpoint(&sub, "unknown:foo").is_err());
    assert!(resolve_endpoint(&sub, "point:1.0,2.0").is_err());
}

#[test]
fn all_five_rule_kinds_parse_from_json_and_evaluate_pass_and_fail() {
    let sub = build_rover_subject();
    let doc = Json::obj([
        ("name", Json::from("rover_v1")),
        ("rules", Json::arr([
            Json::obj([
                ("id", Json::from("D1")), ("label", Json::from("wheelbase_len")),
                ("kind", Json::from("distance_mm")),
                ("a", Json::from("landmark:nose_sensor")), ("b", Json::from("landmark:tail_beacon")),
                ("target_mm", Json::from(800.0)), ("tol_mm", Json::from(2.0)),
            ]),
            Json::obj([
                ("id", Json::from("S1")), ("label", Json::from("frame_width_x")),
                ("kind", Json::from("axis_span_mm")),
                ("target", Json::from("part:frame")), ("axis", Json::from("x")),
                ("target_mm", Json::from(400.0)), ("tol_mm", Json::from(1.0)),
            ]),
            Json::obj([
                ("id", Json::from("A1")), ("label", Json::from("mast_pitch_deg")),
                ("kind", Json::from("angle_deg")),
                ("a", Json::from("bone:mast_tip")), ("vertex", Json::from("bone:hub_origin")),
                ("b", Json::from("landmark:nose_sensor")),
                ("target_deg", Json::from(90.0)), ("tol_deg", Json::from(0.5)),
            ]),
            Json::obj([
                ("id", Json::from("R1")), ("label", Json::from("mast_to_length_ratio")),
                ("kind", Json::from("ratio")),
                ("num_a", Json::from("bone:hub_origin")), ("num_b", Json::from("bone:mast_tip")),
                ("den_a", Json::from("landmark:tail_beacon")), ("den_b", Json::from("landmark:nose_sensor")),
                ("target", Json::from(0.5)), ("tol", Json::from(0.01)),
            ]),
            Json::obj([
                ("id", Json::from("G1")), ("label", Json::from("wheel_frame_gap")),
                ("kind", Json::from("surface_gap_mm")),
                ("a", Json::from("part:wheel_fl")), ("b", Json::from("part:frame")),
                ("min_mm", Json::from(10.0)), ("max_mm", Json::from(15.0)),
            ]),
        ])),
    ]);

    let sheet = SpecSheetV1::from_json(&doc).expect("valid SpecSheetV1");
    let rep = evaluate_spec_sheet(&sub, &sheet);
    assert!(rep.passed, "in-spec rover must pass all 5 kinds: {:?}", rep.failures);
    assert_eq!(rep.pass_count, 5);
    assert_eq!(rep.fail_count, 0);
    assert!((rep.results[0].actual - 800.0).abs() < 0.05);
    assert!((rep.results[1].actual - 400.0).abs() < 0.05);
    assert!((rep.results[2].actual - 90.0).abs() < 0.05);
    assert!((rep.results[3].actual - 0.5).abs() < 0.002);
    // Exact closest surface gap between wheel_fl (max_x=-0.212) and frame (min_x=-0.20) is 12.0mm
    assert!((rep.results[4].actual - 12.0).abs() < 0.05, "gap={}", rep.results[4].actual);
    assert_eq!(rep.to_json().get("pass_count").and_then(Json::as_u64), Some(5));

    // Break distance & gap targets -> must fail cleanly
    let mut bad_sheet = sheet.clone();
    bad_sheet.rules[0].kind = SpecRuleKind::DistanceMm {
        a: "landmark:nose_sensor".into(), b: "landmark:tail_beacon".into(), target_mm: 750.0, tol_mm: 2.0,
    };
    bad_sheet.rules[4].kind = SpecRuleKind::SurfaceGapMm {
        a: "part:wheel_fl@bone:axle_fl".into(), b: "point:0.0,0.0,0.0".into(), min_mm: 1.0, max_mm: 5.0,
    };
    let bad_rep = evaluate_spec_sheet(&sub, &bad_sheet);
    assert!(!bad_rep.passed);
    assert_eq!(bad_rep.fail_count, 2);
    assert!((bad_rep.results[0].error - 50.0).abs() < 0.1);
}

#[test]
fn max_spec_rules_cap_is_enforced_in_parser_and_evaluator() {
    let sub = build_rover_subject();
    let json_rules: Vec<Json> = (0..(MAX_SPEC_RULES + 1))
        .map(|i| Json::obj([
            ("id", Json::from(format!("R{i}"))),
            ("kind", Json::from("distance_mm")),
            ("a", Json::from("point:0,0,0")), ("b", Json::from("point:0,0.1,0")),
            ("target_mm", Json::from(100.0)), ("tol_mm", Json::from(1.0)),
        ]))
        .collect();
    let too_many_doc = Json::obj([("name", Json::from("overflow")), ("rules", Json::arr(json_rules))]);
    assert!(SpecSheetV1::from_json(&too_many_doc).is_err(), "parser must reject > MAX_SPEC_RULES");

    let direct_rules: Vec<SpecRule> = (0..(MAX_SPEC_RULES + 3))
        .map(|i| SpecRule {
            id: format!("D{i}"), label: "check".into(),
            kind: SpecRuleKind::DistanceMm { a: "point:0,0,0".into(), b: "point:0,0.1,0".into(), target_mm: 100.0, tol_mm: 1.0 },
        })
        .collect();
    let rep = evaluate_spec_sheet(&sub, &SpecSheetV1 { name: "direct_overflow".into(), rules: direct_rules });
    assert!(!rep.passed);
    assert_eq!(rep.results.len(), MAX_SPEC_RULES);
    assert!(rep.failures.iter().any(|f| f.contains("MAX_SPEC_RULES")));
}

#[test]
fn render_spec_blueprint_produces_deterministic_non_blank_3view_png() {
    let sub = build_rover_subject();
    let sheet = SpecSheetV1 {
        name: "rover_blueprint".into(),
        rules: vec![
            SpecRule {
                id: "W1".into(), label: "width".into(),
                kind: SpecRuleKind::AxisSpanMm { target: "part:frame".into(), axis: 0, target_mm: 400.0, tol_mm: 2.0 },
            },
            SpecRule {
                id: "L1".into(), label: "len_fail".into(),
                kind: SpecRuleKind::DistanceMm {
                    a: "landmark:nose_sensor".into(), b: "landmark:tail_beacon".into(), target_mm: 700.0, tol_mm: 2.0,
                },
            },
        ],
    };
    let rep = evaluate_spec_sheet(&sub, &sheet);
    let c1 = render_spec_blueprint(&sub, &rep, 160);
    let c2 = render_spec_blueprint(&sub, &rep, 160);
    assert_eq!(c1.rgba, c2.rgba, "blueprint raster must be bit-identical");

    let png = c1.to_png();
    let dec = specula_core::png::decode(&png).expect("valid blueprint PNG");
    assert_eq!((dec.width, dec.height), (480, 182));

    // Confirm non-blank content including green PASS and red FAIL dimension annotations
    let mut green_px = 0usize;
    let mut red_px = 0usize;
    for px in c1.rgba.as_chunks::<4>().0 {
        if px[1] > 200 && px[0] < 120 { green_px += 1; }
        if px[0] > 220 && px[1] < 110 { red_px += 1; }
    }
    assert!(green_px > 20, "expected green PASS dimension pixels, got {green_px}");
    assert!(red_px > 20, "expected red FAIL dimension pixels, got {red_px}");
}

#[test]
fn surface_gap_mm_reports_negative_penetration_when_lid_clips_inside_closed_sphere() {
    use core::f32::consts::PI;
    use specula_core::dmath;

    let (mut positions, mut indices) = (Vec::new(), Vec::new());
    let (stacks, slices, radius) = (12usize, 16usize, 0.012f32); // 12mm closed eyeball
    for i in 0..=stacks {
        let phi = (i as f32 / stacks as f32) * PI;
        let (sp, cp) = dmath::sin_cos(phi);
        for j in 0..slices {
            let th = (j as f32 / slices as f32) * 2.0 * PI;
            let (st, ct) = dmath::sin_cos(th);
            positions.push([radius * sp * ct, radius * cp, radius * sp * st]);
        }
    }
    for i in 0..stacks {
        for j in 0..slices {
            let jn = (j + 1) % slices;
            let (a, b) = ((i * slices + j) as u32, (i * slices + jn) as u32);
            let (c, d) = (((i + 1) * slices + j) as u32, ((i + 1) * slices + jn) as u32);
            if i > 0 { indices.extend_from_slice(&[a, d, b]); }
            if i + 1 < stacks { indices.extend_from_slice(&[a, c, d]); }
        }
    }
    let eye_verts: Vec<usize> = (0..positions.len()).collect();

    // Open lid strip with one vertex clipping 3mm inside the +Z pole (z = 9mm vs r = 12mm)
    // and two vertices sitting cleanly 0.3mm outside!
    let lid_clip_base = positions.len();
    positions.extend_from_slice(&[[-0.004, 0.0, 0.0123], [0.0, 0.0, 0.009], [0.004, 0.0, 0.0123]]);
    indices.extend_from_slice(&[lid_clip_base as u32, (lid_clip_base + 1) as u32, (lid_clip_base + 2) as u32]);
    let lid_clip_verts: Vec<usize> = (lid_clip_base..lid_clip_base + 3).collect();

    // Clean lid sitting 0.3mm outside +Z pole
    let lid_ok_base = positions.len();
    positions.extend_from_slice(&[[-0.002, 0.0, 0.0124], [0.0, 0.0, 0.0123], [0.002, 0.0, 0.0124]]);
    let lid_ok_verts: Vec<usize> = (lid_ok_base..lid_ok_base + 3).collect();

    let mut part_verts = BTreeMap::new();
    part_verts.insert("eyeball".into(), eye_verts);
    part_verts.insert("lid_clip".into(), lid_clip_verts);
    part_verts.insert("lid_ok".into(), lid_ok_verts);
    let sub = SpecSubjectMesh { name: "eye_rig".into(), positions, indices, part_verts, ..Default::default() };

    let sheet_bad = SpecSheetV1 {
        name: "eye_gap".into(),
        rules: vec![SpecRule {
            id: "LID_UP_GAP".into(), label: "lid_clip".into(),
            kind: SpecRuleKind::SurfaceGapMm { a: "part:lid_clip".into(), b: "part:eyeball".into(), min_mm: 0.0, max_mm: 0.55 },
        }],
    };
    let rep_bad = evaluate_spec_sheet(&sub, &sheet_bad);
    assert!(!rep_bad.passed, "eyelid clipping 3mm into closed eyeball must FAIL");
    assert!(rep_bad.results[0].actual < -2.0, "expected negative penetration ~ -3mm, got {}", rep_bad.results[0].actual);

    let sheet_ok = SpecSheetV1 {
        name: "eye_gap_ok".into(),
        rules: vec![
            SpecRule { id: "LID_UP_GAP".into(), label: "up".into(), kind: SpecRuleKind::SurfaceGapMm { a: "part:lid_ok".into(), b: "part:eyeball".into(), min_mm: 0.0, max_mm: 0.55 } },
            SpecRule { id: "LID_LO_GAP".into(), label: "lo".into(), kind: SpecRuleKind::SurfaceGapMm { a: "part:lid_ok".into(), b: "part:eyeball".into(), min_mm: 0.0, max_mm: 0.55 } },
            SpecRule { id: "EYE_FISSURE_L".into(), label: "fis".into(), kind: SpecRuleKind::SurfaceGapMm { a: "part:lid_ok".into(), b: "part:eyeball".into(), min_mm: 0.0, max_mm: 0.55 } },
        ],
    };
    let rep_ok = evaluate_spec_sheet(&sub, &sheet_ok);
    assert!(rep_ok.passed, "clean 0.3mm lid clearance must PASS: {:?}", rep_ok.failures);
    assert!((rep_ok.results[0].actual - 0.3).abs() < 0.25, "actual={}", rep_ok.results[0].actual);
    let bp = render_spec_blueprint(&sub, &rep_ok, 192);
    assert_eq!((bp.width, bp.height), (192 * 3, 192 + 22));
}
