//! Named nodes placed on a body's true surface from its field alone, with no mesh (*vinculum*, the
//! tie: docs/design/NERVUS.md, "The mesh tied to the field", section 2 and build-list item 2).
//!
//! A [`Node`] is a named place of the generator, in data: its name (the generator's own address),
//! its [`Kind`] and bone, an origin in the bone's frame (`t` unrestricted, plus an offset toward the
//! bone's side and across it), a 3D unit direction in the bone's frame (along, toward the side,
//! across), the part whose surface is meant ([`Target`]), the twin rule ([`Twin`]) and three
//! values: **asked** (the generator's number), **got** (on the field's surface, with its band) and
//! **mesh** (left empty here: a later item reads the mesh).
//!
//! A joint (or a corpus landmark the generator places as a bone's end) is its skeleton point, as
//! `skeleton.point` reads it. Every other node is placed by **one ray of its own** from its origin
//! `c` along its direction `d`: the segment from `c` to an inner point is covered by balls the field
//! certifies inside (the field is 1-Lipschitz, so a value `v` read within caro's slack `σ` frees a
//! ball of radius `|v| − σ`), the inner point is certified inside and an outer point outside
//! (`ambitus`'s pair, read by its own reader and search, shared, not copied). Together: the segment
//! from `c` to the inner point holds no point of the surface and the outer point is outside, so
//! **the first crossing of the surface along the ray lies between them**: the reading
//! `node.surface` is their middle, within half their distance (and the points' rounding). It rests
//! on caro's slack (counted and tested, not proved) and on the field's bound B (DISTANCE_FIELDS
//! 7.15 E0), as every reading of the field does.
//!
//! The crossing is then labelled by `cujus` at `δ` = the half width and the rounding: another
//! part's surface certainly is **not placed**, the part named; "not certainly own nor another's" is
//! placed and flagged. No certified pair, an origin not certified inside, a ray that cannot be
//! covered to its inner point (it may cross the surface first): **not placed**, with the reason.
//!
//! Bounded: at most [`MAX_NODES`] nodes a body, [`MAX_NODE_EVALUATIONS`] readings of the field a
//! node at each band and [`MAX_BODY_EVALUATIONS`] a body (past it, the rest are not placed, said),
//! at most [`MAX_BANDS`] bands. Deterministic (F2): basic operations and square roots in `f64`, no
//! hashed containers. Only this file mints `node.surface`; [`calibrated`] lists it with its cases.

use super::ambitus::{find, Found, Point, Reader, Side};
use super::cujus::{self, Rule, Whose};
use super::sectio::{self, frame, Skeleton};
use crate::caro::Flesh;
use crate::homo::{self, Homo};
use specula_core::numerus::{up, Calibrated, Instrument, Measured, NotMeasured, Unit};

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
/// The most `|t|` along a bone and the most offset off it, in bone lengths and metres.
pub const REACH: (f64, f64) = (8.0, 10.0);
/// Rays round a station: toward the side, the front, the other side and the back.
pub const RING: [(&str, [f64; 2]); 4] = [("0", [1.0, 0.0]), ("90", [0.0, 1.0]), ("180", [-1.0, 0.0]), ("270", [0.0, -1.0])];

/// What every surface reading rests on.
const RESTS_ON: &str = "rests on caro's slack (counted and tested, not proved) and on the field's bound B (7.15 E0)";

/// Where a named node's ray first meets the body's surface ([`place`]).
static SURFACE: Instrument = Instrument::new(
    "node.surface",
    Unit::M,
    "a caro body's field read on one ray from a named node's origin along its direction (no mesh)",
    "the first crossing of the surface along the ray, as a distance from the origin: [origin, inner point] covered by balls the 1-Lipschitz field frees by |v| - slack - off-ray - 3 eta, the inner point certified inside and the outer outside; the middle of the two along the ray, within half their distance and 3 eta; rests on caro's slack (counted and tested, not proved) and on B",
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
    /// A corpus landmark the frame defines and the generator places as a bone's end: as a joint.
    Landmark,
}

/// Whose surface a node's ray is meant to meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The bone's own (its part and the swells on it): another's certainly is not placed.
    Own,
    /// Any part's: the first crossing whatever made it (not labelled).
    Any,
}

