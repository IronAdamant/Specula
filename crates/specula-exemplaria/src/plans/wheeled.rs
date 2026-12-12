//! `wheeled`: a rigid body on wheels, from numbers alone (docs/design/EXEMPLARIA.md, A.3, the
//! machine; stage M). Carts, cars, vans, trucks: two to four axles, front wheels that steer by
//! Ackermann's geometry or none that steer, and a body of boxes: a hull above the wheels, a
//! frame between them that carries the axles, and on top a cabin, a walled bed, a cab before a
//! bed, or nothing. No skin: every part is a closed box or cylinder on one bone.
//!
//! **Its rig**: `root`; `body` (the hull, frame and what is on it); for each axle `k` from the
//! front (1 to 4) and each side `s` (`l` left = +X, `r` right; front = +Z) a `wheel_ks` at the
//! wheel's centre, under a `knuckle_ks` where that wheel steers. Its clips (the anim library's
//! `mechanism`): `roll`, one turn of the wheels at a speed given as a Froude number on the
//! wheel's radius (`v² = Fr·g·r`), each wheel turning by the distance over its radius so its
//! contact point is still against the ground (the `rolling` check); `steer`, the steered wheels
//! from lock to lock, each turned so that its axle points at the one centre of the turn on the
//! rear axle's line (the middle of a rear tandem). **Suspension: none.** The research gives ride
//! frequencies and damping (J22-4), and one travel, the off-road class's only (the 2021 F-150
//! Raptor's 14.0 in front and 15.0 in rear, R7-6 item 19, for Q31); a car's, a cart's or a
//! lorry's travel would be the engine's own guess, so it is left out until it is measured.
//!
//! **The axles.** `wheelbase` is from the front group's last axle to the rear group's first
//! (with two axles, the wheelbase); `axle_spread` is between the two axles of a group (three
//! axles: one in front, a rear tandem; four: a front pair that both steer and a rear tandem).
//! A truck's wheelbase measured to its tandem's centre is `wheelbase + axle_spread / 2` here.
//!
//! **Whole at every number inside its range, with its relations held** (EXEMPLARIA.md, "For the
//! plans' lanes"). The hull's underside is above the tyres' tops (`wheels_under_hull`), so the
//! wheels and everything on the hull never meet. The frame is `0.2 × track` wide and lies between
//! the wheels however they steer: a steered wheel turned about its centre sweeps a circle of
//! radius `√(r² + w²/4) ≤ r + w/2` seen from above, so `0.4 track − r − w/2` keeps a gap at any
//! angle (`frame_clears_wheels`: the bound of a constraint that is not linear, as the note's
//! second way, and stricter than it by at most `w/2 + r − √(r² + w²/4)`). Two neighbouring
//! axles keep `2r + w` between them (`axles_apart_in_group`, `groups_apart`): two such circles,
//! so steered and unsteered wheels alike. The steering's lock is at most 45° and the wheelbase
//! more than half the track (`turns_outside_track`): with `cos δ ≥ sin δ` the turn's centre then
//! stays outside the inner wheel at every angle, which the generator requires. Every other pair
//! of faces is apart by a fixed fraction of one number, which sets its least: a mark 0.06 of the
//! wheel's width proud of the tyre (the width at least 20 mm, radius at least 50 mm), the bed's
//! walls 0.02 of the hull's width and depth apart (hull depth at least 15 mm, hull width at least
//! 50 mm), the cabin 0.02 of the hull's length inside its ends (the hull at least 150 mm long,
//! from the least wheelbase and overhangs). The relations hold every axle count at once (the
//! plan's relations do not read its options): a two-axle kind's `axle_spread` is unused, and kept
//! between its wheels' room as the relations ask.
//!
//! **The ranges** (game-realistic vehicle and wheel bounds: hand carts through mining haul trucks):
//! 25 m for a length (`MOST`), 10 m for the track, the hull's width and its height above the
//! ground (`WIDE`, each a number a relation raises), 5 m for clearance (kept under `WIDE` so
//! `frame_has_depth` holds at every corner), 2.5 m for a wheel's radius (50 mm to 2.5 m) and
//! 1.5 m for its width (20 mm to 1.5 m), so every relation can be satisfied inside the ranges and
//! every position stays well within single-precision's 0.05 mm grid. **The size** (`length`) spans
//! 0.2 m to 30.0 m.
//!
//! **Two numbers are ratios and one an angle** (exponent 0: they do not grow with size, so a
//! kind sets them by `mean`): the cabin's length as a share of the hull's (`cabin_share`, at most
//! 0.8 so that a bed is left behind a cab), where it sits along the hull (`cabin_place`, 0 at the
//! back and 1 at the front), and the steering's lock (`steer_lock`, the angle of a virtual wheel
//! on the centreline at the front axle: the inner wheel turns more).

