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
//! the reflection, or the turn, of the other in asked point and direction within [`TWIN_BOUND`].

use super::sectio::{frame, Skeleton};
use super::vinculum::{self, mirror_twin, name_ok, Asked, Kind, NoTwin, Node, Number, Target, Twin, MAX_NODES, MAX_NUMBERS};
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
/// How far a twin may lie from its partner's image under the plan's symmetry: metres for the asked
/// point, and the same number for the unit direction. A skeleton stores its bones' ends in `f32`,
/// so a turned bone's ends are its partner's turned within half an `f32` step (about 6e-8 of their
/// distance from the axis); a mirror across a coordinate plane is exact. A micrometre is far above
/// both and far below any feature's size.
pub const TWIN_BOUND: f64 = 1.0e-6;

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
    /// A pair is not the declared symmetry's image within [`TWIN_BOUND`]: the node, its twin,
    /// and the measured distances of its asked point (metres) and its direction from the image.
    Symmetry { node: String, twin: String, point: f64, direction: f64 },
    /// A name an order lists is no node with an asked point.
    NoNode { order: usize, name: String },
    /// Order `order` fails: `above` is not above `below` along its axis, by `by` metres.
    Order { order: usize, below: String, above: String, by: f64 },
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
            Refused::Symmetry { node, twin, point, direction } => write!(f, "'{node}' is not the image of its twin '{twin}' under the plan's symmetry: {point:e} m in point, {direction:e} in direction (bound {TWIN_BOUND:e})"),
            Refused::NoNode { order, name } => write!(f, "order {order} lists '{name}', no node with an asked point"),
            Refused::Order { order, below, above, by } => write!(f, "order {order}: '{above}' is not above '{below}' (by {by:e} m)"),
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
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { unreflected: false, wrong_partner: false }) };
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
        let unpaired = || Refused::Unpaired { name: node.name.clone() };
        let n = match self.sym {
            Symmetry::None => return Err(unpaired()),
            Symmetry::Mirror { .. } => 2,
            Symmetry::Turn { words, .. } => words.len(),
        };
        for k in 1..n {
            let name = image(self.sym, &node.name, k).ok_or_else(unpaired)?;
            let bone = image(self.sym, &node.bone, k).unwrap_or_else(|| node.bone.clone());
            if self.s.find(&bone).is_none() {
                return Err(Refused::NoTwinBone { node: name, bone });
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
        count("numbers", Some(i), f.numbers.len() + f.points[0].numbers.len(), 0, MAX_NUMBERS)?;
        total += f.points.len() * copies(sym, f.twinned, &f.name)?;
    }
    for (i, c) in plan.chains.iter().enumerate() {
        count("digits", Some(i), c.digits.len(), 1, MAX_DIGITS)?;
        let mut joints = 0;
        for d in &c.digits {
            count("joints", Some(i), d.joints.len(), 1, MAX_JOINTS)?;
            joints += d.joints.len();
        }
        count("numbers", Some(i), c.numbers.len() + c.digits[0].joints[0].numbers.len(), 0, MAX_NUMBERS)?;
        total += joints * copies(sym, c.twinned, &c.name)?;
    }
    for (i, o) in plan.orders.iter().enumerate() {
        count("order_names", Some(i), o.names.len(), 2, MAX_ORDER_NAMES)?;
        unit(o.axis)?;
    }
    if total > MAX_NODES {
        return Err(Refused::TooManyNodes { count: total, limit: MAX_NODES });
    }
    let mut list = List { s, sym, body, out: Vec::new(), names: body.iter().map(|n| n.name.clone()).collect() };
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
                return Err(Refused::Order { order: i, below: below.clone(), above: name.clone(), by: lo - h });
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

/// Whether every twin pair among `nodes[from..]` is the image of its partner under `sym` within
/// [`TWIN_BOUND`]: under a mirror, the reflection of the partner's asked point and direction; under
/// a turn, the partner's turned by (k − j)/n of a whole turn, k and j the turn words of the two
/// nodes' bones. A pair that is not is refused, naming both and the measured differences; a twin
/// under no symmetry, or whose points cannot be had, likewise (its differences infinite).
pub fn twins_hold(s: &Skeleton, nodes: &[Node], from: usize, sym: &Symmetry) -> Result<(), Refused> {
    let at = asked_points(s, nodes);
    for n in nodes.iter().skip(from) {
        let Twin::Of(partner) = &n.twin else { continue };
        let fail = |point: f64, direction: f64| Refused::Symmetry { node: n.name.clone(), twin: partner.clone(), point, direction };
        let (Some(&(p, d)), Some(&(q, e))) = (at.get(n.name.as_str()), at.get(partner.as_str())) else { return Err(fail(f64::INFINITY, f64::INFINITY)) };
        let map: Box<dyn Fn([f64; 3]) -> [f64; 3]> = match sym {
            Symmetry::None => return Err(fail(f64::INFINITY, f64::INFINITY)),
            Symmetry::Mirror { normal, .. } => {
                let m = unit(*normal)?;
                Box::new(move |v| {
                    let k = dot(m, v);
                    [0, 1, 2].map(|i| v[i] - 2.0 * m[i] * k)
                })
            }
            Symmetry::Turn { axis, words } => {
                let a = unit(*axis)?;
                let (Some(k), Some(j)) = (turn_index(words, &n.bone), turn_index(words, &nodes.iter().find(|m| &m.name == partner).map_or(String::new(), |m| m.bone.clone()))) else { return Err(fail(f64::INFINITY, f64::INFINITY)) };
                let steps = (k + words.len() - j) % words.len();
                let (sin, cos) = dmath::sin_cos_deg(360.0 * steps as f64 / words.len() as f64);
                Box::new(move |v| {
                    let c = [a[1] * v[2] - a[2] * v[1], a[2] * v[0] - a[0] * v[2], a[0] * v[1] - a[1] * v[0]];
                    let k = dot(a, v) * (1.0 - cos);
                    [0, 1, 2].map(|i| v[i] * cos + c[i] * sin + a[i] * k)
                })
            }
        };
        let far = |x: [f64; 3], y: [f64; 3]| {
            let d = [0, 1, 2].map(|i| x[i] - y[i]);
            dot(d, d).sqrt()
        };
        let point = far(p, map(q));
        let direction = match (d, e) {
            (Some(d), Some(e)) => far(d, map(e)),
            (None, None) => 0.0,
            _ => f64::INFINITY,
        };
        if !(point <= TWIN_BOUND && direction <= TWIN_BOUND) {
            return Err(fail(point, direction));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
