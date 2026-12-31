//! Parametric reference blueprint comparator (`SpecSheetV1`) & 3-view orthographic renderer (`S6-5`).
//!
//! 100% domain-agnostic across humans, vehicles, foliage, tech, and architecture: resolves
//! endpoints (`landmark:`, `bone:`, `part:`, `loop:`, `part:<p>@bone:<b>`, `point:`), evaluates
//! up to `MAX_SPEC_RULES` geometric rules, and renders a deterministic 3-view (`Front` +X/+Y |
//! `Side` +Z/+Y | `Top` +X/+Z) orthographic blueprint with dimension lines and `5x7` callouts.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{AnatomicalFrame, ReferenceScale};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::geom::bounds_of_positions;
use crate::passes::contact_graph::closest_point_on_tri;
use crate::passes::quad_topology::weld_positions_eps;
use crate::raster::{Camera, Canvas, Projection, Rgba8};

/// Hard cap on rules in one [`SpecSheetV1`] evaluation.
pub const MAX_SPEC_RULES: usize = 32;

const MAX_GAP_POINTS: usize = 512;
const BG: Rgba8 = [15, 18, 25, 255];
const BAR_BG: Rgba8 = [11, 14, 20, 255];
const GRID: Rgba8 = [30, 38, 52, 160];
const DIVIDER: Rgba8 = [72, 82, 102, 255];
const CLAY_BASE: Rgba8 = [174, 178, 186, 255];
const WIRE_COL: Rgba8 = [92, 106, 128, 120];
const PASS_COL: Rgba8 = [80, 232, 130, 255];
const FAIL_COL: Rgba8 = [248, 86, 86, 255];
const TEXT_FG: Rgba8 = [240, 245, 252, 255];
const BADGE_BG: Rgba8 = [10, 12, 18, 225];

/// Domain-agnostic posed 3D subject with named landmarks, bones, parts, and loops.
#[derive(Clone, Debug, Default)]
pub struct SpecSubjectMesh {
    pub name: String, pub positions: Vec<[f32; 3]>, pub indices: Vec<u32>,
    pub landmarks: BTreeMap<String, [f32; 3]>, pub bones: BTreeMap<String, [f32; 3]>,
    pub part_verts: BTreeMap<String, Vec<usize>>, pub loop_verts: BTreeMap<String, Vec<usize>>,
    pub loop_tris: BTreeMap<String, Vec<usize>>,
    pub part_bone_verts: BTreeMap<(String, String), Vec<usize>>,
}

/// Resolved endpoint: concrete 3D point in metres plus optional backing vertex indices.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedEndpoint { pub point: [f32; 3], pub vertices: Vec<usize> }

/// Parametric check variant inside a [`SpecRule`].
#[derive(Clone, Debug, PartialEq)]
pub enum SpecRuleKind {
    DistanceMm { a: String, b: String, target_mm: f32, tol_mm: f32 },
    AxisSpanMm { target: String, axis: u8, target_mm: f32, tol_mm: f32 },
    AngleDeg { a: String, vertex: String, b: String, target_deg: f32, tol_deg: f32 },
    Ratio { num_a: String, num_b: String, den_a: String, den_b: String, target: f32, tol: f32 },
    SurfaceGapMm { a: String, b: String, min_mm: f32, max_mm: f32 },
    ArcGapProfileMm { a: String, b: String, border_with: Option<String>, samples: u32, max_p95_mm: f32, max_worst_mm: f32 },
    MarginThicknessMm { a: String, border_with: String, min_mm: f32, max_mm: f32 },
    SignedAxisDeltaMm { a: String, b: String, axis: u8, min_mm: f32, max_mm: f32 },
    SpanRatio { num: String, num_axis: u8, den: String, den_axis: u8, min_ratio: f32, max_ratio: f32 },
}

/// One named specification rule in a [`SpecSheetV1`].
#[derive(Clone, Debug, PartialEq)]
pub struct SpecRule { pub id: String, pub label: String, pub kind: SpecRuleKind }

/// Bounded parametric specification sheet (`<= MAX_SPEC_RULES`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpecSheetV1 { pub name: String, pub rules: Vec<SpecRule> }

