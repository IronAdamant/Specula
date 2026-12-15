#![forbid(unsafe_code)]
#![allow(clippy::disallowed_methods, reason = "integration test harness")]

use std::collections::BTreeSet;

use specula_core::Json;
use specula_corpus::{Body, Sex};
use specula_model::homo::caput::{self, HeadLandmarks};
use specula_model::homo::forma::{
    self, BodyStyleOverrides, BONE_COUNT, BONE_EYELID_L, BONE_EYELID_R, BONE_FOREARM_L, BONE_JAW,
    BONE_SHIN_L, BONE_SPINE, BONE_THIGH_L, BONE_UPPERARM_L, EXPRESSION_BONE_COUNT,
    FULL_EXPRESSION_BONE_COUNT,
};
use specula_model::homo::{self, Homo};
use specula_model::inversa;
use specula_model::mesh::MeshData;
use specula_model::nervus::inspect::{
    check_morph_lockstep, check_skeleton_alignment, inspect_homo_body, inspect_homo_head,
};
use specula_model::texgraph::{self, MicroDetailPreset, MAX_MODEL_GPU_BYTES, MAX_WORK};
use specula_model::Style;

// Guard against unused import if BONE_ELBOW_L_REF does not exist — replaced below with BONE_FOREARM_L.
fn percentile_bodies() -> Vec<(&'static str, Body)> {
    vec![
        ("male_p05", Body::new(Sex::Male, 1.647, 63.0).expect("male 5th")),
        ("male_p50", Body::typical(Sex::Male)),
        ("male_p95", Body::new(Sex::Male, 1.867, 111.0).expect("male 95th")),
        ("female_p05", Body::new(Sex::Female, 1.531, 50.8).expect("female 5th")),
        ("female_p50", Body::typical(Sex::Female)),
        ("female_p95", Body::new(Sex::Female, 1.737, 88.0).expect("female 95th")),
    ]
}

fn assert_watertight_mesh(label: &str, built: &forma::BuiltBody) {
    assert_eq!(built.body.open_edge_count(), 0, "{label}: body open edges");
    assert_eq!(built.eyes.open_edge_count(), 0, "{label}: eyes open edges");
    let bw = inversa::by_winding(&built.body.positions, built.body.tris.as_flattened(), inversa::Nested::Hollow);
    assert!(bw.holds(), "{label}: body turned={} unjudged={}", bw.count, bw.unjudged);
    let ew = inversa::by_winding(&built.eyes.positions, built.eyes.tris.as_flattened(), inversa::Nested::Hollow);
    assert!(ew.holds(), "{label}: eyes turned={} unjudged={}", ew.count, ew.unjudged);
}

fn assert_uvs_and_tangents(label: &str, mesh: &MeshData) {
    mesh.validate().expect("MeshData validates");
    assert_eq!(mesh.uvs.len(), mesh.positions.len(), "{label}: uvs length mismatch");
    assert!(mesh.has_tangents(), "{label}: tangents must be present");
    assert_eq!(mesh.tangents.len(), mesh.positions.len(), "{label}: tangents length mismatch");
    for (i, &uv) in mesh.uvs.iter().enumerate() {
        assert!(
            uv[0].is_finite() && uv[1].is_finite() && uv[0] >= -1e-4 && uv[0] <= 1.0 + 1e-4 && uv[1] >= -1e-4 && uv[1] <= 1.0 + 1e-4,
            "{label}: vertex {i} uv {uv:?} out of [0, 1]"
        );
    }
    for (i, &t) in mesh.tangents.iter().enumerate() {
        let len = (f64::from(t[0]) * f64::from(t[0]) + f64::from(t[1]) * f64::from(t[1]) + f64::from(t[2]) * f64::from(t[2])).sqrt();
        assert!((len - 1.0).abs() < 1e-3, "{label}: vertex {i} non-unit tangent {t:?} (len={len})");
        assert!((t[3].abs() - 1.0).abs() < 1e-5, "{label}: vertex {i} tangent w={} != ±1", t[3]);
    }
}

