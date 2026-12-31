//! S7-4 full-arc boundary curve scanner, subdivision-invariant physical shelf thickness,
//! signed axis delta & span ratio evaluators (`spec_check_arc`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::AnatomicalFrame;
use crate::passes::contact_graph::closest_point_on_tri;
use crate::passes::quad_topology::{weld_subset_eps, DEFAULT_WELD_EPS_M};
use crate::passes::spec_check::{
    resolve_endpoint, subject_frame, SpecRule, SpecRuleKind, SpecRuleResult, SpecSubjectMesh,
};

const COS_45_DEG: f32 = 0.707_106_77;
const MAX_TARGET_TRIS: usize = 8192;

/// Looks up `part_verts` by exact key first; ONLY when the bare key is absent, unions all
/// entries whose base material prefix (before `+` or `:`) matches `name`.
pub fn lookup_part_verts(subject: &SpecSubjectMesh, name: &str) -> Option<Vec<usize>> {
    if let Some(v) = subject.part_verts.get(name) { return Some(v.clone()); }
    let mut union = BTreeSet::new();
    for (k, verts) in &subject.part_verts {
        if k.split(['+', ':']).next() == Some(name) { union.extend(verts.iter().copied()); }
    }
    (!union.is_empty()).then(|| union.into_iter().collect())
}

/// Parses Sight v7 [`SpecRuleKind`] JSON variants (`arc_gap_profile_mm`, `margin_thickness_mm`,
/// `signed_axis_delta_mm`, `span_ratio`), returning `Ok(None)` for legacy variants.
pub(crate) fn parse_v7_rule_kind(ks: &str, item: &Json, id: &str) -> Result<Option<SpecRuleKind>, String> {
    let kind = match ks {
        "arc_gap_profile_mm" => {
            let border_with = match item.get("border_with").filter(|v| !v.is_null()) {
                Some(v) => Some(v.as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| format!("rule '{id}': invalid 'border_with'"))?.to_owned()),
                None => None,
            };
            let samples = match item.get("samples").filter(|v| !v.is_null()) {
                Some(v) => { let u = v.as_u64().filter(|u| (2..=256).contains(u)).ok_or_else(|| format!("rule '{id}': invalid 'samples'"))?; u as u32 }
                None => 32,
            };
            let (max_p95_mm, max_worst_mm) = (req_nonneg(item, "max_p95_mm", id)?, req_nonneg(item, "max_worst_mm", id)?);
            if max_p95_mm > max_worst_mm { return Err(format!("rule '{id}': max_p95_mm > max_worst_mm")); }
            SpecRuleKind::ArcGapProfileMm { a: req_str(item, "a", id)?, b: req_str(item, "b", id)?, border_with, samples, max_p95_mm, max_worst_mm }
        }
        "margin_thickness_mm" => {
            let (min_mm, max_mm) = (req_nonneg(item, "min_mm", id)?, req_nonneg(item, "max_mm", id)?);
            if min_mm > max_mm || max_mm > 10_000.0 { return Err(format!("rule '{id}': invalid min_mm/max_mm bounds")); }
            SpecRuleKind::MarginThicknessMm { a: req_str(item, "a", id)?, border_with: req_str(item, "border_with", id)?, min_mm, max_mm }
        }
        "signed_axis_delta_mm" => {
            let (min_mm, max_mm) = parse_range(item, "min_mm", "max_mm", "target_mm", "tol_mm", id)?;
            SpecRuleKind::SignedAxisDeltaMm { a: req_str(item, "a", id)?, b: req_str(item, "b", id)?, axis: parse_axis_key(item, "axis", id)?, min_mm, max_mm }
        }
        "span_ratio" => {
            let (min_ratio, max_ratio) = parse_range(item, "min_ratio", "max_ratio", "target", "tol", id)?;
            SpecRuleKind::SpanRatio { num: req_str(item, "num", id)?, num_axis: parse_axis_opt(item, "num_axis", id)?, den: req_str(item, "den", id)?, den_axis: parse_axis_opt(item, "den_axis", id)?, min_ratio, max_ratio }
        }
        _ => return Ok(None),
    };
    Ok(Some(kind))
}

