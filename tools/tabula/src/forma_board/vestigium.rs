//! The trace (FORM_MEND T.1): a member's section at a station, normalised by its own box, as
//! `rho` at 72 angles and its harmonics to order 8, for the references and for our own figure
//! alike, and where ours differs (`tabula form-board --trace`).
//!
//! The frame of a section: `x` toward the body's left (a limb's outer side: only the left limbs
//! are traced), `z` forward. The loop is normalised by its own box: `(x - x_c) / b`,
//! `(z - z_c) / d`, with `b` and `d` the box's half-breadth and half-depth and `(x_c, z_c)` its
//! middle. `rho(theta)` is the distance from the box's middle to the loop along the ray at
//! `theta` from the front, turning toward the left: the ray's direction is `(sin theta,
//! cos theta)`. An ellipse gives 1 at every angle; a box `sqrt 2` at its corners.
//!
//! The harmonics are T.1's, `rho = a_0 + sum_k (a_k cos k theta + b_k sin k theta)`. With
//! `theta` from the front, a box's corners lie at 45 degrees, where `cos 4 theta` is -1: **a
//! box's `a_4` is negative** (a superellipse of exponent 4: -0.093). T.1's words ("positive:
//! full at the four corners") have the sign the other way; the formula is kept and the words
//! are the ones that are wrong.

use super::delineatio::{Canvas, SS};
use super::pictura::{Row, Tile};
use super::sectio::{self, Figure};

pub mod densa;
pub mod scriptura;

/// A point of a section, `(x, z)`.
pub type P2 = [f64; 2];

/// How many angles `rho` is sampled at: every 5 degrees.
pub const ANGLES: usize = 72;

/// The highest order of the harmonics.
pub const ORDER: usize = 8;

/// The angle of sample `j`, radians from the front, turning toward the body's left.
pub fn angle(j: usize) -> f64 {
    (j as f64 * 360.0 / ANGLES as f64).to_radians()
}

/// Two crossings of one ray nearer than this (in the box's units) are one: a ray through a
/// vertex meets the two edges that share it at the same place.
const SAME: f64 = 1e-9;

/// `rho` at the 72 angles of a loop already normalised by its box, with the box's middle at the
/// origin: the outermost crossing of each ray, how many rays cross the loop more than once (the
/// loop is then not star-shaped about the middle), and how many meet it nowhere (an open chain;
/// their `rho` is 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Rays {
    pub rho: [f64; ANGLES],
    pub many: usize,
    pub none: usize,
}

/// `a x b`, the `y` part of the cross product of two vectors of the level plane.
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The rays of a loop normalised by its box (its points in order; closed by the edge from the
/// last point to the first).
pub fn rays(pts: &[P2]) -> Rays {
    let (v, many, none) = rays_of(pts, ANGLES);
    let mut rho = [0.0; ANGLES];
    rho.copy_from_slice(&v);
    Rays { rho, many, none }
}

/// The rays of a loop normalised by its box at `count` angles evenly round the turn (sample `j` at
/// `j * 360 / count` degrees from the front, turning toward the left): `rho` (the outermost
/// crossing; 0 where a ray meets nothing), how many rays cross more than once, how many meet nothing.
pub fn rays_of(pts: &[P2], count: usize) -> (Vec<f64>, usize, usize) {
    let mut rho = vec![0.0; count];
    let (mut many, mut none) = (0, 0);
    let n = pts.len();
    for (j, r) in rho.iter_mut().enumerate() {
        let th = (j as f64 * 360.0 / count as f64).to_radians();
        let u = [th.sin(), th.cos()];
        let mut ts: Vec<f64> = Vec::new();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let den = cross(u, e);
            if den.abs() < 1e-15 {
                continue;
            }
            // origin + t u = a + s e.
            let t = cross(a, e) / den;
            let s = cross(a, u) / den;
            // Both ends taken, a little beyond: a ray through a vertex must not slip between its
            // two edges by a rounding; the two crossings it then makes are one (below).
            if t > SAME && (-SAME..=1.0 + SAME).contains(&s) {
                ts.push(t);
            }
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < SAME);
        match ts.last() {
            Some(&t) => *r = t,
            None => none += 1,
        }
        if ts.len() > 1 {
            many += 1;
        }
    }
    (rho, many, none)
}

/// A member with a left and a right half (the trunk): `rho(theta)` and `rho(-theta)` averaged,
/// and the greatest difference of the two halves.
pub fn mirrored(rho: &[f64; ANGLES]) -> ([f64; ANGLES], f64) {
    let mut out = [0.0; ANGLES];
    let mut most = 0.0f64;
    for j in 0..ANGLES {
        let k = (ANGLES - j) % ANGLES;
        out[j] = (rho[j] + rho[k]) * 0.5;
        most = most.max((rho[j] - rho[k]).abs());
    }
    (out, most)
}

/// The harmonics of `rho` to order 8: `rho(theta) = a_0 + sum_k (a_k cos k theta + b_k sin k
/// theta)`. `b[0]` is always 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Harmonics {
    pub a: [f64; ORDER + 1],
    pub b: [f64; ORDER + 1],
}

impl Harmonics {
    /// The harmonics of the samples (exact for the 72 samples as a trigonometric sum).
    pub fn of(rho: &[f64; ANGLES]) -> Harmonics {
        let (mut a, mut b) = ([0.0; ORDER + 1], [0.0; ORDER + 1]);
        let n = ANGLES as f64;
        a[0] = rho.iter().sum::<f64>() / n;
        for k in 1..=ORDER {
            for (j, r) in rho.iter().enumerate() {
                let t = k as f64 * angle(j);
                a[k] += r * t.cos();
                b[k] += r * t.sin();
            }
            a[k] *= 2.0 / n;
            b[k] *= 2.0 / n;
        }
        Harmonics { a, b }
    }
    /// `rho_8` at `theta` (radians).
    pub fn at(&self, theta: f64) -> f64 {
        self.a[0] + (1..=ORDER).map(|k| self.a[k] * (k as f64 * theta).cos() + self.b[k] * (k as f64 * theta).sin()).sum::<f64>()
    }
    /// The mean of several, harmonic by harmonic.
    pub fn mean(hs: &[Harmonics]) -> Harmonics {
        let n = hs.len().max(1) as f64;
        let mut m = Harmonics { a: [0.0; ORDER + 1], b: [0.0; ORDER + 1] };
        for h in hs {
            for k in 0..=ORDER {
                m.a[k] += h.a[k] / n;
                m.b[k] += h.b[k] / n;
            }
        }
        m
    }
}

/// The remainder `rho - rho_8` where it is greatest: its value (with its sign) and its angle in
/// degrees.
pub fn remainder(rho: &[f64; ANGLES], h: &Harmonics) -> (f64, f64) {
    let mut best = (0.0f64, 0.0);
    for (j, r) in rho.iter().enumerate() {
        let v = r - h.at(angle(j));
        if v.abs() > best.0.abs() {
            best = (v, j as f64 * 360.0 / ANGLES as f64);
        }
    }
    best
}

/// The length round a closed polygon.
pub fn perimeter(pts: &[P2]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| (pts[(i + 1) % n][0] - pts[i][0]).hypot(pts[(i + 1) % n][1] - pts[i][1])).sum()
}

