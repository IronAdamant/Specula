//! A face that points into its solid (a fold, *plica*): what a count of edges does not see.
//!
//! A closed mesh whose faces are wound one way ([`Mesh::validate`]) can still hold a face that
//! points into the solid where the surface passes through itself or folds over onto itself:
//! every edge is still met once each way, and the volume is still positive. [`Mesh::turned_in`]
//! finds such a face by the **winding number** of the mesh (how many times the surface wraps a
//! point: 1 inside the solid, 0 outside) at a point a hair in front of the face (along its
//! normal). A face that points out has 0 there, and 1 just behind it: the two numbers differ by the
//! face alone (the surface crossed once, against its normal), so only the one in front is counted.
//!
//! The winding number at a point is counted as the signed crossings of the upward vertical ray
//! from it: each face crossed above the point adds the sign of its normal's height (+1 where the
//! ray leaves the solid through it, −1 where it enters). That count is an integer by its making,
//! so the answer is exact wherever each crossing is decided rightly; a crossing is taken only
//! where the point stands more than a tolerance `tol` (a millionth of a millionth of the mesh's
//! size) off every edge of a face it is tested against, seen from above, and off that face's
//! plane. f64 rounding in those two tests is about `1e-16` of the size (a sliver's plane, up to
//! the inverse of its smallest angle times that): four decades under `tol`. A point that comes
//! within `tol` of something is not trusted; the next of several points inside the face is
//! tried. The point stands `h` (a thousandth of a millionth of the size, a thousand `tol`s)
//! off the face: nearer than any two points of a raise are kept (the merge distance, five
//! millionths of its plan's size), so no other face passes between the point, its face and the point just behind unless it
//! touches the face. A face for which no point gives a trusted answer is reported too (`sure: false`):
//! its points all stand within `tol` of another face, which a well-made solid's do not.
//!
//! Each face is tested at one point (near its middle): a face that is only partly folded (a
//! crossing through part of it) is found by the face it crosses into, or not at all; this check
//! sees faces turned in, not every crossing ([`Mesh::self_crossing`] looks for those).
//!
//! The work, each part asked of `pace` before it is done ([`Mesh::turned_in_paced`]): a face of
//! up to four corners, and any face not level, as a fan of triangles (a fan of a planar face
//! crosses a ray, counted with signs, exactly as the face does), each entered in the cells of a
//! grid over the plan that it meets; a level face of more corners (a cap) by its edges, each
//! entered in the columns of the grid it spans: the ray crosses such a face as many times, with
//! signs, as the face's outline winds round the point, counted along a line in the plan (cutting
//! a cap into triangles would cost the square of its corners); each test point's cell and column
//! looked at. Each face's points are made in three stages (the middles of its edges, which decide
//! nearly every face, then points of its fan triangles, then of its ears), each charged and tried
//! before the next is made. Its share of a build: 6.65% of the steps of the 262 builds of the
//! table at 30 cm (details 16 and 64) past their events; 6.1% and 4.8% of the two dearest keys of
//! the review's dump (a superformula of twelve lobes round-bevelled both ways and a spiral band
//! pillowed, at 256), which it had pushed past their budget at 20% and 15% (2026-11-28).

use crate::maths::*;
use crate::mesh::Mesh;

/// A face of a closed mesh that points into its solid ([`Mesh::turned_in`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnedIn {
    /// The face.
    pub face: usize,
    /// The winding number just in front of it (0 for a face that points out).
    pub front: i32,
    /// The winding number just behind it (1 for a face that points out): the number in front
    /// and one, the face crossed once.
    pub back: i32,
    /// Whether the two numbers were decided; `false` where every point tried stood within the
    /// tolerance of another face (the face lies on another), and the numbers are 0.
    pub sure: bool,
}

