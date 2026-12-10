//! Named nodes placed on a body's true surface from its field alone, with no mesh (*vinculum*, the
//! tie: docs/design/NERVUS.md, "The mesh tied to the field", section 2 and build-list item 2).
//!
//! A [`Node`] is a named place of the generator, in data: its name (the generator's own address,
//! in a fixed grammar: [`name_ok`]), its [`Kind`] and bone, an origin in the bone's frame (`t`
//! unrestricted, plus an offset toward the bone's side and across it), a 3D unit direction in the
//! bone's frame (along, toward the side, across), the part whose surface is meant ([`Target`]), the
//! twin rule ([`Twin`]), a station ray's identity as fields ([`StationRay`]) and three values:
//! **asked** (the generator's number), **got** (on the field's surface, with its band) and **mesh**
//! (empty until [`mesh_at`] reads a level of the body's mesh at the nodes).
//!
//! A joint (or a corpus landmark the generator places as a bone's end) is its skeleton point, as
//! `skeleton.point` reads it; one with an offset or a direction, or away from a bone's end, is
//! refused by name, never answered with the bone's end. Every other node is placed by **one ray of
//! its own** from its origin `c` along its direction `d`: the segment from `c` to an inner point is
//! covered by balls the field certifies inside (the field is 1-Lipschitz, so a value `v` read
//! within caro's slack `σ` frees a ball of radius `|v| − σ`), the inner point is certified inside
//! and an outer point outside (`ambitus`'s pair, read by its own reader and search, shared, not
//! copied). Together: the segment from `c` to the inner point holds no point of the surface and the
//! outer point is outside, so **the first crossing of the surface along the ray lies between
//! them**: the reading `node.surface` is their middle, within half their distance (and the points'
//! rounding), and `node.point` its 3D point, each coordinate a reading. It rests on caro's slack
//! (counted and tested, not proved) and on the field's bound B (DISTANCE_FIELDS 7.15 E0), as every
//! reading of the field does.
//!
//! The crossing is then labelled by `cujus` at `δ` = the half width and the rounding: another
//! part's surface certainly is **not placed** ([`Why::Another`], the part named) for a ray meant
//! for its bone's own, and **flagged** ([`Flag::Another`]) for one meant for the body's outline;
//! "not certainly own nor another's" is placed and flagged ([`Flag::Joined`]). A crossing farther
//! than [`CAP`] times the distance asked is not placed ([`Why::FartherThanCap`]), so a ray never
//! runs through the trunk to the far side of the body. No certified pair, an origin not certified
//! inside, a ray that cannot be covered to its inner point (it may cross the surface first): **not
//! placed**, with the reason as data ([`Why`], [`Miss`]). A station whose asked point lies certainly
//! inside another part is **buried** ([`Buried`]): listed apart, never placed far away.
//!
//! Bounded, each ceiling hard: at most [`MAX_NODES`] nodes a body (the rest named as left out),
//! [`MAX_NODE_EVALUATIONS`] readings of the field a node at each band (the search's own readings
//! counted before it starts: a band stops at its ceiling, [`Miss::Ceiling`]) and
//! [`MAX_BODY_EVALUATIONS`] a body, labels and burial checks included (a node that would pass it
//! is not placed, [`Why::BodyCeiling`]), at most [`MAX_BANDS`] bands. Deterministic (F2): basic
//! operations and square roots in `f64`, no hashed containers. Only this file mints
//! `node.surface` and `node.point`; [`calibrated`] lists them with their cases.
//!
//! **Feature nodes** (docs/design/FABRICA.md, "Features at the nodes", section 2; build item 1): a
//! node may hang from a **parent**, named (never an index: nodes are buried or left out), that
//! comes before it in the list and is on the same bone. Its origin is the parent's *asked* point
//! (a point-asked node's point, a ray-asked node's ray origin; never a placed point: placing never
//! feeds shaping) plus its own `t` and offset in that bone's frame, so the chain's root's bone
//! frame holds every offset of the chain. A node carries a table of named [`Number`]s, the corpus
//! dimensions a place serves, its kind (an [`Kind::Extreme`] is asked and not yet read), a target
//! that may name the feature's own parts ([`Target::Parts`]), its twin as the plan paired it
//! ([`Twin`]), and whether its feature is in numbers only ([`Why::InNumbersOnly`]: listed with its
//! asked point, never placed, no reading spent). Nothing here knows a bone's name, a digit count, a
//! side or a feature list: those are the plan's ([`homo_nodes`] is the human plan's).
//!
//! **Distances** (build item 6; `vinculum/distantia.rs`): how far a mesh's point is from the
//! surface its field gives, as `[d_lo, d_hi]` through the part's transform ([`ToModel`], its
//! singular values certified), by the one reading function ([`side`]): [`off`] for a point,
//! [`tie_vertices`] for a mesh. The instruments `tie.near` and `tie.far` are declared here and
//! minted there only.
//!
//! **The mesh at a node** (NERVUS.md 8a, part 2; build item 8a.2; [`mesh_at`]): for one level of a
//! body's mesh, each node's nearest face and point (`nervus::proximus`, 8a.1) and its distance
//! with an interval: `[d̂ − s_max e − η_M, d̂ + s_max e + η_M]`, `e` the ball of the point's three
//! coordinate readings' bounds (a crossing's `node.point`, a joint's point; 0 for an asked point,
//! exact) and
//! `η_M` 8a.1's `eta` plus `ρ_A(o)` ([`ToModel::apply_rounding`]), since this item computes `A o`.
//! A crossing also gets **the error along its own ray**: the ray's first hit on the mesh at `t_M`
//! (watertight), so the mesh stands `[t_M − t_hi, t_M − t_lo] · |A d|` beyond the field's surface
//! (positive outside), `[t_lo, t_hi]` the crossing's `node.surface` reading within its bound
//! (which holds the text's `[lo, hi]`); "exact but for the hit's rounding", which is not bounded
//! ([`AlongRay::lo`] says its size); no hit within the node's cap, said ([`Along::NoHit`]); a
//! crossing whose place along its ray was not measured, said ([`Along::NotMeasured`]). A point,
//! and an asked point (labelled
//! [`Of::Asked`], never the mesher's error), get the winding number's judgement at the point
//! (`inversa::winding_number`, shared through `proximus`, and `proximus::judge` with `ρ_A`
//! counted) and the field's depth there ([`Depth`], item 6's `[d_lo, d_hi]`); a crossing gets the
//! judgement at its ray's origin. Up to [`MESH_AT_VERTICES`] nearest places (copies once, with
//! their count: [`NearVertex`]); the bone weights wait for the binding ([`Weights::NotBound`]).
//! Each reading names the level it was read on ([`Level`]); the call returns its work
//! ([`MeshWork`]), whose winding sums are its cost.

use super::ambitus::{find, Found, Point, Reader, Side, FIND_MOST};
use super::cujus::{self, Rule, Whose};
use super::sectio::{self, frame, Skeleton};
use crate::caro::Flesh;
use crate::homo::{self, Homo};
use specula_core::numerus::{up, Calibrated, Instrument, Measured, NotMeasured, Unit};
use std::collections::BTreeMap;
use std::fmt;

/// Most nodes one body lists (NERVUS.md, section 2: `MAX_PARTS` bones, each with two joints,
/// `MAX_STATIONS` stations and a handful of places).
pub const MAX_NODES: usize = 1024;
/// Most readings of the field (the body's and its parts') one node takes at one band.
pub const MAX_NODE_EVALUATIONS: usize = 20_000;
/// Most readings of the field all of one body's nodes take; past it the rest are not placed.
pub const MAX_BODY_EVALUATIONS: usize = 4_000_000;
/// Most bands one placement tries.
pub const MAX_BANDS: usize = 4;
/// The bands a person's nodes are tried at, metres, in order (the first that certifies is kept).
pub const BANDS: [f64; 3] = [1.0e-3, 2.0e-3, 4.0e-3];
/// The band's least and greatest, metres (as `ambitus`).
pub const BAND: (f64, f64) = super::ambitus::BAND;
/// Most bytes of a node's name.
pub const MAX_NAME: usize = 128;
/// Most numbers one node carries ([`Node::numbers`]).
pub const MAX_NUMBERS: usize = 64;
/// Most corpus dimensions one place serves ([`Node::serves`]), and most parts one target names
/// ([`Target::Parts`]).
pub const MAX_SERVES: usize = 16;
/// Most terms of the named sum a source range sits on ([`Sum::terms`]).
pub const MAX_SUM_TERMS: usize = 4;
/// The most `|t|` along a bone and the most offset off it, in bone lengths and metres.
pub const REACH: (f64, f64) = (8.0, 10.0);
/// The rays round a station, in the bone's frame `[side, across]`: ray `k` of `n` points at
/// `360 k / n` degrees from the frame's side axis toward its across axis (here `n` = 4; a ring of
/// 64 is named the same way, `@0` to `@63`). On a limb the side axis points away from the body
/// and the across axis to the front, so the four are the side, the front, the other side and the
/// back. Off the limbs they are whatever the bone's frame (`sectio::frame`) makes them: on the
/// clavicle ray 1 points down (about `[-0.18, -0.98, 0]` on the median man).
pub const RING: [[f64; 2]; 4] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
/// The cap on a crossing, relative to the distance asked: a capped ray is not placed past
/// `CAP × asked + band`, whether it is meant for its bone's own surface or for the body's outline
/// ([`Target::Any`], whose distance asked is the outline's own: [`OUTLINE`]). The engine's own
/// choice (reviews 3 and 4 of NERVUS item 2), not derived: it stops a ray that ran through the
/// body (1.43 m from the collar to the opposite sole) from being answered as a crossing.
pub const CAP: f64 = 2.0;
/// The stations whose named rays ask for the body's outline, not the bone's own surface (bone,
/// station, rays): [`Target::Any`], flagged with the part met, asked half the body's bideltoid
/// breadth from the bone's axis (the generator's outline measure at the shoulders, the number its
/// shoulder station is built from and checked against). The engine's choice (review 3): the
/// chest's shoulders station's side rays meet the upper arm, whose side is the body's outline there.
pub const OUTLINE: [(&str, &str, [usize; 2]); 1] = [("chest", "shoulders", [0, 2])];
/// The body's measure an [`OUTLINE`] ray asks half of (millimetres in the corpus).
const OUTLINE_MEASURE: &str = "bideltoid_breadth";

/// What every surface reading rests on.
const RESTS_ON: &str = "rests on caro's slack (counted and tested, not proved) and on the field's bound B (7.15 E0)";

/// Where a named node's ray first meets the body's surface ([`place`]).
static SURFACE: Instrument = Instrument::new(
    "node.surface",
    Unit::M,
    "a caro body's field read on one ray from a named node's origin along its direction (no mesh)",
    "the first crossing of the surface along the ray, as a distance from the origin: [origin, inner point] covered by balls the 1-Lipschitz field frees by |v| - slack - off-ray - 3 eta, the inner point certified inside and the outer outside; the middle of the two along the ray, within half their distance and 3 eta; rests on caro's slack (counted and tested, not proved) and on B",
);

/// One coordinate of that crossing's point in the body's frame ([`Crossing::point`]).
static POINT: Instrument = Instrument::new(
    "node.point",
    Unit::M,
    "a caro body's field read on one ray from a named node's origin along its unit direction d (no mesh)",
    "coordinate k of origin + m d, m the node.surface reading: the crossing lies within node.surface's bound e of m along the ray, so within e of the point (a ball) and within e |d_k| and the sum's rounding on coordinate k; rests on caro's slack (counted and tested, not proved) and on B",
);

/// How far a mesh's point is at least from the body's surface ([`Off::near_reading`]; NERVUS.md,
/// "The mesh tied to the field", section 1, D1). Minted in `vinculum/distantia.rs` only.
static NEAR: Instrument = Instrument::new(
    "tie.near",
    Unit::M,
    "a mesh's point (model frame) against the caro body's field it was made from, through the part's transform A (field frame to model)",
    "dist(y, Z) read from below: d_lo = s_min (min(|lo|, |hi|) - rho) where side(q) = [F - slack, F + slack] is certified (the free ball, 1-Lipschitz), 0 where it is not; given with D2's d_hi as the reading d_lo within d_hi - d_lo (the record keeps both ends); s_min A's least singular value rounded down, rho the rounding of q = fl32(A^-1 y); rests on caro's slack (counted and tested, not proved) and on B",
);

/// How far a mesh's point is at most from the body's surface ([`Off::far_reading`]; D2).
static FAR: Instrument = Instrument::new(
    "tie.far",
    Unit::M,
    "a mesh's point (model frame) against the caro body's field it was made from, through the part's transform A (field frame to model)",
    "dist(y, Z) read from above: d_hi = s_max (max(|t_a|, |t_b|) + rho + rho_ends), side certified with opposite signs at q + t_a u and q + t_b u (the field is continuous, so it is 0 between), found by doubling from 0.25 mm to 1.6 cm and bisection; not measured where no bracket is found under the cap; given as d_hi within d_hi - d_lo; rests on caro's slack (counted and tested, not proved) and on B",
);

/// What a node is (NERVUS.md, section 2's table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A bone's head or tail: inside the body, its skeleton point.
    Joint,
    /// One ray of the ring round a section's place along a bone: on the surface.
    Station,
    /// A direction across a bone at `t` (homo's `Place`): on the surface.
    Place,
    /// A corpus landmark the frame defines and the generator places as a bone's end: as a joint
    /// (a landmark placed by a ray is a [`Kind::Place`] that [`Node::serves`] its dimensions).
    Landmark,
    /// An extreme of a surface or the corner of a crease, asked by its direction and its region
    /// (its [`Target`]) and read by the extremum instrument (FABRICA, "Features at the nodes",
    /// section 8), not yet built: never `node.surface` ([`Why::NotRead`]).
    Extreme,
}

/// Whose surface a node's ray is meant to meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The bone's own (its part and the swells on it): another's certainly is not placed.
    Own,
    /// Any part's (the body's outline): the first crossing whatever made it, flagged with the part
    /// met where that is not the bone's own.
    Any,
    /// The named parts' ([`part_name`]'s names: a feature's own parts, such as a nose on a head
    /// bone): a crossing certainly another's than these is not placed; the bone's own counts only
    /// where its name is listed. 1 to [`MAX_SERVES`] names, each a part's.
    Parts(Vec<String>),
}

/// A node's twin, as the plan paired it (never read off a suffix here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Twin {
    /// Not a twin.
    None,
    /// The plan's twin of the named node (another node of the list, never itself: [`place_all`]
    /// refuses either, [`Refused::Twin`]): by a mirror or by a turn about an axis (n-fold, the
    /// twin's own numbers on the turned bone). A mirror twin is the reflection in the plan's mirror
    /// plane: the components of the offset and of the direction along the mirror's normal,
    /// expressed in the bone's frame, negated. On a middle bone (one in the mirror plane) that is
    /// [`mirror_twin`], the one way a plan makes it (never a component negated by hand: a bone
    /// along +Y with no side has side X and across −Z, so for the human plan's mirror X = 0 it is
    /// the side components, `offset[0]` and `direction[1]`, not the across ones). On an `_r` bone
    /// the twin bone's frame is the mirror's with its front reversed, `(m e) × (m s) = −m (e × s)`,
    /// so the reflection of a node on the `_l` bone is, on the `_r` bone, the same `t` and numbers
    /// with the across components negated ([`homo_nodes`]). Exact only where every offset of the
    /// chain is written in a frame the map takes to itself.
    Of(String),
}

/// Where a node's number comes from (FABRICA, "Features at the nodes", section 3). A corpus
/// dimension's name and a filed id are each 1 to [`MAX_NAME`] bytes of ASCII letters, digits, `_`,
/// `-` or `.` ([`Bad::Source`] otherwise).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A corpus dimension, by its name (`specula-corpus`).
    Corpus(String),
    /// A filed source in `docs/research/library/`, by its id.
    Filed(String),
    /// The engine's own estimate.
    Engine,
}

