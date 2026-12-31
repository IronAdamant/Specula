//! The quadruped plan: four-legged mammals and sprawling reptiles (docs/design/EXEMPLARIA.md,
//! stage Q; research C1, C2, C6, R7-01, R7-02, R7-2A, R7-2B, R7-5).
//!
//! One species-agnostic `BodyPlanBuilder` topology generates every quadruped — from a 0.11 m
//! monitor lizard to a 2.90 m African elephant — with pure-quad Catmull-Clark meshes (0 open
//! edges, 0 turned faces), QEM LODs, analytic skinning across a 21–24 bone rig, and Froude-scaled
//! multi-segment IK locomotion clips (`walk`, `trot`, `gallop`/`canter`/`bound`, `idle`, `attack`,
//! `hit`, `death`) verified by `specula-anim`'s `footfalls` and `stride` checks.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::gaits;
use crate::plan::{
    MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit,
};
use crate::write::{BodyPlanBuilder, BranchBuilder, SectionContour, Writing};
use specula_core::{dmath, Json};

/// The quadruped plan.
pub static PLAN: Quadruped = Quadruped;

pub struct Quadruped;

const SIZE: SizeDef = SizeDef {
    name: "withers_height",
    unit: Unit::Metre,
    mean: 0.65,
    sd: 0.05,
    range: [0.03, 12.0],
    about: "standing height at the shoulders / withers from the ground (dorsal ridge over forelegs for sprawling reptiles)",
};

const NUMBERS: &[NumberDef] = &[
    NumberDef {
        name: "body_length",
        unit: Unit::Metre,
        share: 1.25,
        exponent: 1.0,
        traits: &[("build", 0.25)],
        range: [0.04, 45.0],
        about: "trunk length from rump to shoulder front (excluding neck and head)",
    },
    NumberDef {
        name: "chest_depth",
        unit: Unit::Metre,
        share: 0.44,
        exponent: 1.0,
        traits: &[("build", 0.8)],
        range: [0.01, 15.0],
        about: "vertical ribcage depth from withers to sternum",
    },
    NumberDef {
        name: "chest_width",
        unit: Unit::Metre,
        share: 0.34,
        exponent: 1.0,
        traits: &[("build", 1.0)],
        range: [0.01, 15.0],
        about: "ribcage breadth across the shoulders",
    },
    NumberDef {
        name: "rump_width",
        unit: Unit::Metre,
        share: 0.32,
        exponent: 1.0,
        traits: &[("build", 0.9)],
        range: [0.01, 15.0],
        about: "pelvis / croup breadth across the hips",
    },
    NumberDef {
        name: "fore_leg_length",
        unit: Unit::Metre,
        share: 0.86,
        exponent: 1.0,
        traits: &[("legs", 1.0)],
        range: [0.015, 20.0],
        about: "straightened forelimb length from shoulder joint to paw/hoof tip",
    },
    NumberDef {
        name: "hind_leg_length",
        unit: Unit::Metre,
        share: 0.90,
        exponent: 1.0,
        traits: &[("legs", 1.0)],
        range: [0.015, 20.0],
        about: "straightened hindlimb length from hip joint to paw/hoof tip",
    },
    NumberDef {
        name: "fore_upper_share",
        unit: Unit::Ratio,
        share: 0.414,
        exponent: 0.0,
        traits: &[],
        range: [0.22, 0.56],
        about: "humerus share of fore_leg_length (distal metapodial/paw takes 1 - fore_upper_share - fore_lower_share)",
    },
    NumberDef {
        name: "fore_lower_share",
        unit: Unit::Ratio,
        share: 0.412,
        exponent: 0.0,
        traits: &[],
        range: [0.22, 0.54],
        about: "radius/ulna share of fore_leg_length",
    },
    NumberDef {
        name: "hind_upper_share",
        unit: Unit::Ratio,
        share: 0.409,
        exponent: 0.0,
        traits: &[],
        range: [0.22, 0.58],
        about: "femur share of hind_leg_length (distal metatarsal/paw takes 1 - hind_upper_share - hind_lower_share)",
    },
    NumberDef {
        name: "hind_lower_share",
        unit: Unit::Ratio,
        share: 0.416,
        exponent: 0.0,
        traits: &[],
        range: [0.22, 0.54],
        about: "tibia share of hind_leg_length",
    },
    NumberDef {
        name: "girdle_span",
        unit: Unit::Ratio,
        share: 0.62,
        exponent: 0.0,
        traits: &[],
        range: [0.40, 0.95],
        about: "shoulder joint to hip joint (the intergirdle distance) as a share of body_length",
    },
    NumberDef {
        name: "blade_share",
        unit: Unit::Ratio,
        share: 0.68,
        exponent: 0.0,
        traits: &[],
        range: [0.40, 1.40],
        about: "the shoulder blade's length over the humerus's, on the kinds that stand by the standing rule (toe-walkers and hoofed kinds); the others carry no blade",
    },
    NumberDef {
        name: "blade_angle",
        unit: Unit::Degree,
        share: 60.0,
        exponent: 0.0,
        traits: &[],
        range: [40.0, 75.0],
        about: "the shoulder blade's line to the ground at rest, from the shoulder joint up and back to its top under the withers",
    },
    NumberDef {
        name: "fore_digit_length",
        unit: Unit::Metre,
        share: 0.08,
        exponent: 1.0,
        traits: &[("legs", 1.0)],
        range: [0.002, 4.0],
        about: "the fore digits as one bone on the kinds that stand by the standing rule, from the joint at the metacarpal's lower end to the toe's tip (a toe-walker's toes, a hoofed kind's pastern and hoof); part of the leg's distal share, whose rest is the metacarpal",
    },
    NumberDef {
        name: "hind_digit_length",
        unit: Unit::Metre,
        share: 0.08,
        exponent: 1.0,
        traits: &[("legs", 1.0)],
        range: [0.002, 4.0],
        about: "the hind digits as one bone on the kinds that stand by the standing rule, from the joint at the metatarsal's lower end to the toe's tip; part of the leg's distal share, whose rest is the metatarsal",
    },
    NumberDef {
        name: "hip_height",
        unit: Unit::Ratio,
        share: 0.79,
        exponent: 0.0,
        traits: &[],
        range: [0.60, 0.95],
        about: "a toe-walker's hip joint above the ground at rest, as a share of the withers height; the stifle falls out of it",
    },
    NumberDef {
        name: "fore_pastern_angle",
        unit: Unit::Degree,
        share: 60.8,
        exponent: 0.0,
        traits: &[],
        range: [40.0, 80.0],
        about: "a hoofed kind's fore pastern to the ground at rest",
    },
    NumberDef {
        name: "hind_pastern_angle",
        unit: Unit::Degree,
        share: 60.3,
        exponent: 0.0,
        traits: &[],
        range: [40.0, 80.0],
        about: "a hoofed kind's hind pastern to the ground at rest",
    },
    NumberDef {
        name: "leg_girth",
        unit: Unit::Metre,
        share: 0.125,
        exponent: 1.0,
        traits: &[("build", 0.9)],
        range: [0.004, 6.0],
        about: "upper-limb diameter at the shoulder and thigh",
    },
    NumberDef {
        name: "neck_length",
        unit: Unit::Metre,
        share: 0.34,
        exponent: 1.0,
        traits: &[("neck", 1.0)],
        range: [0.008, 12.0],
        about: "neck length from front of shoulders to skull base",
    },
    NumberDef {
        name: "neck_rise",
        unit: Unit::Ratio,
        share: 0.45,
        exponent: 0.0,
        traits: &[],
        range: [0.05, 0.95],
        about: "vertical rise fraction of the neck (0.08 horizontal reptile, 0.45 canid, 0.78 horse/deer)",
    },
    NumberDef {
        name: "neck_girth",
        unit: Unit::Ratio,
        share: 0.3,
        exponent: 0.0,
        traits: &[],
        range: [0.2, 2.0],
        about: "the neck's girth at its middle over the withers height (a tape round it, FORM_MEND_FERA 3D): a floor the neck's rows are held to, never a narrowing; the plan's 0.3 is under every kind's own rows, so a kind that does not give it keeps its neck",
    },
    NumberDef {
        name: "head_length",
        unit: Unit::Metre,
        share: 0.38,
        exponent: 1.0,
        traits: &[("head", 1.0)],
        range: [0.01, 10.0],
        about: "skull length from occiput to nose tip",
    },
    NumberDef {
        name: "head_width",
        unit: Unit::Metre,
        share: 0.21,
        exponent: 1.0,
        traits: &[("head", 0.9), ("build", 0.3)],
        range: [0.006, 6.0],
        about: "cranium / zygomatic breadth",
    },
    NumberDef {
        name: "snout_share",
        unit: Unit::Ratio,
        share: 0.48,
        exponent: 0.0,
        traits: &[],
        range: [0.18, 0.78],
        about: "muzzle fraction of head_length (0.26 cat, 0.48 wolf, 0.60 horse, 0.66 crocodile)",
    },
    NumberDef {
        name: "ear_length",
        unit: Unit::Metre,
        share: 0.17,
        exponent: 1.0,
        traits: &[("head", 0.6)],
        range: [0.002, 8.0],
        about: "outer ear (pinna) length; omitted when ear_style is none",
    },
    NumberDef {
        name: "tail_length",
        unit: Unit::Metre,
        share: 0.62,
        exponent: 1.0,
        traits: &[("tail", 1.0)],
        range: [0.005, 30.0],
        about: "tail length from rump to tip",
    },
    NumberDef {
        name: "tail_girth",
        unit: Unit::Metre,
        share: 0.11,
        exponent: 1.0,
        traits: &[("build", 0.6)],
        range: [0.003, 5.0],
        about: "tail base diameter (muscular in reptiles, bushy in foxes, slender in ungulates)",
    },
    NumberDef {
        name: "feature_length",
        unit: Unit::Metre,
        share: 0.25,
        exponent: 1.0,
        traits: &[("head", 0.5)],
        range: [0.002, 10.0],
        about: "headgear length (horns, antlers, tusks or elephant trunk scale when headgear is not none)",
    },
];

const RELATIONS: &[RelationDef] = &[
    RelationDef {
        name: "fore_legs_clear",
        terms: &[("chest_width", 1.0), ("leg_girth", -1.2)],
        margin: 0.002,
        yields: "leg_girth",
        about: "the chest is wider than the forelegs so left and right shoulders stay apart",
    },
    RelationDef {
        name: "hind_legs_clear",
        terms: &[("rump_width", 1.0), ("leg_girth", -1.2)],
        margin: 0.002,
        yields: "leg_girth",
        about: "the rump is wider than the hindlegs so left and right hips stay apart",
    },
    RelationDef {
        name: "body_holds_legs",
        terms: &[("body_length", 1.0), ("leg_girth", -2.0)],
        margin: 0.005,
        yields: "body_length",
        about: "the trunk is long enough to keep the foreleg and hindleg patches separate",
    },
    RelationDef {
        name: "chest_above_ground",
        terms: &[("fore_leg_length", 1.0), ("chest_depth", -0.55)],
        margin: 0.002,
        yields: "chest_depth",
        about: "the forelegs lift the sternum cleanly off the ground",
    },
];

const TRAITS: &[TraitDef] = &[
    TraitDef {
        name: "build",
        spread: 0.06,
        about: "stocky against lean: chest depth and width, rump width, leg girth and tail girth",
    },
    TraitDef { name: "legs", spread: 0.04, about: "long-legged against short-legged" },
    TraitDef { name: "neck", spread: 0.05, about: "long-necked against short-necked" },
    TraitDef { name: "head", spread: 0.04, about: "large-headed against fine-headed" },
    TraitDef { name: "tail", spread: 0.08, about: "long-tailed against short-tailed" },
];

const ROLES: &[RoleDef] = &[
    RoleDef { name: "coat", hint: "#7a6a58", about: "main coat, fur, hide or dorsal scales" },
    RoleDef { name: "underside", hint: "#dcd4c4", about: "belly, chest, throat and inner muzzle" },
    RoleDef { name: "eye", hint: "#c89228", about: "eye iris colour" },
    RoleDef { name: "claw", hint: "#2c2622", about: "hooves, claws, horns, antlers, tusks, nose and mane accents" },
];

const OPTIONS: &[OptionDef] = &[
    OptionDef {
        name: "foot_posture",
        values: &["digitigrade", "unguligrade", "plantigrade", "sprawling"],
        default: "digitigrade",
        about: "stance and foot geometry: digitigrade paws, unguligrade hooves, plantigrade soles, or sprawling reptilian limbs",
    },
    OptionDef {
        name: "ear_style",
        values: &["pointed", "rounded", "floppy", "long", "broad", "none"],
        default: "pointed",
        about: "ear shape: erect pointed, compact rounded, drooping floppy, tall lagomorph, broad elephant fan, or none (reptiles)",
    },
    OptionDef {
        name: "headgear",
        values: &["none", "horns", "antlers", "tusks", "trunk_tusks"],
        default: "none",
        about: "cranial appendages: bovine horns, sweeping deer antlers, upturned boar tusks, or elephant trunk and tusks",
    },
    OptionDef {
        name: "mane",
        values: &["none", "full", "ridge"],
        default: "none",
        about: "neck and dorsal coat silhouette: none, full lion mane collar, or dorsal crest/scute ridge",
    },
    OptionDef {
        name: "tail_carriage",
        values: &["low", "level", "high", "bob"],
        default: "low",
        about: "how the tail is held at rest: low hanging, level horizontal, high arched, or short bob",
    },
    OptionDef {
        name: "anatomy_sockets",
        values: &["none", "predator"],
        default: "none",
        about: "parametric attachment anatomy: none (base mesh only) or predator (parabolic jaw-arch teeth, tongue, orbital eyelid rims, and 16 distal paw-digit claws)",
    },
];

const MOTIONS: &[MotionDef] = &[
    MotionDef {
        name: "walk",
        generator: "gait",
        patterns: &["lateral_walk", "sprawl_walk"],
        presets: &[],
        froude: true,
        about: "walking gait scaled from hip height (or limb length for sprawling reptiles)",
    },
    MotionDef {
        name: "trot",
        generator: "gait",
        patterns: &["trot", "pace"],
        presets: &[],
        froude: true,
        about: "symmetrical running trot or pace scaled from hip height",
    },
    MotionDef {
        name: "gallop",
        generator: "gait",
        patterns: &["rotary_gallop", "transverse_gallop", "canter", "bound"],
        presets: &[],
        froude: true,
        about: "asymmetrical fast gait (rotary/transverse gallop, canter, or bound)",
    },
    MotionDef {
        name: "idle",
        generator: "idle",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "breathing, subtle weight sway, and tail/trunk secondary motion with planted feet",
    },
    MotionDef {
        name: "attack",
        generator: "swing",
        patterns: &[],
        presets: &["bite", "gore", "stomp"],
        froude: false,
        about: "lunge strike with planted feet (jaw bite, horn/antler gore, or heavy front stomp)",
    },
    MotionDef {
        name: "hit",
        generator: "recoil",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "damped flinch recoil with planted feet",
    },
    MotionDef {
        name: "death",
        generator: "collapse",
        patterns: &[],
        presets: &["topple"],
        froude: false,
        about: "sideways topple collapse resting cleanly on the ground",
    },
];

impl Plan for Quadruped {
    fn name(&self) -> &'static str {
        "quadruped"
    }
    fn about(&self) -> &'static str {
        "four-legged mammals and sprawling reptiles built as pure-quad body plans with 3-segment IK gaits"
    }
    fn size(&self) -> &'static SizeDef {
        &SIZE
    }
    fn numbers(&self) -> &'static [NumberDef] {
        NUMBERS
    }
    fn relations(&self) -> &'static [RelationDef] {
        RELATIONS
    }
    fn traits(&self) -> &'static [TraitDef] {
        TRAITS
    }
    fn roles(&self) -> &'static [RoleDef] {
        ROLES
    }
    fn options(&self) -> &'static [OptionDef] {
        OPTIONS
    }
    fn motions(&self) -> &'static [MotionDef] {
        MOTIONS
    }
    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        write_quadruped(s, w)
    }
}

/// Drawn specimen dimensions and options unpacked for geometry and clip generation.
struct Dim {
    h: f64,
    ov: f64,
    y0: f64,
    bl: f64,
    girdle: f64,
    cd: f64,
    cw: f64,
    rw: f64,
    fll: f64,
    hll: f64,
    fore_shares: [f64; 3],
    hind_shares: [f64; 3],
    blade_share: f64,
    blade_angle: f64,
    fore_digits: f64,
    hind_digits: f64,
    hip_height: f64,
    fore_pastern_angle: f64,
    hind_pastern_angle: f64,
    lg: f64,
    nl: f64,
    n_rise: f64,
    neck_girth: f64,
    hl: f64,
    hw: f64,
    snout: f64,
    el: f64,
    tl: f64,
    tg: f64,
    fl: f64,
    posture: &'static str,
    ear_style: &'static str,
    headgear: &'static str,
    mane: &'static str,
    tail_carriage: &'static str,
    anatomy_sockets: &'static str,
}

/// Computed joint landmarks shared between the rig, body-plan mesh, and clip writer.
struct Landmarks {
    z_rump: f64,
    z_hip: f64,
    y_hip: f64,
    y_sh: f64,
    y_back_hip: f64,
    y_back_sh: f64,
    neck_start: [f64; 3],
    head_base: [f64; 3],
    nose_tip: [f64; 3],
    leg_x_max: f64,
    fore_joints: [[f64; 3]; 4],
    hind_joints: [[f64; 3]; 4],
    /// The shoulder blade's top (left side) on the kinds that stand by the standing rule: the blade
    /// runs from it down and forward to the shoulder joint (`fore_joints[0]`).
    blade_top: Option<[f64; 3]>,
    /// On the kinds that stand by the standing rule, the leg's lowest joint (left side): between the
    /// metapodial (from the wrist or hock, `*_joints[2]`) and the digits, which end at the toe's
    /// tip (`*_joints[3]`). A toe-walker's metacarpophalangeal (metatarsophalangeal) joint, a
    /// hoofed kind's fetlock.
    fore_low: Option<[f64; 3]>,
    hind_low: Option<[f64; 3]>,
    fore_total: f64,
    hind_total: f64,
    paw_r_fore: f64,
    paw_r_hind: f64,
    has_digits: bool,
    has_trunk: bool,
    /// The trunk row where the fore leg's opening starts (it spans two rows forward of it): 5 for
    /// the kinds that stand by the rule (their elbow lies under the chest's middle), 6 otherwise.
    fore_row: usize,
}

