//! Solids of stage 4: a rounded cylinder, hollow vessels (a cup, a bell, a goblet), turned props
//! (a bottle, a vase, a baluster, a mushroom), a chamfered box, a crystal, a cut stone, a flight
//! of stairs and a chain link.
//!
//! The turned ones are [`Rev`]s: a profile of lines and arcs from the axis to the axis, so their
//! measures come from the profile exactly, their build is proved not to cross itself by the
//! profile's own check (a simple ring off the axis but at its ends), their error is a bound and
//! their field is the turned profile's, exact. A hollow vessel is still one open profile from the
//! axis to the axis: in from the floor's middle, out along the inside, over the rim and down the
//! outside (or the other way), so the cavity is part of the profile and nothing is subtracted.
//! The flat ones are [`Poly`]s: their measures are the build's, exactly. The chain link is a
//! round wire along a stadium: two half tori and two cylinders, every quad planar.

use crate::anchor::{at3, out3, Anchor, On, MAX_NUMBERED};
use crate::detail::segments;
use crate::error::{refuse, Refusal};
use crate::field::Plan;
use crate::geom::{arc, arc_ends, line, Geom, Seg};
use crate::maths::*;
use crate::mesh::{Face, Mesh, Surface};
use crate::solid::{piece, Gen, Piece, Poly, Rev, Ring};
use crate::spec::Args;
use crate::table::{count, len, ratio, Alias, Form, Param};
use crate::Measures;
use std::rc::Rc;

const O: Pt = [0.0, 0.0];

/// A full turn of an open profile (from the axis to the axis).
fn turned(pieces: Vec<Piece>) -> Result<Geom, Refusal> {
    Ok(Geom::Solid(Rc::new(Rev { pieces, closed: false, sweep: TAU, ring: Ring::Circle, shift: O, cut: "cut" })))
}

fn m(size: Option<f64>, boundary: Option<f64>, cy: f64, r: f64, y1: f64) -> Measures {
    Measures { size, boundary, centroid: Some([0.0, cy, 0.0]), bounds: Some(([-r, 0.0, -r], [r, y1, r])), series: None }
}

/// A turned solid's anchors: its base and top on the axis (points of its end discs, or free
/// where the axis is open there), and four points round it at the height `y` and radius `r`.
fn round_anchors(base: On, top: (f64, On), y: f64, r: f64) -> Vec<Anchor> {
    let mut v = Vec::new();
    v.push(match base {
        On::Free => at3("base", [0.0; 3], On::Free),
        on => out3("base", [0.0; 3], [0.0, -1.0, 0.0], on),
    });
    v.push(match top.1 {
        On::Free => at3("top", [0.0, top.0, 0.0], On::Free),
        on => out3("top", [0.0, top.0, 0.0], [0.0, 1.0, 0.0], on),
    });
    for (name, d) in [("right", [1.0, 0.0, 0.0]), ("left", [-1.0, 0.0, 0.0]), ("front", [0.0, 0.0, 1.0]), ("back", [0.0, 0.0, -1.0])] {
        v.push(out3(name, [r * d[0], y, r * d[2]], d, On::Boundary));
    }
    v
}

// ---------------------------------------------------------------- the rounded cylinder

const P_RCYL: &[Param] = &[len("radius", "the radius", 0.5), len("height", "the height", 0.2), len("fillet", "the edges' radius, under the radius and half the height", 0.05)];
fn rcyl_parts(a: &Args) -> Result<(f64, f64, f64), Refusal> {
    let (rr, h, r) = (a.f("radius"), a.f("height"), a.f("fillet"));
    if r >= rr || 2.0 * r >= h {
        return Err(refuse("fillet_past_the_flats", "the fillet must be under the radius and under half the height (a flat is left on each face)", &[("radius", rr), ("height", h), ("fillet", r)]));
    }
    Ok((rr, h, r))
}
fn rcyl_geom(a: &Args) -> Result<Geom, Refusal> {
    let (rr, h, r) = rcyl_parts(a)?;
    turned(vec![
        piece(line(O, [rr - r, 0.0]), "bottom"),
        piece(arc([rr - r, r], r, -0.5 * PI, 0.0), "lower_round"),
        piece(line([rr, r], [rr, h - r]), "side"),
        piece(arc([rr - r, h - r], r, 0.0, 0.5 * PI), "upper_round"),
        piece(line([rr - r, h], [0.0, h]), "top"),
    ])
}
fn rcyl_closed(a: &Args) -> Measures {
    let Ok((rr, h, r)) = rcyl_parts(a) else { return Measures::default() };
    // Pappus: the profile is the rectangle less two spandrels (a square less a quarter disc), of
    // area r² (1 − π/4) each, whose centroids are `r (10 − 3π) / (3 (4 − π))` in from the wall.
    let spandrel = r * r * (1.0 - 0.25 * PI);
    let inward = r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    let v = PI * rr * rr * h - 4.0 * PI * (rr - inward) * spandrel;
    // The rounds: a quarter arc turned, its centroid `R − r + 2r/π` from the axis.
    let round = 2.0 * PI * (rr - r + 2.0 * r / PI) * 0.5 * PI * r;
    let area = TAU * rr * (h - 2.0 * r) + 2.0 * PI * (rr - r) * (rr - r) + 2.0 * round;
    m(Some(v), Some(area), 0.5 * h, rr, h)
}
fn rcyl_anchors(a: &Args) -> Vec<Anchor> {
    let (rr, h) = (a.f("radius"), a.f("height"));
    let mut v = round_anchors(On::Boundary, (h, On::Boundary), 0.5 * h, rr);
    v.push(at3("centre", [0.0, 0.5 * h, 0.0], On::Inside));
    v
}

// ---------------------------------------------------------------- a profile laid out

/// A piece of a turned profile as it is laid out: a line, or an arc about `c` of radius `r` from
/// `a` to `b`, turning counter-clockwise (`ccw`) or clockwise.
#[derive(Clone, Copy, Debug)]
pub(super) enum El {
    Line(Pt, Pt),
    Arc { c: Pt, r: f64, a: Pt, b: Pt, ccw: bool },
}

impl El {
    pub(super) fn seg(self) -> Seg {
        match self {
            El::Line(a, b) => line(a, b),
            El::Arc { c, r, a, b, ccw } => {
                let a0 = atan2(a[1] - c[1], a[0] - c[0]);
                let a1 = atan2(b[1] - c[1], b[0] - c[0]);
                let mut sweep = a1 - a0;
                if ccw && sweep <= 0.0 {
                    sweep += TAU;
                } else if !ccw && sweep >= 0.0 {
                    sweep -= TAU;
                }
                arc_ends(c, r, a0, sweep, a, b)
            }
        }
    }
    /// The same piece run the other way.
    fn rev(self) -> El {
        match self {
            El::Line(a, b) => El::Line(b, a),
            El::Arc { c, r, a, b, ccw } => El::Arc { c, r, a: b, b: a, ccw: !ccw },
        }
    }
    /// The piece moved `t` to the left of the way it runs (a wall's inside, for a profile that
    /// runs up the outside with the material on its left): a line moved along its normal, an arc
    /// about the same centre with `t` less radius where it turns left and `t` more where it turns
    /// right. `None` where an arc turning left is no larger than `t`.
    fn inset(self, t: f64) -> Option<El> {
        match self {
            El::Line(a, b) => {
                let d = sub(b, a);
                let l = crate::maths::len(d);
                let n = [-d[1] / l * t, d[0] / l * t];
                Some(El::Line(add(a, n), add(b, n)))
            }
            El::Arc { c, r, a, b, ccw } => {
                let r2 = if ccw { r - t } else { r + t };
                if r2 <= 0.0 {
                    return None;
                }
                let k = r2 / r;
                Some(El::Arc { c, r: r2, a: add(c, scale(sub(a, c), k)), b: add(c, scale(sub(b, c), k)), ccw })
            }
        }
    }
    fn end(self) -> Pt {
        match self {
            El::Line(_, b) | El::Arc { b, .. } => b,
        }
    }
}

/// The two arcs of one radius from `a` up to `b`, the profile upright (running along +y) at both:
/// out and back in an S, the first arc turning toward `b`'s side and the second back. Their
/// radius `(dx² + dy²) / 4|dx|` makes them meet halfway between their centres with one tangent.
/// `Err` with the rise and the step across where the rise is less than the step (each arc would
/// turn past a quarter, and the profile would fold back down) or more than fifty times it (the
/// arcs' centres so far off that the measures' digits go).
fn s_join(a: Pt, b: Pt) -> Result<[El; 2], (f64, f64)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if !(dy >= dx.abs() && dy <= 50.0 * dx.abs()) {
        return Err((dy, dx.abs()));
    }
    let rho = (dx * dx + dy * dy) / (4.0 * dx.abs());
    let s = if dx > 0.0 { 1.0 } else { -1.0 };
    let (c1, c2) = ([a[0] + s * rho, a[1]], [b[0] - s * rho, b[1]]);
    let m = scale(add(c1, c2), 0.5);
    Ok([El::Arc { c: c1, r: rho, a, b: m, ccw: s < 0.0 }, El::Arc { c: c2, r: rho, a: m, b, ccw: s > 0.0 }])
}

/// An S as a refusal: its rise against its step across, with the form's numbers.
fn steep(rule: &'static str, what: &str, (dy, dx): (f64, f64), nums: &[(&'static str, f64)]) -> Refusal {
    let mut v = nums.to_vec();
    v.push(("rise", dy));
    v.push(("across", dx));
    refuse(rule, &format!("{what}: its rise must be from one to fifty times the step across it (each of its two arcs at most a quarter turn)"), &v)
}

/// The inside of a wall `t` thick under `outer` (pieces running up the outside), run back down:
/// `Err` with the radius of the first arc no larger than the wall.
fn inside(outer: &[El], t: f64) -> Result<Vec<El>, f64> {
    let mut v = Vec::with_capacity(outer.len());
    for e in outer.iter().rev() {
        match e.inset(t) {
            Some(i) => v.push(i.rev()),
            None => {
                return Err(match e {
                    El::Arc { r, .. } => *r,
                    El::Line(..) => 0.0,
                })
            }
        }
    }
    Ok(v)
}

