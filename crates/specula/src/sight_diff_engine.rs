//! Worker-offloaded before/after diff & multi-seed divergence handler for
//! `sight_stream action="diff"` (`S6-3`, upgraded in Sight Next Phase S1).
//!
//! Supports both legacy 3×1 visual strips (`layout: "strip_3x1"`) and the Sight Next single-VLM-
//! tile **`512×512` 2×2 card** (`layout: "grid_2x2"`, `tile_size: 256`: TL Before PBR, TR After
//! PBR, BL Hotspot+Diff Overlay, BR Zebra/Specular/ORM AOV), `only_changed_metrics: true`
//! (`< 800 B` JSON table of changed gates only), and `include_image: false` default in
//! `triage`/`compact`. Zero engine-thread `fs::*` or `png::encode`, zero `unsafe`, zero prints.

use std::sync::Arc;

use specula_core::{dmath, Json};
use specula_protocol::{SessionInfo, ToolOutput};
use specula_sight::raster::Canvas;
use specula_sight::{
    audit_seed_divergence, compose_visual_delta_strip, diff_metric_tables, MetricDiffEntry,
    MetricDiffReport, MetricDiffRule, MetricDiffStatus, MetricPolarity, SeedDivergenceConfig,
    SeedSnapshotInput,
};

use crate::authority::trusted;
use crate::capture::Answer;
use crate::sight_compact::{
    merge_opts, parse_output_opts, shape_sight_output, SightOutputOpts, SightResponseMode,
    DIFF_METRICS_MAX_BYTES,
};
use crate::sight_lab_stream::stream_err;
use crate::sight_stream::{SightStream, MAX_STREAM_NAME_LEN};
use crate::tools::{bool_arg, check_keys, int_arg, num_in, string_arg};
use crate::Engine;

pub const MAX_DIFF_RULES: usize = 64;
pub const MAX_EXTRA_STREAMS: usize = 6;
pub const DIFF_CHANNELS: &[&str] = &["pbr", "geo_normals", "geo_clay", "albedo", "orm"];
pub const DIFF_AOV_SOURCES: &[&str] = &["auto", "zebra", "specular", "orm", "geo_normals", "albedo"];
const MAX_RULE_PATH_CHARS: usize = 128;

/// Visual composition layout for `sight_stream action="diff"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffLayout {
    Strip3x1,
    Grid2x2,
}

impl DiffLayout {
    pub fn as_str(self) -> &'static str {
        match self { Self::Strip3x1 => "strip_3x1", Self::Grid2x2 => "grid_2x2" }
    }
}

/// Parsed bounded request for `sight_stream action="diff"`.
#[derive(Clone, Debug)]
pub struct StreamDiffSpec {
    pub stream_a: String,
    pub stream_b: String,
    pub channel: String,
    pub layout: Option<DiffLayout>,
    pub tile_size: u32,
    pub aov_channel: String,
    pub only_changed_metrics: Option<bool>,
    pub rules: Vec<MetricDiffRule>,
    pub expect_divergent: bool,
    pub extra_streams: Vec<String>,
    pub min_normal_angle_deg: f32,
    pub min_silhouette_divergence: f32,
    pub gain: f32,
    pub output: SightOutputOpts,
}

