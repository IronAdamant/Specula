//! Every Sepulcra recipe builds, is valid, stays within games/sepulcra/STYLE.md's triangle
//! budgets and proportions, simplifies into LODs, and builds bit-identically (pinned hash).
#![allow(clippy::disallowed_methods, reason = "a test or benchmark harness (timings, cameras for pictures), not simulation code")]

use std::collections::BTreeMap;
use std::path::PathBuf;

use specula_core::hash::StableHasher;
use specula_model::{build, BuildParams, Model, Style};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets")
}

fn load() -> (Style, BTreeMap<String, String>) {
    let style = Style::parse(&std::fs::read_to_string(root().join("style.json")).unwrap()).unwrap();
    let mut lib = BTreeMap::new();
    for e in std::fs::read_dir(root().join("recipes")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            lib.insert(p.file_stem().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(&p).unwrap());
        }
    }
    (style, lib)
}

fn model(style: &Style, lib: &BTreeMap<String, String>, name: &str, tier: Option<f64>) -> Model {
    let vals: Vec<(&str, f64)> = tier.map(|t| vec![("tier", t)]).unwrap_or_default();
    let text = lib.get(name).unwrap_or_else(|| panic!("missing recipe {name}"));
    build(text, &BuildParams { values: &vals, library: Some(lib), ..BuildParams::new(style) }).unwrap_or_else(|e| panic!("{name} tier {tier:?}: {e}"))
}

const STONES: [&str; 4] = ["warding_stone", "rune_pillar", "brazier_cairn", "sky_obelisk"];
const ENEMIES: [(&str, f32); 3] = [("shambler", 1.7), ("skeleton_runner", 1.8), ("wraith", 2.2)];
const OTHERS: [&str; 6] = ["wall_segment", "tombstone", "graveyard_fence", "brazier_fire", "bone_colossus", "slab_cliff"];

/// Map 2 (Frozen Wasteland) and Map 3 (Volcanic Rift) procedural assets (29 recipes total).
const MAP23_STONES: [&str; 12] = [
    "frost_warding", "frost_pillar", "frost_obelisk", "gelu", "fulmen", "ventus",
    "volcanic_warding", "volcanic_brazier", "volcanic_obelisk", "rogus", "saxum", "sylva",
];
const MAP23_WALLS: [&str; 2] = ["wall_frost", "wall_volcanic"];
const MAP23_PROPS: [(&str, usize); 6] = [
    ("frost_pine", 1500), ("glacial_spire", 1500), ("frost_crystal", 1500),
    ("basalt_arch", 1500), ("magma_vent", 1500), ("volcanic_snag", 1500),
];
const MAP23_ENEMIES: [(&str, usize, usize); 9] = [
    ("frost_stalker", 300, 800), ("rime_husk", 300, 800), ("glacial_wyvern", 300, 800), ("frost_titan", 300, 2500),
    ("cinder_hound", 300, 800), ("ash_crawler", 300, 800), ("tumidus", 300, 800), ("ember_wyvern", 300, 800), ("obsidian_colossus", 300, 2500),
];

/// Map 4 (The Sunken Ossuary) procedural assets: 4 carved stone towers, wall, 4 props (incl. runeblade),
/// 5 rigged mobs + warhorse mount exercising Form-Mend + Wave B garments/fur/chains.
const MAP4_STONES: [&str; 4] = ["tempest_spire", "siphon_monolith", "astral_mortar", "reliquary_beacon"];
const MAP4_WALLS: [&str; 1] = ["wall_ossuary"];
const MAP4_PROPS: [(&str, usize); 4] = [
    ("ossuary_arch", 1500), ("reliquary_shrine", 1500), ("bone_obelisk", 1500), ("ossuary_runeblade", 1500),
];
const MAP4_ENEMIES: [(&str, usize, usize); 6] = [
    ("blight_hound", 300, 3000),
    ("dread_steed", 300, 4500),
    ("hollow_seraph", 300, 1200),
    ("dread_cavalier", 300, 15000),
    ("oathbreaker_sentinel", 300, 15000),
    ("ossuary_archon", 300, 13000),
];

/// Every asset (stones at each tier) with its STYLE.md triangle budget.
fn all(style: &Style, lib: &BTreeMap<String, String>) -> Vec<(String, Model, usize, usize)> {
    let mut out = Vec::new();
    for s in STONES {
        for t in 1..=3 {
            let max = if t == 3 { 3000 } else { 1500 };
            out.push((format!("{s} {t}"), model(style, lib, s, Some(t as f64)), 0, max));
        }
    }
    for (e, _) in ENEMIES {
        out.push((e.to_string(), model(style, lib, e, None), 300, 800));
    }
    for (o, max) in OTHERS.iter().zip([1000, 400, 700, 700, 2500, 3000]) {
        out.push((o.to_string(), model(style, lib, o, None), 0, max));
    }
    out
}

#[test]
fn every_recipe_in_the_folder_is_covered() {
    let (_, lib) = load();
    for name in lib.keys() {
        let known = STONES.contains(&name.as_str())
            || ENEMIES.iter().any(|(e, _)| e == name)
            || OTHERS.contains(&name.as_str())
            || MAP23_STONES.contains(&name.as_str())
            || MAP23_WALLS.contains(&name.as_str())
            || MAP23_PROPS.iter().any(|(p, _)| p == name)
            || MAP23_ENEMIES.iter().any(|(e, _, _)| e == name)
            || MAP4_STONES.contains(&name.as_str())
            || MAP4_WALLS.contains(&name.as_str())
            || MAP4_PROPS.iter().any(|(p, _)| p == name)
            || MAP4_ENEMIES.iter().any(|(e, _, _)| e == name)
            || ["rune_glyph", "rune_column"].contains(&name.as_str())
            || PROCGEN.iter().any(|(p, _, _)| p == name)
            || M4_PROPS.iter().any(|(p, _)| p == name)
            || FOLIAGE.iter().any(|(p, _)| p == name)
            || lib[name].contains("\"texgraph\"");
        assert!(known, "recipe {name} has no budget test");
    }
}

