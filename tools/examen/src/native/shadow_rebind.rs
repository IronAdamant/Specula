//! `shadow_rebind_check`: verifies captures and filmstrips keep the window's shadow map (ported
//! from `scripts/shadow_rebind_check.py`).
//!
//! Spawns a moonlit scene with a ground plane, 6 stones, and an animated shambler recipe in a
//! windowed `specula` (release, integrated GPU). For each shadow resolution (`4096`, `2048`),
//! runs 6 rounds of `anim_filmstrip` + `sight_frame` while `perf_capture` records 600 window
//! frames. Fails if `gpu.shadow_rebind_wait` ran at all during captures or if validation errors
//! occurred at shutdown.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, url_for, Mcp, ProcEngine, Tally};
use super::{text, Cx};
use crate::run::root;

const ZONE: &str = "gpu.shadow_rebind_wait";
const RESOLUTIONS: &[u64] = &[4096, 2048];
const ROUNDS: usize = 6;
const RECORDER_TIMEOUT: Duration = Duration::from_secs(120);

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

fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut s = values.to_vec();
    s.sort_by(f64::total_cmp);
    let mid = s.len() / 2;
    if s.len() % 2 == 1 {
        s[mid]
    } else {
        (s[mid - 1] + s[mid]) * 0.5
    }
}

/// Counts `(calls, total_ms, worst_call_ms, frames_with_a_wait)` of `zone` in a `perf_capture`.
pub fn zone_in_capture_json(data: &Json, zone: &str) -> (u64, f64, f64, usize) {
    let mut calls = 0u64;
    let mut total = 0.0_f64;
    let mut worst = 0.0_f64;
    let mut frames_hit = 0usize;
    if let Some(frames) = data.get("frames").and_then(Json::as_array) {
        for f in frames {
            let mut hit = false;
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
                            if path.rsplit('/').next().unwrap_or(path) == zone {
                                let c = cols.get(1).and_then(Json::as_u64).unwrap_or(0);
                                let ms = cols.get(2).and_then(Json::as_f64).unwrap_or(0.0);
                                let max_ms = cols.get(4).and_then(Json::as_f64).unwrap_or(0.0);
                                calls += c;
                                total += ms;
                                if max_ms > worst {
                                    worst = max_ms;
                                }
                                hit = true;
                            }
                        }
                    }
                }
            }
            if hit {
                frames_hit += 1;
            }
        }
    }
    (calls, total, worst, frames_hit)
}

