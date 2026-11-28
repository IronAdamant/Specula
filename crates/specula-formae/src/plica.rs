//! A face that points into its solid (a fold, *plica*): what a count of edges does not see.
//!
//! A closed mesh whose faces are wound one way ([`Mesh::validate`]) can still hold a face that
//! points into the solid where the surface passes through itself or folds over onto itself:
//! every edge is still met once each way, and the volume is still positive. [`Mesh::turned_in`]
//! finds such a face by the **winding number** of the mesh (how many times the surface wraps a
//! point: 1 inside the solid, 0 outside) at two points a hair off the face, one in front of it
//! (along its normal) and one behind. A face that points out has 0 in front and 1 behind.
//!
//! The winding number at a point is counted as the signed crossings of the upward vertical ray
//! from it: each face crossed above the point adds the sign of its normal's height (+1 where the
//! ray leaves the solid through it, −1 where it enters). That count is an integer by its making,
//! so the answer is exact wherever each crossing is decided rightly; a crossing is taken only
//! where the point stands more than a tolerance `tol` (a millionth of a millionth of the mesh's
//! size) off every edge of a face it is tested against, seen from above, and off that face's
//! plane. f64 rounding in those two tests is about `1e-16` of the size (a sliver's plane, up to
//! the inverse of its smallest angle times that): four decades under `tol`. A point that comes
//! within `tol` of something is not trusted; the next of a few points inside the face is tried.
//! The two points stand `h` (a thousandth of a millionth of the size, a thousand `tol`s) off the
//! face: nearer than any two points of a raise are kept (the merge distance, five millionths of
//! its plan's size), so no other face passes between a point and its face unless it touches it.
//! A face for which no point gives a trusted answer is reported too (`sure: false`): its points
//! all stand within `tol` of another face, which a well-made solid's do not.
//!
//! Each face is tested at one point (its middle or near it): a face that is only partly folded
//! (a crossing through part of it) is found by the face it crosses into, or not at all; this
//! check sees faces turned in, not every crossing ([`Mesh::self_crossing`] looks for those).
//!
//! The work: the faces cut into triangles ([`Mesh::triangles`]: a fan, or the cap's cutter for a
//! cap), each entered in the cells of a grid over the plan that its box meets, and each test point's cell looked at. Each
//! part is asked of `pace` before it is done ([`Mesh::turned_in_paced`]).

use crate::maths::*;
use crate::mesh::Mesh;

/// A face of a closed mesh that points into its solid ([`Mesh::turned_in`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnedIn {
    /// The face.
    pub face: usize,
    /// The winding number just in front of it (0 for a face that points out).
    pub front: i32,
    /// The winding number just behind it (1 for a face that points out).
    pub back: i32,
    /// Whether the two numbers were decided; `false` where every point tried stood within the
    /// tolerance of another face (the face lies on another), and the numbers are 0.
    pub sure: bool,
}

/// Tests of a point against the fan triangles in a grid over the plan.
struct Rays<'a> {
    pts: &'a [P3],
    tris: Vec<[u32; 3]>,
    /// Each triangle's normal's height (the sign of its turn seen from above).
    up: Vec<f64>,
    lo: [f64; 2],
    cell: [f64; 2],
    g: usize,
    start: Vec<u32>,
    items: Vec<u32>,
    tol: f64,
}

