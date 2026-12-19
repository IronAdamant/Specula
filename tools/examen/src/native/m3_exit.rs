//! `m3_exit_check`: "The playable build holds budget on the integrated GPU" (ROADMAP, M3;
//! ported from `scripts/m3_exit.py`).
//!
//! Plays a whole game of Sepulcra windowed at 1280x720 on the Intel iGPU with Lex rules and
//! `perf.example.toml`'s budgets, captures 600 frames during the busiest wave and the boss wave,
//! records background engines/compilers/desktop apps and (on Windows) per-process 3D GPU engine
//! utilization, verifies the recording replays with Lex parity, and checks zero validation errors
//! at shutdown.

use std::collections::BTreeMap;
#[cfg(windows)]
use std::io::{BufRead, BufReader};
use std::process::Child;
#[cfg(windows)]
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use specula_core::Json;

use super::m2_exit::{is_frame_metric, other_engines, PERF_TOML};
use super::mcp::{exe_path, first_text, Mcp, ProcEngine, Tally};
use super::sepulcra_play::to_play_args;
use super::{at, text, Cx};
use crate::run::root;

const LAYOUT_REL: &str = "games/sepulcra/data/layouts/centre.json";
#[cfg(any(windows, test))]
const DESKTOP_APPS: &[&str] = &[
    "discord",
    "brave",
    "chrome",
    "msedge",
    "firefox",
    "obsidian",
    "steam",
    "steamwebhelper",
    "spotify",
    "ms-teams",
    "teams",
    "slack",
    "zoom",
    "obs64",
    "vlc",
];
const GI_CYCLE: &[&str] = &["off", "low", "high", "off", "low", "high"];

#[cfg(windows)]
const GPU_SAMPLER: &str = r#"
while ($true) {
    $t = (Get-Date).ToString("HHmmss")
    try { $s = (Get-Counter "\GPU Engine(*engtype_3D)\Utilization Percentage" -ErrorAction Stop).CounterSamples } catch { continue }
    foreach ($x in $s) { if ($x.CookedValue -gt 0.05) {
        $f = $x.InstanceName -split "_"
        $p = Get-Process -Id $f[1] -ErrorAction SilentlyContinue
        $line = "{0},{1},{2},{3}_{4},{5:F2}" -f $t, $p.ProcessName, $f[1], $f[3], $f[4], $x.CookedValue
        [Console]::Out.WriteLine($line)
    } }
    [Console]::Out.Flush()
}
"#;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1]), Json::Num(v[2])])
}

fn round_n(v: f64, places: i32) -> f64 {
    let f = 10_f64.powi(places);
    (v * f).round() / f
}

/// Counts running `cargo`/`rustc` processes (0 off Windows).
#[cfg(windows)]
fn compilers_running() -> usize {
    let mut n = 0usize;
    for image in ["cargo.exe", "rustc.exe"] {
        let filter = format!("IMAGENAME eq {image}");
        let Ok(out) = Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
        else {
            continue;
        };
        n += String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|line| line.starts_with('"'))
            .count();
    }
    n
}

#[cfg(not(windows))]
fn compilers_running() -> usize {
    0
}

/// Parses CSV `tasklist` output into `{app_name: count}` filtered to `DESKTOP_APPS`.
#[cfg(any(windows, test))]
fn parse_desktop_apps(csv: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for line in csv.lines() {
        let image = line
            .split(',')
            .next()
            .unwrap_or("")
            .trim_matches('"')
            .to_ascii_lowercase();
        if let Some(stem) = image.strip_suffix(".exe") {
            if DESKTOP_APPS.contains(&stem) {
                *counts.entry(stem.to_owned()).or_insert(0) += 1;
            }
        }
    }
    counts
}

#[cfg(windows)]
fn desktop_apps() -> Json {
    let Ok(out) = Command::new("tasklist").args(["/FO", "CSV", "/NH"]).output() else {
        return empty_obj();
    };
    let counts = parse_desktop_apps(&String::from_utf8_lossy(&out.stdout));
    Json::obj(counts.into_iter().map(|(k, v)| (k, Json::Num(v as f64))))
}

