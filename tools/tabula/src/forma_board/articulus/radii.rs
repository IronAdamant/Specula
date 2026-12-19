//! The ball's rays (FORM_MEND_JOINTS J.2): the body's skin as one closed solid, the outside of
//! the union of its meshes, read as a distance from a centre along every direction of a grid.
//!
//! Along the ray from the centre `C`, each crossing of the surface has a sign: +1 where the ray
//! enters (it meets the triangle's outer side), -1 where it leaves. The running count starts
//! from `C`'s winding number, minus the sum of the signs of all the ray's crossings, and `r` is
//! the distance to the first point where the count reaches 0. A mesh that passes through itself
//! (a MakeHuman body: a hanging arm's inner skin inside the trunk) or a closed shell inside the
//! body (an eye) then changes nothing: the first zero is the outside of the union.
//!
//! **One winding number for the centre.** It is a property of the point, so it is taken once,
//! as the value most rays give (the mode); a ray whose own sum differs (a hole in the mesh,
//! crossed far away) is marked `open` and still walked from the centre's number. A centre whose
//! number is not positive lies outside the solid (or the solid is wound inward) and is refused
//! by name.
//!
//! **Crossings at one place are one crossing.** A ray through an edge or a vertex meets every
//! triangle there: hits within a billionth of the figure's size of one another are taken as one
//! place, where the ray enters once if any of them enters and leaves once if any leaves, the
//! entry first (so a ray that touches a fold's edge from either side neither enters nor leaves).
//! The triangle test keeps a margin of 1e-9 in its barycentric coordinates, so a ray through an
//! edge cannot pass between two triangles that share it.

use super::super::sectio::Figure;
use super::super::Refused;

/// The grid's step, degrees (ESTIMATE; T.4: dense first).
pub const STEP_DEG: f64 = 2.5;
/// `lat` from -90 to +90: 73 rows; `lon` from 0 to 357.5: 144 columns.
pub const LATS: usize = 73;
pub const LONS: usize = 144;
/// At this angle (degrees) or more between the ray and the outward normal of the triangle it
/// leaves through, a sample is grazing (ESTIMATE).
pub const GRAZING_DEG: f64 = 75.0;
/// A sample within this share of the limit below it is counted as near the limit.
pub const NEAR_SHARE: f64 = 0.1;

/// The barycentric margin of the triangle test.
const BARY_EPS: f64 = 1e-9;
/// Hits closer than this share of the figure's size (its bounding diagonal) are one place.
const SAME_PLACE: f64 = 1e-9;
/// The most triangles a leaf of the tree holds.
const LEAF: usize = 4;

pub fn lat_deg(i: usize) -> f64 {
    -90.0 + STEP_DEG * i as f64
}

pub fn lon_deg(j: usize) -> f64 {
    STEP_DEG * j as f64
}

/// The sample's index in a table: `lat` rows, each of `LONS` columns.
pub fn at(i: usize, j: usize) -> usize {
    i * LONS + j
}

