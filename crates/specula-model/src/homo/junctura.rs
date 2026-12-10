//! A person's skin widths, read on its own field (`junctura`, a joint): FABRICA.md, "The skin
//! bound to the bones, derived", section 5's build items 2, 2c-1 and 2c-2. Two things the skin's rule
//! ([`crate::cutis`]) is given for a person and does not read itself:
//!
//! - **the map** from the person's parts to the rig's bones (section 1, "The rig a person
//!   gets"): the figure's eighteen ([`crate::figure::BONES`]), every part to the bone of its own
//!   name except `clavicle_*` → `chest` and `sole_*` → `foot_*`; a swell goes with the bone it
//!   sits on ([`rig_map`]);
//! - **each joint's skin width `κ_j`** (section 2, "The skin widths, read on the field", steps 1
//!   to 5, as J1 to J9 correct them): read at the knees, the elbows and the wrists on the
//!   person's field at its design bend, and **named as estimates, not read**, at the hips, the
//!   shoulders, the neck, the trunk's joints and the ankles, where the reading's premise (two
//!   outlines along one line meeting end to end) fails (the lead's decision of 2026-12-06,
//!   review 9's option (a)). A node's width `κ_b` is the greatest of its joints' ([`widths`]).
//!
//! **The reading** at a joint (the child bone's head `p` in the rig, its direction `d`): eight
//! directions square to `d`; on each, for `y` from −0.2 m to 0.2 m in steps of 0.5 mm, the first
//! exit of the whole field from the axis point outward (2 mm steps, at most 200, then 40
//! bisections). A sample is dropped where there is no exit within the march's cap or its axis
//! point is outside. Each kept sample is labelled by `nervus::cujus` (J2, item 2c-2): with the
//! rule of each of the person's bones that carries a part of the parent rig bone or of the child's
//! subtree (`S`), in the order of the bones' indices, stopped at the first label that is not
//! `Another`; the sample is **another's surface** where every one is. The direction is read on
//! its line `L` (J2): the samples from `y = 0` outward up to the first sample of another's surface
//! on each side, that sample left out; a dropped sample with kept samples of `L` on both sides is
//! a gap of `L` (drops with no kept sample of `L` beyond them are not). On
//! `L`: the first crossing of the parent's outline (`y ≤ 0`) with the child's turned by the
//! design bend, joining the kept samples across a gap; C2's width from the samples on both sides
//! of it; **the set `H_k` of widths at which C1 holds** (J1: on each pair of consecutive kept
//! samples the model's `det J` is a polynomial of degree at most 2 in `1/(2κ)` on each of at most
//! three pieces; its roots are solved and each sub-interval's sign is read by the code's own test
//! at its middle), exact up to the rounding of each root (near a double root, about the square
//! root of the rounding: J1), a pair across a gap read by neither; and the
//! direction's width `κ_k`, the infimum of `H_k` at or above C2's. Two refusals come first, in
//! the order the directions are read, the reading stopping at the first: no crossing (or fewer
//! than two samples), and C2 past the cap ([`CAP`]). The joint's width `κ_j` is the greatest of
//! the eight raised by the chord margin `(L_U + L_V) δ` (`δ` the longest step of the window,
//! J5). At `κ_j`, in this order: the cap; then for each direction, k = 0 to 7, C1 (`κ_j` in no
//! failing band, and the code's own test on every pair of `L`), the gap test (any gap of `L` is
//! refused: J2), and the window inside `L` (its end samples outside the ramp); the first that fails names
//! the refusal ([`NotRead`]), the joint is **not read**, and it falls back to J4's estimate,
//! named with that refusal: the greater of section 3's `ρ(θ) r` and the greatest of the eight
//! directions' C2 needs, or `ρ(θ) r` alone, a possible C2 miss, where the reading stopped before
//! `κ_j`.
//!
//! Deterministic (fixed samples, `f64`, the parts' order). **Bounded**, for one joint read: at
//! most 8 × 801 × 241 = 1,544,328 evaluations of the whole field (a sample's axis point, at most
//! 200 march steps and 40 bisections) and 8 × 801 = 6,408 of the parts' undivided values (one a
//! kept sample), both counted ([`JointWidth::evals`]); at most 8 × 801 × `|S|` labels (4 at the
//! knee: 25,632), counted beside them, each reading the parts `caro::Flesh::meets` names and the
//! bone's own, one part's field each; on the samples, no field read, a
//! direction's `H_k` costs at most 800 pairs × 9 sub-intervals = 7,200 tests of one pair and a
//! sort of at most 800 × 15 = 12,000 intervals, and the checks at `κ_j` 800 tests of one pair
//! a direction. A pure function of the person, charged to its build.
//!
//! **What is proved and what is not** (FABRICA section 2 and section 6): C2 is a necessary
//! condition (both sides read: a choice), C1 is the round limb's formula applied to the read
//! line (a check, not a proof), the curve between samples is not proved near its chord, the
//! greatest of eight directions is an estimate (C9), a joint is read only where no line of it
//! has a gap (J2: a dropped sample would hide its own two pairs; a lone dropped sample anywhere
//! on `L` sends the joint to J4's estimate), and nothing is derived where the widths are named
//! estimates.

use std::cell::Cell;

use specula_core::Json;

