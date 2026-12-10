//! A plan's data: what a body's feature nodes come from (FABRICA, "Features at the nodes",
//! section 2, "What the plan declares"; build item 3). A plan declares its symmetry (none, a mirror,
//! or an n-fold turn), its digit chains and its features, with their numbers and the orders their
//! points keep; [`emit`] makes the nodes from that data alone. Nothing here names a part of any
//! body, assumes two sides, a count of digits or of joints: the human plan's data is in `homo`
//! ([`crate::homo::plan`]), and a creature's plan is the same types with other data.
//!
//! What [`vinculum`] keeps of it is only what a node holds: its name, its parent by name, its kind,
//! its numbers, its twin as the plan paired it, its target and whether it is in numbers only. The
//! twins this module emits are checked against the declared symmetry ([`twins_hold`]): each pair is
//! the reflection, or the turn, of the other in asked point and direction within [`twin_bound`]
//! times its lever, and a twin bone's frame must be its partner's image (FABRICA, build item 3's
//! rule for symmetry).

use super::sectio::{frame, Skeleton, SkeletonBone};
use super::vinculum::{self, mirror_twin, name_ok, Asked, Bad, Kind, NoTwin, Node, Number, Sexes, Target, Twin, MAX_NODES, MAX_NUMBERS};
use crate::dmath;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// At most this many features in a plan.
pub const MAX_FEATURES: usize = 256;
/// A feature has 1 to this many points.
pub const MAX_POINTS: usize = 64;
/// At most this many digit chains in a plan.
pub const MAX_CHAINS: usize = 64;
/// A chain has 1 to this many digits.
pub const MAX_DIGITS: usize = 32;
/// A digit has 1 to this many joints.
pub const MAX_JOINTS: usize = 16;
/// A turn's order: 2 to this many.
pub const MAX_TURN: usize = 32;
/// At most this many orders in a plan, each of 2 to [`MAX_ORDER_NAMES`] names.
pub const MAX_ORDERS: usize = 64;
/// The most names an order lists.
pub const MAX_ORDER_NAMES: usize = 64;
/// The absolute part of [`twin_bound`], metres: far below any feature's size.
pub const TWIN_FLOOR: f64 = 1.0e-6;
/// Half an `f32` step relative to the value, 2^-24: a coordinate stored in `f32` from an exact
/// value is within this of it times its magnitude, so a stored point `x` is within
/// `2^-24 |x|` of the exact (Euclidean).
pub const F32_HALF_STEP: f64 = 5.960_464_477_539_063e-8;
/// The multiple of `2^-24` in [`twin_bound`], counted. A bone's frame is made from three `f32`
/// stores: its head, its tail and its side. Comparing a twin bone with its partner's image, each
/// end carries one store's error per bone; the direction `(tail − head) / L` and the side and
/// across made from it carry, measured at one bone length, at most twice the ends' (the
/// normalisation) and one more for the side's own store: 1 + 2·2 + 1 = 6 units of
/// `2^-24 ρ` per compared quantity, ρ the larger end's magnitude of each bone (summed over the
/// two). The `f64` work (the image, the normalisations, the cross product: under 40 operations of
/// `2^-53` each) is under `2^-47 ρ`, counted as one more unit: 7, rounded up to 8. The assumption
/// is stated: a twin bone's ends and side are the exact image stored in `f32` (computed in `f64`
/// or better), not an image worked in `f32` arithmetic.
pub const TWIN_ULPS: f64 = 8.0;

/// How far a twin bone's ends, and its axes measured at one bone length, may lie from its
/// partner's image under the plan's symmetry, for bones whose larger ends' magnitudes sum to
/// `magnitude` metres: `TWIN_FLOOR + TWIN_ULPS · 2^-24 · magnitude`. A twin node's bound is this
/// times its lever ([`twins_hold`]).
pub fn twin_bound(magnitude: f64) -> f64 {
    TWIN_FLOOR + TWIN_ULPS * F32_HALF_STEP * magnitude
}

/// Why a twin bone's frame is not its partner's image ([`Refused::Frame`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameWhy {
    /// One of the two bones declares no side: its frame fell back to a world axis, which no turn
    /// carries (under a turn this is refused whatever the measure).
    NoSide,
    /// Both declare a side and the frames are not images within the bound.
    NotImage,
}