use crate::draw::Specimen;
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, v3, Writing};
use specula_core::Json;

pub struct Wheeled;

/// The plan.
pub static PLAN: Wheeled = Wheeled;

static SIZE: SizeDef = SizeDef { name: "length", unit: Unit::Metre, mean: 4.3, sd: 0.2, range: [0.2, 30.0], about: "overall length: the scale of the numbers' shares (the hull is the wheelbase and its overhangs)" };

/// The most a length may be, metres (game-realistic vehicle bound: up to a haul truck).
const MOST: f64 = 25.0;
/// The most a width or deck height a relation raises may be, metres.
const WIDE: f64 = 10.0;
/// The most the steering's lock may be, degrees (see the module's notes).
pub const MAX_LOCK: f64 = 45.0;
/// Sides of a tyre, a hub and an axle (a multiple of four, so a vertex is at the ground).
const TYRE_SIDES: u32 = 24;
const HUB_SIDES: u32 = 12;
const AXLE_SIDES: u32 = 8;
/// The standard gravity, m/s² (for the roll's speed by its Froude number).
const G: f64 = 9.806_65;
/// The most frames × bones the anim library generates for one clip (its `gen::MAX_CLIP_WORK`; a
/// test holds the two equal): a roll that would take longer at its Froude number is shortened to
/// what its rig allows at the 30 frames a second of a clip over 1.6 s.
pub const CLIP_WORK: u64 = 24_000;
/// The least keys a turn the plan's roll is keyed at (EXEMPLARIA.md, stage M): a roll keyed under
/// about 48 keys a turn slips between its keys as it is played, and `rolling` reads it (measured
/// on the exact roll at Froude 20: 0.49 cm/s at 48 keys a turn on the truck, 1.31 at 24 on the
/// cart, against the check's 1 cm/s).
pub const KEYS_A_TURN: f64 = 48.0;
/// The most keys a second the anim library keys a clip at by default (its
/// `gen::DEFAULT_RATE_MOST`; a test holds the two equal): it keys a clip 48 times, at least 30 and
/// at most this a second.
pub const DEFAULT_RATE_MOST: f64 = 120.0;
/// The most keys a second the anim library takes (its `gen::MAX_RATE`; a test holds the two
/// equal): 48 keys over its shortest clip, 0.05 s.
pub const MAX_RATE: f64 = 960.0;

/// The rate (keys a second) a one-turn roll of `duration` seconds says, so that it is keyed at
/// least [`KEYS_A_TURN`] times: none where the anim library's default already keys it so (a roll
/// of 0.4 s or more), and [`KEYS_A_TURN`] over the duration, rounded up to the ratio's step,
/// otherwise (at most [`MAX_RATE`], which the shortest roll, 0.05 s, meets). The anim library's
/// `gen::keys_a_turn_rate` for one turn, by which its `mechanism` generator keys a spec with no
/// `rate` (this crate does not depend on the anim library). A test holds the three constants
/// equal to the anim library's, every roll the plan writes keyed at least 48 times a turn by the
/// clip the anim library generates, and the two functions returning the same rate across the
/// plan's roll durations.
pub fn keys_a_turn_rate(duration: f64) -> Option<f64> {
    let rate = KEYS_A_TURN / duration;
    (rate > DEFAULT_RATE_MOST).then(|| crate::draw::round_up(rate, Unit::Ratio).min(MAX_RATE))
}

