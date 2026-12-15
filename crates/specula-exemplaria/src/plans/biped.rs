//! `biped`: realistic measured people from `specula-corpus` (ANSUR II, NATICK/TR-15/007) via
//! `"op": "homo_body"` with 29-bone facial expressions (`villager`, `soldier`, `elder`), plus
//! derived humanoids (`zombie` wasted fleshed undead, `humanoid_robot` articulated industrial
//! android, and `humanoid_alien` traits pushed past measured human bounds and explicitly tagged
//! `"outside_measured_people"`).
//!
//! All fleshed heads are bald / minimal-cap (hair & hair mechanics belong to Part 11b).
//! Locomotion clips use the CC0 Nuckols 2020 measured walking/running/incline curves (`H10`),
//! Killeen 2017 walking arm-swing ranges (`H10-2`), and Senden 2024 pelvic/trunk ranges (`H1`).

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::normalis;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::plans::rigid::{box_bevel, box_between, cyl_along_x, cyl_between, cyl_y, sphere_at};
use crate::write::{m, ratio, Writing};
use specula_core::hash::stream_seed;
use specula_core::rng::Rng;
use specula_core::Json;
use specula_corpus::{ansur, balance, body::ANKLE_ALONG_FOOT, Body as CorpusBody, Joint, Sex, Side};

pub struct BipedPlan;

/// The plan.
pub static PLAN: BipedPlan = BipedPlan;

static SIZE: SizeDef = SizeDef {
    name: "stature",
    unit: Unit::Metre,
    mean: 1.70,
    sd: 0.075,
    range: [1.20, 2.50],
    about: "standing height in metres (ANSUR II adult survey 1.409-1.993 m; derived forms may scale beyond)",
};

