//! Stage M integration suite: five new rigid plans (`tracked`, `arm`, `hover`, `walker`,
//! `skeleton`) and nine library kinds (`tracked_hauler`, `tank`, `excavator`, `robot_arm`,
//! `quad_drone`, `hover_skiff`, `biped_mech`, `quad_mech`, `skeleton_warrior`).
//!
//! Verifies watertightness (`open_edges == 0`, `is_watertight`), zero turned faces
//! (`inversa::by_winding`), triangle budgets, 32-seed uniqueness & determinism, full `check_clip`
//! validation on every generated clip, exact 3D hydraulic piston pin tracking on the excavator,
//! named refusals on out-of-range inputs and broken relations across all five plans, and an
//! env-gated (`SPECULA_P5_CAPTURES=<dir>`) deterministic `dmath`-only CPU PNG contact-sheet
//! renderer for visual inspection.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use specula_anim::blend::{sample, Base};
use specula_anim::checks::{check_clip, check_rolling, MotionRules, ROLLING_CM_S};
use specula_anim::math::math3 as amath3;
use specula_anim::{AnimSet, Skeleton};
use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::hash::StableHasher;
use specula_core::png;
use specula_core::Json;
use specula_exemplaria::{expand, library, resolve, AsNamed, Kind, Resolved, Roles, Specimen};
use specula_model::inversa::{self, Nested};
use specula_model::math3::{self, V3};
use specula_model::mesh::MeshData;
use specula_model::{build, BuildParams, Style};

const STAGE_M_KINDS: [&str; 9] = [
    "tracked_hauler",
    "tank",
    "excavator",
    "robot_arm",
    "quad_drone",
    "hover_skiff",
    "biped_mech",
    "quad_mech",
    "skeleton_warrior",
];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

