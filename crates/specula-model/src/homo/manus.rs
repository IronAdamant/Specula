//! The fingers as numbers at nodes (FABRICA, "Features at the nodes", section 6 and section 12;
//! build item 23): each hand's index, middle, ring and little finger a digit chain of the human
//! plan in numbers only (no field changes: decision 3 of that text, until the mesher is reopened),
//! hanging from the frame's knuckle (`hand_l.tail`), with its lengths split by Greiner 1991's
//! links and its joint breadths from Greiner scaled by `hand_breadth`, each number with its
//! source; the right hand the left's mirror twin by the plan's symmetry.
//!
//! **Lengths (section 6, "Lengths (corrected, C5)").** The frame's knuckle, where the hand bone
//! ends, gives the knuckle row's place along the hand: the middle finger's MCP lies at its distance
//! from the wrist. Across the hand it does not: the row is centred on the hand bone (the palm is
//! centred on the bone; the lead's decision of 2026-12-07), so the middle's MCP lies a third of the
//! way from the index's to the little's, 10.35; 9.21 mm toward the thumb on the median man; woman
//! (the engine's own placement, below). Its chain runs to the measured tip, the hand link `hand`
//! (wrist crease to the middle fingertip). The other digits' MCPs lie behind the middle's by
//! Greiner's metacarpal link differences scaled by the hand link over Greiner's (read here as
//! Greiner's middle finger's tip to wrist crease, dimension 24: the same quantity as the corpus's
//! link), their tips at Greiner's digit heights as shares of the middle's (dimensions 11, 23, 35,
//! 47: heights above the wrist-crease baseline, A9's definition), times the hand link. Each chain,
//! MCP to tip, is split by that digit's own proximal, medial and distal links as shares of their
//! sum. **The index's distal is derived** (section 12, flag (a); the lead's decision of
//! 2026-12-07) as its link less its proximal and medial, 2.49; 2.26 cm, labelled derived; the
//! printed distal (the middle's, a duplicated page) is never used.
//!
//! **Breadths.** At PIP and DIP, Greiner's joint breadths scaled by the person's `hand_breadth`
//! over Greiner's measured hand breadth (dimension 63). **Thickness is owed** ([`OWED_THICKNESS`]):
//! section 6 derives it from Greiner's circumferences at the same joints, which B10 does not type
//! (section 12; request 1 to the research side). Nothing here guesses it.
//!
//! **Placement the text gives as the engine's own:** the knuckles of II to V spread evenly across
//! `hand_breadth` less half the edge finger's PIP breadth at each side (index toward the thumb,
//! the hand bone's side); each finger straight, turned out from the middle by 6 degrees in the
//! palm's plane; each nail a place on the distal's back at 0.6 of it, `width` 0.8 of the DIP
//! breadth and `length` 0.5 of the distal link; the webs 2 to 4 at Greiner's crotch heights as
//! shares of the middle's height, across midway between the two digits' axes (that midway is
//! this module's reading of "the crease between two proximal phalanges").
//!
//! **Not built here, owed by name in the emitted plan:** the thumb and web 1 ([`OWED_THUMB`]: the
//! text this module was built from placed neither the thumb's joint at the wrist's side across nor
//! in depth, and gave its direction twice, which did not agree), carried as
//! [`SourceRange::Owed`] on the index MCP's `across` (the thumb's side of the row); the thickness
//! ([`OWED_THICKNESS`]), carried as [`SourceRange::Owed`] on the chain's `breadth_scale` (which
//! rides on the index MCP too). So `homo::plan_for` and `sight_nodes` list both on each hand.
//! **The turn** (6 degrees, the engine's own rest pose) is [`SourceRange::Unresolved`]
//! ([`POSE_UNRESOLVED`]) on every digit's `turn`. **Source ranges:** otherwise the text states none
//! for a finger's number, so each is [`SourceRange::NotSourced`] (section 11's rule would read a
//! human range off Greiner's SDs; on which quantity, the scaled default or a share, the text does
//! not say).

