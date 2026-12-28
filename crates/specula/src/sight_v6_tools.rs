//! Bounded argument parsers and MCP schema fragments for Sight v6 tool modes (`S6-3..S6-8`).
//!
//! Keeps `sight_lab_tools.rs` lean by owning the `sight_measure` v6 modes (`contact_graph`,
//! `spec_check`), `sight_temporal`, `sight_stream` v6 actions (`diff`, `bundle`, `consensus`,
//! `share_with`), and the `sight_aov` `"lighting_sweep"` preset list.
//! Pure parsing/validation: zero GPU, zero disk, zero unsafe, zero prints, zero role strings.

use specula_core::Json;
use specula_protocol::ToolDef;
use specula_sight::{ExpectedContactRule, ForbiddenPenRule, SpecSheetV1, MAX_SPEC_RULES};

use crate::sight_diff_engine::{DIFF_CHANNELS, MAX_DIFF_RULES, MAX_EXTRA_STREAMS};
use crate::sight_lab_tools::{
    j_enum, j_int, j_num, schema_obj, stream_name_arg, view_props, MeasureMode, MeasureSpec,
    StreamCall, VIEW_KEYS,
};
use crate::sight_stream::{
    validate_share_with, MAX_EVIDENCE_REF_LEN, MAX_SHARE_WITH, MAX_STREAM_NAME_LEN,
};
use crate::tools::{bool_arg, check_keys, int_arg, key_value, num_in, parse_frame, string_arg, vec3_arg, FrameSpec};
use crate::world::EntityKey;

/// Maximum entities accepted by `sight_measure mode="contact_graph"`.
pub const MAX_CONTACT_TARGETS: usize = 16;
const MAX_CONTACT_RULES: usize = 64;
const MAX_IGNORE_PAIRS: usize = 64;
const MAX_NAME_CHARS: usize = 128;
const MAX_TEMPORAL_DIM: u32 = 512;
const DEFAULT_TEMPORAL_DIM: u32 = 256;

/// Allowed `sight_aov` `preset` values (including Sight v6 `"lighting_sweep"` and v7 `"zebra_curvature"`).
pub const AOV_PRESETS: &[&str] = &["human_portrait", "lighting_sweep", "zebra_curvature"];

/// Parsed bounded request for `sight_measure mode="contact_graph"` (`S6-4`).
#[derive(Clone, Debug)]
pub struct ContactGraphSpec {
    pub targets: Vec<EntityKey>, pub split_parts: bool, pub proximity_band_mm: f32,
    pub contact_threshold_mm: f32, pub ground_y: Option<f32>, pub ground_normal: [f32; 3],
    pub expected_contacts: Vec<ExpectedContactRule>, pub forbidden_penetrations: Vec<ForbiddenPenRule>,
    pub ignore_pairs: Vec<(String, String)>, pub lod: usize, pub time_s: Option<f32>,
}

/// Parsed bounded request for `sight_measure mode="spec_check"` (`S6-5`).
#[derive(Clone, Debug)]
pub struct SpecCheckSpec {
    pub target_a: EntityKey, pub sheet: SpecSheetV1, pub tile_size: u32,
    pub lod: usize, pub time_s: Option<f32>,
}

/// Temporal audit mode for `sight_temporal` (`S6-7`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporalMode { Orbit, Motion, LodSweep }

impl TemporalMode {
    pub fn as_str(self) -> &'static str {
        match self { Self::Orbit => "orbit", Self::Motion => "motion", Self::LodSweep => "lod_sweep" }
    }
}

/// Parsed bounded request for `sight_temporal` (`S6-7`).
pub struct TemporalSpec {
    pub mode: TemporalMode, pub frame: FrameSpec, pub frames: u32,
    pub orbit_deg: f32, pub duration_s: f32, pub target: Option<EntityKey>,
}

/// Dispatches Sight v6 `sight_measure` modes when `"mode"` is present in `args`.
pub(crate) fn parse_measure_v6(args: &Json) -> Option<Result<MeasureSpec, String>> {
    let mode_s = match args.get("mode").filter(|v| !v.is_null())?.as_str() {
        Some(s) => s,
        None => return Some(Err("'mode' must be \"contact_graph\", \"spec_check\", \"mesh_fairness\", or \"hand_proportions\"".into())),
    };
    Some(match mode_s {
        "contact_graph" => parse_contact_graph(args).map(|cg| MeasureSpec { target_a: cg.targets[0].clone(), lod: cg.lod, time_s: cg.time_s, mode: MeasureMode::ContactGraph(Box::new(cg)) }),
        "spec_check" => parse_spec_check(args).map(|sc| MeasureSpec { target_a: sc.target_a.clone(), lod: sc.lod, time_s: sc.time_s, mode: MeasureMode::SpecCheck(Box::new(sc)) }),
        other => Err(format!("'mode' must be \"contact_graph\", \"spec_check\", \"mesh_fairness\", or \"hand_proportions\", not '{}'", crate::bounds::echo(other))),
    })
}

