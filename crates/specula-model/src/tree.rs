//! Trees from numbers alone (`generate: tree` in a recipe; docs/design/EXEMPLARIA.md, stage T).
//!
//! A trunk and up to three orders of branches, each order a total count spread over the
//! branches of the order below by their lengths; each branch a tapered tube whose radius
//! follows the **pipe model** (research E1 §2.1: `r^Δ = Σ r_i^Δ`), a twig's foliage carried
//! as pipes; the trunk's diameter at breast height (1.3 m, or a third of the height for a tree
//! under 3.9 m) is the one given, and every other radius follows from it.
//!
//! - **Branching**: a child leaves its parent at the order's `angle` from the parent's axis
//!   (for the first order, from `angle` at the crown's base to `angle_top` at its top), with
//!   the jitter `spread`, around the parent at the order's **divergence** (phyllotaxis: 137.5°
//!   is the golden angle), in whorls of `whorl` where the order has them (a conifer's).
//! - **Tropism**: each segment turns its branch toward the order's `aim` (degrees from straight
//!   up: 90 is level, 180 straight down) by the share `pull`.
//! - **Crown envelope**: a solid of revolution of the crown's radius and depth (`crown`:
//!   ellipsoid, dome, cone, column) above a clear bole. A first-order branch is as long as the
//!   way from the trunk to the envelope along its start (times `length`); a higher order's is
//!   `length` of what its parent has left past it (`L_parent - 0.6 s`, Weber and Penn's rule,
//!   research E1 S1); and every branch is shortened until it lies inside the envelope (with a
//!   tenth to spare).
//! - **The first order, whorl to whorl** ([`TreeSpec::whorls`]): its whorls (or single branches)
//!   share the way from the crown's base to the top evenly, the lowest within a quarter of a
//!   spacing above the base, the bare leader above the highest at most one spacing; the
//!   trunk has a ring half a spacing below its top so the highest leaves below it. The angle
//!   from the trunk and the aim each run from the order's at the crown's base to its `_top` at
//!   the top, so a conifer's low branches droop and its high ones rise. **The crown's shape is
//!   one function**, [`Crown::profile`]: a first-order branch is `length` of the way along it to
//!   the envelope, whose radius at a share `t` of the crown is `crown_radius · profile(t)`; for
//!   a level branch its length is that curve of the height (a cone's `1 - t`).
//! - **Leaves** are cards (docs/design/FOLIAGE.md: a quad of two triangles, cut by a
//!   code-made mask in the part's texture) in **sprays of three crossed square to one another**
//!   ([`CARDS_A_SPRAY`]), the three normals' sum straight up and the spray turned round the
//!   vertical by the seed: a spray seen from any direction presents at least a third of its
//!   cards' area (`|n₁·v| + |n₂·v| + |n₃·v| ≥ 1`), and from any bearing level with it at least
//!   [`SPRAY_LEVEL`], `√2/3` (each normal is `√(2/3)` across, a third of a turn apart), so no
//!   spray vanishes edge-on. The sprays are a total spread over the last order's branches by
//!   length, placed along each by the same divergence (a count not a multiple of three leaves
//!   the last spray short). Their stream is their own, so a tree bare and in leaf has the same
//!   wood.
//! - **The foot** ([`TreeSpec::foot`]): the trunk widens toward the ground by `flare` over
//!   `flare_height` (at most [`FLARE_TOP`] of the breast height, so the breast's diameter is the
//!   one given) as `(1 - y/height)³`, its slope and bend meeting the trunk's at the top, with
//!   [`LOBES`] buttress lobes by the seed; the trunk's sides are by its foot's girth (one every
//!   [`TRUNK_EDGE`], [`TRUNK_SIDES`]), its foot's cap a fan from its axis; the foot is sunk so the
//!   lean takes the highest point of the circle round its widest to the ground (so no point of it is
//!   above the ground, and its axis is `r sin(lean)` below) and its lowest at most `2 r sin(lean)` below.
//!
//! **Closed**: every branch is a closed tube (a capped base and a point at its tip) that starts
//! on its parent's axis, its radius at most 0.85 of what the parent's polygon holds there, so
//! its base lies inside its parent: the wood is a union of closed shells that cross, never meet
//! along a face, and has no open edge. (The simplest sound join: a collar or a boolean union
//! would cost more work for a junction no closer to closed.) Where the pipe rule would make a
//! child too thick for that, the child and everything it carries are made thinner together
//! (`clamped` in the stats), so the pipe rule holds inside every branch it carries.
//!
//! **Not welded across its tubes**: each tube is closed by its own construction and shares no
//! point with another, so the wood is meshed with the exact weld only ([`crate::shape::Weld`]).
//! (The finalize's 10 µm grid joined two tubes of the plan's soundness search 16 µm apart along
//! an edge and opened them: random_370.) The branches of one whorl leave one point, so each
//! starts its rings a share of a side further round than the one before it there ([`PHASE`]):
//! two that leave it alike (level, at one angle, one radius) would otherwise share their rings'
//! top and bottom points, which the exact weld makes one, and their caps would share a diagonal
//! (`a_level_whorl_shares_no_point` holds it). random_524, where the 10 µm grid weld once joined
//! such points, does not need it now: its points were near, not the same, and that weld is gone
//! (review rev-arbor/1 set `PHASE` to 0 and it stayed closed).
//!
//! **The exact weld holds only until a part operation welds again** (review rev-arbor/1, measured
//! at `9f47da2b`, before the bend rule): a part's `mirror` welds its halves at 1e-5 m and can
//! join two tubes' points and open the wood (random_370 mirrored across x: 4 open edges), and a
//! `scale` that takes triangles under the modeller's least (1e-10 m²) drops them (random_370
//! scaled by 0.01 kept 220 of its 1,410 triangles). Neither is refused.
//!
//! **Pruned where the mesh is too fine**: a branch below the trunk is left off, with everything
//! it would carry, by four rules counted in the stats (`pruned`): **short**, its rule makes it
//! shorter than [`LEAST_LENGTH`]; **crowded**, it starts nearer than [`LEAST_GAP`] along its
//! parent to the branch before it (two would lie in one another's surface); **thin**, its radius
//! where it leaves is under [`MIN_RADIUS`]; **bent**, at some ring its bend could bring the next
//! ring so near on the inside of the bend that a triangle between them is under
//! [`BEND_MARGIN`] times the modeller's least, which a weld drops, opening the tube
//! ([`least_band_area`] derives the bound: a short, thick branch turning hard; random_462). The
//! first two are applied as each order is placed, so the next order is shared over the branches
//! kept and the pipe rule counts only them; a thin twig's or a bent branch's pipes stay in its
//! parent. A ring further along a kept branch thinner than [`MIN_RADIUS`] is built at it
//! (`floored`). The trunk is never pruned: a tree whose trunk the mesh could not hold is refused
//! by name (`dbh`), and no trunk can break the bend's bound (its axis is straight). Branches asked
//! of an order whose every parent was left off have nothing to grow on and are counted too
//! (`orphaned`), so every branch asked for is built or counted.
//!
//! **Bounded**: [`TreeSpec::count`] says the branches, vertices, triangles, cards and work
//! before anything is built, as ceilings (exact where nothing is pruned), and
//! [`TreeSpec::build`] refuses past [`MAX_TRIANGLES`] or the work it is given. **Deterministic**:
//! `f64` through `dmath` and IEEE square roots, the jitter from PCG32 streams of the seed.

use crate::dmath;
use crate::math3::V3;
use crate::shape::{canon, Shape, TAG_FACE};
use specula_core::rng::Rng;

