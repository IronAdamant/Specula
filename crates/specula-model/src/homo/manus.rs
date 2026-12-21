//! The fingers as numbers at nodes (FABRICA, "Features at the nodes", section 6 and section 12;
//! build item 23): each hand's five digits, the thumb, index, middle, ring and little finger, a
//! digit chain of the human plan in numbers only (no field changes: decision 3 of that text, until the mesher is reopened),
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
//! Greiner's metacarpal link differences scaled by `s`, the hand link over Greiner's (read here as
//! Greiner's middle finger's tip to wrist crease, dimension 24: the same quantity as the corpus's
//! link). **Each finger's chain is Greiner's own links, which do not depend on pose** (the
//! correction of 2026-12-08): `c` × `s` × the digit's proximal + medial + distal links, with one
//! factor for the four fingers, `c` = (`L` − `kb`) / (`s` × the middle's link sum), the engine's own
//! ([`Hand::factor`], `chain_factor` on each finger's `mcp`: it carries the frame's knuckle). The
//! tip is the MCP plus the chain along the finger's axis; Greiner's digit heights (dimensions 11,
//! 23, 35, 47: heights in his photographed spread hand) are comparisons only, a `Compared` record
//! on each `tip_from_wrist`. Each chain is split by that digit's own proximal, medial and distal
//! links as shares of their sum. **The index's distal is derived** (section 12, flag (a); the lead's decision of
//! 2026-12-07) as its link less its proximal and medial, 2.49; 2.26 cm, labelled derived; the
//! printed distal (the middle's, a duplicated page) is never used.
//!
//! **Breadths.** At PIP and DIP, Greiner's joint breadths scaled by the person's `hand_breadth`
//! over Greiner's measured hand breadth (dimension 63), each with a human range of Greiner's
//! sample on its share of `hand_breadth` (section 12, "The fingers' thickness, derived", part 5).
//!
//! **Thickness** (section 12, "The fingers' thickness, derived"; [`depth_of`]): at the nine joints
//! that have both a breadth and a circumference (the thumb's IP, every finger's PIP and DIP), the
//! `girth` is Greiner's circumference scaled as the breadth is, and the `depth` the depth of the
//! ellipse of that breadth and girth: by part 1's "One scale", `breadth_scale` times the depth at
//! Greiner's means (`MEAN_DEPTH`, held by a test to [`super::other_half`] at the means), so no
//! solver runs for a person (the ellipse is the engine's own
//! choice of section, part 3; the source label covers the two rows). Both are filed under A9's id
//! ([`A9_GREINER`]) and carry no source range until request 6 says whether the circumferences were
//! measured or predicted ([`GIRTH_UNRESOLVED`]). Nothing clamps or swaps a depth greater than its
//! breadth (the woman's middle PIP, 1.022).
//!
//! **Placement the text gives as the engine's own:** the knuckles of II to V spread evenly across
//! `hand_breadth` less half the edge finger's PIP breadth at each side (index toward the thumb,
//! the hand bone's side); each finger straight, turned out from the middle by 6 degrees in the
//! palm's plane; each nail a place on the distal's back at 0.6 of it, `width` 0.8 of the DIP
//! breadth and `length` 0.5 of the distal link; the webs 2 to 4 at Greiner's crotch heights as
//! shares of the middle's height, across midway between the two digits' axes (that midway is
//! this module's reading of "the crease between two proximal phalanges").
//!
//! **The thumb and web 1** (section 12, "The thumb, placed"; [`Thumb`]): the first digit of the
//! chain, joints `cmc`, `mcp`, `ip`, `tip`, `nail`, a straight chain along one axis from the wrist
//! line (the engine's convention until request 5), turned from the hand's axis by θ, the frame's
//! reading of Greiner's dimensions 2 and 3: the engine's own, its range unresolved until request 5
//! ([`THUMB_TURN_UNRESOLVED`]), the angle of Greiner's own ratio compared beside it. `cmc` stands in
//! for Greiner's surface landmark 41 and `mcp` for landmark 40 (each a number
//! [`GREINER_LANDMARK`]): neither node is the joint's centre. Its spacings are Greiner's links as
//! printed, times the fingers' `scale`; across, the engine's rule that the first web closes at
//! crotch 1's height, where web 1 is placed. Its other numbers carry the source ranges of the
//! text's part 9 (a human range of Greiner's sample on each number's share of the hand link or
//! `hand_breadth`, by section 11's rounding rule: every printed value, the SD included, widened
//! by half its last digit).
//!
//! **Unresolved by name in the emitted plan:** every `girth` and `depth` ([`GIRTH_UNRESOLVED`]);
//! **the turn** of each finger (6 degrees, the engine's own rest pose), [`SourceRange::Unresolved`]
//! ([`POSE_UNRESOLVED`]) on every finger's `turn`. Nothing on the hand is owed. **Source ranges:**
//! otherwise the text states none for a finger's number but its breadths', so each other is
//! [`SourceRange::NotSourced`].

use super::Homo;
use crate::nervus::planum::{Chain, Digit, Feature, Point};
use crate::nervus::vinculum::{Age, Compared, Count, Kind, Licence, Number, RangeKind, Ranged, Sample, Sexes, Size, Source, SourceRange, Statistic, Target};
use crate::dmath;
use specula_core::numerus::Unit;
use specula_corpus::Sex;
use std::fmt;

/// Greiner 1991 as B10 files it (section 2.1), its id as FABRICA section 11's "Source ids" gives it.
pub const B10_GREINER: &str = "B10-measured-landmarks-hands-feet-trunk.section2_1";
/// Greiner 1991 as A9 types it (its section 1, the table of dimensions): the joints'
/// circumferences and the depths derived from them with the breadths (section 12, "The fingers'
/// thickness, derived", the lead's decisions of 2026-12-08).
pub const A9_GREINER: &str = "A9-hand-dimensions.section1";
/// What the joints' `girth` and `depth` wait on before a source range is attached: request 6,
/// whether Greiner's finger circumferences were measured or predicted by regression (section 12,
/// "The fingers' thickness, derived", parts 2 and 5, and the lead's decisions of 2026-12-08).
pub const GIRTH_UNRESOLVED: &str = "fabrica.12.request6";
/// What the fingers' turn waits on: the 6 degrees are the engine's own rest pose, unresolved
/// against the survey's (section 12).
pub const POSE_UNRESOLVED: &str = "fabrica.12.pose";
/// What the thumb's turn θ waits on: it is the frame's convention (section 12, "The thumb, placed",
/// part 2) until request 5 places the thumb's base landmark, so it carries no source range; the
/// angle of Greiner's own ratio is compared beside it.
pub const THUMB_TURN_UNRESOLVED: &str = "fabrica.12.request5";

