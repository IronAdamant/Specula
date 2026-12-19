//! Stage F + H2 integration suite: `biped` plan, six library kinds (`villager`, `soldier`,
//! `elder`, `zombie`, `humanoid_robot`, `humanoid_alien`), 29-bone facial expression rigging and
//! `"expression"` generator, H10 CC0 Nuckols 2020 measured human locomotion (`walk`, `run`,
//! `stairs`, `turn`), and an env-gated (`SPECULA_P5_CAPTURES=<dir>`) deterministic `dmath`-only
//! CPU PNG contact-sheet renderer.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use specula_anim::blend::{sample, Base};
use specula_anim::checks::{check_clip, MotionRules};
use specula_anim::human_curves::{measure_leg_fidelity, sample_run, sample_walk};
use specula_anim::{skin_mesh, AnimSet, Skeleton};
use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::png;
use specula_core::Json;
use specula_exemplaria::{expand, library, resolve, Kind, Roles};
use specula_model::inversa::{self, Nested};
use specula_model::math3::{self, V3};
use specula_model::mesh::MeshData;
use specula_model::{build, BuildParams, Style};

const STAGE_F_KINDS: [&str; 6] = [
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

fn style_for_kind(r: &specula_exemplaria::Resolved) -> Style {
    let mut mats = Vec::new();
    let mut roles = Vec::new();
    for def in r.plan.roles() {
        let hex = r.kind.roles.get(def.name).map_or(def.hint, String::as_str);
        let metallic = if def.name == "panel" { 0.6 } else if def.name == "hull" { 0.35 } else { 0.0 };
        let roughness = if def.name == "skin" { 0.72 } else if def.name == "eye" { 0.25 } else { 0.50 };
        let emissive = if def.name == "eye" && r.kind.name == "humanoid_robot" { 0.8 } else { 0.0 };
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
        ("style", Json::from("stage_f_probe")),
        ("materials", Json::obj(mats)),
        ("roles", Json::obj(roles)),
    ]);
    Style::parse(&j.to_string()).expect("probe style parses")
}

fn build_kind(name: &str, seed: Option<u64>) -> (specula_exemplaria::Expansion, specula_model::Model, AnimSet) {
    let e = library::entry(name).unwrap_or_else(|| panic!("missing library entry '{name}'"));
    let r = e.resolved().unwrap_or_else(|err| panic!("{name} failed to resolve: {err}"));
    let style = style_for_kind(&r);
    let x = expand(&r, seed, &ByStyle(&style), &e.from())
        .unwrap_or_else(|err| panic!("{name} {seed:?} expand failed: {err}"));
    let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
        .unwrap_or_else(|err| panic!("{name} {seed:?} build failed: {err}"));
    let rig = model.rig.as_ref().unwrap_or_else(|| panic!("{name}: missing rig"));
    let skel = Skeleton::from_rig(rig).unwrap_or_else(|err| panic!("{name}: invalid rig: {err}"));
    let anims_text = x.anims.as_deref().unwrap_or_else(|| panic!("{name}: missing anims"));
    let set = AnimSet::load(anims_text, skel)
        .unwrap_or_else(|err| panic!("{name} {seed:?}: anims failed to load: {err}"));
    (x, model, set)
}

fn skin_clip_at(set: &AnimSet, clip_name: &str, t: f32, mesh: &MeshData) -> MeshData {
    let id = set.id(clip_name).unwrap_or_else(|| panic!("missing clip '{clip_name}'"));
    let clip = set.clip(id);
    let sk = &set.skeleton;
    let mut pose = sk.rest_pose();
    let mut model = Vec::with_capacity(sk.len());
    let mut skin = Vec::with_capacity(sk.len());
    sample(sk, clip, set.track_bones(id), t.clamp(0.0, clip.duration), Base::Rest, &mut pose);
    sk.model_space(&pose, &mut model);
    sk.skin_matrices(&model, &mut skin);
    skin_mesh(mesh, &skin)
}

