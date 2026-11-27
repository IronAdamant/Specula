//! Plane figures of stage 4: moulding profiles, an arched wall, a flight's side, a grate, a
//! truss, a banner, a leaf and two fractals of a bounded depth. Every one is lines and arcs
//! only, so its count, its build, its exact measures, its error at a detail and its distance
//! field all follow from its pieces (geom.rs, field.rs) as for the first table's figures.
//!
//! **Mouldings** stand in the frame of a profile against a wall: the back on `x = 0`, the bed on
//! `y = 0`, the face toward `+x`, so that an outline by name sweeps along a wall with its back to
//! it. The two cymas are an S of two equal arcs, point-symmetric about the S's middle: their
//! areas are a polygon's (the two arcs' segments cancel), and each arc turns through at most a
//! quarter, which keeps the S monotone in height and its region simple.

use super::supellex::El;
use super::{ap, none};
use crate::anchor::{at, out, Anchor, On, MAX_NUMBERED};
use crate::error::{refuse, Refusal};
use crate::geom::{arc, arc_ends, line, poly, ring, Geom, Seg};
use crate::maths::*;
use crate::spec::Args;
use crate::table::{count, deg, len, ratio, Alias, Form, Param, Set};
use crate::Measures;

const O: Pt = [0.0, 0.0];

/// The centroid of a figure as the moment of a whole less the moments of parts taken away.
fn centroid_less(whole: (f64, Pt), parts: &[(f64, Pt)]) -> [f64; 3] {
    let mut a = whole.0;
    let mut m = scale(whole.1, whole.0);
    for &(pa, pc) in parts {
        a -= pa;
        m = sub(m, scale(pc, pa));
    }
    [m[0] / a, m[1] / a, 0.0]
}

// ---------------------------------------------------------------- mouldings

// The mouldings are the research's constructions (R8-D1): Gibbs's *Rules for Drawing* (1732)
// for the cavetto, the ovolo, the torus, the scotia, the astragal and the two cymas, and Ware's
// *American Vignola* (1902) for what each word means. Each stands in the profile's frame (the
// back on x = 0, the bed on y = 0, the face toward +x).

/// A moulding's anchors: the back's foot, the back's middle, the back's top, and `front`, the
/// face's farthest point out.
fn mould_anchors(h: f64, front: Pt, front_on: On) -> Vec<Anchor> {
    vec![out("back_foot", O, [-1.0, -1.0], On::Vertex), out("back", [0.0, 0.5 * h], [-1.0, 0.0], On::Boundary), out("top_back", [0.0, h], [-1.0, 1.0], On::Vertex), out("front", front, if matches!(front_on, On::Vertex) { [1.0, 1.0] } else { [1.0, 0.0] }, front_on)]
}

/// The cavetto (Gibbs, p. 9: the cove that joins a fillet to the shaft, its radius six fifths of
/// the fillet's projection, tangent to the shaft): from a flat at its foot (the shaft's offset
/// from the back), an arc leaving upright and curving out to the full projection at the top,
/// its centre level with the foot, `(w² + h²) / 2w` out. Gibbs's six fifths are the default
/// height, `√1.4` of the width; a cove that turns past a quarter (wider than tall) is refused.
const P_CAVETTO: &[Param] = &[
    len("width", "the cove's projection, along x", 0.1),
    len("height", "along y (√1.4 of the width makes Gibbs's radius, six fifths of the width)", 0.118_321_595_661_992_32),
    len("fillet", "the flat at its foot, from the back to where the cove leaves upright", 0.01),
];
fn cavetto_parts(a: &Args) -> Result<(f64, f64, f64, f64), Refusal> {
    let (w, h, f) = (a.f("width"), a.f("height"), a.f("fillet"));
    if w > h {
        return Err(refuse("wider_than_tall", "a cove of at most a quarter turn (leaving upright at its foot) is no wider than it is tall", &[("width", w), ("height", h), ("fillet", f)]));
    }
    if h > 50.0 * w {
        return Err(refuse("too_tall_for_its_cove", "the cove may be at most fifty times as tall as it is wide: taller, its centre is so far off that the measures lose their digits", &[("width", w), ("height", h), ("fillet", f)]));
    }
    Ok((w, h, f, (w * w + h * h) / (2.0 * w)))
}
fn cavetto_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h, f, r) = cavetto_parts(a)?;
    let c = [f + r, 0.0];
    let a1 = atan2(h, w - r);
    Ok(ring(vec![line(O, [f, 0.0]), arc_ends(c, r, PI, a1 - PI, [f, 0.0], [f + w, h]), line([f + w, h], [0.0, h]), line([0.0, h], O)]))
}
fn cavetto_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((w, h, f, r)) = cavetto_parts(a) else { return Vec::new() };
    let mut v = mould_anchors(h, [f + w, h], On::Vertex);
    // The front is a sharp corner (the top meets the cove nearly level): out along the
    // bisector of its two sides' directions, reversed.
    let a1 = atan2(h, w - r);
    let back = [-sin(a1), cos(a1)];
    let bis = [-1.0 + back[0], back[1]];
    v[3] = out("front", [f + w, h], [-bis[0], -bis[1]], On::Vertex);
    // The cove's middle by its angle, its normal toward the centre's side (the air).
    let m = 0.5 * (PI + atan2(h, w - r));
    v.push(out("cove", polar([f + r, 0.0], r, m), [cos(m), sin(m)].map(|x| -x), On::Boundary));
    v
}

/// The ovolo (Gibbs, p. 9, the Tuscan capital's: less than a quarter round): from the back's
/// foot an arc out and up to the full projection, upright there, its centre on its upper line
/// where the chord's perpendicular bisector meets it: `(w² − h²) / 2w` out, radius
/// `(w² + h²) / 2w`. A quarter when as wide as tall; wider, it turns past a quarter: refused.
const P_OVOLO: &[Param] = &[len("width", "its projection, along x", 0.08), len("height", "along y (taller than wide: less than a quarter round, as Gibbs's)", 0.1)];
fn ovolo_parts(a: &Args) -> Result<(f64, f64, Pt, f64), Refusal> {
    let (w, h) = (a.f("width"), a.f("height"));
    if w > h {
        return Err(refuse("wider_than_tall", "an ovolo of at most a quarter round (its centre on its upper line) is no wider than it is tall", &[("width", w), ("height", h)]));
    }
    if h > 50.0 * w {
        return Err(refuse("too_tall_for_its_round", "the ovolo may be at most fifty times as tall as it is wide: taller, its centre is so far off that the measures lose their digits", &[("width", w), ("height", h)]));
    }
    Ok((w, h, [(w * w - h * h) / (2.0 * w), h], (w * w + h * h) / (2.0 * w)))
}
fn ovolo_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h, c, r) = ovolo_parts(a)?;
    let a0 = atan2(-h, -c[0]);
    Ok(ring(vec![arc_ends(c, r, a0, -a0, O, [w, h]), line([w, h], [0.0, h]), line([0.0, h], O)]))
}
fn ovolo_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((w, h, _, _)) = ovolo_parts(a) else { return Vec::new() };
    mould_anchors(h, [w, h], On::Vertex)
}

/// The torus (Gibbs, p. 20: "a half circle on its height"): a half round its height across,
/// on a block reaching out to it from the back.
const P_TORUS: &[Param] = &[len("width", "its projection: the block behind the half round and the half round's radius, half the height", 0.05), len("height", "along y: the half round's diameter", 0.05)];
fn torus_parts(a: &Args) -> Result<(f64, f64, f64), Refusal> {
    let (w, h) = (a.f("width"), a.f("height"));
    if w < 0.5 * h {
        return Err(refuse("narrower_than_its_round", "a torus projects at least its half round's radius, half its height (at exactly that it is a bead)", &[("width", w), ("height", h)]));
    }
    Ok((w, h, w - 0.5 * h))
}
fn torus_geom(a: &Args) -> Result<Geom, Refusal> {
    let (_, h, b) = torus_parts(a)?;
    let mut v = Vec::new();
    if b > 0.0 {
        v.push(line(O, [b, 0.0]));
    }
    v.push(arc_ends([b, 0.5 * h], 0.5 * h, -0.5 * PI, PI, [b, 0.0], [b, h]));
    if b > 0.0 {
        v.push(line([b, h], [0.0, h]));
    }
    v.push(line([0.0, h], O));
    Ok(ring(v))
}
fn torus_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((w, h, _)) = torus_parts(a) else { return Vec::new() };
    mould_anchors(h, [w, 0.5 * h], On::Boundary)
}

