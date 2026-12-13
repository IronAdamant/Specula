//! Wave 3 Track B integration tests and env-gated CPU visual captures for Stages T2, P, L and H
//! (`tree` +7 species, `plant` 5 kinds, `landform` 5 kinds + terrain shapers, `water` 5 kinds).

#![forbid(unsafe_code)]

use specula_core::{dmath, Json};
use specula_exemplaria::plans::water::{manning_velocity, sea_state, waterfall_jump};
use specula_exemplaria::{expand, library, AsNamed, Expansion, Resolved, Roles};
use specula_model::terrain::{NoiseKind, NoiseLayer, TerrainSpec};
use specula_model::{build, BuildParams, Collider, Model, Style};
use std::collections::BTreeSet;

const NEW_TREES: [&str; 7] = [
    "scots_pine",
    "red_maple",
    "european_beech",
    "weeping_willow",
    "date_palm",
    "umbrella_acacia",
    "woodland_shrub",
];
const PLANTS: [&str; 5] = ["meadow_grass", "tall_reed", "forest_fern", "wildflower", "ground_moss"];
const LANDFORMS: [&str; 5] = ["rolling_hills", "river_valley", "sand_dune", "volcanic_cone", "coastal_cliff"];
const WATERS: [&str; 5] = ["calm_lake", "coastal_sea", "storm_ocean", "mountain_river", "waterfall"];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

fn env_style() -> Style {
    Style::parse(
        r##"{
          "style": "env_probe",
          "materials": {
            "bark": { "color": "#6a5a48" },
            "leaf": { "color": "#4f7a3a" },
            "stem": { "color": "#5d7434" },
            "blossom": { "color": "#eee9d8" },
            "ground": { "color": "#58783e" },
            "rock": { "color": "#747068" },
            "sand": { "color": "#d2b67c" },
            "water": { "color": "#246a8c" },
            "foam": { "color": "#eaf4f8" },
            "bed": { "color": "#58564e" }
          }
        }"##,
    )
    .unwrap()
}

fn kind_style(r: &Resolved) -> Style {
    let mut entries = Vec::new();
    for role in r.plan.roles() {
        let hex = r.kind.roles.get(role.name).map_or(role.hint, String::as_str);
        entries.push(format!(r#""{}": {{ "color": "{hex}" }}"#, role.name));
    }
    let text = format!(r#"{{ "style": "capture", "materials": {{ {} }} }}"#, entries.join(", "));
    Style::parse(&text).unwrap()
}

fn build_kind(name: &str, seed: Option<u64>, style: &Style) -> (Resolved, Expansion, Model) {
    let entry = library::entry(name).unwrap_or_else(|| panic!("missing library kind '{name}'"));
    let r = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}': {e}"));
    let x = expand(&r, seed, &ByStyle(style), &entry.from()).unwrap_or_else(|e| panic!("expand '{name}': {e}"));
    let m = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(style) })
        .unwrap_or_else(|e| panic!("build '{name}' seed {seed:?}: {e}\n{}", x.recipe));
    (r, x, m)
}

fn fact(x: &Expansion, name: &str) -> (f64, &'static str) {
    x.facts
        .iter()
        .find(|(k, _, _)| k == name)
        .map(|(_, v, u)| (*v, *u))
        .unwrap_or_else(|| panic!("missing fact '{name}' in {:?}", x.facts))
}

/// Finds the smallest and largest size seeds across `0..128` plus the mean (`None`).
fn extreme_seeds(r: &Resolved) -> [Option<u64>; 3] {
    let mean = r.draw(None).size.value;
    let mut min = (0u64, f64::INFINITY);
    let mut max = (0u64, f64::NEG_INFINITY);
    for seed in 0..128u64 {
        let v = r.draw(Some(seed)).size.value;
        if v < min.1 {
            min = (seed, v);
        }
        if v > max.1 {
            max = (seed, v);
        }
    }
    assert!(
        min.1 < mean && mean < max.1,
        "{}: extreme seeds failed to bracket mean ({} < {mean} < {})",
        r.kind.name,
        min.1,
        max.1
    );
    [Some(min.0), None, Some(max.0)]
}

/// Measures trough-to-crest vertical wave span directly on upward-facing built water-surface
/// mesh vertices (`normal.y > 0.25`, excluding skirts and bottom slab cap).
fn water_surface_wave_span_m(m: &Model) -> f64 {
    let mesh = &m.lods[0];
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut top_count = 0usize;
    for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
        if n[1] > 0.25 {
            let y = f64::from(p[1]);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            top_count += 1;
        }
    }
    assert!(top_count >= 100, "expected a sampled water surface grid, got {top_count} upward vertices");
    max_y - min_y
}

#[test]
fn all_22_new_env_kinds_resolve_and_build_uniquely_across_32_seeds() {
    let style = env_style();
    let all = NEW_TREES.iter().chain(&PLANTS).chain(&LANDFORMS).chain(&WATERS);
    for &name in all {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing kind '{name}'"));
        let r = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}': {e}"));
        let near = *r.kind.levels.get("near").unwrap_or_else(|| panic!("'{name}' missing near budget")) as usize;
        let mut recipes = BTreeSet::new();
        let mut hashes = BTreeSet::new();
        for seed in std::iter::once(None).chain((0..32u64).map(|k| Some(k * 7_919 + 17))) {
            let x_named = expand(&r, seed, &AsNamed, &entry.from()).unwrap();
            let (_, _, m) = build_kind(name, seed, &style);
            let tris = m.lods[0].triangle_count();
            assert!(tris > 0 && tris <= near, "{name} {seed:?}: {tris} triangles exceeds near budget {near}");
            recipes.insert(x_named.recipe);
            hashes.insert(m.hash);
        }
        assert_eq!((recipes.len(), hashes.len()), (33, 33), "{name}: expected 33 unique recipes and mesh hashes");
    }
}

#[test]
fn new_tree_kinds_preserve_watertight_wood_and_palm_fronds() {
    let style = env_style();
    for &name in &NEW_TREES {
        let (_, x, m) = build_kind(name, None, &style);
        let cards = specula_exemplaria::plans::tree::sprays(x.specimen.get("leaf_cards")) as usize;
        assert_eq!(m.open_edges, 4 * cards, "{name}: wood must be watertight ({} open edges vs {} card edges)", m.open_edges, 4 * cards);
        let (_, j) = m.extras.stats.iter().find(|(_, j)| j.get("op").and_then(|o| o.as_str()) == Some("tree")).unwrap();
        let pruned = j.get("pruned").unwrap();
        for rule in ["short", "crowded", "thin", "bent", "orphaned"] {
            assert_eq!(pruned.get(rule).and_then(|v| v.as_u64()), Some(0), "{name}: pruned {rule} at mean");
        }
        let slender = x.specimen.get("height") / x.specimen.get("trunk_diameter");
        assert!(slender > 10.0 && slender < 80.0, "{name}: slenderness {slender} outside (10, 80)");
        if name == "date_palm" {
            let (_, tex) = m.extras.textures.iter().find(|(_, t)| t.name == "palm_fronds").expect("date_palm palm_fronds texture");
            let solid = tex.base_color.as_chunks::<4>().0.iter().filter(|px| f32::from(px[3]) / 255.0 >= tex.alpha_cutoff).count();
            let share = (solid as f64) / ((tex.size * tex.size) as f64);
            assert!(share > 0.15 && share < 0.85, "date_palm frond mask coverage {share} must be feathered cutout");
        }
    }
}

