#![forbid(unsafe_code)]

//! Stage Q integration tests for the `quadruped` plan and all 18 verified species kinds:
//! - Canids & felids: `grey_wolf`, `red_fox`, `dog`, `house_cat`, `lion`, `tiger`, `leopard`
//! - Ungulates: `horse`, `deer`, `cattle`, `boar`, `pig`
//! - Large & small plantigrade/other: `bear`, `elephant`, `rabbit`, `rat`
//! - Sprawling reptiles: `crocodile`, `lizard`
//!
//! Verifies resolution, seed uniqueness, out-of-range refusals, watertight `0` open edges & `0`
//! turned faces across LOD0/LOD1/LOD2, analytic skinning, `specula-anim` motion checks
//! (`foot_sliding`, `ground_penetration`, `floating`, `loop_seam`, `footfalls`, `stride`) at
//! smallest, mean, and largest seeds, determinism, and env-gated (`SPECULA_P5_CAPTURES`) CPU PNG
//! contact-sheet captures for visual review.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use specula_anim::checks::{check_clip, MotionRules};
use specula_anim::{measure, skin_mesh, AnimSet, Animator, Playback, Skeleton};
use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::png::encode_rgba8_threads;
use specula_exemplaria::kind::Kind;
use specula_exemplaria::plan::resolve;
use specula_exemplaria::{expand, library, Resolved, Roles};
use specula_model::inversa::{self, Nested};
use specula_model::{build, BuildParams, MeshData, Style};

const ALL_SPECIES: &[&str] = &[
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
];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

/// Builds a species-faithful `Style` directly from the kind's own role hint colours.
fn style_for(r: &Resolved) -> Style {
    let col = |role: &str, fallback: &'static str| -> &str {
        r.kind.roles.get(role).map_or(fallback, String::as_str)
    };
    let coat = col("coat", "#7a6a58");
    let underside = col("underside", "#dcd4c4");
    let eye = col("eye", "#c89228");
    let claw = col("claw", "#2c2622");
    let text = format!(
        r##"{{
          "style": "quadruped_species",
          "materials": {{
            "coat": {{ "color": "{coat}", "roughness": 0.85 }},
            "underside": {{ "color": "{underside}", "roughness": 0.85 }},
            "eye": {{ "color": "{eye}", "roughness": 0.18 }},
            "claw": {{ "color": "{claw}", "roughness": 0.55 }}
          }},
          "roles": {{
            "coat": "coat",
            "underside": "underside",
            "eye": "eye",
            "claw": "claw"
          }}
        }}"##
    );
    Style::parse(&text).unwrap_or_else(|e| panic!("species style parse: {e}"))
}

/// Picks `(smallest_seed, mean=None, largest_seed)` across 64 deterministic candidate seeds.
fn size_extremes(r: &Resolved) -> [Option<u64>; 3] {
    let mut min_s = (f64::INFINITY, 1u64);
    let mut max_s = (f64::NEG_INFINITY, 1u64);
    for i in 1..=64u64 {
        let seed = i * 997 + 13;
        let h = r.draw(Some(seed)).size.value;
        if h < min_s.0 {
            min_s = (h, seed);
        }
        if h > max_s.0 {
            max_s = (h, seed);
        }
    }
    [Some(min_s.1), None, Some(max_s.1)]
}

#[test]
fn all_18_quadruped_kinds_resolve_vary_and_refuse_invalid() {
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing library kind '{name}'"));
        assert!(
            !entry.text.contains("Unverified") && !entry.text.contains("UNVERIFIABLE") && !entry.text.contains("PanTHERIA"),
            "{name}: must not cite unverified/unverifiable tables"
        );
        let resolved = entry.resolved().unwrap_or_else(|e| panic!("{name} failed resolve: {e}"));
        assert_eq!(resolved.plan.name(), "quadruped");

        // 32 seeds produce 32 unique specimens and repeat deterministically.
        let mut drawn_sigs = BTreeSet::new();
        for i in 0..32u64 {
            let seed = i * 7_919 + 1;
            let a = resolved.draw(Some(seed));
            let b = resolved.draw(Some(seed));
            assert_eq!(a, b, "{name} seed {seed}: draw not deterministic");
            let sig: Vec<u64> = std::iter::once(a.size.value.to_bits())
                .chain(a.numbers.iter().map(|n| n.value.to_bits()))
                .collect();
            assert!(drawn_sigs.insert(sig), "{name} seed {seed}: duplicate specimen draw");
        }
    }

    // Out-of-range and broken-relation refusals must fail cleanly by name.
    let too_tiny = r#"{ "kind": 1, "name": "tiny_q", "plan": "quadruped", "about": "bad", "size": { "withers_height": { "mean": 0.005, "sd": 0.001, "range": [0.003, 0.008], "unit": "m", "own": "test" } } }"#;
    let err_tiny = resolve(&Kind::parse(too_tiny).unwrap(), None).unwrap_err();
    assert_eq!(err_tiny.code, "outside_plan", "tiny quadruped: {err_tiny}");

    let too_huge = r#"{ "kind": 1, "name": "huge_q", "plan": "quadruped", "about": "bad", "size": { "withers_height": { "mean": 50.0, "sd": 2.0, "range": [40.0, 60.0], "unit": "m", "own": "test" } } }"#;
    let err_huge = resolve(&Kind::parse(too_huge).unwrap(), None).unwrap_err();
    assert_eq!(err_huge.code, "outside_plan", "huge quadruped: {err_huge}");

    let thick_legs = r#"{ "kind": 1, "name": "thick_q", "plan": "quadruped", "about": "bad", "size": { "withers_height": { "mean": 0.6, "sd": 0.02, "range": [0.55, 0.65], "unit": "m", "own": "test" } }, "numbers": { "chest_width": { "share": 0.25, "own": "test" }, "leg_girth": { "share": 0.30, "own": "test" } } }"#;
    let err_rel = resolve(&Kind::parse(thick_legs).unwrap(), None).unwrap_err();
    assert_eq!(err_rel.code, "outside_plan", "overlapping legs: {err_rel}");
    assert!(err_rel.message.contains("fore_legs_clear"), "expected relation name in: {err_rel}");

    let bad_posture = r#"{ "kind": 1, "name": "bad_opt", "plan": "quadruped", "about": "bad", "foot_posture": "hoofed_alien", "size": { "withers_height": { "mean": 0.6, "sd": 0.02, "range": [0.55, 0.65], "unit": "m", "own": "test" } } }"#;
    let err_opt = resolve(&Kind::parse(bad_posture).unwrap(), None).unwrap_err();
    assert_eq!(err_opt.code, "unknown_name", "unknown foot_posture: {err_opt}");
}

#[test]
fn all_18_quadrupeds_build_watertight_zero_turned_across_lods() {
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);

        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from())
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} expand: {e}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}\n{}", x.recipe));

            assert_eq!(model.open_edges, 0, "{name} seed {seed:?}: open edges");
            assert!(model.lods.len() >= 3, "{name} seed {seed:?}: expected 3 LODs, got {}", model.lods.len());
            let near = resolved.kind.levels["near"];
            assert!(
                model.lods[0].triangle_count() as u32 <= near,
                "{name} seed {seed:?}: {} tris exceeds near budget {near}",
                model.lods[0].triangle_count()
            );

            let low = f64::from(model.bounds.min[1]);
            if low.abs() >= 1e-3 {
                problems.push(format!("{name} seed {seed:?}: low={low:.5} m"));
            }

            let rig = model.rig.as_ref().unwrap_or_else(|| panic!("{name}: missing rig"));
            let bone_count = rig.bones.len();
            assert!(bone_count >= 21, "{name}: expected >= 21 bones, got {bone_count}");

            for (li, lod) in model.lods.iter().enumerate() {
                lod.validate().unwrap_or_else(|e| panic!("{name} LOD {li}: {e}"));
                assert_eq!(lod.open_edge_count(), 0, "{name} seed {seed:?} LOD {li}: open edges");
                assert!(lod.is_skinned(), "{name} seed {seed:?} LOD {li}: not skinned");
                let inv = inversa::by_winding(&lod.positions, &lod.indices, Nested::Unknown);
                if inv.count != 0 {
                    // Where they are, in withers heights (`y` up, `z` forward), so a failure names its place.
                    let h = x.specimen.size.value;
                    let at: Vec<String> = inv
                        .faces
                        .iter()
                        .take(4)
                        .map(|f| {
                            let i = 3 * f.triangle;
                            let part = lod.parts.iter().find(|p| i >= p.first_index && i < p.first_index + p.index_count).map_or("?", |p| p.material.as_str());
                            let t = &lod.indices[i as usize..i as usize + 3];
                            let c: Vec<String> = t.iter().map(|&k| { let p = lod.positions[k as usize]; format!("v{k}({:.4},{:.4},{:.4})", p[0] / h as f32, p[1] / h as f32, p[2] / h as f32) }).collect();
                            format!("({:.3}, {:.3}, {:.3}) {:.0} deg in {part} [{}]", f.centroid[0] / h, f.centroid[1] / h, f.centroid[2] / h, f.degrees, c.join(" "))
                        })
                        .collect();
                    problems.push(format!("{name} seed {seed:?} LOD {li}: {} turned faces at {}", inv.count, at.join(", ")));
                }
                for (vi, (j, w)) in lod.joints.iter().zip(&lod.weights).enumerate() {
                    let sum: u32 = w.iter().map(|&u| u32::from(u)).sum();
                    assert_eq!(sum, 255, "{name} LOD {li} v{vi}: weights {w:?} sum {sum}");
                    for (&b, &wt) in j.iter().zip(w) {
                        if wt > 0 {
                            assert!((b as usize) < bone_count, "{name} LOD {li} v{vi}: bone {b} >= {bone_count}");
                            assert_ne!(b, 0, "{name} LOD {li} v{vi}: dummy root weighted");
                        }
                    }
                }
            }

            let used_bones: BTreeSet<u8> = model.lods[0]
                .joints
                .iter()
                .zip(&model.lods[0].weights)
                .flat_map(|(j, w)| j.iter().zip(w).filter(|&(_, &wt)| wt > 0).map(|(&b, _)| b))
                .collect();
            assert!(used_bones.len() >= 15, "{name}: only {} bones weighted", used_bones.len());

            if seed.is_none() {
                let repeat = build(&x.recipe, &BuildParams::new(&style)).unwrap();
                assert_eq!(model.hash, repeat.hash, "{name}: build hash not deterministic");
            }
        }
    }
    assert!(problems.is_empty(), "quadruped build problems:\n  {}", problems.join("\n  "));
}

/// Every foot of every kind stands on the ground at its smallest, mean and largest seeds (rulings
/// 27 and 20 of FORM_MEND_FERA): its lowest point lies within the body plan's flat-press limit of
/// the ground, `0.007` of the plan's `overall` size. On a plan with a branch in the cranial frame
/// (every upright leg) `planum_data` presses a vertex less than that below the ground onto it, so
/// there a foot's lowest point is never under the ground at all: a vertex left under it is a limb
/// that really reaches under it. A foot is the mesh near its paw bone's tip, on its side.
#[test]
fn every_foot_of_every_kind_stands_on_the_ground() {
    let mut problems = Vec::new();
    let mut lines = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from()).unwrap();
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) }).unwrap();
            let rig = model.rig.as_ref().unwrap();
            let h = x.specimen.size.value as f32;
            let overall = overall_scale(&x.recipe).unwrap_or_else(|| panic!("{name}: the plan's overall scale"));
            let limit = 0.007 * overall as f32;
            let floor = if has_cranial_branch(&x.recipe) { 0.0 } else { -limit };
            let mesh = &model.lods[0];
            let mut row = format!("{name} {seed:?} from_mm {:.2} limit_mm {:.2}:", 1000.0 * floor, 1000.0 * limit);
            for foot in ["front_paw_l", "front_paw_r", "hind_paw_l", "hind_paw_r"] {
                let Some(b) = rig.bones.iter().find(|b| b.name == foot) else {
                    problems.push(format!("{name} {seed:?}: no bone {foot}"));
                    continue;
                };
                let t = b.tail;
                let low = mesh
                    .positions
                    .iter()
                    .filter(|p| p[0] * t[0] > 0.0 && (p[2] - t[2]).abs() < 0.15 * h && p[1] < 0.15 * h)
                    .map(|p| p[1])
                    .fold(f32::MAX, f32::min);
                row.push_str(&format!(" {foot} {:.2}", 1000.0 * low));
                if !(low >= floor && low <= limit) {
                    problems.push(format!(
                        "{name} seed {seed:?}: {foot} lowest {:.2} mm, outside {:.2}..{:.2}",
                        1000.0 * low,
                        1000.0 * floor,
                        1000.0 * limit
                    ));
                }
            }
            lines.push(row);
        }
    }
    println!("feet (lowest point of each, mm):\n  {}", lines.join("\n  "));
    assert!(problems.is_empty(), "feet off the ground:\n  {}", problems.join("\n  "));
}

/// The body plan's `overall` scale, as the recipe gives it to `planum_data`.
fn overall_scale(recipe: &str) -> Option<f64> {
    fn find(j: &specula_core::Json) -> Option<f64> {
        match j {
            specula_core::Json::Obj(pairs) => {
                if let Some(v) = j.get("scales").and_then(|s| s.get("overall")).and_then(specula_core::Json::as_f64) {
                    return Some(v);
                }
                pairs.iter().find_map(|(_, v)| find(v))
            }
            specula_core::Json::Arr(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    find(&specula_core::Json::parse(recipe).ok()?)
}

/// Whether the recipe's body plan has a branch in the cranial frame (`"frame": "cranial"`), which
/// is when `planum_data` presses a foot's sole onto the ground.
fn has_cranial_branch(recipe: &str) -> bool {
    fn find(j: &specula_core::Json) -> bool {
        match j {
            specula_core::Json::Obj(pairs) => {
                j.get("frame").and_then(specula_core::Json::as_str) == Some("cranial") || pairs.iter().any(|(_, v)| find(v))
            }
            specula_core::Json::Arr(a) => a.iter().any(find),
            _ => false,
        }
    }
    specula_core::Json::parse(recipe).is_ok_and(|j| find(&j))
}

/// Verifies that every built Stage Q quadruped specimen's actual rig bone lengths and per-segment
/// shares match its drawn `.kind.json` numbers (`fore_leg_length`, `hind_leg_length`,
/// `fore_upper_share`, `fore_lower_share`, `hind_upper_share`, `hind_lower_share`, `body_length`,
/// `neck_length`, `head_length`, `tail_length`) within <= 1.0% across smallest, mean, and largest
/// seeds, that `withers_built` matches the actual built dorsal shoulder mesh geometry (never
/// echoing `withers_height`), and that `grey_wolf` matches C1 §1.13a (Samuels 2013) within <= 1.0%.
#[test]
fn all_18_quadrupeds_match_drawn_bone_lengths_within_1_0_pct() {
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);

        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from())
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} expand: {e}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}"));
            let rig = model.rig.as_ref().expect("rig");
            let spec = &x.specimen;

            let bone = |bn: &str| {
                rig.bones
                    .iter()
                    .find(|b| b.name == bn)
                    .unwrap_or_else(|| panic!("{name}: missing bone '{bn}'"))
            };
            let blen = |bn: &str| -> f64 {
                let b = bone(bn);
                let dx = f64::from(b.tail[0] - b.head[0]);
                let dy = f64::from(b.tail[1] - b.head[1]);
                let dz = f64::from(b.tail[2] - b.head[2]);
                (dx * dx + dy * dy + dz * dz).sqrt()
            };
            let mut check = |metric: &str, got: f64, want: f64, tol: f64| {
                let err = (got - want).abs() / want.max(1e-9);
                if err > tol {
                    problems.push(format!(
                        "{name} seed {seed:?} {metric}: got {got:.5} vs drawn {want:.5} (err {:.2}% > {:.2}%)",
                        err * 100.0,
                        tol * 100.0
                    ));
                }
            };
            let norm_shares = |u: f64, l: f64| -> [f64; 3] {
                let d = (1.0 - u - l).max(0.08);
                let s = u + l + d;
                [u / s, l / s, d / s]
            };

            let fll = spec.get("fore_leg_length");
            let hll = spec.get("hind_leg_length");
            let f_sh = norm_shares(spec.get("fore_upper_share"), spec.get("fore_lower_share"));
            let h_sh = norm_shares(spec.get("hind_upper_share"), spec.get("hind_lower_share"));
            // A kind that stands by the standing rule has a shoulder blade (the lead's ruling 7) and
            // two bones below the wrist and the hock (ruling 15): the metapodial `meta` and the
            // digits `paw` (a toe-walker's toes, a hoofed kind's pastern and hoof).
            let mut odd: Vec<String> = Vec::new();
            let has = |bn: &str| rig.bones.iter().any(|b| b.name == bn);
            let hoofed = spec.option("foot_posture") == "unguligrade";
            let by_rule = hoofed || (spec.option("foot_posture") == "digitigrade" && spec.option("ear_style") != "long");
            let distal = |leg: &str, side: &str| {
                let meta = format!("{leg}_meta_{side}");
                blen(&format!("{leg}_paw_{side}")) + if has(&meta) { blen(&meta) } else { 0.0 }
            };
            for side in ["l", "r"] {
                let fu = blen(&format!("front_upper_{side}"));
                let fl = blen(&format!("front_lower_{side}"));
                let fp = distal("front", side);
                let fl_got = fu + fl + fp;
                let hu = blen(&format!("hind_upper_{side}"));
                let hl = blen(&format!("hind_lower_{side}"));
                let hp = distal("hind", side);
                let hl_got = hu + hl + hp;
                if by_rule {
                    check(&format!("front_blade_{side}"), blen(&format!("front_blade_{side}")), spec.get("blade_share") * fu, 0.010);
                } else if has(&format!("front_blade_{side}")) {
                    odd.push(format!("{name} seed {seed:?}: a blade on a kind with a rule of its own"));
                }
                if by_rule {
                    for (leg, n) in [("front", "fore_digit_length"), ("hind", "hind_digit_length")] {
                        if has(&format!("{leg}_meta_{side}")) {
                            check(&format!("{leg}_digits_{side}"), blen(&format!("{leg}_paw_{side}")), spec.get(n), 0.010);
                        } else {
                            odd.push(format!("{name} seed {seed:?}: no {leg}_meta_{side} on a kind that stands by the rule"));
                        }
                    }
                } else if has(&format!("front_meta_{side}")) || has(&format!("hind_meta_{side}")) {
                    odd.push(format!("{name} seed {seed:?}: a metapodial bone on a kind with a rule of its own"));
                }

                check(&format!("fore_leg_{side}"), fl_got, fll, 0.010);
                check(&format!("hind_leg_{side}"), hl_got, hll, 0.010);
                check(&format!("front_upper_{side}_share"), fu / fl_got, f_sh[0], 0.010);
                check(&format!("front_lower_{side}_share"), fl / fl_got, f_sh[1], 0.010);
                check(&format!("front_paw_{side}_share"), fp / fl_got, f_sh[2], 0.010);
                check(&format!("hind_upper_{side}_share"), hu / hl_got, h_sh[0], 0.010);
                check(&format!("hind_lower_{side}_share"), hl / hl_got, h_sh[1], 0.010);
                check(&format!("hind_paw_{side}_share"), hp / hl_got, h_sh[2], 0.010);
            }

            let bl = spec.get("body_length");
            let trunk_z = f64::from(bone("chest").tail[2] - bone("tail_base").head[2]);
            check("body_length", trunk_z, bl, 0.010);
            check("neck_length", blen("neck"), spec.get("neck_length"), 0.010);
            check("head_length", blen("head"), spec.get("head_length"), 0.010);
            check("tail_length", blen("tail_base") + blen("tail_tip"), spec.get("tail_length"), 0.010);

            // `withers_built` must come from actual built shoulder trunk geometry (never echo `withers_height`).
            let withers_fact = x
                .facts
                .iter()
                .find(|(k, _, _)| k == "withers_built")
                .map(|(_, v, _)| *v)
                .unwrap_or_else(|| panic!("{name}: missing withers_built fact"));
            let drawn_h = spec.size.value;
            check("withers_built_vs_drawn", withers_fact, drawn_h, 0.020);
            let z_row7 = 0.36 * bl;
            let mesh_withers = model.lods[0]
                .positions
                .iter()
                .filter(|v| v[0].abs() < 1e-3 && (f64::from(v[2]) - z_row7).abs() < 0.03 * bl)
                .map(|v| f64::from(v[1]))
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(mesh_withers.is_finite(), "{name} seed {seed:?}: no shoulder midline vertex found near z={z_row7:.4}");
            check("withers_built_vs_mesh", withers_fact, mesh_withers, 0.005);

            if name == "grey_wolf" && seed.is_none() {
                // FORM_MEND_FERA section 2: bones and withers from one population, Gatta et al. 2016
                // (C1 §1.2: H 193.5, R 187.6, F 208.5, T 211.0 mm over 629 mm withers); MC3 and MT3 by
                // Samuels 2013's ratios to H and F (C1 §1.13a); the metapodial bone adds the carpus
                // (tarsus), 0.025 (0.03) of the withers, and the digits are 0.08 (the text's 3.A and
                // 9.3 estimates; the lead's ruling 15).
                let wh = 629.0;
                let mc3 = 193.5 * 89.29 / 212.12;
                let mt3 = 208.5 * 98.57 / 229.54;
                let fore_paw = mc3 + (0.025 + 0.08) * wh;
                let hind_paw = mt3 + (0.03 + 0.08) * wh;
                let fu = blen("front_upper_l");
                let fl = blen("front_lower_l");
                let fp = blen("front_meta_l") + blen("front_paw_l");
                let hu = blen("hind_upper_l");
                let hl = blen("hind_lower_l");
                let hp = blen("hind_meta_l") + blen("hind_paw_l");
                check("wolf_metacarpal_bone_over_withers", blen("front_meta_l") / drawn_h, (mc3 + 0.025 * wh) / wh, 0.010);
                check("wolf_metatarsal_bone_over_withers", blen("hind_meta_l") / drawn_h, (mt3 + 0.03 * wh) / wh, 0.010);
                check("wolf_R/H_vs_C1_1_2", fl / fu, 187.6 / 193.5, 0.010);
                check("wolf_T/F_vs_C1_1_2", hl / hu, 211.0 / 208.5, 0.010);
                check("wolf_H_over_withers_vs_C1_1_2", fu / drawn_h, 193.5 / wh, 0.010);
                check("wolf_F_over_withers_vs_C1_1_2", hu / drawn_h, 208.5 / wh, 0.010);
                check("wolf_fore_paw_share", fp / (fu + fl + fp), fore_paw / (193.5 + 187.6 + fore_paw), 0.010);
                check("wolf_hind_paw_share", hp / (hu + hl + hp), hind_paw / (208.5 + 211.0 + hind_paw), 0.010);
                check("wolf_hind/fore", (hu + hl + hp) / (fu + fl + fp), (208.5 + 211.0 + hind_paw) / (193.5 + 187.6 + fore_paw), 0.010);
            }
            problems.append(&mut odd);
            if (withers_fact - drawn_h).abs() <= 1e-6 {
                problems.push(format!("{name} seed {seed:?}: withers_built ({withers_fact:.5}) echoes drawn withers_height ({drawn_h:.5})"));
            }
        }
    }
    assert!(problems.is_empty(), "quadruped bone-length fidelity problems ({}):\n  {}", problems.len(), problems.join("\n  "));
}

