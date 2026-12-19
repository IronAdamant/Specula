//! `balance_playtests_check`: balance lab checked by live playtests (ported from
//! `scripts/balance_playtests.py`, `docs/design/BALANCE.md`).
//!
//! 1. Starts a headless release `sepulcra` lead engine (`--lead playtest-lead`, port `cx.port`,
//!    lease pool `cx.port+1..=cx.port+3`), imports Sepulcra's Lex slice, and runs
//!    `balance_sweep {runs: true}` on the holdout seeds for every policy in
//!    `games/sepulcra/lex/slice_styles.targets.json`.
//! 2. Turns every lab run into a playtest spec carrying `balance_data/` game data and replays
//!    each in a fresh headless `sepulcra` engine via [`super::playtest_suite::Swarm`].
//! 3. Compares per-policy win rates, tombstones, and individual outcomes between the lab and the
//!    real game, writes `report.json` under `cx.out`, and fails on any disagreement or leftover
//!    engine PID.
//!
//! Caveat: on Windows, `engines.pid` identity checking matches PID + executable filename via
//! `tasklist` (no unsafe calls; `specula-sys` does not expose process start-time / full-image-path
//! queries). On Unix, `/proc/<pid>/exe` and `/proc/<pid>/stat` start time are compared.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::playtest_suite::{forget_pid, identity_matches, listed_pids, record_pid, round2, Swarm};
use super::{at, text, Cx};
use crate::run::root;

const SLICE: &str = "games/sepulcra/lex/slice.lex.json";
const DATA: &str = "games/sepulcra/data";
const SLICE_WAVES: &str = "games/sepulcra/lex/slice_waves.json";
const TARGETS: &str = "games/sepulcra/lex/slice_styles.targets.json";
const SET: &str = "sepulcra_slice";
const DATA_DIR: &str = "balance_data";
const MAX_RUNS: usize = 128;
const MARKER: &str = ".balance_playtests";
const PIDS: &str = "engines.pid";
const DEFAULT_WORKERS: usize = 3;
const DEFAULT_RUNS: usize = 48;

fn mean(xs: &[f64]) -> Option<f64> {
    if xs.is_empty() {
        return None;
    }
    let sum: f64 = xs.iter().sum();
    Some(((sum / xs.len() as f64) * 10_000.0).round() / 10_000.0)
}

fn opt_num_json(v: Option<f64>) -> Json {
    v.map_or(Json::Null, Json::Num)
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

fn stop_stale(out: &Path, pid_lock: &Mutex<()>) -> (usize, Vec<u32>) {
    let pid_file = out.join(PIDS);
    let mut stopped = 0usize;
    let mut left = Vec::new();
    for (pid, start, exe) in listed_pids(&pid_file) {
        if !identity_matches(pid, &start, &exe) {
            continue;
        }
        kill_pid(pid);
        let deadline = Instant::now() + Duration::from_secs(15);
        while identity_matches(pid, &start, &exe) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(200));
        }
        if identity_matches(pid, &start, &exe) {
            left.push(pid);
        } else {
            stopped += 1;
            forget_pid(&pid_file, pid, pid_lock);
        }
    }
    (stopped, left)
}

