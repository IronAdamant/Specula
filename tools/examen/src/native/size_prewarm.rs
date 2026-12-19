//! `size_prewarm_check`: verifies first captures at never-seen sizes prepare graph images ahead
//! without stalling the engine thread (ported from `scripts/size_prewarm_check.py`).
//!
//! Spawns a lit scene with shadows, bloom, SSAO, and FXAA, warms up at `320x180`, then captures
//! seven unseen sizes while `perf_capture` records 600 frames on the engine thread. Fails when:
//! - any image-heap block was allocated synchronously on the engine thread;
//! - `gpu.prepare_graph` exceeds `PREPARE_MAX_MS` (`6.0 ms`);
//! - zero `gpu.prewarm` slices ran;
//! - any `gpu.prewarm` slice exceeds `SLICE_MAX_MS` (`15.0 ms`);
//! - any `engine.stall` incident was recorded;
//! - any Vulkan validation error occurred at shutdown.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const SIZES: &[(u64, u64)] = &[
    (2048, 2048),
    (1920, 1200),
    (1600, 1000),
    (1366, 768),
    (1024, 1024),
    (777, 555),
    (2000, 1100),
];
/// A warm graph's prepare (compile check, pool lookups) is well under a millisecond; making a
/// 2048 x 2048 frame's images used to take 36-67 ms.
const PREPARE_MAX_MS: f64 = 6.0;
const SLICE_MAX_MS: f64 = 15.0;
const RECORDER_TIMEOUT: Duration = Duration::from_secs(60);

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn extract_image_heap(perf_frame: &Json) -> Option<Json> {
    at(perf_frame, "window.memory.image_heap")
        .or_else(|| at(perf_frame, "offscreen.memory.image_heap"))
        .filter(|j| !j.is_null())
        .cloned()
}

