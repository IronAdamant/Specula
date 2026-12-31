//! Parallel test binary scheduler for `examen gate`: compiles workspace test binaries once with
//! `cargo test --no-run --message-format=json-render-diagnostics`, then executes binaries
//! concurrently across a CPU/GPU resource pool (longest-job-first using saved historical timings)
//! while emitting clean, non-interleaved Cargo-format logs for [`crate::testlog`].
//!
//! Zero external dependencies (std-only Rust, `AGENTS.md` rule 1 & rule 16).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_sys::job::{JobLimits, JobObject};

use crate::run::{stop_tree, Ran};
use crate::testlog::Exit;

/// Packages whose test binaries touch Vulkan, Win32 windows, or WASAPI audio devices: scheduled
/// under a single GPU/device slot so cross-process driver contention never causes flakes or OOM.
const GPU_PACKAGES: &[&str] = &["specula", "specula-gpu", "sepulcra-app", "specula-platform", "specula-audio"];

/// Pure-CPU integration test targets inside `specula` that never open Vulkan/Win32/WASAPI devices
/// and therefore run safely in parallel with GPU test binaries across CPU worker slots.
const SPECULA_CPU_ONLY_TESTS: &[&str] = &[
    "authority_guard",
    "claims_steps",
    "clock_guard",
    "cloud_swarm_e2e",
    "determinism_lints",
    "disk_guard",
    "dll_owners",
    "driven_by_roundtrip",
    "effects_alloc",
    "engine_thread_guard",
    "entity_refs_alloc",
    "evals_suite",
    "exemplaria_section11",
    "external_consumer",
    "follow_camera_alloc",
    "gallery",
    "inputguard_guard",
    "joint_claims",
    "mod_sandbox_e2e",
    "module_reload",
    "mount_hold_guard",
    "outliner_alloc",
    "print_guard",
    "remote_path_guard",
    "reply_wait_guard",
    "script_settings_guard",
    "shape_budget",
    "sight_model_fit",
    "start_pass_guard",
    "superhuman_sight_zones",
    "transient_alloc",
    "wholesale_guard",
    "write_policy_guard",
    "zero_dep",
];

/// Heavy pure-CPU packages that benefit from a larger per-binary thread share.
const HEAVY_CPU_PACKAGES: &[&str] = &["specula-formae", "specula-model", "specula-exemplaria", "specula-studio", "specula-effectus", "specula-elementa", "specula-anim", "sepulcra"];

/// One compiled Rust test binary discovered from Cargo's JSON artifact stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestBinary {
    /// Cargo package name (e.g. `specula`, `specula-formae`).
    pub package: String,
    /// Stable timing key (`<package>::<kind>::<target_name>`).
    pub key: String,
    /// Cargo-compatible banner label (`unittests src/lib.rs`, `tests/foo.rs`, etc.).
    pub label: String,
    /// Target kind (`lib`, `bin`, `test`, `example`, etc.).
    pub kind: String,
    /// Package manifest directory (`CARGO_MANIFEST_DIR` and process working directory).
    pub manifest_dir: PathBuf,
    /// Path to the compiled test executable.
    pub executable: PathBuf,
}

impl TestBinary {
    pub fn is_lib(&self) -> bool {
        self.kind == "lib" || self.kind == "rlib" || self.kind == "cdylib" || self.kind == "dylib" || self.kind == "proc-macro"
    }

    pub fn is_gpu(&self) -> bool {
        if self.package == "specula" && self.kind == "test" {
            if let Some(target_name) = self.key.rsplit("::").next() {
                if SPECULA_CPU_ONLY_TESTS.contains(&target_name) {
                    return false;
                }
            }
        }
        GPU_PACKAGES.contains(&self.package.as_str())
    }
}

/// Result of compiling test binaries with `cargo test --no-run`.
pub struct BuiltTests {
    pub exit: Exit,
    pub binaries: Vec<TestBinary>,
    pub build_log: String,
    pub seconds: f64,
}

