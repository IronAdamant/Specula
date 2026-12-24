//! Polarity-aware metric table diff, 3×1 visual delta strip & multi-seed divergence audit (`S6-3`).
//!
//! 100% domain-agnostic before/after comparison and seed-variation verification:
//! 1. [`diff_metric_tables`]: resolves dotted paths across nested `Json` reports with explicit
//!    `LowerIsBetter`, `HigherIsBetter`, and `TargetRange` polarities.
//! 2. [`compose_visual_delta_strip`]: renders a 3×1 `[BEFORE | AFTER | AMPLIFIED DELTA HEATMAP]`
//!    [`Canvas`] with header badges, quantitative diff statistics, and a `16×16` ASCII diff grid.
//! 3. [`audit_seed_divergence`]: computes pairwise `geo_normals` angular divergence and silhouette
//!    IoU divergence across multiple seeds to catch degenerate or visually identical seed outputs.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::translucent_fringe::build_ascii_16;
use crate::raster::{heatmap_bgr, Canvas};

/// Improvement direction for one metric in [`diff_metric_tables`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MetricPolarity { LowerIsBetter, HigherIsBetter, TargetRange { min: f64, max: f64 } }

/// Comparison rule for one dotted metric path.
#[derive(Clone, Debug)]
pub struct MetricDiffRule { pub path: String, pub polarity: MetricPolarity, pub tolerance: f64 }

/// Direction of change for one metric between before and after snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricDiffStatus { Improved, Regressed, Unchanged, Changed, Missing }

impl MetricDiffStatus {
    pub fn as_str(self) -> &'static str {
        match self { Self::Improved => "improved", Self::Regressed => "regressed", Self::Unchanged => "unchanged", Self::Changed => "changed", Self::Missing => "missing" }
    }
}

/// One metric comparison entry.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricDiffEntry {
    pub path: String, pub before: Option<f64>, pub after: Option<f64>,
    pub delta: Option<f64>, pub status: MetricDiffStatus,
}

impl MetricDiffEntry {
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([("path", Json::from(self.path.as_str())), ("status", Json::from(self.status.as_str()))]);
        if let Some(v) = self.before { obj.set("before", Json::from(rn64(v, 10000.0))); }
        if let Some(v) = self.after { obj.set("after", Json::from(rn64(v, 10000.0))); }
        if let Some(v) = self.delta { obj.set("delta", Json::from(rn64(v, 10000.0))); }
        obj
    }
}

/// Full report returned by [`diff_metric_tables`].
#[derive(Clone, Debug, Default)]
pub struct MetricDiffReport {
    pub entries: Vec<MetricDiffEntry>, pub regressions: Vec<String>,
    pub improvements: Vec<String>, pub passed: bool,
}

impl MetricDiffReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("entries", Json::arr(self.entries.iter().map(MetricDiffEntry::to_json))),
            ("regressions", Json::arr(self.regressions.iter().map(|s| Json::from(s.as_str())))),
            ("improvements", Json::arr(self.improvements.iter().map(|s| Json::from(s.as_str())))),
            ("passed", Json::from(self.passed)),
        ])
    }
}

/// Output of [`compose_visual_delta_strip`].
#[derive(Clone, Debug)]
pub struct VisualDiffOutput {
    pub canvas: Canvas, pub mean_abs_diff: f32, pub p99_abs_diff: f32,
    pub changed_px_ratio: f32, pub ascii_grid: String,
}

impl VisualDiffOutput {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("width", Json::from(self.canvas.width)), ("height", Json::from(self.canvas.height)),
            ("mean_abs_diff", Json::from(rn(self.mean_abs_diff, 10000.0))),
            ("p99_abs_diff", Json::from(rn(self.p99_abs_diff, 10000.0))),
            ("changed_px_ratio", Json::from(rn(self.changed_px_ratio, 10000.0))),
            ("ascii_grid", Json::from(self.ascii_grid.as_str())),
        ])
    }
}