#[test]
fn plants_respect_low_tri_budgets_wind_and_cutout_conventions() {
    let style = env_style();
    for &name in &PLANTS {
        let (r, x, m) = build_kind(name, None, &style);
        let cat = Json::parse(&x.recipe).unwrap().get("category").and_then(|v| v.as_str().map(str::to_string));
        assert_eq!(cat.as_deref(), Some("foliage"), "{name}: category must be foliage");
        assert_eq!(m.collider, Collider::None, "{name}: light foliage must use collider: none");
        assert!(m.wind.is_some(), "{name}: foliage must carry wind sway");
        let tris = m.lods[0].triangle_count();
        let near = *r.kind.levels.get("near").unwrap() as usize;
        assert!(tris <= near, "{name}: {tris} tris exceeds near budget {near}");
        if name == "meadow_grass" {
            assert!(tris <= 6, "meadow_grass tuft must stay <= 6 tris per FOLIAGE.md (got {tris})");
        }
        // Stage P: Verify blade width and plant height against filed E3 grass/ground-cover bounds.
        let h_m = x.specimen.size.value;
        let blade_m = x.specimen.get("blade_width");
        match name {
            "meadow_grass" => {
                assert!((0.10..=0.36).contains(&h_m), "meadow_grass height {h_m} m outside E3 §3a (10-36 cm)");
                assert!((0.001..=0.006).contains(&blade_m), "meadow_grass blade width {blade_m} m outside E3 §3a (1-6 mm)");
            }
            "tall_reed" => {
                assert!((1.0..=4.0).contains(&h_m), "tall_reed height {h_m} m outside E3 §3g (1-4 m)");
                assert!((0.020..=0.040).contains(&blade_m), "tall_reed blade width {blade_m} m outside E3 §3g (2-4 cm)");
            }
            "forest_fern" => {
                assert!((0.30..=2.50).contains(&h_m), "forest_fern height {h_m} m outside E3 §3f (0.3-2.5 m)");
            }
            "wildflower" => {
                assert!((0.10..=1.00).contains(&h_m), "wildflower height {h_m} m outside E3 §3e (10-100 cm)");
                assert!((0.008..=0.030).contains(&blade_m), "wildflower leaf blade {blade_m} m outside E3 §3e (8-30 mm)");
            }
            "ground_moss" => {
                assert!((0.05..=0.11).contains(&h_m), "ground_moss height {h_m} m outside E3 §3h (5-10 cm)");
                assert!((0.006..=0.009).contains(&blade_m), "ground_moss leaf {blade_m} m outside E3 §3h (6-8 mm)");
            }
            _ => {}
        }
        assert!(!m.extras.textures.is_empty(), "{name}: must bake at least one cutout texture");
        for (_, tex) in &m.extras.textures {
            let total = (tex.size * tex.size) as usize;
            let solid = tex.base_color.as_chunks::<4>().0.iter().filter(|px| f32::from(px[3]) / 255.0 >= tex.alpha_cutoff).count();
            assert!(solid > total / 20 && solid < total * 19 / 20, "{name}/{}: cutout alpha must have solid and cut pixels ({solid}/{total})", tex.name);
        }
    }
}