use super::Homo;
use crate::nervus::planum::{Chain, Digit, Feature, Point};
use crate::nervus::vinculum::{Age, Count, Kind, Licence, Number, Sample, Sexes, Size, Source, SourceRange, Statistic, Target};
use crate::dmath;
use specula_core::numerus::Unit;
use specula_corpus::Sex;
use std::fmt;

/// Greiner 1991 as B10 files it (section 2.1), its id as FABRICA section 11's "Source ids" gives it.
pub const B10_GREINER: &str = "B10-measured-landmarks-hands-feet-trunk.section2_1";
/// What the thumb and the thumb's web wait on (the text's silence on the thumb's base).
pub const OWED_THUMB: &str = "fabrica.6.thumb";
/// What the fingers' thickness waits on (section 12: Greiner's joint circumferences, from which
/// section 6 derives it).
pub const OWED_THICKNESS: &str = "fabrica.12.thickness";
/// What the fingers' turn waits on: the 6 degrees are the engine's own rest pose, unresolved
/// against the survey's (section 12).
pub const POSE_UNRESOLVED: &str = "fabrica.12.pose";

/// The digits built, in order across the hand from the thumb's side.
pub const DIGITS: [&str; 4] = ["index", "middle", "ring", "little"];
/// The joints of a digit chain, each hanging from the one before (the nail from the tip).
pub const JOINTS: [&str; 5] = ["mcp", "pip", "dip", "tip", "nail"];
/// The webs built (web 1, between the thumb and the index, is owed with the thumb).
pub const WEBS: [&str; 3] = ["2", "3", "4"];
/// The nodes one hand adds: four digits of five, three webs.
pub const HAND_NODES: usize = DIGITS.len() * JOINTS.len() + WEBS.len();

// Greiner 1991's rows as B10 section 2.1 prints them, cm, [men, women], digits index, middle,
// ring, little. Each checked against B10's table as typed.
/// Metacarpal link (the proximal transverse palm crease to the wrist baseline).
const METACARPAL: [[f64; 4]; 2] = [[7.68, 8.46, 7.81, 7.39], [6.96, 7.81, 7.16, 6.79]];
/// Proximal phalanx link.
const PROXIMAL: [[f64; 4]; 2] = [[6.08, 5.48, 5.29, 4.15], [5.65, 4.97, 4.84, 3.78]];
/// Medial phalanx link.
const MEDIAL: [[f64; 4]; 2] = [[2.26, 2.64, 2.43, 1.75], [2.11, 2.51, 2.28, 1.63]];
/// Distal phalanx link as printed; the index's (a duplicate of the middle's) is never read.
const DISTAL: [[f64; 4]; 2] = [[2.84, 2.84, 2.96, 2.73], [2.55, 2.55, 2.61, 2.37]];
/// Link (tip to the palm crease): the index's derives its distal.
const LINK: [[f64; 4]; 2] = [[10.83, 10.99, 10.69, 8.60], [10.02, 10.03, 9.73, 7.76]];
/// Digit height (tip above the wrist-crease baseline).
const HEIGHT: [[f64; 4]; 2] = [[18.00, 19.41, 18.02, 14.54], [16.51, 17.79, 16.46, 13.21]];
/// PIP and DIP breadths.
const PIP_BREADTH: [[f64; 4]; 2] = [[2.30, 2.25, 2.14, 1.92], [1.99, 1.93, 1.84, 1.65]];
const DIP_BREADTH: [[f64; 4]; 2] = [[2.01, 1.98, 1.85, 1.74], [1.73, 1.71, 1.58, 1.47]];
/// Crotch heights 2 to 4 (index–middle, middle–ring, ring–little).
const CROTCH: [[f64; 3]; 2] = [[11.04, 10.99, 9.66], [10.05, 10.03, 8.79]];
/// The middle finger's tip to wrist crease (dimension 24): the hand link's scale.
const TIP_TO_WRIST: [f64; 2] = [19.45, 17.84];
/// Measured hand breadth (dimension 63): the breadths' scale.
const HAND_BREADTH: [f64; 2] = [9.04, 7.95];