#[test]
fn budgets_validity_and_lods() {
    let (style, lib) = load();
    for (name, m, min, max) in all(&style, &lib) {
        let n0 = m.lods[0].triangle_count();
        assert!(n0 >= min && n0 <= max, "{name}: {n0} triangles, budget {min}..={max}");
        assert!((2..=3).contains(&m.lods.len()), "{name}: {} LODs", m.lods.len());
        assert_eq!(m.lods.len(), m.lod_ratios.len());
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|e| panic!("{name} LOD{i}: {e}"));
        }
        let counts: Vec<usize> = m.lods.iter().map(|l| l.triangle_count()).collect();
        // Every LOD saves at least 10% over the one before (no useless duplicates).
        assert!(counts.windows(2).all(|w| (w[1] as f32) <= 0.9 * w[0] as f32), "{name}: LODs {counts:?} must shrink");
        assert!(m.lods.len() >= 2, "{name}: no LOD at all ({:?})", m.notes);
        // Fidelity: every LOD keeps the silhouette's extent, every material (no part vanished)
        // and the solid volume (no inverted or collapsed parts).
        let l0 = &m.lods[0];
        let b0 = l0.bounds();
        let ext = b0.size()[0].max(b0.size()[1]).max(b0.size()[2]);
        let v0 = l0.signed_volume();
        for (i, l) in m.lods.iter().enumerate().skip(1) {
            let b = l.bounds();
            for k in 0..3 {
                assert!((b.min[k] - b0.min[k]).abs() <= 0.03 * ext && (b.max[k] - b0.max[k]).abs() <= 0.03 * ext, "{name} LOD{i}: bounds {b:?} vs {b0:?}");
            }
            let mats = |m: &specula_model::MeshData| m.parts.iter().map(|p| p.material.clone()).collect::<Vec<_>>();
            assert_eq!(mats(l), mats(l0), "{name} LOD{i}: a material vanished");
            let v = l.signed_volume();
            assert!(v >= 0.6 * v0 && v <= 1.4 * v0, "{name} LOD{i}: volume {v:.3} vs {v0:.3}");
        }
        println!("{name:<20} {counts:?}  volume {v0:.3}");
    }
}

#[test]
fn proportions_follow_the_style_bible() {
    let (style, lib) = load();
    let size = |m: &Model| m.bounds.size();
    let near = |got: f32, want: f32, tol: f32, what: &str| assert!((got - want).abs() <= tol, "{what}: {got:.3} m, want {want} ± {tol}");
    // Warding stone tier I: 1.0 x 1.0 x 2.4 m body (plinth a little wider); tier III ~3.2 m.
    let w1 = model(&style, &lib, "warding_stone", Some(1.0));
    near(size(&w1)[1], 2.4, 0.02, "warding stone I height");
    let w3 = model(&style, &lib, "warding_stone", Some(3.0));
    near(size(&w3)[1], 3.2, 0.1, "warding stone III height with ring");
    // Sky obelisk: 0.8 x 0.8 x 4 m.
    let o = model(&style, &lib, "sky_obelisk", Some(1.0));
    near(size(&o)[1], 4.0, 0.1, "obelisk height");
    // Tiers read from the silhouette: each tier is at least as tall and has more parts/triangles.
    for s in STONES {
        let ms: Vec<Model> = (1..=3).map(|t| model(&style, &lib, s, Some(t as f64))).collect();
        assert!(ms[0].lods[0].triangle_count() < ms[1].lods[0].triangle_count(), "{s}: tier II adds detail");
        assert!(ms[1].lods[0].triangle_count() < ms[2].lods[0].triangle_count(), "{s}: tier III adds detail");
        if s != "sky_obelisk" {
            // The obelisk is already 4 m: its ring circles the needle instead of floating above.
            assert!(size(&ms[2])[1] > size(&ms[1])[1] + 0.2, "{s}: the tier III ring raises the silhouette");
        }
        assert!(ms.iter().all(|m| m.materials.iter().any(|(n, _)| n == "rune_glow")), "{s}: runes glow at every tier");
    }
    // Wall: 2 m long, 0.6 m deep, 0.9 m high (knee to waist).
    let wall = size(&model(&style, &lib, "wall_segment", None));
    near(wall[0], 2.0, 0.1, "wall length");
    near(wall[2], 0.6, 0.08, "wall depth");
    near(wall[1], 0.9, 0.06, "wall height");
    // Tombstone slab 0.5 x 0.15 x 0.8 on a low footing.
    let tomb = size(&model(&style, &lib, "tombstone", None));
    near(tomb[1], 0.85, 0.05, "tombstone height");
    // F3: graveyards hold thousands of tombstones, so the far level must be a real one (the
    // coarse rebuild: clustering can't reduce the small bevelled cross).
    let t = model(&style, &lib, "tombstone", None);
    let far = t.lods.last().unwrap().triangle_count();
    assert!(t.lods.len() == 3 && far * 4 <= t.lods[0].triangle_count(), "tombstone LODs {:?}", t.lods.iter().map(|l| l.triangle_count()).collect::<Vec<_>>());
    // Enemies: shambler / runner / wraith tops at 1.7 / 1.8 / 2.2 m; boss about 8 m.
    for (e, h) in ENEMIES {
        let m = model(&style, &lib, e, None);
        near(m.bounds.max[1], h, 0.12, &format!("{e} height"));
        assert!(m.materials.iter().any(|(n, _)| n == "grave_glow"), "{e}: grave-green eyes");
        assert!(!m.materials.iter().any(|(n, _)| n == "rune_glow"), "{e}: no player cyan on the enemy side");
    }
    let shambler = size(&model(&style, &lib, "shambler", None));
    let runner = size(&model(&style, &lib, "skeleton_runner", None));
    assert!(shambler[0] > 2.0 * runner[0], "shambler is wide, the runner thin");
    near(model(&style, &lib, "bone_colossus", None).bounds.max[1], 8.0, 0.5, "boss height");
    // Slab chunk: cliffs about 15 m, flat top.
    let slab = model(&style, &lib, "slab_cliff", None);
    near(size(&slab)[1], 15.0, 0.01, "cliff height");
    let top: Vec<_> = slab.lods[0].positions.iter().filter(|p| p[1] > 14.99).collect();
    assert!(top.len() > 10, "flat top face at 15 m");
}

