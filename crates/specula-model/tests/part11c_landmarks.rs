//! M6 Part 11c Wave A tests for persisted [`ModelLandmark`]s, [`AnatomyFacts`],
//! prop `"sockets"`/`"landmarks"`, `pilus` sibling `"host"` inheritance, and the
//! post-part secondary chain rig extension pass (`docs/design/REALISM_SIGHT_HANDLES.md` §3.1, §3.4).

use specula_model::{
    build, math3, BuildParams, ErrorCode, Model, ModelLandmark, Style, MAX_MODEL_LANDMARKS,
    MAX_MODEL_SECONDARY_BONES,
};

fn test_style() -> Style {
    Style::parse(
        r##"{
          "style": "landmarks_test",
          "palette": {
            "skin": "#d6a88c",
            "hair": "#3a2820",
            "metal": "#9aa3ad",
            "wood": "#6d4c33",
            "leather": "#5c3b24",
            "fur": "#7a7068"
          },
          "materials": {
            "painted": { "color": "#d6a88c", "roughness": 0.65 },
            "hair": { "color": "#3a2820", "roughness": 0.45 },
            "metal": { "color": "#9aa3ad", "roughness": 0.35, "metallic": 0.85 },
            "wood": { "color": "#6d4c33", "roughness": 0.72 },
            "leather": { "color": "#5c3b24", "roughness": 0.68 },
            "fur": { "color": "#7a7068", "roughness": 0.78 }
          }
        }"##,
    )
    .expect("test style parses")
}

fn find_lm<'a>(m: &'a Model, name: &str) -> &'a ModelLandmark {
    m.extras
        .landmarks
        .iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("missing landmark '{name}' (count={})", m.extras.landmarks.len()))
}

fn assert_landmarks_valid(m: &Model, label: &str) {
    let lms = &m.extras.landmarks;
    assert!(!lms.is_empty(), "{label}: expected non-empty landmarks");
    assert!(
        lms.len() <= MAX_MODEL_LANDMARKS,
        "{label}: {} landmarks exceed MAX_MODEL_LANDMARKS ({MAX_MODEL_LANDMARKS})",
        lms.len()
    );
    // Deterministic sorted order and uniqueness.
    for w in lms.windows(2) {
        assert!(w[0].name < w[1].name, "{label}: landmarks not strictly sorted: '{}' vs '{}'", w[0].name, w[1].name);
    }
    for lm in lms {
        assert!(lm.pos.iter().all(|v| v.is_finite()), "{label}.{}: non-finite pos {:?}", lm.name, lm.pos);
        assert!(lm.radius_m.is_finite() && lm.radius_m >= 0.0, "{label}.{}: bad radius {}", lm.name, lm.radius_m);
        let [r, u, f] = lm.frame;
        for (ax_name, ax) in [("right", r), ("up", u), ("forward", f)] {
            assert!(ax.iter().all(|v| v.is_finite()), "{label}.{}: non-finite {ax_name}", lm.name);
            let len = math3::length(ax);
            assert!((len - 1.0).abs() < 1e-3, "{label}.{}: {ax_name} length {len} != 1", lm.name);
        }
        assert!(math3::dot(r, u).abs() < 1e-3, "{label}.{}: right.up = {}", lm.name, math3::dot(r, u));
        assert!(math3::dot(r, f).abs() < 1e-3, "{label}.{}: right.fwd = {}", lm.name, math3::dot(r, f));
        assert!(math3::dot(u, f).abs() < 1e-3, "{label}.{}: up.fwd = {}", lm.name, math3::dot(u, f));
        let det = math3::dot(math3::cross(r, u), f);
        assert!((det - 1.0).abs() < 1e-3, "{label}.{}: frame det {det} != +1 (must be right-handed)", lm.name);
        if let Some(bi) = lm.bone_idx {
            let rig = m.rig.as_ref().expect("bone_idx set without rig");
            assert!((bi as usize) < rig.bones.len(), "{label}.{}: bone_idx {bi} out of bounds", lm.name);
        }
    }
}