/// The thumb's digit name: the chain's first digit (section 12, "The thumb, placed", part 4).
pub const THUMB: &str = "thumb";
/// The thumb's joints, each hanging from the one before (the nail from the tip): its own joint
/// words, `cmc` standing for landmark 41 and `mcp` for landmark 40.
pub const THUMB_JOINTS: [&str; 5] = ["cmc", "mcp", "ip", "tip", "nail"];
/// The four fingers, in order across the hand from the thumb's side (after the thumb).
pub const DIGITS: [&str; 4] = ["index", "middle", "ring", "little"];
/// The joints of a finger, each hanging from the one before (the nail from the tip).
pub const JOINTS: [&str; 5] = ["mcp", "pip", "dip", "tip", "nail"];
/// The webs built, web 1 (between the thumb and the index) first.
pub const WEBS: [&str; 4] = ["1", "2", "3", "4"];
/// The nodes one hand adds: the thumb's five, four fingers of five, four webs (29).
pub const HAND_NODES: usize = THUMB_JOINTS.len() + DIGITS.len() * JOINTS.len() + WEBS.len();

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
/// Digit height (tip above the wrist-crease baseline, in Greiner's spread hand): a comparison for
/// the fingers' tips, never their length; the scale of the crotches' and the thumb's shares.
const HEIGHT: [[f64; 4]; 2] = [[18.00, 19.41, 18.02, 14.54], [16.51, 17.79, 16.46, 13.21]];
/// PIP and DIP breadths.
const PIP_BREADTH: [[f64; 4]; 2] = [[2.30, 2.25, 2.14, 1.92], [1.99, 1.93, 1.84, 1.65]];
const DIP_BREADTH: [[f64; 4]; 2] = [[2.01, 1.98, 1.85, 1.74], [1.73, 1.71, 1.58, 1.47]];
/// The PIP and DIP breadths' SDs (B10 section 2.1, as A9 dimensions 13, 15, 25, 27, 37, 39, 49 and
/// 51 type them): the breadths' human ranges (section 12, "The fingers' thickness, derived", part 5).
const PIP_BREADTH_SD: [[f64; 4]; 2] = [[0.16, 0.16, 0.15, 0.13], [0.13, 0.13, 0.12, 0.11]];
const DIP_BREADTH_SD: [[f64; 4]; 2] = [[0.15, 0.14, 0.14, 0.13], [0.12, 0.11, 0.11, 0.11]];
/// The PIP and DIP circumferences (A9 section 1, dimensions 14, 16, 26, 28, 38, 40, 50 and 52), cm,
/// [men, women], digits index, middle, ring, little: each typed again from A9's table.
const PIP_GIRTH: [[f64; 4]; 2] = [[6.84, 6.96, 6.49, 5.78], [6.12, 6.13, 5.74, 5.06]];
const DIP_GIRTH: [[f64; 4]; 2] = [[5.74, 5.78, 5.38, 4.92], [5.08, 5.09, 4.68, 4.25]];
/// The thumb's IP circumference (A9 dimension 5), cm, [men, women].
const THUMB_IP_GIRTH: [f64; 2] = [7.23, 6.30];
/// The PIP and DIP depths at Greiner's means (A9 section 1, [`A9_GREINER`]: the ellipse of each
/// joint's printed breadth and circumference), metres, [men, women], digits index, middle, ring,
/// little, each [PIP, DIP]: `2 other_half(B/2, C)` with `B` and `C` in metres, printed to 17
/// significant digits. FABRICA section 12, "The fingers' thickness, derived", part 1, "One scale":
/// "`P(σa, σb)` = σ `P(a, b)`, so with breadth and girth both scaled by `σ` (section 6; A9's join
/// note), the person's depth is `σ` times the depth of Greiner's means". So a person's depth is
/// `breadth_scale` times this table's, and [`Hand::of`] calls no solver; the test
/// `the_mean_depths_are_other_halfs` holds every entry to [`super::other_half`] at the means.
#[allow(clippy::excessive_precision, reason = "printed to 17 significant digits as the solver gave them, not the shortest form that reads back to the same bits")]
const MEAN_DEPTH: [[[f64; 2]; 4]; 2] = [
    [
        [2.0509136243839765e-2, 1.6345201184661547e-2],
        [2.1806019741726575e-2, 1.6940983799218365e-2],
        [1.9903059834192806e-2, 1.5692489867565895e-2],
        [1.7578755086742094e-2, 1.3818913253732957e-2],
    ],
    [
        [1.9056565715096681e-2, 1.4999302255337790e-2],
        [1.9723643265817326e-2, 1.5278319154404666e-2],
        [1.8141518771451936e-2, 1.3965534632802885e-2],
        [1.5708093436196155e-2, 1.2303126467096796e-2],
    ],
];
/// The thumb's IP depth at Greiner's means (A9 dimensions 4 and 5, [`A9_GREINER`]), metres, [men,
/// women]: as [`MEAN_DEPTH`].
const THUMB_IP_MEAN_DEPTH: [f64; 2] = [2.2006002162001298e-2, 1.9499495679929615e-2];
/// Crotch heights 2 to 4 (index–middle, middle–ring, ring–little).
const CROTCH: [[f64; 3]; 2] = [[11.04, 10.99, 9.66], [10.05, 10.03, 8.79]];
/// The middle finger's tip to wrist crease (dimension 24): the hand link's scale.
const TIP_TO_WRIST: [f64; 2] = [19.45, 17.84];
/// Measured hand breadth (dimension 63): the breadths' scale.
const HAND_BREADTH: [f64; 2] = [9.04, 7.95];

// The thumb's rows (A9 dimensions 2 to 9 and 69, as section 12, "The thumb, placed", part 1 reads
// them), cm, [men, women]: each a (mean, SD) pair.
/// Dimension 2: the thumb's height, its tip above the wrist-crease baseline.
const THUMB_HEIGHT: [(f64, f64); 2] = [(10.03, 0.74), (9.26, 0.73)];
/// Dimension 3: the thumb's tip to wrist crease, along the digit's axis (the chain `c`).
const THUMB_TIP_TO_WRIST: [(f64, f64); 2] = [(13.79, 0.87), (12.57, 0.87)];
/// Dimension 4: the IP breadth.
const THUMB_IP_BREADTH: [(f64, f64); 2] = [(2.40, 0.13), (2.06, 0.13)];
/// Dimension 6: the link, the tip to landmark 41.
const THUMB_LINK: [(f64, f64); 2] = [(12.34, 0.72), (11.05, 0.69)];
/// Dimensions 7 to 9: the metacarpal, proximal and distal links, used only as spacings along the
/// thumb's axis (flag (b)): the baseline to 40, 40 to 15 (the IP), 15 to the tip.
const THUMB_METACARPAL: [(f64, f64); 2] = [(8.23, 0.71), (7.57, 0.70)];
const THUMB_PROXIMAL: [(f64, f64); 2] = [(2.11, 0.30), (1.92, 0.29)];
const THUMB_DISTAL: [(f64, f64); 2] = [(3.45, 0.26), (3.08, 0.24)];
/// Dimension 69: crotch 1 (thumb to index), its height above the baseline.
#[allow(clippy::approx_constant, reason = "6.28 cm is Greiner's measured crotch 1 for women, not an approximation of tau")]
const CROTCH_1: [(f64, f64); 2] = [(6.91, 0.47), (6.28, 0.46)];
/// The number on the thumb's `cmc` and `mcp` naming the surface landmark of Greiner 1991 (his
/// numbering) the node stands in for: the node is placed at that landmark, not at the joint's
/// centre (section 12, "The thumb, placed", part 4).
pub const GREINER_LANDMARK: &str = "greiner_landmark";
/// The landmarks the thumb's `cmc` and `mcp` stand in for (Greiner's numbering).
const LANDMARK_CMC: f64 = 41.0;
const LANDMARK_MCP: f64 = 40.0;
/// Half the last printed digit of Greiner's values (printed to 0.01 cm): the rounding rule.
const HALF_DIGIT: f64 = 0.005;
/// The human range's sample, by sex (Greiner's ANSUR rows; the text names no id).
const GREINER_RANGE_SAMPLE: [&str; 2] = ["greiner-1991-men", "greiner-1991-women"];