#[test]
fn builds_are_bit_identical_pinned() {
    // One hash over every asset's LODs and collider. If it changes, the assets changed: check
    // that was intended (recipe edit or algorithm change), then update the pin.
    let (style, lib) = load();
    let mut h = StableHasher::new();
    for (name, m, _, _) in all(&style, &lib) {
        h.write_str(&name);
        h.write_u64(m.hash);
    }
    let again: Vec<u64> = all(&style, &lib).iter().map(|(_, m, _, _)| m.hash).collect();
    let first: Vec<u64> = all(&style, &lib).iter().map(|(_, m, _, _)| m.hash).collect();
    assert_eq!(again, first, "two builds in one process differ");
    assert_eq!(format!("{:016x}", h.finish()), PINNED, "Sepulcra asset hash changed");
}

// (Moved on 2026-12-12: Wave 3A upgraded `lod.rs` from grid clustering to Garland-Heckbert QEM
// edge-collapse simplification + thin-axis bounds guard; LOD1/LOD2 changed intentionally.)
// (And on 2026-12-17: the simplifier refuses a collapse that would leave two triangles back to
// back (commit 865a0f2f, reviewed 2026-12-17). Of these assets only the wraith and the
// bone_colossus moved, each by its far levels, where without the guard pillows had formed:
// wraith 418, 208, 118 triangles (114 without, 2 back-to-back pairs at LOD 2); bone_colossus
// 1804, 902, 570 (564 without; 1 pair at LOD 1, 3 at LOD 2). With the guard off the pin before
// holds. Seven assets of maps 2 and 3, which no hash pins, changed the same way, every one of
// them where a pillow had formed: frost_crystal 80, 60 (58 without), magma_vent 462, 230, 114
// (count kept, 3 pairs gone), frost_stalker 628, 314, 274 (268 without), glacial_wyvern 466,
// 250 (246), frost_titan 1424, 712, 494 (492), ember_wyvern 498, 278 (276), obsidian_colossus
// 1552, 776, 484 (482).)
const PINNED: &str = "3046a4dc241f2d90";

/// Every enemy (and the fire) is rigged: each LOD carries skinning data, the rig stays within
/// the crowd joint budget, and every bone moves some vertices.
#[test]
fn creatures_are_rigged() {
    let (style, lib) = load();
    for name in ["shambler", "skeleton_runner", "wraith", "bone_colossus", "brazier_fire"] {
        let m = model(&style, &lib, name, None);
        let rig = m.rig.as_ref().unwrap_or_else(|| panic!("{name} has no rig"));
        rig.validate().unwrap();
        assert!(rig.len() <= 24, "{name}: {} bones", rig.len());
        for (i, l) in m.lods.iter().enumerate() {
            assert!(l.is_skinned(), "{name} LOD{i} is not skinned");
            assert!(l.joints.iter().flatten().all(|j| (*j as usize) < rig.len()));
        }
        let l0 = &m.lods[0];
        for (b, bone) in rig.bones.iter().enumerate().skip(1) {
            let used = l0.joints.iter().zip(&l0.weights).any(|(j, w)| (0..4).any(|k| w[k] > 0 && j[k] as usize == b));
            assert!(used, "{name}: bone {} binds no vertices", bone.name);
        }
    }
    // The cairn includes the fire but has no rig: unskinned.
    assert!(!model(&style, &lib, "brazier_cairn", Some(1.0)).lods[0].is_skinned());
}

/// STYLE.md "bevel everything": every box and extruded/lofted outline in stones, walls and
/// graveyard pieces is chamfered by at least 4% of its smallest dimension. Exempt: glowing rune
/// strokes (light, not stone) and thin wrought iron.
#[test]
fn bevel_everything() {
    use specula_core::Json;
    let (_, lib) = load();
    let num = |j: &Json| j.as_f64();
    for (name, text) in &lib {
        let json = Json::parse(text).unwrap();
        let category = json.get("category").and_then(|c| c.as_str()).unwrap_or("");
        if !["stone", "wall", "graveyard", "component", "prop"].contains(&category) {
            continue;
        }
        for part in json.get("parts").and_then(|p| p.as_array()).unwrap() {
            let material = part.get("material").and_then(|m| m.as_str()).unwrap_or("");
            let Some(shape) = part.get("shape") else { continue };
            if ["rune_glow", "iron"].contains(&material) {
                continue;
            }
            let pname = part.get("name").and_then(|n| n.as_str()).unwrap();
            match shape.get("op").and_then(|o| o.as_str()).unwrap() {
                "box" => {
                    let size: Vec<Option<f64>> = shape.get("size").unwrap().as_array().unwrap().iter().map(num).collect();
                    let bevel = shape.get("bevel").and_then(num).unwrap_or(0.0);
                    assert!(bevel > 0.0, "{name}.{pname}: unbevelled box");
                    if size.iter().all(|s| s.is_some()) {
                        let min = size.iter().map(|s| s.unwrap()).fold(f64::MAX, f64::min);
                        assert!(bevel >= 0.04 * min - 1e-9, "{name}.{pname}: bevel {bevel} < 4% of {min}");
                    }
                }
                "extrude" | "loft" => {
                    let outline_bevel = shape.get("outline").and_then(|o| o.get("bevel")).and_then(num).unwrap_or(0.0);
                    let corner = shape.get("corner_bevel").and_then(num).unwrap_or(0.0);
                    let rim = shape.get("bevel").and_then(num).unwrap_or(0.0);
                    assert!(outline_bevel > 0.0 || corner > 0.0 || rim > 0.0, "{name}.{pname}: unbevelled outline");
                }
                "cylinder" => assert!(shape.get("bevel").and_then(num).unwrap_or(0.0) > 0.0, "{name}.{pname}: unbevelled cylinder"),
                _ => {} // round shapes (torus, sphere, lathe, sweep) have no hard edges
            }
        }
    }
}