fn opt_str<'a>(s: &Specimen, name: &str, allowed: &[&'a str], fallback: &'a str) -> &'a str {
    let v = s.option(name);
    allowed.iter().copied().find(|&a| a == v).unwrap_or(fallback)
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn leg_shares(upper: f64, lower: f64) -> [f64; 3] {
    let distal = (1.0 - upper - lower).max(0.08);
    let sum = upper + lower + distal;
    [upper / sum, lower / sum, distal / sum]
}

/// Solves an exact 3-segment upright leg `(p0, p1, p2, p3)` in world metres where:
/// - `dist3(p0, p1) == s1 * total`, `dist3(p1, p2) == s2 * total`, `dist3(p2, p3) == s3 * total`
/// - `p3[1] == y0` (exact ground contact)
/// - `bend_sign = -1.0` bends elbow backward (`-Z`); `+1.0` bends stifle/knee forward (`+Z`).
///
/// Returns `(joints, actual_y_joint_above_y0)`.
#[allow(clippy::too_many_arguments)]
fn solve_upright_leg(
    x0: f64,
    x_foot: f64,
    z0: f64,
    y0: f64,
    y_j_want: f64,
    total: f64,
    shares: [f64; 3],
    paw_dy_frac: f64,
    foot_z_off: f64,
    max_straight: f64,
    bend_sign: f64,
    digits: Option<(f64, f64)>,
) -> ([[f64; 3]; 4], f64, Option<[f64; 3]>) {
    let l1 = shares[0] * total;
    let l2 = shares[1] * total;
    let l3 = shares[2] * total;

    let p3 = [x_foot, y0, z0 + foot_z_off];
    // The digits (`digits = (length, degrees to the ground)`: a toe-walker's toes, a hoofed leg's
    // pastern and hoof) rise back from the toe's tip to the leg's lowest joint; the metapodial, the
    // rest of the distal share, rises from there at `paw_dy_frac` to the hock. Otherwise the
    // distal bone runs from the toe to the hock.
    let (fet, base, l3c) = match digits {
        Some((lp, a)) => {
            let lp = lp.min(0.8 * l3);
            let (s, c) = dmath::sin_cos_f64(a.to_radians());
            let f = [x_foot, y0 + lp * s, p3[2] - lp * c];
            (Some(f), f, l3 - lp)
        }
        None => (None, p3, l3),
    };
    let dy3c = paw_dy_frac * l3c;
    let dz3 = (l3c * l3c - dy3c * dy3c).max(0.0).sqrt();
    let p2 = [x_foot, base[1] + dy3c, base[2] - dz3];
    let dy3 = if fet.is_some() { p2[1] - y0 } else { dy3c };

    let dx02 = x_foot - x0;
    let dz02 = p2[2] - z0;
    let horiz2 = dx02 * dx02 + dz02 * dz02;

    let d_max = (l1 + l2) * max_straight;
    let d_min = ((l1 - l2).abs() + 0.14 * (l1 + l2)).min(0.80 * d_max);
    let dy_max = (d_max * d_max - horiz2).max(0.0004 * total * total).sqrt();
    let dy_min = (d_min * d_min - horiz2).max(0.0).sqrt();
    let y_j = y_j_want.clamp(dy3 + dy_min, dy3 + dy_max);
    let p0 = [x0, y0 + y_j, z0];

    let v = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let d_len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    let u = [v[0] / d_len, v[1] / d_len, v[2] / d_len];
    // Lateral normal `m` roughly `+X`, orthogonal to `u`, and in-plane forward normal `w = u x m`.
    let mx = 1.0 - u[0] * u[0];
    let my = -u[0] * u[1];
    let mz = -u[0] * u[2];
    let ml = (mx * mx + my * my + mz * mz).sqrt().max(1e-9);
    let m = [mx / ml, my / ml, mz / ml];
    let w = [
        u[1] * m[2] - u[2] * m[1],
        u[2] * m[0] - u[0] * m[2],
        u[0] * m[1] - u[1] * m[0],
    ];

    let a = ((l1 * l1 + d_len * d_len - l2 * l2) / (2.0 * d_len)).clamp(-l1, l1);
    let h_tri = (l1 * l1 - a * a).max(0.0).sqrt();
    let p1 = [
        p0[0] + a * u[0] + bend_sign * h_tri * w[0],
        p0[1] + a * u[1] + bend_sign * h_tri * w[1],
        p0[2] + a * u[2] + bend_sign * h_tri * w[2],
    ];
    ([p0, p1, p2, p3], y_j, fet)
}

// The standing rule of FORM_MEND_FERA (sections 1, 3.A, 4.A, 5.A; the lead's ruling 1 of
// 2026-12-17). Fractions of the withers height and degrees from the vertical. A toe-walker
// (digitigrade, not the rabbit) stands with the forearm vertical, the metacarpal sloped a little
// and the toes on the ground ahead of it (the lead's ruling 15: two bones below the wrist and the
// hock); the metatarsus near vertical and the hind toe behind the hip joint; the stifle and the
// hock fall out of the bones and the hip's height (`hip_height`). A hoofed kind stands with its
// forearm and cannon one vertical line, the humerus laid back as Morna's angles give, the hind
// cannon vertical and the hock under or a little ahead of the hip joint.
/// Toe-walker: the humerus laid back from the vertical, elbow behind (3.A: derived 43, band 40 to
/// 45, ESTIMATE; 44 keeps the wolf's fore toe inside 3.A's -0.10 to -0.15 at the legs' smallest).
/// How far the withers stand above the back behind them, in the withers height: FORM_MEND_FERA 3C
/// (wolf, 0.02 to 0.03) and 4C (horse, 0.025 to 0.035), both ESTIMATEs (no top line is in the
/// library). Laid at 0.028, inside both, which the built mesh reads as about 0.026.
const WITHERS_RISE: f64 = 0.028;
/// How far the croup's line falls from its front to the tail's root, in the withers height. The
/// text's rule is the built top line's fall, 0.04 (FORM_MEND_FERA 3C, wolf, ESTIMATE); the rounding
/// of the trunk's last row and a low tail's root add about 0.03 to the line laid here, so it is
/// laid at 0.01. A high-carried tail (the dog's) lifts the root and reads less.
const CROUP_FALL: f64 = 0.01;
/// The neck's girth toward the head over its middle's, where a kind gives `neck_girth`: FORM_MEND_FERA 3D,
/// the wolf's head end at least 0.70 against its middle's 0.80 (ESTIMATEs on the Labrador's 0.913).
const NECK_HEAD_END: f64 = 0.875;
const TOE_HUMERUS_LEAN_DEG: f64 = 44.0;
/// Toe-walker: the metacarpal from the vertical, its lower end ahead (ruling 15: 10 to 20, ESTIMATE).
const TOE_MC_LEAN_DEG: f64 = 12.0;
/// Toe-walker: the digits' upper joint stands one pad above the ground (ruling 15: 0.03, ESTIMATE)...
const TOE_PAD: f64 = 0.03;
/// ... with the digits 20 to 40 degrees to the ground (ruling 15): where one pad would lay long
/// digits flatter than 20 degrees (the cats'), they lie at 21 (the margin below) and their joint
/// stands higher.
const TOE_DIGITS_DEG: [f64; 2] = [20.0, 40.0];
/// The builder aims one degree inside that band (ruling 28: at 21 where it clamped at 20): the
/// built bone comes out a few hundredths of a degree off its aim (four cats read 19.93 to 19.998).
const TOE_DIGITS_AIM_MARGIN_DEG: f64 = 1.0;
/// Toe-walker: the hind toe behind the hip joint (3.A: 0.05 to 0.15; 5.A: 0.05 to 0.12, ESTIMATE).
const TOE_HIND_BEHIND: f64 = 0.10;
/// Toe-walker: the metatarsus from the vertical, toe ahead (3.A: 0 to 10, "hock perpendicular").
const TOE_MT_LEAN_DEG: f64 = 6.0;
/// Toe-walker: the upper arm, the fore leg's first ring, in the withers height: how far above the
/// under line it lies on the humerus, its whole width across (FORM_MEND_FERA 3B: at least 0.11 at
/// the humerus's middle, ESTIMATE), its front and back half-depths, and how far its outer face
/// stands out of the chest's side (half of `chest_width`). ESTIMATEs of the engine's own, set so
/// the built mesh reads inside 3B's rows.
const UPPER_ARM_RISE: f64 = 0.06;
const UPPER_ARM_WIDTH: f64 = 0.12;
const UPPER_ARM_FRONT: f64 = 0.08;
const UPPER_ARM_BACK: f64 = 0.09;
const UPPER_ARM_PROUD: f64 = 0.02;
/// Toe-walker: the thigh's mass, its half-depth front to back as a share of the femur and its
/// lateral half-width in the withers height (FORM_MEND_FERA 3B: equivalent diameter at least 0.16,
/// width over depth 0.55 to 0.70, ESTIMATE; was 0.46 of the femur and 0.34 of `leg_girth`, a blade
/// of 0.45).
const THIGH_ACROSS: f64 = 0.40;
const THIGH_LATERAL: f64 = 0.06;

/// A toe-walker's digits `(length, degrees to the ground)`: one pad (`TOE_PAD` of the withers
/// height `h`) above the ground at their upper joint, within `TOE_DIGITS_DEG`.
fn toe_digits(len: f64, h: f64) -> (f64, f64) {
    let s = (TOE_PAD * h / len.max(1e-9)).min(1.0);
    let deg = dmath::asin_f64(s)
        .to_degrees()
        .clamp(TOE_DIGITS_DEG[0] + TOE_DIGITS_AIM_MARGIN_DEG, TOE_DIGITS_DEG[1] - TOE_DIGITS_AIM_MARGIN_DEG);
    (len, deg)
}
/// Hoofed: the humerus laid back from the vertical, elbow behind (4.A: Morna-derived 57, 55 to 60).
const HOOF_HUMERUS_LEAN_DEG: f64 = 57.0;
/// Hoofed: the fore cannon from the vertical, its fetlock ahead of the knee (the lead's ruling 8:
/// 0 +/- 6, so that with the forearm vertical the knee's included angle, 175, lies in 4.A's 168 to
/// 176 for Morna's 171.5; the text's arithmetic of 9.4a took the cannon vertical).
const HOOF_CANNON_LEAN_DEG: f64 = 5.0;
/// Hoofed: the hind toe ahead of the hip joint (4.A: +0.10 to +0.16, widened to +0.17 by ruling 8;
/// the hock under the hip or ahead).
const HOOF_HIND_AHEAD: f64 = 0.13;
/// Hoofed: the hip joint's height at most (4.A: the horse's kept at 0.80; Morna 0.817, BSH 0.774).
const HOOF_HIP_MAX: f64 = 0.80;

/// The standing fore leg `(shoulder, elbow, wrist, toe)` of the rule above: the forearm vertical,
/// the distal bone `distal_lean_deg` from the vertical with its toe ahead and on the ground
/// (`y0`), the elbow behind the shoulder joint by the humerus's lean `humerus_deg` from the
/// vertical (at most 0.94 of the humerus's reach, so the solve never fails). Every bone has its exact length `shares * total`; the shoulder
/// joint's height falls out and is returned above `y0`.
#[allow(clippy::too_many_arguments)]
fn solve_standing_fore(
    x0: f64,
    x_foot: f64,
    z0: f64,
    y0: f64,
    total: f64,
    shares: [f64; 3],
    distal_lean_deg: f64,
    humerus_deg: f64,
    digits: Option<(f64, f64)>,
) -> ([[f64; 3]; 4], f64, Option<[f64; 3]>) {
    let l1 = shares[0] * total;
    let l2 = shares[1] * total;
    let l3 = shares[2] * total;
    // With `digits = (length, degrees to the ground)` the distal share is a metapodial
    // (`distal_lean_deg` from the vertical) and the digits, the toe ahead of the lowest joint.
    let (l3c, pdy, pdz) = match digits {
        Some((lp, a)) => {
            let lp = lp.min(0.8 * l3);
            let (s, c) = dmath::sin_cos_f64(a.to_radians());
            (l3 - lp, lp * s, lp * c)
        }
        None => (l3, 0.0, 0.0),
    };
    let (s3, c3) = dmath::sin_cos_f64(distal_lean_deg.to_radians());
    let dx = x_foot - x0;
    // The humerus as seen from the side (it also carries the leg in from `x0` to `x_foot`).
    let l1s = (l1 * l1 - dx * dx).max(0.0).sqrt();
    let dz_max = 0.94 * l1s;
    let dz1 = (l1s * dmath::sin_cos_f64(humerus_deg.to_radians()).0).clamp(0.0, dz_max);
    let dy1 = (l1s * l1s - dz1 * dz1).max(0.0).sqrt();
    let y_j = pdy + l3c * c3 + l2 + dy1;
    let p0 = [x0, y0 + y_j, z0];
    let p1 = [x_foot, p0[1] - dy1, z0 - dz1];
    let p2 = [x_foot, p1[1] - l2, p1[2]];
    let pf = [x_foot, p2[1] - l3c * c3, p2[2] + l3c * s3];
    let p3 = [x_foot, y0, pf[2] + pdz];
    ([p0, p1, p2, p3], y_j, digits.map(|_| pf))
}

/// Solves an exact 3-segment sprawling reptile leg `(p0, p1, p2, p3)` where each segment hits its
/// exact drawn share `shares * total` and `p3[1] == y0`. Returns `(joints, actual_y_joint)`.
#[allow(clippy::too_many_arguments)]
fn solve_sprawl_leg(
    x0: f64,
    z0: f64,
    y0: f64,
    y_j_want: f64,
    total: f64,
    shares: [f64; 3],
    is_fore: bool,
) -> ([[f64; 3]; 4], f64) {
    let l1 = shares[0] * total;
    let l2 = shares[1] * total;
    let l3 = shares[2] * total;
    // Upper limb extends laterally outward, slightly upward, and angled back (fore) / forward (hind).
    let (ux, uy, uz): (f64, f64, f64) = (0.860, 0.120, if is_fore { -0.496 } else { 0.496 });
    let ul = (ux * ux + uy * uy + uz * uz).sqrt();
    let dy1 = l1 * uy / ul;
    // Keep elbow/knee cleanly within exact reach of both `l2` and `l3` down to `y = y0`.
    let y_j_hi = (0.86 * l2 + 0.72 * l3 - dy1).max(0.18 * total);
    let y_j_lo = (0.14 * total).min(y_j_hi);
    let y_j = y_j_want.clamp(y_j_lo, y_j_hi);
    let p0 = [x0, y0 + y_j, z0];
    let p1 = [p0[0] + l1 * ux / ul, p0[1] + dy1, p0[2] + l1 * uz / ul];

    // Shin descends steeply to ankle height `y2` within exact reach of both `l2` and `l3`, keeping
    // generous 2-bone IK flexion slack for sprawling `walk` and `trot` strides.
    let y2_lo = y0 + 0.22 * l3;
    let y2_hi = (y0 + 0.80 * l3).min(p1[1] - 0.15 * l2).max(y2_lo);
    let y2_init = (y0 + 0.42 * l3).clamp(y2_lo, y2_hi);
    let dy2 = (p1[1] - y2_init).clamp(0.10 * l2, 0.94 * l2);
    let y2 = (p1[1] - dy2).clamp(y2_lo, y0 + 0.88 * l3);
    let dy2_eff = (p1[1] - y2).min(0.98 * l2);
    let dr2 = (l2 * l2 - dy2_eff * dy2_eff).max(0.0).sqrt();
    let (s2x, s2z) = if is_fore { (0.240, 0.9708) } else { (0.240, -0.9708) };
    let p2 = [p1[0] + dr2 * s2x, y2, p1[2] + dr2 * s2z];

    // Foot descends from `p2` forward+outward to exact ground `y = y0`.
    let dy3 = (p2[1] - y0).min(0.98 * l3);
    let dr3 = (l3 * l3 - dy3 * dy3).max(0.0).sqrt();
    let p3 = [p2[0] + dr3 * 0.36, y0, p2[2] + dr3 * 0.933];
    ([p0, p1, p2, p3], y_j)
}

fn compute_landmarks(d: &Dim) -> Landmarks {
    let z_rump = -0.50 * d.bl;
    // The shoulder joint and the hip joint lie `girdle_span` of the body length apart about the
    // point 0.03 of it behind the middle (the default 0.62 puts them at +0.28 and -0.34, as before).
    let z_girdle_mid = -0.03 * d.bl;
    let z_hip = z_girdle_mid - 0.5 * d.girdle * d.bl;
    let z_sh = z_girdle_mid + 0.5 * d.girdle * d.bl;
    let z_chest = 0.50 * d.bl;

    let sprawling = d.posture == "sprawling";
    let unguli = d.posture == "unguligrade";
    let planti = d.posture == "plantigrade";
    // The rabbit (a sitting lagomorph, FORM_MEND_FERA section 6) keeps its own crouch for now.
    let toe_walker = d.posture == "digitigrade" && d.ear_style != "long";
    let has_trunk = d.headgear == "trunk_tusks";
    // Hooves (unguligrade) and columnar elephant feet have solid flat soles; pawed mammals
    // (digitigrade, plantigrade bear) and sprawling reptiles have 4 forward toes.
    let has_digits = !unguli && !(planti && has_trunk);

    // Target shoulder/hip standing height above ground (`y_sh_want`, `y_hip_want`) before exact
    // 3-segment leg solve enforces `fore_total == d.fll` and `hind_total == d.hll` (< 0.1%).
    let (y_sh_want, y_hip_want) = if sprawling {
        let min_leg = d.fll.min(d.hll);
        let j = (0.56 * d.h).min(0.48 * min_leg).max(0.24 * d.h);
        (j, j * 0.98)
    } else if unguli {
        // The shoulder joint's height falls out of the standing fore leg (`solve_standing_fore`).
        let ys = (0.94 * d.fll).clamp(0.54 * d.h, 0.84 * d.h);
        let yh = (0.93 * d.hll).clamp(0.54 * d.h, HOOF_HIP_MAX * d.h);
        (ys, yh)
    } else if toe_walker {
        // The shoulder joint's height falls out of the standing fore leg (`solve_standing_fore`).
        (0.89 * d.fll, d.hip_height * d.h)
    } else if planti && has_trunk {
        // Columnar elephant legs: nearly vertical pillars.
        let ys = (0.92 * d.fll).clamp(0.52 * d.h, 0.76 * d.h);
        let yh = (0.92 * d.hll).clamp(0.52 * d.h, 0.76 * d.h);
        (ys, yh)
    } else if planti {
        let ys = (0.84 * d.fll).clamp(0.48 * d.h, 0.76 * d.h);
        let yh = (0.84 * d.hll).clamp(0.48 * d.h, 0.78 * d.h);
        (ys, yh)
    } else {
        // Digitigrade: athletic natural stance with folded slack for gallop and lagomorph crouch.
        let ys = (0.89 * d.fll).clamp(0.50 * d.h, 0.80 * d.h);
        let yh = (0.88 * d.hll).clamp(0.50 * d.h, 0.82 * d.h);
        (ys, yh)
    };

    // Lateral leg centres cleanly outside midline and strictly inside chest/rump breadth so
    // shoulder/hip joints never poke outside narrow cursorial torsos.
    let fore_x = (0.36 * d.cw).max(0.42 * d.lg + 0.005 * d.ov).min(0.43 * d.cw);
    let hind_x = (0.37 * d.rw).max(0.42 * d.lg + 0.005 * d.ov).min(0.43 * d.rw);

    let (fore_joints, hind_joints, y_sh, y_hip, leg_x_max, fore_low, hind_low) = if sprawling {
        let (fj, ys) = solve_sprawl_leg(fore_x, z_sh, d.y0, y_sh_want, d.fll, d.fore_shares, true);
        let (hj, yh) = solve_sprawl_leg(hind_x, z_hip, d.y0, y_hip_want, d.hll, d.hind_shares, false);
        (fj, hj, ys, yh, fj[3][0].max(hj[3][0]).max(fj[2][0]).max(hj[2][0]), None, None)
    } else if unguli {
        // The fetlock is a joint (the lead's ruling 8): a cannon (the metapodial), then the digits,
        // pastern and hoof as one bone (ruling 15).
        let (fj, ys, ff) = solve_standing_fore(
            fore_x, fore_x * 0.90, z_sh, d.y0, d.fll,
            d.fore_shares, HOOF_CANNON_LEAN_DEG, HOOF_HUMERUS_LEAN_DEG,
            Some((d.fore_digits, d.fore_pastern_angle)),
        );
        // The hind cannon vertical (`paw_dy_frac` 1), its hoof `HOOF_HIND_AHEAD` ahead of the hip joint.
        let (hj, yh, hf) = solve_upright_leg(
            hind_x, hind_x * 0.90, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 1.0, HOOF_HIND_AHEAD * d.h, 0.952, 1.0,
            Some((d.hind_digits, d.hind_pastern_angle)),
        );
        (fj, hj, ys, yh, fore_x.max(hind_x), ff, hf)
    } else if toe_walker {
        // Two bones below the wrist and the hock (the lead's ruling 15): the metapodial, then the
        // toes on the ground ahead of it.
        let (fj, ys, ff) = solve_standing_fore(
            fore_x, fore_x * 0.92, z_sh, d.y0, d.fll,
            d.fore_shares, TOE_MC_LEAN_DEG, TOE_HUMERUS_LEAN_DEG,
            Some(toe_digits(d.fore_digits, d.h)),
        );
        let mt_dy = dmath::sin_cos_f64(TOE_MT_LEAN_DEG.to_radians()).1;
        let (hj, yh, hf) = solve_upright_leg(
            hind_x, hind_x * 0.92, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, mt_dy, -TOE_HIND_BEHIND * d.h, 0.95, 1.0,
            Some(toe_digits(d.hind_digits, d.h)),
        );
        (fj, hj, ys, yh, fore_x.max(hind_x), ff, hf)
    } else if planti && has_trunk {
        let (fj, ys, _) = solve_upright_leg(
            fore_x, fore_x * 0.95, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.65, 0.10 * d.fll, 0.955, -1.0, None,
        );
        let (hj, yh, _) = solve_upright_leg(
            hind_x, hind_x * 0.95, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.65, 0.08 * d.hll, 0.955, 1.0, None,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x), None, None)
    } else if planti {
        let (fj, ys, _) = solve_upright_leg(
            fore_x, fore_x * 0.94, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.48, 0.12 * d.fll, 0.940, -1.0, None,
        );
        let (hj, yh, _) = solve_upright_leg(
            hind_x, hind_x * 0.94, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.50, 0.08 * d.hll, 0.940, 1.0, None,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x), None, None)
    } else {
        let (fj, ys, _) = solve_upright_leg(
            fore_x, fore_x * 0.92, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.88, 0.05 * d.fll, 0.935, -1.0, None,
        );
        let (hj, yh, _) = solve_upright_leg(
            hind_x, hind_x * 0.92, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.88, -0.02 * d.hll, 0.915, 1.0, None,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x), None, None)
    };

    // The shoulder blade (the lead's ruling 7, FORM_MEND_FERA 9.1) on the kinds that stand by the
    // standing rule: `blade_share` of the humerus long, from the shoulder joint up and back at
    // `blade_angle` to the ground (seen from the side) to its top under the withers, which lies
    // toward the midline (0.6 of the shoulder joint's distance from it) on the chest's narrowing.
    let blade_top = (toe_walker || unguli).then(|| {
        let s = fore_joints[0];
        let lb = d.blade_share * d.fore_shares[0] * d.fll;
        let dx = -0.4 * s[0];
        let side = (lb * lb - dx * dx).max(0.0).sqrt();
        let (sa, ca) = dmath::sin_cos_f64(d.blade_angle.to_radians());
        [s[0] + dx, s[1] + side * sa, s[2] - side * ca]
    });

    // Dorsal ridge reaches `withers_height` over the shoulders; subtle croup contour at the rump.
    let y_back_sh = d.y0 + d.h;
    let croup_ratio = if sprawling {
        0.94
    } else if d.hll > d.fll * 1.18 {
        // Lagomorph / crouched jumper: higher rounded haunches.
        1.08
    } else {
        0.96
    };
    let y_back_hip = (d.y0 + d.h * croup_ratio).max(d.y0 + y_hip + 0.14 * d.cd);

    // Each leg's bones from the top joint to the toe (the distal share through its lowest joint).
    let leg_len = |j: &[[f64; 3]; 4], low: Option<[f64; 3]>| {
        let distal = low.map_or(dist3(j[2], j[3]), |f| dist3(j[2], f) + dist3(f, j[3]));
        dist3(j[0], j[1]) + dist3(j[1], j[2]) + distal
    };
    let fore_total = leg_len(&fore_joints, fore_low);
    let hind_total = leg_len(&hind_joints, hind_low);

    // Neck & head axis from front of chest.
    let y_chest_mid = y_back_sh - 0.44 * d.cd;
    let neck_start = [0.0, y_chest_mid + 0.10 * d.cd, z_chest];
    let n_fwd = (1.0 - d.n_rise * d.n_rise).max(0.04).sqrt();
    let head_base = [
        0.0,
        neck_start[1] + d.nl * d.n_rise,
        neck_start[2] + d.nl * n_fwd,
    ];
    let head_drop = if unguli {
        -0.32 * d.hl
    } else if has_trunk {
        -0.18 * d.hl
    } else if sprawling {
        -0.06 * d.hl
    } else {
        -0.16 * d.hl
    };
    let head_fwd = (d.hl * d.hl - head_drop * head_drop).max(0.25 * d.hl * d.hl).sqrt();
    let nose_tip = [0.0, head_base[1] + head_drop, head_base[2] + head_fwd];

    let paw_r_fore = if unguli {
        0.28 * d.lg
    } else if planti && has_trunk {
        0.54 * d.lg
    } else if sprawling {
        (0.20 * d.lg).min(0.020)
    } else {
        (0.23 * d.lg).min(0.020)
    };
    let paw_r_hind = if unguli {
        0.27 * d.lg
    } else if planti && has_trunk {
        0.52 * d.lg
    } else if sprawling {
        (0.21 * d.lg).min(0.020)
    } else {
        (0.24 * d.lg).min(0.020)
    };

    Landmarks {
        z_rump,
        z_hip,
        y_hip,
        y_sh,
        y_back_hip,
        y_back_sh,
        neck_start,
        head_base,
        nose_tip,
        leg_x_max,
        fore_joints,
        hind_joints,
        blade_top,
        fore_low,
        hind_low,
        fore_total,
        hind_total,
        paw_r_fore,
        paw_r_hind,
        has_digits,
        has_trunk,
        fore_row: if toe_walker || unguli { 5 } else { 6 },
    }
}