#[test]
fn landforms_obey_repose_caldera_strata_and_concave_river() {
    let style = env_style();
    for &name in &LANDFORMS {
        let r = library::entry(name).unwrap().resolved().unwrap();
        for seed in extreme_seeds(&r) {
            let (_, x, m) = build_kind(name, seed, &style);
            let cat = Json::parse(&x.recipe).unwrap().get("category").and_then(|v| v.as_str().map(str::to_string));
            assert_eq!(cat.as_deref(), Some("terrain"), "{name} {seed:?}: category must be terrain");
            assert_eq!(m.open_edges, 0, "{name} {seed:?}: terrain slab must be watertight (0 open edges)");
            assert!(m.lods[0].is_watertight(), "{name} {seed:?}: LOD0 terrain slab not watertight");
            let terrain = m.extras.terrain.as_ref().unwrap_or_else(|| panic!("{name} {seed:?}: missing built terrain"));
            let span = x.specimen.get("footprint");
            let yaw_jitter = seed.map_or(0.0, |sv| ((sv.wrapping_mul(19) % 25) as f64) - 12.0);
            match name {
                "sand_dune" => {
                    // Rotate profile along the dune's seeded azimuth (`u = x*ca + z*sa, v = 0`).
                    let (sa, ca) = dmath::sin_cos_f64(yaw_jitter.to_radians());
                    let mut max_windward = 0.0f32;
                    let mut max_slipface = 0.0f32;
                    let max_u = (0.42 * span) as i32;
                    for k in 2..=max_u {
                        let u = f64::from(k);
                        if let Some(s) = terrain.slope_deg_at((-u * ca) as f32, (-u * sa) as f32) {
                            max_windward = max_windward.max(s);
                        }
                        if let Some(s) = terrain.slope_deg_at((u * ca) as f32, (u * sa) as f32) {
                            max_slipface = max_slipface.max(s);
                        }
                    }
                    assert!(
                        (27.0..=36.5).contains(&max_slipface),
                        "sand_dune {seed:?}: slipface slope {max_slipface}° outside dry sand repose"
                    );
                    assert!(
                        max_windward < 20.0 && max_windward < max_slipface - 10.0,
                        "sand_dune {seed:?}: windward {max_windward}° must be gentler than slipface {max_slipface}°"
                    );
                }
                "volcanic_cone" => {
                    let cr = x.specimen.get("channel_width").clamp(1.5, span * 0.28) as f32;
                    let center_y = terrain.height_at(0.0, 0.0).unwrap();
                    let rim_y = terrain.height_at(cr, 0.0).unwrap();
                    assert!(
                        center_y + 1.0 < rim_y,
                        "volcanic_cone {seed:?}: caldera center {center_y} must sit below rim {rim_y}"
                    );
                    let mut flank_samples = Vec::new();
                    for r_step in 0..8 {
                        let rad = cr + (0.06 * span) as f32 + r_step as f32 * (0.03 * span) as f32;
                        if let Some(s) = terrain.slope_deg_at(rad, 0.0) {
                            flank_samples.push(s);
                        }
                    }
                    assert!(flank_samples.len() >= 4, "volcanic_cone {seed:?}: too few flank samples");
                    let mean_flank = flank_samples.iter().sum::<f32>() / flank_samples.len() as f32;
                    assert!(
                        (22.0..=36.0).contains(&mean_flank),
                        "volcanic_cone {seed:?}: mean flank slope {mean_flank}° outside cone regime"
                    );
                }
                "coastal_cliff" => {
                    let (sa, ca) = dmath::sin_cos_f64((0.5 * yaw_jitter).to_radians());
                    let half = 0.35 * span;
                    let steps = (half * 4.0) as usize;
                    let mut profile = Vec::with_capacity(steps + 1);
                    let mut max_slope = 0.0f32;
                    for k in 0..=steps {
                        let u = -half + (k as f64 / steps as f64) * (2.0 * half);
                        if let Some(s) = terrain.slope_deg_at((u * ca) as f32, (u * sa) as f32) {
                            max_slope = max_slope.max(s);
                            profile.push(s);
                        }
                    }
                    assert!(max_slope > 50.0, "coastal_cliff {seed:?}: steep cliff risers missing (max {max_slope}°)");
                    let first_steep = profile.iter().position(|&s| s > 40.0).expect("first steep cliff riser");
                    let last_steep = profile.iter().rposition(|&s| s > 40.0).expect("last steep cliff riser");
                    let interior_benches = profile[first_steep..=last_steep].iter().filter(|&&s| s < 28.0).count();
                    assert!(
                        interior_benches >= 2,
                        "coastal_cliff {seed:?}: expected >= 2 horizontal rock strata benches between steep risers (got {interior_benches})"
                    );
                }
                "river_valley" => {
                    let cw = x.specimen.get("channel_width").clamp(1.0, span * 0.3);
                    let wl = (cw * 9.0).clamp(span * 0.45, span * 1.6);
                    let amp = (cw * 1.25).min(span * 0.18);
                    let phase = ((seed.unwrap_or(0) % 360) as f64) * std::f64::consts::PI / 180.0;
                    let thalweg = |s_frac: f64| -> f32 {
                        let z = (s_frac - 0.5) * span;
                        let xc = amp * dmath::sin_f64(2.0 * std::f64::consts::PI * z / wl + phase);
                        terrain.height_at(xc as f32, z as f32).unwrap()
                    };
                    let y_head = thalweg(0.05);
                    let y_mid = thalweg(0.5);
                    let y_mouth = thalweg(0.95);
                    assert!(
                        y_head > y_mid && y_mid > y_mouth,
                        "river_valley {seed:?}: thalweg must descend ({y_head} > {y_mid} > {y_mouth})"
                    );
                    let chord_mid = 0.5 * (y_head + y_mouth);
                    assert!(
                        y_mid < chord_mid - 0.15,
                        "river_valley {seed:?}: long profile must be strictly concave-up: mid {y_mid} vs chord {chord_mid}"
                    );
                }
                _ => {
                    let mut max_slope = 0.0f32;
                    let lim = (0.35 * span) as i32;
                    for k in -lim..=lim {
                        if let Some(s) = terrain.slope_deg_at(k as f32, 0.0) {
                            max_slope = max_slope.max(s);
                        }
                    }
                    assert!(
                        max_slope < 35.0,
                        "rolling_hills {seed:?}: slopes should remain relaxed below repose ({max_slope}°)"
                    );
                }
            }
        }
    }

    // Backward compatibility: shaper = None builds deterministically with zero error.
    let plain = TerrainSpec {
        size: [32.0, 32.0],
        samples: [33, 33],
        base: 0.0,
        seed: 5,
        layers: vec![NoiseLayer { kind: NoiseKind::Fbm, scale: 14.0, octaves: 3, amplitude: 2.0 }],
        warp: 0.0,
        island: 0.0,
        terrace: (0.0, 0.0),
        pads: vec![],
        hydraulic: None,
        thermal: None,
        splat: vec![],
        offset: [0.0, 0.0],
        edge_lock: 0,
        edits: vec![],
        shaper: None,
    };
    assert_eq!(plain.build(specula_model::terrain::MAX_WORK).unwrap(), plain.build(specula_model::terrain::MAX_WORK).unwrap());
}

