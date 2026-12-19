//! `playtest_suite_check`: Sepulcra's 26-playtest headless suite run as a playtest swarm
//! (the M3 exit proof, ported from `scripts/playtest_suite.py` and `scripts/playtest_swarm.py`).
//!
//! Runs a lead engine with task board and resource leases (`port`, `scratch`), spawns parallel
//! worker threads each driving fresh headless `sepulcra` engines to record replays and verify
//! every replay by hash in a separate fresh engine, runs a tampered-seed negative control, and
//! writes the temporary `perf.toml` and dated results JSON under `cx.out` (never into tracked
//! `perf/playtests/`).
//!
//! Also exposes [`Swarm`], [`finish`], [`short_report`], and PID-file helpers reused by
//! `balance_playtests.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use specula_core::Json;

use super::mcp::{exe_path, server_up, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

pub(crate) const MAX_WORKERS: usize = 16;
const MAX_COPIED_CAPTURES: usize = 8;

/// Rounds a floating-point value to 2 decimal places.
pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

/// Converts Unix days since 1970-01-01 to `(year, month, day)` in the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Current UTC date/time components as `(YYYY, MM, DD, hh, mm, ss)`.
fn now_utc() -> (i64, u32, u32, u64, u64, u64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    (y, m, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

fn date_human() -> String {
    let (y, m, d, hh, mm, ss) = now_utc();
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
}

fn date_compact() -> String {
    let (y, m, d, hh, mm, ss) = now_utc();
    format!("{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}")
}

/// Polls `playtest_report` until the playtest started by `first` is no longer running.
pub(crate) fn finish(mcp: &mut Mcp, first: Json) -> Result<Json, String> {
    let mut r = first;
    while text(&r, "status") == Some("running") {
        let id = r
            .get("id")
            .cloned()
            .ok_or_else(|| "playtest_run returned status=running with no id".to_owned())?;
        r = mcp.json(
            "playtest_report",
            Json::obj([("id", id), ("wait_s", Json::Num(20.0))]),
        )?;
    }
    Ok(r)
}

/// What the swarm report keeps of an engine's playtest report.
pub(crate) fn short_report(report: &Json) -> Json {
    let mut pairs = Vec::new();
    for key in [
        "status",
        "ticks",
        "until_met_at",
        "failures_total",
        "failures",
        "wall_ms",
        "ticks_per_s",
        "steps",
        "reason",
    ] {
        if let Some(v) = report.get(key) {
            pairs.push((key.to_owned(), v.clone()));
        }
    }
    if let Some(end) = at(report, "hash.end") {
        pairs.push(("end_hash".to_owned(), end.clone()));
    }
    if let Some(replay) = report.get("replay") {
        let mut rpairs = Vec::new();
        for key in [
            "verified",
            "checked",
            "expected",
            "start_matches",
            "first_divergence",
        ] {
            if let Some(v) = replay.get(key) {
                rpairs.push((key.to_owned(), v.clone()));
            }
        }
        pairs.push(("replay".to_owned(), Json::Obj(rpairs)));
    }
    Json::Obj(pairs)
}

/// Returns `(normalized_exe, start_id)` for a running PID, or `None` if absent/inaccessible.
///
/// On Unix, reads `/proc/<pid>/exe` and start time from `/proc/<pid>/stat` (matching
/// `scripts/balance_playtests.py`). On Windows, queries `tasklist` by PID for the executable
/// filename (no unsafe calls; `specula-sys` does not currently export process start-time or
/// full-image-path queries).
pub(crate) fn process_identity(pid: u32) -> Option<(String, String)> {
    #[cfg(unix)]
    {
        let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
            .ok()?
            .to_string_lossy()
            .into_owned();
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after = stat.rsplit_once(')')?.1;
        let start = after.split_whitespace().nth(19)?.to_owned();
        Some((exe, start))
    }
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().next()?.trim();
        if !line.starts_with('"') {
            return None;
        }
        let name = line.strip_prefix('"')?.split('"').next()?;
        Some((name.to_ascii_lowercase(), "0".to_owned()))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        None
    }
}

/// Checks whether a live PID matches a recorded `(start, exe_path)` entry from `engines.pid`.
pub(crate) fn identity_matches(pid: u32, start: &str, exe: &str) -> bool {
    let Some((live_exe, live_start)) = process_identity(pid) else {
        return false;
    };
    #[cfg(unix)]
    {
        live_exe == exe && live_start == start
    }
    #[cfg(windows)]
    {
        let _ = start;
        let expected_name = Path::new(exe)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|| exe.to_ascii_lowercase());
        live_exe == expected_name && live_start == "0"
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (start, exe, live_exe, live_start);
        false
    }
}

/// Appends `<pid>\t<start>\t<exe>` to `file` (serialized by `pid_lock`).
pub(crate) fn record_pid(file: &Path, pid: u32, exe: &Path, pid_lock: &Mutex<()>) {
    let Ok(_guard) = pid_lock.lock() else {
        return;
    };
    let start = process_identity(pid)
        .map(|(_, s)| s)
        .unwrap_or_else(|| "0".to_owned());
    let exe_str = exe.to_string_lossy();
    let mut text = std::fs::read_to_string(file).unwrap_or_default();
    text.push_str(&format!("{pid}\t{start}\t{exe_str}\n"));
    let _ = std::fs::write(file, text);
}

/// Removes `pid` from `file` (serialized by `pid_lock`).
pub(crate) fn forget_pid(file: &Path, pid: u32, pid_lock: &Mutex<()>) {
    let Ok(_guard) = pid_lock.lock() else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    let prefix = format!("{pid}\t");
    let mut out = String::new();
    for line in text.lines() {
        if !line.starts_with(&prefix) {
            out.push_str(line);
            out.push('\n');
        }
    }
    let _ = std::fs::write(file, out);
}

/// Parses `(pid, start, exe)` entries from an `engines.pid` file.
pub(crate) fn listed_pids(file: &Path) -> Vec<(u32, String, String)> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (Some(p), Some(start), Some(exe), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if let Ok(pid) = p.parse::<u32>() {
            rows.push((pid, start.to_owned(), exe.to_owned()));
        }
    }
    rows
}

/// Tracks a running engine PID inside a [`Swarm`] and optional `engines.pid` file.
struct LiveGuard<'a> {
    swarm: &'a Swarm,
    pid: u32,
}

impl<'a> LiveGuard<'a> {
    fn new(swarm: &'a Swarm, pid: u32) -> LiveGuard<'a> {
        if let Ok(mut live) = swarm.live_pids.lock() {
            live.push(pid);
        }
        if let Some(ref file) = swarm.pid_file {
            record_pid(file, pid, &swarm.exe, &swarm.pid_lock);
        }
        LiveGuard { swarm, pid }
    }
}

impl Drop for LiveGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut live) = self.swarm.live_pids.lock() {
            if let Some(pos) = live.iter().position(|p| *p == self.pid) {
                live.remove(pos);
            }
        }
        if let Some(ref file) = self.swarm.pid_file {
            forget_pid(file, self.pid, &self.swarm.pid_lock);
        }
    }
}

/// Ensures leased resources on the lead engine are released when a worker exits.
struct LeaseGuard<'a> {
    lead: &'a mut Mcp,
    keep_scratch: bool,
}

impl Drop for LeaseGuard<'_> {
    fn drop(&mut self) {
        let flag = if self.keep_scratch { "keep" } else { "delete" };
        let _ = self.lead.json(
            "lease_release",
            Json::obj([("all", Json::Bool(true)), (flag, Json::Bool(true))]),
        );
    }
}

