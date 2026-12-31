//! Schemas, bounded argument parsing, and [`SightLabCall`] dispatch types for the 9 Sight deep-
//! inspection tools (`sight_probe`, `sight_aov`, `sight_clarify`, `sight_seam_cone`,
//! `sight_contour`, `sight_measure`, `sight_lod_diff`, `sight_stream`, `sight_temporal`).
//!
//! Sight Next Phase S1 schema slimming: every tool exposes `<= 11` top-level JSON schema
//! properties by nesting mode/action-specific options under `"opts": { ... }`, while parsers
//! transparently accept legacy flat top-level keys as fallback aliases.

use specula_core::Json;
use specula_protocol::ToolDef;
use specula_sight::{ContourMode, SeamExpectation};

use crate::sight_aov::AOV_CHANNELS;
use crate::sight_clarify::MAX_CLARIFY_ROI;
use crate::sight_compact::{
    merge_opts, parse_camera_focus, parse_output_opts, CameraFocusSpec, SightOutputOpts,
};
use crate::sight_stream::{VerdictDecision, MAX_EVIDENCE_REF_LEN, MAX_STREAM_NAME_LEN};
use crate::tools::{
    bool_arg, check_keys, entity_key, int_arg, key_value, num_in, parse_frame, string_arg,
    vec3_arg, FrameSpec,
};
use crate::world::EntityKey;

const MAX_PROBE_PIXELS: usize = 16;
pub(crate) const MAX_PROBE_ROI_AREA: u64 = 64 * 64;
const MAX_MULTIPASS_DIM: u32 = 1024;
const DEFAULT_MULTIPASS_DIM: u32 = 512;
const MAX_NOTE_CHARS: usize = 512;
const MAX_HANDLE_CHARS: usize = 128;
const MAX_CLASS_CHARS: usize = 64;
const MAX_REPORTED_BYTES: usize = 4096;
pub(crate) const VIEW_KEYS: &[&str] = &[
    "width", "height", "eye", "target", "fov_y_deg", "ortho", "view_2d", "camera", "camera_of",
    "time_s", "include_ui", "lod",
];
const OUTPUT_KEYS: &[&str] = &["response_mode", "include_image"];
const DEFAULT_AOV_CHANNELS: &[&str] = &["pbr", "geo_clay", "clay", "geo_normals", "normals", "albedo", "orm"];
const DEFAULT_STREAM_OPEN_CHANNELS: &[&str] = &["pbr", "geo_clay", "geo_normals", "albedo", "albedo_no_alpha", "orm"];
const SYNC_CHANNELS: &[&str] = &["pbr", "aov", "heatmap", "ascii", "nodes", "numbers"];
const HEATMAP_SOURCES: &[&str] = &["depth", "diff", "ids"];
/// Full set of `sight_stream action="auto_audit"` presets accepted by the parser (including legacy
/// aliases `silhouette_smoothness` and `stripe_audit`).
pub const AUTO_AUDIT_PRESETS: &[&str] = &[
    "general", "back_trap", "viseme_oo", "chin_beard", "hairline", "crown_shingle", "eye_macro",
    "wrist_grip", "translucent_fringe", "loop_buckling", "silhouette_smoothness", "stripe_audit",
    "zebra_curvature", "lit_shelf", "silhouette_v7", "viseme_oo_v7", "commissure_spikes",
    "gingiva_chromaticity", "corneal_catchlight", "hairline_veil",
];
/// Primary non-deprecated `auto_audit` presets advertised in the slim MCP schema.
const PRIMARY_AUDIT_PRESETS: &[&str] = &[
    "general", "back_trap", "viseme_oo", "chin_beard", "hairline", "crown_shingle", "eye_macro",
    "wrist_grip", "translucent_fringe", "loop_buckling", "zebra_curvature", "lit_shelf",
    "silhouette_v7", "viseme_oo_v7", "commissure_spikes", "gingiva_chromaticity",
    "corneal_catchlight", "hairline_veil",
];
const MAX_CHAIN_BONES: usize = 32;
const MAX_AXIS_SEGMENTS: usize = 64;

/// Parsed engine command for all 9 Sight tools.
pub enum SightLabCall {
    Probe(ProbeSpec),
    Aov(AovSpec),
    Clarify(ClarifySpec),
    SeamCone(SeamConeSpec),
    Contour(ContourSpec),
    Measure(MeasureSpec),
    LodDiff(LodDiffSpec),
    Stream(StreamCall, SightOutputOpts),
    Temporal(crate::sight_v6_tools::TemporalSpec),
}

pub struct ProbeSpec {
    pub frame: FrameSpec,
    pub pixels: Vec<[u32; 2]>,
    pub roi: Option<[u32; 4]>,
    pub include_aov: bool,
    pub camera_focus: Option<CameraFocusSpec>,
}
pub struct AovSpec {
    pub frame: FrameSpec,
    pub channels: Vec<String>,
    pub preset: Option<String>,
    pub roi: Option<[u32; 4]>,
    pub exempt_crease_loops: Vec<String>,
    pub camera_focus: Option<CameraFocusSpec>,
    pub output: SightOutputOpts,
}
pub struct ClarifySpec {
    pub frame: FrameSpec,
    pub roi: Option<[u32; 4]>,
    pub cone_deg: f32,
    pub camera_focus: Option<CameraFocusSpec>,
}
pub struct SeamConeSpec {
    pub key: EntityKey,
    pub expectation: SeamExpectation,
    pub tile_size: u32,
    pub min_px_per_mm: f32,
    pub zone_box: Option<([f32; 3], [f32; 3])>,
    pub seam_normal: Option<[f32; 3]>,
    pub seam_tangent: Option<[f32; 3]>,
    pub time_s: Option<f32>,
    pub output: SightOutputOpts,
}
pub struct ContourSpec {
    pub key: EntityKey,
    pub mode: ContourMode,
    pub size: u32,
    pub time_s: Option<f32>,
    pub output: SightOutputOpts,
}
pub enum MeasureTargetB { Terrain, Entity(EntityKey) }
pub enum MeasureMode {
    BetweenTargets { target_b: MeasureTargetB },
    ChainTaper { chain_bones: Vec<String>, slices: usize, r_bound_m: f32 },
    AxisTaper { axis_segments: Vec<[f32; 3]>, slices: usize, r_bound_m: f32 },
    ContactGraph(Box<crate::sight_v6_tools::ContactGraphSpec>),
    SpecCheck(Box<crate::sight_v6_tools::SpecCheckSpec>),
    MeshFairness(Box<crate::sight_v7_tools::MeshFairnessSpec>),
    HandProportions(Box<crate::sight_v7_tools::HandProportionsSpec>),
    ModelFit(Box<crate::sight_fit_engine::ModelFitSpec>),
}
pub struct MeasureSpec {
    pub target_a: EntityKey,
    pub mode: MeasureMode,
    pub lod: usize,
    pub time_s: Option<f32>,
    pub output: SightOutputOpts,
}
pub struct LodDiffSpec {
    pub key: EntityKey,
    pub size: u32,
    pub output: SightOutputOpts,
}

