//! The pelvis's handles (FORM_MEND_RELIEF, the lead's rulings 12 to 17): the monotone cubic each
//! handle follows in height, and the sizes the cage gives after subdivision, read from a patch of
//! its rows as Catmull-Clark subdivides a regular grid.
//!
//! At the pelvis three sizes meet at one level (the hip's breadth, the buttock's depth and the hip's
//! girth). They are held by three numbers of the section there, never by a scale of a ring: the
//! half-breadth, the depth and the fullness between them. Each column of the cage from the waist's
//! row down to the thigh's second ring follows one curve in height through the levels where a size
//! is measured or solved, and the rows between take their places from it, so no ring stands proud
//! of its neighbours (the lip at the leg's root that every picture showed).

use super::{hull_perimeter_2d, D3};

/// The half ring's column count (`0` the front midline, `10` the back midline), as the trunk's.
pub(super) const HALF: usize = 11;

/// The monotone cubic (Fritsch and Carlson's, with the three-point end slopes kept to the data's
/// sign and to three times the end chord) through `(ys[i], vs[i])`, `ys` strictly increasing,
/// read at `y`. Outside the knots it holds the end value. No overshoot: between two knots it lies
/// between their values.
pub(super) fn monotone_cubic(ys: &[f64], vs: &[f64], y: f64) -> f64 {
    let n = ys.len().min(vs.len());
    if n == 0 {
        return 0.0;
    }
    if n == 1 || y <= ys[0] {
        return vs[0];
    }
    if y >= ys[n - 1] {
        return vs[n - 1];
    }
    let h = |i: usize| ys[i + 1] - ys[i];
    let d = |i: usize| (vs[i + 1] - vs[i]) / h(i);
    let edge = |h0: f64, h1: f64, d0: f64, d1: f64| -> f64 {
        let m = ((2.0 * h0 + h1) * d0 - h0 * d1) / (h0 + h1);
        if m * d0 <= 0.0 {
            0.0
        } else if d0 * d1 <= 0.0 && m.abs() > 3.0 * d0.abs() {
            3.0 * d0
        } else {
            m
        }
    };
    let slope = |i: usize| -> f64 {
        if n == 2 {
            d(0)
        } else if i == 0 {
            edge(h(0), h(1), d(0), d(1))
        } else if i == n - 1 {
            edge(h(n - 2), h(n - 3), d(n - 2), d(n - 3))
        } else {
            let (d0, d1) = (d(i - 1), d(i));
            if d0 * d1 <= 0.0 {
                0.0
            } else {
                let (w1, w2) = (2.0 * h(i) + h(i - 1), h(i) + 2.0 * h(i - 1));
                (w1 + w2) / (w1 / d0 + w2 / d1)
            }
        }
    };
    let i = (0..n - 1).find(|&i| y <= ys[i + 1]).unwrap_or(n - 2);
    let hi = h(i);
    let t = (y - ys[i]) / hi;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * vs[i] + (t3 - 2.0 * t2 + t) * hi * slope(i) + (3.0 * t2 - 2.0 * t3) * vs[i + 1] + (t3 - t2) * hi * slope(i + 1)
}