/// A human range of Greiner's sample on a share (section 12, "The thumb, placed", part 9, by
/// section 11's rounding rule): the numerator's mean ± 3 SD over the denominator's mean, every
/// printed value (the SD included) widened by half its last digit `h`, so the share's least is
/// `(mean − h − 3 (SD + h)) / (over + h)` and its most `(mean + h + 3 (SD + h)) / (over − h)`:
/// [`super::facies::human_ratio`]'s arithmetic.
fn share_range((mean, sd): (f64, f64), over: f64) -> (f64, f64) {
    super::facies::human_ratio(mean, sd, over, HALF_DIGIT)
}

/// Each finger turned out from the middle, degrees (section 6, the engine's own), index first.
const TURN: [f64; 4] = [6.0, 0.0, -6.0, -6.0];
/// Relaxed neutral rest-hand volar/palmar opposition tilt of the thumb out of the palm plane
/// (degrees, strictly within the anatomical 32–38° rest window; M6 Part 11b).
pub const REST_THUMB_VOLAR_TILT_DEG: f64 = 33.0;
/// Relaxed neutral rest-hand pronation of the thumb cross-section toward the opposing index and
/// middle fingers (degrees, strictly within the anatomical 25–30° pronation window; M6 Part 11b).
pub const REST_THUMB_PRONATION_DEG: f64 = 28.0;
/// Gentle relaxed rest-hand flexion cascade (degrees, index -> little, 8–16°) used when
/// sculpting neutral base hands in [`super::forma`].
pub const REST_FINGER_CASCADE_DEG: [f64; 4] = [8.0, 10.0, 12.0, 14.0];
/// Vertex count of each anatomical digit cross-section ring (`extrude_octa_digit` in [`super::forma`]).
///
/// Ordered CCW in `(u, v)` where `-v` is palmar/volar, `+v` is dorsal, `-u` is radial, `+u` is ulnar:
/// - indices `0, 1, 2, 3`: broad flattened fleshy volar pad (`1–2` plateau + `0, 3` pad shoulders),
/// - edges `3->4` and `7->0`: flat medial/lateral interdigital flank walls,
/// - indices `4, 5, 6, 7`: arched dorsal bone/extensor-tendon dome (or recessed dorsal nail bed).
pub const DIGIT_RING_VERTS: usize = 8;

/// Anatomical cross-section profile along an 8-sided sculpted digit loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DigitRingKind {
    /// Interdigital web / muscular CMC base collar transitioning out of the palm.
    WebCollar,
    /// Mid-phalanx shaft: broad flattened fleshy palmar pad, crisp flat flanks, arched dorsal tendon dome.
    Shaft,
    /// Tight joint-crease bracket ring proximal to PIP/IP: subtle volar fold tuck with intact dorsal dome.
    JointCrease,
    /// Knuckle apex (MCP/PIP/DIP/IP): full Greiner condyle breadth + crisp arched dorsal bony crest.
    Knuckle,
    /// Distal nail-fold bed: plump volar pulp + recessed flattened dorsal bed seating the curved nail plate.
    NailFold,
    /// Distal fingertip dome: flanks sit slightly proximal while central pad projects to fingertip apex.
    Fingertip,
}

/// Returns the 8 normalized `(u, v)` cross-section ring coordinates for `kind` (`-v` palmar, `+v` dorsal).
///
/// Every profile keeps corner radii near unit magnitude (`rho ≈ 0.98..1.03`) so the 4-fold
/// boxiness harmonic `h4` stays near zero (`< 0.015`, true rounded 8-gon cross-section) while
/// preserving a broad flattened fleshy palmar plateau (`0-1-2-3`), crisp lateral interdigital
/// flanks (`3-4`, `7-0`), and an arched dorsal bone/extensor-tendon dome (`4-5-6-7`).
pub const fn digit_ring_profile(kind: DigitRingKind) -> [[f64; 2]; DIGIT_RING_VERTS] {
    match kind {
        DigitRingKind::WebCollar => [
            [-0.93, -0.44],
            [-0.42, -0.92],
            [0.42, -0.92],
            [0.93, -0.44],
            [0.90, 0.42],
            [0.36, 0.96],
            [-0.36, 0.96],
            [-0.90, 0.42],
        ],
        DigitRingKind::Shaft => [
            [-0.94, -0.46],
            [-0.44, -0.93],
            [0.44, -0.93],
            [0.94, -0.46],
            [0.88, 0.42],
            [0.34, 0.97],
            [-0.34, 0.97],
            [-0.88, 0.42],
        ],
        DigitRingKind::JointCrease => [
            [-0.94, -0.42],
            [-0.42, -0.84],
            [0.42, -0.84],
            [0.94, -0.42],
            [0.90, 0.44],
            [0.32, 1.00],
            [-0.32, 1.00],
            [-0.90, 0.44],
        ],
        DigitRingKind::Knuckle => [
            [-0.98, -0.44],
            [-0.44, -0.90],
            [0.44, -0.90],
            [0.98, -0.44],
            [0.92, 0.42],
            [0.28, 1.035],
            [-0.28, 1.035],
            [-0.92, 0.42],
        ],
        DigitRingKind::NailFold => [
            [-0.94, -0.46],
            [-0.46, -0.98],
            [0.46, -0.98],
            [0.94, -0.46],
            [0.86, 0.40],
            [0.44, 0.80],
            [-0.44, 0.80],
            [-0.86, 0.40],
        ],
        DigitRingKind::Fingertip => [
            [-0.86, -0.42],
            [-0.36, -0.80],
            [0.36, -0.80],
            [0.86, -0.42],
            [0.78, 0.34],
            [0.30, 0.62],
            [-0.30, 0.62],
            [-0.78, 0.34],
        ],
    }
}