#[cfg(not(windows))]
fn desktop_apps() -> Json {
    empty_obj()
}

/// Parses GPU sampler CSV rows (`time,name,pid,luid,util`) into `{process: [mean%, max%]}` on the
/// engine's primary GPU LUID, keeping `"engine"` first and capping at 8 entries.
fn summarize_gpu_samples(lines: &[String], engine_pid: &str) -> Json {
    let rows: Vec<Vec<&str>> = lines
        .iter()
        .map(|l| l.split(',').collect::<Vec<_>>())
        .filter(|r| r.len() == 5)
        .collect();
    let mut luid_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &rows {
        if r[2] == engine_pid {
            *luid_counts.entry(r[3]).or_insert(0) += 1;
        }
    }
    let Some((&primary_luid, _)) = luid_counts.iter().max_by_key(|(_, &c)| c) else {
        return empty_obj();
    };
    let mut times = std::collections::BTreeSet::new();
    let mut total: BTreeMap<String, f64> = BTreeMap::new();
    let mut peak: BTreeMap<String, f64> = BTreeMap::new();
    for r in &rows {
        times.insert(r[0]);
        if r[3] != primary_luid {
            continue;
        }
        let Ok(util) = r[4].trim().parse::<f64>() else {
            continue;
        };
        let key = if r[2] == engine_pid {
            "engine".to_owned()
        } else if !r[1].is_empty() {
            r[1].to_owned()
        } else {
            r[2].to_owned()
        };
        *total.entry(key.clone()).or_insert(0.0) += util;
        let entry = peak.entry(key).or_insert(0.0);
        if util > *entry {
            *entry = util;
        }
    }
    let n = times.len().max(1) as f64;
    let mut order: Vec<(String, f64)> = total.into_iter().collect();
    order.sort_by(|a, b| {
        let a_eng = a.0 != "engine";
        let b_eng = b.0 != "engine";
        a_eng
            .cmp(&b_eng)
            .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    let pairs = order.into_iter().take(8).map(|(k, sum)| {
        let mx = peak.get(&k).copied().unwrap_or(0.0);
        (
            k,
            Json::arr([Json::Num(round_n(sum / n, 1)), Json::Num(round_n(mx, 1))]),
        )
    });
    Json::obj(pairs)
}

/// Samples other processes' share of the engine's GPU while a capture runs.
struct GpuUsers {
    pid: String,
    child: Option<Child>,
    lines: Arc<Mutex<Vec<String>>>,
    reader: Option<JoinHandle<()>>,
}

impl GpuUsers {
    #[cfg(windows)]
    fn start(engine_pid: u32) -> Self {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-Command", GPU_SAMPLER])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        let reader = child.as_mut().and_then(|c| c.stdout.take()).map(|stdout| {
            let dst = Arc::clone(&lines);
            thread::spawn(move || {
                let buf = BufReader::new(stdout);
                for line in buf.lines().map_while(Result::ok) {
                    if let Ok(mut guard) = dst.lock() {
                        guard.push(line);
                    }
                }
            })
        });
        Self {
            pid: engine_pid.to_string(),
            child,
            lines,
            reader,
        }
    }

    #[cfg(not(windows))]
    fn start(engine_pid: u32) -> Self {
        Self {
            pid: engine_pid.to_string(),
            child: None,
            lines: Arc::new(Mutex::new(Vec::new())),
            reader: None,
        }
    }

    fn stop(mut self) -> Json {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
        let collected = self
            .lines
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        summarize_gpu_samples(&collected, &self.pid)
    }
}

impl Drop for GpuUsers {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

struct PlayRun<'a> {
    mcp: &'a mut Mcp,
    entries: Vec<Json>,
    next: usize,
    captures: Vec<Json>,
}

impl<'a> PlayRun<'a> {
    fn new(mcp: &'a mut Mcp) -> Result<Self, String> {
        let layout_path = root().join(LAYOUT_REL);
        let raw = std::fs::read_to_string(&layout_path)
            .map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let layout = Json::parse(&raw).map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let entries = layout
            .get("commands")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .ok_or_else(|| "centre.json missing commands array".to_owned())?;
        Ok(Self {
            mcp,
            entries,
            next: 0,
            captures: Vec::new(),
        })
    }

