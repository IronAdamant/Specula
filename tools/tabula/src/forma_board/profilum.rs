//! The face's profile board (FORM_MEND 3.4, the lead's ruling of 2026-12-17 on how the forms are
//! built): curves cut from the surface itself, the profile's own points found on them by rule, and
//! from them the measures a face is described by, for ours and for each reference alike.
//!
//! Every curve is cut from the triangles. The midline's outline is the outline, seen from the side,
//! of what lies within 2 mm of the midplane: five exact sections (at -2, -1, 0, 1 and 2 mm), each
//! filled by its winding on a 0.2 mm grid, united, and traced round from the top of the head
//! forward, down the face, under the chin and down the throat to the range's foot. At each height
//! it is the frontmost depth within the slab; under the chin, the lowest. The side curves (the
//! frontmost depth at every millimetre of height within 2 mm of 10, 20 and 30 mm to each side) and
//! the sections across are exact cuts. A figure stands in the board's convention (+Y up, facing
//! +Z, the head's midline at x = 0, metres).

use specula_corpus::Sex;

use super::delineatio::{Canvas, SS};
use super::littera;
use super::pictura::{Row, Tile};
use super::sectio::Figure;

type P2 = [f64; 2];
type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { scale(a, 1.0 / l) } else { [0.0, 0.0, 0.0] }
}

/// Half the thickness of the slab about a curve's plane, metres: "within 2 mm".
pub const SLAB: f64 = 0.002;
/// The grid the midline's slab is filled on, metres.
const CELL: f64 = 0.0002;
/// The midline's outline is resampled every `STEP` metres along it.
pub const STEP: f64 = 0.00025;
/// The side curves' distances from the midplane, metres.
pub const SIDES: [f64; 3] = [0.010, 0.020, 0.030];
/// The side curves are read at every millimetre of height.
const H_STEP: f64 = 0.001;
/// The head, unless a range is told: the top 16 per cent of stature.
pub const HEAD_FROM: f64 = 0.84;
/// A point on a flat stretch (within this, metres) is the stretch's middle.
const FLAT: f64 = 0.000_05;
/// The mouth's level is the frontmost of the cuts within this (metres) above and below stomion.
const MOUTH_BAND: f64 = 0.002;
/// The stations across the nose's ridge, as fractions of the way from the nasion to the tip.
pub const STATIONS: [f64; 5] = [0.1, 0.3, 0.5, 0.7, 0.9];
/// The depths below the ridge its half-breadth is read at, millimetres.
pub const DEPTHS: [f64; 3] = [2.0, 4.0, 8.0];

/// The points of the profile, top to bottom, with a short name and a long one.
pub const POINTS: [(&str, &str); 11] = [
    ("G", "glabella"),
    ("N", "nasion (sellion)"),
    ("PRN", "the nose's tip"),
    ("SN", "subnasale"),
    ("LS", "the upper lip's front"),
    ("STO", "stomion"),
    ("LI", "the lower lip's front"),
    ("SI", "the groove above the chin"),
    ("PG", "pogonion"),
    ("ME", "menton"),
    ("C", "the throat (cervical point)"),
];
const G: usize = 0;
const N: usize = 1;
const PRN: usize = 2;
const SN: usize = 3;
const LS: usize = 4;
const STO: usize = 5;
const LI: usize = 6;
const SI: usize = 7;
const PG: usize = 8;
const ME: usize = 9;
const C: usize = 10;

/// How each point is found, one line each, in the order found.
pub const RULES: [&str; 14] = [
    "the outline: the side view's outline of what lies within 2 mm of the midplane (five exact sections at -2, -1, 0, 1, 2 mm filled by winding on a 0.2 mm grid and united), traced from the top of the head forward and down to the range's foot; resampled every 0.25 mm; a slit closed where the outline comes back within 3 mm of itself after 15 mm or more along it (the lips' slit and the mouth behind it), by a chord at the slit's narrowest place within 10 mm of its mouth; then smoothed over +-0.5 mm. 'Forward' is +z, the figure's facing.",
    "a point on a flat stretch (its depth or height within 0.05 mm) is the stretch's middle.",
    "PRN the nose's tip: the most forward point of the whole outline, taken as the tip only if it stands 5 mm or more before the nasion, the outline falls back 5 mm or more within 25 mm (along it) below it, and the chin's underside (when found) starts 40 mm or more below it.",
    "G glabella: of the points above the tip, the one that stands furthest before the deepest point between it and the tip.",
    "N nasion (sellion): the deepest (least forward) point between the glabella and the tip; the hollow must be 0.5 mm or more.",
    "the underside of the chin: the first stretch of 12 mm or more, 25 mm or more below the tip, along which the outline runs back within 45 deg of level (chords 2 mm each way).",
    "LS, LI, PG: the forward points between the tip and the underside's end (depth maxima that stand 0.5 mm or more before the hollows on both sides): exactly three, in order the upper lip's front, the lower lip's front and pogonion; or exactly two with a closed slit (the mouth) between them: the two lips' fronts, then the groove the lip's junction with the chin (the greatest concave turn, chords 2 mm, 15 deg or more, between the lower lip's front and the underside's start) and pogonion the point standing furthest (1 mm or more) before the line from the groove to the underside's start; with no such turn, pogonion against the line from the lower lip's front and the groove the point furthest (0.5 mm or more) behind the line from the lower lip's front to pogonion; any other count names none of them.",
    "SN subnasale: the point of greatest concave turn (chords 2 mm each way) between the tip and the upper lip's front (or the first forward point below the tip, or the underside's start); 15 deg or more.",
    "STO stomion: the deepest point between the two lips' fronts. SI the groove above the chin: the deepest point between the lower lip's front and pogonion (with three forward points).",
    "C the throat: the deepest point after pogonion (or the underside's start), if the neck then comes forward again by 1 mm or more; else the point of greatest concave turn (chords 5 mm each way) after the underside's start, 15 deg or more.",
    "ME menton: the chin's first low point after pogonion (or the underside's start): the least height reached before the outline rises 0.5 mm above it, short of the throat; where it falls all the way to the throat, the chin's bottom: the point standing furthest outside the chord from pogonion to the throat, 1 mm or more.",
    "the columella's direction (for the angle under the nose): the line fitted through the outline from 2 to 6 mm (along it) from subnasale toward the tip.",
    "sections across: the nose's ridge cut square to the line nasion-tip at 0.1, 0.3, 0.5, 0.7 and 0.9 of the way; the mouth, the lips and the chin cut level through each lip's front and pogonion, and the mouth at stomion as the frontmost of the level cuts 0, 1 and 2 mm above and below it (a cut at its own height reads the inside wherever the lips part); the nose's base cut level 3 mm above subnasale, its breadth between the grooves beside the wings (the greatest concave turn, chords 1.5 mm, 6 to 30 mm out each side, 10 deg or more). Each is the frontmost surface across x.",
    "the angle at which the halves meet on the midplane: each side's slope at the midline from a quadratic fitted through the section from 0 to 4 mm out, 180 + atan(left slope) + atan(right slope): 180 a smooth surface, less a roof with a crease down the middle, more a groove.",
];

/// A piece of a plane section: its ends in the plane's `(u, v)`, and the outward normal of the
/// triangle it came from, in `(u, v)`.
#[derive(Clone, Copy, Debug)]
struct Seg {
    a: P2,
    b: P2,
    n: P2,
}

/// The triangles near the head, wound outward (a figure wound inward as a whole is turned).
pub(super) struct Head {
    tris: Vec<[V3; 3]>,
}

pub(super) fn head(fig: &Figure, y0: f64, y1: f64) -> Head {
    let p = &fig.positions;
    let volume: f64 = fig.tris.iter().map(|t| dot(p[t[0] as usize], cross(p[t[1] as usize], p[t[2] as usize]))).sum();
    let margin = 0.01;
    let tris = fig
        .tris
        .iter()
        .filter_map(|t| {
            let mut v = t.map(|i| p[i as usize]);
            let lo = v.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
            let hi = v.iter().map(|q| q[1]).fold(f64::MIN, f64::max);
            if hi < y0 - margin || lo > y1 + margin {
                return None;
            }
            if volume < 0.0 {
                v.swap(1, 2);
            }
            Some(v)
        })
        .collect();
    Head { tris }
}

/// Where the plane through `origin` with normal `normal` meets the triangles: a segment for each
/// triangle it crosses, in the plane's axes `u` and `v`. Each edge's crossing is computed from its
/// two ends in one order (by place), so two triangles that share an edge give the same point.
fn section(h: &Head, origin: V3, normal: V3, u: V3, v: V3) -> Vec<Seg> {
    let mut out = Vec::new();
    for t in &h.tris {
        let d = t.map(|q| dot(sub(q, origin), normal));
        let above = d.map(|x| x >= 0.0);
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut ends = [[0.0f64; 2]; 2];
        let mut k = 0;
        for (a, b) in [(0usize, 1usize), (1, 2), (2, 0)] {
            if above[a] != above[b] && k < 2 {
                let (i, j) = if t[a] <= t[b] { (a, b) } else { (b, a) };
                let s = d[i] / (d[i] - d[j]);
                let r = sub(add(t[i], scale(sub(t[j], t[i]), s)), origin);
                ends[k] = [dot(r, u), dot(r, v)];
                k += 1;
            }
        }
        if k == 2 {
            let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            out.push(Seg { a: ends[0], b: ends[1], n: [dot(n, u), dot(n, v)] });
        }
    }
    out
}

/// The midline's outline, `(z, y)` metres, from the top of the head forward and down to the range's
/// foot, and how many rows of the five sections did not close (a mesh with a hole there).
struct Outline {
    pts: Vec<P2>,
    leaks: usize,
    /// The slits closed: each one's middle `(z, y)` and width, metres.
    closed: Vec<(P2, f64)>,
}