/// One named number a node carries: returned with the node, read by nothing here.
#[derive(Clone, Debug, PartialEq)]
pub struct Number {
    /// One word of the name grammar, unique in the node.
    pub name: String,
    /// Finite.
    pub value: f64,
    pub unit: Unit,
    pub source: Source,
    /// Its source range, beside the generator's (which the generator keeps: FABRICA section 11,
    /// "Ranges"). [`SourceRange::NotSourced`] unless one is given ([`Number::with_range`]).
    pub range: SourceRange,
    /// The sample its filed source measured or specified (FABRICA section 11, build item (b)):
    /// only on a [`Source::Filed`] number, never a non-commercial one ([`Bad::NonCommercial`]).
    /// `None` where no sample is given ([`Number::with_sample`]).
    pub sample: Option<Sample>,
    /// What other sources read for it, compared against only: at most [`MAX_COMPARED`] records,
    /// read by nothing that makes a value (a non-commercial source appears only here).
    pub compared: Vec<Compared>,
    /// Where its value or its range is made from the other sex's rows of a sample (FABRICA section
    /// 11, "the man's ratio, her dimension: the engine's own extension"): whose rows and the rule.
    /// A sample of rows not the person's is taken only with it ([`Bad::OtherRows`]). `None` where
    /// no sample of the number is of the other sex's rows ([`Number::with_extension`]).
    pub extension: Option<Extension>,
}

/// A number made from the other sex's rows of its sample (FABRICA section 11, "How a value is
/// scaled to the person" and "Women"): whose rows (men or women, never both) and the rule, as the
/// text words it ([`text_ok`]'s grammar: 1 to [`MAX_NAME`] bytes of printable ASCII). It labels a
/// number whose own sample or source range's sample is of `rows` ([`Bad::Extension`] otherwise),
/// given to a person not of `rows`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    pub rows: Sexes,
    pub rule: String,
}

impl Number {
    /// A number with no source range ([`SourceRange::NotSourced`]), no sample, nothing compared
    /// and no extension.
    pub fn new(name: impl Into<String>, value: f64, unit: Unit, source: Source) -> Number {
        Number { name: name.into(), value, unit, source, range: SourceRange::NotSourced, sample: None, compared: Vec::new(), extension: None }
    }

    /// The same number labelled as made from the other sex's rows ([`Extension`]).
    pub fn with_extension(self, extension: Extension) -> Number {
        Number { extension: Some(extension), ..self }
    }

    /// The same number with its source range.
    pub fn with_range(self, range: SourceRange) -> Number {
        Number { range, ..self }
    }

    /// The same number with its filed source's sample.
    pub fn with_sample(self, sample: Sample) -> Number {
        Number { sample: Some(sample), ..self }
    }

    /// The same number with one more "compared against" record.
    pub fn with_compared(mut self, compared: Compared) -> Number {
        self.compared.push(compared);
        self
    }

    /// The first id this number takes as a source that names a non-commercial study
    /// ([`NON_COMMERCIAL`]), or the study of a sample it takes as a source that is licensed
    /// non-commercial: its filed source, its sample, its source range's source, named sample and
    /// sample. Its "compared against" records are not sources and are not read here.
    pub fn non_commercial_source(&self) -> Option<&str> {
        fn sample(s: &Sample) -> Option<&str> {
            (s.licence == Licence::NonCommercial || non_commercial(&s.study).is_some()).then_some(s.study.as_str())
        }
        fn named(id: &str) -> Option<&str> {
            non_commercial(id).map(|_| id)
        }
        let filed = match &self.source {
            Source::Filed(id) => named(id),
            _ => None,
        };
        let range = match &self.range {
            SourceRange::Range(r) => {
                let human = match &r.kind {
                    RangeKind::Human { sample } => named(sample),
                    RangeKind::Spread { .. } => None,
                };
                named(&r.source).or(human).or_else(|| sample(&r.sample))
            }
            _ => None,
        };
        filed.or_else(|| self.sample.as_ref().and_then(sample)).or(range)
    }

    /// Where the number lies outside its source range: what is read (its value, or its sum's)
    /// and the range. `None` with no range, or inside it (the ends included).
    pub fn outside(&self) -> Option<(f64, &Ranged)> {
        let SourceRange::Range(r) = &self.range else { return None };
        let read = r.read(self);
        (!(read >= r.least && read <= r.most)).then_some((read, r))
    }
}

/// What kind of range a source gives (FABRICA section 11, "Ranges": the rule, in order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeKind {
    /// A measured mean ± 3 SD of one named sample (an id in [`Source`]'s grammar): that sample's,
    /// and another population may lie outside it.
    Human { sample: String },
    /// The spread of `points` specifications or design values: not a range of people.
    Spread { points: u32 },
}

impl RangeKind {
    /// A word for the kind, to group by.
    pub fn code(&self) -> &'static str {
        match self {
            RangeKind::Human { .. } => "human",
            RangeKind::Spread { .. } => "spread",
        }
    }
}

/// A named sum of a node's numbers that a range sits on, read as that sum (FABRICA section 11:
/// P5's `set + back`, whose terms are carried by different nodes, so its value is given here).
#[derive(Clone, Debug, PartialEq)]
pub struct Sum {
    /// One word of the name grammar.
    pub name: String,
    /// The numbers summed, by name: 2 to [`MAX_SUM_TERMS`] words.
    pub terms: Vec<String>,
    /// The sum's value (finite), in `unit`.
    pub value: f64,
    pub unit: Unit,
}

/// A source range: its kind, its ends (rounding applied: each printed value widened by half its
/// last printed digit), in the number's unit or its sum's, and the filed source's id.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranged {
    pub kind: RangeKind,
    /// Finite, `least <= most`.
    pub least: f64,
    pub most: f64,
    /// The filed source's id, in [`Source`]'s grammar.
    pub source: String,
    /// The sample the range is of (FABRICA section 11: a source's population is always kept on
    /// the number). A human range's is a measured mean's; a spread's is not.
    pub sample: Sample,
    /// The named sum it sits on (`None`: the number itself).
    pub sum: Option<Sum>,
}

impl Ranged {
    /// What the range is read against: the sum's value, or the number's.
    pub fn read(&self, n: &Number) -> f64 {
        self.sum.as_ref().map_or(n.value, |s| s.value)
    }
}

/// The source range a number carries (FABRICA section 11, "Ranges").
#[derive(Clone, Debug, PartialEq)]
pub enum SourceRange {
    /// No source gives one (the text's "not sourced").
    NotSourced,
    /// A source contradicts the default and it is not yet resolved: no range; the text item that
    /// resolves it (an id in [`Source`]'s grammar, `fabrica.11.f`).
    Unresolved { item: String },
    /// The text gives a range today's default lies outside, because the build item named
    /// re-sources the default: not carried until that item (`fabrica.11.c`).
    Owed { item: String },
    /// A range.
    Range(Ranged),
}

impl SourceRange {
    /// A word for the kind of statement, to group by.
    pub fn code(&self) -> &'static str {
        match self {
            SourceRange::NotSourced => "not_sourced",
            SourceRange::Unresolved { .. } => "unresolved",
            SourceRange::Owed { .. } => "owed",
            SourceRange::Range(r) => r.kind.code(),
        }
    }
}

/// Most "compared against" records one number carries ([`Number::compared`]).
pub const MAX_COMPARED: usize = 4;

/// What a filed number is (FABRICA section 11, "What each source is"; build item (b)): a design
/// value or a dummy specification is labelled as that, never as a measured mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Statistic {
    /// A mean measured on people (with its SD where printed).
    MeasuredMean,
    /// A design value: a regression estimate at a percentile (Young 1988).
    DesignValue,
    /// A dummy's specification: one coordinate each, no people (Robbins 1983's landmarks).
    DummySpecification,
    /// A point read off a clay form (Robbins 1983's midlines).
    ClayPoint,
}

impl Statistic {
    /// A word for the statistic.
    pub fn code(self) -> &'static str {
        match self {
            Statistic::MeasuredMean => "measured_mean",
            Statistic::DesignValue => "design_value",
            Statistic::DummySpecification => "dummy_specification",
            Statistic::ClayPoint => "clay_point",
        }
    }
}

/// A source's licence, as the owner's decisions of 2026-12-07 sort them (FABRICA section 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Licence {
    PublicDomain,
    /// CC BY (any version).
    CcBy,
    /// No licence statement found: used, labelled, by the owner's decision.
    UnclearUsed,
    /// A non-commercial licence: never a number's source, only compared against
    /// ([`Bad::NonCommercial`]).
    NonCommercial,
}

impl Licence {
    /// A word for the licence.
    pub fn code(self) -> &'static str {
        match self {
            Licence::PublicDomain => "public_domain",
            Licence::CcBy => "cc_by",
            Licence::UnclearUsed => "unclear_used",
            Licence::NonCommercial => "non_commercial",
        }
    }
}

/// How many of one sex a sample holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// So many (at least 1).
    Of(u32),
    /// The source has them and does not say how many.
    NotGiven,
    /// The sample has none of that sex.
    Absent,
}

impl Count {
    /// A word for the count's kind (`of`, `not_given`, `absent`).
    pub fn code(self) -> &'static str {
        match self {
            Count::Of(_) => "of",
            Count::NotGiven => "not_given",
            Count::Absent => "absent",
        }
    }
}

/// A sample's n by sex (FABRICA section 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Men and women counted apart.
    BySex { men: Count, women: Count },
    /// Both sexes counted together (at least 1).
    Pooled { n: u32 },
    /// No people: specifications.
    NoPeople,
}

/// Whose rows of the sample the value is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sexes {
    Men,
    Women,
    /// Both sexes (pooled, or rows of both).
    Both,
}

impl Sexes {
    /// A word for the rows.
    pub fn code(self) -> &'static str {
        match self {
            Sexes::Men => "men",
            Sexes::Women => "women",
            Sexes::Both => "both",
        }
    }
}

/// A sample's ages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Age {
    /// From `least` to `most` years (`least <= most`).
    Years { least: u32, most: u32 },
    /// As the source words it, without numbers ([`text_ok`]'s grammar): "young adults".
    Said(String),
    /// The source does not say, or the sample has no people.
    NotGiven,
}

/// The sample behind a filed number or a source range (FABRICA section 11, build item (b)):
/// population, n by sex, age, statistic and licence. A source's population is never a reason to
/// refuse it and is always kept on the number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// The study, in [`Source`]'s grammar (`young-1988`): several studies share one filed id
    /// (B10's `.section1_3` holds Vasanthakumar, Wu and Gao).
    pub study: String,
    /// The population, as the source gives it ([`text_ok`]'s grammar).
    pub population: String,
    /// Whose rows the value is from.
    pub sex: Sexes,
    pub size: Size,
    pub age: Age,
    pub statistic: Statistic,
    pub licence: Licence,
}

/// A "compared against" record (FABRICA section 11): what another source reads for a number,
/// beside it and never feeding it ("ours v; that study reads w"). The only place a
/// non-commercial source appears.
#[derive(Clone, Debug, PartialEq)]
pub struct Compared {
    /// The filed id it is read from, in [`Source`]'s grammar.
    pub source: String,
    pub sample: Sample,
    /// What that study reads (finite), in `unit`.
    pub reads: f64,
    pub unit: Unit,
    /// How it is read, where it is not the number's own quantity ([`text_ok`]'s grammar, or empty).
    pub note: String,
}

/// The non-commercial studies (FABRICA section 11, the owner's decisions of 2026-12-07): never a
/// number's source, compared against only. Each: its name and licence, its first author, its year,
/// and the article's own keys (its DOI, its PMC id).
///
/// **This list catches the two known studies by name, and nothing else.** An id names one when,
/// split into tokens on every byte but ASCII letters and digits and compared without case, it holds
/// the author as a whole token and the year as a whole token (`gao-y-2025`, `alabi-et-al-2016`), or
/// the token author-and-year (`Gao2025_qims_webfetch`), or, with every byte but ASCII letters and
/// digits dropped, one of the article's keys (`10.4103_0300-1652.188351`). A name that merely holds
/// the author is not one (`zhigao-2025`). A two-digit year is not caught (`gao-25.table2`).
///
/// The structural rule is the other one: a number filed in a research file that records samples
/// carries its sample ([`SAMPLED_FILES`], [`Bad::Unsampled`]), and a sample licensed
/// [`Licence::NonCommercial`] is refused as a source. A new non-commercial study must be added here
/// and carry `Licence::NonCommercial` on its sample.
pub const NON_COMMERCIAL: [(&str, &str, &str, &[&str]); 2] = [
    ("Gao 2025 (CC BY-NC-ND 4.0)", "gao", "2025", &["qims241113"]),
    ("Alabi 2016 (CC BY-NC-SA 3.0)", "alabi", "2016", &["pmc4995814", "03001652188351"]),
];

/// The non-commercial study an id names ([`NON_COMMERCIAL`]), if any.
pub fn non_commercial(id: &str) -> Option<&'static str> {
    let lower = id.to_ascii_lowercase();
    let keyed: String = lower.bytes().filter(u8::is_ascii_alphanumeric).map(char::from).collect();
    let tokens = || lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty());
    NON_COMMERCIAL
        .iter()
        .find(|(_, author, year, keys)| {
            let by_name = tokens().any(|t| t == *author) && tokens().any(|t| t == *year);
            let joined = tokens().any(|t| t.strip_prefix(author).is_some_and(|rest| rest == *year));
            by_name || joined || keys.iter().any(|k| keyed.contains(k))
        })
        .map(|(name, ..)| *name)
}

/// The research files whose filed numbers carry the sample their source measured or specified
/// ([`Bad::Unsampled`]), by the id's prefix: B10's (FABRICA section 11), A9's (section 12, the
/// fingers' thickness: the lead's decision of 2026-12-08) and A10's (section 12, "The toes,
/// placed", decision (i)) and B11's (section 11, the face's anchor: Kennedy's men of 1965, build
/// item (L-a)). B1's and B9's filed numbers carry no sample yet: their samples are owed. Each
/// prefix is a whole file stem.
pub const SAMPLED_FILES: [&str; 4] = ["B10-measured-landmarks-hands-feet-trunk", "A9-hand-dimensions", "A10-foot-dimensions", "B11-eye-height-sellion-orbit-toes-fingers"];

/// Free text of a sample (a population, an age as worded, a note): 1 to [`MAX_NAME`] bytes of
/// printable ASCII.
fn text_ok(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_NAME && text.bytes().all(|b| (0x20..0x7f).contains(&b))
}

/// Whether a sample is one: its study an id, its population text, its counts at least 1, the
/// rows' sex present in its counts, its ages in order.
fn sample_ok(s: &Sample) -> bool {
    let size = match s.size {
        Size::BySex { men, women } => {
            let some = |c: Count| c != Count::Absent && c != Count::Of(0);
            !matches!(men, Count::Of(0)) && !matches!(women, Count::Of(0)) && (some(men) || some(women)) && match s.sex {
                Sexes::Men => some(men),
                Sexes::Women => some(women),
                Sexes::Both => some(men) && some(women),
            }
        }
        Size::Pooled { n } => n >= 1,
        Size::NoPeople => true,
    };
    let age = match &s.age {
        Age::Years { least, most } => least <= most,
        Age::Said(text) => text_ok(text),
        Age::NotGiven => true,
    };
    id_ok(&s.study) && text_ok(&s.population) && size && age
}