/// N7: Measured-anatomy regression checks comparing built rig bone shares and limb ratios
/// directly against filed primary skeleton data in `docs/research/library/` (`C1`, `C11`,
/// `R7-02`, `R7-2A`, `R7-5`) — NOT self-consistency against the kind's own drawn numbers.
#[test]
fn measured_anatomy_matches_filed_primary_skeletons() {
    let rig_lens = |name: &str| {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
        let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
        let rig = model.rig.as_ref().expect("rig");
        let blen = |bn: &str| -> f64 {
            let b = rig.bones.iter().find(|b| b.name == bn).unwrap_or_else(|| panic!("{name}: missing {bn}"));
            let dx = f64::from(b.tail[0] - b.head[0]);
            let dy = f64::from(b.tail[1] - b.head[1]);
            let dz = f64::from(b.tail[2] - b.head[2]);
            (dx * dx + dy * dy + dz * dz).sqrt()
        };
        // The distal share: the paw bone (the digits), and the metapodial above it on a kind that
        // stands by the standing rule (the lead's ruling 15).
        let distal = |leg: &str| {
            let meta = format!("{leg}_meta_l");
            blen(&format!("{leg}_paw_l")) + if rig.bones.iter().any(|b| b.name == meta) { blen(&meta) } else { 0.0 }
        };
        let fu = blen("front_upper_l");
        let fl = blen("front_lower_l");
        let fp = distal("front");
        let hu = blen("hind_upper_l");
        let hl = blen("hind_lower_l");
        let hp = distal("hind");
        (fu, fl, fp, hu, hl, hp, x, model)
    };
    let check_close = |who: &str, got: f64, want: f64, tol: f64| {
        let err = (got - want).abs() / want.max(1e-9);
        assert!(err <= tol, "{who}: built {got:.4} vs primary {want:.4} (err {:.2}% > {:.2}%)", err * 100.0, tol * 100.0);
    };
    // One bone's length in a built model (the digits, `*_paw_l`, apart from the metapodial).
    let len_of = |model: &specula_model::Model, n: &str| {
        let b = model.rig.as_ref().unwrap().bones.iter().find(|b| b.name == n).unwrap_or_else(|| panic!("missing {n}"));
        f64::from(dot3(sub3(b.tail, b.head), sub3(b.tail, b.head)).sqrt())
    };

    // 1. grey_wolf: one population (FORM_MEND_FERA section 2): Gatta et al. 2016 C1 §1.2 bones over
    //    the same wolves' 629 mm withers; MC3 and MT3 by Samuels 2013 C1 §1.13a ratios to H and F;
    //    the metapodial bone also holds the carpus (tarsus), 0.025 (0.03) of the withers, and the
    //    digits are 0.08 (the text's 3.A and 9.3 estimates; the lead's ruling 15).
    let (fu, fl, fp, hu, hl, hp, x_wolf, wolf) = rig_lens("grey_wolf");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    let wh = x_wolf.specimen.size.value;
    check_close("grey_wolf H / withers (C1 1.2)", fu / wh, 193.5 / 629.0, 0.015);
    check_close("grey_wolf R / withers (C1 1.2)", fl / wh, 187.6 / 629.0, 0.015);
    check_close("grey_wolf F / withers (C1 1.2)", hu / wh, 208.5 / 629.0, 0.015);
    check_close("grey_wolf T / withers (C1 1.2)", hl / wh, 211.0 / 629.0, 0.015);
    check_close("grey_wolf MC3 + carpus / withers", len_of(&wolf, "front_meta_l") / wh, 193.5 * 89.29 / 212.12 / 629.0 + 0.025, 0.015);
    check_close("grey_wolf MT3 + tarsus / withers", len_of(&wolf, "hind_meta_l") / wh, 208.5 * 98.57 / 229.54 / 629.0 + 0.03, 0.015);
    check_close("grey_wolf fore digits / withers (9.3 estimate)", len_of(&wolf, "front_paw_l") / wh, 0.08, 0.015);
    check_close("grey_wolf hind digits / withers (9.3 estimate)", len_of(&wolf, "hind_paw_l") / wh, 0.08, 0.015);
    assert!(ht > ft, "grey_wolf hind leg {ht:.4} not longer than fore {ft:.4}");

    // 2. lion: Day & Jayne 2007 C1 §1.4 throughout (the lead's rulings 10 and 15: lion, n=3,
    //    joint-centre segments as % of the limb: H 37.4, R 34.9, MC 15.0, phalanges 12.8; F 36.4,
    //    T 37.3, MT 16.7, phalanges 9.7; HLL/FLL 1.19; IGD/FLL 90/69), on a fore leg of 0.87.
    let (fu, fl, fp, hu, hl, hp, x_lion, lion) = rig_lens("lion");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    let lion_wh = x_lion.specimen.size.value;
    check_close("lion FLL / withers (5.A, ruling 10)", ft / lion_wh, 0.87, 0.015);
    check_close("lion H share (C1 1.4)", fu / ft, 0.374, 0.015);
    check_close("lion R share (C1 1.4)", fl / ft, 0.349, 0.015);
    check_close("lion MC share (C1 1.4)", len_of(&lion, "front_meta_l") / ft, 0.150, 0.015);
    check_close("lion fore phalanges share (C1 1.4)", len_of(&lion, "front_paw_l") / ft, 0.128, 0.015);
    check_close("lion F share (C1 1.4)", hu / ht, 0.364, 0.015);
    check_close("lion T share (C1 1.4)", hl / ht, 0.373, 0.015);
    check_close("lion MT share (C1 1.4)", len_of(&lion, "hind_meta_l") / ht, 0.167, 0.015);
    check_close("lion hind phalanges share (C1 1.4)", len_of(&lion, "hind_paw_l") / ht, 0.097, 0.015);
    check_close("lion HLL/FLL (C1 1.4)", ht / ft, 1.19, 0.015);
    let rig = lion.rig.as_ref().unwrap();
    let joint = |n: &str| rig.bones.iter().find(|b| b.name == n).unwrap().head;
    let (s, h) = (joint("front_upper_l"), joint("hind_upper_l"));
    let dv = sub3(s, h);
    let igd = f64::from(dot3(dv, dv).sqrt());
    check_close("lion IGD/FLL (C1 1.4)", igd / ft, 90.0 / 69.0, 0.030);

    // 3. tiger: Meachen-Samuels C1 §1.13b (n=11: H 307.3, R 262.9) for the humerus over the radius,
    //    and Day & Jayne 2007 C1 §1.4 for the rest (MC 16.0, phalanges 13.8 of 99.8 per cent;
    //    F 34.2, T 38.2, MT 17.3, phalanges 9.9 of 99.6; HLL/FLL 81/68; the lead's ruling 15).
    let (fu, fl, fp, hu, hl, hp, _, tiger) = rig_lens("tiger");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("tiger H/R (C1 1.13b)", fu / fl, 307.3 / 262.9, 0.015);
    check_close("tiger MC share (C1 1.4)", len_of(&tiger, "front_meta_l") / ft, 16.0 / 99.8, 0.02);
    check_close("tiger fore phalanges share (C1 1.4)", len_of(&tiger, "front_paw_l") / ft, 13.8 / 99.8, 0.015);
    check_close("tiger F share (C1 1.4)", hu / ht, 34.2 / 99.6, 0.015);
    check_close("tiger T share (C1 1.4)", hl / ht, 38.2 / 99.6, 0.015);
    check_close("tiger hind phalanges share (C1 1.4)", len_of(&tiger, "hind_paw_l") / ht, 9.9 / 99.6, 0.015);
    check_close("tiger HLL/FLL (C1 1.4)", ht / ft, 81.0 / 68.0, 0.015);

    // 4. leopard: Meachen-Samuels C1 §1.13b (n=11: H 217.7, R 184.6) for the humerus over the radius,
    //    and Day & Jayne 2007 C1 §1.4 for the rest (MC 16.0, phalanges 12.0; F 31.5, T 37.7, MT 19.4,
    //    phalanges 11.4, of 100 per cent; the lead's ruling 15).
    let (fu, fl, fp, hu, hl, hp, _, leopard) = rig_lens("leopard");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("leopard H/R (C1 1.13b)", fu / fl, 217.7 / 184.6, 0.015);
    check_close("leopard MC share (C1 1.4)", len_of(&leopard, "front_meta_l") / ft, 0.160, 0.02);
    check_close("leopard fore phalanges share (C1 1.4)", len_of(&leopard, "front_paw_l") / ft, 0.120, 0.015);
    check_close("leopard F share (C1 1.4)", hu / ht, 0.315, 0.015);
    check_close("leopard T share (C1 1.4)", hl / ht, 0.377, 0.015);
    check_close("leopard MT share (C1 1.4)", len_of(&leopard, "hind_meta_l") / ht, 0.194, 0.02);
    check_close("leopard hind phalanges share (C1 1.4)", len_of(&leopard, "hind_paw_l") / ht, 0.114, 0.015);

    // 5. bear: Samuels et al. 2013 C1 §1.13a (Ursus arctos: H 330.65, R 277.55, MC3 76.76; F 386.06, T 290.40, MT3 77.29).
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("bear");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("bear H share (C1 1.13a)", fu / ft, 330.65 / 684.96, 0.015);
    check_close("bear R share (C1 1.13a)", fl / ft, 277.55 / 684.96, 0.015);
    check_close("bear MC3 share (C1 1.13a)", fp / ft, 76.76 / 684.96, 0.015);
    check_close("bear F share (C1 1.13a)", hu / ht, 386.06 / 753.75, 0.015);
    check_close("bear T share (C1 1.13a)", hl / ht, 290.40 / 753.75, 0.015);
    check_close("bear MT3 share (C1 1.13a)", hp / ht, 77.29 / 753.75, 0.015);

    // 6. house_cat: Day & Jayne 2007 Table 3 C1 §1.3 (Felis catus: H 36.8, R 34.2, MC 14.6,
    //    phalanges 14.1 of 99.7 per cent; F 34.7, T 32.4, MT 22.1, phalanges 10.5 of 99.7; the lead's
    //    ruling 15: the metapodial and the digits apart).
    let (fu, fl, fp, hu, hl, hp, _, cat) = rig_lens("house_cat");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("house_cat H share (C1 1.3)", fu / ft, 36.8 / 99.7, 0.015);
    check_close("house_cat R share (C1 1.3)", fl / ft, 34.2 / 99.7, 0.015);
    check_close("house_cat MC share (C1 1.3)", len_of(&cat, "front_meta_l") / ft, 14.6 / 99.7, 0.015);
    check_close("house_cat fore phalanges share (C1 1.3)", len_of(&cat, "front_paw_l") / ft, 14.1 / 99.7, 0.015);
    check_close("house_cat F share (C1 1.3)", hu / ht, 34.7 / 99.7, 0.015);
    check_close("house_cat T share (C1 1.3)", hl / ht, 32.4 / 99.7, 0.015);
    check_close("house_cat MT share (C1 1.3)", len_of(&cat, "hind_meta_l") / ht, 22.1 / 99.7, 0.015);
    check_close("house_cat hind phalanges share (C1 1.3)", len_of(&cat, "hind_paw_l") / ht, 10.5 / 99.7, 0.015);

    // 7. horse: shoulder joint (hip joint) to hoof by May 1985 bone over withers factors (C1 §1.5,
    //    Verified (secondary): humerus 4.624, radius 4.111, metacarpal 6.102, femur 3.501, tibia 3.947,
    //    metatarsal 5.239) plus pastern and hoof 0.166 of withers (FORM_MEND_FERA 4.A and 9.2 estimate);
    //    not Moller 2017's skin lengths, whose sum is not the plan's leg (section 2). With the fetlock
    //    a joint (the lead's ruling 8) the cannon (`*_meta_l`, ruling 15) alone is May's metacarpal
    //    (metatarsal) and the digits, pastern and hoof, the 0.166. And C11 thoracic width/depth
    //    aspect (< 1.0, laterally compressed cursorial equine ribcage).
    let (fu, fl, fp, hu, hl, hp, x_horse, horse) = rig_lens("horse");
    let wh = x_horse.specimen.size.value;
    let hrig = horse.rig.as_ref().unwrap();
    let hlen = |n: &str| {
        let b = hrig.bones.iter().find(|b| b.name == n).unwrap_or_else(|| panic!("horse: missing {n}"));
        f64::from(dot3(sub3(b.tail, b.head), sub3(b.tail, b.head)).sqrt())
    };
    check_close("horse humerus / withers (May 1985)", fu / wh, 1.0 / 4.624, 0.015);
    check_close("horse radius / withers (May 1985)", fl / wh, 1.0 / 4.111, 0.015);
    check_close("horse cannon + pastern + hoof / withers", fp / wh, 1.0 / 6.102 + 0.166, 0.015);
    check_close("horse fore cannon / withers (May 1985 metacarpal)", hlen("front_meta_l") / wh, 1.0 / 6.102, 0.015);
    check_close("horse fore pastern and hoof / withers (9.2 estimate)", hlen("front_paw_l") / wh, 0.166, 0.015);
    check_close("horse femur / withers (May 1985)", hu / wh, 1.0 / 3.501, 0.015);
    check_close("horse tibia / withers (May 1985)", hl / wh, 1.0 / 3.947, 0.015);
    check_close("horse hind cannon + pastern + hoof / withers", hp / wh, 1.0 / 5.239 + 0.166, 0.015);
    check_close("horse hind cannon / withers (May 1985 metatarsal)", hlen("hind_meta_l") / wh, 1.0 / 5.239, 0.015);
    check_close("horse hind pastern and hoof / withers (9.2 estimate)", hlen("hind_paw_l") / wh, 0.166, 0.015);
    // The blade: Moller 2017 scapula over humerus 34.88 / 30.85 (C1 §1.5; FORM_MEND_FERA 9.1).
    check_close("horse blade / humerus (C1 1.5)", hlen("front_blade_l") / fu, 34.88 / 30.85, 0.015);
    let horse_cw_cd = x_horse.specimen.get("chest_width") / x_horse.specimen.get("chest_depth");
    assert!((0.50..=0.75).contains(&horse_cw_cd), "horse thoracic W/D {horse_cw_cd:.3} outside C11 deep cursorial chest band");

    // 8. dog: Humphries et al. 2020 Table S5 Labrador (H 30.52, R 36.95, MC 11.42; F 35.47, T 33.56, MT 18.79)
    //    and Thuller et al. 2015 body/withers = 1.19 (R7-2A Q1). The metapodial bone is Humphries' MC
    //    (MT), which already holds the carpus (tarsus): none is added (FORM_MEND_FERA 9.3b, the lead's
    //    ruling 15); the digits are the wolf's 0.08 of the withers (ESTIMATE).
    let (fu, fl, fp, hu, hl, hp, x_dog, dog) = rig_lens("dog");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    let dog_wh = x_dog.specimen.size.value;
    check_close("dog H share (R7-5 X13)", fu / ft, 30.52 / 86.89, 0.015);
    check_close("dog R share (R7-5 X13)", fl / ft, 36.95 / 86.89, 0.015);
    check_close("dog F share (R7-5 X13)", hu / ht, 35.47 / 95.82, 0.015);
    check_close("dog T share (R7-5 X13)", hl / ht, 33.56 / 95.82, 0.015);
    check_close("dog H / withers (R7-5 X13)", fu / dog_wh, 0.3052, 0.015);
    check_close("dog metacarpal / withers (R7-5 X13)", len_of(&dog, "front_meta_l") / dog_wh, 0.1142, 0.015);
    check_close("dog metatarsal / withers (R7-5 X13)", len_of(&dog, "hind_meta_l") / dog_wh, 0.1879, 0.015);
    check_close("dog fore digits / withers (9.3 estimate)", len_of(&dog, "front_paw_l") / dog_wh, 0.08, 0.015);
    check_close("dog hind digits / withers (9.3 estimate)", len_of(&dog, "hind_paw_l") / dog_wh, 0.08, 0.015);
    check_close("dog body/withers (R7-2A Q1)", x_dog.specimen.get("body_length") / x_dog.specimen.size.value, 1.19, 0.020);

    // 9. rat: Prodinger et al. 2018 C1 §1.11 (Rattus norvegicus n=20: F 38.9, T 41.8) & Kilbourne 2013 HLL/FLL = 9.8/8.6.
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("rat");
    check_close("rat F/T (C1 1.11)", hu / hl, 38.9 / 41.8, 0.015);
    check_close("rat HLL/FLL (C1 1.11)", (hu + hl + hp) / (fu + fl + fp), 9.8 / 8.6, 0.015);
}