/// The convex hull of the points, counter-clockwise (the monotone chain).
pub fn hull(pts: &[P2]) -> Vec<P2> {
    let mut p: Vec<P2> = pts.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let turn = |o: P2, a: P2, b: P2| cross([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
    let mut lower: Vec<P2> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<P2> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The perimeter of the ellipse of half-axes `b` and `d` (the trapezoid rule over the whole
/// turn, which for a smooth periodic integrand is exact to the last places at this count).
pub fn ellipse_perimeter(b: f64, d: f64) -> f64 {
    const N: usize = 4096;
    let step = std::f64::consts::TAU / N as f64;
    (0..N).map(|i| (b * (i as f64 * step).cos()).hypot(d * (i as f64 * step).sin())).sum::<f64>() * step
}

/// A member's section at a station, traced (T.1). Lengths in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// The box: half-breadth, half-depth and middle.
    pub b: f64,
    pub d: f64,
    pub xc: f64,
    pub zc: f64,
    /// `rho` at the 72 angles (for a member with two halves, the halves averaged).
    pub rho: [f64; ANGLES],
    /// Rays that cross the loop more than once, and rays that meet it nowhere.
    pub many: usize,
    pub none: usize,
    /// For a member with two halves: the greatest difference of `rho(theta)` and `rho(-theta)`.
    pub halves: Option<f64>,
    pub h: Harmonics,
    /// The remainder `rho - rho_8` where greatest, and its angle (degrees).
    pub rem: (f64, f64),
    /// The loop's length round, and its convex hull's (the tape's).
    pub girth: f64,
    pub hull: f64,
    /// The tape's fullness: the hull's perimeter over the perimeter of the ellipse of half-axes
    /// `b` and `d`.
    pub fullness: f64,
    /// Where the loop is widest front to back: 0 at its back, 1 at its front
    /// ([`super::sectio::Shape::widest_at`]).
    pub widest_at: f64,
    /// Whether the cut's chain closed.
    pub closed: bool,
}

/// The section of a loop (its points in order, `(x, z)` in metres, in the frame above), or
/// `None` for a loop of no breadth or depth. `two_halves`: the trunk (its halves averaged, its
/// sines left out).
pub fn section(pts: &[P2], closed: bool, two_halves: bool) -> Option<Section> {
    if pts.len() < 3 {
        return None;
    }
    let e = pts.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |e, p| [e[0].min(p[0]), e[1].max(p[0]), e[2].min(p[1]), e[3].max(p[1])]);
    let (b, d) = ((e[1] - e[0]) * 0.5, (e[3] - e[2]) * 0.5);
    if b <= 0.0 || d <= 0.0 {
        return None;
    }
    let (xc, zc) = ((e[0] + e[1]) * 0.5, (e[2] + e[3]) * 0.5);
    let normal: Vec<P2> = pts.iter().map(|p| [(p[0] - xc) / b, (p[1] - zc) / d]).collect();
    let r = rays(&normal);
    let (rho, halves) = if two_halves {
        let (m, most) = mirrored(&r.rho);
        (m, Some(most))
    } else {
        (r.rho, None)
    };
    let mut h = Harmonics::of(&rho);
    if two_halves {
        h.b = [0.0; ORDER + 1];
    }
    let rem = remainder(&rho, &h);
    let hull_len = perimeter(&hull(pts));
    let lp = super::sectio::Loop { pts: pts.to_vec(), closed };
    let widest_at = super::sectio::shape(&lp).map_or(f64::NAN, |s| s.widest_at);
    Some(Section {
        b,
        d,
        xc,
        zc,
        rho,
        many: r.many,
        none: r.none,
        halves,
        h,
        rem,
        girth: perimeter(pts),
        hull: hull_len,
        fullness: hull_len / ellipse_perimeter(b, d),
        widest_at,
        closed,
    })
}

/// How many stations a region has (ESTIMATE, the lead's brief): at the middles of its eighths.
pub const PER_REGION: usize = 8;

/// The step of the scans that find the anchors, a fraction of stature (1.7 mm on a 1.75 m man);
/// the crotch and the armpit are then bisected to a millionth of stature.
const SCAN: f64 = 0.001;

/// The waist is the middle of the levels whose trunk is within this of its least breadth
/// (metres; ESTIMATE): a trunk that is a box has no one level of least breadth.
const WAIST_TIE: f64 = 0.001;

/// Where the waist is looked for, shares of the way from the crotch to the armpit (ESTIMATE):
/// the middle half. Its outer quarters hold the hip's widening below and the arm's junction
/// above, whose narrowing just under the armpit is not a waist (ours, 2026-12-17: its trunk
/// narrows all the way from the hip to 0.725 of stature, 0.88 of the way, and widens there only
/// as the arm joins).
const WAIST_WINDOW: [f64; 2] = [0.25, 0.75];

/// Where the scan for the crotch starts and ends, and where the scan for the armpit starts
/// (fractions of stature): below every crotch and above every armpit of an adult standing.
const CROTCH_FROM: f64 = 0.30;
const CROTCH_TO: f64 = 0.65;
const ARMPIT_FROM: f64 = 0.86;

/// The seat is the middle of the levels whose back stands within this of the furthest behind the
/// body's axis (metres; FORM_MEND T.1).
const SEAT_TIE: f64 = 0.001;

/// The rules the anchors are found by, on every mesh alike (said in every file).
pub const RULES: [&str; 4] = [
    "crotch: the lowest level (scanning up from 0.30 of stature) whose largest loop holds the midline (x = 0), bisected to 1e-6 of stature",
    "armpit: the highest level (scanning down from 0.86 of stature) whose cut has a run wholly to each side of the run that holds the midline (both arms apart from the trunk), bisected to 1e-6 of stature",
    "waist: the level of least breadth of the trunk's loop between the crotch and the armpit in the middle half of the way from the crotch to the armpit (WAIST_WINDOW, ESTIMATE: the six MPFB references put it at 0.53 to 0.65 of the way), the middle of the levels within 1 mm of the least; where those levels reach the window's edge the figure has no waist by this rule, and (ours) its waist is placed at the references' mean share of crotch to armpit, said beside its anchors",
    "seat: the level between the crotch and the waist (by the rule above, before any placing) where the back of the trunk's loop stands furthest behind the body's axis, the middle of the levels within 1 mm of the furthest; where those levels reach the crotch's or the waist's end of the scan the figure has no seat by this rule (flagged, not guessed)",
];

/// The anchors of a figure, heights from the floor in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchors {
    pub crotch: f64,
    pub waist: f64,
    pub armpit: f64,
    /// The least breadth's levels reach the edge of the window scanned: no waist by the rule
    /// (the rule's level is then `edge_waist`).
    pub edge: bool,
    pub edge_waist: f64,
    /// The share of crotch to armpit the waist was placed at instead, when it was.
    pub placed: Option<f64>,
    /// The seat by [`RULES`], or `None` when the back's furthest levels reach an end of the scan
    /// (a trunk with no back-most level between crotch and waist: flagged, not guessed).
    pub seat: Option<f64>,
    /// The middle of the back's furthest levels, whether or not it is a seat by the rule, and how
    /// far the back stands behind the axis there (metres).
    pub seat_level: f64,
    pub seat_back: f64,
    /// The second armpit by the loops ([`loop_armpit`]): printed beside the anchor, never used as one.
    pub armpit_loops: Option<f64>,
}

impl Anchors {
    /// The waist's share of the way from the crotch to the armpit.
    pub fn waist_share(&self) -> f64 {
        (self.waist - self.crotch) / (self.armpit - self.crotch)
    }
    /// The seat's share of the way from the crotch to the armpit (`None` with no seat).
    pub fn seat_share(&self) -> Option<f64> {
        self.seat.map(|y| (y - self.crotch) / (self.armpit - self.crotch))
    }
    /// A height's share of the way from the crotch to the armpit.
    pub fn share(&self, y: f64) -> f64 {
        (y - self.crotch) / (self.armpit - self.crotch)
    }
}

/// The seat between `crotch` and `waist` ([`RULES`]): the levels scanned every `step` from one
/// step above the crotch to one step below the waist; at each, how far the back of the trunk's
/// loop stands behind the axis. Returns the seat (`None` when the furthest levels reach an end of
/// the scan), the middle of the furthest levels and the back's distance there.
pub fn seat(fig: &Figure, axis: &sectio::BodyAxis, crotch: f64, waist: f64, step: f64) -> (Option<f64>, f64, f64) {
    let n = ((waist - crotch) / step).floor() as usize;
    let backs: Vec<(f64, f64)> = (1..n)
        .filter_map(|i| {
            let y = crotch + step * i as f64;
            trunk_loop(fig, y).map(|l| (y, axis.z_at(y) - l.extent()[2]))
        })
        .collect();
    let most = backs.iter().map(|b| b.1).fold(f64::MIN, f64::max);
    let tied: Vec<f64> = backs.iter().filter(|b| b.1 >= most - SEAT_TIE).map(|b| b.0).collect();
    let (Some(a), Some(b)) = (tied.first(), tied.last()) else { return (None, f64::NAN, f64::NAN) };
    let level = (a + b) * 0.5;
    let edge = backs.first().is_some_and(|w| w.0 >= *a) || backs.last().is_some_and(|w| w.0 <= *b);
    ((!edge).then_some(level), level, most)
}

/// The largest loop (by area) of the cut at `y` whose `x` spans the midline: the trunk's,
/// without arms held apart from it.
pub(super) fn trunk_loop(fig: &Figure, y: f64) -> Option<sectio::Loop> {
    sectio::loops(&sectio::cut(fig, y))
        .into_iter()
        .filter(|l| {
            let e = l.extent();
            e[0] < 0.0 && 0.0 < e[1]
        })
        .map(|l| (l.area(), l))
        .fold(None::<(f64, sectio::Loop)>, |best, (a, l)| if best.as_ref().is_none_or(|(b, _)| a > *b) { Some((a, l)) } else { best })
        .map(|(_, l)| l)
}

/// Whether both arms are apart from the trunk at `y`: a run wholly to each side of the run that
/// holds the midline.
fn arms_apart(fig: &Figure, y: f64) -> bool {
    let rs = sectio::runs(&sectio::cut(fig, y));
    let Some(t) = rs.iter().find(|r| r.x0 <= 0.0 && 0.0 <= r.x1) else { return false };
    rs.iter().any(|r| r.x1 < t.x0) && rs.iter().any(|r| r.x0 > t.x1)
}

/// Whether the cut at `y` shows the trunk's loop (the largest across the midline) as a loop of its
/// own with a loop wholly to each side of the midline (each arm a loop apart), by the loops and
/// not by spans of `x`: an arm before or behind the trunk may share its `x`.
fn arms_loops_apart(fig: &Figure, y: f64) -> bool {
    let ls = sectio::loops(&sectio::cut(fig, y));
    let across = |l: &sectio::Loop| {
        let e = l.extent();
        e[0] < 0.0 && 0.0 < e[1]
    };
    ls.iter().any(|l| across(l) && l.closed) && ls.iter().any(|l| l.extent()[1] < 0.0) && ls.iter().any(|l| l.extent()[0] > 0.0)
}

/// How finely the second armpit is bisected (metres).
const LOOP_ARMPIT_TOL: f64 = 0.0005;

/// The second armpit (the lead, 2026-12-17: a number to decide from, not a landmark; the anchor
/// stays [`Anchors::armpit`]): the highest level, scanning down from 0.86 of stature to the
/// crotch, at which the trunk's loop is a loop of its own with each arm a loop apart
/// ([`arms_loops_apart`]), bisected to 0.5 mm. `None` where no level shows it.
pub fn loop_armpit(fig: &Figure, s: f64, crotch: f64) -> Option<f64> {
    let step = SCAN * s;
    let down = ((ARMPIT_FROM * s - crotch) / step).floor() as usize;
    let hit = (0..=down).map(|i| ARMPIT_FROM * s - step * i as f64).find(|&y| arms_loops_apart(fig, y))?;
    if hit >= ARMPIT_FROM * s {
        return Some(hit);
    }
    Some(bisect(hit + step, hit, LOOP_ARMPIT_TOL, &|y| arms_loops_apart(fig, y)))
}

/// Bisects between `no` (where `holds` is false) and `yes` (where it is true) to `tol`.
fn bisect(mut no: f64, mut yes: f64, tol: f64, holds: &dyn Fn(f64) -> bool) -> f64 {
    while (yes - no).abs() > tol {
        let mid = (no + yes) * 0.5;
        if holds(mid) {
            yes = mid;
        } else {
            no = mid;
        }
    }
    yes
}

/// The crotch and the armpit by [`RULES`] (heights from the floor, metres), for a figure of
/// stature `s` in our convention: the first two of [`anchors`], without the waist's scan. The
/// trace's anchors and the fit (`adaequatio`) both take them from here: one rule.
pub fn crotch_and_armpit(fig: &Figure, s: f64) -> Result<(f64, f64), String> {
    let step = SCAN * s;
    let tol = 1e-6 * s;
    let spans = |y: f64| trunk_loop(fig, y).is_some();
    let steps = ((CROTCH_TO - CROTCH_FROM) / SCAN).round() as usize;
    let first = (0..=steps).map(|i| (CROTCH_FROM + SCAN * i as f64) * s).find(|&y| spans(y)).ok_or_else(|| {
        format!("no crotch: no level from {CROTCH_FROM} to {CROTCH_TO} of stature has a loop across the midline")
    })?;
    let crotch = if first <= CROTCH_FROM * s { first } else { bisect(first - step, first, tol, &spans) };
    let apart = |y: f64| arms_apart(fig, y);
    let down = ((ARMPIT_FROM * s - crotch) / step).floor() as usize;
    // Pick the upper end of the longest contiguous `apart` run between `crotch` and `ARMPIT_FROM`
    // (tie-breaking by highest `y`). Mirrors `specula_model::homo::forma::truncus::anchors`.
    let mut best: Option<(usize, usize)> = None;
    let mut cur_start: Option<usize> = None;
    let mut cur_len = 0usize;
    for i in 0..=down {
        let y = ARMPIT_FROM * s - step * i as f64;
        if apart(y) {
            if cur_start.is_none() {
                cur_start = Some(i);
                cur_len = 0;
            }
            cur_len += 1;
        } else if let Some(st) = cur_start.take() {
            if best.is_none_or(|(_, bl)| cur_len > bl) {
                best = Some((st, cur_len));
            }
            cur_len = 0;
        }
    }
    if let Some(st) = cur_start {
        if best.is_none_or(|(_, bl)| cur_len > bl) {
            best = Some((st, cur_len));
        }
    }
    let hit_i = best.map(|(st, _)| st).ok_or("no armpit: the arms are nowhere apart from the trunk above the crotch")?;
    let hit = ARMPIT_FROM * s - step * hit_i as f64;
    if hit >= ARMPIT_FROM * s {
        return Err(format!("no armpit: the arms are apart from the trunk already at {ARMPIT_FROM} of stature, where the scan starts"));
    }
    let armpit = bisect(hit + step, hit, tol, &apart);
    if armpit <= crotch {
        return Err(format!("the armpit ({:.4}) is not above the crotch ({:.4})", armpit / s, crotch / s));
    }
    Ok((crotch, armpit))
}

/// The anchors by [`RULES`], for a figure of stature `s` in our convention, its axis `axis`.
pub fn anchors(fig: &Figure, s: f64, axis: &sectio::BodyAxis) -> Result<Anchors, String> {
    let step = SCAN * s;
    let (crotch, armpit) = crotch_and_armpit(fig, s)?;
    let (lo, hi) = (crotch + WAIST_WINDOW[0] * (armpit - crotch), crotch + WAIST_WINDOW[1] * (armpit - crotch));
    let n = ((hi - lo) / step).floor() as usize;
    let widths: Vec<(f64, f64)> = (0..=n)
        .filter_map(|i| {
            let y = lo + step * i as f64;
            trunk_loop(fig, y).map(|l| {
                let e = l.extent();
                (y, e[1] - e[0])
            })
        })
        .collect();
    let least = widths.iter().map(|w| w.1).fold(f64::MAX, f64::min);
    let tied: Vec<f64> = widths.iter().filter(|w| w.1 <= least + WAIST_TIE).map(|w| w.0).collect();
    let (Some(a), Some(b)) = (tied.first(), tied.last()) else { return Err("no waist: the trunk has no loop between the crotch and the armpit".to_owned()) };
    let edge = widths.first().is_some_and(|w| w.0 >= *a) || widths.last().is_some_and(|w| w.0 <= *b);
    let waist = (a + b) * 0.5;
    let (seat, seat_level, seat_back) = seat(fig, axis, crotch, waist, step);
    let armpit_loops = loop_armpit(fig, s, crotch);
    Ok(Anchors { crotch, waist, armpit, edge, edge_waist: waist, placed: None, seat, seat_level, seat_back, armpit_loops })
}

/// A member traced, and how its loop is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Member {
    Trunk,
}

