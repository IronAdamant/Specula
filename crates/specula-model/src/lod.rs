//! Automatic levels of detail by deterministic Garland-Heckbert Quadric Error Metrics (QEM)
//! edge-collapse simplification, with Rossignac-Borrel vertex clustering kept available as
//! [`cluster`].
//!
//! Each simplifiable part builds symmetric 4×4 plane quadrics (area-weighted, with boundary-edge
//! preservation planes) and collapses minimum-error edges using a totally-ordered priority queue
//! (zero `HashMap`/`HashSet`, `dmath` + IEEE `f64` only). Every candidate collapse is validated
//! on the `f32`-rounded target position against:
//! - the strict manifold link condition (closed watertight shells stay closed and manifold);
//! - zero normal-flip and zero fold-over guards (`dot(n_old, n_new) >= 0.25`, no newly folded fins,
//!   minimum triangle area);
//! - incremental signed-volume and bounds-tolerance preservation.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

use crate::dmath;
use crate::math3::{self, V3};
use crate::mesh::{Bounds, MIN_TRIANGLE_AREA};
use crate::shape::{canon, Rgba, Shape};

/// Clusters `shape` on a grid of `cell` metres anchored at `origin`.
pub fn cluster(shape: &Shape, cell: f32, origin: V3) -> Shape {
    if cell <= 0.0 {
        return shape.clone();
    }
    let inv = 1.0 / cell;
    let mut ids: BTreeMap<[i32; 3], u32> = BTreeMap::new();
    let mut sum: Vec<[f64; 3]> = Vec::new();
    let mut csum: Vec<[f64; 4]> = Vec::new();
    let mut count: Vec<u32> = Vec::new();
    let remap: Vec<u32> = shape
        .positions
        .iter()
        .zip(&shape.colors)
        .map(|(p, c)| {
            let d = math3::sub(*p, origin);
            let key = [dmath::floor(d[0] * inv) as i32, dmath::floor(d[1] * inv) as i32, dmath::floor(d[2] * inv) as i32];
            let id = *ids.entry(key).or_insert_with(|| {
                sum.push([0.0; 3]);
                csum.push([0.0; 4]);
                count.push(0);
                count.len() as u32 - 1
            }) as usize;
            for k in 0..3 {
                sum[id][k] += p[k] as f64;
            }
            for k in 0..4 {
                csum[id][k] += c[k] as f64;
            }
            count[id] += 1;
            id as u32
        })
        .collect();
    let positions: Vec<V3> = sum.iter().zip(&count).map(|(s, &n)| s.map(|v| (v / n as f64) as f32)).collect();
    let colors = csum.iter().zip(&count).map(|(s, &n)| s.map(|v| (v / n as f64) as f32)).collect();
    let mut out = Shape { positions, colors, tris: Vec::new(), tags: Vec::new(), bevel_tint: shape.bevel_tint, owners: Vec::new(), zones: Vec::new() };
    let zoned = shape.zones.len() == shape.tris.len();
    let mut seen: BTreeMap<[u32; 3], ()> = BTreeMap::new();
    for (ti, (t, &tag)) in shape.tris.iter().zip(&shape.tags).enumerate() {
        let m = [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]];
        if m[0] == m[1] || m[1] == m[2] || m[0] == m[2] {
            continue;
        }
        let (a, b, c) = (out.positions[m[0] as usize], out.positions[m[1] as usize], out.positions[m[2] as usize]);
        let n = math3::tri_normal(a, b, c);
        if 0.5 * math3::length(n) < MIN_TRIANGLE_AREA {
            continue;
        }
        // A triangle that clustering turned over would face inwards: drop it.
        let o = |k: usize| shape.positions[t[k] as usize];
        if math3::dot(n, math3::tri_normal(o(0), o(1), o(2))) <= 0.0 {
            continue;
        }
        let mut key = m;
        key.sort_unstable();
        if seen.insert(key, ()).is_some() {
            continue; // the same three clusters already form a triangle
        }
        out.tris.push(m);
        out.tags.push(tag);
        if zoned {
            out.zones.push(shape.zones[ti]);
        }
    }
    // Drop unreferenced clusters to keep the buffers tight.
    let mut used = vec![u32::MAX; out.positions.len()];
    let mut pos = Vec::new();
    let mut col = Vec::new();
    for t in &mut out.tris {
        for v in t.iter_mut() {
            let i = *v as usize;
            if used[i] == u32::MAX {
                used[i] = pos.len() as u32;
                pos.push(out.positions[i]);
                col.push(out.colors[i]);
            }
            *v = used[i];
        }
    }
    out.positions = pos;
    out.colors = col;
    out
}

/// One part of a model to simplify together: its shape and a detail-reduction multiplier
/// (0 = never simplify this part, e.g. thin emissive runes that must stay readable).
pub struct LodInput<'a> {
    pub shape: &'a Shape,
    pub cell_scale: f32,
}

/// How far a simplified part's bounds may move, as a fraction of the part's largest dimension.
pub const PART_BOUNDS_TOLERANCE: f32 = 0.06;
/// How far the whole model's bounds may move, as a fraction of its largest dimension.
pub const MODEL_BOUNDS_TOLERANCE: f32 = 0.03;
/// A closed part's volume must stay within this factor range of the original.
pub const VOLUME_TOLERANCE: (f32, f32) = (0.6, 1.4);

/// Minimum dot product between a surviving triangle's old and new unit normals (`cos 75.5°`).
const MIN_NORMAL_DOT: f64 = 0.25;
/// Newly adjacent flanking triangles across a collapsed edge may not fold tighter than this
/// (`dot < -0.5` is a >120° fold) unless the original 1-ring already had a sharper dihedral.
const FOLD_DIHEDRAL_DOT: f64 = -0.5;
/// Penalty multiplier for open-boundary preservation planes.
const BOUNDARY_WEIGHT: f64 = 100.0;
/// Mild crease preservation weight on sharp edges or tag transitions (e.g. bevel seams).
const CREASE_WEIGHT: f64 = 0.5;

/// What a simplification must preserve, measured once from the originals.
struct Reference {
    bounds: Vec<Bounds>,
    /// `Some(volume)` for parts that are closed shells.
    volumes: Vec<Option<f32>>,
    model: Bounds,
}