/// A parallel playtest swarm coordinating fresh headless engines through a lead's task board
/// and resource leases (ports + scratch folders).
pub(crate) struct Swarm {
    pub(crate) exe: PathBuf,
    pub(crate) out: PathBuf,
    pub(crate) workers: usize,
    pub(crate) lead_port: u64,
    pub(crate) use_lead: bool,
    pub(crate) engine_args: Vec<String>,
    pub(crate) game_args: Vec<String>,
    pub(crate) verify: bool,
    pub(crate) keep_scratch: bool,
    pub(crate) session_format: Option<String>,
    pub(crate) ports_per_worker: Option<usize>,
    pub(crate) task_tag: String,
    pub(crate) task_word: String,
    /// Optional `(subdir, {filename: content})` written into every playtest engine's cwd.
    pub(crate) extra_data: Option<(String, BTreeMap<String, String>)>,
    /// Optional `engines.pid` file recording live playtest engine PIDs.
    pub(crate) pid_file: Option<PathBuf>,
    pub(crate) quiet: bool,
    stopping: AtomicBool,
    live_pids: Mutex<Vec<u32>>,
    pid_lock: Mutex<()>,
    logs: Mutex<Vec<String>>,
}

impl Swarm {
    pub(crate) fn new(exe: PathBuf, out: PathBuf, workers: usize, lead_port: u64) -> Swarm {
        Swarm {
            exe,
            out,
            workers: workers.clamp(1, MAX_WORKERS),
            lead_port,
            use_lead: false,
            engine_args: Vec::new(),
            game_args: Vec::new(),
            verify: true,
            keep_scratch: false,
            session_format: None,
            ports_per_worker: None,
            task_tag: "playtest".to_owned(),
            task_word: "playtest".to_owned(),
            extra_data: None,
            pid_file: None,
            quiet: false,
            stopping: AtomicBool::new(false),
            live_pids: Mutex::new(Vec::new()),
            pid_lock: Mutex::new(()),
            logs: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn ports_needed(&self) -> usize {
        self.ports_per_worker
            .unwrap_or(if self.verify { 2 } else { 1 })
    }

    fn log(&self, line: impl Into<String>) {
        if self.quiet {
            return;
        }
        if let Ok(mut logs) = self.logs.lock() {
            logs.push(line.into());
        }
    }

    pub(crate) fn take_logs(&self) -> Vec<String> {
        self.logs
            .lock()
            .map(|mut l| std::mem::take(&mut *l))
            .unwrap_or_default()
    }

    pub(crate) fn stop_all(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let pids: Vec<u32> = self
            .live_pids
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        for pid in pids {
            let _ = specula_sys::interrupt::ask(pid);
        }
    }

    fn write_extra_data(&self, cwd: &Path) -> Result<(), String> {
        let Some((ref subdir, ref files)) = self.extra_data else {
            return Ok(());
        };
        let dir = cwd.join(subdir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for (name, content) in files {
            let p = dir.join(name);
            std::fs::write(&p, content).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        Ok(())
    }

    fn start_engine(
        &self,
        port: u64,
        cwd: &Path,
        label: &str,
        cache: &Path,
    ) -> Result<(ProcEngine, f64), String> {
        if self.stopping.load(Ordering::SeqCst) {
            return Err("the swarm is stopping: no new engines".to_owned());
        }
        std::fs::create_dir_all(cwd).map_err(|e| format!("{}: {e}", cwd.display()))?;
        self.write_extra_data(cwd)?;
        let captures = cwd.join("captures").to_string_lossy().into_owned();
        let cache_s = cache.to_string_lossy().into_owned();
        let mut args: Vec<String> = vec![
            "--headless".to_owned(),
            "--paused".to_owned(),
            "--captures".to_owned(),
            captures,
            "--cache".to_owned(),
            cache_s,
        ];
        args.extend(self.engine_args.iter().cloned());
        if !self.game_args.is_empty() {
            args.push("--".to_owned());
            args.extend(self.game_args.iter().cloned());
        }
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let log_path = cwd.join(format!("{label}.log"));
        let t0 = Instant::now();
        let eng = ProcEngine::start(&self.exe, port, &log_path, &arg_refs, cwd)?;
        let startup_s = t0.elapsed().as_secs_f64();
        Ok((eng, startup_s))
    }

    fn connect_playtester(&self, port: u64, worker: usize) -> Result<Mcp, String> {
        let name = format!("playtester-{worker}");
        let mut mcp = Mcp::connect(&url_for(port), &name, false, Some("all"))?;
        if let Some(ref fmt) = self.session_format {
            mcp.json(
                "agent_hello",
                Json::obj([
                    ("name", Json::from(name.as_str())),
                    ("role", Json::from("playtester")),
                    ("response_format", Json::from(fmt.as_str())),
                ]),
            )?;
        }
        Ok(mcp)
    }

    fn copy_captures(&self, name: &str, report: &Json) -> Vec<String> {
        let mut copied = Vec::new();
        let Some(caps) = report.get("captures").and_then(Json::as_array) else {
            return copied;
        };
        let dest = self.out.join("captures").join(name);
        for c in caps.iter().take(MAX_COPIED_CAPTURES) {
            let png_str = c.get("png").and_then(Json::as_str).unwrap_or("");
            if png_str.is_empty() {
                continue;
            }
            let png = Path::new(png_str);
            if !png.is_file() {
                continue;
            }
            let label = c
                .get("label")
                .and_then(Json::as_str)
                .unwrap_or("capture")
                .replace('@', "_");
            if std::fs::create_dir_all(&dest).is_err() {
                break;
            }
            let png_dst = dest.join(format!("{label}.png"));
            if std::fs::copy(png, &png_dst).is_ok() {
                let packet = png.with_extension("json");
                if packet.is_file() {
                    let _ = std::fs::copy(&packet, dest.join(format!("{label}.json")));
                }
                let rel = png_dst
                    .strip_prefix(&self.out)
                    .unwrap_or(&png_dst)
                    .to_string_lossy()
                    .into_owned();
                copied.push(rel);
            }
        }
        copied
    }

    fn run_one(
        &self,
        worker: usize,
        name: &str,
        spec: &Json,
        ports: &[u64],
        scratch: &Path,
    ) -> Result<Json, String> {
        let job = scratch.join(name);
        let cache = scratch.join("pipeline-cache");
        let rec_dir = job.join("record");
        let t0 = Instant::now();

        let (rec_report, startup_s) = {
            let (mut eng, startup_s) = self.start_engine(ports[0], &rec_dir, "engine", &cache)?;
            let _guard = LiveGuard::new(self, eng.pid());
            if self.stopping.load(Ordering::SeqCst) {
                return Err("the swarm is stopping".to_owned());
            }
            let mut mcp = self.connect_playtester(ports[0], worker)?;
            let first = mcp.json(
                "playtest_run",
                Json::obj([
                    ("spec", spec.clone()),
                    ("record", Json::from("replay.json")),
                    ("overwrite", Json::Bool(true)),
                ]),
            )?;
            let r = finish(&mut mcp, first)?;
            mcp.close();
            let _ = eng.stop();
            (r, startup_s)
        };

        let mut pairs = vec![
            ("name".to_owned(), Json::from(name)),
            ("worker".to_owned(), Json::Num(worker as f64)),
            ("startup_s".to_owned(), Json::Num(round2(startup_s))),
            ("run".to_owned(), short_report(&rec_report)),
        ];

        let replay_src = rec_dir.join("playtests").join("replay.json");
        if replay_src.is_file() {
            let replays = self.out.join("replays");
            std::fs::create_dir_all(&replays).map_err(|e| format!("{}: {e}", replays.display()))?;
            let dst = replays.join(format!("{name}.json"));
            std::fs::copy(&replay_src, &dst)
                .map_err(|e| format!("{} -> {}: {e}", replay_src.display(), dst.display()))?;
        }

        let copied = self.copy_captures(name, &rec_report);
        if !copied.is_empty() {
            pairs.push((
                "captures".to_owned(),
                Json::arr(copied.into_iter().map(Json::Str)),
            ));
        }

        if self.stopping.load(Ordering::SeqCst) {
            return Err("the swarm is stopping: the replay was not checked".to_owned());
        }

        let mut verify_short = None;
        if self.verify && replay_src.is_file() {
            let ver_dir = job.join("verify");
            std::fs::create_dir_all(&ver_dir).map_err(|e| format!("{}: {e}", ver_dir.display()))?;
            let ver_replay = ver_dir.join("replay.json");
            std::fs::copy(&replay_src, &ver_replay)
                .map_err(|e| format!("{} -> {}: {e}", replay_src.display(), ver_replay.display()))?;
            let vport = *ports.last().unwrap_or(&ports[0]);
            let (mut eng, vstart) = self.start_engine(vport, &ver_dir, "engine", &cache)?;
            let _guard = LiveGuard::new(self, eng.pid());
            if self.stopping.load(Ordering::SeqCst) {
                return Err("the swarm is stopping".to_owned());
            }
            let mut mcp = self.connect_playtester(vport, worker)?;
            let first = mcp.json(
                "playtest_run",
                Json::obj([("replay", Json::from("replay.json"))]),
            )?;
            let v = finish(&mut mcp, first)?;
            mcp.close();
            let _ = eng.stop();
            let vs = short_report(&v);
            pairs.push(("verify_startup_s".to_owned(), Json::Num(round2(vstart))));
            pairs.push(("verify".to_owned(), vs.clone()));
            verify_short = Some(vs);
        }

        let wall_s = round2(t0.elapsed().as_secs_f64());
        let ok_run = text(&rec_report, "status") == Some("passed");
        let ok_ver = !self.verify
            || verify_short.as_ref().is_some_and(|v| {
                at(v, "replay.verified").and_then(Json::as_bool) == Some(true)
                    && text(v, "status") == text(&rec_report, "status")
            });
        pairs.push(("wall_s".to_owned(), Json::Num(wall_s)));
        pairs.push(("passed".to_owned(), Json::Bool(ok_run && ok_ver)));
        Ok(Json::Obj(pairs))
    }

    fn summary_line(res: &Json) -> String {
        let status = text(res, "run.status").unwrap_or("error");
        let verified = at(res, "verify.replay.verified").and_then(Json::as_bool) == Some(true);
        let wall_s = at(res, "wall_s").and_then(Json::as_f64).unwrap_or(0.0);
        format!(
            "{status}; replay {}; {wall_s} s",
            if verified { "verified" } else { "NOT verified" }
        )
    }

    fn work(
        &self,
        k: usize,
        lead_url: &str,
        spec_map: &BTreeMap<String, Json>,
        results: &Mutex<BTreeMap<String, Json>>,
    ) -> Result<(), String> {
        let name = format!("playtester-{k}");
        let mut lead = Mcp::connect(lead_url, &name, false, Some("all"))?;
        lead.json(
            "agent_hello",
            Json::obj([
                ("name", Json::from(name.as_str())),
                ("role", Json::from("playtester")),
            ]),
        )?;
        let _lease_guard = LeaseGuard {
            lead: &mut lead,
            keep_scratch: self.keep_scratch,
        };
        let ports_ans = _lease_guard.lead.json(
            "lease_take",
            Json::obj([
                ("kind", Json::from("port")),
                ("count", Json::Num(self.ports_needed() as f64)),
                ("note", Json::from("playtest engines")),
                ("lease_s", Json::Num(3600.0)),
            ]),
        )?;
        let scratch_ans = _lease_guard.lead.json(
            "lease_take",
            Json::obj([
                ("kind", Json::from("scratch")),
                ("note", Json::from("playtest working folders")),
                ("lease_s", Json::Num(3600.0)),
            ]),
        )?;
        let port_list: Vec<u64> = ports_ans
            .get("ports")
            .and_then(Json::as_array)
            .ok_or_else(|| format!("lease_take port answer missing ports: {ports_ans}"))?
            .iter()
            .filter_map(Json::as_u64)
            .collect();
        if port_list.is_empty() {
            return Err("lease_take returned empty port list".to_owned());
        }
        let folder = PathBuf::from(
            text(&scratch_ans, "dir")
                .ok_or_else(|| format!("lease_take scratch answer missing dir: {scratch_ans}"))?,
        );
        self.log(format!(
            "  {name}: ports {port_list:?}, scratch {}",
            folder.display()
        ));

        while !self.stopping.load(Ordering::SeqCst) {
            let ready_ans = _lease_guard.lead.json(
                "task_list",
                Json::obj([
                    ("ready_for_me", Json::Bool(true)),
                    ("tag", Json::from(self.task_tag.as_str())),
                    ("limit", Json::Num(20.0)),
                ]),
            )?;
            let ready: Vec<Json> = ready_ans
                .get("tasks")
                .and_then(Json::as_array)
                .map(<[Json]>::to_vec)
                .unwrap_or_default();
            if ready.is_empty() {
                break;
            }
            let mut took = None;
            for t in ready {
                let id = t.get("id").cloned().unwrap_or(Json::Null);
                match _lease_guard
                    .lead
                    .json("task_take", Json::obj([("id", id)]))
                {
                    Ok(_) => {
                        took = Some(t);
                        break;
                    }
                    Err(e) if e.contains("task_taken") || e.contains("task_finished") => continue,
                    Err(e) => return Err(e),
                }
            }
            let Some(task) = took else {
                continue;
            };
            let title = task.get("title").and_then(Json::as_str).unwrap_or("");
            let pt_name = title
                .split_once(' ')
                .map(|(_, rest)| rest)
                .unwrap_or(title)
                .to_owned();
            let spec = spec_map
                .get(&pt_name)
                .ok_or_else(|| format!("unknown task spec '{pt_name}'"))?;
            let res = match self.run_one(k, &pt_name, spec, &port_list, &folder) {
                Ok(r) => r,
                Err(e) => {
                    let msg: String = e.chars().take(500).collect();
                    Json::obj([
                        ("name", Json::from(pt_name.as_str())),
                        ("worker", Json::Num(k as f64)),
                        ("passed", Json::Bool(false)),
                        ("error", Json::from(msg)),
                    ])
                }
            };
            let summary = Self::summary_line(&res);
            let passed = res.get("passed").and_then(Json::as_bool) == Some(true);
            if let Ok(mut map) = results.lock() {
                map.insert(pt_name.clone(), res);
            }
            let task_id = task.get("id").cloned().unwrap_or(Json::Null);
            let short_summary: String = summary.chars().take(200).collect();
            _lease_guard.lead.json(
                "task_done",
                Json::obj([("id", task_id), ("summary", Json::from(short_summary))]),
            )?;
            self.log(format!(
                "  {name}: {pt_name}: {} ({summary})",
                if passed { "PASS" } else { "FAIL" }
            ));
        }
        Ok(())
    }

    /// Runs all `(name, spec)` playtests across `self.workers` threads, writes `<out>/report.json`,
    /// and returns the report JSON.
    pub(crate) fn run(&self, specs: &[(String, Json)]) -> Result<Json, String> {
        std::fs::create_dir_all(&self.out).map_err(|e| format!("{}: {e}", self.out.display()))?;
        let started = Instant::now();
        let mut lead_engine: Option<ProcEngine> = None;
        if !self.use_lead {
            let lead_dir = self.out.join("lead");
            std::fs::create_dir_all(&lead_dir)
                .map_err(|e| format!("{}: {e}", lead_dir.display()))?;
            let captures = lead_dir.join("captures").to_string_lossy().into_owned();
            let mut args: Vec<String> = vec![
                "--headless".to_owned(),
                "--paused".to_owned(),
                "--lead".to_owned(),
                "playtest-lead".to_owned(),
                "--captures".to_owned(),
                captures,
            ];
            args.extend(self.engine_args.iter().cloned());
            if !self.game_args.is_empty() {
                args.push("--".to_owned());
                args.extend(self.game_args.iter().cloned());
            }
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let log_path = lead_dir.join("lead.log");
            let eng = ProcEngine::start(&self.exe, self.lead_port, &log_path, &arg_refs, &lead_dir)?;
            lead_engine = Some(eng);
        } else if !server_up(self.lead_port) {
            return Err(format!(
                "--use-lead: nothing listens on port {}",
                self.lead_port
            ));
        }

        let lead_url = url_for(self.lead_port);
        let spec_map: BTreeMap<String, Json> = specs.iter().cloned().collect();
        let results: Mutex<BTreeMap<String, Json>> = Mutex::new(BTreeMap::new());
        let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());

        let outcome: Result<(usize, usize), String> = (|| {
            let mut lead = Mcp::connect(&lead_url, "playtest-lead", true, Some("all"))?;
            lead.json(
                "agent_hello",
                Json::obj([
                    ("name", Json::from("playtest-lead")),
                    ("role", Json::from("lead")),
                ]),
            )?;
            let mut task_count = 0usize;
            for (name, spec) in specs {
                let raw_detail = spec
                    .get("description")
                    .or_else(|| spec.get("summary"))
                    .and_then(Json::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("run {} {name}", self.task_word));
                let detail: String = raw_detail.chars().take(4000).collect();
                lead.json(
                    "task_post",
                    Json::obj([
                        ("title", Json::from(format!("{} {name}", self.task_word))),
                        ("tags", Json::arr([Json::from(self.task_tag.as_str())])),
                        ("detail", Json::from(detail)),
                    ]),
                )?;
                task_count += 1;
            }
            self.log(format!(
                "posted {task_count} {} tasks; {} workers",
                self.task_word, self.workers
            ));

            thread::scope(|scope| {
                for k in 1..=self.workers {
                    let lead_url_ref = lead_url.as_str();
                    let spec_map_ref = &spec_map;
                    let results_ref = &results;
                    let errors_ref = &errors;
                    scope.spawn(move || {
                        if let Err(e) = self.work(k, lead_url_ref, spec_map_ref, results_ref) {
                            let msg: String = e.chars().take(400).collect();
                            if let Ok(mut errs) = errors_ref.lock() {
                                errs.push(format!("playtester-{k}: {msg}"));
                            }
                        }
                    });
                }
            });

            let board = lead.json(
                "task_list",
                Json::obj([
                    ("tag", Json::from(self.task_tag.as_str())),
                    ("limit", Json::Num(200.0)),
                ]),
            )?;
            let done = board
                .get("tasks")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|t| text(t, "status") == Some("done"))
                        .count()
                })
                .unwrap_or(0);
            lead.close();
            let errs = errors.lock().map(|e| e.clone()).unwrap_or_default();
            if !errs.is_empty() {
                return Err(format!(
                    "{} of {} workers failed: {}",
                    errs.len(),
                    self.workers,
                    errs.join("; ")
                ));
            }
            Ok((done, task_count))
        })();

        self.stop_all();
        if let Some(mut eng) = lead_engine {
            let _ = eng.stop();
        }
        let (done, total_tasks) = outcome?;

        let wall = round2(started.elapsed().as_secs_f64());
        let map = results
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        let ordered: Vec<Json> = specs
            .iter()
            .map(|(n, _)| {
                map.get(n).cloned().unwrap_or_else(|| {
                    Json::obj([
                        ("name", Json::from(n.as_str())),
                        ("passed", Json::Bool(false)),
                        ("error", Json::from("not run")),
                    ])
                })
            })
            .collect();
        let passed = ordered
            .iter()
            .filter(|r| r.get("passed").and_then(Json::as_bool) == Some(true))
            .count();
        let failed: Vec<Json> = ordered
            .iter()
            .filter(|r| r.get("passed").and_then(Json::as_bool) != Some(true))
            .filter_map(|r| r.get("name").cloned())
            .collect();
        let verified = ordered
            .iter()
            .filter(|r| at(r, "verify.replay.verified").and_then(Json::as_bool) == Some(true))
            .count();
        let sum_wall = round2(
            ordered
                .iter()
                .filter_map(|r| at(r, "wall_s").and_then(Json::as_f64))
                .sum(),
        );
        let report = Json::obj([
            ("workers", Json::Num(self.workers as f64)),
            ("playtests", Json::Num(ordered.len() as f64)),
            ("passed", Json::Num(passed as f64)),
            ("failed", Json::Arr(failed)),
            ("verified", Json::Num(verified as f64)),
            ("wall_s", Json::Num(wall)),
            ("sum_of_playtest_wall_s", Json::Num(sum_wall)),
            (
                "board",
                Json::obj([
                    ("tasks_done", Json::Num(done as f64)),
                    ("tasks", Json::Num(total_tasks as f64)),
                ]),
            ),
            ("results", Json::Arr(ordered)),
        ]);
        let report_path = self.out.join("report.json");
        std::fs::write(&report_path, report.to_pretty())
            .map_err(|e| format!("{}: {e}", report_path.display()))?;
        Ok(report)
    }
}

