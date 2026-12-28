//! Decoupled local rest-pose surface fairness cages (`caelatura::fairness_cage`).
//!
//! Runs on the subdivided rest-pose facial [`Shape`] AFTER facial plane sculpting and BEFORE
//! FACS blendshape baking, pilus hair placement, and skin atlas baking, leaving `rete::fair_grid`
//! and `caput` landmark pin unit tests untouched.
//!
//! Provides a reusable deterministic Jacobi operator ([`FairnessCage`]) supporting:
//! - **Damped harmonic / zero-passband membrane relaxation** (`|mu| < lambda`) that fills
//!   concave glabella dimples smoothly toward the harmonic membrane spanned by pinned boundaries
//!   while capping displacement and locking protected axes.
//! - **Topological-ring C2 fairing** ([`compute_ring_hops`] + quintic [`smootherstep`]) that
//!   measures exact BFS ring distance from protected feature boundaries (`eye_socket`, eyelids,
//!   canthi, midline) so fairing weight ramps C2-smoothly across rings `2..6`.
//!
//! Strictly deterministic (`f64`, ascending vertex/neighbor order, `Vec`/`VecDeque`/`BTreeMap`
//! only, no random maps, no threads, no wall-clock time).

use std::collections::VecDeque;

use super::{add, scale, sub, D3};
use crate::homo::caput::HeadLandmarks;
use crate::shape::{canon, Shape, TAG_ORAL};

#[inline]
fn dist3(a: D3, b: D3) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// C2-continuous quintic Hermite step (`0` at `e0`, `1` at `e1`, zero 1st & 2nd derivatives at ends).
#[inline]
pub(crate) fn smootherstep(e0: f64, e1: f64, x: f64) -> f64 {
    let span = e1 - e0;
    if span.abs() <= 1e-12 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / span).clamp(0.0, 1.0);
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

/// Builds deterministic undirected 1-ring vertex adjacency (ascending, deduplicated).
/// When `include_vert` is `Some`, only triangles touching at least one marked vertex are indexed.
pub(crate) fn build_adjacency(nv: usize, tris: &[[u32; 3]], include_vert: Option<&[bool]>) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv || include_vert.is_some_and(|m| !(m[a] || m[b] || m[c])) {
            continue;
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            adj[u].push(v);
            adj[v].push(u);
        }
    }
    for nbrs in &mut adj {
        if !nbrs.is_empty() {
            nbrs.sort_unstable();
            nbrs.dedup();
        }
    }
    adj
}

/// Exact deterministic BFS topological ring distance from `seed_mask` up to `max_hops`.
/// Seed vertices return `0`; vertices beyond `max_hops` return `max_hops.saturating_add(1)`.
pub(crate) fn compute_ring_hops(adj: &[Vec<usize>], seed_mask: &[bool], max_hops: u32) -> Vec<u32> {
    let nv = adj.len();
    let mut dist = vec![max_hops.saturating_add(1); nv];
    let mut queue: VecDeque<usize> = VecDeque::new();
    for (v, &is_seed) in seed_mask.iter().enumerate().take(nv) {
        if is_seed {
            dist[v] = 0;
            queue.push_back(v);
        }
    }
    while let Some(u) = queue.pop_front() {
        let du = dist[u];
        if du >= max_hops {
            continue;
        }
        let next_d = du + 1;
        for &nb in &adj[u] {
            if nb < nv && dist[nb] > next_d {
                dist[nb] = next_d;
                queue.push_back(nb);
            }
        }
    }
    dist
}

/// Configuration for a deterministic local [`FairnessCage`] relaxation pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FairnessCageConfig {
    pub lambda: f64,
    pub mu: f64,
    pub passes: usize,
    pub lock_x_midline: bool,
    pub lock_x: bool,
    pub lock_y: bool,
    pub lock_z: bool,
    pub preserve_y_range: bool,
    pub max_disp_m: f64,
    pub max_retreat_z_m: Option<f64>,
}

