//! Deterministic in-process multi-gate parameter sweep & sensitivity table utility
//! (`coupled-tuning-and-swarm-guardrails`).
//!
//! Replaces slow edit-compile-rebuild coordinate descent when balancing 3+ coupled numeric gates:
//! build the subject mesh/rig once in memory, evaluate 20–200 candidate parameter tuples across
//! a deterministic Cartesian grid (plus optional local coordinate refinement), pick the
//! Pareto-feasible point with maximum worst-case safety margin, and emit a compact Markdown/text
//! sensitivity table.
//!
//! Std-only, `#![forbid(unsafe_code)]`, `BTreeMap` deterministic ordering.

use std::collections::{BTreeMap, BTreeSet};

/// Default L2 regularization weight penalizing drift away from anchor/midpoint parameter values.
pub const DEFAULT_SWEEP_LAMBDA_REG: f64 = 0.10;

/// One bounded, uniformly sampled sweep axis (`steps >= 1`).
#[derive(Clone, Debug, PartialEq)]
pub struct SweepAxis {
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub steps: usize,
}

impl SweepAxis {
    pub const fn new(name: &'static str, min: f64, max: f64, steps: usize) -> Self {
        Self { name, min, max, steps }
    }

    /// Deterministic sample value at `idx in 0..steps.max(1)`.
    pub fn sample(&self, idx: usize) -> f64 {
        let n = self.steps.max(1);
        if n == 1 {
            return self.min;
        }
        let t = idx.min(n - 1) as f64 / (n - 1) as f64;
        self.min + (self.max - self.min) * t
    }
}

/// Direction and acceptable band of a single numeric verification gate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GateBound {
    /// Metric must be `>= limit`; safety margin normalized by `scale`.
    AtLeast { limit: f64, scale: f64 },
    /// Metric must be `<= limit`; safety margin normalized by `scale`.
    AtMost { limit: f64, scale: f64 },
    /// Metric must stay inside `[lo, hi]`; margin is distance to the closer wall normalized by `scale`.
    Range { lo: f64, hi: f64, scale: f64 },
}

impl GateBound {
    /// Signed normalized margin (`>= 0.0` passes, `< 0.0` fails by `-margin * scale`).
    pub fn margin(self, value: f64) -> f64 {
        if !value.is_finite() {
            return f64::NEG_INFINITY;
        }
        match self {
            Self::AtLeast { limit, scale } => (value - limit) / scale.abs().max(1e-9),
            Self::AtMost { limit, scale } => (limit - value) / scale.abs().max(1e-9),
            Self::Range { lo, hi, scale } => {
                (value - lo).min(hi - value) / scale.abs().max(1e-9)
            }
        }
    }
}

/// Named gate specification evaluated on every candidate's metric map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateRule {
    pub metric: &'static str,
    pub bound: GateBound,
}

impl GateRule {
    pub const fn at_least(metric: &'static str, limit: f64, scale: f64) -> Self {
        Self { metric, bound: GateBound::AtLeast { limit, scale } }
    }
    pub const fn at_most(metric: &'static str, limit: f64, scale: f64) -> Self {
        Self { metric, bound: GateBound::AtMost { limit, scale } }
    }
    pub const fn range(metric: &'static str, lo: f64, hi: f64, scale: f64) -> Self {
        Self { metric, bound: GateBound::Range { lo, hi, scale } }
    }
}

/// Evaluated parameter candidate with raw metrics, L2 regularization penalty, and worst-case
/// normalized safety margin.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepCandidate {
    pub params: Vec<f64>,
    pub metrics: BTreeMap<String, f64>,
    pub all_passed: bool,
    pub min_margin: f64,
    pub sum_margin: f64,
    pub l2_penalty: f64,
    pub objective: f64,
}

/// Summary of a completed deterministic in-process parameter sweep.
#[derive(Clone, Debug)]
pub struct SweepReport {
    pub axis_names: Vec<String>,
    pub evaluated: usize,
    pub feasible_count: usize,
    pub best_feasible: Option<SweepCandidate>,
    pub best_overall: Option<SweepCandidate>,
    pub top_candidates: Vec<SweepCandidate>,
    pub validation_error: Option<String>,
}