/// Parses and bounds `sight_stream action="diff"` arguments (accepts both `opts` and legacy keys).
pub(crate) fn parse_stream_diff(args: &Json) -> Result<StreamDiffSpec, String> {
    let args = merge_opts(args)?;
    check_keys(&args, "sight_stream diff", &[&[
        "action", "stream_a", "stream_b", "name", "other", "channel", "layout", "tile_size",
        "aov_channel", "only_changed_metrics", "rules", "expect_divergent", "extra_streams",
        "min_normal_angle_deg", "min_silhouette_divergence", "gain", "response_mode", "include_image",
    ]])?;
    let stream_a = match string_arg(&args, "stream_a")? {
        Some(s) => valid_stream_name(s, "stream_a")?,
        None => valid_stream_name(string_arg(&args, "name")?.ok_or("'stream_a' (or 'name') is required for sight_stream diff")?, "name")?,
    };
    let stream_b = match string_arg(&args, "stream_b")? {
        Some(s) => valid_stream_name(s, "stream_b")?,
        None => valid_stream_name(string_arg(&args, "other")?.ok_or("'stream_b' (or 'other') is required for sight_stream diff")?, "other")?,
    };
    let channel = match string_arg(&args, "channel")? {
        None => "pbr".to_owned(),
        Some(c) if DIFF_CHANNELS.contains(&c) => c.to_owned(),
        Some(o) => return Err(format!("'channel' must be one of: {} (got '{}')", DIFF_CHANNELS.join(", "), crate::bounds::echo(o))),
    };
    let layout = match string_arg(&args, "layout")? {
        None => None,
        Some("strip_3x1") => Some(DiffLayout::Strip3x1),
        Some("grid_2x2") => Some(DiffLayout::Grid2x2),
        Some(o) => return Err(format!("'layout' must be \"grid_2x2\" or \"strip_3x1\" (got '{}')", crate::bounds::echo(o))),
    };
    let aov_channel = match string_arg(&args, "aov_channel")? {
        None => "auto".to_owned(),
        Some(a) if DIFF_AOV_SOURCES.contains(&a) => a.to_owned(),
        Some(o) => return Err(format!("'aov_channel' must be one of: {} (got '{}')", DIFF_AOV_SOURCES.join(", "), crate::bounds::echo(o))),
    };
    Ok(StreamDiffSpec {
        stream_a, stream_b, channel, layout, aov_channel,
        tile_size: int_arg(&args, "tile_size", 128, 512)?.unwrap_or(256) as u32,
        only_changed_metrics: bool_arg(&args, "only_changed_metrics")?,
        rules: parse_diff_rules(&args)?,
        expect_divergent: bool_arg(&args, "expect_divergent")?.unwrap_or(false),
        extra_streams: parse_extra_streams(&args)?,
        min_normal_angle_deg: num_in(&args, "min_normal_angle_deg", 0.0..=180.0)?.unwrap_or(10.0),
        min_silhouette_divergence: num_in(&args, "min_silhouette_divergence", 0.0..=1.0)?.unwrap_or(0.03),
        gain: num_in(&args, "gain", 1.0..=32.0)?.unwrap_or(4.0),
        output: parse_output_opts(&args)?,
    })
}

fn valid_stream_name(s: &str, field: &str) -> Result<String, String> {
    if !s.is_empty() && s.chars().count() <= MAX_STREAM_NAME_LEN
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    { Ok(s.to_owned()) } else {
        Err(format!("'{field}' must be 1..={MAX_STREAM_NAME_LEN} chars of A-Z a-z 0-9 _ - ."))
    }
}

