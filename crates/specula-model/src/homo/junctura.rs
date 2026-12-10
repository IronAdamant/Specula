//! A person's skin widths, read on its own field (`junctura`, a joint): FABRICA.md, "The skin
//! bound to the bones, derived", section 5's build item 2. Two things the skin's rule
//! ([`crate::cutis`]) is given for a person and does not read itself:
//!
//! - **the map** from the person's parts to the rig's bones (section 1, "The rig a person
//!   gets"): the figure's eighteen ([`crate::figure::BONES`]), every part to the bone of its own
//!   name except `clavicle_*` → `chest` and `sole_*` → `foot_*`; a swell goes with the bone it
//!   sits on ([`rig_map`]);
//! - **each joint's skin width `κ_j`** (section 2, "The skin widths, read on the field", steps 1
//!   to 5 as review 9 corrected them, C5 to C9): read at the knees, the elbows and the wrists on
//!   the person's field at its design bend, and **named as estimates, not read**, at the hips,
//!   the shoulders, the neck, the trunk's joints and the ankles, where the reading's premise (two
//!   outlines along one line meeting end to end) fails (the lead's decision of 2026-12-06,
//!   review 9's option (a)). A node's width `κ_b` is the greatest of its joints' ([`widths`]).
//!
//! **The reading** at a joint (the child bone's head `p` in the rig, its direction `d`): eight
//! directions square to `d`; on each, for `y` from −0.2 m to 0.2 m in steps of 0.5 mm, the first
//! exit of the whole field from the axis point outward (2 mm steps, at most 200, then 40
//! bisections); the first crossing of the parent's outline (`y ≤ 0`) with the child's turned by
//! the design bend; C2's width from the values on both sides of the crossing; C1's, by the
//! model's `det J` on the read line, found by bisection between C2's and the cap (0.4 m), the cap
//! tested first; the greatest of the eight raised by the chord margin `(L_U + L_V) δ`; then C1
//! and C2 checked again at that width in every direction. A direction with no crossing, a gap
//! (a sample dropped: no exit within the march's cap, or its axis point outside) inside the
//! crossing's interval or the ramp, C2 past the cap, C1 failing at the cap or at the final width
//! makes the joint **not read**, named with its reason; its width is then the estimate of section
//! 3 (`ρ(θ) r`), named so. A reading that completes is **marked suspect** ([`Suspect`]) where its
//! final width is past the cap, or where C1 holds on its samples at a width more than 1 mm below
//! the one its bisection found (a scan of a 1 mm grid from `κ_C2`, no field read): a marked joint
//! is not read either, and takes the same estimate, named with the marks and their numbers. A
//! mark, not a rule (the text item is the lead's). Deterministic (fixed samples, `f64`, the parts' order); bounded: at
//! most 8 × 801 × (200 + 40) evaluations of the whole field a joint read, and 42 bisection steps
//! of 8 × 800 rule tests each. A pure function of the person, charged to its build.
//!
//! **What is proved and what is not** (FABRICA section 2 and section 6): C2 is a necessary
//! condition (both sides read: a choice), C1 is the round limb's formula applied to the read
//! line (a check, not a proof), the curve between samples is not proved near its chord, the
//! greatest of eight directions is an estimate (C9), and nothing is derived where the widths are
//! named estimates.

use specula_core::Json;

use super::{Field, Homo};
use crate::caro::Flesh;
use crate::cutis::{self, CutisError, Tree};
use crate::dmath;
use crate::figure;

/// The rig's bones (FABRICA section 1: the figure's eighteen), parents first.
pub const RIG: [(&str, Option<&str>); 18] = figure::BONES;

/// The samples' step along the joint's line, metres (section 2, step 1: `Δ`).
pub const STEP: f64 = 0.0005;
/// Samples each side of the joint (`y` from `−0.2` to `0.2` m: 801 in all).
pub const SAMPLES_EACH_SIDE: i32 = 400;
/// The march outward from the axis, metres a step.
pub const MARCH_STEP: f64 = 0.002;
/// The most march steps (0.4 m, the probe's cap; the hip's surface lies 263 mm out).
pub const MARCH_STEPS: u32 = 200;
/// Bisections of the surface point, and of the width.
pub const BISECTIONS: u32 = 40;
/// The widest width the reading tries, metres (section 2, step 4).
pub const CAP: f64 = 0.4;
/// Directions about a joint's line.
pub const DIRECTIONS: usize = 8;

/// `ρ(θ)`, the least `κ/r` of a round limb at a straight joint (FABRICA section 3's table, T2:
/// `max(C1 probe, sec(θ/2) − 1)`): 0.087 at 30 degrees and 0.189 at 60 (the C1 probe's), and
/// `sec(45°) − 1 = √2 − 1` at 90 (the bound). `None` for a bend the table has no row for.
pub fn rho(bend_deg: f64) -> Option<f64> {
    if bend_deg == 30.0 {
        Some(0.087)
    } else if bend_deg == 60.0 {
        Some(0.189)
    } else if bend_deg == 90.0 {
        Some(std::f64::consts::SQRT_2 - 1.0)
    } else {
        None
    }
}

/// How a joint's width is had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// Read on the field (section 2, steps 1 to 5); `ρ(θ) r` of the parent's station at the
    /// joint where it cannot be.
    Read,
    /// Not read: `ρ(θ)` times this girth of the body as a circle (section 2, "Where the reading
    /// does not hold": the thigh's at the hip, the flexed biceps' at the shoulder).
    Girth(&'static str),
    /// Not read: `ρ(θ) r`, `r` the greater half size of the parent's station at the joint (the
    /// trunk's joints, the neck's and the ankle's).
    Station,
}