impl Member {
    pub fn name(self) -> &'static str {
        match self {
            Member::Trunk => "trunk",
        }
    }
    /// How it is cut, in the files' words.
    pub fn how(self) -> &'static str {
        match self {
            Member::Trunk => "the trunk from the crotch to the armpit, cut level; its loop the largest across the midline (the arms apart from it); its two halves averaged, cosines only",
        }
    }
    fn two_halves(self) -> bool {
        matches!(self, Member::Trunk)
    }
}

/// A station: a fraction inside a region between two anchors.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub member: Member,
    /// The region, and which of its eighths (1 to 8).
    pub region: &'static str,
    pub k: usize,
    /// The fraction inside the region, from its lower anchor.
    pub frac: f64,
    /// Height from the floor, metres.
    pub y: f64,
}

impl Station {
    pub fn name(&self) -> String {
        format!("{}.{}.{}", self.member.name(), self.region, self.k)
    }
}

/// The stations of a figure with these anchors: the trunk's lower region (crotch to waist), then
/// its upper (waist to armpit), eight each.
pub fn stations(a: &Anchors) -> Vec<Station> {
    let mut out = Vec::new();
    for (region, from, to) in [("lower", a.crotch, a.waist), ("upper", a.waist, a.armpit)] {
        for k in 1..=PER_REGION {
            let frac = (k as f64 - 0.5) / PER_REGION as f64;
            out.push(Station { member: Member::Trunk, region, k, frac, y: from + frac * (to - from) });
        }
    }
    out
}

/// One station of a figure, traced.
#[derive(Clone, Debug, PartialEq)]
pub struct Traced {
    pub station: Station,
    /// The body's axis (`z`, metres) at the station's height.
    pub axis_z: f64,
    pub section: Option<Section>,
}

