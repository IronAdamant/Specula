//! Worker-offloaded before/after diff & multi-seed divergence handler for
//! `sight_stream action="diff"` (`S6-3`).
//!
//! Enforces [`crate::sight_stream::SightStream::can_collaborate`] + `world_scopes` on every
//! referenced stream (`stream_a`, `stream_b`, and `extra_streams`), clones `Arc` buffers off the
//! locked snapshots, and offloads 3×1 delta strip composition, polarity-aware metric diffing,
//! multi-seed divergence auditing, and PNG encoding/writing via [`Engine::offload_capture_made`].
//! Zero engine-thread `fs::*` or `png::encode`, zero `unsafe`, zero prints, zero role strings.

use std::sync::Arc;

use specula_core::{base64, Json};
use specula_protocol::{Content, SessionInfo, ToolOutput};
use specula_sight::{
    audit_seed_divergence, compose_visual_delta_strip, diff_metric_tables, MetricDiffRule,
    MetricPolarity, SeedDivergenceConfig, SeedSnapshotInput,
};

use crate::authority::trusted;
use crate::capture::Answer;
use crate::sight_lab_stream::stream_err;
use crate::sight_stream::{SightStream, MAX_STREAM_NAME_LEN};
use crate::tools::{bool_arg, check_keys, num_in, string_arg};
use crate::Engine;

/// Maximum polarity-aware metric diff rules accepted per call.
pub const MAX_DIFF_RULES: usize = 64;
/// Maximum additional streams for multi-seed divergence (`stream_a`, `stream_b`, + up to 6).
pub const MAX_EXTRA_STREAMS: usize = 6;
/// Channels supported by `sight_stream action="diff"`.
pub const DIFF_CHANNELS: &[&str] = &["pbr", "geo_normals", "geo_clay", "albedo", "orm"];
const MAX_RULE_PATH_CHARS: usize = 128;

/// Parsed bounded request for `sight_stream action="diff"`.
#[derive(Clone, Debug)]
pub struct StreamDiffSpec {
    pub stream_a: String,
    pub stream_b: String,
    pub channel: String,
    pub rules: Vec<MetricDiffRule>,
    pub expect_divergent: bool,
    pub extra_streams: Vec<String>,
    pub min_normal_angle_deg: f32,
    pub min_silhouette_divergence: f32,
    pub gain: f32,
}

/// Parses and bounds `sight_stream action="diff"` arguments.
pub(crate) fn parse_stream_diff(args: &Json) -> Result<StreamDiffSpec, String> {
    check_keys(
        args,
        "sight_stream diff",
        &[&[
            "action",
            "stream_a",
            "stream_b",
            "name",
            "other",
            "channel",
            "rules",
            "expect_divergent",
            "extra_streams",
            "min_normal_angle_deg",
            "min_silhouette_divergence",
            "gain",
        ]],
    )?;
    let stream_a = match string_arg(args, "stream_a")? {
        Some(s) => valid_stream_name(s, "stream_a")?,
        None => match string_arg(args, "name")? {
            Some(s) => valid_stream_name(s, "name")?,
            None => return Err("'stream_a' (or 'name') is required for sight_stream diff".into()),
        },
    };
    let stream_b = match string_arg(args, "stream_b")? {
        Some(s) => valid_stream_name(s, "stream_b")?,
        None => match string_arg(args, "other")? {
            Some(s) => valid_stream_name(s, "other")?,
            None => return Err("'stream_b' (or 'other') is required for sight_stream diff".into()),
        },
    };
    let channel = match string_arg(args, "channel")? {
        None => "pbr".to_owned(),
        Some(c) if DIFF_CHANNELS.contains(&c) => c.to_owned(),
        Some(other) => {
            return Err(format!(
                "'channel' must be one of: {} (got '{}')",
                DIFF_CHANNELS.join(", "),
                crate::bounds::echo(other)
            ));
        }
    };
    let rules = parse_diff_rules(args)?;
    let extra_streams = parse_extra_streams(args)?;
    Ok(StreamDiffSpec {
        stream_a,
        stream_b,
        channel,
        rules,
        expect_divergent: bool_arg(args, "expect_divergent")?.unwrap_or(false),
        extra_streams,
        min_normal_angle_deg: num_in(args, "min_normal_angle_deg", 0.0..=180.0)?.unwrap_or(10.0),
        min_silhouette_divergence: num_in(args, "min_silhouette_divergence", 0.0..=1.0)?.unwrap_or(0.03),
        gain: num_in(args, "gain", 1.0..=32.0)?.unwrap_or(4.0),
    })
}

fn valid_stream_name(s: &str, field: &str) -> Result<String, String> {
    if !s.is_empty()
        && s.chars().count() <= MAX_STREAM_NAME_LEN
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        Ok(s.to_owned())
    } else {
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
            Some("target_range") => {
                let min = item.get("min").and_then(Json::as_f64).filter(|n| n.is_finite())
                    .ok_or("'rules[].min' finite number is required for target_range")?;
                let max = item.get("max").and_then(Json::as_f64).filter(|n| n.is_finite())
                    .ok_or("'rules[].max' finite number is required for target_range")?;
                MetricPolarity::TargetRange { min, max }
            }
            Some(other) => {
                return Err(format!(
                    "'rules[].polarity' must be lower_is_better, higher_is_better, or target_range (got '{}')",
                    crate::bounds::echo(other)
                ));
            }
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
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else { return Err("'extra_streams' entries must be strings".into()) };
        out.push(valid_stream_name(s, "extra_streams")?);
    }
    Ok(out)
}

struct SeedPayload {
    label: String,
    width: u32,
    height: u32,
    geo_normals: Arc<Vec<u8>>,
    depth: Arc<Vec<f32>>,
    draw_ids: Arc<Vec<u32>>,
}

impl Engine {
    /// Handles `sight_stream action="diff"`: verifies collaborator access + `world_scopes` on every
    /// referenced stream, clones `Arc` buffers, and offloads visual/metric/seed diff onto a worker.
    pub(crate) fn handle_sight_stream_diff(&mut self, spec: StreamDiffSpec, session: &SessionInfo, to: Answer) {
        let (by, key) = (self.swarm.agent_name(session), self.swarm.key(session));
        let caller_auth = trusted(&self.swarm, &session.id);
        let scopes = &session.auth.world_scopes;

        let (w, h, seq_a, rgba_a, metrics_a) = match self.sight_streams.get_for(&spec.stream_a, &key, &by, caller_auth, scopes) {
            Ok(s) => match channel_arc(s, &spec.channel) {
                Some(buf) => (s.snapshot.width, s.snapshot.height, s.snapshot.seq, buf, stream_metrics_json(s)),
                None => { let _ = to.reply.send(missing_channel_err(&spec.stream_a, &spec.channel)); return; }
            },
            Err(code) => { let _ = to.reply.send(stream_err(code, &spec.stream_a)); return; }
        };
        let (wb, hb, seq_b, rgba_b, metrics_b) = match self.sight_streams.get_for(&spec.stream_b, &key, &by, caller_auth, scopes) {
            Ok(s) => match channel_arc(s, &spec.channel) {
                Some(buf) => (s.snapshot.width, s.snapshot.height, s.snapshot.seq, buf, stream_metrics_json(s)),
                None => { let _ = to.reply.send(missing_channel_err(&spec.stream_b, &spec.channel)); return; }
            },
            Err(code) => { let _ = to.reply.send(stream_err(code, &spec.stream_b)); return; }
        };
        if w == 0 || h == 0 || w != wb || h != hb {
            let err = Json::obj([
                ("error", Json::from("dimension_mismatch")),
                ("stream_a", Json::from(spec.stream_a.as_str())),
                ("stream_b", Json::from(spec.stream_b.as_str())),
                ("size_a", Json::arr([Json::from(w), Json::from(h)])),
                ("size_b", Json::arr([Json::from(wb), Json::from(hb)])),
                ("message", Json::from(format!("diff streams must share non-zero dimensions ({w}x{h} vs {wb}x{hb})"))),
            ]);
            let _ = to.reply.send(ToolOutput::error(err.to_string()));
            return;
        }

        // Enforce collaborator + world_scopes access on every extra stream regardless of mode.
        let mut seed_payloads: Vec<SeedPayload> = Vec::new();
        if spec.expect_divergent {
            let all_names = std::iter::once(&spec.stream_a)
                .chain(std::iter::once(&spec.stream_b))
                .chain(spec.extra_streams.iter());
            for sname in all_names {
                let s = match self.sight_streams.get_for(sname, &key, &by, caller_auth, scopes) {
                    Ok(s) => s,
                    Err(code) => { let _ = to.reply.send(stream_err(code, sname)); return; }
                };
                if s.snapshot.width != w || s.snapshot.height != h {
                    let _ = to.reply.send(ToolOutput::error(Json::obj([
                        ("error", Json::from("dimension_mismatch")),
                        ("stream", Json::from(sname.as_str())),
                        ("message", Json::from(format!("seed stream '{sname}' dimensions {}x{} do not match {w}x{h}", s.snapshot.width, s.snapshot.height))),
                    ]).to_string()));
                    return;
                }
                let Some(gn) = channel_arc(s, "geo_normals") else {
                    let _ = to.reply.send(missing_channel_err(sname, "geo_normals"));
                    return;
                };
                seed_payloads.push(SeedPayload {
                    label: sname.clone(),
                    width: s.snapshot.width,
                    height: s.snapshot.height,
                    geo_normals: gn,
                    depth: Arc::clone(&s.snapshot.depth),
                    draw_ids: Arc::clone(&s.snapshot.draw_ids),
                });
            }
        } else {
            for sname in &spec.extra_streams {
                if let Err(code) = self.sight_streams.peek_for(sname, &key, &by, caller_auth, scopes) {
                    let _ = to.reply.send(stream_err(code, sname));
                    return;
                }
            }
        }

        let est_bytes = u64::from(w).saturating_mul(u64::from(h)).saturating_mul(12)
            .saturating_add((rgba_a.len() + rgba_b.len()) as u64);
        let png_path = self.next_capture_path();
        let (sa, sb, ch, gain) = (spec.stream_a.clone(), spec.stream_b.clone(), spec.channel.clone(), spec.gain);
        let expect_div = spec.expect_divergent;
        let div_cfg = SeedDivergenceConfig {
            min_normal_angle_deg: spec.min_normal_angle_deg,
            min_silhouette_divergence: spec.min_silhouette_divergence,
        };
        let rules = spec.rules;

        self.offload_capture_made(
            session,
            to,
            est_bytes,
            move || {
                let lbl_a = format!("BEFORE: {sa}");
                let lbl_b = format!("AFTER: {sb}");
                let lbl_d = format!("DELTA x{gain:.0} ({ch})");
                let vdiff = compose_visual_delta_strip(&rgba_a, &rgba_b, w, h, [&lbl_a, &lbl_b, &lbl_d], gain);
                let mdiff = diff_metric_tables(&metrics_a, &metrics_b, &rules);
                let seed_rep = if expect_div {
                    let inputs: Vec<SeedSnapshotInput<'_>> = seed_payloads.iter().map(|p| SeedSnapshotInput {
                        seed_label: p.label.clone(),
                        width: p.width,
                        height: p.height,
                        geo_normals_rgba: p.geo_normals.as_slice(),
                        mask: None,
                        depth: (!p.depth.is_empty()).then_some(p.depth.as_slice()),
                        draw_ids: (!p.draw_ids.is_empty()).then_some(p.draw_ids.as_slice()),
                    }).collect();
                    Some(audit_seed_divergence(&inputs, &div_cfg))
                } else {
                    None
                };
                let passed = mdiff.passed && seed_rep.as_ref().is_none_or(|r| r.passed);
                let ascii = vdiff.ascii_grid.clone();
                let mut out = Json::obj([
                    ("stream_a", Json::from(sa.as_str())),
                    ("stream_b", Json::from(sb.as_str())),
                    ("seq_a", Json::from(seq_a)),
                    ("seq_b", Json::from(seq_b)),
                    ("channel", Json::from(ch.as_str())),
                    ("gain", Json::from(gain)),
                    ("passed", Json::Bool(passed)),
                    ("metric_diff", mdiff.to_json()),
                    ("visual_diff", vdiff.to_json()),
                    ("ascii_grid", Json::from(ascii.as_str())),
                ]);
                if let Some(sr) = seed_rep {
                    out.set("seed_divergence", sr.to_json());
                }
                ((vdiff.canvas.width, vdiff.canvas.height, vdiff.canvas.rgba), out)
            },
            png_path,
            "sight_stream_diff",
            move |mut out, png_bytes, saved, warnings| {
                out.set("image", Json::obj([("path", saved.map_or(Json::Null, |p| Json::from(p.display().to_string())))]));
                if !warnings.is_empty() { out.set("warnings", Json::Arr(warnings)); }
                ToolOutput {
                    content: vec![
                        Content::Image { mime_type: "image/png".into(), data_base64: base64::encode(&png_bytes) },
                        Content::Text(out.to_string()),
                    ],
                    is_error: false,
                }
            },
        );
    }
}

