//! `stream_check`: streaming and HLOD check (M3 "Async streaming with per-frame budgets, plus
//! HLOD"; `docs/design/STREAMING.md`), ported from `scripts/stream_check.py`.
//!
//! Builds a large graveyard world over MCP (procedural models across a 24 x 24 grid of 32 m cells
//! whose meshes do not fit the streaming memory budget at once), then on the integrated GPU:
//!
//! 1. **Loading.** Records back-to-back `perf_capture` frames while spawns build and stream in;
//!    streaming stays inside its upload budget outside driver command recording calls.
//! 2. **Flight.** `stream_fly` flies the window camera across the world: checks traversal stutter,
//!    upload ms p99, `frame/stream` p99, evictions under `memory_mb`, and resident memory ceiling.
//! 3. **Captures.** Near, mid and far views with their packets (far draws HLOD proxies; near waited
//!    for everything it shows).
//! 4. **HLOD.** Compares draw calls, submitted draws and image diff with HLOD on vs off from a high
//!    vantage point (halves draws, no popping).
//! 5. **Streaming off comparison.** Switches streaming off and flies the same path to compare p99.
//! 6. **Determinism.** Compares the world hash against a second headless engine with streaming off.
//! 7. **Sepulcra dogfood.** Runs two Sepulcra instances (seed 7) — windowed streaming on vs
//!    headless streaming off — and verifies tick-identical traces via `desync_compare`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use specula_core::hash::hash_str;
use specula_core::rng::Rng;
use specula_core::Json;

use super::mcp::{exe_path, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const CELL: f64 = 32.0;
const DEFAULT_ADAPTER: &str = "integrated";
const DEFAULT_CELLS: usize = 24;
const DEFAULT_SPEED: f64 = 25.0;
const DEFAULT_UPLOAD_MS: f64 = 2.0;
const DEFAULT_SEPULCRA_TICKS: u64 = 120;
const BATCH_CHUNK: usize = 1000;
const BUILD_SEED: u64 = 11;

/// Streaming's calls into the Vulkan driver that only record commands. On the Intel iGPU's
/// Windows driver they sometimes stall while a big world loads; frames whose overrun lies wholly
/// inside them are reported apart (`over_budget_in_driver_recording`).
const DRIVER_RECORDING: &[&str] = &["vk.reset_pool", "vk.begin_cb", "vk.reset_cb", "vk.record"];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn round_n(v: f64, places: i32) -> f64 {
    let f = 10_f64.powi(places);
    (v * f).round() / f
}

fn default_memory_mb(cells: usize) -> f64 {
    if cells <= 12 {
        96.0
    } else {
        128.0
    }
}

fn assets_dir() -> PathBuf {
    root().join("games").join("sepulcra").join("assets")
}

fn rng_uniform(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * f64::from(rng.f32())
}

/// Generates the deterministic graveyard spawns for a `cells x cells` grid of 32 m cells.
pub fn build_ops(cells: usize, seed: u64) -> Vec<Json> {
    let mut rng = Rng::named(seed, "stream_check");
    let half = (cells as f64) * CELL / 2.0;
    let mut ops = vec![Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("cube")),
        ("name", Json::from("ground")),
        ("position", vec3([0.0, -0.5, 0.0])),
        (
            "scale",
            vec3([(cells as f64) * CELL, 1.0, (cells as f64) * CELL]),
        ),
        ("color", Json::from("#2c2a26")),
    ])];
    let mut n: usize = 0;

    let mut push_model = |ops: &mut Vec<Json>,
                          recipe: &str,
                          x: f64,
                          z: f64,
                          mseed: u64,
                          params: Option<Json>,
                          yaw: f64,
                          scale: f64,
                          color: Option<&str>| {
        n += 1;
        let mut pairs = vec![
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("recipe", Json::from(format!("recipes/{recipe}.json"))),
            ("seed", Json::Num(mseed as f64)),
            ("name", Json::from(format!("{recipe}_{n}"))),
            ("position", vec3([round_n(x, 2), 0.0, round_n(z, 2)])),
            ("rotation_deg", vec3([0.0, round_n(yaw, 1), 0.0])),
            ("scale", Json::Num(scale)),
        ];
        if let Some(p) = params {
            pairs.push(("params", p));
        }
        if let Some(c) = color {
            pairs.push(("color", Json::from(c)));
        }
        ops.push(Json::obj(pairs));
    };

    let pillar_choices = ["rune_pillar", "warding_stone", "sky_obelisk"];
    let tomb_colors = ["#ffffff", "#e8e2d6", "#d6dce8"];

    for cx in 0..cells {
        for cz in 0..cells {
            let x0 = (cx as f64) * CELL - half;
            let z0 = (cz as f64) * CELL - half;
            let cell_seed = (cx * 1000 + cz) as u64;
            let pos = |r: &mut Rng| {
                (
                    x0 + rng_uniform(r, 2.0, CELL - 2.0),
                    z0 + rng_uniform(r, 2.0, CELL - 2.0),
                )
            };
            if f64::from(rng.f32()) < 0.3 {
                let (x, z) = pos(&mut rng);
                let height = rng.range_i32(6, 9);
                let yaw = rng_uniform(&mut rng, 0.0, 360.0);
                push_model(
                    &mut ops,
                    "slab_cliff",
                    x,
                    z,
                    1000 + cell_seed,
                    Some(Json::obj([("height", Json::Num(f64::from(height)))])),
                    yaw,
                    0.5,
                    None,
                );
            }
            for k in 0..2u64 {
                let (x, z) = pos(&mut rng);
                let recipe = pillar_choices[rng.below(pillar_choices.len() as u32) as usize];
                let tier = rng.range_i32(1, 3);
                let yaw = rng_uniform(&mut rng, 0.0, 360.0);
                push_model(
                    &mut ops,
                    recipe,
                    x,
                    z,
                    2000 + cell_seed * 2 + k,
                    Some(Json::obj([("tier", Json::Num(f64::from(tier)))])),
                    yaw,
                    1.0,
                    None,
                );
            }
            let tombs = [3000 + cell_seed * 2, 3001 + cell_seed * 2];
            for k in 0..7usize {
                let (x, z) = pos(&mut rng);
                let tilt = round_n(rng_uniform(&mut rng, -1.0, 1.0), 2);
                let yaw = rng_uniform(&mut rng, -20.0, 20.0);
                let color = tomb_colors[rng.below(tomb_colors.len() as u32) as usize];
                push_model(
                    &mut ops,
                    "tombstone",
                    x,
                    z,
                    tombs[k % 2],
                    Some(Json::obj([("tilt", Json::Num(tilt))])),
                    yaw,
                    1.0,
                    Some(color),
                );
            }
            let (fx, fz) = pos(&mut rng);
            for k in 0..3 {
                push_model(
                    &mut ops,
                    "graveyard_fence",
                    fx + f64::from(2 * k),
                    fz,
                    4000 + cell_seed,
                    None,
                    0.0,
                    1.0,
                    None,
                );
            }
            let (wx, wz) = pos(&mut rng);
            for k in 0..2 {
                push_model(
                    &mut ops,
                    "wall_segment",
                    wx + f64::from(2 * k),
                    wz,
                    5000 + (cell_seed % 37),
                    None,
                    0.0,
                    1.0,
                    None,
                );
            }
            if f64::from(rng.f32()) < 0.15 {
                let (x, z) = pos(&mut rng);
                push_model(
                    &mut ops,
                    "brazier_cairn",
                    x,
                    z,
                    6000 + cell_seed,
                    Some(Json::obj([("tier", Json::Num(1.0))])),
                    0.0,
                    1.0,
                    None,
                );
            }
        }
    }
    ops
}