impl Reference {
    fn of(parts: &[LodInput]) -> Reference {
        let bounds: Vec<Bounds> = parts.iter().map(|p| p.shape.bounds()).collect();
        let volumes = parts
            .iter()
            .map(|p| {
                let v = p.shape.signed_volume();
                (p.shape.open_edge_count() == 0 && v > 1e-9).then_some(v)
            })
            .collect();
        let model = bounds.iter().fold(Bounds::EMPTY, |a, b| a.union(b));
        Reference { bounds, volumes, model }
    }

    /// No part vanished, no bounds moved past tolerance, no closed part lost or inverted volume.
    fn accepts(&self, shapes: &[Shape]) -> bool {
        let moved = |a: &Bounds, b: &Bounds, tol: f32| (0..3).any(|k| (a.min[k] - b.min[k]).abs() > tol || (a.max[k] - b.max[k]).abs() > tol);
        let largest = |b: &Bounds| {
            let s = b.size();
            s[0].max(s[1]).max(s[2])
        };
        let mut model = Bounds::EMPTY;
        for (i, s) in shapes.iter().enumerate() {
            if s.triangle_count() == 0 {
                return false;
            }
            let b = s.bounds();
            if moved(&b, &self.bounds[i], PART_BOUNDS_TOLERANCE * largest(&self.bounds[i])) {
                return false;
            }
            if let Some(v0) = self.volumes[i] {
                let v = s.signed_volume();
                if !(v >= VOLUME_TOLERANCE.0 * v0 && v <= VOLUME_TOLERANCE.1 * v0) {
                    return false;
                }
            }
            model = model.union(&b);
        }
        !moved(&model, &self.model, MODEL_BOUNDS_TOLERANCE * largest(&self.model))
    }
}

// =================================================================================================
// Garland-Heckbert QEM

type D3 = [f64; 3];

#[inline]
fn dsub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn ddot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn dcross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn dlen(a: D3) -> f64 {
    ddot(a, a).sqrt()
}

#[inline]
fn tet_vol6(a: D3, b: D3, c: D3) -> f64 {
    ddot(a, dcross(b, c))
}

#[inline]
fn snap_f32(p: D3) -> D3 {
    let c = canon([p[0] as f32, p[1] as f32, p[2] as f32]);
    [f64::from(c[0]), f64::from(c[1]), f64::from(c[2])]
}

/// Upper triangle of a symmetric 4×4 quadric matrix:
/// `[q00, q01, q02, q03, q11, q12, q13, q22, q23, q33]`.
#[derive(Clone, Copy, Debug, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn from_plane(n: D3, d: f64, weight: f64) -> Quadric {
        let (a, b, c) = (n[0], n[1], n[2]);
        Quadric([
            a * a * weight,
            a * b * weight,
            a * c * weight,
            a * d * weight,
            b * b * weight,
            b * c * weight,
            b * d * weight,
            c * c * weight,
            c * d * weight,
            d * d * weight,
        ])
    }

    #[inline]
    fn add(self, o: Quadric) -> Quadric {
        let mut out = [0.0; 10];
        for (k, slot) in out.iter_mut().enumerate() {
            *slot = self.0[k] + o.0[k];
        }
        Quadric(out)
    }

    #[inline]
    fn add_assign(&mut self, o: Quadric) {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a += b;
        }
    }

    #[inline]
    fn eval(&self, p: D3) -> f64 {
        let (x, y, z) = (p[0], p[1], p[2]);
        let q = &self.0;
        let e = q[0] * x * x
            + 2.0 * q[1] * x * y
            + 2.0 * q[2] * x * z
            + 2.0 * q[3] * x
            + q[4] * y * y
            + 2.0 * q[5] * y * z
            + 2.0 * q[6] * y
            + q[7] * z * z
            + 2.0 * q[8] * z
            + q[9];
        if e > 0.0 { e } else { 0.0 }
    }

    /// Optimal collapse target (snapped to canonical `f32`) and its quadric error.
    fn optimal(&self, pu: D3, pv: D3) -> (D3, f64) {
        let mid = [0.5 * (pu[0] + pv[0]), 0.5 * (pu[1] + pv[1]), 0.5 * (pu[2] + pv[2])];
        let edge_len = dlen(dsub(pv, pu));
        let mut best_p = snap_f32(mid);
        let mut best_e = self.eval(best_p);
        for cand in [pu, pv] {
            let e = self.eval(cand);
            if e < best_e {
                best_e = e;
                best_p = cand;
            }
        }
        // Try solving the 3×3 symmetric linear system A p = -b.
        let q = &self.0;
        let (q00, q01, q02, q03) = (q[0], q[1], q[2], q[3]);
        let (q11, q12, q13) = (q[4], q[5], q[6]);
        let (q22, q23) = (q[7], q[8]);
        let c00 = q11 * q22 - q12 * q12;
        let c01 = -(q01 * q22 - q12 * q02);
        let c02 = q01 * q12 - q11 * q02;
        let c11 = q00 * q22 - q02 * q02;
        let c12 = -(q00 * q12 - q01 * q02);
        let c22 = q00 * q11 - q01 * q01;
        let det = q00 * c00 + q01 * c01 + q02 * c02;
        let trace = q00 + q11 + q22;
        if det.is_finite() && trace > 0.0 && det.abs() > 1e-10 * trace * trace * trace && det.abs() > 1e-24 {
            let inv = -1.0 / det;
            let p = [
                (c00 * q03 + c01 * q13 + c02 * q23) * inv,
                (c01 * q03 + c11 * q13 + c12 * q23) * inv,
                (c02 * q03 + c12 * q13 + c22 * q23) * inv,
            ];
            if p.iter().all(|v| v.is_finite()) && dlen(dsub(p, mid)) <= 1.5 * edge_len + 1e-5 {
                let ps = snap_f32(p);
                let e = self.eval(ps);
                if e < best_e {
                    best_e = e;
                    best_p = ps;
                }
            }
        }
        (best_p, best_e)
    }
}

/// Min-heap entry for deterministic edge-collapse ordering.
#[derive(Clone, Copy, Debug)]
struct EdgeEntry {
    /// Normalized collapse cost (finite, non-negative).
    cost: f64,
    part: u32,
    u: u32,
    v: u32,
    ver_u: u32,
    ver_v: u32,
}

impl PartialEq for EdgeEntry {
    fn eq(&self, other: &Self) -> bool {
        self.cost.to_bits() == other.cost.to_bits()
            && self.part == other.part
            && self.u == other.u
            && self.v == other.v
            && self.ver_u == other.ver_u
            && self.ver_v == other.ver_v
    }
}