/// Each finger turned out from the middle, degrees (section 6, the engine's own), index first.
const TURN: [f64; 4] = [6.0, 0.0, -6.0, -6.0];
/// The nail along the distal from the DIP, a share of it (section 6, the engine's own).
const NAIL_AT: f64 = 0.6;
/// The nail's width, a share of the DIP breadth, and its length, a share of the distal link
/// (section 6, the engine's own until R9-B2's S4 tables are read).
const NAIL_WIDTH: f64 = 0.8;
const NAIL_LENGTH: f64 = 0.5;
/// The web midway between the two digits' axes (this module's reading).
const WEB_ACROSS: f64 = 0.5;

/// Greiner 1991's sample (FABRICA section 12; B10 section 2.1), the person's sex's rows (0 men, 1
/// women): the 1987–88 ANSUR survey, 1,003 men and 1,304 women, measured means, public domain;
/// ages not given in the text.
pub fn greiner_sample(row: usize) -> Sample {
    Sample {
        study: "greiner-1991".into(),
        population: "US Army personnel, the 1987-88 ANSUR survey, hands digitised from photographs".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(1003), women: Count::Of(1304) },
        age: Age::NotGiven,
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

/// Why the fingers' numbers made no plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A corpus dimension the hand reads is not the body's.
    Dimension { name: &'static str },
    /// The person has no such hand bone.
    NoHand { bone: &'static str },
    /// A validity relation fails (section 3's and the item's): which digit, which relation, and
    /// its two sides (metres).
    Relation { digit: &'static str, relation: &'static str, left: f64, right: f64 },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Dimension { name } => write!(f, "the body has no corpus dimension '{name}', which the fingers read"),
            Refused::NoHand { bone } => write!(f, "the person has no bone '{bone}'"),
            Refused::Relation { digit, relation, left, right } => write!(f, "the {digit} finger's relation '{relation}' fails: {left} against {right}"),
        }
    }
}

/// The seeded faults (tests only): each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The index's printed distal used, not the derived (section 12, flag (a)).
    printed_distal: bool,
    /// The ring's medial share negated.
    medial_negative: bool,
    /// The segments as Greiner prints them, not split from the chain.
    unsplit: bool,
    /// Each tip measured from the knuckle, not the wrist.
    tip_from_knuckle: bool,
    /// The knuckles spread over twice the hand's breadth.
    spread_wide: bool,
    /// The breadths not scaled by `hand_breadth`.
    breadth_unscaled: bool,
    /// The little finger's MCP put behind the wrist (its distance from the wrist negated).
    mcp_behind_wrist: bool,
    /// The little finger's MCP put a whole hand's breadth off the axis, away from the thumb.
    little_out: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { printed_distal: false, medial_negative: false, unsplit: false, tip_from_knuckle: false, spread_wide: false, breadth_unscaled: false, mcp_behind_wrist: false, little_out: false }) };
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

/// `a > b`, false for a NaN.
fn above(a: f64, b: f64) -> bool {
    a.partial_cmp(&b) == Some(std::cmp::Ordering::Greater)
}

/// `a <= b`, false for a NaN.
fn at_most(a: f64, b: f64) -> bool {
    matches!(a.partial_cmp(&b), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal))
}

/// A corpus dimension of the body, metres.
fn dim(man: &Homo, name: &'static str) -> Result<f64, Refused> {
    man.body().dimension(name).map(|mm| mm / 1000.0).ok_or(Refused::Dimension { name })
}

/// One digit's numbers (metres, `turn` in degrees), section 6.
#[derive(Clone, Debug, PartialEq)]
pub struct Finger {
    /// The MCP's distance from the wrist along the hand bone.
    pub from_wrist: f64,
    /// The tip's height above the wrist (the hand link times Greiner's height share).
    pub tip_from_wrist: f64,
    /// MCP to tip: `tip_from_wrist − from_wrist`.
    pub length: f64,
    /// The proximal, medial and distal segments, summing to `length`.
    pub segments: [f64; 3],
    /// The PIP and DIP breadths.
    pub breadths: [f64; 2],
    /// The MCP's offset from the hand bone's axis toward the thumb (the hand bone's side); the
    /// middle's is not 0 (the row is centred on the bone, not on the middle).
    pub across: f64,
    /// Turned out from the middle, degrees.
    pub turn: f64,
}

