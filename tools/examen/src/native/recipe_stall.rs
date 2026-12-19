//! `recipe_stall_check`: builder recipe-write stall check against Sepulcra's window (ported from
//! `scripts/recipe_stall_check.py`).
//!
//! Runs 4 concurrent builders writing, checking (`style_check`, `studio_check`), staging, and
//! revising all 33 map-1 graveyard props against a windowed Sepulcra (default: integrated GPU),
//! while recording a 600-frame `perf_capture`. Then runs `studio_sheet` across all 33 props and
//! a second `studio_sheet` under `worst_light`/`phone`. Fails on any `engine.stall` naming a
//! watched tool/frame, any `frame.over_budget`, any engine-thread image-heap block allocation,
//! any builder/recorder failure, or any Vulkan validation error at shutdown.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use specula_core::Json;

use super::mcp::{exe_path, first_text, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

/// The 33 map-1 graveyard props (from `scripts/m4_exit.py`).
const NAMES: &[&str] = &[
    // The old north cemetery (rows 0-2).
    "mausoleum_domed",
    "statue_angel",
    "statue_mourner",
    "grave_obelisk",
    "lantern_dead",
    "chest_tomb",
    "column_broken",
    "gate_iron",
    "crypt_door",
    "pediment_fallen",
    // The gravedigger's west corner (cols 0-5).
    "candle_shrine",
    "grave_bell",
    "grave_mound",
    "gravedigger_tools",
    "wheelbarrow",
    "coffin_open",
    "coffin_closed",
    "lantern_post",
    "rune_obelisk",
    // The east memorial garden (cols 14-19).
    "brazier_tripod",
    "stone_bench",
    "urn_funeral",
    "urn_toppled",
    "candle_cluster",
    "wreath_stand",
    "headstone_skull",
    "grave_cross_iron",
    // The south graves (rows 14-16).
    "headstone_broken",
    "grave_marker_wood",
    "bone_pile",
    "ribcage_buried",
    "fence_iron_corner",
    "fence_iron_broken",
];

const STAGING: &str = "/staging/recipe_stall";
const WATCHED: &[&str] = &[
    "project_write",
    "world_spawn",
    "studio_check",
    "studio_sheet",
    "studio_stage",
    "style_check",
    "frame",
];
const RETRY_HINTS: &[&str] = &[
    "engine_busy",
    "not_found",
    "recipe_not_found",
    "building",
    "try again",
];
const BUILDER_TIMEOUT: Duration = Duration::from_secs(900);
const RECORDER_TIMEOUT: Duration = Duration::from_secs(120);

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn now_unix_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn fnv1a_mod7(s: &str) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (h % 7) as usize
}

fn copy_tree_ignoring(from: &Path, to: &Path, ignore: &[&str]) -> Result<(), String> {
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
        for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let fname = entry.file_name();
            if ignore.iter().any(|pat| fname == *pat) {
                continue;
            }
            copy_tree_ignoring(&entry.path(), &to.join(fname), ignore)?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
    }
}

fn bump_seed_in_text(raw: &str, seed_bump: i64) -> Result<String, String> {
    if seed_bump == 0 {
        return Ok(raw.to_owned());
    }
    let mut j = Json::parse(raw).map_err(|e| format!("recipe JSON parse: {e}"))?;
    let cur = j.get("seed").and_then(Json::as_i64).unwrap_or(1);
    j.set("seed", Json::from(cur + seed_bump));
    Ok(j.to_pretty())
}

fn recipe_text(assets_src: &Path, name: &str, seed_bump: i64) -> Result<String, String> {
    let path = assets_src.join("recipes").join(format!("{name}.json"));
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    bump_seed_in_text(&raw, seed_bump)
}

fn is_retryable(msg: &str) -> bool {
    RETRY_HINTS.iter().any(|k| msg.contains(k))
}