    fn state(&mut self) -> Result<Json, String> {
        self.mcp.json("play_state", empty_obj())
    }

    fn drive(&mut self) -> Result<(), String> {
        let mut st = self.state()?;
        while self.next < self.entries.len() {
            let e = &self.entries[self.next];
            if let Some(w) = e.get("wave").and_then(Json::as_u64) {
                if st.get("wave").and_then(Json::as_u64).unwrap_or(0) < w {
                    return Ok(());
                }
            }
            if let Some(t) = e.get("tick").and_then(Json::as_u64) {
                if st.get("tick").and_then(Json::as_u64).unwrap_or(0) < t {
                    return Ok(());
                }
            }
            let args = to_play_args(e)?;
            let res = self.mcp.raw_call("play_command", args)?;
            if res.get("isError").and_then(Json::as_bool) == Some(true) {
                let err_txt = first_text(&res).unwrap_or("{}");
                let err = Json::parse(err_txt).unwrap_or_else(|_| empty_obj());
                if err.get("code").and_then(Json::as_str) == Some("not_enough_dust") {
                    return Ok(());
                }
            }
            self.next += 1;
            st = self.state()?;
        }
        Ok(())
    }

    fn step(&mut self, ticks: u64) -> Result<(), String> {
        let mut left = ticks;
        while left > 0 {
            let n = left.min(500);
            self.mcp.call(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(n as f64))]),
            )?;
            left -= n;
        }
        Ok(())
    }

    fn capture(&mut self, label: &str, eye: [f64; 3], target: [f64; 3]) -> Result<(), String> {
        let packet = self.mcp.frame(Json::obj([
            ("width", Json::Num(1280.0)),
            ("height", Json::Num(720.0)),
            ("eye", vec3(eye)),
            ("target", vec3(target)),
            ("fov_y_deg", Json::Num(45.0)),
            ("max_subjects", Json::Num(12.0)),
        ]))?;
        let st = self.state()?;
        self.captures.push(Json::obj([
            ("label", Json::from(label)),
            ("png", at(&packet, "image.path").cloned().unwrap_or(Json::Null)),
            ("packet", at(&packet, "image.packet_path").cloned().unwrap_or(Json::Null)),
            ("tick", st.get("tick").cloned().unwrap_or(Json::Null)),
            ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
            ("enemies", st.get("enemies").cloned().unwrap_or(Json::Null)),
            ("dust", st.get("dust").cloned().unwrap_or(Json::Null)),
            ("tombstones", st.get("tombstones").cloned().unwrap_or(Json::Null)),
            ("subjects_on_screen", packet.get("subjects_on_screen").cloned().unwrap_or(Json::Null)),
            ("warnings", packet.get("warnings").cloned().unwrap_or_else(|| Json::arr([]))),
        ]));
        Ok(())
    }
}