// ── 26 Sepulcra & engine playtest specs ──────────────────────────────────────

fn until_over() -> Json {
    Json::obj([
        ("call", Json::from("play_state")),
        (
            "expect",
            Json::obj([("outcome", Json::obj([("ne", Json::from("running"))]))]),
        ),
        ("every", Json::Num(30.0)),
    ])
}

fn step_new(seed: u64, layout: Option<&str>, at_tick: u64) -> Json {
    let seed_s = seed.to_string();
    let mut args = vec![("seed", Json::from(seed_s.as_str()))];
    if let Some(l) = layout {
        args.push(("layout", Json::from(l)));
    }
    Json::obj([
        ("at", Json::Num(at_tick as f64)),
        ("call", Json::from("play_new")),
        ("args", Json::Obj(args.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())),
        (
            "expect",
            Json::obj([
                ("seed", Json::from(seed_s.as_str())),
                ("outcome", Json::from("running")),
            ]),
        ),
    ])
}

fn autoplay(name: &str, seed: u64, layout: &str, end_expect: Json, description: &str) -> (String, Json) {
    (
        name.to_owned(),
        Json::obj([
            ("name", Json::from(name)),
            ("game", Json::from("sepulcra")),
            ("description", Json::from(description)),
            ("steps", Json::arr([step_new(seed, Some(layout), 0)])),
            ("until", until_over()),
            ("ticks", Json::Num(40_000.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    ("expect", end_expect),
                ])]),
            ),
        ]),
    )
}