fn write_quadruped(s: &Specimen, w: &mut Writing) -> Result<(), Error> {
    let h = s.get("withers_height");
    let ov = (h / 0.65).clamp(0.05, 20.0);
    // Non-zero ground offset (> 1e-6) so BodyPlanBuilder emits explicit `ground_y` identically into
    // both `rig_json()` and `to_json()`, aligning mesh soles and bone tips at exact `y = 0.0000`.
    let y0 = round(0.02 * ov, Unit::Metre).max(0.002);

    let d = Dim {
        h,
        ov,
        y0,
        bl: s.get("body_length"),
        girdle: s.get("girdle_span"),
        cd: s.get("chest_depth"),
        cw: s.get("chest_width"),
        rw: s.get("rump_width"),
        fll: s.get("fore_leg_length"),
        hll: s.get("hind_leg_length"),
        fore_shares: leg_shares(s.get("fore_upper_share"), s.get("fore_lower_share")),
        hind_shares: leg_shares(s.get("hind_upper_share"), s.get("hind_lower_share")),
        blade_share: s.get("blade_share"),
        blade_angle: s.get("blade_angle"),
        fore_digits: s.get("fore_digit_length"),
        hind_digits: s.get("hind_digit_length"),
        hip_height: s.get("hip_height"),
        fore_pastern_angle: s.get("fore_pastern_angle"),
        hind_pastern_angle: s.get("hind_pastern_angle"),
        lg: s.get("leg_girth"),
        nl: s.get("neck_length"),
        n_rise: s.get("neck_rise"),
        neck_girth: s.get("neck_girth"),
        hl: s.get("head_length"),
        hw: s.get("head_width"),
        snout: s.get("snout_share"),
        el: s.get("ear_length"),
        tl: s.get("tail_length"),
        tg: s.get("tail_girth"),
        fl: s.get("feature_length"),
        posture: opt_str(s, "foot_posture", &["digitigrade", "unguligrade", "plantigrade", "sprawling"], "digitigrade"),
        ear_style: opt_str(s, "ear_style", &["pointed", "rounded", "floppy", "long", "broad", "none"], "pointed"),
        headgear: opt_str(s, "headgear", &["none", "horns", "antlers", "tusks", "trunk_tusks"], "none"),
        mane: opt_str(s, "mane", &["none", "full", "ridge"], "none"),
        tail_carriage: opt_str(s, "tail_carriage", &["low", "level", "high", "bob"], "low"),
        anatomy_sockets: opt_str(s, "anatomy_sockets", &["none", "predator"], "none"),
    };
    let lm = compute_landmarks(&d);

    let mut bp = BodyPlanBuilder::new(&s.kind).subdiv(1);
    bp.scale("overall", d.ov);
    bp.ground_y(d.y0);

    add_bones(&mut bp, &d, &lm);
    let (withers_built, hind_belly_y, fore_belly_y) = add_trunk(&mut bp, &d, &lm);
    add_legs(&mut bp, &d, &lm, hind_belly_y, fore_belly_y);
    add_tail(&mut bp, &d, &lm);
    add_ears_and_headgear(&mut bp, &d, &lm);
    add_eyes(&mut bp, &d, &lm);

    w.body_plan(&bp, "coat", &["coat", "underside", "eye", "claw"])?;
    if d.anatomy_sockets == "predator" {
        build_anatomy_spec(&d, &lm).write_parts(w)?;
    }
    // Landmark-anchored parametric `pilus` manes & tail plumes (replaces inflated neck-tube blobs).
    if d.mane == "full" {
        w.pilus_creature_part(
            "mane",
            "claw",
            "lion_mane",
            &bp,
            (0.22 * d.h).clamp(0.08, 0.34),
            0.90,
            1.12,
            None,
        )?;
        w.pilus_creature_part(
            "tail_tuft",
            "claw",
            "tail_plume",
            &bp,
            (0.075 * d.h).clamp(0.04, 0.12),
            0.78,
            1.04,
            None,
        )?;
    } else if d.mane == "ridge" && d.posture == "unguligrade" {
        w.pilus_creature_part(
            "mane",
            "claw",
            "horse_mane",
            &bp,
            (0.16 * d.h).clamp(0.08, 0.28),
            0.94,
            1.05,
            Some("center"),
        )?;
        w.pilus_creature_part(
            "tail_plume",
            "claw",
            "tail_plume",
            &bp,
            (0.28 * d.h).clamp(0.12, 0.48),
            0.95,
            1.15,
            None,
        )?;
    }
    write_clips(w, &d, &lm)?;

    w.fact("withers_built", withers_built, "m");
    w.fact("hip_height", lm.y_hip, "m");
    w.fact("body_length", d.bl, "m");
    Ok(())
}

/// Scales a world-metre coordinate into the `overall = ov` unscaled plan frame.
#[inline]
fn pt(d: &Dim, p: [f64; 3]) -> [f64; 3] {
    [p[0] / d.ov, p[1] / d.ov, p[2] / d.ov]
}

#[inline]
fn sc(d: &Dim, v: f64) -> f64 {
    v / d.ov
}

/// Whose head and neck a kind has: a dog's, a cat's or a horse's. The other kinds keep the older
/// rows of `add_trunk`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HeadKind {
    Canid,
    Felid,
    Equid,
}

/// A digitigrade kind with rounded ears or a short face is a cat, with another ear a dog (a long ear
/// is a rabbit's); an unguligrade kind with a ridge mane is a horse.
fn head_kind(d: &Dim) -> Option<HeadKind> {
    if d.posture == "digitigrade" && d.ear_style != "long" {
        Some(if d.snout <= 0.34 || d.ear_style == "rounded" { HeadKind::Felid } else { HeadKind::Canid })
    } else if d.posture == "unguligrade" && d.mane == "ridge" {
        Some(HeadKind::Equid)
    } else {
        None
    }
}

/// One cross-section of the head (trunk rows 11..=17): where it stands along the head's line from
/// the skull's base to the nose (`t`), how far its centre stands above that line (`dy`), its
/// half-width (`rx`, in `head_width`), how far its top stands above its centre and its bottom below
/// (`up`, `dn`, in `head_length`), and its squareness.
#[derive(Clone, Copy)]
struct HeadRow {
    t: f64,
    dy: f64,
    rx: f64,
    up: f64,
    dn: f64,
    sq: f64,
}

/// The head's seven rows for a dog, a cat or a horse (FORM_MEND 5: a skull with a brow and cheeks,
/// wide at the cheekbones; a step down from the brow to the muzzle; a muzzle with depth and a blunt
/// end; a lower jaw with depth meeting the skull at an angle under the ear). Rows 11..13 are the
/// skull (the base, the jaw's angle and the cheekbones, the brow over the eyes), rows 14..17 the
/// muzzle (the stop, its middle, the nose). A dog's skull is wide at the cheekbones and its muzzle
/// long and box-like; a cat's head broad and short with a deep chin; a horse's long, with a flat
/// forehead, a deep jaw at the cheek and a narrow muzzle. Every number is an ESTIMATE of the
/// engine's own, read from the clay views, and none is measured or traced.
fn head_rows(d: &Dim) -> Option<[HeadRow; 7]> {
    let kind = head_kind(d)?;
    let s = 1.0 - d.snout;
    let ts = [0.06 * s, 0.42 * s, 0.85 * s, s + 0.10 * d.snout, s + 0.38 * d.snout, s + 0.70 * d.snout, 1.0];
    // (dy, rx, up, dn, square) by row.
    let k: [[f64; 5]; 7] = match kind {
        HeadKind::Canid => [
            [0.02, 0.36, 0.19, 0.16, 2.2],
            [0.02, 0.50, 0.27, 0.25, 2.3],
            [0.03, 0.42, 0.24, 0.21, 2.3],
            [-0.01, 0.27, 0.15, 0.20, 2.6],
            [-0.01, 0.24, 0.135, 0.18, 2.6],
            [-0.01, 0.22, 0.125, 0.16, 2.6],
            [-0.005, 0.19, 0.105, 0.13, 2.4],
        ],
        HeadKind::Felid => [
            [0.02, 0.38, 0.21, 0.19, 2.2],
            [0.03, 0.52, 0.31, 0.30, 2.3],
            [0.04, 0.46, 0.28, 0.27, 2.3],
            [0.0, 0.37, 0.20, 0.30, 2.6],
            [0.0, 0.34, 0.185, 0.28, 2.6],
            [0.0, 0.31, 0.17, 0.25, 2.6],
            [0.0, 0.26, 0.14, 0.20, 2.4],
        ],
        HeadKind::Equid => [
            [0.02, 0.36, 0.13, 0.13, 2.2],
            [0.0, 0.48, 0.16, 0.30, 2.4],
            [0.02, 0.50, 0.15, 0.25, 2.4],
            [0.0, 0.34, 0.12, 0.17, 2.5],
            [0.0, 0.28, 0.105, 0.14, 2.5],
            [0.0, 0.26, 0.095, 0.12, 2.5],
            [-0.01, 0.27, 0.085, 0.11, 2.4],
        ],
    };
    Some(std::array::from_fn(|i| HeadRow { t: ts[i], dy: k[i][0], rx: k[i][1], up: k[i][2], dn: k[i][3], sq: k[i][4] }))
}

/// The point of a head row's surface at the angle `az` from the top (degrees), in world metres.
fn head_surface(d: &Dim, lm: &Landmarks, r: &HeadRow, az: f64) -> [f64; 3] {
    let p = lerp3(lm.head_base, lm.nose_tip, r.t);
    let (s, c) = dmath::sin_cos_f64(az.to_radians());
    let e = 2.0 / r.sq;
    let pw = |v: f64| if v.abs() <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(v.abs()) * e) };
    let ry = if c >= 0.0 { r.up } else { r.dn };
    [r.rx * d.hw * pw(s), p[1] + (r.dy + ry * pw(c)) * d.hl, p[2]]
}

fn cranium_height(d: &Dim, lm: &Landmarks) -> f64 {
    if lm.has_trunk {
        0.92 * d.hw
    } else if d.posture == "sprawling" {
        0.34 * d.hw
    } else if d.posture == "unguligrade" {
        0.74 * d.hw
    } else if d.snout <= 0.32 {
        0.64 * d.hw
    } else {
        0.58 * d.hw
    }
}