/// Reusable local surface fairness cage with per-vertex soft weights, hard pins, and axis locks.
pub(crate) struct FairnessCage {
    pub config: FairnessCageConfig,
    pub weights: Vec<f64>,
    pub pinned: Vec<bool>,
    pub lock_y_vert: Vec<bool>,
}

impl FairnessCage {
    pub(crate) fn new(nv: usize, config: FairnessCageConfig) -> Self {
        Self { config, weights: vec![0.0; nv], pinned: vec![false; nv], lock_y_vert: vec![false; nv] }
    }

    #[inline]
    pub(crate) fn is_active(&self, v: usize) -> bool {
        !self.pinned[v] && self.weights[v] > 1e-4
    }

    #[inline]
    fn enforce_axis_locks(&self, moved: &mut D3, orig: D3, lock_y: bool) {
        if self.config.lock_x {
            moved[0] = orig[0];
        } else if self.config.lock_x_midline && orig[0].abs() <= 1e-6 {
            moved[0] = 0.0;
        }
        if lock_y {
            moved[1] = orig[1];
        }
        if self.config.lock_z {
            moved[2] = orig[2];
        }
    }

    /// Runs deterministic inverse-edge-length weighted Jacobi relaxation in place.
    pub(crate) fn apply(&self, positions: &mut [D3], adj: &[Vec<usize>]) {
        let nv = positions.len();
        if nv == 0
            || self.config.passes == 0
            || adj.len() < nv
            || self.weights.len() < nv
            || self.pinned.len() < nv
            || self.lock_y_vert.len() < nv
            || !self.config.lambda.is_finite()
            || !self.config.mu.is_finite()
            || !self.config.max_disp_m.is_finite()
        {
            return;
        }
        let active: Vec<usize> = (0..nv)
            .filter(|&v| self.is_active(v) && !adj[v].is_empty() && positions[v].iter().all(|c| c.is_finite()))
            .collect();
        if active.is_empty() {
            return;
        }
        let orig: Vec<D3> = positions.to_vec();
        let (mut y_min, mut y_max) = (f64::INFINITY, f64::NEG_INFINITY);
        if self.config.preserve_y_range {
            for &v in &active {
                y_min = y_min.min(orig[v][1]);
                y_max = y_max.max(orig[v][1]);
            }
        }
        let steps = if self.config.mu.abs() > 1e-12 { [self.config.lambda, self.config.mu] } else { [self.config.lambda, 0.0] };
        let mut scratch: Vec<D3> = vec![[0.0; 3]; active.len()];
        for _ in 0..self.config.passes {
            for (si, &step) in steps.iter().enumerate() {
                if step.abs() <= 1e-12 {
                    continue;
                }
                let end_of_pair = si == 1 || steps[1].abs() <= 1e-12;
                for (slot, &v) in scratch.iter_mut().zip(&active) {
                    let p = positions[v];
                    let (mut sum, mut wsum) = ([0.0f64; 3], 0.0f64);
                    for &nb in &adj[v] {
                        if nb >= nv {
                            continue;
                        }
                        let q = positions[nb];
                        if !q.iter().all(|c| c.is_finite()) {
                            continue;
                        }
                        let ew = 1.0 / dist3(q, p).max(1e-4);
                        sum = add(sum, scale(q, ew));
                        wsum += ew;
                    }
                    if wsum <= 1e-12 {
                        *slot = p;
                        continue;
                    }
                    let mut moved = add(p, scale(sub(scale(sum, 1.0 / wsum), p), step * self.weights[v]));
                    let lock_y = self.config.lock_y || self.lock_y_vert[v];
                    self.enforce_axis_locks(&mut moved, orig[v], lock_y);
                    if end_of_pair {
                        if self.config.preserve_y_range && !lock_y {
                            moved[1] = moved[1].clamp(y_min, y_max);
                        }
                        if let Some(max_back) = self.config.max_retreat_z_m {
                            moved[2] = moved[2].max(orig[v][2] - max_back);
                        }
                        if self.config.max_disp_m > 0.0 {
                            let mag = dist3(moved, orig[v]);
                            if mag > self.config.max_disp_m {
                                moved = add(orig[v], scale(sub(moved, orig[v]), self.config.max_disp_m / mag));
                            }
                        }
                        self.enforce_axis_locks(&mut moved, orig[v], lock_y);
                    }
                    *slot = moved;
                }
                for (&v, &moved) in active.iter().zip(&scratch) {
                    positions[v] = moved;
                }
            }
        }
    }
}