impl SpecSheetV1 {
    /// Parses a [`SpecSheetV1`] from structured [`Json`], enforcing `rules.len() <= MAX_SPEC_RULES`.
    pub fn from_json(doc: &Json) -> Result<Self, String> {
        let name = doc.get("name").and_then(Json::as_str).unwrap_or("spec_sheet").to_owned();
        let arr = doc.get("rules").and_then(Json::as_array).ok_or_else(|| "missing 'rules' array".to_owned())?;
        if arr.len() > MAX_SPEC_RULES { return Err(format!("spec rule count {} exceeds MAX_SPEC_RULES ({MAX_SPEC_RULES})", arr.len())); }
        let mut rules = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let id = item.get("id").and_then(Json::as_str).filter(|s| !s.is_empty()).map_or_else(|| format!("R{}", i + 1), str::to_owned);
            let label = item.get("label").and_then(Json::as_str).unwrap_or(&id).to_owned();
            let ks = item.get("kind").or_else(|| item.get("type")).and_then(Json::as_str).ok_or_else(|| format!("rule '{id}' missing 'kind'"))?;
            let kind = match ks {
                "distance_mm" => SpecRuleKind::DistanceMm { a: req_str(item, "a", &id)?, b: req_str(item, "b", &id)?, target_mm: req_f32(item, "target_mm", &id)?, tol_mm: req_nonneg(item, "tol_mm", &id)? },
                "axis_span_mm" => SpecRuleKind::AxisSpanMm { target: req_str(item, "target", &id)?, axis: parse_axis(item, &id)?, target_mm: req_f32(item, "target_mm", &id)?, tol_mm: req_nonneg(item, "tol_mm", &id)? },
                "angle_deg" => SpecRuleKind::AngleDeg { a: req_str(item, "a", &id)?, vertex: req_str(item, "vertex", &id)?, b: req_str(item, "b", &id)?, target_deg: req_f32(item, "target_deg", &id)?, tol_deg: req_nonneg(item, "tol_deg", &id)? },
                "ratio" => SpecRuleKind::Ratio { num_a: req_str(item, "num_a", &id)?, num_b: req_str(item, "num_b", &id)?, den_a: req_str(item, "den_a", &id)?, den_b: req_str(item, "den_b", &id)?, target: req_f32(item, "target", &id)?, tol: req_nonneg(item, "tol", &id)? },
                "surface_gap_mm" => {
                    let (min_mm, max_mm) = (req_f32(item, "min_mm", &id)?, req_f32(item, "max_mm", &id)?);
                    if min_mm > max_mm { return Err(format!("rule '{id}': min_mm > max_mm")); }
                    SpecRuleKind::SurfaceGapMm { a: req_str(item, "a", &id)?, b: req_str(item, "b", &id)?, min_mm, max_mm }
                }
                other => match crate::passes::spec_check_arc::parse_v7_rule_kind(other, item, &id)? {
                    Some(k) => k,
                    None => return Err(format!("rule '{id}': unknown kind '{other}'")),
                },
            };
            rules.push(SpecRule { id, label, kind });
        }
        Ok(Self { name, rules })
    }
}

/// Evaluation result for a single [`SpecRule`].
#[derive(Clone, Debug, PartialEq)]
pub struct SpecRuleResult {
    pub id: String, pub label: String, pub actual: f32, pub target_desc: String, pub error: f32,
    pub passed: bool, pub anchor_a: Option<[f32; 3]>, pub anchor_b: Option<[f32; 3]>, pub detail: String,
}
impl SpecRuleResult {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("id", Json::from(self.id.as_str())), ("label", Json::from(self.label.as_str())), ("actual", Json::from(rn(self.actual, 1e3))), ("target_desc", Json::from(self.target_desc.as_str())), ("error", Json::from(rn(self.error, 1e3))), ("passed", Json::from(self.passed)), ("detail", Json::from(self.detail.as_str()))]);
        if let Some(a) = self.anchor_a { o.set("anchor_a", Json::arr(a.map(|v| Json::from(rn(v, 1e4))))); }
        if let Some(b) = self.anchor_b { o.set("anchor_b", Json::arr(b.map(|v| Json::from(rn(v, 1e4))))); }
        o
    }
}

/// Full report returned by [`evaluate_spec_sheet`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpecCheckReport {
    pub space: MeasureSpace, pub sheet_name: String, pub subject_name: String, pub results: Vec<SpecRuleResult>,
    pub pass_count: usize, pub fail_count: usize, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl SpecCheckReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("space", Json::from(self.space.as_str())), ("sheet_name", Json::from(self.sheet_name.as_str())), ("subject_name", Json::from(self.subject_name.as_str())), ("results", Json::arr(self.results.iter().map(SpecRuleResult::to_json))), ("pass_count", Json::from(self.pass_count)), ("fail_count", Json::from(self.fail_count)), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str()))))])
    }
}

/// Derives a deterministic SE(3) [`AnatomicalFrame`] for `subject` from available anatomical or
/// directional bones/landmarks (`DISC-D2`), falling back to [`AnatomicalFrame::identity`] on
/// axis-aligned hard-surface primitives lacking directional pairs.
pub(crate) fn subject_frame(subject: &SpecSubjectMesh) -> AnatomicalFrame {
    let get = |k: &str| subject.bones.get(k).or_else(|| subject.landmarks.get(k)).or_else(|| subject.landmarks.get(&format!("bone.{k}"))).copied();
    let lr = [("upperarm_l", "upperarm_r"), ("thigh_l", "thigh_r"), ("eye_l", "eye_r"), ("head.face.tragion_l", "head.face.tragion_r"), ("head.eye_l.pupil", "head.eye_r.pupil"), ("head.mouth.corner_l", "head.mouth.corner_r")]
        .iter().find_map(|&(l, r)| get(l).zip(get(r)).filter(|&(a, b)| math3::length(math3::sub(a, b)) > 1e-4));
    let up = [("hips", "neck"), ("pelvis", "neck"), ("hips", "chest"), ("head.face.menton", "head.face.glabella"), ("hub_origin", "mast_tip")]
        .iter().find_map(|&(a, b)| get(a).zip(get(b)).filter(|&(p, q)| math3::length(math3::sub(q, p)) > 1e-4));
    let fwd = [("tail_beacon", "nose_sensor"), ("head.face.tragion_l", "head.face.glabella")]
        .iter().find_map(|&(a, b)| get(a).zip(get(b)).filter(|&(p, q)| math3::length(math3::sub(q, p)) > 1e-4));
    match (lr, up, fwd) {
        (Some((l, r)), Some((a, b)), _) => {
            let o = get("hips").or_else(|| get("head.face.glabella")).unwrap_or_else(|| math3::scale(math3::add(l, r), 0.5));
            AnatomicalFrame::from_right_up(o, math3::sub(l, r), math3::sub(b, a), ReferenceScale::default())
        }
        (None, Some((a, b)), Some((fa, fb))) => {
            AnatomicalFrame::from_up_fwd(a, math3::sub(b, a), math3::sub(fb, fa), ReferenceScale::default())
        }
        _ => AnatomicalFrame::identity(),
    }
}