/// The scotia (Gibbs, p. 20, the Ionic base's, "which serves for every order"): between a
/// lower fillet and an upper one, a hollow of two arcs. The small one's radius is three
/// sevenths of the hollow's height `s`, its centre that far under the hollow's top; the large
/// one is about a point three sevenths of `s` out from the small centre and a seventh of `s` over
/// the hollow's top, of radius 8/7 `s`; they meet, tangent, where the line from the large centre
/// through the small one meets the small circle. The lower fillet's ledge and the upper one's are
/// as wide as a fillet is tall (the engine's own).
const P_SCOTIA: &[Param] = &[len("width", "the lower fillet's projection, along x", 0.06), len("height", "along y, both fillets and the hollow", 0.05), len("fillet", "each fillet's height", 0.005)];
struct Scotia {
    w: f64,
    h: f64,
    f: f64,
    xb: f64,
    xc: f64,
    s: f64,
}
fn scotia_parts(a: &Args) -> Result<Scotia, Refusal> {
    let (w, h, f) = (a.f("width"), a.f("height"), a.f("fillet"));
    let nums = [("width", w), ("height", h), ("fillet", f)];
    let s = h - 2.0 * f;
    if s <= 0.0 {
        return Err(refuse("fillets_past_the_height", "the two fillets must leave a hollow between them: under half the height each", &nums));
    }
    let xb = w - f;
    let xc = xb - 3.0 / 7.0 * s;
    if xb - 6.0 / 7.0 * s <= 0.0 {
        return Err(refuse("deeper_than_its_width", "the hollow reaches 6/7 of its own height in from the lower fillet's ledge, past the back: a wider width or a lower height", &nums));
    }
    Ok(Scotia { w, h, f, xb, xc, s })
}
fn scotia_geom(a: &Args) -> Result<Geom, Refusal> {
    let Scotia { w, h, f, xb, xc, s } = scotia_parts(a)?;
    let (r1, r2) = (3.0 / 7.0 * s, 8.0 / 7.0 * s);
    let (cs, ca) = ([xc, h - f - r1], [xb, f + 8.0 / 7.0 * s]);
    let e = add(cs, scale([-0.6, -0.8], r1));
    // The large arc from straight under its centre (−90°), clockwise to the line through the
    // centres (the direction (−0.6, −0.8)); the small one on, clockwise, to its top (90°).
    let te = atan2(-0.8, -0.6);
    let xu = xc + f;
    Ok(ring(vec![
        line(O, [w, 0.0]),
        line([w, 0.0], [w, f]),
        line([w, f], [xb, f]),
        arc_ends(ca, r2, -0.5 * PI, te + 0.5 * PI, [xb, f], e),
        arc_ends(cs, r1, te, 0.5 * PI - te - TAU, e, [xc, h - f]),
        line([xc, h - f], [xu, h - f]),
        line([xu, h - f], [xu, h]),
        line([xu, h], [0.0, h]),
        line([0.0, h], O),
    ]))
}
fn scotia_anchors(a: &Args) -> Vec<Anchor> {
    let Ok(sc) = scotia_parts(a) else { return Vec::new() };
    let mut v = mould_anchors(sc.h, [sc.w, 0.5 * sc.f], On::Boundary);
    v.push(out("hollow", [sc.xc - 3.0 / 7.0 * sc.s, sc.h - sc.f - 3.0 / 7.0 * sc.s], [1.0, 0.0], On::Boundary));
    v
}

/// The astragal (Gibbs, p. 9: under the capital, "of its height a third goes to the fillet; it
/// projects as much as it is high"): a fillet a third of the height, and on it a half round of
/// the other two thirds, its back where the fillet's face is.
const P_ASTRAGAL: &[Param] = &[len("width", "its projection (Gibbs: as much as it is high)", 0.03), len("height", "along y: the fillet a third, the half round two thirds", 0.03)];
fn astragal_parts(a: &Args) -> Result<(f64, f64, f64), Refusal> {
    let (w, h) = (a.f("width"), a.f("height"));
    if w <= h / 3.0 {
        return Err(refuse("narrower_than_its_bead", "an astragal projects more than its half round's radius, a third of its height", &[("width", w), ("height", h)]));
    }
    Ok((w, h, w - h / 3.0))
}
fn astragal_geom(a: &Args) -> Result<Geom, Refusal> {
    let (_, h, b) = astragal_parts(a)?;
    let r = h / 3.0;
    Ok(ring(vec![line(O, [b, 0.0]), line([b, 0.0], [b, r]), arc_ends([b, 2.0 * r], r, -0.5 * PI, PI, [b, r], [b, h]), line([b, h], [0.0, h]), line([0.0, h], O)]))
}
fn astragal_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((w, h, _)) = astragal_parts(a) else { return Vec::new() };
    mould_anchors(h, [w, 2.0 * h / 3.0], On::Boundary)
}

/// The fillet (a listel): a plain band, its projection by its height.
const P_FILLET: &[Param] = &[len("width", "its projection, along x", 0.02), len("height", "along y", 0.01)];
fn fillet_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h) = (a.f("width"), a.f("height"));
    Ok(ring(vec![line(O, [w, 0.0]), line([w, 0.0], [w, h]), line([w, h], [0.0, h]), line([0.0, h], O)]))
}
fn fillet_closed(a: &Args) -> Measures {
    let (w, h) = (a.f("width"), a.f("height"));
    Measures { centroid: Some([0.5 * w, 0.5 * h, 0.0]), ..ap(Some(w * h), Some(2.0 * (w + h))) }
}
fn fillet_anchors(a: &Args) -> Vec<Anchor> {
    let (w, h) = (a.f("width"), a.f("height"));
    mould_anchors(h, [w, 0.5 * h], On::Boundary)
}

/// The two cymas (Gibbs, pp. 19-20, Plate XXIV: "the diagonal of the square formed by the
/// member's height and projection, halved; from its middle and its ends intersecting arcs give
/// the two centres"; one rule, erect or reversed): an S of two equal arcs, point-symmetric
/// about the diagonal's middle, each turning `arc_angle`. Gibbs strikes them with the half
/// diagonal (the research's reading of his plate: each arc then turns 60 degrees, the default).
/// Ware's definitions (the cyma recta level at its ends, the reversa upright) are the turn
/// `2 atan(rise / run)` and `180 − 2 atan(rise / run)` of the S's own chord; at the defaults the two
/// agree (the recta's S rising at 30 degrees, the reversa's at 60). The S's area is its
/// chord's polygon (its two segments cancel).
const P_CYMA: &[Param] = &[
    len("width", "its projection from the wall, along x", 0.1),
    len("height", "along y (here the S rises at 30 degrees, so Gibbs's turn leaves it level at its ends, as Ware defines a cyma recta)", 0.061_961_524_227_066_32),
    len("fillet", "the flat at the S's foot and the face over its top", 0.01),
    deg("arc_angle", "how far each of its two arcs turns: 60 Gibbs's construction; 2 atan(rise / run) of the S level at both ends, Ware's definition", 60.0, 2.0, 178.0),
];
const P_CYMA_REV: &[Param] = &[
    len("width", "its projection from the wall, along x", 0.3),
    len("height", "along y (here the S rises at 60 degrees, so Gibbs's turn leaves it upright at its ends, as Ware defines a cyma reversa)", 0.530_333_209_967_908_3),
    len("fillet", "the flats at the S's ends", 0.04),
    deg("arc_angle", "how far each of its two arcs turns: 60 Gibbs's construction; 180 − 2 atan(rise / run) of the S upright at both ends, Ware's definition", 60.0, 2.0, 178.0),
];