/// What a plan's twins are made by.
#[derive(Clone, Debug, PartialEq)]
pub enum Symmetry {
    /// No twins: a twinned feature or chain is refused.
    None,
    /// A mirror in the plane through the model's origin square to `normal` (the model's frame).
    /// Names pair by the ending of one word: a word ending `sides[0]` has its twin's ending
    /// `sides[1]` (at most one sided word in a name). A twinned feature hangs from a bone whose
    /// name ends `sides[0]` (its twin on the other side's bone), or is itself named with that
    /// ending on a bone in the plane (its twin on the same bone, made by [`mirror_twin`]).
    Mirror { normal: [f64; 3], sides: [String; 2] },
    /// An n-fold turn about the line through the model's origin along `axis`, n = `words.len()`:
    /// the bone whose name ends `words[k]` is the first's turned by k/n of a whole turn (right
    /// hand about `axis`). A twinned feature hangs from a bone ending `words[0]`; its copies are the
    /// plan's own numbers on the turned bones, each paired with the first.
    Turn { axis: [f64; 3], words: Vec<String> },
}

/// One point of a feature, or one joint of a digit: a child node's numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// One word, the node name's last.
    pub name: String,
    /// [`Kind::Place`] or [`Kind::Extreme`] (a child asks a ray).
    pub kind: Kind,
    /// Bone lengths along the bone from its parent's asked point.
    pub t: f64,
    /// Toward the bone's side and across, metres, in the frame of the bone the chain hangs from.
    pub offset: [f64; 2],
    /// The ray's direction in that frame.
    pub direction: [f64; 3],
    pub numbers: Vec<Number>,
}

/// A named feature: points hanging from one parent node.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    /// One word, the node names' second.
    pub name: String,
    /// The node every point hangs from, by name (a node of the body's list or emitted earlier).
    pub parent: String,
    pub target: Target,
    /// 1 to [`MAX_POINTS`], in order (the nodes view's feature links).
    pub points: Vec<Point>,
    /// The feature's own numbers: carried by its first point's node, before that point's own.
    pub numbers: Vec<Number>,
    pub numbers_only: bool,
    /// Whether the plan's symmetry gives it twins.
    pub twinned: bool,
}

/// One digit of a chain: its joints in order, each hanging from the one before.
#[derive(Clone, Debug, PartialEq)]
pub struct Digit {
    /// One word, the node names' second.
    pub name: String,
    /// 1 to [`MAX_JOINTS`].
    pub joints: Vec<Point>,
}

/// A named chain of digits on a named parent node.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    /// One word: the chain's name in a refusal (not part of a node's name).
    pub name: String,
    /// The node each digit's first joint hangs from, by name.
    pub parent: String,
    pub target: Target,
    /// 1 to [`MAX_DIGITS`].
    pub digits: Vec<Digit>,
    /// The chain's numbers: carried by its first digit's first joint.
    pub numbers: Vec<Number>,
    pub numbers_only: bool,
    pub twinned: bool,
}

/// A validity relation: the named nodes' asked points rise strictly along `axis` in list order.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub axis: [f64; 3],
    pub names: Vec<String>,
}

/// A plan's data.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub symmetry: Symmetry,
    pub chains: Vec<Chain>,
    pub features: Vec<Feature>,
    pub orders: Vec<Order>,
    /// Whose rows of a sample the plan's numbers are to be of: the person's sex (FABRICA section
    /// 11). A number with a sample of the other sex's rows is refused unless an
    /// [`vinculum::Extension`] says so ([`vinculum::Bad::OtherRows`]). `None` for a plan of no sex
    /// (a creature's): the rows are not compared.
    pub rows: Option<Sexes>,
}