/// Evaluates Sight v7 [`SpecRuleKind`] variants, returning `None` for legacy variants.
pub(crate) fn eval_v7_rule(subject: &SpecSubjectMesh, rule: &SpecRule) -> Option<SpecRuleResult> {
    Some(match &rule.kind {
        SpecRuleKind::ArcGapProfileMm { a, b, border_with, samples, max_p95_mm, max_worst_mm } => eval_arc_gap_profile(subject, rule, a, b, border_with.as_deref(), *samples, *max_p95_mm, *max_worst_mm),
        SpecRuleKind::MarginThicknessMm { a, border_with, min_mm, max_mm } => eval_margin_thickness(subject, rule, a, border_with, *min_mm, *max_mm),
        SpecRuleKind::SignedAxisDeltaMm { a, b, axis, min_mm, max_mm } => eval_signed_axis_delta(subject, rule, a, b, *axis, *min_mm, *max_mm),
        SpecRuleKind::SpanRatio { num, num_axis, den, den_axis, min_ratio, max_ratio } => eval_span_ratio(subject, rule, num, *num_axis, den, *den_axis, *min_ratio, *max_ratio),
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments)]
fn eval_arc_gap_profile(subject: &SpecSubjectMesh, rule: &SpecRule, a: &str, b: &str, border_with: Option<&str>, samples: u32, max_p95_mm: f32, max_worst_mm: f32) -> SpecRuleResult {
    if !max_p95_mm.is_finite() || !max_worst_mm.is_finite() || max_p95_mm < 0.0 || max_worst_mm < 0.0 { return fail_r(rule, "invalid_limits".into(), "invalid non-finite or negative arc gap limits".into()); }
    let td = format!("p95<={max_p95_mm:.2} max<={max_worst_mm:.2}mm");
    let ((tris_a, _), (tris_b, verts_b)) = (resolve_patch_tris(subject, a), resolve_patch_tris(subject, b));
    if tris_a.is_empty() { return fail_r(rule, td, format!("patch '{a}' resolved to zero triangles")); }
    let b_pts: Vec<[f32; 3]> = if tris_b.is_empty() { verts_b.iter().filter_map(|&vi| subject.positions.get(vi).copied().filter(|p| is_finite3(*p))).collect() } else { Vec::new() };
    if tris_b.is_empty() && b_pts.is_empty() { return fail_r(rule, td, format!("target '{b}' resolved to zero geometry")); }
    let bw = border_with.map(|s| resolve_patch_tris(subject, s));
    let welder = build_patch_welder(subject, &tris_a, bw.as_ref());
    let shared = extract_shared_boundary(subject, &tris_a, bw.as_ref(), &welder);
    if shared.is_empty() { return fail_r(rule, td, format!("no welded boundary edges found for '{a}'")); }
    let mut chains = trace_independent_chains(&shared, &welder.pos);
    if chains.is_empty() { return fail_r(rule, td, format!("no valid 1D boundary chains found for '{a}'")); }
    if chains.len() > 32 {
        chains.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
        chains.truncate(32);
    }
    let (target_tris, n_samp) = (build_target_tris(subject, &tris_b), (samples as usize).clamp(2, 256));
    let (mut worst_p95, mut worst_max, mut evaluated, mut best_a, mut best_b) = (0.0f32, 0.0f32, 0usize, [0.0f32; 3], [0.0f32; 3]);
    for (pts, closed) in &chains {
        let stations = resample_chain_equal_arc(pts, *closed, n_samp);
        if stations.is_empty() { continue; }
        let (mut c_lo, mut c_hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &p in &stations { c_lo = math3::vmin(c_lo, p); c_hi = math3::vmax(c_hi, p); }
        let pool = filter_target_tris(&target_tris, c_lo, c_hi);
        let (mut gaps, mut c_max, mut c_pa, mut c_pb) = (Vec::with_capacity(stations.len()), -1.0f32, stations[0], stations[0]);
        for &p in &stations {
            let (d_m, q) = nearest_on_target(p, &pool, &b_pts);
            let d_mm = if d_m.is_finite() { d_m * 1000.0 } else { f32::INFINITY };
            gaps.push(d_mm);
            if d_mm > c_max { c_max = d_mm; c_pa = p; c_pb = q; }
        }
        gaps.sort_by(f32::total_cmp);
        let c_p95 = gaps[(dmath::round((gaps.len() - 1) as f32 * 0.95) as usize).min(gaps.len() - 1)];
        evaluated += 1; worst_p95 = worst_p95.max(c_p95);
        if c_max > worst_max || evaluated == 1 { worst_max = c_max; best_a = c_pa; best_b = c_pb; }
    }
    if evaluated == 0 { return fail_r(rule, td, format!("all boundary chains for '{a}' were degenerate")); }
    if !worst_p95.is_finite() || !worst_max.is_finite() {
        return fail_r(rule, td, format!("non-finite distance in arc gap profile for '{a}'"));
    }
    let passed = worst_p95 <= max_p95_mm && worst_max <= max_worst_mm;
    let error = (worst_p95 - max_p95_mm).max(worst_max - max_worst_mm).max(0.0);
    let detail = format!("p95={worst_p95:.2}mm max={worst_max:.2}mm ({evaluated} arc(s), {n_samp} st) vs {td} ({})", if passed { "PASS" } else { "FAIL" });
    SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual: worst_max, target_desc: td, error, passed, anchor_a: Some(best_a), anchor_b: Some(best_b), detail }
}

fn eval_margin_thickness(subject: &SpecSubjectMesh, rule: &SpecRule, a: &str, border_with: &str, min_mm: f32, max_mm: f32) -> SpecRuleResult {
    if !min_mm.is_finite() || !max_mm.is_finite() || min_mm < 0.0 || min_mm > max_mm || max_mm > 10_000.0 { return fail_r(rule, "invalid_bounds".into(), "invalid margin thickness bounds".into()); }
    let td = format!("[{min_mm:.2},{max_mm:.2}]mm");
    let ((tris_a, _), bw) = (resolve_patch_tris(subject, a), resolve_patch_tris(subject, border_with));
    if tris_a.is_empty() || (bw.0.is_empty() && bw.1.is_empty()) { return fail_r(rule, td, format!("missing geometry for '{a}' or '{border_with}'")); }
    let welder = build_patch_welder(subject, &tris_a, Some(&bw));
    let shared = extract_shared_boundary(subject, &tris_a, Some(&bw), &welder);
    if shared.is_empty() { return fail_r(rule, td, format!("no shared welded boundary between '{a}' and '{border_with}'")); }
    let (border_verts, mesh_tris, n_w): (BTreeSet<usize>, _, _) = (shared.iter().flat_map(|&(u, v)| [u, v]).collect(), subject.indices.as_chunks::<3>().0, welder.pos.len());
    let (mut vert_tris, mut vert_nbrs) = (vec![Vec::new(); n_w], vec![BTreeMap::<usize, f32>::new(); n_w]);
    let (mut tri_norms, mut tri_areas) = (Vec::with_capacity(tris_a.len()), Vec::with_capacity(tris_a.len()));
    let (mut border_n_acc, mut interior_tris) = ([0.0f32; 3], Vec::<usize>::new());
    for &ti in &tris_a {
        let Some(&t) = mesh_tris.get(ti) else { continue };
        let (p0, p1, p2) = (subject.positions[t[0] as usize], subject.positions[t[1] as usize], subject.positions[t[2] as usize]);
        let rn = math3::tri_normal(p0, p1, p2); let len = math3::length(rn);
        if !len.is_finite() || len <= 1e-12 { continue; }
        let (Some(w0), Some(w1), Some(w2)) = (welder.get(t[0]), welder.get(t[1]), welder.get(t[2])) else { continue };
        if w0 == w1 || w1 == w2 || w2 == w0 { continue; }
        let n_unit = math3::scale(rn, 1.0 / len);
        let area = 0.5 * len;
        let lti = tri_norms.len(); tri_norms.push(n_unit); tri_areas.push(area);
        if border_verts.contains(&w0) || border_verts.contains(&w1) || border_verts.contains(&w2) {
            border_n_acc = math3::add(border_n_acc, math3::scale(n_unit, area));
        } else {
            interior_tris.push(lti);
        }
        for w in [w0, w1, w2] { vert_tris[w].push(lti); }
        for (u, v) in [(w0, w1), (w1, w2), (w2, w0)] {
            let d = math3::length(math3::sub(welder.pos[v], welder.pos[u]));
            vert_nbrs[u].entry(v).and_modify(|e| *e = e.min(d)).or_insert(d); vert_nbrs[v].entry(u).and_modify(|e| *e = e.min(d)).or_insert(d);
        }
    }
    // Orientation-invariant anterior surface axis: area-weighted mean normal of interior `a`
    // triangles that have turned away from the border shelf normal (`dot(n, n_border) < COS_45_DEG`),
    // so horizontal shelf area never tilts `ant_axis` toward the shelf while still rotating rigidly
    // under arbitrary 3D orientation.
    let bn_len = math3::length(border_n_acc);
    let border_n = (bn_len.is_finite() && bn_len > 1e-8).then(|| math3::scale(border_n_acc, 1.0 / bn_len));
    let (mut turned_n_acc, mut all_int_n_acc) = ([0.0f32; 3], [0.0f32; 3]);
    for &lti in &interior_tris {
        let wn = math3::scale(tri_norms[lti], tri_areas[lti]);
        all_int_n_acc = math3::add(all_int_n_acc, wn);
        if border_n.is_none_or(|bn| math3::dot(tri_norms[lti], bn) < COS_45_DEG) {
            turned_n_acc = math3::add(turned_n_acc, wn);
        }
    }
    let raw_ant = if math3::length(turned_n_acc) > 1e-8 { turned_n_acc } else { all_int_n_acc };
    let orth_ant = if let Some(bn) = border_n {
        let p = math3::sub(raw_ant, math3::scale(bn, math3::dot(raw_ant, bn)));
        if math3::length(p) > 1e-8 { p } else { raw_ant }
    } else {
        raw_ant
    };
    let orth_len = math3::length(orth_ant);
    let ant_axis = if orth_len.is_finite() && orth_len > 1e-8 {
        math3::scale(orth_ant, 1.0 / orth_len)
    } else {
        border_n.map_or([0.0, 0.0, 1.0], math3::perpendicular)
    };
    let bv_list: Vec<usize> = border_verts.iter().copied().collect();
    let (max_walk_m, mut samples) = (((max_mm * 8.0).max(60.0) * 0.001).min(2.0), Vec::<(f32, [f32; 3], [f32; 3])>::with_capacity(bv_list.len()));
    for &v0 in &bv_list {
        if vert_tris[v0].is_empty() { continue; }
        let n_acc = vert_tris[v0].iter().fold([0.0f32; 3], |a, &lti| math3::add(a, math3::scale(tri_norms[lti], tri_areas[lti])));
        let nl = math3::length(n_acc); if !nl.is_finite() || nl <= 1e-12 { continue; }
        if vert_tris[v0].iter().all(|&lti| math3::dot(tri_norms[lti], ant_axis) >= COS_45_DEG) { samples.push((0.0, welder.pos[v0], welder.pos[v0])); continue; }
        if let Some(lw) = walk_to_anterior_turn(v0, math3::scale(n_acc, 1.0 / nl), ant_axis, &border_verts, &vert_tris, &vert_nbrs, &tri_norms, max_walk_m) {
            let d_mm = math3::length(math3::sub(welder.pos[lw], welder.pos[v0])) * 1000.0;
            if d_mm.is_finite() {
                samples.push((d_mm, welder.pos[v0], welder.pos[lw]));
            }
        }
    }
    if samples.is_empty() { return fail_r(rule, td, format!("no anterior turn >= 45 deg found across '{a}' from '{border_with}'")); }
    samples.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (actual, anchor_a, anchor_b) = samples[samples.len() / 2];
    let (passed, error) = range_check(actual, min_mm, max_mm);
    let detail = format!("med={actual:.2}mm [min={:.2}, max={:.2}, n={}] vs {td} ({})", samples[0].0, samples[samples.len() - 1].0, samples.len(), if passed { "PASS" } else { "FAIL" });
    SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual, target_desc: td, error, passed, anchor_a: Some(anchor_a), anchor_b: Some(anchor_b), detail }
}