/// A cyma's S from `p0` to `p1`, each arc turning `th`: the half chord `c` long at the angle
/// `phi`, each arc's radius `c / 2 sin(θ/2)`; `recta` bends the lower arc convex (to the left as
/// it rises), the reversa concave. Its headings at the ends and at the middle, `phi ∓ θ/2` and
/// `phi ± θ/2`, must lie between level and upright, or the S dips under its bed or leans back
/// over itself.
fn cyma_s(p0: Pt, p1: Pt, th: f64, recta: bool, nums: &[(&'static str, f64)]) -> Result<(Seg, Seg, f64), Refusal> {
    let m = scale(add(p0, p1), 0.5);
    let d = sub(m, p0);
    let (c, phi) = (crate::maths::len(d), atan2(d[1], d[0]));
    let (lo, hi) = (phi - 0.5 * th, phi + 0.5 * th);
    if lo < -1e-12 {
        return Err(refuse("dips_under_level", "the S would run below level (half its arcs' turn more than its rise's angle): a smaller arc_angle, or a taller height", nums));
    }
    if hi > 0.5 * PI + 1e-12 {
        return Err(refuse("leans_past_upright", "the S would lean back past upright (its rise's angle and half its arcs' turn over 90 degrees): a smaller arc_angle, or a lower height", nums));
    }
    let rho = c / (2.0 * sin(0.5 * th));
    // The lower arc leaves p0 heading `start`, its centre to its left (recta: turning left) or
    // right (reversa).
    let (start, turn) = if recta { (lo, 1.0) } else { (hi, -1.0) };
    let n = [-sin(start) * turn, cos(start) * turn];
    let c1 = add(p0, scale(n, rho));
    let a0 = atan2(p0[1] - c1[1], p0[0] - c1[0]);
    let c2 = sub(scale(m, 2.0), c1);
    let a2 = atan2(m[1] - c2[1], m[0] - c2[0]);
    Ok((arc_ends(c1, rho, a0, turn * th, p0, m), arc_ends(c2, rho, a2, -turn * th, m, p1), rho))
}

fn cyma_nums(a: &Args) -> [(&'static str, f64); 4] {
    [("width", a.f("width")), ("height", a.f("height")), ("fillet", a.f("fillet")), ("arc_angle", a.f("arc_angle"))]
}

/// The cyma recta: its S from `(f, 0)` to `(w, h − f)`, the lower arc convex, the upper
/// concave; a flat at its foot and the face over its top.
fn recta_parts(a: &Args) -> Result<(f64, f64, f64, Seg, Seg, f64), Refusal> {
    let (w, h, f) = (a.f("width"), a.f("height"), a.f("fillet"));
    let nums = cyma_nums(a);
    if f >= w || f >= h {
        return Err(refuse("fillet_past_the_profile", "the fillet must be under the width and the height", &nums));
    }
    let (s1, s2, rho) = cyma_s([f, 0.0], [w, h - f], rad(a.f("arc_angle")), true, &nums)?;
    Ok((w, h, f, s1, s2, rho))
}
fn recta_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h, f, s1, s2, _) = recta_parts(a)?;
    Ok(ring(vec![line(O, [f, 0.0]), s1, s2, line([w, h - f], [w, h]), line([w, h], [0.0, h]), line([0.0, h], O)]))
}
fn recta_closed(a: &Args) -> Measures {
    let Ok((w, h, f, _, _, rho)) = recta_parts(a) else { return Measures::default() };
    let th = rad(a.f("arc_angle"));
    ap(Some(w * h - 0.5 * (w - f) * (h - f)), Some(w + h + 2.0 * f + 2.0 * rho * th))
}
fn recta_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((w, h, f, _, _, _)) = recta_parts(a) else { return Vec::new() };
    let mut v = mould_anchors(h, [w, h - 0.5 * f], On::Boundary);
    v.push(at("s_middle", [0.5 * (f + w), 0.5 * (h - f)], On::Vertex));
    v
}

/// The cyma reversa: its S from `(f, f)` to `(w, h − f)`, the lower arc concave, the upper
/// convex; a flat and a step at its foot, the face over its top.
fn reversa_parts(a: &Args) -> Result<(f64, f64, f64, Seg, Seg, f64), Refusal> {
    let (w, h, f) = (a.f("width"), a.f("height"), a.f("fillet"));
    let nums = cyma_nums(a);
    if f >= w || 2.0 * f >= h {
        return Err(refuse("fillet_past_the_profile", "the fillet must be under the width and under half the height", &nums));
    }
    let (s1, s2, rho) = cyma_s([f, f], [w, h - f], rad(a.f("arc_angle")), false, &nums)?;
    Ok((w, h, f, s1, s2, rho))
}
fn reversa_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h, f, s1, s2, _) = reversa_parts(a)?;
    Ok(ring(vec![line(O, [f, 0.0]), line([f, 0.0], [f, f]), s1, s2, line([w, h - f], [w, h]), line([w, h], [0.0, h]), line([0.0, h], O)]))
}
fn reversa_closed(a: &Args) -> Measures {
    let Ok((w, h, f, _, _, rho)) = reversa_parts(a) else { return Measures::default() };
    let th = rad(a.f("arc_angle"));
    ap(Some(w * h - 0.5 * (w - f) * h), Some(w + h + 3.0 * f + 2.0 * rho * th))
}
fn reversa_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((w, h, f, _, _, _)) = reversa_parts(a) else { return Vec::new() };
    let mut v = mould_anchors(h, [w, h - 0.5 * f], On::Boundary);
    v.push(at("s_middle", [0.5 * (f + w), 0.5 * h], On::Vertex));
    v
}

// ---------------------------------------------------------------- a bead

const P_BEAD: &[Param] = &[len("radius", "the half disc's radius (the bead is twice that tall)", 0.02)];
/// A bead in the moulding frame: the back on `x = 0` from the bed `(0, 0)` up to `(0, 2r)`, and
/// the half circle about `(0, r)` bulging toward `+x`. (The semicircle the word named before
/// stood on its flat side, centred on `x = 0`: swept along a wall, half of it was inside the
/// wall: review 1 of stage 4, finding 9.)
fn bead_geom(a: &Args) -> Result<Geom, Refusal> {
    let r = a.f("radius");
    Ok(ring(vec![arc_ends([0.0, r], r, -0.5 * PI, PI, O, [0.0, 2.0 * r]), line([0.0, 2.0 * r], O)]))
}
fn bead_closed(a: &Args) -> Measures {
    let r = a.f("radius");
    Measures { centroid: Some([4.0 * r / (3.0 * PI), r, 0.0]), ..ap(Some(0.5 * PI * r * r), Some((PI + 2.0) * r)) }
}
fn bead_anchors(a: &Args) -> Vec<Anchor> {
    let r = a.f("radius");
    vec![out("back_foot", O, [-1.0, -1.0], On::Vertex), out("back", [0.0, r], [-1.0, 0.0], On::Boundary), out("top_back", [0.0, 2.0 * r], [-1.0, 1.0], On::Vertex), out("front", [r, r], [1.0, 0.0], On::Boundary)]
}

// ---------------------------------------------------------------- an arched wall

