//! `model_stress_check`: foundation F3 stress check over MCP (ported from
//! `scripts/model_stress.py`).
//!
//! Runs the `model_stress` example game (500 persistent stone model entities plus 500 transient
//! model enemies moved every tick and eased every frame), measures `sim_tick`, `game_frame`,
//! `draw_list`, `frame_pacing`, GPU passes, draw counts and LOD histogram via `perf_frame`, and
//! checks that transient enemies keep the world hash steady, leave no unsaved changes, and keep
//! the game journal quiet. Zero validation errors at shutdown.

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::{root, target_dir};

const DEFAULT_COUNT: u64 = 500;
const MEASURE_SECS: f64 = 6.0;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn example_exe() -> std::path::PathBuf {
    let name = if cfg!(windows) {
        "model_stress.exe"
    } else {
        "model_stress"
    };
    target_dir().join("debug").join("examples").join(name)
}

fn format_series(perf: &Json, name: &str) -> String {
    let Some(s) = perf.get(name) else {
        return "n/a".to_owned();
    };
    if s.is_null() {
        return "n/a".to_owned();
    }
    let mean = s.get("mean_ms").and_then(Json::as_f64).unwrap_or(0.0);
    let p95 = s.get("p95_ms").and_then(Json::as_f64).unwrap_or(0.0);
    let max = s.get("max_ms").and_then(Json::as_f64).unwrap_or(0.0);
    let samples = s.get("samples").and_then(Json::as_u64).unwrap_or(0);
    format!("mean {mean:.3} ms, p95 {p95:.3} ms, max {max:.3} ms ({samples} samples)")
}

fn build_args(assets: &Path, captures: &Path, count: u64, headless: bool, adapter: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "--assets".to_owned(),
        assets.to_string_lossy().into_owned(),
        "--captures".to_owned(),
        captures.to_string_lossy().into_owned(),
        "--size".to_owned(),
        "1600x900".to_owned(),
    ];
    if headless {
        args.push("--headless".to_owned());
    }
    if let Some(ad) = adapter {
        args.push("--adapter".to_owned());
        args.push(ad.to_owned());
    }
    args.push("--".to_owned());
    args.push("--count".to_owned());
    args.push(count.to_string());
    args
}

fn spawn_ok(status: &Json, count: u64) -> bool {
    status.get("failures").and_then(Json::as_u64) == Some(0)
        && status.get("stones").and_then(Json::as_u64) == Some(count)
        && status.get("enemies").and_then(Json::as_u64) == Some(count)
}

fn hash_steady(h0: &Json, h1: &Json) -> bool {
    let s0 = h0.get("state_hash");
    let s1 = h1.get("state_hash");
    let t0 = h0.get("tick").and_then(Json::as_u64);
    let t1 = h1.get("tick").and_then(Json::as_u64);
    matches!((s0, s1, t0, t1), (Some(a), Some(b), Some(x), Some(y)) if a == b && y > x)
}

fn run_stress(mcp: &mut Mcp, tally: &mut Tally<'_>, out: &Path, count: u64, startup_s: f64) -> Result<(), String> {
    let info = mcp.json("engine_info", empty_obj())?;
    let status = at(&info, "game.status")
        .ok_or_else(|| format!("engine_info missing game.status: {info}"))?;
    let gpu_name = text(&info, "gpu.name").unwrap_or("?");
    let stones = status.get("stones").and_then(Json::as_u64).unwrap_or(0);
    let enemies = status.get("enemies").and_then(Json::as_u64).unwrap_or(0);
    let spawn_ms = status.get("spawn_ms").and_then(Json::as_f64).unwrap_or(0.0);
    tally.cx.say(format!(
        "gpu: {gpu_name}; spawned {stones} stones + {enemies} transient enemies in {spawn_ms:.1} ms (engine start to MCP: {startup_s:.1} s)"
    ));
    tally.check(spawn_ok(status, count), "every spawn worked");

    let h0 = mcp.json("world_hash", empty_obj())?;
    std::thread::sleep(Duration::from_secs_f64(MEASURE_SECS));
    let perf = mcp.json("perf_frame", empty_obj())?;
    let h1 = mcp.json("world_hash", empty_obj())?;
    let info = mcp.json("engine_info", empty_obj())?;
    let cap = mcp.frame(Json::obj([
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("max_subjects", Json::Num(5.0)),
    ]))?;
    let cap_path = text(&cap, "image.path").unwrap_or("?");
    let cap_models = cap.get("models").map(Json::to_string).unwrap_or_default();
    tally.cx.say(format!("capture: {cap_path}  models {cap_models}"));

    tally.cx.say(format!(
        "sim_tick   ({count} transient moves): {}",
        format_series(&perf, "sim_tick")
    ));
    tally.cx.say(format!(
        "game_frame ({count} transient eases): {}",
        format_series(&perf, "game_frame")
    ));
    tally.cx.say(format!(
        "draw_list  ({} models): {}",
        2 * count,
        format_series(&perf, "draw_list")
    ));
    tally.cx.say(format!(
        "frame pacing: {}",
        format_series(&perf, "frame_pacing")
    ));
    for path_key in ["window", "offscreen"] {
        if let Some(s) = perf.get(path_key).filter(|v| !v.is_null()) {
            let total = at(s, "gpu.total_ms").map(Json::to_string).unwrap_or_default();
            let passes = at(s, "gpu.passes").map(Json::to_string).unwrap_or_default();
            let cpu = s.get("cpu").map(Json::to_string).unwrap_or_default();
            let draws = s.get("draws").map(Json::to_string).unwrap_or_default();
            tally.cx.say(format!(
                "{path_key}: gpu {total} ms {passes}, cpu {cpu}, draws {draws}"
            ));
        }
    }
    let models_win = at(&perf, "models.window").map(Json::to_string).unwrap_or_default();
    let models_gpu = at(&perf, "models.gpu").map(Json::to_string).unwrap_or_default();
    let errors = perf.get("errors").map(Json::to_string).unwrap_or_default();
    tally.cx.say(format!("models: {models_win}  gpu {models_gpu}"));
    tally.cx.say(format!("errors: {errors}"));

    let tick_samples = at(&perf, "sim_tick.samples").and_then(Json::as_u64).unwrap_or(0);
    tally.check(tick_samples > 0, "ticks ran");
    let t0 = h0.get("tick").and_then(Json::as_u64).unwrap_or(0);
    let t1 = h1.get("tick").and_then(Json::as_u64).unwrap_or(0);
    tally.check(
        hash_steady(&h0, &h1),
        format!("state hash steady over {} ticks of moving enemies", t1.saturating_sub(t0)),
    );
    let unsaved = at(&info, "world.unsaved_changes").and_then(Json::as_bool).unwrap_or(false);
    let world_name_none = at(&info, "world.name").is_none_or(Json::is_null);
    tally.check(!unsaved || world_name_none, "no unsaved changes from presentation");
    let transient = at(&info, "world.transient_entities").and_then(Json::as_u64).unwrap_or(0);
    tally.check(transient == count, format!("{transient} transient entities"));
    let game_entries = at(&info, "swarm.journal.game_entries").and_then(Json::as_u64).unwrap_or(u64::MAX);
    tally.check(
        game_entries <= 2,
        format!("journal quiet: {game_entries} game entries (start only)"),
    );

    let perf_path = out.join("perf.json");
    std::fs::write(&perf_path, perf.to_pretty())
        .map_err(|e| format!("{}: {e}", perf_path.display()))?;
    Ok(())
}

