//! The outline of a `caro` body read from its field, with no mesh (*ambitus*, the way round):
//! N2's second instrument (docs/design/NERVUS.md, "The outline read from the field", where every
//! step below is derived and every symbol defined).
//!
//! At a station of a bone (its point `c`, the plane square to it, as [`super::sectio`] takes
//! them), rays leave `c` in the plane. On each, two points `W` apart (the band) are read: one the
//! field certifies inside and one it certifies outside, each with a disc of the plane free of the
//! surface (the field is 1-Lipschitz, so a value `v` read within caro's slack `σ` frees a ball of
//! radius `|v| − σ`). Consecutive rays' discs must overlap, and the outer chain must close round
//! `c`: then the section's component that holds `c` contains the inner discs and lies inside the
//! outer polygon, which gives an interval for its breadth, its depths in front and behind, and
//! its tape (the hull's perimeter), with no convexity or star shape assumed for soundness. In
//! practice a section not star-shaped about `c` is not proved (the chain cannot go round it): a
//! chain that does not close is not proved, with the angle and the numbers. The intervals rest on one input that
//! is counted and tested, not proved: caro's slack (DISTANCE_FIELDS.md 7.6, "In `f32`").
//!
//! Each ray's crossing is labelled by the part whose own field reads least there: a station of
//! a limb any of whose rays meets another part's surface is not measured, "fused with" that part
//! ([`Parts::Own`]), unless the whole component is asked for ([`Parts::Whole`]).
//!
//! Only this file mints these readings; [`calibrated`] lists the instruments with their cases.
//! Bounded: at most [`MAX_EVALUATIONS`] readings of the field a station, refused past it with the
//! band that would fit. Deterministic (F2): basic operations and square roots in `f64`, `dmath`
//! for angles, no hashed containers.

use super::cujus::{self, Rule, Whose};
use super::sectio::{frame, hull, Skeleton};
use crate::caro::{Flesh, PartOf};
use crate::dmath;
use specula_core::numerus::{not_measured, up, Calibrated, Instrument, Measured, NotMeasured, Unit, U};

/// Most readings of the field (the body's and its parts') one station may take.
pub const MAX_EVALUATIONS: usize = 400_000;
/// The band's least and greatest, metres.
pub const BAND: (f64, f64) = (1.0e-5, 0.1);
/// Most spans of rays named by part in an answer (the rest are counted).
pub const MAX_SPANS: usize = 16;
/// The greatest step between two rays, radians.
pub const STEP_MOST: f64 = 0.25;
/// Under this step between two rays a chain that does not close is not proved, radians.
pub const STEP_LEAST: f64 = 1.0e-7;
/// The step to the next ray is this many times the least disc over the distance out.
const GROW: f64 = 1.6;
/// `2⁻¹⁴`: caro's slack's share of `|x|₁ + W`, caro's own constant (`caro::Flesh::slack`), a
/// power of two and so exact in `f64`.
pub(super) const SLACK: f64 = crate::caro::SLACK as f64;
/// `2⁻⁴⁶`: η's share of the sizes (NERVUS.md: 128 `u`).
const ETA: f64 = 1.0 / 70_368_744_177_664.0;
/// π rounded up.
const PI_UP: f64 = 3.141_592_653_589_793_6;
/// 2π, the `f64` nearest.
const TAU: f64 = 2.0 * dmath::PI;

/// The source every reading names: what it rests on.
const RESTS_ON: &str = "rests on caro's slack, counted and tested, not proved";

/// A section's breadth toward the bone's side, from the field ([`read`]).
static BREADTH: Instrument = Instrument::new(
    "field.breadth",
    Unit::M,
    "a caro body's field read on rays in the plane square to a bone at a station (no mesh)",
    "the middle of [sum of the inner discs' reaches toward +s and -s, sum of the outer polygon's]: discs the 1-Lipschitz field frees by |v| - slack - |z| - 3 eta, chained round the station; within half that width; rests on caro's slack (counted and tested, not proved)",
);

/// A section's depth in front of or behind the bone, from the field ([`read`]).
static DEPTH: Instrument = Instrument::new(
    "field.depth",
    Unit::M,
    "a caro body's field read on rays in the plane square to a bone at a station (no mesh)",
    "the middle of [the inner discs' reach toward the front (or the back), the outer polygon's]: free discs chained round the station; within half that width; rests on caro's slack (counted and tested, not proved)",
);

/// The tape round a section, from the field ([`read`]): its hull's perimeter.
static TAPE: Instrument = Instrument::new(
    "field.tape",
    Unit::M,
    "a caro body's field read on rays in the plane square to a bone at a station (no mesh)",
    "the middle of [perimeter of the hull of the inner discs' outermost points, perimeter of the outer polygon's hull]: the section's hull lies between (Cauchy); within half that width and (n + 4) u of each perimeter; rests on caro's slack (counted and tested, not proved)",
);

/// Why the area is not given (NERVUS.md, "Why the area is not given").
pub const AREA_NOT_MEASURED: &str = "the area from the field has an upper bound only (the outer polygon); its lower bound needs a cover of the inside by certified discs, which is not built";

/// Which surface a station reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parts {
    /// The bone's section: a station any of whose rays meets another part's surface certainly is
    /// not measured, "fused with" that part. Where every crossing is the bone's own, the readings
    /// are the limb's own section. Where some are joined with another part (or uncertain) the
    /// readings are given and are **the body's section there, the join's fill included**: the
    /// spans name the parts and arcs, each reading's source says so, and of the limb's own
    /// breadth, depths and tape they are upper bounds only (the body's field is at most every
    /// part's value, so its section holds the limb's own).
    Own,
    /// The component of the section that holds the bone's point, whatever parts make it (the
    /// spans are reported; nothing is refused for them).
    Whole,
}

/// What a span of rays met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    /// Another part's surface, certainly: none of the bone's own parts takes part in the join
    /// there (NERVUS.md, "Whose surface").
    Another,
    /// The bone's surface joined with another part's (the join's fill), or not certainly the
    /// bone's own nor another's: counted with joined, reported, not refused.
    Joined,
}

/// A run of consecutive rays whose crossings met one other part the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// The other part: its bone's name, or `swell N`.
    pub part: String,
    pub met: Met,
    /// The first and the last ray's angle, radians from the side toward the front.
    pub from: f64,
    pub to: f64,
    pub rays: usize,
}