fn measure(
    mcp: &mut Mcp,
    engine_pid: u32,
    label: &str,
    frames: u64,
    st: &Json,
    cx: &mut Cx,
) -> Result<Json, String> {
    mcp.call("time_control", Json::obj([("action", Json::from("resume"))]))?;
    let gpu_users = GpuUsers::start(engine_pid);
    thread::sleep(Duration::from_secs(1));
    let cap = mcp.json(
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(frames as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from(format!("m3exit_{label}"))),
        ]),
    )?;
    mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let users = gpu_users.stop();
    let errors = cap
        .get("budget_errors")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let mut required = Vec::new();
    let mut notes = Vec::new();
    for e in errors {
        let metric = e.get("metric").and_then(Json::as_str).unwrap_or("");
        if is_frame_metric(metric) {
            required.push(e);
        } else {
            notes.push(e);
        }
    }
    let others = other_engines(engine_pid);
    let comps = compilers_running();
    let apps = desktop_apps();
    let got_frames = cap.get("frames").and_then(Json::as_u64).unwrap_or(0);
    let passed = got_frames >= frames / 2 && required.is_empty();
    let wave = st.get("wave").and_then(Json::as_u64).unwrap_or(0);
    let enemies = st.get("enemies").and_then(Json::as_u64).unwrap_or(0);
    let fr_p95 = at(&cap, "frame_ms.p95").cloned().unwrap_or(Json::Null);
    let gpu_mean = at(&cap, "gpu_ms.mean").cloned().unwrap_or(Json::Null);
    let gpu_p95 = at(&cap, "gpu_ms.p95").cloned().unwrap_or(Json::Null);
    let scene_mean = at(&cap, "gpu_passes_ms.scene.mean").cloned().unwrap_or(Json::Null);
    let scene_p95 = at(&cap, "gpu_passes_ms.scene.p95").cloned().unwrap_or(Json::Null);
    cx.say(format!(
        "  {label} (wave {wave}, {enemies} enemies): {got_frames} frames, frame p95 {fr_p95} ms, GPU mean {gpu_mean} p95 {gpu_p95} ms, scene mean {scene_mean} p95 {scene_p95} ms; other engines {others}, compilers {comps}"
    ));
    cx.say(format!(
        "    desktop apps: {apps}; GPU 3D % (mean/max) on the engine's GPU: {users}"
    ));
    for e in &required {
        cx.say(format!("    budget miss: {e}"));
    }
    for e in &notes {
        cx.say(format!(
            "    note (per-pass or other CPU budget; doesn't decide the criterion): {e}"
        ));
    }
    Ok(Json::obj([
        ("label", Json::from(label)),
        ("wave", Json::Num(wave as f64)),
        ("enemies", Json::Num(enemies as f64)),
        ("frames", Json::Num(got_frames as f64)),
        ("adapter_kind", cap.get("adapter").cloned().unwrap_or(Json::Null)),
        ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)),
        ("gpu_ms", cap.get("gpu_ms").cloned().unwrap_or(Json::Null)),
        ("gpu_passes_ms", cap.get("gpu_passes_ms").cloned().unwrap_or(Json::Null)),
        ("draw_calls", cap.get("draw_calls").cloned().unwrap_or(Json::Null)),
        ("triangles", cap.get("triangles").cloned().unwrap_or(Json::Null)),
        ("budgets_checked_on", cap.get("budgets_checked_on").cloned().unwrap_or(Json::Null)),
        ("budget_misses", Json::arr(required)),
        ("notes", Json::arr(notes)),
        ("other_engines_running", Json::Num(others as f64)),
        ("compilers_running", Json::Num(comps as f64)),
        ("desktop_apps", apps),
        ("gpu_3d_percent_mean_max", users),
        ("passed", Json::Bool(passed)),
    ]))
}

fn grass_entities(mcp: &mut Mcp) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..50 {
        let mut args = vec![
            ("fields", Json::arr([Json::from("path"), Json::from("recipe")])),
            ("limit", Json::Num(200.0)),
        ];
        if let Some(c) = &cursor {
            args.push(("cursor", Json::from(c.as_str())));
        }
        let page = mcp.json("world_query", Json::obj(args))?;
        if let Some(items) = page.get("items").and_then(Json::as_array) {
            for item in items {
                if item
                    .get("recipe")
                    .is_some_and(|r| r.to_string().contains("grass_patch"))
                {
                    if let Some(p) = item.get("path").and_then(Json::as_str) {
                        paths.push(p.to_owned());
                    }
                }
            }
        }
        cursor = page
            .get("next_cursor")
            .and_then(Json::as_str)
            .map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(paths)
}

