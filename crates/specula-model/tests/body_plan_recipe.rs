#![forbid(unsafe_code)]

//! Integration tests for `"op": "body_plan"` and `"rig": { "body_plan": ... }` in `specula-model`:
//! - `exemplaria/plans/wolf.plan.json` via `"file"`, inline `"plan"`, and `BuildParams.library`
//! - Watertight (`0` open edges) and `0` turned faces across LOD0/LOD1/LOD2
//! - Full 21-bone rig matching zero-mesh `build_rig_only` bit-for-bit
//! - Generalized `AnalyticSkin` (40-bone rig, simplified-rig ancestor folding, rigid op tracking)
//! - Deterministic content hash and `red_fox` scale + style role override
//! - Path traversal, schema bounds, and validation refusals

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use specula_core::Json;
use specula_model::inversa::{self, Nested};
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::recipe::{
    build, build_rig_only, schema as recipe_schema, BuildParams, Recipe, SCHEMA_BODY_PLAN_EXAMPLE,
    SCHEMA_FIRST_BYTES, SCHEMA_FIRST_HEADROOM, SCHEMA_OF_BYTES,
};
use specula_model::{ErrorCode, Style};

fn style() -> Style {
    Style::parse(
        r##"{
          "style": "wilds",
          "palette": {
            "russet": "#c25724",
            "cream": "#ebe3d6",
            "charcoal": "#282424",
            "amber": "#d89a28",
            "berry": "#3c1618"
          },
          "materials": {
            "painted": { "color": "#888078", "roughness": 0.7 },
            "fur": { "color": "#807a72", "roughness": 0.85 },
            "belly_fur": { "color": "#ebe3d6", "roughness": 0.85 },
            "dark_claw": { "color": "#282424", "roughness": 0.55 },
            "eye_glass": { "color": "#d89a28", "roughness": 0.2 }
          },
          "roles": {
            "coat": "fur",
            "underside": "belly_fur",
            "claw": "dark_claw",
            "eye": "eye_glass"
          }
        }"##,
    )
    .expect("test style")
}

fn wolf_plan_text() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../exemplaria/plans/wolf.plan.json");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn assert_lod_invariants(label: &str, model: &specula_model::Model, bone_count: usize, require_no_root: bool) {
    assert_eq!(model.open_edges, 0, "{label}: model has open edges");
    assert!(model.lods.len() >= 3, "{label}: expected LOD0/LOD1/LOD2, got {}", model.lods.len());
    for (li, lod) in model.lods.iter().enumerate() {
        lod.validate().unwrap_or_else(|e| panic!("{label} LOD {li} invalid: {e}"));
        assert_eq!(lod.open_edge_count(), 0, "{label} LOD {li}: open edges");
        assert!(lod.is_skinned(), "{label} LOD {li}: expected skinned mesh");
        let inv = inversa::by_winding(&lod.positions, &lod.indices, Nested::Unknown);
        assert_eq!(inv.count, 0, "{label} LOD {li}: {} turned faces", inv.count);
        for (vi, (j, w)) in lod.joints.iter().zip(&lod.weights).enumerate() {
            let sum: u32 = w.iter().map(|&u| u32::from(u)).sum();
            assert_eq!(sum, 255, "{label} LOD {li} v{vi}: weights {w:?} sum to {sum}");
            for (&b, &wt) in j.iter().zip(w) {
                if wt > 0 {
                    assert!((b as usize) < bone_count, "{label} LOD {li} v{vi}: bone {b} >= {bone_count}");
                    if require_no_root {
                        assert_ne!(b, 0, "{label} LOD {li} v{vi}: dummy root got weight {wt}");
                    }
                }
            }
        }
    }
}