/// One station read from the field ([`read`]).
#[derive(Clone, Debug)]
pub struct Outline {
    pub bone: String,
    /// Where along the bone (0 its head, 1 its tail).
    pub t: f64,
    /// The band asked for, metres.
    pub band: f64,
    pub breadth: Measured,
    pub front: Measured,
    pub back: Measured,
    /// The tape round the section: its hull's perimeter.
    pub tape: Measured,
    /// Not measured, always ([`AREA_NOT_MEASURED`]).
    pub area: Measured,
    /// Rays kept round the station.
    pub rays: usize,
    /// Readings of the body's field.
    pub evaluations: usize,
    /// Readings of single parts' fields (which part each crossing is).
    pub part_evaluations: usize,
    /// The largest slack met, metres.
    pub most_slack: f64,
    /// The least disc kept, metres.
    pub least_disc: f64,
    /// Spans of rays whose crossing met another part (at most [`MAX_SPANS`]).
    pub spans: Vec<Span>,
    /// Spans past [`MAX_SPANS`], counted.
    pub spans_left: usize,
}

/// The seeded faults the calibration is shown to fail on (tests only): each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The slack taken as 0 (in the certificates and the radii).
    slack_zero: bool,
    /// A disc's radius taken as `|v|`, not `|v| − σ` (the certificates keep the slack).
    radius_v: bool,
    /// The inside taken as where the field is positive.
    wrong_sign: bool,
    /// A disc's height off the plane not taken from its radius.
    z_dropped: bool,
    /// Two discs taken to overlap when their centres are under twice their radii's sum apart.
    overlap_loose: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { slack_zero: false, radius_v: false, wrong_sign: false, z_dropped: false, overlap_loose: false }) };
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
fn norm1(a: [f64; 3]) -> f64 {
    a[0].abs() + a[1].abs() + a[2].abs()
}
fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
}

/// A disc of the plane: its centre `(U, V)` and radius.
#[derive(Clone, Copy, Debug)]
pub(super) struct Disc {
    pub(super) at: [f64; 2],
    pub(super) r: f64,
}

impl Disc {
    /// Whether two discs overlap, with room for the distance's rounding.
    fn meets(&self, o: &Disc) -> bool {
        let room = if faults().overlap_loose { 2.0 } else { 1.0 };
        self.r > 0.0 && o.r > 0.0 && dist2(self.at, o.at) * (1.0 + 1.0e-12) < room * (self.r + o.r)
    }
}

/// Whether a disc holds the plane's origin (the bone's point), with room for the distance's
/// rounding.
fn holds_origin(d: &Disc) -> bool {
    d.r > 0.0 && dist2(d.at, [0.0, 0.0]) * (1.0 + 1.0e-12) < d.r
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Side {
    In,
    Out,
    Unsure,
}

/// One reading of the field: its value, slack, side and disc.
#[derive(Clone, Copy, Debug)]
pub(super) struct Point {
    pub(super) v: f64,
    pub(super) sigma: f64,
    pub(super) side: Side,
    pub(super) disc: Disc,
    pub(super) eta: f64,
}

/// Reads the field at points of the station's plane, counting.
pub(super) struct Reader<'a> {
    pub(super) field: &'a dyn Fn([f32; 3]) -> f32,
    pub(super) scale: f64,
    pub(super) c: [f64; 3],
    pub(super) fr: [[f64; 3]; 3],
    pub(super) c1: f64,
    pub(super) evals: usize,
    pub(super) most_slack: f64,
    pub(super) most_eta: f64,
}

impl Reader<'_> {
    /// The point `t` out along the ray at angle `θ` (its sine and cosine).
    pub(super) fn at(&self, sc: (f64, f64), t: f64) -> [f64; 3] {
        let [_, s, w] = self.fr;
        [0, 1, 2].map(|k| self.c[k] + t * (sc.1 * s[k] + sc.0 * w[k]))
    }

    /// The field at `p` rounded to `f32`, with its certified disc (NERVUS.md, "A disc certified
    /// free").
    pub(super) fn read(&mut self, p: [f64; 3]) -> Point {
        self.evals += 1;
        let q = p.map(|x| x as f32);
        let v = f64::from((self.field)(q));
        let qd = q.map(f64::from);
        let f = faults();
        let sigma = if f.slack_zero { 0.0 } else { up(norm1(qd) + self.scale, 2) * SLACK };
        let [e, s, w] = self.fr;
        let d = sub(qd, self.c);
        let z = dot(d, e);
        let at = [dot(d, s), dot(d, w)];
        let eta = ETA * (self.c1 + norm1(d) + v.abs());
        let side = if f.wrong_sign {
            if v - sigma > 0.0 {
                Side::In
            } else if v + sigma < 0.0 {
                Side::Out
            } else {
                Side::Unsure
            }
        } else if v + sigma < 0.0 {
            Side::In
        } else if v - sigma > 0.0 {
            Side::Out
        } else {
            Side::Unsure
        };
        let less = if f.radius_v { 0.0 } else { sigma };
        let off = if f.z_dropped { 0.0 } else { z.abs() };
        let r = v.abs() - less - off - 3.0 * eta;
        self.most_slack = self.most_slack.max(sigma);
        self.most_eta = self.most_eta.max(eta);
        Point { v, sigma, side, disc: Disc { at, r }, eta }
    }
}

/// What the search on one ray came to.
pub(super) enum Found {
    /// The crossing as found, and the inner and outer points, both certified.
    Pair(f64, Point, Point),
    /// No certified pair, and why (with the numbers).
    Miss(String),
}

fn certified(a: &Point, b: &Point) -> bool {
    a.side == Side::In && b.side == Side::Out && a.disc.r > 0.0 && b.disc.r > 0.0
}

/// Where the field crosses zero between a pair's two points, by the line through their values.
fn crossing_of(lo: f64, hi: f64, a: &Point, b: &Point) -> f64 {
    lo + (hi - lo) * (-a.v) / (b.v - a.v)
}

/// Whether a certified pair about `tc` is centred enough to keep: its own crossing within half
/// its least disc of `tc` (NERVUS.md, "The search keeps the chain"). Every kept pair so centred,
/// two consecutive kept pairs lie at most `|Δt*| + (m + m′)/2` apart along their rays, under
/// `r + r′` by at least half of it, so halving the step makes them overlap.
fn centred(tc: f64, half: f64, a: &Point, b: &Point) -> bool {
    certified(a, b) && (crossing_of((tc - half).max(0.0), tc + half, a, b) - tc).abs() <= a.disc.r.min(b.disc.r) / 2.0
}

/// Why a pair is not certified, with a band that would serve where the inner or outer point read
/// under its slack (estimated from the field's slope on the ray: NERVUS.md).
fn why_not(theta: f64, band: f64, a: &Point, b: &Point) -> String {
    let weak = if a.v.abs() <= b.v.abs() { a } else { b };
    let wanted = if weak.v.abs() > 0.0 { band * (weak.sigma + weak.eta) / weak.v.abs() * 2.0 } else { f64::INFINITY };
    format!(
        "at {theta:.6} rad ({:.3} deg) the points {band:e} m apart read {:e} and {:e} against a slack of {:e}: not both certified (a band of about {wanted:.2e} m would serve there, the engine's estimate from the field's slope on the ray)",
        theta * 180.0 / dmath::PI,
        a.v,
        b.v,
        weak.sigma
    )
}