fn add_bones(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let y_pelv = lm.y_back_hip - 0.36 * d.cd;
    let y_sp = 0.5 * (lm.y_back_hip + lm.y_back_sh) - 0.38 * d.cd;
    let y_ch = lm.y_back_sh - 0.40 * d.cd;

    let pelvis_h = [0.0, y_pelv, lm.z_hip];
    let pelvis_t = [0.0, y_sp, -0.05 * d.bl];
    let spine_t = [0.0, y_ch, 0.22 * d.bl];
    let chest_t = lm.neck_start;
    let head_h = lm.head_base;
    let head_t = lm.nose_tip;
    let skull_end = 1.0 - d.snout;
    let (jaw_h, jaw_t) = if let Some(rows) = head_rows(d) {
        // Place the jaw bone directly from `head_rows` so it lies strictly inside the solid lower
        // mandible (between the oral cavity floor ~0.64*dn and the subdivided chin ~0.94*dn) for
        // every canid, felid, and equid skull ratio.
        let t_h = 0.70 * skull_end;
        let w_h = ((t_h - rows[1].t) / (rows[2].t - rows[1].t).max(1e-6)).clamp(0.0, 1.0);
        let dy_h = rows[1].dy + (rows[2].dy - rows[1].dy) * w_h;
        let dn_h = rows[1].dn + (rows[2].dn - rows[1].dn) * w_h;
        let y_h_rel = (rows[3].dy - 0.78 * rows[3].dn).max(dy_h - 0.78 * dn_h);
        let y_t_rel = rows[5].dy - 0.80 * rows[5].dn;
        let base_h = lerp3(head_h, head_t, t_h);
        let base_t = lerp3(head_h, head_t, rows[5].t);
        (
            [0.0, base_h[1] + y_h_rel * d.hl, base_h[2]],
            [0.0, base_t[1] + y_t_rel * d.hl, base_t[2]],
        )
    } else {
        let ch = cranium_height(d, lm);
        let jaw_mid_ryd_k = if lm.has_trunk {
            0.50
        } else if d.posture == "sprawling" {
            0.32
        } else if d.posture == "unguligrade" {
            0.54
        } else {
            0.40
        };
        let jaw_h_t = (skull_end - 0.14).clamp(0.30, 0.68);
        let jaw_h_base = lerp3(head_h, head_t, jaw_h_t);
        let jaw_h_drop = if d.posture == "unguligrade" { 0.54 } else { 0.44 };
        let jaw_t_base = lerp3(head_h, head_t, skull_end + 0.74 * d.snout);
        let jaw_t_k = if d.posture == "unguligrade" { 0.82 } else { 0.76 };
        (
            [0.0, jaw_h_base[1] - jaw_h_drop * ch, jaw_h_base[2]],
            [0.0, jaw_t_base[1] - jaw_t_k * jaw_mid_ryd_k * ch, jaw_t_base[2]],
        )
    };

    bp.bone("root", None, pt(d, [0.0, 0.0, 0.0]), pt(d, [0.0, 0.12 * d.h, 0.0]), false, "overall");
    bp.bone("pelvis", Some("root"), pt(d, pelvis_h), pt(d, pelvis_t), false, "overall");
    bp.bone("spine", Some("pelvis"), pt(d, pelvis_t), pt(d, spine_t), false, "overall");
    bp.bone("chest", Some("spine"), pt(d, spine_t), pt(d, chest_t), false, "overall");
    bp.bone("neck", Some("chest"), pt(d, chest_t), pt(d, head_h), false, "overall");
    bp.bone("head", Some("neck"), pt(d, head_h), pt(d, head_t), false, "head");
    bp.bone("jaw", Some("head"), pt(d, jaw_h), pt(d, jaw_t), false, "snout");

    // Tail chain (2 bones).
    let (tail_mid, tail_tip) = tail_bone_endpoints(d, lm);
    let tail_root = [0.0, y_pelv + 0.04 * d.cd, lm.z_rump];
    bp.bone("tail_base", Some("pelvis"), pt(d, tail_root), pt(d, tail_mid), false, "tail");
    bp.bone("tail_tip", Some("tail_base"), pt(d, tail_mid), pt(d, tail_tip), false, "tail");

    // Optional elephant trunk chain (3 bones for smooth natural sway).
    if lm.has_trunk {
        let (t1, t2, t3) = trunk_bone_endpoints(d, lm);
        bp.bone("trunk_base", Some("head"), pt(d, lm.nose_tip), pt(d, t1), false, "snout");
        bp.bone("trunk_mid", Some("trunk_base"), pt(d, t1), pt(d, t2), false, "snout");
        bp.bone("trunk_tip", Some("trunk_mid"), pt(d, t2), pt(d, t3), false, "snout");
    }

    // Mirrored fore and hind legs (auto-detected by `specula-anim`'s `gait`): upper, lower and paw;
    // a kind that stands by the standing rule hangs its fore leg from a shoulder blade
    // (`front_blade_l`, from its top down to the shoulder joint: the gait leaves it at rest), and
    // its distal share is a metapodial (`*_meta_l`, wrist or hock to the leg's lowest joint: a
    // hoofed kind's cannon) and the digits (`*_paw_l`, from that joint to the toe's tip: a
    // toe-walker's toes, a hoofed kind's pastern and hoof), read as the leg's metapodial and foot.
    let fj = lm.fore_joints;
    let fore_parent = match lm.blade_top {
        Some(top) => {
            bp.bone("front_blade_l", Some("chest"), pt(d, top), pt(d, fj[0]), true, "leg");
            "front_blade_l"
        }
        None => "chest",
    };
    bp.bone("front_upper_l", Some(fore_parent), pt(d, fj[0]), pt(d, fj[1]), true, "leg");
    bp.bone("front_lower_l", Some("front_upper_l"), pt(d, fj[1]), pt(d, fj[2]), true, "leg");
    add_distal(bp, d, "front", fj, lm.fore_low);

    let hj = lm.hind_joints;
    bp.bone("hind_upper_l", Some("pelvis"), pt(d, hj[0]), pt(d, hj[1]), true, "leg");
    bp.bone("hind_lower_l", Some("hind_upper_l"), pt(d, hj[1]), pt(d, hj[2]), true, "leg");
    add_distal(bp, d, "hind", hj, lm.hind_low);
}

/// A leg's distal bones below `{leg}_lower_l`: one paw bone to the toe's tip, or a metapodial
/// `meta` to the leg's lowest joint and the digits, `paw`, from there.
fn add_distal(bp: &mut BodyPlanBuilder, d: &Dim, leg: &str, j: [[f64; 3]; 4], low: Option<[f64; 3]>) {
    let (lower, paw) = (format!("{leg}_lower_l"), format!("{leg}_paw_l"));
    match low {
        Some(f) => {
            let meta = format!("{leg}_meta_l");
            bp.bone(&meta, Some(&lower), pt(d, j[2]), pt(d, f), true, "leg");
            bp.bone(&paw, Some(&meta), pt(d, f), pt(d, j[3]), true, "leg");
        }
        None => {
            bp.bone(&paw, Some(&lower), pt(d, j[2]), pt(d, j[3]), true, "leg");
        }
    }
}

fn tail_bone_endpoints(d: &Dim, lm: &Landmarks) -> ([f64; 3], [f64; 3]) {
    // Exact root matches `add_bones` (`y_pelv + 0.04 * d.cd = lm.y_back_hip - 0.32 * d.cd`).
    let y_start = lm.y_back_hip - 0.32 * d.cd;
    let z_start = lm.z_rump;
    // Keep resting tail comfortably above ground while preserving exact `0.5 * d.tl` per segment
    // (`dist3(root, mid) + dist3(mid, tip) == d.tl` even when clamped to `floor_y`).
    // A dog's brush hangs to about its hocks (ESTIMATE of the engine's own).
    let brush = head_kind(d) == Some(HeadKind::Canid) && d.tail_carriage == "low";
    let tail_floor_k = if d.posture == "sprawling" {
        0.14
    } else if brush {
        0.12
    } else if d.mane == "ridge" && d.posture == "unguligrade" {
        // Flowing equine tail plume hangs ~0.28 WH below the dock; dock floor at 0.50 WH keeps the
        // plume tips around hock height (~0.25-0.30 WH) with clean ground clearance during canter.
        0.50
    } else if d.mane == "full" {
        0.44
    } else {
        0.34
    };
    let floor_y = d.y0 + tail_floor_k * d.h + d.tg * 0.55;
    let hang_low = d.posture == "unguligrade" || lm.has_trunk;
    let (dy1_dir, dy2_dir) = match d.tail_carriage {
        "high" => (0.46, 0.60),
        "level" => (-0.12, -0.16),
        "bob" => (0.24, -0.16),
        _ if brush => (-0.80, -0.94),
        _ if hang_low => (-0.82, -0.88),
        _ => (-0.54, -0.56),
    };
    let half = 0.5 * d.tl;
    let y_mid = (y_start + half * dy1_dir).max(floor_y);
    let dy1 = (y_mid - y_start).clamp(-0.98 * half, 0.98 * half);
    let y_mid = y_start + dy1;
    let dz1 = -(half * half - dy1 * dy1).max(0.0).sqrt();
    let mid = [0.0, y_mid, z_start + dz1];

    let y_tip = (y_mid + half * dy2_dir).max(floor_y);
    let dy2 = (y_tip - y_mid).clamp(-0.98 * half, 0.98 * half);
    let y_tip = y_mid + dy2;
    let dz2 = -(half * half - dy2 * dy2).max(0.0).sqrt();
    let tip = [0.0, y_tip, mid[2] + dz2];
    (mid, tip)
}

fn trunk_bone_endpoints(d: &Dim, lm: &Landmarks) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let base = lm.nose_tip;
    let floor_y = d.y0 + 0.28 * d.h;
    let len = (0.86 * d.fl).min(base[1] - floor_y).max(0.25 * d.h);
    // Strictly advancing +Z across every station keeps `Attach::End` XY rings untwisted with zero
    // turned faces while giving the elephant trunk a full downward-hanging S-curve.
    let t1 = [0.0, (base[1] - 0.36 * len).max(floor_y), base[2] + 0.16 * len];
    let t2 = [0.0, (base[1] - 0.72 * len).max(floor_y), base[2] + 0.25 * len];
    let t3 = [0.0, (base[1] - 0.94 * len).max(floor_y), base[2] + 0.36 * len];
    (t1, t2, t3)
}

