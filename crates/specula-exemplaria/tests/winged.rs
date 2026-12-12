//! Integration tests for Stage W (`winged`: dragon, wyvern, bat, griffin) plan, kinds,
//! C4 wing loading & aspect ratio scaling, watertight geometry across LOD0/LOD1/LOD2,
//! Wave 0 `"body": "auto"` leg auto-detection, full motion checks, and env-gated deterministic
//! `dmath`-only CPU PNG visual captures (`SPECULA_P5_CAPTURES`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use specula_anim::blend::{self, Base};
use specula_anim::checks::{check_clip, MotionRules};
use specula_anim::set::AnimSet;
use specula_anim::skeleton::Skeleton;
use specula_anim::skin::skin_into;
use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::hash::StableHasher;
use specula_core::png::encode_rgba8_threads;
use specula_core::Json;
use specula_exemplaria::{expand, library, resolve, AsNamed, Expansion, Kind, Resolved, Roles};
use specula_model::{build, Bone, BuildParams, MeshData, Rig, Style};

const WINGED_KINDS: [&str; 4] = ["dragon", "wyvern", "bat", "griffin"];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

fn style_for_kind(res: &Resolved) -> Style {
    let mut mats = Vec::new();
    for r in res.plan.roles() {
        let hex = res.kind.roles.get(r.name).map(String::as_str).unwrap_or(r.hint);
        mats.push(format!(r#""{}": {{ "color": "{}" }}"#, r.name, hex));
    }
    let text = format!(r#"{{ "style": "winged_test", "materials": {{ {} }} }}"#, mats.join(", "));
    Style::parse(&text).unwrap()
}

fn build_kind(name: &str, seed: Option<u64>) -> (Resolved, Expansion, specula_model::Model) {
    let entry = library::entry(name).unwrap_or_else(|| panic!("missing built-in kind '{name}'"));
    let resolved = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}' failed: {e}"));
    let style = style_for_kind(&resolved);
    let expanded = expand(&resolved, seed, &ByStyle(&style), &entry.from())
        .unwrap_or_else(|e| panic!("expand '{name}' seed {seed:?} failed: {e}"));
    let model = build(&expanded.recipe, &BuildParams::new(&style))
        .unwrap_or_else(|e| panic!("build '{name}' seed {seed:?} failed: {e}"));
    (resolved, expanded, model)
}

fn fact(exp: &Expansion, name: &str) -> f64 {
    exp.facts
        .iter()
        .find(|(k, _, _)| k == name)
        .unwrap_or_else(|| panic!("missing fact '{name}' in {:?}", exp.facts))
        .1
}

/// Checks closed-shell consistency on `mesh`: returns `(open_edges, inconsistent_edges, inverted_components)`.
fn check_watertight_and_orientation(mesh: &MeshData) -> (usize, usize, usize) {
    let q = |v: f32| dmath::round(v * 20_000.0) as i64;
    let qpos = |idx: u32| -> [i64; 3] {
        let p = mesh.positions[idx as usize];
        [q(p[0]), q(p[1]), q(p[2])]
    };
    let mut pos_id: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let mut vmap = Vec::with_capacity(mesh.positions.len());
    for i in 0..mesh.positions.len() {
        let k = qpos(i as u32);
        let next = pos_id.len();
        let id = *pos_id.entry(k).or_insert(next);
        vmap.push(id);
    }

    let mut edges: BTreeMap<(usize, usize), (usize, usize, Vec<usize>)> = BTreeMap::new();
    let n_tris = mesh.indices.len() / 3;
    let mut tri_verts = Vec::with_capacity(n_tris);
    for t in 0..n_tris {
        let (i0, i1, i2) = (mesh.indices[3 * t], mesh.indices[3 * t + 1], mesh.indices[3 * t + 2]);
        let (a, b, c) = (vmap[i0 as usize], vmap[i1 as usize], vmap[i2 as usize]);
        tri_verts.push((i0, i1, i2));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u == v {
                continue;
            }
            let (lo, hi, fwd) = if u < v { (u, v, true) } else { (v, u, false) };
            let entry = edges.entry((lo, hi)).or_insert_with(|| (0, 0, Vec::new()));
            if fwd {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
            entry.2.push(t);
        }
    }

    let mut open = 0usize;
    let mut inconsistent = 0usize;
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_tris];
    for &(fwd, bwd, ref tris) in edges.values() {
        if fwd + bwd != 2 {
            open += 1;
        } else if fwd != 1 || bwd != 1 {
            inconsistent += 1;
        }
        if tris.len() >= 2 {
            for w in tris.windows(2) {
                adj[w[0]].push(w[1]);
                adj[w[1]].push(w[0]);
            }
        }
    }

    let mut seen = vec![false; n_tris];
    let mut inverted = 0usize;
    for start in 0..n_tris {
        if seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut vol6 = 0.0f64;
        while let Some(t) = stack.pop() {
            let (i0, i1, i2) = tri_verts[t];
            let p0 = mesh.positions[i0 as usize].map(f64::from);
            let p1 = mesh.positions[i1 as usize].map(f64::from);
            let p2 = mesh.positions[i2 as usize].map(f64::from);
            let cx = p1[1] * p2[2] - p1[2] * p2[1];
            let cy = p1[2] * p2[0] - p1[0] * p2[2];
            let cz = p1[0] * p2[1] - p1[1] * p2[0];
            vol6 += p0[0] * cx + p0[1] * cy + p0[2] * cz;
            for &nb in &adj[t] {
                if !seen[nb] {
                    seen[nb] = true;
                    stack.push(nb);
                }
            }
        }
        if vol6 <= 0.0 {
            inverted += 1;
        }
    }

    (open, inconsistent, inverted)
}

/// Picks `[smallest, mean, largest]` seeds from `0..64` by drawn `size.value`.
fn extreme_seeds(name: &str) -> [Option<u64>; 3] {
    let entry = library::entry(name).unwrap_or_else(|| panic!("missing kind '{name}'"));
    let res = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}' failed: {e}"));
    let (mut min_s, mut min_v) = (0u64, f64::INFINITY);
    let (mut max_s, mut max_v) = (0u64, f64::NEG_INFINITY);
    for s in 0..64u64 {
        let v = res.draw(Some(s)).size.value;
        if v < min_v {
            min_v = v;
            min_s = s;
        }
        if v > max_v {
            max_v = v;
            max_s = s;
        }
    }
    assert!(min_v < max_v, "{name}: extreme seeds failed to vary size ({min_v} vs {max_v})");
    [Some(min_s), None, Some(max_s)]
}