/// What a pair that read near its slack says of the band: the band at the field's floor on that
/// ray, and one that would serve (the engine's estimate from the field's slope on the ray: half
/// the pair's difference over the band), or the discs too thin for the step.
fn floor_note(band: f64, a: &Point, b: &Point) -> String {
    let slope = (b.v - a.v) / band;
    let floor = if slope > 0.0 { 2.0 * (a.sigma.max(b.sigma) + a.eta.max(b.eta)) / slope } else { f64::INFINITY };
    if floor >= band * 0.9 {
        format!("the band is at the field's floor on this ray (the field's slope along it about {slope:.3}, its floor about {floor:.2e} m; a band of about {:.2e} m would serve, the engine's estimate)", 1.25 * floor)
    } else {
        format!("the field's slope along the ray about {slope:.3} puts its floor near {floor:.2e} m, under the band")
    }
}

/// The pairs [`find`] reads about the guess, and again about its crossing (two readings each).
const FIND_PAIRS: usize = 3;
/// The bracket's inner side grows while its count of steps is at most this.
const FIND_GROW_INNER: usize = 64;
/// The bracket's two sides grow, together, while their count of steps is at most this.
const FIND_GROW: usize = 128;
/// The most steps of false position.
const FIND_NARROW: usize = 64;
/// The most readings [`find`] takes, built from its loops' own limits: the pairs about the guess
/// (`2 × FIND_PAIRS`), the bracket grown by at most `FIND_GROW + 1` readings in all (its inner side
/// stops past `FIND_GROW_INNER` steps, both past `FIND_GROW`), at most `FIND_NARROW` of false
/// position, and the pairs about its crossing (`2 × FIND_PAIRS`): 205.
pub(super) const FIND_MOST: usize = 2 * FIND_PAIRS + (FIND_GROW + 1) + FIND_NARROW + 2 * FIND_PAIRS;

/// The crossing on the ray at `θ` near `guess`, and a certified pair `W` apart about it
/// (NERVUS.md, "The crossing on a ray").
pub(super) fn find(rd: &mut Reader<'_>, theta: f64, guess: f64, band: f64, far: f64) -> Found {
    let sc = dmath::sin_cos_f64(theta);
    let half = band / 2.0;
    let pair = |rd: &mut Reader<'_>, tc: f64| {
        let a = rd.read(rd.at(sc, (tc - half).max(0.0)));
        let b = rd.read(rd.at(sc, tc + half));
        (a, b)
    };
    // The pair about the guess, then about its own crossing, twice at most: kept once centred.
    let (mut tc, mut lo, mut flo, mut hi, mut fhi) = (guess, 0.0, 0.0, 0.0, 0.0);
    for _ in 0..FIND_PAIRS {
        let (a, b) = pair(rd, tc);
        if centred(tc, half, &a, &b) {
            return Found::Pair(tc, a, b);
        }
        (lo, flo, hi, fhi) = ((tc - half).max(0.0), a.v, tc + half, b.v);
        if !(a.v < 0.0 && b.v > 0.0) {
            break;
        }
        tc = crossing_of(lo, hi, &a, &b);
    }
    // Grow a bracket by doubling, then narrow it by false position (Illinois) to a sixteenth.
    let mut step = band;
    let mut grown = 0;
    while flo >= 0.0 {
        if lo <= 0.0 || grown > FIND_GROW_INNER {
            return Found::Miss(format!("at {theta:.6} rad no point inside was found between the bone's point and {hi:e} m out"));
        }
        lo = (lo - step).max(0.0);
        flo = rd.read(rd.at(sc, lo)).v;
        step *= 2.0;
        grown += 1;
    }
    step = band;
    while fhi <= 0.0 {
        if hi > far || grown > FIND_GROW {
            return Found::Miss(format!("at {theta:.6} rad no point outside was found within {far:e} m"));
        }
        hi += step;
        fhi = rd.read(rd.at(sc, hi)).v;
        step *= 2.0;
        grown += 1;
    }
    let mut side = 0i8;
    for _ in 0..FIND_NARROW {
        if hi - lo < band / 16.0 {
            break;
        }
        let m = (lo * fhi - hi * flo) / (fhi - flo);
        let m = if m > lo && m < hi { m } else { lo + (hi - lo) / 2.0 };
        let fm = rd.read(rd.at(sc, m)).v;
        if fm < 0.0 {
            lo = m;
            flo = fm;
            if side == -1 {
                fhi /= 2.0;
            }
            side = -1;
        } else {
            hi = m;
            fhi = fm;
            if side == 1 {
                flo /= 2.0;
            }
            side = 1;
        }
    }
    let t = (lo * fhi - hi * flo) / (fhi - flo);
    let mut tc = if t >= lo && t <= hi { t } else { lo + (hi - lo) / 2.0 };
    let mut last = None;
    for _ in 0..FIND_PAIRS {
        let (a, b) = pair(rd, tc);
        if centred(tc, half, &a, &b) {
            return Found::Pair(tc, a, b);
        }
        if !certified(&a, &b) {
            return Found::Miss(why_not(theta, band, &a, &b));
        }
        tc = crossing_of((tc - half).max(0.0), tc + half, &a, &b);
        last = Some((a, b));
    }
    match last {
        Some((a, b)) => Found::Miss(format!(
            "at {theta:.6} rad no pair is centred within half its least disc of its crossing (the last read {:e} and {:e} against a slack of {:e}, discs of {:e} and {:e} m): {}",
            a.v,
            b.v,
            a.sigma.max(b.sigma),
            a.disc.r,
            b.disc.r,
            floor_note(band, &a, &b)
        )),
        None => Found::Miss(format!("at {theta:.6} rad no pair was read")),
    }
}