/// 18-row pure-quad trunk (rump rows 0..3, waist 4..5, chest 6..8, neck 9..10, skull 11..13,
/// snout 14..17), leaving non-overlapping interior patches for legs, ears, horns/antlers, and tusks.
/// Returns the built shoulder-withers height above ground (`y = 0`) evaluated directly on the
/// Catmull-Clark subdivided dorsal midline over the shoulder stations (rows 6..=8).
fn add_trunk(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) -> (f64, f64, f64) {
    let sprawling = d.posture == "sprawling";
    let full_mane = d.mane == "full";
    let ridge_mane = d.mane == "ridge";
    let is_boar = d.headgear == "tusks";

    let belly_floor = d.y0 + if sprawling { 0.16 * d.h } else { 0.20 * d.h };
    let clamp_ry_dn = |cy: f64, ry_dn: f64| ry_dn.min((cy - belly_floor).max(0.015 * d.h));

    // Species musculature profile per C11 (Hudson 2011 felids, Payne 2005 equids, Williams 2008 canids).
    let is_felid = head_kind(d) == Some(HeadKind::Felid);
    let is_canid = head_kind(d) == Some(HeadKind::Canid);
    let is_equid = d.posture == "unguligrade" && ridge_mane;
    let is_cervid = d.posture == "unguligrade" && d.headgear == "antlers";
    let is_bovid = d.posture == "unguligrade" && d.headgear == "horns";
    let is_bear = d.posture == "plantigrade" && !lm.has_trunk && d.h >= 0.55;
    let is_rabbit = d.ear_style == "long";

    // Waist tuck: athletic cursorial tuck for wolf/fox/cat/deer/horse, full barrel for cattle/bear/elephant/boar
    // (by build, not by the chest's depth alone: a deep-chested cat or wolf keeps its tuck).
    let cursorial = is_canid || is_felid || is_equid || is_cervid || is_rabbit;
    let deep_barrel = lm.has_trunk || (d.cd / d.h >= 0.47 && !cursorial);
    let waist_rx = if deep_barrel { 0.92 } else { 0.78 };
    let waist_ry = if deep_barrel { 0.90 } else { 0.74 };
    let sq_body = if sprawling { 2.60 } else if deep_barrel { 2.3 } else { 2.1 };
    let dorsal_ridge = if ridge_mane && sprawling { 1.16 } else { 1.0 };

    // Rows 0..8: trunk from rump (`z_rump`) to chest front (`z_chest`).
    // Taper row 0 smoothly so short-tailed plantigrade mammals (bears) have rounded hindquarters
    // rather than a flat vertical rear wall.
    let trunk_z_fracs = [0.0, 0.10, 0.20, 0.32, 0.45, 0.58, 0.72, 0.86, 1.00];
    // Seen from above, an upright runner has hips (rows 1-2), a narrow loin (row 3), the barrel of its
    // ribs widest just behind the elbows (row 5) and narrower shoulders (row 7) (ESTIMATES of the
    // engine's own, set from the clay views; the barrel's width is the drawn `chest_width`). Full
    // barrels and sprawling reptiles keep their even trunk.
    let trunk_rx_k = if cursorial && !sprawling {
        [0.32, 0.37, 0.38, waist_rx * 0.44, 0.40, 0.54, 0.50, 0.36, 0.32]
    } else {
        [if is_bear { 0.24 } else { 0.34 }, 0.46, 0.50, 0.47, waist_rx * 0.48, waist_rx * 0.49, 0.50, 0.51, 0.40]
    };
    let trunk_ryu_k = [if is_bear { 0.22 } else { 0.30 }, 0.44, 0.48, 0.46, 0.43, 0.44, 0.50, 0.52, 0.42];
    let trunk_ryd_k = [if is_bear { 0.18 } else { 0.24 }, 0.40, 0.46, 0.44, waist_ry * 0.44, waist_ry * 0.46, 0.50, 0.48, 0.38];

    // The chest's depth at the girth is the drawn `chest_depth` (withers to sternum), as it stands:
    // a kind whose chest should reach its elbow says so in its number. The underline's profile
    // `vent_k`, rump (row 0) to brisket (row 8), as a fraction of that depth below the back line:
    // ESTIMATES of the engine's own, by build (a
    // cursorial tuck-up for canids and cats, a long barrel for horses and deer, a full barrel for
    // cattle, bears, pigs and elephants).
    // A dog's or a cat's chest reaches its elbow (FORM_MEND_FERA 3C and 5C-F: the floor at the
    // elbow's height): its depth is from the withers to the elbow joint, whatever its drawn number.
    let girth_depth = if is_canid || is_felid { lm.y_back_sh - lm.fore_joints[1][1] } else { d.cd };
    let vent_k: Option<[f64; 9]> = if sprawling {
        None
    } else if deep_barrel || is_bear || is_boar || lm.has_trunk {
        Some([0.42, 0.70, 0.80, 0.90, 0.97, 1.00, 1.00, 0.92, 0.70])
    } else if is_equid || is_cervid || is_bovid {
        Some([0.40, 0.64, 0.70, 0.80, 0.90, 0.98, 1.00, 0.92, 0.66])
    } else if is_canid || is_felid {
        // A dog's and a cat's chest floor lies level for the front 40% of the trunk (rows 5 to 7,
        // at the elbow), then the tuck-up rises 0.12 to 0.16 WH to the loin (rows 1 to 3): FORM_MEND_FERA
        // 3C (the floor 0.47 to 0.49, Labrador sternum 0.474 VERIFIED; the tuck-up an ESTIMATE).
        Some([0.68, 0.66, 0.65, 0.65, 0.92, 1.00, 1.00, 0.98, 0.66])
    } else {
        Some([0.44, 0.64, 0.70, 0.68, 0.80, 0.94, 1.00, 0.90, 0.68])
    };

    // Record placed dorsal midline and adjacent `az = 22.5 deg` heights for shoulder rows 6..=8.
    let cos_22_5_pow = dmath::exp_f64(dmath::ln_f64(0.923_879_532_511_286_7) * 2.0 / sq_body);
    let mut sh_top = [0.0; 3];
    let mut sh_side = [0.0; 3];
    let mut hind_belly_y = lm.y_back_hip - d.cd;
    let mut fore_belly_y = lm.y_back_sh - d.cd;
    // The chest's front row (8): its top, its bottom and its half-width, where the neck starts.
    let mut chest_front = (lm.y_back_sh, lm.y_back_sh - d.cd, 0.5 * d.cw);
    for r in 0..9 {
        let u = trunk_z_fracs[r];
        let z = lm.z_rump + u * d.bl;
        let back_y = match lm.blade_top {
            // A kind that stands by the standing rule (it has a blade): its top line is the withers
            // over the blade's top at the withers height, the back behind them level and
            // `WITHERS_RISE` lower, rising to the withers over the quarter of the trunk before them,
            // and the croup falling `CROUP_FALL` from the croup's front (row 2) to the tail's root (row 0), never
            // lower than the hip joint's cover (FORM_MEND_FERA 3C and 4C, ruling 30).
            Some(bt) => {
                let u_w = ((bt[2] - lm.z_rump) / d.bl).clamp(0.4, 1.0);
                let y_level = lm.y_back_sh - WITHERS_RISE * d.h;
                let u_l = trunk_z_fracs[2];
                if u >= u_w {
                    lm.y_back_sh
                } else if u >= u_l {
                    let s = ((u - (u_w - 0.25)) / 0.25).clamp(0.0, 1.0);
                    y_level + (lm.y_back_sh - y_level) * s * s * (3.0 - 2.0 * s)
                } else {
                    let root = (y_level - CROUP_FALL * d.h).max(d.y0 + lm.y_hip + 0.14 * d.cd);
                    root + (y_level - root) * u / u_l
                }
            }
            None => lm.y_back_hip * (1.0 - u) + lm.y_back_sh * u - if r == 0 && is_bear { 0.08 * d.cd } else { 0.0 },
        };
        // A dog's or a cat's ribs are the chest's width from row 5 forward (the barrel behind the elbows,
        // FORM_MEND_FERA 3C): its width runs from the rump's to the chest's over rows 0 to 5.
        let rx_base = if is_canid || is_felid {
            let s = (u / trunk_z_fracs[5]).clamp(0.0, 1.0);
            d.rw + (d.cw - d.rw) * s * s * (3.0 - 2.0 * s)
        } else {
            d.rw * (1.0 - u) + d.cw * u
        };
        let rx = rx_base * trunk_rx_k[r];
        let ry_up = d.cd * trunk_ryu_k[r] * dorsal_ridge;

        let mut contour = SectionContour::default();
        match r {
            1..=2 => {
                contour.haunch_swell = if is_equid {
                    0.28
                } else if is_rabbit {
                    0.26
                } else if is_felid {
                    0.24
                } else if is_bear {
                    0.20
                } else if is_bovid || lm.has_trunk {
                    0.18
                } else if is_canid || is_cervid {
                    0.15
                } else if sprawling {
                    0.12
                } else {
                    0.14
                };
                if sprawling && ridge_mane {
                    contour.dorsal_crest = 0.20;
                }
            }
            3..=5 => {
                // The flank tucks at the loin (row 3 on a runner, whose ribs fill row 5).
                let mid_k = match (cursorial, r) {
                    (true, 3) => 1.0,
                    (true, 4) => 0.55,
                    (true, _) => 0.0,
                    (false, 4) => 1.0,
                    _ => 0.65,
                };
                contour.flank_tuck = if is_canid {
                    0.28 * mid_k
                } else if is_felid || is_cervid {
                    0.24 * mid_k
                } else if is_rabbit {
                    0.18 * mid_k
                } else if is_equid {
                    0.14 * mid_k
                } else {
                    0.0
                };
                if r == 5 && (is_canid || is_equid || is_cervid) {
                    contour.ventral_keel = 0.12;
                }
                if sprawling && ridge_mane {
                    contour.dorsal_crest = 0.22;
                }
            }
            6..=7 => {
                contour.dorsal_crest = if is_bear || is_boar {
                    0.20
                } else if is_equid {
                    0.16
                } else if is_bovid || (sprawling && ridge_mane) {
                    0.14
                } else if is_canid || is_cervid || lm.has_trunk {
                    0.10
                } else if is_felid {
                    0.08
                } else {
                    0.06
                };
                contour.ventral_keel = if is_canid {
                    0.20
                } else if is_bovid || is_equid || is_cervid {
                    0.16
                } else if is_felid || is_bear || is_boar {
                    0.10
                } else {
                    0.0
                };
                contour.shoulder_flare = if is_bear || is_boar || is_bovid {
                    0.22
                } else if lm.has_trunk {
                    0.18
                } else if is_felid || is_canid || is_equid {
                    0.13
                } else {
                    0.08
                };
            }
            8 => {
                contour.dorsal_crest = if is_equid || is_bear || is_boar { 0.12 } else { 0.05 };
                contour.ventral_keel = if is_canid || is_bovid || is_equid { 0.10 } else { 0.0 };
            }
            _ => {}
        }

        // Shift `cy` so dorsal ridge crest (`cy + ry_up * (1 + dorsal_crest + 0.12 * haunch_swell)`)
        // lands right on `back_y` (exact anatomical withers height!).
        let top_mult = 1.0 + contour.dorsal_crest + 0.12 * contour.haunch_swell.max(0.0);
        let cy = back_y - ry_up * top_mult;
        let eff_dn_scale = (1.0 + contour.ventral_keel - 0.55 * contour.flank_tuck).max(0.15);
        // Upright mammals: the floor of the chest lies level with the elbow (FORM_MEND 5), and the
        // underline runs from there by the profile `vent_k` (ESTIMATE, a fraction of the girth's
        // depth below the local back line). Sprawling reptiles keep the drawn `chest_depth` rows.
        let ry_dn_base = match vent_k {
            Some(k) => ((cy - (back_y - k[r] * girth_depth)) / eff_dn_scale).max(0.015 * d.h),
            None => d.cd * trunk_ryd_k[r],
        };
        let ry_dn = (clamp_ry_dn(cy, ry_dn_base * eff_dn_scale) / eff_dn_scale).max(0.015 * d.h);
        if r == 2 {
            hind_belly_y = cy - ry_dn * eff_dn_scale;
        }
        if r == lm.fore_row {
            fore_belly_y = cy - ry_dn * eff_dn_scale;
        }
        if r == 8 {
            chest_front = (cy + ry_up * top_mult, cy - ry_dn * eff_dn_scale, rx);
        }
        if (6..=8).contains(&r) {
            sh_top[r - 6] = cy + ry_up * top_mult;
            sh_side[r - 6] = cy
                + ry_up * (cos_22_5_pow + contour.dorsal_crest * 0.788_580_5 + contour.haunch_swell.max(0.0) * 0.12 * 0.853_553_4);
        }
        let (w_arr, top_role): (&[(&str, f64)], &str) = match r {
            0..=2 => (&[("pelvis", 1.0)], "coat"),
            3 => (&[("pelvis", 0.55), ("spine", 0.45)], "coat"),
            4 => (&[("spine", 1.0)], "coat"),
            5 => (&[("spine", 0.55), ("chest", 0.45)], "coat"),
            6..=7 => (&[("chest", 1.0)], "coat"),
            _ => (&[("chest", 0.65), ("neck", 0.35)], "coat"),
        };
        bp.trunk_contoured(
            pt(d, [0.0, cy, z]),
            sc(d, rx),
            sc(d, ry_up),
            sc(d, ry_dn),
            sq_body,
            top_role,
            "underside",
            w_arr,
            "overall",
            contour,
        );
    }
    let y_mid_z = (sh_top[0] + 6.0 * sh_top[1] + sh_top[2]) / 8.0;
    let y_side_z = (sh_side[0] + 6.0 * sh_side[1] + sh_side[2]) / 8.0;
    let withers_built = round(0.75 * y_mid_z + 0.25 * y_side_z - d.y0, Unit::Metre);

    // Rows 9..10: sculpted anatomical neck rising toward skull base (lion & horse manes now come
    // from landmark-anchored `pilus` parts instead of an inflated `"claw"` neck tube!).
    let neck_rx_k = if full_mane { 1.08 } else if is_bear || is_bovid || is_boar { 1.12 } else { 1.0 };
    let neck_ryu_k = if full_mane { 1.08 } else if is_equid { 1.16 } else { 1.0 };
    let neck_ryd_k = if full_mane { 1.04 } else if is_bovid { 1.14 } else { 1.0 };
    let neck_crest = if is_equid { 0.22 } else if full_mane { 0.10 } else if is_boar { 0.16 } else { 0.0 };
    let head = head_rows(d);
    let n_cos = (1.0 - d.n_rise * d.n_rise).max(0.04).sqrt();
    for (idx, t) in [(0, 0.38), (1, 0.78)] {
        let p = lerp3(lm.neck_start, lm.head_base, t);
        if let (Some(rows), false) = (head, sprawling) {
            // A dog's, a cat's or a horse's neck runs from the chest's front row to the head's first
            // row: its topline into the withers, its underline down into the forechest, narrower
            // than the shoulders from above (a waist of 0.10 of its width between the two), its
            // crest arched (ESTIMATES: 0.05 of the neck's length for a dog or a cat, 0.10 for a
            // horse).
            let (top0, bot0, rx0) = chest_front;
            let h0 = rows[0];
            let top1 = head_surface(d, lm, &h0, 0.0)[1];
            let bot1 = head_surface(d, lm, &h0, 180.0)[1];
            let rx1 = h0.rx * d.hw;
            let arch = 4.0 * t * (1.0 - t);
            let crest = if is_equid { 0.10 } else { 0.05 } * dist3(lm.neck_start, lm.head_base);
            let top = top0 + (top1 - top0) * t + crest * arch;
            let bot = bot0 + (bot1 - bot0) * t;
            let rx = (rx0 + (rx1 - rx0) * t) * (1.0 - 0.10 * arch);
            // A kind that gives its neck's girth (`neck_girth`, a tape round its middle) holds each
            // row to it, the row toward the head to `NECK_HEAD_END` of it: the row grows across and
            // in depth about its centre, never shrinks (FORM_MEND_FERA 3D: the neck does not taper
            // below the skull's girth into a stalk). The row is cut by `z`, so its depth square to the
            // neck is `cos` of the neck's rise of it.
            let (rx, half) = {
                let half = 0.5 * (top - bot);
                let want = d.neck_girth * d.h * if idx == 0 { 1.0 } else { NECK_HEAD_END };
                let (a, b) = (rx, half * n_cos);
                let girth = std::f64::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
                let s = if want > girth && girth > 0.0 { want / girth } else { 1.0 };
                (rx * s, half * s)
            };
            let cy = 0.5 * (top + bot);
            let w_arr: &[(&str, f64)] = if idx == 0 { &[("chest", 0.25), ("neck", 0.75)] } else { &[("neck", 0.65), ("head", 0.35)] };
            bp.trunk(pt(d, [0.0, cy, p[2]]), sc(d, rx), sc(d, half), sc(d, clamp_ry_dn(cy, half)), 2.1, "coat", "underside", w_arr, "overall");
            continue;
        }
        // The neck's root is as deep as the brisket's front and nearly as wide as the chest; it
        // narrows toward the head (ESTIMATES; sprawling reptiles keep their slimmer neck).
        let (kx, ku, kd) = if sprawling {
            let k = if idx == 0 { 1.0 } else { 0.88 };
            ([0.34 * k, 0.48 * k], [0.35 * k, 0.40 * k], [0.32 * k, 0.36 * k])
        } else if idx == 0 {
            ([0.40, 0.50], [0.40, 0.42], [0.48, 0.40])
        } else {
            ([0.31, 0.46], [0.32, 0.38], [0.34, 0.36])
        };
        let rx = (kx[0] * d.cw).max(kx[1] * d.hw) * neck_rx_k;
        let ry_up = (ku[0] * d.cd).max(ku[1] * d.hw) * neck_ryu_k;
        let ry_dn = clamp_ry_dn(p[1], (kd[0] * d.cd).max(kd[1] * d.hw) * neck_ryd_k);
        let w_arr: &[(&str, f64)] = if idx == 0 {
            &[("chest", 0.25), ("neck", 0.75)]
        } else {
            &[("neck", 0.65), ("head", 0.35)]
        };
        let nc = SectionContour { dorsal_crest: neck_crest, ..SectionContour::default() };
        bp.trunk_contoured(pt(d, p), sc(d, rx), sc(d, ry_up), sc(d, ry_dn), 2.1, "coat", "underside", w_arr, "overall", nc);
    }

    // Rows 11..17 of a dog, a cat or a horse: the head's own rows (`head_rows`).
    if let Some(rows) = head {
        for (i, r) in rows.iter().enumerate() {
            let p = lerp3(lm.head_base, lm.nose_tip, r.t);
            let c = [0.0, p[1] + r.dy * d.hl, p[2]];
            let w_arr: &[(&str, f64)] = if i == 0 { &[("neck", 0.25), ("head", 0.75)] } else { &[("head", 1.0)] };
            let (group, nose) = (if i < 3 { "head" } else { "snout" }, i == 6);
            let (top_r, bot_r) = if nose { ("claw", "claw") } else { ("coat", "underside") };
            let ry_dn = clamp_ry_dn(c[1], r.dn * d.hl);
            bp.trunk(pt(d, c), sc(d, r.rx * d.hw), sc(d, r.up * d.hl), sc(d, ry_dn), r.sq, top_r, bot_r, w_arr, group);
        }
        bp.mouth("jaw", 14, 17, 5, 0.24, "claw");
        return (withers_built, hind_belly_y, fore_belly_y);
    }

    // Rows 11..13: cranium (occiput -> crown/ears -> brow/eyes).
    let skull_end = 1.0 - d.snout;
    let short_face = d.snout <= 0.32;
    let cranium_h = cranium_height(d, lm);
    let head_t_vals = [0.05 * skull_end, 0.45 * skull_end, 0.92 * skull_end];
    let head_rx_k = [0.48, 0.56, 0.49];
    let head_ryu_k = [0.94, 1.10, 0.90];
    let head_ryd_k = if is_equid { [0.96, 1.12, 0.86] } else { [0.80, 0.88, 0.76] };
    for i in 0..3 {
        let p = lerp3(lm.head_base, lm.nose_tip, head_t_vals[i]);
        let rx = d.hw * head_rx_k[i];
        let ry_up = cranium_h * head_ryu_k[i];
        let ry_dn = clamp_ry_dn(p[1], cranium_h * head_ryd_k[i]);
        let w_arr: &[(&str, f64)] = if i == 0 {
            &[("neck", 0.25), ("head", 0.75)]
        } else {
            &[("head", 1.0)]
        };
        bp.trunk(pt(d, p), sc(d, rx), sc(d, ry_up), sc(d, ry_dn), 2.15, "coat", "underside", w_arr, "head");
    }

    // Rows 14..17: tapered muzzle / snout ending at nose tip (blunt square muzzle on felids).
    let muzzle_t = [
        skull_end + 0.16 * d.snout,
        skull_end + 0.44 * d.snout,
        skull_end + 0.74 * d.snout,
        1.0,
    ];
    let muzzle_rx_k = if lm.has_trunk {
        [0.44, 0.40, 0.36, 0.34]
    } else if is_boar {
        [0.40, 0.33, 0.28, 0.26]
    } else if sprawling {
        [0.45, 0.40, 0.35, 0.27]
    } else if d.posture == "unguligrade" {
        [0.40, 0.36, 0.33, 0.30]
    } else if is_felid || short_face {
        [0.40, 0.35, 0.29, 0.22]
    } else {
        [0.36, 0.29, 0.24, 0.18]
    };
    let muzzle_ryu_k = if lm.has_trunk {
        [0.82, 0.70, 0.56, 0.44]
    } else if sprawling {
        [0.54, 0.44, 0.36, 0.28]
    } else if is_boar {
        [0.68, 0.58, 0.52, 0.48]
    } else if d.posture == "unguligrade" {
        [0.72, 0.64, 0.58, 0.48]
    } else if is_felid {
        [0.68, 0.58, 0.48, 0.36]
    } else {
        [0.62, 0.50, 0.42, 0.32]
    };
    let muzzle_ryd_k = if lm.has_trunk {
        [0.74, 0.62, 0.50, 0.40]
    } else if sprawling {
        [0.46, 0.38, 0.32, 0.24]
    } else if d.posture == "unguligrade" {
        [0.68, 0.60, 0.54, 0.44]
    } else if is_felid {
        [0.62, 0.54, 0.44, 0.34]
    } else {
        [0.56, 0.48, 0.40, 0.30]
    };
    let muzzle_sq = if is_felid { 2.35 } else { 2.2 };
    for i in 0..4 {
        let p = lerp3(lm.head_base, lm.nose_tip, muzzle_t[i]);
        let rx = d.hw * muzzle_rx_k[i];
        let ry_up = cranium_h * muzzle_ryu_k[i];
        let ry_dn = clamp_ry_dn(p[1], cranium_h * muzzle_ryd_k[i]);
        let nose_dark = i == 3 && !lm.has_trunk && !is_boar;
        let top_r = if nose_dark { "claw" } else { "coat" };
        let bot_r = if nose_dark { "claw" } else { "underside" };
        bp.trunk(pt(d, p), sc(d, rx), sc(d, ry_up), sc(d, ry_dn), muzzle_sq, top_r, bot_r, &[("head", 1.0)], "snout");
    }

    // Openable mouth crease on snout rows 14..17 (omitted when elephant trunk continues row 17).
    if !lm.has_trunk {
        bp.mouth("jaw", 14, 17, 5, 0.24, "claw");
    }
    (withers_built, hind_belly_y, fore_belly_y)
}

/// Builds mirrored fore and hind legs with exact ground contact (`y = y0` → `0.000 m`).
fn add_legs(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks, hind_belly_y: f64, fore_belly_y: f64) {
    let unguli = d.posture == "unguligrade";
    let sprawling = d.posture == "sprawling";
    let is_elephant = d.posture == "plantigrade" && lm.has_trunk;

    let build_leg = |name: &str,
                     row_start: usize,
                     trunk_bone: &str,
                     b_up: &str,
                     b_lo: &str,
                     b_paw: &str,
                     j: [[f64; 3]; 4],
                     paw_r: f64,
                     belly_y: f64| {
        if !sprawling && !is_elephant {
            // With a lowest joint the rings below the wrist or hock follow the metapodial, then the
            // digits (a toe-walker's toes, a hoofed kind's pastern and hoof).
            let low = if name.starts_with("front") { lm.fore_low } else { lm.hind_low };
            let meta = if name.starts_with("front") { "front_meta_l" } else { "hind_meta_l" };
            let (b3, fet) = match low {
                Some(f) => (meta, Some((f, b_paw))),
                None => (b_paw, None),
            };
            return upright_leg(d, lm, name, row_start, trunk_bone, [b_up, b_lo, b3], j, fet, belly_y);
        }
        let col_start = if sprawling { 3 } else { 4 };
        let mut br = BranchBuilder::patch(name, true, row_start, col_start, 2, 3, "leg", "coat");
        let r0 = if is_elephant { 0.62 * d.lg } else if unguli { 0.58 * d.lg } else { 0.64 * d.lg };
        let r1 = if is_elephant { 0.56 * d.lg } else if unguli { 0.39 * d.lg } else { 0.46 * d.lg };
        let r2 = if is_elephant { 0.52 * d.lg } else if unguli { 0.26 * d.lg } else { 0.35 * d.lg };

        // Start the extruded leg sleeve cleanly at or below the trunk patch's lower belly rim so
        // it never folds upward inside the chest/pelvis (eliminating concave inverted-sock pockets
        // around `front_upper` / `hind_upper` when shoulder/elbow sits inside the ribcage).
        let y_exit = belly_y - 0.012 * d.h;
        if sprawling || j[1][1] < y_exit {
            let s0_raw = lerp3(j[0], j[1], 0.32);
            let s0 = if !sprawling && s0_raw[1] > y_exit {
                let y_t = y_exit.max(j[1][1] + 0.15 * (j[0][1] - j[1][1]).max(0.01 * d.h));
                sample_at_y(j[0], j[1], y_t)
            } else {
                s0_raw
            };
            br.station(pt(d, s0), sc(d, r0), sc(d, r0 * 0.92), Some("coat"), &[(trunk_bone, 0.25), (b_up, 0.75)]);
            // Mid joint (elbow / stifle).
            br.station(pt(d, j[1]), sc(d, r1), sc(d, r1 * 0.94), Some("coat"), &[(b_up, 0.50), (b_lo, 0.50)]);
            // Lower shaft midpoint.
            let s2 = lerp3(j[1], j[2], 0.55);
            br.station(pt(d, s2), sc(d, r2 * 1.06), sc(d, r2), Some("coat"), &[(b_lo, 1.0)]);
        } else {
            // Elbow/stifle sits inside the deep chest/haunch mass (e.g. cursorial ungulates):
            // emerge monotonically downward along `j[1] -> j[2]` below `y_exit`.
            let y_top = y_exit.max(j[2][1] + 0.35 * (j[1][1] - j[2][1]).max(0.01 * d.h));
            let s0 = sample_at_y(j[1], j[2], y_top);
            let s2 = lerp3(s0, j[2], 0.52);
            br.station(pt(d, s0), sc(d, r0 * 0.92), sc(d, r0 * 0.88), Some("coat"), &[(trunk_bone, 0.20), (b_up, 0.45), (b_lo, 0.35)]);
            br.station(pt(d, s2), sc(d, r2 * 1.12), sc(d, r2 * 1.06), Some("coat"), &[(b_lo, 1.0)]);
        }
        // Carpus / hock / ankle: bound vertical radius by ankle ground clearance so low plantigrade
        // ankles (e.g. bear with short C1 metatarsal) never dip below the flat paw sole at `y = y0`.
        let ankle_clear = (j[2][1] - d.y0).max(paw_r);
        let r_ank_v = if lm.has_digits { (r2 * 0.88).min(0.68 * ankle_clear) } else { r2 * 0.88 };
        let r_ank_u = if lm.has_digits { (r2 * 0.92).min(1.25 * r_ank_v) } else { r2 * 0.92 };
        br.station(pt(d, j[2]), sc(d, r_ank_u), sc(d, r_ank_v), Some("coat"), &[(b_lo, 0.50), (b_paw, 0.50)]);

        if !lm.has_digits {
            // Solid flat-bottomed hoof (unguligrade) or columnar elephant foot: the last two
            // stations descend strictly vertically to exact `y = y0`, so the 4 flat bottom quads
            // sit at exact `y = 0.0000 m` after Catmull-Clark subdivision.
            if is_elephant {
                let (cx, cz) = (j[2][0], j[2][2]);
                let hoof_h = 0.045 * lm.y_sh;
                br.station(pt(d, [cx, d.y0 + hoof_h, cz]), sc(d, paw_r * 0.97), sc(d, paw_r * 0.97), Some("coat"), &[(b_paw, 1.0)]);
                br.station(pt(d, [cx, d.y0, cz]), sc(d, paw_r), sc(d, paw_r), Some("coat"), &[(b_paw, 1.0)]);
            } else {
                let mid_cannon = lerp3(j[2], j[3], 0.55);
                let shaft_r = paw_r * 0.78;
                let hoof_h = (0.075 * lm.y_sh).min(0.45 * (j[2][1] - d.y0));
                br.station(pt(d, mid_cannon), sc(d, shaft_r), sc(d, shaft_r), Some("coat"), &[(b_paw, 1.0)]);
                br.station(
                    pt(d, [j[3][0], d.y0 + hoof_h, j[3][2]]),
                    sc(d, paw_r * 0.95),
                    sc(d, paw_r * 0.95),
                    Some("claw"),
                    &[(b_paw, 1.0)],
                );
                br.station(pt(d, [j[3][0], d.y0, j[3][2]]), sc(d, paw_r), sc(d, paw_r), Some("claw"), &[(b_paw, 1.0)]);
            }
        } else {
            // Pawed foot with 4 forward digits: strictly horizontal paw pad (`sin_tilt = 1.0`)
            // with slightly raised toes (`+0.04 Y`) so the Catmull-Clark sole is ALWAYS the unique
            // lowest point and stays within `< 0.8 mm` of `y = 0` across every species and seed.
            let k_pad = match d.posture {
                "sprawling" => 0.945,
                "plantigrade" => 0.930,
                _ => 0.924,
            };
            let y_pad = d.y0 + k_pad * paw_r;
            let heel_z = (j[3][2] - 1.35 * paw_r).max(j[2][2] + 0.05 * paw_r);
            let toe_z = j[3][2] + 0.35 * paw_r;
            br.station(
                pt(d, [j[3][0], y_pad, heel_z]),
                sc(d, paw_r * 0.96),
                sc(d, paw_r * 0.96),
                Some("coat"),
                &[(b_paw, 1.0)],
            );
            br.station(
                pt(d, [j[3][0], y_pad, toe_z]),
                sc(d, paw_r),
                sc(d, paw_r),
                Some("coat"),
                &[(b_paw, 1.0)],
            );
            let toe_len = if sprawling { 1.75 * paw_r } else { 1.30 * paw_r };
            let toe_rad = 0.36 * paw_r;
            let spread = if sprawling { 0.30 } else { 0.16 };
            br.digits(
                sc(d, toe_len),
                sc(d, toe_rad),
                spread,
                [0.0, 0.04, 1.0],
                Some("claw"),
                &[(b_paw, 1.0)],
            );
        }
        br
    };

    let hind = build_leg("hind_leg_l", 1, "pelvis", "hind_upper_l", "hind_lower_l", "hind_paw_l", lm.hind_joints, lm.paw_r_hind, hind_belly_y);
    if !sprawling && !is_elephant {
        add_limb_masses(bp, d, lm);
    }
    // A fore leg hung from a shoulder blade leaves the trunk on the blade's weight, not the chest's.
    let fore_top = if lm.blade_top.is_some() { "front_blade_l" } else { "chest" };
    let fore = build_leg("front_leg_l", lm.fore_row, fore_top, "front_upper_l", "front_lower_l", "front_paw_l", lm.fore_joints, lm.paw_r_fore, fore_belly_y);
    bp.branch(hind);
    bp.branch(fore);
}