use super::{Field, Homo};
use crate::caro::Flesh;
use crate::cutis::{self, CutisError, Tree};
use crate::dmath;
use crate::figure;
use crate::nervus::cujus::{Rule, Whose};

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
/// Bisections of a sample's surface point, after the march.
pub const BISECTIONS: u32 = 40;
/// The widest width the reading accepts, metres (section 2, step 4; J1: only a named refusal
/// depends on it).
pub const CAP: f64 = 0.4;
/// Directions about a joint's line.
pub const DIRECTIONS: usize = 8;
/// The most bytes of [`Widths::answer`] (rule 15's ceiling), held by a test on the worst case
/// the answer allows: six read joints, eight directions each, [`HOLDS_IN_ANSWER`] intervals each,
/// every length at its longest below the cap.
pub const ANSWER_CEILING: usize = 16_384;
/// The most intervals of a direction's `H_k` the answer writes (rule 15's ceiling: `H_k` can
/// hold up to 4,800); the rest are counted.
pub const HOLDS_IN_ANSWER: usize = 4;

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
    /// Read on the field (section 2, steps 1 to 5); J4's estimate where it cannot be.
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
    /// A read joint's set `S` (FABRICA J2) holds a bone with no rule of `nervus::cujus` (no flesh
    /// of its own, only a swell), so its samples cannot be labelled: the joint, and the bone (its
    /// index among the field's bones, [`Field::names`]).
    NoRule { joint: &'static str, bone: usize },
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Unmapped(n) => write!(f, "junctura: the part on bone `{n}` has no rig bone"),
            Refused::NoBone(n) => write!(f, "junctura: no bone `{n}`"),
            Refused::NoDimension(n) => write!(f, "junctura: the body has no dimension `{n}`"),
            Refused::Tree(e) => write!(f, "junctura: {e}"),
            Refused::NoRule { joint, bone } => write!(f, "junctura: {joint}: bone {bone} of S has no flesh of its own (no label rule), so the joint's samples cannot be labelled"),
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

/// What lies beyond an end of a direction's line `L` (J2 (b)), dropped samples skipped; and, in
/// a refusal of a gap, a dropped sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The next kept sample is of another's surface (J2's labels: it cut `L` there).
    Another,
    /// A gap of `L` (a dropped sample with kept samples on both sides), which the gap test
    /// refuses wherever it lies (J2 (a)).
    Dropped,
    /// The end sample is the line's own end, at ±0.2 m.
    LineEnd,
    /// Nothing more: no kept sample lies beyond, and the end sample is not at ±0.2 m.
    SamplesEnd,
}

impl Why {
    /// The name the answer writes.
    pub fn name(self) -> &'static str {
        match self {
            Why::Another => "another",
            Why::Dropped => "dropped",
            Why::LineEnd => "line_end",
            Why::SamplesEnd => "samples_end",
        }
    }
}

/// One direction's reading (section 2, steps 1 to 4, as J1 and J2 correct them), lengths in
/// metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Direction {
    /// Which of the eight (`45° k` from `s₁` toward `s₂`).
    pub k: usize,
    /// The surface's distance from the axis at the joint (`a(0)`; NaN with no sample there).
    pub radius: f64,
    /// The crossing on `L`: `y_p < 0` on the parent, `y_c > 0` on the child.
    pub crossing: (f64, f64),
    /// C2's requirement on the parent's side (`max (V − U)` over `y_p ≤ y ≤ 0`) and on the
    /// child's (`max (U − V)` over `0 ≤ y ≤ y_c`).
    pub c2: (f64, f64),
    /// `κ_k`: the infimum of the widths at or above C2's at which C1 holds on `L` (J1), the
    /// first interval's start of [`Direction::holds`].
    pub width: f64,
    /// `H_k` at or above C2's width: the open intervals of widths at which C1 holds on `L`, in
    /// order, the last reaching infinity (J1). At least one.
    pub holds: Vec<(f64, f64)>,
    /// `L`'s two end samples, the parent's side then the child's: each one's `y` and what lies
    /// beyond it ([`Why`]).
    pub ends: [(f64, Why); 2],
    /// At the joint's width `κ_j`, the distance down and up to this direction's nearest failing
    /// band (infinity where there is none): reported, not required (J1). Infinite until `κ_j` is
    /// known.
    pub clearance: (f64, f64),
    /// The longest step between consecutive surface points of `L` (no gap between them) where
    /// either lies in the crossing's interval or in the ramp at the greatest of the eight (J5).
    pub delta: f64,
    /// The longest step between consecutive surface points (no gap between them) anywhere on the
    /// line: an instrument the reading does not use.
    pub longest_anywhere: f64,
    /// Samples kept (of 801) on the whole line, `L` and beyond it.
    pub samples: usize,
}

/// Why a joint the reading was asked for is not read (J1's rule, in the order its checks run).
#[derive(Clone, Debug, PartialEq)]
pub enum NotRead {
    /// Fewer than two samples on `L`, or no crossing of the two outlines on it, in this
    /// direction (read before any width).
    NoCrossing { k: usize },
    /// C2 asks more than the cap in this direction (read before any width, as built).
    C2PastCap { k: usize, needs: f64 },
    /// The joint's width `κ_j` (the greatest of eight plus the chord margin) passes the cap.
    PastCap { width: f64 },
    /// C2 fails at `κ_j` in this direction: unreachable (`κ_j > κ_k ≥ κ_C2,k`), named so that a
    /// fault shows as a refusal, never as a panic in a build.
    C2AtFinal { k: usize },
    /// C1 fails at `κ_j` in this direction: `band` the failing band of its `H_k` that holds
    /// `κ_j`, `None` where only the code's own test fails (beside a double root, J1).
    C1AtFinal { k: usize, band: Option<(f64, f64)> },
    /// In this direction, a gap of `L` (`why` [`Why::Dropped`], `y` the gap's lower sample: the
    /// gap test refuses any gap), or an end of `L` inside the ramp at `κ_j` (`y` that end
    /// sample, `why` what lies beyond it).
    RunEnds { k: usize, y: f64, why: Why },
}

impl NotRead {
    /// The refusal's name, as the answer writes it.
    pub fn code(&self) -> &'static str {
        match self {
            NotRead::NoCrossing { .. } => "no_crossing",
            NotRead::C2PastCap { .. } => "c2_past_cap",
            NotRead::PastCap { .. } => "past_cap",
            NotRead::C2AtFinal { .. } => "c2_at_final",
            NotRead::C1AtFinal { .. } => "c1_at_final",
            NotRead::RunEnds { .. } => "run_ends",
        }
    }

    /// Whether the reading stopped before the joint's width (J4: the fallback is then `ρ(θ) r`
    /// alone, a possible C2 miss).
    pub fn early(&self) -> bool {
        matches!(self, NotRead::NoCrossing { .. } | NotRead::C2PastCap { .. })
    }
}