/// One hand's numbers (section 6), the same for both hands (the right is the left's twin).
#[derive(Clone, Debug, PartialEq)]
pub struct Hand {
    /// The sex's row of Greiner's tables (0 men, 1 women).
    pub row: usize,
    /// The corpus's hand link, `hand_length` and `hand_breadth`.
    pub link: f64,
    pub length: f64,
    pub breadth: f64,
    /// The hand bone's length, wrist to the frame's knuckle (as the skeleton stores it).
    pub knuckle: f64,
    /// The hand link over Greiner's middle tip to wrist crease; `hand_breadth` over Greiner's.
    pub scale: f64,
    pub breadth_scale: f64,
    /// Index, middle, ring, little.
    pub fingers: [Finger; 4],
    /// Webs 2 to 4: the height above the wrist and the offset toward the thumb.
    pub webs: [[f64; 2]; 3],
}

/// The index's distal link, cm: derived (link − proximal − medial) unless the seeded fault reads
/// the printed one.
fn distal(row: usize, d: usize) -> f64 {
    if d == 0 && !faults().printed_distal {
        LINK[row][0] - PROXIMAL[row][0] - MEDIAL[row][0]
    } else {
        DISTAL[row][d]
    }
}

impl Hand {
    /// The person's fingers (section 6's construction), checked by [`Hand::check`].
    pub fn of(man: &Homo) -> Result<Hand, Refused> {
        let row = usize::from(man.body().sex() == Sex::Female);
        let fault = faults();
        let (link, length, breadth) = (dim(man, "hand")?, dim(man, "hand_length")?, dim(man, "hand_breadth")?);
        let bone = man.bones.iter().find(|b| b.name == "hand_l").ok_or(Refused::NoHand { bone: "hand_l" })?;
        let (h, t) = (bone.head.map(|v| f64::from(v as f32)), bone.tail.map(|v| f64::from(v as f32)));
        let knuckle = [0, 1, 2].map(|k| t[k] - h[k]).iter().map(|x| x * x).sum::<f64>().sqrt();
        let cm = |v: f64| v / 100.0;
        let scale = link / cm(TIP_TO_WRIST[row]);
        let breadth_scale = if fault.breadth_unscaled { 1.0 } else { breadth / cm(HAND_BREADTH[row]) };
        let pip = |d: usize| breadth_scale * cm(PIP_BREADTH[row][d]);
        // The knuckles: index at the thumb's edge less half its breadth, little at the other edge
        // less half its own, middle and ring evenly between. The row is centred on the hand bone,
        // so the middle's MCP is not on the bone's axis: it lies a third of the way from the index
        // to the little, 10.35; 9.21 mm toward the thumb on the median man; woman. The frame's
        // knuckle gives the row's place along the hand only.
        let span = if fault.spread_wide { 2.0 * breadth } else { breadth };
        let (first, last) = (span / 2.0 - pip(0) / 2.0, -span / 2.0 + pip(3) / 2.0);
        let finger = |d: usize| {
            let mut from_wrist = knuckle - scale * cm(METACARPAL[row][1] - METACARPAL[row][d]);
            if fault.mcp_behind_wrist && d == 3 {
                from_wrist = -from_wrist;
            }
            let base = if fault.tip_from_knuckle { knuckle } else { 0.0 };
            let tip_from_wrist = base + link * HEIGHT[row][d] / HEIGHT[row][1];
            let length = tip_from_wrist - from_wrist;
            let links = [PROXIMAL[row][d], MEDIAL[row][d], distal(row, d)];
            let sum: f64 = links.iter().sum();
            let mut segments = if fault.unsplit { links.map(cm) } else { links.map(|l| length * l / sum) };
            if fault.medial_negative && d == 2 {
                segments[1] = -segments[1];
            }
            let across = if fault.little_out && d == 3 { -breadth } else { first + (last - first) * d as f64 / 3.0 };
            Finger { from_wrist, tip_from_wrist, length, segments, breadths: [pip(d), breadth_scale * cm(DIP_BREADTH[row][d])], across, turn: TURN[d] }
        };
        let fingers = [finger(0), finger(1), finger(2), finger(3)];
        // A digit's axis offset toward the thumb at a height above the wrist.
        let axis = |f: &Finger, y: f64| {
            let (sin, cos) = dmath::sin_cos_deg(f.turn);
            f.across + (y - f.from_wrist) * sin / cos
        };
        let webs = std::array::from_fn(|k| {
            let y = link * CROTCH[row][k] / HEIGHT[row][1];
            let (a, b) = (axis(&fingers[k], y), axis(&fingers[k + 1], y));
            [y, a + WEB_ACROSS * (b - a)]
        });
        let hand = Hand { row, link, length, breadth, knuckle, scale, breadth_scale, fingers, webs };
        hand.check()?;
        Ok(hand)
    }