const P_PORTAL: &[Param] = &[len("width", "the wall's width", 2.0), len("height", "the wall's height", 3.0), len("opening", "the opening's width (the arch's span)", 1.0), len("spring", "the opening's legs, from the floor to where the arch springs", 1.6)];
fn portal_parts(a: &Args) -> Result<(f64, f64, f64, f64), Refusal> {
    let (big_w, big_h, w, h) = (a.f("width"), a.f("height"), a.f("opening"), a.f("spring"));
    if w >= big_w {
        return Err(refuse("opening_wider_than_the_wall", "the opening must be narrower than the wall", &[("width", big_w), ("opening", w)]));
    }
    if h + 0.5 * w >= big_h {
        return Err(refuse("opening_taller_than_the_wall", "the arch's crown (spring + half the opening) must be under the wall's height", &[("height", big_h), ("spring", h), ("opening", w)]));
    }
    Ok((big_w, big_h, w, h))
}
fn portal_geom(a: &Args) -> Result<Geom, Refusal> {
    let (bw, bh, w, h) = portal_parts(a)?;
    let (x, y) = (0.5 * bw, 0.5 * w);
    Ok(ring(vec![
        line([-x, 0.0], [-y, 0.0]),
        line([-y, 0.0], [-y, h]),
        arc([0.0, h], y, PI, 0.0),
        line([y, h], [y, 0.0]),
        line([y, 0.0], [x, 0.0]),
        line([x, 0.0], [x, bh]),
        line([x, bh], [-x, bh]),
        line([-x, bh], [-x, 0.0]),
    ]))
}
fn portal_closed(a: &Args) -> Measures {
    let Ok((bw, bh, w, h)) = portal_parts(a) else { return Measures::default() };
    let half = PI * w * w / 8.0;
    let c = centroid_less((bw * bh, [0.0, 0.5 * bh]), &[(w * h, [0.0, 0.5 * h]), (half, [0.0, h + 2.0 * w / (3.0 * PI)])]);
    Measures { centroid: Some(c), ..ap(Some(bw * bh - w * h - half), Some(2.0 * bw - w + 2.0 * bh + 2.0 * h + 0.5 * PI * w)) }
}
fn portal_anchors(a: &Args) -> Vec<Anchor> {
    let (bw, bh, w, h) = (a.f("width"), a.f("height"), a.f("opening"), a.f("spring"));
    let (x, y) = (0.5 * bw, 0.5 * w);
    vec![
        at("base", O, On::Free),
        out("crown", [0.0, h + y], [0.0, -1.0], On::Boundary),
        out("top", [0.0, bh], [0.0, 1.0], On::Boundary),
        out("foot_left", [-x, 0.0], [-1.0, -1.0], On::Vertex),
        out("foot_right", [x, 0.0], [1.0, -1.0], On::Vertex),
        at("jamb_left", [-y, 0.0], On::Vertex),
        at("jamb_right", [y, 0.0], On::Vertex),
        at("springing_left", [-y, h], On::Vertex),
        at("springing_right", [y, h], On::Vertex),
    ]
}

// ---------------------------------------------------------------- a flight's side

pub(crate) const P_STEPS: &[Param] = &[count("steps", "the number of steps", 5.0, 1.0, 100.0), len("rise", "each step's height", 0.18), len("run", "each tread's depth", 0.28)];
/// The side of a flight of `n` steps rising along +x, its middle at `x = 0`, standing on `y = 0`:
/// counter-clockwise from the front foot.
pub(crate) fn steps_pts(n: usize, rise: f64, run: f64) -> Vec<Pt> {
    let l = n as f64 * run;
    let x = |j: usize| -0.5 * l + j as f64 * run;
    let mut v = vec![[-0.5 * l, 0.0], [0.5 * l, 0.0], [0.5 * l, n as f64 * rise]];
    for i in (1..=n).rev() {
        v.push([x(i - 1), i as f64 * rise]);
        if i > 1 {
            v.push([x(i - 1), (i - 1) as f64 * rise]);
        }
    }
    v
}
/// A flight's side's area, perimeter and centroid.
pub(crate) fn steps_measures(n: f64, rise: f64, run: f64) -> (f64, f64, Pt) {
    let l = n * run;
    (run * rise * n * (n + 1.0) / 2.0, 2.0 * n * (run + rise), [-0.5 * l + run * (4.0 * n - 1.0) / 6.0, rise * (2.0 * n + 1.0) / 6.0])
}
fn steps_geom(a: &Args) -> Result<Geom, Refusal> {
    Ok(ring(poly(&steps_pts(a.n("steps"), a.f("rise"), a.f("run")))))
}
fn steps_closed(a: &Args) -> Measures {
    let (ar, p, c) = steps_measures(a.f("steps"), a.f("rise"), a.f("run"));
    Measures { centroid: Some([c[0], c[1], 0.0]), ..ap(Some(ar), Some(p)) }
}
fn steps_anchors(a: &Args) -> Vec<Anchor> {
    let (n, rise, run) = (a.n("steps"), a.f("rise"), a.f("run"));
    let l = n as f64 * run;
    let mut v = vec![out("front_foot", [-0.5 * l, 0.0], [-1.0, -1.0], On::Vertex), out("back_foot", [0.5 * l, 0.0], [1.0, -1.0], On::Vertex), out("top_back", [0.5 * l, n as f64 * rise], [1.0, 1.0], On::Vertex)];
    v.extend((1..=n).take(MAX_NUMBERED).map(|i| out(&format!("nosing_{}", i - 1), [-0.5 * l + (i - 1) as f64 * run, i as f64 * rise], [-1.0, 1.0], On::Vertex)));
    v
}

// ---------------------------------------------------------------- a grate and a truss

const P_GRATE: &[Param] = &[len("width", "along x", 1.0), len("height", "along y", 1.0), count("columns", "the holes across", 4.0, 1.0, 8.0), count("rows", "the holes up", 4.0, 1.0, 8.0), len("bar", "each bar's width, the border's too", 0.05)];
/// A grate's width, height, columns, rows, bar, and its holes' width and height.
type GrateParts = (f64, f64, usize, usize, f64, f64, f64);
fn grate_parts(a: &Args) -> Result<GrateParts, Refusal> {
    let (w, h, c, r, b) = (a.f("width"), a.f("height"), a.n("columns"), a.n("rows"), a.f("bar"));
    let hw = (w - (c as f64 + 1.0) * b) / c as f64;
    let hh = (h - (r as f64 + 1.0) * b) / r as f64;
    if hw <= 0.0 || hh <= 0.0 {
        return Err(refuse("bars_fill_the_grate", "the bars leave no hole: (count + 1) bars must be narrower than the side", &[("width", w), ("height", h), ("columns", c as f64), ("rows", r as f64), ("bar", b)]));
    }
    Ok((w, h, c, r, b, hw, hh))
}
fn grate_geom(a: &Args) -> Result<Geom, Refusal> {
    let (w, h, c, r, b, hw, hh) = grate_parts(a)?;
    let xs: Vec<f64> = (0..c).flat_map(|i| {
        let x0 = -0.5 * w + b + i as f64 * (hw + b);
        [x0, x0 + hw]
    }).collect();
    let ys: Vec<f64> = (0..r).flat_map(|j| {
        let y0 = -0.5 * h + b + j as f64 * (hh + b);
        [y0, y0 + hh]
    }).collect();
    let mut rings = vec![poly(&bordered([-0.5 * w, -0.5 * h], [0.5 * w, 0.5 * h], (&xs, &xs), (&ys, &ys)))];
    for j in 0..r {
        for i in 0..c {
            let (x0, y0) = (xs[2 * i], ys[2 * j]);
            rings.push(poly(&[[x0, y0], [x0, y0 + hh], [x0 + hw, y0 + hh], [x0 + hw, y0]]));
        }
    }
    Ok(Geom::Rings(rings))
}
/// A rectangle from `lo` to `hi`, counter-clockwise from `lo`, with points on its sides level
/// with its holes' corners: at `xs.0` along the bottom and `xs.1` along the top (each rising),
/// at `ys.0` up the left side and `ys.1` up the right. Its shape and measures are the
/// rectangle's; the points are there for the caps a raise cuts: a cap's triangles have only the
/// outline's points for corners, so between a long side with no point on it and a row of holes'
/// corners a bar `b` from it, a triangle across a gap `g` between two holes reaches the far
/// corner of the side, `L` away, and is about `b g / 2L` across: under the mesh's floor for a
/// one-column grate 65 m tall with bars of 2.5 mm (review 1 of stage 4, finding 7). With a point
/// level with every corner the strip is cut into rectangles a bar wide.
fn bordered(lo: Pt, hi: Pt, xs: (&[f64], &[f64]), ys: (&[f64], &[f64])) -> Vec<Pt> {
    let inside = |v: f64, a: f64, b: f64| v > a && v < b;
    let mut v = vec![lo];
    v.extend(xs.0.iter().filter(|&&x| inside(x, lo[0], hi[0])).map(|&x| [x, lo[1]]));
    v.push([hi[0], lo[1]]);
    v.extend(ys.1.iter().filter(|&&y| inside(y, lo[1], hi[1])).map(|&y| [hi[0], y]));
    v.push(hi);
    v.extend(xs.1.iter().rev().filter(|&&x| inside(x, lo[0], hi[0])).map(|&x| [x, hi[1]]));
    v.push([lo[0], hi[1]]);
    v.extend(ys.0.iter().rev().filter(|&&y| inside(y, lo[1], hi[1])).map(|&y| [lo[0], y]));
    v
}
fn grate_closed(a: &Args) -> Measures {
    let Ok((w, h, c, r, _, hw, hh)) = grate_parts(a) else { return Measures::default() };
    let n = (c * r) as f64;
    Measures { centroid: Some([0.0; 3]), ..ap(Some(w * h - n * hw * hh), Some(2.0 * (w + h) + 2.0 * n * (hw + hh))) }
}
fn corners_anchors(w: f64, y0: f64, y1: f64) -> Vec<Anchor> {
    vec![
        out("corner_0", [-0.5 * w, y0], [-1.0, -1.0], On::Vertex),
        out("corner_1", [0.5 * w, y0], [1.0, -1.0], On::Vertex),
        out("corner_2", [0.5 * w, y1], [1.0, 1.0], On::Vertex),
        out("corner_3", [-0.5 * w, y1], [-1.0, 1.0], On::Vertex),
        out("bottom", [0.0, y0], [0.0, -1.0], On::Boundary),
        out("top", [0.0, y1], [0.0, 1.0], On::Boundary),
        out("left", [-0.5 * w, 0.5 * (y0 + y1)], [-1.0, 0.0], On::Boundary),
        out("right", [0.5 * w, 0.5 * (y0 + y1)], [1.0, 0.0], On::Boundary),
    ]
}
fn grate_anchors(a: &Args) -> Vec<Anchor> {
    let (w, h) = (a.f("width"), a.f("height"));
    let mut v = corners_anchors(w, -0.5 * h, 0.5 * h);
    v.push(at("centre", O, On::Free));
    v
}