/// The point where the segment `a -> b` crosses the height `y` (clamped to the segment).
fn sample_at_y(a: [f64; 3], b: [f64; 3], y: f64) -> [f64; 3] {
    let dy = a[1] - b[1];
    if dy.abs() < 1e-6 {
        lerp3(a, b, 0.5)
    } else {
        lerp3(a, b, ((a[1] - y) / dy).clamp(0.0, 1.0))
    }
}

/// How thick an upright limb is above the wrist and hock (`ku`) and below them (`kl`), against a
/// dog's (ESTIMATE): a bear's heavy all the way down, a cat's thick all the way down, a hoofed
/// runner's a great mass above and thin bone and tendon below.
fn limb_build(d: &Dim) -> (f64, f64) {
    let felid = head_kind(d) == Some(HeadKind::Felid);
    match d.posture {
        "plantigrade" => (1.18, 1.18),
        "unguligrade" => (1.30, 0.92),
        _ if felid => (1.15, 1.15),
        _ => (1.0, 1.0),
    }
}

/// The half-width of an upright limb's paw (ESTIMATE): a dog's paw about 0.08 of the withers height
/// wide, a cat's broader, a bear's broader still; never narrower than the lower leg; the hind paw a
/// little smaller. A hoof's half-width is `0.36` of the lower leg's girth. The death clip's lie reads
/// it, so a fallen animal's paws rest on the ground and not in it.
fn paw_half_width(d: &Dim, fore: bool) -> f64 {
    let felid = head_kind(d) == Some(HeadKind::Felid);
    if d.posture == "unguligrade" {
        return 0.36 * d.lg * limb_build(d).1;
    }
    (if d.posture == "plantigrade" {
        (0.36 * d.lg).max(0.065 * d.h)
    } else if felid {
        (0.050 * d.h).max(0.40 * d.lg)
    } else {
        (0.040 * d.h).max(0.34 * d.lg)
    }) * if fore { 1.0 } else { 0.92 }
}

/// One upright limb (digitigrade, unguligrade, or a plantigrade mammal other than the elephant):
/// rings in the body's cranial frame (`ru_front` toward the head, `ru_back` toward the tail, `rv`
/// lateral), so each joint has its own shape: the elbow's point and the hock's point stand behind,
/// the stifle in front, the forearm and the gaskin swell high and thin toward the wrist and the
/// hock. The paw or hoof is sized here, not by `Landmarks::paw_r_*` (which the clips' foot margin
/// reads). Every radius is a multiple of `leg_girth` and an ESTIMATE of the engine's own, read
/// from the clay views (FORM_MEND 5); no number below is measured.
#[allow(clippy::too_many_arguments)]
fn upright_leg(
    d: &Dim,
    lm: &Landmarks,
    name: &str,
    row_start: usize,
    trunk_bone: &str,
    b: [&str; 3],
    j: [[f64; 3]; 4],
    fet: Option<([f64; 3], &str)>,
    belly_y: f64,
) -> BranchBuilder {
    let [b_up, b_lo, b_paw] = b;
    let fore = name.starts_with("front");
    let unguli = d.posture == "unguligrade";
    let planti = d.posture == "plantigrade";
    let (ku, kl) = limb_build(d);
    let lg = d.lg * kl;
    let scale = std::cell::Cell::new(d.lg * ku);
    let mut br = BranchBuilder::patch(name, true, row_start, 4, 2, 3, "leg", "coat");
    br.cranial_frame();
    // A ring with front, back and lateral half-radii given in `leg_girth`.
    // A ring standing so low (a bear's or a rat's wrist and hock on short metapodials) that its
    // largest radius would reach within a fifth of its height of the ground is made smaller.
    let ring = |br: &mut BranchBuilder, c: [f64; 3], f: f64, bk: f64, l: f64, role: &str, w: &[(&str, f64)]| {
        let s = scale.get().min(0.80 * (c[1] - d.y0).max(0.0) / f.max(bk).max(l));
        let (f, bk, l) = (f * s, bk * s, l * s);
        br.station_shaped(pt(d, c), sc(d, f.max(bk)), sc(d, l), Some(sc(d, f)), Some(sc(d, bk)), [0.0, 0.0], Some(role), w);
    };

    // The limb leaves the trunk below the belly's rim; a joint above it is inside the trunk and
    // its form is the masses' (`add_limb_masses`).
    let y_exit = belly_y - 0.012 * d.h;
    if y_exit - j[1][1] >= 0.04 * d.h {
        let s0 = sample_at_y(j[0], j[1], y_exit);
        if fore {
            ring(&mut br, s0, 0.55, 0.80, 0.36, "coat", &[(trunk_bone, 0.25), (b_up, 0.75)]);
        } else {
            // The thigh: deep from front to back, its back no further behind than the rump.
            let back = ((s0[2] - lm.z_rump - 0.03 * d.h) / (d.lg * ku)).clamp(0.5, 1.2);
            ring(&mut br, s0, 0.90, back, 0.48, "coat", &[(trunk_bone, 0.25), (b_up, 0.75)]);
        }
    } else if fore && lm.fore_low.is_some() && d.posture == "digitigrade" {
        // A toe-walker whose chest reaches its elbow: the leg's opening is the chest's lower side,
        // and the upper arm is the leg's own first ring there, on the humerus `UPPER_ARM_RISE`
        // above the under line, its outer face `UPPER_ARM_PROUD` out of the chest's side
        // (FORM_MEND_FERA 3B: from the front at least 0.11 WH wide, width over depth at least
        // 0.55). Radii in the withers height. The ring stays low: a first ring above the opening's
        // middle loses the leg's frame (`limb_t0` must point down) and the rings roll down to the
        // paw, whose sole then dips under the ground.
        let s = sample_at_y(j[0], j[1], y_exit + UPPER_ARM_RISE * d.h);
        let half_w = 0.5 * UPPER_ARM_WIDTH * d.h;
        let lat = (0.5 * d.cw + UPPER_ARM_PROUD * d.h - s[0]).max(half_w);
        let u = d.lg * ku;
        ring(&mut br, s, UPPER_ARM_FRONT * d.h / u, UPPER_ARM_BACK * d.h / u, lat / u, "coat", &[(trunk_bone, 0.25), (b_up, 0.75)]);
    }
    if fore {
        // Elbow: the olecranon's point stands behind the joint.
        ring(&mut br, j[1], 0.36, 0.95, 0.34, "coat", &[(b_up, 0.5), (b_lo, 0.5)]);
        // Forearm: full below the elbow, thin above the wrist.
        ring(&mut br, lerp3(j[1], j[2], 0.18), 0.44, 0.36, 0.31, "coat", &[(b_lo, 1.0)]);
        ring(&mut br, lerp3(j[1], j[2], 0.72), 0.25, 0.22, 0.25, "coat", &[(b_lo, 1.0)]);
        // Wrist (knee on a hoofed limb): the accessory carpal stands behind.
        scale.set(lg);
        ring(&mut br, j[2], 0.24, 0.30, 0.28, "coat", &[(b_lo, 0.5), (b_paw, 0.5)]);
    } else {
        // Stifle: the kneecap stands in front.
        ring(&mut br, j[1], 0.55, 0.45, 0.40, "coat", &[(b_up, 0.5), (b_lo, 0.5)]);
        // Gaskin: the calf's muscle behind the tibia, thinning to the hock's tendon.
        ring(&mut br, lerp3(j[1], j[2], 0.25), 0.34, 0.70, 0.34, "coat", &[(b_lo, 1.0)]);
        ring(&mut br, lerp3(j[1], j[2], 0.66), 0.18, 0.26, 0.21, "coat", &[(b_lo, 1.0)]);
        // Hock: the calcaneus' point stands behind, just above the joint.
        ring(&mut br, lerp3(j[1], j[2], 0.90), 0.18, 0.46, 0.22, "coat", &[(b_lo, 1.0)]);
        scale.set(lg);
        ring(&mut br, j[2], 0.22, 0.30, 0.26, "coat", &[(b_lo, 0.5), (b_paw, 0.5)]);
    }

    if unguli {
        // Cannon, fetlock, pastern and a hoof whose wall slopes forward from the coronet; the last
        // two rings stand one above the other so the sole is flat at the ground. With a fetlock
        // joint (`fet`: its centre and the pastern-and-hoof bone) the cannon's rings follow `b_paw`
        // (the cannon), the fetlock's ring both bones, and the pastern's and the hoof's the second.
        let hr = 0.36 * lg;
        let y_knee = j[2][1] - d.y0;
        let hoof_h = (0.075 * lm.y_sh).min(0.45 * y_knee);
        let (fet, b_hoof) = match fet {
            Some((f, hb)) => (f, hb),
            None => (sample_at_y(j[2], j[3], d.y0 + 0.45 * y_knee), b_paw),
        };
        ring(&mut br, lerp3(j[2], fet, 0.40), 0.17, 0.25, 0.17, "coat", &[(b_paw, 1.0)]);
        ring(&mut br, fet, 0.24, 0.32, 0.24, "coat", &[(b_paw, 0.5), (b_hoof, 0.5)]);
        let pas = sample_at_y(fet, j[3], d.y0 + hoof_h + 0.40 * (fet[1] - d.y0 - hoof_h));
        ring(&mut br, [pas[0], pas[1], pas[2] + 0.12 * hr], 0.19, 0.20, 0.19, "coat", &[(b_hoof, 1.0)]);
        let (fx, fz) = (j[3][0], j[3][2]);
        br.station_shaped(
            pt(d, [fx, d.y0 + hoof_h, fz - 0.16 * hr]),
            sc(d, 0.86 * hr),
            sc(d, 0.84 * hr),
            Some(sc(d, 0.80 * hr)),
            Some(sc(d, 0.86 * hr)),
            [0.0, 0.0],
            Some("claw"),
            &[(b_hoof, 1.0)],
        );
        br.station_shaped(
            pt(d, [fx, d.y0 + 0.10 * hoof_h, fz]),
            sc(d, 1.08 * hr),
            sc(d, hr),
            Some(sc(d, 1.08 * hr)),
            Some(sc(d, 0.90 * hr)),
            [0.0, 0.0],
            Some("claw"),
            &[(b_hoof, 1.0)],
        );
        br.station_shaped(
            pt(d, [fx, d.y0, fz]),
            sc(d, 1.0 * hr),
            sc(d, 0.92 * hr),
            Some(sc(d, 1.0 * hr)),
            Some(sc(d, 0.84 * hr)),
            [0.0, 0.0],
            Some("claw"),
            &[(b_hoof, 1.0)],
        );
        return br;
    }

    // A paw: the metacarpus (metatarsus), then a pad as wide as the paw and flat underneath, and
    // four toes forward of the leg. Half-width `pw` (ESTIMATE): a dog's paw about 0.08 of the withers
    // height wide, 0.10 long and 0.05 high; a cat's broader, a bear's broader still; never
    // narrower than the lower leg. The hind paw a little smaller. The pad's rings reach 0.07 `pw`
    // below the ground (at most `0.006 * overall`, inside the body plan's `0.007` that it presses
    // flat): subdivision lifts the sole by up to about 0.06 `pw`, by kind, and the body plan stands
    // what is left below the ground on it (`planum_data`, a limb in the cranial frame).
    //
    // A toe-walker (`fet`: the leg's lowest joint and the digits' bone, the lead's ruling 15) has
    // its metapodial's ring on the metapodial, the pad's back under that joint on both bones, and
    // the pad's front and the toes on the digits, the toes ending at the toe's tip. Without one
    // the paw bone carries it all and the toes stand ahead of its end.
    let pw = paw_half_width(d, fore);
    let (low, b_dig) = match fet {
        Some((f, bd)) => (Some(f), bd),
        None => (None, b_paw),
    };
    if !planti {
        let c = lerp3(j[2], low.unwrap_or(j[3]), if low.is_some() { 0.45 } else { 0.42 });
        ring(&mut br, c, if fore { 0.20 } else { 0.17 }, if fore { 0.23 } else { 0.22 }, 0.24, "coat", &[(b_paw, 1.0)]);
    }
    let (sole_dn, top_up) = (0.45 * pw, 0.80 * pw);
    let y_pad = d.y0 + sole_dn - (0.15 * sole_dn).min(0.006 * d.ov);
    let (heel_z, toe_z, heel_w) = match low {
        Some(f) => ((f[2] - 0.45 * pw).max(j[2][2] + 0.05 * pw), j[3][2] - 0.55 * pw, [(b_paw, 0.5), (b_dig, 0.5)]),
        None => ((j[3][2] - 0.45 * pw).max(j[2][2] + 0.05 * pw), j[3][2] + 0.45 * pw, [(b_paw, 1.0), (b_dig, 0.0)]),
    };
    let heel_w: &[(&str, f64)] = if low.is_some() { &heel_w } else { &heel_w[..1] };
    br.station_shaped(
        pt(d, [j[3][0], y_pad, heel_z]),
        sc(d, top_up),
        sc(d, 0.85 * pw),
        Some(sc(d, top_up)),
        Some(sc(d, sole_dn)),
        [0.0, 0.0],
        Some("coat"),
        heel_w,
    );
    br.station_shaped(
        pt(d, [j[3][0], y_pad, toe_z]),
        sc(d, 0.62 * pw),
        sc(d, pw),
        Some(sc(d, 0.62 * pw)),
        Some(sc(d, sole_dn)),
        [0.0, 0.0],
        Some("coat"),
        &[(b_dig, 1.0)],
    );
    br.digits(sc(d, 0.65 * pw), sc(d, 0.32 * pw), 0.20, [0.0, 0.20, 1.0], Some("claw"), &[(b_dig, 1.0)]);
    br
}

/// The soft masses of the upright limbs, lying on the trunk and on the top of each leg: the
/// shoulder blade with its muscles on the side of the chest, the upper arm reaching down to the
/// elbow, and the thigh running up into the croup. Sizes are ESTIMATES of the engine's own.
fn add_limb_masses(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let fj = lm.fore_joints;
    let hj = lm.hind_joints;
    let l_u = dist3(fj[0], fj[1]);
    let l_f = dist3(hj[0], hj[1]);
    let unit3 = |v: [f64; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
        [v[0] / n, v[1] / n, v[2] / n]
    };
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];

    // Shoulder blade: from the shoulder joint up and back toward the withers. On a kind with a
    // blade bone the mass lies along it and moves with it; otherwise along the engine's own line.
    let s_dir = unit3([0.0, 0.78, -0.62]);
    let l_s = 0.95 * l_u;
    let (top, s_bone) = match lm.blade_top {
        Some(t) => ([fj[0][0], t[1], t[2]], "front_blade_l"),
        None => {
            let mut top = [fj[0][0], fj[0][1] + l_s * s_dir[1], fj[0][2] + l_s * s_dir[2]];
            top[1] = top[1].min(lm.y_back_sh - 0.05 * d.h);
            (top, "front_upper_l")
        }
    };
    let sc_c = lerp3(fj[0], top, 0.45);
    // Its outer face stands a little proud of the shoulders' rows (half-width about 0.41 `cw`).
    let sc_c = [0.26 * d.cw, sc_c[1], sc_c[2]];
    let l_s = dist3(fj[0], top);
    bp.mass(
        "shoulder_l",
        pt(d, sc_c),
        sub(top, fj[0]),
        [sc(d, 0.66 * l_s), sc(d, 0.40 * l_s), sc(d, 0.20 * d.cw + 0.12 * d.lg)],
        0.35,
        0.35,
        &["trunk", "front_leg_l"],
        &[(s_bone, 1.0)],
        "overall",
    );
    // The upper arm is the leg's own top: its rim on rows `fore_row`..+2 runs from the forechest back to
    // the elbow, whose point stands behind it. A mass there creased the skin behind the elbow.
    // Thigh: along the femur and behind it, up into the croup.
    let th = lerp3(hj[0], hj[1], 0.40);
    // Deep from front to back and flat from the side: the two thighs and the gap between them
    // fill the hips' width, so the mass stands only a little proud of the hips' rows.
    // Its back (the breech) runs down from the rump's end, never behind it.
    // A toe-walker's thigh is a rounded mass, not a blade: `THIGH_ACROSS` and `THIGH_LATERAL`.
    let toe_walker = lm.fore_low.is_some() && d.posture == "digitigrade";
    let (across_k, lateral) = if toe_walker { (THIGH_ACROSS, THIGH_LATERAL * d.h) } else { (0.46, 0.34 * d.lg) };
    let across = across_k * l_f;
    let th = [hj[0][0].max(hj[1][0]) - 0.05 * d.lg, th[1], (th[2] - 0.24 * l_f).max(lm.z_rump + 0.02 * d.h + across)];
    bp.mass(
        "thigh_l",
        pt(d, th),
        sub(hj[1], hj[0]),
        [sc(d, 0.64 * l_f), sc(d, across), sc(d, lateral)],
        0.35,
        0.5,
        &["trunk", "hind_leg_l"],
        &[("hind_upper_l", 1.0)],
        "overall",
    );
}