/// Resolves an endpoint grammar string against `subject` deterministically.
pub fn resolve_endpoint(subject: &SpecSubjectMesh, spec: &str) -> Result<ResolvedEndpoint, String> {
    let frame = subject_frame(subject);
    let s = spec.trim();
    if s.is_empty() { return Err("empty endpoint".into()); }
    if let Some(name) = s.strip_prefix("landmark:") {
        let &p = subject.landmarks.get(name).ok_or_else(|| format!("landmark '{name}' not found"))?;
        return check_finite(p, s).map(|point| ResolvedEndpoint { point, vertices: Vec::new() });
    }
    if let Some(name) = s.strip_prefix("bone:") {
        let &p = subject.bones.get(name).ok_or_else(|| format!("bone '{name}' not found"))?;
        return check_finite(p, s).map(|point| ResolvedEndpoint { point, vertices: Vec::new() });
    }
    if let Some(coords) = s.strip_prefix("point:") {
        let vals: Vec<f32> = coords.split(',').map(|t| t.trim().parse::<f32>().map_err(|_| format!("invalid float in '{s}'"))).collect::<Result<_, _>>()?;
        if vals.len() != 3 { return Err(format!("point endpoint '{s}' requires 3 coordinates")); }
        return check_finite([vals[0], vals[1], vals[2]], s).map(|point| ResolvedEndpoint { point, vertices: Vec::new() });
    }
    if let Some(rest) = s.strip_prefix("part:") {
        let (body, red) = split_reducer(rest);
        if let Some((pn, bn)) = body.split_once("@bone:") {
            let verts = subject.part_bone_verts.get(&(pn.to_owned(), bn.to_owned())).ok_or_else(|| format!("part@bone '{pn}@bone:{bn}' not found"))?;
            return reduce_vertex_set(&subject.positions, verts, red.unwrap_or("centroid"), s, &frame);
        }
        let verts = crate::passes::spec_check_arc::lookup_part_verts(subject, body).ok_or_else(|| format!("part '{body}' not found"))?;
        return reduce_vertex_set(&subject.positions, &verts, red.unwrap_or("centroid"), s, &frame);
    }
    if let Some(rest) = s.strip_prefix("loop:") {
        let (ln, red) = split_reducer(rest);
        let verts = subject.loop_verts.get(ln).ok_or_else(|| format!("loop '{ln}' not found"))?;
        return reduce_vertex_set(&subject.positions, verts, red.unwrap_or("centroid"), s, &frame);
    }
    Err(format!("unsupported endpoint syntax '{s}'"))
}