/// Parses and bounds `sight_measure mode="contact_graph"` arguments.
pub(crate) fn parse_contact_graph(args: &Json) -> Result<ContactGraphSpec, String> {
    check_keys(args, "sight_measure contact_graph", &[&[
        "mode", "target_a", "targets", "split_parts", "proximity_band_mm", "contact_threshold_mm",
        "ground_y", "ground_normal", "expected_contacts", "forbidden_penetrations", "ignore_pairs", "lod", "time_s",
    ]])?;
    let mut targets = Vec::new();
    if let Some(ta) = args.get("target_a").filter(|v| !v.is_null()) { targets.push(key_value(ta, "target_a")?); }
    if let Some(tv) = args.get("targets").filter(|v| !v.is_null()) {
        let Some(arr) = tv.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_CONTACT_TARGETS) else {
            return Err(format!("'targets' must hold 1..={MAX_CONTACT_TARGETS} entity keys"));
        };
        for item in arr { let k = key_value(item, "targets")?; if !targets.contains(&k) { targets.push(k); } }
    }
    if targets.is_empty() || targets.len() > MAX_CONTACT_TARGETS {
        return Err(format!("contact_graph requires 1..={MAX_CONTACT_TARGETS} entities via 'targets' or 'target_a'"));
    }
    let ground_normal = match vec3_arg(args, "ground_normal")? {
        Some(v) => {
            let l2 = v.x * v.x + v.y * v.y + v.z * v.z;
            if !l2.is_finite() || l2 <= 1e-10 { return Err("'ground_normal' must be a non-zero finite vector".into()); }
            [v.x, v.y, v.z]
        }
        None => [0.0, 1.0, 0.0],
    };
    Ok(ContactGraphSpec {
        targets, split_parts: bool_arg(args, "split_parts")?.unwrap_or(true),
        proximity_band_mm: num_in(args, "proximity_band_mm", 1.0..=200.0)?.unwrap_or(12.0),
        contact_threshold_mm: num_in(args, "contact_threshold_mm", 0.1..=50.0)?.unwrap_or(1.5),
        ground_y: num_in(args, "ground_y", -1.0e5..=1.0e5)?, ground_normal,
        expected_contacts: parse_expected_contacts(args)?, forbidden_penetrations: parse_forbidden_pens(args)?,
        ignore_pairs: parse_ignore_pairs(args)?, lod: int_arg(args, "lod", 0, 3)?.unwrap_or(0) as usize,
        time_s: num_in(args, "time_s", 0.0..=1.0e6)?,
    })
}

/// Parses and bounds `sight_measure mode="spec_check"` arguments.
pub(crate) fn parse_spec_check(args: &Json) -> Result<SpecCheckSpec, String> {
    check_keys(args, "sight_measure spec_check", &[&["mode", "target_a", "sheet", "tile_size", "lod", "time_s"]])?;
    let ta = args.get("target_a").filter(|v| !v.is_null()).ok_or("'target_a' is required for spec_check")?;
    let sheet_v = args.get("sheet").filter(|v| v.as_object().is_some()).ok_or("'sheet' object (SpecSheetV1) is required for spec_check")?;
    let sheet = SpecSheetV1::from_json(sheet_v)?;
    if sheet.rules.len() > MAX_SPEC_RULES { return Err(format!("'sheet.rules' exceeds MAX_SPEC_RULES ({MAX_SPEC_RULES})")); }
    Ok(SpecCheckSpec {
        target_a: key_value(ta, "target_a")?, sheet,
        tile_size: int_arg(args, "tile_size", 128, 768)?.unwrap_or(384) as u32,
        lod: int_arg(args, "lod", 0, 3)?.unwrap_or(0) as usize, time_s: num_in(args, "time_s", 0.0..=1.0e6)?,
    })
}

/// Parses optional `share_with` list on `sight_stream action="open"` (`S6-8`).
pub(crate) fn parse_share_with(args: &Json) -> Result<Option<Vec<String>>, String> {
    let Some(v) = args.get("share_with").filter(|v| !v.is_null()) else { return Ok(None) };
    let Some(arr) = v.as_array() else { return Err("'share_with' must be an array of agent names".into()) };
    if arr.len() > MAX_SHARE_WITH { return Err(format!("'share_with' accepts at most {MAX_SHARE_WITH} agent names")); }
    let mut raw = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else { return Err("'share_with' entries must be strings".into()) };
        raw.push(s.to_owned());
    }
    validate_share_with(&raw).map(Some)
}

/// Dispatches Sight v6 `sight_stream` actions (`diff`, `bundle`, `consensus`).
pub(crate) fn parse_stream_v6(action: &str, args: &Json) -> Option<Result<StreamCall, String>> {
    Some(match action {
        "diff" => crate::sight_diff_engine::parse_stream_diff(args).map(|d| StreamCall::Diff(Box::new(d))),
        "bundle" => check_keys(args, "sight_stream bundle", &[&["action", "name"]])
            .and_then(|()| Ok(StreamCall::Bundle { name: stream_name_arg(args)? })),
        "consensus" => check_keys(args, "sight_stream consensus", &[&["action", "name", "quorum"]])
            .and_then(|()| Ok(StreamCall::Consensus { name: stream_name_arg(args)?, quorum: int_arg(args, "quorum", 1, 8)?.unwrap_or(2) as u32 })),
        _ => return None,
    })
}

/// Parses and bounds `sight_temporal` arguments (`S6-7`).
pub(crate) fn parse_temporal(args: &Json) -> Result<TemporalSpec, String> {
    check_keys(args, "sight_temporal", &[VIEW_KEYS, &["mode", "frames", "orbit_deg", "duration_s", "target_entity"]])?;
    let mode = match string_arg(args, "mode")? {
        Some("orbit") => TemporalMode::Orbit, Some("motion") => TemporalMode::Motion, Some("lod_sweep") => TemporalMode::LodSweep,
        Some(other) => return Err(format!("'mode' must be orbit, motion, or lod_sweep, not '{}'", crate::bounds::echo(other))),
        None => return Err("'mode' is required: orbit, motion, or lod_sweep".into()),
    };
    let mut target = match args.get("target_entity").filter(|v| !v.is_null()) {
        Some(v) => Some(key_value(v, "target_entity")?), None => None,
    };
    let target_is_entity = target.is_none() && args.get("target").is_some_and(|v| !v.is_null() && v.as_array().is_none());
    if target_is_entity { target = Some(key_value(args.get("target").expect("checked"), "target")?); }
    let mut filtered = match args {
        Json::Obj(pairs) => Json::Obj(pairs.iter().filter(|(k, _)| VIEW_KEYS.contains(&k.as_str()) && !(target_is_entity && k == "target")).cloned().collect()),
        other => other.clone(),
    };
    if filtered.as_object().is_some() {
        if filtered.get("width").is_none_or(Json::is_null) { filtered.set("width", Json::from(DEFAULT_TEMPORAL_DIM)); }
        if filtered.get("height").is_none_or(Json::is_null) { filtered.set("height", Json::from(DEFAULT_TEMPORAL_DIM)); }
    }
    let frame = parse_frame(&filtered)?;
    if frame.width > MAX_TEMPORAL_DIM || frame.height > MAX_TEMPORAL_DIM {
        return Err(format!("sight_temporal caps width and height to 64..={MAX_TEMPORAL_DIM}"));
    }
    Ok(TemporalSpec {
        mode, frame, frames: int_arg(args, "frames", 2, 16)?.unwrap_or(4) as u32,
        orbit_deg: num_in(args, "orbit_deg", -90.0..=90.0)?.unwrap_or(24.0),
        duration_s: num_in(args, "duration_s", 0.05..=10.0)?.unwrap_or(0.5), target,
    })
}

/// MCP [`ToolDef`] for `sight_temporal`.
pub(crate) fn sight_temporal_tool_def() -> ToolDef {
    let mut props = view_props(u64::from(MAX_TEMPORAL_DIM), u64::from(DEFAULT_TEMPORAL_DIM), u64::from(DEFAULT_TEMPORAL_DIM));
    props.extend([
        ("mode", j_enum(&["orbit", "motion", "lod_sweep"], "Temporal audit mode: orbit, motion, or lod_sweep")),
        ("frames", j_int(2, 16, "Number of frames to capture (2..16, default 4; lod_sweep caps at visible LODs up to 4)")),
        ("orbit_deg", j_num(-90.0, 90.0, "Total horizontal azimuth arc in degrees around base camera for mode=orbit (-90..90, default 24)")),
        ("duration_s", j_num(0.05, 10.0, "Deterministic time span in seconds for mode=motion (0.05..10, default 0.5)")),
        ("target_entity", Json::obj([("description", Json::from("Optional entity key (path, id, or unique name) for posed 3D vertex continuity in mode=motion"))])),
    ]);
    ToolDef {
        name: "sight_temporal".into(),
        description: "Multi-frame live-Vulkan temporal stability auditor: orbit reprojection & fireflies, deterministic motion continuity, and residency-gated LOD sweep.".into(),
        input_schema: schema_obj(props, &["mode"]),
    }
}

/// Additional MCP schema properties merged into `sight_stream`'s `ToolDef`.
pub(crate) fn stream_v6_props() -> Vec<(&'static str, Json)> {
    let s = |max: usize, d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    vec![
        ("share_with", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_SHARE_WITH)), ("items", s(64, "agent name")), ("description", Json::from("Up to 8 collaborator agent names granted non-destructive stream access within matching world_scopes"))])),
        ("evidence_ref", s(MAX_EVIDENCE_REF_LEN, "Verified audit id (audit:<stream>:<seq>:<preset>:<idx>) or engine record id (record:<epoch>:<id> / capture:<epoch>:<id>)")),
        ("stream_a", s(MAX_STREAM_NAME_LEN, "Before/baseline stream name for action=diff (alias: name)")),
        ("stream_b", s(MAX_STREAM_NAME_LEN, "After/candidate stream name for action=diff (alias: other)")),
        ("other", s(MAX_STREAM_NAME_LEN, "Alias for stream_b in action=diff")),
        ("channel", j_enum(DIFF_CHANNELS, "Visual diff channel for action=diff (default pbr)")),
        ("rules", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_DIFF_RULES)), ("description", Json::from("Polarity-aware metric diff rules [{path, polarity, tolerance?, min?, max?}]"))])),
        ("expect_divergent", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Enable multi-seed divergence audit over geo_normals in action=diff"))])),
        ("extra_streams", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_EXTRA_STREAMS)), ("items", s(MAX_STREAM_NAME_LEN, "stream name")), ("description", Json::from("Up to 6 additional streams for multi-seed divergence in action=diff"))])),
        ("min_normal_angle_deg", j_num(0.0, 180.0, "Minimum mean pairwise geo_normals angle in degrees for expect_divergent (default 10)")),
        ("min_silhouette_divergence", j_num(0.0, 1.0, "Minimum pairwise 1 - IoU divergence for expect_divergent (default 0.03)")),
        ("gain", j_num(1.0, 32.0, "Amplification factor for visual delta heatmap in action=diff (1..32, default 4)")),
        ("quorum", j_int(1, 8, "Distinct-author quorum for agent-reported pins in action=consensus (1..8, default 2)")),
    ]
}

fn parse_expected_contacts(args: &Json) -> Result<Vec<ExpectedContactRule>, String> {
    let Some(v) = args.get("expected_contacts").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let Some(arr) = v.as_array().filter(|a| a.len() <= MAX_CONTACT_RULES) else { return Err(format!("'expected_contacts' must be an array of <= {MAX_CONTACT_RULES} rules")); };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        check_keys(item, "expected_contacts[]", &[&["part_a", "part_b", "min_contact_pct", "max_gap_mm", "max_pen_mm", "max_support_tilt_deg"]])?;
        out.push(ExpectedContactRule {
            part_a: req_name(item, "part_a")?, part_b: req_name(item, "part_b")?,
            min_contact_pct: num_in(item, "min_contact_pct", 0.0..=100.0)?.unwrap_or(50.0),
            max_gap_mm: num_in(item, "max_gap_mm", 0.0..=1000.0)?.unwrap_or(2.0),
            max_pen_mm: num_in(item, "max_pen_mm", 0.0..=1000.0)?.unwrap_or(1.0),
            max_support_tilt_deg: num_in(item, "max_support_tilt_deg", 0.0..=90.0)?,
        });
    }
    Ok(out)
}

fn parse_forbidden_pens(args: &Json) -> Result<Vec<ForbiddenPenRule>, String> {
    let Some(v) = args.get("forbidden_penetrations").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let Some(arr) = v.as_array().filter(|a| a.len() <= MAX_CONTACT_RULES) else { return Err(format!("'forbidden_penetrations' must be an array of <= {MAX_CONTACT_RULES} rules")); };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        check_keys(item, "forbidden_penetrations[]", &[&["part_a", "part_b", "max_pen_mm", "min_clearance_mm"]])?;
        out.push(ForbiddenPenRule {
            part_a: req_name(item, "part_a")?, part_b: req_name(item, "part_b")?,
            max_pen_mm: num_in(item, "max_pen_mm", 0.0..=1000.0)?.unwrap_or(0.5),
            min_clearance_mm: num_in(item, "min_clearance_mm", 0.0..=1000.0)?.unwrap_or(0.0),
        });
    }
    Ok(out)
}

fn parse_ignore_pairs(args: &Json) -> Result<Vec<(String, String)>, String> {
    let Some(v) = args.get("ignore_pairs").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let Some(arr) = v.as_array().filter(|a| a.len() <= MAX_IGNORE_PAIRS) else { return Err(format!("'ignore_pairs' must be an array of <= {MAX_IGNORE_PAIRS} [part_a, part_b] pairs")); };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(pair) = item.as_array().filter(|a| a.len() == 2) else { return Err("'ignore_pairs' entries must be [part_a, part_b]".into()); };
        let (Some(a), Some(b)) = (pair[0].as_str(), pair[1].as_str()) else { return Err("'ignore_pairs' entries must be non-empty strings".into()); };
        if a.is_empty() || b.is_empty() || a.chars().count() > MAX_NAME_CHARS || b.chars().count() > MAX_NAME_CHARS {
            return Err(format!("'ignore_pairs' names must be 1..={MAX_NAME_CHARS} chars"));
        }
        out.push((a.to_owned(), b.to_owned()));
    }
    Ok(out)
}

fn req_name(obj: &Json, key: &str) -> Result<String, String> {
    match string_arg(obj, key)? {
        Some(s) if !s.is_empty() && s.chars().count() <= MAX_NAME_CHARS => Ok(s.to_owned()),
        _ => Err(format!("'{key}' must be a non-empty string (<= {MAX_NAME_CHARS} chars)")),
    }
}

/// Additional schema properties merged into `sight_measure`'s MCP `ToolDef`.
pub(crate) fn measure_v6_props() -> Vec<(&'static str, Json)> {
    vec![
        ("mode", j_enum(&["contact_graph", "spec_check", "mesh_fairness", "hand_proportions"], "Sight v6/v7 measurement mode: contact_graph, spec_check, mesh_fairness, or hand_proportions")),
        ("targets", Json::obj([("type", Json::from("array")), ("minItems", Json::from(1)), ("maxItems", Json::from(MAX_CONTACT_TARGETS)), ("description", Json::from("1..=16 entity keys (path, id, or name) for mode=contact_graph"))])),
        ("split_parts", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Split multi-material model entities into intra-entity sub-parts (default true)"))])),
        ("proximity_band_mm", j_num(1.0, 200.0, "Local proximity band in mm for contact_graph (1..200, default 12)")),
        ("contact_threshold_mm", j_num(0.1, 50.0, "Contact distance threshold in mm for contact_graph (0.1..50, default 1.5)")),
        ("ground_y", j_num(-1.0e5, 1.0e5, "Optional analytic support plane height Y in metres (__ground__)")),
        ("ground_normal", Json::obj([("type", Json::from("array")), ("minItems", Json::from(3)), ("maxItems", Json::from(3)), ("items", Json::obj([("type", Json::from("number"))])), ("description", Json::from("Support plane unit normal [x, y, z] (default [0, 1, 0])"))])),
        ("expected_contacts", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_CONTACT_RULES)), ("description", Json::from("Expected contact rules [{part_a, part_b, min_contact_pct, max_gap_mm, max_pen_mm, max_support_tilt_deg}]"))])),
        ("forbidden_penetrations", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_CONTACT_RULES)), ("description", Json::from("Forbidden penetration rules [{part_a, part_b, max_pen_mm, min_clearance_mm}]"))])),
        ("ignore_pairs", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_IGNORE_PAIRS)), ("description", Json::from("Pairs [[part_a, part_b], ...] excluded from contact_graph"))])),
        ("sheet", Json::obj([("type", Json::from("object")), ("description", Json::from("SpecSheetV1 object ({name, rules: [...] <= 32 rules}) for mode=spec_check"))])),
        ("tile_size", j_int(128, 768, "Per-view orthographic blueprint tile size in pixels for mode=spec_check (128..768, default 384)")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight_lab_tools::{parse, SightLabCall};

    fn j(s: &str) -> Json { Json::parse(s).unwrap() }

    #[test]
    fn parses_contact_graph_and_enforces_bounds() {
        let ok = parse("sight_measure", &j(r#"{"mode":"contact_graph","targets":["/hero","/floor"],"ground_y":0.0,"expected_contacts":[{"part_a":"bone:foot_l","part_b":"__ground__","min_contact_pct":45,"max_gap_mm":1.5,"max_pen_mm":0.5,"max_support_tilt_deg":2.5}],"forbidden_penetrations":[{"part_a":"/hero","part_b":"/floor","max_pen_mm":0.5}],"ignore_pairs":[["a","b"]]}"#)).unwrap().unwrap();
        let SightLabCall::Measure(m) = ok else { panic!("expected measure") };
        let MeasureMode::ContactGraph(cg) = m.mode else { panic!("expected contact_graph") };
        assert_eq!((cg.targets.len(), cg.expected_contacts.len(), cg.forbidden_penetrations.len(), cg.ignore_pairs.len()), (2, 1, 1, 1));
        assert!(cg.split_parts && parse("sight_measure", &j(r#"{"mode":"contact_graph","target_a":"/hero"}"#)).unwrap().is_ok());
        assert!(parse("sight_measure", &j(r#"{"mode":"contact_graph"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"contact_graph","target_a":"/hero","proximity_band_mm":500}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"contact_graph","target_a":"/hero","ground_normal":[0,0,0]}"#)).unwrap().is_err());
    }

    #[test]
    fn parses_spec_check_and_temporal_and_v6_presets() {
        let ok = parse("sight_measure", &j(r#"{"mode":"spec_check","target_a":"/hero","tile_size":256,"sheet":{"name":"head","rules":[{"id":"R1","kind":"axis_span_mm","target":"part:body","axis":"y","target_mm":1750,"tol_mm":50}]}}"#)).unwrap().unwrap();
        let SightLabCall::Measure(m) = ok else { panic!("expected measure") };
        let MeasureMode::SpecCheck(sc) = m.mode else { panic!("expected spec_check") };
        assert_eq!((sc.tile_size, sc.sheet.rules.len()), (256, 1));
        assert!(parse("sight_measure", &j(r#"{"mode":"spec_check","target_a":"/hero"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"mode":"bogus","target_a":"/hero"}"#)).unwrap().is_err());
        assert!(parse("sight_aov", &j(r#"{"preset":"lighting_sweep","width":256,"height":256}"#)).unwrap().is_ok());
        for p in ["translucent_fringe", "loop_buckling", "silhouette_smoothness", "stripe_audit"] {
            assert!(parse("sight_stream", &j(&format!(r#"{{"action":"auto_audit","name":"s1","preset":"{p}","auto_pin":true}}"#))).unwrap().is_ok());
        }
        let orb = parse_temporal(&j(r#"{"mode":"orbit","eye":[0,1.5,3],"target":[0,1.5,0],"frames":6,"orbit_deg":30}"#)).unwrap();
        assert_eq!((orb.mode, orb.frames, orb.frame.width, orb.target.is_none()), (TemporalMode::Orbit, 6, 256, true));
        assert!(parse_temporal(&j(r#"{"mode":"motion","camera":"c1","target":"/hero","duration_s":1.2}"#)).unwrap().target.is_some());
        assert!(parse_temporal(&j(r#"{"mode":"motion","eye":[0,1,2],"target":[0,1,0],"target_entity":"/hero"}"#)).unwrap().target.is_some());
        assert!(parse_temporal(&j(r#"{"mode":"lod_sweep","width":128,"height":128}"#)).is_ok());
        assert!(parse_temporal(&j(r#"{"mode":"orbit","frames":1}"#)).is_err() && parse_temporal(&j(r#"{"mode":"orbit","width":1024}"#)).is_err());
        assert!(parse_temporal(&j(r#"{"mode":"orbit","orbit_deg":120}"#)).is_err() && parse_temporal(&j(r#"{"mode":"motion","duration_s":0.01}"#)).is_err());
    }
}