#[test]
fn all_six_biped_kinds_build_closed_zero_turned_faces_and_valid_clips() {
    let rules = MotionRules::default();
    // Cover canonical mean plus diverse seeds spanning short/tall/male/female extremes.
    let seeds: [Option<u64>; 5] = [None, Some(1), Some(7), Some(13), Some(29)];
    for name in STAGE_F_KINDS {
        let e = library::entry(name).unwrap();
        let r = e.resolved().unwrap();
        if name == "humanoid_alien" {
            assert!(
                r.kind.about.contains("outside_measured_people"),
                "humanoid_alien must be explicitly tagged outside_measured_people"
            );
        }
        for seed in seeds {
            let (x, model, set) = build_kind(name, seed);
            assert_eq!(model.open_edges, 0, "{name} {seed:?}: open edges = {}", model.open_edges);

            // Check EVERY generated LOD (LOD0, LOD1, LOD2 on fleshed kinds; LOD0+ on robot).
            let min_lods = if name == "humanoid_robot" { 2 } else { 3 };
            assert!(
                model.lods.len() >= min_lods,
                "{name} {seed:?}: expected >= {min_lods} LODs, got {}",
                model.lods.len()
            );
            for (li, lod) in model.lods.iter().enumerate() {
                assert!(lod.is_watertight(), "{name} {seed:?} LOD {li}: mesh not watertight");
                let turned = inversa::by_winding(&lod.positions, &lod.indices, Nested::Unknown);
                assert_eq!(turned.count, 0, "{name} {seed:?} LOD {li}: {} turned faces", turned.count);
            }

            let lod0 = &model.lods[0];
            let tris = lod0.triangle_count() as u32;
            let budget = r.kind.levels["near"];
            assert!(tris <= budget, "{name} {seed:?}: {tris} tris > budget {budget}");
            let b = lod0.bounds();
            assert!(
                b.min[1].abs() < 1e-3,
                "{name} {seed:?}: rest mesh not grounded at y=0 (min_y = {})",
                b.min[1]
            );

            // Verify built stature matches the specimen's drawn `stature` within <= 1.5%
            // (zero silent -3.3..-4.8% mixed-sex shift and zero +9% alien stretch!).
            let drawn_stature = x.specimen.size.value;
            let built_h = f64::from(b.max[1] - b.min[1]);
            let stature_err = (built_h / drawn_stature - 1.0).abs() * 100.0;
            assert!(
                stature_err <= 1.5,
                "{name} {seed:?}: built height {built_h:.4} m diverges {stature_err:.2}% from drawn stature {drawn_stature:.4} m (> 1.5%)"
            );

            // Verify built rig bone lengths match `stature_built` and `hip_height` facts within <= 1.5%.
            let sk = &set.skeleton;
            let head_i = sk.find("head").expect("head");
            let thigh_i = sk.find("thigh_l").expect("thigh_l");
            let shin_i = sk.find("shin_l").expect("shin_l");
            let rig_h = f64::from(sk.tails[head_i][1]);
            let rig_hip_y = f64::from(sk.heads[thigh_i][1]);
            let fact_h = x.facts.iter().find_map(|(k, v, _)| (k == "stature_built").then_some(*v)).expect("stature_built fact");
            let fact_hip = x.facts.iter().find_map(|(k, v, _)| (k == "hip_height").then_some(*v)).expect("hip_height fact");
            let rig_h_err = (rig_h / fact_h - 1.0).abs() * 100.0;
            let rig_hip_err = (rig_hip_y / fact_hip - 1.0).abs() * 100.0;
            assert!(
                rig_h_err <= 1.5,
                "{name} {seed:?}: rig vertex {rig_h:.4} m vs stature_built {fact_h:.4} m ({rig_h_err:.2}% > 1.5%)"
            );
            assert!(
                rig_hip_err <= 1.5,
                "{name} {seed:?}: rig hip_y {rig_hip_y:.4} m vs hip_height {fact_hip:.4} m ({rig_hip_err:.2}% > 1.5%)"
            );
            let thigh_len = f64::from(math3::length(math3::sub(sk.tails[thigh_i], sk.heads[thigh_i])));
            let shin_len = f64::from(math3::length(math3::sub(sk.tails[shin_i], sk.heads[shin_i])));
            assert!(thigh_len > 0.25 && shin_len > 0.25, "{name} {seed:?}: degenerate leg bones thigh={thigh_len:.3} shin={shin_len:.3}");

            let want_bones = if name == "humanoid_robot" { 19 } else { 29 };
            assert_eq!(
                set.skeleton.len(),
                want_bones,
                "{name} {seed:?}: expected {want_bones} bones, got {}",
                set.skeleton.len()
            );
            if name == "humanoid_alien" {
                assert!(
                    x.facts.iter().any(|(k, v, _)| k == "outside_measured_people" && *v > 0.5),
                    "humanoid_alien missing outside_measured_people fact: {:?}",
                    x.facts
                );
                assert!(
                    model.notes.iter().any(|n| n.contains("outside measured ANSUR II human bounds")),
                    "humanoid_alien {seed:?} should emit homo_body out-of-range note, got: {:?}",
                    model.notes
                );
            } else if name == "villager" && seed.is_none() {
                assert!(
                    !model.notes.iter().any(|n| n.contains("outside the range") || n.contains("outside measured")),
                    "canonical villager should not emit out-of-range notes: {:?}",
                    model.notes
                );
            }

            let clip_ids: Vec<(String, _)> = set.clips().map(|(id, c)| (c.name.clone(), id)).collect();
            assert_eq!(
                clip_ids.len(),
                r.kind.motion.len(),
                "{name} {seed:?}: generated {} clips != declared {}",
                clip_ids.len(),
                r.kind.motion.len()
            );
            for (cname, id) in clip_ids {
                let rep = check_clip(&set, name, id, &rules, Some(lod0));
                assert!(
                    rep.passed(),
                    "{name} {seed:?} clip '{cname}' failed checks: {:?}",
                    rep.failures().collect::<Vec<_>>()
                );
                // Assert `footfalls` and `stride` actually RAN (never silently skipped!) on all
                // travelling bipedal locomotion clips.
                if matches!(cname.as_str(), "walk" | "run" | "stairs") {
                    assert!(
                        rep.checks.iter().any(|c| c.check == "footfalls"),
                        "{name} {seed:?} clip '{cname}': footfalls check was skipped! skipped={:?}",
                        rep.skipped
                    );
                    assert!(
                        rep.checks.iter().any(|c| c.check == "stride"),
                        "{name} {seed:?} clip '{cname}': stride check was skipped! skipped={:?}",
                        rep.skipped
                    );
                }
            }
        }
    }
}