/// One joint of the rig: its name, its parent and child bones (names in [`RIG`]), its design bend
/// and how its width is had, with the reason it is not read where it is not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointDef {
    pub name: &'static str,
    pub parent: &'static str,
    pub child: &'static str,
    /// The design bend `θ_j`, degrees: an engine's estimate (section 2).
    pub bend_deg: f64,
    pub how: How,
    /// Why it is not read (empty for a joint read).
    pub why_not: &'static str,
}

const HIP: &str = "not read (the lead's decision, FABRICA section 2, review 9's option (a)): along the thigh's line the parent's surface is the trunk's flank, 80 to 263 mm out, not an outline coaxial with the thigh's";
const SHOULDER: &str = "not read (the lead's decision, FABRICA section 2, review 9's option (a)): the upper arm's line meets the chest wall or nothing";
const NECK: &str = "not read (the lead's decision, FABRICA section 2, review 9's option (a)): the head's outline steps from the neck's at the jaw and the occiput, and C1 blows up on the step";
const TRUNK: &str = "not read (FABRICA section 2, \"Where the reading does not hold\", and section 6): a joint of the trunk, bent or branched at rest; nothing is derived for it";
const ANKLE: &str = "not read (FABRICA section 2, \"Where the reading does not hold\", and section 6): the ankle, bent at rest; nothing is derived for it";

const fn read(name: &'static str, parent: &'static str, child: &'static str, bend_deg: f64) -> JointDef {
    JointDef { name, parent, child, bend_deg, how: How::Read, why_not: "" }
}

const fn named(name: &'static str, parent: &'static str, child: &'static str, bend_deg: f64, how: How, why_not: &'static str) -> JointDef {
    JointDef { name, parent, child, bend_deg, how, why_not }
}

/// The rig's joints (every bone of [`RIG`] but the root and the hips is a joint's child): the
/// knees, the elbows and the wrists read; the rest named as estimates.
pub const JOINTS: [JointDef; 16] = [
    read("knee_l", "thigh_l", "shin_l", 90.0),
    read("knee_r", "thigh_r", "shin_r", 90.0),
    read("elbow_l", "upperarm_l", "forearm_l", 90.0),
    read("elbow_r", "upperarm_r", "forearm_r", 90.0),
    read("wrist_l", "forearm_l", "hand_l", 60.0),
    read("wrist_r", "forearm_r", "hand_r", 60.0),
    named("hip_l", "hips", "thigh_l", 90.0, How::Girth("thigh_circumference"), HIP),
    named("hip_r", "hips", "thigh_r", 90.0, How::Girth("thigh_circumference"), HIP),
    named("shoulder_l", "chest", "upperarm_l", 90.0, How::Girth("biceps_circumference_flexed"), SHOULDER),
    named("shoulder_r", "chest", "upperarm_r", 90.0, How::Girth("biceps_circumference_flexed"), SHOULDER),
    named("lumbar", "hips", "spine", 30.0, How::Station, TRUNK),
    named("thorax", "spine", "chest", 30.0, How::Station, TRUNK),
    named("neck root", "chest", "neck", 30.0, How::Station, TRUNK),
    named("neck to head", "neck", "head", 30.0, How::Station, NECK),
    named("ankle_l", "shin_l", "foot_l", 60.0, How::Station, ANKLE),
    named("ankle_r", "shin_r", "foot_r", 60.0, How::Station, ANKLE),
];

/// Why a person's widths were not made.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A part whose bone has no rig bone: the bone's name.
    Unmapped(String),
    /// A joint's bone is not in the rig, or not the person's.
    NoBone(&'static str),
    /// The rule's tree refused the widths.
    Tree(CutisError),
    /// A joint's estimate asks for a girth the body does not have: the dimension's name.
    NoDimension(&'static str),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Unmapped(n) => write!(f, "junctura: the part on bone `{n}` has no rig bone"),
            Refused::NoBone(n) => write!(f, "junctura: no bone `{n}`"),
            Refused::NoDimension(n) => write!(f, "junctura: the body has no dimension `{n}`"),
            Refused::Tree(e) => write!(f, "junctura: {e}"),
        }
    }
}

impl std::error::Error for Refused {}

fn rig_index(name: &str) -> Option<usize> {
    RIG.iter().position(|(n, _)| *n == name)
}

/// The rig bone a person's bone's flesh goes to (FABRICA section 1): its own name's, except
/// `clavicle_*` → `chest` and `sole_*` → `foot_*`; `None` for a name the rig does not know.
pub fn rig_bone_of(name: &str) -> Option<usize> {
    let to = if name.starts_with("clavicle_") {
        "chest".to_owned()
    } else if let Some(side) = name.strip_prefix("sole_") {
        format!("foot_{side}")
    } else {
        name.to_owned()
    };
    rig_index(&to).filter(|&b| b != 0)
}

/// Each part of a person's field to its rig bone (an index in [`RIG`]): by the name of the bone
/// it belongs to ([`Flesh::part_data`]: a swell's is the bone it sits on). Refused: a part on a
/// bone the rig does not know, or on the root.
pub fn rig_map(field: &Field) -> Result<Vec<usize>, Refused> {
    map_of(field.flesh(), &field.names)
}

fn map_of(flesh: &Flesh, names: &[String]) -> Result<Vec<usize>, Refused> {
    (0..flesh.parts())
        .map(|i| {
            let bone = flesh.part_data(i).bone;
            let name = names.get(bone).map_or("", String::as_str);
            rig_bone_of(name).ok_or_else(|| Refused::Unmapped(name.to_owned()))
        })
        .collect()
}

