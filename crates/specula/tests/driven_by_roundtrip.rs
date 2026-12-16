//! Mechanical anti-drift round-trip mutation test suite (`docs/design/REALISM_SIGHT_HANDLES.md` §5).
//!
//! For representative `homo_body` (male, female, anime), `homo_head`, `body_plan` (wolf, lion,
//! horse, dragon), and `pilus` recipes:
//! 1. Inspect via `sight_nodes` (`inspect_recipe` + `answer_modern`).
//! 2. Verify top-level `knobs` and per-caliper/node `driven_by` (`<= 6` handles, all valid keys).
//! 3. Parse the emitted `path` (and `rig_path` when lockstep applies) on `(caliper, knob_id)`
//!    pairs, mutate the recipe JSON by a legal `Δ` inside `[min, max]`, rebuild via
//!    `specula_model::build` + `sight_nodes`, and assert BOTH rebuild succeeds AND the target
//!    caliper shifts by `> 0.5 mm` in the expected direction!

use specula::nodes_view::inspect::{answer_modern, inspect_recipe};
use specula::nodes_view::Ask;
use specula_core::Json;
use specula_model::{BuildParams, Style};

fn test_style() -> Style {
    Style::parse(
        r##"{"style":"t","palette":{"dark":"#202020"},"materials":{"skin":{"color":"#cfa68e","roughness":0.55},"fur":{"color":"#8a7456","roughness":0.82},"hair":{"color":"#302218","roughness":0.42}}}"##,
    )
    .expect("style")
}

/// Sets a numeric value at a dotted/indexed JSON path such as:
/// - `parts[0].shape.stature`
/// - `parts[0].shape.overrides.torso_chest`
/// - `parts[0].shape.scales.snout_length`
/// - `rig.homo.stature`
/// - `rig.body_plan.scales.height`
fn set_json_path(root: &mut Json, path: &str, value: f64) {
    let segs: Vec<&str> = path.split('.').collect();
    set_path_rec(root, &segs, value);
}

fn set_path_rec(node: &mut Json, segs: &[&str], value: f64) {
    let Some((&head, tail)) = segs.split_first() else { return };
    if let Some((arr_key, rest)) = head.split_once('[') {
        let idx: usize = rest.trim_end_matches(']').parse().expect("valid array index");
        if let Json::Obj(fields) = node {
            if let Some((_, Json::Arr(items))) = fields.iter_mut().find(|(k, _)| k == arr_key) {
                if let Some(elem) = items.get_mut(idx) {
                    set_path_rec(elem, tail, value);
                }
            }
        }
        return;
    }
    if tail.is_empty() {
        node.set(head, Json::from(value));
        return;
    }
    // Ensure intermediate object exists (e.g. `overrides`, `traits`, `scales`).
    if node.get(head).is_none() {
        node.set(head, Json::obj::<&str>([]));
    }
    if let Json::Obj(fields) = node {
        if let Some((_, child)) = fields.iter_mut().find(|(k, _)| k == head) {
            // Recipe `overrides` stores fine facial knobs as flat dotted keys (e.g. `"mouth.breadth"`).
            if head == "overrides" && tail.len() > 1 {
                let dotted = tail.join(".");
                child.set(&dotted, Json::from(value));
            } else {
                set_path_rec(child, tail, value);
            }
        }
    }
}

