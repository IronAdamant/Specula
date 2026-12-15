//! M6 Part 11b verification across all 32 creature & biped species in `specula-exemplaria`:
//! - All 25 mouthed creatures (17 quadrupeds + 4 birds + 4 winged) + elephant:
//!   - Rest & `+35 deg` jaw-open body: `0` open edges, `0` turned faces (`Nested::Hollow`)
//!   - `+35 deg` jaw-open max edge-stretch `<= 1.45x` with clear open oral aperture
//!   - Ray-parity bone-inside-mesh containment (`outside_bones` empty)
//!   - Ground contact `|min_y| <= 0.5 mm`
//! - `lion` and `horse` landmark-anchored `pilus` manes & tail plumes (watertight, skinned,
//!   strand-flow tangents, within `levels.near` budgets).
//! - All 6 `biped` kinds grounded within `±0.5 mm` with `0` open edges & `0` turned faces.

#![forbid(unsafe_code)]

use specula_core::Json;
use specula_exemplaria::{expand, library, AsNamed, Resolved, Roles};
use specula_model::inversa::{self, Nested};
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::{build, BuildParams, Style};

const BODY_PLAN_CREATURES: &[&str] = &[
    // 18 quadrupeds (17 mouthed + elephant)
    "grey_wolf",
    "red_fox",
    "dog",
    "house_cat",
    "lion",
    "tiger",
    "leopard",
    "horse",
    "deer",
    "cattle",
    "boar",
    "pig",
    "bear",
    "elephant",
    "rabbit",
    "rat",
    "crocodile",
    "lizard",
    // 4 birds (all 4 with separated beaks & closed oral cavity)
    "crow",
    "eagle",
    "duck",
    "ostrich",
    // 4 winged creatures (all 4 with separated jaws/beaks & closed oral cavity)
    "dragon",
    "wyvern",
    "bat",
    "griffin",
];

const BIPED_KINDS: &[&str] = &[
    "villager",
    "soldier",
    "elder",
    "zombie",
    "humanoid_robot",
    "humanoid_alien",
];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

fn style_for(r: &Resolved) -> Style {
    let mut mats = Vec::new();
    let mut roles = Vec::new();
    for def in r.plan.roles() {
        let hex = r.kind.roles.get(def.name).map_or(def.hint, String::as_str);
        mats.push((def.name, Json::obj([("color", Json::from(hex)), ("roughness", Json::from(0.75))])));
        roles.push((def.name, Json::from(def.name)));
    }
    let j = Json::obj([
        ("style", Json::from("anatomy_check")),
        ("materials", Json::obj(mats)),
        ("roles", Json::obj(roles)),
    ]);
    Style::parse(&j.to_string()).expect("species style")
}

fn extract_body_plan(recipe_text: &str) -> BodyPlanData {
    let root = Json::parse(recipe_text).expect("recipe json");
    let parts = root.get("parts").and_then(Json::as_array).expect("parts array");
    for part in parts {
        let Some(shape) = part.get("shape") else { continue };
        if shape.get("op").and_then(Json::as_str) == Some("body_plan") {
            let plan = shape.get("plan").expect("inline body_plan.plan");
            return BodyPlanData::from_json(plan).expect("parse inline BodyPlanData");
        }
    }
    panic!("recipe has no body_plan part");
}