/// Reads `[package] name = "..."` from a `Cargo.toml` file.
pub fn package_name_from_manifest(manifest: &Path) -> Option<String> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let mut in_pkg = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_pkg = line == "[package]";
            continue;
        }
        if in_pkg && line.starts_with("name") {
            let after = line[4..].trim_start();
            if let Some(rest) = after.strip_prefix('=') {
                let val = rest.trim().strip_prefix('"')?.split('"').next()?;
                if !val.is_empty() {
                    return Some(val.to_owned());
                }
            }
        }
    }
    None
}

/// Parses Cargo's `--message-format=json` lines into deduplicated compiled test binaries.
pub fn parse_artifacts(jsonl: &str) -> Vec<TestBinary> {
    let mut manifest_names: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut seen_exe: BTreeSet<PathBuf> = BTreeSet::new();
    let mut out = Vec::new();
    for line in jsonl.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = Json::parse(trimmed) else { continue };
        if v.get("reason").and_then(Json::as_str) != Some("compiler-artifact") {
            continue;
        }
        if v.get("profile").and_then(|p| p.get("test")).and_then(Json::as_bool) != Some(true) {
            continue;
        }
        let Some(exe_str) = v.get("executable").and_then(Json::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let exe = PathBuf::from(exe_str);
        if !seen_exe.insert(exe.clone()) {
            continue;
        }
        let Some(manifest_str) = v.get("manifest_path").and_then(Json::as_str) else { continue };
        let manifest_path = PathBuf::from(manifest_str);
        let manifest_dir = manifest_path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let target = v.get("target");
        let target_name = target.and_then(|t| t.get("name")).and_then(Json::as_str).unwrap_or("unknown");
        let kind = target
            .and_then(|t| t.get("kind"))
            .and_then(Json::as_array)
            .and_then(|a| a.first())
            .and_then(Json::as_str)
            .unwrap_or("test")
            .to_owned();
        let src_path = target.and_then(|t| t.get("src_path")).and_then(Json::as_str).map(PathBuf::from);
        let package = manifest_names
            .entry(manifest_path.clone())
            .or_insert_with(|| package_name_from_manifest(&manifest_path).unwrap_or_else(|| target_name.to_owned()))
            .clone();
        let rel_src = src_path
            .as_deref()
            .and_then(|p| p.strip_prefix(&manifest_dir).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| target_name.to_owned());
        let label = if kind == "test" { rel_src } else { format!("unittests {rel_src}") };
        let key = format!("{package}::{kind}::{target_name}");
        out.push(TestBinary { package, key, label, kind, manifest_dir, executable: exe });
    }
    out
}