/// One direction's reading (section 2, steps 1 to 4), lengths in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Direction {
    /// Which of the eight (`45° k` from `s₁` toward `s₂`).
    pub k: usize,
    /// The surface's distance from the axis at the joint (`a(0)`; NaN with no sample there).
    pub radius: f64,
    /// The crossing: `y_p < 0` on the parent, `y_c > 0` on the child.
    pub crossing: (f64, f64),
    /// C2's requirement on the parent's side (`max (V − U)` over `y_p ≤ y ≤ 0`) and on the
    /// child's (`max (U − V)` over `0 ≤ y ≤ y_c`).
    pub c2: (f64, f64),
    /// The width found by bisection in `[κ_C2, cap]` at which C1 holds.
    pub width: f64,
    /// The least width of the grid `κ_C2 + i mm` at which C1 holds on the same samples, where it
    /// lies more than [`LEAST_SLACK`] below [`Direction::width`]: the bisection did not find the
    /// least width (C1 is not monotone in `κ` on this line). `None` otherwise.
    pub least: Option<f64>,
    /// The longest step between consecutive surface points of the window the readings use (the
    /// crossing's interval and the ramp at the greatest of the eight).
    pub delta: f64,
    /// The longest step between consecutive surface points (no gap between them) anywhere on the
    /// line: an instrument the reading does not use. A step far above the samples' 0.5 mm is the
    /// line passing to another surface between two samples, which the text does not name (the
    /// lead's text item of 2026-12-10; FABRICA section 2's step 1 names only dropped samples).
    pub longest_anywhere: f64,
    /// Samples kept (of 801).
    pub samples: usize,
}

/// Why a joint the reading was asked for is not read.
#[derive(Clone, Debug, PartialEq)]
pub enum NotRead {
    /// No crossing of the two outlines in this direction.
    NoCrossing { k: usize },
    /// A gap (a dropped sample) inside the crossing's interval or the ramp, at this `y`.
    Gap { k: usize, y: f64 },
    /// C2 asks more than the cap.
    C2PastCap { k: usize, needs: f64 },
    /// C1 fails at the cap.
    C1AtCap { k: usize },
    /// C2 fails at the final width in this direction (C6's re-check).
    C2AtFinal { k: usize },
    /// C1 fails at the final width in this direction (C6's re-check).
    C1AtFinal { k: usize },
    /// A gap in the ramp at the final width.
    GapAtFinal { k: usize, y: f64 },
}

impl std::fmt::Display for NotRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotRead::NoCrossing { k } => write!(f, "no crossing in direction {k}"),
            NotRead::Gap { k, y } => write!(f, "a gap at y = {:.1} mm in direction {k}", y * 1e3),
            NotRead::C2PastCap { k, needs } => write!(f, "C2 asks {:.1} mm, past the cap, in direction {k}", needs * 1e3),
            NotRead::C1AtCap { k } => write!(f, "C1 holds at no width up to the cap in direction {k}"),
            NotRead::C2AtFinal { k } => write!(f, "C2 fails at the final width in direction {k}"),
            NotRead::C1AtFinal { k } => write!(f, "C1 fails at the final width in direction {k}"),
            NotRead::GapAtFinal { k, y } => write!(f, "a gap at y = {:.1} mm in the ramp at the final width, direction {k}", y * 1e3),
        }
    }
}

/// The grid step of the scan for a lesser width at which C1 holds ([`Direction::least`]), metres.
pub const LEAST_STEP: f64 = 0.001;
/// The scan's most grid widths (`CAP / LEAST_STEP`).
pub const LEAST_WIDTHS: u32 = 400;
/// How far below the found width a grid width at which C1 holds must lie to mark the reading
/// ([`Suspect::NotLeast`]), metres.
pub const LEAST_SLACK: f64 = 0.001;

/// A mark on a reading that otherwise completed: the reading is suspect and its width is not used
/// (the joint takes the estimate a failed reading takes). A mark, not a rule: the text item on
/// a read line that passes to another surface, and on a C1 that is not monotone in `κ`, is the
/// lead's (FABRICA section 2, steps 1 and 4).
#[derive(Clone, Debug, PartialEq)]
pub enum Suspect {
    /// The final width (the greatest of eight plus the chord margin) is greater than the
    /// reading's own cap ([`CAP`]).
    PastCap { width: f64, cap: f64 },
    /// In direction `k` the bisection found `found`, but C1 holds on the same samples at the grid
    /// width `least`, more than [`LEAST_SLACK`] below it ([`Direction::least`]).
    NotLeast { k: usize, found: f64, least: f64 },
}

impl Suspect {
    /// The flag's name, as the answer writes it.
    pub fn name(&self) -> &'static str {
        match self {
            Suspect::PastCap { .. } => "past_cap",
            Suspect::NotLeast { .. } => "not_least",
        }
    }
}

impl std::fmt::Display for Suspect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Suspect::PastCap { width, cap } => write!(f, "past the cap: the width read, {:.3} mm, is greater than the reading's cap of {:.1} mm", width * 1e3, cap * 1e3),
            Suspect::NotLeast { k, found, least } => {
                write!(f, "not the least: in direction {k} the bisection found {:.3} mm, but C1 holds at {:.3} mm", found * 1e3, least * 1e3)
            }
        }
    }
}

/// A reading that completed and was marked ([`Suspect`]): its flags and what it came to, kept
/// for the instruments and never used as a width.
#[derive(Clone, Debug, PartialEq)]
pub struct Suspected {
    pub flags: Vec<Suspect>,
    /// The width the reading came to (the greatest of eight plus the chord margin), metres.
    pub width: f64,
    pub greatest: f64,
    pub chord: f64,
    /// `δ`, the longest step of the window ([`Status::Read`]'s).
    pub delta: f64,
    pub directions: Vec<Direction>,
}