/// Axial projection share along the distal tip axis for each of the 8 vertices of
/// [`DigitRingKind::Fingertip`]: lateral flanks (`0, 3, 4, 7`) stay at the distal pad base while
/// the central volar/dorsal apex (`1, 2, 5, 6`) projects forward to form a smooth rounded fingertip dome.
pub const DIGIT_TIP_AXIAL_PROJ: [f64; DIGIT_RING_VERTS] = [0.0, 1.0, 1.0, 0.0, 0.0, 0.92, 0.92, 0.0];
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
            Refused::Relation { digit, relation, left, right } => {
                let whose = if *digit == THUMB { "thumb's".to_owned() } else { format!("{digit} finger's") };
                write!(f, "the {whose} relation '{relation}' fails: {left} against {right}")
            }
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
    /// The fingers' factor taken as `L` / (`s` × the middle's link sum), the knuckle left out
    /// (1.7746; 1.7787): the index's tip past the hand's length.
    factor_from_wrist: bool,
    /// The first construction: each tip at `L` times its height share, the chain that height less
    /// the MCP's distance (a height of a pose used as a length).
    length_from_height: bool,
    /// The knuckles spread over twice the hand's breadth.
    spread_wide: bool,
    /// The breadths not scaled by `hand_breadth`.
    breadth_unscaled: bool,
    /// The little finger's MCP put behind the wrist (its distance from the wrist negated).
    mcp_behind_wrist: bool,
    /// The little finger's MCP put a whole hand's breadth off the axis, away from the thumb.
    little_out: bool,
    /// One fault seeded in the thumb's numbers.
    thumb: Option<ThumbFault>,
    /// One fault seeded in a joint's circumference.
    girth: Option<GirthFault>,
}

/// The seeded faults of the joints' circumferences (tests only), each meant to break one relation
/// of section 12, "The fingers' thickness, derived", part 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code, reason = "seeded faults: constructed by the tests only"))]
enum GirthFault {
    /// The index's PIP circumference typed as its breadth: no ellipse has it.
    IndexPipAsBreadth,
    /// The thumb's IP circumference typed as its breadth.
    ThumbAsBreadth,
    /// The little's DIP circumference read in millimetres as centimetres (ten times): deeper than
    /// twice the breadth.
    LittleDipTenfold,
    /// The middle's DIP circumference 2.2 times its breadth: an ellipse exists, shallower than half
    /// the breadth.
    MiddleDipShallow,
    /// The ring's DIP circumference typed as its PIP's: the DIP deeper than the PIP.
    RingDipOfPip,
}

/// The seeded faults of the thumb (tests only), each meant to break one relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code, reason = "seeded faults: constructed by the tests only"))]
enum ThumbFault {
    /// The proximal spacing negated.
    SpacingNegative,
    /// The thumb's height (dimension 2) typed as the middle's (dimension 23), so cos θ > 1.
    HeightOfTheMiddle,
    /// θ taken as the index's turn.
    AlongTheIndex,
    /// The metacarpal segment as dimension 7 whole, not less 41's place.
    MetacarpalWhole,
    /// cos θ as Greiner's own ratio (2 over 3), not the frame's.
    GreinersRatio,
    /// The index's PIP lowered below the thumb's tip: its proximal segment a tenth of its share,
    /// its distal taking the rest, so the chain, its sum, its proportion and its tip stand and no
    /// finger's relation reads the change.
    IndexPipLow,
    /// Crotch 1 read as crotch 2 (dimension 69 as the index–middle crotch): web 1 above the
    /// thumb's `ip`.
    CrotchOfTheIndex,
    /// Crotch 1 read at 0.8 of its printed height: web 1 below the thumb's `mcp`.
    CrotchLow,
    /// The index's MCP put at 0.6 of its distance from the wrist: below web 1.
    IndexMcpLow,
    /// The thumb's axis put a whole hand's breadth toward the thumb.
    Out,
    /// The thumb and web 1 left out of the plan (the plan before the thumb was placed).
    Omitted,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { printed_distal: false, medial_negative: false, unsplit: false, factor_from_wrist: false, length_from_height: false, spread_wide: false, breadth_unscaled: false, mcp_behind_wrist: false, little_out: false, thumb: None, girth: None }) };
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
    /// The tip's height above the wrist: `from_wrist` + `length` cos `turn` (derived).
    pub tip_from_wrist: f64,
    /// MCP to tip: `factor` × `scale` × the digit's link sum.
    pub length: f64,
    /// The proximal, medial and distal segments, summing to `length`.
    pub segments: [f64; 3],
    /// The PIP and DIP breadths.
    pub breadths: [f64; 2],
    /// The PIP and DIP circumferences: Greiner's scaled as the breadths are.
    pub girths: [f64; 2],
    /// The PIP and DIP depths: the ellipse's of each joint's breadth and girth ([`depth_of`]).
    pub depths: [f64; 2],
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
    /// `c`, the four fingers' one factor: (`link` − `knuckle`) / (`scale` × the middle's link sum),
    /// 0.960513; 0.963051 on the median man; woman (section 6, "Lengths"; the engine's own: it
    /// carries the frame's knuckle).
    pub factor: f64,
    /// Index, middle, ring, little.
    pub fingers: [Finger; 4],
    /// Webs 2 to 4: the height above the wrist and the offset toward the thumb.
    pub webs: [[f64; 2]; 3],
    /// The thumb (section 12, "The thumb, placed").
    pub thumb: Thumb,
    /// Web 1: its height above the wrist (crotch 1's) and its offset toward the thumb, where the
    /// thumb's ulnar border meets the index's radial border.
    pub web1: [f64; 2],
}

/// The thumb's numbers (metres, `turn` in degrees; section 12, "The thumb, placed"): a straight
/// chain along one axis from the wrist line, turned from the hand's axis by `turn` toward the
/// thumb's side. Heights are along the hand bone from the wrist; across is toward the thumb from
/// the hand bone's axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Thumb {
    /// θ: degrees from the hand's axis (the frame's convention, part 2), and its cosine and sine.
    pub turn: f64,
    pub cos: f64,
    pub sin: f64,
    /// Landmark 41's place along the thumb's axis from the wrist line (derived, on 41 lying on the
    /// axis), its height (`along` cos θ) and its offset across.
    pub along: f64,
    pub from_wrist: f64,
    pub across: f64,
    /// Where the thumb's axis crosses the wrist line, across (`x0`: the engine's own rule).
    pub axis_at_wrist: f64,
    /// The tip's height: the hand link times dimension 2 over the middle's height (filed share).
    pub tip_from_wrist: f64,
    /// 41 to the tip: the scale times dimension 6.
    pub link: f64,
    /// The metacarpal (41 to 40), proximal (40 to the IP) and distal (the IP to the tip) segments,
    /// the scale times Greiner's spacings.
    pub segments: [f64; 3],
    /// The IP breadth: `hand_breadth`'s scale times dimension 4.
    pub breadth: f64,
    /// The IP circumference: the same scale times dimension 5.
    pub girth: f64,
    /// The IP depth: the ellipse's of that breadth and girth ([`depth_of`]).
    pub depth: f64,
}