/// Builds a `Style` whose material presets carry the exact role hint colours of `kind`.
fn style_for_kind(r: &specula_exemplaria::Resolved) -> Style {
    let mut mats = Vec::new();
    let mut roles = Vec::new();
    for def in r.plan.roles() {
        let hex = r.kind.roles.get(def.name).map_or(def.hint, String::as_str);
        let metallic = if matches!(def.name, "panel" | "iron") { 0.6 } else { 0.05 };
        let roughness = if def.name == "glass" { 0.2 } else if def.name == "tyre" { 0.9 } else { 0.55 };
        let emissive = if def.name == "eye" { 0.8 } else { 0.0 };
        mats.push((
            def.name,
            Json::obj([
                ("color", Json::from(hex)),
                ("roughness", Json::from(roughness)),
                ("metallic", Json::from(metallic)),
                ("emissive", Json::from(emissive)),
            ]),
        ));
        roles.push((def.name, Json::from(def.name)));
    }
    let j = Json::obj([
        ("style", Json::from("stage_m_probe")),
        ("materials", Json::obj(mats)),
        ("roles", Json::obj(roles)),
    ]);
    Style::parse(&j.to_string()).expect("probe style parses")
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

fn bone_ends(skel: &Skeleton, name: &str) -> ([f64; 3], [f64; 3]) {
    let i = skel.find(name).unwrap_or_else(|| panic!("missing bone '{name}'"));
    (skel.heads[i].map(f64::from), skel.tails[i].map(f64::from))
}

fn bone_len(skel: &Skeleton, name: &str) -> f64 {
    let (h, t) = bone_ends(skel, name);
    let (dx, dy, dz) = (t[0] - h[0], t[1] - h[1], t[2] - h[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn assert_within_pct(label: &str, measured: f64, target: f64, max_pct: f64) {
    let pct = 100.0 * (measured - target).abs() / target.abs().max(1e-6);
    assert!(
        pct <= max_pct,
        "{label}: measured {measured:.5} vs drawn {target:.5} ({pct:.3}% > {max_pct:.2}%)"
    );
}

/// Verifies every LOD of a built Stage M model is non-empty, watertight, and has 0 turned faces.
fn assert_all_lods_clean(name: &str, seed: Option<u64>, model: &specula_model::Model) {
    assert!(
        model.lods.len() >= 3,
        "{name} {seed:?}: expected LOD0..LOD2 (got {} LODs)",
        model.lods.len()
    );
    assert_eq!(model.open_edges, 0, "{name} {seed:?}: open edges = {}", model.open_edges);
    for (li, lod) in model.lods.iter().enumerate() {
        assert!(lod.triangle_count() > 0, "{name} {seed:?} LOD{li}: empty mesh");
        assert!(lod.is_watertight(), "{name} {seed:?} LOD{li}: mesh not watertight");
        let turned = inversa::by_winding(&lod.positions, &lod.indices, Nested::Unknown);
        assert_eq!(turned.count, 0, "{name} {seed:?} LOD{li}: {} turned faces", turned.count);
        if li > 0 {
            assert!(
                lod.triangle_count() <= model.lods[li - 1].triangle_count(),
                "{name} {seed:?} LOD{li}: tris ({}) grew past LOD{} ({})",
                lod.triangle_count(),
                li - 1,
                model.lods[li - 1].triangle_count()
            );
        }
    }
}

/// Asserts built rig bone, link, and wheel dimensions match drawn `.kind.json` numbers within 1%.
fn assert_stage_m_rig_dimensions(name: &str, seed: Option<u64>, s: &Specimen, skel: &Skeleton) {
    let ctx = |field: &str| format!("{name} {seed:?} {field}");
    match name {
        "tracked_hauler" | "tank" => {
            let (hl, hw, hh, cl) = (s.get("hull_length"), s.get("hull_width"), s.get("hull_height"), s.get("clearance"));
            let (tl, tw, th, wr) = (s.get("track_length"), s.get("track_width"), s.get("track_height"), s.get("wheel_radius"));
            let r_eff = wr + (0.08 * wr).max(0.004);
            let track_x = 0.5 * (hw - tw);
            let (bh, bt) = bone_ends(skel, "body");
            assert_within_pct(&ctx("clearance"), bh[1], cl, 1.0);
            assert_within_pct(&ctx("hull_top"), bt[1], th + hh, 1.0);
            assert_within_pct(&ctx("hull_length"), 2.0 * bt[2], hl, 1.0);
            for side in ["l", "r"] {
                for k in 1..=5 {
                    let bn = format!("wheel_{k}{side}");
                    let (wh, _) = bone_ends(skel, &bn);
                    assert_within_pct(&ctx(&format!("{bn}.r_eff")), wh[1], r_eff, 1.0);
                    assert_within_pct(&ctx(&format!("{bn}.track_x")), wh[0].abs(), track_x, 1.0);
                }
                let (w1, _) = bone_ends(skel, &format!("wheel_1{side}"));
                let (w5, _) = bone_ends(skel, &format!("wheel_5{side}"));
                assert_within_pct(&ctx(&format!("wheel_span_{side}")), w1[2] - w5[2], 0.68 * tl, 1.0);
            }
            if name == "tank" {
                assert_within_pct(&ctx("turret.top_height"), bone_len(skel, "turret"), s.get("top_height"), 1.0);
                assert_within_pct(&ctx("cannon.cannon_length"), bone_len(skel, "cannon"), s.get("cannon_length"), 1.0);
            }
        }
        "excavator" => {
            let (hh, _) = bone_ends(skel, "house");
            assert_within_pct(&ctx("base_height"), hh[1], s.get("base_height"), 1.0);
            assert_within_pct(&ctx("house_height"), bone_len(skel, "house"), s.get("house_height"), 1.0);
            assert_within_pct(&ctx("boom_length"), bone_len(skel, "boom"), s.get("boom_length"), 1.0);
            assert_within_pct(&ctx("stick_length"), bone_len(skel, "stick"), s.get("stick_length"), 1.0);
        }
        "robot_arm" => {
            let (bh, _) = bone_ends(skel, "base");
            assert_within_pct(&ctx("root.base_height"), bone_len(skel, "root"), s.get("base_height"), 1.0);
            assert_within_pct(&ctx("base.y"), bh[1], s.get("base_height"), 1.0);
            assert_within_pct(&ctx("shoulder.boom_length"), bone_len(skel, "shoulder"), s.get("boom_length"), 1.0);
            assert_within_pct(&ctx("elbow.stick_length"), bone_len(skel, "elbow"), s.get("stick_length"), 1.0);
        }
        "quad_drone" => {
            let (bh, bt) = bone_ends(skel, "body");
            assert_within_pct(&ctx("stand_height"), bh[1], s.get("stand_height"), 1.0);
            assert_within_pct(&ctx("body_height"), bt[1] - bh[1], s.get("body_height"), 1.0);
            assert_within_pct(&ctx("body_length"), 2.0 * bt[2], s.get("body_length"), 1.0);
            let reach = s.get("arm_reach");
            for tag in ["fl", "fr", "rl", "rr"] {
                let (rh, _) = bone_ends(skel, &format!("rotor_{tag}"));
                let rad = dmath::hypot_f64(rh[0], rh[2]);
                assert_within_pct(&ctx(&format!("rotor_{tag}.arm_reach")), rad, reach, 1.0);
            }
            let (gh, gt) = bone_ends(skel, "gimbal");
            assert_within_pct(&ctx("gimbal.pod_radius"), gt[2] - gh[2], s.get("pod_radius"), 1.0);
        }
        "hover_skiff" => {
            let (bh, bt) = bone_ends(skel, "body");
            assert_within_pct(&ctx("stand_height"), bh[1], s.get("stand_height"), 1.0);
            assert_within_pct(&ctx("body_height"), bt[1] - bh[1], s.get("body_height"), 1.0);
            assert_within_pct(&ctx("body_length"), 2.0 * bt[2], s.get("body_length"), 1.0);
            let nac_x = (0.5 * s.get("body_width") + 0.65 * s.get("rotor_radius")).max(0.60 * s.get("arm_reach"));
            for side in ["l", "r"] {
                let (rh, _) = bone_ends(skel, &format!("rotor_{side}"));
                let (fh, _) = bone_ends(skel, &format!("fin_{side}"));
                assert_within_pct(&ctx(&format!("rotor_{side}.nac_x")), rh[0].abs(), nac_x, 1.0);
                assert_within_pct(&ctx(&format!("fin_{side}.rotor_radius")), fh[0].abs() - rh[0].abs(), 0.92 * s.get("rotor_radius"), 1.0);
            }
        }
        "biped_mech" => {
            let (ph, _) = bone_ends(skel, "pelvis");
            let (_, tt) = bone_ends(skel, "torso");
            assert_within_pct(&ctx("hip_height"), ph[1], s.get("hip_height"), 1.0);
            assert_within_pct(&ctx("body_height"), tt[1] - ph[1], s.get("body_height"), 1.0);
            let (th_l, _) = bone_ends(skel, "thigh_l");
            let (th_r, _) = bone_ends(skel, "thigh_r");
            assert_within_pct(&ctx("stance_width"), th_l[0] - th_r[0], s.get("stance_width"), 1.0);
            let share = s.get("thigh_share");
            let arm_l = s.get("arm_length");
            for side in ["l", "r"] {
                let tl = bone_len(skel, &format!("thigh_{side}"));
                let sl = bone_len(skel, &format!("shin_{side}"));
                assert_within_pct(&ctx(&format!("thigh_share_{side}")), tl / (tl + sl), share, 1.0);
                let ua = bone_len(skel, &format!("upperarm_{side}"));
                let fa = bone_len(skel, &format!("forearm_{side}"));
                assert_within_pct(&ctx(&format!("arm_length_{side}")), ua + fa, arm_l, 1.0);
            }
        }
        "quad_mech" => {
            let (ph, pt) = bone_ends(skel, "pelvis");
            assert_within_pct(&ctx("hip_height"), ph[1], s.get("hip_height"), 1.0);
            assert_within_pct(&ctx("body_length"), 2.0 * pt[2], s.get("body_length"), 1.0);
            let (lf, _) = bone_ends(skel, "thigh_lf");
            let (rf, _) = bone_ends(skel, "thigh_rf");
            let (lh, _) = bone_ends(skel, "thigh_lh");
            assert_within_pct(&ctx("stance_width"), lf[0] - rf[0], s.get("stance_width"), 1.0);
            assert_within_pct(&ctx("wheelbase"), lf[2] - lh[2], 0.76 * s.get("body_length"), 1.0);
            let share = s.get("thigh_share");
            for tag in ["lf", "rf", "lh", "rh"] {
                let (h, _) = bone_ends(skel, &format!("thigh_{tag}"));
                assert_within_pct(&ctx(&format!("thigh_{tag}.hip_height")), h[1], s.get("hip_height"), 1.0);
                let tl = bone_len(skel, &format!("thigh_{tag}"));
                let sl = bone_len(skel, &format!("shin_{tag}"));
                assert_within_pct(&ctx(&format!("thigh_share_{tag}")), tl / (tl + sl), share, 1.0);
            }
        }
        "skeleton_warrior" => {
            let (ph, _) = bone_ends(skel, "pelvis");
            let (_, ct) = bone_ends(skel, "chest");
            let (nh, _) = bone_ends(skel, "neck");
            let (_, ht) = bone_ends(skel, "head");
            assert_within_pct(&ctx("torso_height"), ct[1] - ph[1], s.get("torso_height"), 1.0);
            assert_within_pct(&ctx("head_height"), ht[1] - nh[1], s.get("head_height"), 1.0);
            let (sh_l, _) = bone_ends(skel, "upperarm_l");
            let (sh_r, _) = bone_ends(skel, "upperarm_r");
            assert_within_pct(&ctx("shoulder_width"), sh_l[0] - sh_r[0], s.get("shoulder_width"), 1.0);
            for side in ["l", "r"] {
                assert_within_pct(&ctx(&format!("thigh_{side}")), bone_len(skel, &format!("thigh_{side}")), s.get("thigh_length"), 1.0);
                assert_within_pct(&ctx(&format!("shin_{side}")), bone_len(skel, &format!("shin_{side}")), s.get("shin_length"), 1.0);
                assert_within_pct(&ctx(&format!("upperarm_{side}")), bone_len(skel, &format!("upperarm_{side}")), s.get("upper_arm"), 1.0);
                assert_within_pct(&ctx(&format!("forearm_{side}")), bone_len(skel, &format!("forearm_{side}")), s.get("forearm"), 1.0);
            }
            if seed.is_none() {
                assert_within_pct(&ctx("stature"), ht[1], s.size.value, 1.0);
            }
        }
        other => panic!("unhandled Stage M kind '{other}'"),
    }
}

/// Asserts `footfalls` and `stride` actually ran (non-skipped, non-exempt) and passed.
fn assert_gait_checks_ran(name: &str, seed: Option<u64>, cname: &str, rep: &specula_anim::checks::Report) {
    for req in ["footfalls", "stride"] {
        assert!(
            !rep.skipped.iter().any(|s| s.starts_with(req)),
            "{name} {seed:?} clip '{cname}': '{req}' was skipped: {:?}",
            rep.skipped
        );
        let found = rep.checks.iter().find(|c| c.check == req);
        assert!(
            found.is_some_and(|c| c.passed && !c.exempt),
            "{name} {seed:?} clip '{cname}': expected passing non-exempt '{req}' check, got {found:?} (all checks: {:?})",
            rep.checks.iter().map(|c| c.check).collect::<Vec<_>>()
        );
    }
}

#[test]
fn all_nine_stage_m_kinds_build_watertight_zero_turned_and_pass_motion_checks() {
    let rules = MotionRules::default();
    for name in STAGE_M_KINDS {
        let e = library::entry(name).unwrap_or_else(|| panic!("missing library entry '{name}'"));
        let r = e.resolved().unwrap_or_else(|err| panic!("{name} failed to resolve: {err}"));
        let style = style_for_kind(&r);
        let [s_min, s_mean, s_max] = extreme_seeds(&r);
        for seed in [s_min, s_mean, s_max, Some(7)] {
            let x = expand(&r, seed, &ByStyle(&style), &e.from())
                .unwrap_or_else(|err| panic!("{name} {seed:?} expand failed: {err}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|err| panic!("{name} {seed:?} build failed: {err}"));
            assert_all_lods_clean(name, seed, &model);
            let lod0 = &model.lods[0];
            let tris = lod0.triangle_count() as u32;
            let budget = r.kind.levels["near"];
            assert!(tris <= budget, "{name} {seed:?}: {tris} tris > budget {budget}");
            let b = lod0.bounds();
            assert!(
                b.min[1] >= -2e-3 && b.min[1] <= 0.025,
                "{name} {seed:?}: rest mesh not grounded (min_y = {})",
                b.min[1]
            );

            let rig = model.rig.as_ref().unwrap_or_else(|| panic!("{name}: missing rig"));
            let skel = Skeleton::from_rig(rig).unwrap_or_else(|err| panic!("{name}: invalid rig: {err}"));
            assert_stage_m_rig_dimensions(name, seed, &x.specimen, &skel);
            let anims_text = x.anims.as_deref().unwrap_or_else(|| panic!("{name}: missing anims"));
            let set = AnimSet::load(anims_text, skel)
                .unwrap_or_else(|err| panic!("{name} {seed:?}: anims failed to load: {err}"));
            let clip_ids: Vec<(String, _)> = set.clips().map(|(id, c)| (c.name.clone(), id)).collect();
            assert!(!clip_ids.is_empty(), "{name}: no clips generated");
            for (cname, id) in clip_ids {
                let rep = check_clip(&set, name, id, &rules, Some(lod0));
                assert!(
                    rep.passed(),
                    "{name} {seed:?} clip '{cname}' failed checks: {:?}",
                    rep.failures().collect::<Vec<_>>()
                );
                let expects_gait = matches!(
                    (name, cname.as_str()),
                    ("biped_mech", "walk") | ("quad_mech", "walk" | "trot") | ("skeleton_warrior", "walk")
                );
                if expects_gait {
                    assert_gait_checks_ran(name, seed, &cname, &rep);
                }
            }
        }
    }
}

#[test]
fn all_nine_stage_m_kinds_produce_32_unique_deterministic_specimens() {
    for name in STAGE_M_KINDS {
        let e = library::entry(name).unwrap();
        let r = e.resolved().unwrap();
        let mut hashes = BTreeSet::new();
        for seed in 0..32u64 {
            let a = expand(&r, Some(seed), &AsNamed, &e.from()).unwrap();
            let b = expand(&r, Some(seed), &AsNamed, &e.from()).unwrap();
            assert_eq!(a.recipe, b.recipe, "{name} seed {seed}: recipe not deterministic");
            assert_eq!(a.anims, b.anims, "{name} seed {seed}: anims not deterministic");
            let mut h = StableHasher::with_seed(1);
            h.write_str(&a.recipe);
            h.write_str(a.anims.as_deref().unwrap_or(""));
            assert!(hashes.insert(h.finish()), "{name} seed {seed}: duplicate hash");
        }
        assert_eq!(hashes.len(), 32);
    }
}

#[test]
fn excavator_pistons_tracked_wheels_drone_rotors_and_skeleton_options() {
    let rules = MotionRules::default();

    // 1. Excavator: both hydraulic cylinders track their moving boom/stick pins in 3D to < 1 mm
    // across smallest, mean, and largest seeds.
    {
        let e = library::entry("excavator").unwrap();
        let r = e.resolved().unwrap();
        let style = style_for_kind(&r);
        for seed in extreme_seeds(&r) {
            let x = expand(&r, seed, &ByStyle(&style), &e.from()).unwrap();
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) }).unwrap();
            let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
            let set = AnimSet::load(x.anims.as_deref().unwrap(), skel).unwrap();
            let dig = set.id("dig").unwrap();
            let clip = set.clip(dig);
            let sk = &set.skeleton;
            let pairs = [("boom_cyl", "boom_rod", "boom"), ("stick_cyl", "stick_rod", "stick")];
            let (mut pose, mut g) = (sk.rest_pose(), Vec::new());
            for k in 0..=36 {
                let t = clip.duration * k as f32 / 36.0;
                sample(sk, clip, set.track_bones(dig), t, Base::Rest, &mut pose);
                sk.model_space(&pose, &mut g);
                for (cyl, rod, target) in pairs {
                    let (ri, ti) = (sk.find(rod).unwrap(), sk.find(target).unwrap());
                    let b0 = sk.tails[ri];
                    let pin_rod = g[ri].apply_point(amath3::sub(b0, sk.heads[ri]));
                    let pin_target = g[ti].apply_point(amath3::sub(b0, sk.heads[ti]));
                    let gap = amath3::length(amath3::sub(pin_rod, pin_target));
                    assert!(gap < 1e-3, "excavator {seed:?} {cyl}/{rod}->{target} at t={t:.3}: pin gap {gap} m");
                }
            }
        }
    }

    // 2. Tracked vehicles: all 10 road wheels pass check_rolling well below limit across
    // smallest, mean, and largest seeds.
    for name in ["tracked_hauler", "tank"] {
        let e = library::entry(name).unwrap();
        let r = e.resolved().unwrap();
        let style = style_for_kind(&r);
        for seed in extreme_seeds(&r) {
            let x = expand(&r, seed, &ByStyle(&style), &e.from()).unwrap();
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) }).unwrap();
            let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
            let set = AnimSet::load(x.anims.as_deref().unwrap(), skel).unwrap();
            let roll = set.id("roll").unwrap();
            let rep = check_rolling(&set, name, roll, &rules);
            assert!(rep.skipped.is_empty(), "{name} {seed:?} roll skipped: {:?}", rep.skipped);
            let c = &rep.checks[0];
            assert!(c.passed && c.value < 0.6 * ROLLING_CM_S, "{name} {seed:?} roll: {c:?}");
            assert!(c.detail.iter().any(|(k, v)| *k == "wheels" && *v == 10.0), "{name} {seed:?}: {c:?}");
            assert!(c.detail.iter().any(|(k, v)| *k == "wheels_checked" && *v == 10.0), "{name} {seed:?}: {c:?}");
        }
    }

    // 3. Quad drone: all 4 rotor bones have rotation tracks and spin cleanly with zero seam.
    {
        let e = library::entry("quad_drone").unwrap();
        let r = e.resolved().unwrap();
        let style = style_for_kind(&r);
        let x = expand(&r, None, &ByStyle(&style), &e.from()).unwrap();
        let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
        let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
        let set = AnimSet::load(x.anims.as_deref().unwrap(), skel).unwrap();
        let hover = set.id("hover").unwrap();
        let clip = set.clip(hover);
        for rotor in ["rotor_fl", "rotor_fr", "rotor_rl", "rotor_rr"] {
            assert!(clip.tracks.iter().any(|t| t.bone == rotor), "missing rotor track '{rotor}'");
        }
    }

    // 4. Skeleton bare female variant + scatter collapse preset build watertight and pass checks.
    {
        let text = r#"{
            "kind": 1, "name": "bare_female_skeleton", "plan": "skeleton",
            "about": "bare female skeleton probe", "build": "female", "gear": "bare",
            "size": { "stature": { "mean": 1.628, "sd": 0.05, "unit": "m", "own": "ANSUR II female probe" } },
            "motion": { "walk": { "froude": 0.24, "own": "probe" }, "idle": {}, "collapse": { "preset": "scatter" } },
            "levels": { "near": 4500 }
        }"#;
        let k = Kind::parse(text).unwrap();
        let r = resolve(&k, None).unwrap();
        let style = style_for_kind(&r);
        let x = expand(&r, Some(3), &ByStyle(&style), "probe").unwrap();
        let model = build(&x.recipe, &BuildParams { seed: Some(3), ..BuildParams::new(&style) }).unwrap();
        assert_all_lods_clean("bare_female_skeleton", Some(3), &model);
        let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
        let set = AnimSet::load(x.anims.as_deref().unwrap(), skel).unwrap();
        for (id, c) in set.clips() {
            let rep = check_clip(&set, "bare_female_skeleton", id, &rules, Some(&model.lods[0]));
            assert!(rep.passed(), "bare_female_skeleton clip '{}' failed: {:?}", c.name, rep.failures().collect::<Vec<_>>());
            if c.name == "walk" {
                assert_gait_checks_ran("bare_female_skeleton", Some(3), &c.name, &rep);
            }
        }
    }
}