/// The most orders of branches below the trunk.
pub const MAX_ORDERS: usize = 3;
/// The most branches of each order (a total, over all its parents): 96 first-order ones let a
/// conifer carry whorls of four or five from its crown's base to its top (twenty whorls).
pub const MAX_COUNT: [u32; MAX_ORDERS] = [96, 512, 1024];
/// The most leaf cards.
pub const MAX_CARDS: u32 = 4096;
/// The most triangles of one tree (wood and cards): under a part's 65,536, and above what every
/// count inside [`MAX_COUNT`] and [`MAX_CARDS`] makes with the roundest, most ringed trunk
/// (57,856: a test holds it).
pub const MAX_TRIANGLES: usize = 60_000;
/// Segments along a branch, by order (0 is the trunk: its ten even segments, before the rings
/// of its foot and its tip are added, [`TreeSpec::trunk_rings`]).
pub const SEGMENTS: [u32; MAX_ORDERS + 1] = [10, 6, 4, 3];
/// Sides of a branch's tube, by order (the trunk's are by its girth: [`TreeSpec::trunk_sides`]).
pub const SIDES: [u32; MAX_ORDERS + 1] = [10, 6, 5, 4];
/// The trunk's sides by its girth: one side for every [`TRUNK_EDGE`] metres round its foot
/// (`π · dbh · (1 + flare)`), at least and at most these.
pub const TRUNK_SIDES: [u32; 2] = [10, 32];
pub const TRUNK_EDGE: f64 = 0.06;
/// Leaf cards a spray: three, crossed square to one another (the module's notes, "Foliage").
pub const CARDS_A_SPRAY: u32 = 3;
/// The least a spray of three presents of its cards' area to a viewer level with it, from any
/// bearing: `√2 / 3` (and a third from any direction at all).
pub const SPRAY_LEVEL: f64 = 0.471_404_520_791_031_7;
/// A spray's normals: `1/√3` up and `√(2/3)` across (square to one another, their sum up).
const UP_OF_TRIAD: f64 = 0.577_350_269_189_625_8;
const SIDE_OF_TRIAD: f64 = 0.816_496_580_927_726;
/// The root flare's buttress lobes, by the seed: at least and at most this many (and at most a
/// quarter of the trunk's sides: 3 to 5 is what 69.57% of buttressed trees have, Wang et al. 2025,
/// research E2 7b, tropical trees, a relative), each this share of the flare's own widening deeper
/// or shallower (the engine's own).
pub const LOBES: [u32; 2] = [3, 5];
pub const LOBE_DEPTH: f64 = 0.4;
/// The flare's height at most this share of the breast height (so the trunk's diameter there is
/// the one given).
pub const FLARE_TOP: f64 = 0.75;
/// A stump's height, metres, where [`Stats::stump_radius`] is read (about one foot: research E2
/// 7a, Wharton 1984).
pub const STUMP: f64 = 0.3;
/// The least and most of a flare's widening (a share of the trunk's radius at the ground) and of
/// its height, metres.
pub const FLARE: [f64; 2] = [0.0, 1.5];
pub const FLARE_HEIGHT: [f64; 2] = [0.0, 60.0];
/// Where along each branch its own foliage is carried as pipes (shares of its length).
pub const PIPES: [f64; 4] = [0.4, 0.6, 0.8, 1.0];
/// A branch's base radius at most this share of what its parent's polygon holds there.
pub const INSIDE: f64 = 0.85;
/// How far past the envelope a branch may reach (a share of its radius there).
pub const SLACK: f64 = 1.1;
/// The mesh's least ring, metres: a branch whose radius where it leaves (by the pipe rule, after
/// the clamp into its parent) is under it is pruned, and a ring further along a branch that is
/// thinner is built at it (`floored`). A kept child's base lies inside its parent by at least
/// 0.15 of the parent's radius there, so by at least 17.6 µm; a ten-sided ring of it has its
/// points 62 µm apart, far from what `f32` positions can tell apart at a tree's size.
pub const MIN_RADIUS: f64 = 1e-4;
/// How far round a branch's rings start from the one before it at the same point of its parent
/// (a whorl's), a share of a side: the golden share, so no two of a whorl start alike.
pub const PHASE: f64 = 0.618_033_988_749_894_8;
/// The least length of a branch below the trunk, metres, and the least share of the tree's
/// height (the larger holds): a branch its rule makes shorter is pruned. Its rings are then at
/// least 0.5 mm over six segments, 83 µm, apart.
pub const LEAST_LENGTH: [f64; 2] = [5e-4, 1e-3];
/// The least way along its parent between two branches' starts, metres (two of one whorl
/// leave at one point and are told apart by their angle around it): a branch closer to the one
/// before it on its parent is pruned: two siblings closer would lie in one another's surface.
pub const LEAST_GAP: f64 = 1e-4;
/// A branch's triangles are kept at least this many times the modeller's least triangle
/// ([`crate::mesh::MIN_TRIANGLE_AREA`], 1e-10 m², under which a weld drops a triangle and opens
/// its edges): a branch whose bend could make one smaller is left off (`bent`,
/// [`least_band_area`]). Four: the trunk's own least triangle, in the worst corner of the
/// ranges, is 5.1 of them ([`least_band_area`], "The trunk"), so one margin holds for every
/// tube; and the rounding of a vertex to `f32` (2⁻²⁴ of its distance from the tree's foot) moves
/// a triangle of a tree under a metre by well under a tenth of the floor.
pub const BEND_MARGIN: f64 = 4.0;
/// Below the crown's base, the envelope keeps its base radius for this share of the crown's
/// depth (a drooping branch's tip may hang so far).
pub const SKIRT: f64 = 0.35;
/// Work units ([`crate::work`]) for one vertex made and one envelope test. Measured by
/// `examples/work_calibration.rs` (release, this laptop, 2026-12-11), wall nanoseconds over units
/// charged: 0.38 for a tree at every count and card at its most (18.4 million units, 7 ms), 0.89
/// for one whose every branch is cut back to its crown (17.7 million units, 1,547 trimmed, 16 ms);
/// under 1, so the weights are not too low.
pub const WORK_VERTEX: u64 = 400;
pub const WORK_PROBE: u64 = 60;
/// The least and most of each number the recipe's `tree` takes (game-realistic tree sizes where
/// `f32` positions keep every ring chord well above weld precision): height, trunk diameter, a
/// crown's depth or radius, a branching angle, a length share, the pipe exponent, the lean, a
/// leaf card's side.
pub const HEIGHT: [f64; 2] = [0.05, 60.0];
pub const DBH: [f64; 2] = [0.001, 6.0];
pub const CROWN: [f64; 2] = [0.001, 60.0];
/// The most a tree may be taller than its trunk is wide (`height / dbh`): past this, extreme thin
/// poles at tall heights push their top rings toward `f32` weld precision (at 60 m, `dbh` is at
/// least 0.24 m, keeping every ring chord well above `f32` ULP). Real game trees sit well below
/// this (the library's three species run 17 to 65).
pub const MAX_SLENDERNESS: f64 = 250.0;
pub const ANGLE: [f64; 2] = [0.5, 175.0];
pub const LENGTH: [f64; 2] = [0.01, 1.5];
pub const PIPE: [f64; 2] = [1.5, 3.0];
pub const LEAN: [f64; 2] = [0.0, 45.0];
pub const LEAF: [f64; 2] = [0.005, 5.0];
/// And an order's aim (degrees from straight up) and pull (a share), its divergence (degrees), its
/// whorl (branches a node), and the jitter of every angle (degrees).
pub const AIM: [f64; 2] = [0.0, 180.0];
pub const PULL: [f64; 2] = [0.0, 1.0];
pub const DIVERGENCE: [f64; 2] = [0.0, 360.0];
pub const WHORL: [u32; 2] = [1, 12];
pub const SPREAD: [f64; 2] = [0.0, 45.0];
/// (A branching angle is at least half a degree, its jitter included: two branches of one whorl at
/// 0 degrees were one tube twice, every vertex shared: found by the plan's soundness search.)
/// Steps of the march to the envelope, and of each bisection.
const MARCH: u32 = 48;
const BISECT: u32 = 14;

/// The crown's outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crown {
    /// Widest at its middle.
    Ellipsoid,
    /// Widest low, rounded above (a spreading broadleaf's).
    Dome,
    /// Widest at its base, to a point (a spruce's).
    Cone,
    /// Straight sides, rounded at the top.
    Column,
    /// Narrow below, flaring wide into a high umbrella canopy (Scots pine, savanna acacia, palm).
    Umbrella,
}

impl Crown {
    pub const NAMES: [&'static str; 5] = ["ellipsoid", "dome", "cone", "column", "umbrella"];

    pub fn parse(s: &str) -> Option<Crown> {
        Some(match s {
            "ellipsoid" => Crown::Ellipsoid,
            "dome" => Crown::Dome,
            "cone" => Crown::Cone,
            "column" => Crown::Column,
            "umbrella" => Crown::Umbrella,
            _ => return None,
        })
    }

    /// The envelope's radius, a share of the crown's, at `t` of the crown's depth (0 its base).
    pub fn profile(self, t: f64) -> f64 {
        let half = |c: f64| {
            let a = if t < c { c + 0.3 } else { 1.0 - c };
            let x = (t - c) / a;
            (1.0 - x * x).max(0.0).sqrt()
        };
        match self {
            Crown::Ellipsoid => half(0.5),
            Crown::Dome => half(0.3),
            Crown::Cone => (1.0 - t).max(0.0),
            Crown::Column if t < 0.7 => 1.0,
            Crown::Column => {
                let x = (t - 0.7) / 0.3;
                (1.0 - x * x).max(0.0).sqrt()
            }
            Crown::Umbrella if t < 0.72 => {
                let x = (t - 0.72) / 0.72;
                0.35 + 0.65 * (1.0 - x * x).max(0.0).sqrt()
            }
            Crown::Umbrella => {
                let x = (t - 0.72) / 0.28;
                (1.0 - x * x).max(0.0).sqrt()
            }
        }
    }
}

/// One order of branches.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// How many, in all.
    pub count: u32,
    /// Degrees from the parent's axis (the first order's at the crown's base).
    pub angle: f64,
    /// The first order's at the crown's top (others ignore it).
    pub angle_top: f64,
    /// First order: the share of the way to the envelope; others: of what the parent has left.
    pub length: f64,
    /// Degrees from straight up each segment turns toward (the first order's at the crown's
    /// base), and by what share.
    pub aim: f64,
    /// The first order's aim at the crown's top (others ignore it): a conifer's low branches
    /// droop and its high ones rise.
    pub aim_top: f64,
    pub pull: f64,
    /// Degrees around the parent from one child (or whorl) to the next.
    pub divergence: f64,
    /// Children a node (1: a spiral).
    pub whorl: u32,
}