/// Whether a number's samples are ones ([`Bad::Sample`]): its own only on a filed number; its
/// range's a measured mean's for a human range and not for a spread; at most [`MAX_COMPARED`]
/// records, each with a filed id, a sample, a finite reading and its note empty or text
/// ([`Bad::Sample`]); and a number filed in one of [`SAMPLED_FILES`] carries its sample
/// ([`Bad::Unsampled`]). `index` is the number's.
///
/// Its extension ([`Extension`]), if any: rows of one sex, its rule text, and a sample of the
/// number's (its own or its range's) of those rows, else [`Bad::Extension`]. Given `person`, whose
/// rows the person's numbers are of (a plan's [`crate::nervus::planum::Plan::rows`]): a sample of
/// the number's of one sex's rows not the person's is taken only with an extension of those rows
/// ([`Bad::OtherRows`] otherwise), and an extension of the person's own rows is [`Bad::Extension`].
/// With no person (a plan of no sex, a body's own nodes) the rows are not compared.
fn samples_ok(index: usize, n: &Number, person: Option<Sexes>) -> Result<(), Bad> {
    if !samples_whole(n) {
        return Err(Bad::Sample { index });
    }
    if let Source::Filed(id) = &n.source {
        if n.sample.is_none() && SAMPLED_FILES.iter().any(|p| id.starts_with(p)) {
            return Err(Bad::Unsampled { index, id: id.clone() });
        }
    }
    let range = match &n.range {
        SourceRange::Range(r) => Some(&r.sample),
        _ => None,
    };
    let rows: Vec<Sexes> = n.sample.iter().chain(range).map(|s| s.sex).collect();
    if let Some(e) = &n.extension {
        let labels = e.rows != Sexes::Both && text_ok(&e.rule) && rows.contains(&e.rows);
        if !labels || person == Some(e.rows) {
            return Err(Bad::Extension { index });
        }
    }
    let Some(person) = person else { return Ok(()) };
    match rows.into_iter().find(|&r| r != Sexes::Both && r != person && n.extension.as_ref().is_none_or(|e| e.rows != r)) {
        Some(rows) => Err(Bad::OtherRows { index, rows, person }),
        None => Ok(()),
    }
}

/// [`samples_ok`]'s first half: whether every sample the number has is whole.
fn samples_whole(n: &Number) -> bool {
    let own = n.sample.as_ref().is_none_or(|s| matches!(n.source, Source::Filed(_)) && sample_ok(s));
    let range = match &n.range {
        SourceRange::Range(r) => sample_ok(&r.sample) && (matches!(r.kind, RangeKind::Human { .. }) == (r.sample.statistic == Statistic::MeasuredMean)),
        _ => true,
    };
    let compared = n.compared.len() <= MAX_COMPARED && n.compared.iter().all(|c| id_ok(&c.source) && sample_ok(&c.sample) && c.reads.is_finite() && (c.note.is_empty() || text_ok(&c.note)));
    own && range && compared
}

/// An id in [`Source`]'s grammar: 1 to [`MAX_NAME`] bytes of ASCII letters, digits, `_`, `-`, `.`.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_NAME && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Whether a source range is one: its ids and words in their grammars, its ends finite and in
/// order, a sum of 2 to [`MAX_SUM_TERMS`] distinct words with a finite value.
fn range_ok(r: &SourceRange) -> bool {
    match r {
        SourceRange::NotSourced => true,
        SourceRange::Unresolved { item } | SourceRange::Owed { item } => id_ok(item),
        SourceRange::Range(r) => {
            let kind = match &r.kind {
                RangeKind::Human { sample } => id_ok(sample),
                RangeKind::Spread { points } => *points >= 2,
            };
            let sum = r.sum.as_ref().is_none_or(|s| {
                word(&s.name) && s.value.is_finite() && (2..=MAX_SUM_TERMS).contains(&s.terms.len()) && s.terms.iter().enumerate().all(|(i, t)| word(t) && !s.terms[..i].contains(t))
            });
            kind && sum && id_ok(&r.source) && r.least.is_finite() && r.most.is_finite() && r.least <= r.most
        }
    }
}

/// What the generator asked of a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asked {
    /// A point (a joint's or a landmark's), metres, in the body's frame.
    Point([f64; 3]),
    /// A distance along the ray from the origin to the surface, metres (a station's half
    /// breadth or depth, its offset counted).
    Distance(f64),
    /// The ray only: no distance is asked (a place; no cap applies).
    Ray,
}

/// A station ray's identity, as fields (a ring's links come from these, never from a name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationRay {
    /// The station's index among its bone's stations, in the generator's order.
    pub index: usize,
    /// The ray's index in its ring ([`RING`]'s order).
    pub ray: usize,
    /// How many rays the ring has.
    pub rays: usize,
}

/// A named place of the generator, in data (NERVUS.md, section 2).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The generator's own address, in [`name_ok`]'s grammar: `thigh_l.head` (a joint),
    /// `thigh_l.seat@1` (a station's ray 1), `head.face` (a place), `landmark.knee_l`,
    /// `head.eye_l.inner` (a feature's point).
    pub name: String,
    pub kind: Kind,
    /// The bone's name in the skeleton (a child's is its parent's: its chain's root's bone).
    pub bone: String,
    /// Where along the bone (0 its head, 1 its tail; unrestricted, within [`REACH`]); for a child,
    /// bone lengths along the bone from its parent's asked point.
    pub t: f64,
    /// Off the bone at `t`, metres: toward its side and across (front). Zero for a joint and a
    /// landmark (anything else is refused).
    pub offset: [f64; 2],
    /// The ray's direction in the bone's frame: along it, toward its side, across. Normalised
    /// when placed; zero for a joint and a landmark (no ray; anything else is refused).
    pub direction: [f64; 3],
    pub target: Target,
    pub twin: Twin,
    /// A station ray's station and ray (`None` for every other kind).
    pub station: Option<StationRay>,
    pub asked: Asked,
    /// The node it hangs from, by name: earlier in the list and on the same bone; only a place or
    /// an extreme that asks a ray has one. `None` for a node of the bone itself.
    pub parent: Option<String>,
    /// Its named numbers (at most [`MAX_NUMBERS`]), returned with it.
    pub numbers: Vec<Number>,
    /// The corpus dimensions a place serves (at most [`MAX_SERVES`] words; empty for a place that
    /// serves none and for every other kind).
    pub serves: Vec<String>,
    /// Its feature is not in the field: listed with its asked point, never placed (a child of such
    /// a node is too).
    pub numbers_only: bool,
}

/// Whether `name` is in a node name's grammar: 1 to [`MAX_NAME`] bytes; two or more words joined
/// by `.`, each one or more ASCII letters, digits, `_` or `-`; then, for a station's ray, `@` and
/// the ray's index in its ring in plain decimal (no sign, no leading zero, at most four digits).
/// No spaces, commas or other bytes: a name is an address, split on `.` and `@` alone.
pub fn name_ok(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_NAME {
        return false;
    }
    let (words, ray) = match name.split_once('@') {
        Some((w, r)) => (w, Some(r)),
        None => (name, None),
    };
    let index = |r: &str| !r.is_empty() && r.len() <= 4 && r.bytes().all(|b| b.is_ascii_digit()) && (r == "0" || !r.starts_with('0'));
    words.split('.').count() >= 2 && words.split('.').all(word) && ray.is_none_or(index)
}

/// One word of the grammar: one or more ASCII letters, digits, `_` or `-`.
fn word(w: &str) -> bool {
    !w.is_empty() && w.len() <= MAX_NAME && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A station's description as one word of the grammar: lower-case ASCII letters and digits, every
/// other run of bytes one `_` (`"wrist, a fifth on"` is `wrist_a_fifth_on`).
fn word_of(what: &str) -> String {
    let mut out = String::new();
    for ch in what.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

/// What a placed node carries beside its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// `cujus` said "not certainly own nor another's": the part read least outside the bone's own,
    /// or `None` where that is the bone's own part (uncertain).
    Joined { part: Option<usize> },
    /// A ray meant for the body's outline ([`Target::Any`]) met another part's surface: that part.
    Another { part: usize },
}

/// A certified first crossing on a node's ray.
#[derive(Clone, Debug)]
pub struct Crossing {
    /// The distance from the origin to the first crossing (`node.surface`).
    pub along: Measured,
    /// The interval it lies in along the ray (the inner and the outer point), metres.
    pub lo: f64,
    pub hi: f64,
    /// The middle point in the body's frame, metres.
    pub at: [f64; 3],
    /// The same point as readings (`node.point`): the crossing lies within `along`'s bound `e` of
    /// `at` (a ball, the direction being a unit one), and on coordinate `k` within `e |d_k|` and
    /// the sum's rounding, which is each reading's bound.
    pub point: [Measured; 3],
    /// The band it was certified at, metres.
    pub band: f64,
    /// Set where the label was not plainly the bone's own.
    pub flagged: Option<Flag>,
    /// The ray it was met on, body frame: its origin `c` and unit direction `d` (`at` is `c + m d`,
    /// `m` the `along` reading's value). The mesh at the node reads the ray again (NERVUS 8a.2).
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

/// Why a node is not one (each reason with its numbers).
#[derive(Clone, Debug, PartialEq)]
pub enum Bad {
    /// The name is not in [`name_ok`]'s grammar (its length in bytes).
    Name { bytes: usize },
    /// The bands are not 1 to [`MAX_BANDS`], each within [`BAND`].
    Bands { count: usize },
    /// No bone has the node's bone's name.
    NoBone,
    /// The bone (its index) has no length, so no frame.
    NoLength { bone: usize },
    /// `t` or the offset outside [`REACH`], or not finite.
    OutOfReach { t: f64, offset: [f64; 2] },
    /// The direction is zero (or not finite).
    NoDirection,
    /// A joint or a landmark with an offset or a direction: it is a skeleton point and no such
    /// point is built.
    OffBone { offset: [f64; 2], direction: [f64; 3] },
    /// A parent given to a node of this kind, or to one that does not ask a ray: only a place or
    /// an extreme that asks a ray hangs from a parent.
    Child { kind: Kind },
    /// Number `index` is not one (its name not a word or repeated in the node, its value not
    /// finite), or `index` is [`MAX_NUMBERS`]: too many.
    Numbers { index: usize },
    /// Number `index`'s source names nothing in [`Source`]'s grammar (empty, too long, or a byte
    /// outside it).
    Source { index: usize },
    /// Number `index`'s source range is not one: an id or word outside its grammar, an end not
    /// finite or the ends out of order, a sum of fewer than 2 or more than [`MAX_SUM_TERMS`]
    /// distinct terms or with a value not finite, a spread of fewer than 2 points.
    Range { index: usize },
    /// Number `index`'s samples are not ones (FABRICA section 11, build item (b)): a sample on a
    /// number whose source is not filed, a range whose sample's statistic does not fit its kind
    /// (a human range is a measured mean's; a spread is not), more than [`MAX_COMPARED`]
    /// records, or a field outside its grammar.
    Sample { index: usize },
    /// Number `index` is filed under `id`, in a research file that records samples
    /// ([`SAMPLED_FILES`]), and carries no sample (FABRICA section 11, build item (b)).
    Unsampled { index: usize, id: String },
    /// Number `index`'s extension ([`Extension`]) is not one: its rows both sexes, its rule outside
    /// [`text_ok`]'s grammar, no sample of the number (its own or its range's) of its rows, or its
    /// rows the person's own.
    Extension { index: usize },
    /// Number `index` has a sample (its own or its range's) of `rows`, which are not the
    /// `person`'s, and no extension saying so (FABRICA section 11: "the man's ratio, her dimension:
    /// the engine's own extension").
    OtherRows { index: usize, rows: Sexes, person: Sexes },
    /// Number `index` takes a non-commercial study as a source ([`NON_COMMERCIAL`]): `id` is the
    /// id that names it, or the study of a sample licensed non-commercial. Such a study is only
    /// ever compared against ([`Compared`]).
    NonCommercial { index: usize, id: String },
    /// Served dimension `index` is not a word, or `index` is [`MAX_SERVES`]: too many; `None`: a
    /// kind other than a place serves.
    Serves { index: Option<usize> },
    /// [`Target::Parts`] names no part of the body by this name (empty: names none, or too many).
    NoPart { name: String },
}

/// Why a child's parent gives it no asked point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParentMiss {
    /// No node before it in the list has the name (a parent comes before its children).
    NotBefore,
    /// The parent is on another bone (named): a chain's offsets are written in its root's bone's frame.
    OtherBone { bone: String },
    /// The parent asks a distance (a station's ray): only a node that asks a point or a ray is a parent.
    AsksADistance,
    /// The parent is not a node, or hangs from none ([`Why::code`] of its reason).
    NoPoint { code: &'static str },
    /// Placed by itself ([`place`]): no list holds its parent ([`place_all`] places children).
    Alone,
}

impl ParentMiss {
    /// A word for the miss, to group by (its fields are the variant's).
    pub fn code(&self) -> &'static str {
        match self {
            ParentMiss::NotBefore => "not_before",
            ParentMiss::OtherBone { .. } => "other_bone",
            ParentMiss::AsksADistance => "asks_a_distance",
            ParentMiss::NoPoint { .. } => "no_point",
            ParentMiss::Alone => "alone",
        }
    }
}

/// Why one band did not certify a crossing.
#[derive(Clone, Debug, PartialEq)]
pub enum Miss {
    /// The origin is not certified inside: the field's value there and its slack.
    Origin { v: f64, sigma: f64 },
    /// `ambitus`'s search found no certified pair on the ray (its own words: its reasons are not
    /// yet fields).
    NoPair { why: String },
    /// The pair's points were read too far off the ray for their balls to hold it: their reaches.
    OffRay { inner: f64, outer: f64 },
    /// The cover stopped before the inner point: the ray certified inside only to `to`, by balls
    /// of `ball` there, the field reading `v`; the pair at `inner` to `outer`. The surface may be
    /// met first. (A floor on the balls can only refuse, never place.)
    CoverFloor { to: f64, ball: f64, v: f64, inner: f64, outer: f64 },
    /// Past `readings` readings of the field, the ray certified inside to `to` where known.
    Ceiling { readings: usize, to: Option<f64> },
}

/// One band tried and why it missed.
#[derive(Clone, Debug, PartialEq)]
pub struct Try {
    pub band: f64,
    pub miss: Miss,
}

/// Why a node was not placed (rule 5: each reason a variant with its numbers; [`fmt::Display`]
/// gives the words, [`Why::code`] a word to group by).
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// It is not a node.
    Bad(Bad),
    /// A joint or a landmark at `t` other than 0 or 1: the skeleton reads a bone's head and tail
    /// only.
    NotBuilt { t: f64 },
    /// The bone (its skeleton index) has no flesh of its own, so no own surface.
    NoFlesh { bone: usize },
    /// The ray first meets another part's surface (its index: [`part_name`]) at `lo` to `hi`.
    Another { part: usize, lo: f64, hi: f64 },
    /// A [`Target::Parts`] ray first meets its bone's own part (its index), which the target does
    /// not list, at `lo` to `hi`.
    OwnNotListed { part: usize, lo: f64, hi: f64 },
    /// The crossing lies at `lo` to `hi`, past the cap ([`CAP`]).
    FartherThanCap { lo: f64, hi: f64, cap: f64 },
    /// No band certified a crossing: each band tried, in order.
    Uncertified(Vec<Try>),
    /// Past the body's readings ([`MAX_BODY_EVALUATIONS`]).
    BodyCeiling { readings: usize },
    /// Its feature is not in the field: its asked point (body frame, from its parent and its
    /// numbers), listed and never placed; no reading taken.
    InNumbersOnly { at: [f64; 3] },
    /// Its parent (named) gives it no asked point, so it is not placed.
    ParentNotPlaced { parent: String, miss: ParentMiss },
    /// An extreme: asked, and read by an instrument not yet built (the extremum instrument): its
    /// asked point (the ray's origin, or the asked distance along it), body frame.
    NotRead { at: [f64; 3] },
}

