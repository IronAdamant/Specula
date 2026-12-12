//! `arm`: articulated rigid machine arms (stage M: tracked hydraulic excavators and 6-DOF
//! pedestal industrial robot arms).
//!
//! - `mount: "tracked"` (`excavator`, Cat 320 proportions, research D1 #38–47 & R7-2G Q30/Q33 M4):
//!   twin tracked undercarriage (`root`) -> slewing `house` + operator cab + counterweight ->
//!   curved goose-neck `boom` -> `stick` -> toothed `bucket`, with **two real hydraulic cylinder/rod
//!   pairs** (`boom_cyl`/`boom_rod` and `stick_cyl`/`stick_rod`) tracked analytically in 3D by
//!   `mechanism` `"pistons"` (D1 Row #43 law of cosines).
//! - `mount: "pedestal"` (`robot_arm`, UR5e / UR10e 6-DOF proportions, research D1 #4–7 & D3-1):
//!   bolted pedestal (`root`) -> `base` (Y) -> `shoulder` (X) -> `elbow` (X) -> `wrist_1` (X) ->
//!   `wrist_2` (Y) -> `gripper` (Z) with parallel rubber-tipped jaws.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::plans::rigid::{box_bevel, box_between, cyl_along_x, cyl_between, cyl_y, lerp3};
use crate::write::Writing;
use specula_core::{dmath, Json};

pub struct Arm;

/// The plan.
pub static PLAN: Arm = Arm;

static SIZE: SizeDef = SizeDef {
    name: "reach",
    unit: Unit::Metre,
    mean: 6.5,
    sd: 0.2,
    range: [0.4, 25.0],
    about: "arm reach (boom + stick): the scale of the numbers' shares",
};

static NUMBERS: [NumberDef; 10] = [
    NumberDef { name: "base_length", unit: Unit::Metre, share: 0.56, exponent: 1.0, traits: &[("base", 1.0)], range: [0.12, 16.0], about: "undercarriage track length or pedestal footprint depth" },
    NumberDef { name: "base_width", unit: Unit::Metre, share: 0.38, exponent: 1.0, traits: &[("base", 1.0)], range: [0.12, 12.0], about: "overall undercarriage width or circular pedestal diameter" },
    NumberDef { name: "base_height", unit: Unit::Metre, share: 0.15, exponent: 1.0, traits: &[("bulk", 1.0)], range: [0.06, 6.0], about: "ground to slewing ring / base flange top" },
    NumberDef { name: "house_height", unit: Unit::Metre, share: 0.24, exponent: 1.0, traits: &[("bulk", 1.0)], range: [0.05, 8.0], about: "upper house / cab height or shoulder turret height" },
    NumberDef { name: "boom_length", unit: Unit::Metre, share: 0.62, exponent: 1.0, traits: &[], range: [0.15, 18.0], about: "first arm link (boom / upper arm) length" },
    NumberDef { name: "stick_length", unit: Unit::Metre, share: 0.36, exponent: 1.0, traits: &[], range: [0.10, 14.0], about: "second arm link (stick / forearm) length" },
    NumberDef { name: "tool_length", unit: Unit::Metre, share: 0.18, exponent: 1.0, traits: &[], range: [0.05, 6.0], about: "bucket radius or wrist + gripper length" },
    NumberDef { name: "arm_width", unit: Unit::Metre, share: 0.065, exponent: 1.0, traits: &[("bulk", 1.0)], range: [0.02, 2.5], about: "boom box width or robot arm tube diameter" },
    NumberDef { name: "slew_deg", unit: Unit::Degree, share: 40.0, exponent: 0.0, traits: &[], range: [5.0, 150.0], about: "base / house half-slew angle (degrees each side)" },
    NumberDef { name: "boom_deg", unit: Unit::Degree, share: 20.0, exponent: 0.0, traits: &[], range: [5.0, 40.0], about: "boom / shoulder pitch sweep (degrees)" },
];