/// Hue in degrees and chroma (0..1) of an sRGB colour.
fn hue_chroma(c: [f32; 3]) -> (f32, f32) {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == c[0] {
        60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if mx == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    (h, d)
}

/// STYLE.md: neutrals stay below ~25% saturation (measured as chroma, which treats dark and
/// light colours fairly); saturation belongs to the three families.
#[test]
fn neutrals_stay_desaturated() {
    let (style, _) = load();
    let families = ["rune_", "grave_", "fire_"];
    for (name, c) in &style.palette {
        if families.iter().any(|f| name.starts_with(f)) {
            continue;
        }
        let (_, chroma) = hue_chroma([c[0], c[1], c[2]]);
        // "About 25%": STYLE.md's own moss_light #6d8a4a sits at 0.251.
        assert!(chroma <= 0.26, "neutral {name} has chroma {chroma:.3}");
    }
}

/// STYLE.md: never green on the player side. No player stone uses grave green or has a vertex
/// colour in the green hue band with real chroma.
#[test]
fn no_grave_green_on_player_stones() {
    let (style, lib) = load();
    for s in STONES.iter().chain(MAP23_STONES.iter()).chain(MAP4_STONES.iter()) {
        for t in 1..=3 {
            let m = model(&style, &lib, s, Some(t as f64));
            assert!(!m.materials.iter().any(|(n, _)| n == "grave_glow"), "{s} {t}");
            for c in &m.lods[0].colors {
                let (h, chroma) = hue_chroma([c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]);
                assert!(!((70.0..150.0).contains(&h) && chroma > 0.2), "{s} {t}: green vertex colour {c:?}");
            }
        }
    }
}

/// Procedural tier 2-4 assets (booleans, SDF, generators, texture graphs): name, a parameter
/// value if any, and the STYLE.md-style triangle budget.
/// (recipe, a parameter, triangle budget).
type Asset = (&'static str, Option<(&'static str, f64)>, usize);

const PROCGEN: [Asset; 8] = [
    ("headstone_carved", Some(("variant", 1.0)), 900),
    ("headstone_carved", Some(("variant", 2.0)), 900),
    ("headstone_carved", Some(("variant", 3.0)), 900),
    ("crypt", None, 2500),
    ("ruined_wall", None, 4000),
    ("grave_rock", None, 1600),
    ("graveyard_plot", None, 30000),
    ("graveyard_ground", None, 12000),
];

fn procgen_models(style: &Style, lib: &BTreeMap<String, String>) -> Vec<(String, Model, usize)> {
    PROCGEN
        .iter()
        .map(|(name, p, max)| {
            let vals: Vec<(&str, f64)> = p.iter().copied().collect();
            let t = std::time::Instant::now();
            let m = build(&lib[*name], &BuildParams { values: &vals, library: Some(lib), ..BuildParams::new(style) }).unwrap_or_else(|e| panic!("{name} {p:?}: {e}"));
            println!("{name:<18} {p:?}: {:?} triangles, {} texture sets, {:.1} ms", m.lods.iter().map(|l| l.triangle_count()).collect::<Vec<_>>(), m.extras.textures.len(), t.elapsed().as_secs_f64() * 1000.0);
            (format!("{name} {p:?}"), m, *max)
        })
        .collect()
}

#[test]
fn procgen_assets_build_in_budget_and_pinned() {
    let (style, lib) = load();
    let models = procgen_models(&style, &lib);
    let mut h = StableHasher::new();
    for (name, m, max) in &models {
        let n0 = m.lods[0].triangle_count();
        assert!(n0 <= *max, "{name}: {n0} triangles, budget {max}");
        assert!(m.lods.len() >= 2, "{name}: no LOD ({:?})", m.notes);
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|e| panic!("{name} LOD{i}: {e}"));
        }
        // Every boolean's bevel went through (a failed one leaves the whole shape sharp).
        let report = m.report().to_string();
        assert!(!report.contains("bevel_failed"), "{name}: {report}");
        h.write_str(name);
        h.write_u64(m.hash);
    }
    // The crypt dresses its walls with the baked crypt stone and keeps the iGPU budget.
    let crypt = &models[3].1;
    assert_eq!(crypt.extras.textures.len(), 1);
    assert!(crypt.extras.textures[0].1.gpu_bytes() <= 1 << 20);
    // The plot's ground is a terrain the engine can collide with and walk on.
    let plot = &models[6].1;
    let t = plot.extras.terrain.as_ref().expect("terrain");
    assert!(t.walkable_cells(30.0).iter().filter(|w| **w).count() * 2 > t.walkable_cells(90.0).len());
    let again: Vec<u64> = procgen_models(&style, &lib).iter().map(|(_, m, _)| m.hash).collect();
    assert_eq!(again, models.iter().map(|(_, m, _)| m.hash).collect::<Vec<_>>(), "two builds differ");
    assert_eq!(format!("{:016x}", h.finish()), PROCGEN_PINNED, "procgen asset hash changed");
}

// (Moved on 2026-11-19: a distance-field node's `rotate` turned its field the opposite way to
// its bounds, and is mended. The recipes that turn such nodes had their angles converted so
// that each looks as it did; their grids follow the right bounds now, so their meshes differ
// by a few triangles: `grave_rock` 720 to 716, `ruined_wall` 3,658 to 3,666, sizes within a
// millimetre.)
// (And on 2026-11-20: the sculpt mesher gives each sheet through a cell a vertex of its own, so
// that no edge is shared by four triangles. `grave_rock`'s sculpt had one such edge: its mesh
// keeps its 716 triangles, ten of them new or moved, and is now a closed surface; the graveyard
// plot, which places it, moves with it. Nothing else here changed.)
// (And on 2026-12-05, the mend of turned faces (DISTANCE_FIELDS.md 7.11): a sculpt's vertex whose
// QEF answer lies outside its cell is held in it another way and some quads split the other
// way, so `grave_rock` and `ruined_wall` (and the plot, which places the rock) move; no mesh's
// triangle count changed and each is still closed. With the mend switched off the hash before
// it holds.)
// (And on 2026-12-12: Wave 3A upgraded `lod.rs` from grid clustering to Garland-Heckbert QEM
// edge-collapse simplification + thin-axis bounds guard; LOD1/LOD2 changed intentionally.)
const PROCGEN_PINNED: &str = "bf055dcc457b78c4";

/// Foliage (M5): alpha-cutout cards swaying in the wind, with their budgets. A tuft is three
/// upright quads (review R1: 4 mm boxes were 12 triangles a card, both broad faces shaded).
const FOLIAGE: [(&str, usize); 2] = [("grass_tuft", 6), ("grass_patch", 6 * 14)];

