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
    cd: f64,
    cw: f64,
    rw: f64,
    fll: f64,
    hll: f64,
    fore_shares: [f64; 3],
    hind_shares: [f64; 3],
    lg: f64,
    nl: f64,
    n_rise: f64,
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
    fore_total: f64,
    hind_total: f64,
    paw_r_fore: f64,
    paw_r_hind: f64,
    has_digits: bool,
    has_trunk: bool,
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
) -> ([[f64; 3]; 4], f64) {
    let l1 = shares[0] * total;
    let l2 = shares[1] * total;
    let l3 = shares[2] * total;

    let dy3 = paw_dy_frac * l3;
    let dz3 = (l3 * l3 - dy3 * dy3).max(0.0).sqrt();
    let p3 = [x_foot, y0, z0 + foot_z_off];
    let p2 = [x_foot, y0 + dy3, p3[2] - dz3];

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
    ([p0, p1, p2, p3], y_j)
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
    let z_hip = -0.34 * d.bl;
    let z_sh = 0.28 * d.bl;
    let z_chest = 0.50 * d.bl;

    let sprawling = d.posture == "sprawling";
    let unguli = d.posture == "unguligrade";
    let planti = d.posture == "plantigrade";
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
        let ys = (0.94 * d.fll).clamp(0.54 * d.h, 0.84 * d.h);
        let yh = (0.93 * d.hll).clamp(0.54 * d.h, 0.85 * d.h);
        (ys, yh)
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

    let (fore_joints, hind_joints, y_sh, y_hip, leg_x_max) = if sprawling {
        let (fj, ys) = solve_sprawl_leg(fore_x, z_sh, d.y0, y_sh_want, d.fll, d.fore_shares, true);
        let (hj, yh) = solve_sprawl_leg(hind_x, z_hip, d.y0, y_hip_want, d.hll, d.hind_shares, false);
        (fj, hj, ys, yh, fj[3][0].max(hj[3][0]).max(fj[2][0]).max(hj[2][0]))
    } else if unguli {
        let (fj, ys) = solve_upright_leg(
            fore_x, fore_x * 0.90, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.992, 0.02 * d.fll, 0.968, -1.0,
        );
        let (hj, yh) = solve_upright_leg(
            hind_x, hind_x * 0.90, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.985, -0.03 * d.hll, 0.952, 1.0,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x))
    } else if planti && has_trunk {
        let (fj, ys) = solve_upright_leg(
            fore_x, fore_x * 0.95, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.65, 0.10 * d.fll, 0.955, -1.0,
        );
        let (hj, yh) = solve_upright_leg(
            hind_x, hind_x * 0.95, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.65, 0.08 * d.hll, 0.955, 1.0,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x))
    } else if planti {
        let (fj, ys) = solve_upright_leg(
            fore_x, fore_x * 0.94, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.48, 0.12 * d.fll, 0.940, -1.0,
        );
        let (hj, yh) = solve_upright_leg(
            hind_x, hind_x * 0.94, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.50, 0.08 * d.hll, 0.940, 1.0,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x))
    } else {
        let (fj, ys) = solve_upright_leg(
            fore_x, fore_x * 0.92, z_sh, d.y0, y_sh_want, d.fll,
            d.fore_shares, 0.88, 0.05 * d.fll, 0.935, -1.0,
        );
        let (hj, yh) = solve_upright_leg(
            hind_x, hind_x * 0.92, z_hip, d.y0, y_hip_want, d.hll,
            d.hind_shares, 0.88, -0.02 * d.hll, 0.915, 1.0,
        );
        (fj, hj, ys, yh, fore_x.max(hind_x))
    };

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

    let fore_total =
        dist3(fore_joints[0], fore_joints[1]) + dist3(fore_joints[1], fore_joints[2]) + dist3(fore_joints[2], fore_joints[3]);
    let hind_total =
        dist3(hind_joints[0], hind_joints[1]) + dist3(hind_joints[1], hind_joints[2]) + dist3(hind_joints[2], hind_joints[3]);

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
        fore_total,
        hind_total,
        paw_r_fore,
        paw_r_hind,
        has_digits,
        has_trunk,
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
        cd: s.get("chest_depth"),
        cw: s.get("chest_width"),
        rw: s.get("rump_width"),
        fll: s.get("fore_leg_length"),
        hll: s.get("hind_leg_length"),
        fore_shares: leg_shares(s.get("fore_upper_share"), s.get("fore_lower_share")),
        hind_shares: leg_shares(s.get("hind_upper_share"), s.get("hind_lower_share")),
        lg: s.get("leg_girth"),
        nl: s.get("neck_length"),
        n_rise: s.get("neck_rise"),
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
    let ch = cranium_height(d, lm);
    let skull_end = 1.0 - d.snout;
    let is_felid = d.posture == "digitigrade" && d.ear_style == "rounded" && d.snout <= 0.35;
    let jaw_mid_ryd_k = if lm.has_trunk {
        0.50
    } else if d.posture == "sprawling" {
        0.32
    } else if d.posture == "unguligrade" {
        0.54
    } else if is_felid {
        0.44
    } else {
        0.40
    };
    let jaw_h_t = (skull_end - 0.14).clamp(0.30, 0.68);
    let jaw_h_base = lerp3(head_h, head_t, jaw_h_t);
    let jaw_h_drop = if d.posture == "unguligrade" { 0.54 } else { 0.44 };
    let jaw_h = [0.0, jaw_h_base[1] - jaw_h_drop * ch, jaw_h_base[2]];
    let jaw_t_base = lerp3(head_h, head_t, skull_end + 0.74 * d.snout);
    let jaw_t_k = if d.posture == "unguligrade" { 0.82 } else { 0.76 };
    let jaw_t = [0.0, jaw_t_base[1] - jaw_t_k * jaw_mid_ryd_k * ch, jaw_t_base[2]];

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

    // Mirrored 3-segment fore and hind legs (auto-detected by `specula-anim`'s `gait`).
    let fj = lm.fore_joints;
    bp.bone("front_upper_l", Some("chest"), pt(d, fj[0]), pt(d, fj[1]), true, "leg");
    bp.bone("front_lower_l", Some("front_upper_l"), pt(d, fj[1]), pt(d, fj[2]), true, "leg");
    bp.bone("front_paw_l", Some("front_lower_l"), pt(d, fj[2]), pt(d, fj[3]), true, "leg");

    let hj = lm.hind_joints;
    bp.bone("hind_upper_l", Some("pelvis"), pt(d, hj[0]), pt(d, hj[1]), true, "leg");
    bp.bone("hind_lower_l", Some("hind_upper_l"), pt(d, hj[1]), pt(d, hj[2]), true, "leg");
    bp.bone("hind_paw_l", Some("hind_lower_l"), pt(d, hj[2]), pt(d, hj[3]), true, "leg");
}