/// Applies the two surgical rest-pose facial fairness cages (glabella dimple elimination and
/// medial-orbital / nasal-sidewall crease smoothing) on `shape` with optional semantic triangle
/// loop provenance (`tri_loops`) for explicit loop-level hard-pinning and `face.brow_ridge` Y-locking.
pub(crate) fn apply_facial_fairness_cages_with_loops(
    shape: &mut Shape,
    lm: &HeadLandmarks,
    tri_loops: Option<&[Option<String>]>,
) {
    let nv = shape.positions.len();
    if nv == 0 || shape.tris.is_empty() {
        return;
    }
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(glab), Some(sel), Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.face.glabella"), pt("head.face.sellion"), pt("head.eye_l.inner"),
        pt("head.eye_l.outer"), pt("head.eye_l.lower"), pt("head.eye_l.upper"),
    ) else {
        return;
    };
    let s = lm.face_scale.max(0.5);
    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * s, glab[2]]);
    let brow_in = pt("head.brow_l.inner").unwrap_or([ei[0] * 0.62, glab[1] - 0.002 * s, brow_pk[2]]);

    let mut positions: Vec<D3> = shape.positions.iter().map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]).collect();
    let (mut is_oral, mut is_eye_socket) = (vec![false; nv], vec![false; nv]);
    let (mut is_eyelid_up, mut is_eyelid_lo, mut is_brow_ridge, mut is_nose) =
        (vec![false; nv], vec![false; nv], vec![false; nv], vec![false; nv]);
    let loops_valid = tri_loops.filter(|tl| tl.len() == shape.tris.len());
    let has_loops = loops_valid.is_some();

    for (ti, &t) in shape.tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        if shape.tags.get(ti).copied().unwrap_or(0) == TAG_ORAL {
            for idx in [a, b, c] { is_oral[idx] = true; }
        }
        if let Some(name) = loops_valid.and_then(|l| l[ti].as_deref()) {
            let target = match name {
                "face.eye_socket" => Some(&mut is_eye_socket),
                "face.eyelid_upper" => Some(&mut is_eyelid_up),
                "face.eyelid_lower" => Some(&mut is_eyelid_lo),
                "face.brow_ridge" => Some(&mut is_brow_ridge),
                "face.nose" => Some(&mut is_nose),
                _ => None,
            };
            if let Some(mask) = target {
                for idx in [a, b, c] { mask[idx] = true; }
            }
        }
    }

    let in_roi: Vec<bool> = positions
        .iter()
        .map(|p| p[1] >= el[1] - 0.025 * s && p[1] <= glab[1] + 0.050 * s && p[0].abs() <= eo[0] + 0.030 * s && p[2] >= ei[2] - 0.045 * s)
        .collect();
    let adj = build_adjacency(nv, &shape.tris, Some(&in_roi));

    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_ry = (0.5 * (eu[1] - el[1])).max(0.005 * s);
    let r_sac_g = lm.eye_radius + 0.0022 * s;
    let fissure_metrics = |p: D3| -> (f64, bool) {
        let ax = p[0].abs();
        let tilt_y = (eo[1] - ei[1]) * ((ax - eye_c[0]) / (2.0 * eye_rx)).clamp(-0.6, 0.6);
        let (dex, dey) = ((ax - eye_c[0]) / (eye_rx * 1.06), (p[1] - (eye_c[1] + tilt_y)) / (eye_ry * 1.14));
        let (sx, sy) = ((ax - eye_c[0]) / r_sac_g, (p[1] - eye_c[1]) / r_sac_g);
        let in_sac = (sx * sx + sy * sy).sqrt() < 1.14 && p[2] < eo[2] && p[2] > eye_c[2] - 0.032 * s;
        ((dex * dex + dey * dey).sqrt(), in_sac)
    };

    // --- Cage 1: Glabella dimple elimination (Z-only damped harmonic membrane; Y strictly locked
    // for `BROW_TO_LID_RATIO <= 2.80`, lateral brow crest pinned for `ORBIT_DEPTH_L`). Pins
    // `face.nose` below `glab - 2 mm` and the orbital fissure (`r_fiss <= 1.56`) so AU4 `frown`
    // nasal-bridge area (`>= 0.50`) and tall-archetype `WINK` seal (`0 px`) stay untouched while
    // smoothly filling both glabella dimples above the brows.
    let mut cage1 = FairnessCage::new(nv, FairnessCageConfig {
        lambda: 0.42, mu: -0.14, passes: 64, lock_x_midline: true, lock_x: true, lock_y: true,
        lock_z: false, preserve_y_range: true, max_disp_m: 0.0045 * s, max_retreat_z_m: Some(0.0008 * s),
    });
    let g_x_hi = (brow_pk[0] * 0.88).max(0.017 * s);
    let g_x_out = (brow_pk[0] * 0.54).clamp(0.009 * s, g_x_hi - 0.004 * s);
    let g_y_lo = (glab[1] - 0.0045 * s).max(sel[1] + 0.0065 * s).max(eu[1] + 0.0035 * s);
    let g_y_hi = (glab[1] + 0.0360 * s).max(g_y_lo + 0.0120 * s);
    let g_y_in = (g_y_lo + 0.0070 * s).min(glab[1] + 0.0040 * s).max(g_y_lo + 0.0020 * s);
    let g_y_out = (glab[1] + 0.0220 * s).min(g_y_hi - 0.0060 * s).max(g_y_in + 0.0020 * s);

    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        let (r_fiss, in_sac) = fissure_metrics(p);
        let loop_eye = has_loops && (is_eye_socket[vi] || is_eyelid_up[vi] || is_eyelid_lo[vi]);
        let loop_nose_lo = has_loops && is_nose[vi] && p[1] < glab[1] - 0.0015 * s;
        let pinned = is_oral[vi] || ax >= g_x_hi || loop_eye || loop_nose_lo || r_fiss <= 1.56 || in_sac || p[1] <= g_y_lo || p[1] >= g_y_hi;
        cage1.pinned[vi] = pinned;
        if !pinned && p[2] > ei[2] - 0.005 * s {
            let wx = 1.0 - smootherstep(g_x_out, g_x_hi, ax);
            let wy = smootherstep(g_y_lo, g_y_in, p[1]) * (1.0 - smootherstep(g_y_out, g_y_hi, p[1]));
            let wz = smootherstep(ei[2] - 0.005 * s, ei[2] + 0.003 * s, p[2]);
            let w_fiss = smootherstep(1.56, 1.88, r_fiss);
            cage1.weights[vi] = (wx * wy * wz * w_fiss).clamp(0.0, 1.0);
        }
    }
    cage1.apply(&mut positions, &adj);

    // --- Cage 2: Medial-orbital / nasal-sidewall crease smoothing (topological-ring C2 ramp from
    // protected eyelid/socket/canthus/midline seed mask; Y locked on `face.brow_ridge` & upper lid).
    let sock_hops = if has_loops { compute_ring_hops(&adj, &is_eye_socket, 4) } else { vec![5u32; nv] };
    let mut eye_seed = vec![false; nv];
    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        let p_abs = [ax, p[1], p[2]];
        let (r_fiss, in_sac) = fissure_metrics(p);
        let (d_ei, d_eo) = (dist3(p_abs, ei), dist3(p_abs, eo));
        let loop_lid_core = has_loops && (is_eye_socket[vi] || ((is_eyelid_up[vi] || is_eyelid_lo[vi]) && sock_hops[vi] <= 3));
        let canth_pin = d_eo <= 0.0035 * s || d_ei <= 0.0020 * s || (d_ei <= 0.0035 * s && ax >= ei[0] - 0.0014 * s);
        eye_seed[vi] = is_oral[vi] || ax <= 0.0012 * s || loop_lid_core || r_fiss <= 1.08 || in_sac || canth_pin;
    }
    let hops = compute_ring_hops(&adj, &eye_seed, 6);

    let mut cage2 = FairnessCage::new(nv, FairnessCageConfig {
        lambda: 0.36, mu: -0.28, passes: 20, lock_x_midline: true, lock_x: false, lock_y: false,
        lock_z: false, preserve_y_range: true, max_disp_m: 0.0028 * s, max_retreat_z_m: None,
    });
    let (m_x_lo, m_x_hi) = (0.0055 * s, ei[0] + 0.0055 * s);
    let (m_y_lo, m_y_hi) = (el[1] - 0.0050 * s, brow_in[1] - 0.0020 * s);

    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        cage2.lock_y_vert[vi] = (has_loops && (is_brow_ridge[vi] || is_eyelid_up[vi])) || p[1] >= eu[1] - 0.0010 * s;
        let pinned = eye_seed[vi] || hops[vi] <= 1;
        cage2.pinned[vi] = pinned;
        if !pinned && ax > m_x_lo && ax < m_x_hi && p[1] > m_y_lo && p[1] < m_y_hi && p[2] > ei[2] - 0.0080 * s {
            let w_hop = smootherstep(1.5, 4.0, f64::from(hops[vi]));
            let wx = smootherstep(m_x_lo, m_x_lo + 0.0035 * s, ax) * (1.0 - smootherstep(ei[0] - 0.0015 * s, m_x_hi, ax));
            let wy = smootherstep(m_y_lo, m_y_lo + 0.0040 * s, p[1]) * (1.0 - smootherstep(m_y_hi - 0.0040 * s, m_y_hi, p[1]));
            let wz = smootherstep(ei[2] - 0.0080 * s, ei[2] - 0.0010 * s, p[2]);
            cage2.weights[vi] = (w_hop * wx * wy * wz).clamp(0.0, 1.0);
        }
    }
    cage2.apply(&mut positions, &adj);

    for (vi, (dst, src)) in shape.positions.iter_mut().zip(positions).enumerate() {
        if cage1.is_active(vi) || cage2.is_active(vi) {
            *dst = canon([src[0] as f32, src[1] as f32, src[2] as f32]);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::dmath;

    fn make_grid(nx: usize, ny: usize, step: f64) -> (Vec<D3>, Vec<[u32; 3]>) {
        let pos = (0..ny).flat_map(|iy| (0..nx).map(move |ix| [ix as f64 * step, iy as f64 * step, 0.0])).collect();
        let mut tris = Vec::with_capacity((nx - 1) * (ny - 1) * 2);
        for iy in 0..(ny - 1) {
            for ix in 0..(nx - 1) {
                let v00 = (iy * nx + ix) as u32;
                let v01 = ((iy + 1) * nx + ix) as u32;
                tris.push([v00, v00 + 1, v01 + 1]);
                tris.push([v00, v01 + 1, v01]);
            }
        }
        (pos, tris)
    }

    fn pin_border(cage: &mut FairnessCage, nx: usize, ny: usize, margin: usize) {
        for iy in 0..ny {
            for ix in 0..nx {
                let v = iy * nx + ix;
                let border = ix < margin || ix + margin >= nx || iy < margin || iy + margin >= ny;
                cage.pinned[v] = border;
                cage.weights[v] = if border { 0.0 } else { 1.0 };
            }
        }
    }

    fn peak_dihedral_deg(pos: &[D3], tris: &[[u32; 3]]) -> f64 {
        let mut edge_normals: BTreeMap<(u32, u32), Vec<D3>> = BTreeMap::new();
        for &t in tris {
            let (ab, ac) = (sub(pos[t[1] as usize], pos[t[0] as usize]), sub(pos[t[2] as usize], pos[t[0] as usize]));
            let n = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l <= 1e-12 { continue; }
            let un = scale(n, 1.0 / l);
            for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                edge_normals.entry((u.min(v), u.max(v))).or_default().push(un);
            }
        }
        edge_normals.values().filter(|ns| ns.len() == 2).fold(0.0f64, |peak, ns| {
            let d = (ns[0][0] * ns[1][0] + ns[0][1] * ns[1][1] + ns[0][2] * ns[1][2]).clamp(-1.0, 1.0);
            peak.max(dmath::acos_f64(d) * (180.0 / dmath::PI))
        })
    }

    #[test]
    fn concave_dimple_fills_smoothly_with_zero_pin_and_y_drift() {
        let (nx, ny, step) = (11usize, 11usize, 0.005);
        let (mut pos, tris) = make_grid(nx, ny, step);
        let (cx, cy, radius) = (5.0 * step, 5.0 * step, 3.2 * step);
        for p in &mut pos {
            let r = ((p[0] - cx) * (p[0] - cx) + (p[1] - cy) * (p[1] - cy)).sqrt();
            if r < radius { p[2] = -0.005 * (1.0 - smootherstep(0.0, radius, r)); }
        }
        let orig = pos.clone();
        let adj = build_adjacency(pos.len(), &tris, None);
        let mut cage = FairnessCage::new(pos.len(), FairnessCageConfig {
            lambda: 0.42, mu: -0.10, passes: 68, lock_x_midline: false, lock_x: true,
            lock_y: true, lock_z: false, preserve_y_range: true, max_disp_m: 0.0055, max_retreat_z_m: None,
        });
        pin_border(&mut cage, nx, ny, 2);
        let before_depth = -orig[5 * nx + 5][2];
        cage.apply(&mut pos, &adj);
        let after_depth = -pos[5 * nx + 5][2];
        assert!(after_depth < 0.25 * before_depth, "expected >75% reduction: before={:.3} mm after={:.3} mm", before_depth * 1e3, after_depth * 1e3);
        for (v, ((p, o), &pin)) in pos.iter().zip(&orig).zip(&cage.pinned).enumerate() {
            assert_eq!(p[1].to_bits(), o[1].to_bits(), "Y drift at v={v}");
            assert_eq!(p[0].to_bits(), o[0].to_bits(), "X drift at v={v}");
            if pin { assert_eq!(p.map(f64::to_bits), o.map(f64::to_bits), "pin drift at v={v}"); }
        }
    }

    #[test]
    fn step_crease_relaxes_dihedral_while_ring_0_and_1_stay_pinned() {
        let (nx, ny, step) = (13usize, 9usize, 0.002);
        let (mut pos, tris) = make_grid(nx, ny, step);
        for iy in 0..ny { for ix in 6..nx { pos[iy * nx + ix][2] = 0.002; } }
        let orig = pos.clone();
        let adj = build_adjacency(pos.len(), &tris, None);
        let mut seed = vec![false; pos.len()];
        for iy in 0..ny {
            seed[iy * nx] = true;
            seed[iy * nx + (nx - 2)] = true;
            seed[iy * nx + (nx - 1)] = true;
        }
        let hops = compute_ring_hops(&adj, &seed, 6);
        let mut cage = FairnessCage::new(pos.len(), FairnessCageConfig {
            lambda: 0.36, mu: -0.28, passes: 20, lock_x_midline: false, lock_x: false,
            lock_y: true, lock_z: false, preserve_y_range: true, max_disp_m: 0.0028, max_retreat_z_m: None,
        });
        for (v, &h) in hops.iter().enumerate() {
            cage.pinned[v] = h <= 1;
            cage.weights[v] = if h <= 1 { 0.0 } else { smootherstep(1.5, 4.0, f64::from(h)) };
        }
        let before_deg = peak_dihedral_deg(&pos, &tris);
        cage.apply(&mut pos, &adj);
        let after_deg = peak_dihedral_deg(&pos, &tris);
        assert!(after_deg < 0.60 * before_deg, "expected sharp dihedral drop: before={before_deg:.2} deg after={after_deg:.2} deg");
        for (v, (&h, (p, o))) in hops.iter().zip(pos.iter().zip(&orig)).enumerate() {
            if h <= 1 { assert_eq!(p.map(f64::to_bits), o.map(f64::to_bits), "ring {h} moved at v={v}"); }
        }
    }

    #[test]
    fn fairness_cage_is_bit_identical_deterministic() {
        let (nx, ny, step) = (11usize, 11usize, 0.004);
        let (mut a, tris) = make_grid(nx, ny, step);
        for iy in 0..ny { for ix in 5..nx { a[iy * nx + ix][2] = -0.003; } }
        let mut b = a.clone();
        let adj = build_adjacency(a.len(), &tris, None);
        let mut cage = FairnessCage::new(a.len(), FairnessCageConfig {
            lambda: 0.38, mu: -0.24, passes: 24, lock_x_midline: true, lock_x: false,
            lock_y: false, lock_z: false, preserve_y_range: true, max_disp_m: 0.0035, max_retreat_z_m: None,
        });
        pin_border(&mut cage, nx, ny, 1);
        cage.apply(&mut a, &adj);
        cage.apply(&mut b, &adj);
        for (vi, (pa, pb)) in a.iter().zip(&b).enumerate() {
            assert_eq!(pa.map(f64::to_bits), pb.map(f64::to_bits), "nondeterminism at v={vi}");
        }
    }

    #[test]
    fn facial_fairness_cages_with_loops_pins_eye_and_nose_loops() {
        let (nx, ny, step) = (9usize, 9usize, 0.004);
        let (pos_d, tris) = make_grid(nx, ny, step);
        let mut positions: Vec<[f32; 3]> = pos_d
            .iter()
            .map(|p| [(p[0] - 0.016) as f32, (p[1] + 1.682) as f32, 0.095])
            .collect();
        positions[4 * nx + 4][2] = 0.091;
        let orig = positions.clone();
        let mut shape = Shape { positions, tris: tris.clone(), ..Shape::default() };
        let mut tri_loops: Vec<Option<String>> = vec![Some("face.forehead".into()); tris.len()];
        tri_loops[0] = Some("face.eye_socket".into());
        tri_loops[tris.len() - 1] = Some("face.brow_ridge".into());
        let points = BTreeMap::from([
            ("head.face.glabella".into(), [0.0, 1.696, 0.095]),
            ("head.face.sellion".into(), [0.0, 1.684, 0.092]),
            ("head.eye_l.inner".into(), [0.017, 1.678, 0.088]),
            ("head.eye_l.outer".into(), [0.045, 1.679, 0.082]),
            ("head.eye_l.lower".into(), [0.031, 1.673, 0.086]),
            ("head.eye_l.upper".into(), [0.031, 1.683, 0.086]),
            ("head.brow_l.peak".into(), [0.036, 1.699, 0.092]),
        ]);
        let lm = HeadLandmarks {
            points, head_origin: [0.0, 1.70, 0.0], vertex: [0.0, 1.82, 0.0], neck_head: [0.0, 1.60, 0.0],
            neck_base_half: [0.06, 0.06], neck_mid_radius: 0.055, neck_bottom_y: 1.56, head_half: [0.075, 0.095],
            head_square: 2.0, eye_radius: 0.012, eye_opening: 0.028, eye_height: 0.010, nose_root: 0.014,
            ear_length: 0.062, ear_breadth: 0.032, ear_protrusion: 0.018, ear_thickness: 0.008, face_scale: 1.0,
        };
        apply_facial_fairness_cages_with_loops(&mut shape, &lm, Some(&tri_loops));
        assert!(shape.positions[4 * nx + 4][2] > orig[4 * nx + 4][2], "glabella dimple should lift");
        for vi in tris[0] {
            assert_eq!(shape.positions[vi as usize], orig[vi as usize], "eye_socket vertex moved");
        }
        for vi in tris[tris.len() - 1] {
            assert_eq!(shape.positions[vi as usize][1], orig[vi as usize][1], "brow_ridge Y moved");
        }
    }
}
