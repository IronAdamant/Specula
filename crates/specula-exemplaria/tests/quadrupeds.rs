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
                    problems.push(format!("{name} seed {seed:?} LOD {li}: {} turned faces", inv.count));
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
            for side in ["l", "r"] {
                let fu = blen(&format!("front_upper_{side}"));
                let fl = blen(&format!("front_lower_{side}"));
                let fp = blen(&format!("front_paw_{side}"));
                let fl_got = fu + fl + fp;
                let hu = blen(&format!("hind_upper_{side}"));
                let hl = blen(&format!("hind_lower_{side}"));
                let hp = blen(&format!("hind_paw_{side}"));
                let hl_got = hu + hl + hp;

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
                // Samuels 2013 C1 §1.13a Canis lupus (n=30): H 212.12, R 210.94, MC3 89.29 (sum 512.35);
                // F 229.54, T 233.71, MT3 98.57 (sum 561.82).
                let fu = blen("front_upper_l");
                let fl = blen("front_lower_l");
                let fp = blen("front_paw_l");
                let hu = blen("hind_upper_l");
                let hl = blen("hind_lower_l");
                let hp = blen("hind_paw_l");
                check("wolf_R/H_vs_C1_1_13", fl / fu, 210.94 / 212.12, 0.010);
                check("wolf_T/F_vs_C1_1_13", hl / hu, 233.71 / 229.54, 0.010);
                check("wolf_MC3_share_vs_C1_1_13", fp / (fu + fl + fp), 89.29 / 512.35, 0.010);
                check("wolf_MT3_share_vs_C1_1_13", hp / (hu + hl + hp), 98.57 / 561.82, 0.010);
                check("wolf_hind/fore_vs_C1_1_13", (hu + hl + hp) / (fu + fl + fp), 561.82 / 512.35, 0.010);
            }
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
        let fu = blen("front_upper_l");
        let fl = blen("front_lower_l");
        let fp = blen("front_paw_l");
        let hu = blen("hind_upper_l");
        let hl = blen("hind_lower_l");
        let hp = blen("hind_paw_l");
        (fu, fl, fp, hu, hl, hp, x, model)
    };
    let check_close = |who: &str, got: f64, want: f64, tol: f64| {
        let err = (got - want).abs() / want.max(1e-9);
        assert!(err <= tol, "{who}: built {got:.4} vs primary {want:.4} (err {:.2}% > {:.2}%)", err * 100.0, tol * 100.0);
    };

    // 1. grey_wolf: Samuels et al. 2013 C1 §1.13a (n=30, unified specimen set; N8).
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("grey_wolf");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("grey_wolf H share (C1 1.13a)", fu / ft, 212.12 / 512.35, 0.015);
    check_close("grey_wolf R share (C1 1.13a)", fl / ft, 210.94 / 512.35, 0.015);
    check_close("grey_wolf MC3 share (C1 1.13a)", fp / ft, 89.29 / 512.35, 0.015);
    check_close("grey_wolf F share (C1 1.13a)", hu / ht, 229.54 / 561.82, 0.015);
    check_close("grey_wolf T share (C1 1.13a)", hl / ht, 233.71 / 561.82, 0.015);
    check_close("grey_wolf MT3 share (C1 1.13a)", hp / ht, 98.57 / 561.82, 0.015);
    check_close("grey_wolf HLL/FLL (C1 1.13a)", ht / ft, 561.82 / 512.35, 0.015);

    // 2. lion: Samuels, Meachen & Sakai 2013 C1 §1.13a (Panthera leo: H 304.84, R 280.56, MC3 106.83; F 324.13, T 286.84, MT3 115.42).
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("lion");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("lion H share (C1 1.13a)", fu / ft, 304.84 / 692.23, 0.015);
    check_close("lion R share (C1 1.13a)", fl / ft, 280.56 / 692.23, 0.015);
    check_close("lion MC3 share (C1 1.13a)", fp / ft, 106.83 / 692.23, 0.015);
    check_close("lion F share (C1 1.13a)", hu / ht, 324.13 / 726.39, 0.015);
    check_close("lion T share (C1 1.13a)", hl / ht, 286.84 / 726.39, 0.015);
    check_close("lion MT3 share (C1 1.13a)", hp / ht, 115.42 / 726.39, 0.015);

    // 3. tiger: Meachen-Samuels C1 §1.13b (n=11: H 307.3, R 262.9, MC3 108.6) & Day & Jayne 2007 C1 §1.4.
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("tiger");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("tiger H share (C1 1.13b)", fu / ft, 307.3 / 678.8, 0.015);
    check_close("tiger R share (C1 1.13b)", fl / ft, 262.9 / 678.8, 0.015);
    check_close("tiger F/T (C1 1.4)", hu / hl, 34.2 / 38.2, 0.020);
    check_close("tiger HLL/FLL (C1 1.4)", ht / ft, 81.0 / 68.0, 0.015);

    // 4. leopard: Meachen-Samuels C1 §1.13b (n=11: H 217.7, R 184.6, MC3 71.1) & Day & Jayne 2007 C1 §1.4 (F 31.5, T 37.7, MT 19.4).
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("leopard");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("leopard H share (C1 1.13b)", fu / ft, 217.7 / 473.4, 0.015);
    check_close("leopard R share (C1 1.13b)", fl / ft, 184.6 / 473.4, 0.015);
    check_close("leopard F share (C1 1.4)", hu / ht, 31.5 / 88.6, 0.015);
    check_close("leopard T share (C1 1.4)", hl / ht, 37.7 / 88.6, 0.015);
    check_close("leopard F/T (C1 1.4)", hu / hl, 31.5 / 37.7, 0.020);

    // 5. bear: Samuels et al. 2013 C1 §1.13a (Ursus arctos: H 330.65, R 277.55, MC3 76.76; F 386.06, T 290.40, MT3 77.29).
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("bear");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("bear H share (C1 1.13a)", fu / ft, 330.65 / 684.96, 0.015);
    check_close("bear R share (C1 1.13a)", fl / ft, 277.55 / 684.96, 0.015);
    check_close("bear MC3 share (C1 1.13a)", fp / ft, 76.76 / 684.96, 0.015);
    check_close("bear F share (C1 1.13a)", hu / ht, 386.06 / 753.75, 0.015);
    check_close("bear T share (C1 1.13a)", hl / ht, 290.40 / 753.75, 0.015);
    check_close("bear MT3 share (C1 1.13a)", hp / ht, 77.29 / 753.75, 0.015);

    // 6. house_cat: Day & Jayne 2007 Table 3 C1 §1.3 (Felis catus: H 36.8, R 34.2, MC 14.6; F 34.7, T 32.4, MT 22.1).
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("house_cat");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("house_cat H share (C1 1.3)", fu / ft, 36.8 / 85.6, 0.015);
    check_close("house_cat R share (C1 1.3)", fl / ft, 34.2 / 85.6, 0.015);
    check_close("house_cat MC share (C1 1.3)", fp / ft, 14.6 / 85.6, 0.015);
    check_close("house_cat F share (C1 1.3)", hu / ht, 34.7 / 89.2, 0.015);
    check_close("house_cat T share (C1 1.3)", hl / ht, 32.4 / 89.2, 0.015);
    check_close("house_cat MT share (C1 1.3)", hp / ht, 22.1 / 89.2, 0.015);

    // 7. horse: Moller 2017 C1 §1.5 (Equus caballus n=194: H 30.85, R 37.24, MC 31.03; F 42.16, T 46.22, MT 37.74)
    //    and C11 thoracic width/depth aspect (< 1.0, laterally compressed cursorial equine ribcage).
    let (fu, fl, fp, hu, hl, hp, x_horse, _) = rig_lens("horse");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("horse H share (C1 1.5)", fu / ft, 30.85 / 99.12, 0.015);
    check_close("horse R share (C1 1.5)", fl / ft, 37.24 / 99.12, 0.015);
    check_close("horse MC share (C1 1.5)", fp / ft, 31.03 / 99.12, 0.015);
    check_close("horse F share (C1 1.5)", hu / ht, 42.16 / 126.12, 0.015);
    check_close("horse T share (C1 1.5)", hl / ht, 46.22 / 126.12, 0.015);
    check_close("horse MT share (C1 1.5)", hp / ht, 37.74 / 126.12, 0.015);
    let horse_cw_cd = x_horse.specimen.get("chest_width") / x_horse.specimen.get("chest_depth");
    assert!((0.50..=0.75).contains(&horse_cw_cd), "horse thoracic W/D {horse_cw_cd:.3} outside C11 deep cursorial chest band");

    // 8. dog: Humphries et al. 2020 Table S5 Labrador (H 30.52, R 36.95, MC 11.42; F 35.47, T 33.56, MT 18.79)
    //    and Thuller et al. 2015 body/withers = 1.19 (R7-2A Q1).
    let (fu, fl, fp, hu, hl, hp, x_dog, _) = rig_lens("dog");
    let (ft, ht) = (fu + fl + fp, hu + hl + hp);
    check_close("dog H share (R7-5 X13)", fu / ft, 30.52 / 78.89, 0.015);
    check_close("dog R share (R7-5 X13)", fl / ft, 36.95 / 78.89, 0.015);
    check_close("dog F share (R7-5 X13)", hu / ht, 35.47 / 87.82, 0.015);
    check_close("dog T share (R7-5 X13)", hl / ht, 33.56 / 87.82, 0.015);
    check_close("dog body/withers (R7-2A Q1)", x_dog.specimen.get("body_length") / x_dog.specimen.size.value, 1.19, 0.020);

    // 9. rat: Prodinger et al. 2018 C1 §1.11 (Rattus norvegicus n=20: F 38.9, T 41.8) & Kilbourne 2013 HLL/FLL = 9.8/8.6.
    let (fu, fl, fp, hu, hl, hp, _, _) = rig_lens("rat");
    check_close("rat F/T (C1 1.11)", hu / hl, 38.9 / 41.8, 0.015);
    check_close("rat HLL/FLL (C1 1.11)", (hu + hl + hp) / (fu + fl + fp), 9.8 / 8.6, 0.015);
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
            let set = AnimSet::load(anims, skel).unwrap_or_else(|e| panic!("{name} seed {seed:?} anims: {e}\n{anims}"));

            let mut checked_loco = 0usize;
            for (cid, clip) in set.clips() {
                let report = check_clip(&set, name, cid, &rules, Some(&model.lods[0]));
                for m in report.failures() {
                    problems.push(format!(
                        "{name} seed {seed:?} clip '{}': {}={:.4} (limit {:.4}, detail={:?})",
                        clip.name, m.check, m.value, m.limit, m.detail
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
