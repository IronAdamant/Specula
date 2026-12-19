//! `perf_profile_check`: live check of the profiling tools (ported from
//! `scripts/perf_profile_check.py`, including the lava-lamps scene from `scripts/lava_lamps.py`).
//!
//! Runs the release `specula` engine windowed (so window frames, vsync pacing and present are in
//! the numbers) with `perf.example.toml`, builds the three-lamp benchmark scene, renders, and
//! checks `perf_frame`, `perf_zones` (tree + pagination), `perf_memory`, `perf_capture` (both the
//! JSON capture and the Chrome trace files re-read and verified), profiler on/off overhead, zero
//! validation errors, and clean shutdown.

use std::collections::BTreeSet;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const HEADLESS: bool = false;
const FRAMES: u64 = 120;
const ROUNDS: usize = 6;

const WAX: &str = "#ff3d12";
const LIQUID: &str = "#ffb31a";
const METAL: &str = "#8a8f98";
const R: f64 = 0.055;
const GLOBE_H: f64 = 0.24;
const BASE_H: f64 = 0.132;
const BASE: &[[f64; 2]] = &[
    [0.0, 0.0],
    [0.066, 0.0],
    [0.068, 0.006],
    [0.066, 0.012],
    [0.038, 0.125],
    [0.040, 0.128],
    [0.036, BASE_H],
    [0.0, BASE_H],
];
const CAP: &[[f64; 2]] = &[
    [0.0, 0.0],
    [0.026, 0.0],
    [0.026, 0.004],
    [0.009, 0.062],
    [0.0, 0.066],
];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn profile_json(pts: &[[f64; 2]]) -> Json {
    Json::arr(pts.iter().map(|p| Json::arr([Json::Num(p[0]), Json::Num(p[1])])))
}

/// The vessel profile used by `lava_lamp` (`scripts/lava_lamps.py`).
fn globe(scale: f64) -> Json {
    let pts = [
        [0.62 * R, 0.0015],
        [0.92 * R, 0.24 * GLOBE_H],
        [0.985 * R, 0.28 * GLOBE_H],
        [0.985 * R, 0.32 * GLOBE_H],
        [0.94 * R, 0.36 * GLOBE_H],
        [0.42 * R, GLOBE_H - 0.0015],
    ];
    Json::arr(pts.iter().map(|p| Json::arr([Json::Num(p[0] * scale), Json::Num(p[1])])))
}

fn clear_world(m: &mut Mcp) -> Result<(), String> {
    let tools = m.tools()?;
    if !tools.iter().any(|t| t == "world_query") {
        let list = m.json("world_list", empty_obj())?;
        if let Some(ents) = list.get("entities").and_then(Json::as_array) {
            for e in ents {
                if let Some(id) = e.get("id").cloned() {
                    m.call("world_delete", Json::obj([("id", id)]))?;
                }
            }
        }
        return Ok(());
    }
    loop {
        let page = m.json(
            "world_query",
            Json::obj([
                ("fields", Json::arr([Json::from("id"), Json::from("path")])),
                ("limit", Json::Num(500.0)),
            ]),
        )?;
        let top: Vec<Json> = page
            .get("items")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|e| {
                        e.get("path")
                            .and_then(Json::as_str)
                            .is_some_and(|p| p.matches('/').count() == 1)
                    })
                    .filter_map(|e| {
                        Some(Json::obj([
                            ("op", Json::from("delete")),
                            ("id", e.get("id")?.clone()),
                        ]))
                    })
                    .take(1000)
                    .collect()
            })
            .unwrap_or_default();
        if top.is_empty() {
            return Ok(());
        }
        m.call("world_batch", Json::obj([("ops", Json::Arr(top))]))?;
    }
}

fn spawn_spot(m: &mut Mcp, x: f64, name: &str) -> Result<(), String> {
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from(name)),
            ("position", vec3([x, 0.001, 0.0])),
            ("scale", Json::Num(0.26)),
            ("material", Json::from("blob_shadow")),
            ("opacity", Json::Num(0.55)),
        ]),
    )?;
    Ok(())
}