fn step_cmd(
    at_tick: u64,
    action: &str,
    cell: Option<&str>,
    stone: Option<&str>,
    dry_run: bool,
    extra: Vec<(&str, Json)>,
) -> Json {
    let mut args = vec![("action".to_owned(), Json::from(action))];
    if let Some(c) = cell {
        args.push(("cell".to_owned(), Json::from(c)));
    }
    if let Some(s) = stone {
        args.push(("stone".to_owned(), Json::from(s)));
    }
    if dry_run {
        args.push(("dry_run".to_owned(), Json::Bool(true)));
    }
    let mut pairs = vec![
        ("at".to_owned(), Json::Num(at_tick as f64)),
        ("call".to_owned(), Json::from("play_command")),
        ("args".to_owned(), Json::Obj(args)),
    ];
    for (k, v) in extra {
        pairs.push((k.to_owned(), v));
    }
    Json::Obj(pairs)
}

fn won_expect() -> Json {
    Json::obj([
        ("outcome", Json::from("won")),
        ("wave", Json::Num(10.0)),
        ("tombstones", Json::obj([("gte", Json::Num(1.0))])),
    ])
}

/// Builds all 26 playtest specs matching `scripts/playtest_suite.py`.
pub(crate) fn suite() -> Vec<(String, Json)> {
    let mut specs = Vec::with_capacity(26);
    for s in [1u64, 2, 3, 7, 11, 42] {
        specs.push(autoplay(
            &format!("centre_s{s}"),
            s,
            "centre",
            won_expect(),
            "The baseline build order survives all ten waves.",
        ));
    }
    for s in [1u64, 5, 9] {
        specs.push(autoplay(
            &format!("no_air_s{s}"),
            s,
            "no_air",
            Json::obj([
                ("outcome", Json::from("lost")),
                ("wave", Json::Num(6.0)),
                ("tombstones", Json::Num(0.0)),
            ]),
            "Without sky obelisks the wraiths' dive at wave 6 ends the run.",
        ));
    }
    for s in [2u64, 6, 10] {
        specs.push(autoplay(
            &format!("full_block_s{s}"),
            s,
            "full_block",
            Json::obj([
                ("outcome", Json::from("lost")),
                (
                    "wave",
                    Json::obj([("in", Json::arr([Json::Num(4.0), Json::Num(5.0)]))]),
                ),
            ]),
            "Walls on every gate with almost no stones: the breakers get through by wave 4-5.",
        ));
    }
    for s in [4u64, 8] {
        specs.push(autoplay(
            &format!("none_s{s}"),
            s,
            "none",
            Json::obj([
                ("outcome", Json::from("lost")),
                ("wave", Json::Num(2.0)),
            ]),
            "No defence: the graveyard falls in wave 2.",
        ));
    }

    // rejections_s7
    let spend_cmds: Vec<Json> = [
        "top:12,8",
        "top:7,8",
        "top:7,12",
        "top:10,12",
        "top:12,12",
        "top:12,11",
    ]
    .into_iter()
    .map(|c| {
        Json::obj([
            ("action", Json::from("place")),
            ("stone", Json::from("sky_obelisk")),
            ("cell", Json::from(c)),
        ])
    })
    .collect();
    specs.push((
        "rejections_s7".to_owned(),
        Json::obj([
            ("name", Json::from("rejections_s7")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("Moves the rules refuse come back with their codes; accepted ones change the state."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(7, None, 0),
                    step_cmd(
                        1,
                        "place",
                        Some("top:8,12"),
                        Some("warding"),
                        false,
                        vec![(
                            "expect",
                            Json::obj([
                                ("accepted", Json::Bool(true)),
                                ("dust", Json::obj([("gte", Json::Num(0.0))])),
                            ]),
                        )],
                    ),
                    step_cmd(
                        2,
                        "place",
                        Some("top:8,12"),
                        Some("warding"),
                        false,
                        vec![("expect_error", Json::from("occupied"))],
                    ),
                    step_cmd(
                        3,
                        "place",
                        Some("top:10,7"),
                        Some("warding"),
                        false,
                        vec![("expect_error", Json::from("not_buildable"))],
                    ),
                    step_cmd(
                        4,
                        "wall",
                        Some("top:12,8"),
                        None,
                        false,
                        vec![("expect_error", Json::from("not_wallable"))],
                    ),
                    step_cmd(
                        5,
                        "place",
                        Some("top:99,99"),
                        Some("warding"),
                        false,
                        vec![("expect_error", Json::from("unknown_cell"))],
                    ),
                    step_cmd(
                        6,
                        "sell",
                        Some("top:12,8"),
                        None,
                        false,
                        vec![("expect_error", Json::Bool(true))],
                    ),
                    Json::obj([
                        ("at", Json::Num(7.0)),
                        ("call", Json::from("play_command")),
                        ("args", Json::obj([("commands", Json::Arr(spend_cmds))])),
                        (
                            "expect",
                            Json::obj([
                                ("rejected", Json::obj([("gte", Json::Num(1.0))])),
                                ("results.#", Json::Num(6.0)),
                            ]),
                        ),
                        ("label", Json::from("spend_it_all")),
                    ]),
                    Json::obj([
                        ("at", Json::Num(8.0)),
                        ("call", Json::from("play_state")),
                        (
                            "expect",
                            Json::obj([
                                ("stones", Json::obj([("gte", Json::Num(2.0))])),
                                ("commands_recorded", Json::obj([("gte", Json::Num(2.0))])),
                            ]),
                        ),
                    ]),
                ]),
            ),
            ("ticks", Json::Num(600.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    ("expect", Json::obj([("outcome", Json::from("running"))])),
                ])]),
            ),
        ]),
    ));

    // dry_run_s4
    specs.push((
        "dry_run_s4".to_owned(),
        Json::obj([
            ("name", Json::from("dry_run_s4")),
            ("game", Json::from("sepulcra")),
            ("description", Json::from("A dry run judges a move without making it.")),
            (
                "steps",
                Json::arr([
                    step_new(4, None, 0),
                    step_cmd(
                        1,
                        "place",
                        Some("top:8,12"),
                        Some("warding"),
                        true,
                        vec![(
                            "expect",
                            Json::obj([
                                ("accepted", Json::Bool(true)),
                                ("dry_run", Json::Bool(true)),
                            ]),
                        )],
                    ),
                    Json::obj([
                        ("at", Json::Num(2.0)),
                        ("call", Json::from("play_state")),
                        (
                            "expect",
                            Json::obj([
                                ("stones", Json::Num(0.0)),
                                ("commands_recorded", Json::Num(0.0)),
                            ]),
                        ),
                    ]),
                    step_cmd(
                        3,
                        "place",
                        Some("top:8,12"),
                        Some("warding"),
                        false,
                        vec![("expect", Json::obj([("accepted", Json::Bool(true))]))],
                    ),
                    Json::obj([
                        ("at", Json::Num(4.0)),
                        ("call", Json::from("play_state")),
                        (
                            "expect",
                            Json::obj([
                                ("stones", Json::Num(1.0)),
                                ("commands_recorded", Json::Num(1.0)),
                            ]),
                        ),
                    ]),
                ]),
            ),
            ("ticks", Json::Num(30.0)),
        ]),
    ));

    // pause_holds_s5
    specs.push((
        "pause_holds_s5".to_owned(),
        Json::obj([
            ("name", Json::from("pause_holds_s5")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("The game's own pause stops the simulation while the engine keeps ticking; resuming finishes the run."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(5, Some("centre"), 0),
                    Json::obj([
                        ("at", Json::Num(300.0)),
                        ("call", Json::from("play_control")),
                        ("args", Json::obj([("paused", Json::Bool(true))])),
                        ("expect", Json::obj([("paused", Json::Bool(true))])),
                    ]),
                    Json::obj([
                        ("at", Json::Num(301.0)),
                        ("call", Json::from("play_state")),
                        (
                            "expect",
                            Json::obj([(
                                "tick",
                                Json::obj([("gte", Json::Num(299.0)), ("lte", Json::Num(301.0))]),
                            )]),
                        ),
                    ]),
                    Json::obj([
                        ("at", Json::Num(900.0)),
                        ("call", Json::from("play_state")),
                        (
                            "expect",
                            Json::obj([
                                (
                                    "tick",
                                    Json::obj([
                                        ("gte", Json::Num(299.0)),
                                        ("lte", Json::Num(301.0)),
                                    ]),
                                ),
                                ("paused", Json::Bool(true)),
                            ]),
                        ),
                    ]),
                    Json::obj([
                        ("at", Json::Num(901.0)),
                        ("call", Json::from("play_control")),
                        ("args", Json::obj([("paused", Json::Bool(false))])),
                        ("expect", Json::obj([("paused", Json::Bool(false))])),
                    ]),
                ]),
            ),
            ("until", until_over()),
            ("ticks", Json::Num(40_000.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    ("expect", won_expect()),
                ])]),
            ),
        ]),
    ));

    // speed4_s2
    let mut speed4_end = won_expect();
    speed4_end.set("speed", Json::Num(4.0));
    speed4_end.set("tick", Json::obj([("gte", Json::Num(18_000.0))]));
    specs.push((
        "speed4_s2".to_owned(),
        Json::obj([
            ("name", Json::from("speed4_s2")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("Speed 4 runs four simulation steps per tick: the run is won in about a quarter of the ticks."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(2, Some("centre"), 0),
                    Json::obj([
                        ("at", Json::Num(1.0)),
                        ("call", Json::from("play_control")),
                        ("args", Json::obj([("speed", Json::Num(4.0))])),
                        ("expect", Json::obj([("speed", Json::Num(4.0))])),
                    ]),
                ]),
            ),
            ("until", until_over()),
            ("ticks", Json::Num(9_000.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    ("expect", speed4_end),
                ])]),
            ),
        ]),
    ));

    // early_calls_s3
    specs.push((
        "early_calls_s3".to_owned(),
        Json::obj([
            ("name", Json::from("early_calls_s3")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("Calling waves early (for the dust bonus) brings them on at once."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(3, Some("centre"), 0),
                    step_cmd(
                        30,
                        "call_wave",
                        None,
                        None,
                        false,
                        vec![("expect", Json::obj([("accepted", Json::Bool(true))]))],
                    ),
                    Json::obj([
                        ("at", Json::Num(31.0)),
                        ("call", Json::from("play_state")),
                        (
                            "expect",
                            Json::obj([("wave", Json::obj([("gte", Json::Num(1.0))]))]),
                        ),
                    ]),
                ]),
            ),
            ("until", until_over()),
            ("ticks", Json::Num(40_000.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    (
                        "expect",
                        Json::obj([
                            (
                                "outcome",
                                Json::obj([(
                                    "in",
                                    Json::arr([Json::from("won"), Json::from("lost")]),
                                )]),
                            ),
                            ("wave", Json::obj([("gte", Json::Num(2.0))])),
                        ]),
                    ),
                ])]),
            ),
        ]),
    ));

    // sell_off_s5
    specs.push((
        "sell_off_s5".to_owned(),
        Json::obj([
            ("name", Json::from("sell_off_s5")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("Selling the two forward wardings mid-game refunds dust and the run goes on to its end."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(5, Some("centre"), 0),
                    Json::obj([
                        ("at", Json::Num(9_000.0)),
                        ("call", Json::from("play_command")),
                        (
                            "args",
                            Json::obj([(
                                "commands",
                                Json::arr([
                                    Json::obj([
                                        ("action", Json::from("sell")),
                                        ("cell", Json::from("top:8,12")),
                                    ]),
                                    Json::obj([
                                        ("action", Json::from("sell")),
                                        ("cell", Json::from("top:12,8")),
                                    ]),
                                ]),
                            )]),
                        ),
                        ("expect", Json::obj([("accepted", Json::Num(2.0))])),
                    ]),
                ]),
            ),
            ("until", until_over()),
            ("ticks", Json::Num(40_000.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    (
                        "expect",
                        Json::obj([(
                            "outcome",
                            Json::obj([(
                                "in",
                                Json::arr([Json::from("won"), Json::from("lost")]),
                            )]),
                        )]),
                    ),
                ])]),
            ),
        ]),
    ));

    // walls_only_s6
    let mut wall_steps = vec![step_new(6, None, 0)];
    for c in ["top:10,7", "top:12,10", "top:9,12", "top:7,9"] {
        wall_steps.push(step_cmd(
            1,
            "wall",
            Some(c),
            None,
            false,
            vec![("expect", Json::obj([("accepted", Json::Bool(true))]))],
        ));
    }
    specs.push((
        "walls_only_s6".to_owned(),
        Json::obj([
            ("name", Json::from("walls_only_s6")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("Walls on every gate and no stones: walls alone only delay the loss."),
            ),
            ("steps", Json::Arr(wall_steps)),
            ("until", until_over()),
            ("ticks", Json::Num(40_000.0)),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("play_state")),
                    (
                        "expect",
                        Json::obj([
                            ("outcome", Json::from("lost")),
                            ("walls", Json::obj([("lte", Json::Num(4.0))])),
                        ]),
                    ),
                ])]),
            ),
        ]),
    ));

    // hud_buttons_s7
    specs.push((
        "hud_buttons_s7".to_owned(),
        Json::obj([
            ("name", Json::from("hud_buttons_s7")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("The HUD's buttons, pressed as data, do what a click does."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(7, None, 0),
                    Json::obj([
                        ("at", Json::Num(1.0)),
                        ("call", Json::from("play_ui")),
                        (
                            "args",
                            Json::obj([
                                ("press", Json::from("build_wall")),
                                ("limit", Json::Num(5.0)),
                            ]),
                        ),
                        ("expect", Json::obj([("pressed", Json::from("build_wall"))])),
                    ]),
                    Json::obj([
                        ("at", Json::Num(2.0)),
                        ("call", Json::from("play_state")),
                        (
                            "args",
                            Json::obj([("response_format", Json::from("detailed"))]),
                        ),
                        (
                            "expect",
                            Json::obj([("presentation.hud.selected", Json::from("wall"))]),
                        ),
                    ]),
                    Json::obj([
                        ("at", Json::Num(3.0)),
                        ("call", Json::from("play_ui")),
                        (
                            "args",
                            Json::obj([
                                ("press", Json::from("call_wave")),
                                ("limit", Json::Num(5.0)),
                            ]),
                        ),
                        ("expect", Json::obj([("pressed", Json::from("call_wave"))])),
                    ]),
                    Json::obj([
                        ("at", Json::Num(4.0)),
                        ("call", Json::from("play_state")),
                        ("expect", Json::obj([("wave", Json::Num(1.0))])),
                    ]),
                ]),
            ),
            ("ticks", Json::Num(10.0)),
        ]),
    ));

    // captures_s7
    let view = Json::obj([
        ("width", Json::Num(640.0)),
        ("height", Json::Num(360.0)),
        (
            "eye",
            Json::arr([Json::Num(38.0), Json::Num(27.0), Json::Num(52.0)]),
        ),
        (
            "target",
            Json::arr([Json::Num(0.0), Json::Num(-9.0), Json::Num(1.0)]),
        ),
        ("max_subjects", Json::Num(4.0)),
    ]);
    let shot = Json::obj([
        (
            "subjects_on_screen",
            Json::obj([("gte", Json::Num(1.0))]),
        ),
        ("image.width", Json::Num(640.0)),
    ]);
    specs.push((
        "captures_s7".to_owned(),
        Json::obj([
            ("name", Json::from("captures_s7")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("Captures at the build phase, mid-game and the end of a won run."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(7, Some("centre"), 0),
                    Json::obj([
                        ("at", Json::Num(60.0)),
                        ("call", Json::from("sight_frame")),
                        ("args", view.clone()),
                        ("expect", shot.clone()),
                        ("label", Json::from("build")),
                    ]),
                    Json::obj([
                        ("at", Json::Num(9_000.0)),
                        ("call", Json::from("sight_frame")),
                        ("args", view.clone()),
                        ("expect", shot.clone()),
                        ("label", Json::from("mid")),
                    ]),
                ]),
            ),
            ("until", until_over()),
            ("ticks", Json::Num(40_000.0)),
            (
                "end",
                Json::arr([
                    Json::obj([
                        ("call", Json::from("sight_frame")),
                        ("args", view),
                        ("expect", shot),
                        ("label", Json::from("end")),
                    ]),
                    Json::obj([
                        ("call", Json::from("play_state")),
                        ("expect", won_expect()),
                    ]),
                ]),
            ),
        ]),
    ));

    // recording_s11
    specs.push((
        "recording_s11".to_owned(),
        Json::obj([
            ("name", Json::from("recording_s11")),
            ("game", Json::from("sepulcra")),
            (
                "description",
                Json::from("The game's own recording of the run so far replays and verifies inside the playtest."),
            ),
            (
                "steps",
                Json::arr([
                    step_new(11, Some("centre"), 0),
                    Json::obj([
                        ("at", Json::Num(6_000.0)),
                        ("call", Json::from("play_record")),
                        (
                            "args",
                            Json::obj([("path", Json::from("recordings/rec_s11.json"))]),
                        ),
                        (
                            "expect",
                            Json::obj([("commands", Json::obj([("gte", Json::Num(1.0))]))]),
                        ),
                    ]),
                    Json::obj([
                        ("at", Json::Num(6_001.0)),
                        ("call", Json::from("play_replay")),
                        (
                            "args",
                            Json::obj([("path", Json::from("recordings/rec_s11.json"))]),
                        ),
                        ("expect", Json::obj([("status", Json::from("verified"))])),
                    ]),
                ]),
            ),
            ("ticks", Json::Num(6_010.0)),
        ]),
    ));

    // physics_crate_settles (engine-only)
    specs.push((
        "physics_crate_settles".to_owned(),
        Json::obj([
            ("name", Json::from("physics_crate_settles")),
            (
                "description",
                Json::from("A crate dropped on a floor comes to rest on it (physics checks inside a playtest)."),
            ),
            (
                "steps",
                Json::arr([
                    Json::obj([
                        ("at", Json::Num(0.0)),
                        ("call", Json::from("world_spawn")),
                        (
                            "args",
                            Json::obj([
                                ("shape", Json::from("cube")),
                                ("name", Json::from("pt_floor")),
                                (
                                    "position",
                                    Json::arr([Json::Num(500.0), Json::Num(-0.5), Json::Num(0.0)]),
                                ),
                                (
                                    "scale",
                                    Json::arr([Json::Num(10.0), Json::Num(1.0), Json::Num(10.0)]),
                                ),
                                ("collider", Json::obj([("shape", Json::from("box"))])),
                            ]),
                        ),
                    ]),
                    Json::obj([
                        ("at", Json::Num(0.0)),
                        ("call", Json::from("world_spawn")),
                        (
                            "args",
                            Json::obj([
                                ("shape", Json::from("cube")),
                                ("name", Json::from("pt_crate")),
                                (
                                    "position",
                                    Json::arr([Json::Num(500.0), Json::Num(3.0), Json::Num(0.0)]),
                                ),
                                ("collider", Json::obj([("shape", Json::from("box"))])),
                                (
                                    "body",
                                    Json::obj([
                                        ("kind", Json::from("dynamic")),
                                        ("mass", Json::Num(2.0)),
                                    ]),
                                ),
                            ]),
                        ),
                    ]),
                    Json::obj([
                        ("at", Json::Num(15.0)),
                        ("call", Json::from("physics_check")),
                        (
                            "args",
                            Json::obj([(
                                "checks",
                                Json::arr([Json::obj([
                                    ("check", Json::from("at_rest")),
                                    ("entities", Json::from("/pt_crate")),
                                ])]),
                            )]),
                        ),
                        ("expect", Json::obj([("pass", Json::Bool(false))])),
                        ("label", Json::from("falling")),
                    ]),
                    Json::obj([
                        ("at", Json::Num(240.0)),
                        ("call", Json::from("physics_check")),
                        (
                            "args",
                            Json::obj([(
                                "checks",
                                Json::arr([
                                    Json::obj([
                                        ("check", Json::from("at_rest")),
                                        ("entities", Json::from("/pt_crate")),
                                    ]),
                                    Json::obj([
                                        ("check", Json::from("touching")),
                                        ("a", Json::from("/pt_crate")),
                                        ("b", Json::from("/pt_floor")),
                                    ]),
                                    Json::obj([
                                        ("check", Json::from("inside")),
                                        ("entity", Json::from("/pt_crate")),
                                        (
                                            "min",
                                            Json::arr([
                                                Json::Num(499.0),
                                                Json::Num(0.3),
                                                Json::Num(-1.0),
                                            ]),
                                        ),
                                        (
                                            "max",
                                            Json::arr([
                                                Json::Num(501.0),
                                                Json::Num(0.7),
                                                Json::Num(1.0),
                                            ]),
                                        ),
                                    ]),
                                ]),
                            )]),
                        ),
                        ("expect", Json::obj([("pass", Json::Bool(true))])),
                        ("label", Json::from("settled")),
                    ]),
                ]),
            ),
            ("ticks", Json::Num(240.0)),
        ]),
    ));

    // world_edit_undo (engine-only)
    specs.push((
        "world_edit_undo".to_owned(),
        Json::obj([
            ("name", Json::from("world_edit_undo")),
            (
                "description",
                Json::from("A world edit undone with world_undo is gone; the journal says who did what."),
            ),
            (
                "steps",
                Json::arr([
                    Json::obj([
                        ("at", Json::Num(0.0)),
                        ("call", Json::from("world_spawn")),
                        (
                            "args",
                            Json::obj([
                                ("shape", Json::from("cube")),
                                ("name", Json::from("pt_cube")),
                                (
                                    "position",
                                    Json::arr([Json::Num(600.0), Json::Num(0.0), Json::Num(0.0)]),
                                ),
                            ]),
                        ),
                        ("expect", Json::obj([("path", Json::from("/pt_cube"))])),
                    ]),
                    Json::obj([
                        ("at", Json::Num(10.0)),
                        ("call", Json::from("world_set")),
                        (
                            "args",
                            Json::obj([
                                ("path", Json::from("/pt_cube")),
                                (
                                    "position",
                                    Json::arr([Json::Num(601.0), Json::Num(0.0), Json::Num(0.0)]),
                                ),
                            ]),
                        ),
                        ("expect", Json::obj([("position.0", Json::Num(601.0))])),
                    ]),
                    Json::obj([
                        ("at", Json::Num(20.0)),
                        ("call", Json::from("world_undo")),
                        ("args", empty_obj()),
                        ("expect", Json::obj([("undone.#", Json::Num(1.0))])),
                    ]),
                    Json::obj([
                        ("at", Json::Num(21.0)),
                        ("call", Json::from("world_query")),
                        (
                            "args",
                            Json::obj([
                                ("path_prefix", Json::from("/pt_cube")),
                                (
                                    "fields",
                                    Json::arr([Json::from("path"), Json::from("position")]),
                                ),
                            ]),
                        ),
                        (
                            "expect",
                            Json::obj([("items.0.position.0", Json::Num(600.0))]),
                        ),
                    ]),
                ]),
            ),
            ("ticks", Json::Num(30.0)),
        ]),
    ));

    specs
}