static NUMBERS: [NumberDef; 16] = [
    NumberDef { name: "wheelbase", unit: Unit::Metre, share: 0.605, exponent: 1.0, traits: &[], range: [0.13, MOST], about: "front axle to rear axle; with axle groups, from the front group's last axle to the rear group's first" },
    NumberDef { name: "axle_spread", unit: Unit::Metre, share: 0.302, exponent: 1.0, traits: &[], range: [0.13, MOST], about: "between the two axles of a group (three or four axles; unused with two)" },
    NumberDef { name: "track", unit: Unit::Metre, share: 0.337, exponent: 1.0, traits: &[("width", 1.0)], range: [0.16, WIDE], about: "wheel centre to wheel centre across an axle" },
    NumberDef { name: "wheel_radius", unit: Unit::Metre, share: 0.0721, exponent: 1.0, traits: &[("wheels", 1.0)], range: [0.05, 2.5], about: "the tyre's outer radius" },
    NumberDef { name: "wheel_width", unit: Unit::Metre, share: 0.0465, exponent: 1.0, traits: &[("wheels", 1.0)], range: [0.02, 1.5], about: "the tyre's width" },
    NumberDef { name: "clearance", unit: Unit::Metre, share: 0.0349, exponent: 1.0, traits: &[("height", 1.0)], range: [0.01, 5.0], about: "ground to the frame's underside" },
    NumberDef { name: "deck_height", unit: Unit::Metre, share: 0.158, exponent: 1.0, traits: &[("wheels", 1.0)], range: [0.11, WIDE], about: "ground to the hull's underside, above the tyres" },
    NumberDef { name: "hull_depth", unit: Unit::Metre, share: 0.0744, exponent: 1.0, traits: &[("height", 1.0)], range: [0.015, MOST], about: "the hull, bottom to top" },
    NumberDef { name: "hull_width", unit: Unit::Metre, share: 0.416, exponent: 1.0, traits: &[("width", 1.0)], range: [0.05, WIDE], about: "the hull, side to side" },
    NumberDef { name: "front_overhang", unit: Unit::Metre, share: 0.209, exponent: 1.0, traits: &[], range: [0.01, MOST], about: "the hull's front past the front axle" },
    NumberDef { name: "rear_overhang", unit: Unit::Metre, share: 0.174, exponent: 1.0, traits: &[], range: [0.01, MOST], about: "the hull's back past the rear axle" },
    NumberDef { name: "cabin_height", unit: Unit::Metre, share: 0.105, exponent: 1.0, traits: &[("height", 1.0)], range: [0.005, MOST], about: "the cabin above the hull" },
    NumberDef { name: "wall_height", unit: Unit::Metre, share: 0.07, exponent: 1.0, traits: &[], range: [0.005, MOST], about: "a bed's walls above the hull" },
    NumberDef { name: "cabin_share", unit: Unit::Ratio, share: 0.1163, exponent: 0.0, traits: &[], range: [0.05, 0.8], about: "the cabin's length over the hull's (a ratio: set it by mean)" },
    NumberDef { name: "cabin_place", unit: Unit::Ratio, share: 0.093, exponent: 0.0, traits: &[], range: [0.0001, 1.0], about: "where the cabin sits along the hull's free length, 0 at the back, 1 at the front (a ratio: set it by mean)" },
    NumberDef { name: "steer_lock", unit: Unit::Degree, share: 8.14, exponent: 0.0, traits: &[], range: [0.01, MAX_LOCK], about: "the steering's lock, at a virtual wheel on the centreline (the inner wheel turns more; an angle: set it by mean)" },
];

/// Three of the recipe's steps: what every relation keeps between two faces.
const GAP: f64 = 0.0003;