/// Leaf cards.
#[derive(Clone, Debug, PartialEq)]
pub struct Leaves {
    /// How many, in all.
    pub cards: u32,
    /// A card's side, metres.
    pub size: f64,
}

/// A tree's numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeSpec {
    pub height: f64,
    /// The trunk's diameter at breast height, metres.
    pub dbh: f64,
    pub crown_depth: f64,
    pub crown_radius: f64,
    pub crown: Crown,
    pub orders: Vec<Order>,
    /// The pipe model's exponent Δ.
    pub pipe: f64,
    /// Degrees the whole tree leans, toward an azimuth of the seed's.
    pub lean: f64,
    /// Degrees of jitter on every branching angle.
    pub spread: f64,
    /// The root flare: how much wider the trunk is at the ground (a share of its radius there)
    /// and over what height, metres (at most [`FLARE_TOP`] of the breast height). 0: none.
    pub flare: f64,
    pub flare_height: f64,
    pub leaves: Option<Leaves>,
    pub seed: u64,
}

/// What a tree will be, said before it is built: ceilings, exact where the build prunes nothing
/// ([`Stats::pruned`]; [`wood_of`] gives what the branches built make).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// The trunk, then each order.
    pub branches: [u32; MAX_ORDERS + 1],
    pub vertices: u64,
    pub wood_triangles: usize,
    pub cards: u32,
    pub card_triangles: usize,
    /// The most work the build can take ([`WORK_VERTEX`], [`WORK_PROBE`]).
    pub work: u64,
}

impl Count {
    pub fn triangles(&self) -> usize {
        self.wood_triangles + self.card_triangles
    }
}

/// Why a tree was not built: the field, and the numbers where there are some.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeError {
    pub field: &'static str,
    pub message: String,
    /// A ceiling (rather than geometry that cannot be).
    pub limit: bool,
    pub measured: Option<f64>,
    pub max: Option<f64>,
}

fn refuse(field: &'static str, limit: bool, message: String, measured: f64, max: f64) -> TreeError {
    TreeError { field, message, limit, measured: Some(measured), max: Some(max) }
}

/// What was built, besides its meshes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// The branches built, by order (the trunk first).
    pub branches: [u32; MAX_ORDERS + 1],
    /// Branches left off, with all they would have carried, by rule: short, crowded, thin, bent
    /// (the module's notes, "Pruned where the mesh is too fine"); and orphaned, those asked of an
    /// order whose every parent was left off, so had nothing to grow on.
    pub pruned: [u32; 5],
    /// Branches the envelope shortened.
    pub trimmed: u32,
    /// Branches the pipe rule made too thick to start inside their parent, thinned.
    pub clamped: u32,
    /// Rings thinner than [`MIN_RADIUS`], built at it.
    pub floored: u32,
    /// The trunk's widest at its foot (its flare and lobes) and the thinnest ring's, metres.
    pub base_radius: f64,
    pub least_radius: f64,
    /// The trunk's mean radius at the ground (its foot's lowest ring, the flare's), its own there
    /// (the pipe rule's), and at breast height.
    pub foot_radius: f64,
    pub ground_radius: f64,
    pub breast_radius: f64,
    /// The trunk's mean radius as built at [`STUMP`] (0.3 m: a stump's height, where the research's
    /// stump diameters are measured): each ring's mean round its sides, linear between rings, the
    /// flare included; 0 on a tree no taller.
    pub stump_radius: f64,
    /// The trunk's sides and its foot's lobes.
    pub trunk_sides: u32,
    pub lobes: u32,
    /// Where the lowest first-order branch leaves the trunk, and the bare leader above the
    /// highest, metres (upright, before the lean); 0 with no first order.
    pub lowest_branch: f64,
    pub leader: f64,
    pub cards: u32,
    pub work: u64,
}

/// A built tree: its wood (closed) and its leaf cards (empty when it has none).
#[derive(Clone, Debug)]
pub struct Built {
    pub wood: Shape,
    pub leaves: Shape,
    pub stats: Stats,
}

/// The trunk's foot, as [`TreeSpec::foot`] makes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foot {
    pub sides: u32,
    /// The flare's widening at the ground (a share of the trunk's radius there) and its height.
    pub flare: f64,
    pub height: f64,
    /// Buttress lobes, and the degrees round the first one's crest lies from.
    pub lobes: u32,
    pub phase: f64,
    /// The tree's lean, degrees (the foot is sunk by it).
    pub lean: f64,
}

type P = [f64; 3];
const UP: P = [0.0, 1.0, 0.0];

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: P) -> P {
    let l = dot(a, a).sqrt();
    if l > 1e-300 {
        mul(a, 1.0 / l)
    } else {
        UP
    }
}
fn sin_cos(deg: f64) -> (f64, f64) {
    dmath::sin_cos_deg(deg)
}
/// Breast height for a tree of height `h`: 1.3 m, or a third of the height under 3.9 m.
fn breast(h: f64) -> f64 {
    1.3f64.min(h / 3.0)
}
/// `x^(1/Δ)` for `x > 0`.
fn root(x: f64, pipe: f64) -> f64 {
    dmath::exp_f64(dmath::ln_f64(x) / pipe)
}
/// A unit vector perpendicular to `t`, the one nearest straight up (or +X for an upright `t`).
fn up_of(t: P) -> P {
    let u = sub(UP, mul(t, dot(UP, t)));
    if dot(u, u) > 1e-12 {
        unit(u)
    } else {
        unit(sub([1.0, 0.0, 0.0], mul(t, t[0])))
    }
}
/// `t` turned by `angle` degrees toward the direction `phi` degrees around it (0: `up_of(t)`).
fn turn(t: P, angle: f64, phi: f64) -> P {
    let u = up_of(t);
    let v = cross(t, u);
    let (sa, ca) = sin_cos(angle);
    let (sp, cp) = sin_cos(phi);
    unit(add(mul(t, ca), mul(add(mul(u, cp), mul(v, sp)), sa)))
}
/// A jitter in `[-w, w)`.
fn jitter(rng: &mut Rng, w: f64) -> f64 {
    if w <= 0.0 {
        return 0.0;
    }
    w * (2.0 * f64::from(rng.f32()) - 1.0)
}

/// `total` split over `weights` in proportion, by largest remainder (ties to the first).
pub fn share_out(total: u32, weights: &[f64]) -> Vec<u32> {
    let sum: f64 = weights.iter().sum();
    if weights.is_empty() || total == 0 {
        return vec![0; weights.len()];
    }
    let even = f64::from(total) / weights.len() as f64;
    let ideal: Vec<f64> = weights.iter().map(|w| if sum > 0.0 { f64::from(total) * w / sum } else { even }).collect();
    let mut out: Vec<u32> = ideal.iter().map(|x| dmath::floor_f64(*x) as u32).collect();
    let mut left = total - out.iter().sum::<u32>();
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| (ideal[b] - dmath::floor_f64(ideal[b])).total_cmp(&(ideal[a] - dmath::floor_f64(ideal[a]))).then(a.cmp(&b)));
    for i in order {
        if left == 0 {
            break;
        }
        out[i] += 1;
        left -= 1;
    }
    out
}

/// One branch of the skeleton.
#[derive(Clone, Debug)]
pub(crate) struct Branch {
    pub order: usize,
    pub parent: Option<usize>,
    /// Where on its parent it leaves, metres along.
    pub at: f64,
    pub length: f64,
    /// `SEGMENTS[order] + 1` points along it (the trunk's: [`TreeSpec::trunk_rings`] and its
    /// tip), the last its tip.
    pub points: Vec<P>,
    /// How far along it each point is, metres (even, but for the trunk's foot and tip).
    pub along: Vec<f64>,
    pub children: Vec<usize>,
    /// Ring radii, one a point but the tip (the tip is a point).
    pub radii: Vec<f64>,
    /// Pipes it carries past each ring (relative, before scaling).
    pub weight: Vec<f64>,
}