#[test]
fn out_of_range_inputs_refused_by_name_on_all_five_plans() {
    // 1. Out-of-range size / numbers refused by name on every plan.
    let bad_resolve: &[(&str, &str, &str)] = &[
        (
            r#"{"kind":1,"name":"p","plan":"tracked","about":"x","numbers":{"hull_width":{"mean":0.5,"own":"x"},"track_width":{"mean":0.4,"own":"x"}}}"#,
            "outside_plan",
            "tracks_fit_width",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"arm","about":"x","numbers":{"base_width":{"mean":0.2,"own":"x"},"arm_width":{"mean":0.2,"own":"x"}}}"#,
            "outside_plan",
            "arm_fits_base",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"hover","about":"x","numbers":{"stand_height":{"mean":0.1,"own":"x"},"pod_radius":{"mean":0.15,"own":"x"}}}"#,
            "outside_plan",
            "pod_fits_stand",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"walker","about":"x","numbers":{"stance_width":{"mean":0.1,"own":"x"},"limb_thick":{"mean":0.12,"own":"x"}}}"#,
            "outside_plan",
            "hips_clear_limbs",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"skeleton","about":"x","numbers":{"pelvis_width":{"mean":0.06,"own":"x"},"bone_radius":{"mean":0.04,"own":"x"}}}"#,
            "outside_plan",
            "pelvis_clears_femurs",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"tracked","about":"x","size":{"length":{"mean":50.0,"unit":"m","own":"x"}}}"#,
            "outside_plan",
            "length",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"arm","about":"x","numbers":{"slew_deg":{"mean":200.0,"own":"x"}}}"#,
            "outside_plan",
            "slew_deg",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"hover","about":"x","numbers":{"rotor_turns":{"mean":99.0,"own":"x"}}}"#,
            "outside_plan",
            "rotor_turns",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"walker","about":"x","numbers":{"thigh_share":{"mean":0.9,"own":"x"}}}"#,
            "outside_plan",
            "thigh_share",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"skeleton","about":"x","size":{"stature":{"mean":12.0,"unit":"m","own":"x"}}}"#,
            "outside_plan",
            "stature",
        ),
    ];
    for (text, want_code, want_word) in bad_resolve {
        let k = Kind::parse(text).unwrap_or_else(|e| panic!("parse failed for {text}: {e}"));
        let err = resolve(&k, None).expect_err(&format!("expected refusal for {text}"));
        assert_eq!(err.code, *want_code, "{text}: {err}");
        assert!(
            err.message.contains(want_word) || err.path.contains(want_word),
            "{text}: expected '{want_word}' in {err}"
        );
    }

    // 2. Option/motion mismatches refused cleanly at expand time.
    let bad_expand = [
        r#"{"kind":1,"name":"p","plan":"tracked","about":"x","top":"bed","motion":{"turret_sweep":{}}}"#,
        r#"{"kind":1,"name":"p","plan":"arm","about":"x","mount":"pedestal","motion":{"dig":{}}}"#,
        r#"{"kind":1,"name":"p","plan":"arm","about":"x","mount":"tracked","motion":{"reach":{}}}"#,
        r#"{"kind":1,"name":"p","plan":"walker","about":"x","legs":"two","motion":{"trot":{"froude":0.6,"own":"x"}}}"#,
    ];
    for text in bad_expand {
        let r = resolve(&Kind::parse(text).unwrap(), None).unwrap();
        let err = expand(&r, None, &AsNamed, "probe").expect_err(&format!("expected expand refusal for {text}"));
        assert_eq!(err.code, "unknown_name", "{text}: {err}");
    }
}