pub fn shadow_rebind_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p specula",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let adapter = "integrated";
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let assets_s = root()
        .join("games")
        .join("sepulcra")
        .join("assets")
        .to_string_lossy()
        .into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--adapter",
        adapter,
        "--captures",
        &captures_s,
        "--assets",
        &assets_s,
        "--size",
        "1280x720",
    ];
    let port = cx.port;
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &out)?;
    let mut tally = Tally::new(cx);
    let mut report_pairs: Vec<(&str, Json)> = vec![("adapter", Json::from(adapter))];
    let mut runs = Vec::new();

    let work_res = (|| -> Result<(), String> {
        let mut mcp = engine.mcp("shadow-rebind")?;
        mcp.hello("shadow-rebind", "builder", None)?;
        let gpu = text(&mcp.json("engine_info", empty_obj())?, "gpu.name")
            .unwrap_or("unknown")
            .to_owned();
        tally.cx.say(format!("gpu: {gpu}"));
        report_pairs.push(("gpu", Json::from(gpu)));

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
        for i in 0..6 {
            mcp.call(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("stone{i}"))),
                    ("position", vec3([-5.0 + 2.0 * i as f64, 0.5, -2.0])),
                    ("color", Json::from("#8c96a3")),
                ]),
            )?;
        }
        mcp.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("name", Json::from("shambler")),
                ("recipe", Json::from("recipes/shambler.json")),
                ("position", vec3([0.0, 0.0, 1.0])),
                ("anim", Json::obj([("clip", Json::from("walk"))])),
            ]),
        )?;
        mcp.call(
            "window_view",
            Json::obj([
                ("eye", vec3([0.0, 5.0, 10.0])),
                ("target", vec3([0.0, 0.8, 0.0])),
            ]),
        )?;

        for &res in RESOLUTIONS {
            mcp.call(
                "world_env",
                Json::obj([
                    (
                        "shadow",
                        Json::obj([
                            ("enabled", Json::Bool(true)),
                            ("distance", Json::Num(60.0)),
                            ("resolution", Json::Num(res as f64)),
                            ("softness", Json::Num(1.5)),
                        ]),
                    ),
                    ("sun_direction", vec3([0.4, 0.6, 0.5])),
                    ("ambient_intensity", Json::Num(1.5)),
                ]),
            )?;
            // Let the window settle on the new shadow map (one rebind from the settings change).
            thread::sleep(Duration::from_secs(1));

            let (tx, rx) = mpsc::channel::<Result<Json, String>>();
            let label = format!("shadow{res}");
            let rec_thread = thread::spawn(move || {
                let r = (|| -> Result<Json, String> {
                    let mut perf =
                        Mcp::connect(&url_for(port), "shadow-rebind-perf", true, Some("all"))?;
                    let out = perf.json(
                        "perf_capture",
                        Json::obj([
                            ("frames", Json::Num(600.0)),
                            ("trace", Json::Bool(false)),
                            ("label", Json::from(label)),
                        ]),
                    )?;
                    perf.close();
                    Ok(out)
                })();
                let _ = tx.send(r);
            });

            let mut film_ms = Vec::with_capacity(ROUNDS);
            let mut frame_ms = Vec::with_capacity(ROUNDS);
            thread::sleep(Duration::from_millis(300));
            for _ in 0..ROUNDS {
                let t0 = Instant::now();
                mcp.call(
                    "anim_filmstrip",
                    Json::obj([
                        ("recipe", Json::from("recipes/shambler.json")),
                        ("rows", Json::arr([Json::obj([("clip", Json::from("walk"))])])),
                        ("frames", Json::Num(4.0)),
                        ("tile", Json::Num(96.0)),
                    ]),
                )?;
                film_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

                let t1 = Instant::now();
                mcp.frame(Json::obj([
                    ("width", Json::Num(320.0)),
                    ("height", Json::Num(180.0)),
                ]))?;
                frame_ms.push(t1.elapsed().as_secs_f64() * 1000.0);
                thread::sleep(Duration::from_millis(150));
            }

            let cap = rx
                .recv_timeout(RECORDER_TIMEOUT)
                .map_err(|_| format!("shadow {res}: perf_capture timed out"))??;
            let _ = rec_thread.join();
            let cap_path = text(&cap, "path")
                .ok_or_else(|| format!("shadow {res}: perf_capture missing path: {cap}"))?;
            let raw = std::fs::read_to_string(cap_path)
                .map_err(|e| format!("{cap_path}: {e}"))?;
            let data = Json::parse(&raw).map_err(|e| format!("{cap_path}: {e}"))?;
            let (calls, total, worst, hit) = zone_in_capture_json(&data, ZONE);
            let cap_name = std::path::Path::new(cap_path)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let frames_stats = cap.get("frame_ms").cloned().unwrap_or_else(empty_obj);
            let run = Json::obj([
                ("resolution", Json::from(res)),
                (
                    "filmstrip_ms",
                    Json::arr(film_ms.iter().map(|v| Json::Num(round1(*v)))),
                ),
                (
                    "sight_frame_ms",
                    Json::arr(frame_ms.iter().map(|v| Json::Num(round1(*v)))),
                ),
                ("rebind_waits", Json::from(calls)),
                ("rebind_wait_ms", Json::Num(round2(total))),
                ("rebind_worst_ms", Json::Num(round2(worst))),
                ("frames_with_a_wait", Json::from(hit)),
                (
                    "window_frames",
                    cap.get("frames").cloned().unwrap_or(Json::Null),
                ),
                ("window_frame_ms", frames_stats.clone()),
                ("capture_file", Json::from(cap_name)),
            ]);
            runs.push(run);
            tally.cx.say(format!(
                "shadow {res}: filmstrip median {:.1} ms, sight_frame median {:.1} ms, rebind waits {calls} ({:.2} ms), window frame ms {frames_stats}",
                median(&film_ms),
                median(&frame_ms),
                total
            ));
            tally.check(
                calls == 0,
                format!(
                    "shadow {res}: {calls} shadow-map rebinds ({:.2} ms of waiting for the GPU) during captures",
                    total
                ),
            );
        }
        mcp.close();
        Ok(())
    })();

    let (_, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    report_pairs.push(("runs", Json::arr(runs)));
    report_pairs.push((
        "validation_errors",
        val_errors.map_or(Json::Null, |n| Json::Num(n as f64)),
    ));
    tally.check(
        val_errors == Some(0),
        format!("validation errors at shutdown: {val_errors:?}"),
    );
    report_pairs.push((
        "failures",
        Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))),
    ));
    let report = Json::obj(report_pairs);
    let report_path = out.join("shadow_rebind_check.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.cx.say(format!("report: {}", report_path.display()));
    work_res?;
    tally.finish("shadow_rebind: captures keep the window's shadow map".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_zone_hits_and_frames_with_a_wait() {
        let data = Json::obj([(
            "frames",
            Json::arr([
                Json::obj([(
                    "zones",
                    Json::obj([(
                        "main",
                        Json::arr([
                            Json::arr([Json::from("frame/gpu.shadow_rebind_wait"), Json::Num(1.0), Json::Num(3.5), Json::Num(3.5), Json::Num(3.5)]),
                            Json::arr([Json::from("other/gpu.shadow_rebind_wait"), Json::Num(2.0), Json::Num(5.0), Json::Num(2.5), Json::Num(4.2)]),
                        ]),
                    )]),
                )]),
                Json::obj([(
                    "zones",
                    Json::obj([(
                        "main",
                        Json::arr([
                            Json::arr([Json::from("frame/unrelated"), Json::Num(1.0), Json::Num(1.0), Json::Num(1.0), Json::Num(1.0)]),
                        ]),
                    )]),
                )]),
            ]),
        )]);
        let (calls, total, worst, hit) = zone_in_capture_json(&data, ZONE);
        assert_eq!(calls, 3);
        assert!((total - 8.5).abs() < 1e-9);
        assert!((worst - 4.2).abs() < 1e-9);
        assert_eq!(hit, 1);
    }

    #[test]
    fn computes_median_for_odd_and_even_slices() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
    }
}