pub enum StreamCall {
    Open {
        name: String,
        frame: Box<FrameSpec>,
        channels: Vec<String>,
        refresh: bool,
        share_with: Option<Vec<String>>,
        camera_focus: Option<CameraFocusSpec>,
    },
    Sync { name: String, channels: Vec<String>, hires: bool, heatmap_source: String },
    Pin { name: String, pixel_uv: [f32; 2], world_pos: Option<[f32; 3]>, provenance_handle: String, defect_class: String, note: String },
    Verdict { name: String, pin_id: u64, decision: VerdictDecision, agent_reported: Json, note: String, evidence_ref: Option<String> },
    AutoAudit { name: String, preset: String, roi: Option<[u32; 4]>, forbidden_angle_band_deg: Option<[f32; 2]>, auto_pin: bool, exempt_crease_loops: Vec<String>, require_coherent_cluster: bool },
    Diff(Box<crate::sight_diff_engine::StreamDiffSpec>),
    Bundle { name: String },
    Consensus { name: String, quorum: u32 },
    List,
    Close { name: String },
}

/// Parses any Sight tool call; returns `None` when `name` is not in the `sight_lab` family.
pub fn parse(name: &str, args: &Json) -> Option<Result<SightLabCall, String>> {
    Some(match name {
        "sight_probe" => parse_probe(args).map(SightLabCall::Probe),
        "sight_aov" => parse_aov(args).map(SightLabCall::Aov),
        "sight_clarify" => parse_clarify(args).map(SightLabCall::Clarify),
        "sight_seam_cone" => parse_seam_cone(args).map(SightLabCall::SeamCone),
        "sight_contour" => parse_contour(args).map(SightLabCall::Contour),
        "sight_measure" => parse_measure(args).map(SightLabCall::Measure),
        "sight_lod_diff" => parse_lod_diff(args).map(SightLabCall::LodDiff),
        "sight_stream" => parse_stream(args).map(|(c, o)| SightLabCall::Stream(c, o)),
        "sight_temporal" => crate::sight_v6_tools::parse_temporal(args).map(SightLabCall::Temporal),
        _ => return None,
    })
}

fn parse_view_frame(args: &Json) -> Result<FrameSpec, String> {
    let filtered = match args {
        Json::Obj(pairs) => Json::Obj(pairs.iter().filter(|(k, _)| VIEW_KEYS.contains(&k.as_str())).cloned().collect()),
        other => other.clone(),
    };
    parse_frame(&filtered)
}

fn parse_multipass_frame(args: &Json, tool: &str) -> Result<FrameSpec, String> {
    let mut filtered = match args {
        Json::Obj(pairs) => Json::Obj(pairs.iter().filter(|(k, _)| VIEW_KEYS.contains(&k.as_str())).cloned().collect()),
        other => other.clone(),
    };
    if filtered.as_object().is_some() {
        if filtered.get("width").is_none_or(Json::is_null) { filtered.set("width", Json::from(DEFAULT_MULTIPASS_DIM)); }
        if filtered.get("height").is_none_or(Json::is_null) { filtered.set("height", Json::from(DEFAULT_MULTIPASS_DIM)); }
    }
    let frame = parse_frame(&filtered)?;
    if frame.width > MAX_MULTIPASS_DIM || frame.height > MAX_MULTIPASS_DIM {
        return Err(format!("{tool} caps width and height to 64..={MAX_MULTIPASS_DIM} for multi-pass capture"));
    }
    Ok(frame)
}

fn bounded_str(args: &Json, key: &str, max_chars: usize, required: bool) -> Result<Option<String>, String> {
    match string_arg(args, key)? {
        Some(s) if s.chars().count() <= max_chars && (!required || !s.is_empty()) => Ok(Some(s.to_owned())),
        Some(_) => Err(format!("'{key}' must be 1..={max_chars} characters")),
        None if required => Err(format!("'{key}' is required")),
        None => Ok(None),
    }
}

pub(crate) fn stream_name_arg(args: &Json) -> Result<String, String> {
    let n = bounded_str(args, "name", MAX_STREAM_NAME_LEN, true)?.expect("required");
    if !n.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) {
        return Err(format!("'name' must be 1..={MAX_STREAM_NAME_LEN} chars of A-Z a-z 0-9 _ - ."));
    }
    Ok(n)
}

fn parse_roi(args: &Json, max_side: u32, max_area: u64) -> Result<Option<[u32; 4]>, String> {
    let Some(v) = args.get("roi").filter(|v| !v.is_null()) else { return Ok(None) };
    let Some(arr) = v.as_array().filter(|a| a.len() == 4) else { return Err("'roi' must be [x, y, w, h]".into()) };
    let vals: Option<Vec<u64>> = arr.iter().map(Json::as_u64).collect();
    match vals.as_deref() {
        Some(&[x, y, w, h]) if x <= 2047 && y <= 2047 && w >= 1 && h >= 1 && w <= u64::from(max_side) && h <= u64::from(max_side) && w.saturating_mul(h) <= max_area => {
            Ok(Some([x as u32, y as u32, w as u32, h as u32]))
        }
        _ => Err(format!("'roi' must be [x, y, w, h] with 1..={max_side} sides and w*h <= {max_area}")),
    }
}

fn parse_channel_list(args: &Json, allowed: &[&str], defaults: &[&str], max_len: usize) -> Result<Vec<String>, String> {
    let Some(v) = args.get("channels").filter(|v| !v.is_null()) else {
        return Ok(defaults.iter().map(|s| (*s).to_owned()).collect());
    };
    let Some(arr) = v.as_array().filter(|a| !a.is_empty() && a.len() <= max_len) else {
        return Err(format!("'channels' must hold 1..={max_len} channel names"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else { return Err("'channels' entries must be strings".into()) };
        if !allowed.contains(&s) {
            return Err(format!("'channels': unknown channel '{}' (expected one of: {})", crate::bounds::echo(s), allowed.join(", ")));
        }
        if !out.iter().any(|x: &String| x == s) { out.push(s.to_owned()); }
    }
    Ok(out)
}

fn parse_probe(args: &Json) -> Result<ProbeSpec, String> {
    let args = merge_opts(args)?;
    check_keys(&args, "sight_probe", &[VIEW_KEYS, &["pixels", "roi", "include_aov", "camera_focus"]])?;
    let frame = parse_view_frame(&args)?;
    let pixels = match args.get("pixels").filter(|v| !v.is_null()) {
        None => Vec::new(),
        Some(v) => {
            let Some(arr) = v.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_PROBE_PIXELS) else {
                return Err(format!("'pixels' must hold 1..={MAX_PROBE_PIXELS} [x, y] pairs"));
            };
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let pair = item.as_array().filter(|a| a.len() == 2).and_then(|a| Some((a[0].as_u64()?, a[1].as_u64()?)));
                match pair {
                    Some((x, y)) if x < u64::from(frame.width) && y < u64::from(frame.height) => out.push([x as u32, y as u32]),
                    _ => return Err(format!("'pixels' entries must be [x, y] inside {}x{}", frame.width, frame.height)),
                }
            }
            out
        }
    };
    let roi = parse_roi(&args, 2048, MAX_PROBE_ROI_AREA)?;
    if pixels.is_empty() && roi.is_none() { return Err("sight_probe needs 'pixels' ([[x, y], ...]) or 'roi' ([x, y, w, h])".into()); }
    if !pixels.is_empty() && roi.is_some() { return Err("sight_probe: give 'pixels' or 'roi', not both".into()); }
    if let Some([x, y, w, h]) = roi {
        if x.saturating_add(w) > frame.width || y.saturating_add(h) > frame.height {
            return Err(format!("'roi' exceeds frame bounds {}x{}", frame.width, frame.height));
        }
    }
    let include_aov = bool_arg(&args, "include_aov")?.unwrap_or(false);
    if include_aov && (frame.width > MAX_MULTIPASS_DIM || frame.height > MAX_MULTIPASS_DIM) {
        return Err(format!("sight_probe with include_aov=true caps width and height to 64..={MAX_MULTIPASS_DIM}"));
    }
    Ok(ProbeSpec { frame, pixels, roi, include_aov, camera_focus: parse_camera_focus(&args)? })
}