/// Why a plan made no nodes.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A count out of its range: what (`features`, `points`, `chains`, `digits`, `joints`,
    /// `turn`, `orders`, `order_names`, `numbers`), which item (`None` for the plan), the count and
    /// the range.
    Count { what: &'static str, index: Option<usize>, count: usize, least: usize, most: usize },
    /// The emitted nodes with the body's would pass [`MAX_NODES`]: refused, never cut.
    TooManyNodes { count: usize, limit: usize },
    /// A mirror's normal or a turn's axis of no length or not finite.
    Normal { normal: [f64; 3] },
    /// A symmetry's words: empty, not a word, or two the same.
    Words,
    /// A name out of the grammar ([`name_ok`]), or a component that is not one word.
    Name { name: String },
    /// Two nodes share a name.
    Duplicate { name: String },
    /// `of` (a feature or chain, or a twin's node) hangs from `parent`, which no node earlier has,
    /// or which asks a distance (a parent gives a point).
    NoParent { of: String, parent: String },
    /// A point that is neither a place nor an extreme (a child asks a ray).
    Kind { name: String, kind: Kind },
    /// Twinned, but the plan declares no symmetry, or the name carries no word the symmetry pairs
    /// (or more than one sided word).
    Unpaired { name: String },
    /// The twin's bone is not in the skeleton.
    NoTwinBone { node: String, bone: String },
    /// [`mirror_twin`] made none.
    Twin { node: String, why: NoTwin },
    /// A pair is not the declared symmetry's image: the node, its twin, the measured distances
    /// of its asked point (metres) and its direction from the image, and the two bounds
    /// ([`twins_hold`]).
    Symmetry { node: String, twin: String, point: f64, direction: f64, point_bound: f64, direction_bound: f64 },
    /// A name an order lists is no node with an asked point.
    NoNode { order: usize, name: String },
    /// Order `order` fails: `above` is not above `below` along its axis; both measured heights
    /// along the axis, metres (a tie is refused).
    Order { order: usize, below: String, above: String, below_at: f64, above_at: f64 },
    /// `twin_bone`'s frame is not the image of `bone`'s under the plan's symmetry (FABRICA, build
    /// item 3's rule): the farther end's distance from its image (metres), the axes' (side and
    /// across) at one bone length (metres), and the bound both are held to.
    Frame { bone: String, twin_bone: String, why: FrameWhy, ends: f64, axes: f64, bound: f64 },
    /// A twinned item declared with the symmetry's other word (`word`), not its first: declare it
    /// on the first side and its twins are made.
    SecondSide { name: String, word: String },
    /// A point's node fails a check of the node type ([`vinculum::Bad`]): its numbers, reach or
    /// direction.
    Point { name: String, bad: Bad },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Count { what, index, count, least, most } => write!(f, "{count} {what} (item {index:?}): {least} to {most} are allowed"),
            Refused::TooManyNodes { count, limit } => write!(f, "the plan's nodes with the body's are {count}, past the ceiling of {limit}: refused, never cut"),
            Refused::Normal { normal } => write!(f, "the symmetry's normal or axis {normal:?} has no length"),
            Refused::Words => write!(f, "the symmetry's words must be distinct words"),
            Refused::Name { name } => write!(f, "'{name}' is not a node name of words"),
            Refused::Duplicate { name } => write!(f, "two nodes are named '{name}'"),
            Refused::NoParent { of, parent } => write!(f, "'{of}' hangs from '{parent}', which no earlier node is or which gives no point"),
            Refused::Kind { name, kind } => write!(f, "'{name}' is a {kind:?}: a child is a place or an extreme"),
            Refused::Unpaired { name } => write!(f, "'{name}' is twinned, but the plan's symmetry pairs none of its words"),
            Refused::NoTwinBone { node, bone } => write!(f, "'{node}''s twin is on '{bone}', which the skeleton has not"),
            Refused::Twin { node, why } => write!(f, "'{node}' has no mirror twin: {why:?}"),
            Refused::Symmetry { node, twin, point, direction, point_bound, direction_bound } => write!(f, "'{node}' is not the image of its twin '{twin}' under the plan's symmetry: {point:e} m in point (bound {point_bound:e}), {direction:e} in direction (bound {direction_bound:e})"),
            Refused::NoNode { order, name } => write!(f, "order {order} lists '{name}', no node with an asked point"),
            Refused::Order { order, below, above, below_at, above_at } => write!(f, "order {order}: '{above}' at {above_at:e} m is not above '{below}' at {below_at:e} m"),
            Refused::Frame { bone, twin_bone, why: FrameWhy::NoSide, ends, axes, bound } => write!(f, "'{twin_bone}' cannot carry the twins of '{bone}': one of them declares no side, so its frame fell back to a world axis and is not the symmetry's image (ends {ends:e} m, axes {axes:e} m, bound {bound:e}); declare each side as the other's image"),
            Refused::Frame { bone, twin_bone, why: FrameWhy::NotImage, ends, axes, bound } => write!(f, "'{twin_bone}''s frame is not the image of '{bone}''s under the plan's symmetry: ends {ends:e} m, axes {axes:e} m at one bone length, bound {bound:e}"),
            Refused::SecondSide { name, word } => write!(f, "'{name}' is twinned but declared with the symmetry's word '{word}': declare it with the first word, and its twins are made"),
            Refused::Point { name, bad } => write!(f, "'{name}': {bad}"),
        }
    }
}

/// The seeded faults (tests only): each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// A mirror twin emitted with its node's numbers unreflected.
    unreflected: bool,
    /// A turned twin paired with the node declared before its own.
    wrong_partner: bool,
    /// A mirror twin emitted with its numbers table cleared (review 12's seed S2).
    cleared_numbers: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { unreflected: false, wrong_partner: false, cleared_numbers: false }) };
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

fn word(w: &str) -> bool {
    !w.is_empty() && w.len() <= vinculum::MAX_NAME && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f64; 3]) -> Result<[f64; 3], Refused> {
    let n = dot(v, v).sqrt();
    if !n.is_finite() || n == 0.0 {
        return Err(Refused::Normal { normal: v });
    }
    Ok(v.map(|x| x / n))
}

fn count(what: &'static str, index: Option<usize>, count: usize, least: usize, most: usize) -> Result<(), Refused> {
    if count < least || count > most {
        return Err(Refused::Count { what, index, count, least, most });
    }
    Ok(())
}