fn prepare_out(out: &Path, pid_lock: &Mutex<()>) -> Result<usize, String> {
    let mut stopped = 0usize;
    let non_empty = out.is_dir()
        && std::fs::read_dir(out)
            .map(|mut it| it.next().is_some())
            .unwrap_or(false);
    if non_empty {
        if !out.join(MARKER).is_file() {
            return Err(format!(
                "--out {} isn't empty and isn't a balance_playtests folder (no {MARKER}): pick another folder",
                out.display()
            ));
        }
        let (n, left) = stop_stale(out, pid_lock);
        stopped = n;
        let mut last_err = None;
        let mut cleared = false;
        for attempt in 0..20 {
            match remove_tree(out) {
                Ok(()) => {
                    cleared = true;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 19 {
                        thread::sleep(Duration::from_millis(500));
                    }
                }
            }
        }
        if !cleared {
            let mut alive: Vec<u32> = listed_pids(&out.join(PIDS))
                .into_iter()
                .filter(|(pid, start, exe)| identity_matches(*pid, start, exe))
                .map(|(pid, _, _)| pid)
                .collect();
            alive.extend(left);
            alive.sort_unstable();
            alive.dedup();
            return Err(format!(
                "--out {} can't be emptied ({}). Engines from an earlier run may still be running: PIDs {alive:?}.",
                out.display(),
                last_err.unwrap_or_default()
            ));
        }
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(
        out.join(MARKER),
        "made by examen balance_playtests_check; the next run empties this folder\n",
    )
    .map_err(|e| format!("{}: {e}", out.join(MARKER).display()))?;
    Ok(stopped)
}

/// Applies `point` Lex parameters to Sepulcra's parsed `enemies`, `stones`, and `waves` JSON.
fn apply_game_data(
    slab_text: &str,
    enemies: &Json,
    stones: &Json,
    waves: &Json,
    point: &BTreeMap<String, f64>,
) -> Result<BTreeMap<String, String>, String> {
    let mut enemies = enemies.clone();
    let mut stones = stones.clone();
    let mut waves = waves.clone();
    for (name, &value) in point {
        if let Some(enemy_id) = name.strip_suffix("_hp") {
            let arr = match &mut enemies {
                Json::Obj(pairs) => pairs
                    .iter_mut()
                    .find(|(k, _)| k == "enemies")
                    .and_then(|(_, v)| match v {
                        Json::Arr(a) => Some(a),
                        _ => None,
                    })
                    .ok_or_else(|| "enemies.json missing enemies array".to_owned())?,
                _ => return Err("enemies.json is not a JSON object".to_owned()),
            };
            let entry = arr
                .iter_mut()
                .find(|e| e.get("id").and_then(Json::as_str) == Some(enemy_id))
                .ok_or_else(|| {
                    format!(
                        "param '{name}' has no counterpart in Sepulcra's game data (unknown enemy '{enemy_id}')"
                    )
                })?;
            entry.set("hp", Json::Num(value));
        } else if name == "start_dust" {
            waves.set("start_dust", Json::Num((value as i64) as f64));
        } else if name == "start_tombstones" {
            waves.set("tombstones", Json::Num((value as i64) as f64));
        } else if name == "early_call_per_s" {
            waves.set("early_call_dust_per_s", Json::Num(value));
        } else if name == "sell_refund" {
            stones.set("sell_refund", Json::Num(value));
        } else {
            return Err(format!(
                "param '{name}' has no counterpart in Sepulcra's game data (known: <enemy>_hp, start_dust, start_tombstones, early_call_per_s, sell_refund)"
            ));
        }
    }
    let mut out = BTreeMap::new();
    out.insert("slab_01.json".to_owned(), slab_text.to_owned());
    out.insert("stones.json".to_owned(), stones.to_pretty());
    out.insert("enemies.json".to_owned(), enemies.to_pretty());
    out.insert("waves.json".to_owned(), waves.to_pretty());
    Ok(out)
}

fn game_data(point: &BTreeMap<String, f64>) -> Result<BTreeMap<String, String>, String> {
    let repo = root();
    let data = repo.join(DATA);
    let read_json = |p: &Path| -> Result<Json, String> {
        let s = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        Json::parse(&s).map_err(|e| format!("{}: {e}", p.display()))
    };
    let slab_path = data.join("slab_01.json");
    let slab_text =
        std::fs::read_to_string(&slab_path).map_err(|e| format!("{}: {e}", slab_path.display()))?;
    let enemies = read_json(&data.join("enemies.json"))?;
    let stones = read_json(&data.join("stones.json"))?;
    let waves = read_json(&repo.join(SLICE_WAVES))?;
    apply_game_data(&slab_text, &enemies, &stones, &waves, point)
}

/// Converts a Lex policy step into Sepulcra's `play_command` arguments.
fn game_command(step: &Json) -> Result<Json, String> {
    let cmd = step
        .get("command")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("policy step missing command: {step}"))?;
    let args = step.get("args");
    match cmd {
        "place" => {
            let stone = args
                .and_then(|a| a.get("stone"))
                .and_then(Json::as_str)
                .ok_or_else(|| format!("place step missing args.stone: {step}"))?;
            let site = args
                .and_then(|a| a.get("site"))
                .and_then(Json::as_str)
                .ok_or_else(|| format!("place step missing args.site: {step}"))?;
            let tier1 = stone.strip_suffix("_1").unwrap_or(stone);
            Ok(Json::obj([
                ("action", Json::from("place")),
                ("stone", Json::from(tier1)),
                ("cell", Json::from(site)),
            ]))
        }
        "upgrade" | "sell" => {
            let cell = args
                .and_then(|a| a.get("stone"))
                .and_then(Json::as_str)
                .ok_or_else(|| format!("{cmd} step missing args.stone: {step}"))?;
            Ok(Json::obj([
                ("action", Json::from(cmd)),
                ("cell", Json::from(cell)),
            ]))
        }
        "call_wave" => Ok(Json::obj([("action", Json::from("call_wave"))])),
        other => Err(format!(
            "command '{other}' has no counterpart in Sepulcra's play_command"
        )),
    }
}