const P_TRUSS: &[Param] = &[len("length", "along x", 4.0), len("height", "along y", 0.6), count("bays", "the diagonals' V's along it", 4.0, 1.0, 100.0), len("bar", "each chord's, post's and diagonal's width", 0.05)];
/// A line `ν · X = c` with its side `ν · X ≥ c`.
type Half = (Pt, f64);
/// The half-plane on `toward`'s side of the line through `p` and `q`, moved toward it by `d`.
fn half(p: Pt, q: Pt, toward: Pt, d: f64) -> Half {
    let e = sub(q, p);
    let l = crate::maths::len(e);
    let mut nu = [-e[1] / l, e[0] / l];
    if nu[0] * (toward[0] - p[0]) + nu[1] * (toward[1] - p[1]) < 0.0 {
        nu = [-nu[0], -nu[1]];
    }
    (nu, nu[0] * p[0] + nu[1] * p[1] + d)
}
fn meet(a: Half, b: Half) -> Pt {
    let det = a.0[0] * b.0[1] - a.0[1] * b.0[0];
    [(a.1 * b.0[1] - b.1 * a.0[1]) / det, (a.0[0] * b.1 - b.0[0] * a.1) / det]
}
/// The truss's holes, each counter-clockwise: the triangle of three half-planes, or the hole's
/// index where the bars leave none.
fn truss_holes(l: f64, h: f64, n: usize, b: f64) -> Result<Vec<[Pt; 3]>, usize> {
    let (x0, x1, y0, y1) = (-0.5 * l + b, 0.5 * l - b, b, h - b);
    let z = |j: usize| [x0 + (x1 - x0) * j as f64 / (2 * n) as f64, if j.is_multiple_of(2) { y0 } else { y1 }];
    let mut out = Vec::new();
    // A hole is the triangle `t` of the inner band, shrunk by the half-planes `hs`.
    let mut take = |t: [Pt; 3], hs: [Half; 3]| -> Result<(), usize> {
        // (The sides are given as p q, q r, r p: the corners p, q, r where those meet.)
        let tri = [meet(hs[2], hs[0]), meet(hs[0], hs[1]), meet(hs[1], hs[2])];
        let area2 = |p: [Pt; 3]| (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        let (s, s0) = (area2(tri), area2(t));
        // A hole is there when its three lines bound a triangle whose middle is on the inner
        // side of every one. (Its turning alone is not enough: bars so wide that the diagonals'
        // lines meet past the chord turn the triangle over twice, below the chord.)
        let mid = scale(add(add(tri[0], tri[1]), tri[2]), 1.0 / 3.0);
        let within = hs.iter().all(|(nu, c)| nu[0] * mid[0] + nu[1] * mid[1] > *c);
        if !(s.is_finite() && s * s0 > 0.0 && within) {
            return Err(out.len());
        }
        out.push(if s > 0.0 { tri } else { [tri[0], tri[2], tri[1]] });
        Ok(())
    };
    // The left end: the post, the top chord and the first diagonal.
    let (p, q, c) = (z(0), z(1), [x0, y1]);
    let mid = |t: [Pt; 3]| scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
    let t = [p, q, c];
    take(t, [half(p, q, mid(t), 0.5 * b), half(q, c, mid(t), 0.0), half(c, p, mid(t), 0.0)])?;
    for j in 1..2 * n {
        let (p, q, r) = (z(j - 1), z(j), z(j + 1));
        let t = [p, q, r];
        take(t, [half(p, q, mid(t), 0.5 * b), half(q, r, mid(t), 0.5 * b), half(r, p, mid(t), 0.0)])?;
    }
    let (p, q, c) = (z(2 * n - 1), z(2 * n), [x1, y1]);
    let t = [p, q, c];
    take(t, [half(p, q, mid(t), 0.5 * b), half(q, c, mid(t), 0.0), half(c, p, mid(t), 0.0)])?;
    Ok(out)
}
fn truss_parts(a: &Args) -> Result<(f64, f64, Vec<[Pt; 3]>), Refusal> {
    let (l, h, n, b) = (a.f("length"), a.f("height"), a.n("bays"), a.f("bar"));
    let nums = [("length", l), ("height", h), ("bays", n as f64), ("bar", b)];
    if 2.0 * b >= l.min(h) {
        return Err(refuse("bars_fill_the_truss", "two bars must be narrower than the length and the height", &nums));
    }
    match truss_holes(l, h, n, b) {
        Ok(v) => Ok((l, h, v)),
        Err(i) => {
            let mut nums = nums.to_vec();
            nums.push(("hole", i as f64));
            Err(refuse("bars_fill_a_bay", "the diagonals, each a bar wide, leave no hole in a bay: fewer bays, a thinner bar or a taller truss", &nums))
        }
    }
}
fn truss_geom(a: &Args) -> Result<Geom, Refusal> {
    let (l, h, holes) = truss_parts(a)?;
    // The border's points level with the holes' corners that lie on the chords' and the end
    // posts' inner lines (see `bordered`).
    let b = a.f("bar");
    let (x0, x1, y0, y1) = (-0.5 * l + b, 0.5 * l - b, b, h - b);
    let on = |v: f64, at: f64| (v - at).abs() <= 1e-9 * l.max(h);
    let pick = |f: &dyn Fn(Pt) -> Option<f64>| -> Vec<f64> {
        let mut v: Vec<f64> = holes.iter().flatten().filter_map(|&p| f(p)).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|p, q| (*p - *q).abs() <= 1e-9 * l.max(h));
        v
    };
    let bottom = pick(&|p| on(p[1], y0).then_some(p[0]));
    let top = pick(&|p| on(p[1], y1).then_some(p[0]));
    let left = pick(&|p| on(p[0], x0).then_some(p[1]));
    let right = pick(&|p| on(p[0], x1).then_some(p[1]));
    let mut rings = vec![poly(&bordered([-0.5 * l, 0.0], [0.5 * l, h], (&bottom, &top), (&left, &right)))];
    rings.extend(holes.iter().map(|t| poly(&[t[0], t[2], t[1]])));
    Ok(Geom::Rings(rings))
}
fn truss_anchors(a: &Args) -> Vec<Anchor> {
    let (l, h, n, b) = (a.f("length"), a.f("height"), a.n("bays"), a.f("bar"));
    let mut v = corners_anchors(l, 0.0, h);
    let (x0, x1) = (-0.5 * l + b, 0.5 * l - b);
    v.extend((0..=2 * n).take(MAX_NUMBERED).map(|j| at(&format!("node_{j}"), [x0 + (x1 - x0) * j as f64 / (2 * n) as f64, if j % 2 == 0 { b } else { h - b }], On::Inside)));
    v
}