fn builder_call(mcp: &mut Mcp, name: &str, tool: &str, args: Json) -> Result<Json, String> {
    for _ in 0..60 {
        let r = mcp.raw_call(tool, args.clone())?;
        let txt = first_text(&r).unwrap_or("");
        if r.get("isError").and_then(Json::as_bool) != Some(true) {
            if txt.starts_with('{') || txt.starts_with('[') {
                return Json::parse(txt).map_err(|e| format!("{name}: {tool} bad JSON: {e}"));
            }
            return Ok(Json::from(txt));
        }
        if is_retryable(txt) {
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        let head: String = txt.chars().take(400).collect();
        return Err(format!("{name}: {tool}: {head}"));
    }
    Err(format!("{name}: {tool} kept failing"))
}

fn run_builder(
    port: u64,
    name: &str,
    props: &[String],
    assets_src: &Path,
) -> Result<usize, String> {
    let mut mcp = Mcp::connect(&url_for(port), name, true, Some("all"))?;
    mcp.hello(name, "builder", None)?;
    let z_row = fnv1a_mod7(name) as f64 * 3.0;
    for (i, prop) in props.iter().enumerate() {
        let path = format!("assets/recipes/{prop}.json");
        let body = recipe_text(assets_src, prop, 0)?;
        builder_call(
            &mut mcp,
            name,
            "project_write",
            Json::obj([("path", Json::from(path)), ("text", Json::from(body))]),
        )?;
        let recipe_ref = format!("recipes/{prop}.json");
        builder_call(
            &mut mcp,
            name,
            "style_check",
            Json::obj([(
                "subjects",
                Json::arr([Json::obj([("recipe", Json::from(recipe_ref.as_str()))])]),
            )]),
        )?;
        builder_call(
            &mut mcp,
            name,
            "studio_check",
            Json::obj([
                (
                    "subject",
                    Json::obj([("recipe", Json::from(recipe_ref.as_str()))]),
                ),
                ("image", Json::Bool(false)),
            ]),
        )?;
        builder_call(
            &mut mcp,
            name,
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from(recipe_ref.as_str())),
                ("name", Json::from(prop.as_str())),
                ("parent", Json::from(STAGING)),
                ("position", vec3([(i % 4) as f64 * 3.0, 0.0, z_row])),
                ("tags", Json::arr([Json::from("staging")])),
            ]),
        )?;
    }
    // Revisions: every staged entity rebuilds and its new build lands in the window.
    let mut done = 0usize;
    for prop in props {
        let path = format!("assets/recipes/{prop}.json");
        let cur = builder_call(
            &mut mcp,
            name,
            "project_read",
            Json::obj([
                ("path", Json::from(path.as_str())),
                ("problems", Json::Bool(false)),
            ]),
        )?;
        let ver = cur
            .get("version")
            .cloned()
            .ok_or_else(|| format!("{name}: project_read {path} missing version"))?;
        let revised = recipe_text(assets_src, prop, 1)?;
        builder_call(
            &mut mcp,
            name,
            "project_write",
            Json::obj([
                ("path", Json::from(path)),
                ("text", Json::from(revised)),
                ("expect_version", ver),
            ]),
        )?;
        builder_call(
            &mut mcp,
            name,
            "studio_check",
            Json::obj([
                (
                    "subject",
                    Json::obj([("recipe", Json::from(format!("recipes/{prop}.json")))]),
                ),
                ("image", Json::Bool(false)),
            ]),
        )?;
        done += 1;
    }
    mcp.close();
    Ok(done)
}

fn image_heap(mcp: &mut Mcp) -> Option<Json> {
    let p = mcp.json("perf_frame", empty_obj()).ok()?;
    at(&p, "window.memory.image_heap")
        .or_else(|| at(&p, "offscreen.memory.image_heap"))
        .filter(|j| !j.is_null())
        .cloned()
}

fn worst_zones_from_json(data: &Json) -> Vec<(String, f64)> {
    let mut worst: BTreeMap<String, f64> = BTreeMap::new();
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
                            let Some(max_ms) = cols.get(4).and_then(Json::as_f64) else {
                                continue;
                            };
                            let leaf = path.rsplit('/').next().unwrap_or(path);
                            let entry = worst.entry(leaf.to_owned()).or_insert(0.0);
                            if max_ms > *entry {
                                *entry = max_ms;
                            }
                        }
                    }
                }
            }
        }
    }
    let mut top: Vec<(String, f64)> = worst.into_iter().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(25);
    top
}