impl Why {
    /// A word for the reason, to group by (an uncertified node's is its last band's miss).
    pub fn code(&self) -> &'static str {
        match self {
            Why::Bad(_) => "bad",
            Why::NotBuilt { .. } => "not_built",
            Why::NoFlesh { .. } => "no_flesh",
            Why::Another { .. } => "another",
            Why::OwnNotListed { .. } => "own_not_listed",
            Why::FartherThanCap { .. } => "farther_than_cap",
            Why::Uncertified(tries) => match tries.last().map(|t| &t.miss) {
                Some(Miss::Origin { .. }) => "origin",
                Some(Miss::NoPair { .. }) => "no_pair",
                Some(Miss::OffRay { .. }) => "off_ray",
                Some(Miss::CoverFloor { .. }) => "cover_floor",
                Some(Miss::Ceiling { .. }) => "ceiling",
                None => "uncertified",
            },
            Why::BodyCeiling { .. } => "body_ceiling",
            Why::InNumbersOnly { .. } => "in_numbers_only",
            Why::ParentNotPlaced { .. } => "parent_not_placed",
            Why::NotRead { .. } => "not_read",
        }
    }
}

impl fmt::Display for ParentMiss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParentMiss::NotBefore => write!(f, "no node before it in the list has that name (a parent comes first)"),
            ParentMiss::OtherBone { bone } => write!(f, "it is on bone '{bone}', another bone: a chain's offsets are written in its root's bone's frame"),
            ParentMiss::AsksADistance => write!(f, "it asks a distance (a station's ray): only a node that asks a point or a ray is a parent"),
            ParentMiss::NoPoint { code } => write!(f, "it has no asked point ({code})"),
            ParentMiss::Alone => write!(f, "the node was placed by itself, with no list to find it in"),
        }
    }
}

impl fmt::Display for Bad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Bad::Name { bytes } => write!(f, "a name of {bytes} bytes not in the grammar (1 to {MAX_NAME} bytes; words of letters, digits, '_' or '-' joined by '.', then '@' and a ray's index)"),
            Bad::Bands { count } => write!(f, "{count} bands: 1 to {MAX_BANDS} bands, each from {} to {} m, are needed", BAND.0, BAND.1),
            Bad::NoBone => write!(f, "no bone has the node's bone's name"),
            Bad::NoLength { bone } => write!(f, "bone {bone} has no length: it has no frame"),
            Bad::OutOfReach { t, offset } => write!(f, "t {t} and offset {offset:?}: t within {} and an offset within {} m, finite, are needed", REACH.0, REACH.1),
            Bad::NoDirection => write!(f, "its direction is not a direction (zero)"),
            Bad::OffBone { offset, direction } => write!(f, "a joint or landmark with offset {offset:?} and direction {direction:?}: it is a bone's end, and no point off it is built"),
            Bad::Child { kind } => write!(f, "a {kind:?} with a parent: only a place or an extreme that asks a ray hangs from a parent"),
            Bad::Numbers { index } => write!(f, "number {index}: at most {MAX_NUMBERS}, each named by one word unique in the node, with a finite value"),
            Bad::Source { index } => write!(f, "number {index}'s source: a corpus dimension or a filed id of 1 to {MAX_NAME} bytes, ASCII letters, digits, '_', '-' or '.'"),
            Bad::Range { index } => write!(f, "number {index}'s source range: ids and words in their grammars, finite ends in order, a sum of 2 to {MAX_SUM_TERMS} distinct terms with a finite value, a spread of 2 points or more"),
            Bad::Sample { index } => write!(f, "number {index}'s samples: a sample only on a filed number, a human range's sample a measured mean's and a spread's not, at most {MAX_COMPARED} compared records, every field in its grammar"),
            Bad::Unsampled { index, id } => write!(f, "number {index} is filed under '{id}', whose research file records samples, and carries no sample (FABRICA section 11)"),
            Bad::Extension { index } => write!(f, "number {index}'s extension: the rows of one sex, its rule 1 to {MAX_NAME} bytes of printable ASCII, a sample of the number's of those rows, and rows not the person's own"),
            Bad::OtherRows { index, rows, person } => write!(f, "number {index} has a sample of the {} rows given to a person of the {} rows, and no extension saying so (FABRICA section 11)", rows.code(), person.code()),
            Bad::NonCommercial { index, id } => write!(f, "number {index} takes '{id}' as a source, a non-commercial study: it is only ever compared against (FABRICA section 11)"),
            Bad::Serves { index: Some(i) } => write!(f, "served dimension {i}: at most {MAX_SERVES}, each one word"),
            Bad::Serves { index: None } => write!(f, "only a place serves corpus dimensions"),
            Bad::NoPart { name } => write!(f, "the target names '{name}', no part of the body (1 to {MAX_SERVES} part names are needed)"),
        }
    }
}

impl fmt::Display for Miss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Miss::Origin { v, sigma } => write!(f, "the node's origin is not certified inside (the field reads {v:e} there, its slack {sigma:e})"),
            Miss::NoPair { why } => write!(f, "no certified pair on the ray: {why}"),
            Miss::OffRay { inner, outer } => write!(f, "the pair's points were read too far off the ray for their balls to hold it ({inner:e} and {outer:e} m)"),
            Miss::CoverFloor { to, ball, v, inner, outer } => write!(f, "a crossing before the inner point: the ray is certified inside only to {to:.6} m (balls of {ball:.2e} m there; the field reads {v:e}), and the pair is at {inner:.6} to {outer:.6} m, so the surface may be met first"),
            Miss::Ceiling { readings, to: Some(to) } => write!(f, "past {readings} readings with the ray covered to {to:.6} m"),
            Miss::Ceiling { readings, to: None } => write!(f, "past {readings} readings"),
        }
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::Bad(b) => write!(f, "not a node: {b}"),
            Why::NotBuilt { t } => write!(f, "not built: a joint at t = {t} (the skeleton reads a bone's head and tail only)"),
            Why::NoFlesh { bone } => write!(f, "bone {bone} has no flesh of its own"),
            Why::Another { part, lo, hi } => write!(f, "another's surface: the ray first meets part {part} at {lo:.6} to {hi:.6} m"),
            Why::OwnNotListed { part, lo, hi } => write!(f, "its bone's own surface, which the target does not list: the ray first meets part {part} at {lo:.6} to {hi:.6} m"),
            Why::FartherThanCap { lo, hi, cap } => write!(f, "farther than the cap: the crossing lies at {lo:.6} to {hi:.6} m, past {cap:.6} m"),
            Why::Uncertified(tries) => {
                write!(f, "not certified:")?;
                for t in tries {
                    write!(f, " at {:e} m: {};", t.band, t.miss)?;
                }
                Ok(())
            }
            Why::BodyCeiling { readings } => write!(f, "past the body's {readings} readings"),
            Why::InNumbersOnly { at } => write!(f, "in numbers only: its feature is not in the field; asked at {at:?}"),
            Why::ParentNotPlaced { parent, miss } => write!(f, "its parent '{parent}' gives it no asked point: {miss}"),
            Why::NotRead { at } => write!(f, "an extreme: read by the extremum instrument, not yet built; asked at {at:?}"),
        }
    }
}

/// What a node came to.
#[derive(Clone, Debug)]
pub enum Got {
    /// A joint's (or a landmark's) skeleton point, each coordinate a reading.
    Point([Measured; 3]),
    /// Its ray's first crossing of the surface.
    Surface(Crossing),
    /// Not placed, and why.
    NotPlaced(Why),
}

/// What a node's point is, for the mesh read at it (NERVUS 8a, part 2's table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// A ray's certified crossing (`Got::Surface`): its distance and its error along the ray are
    /// the mesher's error at that named place, within the node's band and the hit's rounding.
    Crossing,
    /// A joint's or a landmark's skeleton point (`Got::Point`).
    Point,
    /// The generator's asked point of a node not placed (`Why::InNumbersOnly`, `Why::NotRead`):
    /// its distance from the mesh includes the field's own gap, **never the mesher's error**.
    Asked,
}

impl Of {
    /// A word for it.
    pub fn code(self) -> &'static str {
        match self {
            Of::Crossing => "crossing",
            Of::Point => "point",
            Of::Asked => "asked",
        }
    }
}

/// The first hit of a crossing's ray on the mesh, and how far the mesh stands beyond the field's
/// surface along it (NERVUS 8a, part 2, "The error along the ray").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlongRay {
    /// The face first hit from `t = 0` (watertight: a shared edge or corner counted once).
    pub face: u32,
    /// `t_M`, the ray's parameter at the hit, as computed (its rounding is not bounded: the text's
    /// "exact but for the hit's rounding").
    pub t: f64,
    /// The ray crosses that face from its front to its back (enters an outward-wound mesh).
    pub entering: bool,
    /// The mesh stands at least `lo` and at most `hi` metres (model frame) beyond the field's
    /// surface along the node's ray, positive outside: `[t_M − t_hi, t_M − t_lo] · |A d|`, `[t_lo,
    /// t_hi]` the crossing's place along the ray, `node.surface` within its bound.
    ///
    /// **Not counted** (review `rev-meshat/1`, m3; owed, NERVUS 8a's build list): the hit's own
    /// rounding (`t_M` as computed) and the model line's (`A c`'s `ρ_A(c)`, and the rounding of
    /// [`ToModel::linear`], so `|A d|`'s `[ld, lu]` is not certified). Their size is about
    /// `u |c| / sin θ`, `θ` the angle between the ray and the face hit: it can leave the truth
    /// out only for a ray grazing a face below about `1e-10` rad at a body's scale. Neither
    /// bounded nor refused in this round.
    pub lo: f64,
    pub hi: f64,
}

/// A crossing's error along its ray, or why it is not measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Along {
    Measured(AlongRay),
    /// The ray meets no face within `t_max` (the node's cap, `CAP` times its asked distance and
    /// its band; for a node asked no distance, the far side of the mesh's box: from an origin
    /// outside the mesh that hit can be another part's, which [`MeshAt::side`] says).
    NoHit { t_max: f64 },
    /// The crossing's place along its ray was not measured (its `node.surface` reading refused,
    /// or its bound not finite), so no error along the ray is claimed (review `rev-meshat/1`,
    /// m1).
    NotMeasured,
}

/// One place of the level among a node's nearest vertices: its copies (vertices at the same
/// `f32` point, welded or split) read once, as [`tie_vertices`] reads them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NearVertex {
    /// The lowest index among the vertices at this place.
    pub index: u32,
    /// How many vertices are at this place.
    pub copies: u32,
    /// Its distance from the node's point, metres (computed).
    pub distance: f64,
}

/// Which level a [`MeshAt`] was read on: its counts and a CRC-32 of its positions' and indices'
/// bytes (little-endian). A second [`mesh_at`] on another level overwrites every node's
/// [`MeshAt`]; this says which one stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub vertices: usize,
    pub triangles: usize,
    pub crc: u32,
}

impl Level {
    /// The level `m` is known by.
    pub fn of(m: &crate::mesh::MeshData) -> Level {
        let mut crc = 0u32;
        for p in &m.positions {
            for x in p {
                crc = specula_core::checksum::crc32_update(crc, &x.to_le_bytes());
            }
        }
        for i in &m.indices {
            crc = specula_core::checksum::crc32_update(crc, &i.to_le_bytes());
        }
        Level { vertices: m.positions.len(), triangles: m.indices.len() / 3, crc }
    }
}

/// The work one [`mesh_at`] call did (review `rev-meshat/1`, m5): what its time follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshWork {
    /// Nodes given a [`MeshAt`].
    pub nodes: usize,
    /// Winding sums taken: one an origin, memoised (a station's rays share theirs).
    pub windings: usize,
    /// Solid angles summed: `windings` times the level's triangles. The call's main cost (126 ns
    /// a face in release on this machine, review `rev-meshat/1`).
    pub winding_faces: u64,
    /// Places of the level (its vertices, copies once).
    pub places: usize,
    /// Distances read for the nearest vertices: `nodes` times `places`.
    pub vertex_reads: u64,
}

/// Whether a point is inside the mesh, by its winding number (NERVUS 8a, part 2, "Inside or not").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Winding {
    /// The point judged (model frame): the node's point, or a crossing's ray origin `A c`.
    pub at: [f64; 3],
    /// The winding number, every face as wound.
    pub winding: f64,
    /// Its judgement: inside (1), outside (0), wrapped `k` times, or not judged (within `η_M` of a
    /// face, or more than 1/4 from an integer).
    pub judged: super::proximus::Judged,
}

/// The field's depth at a node's point (V3, D1 and D2: item 6), read at the point rounded to
/// `f32` (the tie reads a mesh's `f32` points) and widened by that rounding and `ρ_A`.
#[derive(Clone, Debug, PartialEq)]
pub struct Depth {
    /// The reading at `fl₃₂(A o)`.
    pub off: Off,
    /// How far `fl₃₂(A o)` is from the computed `A o`, rounded up, plus `ρ_A(o)`.
    pub moved: f64,
    /// `dist(A o, Z)` is at least this (`d_lo − moved`, not under 0)...
    pub lo: f64,
    /// ...and at most this (`d_hi + moved`); `None`: not measured (no bracket under the cap).
    pub hi: Option<f64>,
}

/// The bone weights at the nearest point (FABRICA's binding, its build item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weights {
    /// Empty: the skin is not bound yet.
    NotBound,
}

/// The mesh at a node (NERVUS 8a, part 2; build item 8a.2): the nearest point of one level of a
/// body's mesh to the node's point, its distance with an interval, and as the node came to, the
/// error along its ray or whether it is inside the mesh. An instrument: it reads a mesh and
/// changes nothing of how one is made.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshAt {
    /// The level read (a later call on another level overwrites this reading).
    pub level: Level,
    /// What the node's point is: a crossing, a point, or an asked point (never the mesher's error).
    pub of: Of,
    /// The node's point in the model frame, as computed: `A · at`, `A · point` or `A · asked`.
    pub at: [f64; 3],
    /// `ρ_A(o)`, how far that computed point may be from the exact one, `o` the node's field-frame
    /// point.
    pub rho_a: f64,
    /// The nearest face (ties to the lower index), the region of it, and the nearest point's
    /// barycentrics and place (model frame).
    pub face: u32,
    pub region: super::proximus::Region,
    pub bary: [f64; 3],
    pub point: [f64; 3],
    /// `d̂ = dist(A x, M)` as computed (8a.1).
    pub distance: f64,
    /// `η_M`: 8a.1's `eta` plus `ρ_A(o)`, rounded up.
    pub eta: f64,
    /// How far the true point may lie from the node's point, model frame: `s_max` times the ball of
    /// its three coordinate readings' bounds, a crossing's `node.point` (which counts the rounding
    /// of `c + m d`; review `rev-meshat/1`, m2) as a joint's `Got::Point`; 0 for an asked point
    /// (exact).
    pub spread: f64,
    /// The true distance lies in `[d̂ − spread − η_M, d̂ + spread + η_M]` (rounded outward; the low
    /// end not under 0).
    pub lo: f64,
    pub hi: f64,
    /// A crossing's error along its ray (`None` for a point or an asked point).
    pub along: Option<Along>,
    /// The winding judgement: at the node's point for a point or an asked point, at the ray's
    /// origin `A c` for a crossing (a ray from outside the mesh first enters it, and its first
    /// hit can be another part's: the search runs to the box's far side, as the field's does).
    pub side: Winding,
    /// The field's depth at a point or an asked point (`None` for a crossing).
    pub depth: Option<Depth>,
    /// Up to [`MESH_AT_VERTICES`] nearest places of the level (its vertices, copies at one `f32`
    /// point once, with their count), by distance from the node's point, ties to the lower index.
    pub vertices: Vec<NearVertex>,
    /// The bone weights at the nearest point: not bound yet.
    pub weights: Weights,
}