/// Three-point flight path crossing the world diagonally.
pub fn fly_path(cells: usize, height: f64) -> Vec<[f64; 3]> {
    let w = (cells as f64) * CELL;
    vec![
        [-0.42 * w, height, -0.42 * w],
        [0.0, height + 6.0, -0.1 * w],
        [0.42 * w, height, 0.42 * w],
    ]
}

fn fly_path_json(path: &[[f64; 3]]) -> Json {
    Json::arr(path.iter().copied().map(vec3))
}

/// Sums total time (index 2) of all main-thread zones named exactly `name`.
pub fn zone_ms(frame: &Json, name: &str) -> f64 {
    at(frame, "zones.main")
        .and_then(Json::as_array)
        .map(|zones| {
            zones
                .iter()
                .filter(|z| z.as_array().and_then(|a| a.first()).and_then(Json::as_str) == Some(name))
                .filter_map(|z| z.as_array().and_then(|a| a.get(2)).and_then(Json::as_f64))
                .sum()
        })
        .unwrap_or(0.0)
}

/// Sums total time (index 2) of `frame/stream/*` driver command-recording zones.
pub fn driver_ms(frame: &Json) -> f64 {
    at(frame, "zones.main")
        .and_then(Json::as_array)
        .map(|zones| {
            zones
                .iter()
                .filter(|z| {
                    let Some(zname) = z.as_array().and_then(|a| a.first()).and_then(Json::as_str)
                    else {
                        return false;
                    };
                    if !zname.starts_with("frame/stream/") {
                        return false;
                    }
                    let tail = zname.rsplit('/').next().unwrap_or(zname);
                    DRIVER_RECORDING.contains(&tail)
                })
                .filter_map(|z| z.as_array().and_then(|a| a.get(2)).and_then(Json::as_f64))
                .sum()
        })
        .unwrap_or(0.0)
}

fn pick_quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((q * ((sorted.len() - 1) as f64)).round() as usize).min(sorted.len() - 1);
    round_n(sorted[idx], 3)
}

/// Analyzes frame records loaded from one or more `perf_capture` JSON files.
pub fn analyze_frame_slice(frames: &[Json], budget_ms: f64, upload_ms: f64) -> Json {
    if frames.is_empty() {
        return Json::obj([("frames", Json::Num(0.0))]);
    }
    let mut dts: Vec<f64> = frames
        .iter()
        .filter_map(|f| f.get("dt_ms").and_then(Json::as_f64))
        .collect();
    dts.sort_by(|a, b| a.total_cmp(b));
    let over_thresh = budget_ms * 1.5;
    let over: Vec<&Json> = frames
        .iter()
        .filter(|f| f.get("dt_ms").and_then(Json::as_f64).unwrap_or(0.0) > over_thresh)
        .collect();

    let mut over_sorted = over.clone();
    over_sorted.sort_by(|a, b| {
        let da = a.get("dt_ms").and_then(Json::as_f64).unwrap_or(0.0);
        let db = b.get("dt_ms").and_then(Json::as_f64).unwrap_or(0.0);
        db.total_cmp(&da)
    });
    let worst: Vec<Json> = over_sorted
        .iter()
        .take(6)
        .map(|f| {
            let mut self_zones: Vec<(&str, f64)> = at(f, "zones.main")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|z| {
                            let a = z.as_array()?;
                            Some((a.first()?.as_str()?, a.get(3)?.as_f64()?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            self_zones.sort_by(|a, b| b.1.total_cmp(&a.1));
            let top = Json::arr(self_zones.into_iter().take(3).map(|(name, ms)| {
                Json::arr([Json::from(name), Json::Num(round_n(ms, 2))])
            }));
            Json::obj([
                (
                    "frame_ms",
                    Json::Num(round_n(
                        f.get("dt_ms").and_then(Json::as_f64).unwrap_or(0.0),
                        2,
                    )),
                ),
                ("stream_ms", Json::Num(round_n(zone_ms(f, "frame/stream"), 2))),
                ("top_self_zones", top),
            ])
        })
        .collect();

    let mut stream: Vec<f64> = frames.iter().map(|f| zone_ms(f, "frame/stream")).collect();
    stream.sort_by(|a, b| a.total_cmp(b));

    let double_upload = upload_ms * 2.0;
    let over_from_streaming = over
        .iter()
        .filter(|f| zone_ms(f, "frame/stream") - driver_ms(f) > double_upload)
        .count();
    let over_in_driver = over
        .iter()
        .filter(|f| {
            let s = zone_ms(f, "frame/stream");
            let d = driver_ms(f);
            s > double_upload && s - d <= double_upload
        })
        .count();
    let driver_max = frames
        .iter()
        .map(driver_ms)
        .fold(0.0_f64, f64::max);
    let over_by_less = over
        .iter()
        .filter(|f| f.get("dt_ms").and_then(Json::as_f64).unwrap_or(0.0) - zone_ms(f, "frame/stream") <= over_thresh)
        .count();
    let stream_overruns = frames
        .iter()
        .filter(|f| zone_ms(f, "frame/stream") > double_upload)
        .count();
    let over_from_requests = over
        .iter()
        .filter(|f| zone_ms(f, "requests") > budget_ms)
        .count();

    Json::obj([
        ("frames", Json::Num(frames.len() as f64)),
        ("p50", Json::Num(pick_quantile(&dts, 0.5))),
        ("p95", Json::Num(pick_quantile(&dts, 0.95))),
        ("p99", Json::Num(pick_quantile(&dts, 0.99))),
        ("max", Json::Num(dts.last().copied().map(|v| round_n(v, 3)).unwrap_or(0.0))),
        ("over_budget", Json::Num(over.len() as f64)),
        ("over_budget_from_streaming", Json::Num(over_from_streaming as f64)),
        ("over_budget_in_driver_recording", Json::Num(over_in_driver as f64)),
        ("driver_recording_ms_max", Json::Num(round_n(driver_max, 3))),
        ("over_budget_by_less_than_streaming", Json::Num(over_by_less as f64)),
        ("stream_overruns", Json::Num(stream_overruns as f64)),
        ("over_budget_from_requests", Json::Num(over_from_requests as f64)),
        (
            "stream_ms_max",
            Json::Num(stream.last().copied().map(|v| round_n(v, 3)).unwrap_or(0.0)),
        ),
        ("stream_ms_p99", Json::Num(pick_quantile(&stream, 0.99))),
        ("worst", Json::arr(worst)),
    ])
}

fn analyze_frames(paths: &[String], budget_ms: f64, upload_ms: f64) -> Result<Json, String> {
    let mut frames = Vec::new();
    for p in paths {
        let raw = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
        let doc = Json::parse(&raw).map_err(|e| format!("{p}: {e}"))?;
        if let Some(arr) = doc.get("frames").and_then(Json::as_array) {
            frames.extend(arr.iter().cloned());
        }
    }
    Ok(analyze_frame_slice(&frames, budget_ms, upload_ms))
}

fn perf_toml(out: &Path, streaming_lines: &[String]) -> Result<PathBuf, String> {
    let base_path = root().join("perf.example.toml");
    let base = std::fs::read_to_string(&base_path)
        .map_err(|e| format!("{}: {e}", base_path.display()))?;
    let joined = streaming_lines.join("\n");
    let id = hash_str(&joined) % 10_000;
    let path = out.join(format!("perf_{id}.toml"));
    let body = format!("{base}\n[streaming]\n{joined}\n");
    std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Copies `src_path` into `mcp`'s captures folder and returns the relative file name.
fn share_file(mcp: &mut Mcp, src_path: &Path) -> Result<String, String> {
    let info = mcp.json(
        "engine_info",
        Json::obj([("response_format", Json::from("detailed"))]),
    )?;
    let captures = PathBuf::from(
        text(&info, "captures")
            .ok_or_else(|| format!("engine_info missing captures path: {info}"))?,
    );
    std::fs::create_dir_all(&captures).map_err(|e| format!("{}: {e}", captures.display()))?;
    let src_canon = std::fs::canonicalize(src_path).unwrap_or_else(|_| src_path.to_path_buf());
    let cap_canon = std::fs::canonicalize(&captures).unwrap_or_else(|_| captures.clone());
    let fname = src_path
        .file_name()
        .ok_or_else(|| format!("path has no file name: {}", src_path.display()))?
        .to_string_lossy()
        .into_owned();
    if src_canon.parent() == Some(cap_canon.as_path()) {
        return Ok(fname);
    }
    let shared_name = format!("shared_{fname}");
    let dst = captures.join(&shared_name);
    std::fs::copy(src_path, &dst)
        .map_err(|e| format!("{} -> {}: {e}", src_path.display(), dst.display()))?;
    Ok(shared_name)
}

fn spawn_world(mcp: &mut Mcp, ops: &[Json]) -> Result<f64, String> {
    let t0 = Instant::now();
    for chunk in ops.chunks(BATCH_CHUNK) {
        mcp.call(
            "world_batch",
            Json::obj([("ops", Json::arr(chunk.iter().cloned()))]),
        )?;
    }
    Ok(t0.elapsed().as_secs_f64())
}

fn wait_builds(mcp: &mut Mcp, timeout: Duration) -> Result<(f64, Json), String> {
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        let info = mcp.json("engine_info", empty_obj())?;
        let lib = at(&info, "models.library")
            .cloned()
            .unwrap_or_else(empty_obj);
        if lib.get("building").and_then(Json::as_u64).unwrap_or(0) == 0 {
            return Ok((t0.elapsed().as_secs_f64(), lib));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("builds never finished".to_owned())
}

fn wait_streamed(mcp: &mut Mcp, timeout: Duration, need_hlod: bool) -> Result<(Option<f64>, Json), String> {
    let t0 = Instant::now();
    let mut last = empty_obj();
    while t0.elapsed() < timeout {
        let s = mcp.json("stream_state", Json::obj([("limit", Json::Num(1.0))]))?;
        let pending = s.get("pending_builds").and_then(Json::as_u64).unwrap_or(0);
        let h_building = at(&s, "hlod.building").and_then(Json::as_u64).unwrap_or(0);
        let h_ready = at(&s, "hlod.ready_to_upload").and_then(Json::as_u64).unwrap_or(0);
        last = s;
        if pending == 0 && (!need_hlod || (h_building == 0 && h_ready == 0)) {
            return Ok((Some(t0.elapsed().as_secs_f64()), last));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok((None, last))
}

fn perf_snapshot(mcp: &mut Mcp) -> Result<Json, String> {
    let p = mcp.json("perf_frame", empty_obj())?;
    let d = at(&p, "window.draws");
    let field = |k: &str| d.and_then(|x| x.get(k)).cloned().unwrap_or(Json::Null);
    Ok(Json::obj([
        ("draw_calls", field("draw_calls")),
        ("submitted", field("submitted")),
        ("culled", field("culled")),
        ("instances", field("instances")),
        ("triangles", field("triangles")),
        ("shadow_draw_calls", field("shadow_draw_calls")),
        (
            "gpu_ms",
            at(&p, "window.gpu.total_ms").cloned().unwrap_or(Json::Null),
        ),
        (
            "frame_pacing",
            p.get("frame_pacing").cloned().unwrap_or(Json::Null),
        ),
        (
            "draw_list",
            p.get("draw_list").cloned().unwrap_or(Json::Null),
        ),
        ("cpu", p.get("cpu").cloned().unwrap_or(Json::Null)),
        ("errors", p.get("errors").cloned().unwrap_or(Json::Null)),
        (
            "models",
            at(&p, "models.window").cloned().unwrap_or(Json::Null),
        ),
        (
            "streaming",
            p.get("streaming").cloned().unwrap_or(Json::Null),
        ),
    ]))
}

fn capture_view(
    mcp: &mut Mcp,
    cx: &mut Cx,
    name: &str,
    eye: [f64; 3],
    target: [f64; 3],
) -> Result<Json, String> {
    let shot = mcp.frame(Json::obj([
        ("eye", vec3(eye)),
        ("target", vec3(target)),
        ("fov_y_deg", Json::Num(60.0)),
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("max_subjects", Json::Num(8.0)),
    ]))?;
    let path = text(&shot, "image.path").unwrap_or("?");
    let packet = text(&shot, "image.packet_path").unwrap_or("?");
    let models = shot.get("models").cloned().unwrap_or(Json::Null);
    let streaming_short = match shot.get("streaming") {
        Some(Json::Obj(pairs)) => Json::Obj(
            pairs
                .iter()
                .filter(|(k, _)| k != "note")
                .cloned()
                .collect(),
        ),
        _ => empty_obj(),
    };
    cx.say(format!(
        "capture {name}: {path}  models {models}  streaming {streaming_short}"
    ));
    Ok(Json::obj([
        ("png", Json::from(path)),
        ("packet", Json::from(packet)),
        ("models", models),
        (
            "streaming",
            shot.get("streaming").cloned().unwrap_or(Json::Null),
        ),
        (
            "warnings",
            shot.get("warnings").cloned().unwrap_or(Json::Null),
        ),
    ]))
}

struct Recorder {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<Result<Vec<String>, String>>>,
}

impl Recorder {
    fn start(port: u64, label: &'static str) -> Recorder {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let mut m = Mcp::connect(
                &url_for(port),
                &format!("stream-check-{label}"),
                true,
                Some("all"),
            )?;
            let mut paths = Vec::new();
            while !flag.load(Ordering::Acquire) {
                let res = m.json(
                    "perf_capture",
                    Json::obj([
                        ("frames", Json::Num(600.0)),
                        ("trace", Json::Bool(false)),
                        ("label", Json::from(label)),
                    ]),
                )?;
                if let Some(p) = text(&res, "path") {
                    paths.push(p.to_owned());
                }
            }
            m.close();
            Ok(paths)
        });
        Recorder {
            stop,
            handle: Some(handle),
        }
    }

    fn finish(mut self) -> Result<Vec<String>, String> {
        self.stop.store(true, Ordering::Release);
        match self.handle.take() {
            Some(h) => h
                .join()
                .map_err(|_| "perf_capture recorder thread panicked".to_owned())?,
            None => Ok(Vec::new()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn record_frames(port: u64, frames: u64, label: &str) -> Result<Json, String> {
    let mut m = Mcp::connect(
        &url_for(port),
        &format!("stream-check-{label}"),
        true,
        Some("all"),
    )?;
    let r = m.json(
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(frames as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from(label)),
        ]),
    )?;
    m.close();
    Ok(r)
}

struct StreamCfg<'a> {
    exe: &'a Path,
    port: u64,
    out: &'a Path,
    cells: usize,
    speed: f64,
    memory_mb: f64,
    upload_ms: f64,
}

fn run_streaming(
    cfg: &StreamCfg<'_>,
    ops: &[Json],
    report: &mut Json,
    tally: &mut Tally<'_>,
) -> Result<(), String> {
    let exe = cfg.exe;
    let port = cfg.port;
    let out = cfg.out;
    let cells = cfg.cells;
    let speed = cfg.speed;
    let memory_mb = cfg.memory_mb;
    let upload_ms = cfg.upload_ms;
    let log_path = out.join("engine_stream.log");
    let perf_file = perf_toml(
        out,
        &[
            format!("memory_mb = {memory_mb}"),
            format!("upload_ms = {upload_ms}"),
            "upload_mb = 8".to_owned(),
        ],
    )?;
    let assets = assets_dir();
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let perf_s = perf_file.to_string_lossy().into_owned();
    let cache_s = out.join("cache").to_string_lossy().into_owned();
    let args = [
        "--lead",
        "stream-check",
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--size",
        "1280x720",
        "--adapter",
        DEFAULT_ADAPTER,
        "--perf",
        &perf_s,
        "--cache",
        &cache_s,
    ];
    let mut eng = ProcEngine::start(exe, port, &log_path, &args, &root())?;
    let res = (|| -> Result<(), String> {
        let mut mcp = eng.mcp("stream-check")?;
        mcp.hello("stream-check", "lead", None)?;
        let info = mcp.json("engine_info", empty_obj())?;
        let gpu = info.get("gpu").cloned().unwrap_or(Json::Null);
        report.set("gpu", gpu.clone());
        tally.cx.say(format!(
            "gpu: {} ({}); validation {:?}",
            text(&gpu, "name").unwrap_or("?"),
            text(&gpu, "kind").unwrap_or("?"),
            info.get("validation")
        ));

        let path = fly_path(cells, 18.0);
        mcp.call(
            "window_view",
            Json::obj([
                ("eye", vec3(path[0])),
                ("target", vec3([path[0][0] + 30.0, 10.0, path[0][2] + 30.0])),
                ("fov_y_deg", Json::Num(60.0)),
            ]),
        )?;
        mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
        let budget = mcp
            .json("perf_frame", empty_obj())?
            .get("budget_ms")
            .and_then(Json::as_f64)
            .ok_or_else(|| "perf_frame missing budget_ms".to_owned())?;

        let load_rec = Recorder::start(port, "loading");
        let spawn_s = spawn_world(&mut mcp, ops)?;
        let (build_s, lib) = wait_builds(&mut mcp, Duration::from_secs(600))?;
        let (settle_s, _) = wait_streamed(&mut mcp, Duration::from_secs(180), true)?;
        let load_paths = load_rec.finish()?;
        let load = analyze_frames(&load_paths, budget, upload_ms)?;
        report.set(
            "loading",
            Json::obj([
                ("spawn_s", Json::Num(round_n(spawn_s, 2))),
                ("builds_s", Json::Num(round_n(build_s, 2))),
                ("settle_s", settle_s.map(Json::Num).unwrap_or(Json::Null)),
                ("library", lib),
                ("frames", load.clone()),
            ]),
        );
        tally.cx.say(format!(
            "world: {} spawns in {spawn_s:.1} s; builds done after {build_s:.1} s; streamed/HLOD settled after {settle_s:?} s",
            ops.len()
        ));
        tally.cx.say(format!("loading frames: {load}"));

        let h0 = mcp
            .json("world_hash", empty_obj())?
            .get("state_hash")
            .and_then(Json::as_str)
            .ok_or_else(|| "world_hash missing state_hash".to_owned())?
            .to_owned();
        report.set("hash_streaming_on", Json::from(h0.as_str()));

        // Flight, with the engine's own per-frame zones recorded throughout (attribution).
        let fly_rec = Recorder::start(port, "flight");
        let fly = mcp.json(
            "stream_fly",
            Json::obj([
                ("path", fly_path_json(&path)),
                ("speed_mps", Json::Num(speed)),
            ]),
        )?;
        let fly_paths = fly_rec.finish()?;
        let ff = analyze_frames(&fly_paths, budget, upload_ms)?;
        report.set("flight_frames", ff.clone());
        tally.cx.say(format!("flight frames (perf_capture): {ff}"));

        let flight_clean = match &fly {
            Json::Obj(pairs) => Json::Obj(
                pairs
                    .iter()
                    .filter(|(k, _)| k != "streaming_now")
                    .cloned()
                    .collect(),
            ),
            other => other.clone(),
        };
        let sn = fly
            .get("streaming_now")
            .cloned()
            .unwrap_or_else(empty_obj);
        let flight_streaming = Json::obj([
            ("resident_mb", sn.get("resident_mb").cloned().unwrap_or(Json::Null)),
            (
                "memory_budget_mb",
                sn.get("memory_budget_mb").cloned().unwrap_or(Json::Null),
            ),
            ("totals", sn.get("totals").cloned().unwrap_or(Json::Null)),
            ("upload_ms", sn.get("upload_ms").cloned().unwrap_or(Json::Null)),
            (
                "frames_over_upload_budget",
                sn.get("frames_over_upload_budget")
                    .cloned()
                    .unwrap_or(Json::Null),
            ),
            ("hlod", sn.get("hlod").cloned().unwrap_or(Json::Null)),
            ("gpu", sn.get("gpu").cloned().unwrap_or(Json::Null)),
        ]);
        report.set("flight", flight_clean.clone());
        report.set("flight_streaming", flight_streaming.clone());
        tally.cx.say(format!("flight: {flight_clean}"));
        tally
            .cx
            .say(format!("streaming after the flight: {flight_streaming}"));

        let upload_misses = mcp
            .json("stream_state", Json::obj([("limit", Json::Num(1.0))]))?
            .get("recent_misses")
            .cloned()
            .unwrap_or(Json::Null);
        tally
            .cx
            .say(format!("recent upload budget misses: {upload_misses}"));
        report.set("upload_misses", upload_misses);

        let h1 = mcp
            .json("world_hash", empty_obj())?
            .get("state_hash")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned();
        tally.check(h1 == h0, format!("the flight left the world hash unchanged ({h0})"));

        let ff_frames = ff.get("frames").and_then(Json::as_u64).unwrap_or(0);
        let ff_over = ff.get("over_budget").and_then(Json::as_u64).unwrap_or(0);
        let ff_over_stream = ff
            .get("over_budget_from_streaming")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let ff_over_drv = ff
            .get("over_budget_in_driver_recording")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let ff_stream_max = ff.get("stream_ms_max").and_then(Json::as_f64).unwrap_or(0.0);
        let ff_stream_p99 = ff.get("stream_ms_p99").and_then(Json::as_f64).unwrap_or(0.0);
        let ff_overruns = ff.get("stream_overruns").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            ff_over_stream <= ff_frames / 1000,
            format!(
                "no traversal stutter: {ff_over_stream} of {ff_over} frames over 1.5x the {budget} ms budget \
                 (of {ff_frames}; at most 0.1% allowed for driver stalls) had streaming run over its budget \
                 (frame/stream max {ff_stream_max} ms, p99 {ff_stream_p99} ms; \
                 {ff_over_drv} more over only inside the driver's command recording, not counted)"
            ),
        );

        let fly_up_p99 = at(&fly, "upload_ms.p99").and_then(Json::as_f64).unwrap_or(f64::INFINITY);
        let fly_up_max = at(&fly, "upload_ms.max").and_then(Json::as_f64).unwrap_or(0.0);
        tally.check(
            fly_up_p99 <= upload_ms * 1.25,
            format!("upload ms per frame p99 {fly_up_p99} <= 1.25 x upload_ms {upload_ms} (max {fly_up_max})"),
        );
        tally.check(
            ff_stream_p99 <= upload_ms * 2.0,
            format!("frame/stream p99 {ff_stream_p99} ms <= 2 x upload_ms ({ff_overruns} frames over)"),
        );
        let evicted = at(&sn, "totals.evicted").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            evicted > 0,
            format!("evictions happened under memory_mb {memory_mb} ({evicted})"),
        );
        let resident = sn.get("resident_mb").and_then(Json::as_f64).unwrap_or(f64::INFINITY);
        tally.check(
            resident <= memory_mb * 1.02,
            format!("resident {resident} MB within memory_mb {memory_mb}"),
        );

        let load_frames = load.get("frames").and_then(Json::as_u64).unwrap_or(0);
        let load_over = load.get("over_budget").and_then(Json::as_u64).unwrap_or(0);
        let load_over_stream = load
            .get("over_budget_from_streaming")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let load_over_req = load
            .get("over_budget_from_requests")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let load_over_drv = load
            .get("over_budget_in_driver_recording")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let load_drv_max = load
            .get("driver_recording_ms_max")
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        let load_stream_max = load.get("stream_ms_max").and_then(Json::as_f64).unwrap_or(0.0);
        let load_stream_p99 = load.get("stream_ms_p99").and_then(Json::as_f64).unwrap_or(0.0);
        let load_overruns = load.get("stream_overruns").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            load_over_stream <= load_frames / 1000,
            format!(
                "loading: {load_over_stream} frames over budget from streaming (at most 0.1%) while {} spawns built and streamed in \
                 ({load_over} over budget, {load_over_req} of them the agent's own world_batch calls; \
                 frame/stream max {load_stream_max} ms, p99 {load_stream_p99} ms, {load_overruns} frames over 2 x upload_ms; \
                 {load_over_drv} more over only inside the driver's command recording (up to {load_drv_max} ms), not counted)",
                ops.len()
            ),
        );
        if load_over_drv > 0 || ff_over_drv > 0 {
            report.set(
                "driver_recording_note",
                Json::from(
                    "frames over budget only because of time inside the Vulkan driver's command recording calls \
                     (vkResetCommandPool, vkBeginCommandBuffer, vkCmdCopyBuffer, the batch barrier) are reported apart: \
                     constant-time calls on our side that the Intel iGPU driver sometimes stalls in while a big world loads",
                ),
            );
        }

        // Captures for visual review.
        let w = (cells as f64) * CELL;
        let near = capture_view(
            &mut mcp,
            tally.cx,
            "near",
            [-0.30 * w, 6.0, -0.30 * w],
            [-0.30 * w + 30.0, 0.0, -0.30 * w + 20.0],
        )?;
        let mid = capture_view(&mut mcp, tally.cx, "mid", [0.0, 25.0, -0.25 * w], [0.0, 0.0, 0.0])?;
        let far = capture_view(&mut mcp, tally.cx, "far", [-0.5 * w, 70.0, -0.5 * w], [0.0, 0.0, 0.0])?;
        let hlod_cells = at(&far, "streaming.hlod_cells").and_then(Json::as_u64).unwrap_or(0);
        let hlod_entities = at(&far, "streaming.hlod_entities").and_then(Json::as_u64).unwrap_or(0);
        let near_not_res = at(&near, "models.not_resident").and_then(Json::as_u64);
        report.set(
            "captures",
            Json::obj([("near", near), ("mid", mid), ("far", far)]),
        );
        tally.check(
            hlod_cells > 0,
            format!("the far capture draws HLOD proxies ({hlod_cells} cells, {hlod_entities} entities)"),
        );
        tally.check(
            near_not_res == Some(0),
            "the near capture waited for everything it shows",
        );

        // HLOD on vs off from a high vantage point.
        let vantage_eye = [-0.5 * w, 70.0, -0.5 * w];
        let vantage_target = [0.0, 0.0, 0.0];
        mcp.call(
            "window_view",
            Json::obj([
                ("eye", vec3(vantage_eye)),
                ("target", vec3(vantage_target)),
                ("fov_y_deg", Json::Num(60.0)),
            ]),
        )?;
        let _ = wait_streamed(&mut mcp, Duration::from_secs(180), true)?;
        std::thread::sleep(Duration::from_millis(1500));
        let on = perf_snapshot(&mut mcp)?;
        let rec_on = record_frames(port, 120, "hlod_on")?;
        mcp.call(
            "sight_compare",
            Json::obj([
                ("action", Json::from("mark")),
                ("name", Json::from("hlod_on")),
                ("eye", vec3(vantage_eye)),
                ("target", vec3(vantage_target)),
                ("fov_y_deg", Json::Num(60.0)),
                ("width", Json::Num(1280.0)),
                ("height", Json::Num(720.0)),
            ]),
        )?;
        mcp.call(
            "stream_settings",
            Json::obj([
                ("hlod", Json::Bool(false)),
                ("radius_m", Json::Num(100_000.0)),
                ("memory_mb", Json::Num(8192.0)),
                ("upload_ms", Json::Num(50.0)),
                ("upload_mb", Json::Num(64.0)),
            ]),
        )?;
        let (settled, _) = wait_streamed(&mut mcp, Duration::from_secs(300), false)?;
        std::thread::sleep(Duration::from_millis(1500));
        let off = perf_snapshot(&mut mcp)?;
        let rec_off = record_frames(port, 120, "hlod_off")?;
        let diff = mcp.json(
            "sight_compare",
            Json::obj([
                ("action", Json::from("diff")),
                ("name", Json::from("hlod_on")),
                ("threshold", Json::Num(24.0)),
            ]),
        )?;
        mcp.call(
            "stream_settings",
            Json::obj([
                ("hlod", Json::Bool(true)),
                ("radius_m", Json::Num(384.0)),
                ("memory_mb", Json::Num(memory_mb)),
                ("upload_ms", Json::Num(upload_ms)),
                ("upload_mb", Json::Num(8.0)),
            ]),
        )?;
        let px_obj = diff.get("pixels");
        let diff_summary = Json::obj([
            (
                "changed_px",
                px_obj.and_then(|p| p.get("changed_px")).cloned().unwrap_or(Json::Null),
            ),
            (
                "changed_pct",
                px_obj.and_then(|p| p.get("changed_pct")).cloned().unwrap_or(Json::Null),
            ),
            (
                "mean_diff",
                px_obj.and_then(|p| p.get("mean_diff")).cloned().unwrap_or(Json::Null),
            ),
            (
                "max_diff",
                px_obj.and_then(|p| p.get("max_diff")).cloned().unwrap_or(Json::Null),
            ),
            (
                "regions_total",
                px_obj.and_then(|p| p.get("regions_total")).cloned().unwrap_or(Json::Null),
            ),
            (
                "image",
                at(&diff, "image.path").cloned().unwrap_or(Json::Null),
            ),
        ]);
        tally.cx.say(format!(
            "HLOD on : draw calls {}, submitted {}, gpu {} ms, draw_list {}",
            on.get("draw_calls").unwrap_or(&Json::Null),
            on.get("submitted").unwrap_or(&Json::Null),
            on.get("gpu_ms").unwrap_or(&Json::Null),
            on.get("draw_list").unwrap_or(&Json::Null)
        ));
        tally.cx.say(format!(
            "HLOD off: draw calls {}, submitted {}, gpu {} ms, draw_list {}",
            off.get("draw_calls").unwrap_or(&Json::Null),
            off.get("submitted").unwrap_or(&Json::Null),
            off.get("gpu_ms").unwrap_or(&Json::Null),
            off.get("draw_list").unwrap_or(&Json::Null)
        ));
        for (k, c) in [("hlod_on", &rec_on), ("hlod_off", &rec_off)] {
            tally.cx.say(format!(
                "  {k}: frame_ms {} gpu_ms {} draw_calls {}",
                c.get("frame_ms").unwrap_or(&Json::Null),
                c.get("gpu_ms").unwrap_or(&Json::Null),
                c.get("draw_calls").unwrap_or(&Json::Null)
            ));
        }
        tally
            .cx
            .say(format!("HLOD on vs off image diff: {diff_summary}"));
        let on_dc = on.get("draw_calls").and_then(Json::as_u64).unwrap_or(0);
        let off_dc = off.get("draw_calls").and_then(Json::as_u64).unwrap_or(0);
        let on_sub = on.get("submitted").and_then(Json::as_u64).unwrap_or(0);
        let off_sub = off.get("submitted").and_then(Json::as_u64).unwrap_or(0);
        if on_dc > 0 && off_dc > 0 {
            tally.check(
                on_dc * 2 <= off_dc,
                format!("HLOD halves draw calls at least ({on_dc} vs {off_dc})"),
            );
            tally.check(
                on_sub * 2 <= off_sub,
                format!("HLOD halves submitted draws at least ({on_sub} vs {off_sub})"),
            );
        }
        let diff_px = diff_summary.get("changed_px").and_then(Json::as_u64);
        tally.check(
            diff_px.is_some_and(|p| p <= 1280 * 720 / 1000),
            format!("no popping: HLOD on vs off differ in {diff_px:?} pixels (threshold 24 of 255)"),
        );
        report.set(
            "hlod",
            Json::obj([
                ("on", on),
                ("off", off),
                ("capture_on", rec_on),
                ("capture_off", rec_off),
                ("diff", diff_summary),
                ("off_settle_s", settled.map(Json::Num).unwrap_or(Json::Null)),
            ]),
        );

        // Same flight with streaming off (old synchronous path in this binary).
        mcp.call(
            "stream_settings",
            Json::obj([("enabled", Json::Bool(false))]),
        )?;
        let switch_t0 = Instant::now();
        loop {
            match mcp.call(
                "window_view",
                Json::obj([
                    ("eye", vec3(path[0])),
                    ("target", vec3([path[0][0] + 30.0, 10.0, path[0][2] + 30.0])),
                    ("fov_y_deg", Json::Num(60.0)),
                ]),
            ) {
                Ok(_) => break,
                Err(e) if e.contains("busy") && switch_t0.elapsed() <= Duration::from_secs(300) => {}
                Err(e) => return Err(e),
            }
        }
        let switch_s = round_n(switch_t0.elapsed().as_secs_f64(), 1);
        report.set("streaming_off_switch_s", Json::Num(switch_s));
        tally.cx.say(format!(
            "switching streaming off (everything uploaded at once): engine busy for about {switch_s} s"
        ));
        std::thread::sleep(Duration::from_secs(2));
        let fly_off = mcp.json(
            "stream_fly",
            Json::obj([
                ("path", fly_path_json(&path)),
                ("speed_mps", Json::Num(speed)),
            ]),
        )?;
        let fly_off_clean = match &fly_off {
            Json::Obj(pairs) => Json::Obj(
                pairs
                    .iter()
                    .filter(|(k, _)| k != "streaming_now")
                    .cloned()
                    .collect(),
            ),
            other => other.clone(),
        };
        report.set("flight_streaming_off", fly_off_clean.clone());
        tally
            .cx
            .say(format!("flight, streaming off: {fly_off_clean}"));

        let p_on = at(&fly, "frame_ms.p99").and_then(Json::as_f64);
        let p_off = at(&fly_off, "frame_ms.p99").and_then(Json::as_f64);
        match (p_on, p_off) {
            (Some(on_ms), Some(off_ms)) => {
                let limit = (budget * 1.5).max(off_ms * 1.1 + 2.0);
                tally.check(
                    on_ms <= limit,
                    format!(
                        "flight frame p99 with streaming {on_ms} ms <= 1.5 x the {budget} ms budget, or no worse than without it ({off_ms} ms)"
                    ),
                );
            }
            _ => {
                tally.check(
                    false,
                    format!(
                        "both flights recorded frames (with streaming {}, without {})",
                        fly.get("frames").unwrap_or(&Json::Null),
                        fly_off.get("frames").unwrap_or(&Json::Null)
                    ),
                );
            }
        }
        mcp.call(
            "stream_settings",
            Json::obj([("enabled", Json::Bool(true))]),
        )?;
        let zones = mcp.json(
            "perf_zones",
            Json::obj([("min_ms", Json::Num(0.001)), ("limit", Json::Num(40.0))]),
        )?;
        let stream_zones: Vec<Json> = zones
            .get("zones")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|z| text(z, "path").is_some_and(|p| p.contains("stream")))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        report.set("zones_after", Json::arr(stream_zones));
        mcp.close();
        Ok(())
    })();

    let (exit_code, log) = eng.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    report.set(
        "validation_errors_streaming_run",
        val_errors.map(|v| Json::Num(v as f64)).unwrap_or(Json::Null),
    );
    res?;
    tally.check(
        val_errors == Some(0),
        format!("no validation errors ({val_errors:?})"),
    );
    tally.check(exit_code == Some(0), "clean shutdown");
    Ok(())
}

fn run_off(
    exe: &Path,
    port: u64,
    out: &Path,
    ops: &[Json],
    report: &mut Json,
    tally: &mut Tally<'_>,
) -> Result<(), String> {
    let perf_file = perf_toml(out, &["enabled = false".to_owned()])?;
    let assets = assets_dir();
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures_off").to_string_lossy().into_owned();
    let perf_s = perf_file.to_string_lossy().into_owned();
    let cache_s = out.join("cache").to_string_lossy().into_owned();
    let args = [
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--headless",
        "--adapter",
        DEFAULT_ADAPTER,
        "--perf",
        &perf_s,
        "--cache",
        &cache_s,
    ];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine_off.log"), &args, &root())?;
    let h = (|| -> Result<String, String> {
        let mut mcp = eng.mcp("stream-check-off")?;
        mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
        spawn_world(&mut mcp, ops)?;
        let _ = wait_builds(&mut mcp, Duration::from_secs(600))?;
        let hash = mcp
            .json("world_hash", empty_obj())?
            .get("state_hash")
            .and_then(Json::as_str)
            .ok_or_else(|| "world_hash missing state_hash".to_owned())?
            .to_owned();
        mcp.close();
        Ok(hash)
    })();
    let _ = eng.stop()?;
    let h = h?;
    report.set("hash_streaming_off", Json::from(h.as_str()));
    let h_on = text(report, "hash_streaming_on").map(str::to_owned);
    tally.check(
        h_on.as_deref() == Some(h.as_str()),
        format!("world hash identical with streaming on and off ({h_on:?} vs {h})"),
    );
    Ok(())
}

fn run_sepulcra(
    port: u64,
    out: &Path,
    upload_ms: f64,
    sepulcra_ticks: u64,
    report: &mut Json,
    tally: &mut Tally<'_>,
) -> Result<(), String> {
    let sep_exe = exe_path("sepulcra", true);
    if !sep_exe.is_file() {
        tally.check(
            false,
            format!(
                "{} not found: cargo build --release -p sepulcra-app",
                sep_exe.display()
            ),
        );
        return Ok(());
    }
    let on_perf = perf_toml(out, &[format!("upload_ms = {upload_ms}")])?;
    let off_perf = perf_toml(out, &["enabled = false".to_owned()])?;
    let cache_s = out.join("cache").to_string_lossy().into_owned();
    let specs: [(&str, u64, bool, &Path); 2] = [
        ("on", port + 1, false, &on_perf),
        ("off", port + 2, true, &off_perf),
    ];

    let mut engines = Vec::with_capacity(2);
    let mut mcps = Vec::with_capacity(2);
    for (label, p, headless, perf) in specs {
        let caps_s = out
            .join(format!("sep_cap_{label}"))
            .to_string_lossy()
            .into_owned();
        let worlds_s = out
            .join(format!("sep_worlds_{label}"))
            .to_string_lossy()
            .into_owned();
        let saves_s = out
            .join(format!("sep_saves_{label}"))
            .to_string_lossy()
            .into_owned();
        let perf_s = perf.to_string_lossy().into_owned();
        let mut args = vec![
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--saves",
            &saves_s,
            "--cache",
            &cache_s,
        ];
        if headless {
            args.push("--headless");
        } else {
            args.extend(["--size", "1280x720"]);
        }
        args.extend([
            "--adapter",
            DEFAULT_ADAPTER,
            "--perf",
            &perf_s,
            "--",
            "--seed",
            "7",
            "--title",
            "off",
            "--intro",
            "off",
            "--mute",
        ]);
        let eng = ProcEngine::start(
            &sep_exe,
            p,
            &out.join(format!("sepulcra_{label}.log")),
            &args,
            &root(),
        )?;
        let mut m = Mcp::connect(
            &url_for(p),
            &format!("stream-check-sepulcra-{label}"),
            true,
            Some("all"),
        )?;
        m.json(
            "agent_hello",
            Json::obj([("name", Json::from(format!("sep_{label}")))]),
        )?;
        engines.push(eng);
        mcps.push(m);
    }

    let run_res = (|| -> Result<(), String> {
        let mut ticks = [0u64; 2];
        for (k, m) in mcps.iter_mut().enumerate() {
            ticks[k] = m
                .json("time_control", Json::obj([("action", Json::from("pause"))]))?
                .get("tick")
                .and_then(Json::as_u64)
                .unwrap_or(0);
        }
        let target = ticks[0].max(ticks[1]) + 2;
        for (k, m) in mcps.iter_mut().enumerate() {
            let delta = target.saturating_sub(ticks[k]);
            m.json(
                "time_control",
                Json::obj([
                    ("action", Json::from("step")),
                    ("ticks", Json::Num(delta as f64)),
                ]),
            )?;
        }

        let mut captures = Vec::new();
        for i in 0..sepulcra_ticks {
            let cmd = match i {
                10 => Some(("place", Some("warding"), Some("top:8,12"))),
                30 => Some(("place", Some("warding"), Some("top:10,12"))),
                60 => Some(("call_wave", None, None)),
                _ => None,
            };
            for (k, m) in mcps.iter_mut().enumerate() {
                if let Some((act, stone, cell)) = cmd {
                    let args = match (stone, cell) {
                        (Some(st), Some(cl)) => Json::obj([
                            ("action", Json::from(act)),
                            ("stone", Json::from(st)),
                            ("cell", Json::from(cl)),
                        ]),
                        _ => Json::obj([("action", Json::from(act))]),
                    };
                    if let Err(e) = m.call("play_command", args) {
                        tally
                            .cx
                            .say(format!("  play_command {act} on run {k}: {e}"));
                    }
                }
                if k == 0 && i % 20 == 0 {
                    let shot = m.frame(Json::obj([
                        ("width", Json::Num(960.0)),
                        ("height", Json::Num(540.0)),
                        ("max_subjects", Json::Num(3.0)),
                    ]))?;
                    if let Some(p) = text(&shot, "image.path") {
                        captures.push(Json::from(p));
                    }
                }
                m.json(
                    "time_control",
                    Json::obj([
                        ("action", Json::from("step")),
                        ("ticks", Json::Num(1.0)),
                    ]),
                )?;
            }
        }

        let trace = mcps[0].json("desync_trace", empty_obj())?;
        let trace_file = text(&trace, "file")
            .ok_or_else(|| format!("desync_trace missing file: {trace}"))?;
        let trace_ticks = trace.get("ticks").cloned().unwrap_or(Json::Null);
        let shared = share_file(&mut mcps[1], Path::new(trace_file))?;
        let result = mcps[1].json(
            "desync_compare",
            Json::obj([("a", Json::from(shared)), ("b", Json::from("live"))]),
        )?;
        let stream_on = mcps[0]
            .json("perf_frame", empty_obj())?
            .get("streaming")
            .cloned()
            .unwrap_or_else(empty_obj);
        let hash_on = mcps[0]
            .json("world_hash", empty_obj())?
            .get("state_hash")
            .cloned()
            .unwrap_or(Json::Null);
        let hash_off = mcps[1]
            .json("world_hash", empty_obj())?
            .get("state_hash")
            .cloned()
            .unwrap_or(Json::Null);
        let sep_summary = Json::obj([
            ("ticks", Json::Num(sepulcra_ticks as f64)),
            ("trace_ticks", trace_ticks.clone()),
            ("match", result.get("match").cloned().unwrap_or(Json::Null)),
            (
                "first_divergent_tick",
                result
                    .get("first_divergent_tick")
                    .cloned()
                    .unwrap_or(Json::Null),
            ),
            (
                "components",
                result.get("components").cloned().unwrap_or(Json::Null),
            ),
            ("captures", Json::arr(captures)),
            (
                "streaming_on",
                Json::obj([
                    (
                        "resident_mb",
                        stream_on.get("resident_mb").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "totals",
                        stream_on.get("totals").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "upload_ms",
                        stream_on.get("upload_ms").cloned().unwrap_or(Json::Null),
                    ),
                    ("hlod", stream_on.get("hlod").cloned().unwrap_or(Json::Null)),
                ]),
            ),
            ("hash_on", hash_on),
            ("hash_off", hash_off),
        ]);
        tally.cx.say(format!("sepulcra: {sep_summary}"));
        let matched = result.get("match").and_then(Json::as_bool) == Some(true);
        tally.check(
            matched,
            format!(
                "Sepulcra plays tick-identically with streaming on and off ({trace_ticks} ticks traced)"
            ),
        );
        report.set("sepulcra", sep_summary);
        Ok(())
    })();

    for m in &mut mcps {
        m.close();
    }
    let mut logs = Vec::with_capacity(engines.len());
    for eng in &mut engines {
        let (_, log) = eng.stop()?;
        logs.push(log);
    }
    run_res?;
    for ((label, _, _, _), log) in specs.iter().zip(logs.iter()) {
        let v = ProcEngine::validation_errors(log);
        tally.check(
            v == Some(0),
            format!("Sepulcra run {label}: no validation errors ({v:?})"),
        );
    }
    Ok(())
}

/// Runs `stream_check`: streaming + HLOD on a 24 x 24 graveyard world, determinism against
/// streaming off, and tick-identical Sepulcra dogfood.
pub fn stream_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    let port = cx.port;
    if port == 7471 {
        return Err("port 7471 belongs to the live engine; pick another".to_owned());
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;

    let cells = DEFAULT_CELLS;
    let speed = DEFAULT_SPEED;
    let upload_ms = DEFAULT_UPLOAD_MS;
    let memory_mb = default_memory_mb(cells);
    let ops = build_ops(cells, BUILD_SEED);
    cx.say(format!(
        "world: {cells} x {cells} cells of {CELL:.0} m, {} spawns",
        ops.len()
    ));

    let mut report = Json::obj([
        ("cells", Json::Num(cells as f64)),
        ("spawns", Json::Num(ops.len() as f64)),
        ("memory_mb", Json::Num(memory_mb)),
        ("upload_ms", Json::Num(upload_ms)),
        ("speed_mps", Json::Num(speed)),
    ]);

    let mut tally = Tally::new(cx);
    let cfg = StreamCfg {
        exe: &exe,
        port,
        out: &out,
        cells,
        speed,
        memory_mb,
        upload_ms,
    };
    let res = (|| -> Result<(), String> {
        run_streaming(&cfg, &ops, &mut report, &mut tally)?;
        run_off(&exe, port, &out, &ops, &mut report, &mut tally)?;
        run_sepulcra(
            port,
            &out,
            upload_ms,
            DEFAULT_SEPULCRA_TICKS,
            &mut report,
            &mut tally,
        )?;
        Ok(())
    })();

    report.set(
        "failures",
        Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))),
    );
    let report_path = out.join("report.json");
    let _ = std::fs::write(&report_path, report.to_pretty());
    tally.cx.say(format!("report: {}", report_path.display()));
    res?;
    tally.finish("stream_check: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_frame(dt_ms: f64, zones: &[(&str, f64, f64)]) -> Json {
        Json::obj([
            ("dt_ms", Json::Num(dt_ms)),
            (
                "zones",
                Json::obj([(
                    "main",
                    Json::arr(zones.iter().map(|(name, total, self_ms)| {
                        Json::arr([
                            Json::from(*name),
                            Json::Num(1.0),
                            Json::Num(*total),
                            Json::Num(*self_ms),
                        ])
                    })),
                )]),
            ),
        ])
    }

    #[test]
    fn build_ops_is_deterministic_and_starts_with_ground() {
        let a = build_ops(4, BUILD_SEED);
        let b = build_ops(4, BUILD_SEED);
        assert_eq!(a, b);
        assert_eq!(text(&a[0], "name"), Some("ground"));
        assert_eq!(text(&a[0], "shape"), Some("cube"));
        assert!(a.len() > 1 + 16 * 10);
        // Distinct seeds produce different placements.
        let c = build_ops(4, BUILD_SEED + 1);
        assert_ne!(a, c);
    }

    #[test]
    fn fly_path_scales_with_cells() {
        let p = fly_path(24, 18.0);
        assert_eq!(p.len(), 3);
        let w = 24.0 * CELL;
        assert!((p[0][0] - (-0.42 * w)).abs() < 1e-9);
        assert!((p[1][1] - 24.0).abs() < 1e-9);
        assert!((p[2][2] - (0.42 * w)).abs() < 1e-9);
        assert_eq!(default_memory_mb(12), 96.0);
        assert_eq!(default_memory_mb(24), 128.0);
    }

    #[test]
    fn analyze_frames_separates_driver_recording_overruns() {
        let frames = vec![
            // Normal frame.
            mk_frame(10.0, &[("frame/stream", 1.0, 0.5)]),
            // Real streaming overrun (5.5 - 0.5 = 5.0 > 4.0).
            mk_frame(
                30.0,
                &[
                    ("frame/stream", 5.5, 4.0),
                    ("frame/stream/vk.record", 0.5, 0.5),
                    ("requests", 2.0, 2.0),
                ],
            ),
            // Driver recording stall only (6.0 > 4.0, but 6.0 - 5.0 = 1.0 <= 4.0).
            mk_frame(
                35.0,
                &[
                    ("frame/stream", 6.0, 1.0),
                    ("frame/stream/vk.reset_pool", 5.0, 5.0),
                ],
            ),
            // Request-induced overrun.
            mk_frame(
                40.0,
                &[("frame/stream", 0.2, 0.2), ("requests", 20.0, 20.0)],
            ),
        ];
        let stats = analyze_frame_slice(&frames, 16.667, 2.0);
        assert_eq!(stats.get("frames").and_then(Json::as_u64), Some(4));
        assert_eq!(stats.get("over_budget").and_then(Json::as_u64), Some(3));
        assert_eq!(
            stats
                .get("over_budget_from_streaming")
                .and_then(Json::as_u64),
            Some(1)
        );
        assert_eq!(
            stats
                .get("over_budget_in_driver_recording")
                .and_then(Json::as_u64),
            Some(1)
        );
        assert_eq!(
            stats.get("driver_recording_ms_max").and_then(Json::as_f64),
            Some(5.0)
        );
        assert_eq!(stats.get("stream_overruns").and_then(Json::as_u64), Some(2));
        assert_eq!(
            stats
                .get("over_budget_from_requests")
                .and_then(Json::as_u64),
            Some(1)
        );
        assert_eq!(stats.get("worst").and_then(Json::as_array).map(<[Json]>::len), Some(3));
    }

    #[test]
    fn analyze_frames_handles_empty_input() {
        let stats = analyze_frame_slice(&[], 16.667, 2.0);
        assert_eq!(stats.get("frames").and_then(Json::as_u64), Some(0));
        assert!(stats.get("p99").is_none());
    }

    #[test]
    fn driver_ms_ignores_non_recording_stream_zones() {
        let f = mk_frame(
            20.0,
            &[
                ("frame/stream/copy_stage", 3.0, 3.0),
                ("frame/stream/vk.begin_cb", 1.25, 1.25),
                ("frame/other/vk.record", 9.0, 9.0),
            ],
        );
        assert!((driver_ms(&f) - 1.25).abs() < 1e-9);
        assert!((zone_ms(&f, "frame/stream/copy_stage") - 3.0).abs() < 1e-9);
    }
}