fn spawn_base_and_cap(m: &mut Mcp, x: f64, tag: &str, metal: bool) -> Result<(), String> {
    for (suffix, y, profile) in [("base", 0.0, BASE), ("cap", BASE_H + GLOBE_H, CAP)] {
        let mut pairs = vec![
            ("shape", Json::from("lathe")),
            ("name", Json::from(format!("{tag}_{suffix}"))),
            ("position", vec3([x, y, 0.0])),
            ("profile", profile_json(profile)),
            ("segments", Json::Num(48.0)),
            ("color", Json::from(METAL)),
        ];
        if metal {
            pairs.push(("metallic", Json::Num(0.85)));
            pairs.push(("roughness", Json::Num(0.42)));
            pairs.push(("specular", Json::Num(1.0)));
        }
        m.call("world_spawn", Json::obj(pairs))?;
    }
    Ok(())
}

fn build_lava_lamps(m: &mut Mcp) -> Result<(), String> {
    clear_world(m)?;
    m.call(
        "world_env",
        Json::obj([
            ("sun_direction", vec3([-0.3, 0.8, 0.5])),
            ("sun_color", Json::from("#9fb4ff")),
            ("sun_intensity", Json::Num(0.06)),
            ("ambient_color", Json::from("#6d7a99")),
            ("ambient_intensity", Json::Num(0.035)),
            ("exposure", Json::Num(1.3)),
            ("tonemap", Json::Bool(true)),
            ("background", Json::from("#050608")),
            (
                "bloom",
                Json::obj([
                    ("enabled", Json::Bool(true)),
                    ("threshold", Json::Num(1.2)),
                    ("knee", Json::Num(0.6)),
                    ("intensity", Json::Num(0.55)),
                    ("levels", Json::Num(6.0)),
                ]),
            ),
            ("fxaa", Json::Bool(true)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from("table")),
            ("scale", vec3([1.8, 1.0, 0.9])),
            ("color", Json::from("#4a3122")),
            ("specular", Json::Num(0.35)),
            ("roughness", Json::Num(0.35)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from("wall")),
            ("position", vec3([0.0, 0.6, -0.4])),
            ("rotation_deg", vec3([90.0, 0.0, 0.0])),
            ("scale", vec3([1.8, 1.0, 1.2])),
            ("color", Json::from("#2a2c31")),
        ]),
    )?;
    let y0 = BASE_H;

    // L1 basic: opaque shapes.
    let x = -0.42;
    spawn_spot(m, x, "l1_shadow")?;
    spawn_base_and_cap(m, x, "l1", false)?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("lathe")),
            ("name", Json::from("l1_globe")),
            ("position", vec3([x, y0, 0.0])),
            ("profile", globe(1.0)),
            ("segments", Json::Num(32.0)),
            ("color", Json::from(LIQUID)),
            ("emissive", Json::Num(0.45)),
        ]),
    )?;
    for (i, (dx, dy, dz, s)) in [
        (0.022, 0.05, 0.033, 0.040),
        (-0.03, 0.12, 0.022, 0.032),
        (0.008, 0.19, 0.016, 0.022),
    ]
    .into_iter()
    .enumerate()
    {
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sphere")),
                ("name", Json::from(format!("l1_wax_{i}"))),
                ("position", vec3([x + dx, y0 + dy, dz])),
                ("scale", Json::Num(s)),
                ("color", Json::from(WAX)),
                ("emissive", Json::Num(0.8)),
            ]),
        )?;
    }

    // L2 transparent: metal, glass over tinted liquid, wax inside, warm bulb.
    let x = 0.0;
    spawn_spot(m, x, "l2_shadow")?;
    spawn_base_and_cap(m, x, "l2", true)?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("lathe")),
            ("name", Json::from("l2_glass")),
            ("position", vec3([x, y0, 0.0])),
            ("profile", globe(1.0)),
            ("segments", Json::Num(48.0)),
            ("color", Json::from("#ffffff")),
            ("material", Json::from("glass")),
            ("opacity", Json::Num(0.05)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("lathe")),
            ("name", Json::from("l2_liquid")),
            ("position", vec3([x, y0, 0.0])),
            ("profile", globe(0.93)),
            ("segments", Json::Num(48.0)),
            ("color", Json::from(LIQUID)),
            ("material", Json::from("glass")),
            ("opacity", Json::Num(0.4)),
            ("emissive", Json::Num(0.5)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sphere")),
            ("name", Json::from("l2_pool")),
            ("position", vec3([x, y0 + 0.012, 0.0])),
            ("scale", vec3([0.062, 0.03, 0.062])),
            ("color", Json::from(WAX)),
            ("emissive", Json::Num(1.4)),
        ]),
    )?;
    for (i, (dx, dy, dz, s)) in [
        (0.012, 0.065, 0.006, vec3([0.03, 0.042, 0.03])),
        (-0.01, 0.13, -0.005, Json::Num(0.026)),
        (0.004, 0.2, 0.0, Json::Num(0.017)),
    ]
    .into_iter()
    .enumerate()
    {
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sphere")),
                ("name", Json::from(format!("l2_wax_{i}"))),
                ("position", vec3([x + dx, y0 + dy, dz])),
                ("scale", s),
                ("color", Json::from(WAX)),
                ("emissive", Json::Num(1.2)),
            ]),
        )?;
    }
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sphere")),
            ("name", Json::from("l2_bulb")),
            ("position", vec3([x, y0 + 0.06, 0.0])),
            ("scale", Json::Num(0.001)),
            ("color", Json::from("#ffb050")),
            (
                "light",
                Json::obj([("intensity", Json::Num(0.03)), ("range", Json::Num(2.0))]),
            ),
        ]),
    )?;

    // L3 realistic: ray-marched lava_lamp.
    let x = 0.42;
    spawn_spot(m, x, "l3_shadow")?;
    spawn_base_and_cap(m, x, "l3", true)?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("l3_lamp")),
            ("position", vec3([x, y0 + GLOBE_H / 2.0, 0.0])),
            ("scale", vec3([3.2 * R, GLOBE_H, 3.2 * R])),
            ("color", Json::from(WAX)),
            ("color2", Json::from(LIQUID)),
            ("material", Json::from("lava_lamp")),
            ("emissive", Json::Num(2.4)),
            ("seed", Json::Num(1.0)),
            (
                "light",
                Json::obj([
                    ("intensity", Json::Num(0.03)),
                    ("range", Json::Num(2.0)),
                    ("color", Json::from("#ff9a40")),
                    ("offset", vec3([0.0, -0.25, 0.0])),
                ]),
            ),
        ]),
    )?;
    Ok(())
}