/// The most nearest vertices a node's [`MeshAt`] lists.
pub const MESH_AT_VERTICES: usize = 8;

/// Why the mesh was not read at a body's nodes ([`mesh_at`]).
#[derive(Clone, Debug, PartialEq)]
pub enum NotAt {
    /// More nodes than [`MAX_NODES`].
    Nodes { count: usize },
    /// The level was refused (`proximus`'s reason).
    Mesh(super::proximus::Refused),
    /// A node's query was refused: the node's index and `proximus`'s reason.
    Query { node: usize, refused: super::proximus::Refused },
    /// A node's field depth was not read: the node's index and why.
    Depth { node: usize, why: NotTied },
}

impl NotAt {
    /// A short machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            NotAt::Nodes { .. } => "too_many_nodes",
            NotAt::Mesh(r) | NotAt::Query { refused: r, .. } => r.code(),
            NotAt::Depth { why, .. } => why.code(),
        }
    }
}

impl fmt::Display for NotAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotAt::Nodes { count } => write!(f, "{count} nodes: at most {MAX_NODES} a call"),
            NotAt::Mesh(r) => write!(f, "the level was refused: {}", r.code()),
            NotAt::Query { node, refused } => write!(f, "node {node}: the mesh's query was refused ({})", refused.code()),
            NotAt::Depth { node, why } => write!(f, "node {node}: the field's depth was not read: {why}"),
        }
    }
}

/// One node with its values.
#[derive(Clone, Debug)]
pub struct Placed {
    pub node: Node,
    /// Its bone's index in the skeleton ([`Nodes::bones`]), where there is such a bone.
    pub bone: Option<usize>,
    pub got: Got,
    /// Readings of the field it took (the body's and its parts').
    pub evaluations: usize,
    /// The mesh at the node, once [`mesh_at`] has read a level at it (the last level read: see
    /// [`MeshAt::level`]). `None` before; for a node not placed for any reason but
    /// [`Why::InNumbersOnly`] and [`Why::NotRead`]; and for a `Got::Point` one of whose three
    /// readings was not measured, since its point is then not known (review `rev-meshat/1`, m7).
    pub mesh: Option<MeshAt>,
}

/// A station ray left out: it was not placed (another part's surface met first, farther than the
/// cap, or not certified), and the point the generator asked for (the origin plus the asked
/// distance along the ray) lies certainly inside another part by more than the first band. That
/// is all that is proved: the asked point is no point of the body's outline. Nothing is claimed
/// about where the ray crosses its bone's own surface, which may lie centimetres from the asked
/// point. The margin, the first band (1 mm at [`BANDS`]), is the band's size, the engine's
/// choice, not a bound on anything derived.
#[derive(Clone, Debug)]
pub struct Buried {
    pub node: Node,
    /// What placing its ray came to.
    pub why: Why,
    /// Its bone's index in the skeleton.
    pub bone: usize,
    /// The part it lies inside ([`part_name`]).
    pub part: usize,
    /// How far inside, metres: that part's value at the asked point, less its slack, negated (a
    /// value of caro's divided field, at most the distance to that part's surface).
    pub depth: f64,
    /// The asked point (the origin plus the asked distance along the ray), body frame.
    pub at: [f64; 3],
}

/// One bone of the skeleton the nodes are on, with its parent (links come from these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoneLink {
    pub name: String,
    pub parent: Option<usize>,
}

/// The nodes of a list past [`MAX_NODES`], not placed: the list's nodes `first` to
/// `first + count - 1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub first: usize,
    pub count: usize,
}

/// A body's nodes ([`of_homo`], [`place_all`]).
#[derive(Clone, Debug)]
pub struct Nodes {
    pub nodes: Vec<Placed>,
    /// Station rays buried inside another part, not listed as nodes.
    pub buried: Vec<Buried>,
    /// The skeleton's bones in its order, each with its parent's index.
    pub bones: Vec<BoneLink>,
    /// The body's parts' names, by part index ([`part_name`]): the names of the parts in
    /// [`Why::Another`], [`Flag`] and [`Buried`].
    pub parts: Vec<String>,
    /// Nodes past [`MAX_NODES`], not placed: which of the list.
    pub left_out: Option<LeftOut>,
    /// Readings of the field all took.
    pub evaluations: usize,
    /// The frame's joints the generator places at no bone's end, so listed as no node.
    pub unplaced_landmarks: Vec<&'static str>,
}

/// Why a body's nodes were not placed at all.
#[derive(Clone, Debug)]
pub enum Refused {
    /// The bands asked for.
    Bands(Bad),
    /// Two nodes share a name: the name and the two indices.
    Duplicate { name: String, first: usize, second: usize },
    /// The body could not be read (its field or its skeleton).
    Body(NotMeasured),
    /// Node `index`, named `node`, is the twin of `twin`, which is no other node of the list.
    Twin { node: String, index: usize, twin: String, why: TwinMiss },
    /// The body's plan made no nodes ([`super::planum::emit`]).
    Plan(super::planum::Refused),
}

/// Why a [`Twin::Of`] names no twin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TwinMiss {
    /// No node of the list has the name.
    NoSuchNode,
    /// The node names itself.
    Itself,
}

impl TwinMiss {
    /// A word for the miss.
    pub fn code(self) -> &'static str {
        match self {
            TwinMiss::NoSuchNode => "no_such_node",
            TwinMiss::Itself => "itself",
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Bands(b) => write!(f, "{b}"),
            Refused::Duplicate { name, first, second } => write!(f, "nodes {first} and {second} are both named '{name}': names are addresses and must be unique"),
            Refused::Twin { node, index, twin, why: TwinMiss::NoSuchNode } => write!(f, "node {index} '{node}' is the twin of '{twin}', and no node of the list has that name"),
            Refused::Twin { node, index, .. } => write!(f, "node {index} '{node}' names itself as its twin: a twin is another node"),
            Refused::Body(e) => write!(f, "{}", e.why()),
            Refused::Plan(e) => write!(f, "the body's plan: {e}"),
        }
    }
}

/// Part `part`'s name in `flesh` on `s`: its bone's name, or `swell k`.
pub fn part_name(flesh: &Flesh, s: &Skeleton, part: usize) -> String {
    super::ambitus::part_name(flesh, s, part)
}

/// The seeded faults the tests are shown to fail on: each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The surface point reported one band across its ray.
    off_ray: bool,
    /// The segment from the origin to the inner point taken as covered without covering it.
    no_cover: bool,
    /// The crossing not labelled: another's surface placed as the bone's own.
    no_label: bool,
    /// A joint's or landmark's offset and direction ignored: the bone's end returned.
    off_bone: bool,
    /// The cap on a crossing dropped.
    no_cap: bool,
    /// The half width reported a quarter as wide (review 3's seed, F1).
    narrow: bool,
    /// A ball's reach without its off-ray term and the walk's join loosened to `at + 2r` (review
    /// 3's seed, F1). Alone it changes no answer: the step reads at `0.9 r`, inside the ball, so
    /// the join holds whatever its slack, and the off-ray term is the rounding's size.
    loose_join: bool,
    /// The walk's step read at `1.2 r`, past the ball: with `loose_join`, a cover with gaps.
    long_step: bool,
    /// The label's distance without the pair's half width (review 4's seed, N1): a crossing that
    /// is not certainly its bone's own is labelled its own.
    label_no_half: bool,
    /// The cover stopped one band short of the inner point's ball (review 4's seed, N6).
    cover_short: bool,
    /// A child's offset read from the model's origin, not its parent's asked point.
    model_frame: bool,
    /// A node in numbers only placed on the field.
    numbers_placed: bool,
    /// [`mirror_twin`] by the old rule (review 11's B1): the across components negated whatever
    /// the mirror's normal.
    twin_across: bool,
    // The mesh at a node (8a.2): the builder's four seeds, then review `rev-meshat/1`'s ten.
    /// A crossing's bound `e` left out of its distance (the spread 0).
    at_no_e: bool,
    /// The sign of the error along the ray flipped.
    at_along_sign: bool,
    /// A point judged by the negated winding.
    at_winding_negated: bool,
    /// An asked point labelled [`Of::Crossing`] (the mesher's error).
    at_asked_as_crossing: bool,
    /// The distance's `lo` not clamped at 0.
    at_lo_unclamped: bool,
    /// A point's spread as one reading's bound (its first coordinate's), not the ball of the three.
    at_one_reading: bool,
    /// `ρ_A` dropped (taken as 0).
    at_no_rho: bool,
    /// 8a.1's `eta` dropped from `η_M` (`η_M = ρ_A` only).
    at_no_eta: bool,
    /// The spread without `s_max` (the field-frame ball used as the model's).
    at_spread_no_s_max: bool,
    /// The error along the ray without the crossing's bound (`[t_lo, t_hi] = [mid, mid]`).
    at_along_no_ball: bool,
    /// `entering` flipped.
    at_entering_flipped: bool,
    /// The depth widened the wrong way (`[near + moved, far − moved]`).
    at_depth_inward: bool,
    /// Nearest vertices at one distance put higher index first.
    at_ties_high: bool,
    /// A refusal mid-list leaves the nodes before it written.
    at_half_write: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { off_ray: false, no_cover: false, no_label: false, off_bone: false, no_cap: false, narrow: false, loose_join: false, long_step: false, label_no_half: false, cover_short: false, model_frame: false, numbers_placed: false, twin_across: false, at_no_e: false, at_along_sign: false, at_winding_negated: false, at_asked_as_crossing: false, at_lo_unclamped: false, at_one_reading: false, at_no_rho: false, at_no_eta: false, at_spread_no_s_max: false, at_along_no_ball: false, at_entering_flipped: false, at_depth_inward: false, at_ties_high: false, at_half_write: false }) };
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

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn norm1(a: [f64; 3]) -> f64 {
    a[0].abs() + a[1].abs() + a[2].abs()
}
fn along(c: [f64; 3], d: [f64; 3], t: f64) -> [f64; 3] {
    [c[0] + t * d[0], c[1] + t * d[1], c[2] + t * d[2]]
}

/// A ball's reach along the ray (the reader's frame has the ray as its second axis): the disc's
/// radius less its centre's distance off the ray in the plane, so every ray point within this of
/// the centre's place along the ray lies in the ball.
fn reach(p: &Point) -> f64 {
    p.disc.r - if faults().loose_join { 0.0 } else { p.disc.at[1].abs() }
}

/// The origin of `node` in the body's frame, with its bone's index and frame: from its bone's
/// head, or for a child from `base`, its parent's asked point.
#[allow(clippy::type_complexity, reason = "private: the bone, the origin and the frame")]
fn origin_of(s: &Skeleton, node: &Node, base: Option<[f64; 3]>) -> Result<(usize, [f64; 3], [[f64; 3]; 3]), Bad> {
    let i = s.find(&node.bone).ok_or(Bad::NoBone)?;
    let b = &s.bones()[i];
    let fr @ [_, side, w] = frame(b).ok_or(Bad::NoLength { bone: i })?;
    let finite = node.t.is_finite() && node.offset.iter().all(|x| x.is_finite());
    if !finite || node.t.abs() > REACH.0 || node.offset.iter().any(|x| x.abs() > REACH.1) {
        return Err(Bad::OutOfReach { t: node.t, offset: node.offset });
    }
    let head = b.head.map(f64::from);
    let length = sub(b.tail.map(f64::from), head);
    let from = match base {
        Some(_) if faults().model_frame => [0.0; 3],
        Some(p) => p,
        None => head,
    };
    let [u, v] = node.offset;
    Ok((i, [0, 1, 2].map(|k| from[k] + node.t * length[k] + u * side[k] + v * w[k]), fr))
}

/// The origin and unit direction of `node`'s ray in the body's frame, with its bone's index (a
/// child's origin from `base`, its parent's asked point).
pub(crate) fn ray_of(s: &Skeleton, node: &Node, base: Option<[f64; 3]>) -> Result<(usize, [f64; 3], [f64; 3]), Bad> {
    let (i, c, [e, side, w]) = origin_of(s, node, base)?;
    let [a, bs, bw] = node.direction;
    let d = [0, 1, 2].map(|k| a * e[k] + bs * side[k] + bw * w[k]);
    let n = norm(d);
    if !n.is_finite() || n <= 1.0e-9 {
        return Err(Bad::NoDirection);
    }
    Ok((i, c, d.map(|x| x / n)))
}

/// A frame whose second axis is `d` (the reader reads along its second axis at angle 0).
fn ray_frame(d: [f64; 3]) -> [[f64; 3]; 3] {
    let helper = if d[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let w = cross(d, helper);
    let n = norm(w);
    let w = w.map(|x| x / n);
    [cross(w, d), d, w]
}

/// What one ray at one band came to: the inner and outer points' places along the ray, the most
/// η of the two, and the readings taken.
struct Traced {
    lo: f64,
    hi: f64,
    eta: f64,
}

/// The first crossing of the surface on the ray from `c` along unit `d` (NERVUS.md, section 2:
/// the one-ray certified crossing): a walk of certified inside balls out from `c`, the pair `band`
/// apart near where it ends (or near `guess`, the tests'), then the cover from `c` carried to the
/// inner point. At most `limit` readings of the body's field, counted into `evals`.
#[allow(clippy::too_many_arguments, reason = "the ray, the band, the tests' guess, the ceiling and the count, private")]
fn trace(field: &dyn Fn([f32; 3]) -> f32, flesh: &Flesh, c: [f64; 3], d: [f64; 3], band: f64, guess: Option<f64>, limit: usize, evals: &mut usize) -> Result<Traced, Miss> {
    let far = match flesh.reach_box(0.0) {
        Some((lo, hi)) => (0..3).map(|k| (f64::from(lo[k]) - c[k]).abs().max((f64::from(hi[k]) - c[k]).abs())).map(|x| x * x).sum::<f64>().sqrt() * 1.01,
        None => 10.0,
    };
    let mut rd = Reader { field, scale: f64::from(flesh.scale()), c, fr: ray_frame(d), c1: norm1(c), evals: 0, most_slack: 0.0, most_eta: 0.0 };
    let out = walk(&mut rd, band, guess, far, limit);
    *evals += rd.evals;
    out
}

fn walk(rd: &mut Reader<'_>, band: f64, guess: Option<f64>, far: f64, limit: usize) -> Result<Traced, Miss> {
    let ray = (0.0, 1.0);
    if rd.evals >= limit {
        return Err(Miss::Ceiling { readings: limit, to: None });
    }
    let start = rd.read(rd.c);
    let r0 = reach(&start);
    if start.side != Side::In || r0 <= start.disc.at[0].abs() {
        return Err(Miss::Origin { v: start.v, sigma: start.sigma });
    }
    // The walk out: each ball's reach on the ray overlaps the one before.
    let (mut at, mut r, mut v) = (start.disc.at[0], r0, start.v);
    let step = |rd: &mut Reader<'_>, at: f64, r: f64| {
        let f = faults();
        let p = rd.read(rd.at(ray, at + if f.long_step { 1.2 } else { 0.9 } * r));
        let rp = reach(&p);
        let joined = p.side == Side::In && rp > 0.0 && p.disc.at[0] - rp + 1.0e-12 * p.disc.at[0].abs() < at + if f.loose_join { 2.0 * r } else { r };
        joined.then_some((p.disc.at[0], rp, p.v))
    };
    while rd.evals < limit && r >= band / 4.0 {
        match step(rd, at, r) {
            Some(next) => (at, r, v) = next,
            None => break,
        }
    }
    // The search's most ([`FIND_MOST`], built in `ambitus` from `find`'s own loop limits) is
    // asked for before it starts, so a band never passes its ceiling.
    if rd.evals + FIND_MOST > limit {
        return Err(Miss::Ceiling { readings: limit, to: Some(at + r) });
    }
    let g = guess.unwrap_or(at + v.abs());
    let (a, b) = match find(rd, 0.0, g, band, far) {
        Found::Pair(_, a, b) => (a, b),
        Found::Miss(why) => return Err(Miss::NoPair { why }),
    };
    let (ra, rb) = (reach(&a), reach(&b));
    if ra <= 0.0 || rb <= 0.0 {
        return Err(Miss::OffRay { inner: ra, outer: rb });
    }
    // The cover carried from where the walk stopped to the inner point's ball. Its floor is
    // relative to the inner point's own ball (review 3, F5): balls under a quarter of its reach
    // stop the cover. A floor can only refuse (the ceiling per band stays the backstop).
    let target = a.disc.at[0] - ra;
    if !faults().no_cover {
        let short = if faults().cover_short { band } else { 0.0 };
        while at + r <= target - short {
            if rd.evals >= limit {
                return Err(Miss::Ceiling { readings: limit, to: Some(at + r) });
            }
            let thin = r < ra / 4.0;
            match (!thin).then(|| step(rd, at, r)).flatten() {
                Some(next) => (at, r, v) = next,
                None => return Err(Miss::CoverFloor { to: at + r, ball: r, v, inner: a.disc.at[0], outer: b.disc.at[0] }),
            }
        }
    }
    if rd.evals > limit {
        return Err(Miss::Ceiling { readings: limit, to: None });
    }
    Ok(Traced { lo: a.disc.at[0], hi: b.disc.at[0], eta: a.eta.max(b.eta) })
}