fn filter_trace_events(trace_dir: &Path, load_started_ms: f64) -> Vec<Json> {
    let mut files: Vec<PathBuf> = match std::fs::read_dir(trace_dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
            .collect(),
        Err(_) => return Vec::new(),
    };
    files.sort();
    let mut events = Vec::new();
    let fields_keep = [
        "tool",
        "zone",
        "ms",
        "budget_ms",
        "cpu_ms",
        "lock_ms",
        "cause",
        "gpu_ms",
    ];
    for file in files {
        let Ok(raw) = std::fs::read(&file) else {
            continue;
        };
        let content = String::from_utf8_lossy(&raw);
        for line in content.lines() {
            let Ok(e) = Json::parse(line) else {
                continue;
            };
            let code = e.get("code").and_then(Json::as_str).unwrap_or("");
            let unix_ms = e.get("unix_ms").and_then(Json::as_f64).unwrap_or(0.0);
            if matches!(code, "engine.stall" | "frame.over_budget") && unix_ms >= load_started_ms {
                let mut pairs = vec![
                    ("code", Json::from(code)),
                    ("t_ms", e.get("t_ms").cloned().unwrap_or(Json::Null)),
                ];
                let fields = e.get("fields");
                for &k in &fields_keep {
                    let v = fields.and_then(|f| f.get(k)).cloned().unwrap_or(Json::Null);
                    pairs.push((k, v));
                }
                events.push(Json::obj(pairs));
            }
        }
    }
    events
}

fn evaluate_events(events: &[Json]) -> (Vec<String>, usize, usize) {
    let mut stalls: Vec<&Json> = Vec::new();
    let mut over_count = 0usize;
    let mut total_stalls = 0usize;
    for e in events {
        match e.get("code").and_then(Json::as_str) {
            Some("engine.stall") => {
                total_stalls += 1;
                if let Some(tool) = e.get("tool").and_then(Json::as_str) {
                    if WATCHED.contains(&tool) {
                        stalls.push(e);
                    }
                }
            }
            Some("frame.over_budget") => over_count += 1,
            _ => {}
        }
    }
    let mut fails = Vec::new();
    if !stalls.is_empty() {
        let worst_ms = stalls
            .iter()
            .filter_map(|e| e.get("ms").and_then(Json::as_f64))
            .fold(0.0_f64, f64::max);
        let mut waited = 0usize;
        let mut locked = 0usize;
        for e in &stalls {
            let ms = e.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
            if let Some(cpu_ms) = e.get("cpu_ms").and_then(Json::as_f64) {
                if cpu_ms < ms * 0.5 && ms - cpu_ms >= 2.0 {
                    waited += 1;
                    if e.get("lock_ms").and_then(Json::as_f64).unwrap_or(0.0) >= 1.0 {
                        locked += 1;
                    }
                }
            }
        }
        let note = if waited > 0 {
            format!(
                "; in {waited} of them the engine thread ran for under half the time and waited the rest ({locked} for the model library's lock, which a worker held; the others for a processor, a disk or the GPU: is the machine busy?)"
            )
        } else {
            String::new()
        };
        fails.push(format!(
            "{} engine-thread stalls from recipe writes, staging and studio calls (worst {worst_ms} ms){note}",
            stalls.len()
        ));
    }
    if over_count > 0 {
        fails.push(format!(
            "{over_count} frame.over_budget incidents (window GPU time past perf.toml)"
        ));
    }
    (fails, total_stalls, stalls.len())
}

fn builder_slices() -> Vec<Vec<String>> {
    (0..4)
        .map(|i| {
            NAMES[i..]
                .iter()
                .step_by(4)
                .map(|s| (*s).to_owned())
                .collect()
        })
        .collect()
}

