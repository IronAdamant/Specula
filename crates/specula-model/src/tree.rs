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
//! - **Leaves** are cards (docs/design/FOLIAGE.md: a quad of two triangles, cut by a
//!   code-made mask in the part's texture): a total count spread over the last order's branches
//!   by length, placed along each by the same divergence. Their stream is their own, so a tree
//!   bare and in leaf has the same wood.
//!
//! **Closed**: every branch is a closed tube (a capped base and a point at its tip) that starts
//! on its parent's axis, its radius at most 0.85 of what the parent's polygon holds there, so
//! its base lies inside its parent: the wood is a union of closed shells that cross, never meet
//! along a face, and has no open edge. (The simplest sound join: a collar or a boolean union
//! would cost more work for a junction no closer to closed.) Where the pipe rule would make a
//! child too thick for that, the child and everything it carries are made thinner together
//! (`clamped` in the stats), so the pipe rule holds inside every branch it carries.
//!
//! **Pruned, never opened** (found by the plan's soundness search: a 0.38 m tree whose
//! sub-millimetre branches started 16 µm apart, two tubes the finalize's 10 µm weld joined along
//! an edge): a branch below the trunk is left off, with everything it would carry, where it is
//! too small for the mesh to keep apart from its neighbours, by four rules counted in the
//! stats (`pruned`): **short**, its rule makes it shorter than [`LEAST_LENGTH`]; **crowded**, it
//! starts nearer than [`LEAST_GAP`] along its parent to the branch before it; **thin**, its
//! radius where it leaves is under [`MIN_RADIUS`]; **joined**, the finalize's weld, run on the
//! wood before it is handed over, would join its tube to another's along an edge (or close it
//! up in itself): the later of the two goes, and the wood is welded again, at most
//! [`MAX_PASSES`] times (search 3's random_524: twelve branches of one whorl, 0.36 mm thick,
//! leaving one point level, so every ring's top and bottom points were one point and two caps
//! shared their diagonal). The first two are applied as each order is placed, so the next
//! order is shared over the branches kept and the pipe rule counts only them; a thin or joined
//! twig's pipes stay in its parent. A ring further along a kept branch thinner than
//! [`MIN_RADIUS`] is built at it (`floored`). The trunk is never pruned: a tree whose trunk the
//! mesh could not hold, or would weld shut, is refused by name (`dbh`, `orders`).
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
/// The most branches of each order (a total, over all its parents).
pub const MAX_COUNT: [u32; MAX_ORDERS] = [64, 512, 1024];
/// The most leaf cards.
pub const MAX_CARDS: u32 = 4096;
/// The most triangles of one tree (wood and cards): under a part's 65,536, and what every count
/// inside [`MAX_COUNT`] and [`MAX_CARDS`] makes (54,854).
pub const MAX_TRIANGLES: usize = 60_000;
/// Segments along a branch, by order (0 is the trunk).
pub const SEGMENTS: [u32; MAX_ORDERS + 1] = [10, 6, 4, 3];
/// Sides of a branch's tube, by order.
pub const SIDES: [u32; MAX_ORDERS + 1] = [10, 6, 5, 4];
/// Where along each branch its own foliage is carried as pipes (shares of its length).
pub const PIPES: [f64; 4] = [0.4, 0.6, 0.8, 1.0];
/// A branch's base radius at most this share of what its parent's polygon holds there.
pub const INSIDE: f64 = 0.85;
/// How far past the envelope a branch may reach (a share of its radius there).
pub const SLACK: f64 = 1.1;
/// The finalize's weld, metres ([`crate::shape::Shape::finalize`]): points that round to one cell
/// of this grid are one point, so two points up to `√3` of it apart (17.3 µm) may be welded.
pub const WELD: f64 = 1e-5;
/// The mesh's least ring, metres: a branch whose radius where it leaves (by the pipe rule, after
/// the clamp into its parent) is under it is pruned, and a ring further along a branch that is
/// thinner is built at it (`floored`). Ten welds: a kept child's base lies inside its parent by
/// at least 0.15 of the parent's radius there, which is at least `MIN_RADIUS / 0.85`, so by
/// 17.6 µm, past what the weld can join; a ten-sided ring of it has its points 62 µm apart.
pub const MIN_RADIUS: f64 = 1e-4;
/// The least length of a branch below the trunk, metres, and the least share of the tree's
/// height (the larger holds): a branch its rule makes shorter is pruned. Its rings are then at
/// least 0.5 mm over six segments, 83 µm, apart.
pub const LEAST_LENGTH: [f64; 2] = [5e-4, 1e-3];
/// The least way along its parent between two branches' starts, metres (two of one whorl
/// leave at one point and are told apart by their angle around it): a branch closer to the one
/// before it on its parent is pruned. Ten welds: two siblings of one direction start this far
/// apart, so their rings are never welded into one.
pub const LEAST_GAP: f64 = 1e-4;
/// Below the crown's base, the envelope keeps its base radius for this share of the crown's
/// depth (a drooping branch's tip may hang so far).
pub const SKIRT: f64 = 0.35;
/// Work units ([`crate::work`]) for one vertex made and one envelope test.
pub const WORK_VERTEX: u64 = 400;
pub const WORK_PROBE: u64 = 60;
/// Work units for one vertex of the wood welded and its edges matched, once a pass.
pub const WORK_WELD: u64 = 400;
/// The most passes that leave off branches the weld would join (each after the first check):
/// past them the tree is refused.
pub const MAX_PASSES: u32 = 3;
/// The least and most of each number the recipe's `tree` takes (where its geometry breaks, or a
/// position no longer holds a recipe's step): height, trunk diameter, a crown's depth or
/// radius, a branching angle, a length share, the pipe exponent, the lean, a leaf card's side.
pub const HEIGHT: [f64; 2] = [0.05, 200.0];
pub const DBH: [f64; 2] = [0.001, 20.0];
pub const CROWN: [f64; 2] = [0.001, 200.0];
pub const ANGLE: [f64; 2] = [0.5, 175.0];
pub const LENGTH: [f64; 2] = [0.01, 1.5];
pub const PIPE: [f64; 2] = [1.5, 3.0];
pub const LEAN: [f64; 2] = [0.0, 45.0];
pub const LEAF: [f64; 2] = [0.005, 5.0];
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
}