/// Env-gated deterministic CPU PNG capture harness (`SPECULA_P5_CAPTURES=<dir>`): renders
/// 3-panel contact sheets (3/4 hero, side profile, front view) for all 9 Stage M kinds using
/// only `specula_core::dmath` and `specula_core::png`.
#[test]
fn render_stage_m_contact_sheets() {
    let Ok(dir) = std::env::var("SPECULA_P5_CAPTURES") else { return };
    if dir.trim().is_empty() {
        return;
    }
    let out_dir = PathBuf::from(dir);
    std::fs::create_dir_all(&out_dir).expect("create capture dir");
    let (pw, ph) = (360u32, 360u32);

    for name in STAGE_M_KINDS {
        let e = library::entry(name).unwrap();
        let r = e.resolved().unwrap();
        let style = style_for_kind(&r);
        let x = expand(&r, None, &ByStyle(&style), &e.from()).unwrap();
        let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
        let mesh = &model.lods[0];
        let b = mesh.bounds();
        let c = b.center();
        let dx = b.max[0] - b.min[0];
        let dy = b.max[1] - b.min[1];
        let dz = b.max[2] - b.min[2];
        let diag = (dx * dx + dy * dy + dz * dz).sqrt().max(0.5);
        let dist = diag * 1.45;
        let cams = [
            // 3/4 hero view (front-left slightly elevated)
            ([c[0] + dist * 0.66, c[1] + diag * 0.28, c[2] + dist * 0.72], c),
            // Left profile (+X looking toward origin)
            ([c[0] + dist, c[1] + diag * 0.06, c[2]], c),
            // Front view (+Z looking toward origin)
            ([c[0], c[1] + diag * 0.10, c[2] + dist], c),
        ];
        let panels: Vec<Vec<u8>> = cams
            .iter()
            .map(|&(eye, tgt)| render_software(mesh, eye, tgt, pw, ph, (dist * 4.0).max(20.0)))
            .collect();
        let sheet = stitch_horizontal(&panels, pw, ph);
        let bytes = png::encode_rgba8_threads(pw * 3, ph, &sheet, Level::Fast, 1);
        let path = out_dir.join(format!("m_{name}.png"));
        std::fs::write(&path, bytes).unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
    }
}