#[test]
fn wolf_plan_file_builds_watertight_zero_turned_rigged_across_lods() {
    let s = style();
    let recipe_json = r##"{
      "recipe": 1,
      "name": "wolf_recipe",
      "smooth_angle": 75,
      "lods": [0.5, 0.25],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        {
          "name": "body",
          "material": "fur",
          "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 1 }
        }
      ]
    }"##;

    // Zero-mesh rig extraction matches BOTH `planum_data::build_rig_only` AND `build_body(...).rig`
    // bit-for-bit at every subdiv level (zero vertical rig/mesh ground-shift drift).
    let parsed = Recipe::parse(recipe_json, &s).expect("parse wolf recipe");
    let rig_only = build_rig_only(&parsed, &BuildParams::new(&s)).expect("build_rig_only").expect("rig");
    assert_eq!(rig_only.bones.len(), 21, "wolf has 21 quadruped bones");
    let wolf_data = BodyPlanData::from_json_str(&wolf_plan_text()).expect("parse wolf.plan.json");
    let direct_rig = planum_data::build_rig_only(&wolf_data).expect("direct build_rig_only");
    let direct_body0 = planum_data::build_body(&wolf_data, Some(0)).expect("direct build_body subdiv 0");
    let direct_body1 = planum_data::build_body(&wolf_data, Some(1)).expect("direct build_body subdiv 1");
    assert_eq!(rig_only, direct_rig, "recipe rig_only must match planum_data::build_rig_only");
    assert_eq!(rig_only, direct_body0.rig, "rig_only must match build_body(subdiv=0).rig bit-for-bit");
    assert_eq!(rig_only, direct_body1.rig, "rig_only must match build_body(subdiv=1).rig bit-for-bit");

    // Full build with LOD0/LOD1/LOD2.
    let model = build(recipe_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(model.rig.as_ref().expect("model rig"), &rig_only);
    assert_eq!(model.rig.as_ref().expect("model rig"), &direct_body1.rig);
    assert!(model.lods[0].bounds().min[1] >= -1e-4, "wolf must stand on y >= 0, got {}", model.lods[0].bounds().min[1]);
    assert_lod_invariants("wolf_whole", &model, 21, true);

    // Analytic skinning must drive the full multi-bone rig (not collapse to 1-2 bones).
    let used_bones: BTreeSet<u8> = model.lods[0]
        .joints
        .iter()
        .zip(&model.lods[0].weights)
        .flat_map(|(j, w)| j.iter().zip(w).filter(|&(_, &wt)| wt > 0).map(|(&b, _)| b))
        .collect();
    assert!(used_bones.len() >= 15, "expected multi-bone analytic skinning, got {} bones: {used_bones:?}", used_bones.len());

    // Vertex colours from wolf.plan.json are preserved (not flattened to material preset colour).
    let distinct_colors: BTreeSet<[u8; 4]> = model.lods[0].colors.iter().copied().collect();
    assert!(distinct_colors.len() >= 10, "expected preserved plan colours, got {}", distinct_colors.len());

    // Deterministic content hash and buffers across repeated builds.
    let repeat = build(recipe_json, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(model.hash, repeat.hash, "content hash must be deterministic");
    assert_eq!(model.lods[0].positions, repeat.lods[0].positions);
    assert_eq!(model.lods[0].indices, repeat.lods[0].indices);
    assert_eq!(model.lods[0].colors, repeat.lods[0].colors);
    assert_eq!(model.lods[0].joints, repeat.lods[0].joints);
    assert_eq!(model.lods[0].weights, repeat.lods[0].weights);

    // Verify `"part": "body"` and `"part": "extras"` individually pass strict `Nested::Hollow`.
    for part_kind in ["body", "extras"] {
        let part_recipe = format!(
            r##"{{
              "recipe": 1,
              "name": "wolf_{part_kind}",
              "smooth_angle": 75,
              "lods": [0.5, 0.25],
              "rig": {{ "body_plan": {{ "file": "plans/wolf.plan.json" }} }},
              "parts": [
                {{ "name": "{part_kind}", "material": "fur", "shape": {{ "op": "body_plan", "file": "plans/wolf.plan.json", "part": "{part_kind}" }} }}
              ]
            }}"##
        );
        let pm = build(&part_recipe, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{part_kind}: {e}"));
        assert_eq!(pm.open_edges, 0, "{part_kind}: open edges");
        for (li, lod) in pm.lods.iter().enumerate() {
            assert_eq!(lod.open_edge_count(), 0, "{part_kind} LOD {li}: open edges");
            let inv = inversa::by_winding(&lod.positions, &lod.indices, Nested::Hollow);
            assert!(inv.holds(), "{part_kind} LOD {li}: {} turned, {} unjudged", inv.count, inv.unjudged);
        }
    }
}

