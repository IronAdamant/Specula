//! Deterministic in-process multi-objective optimizer (`opt_sweep`) for coupled parametric
//! anatomy, geometry, and asset calibration.
//!
//! Eliminates slow edit-compile-measure oscillation loops across opposing verification gates:
//! 1. **Stage 1 (Coordinate-Pattern Search)**: adaptive axis search with Hooke-Jeeves pattern
//!    extrapolation and step halving (`step *= 0.5` down to `min_step`), clamped to `[min, max]`.
//! 2. **Stage 2 (Nelder-Mead Simplex Refinement)**: deterministic simplex polish (reflection `1.0`,
//!    expansion `2.0`, contraction `0.5`, shrink `0.5`) starting from the Stage-1 optimum,
//!    navigating coupled diagonal ridges strictly within `[min, max]`.
//! 3. **Stage 3 (Finite-Difference Sensitivity)**: automatic `+step / 4` probe table around
//!    `best_params` reporting exact `param delta -> metric deltas` for every tracked gate.
//!
//! Determinism: pure IEEE-754 basic arithmetic, `BTreeMap` ordering only, zero external crates,
//! zero threads, zero wall-clock calls, and fail-closed rejection of non-finite evaluations.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Score floor separating finite infeasible evaluations from feasible ones while preserving a
/// monotonic violation gradient toward the feasible region.
const INFEASIBLE_BASE: f64 = -1.0e6;
/// Secondary-cost weight among feasible points (`worst_margin - 0.01 * secondary_cost`) so search
/// selects Pareto-safe interior headroom rather than hugging a gate threshold.
const SECONDARY_WEIGHT: f64 = 0.01;
const MIN_SCALE: f64 = 1.0e-9;
const EPS: f64 = 1.0e-15;
const NM_REFLECT: f64 = 1.0;
const NM_EXPAND: f64 = 2.0;
const NM_CONTRACT: f64 = 0.5;
const NM_SHRINK: f64 = 0.5;

/// Bounded search specification for one scalar parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamSpec {
    pub name: Cow<'static, str>,
    pub min: f64,
    pub max: f64,
    pub initial: f64,
    pub step: f64,
}

impl ParamSpec {
    /// Creates a [`ParamSpec`] from a static or owned dynamic parameter path.
    pub fn new(name: impl Into<Cow<'static, str>>, min: f64, max: f64, initial: f64, step: f64) -> Self {
        Self { name: name.into(), min, max, initial, step }
    }
    fn bounds(&self) -> (f64, f64) {
        let a = if self.min.is_finite() { self.min } else { 0.0 };
        let b = if self.max.is_finite() { self.max } else { a };
        if a <= b { (a, b) } else { (b, a) }
    }

    /// Clamps `value` into `[min, max]`, falling back to [`Self::initial_clamped`] if non-finite.
    pub fn clamp(&self, value: f64) -> f64 {
        let (lo, hi) = self.bounds();
        if value.is_finite() { value.clamp(lo, hi) } else { self.initial_clamped() }
    }

    /// Returns `initial` clamped into `[min, max]` (or the midpoint if `initial` is non-finite).
    pub fn initial_clamped(&self) -> f64 {
        let (lo, hi) = self.bounds();
        if self.initial.is_finite() { self.initial.clamp(lo, hi) } else { 0.5 * lo + 0.5 * hi }
    }

    /// Positive initial search step clamped to parameter span (`0.0` for pinned parameters).
    pub fn effective_step(&self) -> f64 {
        let (lo, hi) = self.bounds();
        let half_span = (0.5 * hi - 0.5 * lo).max(0.0);
        if half_span <= 0.5 * EPS { return 0.0; }
        let span = hi - lo;
        if span.is_finite() {
            if self.step.is_finite() && self.step > 0.0 { self.step.min(span) } else { 0.1 * span }
        } else if self.step.is_finite() && self.step > 0.0 {
            self.step
        } else {
            0.2 * half_span
        }
    }
}

/// One measured verification gate with optional lower/upper bounds and normalization scale.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstraintGate {
    pub name: Cow<'static, str>,
    pub value: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub scale: f64,
}