/// Tail attached continuously to the back end of the trunk (`row 0`).
fn add_tail(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let (mid, tip) = tail_bone_endpoints(d, lm);
    let root = [0.0, lm.y_back_hip - 0.32 * d.cd, lm.z_rump];
    let mut br = BranchBuilder::end("tail", false, "tail", "coat");

    let bushy = d.tg / d.h >= 0.16 && d.posture != "sprawling";
    let tufted = d.headgear == "horns" || d.headgear == "trunk_tusks" || d.mane == "full";
    let white_bob = d.tail_carriage == "bob";
    let r_base = 0.50 * d.tg;
    // A dog's hanging brush (`tail_bone_endpoints`) reaches lower than the other tails.
    let brush = head_kind(d) == Some(HeadKind::Canid) && d.tail_carriage == "low";
    let floor_y = d.y0 + if d.posture == "sprawling" { 0.12 * d.h } else if brush { 0.10 * d.h } else { 0.30 * d.h };

    type TailRing<'a> = (f64, f64, f64, &'a str, &'a [(&'a str, f64)]);
    let w_tail: [&[(&str, f64)]; 5] = [
        &[("pelvis", 0.35), ("tail_base", 0.65)],
        &[("tail_base", 1.0)],
        &[("tail_base", 0.45), ("tail_tip", 0.55)],
        &[("tail_tip", 1.0)],
        &[("tail_tip", 1.0)],
    ];
    // A brush is thick for most of its length and ends round; a horse's dock is thick at the root
    // and thins fast (its hair is the plume's); ESTIMATES of the engine's own, in `tail_girth`.
    let own: Option<[(f64, f64); 5]> = if brush {
        Some([(0.18, 0.80), (0.42, 1.12), (0.66, 1.22), (0.86, 1.10), (1.00, 0.55)])
    } else if head_kind(d) == Some(HeadKind::Equid) {
        Some([(0.10, 1.00), (0.30, 0.62), (0.55, 0.32), (0.80, 0.24), (1.00, 0.15)])
    } else {
        None
    };
    if let Some(own) = own {
        for (i, (u, k)) in own.into_iter().enumerate() {
            let p = if u <= 0.5 { lerp3(root, mid, u * 2.0) } else { lerp3(mid, tip, (u - 0.5) * 2.0) };
            let r = (r_base * k).max(0.004 * d.ov);
            br.station(pt(d, [0.0, p[1].max(floor_y + r), p[2]]), sc(d, r), sc(d, r), Some("coat"), w_tail[i]);
        }
        bp.branch(br);
        return;
    }
    let stations: [TailRing<'_>; 5] = [
        (0.18, 0.92, 0.92, "coat", &[("pelvis", 0.35), ("tail_base", 0.65)]),
        (0.42, if bushy { 1.18 } else { 0.78 }, if bushy { 1.22 } else { 0.78 }, "coat", &[("tail_base", 1.0)]),
        (0.66, if bushy { 1.10 } else { 0.56 }, if bushy { 1.15 } else { 0.56 }, if white_bob { "underside" } else { "coat" }, &[("tail_base", 0.45), ("tail_tip", 0.55)]),
        (0.86, if tufted { 0.72 } else if bushy { 0.75 } else { 0.34 }, if tufted { 0.76 } else if bushy { 0.78 } else { 0.34 }, if tufted { "claw" } else if white_bob { "underside" } else { "coat" }, &[("tail_tip", 1.0)]),
        (1.00, 0.18, 0.18, if tufted { "claw" } else if white_bob { "underside" } else { "coat" }, &[("tail_tip", 1.0)]),
    ];
    for (u, ku, kv, role, w_arr) in stations {
        let p = if u <= 0.5 {
            lerp3(root, mid, u * 2.0)
        } else {
            lerp3(mid, tip, (u - 0.5) * 2.0)
        };
        let ru = (r_base * ku).max(0.004 * d.ov);
        let rv = (r_base * kv).max(0.004 * d.ov);
        let safe_p = [0.0, p[1].max(floor_y + rv), p[2]];
        br.station(pt(d, safe_p), sc(d, ru), sc(d, rv), Some(role), w_arr);
    }
    bp.branch(br);
}

/// Non-overlapping cranial branches: ears (`row 11 col 1`), horns/antlers (`row 12 col 1`),
/// tusks (`row 13 col 4`), and elephant front-end trunk (`end front = true`).
fn add_ears_and_headgear(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let skull_end = 1.0 - d.snout;
    let ear_anchor = lerp3(lm.head_base, lm.nose_tip, 0.36 * skull_end);
    let cranium_h = cranium_height(d, lm);

    // 1. Ears (`row 11, col 1, 1x1`). A dog's, a cat's or a horse's pointed or rounded ear stands on
    // the skull's back corner, between its first two rows: in the cranial frame `ru` is its half
    // depth from front to back and `rv` its half-width across, so it is a broad, thin blade, thick at
    // its base, turned forward (ESTIMATES, in `ear_length`).
    let rows = head_rows(d);
    if let (Some(rows), "pointed" | "rounded") = (rows, d.ear_style) {
        let mid = HeadRow {
            t: 0.5 * (rows[0].t + rows[1].t),
            dy: 0.5 * (rows[0].dy + rows[1].dy),
            rx: 0.5 * (rows[0].rx + rows[1].rx),
            up: 0.5 * (rows[0].up + rows[1].up),
            dn: 0.5 * (rows[0].dn + rows[1].dn),
            sq: 0.5 * (rows[0].sq + rows[1].sq),
        };
        let b = head_surface(d, lm, &mid, 40.0);
        let mut ear = BranchBuilder::patch("ear_l", true, 11, 1, 1, 1, "ear", "coat");
        ear.cranial_frame();
        let w_hd = &[("head", 1.0)];
        // (out, up, forward, ru, rv, role) by station.
        let st: [(f64, f64, f64, f64, f64, &str); 3] = if d.ear_style == "pointed" {
            [(0.08, 0.22, 0.0, 0.13, 0.30, "coat"), (0.15, 0.60, 0.02, 0.08, 0.19, "coat"), (0.21, 1.0, 0.03, 0.035, 0.045, "claw")]
        } else {
            [(0.07, 0.18, 0.0, 0.14, 0.34, "coat"), (0.12, 0.50, 0.0, 0.10, 0.32, "coat"), (0.15, 0.80, 0.0, 0.07, 0.18, "claw")]
        };
        for (o, u, f, ru, rv, role) in st {
            ear.station(pt(d, [b[0] + o * d.el, b[1] + u * d.el, b[2] + f * d.el]), sc(d, ru * d.el), sc(d, rv * d.el), Some(role), w_hd);
        }
        bp.branch(ear);
    } else if d.ear_style != "none" {
        let mut ear = BranchBuilder::patch("ear_l", true, 11, 1, 1, 1, "ear", "coat");
        let w_hd = &[("head", 1.0)];
        let bx = 0.42 * d.hw;
        let by = ear_anchor[1] + 0.72 * cranium_h;
        let bz = ear_anchor[2];
        match d.ear_style {
            "pointed" => {
                ear.station(pt(d, [bx + 0.14 * d.el, by + 0.32 * d.el, bz + 0.04 * d.el]), sc(d, 0.24 * d.el), sc(d, 0.14 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.24 * d.el, by + 0.72 * d.el, bz + 0.08 * d.el]), sc(d, 0.15 * d.el), sc(d, 0.09 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.30 * d.el, by + 1.05 * d.el, bz + 0.10 * d.el]), sc(d, 0.05 * d.el), sc(d, 0.04 * d.el), Some("claw"), w_hd);
            }
            "rounded" => {
                ear.station(pt(d, [bx + 0.22 * d.el, by + 0.26 * d.el, bz]), sc(d, 0.36 * d.el), sc(d, 0.18 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.34 * d.el, by + 0.62 * d.el, bz]), sc(d, 0.30 * d.el), sc(d, 0.14 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.36 * d.el, by + 0.85 * d.el, bz]), sc(d, 0.16 * d.el), sc(d, 0.09 * d.el), Some("claw"), w_hd);
            }
            "floppy" => {
                ear.station(pt(d, [bx + 0.28 * d.el, by + 0.05 * d.el, bz + 0.05 * d.el]), sc(d, 0.24 * d.el), sc(d, 0.12 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.42 * d.el, by - 0.42 * d.el, bz + 0.10 * d.el]), sc(d, 0.26 * d.el), sc(d, 0.10 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.38 * d.el, by - 0.86 * d.el, bz + 0.14 * d.el]), sc(d, 0.16 * d.el), sc(d, 0.07 * d.el), Some("coat"), w_hd);
            }
            "long" => {
                // Tall upright-swept lagomorph ears.
                ear.station(pt(d, [bx + 0.10 * d.el, by + 0.30 * d.el, bz - 0.06 * d.el]), sc(d, 0.14 * d.el), sc(d, 0.08 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.18 * d.el, by + 0.68 * d.el, bz - 0.18 * d.el]), sc(d, 0.13 * d.el), sc(d, 0.06 * d.el), Some("underside"), w_hd);
                ear.station(pt(d, [bx + 0.22 * d.el, by + 1.02 * d.el, bz - 0.26 * d.el]), sc(d, 0.06 * d.el), sc(d, 0.04 * d.el), Some("coat"), w_hd);
            }
            "broad" => {
                // Tall broad fan-like African elephant ears flaring outward and hanging alongside the shoulders.
                let ey = ear_anchor[1] + 0.06 * cranium_h;
                ear.station(pt(d, [bx + 0.28 * d.el, ey + 0.04 * d.el, bz - 0.14 * d.el]), sc(d, 0.10 * d.el), sc(d, 0.46 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.58 * d.el, ey - 0.14 * d.el, bz - 0.34 * d.el]), sc(d, 0.08 * d.el), sc(d, 0.56 * d.el), Some("coat"), w_hd);
                ear.station(pt(d, [bx + 0.76 * d.el, ey - 0.34 * d.el, bz - 0.48 * d.el]), sc(d, 0.05 * d.el), sc(d, 0.34 * d.el), Some("coat"), w_hd);
            }
            _ => {}
        }
        bp.branch(ear);
    }

    // 2. Horns or antlers (`row 12, col 1, 1x1`).
    let horn_anchor = lerp3(lm.head_base, lm.nose_tip, 0.60 * skull_end);
    let hx = 0.32 * d.hw;
    let hy = horn_anchor[1] + 0.85 * cranium_h;
    let hz = horn_anchor[2];
    let w_hd = &[("head", 1.0)];
    match d.headgear {
        "horns" => {
            let mut hbr = BranchBuilder::patch("horn_l", true, 12, 1, 1, 1, "head", "claw");
            hbr.station(pt(d, [hx + 0.35 * d.fl, hy + 0.12 * d.fl, hz + 0.04 * d.fl]), sc(d, 0.11 * d.fl), sc(d, 0.11 * d.fl), Some("claw"), w_hd);
            hbr.station(pt(d, [hx + 0.72 * d.fl, hy + 0.36 * d.fl, hz + 0.18 * d.fl]), sc(d, 0.08 * d.fl), sc(d, 0.08 * d.fl), Some("claw"), w_hd);
            hbr.station(pt(d, [hx + 0.82 * d.fl, hy + 0.76 * d.fl, hz + 0.32 * d.fl]), sc(d, 0.045 * d.fl), sc(d, 0.045 * d.fl), Some("claw"), w_hd);
            hbr.station(pt(d, [hx + 0.72 * d.fl, hy + 1.04 * d.fl, hz + 0.34 * d.fl]), sc(d, 0.018 * d.fl), sc(d, 0.018 * d.fl), Some("claw"), w_hd);
            bp.branch(hbr);
        }
        "antlers" => {
            let mut abr = BranchBuilder::patch("antler_l", true, 12, 1, 1, 1, "head", "claw");
            abr.station(pt(d, [hx + 0.18 * d.fl, hy + 0.28 * d.fl, hz - 0.06 * d.fl]), sc(d, 0.055 * d.fl), sc(d, 0.055 * d.fl), Some("claw"), w_hd);
            abr.station(pt(d, [hx + 0.46 * d.fl, hy + 0.62 * d.fl, hz - 0.14 * d.fl]), sc(d, 0.052 * d.fl), sc(d, 0.048 * d.fl), Some("claw"), w_hd);
            abr.station(pt(d, [hx + 0.64 * d.fl, hy + 0.94 * d.fl, hz + 0.08 * d.fl]), sc(d, 0.040 * d.fl), sc(d, 0.036 * d.fl), Some("claw"), w_hd);
            abr.station(pt(d, [hx + 0.50 * d.fl, hy + 1.18 * d.fl, hz + 0.32 * d.fl]), sc(d, 0.024 * d.fl), sc(d, 0.022 * d.fl), Some("claw"), w_hd);
            abr.station(pt(d, [hx + 0.34 * d.fl, hy + 1.24 * d.fl, hz + 0.48 * d.fl]), sc(d, 0.012 * d.fl), sc(d, 0.012 * d.fl), Some("claw"), w_hd);
            bp.branch(abr);
        }
        "tusks" => {
            // Boar upturned canines (`row 13, col 4, 1x1`).
            let ta = lerp3(lm.head_base, lm.nose_tip, 0.85 * skull_end);
            let mut tbr = BranchBuilder::patch("tusk_l", true, 13, 4, 1, 1, "snout", "claw");
            let tx = 0.36 * d.hw;
            let ty = ta[1] - 0.18 * cranium_h;
            let tz = ta[2] + 0.12 * d.hl;
            tbr.station(pt(d, [tx + 0.34 * d.fl, ty + 0.05 * d.fl, tz + 0.22 * d.fl]), sc(d, 0.11 * d.fl), sc(d, 0.10 * d.fl), Some("claw"), w_hd);
            tbr.station(pt(d, [tx + 0.58 * d.fl, ty + 0.36 * d.fl, tz + 0.34 * d.fl]), sc(d, 0.075 * d.fl), sc(d, 0.070 * d.fl), Some("claw"), w_hd);
            tbr.station(pt(d, [tx + 0.52 * d.fl, ty + 0.72 * d.fl, tz + 0.32 * d.fl]), sc(d, 0.032 * d.fl), sc(d, 0.032 * d.fl), Some("claw"), w_hd);
            bp.branch(tbr);
        }
        "trunk_tusks" => {
            // Elephant tusks (`row 13, col 4, 1x1`) + front-end prehensile trunk (`end front = true`).
            let ta = lerp3(lm.head_base, lm.nose_tip, 0.90 * skull_end);
            let mut tbr = BranchBuilder::patch("tusk_l", true, 13, 4, 1, 1, "snout", "claw");
            let tx = 0.34 * d.hw;
            let ty = ta[1] - 0.30 * cranium_h;
            let tz = ta[2] + 0.12 * d.hl;
            let floor_y = d.y0 + 0.14 * d.h;
            tbr.station(pt(d, [tx + 0.12 * d.fl, (ty - 0.16 * d.fl).max(floor_y), tz + 0.28 * d.fl]), sc(d, 0.068 * d.fl), sc(d, 0.068 * d.fl), Some("claw"), w_hd);
            tbr.station(pt(d, [tx + 0.20 * d.fl, (ty - 0.22 * d.fl).max(floor_y), tz + 0.62 * d.fl]), sc(d, 0.054 * d.fl), sc(d, 0.054 * d.fl), Some("claw"), w_hd);
            tbr.station(pt(d, [tx + 0.22 * d.fl, (ty - 0.10 * d.fl).max(floor_y), tz + 0.94 * d.fl]), sc(d, 0.034 * d.fl), sc(d, 0.034 * d.fl), Some("claw"), w_hd);
            tbr.station(pt(d, [tx + 0.18 * d.fl, (ty + 0.12 * d.fl).max(floor_y), tz + 1.12 * d.fl]), sc(d, 0.015 * d.fl), sc(d, 0.015 * d.fl), Some("claw"), w_hd);
            bp.branch(tbr);

            let (t1, t2, t3) = trunk_bone_endpoints(d, lm);
            let mut tr = BranchBuilder::end("trunk", true, "snout", "coat");
            let r_tr = 0.34 * d.hw;
            tr.station(pt(d, lerp3(lm.nose_tip, t1, 0.50)), sc(d, r_tr * 0.96), sc(d, r_tr * 0.96), Some("coat"), &[("head", 0.30), ("trunk_base", 0.70)]);
            tr.station(pt(d, t1), sc(d, r_tr * 0.84), sc(d, r_tr * 0.84), Some("coat"), &[("trunk_base", 0.60), ("trunk_mid", 0.40)]);
            tr.station(pt(d, lerp3(t1, t2, 0.55)), sc(d, r_tr * 0.74), sc(d, r_tr * 0.74), Some("coat"), &[("trunk_mid", 1.0)]);
            tr.station(pt(d, t2), sc(d, r_tr * 0.64), sc(d, r_tr * 0.64), Some("coat"), &[("trunk_mid", 0.45), ("trunk_tip", 0.55)]);
            tr.station(pt(d, t3), sc(d, r_tr * 0.54), sc(d, r_tr * 0.54), Some("coat"), &[("trunk_tip", 1.0)]);
            bp.branch(tr);
        }
        _ => {}
    }
}

/// World-space left eyeball placement `(center_with_y0, radius, forward)` before ground subtraction.
fn eye_placement(d: &Dim, lm: &Landmarks) -> ([f64; 3], f64, [f64; 3]) {
    if let (Some(rows), Some(kind)) = (head_rows(d), head_kind(d)) {
        // On the brow's row, a little before it, at a height of `k` of the row's top above its
        // centre (a dog's and a cat's eyes look forward from under the brow, a horse's from the
        // side of its flat forehead), sunk a fifth of its radius into the surface there.
        let (k, er, fwd) = match kind {
            HeadKind::Canid => (0.42, 0.090 * d.hw, [0.50, 0.05, 0.86]),
            HeadKind::Felid => (0.36, 0.090 * d.hw, [0.42, 0.05, 0.91]),
            HeadKind::Equid => (0.30, 0.095 * d.hw, [0.72, 0.05, 0.69]),
        };
        let r = HeadRow { t: rows[2].t + 0.03, ..rows[2] };
        let az = dmath::acos_f64(dmath::exp_f64(dmath::ln_f64(k) * r.sq / 2.0)).to_degrees();
        let s = head_surface(d, lm, &r, az);
        let er = er.max(0.008 * d.ov);
        return ([0.96 * s[0] - 0.20 * er, s[1], s[2]], er, fwd);
    }
    let skull_end = 1.0 - d.snout;
    let brow = lerp3(lm.head_base, lm.nose_tip, 0.78 * skull_end);
    let sprawling = d.posture == "sprawling";
    let cranium_h = cranium_height(d, lm);
    let (ex, ey, ez, er, fwd) = if sprawling {
        (0.32 * d.hw, brow[1] + 0.68 * cranium_h, brow[2], (0.095 * d.hw).max(0.004 * d.ov), [0.55, 0.25, 0.80])
    } else if d.posture == "unguligrade" || lm.has_trunk {
        (0.45 * d.hw, brow[1] + 0.28 * cranium_h, brow[2], (0.095 * d.hw).max(0.008 * d.ov), [0.70, 0.05, 0.71])
    } else {
        // Place eyes cleanly at the lateral orbital margin (`0.42 * hw`) so broad-skulled felids
        // (`lion`, `tiger`) never bury their eyeballs inside cranial skin, and angle gaze outward
        // enough to show rich irises from 3/4 views.
        (0.42 * d.hw, brow[1] + 0.24 * cranium_h, brow[2] + 0.04 * d.hl, (0.090 * d.hw).max(0.008 * d.ov), [0.54, 0.05, 0.84])
    };
    ([ex, ey, ez], er, fwd)
}