#[derive(Clone, Copy)]
struct OrdF32(f32);
impl PartialEq for OrdF32 { fn eq(&self, o: &Self) -> bool { self.0.total_cmp(&o.0) == Ordering::Equal } }
impl Eq for OrdF32 {}
impl PartialOrd for OrdF32 { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
impl Ord for OrdF32 { fn cmp(&self, o: &Self) -> Ordering { o.0.total_cmp(&self.0) } }

#[allow(clippy::too_many_arguments)]
fn walk_to_anterior_turn(v0: usize, n_start: [f32; 3], ant_axis: [f32; 3], border_verts: &BTreeSet<usize>, vert_tris: &[Vec<usize>], vert_nbrs: &[BTreeMap<usize, f32>], tri_norms: &[[f32; 3]], max_walk_m: f32) -> Option<usize> {
    let (mut dist, mut heap, mut pops) = (BTreeMap::<usize, f32>::new(), BinaryHeap::<(OrdF32, usize)>::new(), 0usize);
    let ns_a = math3::dot(n_start, ant_axis);
    dist.insert(v0, 0.0); heap.push((OrdF32(0.0), v0));
    while let Some((OrdF32(d), u)) = heap.pop() {
        pops += 1;
        if pops > 4096 { break; }
        if d > dist.get(&u).copied().unwrap_or(f32::INFINITY) + 1e-9 || d > max_walk_m { continue; }
        if u != v0 && vert_tris[u].iter().any(|&lti| {
            let nt = tri_norms[lti];
            let nt_a = math3::dot(nt, ant_axis);
            (math3::dot(nt, n_start) <= COS_45_DEG && nt_a > ns_a + 0.25 && nt_a >= 0.35) || (nt_a >= COS_45_DEG && ns_a < 0.50)
        }) { return Some(u); }
        for (&nbr, &elen) in &vert_nbrs[u] {
            if nbr != v0 && border_verts.contains(&nbr) { continue; }
            let nd = d + elen;
            if nd <= max_walk_m && nd < dist.get(&nbr).copied().unwrap_or(f32::INFINITY) { dist.insert(nbr, nd); heap.push((OrdF32(nd), nbr)); }
        }
    }
    None
}

fn eval_signed_axis_delta(subject: &SpecSubjectMesh, rule: &SpecRule, a: &str, b: &str, axis: u8, min_mm: f32, max_mm: f32) -> SpecRuleResult {
    if axis > 2 || !min_mm.is_finite() || !max_mm.is_finite() || min_mm > max_mm { return fail_r(rule, "invalid_bounds".into(), format!("invalid axis {axis} or bounds")); }
    let td = format!("[{min_mm:.2},{max_mm:.2}]mm");
    let (Ok(ea), Ok(eb)) = (resolve_endpoint(subject, a), resolve_endpoint(subject, b)) else { return fail_r(rule, td, format!("endpoint resolution failed for '{a}' or '{b}'")); };
    let frame = subject_frame(subject);
    let actual = (frame.to_local(ea.point)[axis as usize] - frame.to_local(eb.point)[axis as usize]) * 1000.0;
    if !actual.is_finite() { return fail_r(rule, td, "non-finite signed_axis_delta_mm".into()); }
    let (passed, error) = range_check(actual, min_mm, max_mm);
    let detail = format!("{actual:.2}mm vs {td} ({})", if passed { "PASS" } else { "FAIL" });
    SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual, target_desc: td, error, passed, anchor_a: Some(ea.point), anchor_b: Some(eb.point), detail }
}