/// Triangles a grass tuft may cost (three crossed quads).
const TUFT_TRIANGLES: usize = 6;

/// Review R1 (major 2): Sepulcra's grass patch costs at most a tuft's quads per tuft at every
/// density its recipe allows (12 tufts in the game: sepulcra-app grass.rs TUFTS), so 72 patches
/// stay a few thousand triangles on the iGPU.
#[test]
fn grass_patches_cost_six_triangles_a_tuft() {
    let (style, lib) = load();
    for tufts in [1.0, 12.0, 40.0] {
        let vals = [("tufts", tufts)];
        let m = build(&lib["grass_patch"], &BuildParams { values: &vals, library: Some(&lib), ..BuildParams::new(&style) }).unwrap();
        let n0 = m.lods[0].triangle_count();
        assert!(n0 > 0 && n0 <= TUFT_TRIANGLES * tufts as usize, "{tufts} tufts: {n0} triangles");
        for l in &m.lods {
            assert!(l.triangle_count() <= n0);
        }
    }
}

#[test]
fn foliage_is_cut_out_swaying_and_in_budget() {
    let (style, lib) = load();
    for (name, max) in FOLIAGE {
        let m = build(&lib[name], &BuildParams { library: Some(&lib), ..BuildParams::new(&style) }).unwrap_or_else(|e| panic!("{name}: {e}"));
        let n0 = m.lods[0].triangle_count();
        assert!(n0 <= max && n0 > 0, "{name}: {n0} triangles, budget {max}");
        m.lods[0].validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        let w = m.wind.unwrap_or_else(|| panic!("{name} sways"));
        assert!(w.amount > 0.0 && w.height > 0.1, "{name}: {w:?}");
        assert_eq!(m.extras.textures.len(), 1, "{name}: one blade texture set");
        let set = &m.extras.textures[0].1;
        assert_eq!(set.alpha_cutoff, 0.5, "{name}: alpha-tested blades");
        // A card of blades: most texels cut, a good share solid.
        let solid = set.base_color.chunks(4).filter(|p| p[3] >= 128).count() as f64 / (set.base_color.len() / 4) as f64;
        assert!((0.15..0.6).contains(&solid), "{name}: {solid} of the card is blade");
        assert!(m.bounds.min[1] >= -0.05 && m.bounds.min[1] <= 0.01, "{name} stands on the ground: {:?}", m.bounds);
    }
}

/// The M4 exit set: map 1's 33 graveyard props (scripts/m4_exit.py), with their style.toml
/// budgets (graveyard 600, prop 1500, building 1500).
const M4_PROPS: [(&str, usize); 33] = [
    ("grave_cross_iron", 600), ("grave_marker_wood", 600), ("headstone_broken", 600), ("grave_mound", 600), ("headstone_skull", 600),
    ("fence_iron_corner", 600), ("fence_iron_broken", 600), ("urn_funeral", 600), ("urn_toppled", 600), ("candle_cluster", 600),
    ("bone_pile", 600), ("ribcage_buried", 600), ("coffin_closed", 600), ("gravedigger_tools", 600), ("wreath_stand", 600),
    ("chest_tomb", 1500), ("grave_obelisk", 1500), ("gate_iron", 1500), ("candle_shrine", 1500), ("lantern_post", 1500),
    ("lantern_dead", 1500), ("brazier_tripod", 1500), ("coffin_open", 1500), ("crypt_door", 1500), ("column_broken", 1500),
    ("pediment_fallen", 1500), ("statue_mourner", 1500), ("statue_angel", 1500), ("wheelbarrow", 1500), ("grave_bell", 1500),
    ("rune_obelisk", 1500), ("stone_bench", 1500), ("mausoleum_domed", 1500),
];

/// Every M4 exit prop at every value of its small integer parameters builds valid LODs within
/// its budget, stands on the ground, and builds bit-identically (pinned).
#[test]
fn m4_exit_props_build_in_budget_and_pinned() {
    let (style, lib) = load();
    let mut h = StableHasher::new();
    for (name, max) in M4_PROPS {
        let text = &lib[name];
        let json = specula_core::Json::parse(text).unwrap();
        let ints: Vec<(String, f64, f64)> = json
            .get("params")
            .and_then(|p| p.as_object())
            .map(|o| o.iter().filter(|(_, d)| d.get("integer").and_then(|b| b.as_bool()) == Some(true)).map(|(k, d)| (k.clone(), d.get("min").and_then(|v| v.as_f64()).unwrap(), d.get("max").and_then(|v| v.as_f64()).unwrap())).collect())
            .unwrap_or_default();
        let mut variants: Vec<Vec<(&str, f64)>> = vec![vec![]];
        if let Some((k, lo, hi)) = ints.first() {
            variants = (*lo as i64..=*hi as i64).map(|v| vec![(k.as_str(), v as f64)]).collect();
        }
        for vals in variants {
            let m = build(text, &BuildParams { values: &vals, library: Some(&lib), ..BuildParams::new(&style) }).unwrap_or_else(|e| panic!("{name} {vals:?}: {e}"));
            let n0 = m.lods[0].triangle_count();
            assert!(n0 <= max, "{name} {vals:?}: {n0} triangles, budget {max}");
            assert!(m.lods.len() >= 2, "{name}: no LOD ({:?})", m.notes);
            for (i, l) in m.lods.iter().enumerate() {
                l.validate().unwrap_or_else(|e| panic!("{name} {vals:?} LOD{i}: {e}"));
            }
            let b = m.lods[0].bounds();
            assert!(b.min[1] > -0.31 && b.min[1] < 0.06, "{name} {vals:?}: lowest point {} m (stands on the ground)", b.min[1]);
            assert!(!m.report().to_string().contains("bevel_failed"), "{name}: a boolean's bevel failed");
            h.write_str(name);
            h.write_u64(m.hash);
        }
    }
    assert_eq!(format!("{:016x}", h.finish()), M4_PINNED, "M4 exit prop hash changed");
}