impl Eq for EdgeEntry {}

impl PartialOrd for EdgeEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EdgeEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed for `BinaryHeap` (max-heap -> min-heap): smallest cost, then part, u, v.
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.part.cmp(&self.part))
            .then_with(|| other.u.cmp(&self.u))
            .then_with(|| other.v.cmp(&self.v))
            .then_with(|| other.ver_u.cmp(&self.ver_u))
            .then_with(|| other.ver_v.cmp(&self.ver_v))
    }
}

struct PartQem {
    pos: Vec<D3>,
    col: Vec<Rgba>,
    quad: Vec<Quadric>,
    /// Total plane weight (m²) accumulated in each vertex's quadric (`area` for triangles,
    /// `weight * edge_len²` for boundary/crease planes), used to convert `raw_err` (`m⁴`)
    /// into a weight-normalized RMS plane distance in metres (`sqrt(raw_err / weight)`).
    quad_weight: Vec<f64>,
    alive_v: Vec<bool>,
    boundary_v: Vec<bool>,
    extreme_v: Vec<u8>,
    ver: Vec<u32>,
    vtris: Vec<Vec<u32>>,
    tris: Vec<[u32; 3]>,
    tags: Vec<u8>,
    zones: Vec<u16>,
    alive_t: Vec<bool>,
    live_tris: usize,
    bounds0: Bounds,
    tol: f64,
    vol0_6: Option<f64>,
    vol_6: f64,
    /// Refuse a collapse that would leave two triangles back to back (the tetrahedron the link
    /// condition lets through). Always on; only [`simplify_qem_with`]'s tests turn it off.
    pillow_guard: bool,
    cost_scale: f64,
    bevel_tint: Option<(Rgba, f32)>,
}

impl PartQem {
    fn new(shape: &Shape, cell_scale: f32, bounds0: Bounds, model_tol: f64, closed_vol: Option<f32>) -> PartQem {
        let mut weld: BTreeMap<[u32; 3], u32> = BTreeMap::new();
        let mut pos: Vec<D3> = Vec::new();
        let mut csum: Vec<[f64; 4]> = Vec::new();
        let mut ccnt: Vec<u32> = Vec::new();
        let remap: Vec<u32> = shape
            .positions
            .iter()
            .zip(&shape.colors)
            .map(|(&p, &c)| {
                let cp = canon(p);
                let key = [cp[0].to_bits(), cp[1].to_bits(), cp[2].to_bits()];
                let id = *weld.entry(key).or_insert_with(|| {
                    pos.push([f64::from(cp[0]), f64::from(cp[1]), f64::from(cp[2])]);
                    csum.push([0.0; 4]);
                    ccnt.push(0);
                    pos.len() as u32 - 1
                }) as usize;
                for k in 0..4 {
                    csum[id][k] += f64::from(c[k]);
                }
                ccnt[id] += 1;
                id as u32
            })
            .collect();
        let nv = pos.len();
        let col: Vec<Rgba> = csum.iter().zip(&ccnt).map(|(s, &n)| s.map(|v| (v / f64::from(n)) as f32)).collect();
        let mut tris = Vec::with_capacity(shape.tris.len());
        let mut tags = Vec::with_capacity(shape.tris.len());
        let zoned = shape.zones.len() == shape.tris.len();
        let mut zones = Vec::with_capacity(if zoned { shape.tris.len() } else { 0 });
        let mut vtris: Vec<Vec<u32>> = vec![Vec::new(); nv];
        let mut quad = vec![Quadric::default(); nv];
        let mut quad_weight = vec![0.0f64; nv];
        let mut vol_6 = 0.0f64;

        // Track edge -> incident triangles for boundary & crease quadrics.
        type EdgeInc = Vec<(usize, D3, u8)>;
        let mut edges: BTreeMap<(u32, u32), EdgeInc> = BTreeMap::new();
        for (ti, (t, &tag)) in shape.tris.iter().zip(&shape.tags).enumerate() {
            let m = [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]];
            if m[0] == m[1] || m[1] == m[2] || m[0] == m[2] {
                continue;
            }
            let (a, b, c) = (pos[m[0] as usize], pos[m[1] as usize], pos[m[2] as usize]);
            let cr = dcross(dsub(b, a), dsub(c, a));
            let len = dlen(cr);
            let area = 0.5 * len;
            let fi = tris.len();
            tris.push(m);
            tags.push(tag);
            if zoned {
                zones.push(shape.zones[ti]);
            }
            vol_6 += tet_vol6(a, b, c);
            let n = if len > 1e-18 { [cr[0] / len, cr[1] / len, cr[2] / len] } else { [0.0; 3] };
            let q = if len > 1e-18 { Quadric::from_plane(n, -ddot(n, a), area) } else { Quadric::default() };
            let qw = if len > 1e-18 { area } else { 0.0 };
            for &vi in &m {
                let u = vi as usize;
                vtris[u].push(fi as u32);
                quad[u].add_assign(q);
                quad_weight[u] += qw;
            }
            for k in 0..3 {
                let (e0, e1) = (m[k], m[(k + 1) % 3]);
                let key = (e0.min(e1), e0.max(e1));
                edges.entry(key).or_default().push((fi, n, tag));
            }
        }

        let mut boundary_v = vec![false; nv];
        for (&(u, v), inc) in &edges {
            let pu = pos[u as usize];
            let pv = pos[v as usize];
            let ev = dsub(pv, pu);
            let elen_sq = ddot(ev, ev);
            if inc.len() == 1 {
                boundary_v[u as usize] = true;
                boundary_v[v as usize] = true;
                let bn = dcross(ev, inc[0].1);
                let bl = dlen(bn);
                if bl > 1e-12 {
                    let bn = [bn[0] / bl, bn[1] / bl, bn[2] / bl];
                    let w = BOUNDARY_WEIGHT * elen_sq;
                    let q = Quadric::from_plane(bn, -ddot(bn, pu), w);
                    quad[u as usize].add_assign(q);
                    quad[v as usize].add_assign(q);
                    quad_weight[u as usize] += w;
                    quad_weight[v as usize] += w;
                }
            } else if inc.len() == 2 && (inc[0].2 != inc[1].2 || ddot(inc[0].1, inc[1].1) < 0.7) {
                // Mild crease plane along sharp edges / bevel seams.
                let avg = [inc[0].1[0] + inc[1].1[0], inc[0].1[1] + inc[1].1[1], inc[0].1[2] + inc[1].1[2]];
                let cn = dcross(ev, avg);
                let cl = dlen(cn);
                if cl > 1e-12 {
                    let cn = [cn[0] / cl, cn[1] / cl, cn[2] / cl];
                    let w = CREASE_WEIGHT * elen_sq;
                    let q = Quadric::from_plane(cn, -ddot(cn, pu), w);
                    quad[u as usize].add_assign(q);
                    quad[v as usize].add_assign(q);
                    quad_weight[u as usize] += w;
                    quad_weight[v as usize] += w;
                }
            }
        }