#[allow(clippy::too_many_arguments)]
fn eval_span_ratio(subject: &SpecSubjectMesh, rule: &SpecRule, num: &str, num_axis: u8, den: &str, den_axis: u8, min_ratio: f32, max_ratio: f32) -> SpecRuleResult {
    if num_axis > 2 || den_axis > 2 || !min_ratio.is_finite() || !max_ratio.is_finite() || min_ratio > max_ratio { return fail_r(rule, "invalid_bounds".into(), "invalid span_ratio axis or bounds".into()); }
    let td = format!("[{min_ratio:.3},{max_ratio:.3}]");
    let (Ok(en), Ok(ed)) = (resolve_endpoint(subject, num), resolve_endpoint(subject, den)) else { return fail_r(rule, td, format!("endpoint resolution failed for '{num}' or '{den}'")); };
    let frame = subject_frame(subject);
    let Some((num_span, lo_p, hi_p)) = vertex_axis_span(&subject.positions, &en.vertices, num_axis as usize, &frame) else { return fail_r(rule, td, format!("'{num}' has no vertices for span_ratio")); };
    let Some((den_span, _, _)) = vertex_axis_span(&subject.positions, &ed.vertices, den_axis as usize, &frame) else { return fail_r(rule, td, format!("'{den}' has no vertices for span_ratio")); };
    if den_span <= 1e-8 { return fail_r(rule, td, format!("zero denominator span for '{den}'")); }
    let actual = num_span / den_span;
    if !actual.is_finite() { return fail_r(rule, td, "non-finite span_ratio".into()); }
    let (passed, error) = range_check(actual, min_ratio, max_ratio);
    let detail = format!("{actual:.3} vs {td} ({})", if passed { "PASS" } else { "FAIL" });
    SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual, target_desc: td, error, passed, anchor_a: Some(lo_p), anchor_b: Some(hi_p), detail }
}