/// Evaluates all rules in `sheet` (capped at [`MAX_SPEC_RULES`]) against `subject`.
pub fn evaluate_spec_sheet(subject: &SpecSubjectMesh, sheet: &SpecSheetV1) -> SpecCheckReport {
    let mut failures = Vec::new();
    let eval_len = sheet.rules.len().min(MAX_SPEC_RULES);
    if sheet.rules.len() > MAX_SPEC_RULES {
        failures.push(format!("spec rule count {} exceeds MAX_SPEC_RULES ({MAX_SPEC_RULES})", sheet.rules.len()));
    }
    let (mut results, mut pass_count, mut fail_count, mut hotspots) = (Vec::with_capacity(eval_len), 0usize, 0usize, Vec::new());
    for rule in &sheet.rules[..eval_len] {
        let res = eval_rule(subject, rule);
        if res.passed {
            pass_count += 1;
        } else {
            fail_count += 1;
            failures.push(format!("{} ({}): {}", res.id, res.label, res.detail));
            let pos = res.anchor_a.or(res.anchor_b).unwrap_or([0.0; 3]);
            let mut h = SightHotspot::new(res.id.as_str(), res.error, rule_unit(&rule.kind), pos, subject.name.as_str());
            if let Some(tag) = rule_loop_tag(&rule.kind) { h = h.with_loop_tag(tag); }
            hotspots.push(h);
        }
        results.push(res);
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    SpecCheckReport { space: MeasureSpace::Posed, sheet_name: sheet.name.clone(), subject_name: subject.name.clone(), results, pass_count, fail_count, hotspots, passed: failures.is_empty(), failures }
}

/// Renders a crisp 3-view orthographic blueprint (`Front` +X/+Y | `Side` +Z/+Y | `Top` +X/+Z)
/// with clay/wireframe silhouette, colored pass/fail dimension lines, and `5x7` callouts.
pub fn render_spec_blueprint(subject: &SpecSubjectMesh, report: &SpecCheckReport, tile_size: u32) -> Canvas {
    let (ts, header_h) = (tile_size.clamp(96, 768), 22u32);
    let (out_w, out_h) = (ts.saturating_mul(3), header_h.saturating_add(ts));
    let (mut lo, mut hi, mut center, mut radius) = bounds_of_positions(&subject.positions);
    let subj_ext = math3::sub(hi, lo);
    let subj_span = subj_ext[0].max(subj_ext[1]).max(subj_ext[2]).max(0.02);
    let (mut alo, mut ahi, mut acnt) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], 0usize);
    for r in &report.results {
        for pt in [r.anchor_a, r.anchor_b].into_iter().flatten() {
            alo = math3::vmin(alo, pt); ahi = math3::vmax(ahi, pt); acnt += 1;
        }
    }
    if acnt >= 2 {
        let a_ext = math3::sub(ahi, alo);
        let a_span = a_ext[0].max(a_ext[1]).max(a_ext[2]);
        if a_span > 1e-4 && a_span < subj_span * 0.45 {
            lo = alo; hi = ahi;
            center = math3::scale(math3::add(alo, ahi), 0.5);
            radius = (math3::length(a_ext) * 0.5 * 1.45).max(0.08);
        }
    }
    let ext = math3::sub(hi, lo);
    let half_h = (ext[0].max(ext[1]).max(ext[2]) * 0.72).max(radius * 0.78).max(0.04);
    let dist = (half_h * 8.0).max(1.0);
    let frame = subject_frame(subject);
    let proj = Projection::Ortho { half_height: half_h, near: 0.01, far: dist * 4.0 };
    let views: [(&str, Camera); 3] = [
        ("FRONT +X/+Y", Camera::look_at(math3::add(center, math3::scale(frame.e_fwd, dist)), center, frame.e_up, proj)),
        ("SIDE +Z/+Y", Camera::look_at(math3::sub(center, math3::scale(frame.e_right, dist)), center, frame.e_up, proj)),
        ("TOP +X/+Z", Camera::look_at(math3::add(center, math3::scale(frame.e_up, dist)), center, math3::scale(frame.e_fwd, -1.0), proj)),
    ];

    let mut sheet = Canvas::new(out_w, out_h, BAR_BG);
    let title = format!("SPEC BLUEPRINT: {}", if report.sheet_name.is_empty() { &subject.name } else { &report.sheet_name });
    sheet.draw_text(6, 7, &title, TEXT_FG, 1);
    let status = format!("{} ({}/{})", if report.passed { "PASS" } else { "FAIL" }, report.pass_count, report.results.len());
    sheet.draw_text((out_w as i32 - (status.chars().count() as i32) * 6 - 6).max(6), 7, &status, if report.passed { PASS_COL } else { FAIL_COL }, 1);
    sheet.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);

    let (light, tris) = (math3::normalize([0.35, 0.72, 0.58]), subject.indices.as_chunks::<3>().0);
    let w_stride = (tris.len() / 1200).max(1);
    for (vi, (label, cam)) in views.iter().enumerate() {
        let mut tile = Canvas::new(ts, ts, BG);
        draw_grid(&mut tile, 6);
        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < subject.positions.len() && b < subject.positions.len() && c < subject.positions.len() {
                tile.draw_triangle_lit(cam, [subject.positions[a], subject.positions[b], subject.positions[c]], CLAY_BASE, light);
            }
        }
        for &t in tris.iter().step_by(w_stride) {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < subject.positions.len() && b < subject.positions.len() && c < subject.positions.len() {
                for (u, v) in [(a, b), (b, c), (c, a)] { tile.draw_line_3d(cam, subject.positions[u], subject.positions[v], WIRE_COL, true, 1e-3); }
            }
        }
        draw_rule_dimensions(&mut tile, cam, &report.results, vi == 0);
        tile.draw_label_badge(4, 4, label, TEXT_FG, BADGE_BG);
        sheet.blit((vi as u32) * ts, header_h, &tile);
    }
    for c in 1..3 { sheet.draw_line_2d((c * ts) as i32, header_h as i32, (c * ts) as i32, out_h as i32 - 1, DIVIDER); }
    sheet
}

