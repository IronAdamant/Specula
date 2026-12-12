//! `walker`: rigid legged walking machines (stage M: bipedal combat/humanoid mechs and
//! four-legged robotic quadruped walkers).
//!
//! - `legs: "two"` (`biped_mech`, Unitree H1 / Atlas proportions, research D1 #33–35, D3-2,
//!   R7-2G Q32 M8/M9): `root` -> `pelvis` -> `torso` -> `head`, twin armored weapon arms
//!   (`upperarm_l/r` -> `forearm_l/r`), and twin 2-segment hydraulic legs (`thigh_l/r` ->
//!   `shin_l/r` -> `foot_l/r`) standing squarely on `y = 0`.
//! - `legs: "four"` (`quad_mech`, ANYmal / Unitree Go1 / Mini Cheetah proportions, research D1
//!   #19–32, R7-2G Q32 M6/M7/M10): `root` -> `pelvis` (armored sensor body) -> `head` (LiDAR
//!   turret) + four rigid articulated legs (`lf`, `rf`, `lh`, `rh`) in X-configuration.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::gaits;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::plans::rigid::{box_bevel, box_between, cyl_along_x, cyl_between, cyl_y};
use crate::write::{m, Writing};
use specula_core::Json;

pub struct Walker;

/// The plan.
pub static PLAN: Walker = Walker;

static SIZE: SizeDef = SizeDef {
    name: "height",
    unit: Unit::Metre,
    mean: 2.2,
    sd: 0.08,
    range: [0.35, 14.0],
    about: "overall standing height: the scale of the numbers' shares",
};

static NUMBERS: [NumberDef; 10] = [
    NumberDef { name: "hip_height", unit: Unit::Metre, share: 0.56, exponent: 1.0, traits: &[("legs_scale", 1.0)], range: [0.16, 9.0], about: "ground to hip joint axis" },
    NumberDef { name: "thigh_share", unit: Unit::Ratio, share: 0.50, exponent: 0.0, traits: &[], range: [0.35, 0.65], about: "thigh share of hip-to-ankle leg length (0.50 for H1 and ANYmal)" },
    NumberDef { name: "stance_width", unit: Unit::Metre, share: 0.24, exponent: 1.0, traits: &[("build", 1.0)], range: [0.08, 6.0], about: "left-to-right hip joint spacing" },
    NumberDef { name: "body_length", unit: Unit::Metre, share: 0.36, exponent: 1.0, traits: &[("build", 1.0)], range: [0.10, 10.0], about: "torso fore-aft depth (biped) or chassis length (quad)" },
    NumberDef { name: "body_width", unit: Unit::Metre, share: 0.34, exponent: 1.0, traits: &[("build", 1.0)], range: [0.10, 8.0], about: "armoured torso or quadruped chassis width" },
    NumberDef { name: "body_height", unit: Unit::Metre, share: 0.36, exponent: 1.0, traits: &[], range: [0.06, 6.0], about: "torso height (biped) or chassis depth (quad)" },
    NumberDef { name: "arm_length", unit: Unit::Metre, share: 0.34, exponent: 1.0, traits: &[], range: [0.06, 6.0], about: "biped weapon-arm length (unused on quad)" },
    NumberDef { name: "limb_thick", unit: Unit::Metre, share: 0.075, exponent: 1.0, traits: &[("build", 1.0)], range: [0.02, 2.0], about: "leg and arm housing section thickness" },
    NumberDef { name: "foot_length", unit: Unit::Metre, share: 0.17, exponent: 1.0, traits: &[], range: [0.04, 4.0], about: "foot sole fore-aft length" },
    NumberDef { name: "torso_yaw", unit: Unit::Degree, share: 28.0, exponent: 0.0, traits: &[], range: [5.0, 90.0], about: "torso / sensor turret scan half-angle (degrees)" },
];

static RELATIONS: [RelationDef; 3] = [
    RelationDef { name: "hips_clear_limbs", terms: &[("stance_width", 1.0), ("limb_thick", -1.6)], margin: 0.001, yields: "stance_width", about: "left and right hip legs stay clear of one another" },
    RelationDef { name: "body_fits_legs_length", terms: &[("body_length", 1.0), ("limb_thick", -2.2)], margin: 0.001, yields: "body_length", about: "chassis length clears fore and aft hip housings" },
    RelationDef { name: "hip_clears_foot", terms: &[("hip_height", 1.0), ("limb_thick", -2.2)], margin: 0.001, yields: "hip_height", about: "hip height leaves room for thigh, knee, shin and ankle" },
];

