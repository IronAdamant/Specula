//! Automated soak harness (`examen soak`): drives headless Sepulcra across all three campaign
//! maps (Map 1 Dark Graveyard, Map 2 Frozen Wasteland, Map 3 Volcanic Rift) with live tower
//! placement/upgrade/sell churn, wave combat, Save v4 round-trip determinism checks, and restarts,
//! plus a module-backed project soak (`specula new` + `logic_build` + tick loop).
//!
//! Samples `perf_memory` after warm-up, computes OLS heap-leak slope (MB / 1,000 ticks), verifies
//! zero crashes, bounded heap, and bit-identical save/reload hashes, and writes `soak-report.json`.

use std::fs::File;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_sys::job::{JobLimits, JobObject};

use crate::cli::Args;
use crate::native::at;
use crate::run::{absolute_path, root, said, stop_with_job, target_dir};

const USAGE: &str = "\
usage: examen soak [--tier short|long] [--ticks 3000] [--minutes 60] [--out DIR] [--port 7780]
                   [--no-build] [--release] [--help]

Automated stability and leak soak: drives headless Sepulcra across all three campaign maps
(build/upgrade/sell churn, waves, Save v4 deterministic reload checks, and restarts) plus a
module-backed project soak, measuring post-warmup heap slope and writing soak-report.json.

Flags:
  --tier short|long  Soak tier (default: short).
  --ticks N          Ticks per campaign map, minimum 300 (default: 3000).
  --minutes N        Duration budget in minutes for --tier long (default: 60 for long, 0 for short).
  --out DIR          Output directory for logs, settings, saves, and soak-report.json.
  --port P           Base loopback port for Sepulcra; module soak uses P+1 (default: 7780).
  --no-build         Use already-built specula and sepulcra binaries without invoking cargo build.
  --release          Run release-profile binaries instead of debug-profile binaries.
  -h, --help         Show this usage text and exit 0.
";