/// FORM_MEND_FERA's standing rule (sections 1, 3.A, 4.A; the lead's rulings 1, 8 and 15): at its
/// smallest, mean and largest a toe-walker (digitigrade, not the rabbit) stands with its forearm
/// vertical within 5 degrees, the metacarpal 10 to 20 degrees from the vertical, the metatarsal 0 to
/// 10, the digits 20 to 40 degrees to the ground (ruling 15), the fore toe 0.06 to 0.15 of the
/// withers height behind the shoulder joint (3.A's -0.10 to -0.15 for the wolf, 5.A's -0.06 to
/// -0.10 for the lion as corrected) and the hind toe 0.05 to 0.15 behind the hip joint; a hoofed
/// kind with its forearm within 4 degrees, its fore cannon within 6 (ruling 8: 4.A as corrected)
/// and its hind cannon within 3 of the vertical, the hind hoof 0.10 to 0.17 ahead of the hip joint
/// (ruling 8), each pastern 57 to 64 degrees to the ground (4.A, Morna; the other hoofed kinds as
/// the horse). The shoulder blade's rows and the fetlock's included angle are on the board only.
#[test]
fn toe_walkers_and_hoofed_kinds_stand_by_the_rule() {
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        let mean = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
        let rows: &[(&str, f32, f32)] = match (mean.specimen.option("foot_posture"), mean.specimen.option("ear_style")) {
            ("digitigrade", e) if e != "long" => &[
                ("forearm_lean", -5.0, 5.0),
                ("metacarpus_lean", 10.0, 20.0),
                ("metatarsus_lean", 0.0, 10.0),
                ("fore_toe_vs_shoulder_z", -0.15, -0.06),
                ("hind_toe_vs_hip_z", -0.15, -0.05),
                ("fore_digits_angle", 20.0, 40.0),
                ("hind_digits_angle", 20.0, 40.0),
            ],
            ("unguligrade", _) => &[
                ("forearm_lean", -4.0, 4.0),
                ("metacarpus_lean", -6.0, 6.0),
                ("metatarsus_lean", -3.0, 3.0),
                ("hind_toe_vs_hip_z", 0.10, 0.17),
                ("fore_digits_angle", 57.0, 64.0),
                ("hind_digits_angle", 57.0, 64.0),
            ],
            _ => continue,
        };
        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from()).unwrap();
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) }).unwrap();
            let ours = stand_measures(model.rig.as_ref().unwrap(), x.specimen.size.value as f32);
            for &(m, lo, hi) in rows {
                let v = ours.iter().find(|q| q.0 == m).unwrap().1;
                if !(lo - 1e-3..=hi + 1e-3).contains(&v) {
                    problems.push(format!("{name} seed {seed:?}: {m} {v:.3} outside {lo}..{hi}"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "the standing rule does not hold ({}):\n  {}", problems.len(), problems.join("\n  "));
}

/// The gait clips are written for the rest skeleton they move: each upright kind's gait that names
/// its hip height (the Froude stride's) names the rig's own hip joint above the ground, within 1%.
/// A clip written for another rest posture (the crouch before FORM_MEND_FERA) fails here.
#[test]
fn gait_clips_read_the_rest_skeletons_hip_height() {
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from()).unwrap();
            if x.specimen.option("foot_posture") == "sprawling" {
                continue;
            }
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) }).unwrap();
            let rig = model.rig.as_ref().unwrap();
            let bone = |n: &str| rig.bones.iter().find(|b| b.name == n).unwrap();
            let hip = f64::from(bone("hind_upper_l").head[1] - bone("hind_paw_l").tail[1]);
            let j = specula_core::Json::parse(x.anims.as_deref().unwrap()).unwrap();
            for c in j.get("clips").and_then(|c| c.as_array()).unwrap() {
                let cursorial = c.get("stride_law").and_then(|v| v.as_str()).is_none_or(|l| l == "cursorial");
                if let (Some(h), true) = (c.get("hip_height").and_then(|v| v.as_f64()), cursorial) {
                    if (h - hip).abs() > 0.01 * hip {
                        problems.push(format!("{name} seed {seed:?} clip {:?}: hip_height {h:.4} against the rig's {hip:.4}", c.get("name")));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "clips not written for their rest skeleton ({}):\n  {}", problems.len(), problems.join("\n  "));
}

/// N11: Verify C2 §3 non-cursorial running stride (`2.7 * Fr^0.28`) wires cleanly into `bear`
/// and `rat` running clips, and Hutchinson et al. 2006 African elephant stride (`2.0 * Fr^0.175`)
/// wires cleanly into `elephant`.
#[test]
fn non_cursorial_and_elephant_stride_laws_match_c2_in_quadrupeds() {
    for (name, clip_name, want_law, fr, walk) in [
        ("bear", "trot", "non_cursorial", 0.90f64, false),
        ("bear", "gallop", "non_cursorial", 2.20, false),
        ("rat", "trot", "non_cursorial", 0.80, false),
        ("elephant", "walk", "elephant", 0.14, true),
    ] {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
        let anims = x.anims.as_deref().expect("anims");
        let j = specula_core::Json::parse(anims).unwrap();
        let clip_j = j
            .get("clips")
            .and_then(|c| c.as_array())
            .unwrap()
            .iter()
            .find(|c| c.get("name").and_then(|n| n.as_str()) == Some(clip_name))
            .unwrap_or_else(|| panic!("{name}: missing clip '{clip_name}'"));
        assert_eq!(clip_j.get("stride_law").and_then(|v| v.as_str()), Some(want_law), "{name}.{clip_name}");
        let hip_h = clip_j
            .get("hip_height")
            .and_then(|v| v.as_f64())
            .or_else(|| x.facts.iter().find(|(k, _, _)| k == "hip_height").map(|(_, v, _)| *v))
            .unwrap();
        let law = match want_law {
            "elephant" => specula_exemplaria::gaits::StrideLaw::Elephant,
            _ => specula_exemplaria::gaits::StrideLaw::NonCursorial,
        };
        let want = specula_exemplaria::gaits::cycle_for(fr, hip_h, walk, law).stride;
        let got = clip_j.get("stride").and_then(|v| v.as_f64()).unwrap();
        let err = (got - want).abs() / want;
        assert!(err < 0.015, "{name}.{clip_name} stride {got:.4} vs C2 {want_law} {want:.4} (err {:.2}%)", err * 100.0);
    }
}

#[test]
fn all_18_quadrupeds_pass_motion_checks_at_smallest_mean_largest() {
    let rules = MotionRules::default();
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);

        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from())
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} expand: {e}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}"));
            let rig = model.rig.as_ref().expect("rig");
            let anims = x.anims.as_deref().expect("anims");
            let skel = Skeleton::from_rig(rig).unwrap_or_else(|e| panic!("{name} skeleton: {e}"));
            // Every kind's failure is listed, not only the first.
            let set = match AnimSet::load(anims, skel) {
                Ok(set) => set,
                Err(e) => {
                    problems.push(format!("{name} seed {seed:?} anims: {e}"));
                    continue;
                }
            };

            let mut checked_loco = 0usize;
            for (cid, clip) in set.clips() {
                let report = check_clip(&set, name, cid, &rules, Some(&model.lods[0]));
                for m in report.failures() {
                    problems.push(format!(
                        "{name} seed {seed:?} clip '{}': {}={:.4} (limit {:.4}, bone={:?}, at={:?}, detail={:?})",
                        clip.name, m.check, m.value, m.limit, m.bone, m.at_s, m.detail
                    ));
                }
                if matches!(clip.name.as_str(), "walk" | "trot" | "gallop") {
                    checked_loco += 1;
                    if !report.checks.iter().any(|m| m.check == "footfalls" && m.passed) {
                        problems.push(format!("{name} seed {seed:?} clip '{}': footfalls missing/failed (skipped: {:?})", clip.name, report.skipped));
                    }
                    if !report.checks.iter().any(|m| m.check == "stride" && m.passed) {
                        problems.push(format!("{name} seed {seed:?} clip '{}': stride missing/failed (skipped: {:?})", clip.name, report.skipped));
                    }
                }
            }
            assert!(checked_loco >= 1, "{name}: expected at least 1 locomotion clip");

            if seed.is_none() {
                let walk_id = set.id("walk").expect("walk clip");
                let h1 = measure::pose_hash(&set, walk_id, 0.01).unwrap();
                let set2 = AnimSet::load(anims, Skeleton::from_rig(rig).unwrap()).unwrap();
                let h2 = measure::pose_hash(&set2, set2.id("walk").unwrap(), 0.01).unwrap();
                assert_eq!(h1, h2, "{name}: walk pose_hash not deterministic");
            }
        }
    }
    assert!(problems.is_empty(), "quadruped motion problems ({}):\n  {}", problems.len(), problems.join("\n  "));
}

// =================================================================================================
// Deterministic CPU software rasterizer for visual contact-sheet verification (SPECULA_P5_CAPTURES)

struct Canvas {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, rgba: vec![235u8; w * h * 4] }
    }

    fn set_px(&mut self, x: usize, y: usize, c: [u8; 4]) {
        if x < self.w && y < self.h {
            let i = (y * self.w + x) * 4;
            self.rgba[i..i + 4].copy_from_slice(&c);
        }
    }

    fn blit_tile(&mut self, ox: usize, oy: usize, tw: usize, th: usize, tile: &[u8]) {
        for y in 0..th {
            let dst = ((oy + y) * self.w + ox) * 4;
            let src = y * tw * 4;
            self.rgba[dst..dst + tw * 4].copy_from_slice(&tile[src..src + tw * 4]);
        }
        // Crisp dark 1-px tile border.
        let b = [48, 52, 60, 255];
        for x in 0..tw {
            self.set_px(ox + x, oy, b);
            self.set_px(ox + x, oy + th - 1, b);
        }
        for y in 0..th {
            self.set_px(ox, oy + y, b);
            self.set_px(ox + tw - 1, oy + y, b);
        }
    }
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt();
    if l > 1e-8 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 1.0, 0.0] }
}

fn to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let g = dmath::pow(c, 1.0 / 2.2);
    (g * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Renders one `MeshData` from `(yaw_deg, pitch_deg)` into a `tw x th` RGBA8 tile with a soft
/// studio backdrop, y = 0 ground plane grid, drop shadow, smooth lighting, and a top-left label.
fn render_tile(mesh: &MeshData, tw: usize, th: usize, yaw_deg: f32, pitch_deg: f32, label: &str) -> Vec<u8> {
    let b = mesh.bounds();
    let cx = 0.5 * (b.min[0] + b.max[0]);
    let cy = 0.5 * (b.min[1] + b.max[1]);
    let cz = 0.5 * (b.min[2] + b.max[2]);
    let ex = b.max[0] - b.min[0];
    let ey = b.max[1] - b.min[1];
    let ez = b.max[2] - b.min[2];
    let radius = (0.5 * (ex * ex + ey * ey + ez * ez).sqrt()).max(0.05);

    let yaw = yaw_deg * (std::f32::consts::PI / 180.0);
    let pitch = pitch_deg * (std::f32::consts::PI / 180.0);
    let (sy, cyw) = dmath::sin_cos(yaw);
    let (sp, cp) = dmath::sin_cos(pitch);
    let dist = radius * 3.05;
    let target = [cx, cy.max(0.25 * ey), cz];
    let eye = [target[0] + dist * cp * sy, target[1] + dist * sp, target[2] + dist * cp * cyw];

    let fwd = norm3(sub3(target, eye));
    let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
    let up = cross3(right, fwd);
    let focal = 0.5 * (th as f32) / 0.34;

    let mut rgba = vec![0u8; tw * th * 4];
    let mut zbuf = vec![f32::INFINITY; tw * th];

    // Studio gradient + y = 0 ground plane with metric grid and soft elliptical drop shadow.
    let grid_step = if radius > 1.2 { 0.5 } else if radius > 0.35 { 0.25 } else { 0.1 };
    let shadow_rx = (0.55 * ex).max(0.18 * radius);
    let shadow_rz = (0.55 * ez).max(0.18 * radius);
    for py in 0..th {
        let t_bg = py as f32 / th as f32;
        let bg_r = (232.0 - 28.0 * t_bg) as u8;
        let bg_g = (236.0 - 28.0 * t_bg) as u8;
        let bg_b = (242.0 - 24.0 * t_bg) as u8;
        let ndc_y = (0.5 * th as f32 - (py as f32 + 0.5)) / focal;
        for px in 0..tw {
            let ndc_x = ((px as f32 + 0.5) - 0.5 * tw as f32) / focal;
            let ray = norm3([
                fwd[0] + right[0] * ndc_x + up[0] * ndc_y,
                fwd[1] + right[1] * ndc_x + up[1] * ndc_y,
                fwd[2] + right[2] * ndc_x + up[2] * ndc_y,
            ]);
            let mut col = [bg_r, bg_g, bg_b, 255];
            if ray[1] < -1e-4 && eye[1] > 0.0 {
                let t = -eye[1] / ray[1];
                if t > 0.0 && t < dist * 6.0 {
                    let gx = eye[0] + ray[0] * t;
                    let gz = eye[2] + ray[2] * t;
                    let d_orig = ((gx - cx) * (gx - cx) + (gz - cz) * (gz - cz)).sqrt();
                    if d_orig < radius * 4.5 {
                        let fade = (1.0 - d_orig / (radius * 4.5)).clamp(0.0, 1.0);
                        let sx = (gx - cx) / shadow_rx;
                        let sz = (gz - cz) / shadow_rz;
                        let sh = 1.0 - 0.32 * dmath::exp(-1.2 * (sx * sx + sz * sz));
                        let fx = (gx / grid_step - dmath::floor(gx / grid_step) - 0.5).abs();
                        let fz = (gz / grid_step - dmath::floor(gz / grid_step) - 0.5).abs();
                        let on_grid = fx > 0.47 || fz > 0.47;
                        let base = if on_grid { 174.0 } else { 202.0 } * sh;
                        let mix = |a: f32, b: u8| (a * fade + f32::from(b) * (1.0 - fade)) as u8;
                        col = [mix(base, bg_r), mix(base + 2.0, bg_g), mix(base + 5.0, bg_b), 255];
                        zbuf[py * tw + px] = t * dot3(ray, fwd);
                    }
                }
            }
            let idx = (py * tw + px) * 4;
            rgba[idx..idx + 4].copy_from_slice(&col);
        }
    }

    // Project vertices once.
    let mut proj = Vec::with_capacity(mesh.positions.len());
    for &p in &mesh.positions {
        let d = sub3(p, eye);
        let vx = dot3(d, right);
        let vy = dot3(d, up);
        let vz = dot3(d, fwd);
        if vz > 1e-4 {
            let sx = 0.5 * tw as f32 + focal * (vx / vz);
            let sy_px = 0.5 * th as f32 - focal * (vy / vz);
            proj.push((sx, sy_px, vz, true));
        } else {
            proj.push((0.0, 0.0, vz, false));
        }
    }

    let key_l = norm3([0.52, 0.74, 0.42]);
    let fill_l = norm3([-0.62, 0.35, -0.45]);
    let has_cols = mesh.colors.len() == mesh.positions.len();
    let has_norms = mesh.normals.len() == mesh.positions.len();

    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (p0, p1, p2) = (proj[i0], proj[i1], proj[i2]);
        if !p0.3 || !p1.3 || !p2.3 {
            continue;
        }
        let area = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
        if area.abs() < 1e-4 {
            continue;
        }
        let min_x = dmath::floor(p0.0.min(p1.0).min(p2.0)).max(0.0) as usize;
        let max_x = (dmath::ceil(p0.0.max(p1.0).max(p2.0)) as usize).min(tw.saturating_sub(1));
        let min_y = dmath::floor(p0.1.min(p1.1).min(p2.1)).max(0.0) as usize;
        let max_y = (dmath::ceil(p0.1.max(p1.1).max(p2.1)) as usize).min(th.saturating_sub(1));
        if min_x > max_x || min_y > max_y {
            continue;
        }

        let face_n = norm3(cross3(sub3(mesh.positions[i1], mesh.positions[i0]), sub3(mesh.positions[i2], mesh.positions[i0])));
        let n0 = if has_norms { mesh.normals[i0] } else { face_n };
        let n1 = if has_norms { mesh.normals[i1] } else { face_n };
        let n2 = if has_norms { mesh.normals[i2] } else { face_n };
        let c0 = if has_cols { mesh.colors[i0] } else { [180, 165, 145, 255] };
        let c1 = if has_cols { mesh.colors[i1] } else { [180, 165, 145, 255] };
        let c2 = if has_cols { mesh.colors[i2] } else { [180, 165, 145, 255] };

        let inv_a = 1.0 / area;
        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = ((p1.0 - fx) * (p2.1 - fy) - (p1.1 - fy) * (p2.0 - fx)) * inv_a;
                let w1 = ((p2.0 - fx) * (p0.1 - fy) - (p2.1 - fy) * (p0.0 - fx)) * inv_a;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * p0.2 + w1 * p1.2 + w2 * p2.2;
                let idx = py * tw + px;
                if z >= zbuf[idx] {
                    continue;
                }
                zbuf[idx] = z;

                let n = norm3([
                    w0 * n0[0] + w1 * n1[0] + w2 * n2[0],
                    w0 * n0[1] + w1 * n1[1] + w2 * n2[1],
                    w0 * n0[2] + w1 * n1[2] + w2 * n2[2],
                ]);
                let diff_k = dot3(n, key_l).max(0.0);
                let diff_f = dot3(n, fill_l).max(0.0);
                let hemi = 0.5 + 0.5 * n[1];
                let rim = (1.0 - dot3(n, sub3([0.0; 3], fwd)).abs()).clamp(0.0, 1.0);
                let rim2 = rim * rim * 0.14;
                let lr = 0.24 + 0.12 * hemi + 0.72 * diff_k + 0.20 * diff_f + rim2;
                let lg = 0.25 + 0.13 * hemi + 0.69 * diff_k + 0.23 * diff_f + rim2;
                let lb = 0.27 + 0.15 * hemi + 0.62 * diff_k + 0.28 * diff_f + rim2;

                let base = |ch: usize| {
                    let s = (w0 * f32::from(c0[ch]) + w1 * f32::from(c1[ch]) + w2 * f32::from(c2[ch])) / 255.0;
                    dmath::pow(s.clamp(0.0, 1.0), 2.2)
                };
                let o = idx * 4;
                rgba[o] = to_srgb_u8(base(0) * lr);
                rgba[o + 1] = to_srgb_u8(base(1) * lg);
                rgba[o + 2] = to_srgb_u8(base(2) * lb);
                rgba[o + 3] = 255;
            }
        }
    }

    draw_label(&mut rgba, tw, th, 8, 8, label);
    rgba
}

/// Tiny deterministic 3x5 uppercase pixel font for contact-sheet labels.
fn glyph_bits(ch: char) -> [u8; 5] {
    match ch {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b111, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b111, 0b001],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b010, 0b100, 0b111],
        '3' => [0b110, 0b001, 0b010, 0b001, 0b110],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b110, 0b001, 0b110],
        '6' => [0b011, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b110],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        '-' | '_' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