/// The `node.surface` and `node.point` readings of a traced ray and its crossing.
fn crossing(c: [f64; 3], d: [f64; 3], tr: &Traced, band: f64, what: &str) -> Crossing {
    let mid = tr.lo + (tr.hi - tr.lo) / 2.0;
    let half = up((tr.hi - tr.lo) / 2.0 + 3.0 * tr.eta, 2);
    let half = if faults().narrow { half / 4.0 } else { half };
    let mut at = along(c, d, mid);
    if faults().off_ray {
        let w = ray_frame(d)[2];
        at = [0, 1, 2].map(|k| at[k] + band * w[k]);
    }
    let along = SURFACE.within(mid, half, format!("{what}: the first crossing on its ray, band {band:e} m; {RESTS_ON}"));
    // Coordinate k: |t - mid| <= half along the unit d, so |x_k - at_k| <= half |d_k| plus the
    // rounding of c_k + mid d_k (two roundings, each at most u of its result; 4 u is kept).
    let point = [0, 1, 2].map(|k| {
        let e = up(half * d[k].abs() + 4.0 * f64::EPSILON * (c[k].abs() + (mid * d[k]).abs()), 2);
        POINT.within(at[k], e, format!("{what}: coordinate {k} of the first crossing on its ray, band {band:e} m; {RESTS_ON}"))
    });
    Crossing { along, lo: tr.lo, hi: tr.hi, at, point, band, flagged: None, origin: c, direction: d }
}

/// Checks the bands asked for.
fn bands_ok(bands: &[f64]) -> Result<(), Bad> {
    if bands.is_empty() || bands.len() > MAX_BANDS || bands.iter().any(|b| !(b.is_finite() && *b >= BAND.0 && *b <= BAND.1)) {
        return Err(Bad::Bands { count: bands.len() });
    }
    Ok(())
}

/// The readings one placement may take.
#[derive(Clone, Copy, Debug)]
struct Budget {
    /// At one band ([`MAX_NODE_EVALUATIONS`]).
    band: usize,
    /// For the whole node, bands and labels together: what the body has left.
    left: usize,
    /// The body's ceiling, named in [`Why::BodyCeiling`].
    body: usize,
}

impl Budget {
    /// One node by itself: its bands' ceiling only.
    fn alone(band: usize) -> Budget {
        Budget { band, left: usize::MAX, body: usize::MAX }
    }
}

/// Where a node hangs: its parent's asked point (a child's) and whether its feature is in numbers
/// only (its own word or an ancestor's).
#[derive(Clone, Copy, Debug, Default)]
struct Hang {
    base: Option<[f64; 3]>,
    numbers_only: bool,
}

/// A node's numbers, served dimensions and target names, checked (no field read); `person`, whose
/// rows its numbers are to be of ([`samples_ok`]; `None`: not compared).
pub(crate) fn table_ok(node: &Node, person: Option<Sexes>) -> Result<(), Bad> {
    numbers_ok(&node.numbers, person)?;
    if !node.serves.is_empty() && node.kind != Kind::Place {
        return Err(Bad::Serves { index: None });
    }
    table_rest_ok(node)
}

/// A table of numbers checked as a node's are ([`table_ok`]): at most [`MAX_NUMBERS`], each a
/// word, finite, unique, its source and range in their grammars, its samples whole and of the
/// person's rows or labelled ([`samples_ok`]: a number filed in one of [`SAMPLED_FILES`] carries
/// its sample), and no non-commercial source. Also read by the head-height gauge's references
/// (`nervus::caput`), which are numbers with their samples and no node.
pub(crate) fn numbers_ok(numbers: &[Number], person: Option<Sexes>) -> Result<(), Bad> {
    if numbers.len() > MAX_NUMBERS {
        return Err(Bad::Numbers { index: MAX_NUMBERS });
    }
    for (i, n) in numbers.iter().enumerate() {
        if !word(&n.name) || !n.value.is_finite() || numbers[..i].iter().any(|m| m.name == n.name) {
            return Err(Bad::Numbers { index: i });
        }
        if matches!(&n.source, Source::Corpus(id) | Source::Filed(id) if !id_ok(id)) {
            return Err(Bad::Source { index: i });
        }
        if !range_ok(&n.range) {
            return Err(Bad::Range { index: i });
        }
        samples_ok(i, n, person)?;
        if let Some(id) = n.non_commercial_source() {
            return Err(Bad::NonCommercial { index: i, id: id.to_owned() });
        }
    }
    Ok(())
}

/// [`table_ok`]'s checks after the numbers and the first of the served dimensions.
fn table_rest_ok(node: &Node) -> Result<(), Bad> {
    if node.serves.len() > MAX_SERVES {
        return Err(Bad::Serves { index: Some(MAX_SERVES) });
    }
    if let Some(i) = node.serves.iter().position(|w| !word(w)) {
        return Err(Bad::Serves { index: Some(i) });
    }
    if node.parent.is_some() && (!matches!(node.kind, Kind::Place | Kind::Extreme) || node.asked != Asked::Ray) {
        return Err(Bad::Child { kind: node.kind });
    }
    Ok(())
}

/// The parts a [`Target::Parts`] names, by index (`None` for another target).
fn parts_of(flesh: &Flesh, s: &Skeleton, target: &Target) -> Result<Option<Vec<usize>>, Bad> {
    let Target::Parts(names) = target else { return Ok(None) };
    if names.is_empty() || names.len() > MAX_SERVES {
        return Err(Bad::NoPart { name: String::new() });
    }
    let all: Vec<String> = (0..flesh.parts()).map(|i| part_name(flesh, s, i)).collect();
    let mut out = Vec::new();
    for name in names {
        let found: Vec<usize> = all.iter().enumerate().filter(|(_, n)| *n == name).map(|(i, _)| i).collect();
        if found.is_empty() {
            return Err(Bad::NoPart { name: name.clone() });
        }
        out.extend(found);
    }
    Ok(Some(out))
}

/// A node's asked point in the body's frame: a point-asked node's point, a ray-asked node's
/// origin, a distance-asked node's origin plus the distance along its ray.
pub(crate) fn asked_at(s: &Skeleton, node: &Node, base: Option<[f64; 3]>) -> Result<[f64; 3], Bad> {
    match node.asked {
        Asked::Point(p) => Ok(p),
        Asked::Ray => origin_of(s, node, base).map(|(_, c, _)| c),
        Asked::Distance(a) => ray_of(s, node, base).map(|(_, c, d)| along(c, d, a)),
    }
}

/// Why [`mirror_twin`] made no twin.
#[derive(Clone, Debug, PartialEq)]
pub enum NoTwin {
    /// The node's bone gives no frame ([`Bad::NoBone`], [`Bad::NoLength`]).
    Bad(Bad),
    /// The mirror's normal is zero or not finite.
    Normal { normal: [f64; 3] },
    /// A child's twin needs its parent's twin named, and a node of the bone itself none.
    Parent { child: bool },
}

/// A node's mirror twin on its own bone (FABRICA, "Features at the nodes", section 2 (2)): the
/// reflection in the plane through the model's origin square to `normal` (the model's frame; the
/// human plan's is `[1, 0, 0]`), named `name` and hanging from `parent` (the twin of the node's
/// parent, `None` for a node of the bone itself), its [`Twin::Of`] the node. With `n_b` the normal
/// in the bone's frame (along, side, across), the reflection of a vector `v` in that frame is
/// `v − 2 n_b (n_b · v)`: the components along the normal negated. It is applied to the offset
/// (with `t`'s length along) and to the direction; a node of the bone itself also carries its
/// bone's head (`n · head` added to `n_b · v`), a child does not (its parent's twin is the parent
/// reflected). An asked point is reflected in the model's frame. Where `n_b` is a unit axis (a
/// bone in the mirror plane whose side or across is the normal: the human plan's middle bones)
/// every step is a sign change or an exact zero, so the twin is the exact reflection, bit for bit;
/// otherwise within the roundings of the dot products. A turn (n-fold) is not a mirror: its twins
/// are the plan's own numbers on the turned bones.
pub fn mirror_twin(s: &Skeleton, node: &Node, name: &str, parent: Option<&str>, normal: [f64; 3]) -> Result<Node, NoTwin> {
    let size = norm(normal);
    if !size.is_finite() || size == 0.0 {
        return Err(NoTwin::Normal { normal });
    }
    if node.parent.is_some() != parent.is_some() {
        return Err(NoTwin::Parent { child: node.parent.is_some() });
    }
    let n = normal.map(|x| x / size);
    let i = s.find(&node.bone).ok_or(NoTwin::Bad(Bad::NoBone))?;
    let b = &s.bones()[i];
    let [e, side, w] = frame(b).ok_or(NoTwin::Bad(Bad::NoLength { bone: i }))?;
    let head = b.head.map(f64::from);
    let length = norm(sub(b.tail.map(f64::from), head));
    let nb = [dot(n, e), dot(n, side), dot(n, w)];
    let reflect = |p: [f64; 3]| {
        let k = dot(n, p);
        [0, 1, 2].map(|j| p[j] - 2.0 * n[j] * k)
    };
    let [u, v] = node.offset;
    let h = if node.parent.is_none() { dot(n, head) } else { 0.0 };
    let k = h + (nb[0] * (node.t * length) + nb[1] * u + nb[2] * v);
    let [a, bs, bw] = node.direction;
    let kd = nb[0] * a + nb[1] * bs + nb[2] * bw;
    let (t, offset, direction) = if faults().twin_across {
        (node.t, [u, -v], [a, bs, -bw])
    } else {
        (node.t - 2.0 * nb[0] * k / length, [u - 2.0 * nb[1] * k, v - 2.0 * nb[2] * k], [a - 2.0 * nb[0] * kd, bs - 2.0 * nb[1] * kd, bw - 2.0 * nb[2] * kd])
    };
    let asked = match node.asked {
        Asked::Point(p) => Asked::Point(reflect(p)),
        other => other,
    };
    Ok(Node { name: name.to_owned(), t, offset, direction, twin: Twin::Of(node.name.clone()), asked, parent: parent.map(str::to_owned), ..node.clone() })
}

/// [`place`] through `field`, within `budget` (private: it mints readings for whatever `field`
/// gives), hanging as `hang` says. A band stops at its ceiling ([`Miss::Ceiling`]); a node whose
/// band was cut short by what the body has left stops there ([`Why::BodyCeiling`]). Room for the
/// label's readings is kept back from each band, so a band's readings never pass `budget.band`
/// nor the node's `budget.left`.
#[allow(clippy::too_many_arguments, reason = "the field, the body, the node, its bands, its budget, the tests' guess and where it hangs, private")]
fn place_by(field: &dyn Fn([f32; 3]) -> f32, flesh: &Flesh, s: &Skeleton, node: &Node, bands: &[f64], budget: Budget, guess: Option<f64>, hang: Hang) -> (Got, usize) {
    let mut evals = 0;
    let no = |why: Why| (Got::NotPlaced(why), 0);
    if !name_ok(&node.name) {
        return no(Why::Bad(Bad::Name { bytes: node.name.len() }));
    }
    if let Err(b) = bands_ok(bands) {
        return no(Why::Bad(b));
    }
    if let Err(b) = table_ok(node, None) {
        return no(Why::Bad(b));
    }
    if hang.numbers_only && !faults().numbers_placed {
        return match asked_at(s, node, hang.base) {
            Ok(at) => no(Why::InNumbersOnly { at }),
            Err(b) => no(Why::Bad(b)),
        };
    }
    if matches!(node.kind, Kind::Joint | Kind::Landmark) {
        let Some(i) = s.find(&node.bone) else { return no(Why::Bad(Bad::NoBone)) };
        if !faults().off_bone && (node.offset != [0.0; 2] || node.direction != [0.0; 3]) {
            return no(Why::Bad(Bad::OffBone { offset: node.offset, direction: node.direction }));
        }
        let read = sectio::skeleton(s).swap_remove(i);
        return if node.t == 0.0 {
            (Got::Point(read.head), 0)
        } else if node.t == 1.0 {
            (Got::Point(read.tail), 0)
        } else {
            no(Why::NotBuilt { t: node.t })
        };
    }
    let (bone, c, d) = match ray_of(s, node, hang.base) {
        Ok(r) => r,
        Err(b) => return no(Why::Bad(b)),
    };
    let wanted = match parts_of(flesh, s, &node.target) {
        Ok(w) => w.unwrap_or_default(),
        Err(b) => return no(Why::Bad(b)),
    };
    if node.kind == Kind::Extreme {
        let at = match node.asked {
            Asked::Point(p) => p,
            Asked::Distance(a) => along(c, d, a),
            Asked::Ray => c,
        };
        return no(Why::NotRead { at });
    }
    let mut rule = Rule::of(flesh, bone);
    if rule.is_none() && node.target != Target::Any {
        return no(Why::NoFlesh { bone });
    }
    let cap = match node.asked {
        Asked::Distance(a) if !faults().no_cap => Some(CAP * a.max(0.0)),
        _ => None,
    };
    // The labeller reads each part at most once.
    let label_most = if rule.is_some() { flesh.parts() } else { 0 };
    let mut tries = Vec::new();
    for &band in bands {
        let own = budget.band.saturating_sub(label_most);
        let limit = own.min(budget.left.saturating_sub(evals).saturating_sub(label_most));
        let tr = match trace(field, flesh, c, d, band, guess, limit, &mut evals) {
            Ok(tr) => tr,
            Err(Miss::Ceiling { .. }) if limit < own => return (Got::NotPlaced(Why::BodyCeiling { readings: budget.body }), evals),
            Err(Miss::Ceiling { to, .. }) => {
                tries.push(Try { band, miss: Miss::Ceiling { readings: budget.band, to } });
                continue;
            }
            Err(miss) => {
                tries.push(Try { band, miss });
                continue;
            }
        };
        if let Some(cap) = cap.map(|k| k + band).filter(|&cap| tr.lo > cap) {
            return (Got::NotPlaced(Why::FartherThanCap { lo: tr.lo, hi: tr.hi, cap }), evals);
        }
        let mut found = crossing(c, d, &tr, band, &node.name);
        if let Some(rule) = rule.as_mut().filter(|_| !faults().no_label) {
            let mid = along(c, d, tr.lo + (tr.hi - tr.lo) / 2.0);
            let before = rule.evals;
            let half = if faults().label_no_half { 0.0 } else { (tr.hi - tr.lo) / 2.0 };
            let l = rule.label(mid.map(|x| x as f32), half + 3.0 * tr.eta + cujus::rounding(mid));
            evals += rule.evals - before;
            match (l.whose, &node.target) {
                (Whose::Own, Target::Parts(_)) if !wanted.contains(&rule.bone_part()) => return (Got::NotPlaced(Why::OwnNotListed { part: rule.bone_part(), lo: tr.lo, hi: tr.hi }), evals),
                (Whose::Own, _) => {}
                (Whose::Another, Target::Parts(_)) if wanted.contains(&l.part) => {}
                (Whose::Another, Target::Own | Target::Parts(_)) => return (Got::NotPlaced(Why::Another { part: l.part, lo: tr.lo, hi: tr.hi }), evals),
                (Whose::Another, Target::Any) => found.flagged = Some(Flag::Another { part: l.part }),
                (Whose::Joined, _) => found.flagged = Some(Flag::Joined { part: (l.part != rule.bone_part()).then_some(l.part) }),
            }
        }
        return (Got::Surface(found), evals);
    }
    (Got::NotPlaced(Why::Uncertified(tries)), evals)
}