#[test]
fn water_kinds_follow_beaufort_jonswap_and_manning_physics() {
    let style = env_style();
    let lake_seeds = extreme_seeds(&library::entry("calm_lake").unwrap().resolved().unwrap());
    let coast_seeds = extreme_seeds(&library::entry("coastal_sea").unwrap().resolved().unwrap());
    let storm_seeds = extreme_seeds(&library::entry("storm_ocean").unwrap().resolved().unwrap());
    let river_seeds = extreme_seeds(&library::entry("mountain_river").unwrap().resolved().unwrap());
    let fall_seeds = extreme_seeds(&library::entry("waterfall").unwrap().resolved().unwrap());

    for tier in 0..3 {
        let (_, x_lake, m_lake) = build_kind("calm_lake", lake_seeds[tier], &style);
        let (_, x_coastal, m_coastal) = build_kind("coastal_sea", coast_seeds[tier], &style);
        let (_, x_storm, m_storm) = build_kind("storm_ocean", storm_seeds[tier], &style);
        let (_, x_river, _) = build_kind("mountain_river", river_seeds[tier], &style);
        let (_, x_fall, m_fall) = build_kind("waterfall", fall_seeds[tier], &style);

        for (name, x) in [
            ("calm_lake", &x_lake),
            ("coastal_sea", &x_coastal),
            ("storm_ocean", &x_storm),
            ("mountain_river", &x_river),
            ("waterfall", &x_fall),
        ] {
            let cat = Json::parse(&x.recipe).unwrap().get("category").and_then(|v| v.as_str().map(str::to_string));
            assert_eq!(cat.as_deref(), Some("water"), "{name} tier {tier}: category must be water");
            for key in ["wave_height_m", "wave_period_s", "flow_speed_m_s", "water_preset", "beaufort"] {
                let (v, u) = fact(x, key);
                assert!(v.is_finite() && v > 0.0 && !u.is_empty(), "{name} tier {tier}: invalid fact {key}={v} {u}");
            }
            // N10: Beaufort force is derived directly from drawn U10 via B = (U10 / 0.836)^(2/3),
            // never an independent echoed input.
            let u10 = x.specimen.get("wind_speed");
            let want_bft = specula_exemplaria::plans::water::beaufort_from_wind(u10);
            let got_bft = fact(x, "beaufort").0;
            assert!(
                (got_bft - want_bft).abs() < 1e-6,
                "{name} tier {tier}: beaufort {got_bft:.4} != derived (U10/0.836)^(2/3) = {want_bft:.4} for U10={u10:.3}"
            );
            if name == "storm_ocean" {
                let (_, preset_label) = fact(x, "water_preset");
                assert_eq!(preset_label, "preset:open_sea", "storm_ocean tier {tier}: expected honest open-sea preset label, got {preset_label}");
            }
        }

        // Beaufort scaling on both physical facts AND direct built mesh surface vertices.
        let (hs_lake, tp_lake) = (fact(&x_lake, "wave_height_m").0, fact(&x_lake, "wave_period_s").0);
        let (hs_coast, tp_coast) = (fact(&x_coastal, "wave_height_m").0, fact(&x_coastal, "wave_period_s").0);
        let (hs_storm, tp_storm) = (fact(&x_storm, "wave_height_m").0, fact(&x_storm, "wave_period_s").0);
        assert!(
            hs_lake < 0.12 && (0.55..=1.8).contains(&hs_coast) && (3.2..=10.5).contains(&hs_storm),
            "tier {tier} Hs scale: {hs_lake}, {hs_coast}, {hs_storm}"
        );
        assert!(hs_lake < hs_coast && hs_coast < hs_storm, "tier {tier}: wave_height_m must grow with Beaufort force");
        assert!(tp_lake < tp_coast && tp_coast < tp_storm, "tier {tier}: wave_period_s must grow with Beaufort force");
        for (name, x, m, hs) in [
            ("calm_lake", &x_lake, &m_lake, hs_lake),
            ("coastal_sea", &x_coastal, &m_coastal, hs_coast),
            ("storm_ocean", &x_storm, &m_storm, hs_storm),
        ] {
            let st = sea_state(x.specimen.get("wind_speed"), x.specimen.get("fetch_km"));
            assert!((hs - st.hs).abs() < 1e-6 && (fact(x, "wave_period_s").0 - st.tp).abs() < 1e-6, "{name} tier {tier}");
            let mesh_span = water_surface_wave_span_m(m);
            assert!(
                (0.25 * hs..=2.2 * hs).contains(&mesh_span),
                "{name} tier {tier}: built mesh wave span {mesh_span:.4} m does not track Hs {hs:.4} m"
            );
        }
        let mesh_lake = water_surface_wave_span_m(&m_lake);
        let mesh_coast = water_surface_wave_span_m(&m_coastal);
        let mesh_storm = water_surface_wave_span_m(&m_storm);
        assert!(
            mesh_lake < mesh_coast && mesh_coast < mesh_storm,
            "tier {tier}: built mesh wave span must order calm_lake ({mesh_lake:.4}) < coastal_sea ({mesh_coast:.4}) < storm_ocean ({mesh_storm:.4})"
        );
        assert!(
            mesh_coast > 4.0 * mesh_lake && mesh_storm > 2.5 * mesh_coast,
            "tier {tier}: built mesh wave relief separation too small ({mesh_lake:.4}, {mesh_coast:.4}, {mesh_storm:.4})"
        );

        // SI Manning open-channel velocity verification on mountain_river.
        let s_riv = &x_river.specimen;
        let want_v = manning_velocity(s_riv.get("channel_width"), s_riv.get("water_depth"), s_riv.get("channel_slope"), s_riv.get("manning_n"));
        let got_v = fact(&x_river, "flow_speed_m_s").0;
        assert!((got_v - want_v).abs() < 1e-6, "mountain_river tier {tier}: Manning V mismatch: {got_v} vs {want_v}");
        assert!((1.0..=5.5).contains(&got_v), "mountain_river tier {tier}: flow speed {got_v} m/s outside step-pool range");

        // Waterfall ballistic throw, Peterka hydraulic-jump sequent depth ratio, and built drop mesh.
        let s_fall = &x_fall.specimen;
        let crest_v = manning_velocity(s_fall.get("channel_width"), s_fall.get("water_depth"), s_fall.get("channel_slope"), s_fall.get("manning_n"));
        let (want_throw, want_imp, want_seq) = waterfall_jump(crest_v, s_fall.get("drop_height"), s_fall.get("water_depth"));
        assert!((fact(&x_fall, "throw_m").0 - want_throw).abs() < 1e-6 && want_throw > 1.0, "waterfall tier {tier}");
        assert!((fact(&x_fall, "flow_speed_m_s").0 - want_imp).abs() < 1e-6 && want_imp > 8.0, "waterfall tier {tier}");
        assert!((fact(&x_fall, "sequent_depth_ratio").0 - want_seq).abs() < 1e-6 && want_seq > 1.0, "waterfall tier {tier}");
        assert!(m_fall.lods[0].parts.len() >= 3, "waterfall tier {tier}: must contain bed, water and foam parts");
        let drop_h = s_fall.get("drop_height");
        let built_drop = f64::from(m_fall.bounds.max[1] - m_fall.bounds.min[1]);
        assert!(built_drop >= drop_h, "waterfall tier {tier}: built vertical span {built_drop:.3} m < drop_height {drop_h:.3} m");
    }
}

/// Env-gated deterministic CPU visual capture (`SPECULA_P5_CAPTURES=<dir>`): renders 4 multi-view
/// PNG contact sheets (`env_trees_new.png`, `env_plants.png`, `env_landforms.png`, `env_water.png`)
/// using pure `dmath` software rasterization with alpha-tested cutout textures and vertex shading.
#[test]
fn capture_env_visual_sheets_when_requested() {
    let Some(dir) = std::env::var_os("SPECULA_P5_CAPTURES").filter(|s| !s.to_string_lossy().trim().is_empty()) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("create SPECULA_P5_CAPTURES dir");

    // 1. New trees: 7 rows x 3 columns (front leafy, 3/4 leafy, front bare wood).
    {
        let (pw, ph) = (280u32, 300u32);
        let (sw, sh) = (pw * 3, ph * NEW_TREES.len() as u32);
        let mut sheet = vec![0u8; (sw * sh * 4) as usize];
        for (row, &name) in NEW_TREES.iter().enumerate() {
            let entry = library::entry(name).unwrap();
            let r = entry.resolved().unwrap();
            let st = kind_style(&r);
            let (_, _, leafy) = build_kind(name, None, &st);
            let mut bare_r = r.clone();
            bare_r.kind.options.insert("season".into(), "bare".into());
            let bare_x = expand(&bare_r, None, &ByStyle(&st), &entry.from()).unwrap();
            let bare = build(&bare_x.recipe, &BuildParams { seed: None, ..BuildParams::new(&st) }).unwrap();
            let y_off = row as u32 * ph;
            let b = leafy.bounds;
            render_panel(&mut sheet, sw, &leafy, b, Panel { x_off: 0, y_off, w: pw, h: ph, az_deg: 0.0, el_deg: 8.0, two_sided: true });
            render_panel(&mut sheet, sw, &leafy, b, Panel { x_off: pw, y_off, w: pw, h: ph, az_deg: 55.0, el_deg: 16.0, two_sided: true });
            render_panel(&mut sheet, sw, &bare, b, Panel { x_off: 2 * pw, y_off, w: pw, h: ph, az_deg: 0.0, el_deg: 8.0, two_sided: true });
        }
        draw_grid(&mut sheet, sw, sh, pw, ph);
        let png = specula_core::png::encode_rgba8(sw, sh, &sheet, specula_core::deflate::Level::Fast);
        std::fs::write(dir.join("env_trees_new.png"), &png).expect("write env_trees_new.png");
    }

    // 2. Plants: 5 rows x 3 columns (front, 3/4 view, elevated oblique).
    render_sheet(&dir.join("env_plants.png"), &PLANTS, 280, 260, [(0.0, 10.0), (48.0, 22.0), (125.0, 42.0)], true);
    // 3. Landforms: 5 rows x 3 columns (3/4 hero, side silhouette, opposite elevated).
    render_sheet(&dir.join("env_landforms.png"), &LANDFORMS, 300, 240, [(38.0, 28.0), (0.0, 12.0), (145.0, 38.0)], false);
    // 4. Water: 5 rows x 3 columns (3/4 hero, side elevation, high oblique).
    render_sheet(&dir.join("env_water.png"), &WATERS, 300, 240, [(42.0, 26.0), (0.0, 14.0), (132.0, 40.0)], false);
}