/// A figure traced at every station.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub stature: f64,
    pub anchors: Anchors,
    pub rows: Vec<Traced>,
}

/// The loop of `member` at the station's height (its points `(x, z)`, metres) and whether it closed.
fn loop_at(fig: &Figure, st: &Station) -> Option<(Vec<P2>, bool)> {
    match st.member {
        Member::Trunk => trunk_loop(fig, st.y).map(|l| (l.pts, l.closed)),
    }
}

/// A figure in our convention (stature `s`, its axis) traced at every station of its anchors.
///
/// `waist_share`: where a figure with no waist by the rule (its least breadth at the window's
/// edge) has its waist placed, a share of crotch to armpit (the references' mean, for ours);
/// `None` leaves the rule's level, flagged.
pub fn trace(fig: &Figure, s: f64, axis: &sectio::BodyAxis, waist_share: Option<f64>) -> Result<Trace, String> {
    let mut anchors = anchors(fig, s, axis)?;
    if let (true, Some(share)) = (anchors.edge, waist_share) {
        anchors.waist = anchors.crotch + share * (anchors.armpit - anchors.crotch);
        anchors.placed = Some(share);
    }
    let rows = stations(&anchors)
        .into_iter()
        .map(|st| {
            let section = loop_at(fig, &st).and_then(|(pts, closed)| section(&pts, closed, st.member.two_halves()));
            Traced { axis_z: axis.z_at(st.y), station: st, section }
        })
        .collect();
    Ok(Trace { stature: s, anchors, rows })
}

/// The harmonics' names in the tables: `a0` to `a8`, then `b1` to `b8`.
fn harmonic_names() -> Vec<String> {
    (0..=ORDER).map(|k| format!("a{k}")).chain((1..=ORDER).map(|k| format!("b{k}"))).collect()
}

/// The harmonics in the order of [`harmonic_names`].
fn harmonic_values(h: &Harmonics) -> Vec<f64> {
    h.a.iter().copied().chain(h.b[1..].iter().copied()).collect()
}

/// `#` lines from `head`, one a line.
fn hashed(head: &[String]) -> String {
    head.iter().map(|l| format!("# {l}\n")).collect()
}

fn num(v: f64) -> String {
    if v.is_finite() { format!("{v:.5}") } else { "-".to_owned() }
}

/// The lines every file of a trace begins with: the command, the references (file names only),
/// the rules, and each figure's anchors.
pub fn about(command: &str, figures: &[(&str, &Trace)], refs: &[String]) -> Vec<String> {
    let mut v = vec![format!("command: {command}"), "FORM_MEND T.1: rho at 72 angles from the front turning toward the body's left (a limb's outer side), the outermost crossing, of the loop normalised by its own box; harmonics a_k cos k theta + b_k sin k theta to order 8 (a box's corners give a_4 < 0); the remainder rho - rho_8".to_owned()];
    v.extend(refs.iter().cloned());
    v.extend(RULES.iter().map(|r| format!("anchor rule: {r}")));
    v.extend(figures.iter().map(|(label, t)| anchors_line(label, t)));
    v.push(format!("stations: {PER_REGION} to a region at the middles of its eighths (ESTIMATE); trunk.lower: crotch to waist; trunk.upper: waist to armpit"));
    v
}

/// A figure's stature and anchors, in a line.
pub fn anchors_line(label: &str, t: &Trace) -> String {
    {
        let s = t.stature;
        let a = &t.anchors;
        let waist = match (a.edge, a.placed) {
            (true, Some(share)) => format!(
                " (NO WAIST BY THE RULE: its least breadth, at {:.4}, lies at the edge of the window; PLACED at the references' mean share {share:.3} of crotch to armpit)",
                a.edge_waist / s
            ),
            (true, None) => " (NO WAIST BY THE RULE: its least breadth lies at the edge of the window; the rule's level is kept)".to_owned(),
            _ => String::new(),
        };
        let seat = match a.seat {
            Some(y) => format!("seat {:.4} ({:.4} of crotch to armpit, its back {:.1} mm behind the axis), ", y / s, a.share(y), a.seat_back * 1000.0),
            None => format!("NO SEAT BY THE RULE (the back's furthest levels, middle {:.4}, reach an end of the scan), ", a.seat_level / s),
        };
        format!("{label}: stature {:.4} m; crotch {:.4}, {seat}waist {:.4}{waist} ({:.4} of crotch to armpit), armpit {:.4} of stature; {}", s, a.crotch / s, a.waist / s, a.waist_share(), a.armpit / s, armpit_loops_said(a, s))
    }
}

/// The second armpit beside the anchor's, in words: a share of stature, millimetres from the
/// floor, and its difference from the armpit by spans of `x`.
pub fn armpit_loops_said(a: &Anchors, s: f64) -> String {
    match a.armpit_loops {
        Some(y) => format!(
            "second armpit by the loops (each arm a loop apart from the trunk's; not a landmark) {:.4} of stature, {:.1} mm, {:+.1} mm from the armpit by spans of x ({:.1} mm)",
            y / s,
            y * 1000.0,
            (y - a.armpit) * 1000.0,
            a.armpit * 1000.0
        ),
        None => "second armpit by the loops: none found (no level shows the trunk's loop with each arm a loop apart)".to_owned(),
    }
}

/// `trace-<name>.tsv`: a row a station.
pub fn rows_tsv(t: &Trace, head: &[String]) -> String {
    let mut out = hashed(head);
    out.push_str("# b, d: the box's half-breadth and half-depth; zc_axis: the box's middle front to back less the body's axis (ankles to head) there; girth, hull_girth: the loop's length round and its convex hull's; all four as shares of stature. h: height, share of stature. widest_at: where the loop is widest, 0 its back, 1 its front. fullness: hull_girth over the perimeter of the ellipse of half-axes b and d. many: rays crossing the loop more than once (not star-shaped); none: rays meeting it nowhere. halves: the greatest |rho(t) - rho(-t)| (the trunk). rem, rem_at: the remainder rho - rho_8 where greatest, and its angle (deg)\n");
    let mut cols: Vec<String> = ["station", "member", "region", "frac", "h", "b", "d", "zc_axis", "widest_at", "girth", "hull_girth", "fullness", "closed", "many", "none", "halves"].map(str::to_owned).to_vec();
    cols.extend(harmonic_names());
    cols.extend(["rem", "rem_at"].map(str::to_owned));
    out.push_str(&cols.join("\t"));
    out.push('\n');
    let s = t.stature;
    for r in &t.rows {
        let st = &r.station;
        let mut v = vec![st.name(), st.member.name().to_owned(), st.region.to_owned(), num(st.frac), num(st.y / s)];
        match &r.section {
            Some(c) => {
                v.extend([c.b / s, c.d / s, (c.zc - r.axis_z) / s, c.widest_at, c.girth / s, c.hull / s, c.fullness].map(num));
                v.extend([c.closed.to_string(), c.many.to_string(), c.none.to_string(), c.halves.map_or_else(|| "-".to_owned(), num)]);
                v.extend(harmonic_values(&c.h).into_iter().map(num));
                v.extend([num(c.rem.0), format!("{:.0}", c.rem.1)]);
            }
            None => v.extend(std::iter::repeat_n("-".to_owned(), cols.len() - v.len())),
        }
        out.push_str(&v.join("\t"));
        out.push('\n');
    }
    out
}

/// `trace-rho-<name>.tsv`: the 72 samples a station.
pub fn rho_tsv(t: &Trace, head: &[String]) -> String {
    let mut out = hashed(head);
    out.push_str("station");
    for j in 0..ANGLES {
        out.push_str(&format!("\tdeg{}", j * 360 / ANGLES));
    }
    out.push('\n');
    for r in &t.rows {
        out.push_str(&r.station.name());
        for j in 0..ANGLES {
            out.push('\t');
            out.push_str(&r.section.as_ref().map_or_else(|| "-".to_owned(), |c| num(c.rho[j])));
        }
        out.push('\n');
    }
    out
}

/// What the references say at one station, and ours against it.
#[derive(Clone, Debug, PartialEq)]
pub struct Compared {
    pub station: Station,
    /// How many references have a section there.
    pub n: usize,
    pub mean: Harmonics,
    /// Each harmonic's least and greatest over the references.
    pub least: Harmonics,
    pub most: Harmonics,
    /// The references' mean `rho`, and the mean over the angles of their spread (greatest less
    /// least).
    pub rho: [f64; ANGLES],
    pub spread: f64,
    /// The references' fullness and `widest_at`: mean, least, greatest.
    pub fullness: [f64; 3],
    pub widest_at: [f64; 3],
    /// Ours, where it has a section: the section, and `rho_ours - rho_mean` at the angles.
    pub ours: Option<Section>,
    pub miss: Option<[f64; ANGLES]>,
}