impl Rays<'_> {
    fn cell_of(&self, x: f64, z: f64) -> usize {
        let c = |v: f64, k: usize| (floor((v - self.lo[k]) / self.cell[k]).max(0.0) as usize).min(self.g - 1);
        c(x, 0) * self.g + c(z, 1)
    }

    /// How many triangles the winding number at `q` looks at.
    fn cost(&self, q: P3) -> u64 {
        let c = self.cell_of(q[0], q[2]);
        u64::from(self.start[c + 1] - self.start[c]) + 1
    }

    /// The winding number at `q`, or `None` where `q` is within the tolerance of an edge (seen
    /// from above) or the plane of a triangle it is tested against.
    fn wind(&self, q: P3) -> Option<i32> {
        let c = self.cell_of(q[0], q[2]);
        let mut w = 0;
        for &ti in &self.items[self.start[c] as usize..self.start[c + 1] as usize] {
            crate::ultra::op(1);
            let t = self.tris[ti as usize].map(|v| self.pts[v as usize]);
            let s = if self.up[ti as usize] > 0.0 { 1.0 } else { -1.0 };
            let mut inside = true;
            for k in 0..3 {
                let (u, v) = (t[k], t[(k + 1) % 3]);
                let (ex, ez) = (v[0] - u[0], v[2] - u[2]);
                let el = (ex * ex + ez * ez).sqrt();
                // (The height of a cross product: positive for `q` on the inner side of the edge
                // of a triangle that turns counter-clockwise seen from above.)
                let o = s * (ez * (q[0] - u[0]) - ex * (q[2] - u[2]));
                if el > 0.0 && (o / el).abs() < self.tol {
                    let along = ((q[0] - u[0]) * ex + (q[2] - u[2]) * ez) / (el * el);
                    if (-1e-9..=1.0 + 1e-9).contains(&along) {
                        return None;
                    }
                }
                if o <= 0.0 {
                    inside = false;
                }
            }
            if !inside {
                continue;
            }
            let n = cross3(sub3(t[1], t[0]), sub3(t[2], t[0]));
            let off = dot3(n, sub3(q, t[0])) / len3(n);
            if off.abs() < self.tol {
                return None;
            }
            // (Above the plane is the side its normal's height points to.)
            if off * n[1] < 0.0 {
                w += s as i32;
            }
        }
        Some(w)
    }
}

/// Points inside the face (its corners `c`, its unit normal `nu`), a few, each well inside: for a
/// triangle, its middle and points between it and its corners; for a larger face, the middles of
/// fan triangles and points just inside the middles of edges (a thousandth of the edge in from
/// it), spread round the face, each kept only where the face's own outline wraps it once its way
/// and no edge passes within `tol` of it (a face that does not turn one way round, a dart's cap,
/// has fan triangles that stand outside it).
fn inner_points(c: &[P3], nu: P3, tol: f64, pace: &mut dyn FnMut(u64) -> bool) -> Option<Vec<P3>> {
    let n = c.len();
    if n == 3 {
        let w = [[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], [0.5, 0.25, 0.25], [0.25, 0.5, 0.25], [0.25, 0.25, 0.5], [0.41, 0.35, 0.24], [0.6, 0.3, 0.1]];
        return Some(w.iter().map(|w| [0, 1, 2].map(|k| w[0] * c[0][k] + w[1] * c[1][k] + w[2] * c[2][k])).collect());
    }
    // (At most eight of each kind, spread round the face; each costs a walk of the outline.)
    let mut spread: Vec<usize> = (0..8).map(|k| (k * n) / 8).collect();
    spread.dedup();
    if !pace(16 * n as u64 + 16) {
        return None;
    }
    let mut tries: Vec<P3> = Vec::new();
    for &i in &spread {
        let (a, b) = (c[i], c[(i + 1) % n]);
        let e = sub3(b, a);
        let inward = cross3(nu, e);
        tries.push(add3(scale3(add3(a, b), 0.5), scale3(inward, 1e-3)));
        if (1..n - 1).contains(&i) {
            tries.push([0, 1, 2].map(|k| (c[0][k] + c[i][k] + c[i + 1][k]) / 3.0));
        }
    }
    // The face seen along its normal's greatest axis, turned to wind counter-clockwise.
    let ax = (0..3).max_by(|&a, &b| nu[a].abs().total_cmp(&nu[b].abs())).unwrap_or(1);
    let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
    let sign = if nu[ax] >= 0.0 { 1.0 } else { -1.0 };
    let flat = |p: P3| [p[u], sign * p[v]];
    let q: Vec<[f64; 2]> = c.iter().map(|&p| flat(p)).collect();
    let turn = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let mut out = Vec::new();
    for p in tries {
        crate::ultra::op(n as u64);
        let m = flat(p);
        // The outline's winding number about `m`, refused where an edge passes within `tol`.
        let mut wn = 0i32;
        let mut near = false;
        for j in 0..n {
            let (a, b) = (q[j], q[(j + 1) % n]);
            let el = ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
            let o = turn(a, b, m);
            let along = if el > 0.0 { ((m[0] - a[0]) * (b[0] - a[0]) + (m[1] - a[1]) * (b[1] - a[1])) / (el * el) } else { 0.0 };
            if el > 0.0 && (o / el).abs() < tol && (-1e-9..=1.0 + 1e-9).contains(&along) {
                near = true;
                break;
            }
            if a[1] <= m[1] {
                if b[1] > m[1] && o > 0.0 {
                    wn += 1;
                }
            } else if b[1] <= m[1] && o < 0.0 {
                wn -= 1;
            }
        }
        if !near && wn == 1 {
            out.push(p);
        }
    }
    Some(out)
}