fn render_sheet(path: &std::path::Path, kinds: &[&str], pw: u32, ph: u32, views: [(f64, f64); 3], two_sided: bool) {
    let (sw, sh) = (pw * 3, ph * kinds.len() as u32);
    let mut sheet = vec![0u8; (sw * sh * 4) as usize];
    for (row, &name) in kinds.iter().enumerate() {
        let r = library::entry(name).unwrap().resolved().unwrap();
        let st = kind_style(&r);
        let (_, _, m) = build_kind(name, None, &st);
        let y_off = row as u32 * ph;
        for (col, &(az, el)) in views.iter().enumerate() {
            render_panel(
                &mut sheet,
                sw,
                &m,
                m.bounds,
                Panel { x_off: col as u32 * pw, y_off, w: pw, h: ph, az_deg: az, el_deg: el, two_sided },
            );
        }
    }
    draw_grid(&mut sheet, sw, sh, pw, ph);
    let png = specula_core::png::encode_rgba8(sw, sh, &sheet, specula_core::deflate::Level::Fast);
    std::fs::write(path, &png).expect("write capture png");
}

fn draw_grid(sheet: &mut [u8], sw: u32, sh: u32, pw: u32, ph: u32) {
    let line = [72u8, 78, 88, 255];
    for y in (ph..sh).step_by(ph as usize) {
        for x in 0..sw {
            let o = ((y * sw + x) * 4) as usize;
            sheet[o..o + 4].copy_from_slice(&line);
        }
    }
    for x in (pw..sw).step_by(pw as usize) {
        for y in 0..sh {
            let o = ((y * sw + x) * 4) as usize;
            sheet[o..o + 4].copy_from_slice(&line);
        }
    }
}

struct Panel {
    x_off: u32,
    y_off: u32,
    w: u32,
    h: u32,
    az_deg: f64,
    el_deg: f64,
    two_sided: bool,
}