fn measure_grass(mcp: &mut Mcp, label: &str, frames: u64, cx: &mut Cx) -> Result<Json, String> {
    mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let paths = grass_entities(mcp)?;
    let mut on_runs = Vec::new();
    let mut off_runs = Vec::new();
    for rnd in 0..2 {
        for shown in [true, false] {
            for p in &paths {
                mcp.call(
                    "world_set",
                    Json::obj([("path", Json::from(p.as_str())), ("visible", Json::Bool(shown))]),
                )?;
            }
            thread::sleep(Duration::from_millis(500));
            let tag = if shown { "on" } else { "off" };
            let cap = mcp.json(
                "perf_capture",
                Json::obj([
                    ("frames", Json::Num(frames as f64)),
                    ("trace", Json::Bool(false)),
                    ("label", Json::from(format!("m3grass_{tag}{rnd}"))),
                ]),
            )?;
            let row = Json::obj([
                ("gpu_mean", at(&cap, "gpu_ms.mean").cloned().unwrap_or(Json::Null)),
                ("gpu_p95", at(&cap, "gpu_ms.p95").cloned().unwrap_or(Json::Null)),
                ("scene_mean", at(&cap, "gpu_passes_ms.scene.mean").cloned().unwrap_or(Json::Null)),
                ("shadow_mean", at(&cap, "gpu_passes_ms.shadow.mean").cloned().unwrap_or(Json::Null)),
                ("triangles", at(&cap, "triangles.mean").cloned().unwrap_or(Json::Null)),
            ]);
            if shown {
                on_runs.push(row);
            } else {
                off_runs.push(row);
            }
        }
    }
    for p in &paths {
        mcp.call(
            "world_set",
            Json::obj([("path", Json::from(p.as_str())), ("visible", Json::Bool(true))]),
        )?;
    }
    let avg = |runs: &[Json], key: &str| -> Option<f64> {
        let vals: Vec<f64> = runs
            .iter()
            .filter_map(|r| r.get(key).and_then(Json::as_f64))
            .collect();
        if vals.is_empty() {
            None
        } else {
            Some(round_n(vals.iter().sum::<f64>() / vals.len() as f64, 3))
        }
    };
    let mut pairs = vec![
        ("label", Json::from(label)),
        ("patches", Json::Num(paths.len() as f64)),
        (
            "runs",
            Json::obj([
                ("on", Json::arr(on_runs.clone())),
                ("off", Json::arr(off_runs.clone())),
            ]),
        ),
    ];
    let mut deltas = Vec::new();
    for k in ["gpu_mean", "gpu_p95", "scene_mean", "shadow_mean", "triangles"] {
        let on = avg(&on_runs, k);
        let off = avg(&off_runs, k);
        let delta = match (on, off) {
            (Some(a), Some(b)) => Some(round_n(a - b, 3)),
            _ => None,
        };
        deltas.push(format!("{k} +{delta:?}"));
        pairs.push((
            k,
            Json::obj([
                ("on", on.map_or(Json::Null, Json::Num)),
                ("off", off.map_or(Json::Null, Json::Num)),
                ("delta", delta.map_or(Json::Null, Json::Num)),
            ]),
        ));
    }
    cx.say(format!(
        "  {label}: the grass ({} patches), clock paused, ABAB: {}",
        paths.len(),
        deltas.join(", ")
    ));
    Ok(Json::obj(pairs))
}

fn wait_gi_pipelines(mcp: &mut Mcp, timeout: Duration) -> Result<f64, String> {
    let start = Instant::now();
    while at(&mcp.json("gi_info", empty_obj())?, "runtime.pipelines_ready")
        .and_then(Json::as_bool)
        != Some(true)
    {
        if start.elapsed() > timeout {
            return Err("the GI pipelines never became ready".to_owned());
        }
        thread::sleep(Duration::from_millis(250));
    }
    Ok(round_n(start.elapsed().as_secs_f64(), 2))
}

fn bake_top(mcp: &mut Mcp) -> Result<Json, String> {
    let q = mcp.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/slab/graveyard/ground")),
            ("fields", Json::arr([Json::from("position"), Json::from("scale")])),
            ("limit", Json::Num(4.0)),
        ]),
    )?;
    let ground = q
        .get("entities")
        .or_else(|| q.get("items"))
        .and_then(Json::as_array)
        .and_then(|a| a.first());
    let pos_y = ground
        .and_then(|g| at(g, "position.1"))
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    let scale_y = ground
        .and_then(|g| at(g, "scale.1"))
        .and_then(Json::as_f64)
        .unwrap_or(0.2);
    let top = pos_y + scale_y / 2.0;
    let start = Instant::now();
    mcp.json(
        "gi_bake",
        Json::obj([
            ("volume", Json::from("top")),
            ("min", vec3([-22.0, top - 1.0, -22.0])),
            ("max", vec3([22.0, top + 7.0, 22.0])),
            ("spacing", Json::Num(1.0)),
            ("rays", Json::Num(256.0)),
            ("bounces", Json::Num(2.0)),
            ("sky_below", Json::Num(0.6)),
        ]),
    )?;
    while !mcp
        .json("gi_info", empty_obj())?
        .get("job")
        .is_none_or(Json::is_null)
    {
        if start.elapsed() > Duration::from_secs(1200) {
            return Err("the GI bake did not finish".to_owned());
        }
        thread::sleep(Duration::from_millis(250));
    }
    let bake_s = round_n(start.elapsed().as_secs_f64(), 2);
    let waited = wait_gi_pipelines(mcp, Duration::from_secs(900))?;
    Ok(Json::obj([
        ("bake_s", Json::Num(bake_s)),
        ("pipelines_after_bake_s", Json::Num(waited)),
    ]))
}