    /// The validity relations (section 3: a finger's links positive and its tip beyond its last
    /// joint; the item's: the segments sum to the chain, each tip within the hand's length, each
    /// knuckle within its breadth). A violation is refused naming the digit and the relation,
    /// never clamped.
    pub fn check(&self) -> Result<(), Refused> {
        for (d, f) in self.fingers.iter().enumerate() {
            let digit = DIGITS[d];
            let fail = |relation: &'static str, left: f64, right: f64| Err(Refused::Relation { digit, relation, left, right });
            if let Some(&s) = f.segments.iter().find(|s| !above(**s, 0.0)) {
                return fail("links positive", s, 0.0);
            }
            if !(f.from_wrist > 0.0 && f.from_wrist < f.tip_from_wrist) {
                return fail("tip beyond the knuckle, the knuckle beyond the wrist", f.from_wrist, f.tip_from_wrist);
            }
            let sum: f64 = f.segments.iter().sum();
            if !at_most((sum - f.length).abs(), 1.0e-12 * f.length) {
                return fail("segments sum to the chain", sum, f.length);
            }
            let (_, cos) = dmath::sin_cos_deg(f.turn);
            let tip = f.from_wrist + f.length * cos;
            if !at_most(tip, self.length) {
                return fail("tip within the hand's length (hand_length)", tip, self.length);
            }
            if !above(self.breadth / 2.0, f.across.abs()) {
                return fail("knuckle within the hand's breadth (hand_breadth / 2)", f.across.abs(), self.breadth / 2.0);
            }
        }
        Ok(())
    }