// ---------------------------------------------------------------- a banner and a leaf

const P_BANNER: &[Param] = &[len("length", "from the hoist to the fly's tips, along x", 1.0), len("height", "along y", 0.6), len("notch", "the V cut into the fly, under the length", 0.25)];
fn banner_parts(a: &Args) -> Result<(f64, f64, f64), Refusal> {
    let (l, h, d) = (a.f("length"), a.f("height"), a.f("notch"));
    if d >= l {
        return Err(refuse("notch_past_the_hoist", "the notch must be shorter than the banner", &[("length", l), ("notch", d)]));
    }
    Ok((l, h, d))
}
fn banner_geom(a: &Args) -> Result<Geom, Refusal> {
    let (l, h, d) = banner_parts(a)?;
    Ok(ring(poly(&[[0.0, -0.5 * h], [l, -0.5 * h], [l - d, 0.0], [l, 0.5 * h], [0.0, 0.5 * h]])))
}
fn banner_closed(a: &Args) -> Measures {
    let Ok((l, h, d)) = banner_parts(a) else { return Measures::default() };
    let c = centroid_less((l * h, [0.5 * l, 0.0]), &[(0.5 * d * h, [l - d / 3.0, 0.0])]);
    Measures { centroid: Some(c), ..ap(Some(l * h - 0.5 * d * h), Some(2.0 * l + h + 2.0 * (d * d + 0.25 * h * h).sqrt())) }
}
fn banner_anchors(a: &Args) -> Vec<Anchor> {
    let (l, h, d) = (a.f("length"), a.f("height"), a.f("notch"));
    // A tail's tip: out along the bisector of its two sides (the top or foot, and the cut).
    let s = (d * d + 0.25 * h * h).sqrt();
    let tip = [1.0 + d / s, 0.5 * h / s];
    vec![
        out("hoist", O, [-1.0, 0.0], On::Boundary),
        out("hoist_top", [0.0, 0.5 * h], [-1.0, 1.0], On::Vertex),
        out("hoist_foot", [0.0, -0.5 * h], [-1.0, -1.0], On::Vertex),
        out("tail_top", [l, 0.5 * h], tip, On::Vertex),
        out("tail_foot", [l, -0.5 * h], [tip[0], -tip[1]], On::Vertex),
        at("notch", [l - d, 0.0], On::Vertex),
    ]
}

