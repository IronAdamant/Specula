//! Decoupled local rest-pose surface fairness cages (`caelatura::fairness_cage`).
//!
//! Runs on the subdivided rest-pose facial [`crate::shape::Shape`] AFTER facial plane sculpting and BEFORE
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

mod facial_cages;
mod hand_cage;

pub(crate) use facial_cages::apply_facial_fairness_cages_with_loops;
pub(crate) use hand_cage::apply_hand_fairness_cage;

#[inline]
pub(super) fn dist3(a: D3, b: D3) -> f64 {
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

#[cfg(test)]
mod tests;