/// Tests of a point against the fans' triangles in a grid over the plan, and the level caps'
/// edges in its columns.
struct Rays<'a> {
    pts: &'a [P3],
    tris: Vec<[u32; 3]>,
    /// Each triangle's normal's height (the sign of its turn seen from above).
    up: Vec<f64>,
    /// The level caps' edges, each in its face's order.
    edges: Vec<[u32; 2]>,
    lo: [f64; 2],
    cell: [f64; 2],
    g: usize,
    start: Vec<u32>,
    items: Vec<u32>,
    estart: Vec<u32>,
    eitems: Vec<u32>,
    tol: f64,
}

/// `(b − a) × (p − a)` in the plan's own turn (z, then x): positive where `p` is to the left of
/// `a b` as a face whose normal points up turns.
fn turn_zx(a: P3, b: P3, p: P3) -> f64 {
    (b[2] - a[2]) * (p[0] - a[0]) - (b[0] - a[0]) * (p[2] - a[2])
}

/// Whether `p` is within `tol` of the segment `a b` seen from above.
fn near_zx(a: P3, b: P3, p: P3, tol: f64) -> bool {
    let (ex, ez) = (b[0] - a[0], b[2] - a[2]);
    let el = (ex * ex + ez * ez).sqrt();
    if el == 0.0 {
        return false;
    }
    let along = ((p[0] - a[0]) * ex + (p[2] - a[2]) * ez) / (el * el);
    (turn_zx(a, b, p) / el).abs() < tol && (-1e-9..=1.0 + 1e-9).contains(&along)
}

impl Rays<'_> {
    fn column_of(&self, x: f64) -> usize {
        (floor((x - self.lo[0]) / self.cell[0]).max(0.0) as usize).min(self.g - 1)
    }

    fn cell_of(&self, x: f64, z: f64) -> usize {
        let r = (floor((z - self.lo[1]) / self.cell[1]).max(0.0) as usize).min(self.g - 1);
        self.column_of(x) * self.g + r
    }

    /// How many triangles and edges the winding number at `q` looks at.
    fn cost(&self, q: P3) -> u64 {
        let (c, i) = (self.cell_of(q[0], q[2]), self.column_of(q[0]));
        u64::from(self.start[c + 1] - self.start[c]) + u64::from(self.estart[i + 1] - self.estart[i]) + 1
    }

    /// The winding number at `q`, or `None` where `q` is within the tolerance of an edge (seen
    /// from above) or the plane of a face it is tested against.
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
                if near_zx(u, v, q, self.tol) {
                    return None;
                }
                if s * turn_zx(u, v, q) <= 0.0 {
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
        // The level caps above `q`: each edge that crosses the line through `q` along z, beyond
        // `q`, counted as the outline's winding number about `q` counts it (upward +1 where `q`
        // is on its left, downward −1 where on its right).
        let i = self.column_of(q[0]);
        for &ei in &self.eitems[self.estart[i] as usize..self.estart[i + 1] as usize] {
            crate::ultra::op(1);
            let [a, b] = self.edges[ei as usize].map(|v| self.pts[v as usize]);
            if near_zx(a, b, q, self.tol) {
                return None;
            }
            let o = turn_zx(a, b, q);
            let k = if a[0] <= q[0] {
                i32::from(b[0] > q[0] && o > 0.0)
            } else {
                -i32::from(b[0] <= q[0] && o < 0.0)
            };
            if k != 0 {
                if (a[1] - q[1]).abs() < self.tol {
                    return None;
                }
                if a[1] > q[1] {
                    w += k;
                }
            }
        }
        Some(w)
    }
}

