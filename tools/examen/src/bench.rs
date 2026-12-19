//! Performance measurements and concurrency drills (`examen bench`).
//!
//! Ported from:
//! - `scripts/perf_baseline.py`  -> `examen bench baseline`
//! - `scripts/call_rate.py`      -> `examen bench call-rate`
//! - `scripts/stall_load.py`     -> `examen bench stall-load`
//! - `scripts/capture_drill.py`  -> `examen bench capture-drill`
//!
//! All measurements drive the engine over MCP (`ProcEngine` + `Mcp`) and emit ASCII summaries
//! and structured JSON reports. Zero `unsafe` code; clean `#[cfg(not(windows))]` parity.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use specula_core::Json;

use crate::cli::Args;
use crate::lava_lamps;
use crate::native::mcp::{exe_path, url_for, Mcp, ProcEngine};
use crate::run::{root, target_dir};

const HELP: &str = "\
usage: examen bench <baseline|call-rate|stall-load|capture-drill> [flags]

  baseline [--label NAME] [--skip-build] [--quick] [--adapters discrete,integrated]
           [--compare FILE] [--threshold 0.15] [--out DIR] [--exe PATH] [--port 7495] [--work DIR]
  call-rate [--port 7486] [--headless] [--adapter NAME] [--seconds 3] [--exe PATH] [--json OUT]
  stall-load [--exe PATH] [--port 7812] [--adapter integrated] [--seconds 60] [--label run]
  capture-drill <thru|orbits> [--exe PATH] [--port 7860] [--adapter integrated]
                [--agents 4] [--seconds 10] [--orbits 60] [--window] [--label run]
";

fn stamp_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let rem = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}-{:02}-{:02}", rem / 3600, (rem % 3600) / 60, rem % 60)
}

fn round_n(v: f64, digits: u32) -> f64 {
    let p = 10f64.powi(digits as i32);
    (v * p).round() / p
}

pub fn stats_ms(samples_s: &[f64]) -> Json {
    let mut ms: Vec<f64> = samples_s.iter().map(|s| s * 1000.0).collect();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = if ms.is_empty() {
        0.0
    } else if ms.len() % 2 == 1 {
        ms[ms.len() / 2]
    } else {
        (ms[ms.len() / 2 - 1] + ms[ms.len() / 2]) * 0.5
    };
    let p95 = if ms.is_empty() {
        0.0
    } else {
        let idx = ((0.95 * (ms.len() - 1) as f64).round() as usize).min(ms.len() - 1);
        ms[idx]
    };
    Json::obj([
        ("median", Json::Num(round_n(median, 3))),
        ("p95", Json::Num(round_n(p95, 3))),
        ("n", Json::Num(ms.len() as f64)),
    ])
}

fn git_state() -> Json {
    let repo = root();
    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(&repo)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&repo)
        .output()
        .is_ok_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty());
    Json::obj([("commit", Json::from(commit)), ("dirty", Json::Bool(dirty))])
}

fn flatten_numbers(val: &Json, prefix: &str, out: &mut Vec<(String, f64)>) {
    let Some(obj) = val.as_object() else { return };
    for (k, v) in obj {
        let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        if v.as_object().is_some() {
            if let Some(med) = v.get("median").and_then(Json::as_f64) {
                out.push((key, med));
            } else {
                flatten_numbers(v, &key, out);
            }
        } else if let Some(n) = v.as_f64() {
            out.push((key, n));
        }
    }
}

pub fn compare_baselines(old: &Json, new: &Json, threshold: f64) -> Vec<String> {
    let mut old_pairs = Vec::new();
    let mut new_pairs = Vec::new();
    flatten_numbers(old, "", &mut old_pairs);
    flatten_numbers(new, "", &mut new_pairs);
    let old_map: BTreeMap<String, f64> = old_pairs.into_iter().collect();
    let label = old.get("label").and_then(Json::as_str).unwrap_or("?");
    let commit = old.get("git").and_then(|g| g.get("commit")).and_then(Json::as_str).unwrap_or("?");
    let when = old.get("when").and_then(Json::as_str).unwrap_or("?");
    println!("\ncompare with {label} ({commit}, {when}):");
    let mut regressions = Vec::new();
    for (key, value) in new_pairs {
        if key.starts_with("machine") || key.starts_with("git") || key.ends_with("tests_passed") || key.ends_with("_errors") {
            continue;
        }
        let Some(&before) = old_map.get(&key) else { continue };
        if before == 0.0 {
            continue;
        }
        let change = (value - before) / before;
        let lower_is_better = key.ends_with("_s") || key.ends_with("_ms") || key.ends_with("_mb") || key.contains("ms") || key.contains("round_trip");
        let mark = if lower_is_better && change > threshold {
            regressions.push(key.clone());
            "  <-- slower"
        } else if lower_is_better && change < -threshold {
            "  faster"
        } else {
            ""
        };
        println!("  {key:55} {before:>10.3} -> {value:>10.3}  ({:+.0}%){mark}", change * 100.0);
    }
    regressions
}