/// Centroid-shifted `f64` single-linkage distance cluster welder (`eps = 1e-5 m`), immune to
/// quantized grid-boundary splits under arbitrary SE(3) rotation or translation.
struct PatchWelder { v2w: BTreeMap<u32, Option<usize>>, pos: Vec<[f32; 3]> }
impl PatchWelder {
    #[inline]
    fn get(&self, vi: u32) -> Option<usize> { self.v2w.get(&vi).copied().flatten() }
}

fn build_patch_welder(
    subject: &SpecSubjectMesh, tris_a: &[usize], bw: Option<&(Vec<usize>, BTreeSet<usize>)>,
) -> PatchWelder {
    let mesh_tris = subject.indices.as_chunks::<3>().0;
    let mut uniq = BTreeSet::<u32>::new();
    for &ti in tris_a {
        if let Some(&t) = mesh_tris.get(ti) { uniq.extend(t); }
    }
    if let Some((bw_tris, bw_verts)) = bw {
        for &ti in bw_tris {
            if let Some(&t) = mesh_tris.get(ti) { uniq.extend(t); }
        }
        for &vi in bw_verts {
            if vi <= u32::MAX as usize { uniq.insert(vi as u32); }
        }
    }
    let (v2w, pos) = weld_subset_eps(&subject.positions, &uniq, DEFAULT_WELD_EPS_M);
    PatchWelder { v2w, pos }
}