/// How many copies of a twinned item the symmetry makes (itself included).
fn copies(sym: &Symmetry, twinned: bool, name: &str) -> Result<usize, Refused> {
    Ok(match (sym, twinned) {
        (_, false) => 1,
        (Symmetry::None, true) => return Err(Refused::Unpaired { name: name.to_owned() }),
        (Symmetry::Mirror { .. }, true) => 2,
        (Symmetry::Turn { words, .. }, true) => words.len(),
    })
}

/// The symmetry's checks: its normal or axis, its words.
fn symmetry_ok(sym: &Symmetry) -> Result<(), Refused> {
    let words: &[String] = match sym {
        Symmetry::None => return Ok(()),
        Symmetry::Mirror { normal, sides } => {
            unit(*normal)?;
            sides
        }
        Symmetry::Turn { axis, words } => {
            unit(*axis)?;
            count("turn", None, words.len(), 2, MAX_TURN)?;
            words
        }
    };
    let distinct = words.iter().enumerate().all(|(i, w)| word(w) && !words[..i].contains(w));
    if !distinct {
        return Err(Refused::Words);
    }
    Ok(())
}

/// The name of `name`'s `k`-th image (k ≥ 1) under `sym`: a mirror's sided word turned to the
/// other side (any word; at most one sided word, else `None`), a turn's first word's ending
/// `words[0]` turned to `words[k]`. `None` where no word pairs.
fn image(sym: &Symmetry, name: &str, k: usize) -> Option<String> {
    let mut parts: Vec<String> = name.split('.').map(str::to_owned).collect();
    match sym {
        Symmetry::None => None,
        Symmetry::Mirror { sides, .. } => {
            let sided = |w: &String| sides.iter().any(|s| w.len() > s.len() && w.ends_with(s.as_str()));
            if parts.iter().filter(|w| sided(w)).count() != 1 {
                return None;
            }
            let w = parts.iter_mut().find(|w| w.len() > sides[0].len() && w.ends_with(sides[0].as_str()))?;
            w.truncate(w.len() - sides[0].len());
            w.push_str(&sides[1]);
            Some(parts.join("."))
        }
        Symmetry::Turn { words, .. } => {
            let first = parts.first_mut()?;
            if !(first.len() > words[0].len() && first.ends_with(words[0].as_str())) {
                return None;
            }
            first.truncate(first.len() - words[0].len());
            first.push_str(&words[k]);
            Some(parts.join("."))
        }
    }
}

/// The symmetry's word other than its first that `name` is declared with, if any: a mirror's
/// second side in any word, a turn's later word at the end of the first word.
fn second_side(sym: &Symmetry, name: &str) -> Option<String> {
    let ends = |w: &str, s: &str| w.len() > s.len() && w.ends_with(s);
    match sym {
        Symmetry::None => None,
        Symmetry::Mirror { sides, .. } => name.split('.').any(|w| ends(w, &sides[1])).then(|| sides[1].clone()),
        Symmetry::Turn { words, .. } => {
            let first = name.split('.').next()?;
            words[1..].iter().find(|w| ends(first, w)).cloned()
        }
    }
}

/// A linear map of the model's frame.
type Map = Box<dyn Fn([f64; 3]) -> [f64; 3]>;

/// The symmetry's map taking a partner to its twin `steps` turns on (a mirror's reflection for any
/// `steps`), on vectors through the model's origin, and its determinant's sign. `None` for no
/// symmetry.
fn symmetry_map(sym: &Symmetry, steps: usize) -> Result<Option<(Map, f64)>, Refused> {
    Ok(match sym {
        Symmetry::None => None,
        Symmetry::Mirror { normal, .. } => {
            let m = unit(*normal)?;
            Some((
                Box::new(move |v: [f64; 3]| {
                    let k = dot(m, v);
                    [0, 1, 2].map(|i| v[i] - 2.0 * m[i] * k)
                }),
                -1.0,
            ))
        }
        Symmetry::Turn { axis, words } => {
            let a = unit(*axis)?;
            let (sin, cos) = dmath::sin_cos_deg(360.0 * steps as f64 / words.len() as f64);
            Some((
                Box::new(move |v: [f64; 3]| {
                    let c = [a[1] * v[2] - a[2] * v[1], a[2] * v[0] - a[0] * v[2], a[0] * v[1] - a[1] * v[0]];
                    let k = dot(a, v) * (1.0 - cos);
                    [0, 1, 2].map(|i| v[i] * cos + c[i] * sin + a[i] * k)
                }),
                1.0,
            ))
        }
    })
}

fn far(x: [f64; 3], y: [f64; 3]) -> f64 {
    let d = [0, 1, 2].map(|i| x[i] - y[i]);
    dot(d, d).sqrt()
}

/// A bone's length and the larger of its ends' magnitudes.
fn size(b: &SkeletonBone) -> (f64, f64) {
    let (h, t) = (b.head.map(f64::from), b.tail.map(f64::from));
    (far(t, h), dot(h, h).sqrt().max(dot(t, t).sqrt()))
}