fn three(v: &[f64]) -> [f64; 3] {
    if v.is_empty() {
        return [f64::NAN; 3];
    }
    [v.iter().sum::<f64>() / v.len() as f64, v.iter().copied().fold(f64::MAX, f64::min), v.iter().copied().fold(f64::MIN, f64::max)]
}

/// Ours against the references, station by station (the traces have the same stations).
pub fn compare(ours: &Trace, refs: &[&Trace]) -> Vec<Compared> {
    ours.rows
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let secs: Vec<&Section> = refs.iter().filter_map(|t| t.rows.get(i)?.section.as_ref()).collect();
            let hs: Vec<Harmonics> = secs.iter().map(|c| c.h).collect();
            let mut least = Harmonics { a: [f64::NAN; ORDER + 1], b: [f64::NAN; ORDER + 1] };
            let mut most = least;
            for k in 0..=ORDER {
                least.a[k] = hs.iter().map(|h| h.a[k]).fold(f64::NAN, f64::min);
                most.a[k] = hs.iter().map(|h| h.a[k]).fold(f64::NAN, f64::max);
                least.b[k] = hs.iter().map(|h| h.b[k]).fold(f64::NAN, f64::min);
                most.b[k] = hs.iter().map(|h| h.b[k]).fold(f64::NAN, f64::max);
            }
            let mut rho = [f64::NAN; ANGLES];
            let mut spread = 0.0;
            if !secs.is_empty() {
                for (j, r) in rho.iter_mut().enumerate() {
                    let v: Vec<f64> = secs.iter().map(|c| c.rho[j]).collect();
                    let t = three(&v);
                    *r = t[0];
                    spread += (t[2] - t[1]) / ANGLES as f64;
                }
            } else {
                spread = f64::NAN;
            }
            let ours = o.section.clone();
            let miss = ours.as_ref().filter(|_| !secs.is_empty()).map(|c| std::array::from_fn(|j| c.rho[j] - rho[j]));
            Compared {
                station: o.station.clone(),
                n: secs.len(),
                mean: Harmonics::mean(&hs),
                least,
                most,
                rho,
                spread,
                fullness: three(&secs.iter().map(|c| c.fullness).collect::<Vec<_>>()),
                widest_at: three(&secs.iter().map(|c| c.widest_at).collect::<Vec<_>>()),
                ours,
                miss,
            }
        })
        .collect()
}

/// `trace-mean.tsv`: the references' mean harmonics a station, and the spread of each.
pub fn mean_tsv(cs: &[Compared], head: &[String]) -> String {
    let mut out = hashed(head);
    out.push_str("# for each harmonic its mean over the references and its spread (greatest less least); fullness and widest_at the same; n: the references with a section there\n");
    let mut cols = vec!["station".to_owned(), "n".to_owned()];
    for h in harmonic_names().into_iter().chain(["fullness".to_owned(), "widest_at".to_owned()]) {
        cols.push(h.clone());
        cols.push(format!("{h}_spread"));
    }
    out.push_str(&cols.join("\t"));
    out.push('\n');
    for c in cs {
        let mut v = vec![c.station.name(), c.n.to_string()];
        let (m, lo, hi) = (harmonic_values(&c.mean), harmonic_values(&c.least), harmonic_values(&c.most));
        for k in 0..m.len() {
            v.push(num(if c.n == 0 { f64::NAN } else { m[k] }));
            v.push(num(hi[k] - lo[k]));
        }
        for t in [c.fullness, c.widest_at] {
            v.push(num(t[0]));
            v.push(num(t[2] - t[1]));
        }
        out.push_str(&v.join("\t"));
        out.push('\n');
    }
    out
}

/// The mean over the angles of `|miss|`, the greatest `|miss|` (with its sign) and its angle.
fn miss_of(m: &[f64; ANGLES]) -> (f64, f64, f64) {
    let mean = m.iter().map(|v| v.abs()).sum::<f64>() / ANGLES as f64;
    let (j, v) = m.iter().enumerate().fold((0, 0.0f64), |b, (j, &v)| if v.abs() > b.1.abs() { (j, v) } else { b });
    (mean, v, (j * 360 / ANGLES) as f64)
}

/// `trace-miss.tsv`: ours less the references' mean `rho`, a station a row.
pub fn miss_tsv(cs: &[Compared], head: &[String]) -> String {
    let mut out = hashed(head);
    out.push_str("# miss: rho_ours - rho_mean (the references' mean rho at each angle); mean_abs: its mean |.| over the 72 angles; greatest, at: the greatest |.| with its sign and angle (deg); spread: the mean over the angles of the references' own spread (greatest less least), the size below which a miss says little\n");
    out.push_str("station\tmean_abs\tgreatest\tat\tspread");
    for j in 0..ANGLES {
        out.push_str(&format!("\tdeg{}", j * 360 / ANGLES));
    }
    out.push('\n');
    for c in cs {
        out.push_str(&c.station.name());
        match &c.miss {
            Some(m) => {
                let (mean, g, at) = miss_of(m);
                out.push_str(&format!("\t{}\t{}\t{at:.0}\t{}", num(mean), num(g), num(c.spread)));
                for v in m {
                    out.push('\t');
                    out.push_str(&num(*v));
                }
            }
            None => out.push_str(&"\t-".repeat(4 + ANGLES)),
        }
        out.push('\n');
    }
    out
}

/// What a harmonic's difference means, in words, for `member`: (`k`, cosine?) and the sign of
/// ours less the mean.
fn said(member: Member, k: usize, cosine: bool, more: bool) -> String {
    let _ = member;
    match (k, cosine, more) {
        (1, true, true) => "fuller toward the front (its fullness sits further forward)".to_owned(),
        (1, true, false) => "fuller toward the back (its fullness sits further back)".to_owned(),
        (2, true, true) => "fuller front and back than at the sides".to_owned(),
        (2, true, false) => "fuller at the sides than front and back".to_owned(),
        (3, true, true) => "more a triangle pointing forward, broad behind".to_owned(),
        (3, true, false) => "more a triangle pointing back, broad in front".to_owned(),
        (4, true, true) => "rounder at the four corners (less boxy)".to_owned(),
        (4, true, false) => "boxier (fuller at the four corners)".to_owned(),
        (1, false, true) => "fuller toward the outer side".to_owned(),
        (1, false, false) => "fuller toward the inner side".to_owned(),
        (k, c, m) => format!("{} in the smaller forms of order {k} ({})", if m { "more" } else { "less" }, if c { "cosine" } else { "sine" }),
    }
}

/// The differences of a station's harmonics from the references' mean, largest first: (words,
/// name, ours, mean, least, greatest), those past the references' own range first.
fn differences(c: &Compared, member: Member) -> Vec<(String, String, f64, f64, f64, f64, f64)> {
    let Some(o) = &c.ours else { return Vec::new() };
    let mut v = Vec::new();
    for k in 1..=ORDER {
        for cosine in [true, false] {
            if !cosine && member.two_halves() {
                continue;
            }
            let (ours, mean, lo, hi) = if cosine { (o.h.a[k], c.mean.a[k], c.least.a[k], c.most.a[k]) } else { (o.h.b[k], c.mean.b[k], c.least.b[k], c.most.b[k]) };
            let d = ours - mean;
            // Past the references' own range, by how far; within it, a tenth of its size.
            let out = (lo - ours).max(ours - hi).max(0.0);
            let weight = if out > 0.0 { out + d.abs() } else { 0.1 * d.abs() };
            v.push((said(member, k, cosine, d > 0.0), format!("{}_{k}", if cosine { "a" } else { "b" }), ours, mean, lo, hi, weight));
        }
    }
    v.sort_by(|a, b| b.6.total_cmp(&a.6));
    v
}