/// The relations its geometry needs (the module's notes), listed so that a yield only helps the
/// relations after it: the track up first (which the hull's width and the wheelbase then
/// follow), the deck up, the spread up, the wheelbase up, the cabin up.
static RELATIONS: [RelationDef; 8] = [
    RelationDef { name: "frame_clears_wheels", terms: &[("track", 0.4), ("wheel_radius", -1.0), ("wheel_width", -0.5)], margin: GAP, yields: "track", about: "the frame (0.2 of the track wide) stays clear of the wheels' inner sides however they steer (a steered wheel sweeps within r + w/2 of its centre)" },
    RelationDef { name: "frame_inside_hull", terms: &[("hull_width", 1.0), ("track", -0.2)], margin: GAP, yields: "hull_width", about: "the frame's sides stay inside the hull's" },
    RelationDef { name: "wheels_under_hull", terms: &[("deck_height", 1.0), ("wheel_radius", -2.0)], margin: GAP, yields: "deck_height", about: "the hull's underside is above the tyres' tops" },
    RelationDef { name: "frame_has_depth", terms: &[("deck_height", 1.0), ("clearance", -1.0)], margin: GAP, yields: "deck_height", about: "the frame's underside is below the hull's" },
    RelationDef { name: "axles_apart_in_group", terms: &[("axle_spread", 1.0), ("wheel_radius", -2.0), ("wheel_width", -1.0)], margin: GAP, yields: "axle_spread", about: "two axles of a group keep their wheels apart, steered or not" },
    RelationDef { name: "groups_apart", terms: &[("wheelbase", 1.0), ("wheel_radius", -2.0), ("wheel_width", -1.0)], margin: GAP, yields: "wheelbase", about: "the front group's last wheels and the rear group's first stay apart, steered or not" },
    RelationDef { name: "turns_outside_track", terms: &[("wheelbase", 1.0), ("track", -0.5)], margin: GAP, yields: "wheelbase", about: "the wheelbase is more than half the track, so at a lock of 45 degrees or less the turn's centre stays outside the inner wheel" },
    RelationDef { name: "cabin_above_hull", terms: &[("cabin_height", 1.0), ("hull_depth", -0.05)], margin: 0.001, yields: "cabin_height", about: "the cabin (from 0.05 of the hull's depth inside it) rises a millimetre or more above the hull's top, so a cab's windscreen fits between" },
];