/// How far `twin`'s frame is from the image of `bone`'s under `map` (determinant sign `det`):
/// the farther end's distance, the side's and across's at the shorter bone's length (metres), and
/// the bound ([`twin_bound`] of the two bones' magnitudes). A bone of no length is infinitely far.
fn frame_gap(s: &Skeleton, bone: &str, twin: &str, map: &dyn Fn([f64; 3]) -> [f64; 3], det: f64) -> (f64, f64, f64) {
    let (Some(a), Some(b)) = (s.find(bone).map(|i| &s.bones()[i]), s.find(twin).map(|i| &s.bones()[i])) else { return (f64::INFINITY, f64::INFINITY, TWIN_FLOOR) };
    let ((la, ra), (lb, rb)) = (size(a), size(b));
    let bound = twin_bound(ra + rb);
    let (Some(fa), Some(fb)) = (frame(a), frame(b)) else { return (f64::INFINITY, f64::INFINITY, bound) };
    let ends = far(b.head.map(f64::from), map(a.head.map(f64::from))).max(far(b.tail.map(f64::from), map(a.tail.map(f64::from))));
    let across = map(fa[2]).map(|x| det * x);
    let axes = la.min(lb) * far(fb[1], map(fa[1])).max(far(fb[2], across));
    (ends, axes, bound)
}

/// The index of the turn word `name`'s first word ends with.
fn turn_index(words: &[String], name: &str) -> Option<usize> {
    let first = name.split('.').next()?;
    words.iter().position(|w| first.len() > w.len() && first.ends_with(w.as_str()))
}

/// `node` reflected in the plane square to the unit `n` onto `bone` (another bone than its own):
/// its offset (with `t`'s length) and direction as vectors of the model's frame, reflected, and
/// written in `bone`'s frame. A child only (its parent's twin is its parent reflected).
fn reflect_onto(s: &Skeleton, node: &Node, bone: &str, n: [f64; 3]) -> Option<(f64, [f64; 2], [f64; 3])> {
    let b = &s.bones()[s.find(&node.bone)?];
    let c = &s.bones()[s.find(bone)?];
    let length = |b: &super::sectio::SkeletonBone| {
        let d = [0, 1, 2].map(|k| f64::from(b.tail[k]) - f64::from(b.head[k]));
        dot(d, d).sqrt()
    };
    let (fb, fc) = (frame(b)?, frame(c)?);
    let (lb, lc) = (length(b), length(c));
    let world = |l: [f64; 3]| [0, 1, 2].map(|k| l[0] * fb[0][k] + l[1] * fb[1][k] + l[2] * fb[2][k]);
    let reflect = |v: [f64; 3]| {
        let d = dot(n, v);
        [0, 1, 2].map(|k| v[k] - 2.0 * n[k] * d)
    };
    let local = |v: [f64; 3]| [dot(v, fc[0]), dot(v, fc[1]), dot(v, fc[2])];
    let o = local(reflect(world([node.t * lb, node.offset[0], node.offset[1]])));
    let d = local(reflect(world(node.direction)));
    Some((o[0] / lc, [o[1], o[2]], d))
}

/// One child node of the plan.
fn child(name: String, bone: &str, parent: &str, target: &Target, p: &Point, numbers: Vec<Number>, numbers_only: bool) -> Node {
    Node {
        name,
        kind: p.kind,
        bone: bone.to_owned(),
        t: p.t,
        offset: p.offset,
        direction: p.direction,
        target: target.clone(),
        twin: Twin::None,
        station: None,
        asked: Asked::Ray,
        parent: Some(parent.to_owned()),
        numbers,
        serves: Vec::new(),
        numbers_only,
    }
}

/// The emitter's running list: the body's nodes, then the plan's.
struct List<'a> {
    s: &'a Skeleton,
    sym: &'a Symmetry,
    body: &'a [Node],
    rows: Option<Sexes>,
    out: Vec<Node>,
    names: BTreeSet<String>,
}