fn draw_label(rgba: &mut [u8], w: usize, h: usize, ox: usize, oy: usize, text: &str) {
    let scale = 2usize;
    let pad = 4usize;
    let bw = text.len() * 4 * scale + pad * 2;
    let bh = 5 * scale + pad * 2;
    for y in oy.saturating_sub(pad)..(oy + bh).min(h) {
        for x in ox.saturating_sub(pad)..(ox + bw).min(w) {
            let i = (y * w + x) * 4;
            rgba[i] = (u16::from(rgba[i]) * 2 / 5) as u8;
            rgba[i + 1] = (u16::from(rgba[i + 1]) * 2 / 5) as u8;
            rgba[i + 2] = (u16::from(rgba[i + 2]) * 2 / 5) as u8;
        }
    }
    for (ci, ch) in text.to_ascii_uppercase().chars().enumerate() {
        let bits = glyph_bits(ch);
        for (ry, &row) in bits.iter().enumerate() {
            for rx in 0..3 {
                if (row >> (2 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = ox + ci * 4 * scale + rx * scale + sx;
                            let py = oy + ry * scale + sy;
                            if px < w && py < h {
                                let i = (py * w + px) * 4;
                                rgba[i..i + 4].copy_from_slice(&[248, 248, 248, 255]);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn build_mean(name: &str) -> (specula_model::Model, AnimSet) {
    let entry = library::entry(name).unwrap();
    let resolved = entry.resolved().unwrap();
    let style = style_for(&resolved);
    let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
    let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
    let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
    let set = AnimSet::load(x.anims.as_deref().unwrap(), skel).unwrap();
    (model, set)
}

fn posed_mesh(model: &specula_model::Model, set: &AnimSet, clip_name: &str, frac_t: f32) -> MeshData {
    let cid = set.id(clip_name).unwrap_or_else(|| panic!("clip '{clip_name}'"));
    let dur = set.clip(cid).duration;
    let mut anim = Animator::new(set, cid);
    anim.seek(Playback { clip: cid, time: f64::from(dur * frac_t), rate: 1.0 }, None);
    anim.evaluate(set);
    let (mut model_xf, mut skin_xf) = (Vec::new(), Vec::new());
    anim.skin(set, &mut model_xf, &mut skin_xf);
    skin_mesh(&model.lods[0], &skin_xf)
}

fn write_species_sheet(out_path: &Path, species: &[&str]) {
    let tw = 420usize;
    let th = 300usize;
    let mut canvas = Canvas::new(tw * 3, th * species.len());
    for (row, &name) in species.iter().enumerate() {
        let (model, _) = build_mean(name);
        let mesh = &model.lods[0];
        let tag = name.replace('_', " ");
        let t0 = render_tile(mesh, tw, th, 48.0, 16.0, &format!("{tag} 3/4"));
        let t1 = render_tile(mesh, tw, th, 90.0, 6.0, &format!("{tag} SIDE"));
        let t2 = render_tile(mesh, tw, th, 16.0, 12.0, &format!("{tag} FRONT"));
        canvas.blit_tile(0, row * th, tw, th, &t0);
        canvas.blit_tile(tw, row * th, tw, th, &t1);
        canvas.blit_tile(tw * 2, row * th, tw, th, &t2);
    }
    let png = encode_rgba8_threads(canvas.w as u32, canvas.h as u32, &canvas.rgba, Level::Fastest, 1);
    std::fs::write(out_path, png).unwrap_or_else(|e| panic!("write {}: {e}", out_path.display()));
}

#[test]
fn render_quadruped_contact_sheets_when_requested() {
    let Ok(val) = std::env::var("SPECULA_P5_CAPTURES") else {
        return;
    };
    if val.trim().is_empty() {
        return;
    }
    let dir = PathBuf::from(val);
    std::fs::create_dir_all(&dir).unwrap();

    write_species_sheet(&dir.join("q_canids_felids.png"), &["grey_wolf", "red_fox", "dog", "house_cat", "lion"]);
    write_species_sheet(&dir.join("q_ungulates.png"), &["horse", "deer", "cattle", "boar"]);
    write_species_sheet(&dir.join("q_large_small.png"), &["bear", "elephant", "rabbit"]);

    // Sheet 4: Reptiles (3 views each) + 2 rows of live skinned gait poses (wolf gallop, horse
    // canter, elephant walk, crocodile sprawl walk, rabbit bound, bear walk).
    let tw = 420usize;
    let th = 300usize;
    let mut canvas = Canvas::new(tw * 3, th * 4);
    for (row, &name) in ["crocodile", "lizard"].iter().enumerate() {
        let (model, _) = build_mean(name);
        let mesh = &model.lods[0];
        let t0 = render_tile(mesh, tw, th, 48.0, 22.0, &format!("{name} 3/4"));
        let t1 = render_tile(mesh, tw, th, 90.0, 8.0, &format!("{name} SIDE"));
        let t2 = render_tile(mesh, tw, th, 16.0, 18.0, &format!("{name} FRONT"));
        canvas.blit_tile(0, row * th, tw, th, &t0);
        canvas.blit_tile(tw, row * th, tw, th, &t1);
        canvas.blit_tile(tw * 2, row * th, tw, th, &t2);
    }
    let poses: [(&str, &str, f32, f32, f32, &str); 6] = [
        ("grey_wolf", "gallop", 0.25, 68.0, 10.0, "WOLF GALLOP"),
        ("horse", "gallop", 0.30, 68.0, 10.0, "HORSE CANTER"),
        ("elephant", "walk", 0.25, 62.0, 12.0, "ELEPHANT WALK"),
        ("crocodile", "walk", 0.25, 58.0, 22.0, "CROC SPRAWL"),
        ("rabbit", "gallop", 0.28, 72.0, 12.0, "RABBIT BOUND"),
        ("deer", "trot", 0.25, 68.0, 10.0, "DEER TROT"),
    ];
    for (idx, &(species, clip, frac_t, yaw, pitch, label)) in poses.iter().enumerate() {
        let (model, set) = build_mean(species);
        let posed = posed_mesh(&model, &set, clip, frac_t);
        let tile = render_tile(&posed, tw, th, yaw, pitch, label);
        let row = 2 + idx / 3;
        let col = idx % 3;
        canvas.blit_tile(col * tw, row * th, tw, th, &tile);
    }
    let png = encode_rgba8_threads(canvas.w as u32, canvas.h as u32, &canvas.rgba, Level::Fastest, 1);
    std::fs::write(dir.join("q_reptiles_and_poses.png"), png).unwrap();
}

// =================================================================================================
// Clay views for the form mend (FORM_MEND 5): orthographic side, front, back, top and three-quarter
// views of the wolf, the horse and the lion in one clay colour, with a ground line and the skeleton
// drawn over a second side view, and the numbers of their silhouettes beside them. Env-gated
// (`SPECULA_FERA_CAPTURES=DIR`); skips silently when unset, like the contact sheets above.

/// Builds the mean specimen's body as clay: the recipe without its hair (`pilus`) parts.
fn build_clay(name: &str) -> (MeshData, specula_model::Rig, f64) {
    let entry = library::entry(name).unwrap();
    let resolved = entry.resolved().unwrap();
    let style = style_for(&resolved);
    let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
    let mut recipe = specula_core::Json::parse(&x.recipe).unwrap();
    if let specula_core::Json::Obj(pairs) = &mut recipe {
        for (k, v) in pairs.iter_mut() {
            if k == "parts" {
                if let specula_core::Json::Arr(parts) = v {
                    parts.retain(|p| {
                        let op = p.get("shape").and_then(|s| s.get("op")).and_then(specula_core::Json::as_str).unwrap_or("");
                        !op.contains("pilus")
                    });
                }
            }
        }
    }
    let model = build(&recipe.to_string(), &BuildParams::new(&style)).unwrap();
    let h = x.specimen.size.value;
    (model.lods[0].clone(), model.rig.clone().unwrap(), h)
}

struct OrthoView {
    label: &'static str,
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
    ground: bool,
    bones: bool,
}

fn ortho_views() -> Vec<OrthoView> {
    let mk = |label, fwd: [f32; 3], up_hint: [f32; 3], ground, bones| {
        let fwd = norm3(fwd);
        let right = norm3(cross3(fwd, up_hint));
        let up = cross3(right, fwd);
        OrthoView { label, right, up, fwd, ground, bones }
    };
    vec![
        mk("SIDE", [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], true, false),
        mk("FRONT", [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], true, false),
        mk("BACK", [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], true, false),
        mk("TOP", [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], false, false),
        mk("3/4", [0.64, -0.36, -0.68], [0.0, 1.0, 0.0], false, false),
        mk("SIDE BONES", [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], true, true),
    ]
}

/// One orthographic clay tile at `px_per_m`, the model's ground (`y = 0`) at a fixed row for every
/// view that has one, so the views of one animal share one scale.
#[allow(clippy::too_many_arguments)]
fn render_clay_ortho(
    mesh: &MeshData,
    rig: &specula_model::Rig,
    v: &OrthoView,
    tw: usize,
    th: usize,
    px_per_m: f32,
    label: &str,
    focus: Option<[f32; 3]>,
) -> Vec<u8> {
    let b = mesh.bounds();
    let c = focus.unwrap_or([0.5 * (b.min[0] + b.max[0]), 0.5 * (b.min[1] + b.max[1]), 0.5 * (b.min[2] + b.max[2])]);
    let mut c_s = [dot3(c, v.right), dot3(c, v.up)];
    let mut ground_row = th as f32 * 0.86;
    if v.ground && focus.is_none() {
        // Whole-body views: the ground (`y = 0`) at a fixed row.
        c_s[1] = (ground_row - 0.5 * th as f32) / px_per_m;
    } else {
        ground_row = 0.5 * th as f32 + c_s[1] * px_per_m;
    }
    let to_px = |p: [f32; 3]| -> (f32, f32, f32) {
        let sx = 0.5 * tw as f32 + (dot3(p, v.right) - c_s[0]) * px_per_m;
        let sy = 0.5 * th as f32 - (dot3(p, v.up) - c_s[1]) * px_per_m;
        (sx, sy, dot3(p, v.fwd))
    };
    let ground_row = if v.ground { ground_row } else { f32::INFINITY };
    let mut rgba = vec![0u8; tw * th * 4];
    for py in 0..th {
        let t = py as f32 / th as f32;
        let below = v.ground && py as f32 > ground_row;
        let g = if below { 196.0 - 10.0 * t } else { 226.0 - 16.0 * t } as u8;
        for px in 0..tw {
            let i = (py * tw + px) * 4;
            rgba[i..i + 4].copy_from_slice(&[g, g, g.saturating_add(4), 255]);
        }
    }
    if v.ground && ground_row > 0.0 && ground_row < th as f32 - 2.0 {
        let gy = ground_row as usize;
        for px in 0..tw {
            for dy in 0..2 {
                let i = ((gy + dy).min(th - 1) * tw + px) * 4;
                rgba[i..i + 4].copy_from_slice(&[70, 72, 78, 255]);
            }
        }
    }
    let mut zbuf = vec![f32::INFINITY; tw * th];
    let proj: Vec<(f32, f32, f32)> = mesh.positions.iter().map(|&p| to_px(p)).collect();
    // Key light from the viewer's upper left front, weak fill from the lower right.
    let toward = [-v.fwd[0], -v.fwd[1], -v.fwd[2]];
    let mix = |a: f32, bb: f32, cc: f32| {
        norm3([
            a * v.right[0] + bb * v.up[0] + cc * toward[0],
            a * v.right[1] + bb * v.up[1] + cc * toward[1],
            a * v.right[2] + bb * v.up[2] + cc * toward[2],
        ])
    };
    let key = mix(-0.45, 0.62, 0.64);
    let fill = mix(0.55, -0.20, 0.80);
    let clay = [0.62f32, 0.57, 0.50];
    let has_norms = mesh.normals.len() == mesh.positions.len();
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (p0, p1, p2) = (proj[i0], proj[i1], proj[i2]);
        let area = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
        if area.abs() < 1e-6 {
            continue;
        }
        let min_x = dmath::floor(p0.0.min(p1.0).min(p2.0)).max(0.0) as usize;
        let max_x = (dmath::ceil(p0.0.max(p1.0).max(p2.0)).max(0.0) as usize).min(tw - 1);
        let min_y = dmath::floor(p0.1.min(p1.1).min(p2.1)).max(0.0) as usize;
        let max_y = (dmath::ceil(p0.1.max(p1.1).max(p2.1)).max(0.0) as usize).min(th - 1);
        if min_x > max_x || min_y > max_y {
            continue;
        }
        let face_n = norm3(cross3(sub3(mesh.positions[i1], mesh.positions[i0]), sub3(mesh.positions[i2], mesh.positions[i0])));
        let (n0, n1, n2) = if has_norms { (mesh.normals[i0], mesh.normals[i1], mesh.normals[i2]) } else { (face_n, face_n, face_n) };
        let inv_a = 1.0 / area;
        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = ((p1.0 - fx) * (p2.1 - fy) - (p1.1 - fy) * (p2.0 - fx)) * inv_a;
                let w1 = ((p2.0 - fx) * (p0.1 - fy) - (p2.1 - fy) * (p0.0 - fx)) * inv_a;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * p0.2 + w1 * p1.2 + w2 * p2.2;
                let idx = py * tw + px;
                if z >= zbuf[idx] {
                    continue;
                }
                zbuf[idx] = z;
                let mut n = norm3([
                    w0 * n0[0] + w1 * n1[0] + w2 * n2[0],
                    w0 * n0[1] + w1 * n1[1] + w2 * n2[1],
                    w0 * n0[2] + w1 * n1[2] + w2 * n2[2],
                ]);
                if dot3(n, toward) < 0.0 {
                    n = [-n[0], -n[1], -n[2]];
                }
                let lk = dot3(n, key).max(0.0);
                let lf = dot3(n, fill).max(0.0);
                let hemi = 0.5 + 0.5 * dot3(n, v.up);
                let l = 0.10 + 0.08 * hemi + 0.95 * lk + 0.22 * lf;
                let o = idx * 4;
                rgba[o] = to_srgb_u8(clay[0] * l);
                rgba[o + 1] = to_srgb_u8(clay[1] * l);
                rgba[o + 2] = to_srgb_u8(clay[2] * l);
                rgba[o + 3] = 255;
            }
        }
    }
    if v.bones {
        let mut dot = |x: f32, y: f32, r: i32, col: [u8; 4]| {
            for dy in -r..=r {
                for dx in -r..=r {
                    let (px, py) = (x as i32 + dx, y as i32 + dy);
                    if px >= 0 && py >= 0 && (px as usize) < tw && (py as usize) < th && dx * dx + dy * dy <= r * r {
                        let i = (py as usize * tw + px as usize) * 4;
                        rgba[i..i + 4].copy_from_slice(&col);
                    }
                }
            }
        };
        for bone in &rig.bones {
            let (a, bb) = (to_px(bone.head), to_px(bone.tail));
            let steps = ((a.0 - bb.0).abs().max((a.1 - bb.1).abs()) as usize).max(1);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                dot(a.0 + (bb.0 - a.0) * t, a.1 + (bb.1 - a.1) * t, 1, [200, 30, 40, 255]);
            }
            dot(a.0, a.1, 3, [30, 40, 200, 255]);
        }
    }
    draw_label(&mut rgba, tw, th, 8, 8, label);
    rgba
}

/// Every point where the plane `axis = at` cuts a triangle's edges.
fn plane_cut(mesh: &MeshData, axis: usize, at: f32) -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    for tri in mesh.indices.as_chunks::<3>().0 {
        let p = [mesh.positions[tri[0] as usize], mesh.positions[tri[1] as usize], mesh.positions[tri[2] as usize]];
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let (da, db) = (a[axis] - at, b[axis] - at);
            if (da < 0.0) != (db < 0.0) {
                let t = da / (da - db);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]);
            }
        }
    }
    out
}

/// The silhouette's numbers: the trunk's depth along its midline and each left leg's thickness
/// from the side (`z`) and the front (`x`) at its joints and the middles of its bones, as fractions
/// of the drawn withers height.
fn clay_numbers(name: &str, mesh: &MeshData, rig: &specula_model::Rig, h: f64) -> String {
    let h = h as f32;
    let bone = |n: &str| rig.bones.iter().find(|b| b.name == n).unwrap_or_else(|| panic!("{name}: bone {n}"));
    let mut s = format!("# {name}: withers height {h:.3} m; every length below is a fraction of it\n");
    let low = mesh.positions.iter().copied().fold([0.0, f32::MAX, 0.0], |a, p| if p[1] < a[1] { p } else { a });
    s.push_str(&format!("lowest_point_mm\t{:.3}\tat_x_z\t{:.3}\t{:.3}\n", 1000.0 * low[1], low[0] / h, low[2] / h));
    // Midline profile: cut by x = 0, keep the trunk (the cut's points between the hip and the shoulder fronts).
    let (fp, hp) = (bone("front_paw_l").tail, bone("hind_paw_l").tail);
    s.push_str(&format!("paw_tips_x_z\t{:.3}\t{:.3}\t{:.3}\t{:.3}\n", fp[0] / h, fp[2] / h, hp[0] / h, hp[2] / h));
    let mid = plane_cut(mesh, 0, 0.002 * h);
    let z_hip = bone("hind_upper_l").head[2];
    let z_sh = bone("front_upper_l").head[2];
    let z_elb = bone("front_lower_l").head[2];
    s.push_str("trunk\tz_frac\tdorsal_y\tventral_y\tdepth\twidth\n");
    for (lab, z) in [
        ("rump", z_hip - 0.10 * h),
        ("hip", z_hip),
        ("loin", z_hip + 0.30 * (z_sh - z_hip)),
        ("waist", z_hip + 0.55 * (z_sh - z_hip)),
        ("girth", z_hip + 0.78 * (z_sh - z_hip)),
        ("elbow", z_elb),
        ("shoulder", z_sh),
    ] {
        // Each crossed triangle gave two points in a row: its segment of the cut.
        let ys: Vec<f32> = mid
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|s| (s[0][2] - z) * (s[1][2] - z) <= 0.0 && (s[0][2] - s[1][2]).abs() > 1e-9)
            .map(|s| s[0][1] + (s[1][1] - s[0][1]) * (z - s[0][2]) / (s[1][2] - s[0][2]))
            .collect();
        let top = ys.iter().copied().fold(f32::MIN, f32::max);
        let bot = ys.iter().copied().fold(f32::MAX, f32::min);
        // The trunk's whole width there: the cross-section `z = const` above the belly's line
        // (legs below it are left out; the shoulder and thigh masses are counted).
        let half = plane_cut(mesh, 2, z).iter().filter(|p| p[1] > bot).map(|p| p[0].abs()).fold(0.0f32, f32::max);
        s.push_str(&format!(
            "{lab}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\n",
            (z - z_hip) / h,
            top / h,
            bot / h,
            (top - bot) / h,
            2.0 * half / h
        ));
    }
    s.push_str("leg\tlevel\ty\tside_width_z\tfront_width_x\n");
    // Each leg bone the kind has (the metapodial only on the kinds with one), top to bottom.
    let legs = [
        ("fore", ["front_upper_l", "front_lower_l", "front_meta_l", "front_paw_l"]),
        ("hind", ["hind_upper_l", "hind_lower_l", "hind_meta_l", "hind_paw_l"]),
    ];
    for (leg, bones) in legs {
        let bs: Vec<_> = bones.iter().filter_map(|n| rig.bones.iter().find(|b| b.name == *n)).collect();
        let mut levels = Vec::new();
        for b in &bs {
            levels.push((format!("{}.head", b.name), b.head));
            let m = [0.5 * (b.head[0] + b.tail[0]), 0.5 * (b.head[1] + b.tail[1]), 0.5 * (b.head[2] + b.tail[2])];
            levels.push((format!("{}.mid", b.name), m));
        }
        for (lab, at) in levels {
            let cut = plane_cut(mesh, 1, at[1]);
            let pts: Vec<&[f32; 3]> = cut
                .iter()
                .filter(|p| p[0] > 0.0 && (p[0] - at[0]).abs() < 0.16 * h && (p[2] - at[2]).abs() < 0.20 * h)
                .collect();
            let zr = pts.iter().map(|p| p[2]).fold(f32::MAX, f32::min)..pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
            let xr = pts.iter().map(|p| p[0]).fold(f32::MAX, f32::min)..pts.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
            s.push_str(&format!("{leg}\t{lab}\t{:.3}\t{:.3}\t{:.3}\n", at[1] / h, (zr.end - zr.start) / h, (xr.end - xr.start) / h));
        }
    }
    // Each foot's lowest point (left side), in millimetres from the ground.
    for (lab, b) in [("fore", "front_paw_l"), ("hind", "hind_paw_l")] {
        let t = bone(b).tail;
        let low = mesh
            .positions
            .iter()
            .filter(|p| p[0] > 0.0 && (p[2] - t[2]).abs() < 0.15 * h && p[1] < 0.15 * h)
            .fold([f32::MAX; 3], |a, p| if p[1] < a[1] { *p } else { a });
        // And where that point lies: across (`x`) and ahead of the toe's tip (`z`), in the withers height.
        s.push_str(&format!(
            "foot_lowest_mm\t{lab}\t{:.3}\tat_x\t{:.3}\tahead_of_tip\t{:.3}\n",
            1000.0 * low[1],
            low[0] / h,
            (low[2] - t[2]) / h
        ));
    }
    // Cross-sections along a chain of bones: at each fraction `t` of the chain's length, the cut by
    // the plane `z = const` near the chain's line (within `win` of its height): top, bottom, depth and
    // whole width.
    let along = |out: &mut String, lab: &str, a: [f32; 3], b: [f32; 3], ts: &[f32], win: f32| {
        for &t in ts {
            let c = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
            let pts: Vec<[f32; 3]> = plane_cut(mesh, 2, c[2]).into_iter().filter(|p| (p[1] - c[1]).abs() < win).collect();
            if pts.is_empty() {
                continue;
            }
            let top = pts.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            let bot = pts.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            let half = pts.iter().map(|p| p[0].abs()).fold(0.0f32, f32::max);
            out.push_str(&format!(
                "{lab}\t{t:.2}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\n",
                (top - c[1]) / h,
                (bot - c[1]) / h,
                (top - bot) / h,
                2.0 * half / h
            ));
        }
    };
    s.push_str("section\tt\ttop_above_line\tbottom_below_line\tdepth\twidth\n");
    let (nk, hd) = (bone("neck"), bone("head"));
    along(&mut s, "neck", nk.head, nk.tail, &[0.0, 0.25, 0.5, 0.75, 1.0], 0.30 * h);
    along(&mut s, "head", hd.head, hd.tail, &[0.1, 0.25, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.97], 0.22 * h);
    let (tb, tt) = (bone("tail_base"), bone("tail_tip"));
    along(&mut s, "tail_base", tb.head, tb.tail, &[0.2, 0.5, 0.8], 0.12 * h);
    along(&mut s, "tail_tip", tt.head, tt.tail, &[0.2, 0.5, 0.8, 0.95], 0.12 * h);
    s.push_str(&rest_posture_numbers(mesh, rig, h));
    s.push_str(&stand_board(name, rig, h));
    s.push_str(&mass_board(name, mesh, rig, h).0);
    s
}