fn tail_bone_endpoints(d: &Dim, lm: &Landmarks) -> ([f64; 3], [f64; 3]) {
    // Exact root matches `add_bones` (`y_pelv + 0.04 * d.cd = lm.y_back_hip - 0.32 * d.cd`).
    let y_start = lm.y_back_hip - 0.32 * d.cd;
    let z_start = lm.z_rump;
    // Keep resting tail comfortably above ground while preserving exact `0.5 * d.tl` per segment
    // (`dist3(root, mid) + dist3(mid, tip) == d.tl` even when clamped to `floor_y`).
    let tail_floor_k = if d.posture == "sprawling" {
        0.14
    } else if d.mane == "full" || (d.mane == "ridge" && d.posture == "unguligrade") {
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
    let is_felid = d.posture == "digitigrade" && d.snout <= 0.34 && d.ear_style != "long";
    let is_canid = d.posture == "digitigrade" && d.snout > 0.34 && d.ear_style != "long";
    let is_equid = d.posture == "unguligrade" && ridge_mane;
    let is_cervid = d.posture == "unguligrade" && d.headgear == "antlers";
    let is_bovid = d.posture == "unguligrade" && d.headgear == "horns";
    let is_bear = d.posture == "plantigrade" && !lm.has_trunk && d.h >= 0.55;
    let is_rabbit = d.ear_style == "long";

    // Waist tuck: athletic cursorial tuck for wolf/fox/cat/deer/horse, full barrel for cattle/bear/elephant/boar.
    let deep_barrel = d.cd / d.h >= 0.47 || lm.has_trunk;
    let waist_rx = if deep_barrel { 0.92 } else { 0.78 };
    let waist_ry = if deep_barrel { 0.90 } else { 0.74 };
    let sq_body = if sprawling { 2.60 } else if deep_barrel { 2.3 } else { 2.1 };
    let dorsal_ridge = if ridge_mane && sprawling { 1.16 } else { 1.0 };

    // Rows 0..8: trunk from rump (`z_rump`) to chest front (`z_chest`).
    // Taper row 0 smoothly so short-tailed plantigrade mammals (bears) have rounded hindquarters
    // rather than a flat vertical rear wall.
    let trunk_z_fracs = [0.0, 0.10, 0.20, 0.32, 0.45, 0.58, 0.72, 0.86, 1.00];
    let trunk_rx_k = [if is_bear { 0.24 } else { 0.34 }, 0.46, 0.50, 0.47, waist_rx * 0.48, waist_rx * 0.49, 0.50, 0.51, 0.40];
    let trunk_ryu_k = [if is_bear { 0.22 } else { 0.30 }, 0.44, 0.48, 0.46, 0.43, 0.44, 0.50, 0.52, 0.42];
    let trunk_ryd_k = [if is_bear { 0.18 } else { 0.24 }, 0.40, 0.46, 0.44, waist_ry * 0.44, waist_ry * 0.46, 0.50, 0.48, 0.38];

    // Record placed dorsal midline and adjacent `az = 22.5 deg` heights for shoulder rows 6..=8.
    let cos_22_5_pow = dmath::exp_f64(dmath::ln_f64(0.923_879_532_511_286_7) * 2.0 / sq_body);
    let mut sh_top = [0.0; 3];
    let mut sh_side = [0.0; 3];
    let mut hind_belly_y = lm.y_back_hip - d.cd;
    let mut fore_belly_y = lm.y_back_sh - d.cd;
    for r in 0..9 {
        let u = trunk_z_fracs[r];
        let z = lm.z_rump + u * d.bl;
        let back_y = lm.y_back_hip * (1.0 - u) + lm.y_back_sh * u - if r == 0 && is_bear { 0.08 * d.cd } else { 0.0 };
        let rx_base = d.rw * (1.0 - u) + d.cw * u;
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
                let mid_k = if r == 4 { 1.0 } else { 0.65 };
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
        let ry_dn_base = d.cd * trunk_ryd_k[r];
        let eff_dn_scale = (1.0 + contour.ventral_keel - 0.55 * contour.flank_tuck).max(0.15);
        let ry_dn = (clamp_ry_dn(cy, ry_dn_base * eff_dn_scale) / eff_dn_scale).max(0.015 * d.h);
        if r == 2 {
            hind_belly_y = cy - ry_dn * eff_dn_scale;
        }
        if r == 7 {
            fore_belly_y = cy - ry_dn * eff_dn_scale;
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
    for (idx, t) in [(0, 0.38), (1, 0.78)] {
        let p = lerp3(lm.neck_start, lm.head_base, t);
        let k = if idx == 0 { 1.0 } else { 0.88 };
        let rx = (0.34 * d.cw * k).max(0.48 * d.hw * k) * neck_rx_k;
        let ry_up = (0.35 * d.cd * k).max(0.40 * d.hw * k) * neck_ryu_k;
        let ry_dn = clamp_ry_dn(p[1], (0.32 * d.cd * k).max(0.36 * d.hw * k) * neck_ryd_k);
        let w_arr: &[(&str, f64)] = if idx == 0 {
            &[("chest", 0.25), ("neck", 0.75)]
        } else {
            &[("neck", 0.65), ("head", 0.35)]
        };
        let nc = SectionContour { dorsal_crest: neck_crest, ..SectionContour::default() };
        bp.trunk_contoured(pt(d, p), sc(d, rx), sc(d, ry_up), sc(d, ry_dn), 2.1, "coat", "underside", w_arr, "overall", nc);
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

    let sample_at_y = |a: [f64; 3], b: [f64; 3], y: f64| -> [f64; 3] {
        let dy = a[1] - b[1];
        if dy.abs() < 1e-6 {
            lerp3(a, b, 0.5)
        } else {
            let t = ((a[1] - y) / dy).clamp(0.0, 1.0);
            lerp3(a, b, t)
        }
    };

    let build_leg = |name: &str,
                     row_start: usize,
                     trunk_bone: &str,
                     b_up: &str,
                     b_lo: &str,
                     b_paw: &str,
                     j: [[f64; 3]; 4],
                     paw_r: f64,
                     belly_y: f64| {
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
    let fore = build_leg("front_leg_l", 6, "chest", "front_upper_l", "front_lower_l", "front_paw_l", lm.fore_joints, lm.paw_r_fore, fore_belly_y);
    bp.branch(hind);
    bp.branch(fore);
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
    let floor_y = d.y0 + if d.posture == "sprawling" { 0.12 * d.h } else { 0.30 * d.h };

    type TailRing<'a> = (f64, f64, f64, &'a str, &'a [(&'a str, f64)]);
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

    // 1. Ears (`row 11, col 1, 1x1`).
    if d.ear_style != "none" {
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

/// Mirrored eyeball spheres mounted on the brow/sides of the cranium.
fn add_eyes(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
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
    bp.sphere("eye_l", "head", pt(d, [ex, ey, ez]), sc(d, er), fwd, true, "head", "eye");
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
        let foot_margin = if lm.has_trunk { 0.72 * lm.paw_r_fore } else if d.posture == "sprawling" { 0.0 } else { 0.45 * lm.paw_r_fore };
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