/// Which side is traced: `e_x` points outward from the midline, +x on the body's left, -x on
/// its right (the right side's table is the left's as seen in a mirror).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn sign(self) -> f64 {
        match self {
            Side::Left => 1.0,
            Side::Right => -1.0,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// The direction at `lat`, `lon` (degrees) on `side`: `lat` above the level plane, `lon` round
/// the vertical from `e_x` (outward, 0) toward `e_z` (forward, 90).
pub fn direction(side: Side, lat: f64, lon: f64) -> [f64; 3] {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    [side.sign() * la.cos() * lo.cos(), la.sin(), la.cos() * lo.sin()]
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

/// A node of the tree: a box and either two children or a run of triangles.
struct Node {
    lo: [f64; 3],
    hi: [f64; 3],
    /// Inner: the two children. Leaf: the first triangle (in `order`) and how many.
    a: u32,
    b: u32,
    leaf: bool,
}

/// The triangles of the union, as one soup, and a tree of boxes over them.
pub struct Soup {
    tris: Vec<[[f64; 3]; 3]>,
    /// Each triangle's outward unit normal (by its winding).
    normals: Vec<[f64; 3]>,
    order: Vec<u32>,
    nodes: Vec<Node>,
    /// The bounding diagonal (metres).
    pub size: f64,
}

/// One crossing of a ray: where (distance along it), entering (+1) or leaving (-1), and the
/// triangle met (the first in order at a place).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub t: f64,
    pub sign: i32,
    pub tri: u32,
}

impl Soup {
    /// The union of `parts`, each a figure's triangles as they are (no area: left out).
    pub fn new(parts: &[&Figure]) -> Soup {
        let mut tris = Vec::new();
        let mut normals = Vec::new();
        for f in parts {
            for t in &f.tris {
                let p = t.map(|i| f.positions[i as usize]);
                let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let len = dot(n, n).sqrt();
                if len > 0.0 && len.is_finite() {
                    tris.push(p);
                    normals.push(n.map(|v| v / len));
                }
            }
        }
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let size = if tris.is_empty() { 0.0 } else { dot(sub(hi, lo), sub(hi, lo)).sqrt() };
        let cent: Vec<[f64; 3]> = tris.iter().map(|t| [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)).collect();
        let mut order: Vec<u32> = (0..tris.len() as u32).collect();
        let mut nodes = Vec::new();
        if !tris.is_empty() {
            build(&mut nodes, &mut order, 0, &tris, &cent, SAME_PLACE * size);
        }
        Soup { tris, normals, order, nodes, size }
    }

    /// The outward unit normal of triangle `k`.
    pub fn normal(&self, k: u32) -> [f64; 3] {
        self.normals[k as usize]
    }

    /// Every crossing of the ray from `o` along `d` (a unit vector), in order, those at one place
    /// taken as one (the module's words).
    pub fn crossings(&self, o: [f64; 3], d: [f64; 3]) -> Vec<Crossing> {
        let mut hits: Vec<Crossing> = Vec::new();
        if self.nodes.is_empty() {
            return hits;
        }
        let inv = d.map(|v| 1.0 / v);
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if !slab(o, d, inv, node.lo, node.hi) {
                continue;
            }
            if node.leaf {
                for &k in &self.order[node.a as usize..(node.a + node.b) as usize] {
                    if let Some((t, sign)) = hit(o, d, &self.tris[k as usize]) {
                        hits.push(Crossing { t, sign, tri: k });
                    }
                }
            } else {
                stack.push(node.b);
                stack.push(node.a);
            }
        }
        hits.sort_by(|a, b| a.t.total_cmp(&b.t).then(b.sign.cmp(&a.sign)).then(a.tri.cmp(&b.tri)));
        let tol = SAME_PLACE * self.size.max(f64::MIN_POSITIVE);
        let mut out = Vec::with_capacity(hits.len());
        let mut i = 0;
        while i < hits.len() {
            let start = hits[i].t;
            let mut j = i;
            while j < hits.len() && hits[j].t - start <= tol {
                j += 1;
            }
            let place = &hits[i..j];
            if let Some(e) = place.iter().find(|h| h.sign > 0) {
                out.push(*e);
            }
            if let Some(l) = place.iter().find(|h| h.sign < 0) {
                out.push(*l);
            }
            i = j;
        }
        out
    }
}