fn parse_diff_rules(args: &Json) -> Result<Vec<MetricDiffRule>, String> {
    let Some(v) = args.get("rules").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let Some(arr) = v.as_array().filter(|a| a.len() <= MAX_DIFF_RULES) else {
        return Err(format!("'rules' must be an array of <= {MAX_DIFF_RULES} metric diff rules"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        check_keys(item, "rules[]", &[&["path", "polarity", "tolerance", "min", "max"]])?;
        let path = match string_arg(item, "path")? {
            Some(p) if !p.is_empty() && p.chars().count() <= MAX_RULE_PATH_CHARS => p.to_owned(),
            _ => return Err(format!("'rules[].path' must be 1..={MAX_RULE_PATH_CHARS} chars")),
        };
        let polarity = match string_arg(item, "polarity")? {
            None | Some("lower_is_better") => MetricPolarity::LowerIsBetter,
            Some("higher_is_better") => MetricPolarity::HigherIsBetter,
            Some("target_range") => MetricPolarity::TargetRange {
                min: item.get("min").and_then(Json::as_f64).filter(|n| n.is_finite()).ok_or("'rules[].min' finite number is required for target_range")?,
                max: item.get("max").and_then(Json::as_f64).filter(|n| n.is_finite()).ok_or("'rules[].max' finite number is required for target_range")?,
            },
            Some(o) => return Err(format!("'rules[].polarity' must be lower_is_better, higher_is_better, or target_range (got '{}')", crate::bounds::echo(o))),
        };
        let tolerance = f64::from(num_in(item, "tolerance", 0.0..=1.0e6)?.unwrap_or(0.0));
        out.push(MetricDiffRule { path, polarity, tolerance });
    }
    Ok(out)
}

fn parse_extra_streams(args: &Json) -> Result<Vec<String>, String> {
    let Some(v) = args.get("extra_streams").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let Some(arr) = v.as_array().filter(|a| a.len() <= MAX_EXTRA_STREAMS) else {
        return Err(format!("'extra_streams' accepts at most {MAX_EXTRA_STREAMS} stream names"));
    };
    arr.iter().map(|i| i.as_str().ok_or_else(|| "'extra_streams' entries must be strings".to_owned()).and_then(|s| valid_stream_name(s, "extra_streams"))).collect()
}

struct SeedPayload {
    label: String, width: u32, height: u32,
    geo_normals: Arc<Vec<u8>>, depth: Arc<Vec<f32>>, draw_ids: Arc<Vec<u32>>,
}

/// Composes an exact `(tile_size * 2) x (tile_size * 2)` 2×2 visual diff card (`tile_size = 256`
/// -> exact `512×512` = **1 VLM tile**): TL Before PBR, TR After PBR, BL Hotspot+Diff Overlay,
/// BR Zebra/Specular/ORM AOV.
#[allow(clippy::too_many_arguments)]
pub fn compose_diff_grid_2x2(
    before_rgba: &[u8], after_rgba: &[u8], aov_rgba: Option<&[u8]>, aov_is_zebra_normals: bool,
    aov_label: &str, src_w: u32, src_h: u32, tile_size: u32, gain: f32,
) -> (u32, u32, Vec<u8>) {
    let ts = tile_size.clamp(64, 512);
    let (out_w, out_h) = (ts * 2, ts * 2);
    let mut canvas = Canvas::new(out_w, out_h, [14, 16, 22, 255]);
    let tl = resize_rgba_nearest(before_rgba, src_w, src_h, ts, ts);
    let tr = resize_rgba_nearest(after_rgba, src_w, src_h, ts, ts);
    let (bl, peak_xy) = build_hotspot_diff_tile(&tl, &tr, ts, ts, gain);
    let br = match aov_rgba {
        Some(buf) if aov_is_zebra_normals => synthesize_zebra_tile(&resize_rgba_nearest(buf, src_w, src_h, ts, ts), ts, ts),
        Some(buf) => resize_rgba_nearest(buf, src_w, src_h, ts, ts),
        None => build_luma_tile(&tr, ts, ts),
    };
    for (tile, ox, oy) in [(&tl, 0, 0), (&tr, ts, 0), (&bl, 0, ts), (&br, ts, ts)] {
        blit_tile(&mut canvas, tile, ox, oy, ts, ts);
    }
    if let Some((hx, hy)) = peak_xy {
        draw_hotspot_box(&mut canvas, hx as i32, (ts + hy) as i32, 9);
    }
    canvas.fill_rect(ts as i32, 0, 1, out_h as i32, [46, 52, 68, 255]);
    canvas.fill_rect(0, ts as i32, out_w as i32, 1, [46, 52, 68, 255]);
    let bg = [10, 12, 18, 220];
    canvas.draw_label_badge(4, 4, "BEFORE", [242, 246, 252, 255], bg);
    canvas.draw_label_badge(ts as i32 + 4, 4, "AFTER", [242, 246, 252, 255], bg);
    canvas.draw_label_badge(4, ts as i32 + 4, "DIFF+HOTSPOT", [255, 224, 150, 255], bg);
    canvas.draw_label_badge(ts as i32 + 4, ts as i32 + 4, aov_label, [170, 232, 255, 255], bg);
    (canvas.width, canvas.height, canvas.rgba)
}

/// Builds a compact `< 800 B` JSON array containing ONLY deduplicated metrics that changed
/// beyond tolerance (stripping `numbers.*` / `last_audit.*` / bare audit aliases and folding
/// unmatched missing audit entries into a compact count), sorted deterministically with
/// regressions first and largest magnitude delta next.
pub fn compact_changed_metrics_summary(mdiff: &MetricDiffReport, max_bytes: usize) -> (Json, u64) {
    let all_paths: std::collections::BTreeSet<&str> = mdiff.entries.iter().map(|e| e.path.as_str()).collect();
    let audit_leaf_suffixes: std::collections::BTreeSet<&str> = mdiff.entries.iter().filter_map(|e| {
        e.path.strip_prefix("audits.").and_then(|rest| rest.split_once('.').map(|(_, tail)| tail))
    }).collect();
    let is_alias = |p: &str| -> bool {
        if let Some(tail) = p.strip_prefix("numbers.") {
            if all_paths.contains(tail) { return true; }
        }
        if let Some(tail) = p.strip_prefix("last_audit.") {
            if audit_leaf_suffixes.contains(tail) { return true; }
        }
        !p.starts_with("audits.") && !p.starts_with("numbers.") && !p.starts_with("last_audit.") && audit_leaf_suffixes.contains(p)
    };
    let mut missing_audits = 0u64;
    let mut entries: Vec<&MetricDiffEntry> = Vec::new();
    for e in &mdiff.entries {
        if e.status == MetricDiffStatus::Unchanged || is_alias(&e.path) { continue; }
        if e.status == MetricDiffStatus::Missing && (e.path.starts_with("audits.") || e.path.starts_with("last_audit.")) {
            missing_audits += 1;
            continue;
        }
        entries.push(e);
    }
    let rank = |s: MetricDiffStatus| match s {
        MetricDiffStatus::Regressed => 0u8, MetricDiffStatus::Missing => 1,
        MetricDiffStatus::Improved => 2, MetricDiffStatus::Changed => 3, MetricDiffStatus::Unchanged => 4,
    };
    entries.sort_by(|a, b| rank(a.status).cmp(&rank(b.status)).then_with(|| b.delta.unwrap_or(0.0).abs().total_cmp(&a.delta.unwrap_or(0.0).abs())).then_with(|| a.path.cmp(&b.path)));
    let r4 = |v: Option<f64>| v.map_or(Json::Null, |x| Json::from((x * 1e4).round() / 1e4));
    let (mut arr, mut cur_bytes) = (Vec::new(), 2usize);
    for e in entries {
        let row = Json::obj([
            ("path", Json::from(e.path.as_str())), ("before", r4(e.before)),
            ("after", r4(e.after)), ("delta", r4(e.delta)), ("status", Json::from(e.status.as_str())),
        ]);
        let need = row.to_string().len() + usize::from(!arr.is_empty());
        if cur_bytes + need > max_bytes { break; }
        cur_bytes += need;
        arr.push(row);
    }
    (Json::Arr(arr), missing_audits)
}

impl Engine {
    /// Handles `sight_stream action="diff"`: verifies collaborator access + `world_scopes` on every
    /// referenced stream, clones `Arc` buffers, and offloads visual/metric/seed diff onto a worker.
    pub(crate) fn handle_sight_stream_diff(&mut self, spec: StreamDiffSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let eff_layout = spec.layout.unwrap_or(if resolved.mode == SightResponseMode::Full { DiffLayout::Strip3x1 } else { DiffLayout::Grid2x2 });
        let eff_only_changed = spec.only_changed_metrics.unwrap_or(resolved.mode != SightResponseMode::Full);
        let (by, key, caller_auth, scopes) = (self.swarm.agent_name(session), self.swarm.key(session), trusted(&self.swarm, &session.id), &session.auth.world_scopes);

        let (w, h, seq_a, rgba_a, metrics_a) = match self.sight_streams.get_for(&spec.stream_a, &key, &by, caller_auth, scopes) {
            Ok(s) => match channel_arc(s, &spec.channel) {
                Some(buf) => (s.snapshot.width, s.snapshot.height, s.snapshot.seq, buf, stream_metrics_json(s)),
                None => { let _ = to.reply.send(missing_channel_err(&spec.stream_a, &spec.channel)); return; }
            },
            Err(code) => { let _ = to.reply.send(stream_err(code, &spec.stream_a)); return; }
        };
        let (wb, hb, seq_b, rgba_b, metrics_b, br_aov, br_zebra, br_label) = match self.sight_streams.get_for(&spec.stream_b, &key, &by, caller_auth, scopes) {
            Ok(s) => match channel_arc(s, &spec.channel) {
                Some(buf) => {
                    let (aov_buf, is_z, lbl) = pick_br_aov(s, &spec.aov_channel);
                    (s.snapshot.width, s.snapshot.height, s.snapshot.seq, buf, stream_metrics_json(s), aov_buf, is_z, lbl)
                }
                None => { let _ = to.reply.send(missing_channel_err(&spec.stream_b, &spec.channel)); return; }
            },
            Err(code) => { let _ = to.reply.send(stream_err(code, &spec.stream_b)); return; }
        };
        if w == 0 || h == 0 || w != wb || h != hb {
            let _ = to.reply.send(ToolOutput::error(Json::obj([
                ("error", Json::from("dimension_mismatch")), ("stream_a", Json::from(spec.stream_a.as_str())), ("stream_b", Json::from(spec.stream_b.as_str())),
                ("size_a", Json::arr([Json::from(w), Json::from(h)])), ("size_b", Json::arr([Json::from(wb), Json::from(hb)])),
                ("message", Json::from(format!("diff streams must share non-zero dimensions ({w}x{h} vs {wb}x{hb})"))),
            ]).to_string()));
            return;
        }

        let mut seed_payloads: Vec<SeedPayload> = Vec::new();
        if spec.expect_divergent {
            for sname in std::iter::once(&spec.stream_a).chain(std::iter::once(&spec.stream_b)).chain(spec.extra_streams.iter()) {
                let s = match self.sight_streams.get_for(sname, &key, &by, caller_auth, scopes) {
                    Ok(s) => s,
                    Err(code) => { let _ = to.reply.send(stream_err(code, sname)); return; }
                };
                if s.snapshot.width != w || s.snapshot.height != h {
                    let _ = to.reply.send(ToolOutput::error(Json::obj([
                        ("error", Json::from("dimension_mismatch")), ("stream", Json::from(sname.as_str())),
                        ("message", Json::from(format!("seed stream '{sname}' dimensions {}x{} do not match {w}x{h}", s.snapshot.width, s.snapshot.height))),
                    ]).to_string()));
                    return;
                }
                let Some(gn) = channel_arc(s, "geo_normals") else { let _ = to.reply.send(missing_channel_err(sname, "geo_normals")); return; };
                seed_payloads.push(SeedPayload { label: sname.clone(), width: s.snapshot.width, height: s.snapshot.height, geo_normals: gn, depth: Arc::clone(&s.snapshot.depth), draw_ids: Arc::clone(&s.snapshot.draw_ids) });
            }
        } else {
            for sname in &spec.extra_streams {
                if let Err(code) = self.sight_streams.peek_for(sname, &key, &by, caller_auth, scopes) {
                    let _ = to.reply.send(stream_err(code, sname));
                    return;
                }
            }
        }

        let est_bytes = u64::from(w).saturating_mul(u64::from(h)).saturating_mul(12).saturating_add((rgba_a.len() + rgba_b.len()) as u64);
        let png_path = self.next_capture_path();
        let (sa, sb, ch, gain, tile_size, expect_div, rules) = (spec.stream_a.clone(), spec.stream_b.clone(), spec.channel.clone(), spec.gain, spec.tile_size, spec.expect_divergent, spec.rules);
        let div_cfg = SeedDivergenceConfig { min_normal_angle_deg: spec.min_normal_angle_deg, min_silhouette_divergence: spec.min_silhouette_divergence };

        self.offload_capture_made(
            session, to, est_bytes,
            move || {
                let vdiff = compose_visual_delta_strip(&rgba_a, &rgba_b, w, h, [&format!("BEFORE: {sa}"), &format!("AFTER: {sb}"), &format!("DELTA x{gain:.0} ({ch})")], gain);
                let (out_w, out_h, out_rgba) = match eff_layout {
                    DiffLayout::Strip3x1 => (vdiff.canvas.width, vdiff.canvas.height, vdiff.canvas.rgba.clone()),
                    DiffLayout::Grid2x2 => compose_diff_grid_2x2(&rgba_a, &rgba_b, br_aov.as_deref().map(Vec::as_slice), br_zebra, br_label, w, h, tile_size, gain),
                };
                let vlm_tiles = out_w.div_ceil(512).saturating_mul(out_h.div_ceil(512));
                let mdiff = diff_metric_tables(&metrics_a, &metrics_b, &rules);
                let (changed_metrics, missing_audits) = compact_changed_metrics_summary(&mdiff, DIFF_METRICS_MAX_BYTES);
                let seed_rep = expect_div.then(|| {
                    let inputs: Vec<SeedSnapshotInput<'_>> = seed_payloads.iter().map(|p| SeedSnapshotInput {
                        seed_label: p.label.clone(), width: p.width, height: p.height, geo_normals_rgba: p.geo_normals.as_slice(),
                        mask: None, depth: (!p.depth.is_empty()).then_some(p.depth.as_slice()), draw_ids: (!p.draw_ids.is_empty()).then_some(p.draw_ids.as_slice()),
                    }).collect();
                    audit_seed_divergence(&inputs, &div_cfg)
                });
                let passed = mdiff.passed && seed_rep.as_ref().is_none_or(|r| r.passed);
                let mut out = Json::obj([
                    ("stream_a", Json::from(sa.as_str())), ("stream_b", Json::from(sb.as_str())),
                    ("seq_a", Json::from(seq_a)), ("seq_b", Json::from(seq_b)), ("channel", Json::from(ch.as_str())),
                    ("layout", Json::from(eff_layout.as_str())), ("tile_size", Json::from(tile_size)),
                    ("image_size", Json::arr([Json::from(out_w), Json::from(out_h)])), ("vlm_tiles", Json::from(vlm_tiles)),
                    ("gain", Json::from(gain)), ("passed", Json::Bool(passed)),
                    ("visual_diff", vdiff.to_json()), ("changed_metrics", changed_metrics),
                ]);
                if missing_audits > 0 { out.set("missing_audits", Json::from(missing_audits)); }
                if !eff_only_changed {
                    out.set("metric_diff", mdiff.to_json());
                    out.set("ascii_grid", Json::from(vdiff.ascii_grid.as_str()));
                }
                if let Some(sr) = seed_rep { out.set("seed_divergence", sr.to_json()); }
                ((out_w, out_h, out_rgba), out)
            },
            png_path, "sight_stream_diff",
            move |mut out, png_bytes, saved, warnings| {
                out.set("image", Json::obj([("path", saved.as_ref().map_or(Json::Null, |p| Json::from(p.display().to_string())))]));
                if !warnings.is_empty() { out.set("warnings", Json::Arr(warnings)); }
                shape_sight_output("sight_stream_diff", out, Some(png_bytes), saved.as_deref(), resolved)
            },
        );
    }
}

fn pick_br_aov(stream: &SightStream, req: &str) -> (Option<Arc<Vec<u8>>>, bool, &'static str) {
    match req {
        "zebra" => (channel_arc(stream, "geo_normals"), true, "AOV:ZEBRA"),
        "specular" => (channel_arc(stream, "specular"), false, "AOV:SPEC"),
        "orm" => (channel_arc(stream, "orm"), false, "AOV:ORM"),
        "geo_normals" => (channel_arc(stream, "geo_normals"), false, "AOV:NORM"),
        "albedo" => (channel_arc(stream, "albedo"), false, "AOV:ALBEDO"),
        _ => if let Some(gn) = channel_arc(stream, "geo_normals") { (Some(gn), true, "AOV:ZEBRA") }
            else if let Some(sp) = channel_arc(stream, "specular") { (Some(sp), false, "AOV:SPEC") }
            else if let Some(orm) = channel_arc(stream, "orm") { (Some(orm), false, "AOV:ORM") }
            else { (channel_arc(stream, "albedo"), false, "AOV:ALBEDO") },
    }
}

fn resize_rgba_nearest(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    if sw == 0 || sh == 0 || src.len() < (sw as usize) * (sh as usize) * 4 { return out; }
    for y in 0..dh {
        let sy = ((u64::from(y) * u64::from(sh)) / u64::from(dh)).min(u64::from(sh - 1)) as usize;
        for x in 0..dw {
            let sx = ((u64::from(x) * u64::from(sw)) / u64::from(dw)).min(u64::from(sw - 1)) as usize;
            let (so, doff) = ((sy * sw as usize + sx) * 4, (y as usize * dw as usize + x as usize) * 4);
            out[doff..doff + 4].copy_from_slice(&src[so..so + 4]);
        }
    }
    out
}

fn build_hotspot_diff_tile(a: &[u8], b: &[u8], w: u32, h: u32, gain: f32) -> (Vec<u8>, Option<(u32, u32)>) {
    let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
    let (mut best_e, mut best_xy) = (0.02f32, None);
    for y in 0..h {
        for x in 0..w {
            let o = (y as usize * w as usize + x as usize) * 4;
            let raw = ((f32::from(b[o]) - f32::from(a[o])).abs() + (f32::from(b[o + 1]) - f32::from(a[o + 1])).abs() + (f32::from(b[o + 2]) - f32::from(a[o + 2])).abs()) / 765.0;
            if raw > best_e { best_e = raw; best_xy = Some((x, y)); }
            let e = (raw * gain).clamp(0.0, 1.0);
            let base = (0.2126 * f32::from(b[o]) + 0.7152 * f32::from(b[o + 1]) + 0.0722 * f32::from(b[o + 2])) * 0.42;
            out[o..o + 4].copy_from_slice(&[(base + e * 255.0).clamp(0.0, 255.0) as u8, (base + e * e * 180.0).clamp(0.0, 255.0) as u8, (base + e * 90.0).clamp(0.0, 255.0) as u8, 255]);
        }
    }
    (out, best_xy)
}

fn synthesize_zebra_tile(geo_normals: &[u8], w: u32, h: u32) -> Vec<u8> {
    let n = (w as usize) * (h as usize);
    let mut out = vec![20u8; n * 4];
    for i in 0..n {
        let o = i * 4;
        if geo_normals[o + 3] == 0 || (geo_normals[o].abs_diff(23) <= 3 && geo_normals[o + 1].abs_diff(23) <= 3 && geo_normals[o + 2].abs_diff(26) <= 3) {
            out[o..o + 4].copy_from_slice(&[20, 22, 26, 255]);
            continue;
        }
        let ny = f32::from(geo_normals[o + 1]) / 255.0 * 2.0 - 1.0;
        let v = if dmath::sin(ny * std::f32::consts::TAU * 6.0) >= 0.0 { 232u8 } else { 32u8 };
        out[o..o + 4].copy_from_slice(&[v, v, v, 255]);
    }
    out
}

fn build_luma_tile(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let n = (w as usize) * (h as usize);
    let mut out = vec![0u8; n * 4];
    for i in 0..n {
        let o = i * 4;
        let l = (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])).clamp(0.0, 255.0) as u8;
        out[o..o + 4].copy_from_slice(&[l, l, l, 255]);
    }
    out
}

fn blit_tile(canvas: &mut Canvas, tile: &[u8], ox: u32, oy: u32, tw: u32, th: u32) {
    let row = (tw as usize) * 4;
    for y in 0..th as usize {
        let dst = ((oy as usize + y) * canvas.width as usize + ox as usize) * 4;
        canvas.rgba[dst..dst + row].copy_from_slice(&tile[y * row..y * row + row]);
    }
}

fn draw_hotspot_box(canvas: &mut Canvas, cx: i32, cy: i32, r: i32) {
    let col = [255, 72, 64, 255];
    canvas.fill_rect(cx - r, cy - r, r * 2 + 1, 2, col);
    canvas.fill_rect(cx - r, cy + r - 1, r * 2 + 1, 2, col);
    canvas.fill_rect(cx - r, cy - r, 2, r * 2 + 1, col);
    canvas.fill_rect(cx + r - 1, cy - r, 2, r * 2 + 1, col);
}

fn channel_arc(stream: &SightStream, channel: &str) -> Option<Arc<Vec<u8>>> {
    if channel == "pbr" { (!stream.snapshot.pbr_rgba.is_empty()).then(|| Arc::clone(&stream.snapshot.pbr_rgba)) }
    else { stream.snapshot.aovs.get(channel).filter(|b| !b.is_empty()).cloned() }
}

fn missing_channel_err(stream: &str, channel: &str) -> ToolOutput {
    ToolOutput::error(Json::obj([
        ("error", Json::from("missing_channel")), ("stream", Json::from(crate::bounds::echo(stream))),
        ("channel", Json::from(channel)),
        ("message", Json::from(format!("stream '{}' lacks required channel '{channel}'; reopen with channels including '{channel}'", crate::bounds::echo(stream)))),
    ]).to_string())
}

/// Combines `snapshot.numbers` and current-seq `last_audits` into one metric root for [`diff_metric_tables`].
pub(crate) fn stream_metrics_json(stream: &SightStream) -> Json {
    let mut root = match &stream.snapshot.numbers { Json::Obj(p) => Json::Obj(p.clone()), _ => Json::Obj(Vec::new()) };
    root.set("numbers", stream.snapshot.numbers.clone());
    let (cur_seq, mut audits_obj, mut latest_metrics) = (stream.snapshot.seq, Json::Obj(Vec::new()), None);
    for entry in stream.last_audits.iter().filter(|a| a.seq == cur_seq) {
        audits_obj.set(&entry.preset, entry.metrics.clone());
        latest_metrics = Some(&entry.metrics);
    }
    root.set("audits", audits_obj);
    if let Some(lm) = latest_metrics {
        root.set("last_audit", lm.clone());
        if let Json::Obj(pairs) = lm {
            for (k, v) in pairs { if root.get(k).is_none() { root.set(k, v.clone()); } }
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    fn j(s: &str) -> Json { Json::parse(s).unwrap() }

    #[test]
    fn parses_diff_rules_aliases_layout_and_bounds() {
        let d = parse_stream_diff(&j(r#"{"action":"diff","name":"s_before","other":"s_after","opts":{"channel":"geo_normals","layout":"grid_2x2","tile_size":256,"aov_channel":"zebra","only_changed_metrics":true,"gain":6,"expect_divergent":true,"extra_streams":["s_c","s_d"],"min_normal_angle_deg":12,"rules":[{"path":"audits.stripe_audit.baked_ao_max_jump","polarity":"lower_is_better","tolerance":0.05},{"path":"contrast","polarity":"target_range","min":0.2,"max":0.8}]}}"#)).unwrap();
        assert_eq!((d.stream_a.as_str(), d.stream_b.as_str(), d.channel.as_str()), ("s_before", "s_after", "geo_normals"));
        assert_eq!((d.layout, d.tile_size, d.only_changed_metrics), (Some(DiffLayout::Grid2x2), 256, Some(true)));
        assert!(d.expect_divergent && d.extra_streams.len() == 2 && d.rules.len() == 2);
        for bad in [
            r#"{"action":"diff","stream_a":"a"}"#,
            r#"{"action":"diff","stream_a":"a","stream_b":"b","layout":"bogus"}"#,
            r#"{"action":"diff","stream_a":"a","stream_b":"b","tile_size":1024}"#,
            r#"{"action":"diff","stream_a":"a","stream_b":"b","channel":"bogus"}"#,
            r#"{"action":"diff","stream_a":"a","stream_b":"b","gain":100}"#,
            r#"{"action":"diff","stream_a":"a","stream_b":"b","extra_streams":["s1","s2","s3","s4","s5","s6","s7"]}"#,
            r#"{"action":"diff","stream_a":"a","stream_b":"b","rules":[{"path":"x","polarity":"target_range","min":1.0}]}"#,
        ] { assert!(parse_stream_diff(&j(bad)).is_err(), "must reject {bad}"); }
    }

    #[test]
    fn grid_2x2_diff_is_exact_512x512_single_vlm_tile_and_changed_metrics_under_800b() {
        let (w, h) = (384u32, 384u32);
        let a = [90u8, 100, 110, 255].repeat((w * h) as usize);
        let mut b = a.clone();
        for y in 120..160u32 {
            for x in 140..180u32 {
                let o = ((y * w + x) * 4) as usize;
                b[o..o + 4].copy_from_slice(&[220, 60, 40, 255]);
            }
        }
        let nrm = [128u8, 190, 240, 255].repeat((w * h) as usize);
        let (ow, oh, rgba) = compose_diff_grid_2x2(&a, &b, Some(&nrm), true, "AOV:ZEBRA", w, h, 256, 4.0);
        assert_eq!((ow, oh), (512, 512), "2x2 tile_size=256 MUST be exact 512x512 (1 VLM tile)");
        assert_eq!(rgba.len(), 512 * 512 * 4);
        assert_eq!(ow.div_ceil(512) * oh.div_ceil(512), 1);

        let (mut ma, mut mb) = (Json::obj::<&str>([]), Json::obj::<&str>([]));
        for i in 0..24 {
            ma.set(format!("gate_{i:02}"), Json::from(1.0));
            mb.set(format!("gate_{i:02}"), Json::from(if i % 3 == 0 { 1.0 + i as f64 * 0.25 } else { 1.0 }));
        }
        let (compact, _) = compact_changed_metrics_summary(&diff_metric_tables(&ma, &mb, &[]), DIFF_METRICS_MAX_BYTES);
        assert!(compact.to_string().len() < 800, "changed_metrics exceeded 800 B: {}", compact.to_string().len());
        assert!(compact.as_array().is_some_and(|arr| !arr.is_empty() && arr.len() < 24));
    }

    #[test]
    fn diff_deduplicates_numbers_keys_and_summarizes_unmatched_audits_under_800b() {
        let ma = j(r#"{"tick":1,"world_revision":10,"numbers":{"tick":1,"world_revision":10},"audits":{"general":{"eval_px":1200,"kink_deg":4.2,"ridge":0.3,"speckle":2,"gap_mm":1.1,"pen_mm":0.0}},"last_audit":{"eval_px":1200,"kink_deg":4.2,"ridge":0.3,"speckle":2,"gap_mm":1.1,"pen_mm":0.0},"eval_px":1200,"kink_deg":4.2,"ridge":0.3,"speckle":2,"gap_mm":1.1,"pen_mm":0.0}"#);
        let mb = j(r#"{"tick":2,"world_revision":11,"numbers":{"tick":2,"world_revision":11},"audits":{}}"#);
        let mdiff = diff_metric_tables(&ma, &mb, &[]);
        let (cm, missing) = compact_changed_metrics_summary(&mdiff, DIFF_METRICS_MAX_BYTES);
        let arr = cm.as_array().expect("changed_metrics array");
        let paths: Vec<&str> = arr.iter().filter_map(|r| r.get("path").and_then(Json::as_str)).collect();
        assert!(paths.contains(&"tick") && paths.contains(&"world_revision"), "expected tick & world_revision: {paths:?}");
        assert!(!paths.contains(&"numbers.tick") && !paths.contains(&"numbers.world_revision"), "must not duplicate numbers.*: {paths:?}");
        assert!(arr.iter().all(|r| r.get("status").and_then(Json::as_str) != Some("missing")), "missing audit objects must be summarized, not listed: {cm}");
        assert_eq!(missing, 6, "expected 6 summarized missing audit metrics");
        let full = Json::obj([
            ("layout", Json::from("grid_2x2")), ("vlm_tiles", Json::from(1)), ("passed", Json::Bool(true)),
            ("visual_diff", j(r#"{"changed_px_ratio":0.12,"mean_abs_diff":0.03,"max_abs_diff":0.42}"#)),
            ("changed_metrics", cm), ("missing_audits", Json::from(missing)),
            ("image", Json::obj([("path", Json::from("captures/diff_unmatched_001.png"))])),
        ]);
        let shaped = shape_sight_output("sight_stream_diff", full, None, None, SightOutputOpts::default().resolve(false));
        let specula_protocol::Content::Text(txt) = &shaped.content[0] else { panic!("expected text") };
        assert!(txt.len() < 800, "unmatched audit compact diff exceeded 800 B ({} B): {txt}", txt.len());
        let parsed = j(txt);
        assert_eq!(parsed.get("missing_audits").and_then(Json::as_u64), Some(6));
    }
}