fn shot_args(width: f64, height: f64) -> Json {
    Json::obj([
        ("eye", vec3([0.0, 0.36, 1.05])),
        ("target", vec3([0.0, 0.19, 0.0])),
        ("fov_y_deg", Json::Num(38.0)),
        ("width", Json::Num(width)),
        ("height", Json::Num(height)),
        ("time_s", Json::Num(8.0)),
        ("max_subjects", Json::Num(1.0)),
    ])
}

fn timed_frame(m: &mut Mcp, width: f64, height: f64) -> Result<f64, String> {
    let t0 = Instant::now();
    m.frame(shot_args(width, height))?;
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

/// Computes the median matching Python `statistics.median`.
pub fn median(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut s = vals.to_vec();
    s.sort_by(f64::total_cmp);
    let mid = s.len() / 2;
    if s.len() % 2 == 1 {
        s[mid]
    } else {
        (s[mid - 1] + s[mid]) / 2.0
    }
}

/// Checks every budget error contains the required structured keys.
pub fn budget_errors_structured(errors: &[Json]) -> bool {
    const KEYS: &[&str] = &["error", "metric", "value", "budget", "unit", "adapter"];
    errors.iter().all(|e| KEYS.iter().all(|k| e.get(k).is_some()))
}

pub fn perf_profile_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p specula --release",
            exe.display()
        ));
    }
    let perf = root().join("perf.example.toml");
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let captures = out.join("captures").to_string_lossy().into_owned();
    let perf_s = perf.to_string_lossy().into_owned();
    let mut engine_args = vec![
        "--adapter",
        ADAPTER,
        "--perf",
        &perf_s,
        "--captures",
        &captures,
        "--size",
        "1280x720",
    ];
    if HEADLESS {
        engine_args.push("--headless");
    }

    let mut eng = ProcEngine::start(&exe, cx.port, &out.join("engine.log"), &engine_args, &root())?;
    let mut tally = Tally::new(cx);
    let mut summary_pairs = vec![
        ("adapter", Json::from(ADAPTER)),
        ("headless", Json::Bool(HEADLESS)),
    ];

    let inner = {
        let mut m = eng.mcp("perf-profile-check")?;
        let tools = m.tools()?;
        for t in ["perf_frame", "perf_zones", "perf_memory", "perf_capture"] {
            tally.check(tools.iter().any(|x| x == t), format!("tool {t} is listed"));
        }
        build_lava_lamps(&mut m)?;
        m.call(
            "window_view",
            Json::obj([
                ("eye", vec3([0.0, 0.36, 1.05])),
                ("target", vec3([0.0, 0.19, 0.0])),
                ("fov_y_deg", Json::Num(38.0)),
            ]),
        )?;
        let _ = timed_frame(&mut m, 1280.0, 720.0)?;
        thread::sleep(Duration::from_secs(3));

        // perf_frame
        let pf = m.json("perf_frame", empty_obj())?;
        summary_pairs.push((
            "perf_frame",
            Json::obj([
                ("budgets", pf.get("budgets").cloned().unwrap_or(Json::Null)),
                ("errors", pf.get("errors").cloned().unwrap_or(Json::Null)),
                ("cpu", pf.get("cpu").cloned().unwrap_or(Json::Null)),
                ("heap_mb", pf.get("heap_mb").cloned().unwrap_or(Json::Null)),
                ("frame_pacing", pf.get("frame_pacing").cloned().unwrap_or(Json::Null)),
            ]),
        ));
        let source = text(&pf, "budgets.source");
        let adapter = text(&pf, "budgets.adapter").unwrap_or("?");
        let errors = pf.get("errors").and_then(Json::as_array).unwrap_or(&[]);
        tally.cx.say(format!(
            "perf_frame: budgets from {source:?} ({adapter}), {} budget errors, heap {} MB, cpu {}",
            errors.len(),
            pf.get("heap_mb").map(Json::to_string).unwrap_or_default(),
            pf.get("cpu").map(Json::to_string).unwrap_or_default(),
        ));
        for e in errors {
            tally.cx.say(format!(
                "  {}: {} {} > {} {}",
                text(e, "error").unwrap_or("?"),
                text(e, "metric").unwrap_or("?"),
                e.get("value").map(Json::to_string).unwrap_or_default(),
                e.get("budget").map(Json::to_string).unwrap_or_default(),
                text(e, "unit").unwrap_or("?"),
            ));
        }
        tally.check(
            source.is_some_and(|s| s.ends_with("perf.example.toml")),
            "budgets come from perf.example.toml",
        );
        tally.check(
            budget_errors_structured(errors),
            "every budget error is structured",
        );
        tally.check(
            pf.get("heap_mb").is_some_and(|v| !v.is_null()),
            "the engine binary tracks its heap",
        );

        // perf_zones
        let zones = m.json(
            "perf_zones",
            Json::obj([("thread", Json::from("main")), ("limit", Json::Num(100.0))]),
        )?;
        let zarr = zones.get("zones").and_then(Json::as_array).unwrap_or(&[]);
        let paths: BTreeSet<&str> = zarr.iter().filter_map(|z| text(z, "path")).collect();
        tally.cx.say(format!(
            "perf_zones: {} zones on main, history {} frames",
            zones.get("total").map(Json::to_string).unwrap_or_default(),
            zones.get("history_frames").map(Json::to_string).unwrap_or_default(),
        ));
        for z in zarr {
            tally.cx.say(format!(
                "  {:28} ms {} self {} p95 {} allocs/frame {}",
                text(z, "path").unwrap_or("?"),
                z.get("ms").map(Json::to_string).unwrap_or_default(),
                z.get("self_ms").map(Json::to_string).unwrap_or_default(),
                z.get("p95_ms").map(Json::to_string).unwrap_or_default(),
                z.get("allocs_per_frame").map(Json::to_string).unwrap_or_default(),
            ));
        }
        let want: &[&str] = if HEADLESS {
            &["frame", "frame/sim", "frame/requests"]
        } else {
            &["frame", "frame/sim", "requests", "frame/draw_list", "frame/present"]
        };
        tally.check(
            want.iter().all(|p| paths.contains(*p)),
            format!("zones include {want:?}"),
        );
        let page = m.json("perf_zones", Json::obj([("limit", Json::Num(2.0))]))?;
        let page_len = page.get("zones").and_then(Json::as_array).map(<[Json]>::len).unwrap_or(0);
        tally.check(
            page_len == 2 && text(&page, "next_cursor") == Some("2"),
            "perf_zones pages",
        );
        summary_pairs.push(("perf_zones", zones));

        // perf_memory
        let mem = m.json("perf_memory", Json::obj([("limit", Json::Num(5.0))]))?;
        let top_summary: Vec<String> = mem
            .get("top_zones")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|z| {
                        format!(
                            "({}, {})",
                            text(z, "path").unwrap_or("?"),
                            z.get("allocs_per_frame").map(Json::to_string).unwrap_or_default()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        tally.cx.say(format!(
            "perf_memory: heap {} MB, peak {} MB, per frame {}, top [{}]",
            mem.get("heap_mb").map(Json::to_string).unwrap_or_default(),
            mem.get("peak_mb").map(Json::to_string).unwrap_or_default(),
            mem.get("per_frame").map(Json::to_string).unwrap_or_default(),
            top_summary.join(", "),
        ));
        tally.check(
            mem.get("tracking").and_then(Json::as_bool) == Some(true),
            "perf_memory is tracking",
        );
        summary_pairs.push(("perf_memory", mem));

        // perf_capture
        let t0 = Instant::now();
        let cap = m.json(
            "perf_capture",
            Json::obj([
                ("frames", Json::Num(FRAMES as f64)),
                ("label", Json::from("profile-check")),
            ]),
        )?;
        let cap_s = t0.elapsed().as_secs_f64();
        let cap_frames = cap.get("frames").and_then(Json::as_u64).unwrap_or(0);
        let cap_events = cap.get("trace_events").and_then(Json::as_u64).unwrap_or(0);
        let cap_budget_errs = cap
            .get("budget_errors")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        tally.cx.say(format!(
            "perf_capture: {cap_frames} frames in {cap_s:.2} s, frame_ms {}, gpu_ms {}, {cap_events} trace events, {cap_budget_errs} budget errors",
            cap.get("frame_ms").map(Json::to_string).unwrap_or_default(),
            cap.get("gpu_ms").map(Json::to_string).unwrap_or_default(),
        ));
        if let Some(tops) = cap.get("top_zones_by_self_ms").and_then(Json::as_array) {
            for z in tops.iter().take(6) {
                tally.cx.say(format!(
                    "  {}:{} self {} ms p95 {}",
                    text(z, "thread").unwrap_or("?"),
                    text(z, "path").unwrap_or("?"),
                    z.get("self_mean_ms").map(Json::to_string).unwrap_or_default(),
                    z.get("p95_ms").map(Json::to_string).unwrap_or_default(),
                ));
            }
        }
        let stopped_early_none = at(&cap, "stopped_early").is_none_or(Json::is_null);
        tally.check(
            cap_frames == FRAMES && stopped_early_none,
            "the capture recorded every frame",
        );

        let cap_path = text(&cap, "path").ok_or_else(|| format!("perf_capture missing path: {cap}"))?;
        let data_raw = std::fs::read_to_string(Path::new(cap_path))
            .map_err(|e| format!("{cap_path}: {e}"))?;
        let data = Json::parse(&data_raw).map_err(|e| format!("{cap_path}: {e}"))?;
        let data_frames = data
            .get("frames")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        tally.check(
            text(&data, "schema") == Some("specula.perf_capture/v1") && data_frames == cap_frames as usize,
            "capture file",
        );

        let trace_path =
            text(&cap, "trace_path").ok_or_else(|| format!("perf_capture missing trace_path: {cap}"))?;
        let trace_raw = std::fs::read_to_string(Path::new(trace_path))
            .map_err(|e| format!("{trace_path}: {e}"))?;
        let trace = Json::parse(&trace_raw).map_err(|e| format!("{trace_path}: {e}"))?;
        let events = trace.get("traceEvents").and_then(Json::as_array).unwrap_or(&[]);
        let names: BTreeSet<&str> = events.iter().filter_map(|e| text(e, "name")).collect();
        tally.check(
            names.contains("frame") && names.contains("thread_name") && events.len() == cap_events as usize,
            "the trace file has zones and thread names",
        );
        if !HEADLESS {
            tally.check(names.contains("scene"), "the trace has GPU passes");
        }
        summary_pairs.push(("perf_capture", cap));

        // Overhead check: offscreen captures with profiler off and on, alternating.
        let mut on = Vec::with_capacity(ROUNDS * 5);
        let mut off = Vec::with_capacity(ROUNDS * 5);
        for _ in 0..ROUNDS {
            m.call("perf_zones", Json::obj([("enabled", Json::Bool(false))]))?;
            for _ in 0..5 {
                off.push(timed_frame(&mut m, 640.0, 360.0)?);
            }
            m.call("perf_zones", Json::obj([("enabled", Json::Bool(true))]))?;
            for _ in 0..5 {
                on.push(timed_frame(&mut m, 640.0, 360.0)?);
            }
        }
        let off_med = median(&off);
        let on_med = median(&on);
        summary_pairs.push((
            "overhead_sight_frame_ms",
            Json::obj([("off_median", Json::Num(off_med)), ("on_median", Json::Num(on_med))]),
        ));
        tally.cx.say(format!(
            "overhead: sight_frame median off {off_med:.2} ms, on {on_med:.2} ms"
        ));

        let latest = m.json(
            "perf_zones",
            Json::obj([("thread", Json::from("main")), ("limit", Json::Num(500.0))]),
        )?;
        let main_zones: u64 = latest
            .get("zones")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|z| z.get("calls").and_then(Json::as_u64))
                    .sum()
            })
            .unwrap_or(0);
        summary_pairs.push(("zone_calls_per_frame", Json::Num(main_zones as f64)));
        tally.cx.say(format!(
            "zone calls in the latest frame (engine thread): {main_zones}"
        ));
        m.close();
        Ok::<(), String>(())
    };
    let (exit_code, log) = eng.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    summary_pairs.push((
        "validation_errors",
        val_errors.map_or(Json::Null, |n| Json::Num(n as f64)),
    ));
    summary_pairs.push(("clean_exit", Json::Bool(exit_code == Some(0))));
    inner?;

    tally.check(val_errors == Some(0), "no validation errors");
    tally.check(exit_code == Some(0), "clean shutdown");

    let sum_path = out.join("summary.json");
    let mut pretty = Json::obj(summary_pairs).to_pretty();
    pretty.push('\n');
    std::fs::write(&sum_path, pretty).map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish("perf_profile_check: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_median_for_odd_and_even_slices() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
    }

    #[test]
    fn checks_structured_budget_error_fields() {
        let ok = vec![Json::obj([
            ("error", Json::from("budget_exceeded")),
            ("metric", Json::from("frame_ms")),
            ("value", Json::Num(20.0)),
            ("budget", Json::Num(16.6)),
            ("unit", Json::from("ms")),
            ("adapter", Json::from("integrated")),
        ])];
        assert!(budget_errors_structured(&ok));
        assert!(budget_errors_structured(&[]));

        let missing = vec![Json::obj([("error", Json::from("budget_exceeded"))])];
        assert!(!budget_errors_structured(&missing));
    }

    #[test]
    fn globe_scales_radius_only() {
        let full = globe(1.0);
        let inner = globe(0.93);
        let p0 = full.as_array().unwrap()[0].as_array().unwrap();
        let q0 = inner.as_array().unwrap()[0].as_array().unwrap();
        assert!((q0[0].as_f64().unwrap() - p0[0].as_f64().unwrap() * 0.93).abs() < 1e-12);
        assert_eq!(q0[1].as_f64(), p0[1].as_f64());
    }
}