/// Mirrored eyeball spheres mounted on the brow/sides of the cranium.
fn add_eyes(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let (c, er, fwd) = eye_placement(d, lm);
    bp.sphere("eye_l", "head", pt(d, c), sc(d, er), fwd, true, "head", "eye");
}

/// Grounded cranial, orbital, and distal paw-digit spec for [`super::quadruped_sockets::QuadrupedAnatomy`].
fn build_anatomy_spec(d: &Dim, lm: &Landmarks) -> super::quadruped_sockets::QuadrupedAnatomy {
    let (eye_raw, eye_radius, eye_forward_l) = eye_placement(d, lm);
    let eye_center_l = [eye_raw[0], eye_raw[1] - d.y0, eye_raw[2]];
    let belly_floor = d.y0 + if d.posture == "sprawling" { 0.16 * d.h } else { 0.20 * d.h };
    let clamp_dn = |cy: f64, ry_dn: f64| ry_dn.min((cy - belly_floor).max(0.015 * d.h));

    let (muzzle_z, muzzle_y, muzzle_rx, muzzle_ry_up, muzzle_ry_dn) = if let Some(rows) = head_rows(d) {
        let p0 = lerp3(lm.head_base, lm.nose_tip, rows[3].t);
        let p1 = lerp3(lm.head_base, lm.nose_tip, rows[6].t);
        let cy0 = p0[1] + rows[3].dy * d.hl;
        let cy1 = p1[1] + rows[6].dy * d.hl;
        (
            [p0[2], p1[2]],
            [cy0 - d.y0, cy1 - d.y0],
            [rows[3].rx * d.hw, rows[6].rx * d.hw],
            [rows[3].up * d.hl, rows[6].up * d.hl],
            [clamp_dn(cy0, rows[3].dn * d.hl), clamp_dn(cy1, rows[6].dn * d.hl)],
        )
    } else {
        let skull_end = 1.0 - d.snout;
        let ch = cranium_height(d, lm);
        let p0 = lerp3(lm.head_base, lm.nose_tip, skull_end + 0.16 * d.snout);
        let p1 = lm.nose_tip;
        let (rx0, rx1) = if d.posture == "sprawling" { (0.45 * d.hw, 0.27 * d.hw) } else { (0.38 * d.hw, 0.22 * d.hw) };
        let (ru0, ru1) = if d.posture == "sprawling" { (0.54 * ch, 0.28 * ch) } else { (0.64 * ch, 0.34 * ch) };
        let (rd0, rd1) = if d.posture == "sprawling" { (0.46 * ch, 0.24 * ch) } else { (0.58 * ch, 0.32 * ch) };
        ([p0[2], p1[2]], [p0[1] - d.y0, p1[1] - d.y0], [rx0, rx1], [ru0, ru1], [clamp_dn(p0[1], rd0), clamp_dn(p1[1], rd1)])
    };

    let paw_spec = |fore: bool, j: [[f64; 3]; 4], low: Option<[f64; 3]>, paw_r: f64| {
        if d.posture == "sprawling" {
            let y_pad = 0.945 * paw_r;
            ([j[3][0], y_pad, j[3][2] + 0.35 * paw_r], paw_r, 1.75 * paw_r, 0.36 * paw_r, 0.30, [0.0, 0.04, 1.0])
        } else {
            let pw = paw_half_width(d, fore);
            let sole_dn = 0.45 * pw;
            let y_pad = sole_dn - (0.15 * sole_dn).min(0.006 * d.ov);
            let toe_z = if low.is_some() { j[3][2] - 0.55 * pw } else { j[3][2] + 0.45 * pw };
            ([j[3][0], y_pad, toe_z], pw, 0.65 * pw, 0.32 * pw, 0.20, [0.0, 0.20, 1.0])
        }
    };

    super::quadruped_sockets::QuadrupedAnatomy {
        overall: d.ov,
        muzzle_z,
        muzzle_y,
        muzzle_rx,
        muzzle_ry_up,
        muzzle_ry_dn,
        eye_center_l,
        eye_radius,
        eye_forward_l,
        has_mouth: !lm.has_trunk,
        has_digits: lm.has_digits,
        fore_paw_l: paw_spec(true, lm.fore_joints, lm.fore_low, lm.paw_r_fore),
        hind_paw_l: paw_spec(false, lm.hind_joints, lm.hind_low, lm.paw_r_hind),
    }
}

/// Emits Froude-scaled multi-segment locomotion clips (`walk`, `trot`, `gallop`) plus `idle`,
/// `attack`, `hit`, and `death`.
fn write_clips(w: &mut Writing, d: &Dim, lm: &Landmarks) -> Result<(), Error> {
    let anim_posture = match d.posture {
        "sprawling" => "plantigrade",
        other => other,
    };
    let h_ref = lm.y_hip;
    let leg_ref = 0.5 * (lm.fore_total + lm.hind_total);

    for name in ["walk", "trot", "gallop"] {
        let Some(m) = w.motion(name) else { continue };
        let pat = m.pattern.as_deref().unwrap_or(if name == "walk" { "lateral_walk" } else if name == "trot" { "trot" } else { "rotary_gallop" });
        let fr = m.froude.unwrap_or(if name == "walk" { 0.25 } else if name == "trot" { 1.0 } else { 2.5 });
        let info = gaits::pattern(pat).ok_or_else(|| Error::new("unknown_name", format!("motion.{name}.pattern"), format!("no pattern '{pat}'")))?;

        let mut o = vec![
            ("name", Json::from(name)),
            ("kind", Json::from("gait")),
            ("body", Json::from("auto")),
            ("pattern", Json::from(pat)),
            ("foot_posture", Json::from(anim_posture)),
        ];
        if pat == "sprawl_walk" {
            // Sprawling walk checks stride against total leg length (`stride_band = [0.35, 2.50]`).
            let stride = round(0.72 * leg_ref, Unit::Metre).max(0.02);
            let speed = (fr * gaits::G * leg_ref).sqrt().max(0.04);
            let dur = round((stride / speed).clamp(0.30, 3.0), Unit::Ratio);
            // Lift cleanly above `MotionRules::contact_m` (3 cm) even on small monitor lizards.
            let lift = round((0.24 * leg_ref).max(0.044).min(0.50 * leg_ref), Unit::Metre);
            o.push(("stride", Json::from(stride)));
            o.push(("duration", Json::from(dur)));
            o.push(("lift", Json::from(lift)));
            o.push(("bounce", Json::from(round(0.012 * h_ref, Unit::Metre))));
            o.push((
                "note",
                Json::from(format!(
                    "sprawl_walk at Froude {fr:.2}: stride {stride:.3} m for leg length {leg_ref:.3} m. Phases: {}",
                    info.source
                )),
            ));
        } else {
            // Upright mammals (and sprawling trot): Froude dynamic similarity from hip height.
            // Elephants use Hutchinson et al. 2006 (2.0 Fr^0.175); plantigrade heavy/rodent
            // quadrupeds (bear, rat) use Alexander & Jayes 1983 non-cursorial running (2.7 Fr^0.28).
            let stride_law = if lm.has_trunk {
                gaits::StrideLaw::Elephant
            } else if d.posture == "plantigrade" {
                gaits::StrideLaw::NonCursorial
            } else {
                gaits::StrideLaw::Cursorial
            };
            let use_custom_law = stride_law == gaits::StrideLaw::Elephant
                || (stride_law == gaits::StrideLaw::NonCursorial && !info.walk);
            // For non-cursorial plantigrade runners (bear, rat), anchor dynamic similarity to the
            // shorter limb girdle height and limit barrel-chest pitch/overshoot so deep trunks do
            // not dip into the ground while tiny rodents clear `contact_m` (3 cm).
            let is_non_cursorial_run = stride_law == gaits::StrideLaw::NonCursorial && !info.walk;
            let h_law = if is_non_cursorial_run { lm.y_sh.min(lm.y_hip) } else { h_ref };
            let c = gaits::cycle_for(fr, h_law, info.walk, stride_law);
            o.push(("froude", Json::from(round(fr, Unit::Ratio))));
            o.push(("hip_height", Json::from(round(h_law, Unit::Metre))));
            if use_custom_law {
                o.push(("stride_law", Json::from(stride_law.name())));
                o.push(("stride", Json::from(round(c.stride, Unit::Metre))));
                o.push(("duration", Json::from(round(c.period.clamp(0.08, 6.0), Unit::Ratio))));
            }
            if is_non_cursorial_run {
                o.push(("clear", Json::from(0.02)));
                o.push(("bounce", Json::from(round(0.015 * h_law, Unit::Metre))));
                o.push(("spine_flex", Json::from(3.5)));
            }
            // Keep swing apex clearly above `MotionRules::contact_m` (3 cm) on every species.
            let lift = if d.posture == "sprawling" {
                round((0.24 * leg_ref).max(0.044).min(0.50 * leg_ref), Unit::Metre)
            } else if is_non_cursorial_run {
                round((0.15 * h_law).max(0.044).min(0.62 * leg_ref), Unit::Metre)
            } else {
                round((0.15 * h_ref).max(0.052).min(0.54 * h_ref), Unit::Metre)
            };
            o.push(("lift", Json::from(lift)));
            let sim_src = match stride_law {
                gaits::StrideLaw::Elephant => gaits::SIMILARITY_ELEPHANT,
                gaits::StrideLaw::NonCursorial if !info.walk => gaits::SIMILARITY_NON_CURSORIAL,
                _ => gaits::SIMILARITY,
            };
            o.push((
                "note",
                Json::from(format!(
                    "{pat} at Froude {fr:.2}: {:.2} m/s for hips {h_law:.3} m high. Phases: {}. Stride and duty: {}",
                    c.speed, info.source, sim_src
                )),
            ));
        }

        // Gentle organic tail sway (and elephant trunk sway) synchronized to the stride.
        let mut wob = vec![
            Json::obj([("bone", Json::from("tail_base")), ("axis", Json::from("y")), ("deg", Json::from(8.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.15))]),
            Json::obj([("bone", Json::from("tail_tip")), ("axis", Json::from("y")), ("deg", Json::from(12.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.35))]),
        ];
        if lm.has_trunk {
            wob.push(Json::obj([("bone", Json::from("trunk_base")), ("axis", Json::from("y")), ("deg", Json::from(6.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]));
            wob.push(Json::obj([("bone", Json::from("trunk_mid")), ("axis", Json::from("y")), ("deg", Json::from(9.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.25))]));
        }
        o.push(("wobble", Json::Arr(wob)));
        w.clip(Json::obj(o));
    }

    if w.motion("idle").is_some() {
        let mut wob = vec![
            Json::obj([("bone", Json::from("tail_base")), ("axis", Json::from("y")), ("deg", Json::from(5.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]),
            Json::obj([("bone", Json::from("tail_tip")), ("axis", Json::from("y")), ("deg", Json::from(9.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.25))]),
        ];
        if lm.has_trunk {
            wob.push(Json::obj([("bone", Json::from("trunk_base")), ("axis", Json::from("x")), ("deg", Json::from(5.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]));
            wob.push(Json::obj([("bone", Json::from("trunk_mid")), ("axis", Json::from("y")), ("deg", Json::from(6.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.30))]));
        }
        w.clip(Json::obj([
            ("name", Json::from("idle")),
            ("kind", Json::from("idle")),
            ("body", Json::from("auto")),
            ("foot_posture", Json::from(anim_posture)),
            ("duration", Json::from(2.4)),
            ("bounce", Json::from(round(0.012 * h_ref, Unit::Metre))),
            ("sway", Json::from(round(0.008 * h_ref, Unit::Metre))),
            ("wobble", Json::Arr(wob)),
        ]));
    }

    if let Some(m) = w.motion("attack") {
        let preset = m.preset.as_deref().unwrap_or("bite");
        let dur = round((0.55 + 0.12 * d.h.sqrt()).clamp(0.55, 1.10), Unit::Ratio);
        let rot = |x: f64, y: f64, z: f64| Json::obj([("rot", Json::arr([Json::from(x), Json::from(y), Json::from(z)]))]);
        let (windup, strike) = match preset {
            "gore" => (
                Json::obj([("neck", rot(16.0, 0.0, 0.0)), ("head", rot(14.0, 0.0, 0.0))]),
                Json::obj([("chest", rot(-5.0, 0.0, 0.0)), ("neck", rot(-20.0, 0.0, 0.0)), ("head", rot(-16.0, 0.0, 0.0))]),
            ),
            "stomp" => {
                let mut wu = vec![("spine", rot(-5.0, 0.0, 0.0)), ("neck", rot(-14.0, 0.0, 0.0)), ("head", rot(-8.0, 0.0, 0.0))];
                let mut st = vec![("spine", rot(3.0, 0.0, 0.0)), ("neck", rot(6.0, 0.0, 0.0)), ("head", rot(4.0, 0.0, 0.0))];
                if lm.has_trunk {
                    wu.push(("trunk_base", rot(-26.0, 0.0, 0.0)));
                    wu.push(("trunk_mid", rot(-22.0, 0.0, 0.0)));
                    st.push(("trunk_base", rot(-4.0, 0.0, 0.0)));
                    st.push(("trunk_mid", rot(-6.0, 0.0, 0.0)));
                }
                (Json::obj(wu), Json::obj(st))
            }
            _ if d.posture == "sprawling" => (
                Json::obj([("neck", rot(-8.0, 0.0, 0.0)), ("head", rot(-6.0, 0.0, 0.0)), ("jaw", rot(22.0, 0.0, 0.0))]),
                Json::obj([("neck", rot(4.0, 0.0, 0.0)), ("head", rot(3.0, 0.0, 0.0)), ("jaw", rot(2.0, 0.0, 0.0))]),
            ),
            _ => (
                Json::obj([("neck", rot(-12.0, 0.0, 0.0)), ("head", rot(-10.0, 0.0, 0.0)), ("jaw", rot(24.0, 0.0, 0.0))]),
                Json::obj([("chest", rot(6.0, 0.0, 0.0)), ("neck", rot(14.0, 0.0, 0.0)), ("head", rot(10.0, 0.0, 0.0)), ("jaw", rot(2.0, 0.0, 0.0))]),
            ),
        };
        w.clip(Json::obj([
            ("name", Json::from("attack")),
            ("kind", Json::from("swing")),
            ("body", Json::from("auto")),
            ("foot_posture", Json::from(anim_posture)),
            ("duration", Json::from(dur)),
            ("windup", Json::from(0.32)),
            ("strike", Json::from(0.16)),
            ("hold", Json::from(0.10)),
            ("windup_pose", windup),
            ("strike_pose", strike),
            ("event", Json::from("hit")),
        ]));
    }

    if w.motion("hit").is_some() {
        let rot = |x: f64, y: f64, z: f64| Json::obj([("rot", Json::arr([Json::from(x), Json::from(y), Json::from(z)]))]);
        w.clip(Json::obj([
            ("name", Json::from("hit")),
            ("kind", Json::from("recoil")),
            ("body", Json::from("auto")),
            ("foot_posture", Json::from(anim_posture)),
            ("duration", Json::from(0.45)),
            ("attack", Json::from(0.06)),
            ("frequency", Json::from(3.0)),
            ("damping", Json::from(0.42)),
            ("pose", Json::obj([("chest", rot(-8.0, 6.0, 0.0)), ("neck", rot(-12.0, -8.0, 0.0)), ("head", rot(-8.0, -10.0, 0.0))])),
            ("event", Json::from("hit_react")),
        ]));
    }

    if w.motion("death").is_some() {
        let dur = round((0.85 + 0.25 * d.h.sqrt()).clamp(0.85, 1.50), Unit::Ratio);
        // Compute exact sideways roll height (`lie`) from the body's widest right-side landmarks
        // rotated by `fall` around +Z, keeping the lowest fallen mesh vertex right on `y = 0`
        // (neither penetrating > 3 cm during buckle/roll nor floating > 2.5 cm at rest).
        let (fall_deg, sin_f, cos_f): (f64, f64, f64) = if lm.has_trunk {
            (38.0, 0.6156615, 0.7880108)
        } else if d.posture == "sprawling" {
            (32.0, 0.5299193, 0.8480481)
        } else if d.headgear == "horns" || d.headgear == "antlers" {
            (60.0, 0.8660254, 0.5000000)
        } else {
            (76.0, 0.9702957, 0.2419219)
        };
        let drop_k = if lm.has_trunk || d.posture == "sprawling" { 0.05 } else { 0.20 };
        let drop = round(drop_k * h_ref, Unit::Metre);
        let curl = if lm.has_trunk { -6.0 } else if d.posture == "sprawling" { 0.0 } else { 18.0 };
        let ear_x = match d.ear_style {
            "broad" => 0.42 * d.hw + 0.76 * d.el,
            "floppy" => 0.42 * d.hw + 0.42 * d.el,
            "none" => 0.0,
            _ => 0.42 * d.hw + 0.32 * d.el,
        };
        let gear_x = match d.headgear {
            "horns" => 0.32 * d.hw + 0.82 * d.fl,
            "antlers" => 0.32 * d.hw + 0.64 * d.fl,
            "tusks" => 0.36 * d.hw + 0.58 * d.fl,
            "trunk_tusks" => 0.34 * d.hw + 0.22 * d.fl,
            _ => 0.0,
        };
        let y_head_g = (lm.head_base[1] - d.y0 - drop).max(0.05 * d.h);
        let y_body_g = (lm.y_back_sh - d.y0 - 0.50 * d.cd - drop).max(0.05 * d.h);
        // An upright limb's paw or hoof is as wide as `upright_leg` makes it (`paw_half_width`).
        let foot_margin = if lm.has_trunk {
            0.72 * lm.paw_r_fore
        } else if d.posture == "sprawling" {
            0.0
        } else {
            0.75 * paw_half_width(d, true)
        };
        let dip_foot = (lm.leg_x_max + foot_margin) * sin_f;
        let mane_pad = if d.mane == "full" { 0.128 * d.h } else if d.mane == "ridge" && d.posture == "unguligrade" { 0.04 * d.h } else { 0.0 };
        let dip_body = (0.50 * d.cw.max(d.rw) + mane_pad) * sin_f - y_body_g * cos_f;
        let dip_ear = ear_x * sin_f - y_head_g * cos_f;
        let dip_gear = gear_x * sin_f - (y_head_g + 0.35 * d.fl) * cos_f;
        let lie = round(dip_foot.max(dip_body).max(dip_ear).max(dip_gear).max(0.0), Unit::Metre);
        w.clip(Json::obj([
            ("name", Json::from("death")),
            ("kind", Json::from("collapse")),
            ("body", Json::from("auto")),
            ("foot_posture", Json::from(anim_posture)),
            ("duration", Json::from(dur)),
            ("style", Json::from("topple")),
            ("direction", Json::from("right")),
            ("fall", Json::from(fall_deg)),
            ("curl", Json::from(curl)),
            ("drop", Json::from(drop)),
            ("lie", Json::from(lie)),
        ]));
    }

    Ok(())
}