#[test]
fn villager_crowd_twelve_seeds_are_unique_mixed_sex_and_balanced() {
    let mut hashes = BTreeSet::new();
    let mut saw_female = false;
    let mut saw_male = false;
    let mut statures = Vec::new();

    for seed in 1..=12u64 {
        let (x, model, _set) = build_kind("villager", Some(seed));
        assert!(hashes.insert(model.hash), "villager seed {seed} duplicated hash");
        assert_eq!(model.open_edges, 0);
        let lod0 = &model.lods[0];
        assert_eq!(inversa::by_winding(&lod0.positions, &lod0.indices, Nested::Unknown).count, 0);
        let doc = Json::parse(&x.recipe).expect("recipe parses");
        let sex = doc
            .get("rig")
            .and_then(|r| r.get("homo"))
            .and_then(|h| h.get("sex"))
            .and_then(Json::as_str);
        if sex == Some("male") {
            saw_male = true;
        }
        if sex == Some("female") {
            saw_female = true;
        }
        let margin = x
            .facts
            .iter()
            .find_map(|(k, v, _)| (k == "balance_margin").then_some(*v))
            .expect("villager has balance_margin fact");
        assert!(margin > 0.0, "villager seed {seed} off-balance: margin = {margin}");
        statures.push(x.specimen.size.value);
    }
    assert_eq!(hashes.len(), 12);
    assert!(saw_male && saw_female, "mixed crowd must include both male and female seeds");
    let min_h = statures.iter().copied().fold(f64::INFINITY, f64::min);
    let max_h = statures.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(max_h - min_h > 0.06, "crowd stature spread too narrow: {min_h:.3}..{max_h:.3}");
}