static TRAITS: [TraitDef; 2] = [
    TraitDef { name: "build", spread: 0.025, about: "chassis width, stance width and limb thickness together" },
    TraitDef { name: "legs_scale", spread: 0.025, about: "hip height" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "hull", hint: "#586670", about: "armoured chassis, torso plates and limb casings" },
    RoleDef { name: "panel", hint: "#383d42", about: "actuators, joints, struts, weapon barrels and feet" },
    RoleDef { name: "glass", hint: "#78b8d4", about: "cockpit canopy or LiDAR dome" },
    RoleDef { name: "eye", hint: "#ff6a2a", about: "optical sensor visor and status light" },
];

static OPTIONS: [OptionDef; 1] = [
    OptionDef { name: "legs", values: &["two", "four"], default: "two", about: "locomotion configuration: bipedal mech or four-legged robot walker" },
];

static MOTIONS: [MotionDef; 4] = [
    MotionDef { name: "walk", generator: "gait", patterns: &["lateral_walk"], presets: &[], froude: true, about: "walking gait at a Froude number on hip height" },
    MotionDef { name: "trot", generator: "gait", patterns: &["trot"], presets: &[], froude: true, about: "quadruped trotting gait at a Froude number on hip height" },
    MotionDef { name: "idle", generator: "idle", patterns: &[], presets: &[], froude: false, about: "standing standby with feet planted and sensor scan" },
    MotionDef { name: "scan", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "standing torso/head sensor sweep with legs planted" },
];