static RELATIONS: [RelationDef; 3] = [
    RelationDef { name: "arm_fits_base", terms: &[("base_width", 1.0), ("arm_width", -1.5)], margin: 0.001, yields: "base_width", about: "the base is wider than the arm link mounted over it" },
    RelationDef { name: "boom_longer_than_width", terms: &[("boom_length", 1.0), ("arm_width", -2.2)], margin: 0.001, yields: "boom_length", about: "the boom / upper arm is longer than its own cross-section" },
    RelationDef { name: "stick_longer_than_width", terms: &[("stick_length", 1.0), ("arm_width", -1.6)], margin: 0.001, yields: "stick_length", about: "the stick / forearm is longer than its own cross-section" },
];

static TRAITS: [TraitDef; 2] = [
    TraitDef { name: "bulk", spread: 0.025, about: "base height, house height and link section together" },
    TraitDef { name: "base", spread: 0.025, about: "base footprint length and width together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "hull", hint: "#d99b1e", about: "upper house, boom, stick or painted robot links" },
    RoleDef { name: "panel", hint: "#32363b", about: "hydraulic cylinders, bucket, wrist servos and pedestal" },
    RoleDef { name: "glass", hint: "#84a8be", about: "operator cab windows or illuminated status ring" },
    RoleDef { name: "tyre", hint: "#222426", about: "crawler track shoes, joint seals and gripper pads" },
];

static OPTIONS: [OptionDef; 1] = [
    OptionDef { name: "mount", values: &["tracked", "pedestal"], default: "tracked", about: "base and arm architecture: tracked hydraulic excavator or bolted pedestal industrial robot arm" },
];

static MOTIONS: [MotionDef; 3] = [
    MotionDef { name: "dig", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "excavator slew + boom/stick/bucket cycle with live hydraulic piston tracking" },
    MotionDef { name: "reach", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "six-axis industrial robot arm reach and orient cycle" },
    MotionDef { name: "idle", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "gentle standby motion with hydraulics or servos held" },
];

impl Plan for Arm {
    fn name(&self) -> &'static str {
        "arm"
    }
    fn about(&self) -> &'static str {
        "articulated machine arms: tracked hydraulic excavators and industrial 6-DOF robot arms"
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
        let (bl, bw, bh, hh) = (n("base_length"), n("base_width"), n("base_height"), n("house_height"));
        let (boom_l, stick_l, tool_l, aw) = (n("boom_length"), n("stick_length"), n("tool_length"), n("arm_width"));
        let (slew, boom_deg) = (n("slew_deg"), n("boom_deg"));
        let mount = s.option("mount");

        if mount == "tracked" {
            write_excavator(w, bl, bw, bh, hh, boom_l, stick_l, tool_l, aw, slew, boom_deg)?;
        } else {
            write_robot_arm(w, bl, bw, bh, hh, boom_l, stick_l, tool_l, aw, slew, boom_deg)?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn write_excavator(
    w: &mut Writing,
    bl: f64,
    bw: f64,
    bh: f64,
    hh: f64,
    boom_l: f64,
    stick_l: f64,
    tool_l: f64,
    aw: f64,
    slew: f64,
    boom_deg: f64,
) -> Result<(), Error> {
    let track_w = 0.22 * bw;
    let track_x = 0.5 * (bw - track_w);
    let track_h = 0.78 * bh;
    let clear = 0.34 * bh;
    let roller_r = 0.36 * track_h;

    w.bone("root", None, [0.0; 3], Some([0.0, 0.2 * bh, 0.0]));
    // Twin crawler tracks grounded strictly at y = 0.0 + central X-frame carbody + slew ring.
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        let tx = sx * track_x;
        w.block(&format!("track_shoe_{side}"), "tyre", "root", [track_w, track_h, 0.88 * bl], [tx, 0.0, 0.0])?;
        w.block(&format!("track_frame_{side}"), "panel", "root", [0.80 * track_w, 0.52 * track_h, 0.82 * bl], [tx, 0.24 * track_h, 0.0])?;
        cyl_along_x(w, &format!("sprocket_f_{side}"), "tyre", "root", tx - 0.50 * track_w, 0.50 * track_h, 0.44 * bl, 0.48 * track_h, track_w, 16)?;
        cyl_along_x(w, &format!("idler_r_{side}"), "tyre", "root", tx - 0.50 * track_w, 0.50 * track_h, -0.44 * bl, 0.48 * track_h, track_w, 16)?;
        for k in 0..4 {
            let rz = (-0.27 + 0.18 * k as f64) * bl;
            cyl_along_x(w, &format!("roller_{k}_{side}"), "panel", "root", tx - 0.52 * track_w, roller_r + 0.04 * track_h, rz, roller_r, 1.04 * track_w, 10)?;
        }
    }
    w.block("carbody", "panel", "root", [bw - 1.9 * track_w, 0.46 * bh, 0.52 * bl], [0.0, clear, 0.0])?;
    cyl_y(w, "slew_ring", "panel", "root", [0.0, clear + 0.40 * bh, 0.0], 0.28 * bw, 0.28 * bw, bh - clear - 0.36 * bh, 18)?;

    // Slewing upper house: engine deck, heavy curved rear counterweight, offset left operator cab.
    let house_w = 0.94 * bw;
    let house_l = 0.86 * bl;
    w.bone("house", Some("root"), [0.0, bh, 0.0], Some([0.0, bh + hh, 0.0]));
    box_bevel(w, "house_deck", "hull", "house", [house_w, 0.36 * hh, house_l], 0.08 * hh, [0.0, bh, -0.10 * bl])?;
    box_bevel(w, "engine_hood", "hull", "house", [0.60 * house_w, 0.34 * hh, 0.58 * house_l], 0.06 * hh, [-0.14 * house_w, bh + 0.34 * hh, -0.18 * bl])?;
    box_bevel(w, "counterweight", "panel", "house", [0.96 * house_w, 0.56 * hh, 0.24 * house_l], 0.10 * hh, [0.0, bh + 0.04 * hh, -0.48 * bl])?;
    cyl_y(w, "exhaust_stack", "panel", "house", [-0.26 * house_w, bh + 0.66 * hh, -0.26 * bl], 0.08 * aw, 0.08 * aw, 0.36 * hh, 10)?;
    // Offset operator cab on left (+X) side with wraparound glass.
    let cab_w = 0.34 * house_w;
    let cab_l = 0.46 * house_l;
    let cab_x = 0.28 * house_w;
    let cab_z = 0.08 * bl;
    w.block("cab_base", "hull", "house", [cab_w, 0.24 * hh, cab_l], [cab_x, bh + 0.34 * hh, cab_z])?;
    w.block("cab_glass", "glass", "house", [0.94 * cab_w, 0.44 * hh, 0.92 * cab_l], [cab_x, bh + 0.56 * hh, cab_z])?;
    box_bevel(w, "cab_roof", "hull", "house", [1.04 * cab_w, 0.08 * hh, 1.04 * cab_l], 0.02 * hh, [cab_x, bh + 0.96 * hh, cab_z])?;
    w.block("boom_clevis", "panel", "house", [1.4 * aw, 0.42 * hh, 0.22 * house_l], [0.0, bh + 0.18 * hh, 0.20 * bl])?;

    // Articulated curved goose-neck boom -> stick -> toothed excavator bucket.
    // Use exact unit vectors so built pin-to-pin `boom` and `stick` lengths match drawn
    // `boom_length` and `stick_length` directly while keeping the bucket above ground clearance.
    let (bs, bc) = dmath::sin_cos_f64(43.0_f64.to_radians());
    let (ss, sc) = dmath::sin_cos_f64(48.0_f64.to_radians());
    let p_boom = [0.0, bh + 0.40 * hh, 0.18 * bl];
    let p_mid = [0.0, p_boom[1] + 0.58 * boom_l, p_boom[2] + 0.38 * boom_l];
    let p_stick = [0.0, p_boom[1] + bs * boom_l, p_boom[2] + bc * boom_l];
    let bucket_floor = bh + 0.45 * tool_l;
    let bucket_y = (p_stick[1] - ss * stick_l).max(bucket_floor);
    let stick_dy = p_stick[1] - bucket_y;
    let stick_dz = if stick_dy < stick_l {
        (stick_l * stick_l - stick_dy * stick_dy).sqrt()
    } else {
        sc * stick_l
    };
    let p_bucket = [0.0, bucket_y, p_stick[2] + stick_dz];

    w.bone("boom", Some("house"), p_boom, Some(p_stick));
    box_between(w, "boom_lower", "hull", "boom", p_boom, p_mid, aw, 1.45 * aw)?;
    box_between(w, "boom_upper", "hull", "boom", p_mid, p_stick, 0.88 * aw, 1.25 * aw)?;
    cyl_along_x(w, "boom_pivot", "panel", "boom", -0.68 * aw, p_boom[1], p_boom[2], 0.42 * aw, 1.36 * aw, 12)?;
    cyl_along_x(w, "boom_elbow_pin", "panel", "boom", -0.58 * aw, p_mid[1], p_mid[2], 0.42 * aw, 1.16 * aw, 12)?;

    w.bone("stick", Some("boom"), p_stick, Some(p_bucket));
    box_between(w, "stick_arm", "hull", "stick", p_stick, p_bucket, 0.76 * aw, 1.05 * aw)?;
    cyl_along_x(w, "stick_pivot", "panel", "stick", -0.56 * aw, p_stick[1], p_stick[2], 0.36 * aw, 1.12 * aw, 12)?;
    // Top hydraulic anchor lug on stick above stick pivot.
    let p_stick_lug = [0.0, p_stick[1] + 0.24 * stick_l, p_stick[2] - 0.08 * stick_l];
    box_between(w, "stick_lug", "panel", "stick", p_stick, p_stick_lug, 0.60 * aw, 0.55 * aw)?;

    // Bucket with scooped back, bottom plate, side cheeks and 4 digging teeth.
    let p_tip = [0.0, p_bucket[1] - 0.58 * tool_l, p_bucket[2] - 0.14 * tool_l];
    w.bone("bucket", Some("stick"), p_bucket, Some(p_tip));
    let bk_w = (1.9 * aw).max(0.45 * tool_l);
    cyl_along_x(w, "bucket_pivot", "panel", "bucket", -0.54 * bk_w, p_bucket[1], p_bucket[2], 0.28 * aw, 1.08 * bk_w, 12)?;
    let bk_back = [0.0, p_bucket[1] - 0.44 * tool_l, p_bucket[2] + 0.26 * tool_l];
    let bk_lip = [0.0, p_bucket[1] - 0.62 * tool_l, p_bucket[2] - 0.26 * tool_l];
    box_between(w, "bucket_back", "panel", "bucket", p_bucket, bk_back, bk_w, 0.12 * tool_l)?;
    box_between(w, "bucket_floor", "panel", "bucket", bk_back, bk_lip, bk_w, 0.12 * tool_l)?;
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        w.block(
            &format!("bucket_cheek_{side}"),
            "panel",
            "bucket",
            [0.08 * bk_w, 0.54 * tool_l, 0.52 * tool_l],
            [sx * 0.46 * bk_w, p_bucket[1] - 0.58 * tool_l, p_bucket[2] + 0.02 * tool_l],
        )?;
    }
    for k in 0..4 {
        let tx = (-0.36 + 0.24 * k as f64) * bk_w;
        box_between(
            w,
            &format!("bucket_tooth_{k}"),
            "tyre",
            "bucket",
            [tx, bk_lip[1] + 0.02 * tool_l, bk_lip[2]],
            [tx, bk_lip[1] - 0.05 * tool_l, bk_lip[2] - 0.18 * tool_l],
            0.09 * bk_w,
            0.08 * tool_l,
        )?;
    }

    // Hydraulic Piston 1: boom cylinder (house -> boom, D1 Row #43 pin-to-pin tracking).
    let a_boom = [0.0, bh + 0.14 * hh, 0.34 * bl];
    let b_boom = [0.0, p_boom[1] + 0.44 * boom_l, p_boom[2] + 0.34 * boom_l];
    let m_boom = lerp3(a_boom, b_boom, 0.50);
    let cyl_r = 0.22 * aw;
    w.bone("boom_cyl", Some("house"), a_boom, Some(m_boom));
    w.bone("boom_rod", Some("boom_cyl"), m_boom, Some(b_boom));
    cyl_between(w, "boom_cyl_barrel", "panel", "boom_cyl", a_boom, lerp3(a_boom, b_boom, 0.64), cyl_r, cyl_r, 12)?;
    cyl_between(w, "boom_cyl_rod", "glass", "boom_rod", lerp3(a_boom, b_boom, 0.26), b_boom, 0.58 * cyl_r, 0.58 * cyl_r, 10)?;

    // Hydraulic Piston 2: stick cylinder (boom -> stick).
    let a_stick = [0.0, p_mid[1] + 0.11 * boom_l, p_mid[2] - 0.04 * boom_l];
    let b_stick = p_stick_lug;
    let m_stick = lerp3(a_stick, b_stick, 0.50);
    w.bone("stick_cyl", Some("boom"), a_stick, Some(m_stick));
    w.bone("stick_rod", Some("stick_cyl"), m_stick, Some(b_stick));
    cyl_between(w, "stick_cyl_barrel", "panel", "stick_cyl", a_stick, lerp3(a_stick, b_stick, 0.62), 0.85 * cyl_r, 0.85 * cyl_r, 12)?;
    cyl_between(w, "stick_cyl_rod", "glass", "stick_rod", lerp3(a_stick, b_stick, 0.26), b_stick, 0.50 * cyl_r, 0.50 * cyl_r, 10)?;

    w.fact("reach_built", p_bucket[2] + 0.3 * tool_l, "m");
    w.fact("cab_height", bh + 1.04 * hh, "m");

    let pistons = Json::arr([
        Json::obj([("barrel", Json::from("boom_cyl")), ("rod", Json::from("boom_rod")), ("target", Json::from("boom"))]),
        Json::obj([("barrel", Json::from("stick_cyl")), ("rod", Json::from("stick_rod")), ("target", Json::from("stick"))]),
    ]);

    for def in &MOTIONS {
        let Some(_) = w.motion(def.name) else { continue };
        match def.name {
            "dig" => {
                w.clip(Json::obj([
                    ("name", Json::from("dig")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(4.0)),
                    ("note", Json::from("excavator slew + boom/stick/bucket dig cycle with 3D hydraulic cylinder tracking")),
                    ("joints", Json::arr([
                        Json::obj([("bone", Json::from("house")), ("axis", Json::from("y")), ("from", Json::from(round(-slew, Unit::Degree))), ("to", Json::from(round(slew, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("boom")), ("axis", Json::from("x")), ("from", Json::from(round(-0.4 * boom_deg, Unit::Degree))), ("to", Json::from(round(boom_deg, Unit::Degree))), ("wave", Json::from("cosine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("stick")), ("axis", Json::from("x")), ("from", Json::from(-14.0)), ("to", Json::from(24.0)), ("wave", Json::from("cosine")), ("cycles", Json::from(1)), ("phase", Json::from(0.12))]),
                        Json::obj([("bone", Json::from("bucket")), ("axis", Json::from("x")), ("from", Json::from(-16.0)), ("to", Json::from(34.0)), ("wave", Json::from("cosine")), ("cycles", Json::from(1)), ("phase", Json::from(0.20))]),
                    ])),
                    ("pistons", pistons.clone()),
                ]));
            }
            "reach" => {
                return Err(Error::new("unknown_name", "motion.reach", "tracked mount uses 'dig', not 'reach'"));
            }
            _ => {
                w.clip(Json::obj([
                    ("name", Json::from("idle")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(2.4)),
                    ("note", Json::from("excavator idle engine tremor with hydraulic cylinders pinned")),
                    ("wobble", Json::arr([Json::obj([("bone", Json::from("house")), ("axis", Json::from("x")), ("deg", Json::from(0.3)), ("cycles", Json::from(2))])])),
                    ("pistons", pistons.clone()),
                ]));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_robot_arm(
    w: &mut Writing,
    _bl: f64,
    bw: f64,
    bh: f64,
    hh: f64,
    boom_l: f64,
    stick_l: f64,
    tool_l: f64,
    aw: f64,
    slew: f64,
    boom_deg: f64,
) -> Result<(), Error> {
    let base_r = 0.5 * bw;
    let tube_r = 0.5 * aw;
    let servo_r = 0.72 * aw;

    w.bone("root", None, [0.0; 3], Some([0.0, bh, 0.0]));
    // Bolted pedestal flange grounded strictly on y = 0.0.
    cyl_y(w, "base_plate", "tyre", "root", [0.0, 0.0, 0.0], 1.12 * base_r, 1.08 * base_r, 0.16 * bh, 20)?;
    cyl_y(w, "base_column", "panel", "root", [0.0, 0.16 * bh, 0.0], 0.90 * base_r, 0.86 * base_r, 0.84 * bh, 20)?;

    // Joint 1: base yaw (Y).
    let p_sh = [0.0, bh + 0.60 * hh, 0.0];
    w.bone("base", Some("root"), [0.0, bh, 0.0], Some(p_sh));
    cyl_y(w, "turret_collar", "hull", "base", [0.0, bh, 0.0], 0.82 * base_r, 0.78 * base_r, 0.58 * hh, 16)?;
    cyl_y(w, "status_ring", "glass", "base", [0.0, bh + 0.18 * hh, 0.0], 0.84 * base_r, 0.84 * base_r, 0.08 * hh, 16)?;
    cyl_along_x(w, "shoulder_drum", "panel", "base", -0.85 * aw, p_sh[1], p_sh[2], servo_r, 1.70 * aw, 16)?;

    // Joint 2: shoulder pitch (X) + upper arm tube.
    let p_el = [0.0, p_sh[1] + 0.84 * boom_l, 0.54 * boom_l];
    w.bone("shoulder", Some("base"), p_sh, Some(p_el));
    cyl_between(w, "upper_tube", "hull", "shoulder", p_sh, p_el, tube_r, 0.94 * tube_r, 14)?;
    cyl_along_x(w, "shoulder_cap", "tyre", "shoulder", 0.55 * aw, p_sh[1], p_sh[2], 0.78 * servo_r, 0.42 * aw, 14)?;

    // Joint 3: elbow pitch (X) + tapered forearm tube.
    let p_w1 = [0.0, p_el[1] + 0.10 * stick_l, p_el[2] + 0.99 * stick_l];
    w.bone("elbow", Some("shoulder"), p_el, Some(p_w1));
    cyl_along_x(w, "elbow_drum", "panel", "elbow", -0.78 * aw, p_el[1], p_el[2], 0.92 * servo_r, 1.56 * aw, 16)?;
    cyl_between(w, "forearm_tube", "hull", "elbow", p_el, p_w1, 0.88 * tube_r, 0.78 * tube_r, 14)?;

    // Joint 4: wrist_1 pitch (X).
    let p_w2 = [0.0, p_w1[1] - 0.34 * tool_l, p_w1[2] + 0.22 * tool_l];
    w.bone("wrist_1", Some("elbow"), p_w1, Some(p_w2));
    cyl_along_x(w, "wrist_1_drum", "panel", "wrist_1", -0.62 * aw, p_w1[1], p_w1[2], 0.76 * servo_r, 1.24 * aw, 14)?;
    cyl_between(w, "wrist_1_link", "hull", "wrist_1", p_w1, p_w2, 0.72 * tube_r, 0.68 * tube_r, 12)?;

    // Joint 5: wrist_2 yaw/roll (Y).
    let p_gr = [0.0, p_w2[1] - 0.26 * tool_l, p_w2[2] + 0.14 * tool_l];
    w.bone("wrist_2", Some("wrist_1"), p_w2, Some(p_gr));
    cyl_between(w, "wrist_2_body", "panel", "wrist_2", p_w2, p_gr, 0.68 * tube_r, 0.64 * tube_r, 12)?;
    cyl_between(w, "wrist_ring", "glass", "wrist_2", lerp3(p_w2, p_gr, 0.55), lerp3(p_w2, p_gr, 0.75), 0.74 * tube_r, 0.74 * tube_r, 12)?;

    // Joint 6: gripper spin (Z) + parallel-jaw end effector.
    let p_tip = [0.0, p_gr[1] - 0.34 * tool_l, p_gr[2] + 0.06 * tool_l];
    w.bone("gripper", Some("wrist_2"), p_gr, Some(p_tip));
    box_bevel(w, "gripper_palm", "panel", "gripper", [1.35 * aw, 0.16 * tool_l, 0.55 * aw], 0.04 * aw, [0.0, p_gr[1] - 0.16 * tool_l, p_gr[2]])?;
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        w.block(&format!("jaw_{side}"), "panel", "gripper", [0.22 * aw, 0.28 * tool_l, 0.36 * aw], [sx * 0.44 * aw, p_gr[1] - 0.42 * tool_l, p_gr[2]])?;
        w.block(&format!("jaw_pad_{side}"), "tyre", "gripper", [0.10 * aw, 0.22 * tool_l, 0.32 * aw], [sx * 0.30 * aw, p_gr[1] - 0.40 * tool_l, p_gr[2]])?;
    }

    w.fact("reach_built", p_w1[2] + 0.4 * tool_l, "m");
    w.fact("height_built", p_el[1] + 0.2 * stick_l, "m");

    for def in &MOTIONS {
        let Some(_) = w.motion(def.name) else { continue };
        match def.name {
            "reach" => {
                w.clip(Json::obj([
                    ("name", Json::from("reach")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(4.0)),
                    ("note", Json::from("six-axis industrial robot arm reach, pick and orient sweep")),
                    ("joints", Json::arr([
                        Json::obj([("bone", Json::from("base")), ("axis", Json::from("y")), ("from", Json::from(round(-slew, Unit::Degree))), ("to", Json::from(round(slew, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("shoulder")), ("axis", Json::from("x")), ("from", Json::from(-10.0)), ("to", Json::from(round(boom_deg, Unit::Degree))), ("wave", Json::from("cosine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("elbow")), ("axis", Json::from("x")), ("from", Json::from(-12.0)), ("to", Json::from(24.0)), ("wave", Json::from("cosine")), ("cycles", Json::from(1)), ("phase", Json::from(0.15))]),
                        Json::obj([("bone", Json::from("wrist_1")), ("axis", Json::from("x")), ("from", Json::from(-22.0)), ("to", Json::from(22.0)), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("wrist_2")), ("axis", Json::from("y")), ("from", Json::from(-45.0)), ("to", Json::from(45.0)), ("wave", Json::from("sine")), ("cycles", Json::from(2))]),
                        Json::obj([("bone", Json::from("gripper")), ("axis", Json::from("z")), ("from", Json::from(-60.0)), ("to", Json::from(60.0)), ("wave", Json::from("cosine")), ("cycles", Json::from(1))]),
                    ])),
                ]));
            }
            "dig" => {
                return Err(Error::new("unknown_name", "motion.dig", "pedestal mount uses 'reach', not 'dig'"));
            }
            _ => {
                w.clip(Json::obj([
                    ("name", Json::from("idle")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(2.5)),
                    ("note", Json::from("robot arm standby servo micro-scan")),
                    ("joints", Json::arr([
                        Json::obj([("bone", Json::from("base")), ("axis", Json::from("y")), ("from", Json::from(-6.0)), ("to", Json::from(6.0)), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                        Json::obj([("bone", Json::from("wrist_2")), ("axis", Json::from("y")), ("from", Json::from(-12.0)), ("to", Json::from(12.0)), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                    ])),
                ]));
            }
        }
    }
    Ok(())
}