fn outline(h: &Head, y0: f64, y1: f64) -> Option<Outline> {
    let (zmin, zmax) = h.tris.iter().flat_map(|t| t.iter().map(|q| q[2])).fold((f64::MAX, f64::MIN), |(a, b), z| (a.min(z), b.max(z)));
    if zmax <= zmin || y1 <= y0 {
        return None;
    }
    let zlo = zmin - 2.0 * CELL;
    let nz = ((zmax - zlo) / CELL).ceil() as usize + 3;
    let ny = ((y1 - y0) / CELL).round().max(2.0) as usize;
    let mut mask = vec![false; ny * nz];
    let mut leaks = 0;
    for k in -2..=2 {
        let c = f64::from(k) * SLAB * 0.5;
        let segs = section(h, [c, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        let mut rows: Vec<Vec<(f64, i32)>> = vec![Vec::new(); ny];
        for s in &segs {
            let (ya, yb) = (s.a[1], s.b[1]);
            if ya == yb {
                continue;
            }
            let (lo, hi) = (ya.min(yb), ya.max(yb));
            let first = ((y1 - hi) / CELL - 0.5).floor().max(0.0) as usize;
            let last = (((y1 - lo) / CELL - 0.5).ceil().max(0.0) as usize).min(ny - 1);
            for (r, row) in rows.iter_mut().enumerate().take(last + 1).skip(first) {
                let y = y1 - (r as f64 + 0.5) * CELL;
                if (ya > y) == (yb > y) {
                    continue;
                }
                let z = s.a[0] + (y - ya) / (yb - ya) * (s.b[0] - s.a[0]);
                // Going toward +z, a surface whose outward normal points +z is left behind.
                row.push((z, if s.n[0] > 0.0 { -1 } else { 1 }));
            }
        }
        for (r, row) in rows.iter_mut().enumerate() {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut w = 0;
            let mut prev = f64::NEG_INFINITY;
            for &(z, sign) in row.iter() {
                if w > 0 {
                    let i0 = ((prev - zlo) / CELL - 0.5).ceil().max(0.0) as usize;
                    let i1 = ((z - zlo) / CELL - 0.5).floor();
                    if i1 >= 0.0 {
                        for i in i0..=(i1 as usize).min(nz - 1) {
                            mask[r * nz + i] = true;
                        }
                    }
                }
                w += sign;
                prev = z;
            }
            if w != 0 {
                leaks += 1;
            }
        }
    }
    // Moore tracing, clockwise on the picture (row down, column toward +z), from the top row's
    // frontmost cell: forward, down the face, under the chin, down the throat to the foot.
    let filled = |r: isize, i: isize| r >= 0 && i >= 0 && (r as usize) < ny && (i as usize) < nz && mask[r as usize * nz + i as usize];
    let r0 = (0..ny).find(|&r| mask[r * nz..(r + 1) * nz].iter().any(|&b| b))?;
    let r_bot = (0..ny).rev().find(|&r| mask[r * nz..(r + 1) * nz].iter().any(|&b| b))?;
    let i0 = (0..nz).rev().find(|&i| mask[r0 * nz + i])?;
    const D: [(isize, isize); 8] = [(0, -1), (-1, -1), (-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1)];
    let start = (r0 as isize, i0 as isize);
    let mut p = start;
    let mut back = 2usize;
    let mut cells = vec![p];
    let limit = ny * nz;
    while (p.0 as usize) < r_bot && cells.len() < limit {
        let Some((q, d)) = (1..=8).map(|k| (back + k) % 8).map(|d| ((p.0 + D[d].0, p.1 + D[d].1), d)).find(|&(q, _)| filled(q.0, q.1)) else {
            break;
        };
        let b = (p.0 + D[(d + 7) % 8].0, p.1 + D[(d + 7) % 8].1);
        back = D.iter().position(|&x| x == (b.0 - q.0, b.1 - q.1)).unwrap_or(0);
        p = q;
        cells.push(p);
        if p == start {
            // The connected component ended above `r_bot` and looped back round the skull: keep
            // only the front profile down to the component's lowest row.
            if let Some(rmax) = cells.iter().map(|c| c.0).max() {
                if let Some(foot) = cells.iter().position(|c| c.0 == rmax) {
                    cells.truncate(foot + 1);
                }
            }
            break;
        }
    }
    let raw: Vec<P2> = cells.iter().map(|&(r, i)| [zlo + (i as f64 + 0.5) * CELL, y1 - (r as f64 + 0.5) * CELL]).collect();
    let (mut pts, closed) = close_slits(&resample(&raw, STEP));
    for _ in 0..2 {
        pts = smooth(&pts, 2);
    }
    Some(Outline { pts, leaks, closed })
}

/// A slit is closed where the outline comes back within this of itself (metres)...
const SLIT_GAP: f64 = 0.003;
/// ... after this much of it (metres): a mouth's slit, or a pocket behind it.
const SLIT_LEN: f64 = 0.015;
/// The narrowest place of a slit is looked for this far (metres) inward from where it first
/// narrows to [`SLIT_GAP`].
const SLIT_LOOK: f64 = 0.010;

/// The outline with each slit closed: where it comes back within [`SLIT_GAP`] of itself after
/// [`SLIT_LEN`] or more along it (the lips' slit and the mouth behind it, which the slab's outline
/// otherwise follows in), the part between is left out and the two sides are joined by a straight
/// chord at the slit's narrowest place within [`SLIT_LOOK`] of its mouth. Returns each closing's
/// middle and width (metres).
fn close_slits(p: &[P2]) -> (Vec<P2>, Vec<(P2, f64)>) {
    let n = p.len();
    let (min_len, look) = ((SLIT_LEN / STEP).round() as usize, (SLIT_LOOK / STEP).round() as usize);
    // Never collapse a closed loop spanning nearly the whole outline: at least 30 mm of outline
    // (the minimum valid profile length in `find`) must remain outside any closed slit.
    let min_keep = along(30.0);
    let d = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut out = Vec::with_capacity(n);
    let mut closed = Vec::new();
    let mut i = 0;
    while i < n {
        let max_j = i.saturating_add(n.saturating_sub(1 + min_keep)).min(n - 1);
        let Some(j) = (i + min_len..=max_j).rev().find(|&j| d(p[i], p[j]) <= SLIT_GAP) else {
            out.push(p[i]);
            i += 1;
            continue;
        };
        // The narrowest place: from the mouth inward on both sides; a place further in is taken
        // only where it is narrower by half a cell or more, so a slit of even width is closed at
        // its mouth.
        let (mut bi, mut bj) = (i, j);
        for a in i..=(i + look).min(j) {
            for b in j.saturating_sub(look).max(a + min_len)..=j {
                if d(p[a], p[b]) < d(p[bi], p[bj]) - CELL * 0.5 {
                    (bi, bj) = (a, b);
                }
            }
        }
        out.extend_from_slice(&p[i..=bi]);
        let (a, b) = (p[bi], p[bj]);
        let steps = (d(a, b) / STEP).ceil() as usize;
        for s in 1..steps {
            let t = s as f64 / steps as f64;
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
        closed.push(([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], d(a, b)));
        i = bj;
    }
    (out, closed)
}

/// A polyline resampled every `step` along it.
fn resample(raw: &[P2], step: f64) -> Vec<P2> {
    let Some(&first) = raw.first() else { return Vec::new() };
    let mut out = vec![first];
    let mut need = step;
    for w in raw.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut at = 0.0;
        while len - at >= need {
            at += need;
            let t = at / len;
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            need = step;
        }
        need -= len - at;
    }
    out
}

/// The moving average over `half` points each way (fewer near the ends; the ends kept).
fn smooth(p: &[P2], half: usize) -> Vec<P2> {
    let n = p.len();
    (0..n)
        .map(|i| {
            let h = half.min(i).min(n - 1 - i);
            let (lo, hi) = (i - h, i + h);
            let k = (hi - lo + 1) as f64;
            let s = p[lo..=hi].iter().fold([0.0, 0.0], |a, q| [a[0] + q[0], a[1] + q[1]]);
            [s[0] / k, s[1] / k]
        })
        .collect()
}

/// The frontmost depth `z` (metres) of a level section's segments whose `x` lies in `[lo, hi]`.
fn front_in(segs: &[Seg], lo: f64, hi: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    let mut take = |z: f64| best = Some(best.map_or(z, |b: f64| b.max(z)));
    for s in segs {
        let ([xa, za], [xb, zb]) = (s.a, s.b);
        if xa.max(xb) < lo || xa.min(xb) > hi {
            continue;
        }
        for (x, z) in [(xa, za), (xb, zb)] {
            if (lo..=hi).contains(&x) {
                take(z);
            }
        }
        if xa != xb {
            for edge in [lo, hi] {
                let t = (edge - xa) / (xb - xa);
                if (0.0..=1.0).contains(&t) {
                    take(za + t * (zb - za));
                }
            }
        }
    }
    best
}

/// The frontmost `v` of a section at each `x` of `xs` (`None` where nothing is cut).
fn envelope(segs: &[Seg], xs: &[f64]) -> Vec<Option<f64>> {
    let mut out: Vec<Option<f64>> = vec![None; xs.len()];
    let (x0, dx) = (xs[0], xs[1] - xs[0]);
    for s in segs {
        let ([xa, va], [xb, vb]) = (s.a, s.b);
        if xa == xb {
            continue;
        }
        let (lo, hi) = (xa.min(xb), xa.max(xb));
        let k0 = ((lo - x0) / dx).ceil().max(0.0) as usize;
        let k1 = (hi - x0) / dx;
        if k1 < 0.0 {
            continue;
        }
        for (k, slot) in out.iter_mut().enumerate().take((k1.floor() as usize + 1).min(xs.len())).skip(k0) {
            let x = xs[k];
            let v = va + (x - xa) / (xb - xa) * (vb - va);
            *slot = Some(slot.map_or(v, |o| o.max(v)));
        }
    }
    out
}

/// The frontmost depth at every millimetre of height, top down: within 2 mm of the midplane, and
/// within 2 mm of each side distance to the figure's left (+x) and right.
pub struct Fronts {
    pub y: Vec<f64>,
    pub mid: Vec<Option<f64>>,
    /// `[side][0 left, 1 right][height]`.
    pub side: [[Vec<Option<f64>>; 2]; 3],
}

impl Fronts {
    /// The side curve `k` folded (the mean of both sides) at height index `j`.
    pub fn folded(&self, k: usize, j: usize) -> Option<f64> {
        Some((self.side[k][0][j]? + self.side[k][1][j]?) * 0.5)
    }
}

fn fronts(h: &Head, y0: f64, y1: f64) -> Fronts {
    let n = ((y1 - y0) / H_STEP + 1e-9).floor() as usize;
    let y: Vec<f64> = (0..=n).map(|k| y1 - k as f64 * H_STEP).collect();
    let mut mid = Vec::with_capacity(y.len());
    let mut side: [[Vec<Option<f64>>; 2]; 3] = Default::default();
    for &yy in &y {
        let segs = section(h, [0.0, yy, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        mid.push(front_in(&segs, -SLAB, SLAB));
        for (k, c) in SIDES.iter().enumerate() {
            side[k][0].push(front_in(&segs, c - SLAB, c + SLAB));
            side[k][1].push(front_in(&segs, -c - SLAB, -c + SLAB));
        }
    }
    Fronts { y, mid, side }
}

/// The points found on the outline (indices into it), why the others were not, and the
/// columella's direction.
#[derive(Clone, Debug, Default)]
pub struct Points {
    pub at: [Option<usize>; 11],
    pub missing: Vec<String>,
    /// The columella's direction, `(z, y)`, from subnasale toward the tip.
    pub cm: Option<P2>,
    /// The underside of the chin: its first and last index.
    pub underside: Option<(usize, usize)>,
}

/// Samples along the outline for `mm` millimetres.
fn along(mm: f64) -> usize {
    (mm * 0.001 / STEP).round() as usize
}

/// The middle of the flat stretch round `i` (values within [`FLAT`] of `f(i)`), inside `lo..=hi`.
fn settle(f: &dyn Fn(usize) -> f64, i: usize, lo: usize, hi: usize) -> usize {
    let v = f(i);
    let (mut a, mut b) = (i, i);
    while a > lo && (f(a - 1) - v).abs() <= FLAT {
        a -= 1;
    }
    while b < hi && (f(b + 1) - v).abs() <= FLAT {
        b += 1;
    }
    (a + b) / 2
}

/// The first index of the greatest (`most`) or least value of `f` over `lo..=hi`.
fn arg(f: &dyn Fn(usize) -> f64, lo: usize, hi: usize, most: bool) -> usize {
    let mut best = lo;
    for i in lo..=hi {
        if (most && f(i) > f(best)) || (!most && f(i) < f(best)) {
            best = i;
        }
    }
    best
}

/// The extremes of `f` from `from` (a maximum) to `to`, alternating, each standing `delta` past the
/// last before the next is taken (the last one, not yet confirmed, is left out): `(index, is_max)`.
fn extremes(f: &dyn Fn(usize) -> f64, from: usize, to: usize, delta: f64) -> Vec<(usize, bool)> {
    let mut out = Vec::new();
    let (mut mn, mut mni, mut mx, mut mxi) = (f(from), from, f(from), from);
    let mut want_max = false;
    for i in from + 1..to {
        let x = f(i);
        if x > mx {
            mx = x;
            mxi = i;
        }
        if x < mn {
            mn = x;
            mni = i;
        }
        if want_max {
            if x < mx - delta {
                out.push((mxi, true));
                mn = x;
                mni = i;
                want_max = false;
            }
        } else if x > mn + delta {
            out.push((mni, false));
            mx = x;
            mxi = i;
            want_max = true;
        }
    }
    out
}

/// The signed turn at `i` between the chords `w` samples back and ahead, degrees: positive where
/// the outline turns concave (a hollow, travelling top to bottom with the face toward +z).
fn turn(p: &[P2], i: usize, w: usize) -> f64 {
    let a = [p[i][0] - p[i - w][0], p[i][1] - p[i - w][1]];
    let b = [p[i + w][0] - p[i][0], p[i + w][1] - p[i][1]];
    (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).to_degrees()
}

/// The index of the greatest concave turn over `lo..=hi` (chords `w`) and the turn, or `None`.
fn greatest_turn(p: &[P2], lo: usize, hi: usize, w: usize) -> Option<(usize, f64)> {
    let lo = lo.max(w);
    let hi = hi.min(p.len().saturating_sub(w + 1));
    (lo <= hi).then(|| (lo..=hi).map(|i| (i, turn(p, i, w))).fold((lo, f64::MIN), |b, c| if c.1 > b.1 { c } else { b }))
}


fn mm(v: f64) -> f64 {
    v * 1000.0
}

/// Lowest height in `[lo, hi]` where all five midline slab sections (`-SLAB..=+SLAB`) close
/// with a non-empty filled span, or `lo` if none does. Used for open-necked head busts whose
/// slanted neck rim leaves the bottom rows of `[lo, hi]` unclosed.
pub(super) fn closed_bottom(fig: &Figure, lo: f64, hi: f64) -> f64 {
    if hi <= lo {
        return lo;
    }
    let h = head(fig, lo, hi);
    let slabs: Vec<Vec<Seg>> = (-2..=2)
        .map(|k| section(&h, [f64::from(k) * SLAB * 0.5, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]))
        .collect();
    let is_closed = |y: f64| -> bool {
        slabs.iter().all(|segs| {
            let mut row: Vec<(f64, i32)> = Vec::new();
            for s in segs {
                let (ya, yb) = (s.a[1], s.b[1]);
                if ya == yb || (ya > y) == (yb > y) {
                    continue;
                }
                let z = s.a[0] + (y - ya) / (yb - ya) * (s.b[0] - s.a[0]);
                row.push((z, if s.n[0] > 0.0 { -1 } else { 1 }));
            }
            if row.is_empty() {
                return false;
            }
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut w, mut filled) = (0i32, false);
            for &(_, sign) in &row {
                if w > 0 {
                    filled = true;
                }
                w += sign;
            }
            w == 0 && filled
        })
    };
    if is_closed(lo + 0.5 * CELL) {
        return lo;
    }
    let step = 0.001;
    let steps = ((hi - lo) / step).floor() as usize;
    for k in 1..steps {
        let y = lo + k as f64 * step;
        if is_closed(y) {
            return y;
        }
    }
    lo
}

/// The profile's points, found on the outline by [`RULES`].
fn find(p: &[P2], slits: &[P2]) -> Points {
    let mut pts = Points::default();
    let n = p.len();
    if n < along(30.0) {
        pts.missing.push(format!("every point: the outline is {:.1} mm long", mm(n as f64 * STEP)));
        return pts;
    }
    let z = |i: usize| p[i][0];
    let y = |i: usize| p[i][1];
    let zf: &dyn Fn(usize) -> f64 = &z;
    let yf: &dyn Fn(usize) -> f64 = &y;
    let say = |i: usize| format!("h {:.1} mm, depth {:.1} mm", mm(y(i)), mm(z(i)));
    // The tip, with the glabella and the nasion that make it a nose's.
    let it = settle(zf, arg(zf, 0, n - 1, true), 0, n - 1);
    if it == 0 {
        pts.missing.push(format!("the nose's tip: the most forward point ({}) is the outline's first", say(it)));
        return pts;
    }
    let mut runmin = vec![0.0; it + 1];
    runmin[it] = z(it);
    for i in (0..it).rev() {
        runmin[i] = runmin[i + 1].min(z(i));
    }
    let score = |i: usize| z(i) - runmin[i];
    let ig = arg(&score, 0, it - 1, true);
    if score(ig) < 0.0005 {
        pts.missing.push(format!(
            "the nose's tip, glabella and nasion: the most forward point ({}) has no hollow of 0.5 mm or more above it (the deepest is {:.2} mm): it is not a nose's tip; every point below needs the tip",
            say(it),
            mm(score(ig))
        ));
        return pts;
    }
    let inn = settle(zf, arg(zf, ig, it, false), ig, it);
    let ig = settle(zf, ig, 0, inn);
    let below = (it + 1..(it + along(25.0)).min(n)).map(z).fold(f64::MAX, f64::min);
    if z(it) - z(inn) < 0.005 || z(it) - below < 0.005 {
        pts.missing.push(format!(
            "the nose's tip, glabella and nasion: the most forward point ({}) stands {:.1} mm before the hollow above it and {:.1} mm before the outline within 25 mm below it, where a nose's tip stands 5 mm or more before both; every point below needs the tip",
            say(it),
            mm(z(it) - z(inn)),
            mm(z(it) - below.min(z(it)))
        ));
        return pts;
    }
    pts.at[PRN] = Some(it);
    pts.at[N] = Some(inn);
    pts.at[G] = Some(ig);
    // The underside of the chin.
    let w2 = along(2.0);
    let back = |i: usize| -> bool {
        if i < w2 || i + w2 >= n {
            return false;
        }
        let t = [z(i + w2) - z(i - w2), y(i + w2) - y(i - w2)];
        t[0] < 0.0 && -t[0] >= t[1].abs()
    };
    let mut i = it + 1;
    while i < n {
        if y(i) <= y(it) - 0.025 && back(i) {
            let mut j = i;
            while j + 1 < n && back(j + 1) {
                j += 1;
            }
            if (j - i) as f64 * STEP >= 0.012 {
                pts.underside = Some((i, j));
                break;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    let ext = extremes(zf, it, n, 0.0005);
    let firstmax = ext.iter().find(|e| e.1).map(|e| e.0);
    if let Some(us) = pts.underside.map(|u| u.0).filter(|&us| y(it) - y(us) < 0.040) {
        pts.at = [None; 11];
        pts.underside = None;
        pts.missing.push(format!(
            "the nose's tip, glabella and nasion: the most forward point ({}) lies {:.1} mm above the start of the chin's underside, where a nose's tip lies 40 mm or more above it: it is not a nose's tip; every point below needs the tip",
            say(it),
            mm(y(it) - y(us))
        ));
        return pts;
    }
    let Some((us, ue)) = pts.underside else {
        pts.missing.push("the lips, stomion, the groove, pogonion, menton, the throat: no underside of the chin (no stretch of 12 mm, 25 mm or more below the tip, running back within 45 deg of level)".to_owned());
        let bound = firstmax.unwrap_or(n - 1);
        find_sn(p, it, bound, &mut pts);
        return pts;
    };
    let maxima: Vec<usize> = ext.iter().filter(|e| e.1 && e.0 <= ue).map(|e| e.0).collect();
    if maxima.len() == 3 {
        let min_between = |a: usize, b: usize| ext.iter().find(|e| !e.1 && e.0 > a && e.0 < b).map(|e| e.0);
        pts.at[LS] = Some(settle(zf, maxima[0], it, maxima[1]));
        pts.at[LI] = Some(settle(zf, maxima[1], maxima[0], maxima[2]));
        pts.at[PG] = Some(settle(zf, maxima[2], maxima[1], ue));
        pts.at[STO] = min_between(maxima[0], maxima[1]).map(|k| settle(zf, k, maxima[0], maxima[1]));
        pts.at[SI] = min_between(maxima[1], maxima[2]).map(|k| settle(zf, k, maxima[1], maxima[2]));
    } else if maxima.len() == 2 && slits.iter().any(|s| s[1] < y(maxima[0]) && s[1] > y(maxima[1])) {
        // The two lips, the mouth's slit between them, and a chin that does not come forward of
        // the groove. The groove is the lip's and the chin's junction, the greatest concave turn
        // between the lower lip's front and the underside's start; pogonion the chin's most
        // prominent point against the chord from the groove (with none, from the lower lip's
        // front: the lip's own roundness would otherwise outstand the chin) to the underside's
        // start; with no junction, the groove is the deepest behind the chord from the lower
        // lip's front to pogonion.
        let (a, b) = (maxima[0], maxima[1]);
        pts.at[LS] = Some(settle(zf, a, it, b));
        pts.at[LI] = Some(settle(zf, b, a, us));
        pts.at[STO] = ext.iter().find(|e| !e.1 && e.0 > a && e.0 < b).map(|e| settle(zf, e.0, a, b));
        let off = |i: usize, from: usize, to: usize| before_line(p[i], p[from], p[to]);
        let junction = greatest_turn(p, b, us, along(2.0)).filter(|j| j.1 >= 15.0).map(|j| j.0);
        let from = junction.unwrap_or(b);
        let ipg = arg(&|i: usize| off(i, from, us), from, us, true);
        if off(ipg, from, us) >= 1.0 {
            pts.at[PG] = Some(ipg);
            if junction.is_some() {
                pts.at[SI] = junction;
            } else {
                let isi = arg(&|i: usize| -off(i, b, ipg), b, ipg, true);
                if -off(isi, b, ipg) >= 0.5 {
                    pts.at[SI] = Some(isi);
                } else {
                    pts.missing.push(format!("the groove above the chin: no concave turn of 15 deg or more below the lower lip, and nothing stands 0.5 mm or more behind the line from the lower lip's front to pogonion (the most is {:.2} mm)", -off(isi, b, ipg)));
                }
            }
        } else {
            pts.missing.push(format!(
                "pogonion and the groove: the two forward points below the tip are the lips (the mouth's slit lies between them), and nothing between {} and the chin's underside stands 1 mm or more before the line joining them (the most is {:.1} mm)",
                if junction.is_some() { "the lip's junction with the chin" } else { "the lower lip" },
                off(ipg, from, us)
            ));
        }
    } else {
        let said: Vec<String> = maxima.iter().map(|&k| format!("h {:.1}", mm(y(k)))).collect();
        pts.missing.push(format!(
            "the lips' fronts, stomion, the groove and pogonion: {} forward points between the tip and the underside's end ({}), where the upper lip, the lower lip and the chin give three; none is named",
            maxima.len(),
            if said.is_empty() { "none".to_owned() } else { said.join(", ") }
        ));
    }
    let bound = pts.at[LS].or(firstmax.filter(|&k| k <= ue)).unwrap_or(us);
    find_sn(p, it, bound, &mut pts);
    // The throat, then menton.
    let from = pts.at[PG].unwrap_or(us);
    let ic = settle(zf, arg(zf, from, n - 1, false), from, n - 1);
    let rises = (ic + 1..n).map(z).fold(f64::MIN, f64::max) >= z(ic) + 0.001;
    let ic = if ic + along(1.0) < n && rises {
        Some(ic)
    } else {
        match greatest_turn(p, us, n - 1, along(5.0)) {
            Some((k, t)) if t >= 15.0 => Some(k),
            other => {
                pts.missing.push(format!(
                    "the throat: the neck does not come forward again after the deepest point ({}), and the greatest concave turn after the underside's start is {:.1} deg, under 15",
                    say(ic),
                    other.map_or(0.0, |o| o.1)
                ));
                None
            }
        }
    };
    pts.at[C] = ic;
    if let Some(ic) = ic {
        if ic > from {
            // The chin's first low point: the least height reached before the outline rises
            // 0.5 mm above it (the throat, often lower still, is not the chin's).
            let mut lo = from;
            let mut first_low = None;
            for i in from + 1..=ic {
                if y(i) < y(lo) {
                    lo = i;
                } else if y(i) >= y(lo) + 0.0005 {
                    first_low = Some(settle(yf, lo, from, i));
                    break;
                }
            }
            match first_low {
                Some(k) => pts.at[ME] = Some(k),
                // Else the chin's bottom: the point that stands furthest outside the chord from
                // pogonion (or the underside's start) to the throat.
                None => {
                    let (a, c) = (p[from], p[ic]);
                    let dc = [c[0] - a[0], c[1] - a[1]];
                    let len = dc[0].hypot(dc[1]);
                    let out = |i: usize| (dc[0] * (y(i) - a[1]) - dc[1] * (z(i) - a[0])) / len;
                    let k = arg(&out, from, ic, true);
                    if out(k) >= 0.001 {
                        pts.at[ME] = Some(k);
                    } else {
                        pts.missing.push(format!(
                            "menton: the outline falls all the way from pogonion to the throat ({}) and stands at most {:.1} mm outside the chord between them, under 1",
                            say(ic),
                            mm(out(k))
                        ));
                    }
                }
            }
        } else {
            pts.missing.push("menton: the throat lies before pogonion".to_owned());
        }
    } else {
        pts.missing.push("menton: needs the throat".to_owned());
    }
    pts
}

/// Subnasale (the greatest concave turn between the tip and `bound`) and the columella's direction.
fn find_sn(p: &[P2], it: usize, bound: usize, pts: &mut Points) {
    let w = along(2.0);
    match greatest_turn(p, it + w, bound.saturating_sub(w), w) {
        Some((k, t)) if t >= 15.0 => {
            pts.at[SN] = Some(k);
            let (a, b) = (k.saturating_sub(along(6.0)).max(it), k.saturating_sub(along(2.0)));
            if b > a + 2 {
                let q = &p[a..=b];
                let m = q.len() as f64;
                let c = q.iter().fold([0.0, 0.0], |s, v| [s[0] + v[0] / m, s[1] + v[1] / m]);
                let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
                for v in q {
                    let d = [v[0] - c[0], v[1] - c[1]];
                    sxx += d[0] * d[0];
                    syy += d[1] * d[1];
                    sxy += d[0] * d[1];
                }
                let th = 0.5 * (2.0 * sxy).atan2(sxx - syy);
                let mut dir = [th.cos(), th.sin()];
                let to_tip = [p[it][0] - p[k][0], p[it][1] - p[k][1]];
                if dir[0] * to_tip[0] + dir[1] * to_tip[1] < 0.0 {
                    dir = [-dir[0], -dir[1]];
                }
                pts.cm = Some(dir);
            } else {
                pts.missing.push("the columella's direction: under 6 mm of outline between subnasale and the tip".to_owned());
            }
        }
        other => pts.missing.push(format!(
            "subnasale: the greatest concave turn between the tip and the upper lip's front is {:.1} deg, under 15",
            other.map_or(0.0, |o| o.1)
        )),
    }
}

/// A section across: its samples across x (metres) and the frontmost depth at each, measured
/// along its own forward axis from its origin.
#[derive(Clone, Debug)]
pub struct Across {
    pub name: String,
    pub xs: Vec<f64>,
    pub v: Vec<Option<f64>>,
    /// The depth the section is drawn from (the ridge, or the midline's), metres.
    pub top: Option<f64>,
}

impl Across {
    fn at(&self, x: f64) -> Option<f64> {
        let dx = self.xs[1] - self.xs[0];
        let k = ((x - self.xs[0]) / dx).round();
        if k < 0.0 || k as usize >= self.xs.len() {
            return None;
        }
        self.v[k as usize]
    }
    fn mid(&self) -> usize {
        self.xs.iter().position(|&x| x.abs() < 1e-12).unwrap_or(self.xs.len() / 2)
    }

    /// Half the breadth (mm) at `depth` mm below the top: where the surface first falls that far
    /// on each side of the midline.
    fn half_breadth(&self, depth: f64) -> Option<f64> {
        let top = self.top?;
        let level = top - depth * 0.001;
        let i0 = self.mid();
        let side = |dir: isize| -> Option<f64> {
            let mut j = i0 as isize;
            loop {
                let next = j + dir;
                if next < 0 || next as usize >= self.xs.len() {
                    return None;
                }
                match self.v[next as usize] {
                    Some(v) if v >= level => j = next,
                    Some(v) => {
                        let a = self.v[j as usize]?;
                        let t = (a - level) / (a - v);
                        let (xa, xb) = (self.xs[j as usize], self.xs[next as usize]);
                        return Some(xa + t * (xb - xa));
                    }
                    None => return Some((self.xs[j as usize] + self.xs[next as usize]) * 0.5),
                }
            }
        };
        Some(mm(side(1)? - side(-1)?) * 0.5)
    }

    /// The angle (deg) at which the two halves meet on the midplane.
    fn meeting(&self) -> Option<f64> {
        let i0 = self.mid();
        let v0 = self.v[i0]?;
        let slope = |dir: isize| -> Option<f64> {
            let (mut s2, mut s3, mut s4, mut sd1, mut sd2) = (0.0, 0.0, 0.0, 0.0, 0.0);
            let mut j = i0 as isize + dir;
            let mut count = 0;
            while j >= 0 && (j as usize) < self.xs.len() && (self.xs[j as usize] - self.xs[i0]).abs() <= 0.004 + 1e-12 {
                let x = mm((self.xs[j as usize] - self.xs[i0]).abs());
                let d = mm(self.v[j as usize]? - v0);
                s2 += x * x;
                s3 += x * x * x;
                s4 += x * x * x * x;
                sd1 += x * d;
                sd2 += x * x * d;
                count += 1;
                j += dir;
            }
            let det = s2 * s4 - s3 * s3;
            (count >= 3 && det.abs() > 1e-12).then(|| (sd1 * s4 - sd2 * s3) / det)
        };
        Some(180.0 + slope(-1)?.atan().to_degrees() + slope(1)?.atan().to_degrees())
    }

    /// How far (mm) the surface lies behind the midline's at `x` mm to each side (the mean of both).
    fn depth_lost(&self, x: f64) -> Option<f64> {
        let v0 = self.v[self.mid()]?;
        Some(mm(v0 - (self.at(-x * 0.001)? + self.at(x * 0.001)?) * 0.5))
    }

    /// The breadth (mm) between the greatest concave turns 6 to 30 mm out on each side (chords
    /// 1.5 mm), each 10 deg or more.
    fn groove_breadth(&self) -> Option<f64> {
        Some(mm(self.groove_out(1.0)? + self.groove_out(-1.0)?))
    }

    /// How far out (metres) the groove beside the wing lies on the side `s` (+1 the figure's left,
    /// -1 its right): the greatest concave turn 6 to 30 mm out (chords 1.5 mm), 10 deg or more.
    pub(super) fn groove_out(&self, s: f64) -> Option<f64> {
        let h = 0.0015;
        let f = |u: f64| self.at(s * u);
        let mut best: Option<(f64, f64)> = None;
        let mut u = 0.006;
        while u <= 0.030 + 1e-12 {
            if let (Some(a), Some(b), Some(c)) = (f(u - h), f(u), f(u + h)) {
                let t = ((c - b) / h).atan().to_degrees() - ((b - a) / h).atan().to_degrees();
                if best.is_none_or(|bb| t > bb.1) {
                    best = Some((u, t));
                }
            }
            u += self.xs[1] - self.xs[0];
        }
        best.filter(|b| b.1 >= 10.0).map(|b| b.0)
    }
}

/// The radius (mm) of a ridge whose half-breadths at depths 2 and 4 mm are given, by least squares
/// on a circle's `w^2 + d^2 = 2 R d`.
pub fn radius(w2: f64, w4: f64) -> f64 {
    (2.0 * (w2 * w2 + 4.0) + 4.0 * (w4 * w4 + 16.0)) / (2.0 * (4.0 + 16.0))
}

/// A sourced norm: the mean and the standard deviation by sex, and where it is from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Norm {
    pub male: (f64, f64),
    pub female: (f64, f64),
    pub source: &'static str,
}

const KESTERKE: &str = "B1 Kesterke 2016 (3D Facial Norms, US adults 22-25) Table S6, CC BY 4.0";
const CELEBI: &str = "B12 Celebi 2013 (Turkish adults 20-27, Legan-Burstone) Table 2, CC BY 3.0";
const ASGHARI: &str = "R10-A S17 Asghari 2014 (Iranian students, photographs) Table 4, CC BY-NC: comparison only";

/// One measure of a face.
#[derive(Clone, Debug)]
pub struct Measure {
    pub name: String,
    pub unit: &'static str,
    pub value: Option<f64>,
    pub norm: Option<Norm>,
}

/// One face, read.
pub struct Face {
    /// The midline's outline, `(z, y)` metres, top down.
    pub outline: Vec<P2>,
    pub points: Points,
    pub fronts: Fronts,
    /// The nose's ridge at each station, then the levels: the nose's base, each lip's front,
    /// stomion, pogonion (each `None` where its points were not found).
    pub across: Vec<Option<Across>>,
    pub measures: Vec<Measure>,
    pub notes: Vec<String>,
}

impl Face {
    /// The point `k` as `(z, y)` metres.
    pub fn point(&self, k: usize) -> Option<P2> {
        self.points.at[k].map(|i| self.outline[i])
    }

    /// Where the pictures put this face's origin: its nasion, or else its most forward point.
    pub fn anchor(&self) -> (P2, &'static str) {
        if let Some(n) = self.point(N) {
            return (n, "the nasion");
        }
        let best = self.outline.iter().copied().fold([f64::MIN, 0.0], |b, p| if p[0] > b[0] { p } else { b });
        (if self.outline.is_empty() { [0.0, 0.0] } else { best }, "the most forward point (no nasion)")
    }
}

/// The level section at height `y` across x from `-reach` to `reach`, every `dx` (metres).
pub(super) fn level(h: &Head, name: String, y: f64, reach: f64, dx: f64) -> Across {
    let segs = section(h, [0.0, y, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let n = (2.0 * reach / dx).round() as usize;
    let xs: Vec<f64> = (0..=n).map(|k| -reach + k as f64 * dx).map(|x| if x.abs() < dx * 1e-6 { 0.0 } else { x }).collect();
    let v = envelope(&segs, &xs);
    let mut a = Across { name, xs, v, top: None };
    a.top = a.v[a.mid()];
    a
}

/// Reads the face of a figure brought to the board's convention, between the heights `y0` and
/// `y1` (metres).
pub fn read(fig: &Figure, y0: f64, y1: f64) -> Face {
    let h = head(fig, y0, y1);
    let mut notes = Vec::new();
    let (outline, points) = match outline(&h, y0, y1) {
        Some(o) => {
            if o.leaks > 0 {
                notes.push(format!("{} rows of the midline's five sections do not close (the mesh has a hole there); each is filled only between its first and last crossing", o.leaks));
            }
            for (m, w) in &o.closed {
                notes.push(format!("a slit closed (the outline came back within {:.0} mm of itself after {:.0} mm or more): at h {:.1} mm, depth {:.1} mm, {:.2} mm wide", mm(SLIT_GAP), mm(SLIT_LEN), mm(m[1]), mm(m[0]), mm(*w)));
            }
            let slits: Vec<P2> = o.closed.iter().map(|c| c.0).collect();
            let p = find(&o.pts, &slits);
            (o.pts, p)
        }
        None => {
            notes.push("no surface between the heights".to_owned());
            (Vec::new(), Points { missing: vec!["every point: no surface between the heights".to_owned()], ..Points::default() })
        }
    };
    let fronts = fronts(&h, y0, y1);
    let pt = |k: usize| points.at[k].map(|i| outline[i]);
    let mut across = Vec::new();
    // The nose's ridge, square to the line nasion-tip.
    for &t in &STATIONS {
        across.push(match (pt(N), pt(PRN)) {
            (Some(n), Some(tip)) => {
                let (n3, t3) = ([0.0, n[1], n[0]], [0.0, tip[1], tip[0]]);
                let d = unit(sub(t3, n3));
                let mut o = [0.0, d[2], -d[1]];
                if o[2] < 0.0 {
                    o = scale(o, -1.0);
                }
                let origin = add(n3, scale(sub(t3, n3), t));
                let segs = section(&h, origin, d, [1.0, 0.0, 0.0], o);
                let xs: Vec<f64> = (0..=600).map(|k| if k == 300 { 0.0 } else { -0.030 + f64::from(k) * 0.0001 }).collect();
                let v = envelope(&segs, &xs);
                let ridge = xs.iter().zip(&v).filter(|(x, _)| x.abs() <= SLAB + 1e-12).filter_map(|(_, v)| *v).fold(None, |b: Option<f64>, v| Some(b.map_or(v, |b| b.max(v))));
                Some(Across { name: format!("the nose's ridge at {t:.1} of the way from the nasion to the tip"), xs, v, top: ridge })
            }
            _ => None,
        });
    }
    across.push(pt(SN).map(|sn| level(&h, "the nose's base, 3 mm above subnasale".to_owned(), sn[1] + 0.003, 0.035, 0.00025)));
    for (k, name) in [(LS, "the upper lip's front"), (STO, "stomion"), (LI, "the lower lip's front"), (PG, "pogonion")] {
        across.push(pt(k).map(|p| {
            let cut = |dy: f64, name: String| level(&h, name, p[1] + dy, 0.040, 0.00025);
            if k != STO {
                return cut(0.0, format!("level through {name}"));
            }
            // A cut at stomion's own height runs through the mouth's slit wherever the lips part
            // and reads the mouth's inside: the lips' front at the mouth's line is the frontmost
            // of the cuts within MOUTH_BAND above and below it.
            let mut a = cut(0.0, format!("level through {name} (the frontmost of the cuts within {:.0} mm above and below)", mm(MOUTH_BAND)));
            for dy in [-MOUTH_BAND, -MOUTH_BAND * 0.5, MOUTH_BAND * 0.5, MOUTH_BAND] {
                let b = cut(dy, String::new());
                for (v, w) in a.v.iter_mut().zip(b.v) {
                    *v = match (*v, w) {
                        (Some(x), Some(y)) => Some(x.max(y)),
                        (x, y) => x.or(y),
                    };
                }
            }
            a.top = a.v[a.mid()];
            a
        }));
    }
    let face = Face { outline, points, fronts, across, measures: Vec::new(), notes };
    let measures = measures(&face);
    Face { measures, ..face }
}

/// The signed distance (mm) of `p` from the line `a`-`b`, positive before it (toward +z).
fn before_line(p: P2, a: P2, b: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    let mut nrm = [d[1] / len, -d[0] / len];
    if nrm[0] < 0.0 {
        nrm = [-nrm[0], -nrm[1]];
    }
    mm((p[0] - a[0]) * nrm[0] + (p[1] - a[1]) * nrm[1])
}

/// The angle (deg) at `b` between the rays to `a` and to `c`.
fn angle_at(b: P2, a: P2, c: P2) -> f64 {
    let (u, v) = ([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]]);
    (u[0] * v[1] - u[1] * v[0]).abs().atan2(u[0] * v[0] + u[1] * v[1]).to_degrees()
}

fn dist(a: P2, b: P2) -> f64 {
    mm((a[0] - b[0]).hypot(a[1] - b[1]))
}

/// Every measure of a face, in one order for every face (a value `None` where its points or
/// sections were not found).
fn measures(f: &Face) -> Vec<Measure> {
    let p = |k: usize| f.point(k);
    let mut out = Vec::new();
    let mut put = |name: &str, unit: &'static str, value: Option<f64>, norm: Option<Norm>| out.push(Measure { name: name.to_owned(), unit, value, norm });
    let norm = |m: (f64, f64), fe: (f64, f64), source: &'static str| Some(Norm { male: m, female: fe, source });
    type O = Option<P2>;
    // The angle at `b`; the distance; the place before a line; before a plumb line; above.
    let at = |a: O, b: O, c: O| -> Option<f64> { Some(angle_at(b?, a?, c?)) };
    let d2 = |a: O, b: O| -> Option<f64> { Some(dist(a?, b?)) };
    let bl = |q: O, a: O, b: O| -> Option<f64> { Some(before_line(q?, a?, b?)) };
    let plumb = |q: O, a: O| -> Option<f64> { Some(mm(q?[0] - a?[0])) };
    let above = |a: O, b: O| -> Option<f64> { Some(mm(a?[1] - b?[1])) };
    let (g, n, tip, sn, ls, sto, li, si, pg, me, c) = (p(G), p(N), p(PRN), p(SN), p(LS), p(STO), p(LI), p(SI), p(PG), p(ME), p(C));
    put("angle at the nasion (glabella, nasion, tip)", "deg", at(g, n, tip), norm((132.92, 6.94), (141.16, 5.90), ASGHARI));
    put("nose's length, nasion to tip", "mm", d2(n, tip), norm((49.76, 3.68), (47.30, 3.60), KESTERKE));
    put("nose's height, nasion to subnasale", "mm", d2(n, sn), norm((56.74, 3.68), (54.49, 3.92), KESTERKE));
    put("tip's projection, subnasale to tip", "mm", d2(sn, tip), norm((21.05, 1.94), (19.88, 1.90), KESTERKE));
    put("tip before the line nasion-subnasale", "mm", bl(tip, n, sn), None);
    let cm = f.points.cm.zip(sn).map(|(d, s)| [s[0] + d[0], s[1] + d[1]]);
    put("angle under the nose (columella, subnasale, upper lip's front)", "deg", at(cm, sn, ls), norm((105.7, 9.5), (108.4, 7.4), CELEBI));
    put("upper lip's height, subnasale to stomion", "mm", d2(sn, sto), norm((22.03, 2.84), (20.47, 2.53), KESTERKE));
    put("upper lip's red height, its front to stomion (theirs from the vermilion border)", "mm", d2(ls, sto), norm((7.64, 1.84), (7.56, 1.37), KESTERKE));
    put("lower lip's red height, stomion to its front (theirs to the vermilion border)", "mm", d2(sto, li), norm((8.99, 2.18), (8.88, 1.87), KESTERKE));
    put("upper lip before the line tip-pogonion", "mm", bl(ls, tip, pg), None);
    put("lower lip before the line tip-pogonion", "mm", bl(li, tip, pg), None);
    put("upper lip before the line subnasale-pogonion", "mm", bl(ls, sn, pg), norm((3.9, 1.7), (2.8, 2.1), CELEBI));
    put("lower lip before the line subnasale-pogonion", "mm", bl(li, sn, pg), norm((2.4, 1.9), (2.1, 1.6), CELEBI));
    put("angle of the groove above the chin (lower lip's front, groove, pogonion)", "deg", at(li, si, pg), norm((122.00, 11.82), (124.26, 10.05), ASGHARI));
    put("groove's depth behind the line lower lip's front-pogonion (their table prints it negative)", "mm", bl(si, li, pg).map(|v| -v), norm((5.4, 1.6), (5.9, 1.6), CELEBI));
    put("chin before the plumb line through subnasale", "mm", plumb(pg, sn), None);
    put("chin before the plumb line through the nasion", "mm", plumb(pg, n), None);
    put("subnasale before the plumb line through glabella (theirs square to a plane 7 deg off SN)", "mm", plumb(sn, g), norm((5.2, 3.7), (5.8, 4.0), CELEBI));
    put("chin before the plumb line through glabella (theirs square to a plane 7 deg off SN)", "mm", plumb(pg, g), norm((-1.9, 7.6), (-3.5, 6.9), CELEBI));
    // On the face's back side: under 180 where subnasale stands before the line glabella-pogonion.
    let convex = at(g, sn, pg).zip(bl(sn, g, pg)).map(|(inner, before)| if before >= 0.0 { inner } else { 360.0 - inner });
    put("angle glabella, subnasale, pogonion (on the face's back side; 180 minus their convexity 13.6 and 14.7)", "deg", convex, norm((180.0 - 13.6, 4.2), (180.0 - 14.7, 5.1), CELEBI));
    let (hg, hs, hm) = (above(g, sn), above(sn, me), above(sto, me));
    put("height glabella to subnasale", "mm", hg, None);
    put("height subnasale to menton", "mm", hs, None);
    put("height stomion to menton", "mm", hm, None);
    put("ratio of the heights glabella-subnasale to subnasale-menton", "ratio", hg.zip(hs).map(|(a, b)| a / b), norm((1.1, 0.1), (1.0, 0.1), CELEBI));
    put("ratio of the heights subnasale-stomion to stomion-menton", "ratio", above(sn, sto).zip(hm).map(|(a, b)| a / b), norm((0.47, 0.1), (0.49, 0.05), CELEBI));
    put("angle under the chin (pogonion, menton, throat)", "deg", at(pg, me, c), None);
    for (k, t) in STATIONS.iter().enumerate() {
        let a = f.across[k].as_ref();
        let w: Vec<Option<f64>> = DEPTHS.iter().map(|&d| a.and_then(|a| a.half_breadth(d))).collect();
        for (j, d) in DEPTHS.iter().enumerate() {
            put(&format!("nose's ridge at {t:.1}: half-breadth {d:.0} mm below it"), "mm", w[j], None);
        }
        put(&format!("nose's ridge at {t:.1}: radius (from 2 and 4 mm)"), "mm", w[0].zip(w[1]).map(|(a, b)| radius(a, b)), None);
        put(&format!("nose's ridge at {t:.1}: angle of the halves on the midplane"), "deg", a.and_then(Across::meeting), None);
    }
    let base = f.across[STATIONS.len()].as_ref();
    put("nose's breadth at its base, between the grooves 3 mm above subnasale (theirs: the wings' widest)", "mm", base.and_then(Across::groove_breadth), norm((35.99, 2.48), (32.35, 2.21), KESTERKE));
    for (k, name) in ["the upper lip's front", "stomion", "the lower lip's front", "pogonion"].iter().enumerate() {
        let a = f.across[STATIONS.len() + 1 + k].as_ref();
        for d in [10.0, 20.0] {
            put(&format!("level through {name}: depth lost {d:.0} mm to the side"), "mm", a.and_then(|a| a.depth_lost(d)), None);
        }
        put(&format!("level through {name}: angle of the halves on the midplane"), "deg", a.and_then(Across::meeting), None);
    }
    out
}

/// One row of the table: a measure on the measured face and each reference.
pub struct TableRow {
    pub name: String,
    pub unit: &'static str,
    pub ours: Option<f64>,
    pub refs: Vec<Option<f64>>,
    pub range: Option<(f64, f64)>,
    pub norm: Option<(f64, f64, &'static str)>,
    pub out_by: Option<f64>,
    /// `out_by` over the references' range (at least 1 mm or deg, or 0.05 of a ratio).
    pub ranges: Option<f64>,
}

/// The table of the measured face against the references.
pub fn table(measured: &Face, refs: &[&Face], sex: Option<Sex>) -> Vec<TableRow> {
    measured
        .measures
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let rv: Vec<Option<f64>> = refs.iter().map(|r| r.measures[i].value).collect();
            let some: Vec<f64> = rv.iter().flatten().copied().collect();
            let range = (!some.is_empty()).then(|| (some.iter().copied().fold(f64::MAX, f64::min), some.iter().copied().fold(f64::MIN, f64::max)));
            let out_by = match (m.value, range) {
                (Some(v), Some((lo, hi))) => Some((lo - v).max(v - hi).max(0.0)),
                _ => None,
            };
            let floor = if m.unit == "ratio" { 0.05 } else { 1.0 };
            let ranges = out_by.zip(range).map(|(o, (lo, hi))| o / (hi - lo).max(floor));
            let norm = match (m.norm, sex) {
                (Some(n), Some(Sex::Male)) => Some((n.male.0, n.male.1, n.source)),
                (Some(n), Some(Sex::Female)) => Some((n.female.0, n.female.1, n.source)),
                _ => None,
            };
            TableRow { name: m.name.clone(), unit: m.unit, ours: m.value, refs: rv, range, norm, out_by, ranges }
        })
        .collect()
}

fn num(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"))
}

/// `profile-measures.tsv`.
pub fn measures_tsv(rows: &[TableRow], label: &str, ref_labels: &[String], about: &[String]) -> String {
    let mut s: String = about.iter().map(|l| format!("# {l}\n")).collect();
    s.push_str(&format!("measure\tunit\t{label}"));
    for r in ref_labels {
        s.push_str(&format!("\t{r}"));
    }
    s.push_str("\trefs_least\trefs_greatest\tnorm_mean\tnorm_sd\tnorm_source\tout_by\n");
    for r in rows {
        s.push_str(&format!("{}\t{}\t{}", r.name, r.unit, num(r.ours)));
        for v in &r.refs {
            s.push_str(&format!("\t{}", num(*v)));
        }
        s.push_str(&format!(
            "\t{}\t{}\t{}\t{}\t{}\t{}\n",
            num(r.range.map(|x| x.0)),
            num(r.range.map(|x| x.1)),
            num(r.norm.map(|x| x.0)),
            num(r.norm.map(|x| x.1)),
            r.norm.map_or("-", |x| x.2),
            num(r.out_by)
        ));
    }
    s
}

/// The summary's first line: how many measures lie outside the references' range, and the five
/// worst.
pub fn first_line(rows: &[TableRow], label: &str, nrefs: usize) -> String {
    if nrefs == 0 {
        let found = rows.iter().filter(|r| r.ours.is_some()).count();
        return format!("PROFILE OF {}: NO REFERENCE; {found} OF {} MEASURES READ", label.to_uppercase(), rows.len());
    }
    let read: Vec<&TableRow> = rows.iter().filter(|r| r.out_by.is_some()).collect();
    let mut outside: Vec<&TableRow> = read.iter().copied().filter(|r| r.out_by.unwrap_or(0.0) > 0.0).collect();
    outside.sort_by(|a, b| b.ranges.unwrap_or(0.0).total_cmp(&a.ranges.unwrap_or(0.0)).then(b.out_by.unwrap_or(0.0).total_cmp(&a.out_by.unwrap_or(0.0))));
    let worst: Vec<String> = outside.iter().take(5).map(|r| format!("{} {:.2} {} ({:.1} ranges)", r.name, r.out_by.unwrap_or(0.0), r.unit, r.ranges.unwrap_or(0.0))).collect();
    format!(
        "PROFILE OF {}: {} OF {} MEASURES OUTSIDE THE REFERENCES' RANGE ({} not read on it or on any reference); THE FIVE WORST (out_by, in references' ranges): {}",
        label.to_uppercase(),
        outside.len(),
        read.len(),
        rows.len() - read.len(),
        if worst.is_empty() { "none".to_owned() } else { worst.join("; ") }
    )
}

/// `profile-summary.txt`.
pub fn summary(rows: &[TableRow], measured: (&str, &Face), refs: &[(&str, &Face)], about: &[String]) -> String {
    let mut s = first_line(rows, measured.0, refs.len());
    s.push('\n');
    for l in about {
        s.push_str(&format!("{l}\n"));
    }
    s.push_str("\nHOW THE POINTS ARE FOUND (one rule a line):\n");
    for r in RULES {
        s.push_str(&format!("  {r}\n"));
    }
    s.push_str("\nTHE POINTS (height above the floor and depth before the ankles' vertical, mm):\n");
    for (label, f) in std::iter::once(measured).chain(refs.iter().copied()) {
        s.push_str(&format!("{label}:\n"));
        let found: Vec<String> = POINTS.iter().enumerate().filter_map(|(k, (short, _))| f.point(k).map(|p| format!("{short} h {:.1} z {:.1}", mm(p[1]), mm(p[0])))).collect();
        s.push_str(&format!("  found: {}\n", if found.is_empty() { "none".to_owned() } else { found.join("; ") }));
        for m in &f.points.missing {
            s.push_str(&format!("  NOT FOUND: {m}\n"));
        }
        for n in &f.notes {
            s.push_str(&format!("  note: {n}\n"));
        }
    }
    s.push_str("\nTHE MEASURES (ours, each reference, the references' least and greatest, the norm, out_by):\n");
    for r in rows {
        let refs: Vec<String> = r.refs.iter().map(|v| num(*v)).collect();
        s.push_str(&format!(
            "  {} [{}]: {} | {} | {}..{} | {} | {}\n",
            r.name,
            r.unit,
            num(r.ours),
            refs.join(" "),
            num(r.range.map(|x| x.0)),
            num(r.range.map(|x| x.1)),
            r.norm.map_or_else(|| "no norm".to_owned(), |n| format!("{:.2} +- {:.2} ({})", n.0, n.1, n.2)),
            num(r.out_by)
        ));
    }
    s
}

/// `profile.tsv`: each face's outline (with its points) and its side curves.
pub fn curves_tsv(faces: &[(&str, &Face)], about: &[String]) -> String {
    let mut s: String = about.iter().map(|l| format!("# {l}\n")).collect();
    s.push_str("# outline: the midline's outline, top down along it (s, mm along it); front: the frontmost depth within 2 mm of the midplane at each mm of height; sideD: within 2 mm of D mm to each side, z the mean of both sides (folded), asym = left (+x) minus right. Heights above the floor, depths before the ankles' vertical, mm.\n");
    s.push_str("figure\tcurve\ts_mm\th_mm\tz_mm\tz_left_mm\tz_right_mm\tasym_mm\tpoint\n");
    for (label, f) in faces {
        for (i, p) in f.outline.iter().enumerate() {
            let point = f.points.at.iter().position(|a| *a == Some(i)).map_or("", |k| POINTS[k].0);
            s.push_str(&format!("{label}\toutline\t{:.2}\t{:.2}\t{:.2}\t\t\t\t{point}\n", mm(i as f64 * STEP), mm(p[1]), mm(p[0])));
        }
        for (j, y) in f.fronts.y.iter().enumerate() {
            if let Some(z) = f.fronts.mid[j] {
                s.push_str(&format!("{label}\tfront\t\t{:.1}\t{:.2}\t\t\t\t\n", mm(*y), mm(z)));
            }
        }
        for (k, d) in SIDES.iter().enumerate() {
            for (j, y) in f.fronts.y.iter().enumerate() {
                let (l, r) = (f.fronts.side[k][0][j], f.fronts.side[k][1][j]);
                if l.is_none() && r.is_none() {
                    continue;
                }
                let asym = l.zip(r).map(|(a, b)| a - b);
                s.push_str(&format!(
                    "{label}\tside{:.0}\t\t{:.1}\t{}\t{}\t{}\t{}\t\n",
                    mm(*d),
                    mm(*y),
                    num(f.fronts.folded(k, j).map(mm)),
                    num(l.map(mm)),
                    num(r.map(mm)),
                    num(asym.map(mm))
                ));
            }
        }
    }
    s
}


const GRID: [u8; 3] = [232, 232, 232];
const AXIS: [u8; 3] = [170, 170, 170];
const BAND: [u8; 3] = [196, 212, 232];
const OURS: [u8; 3] = [20, 20, 20];
const POINT_INK: [u8; 3] = [200, 40, 40];
const REF_INK: [[u8; 3]; 6] = [[37, 125, 224], [244, 114, 48], [0, 184, 148], [242, 166, 0], [238, 127, 172], [0, 138, 23]];

/// A plot in millimetres: its window, scale, and what is drawn on it.
struct Plot {
    x: (f64, f64),
    y: (f64, f64),
    px: f64,
    band: Vec<(P2, P2)>,
    band_w: f64,
    lines: Vec<(Vec<P2>, [u8; 3], f64)>,
    dots: Vec<(P2, [u8; 3], f64)>,
    labels: Vec<(P2, String)>,
    guides: Vec<f64>,
}

impl Plot {
    fn new(x: (f64, f64), y: (f64, f64), px: f64) -> Plot {
        Plot { x, y, px, band: Vec::new(), band_w: 1.0, lines: Vec::new(), dots: Vec::new(), labels: Vec::new(), guides: Vec::new() }
    }
    fn draw(&self) -> (Vec<u8>, usize, usize) {
        let (w, h) = (((self.x.1 - self.x.0) * self.px).ceil() as usize, ((self.y.1 - self.y.0) * self.px).ceil() as usize);
        let s = SS as f64;
        let mut cv = Canvas::new(w * SS, h * SS);

        let at = |p: P2| [(p[0] - self.x.0) * self.px * s, (self.y.1 - p[1]) * self.px * s];
        let mut g = (self.x.0 / 10.0).ceil() * 10.0;
        while g <= self.x.1 {
            cv.line(&[at([g, self.y.0]), at([g, self.y.1])], 1.0, if g == 0.0 { AXIS } else { GRID }, None);
            g += 10.0;
        }
        let mut g = (self.y.0 / 10.0).ceil() * 10.0;
        while g <= self.y.1 {
            cv.line(&[at([self.x.0, g]), at([self.x.1, g])], 1.0, if g == 0.0 { AXIS } else { GRID }, None);
            g += 10.0;
        }
        for &d in &self.guides {
            cv.line(&[at([self.x.0, d]), at([self.x.1, d])], 1.5, AXIS, Some(8.0));
        }
        for (a, b) in &self.band {
            cv.line(&[at(*a), at(*b)], self.band_w * self.px * s, BAND, None);
        }
        for (pts, c, wd) in &self.lines {
            for run in pts.split(|p| !p[0].is_finite()) {
                let q: Vec<P2> = run.iter().map(|&p| at(p)).collect();
                if !q.is_empty() {
                    cv.line(&q, wd * s, *c, None);
                }
            }
        }
        for (p, c, r) in &self.dots {
            let q = at(*p);
            cv.dab(q[0], q[1], r * s, *c);
        }
        let (mut img, w, h) = cv.down();
        for (p, t) in &self.labels {
            let q = at(*p);
            littera::draw(&mut img, w, h, (q[0] / s + 5.0).max(0.0) as usize, (q[1] / s - 4.0).max(0.0) as usize, t, 1, POINT_INK);
        }
        (img, w, h)
    }
}

/// A broken line marker between runs of a curve.
const BREAK: P2 = [f64::NAN, f64::NAN];

/// `profile.png`: the midline's outline of the measured face (black, its points lettered) over the
/// references' band of the frontmost depth at each height and each reference's own outline, every
/// face placed with its anchor at the origin; beside it the side curves, folded, the same way.
pub fn picture(measured: (&str, &Face), refs: &[(&str, &Face)]) -> Row {
    let shift = |f: &Face| f.anchor().0;
    let rel = |f: &Face, p: P2| {
        let a = shift(f);
        [mm(p[0] - a[0]), mm(p[1] - a[1])]
    };
    let mut tiles = Vec::new();
    // The midline.
    {
        let mut plot = Plot::new((-110.0, 50.0), (-160.0, 70.0), 4.0);
        band(&mut plot, refs, |f, j| f.fronts.mid[j], &rel);
        for (i, (_, f)) in refs.iter().enumerate() {
            plot.lines.push((f.outline.iter().map(|&p| rel(f, p)).collect(), REF_INK[i % REF_INK.len()], 1.0));
            for k in 0..POINTS.len() {
                if let Some(p) = f.point(k) {
                    plot.dots.push((rel(f, p), REF_INK[i % REF_INK.len()], 1.6));
                }
            }
        }
        let f = measured.1;
        plot.lines.push((f.outline.iter().map(|&p| rel(f, p)).collect(), OURS, 2.0));
        for (k, (short, _)) in POINTS.iter().enumerate() {
            if let Some(p) = f.point(k) {
                plot.dots.push((rel(f, p), POINT_INK, 2.4));
                plot.labels.push((rel(f, p), (*short).to_owned()));
            }
        }
        if let (Some(sn), Some(d)) = (f.point(SN), f.points.cm) {
            let a = rel(f, sn);
            plot.lines.push((vec![a, [a[0] + 12.0 * d[0], a[1] + 12.0 * d[1]]], POINT_INK, 1.0));
        }
        let (img, w, h) = plot.draw();
        tiles.push(Tile {
            rgba: img,
            w,
            h,
            caption: format!(
                "MIDLINE (WITHIN 2 MM): {} BLACK, POINTS LETTERED; REFERENCES COLOURED, THEIR BAND OF THE FRONTMOST DEPTH SHADED. ORIGIN AT EACH FACE'S {}; 10 MM GRID, FORWARD RIGHT",
                measured.0.to_uppercase(),
                measured.1.anchor().1.to_uppercase()
            ),
        });
    }
    for (k, d) in SIDES.iter().enumerate() {
        let mut plot = Plot::new((-90.0, 40.0), (-160.0, 70.0), 4.0);
        band(&mut plot, refs, |f, j| f.fronts.folded(k, j), &rel);
        let curve = |f: &Face| -> Vec<P2> { f.fronts.y.iter().enumerate().map(|(j, y)| f.fronts.folded(k, j).map_or(BREAK, |z| rel(f, [z, *y]))).collect() };
        for (i, (_, f)) in refs.iter().enumerate() {
            plot.lines.push((curve(f), REF_INK[i % REF_INK.len()], 1.0));
        }
        plot.lines.push((curve(measured.1), OURS, 2.0));
        let (img, w, h) = plot.draw();
        tiles.push(Tile { rgba: img, w, h, caption: format!("{:.0} MM TO THE SIDE, BOTH SIDES FOLDED: THE FRONTMOST DEPTH AT EACH HEIGHT", mm(*d)) });
    }
    let names: Vec<String> = refs.iter().enumerate().map(|(i, (l, _))| format!("{} {}", ["BLUE", "ORANGE", "AQUA", "YELLOW", "MAGENTA", "GREEN"][i % 6], l.to_uppercase())).collect();
    Row {
        header: format!("PROFILE: {} AGAINST {}", measured.0.to_uppercase(), if names.is_empty() { "NO REFERENCE".to_owned() } else { names.join(", ") }),
        tiles,
    }
}

/// The references' band: at each height of their side-curve rows, their least and greatest value.
fn band(plot: &mut Plot, refs: &[(&str, &Face)], value: impl Fn(&Face, usize) -> Option<f64>, rel: &dyn Fn(&Face, P2) -> P2) {
    use std::collections::BTreeMap;
    let mut at: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
    for (_, f) in refs {
        for (j, y) in f.fronts.y.iter().enumerate() {
            if let Some(z) = value(f, j) {
                let p = rel(f, [z, *y]);
                let e = at.entry(p[1].round() as i64).or_insert((p[0], p[0]));
                e.0 = e.0.min(p[0]);
                e.1 = e.1.max(p[0]);
            }
        }
    }
    plot.band = at.iter().map(|(&y, &(lo, hi))| ([lo, y as f64], [hi, y as f64])).collect();
    plot.band_w = 1.0;
}

/// `profile-sections.png`: each section across, the measured face black over the references'
/// band and lines, every section drawn from its own top (the ridge's or the midline's depth).
pub fn sections_picture(measured: (&str, &Face), refs: &[(&str, &Face)]) -> Row {
    let mut tiles = Vec::new();
    for (k, a) in measured.1.across.iter().enumerate() {
        let nose = k < STATIONS.len();
        let reach = if nose { 20.0 } else { 40.0 };
        let mut plot = Plot::new((-reach, reach), (-25.0, 4.0), if nose { 7.0 } else { 5.0 });
        if nose {
            plot.guides = DEPTHS.iter().map(|d| -d).collect();
        }
        let rel = |a: &Across| -> Vec<P2> {
            let top = a.top.unwrap_or(0.0);
            a.xs.iter().zip(&a.v).map(|(x, v)| v.map_or(BREAK, |v| [mm(*x), mm(v - top)])).collect()
        };
        // The band: at each x, the references' least and greatest.
        let rs: Vec<&Across> = refs.iter().filter_map(|(_, f)| f.across[k].as_ref()).collect();
        if let Some(first) = rs.first() {
            for (j, x) in first.xs.iter().enumerate() {
                let vals: Vec<f64> = rs.iter().filter_map(|r| Some(r.v.get(j).copied()?? - r.top?)).collect();
                if vals.len() == rs.len() {
                    let (lo, hi) = (vals.iter().copied().fold(f64::MAX, f64::min), vals.iter().copied().fold(f64::MIN, f64::max));
                    plot.band.push(([mm(*x), mm(lo)], [mm(*x), mm(hi)]));
                }
            }
            plot.band_w = mm(first.xs[1] - first.xs[0]);
        }
        for (i, (_, f)) in refs.iter().enumerate() {
            if let Some(r) = &f.across[k] {
                plot.lines.push((rel(r), REF_INK[i % REF_INK.len()], 1.0));
            }
        }
        let name = match a {
            Some(a) => {
                plot.lines.push((rel(a), OURS, 2.0));
                a.name.clone()
            }
            None => {
                let refs_name = refs.iter().find_map(|(_, f)| f.across[k].as_ref().map(|a| a.name.clone()));
                format!("{}: NOT CUT ON {} (ITS POINTS WERE NOT FOUND)", refs_name.unwrap_or_else(|| format!("section {k}")), measured.0)
            }
        };
        let (img, w, h) = plot.draw();
        tiles.push(Tile { rgba: img, w, h, caption: name.to_uppercase() });
    }
    Row { header: format!("SECTIONS ACROSS: {} BLACK, REFERENCES COLOURED OVER THEIR BAND; DEPTH FROM EACH ONE'S TOP, MM; DASHED: 2, 4, 8 MM BELOW THE RIDGE", measured.0.to_uppercase()), tiles }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A closed figure extruded from a profile across x from `-reach` to `reach`: at each x the
    /// profile pulled back by `f(x)` (a round section, a roof, or nothing), capped at both ends.
    /// `profile` is `(z, y)` in millimetres, in order round the figure.
    pub fn extruded(profile: &[P2], reach: f64, dx: f64, f: &dyn Fn(f64) -> f64) -> Figure {
        let area: f64 = (0..profile.len()).map(|i| {
            let (a, b) = (profile[i], profile[(i + 1) % profile.len()]);
            a[0] * b[1] - b[0] * a[1]
        }).sum();
        let n = (2.0 * reach / dx).round() as usize;
        let xs: Vec<f64> = (0..=n).map(|k| -reach + k as f64 * dx).map(|x| if x.abs() < 1e-9 { 0.0 } else { x }).collect();
        let mut fig = Figure::default();
        let m = profile.len();
        for &x in &xs {
            for p in profile {
                fig.positions.push([x * 0.001, p[1] * 0.001, (p[0] - f(x)) * 0.001]);
            }
        }
        let id = |c: usize, i: usize| (c * m + i % m) as u32;
        let push = |t: [u32; 3], want: [f64; 2], fig: &mut Figure| {
            let [a, b, c] = t.map(|i| fig.positions[i as usize]);
            let nrm = cross(sub(b, a), sub(c, a));
            let t = if nrm[2] * want[0] + nrm[1] * want[1] < 0.0 { [t[0], t[2], t[1]] } else { t };
            fig.tris.push(t);
        };
        for c in 0..n {
            for i in 0..m {
                let (a, b) = (profile[i], profile[(i + 1) % m]);
                let d = [b[0] - a[0], b[1] - a[1]];
                // The outward side: right of the travel for a counter-clockwise profile.
                let out = if area > 0.0 { [d[1], -d[0]] } else { [-d[1], d[0]] };
                push([id(c, i), id(c, i + 1), id(c + 1, i + 1)], out, &mut fig);
                push([id(c, i), id(c + 1, i + 1), id(c + 1, i)], out, &mut fig);
            }
        }
        // Caps: fans from the first vertex, wound by the profile's turn so that the volume is right.
        for (c, sign) in [(0usize, -1.0f64), (n, 1.0)] {
            for i in 1..m - 1 {
                let t = [id(c, 0), id(c, i), id(c, i + 1)];
                // A counter-clockwise profile (z right, y up) wound in its order faces -x.
                let faces_plus_x = area < 0.0;
                fig.tris.push(if faces_plus_x == (sign > 0.0) { t } else { [t[0], t[2], t[1]] });
            }
        }
        fig
    }

    /// The test face's profile, millimetres `(z, y)`, clockwise from the top of the head: the
    /// points where they were put.
    pub const PUT: [(usize, P2); 11] = [
        (G, [52.0, 160.0]),
        (N, [44.0, 145.0]),
        (PRN, [72.0, 105.0]),
        (SN, [52.0, 98.0]),
        (LS, [54.0, 82.0]),
        (STO, [48.0, 75.0]),
        (LI, [55.0, 65.0]),
        (SI, [45.0, 52.0]),
        (PG, [52.0, 38.0]),
        (ME, [32.0, 22.0]),
        (C, [-10.0, 28.0]),
    ];

    pub fn face_profile(nose: bool) -> Vec<P2> {
        let mut p = vec![[-20.0, 240.0], [40.0, 200.0]];
        for (k, q) in PUT {
            if !nose && (k == PRN || k == N || k == SN) {
                continue;
            }
            p.push(q);
        }
        p.extend([[5.0, 0.0], [-60.0, 0.0], [-70.0, 60.0], [-100.0, 150.0], [-100.0, 240.0]]);
        p
    }

    fn read_of(fig: &Figure) -> Face {
        read(fig, 0.0, 0.24)
    }

    const ROUND: f64 = 60.0;
    fn round(x: f64) -> f64 {
        ROUND - (ROUND * ROUND - x * x).sqrt()
    }

    #[test]
    fn every_point_is_found_where_it_was_put() {
        for (name, f) in [("round", &round as &dyn Fn(f64) -> f64), ("flat", &|_| 0.0)] {
            let face = read_of(&extruded(&face_profile(true), 45.0, 0.5, f));
            assert!(face.points.missing.is_empty(), "{name}: {:?}", face.points.missing);
            for (k, want) in PUT {
                let got = face.point(k).unwrap_or_else(|| panic!("{name}: {} not found", POINTS[k].1));
                let off = (mm(got[0]) - want[0]).hypot(mm(got[1]) - want[1]);
                assert!(off < 1.0, "{name}: {} at {:?}, put at {want:?} ({off:.2} mm off)", POINTS[k].1, [mm(got[0]), mm(got[1])]);
            }
            assert!(face.notes.is_empty(), "{name}: {:?}", face.notes);
        }
    }

    fn value(face: &Face, name: &str) -> f64 {
        face.measures.iter().find(|m| m.name.starts_with(name)).unwrap_or_else(|| panic!("no measure {name}")).value.unwrap_or_else(|| panic!("{name} not read"))
    }

    /// The angle (deg) at `b` between `a` and `c`, millimetres, worked here apart from the code.
    fn ang(a: P2, b: P2, c: P2) -> f64 {
        let (u, v) = ([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]]);
        ((u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1]))).acos().to_degrees()
    }

    #[test]
    fn each_measure_reads_what_the_construction_gives() {
        let face = read_of(&extruded(&face_profile(true), 45.0, 0.5, &round));
        // The expected values are worked from the points the board found, not from the corners
        // they were put at: the outline is smoothed over +-0.5 mm on a 0.2 mm grid, which rounds
        // each corner of this polygon and moves its point up to 0.7 mm along a steep side (the
        // test above holds every point within 1 mm), and an angle with a 17 mm arm moves 2 deg
        // with it. What this test holds is each measure's arithmetic, worked here apart from it.
        let p = |k: usize| face.point(k).map(|q| [mm(q[0]), mm(q[1])]).unwrap();
        let (g, n, tip, sn, ls, sto, li, si, pg, me, c) = (p(G), p(N), p(PRN), p(SN), p(LS), p(STO), p(LI), p(SI), p(PG), p(ME), p(C));
        let put_at = |k: usize| PUT.iter().find(|q| q.0 == k).unwrap().1;
        let len = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
        let near = |name: &str, want: f64, tol: f64| {
            let got = value(&face, name);
            assert!((got - want).abs() <= tol, "{name}: {got:.3}, the found points give {want:.3}");
        };
        near("angle at the nasion", ang(g, n, tip), 0.01);
        near("nose's length", len(n, tip), 0.01);
        near("nose's height", len(n, sn), 0.01);
        near("tip's projection", len(sn, tip), 0.01);
        let before = |q: P2, a: P2, b: P2| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let mut nn = [d[1], -d[0]];
            if nn[0] < 0.0 {
                nn = [-nn[0], -nn[1]];
            }
            ((q[0] - a[0]) * nn[0] + (q[1] - a[1]) * nn[1]) / nn[0].hypot(nn[1])
        };
        near("tip before the line nasion-subnasale", before(tip, n, sn), 0.01);
        // The columella's direction is fitted to the outline 2 to 6 mm from subnasale, which here is
        // the edge from the tip's corner to subnasale's: the edge as it was put, from the found
        // subnasale, to within the fit's degree.
        let edge = [put_at(PRN)[0] - put_at(SN)[0], put_at(PRN)[1] - put_at(SN)[1]];
        near("angle under the nose", ang([sn[0] + edge[0], sn[1] + edge[1]], sn, ls), 1.0);
        near("upper lip's height", len(sn, sto), 0.01);
        near("upper lip's red height", len(ls, sto), 0.01);
        near("lower lip's red height", len(sto, li), 0.01);
        near("upper lip before the line tip-pogonion", before(ls, tip, pg), 0.01);
        near("lower lip before the line tip-pogonion", before(li, tip, pg), 0.01);
        near("upper lip before the line subnasale-pogonion", before(ls, sn, pg), 0.01);
        near("lower lip before the line subnasale-pogonion", before(li, sn, pg), 0.01);
        near("angle of the groove", ang(li, si, pg), 0.01);
        near("groove's depth", -before(si, li, pg), 0.01);
        near("chin before the plumb line through subnasale", pg[0] - sn[0], 0.01);
        near("chin before the plumb line through the nasion", pg[0] - n[0], 0.01);
        near("subnasale before the plumb line through glabella", sn[0] - g[0], 0.01);
        near("chin before the plumb line through glabella", pg[0] - g[0], 0.01);
        // Measured on the face's back side: the inner angle where subnasale stands before the line
        // glabella-pogonion, 360 less it where it stands behind (as put, the three are on one plumb
        // line, so the found subnasale may fall either side of it).
        let inner = ang(g, sn, pg);
        near("angle glabella, subnasale, pogonion", if before(sn, g, pg) >= 0.0 { inner } else { 360.0 - inner }, 0.01);
        near("height glabella to subnasale", g[1] - sn[1], 0.01);
        near("height subnasale to menton", sn[1] - me[1], 0.01);
        near("height stomion to menton", sto[1] - me[1], 0.01);
        near("ratio of the heights glabella-subnasale", (g[1] - sn[1]) / (sn[1] - me[1]), 0.001);
        near("ratio of the heights subnasale-stomion", (sn[1] - sto[1]) / (sto[1] - me[1]), 0.001);
        near("angle under the chin", ang(pg, me, c), 0.01);
        // And the found points give the construction's measures to within what the point test
        // allows: the nose's length within 1.5 mm (two points each within 1 mm, about 0.7 here).
        assert!((value(&face, "nose's length") - len(put_at(N), put_at(PRN))).abs() < 1.5);
        // Across: a round section of radius 60 mm everywhere, so a level cut loses f(x) to the side
        // and its halves meet at 180.
        for name in ["the upper lip's front", "stomion", "the lower lip's front", "pogonion"] {
            near(&format!("level through {name}: depth lost 10"), round(10.0), 0.05);
            near(&format!("level through {name}: depth lost 20"), round(20.0), 0.05);
            near(&format!("level through {name}: angle of the halves"), 180.0, 1.0);
        }
        // The ridge, cut square to the line nasion-tip: the round section is seen scaled by the
        // cosine between the section's forward axis and +z, o_z, along its depth (the surface is
        // the profile line moved back by f(x) along z).
        let d = [tip[0] - n[0], tip[1] - n[1]];
        let oz = d[1].abs() / d[0].hypot(d[1]);
        for t in STATIONS {
            for depth in [2.0, 4.0] {
                let dd = depth / oz;
                let want = (2.0 * ROUND * dd - dd * dd).sqrt();
                near(&format!("nose's ridge at {t:.1}: half-breadth {depth:.0}"), want, 0.1);
            }
            near(&format!("nose's ridge at {t:.1}: angle of the halves"), 180.0, 1.0);
        }
        // The base has no wings: no groove, no breadth.
        assert!(face.measures.iter().find(|m| m.name.starts_with("nose's breadth")).unwrap().value.is_none());
    }

    #[test]
    fn a_roof_reads_its_angle_and_a_round_chin_reads_180() {
        let tan15 = 15f64.to_radians().tan();
        let roof = read_of(&extruded(&face_profile(true), 45.0, 0.5, &|x: f64| x.abs() * tan15));
        assert!(roof.points.missing.is_empty(), "{:?}", roof.points.missing);
        for name in ["the upper lip's front", "the lower lip's front", "pogonion"] {
            let got = value(&roof, &format!("level through {name}: angle of the halves"));
            assert!((got - 150.0).abs() < 1.0, "{name}: {got}");
        }
        // Square to the ridge the roof is seen at the slope tan 15 times o_z.
        let p = |k: usize| PUT.iter().find(|q| q.0 == k).unwrap().1;
        let d = [p(PRN)[0] - p(N)[0], p(PRN)[1] - p(N)[1]];
        let oz = d[1].abs() / d[0].hypot(d[1]);
        let want = 180.0 - 2.0 * (oz * tan15).atan().to_degrees();
        let got = value(&roof, "nose's ridge at 0.5: angle of the halves");
        assert!((got - want).abs() < 1.0, "ridge {got}, want {want}");
        let smooth = read_of(&extruded(&face_profile(true), 45.0, 0.5, &round));
        let got = value(&smooth, "level through pogonion: angle of the halves");
        assert!((got - 180.0).abs() < 1.0, "round chin {got}");
        // A lopsided roof, 15 deg to the left (+x) and 30 to the right: the halves meet at
        // 180 - 15 - 30 = 135, read from both sides (either side alone gives 150 or 120).
        let tan30 = 30f64.to_radians().tan();
        let lopsided = read_of(&extruded(&face_profile(true), 45.0, 0.5, &|x: f64| if x > 0.0 { x * tan15 } else { -x * tan30 }));
        let got = value(&lopsided, "level through pogonion: angle of the halves");
        assert!((got - 135.0).abs() < 1.0, "lopsided chin {got}");
    }

    #[test]
    fn a_face_with_no_nose_has_no_tip_and_no_measure_that_needs_it() {
        let face = read_of(&extruded(&face_profile(false), 45.0, 0.5, &round));
        assert!(face.point(PRN).is_none());
        assert!(face.points.missing.iter().any(|m| m.starts_with("the nose's tip")), "{:?}", face.points.missing);
        for m in &face.measures {
            if m.name.contains("nose") || m.name.contains("nasion") || m.name.contains("tip") {
                assert!(m.value.is_none(), "{} read as {:?}", m.name, m.value);
            }
        }
    }

    /// The test face with `with` in place of the point `k`.
    fn replaced(k: usize, with: &[P2]) -> Vec<P2> {
        let at = PUT.iter().find(|q| q.0 == k).unwrap().1;
        let mut p = face_profile(true);
        let i = p.iter().position(|q| *q == at).unwrap();
        p.splice(i..=i, with.iter().copied());
        p
    }

    #[test]
    fn a_mouths_slit_and_the_pocket_behind_it_are_closed_and_stomion_is_at_its_mouth() {
        // The lips parted by 1.2 mm from depth 48 mm back to 10 mm, a pocket 30 mm tall behind:
        // the slab's outline would follow it in.
        let slit = [[48.0, 75.6], [10.0, 75.6], [10.0, 90.0], [-30.0, 90.0], [-30.0, 60.0], [10.0, 60.0], [10.0, 74.4], [48.0, 74.4]];
        let face = read_of(&extruded(&replaced(STO, &slit), 45.0, 0.5, &round));
        assert!(face.points.missing.is_empty(), "{:?}", face.points.missing);
        assert!(face.outline.iter().all(|q| mm(q[0]) > 40.0 || mm(q[1]) > 100.0 || mm(q[1]) < 60.0), "the outline does not go into the slit");
        let sto = face.point(STO).unwrap();
        let off = (mm(sto[0]) - 48.0).hypot(mm(sto[1]) - 75.0);
        assert!(off < 1.0, "stomion at {:?}, {off:.2} mm from the slit's mouth", [mm(sto[0]), mm(sto[1])]);
        assert_eq!(face.notes.len(), 1, "{:?}", face.notes);
        assert!(face.notes[0].starts_with("a slit closed") && face.notes[0].contains("h 75.0 mm"), "{:?}", face.notes);
        // The mouth's level reads the lips' front, not the pocket's back (-30 mm) a cut at
        // stomion's own height would meet: the frontmost within 2 mm, the upper lip's 2 mm above
        // stomion (h), on the edge (48, 75.6)-(54, 82), or the lower lip's 2 mm below it, on the
        // edge (48, 74.4)-(55, 65); about 49.3 mm for stomion at 75.
        let h = mm(sto[1]);
        let want = (48.0 + 6.0 * (h + 2.0 - 75.6) / 6.4).max(48.0 + 7.0 * (74.4 - (h - 2.0)) / 9.4);
        let mouth = face.across[STATIONS.len() + 2].as_ref().unwrap();
        assert!(mouth.name.starts_with("level through stomion"), "{}", mouth.name);
        assert!((mm(mouth.top.unwrap()) - want).abs() < 0.05, "the mouth's level at the midline: {:?}, want {want:.2}", mouth.top.map(mm));
        // Every other point where it was put.
        for (k, want) in PUT {
            let got = face.point(k).unwrap();
            assert!((mm(got[0]) - want[0]).hypot(mm(got[1]) - want[1]) < 1.0, "{}", POINTS[k].1);
        }
    }

    #[test]
    fn a_chin_that_never_comes_forward_of_the_lower_lip_has_pogonion_at_its_prominence() {
        // The mouth's slit as above, and below the lower lip a chin that only falls back:
        // (50, 48), then its most prominent corner (45, 36), then menton. Against the chord from
        // the lower lip's front (55, 65) to menton (32, 22), the corner stands 4.9 mm forward and
        // (50, 48) 3.6 mm: pogonion is the corner. Against the chord from the lower lip's front to
        // it, (50, 48) stands 0.8 mm forward: there is no groove.
        let slit = [[48.0, 75.6], [10.0, 75.6], [10.0, 90.0], [-30.0, 90.0], [-30.0, 60.0], [10.0, 60.0], [10.0, 74.4], [48.0, 74.4]];
        let mut p = replaced(STO, &slit);
        let si = p.iter().position(|q| *q == [45.0, 52.0]).unwrap();
        p.splice(si..=si + 1, [[50.0, 48.0], [45.0, 36.0]]);
        let face = read_of(&extruded(&p, 45.0, 0.5, &round));
        let at = |k: usize| face.point(k).map(|q| [mm(q[0]), mm(q[1])]);
        let pg = at(PG).unwrap_or_else(|| panic!("{:?}", face.points.missing));
        assert!((pg[0] - 45.0).hypot(pg[1] - 36.0) < 1.0, "pogonion at {pg:?}");
        for (k, want) in [(LS, [54.0, 82.0]), (LI, [55.0, 65.0]), (STO, [48.0, 75.0]), (ME, [32.0, 22.0])] {
            let got = at(k).unwrap();
            assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 1.0, "{} at {got:?}", POINTS[k].1);
        }
        assert!(at(SI).is_none());
        assert!(face.points.missing.iter().any(|m| m.starts_with("the groove above the chin: no concave turn")), "{:?}", face.points.missing);
        // Without the slit the two forward points are not taken for the lips.
        let mut q = face_profile(true);
        let si = q.iter().position(|v| *v == [45.0, 52.0]).unwrap();
        q.splice(si..=si + 1, [[50.0, 48.0], [45.0, 36.0]]);
        let closed = read_of(&extruded(&q, 45.0, 0.5, &round));
        assert!(closed.point(LS).is_none() && closed.point(PG).is_none(), "{:?}", closed.points.at);
    }

    #[test]
    fn a_lower_lip_that_falls_back_to_a_straight_chin_has_the_groove_at_their_junction() {
        // The mouth's slit; below the lower lip's front (55, 65) the lip falls back to its
        // junction with the chin (47, 57), a concave turn of 40.6 deg, and the chin's front runs
        // down to (46.8, 42) before it turns under to menton: no depth comes forward again.
        // Against the chord from the lower lip's front to menton the lip's own roundness at
        // (47, 57) stands forward of the chin's; against the chord from the junction to menton,
        // (46.8, 42) stands 5.7 mm forward: pogonion.
        let slit = [[48.0, 75.6], [10.0, 75.6], [10.0, 90.0], [-30.0, 90.0], [-30.0, 60.0], [10.0, 60.0], [10.0, 74.4], [48.0, 74.4]];
        let mut p = replaced(STO, &slit);
        let si = p.iter().position(|q| *q == [45.0, 52.0]).unwrap();
        p.splice(si..=si + 1, [[47.0, 57.0], [46.8, 42.0]]);
        let face = read_of(&extruded(&p, 45.0, 0.5, &round));
        let at = |k: usize| face.point(k).map(|q| [mm(q[0]), mm(q[1])]).unwrap_or_else(|| panic!("{}: {:?}", POINTS[k].1, face.points.missing));
        for (k, want) in [(LS, [54.0, 82.0]), (STO, [48.0, 75.0]), (LI, [55.0, 65.0]), (SI, [47.0, 57.0]), (PG, [46.8, 42.0]), (ME, [32.0, 22.0])] {
            let got = at(k);
            assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 1.0, "{} at {got:?}, put at {want:?}", POINTS[k].1);
        }
    }

    #[test]
    fn a_chin_that_falls_all_the_way_to_the_throat_has_menton_at_its_corner() {
        // The throat 12 mm below menton: the underside falls from the chin's corner to it.
        let face = read_of(&extruded(&replaced(C, &[[-10.0, 10.0]]), 45.0, 0.5, &round));
        let me = face.point(ME).unwrap_or_else(|| panic!("{:?}", face.points.missing));
        let off = (mm(me[0]) - 32.0).hypot(mm(me[1]) - 22.0);
        assert!(off < 1.0, "menton at {:?}, {off:.2} mm from the corner", [mm(me[0]), mm(me[1])]);
        let c = face.point(C).unwrap();
        assert!((mm(c[0]) + 10.0).hypot(mm(c[1]) - 10.0) < 1.0, "throat at {:?}", [mm(c[0]), mm(c[1])]);
    }

    #[test]
    fn a_circles_radius_is_read_from_its_half_breadths() {
        for r in [3.0, 8.0, 20.0] {
            let w = |d: f64| (2.0f64 * r * d - d * d).sqrt();
            assert!((radius(w(2.0), w(4.0)) - r).abs() < 1e-9, "{r}");
        }
    }

    #[test]
    fn the_breadth_between_two_grooves_is_where_they_are() {
        // A nose 8 mm proud between grooves at -16 and +18 mm, on a flat face.
        let xs: Vec<f64> = (0..=280).map(|k| -0.035 + f64::from(k) * 0.00025).collect();
        let v = xs
            .iter()
            .map(|&x| {
                let e = if x > 0.0 { 0.018 } else { 0.016 };
                Some(if x.abs() < e { 0.008 * (1.0 - (x / e).powi(2)) } else { 0.0 })
            })
            .collect();
        let a = Across { name: "test".to_owned(), xs, v, top: Some(0.008) };
        let b = a.groove_breadth().unwrap();
        assert!((b - 34.0).abs() < 0.5, "{b}");
    }

    #[test]
    fn the_side_curves_are_the_surface_to_each_side_and_their_difference_is_asymmetry() {
        let face = read_of(&extruded(&face_profile(true), 45.0, 0.5, &round));
        // At the height of the forehead's straight stretch (y 180 mm): the profile z there, less f.
        let j = face.fronts.y.iter().position(|y| (mm(*y) - 180.0).abs() < 0.01).unwrap();
        let z0 = mm(face.fronts.mid[j].unwrap());
        for (k, d) in SIDES.iter().enumerate() {
            let folded = mm(face.fronts.folded(k, j).unwrap());
            // Within 2 mm of d: the frontmost is at d - 2 mm.
            let want = z0 - round(mm(*d) - 2.0);
            assert!((folded - want).abs() < 0.01, "{d}: {folded} want {want}");
            let asym = mm(face.fronts.side[k][0][j].unwrap() - face.fronts.side[k][1][j].unwrap());
            assert!(asym.abs() < 1e-6, "{asym}");
        }
        // Pulled back on the left (+x) only: asymmetry shows.
        let lopsided = read_of(&extruded(&face_profile(true), 45.0, 0.5, &|x: f64| if x > 0.0 { round(x) + 0.1 * x } else { round(x) }));
        let a = mm(lopsided.fronts.side[0][0][j].unwrap() - lopsided.fronts.side[0][1][j].unwrap());
        assert!((a + 0.8).abs() < 0.01, "left minus right at 10 mm: {a}");
    }

    /// A synthetic head with a slanted open neck extending 60 mm lower in front (`y = -60 mm`)
    /// than in back (`y = 0 mm`), leaving the bottom 60 mm with only a single front crossing.
    pub(crate) fn slanted_open_neck_head() -> Figure {
        let mut p = face_profile(true);
        // Pull the front-throat bottom vertex down to y = -60 mm while the back stays at y = 0.
        let i_front = p.iter().position(|q| *q == [5.0, 0.0]).unwrap();
        p[i_front] = [5.0, -60.0];
        let mut fig = extruded(&p, 45.0, 0.5, &round);
        // Remove the slanted open-neck strip (triangles whose vertices lie strictly on the open
        // bottom rim y <= 0 spanning front-to-back) so rows in (-60, 0) mm have only 1 crossing.
        fig.tris.retain(|t| {
            let ys = t.map(|v| fig.positions[v as usize][1]);
            let zs = t.map(|v| fig.positions[v as usize][2]);
            let touches_front_tip = ys.iter().any(|&y| y < -0.059);
            let touches_back_rim = zs.iter().any(|&z| z < -0.02);
            !(touches_front_tip && touches_back_rim)
        });
        fig
    }

    #[test]
    fn a_slanted_open_neck_head_stops_at_its_filled_foot_and_finds_glabella() {
        let fig = slanted_open_neck_head();
        // 1. Even with `lo` at the slanted front tip (-60 mm), `outline()` stops at the lowest
        // filled row `r_bot` instead of looping around the back of the skull and collapsing in
        // `close_slits()`.
        let raw_face = read(&fig, -0.06, 0.24);
        assert!(raw_face.points.missing.is_empty(), "{:?}", raw_face.points.missing);
        assert!(raw_face.point(G).is_some(), "glabella must be found");
        for (k, want) in PUT {
            let got = raw_face.point(k).unwrap_or_else(|| panic!("{} not found", POINTS[k].1));
            assert!((mm(got[0]) - want[0]).hypot(mm(got[1]) - want[1]) < 1.0, "{}", POINTS[k].1);
        }
        // 2. `closed_bottom` raises `lo` above the slanted open neck rim (around y = 0 mm) so
        // the profile read has zero neck leaks and finds every point cleanly.
        let lo_closed = closed_bottom(&fig, -0.06, 0.24);
        assert!(lo_closed > -0.005 && lo_closed < 0.005, "lo_closed = {:.4} m", lo_closed);
        let clean = read(&fig, lo_closed, 0.24);
        assert!(clean.points.missing.is_empty(), "{:?}", clean.points.missing);
        assert!(clean.notes.is_empty(), "expected no neck leaks or closed slits: {:?}", clean.notes);
        assert!(clean.point(G).is_some());
    }

    #[test]
    fn close_slits_never_collapses_a_closed_loop_back_to_its_start() {
        // A closed circular outline of circumference ~314 mm (radius 50 mm): its last point sits
        // within 0.25 mm of its first, just as a wrapped Moore trace did on an open-necked head.
        let r = 0.050;
        let m = ((std::f64::consts::TAU * r) / STEP).round() as usize;
        let loop_pts: Vec<P2> = (0..=m)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / m as f64;
                [r * a.sin(), r * a.cos()]
            })
            .collect();
        let (out, closed) = close_slits(&loop_pts);
        assert!(closed.is_empty(), "a closed loop must not be collapsed as a slit: {closed:?}");
        assert_eq!(out.len(), loop_pts.len());
    }
}