fn eval_rule(subject: &SpecSubjectMesh, rule: &SpecRule) -> SpecRuleResult {
    match &rule.kind {
        SpecRuleKind::DistanceMm { a, b, target_mm, tol_mm } => {
            let td = format!("{target_mm:.1}+/-{tol_mm:.1}mm");
            let (Ok(ea), Ok(eb)) = (resolve_endpoint(subject, a), resolve_endpoint(subject, b)) else { return failed_res(rule, td, format!("endpoint resolution failed for '{a}' or '{b}'")); };
            let actual = math3::length(math3::sub(eb.point, ea.point)) * 1000.0;
            let pass = tol_mm.is_finite() && *tol_mm >= 0.0 && (actual - *target_mm).abs() <= *tol_mm;
            ok_res(rule, actual, td, actual - *target_mm, pass, ea.point, eb.point, "mm")
        }
        SpecRuleKind::AxisSpanMm { target, axis, target_mm, tol_mm } => {
            let td = format!("{target_mm:.1}+/-{tol_mm:.1}mm");
            if *axis > 2 { return failed_res(rule, td, format!("invalid axis {axis}")); }
            let Ok(et) = resolve_endpoint(subject, target) else { return failed_res(rule, td, format!("endpoint resolution failed for '{target}'")); };
            if et.vertices.is_empty() { return failed_res(rule, td, format!("'{target}' has no vertex subset for axis span")); }
            let (ax, frame) = (*axis as usize, subject_frame(subject));
            let (mut lo_p, mut hi_p) = (subject.positions[et.vertices[0]], subject.positions[et.vertices[0]]);
            let (mut lo_v, mut hi_v) = (frame.to_local(lo_p)[ax], frame.to_local(hi_p)[ax]);
            for &vi in &et.vertices[1..] {
                let p = subject.positions[vi];
                let lv = frame.to_local(p)[ax];
                if lv < lo_v { lo_v = lv; lo_p = p; }
                if lv > hi_v { hi_v = lv; hi_p = p; }
            }
            let actual = (hi_v - lo_v) * 1000.0;
            let pass = tol_mm.is_finite() && *tol_mm >= 0.0 && (actual - *target_mm).abs() <= *tol_mm;
            ok_res(rule, actual, td, actual - *target_mm, pass, lo_p, hi_p, "mm")
        }
        SpecRuleKind::AngleDeg { a, vertex, b, target_deg, tol_deg } => {
            let td = format!("{target_deg:.1}+/-{tol_deg:.1}deg");
            let (Ok(ea), Ok(ev), Ok(eb)) = (resolve_endpoint(subject, a), resolve_endpoint(subject, vertex), resolve_endpoint(subject, b)) else { return failed_res(rule, td, format!("endpoint resolution failed for angle '{a}'/'{vertex}'/'{b}'")); };
            let (u, v) = (math3::sub(ea.point, ev.point), math3::sub(eb.point, ev.point));
            let (lu, lv) = (math3::length(u), math3::length(v));
            if lu <= 1e-8 || lv <= 1e-8 { return failed_res(rule, td, "degenerate zero-length angle leg".into()); }
            let actual = dmath::acos((math3::dot(u, v) / (lu * lv)).clamp(-1.0, 1.0)) * (180.0 / PI);
            let pass = tol_deg.is_finite() && *tol_deg >= 0.0 && (actual - *target_deg).abs() <= *tol_deg;
            ok_res(rule, actual, td, actual - *target_deg, pass, ea.point, eb.point, "deg")
        }
        SpecRuleKind::Ratio { num_a, num_b, den_a, den_b, target, tol } => {
            let td = format!("{target:.3}+/-{tol:.3}");
            let (Ok(na), Ok(nb), Ok(da), Ok(db)) = (resolve_endpoint(subject, num_a), resolve_endpoint(subject, num_b), resolve_endpoint(subject, den_a), resolve_endpoint(subject, den_b)) else { return failed_res(rule, td, "endpoint resolution failed for ratio".into()); };
            let den = math3::length(math3::sub(db.point, da.point));
            if den <= 1e-8 { return failed_res(rule, td, "zero denominator in ratio".into()); }
            let actual = math3::length(math3::sub(nb.point, na.point)) / den;
            let pass = tol.is_finite() && *tol >= 0.0 && (actual - *target).abs() <= *tol;
            ok_res(rule, actual, td, actual - *target, pass, na.point, nb.point, "")
        }
        SpecRuleKind::SurfaceGapMm { a, b, min_mm, max_mm } => {
            let td = format!("[{min_mm:.1},{max_mm:.1}]mm");
            let (Ok(ea), Ok(eb)) = (resolve_endpoint(subject, a), resolve_endpoint(subject, b)) else { return failed_res(rule, td, format!("endpoint resolution failed for surface gap '{a}'/'{b}'")); };
            let (best_d, best_a, best_b) = min_surface_gap(subject, &ea, &eb);
            let actual = best_d * 1000.0;
            let passed = actual.is_finite() && min_mm.is_finite() && max_mm.is_finite() && actual >= *min_mm && actual <= *max_mm;
            let err = if actual < *min_mm { actual - *min_mm } else if actual > *max_mm { actual - *max_mm } else { 0.0 };
            ok_res(rule, actual, td, err, passed, best_a, best_b, "mm")
        }
        _ => crate::passes::spec_check_arc::eval_v7_rule(subject, rule).expect("v7 rule kind"),
    }
}

struct GapTri { v: [[f32; 3]; 3], n: [f32; 3] }