impl std::fmt::Display for NotRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotRead::NoCrossing { k } => write!(f, "no crossing in direction {k}"),
            NotRead::C2PastCap { k, needs } => write!(f, "C2 asks {:.1} mm, past the cap, in direction {k}", needs * 1e3),
            NotRead::PastCap { width } => write!(f, "the joint's width {:.3} mm is past the cap of {:.1} mm", width * 1e3, CAP * 1e3),
            NotRead::C2AtFinal { k } => write!(f, "C2 fails at the joint's width in direction {k}"),
            NotRead::C1AtFinal { k, band: Some((lo, hi)) } => write!(f, "C1 fails at the joint's width in direction {k}, in the failing band {:.3} to {:.3} mm", lo * 1e3, hi * 1e3),
            NotRead::C1AtFinal { k, band: None } => write!(f, "C1 fails at the joint's width in direction {k} by the code's own test, in no failing band of the set"),
            NotRead::RunEnds { k, y, why } => write!(f, "the line ends ({}) at y = {:.1} mm, in direction {k}", why.name(), y * 1e3),
        }
    }
}

/// A joint's counts, where the reading reached `κ_j` (FABRICA build item 2c-2): each number summed
/// over the joint's eight directions (at most 8 × 801); in the joint's answer as `counts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// The directions in which C1 holds on more than one interval of widths at or above
    /// `κ_C2,k` (`H_k ∩ [κ_C2,k, ∞)` has more than one interval: J1's *Recomputed*).
    pub c1_split_directions: u16,
    /// The samples of another's surface on the whole line inside `[y_p, y_c]` or the ramp at
    /// `κ_j` (J2).
    pub another_in_window: u16,
    /// The samples inside the same window whose kept label (the first in `S`'s order that is not
    /// `Another`) is `Joined` and names a part of no bone of `S`: **a lower bound** of the samples
    /// joined with a part outside `S`, as a label names only the part read least outside its
    /// bone's own.
    pub joined_least_outside_in_window: u16,
    /// The joint fell back (J4) and the greatest `κ_C2,k` was the greater of the two.
    pub fallback_by_c2: bool,
}

/// The field readings a joint's reading made (the calibration row's counts; never asserted
/// against a time).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evals {
    /// Evaluations of the whole field ([`Flesh::whole`]: a sample's axis point, the march and its
    /// bisections).
    pub whole: u64,
    /// Evaluations of every part's undivided value ([`Flesh::part_values_undivided`]: one a kept
    /// sample).
    pub undivided: u64,
    /// Labels taken ([`crate::nervus::cujus::Rule::label`], J2): for each kept sample, one a bone
    /// of `S` in the order of the bones' indices, up to the first that is not `Another` (at most
    /// `|S|` a sample).
    pub labels: u64,
}

impl std::ops::Add for Evals {
    type Output = Evals;
    fn add(self, o: Evals) -> Evals {
        Evals { whole: self.whole + o.whole, undivided: self.undivided + o.undivided, labels: self.labels + o.labels }
    }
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
        /// Why it is not read: the text's reason, or the reading's own refusal.
        why: String,
        /// The reading's refusal where the reading was asked for and failed.
        refused: Option<NotRead>,
        /// What the station estimate is: `ρ(θ)` times this radius, metres.
        radius: f64,
        /// Where the radius comes from.
        from: String,
        /// The greatest of the eight directions' C2 needs where the reading was refused at the
        /// joint's width (all eight read): the width is the greater of it and `ρ(θ) r` (J4).
        /// `None` otherwise: the width is `ρ(θ) r` alone, and where the reading stopped before
        /// the joint's width ([`NotRead::early`]), a possible C2 miss.
        c2: Option<f64>,
    },
}

/// One joint's width.
#[derive(Clone, Debug, PartialEq)]
pub struct JointWidth {
    pub def: JointDef,
    /// `κ_j`, metres.
    pub width: f64,
    pub status: Status,
    /// The joint's counts: `None` where no reading was asked for, or where it stopped before
    /// `κ_j` (`NoCrossing`, `C2PastCap`).
    pub counts: Option<Counts>,
    /// The field readings its reading made (none for a joint not read by the text).
    pub evals: Evals,
}

impl JointWidth {
    /// Whether the width was read on the field.
    pub fn read(&self) -> bool {
        matches!(self.status, Status::Read { .. })
    }

    /// A read joint's directions.
    pub fn directions(&self) -> Option<&[Direction]> {
        match &self.status {
            Status::Read { directions, .. } => Some(directions.as_slice()),
            Status::Estimate { .. } => None,
        }
    }