static NUMBERS: [NumberDef; 14] = [
    NumberDef { name: "age_years", unit: Unit::Ratio, share: 30.0, exponent: 0.0, traits: &[], range: [17.0, 58.0], about: "adult age in years within ANSUR II measured bounds (17-58 y)" },
    NumberDef { name: "build_factor", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[("build", 1.0)], range: [0.55, 1.55], about: "weight ratio relative to stature-expected ANSUR II mean (1.0 = average)" },
    NumberDef { name: "head_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[], range: [0.65, 1.55], about: "cranium and head scale multiplier about the atlanto-occipital joint" },
    NumberDef { name: "leg_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[("limbs", 1.0)], range: [0.70, 1.45], about: "leg length multiplier from ankle to hip" },
    NumberDef { name: "arm_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[("limbs", 1.0)], range: [0.70, 1.45], about: "arm length multiplier from shoulder to hand" },
    NumberDef { name: "limb_slender", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[("build", 0.5)], range: [0.55, 1.50], about: "limb girth multiplier (<1.0 slender/wasted, >1.0 muscular)" },
    NumberDef { name: "shoulder_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[("frame", 1.0)], range: [0.65, 1.45], about: "biacromial shoulder and upper-chest breadth multiplier" },
    NumberDef { name: "waist_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[("build", 0.5)], range: [0.65, 1.45], about: "waist breadth multiplier" },
    NumberDef { name: "eye_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[], range: [0.70, 1.70], about: "eyeball and orbital opening scale multiplier (>1.2 outside measured people)" },
    NumberDef { name: "jaw_narrow", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[], range: [0.65, 1.30], about: "jaw and chin breadth multiplier (<0.85 slender V-jaw)" },
    NumberDef { name: "nose_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[], range: [0.40, 1.80], about: "nose projection and alar breadth scale multiplier (1.0 = measured)" },
    NumberDef { name: "ear_scale", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[], range: [0.40, 1.80], about: "ear length and protrusion scale multiplier (1.0 = measured)" },
    NumberDef { name: "brow_ridge", unit: Unit::Ratio, share: 1.0, exponent: 0.0, traits: &[], range: [0.10, 2.0], about: "supraorbital brow-ridge prominence multiplier (1.0 = measured)" },
    NumberDef { name: "iris_ratio", unit: Unit::Ratio, share: 0.44, exponent: 0.0, traits: &[], range: [0.25, 0.65], about: "iris radius share of eyeball radius (0.44 = realistic human default)" },
];

static RELATIONS: [RelationDef; 0] = [];

static TRAITS: [TraitDef; 3] = [
    TraitDef { name: "build", spread: 0.06, about: "body mass, waist and limb fullness together" },
    TraitDef { name: "limbs", spread: 0.03, about: "leg and arm segment lengths together" },
    TraitDef { name: "frame", spread: 0.03, about: "shoulder and torso skeletal breadth" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "skin", hint: "#d4a88c", about: "fleshed skin, face, hands and feet" },
    RoleDef { name: "eye", hint: "#4a6c8a", about: "iris and robot optic visor" },
    RoleDef { name: "hull", hint: "#c8ced6", about: "android outer chassis and limb shells" },
    RoleDef { name: "panel", hint: "#3a4048", about: "android dark frame, actuator joints and collar" },
];

static OPTIONS: [OptionDef; 3] = [
    OptionDef { name: "form", values: &["human", "zombie", "robot", "alien"], default: "human", about: "body form: measured human, wasted fleshed zombie, rigid android robot, or alien outside measured people" },
    OptionDef { name: "sex", values: &["mixed", "female", "male"], default: "mixed", about: "ANSUR II reference sex (mixed alternates male/female deterministically across seeded crowds)" },
    OptionDef { name: "expressions", values: &["on", "off"], default: "on", about: "whether fleshed heads carry the 10-bone facial expression layer (29 bones total)" },
];

static MOTIONS: [MotionDef; 14] = [
    MotionDef { name: "walk", generator: "gait", patterns: &[], presets: &["measured", "shamble"], froude: true, about: "measured human walk (H10 Nuckols 2020 + Killeen 2017 arm swing) or undead shamble" },
    MotionDef { name: "run", generator: "gait", patterns: &[], presets: &["measured"], froude: true, about: "measured human run (H10 Nuckols 2020 2.25 m/s curves with double float)" },
    MotionDef { name: "idle", generator: "idle", patterns: &[], presets: &["stand", "guard", "elder", "shamble"], froude: false, about: "balanced standing idle with breathing and subtle look" },
    MotionDef { name: "turn", generator: "gait", patterns: &[], presets: &["right", "left"], froude: false, about: "in-place 90-degree 2-step pivot turn with planted stance" },
    MotionDef { name: "stairs", generator: "gait", patterns: &[], presets: &["ascent"], froude: false, about: "stair ascent cycle from Nuckols 2020 up15 incline curves" },
    MotionDef { name: "attack", generator: "swing", patterns: &[], presets: &["strike", "lunge"], froude: false, about: "melee strike or undead lunge with planted feet" },
    MotionDef { name: "hit", generator: "recoil", patterns: &[], presets: &[], froude: false, about: "upper-body hit stagger with damped spring recovery" },
    MotionDef { name: "death", generator: "collapse", patterns: &[], presets: &["topple"], froude: false, about: "forward topple collapse with arm reach" },
    MotionDef { name: "happy", generator: "expression", patterns: &[], presets: &[], froude: false, about: "Duchenne smile (FACS AU6 + AU12, Schutte 2023 ~9.4 mm)" },
    MotionDef { name: "angry", generator: "expression", patterns: &[], presets: &[], froude: false, about: "brow furrow and tight mouth snarl (FACS AU4 + AU7 + AU23/26)" },
    MotionDef { name: "surprised", generator: "expression", patterns: &[], presets: &[], froude: false, about: "brow raise, wide eyes and jaw drop (FACS AU1 + AU2 + AU5 + AU26)" },
    MotionDef { name: "sad", generator: "expression", patterns: &[], presets: &[], froude: false, about: "inner brow raise and depressed lip corners (FACS AU1 + AU4 + AU15)" },
    MotionDef { name: "blink", generator: "expression", patterns: &[], presets: &[], froude: false, about: "upper eyelid blink (FACS AU45)" },
    MotionDef { name: "talk", generator: "expression", patterns: &[], presets: &[], froude: false, about: "syllable-rate viseme mouth cycle (B4 MPEG-4/Oculus)" },
];

/// Natural human skin, lip and iris tones (sRGB hex, diverse crowd palette inspired by B7).
const HUMAN_PALETTES: [(&str, &str, &str); 6] = [
    ("#e0bca2", "#b87a74", "#4b6982"), // fair warm, slate-blue iris
    ("#d4a484", "#aa6b65", "#5a422b"), // light peach, warm hazel-brown iris
    ("#c18e6b", "#995c57", "#3f2b1e"), // olive-tan, dark brown iris
    ("#a67452", "#834c48", "#352418"), // warm golden-brown, brown iris
    ("#84573d", "#6c3f3d", "#2c1e15"), // rich chestnut, deep brown iris
    ("#633f2d", "#553331", "#241812"), // deep umber, dark espresso iris
];

/// Non-age ANSUR II corpus traits drawn for seeded crowd individuality.
const CROWD_TRAITS: [&str; 12] = [
    "legs", "arms", "shoulders", "hips", "chest", "waist", "neck", "biceps", "thighs", "calves", "head", "feet",
];

fn draw_normal_trunc(seed: u64, tag: &str, spread: f64, limit: f64) -> f64 {
    let mut rng = Rng::new(stream_seed(seed, tag), 0);
    let u = ((rng.next_u64() >> 11) as f64 + 0.5) * (1.0 / (1u64 << 53) as f64);
    let z = normalis::truncated(u, [-limit, limit]);
    z * spread
}

fn pick_sex(sex_opt: &str, kind: &str, seed: Option<u64>, target_base_stature: f64) -> Sex {
    match sex_opt {
        "male" => Sex::Male,
        "female" => Sex::Female,
        _ => {
            // Respect the specimen's drawn stature without silently shifting or clamping it:
            // when a drawn stature lies outside one sex's ANSUR II stature bounds, pick the sex
            // whose measured survey covers that stature.
            let [_, f_hi] = ansur::statures(Sex::Female).map(|mm| mm / 1000.0);
            let [m_lo, _] = ansur::statures(Sex::Male).map(|mm| mm / 1000.0);
            if target_base_stature > f_hi - 0.005 {
                Sex::Male
            } else if target_base_stature < m_lo + 0.005 {
                Sex::Female
            } else {
                match seed {
                    None => Sex::Female,
                    Some(k) => {
                        if (stream_seed(k, &format!("{kind}/sex")) & 1) == 1 {
                            Sex::Male
                        } else {
                            Sex::Female
                        }
                    }
                }
            }
        }
    }
}

impl Plan for BipedPlan {
    fn name(&self) -> &'static str {
        "biped"
    }
    fn about(&self) -> &'static str {
        "ANSUR II people (villager, soldier, elder) and derived humanoids (zombie, robot, alien)"
    }
    fn category(&self) -> &'static str {
        "creature"
    }
    fn size(&self) -> &'static SizeDef {
        &SIZE
    }
    fn numbers(&self) -> &'static [NumberDef] {
        &NUMBERS
    }
    fn traits(&self) -> &'static [TraitDef] {
        &TRAITS
    }
    fn roles(&self) -> &'static [RoleDef] {
        &ROLES
    }
    fn options(&self) -> &'static [OptionDef] {
        &OPTIONS
    }
    fn motions(&self) -> &'static [MotionDef] {
        &MOTIONS
    }
    fn relations(&self) -> &'static [RelationDef] {
        &RELATIONS
    }

    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        let form = s.option("form");
        let sex_opt = s.option("sex");
        let expr_on = s.option("expressions") != "off" && form != "robot";

        let hip_y = if form == "robot" {
            write_robot(s, w)?
        } else {
            write_fleshed(s, w, form, sex_opt, expr_on)?
        };

        write_motions(s, w, form, hip_y, expr_on);
        Ok(())
    }
}