/// Per zone leaf name: `(calls, worst_call_ms, calls_ms)` over a `perf_capture` JSON document.
pub fn zones_in_capture_json(
    data: &Json,
    names: &[&str],
) -> BTreeMap<String, (u64, f64, Vec<f64>)> {
    let mut out: BTreeMap<String, (u64, f64, Vec<f64>)> = names
        .iter()
        .map(|n| ((*n).to_owned(), (0, 0.0, Vec::new())))
        .collect();
    if let Some(frames) = data.get("frames").and_then(Json::as_array) {
        for f in frames {
            if let Some(zones) = f.get("zones").and_then(Json::as_object) {
                for (_, rows) in zones {
                    if let Some(rows_arr) = rows.as_array() {
                        for row in rows_arr {
                            let Some(cols) = row.as_array() else {
                                continue;
                            };
                            let Some(path) = cols.first().and_then(Json::as_str) else {
                                continue;
                            };
                            let leaf = path.rsplit('/').next().unwrap_or(path);
                            if let Some(entry) = out.get_mut(leaf) {
                                let c = cols.get(1).and_then(Json::as_u64).unwrap_or(0);
                                let max_ms = cols.get(4).and_then(Json::as_f64).unwrap_or(0.0);
                                entry.0 += c;
                                if max_ms > entry.1 {
                                    entry.1 = max_ms;
                                }
                                entry.2.push(round2(max_ms));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

fn evaluate_prewarm_zones(
    prep: &(u64, f64, Vec<f64>),
    warm: &(u64, f64, Vec<f64>),
) -> Vec<String> {
    let mut fails = Vec::new();
    if prep.1 > PREPARE_MAX_MS {
        fails.push(format!(
            "a capture's own graph preparation took {:.1} ms (at most {PREPARE_MAX_MS}): its images were not prepared ahead",
            prep.1
        ));
    }
    if warm.0 == 0 {
        fails.push("no gpu.prewarm slice ran: new sizes were not prepared ahead".to_owned());
    }
    if warm.1 > SLICE_MAX_MS {
        fails.push(format!(
            "a prewarm slice took {:.1} ms (at most {SLICE_MAX_MS})",
            warm.1
        ));
    }
    fails
}

pub fn size_prewarm_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build -p specula", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let adapter = "integrated";
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let exe_name = exe
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let args = [
        "--adapter",
        adapter,
        "--captures",
        &captures_s,
        "--size",
        "1280x720",
    ];
    let port = cx.port;
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &out)?;
    let mut tally = Tally::new(cx);
    let mut report_pairs: Vec<(&str, Json)> = vec![
        ("adapter", Json::from(adapter)),
        ("exe", Json::from(exe_name)),
    ];
    let mut size_rows = Vec::new();
    let mut stall_rows = Vec::new();

    let work_res = (|| -> Result<(), String> {
        let mut mcp = engine.mcp("size-prewarm")?;
        mcp.hello("size-prewarm", "builder", None)?;
        let gpu = text(&mcp.json("engine_info", empty_obj())?, "gpu.name")
            .unwrap_or("unknown")
            .to_owned();
        tally.cx.say(format!("gpu: {gpu}"));
        report_pairs.push(("gpu", Json::from(gpu)));

        mcp.call(
            "world_env",
            Json::obj([
                ("shadow", Json::obj([("enabled", Json::Bool(true)), ("distance", Json::Num(60.0))])),
                ("bloom", Json::obj([("enabled", Json::Bool(true))])),
                ("ssao", Json::obj([("enabled", Json::Bool(true))])),
                ("fxaa", Json::Bool(true)),
                ("sun_direction", vec3([0.4, 0.6, 0.5])),
                ("ambient_intensity", Json::Num(1.2)),
            ]),
        )?;
        mcp.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("ground")),
                ("position", vec3([0.0, -0.5, 0.0])),
                ("scale", vec3([30.0, 1.0, 30.0])),
                ("color", Json::from("#3a4150")),
            ]),
        )?;
        for i in 0..24 {
            let x = -6.0 + (i % 6) as f64 * 2.4;
            let y = 0.5 + (i / 6) as f64 * 0.2;
            let z = -3.0 + (i / 6) as f64 * 2.0;
            mcp.call(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("stone{i}"))),
                    ("position", vec3([x, y, z])),
                    ("color", Json::from("#8c96a3")),
                ]),
            )?;
        }
        mcp.call(
            "window_view",
            Json::obj([
                ("eye", vec3([0.0, 6.0, 12.0])),
                ("target", vec3([0.0, 0.5, 0.0])),
            ]),
        )?;
        // Warm pipelines and the 320 x 180 graph.
        mcp.frame(Json::obj([
            ("width", Json::Num(320.0)),
            ("height", Json::Num(180.0)),
            ("eye", vec3([0.0, 6.0, 12.0])),
            ("target", vec3([0.0, 0.5, 0.0])),
        ]))?;
        thread::sleep(Duration::from_secs(1));

        let heap_before = mcp
            .json("perf_frame", empty_obj())
            .ok()
            .and_then(|p| extract_image_heap(&p));

        let (tx, rx) = mpsc::channel::<Result<Json, String>>();
        let rec_thread = thread::spawn(move || {
            let r = (|| -> Result<Json, String> {
                let mut perf =
                    Mcp::connect(&url_for(port), "size-prewarm-perf", true, Some("all"))?;
                let out = perf.json(
                    "perf_capture",
                    Json::obj([
                        ("frames", Json::Num(600.0)),
                        ("trace", Json::Bool(false)),
                        ("label", Json::from("sizes")),
                    ]),
                )?;
                perf.close();
                Ok(out)
            })();
            let _ = tx.send(r);
        });

        thread::sleep(Duration::from_millis(300));
        for &(w, h) in SIZES {
            let t0 = Instant::now();
            let pkt = mcp.frame(Json::obj([
                ("width", Json::Num(w as f64)),
                ("height", Json::Num(h as f64)),
                ("eye", vec3([0.0, 6.0, 12.0])),
                ("target", vec3([0.0, 0.5, 0.0])),
            ]))?;
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let prepare_ms = at(&pkt, "perf.prepare_ms").cloned().unwrap_or(Json::Null);
            size_rows.push(Json::obj([
                ("size", Json::arr([Json::from(w), Json::from(h)])),
                ("call_ms", Json::Num(round1(ms))),
                ("prepare_ms", prepare_ms),
            ]));
            tally.cx.say(format!("  {w}x{h}: call {ms:.1} ms"));
        }

        let cap = match rx.recv_timeout(RECORDER_TIMEOUT) {
            Ok(Ok(j)) => j,
            Ok(Err(e)) => {
                tally.cx.say(format!("perf_capture error: {e}"));
                empty_obj()
            }
            Err(_) => {
                tally.cx.say("perf_capture timed out");
                empty_obj()
            }
        };
        let _ = rec_thread.join();

        let heap_after = mcp
            .json("perf_frame", empty_obj())
            .ok()
            .and_then(|p| extract_image_heap(&p));
        report_pairs.push((
            "image_heap",
            Json::obj([
                ("before", heap_before.clone().unwrap_or(Json::Null)),
                ("after", heap_after.clone().unwrap_or(Json::Null)),
            ]),
        ));
        if let (Some(hb), Some(ha)) = (heap_before, heap_after) {
            let sync_delta = ha.get("sync_blocks").and_then(Json::as_i64).unwrap_or(0)
                - hb.get("sync_blocks").and_then(Json::as_i64).unwrap_or(0);
            let grown_delta = ha.get("grown_ahead").and_then(Json::as_i64).unwrap_or(0)
                - hb.get("grown_ahead").and_then(Json::as_i64).unwrap_or(0);
            let deferred_delta = ha.get("deferred").and_then(Json::as_i64).unwrap_or(0)
                - hb.get("deferred").and_then(Json::as_i64).unwrap_or(0);
            let waits_delta = ha.get("growth_waits").and_then(Json::as_i64).unwrap_or(0)
                - hb.get("growth_waits").and_then(Json::as_i64).unwrap_or(0);
            tally.cx.say(format!(
                "image heap: {} blocks, {grown_delta} grown ahead, {deferred_delta} deferred, {waits_delta} growth waits, {sync_delta} on the engine thread",
                ha.get("blocks").and_then(Json::as_i64).unwrap_or(0)
            ));
            tally.check(
                sync_delta <= 0,
                format!("{sync_delta} image heap block(s) were allocated on the engine thread during the new sizes"),
            );
        } else {
            tally.cx.say("image heap: not reported by this build");
        }

        if let Some(cap_path) = text(&cap, "path") {
            let raw = std::fs::read_to_string(cap_path)
                .map_err(|e| format!("{cap_path}: {e}"))?;
            let data = Json::parse(&raw).map_err(|e| format!("{cap_path}: {e}"))?;
            let z = zones_in_capture_json(&data, &["gpu.prepare_graph", "gpu.prewarm"]);
            let prep = z
                .get("gpu.prepare_graph")
                .cloned()
                .unwrap_or((0, 0.0, Vec::new()));
            let warm = z
                .get("gpu.prewarm")
                .cloned()
                .unwrap_or((0, 0.0, Vec::new()));
            let prep_preview = Json::arr(prep.2.iter().take(64).map(|v| Json::Num(*v)));
            let warm_preview = Json::arr(warm.2.iter().take(64).map(|v| Json::Num(*v)));
            report_pairs.push((
                "prepare_graph",
                Json::obj([
                    ("calls", Json::from(prep.0)),
                    ("worst_ms", Json::Num(round2(prep.1))),
                    ("calls_ms", prep_preview),
                ]),
            ));
            report_pairs.push((
                "prewarm",
                Json::obj([
                    ("calls", Json::from(warm.0)),
                    ("worst_ms", Json::Num(round2(warm.1))),
                    ("calls_ms", warm_preview),
                ]),
            ));
            tally.cx.say(format!(
                "gpu.prepare_graph: {} calls, worst {:.2} ms; gpu.prewarm: {} slices, worst {:.2} ms",
                prep.0, prep.1, warm.0, warm.1
            ));
            let zfails = evaluate_prewarm_zones(&prep, &warm);
            if zfails.is_empty() {
                tally.check(true, "prepare_graph and prewarm slices stayed within budget");
            } else {
                for f in zfails {
                    tally.check(false, f);
                }
            }
        } else {
            tally.check(false, format!("perf_capture gave no file: {cap}"));
        }

        let inc_doc = mcp.json(
            "trace_incidents",
            Json::obj([
                ("code", Json::from("engine.stall")),
                ("limit", Json::Num(50.0)),
            ]),
        )?;
        let incidents = inc_doc
            .get("incidents")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        for s in &incidents {
            let sid = s.get("id").cloned().unwrap_or(Json::Null);
            let d = mcp.json("trace_incident", Json::obj([("id", sid)]))?;
            let summary = text(s, "summary").unwrap_or("?").to_owned();
            let peak_ms = d.get("peak_ms").cloned().unwrap_or(Json::Null);
            let zone = at(&d, "evidence.zone").cloned().unwrap_or(Json::Null);
            tally.check(
                false,
                format!("engine stall: {summary} (peak {peak_ms} ms, zone {zone})"),
            );
            stall_rows.push(Json::obj([
                ("summary", Json::from(summary)),
                ("peak_ms", peak_ms),
                ("zone", zone),
            ]));
        }
        if incidents.is_empty() {
            tally.check(true, "zero engine.stall incidents");
        }
        mcp.close();
        Ok(())
    })();

    let (_, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    report_pairs.push(("sizes", Json::arr(size_rows)));
    report_pairs.push(("stalls", Json::arr(stall_rows)));
    report_pairs.push((
        "validation_errors",
        val_errors.map_or(Json::Null, |n| Json::Num(n as f64)),
    ));
    tally.check(
        matches!(val_errors, None | Some(0)),
        format!("validation errors at shutdown: {val_errors:?}"),
    );
    report_pairs.push((
        "failures",
        Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))),
    ));
    let report = Json::obj(report_pairs);
    let report_path = out.join("report.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.cx.say(format!("report: {}", report_path.display()));
    work_res?;
    tally.finish("size_prewarm: new sizes are prepared ahead, no capture stalls".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_prepare_and_prewarm_zones_from_capture() {
        let data = Json::obj([(
            "frames",
            Json::arr([Json::obj([(
                "zones",
                Json::obj([(
                    "main",
                    Json::arr([
                        Json::arr([Json::from("frame/gpu.prepare_graph"), Json::Num(1.0), Json::Num(2.0), Json::Num(2.0), Json::Num(2.126)]),
                        Json::arr([Json::from("frame/gpu.prewarm"), Json::Num(3.0), Json::Num(8.0), Json::Num(8.0), Json::Num(4.5)]),
                    ]),
                )]),
            )])]),
        )]);
        let z = zones_in_capture_json(&data, &["gpu.prepare_graph", "gpu.prewarm"]);
        let prep = &z["gpu.prepare_graph"];
        let warm = &z["gpu.prewarm"];
        assert_eq!(prep.0, 1);
        assert!((prep.1 - 2.126).abs() < 1e-9);
        assert_eq!(prep.2, vec![2.13]);
        assert_eq!(warm.0, 3);
        assert_eq!(warm.2, vec![4.5]);
    }

    #[test]
    fn extracts_image_heap_from_window_or_offscreen() {
        let win = Json::parse(r#"{"window":{"memory":{"image_heap":{"blocks":2}}}}"#).unwrap();
        assert_eq!(
            extract_image_heap(&win).and_then(|j| j.get("blocks").and_then(Json::as_u64)),
            Some(2)
        );
        let off = Json::parse(r#"{"offscreen":{"memory":{"image_heap":{"blocks":4}}}}"#).unwrap();
        assert_eq!(
            extract_image_heap(&off).and_then(|j| j.get("blocks").and_then(Json::as_u64)),
            Some(4)
        );
        let none = Json::parse(r#"{"window":{"memory":{}}}"#).unwrap();
        assert!(extract_image_heap(&none).is_none());
    }

    #[test]
    fn evaluates_prewarm_zone_thresholds() {
        assert!(evaluate_prewarm_zones(&(2, 1.5, vec![]), &(4, 8.0, vec![])).is_empty());
        let errs = evaluate_prewarm_zones(&(1, 9.0, vec![]), &(0, 20.0, vec![]));
        assert_eq!(errs.len(), 3);
        assert!(errs[0].contains("graph preparation took 9.0 ms"));
        assert!(errs[1].contains("no gpu.prewarm slice ran"));
        assert!(errs[2].contains("prewarm slice took 20.0 ms"));
    }
}