    /// Whether the width is `ρ(θ) r` alone after a reading that stopped before the joint's width
    /// (J4: a possible C2 miss).
    pub fn possible_c2_miss(&self) -> bool {
        matches!(&self.status, Status::Estimate { refused: Some(r), .. } if r.early())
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

    /// The field readings of every joint's reading, summed.
    pub fn evals(&self) -> Evals {
        self.joints.iter().fold(Evals::default(), |s, j| s + j.evals)
    }

    /// The widths as a build's answer writes them: each joint's width in millimetres, read (with
    /// each direction's width, `L`'s ends, its clearance at the joint's width and the first
    /// [`HOLDS_IN_ANSWER`] intervals of its `H_k` with a count of the rest) or named as an
    /// estimate with its reason and refusal, and its [`Counts`] where the reading reached `κ_j`;
    /// each node's width; the sibling
    /// width; the rule's bound in the values `C` ([`Tree::values_bound`], rounded up to a thousandth: `bound_json`). Bounded: 16 joints, 8
    /// directions a read joint, [`HOLDS_IN_ANSWER`] intervals a direction, 18 nodes; at most
    /// [`ANSWER_CEILING`] bytes. An infinite length is written `null`. **`H_k` is written on
    /// `[0, CAP]` only** (FABRICA J1): an interval's end at or past the cap is written `null`, as
    /// the open end is, an interval that starts at or past the cap is not written and is counted in
    /// `holds_more` (the intervals not written), and the clearance up to a band at or past the cap
    /// is `null`; nothing is lost, as a width past the cap is refused `PastCap` anyway.
    pub fn answer(&self) -> Json {
        let mm = |m: f64| if m.is_finite() { Json::from(dmath::round_f64(m * 1e4) / 10.0) } else { Json::Null };
        let below_cap = |m: f64| if m >= CAP { Json::Null } else { mm(m) };
        let joints = self.joints.iter().map(|j| {
            let mut f = vec![("joint", Json::from(j.def.name)), ("parent", Json::from(j.def.parent)), ("child", Json::from(j.def.child)), ("bend_deg", Json::from(j.def.bend_deg)), ("width_mm", mm(j.width))];
            match &j.status {
                Status::Read { directions, greatest, chord, delta, .. } => {
                    f.push(("read", Json::from(true)));
                    f.push(("greatest_of_eight_mm", mm(*greatest)));
                    f.push(("chord_margin_mm", mm(*chord)));
                    f.push(("delta_mm", Json::from(dmath::round_f64(delta * 1e6) / 1e3)));
                    f.push(("c2_margins_mm", Json::arr(directions.iter().map(|d| Json::arr([mm(j.width - d.c2.0), mm(j.width - d.c2.1)])))));
                    let dirs = directions.iter().map(|d| {
                        let written: Vec<Json> = d.holds.iter().take_while(|(lo, _)| *lo < CAP).take(HOLDS_IN_ANSWER).map(|(lo, hi)| Json::arr([mm(*lo), below_cap(*hi)])).collect();
                        let more = d.holds.len() - written.len();
                        Json::obj([
                            ("k", Json::from(d.k as f64)),
                            ("width_mm", mm(d.width)),
                            ("ends", Json::arr(d.ends.iter().map(|(y, why)| Json::arr([mm(*y), Json::from(why.name())])))),
                            ("clearance_mm", Json::arr([mm(d.clearance.0), if j.width + d.clearance.1 >= CAP { Json::Null } else { mm(d.clearance.1) }])),
                            ("holds_mm", Json::arr(written)),
                            ("holds_more", Json::from(more as f64)),
                        ])
                    });
                    f.push(("directions", Json::arr(dirs)));
                }
                Status::Estimate { why, radius, from, refused, c2 } => {
                    f.push(("read", Json::from(false)));
                    f.push(("estimate", Json::from(format!("rho({}) x {from} ({:.1} mm)", j.def.bend_deg, radius * 1e3))));
                    if let Some(r) = refused {
                        f.push(("refused", Json::from(r.code())));
                    }
                    if let Some(c) = c2 {
                        f.push(("c2_needs_mm", mm(*c)));
                    }
                    if j.possible_c2_miss() {
                        f.push(("possible_c2_miss", Json::from(true)));
                    }
                    f.push(("why", Json::from(why.as_str())));
                }
            }
            if let Some(c) = &j.counts {
                f.push((
                    "counts",
                    Json::obj([
                        ("c1_split_directions", Json::from(f64::from(c.c1_split_directions))),
                        ("another_in_window", Json::from(f64::from(c.another_in_window))),
                        ("joined_least_outside_in_window", Json::from(f64::from(c.joined_least_outside_in_window))),
                        ("fallback_by_c2", Json::from(c.fallback_by_c2)),
                    ]),
                ));
            }
            Json::obj(f)
        });
        let nodes = RIG.iter().zip(&self.nodes).filter(|(_, &w)| w > 0.0).map(|((n, _), &w)| Json::obj([("bone", Json::from(*n)), ("width_mm", mm(w))]));
        let bound = self.tree().ok().and_then(|t| t.values_bound(&self.map).ok());
        Json::obj([("joints", Json::arr(joints)), ("nodes", Json::arr(nodes)), ("sibling_mm", mm(self.sibling)), ("values_bound_per_m", bound.map_or(Json::Null, bound_json))])
    }
}

/// The values' bound `C` as the answer writes it (rule 15: every length in the answer has a
/// bound; the fix round's finding, 2026-12-11: the JSON writer prints a number in full, so the
/// least positive `f64` would be over 300 characters). Rounded **up** to a thousandth, so that
/// the number written is still a bound of the values and is at most 13 characters; `null` when
/// it is not finite, negative, or at or past 1e9 a metre (no bound a caller can use).
fn bound_json(c: f64) -> Json {
    if !(0.0..1e9).contains(&c) {
        return Json::Null;
    }
    let k = dmath::round_f64(c * 1e3);
    let up = if k / 1e3 < c { k + 1.0 } else { k };
    Json::from(up / 1e3)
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

/// What a sample's labels say (J2): its surface point is certainly another's (`Another` for every
/// bone of `S`), or it is the joint's, with whether its kept label (the first in `S`'s order that
/// is not `Another`) is `Joined` naming a part of no bone of `S`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Another,
    Joint { joined_outside: bool },
}

/// A sample no label has been read for: the joint's (the hand-made lines of the tests; item
/// 2c-1's whole line).
const UNLABELLED: Mark = Mark::Joint { joined_outside: false };

/// One sample of a direction's line: its index (`y = j Δ`), its surface point's distance from the
/// axis, the surface point, the parent bone's own `U` and the child subtree's `V` there, and its
/// labels' verdict ([`Mark`], given by the reading's labels function).
#[derive(Clone, Copy, Debug)]
struct Sample {
    j: i32,
    a: f64,
    x: D3,
    u: f64,
    v: f64,
    mark: Mark,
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
/// child subtree's; and its count of field readings.
struct Line<'a> {
    flesh: &'a Flesh,
    own: Vec<usize>,
    subtree: Vec<usize>,
    whole: Cell<u64>,
    undivided: Cell<u64>,
}

impl Line<'_> {
    fn samples(&self, p: D3, d: D3, n: D3) -> Vec<Sample> {
        let inside = |q: D3| {
            self.whole.set(self.whole.get() + 1);
            self.flesh.whole(f32s(q)) < 0.0
        };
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
            self.undivided.set(self.undivided.get() + 1);
            let values = self.flesh.part_values_undivided(f32s(x));
            let least = |set: &[usize]| set.iter().map(|&i| f64::from(values[i].2)).fold(f64::INFINITY, f64::min);
            out.push(Sample { j, a: lo, x, u: least(&self.own), v: least(&self.subtree), mark: UNLABELLED });
        }
        out
    }

    fn evals(&self) -> Evals {
        Evals { whole: self.whole.get(), undivided: self.undivided.get(), labels: 0 }
    }
}

