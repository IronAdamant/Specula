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

#[test]
fn all_22_new_env_kinds_resolve_and_build_uniquely_across_32_seeds() {
    let style = env_style();
    let before = specula_exemplaria::draw::backstops::counts();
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
    assert_eq!(specula_exemplaria::draw::backstops::counts(), before, "no draw backstops may act");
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
            let solid = tex.base_color.chunks_exact(4).filter(|px| f32::from(px[3]) / 255.0 >= tex.alpha_cutoff).count();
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
            assert!(tris <= 12, "meadow_grass tuft must stay <= 12 tris (got {tris})");
        }
        assert!(!m.extras.textures.is_empty(), "{name}: must bake at least one cutout texture");
        for (_, tex) in &m.extras.textures {
            let total = (tex.size * tex.size) as usize;
            let solid = tex.base_color.chunks_exact(4).filter(|px| f32::from(px[3]) / 255.0 >= tex.alpha_cutoff).count();
            assert!(solid > total / 20 && solid < total * 19 / 20, "{name}/{}: cutout alpha must have solid and cut pixels ({solid}/{total})", tex.name);
        }
    }
}

#[test]
fn landforms_obey_repose_caldera_strata_and_concave_river() {
    let style = env_style();
    for &name in &LANDFORMS {
        let (_, x, m) = build_kind(name, None, &style);
        let cat = Json::parse(&x.recipe).unwrap().get("category").and_then(|v| v.as_str().map(str::to_string));
        assert_eq!(cat.as_deref(), Some("terrain"), "{name}: category must be terrain");
        assert_eq!(m.open_edges, 0, "{name}: terrain slab must be watertight (0 open edges)");
        let terrain = m.extras.terrain.as_ref().unwrap_or_else(|| panic!("{name}: missing built terrain"));
        match name {
            "sand_dune" => {
                // At seed=None azimuth=0: windward is -X, leeward slipface is +X.
                let mut max_windward = 0.0f32;
                let mut max_slipface = 0.0f32;
                for k in 2..28 {
                    let dx = k as f32;
                    if let Some(s) = terrain.slope_deg_at(-dx, 0.0) {
                        max_windward = max_windward.max(s);
                    }
                    if let Some(s) = terrain.slope_deg_at(dx, 0.0) {
                        max_slipface = max_slipface.max(s);
                    }
                }
                assert!(max_slipface >= 28.0 && max_slipface <= 35.5, "sand_dune slipface slope {max_slipface}° outside dry sand repose");
                assert!(max_windward < 18.0 && max_windward < max_slipface - 10.0, "sand_dune windward {max_windward}° must be gentler than slipface {max_slipface}°");
            }
            "volcanic_cone" => {
                let cr = x.specimen.get("channel_width") as f32;
                let center_y = terrain.height_at(0.0, 0.0).unwrap();
                let rim_y = terrain.height_at(cr, 0.0).unwrap();
                assert!(center_y + 1.5 < rim_y, "volcanic_cone caldera center {center_y} must sit below rim {rim_y}");
                let mut flank_samples = Vec::new();
                for r_step in 0..8 {
                    let r = cr + 4.0 + r_step as f32 * 2.0;
                    if let Some(s) = terrain.slope_deg_at(r, 0.0) {
                        flank_samples.push(s);
                    }
                }
                let mean_flank = flank_samples.iter().sum::<f32>() / flank_samples.len() as f32;
                assert!(mean_flank >= 24.0 && mean_flank <= 34.0, "volcanic_cone mean flank slope {mean_flank}° outside 25-33° cone regime");
            }
            "coastal_cliff" => {
                let mut max_slope = 0.0f32;
                let mut bench_samples = 0usize;
                for k in 0..48 {
                    let x_pos = -20.0 + k as f32;
                    if let Some(s) = terrain.slope_deg_at(x_pos, 0.0) {
                        max_slope = max_slope.max(s);
                        if x_pos > 1.0 && x_pos < 13.0 && s < 25.0 {
                            bench_samples += 1;
                        }
                    }
                }
                assert!(max_slope > 50.0, "coastal_cliff must have steep cliff risers (got max {max_slope}°)");
                assert!(bench_samples >= 2, "coastal_cliff must form horizontal rock strata benches along the face");
            }
            "river_valley" => {
                // At seed=None phase=0: meander centreline x_c(z) = amp * sin(2*pi*z/wavelength).
                let span = x.specimen.get("footprint");
                let cw = x.specimen.get("channel_width").clamp(1.0, span * 0.3);
                let wl = (cw * 9.0).clamp(span * 0.45, span * 1.6);
                let amp = (cw * 1.25).min(span * 0.18);
                let thalweg = |s_frac: f64| -> f32 {
                    let z = (s_frac - 0.5) * span;
                    let xc = amp * dmath::sin_f64(2.0 * std::f64::consts::PI * z / wl);
                    terrain.height_at(xc as f32, z as f32).unwrap()
                };
                let y_head = thalweg(0.05);
                let y_mid = thalweg(0.5);
                let y_mouth = thalweg(0.95);
                assert!(y_head > y_mid && y_mid > y_mouth, "river_valley thalweg must descend ({y_head} > {y_mid} > {y_mouth})");
                let chord_mid = 0.5 * (y_head + y_mouth);
                assert!(y_mid < chord_mid - 0.15, "river_valley long profile must be strictly concave-up: mid {y_mid} vs chord {chord_mid}");
            }
            _ => {
                let mut max_slope = 0.0f32;
                for k in -20..=20 {
                    if let Some(s) = terrain.slope_deg_at(k as f32, 0.0) {
                        max_slope = max_slope.max(s);
                    }
                }
                assert!(max_slope < 35.0, "rolling_hills slopes should remain relaxed below repose ({max_slope}°)");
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
    let (_, x_lake, _) = build_kind("calm_lake", None, &style);
    let (_, x_coastal, _) = build_kind("coastal_sea", None, &style);
    let (_, x_storm, _) = build_kind("storm_ocean", None, &style);
    let (_, x_river, _) = build_kind("mountain_river", None, &style);
    let (_, x_fall, m_fall) = build_kind("waterfall", None, &style);

    for (name, x) in [
        ("calm_lake", &x_lake),
        ("coastal_sea", &x_coastal),
        ("storm_ocean", &x_storm),
        ("mountain_river", &x_river),
        ("waterfall", &x_fall),
    ] {
        let cat = Json::parse(&x.recipe).unwrap().get("category").and_then(|v| v.as_str().map(str::to_string));
        assert_eq!(cat.as_deref(), Some("water"), "{name}: category must be water");
        for key in ["wave_height_m", "wave_period_s", "flow_speed_m_s", "water_preset"] {
            let (v, u) = fact(x, key);
            assert!(v.is_finite() && v > 0.0 && !u.is_empty(), "{name}: invalid fact {key}={v} {u}");
        }
    }

    // Beaufort scaling: calm_lake < coastal_sea < storm_ocean for both Hs and Tp.
    let (hs_lake, tp_lake) = (fact(&x_lake, "wave_height_m").0, fact(&x_lake, "wave_period_s").0);
    let (hs_coast, tp_coast) = (fact(&x_coastal, "wave_height_m").0, fact(&x_coastal, "wave_period_s").0);
    let (hs_storm, tp_storm) = (fact(&x_storm, "wave_height_m").0, fact(&x_storm, "wave_period_s").0);
    assert!(hs_lake < 0.1 && hs_coast > 0.7 && hs_coast < 1.5 && hs_storm > 4.0 && hs_storm < 8.5, "Hs scale: {hs_lake}, {hs_coast}, {hs_storm}");
    assert!(hs_lake < hs_coast && hs_coast < hs_storm, "wave_height_m must grow with Beaufort force");
    assert!(tp_lake < tp_coast && tp_coast < tp_storm, "wave_period_s must grow with Beaufort force");
    let st_storm = sea_state(x_storm.specimen.get("wind_speed"), x_storm.specimen.get("fetch_km"));
    assert!((hs_storm - st_storm.hs).abs() < 1e-6 && (tp_storm - st_storm.tp).abs() < 1e-6);

    // SI Manning open-channel velocity verification on mountain_river.
    let s_riv = &x_river.specimen;
    let want_v = manning_velocity(s_riv.get("channel_width"), s_riv.get("water_depth"), s_riv.get("channel_slope"), s_riv.get("manning_n"));
    let got_v = fact(&x_river, "flow_speed_m_s").0;
    assert!((got_v - want_v).abs() < 1e-6, "mountain_river Manning V mismatch: {got_v} vs {want_v}");
    assert!(got_v > 1.5 && got_v < 4.5, "mountain_river flow speed {got_v} m/s outside step-pool range");

    // Waterfall ballistic throw and Peterka hydraulic-jump sequent depth ratio.
    let s_fall = &x_fall.specimen;
    let crest_v = manning_velocity(s_fall.get("channel_width"), s_fall.get("water_depth"), s_fall.get("channel_slope"), s_fall.get("manning_n"));
    let (want_throw, want_imp, want_seq) = waterfall_jump(crest_v, s_fall.get("drop_height"), s_fall.get("water_depth"));
    assert!((fact(&x_fall, "throw_m").0 - want_throw).abs() < 1e-6 && want_throw > 1.5);
    assert!((fact(&x_fall, "flow_speed_m_s").0 - want_imp).abs() < 1e-6 && want_imp > 10.0);
    assert!((fact(&x_fall, "sequent_depth_ratio").0 - want_seq).abs() < 1e-6 && want_seq > 1.0);
    assert!(m_fall.lods[0].parts.len() >= 3, "waterfall must contain bed, water and foam parts");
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