/// Validates sweep axes and optional anchor values for finiteness, ordering, and uniqueness.
pub fn validate_sweep_axes(axes: &[SweepAxis], anchors: Option<&[f64]>) -> Result<(), String> {
    if axes.is_empty() {
        return Err("ParamSweep requires at least one SweepAxis".into());
    }
    let mut seen = BTreeSet::new();
    for a in axes {
        if a.name.trim().is_empty() || !seen.insert(a.name) {
            return Err(format!("ParamSweep invalid or duplicate axis '{}'", a.name));
        }
        if a.steps == 0 || !a.min.is_finite() || !a.max.is_finite() || a.min > a.max || (a.steps > 1 && a.min >= a.max) {
            return Err(format!("ParamSweep axis '{}' has invalid bounds [{}, {}] or steps={}", a.name, a.min, a.max, a.steps));
        }
    }
    if let Some(anc) = anchors {
        if anc.len() != axes.len() {
            return Err(format!("ParamSweep anchors length {} != axes length {}", anc.len(), axes.len()));
        }
        for (a, &v) in axes.iter().zip(anc) {
            if !v.is_finite() || v < a.min || v > a.max {
                return Err(format!("ParamSweep anchor {v} for '{}' outside [{}, {}]", a.name, a.min, a.max));
            }
        }
    }
    Ok(())
}

/// Anti-Goodhart validator ensuring `gates` are finite, positive-scale, and two-sided (containing
/// both a lower `AtLeast`/`Range` bound and an opposing upper `AtMost`/`Range` bound).
pub fn validate_sweep_gates(gates: &[GateRule]) -> Result<(), String> {
    if gates.is_empty() {
        return Err("anti-Goodhart refusal: ParamSweep has zero gates; two-sided bounds required".into());
    }
    let (mut has_lower, mut has_upper) = (false, false);
    for g in gates {
        if g.metric.trim().is_empty() {
            return Err("ParamSweep gate has empty metric name".into());
        }
        match g.bound {
            GateBound::AtLeast { limit, scale } => {
                if !limit.is_finite() || !scale.is_finite() || scale <= 0.0 {
                    return Err(format!("ParamSweep gate '{}' has non-finite limit or non-positive scale", g.metric));
                }
                has_lower = true;
            }
            GateBound::AtMost { limit, scale } => {
                if !limit.is_finite() || !scale.is_finite() || scale <= 0.0 {
                    return Err(format!("ParamSweep gate '{}' has non-finite limit or non-positive scale", g.metric));
                }
                has_upper = true;
            }
            GateBound::Range { lo, hi, scale } => {
                if !lo.is_finite() || !hi.is_finite() || lo > hi || !scale.is_finite() || scale <= 0.0 {
                    return Err(format!("ParamSweep gate '{}' has invalid Range [{lo}, {hi}] or scale {scale}", g.metric));
                }
                has_lower = true;
                has_upper = true;
            }
        }
    }
    if !has_lower || !has_upper {
        return Err("anti-Goodhart refusal: ParamSweep requires two-sided opposing lower (AtLeast/Range) and upper (AtMost/Range) gates".into());
    }
    Ok(())
}

/// Validated multi-gate grid sweep runner enforcing finite positive L2 regularization and
/// two-sided opposing gate bounds.
#[derive(Clone, Debug)]
pub struct ParamSweep<'a> {
    pub axes: &'a [SweepAxis],
    pub gates: &'a [GateRule],
    pub max_evals: usize,
    pub lambda_reg: f64,
    pub anchors: Option<&'a [f64]>,
}