/// Builds the tree over `order` (whose first triangle is the `offset`-th of the whole order);
/// returns the node's index.
fn build(nodes: &mut Vec<Node>, order: &mut [u32], offset: usize, tris: &[[[f64; 3]; 3]], cent: &[[f64; 3]], pad: f64) -> u32 {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let mut clo = [f64::MAX; 3];
    let mut chi = [f64::MIN; 3];
    for &k in order.iter() {
        for p in &tris[k as usize] {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        for a in 0..3 {
            clo[a] = clo[a].min(cent[k as usize][a]);
            chi[a] = chi[a].max(cent[k as usize][a]);
        }
    }
    let me = nodes.len() as u32;
    nodes.push(Node { lo: lo.map(|v| v - pad), hi: hi.map(|v| v + pad), a: offset as u32, b: order.len() as u32, leaf: true });
    if order.len() <= LEAF {
        return me;
    }
    let axis = (0..3).max_by(|&a, &b| (chi[a] - clo[a]).total_cmp(&(chi[b] - clo[b])).then(b.cmp(&a))).unwrap_or(0);
    let mid = order.len() / 2;
    order.select_nth_unstable_by(mid, |&a, &b| cent[a as usize][axis].total_cmp(&cent[b as usize][axis]).then(a.cmp(&b)));
    let (l, r) = order.split_at_mut(mid);
    let left = build(nodes, l, offset, tris, cent, pad);
    let right = build(nodes, r, offset + mid, tris, cent, pad);
    let n = &mut nodes[me as usize];
    (n.a, n.b, n.leaf) = (left, right, false);
    me
}

/// Whether the ray (from `o`, forward only) meets the box.
fn slab(o: [f64; 3], d: [f64; 3], inv: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> bool {
    let (mut t0, mut t1) = (0.0f64, f64::INFINITY);
    for k in 0..3 {
        if d[k] == 0.0 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) * inv[k], (hi[k] - o[k]) * inv[k]);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// The ray's crossing of one triangle (Moller and Trumbore, with the margin [`BARY_EPS`]): its
/// distance and +1 where the ray meets the outer side (enters), -1 where it leaves. A ray in the
/// triangle's plane does not cross it.
fn hit(o: [f64; 3], d: [f64; 3], t: &[[f64; 3]; 3]) -> Option<(f64, i32)> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(d, e2);
    // det = e1 . (d x e2) = -d . (e1 x e2): positive where the ray meets the outer side.
    let det = dot(e1, p);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, p) * inv;
    if !(-BARY_EPS..=1.0 + BARY_EPS).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -BARY_EPS || u + v > 1.0 + BARY_EPS {
        return None;
    }
    let dist = dot(e2, q) * inv;
    (dist > 0.0).then_some((dist, if det > 0.0 { 1 } else { -1 }))
}

/// One sample of the ball, in metres (the tables turn it into shares of stature).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The distance to the first point where the count reaches 0; `None` when that is past the
    /// limit or never (far).
    pub r: Option<f64>,
    /// Where the count first reached 0 even past the limit (`None`: never).
    pub reach: Option<f64>,
    /// Degrees between the ray and the outward normal of the triangle it leaves through
    /// (`NAN` when far).
    pub graze_deg: f64,
    /// The exit point (`NAN` when far).
    pub exit: [f64; 3],
    /// The ray's own sum of signs disagrees with the centre's winding number.
    pub open: bool,
}

/// A sample with no number and no crossing: what a refused ball's table is filled with.
pub const FAR: Sample = Sample { r: None, reach: None, graze_deg: f64::NAN, exit: [f64::NAN; 3], open: false };

/// One joint's ball on one side.
#[derive(Clone, Debug, PartialEq)]
pub struct Ball {
    pub centre: [f64; 3],
    pub side: Side,
    /// The far limit, metres.
    pub limit: f64,
    /// The centre's winding number (the rays' mode) and how many rays gave it.
    pub winding: i32,
    pub agreeing: usize,
    /// `LATS * LONS` samples, `lat` rows from -90 up.
    pub samples: Vec<Sample>,
}

impl Ball {
    pub fn open(&self) -> usize {
        self.samples.iter().filter(|s| s.open).count()
    }
    /// The scale printed beside a table: the median of `r` within 10 degrees of `e_x` (metres;
    /// `None` when none there has a number).
    pub fn scale(&self) -> Option<f64> {
        let mut rs: Vec<f64> = Vec::new();
        for i in 0..LATS {
            for j in 0..LONS {
                let d = direction(Side::Left, lat_deg(i), lon_deg(j));
                if d[0] >= 10f64.to_radians().cos() - 1e-12 {
                    if let Some(r) = self.samples[at(i, j)].r {
                        rs.push(r);
                    }
                }
            }
        }
        median(&mut rs)
    }
}

