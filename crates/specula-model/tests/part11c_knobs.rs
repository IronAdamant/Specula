//! M6 Part 11c Wave A tests for `specula_model::knobs`, all 36 facial overrides on
//! `homo_body` & `homo_head`, `surface_tier`/`atlas_size`, `hands`, and `rig.homo` consistency.

use std::collections::BTreeSet;

use specula_corpus::{ansur, Body, Sex};
use specula_model::homo::caput::{FaceOverrides, HeadLandmarks, StyleOverrides};
use specula_model::homo::facies::Face;
use specula_model::homo::{Homo, SHAPING};
use specula_model::knobs::{
    self, KnobErrorCode, KnobKind, SurfaceSpec, SurfaceTier, ATLAS_SIZES, DEFAULT_IRIS_RATIO_ANIME,
    DEFAULT_IRIS_RATIO_REALISTIC, HOMO_BODY_MACRO_COUNT, HOMO_COLOR_SPECS, HOMO_OVERRIDE_SPECS,
    PILUS_KNOB_SPECS, PLAN_SCALE_SPECS,
};
use specula_model::nervus::planum_data::{builtin_plan, BodyPlanData};
use specula_model::pilus::{HairParams, HairStyle};
use specula_model::recipe::build_rig_only;
use specula_model::{build, BuildParams, ErrorCode, MeshData, Recipe, Style};

fn style() -> Style {
    Style::parse(
        r##"{"style":"t","palette":{"dark":"#202020","skin_warm":"#c89070","lip_rose":"#b85058","iris_green":"#2e7844","sclera_cool":"#f2f4fa"},"materials":{"skin":{"color":"#c8a08a","roughness":0.65},"eyes":{"color":"#ffffff","roughness":0.1},"fur":{"color":"#888078","roughness":0.75},"painted":{"color":"#888078","roughness":0.6}}}"##,
    )
    .expect("test style")
}