impl<'a> ParamSweep<'a> {
    pub const fn new(axes: &'a [SweepAxis], gates: &'a [GateRule]) -> Self {
        Self { axes, gates, max_evals: 256, lambda_reg: DEFAULT_SWEEP_LAMBDA_REG, anchors: None }
    }
    pub const fn with_max_evals(mut self, max_evals: usize) -> Self { self.max_evals = max_evals; self }
    pub const fn with_lambda_reg(mut self, lambda_reg: f64) -> Self { self.lambda_reg = lambda_reg; self }
    pub const fn with_anchors(mut self, anchors: &'a [f64]) -> Self { self.anchors = Some(anchors); self }

    pub fn validate(&self) -> Result<(), String> {
        validate_sweep_axes(self.axes, self.anchors)?;
        validate_sweep_gates(self.gates)?;
        if self.max_evals == 0 {
            return Err("ParamSweep requires max_evals >= 1".into());
        }
        if !self.lambda_reg.is_finite() || self.lambda_reg <= 0.0 {
            return Err("ParamSweep requires finite positive lambda_reg > 0.0 (mandatory L2 regularization)".into());
        }
        Ok(())
    }

    pub fn run<F>(&self, mut eval: F) -> Result<SweepReport, String>
    where
        F: FnMut(&[f64]) -> BTreeMap<String, f64>,
    {
        self.validate()?;
        let axis_names: Vec<String> = self.axes.iter().map(|a| a.name.to_owned()).collect();
        let dims: Vec<usize> = self.axes.iter().map(|a| a.steps.max(1)).collect();
        let total = dims.iter().try_fold(1usize, |acc, &d| acc.checked_mul(d)).unwrap_or(self.max_evals);
        let cap = total.min(self.max_evals);
        let mut idxs = vec![0usize; self.axes.len()];
        let mut results = Vec::with_capacity(cap);

        for _ in 0..cap {
            let params: Vec<f64> = self.axes.iter().zip(&idxs).map(|(a, &i)| a.sample(i)).collect();
            let pen = compute_l2_penalty(&params, self.axes, self.anchors, self.lambda_reg);
            let metrics = eval(&params);
            results.push(evaluate_candidate(params, metrics, self.gates, pen));
            for d in (0..dims.len()).rev() {
                idxs[d] += 1;
                if idxs[d] < dims[d] {
                    break;
                }
                idxs[d] = 0;
            }
        }

        let feasible_count = results.iter().filter(|c| c.all_passed).count();
        results.sort_by(better_candidate);
        let best_feasible = results.iter().find(|c| c.all_passed).cloned();
        let best_overall = results.first().cloned();
        results.truncate(8);

        Ok(SweepReport {
            axis_names,
            evaluated: cap,
            feasible_count,
            best_feasible,
            best_overall,
            top_candidates: results,
            validation_error: None,
        })
    }
}

fn compute_l2_penalty(params: &[f64], axes: &[SweepAxis], anchors: Option<&[f64]>, lambda_reg: f64) -> f64 {
    let sum_sq: f64 = params
        .iter()
        .enumerate()
        .zip(axes)
        .map(|((i, &p), ax)| {
            let anc = anchors.and_then(|a| a.get(i).copied()).unwrap_or(0.5 * (ax.min + ax.max));
            let span = (ax.max - ax.min).abs().max(1e-9);
            let d = (p - anc) / span;
            d * d
        })
        .sum();
    lambda_reg * sum_sq
}

fn evaluate_candidate(
    params: Vec<f64>,
    metrics: BTreeMap<String, f64>,
    gates: &[GateRule],
    l2_penalty: f64,
) -> SweepCandidate {
    let mut min_margin = f64::INFINITY;
    let mut sum_margin = 0.0;
    let mut all_passed = true;
    for g in gates {
        let m = metrics
            .get(g.metric)
            .copied()
            .map_or(f64::NEG_INFINITY, |v| g.bound.margin(v));
        if m < 0.0 || !m.is_finite() {
            all_passed = false;
        }
        if m < min_margin {
            min_margin = m;
        }
        sum_margin += m.clamp(-100.0, 100.0);
    }
    if gates.is_empty() {
        min_margin = 0.0;
    }
    let objective = if min_margin.is_finite() { min_margin - l2_penalty } else { f64::NEG_INFINITY };
    SweepCandidate { params, metrics, all_passed, min_margin, sum_margin, l2_penalty, objective }
}

fn better_candidate(a: &SweepCandidate, b: &SweepCandidate) -> std::cmp::Ordering {
    b.all_passed
        .cmp(&a.all_passed)
        .then_with(|| b.objective.total_cmp(&a.objective))
        .then_with(|| b.min_margin.total_cmp(&a.min_margin))
        .then_with(|| b.sum_margin.total_cmp(&a.sum_margin))
}

/// Evaluates every point on the Cartesian product of `axes` in strict deterministic order,
/// enforcing two-sided gates and default positive L2 regularization (`DEFAULT_SWEEP_LAMBDA_REG`).
pub fn run_grid_sweep<F>(
    axes: &[SweepAxis],
    gates: &[GateRule],
    max_evals: usize,
    eval: F,
) -> SweepReport
where
    F: FnMut(&[f64]) -> BTreeMap<String, f64>,
{
    let axis_names: Vec<String> = axes.iter().map(|a| a.name.to_owned()).collect();
    match ParamSweep::new(axes, gates).with_max_evals(max_evals).run(eval) {
        Ok(rep) => rep,
        Err(err) => SweepReport {
            axis_names,
            evaluated: 0,
            feasible_count: 0,
            best_feasible: None,
            best_overall: None,
            top_candidates: Vec::new(),
            validation_error: Some(err),
        },
    }
}

/// Formats a compact, human-readable sensitivity table of the top sweep candidates.
pub fn format_sensitivity_table(report: &SweepReport, gates: &[GateRule]) -> String {
    let mut out = format!(
        "Sweep evaluated={} feasible={}\n",
        report.evaluated, report.feasible_count
    );
    for (rank, cand) in report.top_candidates.iter().enumerate() {
        let ps: Vec<String> = report
            .axis_names
            .iter()
            .zip(&cand.params)
            .map(|(n, v)| format!("{n}={v:.4}"))
            .collect();
        let ms: Vec<String> = gates
            .iter()
            .map(|g| {
                let v = cand.metrics.get(g.metric).copied().unwrap_or(f64::NAN);
                format!("{}={v:.3}", g.metric)
            })
            .collect();
        out.push_str(&format!(
            "  #{:<2} [{}] min_margin={:+.3} | {} => {}\n",
            rank + 1,
            if cand.all_passed { "PASS" } else { "FAIL" },
            cand.min_margin,
            ps.join(", "),
            ms.join(", ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_sweep_selects_max_margin_pareto_feasible_point() {
        let axes = [
            SweepAxis::new("x", 0.0, 10.0, 11),
            SweepAxis::new("y", 0.0, 10.0, 11),
        ];
        let gates = [
            GateRule::at_least("contact", 55.0, 5.0),
            GateRule::at_most("pen", 1.5, 0.5),
            GateRule::at_least("curl_diff", 2.0, 2.0),
        ];
        let rep = run_grid_sweep(&axes, &gates, 500, |p| {
            let mut m = BTreeMap::new();
            m.insert("contact".into(), 50.0 + 1.2 * p[0] + 0.4 * p[1]);
            m.insert("pen".into(), 0.4 + 0.14 * p[0]);
            m.insert("curl_diff".into(), p[1] - 0.3 * p[0]);
            m
        });
        assert_eq!(rep.evaluated, 121);
        assert!(rep.feasible_count > 0);
        let best = rep.best_feasible.as_ref().expect("feasible point");
        assert!(best.all_passed);
        assert!(best.min_margin > 0.4, "expected safe margin, got {}", best.min_margin);
        let table = format_sensitivity_table(&rep, &gates);
        assert!(table.contains("[PASS]"));
    }

    #[test]
    fn param_sweep_enforces_positive_l2_reg_and_two_sided_gates() {
        let axes = [SweepAxis::new("x", 0.0, 10.0, 11)];
        let two_sided = [GateRule::at_least("lo", 1.0, 1.0), GateRule::at_most("hi", 9.0, 1.0)];
        assert!(ParamSweep::new(&axes, &two_sided).with_lambda_reg(0.0).validate().is_err());
        assert!(ParamSweep::new(&axes, &two_sided).with_lambda_reg(-0.5).validate().is_err());
        assert!(ParamSweep::new(&axes, &two_sided).with_lambda_reg(f64::NAN).validate().is_err());
        assert!(ParamSweep::new(&axes, &[GateRule::at_most("hi", 9.0, 1.0)]).validate().is_err());
        assert!(ParamSweep::new(&axes, &[GateRule::at_least("lo", 1.0, 1.0)]).validate().is_err());

        // On a flat feasible plateau, L2 regularization picks the candidate closest to anchor.
        let rep = ParamSweep::new(&axes, &[GateRule::range("flat", 0.0, 10.0, 1.0)])
            .with_lambda_reg(2.0)
            .with_anchors(&[3.0])
            .run(|_| BTreeMap::from([("flat".into(), 5.0)]))
            .expect("valid regularized sweep");
        assert_eq!(rep.best_feasible.unwrap().params, vec![3.0]);
    }
}