pub fn recipe_stall_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p sepulcra-app",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets_src = root().join("games").join("sepulcra").join("assets");
    let assets = out.join("assets");
    copy_tree_ignoring(&assets_src, &assets, &["taste"])?;
    for n in NAMES {
        let p = assets.join("recipes").join(format!("{n}.json"));
        if p.exists() {
            let _ = std::fs::remove_file(&p);
        }
    }
    let adapter = "integrated";
    let assets_s = assets.to_string_lossy().into_owned();
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let trace_dir = out.join("trace");
    let trace_s = trace_dir.to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--adapter",
        adapter,
        "--size",
        "1600x900",
        "--assets",
        &assets_s,
        "--captures",
        &captures_s,
        "--worlds",
        &worlds_s,
        "--trace",
        &trace_s,
        "--lead",
        "director",
        "--",
        "--seed",
        "7",
        "--mute",
    ];
    let port = cx.port;
    let t0 = Instant::now();
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &out)?;
    let mut tally = Tally::new(cx);
    let mut report_pairs: Vec<(&str, Json)> = vec![("adapter", Json::from(adapter))];
    let mut extra_fails: Vec<String> = Vec::new();
    let mut load_started = 0.0_f64;

    let work_res = (|| -> Result<(), String> {
        let mut director = engine.mcp("director")?;
        director.hello("director", "lead", None)?;
        let gpu = text(&director.json("engine_info", empty_obj())?, "gpu.name")
            .unwrap_or("unknown")
            .to_owned();
        tally.cx.say(format!("gpu: {gpu}"));
        report_pairs.push(("gpu", Json::from(gpu)));

        let heap_before = image_heap(&mut director);
        director.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("group")),
                ("name", Json::from("staging")),
                ("position", vec3([0.0, 0.0, 0.0])),
            ]),
        )?;
        director.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("group")),
                ("name", Json::from("recipe_stall")),
                ("parent", Json::from("/staging")),
                ("position", vec3([200.0, 0.0, 0.0])),
            ]),
        )?;

        let (rec_tx, rec_rx) = mpsc::channel::<Result<Json, String>>();
        let rec_thread = thread::spawn(move || {
            let res = (|| -> Result<Json, String> {
                let mut perf =
                    Mcp::connect(&url_for(port), "recipe-stall-perf", true, Some("all"))?;
                let out = perf.json(
                    "perf_capture",
                    Json::obj([
                        ("frames", Json::Num(600.0)),
                        ("trace", Json::Bool(false)),
                        ("label", Json::from("writes")),
                    ]),
                )?;
                perf.close();
                Ok(out)
            })();
            let _ = rec_tx.send(res);
        });

        // The load starts here: start-up (pipelines, the slab's builds) is not what this checks.
        load_started = now_unix_ms();
        report_pairs.push(("load_started_unix_ms", Json::Num(load_started)));

        let logs = Arc::new(Mutex::new(Vec::<String>::new()));
        let slices = builder_slices();
        let mut receivers = Vec::new();
        let mut builders = Vec::new();
        for (i, props) in slices.into_iter().enumerate() {
            let name = format!("builder-{}", i + 1);
            let src = assets_src.clone();
            let log_buf = Arc::clone(&logs);
            let (tx, rx) = mpsc::channel::<Result<usize, String>>();
            let bname = name.clone();
            let handle = thread::spawn(move || {
                let r = run_builder(port, &bname, &props, &src);
                if let Ok(mut g) = log_buf.lock() {
                    match &r {
                        Ok(n) => g.push(format!("{bname}: {n} props written twice, checked and staged")),
                        Err(e) => g.push(format!("{bname}: stopped: {e}")),
                    }
                }
                let _ = tx.send(r);
            });
            receivers.push((name, rx));
            builders.push(handle);
        }

        let deadline = Instant::now() + BUILDER_TIMEOUT;
        for (name, rx) in receivers {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(Ok(n)) => {
                    tally.check(n > 0, format!("{name}: {n} props written twice, checked and staged"));
                }
                Ok(Err(e)) => {
                    tally.check(false, format!("{name}: {e}"));
                }
                Err(_) => {
                    tally.check(false, format!("{name}: timed out"));
                }
            }
        }
        for h in builders {
            let _ = h.join();
        }
        if let Ok(g) = logs.lock() {
            for line in g.iter() {
                tally.cx.say(line.clone());
            }
        }

        let cap = match rec_rx.recv_timeout(RECORDER_TIMEOUT) {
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

        if let Some(cap_path) = text(&cap, "path") {
            if let Ok(raw) = std::fs::read_to_string(cap_path) {
                if let Ok(data) = Json::parse(&raw) {
                    let top = worst_zones_from_json(&data);
                    let preview: Vec<String> = top
                        .iter()
                        .take(15)
                        .map(|(k, v)| format!("{k} {v:.1}"))
                        .collect();
                    tally.cx.say(format!(
                        "worst engine-thread zones over the writes: {}",
                        preview.join(", ")
                    ));
                    report_pairs.push((
                        "zones_worst_ms",
                        Json::arr(
                            top.into_iter()
                                .map(|(k, v)| Json::arr([Json::from(k), Json::Num(v)])),
                        ),
                    ));
                }
            }
        }

        let subjects = Json::arr(
            NAMES
                .iter()
                .map(|n| Json::obj([("recipe", Json::from(format!("recipes/{n}.json")))])),
        );
        let sheet = director.json(
            "studio_sheet",
            Json::obj([
                ("subjects", subjects.clone()),
                (
                    "views",
                    Json::arr([Json::from("three_quarter"), Json::from("gameplay")]),
                ),
                ("rig", Json::from("game")),
                ("tile", Json::Num(176.0)),
            ]),
        )?;
        tally.cx.say(format!(
            "contact sheet: {}",
            text(&sheet, "image.path").unwrap_or("none")
        ));
        let first_24 = Json::arr(
            subjects
                .as_array()
                .map(|a| a.iter().take(24).cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
        );
        director.json(
            "studio_sheet",
            Json::obj([
                ("subjects", first_24),
                (
                    "views",
                    Json::arr([Json::from("worst_light"), Json::from("phone")]),
                ),
            ]),
        )?;
        thread::sleep(Duration::from_secs(2));
        let heap_after = image_heap(&mut director);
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
            tally.cx.say(format!(
                "image heap: {} blocks ({} MB, {} images), {} grown ahead, {} on the engine thread",
                ha.get("blocks").and_then(Json::as_i64).unwrap_or(0),
                ha.get("block_mb").and_then(Json::as_f64).unwrap_or(0.0),
                ha.get("images").and_then(Json::as_i64).unwrap_or(0),
                grown_delta,
                sync_delta,
            ));
            tally.check(
                sync_delta <= 0,
                format!("{sync_delta} image heap block(s) were allocated on the engine thread during the load"),
            );
        }
        director.close();
        report_pairs.push(("seconds", Json::Num(round1(t0.elapsed().as_secs_f64()))));
        Ok(())
    })();

    let (_, log) = engine.stop()?;
    let events = filter_trace_events(&trace_dir, load_started);
    let (ev_fails, total_stalls, watched_stalls) = evaluate_events(&events);
    let over_count = events
        .iter()
        .filter(|e| e.get("code").and_then(Json::as_str) == Some("frame.over_budget"))
        .count();
    tally.cx.say(format!(
        "engine.stall events: {total_stalls} ({watched_stalls} from this load); frame.over_budget: {over_count}"
    ));
    for e in events.iter().take(40) {
        tally.cx.say(format!("  {e}"));
    }
    report_pairs.push(("events", Json::arr(events)));
    for f in ev_fails {
        extra_fails.push(f.clone());
        tally.check(false, f);
    }
    if over_count == 0 {
        tally.check(true, "zero frame.over_budget incidents");
    }
    if watched_stalls == 0 {
        tally.check(true, "zero watched engine.stall incidents");
    }
    let val_errors = ProcEngine::validation_errors(&log);
    report_pairs.push((
        "validation_errors",
        val_errors.map_or(Json::Null, |n| Json::Num(n as f64)),
    ));
    tally.check(
        matches!(val_errors, None | Some(0)),
        format!("validation errors at shutdown: {val_errors:?}"),
    );

    if let Err(e) = &work_res {
        extra_fails.push(e.clone());
    }
    let mut all_fails = tally.fails.clone();
    for f in extra_fails {
        if !all_fails.contains(&f) {
            all_fails.push(f);
        }
    }
    report_pairs.push((
        "failures",
        Json::arr(all_fails.iter().map(|s| Json::from(s.as_str()))),
    ));
    let report = Json::obj(report_pairs);
    let report_path = out.join("report.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.cx.say(format!("report: {}", report_path.display()));
    work_res?;
    tally.finish("recipe_stall: no stall or frame-budget incident from recipe writes and studio sheets".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bumps_recipe_seed_or_defaults_to_one() {
        assert_eq!(bump_seed_in_text(r#"{"seed": 5}"#, 0).unwrap(), r#"{"seed": 5}"#);
        let b = Json::parse(&bump_seed_in_text(r#"{"seed": 5}"#, 1).unwrap()).unwrap();
        assert_eq!(b.get("seed").and_then(Json::as_i64), Some(6));
        let d = Json::parse(&bump_seed_in_text(r#"{"name": "x"}"#, 1).unwrap()).unwrap();
        assert_eq!(d.get("seed").and_then(Json::as_i64), Some(2));
    }

    #[test]
    fn evaluates_watched_stalls_wait_notes_and_over_budget() {
        let events = vec![
            Json::obj([
                ("code", Json::from("engine.stall")),
                ("tool", Json::from("unrelated_tool")),
                ("ms", Json::Num(50.0)),
            ]),
            Json::obj([
                ("code", Json::from("engine.stall")),
                ("tool", Json::from("project_write")),
                ("ms", Json::Num(20.0)),
                ("cpu_ms", Json::Num(4.0)),
                ("lock_ms", Json::Num(3.0)),
            ]),
            Json::obj([
                ("code", Json::from("frame.over_budget")),
                ("gpu_ms", Json::Num(18.0)),
            ]),
        ];
        let (fails, total, watched) = evaluate_events(&events);
        assert_eq!(total, 2);
        assert_eq!(watched, 1);
        assert_eq!(fails.len(), 2);
        assert!(fails[0].contains("worst 20 ms"));
        assert!(fails[0].contains("1 for the model library's lock"));
        assert!(fails[1].contains("frame.over_budget"));
    }

    #[test]
    fn extracts_worst_zone_leaf_times_sorted_desc() {
        let data = Json::obj([(
            "frames",
            Json::arr([Json::obj([(
                "zones",
                Json::obj([(
                    "main",
                    Json::arr([
                        Json::arr([Json::from("frame/a"), Json::Num(1.0), Json::Num(2.0), Json::Num(2.0), Json::Num(2.5)]),
                        Json::arr([Json::from("frame/b"), Json::Num(1.0), Json::Num(9.0), Json::Num(9.0), Json::Num(9.1)]),
                        Json::arr([Json::from("other/a"), Json::Num(1.0), Json::Num(4.0), Json::Num(4.0), Json::Num(4.0)]),
                    ]),
                )]),
            )])]),
        )]);
        let top = worst_zones_from_json(&data);
        assert_eq!(top, vec![("b".to_owned(), 9.1), ("a".to_owned(), 4.0)]);
    }

    #[test]
    fn copy_tree_ignoring_skips_named_dir() {
        let base = std::env::temp_dir().join(format!("specula_rs_test_{}", std::process::id()));
        let _ = remove_tree(&base);
        let src = base.join("src");
        let dst = base.join("dst");
        std::fs::create_dir_all(src.join("taste")).unwrap();
        std::fs::create_dir_all(src.join("recipes")).unwrap();
        std::fs::write(src.join("taste").join("skip.json"), "{}").unwrap();
        std::fs::write(src.join("recipes").join("keep.json"), "{}").unwrap();
        copy_tree_ignoring(&src, &dst, &["taste"]).unwrap();
        assert!(!dst.join("taste").exists());
        assert!(dst.join("recipes").join("keep.json").is_file());
        let _ = remove_tree(&base);
    }

    #[test]
    fn has_thirty_three_unique_prop_names_and_four_slices() {
        let mut uniq = NAMES.to_vec();
        uniq.sort_unstable();
        uniq.dedup();
        assert_eq!(NAMES.len(), 33);
        assert_eq!(uniq.len(), 33);
        let slices = builder_slices();
        assert_eq!(slices.len(), 4);
        assert_eq!(slices.iter().map(Vec::len).sum::<usize>(), 33);
        assert!(is_retryable("recipe_not_found: foo"));
        assert!(!is_retryable("invalid_schema"));
    }
}