/// The median (the mean of the middle two of an even count).
pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) * 0.5 })
}

/// Traces the ball about `c` on `side`: every direction of the grid, its `r` (far past `limit`),
/// the grazing angle and the exit point. Refuses a centre whose winding number is not positive.
pub fn ball(soup: &Soup, c: [f64; 3], side: Side, limit: f64) -> Result<Ball, Refused> {
    let rays: Vec<Vec<Crossing>> = (0..LATS * LONS).map(|k| soup.crossings(c, direction(side, lat_deg(k / LONS), lon_deg(k % LONS)))).collect();
    let sums: Vec<i32> = rays.iter().map(|cr| -cr.iter().map(|x| x.sign).sum::<i32>()).collect();
    let mut counts: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
    for &w in &sums {
        *counts.entry(w).or_default() += 1;
    }
    let (winding, agreeing) = counts.iter().map(|(&w, &n)| (w, n)).max_by(|a, b| a.1.cmp(&b.1).then(b.0.abs().cmp(&a.0.abs())).then(b.0.cmp(&a.0))).unwrap_or((0, 0));
    if winding <= 0 {
        return Err(Refused::new(
            "centre_outside_the_solid",
            format!(
                "the centre ({:.4}, {:.4}, {:.4}) has winding number {winding} by {agreeing} of {} rays: it lies outside the solid (or the solid is wound inward)",
                c[0],
                c[1],
                c[2],
                rays.len()
            ),
            &[("winding", f64::from(winding)), ("rays_agreeing", agreeing as f64), ("rays", rays.len() as f64), ("x", c[0]), ("y", c[1]), ("z", c[2])],
        ));
    }
    let samples = rays
        .iter()
        .zip(&sums)
        .enumerate()
        .map(|(k, (cr, &sum))| {
            let d = direction(side, lat_deg(k / LONS), lon_deg(k % LONS));
            let mut count = winding;
            let mut exit = None;
            for x in cr {
                count += x.sign;
                if count == 0 {
                    exit = Some(*x);
                    break;
                }
            }
            let open = sum != winding;
            match exit {
                Some(x) if x.t <= limit => {
                    let n = soup.normal(x.tri);
                    let cos = dot(d, n).clamp(-1.0, 1.0);
                    Sample { r: Some(x.t), reach: Some(x.t), graze_deg: cos.acos().to_degrees(), exit: [0, 1, 2].map(|a| c[a] + x.t * d[a]), open }
                }
                other => Sample { r: None, reach: other.map(|x| x.t), graze_deg: f64::NAN, exit: [f64::NAN; 3], open },
            }
        })
        .collect();
    Ok(Ball { centre: c, side, limit, winding, agreeing, samples })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// A closed surface of revolution about the axis through `o` along the unit `ax` (with `bx`
    /// a unit vector square to it): the profile's points `(along, radius)` from one pole (radius
    /// 0) to the other, `segs` round, wound outward.
    pub fn revolve(fig: &mut Figure, o: [f64; 3], ax: [f64; 3], bx: [f64; 3], profile: &[[f64; 2]], segs: usize) {
        let cx = cross(ax, bx);
        let base = fig.positions.len() as u32;
        let n = profile.len();
        // Pole, rings, pole.
        let place = |a: f64, r: f64, phi: f64| [0, 1, 2].map(|k| o[k] + a * ax[k] + r * (phi.cos() * bx[k] + phi.sin() * cx[k]));
        fig.positions.push(place(profile[0][0], 0.0, 0.0));
        for p in &profile[1..n - 1] {
            for s in 0..segs {
                fig.positions.push(place(p[0], p[1], 2.0 * PI * s as f64 / segs as f64));
            }
        }
        fig.positions.push(place(profile[n - 1][0], 0.0, 0.0));
        let rings = n - 2;
        let ring = |k: usize, s: usize| base + 1 + (k * segs + s % segs) as u32;
        let last = base + 1 + (rings * segs) as u32;
        // Outward for a profile that runs from the pole at the axis's back end (a negative
        // `along`) to its front: the first pole's fan, the bands, the last pole's fan.
        for s in 0..segs {
            fig.tris.push([base, ring(0, s + 1), ring(0, s)]);
            fig.tris.push([last, ring(rings - 1, s), ring(rings - 1, s + 1)]);
        }
        for k in 0..rings - 1 {
            for s in 0..segs {
                fig.tris.push([ring(k, s), ring(k, s + 1), ring(k + 1, s + 1)]);
                fig.tris.push([ring(k, s), ring(k + 1, s + 1), ring(k + 1, s)]);
            }
        }
    }

    /// A sphere about `o` of radius `q`: `segs` round, `segs / 2` from pole to pole, poles on y.
    pub fn sphere(fig: &mut Figure, o: [f64; 3], q: f64, segs: usize) {
        let rings = segs / 2;
        let profile: Vec<[f64; 2]> = (0..=rings).map(|k| {
            let a = -PI / 2.0 + PI * k as f64 / rings as f64;
            [q * a.sin(), q * a.cos()]
        }).collect();
        revolve(fig, o, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], &profile, segs);
    }

    pub fn tri_volume(f: &Figure) -> f64 {
        f.tris.iter().map(|t| {
            let [a, b, c] = t.map(|i| f.positions[i as usize]);
            dot(a, cross(b, c))
        }).sum::<f64>() / 6.0
    }

    fn table(b: &Ball) -> Vec<Option<f64>> {
        b.samples.iter().map(|s| s.r).collect()
    }

    /// The sphere's closed form: from `C`, the step `c` to its centre, radius `q`.
    fn stepped(u: [f64; 3], c: [f64; 3], q: f64) -> f64 {
        let uc = dot(u, c);
        uc + (uc * uc - dot(c, c) + q * q).sqrt()
    }

    const C: [f64; 3] = [0.18, 1.39, 0.02];

    #[test]
    fn the_test_sphere_is_closed_and_wound_outward() {
        let mut f = Figure::default();
        sphere(&mut f, [0.0; 3], 1.0, 256);
        let v = tri_volume(&f);
        assert!((v - 4.0 / 3.0 * PI).abs() < 2e-3 * v, "{v}");
        // Every edge is met by exactly two triangles, once each way round.
        let mut edges: std::collections::BTreeMap<(u32, u32), i32> = std::collections::BTreeMap::new();
        for t in &f.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
        assert!(edges.values().all(|&v| v == 0), "an open or doubled edge");
    }

    #[test]
    fn a_sphere_about_the_centre_reads_its_radius_everywhere() {
        // 288 round and 144 from pole to pole: a vertex every 1.25 degrees, so every other
        // ray of the grid passes through a vertex or along an edge of the mesh.
        let q = 0.07;
        let mut f = Figure::default();
        sphere(&mut f, C, q, 288);
        let soup = Soup::new(&[&f]);
        for side in [Side::Left, Side::Right] {
            let b = ball(&soup, C, side, 0.12 * 1.75).unwrap();
            assert_eq!((b.winding, b.agreeing, b.open()), (1, LATS * LONS, 0));
            for (k, s) in b.samples.iter().enumerate() {
                let r = s.r.unwrap_or_else(|| panic!("sample {k} far"));
                assert!((r - q).abs() <= 2e-4 * q, "sample {k}: {r}");
                assert!(s.graze_deg < 1.0, "sample {k}: {} deg", s.graze_deg);
            }
            assert!((b.scale().unwrap() - q).abs() <= 2e-4 * q);
        }
    }

    #[test]
    fn a_sphere_stepped_from_the_centre_reads_its_closed_form() {
        let q = 0.07;
        let c = [0.012, -0.016, 0.019];
        let mut f = Figure::default();
        sphere(&mut f, [C[0] + c[0], C[1] + c[1], C[2] + c[2]], q, 256);
        let soup = Soup::new(&[&f]);
        let b = ball(&soup, C, Side::Left, 0.2).unwrap();
        for i in 0..LATS {
            for j in 0..LONS {
                let u = direction(Side::Left, lat_deg(i), lon_deg(j));
                let want = stepped(u, c, q);
                let s = b.samples[at(i, j)];
                let r = s.r.unwrap();
                assert!((r - want).abs() <= 2e-4 * q, "lat {} lon {}: {r} vs {want}", lat_deg(i), lon_deg(j));
                for a in 0..3 {
                    assert!((s.exit[a] - (C[a] + r * u[a])).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn a_sphere_stepped_forward_and_up_reads_one_table_on_both_sides_of_a_mirrored_body() {
        // The step: 0.35 q out, at lon 30 (forward) and lat 20 (up), exactly on the grid.
        let q = 0.07;
        let (la, lo) = (20f64.to_radians(), 30f64.to_radians());
        let c = [0.35 * q * la.cos() * lo.cos(), 0.35 * q * la.sin(), 0.35 * q * la.cos() * lo.sin()];
        let left_c = C;
        let right_c = [-C[0], C[1], C[2]];
        // The body: the sphere on the left, and its mirror (x -> -x, winding turned back) on
        // the right.
        let mut f = Figure::default();
        sphere(&mut f, [left_c[0] + c[0], left_c[1] + c[1], left_c[2] + c[2]], q, 256);
        let mut m = Figure { positions: f.positions.iter().map(|p| [-p[0], p[1], p[2]]).collect(), tris: f.tris.iter().map(|t| [t[0], t[2], t[1]]).collect() };
        let shift = f.positions.len() as u32;
        f.positions.append(&mut m.positions);
        f.tris.extend(m.tris.iter().map(|t| t.map(|i| i + shift)));
        let soup = Soup::new(&[&f]);
        let l = ball(&soup, left_c, Side::Left, 0.2).unwrap();
        let r = ball(&soup, right_c, Side::Right, 0.2).unwrap();
        let worst = l.samples.iter().zip(&r.samples).map(|(a, b)| (a.r.unwrap() - b.r.unwrap()).abs()).fold(0.0, f64::max);
        assert!(worst <= 2e-4 * q, "left and right differ by {worst}");
        for b in [&l, &r] {
            let k = (0..LATS * LONS).max_by(|&a, &b2| b.samples[a].r.unwrap().total_cmp(&b.samples[b2].r.unwrap())).unwrap();
            let (lat, lon) = (lat_deg(k / LONS), lon_deg(k % LONS));
            let want_lon = c[2].atan2(c[0]).to_degrees();
            assert!((lon - want_lon).abs() < 1e-9 && (lat - 20.0).abs() < 1e-9, "{:?}: greatest r at lat {lat} lon {lon}, not {want_lon}", b.side);
        }
    }

    /// Two spheres' union along a ray from inside the first, as a closed form: `qa` about `C`,
    /// `qb` about `C + bc`. `None` where the form is ill-conditioned (the ray near the crease or
    /// near grazing the second).
    fn union_form(u: [f64; 3], qa: f64, bc: [f64; 3], qb: f64) -> Option<(f64, f64)> {
        let ub = dot(u, bc);
        let disc = ub * ub - dot(bc, bc) + qb * qb;
        if disc < 0.0 {
            return (disc < -0.01 * qb * qb).then_some((qa, 0.0));
        }
        let (t0, t1) = (ub - disc.sqrt(), ub + disc.sqrt());
        if disc < 0.01 * qb * qb || (t0 - qa).abs() < 0.01 * qa || (t1 - qa).abs() < 0.01 * qa {
            return None;
        }
        if t0 <= qa && t1 > qa {
            let p = [0, 1, 2].map(|k| t1 * u[k] - bc[k]);
            Some((t1, (dot(u, p) / qb).clamp(-1.0, 1.0).acos().to_degrees()))
        } else {
            Some((qa, 0.0))
        }
    }

    /// Two spheres, 512 round (the second is left through at angles up to 84 degrees, where a
    /// facet's depth counts along the ray by one over the cosine).
    fn two_spheres(bc: [f64; 3], qa: f64, qb: f64) -> (Figure, Figure) {
        let (mut a, mut b) = (Figure::default(), Figure::default());
        sphere(&mut a, C, qa, 512);
        sphere(&mut b, [C[0] + bc[0], C[1] + bc[1], C[2] + bc[2]], qb, 512);
        (a, b)
    }

    fn as_one(a: &Figure, b: &Figure) -> Figure {
        let mut f = a.clone();
        let shift = f.positions.len() as u32;
        f.positions.extend_from_slice(&b.positions);
        f.tris.extend(b.tris.iter().map(|t| t.map(|i| i + shift)));
        f
    }

    #[test]
    fn two_spheres_through_one_another_read_their_unions_closed_form_as_two_meshes_and_as_one() {
        let qa = 0.07;
        // The centre inside the first only (winding 1), then inside both (winding 2).
        for (bc, qb, w) in [([0.08, 0.01, 0.0], 0.04, 1), ([0.04, 0.0, 0.01], 0.06, 2)] {
            let (a, b) = two_spheres(bc, qa, qb);
            let one = as_one(&a, &b);
            let two = ball(&Soup::new(&[&a, &b]), C, Side::Left, 0.3).unwrap();
            let single = ball(&Soup::new(&[&one]), C, Side::Left, 0.3).unwrap();
            assert_eq!(two, single);
            assert_eq!(two.winding, w);
            let (mut checked, mut beyond_a) = (0, 0);
            for i in 0..LATS {
                for j in 0..LONS {
                    let u = direction(Side::Left, lat_deg(i), lon_deg(j));
                    let Some((want, _)) = union_form(u, qa, bc, qb) else { continue };
                    let r = two.samples[at(i, j)].r.unwrap();
                    assert!((r - want).abs() <= 2e-4 * if (want - qa).abs() < 1e-12 { qa } else { qb }, "w {w} lat {} lon {}: {r} vs {want}", lat_deg(i), lon_deg(j));
                    checked += 1;
                    beyond_a += usize::from(want > qa * 1.01);
                }
            }
            assert!(checked > LATS * LONS * 9 / 10 && beyond_a > 100, "{checked} checked, {beyond_a} beyond the first sphere");
        }
    }

    #[test]
    fn a_small_closed_shell_inside_changes_no_sample() {
        let q = 0.07;
        let mut body = Figure::default();
        sphere(&mut body, C, q, 256);
        let mut eye = Figure::default();
        sphere(&mut eye, [C[0] + 0.03, C[1] + 0.01, C[2] + 0.02], 0.012, 64);
        let plain = ball(&Soup::new(&[&body]), C, Side::Left, 0.3).unwrap();
        let with = ball(&Soup::new(&[&body, &eye]), C, Side::Left, 0.3).unwrap();
        assert_eq!(table(&plain), table(&with));
        // The shell is met: some rays cross it twice before they leave.
        let soup = Soup::new(&[&body, &eye]);
        let crossed = (0..LATS * LONS).filter(|&k| soup.crossings(C, direction(Side::Left, lat_deg(k / LONS), lon_deg(k % LONS))).len() == 3).count();
        assert!(crossed > 20, "{crossed}");
    }

    #[test]
    fn a_centre_outside_the_solid_is_refused_by_name() {
        let mut f = Figure::default();
        sphere(&mut f, [C[0] + 0.3, C[1], C[2]], 0.07, 64);
        let e = ball(&Soup::new(&[&f]), C, Side::Left, 0.3).unwrap_err();
        assert_eq!(e.code, "centre_outside_the_solid");
        assert_eq!(e.number("winding"), Some(0.0));
        // A solid wound inward gives the centre -1: refused too.
        let mut g = Figure::default();
        sphere(&mut g, C, 0.07, 64);
        for t in &mut g.tris {
            t.swap(1, 2);
        }
        let e = ball(&Soup::new(&[&g]), C, Side::Left, 0.3).unwrap_err();
        assert_eq!((e.code, e.number("winding")), ("centre_outside_the_solid", Some(-1.0)));
    }

    #[test]
    fn a_capsule_along_the_limb_reads_far_along_it() {
        // The centre on the axis of a capsule of radius rho going out and down (lat -55, lon 0),
        // 0.03 behind its upper end's centre; far past `limit`.
        let (rho, len, limit) = (0.045, 0.6, 0.21);
        let ax = direction(Side::Left, -55.0, 0.0);
        let bx = [0.0, 0.0, 1.0];
        let back = 0.03;
        let o = [C[0] - back * ax[0], C[1] - back * ax[1], C[2] - back * ax[2]];
        let mut profile = Vec::new();
        for k in 0..=32 {
            let a = PI / 2.0 * k as f64 / 32.0;
            profile.push([-rho * a.cos(), rho * a.sin()]);
        }
        for k in 1..64 {
            profile.push([len * k as f64 / 64.0, rho]);
        }
        for k in 0..=32 {
            let a = PI / 2.0 * k as f64 / 32.0;
            profile.push([len + rho * a.sin(), rho * a.cos()]);
        }
        let mut f = Figure::default();
        revolve(&mut f, o, ax, bx, &profile, 256);
        let b = ball(&Soup::new(&[&f]), C, Side::Left, limit).unwrap();
        let (mut far, mut near) = (0, 0);
        for i in 0..LATS {
            for j in 0..LONS {
                let u = direction(Side::Left, lat_deg(i), lon_deg(j));
                let cos = dot(u, ax);
                // The wall at rho / sin, the far end's cap beyond the limit, the near cap behind.
                let sin = (1.0 - cos * cos).max(0.0).sqrt();
                let want = if cos >= 0.0 { if sin > 0.0 { rho / sin } else { f64::INFINITY } } else { f64::NAN };
                let s = b.samples[at(i, j)];
                if cos > 0.0 && (want - limit).abs() > 0.05 * limit {
                    assert_eq!(s.r.is_none(), want > limit, "lat {} lon {}: {:?} vs {want}", lat_deg(i), lon_deg(j), s.r);
                    far += usize::from(want > limit);
                    near += usize::from(want <= limit);
                }
            }
        }
        assert!(b.samples[at(14, 0)].r.is_none(), "the sample along the limb is far");
        assert!(far > 10 && near > 1000, "{far} far, {near} not");
    }

    #[test]
    fn a_fold_of_two_spheres_gives_grazing_samples_and_the_count_says_so() {
        // A second sphere whose rim, seen from the centre, lies on the first sphere: the rays
        // near that rim leave the second sphere at a grazing angle.
        let qa = 0.07;
        let (d, qb) = (1.5 * qa, 1.25f64.sqrt() * qa);
        let bc = [d, 0.0, 0.0];
        let (a, b) = two_spheres(bc, qa, qb);
        let ball = ball(&Soup::new(&[&a, &b]), C, Side::Left, 0.3).unwrap();
        let mut grazing = 0;
        for i in 0..LATS {
            for j in 0..LONS {
                let u = direction(Side::Left, lat_deg(i), lon_deg(j));
                let s = ball.samples[at(i, j)];
                grazing += usize::from(s.graze_deg >= GRAZING_DEG);
                if let Some((_, deg)) = union_form(u, qa, bc, qb) {
                    if (deg - GRAZING_DEG).abs() > 2.0 {
                        assert_eq!(s.graze_deg >= GRAZING_DEG, deg >= GRAZING_DEG, "lat {} lon {}: {} vs {deg}", lat_deg(i), lon_deg(j), s.graze_deg);
                    }
                }
            }
        }
        let by_lat = super::super::counts(&super::super::cells(&ball, 1.0), ball.limit).iter().map(|c| c.grazing).sum::<usize>();
        assert!(grazing > 40, "{grazing}");
        assert_eq!(by_lat, grazing);
    }
}