/// The certificate of a station (NERVUS.md, "The chains"): the trace's first disc holds the
/// bone's point (the plane's origin), each trace disc overlaps the one before and the last the
/// first ray's inner disc; each ray's inner and outer discs overlap the last ray's; the last outer
/// disc overlaps the first (the chain closes); and the polygon of the outer centres winds round
/// the origin. Then the component of the section that holds the point contains every inner disc
/// and lies inside the outer polygon. Any failure is said, with the place. It certifies the
/// discs' places only, not their sides: that each disc is certified inside or outside is checked
/// where it is read (`certified()` in the search for a ray's pair, `side == In` for the trace and
/// the bone's point), before it can be offered here.
fn certify(trace: &[Disc], rays: &[(Disc, Disc)]) -> Result<(), String> {
    let first = trace.first().ok_or("no trace")?;
    if !holds_origin(first) {
        return Err("the trace's first disc does not hold the bone's point".into());
    }
    for (i, w) in trace.windows(2).enumerate() {
        if !w[1].meets(&w[0]) {
            return Err(format!("trace disc {} does not overlap the one before", i + 1));
        }
    }
    let (Some(last), Some(ray0)) = (trace.last(), rays.first()) else { return Err("no rays".into()) };
    if !last.meets(&ray0.0) {
        return Err("the trace does not reach ray 0's inner disc".into());
    }
    for (i, w) in rays.windows(2).enumerate() {
        if !w[1].0.meets(&w[0].0) || !w[1].1.meets(&w[0].1) {
            return Err(format!("ray {}'s discs do not overlap ray {i}'s", i + 1));
        }
    }
    let n = rays.len();
    if n < 3 || !rays[n - 1].1.meets(&rays[0].1) {
        return Err(format!("the outer chain of {n} rays does not close"));
    }
    let mut winding = 0i64;
    for i in 0..n {
        let (a, bb) = (rays[i].1.at, rays[(i + 1) % n].1.at);
        let x = a[0] * bb[1] - a[1] * bb[0];
        if a[1] <= 0.0 {
            if bb[1] > 0.0 && x > 0.0 {
                winding += 1;
            }
        } else if bb[1] <= 0.0 && x < 0.0 {
            winding -= 1;
        }
    }
    if winding == 0 {
        return Err(format!("the outer chain of {n} rays does not wind round the bone's point"));
    }
    Ok(())
}

/// Labels a kept ray's crossing by the one rule of both outline instruments (`nervus::cujus`;
/// NERVUS.md, "Whose surface"), counting the parts' readings. The crossing is half a band from a
/// point certified inside and one certified outside, so the surface is within `band/2` of it (and
/// its rounding to `f32`).
struct Labeller<'a> {
    rule: Option<Rule<'a>>,
    half: f64,
    evals: usize,
}

impl Labeller<'_> {
    fn label(&mut self, x: [f64; 3]) -> Option<(usize, Met)> {
        let rule = self.rule.as_mut()?;
        let before = rule.evals;
        let l = rule.label(x.map(|v| v as f32), self.half + cujus::rounding(x));
        self.evals += rule.evals - before;
        match l.whose {
            Whose::Own => None,
            Whose::Joined => Some((l.part, Met::Joined)),
            Whose::Another => Some((l.part, Met::Another)),
        }
    }
}

/// One kept ray.
struct Ray {
    theta: f64,
    tc: f64,
    inner: Disc,
    outer: Disc,
}

/// What a reading of a station with spans is (NERVUS.md, "What a station is"): the parts and arcs
/// met, and that the reading is the body's section there, the join's fill included, so of the
/// limb's own section only an upper bound (the body's field is at most every part's value, so its
/// section holds the limb's own). Empty where no span was met.
pub(super) fn joined_note(spans: &[Span], left: usize, unit: &str) -> String {
    if spans.is_empty() && left == 0 {
        return String::new();
    }
    let list: Vec<String> = spans
        .iter()
        .map(|sp| {
            let how = match sp.met {
                Met::Joined => "joined with",
                Met::Another => "the surface of",
            };
            format!("{how} '{}' over [{:.4}, {:.4}] rad ({} {unit})", sp.part, sp.from, sp.to, sp.rays)
        })
        .collect();
    let more = if left > 0 { format!(" and {left} spans more") } else { String::new() };
    format!(
        "; {}{more}: the body's section there, the join's fill included, not the limb alone; of the limb's own breadth, depths and tape an upper bound only (the body's field is at most every part's value)",
        list.join(", ")
    )
}

/// What both outline instruments call a point not certainly the bone's own nor another's where
/// no other part was read (the rule names the bone's own part then): one word for both.
pub const UNCERTAIN: &str = "uncertain";

/// The name a span gives the part `j` a label named: [`UNCERTAIN`] where it is the bone's own
/// part `own` (no other part read), else [`part_name`].
pub(super) fn span_part(flesh: &Flesh, s: &Skeleton, j: usize, own: usize) -> String {
    if j == own {
        UNCERTAIN.to_owned()
    } else {
        part_name(flesh, s, j)
    }
}

/// The name of part `i` of `flesh`, its bone's in `s` where it is a bone's.
pub(super) fn part_name(flesh: &Flesh, s: &Skeleton, i: usize) -> String {
    match flesh.part_of(i) {
        PartOf::Bone(b) => s.bones().get(b).map_or_else(|| format!("bone {b}"), |x| x.name.clone()),
        PartOf::Swell(k) => format!("swell {k}"),
    }
}

/// The station of bone `bone` (numbered as the flesh numbers its bones, `PartOf::Bone(i)` the
/// skeleton's bone `i`, as [`Skeleton::of_body`] and the recipe's body both number them) at `t`
/// along it, read from the field of `flesh` with points `band` metres apart on each ray
/// (NERVUS.md, "The outline read from the field"). Not measured, with the place and the reason,
/// where any certificate fails: the bone's point not certified inside, a chain that does not
/// close, a trace that does not reach the first ray, the ceiling of readings; and with
/// [`Parts::Own`], a station any of whose rays meets another part's surface.
pub fn read(flesh: &Flesh, s: &Skeleton, bone: usize, t: f64, band: f64, parts: Parts) -> Result<Outline, NotMeasured> {
    read_by(&|q| flesh.value(q), flesh, s, bone, t, band, parts)
}

/// [`read`] with the body's field read through `field` (the calibration's worst slack: a field
/// that errs by up to the slack). Private: it mints readings for whatever `field` gives.
fn read_by(field: &dyn Fn([f32; 3]) -> f32, flesh: &Flesh, s: &Skeleton, bone: usize, t: f64, band: f64, parts: Parts) -> Result<Outline, NotMeasured> {
    read_within(field, flesh, s, bone, t, band, parts, MAX_EVALUATIONS)
}