/// One seed's normal & foreground mask input for [`audit_seed_divergence`].
#[derive(Clone, Debug)]
pub struct SeedSnapshotInput<'a> {
    pub seed_label: String, pub width: u32, pub height: u32, pub geo_normals_rgba: &'a [u8],
    pub mask: Option<&'a [bool]>, pub depth: Option<&'a [f32]>, pub draw_ids: Option<&'a [u32]>,
}

/// Thresholds for [`audit_seed_divergence`].
#[derive(Clone, Debug)]
pub struct SeedDivergenceConfig { pub min_normal_angle_deg: f32, pub min_silhouette_divergence: f32 }

impl Default for SeedDivergenceConfig {
    fn default() -> Self { Self { min_normal_angle_deg: 10.0, min_silhouette_divergence: 0.03 } }
}

/// Pairwise divergence stats between two distinct seeds.
#[derive(Clone, Debug, PartialEq)]
pub struct SeedPairMetric {
    pub seed_a: String, pub seed_b: String, pub overlap_px: u64,
    pub mean_normal_angle_deg: f32, pub silhouette_iou: f32, pub silhouette_divergence: f32,
}

impl SeedPairMetric {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("seed_a", Json::from(self.seed_a.as_str())), ("seed_b", Json::from(self.seed_b.as_str())),
            ("overlap_px", Json::from(self.overlap_px)),
            ("mean_normal_angle_deg", Json::from(rn(self.mean_normal_angle_deg, 100.0))),
            ("silhouette_iou", Json::from(rn(self.silhouette_iou, 10000.0))),
            ("silhouette_divergence", Json::from(rn(self.silhouette_divergence, 10000.0))),
        ])
    }
}

/// Full report returned by [`audit_seed_divergence`].
#[derive(Clone, Debug, Default)]
pub struct SeedDivergenceReport {
    pub seed_count: u32, pub pair_count: u32, pub pairs: Vec<SeedPairMetric>,
    pub min_pair_normal_angle_deg: f32, pub mean_pair_normal_angle_deg: f32, pub max_pair_iou: f32,
    pub identical_pairs: Vec<String>, pub passed: bool, pub failures: Vec<String>,
}

impl SeedDivergenceReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("seed_count", Json::from(self.seed_count)), ("pair_count", Json::from(self.pair_count)),
            ("pairs", Json::arr(self.pairs.iter().map(SeedPairMetric::to_json))),
            ("min_pair_normal_angle_deg", Json::from(rn(self.min_pair_normal_angle_deg, 100.0))),
            ("mean_pair_normal_angle_deg", Json::from(rn(self.mean_pair_normal_angle_deg, 100.0))),
            ("max_pair_iou", Json::from(rn(self.max_pair_iou, 10000.0))),
            ("identical_pairs", Json::arr(self.identical_pairs.iter().map(|s| Json::from(s.as_str())))),
            ("passed", Json::from(self.passed)), ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Recursively flattens all finite numeric leaf paths in `json` using dotted paths.
pub fn flatten_json_numbers(json: &Json) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    flatten_rec(json, String::new(), &mut out);
    out
}