fn one(mat: &str, shape: &str) -> String {
    format!(r##"{{"recipe":1,"name":"x","lods":[],"parts":[{{"name":"p","material":"{mat}","shape":{shape}}}]}}"##)
}

fn with_rig(rig_homo: &str, mat: &str, shape: &str) -> String {
    format!(r##"{{"recipe":1,"name":"x","lods":[],"rig":{{"homo":{rig_homo}}},"parts":[{{"name":"p","material":"{mat}","shape":{shape}}}]}}"##)
}

fn max_mesh_displacement(a: &MeshData, b: &MeshData) -> f32 {
    assert_eq!(a.indices.len(), b.indices.len(), "triangle corner counts must match");
    a.indices
        .iter()
        .zip(b.indices.iter())
        .map(|(&ia, &ib)| {
            let (p, q) = (a.positions[ia as usize], b.positions[ib as usize]);
            let (dx, dy, dz) = (p[0] - q[0], p[1] - q[1], p[2] - q[2]);
            (dx * dx + dy * dy + dz * dz).sqrt()
        })
        .fold(0.0_f32, f32::max)
}

#[test]
fn registry_counts_and_face_table_exact_match() {
    assert_eq!(HOMO_OVERRIDE_SPECS.len(), 14);
    assert_eq!(HOMO_BODY_MACRO_COUNT, 8);
    assert_eq!(knobs::homo_head_macro_specs().len(), 6);
    assert_eq!(HOMO_COLOR_SPECS.len(), 4);
    assert_eq!(PLAN_SCALE_SPECS.len(), 9);
    assert_eq!(PILUS_KNOB_SPECS.len(), 8);

    assert_eq!(ansur::traits().len(), 14);
    for sex in Sex::BOTH {
        let corpus = knobs::corpus_knobs(sex, None);
        assert_eq!(corpus.len(), 4 + 14);
        let stature = corpus.iter().find(|k| k.path == "stature").expect("stature");
        assert!(stature.coupled_with.contains(&"weight"));
        let [s_lo, s_hi] = ansur::statures(sex).map(|mm| mm / 1000.0);
        assert_eq!((stature.min, stature.max), (s_lo, s_hi));
        for s_m in [s_lo + 0.05, Body::typical(sex).stature(), s_hi - 0.05] {
            let at_s = knobs::corpus_knobs(sex, Some(s_m));
            let w = at_s.iter().find(|k| k.path == "weight").expect("weight");
            let ew = Body::weights(sex, s_m);
            assert!((w.min - ew[0]).abs() < 1e-9 && (w.max - ew[1]).abs() < 1e-9);
        }
    }

    for sex in Sex::BOTH {
        let body = Body::typical(sex);
        let man = Homo::new(&body, &SHAPING);
        let face = Face::of(&man).expect("typical face");
        let expected: Vec<_> = face.table().into_iter().filter(|r| r.5 < r.6).collect();
        let got = knobs::face_knobs(sex);
        assert_eq!(expected.len(), 36);
        assert_eq!(got.len(), 36);
        for (spec, (feat, num, val, unit, _, lo, hi)) in got.iter().zip(expected.iter()) {
            assert_eq!(spec.path, format!("overrides.{feat}.{num}"));
            assert_eq!(spec.id, format!("homo.override.{feat}.{num}"));
            assert_eq!(spec.unit, unit.name());
            assert_eq!((spec.min, spec.max, spec.default), (*lo, *hi, *val), "{}", spec.path);
        }
    }

    assert_eq!(knobs::knobs_for("homo_body").len(), 18 + 14 + 36 + 4);
    assert_eq!(knobs::knobs_for("homo_head").len(), 18 + 6 + 36 + 4);
    assert_eq!(knobs::knobs_for("rig.homo").len(), 18 + 14 + 36);
    assert_eq!(knobs::knobs_for("body_plan").len(), 1 + 9);
    assert_eq!(knobs::knobs_for("pilus").len(), 8);
    assert!(knobs::knobs_for("not_an_op").is_empty());

    for op in ["homo_body", "homo_head", "rig.homo", "body_plan", "pilus"] {
        let list = knobs::knobs_for(op);
        let ids: BTreeSet<&str> = list.iter().map(|k| k.id.as_str()).collect();
        let paths: BTreeSet<&str> = list.iter().map(|k| k.path.as_str()).collect();
        assert_eq!((ids.len(), paths.len(), knobs::knobs_map(op).len()), (list.len(), list.len(), list.len()), "{op}");
    }

    assert_eq!((DEFAULT_IRIS_RATIO_REALISTIC, DEFAULT_IRIS_RATIO_ANIME), (0.41, 0.50));
    assert_eq!(StyleOverrides::anime().iris_ratio, Some(0.50));
    for op in ["homo_body", "homo_head", "rig.homo"] {
        let ir = knobs::find(op, "overrides.iris_ratio").expect("iris_ratio");
        assert_eq!((ir.default, ir.min, ir.max), (0.41, 0.25, 0.65));
    }
}

#[test]
fn pilus_knob_specs_match_hair_params_validate_at_bounds() {
    let eps = 1e-4;
    let check_field = |path: &str, setter: fn(&mut HairParams, f64)| {
        let spec = knobs::find("pilus", path).unwrap_or_else(|| panic!("missing {path}"));
        assert_eq!(spec.kind, KnobKind::Number);
        for edge in [spec.min, spec.max] {
            assert!(knobs::check("pilus", path, edge).is_ok());
            let mut p = HairParams::for_style(HairStyle::Bob);
            setter(&mut p, edge);
            assert!(p.validate().is_ok(), "{path} at {edge}");
        }
        for bad in [spec.min - eps, spec.max + eps] {
            let er = knobs::check("pilus", path, bad).expect_err("must reject");
            assert_eq!((er.code, er.path.as_str()), (KnobErrorCode::OutOfRange, path));
            let mut p = HairParams::for_style(HairStyle::Bob);
            setter(&mut p, bad);
            assert!(p.validate().is_err(), "{path} at {bad}");
        }
    };
    check_field("length", |p, v| p.length_m = v);
    check_field("density", |p, v| p.density = v);
    check_field("volume", |p, v| p.volume = v);
    check_field("eumelanin", |p, v| p.eumelanin = v);
    check_field("pheomelanin", |p, v| p.pheomelanin = v);

    let afro = knobs::pilus_knobs_for_style(HairStyle::CurlyAfro);
    let afro_p = HairParams::for_style(HairStyle::CurlyAfro);
    assert_eq!(afro.iter().find(|k| k.path == "length").unwrap().default, afro_p.length_m);
    assert_eq!(afro.iter().find(|k| k.path == "eumelanin").unwrap().default, afro_p.eumelanin);
}

#[test]
fn plan_knobs_join_against_body_plan_scale_groups() {
    let wolf = BodyPlanData::from_json_str(builtin_plan("wolf").expect("wolf")).expect("parse wolf");
    assert_eq!(knobs::plan_knobs_for_data(&wolf).len(), 1 + 9);
    let gmap = knobs::plan_scale_group_map(&wolf);
    assert!(gmap["snout"].iter().any(|k| k.path == "scales.snout_length"));
    assert!(gmap["tail"].iter().any(|k| k.path == "scales.tail_length"));
    assert!(gmap["leg"].iter().any(|k| k.path == "scales.limb_slender"));
    assert!(!gmap["body"].iter().any(|k| k.path == "scales.snout_length"));

    let minimal = BodyPlanData::from_json_str(
        r##"{"name":"worm","symmetry":{"kind":"none"},"scales":{"overall":1.2},"bones":[{"name":"root","parent":null,"head":[0,0,0],"tail":[0,0,0],"mirror":false,"scale_group":"body"},{"name":"seg","parent":"root","head":[0,0.1,-0.2],"tail":[0,0.1,0.2],"mirror":false,"scale_group":"body"}],"trunk":[{"center":[0,0.1,-0.2],"rx":0.05,"ry_up":0.05,"ry_dn":0.05,"weights":{"seg":1.0},"scale_group":"body"},{"center":[0,0.1,0.0],"rx":0.07,"ry_up":0.07,"ry_dn":0.07,"weights":{"seg":1.0},"scale_group":"body"},{"center":[0,0.1,0.2],"rx":0.05,"ry_up":0.05,"ry_dn":0.05,"weights":{"seg":1.0},"scale_group":"body"}]}"##,
    )
    .expect("minimal plan");
    let min_knobs = knobs::plan_knobs_for_data(&minimal);
    let paths: Vec<&str> = min_knobs.iter().map(|k| k.path.as_str()).collect();
    assert_eq!(paths, vec!["scale", "scales.overall", "scales.width", "scales.height", "scales.length"]);
    assert_eq!(min_knobs.iter().find(|k| k.path == "scales.overall").unwrap().default, 1.2);
}

#[test]
fn all_36_facial_keys_accepted_on_homo_body_and_homo_head_and_move_mesh() {
    let s = style();
    let base_head = build(&one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0}"##), &BuildParams::new(&s)).expect("base head");
    let base_body = build(&one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0}"##), &BuildParams::new(&s)).expect("base body");

    let typ = Body::typical(Sex::Female);
    let man = Homo::new(&typ, &SHAPING);
    let base_face = Face::of(&man).expect("base face");
    let female_knobs = knobs::face_knobs(Sex::Female);
    assert_eq!(female_knobs.len(), 36);

    let (mut moved_head, mut moved_body) = (0usize, 0usize);
    let mut non_geometric: Vec<String> = Vec::new();
    for spec in &female_knobs {
        let key = spec.path.strip_prefix("overrides.").expect("overrides.");
        let span = spec.max - spec.min;
        let candidates = [
            (spec.default + 0.12 * span).min(spec.max),
            (spec.default - 0.12 * span).max(spec.min),
            (spec.default + 0.05 * span).min(spec.max),
            (spec.default - 0.05 * span).max(spec.min),
        ];
        let val = candidates
            .into_iter()
            .find(|&v| (v - spec.default).abs() > 1e-6 && FaceOverrides::new().set(key, v).apply(&base_face).is_ok())
            .unwrap_or_else(|| panic!("no valid perturbation for {key}"));

        let h = build(&one("skin", &format!(r##"{{"op":"homo_head","sex":"female","subdiv":0,"overrides":{{"{key}":{val}}}}}"##)), &BuildParams::new(&s))
            .unwrap_or_else(|er| panic!("homo_head {key}={val}: {er}"));
        let b = build(&one("skin", &format!(r##"{{"op":"homo_body","sex":"female","subdiv":0,"overrides":{{"{key}":{val}}}}}"##)), &BuildParams::new(&s))
            .unwrap_or_else(|er| panic!("homo_body {key}={val}: {er}"));
        assert_eq!((h.open_edges, b.open_edges), (0, 0), "{key} watertight");

        let dh = max_mesh_displacement(&base_head.lods[0], &h.lods[0]);
        let db = max_mesh_displacement(&base_body.lods[0], &b.lods[0]);
        if dh > 1e-5 { moved_head += 1; }
        if db > 1e-5 { moved_body += 1; }
        if dh <= 1e-5 || db <= 1e-5 {
            non_geometric.push(format!("{key} (dh={dh:.6}, db={db:.6})"));
        }
    }

    let mut stationary: Vec<&str> = non_geometric.iter().map(|s| s.split(' ').next().unwrap_or("")).collect();
    stationary.sort_unstable();
    assert_eq!(stationary, vec!["ear.thickness", "face.join"], "unexpected stationary knobs: {non_geometric:?}");
    assert_eq!((moved_head, moved_body), (34, 34));

    let f1 = FaceOverrides::new().set("face.join", 0.012).set("ear.thickness", 0.012).apply(&base_face).expect("apply");
    assert!((f1.join - 0.012).abs() < 1e-9 && (f1.ear_thickness - 0.012).abs() < 1e-9);
    let lm1 = HeadLandmarks::of_overrides(&man, &FaceOverrides::new().set("ear.thickness", 0.012)).expect("lm1");
    assert!((lm1.ear_thickness - 0.012).abs() < 1e-6);
}

#[test]
fn homo_head_macros_colors_and_explicit_precedence_work() {
    let s = style();
    let base_head = build(&one("skin", r##"{"op":"homo_head","sex":"male","subdiv":0}"##), &BuildParams::new(&s)).expect("base");
    let styled_head = build(
        &one("skin", r##"{"op":"homo_head","sex":"male","subdiv":0,"overrides":{"eye_scale":1.25,"jaw_narrow":0.90,"nose_scale":1.15,"ear_scale":1.15,"brow_ridge":1.25,"iris_ratio":0.56},"colors":{"skin":"skin_warm","lip":"lip_rose","iris":"iris_green","sclera":"sclera_cool"}}"##),
        &BuildParams::new(&s),
    )
    .expect("styled");
    assert_eq!(styled_head.open_edges, 0);
    assert!(max_mesh_displacement(&base_head.lods[0], &styled_head.lods[0]) > 0.002);
    let base_cols: BTreeSet<[u8; 4]> = base_head.lods[0].colors.iter().copied().collect();
    let styled_cols: BTreeSet<[u8; 4]> = styled_head.lods[0].colors.iter().copied().collect();
    assert_ne!(base_cols, styled_cols);

    let a = build(&one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"eye_scale":1.2,"eye.spacing":0.056}}"##), &BuildParams::new(&s)).expect("a");
    let b = build(&one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"eye.spacing":0.056,"eye_scale":1.2}}"##), &BuildParams::new(&s)).expect("b");
    assert_eq!(a.hash, b.hash);
}

#[test]
fn out_of_range_and_unknown_knobs_report_structured_path_and_code() {
    let s = style();
    let oor: Vec<(String, &str)> = vec![
        (one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"head_scale":3.0}}"##), "overrides.head_scale"),
        (one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"mouth.breadth":0.25}}"##), "overrides.mouth.breadth"),
        (one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0,"overrides":{"nose.length":0.5}}"##), "overrides.nose.length"),
        (one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0,"overrides":{"iris_ratio":0.10}}"##), "overrides.iris_ratio"),
        (with_rig(r##"{"sex":"female","overrides":{"mouth.breadth":0.005}}"##, "skin", r##"{"op":"homo_head","sex":"female","subdiv":0}"##), "overrides.mouth.breadth"),
        (one("fur", r##"{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0,"scales":{"snout_length":99.0}}"##), "scales.snout_length"),
        (one("fur", r##"{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0,"scale":0.001}"##), "scale"),
        (one("painted", r##"{"op":"pilus","style":"bob","length":2.5}"##), "length"),
        (one("painted", r##"{"op":"pilus","style":"bob","density":0.05}"##), "density"),
        (one("painted", r##"{"op":"pilus","style":"bob","eumelanin":9.5}"##), "eumelanin"),
        (one("painted", r##"{"op":"pilus","style":"bob","lod":5}"##), "lod"),
    ];
    for (json, suffix) in &oor {
        let er = build(json, &BuildParams::new(&s)).expect_err(&format!("expected OutOfRange on {suffix}"));
        assert_eq!(er.code, ErrorCode::OutOfRange, "{suffix}: {er}");
        assert!(er.path.ends_with(suffix), "want '{suffix}', got '{}'", er.path);
    }

    for op in ["homo_body", "homo_head"] {
        let bad_rel = one("skin", &format!(r##"{{"op":"{op}","sex":"female","subdiv":0,"overrides":{{"eye.radius":0.008,"eye.opening":0.050}}}}"##));
        assert_eq!(build(&bad_rel, &BuildParams::new(&s)).expect_err("Face::check").code, ErrorCode::Geometry);
    }

    let unk: Vec<(String, &str)> = vec![
        (one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"not_a_knob":1.0}}"##), "overrides.not_a_knob"),
        (one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"eye.bogus":0.02}}"##), "overrides.eye.bogus"),
        (one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"overrides":{"mouth.open":0.01}}"##), "overrides.mouth.open"),
        (one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0,"overrides":{"leg_scale":1.2}}"##), "overrides.leg_scale"),
        (one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0,"colors":{"hair":"dark"}}"##), "colors.hair"),
        (one("fur", r##"{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0,"scales":{"wingspan":1.5}}"##), "scales.wingspan"),
    ];
    for (json, suffix) in &unk {
        let er = build(json, &BuildParams::new(&s)).expect_err(&format!("expected UnknownField on {suffix}"));
        assert_eq!(er.code, ErrorCode::UnknownField, "{suffix}: {er}");
        assert!(er.path.ends_with(suffix), "want '{suffix}', got '{}'", er.path);
    }
}

#[test]
fn surface_tier_and_atlas_size_parse_and_reject_cleanly() {
    assert_eq!(knobs::surface_spec_from(None, None).unwrap(), SurfaceSpec { tier: SurfaceTier::Auto, atlas_size: None });
    for tier in SurfaceTier::ALL {
        for &sz in &ATLAS_SIZES {
            let sp = knobs::surface_spec_from(Some(tier.name()), Some(i64::from(sz))).unwrap();
            assert_eq!((sp, sp.resolved_size(tier)), (SurfaceSpec { tier, atlas_size: Some(sz) }, sz));
        }
    }
    let bad_t = knobs::surface_spec_from(Some("ultra"), None).expect_err("bad tier");
    assert_eq!((bad_t.code, bad_t.path.as_str()), (KnobErrorCode::InvalidChoice, "surface_tier"));
    for bad_sz in [-256_i64, 0, 128, 300, 2048] {
        let er = knobs::surface_spec_from(Some("atlas"), Some(bad_sz)).expect_err("bad size");
        assert_eq!((er.code, er.path.as_str()), (KnobErrorCode::OutOfRange, "atlas_size"));
    }

    let s = style();
    // Explicit `surface_tier: "parts"` matches default CPU `Auto` (`adapter_is_discrete = false`) bit-for-bit.
    let head_auto = build(&one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0}"##), &BuildParams::new(&s)).unwrap();
    let head_parts = build(&one("skin", r##"{"op":"homo_head","sex":"female","subdiv":0,"surface_tier":"parts","atlas_size":256}"##), &BuildParams::new(&s)).unwrap();
    assert_eq!(head_auto.hash, head_parts.hash);

    // Explicit `surface_tier: "atlas"` bakes anatomical UV atlases at the requested size while staying watertight.
    let body_parts = build(&one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0}"##), &BuildParams::new(&s)).unwrap();
    let body_atlas = build(&one("skin", r##"{"op":"homo_body","sex":"female","subdiv":0,"surface_tier":"atlas","atlas_size":1024}"##), &BuildParams::new(&s)).unwrap();
    assert_ne!(body_parts.hash, body_atlas.hash);
    assert_eq!(body_atlas.open_edges, 0);
    assert!(body_atlas.extras.textures.iter().any(|(k, t)| k.contains("+__atlas_skin_") && t.size == 1024));
    assert!(body_atlas.extras.textures.iter().any(|(k, t)| k.contains("+__atlas_eyes_") && t.size == 512));
    assert!(body_atlas.lods[0].has_tangents());

    let wolf_parts = build(&one("fur", r##"{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0}"##), &BuildParams::new(&s)).unwrap();
    let wolf_atlas = build(&one("fur", r##"{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0,"surface_tier":"atlas","atlas_size":512}"##), &BuildParams::new(&s)).unwrap();
    assert_ne!(wolf_parts.hash, wolf_atlas.hash);
    assert_eq!(wolf_atlas.open_edges, 0);
    assert!(wolf_atlas.extras.textures.iter().any(|(k, t)| k.contains("+__atlas_coat_") && t.size == 512));
    assert!(wolf_atlas.lods[0].has_tangents());

    for (mat, prefix) in [
        ("skin", r##""op":"homo_body","sex":"female","subdiv":0"##),
        ("skin", r##""op":"homo_head","sex":"female","subdiv":0"##),
        ("fur", r##""op":"body_plan","file":"plans/wolf.plan.json","subdiv":0"##),
    ] {
        let er_t = build(&one(mat, &format!(r##"{{{prefix},"surface_tier":"ultra"}}"##)), &BuildParams::new(&s)).expect_err("bad tier");
        assert_eq!(er_t.code, ErrorCode::WrongType);
        assert!(er_t.path.ends_with(".surface_tier"));
        for bad_sz in ["300", "512.5", "-256"] {
            let er_s = build(&one(mat, &format!(r##"{{{prefix},"atlas_size":{bad_sz}}}"##)), &BuildParams::new(&s)).expect_err("bad size");
            assert_eq!(er_s.code, ErrorCode::OutOfRange);
            assert!(er_s.path.ends_with(".atlas_size"));
        }
    }
}

#[test]
fn hands_flag_and_rig_consistency_checks() {
    let s = style();
    let omitted = build(&with_rig(r##"{"sex":"male","jaw":true}"##, "skin", r##"{"op":"homo_body","sex":"male","subdiv":0}"##), &BuildParams::new(&s)).expect("omitted");
    let false_h = build(&with_rig(r##"{"sex":"male","jaw":true,"hands":false}"##, "skin", r##"{"op":"homo_body","sex":"male","subdiv":0,"hands":false}"##), &BuildParams::new(&s)).expect("false");
    assert_eq!(omitted.hash, false_h.hash);

    let hands_true = with_rig(r##"{"sex":"male","jaw":true,"hands":true}"##, "skin", r##"{"op":"homo_body","sex":"male","subdiv":0,"hands":true}"##);
    let rig_only = build_rig_only(&Recipe::parse(&hands_true, &s).unwrap(), &BuildParams::new(&s)).unwrap().expect("rig");
    assert_eq!(build(&hands_true, &BuildParams::new(&s)).unwrap().rig.as_ref().unwrap(), &rig_only);

    let mismatches = [
        ("hands", with_rig(r##"{"sex":"male","jaw":true,"hands":true}"##, "skin", r##"{"op":"homo_body","sex":"male","subdiv":0,"hands":false}"##)),
        ("hands", with_rig(r##"{"sex":"male","jaw":true}"##, "skin", r##"{"op":"homo_body","sex":"male","subdiv":0,"hands":true}"##)),
        ("overrides.mouth.breadth", with_rig(r##"{"sex":"female","jaw":true,"overrides":{"mouth.breadth":0.060}}"##, "skin", r##"{"op":"homo_head","sex":"female","subdiv":0}"##)),
        ("overrides.mouth.breadth", with_rig(r##"{"sex":"female","jaw":true}"##, "skin", r##"{"op":"homo_head","sex":"female","subdiv":0,"overrides":{"mouth.breadth":0.060}}"##)),
        ("overrides.iris_ratio", with_rig(r##"{"sex":"female","jaw":true,"overrides":{"iris_ratio":0.55}}"##, "skin", r##"{"op":"homo_head","sex":"female","subdiv":0}"##)),
    ];
    for (want, json) in &mismatches {
        let p = Recipe::parse(json, &s).expect("syntax parses");
        let e1 = build_rig_only(&p, &BuildParams::new(&s)).expect_err(&format!("rig_only {want}"));
        assert_eq!(e1.code, ErrorCode::InvalidRig);
        assert!(e1.message.contains(want), "{e1}");
        let e2 = build(json, &BuildParams::new(&s)).expect_err(&format!("build {want}"));
        assert_eq!(e2.code, ErrorCode::InvalidRig);
        assert!(e2.message.contains(want), "{e2}");
    }

    let head_match = with_rig(
        r##"{"sex":"female","jaw":true,"overrides":{"mouth.breadth":0.058,"iris_ratio":0.48}}"##,
        "skin",
        r##"{"op":"homo_head","sex":"female","subdiv":0,"overrides":{"mouth.breadth":0.058,"iris_ratio":0.48},"colors":{"skin":"skin_warm","iris":"iris_green"}}"##,
    );
    assert_eq!(build(&head_match, &BuildParams::new(&s)).expect("matching homo_head").open_edges, 0);
}