/// Converts one balance lab run into a playtest spec JSON.
fn spec_for(run: &Json, steps: &[Json], margin: u64) -> Result<Json, String> {
    let policy = run
        .get("policy")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("lab run missing policy: {run}"))?;
    let seed = run
        .get("seed")
        .and_then(Json::as_u64)
        .ok_or_else(|| format!("lab run missing seed: {run}"))?;
    let name = format!("{policy}_s{seed}");
    let seed_str = seed.to_string();
    let mut calls = vec![Json::obj([
        ("at", Json::Num(0.0)),
        ("call", Json::from("play_new")),
        (
            "args",
            Json::obj([
                ("seed", Json::from(seed_str.as_str())),
                ("data", Json::from(DATA_DIR)),
            ]),
        ),
        ("label", Json::from("new")),
    ])];
    if let Some(applied) = run.get("applied").and_then(Json::as_array) {
        for pair in applied {
            let Some(arr) = pair.as_array() else {
                continue;
            };
            if arr.len() != 2 {
                continue;
            }
            let tick = arr[0].as_u64().unwrap_or(0);
            let idx = arr[1].as_u64().unwrap_or(0) as usize;
            let step = steps
                .get(idx)
                .ok_or_else(|| format!("applied step index {idx} out of range for {policy}"))?;
            calls.push(Json::obj([
                ("at", Json::Num(tick as f64)),
                ("call", Json::from("play_command")),
                ("args", game_command(step)?),
                ("label", Json::from(format!("step{idx}"))),
            ]));
        }
    }
    let outcome = run.get("outcome").and_then(Json::as_str);
    let ended = outcome.is_some();
    let end_tick = run
        .get("ticks")
        .and_then(Json::as_u64)
        .ok_or_else(|| format!("lab run missing ticks: {run}"))?;
    let mut expect_pairs = vec![
        ("outcome".to_owned(), Json::from(outcome.unwrap_or("running"))),
        ("tick".to_owned(), Json::Num(end_tick as f64)),
    ];
    if let Some(res) = run.get("resources") {
        for key in ["dust", "tombstones"] {
            if let Some(v) = res.get(key).and_then(Json::as_f64) {
                expect_pairs.push((key.to_owned(), Json::Num(v.round())));
            }
        }
    }
    let mut spec_pairs = vec![
        ("name".to_owned(), Json::from(name)),
        ("game".to_owned(), Json::from("sepulcra")),
        (
            "description".to_owned(),
            Json::from(format!("lab run: policy {policy}, seed {seed}")),
        ),
        ("steps".to_owned(), Json::Arr(calls)),
        (
            "ticks".to_owned(),
            Json::Num((end_tick + if ended { margin } else { 0 }) as f64),
        ),
        (
            "end".to_owned(),
            Json::arr([Json::obj([
                ("call", Json::from("play_state")),
                ("args", Json::obj([("response_format", Json::from("concise"))])),
                ("expect", Json::Obj(expect_pairs)),
                ("label", Json::from("end")),
            ])]),
        ),
    ];
    if ended {
        spec_pairs.push((
            "until".to_owned(),
            Json::obj([
                ("call", Json::from("play_state")),
                ("args", Json::obj([("response_format", Json::from("concise"))])),
                (
                    "expect",
                    Json::obj([("outcome", Json::obj([("ne", Json::from("running"))]))]),
                ),
                ("every", Json::Num(30.0)),
            ]),
        ));
    }
    Ok(Json::Obj(spec_pairs))
}