/// Places one node on `flesh` (its bones numbered as `s` numbers them), trying each of `bands` in
/// order until one certifies (NERVUS.md, section 2). Returns what it came to and the readings it
/// took (at most [`MAX_NODE_EVALUATIONS`] a band). A child is not placed by itself
/// ([`ParentMiss::Alone`]: [`place_all`] finds its parent).
pub fn place(flesh: &Flesh, s: &Skeleton, node: &Node, bands: &[f64]) -> (Got, usize) {
    if let (Some(_), Err(b)) = (&node.parent, table_ok(node, None)) {
        return (Got::NotPlaced(Why::Bad(b)), 0);
    }
    if let Some(parent) = &node.parent {
        return (Got::NotPlaced(Why::ParentNotPlaced { parent: parent.clone(), miss: ParentMiss::Alone }), 0);
    }
    place_by(&|q| flesh.value(q), flesh, s, node, bands, Budget::alone(MAX_NODE_EVALUATIONS), None, Hang { base: None, numbers_only: node.numbers_only })
}

/// Whether a station ray meant for its bone's own surface is buried: the point at the distance
/// asked lies inside another bone's part by more than `margin` (that part's value plus its slack
/// under `−margin`). Returns the bone, the part, the depth and the point; the deepest part wins,
/// the first in order on a tie. Its readings (one a part) go into `evals`; where they would pass
/// `room`, none is taken (`Err`).
#[allow(clippy::type_complexity, reason = "private: the bone, the part, the depth and the point, or no room")]
fn buried(flesh: &Flesh, s: &Skeleton, node: &Node, margin: f64, room: usize, evals: &mut usize) -> Result<Option<(usize, usize, f64, [f64; 3])>, ()> {
    let Asked::Distance(a) = node.asked else { return Ok(None) };
    if node.kind != Kind::Station || node.target != Target::Own || !a.is_finite() {
        return Ok(None);
    }
    let Ok((bone, c, d)) = ray_of(s, node, None) else { return Ok(None) };
    if flesh.parts() > room {
        return Err(());
    }
    let p = along(c, d, a);
    let values = flesh.part_values_undivided(p.map(|x| x as f32));
    *evals += values.len();
    let mut deepest: Option<(usize, f64)> = None;
    for &(part, f, _, half) in &values {
        let depth = -(f64::from(f) + f64::from(half));
        if flesh.part_bone(part) != bone && depth > margin && deepest.is_none_or(|(_, most)| depth > most) {
            deepest = Some((part, depth));
        }
    }
    Ok(deepest.map(|(part, depth)| (bone, part, depth, p)))
}

/// A body's ceilings: nodes, readings a node takes at one band, readings in all.
#[derive(Clone, Copy, Debug)]
struct Limits {
    nodes: usize,
    band: usize,
    body: usize,
}

/// The ceilings [`place_all`] keeps.
const LIMITS: Limits = Limits { nodes: MAX_NODES, band: MAX_NODE_EVALUATIONS, body: MAX_BODY_EVALUATIONS };

/// Places every node of a body (at most [`MAX_NODES`]; the rest are not placed and named as
/// [`Nodes::left_out`]), under [`MAX_BODY_EVALUATIONS`] readings in all, a hard ceiling: a node
/// that would pass it stops where it is and is not placed ([`Why::BodyCeiling`]), and so is every
/// node after it that takes readings (one in numbers only takes none and is listed as such,
/// [`Why::InNumbersOnly`]). Names must be unique (a duplicate refuses the whole list), and a twin
/// must name another node of the list ([`Refused::Twin`]; whether a pair is a reflection or a turn
/// under the plan's symmetry is not checked here: the list declares no symmetry). A station ray meant
/// for its bone's own surface that is not placed (another's surface, past the cap, or not
/// certified) and whose asked point lies inside another part by more than the first band is
/// listed in [`Nodes::buried`], not as a node; a placed node is never moved there.
pub fn place_all(flesh: &Flesh, s: &Skeleton, nodes: &[Node], bands: &[f64]) -> Result<Nodes, Refused> {
    place_all_by(flesh, s, nodes, bands, LIMITS)
}

/// [`place_all`] within `lim` (the tests' small ceilings).
fn place_all_by(flesh: &Flesh, s: &Skeleton, nodes: &[Node], bands: &[f64], lim: Limits) -> Result<Nodes, Refused> {
    bands_ok(bands).map_err(Refused::Bands)?;
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(&first) = seen.get(n.name.as_str()) {
            return Err(Refused::Duplicate { name: n.name.clone(), first, second: i });
        }
        seen.insert(&n.name, i);
    }
    for (i, n) in nodes.iter().enumerate() {
        if let Twin::Of(of) = &n.twin {
            let why = match seen.get(of.as_str()) {
                None => TwinMiss::NoSuchNode,
                Some(&j) if j == i => TwinMiss::Itself,
                Some(_) => continue,
            };
            return Err(Refused::Twin { node: n.name.clone(), index: i, twin: of.clone(), why });
        }
    }
    let mut out = Vec::with_capacity(nodes.len().min(lim.nodes));
    let mut under = Vec::new();
    let mut total = 0usize;
    let ceiling = Got::NotPlaced(Why::BodyCeiling { readings: lim.body });
    // What each node gives a child (its asked point, or why none) and whether it is in numbers
    // only, its own word or an ancestor's: no reading is taken for either.
    let mut gives: Vec<Result<[f64; 3], ParentMiss>> = Vec::with_capacity(out.capacity());
    let mut only: Vec<bool> = Vec::with_capacity(out.capacity());
    for (i, node) in nodes.iter().enumerate().take(lim.nodes) {
        // A node that may not hang from a parent is refused as such before its parent is sought.
        if let (Some(_), Err(b)) = (&node.parent, table_ok(node, None)) {
            gives.push(Err(ParentMiss::NoPoint { code: "bad" }));
            only.push(node.numbers_only);
            out.push(Placed { node: node.clone(), bone: s.find(&node.bone), got: Got::NotPlaced(Why::Bad(b)), evaluations: 0, mesh: None });
            continue;
        }
        let hang = match &node.parent {
            None => Ok(Hang { base: None, numbers_only: node.numbers_only }),
            Some(name) => match seen.get(name.as_str()).copied().filter(|&j| j < i) {
                None => Err(ParentMiss::NotBefore),
                Some(j) if nodes[j].bone != node.bone => Err(ParentMiss::OtherBone { bone: nodes[j].bone.clone() }),
                Some(j) => gives[j].clone().map(|p| Hang { base: Some(p), numbers_only: node.numbers_only || only[j] }),
            },
        };
        let hang = match hang {
            Ok(h) => h,
            Err(miss) => {
                let why = Why::ParentNotPlaced { parent: node.parent.clone().unwrap_or_default(), miss };
                gives.push(Err(ParentMiss::NoPoint { code: why.code() }));
                only.push(node.numbers_only);
                out.push(Placed { node: node.clone(), bone: s.find(&node.bone), got: Got::NotPlaced(why), evaluations: 0, mesh: None });
                continue;
            }
        };
        let left = lim.body.saturating_sub(total);
        let bone = s.find(&node.bone);
        let point = || match node.asked {
            Asked::Distance(_) => Err(ParentMiss::AsksADistance),
            _ => asked_at(s, node, hang.base).map_err(|_| ParentMiss::NoPoint { code: "bad" }),
        };
        only.push(hang.numbers_only);
        // A node in numbers only takes no reading, so the ceiling does not stop it: it is listed
        // with its asked point whatever the body has left.
        if left == 0 && !hang.numbers_only {
            gives.push(point());
            out.push(Placed { node: node.clone(), bone, got: ceiling.clone(), evaluations: 0, mesh: None });
            continue;
        }
        let (mut got, mut evals) = place_by(&|q| flesh.value(q), flesh, s, node, bands, Budget { band: lim.band, left, body: lim.body }, None, hang);
        gives.push(match &got {
            Got::NotPlaced(Why::Bad(_)) => Err(ParentMiss::NoPoint { code: "bad" }),
            _ => point(),
        });
        if let Got::NotPlaced(why @ (Why::Another { .. } | Why::FartherThanCap { .. } | Why::Uncertified(_))) = &got {
            match buried(flesh, s, node, bands[0], left.saturating_sub(evals), &mut evals) {
                Ok(Some((bone, part, depth, at))) => {
                    total += evals;
                    under.push(Buried { node: node.clone(), why: why.clone(), bone, part, depth, at });
                    continue;
                }
                Ok(None) => {}
                Err(()) => got = ceiling.clone(),
            }
        }
        total += evals;
        out.push(Placed { node: node.clone(), bone, got, evaluations: evals, mesh: None });
    }
    let left_out = (nodes.len() > lim.nodes).then(|| LeftOut { first: lim.nodes, count: nodes.len() - lim.nodes });
    let bones = s.bones().iter().map(|b| BoneLink { name: b.name.clone(), parent: b.parent }).collect();
    let parts = (0..flesh.parts()).map(|i| part_name(flesh, s, i)).collect();
    Ok(Nodes { nodes: out, buried: under, bones, parts, left_out, evaluations: total, unplaced_landmarks: Vec::new() })
}

/// A person's nodes as data (NERVUS.md, section 2), on `s` (the skeleton of its recipe, twins
/// included): each bone's head and tail (joints, `bone.head` and `bone.tail`); its stations' rings
/// ([`RING`], `bone.station@k` with the station's description as one word, the distance asked
/// from its half breadth and depths, its offset counted; [`OUTLINE`]'s rays meant for any part's
/// surface and asked half the body's bideltoid breadth);its places (homo's `Place`, `bone.place`); and the frame's joints the generator places
/// at a bone's end (landmarks, `landmark.joint`; the others are named in the second list). An `_r`
/// bone's nodes are its `_l` twin's mirrored ([`Twin::Of`]).
pub fn homo_nodes(man: &Homo, s: &Skeleton) -> (Vec<Node>, Vec<&'static str>) {
    let mut nodes = Vec::new();
    for b in s.bones() {
        let twin_of = b.name.strip_suffix("_r").map(|stem| format!("{stem}_l"));
        let own = man.bones.iter().find(|h| h.name == b.name);
        let Some(h) = own.or_else(|| twin_of.as_deref().and_then(|l| man.bones.iter().find(|h| h.name == l))) else { continue };
        let mirror = h.name != b.name;
        let m = if mirror { -1.0 } else { 1.0 };
        let mp = |p: [f64; 3]| [m * p[0], p[1], p[2]];
        let twin = |name: &str| if mirror { Twin::Of(name.replacen(&b.name, h.name, 1)) } else { Twin::None };
        let mut push = |name: String, kind, t, direction: [f64; 3], target, station, asked| {
            let tw = twin(&name);
            nodes.push(Node { name, kind, bone: b.name.clone(), t, offset: [0.0; 2], direction: [direction[0], direction[1], m * direction[2]], target, twin: tw, station, asked, parent: None, numbers: Vec::new(), serves: Vec::new(), numbers_only: false });
        };
        push(format!("{}.head", b.name), Kind::Joint, 0.0, [0.0; 3], Target::Own, None, Asked::Point(mp(h.head)));
        push(format!("{}.tail", b.name), Kind::Joint, 1.0, [0.0; 3], Target::Own, None, Asked::Point(mp(h.tail)));
        for (index, st) in h.stations.iter().enumerate() {
            let [off_s, off_w] = st.form.offset;
            let reach = [st.half[0] + off_s, st.half[1] + off_w, st.half[0] - off_s, st.form.back.unwrap_or(st.half[1]) - off_w];
            for (k, dir) in RING.iter().enumerate() {
                let outline = OUTLINE.iter().any(|(bone, what, rays)| *bone == h.name && *what == st.what && rays.contains(&k));
                let target = if outline { Target::Any } else { Target::Own };
                let station = Some(StationRay { index, ray: k, rays: RING.len() });
                let asked = if outline { man.body().dimension(OUTLINE_MEASURE).map_or(f64::NAN, |mm| mm / 2000.0) } else { reach[k] };
                push(format!("{}.{}@{k}", b.name, word_of(st.what)), Kind::Station, st.t, [0.0, dir[0], dir[1]], target, station, Asked::Distance(asked));
            }
        }
        for p in &h.places {
            push(format!("{}.{}", b.name, word_of(p.name)), Kind::Place, p.at, [0.0, p.side[0], p.side[1]], Target::Own, None, Asked::Ray);
        }
    }
    // The frame's joints the generator places at a bone's end (within 0.1 mm), as landmarks.
    let mut unplaced = Vec::new();
    for j in specula_corpus::Joint::all() {
        let p = man.frame.at(j);
        let near = |q: [f32; 3]| norm(sub(q.map(f64::from), p)) <= 1.0e-4;
        let end = s.bones().iter().find_map(|b| if near(b.head) { Some((b, 0.0)) } else if near(b.tail) { Some((b, 1.0)) } else { None });
        match end {
            Some((b, t)) => nodes.push(Node { name: format!("landmark.{}", j.name()), kind: Kind::Landmark, bone: b.name.clone(), t, offset: [0.0; 2], direction: [0.0; 3], target: Target::Any, twin: Twin::None, station: None, asked: Asked::Point(p), parent: None, numbers: Vec::new(), serves: Vec::new(), numbers_only: false }),
            None => unplaced.push(j.name()),
        }
    }
    (nodes, unplaced)
}

/// A person's nodes placed on its field (its recipe at [`homo::RESOLUTION`]), at `bands`.
pub fn of_homo(man: &Homo, bands: &[f64]) -> Result<Nodes, Refused> {
    let recipe = man.recipe(homo::RESOLUTION);
    let field = man.field().map_err(|e| Refused::Body(NotMeasured::new(format!("the person's field: {e}"))))?;
    let s = Skeleton::of_body(&recipe).map_err(Refused::Body)?;
    let (nodes, unplaced) = homo_nodes(man, &s);
    let mut out = place_all(field.flesh(), &s, &nodes, bands)?;
    out.unplaced_landmarks = unplaced;
    Ok(out)
}

/// A person's nodes as [`of_homo`] places them, followed by those `plan` emits on them
/// ([`super::planum::emit`]; the nodes view's list: FABRICA, "Features at the nodes", build item 4).
pub fn of_homo_planned(man: &Homo, plan: &super::planum::Plan, bands: &[f64]) -> Result<Nodes, Refused> {
    let recipe = man.recipe(homo::RESOLUTION);
    let field = man.field().map_err(|e| Refused::Body(NotMeasured::new(format!("the person's field: {e}"))))?;
    let s = Skeleton::of_body(&recipe).map_err(Refused::Body)?;
    let (mut nodes, unplaced) = homo_nodes(man, &s);
    let emitted = super::planum::emit(plan, &s, &nodes).map_err(Refused::Plan)?;
    nodes.extend(emitted);
    let mut out = place_all(field.flesh(), &s, &nodes, bands)?;
    out.unplaced_landmarks = unplaced;
    Ok(out)
}