fn size_extremes(name: &str) -> [Option<u64>; 3] {
    let r = library::entry(name).unwrap().resolved().unwrap();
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
fn measured_human_walk_run_turn_and_stairs_match_h10_and_pass_checks() {
    let rules = MotionRules::default();
    // §11.4 + N4: Test H10 leg fidelity across ALL applicable kinds at [smallest, mean, largest]
    // extreme seeds, holding hip, knee, and ankle within H10's measured spread (mean |z| <= 1.25 SD
    // and >= 65% of cycle within +/-1 SD).
    for name in ["villager", "soldier", "elder", "humanoid_robot", "humanoid_alien"] {
        for seed in size_extremes(name) {
            let (_x, model, set) = build_kind(name, seed);
            let lod0 = &model.lods[0];
            let sk = &set.skeleton;
            let thigh_l = sk.find("thigh_l").expect("thigh_l");
            let shin_l = sk.find("shin_l").expect("shin_l");

            let walk_id = set.id("walk").unwrap();
            let rep_w = check_clip(&set, name, walk_id, &rules, Some(lod0));
            assert!(rep_w.passed(), "{name} {seed:?} walk failed: {:?}", rep_w.failures().collect::<Vec<_>>());
            assert!(rep_w.checks.iter().any(|c| c.check == "footfalls"), "{name} {seed:?} walk skipped footfalls");
            assert!(rep_w.checks.iter().any(|c| c.check == "stride"), "{name} {seed:?} walk skipped stride");

            let wf = measure_leg_fidelity(sk, set.clip(walk_id), thigh_l, shin_l, 0.0, 48, sample_walk);
            if std::env::var_os("SPECULA_H10_REPORT").is_some() {
                eprintln!(
                    "H10 walk {name:<14} {seed:<12?} hip_z={:.2}({:.0}%) knee_z={:.2}({:.0}%) ankle_z={:.2}({:.0}%)",
                    wf.hip_mean_z,
                    wf.hip_in_1sd_frac * 100.0,
                    wf.knee_mean_z,
                    wf.knee_in_1sd_frac * 100.0,
                    wf.ankle_mean_z,
                    wf.ankle_in_1sd_frac * 100.0
                );
            }
            assert!(
                wf.knee_peak_swing_deg >= 55.0 && wf.knee_peak_swing_deg <= 78.0,
                "{name} {seed:?} walk swing knee peak out of H10 bounds: {wf:?}"
            );
            assert!(wf.knee_min_deg <= 20.0, "{name} {seed:?} walk stance knee stays too bent: {wf:?}");
            assert!(wf.hip_peak_flex_deg >= 18.0 && wf.hip_peak_ext_deg <= -8.0, "{name} {seed:?} walk hip range: {wf:?}");
            assert!(
                wf.hip_mean_z <= 1.25 && wf.knee_mean_z <= 1.25 && wf.ankle_mean_z <= 1.25,
                "{name} {seed:?} walk H10 z-score exceeded 1.25 SD (hip={:.2}, knee={:.2}, ankle={:.2}): {wf:?}",
                wf.hip_mean_z,
                wf.knee_mean_z,
                wf.ankle_mean_z
            );
            assert!(
                wf.hip_in_1sd_frac >= 0.65 && wf.knee_in_1sd_frac >= 0.65 && wf.ankle_in_1sd_frac >= 0.65,
                "{name} {seed:?} walk < 65% of cycle within +/-1 SD (hip={:.0}%, knee={:.0}%, ankle={:.0}%): {wf:?}",
                wf.hip_in_1sd_frac * 100.0,
                wf.knee_in_1sd_frac * 100.0,
                wf.ankle_in_1sd_frac * 100.0
            );

            if let Some(run_id) = set.id("run") {
                let rep_r = check_clip(&set, name, run_id, &rules, Some(lod0));
                assert!(rep_r.passed(), "{name} {seed:?} run failed: {:?}", rep_r.failures().collect::<Vec<_>>());
                assert!(rep_r.checks.iter().any(|c| c.check == "footfalls"), "{name} {seed:?} run skipped footfalls");
                assert!(rep_r.checks.iter().any(|c| c.check == "stride"), "{name} {seed:?} run skipped stride");

                let rf = measure_leg_fidelity(sk, set.clip(run_id), thigh_l, shin_l, 0.0, 48, sample_run);
                if std::env::var_os("SPECULA_H10_REPORT").is_some() {
                    eprintln!(
                        "H10 run  {name:<14} {seed:<12?} hip_z={:.2}({:.0}%) knee_z={:.2}({:.0}%) ankle_z={:.2}({:.0}%)",
                        rf.hip_mean_z,
                        rf.hip_in_1sd_frac * 100.0,
                        rf.knee_mean_z,
                        rf.knee_in_1sd_frac * 100.0,
                        rf.ankle_mean_z,
                        rf.ankle_in_1sd_frac * 100.0
                    );
                }
                assert!(
                    rf.knee_peak_swing_deg >= 72.0 && rf.knee_peak_swing_deg <= 98.0,
                    "{name} {seed:?} run swing knee peak out of H10 bounds: {rf:?}"
                );
                assert!(
                    rf.knee_peak_swing_deg > wf.knee_peak_swing_deg + 8.0,
                    "{name} {seed:?} run knee ({:.1} deg) should exceed walk knee ({:.1} deg)",
                    rf.knee_peak_swing_deg,
                    wf.knee_peak_swing_deg
                );
                assert!(rf.hip_peak_flex_deg >= 22.0, "{name} {seed:?} run hip flexion too small: {rf:?}");
                assert!(
                    rf.hip_mean_z <= 1.25 && rf.knee_mean_z <= 1.25 && rf.ankle_mean_z <= 1.25,
                    "{name} {seed:?} run H10 z-score exceeded 1.25 SD (hip={:.2}, knee={:.2}, ankle={:.2}): {rf:?}",
                    rf.hip_mean_z,
                    rf.knee_mean_z,
                    rf.ankle_mean_z
                );
                assert!(
                    rf.hip_in_1sd_frac >= 0.65 && rf.knee_in_1sd_frac >= 0.65 && rf.ankle_in_1sd_frac >= 0.65,
                    "{name} {seed:?} run < 65% of cycle within +/-1 SD (hip={:.0}%, knee={:.0}%, ankle={:.0}%): {rf:?}",
                    rf.hip_in_1sd_frac * 100.0,
                    rf.knee_in_1sd_frac * 100.0,
                    rf.ankle_in_1sd_frac * 100.0
                );
            }

            // Also verify stairs passes default motion checks at every extreme seed.
            if let Some(stairs_id) = set.id("stairs") {
                let rep_s = check_clip(&set, name, stairs_id, &rules, Some(lod0));
                assert!(rep_s.passed(), "{name} {seed:?} stairs failed: {:?}", rep_s.failures().collect::<Vec<_>>());
            }

            // Turn: verify pelvis actually completes the ~90 deg pivot while staying grounded.
            let turn_id = set.id("turn").unwrap();
            let turn_clip = set.clip(turn_id);
            let hips = sk.find("hips").expect("hips");
            let mut pose = sk.rest_pose();
            let mut m = Vec::with_capacity(sk.len());
            sample(sk, turn_clip, set.track_bones(turn_id), turn_clip.duration, Base::Rest, &mut pose);
            sk.model_space(&pose, &mut m);
            let fwd = m[hips].cols[2]; // +Z column rotated by pelvis yaw
            let yaw_deg = dmath::atan2(fwd[0], fwd[2]).to_degrees().abs();
            assert!((yaw_deg - 90.0).abs() < 6.0, "{name} {seed:?} turn clip final |pelvis yaw| {yaw_deg:.1} deg != 90 deg");
        }
    }
    // Also verify zombie passes every clip at its [smallest, mean, largest] extreme seeds (§11.4).
    for seed in size_extremes("zombie") {
        let (_x, model, set) = build_kind("zombie", seed);
        for (cid, clip) in set.clips() {
            let rep = check_clip(&set, "zombie", cid, &rules, Some(&model.lods[0]));
            assert!(rep.passed(), "zombie {seed:?} clip '{}' failed: {:?}", clip.name, rep.failures().collect::<Vec<_>>());
        }
    }
}

/// Stage F: Run `specula_model::homo::measure` on built `villager`, `soldier`, and `elder` meshes
/// across `[smallest, mean, largest]` extreme seeds to verify anthropometric body proportion
/// accuracy directly on the built mesh (accounting for explicit kind overrides & NHANES relaxed arms).
#[test]
fn stage_f_people_pass_homo_measure_body_proportions() {
    use specula_corpus::{Body as CorpusBody, Sex};
    use specula_model::homo::{self, forma, Homo, Surface};

    for name in ["villager", "soldier", "elder"] {
        for seed in size_extremes(name) {
            let (x, model, _set) = build_kind(name, seed);
            let rj = Json::parse(&x.recipe).unwrap();
            let shape = rj
                .get("parts")
                .and_then(Json::as_array)
                .and_then(|p| p.first())
                .and_then(|p| p.get("shape"))
                .expect("homo_body shape");
            let sex = match shape.get("sex").and_then(Json::as_str).unwrap() {
                "male" => Sex::Male,
                _ => Sex::Female,
            };
            let stature = shape.get("stature").and_then(Json::as_f64).unwrap();
            let weight = shape.get("weight").and_then(Json::as_f64).unwrap();
            let age = shape.get("age").and_then(Json::as_f64).unwrap();
            let mut body = CorpusBody::new(sex, stature, weight).unwrap().with_age(age).unwrap();
            if let Some(tmap) = shape.get("traits").and_then(Json::as_object) {
                let pairs: Vec<(&str, f64)> = tmap
                    .iter()
                    .filter_map(|(k, v)| v.as_f64().map(|val| (k.as_str(), val)))
                    .collect();
                if !pairs.is_empty() {
                    body = body.with_traits(&pairs).unwrap();
                }
            }
            let ov = |k: &str| -> f32 {
                shape
                    .get("overrides")
                    .and_then(|o| o.get(k))
                    .and_then(Json::as_f64)
                    .unwrap_or(1.0) as f32
            };
            let leg_s = ov("leg_scale");
            let arm_s = ov("arm_scale");
            let head_s = ov("head_scale");
            let trunk_s = ov("trunk_scale");
            let slim = ov("limb_slender");
            let chest_s = ov("torso_chest");
            let waist_s = ov("torso_waist");

            let man = Homo::new(&body, &homo::SHAPING);
            let lod0 = &model.lods[0];
            let surf = Surface::new(&lod0.positions, &lod0.indices);
            let (biceps_rel, forearm_rel) = forma::relaxed_arm_ratios(sex);

            // Check stature directly against specimen's drawn stature.
            let built_h = model.bounds.max[1] - model.bounds.min[1];
            let want_h = x.specimen.size.value as f32;
            let h_err = (built_h - want_h).abs() / want_h;
            assert!(h_err <= 0.025, "{name} {seed:?} built stature {built_h:.4} vs drawn {want_h:.4} ({:.2}%)", h_err * 100.0);

            // Map corpus coordinates through seeded `leg_scale`/`trunk_scale`/`head_scale` AND
            // `arm_scale` (about the shoulder joint, matching `forma.rs`) so `homo::measure`
            // evaluates every `[smallest, mean, largest]` extreme seed accurately.
            let posed_f = body.frame().spread(35.0, 7.0);
            let ankle_y0 = posed_f.at(specula_corpus::Joint::Ankle(specula_corpus::Side::Left))[1] as f32;
            let hip_y0 = posed_f.at(specula_corpus::Joint::Hip(specula_corpus::Side::Left))[1] as f32;
            let head_y0 = posed_f.at(specula_corpus::Joint::Head)[1] as f32;
            let sh0 = posed_f.at(specula_corpus::Joint::Shoulder(specula_corpus::Side::Left)).map(|v| v as f32);
            let map_y = |y: f32| -> f32 {
                if y <= ankle_y0 {
                    y
                } else if y <= hip_y0 {
                    ankle_y0 + (y - ankle_y0) * leg_s
                } else if y <= head_y0 {
                    ankle_y0 + (hip_y0 - ankle_y0) * leg_s + (y - hip_y0) * trunk_s
                } else {
                    ankle_y0 + (hip_y0 - ankle_y0) * leg_s + (head_y0 - hip_y0) * trunk_s + (y - head_y0) * head_s
                }
            };
            let sh_mapped = [sh0[0], map_y(sh0[1]), sh0[2]];
            let map_arm_pt = |p: [f32; 3]| -> [f32; 3] {
                [
                    sh_mapped[0] + (p[0] - sh0[0]) * arm_s,
                    sh_mapped[1] + (p[1] - sh0[1]) * arm_s,
                    sh_mapped[2] + (p[2] - sh0[2]) * arm_s,
                ]
            };
            let adjusted_marks: Vec<homo::Mark> = man
                .marks()
                .into_iter()
                .map(|mut mk| {
                    let is_arm = matches!(
                        mk.what,
                        "upper-arm girth" | "forearm girth" | "wrist girth" | "arm, shoulder joint to fingertip"
                    );
                    mk.gauge = match mk.gauge {
                        homo::Gauge::Level(y) => homo::Gauge::Level(map_y(y)),
                        homo::Gauge::Most { lo, hi } => homo::Gauge::Most { lo: map_y(lo), hi: map_y(hi) },
                        homo::Gauge::Hanging { lo, hi } => homo::Gauge::Hanging { lo: map_y(lo), hi: map_y(hi) },
                        homo::Gauge::Parting(from) => homo::Gauge::Parting(map_y(from)),
                        homo::Gauge::MeshCrotch { y_lo, y_hi } => {
                            homo::Gauge::MeshCrotch { y_lo: map_y(y_lo), y_hi: map_y(y_hi) }
                        }
                        homo::Gauge::Across { at, axis, toward } => {
                            let mapped = if is_arm { map_arm_pt(at) } else { [at[0], map_y(at[1]), at[2]] };
                            homo::Gauge::Across { at: mapped, axis, toward }
                        }
                        homo::Gauge::Reach { from, dir } => {
                            let mapped = if is_arm { map_arm_pt(from) } else { [from[0], map_y(from[1]), from[2]] };
                            homo::Gauge::Reach { from: mapped, dir }
                        }
                        homo::Gauge::MeshArmSpan { from, min_x, y_lo, y_hip, leg_flare } => {
                            let mapped = if is_arm { map_arm_pt(from) } else { [from[0], map_y(from[1]), from[2]] };
                            homo::Gauge::MeshArmSpan {
                                from: mapped,
                                min_x: min_x * chest_s.max(waist_s).max(1.0),
                                y_lo: map_y(y_lo),
                                y_hip: map_y(y_hip),
                                leg_flare,
                            }
                        }
                        other => other,
                    };
                    mk
                })
                .collect();

            let measured = homo::measure(&adjusted_marks, &surf, None);
            let mut checked = 0usize;
            for m in &measured {
                let (want, tol) = match m.mark.what {
                    "stature (as posed)" => (want_h, 0.025),
                    "chest girth" => (m.mark.want * chest_s, 0.08),
                    // `torso_waist` (`waist_s`) is a breadth multiplier (`biped.rs`, `forma.rs`);
                    // waist depth stays at the unscaled ANSUR II `waist_depth` (like `buttock depth`).
                    "waist girth" | "waist breadth" => (m.mark.want * waist_s, 0.08),
                    "waist depth" => (m.mark.want, 0.08),
                    "hip breadth" | "buttock depth" | "hip girth" => (m.mark.want, 0.09),
                    "thigh girth" | "knee girth (lower thigh)" | "calf girth" | "ankle girth" => (m.mark.want * slim, 0.13),
                    "upper-arm girth" => (m.mark.want * slim * biceps_rel as f32, 0.12),
                    "forearm girth" => (m.mark.want * slim * forearm_rel as f32, 0.12),
                    "wrist girth" => (m.mark.want * slim, 0.13),
                    "head girth" => (m.mark.want * head_s, 0.07),
                    "leg length (crotch height)" => (map_y(m.mark.want), 0.06),
                    "arm, shoulder joint to fingertip" => (m.mark.want * arm_s, 0.06),
                    _ => continue,
                };
                let rel = (m.got - want).abs() / want.max(1e-6);
                assert!(
                    rel <= tol,
                    "{name} {seed:?} homo::measure '{}': got {:.4} vs expected {:.4} (err {:.2}% > {:.1}%)",
                    m.mark.what,
                    m.got,
                    want,
                    rel * 100.0,
                    tol * 100.0
                );
                checked += 1;
            }
            assert!(checked >= 15, "{name} {seed:?}: expected >= 15 homo::measure marks checked, got {checked}");
        }
    }
}

#[test]
fn facial_expressions_deform_head_visibly_with_zero_turned_faces() {
    let (_x, model, set) = build_kind("villager", None);
    let rest = &model.lods[0];
    let sk = &set.skeleton;
    let head_y = sk.heads[sk.find("head").expect("head")][1];

    let presets = ["happy", "angry", "surprised", "sad", "blink", "talk"];
    let mut peaks: Vec<(&str, MeshData)> = Vec::new();

    for pname in presets {
        let id = set.id(pname).unwrap_or_else(|| panic!("missing expression '{pname}'"));
        let dur = set.clip(id).duration;
        // Sample several frames to grab peak deformation (handles blink pulse & talk syllables cleanly).
        let mut best_mesh = rest.clone();
        let mut best_head_disp = 0.0f32;
        for step in 1..=12 {
            let t = dur * step as f32 / 13.0;
            let skinned = skin_clip_at(&set, pname, t, rest);
            let mut max_head = 0.0f32;
            let mut max_foot = 0.0f32;
            for (p0, p1) in rest.positions.iter().zip(&skinned.positions) {
                let d = math3::length(math3::sub(*p1, *p0));
                if p0[1] >= head_y - 0.08 {
                    max_head = max_head.max(d);
                } else if p0[1] < 0.25 {
                    max_foot = max_foot.max(d);
                }
            }
            assert!(max_foot < 1e-5, "expression '{pname}' moved feet by {max_foot} m");
            if max_head > best_head_disp {
                best_head_disp = max_head;
                best_mesh = skinned;
            }
        }
        assert!(
            best_head_disp >= 0.002,
            "expression '{pname}' barely deformed head (max {best_head_disp:.5} m < 2 mm)"
        );
        let turned = inversa::by_winding(&best_mesh.positions, &best_mesh.indices, Nested::Unknown);
        assert_eq!(
            turned.count, 0,
            "expression '{pname}' produced {} turned faces at peak",
            turned.count
        );
        peaks.push((pname, best_mesh));
    }

    // Distinct facial shapes across all 5 core emotions/blink.
    for i in 0..5 {
        for j in (i + 1)..5 {
            let (ni, mi) = &peaks[i];
            let (nj, mj) = &peaks[j];
            let mut max_diff = 0.0f32;
            for (pa, pb) in mi.positions.iter().zip(&mj.positions) {
                max_diff = max_diff.max(math3::length(math3::sub(*pa, *pb)));
            }
            assert!(
                max_diff >= 0.002,
                "expressions '{ni}' and '{nj}' are too similar (max diff {max_diff:.5} m)"
            );
        }
    }
}

#[test]
fn biped_refuses_out_of_range_inputs_by_name() {
    let cases: &[(&str, &str, &str)] = &[
        (
            r#"{"kind":1,"name":"p","plan":"biped","about":"x","size":{"stature":{"mean":0.5,"unit":"m","own":"x"}}}"#,
            "outside_plan",
            "stature",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"biped","about":"x","numbers":{"age_years":{"mean":70.0,"own":"x"}}}"#,
            "outside_plan",
            "age_years",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"biped","about":"x","numbers":{"head_scale":{"mean":3.0,"own":"x"}}}"#,
            "outside_plan",
            "head_scale",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"biped","about":"x","numbers":{"eye_scale":{"mean":2.5,"own":"x"}}}"#,
            "outside_plan",
            "eye_scale",
        ),
        (
            r#"{"kind":1,"name":"p","plan":"biped","about":"x","form":"dragon"}"#,
            "unknown_name",
            "form",
        ),
    ];
    for (text, want_code, want_word) in cases {
        let k = Kind::parse(text).unwrap_or_else(|e| panic!("parse failed for {text}: {e}"));
        let err = resolve(&k, None).expect_err(&format!("expected refusal for {text}"));
        assert_eq!(err.code, *want_code, "{text}: {err}");
        assert!(
            err.message.contains(want_word) || err.path.contains(want_word),
            "{text}: expected '{want_word}' in {err}"
        );
    }
}