/// The least area, m², any triangle of a branch's tube can have, by its points, its rings' radii
/// and its sides: a lower bound, whatever the rings' phase. A branch below the trunk whose bound
/// is under [`BEND_MARGIN`] times [`crate::mesh::MIN_TRIANGLE_AREA`] is left off (`bent`).
///
/// **The derivation.** A tube ([`tube`]) has a ring at each point but its tip: ring `i` is a
/// regular `n`-gon of radius `rᵢ` about `pᵢ`, in the plane square to `tᵢ` (`t₀ = d₀`, and
/// `tᵢ = unit(dᵢ₋₁ + dᵢ)` beyond, `dᵢ` the unit direction of segment `i`, `L` its length): so
/// the plane of ring `i` is turned from segment `i` by `a`, `cos a = dᵢ·tᵢ` (half the bend
/// there), that of ring `i+1` by `b`, `cos b = dᵢ·tᵢ₊₁`, and the two planes from each other by
/// `φ`, `sin φ = |tᵢ × tᵢ₊₁|`. The band between them is two triangles a side: `[Aⱼ, Aⱼ₊₁, Bⱼ₊₁]`
/// and `[Aⱼ, Bⱼ₊₁, Bⱼ]`, `A` ring `i`'s vertices and `B` ring `i+1`'s.
///
/// - The first has its edge `AⱼAⱼ₊₁` in ring `i`'s plane, `2 rᵢ sin(π/n)` long (a regular
///   polygon's side), so its area is at least half that times `Bⱼ₊₁`'s distance from the plane.
///   `Bⱼ₊₁ = pᵢ₊₁ + rᵢ₊₁ w`, `w` a unit vector in ring `i+1`'s plane, so that distance is
///   `(pᵢ₊₁ - pᵢ)·tᵢ + rᵢ₊₁ (w·tᵢ) ≥ L cos a - rᵢ₊₁ sin φ` (the most `|w·tᵢ|` can be, for `w`
///   square to `tᵢ₊₁`, is the sine of the angle between `tᵢ` and `tᵢ₊₁`). So it is at least
///   `rᵢ sin(π/n) (L cos a - rᵢ₊₁ sin φ)`.
/// - The second, with its edge in ring `i+1`'s plane, is at least
///   `rᵢ₊₁ sin(π/n) (L cos b - rᵢ sin φ)`.
/// - The last ring to the tip's point (`L` along `d` from the ring): at least
///   `rᵢ sin(π/n) L cos a`.
/// - The base's cap is a fan of a regular `n`-gon, its least triangle three neighbouring
///   corners, `r² sin(2π/n) (1 - cos(2π/n))`: at a branch's 4 to 6 sides and the least ring
///   [`MIN_RADIUS`], 43 to 100 times the floor, so it needs no rule.
///
/// Positive, each also says the rings do not cross (`Bⱼ₊₁` lies ahead of ring `i`'s plane and
/// `Aⱼ` behind ring `i+1`'s): the tube does not fold. On the inside of a bend, `rᵢ₊₁ sin φ` is how
/// far ring `i+1` reaches back toward ring `i`: rings meet when `L cos a ≤ r sin φ`, which for a
/// bend at one end only (`a = φ`) is `L ≤ r tan φ` (the first form of review rev-arbor/1). Kept
/// at `M` times the floor `A`, the segment must be at least
/// `max((M A / (rᵢ sin(π/n)) + rᵢ₊₁ sin φ) / cos a, (M A / (rᵢ₊₁ sin(π/n)) + rᵢ sin φ) / cos b)`
/// long. The bound holds for any phase and any frame: it takes the worst place round a ring.
///
/// **The trunk** is never left off, and needs no rule: its axis is straight (its rings are
/// parallel, `φ = 0`; the lean turns it whole, the foot's sink and a raise only lengthen its
/// first segment), its rings are more than `0.002 h ≥ 0.1 mm` apart (a ring nearer the one
/// before it is left out, [`TreeSpec::trunk_rings`]), its tip at least half the least whorl
/// spacing, `0.00104 h ≥ 52 µm`, above its last ring, its sides at most 32 and every ring's
/// radius at least [`MIN_RADIUS`] (the flare and its lobes only widen it). Its least band
/// triangle is so at least `½ · 2 · 0.1 mm · sin(π/32) · 0.1 mm = 9.8 · A`, its tip's
/// `0.1 mm · sin(π/32) · 52 µm = 5.1 · A`, and its foot's fan `½ (0.1 mm)² sin(2π/32) = 9.75 · A`:
/// at least [`BEND_MARGIN`] times the floor at every number the generator takes, as the code is
/// (nothing is refused for it, and its ring spacing is not changed).
pub(crate) fn least_band_area(points: &[P], radii: &[f64], sides: usize) -> f64 {
    let segs = points.len() - 1;
    let (s, _) = sin_cos(180.0 / sides as f64);
    let d: Vec<P> = (0..segs).map(|i| unit(sub(points[i + 1], points[i]))).collect();
    let t: Vec<P> = (0..segs).map(|i| if i == 0 { d[0] } else { unit(add(d[i - 1], d[i])) }).collect();
    let r = |i: usize| radii[i].max(MIN_RADIUS);
    let mut least = f64::INFINITY;
    for i in 0..segs {
        let l = dot(sub(points[i + 1], points[i]), d[i]);
        let cos_a = dot(d[i], t[i]);
        if i + 1 == segs {
            least = least.min(r(i) * s * l * cos_a);
            continue;
        }
        let cos_b = dot(d[i], t[i + 1]);
        let c = cross(t[i], t[i + 1]);
        let sin_phi = dot(c, c).sqrt();
        least = least.min(r(i) * s * (l * cos_a - r(i + 1) * sin_phi)).min(r(i + 1) * s * (l * cos_b - r(i) * sin_phi));
    }
    least
}

/// `n` even steps over `length`, its ends included.
fn even(length: f64, n: usize) -> Vec<f64> {
    (0..=n).map(|i| length * i as f64 / n as f64).collect()
}

impl Branch {
    fn segments(&self) -> usize {
        self.points.len() - 1
    }
    /// The segment `s` metres along lies in, and the share of the way through it.
    fn segment_at(&self, s: f64) -> (usize, f64) {
        let n = self.segments();
        let s = s.clamp(0.0, self.length);
        let i = (self.along.partition_point(|a| *a <= s).max(1) - 1).min(n - 1);
        let span = self.along[i + 1] - self.along[i];
        (i, if span > 0.0 { ((s - self.along[i]) / span).clamp(0.0, 1.0) } else { 0.0 })
    }
    /// The point and direction `s` metres along.
    fn at_length(&self, s: f64) -> (P, P) {
        let (i, f) = self.segment_at(s);
        let (a, b) = (self.points[i], self.points[i + 1]);
        (add(a, mul(sub(b, a), f)), unit(sub(b, a)))
    }
    /// The tube's radius `s` metres along (rings linear between, to nothing at the tip).
    fn radius_at(&self, s: f64) -> f64 {
        let n = self.segments();
        let (i, f) = self.segment_at(s);
        let next = if i + 1 < n { self.radii[i + 1] } else { 0.0 };
        self.radii[i] + (next - self.radii[i]) * f
    }
    /// The furthest along a child may leave: the start of the segment to the tip.
    fn last_ring(&self) -> f64 {
        self.along[self.segments() - 1]
    }
}

/// The skeleton: every branch, the trunk first, parents before children.
#[derive(Clone, Debug)]
pub(crate) struct Skeleton {
    pub branches: Vec<Branch>,
    pub trimmed: u32,
    pub clamped: u32,
    pub floored: u32,
    pub pruned: [u32; 5],
    pub probes: u64,
}

/// The vertices and triangles of the wood of so many branches by order (the trunk first) on a
/// trunk of `(rings, sides)` ([`TreeSpec::trunk`]): each branch below the trunk of `S` segments
/// and `n` sides is `S·n + 1` vertices and `(S-1)·2n + n + (n-2)` triangles (its base cap a fan
/// from one of its points); the trunk of `R` rings and `n` sides is `R·n + 2` vertices and
/// `(R-1)·2n + 2n` triangles (its foot's cap a fan from a point on its axis, since the lobes
/// make the foot's ring no longer convex).
pub fn wood_of(branches: [u32; MAX_ORDERS + 1], (rings, sides): (u32, u32)) -> (u64, usize) {
    let (mut vertices, mut triangles) = (0u64, 0usize);
    if branches[0] > 0 {
        let (r, n) = (u64::from(rings), u64::from(sides));
        vertices += r * n + 2;
        triangles += ((r - 1) * 2 * n + 2 * n) as usize;
    }
    for k in 1..=MAX_ORDERS {
        let (s, n) = (SEGMENTS[k] as u64, SIDES[k] as u64);
        let b = u64::from(branches[k]);
        vertices += b * (s * n + 1);
        triangles += (b * ((s - 1) * 2 * n + n + (n - 2))) as usize;
    }
    (vertices, triangles)
}

impl TreeSpec {
    /// The counts each order really has: an order over an empty one is empty too.
    pub fn counts(&self) -> [u32; MAX_ORDERS + 1] {
        let mut c = [1, 0, 0, 0];
        for (k, o) in self.orders.iter().take(MAX_ORDERS).enumerate() {
            c[k + 1] = if c[k] == 0 { 0 } else { o.count };
        }
        c
    }

    /// The first order's layout on the trunk: the crown's base (where the lowest whorl, or
    /// branch, leaves: the crown's depth below the top, at least 2% of the height up and at most
    /// 80%), the whorls (nodes) and their spacing, the crown's base to the top shared evenly.
    /// Node `j` leaves at `base + gap · (j + u)`, `u` the seed's in `[0, 0.25)`: the lowest
    /// within a quarter spacing above the base, the bare leader above the highest between
    /// three quarters of a spacing and one.
    pub fn whorls(&self) -> Option<(f64, u32, f64)> {
        let c = self.counts();
        if c[1] == 0 {
            return None;
        }
        let h = self.height;
        let base = (h - self.crown_depth).min(0.8 * h).max(0.02 * h);
        let nodes = c[1].div_ceil(self.orders[0].whorl.clamp(1, c[1]));
        Some((base, nodes, (h - base) / f64::from(nodes)))
    }