    /// The left hand's digit chain and webs (the right's are their twins by the plan's mirror).
    pub fn plan_parts(&self) -> (Chain, Feature) {
        let row = self.row;
        let (m, r, deg) = (Unit::M, Unit::Ratio, Unit::Deg);
        let filed = |name: &str, value: f64| Number::new(name, value, m, Source::Filed(B10_GREINER.to_owned())).with_sample(greiner_sample(row));
        let own = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Engine);
        let corpus = |name: &str, value: f64, unit: Unit, dim: &str| Number::new(name, value, unit, Source::Corpus(dim.to_owned()));
        let owed = |item: &str| SourceRange::Owed { item: item.to_owned() };
        let cm = |v: f64| v / 100.0;
        let kb = self.knuckle;
        // A step of `l` along a finger turned by `turn` degrees, as a point's `t` and offset.
        let step = |l: f64, turn: f64| {
            let (sin, cos) = dmath::sin_cos_deg(turn);
            (l * cos / kb, [l * sin, 0.0])
        };
        let back = [0.0, 0.0, -1.0];
        let point = |name: &str, kind: Kind, (t, offset): (f64, [f64; 2]), direction: [f64; 3], numbers: Vec<Number>| Point { name: name.to_owned(), kind, t, offset, direction, numbers };
        let digits = self
            .fingers
            .iter()
            .enumerate()
            .map(|(d, f)| {
                let (sin, cos) = dmath::sin_cos_deg(f.turn);
                let along = [cos, sin, 0.0];
                let mcp = vec![
                    if d == 1 { corpus("from_wrist", f.from_wrist, m, "hand") } else { filed("from_wrist", f.from_wrist) },
                    filed("metacarpal_filed", cm(METACARPAL[row][d])),
                    filed("tip_from_wrist", f.tip_from_wrist),
                    filed("height_filed", cm(HEIGHT[row][d])),
                    filed("length", f.length),
                    // The index's across: the thumb's side of the row, where the thumb and web 1
                    // are owed.
                    if d == 0 { own("across", f.across, m).with_range(owed(OWED_THUMB)) } else { own("across", f.across, m) },
                    own("turn", f.turn, deg).with_range(SourceRange::Unresolved { item: POSE_UNRESOLVED.to_owned() }),
                ];
                let segment = |k: usize, name: &str, printed: f64, breadth: Option<(f64, f64)>| {
                    let mut v = vec![filed(name, f.segments[k]), filed(&format!("{name}_filed"), cm(printed))];
                    if let Some((b, printed)) = breadth {
                        v.extend([filed("breadth", b), filed("breadth_filed", cm(printed))]);
                    }
                    v
                };
                let pip = segment(0, "proximal", PROXIMAL[row][d], Some((f.breadths[0], PIP_BREADTH[row][d])));
                let dip = segment(1, "medial", MEDIAL[row][d], Some((f.breadths[1], DIP_BREADTH[row][d])));
                let tip = if d == 0 {
                    vec![filed("distal", f.segments[2]), filed("distal_derived", cm(distal(row, 0))), filed("link_filed", cm(LINK[row][0]))]
                } else {
                    segment(2, "distal", DISTAL[row][d], None)
                };
                let nail = vec![own("at", NAIL_AT, r), own("width", NAIL_WIDTH * f.breadths[1], m), own("length", NAIL_LENGTH * f.segments[2], m)];
                let (t0, _) = step(f.from_wrist - kb, 0.0);
                Digit {
                    name: DIGITS[d].to_owned(),
                    joints: vec![
                        point("mcp", Kind::Place, (t0, [f.across, 0.0]), back, mcp),
                        point("pip", Kind::Place, step(f.segments[0], f.turn), back, pip),
                        point("dip", Kind::Place, step(f.segments[1], f.turn), back, dip),
                        point("tip", Kind::Extreme, step(f.segments[2], f.turn), along, tip),
                        point("nail", Kind::Place, step(-(1.0 - NAIL_AT) * f.segments[2], f.turn), back, nail),
                    ],
                }
            })
            .collect();
        let chain_numbers = vec![
            corpus("link", self.link, m, "hand"),
            corpus("knuckle", self.knuckle, m, "hand"),
            corpus("scale", self.scale, r, "hand"),
            filed("tip_to_wrist_filed", cm(TIP_TO_WRIST[row])),
            // The breadths' scale; the thickness beside the breadths is owed.
            corpus("breadth_scale", self.breadth_scale, r, "hand_breadth").with_range(owed(OWED_THICKNESS)),
            filed("hand_breadth_filed", cm(HAND_BREADTH[row])),
        ];
        let chain = Chain { name: "fingers".into(), parent: "hand_l.tail".into(), target: Target::Own, digits, numbers: chain_numbers, numbers_only: true, twinned: true };
        let webs = self
            .webs
            .iter()
            .enumerate()
            .map(|(k, &[y, x])| {
                let numbers = vec![filed("height", y), filed("crotch_filed", cm(CROTCH[row][k])), own("across", x, m)];
                point(WEBS[k], Kind::Extreme, ((y - kb) / kb, [x, 0.0]), [-1.0, 0.0, 0.0], numbers)
            })
            .collect();
        (chain, Feature { name: "web".into(), parent: "hand_l.tail".into(), target: Target::Own, points: webs, numbers: Vec::new(), numbers_only: true, twinned: true })
    }
}

#[cfg(test)]
mod tests;