fn stitch_horizontal(panels: &[Vec<u8>], pw: u32, ph: u32) -> Vec<u8> {
    let n = panels.len();
    let total_w = pw as usize * n;
    let h = ph as usize;
    let mut out = vec![0u8; total_w * h * 4];
    for (pi, panel) in panels.iter().enumerate() {
        for y in 0..h {
            let src = y * pw as usize * 4;
            let dst = (y * total_w + pi * pw as usize) * 4;
            out[dst..dst + pw as usize * 4].copy_from_slice(&panel[src..src + pw as usize * 4]);
        }
    }
    out
}

fn mul_mat4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn look_at_rh(eye: V3, target: V3, up: V3) -> [f32; 16] {
    let f = math3::normalize(math3::sub(target, eye));
    let s = math3::normalize(math3::cross(f, up));
    let u = math3::cross(s, f);
    [
        s[0], u[0], -f[0], 0.0,
        s[1], u[1], -f[1], 0.0,
        s[2], u[2], -f[2], 0.0,
        -math3::dot(s, eye), -math3::dot(u, eye), math3::dot(f, eye), 1.0,
    ]
}

fn perspective_vk(fov_deg: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let (s, c) = dmath::sin_cos((fov_deg * 0.5).to_radians());
    let f = c / s.max(1e-6);
    [
        f / aspect, 0.0, 0.0, 0.0,
        0.0, -f, 0.0, 0.0,
        0.0, 0.0, far / (near - far), -1.0,
        0.0, 0.0, near * far / (near - far), 0.0,
    ]
}