impl Thumb {
    /// The thumb's numbers by part 2 and 3's construction, from the person's hand link, scales and
    /// index finger (its MCP's across and height, PIP breadth and turn: web 1 closes against it).
    /// Returns the thumb and web 1 (height, across). Unchecked but for its IP's depth (its two
    /// relations come before [`depth_of`]): [`Hand::check`] holds the others.
    fn of(row: usize, link: f64, breadth: f64, scale: f64, breadth_scale: f64, index: &Finger, fault: Option<ThumbFault>) -> Result<(Thumb, [f64; 2]), Refused> {
        let cm = |v: f64| v / 100.0;
        let height = match fault {
            Some(ThumbFault::HeightOfTheMiddle) => HEIGHT[row][1],
            _ => THUMB_HEIGHT[row].0,
        };
        let chain = THUMB_TIP_TO_WRIST[row].0;
        // The tip at its measured share of the hand link (dimension 2 over 23).
        let tip_from_wrist = link * height / HEIGHT[row][1];
        // cos θ = (2 over 23) over (3 over 24): both shares of the hand link, the frame's reading.
        let cos = if fault == Some(ThumbFault::GreinersRatio) { height / chain } else { height * TIP_TO_WRIST[row] / (HEIGHT[row][1] * chain) };
        let (sin, cos, turn) = if fault == Some(ThumbFault::AlongTheIndex) {
            let (sin, cos) = dmath::sin_cos_deg(index.turn);
            (sin, cos, index.turn)
        } else {
            ((1.0 - cos * cos).sqrt(), cos, dmath::acos_f64(cos) * 180.0 / dmath::PI)
        };
        // Landmark 41 on the axis: dimension 3 less dimension 6 from the wrist line.
        let base = chain - THUMB_LINK[row].0;
        let along = scale * cm(base);
        let metacarpal = if fault == Some(ThumbFault::MetacarpalWhole) { THUMB_METACARPAL[row].0 } else { THUMB_METACARPAL[row].0 - base };
        let proximal = if fault == Some(ThumbFault::SpacingNegative) { -THUMB_PROXIMAL[row].0 } else { THUMB_PROXIMAL[row].0 };
        let segments = [metacarpal, proximal, THUMB_DISTAL[row].0].map(|l| scale * cm(l));
        let ip_breadth = breadth_scale * cm(THUMB_IP_BREADTH[row].0);
        // The IP's circumference on the breadths' scale, and the depth of their ellipse (section
        // 12, "The fingers' thickness, derived": `breadth_scale` times the depth at Greiner's
        // means, part 1's "One scale").
        let ip_girth = if faults().girth == Some(GirthFault::ThumbAsBreadth) { ip_breadth } else { breadth_scale * cm(THUMB_IP_GIRTH[row]) };
        let ip_depth = scaled_depth(THUMB, ip_breadth, ip_girth, depth_guard(), breadth_scale, THUMB_IP_MEAN_DEPTH[row])?;
        // Web 1 closes at crotch 1's height: the thumb's ulnar border (half its IP breadth off its
        // axis) meets the index's radial border (half its PIP breadth off its axis).
        let crotch = match fault {
            Some(ThumbFault::CrotchOfTheIndex) => CROTCH[row][0],
            Some(ThumbFault::CrotchLow) => 0.8 * CROTCH_1[row].0,
            _ => CROTCH_1[row].0,
        };
        let h1 = link * crotch / HEIGHT[row][1];
        let (sin_ii, cos_ii) = dmath::sin_cos_deg(index.turn);
        let x_ii = index.across + (h1 - index.from_wrist) * sin_ii / cos_ii;
        let web = x_ii + (index.breadths[0] / 2.0) / cos_ii;
        let mut x0 = web + (ip_breadth / 2.0) / cos - h1 * sin / cos;
        if fault == Some(ThumbFault::Out) {
            x0 += breadth;
        }
        let thumb = Thumb { turn, cos, sin, along, from_wrist: along * cos, across: x0 + along * sin, axis_at_wrist: x0, tip_from_wrist, link: scale * cm(THUMB_LINK[row].0), segments, breadth: ip_breadth, girth: ip_girth, depth: ip_depth };
        Ok((thumb, [h1, web]))
    }

    /// The height above the wrist and the offset across of a point `l` along the thumb's axis
    /// from the wrist line.
    pub fn at(&self, l: f64) -> [f64; 2] {
        [l * self.cos, self.axis_at_wrist + l * self.sin]
    }
}

/// The relation that an ellipse of the breadth and girth exists (`C` > 2`B`; section 12, "The
/// fingers' thickness, derived", part 1).
pub const GIRTH_EXISTS: &str = "girth more than twice the breadth";
/// The engine's own guard against a mistyped row or unit, not a statement about people (part 5):
/// 0.5 <= `D`/`B` <= 2, checked on the girth before [`super::other_half`] is called.
pub const DEPTH_GUARD: &str = "depth between half and twice the breadth (the engine's own guard)";
/// The DIP's depth below the PIP's, strictly (part 5).
pub const DIP_NOT_DEEPER: &str = "DIP no deeper than PIP";

/// The guard's two ends as shares of the breadth: the perimeters, by [`super::perimeter`], of the
/// ellipses of breadth 1 and depth a half and 2 (2.422112 and 4.844224, part 5).
pub fn depth_guard() -> [f64; 2] {
    [super::perimeter(0.5, 0.25, 2.0), super::perimeter(0.5, 1.0, 2.0)]
}

/// The full depth of the ellipse whose full breadth is `breadth` and perimeter `girth` (metres;
/// section 12, "The fingers' thickness, derived", part 1), by [`super::other_half`]. The existence
/// relation and the guard (`guard`: [`depth_guard`]) are checked first and refused by name as
/// `digit`'s: `other_half` returns a value pinned at its bracket's end, with no error, for an input
/// outside it. A depth greater than the breadth is returned as it is (no clamp, no swap). What
/// `MEAN_DEPTH` is held to; [`Hand::of`] reads that table (by `scaled_depth`) and calls no solver.
pub fn depth_of(digit: &'static str, breadth: f64, girth: f64, guard: [f64; 2]) -> Result<f64, Refused> {
    depth_relations(digit, breadth, girth, guard)?;
    Ok(2.0 * super::other_half(breadth / 2.0, girth))
}

/// A person's depth by "One scale" (section 12, "The fingers' thickness, derived", part 1): `sigma`
/// times `at_means`, the depth at Greiner's means ([`MEAN_DEPTH`]), with no solver. The existence
/// relation and the guard are checked first on the person's `breadth` and `girth`, as [`depth_of`]
/// checks them, and refused by name as `digit`'s: a mistyped row is still refused.
fn scaled_depth(digit: &'static str, breadth: f64, girth: f64, guard: [f64; 2], sigma: f64, at_means: f64) -> Result<f64, Refused> {
    depth_relations(digit, breadth, girth, guard)?;
    Ok(sigma * at_means)
}

