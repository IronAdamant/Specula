//! The nearest point of a triangle surface (FORM_MEND_CAPUT C.2: "every distance from here on is
//! to this surface"): a uniform grid of cells over the triangles' boxes, searched in growing
//! shells until no nearer cell is left.

use std::collections::BTreeMap;

use super::textura::{add, dot, scale, sub, V3};

/// The nearest point on the triangle `(a, b, c)` to `p`, and its weights on the three corners
/// (Ericson, "Real-Time Collision Detection", 5.1.5).
pub fn on_triangle(p: V3, a: V3, b: V3, c: V3) -> (V3, [f64; 3]) {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, scale(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, scale(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, scale(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (add(a, add(scale(ab, v), scale(ac, w))), [1.0 - v - w, v, w])
}

/// Where a query landed.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub d: f64,
    pub p: V3,
    pub tri: usize,
    pub w: [f64; 3],
}

/// A triangle surface with its grid.
pub struct Near {
    pub pos: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
    lo: V3,
    cell: f64,
    cells: BTreeMap<[i32; 3], Vec<u32>>,
    span: [i32; 3],
}

impl Near {
    pub fn new(pos: &[V3], tris: &[[u32; 3]], cell: f64) -> Near {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for t in tris {
            for &v in t {
                for k in 0..3 {
                    lo[k] = lo[k].min(pos[v as usize][k]);
                    hi[k] = hi[k].max(pos[v as usize][k]);
                }
            }
        }
        let key = |p: V3, lo: V3| -> [i32; 3] { [0, 1, 2].map(|k| ((p[k] - lo[k]) / cell).floor() as i32) };
        let mut cells: BTreeMap<[i32; 3], Vec<u32>> = BTreeMap::new();
        for (ti, t) in tris.iter().enumerate() {
            let ps = t.map(|v| pos[v as usize]);
            let (mut a, mut b) = (ps[0], ps[0]);
            for p in &ps[1..] {
                for k in 0..3 {
                    a[k] = a[k].min(p[k]);
                    b[k] = b[k].max(p[k]);
                }
            }
            let (ka, kb) = (key(a, lo), key(b, lo));
            for i in ka[0]..=kb[0] {
                for j in ka[1]..=kb[1] {
                    for k in ka[2]..=kb[2] {
                        cells.entry([i, j, k]).or_default().push(ti as u32);
                    }
                }
            }
        }
        let span = if tris.is_empty() { [0; 3] } else { key(hi, lo) };
        Near { pos: pos.to_vec(), tris: tris.to_vec(), lo, cell, cells, span }
    }

    /// The nearest point among the triangles `keep` lets through, no further than `reach`.
    pub fn nearest_where(&self, p: V3, reach: f64, keep: &dyn Fn(usize) -> bool) -> Option<Hit> {
        if self.tris.is_empty() {
            return None;
        }
        let c = [0, 1, 2].map(|k| ((p[k] - self.lo[k]) / self.cell).floor() as i32);
        let mut best: Option<Hit> = None;
        let most = ((reach / self.cell).ceil() as i32 + 1).min(self.span.iter().copied().max().unwrap_or(0) + c.iter().map(|x| x.abs()).max().unwrap_or(0) + 2);
        for r in 0..=most {
            // Every cell of the shell at Chebyshev distance r.
            for i in c[0] - r..=c[0] + r {
                for j in c[1] - r..=c[1] + r {
                    for k in c[2] - r..=c[2] + r {
                        if (i - c[0]).abs().max((j - c[1]).abs()).max((k - c[2]).abs()) != r {
                            continue;
                        }
                        let Some(list) = self.cells.get(&[i, j, k]) else { continue };
                        for &ti in list {
                            let ti = ti as usize;
                            if !keep(ti) {
                                continue;
                            }
                            let t = self.tris[ti];
                            let (q, w) = on_triangle(p, self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]);
                            let d = dot(sub(q, p), sub(q, p)).sqrt();
                            if d <= reach && best.is_none_or(|b| d < b.d || (d == b.d && ti < b.tri)) {
                                best = Some(Hit { d, p: q, tri: ti, w });
                            }
                        }
                    }
                }
            }
            // A cell of the next shell is at least r cells away.
            if best.is_some_and(|b| b.d <= f64::from(r) * self.cell) {
                break;
            }
        }
        best
    }

    pub fn nearest(&self, p: V3, reach: f64) -> Option<Hit> {
        self.nearest_where(p, reach, &|_| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_point_is_found_through_the_grid_as_by_every_triangle() {
        // A bumpy sheet of triangles, and points above, below and off its side.
        let n = 20;
        let mut pos = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                let (x, y) = (i as f64 * 0.01, j as f64 * 0.01);
                pos.push([x, y, 0.003 * (x * 300.0).sin() * (y * 200.0).cos()]);
            }
        }
        let mut tris = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let a = (j * (n + 1) + i) as u32;
                tris.push([a, a + 1, a + n as u32 + 2]);
                tris.push([a, a + n as u32 + 2, a + n as u32 + 1]);
            }
        }
        let near = Near::new(&pos, &tris, 0.013);
        for k in 0..200 {
            let f = k as f64;
            let p = [(f * 0.137).rem_euclid(0.26) - 0.03, (f * 0.071).rem_euclid(0.24) - 0.02, (f * 0.05).sin() * 0.02];
            let brute = tris
                .iter()
                .enumerate()
                .map(|(ti, t)| {
                    let (q, _) = on_triangle(p, pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
                    (dot(sub(q, p), sub(q, p)).sqrt(), ti)
                })
                .fold((f64::MAX, 0), |b, c| if c.0 < b.0 { c } else { b });
            let h = near.nearest(p, 1.0).unwrap();
            assert!((h.d - brute.0).abs() < 1e-15, "{p:?}: {} against {}", h.d, brute.0);
        }
        // Beyond its reach nothing is found.
        assert!(near.nearest([0.1, 0.1, 0.5], 0.1).is_none());
    }
}