impl ConstraintGate {
    /// Creates a [`ConstraintGate`] from a static or owned dynamic gate name.
    pub fn new(name: impl Into<Cow<'static, str>>, value: f64, min: Option<f64>, max: Option<f64>, scale: f64) -> Self {
        Self { name: name.into(), value, min, max, scale }
    }
    /// Returns `true` iff `value`, `scale`, and all present bounds are finite and satisfied.
    pub fn is_feasible(&self) -> bool {
        self.value.is_finite()
            && self.scale.is_finite()
            && self.min.is_none_or(|lo| lo.is_finite() && self.value >= lo)
            && self.max.is_none_or(|hi| hi.is_finite() && self.value <= hi)
    }

    /// Signed safety margin normalized by `scale.max(1e-9)`: negative = violation,
    /// positive = interior headroom, `f64::NEG_INFINITY` = non-finite input (fail-closed).
    pub fn signed_margin(&self) -> f64 {
        if !self.value.is_finite() || !self.scale.is_finite() { return f64::NEG_INFINITY; }
        let denom = self.scale.max(MIN_SCALE);
        let lo_m = self.min.map(|lo| if lo.is_finite() { (self.value - lo) / denom } else { f64::NEG_INFINITY });
        let hi_m = self.max.map(|hi| if hi.is_finite() { (hi - self.value) / denom } else { f64::NEG_INFINITY });
        let raw = match (lo_m, hi_m) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => 0.0,
        };
        if raw.is_finite() { raw } else { f64::NEG_INFINITY }
    }
}

/// Result of evaluating one candidate parameter vector across all verification gates.
#[derive(Clone, Debug, PartialEq)]
pub struct EvalOutcome {
    pub gates: Vec<ConstraintGate>,
    pub secondary_cost: f64,
}

impl EvalOutcome {
    /// Returns `true` iff `secondary_cost` and every gate margin are finite.
    pub fn is_valid(&self) -> bool {
        self.secondary_cost.is_finite() && self.gates.iter().all(|g| g.signed_margin().is_finite())
    }

    /// Returns `true` iff every gate is feasible and all numeric fields are finite.
    pub fn feasible(&self) -> bool {
        self.secondary_cost.is_finite() && self.gates.iter().all(ConstraintGate::is_feasible)
    }

    /// Minimum normalized [`ConstraintGate::signed_margin`] across all gates.
    pub fn worst_margin(&self) -> f64 {
        if !self.secondary_cost.is_finite() { return f64::NEG_INFINITY; }
        if self.gates.is_empty() { return 0.0; }
        self.gates.iter().map(ConstraintGate::signed_margin).fold(f64::INFINITY, f64::min)
    }

    /// Lexicographic score (higher is better): feasible beats infeasible; among feasible points
    /// maximizes `worst_margin - 0.01 * secondary_cost` to favor interior safety margin.
    pub fn score(&self) -> f64 {
        if !self.is_valid() { return f64::NEG_INFINITY; }
        let worst = self.worst_margin();
        let raw = if self.feasible() {
            worst - SECONDARY_WEIGHT * self.secondary_cost
        } else {
            let neg_sum: f64 = self.gates.iter().map(|g| g.signed_margin().min(0.0)).sum();
            INFEASIBLE_BASE + worst + 0.25 * neg_sum - 1.0e-6 * self.secondary_cost.clamp(-1.0e6, 1.0e6)
        };
        if raw.is_finite() { raw } else { f64::NEG_INFINITY }
    }

    /// Strict deterministic quality order: valid > invalid, feasible > infeasible, then `score`.
    pub fn cmp_quality(&self, other: &Self) -> Ordering {
        let rank = |o: &Self| -> u8 {
            if !o.is_valid() || !o.score().is_finite() { 0 } else if o.feasible() { 2 } else { 1 }
        };
        rank(self).cmp(&rank(other)).then_with(|| self.score().total_cmp(&other.score()))
    }

    /// Returns `true` iff `self` is strictly better than `other`.
    pub fn is_better_than(&self, other: &Self) -> bool { self.cmp_quality(other) == Ordering::Greater }
}

/// Exact finite-difference probe around `best_params` for one parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct SensitivityRow {
    pub param: Cow<'static, str>,
    pub delta: f64,
    pub metric_deltas: BTreeMap<String, f64>,
}