#[test]
fn all_26_body_plan_creatures_pass_jaw_open_watertight_containment_and_grounding() {
    let mut problems: Vec<String> = Vec::new();
    let mut mouthed_count = 0usize;

    for &name in BODY_PLAN_CREATURES {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing kind '{name}'"));
        let resolved = entry.resolved().unwrap_or_else(|e| panic!("{name}: {e}"));
        let expanded = expand(&resolved, None, &AsNamed, &entry.from())
            .unwrap_or_else(|e| panic!("{name} expand: {e}"));
        let data = extract_body_plan(&expanded.recipe);
        let built = planum_data::build_body(&data, Some(1))
            .unwrap_or_else(|e| panic!("{name} build_body: {e}"));

        // 1. Rest topology & watertightness.
        let open_rest = built.body.open_edge_count();
        if open_rest != 0 {
            problems.push(format!("{name}: rest open_edges={open_rest}"));
        }
        let bw_rest = inversa::by_winding(&built.body.positions, built.body.tris.as_flattened(), Nested::Hollow);
        if !bw_rest.holds() {
            problems.push(format!("{name}: rest turned={} unjudged={}", bw_rest.count, bw_rest.unjudged));
        }

        // 2. Inspection, grounding (`min_y = 0 +/- 0.5 mm`), and ray-parity bone containment.
        let rest_ins = planum_data::plan_inspect_data(&data, &built, None);
        let open_ins = planum_data::plan_inspect_data(&data, &built, Some(35.0));

        let min_y = open_ins.calipers.ground_min_y_m;
        if min_y.abs() > 0.0005 {
            problems.push(format!("{name}: ground min_y={min_y:+.5} m exceeds +/-0.5 mm"));
        }
        if !open_ins.containment.outside_bones.is_empty() {
            for bn in &open_ins.containment.outside_bones {
                if let Some(b) = built.rig.bones.iter().find(|b| b.name == *bn) {
                    let h = b.head.map(f64::from);
                    let t = b.tail.map(f64::from);
                    let lerp = |u: f64| [h[0] + (t[0] - h[0]) * u, h[1] + (t[1] - h[1]) * u, h[2] + (t[2] - h[2]) * u];
                    let i25 = planum_data::point_inside_shape(&built.body, lerp(0.25));
                    let i50 = planum_data::point_inside_shape(&built.body, lerp(0.50));
                    let i75 = planum_data::point_inside_shape(&built.body, lerp(0.75));
                    eprintln!("  OUT {name}.{bn}: h={h:?} t={t:?} in(25/50/75)=({i25},{i50},{i75})");
                }
            }
            problems.push(format!("{name}: bones outside mesh: {:?}", open_ins.containment.outside_bones));
        }

        // 3. Separated +35 deg jaw open verification across all 25 mouthed creatures.
        if let Some(m) = &data.mouth {
            mouthed_count += 1;
            let posed35 = built
                .pose(&[(m.jaw_bone.as_str(), [35.0, 0.0, 0.0])])
                .unwrap_or_else(|e| panic!("{name} pose +35 deg: {e}"));
            let open_posed = posed35.body.open_edge_count();
            if open_posed != 0 {
                problems.push(format!("{name} +35 deg: open_edges={open_posed}"));
            }
            let bw_open = inversa::by_winding(&posed35.body.positions, posed35.body.tris.as_flattened(), Nested::Hollow);
            if !bw_open.holds() {
                problems.push(format!("{name} +35 deg: turned={} unjudged={}", bw_open.count, bw_open.unjudged));
            }
            let stretch = open_ins.calipers.jaw_max_edge_stretch.unwrap_or(99.0);
            if stretch > 1.45 {
                let mut worst = (0.0f64, 0usize, 0usize);
                for &[ia, ib, ic] in &built.body.tris {
                    for (u, v) in [(ia as usize, ib as usize), (ib as usize, ic as usize), (ic as usize, ia as usize)] {
                        let d0 = [
                            f64::from(built.body.positions[u][0] - built.body.positions[v][0]),
                            f64::from(built.body.positions[u][1] - built.body.positions[v][1]),
                            f64::from(built.body.positions[u][2] - built.body.positions[v][2]),
                        ];
                        let d1 = [
                            f64::from(posed35.body.positions[u][0] - posed35.body.positions[v][0]),
                            f64::from(posed35.body.positions[u][1] - posed35.body.positions[v][1]),
                            f64::from(posed35.body.positions[u][2] - posed35.body.positions[v][2]),
                        ];
                        let r0 = (d0[0] * d0[0] + d0[1] * d0[1] + d0[2] * d0[2]).sqrt();
                        let r1 = (d1[0] * d1[0] + d1[1] * d1[1] + d1[2] * d1[2]).sqrt();
                        if r0 > 1e-6 && r1 / r0 > worst.0 {
                            worst = (r1 / r0, u, v);
                        }
                    }
                }
                let (_, u, v) = worst;
                eprintln!(
                    "  STRETCH {name}: {stretch:.4}x u={u} p={:?} j={:?} w={:?} | v={v} p={:?} j={:?} w={:?}",
                    built.body.positions[u], built.body_joints[u], built.body_weights[u],
                    built.body.positions[v], built.body_joints[v], built.body_weights[v],
                );
                problems.push(format!("{name} +35 deg: jaw stretch {stretch:.4}x > 1.45x"));
            }
            let u_rest = rest_ins.node("mouth.upper_lip").expect("rest upper_lip").pos;
            let l_rest = rest_ins.node("mouth.lower_lip").expect("rest lower_lip").pos;
            let dx = u_rest[0] - l_rest[0];
            let dy = u_rest[1] - l_rest[1];
            let dz = u_rest[2] - l_rest[2];
            let rest_ap = (dx * dx + dy * dy + dz * dz).sqrt();
            let open_ap = open_ins.calipers.jaw_aperture_m.unwrap_or(0.0);
            if open_ap <= rest_ap * 1.5 || open_ap <= rest_ap + 0.0015 {
                problems.push(format!("{name} +35 deg: aperture {open_ap:.4} m did not clearly open beyond rest {rest_ap:.4} m"));
            }
            eprintln!(
                "[{name:10}] stretch={stretch:.3}x aperture={open_ap:.4}m (rest {rest_ap:.4}m) bones={}/{} min_y={min_y:+.5}m",
                open_ins.containment.bones_inside,
                open_ins.containment.bones_checked,
            );
        } else {
            eprintln!(
                "[{name:10}] (no mouth)  bones={}/{} min_y={min_y:+.5}m",
                open_ins.containment.bones_inside,
                open_ins.containment.bones_checked,
            );
        }
    }

    assert_eq!(mouthed_count, 25, "expected 25 mouthed creatures (17 quadrupeds + 4 birds + 4 winged)");
    assert!(
        problems.is_empty(),
        "creature jaw/containment/grounding failures ({}):\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}

#[test]
fn lion_and_horse_use_landmark_anchored_pilus_manes_and_tail_plumes() {
    for (name, want_mane_style, want_tail_part) in [
        ("lion", "lion_mane", "tail_tuft"),
        ("horse", "horse_mane", "tail_plume"),
    ] {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        for seed in [None, Some(1), Some(7)] {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from()).unwrap();
            let root = Json::parse(&x.recipe).unwrap();
            let parts = root.get("parts").and_then(Json::as_array).unwrap();
            let mane = parts
                .iter()
                .find(|p| p.get("name").and_then(Json::as_str) == Some("mane"))
                .unwrap_or_else(|| panic!("{name}: missing pilus 'mane' part"));
            assert_eq!(mane.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str), Some("pilus"));
            assert_eq!(mane.get("shape").and_then(|s| s.get("style")).and_then(Json::as_str), Some(want_mane_style));

            let tail_p = parts
                .iter()
                .find(|p| p.get("name").and_then(Json::as_str) == Some(want_tail_part))
                .unwrap_or_else(|| panic!("{name}: missing pilus '{want_tail_part}' part"));
            assert_eq!(tail_p.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str), Some("pilus"));
            assert_eq!(tail_p.get("shape").and_then(|s| s.get("style")).and_then(Json::as_str), Some("tail_plume"));

            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}"));
            assert_eq!(model.open_edges, 0, "{name}: open edges");
            assert!(model.lods[0].is_skinned(), "{name}: not skinned");
            assert!(model.lods[0].has_tangents(), "{name}: missing strand-flow tangents");
            let near = resolved.kind.levels["near"];
            assert!(
                model.lods[0].triangle_count() as u32 <= near,
                "{name}: {} tris > near budget {near}",
                model.lods[0].triangle_count()
            );
            let inv = inversa::by_winding(&model.lods[0].positions, &model.lods[0].indices, Nested::Unknown);
            assert_eq!(inv.count, 0, "{name}: {} turned faces", inv.count);
        }
    }
}

#[test]
fn all_6_bipeds_are_watertight_and_grounded_within_half_mm() {
    for &name in BIPED_KINDS {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
        if name == "humanoid_robot" {
            assert!(x.recipe.contains("clavicle_strut_l") && x.recipe.contains("clavicle_strut_r"));
        }
        let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
        assert_eq!(model.open_edges, 0, "{name}: open edges");
        let inv = inversa::by_winding(&model.lods[0].positions, &model.lods[0].indices, Nested::Unknown);
        assert_eq!(inv.count, 0, "{name}: turned faces");
        let min_y = f64::from(model.bounds.min[1]);
        assert!(min_y.abs() <= 0.0005, "{name}: min_y={min_y:+.5} m exceeds +/-0.5 mm");
    }
}