/// How a joint's width was had.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Read on the field.
    Read {
        directions: Vec<Direction>,
        /// The greatest of the eight directions' widths, before the chord margin.
        greatest: f64,
        /// The chord margin `(L_U + L_V) δ`.
        chord: f64,
        /// The greatest `L` of the parent bone's parts, and of the child subtree's.
        lips: (f64, f64),
        /// `δ`, the longest step between consecutive surface points of the window the chord
        /// margin uses (the greatest of the directions' [`Direction::delta`]); a number, with no
        /// threshold on it.
        delta: f64,
    },
    /// An estimate: why not read, and what it is.
    Estimate {
        /// Why it is not read: the text's reason, the reading's own refusal, or its marks.
        why: String,
        /// The reading's refusal where the reading was asked for and failed.
        refused: Option<NotRead>,
        /// The reading's marks where the reading completed and was marked suspect.
        suspect: Option<Suspected>,
        /// What the estimate is: `ρ(θ)` times this radius, metres.
        radius: f64,
        /// Where the radius comes from.
        from: String,
    },
}

/// One joint's width.
#[derive(Clone, Debug, PartialEq)]
pub struct JointWidth {
    pub def: JointDef,
    /// `κ_j`, metres.
    pub width: f64,
    pub status: Status,
}

impl JointWidth {
    /// Whether the width was read on the field (a reading marked suspect is not).
    pub fn read(&self) -> bool {
        matches!(self.status, Status::Read { .. })
    }

    /// The reading's marks, where it completed and was marked suspect.
    pub fn suspect(&self) -> Option<&Suspected> {
        match &self.status {
            Status::Estimate { suspect, .. } => suspect.as_ref(),
            Status::Read { .. } => None,
        }
    }

    /// The directions read: a read joint's, or a suspect reading's (kept as instruments).
    pub fn directions(&self) -> Option<&[Direction]> {
        match &self.status {
            Status::Read { directions, .. } => Some(directions.as_slice()),
            Status::Estimate { suspect, .. } => suspect.as_ref().map(|s| s.directions.as_slice()),
        }
    }

    /// Per direction, C2's margin: the width less each side's requirement (parent, child).
    pub fn c2_margins(&self) -> Vec<(usize, f64, f64)> {
        match &self.status {
            Status::Read { directions, .. } => directions.iter().map(|d| (d.k, self.width - d.c2.0, self.width - d.c2.1)).collect(),
            Status::Estimate { .. } => Vec::new(),
        }
    }
}

/// A person's skin widths: every joint's, each rig bone's (`κ_b`, the greatest of the joints it
/// is the parent of; 0 where it is no joint's parent), the sibling width `K` and the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Widths {
    pub joints: Vec<JointWidth>,
    /// `κ_b` for each bone of [`RIG`], metres.
    pub nodes: Vec<f64>,
    /// The sibling width `K` (the body's join width, [`Homo::smooth`]).
    pub sibling: f64,
    /// Each part's rig bone ([`rig_map`]).
    pub map: Vec<usize>,
}

impl Widths {
    /// The rule's tree ([`cutis::Tree`]) of the rig with these widths.
    pub fn tree(&self) -> Result<Tree, Refused> {
        let parents: Vec<Option<usize>> = RIG.iter().map(|(_, p)| p.and_then(rig_index)).collect();
        Tree::new(&parents, &self.nodes, self.sibling).map_err(Refused::Tree)
    }

    /// The joint named `name`.
    pub fn joint(&self, name: &str) -> Option<&JointWidth> {
        self.joints.iter().find(|j| j.def.name == name)
    }

    /// The widths as a build's answer writes them: each joint's width in millimetres, read or
    /// named as an estimate with its reason (a suspect reading with its flags and their numbers,
    /// and what it came to); each node's; the sibling width; the rule's bound in the values `C`
    /// ([`Tree::values_bound`]). Bounded: 16 joints, 8 directions each, at most 9 flags a joint,
    /// 18 nodes.
    pub fn answer(&self) -> Json {
        let mm = |m: f64| Json::from(dmath::round_f64(m * 1e4) / 10.0);
        let joints = self.joints.iter().map(|j| {
            let mut f = vec![("joint", Json::from(j.def.name)), ("parent", Json::from(j.def.parent)), ("child", Json::from(j.def.child)), ("bend_deg", Json::from(j.def.bend_deg)), ("width_mm", mm(j.width))];
            match &j.status {
                Status::Read { directions, greatest, chord, delta, .. } => {
                    f.push(("read", Json::from(true)));
                    f.push(("greatest_of_eight_mm", mm(*greatest)));
                    f.push(("chord_margin_mm", mm(*chord)));
                    f.push(("delta_mm", Json::from(dmath::round_f64(delta * 1e6) / 1e3)));
                    f.push(("c2_margins_mm", Json::arr(directions.iter().map(|d| Json::arr([mm(j.width - d.c2.0), mm(j.width - d.c2.1)])))));
                }
                Status::Estimate { why, radius, from, suspect, .. } => {
                    f.push(("read", Json::from(false)));
                    if let Some(s) = suspect {
                        let flags = s.flags.iter().map(|flag| match flag {
                            Suspect::PastCap { width, cap } => Json::obj([("flag", Json::from(flag.name())), ("width_mm", mm(*width)), ("cap_mm", mm(*cap))]),
                            Suspect::NotLeast { k, found, least } => Json::obj([("flag", Json::from(flag.name())), ("direction", Json::from(*k as f64)), ("found_mm", mm(*found)), ("least_mm", mm(*least))]),
                        });
                        f.push(("suspect", Json::arr(flags)));
                        f.push(("read_width_mm", mm(s.width)));
                        f.push(("delta_mm", Json::from(dmath::round_f64(s.delta * 1e6) / 1e3)));
                    }
                    f.push(("estimate", Json::from(format!("rho({}) x {from} ({:.1} mm)", j.def.bend_deg, radius * 1e3))));
                    f.push(("why", Json::from(why.as_str())));
                }
            }
            Json::obj(f)
        });
        let nodes = RIG.iter().zip(&self.nodes).filter(|(_, &w)| w > 0.0).map(|((n, _), &w)| Json::obj([("bone", Json::from(*n)), ("width_mm", mm(w))]));
        let bound = self.tree().ok().and_then(|t| t.values_bound(&self.map).ok());
        Json::obj([("joints", Json::arr(joints)), ("nodes", Json::arr(nodes)), ("sibling_mm", mm(self.sibling)), ("values_bound_per_m", bound.map_or(Json::Null, Json::from))])
    }
}