static TRAITS: [TraitDef; 3] = [
    TraitDef { name: "width", spread: 0.03, about: "the track and the hull's width together" },
    TraitDef { name: "height", spread: 0.03, about: "the clearance, the hull's depth and the cabin's height together" },
    TraitDef { name: "wheels", spread: 0.04, about: "the wheels' radius and width, and the deck above them, together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "hull", hint: "#8a3a2e", about: "the hull, the cab and a bed's walls" },
    RoleDef { name: "panel", hint: "#5a5e62", about: "the frame, the axles, the hubs and the marks on the wheels' rims" },
    RoleDef { name: "glass", hint: "#9cb4c4", about: "the cabin" },
    RoleDef { name: "tyre", hint: "#26262a", about: "the tyres" },
];

static OPTIONS: [OptionDef; 3] = [
    OptionDef { name: "axles", values: &["two", "three", "four"], default: "two", about: "how many axles: two; three (one in front, a rear tandem); four (a front pair and a rear tandem)" },
    OptionDef { name: "steering", values: &["front", "none"], default: "front", about: "whether the front axle (the front pair with four) steers" },
    OptionDef { name: "top", values: &["cabin", "bed", "cab_bed", "none"], default: "cabin", about: "what is on the hull: a cabin, a walled bed, a cab at the front before a walled bed, or nothing" },
];

static MOTIONS: [MotionDef; 2] = [
    MotionDef { name: "roll", generator: "mechanism", patterns: &[], presets: &[], froude: true, about: "one turn of the wheels, rolling without slipping, at a Froude number on the wheel's radius (v² = Fr·g·r)" },
    MotionDef { name: "steer", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "the steered wheels lock to lock by Ackermann's geometry, standing" },
];

/// One axle: its place (z), its number from the front and whether it steers.
struct Axle {
    z: f64,
    k: usize,
    steers: bool,
}

impl Plan for Wheeled {
    fn name(&self) -> &'static str {
        "wheeled"
    }
    fn about(&self) -> &'static str {
        "a rigid body on two to four axles: carts, cars, trucks (rolling and steering by geometry)"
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
        let (g, sp, t, r, ww) = (n("wheelbase"), n("axle_spread"), n("track"), n("wheel_radius"), n("wheel_width"));
        let (c, d, h, b) = (n("clearance"), n("deck_height"), n("hull_depth"), n("hull_width"));
        let (of, or, ch, wh) = (n("front_overhang"), n("rear_overhang"), n("cabin_height"), n("wall_height"));
        let (share, place, lock) = (n("cabin_share"), n("cabin_place"), n("steer_lock"));
        let steering = s.option("steering") == "front";
        // The axles from the front, centred on the middle of their span.
        let groups: (usize, usize) = match s.option("axles") {
            "three" => (1, 2),
            "four" => (2, 2),
            _ => (1, 1),
        };
        let span = g + sp * ((groups.0 - 1) + (groups.1 - 1)) as f64;
        let mut axles = Vec::new();
        let mut z = span / 2.0;
        for k in 0..groups.0 + groups.1 {
            if k == groups.0 {
                z -= g - sp;
            }
            axles.push(Axle { z, k: k + 1, steers: steering && k < groups.0 });
            z -= sp;
        }
        let (front, rear) = (axles[0].z, axles[axles.len() - 1].z);
        // The turn's centre is on the rear group's middle line; the lock is read at the front
        // group's middle.
        let rear_mid = (axles[groups.0].z + rear) / 2.0;
        let front_mid = (front + axles[groups.0 - 1].z) / 2.0;
        let (z0, z1) = (rear - or, front + of);
        let lh = z1 - z0;

        w.bone("root", None, [0.0; 3], Some([0.0, 0.1 * r, 0.0]));
        w.bone("body", Some("root"), [0.0, d, 0.0], Some([0.0, d, z1]));
        w.block("hull", "hull", "body", [b, h, lh], [0.0, d, (z0 + z1) / 2.0])?;
        // The frame: between the wheels, from inside the hull's back to inside its front.
        let (f0, f1) = (rear - 0.5 * or, front + 0.5 * of);
        w.block("frame", "panel", "body", [0.2 * t, d + 0.25 * h - c, f1 - f0], [0.0, c, (f0 + f1) / 2.0])?;
        let top = s.option("top");
        let hull_top = d + h;
        if top == "cabin" || top == "cab_bed" {
            let at = if top == "cab_bed" { 1.0 } else { place };
            let c0 = z0 + lh * (0.02 + at * (0.96 - share));
            let cl = share * lh;
            let role = if top == "cab_bed" { "hull" } else { "glass" };
            w.block("cabin", role, "body", [0.84 * b, ch, cl], [0.0, d + 0.95 * h, c0 + cl / 2.0])?;
            if top == "cab_bed" {
                // The cab's windscreen: glass on its front face, proud of it.
                // (Between 0.35 and 0.65 of the cab's height above the hull, which the relation
                // keeps at least a millimetre; through the cab's front face, 0.01 of the hull's
                // length either side of it.)
                let e = ch - 0.05 * h;
                w.block("windscreen", "glass", "body", [0.7 * b, 0.3 * e, 0.02 * lh], [0.0, hull_top + 0.35 * e, c0 + cl])?;
                walls(w, b, d, h, wh, z0 + 0.02 * lh, c0 - 0.02 * lh, lh)?;
            }
        } else if top == "bed" {
            walls(w, b, d, h, wh, z0 + 0.02 * lh, z1 - 0.02 * lh, lh)?;
        }
        for a in &axles {
            // The axle: a bar from inside one wheel to inside the other.
            let half = t / 2.0 - 0.25 * ww;
            w.part(&format!("axle_{}", a.k), "panel", "root", cylinder(0.1 * r, 2.0 * half, AXLE_SIDES), ops_along_x([-half, r, a.z], AXLE_SIDES))?;
            for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
                let centre = [sx * t / 2.0, r, a.z];
                let wheel = format!("wheel_{}{side}", a.k);
                let parent = if a.steers {
                    let k = format!("knuckle_{}{side}", a.k);
                    w.bone(&k, Some("root"), centre, Some([centre[0] + sx * 0.5 * ww, r, a.z]));
                    k
                } else {
                    "root".to_string()
                };
                w.bone(&wheel, Some(&parent), centre, Some([centre[0] + sx * 0.5 * ww, r, a.z]));
                // The tyre, the hub proud of its outer face, and a mark near the rim's top so
                // that turning can be seen.
                w.part(&format!("tyre_{}{side}", a.k), "tyre", &wheel, cylinder(r, ww, TYRE_SIDES), ops_along_x([centre[0] - 0.5 * ww, r, a.z], TYRE_SIDES))?;
                let hub_in = if sx > 0.0 { centre[0] - 0.3 * ww } else { centre[0] - 0.62 * ww };
                w.part(&format!("hub_{}{side}", a.k), "panel", &wheel, cylinder(0.5 * r, 0.92 * ww, HUB_SIDES), ops_along_x([hub_in, r, a.z], HUB_SIDES))?;
                w.block(&format!("mark_{}{side}", a.k), "panel", &wheel, [0.16 * ww, 0.14 * r, 0.14 * r], [centre[0] + sx * 0.48 * ww, 1.68 * r, a.z])?;
            }
        }
        w.fact("length_built", lh, "m");
        w.fact("height_built", hull_top + if top == "cabin" || top == "cab_bed" { ch - 0.05 * h } else if top == "none" { 0.0 } else { wh }, "m");
        w.fact("wheelbase_to_centres", front_mid - rear_mid, "m");
        w.fact("wheel_circumference", std::f64::consts::TAU * r, "m");

        let wheels: Vec<Json> = axles
            .iter()
            .flat_map(|a| ["l", "r"].map(|side| Json::obj([("bone", Json::from(format!("wheel_{}{side}", a.k))), ("radius", m(r))])))
            .collect();
        for def in &MOTIONS {
            let Some(motion) = w.motion(def.name) else { continue };
            match def.name {
                "roll" => {
                    let fr = motion.froude.unwrap_or(1.0);
                    let speed = (fr * G * r).sqrt();
                    // The rig's bones: root, body, a wheel on each side of each axle and a
                    // knuckle above each steered one.
                    let bones = 2 + axles.iter().map(|a| if a.steers { 4 } else { 2 }).sum::<usize>() as u64;
                    let longest = 60.0f64.min((CLIP_WORK / bones - 1) as f64 / 30.0);
                    let natural = std::f64::consts::TAU * r / speed;
                    let duration = crate::draw::round(natural.clamp(0.05, longest), Unit::Ratio);
                    // The speed made, where the roll's length is held at the anim library's
                    // longest or shortest: the note says what was asked and what was made.
                    let made = std::f64::consts::TAU * r / duration;
                    let slowed = if natural > longest {
                        format!(" (made {made:.3} m/s, sped up: {duration} s is the longest roll the anim library generates for {bones} bones)")
                    } else if natural < 0.05 {
                        format!(" (made {made:.3} m/s, slowed: 0.05 s is the shortest roll the anim library generates)")
                    } else {
                        String::new()
                    };
                    // Keyed by the turn: the roll is one turn of every wheel (they share one
                    // radius), and the anim library's default keys a clip 48 times at most
                    // DEFAULT_RATE_MOST a second, which keys a roll shorter than 0.4 s under
                    // KEYS_A_TURN a turn. Such a roll says its rate.
                    let rate = keys_a_turn_rate(duration);
                    let keyed = match rate {
                        Some(hz) => format!("; keyed {hz} a second, {KEYS_A_TURN} keys a turn"),
                        None => String::new(),
                    };
                    let mut clip = vec![
                        ("name", Json::from("roll")),
                        ("kind", Json::from("mechanism")),
                        ("duration", Json::from(duration)),
                        ("note", Json::from(format!("one turn of the wheels at Froude {fr} on their radius: {speed:.3} m/s; each turns by the distance over its radius (no slip){slowed}{keyed}"))),
                        ("wheels", Json::Arr(wheels.clone())),
                    ];
                    if let Some(hz) = rate {
                        clip.push(("rate", Json::from(hz)));
                    }
                    w.clip(Json::obj(clip));
                }
                _ => {
                    if !steering {
                        return Err(Error::new("unknown_name", "motion.steer", "this kind's steering is none: it has no steer clip"));
                    }
                    let knuckles = axles.iter().filter(|a| a.steers).flat_map(|a| ["l", "r"].map(|side| Json::from(format!("knuckle_{}{side}", a.k))));
                    w.clip(Json::obj([
                        ("name", Json::from("steer")),
                        ("kind", Json::from("mechanism")),
                        ("duration", Json::from(4.0)),
                        ("note", Json::from("lock to lock by Ackermann's geometry: each steered wheel's axle points at one centre on the rear axle's line")),
                        ("steer", Json::obj([("deg", Json::from(crate::draw::round(lock, Unit::Degree))), ("cycles", Json::from(1)), ("centre", m(rear_mid)), ("reference", m(front_mid)), ("knuckles", Json::arr(knuckles))])),
                    ]));
                }
            }
        }
        Ok(())
    }
}