/// A sample's point, as a label reads it: within 1 µm of the surface (the exit is bracketed to
/// 2 mm / 2⁴⁰; cujus adds caro's slack itself: J2).
const LABEL_DELTA: f64 = 1e-6;

/// The labels of a joint's samples (J2): `nervus::cujus`'s rule for each of the person's bones
/// that carries a part of the parent rig bone or of the child's subtree (`S`), in the order of
/// the bones' indices ([`Flesh::part_bone`]); and its count of labels taken.
struct Labeller<'a> {
    flesh: &'a Flesh,
    /// `S`: the bones, rising.
    bones: Vec<usize>,
    /// Each bone of `S`'s rule, in `bones`' order: one a bone.
    rules: Vec<Rule<'a>>,
    labels: u64,
}

impl<'a> Labeller<'a> {
    /// The labeller of `S`; refused with the first bone of `S` (rising) that has no rule:
    /// `nervus::cujus` gives a rule only to a bone with flesh of its own (sections), and a bone of
    /// `S` may carry only a swell (`caro` accepts one on a bone with no sections). Such a bone's
    /// label cannot be read, and skipping it would label the samples by the rest of `S` alone, so
    /// the joint is refused by name ([`Refused::NoRule`]). No person has such a bone (the review
    /// rev-cutis/5: every bone of `S` of 62 bodies has its rule).
    fn of(flesh: &'a Flesh, line: &Line<'_>) -> Result<Labeller<'a>, usize> {
        let mut bones: Vec<usize> = line.own.iter().chain(&line.subtree).map(|&i| flesh.part_bone(i)).collect();
        bones.sort_unstable();
        bones.dedup();
        let rules = bones.iter().map(|&b| Rule::of(flesh, b).ok_or(b)).collect::<Result<Vec<_>, usize>>()?;
        Ok(Labeller { flesh, bones, rules, labels: 0 })
    }

    /// A sample's [`Mark`]: its labels read bone by bone of `S`, stopped at the first that is not
    /// `Another`; `Another` only where every bone's label is.
    fn mark(&mut self, s: &Sample) -> Mark {
        let x = f32s(s.x);
        for rule in &mut self.rules {
            self.labels += 1;
            let label = rule.label(x, LABEL_DELTA);
            if label.whose != Whose::Another {
                let outside = label.whose == Whose::Joined && self.bones.binary_search(&self.flesh.part_bone(label.part)).is_err();
                return Mark::Joint { joined_outside: outside };
            }
        }
        if self.rules.is_empty() {
            UNLABELLED
        } else {
            Mark::Another
        }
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
/// first that crosses, the parent's segment nearest the joint (C8's tie rule). The polylines join
/// the kept samples, across a gap too (J2, as built). `(y_p, y_c)`.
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

/// The code's own C1 test on one pair of consecutive samples at width `kappa` (section 2, step
/// 4): `det J = c(w)² + w′ (−a sin θ − (1 − 2w)(1 − cos θ) y)` positive at the pair's midpoint
/// (`w′` the shares' difference over `Δ`).
fn pair_holds(p0: &Sample, p1: &Sample, kappa: f64, (sin, cos): (f64, f64)) -> bool {
    let (w0, w1) = (p0.w(kappa), p1.w(kappa));
    let w = 0.5 * (w0 + w1);
    let slope = (w1 - w0) / STEP;
    let y = 0.5 * (p0.y() + p1.y());
    let a = 0.5 * (p0.a + p1.a);
    let c2 = 1.0 - 2.0 * w * (1.0 - w) * (1.0 - cos);
    c2 + slope * (-a * sin - (1.0 - 2.0 * w) * (1.0 - cos) * y) > 0.0
}

/// C1 at width `kappa` by the code's own test on every pair of consecutive samples of `L`; a pair
/// across a gap is not read (J2).
fn c1_holds(samples: &[Sample], kappa: f64, bend: (f64, f64)) -> bool {
    samples.windows(2).all(|p| p[1].j - p[0].j != 1 || pair_holds(&p[0], &p[1], kappa, bend))
}

/// The real roots of `c2 s² + c1 s + c0` (J1's degenerate cases: a zero leading coefficient is
/// solved as linear or constant, a discriminant below zero has none, exactly zero the double
/// root), the larger root of two by the stable form.
fn roots(c2: f64, c1: f64, c0: f64) -> Vec<f64> {
    if c2 == 0.0 {
        return if c1 == 0.0 { Vec::new() } else { vec![-c0 / c1] };
    }
    let disc = c1 * c1 - 4.0 * c2 * c0;
    if disc < 0.0 {
        Vec::new()
    } else if disc == 0.0 {
        vec![-c1 / (2.0 * c2)]
    } else {
        let q = -0.5 * (c1 + if c1 < 0.0 { -disc.sqrt() } else { disc.sqrt() });
        vec![q / c2, c0 / q]
    }
}

/// A width for a value of `s = 1/(2κ)` (`s` = 0 is infinity, infinity is 0).
fn kappa_of(s: f64) -> f64 {
    if s == 0.0 {
        f64::INFINITY
    } else if s.is_infinite() {
        0.0
    } else {
        0.5 / s
    }
}

/// One pair's failing widths (J1), pushed onto `out` as closed intervals of `κ`: the pair's shares
/// are affine in `s = 1/(2κ)` on each of at most three pieces (cut where a share reaches 0 or 1),
/// on which the code's test is `c0 + c1 s + c2 s²`; each piece is cut at the roots inside it and
/// each sub-interval's sign read by the code's own test ([`pair_holds`]) at its middle. Every root
/// is kept as an interval of length zero (`det J = 0` fails), so a double root is never dropped.
/// At most 9 sub-intervals and 6 roots a pair.
fn pair_bands(p0: &Sample, p1: &Sample, bend: (f64, f64), out: &mut Vec<(f64, f64)>) {
    let (sin, cos) = bend;
    let k = 1.0 - cos;
    let (t0, t1) = (p0.u - p0.v, p1.u - p1.v);
    let ybar = 0.5 * (p0.y() + p1.y());
    let abar = 0.5 * (p0.a + p1.a);
    let (e, f) = (-abar * sin - k * ybar, 2.0 * k * ybar);
    let mut cuts: Vec<f64> = [t0, t1].iter().filter(|t| **t != 0.0).map(|t| 0.5 / t.abs()).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut ends = vec![0.0];
    ends.extend(cuts);
    ends.push(f64::INFINITY);
    let middle = |lo: f64, hi: f64| if hi.is_finite() { 0.5 * (lo + hi) } else { 2.0 * lo + 1.0 };
    for piece in ends.windows(2) {
        let (lo, hi) = (piece[0], piece[1]);
        let mid = middle(lo, hi);
        // Each share on this piece: `a + b s`, in the ramp (½ + t s) or held at 0 or 1.
        let affine = |t: f64| if t == 0.0 || mid < 0.5 / t.abs() { (0.5, t) } else if t > 0.0 { (1.0, 0.0) } else { (0.0, 0.0) };
        let ((a0, b0), (a1, b1)) = (affine(t0), affine(t1));
        let (al, be) = (0.5 * (a0 + a1), 0.5 * (b0 + b1));
        let (ga, et) = ((a1 - a0) / STEP, (b1 - b0) / STEP);
        let c0 = 1.0 - 2.0 * k * al + 2.0 * k * al * al + ga * (e + f * al);
        let c1 = -2.0 * k * be + 4.0 * k * al * be + et * (e + f * al) + ga * f * be;
        let c2 = 2.0 * k * be * be + et * f * be;
        let mut cut: Vec<f64> = roots(c2, c1, c0).into_iter().filter(|r| *r >= lo && *r <= hi && *r > 0.0).collect();
        cut.sort_by(f64::total_cmp);
        for &r in &cut {
            out.push((kappa_of(r), kappa_of(r)));
        }
        let mut bounds = vec![lo];
        bounds.extend(cut.iter().copied().filter(|r| *r > lo && *r < hi));
        bounds.push(hi);
        bounds.dedup();
        for b in bounds.windows(2) {
            if !pair_holds(p0, p1, kappa_of(middle(b[0], b[1])), bend) {
                out.push((kappa_of(b[1]), kappa_of(b[0])));
            }
        }
    }
}

/// The failing bands of C1 on `L` (J1): every pair of consecutive kept samples' failing widths
/// ([`pair_bands`]), sorted and merged into closed intervals that neither touch nor overlap. `H_k`
/// is their complement in `(0, ∞)`. A pair across a gap is not read.
fn failing_bands(samples: &[Sample], bend: (f64, f64)) -> Vec<(f64, f64)> {
    let mut bands = Vec::new();
    for p in samples.windows(2) {
        if p[1].j - p[0].j == 1 {
            pair_bands(&p[0], &p[1], bend, &mut bands);
        }
    }
    bands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(bands.len());
    for b in bands {
        match merged.last_mut() {
            Some(last) if b.0 <= last.1 => last.1 = last.1.max(b.1),
            _ => merged.push(b),
        }
    }
    merged
}

/// `H_k` at or above `from` (J1): the open intervals between the failing bands, in order, the last
/// reaching infinity; the first's start is the infimum, `κ_k`.
fn holds_above(fails: &[(f64, f64)], from: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut lo = from;
    for &(a, b) in fails {
        if b < lo {
            continue;
        }
        if a <= lo {
            lo = b;
            continue;
        }
        out.push((lo, a));
        lo = b;
    }
    out.push((lo, f64::INFINITY));
    out
}

/// The failing band that holds `kappa`.
fn band_at(fails: &[(f64, f64)], kappa: f64) -> Option<(f64, f64)> {
    fails.iter().copied().find(|b| b.0 <= kappa && kappa <= b.1)
}

fn in_ramp(s: &Sample, kappa: f64) -> bool {
    let w = s.w(kappa);
    w > 0.0 && w < 1.0
}

/// The first gap of `L` (consecutive kept samples more than one step apart: a dropped sample
/// with kept samples on both sides), its lower sample's `y`: the gap test refuses any gap (J2
/// (a), the lead's decision of 2026-12-11). Drops with no kept sample beyond them leave no trace
/// in the list and are not a gap.
fn gap_in(samples: &[Sample]) -> Option<f64> {
    samples.windows(2).find(|p| p[1].j - p[0].j > 1).map(|p| p[0].y())
}

/// What lies beyond an end sample of `L` (J2 (b)), dropped samples skipped: another's surface
/// where a sample of it cut `L` on that side, else the line's own end at ±0.2 m, or the samples'
/// end.
fn why_beyond(j: i32, cut: bool) -> Why {
    if cut {
        Why::Another
    } else if j.abs() == SAMPLES_EACH_SIDE {
        Why::LineEnd
    } else {
        Why::SamplesEnd
    }
}

/// The line `L` (J2) of a direction's whole line (in order of `y`, dropped samples absent): the
/// samples from `y = 0` outward up to the first sample of another's surface on each side, that
/// sample left out (a sample of another's surface at `y = 0` leaves `L` empty); and whether such a
/// sample cut it on the parent's side and on the child's.
fn line_l(line: &[Sample]) -> (Vec<Sample>, [bool; 2]) {
    // `s.j <= 0`, not `< 0`: a sample of another's surface at `y = 0` empties `L`. Written `< 0`
    // (the review rev-cutis/5's seed 4) no test fails, and none can: `L` then starts above
    // `y = 0` with no sample at or below it, so the crossing is not found on `L` and the
    // direction is refused `NoCrossing` either way (an equivalent change, by that reasoning).
    let below = line.iter().rev().filter(|s| s.j <= 0).find(|s| s.mark == Mark::Another).map(|s| s.j);
    let above = line.iter().filter(|s| s.j >= 0).find(|s| s.mark == Mark::Another).map(|s| s.j);
    if below == Some(0) {
        return (Vec::new(), [true, true]);
    }
    let (lo, hi) = (below.unwrap_or(i32::MIN), above.unwrap_or(i32::MAX));
    (line.iter().filter(|s| s.j > lo && s.j < hi).copied().collect(), [below.is_some(), above.is_some()])
}

/// What one direction gives before the joint's width is known.
struct Partial {
    dir: Direction,
    /// `L` ([`line_l`]).
    samples: Vec<Sample>,
    /// The whole line, labelled (for the joint's [`Counts`]).
    line: Vec<Sample>,
    /// The failing bands of C1 on `L` ([`failing_bands`]).
    fails: Vec<(f64, f64)>,
}

/// Steps 2 to 4 on one direction's whole line (`line` in order of `y`, dropped samples absent,
/// each sample labelled): `L` ([`line_l`]), and on it the crossing, C2 (refused past `cap`), `H_k`
/// and `κ_k`.
fn read_samples(line: Vec<Sample>, k: usize, bend: (f64, f64), tan_half: f64, cap: f64) -> Result<Partial, NotRead> {
    let faults = faults();
    let (samples, cut) = line_l(&line);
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
    if c2 > cap {
        return Err(NotRead::C2PastCap { k, needs: c2 });
    }
    let fails = failing_bands(&samples, bend);
    let holds = holds_above(&fails, c2.max(0.0));
    let width = holds[0].0;
    let longest_anywhere = line.windows(2).filter(|p| p[1].j - p[0].j == 1).map(|p| norm(sub(p[1].x, p[0].x))).fold(0.0, f64::max);
    let ends = match (samples.first(), samples.last()) {
        (Some(a), Some(b)) => [(a.y(), why_beyond(a.j, cut[0])), (b.y(), why_beyond(b.j, cut[1]))],
        _ => return Err(NotRead::NoCrossing { k }),
    };
    let dir = Direction { k, radius, crossing: (yp, yc), c2: (kp, kc), width, holds, ends, clearance: (f64::INFINITY, f64::INFINITY), delta: 0.0, longest_anywhere, samples: line.len() };
    Ok(Partial { dir, samples, line, fails })
}

/// The longest step between consecutive surface points (no gap between them) where either lies
/// in the crossing's interval or in the ramp at `kappa` (J5).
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

/// What a joint's reading came to: the width and its status, or the refusal; the counts (where
/// the reading reached `κ_j`); and the greatest of the directions' C2 needs (where all eight were
/// read: J4's fallback).
struct Reading {
    result: Result<(f64, Status), NotRead>,
    counts: Option<Counts>,
    c2: Option<f64>,
}

/// Reads one joint (section 2, steps 1 to 5): its eight lines from the field, read in order and
/// stopped at the first early refusal; and the field readings made.
fn read_joint(flesh: &Flesh, map: &[usize], rig: &[crate::rig::Bone], def: &JointDef) -> Result<(Reading, Evals), Refused> {
    let (line, lips) = line_of(flesh, map, def);
    let (p, d, dirs) = line_frame(rig, def);
    let theta = def.bend_deg.to_radians();
    let bend = dmath::sin_cos_f64(theta);
    let tan_half = dmath::tan_f64(theta / 2.0);
    let mut labeller = Labeller::of(flesh, &line).map_err(|bone| Refused::NoRule { joint: def.name, bone })?;
    let reading = read_lines(dirs.iter().map(|&n| line.samples(p, d, n)), |_, s| labeller.mark(s), lips, bend, tan_half, CAP);
    let labels = labeller.labels;
    Ok((reading, Evals { labels, ..line.evals() }))
}

/// The reading on given lines (one a direction, in order, each the whole line), each sample's
/// [`Mark`] given by `labels` (the direction and the sample; the unit tests give them by hand):
/// each direction's steps 2 to 4, stopped at the first early refusal (`NoCrossing`,
/// `C2PastCap`), then the joint's width and the checks at it ([`finish_joint`]).
fn read_lines(lines: impl IntoIterator<Item = Vec<Sample>>, mut labels: impl FnMut(usize, &Sample) -> Mark, lips: (f64, f64), bend: (f64, f64), tan_half: f64, cap: f64) -> Reading {
    let mut partials = Vec::with_capacity(DIRECTIONS);
    for (k, mut samples) in lines.into_iter().enumerate() {
        for s in &mut samples {
            s.mark = labels(k, s);
        }
        match read_samples(samples, k, bend, tan_half, cap) {
            Ok(p) => partials.push(p),
            Err(e) => return Reading { result: Err(e), counts: None, c2: None },
        }
    }
    finish_joint(partials, lips, bend, cap)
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
    (Line { flesh, own, subtree, whole: Cell::new(0), undivided: Cell::new(0) }, lips)
}

/// One direction's checks at the joint's width `width` (J1's rule, (2) to (4)), in order: C2
/// (unreachable), C1 (in no failing band, then the code's own test on every pair of `L`), the gap
/// test (J2 (a)), the window inside `L` (J2 (b): the parent's end, then the child's).
fn check_at(q: &Partial, width: f64, bend: (f64, f64)) -> Result<(), NotRead> {
    let k = q.dir.k;
    if width < q.dir.c2.0.max(q.dir.c2.1) {
        return Err(NotRead::C2AtFinal { k });
    }
    if let Some(band) = band_at(&q.fails, width) {
        return Err(NotRead::C1AtFinal { k, band: Some(band) });
    }
    if !c1_holds(&q.samples, width, bend) {
        return Err(NotRead::C1AtFinal { k, band: None });
    }
    if let Some(y) = gap_in(&q.samples) {
        return Err(NotRead::RunEnds { k, y, why: Why::Dropped });
    }
    for (end, s) in [q.samples.first(), q.samples.last()].into_iter().enumerate() {
        if let Some(s) = s.filter(|s| in_ramp(s, width)) {
            return Err(NotRead::RunEnds { k, y: s.y(), why: q.dir.ends[end].1 });
        }
    }
    Ok(())
}

/// The joint's [`Counts`] at its width `width` (`κ_j`), summed over its directions: the
/// directions whose `H_k` above C2's width has more than one interval; on each whole line, the
/// samples inside the window (`[y_p, y_c]` of `L`, or the ramp at `width`) of another's surface,
/// and those whose kept label is joined with a part outside `S`. `fallback_by_c2` is set where
/// the joint falls back ([`settle`]).
fn counts_at(partials: &[Partial], width: f64) -> Counts {
    let mut c = Counts::default();
    for q in partials {
        c.c1_split_directions += u16::from(q.dir.holds.len() > 1);
        let (yp, yc) = q.dir.crossing;
        for s in q.line.iter().filter(|s| (s.y() >= yp && s.y() <= yc) || in_ramp(s, width)) {
            match s.mark {
                Mark::Another => c.another_in_window += 1,
                Mark::Joint { joined_outside: true } => c.joined_least_outside_in_window += 1,
                Mark::Joint { joined_outside: false } => {}
            }
        }
    }
    c
}

/// Step 5 and J1's checks at the joint's width on the directions read: the greatest of their
/// widths, `δ` (J5) and the chord margin; the cap; each direction's checks in order
/// ([`check_at`]); each direction's clearance.
fn finish_joint(mut partials: Vec<Partial>, lips: (f64, f64), bend: (f64, f64), cap: f64) -> Reading {
    let greatest = partials.iter().map(|q| q.dir.width).fold(0.0, f64::max);
    for q in &mut partials {
        q.dir.delta = longest_step(&q.samples, q.dir.crossing, greatest);
    }
    let delta = partials.iter().map(|q| q.dir.delta).fold(0.0, f64::max);
    let chord = (lips.0 + lips.1) * delta;
    let width = greatest + chord;
    let counts = Some(counts_at(&partials, width));
    let c2 = Some(partials.iter().map(|q| q.dir.c2.0.max(q.dir.c2.1)).fold(f64::NEG_INFINITY, f64::max));
    let refused = |e| Reading { result: Err(e), counts, c2 };
    // A width that is not a number is past the cap too.
    if width.is_nan() || width > cap {
        return refused(NotRead::PastCap { width });
    }
    for q in &partials {
        if let Err(e) = check_at(q, width, bend) {
            return refused(e);
        }
    }
    for q in &mut partials {
        let down = q.fails.iter().filter(|b| b.1 < width).map(|b| width - b.1).fold(f64::INFINITY, f64::min);
        let up = q.fails.iter().filter(|b| b.0 > width).map(|b| b.0 - width).fold(f64::INFINITY, f64::min);
        q.dir.clearance = (down, up);
    }
    let status = Status::Read { directions: partials.into_iter().map(|q| q.dir).collect(), greatest, chord, lips, delta };
    Reading { result: Ok((width, status)), counts, c2 }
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

/// A joint's width from its reading (`None` where the text names it an estimate): read where the
/// reading holds; else J4's estimate named with the refusal (the greater of `ρ(θ) r` and the
/// greatest C2 need where all eight directions were read, `ρ(θ) r` alone where the reading
/// stopped before the joint's width), or the text's reason. `estimate` gives the station's or
/// the girth's radius and where it comes from.
fn settle(def: &JointDef, reading: Option<Reading>, evals: Evals, estimate: impl FnOnce() -> Result<(f64, String), Refused>) -> Result<JointWidth, Refused> {
    let (refused, counts, c2) = match reading {
        Some(Reading { result: Ok((width, status)), counts, .. }) => return Ok(JointWidth { def: *def, width, status, counts, evals }),
        Some(Reading { result: Err(e), counts, c2 }) => (Some(e), counts, c2),
        None => (None, None, None),
    };
    let (radius, from) = estimate()?;
    let rho_r = rho(def.bend_deg).unwrap_or(0.0) * radius;
    let counts = counts.map(|c| Counts { fallback_by_c2: refused.is_some() && c2.is_some_and(|need| need > rho_r), ..c });
    let (width, why) = match (&refused, c2) {
        (Some(r), Some(c)) => (rho_r.max(c), format!("not read: {r}; the estimate is the greater of rho(theta) r and the greatest of the eight directions' C2 needs ({:.3} mm)", c * 1e3)),
        (Some(r), None) => (rho_r, format!("not read: {r}; the estimate is rho(theta) r alone, a possible C2 miss")),
        (None, _) => (rho_r, def.why_not.to_owned()),
    };
    Ok(JointWidth { def: *def, width, status: Status::Estimate { why, refused, radius, from, c2 }, counts, evals })
}

/// One joint's width: read where `def` says so and the reading holds; else the estimate, named
/// with the reading's refusal or the text's reason ([`settle`]).
fn joint_width(man: &Homo, flesh: &Flesh, map: &[usize], rig: &[crate::rig::Bone], def: &JointDef) -> Result<JointWidth, Refused> {
    let (reading, evals) = if def.how == How::Read {
        let (r, e) = read_joint(flesh, map, rig, def)?;
        (Some(r), e)
    } else {
        (None, Evals::default())
    };
    settle(def, reading, evals, || estimate(man, def))
}

/// A person's skin widths (FABRICA section 2, "The skin widths, read on the field"; build items
/// 2 and 2c-1): the map, every joint's width read or named as an estimate, every node's, on the
/// person's own field (`field`, [`Homo::field`]). Refused: a part with no rig bone, a joint's
/// bone missing, a read joint's bone of `S` with no label rule, or widths the rule's tree
/// refuses.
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