impl SensitivityRow {
    /// Partial derivative `d(metric) / d(param)` when `delta` is non-zero.
    pub fn slope(&self, metric: &str) -> Option<f64> {
        if self.delta.abs() <= EPS { return None; }
        self.metric_deltas.get(metric).map(|&dm| dm / self.delta)
    }
}

/// Summary produced by [`ParametricSweep::run`].
#[derive(Clone, Debug, PartialEq)]
pub struct SweepReport {
    pub best_params: Vec<f64>,
    pub best_outcome: EvalOutcome,
    pub evaluations: usize,
    pub feasible_count: usize,
    pub sensitivity: Vec<SensitivityRow>,
}

/// Deterministic three-stage multi-objective optimizer (coordinate-pattern -> Nelder-Mead ->
/// finite-difference sensitivity).
#[derive(Clone, Debug)]
pub struct ParametricSweep {
    params: Vec<ParamSpec>,
    max_evals: usize,
    min_step_ratio: f64,
    simplex_tol: f64,
}

impl ParametricSweep {
    /// Creates a sweep with defaults (`max_evals = 200`, `min_step_ratio = 0.5`, `simplex_tol = 5e-3`).
    pub fn new(params: Vec<ParamSpec>) -> Self {
        Self { params, max_evals: 200, min_step_ratio: 0.5, simplex_tol: 5.0e-3 }
    }

    /// Sets the total evaluation cap (clamped to `>= 1`).
    pub fn with_max_evals(mut self, max_evals: usize) -> Self { self.max_evals = max_evals.max(1); self }

    /// Sets Stage-1 adaptive halving floor as a fraction of each parameter's `step`.
    pub fn with_min_step_ratio(mut self, ratio: f64) -> Self {
        if ratio.is_finite() && ratio > 0.0 { self.min_step_ratio = ratio.clamp(1.0e-6, 1.0); }
        self
    }

    /// Sets Stage-2 Nelder-Mead convergence tolerance (normalized diameter and score spread).
    pub fn with_simplex_tol(mut self, tol: f64) -> Self {
        if tol.is_finite() && tol > 0.0 { self.simplex_tol = tol.clamp(1.0e-12, 1.0); }
        self
    }

    /// Returns the configured parameter specifications.
    pub fn params(&self) -> &[ParamSpec] { &self.params }

    /// Runs Stage 1 (coordinate-pattern), Stage 2 (Nelder-Mead), and Stage 3 (sensitivity).
    pub fn run<F: FnMut(&[f64]) -> EvalOutcome>(&self, eval: F) -> SweepReport {
        let n = self.params.len();
        let cap = self.max_evals.max(1);
        let opt_budget = if cap > n { cap - n } else { cap };
        let mut r = Runner { params: &self.params, eval, evaluations: 0, feasible_count: 0, budget: opt_budget, total_cap: cap };
        if n == 0 {
            let best_outcome = r.eval_raw(&[]);
            return SweepReport { best_params: Vec::new(), best_outcome, evaluations: r.evaluations, feasible_count: r.feasible_count, sensitivity: Vec::new() };
        }
        let s1_min = (2 * n + 1).min(opt_budget);
        let s1_limit = (opt_budget / 2).clamp(s1_min, opt_budget);
        let (s1_x, s1_out, s1_steps) = r.stage1_coordinate_search(s1_limit, self.min_step_ratio);
        let (best_params, best_outcome) = r.stage2_nelder_mead(s1_x, s1_out, &s1_steps, self.simplex_tol);
        let sensitivity = r.stage3_sensitivity(&best_params, &best_outcome);
        SweepReport { best_params, best_outcome, evaluations: r.evaluations, feasible_count: r.feasible_count, sensitivity }
    }
}

struct Vertex(Vec<f64>, EvalOutcome);

fn max_diff(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(&x, &y)| (x - y).abs()).fold(0.0_f64, f64::max)
}

fn simplex_converged(simplex: &[Vertex], init_steps: &[f64], tol: f64) -> bool {
    let (best, worst) = (&simplex[0], &simplex[simplex.len() - 1]);
    let mut max_rel = 0.0_f64;
    for v in &simplex[1..] {
        for (j, &s) in init_steps.iter().enumerate() {
            if s > EPS { max_rel = max_rel.max((v.0[j] - best.0[j]).abs() / s); }
        }
    }
    if max_rel <= tol { return true; }
    let same = best.1.is_valid() && worst.1.is_valid() && best.1.feasible() == worst.1.feasible();
    same && max_rel <= (tol * 10.0).min(0.05) && (best.1.score() - worst.1.score()).abs() <= tol
}