pub fn model_stress_check(cx: &mut Cx) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("port 7471 belongs to the live engine; pick another".to_owned());
    }
    let exe = example_exe();
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p specula --example model_stress",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = root().join("games").join("sepulcra").join("assets");
    let captures = out.join("captures");
    let args_owned = build_args(&assets, &captures, DEFAULT_COUNT, false, None);
    let args_ref: Vec<&str> = args_owned.iter().map(String::as_str).collect();
    let log_path = out.join("engine.log");
    let port = cx.port;
    let started = Instant::now();
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args_ref, &root())?;
    let startup_s = started.elapsed().as_secs_f64();

    let mut tally = Tally::new(cx);
    let body_res = {
        let mut mcp = engine.mcp("model-stress")?;
        let r = run_stress(&mut mcp, &mut tally, &out, DEFAULT_COUNT, startup_s);
        mcp.close();
        r
    };
    let (_, log) = engine.stop()?;
    body_res?;
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(
        val_errors == Some(0),
        format!("validation errors at shutdown: {val_errors:?}"),
    );
    tally.finish("model stress: all checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_perf_series_and_missing_values() {
        let perf = Json::obj([
            (
                "sim_tick",
                Json::obj([
                    ("mean_ms", Json::Num(1.2345)),
                    ("p95_ms", Json::Num(2.5)),
                    ("max_ms", Json::Num(4.0)),
                    ("samples", Json::Num(300.0)),
                ]),
            ),
            ("empty", Json::Null),
        ]);
        assert_eq!(
            format_series(&perf, "sim_tick"),
            "mean 1.234 ms, p95 2.500 ms, max 4.000 ms (300 samples)"
        );
        assert_eq!(format_series(&perf, "empty"), "n/a");
        assert_eq!(format_series(&perf, "missing"), "n/a");
    }

    #[test]
    fn evaluates_spawn_and_hash_steady_checks() {
        let ok_status = Json::obj([
            ("failures", Json::Num(0.0)),
            ("stones", Json::Num(500.0)),
            ("enemies", Json::Num(500.0)),
        ]);
        assert!(spawn_ok(&ok_status, 500));
        assert!(!spawn_ok(&ok_status, 100));

        let bad_status = Json::obj([
            ("failures", Json::Num(1.0)),
            ("stones", Json::Num(500.0)),
            ("enemies", Json::Num(500.0)),
        ]);
        assert!(!spawn_ok(&bad_status, 500));

        let h0 = Json::obj([("state_hash", Json::from("abc")), ("tick", Json::Num(10.0))]);
        let h1 = Json::obj([("state_hash", Json::from("abc")), ("tick", Json::Num(42.0))]);
        let h_same_tick = Json::obj([("state_hash", Json::from("abc")), ("tick", Json::Num(10.0))]);
        let h_diff = Json::obj([("state_hash", Json::from("def")), ("tick", Json::Num(42.0))]);
        assert!(hash_steady(&h0, &h1));
        assert!(!hash_steady(&h0, &h_same_tick));
        assert!(!hash_steady(&h0, &h_diff));
    }

    #[test]
    fn builds_engine_and_example_args() {
        let args = build_args(Path::new("assets"), Path::new("caps"), 250, true, Some("integrated"));
        assert!(args.contains(&"--headless".to_owned()));
        assert!(args.contains(&"integrated".to_owned()));
        let sep = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(&args[sep + 1..], &["--count", "250"]);

        let exe = example_exe();
        let file = exe.file_name().unwrap().to_string_lossy();
        if cfg!(windows) {
            assert_eq!(file, "model_stress.exe");
        } else {
            assert_eq!(file, "model_stress");
        }
    }
}