/// Runs `cmd` (expected to include `--message-format=json-render-diagnostics`), capturing stdout
/// JSON lines and stderr compiler diagnostics into separate files (deadlock-free on Windows) and
/// returning the discovered test binaries.
pub fn build_and_discover(cmd: &[String], cwd: &Path, out_dir: &Path, stem: &str, env: &[(&str, String)], limit: Duration) -> BuiltTests {
    let started = Instant::now();
    let jsonl_path = out_dir.join(format!("{stem}-artifacts.jsonl"));
    let stderr_path = out_dir.join(format!("{stem}-build.log"));
    let exit = match (File::create(&jsonl_path), File::create(&stderr_path)) {
        (Ok(stdout_file), Ok(stderr_file)) => {
            let mut c = Command::new(&cmd[0]);
            c.args(&cmd[1..]).current_dir(cwd).stdin(Stdio::null()).stdout(stdout_file).stderr(stderr_file);
            for (k, v) in env {
                c.env(k, v);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                c.process_group(0);
            }
            match c.spawn() {
                Ok(mut child) => {
                    let job = JobObject::new(JobLimits::kill_on_close()).ok();
                    let assigned = job.as_ref().filter(|j| j.assign_child(&child).is_ok());
                    wait_child(&mut child, assigned, started, limit)
                }
                Err(e) => {
                    let _ = std::fs::write(&stderr_path, format!("could not start {:?}: {e}\n", cmd[0]));
                    Exit::Code(127)
                }
            }
        }
        _ => Exit::Code(127),
    };
    let jsonl = std::fs::read(&jsonl_path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let build_log = std::fs::read(&stderr_path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let _ = std::fs::remove_file(&jsonl_path);
    let binaries = if exit.ok() { parse_artifacts(&jsonl) } else { Vec::new() };
    BuiltTests { exit, binaries, build_log, seconds: started.elapsed().as_secs_f64() }
}

fn wait_child(child: &mut std::process::Child, job: Option<&JobObject>, started: Instant, limit: Duration) -> Exit {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Exit::Code(status.code().unwrap_or(-1)),
            Ok(None) => {}
            Err(_) => return Exit::Code(-1),
        }
        if started.elapsed() >= limit {
            if let Some(j) = job {
                let _ = j.terminate(1);
            }
            stop_tree(child);
            return Exit::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Loads saved per-binary runtimes (`timings.json`) for longest-job-first scheduling.
pub fn load_timings(path: &Path) -> BTreeMap<String, f64> {
    let Ok(text) = std::fs::read_to_string(path) else { return BTreeMap::new() };
    let Ok(Json::Obj(entries)) = Json::parse(&text) else { return BTreeMap::new() };
    entries.into_iter().filter_map(|(k, v)| v.as_f64().map(|s| (k, s))).collect()
}

/// Saves per-binary runtimes (`timings.json`).
pub fn save_timings(path: &Path, timings: &BTreeMap<String, f64>) {
    let entries: Vec<(String, Json)> = timings.iter().map(|(k, v)| (k.clone(), Json::Num((*v * 100.0).round() / 100.0))).collect();
    let _ = std::fs::write(path, Json::Obj(entries).to_pretty() + "\n");
}

/// Estimated duration in seconds for longest-job-first ordering when `timings` has no entry yet.
fn estimate_seconds(b: &TestBinary, timings: &BTreeMap<String, f64>) -> f64 {
    if let Some(&s) = timings.get(&b.key) {
        return s;
    }
    match (b.package.as_str(), b.is_lib()) {
        ("specula-formae", true) => 200.0,
        ("specula", true) => 160.0,
        ("specula-model", true) => 150.0,
        ("specula-model", false) => 60.0,
        ("specula-exemplaria", _) => 60.0,
        ("specula-formae", false) => 50.0,
        ("specula-gpu", _) => 20.0,
        ("sepulcra-app", _) => 20.0,
        ("specula", false) => 15.0,
        (p, true) if HEAVY_CPU_PACKAGES.contains(&p) => 25.0,
        _ => 1.0,
    }
}

/// Total concurrent test-thread budget for the host: uses all cores on small CI runners (<= 8
/// threads), and caps large multi-core hosts/laptops at half of logical threads (max 16) so
/// parallel test binaries hold full turbo boost without tripping thermal latches or RAM swapping.
pub fn pool_budget(hw_cpus: usize) -> usize {
    let hw = hw_cpus.max(1);
    if hw <= 8 {
        hw
    } else {
        (hw / 2).clamp(8, 16)
    }
}

/// Per-binary `--test-threads` budget chosen from the concurrent `pool` budget and binary type.
pub fn threads_for(b: &TestBinary, pool: usize, est_secs: f64) -> usize {
    let pool = pool.max(1);
    if b.package == "specula" && b.is_lib() {
        // 6 threads at pool=16: pairs cleanly with `specula-formae::lib` (10 threads) at t = 0
        // without exceeding the 16-thread thermal/RAM ceiling.
        return (pool * 3 / 8).clamp(1, 8);
    }
    if b.is_gpu() {
        return (pool / 4).clamp(1, 4);
    }
    if b.package == "specula-formae" && b.is_lib() {
        // Largest pure-CPU suite: 10 threads at pool=16 so `specula::lib` (6) runs alongside it.
        return (pool * 5 / 8).clamp(1, 10);
    }
    if HEAVY_CPU_PACKAGES.contains(&b.package.as_str()) || est_secs >= 10.0 {
        let cap = if b.is_lib() { 8 } else { 6 };
        return (pool / 2).clamp(1, cap);
    }
    (pool / 4).clamp(1, 4)
}

/// Runs a single compiled test binary directly with `CARGO_MANIFEST_DIR` / `CARGO_PKG_NAME` set
/// and working directory set to its package manifest folder, capturing all output via a temp log.
pub fn run_one_binary(b: &TestBinary, args: &[String], env: &[(&str, String)], scratch_log: &Path, limit: Duration) -> (Exit, String, f64) {
    let started = Instant::now();
    let exit = match File::create(scratch_log).and_then(|f| Ok((f.try_clone()?, f))) {
        Ok((out, err)) => {
            let mut c = Command::new(&b.executable);
            c.args(args)
                .current_dir(&b.manifest_dir)
                .env("CARGO_MANIFEST_DIR", &b.manifest_dir)
                .env("CARGO_PKG_NAME", &b.package)
                .stdin(Stdio::null())
                .stdout(out)
                .stderr(err);
            for (k, v) in env {
                c.env(k, v);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                c.process_group(0);
            }
            match c.spawn() {
                Ok(mut child) => {
                    let job = JobObject::new(JobLimits::kill_on_close()).ok();
                    let assigned = job.as_ref().filter(|j| j.assign_child(&child).is_ok());
                    wait_child(&mut child, assigned, started, limit)
                }
                Err(e) => {
                    let _ = std::fs::write(scratch_log, format!("could not start {}: {e}\n", b.executable.display()));
                    Exit::Code(127)
                }
            }
        }
        Err(_) => Exit::Code(127),
    };
    let output = std::fs::read(scratch_log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
    let _ = std::fs::remove_file(scratch_log);
    (exit, output, started.elapsed().as_secs_f64())
}

struct QueueJob {
    idx: usize,
    binary: TestBinary,
    threads: usize,
    gpu: bool,
    est_secs: f64,
}

struct PoolState {
    pending: Vec<QueueJob>,
    avail_threads: usize,
    gpu_busy: bool,
    finished: usize,
    aborted: bool,
    results: Vec<(usize, String, Exit, String, f64)>,
}

/// Output paths and runtime options for [`run_binaries_parallel`].
pub struct ParallelRun<'a> {
    pub build_log: &'a str,
    pub extra_tail_log: Option<(&'a str, Exit)>,
    pub log_path: &'a Path,
    pub timings_path: &'a Path,
    pub out_dir: &'a Path,
    pub env: &'a [(&'a str, String)],
    pub step_limit: Duration,
}

/// Appends `SPECULA_BUILD_THREADS=2` to `env_owned` for parallel test child binaries unless the
/// caller or parent environment explicitly configured `SPECULA_BUILD_THREADS`, keeping concurrent
/// test binaries safely within the 4.7 GB Windows pagefile.
fn apply_parallel_build_thread_cap(env_owned: &mut Vec<(String, String)>, parent_has_var: bool) {
    if !parent_has_var && !env_owned.iter().any(|(k, _)| k == "SPECULA_BUILD_THREADS") {
        env_owned.push(("SPECULA_BUILD_THREADS".to_owned(), "2".to_owned()));
    }
}

/// Executes `binaries` concurrently across a CPU/GPU resource pool (longest-job-first), writes a
/// clean Cargo-compatible combined log to `opts.log_path`, updates `opts.timings_path`, and
/// returns a [`Ran`] compatible with [`crate::testlog::parse`].
pub fn run_binaries_parallel(binaries: &[TestBinary], opts: ParallelRun<'_>) -> Ran {
    let ParallelRun { build_log, extra_tail_log, log_path, timings_path, out_dir, env, step_limit } = opts;
    let started = Instant::now();
    let hw_cpus = std::thread::available_parallelism().map_or(8, |n| n.get());
    let total_cpus = pool_budget(hw_cpus);
    let mut timings = load_timings(timings_path);
    let mut jobs: Vec<QueueJob> = binaries
        .iter()
        .enumerate()
        .map(|(idx, b)| {
            let est = estimate_seconds(b, &timings);
            QueueJob { idx, binary: b.clone(), threads: threads_for(b, total_cpus, est), gpu: b.is_gpu(), est_secs: est }
        })
        .collect();
    // Longest-job-first so stragglers start at t = 0 and never dangle at the tail.
    jobs.sort_by(|a, b| b.est_secs.total_cmp(&a.est_secs).then_with(|| a.binary.key.cmp(&b.binary.key)));
    let total = jobs.len();
    let workers = total_cpus.min(total.max(1)).min(8);

    let state = Arc::new((
        Mutex::new(PoolState { pending: jobs, avail_threads: total_cpus, gpu_busy: false, finished: 0, aborted: false, results: Vec::with_capacity(total) }),
        Condvar::new(),
    ));

    let mut env_owned: Vec<(String, String)> = env.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
    if !env_owned.iter().any(|(k, _)| k == "SPECULA_STAGE_CACHE_DIR")
        && std::env::var_os("SPECULA_STAGE_CACHE_DIR").is_none()
        && std::env::var("SPECULA_DISK_CACHE").ok().as_deref() != Some("0")
    {
        let cache_dir = out_dir.parent().unwrap_or(out_dir).join("specula-stage-cache");
        env_owned.push(("SPECULA_STAGE_CACHE_DIR".to_owned(), cache_dir.display().to_string()));
    }
    apply_parallel_build_thread_cap(&mut env_owned, std::env::var_os("SPECULA_BUILD_THREADS").is_some());
    let deadline = started + step_limit;

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let state = Arc::clone(&state);
            let env_ref = &env_owned;
            scope.spawn(move || {
                let (lock, cvar) = &*state;
                loop {
                    let job = {
                        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
                        loop {
                            if guard.aborted || guard.pending.is_empty() {
                                return;
                            }
                            let now = Instant::now();
                            if now >= deadline {
                                guard.aborted = true;
                                cvar.notify_all();
                                return;
                            }
                            let pos = guard.pending.iter().position(|j| (!j.gpu || !guard.gpu_busy) && (j.threads <= guard.avail_threads || guard.avail_threads == total_cpus));
                            if let Some(i) = pos {
                                let j = guard.pending.remove(i);
                                guard.avail_threads = guard.avail_threads.saturating_sub(j.threads);
                                if j.gpu {
                                    guard.gpu_busy = true;
                                }
                                break j;
                            }
                            let wait_for = deadline.saturating_duration_since(now).min(Duration::from_millis(250));
                            let (g, _) = cvar.wait_timeout(guard, wait_for).unwrap_or_else(|p| p.into_inner());
                            guard = g;
                        }
                    };

                    let remaining = deadline.saturating_duration_since(Instant::now());
                    let bin_limit = remaining.min(Duration::from_secs(20 * 60));
                    let scratch = out_dir.join(format!("par-{}-{}.tmp.log", std::process::id(), job.idx));
                    let args = vec!["--test-threads".to_owned(), job.threads.to_string()];
                    let env_slice: Vec<(&str, String)> = env_ref.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                    let (exit, out, secs) = run_one_binary(&job.binary, &args, &env_slice, &scratch, bin_limit);

                    let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
                    guard.avail_threads = (guard.avail_threads + job.threads).min(total_cpus);
                    if job.gpu {
                        guard.gpu_busy = false;
                    }
                    guard.finished += 1;
                    let done = guard.finished;
                    if !exit.ok() || secs >= 15.0 {
                        println!("  [{done}/{total}] {} ({}): {} in {:.1} s", job.binary.package, job.binary.label, exit.said(), secs);
                    }
                    guard.results.push((job.idx, job.binary.key.clone(), exit, out, secs));
                    cvar.notify_all();
                }
            });
        }
    });

    let mut guard = state.0.lock().unwrap_or_else(|p| p.into_inner());
    let timed_out = guard.aborted || !guard.pending.is_empty();
    guard.results.sort_by_key(|r| r.0);

    let mut combined = String::with_capacity(build_log.len() + 64 * 1024);
    if !build_log.is_empty() {
        combined.push_str(build_log);
        if !combined.ends_with('\n') {
            combined.push('\n');
        }
    }
    let mut overall_exit = if timed_out { Exit::TimedOut } else { Exit::Code(0) };
    for (idx, key, exit, out, secs) in &guard.results {
        timings.insert(key.clone(), *secs);
        let b = &binaries[*idx];
        combined.push_str(&format!("     Running {} ({})\n", b.label, b.executable.display()));
        combined.push_str(out);
        if !combined.ends_with('\n') {
            combined.push('\n');
        }
        if !exit.ok() {
            if overall_exit.ok() {
                overall_exit = *exit;
            }
            if !out.contains("FAILED") {
                combined.push_str(&format!(
                    "error: test failed, to rerun pass `-p {}` (process didn't exit successfully: {})\n",
                    b.package,
                    exit.said()
                ));
            }
        }
    }
    if let Some((tail, tail_exit)) = extra_tail_log {
        combined.push_str(tail);
        if !combined.ends_with('\n') {
            combined.push('\n');
        }
        if !tail_exit.ok() && overall_exit.ok() {
            overall_exit = tail_exit;
        }
    }
    save_timings(timings_path, &timings);
    if let Ok(mut f) = File::create(log_path) {
        let _ = f.write_all(combined.as_bytes());
    }
    Ran { exit: overall_exit, log: combined, seconds: started.elapsed().as_secs_f64() }
}

/// Runs a filtered set of test binaries sequentially (one at a time, `--test-threads 1`) for the
/// `speed` step so tight timing budgets run alone with zero Cargo relinking overhead.
pub fn run_binaries_sequential(binaries: &[&TestBinary], args: &[String], env: &[(&str, String)], log_path: &Path, out_dir: &Path, step_limit: Duration) -> Ran {
    let started = Instant::now();
    let deadline = started + step_limit;
    let mut combined = String::new();
    let mut overall_exit = Exit::Code(0);
    for (i, b) in binaries.iter().enumerate() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            overall_exit = Exit::TimedOut;
            break;
        }
        let scratch = out_dir.join(format!("seq-{}-{i}.tmp.log", std::process::id()));
        let (exit, out, _) = run_one_binary(b, args, env, &scratch, remaining);
        combined.push_str(&format!("     Running {} ({})\n", b.label, b.executable.display()));
        combined.push_str(&out);
        if !combined.ends_with('\n') {
            combined.push('\n');
        }
        if !exit.ok() {
            if overall_exit.ok() {
                overall_exit = exit;
            }
            if !out.contains("FAILED") {
                combined.push_str(&format!(
                    "error: test failed, to rerun pass `-p {}` (process didn't exit successfully: {})\n",
                    b.package,
                    exit.said()
                ));
            }
        }
    }
    if let Ok(mut f) = File::create(log_path) {
        let _ = f.write_all(combined.as_bytes());
    }
    Ran { exit: overall_exit, log: combined, seconds: started.elapsed().as_secs_f64() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_test_artifacts_and_ignores_non_test_outputs() {
        let dir = std::env::temp_dir().join(format!("examen-par-parse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let manifest = dir.join("Cargo.toml");
        std::fs::write(&manifest, "[package]\nname = \"alpha-pkg\"\nversion = \"0.1.0\"\n").unwrap();
        let m_json = Json::Str(manifest.display().to_string()).to_string();
        let lib_src = Json::Str(dir.join("src/lib.rs").display().to_string()).to_string();
        let int_src = Json::Str(dir.join("tests/it.rs").display().to_string()).to_string();
        let exe1 = Json::Str(dir.join("alpha.exe").display().to_string()).to_string();
        let exe2 = Json::Str(dir.join("it.exe").display().to_string()).to_string();
        let jsonl = format!(
            concat!(
                "{{\"reason\":\"compiler-artifact\",\"manifest_path\":{m},\"target\":{{\"name\":\"alpha_pkg\",\"kind\":[\"lib\"],\"src_path\":{ls}}},\"profile\":{{\"test\":false}},\"executable\":null}}\n",
                "{{\"reason\":\"compiler-artifact\",\"manifest_path\":{m},\"target\":{{\"name\":\"alpha_pkg\",\"kind\":[\"lib\"],\"src_path\":{ls}}},\"profile\":{{\"test\":true}},\"executable\":{e1}}}\n",
                "{{\"reason\":\"compiler-artifact\",\"manifest_path\":{m},\"target\":{{\"name\":\"it\",\"kind\":[\"test\"],\"src_path\":{is}}},\"profile\":{{\"test\":true}},\"executable\":{e2}}}\n",
                "{{\"reason\":\"build-finished\",\"success\":true}}\n"
            ),
            m = m_json,
            ls = lib_src,
            is = int_src,
            e1 = exe1,
            e2 = exe2
        );
        let bins = parse_artifacts(&jsonl);
        assert_eq!(bins.len(), 2, "{bins:?}");
        assert_eq!(bins[0].package, "alpha-pkg");
        assert!(bins[0].is_lib());
        assert!(bins[0].label.starts_with("unittests "));
        assert_eq!(bins[1].package, "alpha-pkg");
        assert_eq!(bins[1].kind, "test");
        assert!(!bins[1].is_lib());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thread_budgets_and_timings_roundtrip_on_one_to_thirty_two_cpus() {
        let specula_lib = TestBinary {
            package: "specula".into(),
            key: "specula::lib::specula".into(),
            label: "unittests src/lib.rs".into(),
            kind: "lib".into(),
            manifest_dir: PathBuf::from("."),
            executable: PathBuf::from("specula.exe"),
        };
        let formae_lib = TestBinary {
            package: "specula-formae".into(),
            key: "specula-formae::lib::specula_formae".into(),
            label: "unittests src/lib.rs".into(),
            kind: "lib".into(),
            manifest_dir: PathBuf::from("."),
            executable: PathBuf::from("formae.exe"),
        };
        assert!(specula_lib.is_gpu() && !formae_lib.is_gpu());
        let zones_bin = TestBinary {
            package: "specula".into(),
            key: "specula::test::superhuman_sight_zones".into(),
            label: "tests/superhuman_sight_zones.rs".into(),
            kind: "test".into(),
            manifest_dir: PathBuf::from("."),
            executable: PathBuf::from("zones.exe"),
        };
        let showcase_bin = TestBinary {
            package: "specula".into(),
            key: "specula::test::ancient_spearman_showcase".into(),
            label: "tests/ancient_spearman_showcase.rs".into(),
            kind: "test".into(),
            manifest_dir: PathBuf::from("."),
            executable: PathBuf::from("showcase.exe"),
        };
        assert!(!zones_bin.is_gpu() && showcase_bin.is_gpu());
        assert_eq!(pool_budget(4), 4);
        assert_eq!(pool_budget(8), 8);
        assert_eq!(pool_budget(32), 16);
        assert_eq!(threads_for(&specula_lib, 16, 100.0), 6);
        assert_eq!(threads_for(&specula_lib, 1, 100.0), 1);
        assert_eq!(threads_for(&formae_lib, 16, 100.0), 10);
        assert_eq!(threads_for(&formae_lib, 1, 100.0), 1);

        let dir = std::env::temp_dir().join(format!("examen-par-time-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("timings.json");
        let mut t = BTreeMap::new();
        t.insert("specula::lib::specula".to_owned(), 42.37);
        save_timings(&path, &t);
        let back = load_timings(&path);
        assert_eq!(back.get("specula::lib::specula"), Some(&42.37));
        let _ = std::fs::remove_dir_all(&dir);

        let mut env_default = Vec::new();
        apply_parallel_build_thread_cap(&mut env_default, false);
        assert_eq!(env_default, vec![("SPECULA_BUILD_THREADS".to_owned(), "2".to_owned())]);

        let mut env_parent = Vec::new();
        apply_parallel_build_thread_cap(&mut env_parent, true);
        assert!(env_parent.is_empty());

        let mut env_explicit = vec![("SPECULA_BUILD_THREADS".to_owned(), "4".to_owned())];
        apply_parallel_build_thread_cap(&mut env_explicit, false);
        assert_eq!(env_explicit, vec![("SPECULA_BUILD_THREADS".to_owned(), "4".to_owned())]);
    }
}