/// Seeded faults of the reading, for the seeds' tests only.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Faults {
    /// The crossing taken at `∓ r tan(θ/2)` (the round limb's) in place of the read polylines.
    pub crossing_r_tan: bool,
    /// C2 on the child's side only.
    pub c2_one_side: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { crossing_r_tan: false, c2_one_side: false }) };
}

fn faults() -> Faults {
    #[cfg(test)]
    {
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// Runs `f` with the reading's faults set (the seeds' tests).
#[cfg(test)]
pub(crate) fn with_faults<R>(faults: Faults, f: impl FnOnce() -> R) -> R {
    let old = FAULTS.with(|c| c.replace(faults));
    let r = f();
    FAULTS.with(|c| c.set(old));
    r
}

type D3 = [f64; 3];

fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: D3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn f32s(a: D3) -> [f32; 3] {
    a.map(|v| v as f32)
}
fn f64s(a: [f32; 3]) -> D3 {
    a.map(f64::from)
}

/// One sample of a direction's line: its index (`y = j Δ`), its surface point's distance from the
/// axis, the surface point, and the parent bone's own `U` and the child subtree's `V` there.
#[derive(Clone, Copy, Debug)]
struct Sample {
    j: i32,
    a: f64,
    x: D3,
    u: f64,
    v: f64,
}

impl Sample {
    fn y(&self) -> f64 {
        f64::from(self.j) * STEP
    }
    /// The child's share at width `kappa` (section 2, step 3).
    fn w(&self, kappa: f64) -> f64 {
        (0.5 + (self.u - self.v) / (2.0 * kappa)).clamp(0.0, 1.0)
    }
}

/// What a reading needs of the person: the field, which parts are the parent bone's and which the
/// child subtree's.
struct Line<'a> {
    flesh: &'a Flesh,
    own: Vec<usize>,
    subtree: Vec<usize>,
}

impl Line<'_> {
    fn samples(&self, p: D3, d: D3, n: D3) -> Vec<Sample> {
        let inside = |q: D3| self.flesh.whole(f32s(q)) < 0.0;
        let mut out = Vec::new();
        for j in -SAMPLES_EACH_SIDE..=SAMPLES_EACH_SIDE {
            let q0 = add(p, scale(d, f64::from(j) * STEP));
            if !inside(q0) {
                continue;
            }
            let Some(lo) = march(&inside, q0, n) else {
                continue;
            };
            let x = add(q0, scale(n, lo));
            let values = self.flesh.part_values_undivided(f32s(x));
            let least = |set: &[usize]| set.iter().map(|&i| f64::from(values[i].2)).fold(f64::INFINITY, f64::min);
            out.push(Sample { j, a: lo, x, u: least(&self.own), v: least(&self.subtree) });
        }
        out
    }
}

/// The first exit from `q0` (inside) outward along `n` (section 2, step 1): [`MARCH_STEPS`] steps
/// of [`MARCH_STEP`] to the first point outside, then [`BISECTIONS`] bisections; the distance
/// out of the last point inside. `None` with no exit within the march's cap (a dropped sample).
fn march(inside: &impl Fn(D3) -> bool, q0: D3, n: D3) -> Option<f64> {
    let (mut lo, mut hi) = (0.0, 0.0);
    let mut found = false;
    for s in 1..=MARCH_STEPS {
        hi = f64::from(s) * MARCH_STEP;
        if !inside(add(q0, scale(n, hi))) {
            found = true;
            break;
        }
        lo = hi;
    }
    if !found {
        return None;
    }
    for _ in 0..BISECTIONS {
        let m = 0.5 * (lo + hi);
        if inside(add(q0, scale(n, m))) {
            lo = m;
        } else {
            hi = m;
        }
    }
    Some(lo)
}