/// The mass board of every kind at its mean seed, printed (`--nocapture`): the wolf's, the dog's,
/// the horse's and the lion's with their targets, the other fourteen kinds' measures without. It
/// fails only when a row of `MASS_BOARD` names no measure; how many rows stand outside is what it
/// reports, not what it holds.
#[test]
fn the_mass_board_holds_its_mended_rows() {
    // Each held row must be banded on its kind's board.
    for &(k, m) in HELD_MASS_ROWS {
        let r = MASS_BOARD.iter().find(|r| r.0 == k && r.2 == m).unwrap_or_else(|| panic!("held row {k} {m} is not on the board"));
        assert!(!r.3.is_nan(), "held row {k} {m} has no band");
    }
    let kinds: BTreeSet<&str> = HELD_MASS_ROWS.iter().map(|r| r.0).collect();
    let mut left = Vec::new();
    for name in kinds {
        let (mesh, rig, h) = build_clay(name);
        let ours = mass_measures(&mesh, &rig, h as f32);
        for &(_, m) in HELD_MASS_ROWS.iter().filter(|r| r.0 == name) {
            let &(_, sec, _, lo, hi, ..) = MASS_BOARD.iter().find(|r| r.0 == name && r.2 == m).unwrap();
            let v = ours.iter().find(|o| o.1 == m).map_or(f32::NAN, |o| o.2);
            // A measure that cannot be read is outside (as on the board).
            if !(v >= lo && v <= hi) {
                left.push(format!("{name} {sec} {m}: {v:.4} outside {lo:.4} to {hi:.4}"));
            }
        }
    }
    assert!(left.is_empty(), "{} held rows of the mass board left their bands:\n{}", left.len(), left.join("\n"));
}

/// The rows of `MASS_BOARD` that have been brought inside their bands and must stay there (FORM_MEND_FERA
/// ruling 31): `(kind, measure)`. Each builder adds the rows its step brings inside.
const HELD_MASS_ROWS: &[(&str, &str)] = &[
    // The wolf's trunk and neck (dd732a8d).
    ("grey_wolf", "under_0"),
    ("grey_wolf", "under_1"),
    ("grey_wolf", "under_2"),
    ("grey_wolf", "under_3"),
    ("grey_wolf", "chest_girth"),
    ("grey_wolf", "chest_width"),
    ("grey_wolf", "loin_floor_above_chest_floor"),
    ("grey_wolf", "croup_width"),
    ("grey_wolf", "withers_rise"),
    ("grey_wolf", "croup_fall"),
    ("grey_wolf", "neck_girth_mid"),
    ("grey_wolf", "neck_width_head"),
    ("grey_wolf", "neck_head_girth_over_skull_back"),
    // The wolf's thigh, a rounded mass (b4334ad8).
    ("grey_wolf", "thigh_equiv"),
    ("grey_wolf", "thigh_aspect"),
    // The dog's, on its own bands (ruling 32).
    ("dog", "chest_width"),
    ("dog", "chest_floor_minus_elbow"),
    ("dog", "croup_width"),
    ("dog", "neck_girth_mid"),
    ("dog", "head_length"),
    ("dog", "muzzle_root_girth_over_length"),
];

#[test]
fn the_mass_board_of_every_kind() {
    let mut summary = String::new();
    for &name in ALL_SPECIES {
        let (mesh, rig, h) = build_clay(name);
        let (board, out, all) = mass_board(name, &mesh, &rig, h as f32);
        println!("{board}");
        summary.push_str(&format!("mass_outside\t{name}\t{out} of {all}\n"));
    }
    println!("{summary}");
}

/// FORM_MEND_FERA section 7, the A rows only: `(kind, measure, low, high, the source's value, grade)`.
/// Measures are fractions of the withers height and degrees; a lean is from the vertical, `+` when
/// the bone's lower end lies ahead; `humerus_lean_back` and `tibia_lean_back` are `+` when the lower
/// end lies behind (the text's sense). A row with no band (`NAN`) is printed and not counted; a
/// banded row whose measure cannot be read counts as outside (ruling 19). The dog follows the
/// wolf's rows but for its own wrist and hock (ruling 25). For the horse `wrist` is the knee,
/// `metacarpus` and `metatarsus` the cannons, `*_low_*` the fetlocks and `*_digits_angle` the
/// pasterns' lines to the ground.
const STAND_BOARD: &[(&str, &str, f32, f32, f32, &str)] = &[
    // 3.A grey wolf (and the dog).
    ("grey_wolf", "humerus_lean_back", 40.0, 45.0, 43.0, "estimate"),
    ("grey_wolf", "elbow_inc", 135.0, 140.0, f32::NAN, "derived"),
    ("grey_wolf", "forearm_lean", -5.0, 5.0, 0.0, "derived"),
    ("grey_wolf", "wrist_inc", 160.0, 170.0, f32::NAN, "estimate"),
    ("grey_wolf", "metacarpus_lean", 10.0, 20.0, f32::NAN, "estimate"),
    ("grey_wolf", "femur_lean", 0.0, 20.0, 5.0, "derived"),
    // Ruling 11: 125 to 150 (the derived 135 cannot hold under a hip at 0.79, section 9.4a).
    ("grey_wolf", "stifle_inc", 125.0, 150.0, 148.5, "derived"),
    ("grey_wolf", "tibia_lean_back", 25.0, 45.0, 26.3, "derived"),
    ("grey_wolf", "hock_inc", 135.0, 155.0, 153.7, "derived"),
    ("grey_wolf", "metatarsus_lean", 0.0, 10.0, f32::NAN, "estimate"),
    ("grey_wolf", "shoulder_joint_y", 0.68, 0.73, 0.70, "derived"),
    ("grey_wolf", "elbow_y", 0.46, 0.49, 0.474, "source"),
    ("grey_wolf", "wrist_y", 0.16, 0.19, 0.17, "estimate"),
    ("grey_wolf", "stifle_y", 0.46, 0.50, 0.50, "derived"),
    ("grey_wolf", "hock_y", 0.19, 0.22, 0.20, "derived"),
    ("grey_wolf", "hip_joint_y", f32::NAN, f32::NAN, 0.79, "derived"),
    ("grey_wolf", "fore_toe_vs_shoulder_z", -0.15, -0.10, -0.13, "derived"),
    ("grey_wolf", "hind_toe_vs_hip_z", -0.15, -0.05, -0.06, "estimate"),
    ("grey_wolf", "shoulder_to_hip_joint", f32::NAN, f32::NAN, f32::NAN, "-"),
    // Section 9.1 (ruling 7): the blade's line to the ground, 55-65 ESTIMATE; its top 0.88 derived.
    ("grey_wolf", "blade_angle", 55.0, 65.0, 60.0, "estimate"),
    ("grey_wolf", "blade_top_y", f32::NAN, f32::NAN, 0.88, "derived"),
    // Rulings 15 and 22: the digits 20 to 40 degrees to the ground; their joint's height follows.
    ("grey_wolf", "fore_digits_angle", 20.0, 40.0, f32::NAN, "estimate"),
    ("grey_wolf", "hind_digits_angle", 20.0, 40.0, f32::NAN, "estimate"),
    ("grey_wolf", "fore_low_y", f32::NAN, f32::NAN, f32::NAN, "-"),
    ("grey_wolf", "hind_low_y", f32::NAN, f32::NAN, f32::NAN, "-"),
    // Ruling 25: the dog's own wrist and hock heights (9.3's dog column, each plus or minus 0.02);
    // its other rows are the wolf's.
    ("dog", "wrist_y", 0.12, 0.16, 0.14, "derived"),
    ("dog", "hock_y", 0.20, 0.24, 0.22, "derived"),
    // 4.A horse.
    ("horse", "humerus_lean_back", 55.0, 60.0, 57.0, "derived"),
    ("horse", "elbow_inc", 120.0, 128.0, 123.02, "source"),
    ("horse", "forearm_lean", -4.0, 4.0, 0.0, "derived"),
    ("horse", "wrist_inc", 168.0, 176.0, 171.52, "source"),
    // Ruling 8 (4.A as corrected): the cannon 0 plus or minus 6.
    ("horse", "metacarpus_lean", -6.0, 6.0, 0.0, "derived"),
    ("horse", "femur_lean", 30.0, 38.0, 31.8, "derived"),
    ("horse", "stifle_inc", 110.0, 130.0, 128.62, "source"),
    ("horse", "tibia_lean_back", 20.0, 33.0, 19.6, "derived"),
    ("horse", "hock_inc", 147.0, 160.0, 160.40, "source"),
    ("horse", "metatarsus_lean", -3.0, 3.0, 0.0, "derived"),
    ("horse", "shoulder_joint_y", 0.64, 0.70, 0.67, "derived"),
    ("horse", "elbow_y", 0.53, 0.57, 0.531, "source"),
    ("horse", "wrist_y", 0.29, 0.33, 0.31, "derived"),
    ("horse", "stifle_y", 0.54, 0.58, 0.574, "derived"),
    ("horse", "hock_y", 0.31, 0.35, 0.336, "derived"),
    ("horse", "hip_joint_y", f32::NAN, f32::NAN, 0.817, "derived"),
    ("horse", "fore_toe_vs_shoulder_z", -0.12, -0.08, -0.10, "derived"),
    // Ruling 8: the hind toe +0.10 to +0.17.
    ("horse", "hind_toe_vs_hip_z", 0.10, 0.17, 0.15, "derived"),
    ("horse", "shoulder_to_hip_joint", f32::NAN, f32::NAN, f32::NAN, "-"),
    // Section 4.A and 9.2 (ruling 8): the fetlock (the low joint) and the pastern (the digits).
    ("horse", "fore_low_inc", 145.0, 152.0, 147.68, "source"),
    ("horse", "hind_low_inc", f32::NAN, f32::NAN, 155.48, "source"),
    ("horse", "fore_digits_angle", 57.0, 64.0, 60.80, "source"),
    ("horse", "hind_digits_angle", 57.0, 64.0, 60.28, "source"),
    ("horse", "fore_low_y", f32::NAN, f32::NAN, 0.145, "estimate"),
    ("horse", "hind_low_y", f32::NAN, f32::NAN, 0.144, "estimate"),
    // Section 9.1: Morna's blade, 58.38 plus or minus 2.02 (no band in the text); its top 0.88.
    ("horse", "blade_angle", f32::NAN, f32::NAN, 58.38, "source"),
    ("horse", "blade_top_y", f32::NAN, f32::NAN, 0.88, "derived"),
    // 5.A lion (every posture row is the text's ESTIMATE; the span is Day & Jayne's).
    ("lion", "humerus_lean_back", 40.0, 45.0, f32::NAN, "estimate"),
    ("lion", "elbow_inc", 135.0, 140.0, f32::NAN, "estimate"),
    ("lion", "forearm_lean", -5.0, 5.0, 0.0, "estimate"),
    ("lion", "wrist_inc", 160.0, 170.0, f32::NAN, "estimate"),
    ("lion", "metacarpus_lean", 10.0, 20.0, f32::NAN, "estimate"),
    // Ruling 10: the stifle 120 to 135.
    ("lion", "stifle_inc", 120.0, 135.0, 130.0, "estimate"),
    ("lion", "hock_inc", 140.0, 150.0, f32::NAN, "estimate"),
    ("lion", "metatarsus_lean", 0.0, 10.0, f32::NAN, "estimate"),
    ("lion", "shoulder_joint_y", 0.68, 0.72, 0.70, "estimate"),
    ("lion", "elbow_y", 0.46, 0.48, 0.47, "estimate"),
    ("lion", "wrist_y", 0.15, 0.18, f32::NAN, "estimate"),
    ("lion", "stifle_y", 0.45, 0.50, 0.47, "estimate"),
    ("lion", "hock_y", 0.19, 0.22, 0.20, "estimate"),
    // Ruling 10: the hip where the stifle puts it, 0.84 to 0.89.
    ("lion", "hip_joint_y", 0.84, 0.89, f32::NAN, "estimate"),
    // 5.A as corrected: D&J's long phalanges bring the fore toe to -0.06 to -0.10.
    ("lion", "fore_toe_vs_shoulder_z", -0.10, -0.06, -0.08, "derived"),
    ("lion", "hind_toe_vs_hip_z", -0.12, -0.05, f32::NAN, "estimate"),
    // 5.A as corrected: IGD = 1.30 x 0.87 = 1.13, band 1.08 to 1.18.
    ("lion", "shoulder_to_hip_joint", 1.08, 1.18, 1.13, "derived"),
    ("lion", "blade_angle", 55.0, 65.0, 60.0, "estimate"),
    ("lion", "fore_digits_angle", 20.0, 40.0, f32::NAN, "estimate"),
    ("lion", "hind_digits_angle", 20.0, 40.0, f32::NAN, "estimate"),
    ("lion", "fore_low_y", f32::NAN, f32::NAN, f32::NAN, "-"),
    ("lion", "hind_low_y", f32::NAN, f32::NAN, f32::NAN, "-"),
    // The text's 1.05 to 1.15 WH at a fore leg of 0.85 (D&J IGD/FLL 1.30), as a ratio to the leg.
    ("lion", "shoulder_to_hip_over_fore_leg", 1.235, 1.353, 1.30, "source"),
];

/// The rest posture's measures, as `STAND_BOARD` names them. A leg is chained upper, lower,
/// metapodial (`*_meta_l`, when the kind has one) and digits (`*_paw_l`): `metacarpus_lean` and
/// `metatarsus_lean` are then the metapodial's, `*_low_*` the joint between metapodial and digits
/// (the fetlock on a hoofed kind), and `*_digits_angle` the digits' line to the ground. The blade
/// (`front_blade_l`: head its top, tail the shoulder joint) gives its line to the ground and its
/// top's height. A measure whose bone the kind lacks is `NAN` (the board counts it outside).
fn stand_measures(rig: &specula_model::Rig, h: f32) -> Vec<(&'static str, f32)> {
    let find = |n: &str| rig.bones.iter().find(|b| b.name == n);
    let bone = |n: &str| find(n).unwrap_or_else(|| panic!("bone {n}"));
    let deg = |c: f32| dmath::acos(c.clamp(-1.0, 1.0)) * 180.0 / std::f32::consts::PI;
    let lean = |a: [f32; 3], b: [f32; 3]| {
        let d = norm3(sub3(b, a));
        let v = deg(-d[1]);
        if d[2] >= 0.0 { v } else { -v }
    };
    let inc = |a: [f32; 3], j: [f32; 3], b: [f32; 3]| deg(dot3(norm3(sub3(a, j)), norm3(sub3(b, j))));
    // The line from `top` down to `low`, as an angle to the ground (90 = vertical).
    let to_ground = |top: [f32; 3], low: [f32; 3]| 90.0 - deg(-norm3(sub3(low, top))[1]);
    let len = |a: [f32; 3], b: [f32; 3]| dot3(sub3(b, a), sub3(b, a)).sqrt();
    // The leg's joints from the top: top joint, middle joint, wrist or hock, the low joint (when a
    // metapodial exists) and the toe's tip.
    let chain = |upper: &str, lower: &str, meta: &str, paw: &str| {
        let mut p = vec![bone(upper).head, bone(lower).head];
        if let Some(m) = find(meta) {
            p.push(m.head);
        }
        p.push(bone(paw).head);
        p.push(bone(paw).tail);
        p
    };
    let f = chain("front_upper_l", "front_lower_l", "front_meta_l", "front_paw_l");
    let k = chain("hind_upper_l", "hind_lower_l", "hind_meta_l", "hind_paw_l");
    // Wrist or hock, the low joint and the tip; without a metapodial the low joint is unknown.
    let low = |p: &[[f32; 3]]| if p.len() == 5 { Some(p[3]) } else { None };
    let (fl, kl) = (low(&f), low(&k));
    let ft = *f.last().unwrap();
    let kt = *k.last().unwrap();
    let span = len(f[0], k[0]);
    let fore_leg: f32 = f.windows(2).map(|w| len(w[0], w[1])).sum();
    let nan = f32::NAN;
    let (blade_angle, blade_top_y) = match find("front_blade_l") {
        Some(b) => (to_ground(b.head, b.tail), b.head[1] / h),
        None => (nan, nan),
    };
    vec![
        ("humerus_lean_back", -lean(f[0], f[1])),
        ("elbow_inc", inc(f[0], f[1], f[2])),
        ("forearm_lean", lean(f[1], f[2])),
        ("wrist_inc", inc(f[1], f[2], fl.unwrap_or(ft))),
        ("metacarpus_lean", lean(f[2], fl.unwrap_or(ft))),
        ("femur_lean", lean(k[0], k[1])),
        ("stifle_inc", inc(k[0], k[1], k[2])),
        ("tibia_lean_back", -lean(k[1], k[2])),
        ("hock_inc", inc(k[1], k[2], kl.unwrap_or(kt))),
        ("metatarsus_lean", lean(k[2], kl.unwrap_or(kt))),
        ("shoulder_joint_y", f[0][1] / h),
        ("elbow_y", f[1][1] / h),
        ("wrist_y", f[2][1] / h),
        ("stifle_y", k[1][1] / h),
        ("hock_y", k[2][1] / h),
        ("hip_joint_y", k[0][1] / h),
        ("fore_low_y", fl.map_or(nan, |p| p[1] / h)),
        ("hind_low_y", kl.map_or(nan, |p| p[1] / h)),
        ("fore_low_inc", fl.map_or(nan, |p| inc(f[2], p, ft))),
        ("hind_low_inc", kl.map_or(nan, |p| inc(k[2], p, kt))),
        ("fore_digits_angle", fl.map_or(nan, |p| to_ground(p, ft))),
        ("hind_digits_angle", kl.map_or(nan, |p| to_ground(p, kt))),
        ("blade_angle", blade_angle),
        ("blade_top_y", blade_top_y),
        ("fore_toe_vs_shoulder_z", (ft[2] - f[0][2]) / h),
        ("hind_toe_vs_hip_z", (kt[2] - k[0][2]) / h),
        ("shoulder_to_hip_joint", span / h),
        ("shoulder_to_hip_over_fore_leg", span / fore_leg),
    ]
}