fn inspect_json(recipe_text: &str, extra_ask: &str, style: &Style) -> Json {
    let ask_str = if extra_ask.is_empty() {
        r#"{"recipe":"recipes/test.json","max_nodes":256,"max_links":512,"show_skeleton":true,"show_calipers":true}"#.to_owned()
    } else {
        format!(r#"{{"recipe":"recipes/test.json","max_nodes":256,"max_links":512,"show_skeleton":true,"show_calipers":true,{extra_ask}}}"#)
    };
    let ask = Ask::parse(&Json::parse(&ask_str).expect("ask json")).expect("ask parse");
    let data = inspect_recipe(recipe_text, &ask, style)
        .expect("inspect_recipe ok")
        .expect("modern recipe");
    let out = answer_modern(&data, &ask);
    assert!(!out.is_error, "sight_nodes returned error");
    let specula_protocol::Content::Text(txt) = &out.content[0] else { panic!("expected text") };
    Json::parse(txt).expect("valid answer json")
}

fn caliper_mm(ans: &Json, name: &str) -> f64 {
    ans.get("calipers")
        .and_then(Json::as_array)
        .expect("calipers array")
        .iter()
        .find(|c| c.get("name").and_then(Json::as_str) == Some(name))
        .unwrap_or_else(|| panic!("missing caliper '{name}'"))
        .get("actual_mm")
        .and_then(Json::as_f64)
        .expect("actual_mm")
}

/// Verifies every `driven_by` reference on calipers/nodes/anomalies resolves in top-level `knobs`
/// and obeys `<= 6` handles.
fn assert_knobs_well_formed(ans: &Json) {
    let knobs = ans.get("knobs").and_then(Json::as_object).expect("top-level knobs object");
    assert!(!knobs.is_empty(), "knobs map must be non-empty");
    for section in ["calipers", "anomalies", "nodes"] {
        for item in ans.get(section).and_then(Json::as_array).unwrap_or(&[]) {
            if let Some(db) = item.get("driven_by").and_then(Json::as_array) {
                assert!(db.len() <= 6, "{section} driven_by len {} > 6", db.len());
                for id in db {
                    let id_str = id.as_str().expect("knob id string");
                    assert!(
                        knobs.iter().any(|(k, _)| k == id_str),
                        "driven_by id '{id_str}' in {section} missing from top-level knobs"
                    );
                }
            }
        }
    }
}

/// Mutates `knob_id` on `recipe_text` using the emitted `path` (and `rig_path` if present),
/// rebuilds via `specula_model::build` + `sight_nodes`, and asserts the target caliper shifts
/// by `> 0.5 mm` in `expected_sign` (`+1.0` = grows, `-1.0` = shrinks).
fn roundtrip_mutate_caliper(
    recipe_text: &str,
    caliper_name: &str,
    knob_id: &str,
    delta_frac: f64,
    expected_sign: f64,
    style: &Style,
) -> f64 {
    let before = inspect_json(recipe_text, "", style);
    assert_knobs_well_formed(&before);

    // Assert the caliper actually declares `knob_id` in its `driven_by`!
    let cal_entry = before
        .get("calipers")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .find(|c| c.get("name").and_then(Json::as_str) == Some(caliper_name))
        .unwrap_or_else(|| panic!("caliper '{caliper_name}' not found"));
    let db = cal_entry.get("driven_by").and_then(Json::as_array).expect("caliper driven_by");
    assert!(
        db.iter().any(|v| v.as_str() == Some(knob_id)),
        "caliper '{caliper_name}' driven_by {db:?} does not include '{knob_id}'"
    );

    let knob = before.get("knobs").and_then(|k| k.get(knob_id)).unwrap_or_else(|| panic!("missing knob '{knob_id}'"));
    let path = knob.get("path").and_then(Json::as_str).expect("knob path");
    let rig_path = knob.get("rig_path").and_then(Json::as_str);
    let min = knob.get("min").and_then(Json::as_f64).expect("knob min");
    let max = knob.get("max").and_then(Json::as_f64).expect("knob max");
    let current = knob.get("current").and_then(Json::as_f64).expect("knob current");
    assert!(min < max && current >= min - 1e-4 && current <= max + 1e-4, "knob {knob_id}: {current} not in [{min}, {max}]");

    let target_val = (current + (max - min) * delta_frac).clamp(min + 1e-3, max - 1e-3);
    let mut mutated = Json::parse(recipe_text).expect("parse recipe");
    set_json_path(&mut mutated, path, target_val);
    if let Some(rp) = rig_path {
        set_json_path(&mut mutated, rp, target_val);
    }
    let mutated_text = mutated.to_string();

    // 1. Rebuild via `specula_model::build` must succeed cleanly!
    let bp = BuildParams::new(style);
    let built = specula_model::build(&mutated_text, &bp)
        .unwrap_or_else(|e| panic!("mutated recipe failed specula_model::build ({knob_id}={target_val} at {path}): {e}"));
    assert!(!built.lods.is_empty());

    // 2. Re-inspect via `sight_nodes` and assert caliper moved > 0.5 mm in expected direction!
    let after = inspect_json(&mutated_text, "", style);
    let mm_before = caliper_mm(&before, caliper_name);
    let mm_after = caliper_mm(&after, caliper_name);
    let shift_mm = mm_after - mm_before;
    assert!(
        shift_mm * expected_sign > 0.5,
        "caliper '{caliper_name}' did not shift > 0.5 mm in expected direction for {knob_id} ({current:.3} -> {target_val:.3}): before={mm_before:.2}mm after={mm_after:.2}mm shift={shift_mm:+.2}mm"
    );
    shift_mm
}

#[test]
fn driven_by_roundtrip_homo_body_male_female_anime_and_param_indirection() {
    let style = test_style();

    // 1. Rigged male homo_body (verifies `rig_path` lockstep!).
    let male = r#"{"recipe":1,"name":"male","rig":{"homo":{"sex":"male","stature":1.76,"weight":78.0,"jaw":true}},"parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"male","stature":1.76,"weight":78.0,"subdiv":0}}]}"#;
    roundtrip_mutate_caliper(male, "stature", "stature", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(male, "chest_breadth", "overrides.torso_chest", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "waist_breadth", "overrides.torso_waist", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "hip_breadth", "overrides.torso_hips", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "arm_length_l", "overrides.arm_scale", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "leg_length_l", "overrides.leg_scale", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "bigonial_jaw_breadth", "overrides.jaw_narrow", -0.18, -1.0, &style);
    roundtrip_mutate_caliper(male, "bigonial_jaw_breadth", "overrides.jaw.breadth", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "interpupillary_breadth", "overrides.eye_scale", 0.18, 1.0, &style);
    roundtrip_mutate_caliper(male, "interpupillary_breadth", "overrides.eye.spacing", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(male, "mouth_breadth", "overrides.mouth.breadth", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(male, "nose_length", "overrides.nose.length", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(male, "nose_breadth", "overrides.nose.breadth", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(male, "ear_length_l", "overrides.ear.length", 0.20, 1.0, &style);

    // 2. Rigged female homo_body with recipe param indirection & coupled_with check.
    let female = r#"{"recipe":1,"name":"female","params":{"h":{"default":1.65,"min":1.45,"max":1.90}},"rig":{"homo":{"sex":"female","stature":"h","weight":62.0,"jaw":true}},"parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"female","stature":"h","weight":62.0,"subdiv":0}}]}"#;
    let ans_f = inspect_json(female, r#""zoom":"region","region":"face""#, &style);
    assert_knobs_well_formed(&ans_f);
    let st_knob = ans_f.get("knobs").and_then(|k| k.get("stature")).expect("stature knob");
    assert_eq!(st_knob.get("param").and_then(Json::as_str), Some("h"), "stature must report $param indirection");
    assert!(
        st_knob.get("coupled_with").and_then(Json::as_array).is_some_and(|a| a.iter().any(|v| v.as_str() == Some("weight"))),
        "stature must report coupled_with: [\"weight\"]"
    );
    roundtrip_mutate_caliper(female, "nose_breadth", "overrides.nose_scale", 0.18, 1.0, &style);
    roundtrip_mutate_caliper(female, "ear_length_l", "overrides.ear_scale", 0.18, 1.0, &style);

    // 3. Anime homo_body.
    let anime = r#"{"recipe":1,"name":"anime","parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"female","style":"anime","subdiv":0}}]}"#;
    roundtrip_mutate_caliper(anime, "stature", "stature", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(anime, "bizygomatic_breadth", "overrides.head_scale", 0.15, 1.0, &style);
}

#[test]
fn driven_by_roundtrip_homo_head() {
    let style = test_style();
    let head = r#"{"recipe":1,"name":"head","parts":[{"name":"head","material":"skin","shape":{"op":"homo_head","sex":"male","stature":1.75,"subdiv":0}}]}"#;
    roundtrip_mutate_caliper(head, "bizygomatic_breadth", "traits.head", 0.35, 1.0, &style);
    roundtrip_mutate_caliper(head, "mouth_breadth", "overrides.mouth.breadth", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(head, "nose_length", "overrides.nose.length", 0.20, 1.0, &style);
    roundtrip_mutate_caliper(head, "bigonial_jaw_breadth", "overrides.jaw.breadth", 0.15, 1.0, &style);
    roundtrip_mutate_caliper(head, "ear_length_l", "overrides.ear.length", 0.20, 1.0, &style);
}

#[test]
fn driven_by_roundtrip_creatures_wolf_lion_horse_dragon() {
    let style = test_style();
    let mut recipes: Vec<(&str, String)> = vec![(
        "wolf_plan",
        r#"{"recipe":1,"name":"wolf","rig":{"body_plan":{"file":"plans/wolf.plan.json"}},"parts":[{"name":"body","material":"fur","shape":{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":0}}]}"#.to_owned(),
    )];
    struct FurRoles;
    impl specula_exemplaria::Roles for FurRoles {
        fn preset(&self, _: &str, _: &str) -> Result<String, String> {
            Ok("fur".into())
        }
    }
    for species in ["grey_wolf", "lion", "horse", "dragon"] {
        let entry = specula_exemplaria::library::entry(species)
            .unwrap_or_else(|| panic!("exemplaria missing '{species}'"));
        let resolved = entry.resolved().expect("resolve kind");
        let exp = specula_exemplaria::expand(&resolved, Some(1), &FurRoles, species)
            .expect("expand species");
        // Set subdiv=0 on the body_plan shape so the round-trip rebuilds run fast in debug tests.
        let mut rj = Json::parse(&exp.recipe).expect("parse expanded recipe");
        set_json_path(&mut rj, "parts[0].shape.subdiv", 0.0);
        recipes.push((species, rj.to_string()));
    }

    for (species, recipe) in &recipes {
        roundtrip_mutate_caliper(recipe, "body_length", "scales.length", 0.15, 1.0, &style);
        roundtrip_mutate_caliper(recipe, "withers_height", "scales.height", 0.15, 1.0, &style);
        roundtrip_mutate_caliper(recipe, "chest_width", "scales.width", 0.15, 1.0, &style);
        // Verify `scales.snout_length` shifts `mouth.upper_lip` forward (+Z) by > 5 mm (or `jaw_aperture` on wolf_plan).
        let before = inspect_json(recipe, r#""zoom":"region","region":"head_snout""#, &style);
        assert_knobs_well_formed(&before);
        if *species == "wolf_plan" {
            roundtrip_mutate_caliper(recipe, "jaw_aperture", "scales.head_scale", 0.30, 1.0, &style);
        }
        let lip_z = |ans: &Json| -> Option<f64> {
            ans.get("nodes")?
                .as_array()?
                .iter()
                .find(|n| n.get("name").and_then(Json::as_str) == Some("mouth.upper_lip"))?
                .get("point")?
                .as_array()?
                .get(2)?
                .as_f64()
        };
        if let Some(z0) = lip_z(&before) {
            let knob = before.get("knobs").and_then(|k| k.get("scales.snout_length")).expect("snout_length knob");
            let path = knob.get("path").and_then(Json::as_str).unwrap();
            let rig_path = knob.get("rig_path").and_then(Json::as_str);
            let mut mutated = Json::parse(recipe).unwrap();
            set_json_path(&mut mutated, path, 1.35);
            if let Some(rp) = rig_path {
                set_json_path(&mut mutated, rp, 1.35);
            }
            let after = inspect_json(&mutated.to_string(), r#""zoom":"region","region":"head_snout""#, &style);
            let z1 = lip_z(&after).expect("mouth.upper_lip after");
            let shift_mm = (z1 - z0) * 1000.0;
            assert!(
                shift_mm > 5.0,
                "{species}: scales.snout_length must shift mouth.upper_lip +Z > 5 mm, got {shift_mm:+.2} mm"
            );
        }
    }
}

#[test]
fn driven_by_roundtrip_pilus_sibling_hair() {
    let style = test_style();
    let recipe = r#"{"recipe":1,"name":"woman_hair","parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"female","stature":1.65,"weight":60.0,"subdiv":0}},{"name":"hair","material":"hair","shape":{"op":"pilus","style":"bob","sex":"female","stature":1.65,"weight":60.0,"length":0.18,"volume":1.0}}]}"#;
    roundtrip_mutate_caliper(recipe, "pilus.hair.drop", "pilus.hair.length", 0.25, 1.0, &style);
    roundtrip_mutate_caliper(recipe, "pilus.hair.breadth", "pilus.hair.volume", 0.25, 1.0, &style);
}