        let s = bounds0.size();
        let largest = f64::from(s[0].max(s[1]).max(s[2])).max(1e-4);
        let part_tol = f64::from(PART_BOUNDS_TOLERANCE) * largest;
        let tol = part_tol.min(model_tol);
        let cs = f64::from(cell_scale).max(1e-4);
        // Scale error relative to each part's size and `cell_scale` so tiny parts are never
        // wiped out before large smooth parts.
        let cost_scale = 1.0 / (largest * largest * cs * cs);
        let live_tris = tris.len();
        let extreme_v: Vec<u8> = pos
            .iter()
            .map(|p| {
                let mut mask = 0u8;
                for k in 0..3 {
                    if p[k] <= f64::from(bounds0.min[k]) + 1e-5 {
                        mask |= 1 << (2 * k);
                    }
                    if p[k] >= f64::from(bounds0.max[k]) - 1e-5 {
                        mask |= 1 << (2 * k + 1);
                    }
                }
                mask
            })
            .collect();
        PartQem {
            pos,
            col,
            quad,
            quad_weight,
            alive_v: vec![true; nv],
            boundary_v,
            extreme_v,
            ver: vec![0; nv],
            vtris,
            tris,
            tags,
            zones,
            alive_t: vec![true; live_tris],
            live_tris,
            bounds0,
            tol,
            vol0_6: closed_vol.map(|v| f64::from(v) * 6.0),
            vol_6,
            pillow_guard: true,
            cost_scale,
            bevel_tint: shape.bevel_tint,
        }
    }

    fn push_initial_edges(&self, part: u32, heap: &mut BinaryHeap<EdgeEntry>) {
        let mut seen: BTreeMap<(u32, u32), ()> = BTreeMap::new();
        for (fi, &t) in self.tris.iter().enumerate() {
            if !self.alive_t[fi] {
                continue;
            }
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let key = (a.min(b), a.max(b));
                if seen.insert(key, ()).is_none() {
                    let q = self.quad[key.0 as usize].add(self.quad[key.1 as usize]);
                    let (_, raw) = q.optimal(self.pos[key.0 as usize], self.pos[key.1 as usize]);
                    let cost = (raw * self.cost_scale) + 0.0;
                    if cost.is_finite() {
                        heap.push(EdgeEntry { cost, part, u: key.0, v: key.1, ver_u: 0, ver_v: 0 });
                    }
                }
            }
        }
    }

    fn active_neighbors(&self, v: u32, out: &mut Vec<u32>) {
        out.clear();
        for &fi in &self.vtris[v as usize] {
            if !self.alive_t[fi as usize] {
                continue;
            }
            for &w in &self.tris[fi as usize] {
                if w != v && self.alive_v[w as usize] {
                    out.push(w);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Attempts to collapse edge `(u, v)` into `u`. Returns `Some((removed_tris, rms_error_m))`
    /// where `rms_error_m = sqrt(raw_err / total_plane_weight)` is the weight-normalized RMS
    /// perpendicular plane distance in metres, if the collapse passed all topology, zero-flip,
    /// bounds, and volume guards.
    fn try_collapse(&mut self, u: u32, v: u32, part: u32, heap: &mut BinaryHeap<EdgeEntry>) -> Option<(usize, f64)> {
        let (ui, vi) = (u as usize, v as usize);
        if u == v || !self.alive_v[ui] || !self.alive_v[vi] {
            return None;
        }
        let q = self.quad[ui].add(self.quad[vi]);
        let (p_new, raw_err) = q.optimal(self.pos[ui], self.pos[vi]);

        // Bounds guard: keep new vertex inside expanded part bounds, and don't pull extreme-face
        // vertices inward past the bounds tolerance (nor past a quarter of that axis's own span,
        // so thin boxes/slabs never collapse across their thin axis into a wedge).
        let ext_mask = self.extreme_v[ui] | self.extreme_v[vi];
        for k in 0..3 {
            let bmin = f64::from(self.bounds0.min[k]);
            let bmax = f64::from(self.bounds0.max[k]);
            if p_new[k] < bmin - self.tol || p_new[k] > bmax + self.tol {
                return None;
            }
            let axis_tol = (self.tol * 0.9).min(0.25 * (bmax - bmin));
            if (ext_mask & (1 << (2 * k))) != 0 && p_new[k] > bmin + axis_tol {
                return None;
            }
            if (ext_mask & (1 << (2 * k + 1))) != 0 && p_new[k] < bmax - axis_tol {
                return None;
            }
        }

        // Gather active incident triangles of `u` and `v`.
        let mut shared_tris: Vec<u32> = Vec::new();
        let mut surv_u: Vec<u32> = Vec::new();
        let mut surv_v: Vec<u32> = Vec::new();
        for &fi in &self.vtris[ui] {
            if !self.alive_t[fi as usize] {
                continue;
            }
            let t = self.tris[fi as usize];
            if t[0] == v || t[1] == v || t[2] == v {
                if !shared_tris.contains(&fi) {
                    shared_tris.push(fi);
                }
            } else {
                surv_u.push(fi);
            }
        }
        for &fi in &self.vtris[vi] {
            if !self.alive_t[fi as usize] {
                continue;
            }
            let t = self.tris[fi as usize];
            if t[0] == u || t[1] == u || t[2] == u {
                if !shared_tris.contains(&fi) {
                    shared_tris.push(fi);
                }
            } else {
                surv_v.push(fi);
            }
        }
        let n_shared = shared_tris.len();
        if n_shared == 0 || n_shared > 2 {
            return None;
        }
        let min_keep = if self.vol0_6.is_some() { 4 } else { 2 };
        if self.live_tris < n_shared + min_keep {
            return None;
        }

        // Strict manifold link condition: |N(u) ∩ N(v)| == n_shared.
        // Also disallow collapsing an interior edge whose two endpoints are both on a boundary.
        if n_shared == 2 && self.boundary_v[ui] && self.boundary_v[vi] {
            return None;
        }
        let mut nu = Vec::new();
        let mut nv = Vec::new();
        self.active_neighbors(u, &mut nu);
        self.active_neighbors(v, &mut nv);
        let mut common = Vec::new();
        let (mut ia, mut ib) = (0usize, 0usize);
        while ia < nu.len() && ib < nv.len() {
            match nu[ia].cmp(&nv[ib]) {
                Ordering::Less => ia += 1,
                Ordering::Greater => ib += 1,
                Ordering::Equal => {
                    common.push(nu[ia]);
                    ia += 1;
                    ib += 1;
                }
            }
        }
        if common.len() != n_shared {
            return None;
        }
        // A collapse may not leave two triangles on the same three vertices. The link condition
        // passes on a tetrahedron (each edge's two ends share exactly its two opposite vertices),
        // and collapsing it leaves `(u, w1, w2)` and `(v, w1, w2) -> (u, w1, w2)` back to back: a
        // small closed piece of a part (an eyeball) flattened to a two-faced pillow, whose faces
        // judge as turned. The part's volume check does not see it, being the whole part's.
        let other_two = |t: [u32; 3], x: u32| {
            let mut o = [u32::MAX; 2];
            let mut k = 0;
            for &c in &t {
                if c != x && k < 2 {
                    o[k] = c;
                    k += 1;
                }
            }
            if o[0] > o[1] { [o[1], o[0]] } else { o }
        };
        if self.pillow_guard {
            for &fu in &surv_u {
                let a = other_two(self.tris[fu as usize], u);
                if surv_v.iter().any(|&fv| other_two(self.tris[fv as usize], v) == a) {
                    return None;
                }
            }
        }

        // Check every surviving triangle for minimum area, zero normal flip, and volume delta.
        let mut delta_vol6 = 0.0f64;
        for &fi in &shared_tris {
            let t = self.tris[fi as usize];
            delta_vol6 -= tet_vol6(self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]);
        }
        // Track normals of surviving triangles flanking each common opposite vertex `w`
        // to reject newly folded fins across `(u_new, w)`.
        let mut flank_u: [(u32, Option<(D3, D3)>); 2] = [(u32::MAX, None), (u32::MAX, None)];
        let mut flank_v: [(u32, Option<(D3, D3)>); 2] = [(u32::MAX, None), (u32::MAX, None)];
        for (idx, &w) in common.iter().enumerate() {
            flank_u[idx].0 = w;
            flank_v[idx].0 = w;
        }

        for (is_v, list) in [(false, &surv_u), (true, &surv_v)] {
            for &fi in list {
                let t = self.tris[fi as usize];
                let old_p = [self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]];
                let old_cr = dcross(dsub(old_p[1], old_p[0]), dsub(old_p[2], old_p[0]));
                let old_len = dlen(old_cr);
                if old_len <= 1e-18 {
                    return None;
                }
                let n_old = [old_cr[0] / old_len, old_cr[1] / old_len, old_cr[2] / old_len];
                let new_p = [
                    if t[0] == u || t[0] == v { p_new } else { old_p[0] },
                    if t[1] == u || t[1] == v { p_new } else { old_p[1] },
                    if t[2] == u || t[2] == v { p_new } else { old_p[2] },
                ];
                let new_cr = dcross(dsub(new_p[1], new_p[0]), dsub(new_p[2], new_p[0]));
                let new_len = dlen(new_cr);
                if 0.5 * new_len < f64::from(MIN_TRIANGLE_AREA) {
                    return None;
                }
                let n_new = [new_cr[0] / new_len, new_cr[1] / new_len, new_cr[2] / new_len];
                if ddot(n_old, n_new) < MIN_NORMAL_DOT {
                    return None;
                }
                delta_vol6 += tet_vol6(new_p[0], new_p[1], new_p[2]) - tet_vol6(old_p[0], old_p[1], old_p[2]);

                let flanks = if is_v { &mut flank_v } else { &mut flank_u };
                for slot in flanks.iter_mut().take(n_shared) {
                    let w = slot.0;
                    if t[0] == w || t[1] == w || t[2] == w {
                        slot.1 = Some((n_old, n_new));
                    }
                }
            }
        }

        // Reject collapses that fold newly-adjacent flanking triangles tightly back onto each other.
        for (fu, fv) in flank_u.iter().zip(&flank_v).take(n_shared) {
            if let (Some((uo, un)), Some((vo, vn))) = (fu.1, fv.1) {
                if ddot(un, vn) < FOLD_DIHEDRAL_DOT && ddot(uo, vo) >= FOLD_DIHEDRAL_DOT {
                    return None;
                }
            }
        }

        // Volume tolerance check for closed shells.
        if let Some(v0_6) = self.vol0_6 {
            let next_v = self.vol_6 + delta_vol6;
            if !(next_v >= f64::from(VOLUME_TOLERANCE.0) * v0_6 && next_v <= f64::from(VOLUME_TOLERANCE.1) * v0_6) {
                return None;
            }
        }

        // Commit collapse: `v` merges into `u`.
        let edge = dsub(self.pos[vi], self.pos[ui]);
        let el2 = ddot(edge, edge);
        let t_blend = if el2 > 1e-18 { (ddot(dsub(p_new, self.pos[ui]), edge) / el2).clamp(0.0, 1.0) as f32 } else { 0.5 };
        for k in 0..4 {
            self.col[ui][k] += (self.col[vi][k] - self.col[ui][k]) * t_blend;
        }
        self.pos[ui] = p_new;
        self.quad[ui] = q;
        let merged_weight = self.quad_weight[ui] + self.quad_weight[vi];
        self.quad_weight[ui] = merged_weight;
        let rms_err_m = if merged_weight > 1e-18 { (raw_err / merged_weight).sqrt() } else { 0.0 };
        self.boundary_v[ui] |= self.boundary_v[vi];
        self.extreme_v[ui] = ext_mask;
        self.ver[ui] = self.ver[ui].wrapping_add(1);
        self.alive_v[vi] = false;
        self.vol_6 += delta_vol6;

        for &fi in &shared_tris {
            self.alive_t[fi as usize] = false;
        }
        self.live_tris -= n_shared;

        // Compact `vtris[ui]` and append surviving triangles from `v` (rewriting `v -> u`).
        self.vtris[ui].retain(|&fi| self.alive_t[fi as usize]);
        for &fi in &surv_v {
            let t = &mut self.tris[fi as usize];
            for vert in t.iter_mut() {
                if *vert == v {
                    *vert = u;
                }
            }
            self.vtris[ui].push(fi);
        }
        self.vtris[vi].clear();

        // Re-evaluate all edges incident to `u` and push to the priority queue.
        let mut neighbors = Vec::new();
        self.active_neighbors(u, &mut neighbors);
        for w in neighbors {
            let (a, b) = (u.min(w), u.max(w));
            let qe = self.quad[a as usize].add(self.quad[b as usize]);
            let (_, raw) = qe.optimal(self.pos[a as usize], self.pos[b as usize]);
            let cost = (raw * self.cost_scale) + 0.0;
            if cost.is_finite() {
                heap.push(EdgeEntry { cost, part, u: a, v: b, ver_u: self.ver[a as usize], ver_v: self.ver[b as usize] });
            }
        }
        Some((n_shared, rms_err_m))
    }

    fn to_shape(&self) -> Shape {
        let mut remap = vec![u32::MAX; self.pos.len()];
        let mut positions = Vec::new();
        let mut colors = Vec::new();
        let mut tris = Vec::with_capacity(self.live_tris);
        let mut tags = Vec::with_capacity(self.live_tris);
        let zoned = !self.zones.is_empty();
        let mut zones = Vec::with_capacity(if zoned { self.live_tris } else { 0 });
        for (fi, &t) in self.tris.iter().enumerate() {
            if !self.alive_t[fi] {
                continue;
            }
            let mut nt = [0u32; 3];
            for (dst, &old_v) in nt.iter_mut().zip(&t) {
                let old = old_v as usize;
                if remap[old] == u32::MAX {
                    remap[old] = positions.len() as u32;
                    positions.push(canon([self.pos[old][0] as f32, self.pos[old][1] as f32, self.pos[old][2] as f32]));
                    colors.push(self.col[old]);
                }
                *dst = remap[old];
            }
            tris.push(nt);
            tags.push(self.tags[fi]);
            if zoned {
                zones.push(self.zones[fi]);
            }
        }
        Shape { positions, colors, tris, tags, bevel_tint: self.bevel_tint, owners: Vec::new(), zones }
    }
}

/// Simplifies one [`Shape`] to approximately `target_tris` triangles using deterministic
/// Garland-Heckbert QEM edge collapses (preserving topology, boundaries, bounds, volume, and
/// zero flipped/folded faces).
pub fn simplify_qem(shape: &Shape, target_tris: usize) -> Shape {
    simplify_qem_with(shape, target_tris, true)
}

/// [`simplify_qem`] with the guard against back-to-back triangles switchable, so a test can
/// show the guard leaves a mesh of ordinary fans exactly as it would be without it. Every caller
/// outside the tests goes through [`simplify_qem`], which keeps the guard on.
fn simplify_qem_with(shape: &Shape, target_tris: usize, pillow_guard: bool) -> Shape {
    if shape.triangle_count() <= target_tris || shape.triangle_count() == 0 {
        return shape.clone();
    }
    let bounds0 = shape.bounds();
    let s = bounds0.size();
    let largest = f64::from(s[0].max(s[1]).max(s[2])).max(1e-4);
    let closed_vol = {
        let v = shape.signed_volume();
        (shape.open_edge_count() == 0 && v > 1e-9).then_some(v)
    };
    let mut part = PartQem::new(shape, 1.0, bounds0, f64::from(PART_BOUNDS_TOLERANCE) * largest, closed_vol);
    part.pillow_guard = pillow_guard;
    let mut heap = BinaryHeap::new();
    part.push_initial_edges(0, &mut heap);
    let mut pops = 0u32;
    while part.live_tris > target_tris {
        pops = pops.wrapping_add(1);
        if pops & 255 == 0 && crate::work::cancelled() {
            break;
        }
        let Some(entry) = heap.pop() else { break };
        if !part.alive_v[entry.u as usize]
            || !part.alive_v[entry.v as usize]
            || part.ver[entry.u as usize] != entry.ver_u
            || part.ver[entry.v as usize] != entry.ver_v
        {
            continue;
        }
        let _ = part.try_collapse(entry.u, entry.v, 0, &mut heap);
    }
    part.to_shape()
}

/// Simplifies `parts` toward `ratio` × the original triangle total using deterministic
/// Garland-Heckbert QEM edge collapses while keeping every part present and within the bounds
/// and volume tolerances. Returns the simplified shapes and the worst accepted collapse's
/// weight-normalized RMS plane distance (metres, `> 0`), or `None` if no acceptable
/// simplification saves any triangles.
pub fn simplify(parts: &[LodInput], ratio: f32, _origin: V3, extent: f32) -> Option<(Vec<Shape>, f32)> {
    let total: usize = parts.iter().map(|p| p.shape.triangle_count()).sum();
    if ratio >= 1.0 || total == 0 {
        return None;
    }
    // Kept parts (cell_scale <= 0) can't shrink: aim the remaining budget at the others.
    let kept: usize = parts.iter().filter(|p| p.cell_scale <= 0.0).map(|p| p.shape.triangle_count()).sum();
    let target = ((total as f32 * ratio) as usize).saturating_sub(kept) + kept;
    let reference = Reference::of(parts);
    let ms = reference.model.size();
    let model_tol = f64::from(MODEL_BOUNDS_TOLERANCE) * f64::from(ms[0].max(ms[1]).max(ms[2])).max(1e-4);

    let mut qems: Vec<Option<PartQem>> = Vec::with_capacity(parts.len());
    let mut heap: BinaryHeap<EdgeEntry> = BinaryHeap::new();
    for (i, p) in parts.iter().enumerate() {
        if p.cell_scale <= 0.0 || p.shape.triangle_count() == 0 {
            qems.push(None);
            continue;
        }
        let q = PartQem::new(p.shape, p.cell_scale, reference.bounds[i], model_tol, reference.volumes[i]);
        q.push_initial_edges(i as u32, &mut heap);
        qems.push(Some(q));
    }

    let mut current_total = total;
    let mut max_rms_m = 0.0f64;
    let mut pops = 0u32;
    while current_total > target {
        pops = pops.wrapping_add(1);
        if pops & 255 == 0 && crate::work::cancelled() {
            return None;
        }
        let Some(entry) = heap.pop() else { break };
        let Some(part) = qems[entry.part as usize].as_mut() else { continue };
        if !part.alive_v[entry.u as usize]
            || !part.alive_v[entry.v as usize]
            || part.ver[entry.u as usize] != entry.ver_u
            || part.ver[entry.v as usize] != entry.ver_v
        {
            continue;
        }
        if let Some((removed, rms_m)) = part.try_collapse(entry.u, entry.v, entry.part, &mut heap) {
            current_total = current_total.saturating_sub(removed);
            if rms_m > max_rms_m {
                max_rms_m = rms_m;
            }
        }
    }

    if current_total >= total {
        return None;
    }
    let shapes: Vec<Shape> = parts
        .iter()
        .zip(&qems)
        .map(|(p, q)| match q {
            Some(pq) => pq.to_shape(),
            None => p.shape.clone(),
        })
        .collect();
    if !reference.accepts(&shapes) {
        return None;
    }
    let metric = (max_rms_m as f32).max(extent.max(1e-4) * 1e-6);
    Some((shapes, metric))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clustering_reduces_and_keeps_bounds_roughly() {
        let mut s = Shape::sphere(1.0, 3);
        s.set_color([0.5; 4]);
        let c = cluster(&s, 0.3, [-1.0, 0.0, -1.0]);
        assert!(c.triangle_count() < s.triangle_count() / 2, "{}", c.triangle_count());
        assert!(c.triangle_count() > 20);
        let (a, b) = (s.bounds(), c.bounds());
        for k in 0..3 {
            assert!((a.min[k] - b.min[k]).abs() < 0.3 && (a.max[k] - b.max[k]).abs() < 0.3);
        }
        assert!(c.colors.iter().all(|v| (v[0] - 0.5).abs() < 1e-6));
        let m = c.finalize(40.0, "m");
        m.validate().unwrap();
    }

    #[test]
    fn simplify_hits_target_ratio() {
        let s = Shape::sphere(1.0, 3); // 1280 triangles
        for ratio in [0.5f32, 0.25] {
            let (out, err) = simplify(&[LodInput { shape: &s, cell_scale: 1.0 }], ratio, [-1.0, 0.0, -1.0], 2.0).unwrap();
            let n = out[0].triangle_count() as f32;
            let want = 1280.0 * ratio;
            assert!(err > 0.0);
            assert!(n <= want * 1.1 && n >= want * 0.5, "ratio {ratio}: {n} triangles, want ~{want}");
            // Fidelity: watertight, volume and bounds held, zero turned faces.
            assert_eq!(out[0].open_edge_count(), 0, "ratio {ratio}: must stay watertight");
            assert!(out[0].signed_volume() > 0.9 * s.signed_volume(), "ratio {ratio}: QEM preserves volume tightly");
            let m = out[0].finalize(40.0, "m");
            m.validate().unwrap();
            let inv = crate::inversa::by_winding(&m.positions, &m.indices, crate::inversa::Nested::Hollow);
            assert!(inv.holds(), "ratio {ratio}: turned={}, unjudged={}", inv.count, inv.unjudged);
        }
    }

    #[test]
    fn zero_cell_scale_keeps_a_part() {
        let a = Shape::sphere(1.0, 2);
        let mut b = Shape::sphere(0.1, 1);
        b.transform(&crate::math3::Affine::translate([0.0, 0.5, 0.0]));
        let (out, _) = simplify(&[LodInput { shape: &a, cell_scale: 1.0 }, LodInput { shape: &b, cell_scale: 0.0 }], 0.3, [-1.0, 0.0, -1.0], 2.0).unwrap();
        assert_eq!(out[1].triangle_count(), 80);
        assert!(out[0].triangle_count() < 320);
    }

    #[test]
    fn thin_parts_never_vanish() {
        // Review regression: long thin boxes were clustered to nothing ([12, 0, 0]).
        for size in [[2.0, 0.1, 0.1], [10.0, 0.3, 0.3], [6.0, 0.2, 0.2], [2.0, 0.9, 0.6]] {
            let s = Shape::cuboid(size, 0.0).unwrap();
            for ratio in [0.5, 0.25] {
                if let Some((out, _)) = simplify(&[LodInput { shape: &s, cell_scale: 1.0 }], ratio, [-5.0, 0.0, -1.0], 10.0) {
                    assert!(out[0].triangle_count() > 0, "{size:?} vanished");
                    assert!(out[0].triangle_count() < s.triangle_count());
                }
            }
        }
        // A tiny part next to a big one survives too.
        let big = Shape::sphere(3.0, 3);
        let mut tip = Shape::cylinder(0.05, 0.0, 0.6, 6, 0.0).unwrap();
        tip.transform(&crate::math3::Affine::translate([0.0, 6.0, 0.0]));
        let (out, _) = simplify(&[LodInput { shape: &big, cell_scale: 1.0 }, LodInput { shape: &tip, cell_scale: 1.0 }], 0.2, [-3.0, 0.0, -3.0], 6.6).unwrap();
        assert!(out[1].triangle_count() > 0);
        assert!((out[1].bounds().max[1] - 6.6).abs() < 0.05, "the tip keeps its height");
    }

    #[test]
    fn a_small_closed_piece_never_flattens_to_a_pillow() {
        // Review regression (the horse's eye at LOD 2, 2026-12-17): a small closed piece in a
        // part (an eyeball beside a body) collapsed past its tetrahedron into two triangles on the
        // same three vertices, back to back, which judge as turned.
        let mut s = Shape::sphere(1.0, 3);
        let mut eye = Shape::sphere(0.04, 1);
        eye.transform(&crate::math3::Affine::translate([0.75, 0.75, 0.0]));
        s.merge(&eye);
        for target in [400, 200, 100] {
            let out = simplify_qem(&s, target);
            let mut keys: Vec<[[u32; 3]; 3]> = out
                .tris
                .iter()
                .map(|t| {
                    let mut k = t.map(|i| out.positions[i as usize].map(f32::to_bits));
                    k.sort_unstable();
                    k
                })
                .collect();
            keys.sort_unstable();
            let twins = keys.windows(2).filter(|w| w[0] == w[1]).count();
            assert_eq!(twins, 0, "target {target}: {twins} pairs of triangles on the same three vertices ({} triangles)", out.triangle_count());
            assert_eq!(out.open_edge_count(), 0, "target {target}: open edges");
        }
    }

    #[test]
    fn the_pillow_guard_leaves_ordinary_fans_alone() {
        // Review of 865a0f2f, finding 1: the guard may refuse only the collapse of a tetrahedron's
        // edge. A mesh with no four faces closing about an edge (a closed sphere, an open grid)
        // simplifies to the same triangles with the guard and without it.
        let sphere = Shape::sphere(1.0, 3); // 1280 triangles
        let mut grid = Shape::plane([2.0, 2.0], [16, 16]); // 512 triangles, open
        for p in &mut grid.positions {
            p[1] = 0.05 * (p[0] * p[0] - p[2] * p[2]) + 0.02 * p[0] * p[2];
        }
        for (name, s, targets) in [("sphere", &sphere, [400usize, 100, 20]), ("grid", &grid, [256, 64, 16])] {
            for target in targets {
                let on = simplify_qem_with(s, target, true);
                let off = simplify_qem_with(s, target, false);
                assert!(on.triangle_count() < s.triangle_count(), "{name} target {target}: nothing simplified");
                assert!(on == off, "{name} target {target}: the guard changed a fan-only mesh ({} triangles with it, {} without)", on.triangle_count(), off.triangle_count());
            }
        }
    }

    #[test]
    fn irreducible_returns_none() {
        let s = Shape::cuboid([1.0, 1.0, 1.0], 0.0).unwrap();
        assert!(simplify(&[LodInput { shape: &s, cell_scale: 1.0 }], 0.5, [-0.5, 0.0, -0.5], 1.0).is_none());
    }

    #[test]
    fn deterministic() {
        let s = Shape::sphere(1.0, 3);
        let a = cluster(&s, 0.21, [-1.0, 0.0, -1.0]);
        let b = cluster(&s, 0.21, [-1.0, 0.0, -1.0]);
        assert_eq!(a, b);
        let q1 = simplify(&[LodInput { shape: &s, cell_scale: 1.0 }], 0.35, [-1.0, 0.0, -1.0], 2.0).unwrap();
        let q2 = simplify(&[LodInput { shape: &s, cell_scale: 1.0 }], 0.35, [-1.0, 0.0, -1.0], 2.0).unwrap();
        assert_eq!(q1, q2);
    }

    #[test]
    fn qem_zero_folds_on_sphere_column_and_human() {
        // 1. Sphere and cylinder column at 50% and 25%: watertight, 0 turned faces.
        let sphere = Shape::sphere(0.5, 3);
        let column = Shape::cylinder(0.25, 0.2, 1.8, 24, 0.02).unwrap();
        for (name, shape) in [("sphere", &sphere), ("column", &column)] {
            for ratio in [0.5f32, 0.25] {
                let (out, _) = simplify(&[LodInput { shape, cell_scale: 1.0 }], ratio, shape.bounds().min, 2.0).unwrap();
                assert_eq!(out[0].open_edge_count(), 0, "{name} @ {ratio}: open edges");
                assert!(out[0].triangle_count() <= ((shape.triangle_count() as f32) * ratio * 1.1) as usize, "{name} @ {ratio}: {} of {}", out[0].triangle_count(), shape.triangle_count());
                let m = out[0].finalize(40.0, "m");
                m.validate().unwrap();
                let inv = crate::inversa::by_winding(&m.positions, &m.indices, crate::inversa::Nested::Hollow);
                assert!(inv.holds(), "{name} @ {ratio}: turned={}, unjudged={}", inv.count, inv.unjudged);
            }
        }
        // 2. Human body at 50% (LOD1) and 25% (LOD2): watertight, 0 turned faces, volume preserved.
        let body = specula_corpus::Body::typical(specula_corpus::Sex::Female);
        let built = crate::homo::Homo::new(&body, &crate::homo::SHAPING).build_bound(Some(64)).unwrap();
        let human = Shape {
            positions: built.mesh.positions.clone(),
            colors: vec![[0.8, 0.65, 0.55, 1.0]; built.mesh.positions.len()],
            tris: built.mesh.indices.as_chunks::<3>().0.to_vec(),
            tags: vec![crate::shape::TAG_FACE; built.mesh.indices.len() / 3],
            bevel_tint: None,
            owners: Vec::new(),
            zones: Vec::new(),
        };
        let b = human.bounds();
        let s = b.size();
        let ext = s[0].max(s[1]).max(s[2]);
        for ratio in [0.5f32, 0.25] {
            let (out, _) = simplify(&[LodInput { shape: &human, cell_scale: 1.0 }], ratio, b.min, ext).unwrap();
            assert_eq!(out[0].open_edge_count(), 0, "human @ {ratio}: must stay watertight");
            let m = out[0].finalize(40.0, "skin");
            m.validate().unwrap();
            let inv = crate::inversa::by_winding(&m.positions, &m.indices, crate::inversa::Nested::Hollow);
            assert!(inv.holds(), "human @ {ratio}: turned={}, unjudged={}", inv.count, inv.unjudged);
        }
    }

    #[test]
    fn simplify_error_metric_scales_linearly_in_metres() {
        // Power-of-two scale (8x) is exact in IEEE 754 so symmetric sphere edges tie-break
        // identically, isolating pure unit scaling: metres scale 8x (m² would scale 64x, m⁴ 4096x).
        let s1 = Shape::sphere(1.0, 3);
        let s8 = Shape::sphere(8.0, 3);
        let (_, err1) = simplify(&[LodInput { shape: &s1, cell_scale: 1.0 }], 0.5, [-1.0, 0.0, -1.0], 2.0).unwrap();
        let (_, err8) = simplify(&[LodInput { shape: &s8, cell_scale: 1.0 }], 0.5, [-8.0, 0.0, -8.0], 16.0).unwrap();
        assert!(err1 > 0.0 && err1 < 0.1, "1 m sphere RMS distance {err1} m out of range");
        let ratio = err8 / err1;
        assert!((ratio - 8.0).abs() < 1e-3, "error metric must scale linearly in metres (8x, not 64x m²): err1={err1}, err8={err8}, ratio={ratio:.6}");
    }
}