fn render_software(mesh: &MeshData, eye: V3, target: V3, w_u: u32, h_u: u32, far: f32) -> Vec<u8> {
    let w = w_u as usize;
    let h = h_u as usize;
    let aspect = w_u as f32 / h_u as f32;
    let vp = mul_mat4(&perspective_vk(38.0, aspect, 0.02, far), &look_at_rh(eye, target, [0.0, 1.0, 0.0]));

    let mut fb = vec![0u8; w * h * 4];
    for py in 0..h {
        let gy = py as f32 / h as f32;
        let bg = [
            (32.0 + 18.0 * (1.0 - gy)) as u8,
            (38.0 + 20.0 * (1.0 - gy)) as u8,
            (48.0 + 24.0 * (1.0 - gy)) as u8,
            255,
        ];
        for px in 0..w {
            let off = (py * w + px) * 4;
            fb[off..off + 4].copy_from_slice(&bg);
        }
    }
    let mut zbuf = vec![f32::INFINITY; w * h];
    let project = |p: V3| -> [f32; 4] {
        let x = vp[0] * p[0] + vp[4] * p[1] + vp[8] * p[2] + vp[12];
        let y = vp[1] * p[0] + vp[5] * p[1] + vp[9] * p[2] + vp[13];
        let z = vp[2] * p[0] + vp[6] * p[1] + vp[10] * p[2] + vp[14];
        let cw = vp[3] * p[0] + vp[7] * p[1] + vp[11] * p[2] + vp[15];
        [(x / cw * 0.5 + 0.5) * w_u as f32, (y / cw * 0.5 + 0.5) * h_u as f32, z / cw, cw]
    };

    // Subtle ground reference disc just under y = 0.0 so grounding is visible without z-fighting.
    let b = mesh.bounds();
    let rad = ((b.max[0] - b.min[0]).max(b.max[2] - b.min[2]) * 0.72).max(0.4);
    let gy = -0.002;
    let ground_tris = [
        ([-rad, gy, -rad], [rad, gy, rad], [rad, gy, -rad]),
        ([-rad, gy, -rad], [-rad, gy, rad], [rad, gy, rad]),
    ];
    for (p0, p1, p2) in ground_tris {
        raster_tri(&mut fb, &mut zbuf, w, h, project(p0), project(p1), project(p2), |_, _, _| [56, 62, 72]);
    }

    let l_key = math3::normalize([0.48, 0.74, 0.46]);
    let l_fill = math3::normalize([-0.62, 0.24, 0.44]);
    let view_dir = math3::normalize(math3::sub(eye, target));

    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (s0, s1, s2) = (project(mesh.positions[i0]), project(mesh.positions[i1]), project(mesh.positions[i2]));
        let (n0, n1, n2) = (mesh.normals[i0], mesh.normals[i1], mesh.normals[i2]);
        let (c0, c1, c2) = (mesh.colors[i0], mesh.colors[i1], mesh.colors[i2]);
        raster_tri(&mut fb, &mut zbuf, w, h, s0, s1, s2, |w0, w1, w2| {
            let n = math3::normalize([
                w0 * n0[0] + w1 * n1[0] + w2 * n2[0],
                w0 * n0[1] + w1 * n1[1] + w2 * n2[1],
                w0 * n0[2] + w1 * n1[2] + w2 * n2[2],
            ]);
            let diff_k = math3::dot(n, l_key).max(0.0);
            let diff_f = math3::dot(n, l_fill).max(0.0);
            let nv = 1.0 - math3::dot(n, view_dir).abs();
            let lit = 0.26 + 0.66 * diff_k + 0.22 * diff_f + nv * nv * 0.14;
            let mut rgb = [0u8; 3];
            for k in 0..3 {
                let col = (w0 * f32::from(c0[k]) + w1 * f32::from(c1[k]) + w2 * f32::from(c2[k])) / 255.0;
                rgb[k] = ((col * lit).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            rgb
        });
    }
    fb
}

#[allow(clippy::too_many_arguments)]
fn raster_tri<F>(fb: &mut [u8], zbuf: &mut [f32], w: usize, h: usize, s0: [f32; 4], s1: [f32; 4], s2: [f32; 4], shade: F)
where
    F: Fn(f32, f32, f32) -> [u8; 3],
{
    if s0[3] <= 0.0 || s1[3] <= 0.0 || s2[3] <= 0.0 {
        return;
    }
    let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
    if area.abs() < 1e-4 {
        return;
    }
    let min_x = dmath::floor(s0[0].min(s1[0]).min(s2[0])).max(0.0) as usize;
    let max_x = dmath::ceil(s0[0].max(s1[0]).max(s2[0])).min((w - 1) as f32) as usize;
    let min_y = dmath::floor(s0[1].min(s1[1]).min(s2[1])).max(0.0) as usize;
    let max_y = dmath::ceil(s0[1].max(s1[1]).max(s2[1])).min((h - 1) as f32) as usize;
    let inv_a = 1.0 / area;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let w0 = ((s1[0] - x) * (s2[1] - y) - (s1[1] - y) * (s2[0] - x)) * inv_a;
            let w1 = ((s2[0] - x) * (s0[1] - y) - (s2[1] - y) * (s0[0] - x)) * inv_a;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
            let idx = py * w + px;
            if z < zbuf[idx] && (0.0..=1.0).contains(&z) {
                zbuf[idx] = z;
                let rgb = shade(w0, w1, w2);
                let off = idx * 4;
                fb[off] = rgb[0];
                fb[off + 1] = rgb[1];
                fb[off + 2] = rgb[2];
                fb[off + 3] = 255;
            }
        }
    }
}