fn write_fleshed(
    s: &Specimen,
    w: &mut Writing,
    form: &str,
    sex_opt: &str,
    expr_on: bool,
) -> Result<f64, Error> {
    let head_scale = s.get("head_scale");
    let leg_scale = s.get("leg_scale");
    let arm_scale = s.get("arm_scale");
    let limb_slender = s.get("limb_slender");
    let shoulder_scale = s.get("shoulder_scale");
    let waist_scale = s.get("waist_scale");
    let eye_scale = s.get("eye_scale");
    let jaw_narrow = s.get("jaw_narrow");
    let nose_scale = s.get("nose_scale");
    let ear_scale = s.get("ear_scale");
    let brow_ridge = s.get("brow_ridge");
    let iris_ratio = s.get("iris_ratio");

    // Honor the specimen's drawn `stature` directly (zero silent shift on `sex = "mixed"`!).
    // When `leg_scale` or `head_scale` != 1.0 (e.g. `humanoid_alien` or seeded `limbs` variation),
    // solve the underlying corpus `base_stature` (and `trunk_scale` only if clamped at an ANSUR
    // stature corner) so the built standing height matches drawn `s.size.value` within < 0.5%.
    let target_h = s.size.value;
    let est_mult = 0.043 + 0.487 * leg_scale + 0.397 + 0.073 * head_scale;
    let est_base = target_h / est_mult.max(0.5);
    let sex = pick_sex(sex_opt, &s.kind, s.seed, est_base);
    let sex_str = match sex {
        Sex::Female => "female",
        Sex::Male => "male",
    };
    let [h_lo, h_hi] = ansur::statures(sex).map(|mm| mm / 1000.0);
    let typical = CorpusBody::typical(sex);

    let base_stature_0 = est_base.clamp(h_lo + 0.005, h_hi - 0.005);
    let probe_body = CorpusBody::with_build(sex, base_stature_0, 0.0).unwrap_or_else(|_| typical.clone());
    let p_frame = probe_body.frame();
    let p_ankle = p_frame.at(Joint::Ankle(Side::Left))[1];
    let p_hip = p_frame.at(Joint::Hip(Side::Left))[1];
    let p_head = p_frame.at(Joint::Head)[1];
    let p_vert = p_frame.at(Joint::Vertex)[1];
    let h_probe = p_ankle + (p_hip - p_ankle) * leg_scale + (p_head - p_hip) + (p_vert - p_head) * head_scale;
    let stature = round((base_stature_0 * (target_h / h_probe.max(0.5))).clamp(h_lo + 0.005, h_hi - 0.005), Unit::Metre);

    // Weight from stature-expected ANSUR II weight scaled by `build_factor`, clamped safely inside
    // measured BMI limits for this sex and stature.
    let [w_lo, w_hi] = CorpusBody::weights(sex, stature);
    let expected_w = CorpusBody::with_build(sex, stature, 0.0)
        .map_or(typical.weight(), |b| b.weight());
    let weight = round((expected_w * s.get("build_factor")).clamp(w_lo + 0.5, w_hi - 0.5), Unit::Ratio);
    let age = round(s.get("age_years").clamp(17.0, 58.0), Unit::Ratio);

    // Zero hardcoded Rust trait biases: canonical (`seed = None`) specimens come 100% from
    // `.kind.json`. Seeded crowds add zero-mean individual ANSUR II trait variation with L2 norm
    // <= 2.5 (so combined with any age in 17..58 y, total norm stays strictly < ALWAYS_A_BODY = 4.0
    // with zero silent damping fallback needed!).
    let mut accepted_traits: Vec<(&'static str, f64)> = Vec::new();
    if let Some(seed) = s.seed {
        for &tname in &CROWD_TRAITS {
            let v = draw_normal_trunc(seed, &format!("{}/corpus/{tname}", s.kind), 0.52, 2.0);
            if v.abs() >= 0.01 {
                accepted_traits.push((tname, v));
            }
        }
        let norm2: f64 = accepted_traits.iter().map(|(_, v)| v * v).sum();
        if norm2 > 2.5 * 2.5 {
            let k = 2.5 / norm2.sqrt();
            for (_, v) in &mut accepted_traits {
                *v *= k;
            }
        }
        for (_, v) in &mut accepted_traits {
            *v = round(*v, Unit::Ratio);
        }
        accepted_traits.retain(|&(_, v)| v.abs() >= 0.01);
    }

    let body = CorpusBody::new(sex, stature, weight)
        .and_then(|b| b.with_age(age))
        .and_then(|b| if accepted_traits.is_empty() { Ok(b) } else { b.with_traits(&accepted_traits) })
        .map_err(|er| Error::new("out_of_range", "biped", format!("specula-corpus rejected {}: {er}", s.kind)))?;

    // If `base_stature` hit an ANSUR II corner, adjust `trunk_scale` cleanly so built standing
    // height still matches drawn `target_h`.
    let upright = body.frame();
    let u_ankle = upright.at(Joint::Ankle(Side::Left))[1];
    let u_hip = upright.at(Joint::Hip(Side::Left))[1];
    let u_head = upright.at(Joint::Head)[1];
    let u_vert = upright.at(Joint::Vertex)[1];
    let u_leg_scaled = (u_hip - u_ankle) * leg_scale;
    let u_head_scaled = (u_vert - u_head) * head_scale;
    let u_trunk = (u_head - u_hip).max(0.15);
    let h_without_trunk_adj = u_ankle + u_leg_scaled + u_trunk + u_head_scaled;
    let trunk_scale = if (h_without_trunk_adj - target_h).abs() > 0.004 * target_h {
        round(((target_h - u_ankle - u_leg_scaled - u_head_scaled) / u_trunk).clamp(0.75, 1.25), Unit::Ratio)
    } else {
        1.0
    };

    let mut ov_pairs: Vec<(&'static str, Json)> = Vec::new();
    let mut push_ov = |k: &'static str, v: f64, default: f64| {
        if (v - default).abs() > 1e-3 {
            ov_pairs.push((k, ratio(v)));
        }
    };
    push_ov("head_scale", head_scale, 1.0);
    push_ov("trunk_scale", trunk_scale, 1.0);
    push_ov("leg_scale", leg_scale, 1.0);
    push_ov("arm_scale", arm_scale, 1.0);
    push_ov("limb_slender", limb_slender, 1.0);
    push_ov("torso_chest", shoulder_scale, 1.0);
    push_ov("torso_waist", waist_scale, 1.0);
    push_ov("eye_scale", eye_scale, 1.0);
    push_ov("jaw_narrow", jaw_narrow, 1.0);
    push_ov("nose_scale", nose_scale, 1.0);
    push_ov("ear_scale", ear_scale, 1.0);
    push_ov("brow_ridge", brow_ridge, 1.0);
    push_ov("iris_ratio", iris_ratio, 0.44);

    // Choose deterministic skin/lip/iris colors.
    let (skin_hex, lip_hex, iris_hex, sclera_hex) = match form {
        "zombie" => ("#8e967c", "#504246", "#bcc2a8", "#d6d4be"),
        "alien" => ("#98aab6", "#6b7b86", "#141820", "#1c222b"),
        _ => {
            let idx = match s.seed {
                None => 1usize,
                Some(k) => (stream_seed(k, &format!("{}/tone", s.kind)) as usize) % HUMAN_PALETTES.len(),
            };
            let (sk, lp, ir) = HUMAN_PALETTES[idx];
            (sk, lp, ir, "#edeae4")
        }
    };

    let build_common = |include_colors: bool| -> Vec<(&'static str, Json)> {
        let mut fields = vec![
            ("sex", Json::from(sex_str)),
            ("stature", m(stature)),
            ("weight", ratio(weight)),
            ("age", ratio(age)),
        ];
        if !accepted_traits.is_empty() {
            fields.push(("traits", Json::obj(accepted_traits.iter().map(|&(k, v)| (k, ratio(v))))));
        }
        if expr_on {
            fields.push(("expressions", Json::from(true)));
        }
        if !ov_pairs.is_empty() {
            fields.push(("overrides", Json::obj(ov_pairs.clone())));
        }
        if include_colors {
            fields.push((
                "colors",
                Json::obj([
                    ("skin", Json::from(skin_hex)),
                    ("lip", Json::from(lip_hex)),
                    ("iris", Json::from(iris_hex)),
                    ("sclera", Json::from(sclera_hex)),
                ]),
            ));
        }
        fields
    };

    let mut rig_fields = build_common(false);
    rig_fields.push(("jaw", Json::from(true)));
    w.homo_rig(Json::obj(rig_fields), if expr_on { 29 } else { 19 });

    let mut shape_fields = vec![("op", Json::from("homo_body")), ("subdiv", Json::from(1))];
    shape_fields.extend(build_common(true));
    w.smooth_angle(65.0);
    w.homo_body_part("body", "skin", Json::obj(shape_fields))?;

    // Compute built posed metrics directly from the A-pose `specula-corpus` frame (`arms=35, legs=7`).
    let posed = upright.spread(35.0, 7.0);
    let ankle_y = posed.at(Joint::Ankle(Side::Left))[1];
    let hip0_y = posed.at(Joint::Hip(Side::Left))[1];
    let head0_y = posed.at(Joint::Head)[1];
    let vertex0_y = posed.at(Joint::Vertex)[1];
    let hip_y = ankle_y + (hip0_y - ankle_y) * leg_scale;
    let built_h = hip_y + (head0_y - hip0_y) * trunk_scale + (vertex0_y - head0_y) * head_scale;
    let bal = balance(sex, &upright);

    w.fact("stature_built", built_h, "m");
    w.fact("hip_height", hip_y, "m");
    w.fact("age", age, "y");
    w.fact("weight_kg", weight, "kg");
    w.fact("balance_margin", bal.margin, "m");
    if form == "alien" {
        w.fact("outside_measured_people", 1.0, "flag");
    }
    Ok(hip_y)
}

/// Builds a sleek, articulated rigid humanoid android (`form = "robot"`) on the 19-bone human rig
/// (`hips`, `spine`, `chest`, `neck`, `head`, `jaw`, limbs) with bevelled `hull` armor plates,
/// dark `panel` actuator housings, and glowing `eye` optical visor bar (D1/D3 inspired).
fn write_robot(s: &Specimen, w: &mut Writing) -> Result<f64, Error> {
    let corpus = CorpusBody::typical(Sex::Male);
    let cframe = corpus.frame();
    let ch = corpus.stature();
    let ch_mm = corpus.dimension("stature").unwrap_or(ch * 1000.0);

    let stature = s.size.value;
    let leg_s = s.get("leg_scale");
    let arm_s = s.get("arm_scale");
    let sh_s = s.get("shoulder_scale");
    let waist_s = s.get("waist_scale");
    let head_s = s.get("head_scale");
    let slim = s.get("limb_slender");

    let ankle_y = round((cframe.at(Joint::Ankle(Side::Left))[1] / ch * stature).max(0.045), Unit::Metre);
    let shin_l = (cframe.at(Joint::Knee(Side::Left))[1] - cframe.at(Joint::Ankle(Side::Left))[1]) / ch * stature * leg_s;
    let thigh_l = (cframe.at(Joint::Hip(Side::Left))[1] - cframe.at(Joint::Knee(Side::Left))[1]) / ch * stature * leg_s;
    let knee_y = ankle_y + shin_l;
    let hip_y = knee_y + thigh_l;
    let head_h = (cframe.at(Joint::Vertex)[1] - cframe.at(Joint::Neck)[1]) / ch * stature * head_s;
    // Size `torso_h` so total robot height `vertex_y` matches drawn `stature` directly even when
    // `leg_scale` or `head_scale` vary across seeds (within <= 0.5%).
    let torso_h = (stature - hip_y - head_h).max(0.22 * stature);
    let waist_y = hip_y + 0.25 * torso_h;
    let chest_y = hip_y + 0.48 * torso_h;
    let sh_y = hip_y + 0.88 * torso_h;
    let neck_y = hip_y + torso_h;
    let head_y = neck_y + 0.28 * head_h;
    let vertex_y = head_y + 0.72 * head_h;

    let sh_w = (corpus.dimension("biacromial_breadth").unwrap_or(415.0) / ch_mm) * stature * sh_s;
    let pel_w = (corpus.dimension("hip_breadth").unwrap_or(340.0) / ch_mm) * stature * (0.5 + 0.5 * waist_s);
    let chest_d = (corpus.dimension("chest_depth").unwrap_or(245.0) / ch_mm) * stature;
    let foot_l = (corpus.dimension("foot_length").unwrap_or(270.0) / ch_mm) * stature;
    let foot_w = (corpus.dimension("foot_breadth_horizontal").unwrap_or(101.0) / ch_mm) * stature;
    let ua_l = (corpus.dimension("acromion_radiale_length").unwrap_or(335.0) / ch_mm) * stature * arm_s;
    let fa_l = (corpus.dimension("radiale_stylion_length").unwrap_or(269.0) / ch_mm) * stature * arm_s;
    let hand_l = 0.105 * stature * arm_s;

    let hip_x = 0.30 * pel_w;
    let sh_x = 0.52 * sh_w;
    let jr = 0.024 * stature * slim; // actuator joint radius

    // Standard 19-bone human rig (`hips` matches `homo_body` and `auto_body`).
    w.bone("root", None, [0.0; 3], Some([0.0, 0.1 * stature, 0.0]));
    w.bone("hips", Some("root"), [0.0, hip_y, 0.0], Some([0.0, waist_y, 0.0]));
    w.bone("spine", Some("hips"), [0.0, waist_y, 0.0], Some([0.0, chest_y, 0.0]));
    w.bone("chest", Some("spine"), [0.0, chest_y, 0.0], Some([0.0, neck_y, 0.0]));
    w.bone("neck", Some("chest"), [0.0, neck_y, 0.0], Some([0.0, head_y, 0.0]));
    w.bone("head", Some("neck"), [0.0, head_y, 0.0], Some([0.0, vertex_y, 0.0]));
    w.bone("jaw", Some("head"), [0.0, head_y + 0.08 * head_h, 0.04 * head_h], Some([0.0, head_y - 0.18 * head_h, 0.36 * head_h]));

    // 1. Pelvis chassis + hip rotary actuators.
    box_bevel(w, "pelvis_armor", "hull", "hips", [0.84 * pel_w, 0.16 * torso_h, 0.78 * chest_d], 0.35 * jr, [0.0, hip_y - 0.05 * torso_h, 0.0])?;
    cyl_along_x(w, "hip_axle", "panel", "hips", -hip_x - 0.5 * jr, hip_y, 0.0, 0.95 * jr, 2.0 * hip_x + jr, 12)?;

    // 2. Articulated waist actuator column (overlaps cleanly into pelvis and chest).
    let waist_w = 0.72 * pel_w * waist_s;
    cyl_y(w, "waist_core", "panel", "spine", [0.0, hip_y + 0.06 * torso_h, 0.0], 0.40 * waist_w, 0.44 * waist_w, 0.48 * torso_h, 12)?;
    box_bevel(w, "abdomen_plate", "hull", "spine", [0.82 * waist_w, 0.24 * torso_h, 0.68 * chest_d], 0.25 * jr, [0.0, waist_y - 0.01 * torso_h, 0.04 * chest_d])?;

    // 3. Chest armored cuirass, glowing chest power core, backpack & shoulder mounts.
    let chest_h = neck_y - chest_y;
    box_bevel(w, "chest_frame", "panel", "chest", [0.82 * sh_w, 0.84 * chest_h, 0.84 * chest_d], 0.30 * jr, [0.0, chest_y + 0.04 * chest_h, -0.02 * chest_d])?;
    box_bevel(w, "chest_cuirass", "hull", "chest", [0.90 * sh_w, 0.74 * chest_h, 0.96 * chest_d], 0.45 * jr, [0.0, chest_y + 0.12 * chest_h, 0.05 * chest_d])?;
    box_bevel(w, "power_pack", "panel", "chest", [0.54 * sh_w, 0.66 * chest_h, 0.36 * chest_d], 0.25 * jr, [0.0, chest_y + 0.16 * chest_h, -0.56 * chest_d])?;
    box_bevel(w, "chest_core", "eye", "chest", [0.22 * sh_w, 0.14 * chest_h, 0.10 * chest_d], 0.12 * jr, [0.0, chest_y + 0.44 * chest_h, 0.52 * chest_d])?;
    box_bevel(w, "collar_ring", "panel", "chest", [0.46 * sh_w, 0.14 * chest_h, 0.54 * chest_d], 0.20 * jr, [0.0, neck_y - 0.06 * chest_h, 0.0])?;

    // 4. Neck actuator + sculpted android helmet, optical visor & chin plate.
    cyl_y(w, "neck_strut", "panel", "neck", [0.0, neck_y, 0.0], 0.88 * jr, 0.80 * jr, head_y - neck_y + 0.08 * head_h, 12)?;
    let head_w = 0.66 * head_h;
    let head_l = 0.84 * head_h;
    box_bevel(w, "helmet_shell", "hull", "head", [head_w, 0.76 * head_h, head_l], 0.14 * head_h, [0.0, head_y - 0.02 * head_h, 0.02 * head_l])?;
    box_bevel(w, "helmet_crest", "panel", "head", [0.22 * head_w, 0.10 * head_h, 0.78 * head_l], 0.02 * head_h, [0.0, head_y + 0.68 * head_h, -0.02 * head_l])?;
    box_bevel(w, "visor_bezel", "panel", "head", [0.88 * head_w, 0.22 * head_h, 0.18 * head_l], 0.02 * head_h, [0.0, head_y + 0.26 * head_h, 0.44 * head_l])?;
    box_bevel(w, "optic_visor", "eye", "head", [0.76 * head_w, 0.11 * head_h, 0.10 * head_l], 0.015 * head_h, [0.0, head_y + 0.31 * head_h, 0.50 * head_l])?;
    // Overlap cleanly into the lower helmet shell (zero floating jaw gap).
    box_bevel(w, "chin_guard", "hull", "jaw", [0.56 * head_w, 0.20 * head_h, 0.36 * head_l], 0.03 * head_h, [0.0, head_y - 0.16 * head_h, 0.26 * head_l])?;

    // 5. Articulated legs with actuator joints and flat grounded feet (`y = 0.0`).
    let heel_z = -ANKLE_ALONG_FOOT * foot_l;
    let toe_z = (1.0 - ANKLE_ALONG_FOOT) * foot_l;
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        let lx = sx * hip_x;
        let p_hip = [lx, hip_y, 0.0];
        let p_knee = [lx, knee_y, 0.015 * thigh_l];
        let p_ankle = [lx, ankle_y, 0.0];
        let th = format!("thigh_{side}");
        let sh = format!("shin_{side}");
        let ft = format!("foot_{side}");
        w.bone(&th, Some("hips"), p_hip, Some(p_knee));
        w.bone(&sh, Some(&th), p_knee, Some(p_ankle));
        w.bone(&ft, Some(&sh), p_ankle, Some([lx, 0.0, toe_z]));

        sphere_at(w, &format!("hip_joint_{side}"), "panel", &th, p_hip, 1.35 * jr, 1)?;
        cyl_between(w, &format!("thigh_frame_{side}"), "panel", &th, p_hip, p_knee, 1.15 * jr, 0.95 * jr, 10)?;
        box_between(w, &format!("thigh_armor_{side}"), "hull", &th, [lx, hip_y - 0.08 * thigh_l, 0.01 * thigh_l], [lx, knee_y + 0.10 * thigh_l, 0.02 * thigh_l], 2.55 * jr, 2.75 * jr)?;
        cyl_along_x(w, &format!("knee_joint_{side}"), "panel", &sh, lx - 1.35 * jr, knee_y, p_knee[2], 1.12 * jr, 2.70 * jr, 12)?;
        cyl_between(w, &format!("shin_frame_{side}"), "panel", &sh, p_knee, p_ankle, 0.95 * jr, 0.78 * jr, 10)?;
        box_between(w, &format!("shin_armor_{side}"), "hull", &sh, [lx, knee_y - 0.08 * shin_l, 0.025 * shin_l], [lx, ankle_y + 0.10 * shin_l, 0.005 * shin_l], 2.05 * jr, 2.25 * jr)?;
        cyl_along_x(w, &format!("ankle_joint_{side}"), "panel", &ft, lx - 1.0 * jr, ankle_y, 0.0, 0.88 * jr, 2.0 * jr, 10)?;
        // Grounded foot strictly resting on y = 0.0.
        w.block(&format!("foot_sole_{side}"), "panel", &ft, [0.96 * foot_w, 0.28 * ankle_y, foot_l], [lx, 0.0, heel_z + 0.50 * foot_l])?;
        box_bevel(w, &format!("foot_shell_{side}"), "hull", &ft, [0.88 * foot_w, 0.68 * ankle_y, 0.80 * foot_l], 0.12 * ankle_y, [lx, 0.22 * ankle_y, heel_z + 0.48 * foot_l])?;
    }

    // 6. Articulated arms with shoulder pauldrons, elbow cylinders, forearm housings and manipulator hands.
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        let p_sh = [sx * sh_x, sh_y, 0.0];
        let p_el = [sx * (sh_x + 0.02 * stature), sh_y - ua_l, -0.01 * ua_l];
        let p_wr = [sx * (sh_x + 0.03 * stature), sh_y - ua_l - fa_l, 0.02 * ua_l];
        let p_hand = [p_wr[0], p_wr[1] - hand_l, p_wr[2] + 0.02 * hand_l];
        let ua = format!("upperarm_{side}");
        let fa = format!("forearm_{side}");
        let ha = format!("hand_{side}");
        w.bone(&ua, Some("chest"), p_sh, Some(p_el));
        w.bone(&fa, Some(&ua), p_el, Some(p_wr));
        w.bone(&ha, Some(&fa), p_wr, Some(p_hand));

        // Articulated clavicle strut connects shoulder joint solidly into the chest cuirass.
        cyl_between(w, &format!("clavicle_strut_{side}"), "panel", "chest", [sx * 0.34 * sh_w, sh_y, 0.0], p_sh, 0.90 * jr, 0.90 * jr, 10)?;
        sphere_at(w, &format!("shoulder_joint_{side}"), "panel", &ua, p_sh, 1.25 * jr, 1)?;
        box_bevel(w, &format!("shoulder_cap_{side}"), "hull", &ua, [2.7 * jr, 2.4 * jr, 3.0 * jr], 0.45 * jr, [p_sh[0] + sx * 0.4 * jr, p_sh[1] - 0.9 * jr, 0.0])?;
        cyl_between(w, &format!("upperarm_frame_{side}"), "panel", &ua, p_sh, p_el, 0.88 * jr, 0.78 * jr, 10)?;
        box_between(w, &format!("upperarm_armor_{side}"), "hull", &ua, [p_sh[0], p_sh[1] - 0.16 * ua_l, 0.0], [p_el[0], p_el[1] + 0.14 * ua_l, p_el[2]], 1.95 * jr, 1.95 * jr)?;
        cyl_along_x(w, &format!("elbow_joint_{side}"), "panel", &fa, p_el[0] - 1.0 * jr, p_el[1], p_el[2], 0.85 * jr, 2.0 * jr, 10)?;
        cyl_between(w, &format!("forearm_frame_{side}"), "panel", &fa, p_el, p_wr, 0.78 * jr, 0.65 * jr, 10)?;
        box_between(w, &format!("forearm_armor_{side}"), "hull", &fa, [p_el[0], p_el[1] - 0.12 * fa_l, p_el[2]], [p_wr[0], p_wr[1] + 0.10 * fa_l, p_wr[2]], 1.75 * jr, 1.85 * jr)?;
        box_bevel(w, &format!("hand_block_{side}"), "panel", &ha, [0.46 * hand_l, 0.92 * hand_l, 0.56 * hand_l], 0.08 * hand_l, [p_wr[0], p_wr[1] - 0.92 * hand_l, p_wr[2]])?;
    }

    w.fact("stature_built", vertex_y, "m");
    w.fact("hip_height", hip_y, "m");
    Ok(hip_y)
}