/// [`read_by`] with the ceiling `limit` in place of [`MAX_EVALUATIONS`] (the ceiling's test).
#[allow(clippy::too_many_arguments, reason = "read_by's arguments and the ceiling, private")]
fn read_within(field: &dyn Fn([f32; 3]) -> f32, flesh: &Flesh, s: &Skeleton, bone: usize, t: f64, band: f64, parts: Parts, limit: usize) -> Result<Outline, NotMeasured> {
    let b = s.bones().get(bone).ok_or_else(|| NotMeasured::new(format!("no bone {bone}")))?;
    if !(band.is_finite() && band >= BAND.0 && band <= BAND.1) {
        return Err(NotMeasured::new(format!("a band of {band} m: from {} to {} m", BAND.0, BAND.1)));
    }
    if !(t.is_finite() && t >= f64::from(crate::caro::ALONG.0) && t <= f64::from(crate::caro::ALONG.1)) {
        return Err(NotMeasured::new(format!("station {t} is not along the bone")));
    }
    let fr = frame(b).ok_or_else(|| NotMeasured::new(format!("'{}' has no length: no plane is square to it", b.name)))?;
    let own = (0..flesh.parts()).find(|&i| flesh.part_of(i) == PartOf::Bone(bone));
    if parts == Parts::Own && own.is_none() {
        return Err(NotMeasured::new(format!("'{}' has no flesh of its own to read", b.name)));
    }
    let head = b.head.map(f64::from);
    let along = sub(b.tail.map(f64::from), head);
    let c = [0, 1, 2].map(|k| head[k] + t * along[k]);
    let far = match flesh.reach_box(0.0) {
        Some((lo, hi)) => (0..3).map(|k| (f64::from(lo[k]) - c[k]).abs().max((f64::from(hi[k]) - c[k]).abs())).map(|x| x * x).sum::<f64>().sqrt() * 1.01,
        None => 10.0,
    };
    let name = format!("'{}' at {t}", b.name);
    let mut rd = Reader { field, scale: f64::from(flesh.scale()), c, fr, c1: norm1(c), evals: 0, most_slack: 0.0, most_eta: 0.0 };
    let refuse = |why: String, rd: &Reader<'_>| Err(NotMeasured::new(format!("not proved at {name}: {why} ({} readings)", rd.evals)));

    // The bone's point, and the trace out along ray 0 by free discs.
    let start = rd.read(c);
    if start.side != Side::In || start.disc.r <= 0.0 {
        return refuse(format!("the bone's point is not certified inside (the field reads {:e} there, its slack {:e})", start.v, start.sigma), &rd);
    }
    // The field is read at `c` rounded to `f32`: the disc there must hold `c` itself (the
    // origin of the plane), or the trace does not start from the bone's point.
    if !holds_origin(&start.disc) {
        return refuse(format!("the disc read at the bone's point ({:e} m across, its centre {:e} m off in the plane where the point was rounded) does not hold the point", start.disc.r, dist2(start.disc.at, [0.0, 0.0])), &rd);
    }
    let ray0 = (0.0, 1.0);
    let mut trace = vec![start.disc];
    let mut t0 = 0.0;
    let mut last = start;
    while rd.evals < limit {
        if last.disc.r < band / 4.0 {
            break;
        }
        let next = t0 + 0.9 * last.disc.r;
        let p = rd.read(rd.at(ray0, next));
        if p.side != Side::In || p.disc.r <= 0.0 || !p.disc.meets(trace.last().unwrap_or(&p.disc)) {
            break;
        }
        trace.push(p.disc);
        t0 = next;
        last = p;
    }
    let first = match find(&mut rd, 0.0, t0 + last.v.abs(), band, far) {
        Found::Pair(tc, a, b) => Ray { theta: 0.0, tc, inner: a.disc, outer: b.disc },
        Found::Miss(why) => return refuse(format!("ray 0 finds no certified pair: {why}"), &rd),
    };
    // The trace must reach the first ray's inner disc.
    let mut joined = trace.last().is_some_and(|d| d.meets(&first.inner));
    while !joined && rd.evals < limit && last.disc.r > 0.0 {
        let next = t0 + 0.9 * last.disc.r;
        if next >= first.tc {
            break;
        }
        let p = rd.read(rd.at(ray0, next));
        if p.side != Side::In || p.disc.r <= 0.0 || !trace.last().is_some_and(|d| p.disc.meets(d)) {
            break;
        }
        trace.push(p.disc);
        t0 = next;
        last = p;
        joined = p.disc.meets(&first.inner);
    }
    if !joined {
        return refuse(format!("the trace of free discs from the bone's point does not reach ray 0's inner disc ({} discs, last {:e} m out)", trace.len(), t0), &rd);
    }

    // The rays round the station, each labelled by part as it is kept (the labels' readings of
    // the parts count toward the ceiling with the body's).
    let mut labeller = Labeller { rule: own.and_then(|_| Rule::of(flesh, bone)), half: band / 2.0, evals: 0 };
    let label_of = |l: &mut Labeller<'_>, rd: &Reader<'_>, ray: &Ray| l.label(rd.at(dmath::sin_cos_f64(ray.theta), ray.tc));
    let next_step = |r: &Ray| (GROW * r.inner.r.min(r.outer.r) / (r.outer.at[0] * r.outer.at[0] + r.outer.at[1] * r.outer.at[1]).sqrt()).min(STEP_MOST);
    let mut step = next_step(&first);
    let mut labels = vec![label_of(&mut labeller, &rd, &first)];
    let mut rays = vec![first];
    let mut miss = String::new();
    // The last kept ray's pair, for what a refusal says of the floor.
    let mut kept: Option<(Point, Point)> = None;
    while let Some(last) = rays.last() {
        let used = rd.evals + labeller.evals;
        if used >= limit {
            let share = last.theta / TAU;
            let total = if share > 0.0 { used as f64 / share } else { f64::INFINITY };
            return refuse(
                format!(
                    "past {limit} readings of the body and its parts ({} and {}) with {:.1}% of the way round closed (about {total:.0} would be needed; a band of about {:.2e} m would fit, the engine's estimate from that share)",
                    rd.evals,
                    labeller.evals,
                    share * 100.0,
                    band * total / limit as f64
                ),
                &rd,
            );
        }
        if step < STEP_LEAST {
            let floor = kept.as_ref().map_or_else(String::new, |(a, b)| format!("; at the last ray kept {}", floor_note(band, a, b)));
            return refuse(
                format!(
                    "the chain does not close near {:.6} rad ({:.3} deg): the step fell under {STEP_LEAST:e} rad; the last discs kept {:e} m inside and {:e} m outside, the slack {:e} m; {miss}{floor}",
                    last.theta,
                    last.theta * 180.0 / dmath::PI,
                    last.inner.r,
                    last.outer.r,
                    rd.most_slack
                ),
                &rd,
            );
        }
        if last.theta + step >= TAU {
            if last.outer.meets(&rays[0].outer) {
                break;
            }
            step = (TAU - last.theta) / 2.0;
            continue;
        }
        let (theta, guess, inner, outer) = (last.theta + step, last.tc, last.inner, last.outer);
        match find(&mut rd, theta, guess, band, far) {
            Found::Pair(tc, a, b) if a.disc.meets(&inner) && b.disc.meets(&outer) => {
                let ray = Ray { theta, tc, inner: a.disc, outer: b.disc };
                step = next_step(&ray);
                labels.push(label_of(&mut labeller, &rd, &ray));
                rays.push(ray);
                kept = Some((a, b));
            }
            Found::Pair(..) => {
                miss = format!("at {theta:.6} rad the pair found does not meet the last ray's discs");
                step /= 2.0;
            }
            Found::Miss(why) => {
                miss = why;
                step /= 2.0;
            }
        }
    }
    let part_evals = labeller.evals;

    // The certificate, whole, in one place (the loop above kept every ray by it already).
    let pairs: Vec<(Disc, Disc)> = rays.iter().map(|r| (r.inner, r.outer)).collect();
    if let Err(why) = certify(&trace, &pairs) {
        return refuse(why, &rd);
    }

    // Spans of rays by which part each crossing is.
    let mut spans: Vec<Span> = Vec::new();
    let mut spans_left = 0usize;
    let mut current: Option<(usize, Met)> = None;
    for (ray, &label) in rays.iter().zip(&labels) {
        match (label, current) {
            (Some(l), Some(cur)) if l == cur => {
                if let Some(sp) = spans.last_mut().filter(|_| spans_left == 0) {
                    sp.to = ray.theta;
                    sp.rays += 1;
                }
            }
            (Some((j, met)), _) => {
                if spans.len() < MAX_SPANS {
                    spans.push(Span { part: own.map_or_else(|| part_name(flesh, s, j), |o| span_part(flesh, s, j, o)), met, from: ray.theta, to: ray.theta, rays: 1 });
                } else {
                    spans_left += 1;
                }
            }
            (None, _) => {}
        }
        current = label;
    }
    let fused: Vec<&Span> = spans.iter().filter(|sp| sp.met == Met::Another).collect();
    let refused = (parts == Parts::Own && (!fused.is_empty() || spans_left > 0)).then(|| {
        let list: Vec<String> = fused.iter().map(|sp| format!("'{}' from {:.4} to {:.4} rad ({} rays)", sp.part, sp.from, sp.to, sp.rays)).collect();
        format!("fused with another part at {name}: its surface there is {}{}, not '{}''s own", list.join(", "), if spans_left > 0 { format!(" and {spans_left} spans more") } else { String::new() }, b.name)
    });

    // The intervals (NERVUS.md, "The readings").
    let eta = rd.most_eta;
    let widen = |lo: f64, hi: f64| {
        let pad = eta + 4.0 * U * (lo.abs() + hi.abs());
        (lo - pad, hi + pad)
    };
    let support = |pick: &dyn Fn([f64; 2]) -> f64| {
        let lo = rays.iter().map(|r| pick(r.inner.at) + r.inner.r).fold(f64::NEG_INFINITY, f64::max);
        let hi = rays.iter().map(|r| pick(r.outer.at)).fold(f64::NEG_INFINITY, f64::max);
        widen(lo, hi)
    };
    let side_pos = support(&|p| p[0]);
    let side_neg = support(&|p| -p[0]);
    let front_i = support(&|p| p[1]);
    let back_i = support(&|p| -p[1]);
    let breadth_i = widen(side_pos.0 + side_neg.0, side_pos.1 + side_neg.1);
    let perimeter = |pts: &[[f64; 2]]| {
        let h = hull(pts);
        let n = h.len();
        let p: f64 = (0..n).map(|i| dist2(h[i], h[(i + 1) % n])).sum();
        (p, n as f64)
    };
    let rims: Vec<[f64; 2]> = rays
        .iter()
        .map(|r| {
            let (sn, cs) = dmath::sin_cos_f64(r.theta);
            let reach = r.inner.r * (1.0 - 1.0e-12);
            [r.inner.at[0] + reach * cs, r.inner.at[1] + reach * sn]
        })
        .collect();
    let outs: Vec<[f64; 2]> = rays.iter().map(|r| r.outer.at).collect();
    let (p_in, n_in) = perimeter(&rims);
    let (p_out, n_out) = perimeter(&outs);
    let tape_i = (p_in * (1.0 - (n_in + 4.0) * U) - 4.0 * eta, p_out * (1.0 + (n_out + 4.0) * U) + 2.0 * PI_UP * eta + 4.0 * eta);
    let from = format!("the field of a caro body at {name}, band {band:e} m, {} rays{}; {RESTS_ON}", rays.len(), joined_note(&spans, spans_left, "rays"));
    // Which instrument by number (0 breadth, 1 depth, 2 tape): the gate's scan allows the
    // instrument type only as a private static's.
    let reading = |which: u8, (lo, hi): (f64, f64)| -> Measured {
        let inst = match which {
            0 => &BREADTH,
            1 => &DEPTH,
            _ => &TAPE,
        };
        if let Some(why) = &refused {
            return not_measured(why.clone());
        }
        if !(lo.is_finite() && hi.is_finite() && lo <= hi) {
            return not_measured(format!("the interval [{lo:e}, {hi:e}] at {name} is empty"));
        }
        let mid = lo + (hi - lo) / 2.0;
        inst.within(mid, up((hi - mid).max(mid - lo), 2), from.clone())
    };
    let least_disc = rays.iter().map(|r| r.inner.r.min(r.outer.r)).fold(f64::INFINITY, f64::min);
    Ok(Outline {
        bone: b.name.clone(),
        t,
        band,
        breadth: reading(0, breadth_i),
        front: reading(1, front_i),
        back: reading(1, back_i),
        tape: reading(2, tape_i),
        area: not_measured(format!("{AREA_NOT_MEASURED} (at {name})")),
        rays: rays.len(),
        evaluations: rd.evals,
        part_evaluations: part_evals,
        most_slack: rd.most_slack,
        least_disc,
        spans,
        spans_left,
    })
}