impl Crown {
    pub const NAMES: [&'static str; 4] = ["ellipsoid", "dome", "cone", "column"];

    pub fn parse(s: &str) -> Option<Crown> {
        Some(match s {
            "ellipsoid" => Crown::Ellipsoid,
            "dome" => Crown::Dome,
            "cone" => Crown::Cone,
            "column" => Crown::Column,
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
    /// Degrees from straight up each segment turns toward, and by what share.
    pub aim: f64,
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
    /// Branches left off, with all they would have carried, by rule: short, crowded, thin,
    /// joined (the module's notes, "Pruned, never opened").
    pub pruned: [u32; 4],
    /// Branches the envelope shortened.
    pub trimmed: u32,
    /// Branches the pipe rule made too thick to start inside their parent, thinned.
    pub clamped: u32,
    /// Rings thinner than [`MIN_RADIUS`], built at it.
    pub floored: u32,
    /// The trunk's radius at its base and the thinnest ring's, metres.
    pub base_radius: f64,
    pub least_radius: f64,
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
    /// `SEGMENTS[order] + 1` points along it, the last its tip.
    pub points: Vec<P>,
    pub children: Vec<usize>,
    /// Ring radii, `SEGMENTS[order]` of them (the tip is a point).
    pub radii: Vec<f64>,
    /// Pipes it carries past each ring (relative, before scaling).
    pub weight: Vec<f64>,
}

impl Branch {
    fn segments(&self) -> usize {
        self.points.len() - 1
    }
    /// The point and direction `s` metres along.
    fn at_length(&self, s: f64) -> (P, P) {
        let n = self.segments();
        let k = (s / self.length * n as f64).clamp(0.0, n as f64 - 1e-9);
        let i = dmath::floor_f64(k) as usize;
        let f = k - i as f64;
        let (a, b) = (self.points[i], self.points[i + 1]);
        (add(a, mul(sub(b, a), f)), unit(sub(b, a)))
    }
    /// The tube's radius `s` metres along (rings linear between, to nothing at the tip).
    fn radius_at(&self, s: f64) -> f64 {
        let n = self.segments();
        let k = (s / self.length * n as f64).clamp(0.0, n as f64);
        let i = (dmath::floor_f64(k) as usize).min(n - 1);
        let f = k - i as f64;
        let next = if i + 1 < n { self.radii[i + 1] } else { 0.0 };
        self.radii[i] + (next - self.radii[i]) * f
    }
    /// The furthest along a child may leave: the start of the segment to the tip.
    fn last_ring(&self) -> f64 {
        self.length * (self.segments() as f64 - 1.0) / self.segments() as f64
    }
}

/// The skeleton: every branch, the trunk first, parents before children.
#[derive(Clone, Debug)]
pub(crate) struct Skeleton {
    pub branches: Vec<Branch>,
    pub trimmed: u32,
    pub clamped: u32,
    pub floored: u32,
    pub pruned: [u32; 3],
    pub probes: u64,
}

/// The vertices and triangles of the wood of so many branches by order (the trunk first): each
/// branch of `S` segments and `n` sides is `S·n + 1` vertices and `(S-1)·2n + n + (n-2)`
/// triangles.
pub fn wood_of(branches: [u32; MAX_ORDERS + 1]) -> (u64, usize) {
    let (mut vertices, mut triangles) = (0u64, 0usize);
    for k in 0..=MAX_ORDERS {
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

    /// What the tree will be, before it is built.
    pub fn count(&self) -> Count {
        let branches = self.counts();
        let (vertices, wood) = wood_of(branches);
        let mut probes = 0u64;
        for k in 1..=MAX_ORDERS {
            let s = SEGMENTS[k] as u64;
            probes += u64::from(branches[k]) * (u64::from(MARCH + BISECT) + (s + 1) * u64::from(BISECT + 1));
        }
        let cards = self.leaves.as_ref().map_or(0, |l| l.cards);
        let card_vertices = 4 * u64::from(cards);
        // (The wood and cards are made, and the wood welded, once a pass: at most `MAX_PASSES + 1`.)
        let pass = (vertices + card_vertices) * WORK_VERTEX + vertices * WORK_WELD;
        Count { branches, vertices, wood_triangles: wood, cards, card_triangles: 2 * cards as usize, work: pass * u64::from(MAX_PASSES + 1) + probes * WORK_PROBE }
    }

    /// The tree's numbers checked: what the geometry needs, and the ceilings.
    pub fn check(&self, max_work: u64) -> Result<Count, TreeError> {
        let pos = |field: &'static str, v: f64| if v > 0.0 && v.is_finite() { Ok(()) } else { Err(refuse(field, false, format!("{field} is {v}: it must be above zero"), v, 0.0)) };
        pos("height", self.height)?;
        pos("dbh", self.dbh)?;
        pos("crown_depth", self.crown_depth)?;
        pos("crown_radius", self.crown_radius)?;
        // The trunk is never pruned: it must be a tube the mesh holds.
        if 0.5 * self.dbh < MIN_RADIUS {
            return Err(refuse("dbh", false, format!("a trunk {} m across is thinner than the mesh's least ring ({MIN_RADIUS} m in radius): give dbh at least {} m", self.dbh, 2.0 * MIN_RADIUS), self.dbh, 2.0 * MIN_RADIUS));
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
            if o.whorl == 0 {
                return Err(refuse("orders", false, format!("order {} has whorls of 0", k + 1), 0.0, 1.0));
            }
        }
        if let Some(l) = &self.leaves {
            if l.cards > MAX_CARDS {
                return Err(refuse("leaves", true, format!("{} leaf cards; at most {MAX_CARDS}", l.cards), f64::from(l.cards), f64::from(MAX_CARDS)));
            }
            pos("leaves", l.size)?;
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

    /// The points of a branch from `start` along `dir`, `length` long, turning toward `aim`.
    fn path(&self, start: P, dir: P, length: f64, order: usize, o: &Order) -> Vec<P> {
        let segs = SEGMENTS[order] as usize;
        let step = length / segs as f64;
        // The direction it turns toward: its own azimuth, `aim` degrees from straight up.
        let flat = [dir[0], 0.0, dir[2]];
        let flat = if dot(flat, flat) > 1e-18 { unit(flat) } else { [1.0, 0.0, 0.0] };
        let (sa, ca) = sin_cos(o.aim);
        let target = add(mul(UP, ca), mul(flat, sa));
        let mut d = dir;
        let mut p = start;
        let mut out = Vec::with_capacity(segs + 1);
        out.push(p);
        for _ in 0..segs {
            p = add(p, mul(d, step));
            out.push(p);
            d = unit(add(mul(d, 1.0 - o.pull), mul(target, o.pull)));
        }
        out
    }

    /// The branch's points, shortened (by halving) until every point past its start is inside
    /// the envelope; `None` if it was not shortened.
    fn trim(&self, (start, dir): (P, P), length: f64, least: f64, order: usize, o: &Order, probes: &mut u64) -> (Vec<P>, f64, bool) {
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
        let trunk_pts: Vec<P> = (0..=SEGMENTS[0]).map(|i| [0.0, h * f64::from(i) / f64::from(SEGMENTS[0]), 0.0]).collect();
        let mut b = vec![Branch { order: 0, parent: None, at: 0.0, length: h, points: trunk_pts, children: Vec::new(), radii: Vec::new(), weight: Vec::new() }];
        let (mut trimmed, mut probes) = (0u32, 0u64);
        let least = (LEAST_LENGTH[1] * h).max(LEAST_LENGTH[0]);
        // Left off by rule: short, crowded, thin (the module's notes).
        let mut pruned = [0u32; 3];
        // The first order on the trunk, from the crown's base (or 0.8 of the height, for a
        // crown shallower than that leaves) to below the trunk's last segment.
        if counts[1] > 0 {
            // The last kept branch's start (a whorl's branches share one).
            let mut last: Option<f64> = None;
            let o = &self.orders[0];
            let top = 0.88 * h;
            let base = (h - self.crown_depth).min(0.8 * h).max(0.02 * h);
            let whorl = o.whorl.min(counts[1]);
            let nodes = counts[1].div_ceil(whorl);
            let mut phi0 = 360.0 * f64::from(rng.f32());
            let mut made = 0;
            for j in 0..nodes {
                let gap = (top - base) / f64::from(nodes);
                let y = (base + gap * (f64::from(j) + 0.5 + jitter(&mut rng, 0.25))).clamp(base, top);
                let t = if top > base { (y - base) / (top - base) } else { 0.0 };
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
                    let (pts, len, cut) = self.trim((start, dir), want, least, 1, o, &mut probes);
                    trimmed += u32::from(cut);
                    b.push(Branch { order: 1, parent: Some(0), at: y, length: len, points: pts, children: Vec::new(), radii: Vec::new(), weight: Vec::new() });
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
                    let (pts, len, cut) = self.trim((at, dir), want, least, k, o, &mut probes);
                    trimmed += u32::from(cut);
                    b.push(Branch { order: k, parent: Some(*pi), at: s, length: len, points: pts, children: Vec::new(), radii: Vec::new(), weight: Vec::new() });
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
                let s = len * r as f64 / segs as f64;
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
        let breast = 1.3f64.min(h / 3.0);
        b[0].radii = rel[0].clone();
        let scale = 0.5 * self.dbh / b[0].radius_at(breast);
        b[0].radii = rel[0].iter().map(|r| r * scale).collect();
        let mut factor = vec![1.0f64; b.len()];
        let mut clamped = 0u32;
        for i in 1..b.len() {
            let p = b[i].parent.unwrap_or(0);
            let want = factor[p] * scale * rel[i][0];
            let sides = f64::from(SIDES[b[p].order]);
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
    fn mesh(&self, sk: &Skeleton) -> (Shape, Shape) {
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
        for (i, br) in sk.branches.iter().enumerate() {
            tube(&mut wood, br, SIDES[br.order] as usize, &lean);
            wood.owners.resize(wood.tris.len(), i as u32);
        }
        let mut leaves = Shape::default();
        if let Some(l) = &self.leaves {
            cards(&mut leaves, self, sk, l, &lean);
        }
        // The lean takes the trunk's base ring (and a low branch of a wide crown) below the
        // ground: the tree is raised by its wood's lowest point, so it stands on the ground.
        let low = wood.positions.iter().map(|p| p[1]).fold(0.0f32, f32::min);
        if low < 0.0 {
            for p in wood.positions.iter_mut().chain(leaves.positions.iter_mut()) {
                *p = canon([p[0], p[1] - low, p[2]]);
            }
        }
        (wood, leaves)
    }

    /// Builds the tree. `max_work`: what is left of the build's work.
    pub fn build(&self, max_work: u64) -> Result<Built, TreeError> {
        let count = self.check(max_work)?;
        if crate::work::cancelled() {
            return Err(refuse("orders", true, crate::work::CANCELLED.to_string(), 0.0, 0.0));
        }
        let mut sk = self.grow()?;
        // Joined: the finalize's weld is run on the wood, and a branch it would join to another
        // (or close up in itself) is left off with what it carries, the later of the two, until
        // none is; the trunk never is.
        let (mut work, mut joined) = (0u64, 0u32);
        let mut pass = 0u32;
        let (wood, leaves) = loop {
            let (mut wood, leaves) = self.mesh(&sk);
            work += (wood.positions.len() + leaves.positions.len()) as u64 * WORK_VERTEX + wood.positions.len() as u64 * WORK_WELD;
            let bad = welded_together(&wood);
            if bad.is_empty() {
                wood.owners.clear();
                break (wood, leaves);
            }
            pass += 1;
            if bad[0] == 0 || pass > MAX_PASSES {
                return Err(refuse("orders", false, format!("the trunk's own tube would be welded shut by the mesh's {WELD} m weld, or branches still were after {MAX_PASSES} prunings: give a thicker trunk (dbh) or fewer branches"), f64::from(pass), f64::from(MAX_PASSES)));
            }
            let mut gone = vec![false; sk.branches.len()];
            for i in bad {
                gone[i] = true;
            }
            let (kept, n) = without(std::mem::take(&mut sk.branches), gone);
            sk.branches = kept;
            joined += n;
        };
        let mut branches = [0u32; MAX_ORDERS + 1];
        for br in &sk.branches {
            branches[br.order] += 1;
        }
        let pruned = [sk.pruned[0], sk.pruned[1], sk.pruned[2], joined];
        let mut st = Stats { branches, pruned, trimmed: sk.trimmed, clamped: sk.clamped, floored: sk.floored, cards: count.cards, ..Stats::default() };
        st.base_radius = sk.branches[0].radii[0];
        st.least_radius = sk.branches.iter().flat_map(|x| x.radii.iter().copied()).fold(f64::INFINITY, f64::min);
        st.work = work + sk.probes * WORK_PROBE;
        debug_assert_eq!(wood.triangle_count(), wood_of(branches).1);
        debug_assert!(wood.triangle_count() <= count.wood_triangles);
        debug_assert!(st.work <= count.work);
        Ok(Built { wood, leaves, stats: st })
    }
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

/// The branches (by index, ascending) the finalize's weld would join to another along an edge, or
/// close up in themselves: the wood welded as the finalize does ([`WELD`]), each edge that is not
/// matched by exactly one edge back laid on the latest branch whose triangles use it. `wood`
/// carries each triangle's branch in `owners`.
fn welded_together(wood: &Shape) -> Vec<usize> {
    let mut w = wood.clone();
    w.weld(WELD as f32);
    // Every directed edge with its branch, sorted: an edge's uses are one run of the list.
    let mut edges: Vec<(u32, u32, u32)> = Vec::with_capacity(3 * w.tris.len());
    for (t, o) in w.tris.iter().zip(&w.owners) {
        for k in 0..3 {
            edges.push((t[k], t[(k + 1) % 3], *o));
        }
    }
    edges.sort_unstable();
    let uses = |a: u32, b: u32| {
        let lo = edges.partition_point(|e| (e.0, e.1) < (a, b));
        let hi = edges.partition_point(|e| (e.0, e.1) <= (a, b));
        &edges[lo..hi]
    };
    let mut bad = Vec::new();
    let mut i = 0;
    while i < edges.len() {
        let (a, b) = (edges[i].0, edges[i].1);
        let on = uses(a, b);
        let back = uses(b, a);
        if on.len() != 1 || back.len() != 1 {
            bad.push(on.iter().chain(back).map(|e| e.2).max().unwrap_or(0) as usize);
        }
        i += on.len();
    }
    bad.sort_unstable();
    bad.dedup();
    bad
}
/// A branch as a closed tube: its rings (frames carried along it so they do not twist), a cap
/// at its base facing back, a point at its tip.
fn tube(s: &mut Shape, br: &Branch, n: usize, place: &dyn Fn(P) -> V3) {
    let segs = br.segments();
    let dir = |i: usize| unit(sub(br.points[i + 1], br.points[i]));
    let first = s.positions.len() as u32;
    let mut u = up_of(dir(0));
    for (i, r) in br.radii.iter().enumerate() {
        let t = if i == 0 { dir(0) } else { unit(add(dir(i - 1), dir(i))) };
        u = unit(sub(u, mul(t, dot(u, t))));
        let v = cross(t, u);
        for j in 0..n {
            let (sa, ca) = sin_cos(360.0 * j as f64 / n as f64);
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

/// Leaf cards along the last order's branches built (the trunk's crown, where none is), by the
/// same divergence: all of them, however many were pruned.
fn cards(s: &mut Shape, spec: &TreeSpec, sk: &Skeleton, l: &Leaves, place: &dyn Fn(P) -> V3) {
    let order = sk.branches.iter().map(|b| b.order).max().unwrap_or(0);
    let on: Vec<&Branch> = sk.branches.iter().filter(|b| b.order == order).collect();
    let divergence = if order == 0 { 137.5 } else { spec.orders[order - 1].divergence };
    let lengths: Vec<f64> = on.iter().map(|b| if order == 0 { spec.crown_depth } else { b.length }).collect();
    let mut rng = Rng::named(spec.seed, "tree/leaves");
    let half = 0.5 * l.size;
    for (b, m) in on.iter().zip(share_out(l.cards, &lengths)) {
        let (lo, span) = if order == 0 { ((b.length - spec.crown_depth) / b.length, spec.crown_depth / b.length) } else { (0.3, 0.7) };
        let mut phi = 360.0 * f64::from(rng.f32());
        for j in 0..m {
            let f = lo + span * (f64::from(j) + 0.5) / f64::from(m);
            let (p, t) = b.at_length(f * b.length);
            let out = turn(t, 90.0, phi);
            phi += divergence + jitter(&mut rng, 15.0);
            let centre = add(p, mul(out, 0.7 * half));
            let (sg, cg) = sin_cos(360.0 * f64::from(rng.f32()));
            let ea = add(mul(t, cg), mul(out, sg));
            let eb = add(mul(t, -sg), mul(out, cg));
            let first = s.positions.len() as u32;
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                s.positions.push(place(add(centre, add(mul(ea, x * half), mul(eb, y * half)))));
            }
            for tr in [[first, first + 1, first + 2], [first, first + 2, first + 3]] {
                s.tris.push(tr);
                s.tags.push(TAG_FACE);
            }
        }
    }
    s.colors.resize(s.positions.len(), [1.0; 4]);
}

#[cfg(test)]
mod tests;