fn measure_gi(
    mcp: &mut Mcp,
    engine_pid: u32,
    label: &str,
    frames: u64,
    st: &Json,
    cx: &mut Cx,
) -> Result<Vec<Json>, String> {
    let times = bake_top(mcp)?;
    cx.say(format!("  GI bake {times}"));
    let mut out = Vec::with_capacity(GI_CYCLE.len());
    for (i, &q) in GI_CYCLE.iter().enumerate() {
        mcp.json("gi_settings", Json::obj([("quality", Json::from(q))]))?;
        let waited = if q != "off" {
            wait_gi_pipelines(mcp, Duration::from_secs(900))?
        } else {
            0.0
        };
        let mut r = measure(
            mcp,
            engine_pid,
            &format!("{label}_gi_{q}_{}", i / 3 + 1),
            frames,
            st,
            cx,
        )?;
        r.set("gi", Json::from(q));
        r.set("gi_bake", times.clone());
        r.set("gi_pipelines_wait_s", Json::Num(waited));
        out.push(r);
    }
    mcp.json("gi_settings", Json::obj([("quality", Json::from("low"))]))?;
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_m3_exit(
    cx: &mut Cx,
    adapter: &str,
    seed: &str,
    frames: u64,
    gi: bool,
    grass_ab: bool,
    water: Option<&str>,
    max_fps: Option<u64>,
) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("use another port than 7471 (reserved for your working engine)".to_owned());
    }
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.join(adapter);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let perf_s = root().join(PERF_TOML).to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let max_fps_s = max_fps.map(|f| f.to_string());
    let mut args = Vec::new();
    if let Some(fps) = &max_fps_s {
        args.push("--max-fps");
        args.push(fps.as_str());
    }
    args.extend([
        "--adapter",
        adapter,
        "--size",
        "1280x720",
        "--perf",
        &perf_s,
        "--captures",
        &caps_s,
        "--lead",
        "m3-exit",
        "--",
        "--seed",
        seed,
        "--mute",
        "--rules",
        "lex",
        "--title",
        "off",
        "--intro",
        "off",
    ]);

    let mut engine = ProcEngine::start(&exe, cx.port, &out.join("engine.log"), &args, &out)?;
    let pid = engine.pid();
    let mut measured = Vec::new();
    let mut grass_results = Vec::new();
    let mut tally = Tally::new(cx);

    let work_res = (|| -> Result<(Json, Json, Json, Json, Json), String> {
        let mut mcp = engine.mcp("m3-exit")?;
        let gpu_name = mcp
            .json("engine_info", empty_obj())
            .ok()
            .and_then(|j| text(&j, "gpu.name").map(str::to_owned))
            .unwrap_or_else(|| "unknown".to_owned());
        tally.cx.say(format!("GPU: {gpu_name}"));
        if gi {
            mcp.hello("m3-exit", "lead", None)?;
        }
        mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
        mcp.json("play_new", Json::obj([("seed", Json::from(seed))]))?;
        if let Some(preset) = water {
            mcp.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("group")),
                    ("path", Json::from("/pool")),
                    ("position", vec3([0.0, -1.6, 0.0])),
                    (
                        "water",
                        Json::obj([
                            ("preset", Json::from(preset)),
                            ("size", Json::arr([Json::Num(70.0), Json::Num(70.0)])),
                        ]),
                    ),
                ]),
            )?;
        }

        let mut run = PlayRun::new(&mut mcp)?;
        let mut busy = false;
        let mut boss = false;
        loop {
            let st = run.state()?;
            if text(&st, "outcome") != Some("running") {
                break;
            }
            run.drive()?;
            let st = run.state()?;
            let wave = st.get("wave").and_then(Json::as_u64).unwrap_or(0);
            let enemies = st.get("enemies").and_then(Json::as_u64).unwrap_or(0);
            if !busy && wave >= 6 && enemies >= 18 {
                if gi {
                    measured.extend(measure_gi(run.mcp, pid, "busy_wave", frames, &st, tally.cx)?);
                } else {
                    measured.push(measure(run.mcp, pid, "busy_wave", frames, &st, tally.cx)?);
                }
                if grass_ab {
                    grass_results.push(measure_grass(run.mcp, "busy_wave", frames / 2, tally.cx)?);
                }
                run.capture("busy_wave", [38.0, 27.0, 52.0], [0.0, -9.0, 1.0])?;
                busy = true;
                continue;
            }
            if !boss && wave == 10 && enemies >= 1 {
                if gi {
                    measured.extend(measure_gi(run.mcp, pid, "boss_wave", frames, &st, tally.cx)?);
                } else {
                    measured.push(measure(run.mcp, pid, "boss_wave", frames, &st, tally.cx)?);
                }
                if grass_ab {
                    grass_results.push(measure_grass(run.mcp, "boss_wave", frames / 2, tally.cx)?);
                }
                run.capture("boss_wave", [38.0, 27.0, 52.0], [0.0, -9.0, 1.0])?;
                boss = true;
                continue;
            }
            run.step(30)?;
        }

        let st = run.state()?;
        let captures = Json::arr(run.captures);
        let end = Json::obj([
            ("outcome", st.get("outcome").cloned().unwrap_or(Json::Null)),
            ("tick", st.get("tick").cloned().unwrap_or(Json::Null)),
            ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
            ("tombstones", st.get("tombstones").cloned().unwrap_or(Json::Null)),
            ("state_hash", st.get("state_hash").cloned().unwrap_or(Json::Null)),
        ]);
        let rec = mcp.json(
            "play_record",
            Json::obj([
                ("path", Json::from("recordings/m3-exit.json")),
                ("overwrite", Json::Bool(true)),
            ]),
        )?;
        let rep = mcp.json(
            "play_replay",
            Json::obj([("path", Json::from("recordings/m3-exit.json"))]),
        )?;
        let replay = Json::obj([
            ("status", rep.get("status").cloned().unwrap_or(Json::Null)),
            ("lex_parity", at(&st, "rules.parity").cloned().unwrap_or(Json::Null)),
            ("lex_hash_recorded", at(&rec, "lex.end_hash").cloned().unwrap_or(Json::Null)),
            ("lex_hash_replayed", at(&rep, "lex.end_hash").cloned().unwrap_or(Json::Null)),
        ]);
        tally.cx.say(format!(
            "end: {:?} at wave {:?}; replay {:?}, Lex parity {:?}",
            text(&st, "outcome"),
            st.get("wave").and_then(Json::as_u64),
            text(&rep, "status"),
            text(&replay, "lex_parity")
        ));
        Ok((Json::from(gpu_name), end, replay, captures, st))
    })();

    let (_, shut_log) = engine.stop()?;
    let errors = ProcEngine::validation_errors(&shut_log);
    let (gpu_name, end, replay, captures, _) = work_res?;

    let replay_ok = text(&replay, "status") == Some("verified")
        && text(&replay, "lex_parity") == Some("ok")
        && replay.get("lex_hash_recorded").and_then(Json::as_str).is_some()
        && replay.get("lex_hash_recorded") == replay.get("lex_hash_replayed");
    let deciding: Vec<&Json> = measured
        .iter()
        .filter(|m| matches!(m.get("gi").and_then(Json::as_str).unwrap_or("off"), "off" | "low"))
        .collect();
    let expected_deciding = if gi { 8 } else { 2 };
    let budgets_ok = deciding.len() == expected_deciding
        && deciding
            .iter()
            .all(|m| m.get("passed").and_then(Json::as_bool) == Some(true));
    tally.check(
        budgets_ok,
        format!(
            "frame-level budgets held on {}/{} deciding captures",
            deciding
                .iter()
                .filter(|m| m.get("passed").and_then(Json::as_bool) == Some(true))
                .count(),
            expected_deciding
        ),
    );
    tally.check(
        errors == Some(0),
        format!("validation errors at shutdown: {errors:?}"),
    );
    tally.check(replay_ok, format!("replay verified with Lex parity: {replay}"));
    let ok = tally.fails.is_empty();

    let mut summary_pairs = vec![
        ("adapter", Json::from(adapter)),
        ("seed", Json::from(seed)),
        ("rules", Json::from("lex")),
        ("frames_per_capture", Json::Num(frames as f64)),
        ("max_fps", max_fps.map_or(Json::Null, |f| Json::Num(f as f64))),
        ("gi", Json::Bool(gi)),
        ("gpu", gpu_name),
        ("end", end),
        ("replay", replay),
        ("captures", captures),
        ("validation_errors", errors.map_or(Json::Null, |n| Json::Num(n as f64))),
        ("measured", Json::arr(measured)),
        ("passed", Json::Bool(ok)),
    ];
    if let Some(preset) = water {
        summary_pairs.push(("water", Json::from(preset)));
    }
    if !grass_results.is_empty() {
        summary_pairs.push(("grass_ab", Json::arr(grass_results)));
    }
    let summary_path = out.join("summary.json");
    std::fs::write(&summary_path, Json::obj(summary_pairs).to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    tally.finish(format!("m3_exit ({adapter}): summary in {}", summary_path.display()))
}