impl Mesh {
    /// The first face found that points into the solid (a fold), if any: see the module's
    /// documentation for the test and why its answer can be trusted. For a closed mesh wound one
    /// way ([`Mesh::validate`]); on another the answer means little.
    pub fn turned_in(&self) -> Option<TurnedIn> {
        self.turned_in_paced(&mut |_| true).flatten()
    }

    /// [`Mesh::turned_in`], asking `pace` before each part of its work for the steps it will take
    /// (the triangles, the grid, each face's points and their cells): `None` where `pace` refused.
    pub(crate) fn turned_in_paced(&self, pace: &mut dyn FnMut(u64) -> bool) -> Option<Option<TurnedIn>> {
        // (A face of four corners or fewer is cut as a fan; a larger one, a cap, by the cap's
        // cutter, charged as the raise charges it: the square of its corners.)
        let corners: u64 = self.faces.iter().map(|f| f.verts.len() as u64).sum();
        let cut: u64 = self.faces.iter().map(|f| f.verts.len() as u64).filter(|&n| n > 4).map(|n| n.saturating_mul(n)).sum();
        if !pace(4 * corners + 4 * self.points.len() as u64 + cut) {
            return None;
        }
        crate::ultra::op(corners + self.points.len() as u64);
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &self.points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.points.is_empty() {
            return Some(None);
        }
        let size = len3(sub3(hi, lo)).max(f64::MIN_POSITIVE);
        let (tol, h) = (1e-12 * size, 1e-9 * size);
        // The faces as triangles (each with its turn seen from above), their boxes in plan. (A fan
        // of a large cap would cross the same rays, but its long triangles would each meet most of
        // the grid's cells.)
        let mut tris: Vec<[u32; 3]> = Vec::new();
        let mut up: Vec<f64> = Vec::new();
        for (_, t) in self.triangles() {
            let [a, b, c] = t.map(|v| self.points[v as usize]);
            let ny = cross3(sub3(b, a), sub3(c, a))[1];
            // (A triangle seen edge-on from above, a wall's, is never crossed by the ray.)
            if ny != 0.0 {
                tris.push(t);
                up.push(ny);
            }
        }
        let g = (ceil(3.0 * (tris.len() as f64).sqrt()) as usize).clamp(1, 2048);
        let cell = [((hi[0] - lo[0]) / g as f64).max(f64::MIN_POSITIVE), ((hi[2] - lo[2]) / g as f64).max(f64::MIN_POSITIVE)];
        let mut rays = Rays { pts: &self.points, tris, up, lo: [lo[0], lo[2]], cell, g, start: vec![0; g * g + 1], items: Vec::new(), tol };
        // The columns of cells (along x) a triangle's box meets, and in each the cells (along z)
        // the triangle itself meets: its part within the column's slab is the convex polygon of
        // its edges clipped to the slab, whose extent in z their clipped ends give. (A cap's long
        // thin triangle meets few of the cells its box does.)
        let columns = |r: &Rays, t: &[u32; 3]| {
            let ps = t.map(|v| r.pts[v as usize]);
            let (x0, x1) = (ps[0][0].min(ps[1][0]).min(ps[2][0]) - tol, ps[0][0].max(ps[1][0]).max(ps[2][0]) + tol);
            let (a, b) = (r.cell_of(x0, 0.0) / r.g, r.cell_of(x1, 0.0) / r.g);
            (ps, a, b)
        };
        let column = |r: &Rays, ps: &[P3; 3], i: usize| -> Option<(usize, usize)> {
            let xa = r.lo[0] + i as f64 * r.cell[0] - tol;
            let xb = r.lo[0] + (i + 1) as f64 * r.cell[0] + tol;
            let (xa, xb) = (if i == 0 { f64::NEG_INFINITY } else { xa }, if i + 1 == r.g { f64::INFINITY } else { xb });
            let (mut zl, mut zh) = (f64::INFINITY, f64::NEG_INFINITY);
            for k in 0..3 {
                let (p, q) = (ps[k], ps[(k + 1) % 3]);
                let dx = q[0] - p[0];
                let (mut t0, mut t1) = (0.0f64, 1.0f64);
                if dx == 0.0 {
                    if p[0] < xa || p[0] > xb {
                        continue;
                    }
                } else {
                    let (ta, tb) = ((xa - p[0]) / dx, (xb - p[0]) / dx);
                    t0 = t0.max(ta.min(tb));
                    t1 = t1.min(ta.max(tb));
                    if t0 > t1 {
                        continue;
                    }
                }
                for tt in [t0, t1] {
                    let z = p[2] + tt * (q[2] - p[2]);
                    zl = zl.min(z);
                    zh = zh.max(z);
                }
            }
            (zl <= zh).then(|| (r.cell_of(r.lo[0], zl - tol) % r.g, r.cell_of(r.lo[0], zh + tol) % r.g))
        };
        // (Each triangle's columns, looked at three times: to count its cells, to number them, to
        // enter it; its cells, twice. Each charged before it is done.)
        let cols: u64 = rays.tris.iter().map(|t| {
            let (_, a, b) = columns(&rays, t);
            (b - a + 1) as u64
        }).sum();
        if !pace(16 * cols) {
            return None;
        }
        crate::ultra::op(cols);
        let mut entries = 0u64;
        for t in &rays.tris {
            let (ps, a, b) = columns(&rays, t);
            for i in a..=b {
                if let Some((j0, j1)) = column(&rays, &ps, i) {
                    entries += (j1 - j0 + 1) as u64;
                }
            }
        }
        if !pace(4 * entries + 2 * (g * g) as u64) {
            return None;
        }
        crate::ultra::op(entries + (g * g) as u64);
        let mut count = vec![0u32; g * g + 1];
        for t in &rays.tris {
            let (ps, a, b) = columns(&rays, t);
            for i in a..=b {
                if let Some((j0, j1)) = column(&rays, &ps, i) {
                    for j in j0..=j1 {
                        count[i * g + j + 1] += 1;
                    }
                }
            }
        }
        let mut run = 0u32;
        for x in count.iter_mut() {
            run += *x;
            *x = run;
        }
        rays.start = count.clone();
        rays.items = vec![0; entries as usize];
        for (ti, t) in rays.tris.iter().enumerate() {
            let (ps, a, b) = columns(&rays, t);
            for i in a..=b {
                if let Some((j0, j1)) = column(&rays, &ps, i) {
                    for j in j0..=j1 {
                        let c = i * g + j;
                        rays.items[count[c] as usize] = ti as u32;
                        count[c] += 1;
                    }
                }
            }
        }
        // Each face: its points, each tried in front and behind until one is decided.
        for (fi, f) in self.faces.iter().enumerate() {
            let c: Vec<P3> = f.verts.iter().map(|&v| self.points[v as usize]).collect();
            let av = self.area_vector(f);
            let al = len3(av);
            if al.is_nan() || al <= 0.0 {
                continue;
            }
            let nu = scale3(av, 1.0 / al);
            let pts = inner_points(&c, nu, tol, pace)?;
            let mut found = None;
            for m in pts {
                let (fr, bk) = (add3(m, scale3(nu, h)), sub3(m, scale3(nu, h)));
                if !pace(rays.cost(fr) + rays.cost(bk)) {
                    return None;
                }
                if let (Some(wf), Some(wb)) = (rays.wind(fr), rays.wind(bk)) {
                    found = Some((wf, wb));
                    break;
                }
            }
            match found {
                Some((0, 1)) => {}
                Some((front, back)) => return Some(Some(TurnedIn { face: fi, front, back, sure: true })),
                None => return Some(Some(TurnedIn { face: fi, front: 0, back: 0, sure: false })),
            }
        }
        Some(None)
    }
}