/// Env-gated deterministic CPU PNG capture harness (`SPECULA_P5_CAPTURES=<dir>`): renders
/// 3 contact sheets for visual inspection:
/// - `f_people_crowd.png`: 8 varied seeded people (`villager` 1..4, `soldier` 1..2, `elder` 1..2)
///   at identical camera scale so stature, sex, build and skin-tone variation read cleanly.
/// - `f_derived_humanoids.png`: `zombie`, `humanoid_robot`, `humanoid_alien` (3/4, side, front).
/// - `f_expressions_and_gait.png`: top row face closeups (`neutral`, `happy`, `angry`, `surprised`,
///   `blink`); bottom row H10 action poses (`walk` swing, `walk` heel-strike, `run` flight,
///   `stairs` ascent, `turn` mid-pivot).
#[test]
fn render_stage_f_and_h2_contact_sheets() {
    let Ok(dir) = std::env::var("SPECULA_P5_CAPTURES") else { return };
    if dir.trim().is_empty() {
        return;
    }
    let out_dir = PathBuf::from(dir);
    std::fs::create_dir_all(&out_dir).expect("create capture dir");

    // 1. f_people_crowd.png: 4x2 grid at identical framing (ground y=0..2.02 m) for true scale.
    {
        let (pw, ph) = (320u32, 420u32);
        let lineup: [(&str, u64); 8] = [
            ("villager", 1),
            ("villager", 2),
            ("villager", 3),
            ("villager", 4),
            ("soldier", 1),
            ("soldier", 2),
            ("elder", 1),
            ("elder", 2),
        ];
        let eye = [1.05, 1.05, 2.95];
        let tgt = [0.0, 0.94, 0.0];
        let panels: Vec<Vec<u8>> = lineup
            .iter()
            .map(|&(name, seed)| {
                let (_x, model, _set) = build_kind(name, Some(seed));
                render_software(&model.lods[0], eye, tgt, pw, ph, 15.0, true)
            })
            .collect();
        let sheet = stitch_grid(&panels, 4, 2, pw, ph);
        let bytes = png::encode_rgba8_threads(pw * 4, ph * 2, &sheet, Level::Fast, 1);
        std::fs::write(out_dir.join("f_people_crowd.png"), bytes).expect("write f_people_crowd.png");
    }

    // 2. f_derived_humanoids.png: 3 rows (zombie, humanoid_robot, humanoid_alien) x 3 views.
    {
        let (pw, ph) = (340u32, 380u32);
        let mut panels = Vec::with_capacity(9);
        for name in ["zombie", "humanoid_robot", "humanoid_alien"] {
            let (_x, model, _set) = build_kind(name, None);
            let mesh = &model.lods[0];
            let b = mesh.bounds();
            let c = b.center();
            let dy = (b.max[1] - b.min[1]).max(0.5);
            let dist = dy * 1.78;
            let cams = [
                ([c[0] + dist * 0.50, c[1] + dy * 0.08, c[2] + dist * 0.86], c),
                ([c[0] + dist, c[1] + dy * 0.04, c[2]], c),
                ([c[0], c[1] + dy * 0.05, c[2] + dist], c),
            ];
            for &(eye, tgt) in &cams {
                panels.push(render_software(mesh, eye, tgt, pw, ph, 15.0, true));
            }
        }
        let sheet = stitch_grid(&panels, 3, 3, pw, ph);
        let bytes = png::encode_rgba8_threads(pw * 3, ph * 3, &sheet, Level::Fast, 1);
        std::fs::write(out_dir.join("f_derived_humanoids.png"), bytes).expect("write f_derived_humanoids.png");
    }

    // 3. f_expressions_and_gait.png: 5 cols x 2 rows (expressions closeups + H10 gait poses).
    {
        let (pw, ph) = (300u32, 340u32);
        let (_x, model, set) = build_kind("villager", Some(1));
        let rest = &model.lods[0];
        let sk = &set.skeleton;
        let head_i = sk.find("head").expect("head");
        let head_h = sk.heads[head_i];
        let head_t = sk.tails[head_i];
        let face_c = [0.0, 0.55 * head_h[1] + 0.45 * head_t[1], 0.04];
        let face_eye = [0.095, face_c[1] + 0.015, face_c[2] + 0.43];

        let mut panels = Vec::with_capacity(10);
        // Row 0: facial expression closeups (neutral, happy, angry, surprised, blink).
        panels.push(render_software(rest, face_eye, face_c, pw, ph, 6.0, false));
        let expr_samples = [
            ("happy", 0.72),
            ("angry", 0.72),
            ("surprised", 0.72),
            ("blink", 0.40),
        ];
        for (cname, frac_t) in expr_samples {
            let id = set.id(cname).unwrap();
            let t = set.clip(id).duration * frac_t;
            let skinned = skin_clip_at(&set, cname, t, rest);
            panels.push(render_software(&skinned, face_eye, face_c, pw, ph, 6.0, false));
        }

        // Row 1: full-body gait poses (walk mid-swing, walk heel-strike, run high-knee, stairs, turn).
        let b = rest.bounds();
        let body_c = b.center();
        let dy = (b.max[1] - b.min[1]).max(0.5);
        let dist = dy * 1.82;
        let gait_poses: [(&str, f32, V3); 5] = [
            ("walk", 0.72, [body_c[0] + dist * 0.94, body_c[1] + 0.06, body_c[2] + dist * 0.34]),
            ("walk", 0.00, [body_c[0] + dist * 0.94, body_c[1] + 0.06, body_c[2] + dist * 0.34]),
            ("run", 0.44, [body_c[0] + dist * 0.94, body_c[1] + 0.06, body_c[2] + dist * 0.34]),
            ("stairs", 0.74, [body_c[0] + dist * 0.92, body_c[1] + 0.08, body_c[2] + dist * 0.38]),
            ("turn", 0.56, [body_c[0] + dist * 0.52, body_c[1] + 0.14, body_c[2] + dist * 0.85]),
        ];
        for (cname, frac_t, eye) in gait_poses {
            let id = set.id(cname).unwrap();
            let t = set.clip(id).duration * frac_t;
            let skinned = skin_clip_at(&set, cname, t, rest);
            panels.push(render_software(&skinned, eye, body_c, pw, ph, 15.0, true));
        }

        let sheet = stitch_grid(&panels, 5, 2, pw, ph);
        let bytes = png::encode_rgba8_threads(pw * 5, ph * 2, &sheet, Level::Fast, 1);
        std::fs::write(out_dir.join("f_expressions_and_gait.png"), bytes)
            .expect("write f_expressions_and_gait.png");
    }
}

