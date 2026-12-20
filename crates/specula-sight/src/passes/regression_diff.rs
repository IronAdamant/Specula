//! Automated Metric Regression Guard (`regression_diff`).
//!
//! Compares two caliper snapshots (or checks absolute safe bounds) deterministically in `< 1 ms`
//! on CPU so any unintended regression (buried hair, starved mustache cards, narrowed mouth,
//! flared lips, degraded trunk RMS) triggers an immediate structured alert before booting Vulkan.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_core::dmath;
use specula_core::Json;

use crate::passes::diagnostic_caliper::CaliperReport;

/// Safe operating band & optional drift ceiling for one named caliper.
#[derive(Clone, Debug)]
pub struct MetricRule {
    pub name: String,
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// Maximum allowed absolute change from baseline (optional).
    pub max_drift: Option<f32>,
}

/// One metric violation or regression alert.
#[derive(Clone, Debug)]
pub struct RegressionAlert {
    pub metric: String,
    pub baseline: Option<f32>,
    pub current: f32,
    pub reason: String,
}

/// Full pass/fail regression diff summary.
#[derive(Clone, Debug)]
pub struct RegressionReport {
    pub passed: bool,
    pub checked_count: usize,
    pub alerts: Vec<RegressionAlert>,
    pub deltas: BTreeMap<String, f32>,
}

impl RegressionReport {
    pub fn to_json(&self) -> Json {
        let alerts_j = self
            .alerts
            .iter()
            .map(|a| {
                let mut f = vec![
                    ("metric", Json::from(a.metric.as_str())),
                    ("current", Json::from(round2(a.current))),
                    ("reason", Json::from(a.reason.as_str())),
                ];
                if let Some(b) = a.baseline {
                    f.push(("baseline", Json::from(round2(b))));
                }
                Json::obj(f)
            })
            .collect::<Vec<_>>();
        let deltas_j = self
            .deltas
            .iter()
            .map(|(k, &v)| (k.as_str(), Json::from(round2(v))))
            .collect::<Vec<_>>();
        Json::obj([
            ("passed", Json::from(self.passed)),
            ("checked_count", Json::from(self.checked_count)),
            ("alert_count", Json::from(self.alerts.len())),
            ("alerts", Json::arr(alerts_j)),
            ("deltas", Json::obj(deltas_j)),
        ])
    }
}

/// Evaluates `current` against optional `baseline` and `rules`, returning all bound/drift alerts.
pub fn diff_calipers(
    baseline: Option<&CaliperReport>,
    current: &CaliperReport,
    rules: &[MetricRule],
) -> RegressionReport {
    let cur_map: BTreeMap<&str, f32> = current
        .calipers
        .iter()
        .map(|c| (c.name.as_str(), c.measured_mm))
        .collect();
    let base_map: BTreeMap<&str, f32> = baseline
        .map(|b| b.calipers.iter().map(|c| (c.name.as_str(), c.measured_mm)).collect())
        .unwrap_or_default();

    let mut deltas = BTreeMap::new();
    for (&k, &cv) in &cur_map {
        if let Some(&bv) = base_map.get(k) {
            let d = cv - bv;
            if d.abs() >= 0.05 {
                deltas.insert(k.to_owned(), d);
            }
        }
    }

    let mut alerts = Vec::new();
    for r in rules {
        let Some(&cv) = cur_map.get(r.name.as_str()) else {
            alerts.push(RegressionAlert {
                metric: r.name.clone(),
                baseline: base_map.get(r.name.as_str()).copied(),
                current: 0.0,
                reason: "missing from current report".into(),
            });
            continue;
        };
        let bv = base_map.get(r.name.as_str()).copied();
        if let Some(lo) = r.min {
            if cv < lo {
                alerts.push(RegressionAlert {
                    metric: r.name.clone(),
                    baseline: bv,
                    current: cv,
                    reason: format!("below min {lo:.2}"),
                });
            }
        }
        if let Some(hi) = r.max {
            if cv > hi {
                alerts.push(RegressionAlert {
                    metric: r.name.clone(),
                    baseline: bv,
                    current: cv,
                    reason: format!("above max {hi:.2}"),
                });
            }
        }
        if let (Some(md), Some(b)) = (r.max_drift, bv) {
            if (cv - b).abs() > md {
                alerts.push(RegressionAlert {
                    metric: r.name.clone(),
                    baseline: Some(b),
                    current: cv,
                    reason: format!("drift {:+.2} exceeds limit ±{md:.2}", cv - b),
                });
            }
        }
    }

    RegressionReport {
        passed: alerts.is_empty(),
        checked_count: rules.len(),
        alerts,
        deltas,
    }
}

/// Standard anatomical guard rules for a full human character caliper report.
pub fn default_human_rules() -> Vec<MetricRule> {
    vec![
        MetricRule { name: "brow_buried_pct".into(), min: Some(0.0), max: Some(5.0), max_drift: None },
        MetricRule { name: "mustache_buried_pct".into(), min: Some(0.0), max: Some(5.0), max_drift: None },
        MetricRule { name: "mustache_opaque_shell_protrusion_mm".into(), min: Some(0.0), max: Some(0.5), max_drift: None },
        MetricRule { name: "mustache_signed_clear_mm".into(), min: Some(0.5), max: Some(6.0), max_drift: None },
        MetricRule { name: "temporal_fossa_recess_mm".into(), min: Some(0.5), max: Some(12.0), max_drift: None },
        MetricRule { name: "orbital_socket_depth_mm".into(), min: Some(6.0), max: Some(24.0), max_drift: None },
        MetricRule { name: "temple_bare_coverage_pct".into(), min: Some(0.0), max: Some(18.0), max_drift: None },
        MetricRule { name: "back_edge_median_mm".into(), min: Some(4.0), max: Some(22.0), max_drift: None },
        MetricRule { name: "trunk_ref_rms_mm".into(), min: Some(0.0), max: Some(24.0), max_drift: None },
    ]
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 }
}