/// A bed's four walls on the hull's top, from `b0` to `b1` along it: the sides 0.02 of the
/// hull's width inside its sides, the ends between them, lower and 0.02 of the hull's length
/// inside the sides' ends, so that no two faces meet.
#[allow(clippy::too_many_arguments)]
fn walls(w: &mut Writing, b: f64, d: f64, h: f64, wh: f64, b0: f64, b1: f64, lh: f64) -> Result<(), Error> {
    let len = b1 - b0;
    for (name, sx) in [("wall_l", 1.0), ("wall_r", -1.0)] {
        w.block(name, "hull", "body", [0.04 * b, 0.05 * h + wh, len], [sx * 0.46 * b, d + 0.95 * h, (b0 + b1) / 2.0])?;
    }
    for (name, z) in [("wall_back", b0 + 0.03 * lh), ("wall_front", b1 - 0.03 * lh)] {
        w.block(name, "hull", "body", [0.92 * b, 0.03 * h + 0.9 * wh, 0.02 * lh], [0.0, d + 0.97 * h, z])?;
    }
    Ok(())
}

/// A cylinder of the modeller (along Y, standing on y = 0).
fn cylinder(radius: f64, length: f64, sides: u32) -> Json {
    Json::obj([("op", Json::from("cylinder")), ("radius", m(radius)), ("height", m(length)), ("sides", Json::from(sides))])
}

/// A cylinder laid along X with its axis through `at` and its inner end at `at.x`: turned half a
/// side about its own axis (so a vertex is at its bottom: the wheel stands on it), then laid
/// down, then moved.
fn ops_along_x(at: [f64; 3], sides: u32) -> Vec<Json> {
    vec![
        Json::obj([("op", Json::from("rotate")), ("deg", Json::arr([Json::from(0.0), Json::from(180.0 / f64::from(sides)), Json::from(0.0)]))]),
        Json::obj([("op", Json::from("rotate")), ("deg", Json::arr([Json::from(0.0), Json::from(0.0), Json::from(-90.0)]))]),
        Json::obj([("op", Json::from("move")), ("by", v3(at))]),
    ]
}