#[test]
fn homo_body_male_female_anime_emit_valid_landmarks_and_anatomy_facts() {
    let style = test_style();
    let make = |sex: &str, style_mode: &str, expr: bool| -> Model {
        let recipe = format!(
            r##"{{
              "recipe": 1,
              "name": "person_{sex}_{style_mode}",
              "lods": [0.5],
              "rig": {{ "homo": {{ "sex": "{sex}", "style": "{style_mode}", "jaw": true, "expressions": {expr} }} }},
              "parts": [
                {{ "name": "body", "material": "painted",
                   "shape": {{ "op": "homo_body", "sex": "{sex}", "style": "{style_mode}", "subdiv": 1, "expressions": {expr} }} }}
              ]
            }}"##
        );
        build(&recipe, &BuildParams::new(&style)).expect("homo_body builds")
    };

    let male = make("male", "realistic", false);
    let female = make("female", "realistic", true);
    let anime = make("female", "anime", true);

    for (label, m, want_sex, want_style) in [
        ("male", &male, "male", "realistic"),
        ("female", &female, "female", "realistic"),
        ("anime", &anime, "female", "anime"),
    ] {
        assert_landmarks_valid(m, label);
        let rig = m.rig.as_ref().expect("rigged");

        // Core head, hand, pelvis, foot, and rig bone landmarks must be present and bound.
        for req in [
            "head.eye_l.pupil",
            "head.eye_r.pupil",
            "head.eyes_mid",
            "head.face.menton",
            "head.mouth.stomion",
            "head.nose.tip",
            "head.vertex",
            "hand.grip_l",
            "hand.grip_r",
            "hand.palm_l",
            "hand.palm_r",
            "thumb.tip_l",
            "thumb.tip_r",
            "index.tip_l",
            "index.tip_r",
            "pelvis.seat",
            "foot.ball_l",
            "foot.ball_r",
            "bone.hips",
            "bone.head",
            "bone.hand_l",
            "bone.foot_l",
        ] {
            let lm = find_lm(m, req);
            assert!(lm.bone_idx.is_some(), "{label}.{req}: expected resolved bone_idx");
        }

        // Verify specific bone bindings.
        assert_eq!(find_lm(m, "head.face.menton").bone_idx, rig.find("jaw").map(|i| i as u16));
        assert_eq!(find_lm(m, "hand.grip_l").bone_idx, rig.find("hand_l").map(|i| i as u16));
        assert_eq!(find_lm(m, "hand.grip_r").bone_idx, rig.find("hand_r").map(|i| i as u16));
        assert_eq!(find_lm(m, "pelvis.seat").bone_idx, rig.find("hips").map(|i| i as u16));
        assert_eq!(find_lm(m, "foot.ball_l").bone_idx, rig.find("foot_l").map(|i| i as u16));
        assert!(find_lm(m, "hand.grip_l").radius_m > 0.01);
        assert!(find_lm(m, "head.eye_l.pupil").radius_m > 0.008);

        // Mirror symmetry across X = 0 for left/right hand and foot landmarks.
        let gl = find_lm(m, "hand.grip_l").pos;
        let gr = find_lm(m, "hand.grip_r").pos;
        assert!((gl[0] + gr[0]).abs() < 1e-4 && (gl[1] - gr[1]).abs() < 1e-4 && (gl[2] - gr[2]).abs() < 1e-4);

        // AnatomyFacts checks.
        let a = m.extras.anatomy.as_ref().expect("anatomy facts present");
        assert_eq!(a.kind, "homo_body");
        assert_eq!(a.sex.as_deref(), Some(want_sex));
        assert_eq!(a.style_mode.as_deref(), Some(want_style));
        assert!(a.stature_m.is_some_and(|v| v > 1.2 && v < 2.2));
        assert!(a.head_height_m.is_some_and(|v| v > 0.14 && v < 0.40));
        assert!(a.heads_in_stature.is_some_and(|v| v > 4.5 && v < 9.5));
        assert!(a.eye_radius_m.is_some_and(|v| v > 0.008));
        assert!(a.eye_opening_m.is_some_and(|v| v > 0.015));
        assert!(a.eye_height_m.is_some_and(|v| v > 0.005));
        assert!(a.eye_to_head_ratio.is_some_and(|v| v > 0.10 && v < 0.50));
        assert!(a.eye_height_ratio.is_some_and(|v| v > 0.15 && v < 1.20));
        assert!(!a.traits.is_empty());
        assert!(!a.bone_ratios.is_empty());

        // Report includes counts.
        let procgen = m.report().get("procgen").cloned().expect("procgen report");
        assert_eq!(procgen.get("landmarks").and_then(|v| v.as_f64()), Some(m.extras.landmarks.len() as f64));
        assert_eq!(procgen.get("anatomy").and_then(|v| v.as_str()), Some("homo_body"));
    }

    // Anime proportions vs realistic female: bigger eyes, larger iris_ratio, fewer heads in stature.
    let af = female.extras.anatomy.as_ref().unwrap();
    let aa = anime.extras.anatomy.as_ref().unwrap();
    assert!(aa.eye_height_ratio.unwrap() > af.eye_height_ratio.unwrap(), "anime eyes taller than realistic");
    assert!(aa.iris_ratio.unwrap() > af.iris_ratio.unwrap(), "anime iris_ratio (0.50) > realistic (0.41)");
    assert!(aa.heads_in_stature.unwrap() < af.heads_in_stature.unwrap(), "anime head larger relative to stature");

    // On expressions rig, pupil resolves to eye_l; on 19-bone rig without eye_l, pupil resolves to head.
    let rig_f = female.rig.as_ref().unwrap();
    let rig_m = male.rig.as_ref().unwrap();
    assert_eq!(find_lm(&female, "head.eye_l.pupil").bone_idx, rig_f.find("eye_l").map(|i| i as u16));
    assert_eq!(find_lm(&male, "head.eye_l.pupil").bone_idx, rig_m.find("head").map(|i| i as u16));
}