fn fmt_pacing(p: Option<&Json>) -> String {
    let Some(p) = p.filter(|v| v.as_object().is_some()) else {
        return "n/a".to_owned();
    };
    let med = p.get("median_ms").and_then(Json::as_f64).unwrap_or(0.0);
    let p95 = p.get("p95_ms").and_then(Json::as_f64).unwrap_or(0.0);
    let max = p.get("max_ms").and_then(Json::as_f64).unwrap_or(0.0);
    let serve = p.get("serve").filter(|v| v.as_object().is_some()).map(|s| {
        let bl = if s.get("backlog").and_then(Json::as_bool) == Some(true) { "backlog " } else { "" };
        format!(
            " | {bl}period {} window {} margin {} refresh {} ms, late {} (ready {}) of {}, held {}",
            s.get("frame_period_ms").map_or("?".to_owned(), ToString::to_string),
            s.get("window_ms").map_or("?".to_owned(), ToString::to_string),
            s.get("margin_ms").map_or("?".to_owned(), ToString::to_string),
            s.get("refresh_ms").map_or("?".to_owned(), ToString::to_string),
            s.get("late_presents").map_or("?".to_owned(), ToString::to_string),
            s.get("late_but_ready").map_or("?".to_owned(), ToString::to_string),
            s.get("windows").map_or("?".to_owned(), ToString::to_string),
            s.get("held_for_next_window").map_or("?".to_owned(), ToString::to_string),
        )
    }).unwrap_or_default();
    format!("median {med} p95 {p95} max {max} ms{serve}")
}

fn read_pacing(m: &mut Mcp) -> Result<Option<Json>, String> {
    let pf = m.json("perf_frame", Json::obj([] as [(&str, Json); 0]))?;
    let Some(mut p) = pf.get("frame_pacing").cloned().filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    if let (Json::Obj(ref mut pairs), Some(serve)) = (&mut p, pf.get("serve").cloned().filter(|v| !v.is_null())) {
        pairs.push(("serve".to_owned(), serve));
    }
    Ok(Some(p))
}

fn run_timed(args: &[&str], env: &[(&str, &str)], cwd: &Path) -> Result<(f64, String, String, bool), String> {
    let t0 = Instant::now();
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]).current_dir(cwd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().map_err(|e| format!("{}: {e}", args[0]))?;
    Ok((
        t0.elapsed().as_secs_f64(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    ))
}

fn measure_baseline_engine(exe: &Path, adapter: &str, out_dir: &Path, quick: bool, port: u64) -> Result<Json, String> {
    let repo = root();
    let perf_toml = repo.join("perf.example.toml");
    let captures = out_dir.join("captures");
    std::fs::create_dir_all(&captures).map_err(|e| format!("{}: {e}", captures.display()))?;
    let cap_s = captures.to_string_lossy().into_owned();
    let perf_s = perf_toml.to_string_lossy().into_owned();
    let mut eng_args = vec!["--headless", "--adapter", adapter, "--captures", &cap_s];
    if perf_toml.is_file() {
        eng_args.extend(["--perf", &perf_s]);
    }
    let log = out_dir.join(format!("engine_{adapter}.log"));
    let t0 = Instant::now();
    let mut eng = ProcEngine::start(exe, port, &log, &eng_args, &repo)?;
    let startup_s = round_n(t0.elapsed().as_secs_f64(), 3);
    let mut m = eng.mcp("perf-baseline")?;
    let info = m.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
    let tools = m.tools()?;
    let gpu = info.get("gpu").and_then(|g| g.get("name")).and_then(Json::as_str).unwrap_or("unknown").to_owned();
    let validation = info.get("validation").cloned().unwrap_or(Json::Null);

    let n_rtt = if quick { 20 } else { 100 };
    let mut rtt = Vec::with_capacity(n_rtt);
    for _ in 0..n_rtt {
        let t = Instant::now();
        m.call("engine_info", Json::obj([] as [(&str, Json); 0]))?;
        rtt.push(t.elapsed().as_secs_f64());
    }
    let n_spawn = if quick { 100 } else { 500 };
    let mut spawn = Vec::with_capacity(n_spawn);
    for i in 0..n_spawn {
        let t = Instant::now();
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from(format!("bench_{i}"))),
                ("position", Json::arr([Json::Num((i % 25) as f64), Json::Num(0.0), Json::Num((i / 25) as f64)])),
                ("scale", Json::Num(0.5)),
            ]),
        )?;
        spawn.push(t.elapsed().as_secs_f64());
    }
    let mut pairs = vec![
        ("startup_s", Json::Num(startup_s)),
        ("gpu", Json::from(gpu)),
        ("validation", validation),
        ("mcp_round_trip_ms", stats_ms(&rtt)),
        ("spawn_call_ms", stats_ms(&spawn)),
    ];
    if tools.iter().any(|t| t == "world_batch") {
        let ops: Vec<Json> = (0..1000)
            .map(|i| {
                Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("batch_{i}"))),
                    ("position", Json::arr([Json::Num((i % 50) as f64), Json::Num(2.0), Json::Num((i / 50) as f64)])),
                ])
            })
            .collect();
        let t = Instant::now();
        m.call("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        pairs.push(("batch_spawn_1000_s", Json::Num(round_n(t.elapsed().as_secs_f64(), 3))));
    }
    let n_cap = if quick { 3 } else { 8 };
    let grid = Json::obj([
        ("eye", Json::arr([Json::Num(12.0), Json::Num(18.0), Json::Num(40.0)])),
        ("target", Json::arr([Json::Num(12.0), Json::Num(0.0), Json::Num(10.0)])),
        ("fov_y_deg", Json::Num(50.0)),
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("time_s", Json::Num(1.0)),
        ("max_subjects", Json::Num(1.0)),
    ]);
    let mut grid_s = Vec::with_capacity(n_cap);
    for _ in 0..n_cap {
        let t = Instant::now();
        m.frame(grid.clone())?;
        grid_s.push(t.elapsed().as_secs_f64());
    }
    pairs.push(("capture_grid_720p_ms", stats_ms(&grid_s)));

    lava_lamps::build(&mut m, false)?;
    for (name, w, h) in [("720p", 1280, 720), ("1080p", 1920, 1080)] {
        let shot = lava_lamps::shot_json(&lava_lamps::SHOTS[0], w, h);
        m.frame(shot.clone())?;
        let mut s = Vec::with_capacity(n_cap);
        for _ in 0..n_cap {
            let t = Instant::now();
            m.frame(shot.clone())?;
            s.push(t.elapsed().as_secs_f64());
        }
        pairs.push((if name == "720p" { "capture_lava_720p_ms" } else { "capture_lava_1080p_ms" }, stats_ms(&s)));
    }
    if tools.iter().any(|t| t == "perf_frame") {
        pairs.push(("perf_frame_lava", m.json("perf_frame", Json::obj([] as [(&str, Json); 0]))?));
    }
    if tools.iter().any(|t| t == "perf_memory") {
        pairs.push(("heap_lava", m.json("perf_memory", Json::obj([("limit", Json::Num(5.0))]))?));
    }
    if tools.iter().any(|t| t == "perf_zones") {
        let zones = m.json("perf_zones", Json::obj([("min_ms", Json::Num(0.01)), ("limit", Json::Num(40.0))]))?;
        let mut map = Vec::new();
        if let Some(arr) = zones.get("zones").and_then(Json::as_array) {
            for z in arr {
                let th = z.get("thread").and_then(Json::as_str).unwrap_or("");
                let path = z.get("path").and_then(Json::as_str).unwrap_or("");
                if let Some(p95) = z.get("p95_ms").and_then(Json::as_f64) {
                    map.push((format!("{th}:{path}"), Json::Num(p95)));
                }
            }
        }
        pairs.push(("cpu_zones_lava_p95_ms", Json::Obj(map.into_iter().collect())));
    }
    m.close();
    let (exit_code, shutdown_log) = eng.stop()?;
    let val_errs = ProcEngine::validation_errors(&shutdown_log).unwrap_or(0);
    pairs.push(("validation_errors", Json::Num(val_errs as f64)));
    pairs.push(("clean_exit", Json::Bool(exit_code == Some(0))));
    Ok(Json::obj(pairs))
}

fn cmd_baseline(mut args: Args) -> Result<i32, String> {
    let label = args.value("--label")?.unwrap_or_else(|| "manual".to_owned());
    let skip_build = args.flag("--skip-build");
    let quick = args.flag("--quick");
    let adapters_raw = args.value("--adapters")?.unwrap_or_else(|| "discrete,integrated".to_owned());
    let compare_path = args.value("--compare")?.map(PathBuf::from);
    let threshold: f64 = args.value("--threshold")?.map(|s| s.parse().map_err(|_| format!("invalid --threshold: {s}"))).transpose()?.unwrap_or(0.15);
    let out_dir = args.value("--out")?.map(PathBuf::from).unwrap_or_else(|| root().join("perf/baselines"));
    let exe_arg = args.value("--exe")?.map(PathBuf::from);
    let port = args.number("--port", 7495)?;
    let stamp = stamp_now();
    let work = args.value("--work")?.map(PathBuf::from).unwrap_or_else(|| target_dir().join("perf-baseline").join(&stamp));
    args.done()?;

    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let rustc = Command::new("rustc").arg("-V").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
    let mut build_obj = Vec::new();
    let exe = if let Some(p) = exe_arg {
        p
    } else {
        if !skip_build {
            let repo = root();
            let clean = target_dir().join("baseline-clean");
            let _ = std::fs::remove_dir_all(&clean);
            let clean_s = clean.to_string_lossy().into_owned();
            println!("build: clean debug workspace build ...");
            let (t, _, err, ok) = run_timed(&["cargo", "build", "--workspace", "--all-targets"], &[("CARGO_TARGET_DIR", &clean_s)], &repo)?;
            if !ok {
                return Err(err);
            }
            build_obj.push(("clean_debug_s", Json::Num(round_n(t, 2))));
            let _ = std::fs::remove_dir_all(&clean);
            println!("build: release engine ...");
            let (t, _, err, ok) = run_timed(&["cargo", "build", "-p", "specula", "--release"], &[], &repo)?;
            if !ok {
                return Err(err);
            }
            build_obj.push(("release_engine_build_s", Json::Num(round_n(t, 2))));
        } else {
            let (_, _, err, ok) = run_timed(&["cargo", "build", "-p", "specula", "--release", "-q"], &[], &root())?;
            if !ok {
                return Err(err);
            }
        }
        exe_path("specula", true)
    };
    let mut engines = Vec::new();
    let mut status = 0;
    for name in adapters_raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        println!("engine: {name} ...");
        match measure_baseline_engine(&exe, name, &work, quick, port) {
            Ok(j) => {
                if j.get("validation_errors").and_then(Json::as_u64).unwrap_or(0) > 0 || j.get("clean_exit").and_then(Json::as_bool) != Some(true) {
                    status = 1;
                }
                engines.push((name.to_owned(), j));
            }
            Err(e) => {
                status = 1;
                engines.push((name.to_owned(), Json::obj([("error", Json::from(e))])));
            }
        }
    }
    let result = Json::obj([
        ("schema", Json::from("specula.baseline/v1")),
        ("when", Json::from(stamp.as_str())),
        ("label", Json::from(label.as_str())),
        ("git", git_state()),
        ("rustc", Json::from(rustc)),
        ("build", Json::obj(build_obj)),
        ("engine", Json::Obj(engines.into_iter().collect())),
    ]);
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let path = out_dir.join(format!("{stamp}-{label}.json"));
    std::fs::write(&path, format!("{}\n", result.to_pretty())).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("\nsaved {}", path.display());
    if let Some(cmp) = compare_path {
        let old = Json::parse(&std::fs::read_to_string(&cmp).map_err(|e| format!("{}: {e}", cmp.display()))?).map_err(|e| format!("{}: {e:?}", cmp.display()))?;
        let regs = compare_baselines(&old, &result, threshold);
        if !regs.is_empty() {
            println!("{} metric(s) regressed by more than {:.0}%", regs.len(), threshold * 100.0);
            if status == 0 {
                status = 2;
            }
        }
    }
    Ok(status)
}

fn rate_loop(c: &mut Mcp, seconds: f64, mut f: impl FnMut(&mut Mcp, usize) -> Result<(), String>) -> Result<Json, String> {
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    let mut lats = Vec::new();
    let mut n = 0usize;
    while Instant::now() < deadline {
        let t = Instant::now();
        f(c, n)?;
        lats.push(t.elapsed().as_secs_f64());
        n += 1;
    }
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pick = |q: f64| -> f64 {
        if lats.is_empty() { 0.0 } else { round_n(lats[((q * lats.len() as f64) as usize).min(lats.len() - 1)] * 1000.0, 3) }
    };
    Ok(Json::obj([
        ("calls", Json::Num(n as f64)),
        ("calls_per_s", Json::Num(round_n(n as f64 / seconds.max(0.001), 1))),
        ("p50_ms", Json::Num(pick(0.5))),
        ("p95_ms", Json::Num(pick(0.95))),
    ]))
}

fn cmd_call_rate(mut args: Args) -> Result<i32, String> {
    let port = args.number("--port", 7486)?;
    let headless = args.flag("--headless");
    let adapter = args.value("--adapter")?;
    let seconds: f64 = args.value("--seconds")?.map(|s| s.parse().map_err(|_| format!("invalid --seconds: {s}"))).transpose()?.unwrap_or(3.0);
    let exe_arg = args.value("--exe")?.map(PathBuf::from);
    let json_out = args.value("--json")?.map(PathBuf::from);
    args.done()?;
    if port == 7471 {
        return Err("never measure on 7471 (the interactive engine's port)".to_owned());
    }
    let exe = exe_arg.unwrap_or_else(|| exe_path("specula", true));
    let work = target_dir().join("call-rate").join(stamp_now());
    let cap_s = work.join("captures").to_string_lossy().into_owned();
    let wld_s = work.join("worlds").to_string_lossy().into_owned();
    std::fs::create_dir_all(work.join("captures")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(work.join("worlds")).map_err(|e| e.to_string())?;
    let mut eng_args = vec!["--captures", &cap_s, "--worlds", &wld_s];
    if headless {
        eng_args.push("--headless");
    }
    if let Some(ref a) = adapter {
        eng_args.extend(["--adapter", a.as_str()]);
    }
    let mut eng = ProcEngine::start(&exe, port, &work.join("engine.log"), &eng_args, &work)?;
    let mut c = eng.mcp("call-rate")?;
    for i in 0..20 {
        c.call("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from(format!("c{i}"))), ("position", Json::arr([Json::Num(i as f64 * 1.5), Json::Num(0.5), Json::Num(0.0)]))]))?;
    }
    thread::sleep(Duration::from_millis(2500));
    let idle = read_pacing(&mut c)?;
    println!("{:12} {:>8}          frame pacing {}", "idle", "", fmt_pacing(idle.as_ref()));
    let mut tools = Vec::new();
    for name in ["engine_info", "world_query", "world_set", "world_spawn"] {
        let mut r = rate_loop(&mut c, seconds, |cl, n| match name {
            "engine_info" => cl.call("engine_info", Json::obj([] as [(&str, Json); 0])).map(|_| ()),
            "world_query" => cl.call("world_query", Json::obj([("limit", Json::Num(20.0))])).map(|_| ()),
            "world_set" => cl.call("world_set", Json::obj([("name", Json::from("c0")), ("position", Json::arr([Json::Num(0.0), Json::Num(0.5 + (n % 10) as f64 * 0.1), Json::Num(0.0)]))])).map(|_| ()),
            _ => cl.call("world_spawn", Json::obj([("shape", Json::from("cube")), ("position", Json::arr([Json::Num((n % 50) as f64), Json::Num(3.0), Json::Num(-((n / 50) as f64))]))])).map(|_| ()),
        })?;
        let p = read_pacing(&mut c)?;
        println!(
            "{name:12} {:>8} calls/s  p50 {} ms  p95 {} ms  frame pacing {}",
            r.get("calls_per_s").map_or("0".to_owned(), ToString::to_string),
            r.get("p50_ms").map_or("0".to_owned(), ToString::to_string),
            r.get("p95_ms").map_or("0".to_owned(), ToString::to_string),
            fmt_pacing(p.as_ref())
        );
        if let Json::Obj(ref mut pairs) = r {
            pairs.push(("frame_pacing".to_owned(), p.unwrap_or(Json::Null)));
        }
        tools.push((name.to_owned(), r));
    }
    c.close();
    let (exit_code, log) = eng.stop()?;
    let val_errs = ProcEngine::validation_errors(&log).unwrap_or(0);
    println!("engine exit {exit_code:?}, validation errors {val_errs}");
    let results = Json::obj([
        ("schema", Json::from("specula.call_rate/v1")),
        ("windowed", Json::Bool(!headless)),
        ("adapter", adapter.map_or(Json::Null, Json::from)),
        ("seconds", Json::Num(seconds)),
        ("frame_pacing_idle", idle.unwrap_or(Json::Null)),
        ("tools", Json::Obj(tools.into_iter().collect())),
        ("validation_errors", Json::Num(val_errs as f64)),
    ]);
    if let Some(out) = json_out {
        if let Some(parent) = out.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&out, format!("{}\n", results.to_pretty())).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(0)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
        let e = entry.map_err(|err| err.to_string())?;
        let p = e.path();
        let target = dst.join(e.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else {
            std::fs::copy(&p, &target).map_err(|err| format!("{}: {err}", target.display()))?;
        }
    }
    Ok(())
}

fn cmd_stall_load(mut args: Args) -> Result<i32, String> {
    let exe_arg = args.value("--exe")?.map(PathBuf::from);
    let port = args.number("--port", 7812)?;
    let adapter = args.value("--adapter")?.unwrap_or_else(|| "integrated".to_owned());
    let seconds: f64 = args.value("--seconds")?.map(|s| s.parse().map_err(|_| format!("invalid --seconds: {s}"))).transpose()?.unwrap_or(60.0);
    let label = args.value("--label")?.unwrap_or_else(|| "run".to_owned());
    args.done()?;

    let exe = exe_arg.unwrap_or_else(|| exe_path("sepulcra", true));
    let out = target_dir().join("stall-load");
    let work = out.join(format!("work-{label}"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let assets = work.join("assets");
    copy_dir_recursive(&root().join("games/sepulcra/assets"), &assets)?;
    let cap_s = work.join("captures").to_string_lossy().into_owned();
    let wld_s = work.join("worlds").to_string_lossy().into_owned();
    let ast_s = assets.to_string_lossy().into_owned();
    let eng_args = [
        "--adapter", &adapter, "--lead", "stall_lead", "--size", "1280x720",
        "--captures", &cap_s, "--worlds", &wld_s, "--assets", &ast_s,
        "--", "--seed", "7", "--intro", "off", "--title", "off",
    ];
    let eng = ProcEngine::start(&exe, port, &work.join("engine.log"), &eng_args, &root())?;
    let mut lead = eng.mcp("stall-lead")?;
    lead.hello("stall_lead", "lead", None)?;
    thread::sleep(Duration::from_secs(3));
    let mut lease = lead.json("lease_take", Json::obj([("kind", Json::from("scratch")), ("lease_s", Json::Num(600.0))]))?;
    let stop = Arc::new(AtomicBool::new(false));
    let samples: Arc<Mutex<Vec<Json>>> = Arc::new(Mutex::new(Vec::new()));
    let stop_p = stop.clone();
    let samples_p = samples.clone();
    let poller = thread::spawn(move || {
        let Ok(mut poll) = Mcp::connect(&url_for(port), "stall-poll", true, Some("all")) else { return };
        while !stop_p.load(Ordering::Relaxed) {
            let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| round_n(d.as_secs_f64(), 2));
            let s = match poll.json("perf_frame", Json::obj([] as [(&str, Json); 0])) {
                Ok(p) => {
                    let fp = p.get("frame_pacing");
                    Json::obj([
                        ("t", Json::Num(t)),
                        ("max_ms", fp.and_then(|x| x.get("max_ms")).cloned().unwrap_or(Json::Null)),
                        ("p95_ms", fp.and_then(|x| x.get("p95_ms")).cloned().unwrap_or(Json::Null)),
                        ("median_ms", fp.and_then(|x| x.get("median_ms")).cloned().unwrap_or(Json::Null)),
                    ])
                }
                Err(e) => Json::obj([("t", Json::Num(t)), ("error", Json::from(e.chars().take(200).collect::<String>()))]),
            };
            if let Ok(mut g) = samples_p.lock() {
                g.push(s);
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    let mut calls = Vec::new();
    let mut round_no = 0usize;
    while Instant::now() < deadline {
        round_no += 1;
        let scratch = PathBuf::from(lease.get("dir").and_then(Json::as_str).unwrap_or(""));
        for i in 0..20_000 {
            let sub = scratch.join(format!("d{}", i / 1000));
            if i % 1000 == 0 {
                let _ = std::fs::create_dir_all(&sub);
            }
            let _ = std::fs::write(sub.join(format!("f{i}.bin")), [b'x'; 64]);
        }
        let note_text = Json::obj([("round", Json::Num(round_no as f64)), ("n", Json::from("n".repeat(100_000)))]).to_string();
        let lid = lease.get("id").cloned().unwrap_or(Json::Null);
        let heavy = [
            ("sight_frame", Json::obj([("width", Json::Num(2048.0)), ("height", Json::Num(2048.0))])),
            ("sight_orbit", Json::obj([("point", Json::arr([Json::Num(0.0), Json::Num(2.0), Json::Num(0.0)])), ("views", Json::Num(12.0)), ("tile_width", Json::Num(512.0)), ("tile_height", Json::Num(512.0))])),
            ("anim_filmstrip", Json::obj([("recipe", Json::from("recipes/shambler.json")), ("frames", Json::Num(16.0)), ("tile", Json::Num(256.0))])),
            ("anim_check", Json::obj([("recipe", Json::from("recipes/shambler.json"))])),
            ("world_save", Json::obj([("name", Json::from(format!("stall_{label}")))])),
            ("world_hash", Json::obj([("verify", Json::Bool(true))])),
            ("lease_release", Json::obj([("id", lid), ("delete", Json::Bool(true))])),
            ("project_write", Json::obj([("path", Json::from("assets/recipes/zz_stall_note.json")), ("text", Json::from(note_text))])),
        ];
        for (tool, targs) in heavy {
            let t = Instant::now();
            let (is_err, body) = lead.call_json(tool, targs)?;
            calls.push(Json::obj([
                ("tool", Json::from(tool)),
                ("s", Json::Num(round_n(t.elapsed().as_secs_f64(), 3))),
                ("error", if is_err { body.get("error").cloned().unwrap_or(Json::from("error")) } else { Json::Null }),
            ]));
        }
        lease = lead.json("lease_take", Json::obj([("kind", Json::from("scratch")), ("lease_s", Json::Num(600.0))]))?;
    }
    stop.store(true, Ordering::Relaxed);
    let _ = poller.join();
    lead.close();
    drop(eng);
    let collected = samples.lock().map(|g| g.clone()).unwrap_or_default();
    let worst = collected.iter().filter_map(|s| s.get("max_ms").and_then(Json::as_f64)).fold(None::<f64>, |a, b| Some(a.map_or(b, |x| x.max(b))));
    let mut p95s: Vec<f64> = collected.iter().filter_map(|s| s.get("p95_ms").and_then(Json::as_f64)).collect();
    p95s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med_p95 = (!p95s.is_empty()).then(|| p95s[p95s.len() / 2]);
    let summary = Json::obj([
        ("label", Json::from(label.as_str())),
        ("seconds", Json::Num(seconds)),
        ("rounds", Json::Num(round_no as f64)),
        ("worst_frame_ms", worst.map_or(Json::Null, Json::Num)),
        ("median_of_p95_ms", med_p95.map_or(Json::Null, Json::Num)),
        ("samples", Json::Arr(collected)),
        ("calls", Json::Arr(calls)),
    ]);
    let path = out.join(format!("{label}.json"));
    std::fs::write(&path, format!("{}\n", summary.to_pretty())).map_err(|e| e.to_string())?;
    println!("{label}: worst window frame {worst:?} ms; median p95 {med_p95:?} ms, {round_no} rounds");
    println!("results: {}", path.display());
    Ok(0)
}

fn cmd_capture_drill(mut args: Args) -> Result<i32, String> {
    let exe_arg = args.value("--exe")?.map(PathBuf::from);
    let port = args.number("--port", 7860)?;
    let adapter = args.value("--adapter")?.unwrap_or_else(|| "integrated".to_owned());
    let agents_n = args.number("--agents", 4)? as usize;
    let seconds: f64 = args.value("--seconds")?.map(|s| s.parse().map_err(|_| format!("invalid --seconds: {s}"))).transpose()?.unwrap_or(10.0);
    let orbits_n = args.number("--orbits", 60)? as usize;
    let window = args.flag("--window");
    let label = args.value("--label")?.unwrap_or_else(|| "run".to_owned());
    let rest = args.rest();
    let mode = match rest.as_slice() {
        [m] if m == "thru" || m == "orbits" => m.as_str(),
        _ => return Err("usage: examen bench capture-drill <thru|orbits> [flags]".to_owned()),
    };
    let exe = exe_arg.unwrap_or_else(|| exe_path("specula", true));
    let out = target_dir().join("capture-drill").join(format!("{mode}-{label}"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let cap_s = out.join("captures").to_string_lossy().into_owned();
    let mut eng_args = vec!["--captures", &cap_s, "--adapter", &adapter];
    if mode == "orbits" || !window {
        eng_args.push("--headless");
    }
    let _eng = ProcEngine::start(&exe, port, &out.join("engine.log"), &eng_args, &root())?;
    let ops: Vec<Json> = (0..100)
        .map(|i| {
            Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("cube")),
                ("name", Json::from(format!("c{i}"))),
                ("position", Json::arr([Json::Num((i % 10) as f64), Json::Num(0.0), Json::Num((i / 10) as f64)])),
            ])
        })
        .collect();
    let mut setup = Mcp::connect(&url_for(port), "drill-setup", true, Some("all"))?;
    setup.hello("setup", "builder", None)?;
    setup.call("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    let res = if mode == "thru" {
        setup.call("sight_frame", Json::obj([("width", Json::Num(320.0)), ("height", Json::Num(180.0))]))?;
        let lat = Arc::new(Mutex::new(Vec::<f64>::new()));
        let orb = Arc::new(Mutex::new(Vec::<f64>::new()));
        let errs = Arc::new(Mutex::new(Vec::<String>::new()));
        let deadline = Instant::now() + Duration::from_secs_f64(seconds);
        let mut handles = Vec::new();
        for k in 0..agents_n {
            let (lat, errs) = (lat.clone(), errs.clone());
            handles.push(thread::spawn(move || {
                let Ok(mut ag) = Mcp::connect(&url_for(port), &format!("drill-{k}"), true, Some("all")) else { return };
                let _ = ag.hello(&format!("agent{k}"), "builder", None);
                while Instant::now() < deadline {
                    let t = Instant::now();
                    match ag.call("sight_frame", Json::obj([("width", Json::Num(320.0)), ("height", Json::Num(180.0)), ("eye", Json::arr([Json::Num(5.0), Json::Num(6.0), Json::Num(12.0)])), ("target", Json::arr([Json::Num(5.0), Json::Num(0.0), Json::Num(5.0)]))])) {
                        Ok(_) => {
                            if let Ok(mut g) = lat.lock() { g.push(t.elapsed().as_secs_f64()); }
                        }
                        Err(e) => {
                            if let Ok(mut g) = errs.lock() { g.push(e.chars().take(120).collect()); }
                        }
                    }
                }
            }));
        }
        let (orb_c, errs_c) = (orb.clone(), errs.clone());
        handles.push(thread::spawn(move || {
            let Ok(mut o) = Mcp::connect(&url_for(port), "drill-orbit", true, Some("all")) else { return };
            let _ = o.hello("orbiter", "builder", None);
            while Instant::now() < deadline {
                let t = Instant::now();
                match o.call("sight_orbit", Json::obj([("point", Json::arr([Json::Num(5.0), Json::Num(0.0), Json::Num(5.0)])), ("views", Json::Num(12.0)), ("tile_width", Json::Num(256.0)), ("tile_height", Json::Num(256.0))])) {
                    Ok(_) => {
                        if let Ok(mut g) = orb_c.lock() { g.push(t.elapsed().as_secs_f64()); }
                    }
                    Err(e) => {
                        if let Ok(mut g) = errs_c.lock() { g.push(e.chars().take(120).collect()); }
                    }
                }
            }
        }));
        for h in handles {
            let _ = h.join();
        }
        let mut lats = lat.lock().map(|g| g.clone()).unwrap_or_default();
        lats.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut orbs = orb.lock().map(|g| g.clone()).unwrap_or_default();
        orbs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let el = errs.lock().map(|g| g.clone()).unwrap_or_default();
        let fps = round_n(lats.len() as f64 / seconds.max(0.001), 1);
        let med_ms = (!lats.is_empty()).then(|| (lats[lats.len() / 2] * 1000.0).round());
        let p95_ms = (!lats.is_empty()).then(|| (lats[((lats.len() as f64 * 0.95) as usize).min(lats.len() - 1)] * 1000.0).round());
        let orb_med = (!orbs.is_empty()).then(|| round_n(orbs[orbs.len() / 2], 3));
        println!("sight_frame: {fps}/s, median {med_ms:?} ms, p95 {p95_ms:?} ms; sight_orbit(12): {} done, median {orb_med:?} s; errors {}", orbs.len(), el.len());
        Json::obj([
            ("frames_per_s", Json::Num(fps)),
            ("median_ms", med_ms.map_or(Json::Null, Json::Num)),
            ("p95_ms", p95_ms.map_or(Json::Null, Json::Num)),
            ("orbits", Json::Num(orbs.len() as f64)),
            ("orbit_median_s", orb_med.map_or(Json::Null, Json::Num)),
            ("errors", Json::Num(el.len() as f64)),
            ("first_errors", Json::arr(el.into_iter().take(2).map(Json::from))),
        ])
    } else {
        let ok_n = Arc::new(Mutex::new(0usize));
        let err_n = Arc::new(Mutex::new(0usize));
        let mut handles = Vec::new();
        for i in 0..orbits_n {
            let (ok_n, err_n) = (ok_n.clone(), err_n.clone());
            handles.push(thread::spawn(move || {
                let Ok(mut ag) = Mcp::connect(&url_for(port), &format!("drill-orb{}", i % 8), true, Some("all")) else {
                    if let Ok(mut g) = err_n.lock() { *g += 1; }
                    return;
                };
                let _ = ag.hello(&format!("orbiter{}", i % 8), "builder", None);
                match ag.call_json("sight_orbit", Json::obj([("point", Json::arr([Json::Num(5.0), Json::Num(0.0), Json::Num(5.0)])), ("views", Json::Num(12.0)), ("tile_width", Json::Num(700.0)), ("tile_height", Json::Num(700.0))])) {
                    Ok((false, _)) => {
                        if let Ok(mut g) = ok_n.lock() { *g += 1; }
                    }
                    _ => {
                        if let Ok(mut g) = err_n.lock() { *g += 1; }
                    }
                }
            }));
        }
        let mut peak = 0.0f64;
        while handles.iter().any(|h| !h.is_finished()) {
            if let Ok(mem) = setup.json("perf_memory", Json::obj([] as [(&str, Json); 0])) {
                if let Some(p) = mem.get("peak_mb").and_then(Json::as_f64) {
                    peak = peak.max(p);
                }
            }
            thread::sleep(Duration::from_millis(500));
        }
        for h in handles {
            let _ = h.join();
        }
        let ok_count = ok_n.lock().map(|g| *g).unwrap_or(0);
        let err_count = err_n.lock().map(|g| *g).unwrap_or(0);
        println!("sight_orbit x{orbits_n}: {ok_count} ok, {err_count} errors; heap peak {peak} MB");
        Json::obj([("ok", Json::Num(ok_count as f64)), ("errors", Json::Num(err_count as f64)), ("peak_mb", Json::Num(peak))])
    };
    let report = out.parent().unwrap_or(&out).join(format!("{mode}-{label}.json"));
    std::fs::write(&report, format!("{}\n", res.to_pretty())).map_err(|e| e.to_string())?;
    Ok(0)
}

pub fn main(args: Args) -> i32 {
    let mut rest = args.rest();
    if rest.is_empty() || matches!(rest[0].as_str(), "help" | "--help" | "-h") {
        print!("{HELP}");
        return 0;
    }
    let sub = rest.remove(0);
    let sub_args = Args::new(rest);
    let res = match sub.as_str() {
        "baseline" => cmd_baseline(sub_args),
        "call-rate" => cmd_call_rate(sub_args),
        "stall-load" => cmd_stall_load(sub_args),
        "capture-drill" => cmd_capture_drill(sub_args),
        other => Err(format!("unknown bench subcommand {other:?}\n\n{HELP}")),
    };
    match res {
        Ok(code) => code,
        Err(e) => {
            println!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_and_baseline_compare_detect_regressions() {
        let s = stats_ms(&[0.010, 0.020, 0.030, 0.040, 0.100]);
        assert_eq!(s.get("median").and_then(Json::as_f64), Some(30.0));
        assert_eq!(s.get("n").and_then(Json::as_u64), Some(5));
        let old = Json::obj([
            ("label", Json::from("before")),
            ("engine", Json::obj([("integrated", Json::obj([("startup_s", Json::Num(1.0)), ("capture_lava_720p_ms", Json::obj([("median", Json::Num(10.0))]))]))])),
        ]);
        let new = Json::obj([
            ("label", Json::from("after")),
            ("engine", Json::obj([("integrated", Json::obj([("startup_s", Json::Num(1.05)), ("capture_lava_720p_ms", Json::obj([("median", Json::Num(15.0))]))]))])),
        ]);
        let regs = compare_baselines(&old, &new, 0.15);
        assert_eq!(regs, ["engine.integrated.capture_lava_720p_ms"]);
    }
}