/// Computes minimum signed 3D surface gap between endpoints `ea` and `eb`: signed along outward
/// triangle normals when the target subset forms a closed shell (so interpenetration reports
/// negative mm), unsigned for open sheets or pure point/landmark pairs.
fn min_surface_gap(subject: &SpecSubjectMesh, ea: &ResolvedEndpoint, eb: &ResolvedEndpoint) -> (f32, [f32; 3], [f32; 3]) {
    let (pa, pb) = (collect_points(&subject.positions, ea), collect_points(&subject.positions, eb));
    let ((ta, ta_closed), (tb, tb_closed)) = (subset_triangles(subject, &ea.vertices), subset_triangles(subject, &eb.vertices));
    let (mut best_s, mut best_a, mut best_b) = (f32::INFINITY, ea.point, eb.point);
    let mut scan = |pts: &[[f32; 3]], tris: &[GapTri], closed: bool, flip: bool| {
        for &p in pts {
            let (mut d2_min, mut q_best, mut s_sum, mut s_cnt) = (f32::INFINITY, p, 0.0f32, 0u32);
            for t in tris {
                let (d2, q) = closest_point_on_tri(p, t.v[0], t.v[1], t.v[2]);
                let sd = math3::dot(math3::sub(p, q), t.n);
                if d2 < d2_min * 0.9998 - 1e-11 { d2_min = d2; q_best = q; s_sum = sd; s_cnt = 1; }
                else if d2 <= d2_min * 1.0002 + 1e-11 { if d2 < d2_min { d2_min = d2; q_best = q; } s_sum += sd; s_cnt += 1; }
            }
            if !d2_min.is_finite() { continue; }
            let dist = d2_min.sqrt();
            let signed = if closed && s_cnt > 0 && (s_sum / s_cnt as f32) < -1e-4 { -dist } else { dist };
            if signed < best_s { best_s = signed; if flip { best_a = q_best; best_b = p; } else { best_a = p; best_b = q_best; } }
        }
    };
    if !tb.is_empty() { scan(&pa, &tb, tb_closed, false); }
    if !ta.is_empty() { scan(&pb, &ta, ta_closed, true); }
    if !best_s.is_finite() {
        let mut best_d2 = f32::INFINITY;
        for &x in &pa { for &y in &pb { let d = math3::sub(y, x); let d2 = math3::dot(d, d); if d2 < best_d2 { best_d2 = d2; best_a = x; best_b = y; } } }
        if best_d2.is_finite() { best_s = best_d2.sqrt(); }
    }
    (if best_s.is_finite() { best_s } else { 0.0 }, best_a, best_b)
}

fn subset_triangles(subject: &SpecSubjectMesh, verts: &[usize]) -> (Vec<GapTri>, bool) {
    if verts.len() < 3 || subject.indices.len() < 3 { return (Vec::new(), false); }
    let set: BTreeSet<usize> = verts.iter().copied().collect();
    let mut raw = Vec::new();
    for &t in subject.indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if set.contains(&a) && set.contains(&b) && set.contains(&c) {
            let (pa, pb, pc) = (subject.positions[a], subject.positions[b], subject.positions[c]);
            let rn = math3::tri_normal(pa, pb, pc); let len = math3::length(rn);
            if len.is_finite() && len > 1e-12 { raw.push(GapTri { v: [pa, pb, pc], n: math3::scale(rn, 1.0 / len) }); }
        }
    }
    let closed = tris_are_closed(&raw);
    if closed && !raw.is_empty() {
        let r0 = raw[0].v[0];
        let vol: f64 = raw.iter().map(|t| {
            let (a, b, c) = (math3::sub(t.v[0], r0), math3::sub(t.v[1], r0), math3::sub(t.v[2], r0));
            f64::from(math3::dot(a, math3::cross(b, c)))
        }).sum();
        if vol < 0.0 { for t in &mut raw { t.n = math3::scale(t.n, -1.0); } }
    }
    let cap = MAX_GAP_POINTS * 4;
    if raw.len() > cap {
        let stride = (raw.len() / cap).max(1);
        raw = raw.into_iter().step_by(stride).collect();
    }
    (raw, closed)
}

fn tris_are_closed(tris: &[GapTri]) -> bool {
    if tris.len() < 4 { return false; }
    let mut flat = Vec::with_capacity(tris.len() * 3);
    for t in tris { flat.extend_from_slice(&t.v); }
    let (v2w, _) = weld_positions_eps(&flat, 1e-4);
    let mut edges: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for (ti, _) in tris.iter().enumerate() {
        let (Some(w0), Some(w1), Some(w2)) = (v2w[ti * 3], v2w[ti * 3 + 1], v2w[ti * 3 + 2]) else { continue };
        for (u, v) in [(w0, w1), (w1, w2), (w2, w0)] {
            if u != v { *edges.entry(if u < v { (u, v) } else { (v, u) }).or_insert(0) += 1; }
        }
    }
    edges.values().filter(|&&c| c == 1).count() * 20 <= edges.len()
}