const COMMAND_LIMIT: Duration = Duration::from_secs(300);
const START_LIMIT: Duration = Duration::from_secs(90);
const STOP_LIMIT: Duration = Duration::from_secs(30);
const CHUNK_TICKS: u64 = 300;
const MODULE_TICKS: u64 = 600;
const WARMUP_SAMPLES: usize = 2;
/// Fail leak check when linear slope exceeds 1.0 MB / 1k ticks AND net post-warmup growth > 8 MB.
const MAX_SLOPE_MB_PER_1K: f64 = 1.0;
const MAX_NET_GROWTH_MB: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Short,
    Long,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoakConfig {
    pub tier: Tier,
    pub ticks_per_map: u64,
    pub minutes: u64,
    pub out: PathBuf,
    pub port: u64,
    pub no_build: bool,
    pub release: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeapSample {
    pub tick: u64,
    pub heap_mb: f64,
    pub peak_mb: f64,
    pub allocations_total: u64,
    pub frees_total: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeakAnalysis {
    pub samples_used: usize,
    pub start_mb: f64,
    pub end_mb: f64,
    pub peak_mb: f64,
    pub net_growth_mb: f64,
    pub slope_mb_per_1k_ticks: f64,
    pub leaked: bool,
}

/// Ordinary-least-squares heap slope over post-warmup samples.
///
/// Skipping `warmup` initial samples prevents one-time asset/cache loads from masquerading as a
/// monotonic memory leak. Requires both slope > `max_slope_mb_per_1k` AND net growth >
/// `max_net_growth_mb` so minor allocator quantization noise never false-positives.
pub fn analyze_leak(samples: &[HeapSample], warmup: usize, max_slope_mb_per_1k: f64, max_net_growth_mb: f64) -> LeakAnalysis {
    let peak_mb = samples.iter().map(|s| s.peak_mb.max(s.heap_mb)).fold(0.0_f64, f64::max);
    let active = if samples.len() > warmup + 1 { &samples[warmup..] } else { samples };
    let n = active.len();
    if n < 2 {
        let m = active.first().map_or(0.0, |s| s.heap_mb);
        return LeakAnalysis { samples_used: n, start_mb: m, end_mb: m, peak_mb, net_growth_mb: 0.0, slope_mb_per_1k_ticks: 0.0, leaked: false };
    }
    let start_mb = active[0].heap_mb;
    let end_mb = active[n - 1].heap_mb;
    let net_growth_mb = end_mb - start_mb;
    let mean_x = active.iter().map(|s| s.tick as f64).sum::<f64>() / n as f64;
    let mean_y = active.iter().map(|s| s.heap_mb).sum::<f64>() / n as f64;
    let (mut num, mut den) = (0.0, 0.0);
    for s in active {
        let dx = s.tick as f64 - mean_x;
        let dy = s.heap_mb - mean_y;
        num += dx * dy;
        den += dx * dx;
    }
    let slope_per_tick = if den > 1e-9 { num / den } else { 0.0 };
    let slope_mb_per_1k_ticks = slope_per_tick * 1000.0;
    let leaked = slope_mb_per_1k_ticks > max_slope_mb_per_1k && net_growth_mb > max_net_growth_mb;
    LeakAnalysis {
        samples_used: n,
        start_mb: round3(start_mb),
        end_mb: round3(end_mb),
        peak_mb: round3(peak_mb),
        net_growth_mb: round3(net_growth_mb),
        slope_mb_per_1k_ticks: round4(slope_mb_per_1k_ticks),
        leaked,
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

pub fn parse_args(mut args: Args) -> Result<Option<SoakConfig>, String> {
    if args.flag("--help") || args.flag("-h") {
        return Ok(None);
    }
    let tier = match args.value("--tier")?.as_deref().unwrap_or("short") {
        "short" => Tier::Short,
        "long" => Tier::Long,
        other => return Err(format!("--tier must be short or long, not {other:?}")),
    };
    let ticks_per_map = args.number("--ticks", 3000)?;
    if ticks_per_map < 300 {
        return Err("--ticks must be at least 300".to_owned());
    }
    let minutes = args.number("--minutes", if tier == Tier::Long { 60 } else { 0 })?;
    let raw_out = args.value("--out")?.map(PathBuf::from).unwrap_or_else(|| target_dir().join("soak"));
    let out = absolute_path(&raw_out);
    let port = args.number("--port", 7780)?;
    let no_build = args.flag("--no-build");
    let release = args.flag("--release");
    args.done()?;
    Ok(Some(SoakConfig { tier, ticks_per_map, minutes, out, port, no_build, release }))
}

struct ManagedProc {
    child: Child,
    job: Option<JobObject>,
    port: u64,
    log: PathBuf,
}

impl Drop for ManagedProc {
    fn drop(&mut self) {
        stop_with_job(&mut self.child, self.job.as_ref());
    }
}

struct Harness {
    specula_exe: PathBuf,
    sepulcra_exe: PathBuf,
    out: PathBuf,
    settings: String,
}

impl Harness {
    fn new(out: &Path, release: bool) -> Harness {
        let profile = if release { "release" } else { "debug" };
        let bin = target_dir().join(profile);
        let ext = if cfg!(windows) { ".exe" } else { "" };
        let settings = out.join("settings").to_string_lossy().into_owned();
        Harness {
            specula_exe: bin.join(format!("specula{ext}")),
            sepulcra_exe: bin.join(format!("sepulcra{ext}")),
            out: out.to_path_buf(),
            settings,
        }
    }

    fn cli(&self, args: &[&str]) -> Result<(i32, Json), String> {
        let exe = self.specula_exe.to_string_lossy().into_owned();
        let mut cmd = Vec::with_capacity(args.len() + 1);
        cmd.push(exe.as_str());
        cmd.extend_from_slice(args);
        let Some((code, bytes)) = said(&cmd, &self.out, COMMAND_LIMIT) else {
            return Err(format!("`specula {}` failed to run or timed out", args.join(" ")));
        };
        let text = String::from_utf8_lossy(&bytes);
        let json = Json::parse(text.trim()).map_err(|e| format!("`specula {}` (exit {code}) non-JSON ({e}): {}", args.join(" "), text.chars().take(300).collect::<String>()))?;
        Ok((code, json))
    }

    fn call_raw(&self, port: u64, tool: &str, args: &str) -> Result<Result<Json, Json>, String> {
        let p = port.to_string();
        let (code, json) = self.cli(&["call", tool, args, "--port", &p, "--settings", &self.settings, "--as", "soak", "--role", "lead"])?;
        Ok(if code == 0 { Ok(json) } else { Err(json) })
    }

    fn call(&self, port: u64, tool: &str, args: &str) -> Result<Json, String> {
        self.call_raw(port, tool, args)?.map_err(|e| format!("{tool} {args} refused: {e}"))
    }

    fn start_exe(&self, exe: &Path, cwd: &Path, port: u64, log_name: &str, extra: &[&str]) -> Result<ManagedProc, String> {
        let log = self.out.join(log_name);
        let file = File::create(&log).and_then(|f| Ok((f.try_clone()?, f))).map_err(|e| format!("{}: {e}", log.display()))?;
        let own = |n: &str| self.out.join(n).to_string_lossy().into_owned();
        let mut cmd = Command::new(exe);
        cmd.args([
            "--headless",
            "--port",
            &port.to_string(),
            "--lead",
            "soak",
            "--settings",
            &self.settings,
            "--captures",
            &own("captures"),
            "--cache",
            &own("cache"),
            "--trace",
            &own("trace"),
            "--saves",
            &own("saves"),
            "--worlds",
            &own("worlds"),
            "--crash-dir",
            &own("crashes"),
        ]);
        cmd.args(extra).current_dir(cwd).stdin(Stdio::null()).stdout(file.0).stderr(file.1);
        let mut child = cmd.spawn().map_err(|e| format!("spawn {}: {e}", exe.display()))?;
        let job = JobObject::new(JobLimits::kill_on_close()).ok();
        if let Some(j) = &job {
            let _ = j.assign_child(&child);
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], port as u16));
        let began = Instant::now();
        loop {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
                return Ok(ManagedProc { child, job, port, log });
            }
            if let Ok(Some(status)) = child.try_wait() {
                let tail = std::fs::read_to_string(&log).unwrap_or_default();
                return Err(format!("{} exited before listening ({status}): {}", exe.display(), tail.chars().rev().take(400).collect::<String>().chars().rev().collect::<String>()));
            }
            if began.elapsed() > START_LIMIT {
                stop_with_job(&mut child, job.as_ref());
                return Err(format!("{} did not listen on port {port} within {} s ({})", exe.display(), START_LIMIT.as_secs(), log.display()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn stop_proc(&self, mut proc: ManagedProc) -> Result<(), String> {
        let p = proc.port.to_string();
        let (code, ans) = self.cli(&["stop", "--port", &p, "--settings", &self.settings])?;
        if code != 0 || at(&ans, "stopped").and_then(Json::as_bool) != Some(true) {
            return Err(format!("specula stop on port {} failed: {ans}", proc.port));
        }
        let began = Instant::now();
        loop {
            match proc.child.try_wait() {
                Ok(Some(st)) if st.success() => return Ok(()),
                Ok(Some(st)) => return Err(format!("process on port {} exited with {st} ({})", proc.port, proc.log.display())),
                Ok(None) if began.elapsed() > STOP_LIMIT => {
                    stop_with_job(&mut proc.child, proc.job.as_ref());
                    return Err(format!("process on port {} hung on shutdown ({})", proc.port, proc.log.display()));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(format!("wait port {}: {e}", proc.port)),
            }
        }
    }

    fn step_ticks(&self, port: u64, ticks: u64, allow_early_stop: bool) -> Result<(u64, u64), String> {
        let stepped = self.call(port, "time_control", &format!(r#"{{"action":"step","ticks":{ticks}}}"#))?;
        let ran = at(&stepped, "ran").and_then(Json::as_u64).unwrap_or(0);
        let queued = at(&stepped, "queued").and_then(Json::as_u64).unwrap_or(0);
        let cur = at(&stepped, "tick").and_then(Json::as_u64).unwrap_or(0);
        let target = cur + queued;
        if !allow_early_stop && ran + queued < ticks {
            return Err(format!("time_control step {ticks} only scheduled {} ticks: {stepped}", ran + queued));
        }
        if queued == 0 {
            return Ok((cur, ran));
        }
        let began = Instant::now();
        loop {
            let info = self.call(port, "time_control", r#"{"action":"info"}"#)?;
            let now = at(&info, "tick").and_then(Json::as_u64).unwrap_or(0);
            let paused = at(&info, "paused").and_then(Json::as_bool).unwrap_or(false);
            if now >= target || (allow_early_stop && paused && now > cur) {
                return Ok((now, ran + now.saturating_sub(cur)));
            }
            if began.elapsed() > Duration::from_secs(120) {
                return Err(format!("time_control step stuck at tick {now}/{target}"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn sample_memory(&self, port: u64, tick: u64) -> Result<HeapSample, String> {
        let mem = self.call(port, "perf_memory", "{}")?;
        if at(&mem, "tracking").and_then(Json::as_bool) != Some(true) {
            return Err(format!("perf_memory tracking is off: {mem}"));
        }
        Ok(HeapSample {
            tick,
            heap_mb: at(&mem, "heap_mb").and_then(Json::as_f64).unwrap_or(0.0),
            peak_mb: at(&mem, "peak_mb").and_then(Json::as_f64).unwrap_or(0.0),
            allocations_total: at(&mem, "allocations_total").and_then(Json::as_u64).unwrap_or(0),
            frees_total: at(&mem, "frees_total").and_then(Json::as_u64).unwrap_or(0),
        })
    }
}

struct MapPlan {
    id: &'static str,
    defences: &'static [(&'static str, &'static str)],
    churn_stone: &'static str,
    churn_cell: &'static str,
}

const MAPS: [MapPlan; 3] = [
    MapPlan {
        id: "map_1",
        defences: &[("warding", "top:8,12"), ("warding", "top:12,8"), ("rune_pillar", "top:7,12")],
        churn_stone: "warding",
        churn_cell: "top:7,8",
    },
    MapPlan {
        id: "map_2",
        defences: &[("frost_warding", "top:8,7"), ("frost_warding", "top:12,10"), ("gelu", "top:9,12"), ("frost_warding", "bottom:11,9")],
        churn_stone: "frost_pillar",
        churn_cell: "top:7,9",
    },
    MapPlan {
        id: "map_3",
        defences: &[("volcanic_warding", "top:9,7"), ("volcanic_warding", "top:7,10"), ("rogus", "top:11,14"), ("volcanic_warding", "bottom:11,9")],
        churn_stone: "volcanic_brazier",
        churn_cell: "top:8,12",
    },
];

fn require_hash(json: &Json, label: &str) -> Result<String, String> {
    let h = at(json, "state_hash").and_then(Json::as_str).unwrap_or("");
    if h.is_empty() {
        return Err(format!("{label} missing non-empty state_hash: {json}"));
    }
    Ok(h.to_owned())
}

fn run_map_soak(h: &Harness, port: u64, plan: &MapPlan, ticks: u64, seed: u64) -> Result<Json, String> {
    h.call(port, "time_control", r#"{"action":"pause"}"#)?;
    h.call(port, "play_new", &format!(r#"{{"seed":"{seed}","map":"{}"}}"#, plan.id))?;
    for &(stone, cell) in plan.defences {
        let _ = h.call_raw(port, "play_command", &format!(r#"{{"action":"place","stone":"{stone}","cell":"{cell}"}}"#))?;
    }
    let _ = h.call_raw(port, "play_command", r#"{"action":"call_wave"}"#)?;

    let mut samples = Vec::new();
    let mut ran_ticks = 0u64;
    let mut restarts = 0u64;
    let mut churn_ops = 0u64;
    let mut save_roundtrip_exact = false;
    let mut next_seed = seed + 1;
    let save_at = (ticks / 2).max(CHUNK_TICKS);

    samples.push(h.sample_memory(port, 0)?);
    while ran_ticks < ticks {
        let step = (ticks - ran_ticks).min(CHUNK_TICKS);
        h.step_ticks(port, step, false)?;
        ran_ticks += step;

        // Churn build -> upgrade -> sell on the map's dedicated churn cell (game refusals like
        // not_enough_dust are expected under heavy waves, never crashes).
        for args in [
            format!(r#"{{"action":"place","stone":"{}","cell":"{}"}}"#, plan.churn_stone, plan.churn_cell),
            format!(r#"{{"action":"upgrade","cell":"{}"}}"#, plan.churn_cell),
            format!(r#"{{"action":"sell","cell":"{}"}}"#, plan.churn_cell),
        ] {
            if h.call_raw(port, "play_command", &args)?.is_ok() {
                churn_ops += 1;
            }
        }
        let _ = h.call_raw(port, "play_command", r#"{"action":"call_wave"}"#)?;

        // Mid-run Save v4 write + deterministic reload verification.
        if !save_roundtrip_exact && ran_ticks >= save_at {
            let save_name = format!("soak_{}", plan.id);
            h.call(port, "save_write", &format!(r#"{{"name":"{save_name}","overwrite":true,"force":true}}"#))?;
            let st0 = h.call(port, "play_state", "{}")?;
            let tick0 = at(&st0, "tick").and_then(Json::as_u64).unwrap_or(0);
            let hash0 = require_hash(&st0, "play_state(save)")?;
            h.step_ticks(port, 150, false)?;
            let st1 = h.call(port, "play_state", "{}")?;
            let wh1 = h.call(port, "world_hash", "{}")?;
            let hash1 = require_hash(&st1, "play_state(pre-reload)")?;
            let world1 = require_hash(&wh1, "world_hash(pre-reload)")?;

            h.call(port, "save_read", &format!(r#"{{"name":"{save_name}","force":true}}"#))?;
            let st_re = h.call(port, "play_state", "{}")?;
            let tick_re = at(&st_re, "tick").and_then(Json::as_u64).unwrap_or(u64::MAX);
            let hash_re = require_hash(&st_re, "play_state(restored)")?;
            if tick_re != tick0 || hash_re != hash0 {
                return Err(format!("{}: save_read restored tick={tick_re}/hash={hash_re}, expected tick={tick0}/hash={hash0}", plan.id));
            }
            h.step_ticks(port, 150, false)?;
            let st2 = h.call(port, "play_state", "{}")?;
            let wh2 = h.call(port, "world_hash", "{}")?;
            let hash2 = require_hash(&st2, "play_state(post-reload)")?;
            let world2 = require_hash(&wh2, "world_hash(post-reload)")?;
            if hash2 != hash1 || world2 != world1 {
                return Err(format!("{}: post-reload determinism diverged: state {hash2} vs {hash1}, world {world2} vs {world1}", plan.id));
            }
            ran_ticks += 150;
            save_roundtrip_exact = true;
        }

        let st = h.call(port, "play_state", "{}")?;
        if matches!(at(&st, "outcome").and_then(Json::as_str), Some("victory" | "defeat")) && ran_ticks < ticks {
            h.call(port, "play_new", &format!(r#"{{"seed":"{next_seed}","map":"{}"}}"#, plan.id))?;
            next_seed += 1;
            restarts += 1;
            for &(stone, cell) in plan.defences {
                let _ = h.call_raw(port, "play_command", &format!(r#"{{"action":"place","stone":"{stone}","cell":"{cell}"}}"#))?;
            }
            let _ = h.call_raw(port, "play_command", r#"{"action":"call_wave"}"#)?;
        }
        samples.push(h.sample_memory(port, ran_ticks)?);
    }

    let final_state = h.call(port, "play_state", "{}")?;
    let final_world = h.call(port, "world_hash", "{}")?;
    let final_state_hash = require_hash(&final_state, "play_state(final)")?;
    let final_world_hash = require_hash(&final_world, "world_hash(final)")?;
    let leak = analyze_leak(&samples, WARMUP_SAMPLES, MAX_SLOPE_MB_PER_1K, MAX_NET_GROWTH_MB);
    Ok(Json::obj([
        ("map", Json::from(plan.id)),
        ("ticks", Json::from(ran_ticks)),
        ("restarts", Json::from(restarts)),
        ("churn_ops", Json::from(churn_ops)),
        ("save_roundtrip_exact", Json::from(save_roundtrip_exact)),
        ("final_state_hash", Json::from(final_state_hash)),
        ("final_world_hash", Json::from(final_world_hash)),
        ("leak", leak_json(&leak)),
    ]))
}

fn run_module_soak(h: &Harness, port: u64) -> Result<Json, String> {
    let projects = h.out.join("projects");
    let project = projects.join("soakmod");
    if project.exists() {
        let _ = std::fs::remove_dir_all(&project);
    }
    let (code, made) = h.cli(&["new", "soakmod", "--in", &projects.to_string_lossy(), "--settings", &h.settings])?;
    if code != 0 {
        return Err(format!("specula new soakmod failed: {made}"));
    }
    let proj_s = project.to_string_lossy().into_owned();
    let proc = h.start_exe(&h.specula_exe, &project, port, "soak-module.log", &["--project", &proj_s])?;
    let res = (|| -> Result<Json, String> {
        let built = h.call(port, "logic_build", r#"{"path":"modules/soakmod"}"#)?;
        if at(&built, "ok").and_then(Json::as_bool) != Some(true) {
            return Err(format!("soakmod logic_build failed: {built}"));
        }
        h.call(port, "game_act", r#"{"action":"start"}"#)?;
        h.call(port, "time_control", r#"{"action":"pause"}"#)?;
        let mut samples = Vec::new();
        let mut total_ran = 0u64;
        let mut rounds = 1u64;
        samples.push(h.sample_memory(port, 0)?);
        while total_ran < MODULE_TICKS {
            let chunk = (MODULE_TICKS - total_ran).min(100);
            let (_, ran) = h.step_ticks(port, chunk, true)?;
            total_ran += ran.max(1);
            let _ = h.call_raw(port, "game_act", r#"{"action":"tap"}"#)?;
            let gs = h.call(port, "game_state", "{}")?;
            if at(&gs, "phase").and_then(Json::as_str) != Some("running") && total_ran < MODULE_TICKS {
                h.call(port, "game_act", r#"{"action":"title"}"#)?;
                h.call(port, "game_act", r#"{"action":"start"}"#)?;
                h.call(port, "time_control", r#"{"action":"pause"}"#)?;
                rounds += 1;
            }
            samples.push(h.sample_memory(port, total_ran)?);
        }
        let wh = h.call(port, "world_hash", "{}")?;
        let world_hash = require_hash(&wh, "world_hash(module)")?;
        let leak = analyze_leak(&samples, 1, MAX_SLOPE_MB_PER_1K, MAX_NET_GROWTH_MB);
        Ok(Json::obj([
            ("project", Json::from("soakmod")),
            ("ticks", Json::from(total_ran)),
            ("rounds", Json::from(rounds)),
            ("world_hash", Json::from(world_hash)),
            ("leak", leak_json(&leak)),
        ]))
    })();
    let stop_res = h.stop_proc(proc);
    let out = res?;
    stop_res?;
    Ok(out)
}

fn leak_json(l: &LeakAnalysis) -> Json {
    Json::obj([
        ("samples_used", Json::from(l.samples_used as u64)),
        ("start_mb", Json::from(l.start_mb)),
        ("end_mb", Json::from(l.end_mb)),
        ("peak_mb", Json::from(l.peak_mb)),
        ("net_growth_mb", Json::from(l.net_growth_mb)),
        ("slope_mb_per_1k_ticks", Json::from(l.slope_mb_per_1k_ticks)),
        ("leaked", Json::from(l.leaked)),
    ])
}

fn ensure_binaries(release: bool) -> Result<(), String> {
    let mut args = vec!["cargo", "build", "-p", "specula", "-p", "sepulcra-app"];
    if release {
        args.push("--release");
    }
    let Some((code, _)) = said(&args, &root(), Duration::from_secs(600)) else {
        return Err("building specula and sepulcra-app timed out".to_owned());
    };
    if code != 0 {
        return Err(format!("`{}` exited with {code}", args.join(" ")));
    }
    Ok(())
}

pub fn main(args: Args) -> i32 {
    let cfg = match parse_args(args) {
        Ok(Some(c)) => c,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(e) => {
            println!("soak: {e}");
            return 2;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&cfg.out) {
        println!("soak: cannot create {}: {e}", cfg.out.display());
        return 1;
    }
    let out = absolute_path(&cfg.out);
    if !cfg.no_build {
        if let Err(e) = ensure_binaries(cfg.release) {
            println!("soak: {e}");
            return 1;
        }
    }
    let h = Harness::new(&out, cfg.release);
    if !h.specula_exe.is_file() || !h.sepulcra_exe.is_file() {
        println!("soak: missing binaries ({} or {}); build them or omit --no-build", h.specula_exe.display(), h.sepulcra_exe.display());
        return 1;
    }

    let started = Instant::now();
    let sep_proc = match h.start_exe(&h.sepulcra_exe, &root(), cfg.port, "soak-sepulcra.log", &["--", "--mute", "--title", "off", "--intro", "off"]) {
        Ok(p) => p,
        Err(e) => {
            println!("soak: {e}");
            return 1;
        }
    };

    let mut map_reports = Vec::new();
    let mut cycle = 0u64;
    let deadline = if cfg.tier == Tier::Long { Some(started + Duration::from_secs(cfg.minutes * 60)) } else { None };
    let mut failure: Option<String> = None;

    loop {
        for plan in &MAPS {
            match run_map_soak(&h, cfg.port, plan, cfg.ticks_per_map, 7 + cycle * 100) {
                Ok(rep) => {
                    if at(&rep, "leak.leaked").and_then(Json::as_bool) == Some(true) {
                        failure = Some(format!("{} leaked heap memory: {}", plan.id, rep));
                    }
                    map_reports.push(rep);
                }
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
            if failure.is_some() {
                break;
            }
            if deadline.is_some_and(|d| Instant::now() >= d) {
                break;
            }
        }
        cycle += 1;
        if failure.is_some() || deadline.is_none_or(|d| Instant::now() >= d) {
            break;
        }
    }

    if let Err(e) = h.stop_proc(sep_proc) {
        if failure.is_none() {
            failure = Some(e);
        }
    }

    let module_report = if failure.is_none() {
        match run_module_soak(&h, cfg.port + 1) {
            Ok(rep) => {
                if at(&rep, "leak.leaked").and_then(Json::as_bool) == Some(true) {
                    failure = Some(format!("module soak leaked heap memory: {rep}"));
                }
                Some(rep)
            }
            Err(e) => {
                failure = Some(e);
                None
            }
        }
    } else {
        None
    };

    let total_ticks: u64 = map_reports.iter().filter_map(|r| at(r, "ticks").and_then(Json::as_u64)).sum::<u64>()
        + module_report.as_ref().and_then(|r| at(r, "ticks").and_then(Json::as_u64)).unwrap_or(0);
    let pass = failure.is_none();
    let report = Json::obj([
        ("schema", Json::from("specula.soak.v1")),
        ("tier", Json::from(if cfg.tier == Tier::Short { "short" } else { "long" })),
        ("pass", Json::from(pass)),
        ("elapsed_s", Json::from(round3(started.elapsed().as_secs_f64()))),
        ("cycles", Json::from(cycle)),
        ("total_ticks", Json::from(total_ticks)),
        ("maps", Json::Arr(map_reports)),
        ("module", module_report.unwrap_or(Json::Null)),
        ("error", failure.as_ref().map_or(Json::Null, |e| Json::from(e.as_str()))),
    ]);
    let report_path = cfg.out.join("soak-report.json");
    let _ = std::fs::write(&report_path, report.to_pretty());
    println!(
        "soak {}: {total_ticks} ticks in {:.1}s (report: {})",
        if pass { "PASS" } else { "FAIL" },
        started.elapsed().as_secs_f64(),
        report_path.display()
    );
    if let Some(err) = failure {
        println!("  error: {err}");
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(tick: u64, heap_mb: f64) -> HeapSample {
        HeapSample { tick, heap_mb, peak_mb: heap_mb, allocations_total: tick * 10, frees_total: tick * 10 }
    }

    #[test]
    fn leak_detector_accepts_flat_and_warmup_step_and_flags_steady_growth() {
        // Warm-up jump (ticks 0 -> 300) followed by flat steady-state heap must NOT flag a leak.
        let steady = vec![
            sample(0, 12.0),
            sample(300, 38.0),
            sample(600, 38.2),
            sample(900, 38.1),
            sample(1200, 38.3),
            sample(1500, 38.2),
            sample(1800, 38.25),
        ];
        let ok = analyze_leak(&steady, WARMUP_SAMPLES, MAX_SLOPE_MB_PER_1K, MAX_NET_GROWTH_MB);
        assert!(!ok.leaked, "flat post-warmup heap should pass: {ok:?}");
        assert!(ok.slope_mb_per_1k_ticks.abs() < 0.2, "{ok:?}");

        // Steady leak of +5 MB every 1,000 ticks (> 1 MB/1k slope and > 8 MB growth) MUST fail.
        let leaking: Vec<HeapSample> = (0..10).map(|i| sample(i * 300, 20.0 + (i as f64) * 1.5)).collect();
        let bad = analyze_leak(&leaking, WARMUP_SAMPLES, MAX_SLOPE_MB_PER_1K, MAX_NET_GROWTH_MB);
        assert!(bad.leaked, "steady +5 MB/1k tick leak must fail: {bad:?}");
        assert!((bad.slope_mb_per_1k_ticks - 5.0).abs() < 0.01, "{bad:?}");
    }

    #[test]
    fn parse_args_checks_tiers_bounds_help_and_absolutizes_out() {
        assert_eq!(parse_args(Args::new(vec!["--help".into()])), Ok(None));
        assert_eq!(parse_args(Args::new(vec!["-h".into()])), Ok(None));

        let a = Args::new(vec![
            "--tier".into(),
            "short".into(),
            "--ticks".into(),
            "3000".into(),
            "--no-build".into(),
            "--out".into(),
            "target/soak-rel-test".into(),
        ]);
        let cfg = parse_args(a).unwrap().expect("not help");
        assert_eq!(cfg.tier, Tier::Short);
        assert_eq!(cfg.ticks_per_map, 3000);
        assert!(cfg.no_build);
        assert!(cfg.out.is_absolute(), "relative --out must be absolutized: {}", cfg.out.display());
        assert!(cfg.out.ends_with(Path::new("target").join("soak-rel-test")));

        let bad_tier = Args::new(vec!["--tier".into(), "forever".into()]);
        assert!(parse_args(bad_tier).is_err());

        let too_short = Args::new(vec!["--ticks".into(), "10".into()]);
        assert!(parse_args(too_short).is_err());
    }
}