/// The existence relation (`C` > 2`B`; false on a NaN) and the engine's guard (`guard`:
/// [`depth_guard`]), each refused by name as `digit`'s, with the girth and the bound its two sides.
fn depth_relations(digit: &'static str, breadth: f64, girth: f64, guard: [f64; 2]) -> Result<(), Refused> {
    let fail = |relation: &'static str, left: f64, right: f64| Err(Refused::Relation { digit, relation, left, right });
    if !above(girth, 2.0 * breadth) {
        return fail(GIRTH_EXISTS, girth, 2.0 * breadth);
    }
    let (least, most) = (guard[0] * breadth, guard[1] * breadth);
    if !at_most(least, girth) {
        return fail(DEPTH_GUARD, girth, least);
    }
    if !at_most(girth, most) {
        return fail(DEPTH_GUARD, girth, most);
    }
    Ok(())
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

/// A digit's link sum, proximal + medial + distal, cm: `S_d`, its distal read through [`distal`]
/// (so the index's is its derived distal, never a printed row it lacks).
fn link_sum(row: usize, d: usize) -> f64 {
    PROXIMAL[row][d] + MEDIAL[row][d] + distal(row, d)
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
        // The four fingers' one factor (section 6, "Lengths"): the middle's chain from the frame's
        // knuckle to the hand link's end over its scaled link sum.
        let factor = if fault.factor_from_wrist { link } else { link - knuckle } / (scale * cm(link_sum(row, 1)));
        let guard = depth_guard();
        let finger = |d: usize| -> Result<Finger, Refused> {
            let mut from_wrist = knuckle - scale * cm(METACARPAL[row][1] - METACARPAL[row][d]);
            if fault.mcp_behind_wrist && d == 3 {
                from_wrist = -from_wrist;
            }
            if fault.thumb == Some(ThumbFault::IndexMcpLow) && d == 0 {
                from_wrist *= 0.6;
            }
            let links = [PROXIMAL[row][d], MEDIAL[row][d], distal(row, d)];
            let sum: f64 = links.iter().sum();
            // The chain is Greiner's link sum times `s` and `c`; the tip the MCP plus the chain
            // along the finger's axis (Greiner's height share is a comparison only).
            let length = if fault.length_from_height { link * HEIGHT[row][d] / HEIGHT[row][1] - from_wrist } else { factor * scale * cm(sum) };
            let (_, cos) = dmath::sin_cos_deg(TURN[d]);
            let tip_from_wrist = from_wrist + length * cos;
            let mut segments = if fault.unsplit { links.map(cm) } else { links.map(|l| length * l / sum) };
            if fault.medial_negative && d == 2 {
                segments[1] = -segments[1];
            }
            if fault.thumb == Some(ThumbFault::IndexPipLow) && d == 0 {
                let moved = 0.9 * segments[0];
                segments = [segments[0] - moved, segments[1], segments[2] + moved];
            }
            let across = if fault.little_out && d == 3 { -breadth } else { first + (last - first) * d as f64 / 3.0 };
            let breadths = [pip(d), breadth_scale * cm(DIP_BREADTH[row][d])];
            // The circumferences on the breadths' scale (section 12, "The fingers' thickness,
            // derived", part 1: one scale), and the depth of each joint's ellipse: `breadth_scale`
            // times the depth at Greiner's means ("One scale"), no solver.
            let mut girths = [PIP_GIRTH[row][d], DIP_GIRTH[row][d]].map(|c| breadth_scale * cm(c));
            match (fault.girth, d) {
                (Some(GirthFault::IndexPipAsBreadth), 0) => girths[0] = breadths[0],
                (Some(GirthFault::MiddleDipShallow), 1) => girths[1] = 2.2 * breadths[1],
                (Some(GirthFault::RingDipOfPip), 2) => girths[1] = girths[0],
                (Some(GirthFault::LittleDipTenfold), 3) => girths[1] *= 10.0,
                _ => {}
            }
            let at = |k: usize| scaled_depth(DIGITS[d], breadths[k], girths[k], guard, breadth_scale, MEAN_DEPTH[row][d][k]);
            let mut depths = [at(0)?, at(1)?];
            // The seeded ring DIP has the PIP's girth, inside the guard: its depth is that girth's
            // ellipse's (the table holds the typed rows only), so the DIP comes out deeper.
            if (fault.girth, d) == (Some(GirthFault::RingDipOfPip), 2) {
                depths[1] = depth_of(DIGITS[d], breadths[1], girths[1], guard)?;
            }
            Ok(Finger { from_wrist, tip_from_wrist, length, segments, breadths, girths, depths, across, turn: TURN[d] })
        };
        let fingers = [finger(0)?, finger(1)?, finger(2)?, finger(3)?];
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
        let (thumb, web1) = Thumb::of(row, link, breadth, scale, breadth_scale, &fingers[0], fault.thumb)?;
        let hand = Hand { row, link, length, breadth, knuckle, scale, breadth_scale, factor, fingers, webs, thumb, web1 };
        hand.check()?;
        Ok(hand)
    }

    /// The validity relations (section 3: a finger's links positive and its tip beyond its last
    /// joint; the item's: the segments sum to the chain, the chains in Greiner's proportions, each
    /// tip within the hand's length, each knuckle within its breadth; section 12's thickness: the
    /// DIP no deeper than the PIP, the joints' other two relations held before their depths are
    /// computed, by [`depth_of`]). A violation is refused naming the digit and the relation, never
    /// clamped.
    pub fn check(&self) -> Result<(), Refused> {
        let (middle, s_middle) = (self.fingers[1].length, link_sum(self.row, 1));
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
            // A construction check, as the sum is (section 6, "In code"): each chain over the
            // middle's is Greiner's link sums' ratio, each read through `distal()`.
            let s_d = link_sum(self.row, d);
            if !at_most((f.length * s_middle - middle * s_d).abs(), 1.0e-12 * middle * s_middle) {
                return fail("chains in Greiner's proportions", f.length * s_middle, middle * s_d);
            }
            let (_, cos) = dmath::sin_cos_deg(f.turn);
            let tip = f.from_wrist + f.length * cos;
            if !at_most(tip, self.length) {
                return fail("tip within the hand's length (hand_length)", tip, self.length);
            }
            if !above(self.breadth / 2.0, f.across.abs()) {
                return fail("knuckle within the hand's breadth (hand_breadth / 2)", f.across.abs(), self.breadth / 2.0);
            }
            // Section 12, "The fingers' thickness, derived", part 5: the DIP strictly shallower.
            if !above(f.depths[0], f.depths[1]) {
                return fail(DIP_NOT_DEEPER, f.depths[1], f.depths[0]);
            }
        }
        self.check_thumb()
    }

    /// The thumb's relations (section 12, "The thumb, placed", part 8), each refused by name as
    /// the thumb's, never clamped.
    fn check_thumb(&self) -> Result<(), Refused> {
        let (t, index) = (&self.thumb, &self.fingers[0]);
        let fail = |relation: &'static str, left: f64, right: f64| Err(Refused::Relation { digit: THUMB, relation, left, right });
        if let Some(&s) = std::iter::once(&t.along).chain(&t.segments).find(|s| !above(**s, 0.0)) {
            return fail("links positive", s, 0.0);
        }
        if !above(1.0, t.cos) {
            return fail("the chain reaches the tip's height", t.cos, 1.0);
        }
        if !above(t.turn, index.turn) {
            return fail("the thumb clear of the index above web 1", t.turn, index.turn);
        }
        let sum: f64 = t.segments.iter().sum();
        if !at_most((sum - t.link).abs(), 1.0e-12 * t.link) {
            return fail("segments sum to the link", sum, t.link);
        }
        let [tip, _] = t.at(t.along + sum);
        if !at_most((tip - t.tip_from_wrist).abs(), 1.0e-12 * self.link) {
            return fail("the tip at its measured height", tip, t.tip_from_wrist);
        }
        let (_, cos_ii) = dmath::sin_cos_deg(index.turn);
        let index_pip = index.from_wrist + index.segments[0] * cos_ii;
        if !above(index_pip, tip) {
            return fail("the thumb's tip below the index's PIP", tip, index_pip);
        }
        let web = "web 1 between the thumb's mcp and ip, and below the index's MCP";
        let [mcp, _] = t.at(t.along + t.segments[0]);
        let [ip, _] = t.at(t.along + t.segments[0] + t.segments[1]);
        let h1 = self.web1[0];
        if !above(h1, mcp) {
            return fail(web, mcp, h1);
        }
        if !above(ip, h1) {
            return fail(web, h1, ip);
        }
        if !above(index.from_wrist, h1) {
            return fail(web, h1, index.from_wrist);
        }
        if !above(self.breadth / 2.0, t.across.abs()) {
            return fail("the thumb's base within the hand's breadth", t.across.abs(), self.breadth / 2.0);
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
        let a9 = |name: &str, value: f64| Number::new(name, value, m, Source::Filed(A9_GREINER.to_owned())).with_sample(greiner_sample(row));
        let unresolved = || SourceRange::Unresolved { item: GIRTH_UNRESOLVED.to_owned() };
        let cm = |v: f64| v / 100.0;
        let kb = self.knuckle;
        // A step of `l` along a finger turned by `turn` degrees, as a point's `t` and offset.
        let step = |l: f64, turn: f64| {
            let (sin, cos) = dmath::sin_cos_deg(turn);
            (l * cos / kb, [l * sin, 0.0])
        };
        let back = [0.0, 0.0, -1.0];
        let point = |name: &str, kind: Kind, (t, offset): (f64, [f64; 2]), direction: [f64; 3], numbers: Vec<Number>| Point { name: name.to_owned(), kind, t, offset, direction, numbers };
        let omitted = faults().thumb == Some(ThumbFault::Omitted);
        let fingers = self.fingers.iter().enumerate().map(|(d, f)| {
                let (sin, cos) = dmath::sin_cos_deg(f.turn);
                let along = [cos, sin, 0.0];
                // The tip's place is the engine's own (it depends on the 6 degree pose); Greiner's
                // height share times L beside it, compared only.
                let height = Compared {
                    source: B10_GREINER.to_owned(),
                    sample: greiner_sample(row),
                    reads: self.link * HEIGHT[row][d] / HEIGHT[row][1],
                    unit: m,
                    note: "Greiner's tip height over the middle's, times L: a height in his spread hand, not a length".into(),
                };
                // `length` and the segments stay filed: each is Greiner's link sum (or link) times
                // the two factors shown beside it, `scale` (s, on the chain) and `chain_factor`
                // (c, here), so the printed value is recovered as the number over s × c.
                let mcp = vec![
                    if d == 1 { corpus("from_wrist", f.from_wrist, m, "hand") } else { filed("from_wrist", f.from_wrist) },
                    filed("metacarpal_filed", cm(METACARPAL[row][d])),
                    own("chain_factor", self.factor, r),
                    own("tip_from_wrist", f.tip_from_wrist, m).with_compared(height),
                    filed("height_filed", cm(HEIGHT[row][d])),
                    filed("length", f.length),
                    own("across", f.across, m),
                    own("turn", f.turn, deg).with_range(SourceRange::Unresolved { item: POSE_UNRESOLVED.to_owned() }),
                ];
                let segment = |k: usize, name: &str, printed: f64| vec![filed(name, f.segments[k]), filed(&format!("{name}_filed"), cm(printed))];
                // A joint's thickness (section 12, "The fingers' thickness, derived", part 5): the
                // breadth with its human range on its share of `hand_breadth`, and the girth and
                // depth filed under A9, unresolved until request 6.
                let thickness = |k: usize, breadth: (f64, f64), girth: f64| {
                    let range = self.human(share_range(breadth, HAND_BREADTH[row]), self.breadth);
                    vec![
                        filed("breadth", f.breadths[k]).with_range(range),
                        filed("breadth_filed", cm(breadth.0)),
                        a9("girth", f.girths[k]).with_range(unresolved()),
                        a9("girth_filed", cm(girth)),
                        a9("depth", f.depths[k]).with_range(unresolved()),
                    ]
                };
                let mut pip = segment(0, "proximal", PROXIMAL[row][d]);
                pip.extend(thickness(0, (PIP_BREADTH[row][d], PIP_BREADTH_SD[row][d]), PIP_GIRTH[row][d]));
                let mut dip = segment(1, "medial", MEDIAL[row][d]);
                dip.extend(thickness(1, (DIP_BREADTH[row][d], DIP_BREADTH_SD[row][d]), DIP_GIRTH[row][d]));
                let tip = if d == 0 {
                    vec![filed("distal", f.segments[2]), filed("distal_derived", cm(distal(row, 0))), filed("link_filed", cm(LINK[row][0]))]
                } else {
                    segment(2, "distal", DISTAL[row][d])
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
        });
        let digits = if omitted { fingers.collect() } else { std::iter::once(self.thumb_digit()).chain(fingers).collect() };
        let chain_numbers = vec![
            corpus("link", self.link, m, "hand"),
            corpus("knuckle", self.knuckle, m, "hand"),
            corpus("scale", self.scale, r, "hand"),
            filed("tip_to_wrist_filed", cm(TIP_TO_WRIST[row])),
            // The breadths' and the girths' scale, with no source range, as `scale`.
            corpus("breadth_scale", self.breadth_scale, r, "hand_breadth"),
            filed("hand_breadth_filed", cm(HAND_BREADTH[row])),
        ];
        let chain = Chain { name: "fingers".into(), parent: "hand_l.tail".into(), target: Target::Own, digits, numbers: chain_numbers, numbers_only: true, twinned: true };
        let web = |name: &str, [y, x]: [f64; 2], height: Number, crotch: f64| {
            let numbers = vec![height, filed("crotch_filed", cm(crotch)), own("across", x, m)];
            point(name, Kind::Extreme, ((y - kb) / kb, [x, 0.0]), [-1.0, 0.0, 0.0], numbers)
        };
        // Web 1 at crotch 1's height (its share of the middle's height carries a human range),
        // across where the two borders meet; webs 2 to 4 as before.
        let web1 = web(WEBS[0], self.web1, filed("height", self.web1[0]).with_range(self.human(share_range(CROTCH_1[row], HEIGHT[row][1]), self.link)), CROTCH_1[row].0);
        let others = self.webs.iter().enumerate().map(|(k, &w)| web(WEBS[k + 1], w, filed("height", w[0]), CROTCH[row][k]));
        let webs = if omitted { others.collect() } else { std::iter::once(web1).chain(others).collect() };
        (chain, Feature { name: "web".into(), parent: "hand_l.tail".into(), target: Target::Own, points: webs, numbers: Vec::new(), numbers_only: true, twinned: true })
    }

    /// A human range of Greiner's sample on a share, times the person's own `of` (the hand link
    /// or `hand_breadth`): part 9's rule.
    fn human(&self, (least, most): (f64, f64), of: f64) -> SourceRange {
        let kind = RangeKind::Human { sample: GREINER_RANGE_SAMPLE[self.row].to_owned() };
        SourceRange::Range(Ranged { kind, least: least * of, most: most * of, source: B10_GREINER.to_owned(), sample: greiner_sample(self.row), sum: None })
    }

    /// The thumb's digit (section 12, "The thumb, placed", part 4): `cmc` from the frame's
    /// knuckle at landmark 41's height and across, each joint after it a step along the thumb's
    /// axis, the nail hanging from the tip back 0.4 of the distal.
    fn thumb_digit(&self) -> Digit {
        let (row, t, kb) = (self.row, &self.thumb, self.knuckle);
        let (m, deg) = (Unit::M, Unit::Deg);
        let filed = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(B10_GREINER.to_owned())).with_sample(greiner_sample(row));
        let own = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Engine);
        let a9 = |name: &str, value: f64| Number::new(name, value, m, Source::Filed(A9_GREINER.to_owned())).with_sample(greiner_sample(row));
        let unresolved = || SourceRange::Unresolved { item: GIRTH_UNRESOLVED.to_owned() };
        let cm = |v: f64| v / 100.0;
        let link = |share: (f64, f64)| self.human(share, self.link);
        let tip_to_wrist = TIP_TO_WRIST[row];
        // θ is the frame's convention (part 2) until request 5: the engine's, with no source range;
        // the angle of Greiner's own ratio (dimension 2 over 3, from the baseline's normal) beside
        // it, compared only.
        let greiners_angle = Compared {
            source: B10_GREINER.to_owned(),
            sample: greiner_sample(row),
            reads: dmath::acos_f64(THUMB_HEIGHT[row].0 / THUMB_TIP_TO_WRIST[row].0) * 180.0 / dmath::PI,
            unit: deg,
            note: "acos of dimension 2 over 3, Greiner's own ratio; ours is the frame's reading (part 2)".into(),
        };
        let turn = own("turn", t.turn, deg).with_range(SourceRange::Unresolved { item: THUMB_TURN_UNRESOLVED.to_owned() }).with_compared(greiners_angle);
        let step = |l: f64| (l * t.cos / kb, [l * t.sin, 0.0]);
        let back = [0.0, 0.0, -1.0];
        let point = |name: &str, kind: Kind, (tt, offset): (f64, [f64; 2]), direction: [f64; 3], numbers: Vec<Number>| Point { name: name.to_owned(), kind, t: tt, offset, direction, numbers };
        let cmc = vec![
            own(GREINER_LANDMARK, LANDMARK_CMC, Unit::Count),
            filed("along", t.along, m),
            filed("from_wrist", t.from_wrist, m),
            own("across", t.across, m),
            own("axis_at_wrist", t.axis_at_wrist, m),
            turn,
            filed("tip_from_wrist", t.tip_from_wrist, m).with_range(link(share_range(THUMB_HEIGHT[row], HEIGHT[row][1]))),
            filed("height_filed", cm(THUMB_HEIGHT[row].0), m),
        ];
        let mcp = vec![own(GREINER_LANDMARK, LANDMARK_MCP, Unit::Count), filed("metacarpal", t.segments[0], m), filed("metacarpal_filed", cm(THUMB_METACARPAL[row].0), m)];
        let ip = vec![
            filed("proximal", t.segments[1], m).with_range(link(share_range(THUMB_PROXIMAL[row], tip_to_wrist))),
            filed("proximal_filed", cm(THUMB_PROXIMAL[row].0), m),
            filed("breadth", t.breadth, m).with_range(self.human(share_range(THUMB_IP_BREADTH[row], HAND_BREADTH[row]), self.breadth)),
            filed("breadth_filed", cm(THUMB_IP_BREADTH[row].0), m),
            // Section 12, "The fingers' thickness, derived", part 5: filed under A9, unresolved
            // until request 6.
            a9("girth", t.girth).with_range(unresolved()),
            a9("girth_filed", cm(THUMB_IP_GIRTH[row])),
            a9("depth", t.depth).with_range(unresolved()),
        ];
        // The thumb's `link`, `link_filed` and `tip_to_wrist_filed` ride on its tip, together: on
        // `cmc` the first two would share names with the chain's own `link` (the hand link) and
        // `tip_to_wrist_filed`, which `cmc` carries as the chain's first joint (a node's number
        // names are unique), and `link_filed` beside the hand link would read as its printed value.
        let tip = vec![
            filed("distal", t.segments[2], m).with_range(link(share_range(THUMB_DISTAL[row], tip_to_wrist))),
            filed("distal_filed", cm(THUMB_DISTAL[row].0), m),
            filed("link", t.link, m).with_range(link(share_range(THUMB_LINK[row], tip_to_wrist))),
            filed("link_filed", cm(THUMB_LINK[row].0), m),
            filed("tip_to_wrist_filed", cm(THUMB_TIP_TO_WRIST[row].0), m),
        ];
        let nail = vec![own("at", NAIL_AT, Unit::Ratio), own("width", NAIL_WIDTH * t.breadth, m), own("length", NAIL_LENGTH * t.segments[2], m)];
        Digit {
            name: THUMB.to_owned(),
            joints: vec![
                point(THUMB_JOINTS[0], Kind::Place, ((t.from_wrist - kb) / kb, [t.across, 0.0]), back, cmc),
                point(THUMB_JOINTS[1], Kind::Place, step(t.segments[0]), back, mcp),
                point(THUMB_JOINTS[2], Kind::Place, step(t.segments[1]), back, ip),
                point(THUMB_JOINTS[3], Kind::Extreme, step(t.segments[2]), [t.cos, t.sin, 0.0], tip),
                point(THUMB_JOINTS[4], Kind::Place, step(-(1.0 - NAIL_AT) * t.segments[2]), back, nail),
            ],
        }
    }
}

#[cfg(test)]
mod tests;