    /// The flare's height, metres: as given, at most [`FLARE_TOP`] of the breast height.
    fn flare_top(&self) -> f64 {
        if self.flare > 0.0 {
            self.flare_height.min(FLARE_TOP * breast(self.height))
        } else {
            0.0
        }
    }

    /// Where along the trunk its rings are, metres: ten even (the ground's the first), the
    /// flare's at a quarter, a half, three quarters and the whole of its height, and one half a
    /// whorl's spacing below the top where the tenth below it is further (so the highest whorl
    /// leaves below the trunk's last ring and the leader above it is short); a ring within a
    /// fiftieth of a tenth of the one before it is left out. The tip is a point above the last.
    pub fn trunk_rings(&self) -> Vec<f64> {
        let h = self.height;
        let mut at: Vec<f64> = (0..SEGMENTS[0]).map(|i| h * f64::from(i) / f64::from(SEGMENTS[0])).collect();
        let f = self.flare_top();
        if f > 0.0 {
            at.extend([0.25, 0.5, 0.75, 1.0].map(|k| k * f));
        }
        if let Some((_, _, gap)) = self.whorls() {
            if 0.5 * gap < h / f64::from(SEGMENTS[0]) {
                at.push(h - 0.5 * gap);
            }
        }
        at.sort_by(f64::total_cmp);
        let close = 0.02 * h / f64::from(SEGMENTS[0]);
        let mut out: Vec<f64> = Vec::with_capacity(at.len());
        for a in at {
            if out.last().is_none_or(|l| a - l > close) {
                out.push(a);
            }
        }
        out
    }

    /// The trunk's sides: one for every [`TRUNK_EDGE`] of its foot's girth, `π · dbh · (1 +
    /// flare)`, within [`TRUNK_SIDES`].
    pub fn trunk_sides(&self) -> u32 {
        let girth = dmath::PI * self.dbh * (1.0 + self.flare.max(0.0));
        (dmath::ceil_f64(girth / TRUNK_EDGE).min(f64::from(TRUNK_SIDES[1])) as u32).max(TRUNK_SIDES[0])
    }

    /// The trunk's rings and sides, before it is built.
    pub fn trunk(&self) -> (u32, u32) {
        (self.trunk_rings().len() as u32, self.trunk_sides())
    }

    /// What the tree will be, before it is built.
    pub fn count(&self) -> Count {
        let branches = self.counts();
        let (vertices, wood) = wood_of(branches, self.trunk());
        let mut probes = 0u64;
        for k in 1..=MAX_ORDERS {
            let s = SEGMENTS[k] as u64;
            probes += u64::from(branches[k]) * (u64::from(MARCH + BISECT) + (s + 1) * u64::from(BISECT + 1));
        }
        let cards = self.leaves.as_ref().map_or(0, |l| l.cards);
        let card_vertices = 4 * u64::from(cards);
        let work = (vertices + card_vertices) * WORK_VERTEX + probes * WORK_PROBE;
        Count { branches, vertices, wood_triangles: wood, cards, card_triangles: 2 * cards as usize, work }
    }

    /// The tree's numbers checked: every number inside the range the recipe takes it in (a value
    /// that is not a number is outside every range, and refused by its name), what the geometry
    /// needs, and the ceilings. The trunk's `dbh` is the one number with a lower least here than in
    /// a recipe: the mesh's least ring, `2 ·` [`MIN_RADIUS`].
    pub fn check(&self, max_work: u64) -> Result<Count, TreeError> {
        // (Compared as `f32`, as a recipe reads and ranges its numbers: a recipe's 0.01 is 0.0099999998.)
        let within = |field: &'static str, what: &str, v: f64, [lo, hi]: [f64; 2]| if v as f32 >= lo as f32 && v as f32 <= hi as f32 { Ok(()) } else { Err(refuse(field, false, format!("{what} is {v}: it is {lo} to {hi}"), v, hi)) };
        within("height", "height", self.height, HEIGHT)?;
        within("dbh", "dbh", self.dbh, [0.0, DBH[1]])?;
        within("crown_depth", "crown_depth", self.crown_depth, CROWN)?;
        within("crown_radius", "crown_radius", self.crown_radius, CROWN)?;
        within("flare", "flare", self.flare, FLARE)?;
        within("flare_height", "flare_height", self.flare_height, FLARE_HEIGHT)?;
        within("pipe", "pipe", self.pipe, PIPE)?;
        within("lean", "lean", self.lean, LEAN)?;
        within("spread", "spread", self.spread, SPREAD)?;
        for (k, o) in self.orders.iter().enumerate() {
            let k = k + 1;
            within("orders", &format!("order {k}'s angle"), o.angle, ANGLE)?;
            within("orders", &format!("order {k}'s angle_top"), o.angle_top, ANGLE)?;
            within("orders", &format!("order {k}'s length"), o.length, LENGTH)?;
            within("orders", &format!("order {k}'s aim"), o.aim, AIM)?;
            within("orders", &format!("order {k}'s aim_top"), o.aim_top, AIM)?;
            within("orders", &format!("order {k}'s pull"), o.pull, PULL)?;
            within("orders", &format!("order {k}'s divergence"), o.divergence, DIVERGENCE)?;
            within("orders", &format!("order {k}'s whorl"), f64::from(o.whorl), WHORL.map(f64::from))?;
        }
        // The trunk is never pruned: it must be a tube the mesh holds.
        if 0.5 * self.dbh < MIN_RADIUS {
            return Err(refuse("dbh", false, format!("a trunk {} m across is thinner than the mesh's least ring ({MIN_RADIUS} m in radius): give dbh at least {} m", self.dbh, 2.0 * MIN_RADIUS), self.dbh, 2.0 * MIN_RADIUS));
        }
        // Extreme thin poles at tall heights approach f32 weld precision at the top; refuse by name.
        if (self.height as f32) > (MAX_SLENDERNESS * self.dbh) as f32 {
            let ratio = self.height / self.dbh;
            return Err(refuse(
                "dbh",
                false,
                format!(
                    "a tree {} m tall on a trunk {} m across is {ratio:.1} times as tall as its trunk is wide (at most {MAX_SLENDERNESS}): extreme thin poles approach f32 weld precision at the top; give dbh at least {:.4} m or lower height",
                    self.height,
                    self.dbh,
                    self.height / MAX_SLENDERNESS,
                ),
                ratio,
                MAX_SLENDERNESS,
            ));
        }
        if self.crown_depth > self.height {
            return Err(refuse("crown_depth", false, format!("the crown is {} m deep on a tree {} m tall: a crown is no deeper than its tree", self.crown_depth, self.height), self.crown_depth, self.height));
        }
        if self.orders.len() > MAX_ORDERS {
            return Err(refuse("orders", true, format!("{} orders of branches; at most {MAX_ORDERS}", self.orders.len()), self.orders.len() as f64, MAX_ORDERS as f64));
        }
        for (k, o) in self.orders.iter().enumerate() {
            if o.count > MAX_COUNT[k] {
                return Err(refuse("orders", true, format!("order {} has {} branches; at most {}", k + 1, o.count, MAX_COUNT[k]), f64::from(o.count), f64::from(MAX_COUNT[k])));
            }
        }
        if let Some(l) = &self.leaves {
            if l.cards > MAX_CARDS {
                return Err(refuse("leaves", true, format!("{} leaf cards; at most {MAX_CARDS}", l.cards), f64::from(l.cards), f64::from(MAX_CARDS)));
            }
            within("leaves", "a leaf card's size", l.size, LEAF)?;
        }
        let c = self.count();
        if c.triangles() > MAX_TRIANGLES {
            return Err(refuse("orders", true, format!("this tree would be {} triangles ({} of wood, {} of leaves); at most {MAX_TRIANGLES}", c.triangles(), c.wood_triangles, c.card_triangles), c.triangles() as f64, MAX_TRIANGLES as f64));
        }
        if c.work > max_work {
            return Err(refuse("orders", true, format!("this tree would take up to {} work units; {max_work} are left of the build's", c.work), c.work as f64, max_work as f64));
        }
        Ok(c)
    }

    /// The envelope's radius at height `y` (upright, before the lean).
    fn envelope(&self, y: f64) -> f64 {
        let y0 = self.height - self.crown_depth;
        let t = (y - y0) / self.crown_depth;
        if y < 0.02 * self.height || t > 1.0 {
            return 0.0;
        }
        if t < 0.0 {
            return if t >= -SKIRT { self.crown_radius * self.crown.profile(0.0) } else { 0.0 };
        }
        self.crown_radius * self.crown.profile(t)
    }

    fn inside(&self, p: P, slack: f64) -> bool {
        dmath::hypot_f64(p[0], p[2]) <= slack * self.envelope(p[1])
    }