#[test]
fn male_and_female_5th_50th_95th_percentiles_proportions_and_alignment() {
    for (label, body) in percentile_bodies() {
        let man = Homo::new(&body, &homo::SHAPING);

        // Verify all 3 rig tiers (19, 29, 41 bones) hold strict joint-in-volume containment & weights.
        for (tier_name, style, want_bones) in [
            ("19b", BodyStyleOverrides::default(), BONE_COUNT),
            ("29b", BodyStyleOverrides::default().with_expressions(true), EXPRESSION_BONE_COUNT),
            ("41b", BodyStyleOverrides::default().with_expressions_full(true), FULL_EXPRESSION_BONE_COUNT),
        ] {
            let built = forma::build_styled(&man, 1, &style).expect("build body");
            assert_eq!(built.rig.bones.len(), want_bones, "{label}/{tier_name}: bone count");
            assert_watertight_mesh(&format!("{label}/{tier_name}"), &built);

            let mesh = built.finalize(60.0);
            let align = check_skeleton_alignment(&mesh, &built.rig, &mesh.joints, &mesh.weights);
            assert_eq!(align.joints_checked, want_bones - 1, "{label}/{tier_name}: checked joints");
            assert_eq!(
                align.joints_inside_mesh, align.joints_checked,
                "{label}/{tier_name}: outside joints: {:?}",
                align.outside_joints
            );
            assert_eq!(align.bad_weight_verts, 0, "{label}/{tier_name}: bad weight verts");
            assert!(
                align.max_sym_err_mm <= 0.1,
                "{label}/{tier_name}: sym err {:.4} mm",
                align.max_sym_err_mm
            );

            // Full unified report on 29-bone and 41-bone tiers (includes all 8 orbital clearance poses).
            if want_bones >= EXPRESSION_BONE_COUNT {
                let rep = inspect_homo_body(&man, &built, None);
                assert!(
                    rep.skeleton.outside_joints.is_empty(),
                    "{label}/{tier_name}: report outside joints {:?}",
                    rep.skeleton.outside_joints
                );
                assert!(rep.skeleton.morph_lockstep_ok, "{label}/{tier_name}: morph_lockstep_ok false");

                let face = rep.face.as_ref().expect("face proportions");
                assert_eq!(face.landmarks_checked, 54, "{label}/{tier_name}: 54 face landmarks");
                assert!(
                    face.mean_surface_err_mm <= 2.0,
                    "{label}/{tier_name}: face mean err {:.3} mm > 2.0",
                    face.mean_surface_err_mm
                );
                assert!(
                    face.max_surface_err_mm <= 3.5,
                    "{label}/{tier_name}: face max err {:.3} mm ({}) > 3.5",
                    face.max_surface_err_mm,
                    face.worst_landmark
                );
                assert!(
                    face.min_orbital_clearance_mm >= 0.8,
                    "{label}/{tier_name}: min orbital clearance {:.3} mm < 0.8 ({:?})",
                    face.min_orbital_clearance_mm,
                    face.orbital_clearance_mm
                );
                let t_sum: f64 = face.face_thirds.iter().sum();
                let f_sum: f64 = face.eye_fifths.iter().sum();
                assert!((t_sum - 1.0).abs() < 1e-6, "{label}: face_thirds sum {t_sum}");
                assert!((f_sum - 1.0).abs() < 1e-6, "{label}: eye_fifths sum {f_sum}");
                assert!(face.pass, "{label}/{tier_name}: face.pass false");

                let bp = rep.body.as_ref().expect("body proportions");
                assert_eq!(bp.calipers.len(), 24, "{label}/{tier_name}: 24 ANSUR II calipers");
                assert!(
                    bp.foot_min_y_mm.abs() <= 1.0,
                    "{label}/{tier_name}: foot_min_y_mm={:.3}",
                    bp.foot_min_y_mm
                );
                assert!(
                    (28.0..=42.0).contains(&bp.thumb_volar_tilt_deg),
                    "{label}/{tier_name}: thumb_volar_tilt_deg={:.2}",
                    bp.thumb_volar_tilt_deg
                );
                assert!(
                    (20.0..=35.0).contains(&bp.thumb_pronation_deg),
                    "{label}/{tier_name}: thumb_pronation_deg={:.2}",
                    bp.thumb_pronation_deg
                );
                assert!(
                    (6.5..=8.6).contains(&bp.heads_in_stature),
                    "{label}/{tier_name}: heads_in_stature={:.2}",
                    bp.heads_in_stature
                );
                if body.sex() == Sex::Female {
                    let bust = bp.female_bust_metrics_mm.as_ref().expect("female B13 bust metrics");
                    assert!(bust["sn_n"] > 150.0 && bust["sn_n"] < 290.0, "{label}: sn_n={:.1}", bust["sn_n"]);
                    assert!(bust["n_s"] > 50.0 && bust["n_s"] < 150.0, "{label}: n_s={:.1}", bust["n_s"]);
                    assert!(bust["n_imf"] > 30.0 && bust["n_imf"] < 140.0, "{label}: n_imf={:.1}", bust["n_imf"]);
                } else {
                    assert!(bp.female_bust_metrics_mm.is_none());
                }
                assert!(
                    bp.pass,
                    "{label}/{tier_name}: failing calipers: {:?}",
                    bp.calipers.iter().filter(|c| !c.pass).map(|c| (&c.name, c.actual_mm, c.target_mm)).collect::<Vec<_>>()
                );
                assert!(rep.pass, "{label}/{tier_name}: full InspectReport failed");

                // Print complete measured tables for 50th-percentile Male & Female (41-bone).
                if (label == "male_p50" || label == "female_p50") && want_bones == FULL_EXPRESSION_BONE_COUNT {
                    eprintln!("\n==================== {label} (41-bone) ====================");
                    eprintln!(
                        "Skeleton: {}/{} joints inside, sym={:.4} mm, bad_weights={}, lockstep={}",
                        rep.skeleton.joints_inside_mesh,
                        rep.skeleton.joints_checked,
                        rep.skeleton.max_sym_err_mm,
                        rep.skeleton.bad_weight_verts,
                        rep.skeleton.morph_lockstep_ok
                    );
                    eprintln!(
                        "Body ratios: heads_in_stature={:.2}, WHR={:.3}, SHR={:.3}, thumb_tilt={:.2}deg, thumb_pron={:.2}deg, foot_min_y={:.3} mm",
                        bp.heads_in_stature,
                        bp.waist_to_hip_ratio,
                        bp.shoulder_to_hip_ratio,
                        bp.thumb_volar_tilt_deg,
                        bp.thumb_pronation_deg,
                        bp.foot_min_y_mm
                    );
                    if let Some(bust) = &bp.female_bust_metrics_mm {
                        eprintln!("Female B13 bust (mm): {bust:?}");
                    }
                    for c in &bp.calipers {
                        let pct = (c.actual_mm / c.target_mm - 1.0) * 100.0;
                        eprintln!(
                            "  BODY {:34} got={:7.1} mm  want={:7.1} mm  off={:+6.2}%  pass={}",
                            c.name, c.actual_mm, c.target_mm, pct, c.pass
                        );
                    }
                    eprintln!(
                        "Face: 54 landmarks mean={:.3} mm, max={:.3} mm ({}), thirds=[{:.3},{:.3},{:.3}], fifths=[{:.3},{:.3},{:.3},{:.3},{:.3}]",
                        face.mean_surface_err_mm,
                        face.max_surface_err_mm,
                        face.worst_landmark,
                        face.face_thirds[0],
                        face.face_thirds[1],
                        face.face_thirds[2],
                        face.eye_fifths[0],
                        face.eye_fifths[1],
                        face.eye_fifths[2],
                        face.eye_fifths[3],
                        face.eye_fifths[4],
                    );
                    eprintln!("Orbital clearance (mm): min={:.3} {:?}", face.min_orbital_clearance_mm, face.orbital_clearance_mm);
                    for c in &face.calipers {
                        eprintln!(
                            "  FACE {:28} got={:6.1} mm  B1_mean={:6.1} mm  z={:+5.2}  pass={}",
                            c.name, c.actual_mm, c.target_mm, c.z_score, c.pass
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn anime_and_custom_morph_lockstep_and_orbital_clearance() {
    let custom_athletic = BodyStyleOverrides {
        head_scale: 0.96,
        trunk_scale: 1.04,
        leg_scale: 1.05,
        arm_scale: 1.03,
        limb_slender: 1.06,
        torso_width: [1.08, 0.94, 0.98],
        ..BodyStyleOverrides::default()
    }
    .with_expressions_full(true);

    for (sex, style_name, style) in [
        (Sex::Male, "realistic_41", BodyStyleOverrides::default().with_expressions_full(true)),
        (Sex::Female, "realistic_41", BodyStyleOverrides::default().with_expressions_full(true)),
        (Sex::Female, "anime_41", BodyStyleOverrides::anime().with_expressions_full(true)),
        (Sex::Male, "anime_41", BodyStyleOverrides::anime().with_expressions_full(true)),
        (Sex::Male, "athletic_41", custom_athletic),
    ] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        let built = forma::build_styled(&man, 1, &style).expect("build styled");
        let rep = inspect_homo_body(&man, &built, None);
        if !check_morph_lockstep(&man, &style) {
            let f = rep.face.as_ref().unwrap();
            panic!(
                "{sex:?}/{style_name}: check_morph_lockstep failed: outside={:?} bad_w={} sym={:.4} mean={:.3} max={:.3} ({}) lockstep={}",
                rep.skeleton.outside_joints,
                rep.skeleton.bad_weight_verts,
                rep.skeleton.max_sym_err_mm,
                f.mean_surface_err_mm,
                f.max_surface_err_mm,
                f.worst_landmark,
                rep.skeleton.morph_lockstep_ok
            );
        }
        assert_watertight_mesh(&format!("{sex:?}/{style_name}"), &built);
        assert_eq!(rep.skeleton.joints_checked, FULL_EXPRESSION_BONE_COUNT - 1);
        assert_eq!(
            rep.skeleton.joints_inside_mesh, rep.skeleton.joints_checked,
            "{sex:?}/{style_name}: outside {:?}",
            rep.skeleton.outside_joints
        );
        assert_eq!(rep.skeleton.bad_weight_verts, 0);
        assert!(rep.skeleton.max_sym_err_mm <= 0.1);
        assert!(rep.skeleton.morph_lockstep_ok);

        let face = rep.face.as_ref().unwrap();
        assert_eq!(face.landmarks_checked, 54);
        assert!(
            face.mean_surface_err_mm <= 2.0,
            "{sex:?}/{style_name}: mean err {:.3}",
            face.mean_surface_err_mm
        );
        assert!(
            face.max_surface_err_mm <= 3.5,
            "{sex:?}/{style_name}: max err {:.3} ({})",
            face.max_surface_err_mm,
            face.worst_landmark
        );
        assert!(
            face.min_orbital_clearance_mm >= 0.8,
            "{sex:?}/{style_name}: orbital clearance {:.3} mm ({:?})",
            face.min_orbital_clearance_mm,
            face.orbital_clearance_mm
        );
        assert!(face.pass, "{sex:?}/{style_name}: face pass false");

        let bp = rep.body.as_ref().unwrap();
        assert!(bp.foot_min_y_mm.abs() <= 1.0, "{sex:?}/{style_name}: foot_min_y={}", bp.foot_min_y_mm);
    }
}

#[test]
fn deterministic_uvs_and_analytic_tangents_on_body_and_head() {
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        let b1 = forma::build_styled(&man, 1, &BodyStyleOverrides::default().with_expressions_full(true)).unwrap();
        let b2 = forma::build_styled(&man, 1, &BodyStyleOverrides::default().with_expressions_full(true)).unwrap();
        assert_eq!(b1.content_hash(), b2.content_hash(), "{sex:?}: body hash not deterministic");
        let m1 = b1.finalize(60.0);
        let m2 = b2.finalize(60.0);
        assert_eq!(m1.uvs, m2.uvs);
        assert_eq!(m1.tangents, m2.tangents);
        assert_uvs_and_tangents(&format!("homo_body:{sex:?}"), &m1);

        let lm = HeadLandmarks::of_default(&man).unwrap();
        let h1 = caput::build(&lm, 1);
        let h2 = caput::build(&lm, 1);
        assert_eq!(h1.content_hash(), h2.content_hash(), "{sex:?}: head hash not deterministic");
        let hm1 = h1.finalize(60.0);
        let hm2 = h2.finalize(60.0);
        assert_eq!(hm1.uvs, hm2.uvs);
        assert_eq!(hm1.tangents, hm2.tangents);
        assert_uvs_and_tangents(&format!("homo_head:{sex:?}"), &hm1);
    }
}

#[test]
fn posed_inspection_json_roundtrip_and_organic_micro_detail_presets() {
    // 1. Posed body & posed head inspection + JSON round-trip + Rule 15 ceilings.
    let man = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
    let built = forma::build_styled(&man, 1, &BodyStyleOverrides::default().with_expressions_full(true)).unwrap();
    let pose = [
        (BONE_SPINE, [0.0; 3], [6.0, 8.0, 0.0]),
        (BONE_UPPERARM_L, [0.0; 3], [0.0, 0.0, -25.0]),
        (BONE_FOREARM_L, [0.0; 3], [-30.0, 0.0, 0.0]),
        (BONE_THIGH_L, [0.0; 3], [-20.0, 0.0, 0.0]),
        (BONE_SHIN_L, [0.0; 3], [25.0, 0.0, 0.0]),
        (BONE_JAW, [0.0; 3], [18.0, 0.0, 0.0]),
        (BONE_EYELID_L, [0.0; 3], [30.0, 0.0, 0.0]),
        (BONE_EYELID_R, [0.0; 3], [30.0, 0.0, 0.0]),
    ];
    let rep = inspect_homo_body(&man, &built, Some(&pose));
    assert!(rep.nodes.len() <= 256, "nodes {} > 256", rep.nodes.len());
    assert!(rep.links.len() <= 512, "links {} > 512", rep.links.len());
    assert!(rep.skeleton.outside_joints.is_empty(), "posed outside joints: {:?}", rep.skeleton.outside_joints);
    assert!(rep.face.as_ref().unwrap().min_orbital_clearance_mm >= 0.8);
    assert!(rep.pass, "posed body report failed");

    let json = rep.to_json();
    let reparsed = Json::parse(&json.to_string()).expect("valid JSON");
    assert_eq!(reparsed.get("subject").and_then(Json::as_str), Some("homo_body:female"));
    assert_eq!(reparsed.get("pass").and_then(Json::as_bool), Some(true));

    let lm = HeadLandmarks::of_default(&man).unwrap();
    let head = caput::build(&lm, 1);
    let h_rest = inspect_homo_head(&man, &head, None);
    let h_open = inspect_homo_head(&man, &head, Some(25.0));
    assert!(h_rest.pass && h_open.pass);
    assert!(h_rest.nodes.len() <= 256 && h_rest.links.len() <= 512);
    let h_json = h_open.to_json();
    assert_eq!(Json::parse(&h_json.to_string()).unwrap().get("pass").and_then(Json::as_bool), Some(true));

    // 2. All 6 organic micro-detail presets configured via `Style` and baked deterministically.
    let style = Style::parse(
        r##"{
          "style": "organic_anatomy_test",
          "materials": {
            "m_skin":      { "color": "#d6a488", "micro_detail": { "preset": "skin",      "size": 64, "seed": 11 } },
            "m_fur":       { "color": "#7b624b", "micro_detail": { "preset": "fur",       "size": 64, "seed": 12 } },
            "m_scales":    { "color": "#3d5e3a", "micro_detail": { "preset": "scales",    "size": 64, "seed": 13 } },
            "m_feathers":  { "color": "#505a68", "micro_detail": { "preset": "feathers",  "size": 64, "seed": 14 } },
            "m_chitin":    { "color": "#2b2434", "micro_detail": { "preset": "chitin",    "size": 64, "seed": 15 } },
            "m_horn_claw": { "color": "#4d4336", "micro_detail": { "preset": "horn_claw", "size": 64, "seed": 16 } },
            "m_hair":      { "color": "#3b271a", "hair": { "sheen": 0.42, "anisotropy": 0.78, "root_color": "#20140c", "tip_color": "#5c3f2b", "micro_detail": "fur" } }
          }
        }"##,
    )
    .expect("parse organic style");

    let mut hashes = BTreeSet::new();
    for (mat, expected) in [
        ("m_skin", MicroDetailPreset::Skin),
        ("m_fur", MicroDetailPreset::Fur),
        ("m_scales", MicroDetailPreset::Scales),
        ("m_feathers", MicroDetailPreset::Feathers),
        ("m_chitin", MicroDetailPreset::Chitin),
        ("m_horn_claw", MicroDetailPreset::HornClaw),
    ] {
        assert_eq!(style.micro_detail(mat).unwrap().preset, expected);
        let g = style.micro_detail_graph(mat).unwrap();
        assert!(g.cost() <= MAX_WORK);
        assert!(g.gpu_bytes() <= MAX_MODEL_GPU_BYTES);
        let s1 = texgraph::bake(&g, 1).unwrap();
        let s4 = texgraph::bake(&g, 4).unwrap();
        assert_eq!(s1, s4, "{mat} deterministic bake");
        assert!(s1.normal.is_some());
        hashes.insert(s1.hash);
    }
    assert_eq!(hashes.len(), 6);
    let hair = style.hair_meta("m_hair").unwrap();
    assert!((hair.sheen - 0.42).abs() < 1e-6 && (hair.anisotropy - 0.78).abs() < 1e-6);
}