/// The instruments of this file with their cases: what the gate calibrates.
pub fn calibrated() -> &'static [Calibrated] {
    static LIST: [Calibrated; 3] = [Calibrated::new(&BREADTH, cases::breadth), Calibrated::new(&DEPTH, cases::depth), Calibrated::new(&TAPE, cases::tape)];
    &LIST
}

mod cases;

#[cfg(test)]
mod tests {
    use super::*;

    fn run_all() -> Vec<String> {
        calibrated().iter().flat_map(|e| e.run().failures).collect()
    }

    /// Discs of radius `r` centred on a circle of radius `big` about `o`, at `n` angles from `from`
    /// to `to` (radians), one a ray.
    fn ring(o: [f64; 2], big: f64, r: f64, n: usize, from: f64, to: f64) -> Vec<Disc> {
        (0..n)
            .map(|i| {
                let (sn, cs) = dmath::sin_cos_f64(from + (to - from) * i as f64 / n as f64);
                Disc { at: [o[0] + big * cs, o[1] + big * sn], r }
            })
            .collect()
    }

    /// The certificate's direct checks (NERVUS.md, "The chains"), each failure named: discs by
    /// hand that overlap round the point (certified), the same with the outer discs just apart
    /// (a polygon edge between two of them then leaves their union: refused), a gap at the
    /// closure, a chain that does not wind round the point; a disc read off the plane, which must
    /// be no wider than the ball's cut; and review 1's hook, a section not star-shaped about the
    /// bone's point, which must be refused at every band tried.
    fn direct() -> Vec<String> {
        let mut out = Vec::new();
        let (n, tau) = (32usize, 2.0 * dmath::PI);
        let chord = 2.0 * 0.055 * dmath::sin_f64(dmath::PI / n as f64);
        let rays = |outer_r: f64, to: f64, o: [f64; 2]| -> Vec<(Disc, Disc)> { ring(o, 0.045, 0.006, n, 0.0, to).into_iter().zip(ring(o, 0.055, outer_r, n, 0.0, to)).collect() };
        let trace = [Disc { at: [0.0, 0.0], r: 0.04 }];
        if let Err(why) = certify(&trace, &rays(0.006, tau, [0.0, 0.0])) {
            out.push(format!("direct: discs that overlap round the point were refused: {why}"));
        }
        // The outer discs 1 % short of touching: the polygon's edges leave their union.
        if certify(&trace, &rays(chord / 2.0 / 1.01, tau, [0.0, 0.0])).is_ok() {
            out.push("direct: outer discs just apart were taken to overlap".into());
        }
        // Rays over 300 degrees only: the last outer disc is far from the first.
        if certify(&trace, &rays(0.006, tau * 300.0 / 360.0 * 32.0 / 31.0, [0.0, 0.0])).is_ok() {
            out.push("direct: a chain with a gap at the closure was certified".into());
        }
        // A ring about (6 cm, 0) whose nearest inner disc the trace reaches: it does not wind
        // round the point.
        let away: Vec<(Disc, Disc)> = ring([0.06, 0.0], 0.045, 0.006, n, dmath::PI, dmath::PI + tau).into_iter().zip(ring([0.06, 0.0], 0.055, 0.006, n, dmath::PI, dmath::PI + tau)).collect();
        match certify(&[Disc { at: [0.0, 0.0], r: 0.012 }], &away) {
            Ok(()) => out.push("direct: a chain that does not wind round the point was certified".into()),
            Err(why) if !why.contains("wind") => out.push(format!("direct: the chain away from the point was refused for another reason: {why}")),
            Err(_) => {}
        }
        // A disc read 5 mm off the plane of the round bone's station: no wider than the cut of
        // its free ball, sqrt((|v| - sigma)^2 - z^2).
        let (flesh, s) = cases::far_capsule();
        let b = &s.bones()[0];
        let fr = frame(b).unwrap_or_else(|| panic!("a frame"));
        let c = [10.0, 0.0, 0.2];
        let plain = |q: [f32; 3]| flesh.value(q);
        let mut rd = Reader { field: &plain, scale: f64::from(flesh.scale()), c, fr, c1: norm1(c), evals: 0, most_slack: 0.0, most_eta: 0.0 };
        let z = 5.0e-3;
        let p = rd.read([0, 1, 2].map(|k| c[k] + 0.03 * fr[1][k] + z * fr[0][k]));
        let free = p.v.abs() - p.sigma;
        let cut = (free * free - z * z).sqrt();
        if p.disc.r.is_nan() || cut.is_nan() || p.disc.r > cut {
            out.push(format!("direct: a disc read {z} m off the plane is {:e} m across, wider than its ball's cut {cut:e}", p.disc.r));
        }
        let (flesh, s) = cases::hook_body();
        for band in [1.0e-4, 1.0e-3, 3.0e-3] {
            if let Ok(o) = read(&flesh, &s, 0, 0.5, band, Parts::Whole) {
                out.push(format!("direct: the hook, not star-shaped about the bone's point, was read at band {band}: tape {:?}", o.tape.map(|r| r.value())));
            }
        }
        out
    }