const P_LEAF: &[Param] = &[
    len("length", "the blade's length, from where the stalk meets it to the tip", 0.1),
    ratio("width_ratio", "the blade's width at its widest, as a share of its length", 0.5, 0.1, 0.9),
    ratio("widest_ratio", "how far up the blade it is widest, as a share of its length", 0.38, 0.15, 0.6),
    len("stalk", "the stalk's length (its width is a twentieth of the blade's)", 0.02),
];
/// A leaf, its right side from the stalk's foot up: the stalk (a twentieth of the blade's width
/// across); the blade's base, an arc from the stalk out to the widest point, upright there
/// (rounded where the widest point is high, a heart's lobe where it is low); then a convex arc
/// and a concave one of one radius into the tip, which it reaches at a fixed share of the angle
/// its straight line from the widest point makes (so the tip is drawn out to a point, as a beech's
/// or a birch's is: acuminate). Mirrored about the midrib.
struct Leaf {
    st: f64,
    sw: f64,
    l: f64,
    w: f64,
    yw: f64,
    side: Vec<El>,
    /// How high the stalk's side runs straight, to the round into the blade.
    yf: f64,
}
/// The tip's half-angle as a share of the angle of the straight line from the widest point to
/// the tip.
const LEAF_TIP: f64 = 0.4;
/// The angle, in degrees, at which the round from the stalk crosses the blade's base (or half
/// the base's own angle off upright, where that is less: see `leaf_parts`).
const LEAF_ROUND_CROSS: f64 = 25.0;
/// How many times the round's radius is halved to fit on the stalk before the leaf is made with
/// no round.
const LEAF_ROUND_HALVINGS: usize = 10;
/// The round's least arc, as a share of the leaf's height (stalk and blade): a thousand times the
/// library's edge floor.
const LEAF_ROUND_LEAST: f64 = 1e3 * crate::outline::EDGE_FLOOR;
fn leaf_parts(a: &Args) -> Result<Leaf, Refusal> {
    let (l, st) = (a.f("length"), a.f("stalk"));
    let w = 0.5 * a.f("width_ratio") * l;
    let sw = 0.1 * w;
    let yw = a.f("widest_ratio") * l;
    let nums = [("length", l), ("width_ratio", a.f("width_ratio")), ("widest_ratio", a.f("widest_ratio")), ("stalk", st)];
    // The base: about (w − ρ, y₀ + yw), through the stalk's top (sw/2, y₀).
    let y0 = st;
    let k = w - 0.5 * sw;
    let ra = (k * k + yw * yw) / (2.0 * k);
    let base = El::Arc { c: [w - ra, y0 + yw], r: ra, a: [0.5 * sw, y0], b: [w, y0 + yw], ccw: true };
    // The upper part: from (w, yw) heading up to the tip (0, l) heading in at α off upright,
    // two arcs of one radius ρ: 2(1 − cos α) ρ² − 2 (D sin α − w (1 + cos α)) ρ − (w² + D²) = 0.
    let d = l - yw;
    let al = LEAF_TIP * atan2(w, d);
    let (sa, ca) = sin_cos(al);
    let kk = d * sa - w * (1.0 + ca);
    let q = 2.0 * (1.0 - ca);
    let rho = (kk + (kk * kk + q * (w * w + d * d)).sqrt()) / q;
    let c1 = [w - rho, y0 + yw];
    let c2 = [rho * ca, y0 + l + rho * sa];
    let m = scale(add(c1, c2), 0.5);
    if m[0] <= 0.0 || !(rho.is_finite()) {
        return Err(refuse("too_narrow_for_its_tip", "the blade's curve into the tip would cross the midrib: a wider blade or a lower widest point", &nums));
    }
    // Where the blade meets the stalk: a concave round from the stalk's side into the base's
    // arc (review 2's picture check: "a blunt cusp where the stalk joins"). Its circle stands on
    // the stalk's side, `rf` out from it (tangent to the side), and crosses the base's circle at
    // an angle, not tangent: tangent there too, the two arcs would make an inflection whose
    // chords at a coarse detail lie along one line (a triangle of 2.5e-12 m2 in an extrusion's
    // cap at detail 24, under the modeller's floor).
    //
    // Such a round turns by the base's own angle off upright at the stalk's top less its
    // crossing (review 3 of stage 4, finding 1: at a fixed crossing of 25 degrees, a narrow blade
    // widest high up, a willow's or a lanceolate leaf's, had no round and was refused). So:
    // - where the base leaves the stalk at LEAF_ROUND_CROSS or less off upright, there is no
    //   round: the base meets the stalk as it is, a turn no sharper than the round's own crossing;
    // - otherwise the round crosses at LEAF_ROUND_CROSS, or at half the base's angle where that
    //   is less, so that it turns by at least half that angle (never a sliver of an arc);
    // - its radius is an eighth of the blade's half width, halved while its foot on the stalk
    //   falls below the stalk's upper half or above the blade's base; where ten halvings do not
    //   fit it (a stalk far shorter than the blade is wide), there is no round either, nor where
    //   its arc would be shorter than LEAF_ROUND_LEAST of the leaf's height (a blade far smaller
    //   than its stalk: its chords would fall under the library's edge floor, and refuse a leaf
    //   that builds without it).
    // So no leaf is refused for its round.
    let cb = [w - ra, y0 + yw];
    let upper = [El::Arc { c: c1, r: rho, a: [w, y0 + yw], b: m, ccw: true }, El::Arc { c: c2, r: rho, a: m, b: [0.0, y0 + l], ccw: false }];
    let unrounded = |base: El| Leaf { st, yf: y0, sw, l, w, yw, side: [base, upper[0], upper[1]].to_vec() };
    // The base's way at the stalk's top, off upright: its tangent there is (yw, ra − k).
    let base_off_upright = atan2(yw, ra - k);
    let cross = LEAF_ROUND_CROSS * PI / 180.0;
    if base_off_upright <= cross {
        return Ok(unrounded(base));
    }
    let cc = cos(cross.min(0.5 * base_off_upright));
    let apart = |rf: f64| (ra * ra + rf * rf + 2.0 * ra * rf * cc).sqrt();
    let foot_of = |rf: f64| {
        let dx = 0.5 * sw + rf - cb[0];
        let d = apart(rf);
        let q = d * d - dx * dx;
        (q > 0.0).then(|| cb[1] - q.sqrt())
    };
    let fits = |y: &f64| *y >= 0.5 * st && *y < y0;
    let mut rf = w / 8.0;
    let mut yf = foot_of(rf);
    for _ in 0..LEAF_ROUND_HALVINGS {
        if yf.as_ref().is_some_and(fits) {
            break;
        }
        rf *= 0.5;
        yf = foot_of(rf);
    }
    let turn = base_off_upright - cross.min(0.5 * base_off_upright);
    let Some(yf) = yf.filter(|y| fits(y) && rf * turn >= LEAF_ROUND_LEAST * (st + l)) else {
        return Ok(unrounded(base));
    };
    let cf = [0.5 * sw + rf, yf];
    // The two circles' crossings, `along` from the round's centre toward the base's and `off`
    // to either side; the round takes the first it meets turning clockwise from the stalk (the
    // greater angle about its centre).
    let d = apart(rf);
    let u = scale(sub(cb, cf), 1.0 / d);
    // (`(rf² − ra² + d²) / 2d` with `d² = ra² + rf² + 2 ra rf cos`, written without `ra²`, which
    // is far the larger where the blade is long and the stalk short.)
    let along = rf * (rf + ra * cc) / d;
    let off = (rf * rf - along * along).max(0.0).sqrt();
    let foot = add(cf, scale(u, along));
    let ends = [add(foot, [-u[1] * off, u[0] * off]), add(foot, [u[1] * off, -u[0] * off])];
    let ang = |p: Pt| atan2(p[1] - cf[1], p[0] - cf[0]);
    let touch = if ang(ends[0]) >= ang(ends[1]) { ends[0] } else { ends[1] };
    let round = El::Arc { c: cf, r: rf, a: [0.5 * sw, yf], b: touch, ccw: false };
    let base = match base {
        El::Arc { c, r, b, ccw, .. } => El::Arc { c, r, a: touch, b, ccw },
        e => e,
    };
    let side = vec![round, base, El::Arc { c: c1, r: rho, a: [w, y0 + yw], b: m, ccw: true }, El::Arc { c: c2, r: rho, a: m, b: [0.0, y0 + l], ccw: false }];
    Ok(Leaf { st, yf, sw, l, w, yw, side })
}
fn leaf_geom(a: &Args) -> Result<Geom, Refusal> {
    let f = leaf_parts(a)?;
    let mirror = |p: Pt| [-p[0], p[1]];
    let flip = |e: El| match e {
        El::Line(a, b) => El::Line(mirror(b), mirror(a)),
        El::Arc { c, r, a, b, ccw } => El::Arc { c: mirror(c), r, a: mirror(b), b: mirror(a), ccw },
    };
    let h = 0.5 * f.sw;
    let mut segs = vec![line([-h, 0.0], [h, 0.0]), line([h, 0.0], [h, f.yf])];
    segs.extend(f.side.iter().map(|e| e.seg()));
    segs.extend(f.side.iter().rev().map(|&e| flip(e).seg()));
    segs.push(line([-h, f.yf], [-h, 0.0]));
    Ok(ring(segs))
}
fn leaf_anchors(a: &Args) -> Vec<Anchor> {
    let Ok(f) = leaf_parts(a) else { return Vec::new() };
    let y = f.st + f.yw;
    vec![
        out("base", O, [0.0, -1.0], On::Boundary),
        at("blade_base", [0.0, f.st], On::Inside),
        out("tip", [0.0, f.st + f.l], [0.0, 1.0], On::Vertex),
        out("right", [f.w, y], [1.0, 0.0], On::Vertex),
        out("left", [-f.w, y], [-1.0, 0.0], On::Vertex),
        at("centre", [0.0, y], On::Inside),
    ]
}

// ---------------------------------------------------------------- fractals

const P_KOCH: &[Param] = &[len("side", "the first triangle's side", 1.0), count("depth", "how many times each side is replaced by four", 3.0, 0.0, 5.0)];
fn koch_pts(s: f64, k: usize) -> Vec<Pt> {
    let r = s / 3f64.sqrt();
    let mut pts: Vec<Pt> = (0..3).map(|i| polar(O, r, 0.5 * PI + TAU * i as f64 / 3.0)).collect();
    for _ in 0..k {
        let n = pts.len();
        let mut next = Vec::with_capacity(4 * n);
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let d = scale(sub(b, a), 1.0 / 3.0);
            let p1 = add(a, d);
            // (The ring is counter-clockwise, so outward is to the right: the tooth turns −60°.)
            next.extend([a, p1, add(p1, rotate(d, -PI / 3.0)), add(a, scale(d, 2.0))]);
        }
        pts = next;
    }
    pts
}
fn koch_geom(a: &Args) -> Result<Geom, Refusal> {
    Ok(ring(poly(&koch_pts(a.f("side"), a.n("depth")))))
}
fn koch_closed(a: &Args) -> Measures {
    let (s, k) = (a.f("side"), a.n("depth"));
    let (mut f49, mut f43) = (1.0, 1.0);
    for _ in 0..k {
        f49 *= 4.0 / 9.0;
        f43 *= 4.0 / 3.0;
    }
    Measures { centroid: Some([0.0; 3]), ..ap(Some(3f64.sqrt() / 4.0 * s * s * (1.6 - 0.6 * f49)), Some(3.0 * s * f43)) }
}
fn koch_anchors(a: &Args) -> Vec<Anchor> {
    let r = a.f("side") / 3f64.sqrt();
    let mut v: Vec<Anchor> = (0..3)
        .map(|i| {
            let t = 0.5 * PI + TAU * i as f64 / 3.0;
            out(&format!("tip_{i}"), polar(O, r, t), [cos(t), sin(t)], On::Vertex)
        })
        .collect();
    v.push(at("centre", O, On::Inside));
    v
}