/// The argument in `lo..hi` at which `past` turns true, by halving (`past` false below it and true
/// above). Where it is true or false over the whole range, the end it is nearest.
pub(super) fn bisect(lo: f64, hi: f64, mut past: impl FnMut(f64) -> bool) -> f64 {
    let (mut lo, mut hi) = (lo, hi);
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        if past(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    0.5 * (lo + hi)
}

/// The patch of rows `rows` (bottom up, each the `+X` half ring of [`HALF`] columns) mirrored to a
/// closed ring of 20 and subdivided `levels` times by the cubic B-spline's rule along each direction
/// in turn, which on a regular grid is Catmull-Clark's: up the columns (an open curve, its end rows
/// held: the rows given past the ones read are only there to hold them), then round the rows
/// (closed). Returns the grid, `[row][column]`.
pub(super) fn subdivided(rows: &[[D3; HALF]], levels: u32) -> Vec<Vec<D3>> {
    let mix = |a: D3, b: D3, c: D3| -> D3 { std::array::from_fn(|i| 0.125 * a[i] + 0.75 * b[i] + 0.125 * c[i]) };
    let mid = |a: D3, b: D3| -> D3 { std::array::from_fn(|i| 0.5 * (a[i] + b[i])) };
    let mut g: Vec<Vec<D3>> = rows
        .iter()
        .map(|r| {
            let mut v: Vec<D3> = r.to_vec();
            for k in 1..(HALF - 1) {
                let s = r[HALF - 1 - k];
                v.push([-s[0], s[1], s[2]]);
            }
            v
        })
        .collect();
    for _ in 0..levels {
        let nr = g.len();
        if nr < 2 {
            break;
        }
        let nc = g[0].len();
        let mut up: Vec<Vec<D3>> = Vec::with_capacity(2 * nr - 1);
        for r in 0..nr {
            if r > 0 && r + 1 < nr {
                up.push((0..nc).map(|j| mix(g[r - 1][j], g[r][j], g[r + 1][j])).collect());
            } else {
                up.push(g[r].clone());
            }
            if r + 1 < nr {
                up.push((0..nc).map(|j| mid(g[r][j], g[r + 1][j])).collect());
            }
        }
        g = up
            .into_iter()
            .map(|row| {
                let n = row.len();
                let mut out = Vec::with_capacity(2 * n);
                for j in 0..n {
                    out.push(mix(row[(j + n - 1) % n], row[j], row[(j + 1) % n]));
                    out.push(mid(row[j], row[(j + 1) % n]));
                }
                out
            })
            .collect();
    }
    g
}

/// Where each column of the subdivided grid `g` first crosses the level `y`, going up: `(x, z)`.
/// A column that does not reach it is left out.
pub(super) fn level_cut(g: &[Vec<D3>], y: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    if g.is_empty() {
        return out;
    }
    for j in 0..g[0].len() {
        for r in 0..g.len().saturating_sub(1) {
            let (a, b) = (g[r][j], g[r + 1][j]);
            if (a[1] - y) * (b[1] - y) <= 0.0 && (a[1] - b[1]).abs() > 1e-12 {
                let t = (y - a[1]) / (b[1] - a[1]);
                out.push([a[0] + t * (b[0] - a[0]), a[2] + t * (b[2] - a[2])]);
                break;
            }
        }
    }
    out
}

/// The sizes a tape and a caliper read on the subdivided patch: the girth (the convex tape) and the
/// depth (front to back) at the level `y`, and the most across between the levels `lo` and `hi`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sizes {
    pub girth: f64,
    pub depth: f64,
    pub breadth: f64,
}

/// [`Sizes`] of the patch `rows` after `levels` steps of subdivision.
pub(super) fn sizes(rows: &[[D3; HALF]], levels: u32, y: f64, lo: f64, hi: f64) -> Sizes {
    let g = subdivided(rows, levels);
    let cut = level_cut(&g, y);
    let girth = hull_perimeter_2d(&cut);
    let (zmin, zmax) = cut.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let mut most = 0.0f64;
    for row in &g {
        for p in row {
            if p[1] >= lo && p[1] <= hi {
                most = most.max(p[0].abs());
            }
        }
    }
    for y in [lo, hi] {
        for p in level_cut(&g, y) {
            most = most.max(p[0].abs());
        }
    }
    Sizes { girth, depth: if cut.is_empty() { 0.0 } else { zmax - zmin }, breadth: 2.0 * most }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_monotone_cubic_meets_its_knots_and_never_overshoots() {
        let ys = [0.0, 0.08, 0.10, 0.25, 0.40];
        let vs = [0.10, 0.17, 0.17, 0.12, 0.11];
        for (y, v) in ys.iter().zip(vs) {
            assert!((monotone_cubic(&ys, &vs, *y) - v).abs() < 1e-12);
        }
        for i in 0..ys.len() - 1 {
            let (lo, hi) = (vs[i].min(vs[i + 1]), vs[i].max(vs[i + 1]));
            for s in 1..50 {
                let y = ys[i] + (ys[i + 1] - ys[i]) * s as f64 / 50.0;
                let v = monotone_cubic(&ys, &vs, y);
                assert!(v >= lo - 1e-12 && v <= hi + 1e-12, "overshoot at {y}: {v} outside {lo}..{hi}");
            }
        }
    }

    #[test]
    fn a_straight_tube_keeps_its_rings_in_the_patch() {
        // A cylinder of radius 0.1: subdivision of a 20-gon draws it in by the 20-gon's own factor,
        // the same on every row, and the level cut between rows reads it.
        let rows: Vec<[D3; HALF]> = (0..6)
            .map(|r| std::array::from_fn(|c| {
                let a = (c as f64) * std::f64::consts::PI / 10.0;
                [0.1 * crate::dmath::sin_f64(a), 0.05 * r as f64, 0.1 * crate::dmath::cos_f64(a)]
            }))
            .collect();
        let s1 = sizes(&rows, 1, 0.12, 0.05, 0.20);
        let s2 = sizes(&rows, 2, 0.12, 0.05, 0.20);
        let poly = 20.0 * 2.0 * 0.1 * crate::dmath::sin_f64(std::f64::consts::PI / 20.0);
        assert!(s1.girth < poly && s1.girth > 0.97 * poly, "{s1:?}");
        assert!(s2.girth < s1.girth + 1e-9, "{s1:?} {s2:?}");
        assert!((s1.depth - s1.breadth).abs() < 0.01, "{s1:?}");
    }
}