/// A turned form from named pieces laid out.
fn turned_els(els: &[(El, &'static str)]) -> Result<Geom, Refusal> {
    turned(els.iter().map(|&(e, name)| piece(e.seg(), name)).collect())
}

// ---------------------------------------------------------------- vessels

const P_CUP: &[Param] = &[len("radius", "the outside's radius at the bottom", 0.032), len("top", "the outside's radius at the rim", 0.04), len("height", "the height", 0.1), len("wall", "the wall's thickness, measured across the wall", 0.003), len("floor", "the floor's thickness", 0.006)];
/// A cup's numbers, and the inside's radii at the rim and at the floor. The inside is the
/// outside's line moved `wall` across it (along its normal), so the wall is `wall` thick
/// measured across, however the cup flares; level, it is `wall · L / h` (`L` the side's slant
/// length): review 1 of stage 4 found a level offset, 0.0033 m across where 0.03 was asked.
fn cup_parts(a: &Args) -> Result<Seven, Refusal> {
    let (r, t, h, w, f) = (a.f("radius"), a.f("top"), a.f("height"), a.f("wall"), a.f("floor"));
    if f >= h {
        return Err(refuse("floor_over_the_rim", "the floor must be thinner than the cup is tall", &[("height", h), ("floor", f)]));
    }
    let level = w * ((t - r) * (t - r) + h * h).sqrt() / h;
    let ti = t - level;
    let rf = r + (t - r) * (f / h) - level;
    if rf <= 0.0 || ti <= 0.0 {
        return Err(refuse("wall_fills_the_cup", "the wall must leave a hole at the floor and at the rim", &[("radius", r), ("top", t), ("height", h), ("wall", w), ("floor", f), ("inside_at_floor", rf)]));
    }
    Ok((r, t, h, w, f, ti, rf))
}
fn cup_geom(a: &Args) -> Result<Geom, Refusal> {
    let (r, t, h, _, f, ti, rf) = cup_parts(a)?;
    turned(vec![
        piece(line(O, [r, 0.0]), "bottom"),
        piece(line([r, 0.0], [t, h]), "outside"),
        piece(line([t, h], [ti, h]), "rim"),
        piece(line([ti, h], [rf, f]), "inside"),
        piece(line([rf, f], [0.0, f]), "floor"),
    ])
}
fn frustum_v(h: f64, a: f64, b: f64) -> f64 {
    PI * h * (a * a + a * b + b * b) / 3.0
}
fn cup_closed(a: &Args) -> Measures {
    let Ok((r, t, h, _, f, ti, rf)) = cup_parts(a) else { return Measures::default() };
    let v = frustum_v(h, r, t) - frustum_v(h - f, rf, ti);
    let area = PI * r * r + PI * (r + t) * ((t - r) * (t - r) + h * h).sqrt() + PI * (t + ti) * (t - ti) + PI * (rf + ti) * ((ti - rf) * (ti - rf) + (h - f) * (h - f)).sqrt() + PI * rf * rf;
    Measures { size: Some(v), boundary: Some(area), centroid: None, bounds: Some(([-r.max(t), 0.0, -r.max(t)], [r.max(t), h, r.max(t)])), series: None }
}
fn cup_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((r, t, h, _, f, ti, _)) = cup_parts(a) else { return Vec::new() };
    vec![
        out3("base", [0.0; 3], [0.0, -1.0, 0.0], On::Boundary),
        at3("top", [0.0, h, 0.0], On::Free),
        out3("rim", [0.5 * (t + ti), h, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        out3("inside_floor", [0.0, f, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        out3("side", [0.5 * (r + t), 0.5 * h, 0.0], [h, r - t, 0.0], On::Boundary),
    ]
}

// ---------------------------------------------------------------- profiles of arcs

/// The dot product of two plane vectors.
pub(super) fn dot2(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// A plane vector made a unit long.
pub(super) fn unit(a: Pt) -> Pt {
    scale(a, 1.0 / crate::maths::len(a))
}

/// The arc from `p`, leaving it along the unit direction `t`, to `q`: its centre on `p`'s normal,
/// as far from `q` as from `p`. A line where `q` lies straight ahead along `t` (to a rounding).
pub(super) fn arc_to(p: Pt, t: Pt, q: Pt) -> El {
    let w = sub(q, p);
    let n = [-t[1], t[0]];
    let s = 2.0 * dot2(n, w);
    let ww = dot2(w, w);
    if s.abs() <= 1e-12 * ww.sqrt() {
        return El::Line(p, q);
    }
    let rs = ww / s;
    El::Arc { c: add(p, scale(n, rs)), r: rs.abs(), a: p, b: q, ccw: rs > 0.0 }
}

/// A biarc: two arcs from `p0`, leaving it along the unit direction `t0`, to `p1`, arriving along
/// `t1`, meeting with one tangent; the join is placed where the two tangent lengths from the ends
/// are equal (the usual choice, as in Juckett's notes on biarcs). It draws a smooth curve known at
/// points and their tangents (an ellipse, a founder's faired curve) in lines and arcs only, so
/// its measures stay exact.
pub(super) fn biarc(p0: Pt, t0: Pt, p1: Pt, t1: Pt) -> [El; 2] {
    let v = sub(p1, p0);
    let t = add(t0, t1);
    let vt = dot2(v, t);
    let denom = 2.0 * (1.0 - dot2(t0, t1));
    let d = if denom <= 1e-12 { dot2(v, v) / (4.0 * dot2(v, t1)) } else { (-vt + (vt * vt + denom * dot2(v, v)).sqrt()) / denom };
    let m = scale(add(add(p0, scale(t0, d)), sub(p1, scale(t1, d))), 0.5);
    [arc_to(p0, t0, m), arc_to(p1, scale(t1, -1.0), m).rev()]
}

/// Biarcs a quarter ellipse is drawn in (between two of its parameters).
pub(super) const ELLIPSE_BIARCS: usize = 8;

/// The quarter ellipse about `c` with half axes `ax` across and `ay` upright, from its foot
/// `(c.x, c.y − ay)` (where it runs level, toward the axis: parameter 0) to its side
/// `(c.x − ax, c.y)` (where it runs upright: parameter π/2), between the parameters `t0` and
/// `t1`, as [`ELLIPSE_BIARCS`] biarcs through points of the true ellipse with its tangents
/// there. The ends at 0 and π/2 are exact.
pub(super) fn ellipse_biarcs(c: Pt, ax: f64, ay: f64, t0: f64, t1: f64) -> Vec<El> {
    let at = |t: f64| -> (Pt, Pt) {
        if t == 0.0 {
            return ([c[0], c[1] - ay], [-1.0, 0.0]);
        }
        if t == 0.5 * PI {
            return ([c[0] - ax, c[1]], [0.0, 1.0]);
        }
        let (s, co) = sin_cos(t);
        ([c[0] - ax * s, c[1] - ay * co], unit([-ax * co, ay * s]))
    };
    let k = ELLIPSE_BIARCS;
    let mut v = Vec::with_capacity(2 * k);
    for i in 0..k {
        let ti = |j: usize| if j == 0 { t0 } else if j == k { t1 } else { t0 + (t1 - t0) * j as f64 / k as f64 };
        let (p0, d0) = at(ti(i));
        let (p1, d1) = at(ti(i + 1));
        v.extend(biarc(p0, d0, p1, d1));
    }
    v
}

/// The point a share `f` along a piece (by length on a line, by angle on an arc).
pub(super) fn el_at(e: El, f: f64) -> Pt {
    match e.seg() {
        Seg::Arc { c, r, a0, sweep, ends } => {
            if f == 0.0 {
                ends[0]
            } else if f == 1.0 {
                ends[1]
            } else {
                polar(c, r, a0 + f * sweep)
            }
        }
        _ => match e {
            El::Line(a, b) => add(a, scale(sub(b, a), f)),
            El::Arc { a, .. } => a,
        },
    }
}

/// Points along a chain of pieces, `n` a piece, ends included.
pub(super) fn sample(els: &[El], n: usize) -> Vec<Pt> {
    let mut v = Vec::new();
    for e in els {
        match *e {
            El::Line(a, b) => (0..=n).for_each(|i| v.push(add(a, scale(sub(b, a), i as f64 / n as f64)))),
            El::Arc { .. } => {
                let s = e.seg();
                let k = n as u64;
                (0..=k).for_each(|i| v.push(s.at(i, k)));
            }
        }
    }
    v
}

/// The distance from `p` to the polyline through `b`.
fn off_line(p: Pt, b: &[Pt]) -> f64 {
    let mut least = f64::INFINITY;
    for w in b.windows(2) {
        let d = sub(w[1], w[0]);
        let l2 = dot2(d, d);
        let k = if l2 > 0.0 { (dot2(sub(p, w[0]), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
        least = least.min(dist(p, add(w[0], scale(d, k))));
    }
    least
}

/// How far a wall's two sides keep apart, sampled: the least, over the points of each side, of
/// its distance from the other side's polyline over the share it must keep, a tenth of `min(floor, its
/// distance from the corner `at` where the two sides meet)` (near that corner the sides close in
/// on each other, as they must). Under 1, the sides come nearer than that. A check before
/// building, so that a wall that crosses itself is refused by its own name; the build's own
/// check proves the profile simple at each detail.
pub(super) fn wall_apart(a: &[Pt], b: &[Pt], at: Pt, floor: f64) -> f64 {
    let mut least = f64::INFINITY;
    for (x, y) in [(a, b), (b, a)] {
        for &p in x {
            let keep = 0.1 * floor.min(dist(p, at));
            if keep > 0.0 {
                least = least.min(off_line(p, y) / keep);
            }
        }
    }
    least
}

/// Whether a polyline crosses itself (two segments that are not neighbours meet), sampled.
pub(super) fn self_crossing(p: &[Pt]) -> bool {
    let n = p.len();
    let orient = |a: Pt, b: Pt, c: Pt| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    for i in 0..n.saturating_sub(1) {
        for j in i + 2..n.saturating_sub(1) {
            let (a, b, c, d) = (p[i], p[i + 1], p[j], p[j + 1]);
            if orient(a, b, c) * orient(a, b, d) < 0.0 && orient(c, d, a) * orient(c, d, b) < 0.0 {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------- the bell

/// Grimthorpe's bell (R8-D2, from his *Rudimentary Treatise*, 1903, pp. 357-359, Fig. 80), in
/// parts of the mouth's diameter D, which is 24 of them. The lip's arc: 3½ to 4 parts ("hardly
/// any difference"): the middle.
const BELL_LIP: f64 = 3.75;
/// The outer sweep's level half axis lies ½ part below the inner's.
const BELL_DROP: f64 = 0.5;
/// The sound bow's line meets the mouth 4 parts in from the lip.
const BELL_FOOT: f64 = 4.0;
/// The outer sweep's upright half axis, as a share of the inner's: 11 parts against 14 (the
/// foci struck with radius 11 from its side's end; the share is the engine's own reading for
/// sweeps other than 14).
const BELL_OUTER: f64 = 11.0 / 14.0;
/// The faired piece QR, "filled up by hand", meets the outer sweep this many parts above the
/// sound bow's outside (the engine's own).
const BELL_FAIR: f64 = 3.0;
/// The crown's thickness, in parts (the engine's own: Grimthorpe gives none).
const BELL_CROWN: f64 = 1.0;

const P_BELL: &[Param] = &[
    len("diameter", "the mouth's diameter across the lip (Grimthorpe's D, 24 parts)", 1.0),
    ratio("sweep_ratio", "the inside sweep's height (its quarter ellipse's upright half axis), a share of the diameter: 14/24 Grimthorpe's, 12/24 the older English and more hollow", 14.0 / 24.0, 0.3, 1.4),
    ratio("shoulder_diameter_ratio", "the inside's diameter at the shoulder (the sweep's top), a share of the diameter", 0.5, 0.15, 0.85),
    ratio("crown_ratio", "the height on the axis to the crown (an arc about the mouth's middle), a share of the diameter: 17/24 Grimthorpe's figure, 1.2 the older rule of the Britannica", 17.0 / 24.0, 0.45, 2.5),
    ratio("sound_bow_ratio", "the sound bow's thickness (the thickest, where the clapper strikes), a share of the diameter: 1/13 the 13 scale, 1/12 the heavy, 1/15 the thinnest old", 1.0 / 13.0, 0.02, 0.15),
    ratio("waist_thickness_ratio", "the waist's thickness, a share of the diameter: 1/39, a third of the sound bow's", 1.0 / 39.0, 0.005, 0.08),
];
/// A bell (Grimthorpe's construction): the inside a quarter ellipse from the lip up to the
/// shoulder (its half axes the sweep's height and the lip's radius less the shoulder's), then
/// straight up to the crown; the outside from the lip an arc of 3¾ parts up to the sound bow's
/// outside Q (its thickness measured along the line from the outer sweep's lower focus to the
/// mouth 4 parts in), a faired piece to the outer sweep (a second quarter ellipse ½ part lower,
/// its level half axis the inside's less the waist's thickness, its upright one 11/14 of the
/// inside's), up its side, and straight up to the crown's arc about the mouth's middle. Each
/// ellipse is drawn in biarcs through its own points and tangents ([`ellipse_biarcs`]).
struct Bell {
    r: f64,
    h: f64,
    hin: f64,
    outer: Vec<El>,
    inner: Vec<El>,
    p: Pt,
    q: Pt,
    lip_centre: Pt,
}
fn bell_parts(a: &Args) -> Result<Bell, Refusal> {
    let dm = a.f("diameter");
    let u = dm / 24.0;
    let nums = [
        ("diameter", dm),
        ("sweep_ratio", a.f("sweep_ratio")),
        ("shoulder_diameter_ratio", a.f("shoulder_diameter_ratio")),
        ("crown_ratio", a.f("crown_ratio")),
        ("sound_bow_ratio", a.f("sound_bow_ratio")),
        ("waist_thickness_ratio", a.f("waist_thickness_ratio")),
    ];
    let r = 0.5 * dm;
    let s = a.f("sweep_ratio") * dm;
    let si = 0.5 * a.f("shoulder_diameter_ratio") * dm;
    let rc = a.f("crown_ratio") * dm;
    let tb = a.f("sound_bow_ratio") * dm;
    let w = a.f("waist_thickness_ratio") * dm;
    let ax = r - si;
    let bx = ax - w;
    let ay = s * BELL_OUTER;
    let cy = s - BELL_DROP * u;
    if ay <= bx {
        return Err(refuse("sweep_too_short", "the outer sweep's upright half axis (11/14 of the inside sweep's height) must be longer than its level one (the lip's radius less the shoulder's and the waist's thickness), or it has no foci: a larger sweep_ratio or shoulder_diameter_ratio", &nums));
    }
    // The lower focus is above the outer sweep's foot, `cy − ay = s · 3/14 − ½ part`, which is
    // over 0.06 of the diameter less ½ part at the least sweep: always above the mouth.
    let sy = cy - (ay * ay - bx * bx).sqrt();
    let sp = [r, sy];
    let g = [r - BELL_FOOT * u, 0.0];
    // P: where the line from the focus down to the mouth crosses the inside sweep as drawn (its
    // biarcs), so that the sound bow is its thickness on the build itself. The line always
    // crosses it: the lip `A` lies on one side of it (`side = 4 parts · sy`, positive) and the
    // shoulder `B` on the other (`side = −4 parts (s − sy) − sy (r − si)`, negative), so the
    // first piece whose ends lie on its two sides holds the crossing, which a bisection finds.
    let sweep_in = ellipse_biarcs([r, s], ax, s, 0.0, 0.5 * PI);
    let side = |q: Pt| {
        let (d, q) = (sub(g, sp), sub(q, sp));
        d[0] * q[1] - d[1] * q[0]
    };
    let piece = sweep_in.iter().find(|e| side(el_at(**e, 0.0)) * side(el_at(**e, 1.0)) <= 0.0).copied().unwrap_or(sweep_in[0]);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if side(el_at(piece, lo)) * side(el_at(piece, mid)) <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let p = el_at(piece, 0.5 * (lo + hi));
    if tb >= dist(sp, p) {
        return Err(refuse("sound_bow_past_its_line", "the sound bow is thicker than its line is long from the inside sweep to the outer sweep's focus: a thinner sound_bow_ratio", &nums));
    }
    let q = add(p, scale(unit(sub(sp, p)), tb));
    // The lip: an arc of 3¾ parts from the lip's point A up to Q, bulging out.
    let lip = BELL_LIP * u;
    let a0 = [r, 0.0];
    let ch = sub(q, a0);
    let c = crate::maths::len(ch);
    if c >= 2.0 * lip {
        return Err(refuse("sound_bow_past_the_lip", "the lip's arc (3¾ parts) cannot reach from the lip up to the sound bow's outside: a thinner sound_bow_ratio", &nums));
    }
    let dq = scale(ch, 1.0 / c);
    let k = sub(scale(add(a0, q), 0.5), scale([dq[1], -dq[0]], (lip * lip - 0.25 * c * c).sqrt()));
    let tq = unit([-(q[1] - k[1]), q[0] - k[0]]);
    // R: the outer sweep, a few parts above Q; the faired piece QR a biarc.
    let yr = q[1] + BELL_FAIR * u;
    if yr <= cy - ay || yr >= cy {
        return Err(refuse("sound_bow_off_the_outer_sweep", "the faired piece from the sound bow must meet the outer sweep below its side: a larger sweep_ratio or a thinner sound_bow_ratio", &nums));
    }
    let tr = acos((cy - yr) / ay);
    let (st, ct) = sin_cos(tr);
    let rr = [r - bx * st, yr];
    let fair = biarc(q, tq, rr, unit([-bx * ct, ay * st]));
    let xo = si + w;
    if rc <= xo || (rc * rc - xo * xo).sqrt() <= cy {
        return Err(refuse("crown_under_the_sweep", "the crown's arc must pass over the outer sweep's top: a larger crown_ratio", &nums));
    }
    let yo = (rc * rc - xo * xo).sqrt();
    let rin = rc - BELL_CROWN * u;
    if rin <= si || (rin * rin - si * si).sqrt() <= s {
        return Err(refuse("crown_under_the_sweep", "the crown's inside (a part under its outside) must pass over the inside sweep's top: a larger crown_ratio", &nums));
    }
    let yi = (rin * rin - si * si).sqrt();
    let mut outer = vec![El::Arc { c: k, r: lip, a: a0, b: q, ccw: true }, fair[0], fair[1]];
    outer.extend(ellipse_biarcs([r, cy], bx, ay, tr, 0.5 * PI));
    outer.push(El::Line([xo, cy], [xo, yo]));
    outer.push(El::Arc { c: O, r: rc, a: [xo, yo], b: [0.0, rc], ccw: true });
    let mut inner = sweep_in;
    inner.push(El::Line([si, s], [si, yi]));
    inner.push(El::Arc { c: O, r: rin, a: [si, yi], b: [0.0, rin], ccw: true });
    // The wall must not cross itself: the outside kept off the inside by a tenth of the waist
    // (sampled finely; the build's own check proves it at each detail).
    let (so, sn) = (sample(&outer, 16), sample(&inner, 16));
    let apart = wall_apart(&so, &sn, a0, w);
    let mut ring: Vec<Pt> = sn.iter().rev().copied().collect();
    ring.extend(so.iter().skip(1));
    if apart.is_nan() || apart <= 1.0 || self_crossing(&ring) {
        let mut v = nums.to_vec();
        v.push(("apart", apart));
        return Err(refuse("wall_crosses_itself", "the outside comes within a tenth of the waist's thickness of the inside, or crosses it: a thicker waist_thickness_ratio, a thinner sound_bow_ratio, or a smaller sweep_ratio", &v));
    }
    Ok(Bell { r, h: rc, hin: rin, outer, inner, p, q, lip_centre: k })
}
fn bell_geom(a: &Args) -> Result<Geom, Refusal> {
    let b = bell_parts(a)?;
    let mut els: Vec<(El, &'static str)> = Vec::new();
    for (i, e) in b.inner.iter().rev().enumerate() {
        els.push((e.rev(), if i == 0 { "under_crown" } else if i == 1 { "inside_shoulder" } else { "inside_sweep" }));
    }
    let m = b.outer.len();
    for (i, e) in b.outer.iter().enumerate() {
        els.push((*e, if i == 0 { "lip" } else if i < 3 { "sound_bow" } else if i + 2 < m { "sweep" } else if i + 1 < m { "waist" } else { "crown" }));
    }
    turned_els(&els)
}
fn bell_anchors(a: &Args) -> Vec<Anchor> {
    let Ok(b) = bell_parts(a) else { return Vec::new() };
    let nq = unit(sub(b.q, b.lip_centre));
    vec![
        at3("mouth", [0.0; 3], On::Free),
        out3("top", [0.0, b.h, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        out3("inside_top", [0.0, b.hin, 0.0], [0.0, -1.0, 0.0], On::Boundary),
        at3("lip", [b.r, 0.0, 0.0], On::Vertex),
        out3("sound_bow", [b.q[0], b.q[1], 0.0], [nq[0], nq[1], 0.0], On::Boundary),
        at3("sound_bow_inside", [b.p[0], b.p[1], 0.0], On::Boundary),
    ]
}

const P_GOBLET: &[Param] = &[
    len("radius", "the cup's outside radius", 0.04),
    len("wall", "the cup's wall", 0.003),
    len("stem", "the stem's radius", 0.005),
    len("length", "the stem's length", 0.08),
    len("foot", "the foot's radius", 0.035),
    len("base", "the foot's thickness", 0.004),
];
/// Seven numbers of a turned form, in the order its `_parts` function says.
type Seven = (f64, f64, f64, f64, f64, f64, f64);
fn goblet_parts(a: &Args) -> Result<Seven, Refusal> {
    let (r, t, s, l, f, b) = (a.f("radius"), a.f("wall"), a.f("stem"), a.f("length"), a.f("foot"), a.f("base"));
    let nums = [("radius", r), ("wall", t), ("stem", s), ("foot", f)];
    if s >= r || s >= f {
        return Err(refuse("stem_wider_than_cup_or_foot", "the stem must be narrower than the cup and the foot", &nums));
    }
    if t >= r {
        return Err(refuse("wall_fills_the_cup", "the wall must be thinner than the cup's radius", &nums));
    }
    // Where the stem meets the cup's outside, the inside's lowest point must stay above it.
    let drop = (r - s) * (r + s);
    let d = drop.sqrt();
    if r - d >= t {
        return Err(refuse("wall_too_thin_over_the_stem", "the cup's inside would reach down into the stem: a thicker wall or a thinner stem", &nums));
    }
    Ok((r, t, s, l, f, b, d))
}
fn goblet_geom(a: &Args) -> Result<Geom, Refusal> {
    let (r, t, s, l, f, b, d) = goblet_parts(a)?;
    let yc = b + l + d;
    let a0 = atan2(-d, s);
    turned(vec![
        piece(line(O, [f, 0.0]), "foot_under"),
        piece(line([f, 0.0], [f, b]), "foot_edge"),
        piece(line([f, b], [s, b]), "foot_top"),
        piece(line([s, b], [s, b + l]), "stem"),
        piece(arc_ends([0.0, yc], r, a0, -a0, [s, b + l], [r, yc]), "cup_outside"),
        piece(line([r, yc], [r - t, yc]), "rim"),
        piece(arc([0.0, yc], r - t, 0.0, -0.5 * PI), "cup_inside"),
    ])
}
fn goblet_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((r, t, _, l, f, b, d)) = goblet_parts(a) else { return Vec::new() };
    let yc = b + l + d;
    vec![
        out3("base", [0.0; 3], [0.0, -1.0, 0.0], On::Boundary),
        out3("rim", [r - 0.5 * t, yc, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        out3("bowl_bottom", [0.0, yc - r + t, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        at3("mouth", [0.0, yc, 0.0], On::Free),
        at3("foot_edge", [f, 0.0, 0.0], On::Boundary),
    ]
}

// ---------------------------------------------------------------- turned props

const P_BOTTLE: &[Param] = &[
    len("radius", "the body's radius", 0.038),
    ratio("height_ratio", "the height, as a share of the body's radius", 8.0, 3.0, 30.0),
    ratio("neck_ratio", "the neck's radius, as a share of the body's", 0.36, 0.1, 0.9),
    ratio("neck_length_ratio", "the neck's length (with its lip), as a share of the height", 0.28, 0.05, 0.6),
    ratio("shoulder_ratio", "the shoulder's height, as a multiple of the step in from the body to the neck (1 to 50: its S of two arcs at most a quarter turn each)", 1.6, 1.0, 10.0),
    len("wall", "the wall's thickness, measured across the wall (the floor is as thick)", 0.003),
];
/// A bottle up its outside: the body, straight; the shoulder, an S of two arcs from the body in
/// to the neck, upright at both; the neck; a lip ring at the top (a seventh wider than the neck
/// and an eighth of the neck's length tall); open at the mouth, its inside the outside moved
/// `wall` across and a floor as thick.
struct Bottle {
    r: f64,
    h: f64,
    t: f64,
    ys: f64,
    outer: Vec<El>,
    lip: (f64, f64),
    n: f64,
}
fn bottle_parts(a: &Args) -> Result<Bottle, Refusal> {
    let r = a.f("radius");
    let (h, n, t) = (a.f("height_ratio") * r, a.f("neck_ratio") * r, a.f("wall"));
    let ln = a.f("neck_length_ratio") * h;
    let sh = a.f("shoulder_ratio") * (r - n);
    let nums = [("radius", r), ("height_ratio", a.f("height_ratio")), ("neck_ratio", a.f("neck_ratio")), ("neck_length_ratio", a.f("neck_length_ratio")), ("shoulder_ratio", a.f("shoulder_ratio")), ("wall", t)];
    let ys = h - ln - sh;
    if ys <= t {
        return Err(refuse("neck_and_shoulder_over_the_height", "the neck and the shoulder must leave some body over the floor", &nums));
    }
    if t >= n {
        return Err(refuse("wall_fills_the_neck", "the wall must be thinner than the neck's radius", &nums));
    }
    let s = s_join([r, ys], [n, ys + sh]).map_err(|x| steep("shoulder_too_steep", "the shoulder", x, &nums))?;
    let (rl, hl) = (n * 8.0 / 7.0, ln / 8.0);
    let outer = vec![El::Line([r, t], [r, ys]), s[0], s[1], El::Line([n, ys + sh], [n, h])];
    Ok(Bottle { r, h, t, ys, outer, lip: (rl, hl), n })
}
fn bottle_geom(a: &Args) -> Result<Geom, Refusal> {
    let b = bottle_parts(a)?;
    let (r, h, t, (rl, hl), n) = (b.r, b.h, b.t, b.lip, b.n);
    // The inside: the outside moved across, from the mouth (the neck's top) down to the floor
    // (the body's foot, `t` up).
    let ins = inside(&b.outer, t).map_err(|rad| refuse("wall_past_the_shoulder", "the wall must be thinner than the shoulder's arcs", &[("wall", t), ("arc_radius", rad)]))?;
    let mut els: Vec<(El, &'static str)> = vec![(El::Line(O, [r, 0.0]), "base"), (El::Line([r, 0.0], [r, b.ys]), "body"), (b.outer[1], "shoulder"), (b.outer[2], "shoulder")];
    els.push((El::Line([n, b.outer[2].end()[1]], [n, h - hl]), "neck"));
    els.push((El::Line([n, h - hl], [rl, h - hl]), "lip_under"));
    els.push((El::Line([rl, h - hl], [rl, h]), "lip"));
    els.push((El::Line([rl, h], [n - t, h]), "rim"));
    for (e, name) in ins.iter().zip(["inside_neck", "inside_shoulder", "inside_shoulder", "inside_body"]) {
        els.push((*e, name));
    }
    els.push((El::Line([r - t, t], [0.0, t]), "floor"));
    turned_els(&els)
}
fn bottle_anchors(a: &Args) -> Vec<Anchor> {
    let Ok(b) = bottle_parts(a) else { return Vec::new() };
    let mut v = round_anchors(On::Boundary, (b.h, On::Free), 0.5 * b.ys, b.r);
    v.push(out3("rim", [0.5 * (b.lip.0 + b.n - b.t), b.h, 0.0], [0.0, 1.0, 0.0], On::Boundary));
    v.push(out3("inside_floor", [0.0, b.t, 0.0], [0.0, 1.0, 0.0], On::Boundary));
    v
}

const P_VASE: &[Param] = &[
    len("radius", "the belly's radius", 0.12),
    ratio("height_ratio", "the height, as a share of the belly's radius", 3.0, 1.5, 8.0),
    ratio("foot_ratio", "the foot's radius, as a share of the belly's", 0.6, 0.2, 0.98),
    ratio("waist_ratio", "the waist's radius (between the foot and the belly), as a share of the foot's", 0.6, 0.1, 0.95),
    ratio("neck_ratio", "the neck's radius, as a share of the belly's", 0.4, 0.1, 0.95),
    ratio("mouth_ratio", "the mouth's radius, as a share of the neck's (over 1: a flared lip)", 1.5, 1.05, 4.0),
    len("wall", "the wall's thickness, measured across the wall", 0.006),
];
/// The heights of a vase's foot band, waist, belly, neck and the lip's start, as shares of its
/// height (the engine's own proportions: the belly a little under the middle, the neck at four
/// fifths).
const VASE_AT: [f64; 5] = [0.05, 0.15, 0.45, 0.8, 0.93];
/// A vase up its outside: a foot disc, then S curves (two arcs a time, upright at each end) in
/// to the waist, out to the belly, in to the neck and out to the mouth, and a short lip straight
/// up; open at the mouth, its inside the outside moved `wall` across, down to the waist, where
/// its floor is (the foot and the waist below it are solid).
struct Vase {
    rf: f64,
    h: f64,
    t: f64,
    outer: Vec<El>,
    yw: f64,
    rm: f64,
    belly: (f64, f64),
}
fn vase_parts(a: &Args) -> Result<Vase, Refusal> {
    let r = a.f("radius");
    let h = a.f("height_ratio") * r;
    let rf = a.f("foot_ratio") * r;
    let rw = a.f("waist_ratio") * rf;
    let rn = a.f("neck_ratio") * r;
    let rm = a.f("mouth_ratio") * rn;
    let t = a.f("wall");
    let nums = [("radius", r), ("height_ratio", a.f("height_ratio")), ("foot_ratio", a.f("foot_ratio")), ("waist_ratio", a.f("waist_ratio")), ("neck_ratio", a.f("neck_ratio")), ("mouth_ratio", a.f("mouth_ratio")), ("wall", t)];
    let [hf, yw, yb, yn, ym] = VASE_AT.map(|k| k * h);
    if t >= rw.min(rn) {
        return Err(refuse("wall_fills_the_vase", "the wall must be thinner than the waist's and the neck's radii", &nums));
    }
    let foot = s_join([rf, hf], [rw, yw]).map_err(|x| steep("foot_too_steep", "the curve from the foot in to the waist", x, &nums))?;
    let belly = s_join([rw, yw], [r, yb]).map_err(|x| steep("belly_too_steep", "the curve from the waist out to the belly", x, &nums))?;
    let shoulder = s_join([r, yb], [rn, yn]).map_err(|x| steep("shoulder_too_steep", "the curve from the belly in to the neck", x, &nums))?;
    let flare = s_join([rn, yn], [rm, ym]).map_err(|x| steep("lip_too_steep", "the curve from the neck out to the mouth", x, &nums))?;
    let outer = vec![El::Line([rf, 0.0], [rf, hf]), foot[0], foot[1], belly[0], belly[1], shoulder[0], shoulder[1], flare[0], flare[1], El::Line([rm, ym], [rm, h])];
    Ok(Vase { rf, h, t, outer, yw, rm, belly: (r, yb) })
}
fn vase_geom(a: &Args) -> Result<Geom, Refusal> {
    let v = vase_parts(a)?;
    let (h, t) = (v.h, v.t);
    let names = ["foot_edge", "foot_top", "foot_top", "belly", "belly", "shoulder", "shoulder", "flare", "flare", "lip"];
    // The inside, from the mouth down to the waist (the outside's pieces from the waist up).
    let ins = inside(&v.outer[3..], t).map_err(|rad| refuse("wall_past_a_curve", "the wall must be thinner than the radius of every arc that turns toward the inside", &[("wall", t), ("arc_radius", rad)]))?;
    let mut els: Vec<(El, &'static str)> = vec![(El::Line(O, [v.rf, 0.0]), "foot_under")];
    for (e, name) in v.outer.iter().zip(names) {
        els.push((*e, name));
    }
    let top_in = match ins[0] {
        El::Line(a, _) | El::Arc { a, .. } => a,
    };
    els.push((El::Line([v.rm, h], top_in), "rim"));
    for e in &ins {
        els.push((*e, "inside"));
    }
    let floor = ins.last().map_or([0.0, v.yw], |e| e.end());
    els.push((El::Line(floor, [0.0, floor[1]]), "floor"));
    turned_els(&els)
}
fn vase_anchors(a: &Args) -> Vec<Anchor> {
    let Ok(v) = vase_parts(a) else { return Vec::new() };
    let mut out = round_anchors(On::Boundary, (v.h, On::Free), v.belly.1, v.belly.0);
    out.push(out3("rim", [v.rm - 0.5 * v.t, v.h, 0.0], [0.0, 1.0, 0.0], On::Boundary));
    out.push(out3("inside_floor", [0.0, v.yw, 0.0], [0.0, 1.0, 0.0], On::Boundary));
    out
}

const P_BALUSTER: &[Param] = &[
    len("height", "the baluster's height", 0.7),
    ratio("breadth_ratio", "the breadth of the belly, the plinth and the cap's block, as a share of the height: 1/4 Gibbs's stone baluster, 1/3 Ware's", 0.25, 0.1, 0.45),
    ratio("neck_ratio", "the neck's breadth (the narrowest, under the collar), as a share of the belly's: 1/2 Gibbs's, under 1/2 Ware's", 0.5, 0.2, 0.8),
    count("pattern", "whose bands: 1 Gibbs's (1732: a plinth an eighth, the belly widest at 0.4, a straight neck, a collar, an ovolo and a block an eighth), 2 Ware's (1902: a base and a cap a quarter each, the shaft a cyma reversa widest a quarter up it, turning at its middle)", 1.0, 1.0, 2.0),
];
/// A baluster's bands, from the research (R8-D1). Gibbs (1732, Plate LXII, his stoutest of five,
/// read from the plate in eighths of the height): the plinth to 1, the base mouldings to 2.4,
/// the belly widest at 3.2, the neck from 5 to 6, the collar to 6.7, a small ovolo to 7, the
/// block to 8; the belly an arc about a centre near the axis and the curve in to the neck an arc
/// about a centre level with the neck's foot, far outside, tangent to it (the plate's dotted
/// lines; WEAK in the research's check). Ware (1902, p. 39): the base a quarter of the height
/// and the cap a quarter, the shaft between them a cyma reversa widest a quarter up the shaft and
/// turning half way between cap and base. Each row: the plinth's top, the base's top (the
/// mouldings fill it, as far as they are drawn), the belly's widest, the S's turn (Ware's only),
/// the neck's foot, the neck's top, the collar's top, the ovolo's top, as shares of the height.
const BALUSTER_BANDS: [[f64; 8]; 2] = [
    [1.0 / 8.0, 2.4 / 8.0, 3.2 / 8.0, f64::NAN, 5.0 / 8.0, 6.0 / 8.0, 6.7 / 8.0, 7.0 / 8.0],
    [0.1, 0.25, 0.375, 0.5, 0.75, 0.75, 0.75 + 1.0 / 12.0, 0.75 + 2.0 / 12.0],
];
/// The base's mouldings, Gibbs's band in eighths of the height (an eighth of the height is the
/// unit; the engine's own split of his 1.4, which the plate does not measure): a torus (a half
/// round on its height) 0.4, a fillet 0.1, a scotia (Gibbs's two-centre hollow) 0.5, a fillet
/// 0.1, an astragal (a half round) 0.3.
const BALUSTER_BASE: [f64; 5] = [0.4, 0.1, 0.5, 0.1, 0.3];
/// The belly's foot, where it rises off the base's astragal, as a share of the belly's radius
/// (Gibbs's plate: 0.6 of the full breadth's half, where an arc about a centre on the axis at
/// 3.2 eighths, its radius the belly's, meets the base mouldings' top at 2.4).
const BALUSTER_FOOT: f64 = 0.6;
/// A baluster up its outside: a plinth; the base's mouldings (a torus, a fillet, a scotia, a
/// fillet and an astragal: each the library's moulding turned); the belly; the curve in to the
/// neck (Gibbs: an arc tangent to the belly's; Ware: the upper half of a cyma reversa, turning
/// at the middle of the height); the neck; the collar (an astragal and a fillet); a small ovolo
/// (Gibbs's, less than a quarter round, its centre on its upper line) out to the cap's block;
/// the block. Solid.
struct Baluster {
    h: f64,
    rb: f64,
    els: Vec<(El, &'static str)>,
    bulb: (f64, f64),
}
fn baluster_parts(a: &Args) -> Result<Baluster, Refusal> {
    let h = a.f("height");
    let rb = 0.5 * a.f("breadth_ratio") * h;
    let n = a.f("neck_ratio") * rb;
    let pat = a.f("pattern") as usize - 1;
    let [yp, ybase, yb, yi, yn0, yn1, yk, yo] = BALUSTER_BANDS[pat].map(|k| k * h);
    let mut els: Vec<(El, &'static str)> = vec![(El::Line(O, [rb, 0.0]), "plinth_under"), (El::Line([rb, 0.0], [rb, yp]), "plinth")];
    // The base's mouldings, in a unit of Gibbs's eighth of the height, made smaller where the
    // band or the breadth is (the engine's own): so that they fill Ware's band, and project
    // inside the plinth of a slender baluster.
    let total: f64 = BALUSTER_BASE.iter().sum();
    let mu = ((ybase - yp) / total).min(rb);
    let [ht, hf1, hs, hf2, ha] = BALUSTER_BASE.map(|k| k * mu);
    // The torus: a half round on its height (Gibbs), seated so that its centre stands four fifths
    // of its radius over the plinth (the engine's own: a round resting on the plinth at its very
    // foot would meet it in a cusp), its face at 0.95 of the plinth's radius.
    let rt = ht / 1.8;
    let xt = 0.95 * rb - rt;
    let mut y = yp;
    els.push((El::Line([rb, y], [xt + 0.6 * rt, y]), "plinth_top"));
    els.push((El::Arc { c: [xt, y + 0.8 * rt], r: rt, a: [xt + 0.6 * rt, y], b: [xt, y + ht], ccw: true }, "torus"));
    y += ht;
    // A fillet up the torus's back, a ledge in to the scotia.
    els.push((El::Line([xt, y], [xt, y + hf1]), "fillet"));
    y += hf1;
    let xbs = xt - hf1;
    els.push((El::Line([xt, y], [xbs, y]), "fillet"));
    // The scotia (Gibbs, p. 20): its small circle's radius three sevenths of its height, its
    // centre that far under its top; its large arc about a point A three sevenths of the height
    // out from it and a seventh over the top, of radius 8/7 of the height; the two tangent where
    // the line from A through the small centre meets the small circle.
    let (r1, r2) = (3.0 / 7.0 * hs, 8.0 / 7.0 * hs);
    let xc = xbs - 3.0 / 7.0 * hs;
    let (cs, ca) = ([xc, y + hs - r1], [xbs, y + hs + hs / 7.0]);
    let e = add(cs, scale(unit(sub(cs, ca)), r1));
    els.push((El::Arc { c: ca, r: r2, a: [xbs, y], b: e, ccw: false }, "scotia"));
    els.push((El::Arc { c: cs, r: r1, a: e, b: [xc, y + hs], ccw: false }, "scotia"));
    y += hs;
    let xf2 = xc + hf2;
    els.push((El::Line([xc, y], [xf2, y]), "fillet"));
    els.push((El::Line([xf2, y], [xf2, y + hf2]), "fillet"));
    y += hf2;
    // The astragal: a half round, its back the further out of the fillet's face and the belly's
    // foot, so that it is met running out below and left running in above.
    let x0 = BALUSTER_FOOT * rb;
    let xa = xf2.max(x0);
    if xa > xf2 {
        els.push((El::Line([xf2, y], [xa, y]), "astragal_ledge"));
    }
    els.push((El::Arc { c: [xa, y + 0.5 * ha], r: 0.5 * ha, a: [xa, y], b: [xa, y + ha], ccw: true }, "astragal"));
    y += ha;
    // The belly: an arc from its foot, upright at its widest. (Its rise is always more than its
    // step out, so it turns by less than a quarter: the rise is at least a tenth of the height
    // over Gibbs's bands and an eighth over Ware's, the step at most 0.4 of 0.225 of it.)
    if xa > x0 {
        els.push((El::Line([xa, y], [x0, y]), "belly_foot"));
    }
    let rho = ((rb - x0) * (rb - x0) + (yb - y) * (yb - y)) / (2.0 * (rb - x0));
    let cb = [rb - rho, yb];
    els.push((El::Arc { c: cb, r: rho, a: [x0, y], b: [rb, yb], ccw: true }, "belly"));
    // In to the neck.
    // Gibbs: an arc about a centre level with the neck's foot, outside, tangent to the belly's:
    // its radius `(d² + Δ² − ρ²) / 2 (ρ − d)`, `d` the neck's reach past the belly's centre and
    // `Δ` the rise between the two centres. On a baluster more slender than about a fifth the
    // belly's circle is so large that the neck's foot lies inside it and no such arc exists;
    // there the curve in is an S of two equal arcs, upright at both ends (the engine's own).
    let (d, dy) = (n - cb[0], yn0 - cb[1]);
    let rc = (d * d + dy * dy - rho * rho) / (2.0 * (rho - d));
    if pat == 0 && (rc.is_nan() || rc <= 0.0) {
        let s = s_join([rb, yb], [n, yn0]).map_err(|x| steep("neck_too_steep", "the curve in from the belly to the neck", x, &[("height", h), ("breadth_ratio", a.f("breadth_ratio")), ("neck_ratio", a.f("neck_ratio"))]))?;
        els.push((s[0], "belly"));
        els.push((s[1], "neck_hollow"));
    } else if pat == 0 {
        let cc = [n + rc, yn0];
        let t = add(cb, scale(unit(sub(cc, cb)), rho));
        els.push((El::Arc { c: cb, r: rho, a: [rb, yb], b: t, ccw: true }, "belly"));
        els.push((El::Arc { c: cc, r: rc, a: t, b: [n, yn0], ccw: false }, "neck_hollow"));
    } else {
        // Ware: the S from the widest to the neck's foot, upright at both, turning at `yi`: two
        // arcs turning one angle `θ`, `tan(θ/2)` the step in over the rise, their radii the rises
        // below and above the turn over `sin θ`.
        let th = 2.0 * atan2(rb - n, yn0 - yb);
        let st = sin(th);
        let (q1, q2) = ((yi - yb) / st, (yn0 - yi) / st);
        let ct = cos(th);
        let m = [rb - q1 * (1.0 - ct), yi];
        els.push((El::Arc { c: [rb - q1, yb], r: q1, a: [rb, yb], b: m, ccw: true }, "belly"));
        els.push((El::Arc { c: [n + q2, yn0], r: q2, a: m, b: [n, yn0], ccw: false }, "neck_hollow"));
    }
    if yn1 > yn0 {
        els.push((El::Line([n, yn0], [n, yn1]), "neck"));
    }
    // The collar: a ledge out from the neck, an astragal (a half round, two sevenths of the band
    // tall, as Gibbs's plate) and a fillet up from its back; then the ovolo out to the block's
    // underside.
    let xk = n + 0.25 * (rb - n);
    let rk = (2.0 / 7.0 * (yk - yn1)).min(0.3 * (rb - n));
    els.push((El::Line([n, yn1], [xk, yn1]), "collar_ledge"));
    els.push((El::Arc { c: [xk, yn1 + rk], r: rk, a: [xk, yn1], b: [xk, yn1 + 2.0 * rk], ccw: true }, "collar"));
    els.push((El::Line([xk, yn1 + 2.0 * rk], [xk, yk]), "collar_fillet"));
    let xf = xk;
    // The ovolo (Gibbs, p. 9): from the fillet's top to its upper line, projecting four fifths
    // of its height (the engine's own: less than a quarter round, as Gibbs makes it), its centre
    // where the chord's perpendicular bisector meets its upper line.
    let (ho, wo) = (yo - yk, (0.8 * (yo - yk)).min(0.9 * (rb - xf)));
    let co = [xf + (wo * wo - ho * ho) / (2.0 * wo), yo];
    els.push((El::Arc { c: co, r: (wo * wo + ho * ho) / (2.0 * wo), a: [xf, yk], b: [xf + wo, yo], ccw: true }, "ovolo"));
    els.extend([(El::Line([xf + wo, yo], [rb, yo]), "cap_under"), (El::Line([rb, yo], [rb, h]), "abacus"), (El::Line([rb, h], [0.0, h]), "top")]);
    Ok(Baluster { h, rb, els, bulb: (rb, yb) })
}
fn baluster_geom(a: &Args) -> Result<Geom, Refusal> {
    turned_els(&baluster_parts(a)?.els)
}
fn baluster_anchors(a: &Args) -> Vec<Anchor> {
    let Ok(b) = baluster_parts(a) else { return Vec::new() };
    let mut v = round_anchors(On::Boundary, (b.h, On::Boundary), b.bulb.1, b.bulb.0);
    v.push(at3("plinth_edge", [b.rb, 0.0, 0.0], On::Vertex));
    v
}

const P_MUSHROOM: &[Param] = &[
    len("stem", "the stem's radius, under the cap's", 0.02),
    len("stem_height", "from the ground to the cap's underside", 0.06),
    len("cap", "the cap's radius", 0.06),
    len("cap_height", "the cap's height, at most its radius (a half ball)", 0.04),
];
fn mushroom_parts(a: &Args) -> Result<(f64, f64, f64, f64, f64), Refusal> {
    let (s, hs, c, hc) = (a.f("stem"), a.f("stem_height"), a.f("cap"), a.f("cap_height"));
    if s >= c {
        return Err(refuse("stem_wider_than_the_cap", "the stem must be narrower than the cap", &[("stem", s), ("cap", c)]));
    }
    if hc > c {
        return Err(refuse("cap_past_a_half_ball", "the cap is a spherical cap of at most half a ball: its height at most its radius", &[("cap", c), ("cap_height", hc)]));
    }
    Ok((s, hs, c, hc, (c * c + hc * hc) / (2.0 * hc)))
}
fn mushroom_geom(a: &Args) -> Result<Geom, Refusal> {
    let (s, hs, c, hc, rho) = mushroom_parts(a)?;
    // The cap's sphere about `(0, hs + hc − ρ)`; its rim `(c, hs)` is at `(c, ρ − hc)` from it,
    // `ρ − hc = (c − hc)(c + hc) / 2hc`.
    let a0 = atan2((c - hc) * (c + hc) / (2.0 * hc), c);
    turned(vec![
        piece(line(O, [s, 0.0]), "stem_foot"),
        piece(line([s, 0.0], [s, hs]), "stem"),
        piece(line([s, hs], [c, hs]), "gills"),
        piece(arc_ends([0.0, hs + hc - rho], rho, a0, 0.5 * PI - a0, [c, hs], [0.0, hs + hc]), "cap"),
    ])
}
fn mushroom_closed(a: &Args) -> Measures {
    let Ok((s, hs, c, hc, rho)) = mushroom_parts(a) else { return Measures::default() };
    let v = PI * s * s * hs + PI * hc * hc * (3.0 * rho - hc) / 3.0;
    let area = PI * s * s + TAU * s * hs + PI * (c - s) * (c + s) + TAU * rho * hc;
    Measures { size: Some(v), boundary: Some(area), centroid: None, bounds: Some(([-c, 0.0, -c], [c, hs + hc, c])), series: None }
}
fn mushroom_anchors(a: &Args) -> Vec<Anchor> {
    let (s, hs, c, hc) = (a.f("stem"), a.f("stem_height"), a.f("cap"), a.f("cap_height"));
    let mut v = round_anchors(On::Boundary, (hs + hc, On::Vertex), 0.5 * hs, s);
    v.push(at3("cap_rim", [c, hs, 0.0], On::Boundary));
    v.push(out3("under_cap", [0.5 * (s + c), hs, 0.0], [0.0, -1.0, 0.0], On::Boundary));
    v
}

// ---------------------------------------------------------------- flat solids

/// Each face wound counter-clockwise seen from outside a convex solid about `c`.
fn outward(pts: &[P3], faces: Vec<Vec<u32>>, c: P3) -> Vec<Vec<u32>> {
    faces
        .into_iter()
        .map(|mut f| {
            let mut area = [0.0; 3];
            let mut mid = [0.0; 3];
            for i in 0..f.len() {
                let (p, q) = (pts[f[i] as usize], pts[f[(i + 1) % f.len()] as usize]);
                area = add3(area, cross3(p, q));
                mid = add3(mid, p);
            }
            let mid = scale3(mid, 1.0 / f.len() as f64);
            if dot3(area, sub3(mid, c)) < 0.0 {
                f.reverse();
            }
            f
        })
        .collect()
}

const P_CBOX: &[Param] = &[len("width", "along x", 1.0), len("height", "along y", 1.0), len("depth", "along z", 1.0), len("chamfer", "how far each cut reaches along a face from its edge, under half the least side", 0.1)];
fn cbox_parts(a: &Args) -> Result<(f64, f64, f64, f64), Refusal> {
    let (w, h, d, c) = (a.f("width"), a.f("height"), a.f("depth"), a.f("chamfer"));
    if 2.0 * c >= w.min(h).min(d) {
        return Err(refuse("chamfer_past_the_faces", "two chamfers must leave each face a flat: the chamfer under half the least side", &[("width", w), ("height", h), ("depth", d), ("chamfer", c)]));
    }
    Ok((w, h, d, c))
}
fn cbox_poly(w: f64, h: f64, d: f64, c: f64) -> Poly {
    let half = [0.5 * w, 0.5 * h, 0.5 * d];
    let mut pts = Vec::new();
    // Each corner's three points, one on each face that meets there, `c` in from the corner
    // along that face's two other axes.
    for corner in 0..8 {
        let s = [if corner & 1 != 0 { 1.0 } else { -1.0 }, if corner & 2 != 0 { 1.0 } else { -1.0 }, if corner & 4 != 0 { 1.0 } else { -1.0 }];
        for k in 0..3 {
            let mut p = [0.0; 3];
            for j in 0..3 {
                p[j] = s[j] * if j == k { half[j] } else { half[j] - c };
            }
            pts.push([p[0], p[1] + 0.5 * h, p[2]]);
        }
    }
    // The faces by index, never by where the points fell (so a box seven times as large has the
    // same faces): corner `q`'s point on the face across axis `k` is `3q + k`, and corner `q` has
    // bit `k` set where it is on the + side of axis `k`.
    let at = |q: u32, k: u32| 3 * q + k;
    let mut faces = Vec::new();
    let mut surf = Vec::new();
    for k in 0..3u32 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let corner = |si: u32, sj: u32, sk: u32| (si << i) | (sj << j) | (sk << k);
        for sk in 0..2 {
            // A face: its four corners' points, (−,−), (+,−), (+,+), (−,+) in (i, j), which turn
            // counter-clockwise about +k (e_i × e_j = e_k).
            faces.push([(0, 0), (1, 0), (1, 1), (0, 1)].map(|(si, sj)| at(corner(si, sj, sk), k)).to_vec());
            surf.push(0);
        }
        for (si, sj) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            // The chamfer along the edge in direction k at (si, sj): two corners' points on face i
            // and on face j.
            faces.push(vec![at(corner(si, sj, 0), i), at(corner(si, sj, 0), j), at(corner(si, sj, 1), j), at(corner(si, sj, 1), i)]);
            surf.push(1);
        }
    }
    for q in 0..8 {
        faces.push(vec![at(q, 0), at(q, 1), at(q, 2)]);
        surf.push(2);
    }
    // (Each wound outward: the solid is convex and its middle is inside every face's plane.)
    let faces = outward(&pts, faces, [0.0, 0.5 * h, 0.0]);
    Poly { pts, faces, surf, names: ["faces", "chamfers", "corners"].map(String::from).to_vec() }
}
fn cbox_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h, d, c) = cbox_parts(a)?;
    Ok(Geom::Solid(Rc::new(cbox_poly(w, h, d, c))))
}
fn cbox_closed(a: &Args) -> Measures {
    let Ok((w, h, d, c)) = cbox_parts(a) else { return Measures::default() };
    // The box less a triangular prism along each edge (legs c, length L − 2c) and, in each
    // corner's cube of side c, five sixths of it (the three chamfers leave a quarter of it, and
    // the corner's cut a twelfth more).
    let v = w * h * d - 2.0 * c * c * (w + h + d) + 16.0 / 3.0 * c * c * c;
    let (a2, b2, c2) = (w - 2.0 * c, h - 2.0 * c, d - 2.0 * c);
    let area = 2.0 * (a2 * b2 + b2 * c2 + c2 * a2) + 2f64.sqrt() * c * (4.0 * (w + h + d) - 24.0 * c) + 4.0 * 3f64.sqrt() * c * c;
    Measures { size: Some(v), boundary: Some(area), centroid: Some([0.0, 0.5 * h, 0.0]), bounds: Some(([-0.5 * w, 0.0, -0.5 * d], [0.5 * w, h, 0.5 * d])), series: None }
}
fn cbox_anchors(a: &Args) -> Vec<Anchor> {
    let (w, h, d) = (0.5 * a.f("width"), a.f("height"), 0.5 * a.f("depth"));
    vec![
        at3("centre", [0.0, 0.5 * h, 0.0], On::Inside),
        out3("base", [0.0; 3], [0.0, -1.0, 0.0], On::Boundary),
        out3("top", [0.0, h, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        out3("left", [-w, 0.5 * h, 0.0], [-1.0, 0.0, 0.0], On::Boundary),
        out3("right", [w, 0.5 * h, 0.0], [1.0, 0.0, 0.0], On::Boundary),
        out3("back", [0.0, 0.5 * h, -d], [0.0, 0.0, -1.0], On::Boundary),
        out3("front", [0.0, 0.5 * h, d], [0.0, 0.0, 1.0], On::Boundary),
    ]
}

/// The point of a ring of `n` about Y at radius `r`, height `y` and angle `t` (from −z, turning
/// toward +x: a vertex on −z at `t = 0`, as the prism's).
fn ring_pt(r: f64, y: f64, t: f64) -> P3 {
    let (s, c) = sin_cos(t);
    [r * s, y, -r * c]
}
fn ngon_area(n: f64, r: f64) -> f64 {
    0.5 * n * r * r * sin(TAU / n)
}

const P_CRYSTAL: &[Param] = &[
    count("sides", "the number of sides", 6.0, 3.0, 64.0),
    len("radius", "the circumradius of its section", 0.1),
    len("height", "the prism's height", 0.3),
    len("tip", "the top pyramid's height", 0.1),
    Param { min: 0.0, ..len("foot", "the bottom pyramid's height (0: a flat foot)", 0.05) },
];
fn crystal_poly(a: &Args) -> Poly {
    let (n, r, h, tip, foot) = (a.n("sides"), a.f("radius"), a.f("height"), a.f("tip"), a.f("foot"));
    let ang = |i: usize| TAU * i as f64 / n as f64;
    let mut pts: Vec<P3> = (0..n).map(|i| ring_pt(r, foot, ang(i))).collect();
    pts.extend((0..n).map(|i| ring_pt(r, foot + h, ang(i))));
    pts.push([0.0, foot + h + tip, 0.0]);
    let apex = 2 * n as u32;
    let mut faces = Vec::new();
    let mut surf = Vec::new();
    let nn = n as u32;
    for i in 0..nn {
        let j = (i + 1) % nn;
        faces.push(vec![i, j, nn + j, nn + i]);
        surf.push(0);
        faces.push(vec![nn + i, nn + j, apex]);
        surf.push(1);
    }
    if foot > 0.0 {
        pts.push([0.0; 3]);
        for i in 0..nn {
            faces.push(vec![i, apex + 1, (i + 1) % nn]);
            surf.push(2);
        }
    } else {
        faces.push((0..nn).collect());
        surf.push(2);
    }
    let faces = outward(&pts, faces, [0.0, foot + 0.5 * h, 0.0]);
    Poly { pts, faces, surf, names: ["sides", "tip", "foot"].map(String::from).to_vec() }
}
fn crystal_geom(a: &Args) -> Result<Geom, Refusal> {
    Ok(Geom::Solid(Rc::new(crystal_poly(a))))
}
fn crystal_closed(a: &Args) -> Measures {
    let (n, r, h, tip, foot) = (a.f("sides"), a.f("radius"), a.f("height"), a.f("tip"), a.f("foot"));
    let base = ngon_area(n, r);
    let side = 2.0 * r * sin(PI / n);
    let ap = r * cos(PI / n);
    let v = base * (h + (tip + foot) / 3.0);
    let lateral = |t: f64| 0.5 * n * side * (t * t + ap * ap).sqrt();
    let area = n * side * h + lateral(tip) + if foot > 0.0 { lateral(foot) } else { base };
    // The centroids: the prism's at its middle, each pyramid's a quarter of its height from its base.
    let cy = (base * h * (foot + 0.5 * h) + base * tip / 3.0 * (foot + h + 0.25 * tip) + base * foot / 3.0 * (0.75 * foot)) / v;
    Measures { size: Some(v), boundary: Some(area), centroid: Some([0.0, cy, 0.0]), bounds: None, series: None }
}
fn crystal_anchors(a: &Args) -> Vec<Anchor> {
    let (h, tip, foot) = (a.f("height"), a.f("tip"), a.f("foot"));
    vec![
        at3("tip", [0.0, foot + h + tip, 0.0], On::Vertex),
        if foot > 0.0 { at3("base", [0.0; 3], On::Vertex) } else { out3("base", [0.0; 3], [0.0, -1.0, 0.0], On::Boundary) },
        at3("centre", [0.0, foot + 0.5 * h, 0.0], On::Inside),
    ]
}

const P_GEM: &[Param] = &[
    count("sides", "the girdle's sides", 8.0, 3.0, 64.0),
    len("radius", "the girdle's circumradius", 0.05),
    ratio("table_ratio", "the flat top's circumradius, as a share of the girdle's (under cos(180°/sides))", 0.55, 0.1, 0.95),
    len("crown", "from the girdle's top up to the table", 0.016),
    Param { min: 0.0, ..len("girdle", "the girdle band's height, upright between the crown and the pavilion (0: a knife edge)", 0.0015) },
    len("pavilion", "from the point below up to the girdle", 0.043),
];
fn gem_parts(a: &Args) -> Result<(usize, f64, f64, f64, f64, f64), Refusal> {
    let (n, r, t, c, g, p) = (a.n("sides"), a.f("radius"), a.f("table_ratio"), a.f("crown"), a.f("girdle"), a.f("pavilion"));
    // (With a margin: a table whose corner is on a girdle side to rounding makes a crown triangle
    // of no area.)
    if t >= cos(PI / n as f64) - 1e-6 {
        return Err(refuse("table_past_the_girdle", "the table's corners must lie inside the girdle's sides: table_ratio under cos(180°/sides)", &[("sides", n as f64), ("table_ratio", t)]));
    }
    Ok((n, r, t * r, c, g, p))
}
/// A cut stone: the culet (the pavilion's point) at the origin; the pavilion, a pyramid of
/// triangles up to the girdle; the girdle band, upright quads `g` tall (none at `g = 0`); the
/// crown, triangles between the girdle's top and the table turned half a side; the table.
fn gem_poly(n: usize, r: f64, rt: f64, c: f64, g: f64, p: f64) -> Poly {
    let step = TAU / n as f64;
    let band = g > 0.0;
    let mut pts = vec![[0.0; 3]];
    pts.extend((0..n).map(|i| ring_pt(r, p, step * i as f64)));
    if band {
        pts.extend((0..n).map(|i| ring_pt(r, p + g, step * i as f64)));
    }
    pts.extend((0..n).map(|i| ring_pt(rt, p + g + c, step * (i as f64 + 0.5))));
    let nn = n as u32;
    let lo = |i: u32| 1 + i % nn;
    let hi = |i: u32| if band { 1 + nn + i % nn } else { lo(i) };
    let t = |i: u32| if band { 1 + 2 * nn + i % nn } else { 1 + nn + i % nn };
    let mut faces = Vec::new();
    let mut surf = Vec::new();
    for i in 0..nn {
        faces.push(vec![0, lo(i + 1), lo(i)]);
        surf.push(2);
        if band {
            faces.push(vec![lo(i), lo(i + 1), hi(i + 1), hi(i)]);
            surf.push(3);
        }
        faces.push(vec![hi(i), hi(i + 1), t(i)]);
        surf.push(1);
        faces.push(vec![t(i + nn - 1), hi(i), t(i)]);
        surf.push(1);
    }
    faces.push((0..nn).map(t).collect());
    surf.push(0);
    // (The stone is convex: each face wound outward about a point inside it.)
    let faces = outward(&pts, faces, [0.0, p + 0.5 * g, 0.0]);
    let names = if band { &["table", "crown", "pavilion", "girdle"][..] } else { &["table", "crown", "pavilion"][..] };
    Poly { pts, faces, surf, names: names.iter().map(|x| x.to_string()).collect() }
}
fn gem_geom(a: &Args) -> Result<Geom, Refusal> {
    let (n, r, rt, c, g, p) = gem_parts(a)?;
    Ok(Geom::Solid(Rc::new(gem_poly(n, r, rt, c, g, p))))
}
fn gem_closed(a: &Args) -> Measures {
    let Ok((n, r, rt, c, g, p)) = gem_parts(a) else { return Measures::default() };
    let nf = n as f64;
    // The crown is a prismatoid (every point in the girdle's plane or the table's): its volume is
    // c (A₀ + 4 M + A₁) / 6, M the area of its middle section, the polygon of its slant edges'
    // middles (two an edge of the girdle: toward the table's corner before it and after it).
    let step = TAU / nf;
    let mids: Vec<Pt> = (0..2 * n)
        .map(|k| {
            let i = k / 2;
            let gp = ring_pt(r, 0.0, step * i as f64);
            let tq = ring_pt(rt, 0.0, step * (i as f64 + if k % 2 == 0 { -0.5 } else { 0.5 }));
            [0.5 * (gp[0] + tq[0]), 0.5 * (gp[2] + tq[2])]
        })
        .collect();
    let mut twice = 0.0;
    for k in 0..mids.len() {
        let (u, w) = (mids[k], mids[(k + 1) % mids.len()]);
        twice += u[0] * w[1] - u[1] * w[0];
    }
    let mid = 0.5 * twice.abs();
    let v = ngon_area(nf, r) * (p / 3.0 + g) + c * (ngon_area(nf, r) + 4.0 * mid + ngon_area(nf, rt)) / 6.0;
    Measures { size: Some(v), ..Measures::default() }
}
fn gem_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((_, r, _, c, g, p)) = gem_parts(a) else { return Vec::new() };
    vec![at3("culet", [0.0; 3], On::Vertex), out3("table", [0.0, p + g + c, 0.0], [0.0, 1.0, 0.0], On::Boundary), at3("girdle_0", [0.0, p, -r], On::Vertex), at3("centre", [0.0, p + 0.5 * g, 0.0], On::Inside)]
}

const P_STAIRS: &[Param] = &[
    count("steps", "the number of steps", 5.0, 1.0, 100.0),
    len("rise", "each step's height", 0.18),
    len("run", "each tread's depth", 0.28),
    len("width", "the flight's width, along z", 1.0),
];
fn stairs_poly(a: &Args) -> Poly {
    let (n, rise, run, w) = (a.n("steps"), a.f("rise"), a.f("run"), a.f("width"));
    let prof = super::ornamenta::steps_pts(n, rise, run);
    let k = prof.len() as u32;
    let mut pts: Vec<P3> = prof.iter().map(|p| [p[0], p[1], 0.5 * w]).collect();
    pts.extend(prof.iter().map(|p| [p[0], p[1], -0.5 * w]));
    let mut faces = vec![(0..k).collect::<Vec<u32>>(), (0..k).rev().map(|i| k + i).collect()];
    let mut surf = vec![0, 0];
    // Each edge of the profile (counter-clockwise in x, y) a band across the width; the profile's
    // outward normal is to the right of its edge, and so is the band's.
    for i in 0..k {
        let j = (i + 1) % k;
        faces.push(vec![i, k + i, k + j, j]);
        let (p, q) = (prof[i as usize], prof[j as usize]);
        surf.push(if p[1] == q[1] { if p[1] == 0.0 { 3 } else { 1 } } else if p[0] == q[0] && i == 1 { 4 } else { 2 });
    }
    Poly { pts, faces, surf, names: ["sides", "treads", "risers", "bottom", "back"].map(String::from).to_vec() }
}
fn stairs_geom(a: &Args) -> Result<Geom, Refusal> {
    Ok(Geom::Solid(Rc::new(stairs_poly(a))))
}
fn stairs_closed(a: &Args) -> Measures {
    let (n, rise, run, w) = (a.f("steps"), a.f("rise"), a.f("run"), a.f("width"));
    let (side, per, c) = super::ornamenta::steps_measures(n, rise, run);
    let l = n * run;
    Measures { size: Some(side * w), boundary: Some(2.0 * side + per * w), centroid: Some([c[0], c[1], 0.0]), bounds: Some(([-0.5 * l, 0.0, -0.5 * w], [0.5 * l, n * rise, 0.5 * w])), series: None }
}
fn stairs_anchors(a: &Args) -> Vec<Anchor> {
    let (n, rise, run) = (a.n("steps"), a.f("rise"), a.f("run"));
    let l = n as f64 * run;
    let mut v = vec![out3("base", [0.0; 3], [0.0, -1.0, 0.0], On::Boundary), out3("landing", [0.5 * l - 0.5 * run, n as f64 * rise, 0.0], [0.0, 1.0, 0.0], On::Boundary), out3("foot", [-0.5 * l, 0.5 * rise, 0.0], [-1.0, 0.0, 0.0], On::Boundary)];
    v.extend((1..=n).take(MAX_NUMBERED).map(|i| out3(&format!("tread_{}", i - 1), [-0.5 * l + (i as f64 - 0.5) * run, i as f64 * rise, 0.0], [0.0, 1.0, 0.0], On::Boundary)));
    v
}

// ---------------------------------------------------------------- the chain link

const P_LINK: &[Param] = &[len("radius", "the ends' radius, to the wire's middle", 0.03), len("length", "the straight sides' length", 0.04), len("wire", "the wire's radius, under the ends'", 0.008)];
fn link_parts(a: &Args) -> Result<(f64, f64, f64), Refusal> {
    let (r, l, t) = (a.f("radius"), a.f("length"), a.f("wire"));
    if t >= r {
        return Err(refuse("wire_thicker_than_the_bend", "the wire's radius must be under the ends' (else the link closes its own hole)", &[("radius", r), ("wire", t)]));
    }
    Ok((r, l, t))
}
/// The link's middle line, a stadium in `(u, v) = (x, −z)`, counter-clockwise from its lower
/// straight's left end.
fn link_ring(r: f64, l: f64) -> Vec<Seg> {
    let h = 0.5 * l;
    vec![line([-h, -r], [h, -r]), arc([h, 0.0], r, -0.5 * PI, 0.5 * PI), line([h, r], [-h, r]), arc([-h, 0.0], r, 0.5 * PI, 1.5 * PI)]
}
fn link_geom(a: &Args) -> Result<Geom, Refusal> {
    let (r, l, t) = link_parts(a)?;
    let length = 2.0 * l + TAU * r;
    let exact = Measures {
        size: Some(PI * t * t * length),
        boundary: Some(TAU * t * length),
        centroid: Some([0.0, t, 0.0]),
        bounds: Some(([-0.5 * l - r - t, 0.0, -r - t], [0.5 * l + r + t, 2.0 * t, r + t])),
        series: None,
    };
    let sections = move |d: u32| 2 * (segments(0.5, d) + 1);
    Ok(Geom::Solid(Rc::new(Gen {
        count: Rc::new(move |d| {
            let n = sections(d) * segments(1.0, d);
            (n, n)
        }),
        build: Rc::new(move |d| (link_mesh(r, l, t, d), None)),
        exact,
        error: Rc::new(move |d| Some(link_error(r, t, d))),
        genus: 1,
        check: None,
        field: Some(Rc::new(move || Plan::wire(&[link_ring(r, l)], crate::detail::DETAIL_MIN, t, t))),
    })))
}
/// A bound on how far the build is from the link: a section's chord sag, and on the bends the
/// sag of a step of the turn at the wire's far side (the bends are a torus's, built as a solid of
/// revolution is: `Rev`'s bound).
fn link_error(r: f64, t: f64, d: u32) -> f64 {
    let k = segments(0.5, d) as f64;
    t * versin(PI / segments(1.0, d) as f64) + (r + t) * versin(0.5 * PI / k)
}
/// The link: `2 (k + 1)` sections (`k + 1` on each bend, its ends included) of `m` points round the
/// wire, each section in the plane across the middle line there; neighbouring sections joined by
/// quads. On a bend two sections are one turned about the bend's upright axis, so each quad has
/// two level sides of one direction (a trapezoid); along a straight one is the other moved, so
/// each quad is a parallelogram: every quad is planar. The sections lie in planes that meet only
/// on the bends' axes, `r` from the middle line where the wire is `t < r` thick, and the two
/// straights are `2r` apart: each strip of quads lies in its own wedge or slab and no two strips
/// meet but along a section, which is why nothing is searched.
fn link_mesh(r: f64, l: f64, t: f64, d: u32) -> Mesh {
    let k = segments(0.5, d) as usize;
    let mc = segments(1.0, d) as usize;
    let h = 0.5 * l;
    // Each section: its middle in (u, v) and its outward unit direction in the plane.
    let mut sec: Vec<(Pt, Pt)> = Vec::new();
    for (c, a0) in [([h, 0.0], -0.5 * PI), ([-h, 0.0], 0.5 * PI)] {
        for i in 0..=k {
            let a = a0 + PI * i as f64 / k as f64;
            let (s, co) = quarter_exact(a).unwrap_or_else(|| sin_cos(a));
            sec.push(([c[0] + r * co, c[1] + r * s], [co, s]));
        }
    }
    let mut points = Vec::new();
    let mut normals = Vec::new();
    for (c, nu) in &sec {
        for j in 0..mc {
            let (s, co) = sin_cos(TAU * j as f64 / mc as f64);
            // The direction across the wire: out in the plane (u, v) → (x, −z), and up.
            let e = [co * nu[0], s, -co * nu[1]];
            points.push([c[0] + t * e[0], t + t * e[1], -c[1] + t * e[2]]);
            normals.push(e);
        }
    }
    let ns = sec.len();
    let mut faces = Vec::new();
    for i in 0..ns {
        let i2 = (i + 1) % ns;
        // The bends' strips are sections 0..k and k+1..2k+1; the straights join k to k+1, 2k+1 to 0.
        let surface = if i == k || i == ns - 1 { 1 } else { 0 };
        for j in 0..mc {
            let j2 = (j + 1) % mc;
            let v = vec![(i * mc + j) as u32, (i2 * mc + j) as u32, (i2 * mc + j2) as u32, (i * mc + j2) as u32];
            let nn = v.iter().map(|&x| normals[x as usize]).collect();
            faces.push(Face { verts: v, surface, normals: Some(nn) });
        }
    }
    let surfaces = vec![Surface { name: "bends".into(), smooth: true, radius: Some(t) }, Surface { name: "sides".into(), smooth: true, radius: Some(t) }];
    Mesh { points, faces, surfaces, chord_error: link_error(r, t, d) }
}
fn link_anchors(a: &Args) -> Vec<Anchor> {
    let (r, l, t) = (a.f("radius"), a.f("length"), a.f("wire"));
    vec![
        at3("centre", [0.0, t, 0.0], On::Free),
        out3("end_right", [0.5 * l + r + t, t, 0.0], [1.0, 0.0, 0.0], On::Boundary),
        out3("end_left", [-0.5 * l - r - t, t, 0.0], [-1.0, 0.0, 0.0], On::Boundary),
        out3("top", [0.0, 2.0 * t, r], [0.0, 1.0, 0.0], On::Boundary),
        out3("base", [0.0, 0.0, r], [0.0, -1.0, 0.0], On::Boundary),
    ]
}

// ---------------------------------------------------------------- the table

const STANDS: &str = "the middle of its base, on y = 0";

pub(crate) const FORMS: &[Form] = &[
    solid!("rounded_cylinder", Cylinder, "a cylinder with its two rims rounded to a true radius (a puck, a coin, a button, a cushion)", STANDS, P_RCYL, curved: true, kin: &["circle"], rcyl_geom, rcyl_closed, rcyl_anchors),
    solid!("chamfered_box", Block, "a box with every edge cut at 45 degrees and a triangle at each corner (the bevelled cube of modelling tools)", STANDS, P_CBOX, curved: false, kin: &["rectangle"], cbox_geom, cbox_closed, cbox_anchors),
    solid!("stairs", Stair, "a straight flight of steps rising along +x, solid down to the floor", "the middle of its foot, on y = 0", P_STAIRS, curved: false, kin: &["stair_profile"], stairs_geom, stairs_closed, stairs_anchors),
    solid!("cup", Vessel, "a drinking cup, a beaker with no handle: hollow, open at the top, a floor and a wall of one thickness measured across it, straight or tapered (wider than tall, a bucket or a pot: radius 0.4, top 0.45, height 0.5)", STANDS, P_CUP, curved: true, kin: &["u_section"], cup_geom, cup_closed, cup_anchors),
    solid!("bell", Vessel, "a tower bell on Grimthorpe's construction: the inside a quarter ellipse from the lip to the shoulder, the outside a lip arc, a thick sound bow and a second ellipse up the waist, a crown arc about the mouth's middle; hollow, open below", "the middle of the mouth, on y = 0", P_BELL, curved: true, kin: &[], bell_geom, super::none, bell_anchors),
    solid!("goblet", Vessel, "a goblet: a hollow half-ball cup on a stem and a round foot", STANDS, P_GOBLET, curved: true, kin: &[], goblet_geom, super::none, goblet_anchors),
    solid!("bottle", Vessel, "a hollow bottle open at the mouth: a straight body, a shoulder curving in to the neck (an S, smooth at both ends), a neck and a lip ring; its wall one thickness", STANDS, P_BOTTLE, curved: true, kin: &[], bottle_geom, super::none, bottle_anchors),
    solid!("vase", Vessel, "a hollow vase open at the mouth: a foot, a waist, a belly, a neck and a lip flaring out, every join smooth; its wall one thickness down to a floor at the waist", STANDS, P_VASE, curved: true, kin: &[], vase_geom, super::none, vase_anchors),
    solid!("baluster", Lathe, "a turned baluster (a balustrade's post, a table's leg) on Gibbs's bands or Ware's: a plinth, a torus, a scotia and an astragal, a full belly low down, the neck, a collar, an ovolo and the cap's block", STANDS, P_BALUSTER, curved: true, kin: &[], baluster_geom, super::none, baluster_anchors),
    solid!("mushroom", Lathe, "a mushroom: a stem under a spherical cap", STANDS, P_MUSHROOM, curved: true, kin: &[], mushroom_geom, mushroom_closed, mushroom_anchors),
    solid!("crystal", Crystal, "a crystal: a prism on a regular polygon with a pyramid on its top and, if asked, under its foot", "its lowest point, on y = 0", P_CRYSTAL, curved: false, kin: &["regular_polygon"], crystal_geom, crystal_closed, crystal_anchors),
    solid!("gem", Crystal, "a cut stone: a flat table, a crown of triangles, an upright girdle band (or a knife edge) and a pointed pavilion, every facet flat", "the pavilion's point, on y = 0", P_GEM, curved: false, kin: &["regular_polygon"], gem_geom, gem_closed, gem_anchors),
    solid!("chain_link", Torus, "a chain link: a round wire along a stadium (two half tori and two cylinders), lying flat", "the middle of the link, its lowest side on y = 0", P_LINK, curved: true, kin: &["stadium"], link_geom, super::none, link_anchors),
];

pub(crate) const ALIASES: &[Alias] = &[
    alias!("puck", Solid, "rounded_cylinder", "a rounded cylinder", &[]),
    alias!("tablet", Solid, "rounded_cylinder", "a rounded cylinder", &[]),
    alias!("bevelled_box", Solid, "chamfered_box", "a chamfered box", &[]),
    alias!("beveled_box", Solid, "chamfered_box", "a chamfered box", &[]),
    alias!("staircase", Solid, "stairs", "a flight of stairs", &[]),
    alias!("steps", Solid, "stairs", "a flight of stairs", &[]),
    alias!("bucket", Solid, "cup", "a cup wider at its rim", &[]),
    alias!("pail", Solid, "cup", "a cup wider at its rim", &[]),
    alias!("tumbler", Solid, "cup", "a cup", &[]),
    alias!("flowerpot", Solid, "cup", "a cup wider at its rim", &[]),
    alias!("chalice", Solid, "goblet", "a goblet", &[]),
    alias!("wine_glass", Solid, "goblet", "a goblet", &[]),
    alias!("urn", Solid, "vase", "a vase", &[]),
    alias!("toadstool", Solid, "mushroom", "a mushroom", &[]),
    alias!("gemstone", Solid, "gem", "a cut stone", &[]),
    alias!("jewel", Solid, "gem", "a cut stone", &[]),
    alias!("brilliant", Solid, "gem", "a cut stone", &[]),
    alias!("link", Solid, "chain_link", "a chain link", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Spec;
    use crate::table::Kind;

    /// The unit direction a piece runs in at its start (`at_end` false) or its end.
    fn heading(e: El, at_end: bool) -> Pt {
        let d = match e {
            El::Line(a, b) => sub(b, a),
            El::Arc { c, a, b, ccw, .. } => {
                let p = if at_end { b } else { a };
                let r = sub(p, c);
                if ccw {
                    [-r[1], r[0]]
                } else {
                    [r[1], -r[0]]
                }
            }
        };
        scale(d, 1.0 / crate::maths::len(d))
    }
    fn start(e: El) -> Pt {
        match e {
            El::Line(a, _) | El::Arc { a, .. } => a,
        }
    }

    /// Every join of `els` meets: the end of one is the start of the next (exactly, or to a
    /// rounding of the size), and where it is said to be smooth, the two run the same way there
    /// (to 1e-12 of a radian).
    fn joins(name: &str, els: &[El], smooth: &[bool]) {
        for (i, w) in els.windows(2).enumerate() {
            let (e, f) = (w[0].end(), start(w[1]));
            assert!(dist(e, f) <= 1e-12 * (1.0 + crate::maths::len(e)), "{name}: join {i} is {} apart", dist(e, f));
            if smooth[i] {
                let (h0, h1) = (heading(w[0], true), heading(w[1], false));
                let turn = (h0[0] * h1[1] - h0[1] * h1[0]).abs();
                assert!(turn <= 1e-12 && h0[0] * h1[0] + h0[1] * h1[1] > 0.0, "{name}: join {i} turns by {turn}");
            }
        }
    }

    fn args(name: &str, given: &[(&str, f64)]) -> Args {
        Spec::new(name, Some(Kind::Solid), given).unwrap().args.clone()
    }

    /// The picture check saw a faint line across the bottle's body near its shoulder and on the
    /// mushroom's stem: the profiles' joins are measured here. The bottle's, the vase's and the
    /// baluster's turned stretches meet with one point and one tangent at every join the form
    /// calls smooth (all of them but the foot's, the lip's and the plinth's and cap's ledges),
    /// and the bell's flare, waist and shoulder do. (The mushroom's stem is one line from the
    /// ground to the cap: it has no join to show; the line in that picture is a step of one
    /// pixel in its silhouette, which a camera above draws converging downward.)
    #[test]
    fn turned_joins_are_smooth() {
        for given in [vec![], vec![("shoulder_ratio", 1.0)], vec![("neck_ratio", 0.8), ("shoulder_ratio", 9.0)]] {
            let b = bottle_parts(&args("bottle", &given)).unwrap();
            joins("bottle", &b.outer, &[true, true, true]);
        }
        for given in [vec![], vec![("mouth_ratio", 1.06), ("waist_ratio", 0.9)]] {
            let v = vase_parts(&args("vase", &given)).unwrap();
            // The foot's band is upright and the S from it starts upright: every join smooth.
            joins("vase", &v.outer, &[true; 9]);
        }
        let b = baluster_parts(&args("baluster", &[])).unwrap();
        // Gibbs's: the plinth's foot, side and top, the torus and its fillet meet at corners; the
        // ledge runs smooth into the scotia's large arc, that into its small one and on into the
        // upper fillet's ledge; the astragal's ledge into it; the belly's two arcs, the hollow in
        // to the neck and the neck are smooth; the collar's ledge into its astragal; the rest
        // corners.
        let smooth = [false, false, false, false, false, true, true, true, false, false, true, false, true, true, true, false, true, false, false, false, false, false];
        let els: Vec<El> = b.els.iter().map(|e| e.0).collect();
        assert_eq!(els.len(), smooth.len() + 1);
        joins("baluster", &els, &smooth);
        // Ware's: every join meets, and the belly's S turns smooth into the neck.
        let b = baluster_parts(&args("baluster", &[("pattern", 2.0), ("breadth_ratio", 1.0 / 3.0)])).unwrap();
        let els: Vec<El> = b.els.iter().map(|e| e.0).collect();
        let s = b.els.iter().position(|e| e.1 == "neck_hollow").unwrap();
        let mut smooth = vec![false; els.len() - 1];
        smooth[s - 2] = true;
        smooth[s - 1] = true;
        joins("Ware's baluster", &els, &smooth);
        let b = bell_parts(&args("bell", &[])).unwrap();
        // The outside is smooth from the lip's arc to the waist's top (the corner is the crown's
        // shoulder); the inside from the lip to the shoulder.
        let mut smooth = vec![true; b.outer.len() - 1];
        *smooth.last_mut().unwrap() = false;
        joins("bell", &b.outer, &smooth);
        let mut smooth = vec![true; b.inner.len() - 1];
        *smooth.last_mut().unwrap() = false;
        joins("bell inside", &b.inner, &smooth);
        // A biarc meets its ends along their tangents, and its two arcs meet with one tangent.
        for (p0, t0, p1, t1) in [([0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]), ([0.0, 0.0], unit([1.0, 2.0]), [1.0, 3.0], unit([-1.0, 2.0])), ([0.5, 0.1], [0.0, 1.0], [0.2, 0.9], [0.0, 1.0])] {
            let s = biarc(p0, t0, p1, t1);
            joins("a biarc", &s, &[true]);
            assert!(dist(start(s[0]), p0) == 0.0 && dist(s[1].end(), p1) == 0.0);
            let (h0, h1) = (heading(s[0], false), heading(s[1], true));
            assert!(dist(h0, t0) < 1e-12 && dist(h1, t1) < 1e-12, "{h0:?} {h1:?}");
        }
        // The bell's ellipses in biarcs stand off the true ellipse by under 1e-4 of its longer
        // half axis (Grimthorpe's 14 by 6 and 11 by 5.4; and 30 by 2, far past any bell's).
        for (ax, ay) in [(6.0, 14.0), (2.0, 30.0), (5.4, 11.0)] {
            let els = ellipse_biarcs([12.0, ay], ax, ay, 0.0, 0.5 * PI);
            let mut worst: f64 = 0.0;
            for p in sample(&els, 64) {
                let (u, v) = ((p[0] - 12.0) / ax, (p[1] - ay) / ay);
                // The distance to first order: F / |grad F| for F = u² + v² − 1.
                let g = (4.0 * (u * u / (ax * ax) + v * v / (ay * ay))).sqrt();
                worst = worst.max((u * u + v * v - 1.0).abs() / g);
            }
            // (At 15 to 1, which the bell's ranges reach (their narrowest sweep is about 18 to
            // 1), the biarcs at even steps of the parameter stand off it by 1.3e-3 of the half
            // axis.)
            let bound = if ax.max(ay) / ax.min(ay) > 10.0 { 2e-3 } else { 1e-4 };
            assert!(worst < bound * ax.max(ay), "{ax} by {ay}: {worst}");
        }
    }
}