/// Runs the default M3 exit proof on the Intel integrated GPU with Lex rules and 600 frames/wave.
pub fn m3_exit_check(cx: &mut Cx) -> Result<String, String> {
    run_m3_exit(cx, "integrated", "7", 600, false, false, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_apps_parser_filters_and_counts_case_insensitively() {
        let csv = "\"Discord.exe\",\"100\",\"Console\",\"1\",\"100 K\"\n\
                   \"discord.exe\",\"101\",\"Console\",\"1\",\"100 K\"\n\
                   \"SteamWebHelper.exe\",\"200\",\"Console\",\"1\",\"50 K\"\n\
                   \"notepad.exe\",\"300\",\"Console\",\"1\",\"10 K\"\n";
        let got = parse_desktop_apps(csv);
        assert_eq!(got.get("discord"), Some(&2));
        assert_eq!(got.get("steamwebhelper"), Some(&1));
        assert!(!got.contains_key("notepad"));
    }

    #[test]
    fn gpu_sample_summary_selects_engine_luid_and_orders_engine_first() {
        let lines = vec![
            "120001,dwm,42,0x0_0x1,10.00".to_owned(),
            "120001,sepulcra,99,0x0_0x1,40.00".to_owned(),
            "120001,other,77,0x0_0x2,99.00".to_owned(),
            "120002,dwm,42,0x0_0x1,20.00".to_owned(),
            "120002,sepulcra,99,0x0_0x1,50.00".to_owned(),
        ];
        let summary = summarize_gpu_samples(&lines, "99");
        let obj = summary.as_object().unwrap();
        assert_eq!(obj[0].0, "engine");
        assert_eq!(at(&summary, "engine.0").and_then(Json::as_f64), Some(45.0));
        assert_eq!(at(&summary, "engine.1").and_then(Json::as_f64), Some(50.0));
        assert_eq!(at(&summary, "dwm.0").and_then(Json::as_f64), Some(15.0));
        assert_eq!(at(&summary, "dwm.1").and_then(Json::as_f64), Some(20.0));
        assert!(summary.get("other").is_none());
    }

    #[test]
    fn gpu_sample_summary_empty_without_engine_pid() {
        let lines = vec!["120001,dwm,42,0x0_0x1,10.00".to_owned()];
        let summary = summarize_gpu_samples(&lines, "99");
        assert_eq!(summary.as_object().map(<[(String, Json)]>::len), Some(0));
    }
}