    /// The points of a branch from `start` along `dir`, `length` long, turning toward `aim`
    /// (the order's, or for the first order its aim where it leaves the trunk).
    fn path(&self, start: P, dir: P, length: f64, order: usize, (aim, pull): (f64, f64)) -> Vec<P> {
        let segs = SEGMENTS[order] as usize;
        let step = length / segs as f64;
        // The direction it turns toward: its own azimuth, `aim` degrees from straight up.
        let flat = [dir[0], 0.0, dir[2]];
        let flat = if dot(flat, flat) > 1e-18 { unit(flat) } else { [1.0, 0.0, 0.0] };
        let (sa, ca) = sin_cos(aim);
        let target = add(mul(UP, ca), mul(flat, sa));
        let mut d = dir;
        let mut p = start;
        let mut out = Vec::with_capacity(segs + 1);
        out.push(p);
        for _ in 0..segs {
            p = add(p, mul(d, step));
            out.push(p);
            d = unit(add(mul(d, 1.0 - pull), mul(target, pull)));
        }
        out
    }

    /// The branch's points, shortened (by halving) until every point past its start is inside
    /// the envelope; `None` if it was not shortened.
    fn trim(&self, (start, dir): (P, P), length: f64, least: f64, order: usize, o: (f64, f64), probes: &mut u64) -> (Vec<P>, f64, bool) {
        let fits = |l: f64, probes: &mut u64| {
            let pts = self.path(start, dir, l, order, o);
            *probes += pts.len() as u64;
            let ok = pts[1..].iter().all(|p| self.inside(*p, SLACK));
            (pts, ok)
        };
        let (pts, ok) = fits(length, probes);
        if ok || length <= least {
            return (pts, length, false);
        }
        let (mut lo, mut hi) = (least, length);
        for _ in 0..BISECT {
            let mid = 0.5 * (lo + hi);
            if fits(mid, probes).1 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (self.path(start, dir, lo, order, o), lo, true)
    }

    /// The way from `start` along `dir` to the envelope's edge.
    fn reach(&self, start: P, dir: P, probes: &mut u64) -> f64 {
        let far = 2.0 * (self.crown_radius + self.crown_depth);
        let step = far / f64::from(MARCH);
        let mut last_in = 0.0;
        let mut first_out = far;
        for i in 1..=MARCH {
            let s = step * f64::from(i);
            *probes += 1;
            if self.inside(add(start, mul(dir, s)), 1.0) {
                last_in = s;
            } else {
                first_out = s;
                break;
            }
        }
        let (mut lo, mut hi) = (last_in, first_out);
        for _ in 0..BISECT {
            let mid = 0.5 * (lo + hi);
            *probes += 1;
            if self.inside(add(start, mul(dir, mid)), 1.0) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// The skeleton: branches placed, shortened to the envelope, radii by the pipe rule.
    pub(crate) fn grow(&self) -> Result<Skeleton, TreeError> {
        let counts = self.counts();
        let mut rng = Rng::named(self.seed, "tree/branches");
        let h = self.height;
        let mut along = self.trunk_rings();
        along.push(h);
        let trunk_pts: Vec<P> = along.iter().map(|y| [0.0, *y, 0.0]).collect();
        let mut b = vec![Branch { order: 0, parent: None, at: 0.0, length: h, points: trunk_pts, along, children: Vec::new(), radii: Vec::new(), weight: Vec::new() }];
        let trunk_sides = self.trunk_sides();
        let (mut trimmed, mut probes) = (0u32, 0u64);
        let least = (LEAST_LENGTH[1] * h).max(LEAST_LENGTH[0]);
        // Left off by rule: short, crowded, thin, bent; and those of an order with no branch below
        // it to grow on (orphaned).
        let mut pruned = [0u32; 5];
        // The first order on the trunk, whorl by whorl from the crown's base to a spacing below
        // the top ([`TreeSpec::whorls`]); its angle from the trunk and its aim each run from
        // the order's at the crown's base to its `_top` at the top, by the share of the way.
        if let Some((base, nodes, gap)) = self.whorls() {
            // The last kept branch's start (a whorl's branches share one).
            let mut last: Option<f64> = None;
            let o = &self.orders[0];
            let whorl = o.whorl.clamp(1, counts[1]);
            let mut phi0 = 360.0 * f64::from(rng.f32());
            let mut made = 0;
            for j in 0..nodes {
                let y = base + gap * (f64::from(j) + 0.25 * f64::from(rng.f32()));
                let t = ((y - base) / (h - base)).clamp(0.0, 1.0);
                let aim = o.aim + (o.aim_top - o.aim) * t;
                for k in 0..whorl {
                    if made == counts[1] {
                        break;
                    }
                    made += 1;
                    let phi = phi0 + 360.0 * f64::from(k) / f64::from(whorl) + jitter(&mut rng, 12.0);
                    let angle = (o.angle + (o.angle_top - o.angle) * t + jitter(&mut rng, self.spread)).clamp(ANGLE[0], 179.0);
                    // Around the trunk: 0 is +X (the trunk's `up_of`).
                    let dir = turn(UP, angle, phi);
                    let start = [0.0, y, 0.0];
                    let want = o.length * self.reach(start, dir, &mut probes);
                    if want < least {
                        pruned[0] += 1;
                        continue;
                    }
                    if last.is_some_and(|a| y != a && y - a < LEAST_GAP) {
                        pruned[1] += 1;
                        continue;
                    }
                    last = Some(y);
                    let (pts, len, cut) = self.trim((start, dir), want, least, 1, (aim, o.pull), &mut probes);
                    trimmed += u32::from(cut);
                    b.push(Branch { order: 1, parent: Some(0), at: y, length: len, points: pts, along: even(len, SEGMENTS[1] as usize), children: Vec::new(), radii: Vec::new(), weight: Vec::new() });
                    let id = b.len() - 1;
                    b[0].children.push(id);
                }
                phi0 += o.divergence;
            }
        }
        // Higher orders: spread over the order below by length, along each from 0.15 of it to
        // just before its last segment.
        for k in 2..=MAX_ORDERS {
            if counts[k] == 0 {
                continue;
            }
            let o = &self.orders[k - 1];
            let parents: Vec<usize> = (0..b.len()).filter(|i| b[*i].order == k - 1).collect();
            if parents.is_empty() {
                // Orphaned: every branch of the order below was left off.
                pruned[4] += counts[k];
                continue;
            }
            let lengths: Vec<f64> = parents.iter().map(|i| b[*i].length).collect();
            let shares = share_out(counts[k], &lengths);
            for (pi, m) in parents.iter().zip(shares) {
                let mut phi = 90.0 + jitter(&mut rng, 30.0);
                let mut last: Option<f64> = None;
                for j in 0..m {
                    let p = &b[*pi];
                    let (lo, hi) = (0.15 * p.length, p.last_ring() - 0.05 * p.length);
                    let s = (lo + (hi - lo) * (f64::from(j) + 0.5 + jitter(&mut rng, 0.25)) / f64::from(m)).clamp(lo, hi);
                    let (at, tangent) = p.at_length(s);
                    let angle = (o.angle + jitter(&mut rng, self.spread)).clamp(ANGLE[0], 179.0);
                    let dir = turn(tangent, angle, phi);
                    phi += o.divergence + jitter(&mut rng, 10.0);
                    let want = o.length * (p.length - 0.6 * s);
                    if want < least {
                        pruned[0] += 1;
                        continue;
                    }
                    if last.is_some_and(|a| s - a < LEAST_GAP) {
                        pruned[1] += 1;
                        continue;
                    }
                    last = Some(s);
                    let (pts, len, cut) = self.trim((at, dir), want, least, k, (o.aim, o.pull), &mut probes);
                    trimmed += u32::from(cut);
                    b.push(Branch { order: k, parent: Some(*pi), at: s, length: len, points: pts, along: even(len, SEGMENTS[k] as usize), children: Vec::new(), radii: Vec::new(), weight: Vec::new() });
                    let id = b.len() - 1;
                    b[*pi].children.push(id);
                }
            }
        }
        // The pipe model: what each branch carries past each of its rings (its own foliage's
        // pipes and its children's), children before parents.
        let mut carried = vec![0.0f64; b.len()];
        for i in (0..b.len()).rev() {
            let segs = b[i].segments();
            let len = b[i].length;
            let mut w = Vec::with_capacity(segs);
            for r in 0..segs {
                let s = b[i].along[r];
                let own = PIPES.iter().filter(|f| *f * len > s).count() as f64;
                let kids: f64 = b[i].children.iter().filter(|c| b[**c].at > s).map(|c| carried[*c]).sum();
                w.push(own + kids);
            }
            carried[i] = w[0];
            b[i].weight = w;
        }
        // Radii: the trunk's at breast height is the one given; every child at most `INSIDE`
        // of what its parent's polygon holds where it leaves (thinned with all it carries).
        let pipe = self.pipe;
        let rel: Vec<Vec<f64>> = b.iter().map(|x| x.weight.iter().map(|w| root(*w, pipe)).collect()).collect();
        let breast = breast(h);
        b[0].radii = rel[0].clone();
        let scale = 0.5 * self.dbh / b[0].radius_at(breast);
        b[0].radii = rel[0].iter().map(|r| r * scale).collect();
        let mut factor = vec![1.0f64; b.len()];
        let mut clamped = 0u32;
        for i in 1..b.len() {
            let p = b[i].parent.unwrap_or(0);
            let want = factor[p] * scale * rel[i][0];
            let sides = f64::from(if b[p].order == 0 { trunk_sides } else { SIDES[b[p].order] });
            let q = (b[i].at + want).min(b[p].last_ring());
            let room = INSIDE * dmath::cos_f64(dmath::PI / sides) * b[p].radius_at(q);
            factor[i] = if want > room {
                clamped += 1;
                factor[p] * room / want
            } else {
                factor[p]
            };
            let f = factor[i] * scale;
            b[i].radii = rel[i].iter().map(|r| r * f).collect();
        }
        // Thin: a branch whose radius where it leaves is under the mesh's least ring is left off,
        // with everything on it; its pipes stay in its parent.
        let gone: Vec<bool> = b.iter().map(|x| x.parent.is_some() && x.radii[0] < MIN_RADIUS).collect();
        let (kept, thin) = without(b, gone);
        b = kept;
        pruned[2] = thin;
        // Bent: a branch whose bend could bring two of its rings nearer than the mesh keeps (a
        // triangle under the margin times the modeller's least) is left off, with everything on
        // it; its pipes stay in its parent ([`least_band_area`], its rings as they are built).
        let floor = BEND_MARGIN * f64::from(crate::mesh::MIN_TRIANGLE_AREA);
        let gone: Vec<bool> = b.iter().map(|x| x.parent.is_some() && least_band_area(&x.points, &x.radii, SIDES[x.order] as usize) < floor).collect();
        let (kept, bent) = without(b, gone);
        b = kept;
        pruned[3] = bent;
        // A ring further along a kept branch thinner than the least is built at it: its children
        // there were thinner still, and left off.
        let mut floored = 0u32;
        for r in b.iter_mut().flat_map(|x| x.radii.iter_mut()) {
            if *r < MIN_RADIUS {
                *r = MIN_RADIUS;
                floored += 1;
            }
        }
        Ok(Skeleton { branches: b, trimmed, clamped, floored, pruned, probes })
    }

    /// The skeleton's wood (each triangle's branch in `owners`) and cards, leaned and standing on
    /// the ground.
    fn mesh(&self, sk: &Skeleton) -> (Shape, Shape, [f64; 3]) {
        let mut lean_rng = Rng::named(self.seed, "tree/lean");
        let toward = 360.0 * f64::from(lean_rng.f32());
        let (sp, cp) = sin_cos(toward);
        let axis = [cp, 0.0, sp];
        let (sl, cl) = sin_cos(self.lean);
        let lean = |v: P| -> V3 {
            // Rodrigues: about `axis` through the base.
            let r = add(add(mul(v, cl), mul(cross(axis, v), sl)), mul(axis, dot(axis, v) * (1.0 - cl)));
            canon([r[0] as f32, r[1] as f32, r[2] as f32])
        };
        let mut wood = Shape::default();
        let foot = self.foot();
        let mut at_foot = [0.0; 3];
        for (i, br) in sk.branches.iter().enumerate() {
            if i == 0 {
                let (mean, widest, stump) = trunk_tube(&mut wood, br, &foot, &lean);
                at_foot = [mean, widest, stump];
            } else {
                // Its place among the branches before it that leave the same point (a whorl's).
                let k = br.parent.map_or(0, |p| sk.branches[p].children.iter().take_while(|c| **c != i).filter(|c| sk.branches[**c].at == br.at).count());
                tube(&mut wood, br, SIDES[br.order] as usize, { let x = k as f64 * PHASE; x - dmath::floor_f64(x) }, &lean);
            }
            wood.owners.resize(wood.tris.len(), i as u32);
        }
        let mut leaves = Shape::default();
        if let Some(l) = &self.leaves {
            cards(&mut leaves, self, sk, l, &lean);
        }
        // The foot is sunk so that the lean takes it no higher than the ground (its lowest ring
        // and the point on its axis, the trunk's first vertices). A low branch the lean (or its
        // droop) takes below the ground raises the tree by as much, so no branch is under it, but
        // for its foot's lowest ring, which stays on the ground (the trunk's first segment is the
        // longer for it).
        let below = foot.sides as usize + 1;
        let low = wood.positions.iter().skip(below).map(|p| p[1]).fold(0.0f32, f32::min);
        if low < 0.0 {
            for p in wood.positions.iter_mut().skip(below).chain(leaves.positions.iter_mut()) {
                *p = canon([p[0], p[1] - low, p[2]]);
            }
        }
        (wood, leaves, at_foot)
    }

    /// The trunk's foot: its sides, the flare's widening and height, the lobes and where they
    /// lie round it (by the seed's own stream, so the branches are as they were), and how far
    /// below the ground its lowest ring is set, `r tan(lean)`, `r` its widest there: the lean
    /// then takes its highest point to the ground and its lowest at most `2 r sin(lean)` below.
    fn foot(&self) -> Foot {
        let sides = self.trunk_sides();
        let mut rng = Rng::named(self.seed, "tree/flare");
        let pick = LOBES[0] + (rng.f32() * (LOBES[1] - LOBES[0] + 1) as f32) as u32;
        let lobes = if self.flare > 0.0 { pick.min(LOBES[1]).min(sides / 4) } else { 0 };
        let phase = 360.0 * f64::from(rng.f32());
        Foot { sides, flare: self.flare.max(0.0), height: self.flare_top(), lobes, phase, lean: self.lean }
    }

    /// The share the flare and its lobes add to the trunk's radius at `y` metres up, `θ` degrees
    /// round: `flare · (1 - y/height)³ · (1 + LOBE_DEPTH · cos(lobes · θ + phase))` below the
    /// flare's height (its slope and its bend meet the trunk's at the top), nothing above.
    pub fn flare_at(foot: &Foot, y: f64, theta: f64) -> f64 {
        if foot.flare <= 0.0 || foot.height <= 0.0 || y >= foot.height {
            return 0.0;
        }
        let u = 1.0 - (y / foot.height).max(0.0);
        let lobe = if foot.lobes > 0 { LOBE_DEPTH * sin_cos(f64::from(foot.lobes) * theta + foot.phase).1 } else { 0.0 };
        foot.flare * u * u * u * (1.0 + lobe)
    }

    /// Builds the tree. `max_work`: what is left of the build's work.
    pub fn build(&self, max_work: u64) -> Result<Built, TreeError> {
        let count = self.check(max_work)?;
        if crate::work::cancelled() {
            return Err(refuse("orders", true, crate::work::CANCELLED.to_string(), 0.0, 0.0));
        }
        let sk = self.grow()?;
        let (mut wood, leaves, [foot_radius, widest, stump_radius]) = self.mesh(&sk);
        // (Each triangle's branch is the tests' to ask of `mesh`, not handed over.)
        wood.owners.clear();
        let work = (wood.positions.len() + leaves.positions.len()) as u64 * WORK_VERTEX;
        let mut branches = [0u32; MAX_ORDERS + 1];
        for br in &sk.branches {
            branches[br.order] += 1;
        }
        let mut st = Stats { branches, pruned: sk.pruned, trimmed: sk.trimmed, clamped: sk.clamped, floored: sk.floored, cards: count.cards, ..Stats::default() };
        st.base_radius = widest;
        st.foot_radius = foot_radius;
        st.stump_radius = stump_radius;
        st.ground_radius = sk.branches[0].radii[0];
        st.breast_radius = sk.branches[0].radius_at(breast(self.height));
        let foot = self.foot();
        (st.trunk_sides, st.lobes) = (foot.sides, foot.lobes);
        let firsts = || sk.branches.iter().filter(|x| x.order == 1).map(|x| x.at);
        if branches[1] > 0 {
            st.lowest_branch = firsts().fold(f64::INFINITY, f64::min);
            st.leader = self.height - firsts().fold(0.0, f64::max);
        }
        st.least_radius = sk.branches.iter().flat_map(|x| x.radii.iter().copied()).fold(f64::INFINITY, f64::min);
        st.work = work + sk.probes * WORK_PROBE;
        held_to(&count, wood.triangle_count(), wood_of(branches, self.trunk()).1, st.work)?;
        Ok(Built { wood, leaves, stats: st })
    }
}

/// What was built held to what was counted before it, in every build (not only a debug one): the
/// wood is what its branches make and no more than the count said, and the work no more than the
/// count said. Past either, the count is wrong (the generator's fault) and the tree is refused by
/// name rather than handed over past a ceiling it declared.
fn held_to(count: &Count, wood: usize, made_of: usize, work: u64) -> Result<(), TreeError> {
    if wood != made_of || wood > count.wood_triangles {
        return Err(refuse("orders", true, format!("the tree built {wood} triangles of wood where its branches make {made_of} and its count said at most {}: the count is wrong", count.wood_triangles), wood as f64, count.wood_triangles as f64));
    }
    if work > count.work {
        return Err(refuse("orders", true, format!("the tree took {work} work units where its count said at most {}: the count is wrong", count.work), work as f64, count.work as f64));
    }
    Ok(())
}

/// The branches without those `gone` and everything on them (`gone` is propagated to children:
/// the branches are parents first), renumbered; and how many were left off.
fn without(b: Vec<Branch>, mut gone: Vec<bool>) -> (Vec<Branch>, u32) {
    for i in 1..b.len() {
        let p = b[i].parent.unwrap_or(0);
        gone[i] = gone[i] || gone[p];
    }
    let n = gone.iter().filter(|g| **g).count();
    if n == 0 {
        return (b, 0);
    }
    let mut id = vec![usize::MAX; b.len()];
    let mut kept = Vec::with_capacity(b.len() - n);
    for (i, x) in b.into_iter().enumerate() {
        if !gone[i] {
            id[i] = kept.len();
            kept.push(x);
        }
    }
    for x in &mut kept {
        x.parent = x.parent.map(|p| id[p]);
        x.children = x.children.iter().filter(|c| id[**c] != usize::MAX).map(|c| id[*c]).collect();
    }
    (kept, n as u32)
}

/// A branch as a closed tube: its rings (frames carried along it so they do not twist), each
/// starting `phase` of a side round, a cap at its base facing back, a point at its tip.
fn tube(s: &mut Shape, br: &Branch, n: usize, phase: f64, place: &dyn Fn(P) -> V3) {
    let segs = br.segments();
    let dir = |i: usize| unit(sub(br.points[i + 1], br.points[i]));
    let first = s.positions.len() as u32;
    let mut u = up_of(dir(0));
    for (i, r) in br.radii.iter().enumerate() {
        let t = if i == 0 { dir(0) } else { unit(add(dir(i - 1), dir(i))) };
        u = unit(sub(u, mul(t, dot(u, t))));
        let v = cross(t, u);
        for j in 0..n {
            let (sa, ca) = sin_cos(360.0 * (j as f64 + phase) / n as f64);
            s.positions.push(place(add(br.points[i], mul(add(mul(u, ca), mul(v, sa)), *r))));
        }
    }
    s.positions.push(place(br.points[segs]));
    let apex = s.positions.len() as u32 - 1;
    let ring = |i: usize, j: usize| first + (i * n + j % n) as u32;
    let mut tri = |t: [u32; 3]| {
        s.tris.push(t);
        s.tags.push(TAG_FACE);
    };
    for i in 0..segs - 1 {
        for j in 0..n {
            tri([ring(i, j), ring(i, j + 1), ring(i + 1, j + 1)]);
            tri([ring(i, j), ring(i + 1, j + 1), ring(i + 1, j)]);
        }
    }
    for j in 0..n {
        tri([ring(segs - 1, j), ring(segs - 1, j + 1), apex]);
    }
    for j in 1..n - 1 {
        tri([ring(0, 0), ring(0, j + 1), ring(0, j)]);
    }
    s.colors.resize(s.positions.len(), [1.0; 4]);
}

/// The trunk as a closed tube of `foot.sides`, its rings at `br.along`, each widened by the
/// flare ([`TreeSpec::flare_at`]) and its lowest sunk `r tan(lean)` (`r` the widest of it) so
/// that the lean takes its highest point to the ground; its foot's cap a fan from a point on its
/// axis there (the lobed ring is not convex), a point at its tip. Its first vertices are the
/// lowest ring's, then the axis point. Says the foot's mean and widest radius, and the mean
/// radius at [`STUMP`] (0 on a trunk that does not reach it).
fn trunk_tube(s: &mut Shape, br: &Branch, foot: &Foot, place: &dyn Fn(P) -> V3) -> (f64, f64, f64) {
    let n = foot.sides as usize;
    let segs = br.segments();
    let first = s.positions.len() as u32;
    let theta = |j: usize| 360.0 * j as f64 / n as f64;
    let radius = |i: usize, j: usize| br.radii[i] * (1.0 + TreeSpec::flare_at(foot, br.along[i], theta(j)));
    let widest = (0..n).map(|j| radius(0, j)).fold(0.0, f64::max);
    let mean = (0..n).map(|j| radius(0, j)).sum::<f64>() / n as f64;
    let (sl, cl) = sin_cos(foot.lean);
    let sink = if cl > 0.0 { widest * sl / cl } else { 0.0 };
    for (i, point) in br.points.iter().enumerate().take(segs) {
        let y = if i == 0 { -sink } else { point[1] };
        for j in 0..n {
            let (sa, ca) = sin_cos(theta(j));
            let r = radius(i, j);
            s.positions.push(place([r * ca, y, r * sa]));
        }
        if i == 0 {
            s.positions.push(place([0.0, -sink, 0.0]));
        }
    }
    // The mean radius at the stump's height as built: each ring's mean round its sides (the lobes'
    // cosines sum to nothing over them), linear between rings as the faces are, to the tip's point.
    let height = |i: usize| if i == 0 { -sink } else { br.points[i][1] };
    let ring_mean = |i: usize| if i < segs { (0..n).map(|j| radius(i, j)).sum::<f64>() / n as f64 } else { 0.0 };
    let stump = (0..segs)
        .find(|i| height(*i) <= STUMP && STUMP < height(i + 1))
        .map_or(0.0, |i| {
            let (y0, y1) = (height(i), height(i + 1));
            ring_mean(i) + (ring_mean(i + 1) - ring_mean(i)) * (STUMP - y0) / (y1 - y0)
        });
    let centre = first + n as u32;
    s.positions.push(place(br.points[segs]));
    let apex = s.positions.len() as u32 - 1;
    // (The lowest ring and the point on its axis come first, for the mesh's raise.)
    let ring = |i: usize, j: usize| first + (i * n + j % n) as u32 + u32::from(i > 0);
    let mut tri = |t: [u32; 3]| {
        s.tris.push(t);
        s.tags.push(TAG_FACE);
    };
    // (θ runs from +X toward +Z, the other way round from a branch's rings: the windings are
    // turned to match, so every face looks out.)
    for i in 0..segs - 1 {
        for j in 0..n {
            tri([ring(i, j), ring(i + 1, j + 1), ring(i, j + 1)]);
            tri([ring(i, j), ring(i + 1, j), ring(i + 1, j + 1)]);
        }
    }
    for j in 0..n {
        tri([ring(segs - 1, j), apex, ring(segs - 1, j + 1)]);
        tri([centre, ring(0, j), ring(0, j + 1)]);
    }
    s.colors.resize(s.positions.len(), [1.0; 4]);
    (mean, widest, stump)
}

/// Leaf cards along the last order's branches built (the trunk's crown, where none is), by the
/// same divergence: all of them, however many were pruned.
fn cards(s: &mut Shape, spec: &TreeSpec, sk: &Skeleton, l: &Leaves, place: &dyn Fn(P) -> V3) {
    let order = sk.branches.iter().map(|b| b.order).max().unwrap_or(0);
    let on: Vec<&Branch> = sk.branches.iter().filter(|b| b.order == order).collect();
    let divergence = if order == 0 { 137.5 } else { spec.orders[order - 1].divergence };
    let lengths: Vec<f64> = on.iter().map(|b| if order == 0 { spec.crown_depth } else { b.length }).collect();
    let mut rng = Rng::named(spec.seed, "tree/leaves");
    let half = 0.5 * l.size;
    // Sprays are shared over the branches, so only the tree's last spray can have fewer than
    // three cards (when the count is not a multiple of three).
    let mut left = l.cards;
    for (b, sprays) in on.iter().zip(share_out(l.cards.div_ceil(CARDS_A_SPRAY), &lengths)) {
        let (lo, span) = if order == 0 { ((b.length - spec.crown_depth) / b.length, spec.crown_depth / b.length) } else { (0.3, 0.7) };
        let mut phi = 360.0 * f64::from(rng.f32());
        for j in 0..sprays {
            let f = lo + span * (f64::from(j) + 0.5) / f64::from(sprays);
            let (p, t) = b.at_length(f * b.length);
            let out = turn(t, 90.0, phi);
            phi += divergence + jitter(&mut rng, 15.0);
            let centre = add(p, mul(out, 0.7 * half));
            // The spray's three normals: square to one another, their sum straight up, turned
            // round the vertical by the seed. Card `k` lies across the other two.
            let g = 360.0 * f64::from(rng.f32());
            let normals: [P; 3] = std::array::from_fn(|k| {
                let (sa, ca) = sin_cos(g + 120.0 * k as f64);
                [SIDE_OF_TRIAD * ca, UP_OF_TRIAD, SIDE_OF_TRIAD * sa]
            });
            for k in 0..CARDS_A_SPRAY.min(left) as usize {
                let (ea, eb) = (normals[(k + 1) % 3], normals[(k + 2) % 3]);
                let first = s.positions.len() as u32;
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    s.positions.push(place(add(centre, add(mul(ea, x * half), mul(eb, y * half)))));
                }
                for tr in [[first, first + 1, first + 2], [first, first + 2, first + 3]] {
                    s.tris.push(tr);
                    s.tags.push(TAG_FACE);
                }
            }
            left -= CARDS_A_SPRAY.min(left);
        }
    }
    s.colors.resize(s.positions.len(), [1.0; 4]);
}

#[cfg(test)]
mod tests;