struct Runner<'a, F> {
    params: &'a [ParamSpec],
    eval: F,
    evaluations: usize,
    feasible_count: usize,
    budget: usize,
    total_cap: usize,
}

impl<'a, F: FnMut(&[f64]) -> EvalOutcome> Runner<'a, F> {
    fn has_budget(&self) -> bool { self.evaluations < self.budget }

    fn eval_raw(&mut self, x: &[f64]) -> EvalOutcome {
        let out = (self.eval)(x);
        self.evaluations += 1;
        if out.feasible() { self.feasible_count += 1; }
        out
    }

    fn eval_clamped(&mut self, x: &[f64]) -> (Vec<f64>, EvalOutcome) {
        let clamped: Vec<f64> = self.params.iter().zip(x.iter()).map(|(s, &v)| s.clamp(v)).collect();
        let out = self.eval_raw(&clamped);
        (clamped, out)
    }

    fn combine(&self, origin: &[f64], other: &[f64], factor: f64) -> Vec<f64> {
        self.params.iter().enumerate().map(|(i, s)| s.clamp(origin[i] + factor * (other[i] - origin[i]))).collect()
    }

    fn stage1_coordinate_search(&mut self, limit: usize, min_ratio: f64) -> (Vec<f64>, EvalOutcome, Vec<f64>) {
        let init_x: Vec<f64> = self.params.iter().map(ParamSpec::initial_clamped).collect();
        let (mut best_x, mut best_out) = self.eval_clamped(&init_x);
        let init_steps: Vec<f64> = self.params.iter().map(ParamSpec::effective_step).collect();
        let mut steps = init_steps.clone();
        let min_steps: Vec<f64> = init_steps.iter().map(|&s| s * min_ratio).collect();
        let mut pref = vec![1.0_f64; self.params.len()];

        while self.evaluations < limit && self.has_budget() {
            if !steps.iter().zip(min_steps.iter()).any(|(&s, &ms)| s > EPS && s + EPS >= ms) { break; }
            let prev_x = best_x.clone();
            let mut improved = false;
            for (i, spec) in self.params.iter().enumerate() {
                if self.evaluations >= limit || !self.has_budget() { break; }
                if steps[i] <= EPS || steps[i] + EPS < min_steps[i] { continue; }
                for dir in [pref[i], -pref[i]] {
                    if self.evaluations >= limit || !self.has_budget() { break; }
                    let mut cand = best_x.clone();
                    cand[i] = spec.clamp(best_x[i] + dir * steps[i]);
                    if (cand[i] - best_x[i]).abs() <= EPS { continue; }
                    let (cx, cout) = self.eval_clamped(&cand);
                    if cout.is_better_than(&best_out) {
                        best_x = cx; best_out = cout; pref[i] = dir; improved = true;
                        break;
                    }
                }
            }
            if improved && self.evaluations < limit && self.has_budget() {
                let pat = self.combine(&prev_x, &best_x, 2.0);
                if max_diff(&pat, &best_x) > EPS {
                    let (px, pout) = self.eval_clamped(&pat);
                    if pout.is_better_than(&best_out) { best_x = px; best_out = pout; }
                }
            } else if !improved {
                for s in &mut steps { *s *= 0.5; }
            }
        }
        (best_x, best_out, steps)
    }