/// Polarity-aware diff between two JSON metric snapshots.
pub fn diff_metric_tables(before: &Json, after: &Json, rules: &[MetricDiffRule]) -> MetricDiffReport {
    let (mut entries, mut regressions, mut improvements) = (Vec::new(), Vec::new(), Vec::new());
    if rules.is_empty() {
        let (fb, fa) = (flatten_json_numbers(before), flatten_json_numbers(after));
        let keys: BTreeSet<&str> = fb.keys().chain(fa.keys()).map(String::as_str).collect();
        for k in keys {
            let (b, a) = (fb.get(k).copied(), fa.get(k).copied());
            let (delta, status) = match (b, a) {
                (Some(bv), Some(av)) => {
                    let d = av - bv;
                    (Some(d), if d.abs() > 1e-6 { MetricDiffStatus::Changed } else { MetricDiffStatus::Unchanged })
                }
                _ => (None, MetricDiffStatus::Missing),
            };
            entries.push(MetricDiffEntry { path: k.to_owned(), before: b, after: a, delta, status });
        }
        return MetricDiffReport { entries, regressions, improvements, passed: true };
    }
    for rule in rules {
        let (b, a) = (resolve_json_number(before, &rule.path), resolve_json_number(after, &rule.path));
        let (Some(bv), Some(av)) = (b, a) else {
            if let Some(bv) = b { regressions.push(format!("{}: {bv:.4} -> missing", rule.path)); }
            entries.push(MetricDiffEntry { path: rule.path.clone(), before: b, after: a, delta: None, status: MetricDiffStatus::Missing });
            continue;
        };
        let (delta, tol) = (av - bv, if rule.tolerance.is_finite() { rule.tolerance.max(0.0) } else { f64::NAN });
        let status = if !tol.is_finite() {
            MetricDiffStatus::Regressed
        } else {
            match rule.polarity {
                MetricPolarity::LowerIsBetter => if delta < -tol { MetricDiffStatus::Improved } else if delta > tol { MetricDiffStatus::Regressed } else { MetricDiffStatus::Unchanged },
                MetricPolarity::HigherIsBetter => if delta > tol { MetricDiffStatus::Improved } else if delta < -tol { MetricDiffStatus::Regressed } else { MetricDiffStatus::Unchanged },
                MetricPolarity::TargetRange { min, max } => {
                    if !min.is_finite() || !max.is_finite() { MetricDiffStatus::Regressed } else {
                        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
                        let err = |v: f64| if v < lo { lo - v } else if v > hi { v - hi } else { 0.0 };
                        let (eb, ea) = (err(bv), err(av));
                        if ea > eb + tol { MetricDiffStatus::Regressed } else if ea + tol < eb { MetricDiffStatus::Improved } else { MetricDiffStatus::Unchanged }
                    }
                }
            }
        };
        match status {
            MetricDiffStatus::Improved => improvements.push(format!("{}: {bv:.4} -> {av:.4} ({delta:+.4})", rule.path)),
            MetricDiffStatus::Regressed => regressions.push(format!("{}: {bv:.4} -> {av:.4} ({delta:+.4})", rule.path)),
            MetricDiffStatus::Unchanged | MetricDiffStatus::Changed | MetricDiffStatus::Missing => {}
        }
        entries.push(MetricDiffEntry { path: rule.path.clone(), before: Some(bv), after: Some(av), delta: Some(delta), status });
    }
    MetricDiffReport { entries, passed: regressions.is_empty(), regressions, improvements }
}

/// Composes a 3×1 visual delta strip `[BEFORE | AFTER | AMPLIFIED DELTA HEATMAP]`.
pub fn compose_visual_delta_strip(
    before_rgba: &[u8], after_rgba: &[u8], width: u32, height: u32, labels: [&str; 3], gain: f32,
) -> VisualDiffOutput {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || before_rgba.len() < n_px.saturating_mul(4) || after_rgba.len() < n_px.saturating_mul(4) {
        return VisualDiffOutput { canvas: Canvas::new(1, 1, [16, 18, 24, 255]), mean_abs_diff: 0.0, p99_abs_diff: 0.0, changed_px_ratio: 0.0, ascii_grid: String::new() };
    }
    let gain = gain.max(1.0);
    let mut canvas = Canvas::new(width.saturating_mul(3), height, [16, 18, 24, 255]);
    let (mut diffs, mut diff_sum, mut changed_px) = (vec![0.0f32; n_px], 0.0f64, 0u64);
    for py in 0..height {
        for px in 0..width {
            let idx = py as usize * width as usize + px as usize;
            let o = idx * 4;
            let b = [before_rgba[o], before_rgba[o + 1], before_rgba[o + 2], before_rgba[o + 3]];
            let a = [after_rgba[o], after_rgba[o + 1], after_rgba[o + 2], after_rgba[o + 3]];
            canvas.put_pixel(px as i32, py as i32, b);
            canvas.put_pixel((width + px) as i32, py as i32, a);
            let (dr, dg, db) = ((i32::from(a[0]) - i32::from(b[0])).unsigned_abs(), (i32::from(a[1]) - i32::from(b[1])).unsigned_abs(), (i32::from(a[2]) - i32::from(b[2])).unsigned_abs());
            let max_ch = dr.max(dg).max(db);
            if max_ch >= 4 { changed_px += 1; }
            let abs_d = (dr + dg + db) as f32 / (3.0 * 255.0);
            diffs[idx] = abs_d; diff_sum += f64::from(abs_d);
            let heat = if max_ch == 0 { [16, 18, 24, 255] } else { heatmap_bgr((abs_d * gain).clamp(0.0, 1.0)) };
            canvas.put_pixel((width * 2 + px) as i32, py as i32, heat);
        }
    }
    canvas.draw_line_2d(width as i32, 0, width as i32, height as i32 - 1, [72, 82, 102, 255]);
    canvas.draw_line_2d((width * 2) as i32, 0, (width * 2) as i32, height as i32 - 1, [72, 82, 102, 255]);
    for (k, &lbl) in labels.iter().enumerate() { canvas.draw_label_badge((width * k as u32) as i32 + 4, 4, lbl, [240, 245, 252, 255], [10, 12, 18, 215]); }

    let ascii_grid = build_ascii_16(width as usize, height as usize, &diffs, 1.0 / gain);
    let mut sorted = diffs; sorted.sort_by(f32::total_cmp);
    let p99 = sorted[(dmath::round((sorted.len() - 1) as f32 * 0.99) as usize).min(sorted.len() - 1)];
    VisualDiffOutput { canvas, mean_abs_diff: (diff_sum / n_px as f64) as f32, p99_abs_diff: p99, changed_px_ratio: changed_px as f32 / n_px as f32, ascii_grid }
}