/// The twin rule of an `_r` node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Twin {
    /// Not a twin.
    None,
    /// The mirror across X = 0 of the named `_l` node: the same `t` and numbers on the `_r` bone,
    /// its across components (offset and direction) negated, since the twin bone's frame is the
    /// mirror's with its front reversed (`(m e) × (m s) = −m (e × s)`).
    Of(String),
}

/// What the generator asked of a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asked {
    /// A point (a joint's or a landmark's), metres, in the body's frame.
    Point([f64; 3]),
    /// A distance along the ray from the origin to the surface, metres (a station's half
    /// breadth or depth, its offset counted).
    Distance(f64),
    /// The ray only: no distance is asked (a place).
    Ray,
}

/// A named place of the generator, in data (NERVUS.md, section 2).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The generator's own address (`thigh_l.thigh@90`).
    pub name: String,
    pub kind: Kind,
    /// The bone's name in the skeleton.
    pub bone: String,
    /// Where along the bone (0 its head, 1 its tail; unrestricted, within [`REACH`]).
    pub t: f64,
    /// Off the bone at `t`, metres: toward its side and across (front).
    pub offset: [f64; 2],
    /// The ray's direction in the bone's frame: along it, toward its side, across. Normalised
    /// when placed; zero for a joint and a landmark (no ray).
    pub direction: [f64; 3],
    pub target: Target,
    pub twin: Twin,
    pub asked: Asked,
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
    /// The band it was certified at, metres.
    pub band: f64,
    /// Set where `cujus` said "not certainly own nor another's": the part read least outside the
    /// bone's own (or `uncertain`). Placed and flagged.
    pub flagged: Option<String>,
}

/// What a node came to.
#[derive(Clone, Debug)]
pub enum Got {
    /// A joint's (or a landmark's) skeleton point, each coordinate a reading.
    Point([Measured; 3]),
    /// Its ray's first crossing of the surface.
    Surface(Crossing),
    /// Not placed, and why.
    NotPlaced(String),
}

/// The mesh at a node (a later item: always `None` here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshAt {
    /// The nearest face.
    pub face: usize,
    /// Its distance from the node's surface point, metres.
    pub distance: f64,
}

/// One node with its values.
#[derive(Clone, Debug)]
pub struct Placed {
    pub node: Node,
    pub got: Got,
    /// Readings of the field it took (the body's and its parts').
    pub evaluations: usize,
    /// Empty until the mesh is read (a later item).
    pub mesh: Option<MeshAt>,
}

/// A body's nodes ([`of_homo`], [`place_all`]).
#[derive(Clone, Debug)]
pub struct Nodes {
    pub nodes: Vec<Placed>,
    /// Nodes past [`MAX_NODES`], counted and not placed.
    pub left_out: usize,
    /// Readings of the field all took.
    pub evaluations: usize,
    /// The frame's joints the generator places at no bone's end, so listed as no node.
    pub unplaced_landmarks: Vec<&'static str>,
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
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { off_ray: false, no_cover: false, no_label: false }) };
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
    p.disc.r - p.disc.at[1].abs()
}