// (Moved on 2026-11-19 with `PROCGEN_PINNED`, for the same mend: of the 33 props only those
// with a turned distance-field node changed, by a few triangles.)
// (And again that day, at the owner's word: `pediment_fallen`'s three rubble blocks are written
// out one by one, two of them lowered to rest in the ground; nothing else of the 33 changed.)
// (And on 2026-11-20, with `PROCGEN_PINNED`: the two statues' sculpts had edges four triangles
// shared (the angel 3, the mourner 2) and are now closed surfaces, each sheet through a cell on
// a vertex of its own: the angel 976 to 984 triangles (38 new or moved), the mourner 1,124 (23
// new or moved). Nothing else of the 33 changed.)
// (And on 2026-12-05, with `PROCGEN_PINNED`, for the mend of turned faces: the two statues' sculpts
// move, keeping their triangle counts (984 and 1,124) and closed. With the mend switched off the
// hash before it holds.)
// (And on 2026-12-12: Wave 3A upgraded `lod.rs` from grid clustering to Garland-Heckbert QEM
// edge-collapse simplification + thin-axis bounds guard; LOD1/LOD2 changed intentionally.)
// (And on 2026-12-17: the simplifier refuses a collapse that would leave two triangles back to
// back (commit 865a0f2f, reviewed 2026-12-17). Of the props only gate_iron moved: 924, 462, 374
// triangles (372 without the guard, with 1 back-to-back pair at LOD 2). With the guard off the
// pin before holds. Seven unpinned assets of maps 2 and 3 changed too; they are listed at
// `PINNED`.)
const M4_PINNED: &str = "8d92408e5959a83b";

/// Map 2 & Map 3 biome recipes (12 stones × 3 tiers, 2 walls, 6 props, 9 rigged mobs) build
/// deterministically within triangle budgets, produce valid LODs, obey player/enemy colour
/// separation, and carry valid crowd-budgeted skeletal rigs for every mob.
#[test]
fn map23_assets_build_in_budget_and_rigged() {
    let (style, lib) = load();
    for s in MAP23_STONES {
        for t in 1..=3 {
            let max = if t == 3 { 3000 } else { 1500 };
            let m = model(&style, &lib, s, Some(t as f64));
            let again = model(&style, &lib, s, Some(t as f64));
            assert_eq!(m.hash, again.hash, "{s} tier {t}: build is not deterministic");
            let n0 = m.lods[0].triangle_count();
            assert!(n0 > 0 && n0 <= max, "{s} tier {t}: {n0} triangles, budget <= {max}");
            assert!(m.lods.len() >= 2, "{s} tier {t}: needs LODs");
            for (i, l) in m.lods.iter().enumerate() {
                l.validate().unwrap_or_else(|e| panic!("{s} tier {t} LOD{i}: {e}"));
            }
            assert!(!m.materials.iter().any(|(n, _)| n == "grave_glow"), "{s} tier {t}: no enemy grave_glow on player stone");
            assert!(!m.report().to_string().contains("bevel_failed"), "{s} tier {t}: bevel_failed");
        }
    }
    for w in MAP23_WALLS {
        let m = model(&style, &lib, w, None);
        let n0 = m.lods[0].triangle_count();
        assert!(n0 > 0 && n0 <= 1000, "{w}: {n0} triangles, budget <= 1000");
        assert!(m.lods.len() >= 2, "{w}: needs LODs");
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|e| panic!("{w} LOD{i}: {e}"));
        }
    }
    for (p, max) in MAP23_PROPS {
        let m = model(&style, &lib, p, None);
        let n0 = m.lods[0].triangle_count();
        assert!(n0 > 0 && n0 <= max, "{p}: {n0} triangles, budget <= {max}");
        assert!(m.lods.len() >= 2, "{p}: needs LODs");
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|e| panic!("{p} LOD{i}: {e}"));
        }
        let b = m.lods[0].bounds();
        assert!(b.min[1] > -0.35 && b.min[1] < 0.1, "{p}: lowest point {} m (stands on ground)", b.min[1]);
        assert!(!m.report().to_string().contains("bevel_failed"), "{p}: bevel_failed");
    }
    for (e, min, max) in MAP23_ENEMIES {
        let m = model(&style, &lib, e, None);
        let again = model(&style, &lib, e, None);
        assert_eq!(m.hash, again.hash, "{e}: build is not deterministic");
        let n0 = m.lods[0].triangle_count();
        assert!(n0 >= min && n0 <= max, "{e}: {n0} triangles, budget {min}..={max}");
        assert!(m.lods.len() >= 2, "{e}: needs LODs");
        assert!(!m.materials.iter().any(|(n, _)| n == "rune_glow"), "{e}: no player rune_glow on enemy");
        let rig = m.rig.as_ref().unwrap_or_else(|| panic!("{e} has no rig"));
        rig.validate().unwrap();
        assert!(rig.len() <= 24, "{e}: {} bones exceeds crowd budget", rig.len());
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|err| panic!("{e} LOD{i}: {err}"));
            assert!(l.is_skinned(), "{e} LOD{i} is not skinned");
            assert!(l.joints.iter().flatten().all(|j| (*j as usize) < rig.len()));
        }
        let l0 = &m.lods[0];
        for (b, bone) in rig.bones.iter().enumerate().skip(1) {
            let used = l0.joints.iter().zip(&l0.weights).any(|(j, w)| (0..4).any(|k| w[k] > 0 && j[k] as usize == b));
            assert!(used, "{e}: bone {} binds no vertices", bone.name);
        }
    }
}