fn write_motions(s: &Specimen, w: &mut Writing, form: &str, hip_y: f64, expr_on: bool) {
    let is_zombie = form == "zombie";
    let is_elder = s.get("age_years") >= 46.0;
    let is_athletic = s.get("shoulder_scale") >= 1.04 && s.get("build_factor") >= 1.04;

    for def in &MOTIONS {
        let Some(motion) = w.motion(def.name) else { continue };
        match def.name {
            "walk" => {
                let shamble = is_zombie || motion.preset.as_deref() == Some("shamble");
                let fr = motion.froude.unwrap_or(if shamble { 0.09 } else if is_elder { 0.14 } else if is_athletic { 0.22 } else { 0.18 });
                let duty = if shamble { 0.68 } else if is_elder { 0.62 } else { 0.61 };
                let mut fields = vec![
                    ("name", Json::from("walk")),
                    ("kind", Json::from("gait")),
                    ("body", Json::from("auto")),
                    ("pattern", Json::from("biped_walk")),
                    ("style", Json::from("human_walk")),
                    ("froude", ratio(fr)),
                    ("duty", ratio(duty)),
                    ("note", Json::from(format!("measured H10 human walk at Froude {fr} for hips {hip_y:.3} m"))),
                ];
                if shamble {
                    fields.push(("limp", ratio(0.42)));
                    fields.push(("lean", Json::from(11.0)));
                    fields.push((
                        "arms",
                        Json::arr([
                            Json::obj([("upper", Json::from("upperarm_l")), ("fore", Json::from("forearm_l")), ("phase", Json::from(0.5)), ("swing", Json::from(7.0)), ("bend", Json::from(32.0))]),
                            Json::obj([("upper", Json::from("upperarm_r")), ("fore", Json::from("forearm_r")), ("phase", Json::from(0.0)), ("swing", Json::from(5.0)), ("bend", Json::from(24.0))]),
                        ]),
                    ));
                } else if is_elder {
                    fields.push(("lean", Json::from(3.0)));
                    fields.push(("roll", Json::from(3.2)));
                }
                w.clip(Json::obj(fields));
            }
            "run" => {
                let fr = motion.froude.unwrap_or(if is_athletic { 0.72 } else { 0.58 });
                w.clip(Json::obj([
                    ("name", Json::from("run")),
                    ("kind", Json::from("gait")),
                    ("body", Json::from("auto")),
                    ("pattern", Json::from("biped_run")),
                    ("style", Json::from("human_run")),
                    ("froude", ratio(fr)),
                    ("duty", ratio(0.39)),
                    ("note", Json::from(format!("measured H10 human run at Froude {fr} for hips {hip_y:.3} m"))),
                ]));
            }
            "idle" => {
                let mut fields = vec![
                    ("name", Json::from("idle")),
                    ("kind", Json::from("idle")),
                    ("body", Json::from("auto")),
                    ("duration", Json::from(2.4)),
                    ("bounce", m(0.004 * hip_y)),
                    ("sway", m(if is_zombie { 0.014 * hip_y } else { 0.007 * hip_y })),
                    ("roll", Json::from(if is_zombie { 2.5 } else { 1.0 })),
                    ("breathe", Json::from(if form == "robot" { 0.4 } else { 2.0 })),
                    ("breathe_scale", Json::from(if form == "robot" { 0.0 } else { 0.014 })),
                    ("look", Json::from(if is_athletic { 14.0 } else { 9.0 })),
                    ("note", Json::from("balanced standing idle with breathing and subtle sway")),
                ];
                if is_zombie {
                    fields.push(("lean", Json::from(10.0)));
                    fields.push(("wobble", Json::arr([Json::obj([("bone", Json::from("jaw")), ("axis", Json::from("x")), ("deg", Json::from(7.0)), ("cycles", Json::from(1))])])));
                } else if is_elder {
                    fields.push(("lean", Json::from(3.0)));
                }
                w.clip(Json::obj(fields));
            }
            "turn" => {
                let deg = if motion.preset.as_deref() == Some("left") { -90.0 } else { 90.0 };
                w.clip(Json::obj([
                    ("name", Json::from("turn")),
                    ("kind", Json::from("gait")),
                    ("body", Json::from("auto")),
                    ("style", Json::from("turn")),
                    ("loop", Json::from("once")),
                    ("duration", Json::from(0.9)),
                    ("turn_deg", Json::from(deg)),
                    ("note", Json::from("in-place 90-degree 2-step pivot turn with planted stance")),
                ]));
            }
            "stairs" => {
                w.clip(Json::obj([
                    ("name", Json::from("stairs")),
                    ("kind", Json::from("gait")),
                    ("body", Json::from("auto")),
                    ("pattern", Json::from("biped_walk")),
                    ("style", Json::from("stairs")),
                    ("froude", ratio(0.11)),
                    ("duty", ratio(0.62)),
                    ("note", Json::from("stair ascent cycle driven by Nuckols 2020 up15 incline curves")),
                ]));
            }
            "attack" => {
                let lunge = is_zombie || motion.preset.as_deref() == Some("lunge");
                let (windup, strike) = if lunge {
                    (
                        Json::obj([
                            ("chest", Json::obj([("rot", Json::arr([Json::from(-8.0), Json::from(-14.0), Json::from(0.0)]))])),
                            ("upperarm_r", Json::obj([("rot", Json::arr([Json::from(-105.0), Json::from(0.0), Json::from(-20.0)]))])),
                            ("forearm_r", Json::obj([("rot", Json::arr([Json::from(-45.0), Json::from(0.0), Json::from(0.0)]))])),
                            ("upperarm_l", Json::obj([("rot", Json::arr([Json::from(-75.0), Json::from(0.0), Json::from(15.0)]))])),
                            ("jaw", Json::obj([("rot", Json::arr([Json::from(16.0), Json::from(0.0), Json::from(0.0)]))])),
                        ]),
                        Json::obj([
                            ("chest", Json::obj([("rot", Json::arr([Json::from(16.0), Json::from(22.0), Json::from(0.0)]))])),
                            ("upperarm_r", Json::obj([("rot", Json::arr([Json::from(-35.0), Json::from(22.0), Json::from(15.0)]))])),
                            ("forearm_r", Json::obj([("rot", Json::arr([Json::from(-20.0), Json::from(0.0), Json::from(0.0)]))])),
                            ("jaw", Json::obj([("rot", Json::arr([Json::from(22.0), Json::from(0.0), Json::from(0.0)]))])),
                        ]),
                    )
                } else {
                    (
                        Json::obj([
                            ("spine", Json::obj([("rot", Json::arr([Json::from(-6.0), Json::from(-18.0), Json::from(0.0)]))])),
                            ("chest", Json::obj([("rot", Json::arr([Json::from(-6.0), Json::from(-16.0), Json::from(0.0)]))])),
                            ("upperarm_r", Json::obj([("rot", Json::arr([Json::from(-95.0), Json::from(0.0), Json::from(-22.0)]))])),
                            ("forearm_r", Json::obj([("rot", Json::arr([Json::from(-55.0), Json::from(0.0), Json::from(0.0)]))])),
                        ]),
                        Json::obj([
                            ("spine", Json::obj([("rot", Json::arr([Json::from(8.0), Json::from(20.0), Json::from(0.0)]))])),
                            ("chest", Json::obj([("rot", Json::arr([Json::from(10.0), Json::from(22.0), Json::from(0.0)]))])),
                            ("upperarm_r", Json::obj([("rot", Json::arr([Json::from(-50.0), Json::from(24.0), Json::from(12.0)]))])),
                            ("forearm_r", Json::obj([("rot", Json::arr([Json::from(-15.0), Json::from(0.0), Json::from(0.0)]))])),
                        ]),
                    )
                };
                w.clip(Json::obj([
                    ("name", Json::from("attack")),
                    ("kind", Json::from("swing")),
                    ("body", Json::from("auto")),
                    ("duration", Json::from(0.75)),
                    ("windup", Json::from(0.32)),
                    ("strike", Json::from(0.16)),
                    ("hold", Json::from(0.12)),
                    ("windup_pose", windup),
                    ("strike_pose", strike),
                    ("note", Json::from("melee strike with feet planted")),
                ]));
            }
            "hit" => {
                w.clip(Json::obj([
                    ("name", Json::from("hit")),
                    ("kind", Json::from("recoil")),
                    ("body", Json::from("auto")),
                    ("duration", Json::from(0.45)),
                    ("attack", Json::from(0.06)),
                    ("frequency", Json::from(3.2)),
                    ("damping", Json::from(0.42)),
                    (
                        "pose",
                        Json::obj([
                            ("spine", Json::obj([("rot", Json::arr([Json::from(-14.0), Json::from(8.0), Json::from(0.0)]))])),
                            ("chest", Json::obj([("rot", Json::arr([Json::from(-16.0), Json::from(10.0), Json::from(0.0)]))])),
                            ("head", Json::obj([("rot", Json::arr([Json::from(-12.0), Json::from(0.0), Json::from(0.0)]))])),
                        ]),
                    ),
                    ("note", Json::from("hit recoil stagger with feet planted")),
                ]));
            }
            "death" => {
                let stature = s.size.value;
                w.clip(Json::obj([
                    ("name", Json::from("death")),
                    ("kind", Json::from("collapse")),
                    ("body", Json::from("auto")),
                    ("duration", Json::from(1.2)),
                    ("style", Json::from("topple")),
                    ("direction", Json::from("back")),
                    ("drop", m(0.28 * hip_y)),
                    ("curl", Json::from(18.0)),
                    ("fall", Json::from(80.0)),
                    ("lie", m(0.030 * stature)),
                    ("reach", Json::from(20.0)),
                    ("note", Json::from("backward topple collapse onto ground")),
                ]));
            }
            "happy" | "angry" | "surprised" | "sad" | "blink" | "talk" if expr_on => {
                let (dur, lp, rate) = match def.name {
                    "blink" => (0.35, "loop", 60.0),
                    "talk" => (1.6, "loop", 30.0),
                    _ => (1.4, "once", 24.0),
                };
                w.clip(Json::obj([
                    ("name", Json::from(def.name)),
                    ("kind", Json::from("expression")),
                    ("preset", Json::from(def.name)),
                    ("duration", Json::from(dur)),
                    ("rate", Json::from(rate)),
                    ("loop", Json::from(lp)),
                    ("note", Json::from(format!("bone-driven B3/B4 facial expression ({})", def.name))),
                ]));
            }
            _ => {}
        }
    }
}