fn rule_unit(kind: &SpecRuleKind) -> &'static str {
    match kind {
        SpecRuleKind::AngleDeg { .. } => "deg",
        SpecRuleKind::Ratio { .. } | SpecRuleKind::SpanRatio { .. } => "ratio",
        _ => "mm",
    }
}

fn rule_loop_tag(kind: &SpecRuleKind) -> Option<&str> {
    let ep = match kind {
        SpecRuleKind::DistanceMm { a, .. }
        | SpecRuleKind::SurfaceGapMm { a, .. }
        | SpecRuleKind::ArcGapProfileMm { a, .. }
        | SpecRuleKind::MarginThicknessMm { a, .. }
        | SpecRuleKind::SignedAxisDeltaMm { a, .. } => a.as_str(),
        SpecRuleKind::AxisSpanMm { target, .. } => target.as_str(),
        SpecRuleKind::AngleDeg { vertex, .. } => vertex.as_str(),
        SpecRuleKind::Ratio { num_a, .. } => num_a.as_str(),
        SpecRuleKind::SpanRatio { num, .. } => num.as_str(),
    };
    ep.strip_prefix("loop:").map(|s| split_reducer(s).0)
}

fn draw_rule_dimensions(tile: &mut Canvas, cam: &Camera, results: &[SpecRuleResult], show_legend: bool) {
    let (w, h) = (tile.width, tile.height);
    let mut placed: Vec<(i32, i32, i32)> = Vec::new();
    for (idx, r) in results.iter().enumerate() {
        let col = if r.passed { PASS_COL } else { FAIL_COL };
        if let (Some(a), Some(b)) = (r.anchor_a, r.anchor_b) {
            if let (Some(pa), Some(pb)) = (cam.project(a, w, h), cam.project(b, w, h)) {
                let (x0, y0, x1, y1) = (dmath::round(pa.x) as i32, dmath::round(pa.y) as i32, dmath::round(pb.x) as i32, dmath::round(pb.y) as i32);
                tile.draw_line_2d(x0, y0, x1, y1, col);
                draw_tick_arrow(tile, x0, y0, x1, y1, col);
                draw_tick_arrow(tile, x1, y1, x0, y0, col);
                let bw = (r.id.chars().count() as i32) * 6 + 6;
                let max_x = (w as i32).saturating_sub(bw + 4).max(4);
                let max_y = (h as i32).saturating_sub(16).max(18);
                let (base_x, base_y) = (((x0 + x1) / 2).clamp(4, max_x), ((y0 + y1) / 2).clamp(18, max_y));
                let (mut bx, mut by) = (base_x, base_y);
                'place: for step in 0..10i32 {
                    let dy = if step == 0 { 0 } else if step % 2 == 1 { ((step + 1) / 2) * 14 } else { -(step / 2) * 14 };
                    let cy = (base_y + dy).clamp(18, max_y);
                    for dx in [0, bw + 4, -(bw + 4), (bw + 4) * 2, -(bw + 4) * 2] {
                        let cx = (base_x + dx).clamp(4, max_x);
                        if !placed.iter().any(|&(px, py, pw)| cx < px + pw + 3 && px < cx + bw + 3 && (cy - py).abs() < 14) {
                            bx = cx; by = cy; break 'place;
                        }
                    }
                }
                placed.push((bx, by, bw));
                tile.draw_label_badge(bx, by, &r.id, col, BADGE_BG);
            }
        }
        if show_legend && idx < 6 {
            let tag = format!("{} {:.1} vs {} [{}]", r.id, r.actual, r.target_desc, if r.passed { "PASS" } else { "FAIL" });
            let ly = (h as i32) - 13 * ((idx as i32) + 1) - 2;
            if ly >= 20 { tile.draw_label_badge(4, ly, &tag, col, BADGE_BG); }
        }
    }
}

fn draw_tick_arrow(tile: &mut Canvas, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgba8) {
    let (dx, dy) = ((x1 - x0) as f32, (y1 - y0) as f32);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 3.0 { tile.draw_line_2d(x0 - 3, y0, x0 + 3, y0, c); tile.draw_line_2d(x0, y0 - 3, x0, y0 + 3, c); return; }
    let (ux, uy) = (dx / len, dy / len);
    let (px, py, bx, by) = (-uy * 4.0, ux * 4.0, x0 as f32 + ux * 5.0, y0 as f32 + uy * 5.0);
    tile.draw_line_2d(dmath::round(x0 as f32 - px) as i32, dmath::round(y0 as f32 - py) as i32, dmath::round(x0 as f32 + px) as i32, dmath::round(y0 as f32 + py) as i32, c);
    tile.draw_line_2d(x0, y0, dmath::round(bx - uy * 2.5) as i32, dmath::round(by + ux * 2.5) as i32, c);
    tile.draw_line_2d(x0, y0, dmath::round(bx + uy * 2.5) as i32, dmath::round(by - ux * 2.5) as i32, c);
}

fn draw_grid(tile: &mut Canvas, divs: u32) {
    let (w, h) = (tile.width as i32, tile.height as i32);
    for k in 1..divs {
        tile.draw_line_2d(((tile.width * k) / divs) as i32, 0, ((tile.width * k) / divs) as i32, h - 1, GRID);
        tile.draw_line_2d(0, ((tile.height * k) / divs) as i32, w - 1, ((tile.height * k) / divs) as i32, GRID);
    }
}