/// Map 4 (The Sunken Ossuary) assets build deterministically within triangle budgets, produce
/// valid LODs, obey player/enemy colour separation, and carry valid skeletal rigs + Wave B extras.
#[test]
fn map4_assets_build_in_budget_and_rigged() {
    let (style, lib) = load();
    for s in MAP4_STONES {
        for t in 1..=3 {
            let max = if t == 3 { 3000 } else { 1500 };
            let m = model(&style, &lib, s, Some(t as f64));
            let again = model(&style, &lib, s, Some(t as f64));
            assert_eq!(m.hash, again.hash, "{s} tier {t}: build is not deterministic");
            let n0 = m.lods[0].triangle_count();
            assert!(n0 > 0 && n0 <= max, "{s} tier {t}: {n0} triangles, budget <= {max}");
            assert!(m.lods.len() >= 2, "{s} tier {t}: needs LODs");
            for (i, l) in m.lods.iter().enumerate() {
                l.validate().unwrap_or_else(|e| panic!("{s} tier {t} LOD{i}: {e}"));
            }
            assert!(!m.materials.iter().any(|(n, _)| n == "grave_glow"), "{s} tier {t}: no enemy grave_glow on player stone");
            assert!(!m.report().to_string().contains("bevel_failed"), "{s} tier {t}: bevel_failed");
        }
    }
    for w in MAP4_WALLS {
        let m = model(&style, &lib, w, None);
        let n0 = m.lods[0].triangle_count();
        assert!(n0 > 0 && n0 <= 1000, "{w}: {n0} triangles, budget <= 1000");
        assert!(m.lods.len() >= 2, "{w}: needs LODs");
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|e| panic!("{w} LOD{i}: {e}"));
        }
    }
    for (p, max) in MAP4_PROPS {
        let m = model(&style, &lib, p, None);
        let n0 = m.lods[0].triangle_count();
        assert!(n0 > 0 && n0 <= max, "{p}: {n0} triangles, budget <= {max}");
        assert!(m.lods.len() >= 2, "{p}: needs LODs");
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|e| panic!("{p} LOD{i}: {e}"));
        }
        assert!(!m.report().to_string().contains("bevel_failed"), "{p}: bevel_failed");
    }
    for (e, min, max) in MAP4_ENEMIES {
        let m = model(&style, &lib, e, None);
        let again = model(&style, &lib, e, None);
        assert_eq!(m.hash, again.hash, "{e}: build is not deterministic");
        let n0 = m.lods[0].triangle_count();
        assert!(n0 >= min && n0 <= max, "{e}: {n0} triangles, budget {min}..={max}");
        assert!(m.lods.len() >= 2, "{e}: needs LODs");
        assert!(!m.materials.iter().any(|(n, _)| n == "rune_glow"), "{e}: no player rune_glow on enemy");
        let rig = m.rig.as_ref().unwrap_or_else(|| panic!("{e} has no rig"));
        rig.validate().unwrap();
        for (i, l) in m.lods.iter().enumerate() {
            l.validate().unwrap_or_else(|err| panic!("{e} LOD{i}: {err}"));
            assert!(l.is_skinned(), "{e} LOD{i} is not skinned");
            assert!(l.joints.iter().flatten().all(|j| (*j as usize) < rig.len()));
        }
    }
}

/// Fitted 64×64 orthographic silhouette rasterizer matching `specula-studio`'s `THUMB_ANGLES`
/// (`(0, 8)`, `(90, 8)`, `(35, 20)`): verifies `oathbreaker_sentinel` reads distinctly from
/// `dread_cavalier` (mean IoU < 0.85).
#[test]
fn oathbreaker_sentinel_silhouette_is_distinct_from_dread_cavalier() {
    let (style, lib) = load();
    let sentinel = model(&style, &lib, "oathbreaker_sentinel", None);
    let cavalier = model(&style, &lib, "dread_cavalier", None);

    fn rasterize_fitted_mask(m: &Model, az_deg: f32, el_deg: f32, side: usize) -> Vec<bool> {
        let az = az_deg.to_radians();
        let el = el_deg.to_radians();
        // Camera forward direction from origin toward camera = (sin az cos el, sin el, cos az cos el).
        let fwd = [az.sin() * el.cos(), el.sin(), az.cos() * el.cos()];
        let up_w = [0.0f32, 1.0, 0.0];
        let right = {
            let c = [up_w[1] * fwd[2] - up_w[2] * fwd[1], up_w[2] * fwd[0] - up_w[0] * fwd[2], up_w[0] * fwd[1] - up_w[1] * fwd[0]];
            let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-6);
            [c[0] / l, c[1] / l, c[2] / l]
        };
        let up = [fwd[1] * right[2] - fwd[2] * right[1], fwd[2] * right[0] - fwd[0] * right[2], fwd[0] * right[1] - fwd[1] * right[0]];

        let mesh = &m.lods[0];
        let proj: Vec<[f32; 2]> = mesh
            .positions
            .iter()
            .map(|p| {
                let x = p[0] * right[0] + p[1] * right[1] + p[2] * right[2];
                let y = p[0] * up[0] + p[1] * up[1] + p[2] * up[2];
                [x, y]
            })
            .collect();
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in &proj {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
        let bw = (max_x - min_x).max(1e-5);
        let bh = (max_y - min_y).max(1e-5);
        let scale = (side as f32) / bw.max(bh);
        let ox = 0.5 * (side as f32 - bw * scale);
        // Bottom-aligned horizontally-centered fitted mask (matching `Mask::fitted`).
        let to_px = |p: [f32; 2]| -> [f32; 2] { [ox + (p[0] - min_x) * scale, (side as f32) - (p[1] - min_y) * scale] };
        let mut mask = vec![false; side * side];
        let edge = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]);
        for tri in mesh.indices.as_chunks::<3>().0 {
            let p0 = to_px(proj[tri[0] as usize]);
            let p1 = to_px(proj[tri[1] as usize]);
            let p2 = to_px(proj[tri[2] as usize]);
            let x0 = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as usize;
            let x1 = p0[0].max(p1[0]).max(p2[0]).ceil().min((side - 1) as f32) as usize;
            let y0 = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as usize;
            let y1 = p0[1].max(p1[1]).max(p2[1]).ceil().min((side - 1) as f32) as usize;
            let area = edge(p0, p1, p2);
            if area.abs() < 1e-6 {
                continue;
            }
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let pt = [px as f32 + 0.5, py as f32 + 0.5];
                    let w0 = edge(p1, p2, pt);
                    let w1 = edge(p2, p0, pt);
                    let w2 = edge(p0, p1, pt);
                    let inside = if area > 0.0 {
                        w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4
                    } else {
                        w0 <= 1e-4 && w1 <= 1e-4 && w2 <= 1e-4
                    };
                    if inside {
                        mask[py * side + px] = true;
                    }
                }
            }
        }
        mask
    }

    let angles = [(0.0f32, 8.0f32), (90.0, 8.0), (35.0, 20.0)];
    let mut ious = Vec::with_capacity(angles.len());
    for (az, el) in angles {
        let ma = rasterize_fitted_mask(&sentinel, az, el, 64);
        let mb = rasterize_fitted_mask(&cavalier, az, el, 64);
        let area_a = ma.iter().filter(|b| **b).count();
        let area_b = mb.iter().filter(|b| **b).count();
        assert!(area_a > 100 && area_b > 100, "degenerate silhouette at ({az}, {el}): {area_a}, {area_b}");
        let inter = ma.iter().zip(&mb).filter(|(a, b)| **a && **b).count();
        let union = ma.iter().zip(&mb).filter(|(a, b)| **a || **b).count();
        ious.push(inter as f32 / union.max(1) as f32);
    }
    let mean_iou = ious.iter().sum::<f32>() / ious.len() as f32;
    assert!(
        mean_iou < 0.78,
        "oathbreaker_sentinel vs dread_cavalier silhouette mean IoU too high: {mean_iou:.4} (per-angle: {ious:?}, target < 0.78 / style limit 0.85)"
    );
}