impl List<'_> {
    /// The bone of the node named `parent`, if one earlier gives a point.
    fn parent_bone(&self, of: &str, parent: &str) -> Result<String, Refused> {
        let found = self.body.iter().chain(&self.out).find(|n| n.name == parent);
        match found {
            Some(n) if !matches!(n.asked, Asked::Distance(_)) => Ok(n.bone.clone()),
            _ => Err(Refused::NoParent { of: of.to_owned(), parent: parent.to_owned() }),
        }
    }

    fn push(&mut self, node: Node) -> Result<(), Refused> {
        if !name_ok(&node.name) {
            return Err(Refused::Name { name: node.name });
        }
        if !matches!(node.kind, Kind::Place | Kind::Extreme) {
            return Err(Refused::Kind { name: node.name, kind: node.kind });
        }
        // Every per-node limit of the node type, here before the node is listed (numbers, reach,
        // direction): a child's reach is its own, so its parent's point is not needed for it.
        if let Err(bad) = vinculum::table_ok(&node, self.rows).and_then(|()| vinculum::ray_of(self.s, &node, Some([0.0; 3])).map(|_| ())) {
            return Err(Refused::Point { name: node.name, bad });
        }
        if !self.names.insert(node.name.clone()) {
            return Err(Refused::Duplicate { name: node.name });
        }
        self.out.push(node);
        Ok(())
    }

    /// Pushes `node` (hanging from `parent`) and, if `twinned`, its images under the symmetry,
    /// each hanging from its parent's image (the parent itself where no word of it pairs).
    fn emit(&mut self, node: Node, twinned: bool) -> Result<(), Refused> {
        let before = self.out.last().map(|n| n.name.clone());
        let parent = node.parent.clone().unwrap_or_default();
        self.push(node.clone())?;
        if !twinned {
            return Ok(());
        }
        let sym = self.sym;
        let unpaired = || match second_side(sym, &node.name) {
            Some(word) => Refused::SecondSide { name: node.name.clone(), word },
            None => Refused::Unpaired { name: node.name.clone() },
        };
        let n = match sym {
            Symmetry::None => return Err(unpaired()),
            Symmetry::Mirror { .. } => 2,
            Symmetry::Turn { words, .. } => words.len(),
        };
        for k in 1..n {
            let name = image(sym, &node.name, k).ok_or_else(unpaired)?;
            let bone = image(sym, &node.bone, k).unwrap_or_else(|| node.bone.clone());
            if self.s.find(&bone).is_none() {
                return Err(Refused::NoTwinBone { node: name, bone });
            }
            // The rule for symmetry (FABRICA, build item 3): the twin's numbers are read in the
            // twin bone's frame, so that frame must be the image of the partner bone's.
            if bone != node.bone {
                let (map, det) = symmetry_map(sym, k)?.ok_or_else(unpaired)?;
                let (ends, axes, bound) = frame_gap(self.s, &node.bone, &bone, &*map, det);
                let sideless = [&node.bone, &bone].iter().any(|b| self.s.find(b).is_some_and(|i| self.s.bones()[i].side.is_none()));
                if (sideless && matches!(sym, Symmetry::Turn { .. })) || !(ends <= bound && axes <= bound) {
                    let why = if sideless { FrameWhy::NoSide } else { FrameWhy::NotImage };
                    return Err(Refused::Frame { bone: node.bone.clone(), twin_bone: bone, why, ends, axes, bound });
                }
            }
            let their = image(self.sym, &parent, k).unwrap_or_else(|| parent.clone());
            if self.parent_bone(&name, &their)? != bone {
                return Err(Refused::NoParent { of: name, parent: their });
            }
            let mut twin = match self.sym {
                Symmetry::Mirror { normal, .. } if bone == node.bone => mirror_twin(self.s, &node, &name, Some(&their), *normal).map_err(|why| Refused::Twin { node: name.clone(), why })?,
                Symmetry::Mirror { normal, .. } => {
                    let (t, offset, direction) = reflect_onto(self.s, &node, &bone, unit(*normal)?).ok_or_else(|| Refused::NoTwinBone { node: name.clone(), bone: bone.clone() })?;
                    Node { name: name.clone(), bone: bone.clone(), t, offset, direction, twin: Twin::Of(node.name.clone()), parent: Some(their.clone()), ..node.clone() }
                }
                _ => {
                    let partner = match (&before, faults().wrong_partner) {
                        (Some(b), true) => b.clone(),
                        _ => node.name.clone(),
                    };
                    Node { name: name.clone(), bone: bone.clone(), twin: Twin::Of(partner), parent: Some(their.clone()), ..node.clone() }
                }
            };
            if faults().unreflected && matches!(self.sym, Symmetry::Mirror { .. }) {
                (twin.t, twin.offset, twin.direction) = (node.t, node.offset, node.direction);
            }
            if faults().cleared_numbers && matches!(self.sym, Symmetry::Mirror { .. }) {
                twin.numbers.clear();
            }
            self.push(twin)?;
        }
        Ok(())
    }
}