fn resolve_patch_tris(subject: &SpecSubjectMesh, raw: &str) -> (Vec<usize>, BTreeSet<usize>) {
    let (s, mesh_tris) = (strip_reducer(raw.trim()), subject.indices.as_chunks::<3>().0);
    let from_ts = |ts: &[usize]| -> (Vec<usize>, BTreeSet<usize>) {
        let (mut out_t, mut vs) = (Vec::with_capacity(ts.len()), BTreeSet::new());
        for &ti in ts {
            if let Some(&t) = mesh_tris.get(ti) {
                let ids = [t[0] as usize, t[1] as usize, t[2] as usize];
                if ids.iter().all(|&i| subject.positions.get(i).is_some_and(|p| is_finite3(*p))) { out_t.push(ti); vs.extend(ids); }
            }
        }
        (out_t, vs)
    };
    let from_vs = |verts: &[usize]| -> (Vec<usize>, BTreeSet<usize>) {
        let vs: BTreeSet<usize> = verts.iter().copied().filter(|&i| subject.positions.get(i).is_some_and(|p| is_finite3(*p))).collect();
        let ts = mesh_tris.iter().enumerate().filter_map(|(ti, t)| (vs.contains(&(t[0] as usize)) && vs.contains(&(t[1] as usize)) && vs.contains(&(t[2] as usize))).then_some(ti)).collect();
        (ts, vs)
    };
    if let Some(ln) = s.strip_prefix("loop:") {
        if let Some(ts) = subject.loop_tris.get(ln).filter(|v| !v.is_empty()) { return from_ts(ts); }
        return subject.loop_verts.get(ln).map_or_else(|| (Vec::new(), BTreeSet::new()), |v| from_vs(v));
    }
    if let Some(pn) = s.strip_prefix("part:") {
        if let Some((p, b)) = pn.split_once("@bone:") {
            return subject.part_bone_verts.get(&(p.to_owned(), b.to_owned())).map_or_else(|| (Vec::new(), BTreeSet::new()), |v| from_vs(v));
        }
        return lookup_part_verts(subject, pn).map_or_else(|| (Vec::new(), BTreeSet::new()), |v| from_vs(&v));
    }
    if let Some(ts) = subject.loop_tris.get(s).filter(|v| !v.is_empty()) { return from_ts(ts); }
    if let Some(vs) = subject.loop_verts.get(s) { return from_vs(vs); }
    lookup_part_verts(subject, s).map_or_else(|| (Vec::new(), BTreeSet::new()), |v| from_vs(&v))
}

fn extract_shared_boundary(
    subject: &SpecSubjectMesh, tris_a: &[usize], bw: Option<&(Vec<usize>, BTreeSet<usize>)>, welder: &PatchWelder,
) -> Vec<(usize, usize)> {
    let (mesh_tris, mut edge_cnt) = (subject.indices.as_chunks::<3>().0, BTreeMap::<(usize, usize), u32>::new());
    for &ti in tris_a {
        let Some(&t) = mesh_tris.get(ti) else { continue };
        let (Some(w0), Some(w1), Some(w2)) = (welder.get(t[0]), welder.get(t[1]), welder.get(t[2])) else { continue };
        for (u, v) in [(w0, w1), (w1, w2), (w2, w0)] { if u != v { *edge_cnt.entry((u.min(v), u.max(v))).or_insert(0) += 1; } }
    }
    let Some((bw_tris, bw_verts)) = bw else { return edge_cnt.into_iter().filter_map(|(e, c)| (c == 1).then_some(e)).collect(); };
    let (mut bw_edges, mut bw_wverts) = (BTreeSet::<(usize, usize)>::new(), BTreeSet::<usize>::new());
    for &ti in bw_tris {
        let Some(&t) = mesh_tris.get(ti) else { continue };
        let (Some(w0), Some(w1), Some(w2)) = (welder.get(t[0]), welder.get(t[1]), welder.get(t[2])) else { continue };
        bw_wverts.extend([w0, w1, w2]);
        for (u, v) in [(w0, w1), (w1, w2), (w2, w0)] { if u != v { bw_edges.insert((u.min(v), u.max(v))); } }
    }
    if bw_edges.is_empty() {
        for &vi in bw_verts {
            if let Some(w) = welder.get(vi as u32) { bw_wverts.insert(w); }
        }
    }
    edge_cnt.into_iter().filter_map(|(e, c)| {
        let ok = c == 1 && if !bw_edges.is_empty() { bw_edges.contains(&e) } else { bw_wverts.contains(&e.0) && bw_wverts.contains(&e.1) };
        ok.then_some(e)
    }).collect()
}