    fn stage2_nelder_mead(&mut self, start_x: Vec<f64>, start_out: EvalOutcome, s1_steps: &[f64], tol: f64) -> (Vec<f64>, EvalOutcome) {
        let init_steps: Vec<f64> = self.params.iter().map(ParamSpec::effective_step).collect();
        let mut simplex = Vec::with_capacity(self.params.len() + 1);
        simplex.push(Vertex(start_x.clone(), start_out));
        for (i, spec) in self.params.iter().enumerate() {
            if !self.has_budget() { break; }
            let edge = s1_steps[i].max(0.125 * init_steps[i]);
            if edge <= EPS { continue; }
            let mut vx = start_x.clone();
            vx[i] = spec.clamp(start_x[i] + edge);
            if (vx[i] - start_x[i]).abs() <= EPS { vx[i] = spec.clamp(start_x[i] - edge); }
            if (vx[i] - start_x[i]).abs() <= EPS { continue; }
            let (cx, cout) = self.eval_clamped(&vx);
            simplex.push(Vertex(cx, cout));
        }
        if simplex.len() < 2 { let b = simplex.remove(0); return (b.0, b.1); }
        let mut centroid = vec![0.0; self.params.len()];
        while self.has_budget() {
            simplex.sort_by(|a, b| b.1.cmp_quality(&a.1));
            if simplex_converged(&simplex, &init_steps, tol) || !self.nm_iteration(&mut simplex, &mut centroid) { break; }
        }
        simplex.sort_by(|a, b| b.1.cmp_quality(&a.1));
        let best = simplex.remove(0);
        (best.0, best.1)
    }

    fn nm_iteration(&mut self, simplex: &mut [Vertex], centroid: &mut [f64]) -> bool {
        let m = simplex.len();
        let inv = 1.0 / (m - 1) as f64;
        for (j, c) in centroid.iter_mut().enumerate() { *c = simplex[..m - 1].iter().map(|v| v.0[j]).sum::<f64>() * inv; }
        let worst_x = simplex[m - 1].0.clone();
        let xr_cand = self.combine(centroid, &worst_x, -NM_REFLECT);
        let (xr, out_r) = self.eval_clamped(&xr_cand);

        if out_r.is_better_than(&simplex[0].1) {
            let pick = if self.has_budget() {
                let xe_cand = self.combine(centroid, &xr, NM_EXPAND);
                let (xe, out_e) = self.eval_clamped(&xe_cand);
                if out_e.is_better_than(&out_r) { Vertex(xe, out_e) } else { Vertex(xr, out_r) }
            } else { Vertex(xr, out_r) };
            simplex[m - 1] = pick;
            return true;
        }
        if out_r.cmp_quality(&simplex[m - 2].1) != Ordering::Less && max_diff(&xr, &worst_x) > EPS {
            simplex[m - 1] = Vertex(xr, out_r);
            return true;
        }
        if self.has_budget() {
            let outside = out_r.is_better_than(&simplex[m - 1].1);
            let xc_cand = self.combine(centroid, if outside { &xr } else { &worst_x }, NM_CONTRACT);
            if max_diff(&xc_cand, &worst_x) > EPS {
                let (xc, out_c) = self.eval_clamped(&xc_cand);
                let ok = if outside { out_c.cmp_quality(&out_r) != Ordering::Less } else { out_c.is_better_than(&simplex[m - 1].1) };
                if ok { simplex[m - 1] = Vertex(xc, out_c); return true; }
            }
        }
        let best_x = simplex[0].0.clone();
        let mut any_moved = false;
        for v in &mut simplex[1..] {
            if !self.has_budget() { break; }
            let xs_cand = self.combine(&best_x, &v.0, NM_SHRINK);
            if max_diff(&xs_cand, &v.0) > EPS {
                let (xs, out_s) = self.eval_clamped(&xs_cand);
                *v = Vertex(xs, out_s);
                any_moved = true;
            }
        }
        any_moved
    }