/// Two segments' crossing: the shares along each, both in `[0, 1]`.
fn crossing(p1: (f64, f64), p2: (f64, f64), q1: (f64, f64), q2: (f64, f64)) -> Option<(f64, f64)> {
    let r = (p2.0 - p1.0, p2.1 - p1.1);
    let s = (q2.0 - q1.0, q2.1 - q1.1);
    let den = r.0 * s.1 - r.1 * s.0;
    if den.abs() < 1e-15 {
        return None;
    }
    let qp = (q1.0 - p1.0, q1.1 - p1.1);
    let t = (qp.0 * s.1 - qp.1 * s.0) / den;
    let u = (qp.0 * r.1 - qp.1 * r.0) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// The first crossing of the parent's outline (`y ≤ 0`) with the child's (`y ≥ 0`) turned by
/// `θ` toward the direction (section 2, step 2): the child's segments taken outward and, for the
/// first that crosses, the parent's segment nearest the joint (C8's tie rule). `(y_p, y_c)`.
fn first_crossing(samples: &[Sample], (sin, cos): (f64, f64)) -> Option<(f64, f64)> {
    let parent: Vec<(f64, f64)> = samples.iter().filter(|s| s.j <= 0).map(|s| (s.y(), s.a)).collect();
    let child: Vec<(f64, f64, f64)> = samples.iter().filter(|s| s.j >= 0).map(|s| (s.y() * cos - s.a * sin, s.y() * sin + s.a * cos, s.y())).collect();
    for c in 0..child.len().saturating_sub(1) {
        for q in (0..parent.len().saturating_sub(1)).rev() {
            if let Some((t, u)) = crossing(parent[q], parent[q + 1], (child[c].0, child[c].1), (child[c + 1].0, child[c + 1].1)) {
                return Some((parent[q].0 + t * (parent[q + 1].0 - parent[q].0), child[c].2 + u * (child[c + 1].2 - child[c].2)));
            }
        }
    }
    None
}

/// C1 on the read ramp at width `kappa` (section 2, step 4): `det J = c(w)² + w′ (−a sin θ −
/// (1 − 2w)(1 − cos θ) y)` positive at every midpoint of consecutive samples (`w′` their
/// difference over `Δ`). Pairs across a gap are not tested here (a gap in the ramp is judged on
/// its own, [`gap_in`]).
fn c1_holds(samples: &[Sample], kappa: f64, (sin, cos): (f64, f64)) -> bool {
    samples.windows(2).all(|p| {
        if p[1].j - p[0].j != 1 {
            return true;
        }
        let (w0, w1) = (p[0].w(kappa), p[1].w(kappa));
        let w = 0.5 * (w0 + w1);
        let slope = (w1 - w0) / STEP;
        let y = 0.5 * (p[0].y() + p[1].y());
        let a = 0.5 * (p[0].a + p[1].a);
        let c2 = 1.0 - 2.0 * w * (1.0 - w) * (1.0 - cos);
        c2 + slope * (-a * sin - (1.0 - 2.0 * w) * (1.0 - cos) * y) > 0.0
    })
}

fn in_ramp(s: &Sample, kappa: f64) -> bool {
    let w = s.w(kappa);
    w > 0.0 && w < 1.0
}

/// A gap (consecutive samples more than one step apart) inside `[y_p, y_c]` or the ramp at
/// `kappa` (the ramp crossing it: either side in it, or the two sides' shares unlike): the first
/// such gap's lower `y`.
fn gap_in(samples: &[Sample], (yp, yc): (f64, f64), kappa: f64) -> Option<f64> {
    samples.windows(2).find(|p| p[1].j - p[0].j > 1 && ((p[0].y() < yc && p[1].y() > yp) || in_ramp(&p[0], kappa) || in_ramp(&p[1], kappa) || p[0].w(kappa) != p[1].w(kappa))).map(|p| p[0].y())
}

/// What one direction gives before the final width is known.
struct Partial {
    dir: Direction,
    samples: Vec<Sample>,
}

fn read_direction(line: &Line, p: D3, d: D3, n: D3, k: usize, bend: (f64, f64), tan_half: f64) -> Result<Partial, NotRead> {
    read_samples(line.samples(p, d, n), k, bend, tan_half)
}

/// The width C1's bisection finds (section 2, step 4): 40 bisections in `[from, cap]`, the cap
/// tested first by the caller; the upper end, at which C1 holds.
fn c1_width(samples: &[Sample], from: f64, bend: (f64, f64)) -> f64 {
    let (mut lo, mut hi) = (from, CAP);
    for _ in 0..BISECTIONS {
        let m = 0.5 * (lo + hi);
        if c1_holds(samples, m, bend) {
            hi = m;
        } else {
            lo = m;
        }
    }
    hi
}

/// The least width of the grid `from + i` [`LEAST_STEP`] at which C1 holds on these samples,
/// where it lies more than [`LEAST_SLACK`] below `found` ([`Direction::least`]); `None` where no
/// such width does. No field is read: C1 is tested on the samples already read, at most
/// `CAP / LEAST_STEP` widths.
fn least_c1(samples: &[Sample], from: f64, found: f64, bend: (f64, f64)) -> Option<f64> {
    (0..=LEAST_WIDTHS).map(|i| from + f64::from(i) * LEAST_STEP).take_while(|&g| g < found - LEAST_SLACK).find(|&g| c1_holds(samples, g, bend))
}

/// Steps 2 to 4 on one direction's samples (`samples` in order of `y`, dropped samples absent).
fn read_samples(samples: Vec<Sample>, k: usize, bend: (f64, f64), tan_half: f64) -> Result<Partial, NotRead> {
    let faults = faults();
    let radius = samples.iter().find(|s| s.j == 0).map_or(f64::NAN, |s| s.a);
    let (yp, yc) = if faults.crossing_r_tan {
        if radius.is_nan() {
            return Err(NotRead::NoCrossing { k });
        }
        (-radius * tan_half, radius * tan_half)
    } else {
        first_crossing(&samples, bend).ok_or(NotRead::NoCrossing { k })?
    };
    let (mut kp, mut kc) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for s in &samples {
        let y = s.y();
        if y >= yp && y <= 0.0 && !faults.c2_one_side {
            kp = kp.max(s.v - s.u);
        }
        if y >= 0.0 && y <= yc {
            kc = kc.max(s.u - s.v);
        }
    }
    let c2 = kp.max(kc);
    if c2 > CAP {
        return Err(NotRead::C2PastCap { k, needs: c2 });
    }
    if !c1_holds(&samples, CAP, bend) {
        return Err(NotRead::C1AtCap { k });
    }
    let hi = c1_width(&samples, c2.max(0.0), bend);
    if let Some(y) = gap_in(&samples, (yp, yc), hi) {
        return Err(NotRead::Gap { k, y });
    }
    let least = least_c1(&samples, c2.max(0.0), hi, bend);
    let longest_anywhere = samples.windows(2).filter(|p| p[1].j - p[0].j == 1).map(|p| norm(sub(p[1].x, p[0].x))).fold(0.0, f64::max);
    Ok(Partial { dir: Direction { k, radius, crossing: (yp, yc), c2: (kp, kc), width: hi, least, delta: 0.0, longest_anywhere, samples: samples.len() }, samples })
}

/// The longest step between consecutive surface points (no gap between them) where either lies
/// in the crossing's interval or in the ramp at `kappa`.
fn longest_step(samples: &[Sample], (yp, yc): (f64, f64), kappa: f64) -> f64 {
    let window = |s: &Sample| (s.y() >= yp && s.y() <= yc) || in_ramp(s, kappa);
    samples.windows(2).filter(|p| p[1].j - p[0].j == 1 && (window(&p[0]) || window(&p[1]))).map(|p| norm(sub(p[1].x, p[0].x))).fold(0.0, f64::max)
}

/// A joint's line (section 2, step 1): the joint `p`, the child bone's direction `d`, and the
/// direction `n_k` of each of the eight.
fn line_frame(rig: &[crate::rig::Bone], def: &JointDef) -> (D3, D3, [D3; DIRECTIONS]) {
    let child = rig_index(def.child).unwrap_or(0);
    let p = f64s(rig[child].head);
    let along = sub(f64s(rig[child].tail), p);
    let d = scale(along, 1.0 / norm(along));
    let dz = cross(d, [0.0, 0.0, 1.0]);
    // C8: for a bone along z, where d × z is nothing, s₁ falls back to x.
    let s1 = if norm(dz) < 1e-9 { [1.0, 0.0, 0.0] } else { scale(dz, 1.0 / norm(dz)) };
    let s2 = cross(s1, d);
    let n = std::array::from_fn(|k| {
        let (s, c) = dmath::sin_cos_f64(std::f64::consts::FRAC_PI_4 * k as f64);
        add(scale(s1, c), scale(s2, s))
    });
    (p, d, n)
}

/// Reads one joint (section 2, steps 1 to 5).
fn read_joint(flesh: &Flesh, map: &[usize], rig: &[crate::rig::Bone], def: &JointDef) -> Result<(f64, Status), NotRead> {
    let (line, lips) = line_of(flesh, map, def);
    let (p, d, dirs) = line_frame(rig, def);
    let theta = def.bend_deg.to_radians();
    let bend = dmath::sin_cos_f64(theta);
    let tan_half = dmath::tan_f64(theta / 2.0);

    let mut partials = Vec::with_capacity(DIRECTIONS);
    for (k, &n) in dirs.iter().enumerate() {
        partials.push(read_direction(&line, p, d, n, k, bend, tan_half)?);
    }
    finish_joint(partials, lips, bend)
}

/// The parts a joint's reading reads (the parent bone's own, the child subtree's) and their
/// greatest `L` each.
fn line_of<'a>(flesh: &'a Flesh, map: &[usize], def: &JointDef) -> (Line<'a>, (f64, f64)) {
    let (parent, child) = (rig_index(def.parent).unwrap_or(0), rig_index(def.child).unwrap_or(0));
    let in_subtree = |mut b: usize| loop {
        if b == child {
            return true;
        }
        match RIG[b].1.and_then(rig_index) {
            Some(p) => b = p,
            None => return false,
        }
    };
    let own: Vec<usize> = (0..map.len()).filter(|&i| map[i] == parent).collect();
    let subtree: Vec<usize> = (0..map.len()).filter(|&i| in_subtree(map[i])).collect();
    let lip = |set: &[usize]| set.iter().map(|&i| f64::from(flesh.part_lip(i))).fold(0.0, f64::max);
    let lips = (lip(&own), lip(&subtree));
    (Line { flesh, own, subtree }, lips)
}