fn trace_independent_chains(edges: &[(usize, usize)], wpos: &[[f32; 3]]) -> Vec<(Vec<[f32; 3]>, bool)> {
    let mut adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(u, v) in edges { adj.entry(u).or_default().push(v); adj.entry(v).or_default().push(u); }
    for ns in adj.values_mut() { ns.sort_unstable(); ns.dedup(); }
    let (mut used, mut chains, key) = (BTreeSet::<(usize, usize)>::new(), Vec::new(), |u: usize, v: usize| (u.min(v), u.max(v)));
    let starts: Vec<usize> = adj.iter().filter(|(_, ns)| ns.len() != 2).map(|(&u, _)| u).chain(adj.keys().copied()).collect();
    for st in starts {
        while let Some(nx) = adj.get(&st).and_then(|ns| ns.iter().copied().find(|&w| !used.contains(&key(st, w)))) {
            used.insert(key(st, nx));
            let (mut ids, mut cur, mut closed) = (vec![st, nx], nx, false);
            while let Some(w) = adj.get(&cur).and_then(|ns| ns.iter().copied().find(|&w| !used.contains(&key(cur, w)))) {
                used.insert(key(cur, w));
                if w == st { closed = true; break; }
                ids.push(w); cur = w;
            }
            if ids.len() >= 2 { chains.push((ids.into_iter().map(|id| wpos[id]).collect(), closed)); }
        }
    }
    chains
}

fn resample_chain_equal_arc(pts: &[[f32; 3]], closed: bool, samples: usize) -> Vec<[f32; 3]> {
    let seg_n = if closed { pts.len() } else { pts.len().saturating_sub(1) };
    if seg_n == 0 || samples == 0 { return Vec::new(); }
    let mut cum = Vec::with_capacity(seg_n + 1);
    cum.push(0.0f32);
    for i in 0..seg_n { let l = math3::length(math3::sub(pts[(i + 1) % pts.len()], pts[i])); cum.push(cum[i] + if l.is_finite() { l } else { 0.0 }); }
    let total = *cum.last().unwrap_or(&0.0);
    if !total.is_finite() || total <= 1e-7 { return Vec::new(); }
    let (denom, mut out, mut seg) = (if closed { samples as f32 } else { (samples - 1).max(1) as f32 }, Vec::with_capacity(samples), 0usize);
    for k in 0..samples {
        let s = total * (k as f32 / denom);
        while seg + 1 < seg_n && cum[seg + 1] < s { seg += 1; }
        let span = cum[seg + 1] - cum[seg];
        out.push(math3::lerp(pts[seg], pts[(seg + 1) % pts.len()], if span > 1e-9 { ((s - cum[seg]) / span).clamp(0.0, 1.0) } else { 0.0 }));
    }
    out
}

struct TargetTri { v: [[f32; 3]; 3], lo: [f32; 3], hi: [f32; 3] }
fn build_target_tris(subject: &SpecSubjectMesh, tri_ids: &[usize]) -> Vec<TargetTri> {
    let mesh_tris = subject.indices.as_chunks::<3>().0;
    tri_ids.iter().filter_map(|&ti| {
        let t = *mesh_tris.get(ti)?;
        let v = [subject.positions[t[0] as usize], subject.positions[t[1] as usize], subject.positions[t[2] as usize]];
        Some(TargetTri { v, lo: math3::vmin(math3::vmin(v[0], v[1]), v[2]), hi: math3::vmax(math3::vmax(v[0], v[1]), v[2]) })
    }).collect()
}
fn filter_target_tris(all: &[TargetTri], lo: [f32; 3], hi: [f32; 3]) -> Vec<&TargetTri> {
    if all.len() <= MAX_TARGET_TRIS { return all.iter().collect(); }
    let near: Vec<&TargetTri> = all.iter().filter(|t| (0..3).all(|k| t.hi[k] + 0.05 >= lo[k] && t.lo[k] - 0.05 <= hi[k])).collect();
    let pool: Vec<&TargetTri> = if near.is_empty() { all.iter().collect() } else { near };
    if pool.len() <= MAX_TARGET_TRIS { return pool; }
    let stride = (pool.len() / MAX_TARGET_TRIS).max(1);
    pool.into_iter().step_by(stride).collect()
}
fn nearest_on_target(p: [f32; 3], tris: &[&TargetTri], fallback_pts: &[[f32; 3]]) -> (f32, [f32; 3]) {
    let (mut best_d2, mut best_q) = (f32::INFINITY, p);
    for &t in tris {
        let d2_box: f32 = (0..3).map(|k| { let dv = if p[k] < t.lo[k] { t.lo[k] - p[k] } else if p[k] > t.hi[k] { p[k] - t.hi[k] } else { 0.0 }; dv * dv }).sum();
        if d2_box >= best_d2 { continue; }
        let (d2, q) = closest_point_on_tri(p, t.v[0], t.v[1], t.v[2]);
        if d2 < best_d2 { best_d2 = d2; best_q = q; }
    }
    if !best_d2.is_finite() {
        for &q in fallback_pts { let d = math3::sub(q, p); let d2 = math3::dot(d, d); if d2 < best_d2 { best_d2 = d2; best_q = q; } }
    }
    (if best_d2.is_finite() { best_d2.sqrt() } else { f32::INFINITY }, best_q)
}