fn render_panel(sheet: &mut [u8], sheet_w: u32, m: &Model, bounds: specula_model::Bounds, p: Panel) {
    let (x_off, y_off, w, h) = (p.x_off, p.y_off, p.w, p.h);
    let (sa, ca) = dmath::sin_cos_f64(p.az_deg.to_radians());
    let (se, ce) = dmath::sin_cos_f64(p.el_deg.to_radians());
    let right = [ca, 0.0, -sa];
    let up = [-sa * se, ce, -ca * se];
    let fwd = [sa * ce, se, ca * ce];
    let cx = 0.5 * (f64::from(bounds.min[0]) + f64::from(bounds.max[0]));
    let cy = 0.5 * (f64::from(bounds.min[1]) + f64::from(bounds.max[1]));
    let cz = 0.5 * (f64::from(bounds.min[2]) + f64::from(bounds.max[2]));
    let size = bounds.size();
    let span_x = dmath::hypot_f64(f64::from(size[0]), f64::from(size[2])).max(0.05);
    let span_y = (f64::from(size[1]) * ce + span_x * se).max(0.05);
    let scale = (0.84 * f64::from(w) / span_x).min(0.84 * f64::from(h) / span_y);
    let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let proj = |q_in: [f64; 3]| -> [f64; 3] {
        let q = [q_in[0] - cx, q_in[1] - cy, q_in[2] - cz];
        [0.5 * f64::from(w) + dot3(q, right) * scale, 0.52 * f64::from(h) - dot3(q, up) * scale, dot3(q, fwd)]
    };
    let ground_y = proj([cx, f64::from(bounds.min[1]).min(0.0), cz])[1];
    for py in 0..h {
        let t = f64::from(py) / f64::from(h.max(1));
        let bg = if f64::from(py) >= ground_y && p.two_sided {
            [176u8, 184, 166, 255]
        } else {
            [(206.0 + 24.0 * t) as u8, (222.0 + 18.0 * t) as u8, (240.0 + 10.0 * t) as u8, 255]
        };
        for px in 0..w {
            let o = (((y_off + py) * sheet_w + x_off + px) * 4) as usize;
            sheet[o..o + 4].copy_from_slice(&bg);
        }
    }
    let mut zbuf = vec![f64::NEG_INFINITY; (w * h) as usize];
    let light = {
        let l = [0.55f64, 0.78, 0.36];
        let len = dot3(l, l).sqrt();
        [l[0] / len, l[1] / len, l[2] / len]
    };
    let mesh = &m.lods[0];
    let has_uvs = mesh.uvs.len() == mesh.positions.len();
    for part in &mesh.parts {
        let tex = m.extras.textures.iter().find(|(k, _)| *k == part.material).map(|(_, t)| t.as_ref());
        let is_cutout = tex.is_some_and(|t| t.alpha_cutoff > 0.0);
        let ix = &mesh.indices[part.first_index as usize..(part.first_index + part.index_count) as usize];
        for tri in ix.as_chunks::<3>().0 {
            let p3 = |i: u32| mesh.positions[i as usize].map(f64::from);
            let n3 = |i: u32| mesh.normals[i as usize].map(f64::from);
            let c3 = |i: u32| mesh.colors[i as usize];
            let uv2 = |i: u32| if has_uvs { mesh.uvs[i as usize].map(f64::from) } else { [0.0, 0.0] };
            let s = [proj(p3(tri[0])), proj(p3(tri[1])), proj(p3(tri[2]))];
            let area = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[1][1] - s[0][1]) * (s[2][0] - s[0][0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = (dmath::floor_f64(s[0][0].min(s[1][0]).min(s[2][0])).max(0.0) as u32).min(w.saturating_sub(1));
            let x1 = (dmath::ceil_f64(s[0][0].max(s[1][0]).max(s[2][0])).max(0.0) as u32).min(w.saturating_sub(1));
            let y0 = (dmath::floor_f64(s[0][1].min(s[1][1]).min(s[2][1])).max(0.0) as u32).min(h.saturating_sub(1));
            let y1 = (dmath::ceil_f64(s[0][1].max(s[1][1]).max(s[2][1])).max(0.0) as u32).min(h.saturating_sub(1));
            let (n0, n1, n2) = (n3(tri[0]), n3(tri[1]), n3(tri[2]));
            let (c0, c1, c2) = (c3(tri[0]), c3(tri[1]), c3(tri[2]));
            let (u0, u1, u2) = (uv2(tri[0]), uv2(tri[1]), uv2(tri[2]));
            for py in y0..=y1 {
                let fy = f64::from(py) + 0.5;
                for px in x0..=x1 {
                    let fx = f64::from(px) + 0.5;
                    let w0 = ((s[1][0] - fx) * (s[2][1] - fy) - (s[1][1] - fy) * (s[2][0] - fx)) / area;
                    let w1 = ((s[2][0] - fx) * (s[0][1] - fy) - (s[2][1] - fy) * (s[0][0] - fx)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                        continue;
                    }
                    let z = w0 * s[0][2] + w1 * s[1][2] + w2 * s[2][2];
                    let zi = (py * w + px) as usize;
                    if z <= zbuf[zi] {
                        continue;
                    }
                    let mut rgb = [
                        w0 * f64::from(c0[0]) + w1 * f64::from(c1[0]) + w2 * f64::from(c2[0]),
                        w0 * f64::from(c0[1]) + w1 * f64::from(c1[1]) + w2 * f64::from(c2[1]),
                        w0 * f64::from(c0[2]) + w1 * f64::from(c1[2]) + w2 * f64::from(c2[2]),
                    ];
                    if let Some(t) = tex {
                        let u = w0 * u0[0] + w1 * u1[0] + w2 * u2[0];
                        let v = w0 * u0[1] + w1 * u1[1] + w2 * u2[1];
                        let fu = u - dmath::floor_f64(u);
                        let fv = v - dmath::floor_f64(v);
                        let tx = (dmath::floor_f64(fu * f64::from(t.size)) as usize).min(t.size as usize - 1);
                        let ty = (dmath::floor_f64(fv * f64::from(t.size)) as usize).min(t.size as usize - 1);
                        let to = (ty * t.size as usize + tx) * 4;
                        let alpha = f64::from(t.base_color[to + 3]) / 255.0;
                        if t.alpha_cutoff > 0.0 && alpha < f64::from(t.alpha_cutoff) {
                            continue;
                        }
                        rgb = [
                            f64::from(t.base_color[to]),
                            f64::from(t.base_color[to + 1]),
                            f64::from(t.base_color[to + 2]),
                        ];
                    }
                    let nx = w0 * n0[0] + w1 * n1[0] + w2 * n2[0];
                    let ny = w0 * n0[1] + w1 * n1[1] + w2 * n2[1];
                    let nz = w0 * n0[2] + w1 * n1[2] + w2 * n2[2];
                    let nl = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
                    let ndl = (nx * light[0] + ny * light[1] + nz * light[2]) / nl;
                    let diff = if is_cutout { ndl.abs() * 0.65 + 0.35 } else { ndl.max(0.0) * 0.72 + 0.28 };
                    zbuf[zi] = z;
                    let o = (((y_off + py) * sheet_w + x_off + px) * 4) as usize;
                    sheet[o] = (rgb[0] * diff).clamp(0.0, 255.0) as u8;
                    sheet[o + 1] = (rgb[1] * diff).clamp(0.0, 255.0) as u8;
                    sheet[o + 2] = (rgb[2] * diff).clamp(0.0, 255.0) as u8;
                    sheet[o + 3] = 255;
                }
            }
        }
    }
}

#[test]
fn landform_and_water_report_skirt_facts_and_support_skirt_option() {
    let style = env_style();
    for &name in LANDFORMS.iter().chain(&WATERS) {
        let (_, x, _) = build_kind(name, Some(1), &style);
        let (sd, sd_unit) = fact(&x, "skirt_depth");
        let (off, off_unit) = fact(&x, "placement_y_offset");
        assert_eq!((sd_unit, off_unit), ("m", "m"), "{name}");
        assert!(sd > 0.0, "{name}: default slab skirt_depth must be positive, got {sd}");
        assert!(off <= 0.0, "{name}: placement_y_offset must be <= 0, got {off}");
    }
    // Sea-state water kinds carry exact flush waterline sink offset (-skirt_depth).
    for &sea in &["calm_lake", "coastal_sea", "storm_ocean"] {
        let (_, x, _) = build_kind(sea, Some(1), &style);
        let (sd, _) = fact(&x, "skirt_depth");
        let (off, _) = fact(&x, "placement_y_offset");
        assert!((off + sd).abs() < 1e-9, "{sea}: placement_y_offset ({off}) must equal -skirt_depth ({sd})");
    }
    // Optional `skirt` option: "slab" matches default byte-for-byte; "thin" minimizes skirt; "none" removes vertical walls.
    for &name in &["sand_dune", "storm_ocean", "mountain_river", "waterfall"] {
        let entry = library::entry(name).unwrap();
        let base_r = entry.resolved().unwrap();
        let base_x = expand(&base_r, Some(1), &ByStyle(&style), &entry.from()).unwrap();
        let base_m = build(&base_x.recipe, &BuildParams { seed: Some(1), ..BuildParams::new(&style) }).unwrap();

        let mut slab_kind = base_r.kind.clone();
        slab_kind.options.insert("skirt".into(), "slab".into());
        let slab_r = specula_exemplaria::resolve(&slab_kind, None).unwrap();
        let slab_x = expand(&slab_r, Some(1), &ByStyle(&style), &entry.from()).unwrap();
        assert_eq!(slab_x.recipe, base_x.recipe, "{name}: explicit skirt='slab' must match default recipe byte-for-byte");

        let mut thin_kind = base_r.kind.clone();
        thin_kind.options.insert("skirt".into(), "thin".into());
        let thin_r = specula_exemplaria::resolve(&thin_kind, None).unwrap();
        let thin_x = expand(&thin_r, Some(1), &ByStyle(&style), &entry.from()).unwrap();
        let (thin_sd, _) = fact(&thin_x, "skirt_depth");
        assert!(thin_sd > 0.0 && thin_sd <= 0.2, "{name}: thin skirt_depth {thin_sd}");
        build(&thin_x.recipe, &BuildParams { seed: Some(1), ..BuildParams::new(&style) }).unwrap();

        let mut none_kind = base_r.kind.clone();
        none_kind.options.insert("skirt".into(), "none".into());
        let none_r = specula_exemplaria::resolve(&none_kind, None).unwrap();
        let none_x = expand(&none_r, Some(1), &ByStyle(&style), &entry.from()).unwrap();
        let (none_sd, _) = fact(&none_x, "skirt_depth");
        let (none_off, _) = fact(&none_x, "placement_y_offset");
        assert_eq!((none_sd, none_off), (0.0, 0.0), "{name}: skirt='none' must zero skirt_depth and placement_y_offset");
        let none_m = build(&none_x.recipe, &BuildParams { seed: Some(1), ..BuildParams::new(&style) }).unwrap();
        assert!(
            none_m.lods[0].triangle_count() < base_m.lods[0].triangle_count(),
            "{name}: skirt='none' ({}) should omit side-wall/floor triangles vs slab ({})",
            none_m.lods[0].triangle_count(),
            base_m.lods[0].triangle_count()
        );
        if name == "mountain_river" {
            let rec = Json::parse(&none_x.recipe).unwrap();
            let bed = rec
                .get("parts")
                .and_then(Json::as_array)
                .unwrap()
                .iter()
                .find(|p| p.get("name").and_then(Json::as_str) == Some("riverbed"))
                .expect("mountain_river riverbed part");
            let gen_obj = bed.get("generate").expect("riverbed generate");
            assert_eq!(gen_obj.get("base").and_then(Json::as_f64), Some(0.0), "mountain_river skirt='none' must flush base to 0.0");
            assert_eq!(gen_obj.get("depth").and_then(Json::as_f64), Some(0.0), "mountain_river skirt='none' must zero depth");
            assert!(
                none_m.bounds.max[1] < base_m.bounds.max[1] - 1.0,
                "mountain_river skirt='none' max_y ({:.3}) should drop below elevated slab max_y ({:.3})",
                none_m.bounds.max[1],
                base_m.bounds.max[1]
            );
        }
    }
}

/// Regression test for M5: `colors` overrides on all 10 `landform` & `water` kinds (including
/// terrain `splat` layers and `waterfall`'s `op == "gradient"` cascade) visibly shift built
/// vertex colours, while omitting overrides stays byte-identical.
#[test]
fn landform_and_water_color_overrides_shift_built_mesh_vertex_colors() {
    let style = env_style();
    let mean_rgb = |m: &Model| -> [f64; 3] {
        let cols = &m.lods[0].colors;
        assert!(!cols.is_empty());
        let n = cols.len() as f64;
        let (mut r, mut g, mut b) = (0.0, 0.0, 0.0);
        for c in cols {
            r += f64::from(c[0]);
            g += f64::from(c[1]);
            b += f64::from(c[2]);
        }
        [r / n, g / n, b / n]
    };
    let build_with_colors = |name: &str, overrides: &[(&str, &str)]| -> (Expansion, Model) {
        let entry = library::entry(name).unwrap();
        let base_r = entry.resolved().unwrap();
        let mut kind = base_r.kind.clone();
        for &(role, hex) in overrides {
            kind.colors.insert(role.into(), hex.into());
        }
        let r = specula_exemplaria::resolve(&kind, None).unwrap();
        let x = expand(&r, Some(1), &ByStyle(&style), &entry.from()).unwrap();
        let m = build(&x.recipe, &BuildParams { seed: Some(1), ..BuildParams::new(&style) }).unwrap();
        (x, m)
    };

    // 1. sand_dune with colors: { sand: "#ff0000" } visibly shifts built mesh into red.
    let (_, dune_base) = build_with_colors("sand_dune", &[]);
    let (_, dune_red) = build_with_colors("sand_dune", &[("sand", "#ff0000")]);
    assert_ne!(dune_red.hash, dune_base.hash, "sand_dune red override must change mesh hash");
    let dune_base_rgb = mean_rgb(&dune_base);
    let dune_red_rgb = mean_rgb(&dune_red);
    assert!(
        dune_red_rgb[0] > dune_base_rgb[0] + 20.0 && dune_red_rgb[1] + 80.0 < dune_base_rgb[1] && dune_red_rgb[2] + 60.0 < dune_base_rgb[2],
        "sand_dune red override did not visibly shift vertex RGB: base={dune_base_rgb:?}, red={dune_red_rgb:?}"
    );
    assert!(
        dune_red.lods[0].colors.iter().any(|c| c[0] >= 220 && c[1] <= 45 && c[2] <= 45),
        "sand_dune red override missing saturated red vertices"
    );

    // 2. storm_ocean with colors: { water: "#44aa22" } visibly shifts built mesh from blue to green.
    let (_, storm_base) = build_with_colors("storm_ocean", &[]);
    let (_, storm_green) = build_with_colors("storm_ocean", &[("water", "#44aa22")]);
    assert_ne!(storm_green.hash, storm_base.hash, "storm_ocean green override must change mesh hash");
    let storm_base_rgb = mean_rgb(&storm_base);
    let storm_green_rgb = mean_rgb(&storm_green);
    assert!(
        storm_base_rgb[2] > storm_base_rgb[1],
        "expected default storm_ocean to be blue-dominant, got {storm_base_rgb:?}"
    );
    assert!(
        storm_green_rgb[1] > storm_green_rgb[2] + 35.0 && storm_green_rgb[1] > storm_base_rgb[1] + 40.0,
        "storm_ocean green override did not visibly shift vertex RGB: base={storm_base_rgb:?}, green={storm_green_rgb:?}"
    );

    // 3. waterfall with water and foam overrides rewrites both static color ops AND cascade gradient.
    let (_, fall_base) = build_with_colors("waterfall", &[]);
    let (fall_x, fall_ov) = build_with_colors("waterfall", &[("water", "#44aa22"), ("foam", "#ff6600")]);
    assert_ne!(fall_ov.hash, fall_base.hash, "waterfall override must change mesh hash");
    let fall_json = Json::parse(&fall_x.recipe).unwrap();
    let cascade = fall_json
        .get("parts")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .find(|p| p.get("name").and_then(Json::as_str) == Some("cascade"))
        .expect("waterfall cascade part");
    let grad = cascade
        .get("ops")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .find(|o| o.get("op").and_then(Json::as_str) == Some("gradient"))
        .expect("cascade gradient op");
    assert_eq!(grad.get("from").and_then(Json::as_str), Some("#ff6600"), "cascade gradient from must obey foam override");
    assert_eq!(grad.get("to").and_then(Json::as_str), Some("#44aa22"), "cascade gradient to must obey water override");
    let water_part = fall_ov.lods[0].parts.iter().find(|p| p.material == "water").expect("built waterfall water part");
    let w_idx = &fall_ov.lods[0].indices[water_part.first_index as usize..(water_part.first_index + water_part.index_count) as usize];
    assert!(
        w_idx.iter().any(|&vi| {
            let c = fall_ov.lods[0].colors[vi as usize];
            c[1] > c[2] + 50 && c[1] > c[0] + 30
        }),
        "waterfall water/cascade mesh missing green water vertices from override"
    );
    // `upper_stream` and `plunge_pool` are purely `#44aa22`; orange vertices inside the `water`
    // material part can only come from `cascade`'s `op == "gradient"` `from: "#ff6600"`.
    assert!(
        w_idx.iter().any(|&vi| {
            let c = fall_ov.lods[0].colors[vi as usize];
            c[0] >= 200 && c[1] >= 80 && c[2] <= 45
        }),
        "waterfall cascade gradient mesh missing orange foam-end vertices inside water part"
    );
    let foam_part = fall_ov.lods[0].parts.iter().find(|p| p.material == "foam").expect("built waterfall foam part");
    let f_idx = &fall_ov.lods[0].indices[foam_part.first_index as usize..(foam_part.first_index + foam_part.index_count) as usize];
    assert!(
        f_idx.iter().any(|&vi| {
            let c = fall_ov.lods[0].colors[vi as usize];
            c[0] >= 220 && c[1] >= 80 && c[2] <= 40
        }),
        "waterfall foam_pool mesh missing orange vertices from foam override"
    );
    // Water-only override (without foam) also shifts cascade gradient green.
    let (fall_w_x, fall_w) = build_with_colors("waterfall", &[("water", "#44aa22")]);
    assert_ne!(fall_w.hash, fall_base.hash);
    let fall_w_json = Json::parse(&fall_w_x.recipe).unwrap();
    let w_grad = fall_w_json
        .get("parts")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .find(|p| p.get("name").and_then(Json::as_str) == Some("cascade"))
        .unwrap()
        .get("ops")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .find(|o| o.get("op").and_then(Json::as_str) == Some("gradient"))
        .unwrap();
    assert_eq!(w_grad.get("to").and_then(Json::as_str), Some("#44aa22"));
    assert_ne!(w_grad.get("from").and_then(Json::as_str), Some("#d6edf4"));

    // 4. Every one of the remaining 7 landform & water kinds changes built mesh hash under a role colour override.
    for (name, role, hex) in [
        ("rolling_hills", "ground", "#cc2244"),
        ("river_valley", "ground", "#cc2244"),
        ("volcanic_cone", "rock", "#22cc66"),
        ("coastal_cliff", "rock", "#2266cc"),
        ("calm_lake", "water", "#cc4422"),
        ("coastal_sea", "water", "#44aa22"),
        ("mountain_river", "bed", "#cc3344"),
    ] {
        let (_, base_m) = build_with_colors(name, &[]);
        let (_, ov_m) = build_with_colors(name, &[(role, hex)]);
        assert_ne!(ov_m.hash, base_m.hash, "{name}: overriding '{role}' to {hex} must change built mesh colours/hash");
    }
}

#[test]
fn tree_and_plant_color_overrides_shift_baked_texgraph_pixels() {
    let style = env_style();
    let roles = ByStyle(&style);

    let build_model = |name: &str, use_kind: bool, colors: &[(&str, &str)]| -> Model {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing library entry {name}"));
        let mut kind = entry.resolved().unwrap().kind.clone();
        kind.use_kind_colors = use_kind;
        for &(role, val) in colors {
            kind.colors.insert(role.to_owned(), val.to_owned());
        }
        let r = specula_exemplaria::resolve(&kind, None).unwrap_or_else(|e| panic!("resolve {name}: {e}"));
        let x = expand(&r, Some(1), &roles, &entry.from()).unwrap_or_else(|e| panic!("expand {name}: {e}"));
        build(&x.recipe, &BuildParams { seed: Some(1), ..BuildParams::new(&style) }).unwrap_or_else(|e| panic!("build {name}: {e}"))
    };

    let mean_opaque_rgb = |m: &Model, tex_substr: &str| -> [f64; 3] {
        let (_, ts) = m
            .extras
            .textures
            .iter()
            .find(|(k, ts)| k.contains(tex_substr) || ts.name.contains(tex_substr))
            .unwrap_or_else(|| panic!("texture matching '{tex_substr}' missing"));
        let mut sum = [0.0f64; 3];
        let mut n = 0usize;
        for px in ts.base_color.as_chunks::<4>().0 {
            if px[3] >= 128 {
                sum[0] += f64::from(px[0]);
                sum[1] += f64::from(px[1]);
                sum[2] += f64::from(px[2]);
                n += 1;
            }
        }
        assert!(n > 0, "texture '{tex_substr}' had no opaque pixels");
        [sum[0] / n as f64, sum[1] / n as f64, sum[2] / n as f64]
    };

    // 1. `red_maple`: default leafage is green (`G > R`); `use_kind_colors: true` (crimson `#b83a24`)
    //    AND explicit `colors: { leaf: "#cc3344" }` must shift baked `leafage` texture to red-dominant!
    let maple_base = build_model("red_maple", false, &[]);
    let maple_kind = build_model("red_maple", true, &[]);
    let maple_ov = build_model("red_maple", false, &[("leaf", "#cc3344")]);
    let mb = mean_opaque_rgb(&maple_base, "leafage");
    let mk = mean_opaque_rgb(&maple_kind, "leafage");
    let mo = mean_opaque_rgb(&maple_ov, "leafage");
    assert!(mb[1] > mb[0], "default red_maple leafage should be green-dominant: {mb:?}");
    assert!(mk[0] > mk[1] + 50.0, "use_kind_colors red_maple leafage must turn autumn red: {mk:?}");
    assert!(mo[0] > mo[1] + 50.0, "explicit leaf override on red_maple must shift baked texture red: {mo:?}");

    // Also verify needle & frond tree forms shift baked texture pixels.
    for (tree, hex) in [("norway_spruce", "#4466cc"), ("date_palm", "#cc4422")] {
        let base_m = build_model(tree, false, &[]);
        let ov_m = build_model(tree, false, &[("leaf", hex)]);
        let b_rgb = mean_opaque_rgb(&base_m, "leafage");
        let o_rgb = mean_opaque_rgb(&ov_m, "leafage");
        let diff = (b_rgb[0] - o_rgb[0]).abs() + (b_rgb[1] - o_rgb[1]).abs() + (b_rgb[2] - o_rgb[2]).abs();
        assert!(diff > 40.0, "{tree}: leaf override {hex} did not shift baked leafage texture: {b_rgb:?} -> {o_rgb:?}");
    }

    // 2. All 5 `plant` kinds: overriding `leaf`/`stem`/`blossom` visibly shifts baked texgraph RGB!
    let wf_base = build_model("wildflower", false, &[]);
    let wf_ov = build_model("wildflower", false, &[("blossom", "#ff44aa"), ("leaf", "#4488cc")]);
    let wf_head_b = mean_opaque_rgb(&wf_base, "heads");
    let wf_head_o = mean_opaque_rgb(&wf_ov, "heads");
    assert!(wf_head_o[0] > wf_head_o[1] + 40.0, "wildflower blossom #ff44aa must shift baked heads magenta/pink: {wf_head_b:?} -> {wf_head_o:?}");
    let wf_stem_b = mean_opaque_rgb(&wf_base, "stems");
    let wf_stem_o = mean_opaque_rgb(&wf_ov, "stems");
    assert!(wf_stem_o[2] > wf_stem_o[1] + 20.0, "wildflower leaf #4488cc must shift baked stems blue: {wf_stem_b:?} -> {wf_stem_o:?}");

    for (plant, role, tex, hex) in [
        ("meadow_grass", "leaf", "blades", "#cc3344"),
        ("tall_reed", "stem", "culms", "#4466cc"),
        ("tall_reed", "blossom", "plumes", "#cc33aa"),
        ("forest_fern", "leaf", "frond", "#cc4422"),
        ("ground_moss", "leaf", "shoots", "#4466cc"),
    ] {
        let base_m = build_model(plant, false, &[]);
        let ov_m = build_model(plant, false, &[(role, hex)]);
        let b_rgb = mean_opaque_rgb(&base_m, tex);
        let o_rgb = mean_opaque_rgb(&ov_m, tex);
        let diff = (b_rgb[0] - o_rgb[0]).abs() + (b_rgb[1] - o_rgb[1]).abs() + (b_rgb[2] - o_rgb[2]).abs();
        assert!(diff > 40.0, "{plant} ({role}={hex}): baked texture '{tex}' RGB did not shift: {b_rgb:?} -> {o_rgb:?}");
    }
}