/// The board of FORM_MEND_FERA section 7 for one kind: `measure ours low high out_by grade`, the
/// source's value last, and `outside N of M` (rows with a band). `out_by` is 0 inside the band,
/// else the signed distance to the nearer edge. Kinds without rows print only the span.
fn stand_board(name: &str, rig: &specula_model::Rig, h: f32) -> String {
    let ours = stand_measures(rig, h);
    let mut s = String::from("board\tmeasure\tours\tlow\thigh\tout_by\tgrade\tsource_value\n");
    let (mut out, mut all) = (0, 0);
    let mut grades = [0usize; 3];
    // The dog reads the wolf's rows except where it has a row of its own (ruling 25).
    let own: Vec<_> = STAND_BOARD.iter().filter(|r| r.0 == name).collect();
    let rows: Vec<_> = if name == "dog" {
        let wolf = STAND_BOARD.iter().filter(|r| r.0 == "grey_wolf" && !own.iter().any(|o| o.1 == r.1));
        wolf.chain(own.iter().copied()).collect()
    } else {
        own
    };
    if rows.is_empty() {
        let span = ours.iter().find(|m| m.0 == "shoulder_to_hip_joint").unwrap().1;
        s.push_str(&format!("board\tshoulder_to_hip_joint\t{span:.3}\t-\t-\t-\t-\t-\n"));
        return s;
    }
    for &&(_, m, lo, hi, src, grade) in &rows {
        let v = ours.iter().find(|q| q.0 == m).unwrap_or_else(|| panic!("no measure {m}")).1;
        let banded = !lo.is_nan();
        // A measure the board cannot read is outside, never inside (ruling 19): its `out_by` is NAN.
        let out_by = if !banded || v.is_nan() {
            f32::NAN
        } else if v < lo {
            v - lo
        } else if v > hi {
            v - hi
        } else {
            0.0
        };
        if banded {
            all += 1;
            if out_by != 0.0 || out_by.is_nan() {
                out += 1;
                if let Some(i) = ["source", "derived", "estimate"].iter().position(|g| *g == grade) {
                    grades[i] += 1;
                }
            }
        }
        let num = |x: f32| if x.is_nan() { "-".to_string() } else { format!("{x:.3}") };
        s.push_str(&format!("board\t{m}\t{:.3}\t{}\t{}\t{}\t{grade}\t{}\n", v, num(lo), num(hi), num(out_by), num(src)));
    }
    s.push_str(&format!(
        "outside\t{out} of {all}\t(source {}, derived {}, estimate {})\n",
        grades[0], grades[1], grades[2]
    ));
    s
}

const INF: f32 = f32::INFINITY;

/// FORM_MEND_FERA section 7, rows B to F (the mass): `(kind, section, measure, low, high, the
/// source's value, the text's section, grade)`. Fractions of the withers height (WH) unless the
/// name says `_over_`. A one-sided rule ("at least") has `INF` (or `-INF`) for its open side. A
/// rule the text gives as one number (0.36, "0.54 x", "1.2 x") is the band its last written digit
/// stands for (0.355 to 0.365). A row whose rule the text does not give has no band (`NAN`) and is
/// printed, never counted. A band belongs to a kind (ruling 32): the dog has rows of its own only
/// where the text gives it a number of its own (the Labrador's), each band the wolf's band laid
/// round that number at the same relative width; every other measure of the dog is printed with
/// no band.
/// `(kind, section, measure, low, high, source value, the text's section, grade)`.
type MassRow = (&'static str, &'static str, &'static str, f32, f32, f32, &'static str, &'static str);
const MASS_BOARD: &[MassRow] = &[
    // 3.B grey wolf, limbs.
    ("grey_wolf", "B", "upper_arm_width", 0.11, INF, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "upper_arm_aspect", 0.55, INF, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "forearm_top_over_mid", 1.15, 1.25, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "forearm_mid_equiv", f32::NAN, f32::NAN, 0.058, "FERA 3B", "derived"),
    // "Wrist 0.80 x forearm mid": the forearm over the wrist, 1/0.805 to 1/0.795.
    ("grey_wolf", "B", "forearm_mid_over_wrist", 1.242, 1.258, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "metacarpus_girth", 0.22, INF, 0.272, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "fore_footprint_length", 0.155, 0.165, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "fore_footprint_width", 0.125, 0.135, f32::NAN, "FERA 3B", "estimate"),
    // "Hind 0.9 of fore."
    ("grey_wolf", "B", "hind_footprint_length", 0.1395, 0.1485, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "hind_footprint_width", 0.1125, 0.1215, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "thigh_equiv", 0.16, INF, 0.167, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "thigh_aspect", 0.55, 0.70, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "gaskin_top_equiv", f32::NAN, f32::NAN, 0.069, "FERA 3B", "derived"),
    ("grey_wolf", "B", "gaskin_mid_equiv", f32::NAN, f32::NAN, 0.060, "FERA 3B", "derived"),
    ("grey_wolf", "B", "hock_depth_over_width", 1.3, INF, f32::NAN, "FERA 3B", "estimate"),
    ("grey_wolf", "B", "metatarsus_girth", 0.22, INF, f32::NAN, "FERA 3B", "estimate"),
    // 3.C trunk.
    ("grey_wolf", "C", "chest_girth", 1.35, 1.50, 1.51, "FERA 3C", "estimate"),
    ("grey_wolf", "C", "chest_width", 0.36, 0.40, 0.442, "FERA 3C", "estimate"),
    ("grey_wolf", "C", "chest_depth", f32::NAN, f32::NAN, 0.526, "FERA 3C", "source"),
    // "Chest floor 0.47-0.49 for the front 40%" (stations at 0, 1/9, 2/9 and 3/9 of the span).
    ("grey_wolf", "C", "under_0", 0.47, 0.49, 0.474, "FERA 3C", "source"),
    ("grey_wolf", "C", "under_1", 0.47, 0.49, 0.474, "FERA 3C", "source"),
    ("grey_wolf", "C", "under_2", 0.47, 0.49, 0.474, "FERA 3C", "source"),
    ("grey_wolf", "C", "under_3", 0.47, 0.49, 0.474, "FERA 3C", "source"),
    ("grey_wolf", "C", "loin_floor_above_chest_floor", 0.12, 0.16, f32::NAN, "FERA 3C", "estimate"),
    ("grey_wolf", "C", "croup_width", 0.30, 0.34, 0.360, "FERA 3C", "estimate"),
    ("grey_wolf", "C", "back_length", f32::NAN, f32::NAN, 0.778, "FERA 3C", "source"),
    ("grey_wolf", "C", "withers_rise", 0.02, 0.03, f32::NAN, "FERA 3C", "estimate"),
    // "Croup falls 0.04 from loin to tail root."
    ("grey_wolf", "C", "croup_fall", 0.035, 0.045, f32::NAN, "FERA 3C", "estimate"),
    // 3.D neck.
    ("grey_wolf", "D", "neck_girth_mid", 0.80, INF, 0.913, "FERA 3D", "estimate"),
    ("grey_wolf", "D", "neck_girth_head", 0.70, INF, 0.913, "FERA 3D", "estimate"),
    ("grey_wolf", "D", "neck_head_girth_over_skull_back", 1.0, INF, f32::NAN, "FERA 3D", "estimate"),
    ("grey_wolf", "D", "neck_depth_head", 0.23, INF, f32::NAN, "FERA 3D", "estimate"),
    ("grey_wolf", "D", "neck_width_head", 0.17, INF, f32::NAN, "FERA 3D", "estimate"),
    ("grey_wolf", "D", "throat_step", 0.04, 0.06, f32::NAN, "FERA 3D", "estimate"),
    // 3.E head.
    ("grey_wolf", "E", "head_length", 0.355, 0.365, 0.345, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "cheek_width_over_length", 0.535, 0.545, 0.543, "FERA 3E", "source"),
    ("grey_wolf", "E", "muzzle_root_girth_over_length", 1.05, INF, 1.21, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "muzzle_t08_girth_over_length", 0.90, INF, f32::NAN, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "muzzle_end_depth_over_root", 0.70, INF, f32::NAN, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "muzzle_end_width_over_root", 0.65, INF, f32::NAN, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "eye_diameter_over_length", 0.0545, 0.0555, f32::NAN, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "eye_centre_over_half_width", -INF, 0.85, f32::NAN, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "ear_length", 0.155, 0.165, 0.250, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "ear_base_width_over_length", 0.55, 0.65, f32::NAN, "FERA 3E", "estimate"),
    ("grey_wolf", "E", "ear_base_spacing", 0.10, 0.12, f32::NAN, "FERA 3E", "estimate"),
    // 3.F tail.
    ("grey_wolf", "F", "tail_length", f32::NAN, f32::NAN, 0.598, "FERA 3F", "source"),
    ("grey_wolf", "F", "tail_girth_base", 0.30, 0.34, 0.335, "FERA 3F", "source"),
    // The dog (ruling 32): the Labrador's own numbers (Thuller 2015, R7-2A Q1 to Q4, the mean of
    // male and female where both are given, as the dog's kind file takes them), each with the
    // wolf's band laid round it at the same relative width: a two-sided band about its middle
    // (chest width 0.36 to 0.40 is 0.947 to 1.053 of 0.38), a one-sided one about the Labrador
    // value the wolf's rule was written against (neck girth at least 0.80 is 0.876 of 0.913).
    // Chest girth 1.51 / 1.55 -> 1.53.
    ("dog", "C", "chest_girth", 1.4495, 1.6105, 1.53, "FERA 3C", "derived"),
    // Chest width 24.28 / 21.92 cm, the dog's kind file 0.435.
    ("dog", "C", "chest_width", 0.4121, 0.4579, 0.435, "FERA 3C", "derived"),
    ("dog", "C", "chest_depth", f32::NAN, f32::NAN, 0.526, "FERA 3C", "source"),
    // The floor at the dog's own elbow (3C's rule "floor = elbow height"; the wolf's band is 0.01
    // either side). The Labrador's sternum (0.474 / 0.448) is printed and not held: it stands
    // 0.05 under the dog's own elbow, which its bone lengths (Humphries 2020) put at 0.51.
    ("dog", "C", "chest_floor_minus_elbow", -0.01, 0.01, 0.0, "FERA 3C", "derived"),
    ("dog", "C", "under_0", f32::NAN, f32::NAN, 0.461, "FERA 3C", "source"),
    ("dog", "C", "under_1", f32::NAN, f32::NAN, 0.461, "FERA 3C", "source"),
    ("dog", "C", "under_2", f32::NAN, f32::NAN, 0.461, "FERA 3C", "source"),
    ("dog", "C", "under_3", f32::NAN, f32::NAN, 0.461, "FERA 3C", "source"),
    // Rump width 19.78 / 19.45 cm, the dog's kind file 0.369.
    ("dog", "C", "croup_width", 0.3459, 0.3921, 0.369, "FERA 3C", "derived"),
    ("dog", "C", "back_length", f32::NAN, f32::NAN, 0.778, "FERA 3C", "source"),
    // Neck circumference 0.913 / 0.895 -> 0.904.
    ("dog", "D", "neck_girth_mid", 0.7921, INF, 0.904, "FERA 3D", "derived"),
    ("dog", "D", "neck_girth_head", 0.70 * 0.904 / 0.913, INF, 0.904, "FERA 3D", "derived"),
    // Metacarpus girth 0.272 / 0.273 -> 0.2725.
    ("dog", "B", "metacarpus_girth", 0.2204, INF, 0.2725, "FERA 3B", "derived"),
    // Live skull length 0.44; skull width over length 0.543; muzzle girth over head length 1.21.
    ("dog", "E", "head_length", 0.4339, 0.4461, 0.44, "FERA 3E", "derived"),
    ("dog", "E", "cheek_width_over_length", 0.5380, 0.5480, 0.543, "FERA 3E", "derived"),
    ("dog", "E", "muzzle_root_girth_over_length", 1.05, INF, 1.21, "FERA 3E", "derived"),
    // Tail girth at the base 0.335 (R7-2A Q2).
    ("dog", "F", "tail_girth_base", 0.3141, 0.3559, 0.335, "FERA 3F", "derived"),
    ("grey_wolf", "F", "tail_tip_y", 0.25, 0.30, f32::NAN, "FERA 3F", "estimate"),
    // 4.B horse, limbs.
    ("horse", "B", "forearm_top_over_mid", 1.3, INF, f32::NAN, "FERA 4B", "estimate"),
    ("horse", "B", "metacarpus_girth", 0.12, 0.14, 0.123, "FERA 4B", "source"),
    ("horse", "B", "metacarpus_depth_over_width", 1.2, 1.4, f32::NAN, "FERA 4B", "estimate"),
    ("horse", "B", "fore_footprint_width", 0.075, 0.085, f32::NAN, "FERA 4B", "estimate"),
    ("horse", "B", "fore_footprint_length_over_width", 1.0, INF, f32::NAN, "FERA 4B", "estimate"),
    ("horse", "B", "thigh_equiv", f32::NAN, f32::NAN, 0.216, "FERA 4B", "derived"),
    ("horse", "B", "thigh_aspect", 0.65, INF, f32::NAN, "FERA 4B", "estimate"),
    ("horse", "B", "gaskin_mid_equiv", 0.085, INF, 0.089, "FERA 4B", "derived"),
    ("horse", "B", "hock_depth", 0.07, INF, f32::NAN, "FERA 4B", "estimate"),
    // 4.C trunk.
    ("horse", "C", "chest_girth", 1.10, 1.17, 1.136, "FERA 4C", "source"),
    ("horse", "C", "chest_width", f32::NAN, f32::NAN, 0.259, "FERA 4C", "source"),
    ("horse", "C", "croup_width", f32::NAN, f32::NAN, 0.333, "FERA 4C", "source"),
    ("horse", "C", "chest_depth", f32::NAN, f32::NAN, 0.469, "FERA 4C", "source"),
    ("horse", "C", "chest_floor_y", 0.53, 0.54, 0.531, "FERA 4C", "source"),
    // "Withers 0.03 above the back's lowest point, croup back at ~1.0 WH."
    ("horse", "C", "withers_rise", 0.025, 0.035, f32::NAN, "FERA 4C", "estimate"),
    ("horse", "C", "croup_top_y", 0.95, 1.05, f32::NAN, "FERA 4C", "estimate"),
    // 4.D neck, 4.E head.
    ("horse", "D", "neck_depth_head", 0.15, INF, f32::NAN, "FERA 4D", "estimate"),
    ("horse", "E", "head_length", f32::NAN, f32::NAN, 0.389, "FERA 4E", "source"),
    ("horse", "E", "cheek_width", f32::NAN, f32::NAN, 0.136, "FERA 4E", "source"),
    // "Depth >= 0.20 through t 0.3 (the jowl)."
    ("horse", "E", "head_depth_t01", 0.20, INF, f32::NAN, "FERA 4E", "estimate"),
    ("horse", "E", "head_depth_t02", 0.20, INF, f32::NAN, "FERA 4E", "estimate"),
    ("horse", "E", "head_depth_t03", 0.20, INF, f32::NAN, "FERA 4E", "estimate"),
    ("horse", "E", "muzzle_end_width", 0.07, INF, f32::NAN, "FERA 4E", "estimate"),
    ("horse", "E", "ear_length", 0.09, 0.11, f32::NAN, "FERA 4E", "estimate"),
    ("horse", "E", "ear_base_width_over_length", 0.35, 0.45, f32::NAN, "FERA 4E", "estimate"),
    // 5.B lion, limbs.
    ("lion", "B", "fore_footprint_width", 0.13, INF, f32::NAN, "FERA 5B", "estimate"),
    ("lion", "B", "fore_over_hind_footprint_width", 1.0, INF, f32::NAN, "FERA 5B", "estimate"),
    ("lion", "B", "thigh_aspect", 0.6, INF, f32::NAN, "FERA 5B", "estimate"),
    ("lion", "B", "thigh_area_over_upper_arm_area", 1.3, INF, 1.31, "FERA 5B", "source"),
    // 5.C-F.
    ("lion", "C", "chest_floor_y", 0.46, 0.48, f32::NAN, "FERA 5C-F", "estimate"),
    ("lion", "D", "neck_head_girth_over_skull_back", 1.0, INF, f32::NAN, "FERA 5C-F", "estimate"),
    ("lion", "E", "head_length", f32::NAN, f32::NAN, 0.33, "FERA 5C-F", "source"),
];

/// The ellipse's perimeter (Ramanujan) from its two diameters.
fn ellipse_girth(w: f32, d: f32) -> f32 {
    let (a, b) = (0.5 * w, 0.5 * d);
    std::f32::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt())
}

/// The skin (every triangle but the eyes') and the left eye's vertices, for the mass board.
struct Skin {
    tris: Vec<[[f32; 3]; 3]>,
    eye: Vec<[f32; 3]>,
}

impl Skin {
    /// The eyes are the mesh's small round pieces of their own (an eyeball is a sphere not joined
    /// to the skin) within `reach` of `head`: a piece is joined by shared vertex indices.
    fn new(mesh: &MeshData, head: [f32; 3], reach: f32) -> Self {
        let n = mesh.positions.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        for t in mesh.indices.as_chunks::<3>().0 {
            for k in 0..2 {
                let (a, b) = (root(&mut parent, t[k] as usize), root(&mut parent, t[k + 1] as usize));
                if a != b {
                    parent[a] = b;
                }
            }
        }
        // Each piece's box.
        let mut boxes: std::collections::BTreeMap<usize, ([f32; 3], [f32; 3])> = std::collections::BTreeMap::new();
        for (i, &p) in mesh.positions.iter().enumerate() {
            let r = root(&mut parent, i);
            let e = boxes.entry(r).or_insert(([f32::MAX; 3], [f32::MIN; 3]));
            for k in 0..3 {
                e.0[k] = e.0[k].min(p[k]);
                e.1[k] = e.1[k].max(p[k]);
            }
        }
        let is_eye = |b: &([f32; 3], [f32; 3])| {
            let ext: Vec<f32> = (0..3).map(|k| b.1[k] - b.0[k]).collect();
            let (lo, hi) = (ext.iter().copied().fold(f32::MAX, f32::min), ext.iter().copied().fold(0.0f32, f32::max));
            let c = [0.5 * (b.0[0] + b.1[0]), 0.5 * (b.0[1] + b.1[1]), 0.5 * (b.0[2] + b.1[2])];
            hi > 0.0 && hi < 0.5 * reach && lo > 0.7 * hi && dot3(sub3(c, head), sub3(c, head)) < reach * reach
        };
        let eyes: BTreeSet<usize> = boxes.iter().filter(|(_, b)| is_eye(b)).map(|(r, _)| *r).collect();
        let (mut tris, mut eye) = (Vec::new(), Vec::new());
        for t in mesh.indices.as_chunks::<3>().0 {
            let q = [mesh.positions[t[0] as usize], mesh.positions[t[1] as usize], mesh.positions[t[2] as usize]];
            if eyes.contains(&root(&mut parent, t[0] as usize)) {
                eye.extend(q.iter().filter(|v| v[0] > 0.0));
            } else {
                tris.push(q);
            }
        }
        Skin { tris, eye }
    }