/// `trace.txt`: the page a person reads. Its first line is one number: the mean over every
/// station and angle of `|rho_ours - rho_mean|`.
pub fn page(cs: &[Compared], ours_label: &str, nrefs: usize, head: &[String]) -> String {
    let all: Vec<f64> = cs.iter().filter_map(|c| c.miss.as_ref()).flat_map(|m| m.iter().map(|v| v.abs())).collect();
    let mean = if all.is_empty() { f64::NAN } else { all.iter().sum::<f64>() / all.len() as f64 };
    let n = cs.iter().filter(|c| c.miss.is_some()).count();
    let mut out = format!("TRACE MISS {}: the mean over {n} stations and {ANGLES} angles of |rho_ours - rho_mean|, {ours_label} against {nrefs} reference(s)\n\n", num(mean));
    let mut members: Vec<Member> = cs.iter().map(|c| c.station.member).collect();
    members.dedup();
    for m in members {
        let of: Vec<&Compared> = cs.iter().filter(|c| c.station.member == m).collect();
        let miss: Vec<f64> = of.iter().filter_map(|c| c.miss.as_ref().map(|x| miss_of(x).0)).collect();
        let spread: Vec<f64> = of.iter().map(|c| c.spread).filter(|v| v.is_finite()).collect();
        out.push_str(&format!(
            "{} ({}):\n  mean miss {} over {} stations; the references' own spread, mean {} (a miss under it says little)\n",
            m.name().to_uppercase(),
            m.how(),
            num(three(&miss)[0]),
            miss.len(),
            num(three(&spread)[0])
        ));
        let mut ranked: Vec<&&Compared> = of.iter().filter(|c| c.miss.is_some()).collect();
        ranked.sort_by(|a, b| miss_of(b.miss.as_ref().unwrap_or(&[0.0; ANGLES])).0.total_cmp(&miss_of(a.miss.as_ref().unwrap_or(&[0.0; ANGLES])).0));
        out.push_str("  furthest off:\n");
        for c in ranked.iter().take(5) {
            let (Some(o), Some(mi)) = (&c.ours, &c.miss) else { continue };
            let (mm, g, at) = miss_of(mi);
            out.push_str(&format!("  {} (fraction {:.3} of its region): miss {} mean, {} at {at:.0} deg; references' spread {}\n", c.station.name(), c.station.frac, num(mm), num(g), num(c.spread)));
            for (words, name, ov, mv, lo, hi, _) in differences(c, m).into_iter().take(3) {
                out.push_str(&format!("    ours is {words}: {name} {ov:.3} against {mv:.3} (references {lo:.3} to {hi:.3})\n"));
            }
            let (f, w) = (c.fullness, c.widest_at);
            out.push_str(&format!("    the tape's fullness {:.3} against {:.3} ({:.3} to {:.3})", o.fullness, f[0], f[1], f[2]));
            out.push_str(&format!("; widest at {:.2} of the depth from the back against {:.2} ({:.2} to {:.2}){}\n", o.widest_at, w[0], w[1], w[2], if o.widest_at < w[1] { ": the fullness sits further back" } else if o.widest_at > w[2] { ": the fullness sits further forward" } else { "" }));
        }
        let odd: Vec<String> = of
            .iter()
            .filter_map(|c| {
                let o = c.ours.as_ref()?;
                (o.many > 0 || o.rem.0.abs() > 0.02).then(|| format!("{} (rays crossing more than once {}, remainder {:.3} at {:.0} deg)", c.station.name(), o.many, o.rem.0, o.rem.1))
            })
            .collect();
        out.push_str(&format!("  ours not star-shaped or with a remainder over 0.02: {}\n\n", if odd.is_empty() { "none".to_owned() } else { odd.join("; ") }));
    }
    out.push_str("References' own stations not star-shaped or with a remainder over 0.02 are in their trace-<name>.tsv (many, rem).\n\n");
    out.push_str(&hashed(head));
    out
}

/// A tile's size in pixels, and how many pixels the box's unit is.
const TILE: usize = 240;
const UNIT: f64 = 78.0;
const GUIDE: [u8; 3] = [215, 215, 215];
const REF_GREY: [u8; 3] = [150, 150, 150];
const MEAN_INK: [u8; 3] = [15, 15, 15];
const OURS_INK: [u8; 3] = [210, 30, 30];

/// One station's tile: the normalised loops from their `rho`, front up and the body's left (a
/// limb's outer side) to the right.
fn tile(c: &Compared, refs: &[&[f64; ANGLES]], h: f64) -> Tile {
    let s = SS as f64;
    let mut cv = Canvas::new(TILE * SS, TILE * SS);
    let mid = TILE as f64 * 0.5;
    let at = |p: P2| [(mid + p[0] * UNIT) * s, (mid - p[1] * UNIT) * s];
    let ring = |rho: &[f64; ANGLES]| -> Vec<[f64; 2]> { (0..=ANGLES).map(|j| { let t = angle(j % ANGLES); at([rho[j % ANGLES] * t.sin(), rho[j % ANGLES] * t.cos()]) }).collect() };
    cv.line(&ring(&[1.0; ANGLES]), 1.0 * s, GUIDE, None);
    cv.line(&[at([-1.0, -1.0]), at([1.0, -1.0]), at([1.0, 1.0]), at([-1.0, 1.0]), at([-1.0, -1.0])], 1.0 * s, GUIDE, Some(6.0 * s));
    cv.line(&[at([0.0, 1.0]), at([0.0, 1.25])], 1.0 * s, GUIDE, None);
    for r in refs {
        cv.line(&ring(r), 1.0 * s, REF_GREY, None);
    }
    if c.n > 0 {
        cv.line(&ring(&c.rho), 1.6 * s, MEAN_INK, None);
    }
    if let Some(o) = &c.ours {
        cv.line(&ring(&o.rho), 1.6 * s, OURS_INK, None);
    }
    let (rgba, w, hh) = cv.down();
    let a4 = |v: f64| if v.is_finite() { format!("{v:+.3}") } else { "-".to_owned() };
    Tile {
        rgba,
        w,
        h: hh,
        caption: format!(
            "{} H {:.3}: A4 OURS {} MEAN {} ({} TO {})",
            c.station.name().to_uppercase(),
            h,
            a4(c.ours.as_ref().map_or(f64::NAN, |o| o.h.a[4])),
            a4(if c.n > 0 { c.mean.a[4] } else { f64::NAN }),
            a4(c.least.a[4]),
            a4(c.most.a[4])
        ),
    }
}