#[test]
fn wolf_inline_plan_matches_file_and_library_custom_plan() {
    let s = style();
    let wolf_text = wolf_plan_text();

    let file_recipe = r##"{
      "recipe": 1,
      "name": "wolf_cmp",
      "smooth_angle": 75,
      "lods": [0.5],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        { "name": "body", "material": "fur", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json" } }
      ]
    }"##;
    let inline_recipe = format!(
        r##"{{
          "recipe": 1,
          "name": "wolf_cmp",
          "smooth_angle": 75,
          "lods": [0.5],
          "rig": {{ "body_plan": {{ "plan": {wolf_text} }} }},
          "parts": [
            {{ "name": "body", "material": "fur", "shape": {{ "op": "body_plan", "plan": {wolf_text} }} }}
          ]
        }}"##
    );

    let m_file = build(file_recipe, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    let m_inline = build(&inline_recipe, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m_file.hash, m_inline.hash, "inline plan must match file build hash bit-for-bit");
    assert_eq!(m_file.rig, m_inline.rig, "inline rig must match file rig bit-for-bit");
    assert_eq!(m_file.lods[0].positions, m_inline.lods[0].positions);
    assert_eq!(m_file.lods[0].joints, m_inline.lods[0].joints);
    assert_eq!(m_file.lods[0].weights, m_inline.lods[0].weights);

    // Custom non-builtin plan loaded safely via `BuildParams.library` (project folder key `stem.plan`).
    let custom_recipe = r##"{
      "recipe": 1,
      "name": "wolf_cmp",
      "smooth_angle": 75,
      "lods": [0.5],
      "rig": { "body_plan": { "file": "plans/custom_canid.plan.json" } },
      "parts": [
        { "name": "body", "material": "fur", "shape": { "op": "body_plan", "file": "plans/custom_canid.plan.json" } }
      ]
    }"##;
    let parsed_custom = Recipe::parse(custom_recipe, &s).expect("parse custom plan recipe");
    assert_eq!(parsed_custom.includes(), vec!["custom_canid.plan".to_string()]);
    let mut lib = BTreeMap::new();
    lib.insert("custom_canid.plan".to_string(), wolf_text);
    let params = BuildParams { library: Some(&lib), ..BuildParams::new(&s) };
    let m_lib = build(custom_recipe, &params).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m_lib.hash, m_file.hash, "library plan build must match built-in hash");
}