fn tamper_seed(replay: &Json, new_seed: &str) -> Result<Json, String> {
    let mut cloned = replay.clone();
    let step0 = match &mut cloned {
        Json::Obj(pairs) => pairs
            .iter_mut()
            .find(|(k, _)| k == "spec")
            .and_then(|(_, spec)| match spec {
                Json::Obj(sp) => sp.iter_mut().find(|(k, _)| k == "steps"),
                _ => None,
            })
            .and_then(|(_, steps)| match steps {
                Json::Arr(arr) => arr.first_mut(),
                _ => None,
            })
            .and_then(|s| match s {
                Json::Obj(st) => st.iter_mut().find(|(k, _)| k == "args").map(|(_, a)| a),
                _ => None,
            })
            .ok_or_else(|| "centre_s7 replay missing spec.steps[0].args".to_owned())?,
        _ => return Err("centre_s7 replay is not a JSON object".to_owned()),
    };
    if !step0.set("seed", Json::from(new_seed)) {
        return Err("spec.steps[0].args is not a JSON object".to_owned());
    }
    Ok(cloned)
}

fn negative_control(exe: &Path, out: &Path, port: u64) -> Result<Json, String> {
    let src = out.join("replays").join("centre_s7.json");
    if !src.is_file() {
        return Ok(Json::obj([("skipped", Json::from("no centre_s7 replay"))]));
    }
    let raw = std::fs::read_to_string(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    let replay = Json::parse(&raw).map_err(|e| format!("{}: {e}", src.display()))?;
    let tampered = tamper_seed(&replay, "8")?;
    let work = out.join("negative-control");
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let tpath = work.join("tampered.json");
    std::fs::write(&tpath, tampered.to_string())
        .map_err(|e| format!("{}: {e}", tpath.display()))?;
    let captures = work.join("captures").to_string_lossy().into_owned();
    let log_path = work.join("engine.log");
    let mut eng = ProcEngine::start(
        exe,
        port,
        &log_path,
        &["--headless", "--paused", "--captures", &captures, "--", "--mute"],
        &work,
    )?;
    let mut mcp = Mcp::connect(&url_for(port), "negative-control", true, Some("all"))?;
    let first = mcp.json(
        "playtest_run",
        Json::obj([("replay", Json::from("tampered.json"))]),
    )?;
    let r = finish(&mut mcp, first)?;
    mcp.close();
    let _ = eng.stop();
    let passed = text(&r, "status") == Some("diverged");
    Ok(Json::obj([
        ("status", r.get("status").cloned().unwrap_or(Json::Null)),
        (
            "verified",
            at(&r, "replay.verified").cloned().unwrap_or(Json::Null),
        ),
        (
            "diverged_at_tick",
            at(&r, "replay.first_divergence.got.tick")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        (
            "parts_differing",
            at(&r, "replay.first_divergence.parts_differing")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        ("passed", Json::Bool(passed)),
    ]))
}

pub fn playtest_suite_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let specs = suite();
    let perf = cx.out.join("playtest_suite.perf.toml");
    std::fs::create_dir_all(&cx.out).map_err(|e| format!("{}: {e}", cx.out.display()))?;
    std::fs::write(
        &perf,
        format!("[swarm]\nlease_ports = [{}, {}]\n", cx.port + 1, cx.port + 7),
    )
    .map_err(|e| format!("{}: {e}", perf.display()))?;

    let parallel_out = cx.out.join("parallel");
    let mut swarm = Swarm::new(exe.clone(), parallel_out.clone(), 3, cx.port);
    swarm.engine_args = vec!["--perf".to_owned(), perf.to_string_lossy().into_owned()];
    swarm.game_args = vec!["--mute".to_owned()];

    cx.say(format!(
        "Sepulcra playtest suite: {} playtests, {} workers (lead port {}, pool {}-{})",
        specs.len(),
        swarm.workers,
        cx.port,
        cx.port + 1,
        cx.port + 7
    ));
    let p = swarm.run(&specs)?;
    for line in swarm.take_logs() {
        cx.say(line);
    }

    let control = negative_control(&exe, &parallel_out, cx.port)?;
    cx.say(format!("negative control: {control}"));

    let exe_name = exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "sepulcra".to_owned());
    let result_rows: Vec<Json> = p
        .get("results")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .map(|r| {
                    Json::obj([
                        ("name", r.get("name").cloned().unwrap_or(Json::Null)),
                        ("passed", r.get("passed").cloned().unwrap_or(Json::Null)),
                        ("status", at(r, "run.status").cloned().unwrap_or(Json::Null)),
                        ("ticks", at(r, "run.ticks").cloned().unwrap_or(Json::Null)),
                        (
                            "failures_total",
                            at(r, "run.failures_total").cloned().unwrap_or(Json::Null),
                        ),
                        (
                            "end_hash",
                            at(r, "run.end_hash").cloned().unwrap_or(Json::Null),
                        ),
                        (
                            "verified",
                            at(r, "verify.replay.verified")
                                .cloned()
                                .unwrap_or(Json::Null),
                        ),
                        (
                            "checkpoints_checked",
                            at(r, "verify.replay.checked")
                                .cloned()
                                .unwrap_or(Json::Null),
                        ),
                        (
                            "playtest_ms",
                            at(r, "run.wall_ms").cloned().unwrap_or(Json::Null),
                        ),
                        (
                            "engine_startup_s",
                            r.get("startup_s").cloned().unwrap_or(Json::Null),
                        ),
                        ("wall_s", r.get("wall_s").cloned().unwrap_or(Json::Null)),
                        (
                            "captures",
                            r.get("captures").cloned().unwrap_or(Json::Null),
                        ),
                        ("error", r.get("error").cloned().unwrap_or(Json::Null)),
                    ])
                })
                .collect()
        })
        .unwrap_or_default();

    let summary = Json::obj([
        ("suite", Json::from("sepulcra")),
        ("date", Json::from(date_human())),
        ("exe", Json::from(exe_name)),
        ("adapter", Json::from("discrete (default)")),
        ("session_format", Json::from("engine default (concise)")),
        ("playtests", p.get("playtests").cloned().unwrap_or(Json::Null)),
        ("passed", p.get("passed").cloned().unwrap_or(Json::Null)),
        ("verified", p.get("verified").cloned().unwrap_or(Json::Null)),
        ("workers", p.get("workers").cloned().unwrap_or(Json::Null)),
        (
            "wall_s_parallel",
            p.get("wall_s").cloned().unwrap_or(Json::Null),
        ),
        ("wall_s_serial", Json::Null),
        ("speedup", Json::Null),
        ("board", p.get("board").cloned().unwrap_or(Json::Null)),
        ("negative_control", control.clone()),
        ("results", Json::Arr(result_rows)),
    ]);

    let summary_path = cx
        .out
        .join(format!("{}-sepulcra-suite.json", date_compact()));
    std::fs::write(&summary_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;

    let playtests = at(&p, "playtests").and_then(Json::as_u64).unwrap_or(0);
    let passed = at(&p, "passed").and_then(Json::as_u64).unwrap_or(0);
    let verified = at(&p, "verified").and_then(Json::as_u64).unwrap_or(0);
    let wall_s = at(&p, "wall_s").and_then(Json::as_f64).unwrap_or(0.0);
    let control_ok = at(&control, "passed").and_then(Json::as_bool) == Some(true);

    let mut tally = Tally::new(cx);
    tally.check(
        passed == playtests && playtests == 26,
        format!("all {playtests} playtests passed ({passed}/{playtests})"),
    );
    tally.check(
        verified == playtests,
        format!("all {playtests} replays verified by hash ({verified}/{playtests})"),
    );
    tally.check(
        control_ok,
        format!(
            "negative control detected tampered seed (status={:?})",
            text(&control, "status")
        ),
    );
    tally.finish(format!(
        "{passed}/{playtests} playtests passed, {verified} replays verified, {wall_s} s wall"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn suite_has_26_unique_specs_matching_script() {
        let specs = suite();
        assert_eq!(specs.len(), 26);
        let names: BTreeSet<&str> = specs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names.len(), 26);
        for required in [
            "centre_s1",
            "centre_s7",
            "centre_s42",
            "no_air_s1",
            "full_block_s10",
            "none_s4",
            "rejections_s7",
            "dry_run_s4",
            "pause_holds_s5",
            "speed4_s2",
            "early_calls_s3",
            "sell_off_s5",
            "walls_only_s6",
            "hud_buttons_s7",
            "captures_s7",
            "recording_s11",
            "physics_crate_settles",
            "world_edit_undo",
        ] {
            assert!(names.contains(required), "missing spec {required}");
        }
        let (_, phys) = specs.iter().find(|(n, _)| n == "physics_crate_settles").unwrap();
        assert!(phys.get("game").is_none());
        let (_, undo) = specs.iter().find(|(n, _)| n == "world_edit_undo").unwrap();
        assert!(undo.get("game").is_none());
        let (_, rej) = specs.iter().find(|(n, _)| n == "rejections_s7").unwrap();
        assert_eq!(
            at(rej, "steps.7.expect").and_then(|e| e.get("results.#")).and_then(Json::as_u64),
            Some(6)
        );
    }

    #[test]
    fn short_report_keeps_expected_fields_and_replay_subset() {
        let full = Json::obj([
            ("status", Json::from("passed")),
            ("ticks", Json::Num(123.0)),
            ("extra_ignored", Json::from("nope")),
            ("hash", Json::obj([("end", Json::from("abc123")), ("other", Json::Num(1.0))])),
            (
                "replay",
                Json::obj([
                    ("verified", Json::Bool(true)),
                    ("checked", Json::Num(5.0)),
                    ("unused", Json::from("skip")),
                ]),
            ),
        ]);
        let s = short_report(&full);
        assert_eq!(text(&s, "status"), Some("passed"));
        assert_eq!(at(&s, "ticks").and_then(Json::as_u64), Some(123));
        assert_eq!(text(&s, "end_hash"), Some("abc123"));
        assert_eq!(at(&s, "replay.verified").and_then(Json::as_bool), Some(true));
        assert_eq!(at(&s, "replay.checked").and_then(Json::as_u64), Some(5));
        assert!(s.get("extra_ignored").is_none());
        assert!(at(&s, "replay.unused").is_none());
    }

    #[test]
    fn tamper_seed_rewrites_only_first_step_seed() {
        let src = Json::obj([(
            "spec",
            Json::obj([(
                "steps",
                Json::arr([Json::obj([("args", Json::obj([("seed", Json::from("7"))]))])]),
            )]),
        )]);
        let out = tamper_seed(&src, "8").unwrap();
        assert_eq!(text(&src, "spec.steps.0.args.seed"), Some("7"));
        assert_eq!(text(&out, "spec.steps.0.args.seed"), Some("8"));
        assert!(tamper_seed(&Json::obj([] as [(&str, Json); 0]), "8").is_err());
    }

    #[test]
    fn pid_file_records_lists_and_forgets_cleanly() {
        let dir = std::env::temp_dir().join(format!("examen-pt-pid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("engines.pid");
        let lock = Mutex::new(());
        record_pid(&file, 1234, Path::new("sepulcra.exe"), &lock);
        record_pid(&file, 5678, Path::new("sepulcra.exe"), &lock);
        assert_eq!(listed_pids(&file).len(), 2);
        forget_pid(&file, 1234, &lock);
        let left = listed_pids(&file);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0, 5678);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn civil_date_handles_epoch_and_leap_day() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }
}