/// Points inside the face (its corners `c`, its unit normal `nu`), several, each well inside:
/// points of fan triangles spread round the face (each triangle's middle and five points between
/// it and its corners: a symmetric face puts a middle on another face's edge) and points just
/// inside the middles of edges (a thousandth of the edge in from it), each kept only where the
/// face's own outline wraps it once its way and no edge passes within `tol` of it (a face that does
/// not turn one way round, a dart's cap, has fan triangles that stand outside it).
fn inner_points(c: &[P3], nu: P3, tol: f64, stage: usize, pace: &mut dyn FnMut(u64) -> bool) -> Option<Vec<P3>> {
    let n = c.len();
    const W: [[f64; 3]; 6] = [[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], [0.5, 0.25, 0.25], [0.25, 0.5, 0.25], [0.25, 0.25, 0.5], [0.41, 0.35, 0.24], [0.6, 0.3, 0.1]];
    let mix = |a: P3, b: P3, d: P3, w: [f64; 3]| [0, 1, 2].map(|k| w[0] * a[k] + w[1] * b[k] + w[2] * d[k]);
    if n == 3 {
        return Some(if stage == 0 { W.iter().map(|&w| mix(c[0], c[1], c[2], w)).collect() } else { Vec::new() });
    }
    // The face seen along its normal's greatest axis, turned to wind counter-clockwise.
    let ax = (0..3).max_by(|&a, &b| nu[a].abs().total_cmp(&nu[b].abs())).unwrap_or(1);
    let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
    let sign = if nu[ax] >= 0.0 { 1.0 } else { -1.0 };
    let flat = |p: P3| [p[u], sign * p[v]];
    let q: Vec<[f64; 2]> = c.iter().map(|&p| flat(p)).collect();
    let turn = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    // (Eight corners, edges and fan triangles at most, spread round the face; every corner of a face
    // of up to eight. Each ear looked for, and each point tried, costs a walk of the outline.)
    let mut spread: Vec<usize> = (0..8).map(|k| (k * n) / 8).collect();
    spread.dedup();
    // (Asked in three stages, each charged before its work and tried before the next is made:
    // the edges' middles, which decide nearly every face; the fan triangles' points; the ears'.
    // Until 2026-11-28 all three were made and charged at once, 128 steps a corner.)
    let per = [1 + n as u64, 1 + 6 * n as u64, 1 + 7 * n as u64][stage.min(2)];
    if stage > 2 || !pace(per * spread.len() as u64) {
        return if stage > 2 { Some(Vec::new()) } else { None };
    }
    let mut tries: Vec<P3> = Vec::new();
    for &i in &spread {
        let (a, b) = (c[i], c[(i + 1) % n]);
        if stage == 0 {
            tries.push(add3(scale3(add3(a, b), 0.5), scale3(cross3(nu, sub3(b, a)), 1e-3)));
            continue;
        }
        if stage == 1 {
            if (1..n - 1).contains(&i) {
                tries.extend(W.iter().map(|&w| mix(c[0], c[i], c[i + 1], w)));
            }
            continue;
        }
        crate::ultra::op(n as u64);
        // An ear at the corner: it turns the face's way and no other corner stands in it.
        let (p, x, nx) = ((i + n - 1) % n, i, (i + 1) % n);
        let ear = turn(q[p], q[x], q[nx]) > 0.0
            && (0..n).all(|j| j == p || j == x || j == nx || !(turn(q[p], q[x], q[j]) >= 0.0 && turn(q[x], q[nx], q[j]) >= 0.0 && turn(q[nx], q[p], q[j]) >= 0.0));
        if ear {
            tries.extend(W.iter().map(|&w| mix(c[p], c[x], c[nx], w)));
        }
    }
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
        #[cfg(test)]
        let _scope = crate::ultra::ops::Scope::enter();
        self.turned_in_paced(&mut |_| true).flatten()
    }

    /// [`Mesh::turned_in`], asking `pace` before each part of its work for the steps it will take
    /// (the fans and edges, the grid, each face's points and their cells): `None` where `pace`
    /// refused.
    pub(crate) fn turned_in_paced(&self, pace: &mut dyn FnMut(u64) -> bool) -> Option<Option<TurnedIn>> {
        let corners: u64 = self.faces.iter().map(|f| f.verts.len() as u64).sum();
        // (Each corner looked at twice, for the fans and for each face's normal; each point once,
        // for the bounds.)
        if !pace(2 * corners + self.points.len() as u64) {
            return None;
        }
        crate::ultra::op(2 * corners + self.points.len() as u64);
        if self.points.is_empty() {
            return Some(None);
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &self.points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let size = len3(sub3(hi, lo)).max(f64::MIN_POSITIVE);
        let (tol, h) = (1e-12 * size, 1e-9 * size);
        // The faces as fans (each triangle with its turn seen from above), or, a level face of
        // more than four corners, as its edges.
        let (mut tris, mut up, mut edges) = (Vec::new(), Vec::new(), Vec::new());
        for f in &self.faces {
            let v = &f.verts;
            let y0 = self.points[v[0] as usize][1];
            if v.len() > 4 && v.iter().all(|&i| self.points[i as usize][1] == y0) {
                edges.extend((0..v.len()).map(|i| [v[i], v[(i + 1) % v.len()]]));
                continue;
            }
            for i in 1..v.len().saturating_sub(1) {
                let t = [v[0], v[i], v[i + 1]];
                let [a, b, c] = t.map(|k| self.points[k as usize]);
                let ny = cross3(sub3(b, a), sub3(c, a))[1];
                // (A triangle seen edge-on from above, a wall's, is never crossed by the ray.)
                if ny != 0.0 {
                    tris.push(t);
                    up.push(ny);
                }
            }
        }
        let g = (ceil(3.0 * ((tris.len() + edges.len()) as f64).sqrt()) as usize).clamp(1, 2048);
        let cell = [((hi[0] - lo[0]) / g as f64).max(f64::MIN_POSITIVE), ((hi[2] - lo[2]) / g as f64).max(f64::MIN_POSITIVE)];
        let mut rays = Rays { pts: &self.points, tris, up, edges, lo: [lo[0], lo[2]], cell, g, start: Vec::new(), items: Vec::new(), estart: Vec::new(), eitems: Vec::new(), tol };
        // The columns of cells (along x) a triangle's box meets, and in each the cells (along z)
        // the triangle itself meets: its part within the column's slab is the convex polygon of
        // its edges clipped to the slab, whose extent in z their clipped ends give. (A long thin
        // triangle meets few of the cells its box does.)
        let columns = |r: &Rays, t: &[u32; 3]| {
            let ps = t.map(|v| r.pts[v as usize]);
            let (x0, x1) = (ps[0][0].min(ps[1][0]).min(ps[2][0]) - tol, ps[0][0].max(ps[1][0]).max(ps[2][0]) + tol);
            (ps, r.column_of(x0), r.column_of(x1))
        };
        let column = |r: &Rays, ps: &[P3; 3], i: usize| -> Option<(usize, usize)> {
            let xa = if i == 0 { f64::NEG_INFINITY } else { r.lo[0] + i as f64 * r.cell[0] - tol };
            let xb = if i + 1 == r.g { f64::INFINITY } else { r.lo[0] + (i + 1) as f64 * r.cell[0] + tol };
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
        let span = |r: &Rays, e: &[u32; 2]| {
            let (a, b) = (r.pts[e[0] as usize][0], r.pts[e[1] as usize][0]);
            (r.column_of(a.min(b) - tol), r.column_of(a.max(b) + tol))
        };
        // Each triangle's and edge's columns, from its box (one look each); then each triangle
        // clipped to each of its columns once, the cells it meets there kept; then each cell entry
        // counted and placed, each cell's start summed, each edge entered in its columns. Each
        // part charged before it is done. (Until 2026-11-28 each triangle's columns were clipped
        // three times and the charge was sixteen steps a column: the check cost a fifth of the
        // dearest builds and refused two that had built.)
        if !pace((rays.tris.len() + rays.edges.len()) as u64) {
            return None;
        }
        crate::ultra::op((rays.tris.len() + rays.edges.len()) as u64);
        let ranges: Vec<(usize, usize)> = rays.tris.iter().map(|t| {
            let (_, a, b) = columns(&rays, t);
            (a, b)
        }).collect();
        let cols: u64 = ranges.iter().map(|&(a, b)| (b - a + 1) as u64).sum();
        let ecols: u64 = rays.edges.iter().map(|e| {
            let (a, b) = span(&rays, e);
            (b - a + 1) as u64
        }).sum();
        if !pace(cols) {
            return None;
        }
        crate::ultra::op(cols);
        // (A triangle's run of cells in one column: its first cell and how many.)
        let mut runs: Vec<(u32, u32, u32)> = Vec::with_capacity(cols as usize);
        let mut entries = 0u64;
        for (ti, (t, &(a, b))) in rays.tris.iter().zip(&ranges).enumerate() {
            let ps = t.map(|v| rays.pts[v as usize]);
            for i in a..=b {
                if let Some((j0, j1)) = column(&rays, &ps, i) {
                    runs.push((ti as u32, (i * g + j0) as u32, (j1 - j0 + 1) as u32));
                    entries += (j1 - j0 + 1) as u64;
                }
            }
        }
        if !pace(2 * entries + (g * g) as u64 + 2 * ecols) {
            return None;
        }
        crate::ultra::op(2 * entries + (g * g) as u64 + 2 * ecols);
        let mut count = vec![0u32; g * g + 1];
        let mut ecount = vec![0u32; g + 1];
        for &(_, c0, n) in &runs {
            for c in c0..c0 + n {
                count[c as usize + 1] += 1;
            }
        }
        for e in &rays.edges {
            let (a, b) = span(&rays, e);
            for i in a..=b {
                ecount[i + 1] += 1;
            }
        }
        for c in [&mut count, &mut ecount] {
            let mut run = 0u32;
            for x in c.iter_mut() {
                run += *x;
                *x = run;
            }
        }
        rays.start = count.clone();
        rays.estart = ecount.clone();
        rays.items = vec![0; count[g * g] as usize];
        rays.eitems = vec![0; ecount[g] as usize];
        for &(ti, c0, n) in &runs {
            for c in c0 as usize..(c0 + n) as usize {
                rays.items[count[c] as usize] = ti;
                count[c] += 1;
            }
        }
        drop(runs);
        for (ei, e) in rays.edges.iter().enumerate() {
            let (a, b) = span(&rays, e);
            for i in a..=b {
                rays.eitems[ecount[i] as usize] = ei as u32;
                ecount[i] += 1;
            }
        }
        // Each face: its points, each tried just in front of it until one is decided. (The point
        // just behind is not counted: the two stand `h` apart across the face and no other face
        // passes between them, so the number behind is the number in front and one more. Until
        // 2026-11-28 both were counted, which doubled the check's dearest part and told nothing
        // more.)
        for (fi, f) in self.faces.iter().enumerate() {
            let c: Vec<P3> = f.verts.iter().map(|&v| self.points[v as usize]).collect();
            let av = self.area_vector(f);
            let al = len3(av);
            if al.is_nan() || al <= 0.0 {
                continue;
            }
            let nu = scale3(av, 1.0 / al);
            let mut found = None;
            'stages: for stage in 0..3 {
                for m in inner_points(&c, nu, tol, stage, pace)? {
                    let fr = add3(m, scale3(nu, h));
                    if !pace(rays.cost(fr)) {
                        return None;
                    }
                    if let Some(wf) = rays.wind(fr) {
                        found = Some(wf);
                        break 'stages;
                    }
                }
            }
            match found {
                Some(0) => {}
                Some(front) => return Some(Some(TurnedIn { face: fi, front, back: front + 1, sure: true })),
                None => return Some(Some(TurnedIn { face: fi, front: 0, back: 0, sure: false })),
            }
        }
        Some(None)
    }
}