const P_CARPET: &[Param] = &[len("size", "the square's side", 1.0), count("depth", "how many times each square's middle ninth is taken out", 2.0, 1.0, 3.0)];
fn carpet_holes(x0: f64, y0: f64, s: f64, k: usize, out: &mut Vec<Vec<Seg>>) {
    let t = s / 3.0;
    out.push(poly(&[[x0 + t, y0 + t], [x0 + t, y0 + 2.0 * t], [x0 + 2.0 * t, y0 + 2.0 * t], [x0 + 2.0 * t, y0 + t]]));
    if k > 1 {
        for j in 0..3 {
            for i in 0..3 {
                if i != 1 || j != 1 {
                    carpet_holes(x0 + i as f64 * t, y0 + j as f64 * t, t, k - 1, out);
                }
            }
        }
    }
}
fn carpet_geom(a: &Args) -> Result<Geom, Refusal> {
    let (s, k) = (a.f("size"), a.n("depth"));
    let h = 0.5 * s;
    let mut rings = vec![poly(&[[-h, -h], [h, -h], [h, h], [-h, h]])];
    carpet_holes(-h, -h, s, k, &mut rings);
    Ok(Geom::Rings(rings))
}
fn carpet_closed(a: &Args) -> Measures {
    let (s, k) = (a.f("size"), a.n("depth"));
    let (mut f89, mut f83) = (1.0, 1.0);
    for _ in 0..k {
        f89 *= 8.0 / 9.0;
        f83 *= 8.0 / 3.0;
    }
    Measures { centroid: Some([0.0; 3]), ..ap(Some(s * s * f89), Some(4.0 * s + 0.8 * s * (f83 - 1.0))) }
}
fn carpet_anchors(a: &Args) -> Vec<Anchor> {
    let s = a.f("size");
    let mut v = corners_anchors(s, -0.5 * s, 0.5 * s);
    v.push(at("centre", O, On::Free));
    v
}

// ---------------------------------------------------------------- the table

const SLAB: &[&str] = &["slab"];

pub(crate) const FORMS: &[Form] = &[
    plane!("cavetto", Moulding, "a cove moulding (Gibbs's): a flat at its foot, then an arc leaving upright and curving out to the full projection at its top, its centre level with the foot (back on x = 0, bed on y = 0)", "the back's foot", P_CAVETTO, curved: true, kin: SLAB, cavetto_geom, none, cavetto_anchors),
    plane!("ovolo", Moulding, "a quarter-round moulding (Gibbs's, less than a quarter when taller than wide): an arc from the back's foot out to the full projection at its top, its centre on its upper line", "the back's foot", P_OVOLO, curved: true, kin: SLAB, ovolo_geom, none, ovolo_anchors),
    plane!("torus_moulding", Moulding, "a torus (Gibbs's): a half round its height across, on a block from the back (a bead when the block is nothing)", "the back's foot", P_TORUS, curved: true, kin: SLAB, torus_geom, none, torus_anchors),
    plane!("scotia", Moulding, "a scotia (Gibbs's two-centre hollow of a column's base) between a lower fillet and a narrower upper one", "the back's foot", P_SCOTIA, curved: true, kin: SLAB, scotia_geom, none, scotia_anchors),
    plane!("astragal", Moulding, "an astragal (Gibbs's): a fillet a third of its height and on it a half round of the other two thirds, projecting as much as it is high", "the back's foot", P_ASTRAGAL, curved: true, kin: SLAB, astragal_geom, none, astragal_anchors),
    plane!("fillet", Moulding, "a fillet (a listel): a plain flat band between mouldings", "the back's foot", P_FILLET, curved: false, kin: SLAB, fillet_geom, fillet_closed, fillet_anchors),
    plane!("cyma_recta", Moulding, "an ogee moulding (Gibbs's construction): an S of two equal arcs, convex below and concave above, each turning arc_angle; level at its ends at the defaults (Ware's definition)", "the back's foot", P_CYMA, curved: true, kin: SLAB, recta_geom, recta_closed, recta_anchors),
    plane!("cyma_reversa", Moulding, "a reverse ogee moulding (Gibbs's construction): an S of two equal arcs, concave below and convex above, each turning arc_angle; upright at its ends at the defaults (Ware's definition)", "the back's foot", P_CYMA_REV, curved: true, kin: SLAB, reversa_geom, reversa_closed, reversa_anchors),
    plane!("bead", Moulding, "a bead moulding's profile: a half disc whose flat side is the back (back on x = 0, bed on y = 0, bulging toward +x); raised as a slab as long as the run, or swept along a wall, it is the moulding", "the back's foot", P_BEAD, curved: true, kin: SLAB, bead_geom, bead_closed, bead_anchors),
    plane!("arch_portal", Arch, "a wall with a round-arched opening from its floor (a doorway or a gate's wall)", "the middle of the opening's floor", P_PORTAL, curved: true, kin: SLAB, portal_geom, portal_closed, portal_anchors),
    plane!("stair_profile", Stair, "the side of a flight of steps rising along +x, down to the floor", "the middle of its foot", P_STEPS, curved: false, kin: &["stairs", "slab"], steps_geom, steps_closed, steps_anchors),
    plane!("grate", Frame, "a panel with a grid of rectangular holes (a grille, a vent, a window's bars)", "the centre", P_GRATE, curved: false, kin: SLAB, grate_geom, grate_closed, grate_anchors),
    plane!("truss", Frame, "a Warren truss panel: chords, end posts and diagonals of one width, with triangular holes", "the middle of its bottom edge", P_TRUSS, curved: false, kin: SLAB, truss_geom, none, truss_anchors),
    plane!("banner", Symbol, "a swallowtail banner: a rectangle with a V cut into its fly end", "the middle of the hoist edge", P_BANNER, curved: false, kin: SLAB, banner_geom, banner_closed, banner_anchors),
    plane!("leaf", Leaf, "a leaf on its stalk: a blade rounded at its base and drawn out to a point at its tip, widest where asked (arcs only)", "the stalk's foot", P_LEAF, curved: true, kin: SLAB, leaf_geom, none, leaf_anchors),
    plane!("koch_snowflake", Fractal, "the Koch snowflake to a depth: each side of a triangle replaced by four, again and again", "the centre", P_KOCH, curved: false, kin: SLAB, koch_geom, koch_closed, koch_anchors),
    plane!("sierpinski_carpet", Fractal, "the Sierpinski carpet to a depth: a square with its middle ninth taken out, and each of the eight left the same", "the centre", P_CARPET, curved: false, kin: SLAB, carpet_geom, carpet_closed, carpet_anchors),
];

pub(crate) const ALIASES: &[Alias] = &[
    alias!("cove", Plane, "cavetto", "a cove moulding", &[]),
    alias!("cove_moulding", Plane, "cavetto", "a cove moulding", &[]),
    alias!("ogee_moulding", Plane, "cyma_recta", "an ogee moulding", &[]),
    alias!("crown_moulding", Plane, "cyma_recta", "a crown moulding's S", &[]),
    alias!("reverse_ogee", Plane, "cyma_reversa", "a reverse ogee moulding", &[]),
    alias!("quarter_round", Plane, "sector", "a quarter-round moulding (a quarter disc)", &[Set::Fixed("angle", 90.0)]),
    alias!("listel", Plane, "fillet", "a fillet (a plain band)", &[]),
    alias!("reed", Plane, "bead", "a reed (a small half round, Ware's word for a bead)", &[]),
    alias!("half_round", Plane, "bead", "a half-round moulding", &[]),
    alias!("doorway", Plane, "arch_portal", "a wall with an arched doorway", &[]),
    alias!("archway", Plane, "arch_portal", "a wall with an arched opening", &[]),
    alias!("stair_side", Plane, "stair_profile", "a flight's side", &[]),
    alias!("grille", Plane, "grate", "a grate", &[]),
    alias!("grid_panel", Plane, "grate", "a grate", &[]),
    alias!("warren_truss", Plane, "truss", "a Warren truss panel", &[]),
    alias!("girder", Plane, "truss", "a truss panel", &[]),
    alias!("swallowtail", Plane, "banner", "a swallowtail banner", &[]),
    alias!("pennon", Plane, "banner", "a swallowtail banner", &[]),
    alias!("petal", Plane, "leaf", "a petal (a leaf's outline)", &[]),
    alias!("snowflake", Plane, "koch_snowflake", "the Koch snowflake", &[]),
    alias!("menger_carpet", Plane, "sierpinski_carpet", "the Sierpinski carpet", &[]),
];