/// Audits pairwise `geo_normals` angular divergence and silhouette IoU across multiple seeds.
pub fn audit_seed_divergence(seeds: &[SeedSnapshotInput<'_>], cfg: &SeedDivergenceConfig) -> SeedDivergenceReport {
    if seeds.len() < 2 { return SeedDivergenceReport { seed_count: seeds.len() as u32, failures: vec!["fewer_than_two_seeds".into()], ..Default::default() }; }
    let (w, h) = (seeds[0].width, seeds[0].height);
    let n_px = (w as usize).saturating_mul(h as usize);
    if w == 0 || h == 0 { return SeedDivergenceReport { seed_count: seeds.len() as u32, failures: vec!["invalid_seed_dimensions".into()], ..Default::default() }; }

    let mut decoded: Vec<(Vec<bool>, Vec<[f32; 3]>)> = Vec::with_capacity(seeds.len());
    for s in seeds {
        if s.width != w || s.height != h || s.geo_normals_rgba.len() < n_px.saturating_mul(4)
            || s.mask.is_some_and(|m| m.len() < n_px) || s.depth.is_some_and(|d| d.len() < n_px) || s.draw_ids.is_some_and(|d| d.len() < n_px)
        {
            return SeedDivergenceReport { seed_count: seeds.len() as u32, failures: vec!["mismatched_or_invalid_seed_dimensions".into()], ..Default::default() };
        }
        let (mut mask, mut norms) = (vec![false; n_px], vec![[0.0f32; 3]; n_px]);
        for i in 0..n_px {
            let fg = if let Some(m) = s.mask { m[i] } else if let Some(d) = s.depth { d[i].is_finite() && d[i] > 1e-6 } else if let Some(id) = s.draw_ids { id[i] != 0 } else { s.geo_normals_rgba[i * 4 + 3] > 0 };
            if !fg { continue; }
            let o = i * 4;
            let raw = [(f32::from(s.geo_normals_rgba[o]) / 255.0) * 2.0 - 1.0, (f32::from(s.geo_normals_rgba[o + 1]) / 255.0) * 2.0 - 1.0, (f32::from(s.geo_normals_rgba[o + 2]) / 255.0) * 2.0 - 1.0];
            let l = math3::length(raw);
            if l.is_finite() && l >= 0.05 { mask[i] = true; norms[i] = math3::scale(raw, 1.0 / l); }
        }
        decoded.push((mask, norms));
    }

    let (mut pairs, mut identical, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    let (mut min_ang, mut sum_ang, mut max_iou) = (f32::INFINITY, 0.0f64, 0.0f32);
    for i in 0..seeds.len() {
        for j in (i + 1)..seeds.len() {
            let ((ma, na), (mb, nb)) = (&decoded[i], &decoded[j]);
            let (mut inter, mut uni, mut ang_sum) = (0u64, 0u64, 0.0f64);
            for k in 0..n_px {
                if ma[k] || mb[k] { uni += 1; }
                if ma[k] && mb[k] { inter += 1; ang_sum += f64::from(dmath::acos(math3::dot(na[k], nb[k]).clamp(-1.0, 1.0)) * (180.0 / PI)); }
            }
            let iou = if uni > 0 { inter as f32 / uni as f32 } else { 0.0 };
            let sil_div = (1.0 - iou).clamp(0.0, 1.0);
            let mean_ang = if inter > 0 { (ang_sum / inter as f64) as f32 } else if uni > 0 { 90.0 } else { 0.0 };
            min_ang = min_ang.min(mean_ang); sum_ang += f64::from(mean_ang); max_iou = max_iou.max(iou);
            let tag = format!("{} vs {}", seeds[i].seed_label, seeds[j].seed_label);
            if uni == 0 {
                failures.push(format!("{tag}: no_foreground_pixels"));
                identical.push(tag);
            } else if below(mean_ang, cfg.min_normal_angle_deg) || !cfg.min_silhouette_divergence.is_finite() || (cfg.min_silhouette_divergence > 0.0 && below(sil_div, cfg.min_silhouette_divergence)) {
                failures.push(format!("{tag}: normal_angle {mean_ang:.2} deg (min {:.2}), sil_div {sil_div:.4} (min {:.4})", cfg.min_normal_angle_deg, cfg.min_silhouette_divergence));
                identical.push(tag);
            }
            pairs.push(SeedPairMetric { seed_a: seeds[i].seed_label.clone(), seed_b: seeds[j].seed_label.clone(), overlap_px: inter, mean_normal_angle_deg: mean_ang, silhouette_iou: iou, silhouette_divergence: sil_div });
        }
    }
    let pair_count = pairs.len() as u32;
    SeedDivergenceReport {
        seed_count: seeds.len() as u32, pair_count, pairs,
        min_pair_normal_angle_deg: if min_ang.is_finite() { min_ang } else { 0.0 },
        mean_pair_normal_angle_deg: if pair_count > 0 { (sum_ang / f64::from(pair_count)) as f32 } else { 0.0 },
        max_pair_iou: max_iou, passed: identical.is_empty() && failures.is_empty(), identical_pairs: identical, failures,
    }
}

fn flatten_rec(val: &Json, prefix: String, out: &mut BTreeMap<String, f64>) {
    match val {
        Json::Num(n) if n.is_finite() && !prefix.is_empty() => { out.insert(prefix, *n); }
        Json::Obj(pairs) => for (k, v) in pairs { flatten_rec(v, if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") }, out); },
        Json::Arr(items) => for (i, v) in items.iter().enumerate() { flatten_rec(v, if prefix.is_empty() { i.to_string() } else { format!("{prefix}.{i}") }, out); },
        _ => {}
    }
}

fn resolve_json_number(json: &Json, path: &str) -> Option<f64> {
    if let Some(n) = json.get(path).and_then(Json::as_f64).filter(|v| v.is_finite()) { return Some(n); }
    let mut cur = json;
    for seg in path.split('.') {
        cur = match cur { Json::Obj(_) => cur.get(seg)?, Json::Arr(items) => items.get(seg.parse::<usize>().ok()?)?, _ => return None };
    }
    cur.as_f64().filter(|v| v.is_finite())
}

#[inline] fn below(v: f32, lim: f32) -> bool { !v.is_finite() || !lim.is_finite() || v < lim }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }
#[inline] fn rn64(v: f64, s: f64) -> f64 { if !v.is_finite() { 0.0 } else { dmath::round_f64(v * s) / s } }