fn select_seeds(targets: &Json, mode: &str, max_runs: usize) -> Result<Vec<u64>, String> {
    let n_policies = targets
        .get("policies")
        .and_then(Json::as_array)
        .filter(|a| !a.is_empty())
        .map_or(1, <[Json]>::len);
    let per_seed_runs = (max_runs.min(MAX_RUNS) / n_policies).max(1);
    let mut seeds = if mode == "train" || mode == "holdout" {
        match at(targets, &format!("seeds.{mode}")) {
            Some(Json::Arr(list)) => list.iter().filter_map(Json::as_u64).collect(),
            Some(Json::Num(n)) => {
                let count = if *n > 0.0 { *n as u64 } else { 0 };
                let base = at(targets, "seeds.base")
                    .and_then(Json::as_u64)
                    .unwrap_or(1)
                    + if mode == "holdout" { 10_000 } else { 0 };
                (0..count).map(|i| base + i).collect()
            }
            _ => {
                let base = at(targets, "seeds.base")
                    .and_then(Json::as_u64)
                    .unwrap_or(1)
                    + if mode == "holdout" { 10_000 } else { 0 };
                (0..16).map(|i| base + i).collect()
            }
        }
    } else {
        let mut parsed = Vec::new();
        for s in mode.split(',') {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                parsed.push(
                    trimmed
                        .parse::<u64>()
                        .map_err(|_| format!("invalid seed '{trimmed}'"))?,
                );
            }
        }
        parsed
    };
    seeds.truncate(per_seed_runs);
    Ok(seeds)
}

#[derive(Default)]
struct PolicyStats {
    runs: usize,
    agree: usize,
    lab_wins: Vec<f64>,
    game_wins: Vec<f64>,
    lab_tombstones: Vec<f64>,
    game_tombstones: Vec<f64>,
}

fn point_to_json(point: &BTreeMap<String, f64>) -> Json {
    Json::Obj(
        point
            .iter()
            .map(|(k, v)| (k.clone(), Json::Num(*v)))
            .collect(),
    )
}