#[test]
fn homo_head_and_body_plan_wolf_emit_valid_landmarks_and_facts() {
    let style = test_style();

    let head_recipe = r##"{
      "recipe": 1,
      "name": "head_only",
      "lods": [0.5],
      "rig": { "homo": { "sex": "female", "jaw": true } },
      "parts": [
        { "name": "head", "material": "painted", "shape": { "op": "homo_head", "sex": "female", "subdiv": 1 } }
      ]
    }"##;
    let hm = build(head_recipe, &BuildParams::new(&style)).expect("homo_head builds");
    assert_landmarks_valid(&hm, "homo_head");
    assert!(hm.extras.landmarks.len() >= 54);
    let hrig = hm.rig.as_ref().unwrap();
    assert_eq!(find_lm(&hm, "head.eye_l.pupil").bone_idx, hrig.find("head").map(|i| i as u16));
    assert_eq!(find_lm(&hm, "head.face.menton").bone_idx, hrig.find("jaw").map(|i| i as u16));
    let ha = hm.extras.anatomy.as_ref().expect("homo_head anatomy facts");
    assert_eq!(ha.kind, "homo_head");
    assert_eq!(ha.sex.as_deref(), Some("female"));

    let wolf_recipe = r##"{
      "recipe": 1,
      "name": "wolf_landmarks",
      "lods": [0.5],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        { "name": "body", "material": "fur", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 1 } }
      ]
    }"##;
    let wm = build(wolf_recipe, &BuildParams::new(&style)).expect("wolf builds");
    assert_landmarks_valid(&wm, "wolf");
    for req in [
        "trunk.withers",
        "trunk.croup",
        "trunk.chest_keel",
        "trunk.waist",
        "anchor.mane_collar",
        "anchor.tail_plume",
        "mouth.hinge",
        "mouth.upper_lip",
        "mouth.lower_lip",
    ] {
        let lm = find_lm(&wm, req);
        assert!(lm.bone_idx.is_some(), "wolf.{req}: expected resolved bone_idx");
    }
    assert!(
        wm.extras.landmarks.iter().any(|l| l.name.starts_with("branch.") && l.name.ends_with(".tip")),
        "wolf should emit branch.<name>.tip landmarks"
    );
    let wa = wm.extras.anatomy.as_ref().expect("wolf anatomy facts");
    assert_eq!(wa.kind, "body_plan");
    assert_eq!(wa.style_mode.as_deref(), Some("wolf"));
    assert!(wa.sex.is_none());
    assert!(wa.stature_m.is_some_and(|h| h > 0.3));
    assert!(!wa.bone_ratios.is_empty());
}