// ── the mesh at a node (NERVUS 8a, part 2; build item 8a.2) ─────────────────────────────────

/// `x` rounded down by `n` whole steps of the float (a value computed by `n` roundings).
fn down_by(x: f64, n: u32) -> f64 {
    (0..n).fold(x, |x, _| x.next_down())
}

/// `v · L` rounded outward to the side asked (`lower`: a value at most the exact product), for an
/// `L` known to lie in `[ld, lu]`.
fn times_out(v: f64, ld: f64, lu: f64, lower: bool) -> f64 {
    match (v >= 0.0, lower) {
        (true, true) => down_by(v * ld, 1),
        (true, false) => up(v * lu, 1),
        (false, true) => down_by(v * lu, 1),
        (false, false) => up(v * ld, 1),
    }
}

/// Why one node's reading stopped a call.
enum Fail {
    Query(super::proximus::Refused),
    Depth(NotTied),
}

impl Fail {
    fn at(self, node: usize) -> NotAt {
        match self {
            Fail::Query(refused) => NotAt::Query { node, refused },
            Fail::Depth(why) => NotAt::Depth { node, why },
        }
    }
}

/// The mesh read at each of a body's nodes (NERVUS 8a, part 2; build item 8a.2): for one level
/// (`level`, model frame, its corners `f32`; another level is another call, which overwrites every
/// node's [`MeshAt`]: [`MeshAt::level`] says which stands) against the body's field `flesh`
/// through the part's transform `a` (field frame to model), each node of `nodes` gets its
/// [`MeshAt`] as it came to: a crossing (`Got::Surface`) at `A · at`, with the error along its own
/// ray and whether its ray's origin `A c` is inside the mesh; a point (`Got::Point`) at
/// `A · point`, with whether it is inside and the field's depth there; an asked point
/// ([`Why::InNumbersOnly`], [`Why::NotRead`]) at `A · at`, as a point and labelled [`Of::Asked`];
/// any other node not placed, and a point with a reading not measured, none. Each node's distance
/// is `d̂ = dist(A x, M)` (8a.1, ties to the lower face), the true distance within `[d̂ − spread −
/// η_M, d̂ + spread + η_M]`. Rest pose only. Returns the work done ([`MeshWork`]).
///
/// Bounded: at most [`MAX_NODES`] nodes a call ([`NotAt::Nodes`]); a node takes one nearest query
/// (two for a crossing: its point and its ray's origin, the origin's memoised), one ray (searched
/// to the level's box's far side when the node asks no distance, as the field's search is: from an
/// origin outside the mesh the hit can be another part's, and [`MeshAt::side`] says when the
/// origin is outside), one distance a place of the level for its [`MESH_AT_VERTICES`] nearest, and
/// for a point or an asked point the field's depth (at most [`MAX_VERTEX_READINGS`] readings);
/// one winding sum (a solid angle every face) for each distinct judged point, memoised by the
/// point (a station's rays share their origin). Each query within `proximus`'s own ceilings, a
/// refusal naming the node ([`NotAt::Query`]). Nothing is written unless every node is read.
/// Deterministic: nodes in order, `f64` arithmetic, `dmath` for the winding's one transcendental.
///
/// **Cost** (review `rev-meshat/1`, m5; release, the median man at level 0: 467 nodes, 21,112
/// triangles): 1.31 s a call before the memo, 1.23 s of it 465 winding sums at 126 ns a face;
/// after the memo, measured once in release by the fix round (the median man's test, alone in its run): 0.774 s a call, 199 winding sums (4,201,288 solid angles, about 0.53 s at that rate) and 4,909,470 place distances. The winding sums dominate, so the call's time is about
/// `MeshWork::winding_faces` × 126 ns; its ceiling, `MAX_NODES` sums of
/// [`proximus::MOST_TRIANGLES`](super::proximus::MOST_TRIANGLES) faces, is about 4.1e9 solid
/// angles, **about 8.6 minutes a call**. No cap on that work is built (owed: a work cap refused by
/// name, NERVUS 8a's build list). **An engine caller must offload it** (AGENTS rule 15:
/// `Engine::offload`), never call it on the engine thread.
pub fn mesh_at(flesh: &Flesh, a: &ToModel, level: &crate::mesh::MeshData, nodes: &mut Nodes) -> Result<MeshWork, NotAt> {
    mesh_at_by(&|q| side(flesh, q), Some(flesh), a, level, &mut nodes.nodes)
}

/// The level's places (vertices at one `f32` point once), in the order of their lowest index: the
/// index, the copies and the point.
fn places_of(level: &crate::mesh::MeshData) -> Vec<(u32, u32, [f64; 3])> {
    let mut seen: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut out: Vec<(u32, u32, [f64; 3])> = Vec::new();
    for (i, v) in level.positions.iter().enumerate() {
        let key = v.map(f32::to_bits);
        if let Some(&at) = seen.get(&key) {
            out[at].1 += 1;
            continue;
        }
        seen.insert(key, out.len());
        out.push((i as u32, 1, v.map(f64::from)));
    }
    out
}

/// What one call shares between its nodes: the level, its index, its box, its places, and the
/// winding judgements memoised by the point judged (its bits and its `ρ`'s).
struct Reading<'m> {
    level: &'m crate::mesh::MeshData,
    known: Level,
    p: super::proximus::Proximus<'m>,
    bbox: ([f64; 3], [f64; 3]),
    places: Vec<(u32, u32, [f64; 3])>,
    sides: BTreeMap<[u64; 4], (f64, super::proximus::Judged)>,
    near: Vec<u16>,
    work: MeshWork,
}

/// [`mesh_at`] read through `read` (the field's depth), the depth's slope from `slope` where given.
fn mesh_at_by(read: &dyn Fn([f32; 3]) -> Value, slope: Option<&Flesh>, a: &ToModel, level: &crate::mesh::MeshData, placed: &mut [Placed]) -> Result<MeshWork, NotAt> {
    if placed.len() > MAX_NODES {
        return Err(NotAt::Nodes { count: placed.len() });
    }
    let p = super::proximus::Proximus::new(&level.positions, &level.indices).map_err(NotAt::Mesh)?;
    // The level's box, for a ray asked no distance (no cap applies: the far side of the box).
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in &level.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(f64::from(v[k]));
            hi[k] = hi[k].max(f64::from(v[k]));
        }
    }
    let places = places_of(level);
    let mut r = Reading { level, known: Level::of(level), p, bbox: (lo, hi), work: MeshWork { places: places.len(), ..MeshWork::default() }, places, sides: BTreeMap::new(), near: Vec::new() };
    if faults().at_half_write {
        for (i, n) in placed.iter_mut().enumerate() {
            let m = at_node(read, slope, a, &mut r, n).map_err(|f| f.at(i))?;
            n.mesh = m;
        }
        return Ok(r.work);
    }
    let mut out = Vec::with_capacity(placed.len());
    for (i, n) in placed.iter().enumerate() {
        out.push(at_node(read, slope, a, &mut r, n).map_err(|f| f.at(i))?);
    }
    for (n, m) in placed.iter_mut().zip(out) {
        n.mesh = m;
    }
    Ok(r.work)
}

/// The ball of three coordinate readings' bounds (a point's), rounded up; `None` when a reading
/// was not measured. Infinite where a bound is not finite.
fn ball_of(pts: &[Measured; 3]) -> Option<([f64; 3], f64)> {
    let (Ok(r0), Ok(r1), Ok(r2)) = (&pts[0], &pts[1], &pts[2]) else { return None };
    let e = [r0, r1, r2].map(|r| r.error().unwrap_or(f64::INFINITY));
    let ball = if faults().at_one_reading { e[0] } else { up(norm(e), 2) };
    Some(([r0.value(), r1.value(), r2.value()], ball))
}

/// One node's [`MeshAt`], or `None` for a node with no point to read.
fn at_node(read: &dyn Fn([f32; 3]) -> Value, slope: Option<&Flesh>, a: &ToModel, r: &mut Reading<'_>, n: &Placed) -> Result<Option<MeshAt>, Fail> {
    let f = faults();
    // The node's field-frame point `o` and how far the true point may lie from it (field frame):
    // the ball of its three coordinate readings (a crossing's `node.point`, a joint's point).
    let (of, o, ball) = match &n.got {
        Got::Surface(x) => {
            let ball = ball_of(&x.point).map_or(f64::INFINITY, |b| b.1);
            (Of::Crossing, x.at, if f.at_no_e { 0.0 } else { ball })
        }
        Got::Point(pts) => {
            let Some((o, ball)) = ball_of(pts) else { return Ok(None) };
            (Of::Point, o, ball)
        }
        Got::NotPlaced(Why::InNumbersOnly { at } | Why::NotRead { at }) => (if f.at_asked_as_crossing { Of::Crossing } else { Of::Asked }, *at, 0.0),
        Got::NotPlaced(_) => return Ok(None),
    };
    let y = a.apply(o);
    let rho_a = if f.at_no_rho { 0.0 } else { a.apply_rounding(o) };
    let nearest = r.p.nearest(y).map_err(Fail::Query)?;
    let eta = if f.at_no_eta { rho_a } else { up(nearest.eta + rho_a, 1) };
    let spread = if ball == 0.0 {
        0.0
    } else if f.at_spread_no_s_max {
        up(ball, 1)
    } else {
        up(a.s_max() * ball, 1)
    };
    let d = nearest.distance;
    let lo = down_by(d - spread - eta, 2);
    let lo = if f.at_lo_unclamped { lo } else { lo.max(0.0) };
    let hi = up(d + spread + eta, 2);
    let (along, side_at, side_rho, side_near) = match &n.got {
        Got::Surface(x) => {
            let (c, dir) = (a.apply(x.origin), a.linear(x.direction));
            let rho_c = a.apply_rounding(x.origin);
            // The crossing's place along its ray: `node.surface`, `mid ± te`.
            let place = x.along.as_ref().ok().and_then(|m| m.error().map(|e| (m.value(), e))).filter(|(m, e)| m.is_finite() && e.is_finite());
            let along = match place {
                None => Along::NotMeasured,
                Some((mid, te)) => {
                    let len = norm(dir);
                    let (ld, lu) = (down_by(len, 2), up(len, 2));
                    let t_max = match n.node.asked {
                        Asked::Distance(asked) => up(CAP * asked.max(0.0) + x.band, 2),
                        // No cap applies to a ray asked no distance: the far side of the level's
                        // box (review `rev-meshat/1`, m9: a cap is owed, as text first).
                        _ => {
                            let (blo, bhi) = r.bbox;
                            let far = norm([0, 1, 2].map(|k| (blo[k] - c[k]).abs().max((bhi[k] - c[k]).abs())));
                            up(up(far, 2) / ld, 1)
                        }
                    };
                    let hits = r.p.hits(c, dir, t_max).map_err(Fail::Query)?;
                    match hits.first {
                        Some(h) => {
                            let (t_lo, t_hi) = if f.at_along_no_ball { (mid, mid) } else { (down_by(mid - te, 1), up(mid + te, 1)) };
                            let (lo_t, hi_t) = (down_by(h.t - t_hi, 1), up(h.t - t_lo, 1));
                            let (alo, ahi) = (times_out(lo_t, ld, lu, true), times_out(hi_t, ld, lu, false));
                            let (alo, ahi) = if f.at_along_sign { (-ahi, -alo) } else { (alo, ahi) };
                            Along::Measured(AlongRay { face: h.face, t: h.t, entering: h.entering ^ f.at_entering_flipped, lo: alo, hi: ahi })
                        }
                        None => Along::NoHit { t_max },
                    }
                }
            };
            (Some(along), c, rho_c, None)
        }
        _ => (None, y, rho_a, Some(nearest)),
    };
    // The winding judgement at the point judged, memoised by it (and its `ρ`).
    let key = [side_at[0].to_bits(), side_at[1].to_bits(), side_at[2].to_bits(), side_rho.to_bits()];
    let (winding, judged) = match r.sides.get(&key) {
        Some(&got) => got,
        None => {
            let near = match side_near {
                Some(nr) => nr,
                None => r.p.nearest(side_at).map_err(Fail::Query)?,
            };
            let w = r.p.winding(side_at);
            r.work.windings += 1;
            r.work.winding_faces += (r.level.indices.len() / 3) as u64;
            let judged = super::proximus::judge(w, down_by(near.lo - side_rho, 1), up(near.eta + side_rho, 1));
            r.sides.insert(key, (w, judged));
            (w, judged)
        }
    };
    let (winding, judged) = if f.at_winding_negated && of != Of::Crossing { (-winding, super::proximus::judge(-winding, down_by(nearest.lo - side_rho, 1), up(nearest.eta + side_rho, 1))) } else { (winding, judged) };
    let depth = match of {
        Of::Crossing if matches!(n.got, Got::Surface(_)) => None,
        _ => {
            let y32 = y.map(|v| v as f32);
            let moved = up(up(norm(sub(y, y32.map(f64::from))), 2) + rho_a, 1);
            let (off, _) = distantia::sloped(read, slope, a, y32, FAR_CAP, &mut r.near).map_err(Fail::Depth)?;
            let (dlo, dhi) = if f.at_depth_inward { (off.near + moved, off.far.map(|v| v - moved)) } else { (down_by(off.near - moved, 1).max(0.0), off.far.map(|v| up(v + moved, 1))) };
            Some(Depth { off, moved, lo: dlo, hi: dhi })
        }
    };
    // The nearest places: one pass, the best kept in order (distance, then index).
    let mut vertices: Vec<NearVertex> = Vec::with_capacity(MESH_AT_VERTICES + 1);
    for &(index, copies, v) in &r.places {
        let dv = norm(sub(v, y));
        let at = vertices.partition_point(|w| w.distance < dv || (w.distance == dv && (w.index < index) != f.at_ties_high));
        if at < MESH_AT_VERTICES {
            vertices.insert(at, NearVertex { index, copies, distance: dv });
            vertices.truncate(MESH_AT_VERTICES);
        }
    }
    r.work.nodes += 1;
    r.work.vertex_reads += r.places.len() as u64;
    Ok(Some(MeshAt {
        level: r.known,
        of,
        at: y,
        rho_a,
        face: nearest.face,
        region: nearest.region,
        bary: nearest.bary,
        point: nearest.point,
        distance: d,
        eta,
        spread,
        lo,
        hi,
        along,
        side: Winding { at: side_at, winding, judged },
        depth,
        vertices,
        weights: Weights::NotBound,
    }))
}

/// The instruments of this module with their cases: what the gate calibrates.
pub fn calibrated() -> &'static [Calibrated] {
    static LIST: [Calibrated; 4] = [
        Calibrated::new(&SURFACE, cases::surface_cases),
        Calibrated::new(&POINT, cases::point_cases),
        Calibrated::new(&NEAR, distantia::near_cases),
        Calibrated::new(&FAR, distantia::far_cases),
    ];
    &LIST
}

mod cases;
mod distantia;
pub use distantia::{off, side, tie_vertices, Bracket, NotTied, Off, Sided, Tied, TiedVertex, ToModel, Value, FAR_CAP, MAX_BISECTIONS, MAX_TIE_READINGS, MAX_VERTEX_READINGS};
#[allow(unused_imports, reason = "the cover (NERVUS 8a.3) reads them; until then the tests do")]
pub(crate) use distantia::{bracket_by, off_by};

#[cfg(test)]
mod tests;