    fn stage3_sensitivity(&mut self, best_x: &[f64], best_out: &EvalOutcome) -> Vec<SensitivityRow> {
        let mut rows = Vec::with_capacity(self.params.len());
        for (i, spec) in self.params.iter().enumerate() {
            let step_q = 0.25 * spec.effective_step();
            let mut probe = best_x.to_vec();
            let fwd = spec.clamp(best_x[i] + step_q);
            let bwd = spec.clamp(best_x[i] - step_q);
            probe[i] = if (fwd - best_x[i]).abs() + EPS >= (bwd - best_x[i]).abs() { fwd } else { bwd };
            let delta = probe[i] - best_x[i];
            let probe_out = if delta.abs() > EPS && self.evaluations < self.total_cap {
                Some(self.eval_clamped(&probe).1)
            } else {
                None
            };
            let emitted_delta = if probe_out.is_some() { delta } else { 0.0 };
            let mut metric_deltas = BTreeMap::new();
            for g in &best_out.gates {
                let dm = probe_out.as_ref().and_then(|po| po.gates.iter().find(|p| p.name == g.name)).map_or(0.0, |p| p.value - g.value);
                metric_deltas.insert(g.name.as_ref().to_owned(), dm);
            }
            if best_out.gates.is_empty() {
                metric_deltas.insert("secondary_cost".to_owned(), probe_out.as_ref().map_or(0.0, |po| po.secondary_cost - best_out.secondary_cost));
            }
            rows.push(SensitivityRow { param: spec.name.clone(), delta: emitted_delta, metric_deltas });
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: impl Into<Cow<'static, str>>, min: f64, max: f64, initial: f64, step: f64) -> ParamSpec {
        ParamSpec::new(name, min, max, initial, step)
    }

    fn gate(name: impl Into<Cow<'static, str>>, value: f64, min: Option<f64>, max: Option<f64>, scale: f64) -> ConstraintGate {
        ConstraintGate::new(name, value, min, max, scale)
    }

    fn wink_specs() -> Vec<ParamSpec> {
        vec![spec("lat_start_mm", 5.5, 9.0, 6.2, 0.5), spec("lat_width_mm", 0.6, 3.0, 1.0, 0.4), spec("z_bias_mm", 0.05, 0.35, 0.08, 0.05)]
    }

    fn eval_wink(p: &[f64]) -> EvalOutcome {
        let (ls, lw, zb) = (p[0], p[1], p[2]);
        let gap = 0.015 * (ls - 6.6) - 0.02 * (zb - 0.16).abs();
        let leak = (ls + lw - 9.6) + 8.0 * (0.15 - zb);
        let (dz, dx, s0, s1, s2) = (zb - 0.15, ls - 7.8, ls - 7.5, lw - 1.6, zb - 0.16);
        let tri = 0.492 + 0.024 * (lw - 1.0) - 0.80 * dz * dz - 0.004 * dx * dx;
        EvalOutcome {
            gates: vec![gate("central_gap_mm", gap, Some(0.01), None, 0.02), gate("lateral_leak_px", leak, None, Some(0.0), 1.0), gate("min_tri_area_ratio", tri, Some(0.50), None, 0.02)],
            secondary_cost: 0.1 * (s0 * s0 + s1 * s1 + s2 * s2),
        }
    }

    #[test]
    fn coupled_three_gate_converges_to_interior_margin() {
        assert!(!eval_wink(&[6.2, 1.0, 0.08]).feasible());
        let rep = ParametricSweep::new(wink_specs()).run(eval_wink);
        assert!(rep.best_outcome.feasible() && rep.best_outcome.worst_margin() > 0.30, "{rep:?}");
        assert!(rep.evaluations < 80, "expected < 80 evals, got {}", rep.evaluations);
        assert!(rep.feasible_count > 0 && rep.feasible_count <= rep.evaluations && rep.sensitivity.len() == 3);
        assert_eq!(eval_wink(&rep.best_params).score().to_bits(), rep.best_outcome.score().to_bits());
    }

    #[test]
    fn bit_identical_determinism_across_repeated_runs() {
        let (r1, r2) = (ParametricSweep::new(wink_specs()).run(eval_wink), ParametricSweep::new(wink_specs()).run(eval_wink));
        assert_eq!((r1.evaluations, r1.feasible_count), (r2.evaluations, r2.feasible_count));
        for (&a, &b) in r1.best_params.iter().zip(r2.best_params.iter()) { assert_eq!(a.to_bits(), b.to_bits()); }
        assert_eq!(r1.best_outcome.score().to_bits(), r2.best_outcome.score().to_bits());
        assert_eq!(r1.best_outcome.worst_margin().to_bits(), r2.best_outcome.worst_margin().to_bits());
        for (a, b) in r1.sensitivity.iter().zip(r2.sensitivity.iter()) {
            assert_eq!((a.param.as_ref(), a.delta.to_bits(), a.metric_deltas.len()), (b.param.as_ref(), b.delta.to_bits(), b.metric_deltas.len()));
            for ((ka, va), (kb, vb)) in a.metric_deltas.iter().zip(b.metric_deltas.iter()) { assert_eq!((ka, va.to_bits()), (kb, vb.to_bits())); }
        }
        // Dynamic owned knob & gate names (`Cow::Owned`) work identically to static strings.
        let dyn_rep = ParametricSweep::new(vec![ParamSpec::new(String::from("parts[0].shape.overrides.jaw_narrow"), 0.8, 1.2, 1.0, 0.05)])
            .run(|p| EvalOutcome { gates: vec![ConstraintGate::new(String::from("dynamic.jaw_margin"), p[0] - 0.9, Some(0.05), Some(0.15), 0.05)], secondary_cost: 0.0 });
        assert!(dyn_rep.best_outcome.feasible() && dyn_rep.sensitivity[0].param == "parts[0].shape.overrides.jaw_narrow");
    }

    #[test]
    fn bounds_clamping_nan_rejection_and_sensitivity_accuracy() {
        let specs = vec![spec("x", 0.0, 1.0, 5.0, 0.4), spec("y", -1.0, 0.5, -3.0, 0.4)];
        let rep = ParametricSweep::new(specs.clone()).run(|p| {
            assert!((0.0..=1.0).contains(&p[0]) && (-1.0..=0.5).contains(&p[1]));
            EvalOutcome {
                gates: vec![gate("m1", 2.0 * p[0] - 3.0 * p[1] + 1.0, Some(0.0), None, 1.0), gate("m2", -0.5 * p[0] + 4.0 * p[1], Some(-5.0), Some(3.0), 1.0)],
                secondary_cost: 0.0,
            }
        });
        assert!(rep.best_outcome.feasible());
        for (s, &v) in specs.iter().zip(rep.best_params.iter()) { assert!((s.min..=s.max).contains(&v)); }

        let (rx, ry) = (&rep.sensitivity[0], &rep.sensitivity[1]);
        assert_eq!((rx.param.as_ref(), ry.param.as_ref()), ("x", "y"));
        assert!((rx.delta.abs() - 0.1).abs() < 1e-12 && (ry.delta.abs() - 0.1).abs() < 1e-12);
        assert!((rx.metric_deltas["m1"] - 2.0 * rx.delta).abs() < 1e-12 && (rx.metric_deltas["m2"] + 0.5 * rx.delta).abs() < 1e-12);
        assert!((ry.metric_deltas["m1"] + 3.0 * ry.delta).abs() < 1e-12 && (ry.metric_deltas["m2"] - 4.0 * ry.delta).abs() < 1e-12);
        assert!((rx.slope("m1").unwrap_or(0.0) - 2.0).abs() < 1e-12);

        let one = |v: f64, c: f64| EvalOutcome { gates: vec![gate("g", v, Some(0.0), None, 1.0)], secondary_cost: c };
        let (nan_out, inf_cost) = (one(f64::NAN, 0.0), one(1.0, f64::INFINITY));
        assert!(!nan_out.feasible() && !inf_cost.feasible());
        assert_eq!((nan_out.score().to_bits(), inf_cost.score().to_bits()), (f64::NEG_INFINITY.to_bits(), f64::NEG_INFINITY.to_bits()));
        assert!(one(0.25, 1.0).is_better_than(&one(0.001, 0.0)) && one(0.001, 0.0).is_better_than(&one(-0.0001, 0.0)) && one(-0.0001, 0.0).is_better_than(&nan_out));

        let nan_sweep = ParametricSweep::new(vec![spec("u", 0.0, 2.0, 0.2, 0.5)])
            .run(|p| one(if p[0] < 0.5 { f64::NAN } else { p[0] - 0.8 }, 0.0));
        assert!(nan_sweep.best_outcome.feasible() && nan_sweep.best_params[0] > 0.8);

        let all_nan = ParametricSweep::new(vec![spec("u", 0.0, 1.0, 0.5, 0.2)]).run(|_| one(f64::NAN, 0.0));
        assert!(!all_nan.best_outcome.feasible() && all_nan.feasible_count == 0);
        assert_eq!(all_nan.best_outcome.score().to_bits(), f64::NEG_INFINITY.to_bits());

        let tight = ParametricSweep::new(wink_specs()).with_max_evals(2).run(eval_wink);
        assert!(tight.evaluations <= 2, "must honor max_evals=2, got {}", tight.evaluations);
        let wide = spec("w", -1.0e308, 1.0e308, f64::NAN, 0.0);
        assert!(wide.initial_clamped().is_finite() && wide.effective_step().is_finite() && wide.effective_step() > 0.0);
    }
}