/// `trace-<member>.png`'s rows: a row a region, a tile a station.
pub fn sheet(member: Member, cs: &[Compared], ours: &Trace, refs: &[&Trace], ours_label: &str, ref_labels: &[String]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for (i, c) in cs.iter().enumerate().filter(|(_, c)| c.station.member == member) {
        let rr: Vec<&[f64; ANGLES]> = refs.iter().filter_map(|t| t.rows.get(i)?.section.as_ref().map(|s| &s.rho)).collect();
        let h = ours.rows.get(i).map_or(f64::NAN, |r| r.station.y / ours.stature);
        let t = tile(c, &rr, h);
        match rows.last_mut() {
            Some(r) if r.header.starts_with(&format!("{} {}", member.name().to_uppercase(), c.station.region.to_uppercase())) => r.tiles.push(t),
            _ => rows.push(Row {
                header: format!(
                    "{} {}: NORMALISED LOOPS (EACH BY ITS OWN BOX), FRONT UP, THE BODY'S LEFT TO THE RIGHT; GREY THE REFERENCES ({}), BLACK THEIR MEAN, RED {}; DASHED THE BOX, GREY CIRCLE AN ELLIPSE",
                    member.name().to_uppercase(),
                    c.station.region.to_uppercase(),
                    ref_labels.join(", ").to_uppercase(),
                    ours_label.to_uppercase()
                ),
                tiles: vec![t],
            }),
        }
    }
    rows
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::f64::consts::{PI, SQRT_2, TAU};

    /// A closed curve `x = b r(t) sin t`, `z = c + d r(t) cos t` of `n` points, from the front
    /// turning toward the left.
    pub fn curve(n: usize, f: &dyn Fn(f64) -> P2) -> Vec<P2> {
        (0..n).map(|i| f(TAU * i as f64 / n as f64)).collect()
    }

    fn ellipse(b: f64, d: f64, n: usize) -> Vec<P2> {
        curve(n, &|t| [0.3 + b * t.sin(), -0.2 + d * t.cos()])
    }

    /// The superellipse `|x|^p + |z|^p = 1`, its `rho` at `t` in closed form.
    pub fn super_rho(p: f64, t: f64) -> f64 {
        (t.sin().abs().powf(p) + t.cos().abs().powf(p)).powf(-1.0 / p)
    }

    #[test]
    fn an_ellipse_cut_gives_a0_one_and_nothing_else() {
        for two in [false, true] {
            let s = section(&ellipse(0.16, 0.11, 1440), true, two).unwrap();
            assert!((s.b - 0.16).abs() < 1e-9 && (s.d - 0.11).abs() < 1e-9, "{} {}", s.b, s.d);
            assert!((s.h.a[0] - 1.0).abs() < 1e-3, "{:?}", s.h);
            for k in 1..=ORDER {
                assert!(s.h.a[k].abs() < 1e-3 && s.h.b[k].abs() < 1e-3, "k {k}: {:?}", s.h);
            }
            assert!(s.rem.0.abs() < 1e-3 && s.many == 0 && s.none == 0, "{s:?}");
            // Every fourth point of 1440 lies on a sampled ray: a ray through a vertex is met.
            assert!(s.rho.iter().all(|r| (r - 1.0).abs() < 1e-5), "{:?}", s.rho);
            assert!((s.fullness - 1.0).abs() < 1e-3, "an ellipse's tape is its own: {}", s.fullness);
            assert!((s.girth - ellipse_perimeter(0.16, 0.11)).abs() < 1e-4);
            assert!((s.widest_at - 0.5).abs() < 0.01, "{}", s.widest_at);
            assert_eq!(s.halves.is_some(), two);
        }
    }

    #[test]
    fn a_superellipse_of_exponent_4_gives_its_closed_form_a4() {
        let p = 4.0;
        let pts = curve(2880, &|t| {
            let r = super_rho(p, t);
            [0.2 * r * t.sin(), 0.1 * r * t.cos()]
        });
        let s = section(&pts, true, true).unwrap();
        // The closed form: a_4 = (1/pi) integral of rho cos 4t, by the trapezoid rule on a fine
        // grid (independent of the 72 samples).
        let n = 100_000;
        let a4 = (0..n).map(|i| { let t = TAU * i as f64 / n as f64; super_rho(p, t) * (4.0 * t).cos() }).sum::<f64>() * TAU / n as f64 / PI;
        let a0 = (0..n).map(|i| super_rho(p, TAU * i as f64 / n as f64)).sum::<f64>() / n as f64;
        // Full at the corners, which lie at 45 degrees from the front, where cos 4t is -1: a_4 < 0
        // (T.1 says positive; its own convention gives the sign here).
        assert!(a4 < -0.02, "full at the corners: {a4}");
        assert!((s.h.a[4] - a4).abs() < 1e-3, "{} against {a4}", s.h.a[4]);
        assert!((s.h.a[0] - a0).abs() < 1e-3, "{} against {a0}", s.h.a[0]);
        for k in [1, 2, 3, 5, 6, 7] {
            assert!(s.h.a[k].abs() < 1e-3, "k {k}: {:?}", s.h.a);
        }
    }

    #[test]
    fn a_square_reaches_root_two_at_45_degrees() {
        let sq = vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let s = section(&sq, true, false).unwrap();
        assert!((s.rho[9] - SQRT_2).abs() < 1e-9, "45 deg: {}", s.rho[9]);
        assert!((s.rho[0] - 1.0).abs() < 1e-9 && (s.rho[18] - 1.0).abs() < 1e-9);
        assert!(s.h.a[4] < -0.05 && s.many == 0, "the corners at 45 deg: a_4 < 0: {s:?}");
        assert!((s.fullness - 8.0 / ellipse_perimeter(1.0, 1.0)).abs() < 1e-9, "the box's tape over the circle's");
    }

    /// Two half-ellipses of the same breadth: in front of depth `front`, behind of depth `back`.
    fn egg(front: f64, back: f64) -> Vec<P2> {
        curve(1440, &|t| [0.12 * t.sin(), if t.cos() >= 0.0 { front } else { back } * t.cos()])
    }

    #[test]
    fn the_box_centres_a_loop_so_an_egg_s_a1_says_where_its_fullness_sits() {
        // Broad behind (the deeper half in front is the narrow end of the egg): the widest is
        // behind the box's middle, so a_1 < 0; and the other way round.
        let behind = section(&egg(0.15, 0.05), true, true).unwrap();
        let front = section(&egg(0.05, 0.15), true, true).unwrap();
        assert!(behind.h.a[1] < -0.02 && front.h.a[1] > 0.02, "{} {}", behind.h.a[1], front.h.a[1]);
        assert!((behind.h.a[1] + front.h.a[1]).abs() < 1e-9, "mirror images");
        assert!(behind.widest_at < 0.5 && front.widest_at > 0.5);
        // A circle off the box's middle cannot be: the box centres it.
        let c = section(&curve(720, &|t| [0.4 + 0.1 * t.sin(), 0.7 + 0.1 * t.cos()]), true, false).unwrap();
        assert!(c.h.a[1].abs() < 1e-4 && c.h.b[1].abs() < 1e-4, "{:?}", c.h);
    }

    #[test]
    fn a_loop_not_star_shaped_is_counted() {
        // A ring open over 60 degrees behind: the rays toward the ring cross its inner and its
        // outer edge.
        let mut pts: Vec<P2> = (0..=300).map(|i| { let t = (-150.0 + i as f64).to_radians(); [t.sin(), t.cos()] }).collect();
        pts.extend((0..=300).rev().map(|i| { let t = (-150.0 + i as f64).to_radians(); [0.6 * t.sin(), 0.6 * t.cos()] }));
        let s = section(&pts, true, false).unwrap();
        assert!(s.many > 40, "{}", s.many);
        // The outermost crossing: in front, the outer edge (1 in the box's units), not the inner.
        assert!((s.rho[0] - 1.0).abs() < 1e-6, "{}", s.rho[0]);
        // The tape spans the hollow: the hull is shorter than the loop round.
        assert!(s.hull < s.girth - 2.0 && (s.fullness - s.hull / ellipse_perimeter(s.b, s.d)).abs() < 1e-12, "{} {}", s.hull, s.girth);
        // A star-shaped one is not.
        assert_eq!(section(&egg(0.1, 0.07), true, false).unwrap().many, 0);
    }

    #[test]
    fn the_halves_are_averaged_and_their_difference_said() {
        // A triangle turned a little: its halves differ (a first harmonic alone would be a
        // circle off the middle, which the box takes out).
        let pts = curve(1440, &|t| { let r = 1.0 + 0.05 * (3.0 * (t - 0.3)).cos(); [r * t.sin(), r * t.cos()] });
        let one = section(&pts, true, false).unwrap();
        let two = section(&pts, true, true).unwrap();
        assert!(one.h.b[3].abs() > 0.02 && two.h.b == [0.0; ORDER + 1], "{:?}", one.h);
        assert!(two.halves.unwrap() > 0.01, "{:?}", two.halves);
        for j in 0..ANGLES {
            assert!((two.rho[j] - two.rho[(ANGLES - j) % ANGLES]).abs() < 1e-12);
            assert!((two.rho[j] - (one.rho[j] + one.rho[(ANGLES - j) % ANGLES]) * 0.5).abs() < 1e-12);
        }
    }

    #[test]
    fn turning_a_section_turns_its_harmonics() {
        // rho = 1 + e cos 3(t - phi): the box moves by e squared, so (a_3, b_3) turn by 3 phi.
        let e = 0.02;
        let at = |phi: f64| {
            let pts = curve(2880, &|t| { let r = 1.0 + e * (3.0 * (t - phi)).cos(); [r * t.sin(), r * t.cos()] });
            section(&pts, true, false).unwrap().h
        };
        let (h0, h30) = (at(0.0), at(30f64.to_radians()));
        assert!((h0.a[3] - e).abs() < 2e-3 && h0.b[3].abs() < 2e-3, "{:?}", h0);
        // 3 x 30 deg: the cosine goes to the sine.
        assert!(h30.a[3].abs() < 2e-3 && (h30.b[3] - e).abs() < 2e-3, "{:?}", h30);
    }

    /// A tube along `y` from `y0` to `y1`: `rings` rings of `cols` points, the ring at `y` the
    /// closed curve `f(y, t)`, `(x, z)` from the front turning toward the left. Open at its ends.
    pub fn tube(fig: &mut Figure, y0: f64, y1: f64, rings: usize, cols: usize, f: &dyn Fn(f64, f64) -> P2) {
        let base = fig.positions.len() as u32;
        for i in 0..rings {
            let y = y0 + (y1 - y0) * i as f64 / (rings - 1) as f64;
            for c in 0..cols {
                let p = f(y, TAU * c as f64 / cols as f64);
                fig.positions.push([p[0], y, p[1]]);
            }
        }
        let at = |i: usize, c: usize| base + (i * cols + c % cols) as u32;
        for i in 0..rings - 1 {
            for c in 0..cols {
                fig.tris.push([at(i, c), at(i + 1, c), at(i, c + 1)]);
                fig.tris.push([at(i, c + 1), at(i + 1, c), at(i + 1, c + 1)]);
            }
        }
    }

    /// A body of stature 1 standing in our convention: two legs to 0.50, a trunk from 0.46 to
    /// 0.88 whose section at `y` is `trunk(y, t)`, a head above it, and two arms held apart from
    /// 0.40 to 0.75.
    pub fn body(trunk: &dyn Fn(f64, f64) -> P2) -> Figure {
        body_arms(&[-1.0, 1.0], trunk)
    }

    /// [`body`] with arms on the sides given (-1 the right, 1 the left).
    pub fn body_arms(arms: &[f64], trunk: &dyn Fn(f64, f64) -> P2) -> Figure {
        let mut f = Figure::default();
        for side in [-1.0, 1.0] {
            tube(&mut f, 0.0, 0.50, 51, 48, &|_, t| [side * 0.08 + 0.06 * t.sin(), 0.06 * t.cos()]);
        }
        for &side in arms {
            tube(&mut f, 0.40, 0.75, 36, 24, &|_, t| [side * 0.30 + 0.04 * t.sin(), 0.04 * t.cos()]);
        }
        tube(&mut f, 0.46, 0.88, 85, 144, trunk);
        tube(&mut f, 0.88, 1.0, 13, 48, &|_, t| [0.07 * t.sin(), 0.08 * t.cos()]);
        f
    }

    /// The trunk's breadth at `y`: least at 0.62.
    pub fn breadth(y: f64) -> f64 {
        0.15 + 0.4 * (y - 0.62) * (y - 0.62)
    }

    /// How far a seated trunk's back stands out beyond 0.10 at `y`: a cap 0.02 high at 0.52, 0.04
    /// wide each side (the seat, for the trace's tests).
    pub fn seat_bump(y: f64) -> f64 {
        (0.02 * (1.0 - ((y - 0.52) / 0.04) * ((y - 0.52) / 0.04))).max(0.0)
    }

    /// A trunk's depth before (`front`) and behind (`front + seat_bump`) the axis at `(y, t)`.
    pub fn seated_z(y: f64, t: f64, front: f64) -> f64 {
        if t.cos() >= 0.0 { front * t.cos() } else { (front + seat_bump(y)) * t.cos() }
    }
    fn axis() -> sectio::BodyAxis {
        sectio::BodyAxis { ankles: [0.08, 0.0], head: [0.93, 0.0], lean_deg: 0.0 }
    }

    #[test]
    fn the_anchors_are_found_by_rule_and_an_elliptical_trunk_gives_the_ellipse_s_table_at_every_station() {
        let fig = body(&|y, t| [breadth(y) * t.sin(), 0.02 + 0.10 * t.cos()]);
        let t = trace(&fig, 1.0, &axis(), None).unwrap();
        let a = t.anchors;
        assert!((a.crotch - 0.46).abs() < 1e-5, "the trunk's loop starts at 0.46: {a:?}");
        assert!((a.armpit - 0.75).abs() < 1e-5, "the arms end at 0.75: {a:?}");
        assert!((a.waist - 0.62).abs() < 0.002 && !a.edge && a.placed.is_none(), "least breadth at 0.62: {a:?}");
        // A trunk narrowing all the way up has no waist by the rule: flagged, and placed where told.
        let cone = body(&|y, t| [(0.25 - 0.15 * y) * t.sin(), 0.10 * t.cos()]);
        let kept = trace(&cone, 1.0, &axis(), None).unwrap().anchors;
        assert!(kept.edge && kept.placed.is_none() && kept.waist > 0.67, "{kept:?}");
        let placed = trace(&cone, 1.0, &axis(), Some(0.4)).unwrap().anchors;
        assert!(placed.edge && placed.placed == Some(0.4) && (placed.waist_share() - 0.4).abs() < 1e-12 && placed.edge_waist == kept.waist, "{placed:?}");
        assert!(trace(&fig, 1.0, &axis(), Some(0.4)).unwrap().anchors.placed.is_none(), "a waist by the rule is kept");
        // The armpit needs both arms apart: with one arm, none is found.
        for arms in [&[1.0][..], &[-1.0]] {
            let one = body_arms(arms, &|y, t| [breadth(y) * t.sin(), 0.10 * t.cos()]);
            assert!(anchors(&one, 1.0, &axis()).unwrap_err().starts_with("no armpit"), "{arms:?}");
        }
        assert_eq!(t.rows.len(), 2 * PER_REGION);
        for r in &t.rows {
            let c = r.section.as_ref().unwrap();
            let st = &r.station;
            let (lo, hi) = if st.region == "lower" { (a.crotch, a.waist) } else { (a.waist, a.armpit) };
            assert!((st.y - (lo + st.frac * (hi - lo))).abs() < 1e-12 && st.frac > 0.0 && st.frac < 1.0);
            // The arms (0.30 out) are not in it: the breadth is the trunk's own.
            assert!((c.b - breadth(st.y)).abs() < 1e-3 && (c.d - 0.10).abs() < 1e-4, "{}: {} {}", st.name(), c.b, c.d);
            assert!((c.zc - 0.02).abs() < 1e-4 && (c.zc - r.axis_z - 0.02).abs() < 1e-4);
            assert!((c.h.a[0] - 1.0).abs() < 1e-3, "{}: {:?}", st.name(), c.h);
            for k in 1..=ORDER {
                assert!(c.h.a[k].abs() < 1e-3 && c.h.b[k] == 0.0, "{} k {k}: {:?}", st.name(), c.h);
            }
            assert!(c.many == 0 && c.none == 0 && c.rem.0.abs() < 1e-3 && (c.fullness - 1.0).abs() < 2e-3, "{}: {c:?}", st.name());
        }
    }

    #[test]
    fn ours_against_references_is_compared_station_by_station() {
        let ell = body(&|y, t| [breadth(y) * t.sin(), 0.10 * t.cos()]);
        // A boxier trunk: a superellipse of exponent 4.
        let boxy = body(&|y, t| { let r = super_rho(4.0, t); [breadth(y) * r * t.sin(), 0.10 * r * t.cos()] });
        let (o, r1, r2) = (trace(&boxy, 1.0, &axis(), None).unwrap(), trace(&ell, 1.0, &axis(), None).unwrap(), trace(&ell, 1.0, &axis(), None).unwrap());
        let cs = compare(&o, &[&r1, &r2]);
        assert_eq!(cs.len(), 2 * PER_REGION);
        for c in &cs {
            let m = c.miss.unwrap();
            assert!(c.n == 2 && c.spread < 1e-9, "two equal references: no spread");
            // At 45 deg the superellipse reaches 2^(1/4) of the ellipse's 1.
            assert!((m[9] - (2f64.powf(0.25) - 1.0)).abs() < 2e-3 && m[0].abs() < 1e-3, "{:?}", &m[..10]);
            assert!(c.ours.as_ref().unwrap().h.a[4] < c.mean.a[4] - 0.05);
        }
        let page = page(&cs, "ours", 2, &["head".to_owned()]);
        let first = page.lines().next().unwrap();
        assert!(first.starts_with("TRACE MISS 0.") && first.contains("16 stations and 72 angles"), "{first}");
        assert!(page.contains("ours is boxier (fuller at the four corners): a_4 -0.09"), "{page}");
        let mean = mean_tsv(&cs, &["head".to_owned()]);
        let rows: Vec<&str> = mean.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(rows.len(), 1 + 2 * PER_REGION);
        assert_eq!(rows[0].split('\t').count(), 2 + 2 * (2 * ORDER + 1 + 2));
        let miss = miss_tsv(&cs, &[]);
        assert_eq!(miss.lines().nth(2).unwrap().split('\t').count(), 5 + ANGLES);
        let sheet = sheet(Member::Trunk, &cs, &o, &[&r1, &r2], "ours", &["a".to_owned(), "b".to_owned()]);
        assert_eq!(sheet.len(), 2, "a row a region");
        assert!(sheet.iter().all(|r| r.tiles.len() == PER_REGION));
        assert!(sheet[0].tiles[0].caption.starts_with("TRUNK.LOWER.1 H 0.") && sheet[0].tiles[0].caption.contains("A4 OURS -0.09"), "{}", sheet[0].tiles[0].caption);
    }

    #[test]
    fn the_harmonics_give_back_a_trigonometric_sum() {
        let mut rho = [0.0; ANGLES];
        for (j, r) in rho.iter_mut().enumerate() {
            let t = angle(j);
            *r = 1.0 + 0.1 * t.cos() - 0.05 * (2.0 * t).sin() + 0.03 * (4.0 * t).cos() + 0.01 * (8.0 * t).sin();
        }
        let h = Harmonics::of(&rho);
        let want = [(0, 1.0, 0.0), (1, 0.1, 0.0), (2, 0.0, -0.05), (4, 0.03, 0.0), (8, 0.0, 0.01)];
        for (k, a, b) in want {
            assert!((h.a[k] - a).abs() < 1e-12 && (h.b[k] - b).abs() < 1e-12, "k {k}: {:?}", h);
        }
        assert!(remainder(&rho, &h).0.abs() < 1e-12);
        assert!((h.at(1.0) - (1.0 + 0.1 * 1f64.cos() - 0.05 * 2f64.sin() + 0.03 * 4f64.cos() + 0.01 * 8f64.sin())).abs() < 1e-12);
    }
}