fn stitch_grid(panels: &[Vec<u8>], cols: usize, rows: usize, pw: u32, ph: u32) -> Vec<u8> {
    let w = pw as usize;
    let h = ph as usize;
    let total_w = w * cols;
    let total_h = h * rows;
    let mut out = vec![0u8; total_w * total_h * 4];
    for r in 0..rows {
        for c in 0..cols {
            let panel = &panels[r * cols + c];
            for y in 0..h {
                let src = y * w * 4;
                let dst = ((r * h + y) * total_w + c * w) * 4;
                out[dst..dst + w * 4].copy_from_slice(&panel[src..src + w * 4]);
            }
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

fn render_software(
    mesh: &MeshData,
    eye: V3,
    target: V3,
    w_u: u32,
    h_u: u32,
    far: f32,
    draw_ground: bool,
) -> Vec<u8> {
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

    if draw_ground {
        let rad = 0.68;
        let gy = -0.002;
        let ground_tris = [
            ([-rad, gy, -rad], [rad, gy, rad], [rad, gy, -rad]),
            ([-rad, gy, -rad], [-rad, gy, rad], [rad, gy, rad]),
        ];
        for (p0, p1, p2) in ground_tris {
            raster_tri(&mut fb, &mut zbuf, w, h, project(p0), project(p1), project(p2), |_, _, _| [56, 62, 72]);
        }
    }

    let l_key = math3::normalize([0.46, 0.72, 0.52]);
    let l_fill = math3::normalize([-0.60, 0.24, 0.48]);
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
            let lit = 0.28 + 0.64 * diff_k + 0.22 * diff_f + nv * nv * 0.12;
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