#[test]
fn red_fox_override_via_scales_and_style_roles() {
    let s = style();
    let wolf_recipe = r##"{
      "recipe": 1,
      "name": "wolf",
      "smooth_angle": 75,
      "lods": [0.5, 0.25],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        { "name": "body", "material": "fur", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json" } }
      ]
    }"##;
    let fox_scales = r##"{
      "overall": 0.76,
      "length": 1.06,
      "height": 0.88,
      "width": 0.82,
      "head_scale": 0.95,
      "snout_length": 1.26,
      "ear_scale": 1.30,
      "tail_length": 1.26,
      "limb_slender": 0.78
    }"##;
    let fox_recipe = format!(
        r##"{{
          "recipe": 1,
          "name": "red_fox",
          "smooth_angle": 75,
          "lods": [0.5, 0.25],
          "rig": {{ "body_plan": {{ "file": "plans/wolf.plan.json", "scales": {fox_scales} }} }},
          "parts": [
            {{
              "name": "body",
              "material": "fur",
              "shape": {{
                "op": "body_plan",
                "file": "plans/wolf.plan.json",
                "scales": {fox_scales},
                "roles": {{
                  "coat": "russet",
                  "underside": "underside",
                  "claw": "claw",
                  "nose": "charcoal",
                  "mouth": "berry",
                  "eye": "eye",
                  "ear": "charcoal",
                  "tail_tip": "cream"
                }}
              }}
            }}
          ]
        }}"##
    );

    let wolf = build(wolf_recipe, &BuildParams::new(&s)).expect("build wolf");
    let fox = build(&fox_recipe, &BuildParams::new(&s)).expect("build red_fox");
    let fox_parsed = Recipe::parse(&fox_recipe, &s).expect("parse red_fox");
    let fox_rig_only = build_rig_only(&fox_parsed, &BuildParams::new(&s)).expect("fox rig_only").expect("rig");

    assert_eq!(fox_rig_only.bones.len(), 21);
    assert_eq!(fox.rig.as_ref().expect("fox rig"), &fox_rig_only);
    assert_lod_invariants("red_fox", &fox, 21, true);
    assert_eq!(fox.lods[0].indices.len(), wolf.lods[0].indices.len(), "fox & wolf share exact topology");
    assert_ne!(fox.hash, wolf.hash, "fox & wolf must have distinct hashes");

    // Bounds reflect smaller fox stature (~0.76 * 0.88 of wolf height).
    let wb = wolf.lods[0].bounds();
    let fb = fox.lods[0].bounds();
    assert!(fb.max[1] < wb.max[1] * 0.80, "fox height {} should be well below wolf {}", fb.max[1], wb.max[1]);

    // Style role + palette mapping actually recoloured the mesh (russet red #c25724 -> R > 180, B < 60).
    let has_russet = fox.lods[0].colors.iter().any(|c| c[0] >= 180 && c[1] >= 70 && c[1] <= 110 && c[2] <= 55);
    let has_cream = fox.lods[0].colors.iter().any(|c| c[0] >= 220 && c[1] >= 215 && c[2] >= 200);
    assert!(has_russet, "expected russet coat colour on red_fox vertices");
    assert!(has_cream, "expected cream underside/tail_tip colour on red_fox vertices");

    // Scale multiplier `"scale"` stacks onto `"overall"` cleanly on both rig and shape.
    let big_fox_recipe = fox_recipe.replace(
        r#""file": "plans/wolf.plan.json""#,
        r#""file": "plans/wolf.plan.json", "scale": 1.5"#,
    );
    let big_fox = build(&big_fox_recipe, &BuildParams::new(&s)).expect("build scaled fox");
    let bfb = big_fox.lods[0].bounds();
    let ratio = (bfb.max[1] - bfb.min[1]) / (fb.max[1] - fb.min[1]);
    assert!((ratio - 1.5).abs() < 0.05, "expected ~1.5x height scale, got {ratio:.3}");
}

#[test]
fn rigid_ops_and_finish_preserve_analytic_skin() {
    let s = style();
    let base_recipe = r##"{
      "recipe": 1,
      "name": "wolf_base",
      "smooth_angle": 75,
      "lods": [],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        { "name": "body", "material": "fur", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 0 } }
      ]
    }"##;
    let moved_recipe = r##"{
      "recipe": 1,
      "name": "wolf_moved",
      "smooth_angle": 75,
      "lods": [],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        {
          "name": "body",
          "material": "fur",
          "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 0 },
          "ops": [{ "op": "move", "by": [0.4, 0.1, -0.3] }]
        }
      ],
      "finish": [
        { "op": "rotate", "deg": [0, 90, 0] },
        { "op": "move", "by": [1.2, 0.0, 0.5] }
      ]
    }"##;
    let base = build(base_recipe, &BuildParams::new(&s)).expect("base");
    let moved = build(moved_recipe, &BuildParams::new(&s)).expect("moved");
    assert_eq!(base.lods[0].positions.len(), moved.lods[0].positions.len());
    let same = base.lods[0]
        .joints
        .iter()
        .zip(&moved.lods[0].joints)
        .filter(|(a, b)| a[0] == b[0])
        .count();
    let frac = same as f64 / base.lods[0].joints.len() as f64;
    assert!(frac > 0.999, "rigid ops broke AnalyticSkin tracking: only {:.3}% kept lead bone", frac * 100.0);
}

#[test]
fn generalized_analytic_skin_supports_40_bones_and_ancestor_folding() {
    let s = style();

    // 1. Synthetic 40-bone chain creature (exceeds 18/19 human and 21 wolf bone counts).
    let n_seg = 39usize; // root + 39 spine segments = 40 bones
    let mut bones = vec![Json::obj([
        ("name", Json::from("root")),
        ("parent", Json::Null),
        ("head", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])),
        ("tail", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])),
        ("mirror", Json::from(false)),
        ("scale_group", Json::from("body")),
    ])];
    let mut trunk = Vec::with_capacity(n_seg + 1);
    for i in 0..n_seg {
        let name = format!("seg_{i:02}");
        let parent = if i == 0 { "root".to_string() } else { format!("seg_{:02}", i - 1) };
        let z0 = -2.0 + i as f64 * 0.10;
        let z1 = z0 + 0.10;
        bones.push(Json::obj([
            ("name", Json::from(name.as_str())),
            ("parent", Json::from(parent.as_str())),
            ("head", Json::arr([Json::from(0.0), Json::from(0.12), Json::from(z0)])),
            ("tail", Json::arr([Json::from(0.0), Json::from(0.12), Json::from(z1)])),
            ("mirror", Json::from(false)),
            ("scale_group", Json::from("body")),
        ]));
    }
    for i in 0..=n_seg {
        let z = -2.0 + i as f64 * 0.10;
        let taper = if i == 0 || i == n_seg { 0.04 } else { 0.09 };
        let bi = i.min(n_seg - 1);
        let bname = format!("seg_{bi:02}");
        trunk.push(Json::obj([
            ("center", Json::arr([Json::from(0.0), Json::from(0.12), Json::from(z)])),
            ("rx", Json::from(taper)),
            ("ry_up", Json::from(taper)),
            ("ry_dn", Json::from(taper)),
            ("square", Json::from(2.0)),
            ("role_top", Json::from("coat")),
            ("role_bottom", Json::from("underside")),
            ("weights", Json::obj([(bname.as_str(), Json::from(1.0))])),
            ("scale_group", Json::from("body")),
        ]));
    }
    let serpent = Json::obj([
        ("name", Json::from("serpent_40")),
        ("subdiv", Json::from(0)),
        ("symmetry", Json::obj([("kind", Json::from("none"))])),
        ("bones", Json::Arr(bones)),
        ("trunk", Json::Arr(trunk)),
    ]);
    let serpent_recipe = Json::obj([
        ("recipe", Json::from(1)),
        ("name", Json::from("serpent_40")),
        ("smooth_angle", Json::from(75)),
        ("lods", Json::arr([Json::from(0.5), Json::from(0.25)])),
        ("rig", Json::obj([("body_plan", Json::obj([("plan", serpent.clone())]))])),
        (
            "parts",
            Json::arr([Json::obj([
                ("name", Json::from("body")),
                ("material", Json::from("fur")),
                (
                    "shape",
                    Json::obj([
                        ("op", Json::from("body_plan")),
                        ("plan", serpent),
                        ("roles", Json::obj([("coat", Json::from("russet")), ("underside", Json::from("cream"))])),
                    ]),
                ),
            ])]),
        ),
    ])
    .to_string();

    let model = build(&serpent_recipe, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    let serpent_data = BodyPlanData::from_json(Json::parse(&serpent_recipe).unwrap().get("parts").unwrap().as_array().unwrap()[0].get("shape").unwrap().get("plan").unwrap()).expect("serpent data");
    let serpent_direct = planum_data::build_body(&serpent_data, Some(0)).expect("direct serpent");
    assert_eq!(model.rig.as_ref().expect("40-bone rig"), &serpent_direct.rig, "serpent rig must match build_body bit-for-bit");
    assert_eq!(model.rig.as_ref().expect("40-bone rig").bones.len(), 40);
    assert!(model.lods[0].bounds().min[1] >= -1e-4, "serpent grounded: {}", model.lods[0].bounds().min[1]);
    assert_lod_invariants("serpent_40", &model, 40, true);

    // 1b. Symmetry::None never mirrors `_l` bones even when `mirror: true`.
    let no_mirror = Json::obj([
        ("name", Json::from("asym")),
        ("subdiv", Json::from(0)),
        ("symmetry", Json::obj([("kind", Json::from("none"))])),
        (
            "bones",
            Json::arr([
                Json::obj([
                    ("name", Json::from("root")),
                    ("parent", Json::Null),
                    ("head", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])),
                    ("tail", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])),
                    ("mirror", Json::from(false)),
                ]),
                Json::obj([
                    ("name", Json::from("fin_l")),
                    ("parent", Json::from("root")),
                    ("head", Json::arr([Json::from(0.1), Json::from(0.2), Json::from(0.0)])),
                    ("tail", Json::arr([Json::from(0.2), Json::from(0.2), Json::from(0.1)])),
                    ("mirror", Json::from(true)),
                ]),
            ]),
        ),
        (
            "trunk",
            Json::arr([
                Json::obj([("center", Json::arr([Json::from(0.0), Json::from(0.2), Json::from(-0.2)])), ("rx", Json::from(0.08)), ("ry_up", Json::from(0.08)), ("ry_dn", Json::from(0.08)), ("weights", Json::obj([("fin_l", Json::from(1.0))]))]),
                Json::obj([("center", Json::arr([Json::from(0.0), Json::from(0.2), Json::from(0.0)])), ("rx", Json::from(0.10)), ("ry_up", Json::from(0.10)), ("ry_dn", Json::from(0.10)), ("weights", Json::obj([("fin_l", Json::from(1.0))]))]),
                Json::obj([("center", Json::arr([Json::from(0.0), Json::from(0.2), Json::from(0.2)])), ("rx", Json::from(0.08)), ("ry_up", Json::from(0.08)), ("ry_dn", Json::from(0.08)), ("weights", Json::obj([("fin_l", Json::from(1.0))]))]),
            ]),
        ),
    ]);
    let asym_data = BodyPlanData::from_json(&no_mirror).expect("asym data");
    let asym_rig = planum_data::build_rig_only(&asym_data).expect("asym rig");
    assert_eq!(asym_rig.bones.len(), 2, "Symmetry::None must not mirror fin_l into fin_r");
    assert!(asym_rig.find("fin_r").is_none());
    let active: BTreeSet<u8> = model.lods[0]
        .joints
        .iter()
        .zip(&model.lods[0].weights)
        .flat_map(|(j, w)| j.iter().zip(w).filter(|&(_, &wt)| wt > 0).map(|(&b, _)| b))
        .collect();
    assert!(active.len() >= 35, "expected >= 35 active bones on 40-bone serpent, got {}", active.len());

    // 2. Simplified rig ancestor folding: wolf built against a 18-bone rig that omits `root`, `jaw`, and `tail_tip`.
    let wolf_data = BodyPlanData::from_json_str(&wolf_plan_text()).expect("wolf");
    let full_rig = planum_data::build_rig_only(&wolf_data).expect("wolf rig");
    let mut simplified_bones = Vec::new();
    for b in &full_rig.bones {
        if matches!(b.name.as_str(), "root" | "jaw" | "tail_tip") {
            continue;
        }
        let parent = b.parent.and_then(|p| {
            let pn = &full_rig.bones[p].name;
            (pn != "root").then_some(pn.as_str())
        });
        let mut obj = vec![
            ("name", Json::from(b.name.as_str())),
            ("head", Json::arr(b.head.map(|v| Json::from(f64::from(v))))),
            ("tail", Json::arr(b.tail.map(|v| Json::from(f64::from(v))))),
        ];
        if let Some(p) = parent {
            obj.push(("parent", Json::from(p)));
        }
        simplified_bones.push(Json::obj(obj));
    }
    let simp_recipe = Json::obj([
        ("recipe", Json::from(1)),
        ("name", Json::from("wolf_simplified_rig")),
        ("lods", Json::arr([Json::from(0.5)])),
        ("rig", Json::obj([("bones", Json::Arr(simplified_bones))])),
        (
            "parts",
            Json::arr([Json::obj([
                ("name", Json::from("body")),
                ("material", Json::from("fur")),
                ("shape", Json::obj([("op", Json::from("body_plan")), ("file", Json::from("plans/wolf.plan.json")), ("subdiv", Json::from(0))])),
            ])]),
        ),
    ])
    .to_string();
    let simp = build(&simp_recipe, &BuildParams::new(&s)).unwrap_or_else(|e| panic!("{e}"));
    let simp_rig = simp.rig.as_ref().expect("simplified rig");
    assert_eq!(simp_rig.bones.len(), 18);
    let tail_base_idx = simp_rig.find("tail_base").expect("tail_base") as u8;
    // Tip of tail (lowest Z vertex) must have been folded analytically onto `tail_base`.
    let (tail_tip_vi, _) = simp.lods[0]
        .positions
        .iter()
        .enumerate()
        .min_by(|a, b| a.1[2].total_cmp(&b.1[2]))
        .expect("tail tip vertex");
    assert_eq!(simp.lods[0].joints[tail_tip_vi][0], tail_base_idx, "omitted tail_tip should fold onto tail_base");
    assert_eq!(simp.lods[0].weights[tail_tip_vi].iter().map(|&u| u32::from(u)).sum::<u32>(), 255);
}

#[test]
fn body_plan_security_validation_and_schema_bounds() {
    let s = style();

    // Path traversal and malformed plan refs are rejected at parse time.
    for bad in [
        "../wolf.plan.json",
        "/etc/passwd",
        "plans/../wolf.plan.json",
        "plans\\wolf.plan.json",
        "a/b/c.plan.json",
        "",
        "plans/.hidden.plan.json",
        "C:/wolf.plan.json",
    ] {
        let txt = format!(
            r##"{{"recipe":1,"name":"bad","parts":[{{"name":"b","material":"fur","shape":{{"op":"body_plan","file":{}}}}}]}}"##,
            Json::from(bad)
        );
        let err = Recipe::parse(&txt, &s).expect_err(&format!("must reject traversal path {bad:?}"));
        assert_eq!(err.code, ErrorCode::WrongType, "{bad}: {err}");
    }

    // Missing both `plan` and `file`, or passing both, is rejected on both shape and rig.
    for bad in [
        r##"{"recipe":1,"name":"x","parts":[{"name":"b","material":"fur","shape":{"op":"body_plan"}}]}"##,
        r##"{"recipe":1,"name":"x","rig":{"body_plan":{}},"parts":[{"name":"b","material":"fur","shape":{"op":"box","size":[1,1,1]}}]}"##,
    ] {
        let err = Recipe::parse(bad, &s).expect_err("must reject missing plan/file");
        assert_eq!(err.code, ErrorCode::MissingField, "{err}");
    }

    let both = format!(
        r##"{{"recipe":1,"name":"x","parts":[{{"name":"b","material":"fur","shape":{{"op":"body_plan","file":"plans/wolf.plan.json","plan":{}}}}}]}}"##,
        wolf_plan_text()
    );
    assert_eq!(Recipe::parse(&both, &s).expect_err("must reject both plan & file").code, ErrorCode::WrongType);

    // Unknown file plan fails cleanly at build time.
    let missing_file = r##"{"recipe":1,"name":"x","parts":[{"name":"b","material":"fur","shape":{"op":"body_plan","file":"plans/dragon_missing.plan.json"}}]}"##;
    assert_eq!(build(missing_file, &BuildParams::new(&s)).expect_err("missing plan").code, ErrorCode::UnknownAsset);

    // Unknown colour name in `roles` fails cleanly at parse time.
    let bad_color = r##"{"recipe":1,"name":"x","parts":[{"name":"b","material":"fur","shape":{"op":"body_plan","file":"plans/wolf.plan.json","roles":{"coat":"not_a_color"}}}]}"##;
    assert_eq!(Recipe::parse(bad_color, &s).expect_err("bad color").code, ErrorCode::UnknownColor);

    // `subdiv` outside 0..=2 fails cleanly at build time.
    let bad_subdiv = r##"{"recipe":1,"name":"x","parts":[{"name":"b","material":"fur","shape":{"op":"body_plan","file":"plans/wolf.plan.json","subdiv":3}}]}"##;
    assert_eq!(build(bad_subdiv, &BuildParams::new(&s)).expect_err("subdiv=3").code, ErrorCode::OutOfRange);

    // Non-positive or extreme inline `plan.scales` are rejected (no flipped winding / runaway bounds).
    for bad_scale in [-1.0_f64, 0.0, 0.001, 200.0] {
        let mut wolf_j = Json::parse(&wolf_plan_text()).expect("wolf json");
        wolf_j.set("scales", Json::obj([("overall", Json::from(bad_scale))]));
        let txt = format!(
            r##"{{"recipe":1,"name":"bad_sc","parts":[{{"name":"b","material":"fur","shape":{{"op":"body_plan","plan":{wolf_j}}}}}]}}"##
        );
        assert!(Recipe::parse(&txt, &s).is_err(), "inline scale {bad_scale} must be refused on shape");
        let rig_txt = format!(
            r##"{{"recipe":1,"name":"bad_sc","rig":{{"body_plan":{{"plan":{wolf_j}}}}},"parts":[{{"name":"b","material":"fur","shape":{{"op":"box","size":[1,1,1]}}}}]}}"##
        );
        assert!(Recipe::parse(&rig_txt, &s).is_err(), "inline scale {bad_scale} must be refused on rig");
    }

    // Schema size ceilings and runnable `body_plan` example.
    let first = recipe_schema(None).expect("schema(None)").to_string();
    assert!(
        first.len() <= SCHEMA_FIRST_BYTES - SCHEMA_FIRST_HEADROOM,
        "schema(None) {} B exceeds {} B budget",
        first.len(),
        SCHEMA_FIRST_BYTES - SCHEMA_FIRST_HEADROOM
    );
    assert!(first.contains("body_plan:"), "schema(None) must list body_plan");

    let of_bp = recipe_schema(Some("body_plan")).expect("schema(Some(body_plan))").to_string();
    assert!(of_bp.len() <= SCHEMA_OF_BYTES, "schema(Some(body_plan)) {} B exceeds {SCHEMA_OF_BYTES}", of_bp.len());
    let ex_model = build(SCHEMA_BODY_PLAN_EXAMPLE, &BuildParams::new(&s)).expect("build schema example");
    assert_eq!(ex_model.open_edges, 0);
    assert_eq!(ex_model.rig.as_ref().expect("example rig").bones.len(), 21);
}

#[test]
fn traced_harmonics_modulate_body_plan_watertight_and_reject_invalid() {
    let base_text = wolf_plan_text();
    let base_data = BodyPlanData::from_json_str(&base_text).expect("wolf base");
    let base_built = planum_data::build_body(&base_data, Some(0)).expect("wolf base build");

    // Inject traced symmetric harmonics on trunk sections and full harmonics on branch stations.
    let mut mod_j = Json::parse(&base_text).expect("wolf json");
    if let Some(Json::Arr(trunk)) = mod_j.get("trunk").cloned() {
        let updated: Vec<Json> = trunk
            .into_iter()
            .map(|mut sec| {
                sec.set(
                    "harmonics",
                    Json::arr([Json::from(1.0), Json::from(0.06), Json::from(-0.04), Json::from(0.03)]),
                );
                sec
            })
            .collect();
        mod_j.set("trunk", Json::Arr(updated));
    }
    if let Some(Json::Arr(mut branches)) = mod_j.get("branches").cloned() {
        if let Some(br0) = branches.first_mut() {
            if let Some(Json::Arr(stations)) = br0.get("stations").cloned() {
                let updated: Vec<Json> = stations
                    .into_iter()
                    .map(|mut st| {
                        st.set(
                            "harmonics",
                            Json::obj([
                                ("symmetric", Json::from(false)),
                                ("coeffs", Json::arr([Json::from(1.0), Json::from(0.05), Json::from(-0.03)])),
                            ]),
                        );
                        st
                    })
                    .collect();
                br0.set("stations", Json::Arr(updated));
            }
        }
        mod_j.set("branches", Json::Arr(branches));
    }
    let mod_data = BodyPlanData::from_json(&mod_j).expect("traced wolf plan");
    let mod_built = planum_data::build_body(&mod_data, Some(0)).expect("traced wolf build");
    let mod_mesh = mod_built.body.finalize(60.0, "fur");
    assert_eq!(mod_mesh.open_edge_count(), 0, "harmonic-modulated body_plan must remain strictly watertight");
    assert_ne!(base_built.body.positions, mod_built.body.positions, "harmonics must actually reshape geometry");

    // Over-order harmonics (> MAX_HARMONICS) are refused cleanly with a structured error.
    let mut bad_j = Json::parse(&base_text).expect("wolf json");
    if let Some(Json::Arr(mut trunk)) = bad_j.get("trunk").cloned() {
        trunk[0].set("harmonics", Json::arr((0..20).map(|_| Json::from(0.01))));
        bad_j.set("trunk", Json::Arr(trunk));
    }
    assert!(BodyPlanData::from_json(&bad_j).is_err(), "over-order harmonics must be refused");
}