/// The nodes `plan` declares, to follow `body` (the body's own nodes, which their parents are
/// sought among) in a list [`vinculum::place_all`] takes: each feature's points in order, each
/// followed by its twins, then each chain's digits joint by joint, likewise. A feature's point is
/// named `bone.feature.point`, a digit's joint `bone.digit.joint`, `bone` the parent's. Every count
/// is checked against its limit, the whole list against [`MAX_NODES`] before a node is made, the
/// twins against the symmetry ([`twins_hold`]) and the orders on the asked points: a plan out of
/// any of them is refused, never cut.
pub fn emit(plan: &Plan, s: &Skeleton, body: &[Node]) -> Result<Vec<Node>, Refused> {
    let sym = &plan.symmetry;
    symmetry_ok(sym)?;
    count("features", None, plan.features.len(), 0, MAX_FEATURES)?;
    count("chains", None, plan.chains.len(), 0, MAX_CHAINS)?;
    count("orders", None, plan.orders.len(), 0, MAX_ORDERS)?;
    let mut total = body.len();
    for (i, f) in plan.features.iter().enumerate() {
        count("points", Some(i), f.points.len(), 1, MAX_POINTS)?;
        for (j, p) in f.points.iter().enumerate() {
            count("numbers", Some(i), p.numbers.len() + if j == 0 { f.numbers.len() } else { 0 }, 0, MAX_NUMBERS)?;
        }
        total += f.points.len() * copies(sym, f.twinned, &f.name)?;
    }
    for (i, c) in plan.chains.iter().enumerate() {
        count("digits", Some(i), c.digits.len(), 1, MAX_DIGITS)?;
        let mut joints = 0;
        for (di, d) in c.digits.iter().enumerate() {
            count("joints", Some(i), d.joints.len(), 1, MAX_JOINTS)?;
            joints += d.joints.len();
            for (j, p) in d.joints.iter().enumerate() {
                count("numbers", Some(i), p.numbers.len() + if di + j == 0 { c.numbers.len() } else { 0 }, 0, MAX_NUMBERS)?;
            }
        }
        total += joints * copies(sym, c.twinned, &c.name)?;
    }
    for (i, o) in plan.orders.iter().enumerate() {
        count("order_names", Some(i), o.names.len(), 2, MAX_ORDER_NAMES)?;
        unit(o.axis)?;
    }
    if total > MAX_NODES {
        return Err(Refused::TooManyNodes { count: total, limit: MAX_NODES });
    }
    let mut list = List { s, sym, body, rows: plan.rows, out: Vec::new(), names: body.iter().map(|n| n.name.clone()).collect() };
    let first = |own: &[Number], extra: &[Number], at: usize| if at == 0 { extra.iter().chain(own).cloned().collect() } else { own.to_vec() };
    for f in &plan.features {
        let bone = list.parent_bone(&f.name, &f.parent)?;
        for (j, p) in f.points.iter().enumerate() {
            if !word(&f.name) || !word(&p.name) {
                return Err(Refused::Name { name: format!("{bone}.{}.{}", f.name, p.name) });
            }
            let node = child(format!("{bone}.{}.{}", f.name, p.name), &bone, &f.parent, &f.target, p, first(&p.numbers, &f.numbers, j), f.numbers_only);
            list.emit(node, f.twinned)?;
        }
    }
    for c in &plan.chains {
        let bone = list.parent_bone(&c.name, &c.parent)?;
        for (i, d) in c.digits.iter().enumerate() {
            let mut parent = c.parent.clone();
            for (j, p) in d.joints.iter().enumerate() {
                if !word(&c.name) || !word(&d.name) || !word(&p.name) {
                    return Err(Refused::Name { name: format!("{bone}.{}.{}", d.name, p.name) });
                }
                let name = format!("{bone}.{}.{}", d.name, p.name);
                let node = child(name.clone(), &bone, &parent, &c.target, p, first(&p.numbers, &c.numbers, i + j), c.numbers_only);
                list.emit(node, c.twinned)?;
                parent = name;
            }
        }
    }
    let all: Vec<Node> = body.iter().chain(&list.out).cloned().collect();
    twins_hold(s, &all, body.len(), sym)?;
    let at = asked_points(s, &all);
    for (i, o) in plan.orders.iter().enumerate() {
        let axis = unit(o.axis)?;
        let mut last: Option<(&String, f64)> = None;
        for name in &o.names {
            let Some(&(p, _)) = at.get(name.as_str()) else { return Err(Refused::NoNode { order: i, name: name.clone() }) };
            let h = dot(axis, p);
            if let Some((below, lo)) = last.filter(|&(_, lo)| h <= lo) {
                return Err(Refused::Order { order: i, below: below.clone(), above: name.clone(), below_at: lo, above_at: h });
            }
            last = Some((name, h));
        }
    }
    Ok(list.out)
}

/// Every node's asked point and unit direction in the model's frame (the direction `None` for a
/// node with none), by name; a node whose point cannot be had is left out.
fn asked_points<'a>(s: &Skeleton, nodes: &'a [Node]) -> BTreeMap<&'a str, ([f64; 3], Option<[f64; 3]>)> {
    let mut at: BTreeMap<&'a str, ([f64; 3], Option<[f64; 3]>)> = BTreeMap::new();
    for n in nodes {
        let base = match &n.parent {
            None => None,
            Some(p) => match at.get(p.as_str()) {
                Some(&(q, _)) => Some(q),
                None => continue,
            },
        };
        let Ok(p) = vinculum::asked_at(s, n, base) else { continue };
        let d = vinculum::ray_of(s, n, base).ok().map(|(_, _, d)| d);
        at.insert(&n.name, (p, d));
    }
    at
}