fn split_reducer(s: &str) -> (&str, Option<&str>) {
    for r in ["min_x", "max_x", "min_y", "max_y", "min_z", "max_z", "centroid"] {
        if let Some(p) = s.strip_suffix(r).and_then(|p| p.strip_suffix(':')) { return (p, Some(r)); }
    }
    (s, None)
}

fn reduce_vertex_set(pos: &[[f32; 3]], raw: &[usize], reducer: &str, spec: &str, frame: &AnatomicalFrame) -> Result<ResolvedEndpoint, String> {
    let verts: Vec<usize> = raw.iter().copied().filter(|&i| pos.get(i).is_some_and(|p| p.iter().all(|v| v.is_finite()))).collect();
    if verts.is_empty() { return Err(format!("endpoint '{spec}' resolved to zero valid vertices")); }
    let point = match reducer {
        "centroid" => {
            let mut sum = [0.0f64; 3];
            for &i in &verts { for k in 0..3 { sum[k] += f64::from(pos[i][k]); } }
            let inv = 1.0 / verts.len() as f64;
            [(sum[0] * inv) as f32, (sum[1] * inv) as f32, (sum[2] * inv) as f32]
        }
        "min_x" => pick_extreme(pos, &verts, 0, true, frame), "max_x" => pick_extreme(pos, &verts, 0, false, frame),
        "min_y" => pick_extreme(pos, &verts, 1, true, frame), "max_y" => pick_extreme(pos, &verts, 1, false, frame),
        "min_z" => pick_extreme(pos, &verts, 2, true, frame), "max_z" => pick_extreme(pos, &verts, 2, false, frame),
        other => return Err(format!("unknown reducer '{other}' in '{spec}'")),
    };
    Ok(ResolvedEndpoint { point, vertices: verts })
}

fn pick_extreme(pos: &[[f32; 3]], verts: &[usize], ax: usize, is_min: bool, frame: &AnatomicalFrame) -> [f32; 3] {
    verts[1..].iter().fold(pos[verts[0]], |b, &i| {
        let (p, pv, bv) = (pos[i], frame.to_local(pos[i])[ax], frame.to_local(b)[ax]);
        if (is_min && pv < bv) || (!is_min && pv > bv) { p } else { b }
    })
}

fn collect_points(pos: &[[f32; 3]], ep: &ResolvedEndpoint) -> Vec<[f32; 3]> {
    if ep.vertices.is_empty() { return vec![ep.point]; }
    ep.vertices.iter().step_by((ep.vertices.len() / MAX_GAP_POINTS).max(1)).map(|&i| pos[i]).collect()
}

#[allow(clippy::too_many_arguments)]
fn ok_res(rule: &SpecRule, actual: f32, td: String, error: f32, passed: bool, a: [f32; 3], b: [f32; 3], unit: &str) -> SpecRuleResult {
    let detail = format!("{actual:.2}{unit} vs {td} ({})", if passed { "PASS" } else { "FAIL" });
    SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual, target_desc: td, error, passed, anchor_a: Some(a), anchor_b: Some(b), detail }
}
fn failed_res(rule: &SpecRule, target_desc: String, detail: String) -> SpecRuleResult {
    SpecRuleResult { id: rule.id.clone(), label: rule.label.clone(), actual: 0.0, target_desc, error: 0.0, passed: false, anchor_a: None, anchor_b: None, detail }
}
fn check_finite(p: [f32; 3], s: &str) -> Result<[f32; 3], String> { if p.iter().all(|v| v.is_finite()) { Ok(p) } else { Err(format!("non-finite coordinate in '{s}'")) } }
fn req_str(item: &Json, k: &str, id: &str) -> Result<String, String> { item.get(k).and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_owned).ok_or_else(|| format!("rule '{id}' missing '{k}'")) }
fn req_f32(item: &Json, k: &str, id: &str) -> Result<f32, String> { let v = item.get(k).and_then(Json::as_f64).ok_or_else(|| format!("rule '{id}' missing '{k}'"))? as f32; if v.is_finite() { Ok(v) } else { Err(format!("rule '{id}' non-finite '{k}'")) } }
fn req_nonneg(item: &Json, k: &str, id: &str) -> Result<f32, String> { let v = req_f32(item, k, id)?; if v >= 0.0 { Ok(v) } else { Err(format!("rule '{id}' negative '{k}'")) } }
fn parse_axis(item: &Json, id: &str) -> Result<u8, String> {
    let v = item.get("axis").ok_or_else(|| format!("rule '{id}' missing 'axis'"))?;
    if let Some(u) = v.as_u64() { if u <= 2 { return Ok(u as u8); } }
    if let Some(s) = v.as_str() { return match s.trim().to_ascii_lowercase().as_str() { "x" | "0" => Ok(0), "y" | "1" => Ok(1), "z" | "2" => Ok(2), _ => Err(format!("rule '{id}': invalid axis '{s}'")) }; }
    Err(format!("rule '{id}': invalid axis"))
}
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }
