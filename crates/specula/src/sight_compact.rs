//! Token-first Sight Next response shaping, `opts` flattening, and `include_image` suppression (`S1`).
//!
//! Shares [`SightResponseMode`] (`specula_sight::ResponseMode`) and [`MeasureSpace`] with
//! `specula-sight::diagnostic`. Pure deterministic formatting: zero `fs::*`, zero `png::encode`,
//! zero `thread::spawn`, zero `unsafe`, zero prints.

use std::path::Path;

use specula_core::{base64, Json};
use specula_protocol::{Content, SessionInfo, ToolOutput};
pub use specula_sight::{MeasureSpace, ResponseMode as SightResponseMode};

pub use crate::sight_focus::{frame_sphere_camera, parse_camera_focus, CameraFocusSpec};
use crate::tools::{bool_arg, string_arg};
use crate::Engine;

/// Strict JSON byte ceiling for `response_mode: "triage"` (`< 400 B`).
pub const TRIAGE_MAX_BYTES: usize = 399;
/// Strict JSON byte ceiling for `response_mode: "compact"` (`< 1.2 KB`).
pub const COMPACT_MAX_BYTES: usize = 1199;
/// Strict JSON byte ceiling for `sight_stream action="diff"` `only_changed_metrics: true` (`< 800 B`).
pub const DIFF_METRICS_MAX_BYTES: usize = 799;

/// Optional response controls parsed from any Sight lab tool call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SightOutputOpts {
    pub response_mode: Option<SightResponseMode>,
    pub include_image: Option<bool>,
}

/// Resolved response controls after applying session `--response-format` defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedSightOutput {
    pub mode: SightResponseMode,
    pub include_image: bool,
}

impl SightOutputOpts {
    /// Default MCP sessions (`session_detailed == false`) resolve to `Compact` + `include_image: false`.
    /// `Full` resolves `include_image` to `true` unless the caller explicitly passed `include_image: false`.
    pub fn resolve(self, session_detailed: bool) -> ResolvedSightOutput {
        let mode = self.response_mode.unwrap_or(if session_detailed {
            SightResponseMode::Full
        } else {
            SightResponseMode::Compact
        });
        let include_image = self.include_image.unwrap_or(mode.default_include_image());
        ResolvedSightOutput { mode, include_image }
    }
}

/// Flattens optional `"opts": { ... }` object into top-level arguments while preserving legacy
/// top-level keys as seamless fallback aliases. Fails closed on non-object or nested `"opts"`.
pub fn merge_opts(args: &Json) -> Result<Json, String> {
    let Some(pairs) = args.as_object() else { return Ok(args.clone()); };
    let Some(opts_val) = args.get("opts").filter(|v| !v.is_null()) else {
        return Ok(Json::Obj(pairs.iter().filter(|(k, _)| k != "opts").cloned().collect()));
    };
    let Some(opt_pairs) = opts_val.as_object() else {
        return Err("'opts' must be a JSON object".into());
    };
    if opt_pairs.iter().any(|(k, _)| k == "opts") {
        return Err("'opts' must not contain a nested 'opts' key".into());
    }
    let mut merged: Vec<(String, Json)> = pairs.iter().filter(|(k, _)| k != "opts").cloned().collect();
    for (k, v) in opt_pairs {
        if let Some(slot) = merged.iter_mut().find(|(ek, _)| ek == k) {
            slot.1 = v.clone();
        } else {
            merged.push((k.clone(), v.clone()));
        }
    }
    Ok(Json::Obj(merged))
}

/// Parses `response_mode` and `include_image` from merged arguments.
pub fn parse_output_opts(args: &Json) -> Result<SightOutputOpts, String> {
    let response_mode = match string_arg(args, "response_mode")? {
        None => None,
        Some(s) => Some(SightResponseMode::parse(s).ok_or_else(|| {
            format!("'response_mode' must be \"triage\", \"compact\", or \"full\", not '{}'", crate::bounds::echo(s))
        })?),
    };
    let include_image = bool_arg(args, "include_image")?;
    Ok(SightOutputOpts { response_mode, include_image })
}

impl Engine {
    /// Resolves `SightOutputOpts` against the session's `--response-format` / `agent_hello` default.
    pub(crate) fn resolve_sight_output(&self, opts: SightOutputOpts, session: &SessionInfo) -> ResolvedSightOutput {
        let detailed = self.formats.get(&session.id) == crate::response::Format::Detailed;
        opts.resolve(detailed)
    }
}

/// Builds the final [`ToolOutput`] honoring `response_mode` (`triage` < 400 B, `compact` < 1.2 KB,
/// `full` lossless) and `include_image` (omits inline `Content::Image` when `false` while always
/// returning `"image_path"` when a PNG was saved to disk).
pub fn shape_sight_output(
    tool: &str,
    mut full_json: Json,
    png_bytes: Option<Vec<u8>>,
    saved_path: Option<&Path>,
    resolved: ResolvedSightOutput,
) -> ToolOutput {
    if let Some(p) = saved_path {
        let ps = p.display().to_string();
        if full_json.get("image_path").is_none() {
            full_json.set("image_path", Json::from(ps.as_str()));
        }
    }
    let body = match resolved.mode {
        SightResponseMode::Full => full_json,
        mode => compact_json_for_mode(tool, &full_json, saved_path, mode),
    };
    let mut content = Vec::with_capacity(2);
    if resolved.include_image {
        if let Some(bytes) = png_bytes {
            content.push(Content::Image {
                mime_type: "image/png".into(),
                data_base64: base64::encode(&bytes),
            });
        }
    }
    content.push(Content::Text(body.to_string()));
    ToolOutput { content, is_error: false }
}

/// Shapes a full Sight JSON payload into strict `Triage` (`< 400 B`) or `Compact` (`< 1.2 KB`).
pub fn compact_json_for_mode(
    tool: &str,
    full: &Json,
    saved_path: Option<&Path>,
    mode: SightResponseMode,
) -> Json {
    let passed = infer_passed(full);
    let space = infer_space(tool, full);
    let margins = extract_margins(tool, full);
    let hotspots = extract_lean_hotspots(full, mode.hotspot_cap());
    let img_path = saved_path
        .map(|p| p.display().to_string())
        .or_else(|| full.get("image_path").and_then(Json::as_str).map(str::to_owned))
        .or_else(|| full.get("image").and_then(|i| i.get("path")).and_then(Json::as_str).map(str::to_owned));

    if mode == SightResponseMode::Triage {
        let mut out = Json::obj([
            ("verdict", Json::from(if passed { "pass" } else { "fail" })),
            ("passed", Json::Bool(passed)),
        ]);
        if let Some(m) = full.get("mode").or_else(|| full.get("preset")).and_then(Json::as_str) {
            out.set("mode", Json::from(m));
        }
        if let Some(wm) = worst_margin(&margins, full) {
            out.set("worst_margin", wm);
        }
        if let Some(h) = hotspots.into_iter().next() {
            out.set("hotspot", h);
        }
        if let Some(ma) = full.get("missing_audits").and_then(Json::as_u64).filter(|&n| n > 0) {
            out.set("missing_audits", Json::from(ma));
        }
        if let Some(ref p) = img_path {
            out.set("image_path", Json::from(p.as_str()));
        }
        enforce_budget(&mut out, TRIAGE_MAX_BYTES);
        return out;
    }

    let mut out = Json::obj([
        ("verdict", Json::from(if passed { "pass" } else { "fail" })),
        ("passed", Json::Bool(passed)),
        ("space", Json::from(space.as_str())),
    ]);
    if let Some(e) = full.get("entity").or_else(|| full.get("stream")).or_else(|| full.get("name")).and_then(Json::as_str) {
        out.set("target", Json::from(e));
    }
    if let Some(m) = full.get("mode").or_else(|| full.get("preset")).and_then(Json::as_str) {
        out.set("mode", Json::from(m));
    }
    if let Some(aid) = full.get("audit_id").and_then(Json::as_str) {
        out.set("audit_id", Json::from(aid));
    }
    if let Some(seq) = full.get("seq").or_else(|| full.get("current_seq")).and_then(Json::as_u64) {
        out.set("seq", Json::from(seq));
    }
    if !margins.is_empty() {
        out.set("margins", Json::Obj(margins));
    }
    if !hotspots.is_empty() {
        out.set("hotspots", Json::Arr(hotspots));
    }
    if let Some(cm) = full.get("changed_metrics").filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
        out.set("changed_metrics", cm.clone());
    }
    if let Some(ma) = full.get("missing_audits").and_then(Json::as_u64).filter(|&n| n > 0) {
        out.set("missing_audits", Json::from(ma));
    }
    if let Some(ref p) = img_path {
        out.set("image_path", Json::from(p.as_str()));
    }
    let cap = if tool == "sight_stream_diff" && full.get("metric_diff").is_none() {
        DIFF_METRICS_MAX_BYTES
    } else {
        COMPACT_MAX_BYTES
    };
    enforce_budget(&mut out, cap);
    out
}

fn infer_passed(j: &Json) -> bool {
    let (mut saw_top, mut top_ok) = (false, true);
    for b in ["passed", "ready_to_approve", "lit_shelf_passed"]
        .into_iter()
        .filter_map(|k| j.get(k).and_then(Json::as_bool))
        .chain(j.get("geo_continuity").and_then(|o| o.get("passed")).and_then(Json::as_bool))
    {
        saw_top = true;
        top_ok &= b;
    }
    if saw_top { return top_ok; }
    for sub in ["audit", "seam_cone", "contour", "lod_diff", "taper", "spec_check", "contact_graph", "dihedral_fairness", "hand_proportions", "zebra", "geo_continuity", "lit_shelf"] {
        if let Some(b) = j.get(sub).and_then(|o| o.get("passed")).and_then(Json::as_bool) { return b; }
    }
    j.get("penetrating").and_then(Json::as_bool).is_none_or(|pen| !pen)
}

fn infer_space(tool: &str, j: &Json) -> MeasureSpace {
    if let Some(s) = j.get("space").and_then(Json::as_str).and_then(MeasureSpace::parse) {
        return s;
    }
    match tool {
        "sight_seam_cone" | "sight_contour" | "sight_lod_diff" => MeasureSpace::Posed,
        "sight_measure" => match j.get("mode").and_then(Json::as_str) {
            Some("contact_graph") | None => MeasureSpace::World,
            _ => MeasureSpace::Posed,
        },
        _ => MeasureSpace::World,
    }
}

fn copy_fields(src: &Json, map: &[(&str, &str)], out: &mut Vec<(String, Json)>) {
    for &(k, alias) in map {
        if let Some(n) = src.get(k).and_then(Json::as_f64).filter(|v| v.is_finite()) {
            out.push((alias.to_owned(), Json::from((n * 1e4).round() / 1e4)));
        }
    }
}

fn extract_margins(tool: &str, j: &Json) -> Vec<(String, Json)> {
    let mut m = Vec::new();
    let sub_table: &[(&str, &[(&str, &str)])] = match tool {
        "sight_aov" => &[("audit", &[("foreground_px", "fg_px"), ("clay_lit_silhouette_iou", "iou"), ("orm_rough_mean", "rough_mean"), ("flipped_normal_pct", "flipped_pct"), ("albedo_energy_clipped_pct", "alb_clip_pct")])],
        "sight_zebra_aov" => &[("zebra", &[("evaluated_px", "eval_px"), ("max_kink_deg", "max_kink_deg"), ("p99_kink_deg", "p99_kink_deg"), ("kink_area_pct", "kink_area_pct")])],
        "sight_lighting_sweep" => &[("", &[("lit_shelf_max_contrast", "shelf_contrast")]), ("cross_light_consistency", &[("grazing_to_front_ridge_ratio", "grazing_ratio"), ("overhead_to_front_shelf_ratio", "overhead_ratio"), ("min_contrast", "min_contrast")])],
        "sight_seam_cone" => &[("seam_cone", &[("worst_leak_px", "leak_px"), ("max_border_depth_step_mm", "depth_step_mm"), ("normal_flip_count", "normal_flips"), ("max_rim_gap_mm", "rim_gap_mm"), ("max_rim_pen_mm", "rim_pen_mm")])],
        "sight_contour" => &[("contour", &[("evaluated_px", "eval_px"), ("halo_px", "halo_px"), ("max_kink_deg", "max_kink_deg"), ("crease_count", "creases")])],
        "sight_measure" => &[
            ("", &[("min_distance_mm", "min_dist_mm"), ("max_penetration_mm", "max_pen_mm"), ("intersecting_tri_pairs", "isect_tris"), ("terrain_clearance_mm", "terrain_mm"), ("part_count", "parts"), ("pair_count", "pairs")]),
            ("taper", &[("proximal_width_mm", "prox_mm"), ("distal_width_mm", "dist_mm"), ("taper_ratio", "ratio"), ("monotonicity_violations", "mono_viol")]),
            ("spec_check", &[("pass_count", "pass"), ("fail_count", "fail")]),
            ("dihedral_fairness", &[("p95_dihedral_deg", "p95_dih_deg"), ("sharp_edge_ratio", "sharp_ratio")]),
            ("hair_card_planks", &[("card_count", "cards"), ("max_card_width_mm", "card_w_mm"), ("max_scalp_float_mm", "float_mm")]),
            ("hand_proportions", &[("palm_thick_to_width", "palm_ratio"), ("middle_to_palm_ratio", "mid_ratio"), ("min_web_gap_mm", "web_gap_mm")]),
        ],
        "sight_stream_diff" => &[
            ("", &[("vlm_tiles", "vlm_tiles")]),
            ("visual_diff", &[("changed_px_ratio", "changed_px"), ("mean_abs_diff", "mean_diff"), ("max_abs_diff", "max_diff")]),
            ("seed_divergence", &[("mean_pair_normal_angle_deg", "seed_nrm_deg")]),
        ],
        _ => &[
            ("", &[("auto_pins_added", "pins_added"), ("stale_seq_count", "stale_seq")]),
            ("metrics", &[("evaluated_px", "eval_px"), ("max_ridge_jump", "max_ridge"), ("p99_ridge_jump", "p99_ridge"), ("max_kink_deg", "max_kink_deg"), ("max_corner_deg", "max_corner_deg"), ("sharp_vertex_count", "sharp_verts"), ("boundary_samples", "samples"), ("target_px", "target_px"), ("commissure_spike_px", "spike_px"), ("gingiva_px", "gingiva_px")]),
        ],
    };
    if tool == "sight_lod_diff" {
        if let Some(lvls) = j.get("lod_diff").and_then(|l| l.get("levels")).and_then(Json::as_array) {
            m.push(("levels".into(), Json::from(lvls.len())));
            if let Some(last) = lvls.last() {
                copy_fields(last, &[("rms_surface_delta_mm", "rms_mm"), ("rms_normal_drift_deg", "nrm_drift_deg"), ("silhouette_iou", "sil_iou")], &mut m);
            }
        }
    }
    if tool == "sight_stream_diff" {
        if let Some(l) = j.get("layout").and_then(Json::as_str) { m.push(("layout".into(), Json::from(l))); }
    } else if let Some(st) = j.get("overall_status").and_then(Json::as_str) {
        m.push(("status".into(), Json::from(st)));
    }
    for &(sub, fields) in sub_table {
        if let Some(src) = if sub.is_empty() { Some(j) } else { j.get(sub) } {
            copy_fields(src, fields, &mut m);
        }
    }
    m
}

fn worst_margin(margins: &[(String, Json)], full: &Json) -> Option<Json> {
    if let Some(f) = first_failure_text(full) {
        return Some(Json::from(clip_str(&f, 96)));
    }
    margins.first().map(|(k, v)| Json::obj([("metric", Json::from(k.as_str())), ("val", v.clone())]))
}

fn first_failure_text(j: &Json) -> Option<String> {
    for src in [Some(j), j.get("audit"), j.get("zebra"), j.get("seam_cone"), j.get("contour"), j.get("lod_diff"), j.get("taper"), j.get("spec_check"), j.get("contact_graph"), j.get("geo_continuity"), j.get("dihedral_fairness"), j.get("hand_proportions")] {
        if let Some(s) = src.and_then(|o| o.get("failures")).and_then(Json::as_array).and_then(|a| a.first()).and_then(Json::as_str) {
            return Some(s.to_owned());
        }
    }
    if let Some(s) = j.get("lit_shelf_failures").and_then(Json::as_array).and_then(|a| a.first()).and_then(Json::as_str) {
        return Some(s.to_owned());
    }
    for light in ["front_key", "grazing_rim", "overhead_noon"] {
        if let Some(s) = j.get(light).and_then(|l| l.get("lit_shelf")).and_then(|o| o.get("failures")).and_then(Json::as_array).and_then(|a| a.first()).and_then(Json::as_str) {
            return Some(format!("{light}: {s}"));
        }
    }
    if j.get("lit_shelf_passed").and_then(Json::as_bool) == Some(false) { return Some("lit_shelf_passed=false".into()); }
    if j.get("geo_continuity").and_then(|o| o.get("passed")).and_then(Json::as_bool) == Some(false) { return Some("geo_continuity.passed=false".into()); }
    None
}

fn extract_lean_hotspots(full: &Json, limit: usize) -> Vec<Json> {
    let mut out = Vec::new();
    let sources = [
        full.get("hotspots"), full.get("seam_cone").and_then(|x| x.get("hotspots")),
        full.get("zebra").and_then(|x| x.get("hotspots")), full.get("dihedral_fairness").and_then(|x| x.get("hotspots")),
        full.get("hair_card_planks").and_then(|x| x.get("hotspots")), full.get("geo_continuity").and_then(|x| x.get("hotspots")),
        full.get("metrics").and_then(|x| x.get("hotspots")), full.get("contact_graph").and_then(|x| x.get("pins")), full.get("pins"),
    ];
    for src in sources.into_iter().flatten() {
        let Some(arr) = src.as_array() else { continue };
        for item in arr {
            if out.len() >= limit { return out; }
            out.push(slim_hotspot(item));
        }
    }
    if out.len() < limit {
        let spec_res = full.get("spec_check").and_then(|s| s.get("results")).or_else(|| full.get("sheet_name").and_then(|_| full.get("results")));
        if let Some(res) = spec_res.and_then(Json::as_array) {
            for r in res.iter().filter(|r| r.get("passed").and_then(Json::as_bool) == Some(false)) {
                if out.len() >= limit { break; }
                let raw_delta = r.get("error").filter(|v| v.as_f64().is_some_and(|x| x != 0.0))
                    .or_else(|| r.get("actual").filter(|v| v.as_f64().is_some_and(|x| x != 0.0)))
                    .or_else(|| r.get("error")).or_else(|| r.get("actual")).or_else(|| r.get("measured"))
                    .cloned().unwrap_or_else(|| Json::from(0.0));
                let unit = r.get("unit").and_then(Json::as_str).unwrap_or_else(|| match r.get("target_desc").and_then(Json::as_str) {
                    Some(td) if td.ends_with("deg") => "deg", Some(td) if !td.is_empty() && !td.ends_with("mm") => "ratio", _ => "mm",
                });
                let mut h = Json::obj([("gate", Json::from(r.get("id").and_then(Json::as_str).unwrap_or("spec_rule"))), ("delta", round_val(raw_delta)), ("unit", Json::from(unit))]);
                if let Some(pos) = r.get("anchor_a") { h.set("pos", round_val(pos.clone())); }
                out.push(h);
            }
        }
    }
    if out.len() < limit {
        if let Some(views) = full.get("multi_angle_silhouette").and_then(|s| s.get("views")).and_then(Json::as_array) {
            for v in views.iter().filter(|v| v.get("passed").and_then(Json::as_bool) == Some(false)) {
                if out.len() >= limit { break; }
                let mut h = Json::obj([
                    ("gate", Json::from("silhouette_corner")),
                    ("delta", round_val(v.get("max_corner_deg").cloned().unwrap_or(Json::from(0.0)))),
                    ("unit", Json::from("deg")),
                ]);
                if let Some(lbl) = v.get("label").and_then(Json::as_str) { h.set("view", Json::from(clip_str(lbl, 16))); }
                out.push(h);
            }
        }
    }
    if out.len() < limit {
        for light in ["front_key", "grazing_rim", "overhead_noon"] {
            if let Some(arr) = full.get(light).and_then(|l| l.get("lit_shelf")).and_then(|s| s.get("hotspots")).and_then(Json::as_array) {
                for item in arr {
                    if out.len() >= limit { break; }
                    out.push(slim_hotspot(item));
                }
            }
        }
    }
    if out.is_empty() {
        if let Some(f) = first_failure_text(full) {
            out.push(Json::obj([("gate", Json::from(clip_str(&f, 72)))]));
        }
    }
    out
}

fn slim_hotspot(item: &Json) -> Json {
    let inferred_gate = if item.get("dihedral_deg").is_some() { "dihedral_sharp" }
        else if item.get("width_mm").is_some() || item.get("scalp_float_mm").is_some() { "hair_card_plank" }
        else if item.get("geo_shelf_contrast").is_some() { "lit_shelf" }
        else if item.get("kink_deg").is_some() { "zebra_kink" }
        else if item.get("ridge_jump").is_some() { "ridge_jump" } else { "defect" };
    let gate = item.get("gate").or_else(|| item.get("defect_class")).or_else(|| item.get("kind")).and_then(Json::as_str).unwrap_or(inferred_gate);
    let mut h = vec![("gate".into(), Json::from(clip_str(gate, 36)))];
    let (delta_v, inferred_unit) = if let Some(d) = item.get("delta").or_else(|| item.get("severity")).and_then(Json::as_f64) { (Some(d), None) }
        else if let Some(d) = item.get("dihedral_deg").or_else(|| item.get("kink_deg")).or_else(|| item.get("angle_deg")).and_then(Json::as_f64) { (Some(d), Some("deg")) }
        else if let Some(d) = item.get("width_mm").or_else(|| item.get("scalp_float_mm")).and_then(Json::as_f64) { (Some(d), Some("mm")) }
        else if let Some(d) = item.get("geo_shelf_contrast").or_else(|| item.get("ridge_jump")).and_then(Json::as_f64) { (Some(d), None) }
        else { (None, None) };
    if let Some(d) = delta_v { h.push(("delta".into(), Json::from((d * 1e3).round() / 1e3))); }
    if let Some(u) = item.get("unit").and_then(Json::as_str).or(inferred_unit) { h.push(("unit".into(), Json::from(u))); }
    if let Some(p) = item.get("pos").or_else(|| item.get("world_pos")).or_else(|| item.get("world_pos_m")).or_else(|| item.get("midpoint")).or_else(|| item.get("centroid")) {
        h.push(("pos".into(), round_val(p.clone())));
    }
    if let Some(px) = item.get("px").or_else(|| item.get("pixel")) { h.push(("px".into(), px.clone())); }
    if let Some(v) = item.get("view").and_then(Json::as_str) { h.push(("view".into(), Json::from(clip_str(v, 16)))); }
    if let Some(p) = item.get("part").or_else(|| item.get("part_a")).or_else(|| item.get("submesh_group")).or_else(|| item.get("submesh")).or_else(|| item.get("material")).and_then(Json::as_str).filter(|s| !s.is_empty()) {
        h.push(("part".into(), Json::from(clip_str(p, 24))));
    }
    if let Some(cid) = item.get("card_index").and_then(Json::as_u64) { h.push(("card".into(), Json::from(cid))); }
    if let Some(flt) = item.get("scalp_float_mm").and_then(Json::as_f64).filter(|_| item.get("width_mm").is_some()) {
        h.push(("float_mm".into(), Json::from((flt * 1e2).round() / 1e2)));
    }
    if let Some(lt) = item.get("loop_tag").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        h.push(("loop_tag".into(), Json::from(clip_str(lt, 24))));
    }
    if let Some(vs) = item.get("verts").and_then(Json::as_array) {
        h.push(("verts".into(), Json::Arr(vs.iter().take(3).cloned().collect())));
    }
    Json::Obj(h)
}

fn round_val(v: Json) -> Json {
    match v { Json::Num(n) if n.is_finite() => Json::from((n * 1e4).round() / 1e4), Json::Arr(a) => Json::Arr(a.into_iter().map(round_val).collect()), o => o }
}

fn clip_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_owned() } else { format!("{}..", s.chars().take(max_chars.saturating_sub(2)).collect::<String>()) }
}

/// Hard-guarantees `obj.to_string().len() <= max_bytes` by trimming secondary fields deterministically.
pub fn enforce_budget(obj: &mut Json, max_bytes: usize) {
    if obj.to_string().len() <= max_bytes { return; }
    for key in ["changed_metrics", "hotspots"] {
        while obj.to_string().len() > max_bytes {
            let shrunk = if let Json::Obj(pairs) = obj {
                pairs.iter_mut().find(|(k, _)| k == key).is_some_and(|(_, v)| if let Json::Arr(a) = v { a.pop().is_some() } else { false })
            } else { false };
            if !shrunk { break; }
        }
    }
    while obj.to_string().len() > max_bytes {
        let shrunk = if let Json::Obj(pairs) = obj {
            pairs.iter_mut().find(|(k, _)| k == "margins").is_some_and(|(_, v)| if let Json::Obj(m) = v { m.pop().is_some() } else { false })
        } else { false };
        if !shrunk { break; }
    }
    for drop_key in ["changed_metrics", "hotspots", "hotspot", "audit_id", "worst_margin", "margins", "target", "mode", "seq", "space", "image_path"] {
        if obj.to_string().len() <= max_bytes { break; }
        if let Json::Obj(pairs) = obj { pairs.retain(|(k, _)| k != drop_key); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_response_mode_and_include_image_defaults() {
        assert_eq!(SightOutputOpts::default().resolve(false), ResolvedSightOutput { mode: SightResponseMode::Compact, include_image: false });
        assert_eq!(SightOutputOpts::default().resolve(true), ResolvedSightOutput { mode: SightResponseMode::Full, include_image: true });
        assert_eq!(SightOutputOpts { response_mode: Some(SightResponseMode::Triage), include_image: None }.resolve(true), ResolvedSightOutput { mode: SightResponseMode::Triage, include_image: false });
        assert_eq!(SightOutputOpts { response_mode: Some(SightResponseMode::Compact), include_image: Some(true) }.resolve(false), ResolvedSightOutput { mode: SightResponseMode::Compact, include_image: true });
        assert_eq!(SightOutputOpts { response_mode: Some(SightResponseMode::Full), include_image: Some(false) }.resolve(false), ResolvedSightOutput { mode: SightResponseMode::Full, include_image: false });
    }

    #[test]
    fn enforces_triage_and_compact_byte_budgets_and_omits_inline_images() {
        let spots: Vec<Json> = (0..16).map(|i| Json::obj([
            ("gate", Json::from(format!("seam_band_depth_step_violation_{i}"))), ("delta", Json::from(2.53 + i as f64)),
            ("unit", Json::from("mm")), ("pos", Json::arr([Json::from(0.123456), Json::from(1.654321), Json::from(0.087654)])),
            ("px", Json::arr([Json::from(120 + i), Json::from(88)])), ("view", Json::from("Y-15_P0")),
            ("part", Json::from("skin_warrior_head")), ("verts", Json::arr([Json::from(100), Json::from(101), Json::from(102), Json::from(103)])),
        ])).collect();
        let full = Json::obj([
            ("entity", Json::from("/ancient_spearman_portrait")), ("passed", Json::Bool(false)),
            ("seam_cone", Json::obj([("passed", Json::Bool(false)), ("worst_leak_px", Json::from(7)), ("max_border_depth_step_mm", Json::from(2.53)), ("hotspots", Json::Arr(spots)), ("failures", Json::arr([Json::from("cone_leak: 7px")]))])),
        ]);
        let (png, path) = (Some(vec![137u8, 80, 78, 71, 13, 10, 26, 10]), Path::new("captures/seam_001.png"));

        let triage = shape_sight_output("sight_seam_cone", full.clone(), png.clone(), Some(path), SightOutputOpts { response_mode: Some(SightResponseMode::Triage), include_image: None }.resolve(false));
        assert_eq!(triage.content.len(), 1);
        let Content::Text(t_txt) = &triage.content[0] else { panic!("expected text") };
        assert!(t_txt.len() < 400, "triage exceeded 400 B: {} B", t_txt.len());

        let compact = shape_sight_output("sight_seam_cone", full.clone(), png.clone(), Some(path), SightOutputOpts::default().resolve(false));
        assert_eq!(compact.content.len(), 1);
        let Content::Text(c_txt) = &compact.content[0] else { panic!("expected text") };
        assert!(c_txt.len() < 1200, "compact exceeded 1.2 KB: {} B", c_txt.len());
        let cj = Json::parse(c_txt).unwrap();
        assert_eq!(cj.get("image_path").and_then(Json::as_str), Some("captures/seam_001.png"));
        assert!(cj.get("hotspots").and_then(Json::as_array).is_some_and(|a| a.len() <= 3));

        let full_out = shape_sight_output("sight_seam_cone", full, png, Some(path), SightOutputOpts { response_mode: Some(SightResponseMode::Full), include_image: None }.resolve(false));
        assert_eq!(full_out.content.len(), 2);
        assert!(matches!(full_out.content[0], Content::Image { .. }));
    }

    #[test]
    fn merge_opts_flattens_and_rejects_malformed() {
        let j = |s: &str| Json::parse(s).unwrap();
        let m = merge_opts(&j(r#"{"mode":"mesh_fairness","target_a":"/hero","opts":{"loop_filter":"face.ear","audit_silhouette":true}}"#)).unwrap();
        assert_eq!(m.get("loop_filter").and_then(Json::as_str), Some("face.ear"));
        assert_eq!(m.get("audit_silhouette").and_then(Json::as_bool), Some(true));
        assert!(merge_opts(&j(r#"{"opts":123}"#)).is_err());
        assert!(merge_opts(&j(r#"{"opts":{"opts":{}}}"#)).is_err());
    }

    #[test]
    fn mesh_fairness_compact_hotspots_include_delta_coords_and_lighting_sweep_honors_lit_shelf() {
        let j = |s: &str| Json::parse(s).unwrap();
        let mf = j(r#"{"entity":"/hero","mode":"mesh_fairness","passed":false,"dihedral_fairness":{"passed":false,"p95_dihedral_deg":38.5,"sharp_edge_ratio":0.09,"hotspots":[{"submesh_group":"skin_warrior","material":"skin_warrior","midpoint":[0.08123,1.66214,-0.01432],"dihedral_deg":58.42,"vertex_normal_diff_deg":6.12}]},"hair_card_planks":{"passed":false,"card_count":12,"max_card_width_mm":14.2,"max_scalp_float_mm":7.8,"hotspots":[{"card_index":4,"submesh":"__pilus_cards_hair","centroid":[0.012,1.789,-0.041],"width_mm":14.2,"cross_section_curve_deg":120.5,"scalp_float_mm":7.8}]},"multi_angle_silhouette":{"passed":false,"views":[{"label":"front_3q","max_corner_deg":57.17,"passed":false}]}}"#);
        let out = shape_sight_output("sight_measure", mf, None, None, SightOutputOpts::default().resolve(false));
        let Content::Text(txt) = &out.content[0] else { panic!("expected text") };
        let parsed = j(txt);
        let spots = parsed.get("hotspots").and_then(Json::as_array).expect("hotspots");
        assert_eq!(spots.len(), 3, "expected 3 rich hotspots: {parsed}");
        assert_eq!(spots[0].get("gate").and_then(Json::as_str), Some("dihedral_sharp"));
        assert_eq!(spots[0].get("delta").and_then(Json::as_f64), Some(58.42));
        assert_eq!(spots[0].get("unit").and_then(Json::as_str), Some("deg"));
        assert!(spots[0].get("pos").and_then(Json::as_array).is_some_and(|p| p.len() == 3));
        assert_eq!(spots[0].get("part").and_then(Json::as_str), Some("skin_warrior"));
        assert_eq!(spots[1].get("gate").and_then(Json::as_str), Some("hair_card_plank"));
        assert_eq!(spots[1].get("delta").and_then(Json::as_f64), Some(14.2));
        assert_eq!(spots[1].get("card").and_then(Json::as_u64), Some(4));
        assert_eq!(spots[2].get("gate").and_then(Json::as_str), Some("silhouette_corner"));
        assert_eq!(spots[2].get("view").and_then(Json::as_str), Some("front_3q"));

        let sweep_bad = j(r#"{"preset":"lighting_sweep","passed":true,"lit_shelf_passed":false,"lit_shelf_max_contrast":0.6003,"lit_shelf_failures":["front_key: shelf_jump"]}"#);
        let sw_j = compact_json_for_mode("sight_lighting_sweep", &sweep_bad, None, SightResponseMode::Triage);
        assert_eq!(sw_j.get("passed").and_then(Json::as_bool), Some(false), "lit_shelf_passed=false must force passed=false: {sw_j}");
        assert_eq!(sw_j.get("worst_margin").and_then(Json::as_str), Some("front_key: shelf_jump"));

        let geo_bad = j(r#"{"preset":"lighting_sweep","passed":true,"lit_shelf_passed":true,"geo_continuity":{"passed":false,"failures":["geo_normal_step"]}}"#);
        let geo_j = compact_json_for_mode("sight_lighting_sweep", &geo_bad, None, SightResponseMode::Triage);
        assert_eq!(geo_j.get("passed").and_then(Json::as_bool), Some(false));
        assert_eq!(geo_j.get("worst_margin").and_then(Json::as_str), Some("geo_normal_step"));

        let sc_bad = j(r#"{"mode":"spec_check","passed":false,"spec_check":{"passed":false,"results":[{"id":"ear_h","actual":74.2,"error":7.2,"target_desc":"62.0+/-5.0mm","passed":false,"anchor_a":[0.08,1.65,0.01]}]}}"#);
        let sc_j = compact_json_for_mode("sight_measure", &sc_bad, None, SightResponseMode::Compact);
        let sc_spots = sc_j.get("hotspots").and_then(Json::as_array).expect("spec hotspots");
        assert_eq!(sc_spots[0].get("gate").and_then(Json::as_str), Some("ear_h"));
        assert_eq!(sc_spots[0].get("delta").and_then(Json::as_f64), Some(7.2), "spec_check delta must read error/actual, never 0.0: {sc_j}");
    }
}