    /// The segments where the plane through `c` square to `n` crosses the skin (one per crossed
    /// triangle).
    fn segments(&self, c: [f32; 3], n: [f32; 3]) -> Vec<[[f32; 3]; 2]> {
        let mut out = Vec::new();
        for q in &self.tris {
            let mut pts = [[0.0f32; 3]; 2];
            let mut k = 0;
            for e in 0..3 {
                let (a, b) = (q[e], q[(e + 1) % 3]);
                let (da, db) = (dot3(sub3(a, c), n), dot3(sub3(b, c), n));
                if (da < 0.0) != (db < 0.0) && k < 2 {
                    let f = da / (da - db);
                    pts[k] = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
                    k += 1;
                }
            }
            if k == 2 {
                out.push(pts);
            }
        }
        out
    }

    /// The points of that cut within `r` of `c`.
    fn cut(&self, c: [f32; 3], n: [f32; 3], r: f32) -> Vec<[f32; 3]> {
        self.segments(c, n).into_iter().flatten().filter(|p| dot3(sub3(*p, c), sub3(*p, c)) < r * r).collect()
    }
}

/// A section square to `u` through `c`: its extent along the depth axis (in the body's midplane,
/// square to `u`) and across (`x`), and the lowest point (world `y`). `left` keeps `x > 0` only.
struct Section {
    depth: f32,
    width: f32,
    low: [f32; 3],
}

fn section(skin: &Skin, c: [f32; 3], u: [f32; 3], r: f32, left: bool) -> Option<Section> {
    let w = norm3(cross3([1.0, 0.0, 0.0], u));
    let pts: Vec<[f32; 3]> = skin.cut(c, u, r).into_iter().filter(|p| !left || p[0] > 0.0).collect();
    if pts.is_empty() {
        return None;
    }
    let ws = pts.iter().map(|p| dot3(sub3(*p, c), w));
    let (wlo, whi) = ws.fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
    let (xlo, xhi) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
    let low = pts.iter().copied().fold([0.0, f32::MAX, 0.0], |a, p| if p[1] < a[1] { p } else { a });
    Some(Section { depth: whi - wlo, width: xhi - xlo, low })
}

fn lerp_pt(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The mass of FORM_MEND_FERA section 7, rows B to F, measured on the built mesh: `(section,
/// measure, value)`, value a fraction of the withers height `h` unless its name says `_over_`
/// (a ratio) or it is a station's. `NAN` where the mesh does not show it (a dropped ear's length).
///
/// - **C, the trunk:** ten stations from the shoulder joint (`f` 0, for the point of the shoulder)
///   to the tail's root (`f` 1, for the point of the buttock), each cut by `z = const`: the top line
///   and the under line on the midline, the depth between them, the whole width above the under
///   line (the shoulder and thigh masses counted) and the ellipse's girth. The chest is cut 0.05 WH
///   behind the elbow; the chest floor is the under line's lowest in the front 40%; the loin is the
///   under line's highest between 50% and 80%; the croup's width is cut at the hip joint. The withers
///   are the top line's highest within 0.05 WH of the blade's top (in the front 35% for a kind
///   without a blade); the back is the top line's lowest from there to 70%; the croup falls from the
///   loin's top to the tail's root; the back's slope is the top line at 65% less at 35%.
/// - **D, the neck:** cut square to the neck bone at its shoulder end, middle and head end; the
///   throat's step is the neck's under line at its head end (the lowest point of a cut held to
///   0.18 WH about the neck's line at 0.9 of it), less the skin's lowest point at the jaw bone's
///   root (the jaw's angle): how far the jaw hangs below the throat.
/// - **E, the head:** cut square to the head bone (skull base to nose); its length from the skull
///   base to the nose's front on the mesh; the cheek width the widest within 0.15 of the head's
///   length of its line, at `t` 0.1 to 0.5; the muzzle at `t` 0.6 (root), 0.8 and 0.9 (end); the eye
///   from the eye's own vertices; the ear (an erect one) from its tip down to where its horizontal
///   section joins the skull.
/// - **B, the limbs** (left side), cut square to each bone; **F, the tail**, square to its bones.
fn mass_measures(mesh: &MeshData, rig: &specula_model::Rig, h: f32) -> Vec<(&'static str, String, f32)> {
    let find = |n: &str| rig.bones.iter().find(|b| b.name == n);
    let bone = |n: &str| find(n).unwrap_or_else(|| panic!("bone {n}"));
    let len = |a: [f32; 3], b: [f32; 3]| dot3(sub3(b, a), sub3(b, a)).sqrt();
    let hb = bone("head");
    let skin = Skin::new(mesh, lerp_pt(hb.head, hb.tail, 0.4), 0.8 * len(hb.head, hb.tail));
    let nan = f32::NAN;
    let mut m: Vec<(&'static str, String, f32)> = Vec::new();
    let mut put = |s: &'static str, n: &str, v: f32| m.push((s, n.to_string(), v));

    // C. The midline profile: the cut `x = 0.002 h`, read at a given `z`.
    let mid = skin.segments([0.002 * h, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let at_z = |z: f32| -> (f32, f32) {
        let ys: Vec<f32> = mid
            .iter()
            .filter(|s| (s[0][2] - z) * (s[1][2] - z) <= 0.0 && (s[0][2] - s[1][2]).abs() > 1e-9)
            .map(|s| s[0][1] + (s[1][1] - s[0][1]) * (z - s[0][2]) / (s[1][2] - s[0][2]))
            .collect();
        (ys.iter().copied().fold(f32::MIN, f32::max), ys.iter().copied().fold(f32::MAX, f32::min))
    };
    let width_at = |z: f32, under: f32| {
        let half = skin.segments([0.0, 0.0, z], [0.0, 0.0, 1.0]).into_iter().flatten().filter(|p| p[1] > under).map(|p| p[0].abs()).fold(0.0f32, f32::max);
        2.0 * half
    };
    let z_front = bone("front_upper_l").head[2];
    let z_back = bone("tail_base").head[2];
    let z_of = |f: f32| z_front + (z_back - z_front) * f;
    for i in 0..10 {
        let z = z_of(i as f32 / 9.0);
        let (top, under) = at_z(z);
        let w = width_at(z, under);
        let d = top - under;
        put("C", &format!("top_{i}"), top / h);
        put("C", &format!("under_{i}"), under / h);
        put("C", &format!("width_{i}"), w / h);
        put("C", &format!("depth_{i}"), d / h);
        put("C", &format!("girth_{i}"), ellipse_girth(w, d) / h);
    }
    let z_chest = bone("front_lower_l").head[2] - 0.05 * h;
    let (ct, cu) = at_z(z_chest);
    let cw = width_at(z_chest, cu);
    put("C", "chest_girth", ellipse_girth(cw, ct - cu) / h);
    put("C", "chest_width", cw / h);
    // Fine samples of the profile, `f` from 0 to 1.
    let fine: Vec<(f32, f32, f32)> = (0..=60).map(|k| k as f32 / 60.0).map(|f| (f, at_z(z_of(f)).0, at_z(z_of(f)).1)).collect();
    let in_f = |lo: f32, hi: f32| fine.iter().copied().filter(move |s| s.0 >= lo - 1e-6 && s.0 <= hi + 1e-6);
    let chest_floor = in_f(0.0, 0.4).map(|s| s.2).fold(f32::MAX, f32::min);
    let (withers_f, withers_y) = match find("front_blade_l") {
        Some(b) => {
            let zb = b.head[2];
            fine.iter().filter(|s| (z_of(s.0) - zb).abs() <= 0.05 * h).fold((nan, f32::MIN), |a, s| if s.1 > a.1 { (s.0, s.1) } else { a })
        }
        None => in_f(0.0, 0.35).fold((nan, f32::MIN), |a, s| if s.1 > a.1 { (s.0, s.1) } else { a }),
    };
    put("C", "chest_depth", (withers_y - chest_floor) / h);
    put("C", "chest_floor_y", chest_floor / h);
    put("C", "chest_floor_minus_elbow", (chest_floor - bone("front_lower_l").head[1]) / h);
    let (loin_f, loin_top, loin_under) = in_f(0.5, 0.8).fold((nan, nan, f32::MIN), |a, s| if s.2 > a.2 { s } else { a });
    put("C", "loin_floor_above_chest_floor", (loin_under - chest_floor) / h);
    let z_hip = bone("hind_upper_l").head[2];
    put("C", "croup_width", width_at(z_hip, at_z(z_hip).1) / h);
    put("C", "back_length", (z_of(withers_f) - z_back).abs() / h);
    let back_low = in_f(withers_f, 0.7).map(|s| s.1).fold(f32::MAX, f32::min);
    put("C", "withers_rise", (withers_y - back_low) / h);
    let top_at = |f: f32| at_z(z_of(f)).0;
    put("C", "back_slope", (top_at(0.65) - top_at(0.35)) / h);
    put("C", "croup_fall", (loin_top - top_at(1.0)) / h);
    put("C", "croup_top_y", in_f(0.6, 1.0).map(|s| s.1).fold(f32::MIN, f32::max) / h);
    let _ = loin_f;

    // D. The neck.
    let (nk, hd) = (bone("neck"), bone("head"));
    let nu = norm3(sub3(nk.tail, nk.head));
    let neck_at = |t: f32| section(&skin, lerp_pt(nk.head, nk.tail, t), nu, 0.25 * h, false);
    let hu = norm3(sub3(hd.tail, hd.head));
    let hl_bone = len(hd.head, hd.tail);
    let head_at = |t: f32, r: f32| section(&skin, lerp_pt(hd.head, hd.tail, t), hu, r, false);
    let skull_back = head_at(0.1, 0.3 * hl_bone).map_or(nan, |s| ellipse_girth(s.width, s.depth));
    for (lab, t) in [("shoulder", 0.0), ("mid", 0.5), ("head", 1.0)] {
        let s = neck_at(t);
        put("D", &format!("neck_depth_{lab}"), s.as_ref().map_or(nan, |s| s.depth / h));
        put("D", &format!("neck_width_{lab}"), s.as_ref().map_or(nan, |s| s.width / h));
        put("D", &format!("neck_girth_{lab}"), s.as_ref().map_or(nan, |s| ellipse_girth(s.width, s.depth) / h));
        if lab == "head" {
            put("D", "neck_head_girth_over_skull_back", s.as_ref().map_or(nan, |s| ellipse_girth(s.width, s.depth) / skull_back));
        }
    }
    let jaw = bone("jaw");
    // The under line's two points from cuts held to the neck (0.18 WH about its line), clear of
    // the forechest that a wider cut at its shoulder end reaches.
    let neck_low = |t: f32| section(&skin, lerp_pt(nk.head, nk.tail, t), nu, 0.18 * h, false);
    put("D", "neck_under_y_mid", neck_low(0.5).map_or(nan, |s| s.low[1] / h));
    put("D", "neck_under_y_end", neck_low(0.9).map_or(nan, |s| s.low[1] / h));
    let throat = match neck_low(0.9) {
        Some(a) => {
            let zj = jaw.head[2];
            let y_line = a.low[1];
            let y_jaw = skin
                .segments([0.0, 0.0, zj], [0.0, 0.0, 1.0])
                .into_iter()
                .flatten()
                .filter(|p| p[0].abs() < 0.15 * h && (p[1] - jaw.head[1]).abs() < 0.15 * h)
                .map(|p| p[1])
                .fold(f32::MAX, f32::min);
            (y_line - y_jaw) / h
        }
        _ => nan,
    };
    put("D", "throat_step", throat);

    // E. The head.
    let hl = skin
        .tris
        .iter()
        .flatten()
        .filter(|p| {
            let r = sub3(**p, hd.head);
            let a = dot3(r, hu);
            let off = sub3(r, [hu[0] * a, hu[1] * a, hu[2] * a]);
            a > 0.5 * hl_bone && dot3(off, off).sqrt() < 0.3 * hl_bone
        })
        .map(|p| dot3(sub3(*p, hd.head), hu))
        .fold(f32::MIN, f32::max);
    put("E", "head_length", hl / h);
    // The cheekbones: the widest near the head's line (ears and the jaw's bottom left out).
    let w_axis = norm3(cross3([1.0, 0.0, 0.0], hu));
    let cheek = [0.1f32, 0.2, 0.3, 0.4, 0.5]
        .iter()
        .map(|&t| {
            let c = lerp_pt(hd.head, hd.tail, t);
            let pts = skin.cut(c, hu, 0.3 * hl_bone);
            let near = pts.iter().filter(|p| dot3(sub3(**p, c), w_axis).abs() <= 0.15 * hl);
            let (lo, hi) = near.fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
            hi - lo
        })
        .fold(f32::MIN, f32::max);
    put("E", "cheek_width", cheek / h);
    put("E", "cheek_width_over_length", cheek / hl);
    for (lab, t) in [("t01", 0.1), ("t02", 0.2), ("t03", 0.3)] {
        put("E", &format!("head_depth_{lab}"), head_at(t, 0.3 * hl_bone).map_or(nan, |s| s.depth / h));
    }
    let muzzle = |t: f32| head_at(t, 0.3 * hl_bone);
    let (root, t08, end) = (muzzle(0.6), muzzle(0.8), muzzle(0.9));
    let g = |s: &Option<Section>| s.as_ref().map_or(nan, |s| ellipse_girth(s.width, s.depth));
    let dw = |s: &Option<Section>| s.as_ref().map_or((nan, nan), |s| (s.depth, s.width));
    for (lab, s) in [("root", &root), ("t08", &t08), ("end", &end)] {
        put("E", &format!("muzzle_{lab}_depth"), dw(s).0 / h);
        put("E", &format!("muzzle_{lab}_width"), dw(s).1 / h);
        put("E", &format!("muzzle_{lab}_girth"), g(s) / h);
    }
    put("E", "muzzle_root_girth_over_length", g(&root) / hl);
    put("E", "muzzle_t08_girth_over_length", g(&t08) / hl);
    put("E", "muzzle_end_depth_over_root", dw(&end).0 / dw(&root).0);
    put("E", "muzzle_end_width_over_root", dw(&end).1 / dw(&root).1);
    // The lower jaw: on the midline at the jaw bone's middle, from the skin's lowest point up to the
    // mouth's gap where the cut crosses one (four crossings), else up to the jaw bone's line.
    let jm = lerp_pt(jaw.head, jaw.tail, 0.5);
    let mut ys: Vec<f32> = mid
        .iter()
        .filter(|s| (s[0][2] - jm[2]) * (s[1][2] - jm[2]) <= 0.0 && (s[0][2] - s[1][2]).abs() > 1e-9)
        .map(|s| s[0][1] + (s[1][1] - s[0][1]) * (jm[2] - s[0][2]) / (s[1][2] - s[0][2]))
        .filter(|y| (y - jm[1]).abs() < 0.3 * hl_bone)
        .collect();
    ys.sort_by(f32::total_cmp);
    let jaw_depth = match ys.len() {
        0 => nan,
        1..=3 => jm[1] - ys[0],
        _ => ys[1] - ys[0],
    };
    put("E", "lower_jaw_depth", jaw_depth / h);
    // The eye: its vertices' box; the skin's half-width under it at its centre.
    if skin.eye.is_empty() {
        for n in ["eye_diameter_over_length", "eye_out", "eye_centre_over_half_width"] {
            put("E", n, nan);
        }
    } else {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &skin.eye {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let c = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
        let dia = (0..3).map(|k| hi[k] - lo[k]).fold(0.0f32, f32::max);
        let half = skin
            .segments(c, [0.0, 0.0, 1.0])
            .into_iter()
            .flatten()
            .filter(|p| p[0] > 0.0 && (p[1] - c[1]).abs() < 0.25 * dia)
            .map(|p| p[0])
            .fold(0.0f32, f32::max);
        put("E", "eye_diameter_over_length", dia / hl);
        put("E", "eye_out", (hi[0] - half) / h);
        put("E", "eye_centre_over_half_width", c[0] / half);
    }
    // The ear: an erect one's tip is the skin's highest point on the left near the skull, standing
    // clear above the midline's top there. Walk down from it in slices `y = const` until the ear's
    // section joins the skull (its extent jumps by more than a third).
    let tip = skin
        .tris
        .iter()
        .flatten()
        .filter(|p| p[0] > 0.02 * h && p[2] > hd.head[2] - 0.3 * hl_bone && p[2] < hd.head[2] + 0.6 * hl_bone)
        .copied()
        .fold([0.0, f32::MIN, 0.0], |a, p| if p[1] > a[1] { p } else { a });
    let erect = tip[1] > at_z(tip[2]).0 + 0.02 * h;
    let (mut ear_len, mut ear_w, mut ear_sp) = (nan, nan, nan);
    if erect {
        let step = 0.004 * h;
        let (mut c, mut ext) = (tip, 0.0f32);
        let mut y = tip[1] - step;
        let mut base: Option<([f32; 3], f32)> = None;
        while y > tip[1] - 0.6 * h {
            let r = 2.0 * ext.max(0.01 * h) + 0.01 * h;
            let pts: Vec<[f32; 3]> = skin
                .segments([0.0, y, 0.0], [0.0, 1.0, 0.0])
                .into_iter()
                .flatten()
                .filter(|p| p[0] > 0.0 && (p[0] - c[0]).abs() < r && (p[2] - c[2]).abs() < r)
                .collect();
            if pts.is_empty() {
                y -= step;
                continue;
            }
            let (xl, xh) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
            let (zl, zh) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[2]), a.1.max(p[2])));
            let e = (xh - xl).max(zh - zl);
            if ext > 0.02 * h && e > 1.34 * ext {
                break;
            }
            base = Some(([0.5 * (xl + xh), y, 0.5 * (zl + zh)], e));
            c = [0.5 * (xl + xh), y, 0.5 * (zl + zh)];
            ext = e;
            y -= step;
        }
        if let Some((bc, bw)) = base {
            ear_len = len(tip, bc) / h;
            ear_w = bw / (len(tip, bc));
            ear_sp = 2.0 * bc[0] / h;
        }
    }
    put("E", "ear_length", ear_len);
    put("E", "ear_base_width_over_length", ear_w);
    put("E", "ear_base_spacing", ear_sp);

    // B. The limbs, left side, square to each bone: (name, bone, t).
    let lim = |b: &str, t: f32| {
        let b = bone(b);
        section(&skin, lerp_pt(b.head, b.tail, t), norm3(sub3(b.tail, b.head)), 0.12 * h, true)
    };
    let fore_d = if find("front_meta_l").is_some() { "front_meta_l" } else { "front_paw_l" };
    let hind_d = if find("hind_meta_l").is_some() { "hind_meta_l" } else { "hind_paw_l" };
    let rows = [
        ("upper_arm", lim("front_upper_l", 0.5)),
        ("forearm_top", lim("front_lower_l", 0.25)),
        ("forearm_mid", lim("front_lower_l", 0.5)),
        ("wrist", lim(fore_d, 0.1)),
        ("metacarpus", lim(fore_d, 0.5)),
        ("thigh", lim("hind_upper_l", 0.5)),
        ("gaskin_top", lim("hind_lower_l", 0.25)),
        ("gaskin_mid", lim("hind_lower_l", 0.5)),
        ("hock", lim(hind_d, 0.1)),
        ("metatarsus", lim(hind_d, 0.5)),
    ];
    let get = |n: &str| rows.iter().find(|r| r.0 == n).and_then(|r| r.1.as_ref());
    let equiv = |n: &str| get(n).map_or(nan, |s| (s.width * s.depth).sqrt());
    for (n, s) in &rows {
        put("B", &format!("{n}_width"), s.as_ref().map_or(nan, |s| s.width / h));
        put("B", &format!("{n}_depth"), s.as_ref().map_or(nan, |s| s.depth / h));
        put("B", &format!("{n}_girth"), s.as_ref().map_or(nan, |s| ellipse_girth(s.width, s.depth) / h));
        put("B", &format!("{n}_equiv"), equiv(n) / h);
    }
    let aspect = |n: &str| get(n).map_or(nan, |s| s.width / s.depth);
    put("B", "upper_arm_aspect", aspect("upper_arm"));
    put("B", "thigh_aspect", aspect("thigh"));
    put("B", "forearm_top_over_mid", equiv("forearm_top") / equiv("forearm_mid"));
    put("B", "forearm_mid_over_wrist", equiv("forearm_mid") / equiv("wrist"));
    put("B", "gaskin_mid_over_hock", equiv("gaskin_mid") / equiv("hock"));
    put("B", "hock_depth_over_width", get("hock").map_or(nan, |s| s.depth / s.width));
    put("B", "metacarpus_depth_over_width", get("metacarpus").map_or(nan, |s| s.depth / s.width));
    put("B", "thigh_area_over_upper_arm_area", {
        let r = equiv("thigh") / equiv("upper_arm");
        r * r
    });
    let mut prints = Vec::new();
    for (leg, n) in [("fore", "front_paw_l"), ("hind", "hind_paw_l")] {
        let t = bone(n).tail;
        let pts: Vec<&[f32; 3]> = mesh.positions.iter().filter(|p| p[0] > 0.0 && p[1] < 0.02 * h && (p[2] - t[2]).abs() < 0.15 * h).collect();
        let (zl, zh) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[2]), a.1.max(p[2])));
        let (xl, xh) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
        let (l, w) = if pts.is_empty() { (nan, nan) } else { ((zh - zl) / h, (xh - xl) / h) };
        put("B", &format!("{leg}_footprint_length"), l);
        put("B", &format!("{leg}_footprint_width"), w);
        prints.push((l, w));
    }
    put("B", "fore_footprint_length_over_width", prints[0].0 / prints[0].1);
    put("B", "fore_over_hind_footprint_width", prints[0].1 / prints[1].1);

    // F. The tail: the chain root, middle, tip; its end on the mesh beyond the tip bone.
    let (tb, tt) = (bone("tail_base"), bone("tail_tip"));
    let (p0, p1, p2) = (tb.head, tb.tail, tt.tail);
    let dir = norm3(sub3(p2, p1));
    let end = skin
        .tris
        .iter()
        .flatten()
        .filter(|p| dot3(sub3(**p, p2), sub3(**p, p2)) < (0.15 * h) * (0.15 * h))
        .copied()
        .fold(p2, |a, p| if dot3(sub3(p, p2), dir) > dot3(sub3(a, p2), dir) { p } else { a });
    let (l0, l1) = (len(p0, p1), len(p1, p2));
    put("F", "tail_length", (l0 + l1 + dot3(sub3(end, p2), dir).max(0.0)) / h);
    put("F", "tail_tip_y", end[1] / h);
    // Girth at a fraction `s` of the bones' chain (the base at the tail_base bone's 0.2, where the
    // text measured it).
    let tail_at = |s: f32| {
        let d = s * (l0 + l1);
        let (a, b, t) = if d <= l0 { (p0, p1, d / l0) } else { (p1, p2, (d - l0) / l1) };
        section(&skin, lerp_pt(a, b, t), norm3(sub3(b, a)), 0.12 * h, false).map_or(nan, |s| ellipse_girth(s.width, s.depth) / h)
    };
    put("F", "tail_girth_base", tail_at(0.2 * l0 / (l0 + l1)));
    put("F", "tail_girth_mid", tail_at(0.5));
    put("F", "tail_girth_far", tail_at(0.8));
    m
}