/// A plan node's lever on its bone's frame: how many times the frame's error (ends, and axes at
/// one bone length) its asked point can carry. Its base (the head, or the body node it hangs
/// from) counts 1; each level of its chain `2|t| + (|u| + |v|) / L` (the direction's error is
/// twice the ends' over `L`, the side's and across's the axes' over `L`), `L` its bone's length.
/// Infinite for a bone of no length.
fn lever(s: &Skeleton, nodes: &[Node], n: &Node) -> f64 {
    let length = s.find(&n.bone).map_or(0.0, |i| size(&s.bones()[i]).0);
    if length.is_nan() || length <= 0.0 {
        return f64::INFINITY;
    }
    let mut lever = 1.0;
    let mut at = Some(n);
    // A chain has at most MAX_JOINTS levels; the cap only guards against a cycle in hand-made lists.
    for _ in 0..=MAX_NODES {
        let Some(m) = at else { break };
        lever += 2.0 * m.t.abs() + (m.offset[0].abs() + m.offset[1].abs()) / length;
        at = match &m.parent {
            Some(p) => nodes.iter().find(|x| &x.name == p && x.asked == Asked::Ray && x.parent.is_some()),
            None => None,
        };
    }
    lever
}

/// Whether every twin pair among `nodes[from..]` is the image of its partner under `sym`: under a
/// mirror, the reflection of the partner's asked point and direction; under a turn, the partner's
/// turned by (k − j)/n of a whole turn, k and j the turn words of the two nodes' bones. The point
/// is held to `lever · twin_bound(ρ)` and the unit direction to
/// `2 · (|a| + |b| + |c|) / |(a, b, c)| · twin_bound(ρ) / L`, ρ the two bones' magnitudes summed,
/// `L` the shorter bone's length, the lever the larger of the pair's ([`lever`]): what a frame
/// passed by the rule for symmetry can carry, so a pair past it has numbers that are not the
/// image's. A pair that is not is refused, naming both, the measured differences and the bounds;
/// a twin under no symmetry, or whose points cannot be had, likewise (its differences infinite).
pub fn twins_hold(s: &Skeleton, nodes: &[Node], from: usize, sym: &Symmetry) -> Result<(), Refused> {
    let at = asked_points(s, nodes);
    for n in nodes.iter().skip(from) {
        let Twin::Of(partner) = &n.twin else { continue };
        let fail = |point: f64, direction: f64, point_bound: f64, direction_bound: f64| Refused::Symmetry { node: n.name.clone(), twin: partner.clone(), point, direction, point_bound, direction_bound };
        let infinite = || fail(f64::INFINITY, f64::INFINITY, TWIN_FLOOR, TWIN_FLOOR);
        let Some(first) = nodes.iter().find(|m| &m.name == partner) else { return Err(infinite()) };
        let (Some(&(p, d)), Some(&(q, e))) = (at.get(n.name.as_str()), at.get(partner.as_str())) else { return Err(infinite()) };
        let steps = match sym {
            Symmetry::Turn { words, .. } => {
                let (Some(k), Some(j)) = (turn_index(words, &n.bone), turn_index(words, &first.bone)) else { return Err(infinite()) };
                (k + words.len() - j) % words.len()
            }
            _ => 1,
        };
        let Some((map, _)) = symmetry_map(sym, steps)? else { return Err(infinite()) };
        let (Some(bn), Some(bf)) = (s.find(&n.bone).map(|i| size(&s.bones()[i])), s.find(&first.bone).map(|i| size(&s.bones()[i]))) else { return Err(infinite()) };
        let frame_bound = twin_bound(bn.1 + bf.1);
        let point_bound = lever(s, nodes, n).max(lever(s, nodes, first)) * frame_bound;
        let [a, b, c] = n.direction;
        let spread = (a.abs() + b.abs() + c.abs()) / dot(n.direction, n.direction).sqrt();
        let direction_bound = 2.0 * spread * frame_bound / bn.0.min(bf.0);
        let point = far(p, map(q));
        let direction = match (d, e) {
            (Some(d), Some(e)) => far(d, map(e)),
            (None, None) => 0.0,
            _ => f64::INFINITY,
        };
        let held = |x: f64, bound: f64| bound.is_finite() && x <= bound;
        if !(held(point, point_bound) && (held(direction, direction_bound) || (d.is_none() && e.is_none()))) {
            return Err(fail(point, direction, point_bound, direction_bound));
        }
    }
    Ok(())
}


#[cfg(test)]
mod tests;