#[test]
fn prop_sockets_transform_through_ops_and_finish_hash_and_validate_strictly() {
    let style = test_style();

    // Sword with part-level "sockets" + top-level "landmarks" alias, transformed by part ops + finish.
    let sword = r##"{
      "recipe": 1,
      "name": "test_sword",
      "lods": [],
      "rig": { "bones": [ { "name": "root", "head": [0, 0, 0], "tail": [0, 1.0, 0] } ] },
      "parts": [
        {
          "name": "hilt",
          "material": "leather",
          "shape": { "op": "cylinder", "radius": 0.018, "height": 0.22 },
          "ops": [ { "op": "move", "by": [0, 0.10, 0] } ],
          "sockets": {
            "hilt.grip": { "at": [0, 0.11, 0], "bone": "root", "forward": [0, 0, 1], "up": [0, 1, 0], "radius": 0.018 }
          }
        },
        {
          "name": "blade",
          "material": "metal",
          "shape": { "op": "box", "size": [0.04, 0.85, 0.01] },
          "ops": [ { "op": "move", "by": [0, 0.32, 0] } ]
        }
      ],
      "landmarks": {
        "blade.tip": { "at": [0, 1.17, 0], "bone": "root", "forward": [0, 1, 0], "radius": 0.005 }
      },
      "finish": [ { "op": "move", "by": [0.5, 0.0, -0.25] } ]
    }"##;
    let m = build(sword, &BuildParams::new(&style)).expect("sword builds");
    assert_landmarks_valid(&m, "sword");
    assert!(m.extras.anatomy.is_none(), "prop has no anatomy facts");
    assert_eq!(m.extras.landmarks.len(), 2);

    let grip = find_lm(&m, "hilt.grip");
    assert_eq!(grip.bone_idx, Some(0));
    // Local [0, 0.11, 0] + part move [0, 0.10, 0] + finish [0.5, 0, -0.25] = [0.5, 0.21, -0.25].
    assert!((grip.pos[0] - 0.5).abs() < 1e-4 && (grip.pos[1] - 0.21).abs() < 1e-4 && (grip.pos[2] + 0.25).abs() < 1e-4);
    assert!((grip.radius_m - 0.018).abs() < 1e-5);

    let tip = find_lm(&m, "blade.tip");
    assert!((tip.pos[0] - 0.5).abs() < 1e-4 && (tip.pos[1] - 1.17).abs() < 1e-4 && (tip.pos[2] + 0.25).abs() < 1e-4);

    // Moving a declared socket MUST change Model::hash.
    let sword_moved = sword.replace("[0, 0.11, 0]", "[0, 0.14, 0]");
    let m2 = build(&sword_moved, &BuildParams::new(&style)).expect("moved sword builds");
    assert_ne!(m.hash, m2.hash, "declared socket edit must change Model::hash");

    // Strict validation error cases.
    let bad_cases: &[(&str, &str, ErrorCode)] = &[
        (
            "unknown_field",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"at":[0,0,0],"bogus":1}}}"#,
            ErrorCode::UnknownField,
        ),
        (
            "missing_at",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"radius":0.1}}}"#,
            ErrorCode::MissingField,
        ),
        (
            "both_aliases",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"a":{"at":[0,0,0]}},"landmarks":{"b":{"at":[0,0,0]}}}"#,
            ErrorCode::WrongType,
        ),
        (
            "zero_forward",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"at":[0,0,0],"forward":[0,0,0]}}}"#,
            ErrorCode::OutOfRange,
        ),
        (
            "collinear_axes",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"at":[0,0,0],"forward":[0,1,0],"up":[0,2,0]}}}"#,
            ErrorCode::OutOfRange,
        ),
        (
            "negative_radius",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"at":[0,0,0],"radius":-0.1}}}"#,
            ErrorCode::OutOfRange,
        ),
        (
            "bone_without_rig",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"at":[0,0,0],"bone":"root"}}}"#,
            ErrorCode::MissingField,
        ),
        (
            "unknown_bone",
            r#"{"name":"e","rig":{"bones":[{"name":"root","head":[0,0,0]}]},"parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]}}],"sockets":{"g":{"at":[0,0,0],"bone":"ghost"}}}"#,
            ErrorCode::UnknownName,
        ),
        (
            "duplicate_socket",
            r#"{"name":"e","parts":[{"name":"p","material":"metal","shape":{"op":"box","size":[1,1,1]},"sockets":{"g":{"at":[0,0,0]}}}],"sockets":{"g":{"at":[1,0,0]}}}"#,
            ErrorCode::Duplicate,
        ),
    ];
    for &(label, text, want_code) in bad_cases {
        let er = build(text, &BuildParams::new(&style)).expect_err(&format!("{label} must fail"));
        assert_eq!(er.code, want_code, "{label}: got {:?}", er);
    }

    // Over MAX_MODEL_LANDMARKS rejected with ErrorCode::Limit.
    let entries: Vec<String> = (0..=MAX_MODEL_LANDMARKS)
        .map(|i| format!(r#""s_{i}": {{"at": [0, 0, 0]}}"#))
        .collect();
    let too_many = format!(
        r#"{{"name":"many","parts":[{{"name":"p","material":"metal","shape":{{"op":"box","size":[1,1,1]}}}}],"sockets":{{{}}}}}"#,
        entries.join(",")
    );
    let er = build(&too_many, &BuildParams::new(&style)).expect_err("over MAX_MODEL_LANDMARKS must fail");
    assert_eq!(er.code, ErrorCode::Limit);
}

#[test]
fn pilus_host_inherits_morphed_anime_head_and_rejects_invalid_hosts() {
    let style = test_style();

    // Anime body with oversized head_scale=1.35 + trunk_scale=0.90 vs default sex-only pilus.
    let anime_with_host = r##"{
      "recipe": 1,
      "name": "anime_hosted_hair",
      "lods": [],
      "parts": [
        { "name": "hero_body", "material": "painted",
          "shape": { "op": "homo_body", "sex": "female", "stature": 1.66, "style": "anime", "subdiv": 1,
                     "overrides": { "head_scale": 1.35, "trunk_scale": 0.90 } } },
        { "name": "hair", "material": "hair",
          "shape": { "op": "pilus", "style": "bob", "host": "hero_body" } }
      ]
    }"##;
    let anime_unhosted = r##"{
      "recipe": 1,
      "name": "anime_unhosted_hair",
      "lods": [],
      "parts": [
        { "name": "hero_body", "material": "painted",
          "shape": { "op": "homo_body", "sex": "female", "stature": 1.66, "style": "anime", "subdiv": 1,
                     "overrides": { "head_scale": 1.35, "trunk_scale": 0.90 } } },
        { "name": "hair", "material": "hair",
          "shape": { "op": "pilus", "style": "bob", "sex": "female", "stature": 1.66 } }
      ]
    }"##;
    let m_hosted = build(anime_with_host, &BuildParams::new(&style)).expect("hosted anime builds");
    let m_unhosted = build(anime_unhosted, &BuildParams::new(&style)).expect("unhosted builds");

    // Find hair material vertex max_y for both models and compare against morphed head.vertex.
    let hair_max_y = |m: &Model| -> f32 {
        let mut found = false;
        let mut max_y = f32::NEG_INFINITY;
        for p in m.lods[0]
            .parts
            .iter()
            .filter(|p| p.material == "hair" || p.material.starts_with("hair+"))
        {
            found = true;
            let range = (p.first_index as usize)..((p.first_index + p.index_count) as usize);
            for &vi in &m.lods[0].indices[range] {
                max_y = max_y.max(m.lods[0].positions[vi as usize][1]);
            }
        }
        assert!(found, "hair part");
        max_y
    };
    let vertex_y = find_lm(&m_hosted, "head.vertex").pos[1];
    let hy_hosted = hair_max_y(&m_hosted);
    let hy_unhosted = hair_max_y(&m_unhosted);
    // Unhosted hair (re-derived from default realistic sex/stature) sits buried below the enlarged
    // anime crown, while hosted hair inherits the exact morphed skull and clears `head.vertex` with
    // natural scalp volume loft.
    assert!(
        hy_unhosted < vertex_y,
        "expected unhosted hair top ({hy_unhosted:.4}) to fall below enlarged anime head.vertex ({vertex_y:.4})"
    );
    let loft = hy_hosted - vertex_y;
    assert!(
        (0.005..=0.070).contains(&loft),
        "hosted hair top ({hy_hosted:.4}) must sit cleanly above morphed head.vertex ({vertex_y:.4}); loft={loft:.4}"
    );

    // Shifting body stature via `leg_scale: 1.25` must move hosted hair in exact lockstep with `head.vertex`.
    let anime_tall = anime_with_host.replace(
        r#""head_scale": 1.35, "trunk_scale": 0.90"#,
        r#""head_scale": 1.35, "trunk_scale": 0.90, "leg_scale": 1.25"#,
    );
    let m_tall = build(&anime_tall, &BuildParams::new(&style)).expect("tall anime builds");
    let vertex_tall = find_lm(&m_tall, "head.vertex").pos[1];
    let hy_tall = hair_max_y(&m_tall);
    let dv = vertex_tall - vertex_y;
    let dh = hy_tall - hy_hosted;
    assert!(dv > 0.12, "expected leg_scale 1.25 to raise head.vertex by >12 cm, got {dv:.4}");
    assert!(
        (dh - dv).abs() < 0.003,
        "hosted hair must shift in exact lockstep with morphed head: d_hair={dh:.4} vs d_vertex={dv:.4}"
    );

    // Forward-referenced homo_head host (hair listed BEFORE host part) works cleanly too.
    let forward_host = r##"{
      "recipe": 1,
      "name": "forward_host",
      "lods": [],
      "parts": [
        { "name": "hair", "material": "hair", "shape": { "op": "pilus", "style": "short_crop", "host": "head_part" } },
        { "name": "head_part", "material": "painted", "shape": { "op": "homo_head", "sex": "male", "style": "anime", "subdiv": 0 } }
      ]
    }"##;
    assert!(build(forward_host, &BuildParams::new(&style)).is_ok());

    // Creature body_plan host with scale override works cleanly.
    let wolf_host = r##"{
      "recipe": 1,
      "name": "scaled_wolf_mane",
      "lods": [],
      "parts": [
        { "name": "wolf", "material": "fur", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "scale": 1.4, "subdiv": 0 } },
        { "name": "mane", "material": "hair", "shape": { "op": "pilus", "style": "lion_mane", "host": "wolf" } }
      ]
    }"##;
    assert!(build(wolf_host, &BuildParams::new(&style)).is_ok());

    // Invalid host error cases with paths.
    let bad_hosts: &[(&str, &str, ErrorCode)] = &[
        (
            "unknown_host",
            r#"{"name":"e","parts":[{"name":"h","material":"hair","shape":{"op":"pilus","style":"bob","host":"missing"}}]}"#,
            ErrorCode::UnknownName,
        ),
        (
            "self_host",
            r#"{"name":"e","parts":[{"name":"h","material":"hair","shape":{"op":"pilus","style":"bob","host":"h"}}]}"#,
            ErrorCode::WrongType,
        ),
        (
            "non_anatomy_host",
            r#"{"name":"e","parts":[{"name":"b","material":"metal","shape":{"op":"box","size":[1,1,1]}},{"name":"h","material":"hair","shape":{"op":"pilus","style":"bob","host":"b"}}]}"#,
            ErrorCode::WrongType,
        ),
        (
            "species_mismatch",
            r#"{"name":"e","parts":[{"name":"b","material":"painted","shape":{"op":"homo_head","sex":"female","subdiv":0}},{"name":"h","material":"hair","shape":{"op":"pilus","style":"lion_mane","host":"b"}}]}"#,
            ErrorCode::WrongType,
        ),
        (
            "host_and_sex_conflict",
            r#"{"name":"e","parts":[{"name":"b","material":"painted","shape":{"op":"homo_head","sex":"female","subdiv":0}},{"name":"h","material":"hair","shape":{"op":"pilus","style":"bob","host":"b","sex":"female"}}]}"#,
            ErrorCode::WrongType,
        ),
    ];
    for &(label, text, want_code) in bad_hosts {
        let er = build(text, &BuildParams::new(&style)).expect_err(&format!("{label} must fail"));
        assert_eq!(er.code, want_code, "{label}: got {:?}", er);
        assert!(er.path.contains("host"), "{label}: error path '{}' should mention host", er.path);
    }
}

#[test]
fn pilus_chain_bones_merge_into_rig_with_intact_weights_and_secondary_meta() {
    let style = test_style();

    let recipe = r##"{
      "recipe": 1,
      "name": "rigged_hair_chains",
      "lods": [0.5],
      "rig": { "homo": { "sex": "female", "stature": 1.66, "jaw": true } },
      "parts": [
        { "name": "body", "material": "painted", "shape": { "op": "homo_body", "sex": "female", "stature": 1.66, "subdiv": 1 } },
        { "name": "hair", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body" } }
      ]
    }"##;
    let m = build(recipe, &BuildParams::new(&style)).expect("rigged hair chains build");
    let rig = m.rig.as_ref().expect("rig present");
    rig.validate().expect("extended rig is valid");

    // Base homo rig has 19 bones; long_layered appends 4 chains × 3 bones = 12 chain bones -> 31 total.
    assert_eq!(m.extras.secondary_chains.len(), 4);
    let total_chain_bones: usize = m.extras.secondary_chains.iter().map(|c| c.bones.len()).sum();
    assert_eq!(total_chain_bones, 12);
    assert_eq!(rig.bones.len(), 19 + 12);

    let head_idx = rig.find("head").expect("head bone") as u16;
    let mut chain_bone_set = std::collections::BTreeSet::new();
    for ch in &m.extras.secondary_chains {
        assert_eq!(ch.host_parent, head_idx);
        assert_eq!(ch.host_parent_name, "head");
        assert!(!ch.is_creature_fur);
        assert_eq!(ch.bones.len(), 3);
        assert_eq!(rig.bones[ch.bones[0] as usize].parent, Some(head_idx as usize));
        assert_eq!(rig.bones[ch.bones[1] as usize].parent, Some(ch.bones[0] as usize));
        assert_eq!(rig.bones[ch.bones[2] as usize].parent, Some(ch.bones[1] as usize));
        for &b in &ch.bones {
            chain_bone_set.insert(b as u8);
        }
    }

    // Verify LOD0 hair vertices actually carry non-zero weights on the appended chain bones (not folded onto head!).
    let lod0 = &m.lods[0];
    let chain_weighted_verts = lod0
        .joints
        .iter()
        .zip(&lod0.weights)
        .filter(|(js, ws)| js.iter().zip(ws.iter()).any(|(&b, &w)| w > 0 && chain_bone_set.contains(&b)))
        .count();
    assert!(chain_weighted_verts > 20, "expected hair vertices weighted to chain bones, got {chain_weighted_verts}");

    // Report lists secondary chain counts.
    let procgen = m.report().get("procgen").cloned().expect("procgen");
    assert_eq!(procgen.get("secondary_chains").and_then(|v| v.as_f64()), Some(4.0));
    assert_eq!(procgen.get("secondary_chain_bones").and_then(|v| v.as_f64()), Some(12.0));

    // Disabling chains with `"chains": false` leaves base 19-bone rig & empty secondary_chains.
    let no_chains = recipe.replace(r#""host": "body""#, r#""host": "body", "chains": false"#);
    let m_off = build(&no_chains, &BuildParams::new(&style)).expect("chains=false builds");
    assert_eq!(m_off.rig.as_ref().unwrap().bones.len(), 19);
    assert!(m_off.extras.secondary_chains.is_empty());

    // Duplicate pilus parts with colliding chain names disambiguate cleanly and cap at MAX_MODEL_SECONDARY_BONES (64).
    let multi = r##"{
      "recipe": 1,
      "name": "multi_chains",
      "lods": [],
      "rig": { "homo": { "sex": "female", "stature": 1.66, "jaw": true } },
      "parts": [
        { "name": "body", "material": "painted", "shape": { "op": "homo_body", "sex": "female", "stature": 1.66, "subdiv": 0 } },
        { "name": "h1", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body", "lod": 2 } },
        { "name": "h2", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body", "lod": 2 } },
        { "name": "h3", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body", "lod": 2 } },
        { "name": "h4", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body", "lod": 2 } },
        { "name": "h5", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body", "lod": 2 } },
        { "name": "h6", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "host": "body", "lod": 2 } }
      ]
    }"##;
    let m_multi = build(multi, &BuildParams::new(&style)).expect("multi-pilus builds");
    m_multi.rig.as_ref().unwrap().validate().expect("disambiguated rig valid");
    let multi_sec: usize = m_multi.extras.secondary_chains.iter().map(|c| c.bones.len()).sum();
    assert!(
        multi_sec > 24 && multi_sec <= MAX_MODEL_SECONDARY_BONES,
        "expected 25..={MAX_MODEL_SECONDARY_BONES} secondary bones across 6 parts, got {multi_sec}"
    );
}

#[test]
fn determinism_and_existing_prop_hashes_unchanged() {
    let style = test_style();

    let char_recipe = r##"{
      "recipe": 1,
      "name": "det_char",
      "lods": [0.5],
      "rig": { "homo": { "sex": "female", "stature": 1.66, "jaw": true } },
      "parts": [
        { "name": "body", "material": "painted", "shape": { "op": "homo_body", "sex": "female", "stature": 1.66, "subdiv": 1 } },
        { "name": "hair", "material": "hair", "shape": { "op": "pilus", "style": "ponytail", "host": "body" } }
      ],
      "sockets": { "belt.sheath": { "at": [0.16, 0.92, 0.0], "bone": "hips", "radius": 0.02 } }
    }"##;
    let a = build(char_recipe, &BuildParams::new(&style)).expect("build a");
    let b = build(char_recipe, &BuildParams::new(&style)).expect("build b");
    assert_eq!(a.hash, b.hash);
    assert_eq!(a.extras.landmarks, b.extras.landmarks);
    assert_eq!(a.extras.anatomy, b.extras.anatomy);
    assert_eq!(a.extras.secondary_chains, b.extras.secondary_chains);

    // Unrigged prop without sockets has empty landmarks/anatomy/secondary_chains and deterministic hash.
    let prop_recipe = r##"{
      "recipe": 1,
      "name": "plain_box",
      "lods": [],
      "parts": [ { "name": "b", "material": "wood", "shape": { "op": "box", "size": [0.5, 0.5, 0.5] } } ]
    }"##;
    let p1 = build(prop_recipe, &BuildParams::new(&style)).expect("prop 1");
    let p2 = build(prop_recipe, &BuildParams::new(&style)).expect("prop 2");
    assert_eq!(p1.hash, p2.hash);
    assert!(p1.extras.landmarks.is_empty());
    assert!(p1.extras.anatomy.is_none());
    assert!(p1.extras.secondary_chains.is_empty());
    assert_eq!(p1.report().get("procgen"), Some(&specula_core::Json::Null));
}