fn channel_arc(stream: &SightStream, channel: &str) -> Option<Arc<Vec<u8>>> {
    if channel == "pbr" {
        (!stream.snapshot.pbr_rgba.is_empty()).then(|| Arc::clone(&stream.snapshot.pbr_rgba))
    } else {
        stream.snapshot.aovs.get(channel).filter(|b| !b.is_empty()).cloned()
    }
}

fn missing_channel_err(stream: &str, channel: &str) -> ToolOutput {
    ToolOutput::error(
        Json::obj([
            ("error", Json::from("missing_channel")),
            ("stream", Json::from(crate::bounds::echo(stream))),
            ("channel", Json::from(channel)),
            ("message", Json::from(format!("stream '{}' lacks required channel '{channel}'; reopen with channels including '{channel}'", crate::bounds::echo(stream)))),
        ]).to_string(),
    )
}

/// Combines a stream's `snapshot.numbers` and current-seq `last_audits` into one metric root for
/// [`diff_metric_tables`], so dotted paths resolve across both top-level and `audits.<preset>.*`.
pub(crate) fn stream_metrics_json(stream: &SightStream) -> Json {
    let mut root = match &stream.snapshot.numbers {
        Json::Obj(pairs) => Json::Obj(pairs.clone()),
        _ => Json::Obj(Vec::new()),
    };
    root.set("numbers", stream.snapshot.numbers.clone());
    let cur_seq = stream.snapshot.seq;
    let mut audits_obj = Json::Obj(Vec::new());
    let mut latest_metrics = None;
    for entry in stream.last_audits.iter().filter(|a| a.seq == cur_seq) {
        audits_obj.set(&entry.preset, entry.metrics.clone());
        latest_metrics = Some(&entry.metrics);
    }
    root.set("audits", audits_obj);
    if let Some(lm) = latest_metrics {
        root.set("last_audit", lm.clone());
        if let Json::Obj(pairs) = lm {
            for (k, v) in pairs {
                if root.get(k).is_none() {
                    root.set(k, v.clone());
                }
            }
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(s: &str) -> Json { Json::parse(s).unwrap() }

    #[test]
    fn parses_diff_rules_aliases_and_bounds() {
        let d = parse_stream_diff(&j(r#"{"action":"diff","name":"s_before","other":"s_after","channel":"geo_normals","gain":6,"expect_divergent":true,"extra_streams":["s_c","s_d"],"min_normal_angle_deg":12,"rules":[{"path":"audits.stripe_audit.baked_ao_max_jump","polarity":"lower_is_better","tolerance":0.05},{"path":"contrast","polarity":"target_range","min":0.2,"max":0.8}]}"#)).unwrap();
        assert_eq!((d.stream_a.as_str(), d.stream_b.as_str(), d.channel.as_str()), ("s_before", "s_after", "geo_normals"));
        assert!(d.expect_divergent && d.extra_streams.len() == 2 && d.rules.len() == 2);
        assert!(parse_stream_diff(&j(r#"{"action":"diff","stream_a":"a"}"#)).is_err());
        assert!(parse_stream_diff(&j(r#"{"action":"diff","stream_a":"a","stream_b":"b","channel":"bogus"}"#)).is_err());
        assert!(parse_stream_diff(&j(r#"{"action":"diff","stream_a":"a","stream_b":"b","gain":100}"#)).is_err());
        assert!(parse_stream_diff(&j(r#"{"action":"diff","stream_a":"a","stream_b":"b","extra_streams":["s1","s2","s3","s4","s5","s6","s7"]}"#)).is_err());
        assert!(parse_stream_diff(&j(r#"{"action":"diff","stream_a":"a","stream_b":"b","rules":[{"path":"x","polarity":"target_range","min":1.0}]}"#)).is_err());
    }
}