fn vertex_axis_span(pos: &[[f32; 3]], verts: &[usize], ax: usize, frame: &AnatomicalFrame) -> Option<(f32, [f32; 3], [f32; 3])> {
    let p0 = pos[*verts.first()?];
    let (mut lo_p, mut hi_p) = (p0, p0);
    let (mut lo_v, mut hi_v) = (frame.to_local(p0)[ax], frame.to_local(p0)[ax]);
    for &vi in &verts[1..] {
        let p = pos[vi];
        let lv = frame.to_local(p)[ax];
        if lv < lo_v { lo_v = lv; lo_p = p; }
        if lv > hi_v { hi_v = lv; hi_p = p; }
    }
    Some(((hi_v - lo_v).max(0.0), lo_p, hi_p))
}
fn strip_reducer(s: &str) -> &str { ["min_x", "max_x", "min_y", "max_y", "min_z", "max_z", "centroid"].iter().find_map(|r| s.strip_suffix(r).and_then(|p| p.strip_suffix(':'))).unwrap_or(s) }
fn range_check(v: f32, lo: f32, hi: f32) -> (bool, f32) { (v.is_finite() && v >= lo && v <= hi, if v < lo { v - lo } else if v > hi { v - hi } else { 0.0 }) }
fn fail_r(rule: &SpecRule, target_desc: String, detail: String) -> SpecRuleResult { SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual: 0.0, target_desc, error: 0.0, passed: false, anchor_a: None, anchor_b: None, detail } }
fn is_finite3(p: [f32; 3]) -> bool { p[0].is_finite() && p[1].is_finite() && p[2].is_finite() }
fn req_str(item: &Json, k: &str, id: &str) -> Result<String, String> { item.get(k).and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_owned).ok_or_else(|| format!("rule '{id}' missing '{k}'")) }
fn req_f32(item: &Json, k: &str, id: &str) -> Result<f32, String> { let v = item.get(k).and_then(Json::as_f64).ok_or_else(|| format!("rule '{id}' missing '{k}'"))? as f32; if v.is_finite() { Ok(v) } else { Err(format!("rule '{id}' non-finite '{k}'")) } }
fn req_nonneg(item: &Json, k: &str, id: &str) -> Result<f32, String> { let v = req_f32(item, k, id)?; if v >= 0.0 { Ok(v) } else { Err(format!("rule '{id}' negative '{k}'")) } }
fn parse_axis_opt(item: &Json, key: &str, id: &str) -> Result<u8, String> { if item.get(key).is_some_and(|v| !v.is_null()) { parse_axis_key(item, key, id) } else { parse_axis_key(item, "axis", id) } }
fn parse_axis_key(item: &Json, key: &str, id: &str) -> Result<u8, String> {
    let v = item.get(key).ok_or_else(|| format!("rule '{id}' missing '{key}'"))?;
    if let Some(u) = v.as_u64() { if u <= 2 { return Ok(u as u8); } }
    if let Some(s) = v.as_str() { return match s.trim().to_ascii_lowercase().as_str() { "x" | "0" => Ok(0), "y" | "1" => Ok(1), "z" | "2" => Ok(2), _ => Err(format!("rule '{id}': invalid {key} '{s}'")) }; }
    Err(format!("rule '{id}': invalid {key}"))
}
fn parse_range(item: &Json, k_min: &str, k_max: &str, k_tgt: &str, k_tol: &str, id: &str) -> Result<(f32, f32), String> {
    if item.get(k_min).is_some_and(|v| !v.is_null()) || item.get(k_max).is_some_and(|v| !v.is_null()) {
        let (lo, hi) = (req_f32(item, k_min, id)?, req_f32(item, k_max, id)?);
        if lo > hi { return Err(format!("rule '{id}': {k_min} > {k_max}")); }
        return Ok((lo, hi));
    }
    let (tgt, tol) = (req_f32(item, k_tgt, id)?, req_nonneg(item, k_tol, id)?);
    Ok((tgt - tol, tgt + tol))
}