/// Every Map 4 character/creature rig built with `adapter_is_discrete: true` (full 512 px PBR
/// atlases) must fit within its `games/sepulcra/assets/style.toml` `max_texture_kb` ceiling.
#[test]
fn map4_rigs_fit_style_toml_texture_budgets_on_discrete_gpu() {
    let (style, lib) = load();
    let toml_text = std::fs::read_to_string(root().join("style.toml")).unwrap();
    let lookup_budget = |name: &str| -> f64 {
        let mut cur_name: Option<String> = None;
        let mut default_kb = 256.0f64;
        let mut found: Option<f64> = None;
        for line in toml_text.lines() {
            let t = line.trim();
            if t == "[[budget]]" {
                cur_name = None;
            } else if let Some(rest) = t.strip_prefix("name = ") {
                cur_name = Some(rest.trim_matches('"').to_string());
            } else if let Some(rest) = t.strip_prefix("max_texture_kb = ") {
                let v: f64 = rest.trim().parse().unwrap();
                if cur_name.as_deref() == Some(name) {
                    found = Some(v);
                } else if cur_name.is_none() {
                    default_kb = v;
                }
            }
        }
        found.unwrap_or(default_kb)
    };

    for (name, _, _) in MAP4_ENEMIES {
        let text = &lib[name];
        let mut params = BuildParams::new(&style);
        params.library = Some(&lib);
        params.adapter_is_discrete = true;
        let m = build(text, &params).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut bytes: u64 = 0;
        for (_, ts) in &m.extras.textures {
            let map_bytes = u64::from(ts.size) * u64::from(ts.size) * 4 * 4 / 3;
            let maps = u64::from(!ts.base_color.is_empty())
                + u64::from(ts.normal.is_some())
                + u64::from(!ts.metallic_roughness.is_empty())
                + u64::from(ts.emissive.is_some());
            bytes += map_bytes * maps;
        }
        let kb = bytes as f64 / 1024.0;
        let limit = lookup_budget(name);
        assert!(
            kb <= limit,
            "{name} discrete-GPU texture_kb = {kb:.1} KiB exceeds style.toml max_texture_kb = {limit:.1} KiB ({} texture sets)",
            m.extras.textures.len()
        );
    }
}

/// Every Sepulcra recipe bound to a Character DNA lock (`games/sepulcra/assets/characters/<id>.dna.json`)
/// must keep its built `AnatomyFacts` (stature, build_factor, traits, overrides) within the DNA's
/// `tolerances.ratio_abs`, so `style_check` passes 100% of Sepulcra subjects.
#[test]
fn oathbreaker_sentinel_matches_its_character_dna_lock() {
    let (style, lib) = load();
    let text = &lib["oathbreaker_sentinel"];
    let m = build(text, &BuildParams { library: Some(&lib), ..BuildParams::new(&style) })
        .expect("oathbreaker_sentinel builds");
    let anatomy = m.extras.anatomy.as_ref().expect("oathbreaker_sentinel emits AnatomyFacts");
    let dna_text = std::fs::read_to_string(root().join("characters/oathbreaker.dna.json"))
        .expect("oathbreaker.dna.json exists");
    let dna = specula_core::Json::parse(&dna_text).expect("oathbreaker.dna.json parses");
    let locked = dna.get("locked").expect("locked object");
    let tol = dna
        .get("tolerances")
        .and_then(|t| t.get("ratio_abs"))
        .and_then(specula_core::Json::as_f64)
        .unwrap_or(0.02);

    let locked_stature = locked.get("stature_m").and_then(specula_core::Json::as_f64).unwrap();
    let actual_stature = f64::from(anatomy.stature_m.expect("stature_m"));
    let stature_drift = (actual_stature - locked_stature).abs() / locked_stature;
    assert!(
        stature_drift <= tol + 1e-9,
        "oathbreaker_sentinel stature_m={actual_stature:.6} vs dna locked={locked_stature:.6} (rel_drift={stature_drift:.6} > tol={tol:.6})"
    );
    if let Some(locked_bf) = locked.get("build_factor").and_then(specula_core::Json::as_f64) {
        let actual_bf = f64::from(anatomy.build_factor.expect("build_factor"));
        let bf_drift = (actual_bf - locked_bf).abs();
        assert!(
            bf_drift <= tol + 1e-9,
            "oathbreaker_sentinel build_factor={actual_bf:.6} vs dna locked={locked_bf:.6} (drift={bf_drift:.6} > tol={tol:.6})"
        );
    }
    if let Some(traits) = locked.get("traits").and_then(specula_core::Json::as_object) {
        for (k, v) in traits {
            let locked_v = v.as_f64().unwrap();
            let actual_v = f64::from(*anatomy.traits.get(k).unwrap_or(&0.0));
            assert!(
                (actual_v - locked_v).abs() <= tol + 1e-9,
                "oathbreaker_sentinel trait {k}={actual_v:.4} vs locked {locked_v:.4}"
            );
        }
        for (k, &actual_v) in &anatomy.traits {
            if k != "age" && !traits.iter().any(|(tk, _)| tk == k) {
                assert!(
                    f64::from(actual_v).abs() <= tol + 1e-9,
                    "oathbreaker_sentinel unlisted trait {k}={actual_v:.4} != 0"
                );
            }
        }
    }
}