/// The mass board (FORM_MEND_FERA section 7, rows B to F) for one kind: every measure, each with
/// `kind section measure ours target_lo target_hi source_value source_ref grade out_by`; and the
/// last line `outside N of M (source K, derived D, estimate E)` over the banded rows. A kind with
/// no rows prints its measures with no targets.
fn mass_board(name: &str, mesh: &MeshData, rig: &specula_model::Rig, h: f32) -> (String, usize, usize) {
    let ours = mass_measures(mesh, rig, h);
    let mut s = String::from("mass\tkind\tsection\tmeasure\tours\ttarget_lo\ttarget_hi\tsource_value\tsource_ref\tgrade\tout_by\n");
    // A band belongs to a kind (ruling 32): each kind reads its own rows only.
    let (mut out, mut all) = (0, 0);
    let mut grades = [0usize; 3];
    let num = |x: f32| if x.is_nan() { "-".to_string() } else if x.is_infinite() { if x > 0.0 { "inf".into() } else { "-inf".into() } } else { format!("{x:.3}") };
    // A band edge keeps its fourth decimal (0.0545), so the band printed is the band held.
    let edge = |x: f32| if x.is_finite() { format!("{x:.4}") } else { num(x) };
    let mats: Vec<&str> = mesh.parts.iter().map(|p| p.material.as_str()).collect();
    s.push_str(&format!("mass_parts\t{name}\t{}\n", mats.join(",")));
    for (sec, m, v) in &ours {
        let row = MASS_BOARD.iter().find(|r| r.0 == name && r.2 == m.as_str());
        let Some(&(_, _, _, lo, hi, src, sref, grade)) = row else {
            s.push_str(&format!("mass\t{name}\t{sec}\t{m}\t{}\t-\t-\t-\t-\t-\t-\n", num(*v)));
            continue;
        };
        let banded = !lo.is_nan();
        let out_by = if !banded || v.is_nan() {
            f32::NAN
        } else if *v < lo {
            v - lo
        } else if *v > hi {
            v - hi
        } else {
            0.0
        };
        if banded {
            all += 1;
            if out_by != 0.0 || out_by.is_nan() {
                out += 1;
                if let Some(i) = ["source", "derived", "estimate"].iter().position(|g| *g == grade) {
                    grades[i] += 1;
                }
            }
        }
        s.push_str(&format!(
            "mass\t{name}\t{sec}\t{m}\t{}\t{}\t{}\t{}\t{sref}\t{grade}\t{}\n",
            num(*v),
            edge(lo),
            edge(hi),
            num(src),
            if banded { num(out_by) } else { "-".to_string() }
        ));
    }
    // Every row of the table must name a measure this board reads (a misspelt row is never silent).
    for r in MASS_BOARD.iter().filter(|r| r.0 == name) {
        assert!(ours.iter().any(|o| o.1 == r.2), "{name}: the mass board has no measure {}", r.2);
    }
    s.push_str(&format!("outside\t{out} of {all}\t(source {}, derived {}, estimate {})\n", grades[0], grades[1], grades[2]));
    (s, out, all)
}

/// The rest posture and the limbs' thickness, for FORM_MEND_FERA: each leg joint's height and
/// place (`z` forward), the included angle at it (180 = straight) and each bone's lean from the
/// vertical (positive = its lower end lies ahead of its upper end); then each leg bone cut square to
/// its own axis at a quarter, a half and three quarters of its length: the cut's width across the
/// body (`x`) and its depth front to back (in the leg's own plane). Fractions of the withers height.
fn rest_posture_numbers(mesh: &MeshData, rig: &specula_model::Rig, h: f32) -> String {
    let bone = |n: &str| rig.bones.iter().find(|b| b.name == n).unwrap_or_else(|| panic!("bone {n}"));
    let deg = |c: f32| dmath::acos(c.clamp(-1.0, 1.0)) * 180.0 / std::f32::consts::PI;
    let mut s = String::from("joint\tleg\tname\ty\tz\tincluded_deg\tbone_below_lean_deg\n");
    // The blade's top (its head; its tail is the shoulder joint), on the kinds with a blade.
    if let Some(b) = rig.bones.iter().find(|b| b.name == "front_blade_l") {
        let d = norm3(sub3(b.tail, b.head));
        let a = deg(-d[1]);
        s.push_str(&format!(
            "joint\tfore\tblade_top\t{:.3}\t{:.3}\t-\t{:.1}\n",
            b.head[1] / h,
            b.head[2] / h,
            if d[2] >= 0.0 { a } else { -a }
        ));
    }
    // Each leg's joints from the top; the low joint (metapodial to digits) only on kinds with one.
    let legs = [
        ("fore", ["front_upper_l", "front_lower_l", "front_meta_l", "front_paw_l"], ["shoulder_joint", "elbow", "wrist", "low"]),
        ("hind", ["hind_upper_l", "hind_lower_l", "hind_meta_l", "hind_paw_l"], ["hip_joint", "stifle", "hock", "low"]),
    ];
    for (leg, names, joint_names) in legs {
        let bs: Vec<_> = names.iter().filter_map(|n| rig.bones.iter().find(|b| b.name == *n)).collect();
        let mut p: Vec<[f32; 3]> = bs.iter().map(|b| b.head).collect();
        p.push(bs[bs.len() - 1].tail);
        let mut labels: Vec<&str> = joint_names[..bs.len()].to_vec();
        labels.push("toe_tip");
        let n = p.len();
        for i in 0..n {
            let inc = if i > 0 && i + 1 < n {
                format!("{:.1}", deg(dot3(norm3(sub3(p[i - 1], p[i])), norm3(sub3(p[i + 1], p[i])))))
            } else {
                "-".to_string()
            };
            let lean = if i + 1 < n {
                let d = norm3(sub3(p[i + 1], p[i]));
                let a = deg(-d[1]);
                format!("{:.1}", if d[2] >= 0.0 { a } else { -a })
            } else {
                "-".to_string()
            };
            s.push_str(&format!("joint\t{leg}\t{}\t{:.3}\t{:.3}\t{inc}\t{lean}\n", labels[i], p[i][1] / h, p[i][2] / h));
        }
        s.push_str(&format!("foot_ahead_of_top_joint\t{leg}\t{:.3}\n", (p[n - 1][2] - p[0][2]) / h));
    }
    // Where the trunk ends, front and back, on the midline (for the foot's place under the point of
    // the shoulder and the point of the buttock).
    let mid = plane_cut(mesh, 0, 0.002 * h);
    let y_lo = 0.35 * h;
    let zmax = mid.iter().filter(|p| p[1] > y_lo && p[2] < bone("neck").head[2] + 0.02 * h).map(|p| p[2]).fold(f32::MIN, f32::max);
    let zmin = mid.iter().filter(|p| p[1] > y_lo && p[2] > bone("tail_base").head[2] - 0.30 * h).map(|p| p[2]).fold(f32::MAX, f32::min);
    s.push_str(&format!("trunk_front_z\t{:.3}\ttrunk_back_z\t{:.3}\n", zmax / h, zmin / h));
    s.push_str("limb\tbone\tt\tcentre_y\twidth_across_x\tdepth_front_back\n");
    let leg_bones = ["front_upper_l", "front_lower_l", "front_meta_l", "front_paw_l", "hind_upper_l", "hind_lower_l", "hind_meta_l", "hind_paw_l"];
    for b in leg_bones.iter().filter_map(|n| rig.bones.iter().find(|b| b.name == *n)) {
        let n = &b.name;
        let u = norm3(sub3(b.tail, b.head));
        // The leg's own plane holds `u` and the long axis `z`; `w` lies in it, square to `u`.
        let w = norm3(cross3([1.0, 0.0, 0.0], u));
        for t in [0.25f32, 0.5, 0.75] {
            let c = [b.head[0] + (b.tail[0] - b.head[0]) * t, b.head[1] + (b.tail[1] - b.head[1]) * t, b.head[2] + (b.tail[2] - b.head[2]) * t];
            let mut xs = (f32::MAX, f32::MIN);
            let mut ws = (f32::MAX, f32::MIN);
            for tri in mesh.indices.as_chunks::<3>().0 {
                let q = [mesh.positions[tri[0] as usize], mesh.positions[tri[1] as usize], mesh.positions[tri[2] as usize]];
                for k in 0..3 {
                    let (a, bb) = (q[k], q[(k + 1) % 3]);
                    let (da, db) = (dot3(sub3(a, c), u), dot3(sub3(bb, c), u));
                    if (da < 0.0) != (db < 0.0) {
                        let f = da / (da - db);
                        let x = [a[0] + (bb[0] - a[0]) * f, a[1] + (bb[1] - a[1]) * f, a[2] + (bb[2] - a[2]) * f];
                        let r = sub3(x, c);
                        if x[0] > 0.0 && dot3(r, r).sqrt() < 0.12 * h {
                            xs = (xs.0.min(x[0]), xs.1.max(x[0]));
                            let wv = dot3(r, w);
                            ws = (ws.0.min(wv), ws.1.max(wv));
                        }
                    }
                }
            }
            s.push_str(&format!("limb\t{n}\t{t:.2}\t{:.3}\t{:.3}\t{:.3}\n", c[1] / h, (xs.1 - xs.0) / h, (ws.1 - ws.0) / h));
        }
    }
    // The foot's print: the extent of the left foot's vertices within 0.02 of the ground.
    for (leg, n) in [("fore", "front_paw_l"), ("hind", "hind_paw_l")] {
        let t = bone(n).tail;
        let pts: Vec<&[f32; 3]> = mesh.positions.iter().filter(|p| p[0] > 0.0 && p[1] < 0.02 * h && (p[2] - t[2]).abs() < 0.15 * h).collect();
        let zr = pts.iter().map(|p| p[2]).fold(f32::MAX, f32::min)..pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
        let xr = pts.iter().map(|p| p[0]).fold(f32::MAX, f32::min)..pts.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        s.push_str(&format!("footprint\t{leg}\tlength_z\t{:.3}\twidth_x\t{:.3}\n", (zr.end - zr.start) / h, (xr.end - xr.start) / h));
    }
    // The whole body's extent (nose to tail tip, ground to ear tip).
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &mesh.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    s.push_str(&format!("extent\tx\t{:.3}\ty_top\t{:.3}\tz_front\t{:.3}\tz_back\t{:.3}\n", (hi[0] - lo[0]) / h, hi[1] / h, hi[2] / h, lo[2] / h));
    s
}

fn write_clay_sheet(dir: &Path, name: &str) {
    let (mesh, rig, h) = build_clay(name);
    let views = ortho_views();
    let (tw, th) = (720usize, 540usize);
    // One scale for every view: the largest projected extent fits 86% of the tile.
    let mut px_per_m = f32::INFINITY;
    for v in &views {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for &p in &mesh.positions {
            let q = [dot3(p, v.right), dot3(p, v.up)];
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let room_v = if v.ground { 0.80 } else { 0.86 };
        px_per_m = px_per_m.min(0.90 * tw as f32 / (hi[0] - lo[0]).max(1e-3)).min(room_v * th as f32 / (hi[1] - lo[1]).max(1e-3));
    }
    let mut canvas = Canvas::new(tw * 3, th * 2);
    for (i, v) in views.iter().enumerate() {
        let tile = render_clay_ortho(&mesh, &rig, v, tw, th, px_per_m, &format!("{} {}", name.replace('_', " "), v.label), None);
        canvas.blit_tile((i % 3) * tw, (i / 3) * th, tw, th, &tile);
    }
    let png = encode_rgba8_threads(canvas.w as u32, canvas.h as u32, &canvas.rgba, Level::Fastest, 1);
    std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
    std::fs::write(dir.join(format!("{name}.tsv")), clay_numbers(name, &mesh, &rig, h)).unwrap();

    // Close views: the head (side, front, three-quarter) and the left fore and hind legs.
    let bone = |n: &str| rig.bones.iter().find(|b| b.name == n).unwrap_or_else(|| panic!("{name}: bone {n}"));
    let mid = |a: [f32; 3], b: [f32; 3]| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
    let hb = bone("head");
    let head_c = mid(hb.head, hb.tail);
    let head_len = dot3(sub3(hb.tail, hb.head), sub3(hb.tail, hb.head)).sqrt();
    let head_s = 0.50 * th as f32 / head_len.max(1e-3);
    let fu = bone("front_upper_l");
    let fp = bone("front_paw_l");
    let hu = bone("hind_upper_l");
    let hp = bone("hind_paw_l");
    let leg_s = 0.80 * th as f32 / (fu.head[1] + 0.08 * h as f32).max(1e-3);
    let fore_c = [fu.head[0], 0.5 * (fu.head[1] + 0.06 * h as f32), 0.5 * (fu.head[2] + fp.tail[2])];
    let hind_c = [hu.head[0], 0.5 * (hu.head[1] + 0.06 * h as f32), 0.5 * (hu.head[2] + hp.tail[2])];
    let paw_c = [fp.tail[0], 0.05 * h as f32, fp.tail[2] - 0.03 * h as f32];
    let side = &views[0];
    let front = &views[1];
    let back = &views[2];
    let top = &views[3];
    let tq = &views[4];
    // The neck and shoulders from above, centred between the withers and the back of the skull.
    let nb = bone("neck");
    let neck_c = [0.0, nb.head[1], 0.5 * (fu.head[2] + hb.head[2])];
    let neck_s = 0.80 * th as f32 / ((hb.head[2] - fu.head[2]).abs() + 0.5 * h as f32).max(1e-3);
    // The hind legs from behind, from the hips to the ground.
    let rear_c = [0.0, 0.5 * (hu.head[1] + 0.06 * h as f32), hu.head[2]];
    let close: [(&OrthoView, f32, [f32; 3], &str); 9] = [
        (side, head_s, head_c, "HEAD SIDE"),
        (front, head_s, head_c, "HEAD FRONT"),
        (top, head_s, head_c, "HEAD TOP"),
        (tq, head_s, head_c, "HEAD 3/4"),
        (top, neck_s, neck_c, "NECK TOP"),
        (back, leg_s, rear_c, "HIND LEGS BACK"),
        (side, leg_s, fore_c, "FORE LEG SIDE"),
        (side, leg_s, hind_c, "HIND LEG SIDE"),
        (tq, 2.6 * leg_s, paw_c, "FORE PAW 3/4"),
    ];
    let mut canvas = Canvas::new(tw * 3, th * 3);
    for (i, (v, s, c, lab)) in close.iter().enumerate() {
        let tile = render_clay_ortho(&mesh, &rig, v, tw, th, *s, &format!("{} {lab}", name.replace('_', " ")), Some(*c));
        canvas.blit_tile((i % 3) * tw, (i / 3) * th, tw, th, &tile);
    }
    let png = encode_rgba8_threads(canvas.w as u32, canvas.h as u32, &canvas.rgba, Level::Fastest, 1);
    std::fs::write(dir.join(format!("{name}_close.png")), png).unwrap();
}

/// All eighteen kinds in clay, side and three-quarter, one sheet each, at one scale per tile.
fn write_clay_all(dir: &Path) {
    let views = ortho_views();
    let (tw, th) = (400usize, 300usize);
    for (file, pick) in [("all_side.png", 0usize), ("all_three_quarter.png", 4usize), ("all_front.png", 1usize)] {
        let mut canvas = Canvas::new(tw * 6, th * 3);
        for (i, &name) in ALL_SPECIES.iter().enumerate() {
            let (mesh, rig, _) = build_clay(name);
            let v = &views[pick];
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for &p in &mesh.positions {
                let q = [dot3(p, v.right), dot3(p, v.up)];
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            let s = (0.90 * tw as f32 / (hi[0] - lo[0]).max(1e-3)).min(0.78 * th as f32 / (hi[1] - lo[1]).max(1e-3));
            let tile = render_clay_ortho(&mesh, &rig, v, tw, th, s, &name.replace('_', " "), None);
            canvas.blit_tile((i % 6) * tw, (i / 6) * th, tw, th, &tile);
        }
        let png = encode_rgba8_threads(canvas.w as u32, canvas.h as u32, &canvas.rgba, Level::Fastest, 1);
        std::fs::write(dir.join(file), png).unwrap();
    }
}

#[test]
fn render_fera_clay_views_when_requested() {
    let Ok(val) = std::env::var("SPECULA_FERA_CAPTURES") else {
        return;
    };
    if val.trim().is_empty() {
        return;
    }
    let dir = PathBuf::from(val);
    std::fs::create_dir_all(&dir).unwrap();
    // `SPECULA_FERA_KINDS=leopard,bear` draws other kinds' sheets as well.
    let more = std::env::var("SPECULA_FERA_KINDS").unwrap_or_default();
    for name in ["grey_wolf", "horse", "lion"].into_iter().chain(more.split(',').map(str::trim).filter(|s| ALL_SPECIES.contains(s))) {
        write_clay_sheet(&dir, name);
    }
    if std::env::var("SPECULA_FERA_ALL").is_ok_and(|v| v == "1") {
        write_clay_all(&dir);
    }
}