pub fn balance_playtests_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let lead_port = cx.port;
    let first = cx.port + 1;
    let last = cx.port + 3;
    if lead_port == 7471 || (first..=last).contains(&7471) {
        return Err("never use 7471 (the interactive engine's port)".to_owned());
    }
    if (first..=last).contains(&lead_port) {
        return Err("lead port must be outside pool".to_owned());
    }

    let repo = root();
    let targets_text = std::fs::read_to_string(repo.join(TARGETS))
        .map_err(|e| format!("{TARGETS}: {e}"))?;
    let targets = Json::parse(&targets_text).map_err(|e| format!("{TARGETS}: {e}"))?;
    let slice_text =
        std::fs::read_to_string(repo.join(SLICE)).map_err(|e| format!("{SLICE}: {e}"))?;
    let slice_doc = Json::parse(&slice_text).map_err(|e| format!("{SLICE}: {e}"))?;

    let point: BTreeMap<String, f64> = BTreeMap::new();
    let seeds = select_seeds(&targets, "holdout", DEFAULT_RUNS)?;

    let out = cx.out.join("run");
    let pid_lock = Mutex::new(());
    let stopped_stale = prepare_out(&out, &pid_lock)?;
    if stopped_stale > 0 {
        cx.say(format!(
            "stopped {stopped_stale} engine(s) left running by an earlier run"
        ));
    }
    let perf = out.join("perf.toml");
    std::fs::write(
        &perf,
        format!("[swarm]\nlease_ports = [{first}, {last}]\n"),
    )
    .map_err(|e| format!("{}: {e}", perf.display()))?;
    let lead_dir = out.join("lead");
    std::fs::create_dir_all(&lead_dir).map_err(|e| format!("{}: {e}", lead_dir.display()))?;
    let pid_file = out.join(PIDS);

    let started = Instant::now();
    let captures = lead_dir.join("captures").to_string_lossy().into_owned();
    let perf_s = perf.to_string_lossy().into_owned();
    let lead_log = lead_dir.join("lead.log");
    let mut lead_eng = ProcEngine::start(
        &exe,
        lead_port,
        &lead_log,
        &[
            "--headless",
            "--paused",
            "--lead",
            "playtest-lead",
            "--captures",
            &captures,
            "--perf",
            &perf_s,
            "--",
            "--mute",
        ],
        &out,
    )?;
    let lead_pid = lead_eng.pid();
    record_pid(&pid_file, lead_pid, &exe, &pid_lock);

    let mut lab = Mcp::connect(&url_for(lead_port), "balance-lab", true, Some("all"))?;
    lab.hello("balance-lab", "balancer", None)?;
    lab.json(
        "lex_import",
        Json::obj([("set", Json::from(SET)), ("document", slice_doc)]),
    )?;
    let sweep = lab.json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets", targets),
            ("points", Json::arr([point_to_json(&point)])),
            (
                "seeds",
                Json::arr(seeds.iter().map(|s| Json::Num(*s as f64))),
            ),
            ("runs", Json::Bool(true)),
        ]),
    )?;
    lab.close();

    let p0 = at(&sweep, "points.0")
        .ok_or_else(|| format!("balance_sweep missing points[0]: {sweep}"))?;
    let runs = p0
        .get("runs_listed")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("balance_sweep points[0] missing runs_listed: {p0}"))?;
    let mut steps_by_policy: BTreeMap<String, Vec<Json>> = BTreeMap::new();
    if let Some(pols) = sweep.get("policies").and_then(Json::as_array) {
        for pol in pols {
            if let (Some(name), Some(steps)) = (
                pol.get("name").and_then(Json::as_str),
                pol.get("steps").and_then(Json::as_array),
            ) {
                steps_by_policy.insert(name.to_owned(), steps.to_vec());
            }
        }
    }
    cx.say(format!(
        "lab: {} runs at {}: loss {}, hit {}, outcomes {}",
        runs.len(),
        point_to_json(&point),
        p0.get("loss").unwrap_or(&Json::Null),
        p0.get("hit").unwrap_or(&Json::Null),
        p0.get("outcomes").unwrap_or(&Json::Null),
    ));

    let specs_dir = out.join("specs");
    std::fs::create_dir_all(&specs_dir).map_err(|e| format!("{}: {e}", specs_dir.display()))?;
    let mut specs = Vec::with_capacity(runs.len());
    for r in runs {
        let pol = r.get("policy").and_then(Json::as_str).unwrap_or("");
        let steps = steps_by_policy.get(pol).map(Vec::as_slice).unwrap_or(&[]);
        let s = spec_for(r, steps, 60)?;
        let name = s
            .get("name")
            .and_then(Json::as_str)
            .unwrap_or("run")
            .to_owned();
        let sp = specs_dir.join(format!("{name}.json"));
        std::fs::write(&sp, s.to_pretty()).map_err(|e| format!("{}: {e}", sp.display()))?;
        specs.push((name, s));
    }

    let data = game_data(&point)?;
    let mut swarm = Swarm::new(exe.clone(), out.join("swarm"), DEFAULT_WORKERS, lead_port);
    swarm.use_lead = true;
    swarm.verify = false;
    swarm.game_args = vec!["--mute".to_owned()];
    swarm.extra_data = Some((DATA_DIR.to_owned(), data));
    swarm.pid_file = Some(pid_file.clone());
    swarm.quiet = true;

    cx.say(format!(
        "playtests: {} on up to {} engines at once (ports {first}-{last})",
        specs.len(),
        DEFAULT_WORKERS
    ));
    let sw = swarm.run(&specs)?;
    let _ = lead_eng.stop();
    forget_pid(&pid_file, lead_pid, &pid_lock);

    let mut by_name: BTreeMap<String, &Json> = BTreeMap::new();
    if let Some(arr) = sw.get("results").and_then(Json::as_array) {
        for r in arr {
            if let Some(name) = r.get("name").and_then(Json::as_str) {
                by_name.insert(name.to_owned(), r);
            }
        }
    }

    let mut disagreements = Vec::new();
    let mut per_policy: BTreeMap<String, PolicyStats> = BTreeMap::new();
    for r in runs {
        let pol = r.get("policy").and_then(Json::as_str).unwrap_or("");
        let seed = r.get("seed").and_then(Json::as_u64).unwrap_or(0);
        let name = format!("{pol}_s{seed}");
        let got = by_name.get(&name).copied();
        let run_rep = got.and_then(|g| g.get("run"));
        let agree = got
            .and_then(|g| g.get("passed"))
            .and_then(Json::as_bool)
            == Some(true);
        let lab_outcome = r.get("outcome").and_then(Json::as_str).unwrap_or("running");
        let mut game_outcome = lab_outcome.to_owned();
        let mut game_tomb = at(r, "resources.tombstones").and_then(Json::as_f64);
        if let Some(failures) = run_rep
            .and_then(|rr| rr.get("failures"))
            .and_then(Json::as_array)
        {
            for f in failures {
                match f.get("path").and_then(Json::as_str) {
                    Some("outcome") => {
                        game_outcome = f
                            .get("actual")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_owned();
                    }
                    Some("tombstones") => {
                        game_tomb = f.get("actual").and_then(Json::as_f64);
                    }
                    _ => {}
                }
            }
        }
        if !agree {
            let short_fails: Vec<Json> = run_rep
                .and_then(|rr| rr.get("failures"))
                .and_then(Json::as_array)
                .map(|a| a.iter().take(6).cloned().collect())
                .unwrap_or_default();
            disagreements.push(Json::obj([
                ("run", Json::from(name.as_str())),
                (
                    "status",
                    run_rep
                        .and_then(|rr| rr.get("status"))
                        .cloned()
                        .unwrap_or(Json::Null),
                ),
                (
                    "error",
                    got.and_then(|g| g.get("error"))
                        .cloned()
                        .unwrap_or(Json::Null),
                ),
                ("failures", Json::Arr(short_fails)),
            ]));
        }
        let pp = per_policy.entry(pol.to_owned()).or_default();
        pp.runs += 1;
        if agree {
            pp.agree += 1;
        }
        pp.lab_wins.push(if lab_outcome == "won" { 1.0 } else { 0.0 });
        pp.game_wins
            .push(if game_outcome == "won" { 1.0 } else { 0.0 });
        if let Some(lt) = at(r, "resources.tombstones").and_then(Json::as_f64) {
            pp.lab_tombstones.push(lt);
        }
        if let Some(gt) = game_tomb {
            pp.game_tombstones.push(gt);
        }
    }

    let mut summary_pairs = Vec::new();
    for (pol, pp) in &per_policy {
        let lw = mean(&pp.lab_wins);
        let gw = mean(&pp.game_wins);
        let lt = mean(&pp.lab_tombstones);
        let gt = mean(&pp.game_tombstones);
        cx.say(format!(
            "  {pol}: {}/{} runs agree; win rate lab {lw:?} game {gw:?}; tombstones left lab {lt:?} game {gt:?}",
            pp.agree, pp.runs
        ));
        summary_pairs.push((
            pol.clone(),
            Json::obj([
                ("runs", Json::Num(pp.runs as f64)),
                ("agree", Json::Num(pp.agree as f64)),
                (
                    "win_rate",
                    Json::obj([("lab", opt_num_json(lw)), ("game", opt_num_json(gw))]),
                ),
                (
                    "tombstones_left",
                    Json::obj([("lab", opt_num_json(lt)), ("game", opt_num_json(gt))]),
                ),
            ]),
        ));
    }

    let left_pids: Vec<u32> = listed_pids(&pid_file)
        .into_iter()
        .filter(|(pid, start, exe)| identity_matches(*pid, start, exe))
        .map(|(pid, _, _)| pid)
        .collect();
    if !left_pids.is_empty() {
        cx.say(format!(
            "  WARNING: engines still running: PIDs {left_pids:?}"
        ));
    }

    let passed = sw.get("passed").and_then(Json::as_u64).unwrap_or(0);
    let sw_wall = sw.get("wall_s").and_then(Json::as_f64).unwrap_or(0.0);
    let sum_wall = sw
        .get("sum_of_playtest_wall_s")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    let workers = sw.get("workers").and_then(Json::as_u64).unwrap_or(0);
    let report = Json::obj([
        ("point", point_to_json(&point)),
        ("game_point", point_to_json(&point)),
        ("targets", Json::from(TARGETS)),
        (
            "seeds",
            Json::arr(seeds.iter().map(|s| Json::Num(*s as f64))),
        ),
        (
            "lab",
            Json::obj([
                ("loss", p0.get("loss").cloned().unwrap_or(Json::Null)),
                ("hit", p0.get("hit").cloned().unwrap_or(Json::Null)),
                (
                    "outcomes",
                    p0.get("outcomes").cloned().unwrap_or(Json::Null),
                ),
                (
                    "policies",
                    p0.get("policies").cloned().unwrap_or(Json::Null),
                ),
            ]),
        ),
        ("playtests", Json::Num(specs.len() as f64)),
        ("passed", Json::Num(passed as f64)),
        ("swarm_wall_s", Json::Num(sw_wall)),
        ("sum_of_playtest_wall_s", Json::Num(sum_wall)),
        ("workers", Json::Num(workers as f64)),
        ("per_policy", Json::Obj(summary_pairs)),
        ("disagreements", Json::Arr(disagreements.clone())),
        ("disagree", Json::Bool(!disagreements.is_empty())),
        ("needs_human_playtest", Json::Bool(true)),
        ("wall_s", Json::Num(round2(started.elapsed().as_secs_f64()))),
    ]);
    let report_path = out.join("report.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;

    for d in disagreements.iter().take(10) {
        cx.say(format!(
            "  DISAGREE {}: {:?} {:?} {}",
            text(d, "run").unwrap_or("?"),
            text(d, "status"),
            text(d, "error"),
            d.get("failures").unwrap_or(&Json::Null)
        ));
    }

    let mut tally = Tally::new(cx);
    tally.check(
        disagreements.is_empty(),
        format!(
            "all {} playtests agree with the lab ({}/{})",
            specs.len(),
            passed,
            specs.len()
        ),
    );
    tally.check(
        left_pids.is_empty(),
        format!("no leftover playtest engines running ({} left)", left_pids.len()),
    );
    tally.finish(format!(
        "{passed}/{} playtests agree with the lab; {sw_wall} s wall on {workers} workers ({sum_wall} s of playtests)",
        specs.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_command_maps_all_supported_lex_steps() {
        let place = Json::obj([
            ("command", Json::from("place")),
            (
                "args",
                Json::obj([
                    ("stone", Json::from("warding_1")),
                    ("site", Json::from("top:8,14")),
                ]),
            ),
        ]);
        let mapped = game_command(&place).unwrap();
        assert_eq!(text(&mapped, "action"), Some("place"));
        assert_eq!(text(&mapped, "stone"), Some("warding"));
        assert_eq!(text(&mapped, "cell"), Some("top:8,14"));

        let up = Json::obj([
            ("command", Json::from("upgrade")),
            ("args", Json::obj([("stone", Json::from("top:8,14"))])),
        ]);
        assert_eq!(text(&game_command(&up).unwrap(), "cell"), Some("top:8,14"));

        let call = Json::obj([("command", Json::from("call_wave"))]);
        assert_eq!(text(&game_command(&call).unwrap(), "action"), Some("call_wave"));

        let bad = Json::obj([("command", Json::from("teleport"))]);
        assert!(game_command(&bad).is_err());
    }

    #[test]
    fn apply_game_data_updates_known_params_and_rejects_unknown() {
        let enemies = Json::obj([(
            "enemies",
            Json::arr([Json::obj([
                ("id", Json::from("runner")),
                ("hp", Json::Num(50.0)),
            ])]),
        )]);
        let stones = Json::obj([("sell_refund", Json::Num(0.5))]);
        let waves = Json::obj([
            ("start_dust", Json::Num(100.0)),
            ("tombstones", Json::Num(10.0)),
            ("early_call_dust_per_s", Json::Num(1.0)),
        ]);
        let mut point = BTreeMap::new();
        point.insert("runner_hp".to_owned(), 61.0);
        point.insert("start_dust".to_owned(), 120.7);
        point.insert("start_tombstones".to_owned(), 8.0);
        point.insert("early_call_per_s".to_owned(), 2.5);
        point.insert("sell_refund".to_owned(), 0.75);
        let out = apply_game_data("{}", &enemies, &stones, &waves, &point).unwrap();
        let e = Json::parse(&out["enemies.json"]).unwrap();
        let w = Json::parse(&out["waves.json"]).unwrap();
        let s = Json::parse(&out["stones.json"]).unwrap();
        assert_eq!(at(&e, "enemies.0.hp").and_then(Json::as_f64), Some(61.0));
        assert_eq!(at(&w, "start_dust").and_then(Json::as_u64), Some(120));
        assert_eq!(at(&w, "tombstones").and_then(Json::as_u64), Some(8));
        assert_eq!(at(&w, "early_call_dust_per_s").and_then(Json::as_f64), Some(2.5));
        assert_eq!(at(&s, "sell_refund").and_then(Json::as_f64), Some(0.75));

        let mut bad = BTreeMap::new();
        bad.insert("bogus_param".to_owned(), 1.0);
        assert!(apply_game_data("{}", &enemies, &stones, &waves, &bad).is_err());
    }

    #[test]
    fn spec_for_builds_ended_and_running_specs() {
        let steps = vec![Json::obj([
            ("command", Json::from("place")),
            (
                "args",
                Json::obj([
                    ("stone", Json::from("warding_1")),
                    ("site", Json::from("top:8,14")),
                ]),
            ),
        ])];
        let run = Json::obj([
            ("policy", Json::from("dust_gated")),
            ("seed", Json::Num(10_001.0)),
            ("outcome", Json::from("won")),
            ("ticks", Json::Num(1200.0)),
            ("resources", Json::obj([("dust", Json::Num(42.6)), ("tombstones", Json::Num(7.0))])),
            ("applied", Json::arr([Json::arr([Json::Num(10.0), Json::Num(0.0)])])),
        ]);
        let spec = spec_for(&run, &steps, 60).unwrap();
        assert_eq!(text(&spec, "name"), Some("dust_gated_s10001"));
        assert_eq!(at(&spec, "ticks").and_then(Json::as_u64), Some(1260));
        assert_eq!(at(&spec, "end.0.expect.dust").and_then(Json::as_u64), Some(43));
        assert!(spec.get("until").is_some());
        assert_eq!(text(&spec, "steps.1.args.stone"), Some("warding"));
    }

    #[test]
    fn select_seeds_respects_policy_budget_and_modes() {
        let targets = Json::obj([
            (
                "policies",
                Json::arr((0..3).map(|_| Json::obj([] as [(&str, Json); 0]))),
            ),
            (
                "seeds",
                Json::obj([
                    ("train", Json::Num(16.0)),
                    ("holdout", Json::Num(16.0)),
                    ("base", Json::Num(1.0)),
                ]),
            ),
        ]);
        let holdout = select_seeds(&targets, "holdout", 48).unwrap();
        assert_eq!(holdout.len(), 16);
        assert_eq!(holdout[0], 10_001);
        let limited = select_seeds(&targets, "train", 9).unwrap();
        assert_eq!(limited, vec![1, 2, 3]);
        let custom = select_seeds(&targets, "5, 9, 12", 48).unwrap();
        assert_eq!(custom, vec![5, 9, 12]);
    }

    #[test]
    fn prepare_out_refuses_unmarked_non_empty_dir() {
        let dir = std::env::temp_dir().join(format!("examen-bp-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("unrelated.txt"), "keep").unwrap();
        let lock = Mutex::new(());
        assert!(prepare_out(&dir, &lock).is_err());
        assert!(dir.join("unrelated.txt").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mean_rounds_to_four_decimals() {
        assert_eq!(mean(&[]), None);
        assert_eq!(mean(&[1.0, 2.0, 2.0]), Some(1.6667));
    }
}