/// The origin and unit direction of `node`'s ray in the body's frame, with its bone's index.
fn ray_of(s: &Skeleton, node: &Node) -> Result<(usize, [f64; 3], [f64; 3]), String> {
    let i = s.find(&node.bone).ok_or_else(|| format!("no bone named '{}'", node.bone))?;
    let b = &s.bones()[i];
    let [e, side, w] = frame(b).ok_or_else(|| format!("'{}' has no length: it has no frame", b.name))?;
    let finite = node.t.is_finite() && node.offset.iter().chain(&node.direction).all(|x| x.is_finite());
    if !finite || node.t.abs() > REACH.0 || node.offset.iter().any(|x| x.abs() > REACH.1) {
        return Err(format!("t {} and offset {:?}: t within {} and an offset within {} m, finite, are needed", node.t, node.offset, REACH.0, REACH.1));
    }
    let head = b.head.map(f64::from);
    let length = sub(b.tail.map(f64::from), head);
    let [u, v] = node.offset;
    let c = [0, 1, 2].map(|k| head[k] + node.t * length[k] + u * side[k] + v * w[k]);
    let [a, bs, bw] = node.direction;
    let d = [0, 1, 2].map(|k| a * e[k] + bs * side[k] + bw * w[k]);
    let n = norm(d);
    if n.is_nan() || n <= 1.0e-9 {
        return Err("its direction is not a direction (zero)".into());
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
fn trace(field: &dyn Fn([f32; 3]) -> f32, flesh: &Flesh, c: [f64; 3], d: [f64; 3], band: f64, guess: Option<f64>, limit: usize, evals: &mut usize) -> Result<Traced, String> {
    let far = match flesh.reach_box(0.0) {
        Some((lo, hi)) => (0..3).map(|k| (f64::from(lo[k]) - c[k]).abs().max((f64::from(hi[k]) - c[k]).abs())).map(|x| x * x).sum::<f64>().sqrt() * 1.01,
        None => 10.0,
    };
    let mut rd = Reader { field, scale: f64::from(flesh.scale()), c, fr: ray_frame(d), c1: norm1(c), evals: 0, most_slack: 0.0, most_eta: 0.0 };
    let out = walk(&mut rd, band, guess, far, limit);
    *evals += rd.evals;
    out
}

fn walk(rd: &mut Reader<'_>, band: f64, guess: Option<f64>, far: f64, limit: usize) -> Result<Traced, String> {
    let ray = (0.0, 1.0);
    let start = rd.read(rd.c);
    let r0 = reach(&start);
    if start.side != Side::In || r0 <= start.disc.at[0].abs() {
        return Err(format!("the node's origin is not certified inside (the field reads {:e} there, its slack {:e})", start.v, start.sigma));
    }
    // The walk out: each ball's reach on the ray overlaps the one before.
    let (mut at, mut r, mut v) = (start.disc.at[0], r0, start.v);
    let step = |rd: &mut Reader<'_>, at: f64, r: f64| {
        let p = rd.read(rd.at(ray, at + 0.9 * r));
        let rp = reach(&p);
        let joined = p.side == Side::In && rp > 0.0 && p.disc.at[0] - rp + 1.0e-12 * p.disc.at[0].abs() < at + r;
        joined.then_some((p.disc.at[0], rp, p.v))
    };
    while rd.evals < limit && r >= band / 4.0 {
        match step(rd, at, r) {
            Some(next) => (at, r, v) = next,
            None => break,
        }
    }
    let g = guess.unwrap_or(at + v.abs());
    let (a, b) = match find(rd, 0.0, g, band, far) {
        Found::Pair(_, a, b) => (a, b),
        Found::Miss(why) => return Err(format!("no certified pair on the ray: {why}")),
    };
    let (ra, rb) = (reach(&a), reach(&b));
    if ra <= 0.0 || rb <= 0.0 {
        return Err(format!("the pair's points were read too far off the ray for their balls to hold it ({ra:e} and {rb:e} m)"));
    }
    // The cover carried from where the walk stopped to the inner point's ball.
    let target = a.disc.at[0] - ra;
    if !faults().no_cover {
        while at + r <= target {
            if rd.evals >= limit {
                return Err(format!("past {limit} readings with the ray covered to {:.6} m of the inner point's {:.6} m", at + r, a.disc.at[0]));
            }
            let thin = r < band / 16.0;
            match (!thin).then(|| step(rd, at, r)).flatten() {
                Some(next) => (at, r, v) = next,
                None => {
                    return Err(format!(
                        "a crossing before the inner point: the ray is certified inside only to {:.6} m (balls of {r:.2e} m there; the field reads {v:e}), and the pair is at {:.6} to {:.6} m, so the surface may be met first",
                        at + r,
                        a.disc.at[0],
                        b.disc.at[0]
                    ))
                }
            }
        }
    }
    if rd.evals > limit {
        return Err(format!("past {limit} readings"));
    }
    Ok(Traced { lo: a.disc.at[0], hi: b.disc.at[0], eta: a.eta.max(b.eta) })
}

/// The `node.surface` reading of a traced ray and its crossing.
fn crossing(c: [f64; 3], d: [f64; 3], tr: &Traced, band: f64, what: &str) -> Crossing {
    let mid = tr.lo + (tr.hi - tr.lo) / 2.0;
    let half = up((tr.hi - tr.lo) / 2.0 + 3.0 * tr.eta, 2);
    let mut at = along(c, d, mid);
    if faults().off_ray {
        let w = ray_frame(d)[2];
        at = [0, 1, 2].map(|k| at[k] + band * w[k]);
    }
    let along = SURFACE.within(mid, half, format!("{what}: the first crossing on its ray, band {band:e} m; {RESTS_ON}"));
    Crossing { along, lo: tr.lo, hi: tr.hi, at, band, flagged: None }
}

/// Checks the bands asked for.
fn bands_ok(bands: &[f64]) -> Result<(), String> {
    if bands.is_empty() || bands.len() > MAX_BANDS || bands.iter().any(|b| !(b.is_finite() && *b >= BAND.0 && *b <= BAND.1)) {
        return Err(format!("1 to {MAX_BANDS} bands, each from {} to {} m, are needed", BAND.0, BAND.1));
    }
    Ok(())
}

/// [`place`] through `field`, at most `limit` readings a band (private: it mints readings for
/// whatever `field` gives).
fn place_by(field: &dyn Fn([f32; 3]) -> f32, flesh: &Flesh, s: &Skeleton, node: &Node, bands: &[f64], limit: usize, guess: Option<f64>) -> (Got, usize) {
    let mut evals = 0;
    if node.name.is_empty() || node.name.len() > MAX_NAME {
        return (Got::NotPlaced(format!("a name of 1 to {MAX_NAME} bytes is needed")), 0);
    }
    if let Err(why) = bands_ok(bands) {
        return (Got::NotPlaced(why), 0);
    }
    if matches!(node.kind, Kind::Joint | Kind::Landmark) {
        let Some(i) = s.find(&node.bone) else { return (Got::NotPlaced(format!("no bone named '{}'", node.bone)), 0) };
        let read = sectio::skeleton(s).swap_remove(i);
        return if node.t == 0.0 {
            (Got::Point(read.head), 0)
        } else if node.t == 1.0 {
            (Got::Point(read.tail), 0)
        } else {
            (Got::NotPlaced(format!("not placed: not built (a joint at t = {}: the skeleton reads a bone's head and tail only)", node.t)), 0)
        };
    }
    let (bone, c, d) = match ray_of(s, node) {
        Ok(r) => r,
        Err(why) => return (Got::NotPlaced(why), 0),
    };
    let mut rule = match node.target {
        Target::Own => match Rule::of(flesh, bone) {
            Some(r) => Some(r),
            None => return (Got::NotPlaced(format!("'{}' has no flesh of its own", node.bone)), 0),
        },
        Target::Any => None,
    };
    let mut why = Vec::new();
    for &band in bands {
        let tr = match trace(field, flesh, c, d, band, guess, limit, &mut evals) {
            Ok(tr) => tr,
            Err(w) => {
                why.push(format!("at {band:e} m: {w}"));
                continue;
            }
        };
        let mut found = crossing(c, d, &tr, band, &node.name);
        if let Some(rule) = rule.as_mut().filter(|_| !faults().no_label) {
            let mid = along(c, d, tr.lo + (tr.hi - tr.lo) / 2.0);
            let before = rule.evals;
            let l = rule.label(mid.map(|x| x as f32), (tr.hi - tr.lo) / 2.0 + 3.0 * tr.eta + cujus::rounding(mid));
            evals += rule.evals - before;
            let name = super::ambitus::part_name(flesh, s, l.part);
            match l.whose {
                Whose::Own => {}
                Whose::Another => return (Got::NotPlaced(format!("another's surface: the ray first meets '{name}' at {:.6} to {:.6} m", tr.lo, tr.hi)), evals),
                Whose::Joined => found.flagged = Some(if l.part == rule.bone_part() { super::ambitus::UNCERTAIN.to_owned() } else { name }),
            }
        }
        return (Got::Surface(found), evals);
    }
    (Got::NotPlaced(format!("not certified: {}", why.join("; "))), evals)
}

/// Places one node on `flesh` (its bones numbered as `s` numbers them), trying each of `bands` in
/// order until one certifies (NERVUS.md, section 2). Returns what it came to and the readings it
/// took (at most [`MAX_NODE_EVALUATIONS`] a band).
pub fn place(flesh: &Flesh, s: &Skeleton, node: &Node, bands: &[f64]) -> (Got, usize) {
    place_by(&|q| flesh.value(q), flesh, s, node, bands, MAX_NODE_EVALUATIONS, None)
}

/// Places every node of a body (at most [`MAX_NODES`]; the rest counted as left out), under
/// [`MAX_BODY_EVALUATIONS`] readings in all: past it, each node left is not placed, said.
pub fn place_all(flesh: &Flesh, s: &Skeleton, nodes: &[Node], bands: &[f64]) -> Result<Nodes, NotMeasured> {
    bands_ok(bands).map_err(NotMeasured::new)?;
    let mut out = Vec::with_capacity(nodes.len().min(MAX_NODES));
    let mut total = 0usize;
    for node in nodes.iter().take(MAX_NODES) {
        let left = MAX_BODY_EVALUATIONS.saturating_sub(total);
        let (got, evals) = if left == 0 {
            (Got::NotPlaced(format!("past the body's {MAX_BODY_EVALUATIONS} readings")), 0)
        } else {
            place_by(&|q| flesh.value(q), flesh, s, node, bands, left.min(MAX_NODE_EVALUATIONS), None)
        };
        total += evals;
        out.push(Placed { node: node.clone(), got, evaluations: evals, mesh: None });
    }
    Ok(Nodes { nodes: out, left_out: nodes.len().saturating_sub(MAX_NODES), evaluations: total, unplaced_landmarks: Vec::new() })
}

/// A person's nodes as data (NERVUS.md, section 2), on `s` (the skeleton of its recipe, twins
/// included): each bone's head and tail (joints); its stations' rings ([`RING`], the distance
/// asked from its half breadth and depths, its offset counted); its places (homo's `Place`); and
/// the frame's joints the generator places at a bone's end (landmarks; the others are named in the
/// second list). An `_r` bone's nodes are its `_l` twin's mirrored ([`Twin::Of`]).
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
        let mut push = |name: String, kind, t, offset: [f64; 2], direction: [f64; 3], asked| {
            let tw = twin(&name);
            nodes.push(Node { name, kind, bone: b.name.clone(), t, offset: [offset[0], m * offset[1]], direction: [direction[0], direction[1], m * direction[2]], target: Target::Own, twin: tw, asked });
        };
        push(format!("{}.head", b.name), Kind::Joint, 0.0, [0.0; 2], [0.0; 3], Asked::Point(mp(h.head)));
        push(format!("{}.tail", b.name), Kind::Joint, 1.0, [0.0; 2], [0.0; 3], Asked::Point(mp(h.tail)));
        for st in &h.stations {
            let [off_s, off_w] = st.form.offset;
            let reach = [st.half[0] + off_s, st.half[1] + off_w, st.half[0] - off_s, st.form.back.unwrap_or(st.half[1]) - off_w];
            for (k, (deg, dir)) in RING.iter().enumerate() {
                push(format!("{}.{}@{deg}", b.name, st.what), Kind::Station, st.t, [0.0; 2], [0.0, dir[0], dir[1]], Asked::Distance(reach[k]));
            }
        }
        for p in &h.places {
            push(format!("{}.{}", b.name, p.name), Kind::Place, p.at, [0.0; 2], [0.0, p.side[0], p.side[1]], Asked::Ray);
        }
    }
    // The frame's joints the generator places at a bone's end (within 0.1 mm), as landmarks.
    let mut unplaced = Vec::new();
    for j in specula_corpus::Joint::all() {
        let p = man.frame.at(j);
        let near = |q: [f32; 3]| norm(sub(q.map(f64::from), p)) <= 1.0e-4;
        let end = s.bones().iter().find_map(|b| if near(b.head) { Some((b, 0.0)) } else if near(b.tail) { Some((b, 1.0)) } else { None });
        match end {
            Some((b, t)) => nodes.push(Node { name: format!("landmark.{}", j.name()), kind: Kind::Landmark, bone: b.name.clone(), t, offset: [0.0; 2], direction: [0.0; 3], target: Target::Any, twin: Twin::None, asked: Asked::Point(p) }),
            None => unplaced.push(j.name()),
        }
    }
    (nodes, unplaced)
}

/// A person's nodes placed on its field (its recipe at [`homo::RESOLUTION`]), at `bands`.
pub fn of_homo(man: &Homo, bands: &[f64]) -> Result<Nodes, NotMeasured> {
    let recipe = man.recipe(homo::RESOLUTION);
    let field = man.field().map_err(|e| NotMeasured::new(format!("the person's field: {e}")))?;
    let s = Skeleton::of_body(&recipe)?;
    let (nodes, unplaced) = homo_nodes(man, &s);
    let mut out = place_all(field.flesh(), &s, &nodes, bands)?;
    out.unplaced_landmarks = unplaced;
    Ok(out)
}

/// The instruments of this module with their cases: what the gate calibrates.
pub fn calibrated() -> &'static [Calibrated] {
    static LIST: [Calibrated; 1] = [Calibrated::new(&SURFACE, cases::surface_cases)];
    &LIST
}

mod cases;

#[cfg(test)]
mod tests;