/// Step 5 and C6's re-check on the eight directions read.
fn finish_joint(mut partials: Vec<Partial>, lips: (f64, f64), bend: (f64, f64)) -> Result<(f64, Status), NotRead> {
    let greatest = partials.iter().map(|q| q.dir.width).fold(0.0, f64::max);
    for q in &mut partials {
        q.dir.delta = longest_step(&q.samples, q.dir.crossing, greatest);
    }
    let delta = partials.iter().map(|q| q.dir.delta).fold(0.0, f64::max);
    let chord = (lips.0 + lips.1) * delta;
    let width = greatest + chord;
    // C6: C1 and C2 again at the final width, in every direction.
    for q in &partials {
        let k = q.dir.k;
        // Cannot fail as built (review rev-cutis/2, finding 6): `width ≥` every direction's
        // width `≥` its `κ_C2`, the bisection starting there; kept as the text's C6 says.
        if width < q.dir.c2.0.max(q.dir.c2.1) {
            return Err(NotRead::C2AtFinal { k });
        }
        if !c1_holds(&q.samples, width, bend) {
            return Err(NotRead::C1AtFinal { k });
        }
        if let Some(y) = gap_in(&q.samples, q.dir.crossing, width) {
            return Err(NotRead::GapAtFinal { k, y });
        }
    }
    Ok((width, Status::Read { directions: partials.into_iter().map(|q| q.dir).collect(), greatest, chord, lips, delta }))
}

/// The marks on a reading that completed (`width` its final width): past the cap, then each
/// direction whose bisection did not find the least width, in the directions' order.
fn suspects(width: f64, directions: &[Direction]) -> Vec<Suspect> {
    let mut flags = Vec::new();
    if width > CAP {
        flags.push(Suspect::PastCap { width, cap: CAP });
    }
    flags.extend(directions.iter().filter_map(|d| d.least.map(|least| Suspect::NotLeast { k: d.k, found: d.width, least })));
    flags
}