impl Plan for Walker {
    fn name(&self) -> &'static str {
        "walker"
    }
    fn about(&self) -> &'static str {
        "legged walking machines: bipedal combat mechs and quadruped robot walkers"
    }
    fn category(&self) -> &'static str {
        "machine"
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
        let n = |k: &str| s.get(k);
        let (hip_h, t_share, stance_w) = (n("hip_height"), n("thigh_share"), n("stance_width"));
        let (bl, bw, bh, arm_l) = (n("body_length"), n("body_width"), n("body_height"), n("arm_length"));
        let (lt, fl, yaw) = (n("limb_thick"), n("foot_length"), n("torso_yaw"));
        let legs = s.option("legs");

        if legs == "two" {
            write_biped(w, hip_h, t_share, stance_w, bl, bw, bh, arm_l, lt, fl, yaw)?;
        } else {
            write_quad(w, hip_h, t_share, stance_w, bl, bw, bh, lt, fl, yaw)?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn write_biped(
    w: &mut Writing,
    hip_h: f64,
    t_share: f64,
    stance_w: f64,
    bl: f64,
    bw: f64,
    bh: f64,
    arm_l: f64,
    lt: f64,
    fl: f64,
    yaw: f64,
) -> Result<(), Error> {
    let ankle_h = round((0.08 * hip_h).max(0.025), Unit::Metre);
    let leg_span = hip_h - ankle_h;
    let knee_y = ankle_h + leg_span * (1.0 - t_share);
    let knee_z = 0.035 * leg_span; // Slight forward bend locks forward-bending knee in IK.
    let torso_y = hip_h + 0.16 * bh;
    let head_y = torso_y + 0.84 * bh;

    w.bone("root", None, [0.0; 3], Some([0.0, 0.2 * hip_h, 0.0]));
    w.bone("pelvis", Some("root"), [0.0, hip_h, 0.0], Some([0.0, torso_y, 0.0]));
    w.bone("torso", Some("pelvis"), [0.0, torso_y, 0.0], Some([0.0, head_y, 0.0]));
    w.bone("head", Some("torso"), [0.0, head_y, 0.02 * bl], Some([0.0, head_y + 0.28 * bh, 0.02 * bl]));

    // Pelvis armoured waist block + hip axle shaft.
    box_bevel(w, "pelvis_block", "panel", "pelvis", [stance_w + 0.3 * lt, 0.24 * bh, 0.72 * bl], 0.06 * lt, [0.0, hip_h - 0.10 * bh, 0.0])?;
    cyl_along_x(w, "hip_axle", "panel", "pelvis", -0.52 * stance_w, hip_h, 0.0, 0.45 * lt, 1.04 * stance_w, 12)?;

    // Broad bevelled combat mech torso, cockpit canopy visor, glowing sensor strip & reactor pack.
    box_bevel(w, "torso_hull", "hull", "torso", [bw, 0.82 * bh, bl], 0.14 * lt, [0.0, torso_y, 0.0])?;
    box_bevel(w, "cockpit_visor", "glass", "torso", [0.58 * bw, 0.32 * bh, 0.22 * bl], 0.05 * lt, [0.0, torso_y + 0.36 * bh, 0.46 * bl])?;
    w.block("chest_sensor", "eye", "torso", [0.40 * bw, 0.06 * bh, 0.05 * bl], [0.0, torso_y + 0.24 * bh, 0.50 * bl])?;
    box_bevel(w, "reactor_pack", "panel", "torso", [0.68 * bw, 0.62 * bh, 0.36 * bl], 0.06 * lt, [0.0, torso_y + 0.12 * bh, -0.56 * bl])?;
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        box_bevel(w, &format!("pauldron_{side}"), "hull", "torso", [0.28 * bw, 0.26 * bh, 0.78 * bl], 0.06 * lt, [sx * (0.50 * bw + 0.10 * bw), torso_y + 0.60 * bh, 0.0])?;
    }

    // Sensor turret head + glowing optics + twin comms masts.
    box_bevel(w, "head_pod", "panel", "head", [0.36 * bw, 0.24 * bh, 0.44 * bl], 0.05 * lt, [0.0, head_y, 0.02 * bl])?;
    w.block("head_eye", "eye", "head", [0.28 * bw, 0.08 * bh, 0.08 * bl], [0.0, head_y + 0.09 * bh, 0.24 * bl])?;
    cyl_y(w, "antenna_l", "panel", "head", [0.14 * bw, head_y + 0.22 * bh, -0.10 * bl], 0.014 * bw, 0.008 * bw, 0.26 * bh, 6)?;

    // Twin articulated arms with forearm autocannon pods.
    let sh_y = torso_y + 0.64 * bh;
    let sh_x = 0.50 * bw + 0.62 * lt;
    let ua_l = 0.52 * arm_l;
    let fa_l = 0.48 * arm_l;
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        let p_sh = [sx * sh_x, sh_y, 0.0];
        let p_el = [sx * (sh_x + 0.10 * lt), sh_y - ua_l, -0.04 * arm_l];
        let fa_dz = (1.0 - 0.18_f64 * 0.18_f64).sqrt() * fa_l;
        let p_wr = [p_el[0], p_el[1] - 0.18 * fa_l, p_el[2] + fa_dz];
        let ua = format!("upperarm_{side}");
        let fa = format!("forearm_{side}");
        w.bone(&ua, Some("torso"), p_sh, Some(p_el));
        w.bone(&fa, Some(&ua), p_el, Some(p_wr));
        cyl_along_x(w, &format!("sh_joint_{side}"), "panel", &ua, p_sh[0] - 0.55 * lt, p_sh[1], p_sh[2], 0.58 * lt, 1.10 * lt, 12)?;
        box_between(w, &format!("arm_upper_{side}"), "hull", &ua, p_sh, p_el, 0.85 * lt, 0.85 * lt)?;
        cyl_along_x(w, &format!("el_joint_{side}"), "panel", &fa, p_el[0] - 0.52 * lt, p_el[1], p_el[2], 0.48 * lt, 1.04 * lt, 12)?;
        box_between(w, &format!("arm_pod_{side}"), "hull", &fa, p_el, p_wr, 0.92 * lt, 0.96 * lt)?;
        cyl_between(w, &format!("barrel_{side}"), "panel", &fa, p_wr, [p_wr[0], p_wr[1], p_wr[2] + 0.42 * fa_l], 0.22 * lt, 0.18 * lt, 10)?;
    }

    // Twin articulated legs: thigh -> shin -> wide grounded mech foot (sole strictly at y = 0.0).
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        let lx = sx * 0.5 * stance_w;
        let p_hip = [lx, hip_h, 0.0];
        let p_knee = [lx, knee_y, knee_z];
        let p_ankle = [lx, ankle_h, 0.0];
        let p_toe = [lx, 0.0, 0.58 * fl];
        let th = format!("thigh_{side}");
        let sh = format!("shin_{side}");
        let ft = format!("foot_{side}");
        w.bone(&th, Some("pelvis"), p_hip, Some(p_knee));
        w.bone(&sh, Some(&th), p_knee, Some(p_ankle));
        w.bone(&ft, Some(&sh), p_ankle, Some(p_toe));

        box_between(w, &format!("thigh_armor_{side}"), "hull", &th, p_hip, p_knee, 1.05 * lt, 1.25 * lt)?;
        cyl_along_x(w, &format!("knee_drum_{side}"), "panel", &sh, lx - 0.62 * lt, knee_y, knee_z, 0.58 * lt, 1.24 * lt, 12)?;
        box_between(w, &format!("shin_greave_{side}"), "hull", &sh, p_knee, p_ankle, 0.92 * lt, 1.10 * lt)?;
        // Foot pad strictly resting on y = 0.0 up to ankle_h.
        w.block(&format!("foot_sole_{side}"), "panel", &ft, [1.28 * lt, 0.52 * ankle_h, fl], [lx, 0.0, 0.16 * fl])?;
        box_bevel(w, &format!("foot_bridge_{side}"), "hull", &ft, [1.05 * lt, 0.62 * ankle_h, 0.64 * fl], 0.05 * lt, [lx, 0.44 * ankle_h, 0.08 * fl])?;
    }

    w.fact("height_built", head_y + 0.48 * bh, "m");
    w.fact("hip_height", hip_h, "m");

    let legs_json = Json::arr([
        Json::obj([("thigh", Json::from("thigh_l")), ("shin", Json::from("shin_l")), ("foot", Json::from("foot_l")), ("phase", Json::from(0.0))]),
        Json::obj([("thigh", Json::from("thigh_r")), ("shin", Json::from("shin_r")), ("foot", Json::from("foot_r")), ("phase", Json::from(0.5))]),
    ]);
    let arms_json = Json::arr([
        Json::obj([("upper", Json::from("upperarm_l")), ("fore", Json::from("forearm_l")), ("phase", Json::from(0.5)), ("swing", Json::from(10.0)), ("bend", Json::from(6.0))]),
        Json::obj([("upper", Json::from("upperarm_r")), ("fore", Json::from("forearm_r")), ("phase", Json::from(0.0)), ("swing", Json::from(10.0)), ("bend", Json::from(6.0))]),
    ]);

    for def in &MOTIONS {
        let Some(motion) = w.motion(def.name) else { continue };
        match def.name {
            "walk" => {
                let fr = motion.froude.unwrap_or(0.22);
                let c = gaits::cycle(fr, hip_h, true);
                w.clip(Json::obj([
                    ("name", Json::from("walk")),
                    ("kind", Json::from("gait")),
                    ("pattern", Json::from("biped_walk")),
                    ("froude", Json::from(round(fr, Unit::Ratio))),
                    ("duration", Json::from(round(c.period, Unit::Ratio))),
                    ("stride", m(c.stride)),
                    ("duty", Json::from(round(c.duty, Unit::Ratio))),
                    ("note", Json::from(format!("bipedal mech walk at Froude {fr}: {:.2} m/s for hips {:.3} m high", c.speed, hip_h))),
                    ("pelvis", Json::from("pelvis")),
                    ("spine", Json::arr([Json::from("torso")])),
                    ("head", Json::from("head")),
                    ("legs", legs_json.clone()),
                    ("arms", arms_json.clone()),
                    ("lift", m(0.11 * hip_h)),
                    ("bounce", m(0.022 * hip_h)),
                    ("sway", m(0.015 * hip_h)),
                    ("roll", Json::from(2.5)),
                    ("twist", Json::from(4.5)),
                ]));
            }
            "trot" => {
                return Err(Error::new("unknown_name", "motion.trot", "bipedal mech has two legs and no quadruped trot clip"));
            }
            "idle" => {
                w.clip(Json::obj([
                    ("name", Json::from("idle")),
                    ("kind", Json::from("idle")),
                    ("duration", Json::from(2.8)),
                    ("note", Json::from("standing mech standby with feet planted and sensor scan")),
                    ("pelvis", Json::from("pelvis")),
                    ("spine", Json::arr([Json::from("torso")])),
                    ("head", Json::from("head")),
                    ("legs", legs_json.clone()),
                    ("arms", arms_json.clone()),
                    ("bounce", m(0.005 * hip_h)),
                    ("sway", m(0.006 * hip_h)),
                    ("breathe", Json::from(1.2)),
                    ("breathe_scale", Json::from(0.0)),
                    ("look", Json::from(18.0)),
                ]));
            }
            _ => {
                w.clip(Json::obj([
                    ("name", Json::from("scan")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(3.6)),
                    ("note", Json::from("stationary mech torso and head sensor sweep")),
                    ("joints", Json::arr([
                        Json::obj([("bone", Json::from("torso")), ("axis", Json::from("y")), ("from", Json::from(round(-yaw, Unit::Degree))), ("to", Json::from(round(yaw, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("head")), ("axis", Json::from("y")), ("from", Json::from(round(-0.6 * yaw, Unit::Degree))), ("to", Json::from(round(0.6 * yaw, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                    ])),
                ]));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_quad(
    w: &mut Writing,
    hip_h: f64,
    t_share: f64,
    stance_w: f64,
    bl: f64,
    bw: f64,
    bh: f64,
    lt: f64,
    fl: f64,
    yaw: f64,
) -> Result<(), Error> {
    let ankle_h = round((0.08 * hip_h).max(0.015), Unit::Metre);
    let leg_span = hip_h - ankle_h;
    let knee_y = ankle_h + leg_span * (1.0 - t_share);
    let head_y = hip_h + 0.60 * bh;

    w.bone("root", None, [0.0; 3], Some([0.0, 0.2 * hip_h, 0.0]));
    w.bone("pelvis", Some("root"), [0.0, hip_h, 0.0], Some([0.0, hip_h, 0.5 * bl]));
    w.bone("head", Some("pelvis"), [0.0, head_y, 0.26 * bl], Some([0.0, head_y + 0.55 * bh, 0.26 * bl]));

    // Quadruped robotic body chassis, payload rail, front depth camera & LiDAR turret.
    box_bevel(w, "chassis", "hull", "pelvis", [bw, bh, bl], 0.14 * bh, [0.0, hip_h - 0.36 * bh, 0.0])?;
    w.block("payload_rail", "panel", "pelvis", [0.64 * bw, 0.14 * bh, 0.72 * bl], [0.0, hip_h + 0.60 * bh, -0.06 * bl])?;
    w.block("front_cam_glass", "glass", "pelvis", [0.52 * bw, 0.36 * bh, 0.08 * bl], [0.0, hip_h - 0.06 * bh, 0.49 * bl])?;
    w.block("front_cam_eye", "eye", "pelvis", [0.18 * bw, 0.14 * bh, 0.06 * bl], [0.0, hip_h + 0.04 * bh, 0.51 * bl])?;
    box_bevel(w, "battery_rear", "panel", "pelvis", [0.72 * bw, 0.64 * bh, 0.18 * bl], 0.05 * bh, [0.0, hip_h - 0.20 * bh, -0.50 * bl])?;

    // Compact pan-tilt LiDAR turret on top deck.
    cyl_y(w, "turret_base", "panel", "head", [0.0, head_y, 0.26 * bl], 0.22 * bw, 0.20 * bw, 0.24 * bh, 14)?;
    cyl_y(w, "lidar_dome", "glass", "head", [0.0, head_y + 0.24 * bh, 0.26 * bl], 0.18 * bw, 0.18 * bw, 0.24 * bh, 14)?;
    cyl_y(w, "lidar_cap", "hull", "head", [0.0, head_y + 0.48 * bh, 0.26 * bl], 0.19 * bw, 0.16 * bw, 0.08 * bh, 14)?;

    // Four articulated legs in classic robotics X-configuration (front knees back, rear knees forward).
    let leg_specs = [
        ("lf", 1.0f64, 0.38 * bl, -0.055 * leg_span),
        ("rf", -1.0, 0.38 * bl, -0.055 * leg_span),
        ("lh", 1.0, -0.38 * bl, 0.055 * leg_span),
        ("rh", -1.0, -0.38 * bl, 0.055 * leg_span),
    ];
    for (tag, sx, hz, k_dz) in leg_specs {
        let lx = sx * 0.5 * stance_w;
        let p_hip = [lx, hip_h, hz];
        let p_knee = [lx, knee_y, hz + k_dz];
        let p_ankle = [lx, ankle_h, hz];
        let p_toe = [lx, 0.0, hz + 0.75 * fl];
        let th = format!("thigh_{tag}");
        let sh = format!("shin_{tag}");
        let ft = format!("foot_{tag}");
        w.bone(&th, Some("pelvis"), p_hip, Some(p_knee));
        w.bone(&sh, Some(&th), p_knee, Some(p_ankle));
        w.bone(&ft, Some(&sh), p_ankle, Some(p_toe));

        cyl_along_x(w, &format!("hip_motor_{tag}"), "panel", "pelvis", lx - 0.58 * lt, hip_h, hz, 0.62 * lt, 1.16 * lt, 12)?;
        box_between(w, &format!("thigh_{tag}"), "hull", &th, p_hip, p_knee, 0.78 * lt, 1.05 * lt)?;
        cyl_along_x(w, &format!("knee_motor_{tag}"), "panel", &sh, lx - 0.52 * lt, knee_y, hz + k_dz, 0.48 * lt, 1.04 * lt, 12)?;
        cyl_between(w, &format!("shin_{tag}"), "panel", &sh, p_knee, p_ankle, 0.44 * lt, 0.34 * lt, 10)?;
        // Compact robot foot pad grounded strictly at y = 0.0.
        cyl_y(w, &format!("foot_pad_{tag}"), "panel", &ft, [lx, 0.0, hz], 0.56 * lt, 0.48 * lt, ankle_h, 12)?;
    }

    w.fact("height_built", head_y + 0.56 * bh, "m");
    w.fact("hip_height", hip_h, "m");

    let gait_legs = |pat: &str| -> Result<Json, Error> {
        let p = gaits::pattern(pat).ok_or_else(|| Error::new("unknown_name", "pattern", format!("no pattern '{pat}'")))?;
        let items = [("lh", "thigh_lh", "shin_lh", "foot_lh"), ("lf", "thigh_lf", "shin_lf", "foot_lf"), ("rh", "thigh_rh", "shin_rh", "foot_rh"), ("rf", "thigh_rf", "shin_rf", "foot_rf")];
        Ok(Json::arr(items.iter().map(|(k, th, sh, ft)| {
            let phase = p.phases.iter().find(|x| x.0 == *k).map_or(0.0, |x| x.1);
            Json::obj([("thigh", Json::from(*th)), ("shin", Json::from(*sh)), ("foot", Json::from(*ft)), ("phase", Json::from(phase))])
        })))
    };

    for def in &MOTIONS {
        let Some(motion) = w.motion(def.name) else { continue };
        match def.name {
            "walk" | "trot" => {
                let pat = motion.pattern.as_deref().unwrap_or(if def.name == "trot" { "trot" } else { "lateral_walk" });
                let p = gaits::pattern(pat).ok_or_else(|| Error::new("unknown_name", format!("motion.{}.pattern", def.name), format!("no pattern '{pat}'")))?;
                let fr = motion.froude.unwrap_or(if p.walk { 0.22 } else { 0.65 });
                let c = gaits::cycle(fr, hip_h, p.walk);
                w.clip(Json::obj([
                    ("name", Json::from(def.name)),
                    ("kind", Json::from("gait")),
                    ("pattern", Json::from(pat)),
                    ("froude", Json::from(round(fr, Unit::Ratio))),
                    ("foot_posture", Json::from("plantigrade")),
                    ("duration", Json::from(round(c.period, Unit::Ratio))),
                    ("stride", m(c.stride)),
                    ("duty", Json::from(round(c.duty, Unit::Ratio))),
                    ("note", Json::from(format!("quadruped walker {pat} at Froude {fr}: {:.2} m/s for hips {:.3} m high", c.speed, hip_h))),
                    ("pelvis", Json::from("pelvis")),
                    ("head", Json::from("head")),
                    ("legs", gait_legs(pat)?),
                    ("lift", m(0.11 * hip_h)),
                    ("bounce", m(0.025 * hip_h)),
                    ("sway", m(0.012 * hip_h)),
                ]));
            }
            "idle" => {
                w.clip(Json::obj([
                    ("name", Json::from("idle")),
                    ("kind", Json::from("idle")),
                    ("foot_posture", Json::from("plantigrade")),
                    ("duration", Json::from(2.4)),
                    ("note", Json::from("quadruped walker standby with all four feet planted")),
                    ("pelvis", Json::from("pelvis")),
                    ("head", Json::from("head")),
                    ("legs", gait_legs("lateral_walk")?),
                    ("bounce", m(0.004 * hip_h)),
                    ("sway", m(0.005 * hip_h)),
                    ("breathe", Json::from(0.0)),
                    ("breathe_scale", Json::from(0.0)),
                    ("look", Json::from(24.0)),
                ]));
            }
            _ => {
                w.clip(Json::obj([
                    ("name", Json::from("scan")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(3.2)),
                    ("note", Json::from("stationary LiDAR turret scan")),
                    ("joints", Json::arr([
                        Json::obj([("bone", Json::from("head")), ("axis", Json::from("y")), ("from", Json::from(round(-yaw, Unit::Degree))), ("to", Json::from(round(yaw, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                    ])),
                ]));
            }
        }
    }
    Ok(())
}