fn bone_of<'a>(rig: &'a Rig, name: &str) -> &'a Bone {
    let idx = rig.find(name).unwrap_or_else(|| panic!("missing bone '{name}' in rig"));
    &rig.bones[idx]
}

fn bone_len(rig: &Rig, name: &str) -> f64 {
    let b = bone_of(rig, name);
    let dx = f64::from(b.tail[0]) - f64::from(b.head[0]);
    let dy = f64::from(b.tail[1]) - f64::from(b.head[1]);
    let dz = f64::from(b.tail[2]) - f64::from(b.head[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn assert_rel_close(label: &str, got: f64, want: f64, max_rel: f64) {
    let rel = (got - want).abs() / want.max(1e-9);
    assert!(
        rel <= max_rel,
        "{label}: got {got:.5}, want {want:.5} (rel err {:.2}% > {:.2}%)",
        rel * 100.0,
        max_rel * 100.0
    );
}

fn assert_gait_checks_ran(report: &specula_anim::checks::Report, label: &str) {
    for check_name in ["footfalls", "stride"] {
        assert!(
            !report.skipped.iter().any(|s| s.starts_with(check_name)),
            "{label}: '{check_name}' was skipped: {:?}",
            report.skipped
        );
        let found = report.checks.iter().find(|c| c.check == check_name);
        let c = found.unwrap_or_else(|| panic!("{label}: missing '{check_name}' check in report:\n{report:#?}"));
        assert!(c.passed && !c.exempt, "{label}: '{check_name}' did not pass cleanly: {c:#?}");
    }
}

#[test]
fn all_four_winged_kinds_resolve_and_draw_uniquely_across_32_seeds() {
    for name in WINGED_KINDS {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing kind '{name}'"));
        let res = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}' failed: {e}"));
        let mut hashes = BTreeSet::new();
        let mut spans = BTreeSet::new();
        for seed in 0..32u64 {
            let exp = expand(&res, Some(seed), &AsNamed, &entry.from())
                .unwrap_or_else(|e| panic!("expand '{name}' seed {seed} failed: {e}"));
            let mut h = StableHasher::with_seed(0x5735);
            h.write_str(&exp.recipe);
            h.write_str(exp.anims.as_deref().unwrap_or(""));
            hashes.insert(h.finish());
            spans.insert(dmath::round_f64(exp.specimen.get("wingspan") * 1000.0) as i64);
        }
        assert_eq!(hashes.len(), 32, "kind '{name}' should yield 32 unique specimens across seeds 0..32");
        assert!(spans.len() >= 16, "kind '{name}' should vary wingspan meaningfully across seeds");
    }

    // Explicit multi-seed dragon variation check (body length, span, tail and horns all vary).
    let dragon = library::entry("dragon").unwrap().resolved().unwrap();
    let s1 = dragon.draw(Some(1));
    let s7 = dragon.draw(Some(7));
    let s42 = dragon.draw(Some(42));
    assert_ne!(s1.get("wingspan"), s7.get("wingspan"));
    assert_ne!(s7.get("wingspan"), s42.get("wingspan"));
    assert_ne!(s1.get("horn_or_ear_length"), s42.get("horn_or_ear_length"));
}

#[test]
fn all_four_winged_kinds_build_watertight_across_lod0_lod1_lod2() {
    for name in WINGED_KINDS {
        for seed in extreme_seeds(name) {
            let (_, _, model) = build_kind(name, seed);
            assert_eq!(model.open_edges, 0, "{name} seed {seed:?}: open_edges = {}", model.open_edges);
            assert!(model.lods.len() >= 3, "{name}: expected LOD0/LOD1/LOD2, got {}", model.lods.len());
            for (li, lod) in model.lods.iter().take(3).enumerate() {
                assert!(lod.triangle_count() > 80, "{name} seed {seed:?} LOD{li} too few tris: {}", lod.triangle_count());
                let (open, inconsistent, inverted) = check_watertight_and_orientation(lod);
                assert_eq!(open, 0, "{name} seed {seed:?} LOD{li}: {open} open edges");
                assert_eq!(inconsistent, 0, "{name} seed {seed:?} LOD{li}: {inconsistent} inconsistent/turned edges");
                assert_eq!(inverted, 0, "{name} seed {seed:?} LOD{li}: {inverted} inverted closed shells");
            }
            let lod0 = &model.lods[0];
            assert!(lod0.triangle_count() < 30_000, "{name} LOD0 too dense: {}", lod0.triangle_count());
            assert!(
                model.lods[1].triangle_count() <= lod0.triangle_count()
                    && model.lods[2].triangle_count() <= model.lods[1].triangle_count(),
                "{name} seed {seed:?}: expected non-increasing LOD triangle counts ({}, {}, {})",
                lod0.triangle_count(),
                model.lods[1].triangle_count(),
                model.lods[2].triangle_count(),
            );

            let rig = model.rig.as_ref().unwrap_or_else(|| panic!("{name} missing rig"));
            assert!(lod0.is_skinned(), "{name} LOD0 must be skinned");
            for (vi, (j, w)) in lod0.joints.iter().zip(&lod0.weights).enumerate() {
                let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
                assert_eq!(sum, 255, "{name} vertex {vi} skin weights sum to {sum} != 255");
                for (&bi, &wi) in j.iter().zip(w) {
                    if wi > 0 {
                        assert!((bi as usize) < rig.bones.len(), "{name} vertex {vi} joint {bi} out of bounds");
                    }
                }
            }
            assert!(
                f64::from(model.bounds.min[1]).abs() < 0.001,
                "{name} seed {seed:?} grounding drift: min_y = {}",
                model.bounds.min[1]
            );
        }
        // Also verify all 32 box_creature seeds (`s * 7_919 + 1`) stay within 1 mm of y = 0.
        let (mut lo_y, mut hi_y) = (f64::INFINITY, f64::NEG_INFINITY);
        for s in 0..32u64 {
            let seed = s * 7_919 + 1;
            let (_, _, model) = build_kind(name, Some(seed));
            let y = f64::from(model.bounds.min[1]);
            lo_y = lo_y.min(y);
            hi_y = hi_y.max(y);
        }
        assert!(
            lo_y > -0.001 && hi_y < 0.001,
            "{name} 32-seed grounding range [{lo_y:.6}, {hi_y:.6}] exceeds +/-1 mm"
        );
    }
}

#[test]
fn winged_rig_bones_match_kind_numbers_within_one_percent() {
    for name in WINGED_KINDS {
        for seed in extreme_seeds(name) {
            let (res, exp, model) = build_kind(name, seed);
            let rig = model.rig.as_ref().expect("rig");
            let spec = &exp.specimen;
            let six_limb = res.kind.options.get("layout").map(String::as_str) != Some("four_limb");
            let feathered = res.kind.options.get("wing_style").map(String::as_str) == Some("feathered");

            // Every trunk station must use real superellipse exponents (1.6..=4.0).
            if seed.is_none() {
                let doc = Json::parse(&exp.recipe).unwrap_or_else(|e| panic!("{name}: invalid recipe JSON: {e}"));
                let trunk = doc
                    .get("parts")
                    .and_then(Json::as_array)
                    .and_then(|parts| parts.first())
                    .and_then(|p| p.get("shape"))
                    .and_then(|s| s.get("plan"))
                    .and_then(|pl| pl.get("trunk"))
                    .and_then(Json::as_array)
                    .unwrap_or_else(|| panic!("{name}: missing parts[0].shape.plan.trunk"));
                for (i, row) in trunk.iter().enumerate() {
                    let sq = row
                        .get("square")
                        .and_then(Json::as_f64)
                        .unwrap_or_else(|| panic!("{name} trunk[{i}] missing square"));
                    assert!((1.6..=4.0).contains(&sq), "{name} trunk[{i}] square {sq} outside 1.6..=4.0");
                }
            }

            let leg_l = spec.get("leg_length");
            let femur_sh = spec.get("femur_share");
            let meta_sh = spec.get("metapodial_share");
            let tibia_sh = (1.0 - femur_sh - meta_sh).max(0.15);
            let (hu, hl, hm) = if six_limb {
                ("hind_upper_l", "hind_lower_l", "hind_metatarsal_l")
            } else {
                ("thigh_l", "shin_l", "tarsus_l")
            };
            let l_fe = bone_len(rig, hu);
            let l_ti = bone_len(rig, hl);
            let l_me = bone_len(rig, hm);
            assert_rel_close(&format!("{name} {seed:?} {hu}"), l_fe, leg_l * femur_sh, 0.01);
            assert_rel_close(&format!("{name} {seed:?} {hl}"), l_ti, leg_l * tibia_sh, 0.01);
            assert_rel_close(&format!("{name} {seed:?} {hm}"), l_me, leg_l * meta_sh, 0.01);
            assert_rel_close(&format!("{name} {seed:?} hind leg sum"), l_fe + l_ti + l_me, leg_l, 0.01);

            if six_limb {
                let fore_sum = bone_len(rig, "front_upper_l")
                    + bone_len(rig, "front_lower_l")
                    + bone_len(rig, "front_metacarpal_l");
                assert_rel_close(&format!("{name} {seed:?} foreleg sum"), fore_sum, leg_l, 0.01);
            }

            let neck_sum = bone_len(rig, "neck_0") + bone_len(rig, "neck_1");
            assert_rel_close(&format!("{name} {seed:?} neck_length"), neck_sum, spec.get("neck_length"), 0.01);
            assert_rel_close(&format!("{name} {seed:?} head_length"), bone_len(rig, "head"), spec.get("head_length"), 0.01);

            let tail_sum = bone_len(rig, "tail_0") + bone_len(rig, "tail_1") + bone_len(rig, "tail_2");
            assert_rel_close(&format!("{name} {seed:?} tail_length"), tail_sum, spec.get("tail_length"), 0.01);

            let wingspan = spec.get("wingspan");
            let tip_l = bone_of(rig, "wing_tip_l");
            let tip_r = bone_of(rig, "wing_tip_r");
            assert_rel_close(
                &format!("{name} {seed:?} wingspan tip-to-tip"),
                2.0 * f64::from(tip_l.tail[0]),
                wingspan,
                0.01,
            );
            assert!((f64::from(tip_l.tail[0]) + f64::from(tip_r.tail[0])).abs() < 0.0005);

            if feathered {
                let sh_x = f64::from(bone_of(rig, "wing_upper_l").head[0]);
                let wing_half = (0.5 * wingspan - sh_x).max(0.45 * spec.get("body_length"));
                let wing_sum = bone_len(rig, "wing_upper_l") + bone_len(rig, "wing_lower_l") + bone_len(rig, "wing_tip_l");
                assert_rel_close(&format!("{name} {seed:?} wing_half bone sum"), wing_sum, wing_half, 0.01);
            } else {
                let d3_got = bone_len(rig, "wing_tip_l") / bone_len(rig, "wing_lower_l").max(1e-6);
                assert_rel_close(&format!("{name} {seed:?} digit3_ratio LD3/FL"), d3_got, spec.get("digit3_ratio"), 0.01);
            }
        }
    }
}

#[test]
fn winged_aerodynamics_match_c4_wing_loading_and_aspect_ratio() {
    let mut q_by_kind = BTreeMap::new();
    let mut f_by_kind = BTreeMap::new();
    for name in WINGED_KINDS {
        let (_, exp, _) = build_kind(name, None);
        let ar = fact(&exp, "aspect_ratio");
        let q = fact(&exp, "wing_loading_n_m2");
        let hz = fact(&exp, "pennycuick_hz");
        let span = fact(&exp, "wingspan");
        let area = fact(&exp, "wing_area");
        assert!((ar - span * span / area).abs() < 0.05, "{name}: AR {ar} vs b^2/S");

        match name {
            "bat" => {
                assert!((6.0..=12.0).contains(&ar), "bat AR {ar} outside C4 3.1");
                assert!((15.0..=45.0).contains(&q), "bat Q {q} N/m2 outside C4 3.1");
                assert!((4.5..=9.5).contains(&hz), "bat Pennycuick {hz} Hz out of range");
            }
            "griffin" => {
                assert!((5.5..=8.0).contains(&ar), "griffin AR {ar} outside soaring C4 5 / C3 2.1");
                assert!((70.0..=155.0).contains(&q), "griffin Q {q} N/m2 outside soaring range");
            }
            "wyvern" => {
                assert!((7.3..=11.5).contains(&ar), "wyvern AR {ar} outside C4 3.2 pterosaur cluster");
                assert!((100.0..=190.0).contains(&q), "wyvern Q {q} N/m2 outside C4 3.2");
            }
            "dragon" => {
                assert!((7.0..=10.5).contains(&ar), "dragon AR {ar} outside C4 3.2 Quetzalcoatlus band");
                assert!(
                    (120.0..=specula_exemplaria::plans::winged::C4_MAX_WING_LOADING).contains(&q),
                    "dragon Q {q} N/m2 exceeds C4 Witton 2008 223.7 N/m2 ceiling"
                );
                assert!((0.7..=1.8).contains(&hz), "dragon Pennycuick {hz} Hz out of giant-flyer range");
            }
            _ => unreachable!(),
        }
        // N9: Built `wing_area` fact must match drawn `wing_area` exactly (zero silent floor inflation).
        let drawn_area = exp.specimen.get("wing_area");
        let drawn_mass = exp.specimen.get("mass_kg");
        assert!(
            (area - drawn_area).abs() < 1e-4,
            "{name}: wing_area fact {area} silently diverged from drawn {drawn_area}"
        );
        assert!(
            (q - (drawn_mass * 9.81 / drawn_area)).abs() < 0.05,
            "{name}: wing_loading {q} != M*g/S ({})",
            drawn_mass * 9.81 / drawn_area
        );
        q_by_kind.insert(name, q);
        f_by_kind.insert(name, hz);
    }

    assert!((specula_exemplaria::plans::winged::C4_MAX_WING_LOADING - 223.7).abs() < 1e-9);
    assert!(q_by_kind["bat"] < q_by_kind["griffin"]);
    assert!(q_by_kind["griffin"] < q_by_kind["wyvern"]);
    assert!(q_by_kind["wyvern"] < q_by_kind["dragon"]);
    assert!(f_by_kind["bat"] > f_by_kind["griffin"]);
    assert!(f_by_kind["griffin"] > f_by_kind["dragon"]);

    // N9: An overloaded flyer exceeding Witton 2008's 223.7 N/m2 ceiling is refused cleanly
    // instead of silently inflating `wing_area`.
    let overloaded_text = library::entry("dragon")
        .unwrap()
        .text
        .replace("\"mean\": 12.60", "\"mean\": 8.0");
    let bad_kind = Kind::parse(&overloaded_text).unwrap();
    let bad_res = resolve(&bad_kind, None).unwrap();
    let err = expand(&bad_res, None, &AsNamed, "test/overloaded_dragon")
        .expect_err("nominal Q ~ 263.6 N/m2 must be refused past Witton 2008 223.7 N/m2 ceiling");
    assert_eq!(err.code, "outside_plan");
    assert!(err.message.contains("223.7"), "expected 223.7 N/m2 ceiling in error: {err}");
}

#[test]
fn all_four_winged_kinds_pass_motion_checks_and_auto_detect_legs() {
    let required = ["walk", "fly", "glide", "launch", "idle", "attack", "hit", "death"];
    for name in WINGED_KINDS {
        for seed in extreme_seeds(name) {
            let (res, exp, model) = build_kind(name, seed);
            let rig = model.rig.as_ref().expect("rig");
            let anims_text = exp.anims.as_deref().unwrap_or_else(|| panic!("{name} missing anims"));
            let skel = Skeleton::from_rig(rig).unwrap_or_else(|e| panic!("{name} skeleton failed: {e}"));
            let set = AnimSet::load(anims_text, skel)
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} anims load failed: {e}\n{anims_text}"));
            let lod0 = &model.lods[0];

            // Verify `"body": "auto"` detected the exact walking leg count and ignored `wing_*` bones.
            let walk_id = set.id("walk").unwrap_or_else(|| panic!("{name} missing walk clip"));
            let walk_gait = set.clip(walk_id).gait.as_ref().unwrap_or_else(|| panic!("{name}.walk missing gait metadata"));
            let want_legs = if res.kind.options.get("layout").map(String::as_str) == Some("four_limb") { 2 } else { 4 };
            assert_eq!(
                walk_gait.legs.len(),
                want_legs,
                "{name} seed {seed:?}.walk expected {want_legs} auto-detected legs, got {:?}",
                walk_gait.legs
            );
            for leg in &walk_gait.legs {
                assert!(!leg.bone.starts_with("wing_"), "{name}.walk mistakenly treated wing bone '{}' as leg", leg.bone);
            }

            let mut seen = BTreeSet::new();
            let mut gait_checked = 0usize;
            for (id, clip) in set.clips() {
                seen.insert(clip.name.as_str());
                let report = check_clip(&set, name, id, &MotionRules::default(), Some(lod0));
                assert!(
                    report.passed(),
                    "{name} seed {seed:?}.{} failed check_clip:\n{report:#?}",
                    clip.name
                );
                if matches!(clip.name.as_str(), "walk" | "trot") {
                    assert_gait_checks_ran(&report, &format!("{name} seed {seed:?}.{}", clip.name));
                    gait_checked += 1;
                }
            }
            assert!(gait_checked >= 1, "{name} seed {seed:?} ran zero winged gait checks");
            for req in required {
                assert!(seen.contains(req), "{name} seed {seed:?} missing required clip '{req}' (has {seen:?})");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Env-gated deterministic `dmath`-only CPU software rasterizer for visual review captures
// (`SPECULA_P5_CAPTURES=<dir>`).

fn v3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn v3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v3_scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn v3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn v3_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v3_dot(a, a).sqrt();
    if l > 1e-12 { v3_scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

fn srgb_byte(lin: f32) -> u8 {
    let c = lin.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { 12.92 * c } else { 1.055 * dmath::pow(c, 1.0 / 2.4) - 0.055 };
    (dmath::round(s.clamp(0.0, 1.0) * 255.0) as i32).clamp(0, 255) as u8
}

fn posed_positions(model: &specula_model::Model, anims_text: &str, clip_name: &str, frac_t: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let lod0 = &model.lods[0];
    let rig = model.rig.as_ref().expect("rig");
    let skel = Skeleton::from_rig(rig).unwrap();
    let set = AnimSet::load(anims_text, skel.clone()).unwrap();
    let id = set.id(clip_name).unwrap_or_else(|| panic!("clip '{clip_name}' not found"));
    let clip = set.clip(id);
    let mut pose = skel.rest_pose();
    blend::sample(&skel, clip, set.track_bones(id), frac_t * clip.duration, Base::Rest, &mut pose);
    let mut world = Vec::new();
    let mut skin = Vec::new();
    skel.model_space(&pose, &mut world);
    skel.skin_matrices(&world, &mut skin);
    let mut pos = Vec::new();
    let mut nor = Vec::new();
    skin_into(lod0, &skin, &mut pos, &mut nor);
    (pos, nor)
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
    }
}

fn draw_label(buf: &mut [u8], w: u32, h: u32, x0: u32, y0: u32, text: &str) {
    let scale = 2u32;
    let pad = 4u32;
    let tw = (text.len() as u32) * 6 * scale + 2 * pad;
    let th = 7 * scale + 2 * pad;
    for dy in 0..th {
        for dx in 0..tw {
            let (px, py) = (x0 + dx, y0 + dy);
            if px < w && py < h {
                let idx = ((py * w + px) * 4) as usize;
                buf[idx] = 28;
                buf[idx + 1] = 32;
                buf[idx + 2] = 38;
                buf[idx + 3] = 255;
            }
        }
    }
    for (ci, ch) in text.chars().enumerate() {
        let g = glyph_5x7(ch.to_ascii_uppercase());
        for (ry, &bits) in g.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = x0 + pad + (ci as u32) * 6 * scale + rx * scale + sx;
                            let py = y0 + pad + (ry as u32) * scale + sy;
                            if px < w && py < h {
                                let idx = ((py * w + px) * 4) as usize;
                                buf[idx] = 242;
                                buf[idx + 1] = 245;
                                buf[idx + 2] = 250;
                                buf[idx + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_panel(
    buf: &mut [u8],
    sheet_w: u32,
    sheet_h: u32,
    ox: u32,
    oy: u32,
    pw: u32,
    ph: u32,
    mesh: &MeshData,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    yaw_deg: f32,
    pitch_deg: f32,
    fixed_radius: Option<f32>,
    show_ground: bool,
    label: &str,
) {
    for py in 0..ph {
        let grad = py as f32 / ph.max(1) as f32;
        let bg_r = (230.0 - 24.0 * grad) as u8;
        let bg_g = (236.0 - 22.0 * grad) as u8;
        let bg_b = (244.0 - 18.0 * grad) as u8;
        for px in 0..pw {
            let border = px == 0 || py == 0 || px + 1 == pw || py + 1 == ph;
            let idx = (((oy + py) * sheet_w + (ox + px)) * 4) as usize;
            if border {
                buf[idx] = 120;
                buf[idx + 1] = 130;
                buf[idx + 2] = 144;
                buf[idx + 3] = 255;
            } else {
                buf[idx] = bg_r;
                buf[idx + 1] = bg_g;
                buf[idx + 2] = bg_b;
                buf[idx + 3] = 255;
            }
        }
    }

    let (mut bmin, mut bmax) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &p in positions {
        for c in 0..3 {
            bmin[c] = bmin[c].min(p[c]);
            bmax[c] = bmax[c].max(p[c]);
        }
    }
    if show_ground {
        bmin[1] = bmin[1].min(0.0);
    }
    let center = v3_scale(v3_add(bmin, bmax), 0.5);
    let mut radius = 0.05f32;
    for &p in positions {
        let d = v3_sub(p, center);
        radius = radius.max(v3_dot(d, d).sqrt());
    }
    if let Some(fr) = fixed_radius {
        radius = fr;
    }

    let (sy, cy) = dmath::sin_cos(yaw_deg.to_radians());
    let (sp, cp) = dmath::sin_cos(pitch_deg.to_radians());
    let cam_dir = [cp * sy, sp, cp * cy];
    let fov_rad = 34.0f32.to_radians();
    let tan_half = dmath::tan(0.5 * fov_rad);
    let aspect = pw as f32 / ph as f32;
    let dist = (radius * 1.16) / (tan_half * aspect.min(1.0));
    let eye = v3_add(center, v3_scale(cam_dir, dist));
    let fwd = v3_norm(v3_sub(center, eye));
    let up_ref = if fwd[1].abs() > 0.96 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let right = v3_norm(v3_cross(fwd, up_ref));
    let up = v3_cross(right, fwd);
    let focal_y = 0.5 * ph as f32 / tan_half;
    let cx = 0.5 * pw as f32;
    let cy_px = 0.5 * ph as f32;

    let mut zbuf = vec![f32::INFINITY; (pw * ph) as usize];
    let project = |p: [f32; 3]| -> Option<[f32; 3]> {
        let rel = v3_sub(p, eye);
        let z = v3_dot(rel, fwd);
        if z <= 1e-4 {
            return None;
        }
        let x = v3_dot(rel, right);
        let y = v3_dot(rel, up);
        Some([cx + (x / z) * focal_y, cy_px - (y / z) * focal_y, z])
    };

    if show_ground {
        let grid_r = (radius * 1.35).max(0.2);
        let step = grid_r / 4.0;
        let mut draw_seg = |a: [f32; 3], b: [f32; 3]| {
            let (Some(pa), Some(pb)) = (project(a), project(b)) else { return };
            let steps = ((pa[0] - pb[0]).abs().max((pa[1] - pb[1]).abs()) as i32).clamp(1, 512);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let px = dmath::round(pa[0] + (pb[0] - pa[0]) * t) as i32;
                let py = dmath::round(pa[1] + (pb[1] - pa[1]) * t) as i32;
                let pz = pa[2] + (pb[2] - pa[2]) * t;
                if px > 0 && py > 0 && px < pw as i32 - 1 && py < ph as i32 - 1 {
                    let zi = (py as u32 * pw + px as u32) as usize;
                    if pz < zbuf[zi] {
                        let idx = (((oy + py as u32) * sheet_w + (ox + px as u32)) * 4) as usize;
                        buf[idx] = 178;
                        buf[idx + 1] = 186;
                        buf[idx + 2] = 196;
                    }
                }
            }
        };
        for i in -4..=4 {
            let v = i as f32 * step;
            draw_seg([center[0] - grid_r, 0.0, center[2] + v], [center[0] + grid_r, 0.0, center[2] + v]);
            draw_seg([center[0] + v, 0.0, center[2] - grid_r], [center[0] + v, 0.0, center[2] + grid_r]);
        }
    }

    let key_dir = v3_norm([0.55, 0.72, 0.42]);
    let fill_dir = v3_norm([-0.65, 0.35, -0.55]);

    let n_tris = mesh.indices.len() / 3;
    for t in 0..n_tris {
        let (i0, i1, i2) = (
            mesh.indices[3 * t] as usize,
            mesh.indices[3 * t + 1] as usize,
            mesh.indices[3 * t + 2] as usize,
        );
        let (w0, w1, w2) = (positions[i0], positions[i1], positions[i2]);
        let (Some(p0), Some(p1), Some(p2)) = (project(w0), project(w1), project(w2)) else { continue };
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        if area.abs() < 1e-4 {
            continue;
        }
        let f_norm = v3_norm(v3_cross(v3_sub(w1, w0), v3_sub(w2, w0)));
        let n0 = v3_norm(v3_add(v3_scale(normals[i0], 0.65), v3_scale(f_norm, 0.35)));
        let n1 = v3_norm(v3_add(v3_scale(normals[i1], 0.65), v3_scale(f_norm, 0.35)));
        let n2 = v3_norm(v3_add(v3_scale(normals[i2], 0.65), v3_scale(f_norm, 0.35)));
        let (c0, c1, c2) = (mesh.colors[i0], mesh.colors[i1], mesh.colors[i2]);

        let min_x = (dmath::floor(p0[0].min(p1[0]).min(p2[0])) as i32).max(1);
        let max_x = (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as i32).min(pw as i32 - 2);
        let min_y = (dmath::floor(p0[1].min(p1[1]).min(p2[1])) as i32).max(1);
        let max_y = (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as i32).min(ph as i32 - 2);
        let inv_area = 1.0 / area;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let b0 = ((p1[0] - fx) * (p2[1] - fy) - (p1[1] - fy) * (p2[0] - fx)) * inv_area;
                let b1 = ((p2[0] - fx) * (p0[1] - fy) - (p2[1] - fy) * (p0[0] - fx)) * inv_area;
                let b2 = 1.0 - b0 - b1;
                if b0 < -1e-4 || b1 < -1e-4 || b2 < -1e-4 {
                    continue;
                }
                let z = b0 * p0[2] + b1 * p1[2] + b2 * p2[2];
                let zi = (py as u32 * pw + px as u32) as usize;
                if z >= zbuf[zi] {
                    continue;
                }
                zbuf[zi] = z;

                let n = v3_norm([
                    b0 * n0[0] + b1 * n1[0] + b2 * n2[0],
                    b0 * n0[1] + b1 * n1[1] + b2 * n2[1],
                    b0 * n0[2] + b1 * n1[2] + b2 * n2[2],
                ]);
                let wp = [
                    b0 * w0[0] + b1 * w1[0] + b2 * w2[0],
                    b0 * w0[1] + b1 * w1[1] + b2 * w2[1],
                    b0 * w0[2] + b1 * w1[2] + b2 * w2[2],
                ];
                let view = v3_norm(v3_sub(eye, wp));
                let ndl = v3_dot(n, key_dir).max(0.0);
                let fill = v3_dot(n, fill_dir).max(0.0);
                let rim = dmath::pow((1.0 - v3_dot(n, view).abs()).clamp(0.0, 1.0), 2.5);
                let hemi = 0.5 + 0.5 * n[1];

                let srgb_to_lin = |b: u8| {
                    let s = f32::from(b) / 255.0;
                    dmath::pow(s, 2.2)
                };
                let cr = b0 * srgb_to_lin(c0[0]) + b1 * srgb_to_lin(c1[0]) + b2 * srgb_to_lin(c2[0]);
                let cg = b0 * srgb_to_lin(c0[1]) + b1 * srgb_to_lin(c1[1]) + b2 * srgb_to_lin(c2[1]);
                let cb = b0 * srgb_to_lin(c0[2]) + b1 * srgb_to_lin(c1[2]) + b2 * srgb_to_lin(c2[2]);

                let lr = cr * (0.20 + 0.16 * hemi + 0.78 * ndl + 0.24 * fill) + 0.14 * rim;
                let lg = cg * (0.22 + 0.17 * hemi + 0.76 * ndl + 0.26 * fill) + 0.15 * rim;
                let lb = cb * (0.24 + 0.20 * hemi + 0.72 * ndl + 0.32 * fill) + 0.17 * rim;

                let idx = (((oy + py as u32) * sheet_w + (ox + px as u32)) * 4) as usize;
                buf[idx] = srgb_byte(lr);
                buf[idx + 1] = srgb_byte(lg);
                buf[idx + 2] = srgb_byte(lb);
                buf[idx + 3] = 255;
            }
        }
    }

    draw_label(buf, sheet_w, sheet_h, ox + 8, oy + 8, label);
}

#[test]
fn render_stage_w_capture_sheets_when_requested() {
    let Ok(dir_env) = std::env::var("SPECULA_P5_CAPTURES") else {
        return;
    };
    if dir_env.trim().is_empty() {
        return;
    }
    let out_dir = PathBuf::from(dir_env);
    std::fs::create_dir_all(&out_dir).expect("create SPECULA_P5_CAPTURES dir");

    let (pw, ph) = (440u32, 300u32);

    // Sheet 1: `w_winged_creatures.png` — all 4 species (`dragon`, `wyvern`, `bat`, `griffin`)
    // in 3/4, side, and top views.
    let (w1, h1) = (pw * 3, ph * 4);
    let mut sheet_w = vec![255u8; (w1 * h1 * 4) as usize];
    for (row, &name) in WINGED_KINDS.iter().enumerate() {
        let (_, _, model) = build_kind(name, None);
        let lod0 = &model.lods[0];
        let oy = row as u32 * ph;
        render_panel(&mut sheet_w, w1, h1, 0, oy, pw, ph, lod0, &lod0.positions, &lod0.normals, 42.0, 22.0, None, true, &format!("{name} 3/4"));
        render_panel(&mut sheet_w, w1, h1, pw, oy, pw, ph, lod0, &lod0.positions, &lod0.normals, 90.0, 8.0, None, true, &format!("{name} side"));
        render_panel(&mut sheet_w, w1, h1, pw * 2, oy, pw, ph, lod0, &lod0.positions, &lod0.normals, 0.0, 82.0, None, false, &format!("{name} top"));
    }
    let png_w = encode_rgba8_threads(w1, h1, &sheet_w, Level::Fastest, 1);
    std::fs::write(out_dir.join("w_winged_creatures.png"), png_w).expect("write w_winged_creatures.png");

    // Sheet 2: `w_dragon_seeds_and_flight.png` — 3 distinct dragon seeds (shared camera scale so
    // size/wingspan variation is visibly comparable) + dragon/griffin mid-flap flight + folded idle.
    let (w2, h2) = (pw * 3, ph * 2);
    let mut sheet_df = vec![255u8; (w2 * h2 * 4) as usize];
    let seed_models: Vec<(u64, specula_model::Model)> = [1u64, 7, 42]
        .into_iter()
        .map(|s| (s, build_kind("dragon", Some(s)).2))
        .collect();
    let shared_r = seed_models
        .iter()
        .map(|(_, m)| {
            let b = m.bounds;
            let c = v3_scale(v3_add(b.min, b.max), 0.5);
            m.lods[0].positions.iter().map(|&p| {
                let d = v3_sub(p, c);
                v3_dot(d, d).sqrt()
            }).fold(0.05f32, f32::max)
        })
        .fold(0.05f32, f32::max);
    for (col, (seed, model)) in seed_models.iter().enumerate() {
        let lod0 = &model.lods[0];
        render_panel(
            &mut sheet_df,
            w2,
            h2,
            col as u32 * pw,
            0,
            pw,
            ph,
            lod0,
            &lod0.positions,
            &lod0.normals,
            40.0,
            24.0,
            Some(shared_r),
            true,
            &format!("dragon seed {seed}"),
        );
    }

    let (_, d_exp, d_model) = build_kind("dragon", None);
    let d_anims = d_exp.anims.as_deref().unwrap();
    let (d_fly_p, d_fly_n) = posed_positions(&d_model, d_anims, "fly", 0.34);
    let (d_idle_p, d_idle_n) = posed_positions(&d_model, d_anims, "idle", 0.25);

    let (_, g_exp, g_model) = build_kind("griffin", None);
    let g_anims = g_exp.anims.as_deref().unwrap();
    let (g_fly_p, g_fly_n) = posed_positions(&g_model, g_anims, "fly", 0.34);

    render_panel(&mut sheet_df, w2, h2, 0, ph, pw, ph, &d_model.lods[0], &d_fly_p, &d_fly_n, 46.0, 22.0, None, false, "dragon fly");
    render_panel(&mut sheet_df, w2, h2, pw, ph, pw, ph, &g_model.lods[0], &g_fly_p, &g_fly_n, 46.0, 22.0, None, false, "griffin fly");
    render_panel(&mut sheet_df, w2, h2, pw * 2, ph, pw, ph, &d_model.lods[0], &d_idle_p, &d_idle_n, 38.0, 18.0, None, true, "dragon idle fold");

    let png_df = encode_rgba8_threads(w2, h2, &sheet_df, Level::Fastest, 1);
    std::fs::write(out_dir.join("w_dragon_seeds_and_flight.png"), png_df).expect("write w_dragon_seeds_and_flight.png");
}