    /// The certificate holds its direct checks.
    #[test]
    fn the_certificate_holds_its_direct_checks() {
        let failures = direct();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Every instrument here holds its calibration (the gate runs the same list).
    #[test]
    fn every_field_instrument_holds_its_calibration() {
        let failures = run_all();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// The seeded faults fail the calibration or the certificate's direct checks: the slack taken
    /// as 0, a disc's radius taken as `|v|` (both caught by the capsule read through a field that
    /// errs by 0.99 of its slack away from zero, the worst the slack allows), the inside taken
    /// where the field is positive, a disc's height off the plane dropped (the disc read off the
    /// plane), and the overlap loosened by 2 (the outer discs just apart; review 1's two seeds,
    /// which passed every case before).
    #[test]
    fn every_seeded_fault_fails_the_calibration() {
        let none = Faults::default();
        for (name, f, caught_by) in [
            ("slack taken as 0", Faults { slack_zero: true, ..none }, "worst slack"),
            ("radius |v|", Faults { radius_v: true, ..none }, "worst slack"),
            ("inside where positive", Faults { wrong_sign: true, ..none }, "capsule"),
            ("height off the plane dropped", Faults { z_dropped: true, ..none }, "off the plane"),
            ("overlap loosened by 2", Faults { overlap_loose: true, ..none }, "just apart"),
        ] {
            FAULTS.with(|c| c.set(f));
            let mut failures = run_all();
            failures.extend(direct());
            FAULTS.with(|c| c.set(Faults::default()));
            assert!(failures.iter().any(|x| (x.starts_with("field.") || x.starts_with("direct:")) && x.contains(caught_by)), "{name}: no case of '{caught_by}' failed: {failures:?}");
        }
    }

    /// Every station of the calibration is read (none dropped unseen), and the report has one
    /// line a station.
    #[test]
    fn every_field_station_is_read() {
        let unread = cases::unread();
        assert!(unread.is_empty(), "{}", unread.join("\n"));
        let report = cases::report();
        assert_eq!(report.lines().count(), cases::STATIONS, "{report}");
        // The lines go to the file this names (a report for NERVUS.md; tests print nothing).
        if let Ok(path) = std::env::var("SPECULA_AMBITUS_CASES_REPORT") {
            let _ = std::fs::write(&path, report.clone() + "\n");
        }
        for entry in calibrated() {
            let per = if entry.name() == "field.depth" { 2 * cases::STATIONS } else { cases::STATIONS };
            assert_eq!(entry.cases().len(), per, "{}", entry.name());
        }
    }

    /// The fused station is refused by name: the bent limbs at the lower bone's head, where its
    /// plane cuts the upper bone's flesh too; read whole, it is measured.
    #[test]
    fn a_station_fused_with_another_part_is_not_measured_by_name() {
        let (flesh, s) = cases::bent_body();
        let own = read(&flesh, &s, 1, 0.0, 2.0e-3, Parts::Own).unwrap_or_else(|e| panic!("{}", e.why()));
        let why = own.breadth.as_ref().err().map(|e| e.why().to_owned()).unwrap_or_default();
        assert!(why.contains("fused with") && why.contains("'upper'"), "{own:?}");
        assert!(own.spans.iter().any(|sp| sp.met == Met::Another && sp.part == "upper"), "{:?}", own.spans);
        let whole = read(&flesh, &s, 1, 0.0, 2.0e-3, Parts::Whole).unwrap_or_else(|e| panic!("{}", e.why()));
        assert!(whole.breadth.is_ok() && whole.tape.is_ok(), "{whole:?}");
        // Away from the join every ray is the lower bone's own.
        let mid = read(&flesh, &s, 1, 0.5, 2.0e-3, Parts::Own).unwrap_or_else(|e| panic!("{}", e.why()));
        assert!(mid.spans.is_empty() && mid.tape.is_ok(), "{:?}", mid.spans);
    }

    /// The search keeps the chain near the floor (NERVUS.md, "The search keeps the chain"): the
    /// round bone 10 m out whose round section lies 2 cm off its point, so that the crossing moves
    /// along the rays as they turn, reads at bands from 1.1 to 1.2 times `2σ`. Before every kept
    /// pair was centred within half its least disc, a pair kept up to `W/16` off its crossing left
    /// a disc the next, centred, could not reach, and halving the step never helped: all three
    /// were refused (seen).
    #[test]
    fn the_chain_closes_near_the_floor() {
        let (flesh, s) = cases::far_offset();
        let sigma = f64::from(flesh.slack([10.08, 0.08, 0.28]));
        for over in [1.1, 1.15, 1.2] {
            let band = 2.0 * sigma * over;
            let o = read(&flesh, &s, 0, 0.5, band, Parts::Own).unwrap_or_else(|e| panic!("band {band:e} ({over} of 2 sigma): {}", e.why()));
            assert!(o.tape.is_ok() && o.breadth.is_ok(), "band {band:e}: {o:?}");
        }
    }

    /// The trace starts from the bone's point: where the field read at `c` rounded to `f32` frees
    /// a disc that does not reach back to `c` (a field crafted to read just past its slack
    /// there, on a skewed bone whose point `f32` cannot hold), the station is refused. Without
    /// the check it was read (seen).
    #[test]
    fn the_start_disc_must_hold_the_bones_point() {
        let (flesh, s) = cases::skew_body();
        let (bone, t) = (0usize, 1.0 / 3.0);
        let b = &s.bones()[bone];
        let fr = frame(b).unwrap();
        let head = b.head.map(f64::from);
        let c = [0, 1, 2].map(|k| head[k] + t * (f64::from(b.tail[k]) - head[k]));
        let qc = c.map(|x| x as f32);
        let plain = |q: [f32; 3]| flesh.value(q);
        let mut probe = Reader { field: &plain, scale: f64::from(flesh.scale()), c, fr, c1: norm1(c), evals: 0, most_slack: 0.0, most_eta: 0.0 };
        let p = probe.read(c);
        let off = dist2(p.disc.at, [0.0, 0.0]);
        assert!(off > 0.0, "the point must not be held by f32 exactly");
        // A value whose disc is positive and shorter than the centre's offset.
        let lose = p.v.abs() - p.sigma - p.disc.r;
        let mut v = -((p.sigma + lose + off / 2.0) as f32);
        let mut found = None;
        for _ in 0..4096 {
            let crafted = |q: [f32; 3]| if q == qc { v } else { flesh.value(q) };
            let mut rd = Reader { field: &crafted, scale: f64::from(flesh.scale()), c, fr, c1: norm1(c), evals: 0, most_slack: 0.0, most_eta: 0.0 };
            let q = rd.read(c);
            if q.side == Side::In && q.disc.r > 0.0 && !holds_origin(&q.disc) {
                found = Some(v);
                break;
            }
            v = if q.disc.r <= 0.0 { f32::from_bits(v.to_bits() + 1) } else { f32::from_bits(v.to_bits() - 1) };
        }
        let v = found.expect("a value whose disc is positive and misses the point");
        let crafted = |q: [f32; 3]| if q == qc { v } else { flesh.value(q) };
        let why = read_by(&crafted, &flesh, &s, bone, t, 1.0e-3, Parts::Own).err().map(|e| e.why().to_owned()).unwrap_or_default();
        assert!(why.contains("does not hold the point"), "{why}");
        // With the field as it is, the station reads.
        assert!(read(&flesh, &s, bone, t, 1.0e-3, Parts::Own).is_ok());
    }

    /// A band under the field's floor is not proved, with the place and a band that would serve.
    #[test]
    fn a_band_under_the_floor_is_refused_with_numbers() {
        let (flesh, s) = cases::far_capsule();
        let why = read(&flesh, &s, 0, 0.5, 2.0e-5, Parts::Own).err().map(|e| e.why().to_owned()).unwrap_or_default();
        assert!(why.starts_with("not proved") && why.contains("would serve"), "{why}");
        for bad in [0.0, -1.0, f64::NAN, 1.0] {
            assert!(read(&flesh, &s, 0, 0.5, bad, Parts::Own).is_err(), "band {bad}");
        }
    }

    /// The ceiling holds every reading, the parts' included (the labels are read as each ray is
    /// kept): the round bone at 1 mm read under a ceiling between its body's readings and its
    /// body's and parts' together is refused past the ceiling, naming the band that would fit,
    /// and that band reads under the same ceiling. Before the parts were counted it was read
    /// (seen).
    #[test]
    fn past_the_ceiling_is_refused_with_the_band_that_would_fit() {
        let (flesh, s) = cases::skew_body();
        let plain = |q: [f32; 3]| flesh.value(q);
        let band = 1.0e-3;
        let whole = read(&flesh, &s, 0, 0.5, band, Parts::Own).unwrap_or_else(|e| panic!("{}", e.why()));
        assert!(whole.part_evaluations > 0, "{whole:?}");
        let limit = whole.evaluations + whole.part_evaluations / 2;
        let why = read_within(&plain, &flesh, &s, 0, 0.5, band, Parts::Own, limit).err().map(|e| e.why().to_owned()).unwrap_or_default();
        assert!(why.contains(&format!("past {limit} readings of the body and its parts")) && why.contains("would fit"), "{why}");
        let fit: f64 = why.split("a band of about ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("no band named: {why}"));
        assert!(fit > band, "{why}");
        let o = read_within(&plain, &flesh, &s, 0, 0.5, fit, Parts::Own, limit).unwrap_or_else(|e| panic!("the band named, {fit:e}: {}", e.why()));
        assert!(o.evaluations + o.part_evaluations <= limit && o.tape.is_ok(), "{o:?}");
    }

    /// A crossing not certainly own nor another's, with no other part read, is named `uncertain`
    /// (as the mesh instrument names it), never after the bone itself.
    #[test]
    fn a_crossing_with_no_other_part_read_is_named_uncertain() {
        let (flesh, s) = cases::apart_body();
        let o = read(&flesh, &s, 0, 0.5, 2.0e-3, Parts::Own).unwrap_or_else(|e| panic!("{}", e.why()));
        assert!(!o.spans.is_empty(), "the case met no uncertain crossing");
        assert!(o.spans.iter().all(|sp| sp.part == UNCERTAIN && sp.met == Met::Joined), "{:?}", o.spans);
        assert!(o.tape.as_ref().is_ok_and(|r| r.from().contains("joined with 'uncertain'")), "{:?}", o.tape);
    }
}