/// The estimate `ρ(θ) r` of a joint not read (section 2, "Where the reading does not hold"):
/// the radius and where it comes from.
fn estimate(man: &Homo, def: &JointDef) -> Result<(f64, String), Refused> {
    match def.how {
        How::Girth(dimension) => {
            let girth = man.body().dimension(dimension).ok_or(Refused::NoDimension(dimension))? / 1000.0;
            Ok((girth / (2.0 * dmath::PI), format!("the {dimension} as a circle")))
        }
        How::Read | How::Station => {
            // The parent's own bone (a right bone's twin is its left), its station at the joint.
            let name = def.parent.strip_suffix("_r").map_or(def.parent.to_owned(), |b| format!("{b}_l"));
            let bone = man.bones.iter().find(|b| b.name == name).ok_or(Refused::NoBone(def.parent))?;
            let station = bone.stations.iter().max_by(|a, b| a.t.total_cmp(&b.t)).ok_or(Refused::NoBone(def.parent))?;
            let r = station.half[0].max(station.half[1]).max(station.form.back.unwrap_or(0.0));
            Ok((r, format!("the greater half size of {name}'s station `{}`", station.what)))
        }
    }
}

/// One joint's width: read where `def` says so and the reading holds and is not marked
/// ([`Suspect`]); else the estimate, named with the reading's refusal, its marks or the text's
/// reason.
fn joint_width(man: &Homo, flesh: &Flesh, map: &[usize], rig: &[crate::rig::Bone], def: &JointDef) -> Result<JointWidth, Refused> {
    let (refused, suspect) = if def.how == How::Read {
        match read_joint(flesh, map, rig, def) {
            Ok((width, Status::Read { directions, greatest, chord, delta, lips })) => {
                let flags = suspects(width, &directions);
                if flags.is_empty() {
                    return Ok(JointWidth { def: *def, width, status: Status::Read { directions, greatest, chord, lips, delta } });
                }
                (None, Some(Suspected { flags, width, greatest, chord, delta, directions }))
            }
            Ok((width, status)) => return Ok(JointWidth { def: *def, width, status }),
            Err(refused) => (Some(refused), None),
        }
    } else {
        (None, None)
    };
    let (radius, from) = estimate(man, def)?;
    let why = match (&refused, &suspect) {
        (Some(r), _) => format!("not read: {r}"),
        (None, Some(s)) => format!("not read: the reading is suspect: {}", s.flags.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")),
        (None, None) => def.why_not.to_owned(),
    };
    Ok(JointWidth { def: *def, width: rho(def.bend_deg).unwrap_or(0.0) * radius, status: Status::Estimate { why, refused, suspect, radius, from } })
}

/// A person's skin widths (FABRICA section 2, "The skin widths, read on the field"; build item
/// 2): the map, every joint's width read or named as an estimate, every node's, on the person's
/// own field (`field`, [`Homo::field`]). Refused: a part with no rig bone, a joint's bone missing,
/// or widths the rule's tree refuses.
pub fn widths(man: &Homo, field: &Field) -> Result<Widths, Refused> {
    let flesh = field.flesh();
    let map = rig_map(field)?;
    let rig = figure::bones(man.body(), &man.shaping);
    let joints = JOINTS.iter().map(|def| joint_width(man, flesh, &map, &rig, def)).collect::<Result<Vec<_>, _>>()?;
    let mut nodes = vec![0.0f64; RIG.len()];
    for j in &joints {
        let b = rig_index(j.def.parent).ok_or(Refused::NoBone(j.def.parent))?;
        nodes[b] = nodes[b].max(j.width);
    }
    let widths = Widths { joints, nodes, sibling: man.smooth, map };
    widths.tree()?;
    Ok(widths)
}

/// The influence count of FABRICA section 2 (6) over a set of points (a mesh's vertices, in the
/// person's field frame): how many have five or more positive weights before reduction, the
/// greatest `τ`, the least denominator, and how many are at `0/0`.
#[derive(Clone, Debug, PartialEq)]
pub struct Influences {
    pub points: usize,
    /// Points with five or more positive weights before reduction.
    pub five_or_more: usize,
    /// The most positive weights any point had.
    pub most: usize,
    pub greatest_tau: f64,
    /// The least denominator `Σ (ω − τ)⁺` where a point was reduced.
    pub least_denominator: Option<f64>,
    /// Points where the five greatest were equal.
    pub five_way: usize,
}

/// [`Influences`] of `points` under these widths: the rule ([`cutis::weights`]) at each point on
/// caro's one interface ([`Flesh::part_values_undivided`]). Refused as the rule refuses.
pub fn influences(widths: &Widths, field: &Field, points: &[[f32; 3]]) -> Result<Influences, CutisError> {
    let tree = widths.tree().map_err(|e| match e {
        Refused::Tree(e) => e,
        _ => CutisError { code: "no_tree", bone: None, part: None, measured: None },
    })?;
    let mut out = Influences { points: points.len(), five_or_more: 0, most: 0, greatest_tau: 0.0, least_denominator: None, five_way: 0 };
    for &x in points {
        let w = cutis::weights(&field.flesh().part_values_undivided(x), &widths.map, &tree)?;
        out.most = out.most.max(w.influences);
        if w.influences > cutis::MAX_INFLUENCES {
            out.five_or_more += 1;
            out.greatest_tau = out.greatest_tau.max(w.tau);
        }
        if let Some(dn) = w.denominator {
            out.least_denominator = Some(out.least_denominator.map_or(dn, |l: f64| l.min(dn)));
        }
        out.five_way += usize::from(w.five_way);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