fn parse_aov(args: &Json) -> Result<AovSpec, String> {
    let args = merge_opts(args)?;
    check_keys(&args, "sight_aov", &[VIEW_KEYS, OUTPUT_KEYS, &["channels", "preset", "roi", "exempt_crease_loops", "camera_focus"]])?;
    let frame = parse_multipass_frame(&args, "sight_aov")?;
    let channels = parse_channel_list(&args, &AOV_CHANNELS, DEFAULT_AOV_CHANNELS, AOV_CHANNELS.len())?;
    let preset = match string_arg(&args, "preset")? {
        None => None,
        Some(p) if crate::sight_v6_tools::AOV_PRESETS.contains(&p) => Some(p.to_owned()),
        Some(other) => return Err(format!("'preset' must be one of: {} (got '{}')", crate::sight_v6_tools::AOV_PRESETS.join(", "), crate::bounds::echo(other))),
    };
    let roi = parse_roi(&args, MAX_MULTIPASS_DIM, u64::from(MAX_MULTIPASS_DIM) * u64::from(MAX_MULTIPASS_DIM))?;
    if let Some([x, y, w, h]) = roi {
        if x.saturating_add(w) > frame.width || y.saturating_add(h) > frame.height {
            return Err(format!("'roi' exceeds frame bounds {}x{}", frame.width, frame.height));
        }
    }
    Ok(AovSpec {
        frame,
        channels,
        preset,
        roi,
        exempt_crease_loops: crate::sight_v7_tools::parse_string_list(&args, "exempt_crease_loops")?.unwrap_or_default(),
        camera_focus: parse_camera_focus(&args)?,
        output: parse_output_opts(&args)?,
    })
}

fn parse_clarify(args: &Json) -> Result<ClarifySpec, String> {
    let args = merge_opts(args)?;
    check_keys(&args, "sight_clarify", &[VIEW_KEYS, &["roi", "cone_deg", "camera_focus"]])?;
    let frame = parse_view_frame(&args)?;
    let roi = parse_roi(&args, MAX_CLARIFY_ROI, u64::from(MAX_CLARIFY_ROI) * u64::from(MAX_CLARIFY_ROI))?;
    if let Some([x, y, w, h]) = roi {
        if x.saturating_add(w) > frame.width || y.saturating_add(h) > frame.height {
            return Err(format!("'roi' exceeds frame bounds {}x{}", frame.width, frame.height));
        }
    }
    Ok(ClarifySpec {
        frame,
        roi,
        cone_deg: num_in(&args, "cone_deg", 1.0..=15.0)?.unwrap_or(8.0),
        camera_focus: parse_camera_focus(&args)?,
    })
}

fn parse_seam_cone(args: &Json) -> Result<SeamConeSpec, String> {
    let args = merge_opts(args)?;
    check_keys(
        &args,
        "sight_seam_cone",
        &[OUTPUT_KEYS, &["id", "path", "name", "expectation", "tile_size", "min_px_per_mm", "zone_box", "seam_normal", "seam_tangent", "time_s"]],
    )?;
    let key = entity_key(&args, "sight_seam_cone")?;
    let exp = args.get("expectation").filter(|v| v.as_object().is_some()).ok_or("'expectation' object is required")?;
    let kind = string_arg(exp, "kind")?.ok_or("'expectation.kind' is required: sealed_occluder, contact_band, or gap_band")?;
    let expectation = match kind {
        "sealed_occluder" => {
            check_keys(exp, "expectation", &[&["kind", "occluder_a", "occluder_b", "interior_target", "min_target_area_px"]])?;
            SeamExpectation::SealedOccluder {
                occluder_a: bounded_str(exp, "occluder_a", MAX_HANDLE_CHARS, true)?.expect("req"),
                occluder_b: bounded_str(exp, "occluder_b", MAX_HANDLE_CHARS, true)?.expect("req"),
                interior_target: bounded_str(exp, "interior_target", MAX_HANDLE_CHARS, true)?.expect("req"),
                min_target_area_px: int_arg(exp, "min_target_area_px", 0, 1_000_000)?.unwrap_or(0) as u32,
            }
        }
        "contact_band" => {
            check_keys(exp, "expectation", &[&["kind", "part_a", "part_b", "max_gap_mm", "max_pen_mm"]])?;
            SeamExpectation::ContactBand {
                part_a: bounded_str(exp, "part_a", MAX_HANDLE_CHARS, true)?.expect("req"),
                part_b: bounded_str(exp, "part_b", MAX_HANDLE_CHARS, true)?.expect("req"),
                max_gap_mm: num_in(exp, "max_gap_mm", 0.0..=1000.0)?.unwrap_or(2.0),
                max_pen_mm: num_in(exp, "max_pen_mm", 0.0..=1000.0)?.unwrap_or(1.0),
            }
        }
        "gap_band" => {
            check_keys(exp, "expectation", &[&["kind", "part_a", "part_b", "min_gap_mm", "max_gap_mm"]])?;
            let min_gap_mm = num_in(exp, "min_gap_mm", 0.0..=1000.0)?.unwrap_or(0.5);
            let max_gap_mm = num_in(exp, "max_gap_mm", 0.0..=1000.0)?.unwrap_or(5.0);
            if max_gap_mm < min_gap_mm { return Err("'max_gap_mm' must be >= 'min_gap_mm'".into()); }
            SeamExpectation::GapBand {
                part_a: bounded_str(exp, "part_a", MAX_HANDLE_CHARS, true)?.expect("req"),
                part_b: bounded_str(exp, "part_b", MAX_HANDLE_CHARS, true)?.expect("req"),
                min_gap_mm, max_gap_mm,
            }
        }
        other => return Err(format!("'expectation.kind' must be sealed_occluder, contact_band, or gap_band, not '{}'", crate::bounds::echo(other))),
    };
    let zone_box = match args.get("zone_box").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let nums: Option<Vec<f32>> = v.as_array().filter(|a| a.len() == 6)
                .and_then(|a| a.iter().map(|x| x.as_f64().filter(|n| n.is_finite() && n.abs() <= 1e6).map(|n| n as f32)).collect());
            match nums.as_deref() {
                Some(&[x0, y0, z0, x1, y1, z1]) if x0 <= x1 && y0 <= y1 && z0 <= z1 => Some(([x0, y0, z0], [x1, y1, z1])),
                _ => return Err("'zone_box' must be [min_x, min_y, min_z, max_x, max_y, max_z] with min <= max".into()),
            }
        }
    };
    Ok(SeamConeSpec {
        key,
        expectation,
        tile_size: int_arg(&args, "tile_size", 128, 512)?.unwrap_or(256) as u32,
        min_px_per_mm: num_in(&args, "min_px_per_mm", 0.5..=8.0)?.unwrap_or(2.0),
        zone_box,
        seam_normal: vec3_arg(&args, "seam_normal")?.map(|v| [v.x, v.y, v.z]),
        seam_tangent: vec3_arg(&args, "seam_tangent")?.map(|v| [v.x, v.y, v.z]),
        time_s: num_in(&args, "time_s", 0.0..=1.0e6)?,
        output: parse_output_opts(&args)?,
    })
}

fn parse_contour(args: &Json) -> Result<ContourSpec, String> {
    let args = merge_opts(args)?;
    check_keys(&args, "sight_contour", &[OUTPUT_KEYS, &["id", "path", "name", "mode", "crease_angle_deg", "size", "time_s"]])?;
    let key = entity_key(&args, "sight_contour")?;
    let crease = num_in(&args, "crease_angle_deg", 5.0..=85.0)?;
    let mode = match string_arg(&args, "mode")? {
        Some("organic") => ContourMode::Organic,
        Some("hard_surface") => ContourMode::HardSurface { crease_angle_deg: crease.unwrap_or(30.0) },
        Some(other) => return Err(format!("'mode' must be \"organic\" or \"hard_surface\", not '{}'", crate::bounds::echo(other))),
        None => return Err("'mode' is required: \"organic\" or \"hard_surface\"".into()),
    };
    Ok(ContourSpec {
        key,
        mode,
        size: int_arg(&args, "size", 128, 1024)?.unwrap_or(512) as u32,
        time_s: num_in(&args, "time_s", 0.0..=1.0e6)?,
        output: parse_output_opts(&args)?,
    })
}

fn parse_measure(args: &Json) -> Result<MeasureSpec, String> {
    let args = merge_opts(args)?;
    if args.get("mode").and_then(Json::as_str) == Some("model_fit") {
        return crate::sight_fit_engine::parse_model_fit(&args).map(|mf| MeasureSpec {
            target_a: mf.target_a.clone(), lod: 0, time_s: None, output: mf.output,
            mode: MeasureMode::ModelFit(Box::new(mf)),
        });
    }
    if let Some(res) = crate::sight_v7_tools::parse_measure_v7(&args) {
        return res;
    }
    if let Some(res) = crate::sight_v6_tools::parse_measure_v6(&args) {
        return res;
    }
    check_keys(
        &args,
        "sight_measure",
        &[OUTPUT_KEYS, &["mode", "target_a", "target_b", "chain_bones", "axis_segments", "slices", "r_bound_m", "lod", "time_s"]],
    )?;
    let ta = args.get("target_a").filter(|v| !v.is_null()).ok_or("'target_a' is required")?;
    let tb = args.get("target_b").filter(|v| !v.is_null());
    let cb = args.get("chain_bones").filter(|v| !v.is_null());
    let ax = args.get("axis_segments").filter(|v| !v.is_null());
    let mode_count = usize::from(tb.is_some()) + usize::from(cb.is_some()) + usize::from(ax.is_some());
    if mode_count != 1 {
        return Err("sight_measure requires exactly one of 'target_b', 'chain_bones', or 'axis_segments'".into());
    }
    let slices = int_arg(&args, "slices", 3, 64)?.unwrap_or(16) as usize;
    let r_bound_m = num_in(&args, "r_bound_m", 0.002..=2.0)?.unwrap_or(0.08);
    let mode = if let Some(tb) = tb {
        let target_b = if tb.as_str() == Some("terrain") { MeasureTargetB::Terrain } else { MeasureTargetB::Entity(key_value(tb, "target_b")?) };
        MeasureMode::BetweenTargets { target_b }
    } else if let Some(cb) = cb {
        let Some(arr) = cb.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_CHAIN_BONES) else {
            return Err(format!("'chain_bones' must hold 1..={MAX_CHAIN_BONES} bone names"));
        };
        let mut chain_bones = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(s) = item.as_str().filter(|s| !s.is_empty() && s.chars().count() <= MAX_HANDLE_CHARS) else {
                return Err(format!("'chain_bones' entries must be non-empty strings (<= {MAX_HANDLE_CHARS} chars)"));
            };
            chain_bones.push(s.to_owned());
        }
        MeasureMode::ChainTaper { chain_bones, slices, r_bound_m }
    } else {
        let ax = ax.expect("checked mode_count == 1");
        let Some(arr) = ax.as_array().filter(|a| a.len() >= 2 && a.len() <= MAX_AXIS_SEGMENTS) else {
            return Err(format!("'axis_segments' must hold 2..={MAX_AXIS_SEGMENTS} [x, y, z] points"));
        };
        let mut axis_segments = Vec::with_capacity(arr.len());
        for item in arr {
            let pts: Option<Vec<f32>> = item.as_array().filter(|p| p.len() == 3)
                .and_then(|p| p.iter().map(|n| n.as_f64().filter(|v| v.is_finite() && v.abs() <= 1e6).map(|v| v as f32)).collect());
            match pts.as_deref() {
                Some(&[x, y, z]) => axis_segments.push([x, y, z]),
                _ => return Err("'axis_segments' entries must be finite [x, y, z] metres".into()),
            }
        }
        MeasureMode::AxisTaper { axis_segments, slices, r_bound_m }
    };
    Ok(MeasureSpec {
        target_a: key_value(ta, "target_a")?,
        mode,
        lod: int_arg(&args, "lod", 0, 3)?.unwrap_or(0) as usize,
        time_s: num_in(&args, "time_s", 0.0..=1.0e6)?,
        output: parse_output_opts(&args)?,
    })
}

fn parse_lod_diff(args: &Json) -> Result<LodDiffSpec, String> {
    let args = merge_opts(args)?;
    check_keys(&args, "sight_lod_diff", &[OUTPUT_KEYS, &["id", "path", "name", "size"]])?;
    Ok(LodDiffSpec {
        key: entity_key(&args, "sight_lod_diff")?,
        size: int_arg(&args, "size", 128, 1024)?.unwrap_or(512) as u32,
        output: parse_output_opts(&args)?,
    })
}

fn parse_stream(args: &Json) -> Result<(StreamCall, SightOutputOpts), String> {
    let args = merge_opts(args)?;
    let output = parse_output_opts(&args)?;
    let action = string_arg(&args, "action")?.ok_or("'action' is required: open, sync, pin, verdict, auto_audit, diff, bundle, consensus, list, or close")?;
    if let Some(res) = crate::sight_v6_tools::parse_stream_v6(action, &args) {
        return res.map(|c| (c, output));
    }
    let call = match action {
        "open" => {
            check_keys(&args, "sight_stream open", &[&["action", "name", "channels", "refresh", "share_with", "camera_focus"], VIEW_KEYS, OUTPUT_KEYS])?;
            StreamCall::Open {
                name: stream_name_arg(&args)?,
                frame: Box::new(parse_multipass_frame(&args, "sight_stream open")?),
                channels: parse_channel_list(&args, &AOV_CHANNELS, DEFAULT_STREAM_OPEN_CHANNELS, AOV_CHANNELS.len())?,
                refresh: bool_arg(&args, "refresh")?.unwrap_or(false),
                share_with: crate::sight_v6_tools::parse_share_with(&args)?,
                camera_focus: parse_camera_focus(&args)?,
            }
        }
        "sync" => {
            check_keys(&args, "sight_stream sync", &[&["action", "name", "channels", "ascii_mode", "heatmap_source"], OUTPUT_KEYS])?;
            let hires = match string_arg(&args, "ascii_mode")? {
                None | Some("default") => false,
                Some("hires") => true,
                Some(other) => return Err(format!("'ascii_mode' must be \"default\" or \"hires\", not '{}'", crate::bounds::echo(other))),
            };
            let heatmap_source = match string_arg(&args, "heatmap_source")? {
                None => "depth".to_owned(),
                Some(s) if HEATMAP_SOURCES.contains(&s) => s.to_owned(),
                Some(other) => return Err(format!("'heatmap_source' must be depth, diff, or ids, not '{}'", crate::bounds::echo(other))),
            };
            StreamCall::Sync {
                name: stream_name_arg(&args)?,
                channels: parse_channel_list(&args, SYNC_CHANNELS, &["ascii", "numbers"], SYNC_CHANNELS.len())?,
                hires, heatmap_source,
            }
        }
        "pin" => {
            check_keys(&args, "sight_stream pin", &[&["action", "name", "pixel_uv", "world_pos", "provenance_handle", "defect_class", "note"], OUTPUT_KEYS])?;
            let uv_arr = args.get("pixel_uv").and_then(Json::as_array).filter(|a| a.len() == 2);
            let pixel_uv = match uv_arr.and_then(|a| Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])) {
                Some([u, v]) if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) => [u, v],
                _ => return Err("'pixel_uv' must be [u, v] in 0.0..=1.0".into()),
            };
            StreamCall::Pin {
                name: stream_name_arg(&args)?,
                pixel_uv,
                world_pos: vec3_arg(&args, "world_pos")?.map(|v| [v.x, v.y, v.z]),
                provenance_handle: bounded_str(&args, "provenance_handle", MAX_HANDLE_CHARS, false)?.unwrap_or_default(),
                defect_class: bounded_str(&args, "defect_class", MAX_CLASS_CHARS, false)?.unwrap_or_else(|| "unspecified".to_owned()),
                note: bounded_str(&args, "note", MAX_NOTE_CHARS, false)?.unwrap_or_default(),
            }
        }
        "verdict" => {
            check_keys(&args, "sight_stream verdict", &[&["action", "name", "pin_id", "decision", "agent_reported", "note", "evidence_ref"], OUTPUT_KEYS])?;
            let dec_s = string_arg(&args, "decision")?.ok_or("'decision' is required: corroborate, refute, false_positive, clarify, or resolved")?;
            let decision = VerdictDecision::parse(dec_s).ok_or_else(|| format!("'decision' must be corroborate, refute, false_positive, clarify, or resolved, not '{}'", crate::bounds::echo(dec_s)))?;
            let agent_reported = match args.get("agent_reported") {
                None | Some(Json::Null) => Json::Null,
                Some(v) if json_exceeds_bytes(v, MAX_REPORTED_BYTES) => return Err(format!("'agent_reported' must serialize to at most {MAX_REPORTED_BYTES} bytes")),
                Some(v) => v.clone(),
            };
            let evidence_ref = bounded_str(&args, "evidence_ref", MAX_EVIDENCE_REF_LEN, false)?.filter(|s| !s.is_empty());
            StreamCall::Verdict {
                name: stream_name_arg(&args)?,
                pin_id: int_arg(&args, "pin_id", 1, u64::MAX >> 11)?.ok_or("'pin_id' is required")?,
                decision, agent_reported,
                note: bounded_str(&args, "note", MAX_NOTE_CHARS, false)?.unwrap_or_default(),
                evidence_ref,
            }
        }
        "auto_audit" => {
            check_keys(&args, "sight_stream auto_audit", &[&["action", "name", "preset", "roi", "forbidden_angle_band_deg", "auto_pin", "exempt_crease_loops", "require_coherent_cluster"], OUTPUT_KEYS])?;
            let preset = match string_arg(&args, "preset")? {
                None => "general".to_owned(),
                Some(p) if AUTO_AUDIT_PRESETS.contains(&p) => p.to_owned(),
                Some(other) => return Err(format!("'preset' must be one of: {} (got '{}')", AUTO_AUDIT_PRESETS.join(", "), crate::bounds::echo(other))),
            };
            let roi = parse_roi(&args, MAX_MULTIPASS_DIM, u64::from(MAX_MULTIPASS_DIM) * u64::from(MAX_MULTIPASS_DIM))?;
            let forbidden_angle_band_deg = match args.get("forbidden_angle_band_deg").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => {
                    let pair = v.as_array().filter(|a| a.len() == 2)
                        .and_then(|a| Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]));
                    match pair {
                        Some([c, hw]) if c.is_finite() && hw.is_finite() && (-180.0..=180.0).contains(&c) && (1.0..=90.0).contains(&hw) => Some([c, hw]),
                        _ => return Err("'forbidden_angle_band_deg' must be [center_deg (-180..=180), half_width_deg (1..=90)]".into()),
                    }
                }
            };
            StreamCall::AutoAudit {
                name: stream_name_arg(&args)?,
                preset,
                roi,
                forbidden_angle_band_deg,
                auto_pin: bool_arg(&args, "auto_pin")?.unwrap_or(false),
                exempt_crease_loops: crate::sight_v7_tools::parse_string_list(&args, "exempt_crease_loops")?.unwrap_or_default(),
                require_coherent_cluster: bool_arg(&args, "require_coherent_cluster")?.unwrap_or(false),
            }
        }
        "list" => {
            check_keys(&args, "sight_stream list", &[&["action"], OUTPUT_KEYS])?;
            StreamCall::List
        }
        "close" => {
            check_keys(&args, "sight_stream close", &[&["action", "name"], OUTPUT_KEYS])?;
            StreamCall::Close { name: stream_name_arg(&args)? }
        }
        other => return Err(format!("'action' must be open, sync, pin, verdict, auto_audit, diff, bundle, consensus, list, or close, not '{}'", crate::bounds::echo(other))),
    };
    Ok((call, output))
}

fn json_exceeds_bytes(v: &Json, limit: usize) -> bool {
    fn walk(v: &Json, rem: &mut usize) -> bool {
        let cost = match v { Json::Null | Json::Bool(_) => 5, Json::Num(_) => 16, Json::Str(s) => s.len() + 2, _ => 2 };
        if cost > *rem { return true; }
        *rem -= cost;
        match v {
            Json::Arr(a) => a.iter().any(|x| walk(x, rem)),
            Json::Obj(o) => o.iter().any(|(k, x)| { if k.len() + 4 > *rem { return true; } *rem -= k.len() + 4; walk(x, rem) }),
            _ => false,
        }
    }
    let mut rem = limit;
    walk(v, &mut rem)
}

pub(crate) fn j_int(lo: u64, hi: u64, d: &str) -> Json { Json::obj([("type", Json::from("integer")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]) }
pub(crate) fn j_num(lo: f64, hi: f64, d: &str) -> Json { Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]) }
fn j_str(max: usize, d: &str) -> Json { Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]) }
fn j_bool(d: &str) -> Json { Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]) }
pub(crate) fn j_enum(vals: &[&str], d: &str) -> Json { Json::obj([("type", Json::from("string")), ("enum", Json::arr(vals.iter().map(|v| Json::from(*v)))), ("description", Json::from(d))]) }
fn j_arr_enum(vals: &[&str], max: usize, d: &str) -> Json { Json::obj([("type", Json::from("array")), ("minItems", Json::from(1)), ("maxItems", Json::from(max)), ("items", Json::obj([("type", Json::from("string")), ("enum", Json::arr(vals.iter().map(|v| Json::from(*v))))])), ("description", Json::from(d))]) }
pub(crate) fn j_vec(n: usize, d: &str) -> Json { Json::obj([("type", Json::from("array")), ("items", Json::obj([("type", Json::from("number"))])), ("minItems", Json::from(n)), ("maxItems", Json::from(n)), ("description", Json::from(d))]) }
pub(crate) fn j_opts(d: &str) -> Json { Json::obj([("type", Json::from("object")), ("description", Json::from(d))]) }
pub(crate) fn schema_obj(props: Vec<(&str, Json)>, req: &[&str]) -> Json { Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr(req.iter().map(|r| Json::from(*r))))]) }

fn output_props() -> [(&'static str, Json); 2] {
    [
        ("response_mode", j_enum(&["triage", "compact", "full"], "triage (<400B), compact (default, <1.2KB), or full")),
        ("include_image", j_bool("Include inline base64 PNG (default false in triage/compact, true in full; PNG always saved at image_path)")),
    ]
}

pub(crate) fn slim_view_props(max_dim: u64, def_w: u64, def_h: u64) -> Vec<(&'static str, Json)> {
    vec![
        ("width", j_int(64, max_dim, &format!("Width px (64..{max_dim}, default {def_w})"))),
        ("height", j_int(64, max_dim, &format!("Height px (64..{max_dim}, default {def_h})"))),
        ("eye", j_vec(3, "Camera eye [x,y,z] m")),
        ("target", j_vec(3, "Camera target [x,y,z] m")),
    ]
}

fn entity_key_props() -> Vec<(&'static str, Json)> {
    vec![("id", j_int(1, u64::MAX >> 11, "Entity numeric id")), ("path", j_str(256, "Entity path, e.g. /hero")), ("name", j_str(128, "Unique entity name"))]
}

/// MCP [`ToolDef`] list for all 9 Sight deep-inspection tools (`<= 11` top-level props each).
pub fn definitions() -> Vec<ToolDef> {
    let roi_s = |max: u64, d: &str| Json::obj([("type", Json::from("array")), ("minItems", Json::from(4)), ("maxItems", Json::from(4)), ("items", j_int(0, max, "px")), ("description", Json::from(d))]);

    let mut probe_p = slim_view_props(2048, 960, 540);
    probe_p.extend([
        ("pixels", Json::obj([("type", Json::from("array")), ("minItems", Json::from(1)), ("maxItems", Json::from(MAX_PROBE_PIXELS)), ("items", Json::obj([("type", Json::from("array")), ("minItems", Json::from(2)), ("maxItems", Json::from(2)), ("items", j_int(0, 2047, "px"))])), ("description", Json::from("1..=16 pixels [[x,y],...] to probe"))])),
        ("roi", roi_s(2048, "ROI [x,y,w,h] with w*h <= 4096")),
        ("include_aov", j_bool("Sample albedo_srgb & orm at probed pixels (caps size to 1024)")),
        ("time_s", j_num(0.0, 1.0e6, "Animation time s")),
        ("opts", j_opts("View options: {fov_y_deg, ortho, view_2d, camera, camera_of, include_ui, lod, camera_focus:{entity?,landmarks?,loop_name?,bone?,azimuth_deg?,elevation_deg?,fill?}}. Legacy top-level keys accepted.")),
    ]);

    let mut aov_p = slim_view_props(u64::from(MAX_MULTIPASS_DIM), u64::from(DEFAULT_MULTIPASS_DIM), u64::from(DEFAULT_MULTIPASS_DIM));
    aov_p.extend([
        ("preset", j_enum(crate::sight_v6_tools::AOV_PRESETS, "Optional preset: human_portrait, lighting_sweep, or zebra_curvature")),
        ("channels", j_arr_enum(&AOV_CHANNELS, AOV_CHANNELS.len(), "AOV channels on one frozen snapshot")),
        ("roi", roi_s(u64::from(MAX_MULTIPASS_DIM), "Optional analysis ROI [x,y,w,h]")),
    ]);
    aov_p.extend(output_props());
    aov_p.push(("opts", j_opts("View options: {fov_y_deg, ortho, view_2d, camera, camera_of, time_s, include_ui, lod, exempt_crease_loops, camera_focus:{entity?,landmarks?,loop_name?,bone?,azimuth_deg?,elevation_deg?,fill?}}. Legacy top-level keys accepted.")));

    let mut clarify_p = slim_view_props(2048, 960, 540);
    clarify_p.extend([
        ("roi", roi_s(2048, "ROI [x,y,w,h] with w,h <= 64")),
        ("cone_deg", j_num(1.0, 15.0, "Cone parallax deg (1..15, default 8)")),
        ("time_s", j_num(0.0, 1.0e6, "Animation time s")),
        ("opts", j_opts("View options: {fov_y_deg, ortho, view_2d, camera, camera_of, include_ui, lod, camera_focus}. Legacy top-level keys accepted.")),
    ]);

    let mut seam_p = entity_key_props();
    seam_p.extend([
        ("expectation", Json::obj([("type", Json::from("object")), ("description", Json::from("Seam contract: {kind: sealed_occluder|contact_band|gap_band, parts, tolerances}"))])),
        ("zone_box", j_vec(6, "Optional local seam box [min_x,min_y,min_z,max_x,max_y,max_z] m")),
        ("time_s", j_num(0.0, 1.0e6, "Pose time s")),
    ]);
    seam_p.extend(output_props());
    seam_p.push(("opts", j_opts("Seam options: {tile_size (128..512), min_px_per_mm (0.5..8), seam_normal, seam_tangent}. Legacy top-level keys accepted.")));

    let mut contour_p = entity_key_props();
    contour_p.extend([
        ("mode", j_enum(&["organic", "hard_surface"], "Contour mode: organic or hard_surface")),
        ("crease_angle_deg", j_num(5.0, 85.0, "Hard-surface crease threshold deg (default 30)")),
        ("size", j_int(128, 1024, "Render size px (default 512)")),
        ("time_s", j_num(0.0, 1.0e6, "Pose time s")),
    ]);
    contour_p.extend(output_props());
    contour_p.push(("opts", j_opts("Optional override object (legacy top-level keys accepted).")));

    let mut lod_p = entity_key_props();
    lod_p.push(("size", j_int(128, 1024, "Render size px (default 512)")));
    lod_p.extend(output_props());
    lod_p.push(("opts", j_opts("Optional override object.")));

    let mut stream_p = slim_view_props(u64::from(MAX_MULTIPASS_DIM), u64::from(DEFAULT_MULTIPASS_DIM), u64::from(DEFAULT_MULTIPASS_DIM));
    stream_p.extend([
        ("action", j_enum(&["open", "sync", "pin", "verdict", "auto_audit", "diff", "bundle", "consensus", "list", "close"], "Stream action")),
        ("name", j_str(MAX_STREAM_NAME_LEN, "Stream name (1..64 safe chars)")),
        ("channels", Json::obj([("type", Json::from("array")), ("minItems", Json::from(1)), ("maxItems", Json::from(AOV_CHANNELS.len())), ("items", Json::obj([("type", Json::from("string"))])), ("description", Json::from("Channels for open (AOVs) or sync (pbr|aov|heatmap|ascii|nodes|numbers)"))])),
        ("preset", j_enum(PRIMARY_AUDIT_PRESETS, "auto_audit gate preset (default general)")),
    ]);
    stream_p.extend(output_props());
    stream_p.push(("opts", j_opts(
        "Action options: open {fov_y_deg,ortho,view_2d,camera,camera_of,time_s,include_ui,lod,refresh,share_with,camera_focus}; \
         sync {ascii_mode,heatmap_source}; pin {pixel_uv,world_pos,provenance_handle,defect_class,note}; \
         verdict {pin_id,decision,agent_reported,note,evidence_ref}; auto_audit {roi,forbidden_angle_band_deg,auto_pin,exempt_crease_loops,require_coherent_cluster}; \
         diff {stream_a,stream_b,channel,layout:\"grid_2x2\"|\"strip_3x1\",tile_size:256,aov_channel,only_changed_metrics,rules,expect_divergent,extra_streams,min_normal_angle_deg,min_silhouette_divergence,gain}; \
         consensus {quorum}. Legacy top-level keys accepted."
    )));

    let mut measure_p = vec![
        ("mode", j_enum(&["between_targets", "chain_taper", "axis_taper", "contact_graph", "spec_check", "mesh_fairness", "hand_proportions", "model_fit"], "Measurement mode (inferred when omitted)")),
        ("target_a", Json::obj([("description", Json::from("Primary entity (path, id, or unique name)"))])),
        ("target_b", Json::obj([("description", Json::from("Second entity or \"terrain\" (for between_targets)"))])),
        ("targets", Json::obj([("type", Json::from("array")), ("minItems", Json::from(1)), ("maxItems", Json::from(crate::sight_v6_tools::MAX_CONTACT_TARGETS)), ("description", Json::from("1..=16 entity keys (for contact_graph)"))])),
        ("lod", j_int(0, 3, "LOD level (0..3, default 0)")),
        ("time_s", j_num(0.0, 1.0e6, "Pose time s")),
    ];
    measure_p.extend(output_props());
    measure_p.push(("opts", j_opts(
        "Mode options: taper {chain_bones|axis_segments,slices,r_bound_m}; \
         contact_graph {split_parts,proximity_band_mm,contact_threshold_mm,ground_y,ground_normal,expected_contacts,forbidden_penetrations,ignore_pairs}; \
         spec_check {sheet,tile_size}; \
         mesh_fairness {fairness_mode,sharp_dihedral_deg,normal_agree_deg,crease_angle_deg,max_p95_dihedral_deg,max_sharp_edge_ratio,submesh_filter,loop_filter,exempt_crease_loops,audit_hair_cards,volumetric_hair,card_match_tokens,max_card_width_mm,p95_card_width_mm,max_scalp_float_mm,min_cross_section_curve_deg,audit_silhouette,silhouette_side,focus_center,focus_radius_m,silhouette_size,max_corner_limit_deg}; \
         hand_proportions {side,is_gripped,slices,r_bound_m,min_palm_thick_ratio,max_palm_thick_ratio,min_middle_to_palm,max_middle_to_palm,max_cmc_outside_mm,max_cmc_protrusion_ratio,min_web_gap_mm,check_digit_taper}; \
         model_fit {profile,params:[{name,min,max,initial?,step?}],max_evals,max_work_units,lambda_reg,muscle,foot_side,ground_y,expected_contacts,forbidden_penetrations,sheet,custom_gates}. Legacy top-level keys accepted."
    )));

    vec![
        ToolDef { name: "sight_probe".into(), description: "Exact pixel ray-hit probe returning entity, part, material, triangle, barycentrics, UV, normals, depth and provenance handle.".into(), input_schema: schema_obj(probe_p, &[]) },
        ToolDef { name: "sight_aov".into(), description: "Renders GPU AOV channels or zebra_curvature/lighting_sweep on one frozen snapshot; saves PNG to image_path (compact/no-image by default).".into(), input_schema: schema_obj(aov_p, &[]) },
        ToolDef { name: "sight_clarify".into(), description: "Renders a bounded ROI across 5 orthogonal ablations (shadows, geo clay, clay, albedo/ORM, 2x SSAA, cone parallax) to classify visual anomalies.".into(), input_schema: schema_obj(clarify_p, &[]) },
        ToolDef { name: "sight_seam_cone".into(), description: "Evaluates a 9-view perspective seam cone and 3D rim closure contract on an entity's posed mesh, saving a 3x3 PNG to image_path.".into(), input_schema: schema_obj(seam_p, &["expectation"]) },
        ToolDef { name: "sight_contour".into(), description: "Audits organic feathered alpha contours or hard-surface crease-segmented smooth patches, saving PNG to image_path.".into(), input_schema: schema_obj(contour_p, &["mode"]) },
        ToolDef { name: "sight_measure".into(), description: "CPU 3D calipers, taper, contact_graph, spec_check blueprint, mesh_fairness, and hand_proportions (compact/no-image by default).".into(), input_schema: schema_obj(measure_p, &[]) },
        ToolDef { name: "sight_lod_diff".into(), description: "Audits an entity's LOD chain for surface RMS delta, normal drift, and silhouette IoU, saving PNG to image_path.".into(), input_schema: schema_obj(lod_p, &[]) },
        ToolDef { name: "sight_stream".into(), description: "Locked multi-stream inspection: open, sync, auto_audit, 512x512 2x2 diff, bundle, consensus, pin, verdict (compact/no-image by default).".into(), input_schema: schema_obj(stream_p, &["action"]) },
        crate::sight_v6_tools::sight_temporal_tool_def(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight_compact::SightResponseMode;

    fn j(s: &str) -> Json { Json::parse(s).unwrap() }

    #[test]
    fn definitions_are_well_formed_slim_and_space_clean() {
        let defs = definitions();
        assert_eq!(defs.len(), 9);
        for d in &defs {
            assert!(!d.description.contains("   ") && !d.input_schema.to_string().contains("   "), "{}", d.name);
            let props = d.input_schema.get("properties").and_then(Json::as_object).expect("props");
            assert!(props.len() <= 14, "{} has {} top-level props (> 14)", d.name, props.len());
        }
    }

    #[test]
    fn enforces_argument_bounds_and_nested_opts_across_all_tools() {
        assert!(parse("sight_probe", &j(r#"{"pixels":[[10,20]]}"#)).unwrap().is_ok());
        assert!(parse("sight_probe", &j(r#"{}"#)).unwrap().is_err());
        assert!(parse("sight_probe", &j(r#"{"roi":[0,0,65,65]}"#)).unwrap().is_err());
        assert!(parse("sight_probe", &j(r#"{"pixels":[[10,10]],"roi":[0,0,4,4]}"#)).unwrap().is_err());
        assert!(parse("sight_aov", &j(r#"{"channels":["pbr","orm"],"preset":"human_portrait","response_mode":"triage","include_image":false}"#)).unwrap().is_ok());
        assert!(parse("sight_aov", &j(r#"{"preset":"zebra_curvature","width":384,"height":384,"roi":[48,96,288,240],"opts":{"camera_focus":{"entity":"/hero","loop_name":"face.ear","azimuth_deg":30}}}"#)).unwrap().is_ok());
        assert!(parse("sight_aov", &j(r#"{"preset":"zebra_curvature","width":384,"height":384,"roi":[200,96,288,240]}"#)).unwrap().is_err());
        assert!(parse("sight_aov", &j(r#"{"width":2048,"height":2048}"#)).unwrap().is_err());
        assert!(parse("sight_probe", &j(r#"{"pixels":[[10,20]],"width":2048,"height":2048,"include_aov":true}"#)).unwrap().is_err());
        assert!(parse("sight_aov", &j(r#"{"channels":["bogus"]}"#)).unwrap().is_err());
        assert!(parse("sight_aov", &j(r#"{"response_mode":"bogus"}"#)).unwrap().is_err());
        assert!(parse("sight_clarify", &j(r#"{"roi":[0,0,64,64],"cone_deg":8.0}"#)).unwrap().is_ok());
        assert!(parse("sight_clarify", &j(r#"{"roi":[0,0,65,32]}"#)).unwrap().is_err());
        assert!(parse("sight_clarify", &j(r#"{"cone_deg":20.0}"#)).unwrap().is_err());
        assert!(parse("sight_seam_cone", &j(r#"{"path":"/hero","zone_box":[-0.1,-0.1,-0.1,0.1,0.1,0.1],"opts":{"seam_normal":[0,0,1],"seam_tangent":[1,0,0]},"expectation":{"kind":"contact_band","part_a":"a","part_b":"b"}}"#)).unwrap().is_ok());
        assert!(parse("sight_seam_cone", &j(r#"{"path":"/hero","expectation":{"kind":"gap_band","part_a":"a","part_b":"b","min_gap_mm":5,"max_gap_mm":2}}"#)).unwrap().is_err());
        assert!(parse("sight_contour", &j(r#"{"path":"/hero","mode":"hard_surface","crease_angle_deg":35,"response_mode":"compact"}"#)).unwrap().is_ok());
        assert!(parse("sight_contour", &j(r#"{"path":"/hero","mode":"hard_surface","crease_angle_deg":90}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"target_a":"/a","target_b":"terrain","lod":1}"#)).unwrap().is_ok());
        assert!(parse("sight_measure", &j(r#"{"target_a":"/a","opts":{"chain_bones":["index_1_r","index_2_r"],"slices":12,"r_bound_m":0.03}}"#)).unwrap().is_ok());
        assert!(parse("sight_measure", &j(r#"{"target_a":"/a","axis_segments":[[0,0,0],[0,1,0]],"slices":8}"#)).unwrap().is_ok());
        assert!(parse("sight_measure", &j(r#"{"target_a":"/a","target_b":"/b","chain_bones":["b0"]}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"target_a":"/a"}"#)).unwrap().is_err());
        assert!(parse("sight_measure", &j(r#"{"target_a":"/a","target_b":"/b","lod":9}"#)).unwrap().is_err());
        assert!(parse("sight_lod_diff", &j(r#"{"path":"/hero","size":256,"include_image":true}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"open","name":"face_01"}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"open","name":"big","width":2048,"height":2048}"#)).unwrap().is_err());
        assert!(parse("sight_stream", &j(r#"{"action":"sync","name":"face_01","opts":{"ascii_mode":"hires","heatmap_source":"ids"}}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"auto_audit","name":"face_01","preset":"back_trap","opts":{"auto_pin":true}}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"auto_audit","name":"face_01","preset":"bogus"}"#)).unwrap().is_err());
        assert!(parse("sight_stream", &j(r#"{"action":"auto_audit","name":"face_01","forbidden_angle_band_deg":[0,18]}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"auto_audit","name":"face_01","forbidden_angle_band_deg":[0,0.5]}"#)).unwrap().is_err());
        assert!(parse("sight_stream", &j(r#"{"action":"pin","name":"face_01","pixel_uv":[0.5,0.5]}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"pin","name":"face_01","pixel_uv":[1.5,0.5]}"#)).unwrap().is_err());
        assert!(parse("sight_stream", &j(r#"{"action":"verdict","name":"face_01","pin_id":1,"decision":"corroborate","agent_reported":{"ok":true}}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"verdict","name":"face_01","pin_id":1,"decision":"corroborate","measured":{"ok":true}}"#)).unwrap().is_err());
        assert!(parse("sight_stream", &j(r#"{"action":"open","name":"face_01","share_with":["helper_1"]}"#)).unwrap().is_ok());
        let diff_ok = parse("sight_stream", &j(r#"{"action":"diff","response_mode":"compact","opts":{"stream_a":"a","stream_b":"b","layout":"grid_2x2","tile_size":256,"only_changed_metrics":true}}"#)).unwrap().unwrap();
        let SightLabCall::Stream(StreamCall::Diff(d), out) = diff_ok else { panic!("expected diff") };
        assert_eq!(out.response_mode, Some(SightResponseMode::Compact));
        assert_eq!(d.tile_size, 256);
        assert!(parse("sight_stream", &j(r#"{"action":"bundle","name":"face_01"}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"consensus","name":"face_01","quorum":2}"#)).unwrap().is_ok());
        assert!(parse("sight_temporal", &j(r#"{"mode":"orbit","frames":4,"orbit_deg":24}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"list"}"#)).unwrap().is_ok());
        assert!(parse("sight_stream", &j(r#"{"action":"close","name":"face_01"}"#)).unwrap().is_ok());
    }
}
