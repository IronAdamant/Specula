//! `swarm_drill_check`: many agents build one world concurrently over MCP, exercising the claim,
//! intent, task, lease, note, conflict-help, undo, feed, rollup, attack-repro, and 256-connection
//! overload layers (ported from `scripts/swarm_drill.py`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use specula_core::Json;

use super::mcp::{detailed, exe_path, first_text, raw_delete, raw_post, remove_tree, reply_of, url_for, ProcEngine, Tally};
use super::{text, Cx};

const DEFAULT_AGENTS: usize = 16;
const DEFAULT_ROUNDS: usize = 12;
const DEFAULT_BATCH: usize = 20;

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

fn district(i: usize) -> String {
    format!("/district_{i:02}")
}

/// Abortable barrier matching Python's `threading.Barrier.abort()`.
struct AbortBarrier {
    parties: usize,
    state: Mutex<(usize, bool)>,
    cv: Condvar,
}

impl AbortBarrier {
    fn new(parties: usize) -> Self {
        Self {
            parties,
            state: Mutex::new((0, false)),
            cv: Condvar::new(),
        }
    }

    fn wait(&self) -> Result<(), String> {
        let mut guard = self.state.lock().map_err(|_| "barrier poisoned".to_owned())?;
        if guard.1 {
            return Err("barrier aborted".to_owned());
        }
        guard.0 += 1;
        if guard.0 >= self.parties {
            self.cv.notify_all();
            return Ok(());
        }
        while guard.0 < self.parties && !guard.1 {
            guard = self.cv.wait(guard).map_err(|_| "barrier poisoned".to_owned())?;
        }
        if guard.1 {
            Err("barrier aborted".to_owned())
        } else {
            Ok(())
        }
    }

    fn abort(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.1 = true;
            self.cv.notify_all();
        }
    }
}

/// One MCP session recording per-tool latency samples (seconds).
struct TimedAgent {
    url: String,
    name: String,
    session: Option<String>,
    next_id: u64,
    timings: BTreeMap<String, Vec<f64>>,
}

impl TimedAgent {
    fn connect(url: &str, name: &str, client: &str) -> Result<Self, String> {
        let mut agent = Self {
            url: url.to_owned(),
            name: name.to_owned(),
            session: None,
            next_id: 1,
            timings: BTreeMap::new(),
        };
        agent.rpc(
            "initialize",
            Json::obj([
                ("protocolVersion", Json::from("2025-11-25")),
                ("capabilities", empty_obj()),
                (
                    "clientInfo",
                    Json::obj([
                        ("name", Json::from(client)),
                        ("version", Json::from("0")),
                    ]),
                ),
            ]),
        )?;
        let note = Json::obj([
            ("jsonrpc", Json::from("2.0")),
            ("method", Json::from("notifications/initialized")),
        ]);
        let _ = agent.post(&note)?;
        Ok(agent)
    }

    fn post(&mut self, msg: &Json) -> Result<Option<Json>, String> {
        let reply = raw_post(
            &self.url,
            &msg.to_string(),
            self.session.as_deref(),
            "application/json, text/event-stream",
        )?;
        if reply.status >= 400 {
            return Err(format!(
                "HTTP {} from {}: {}",
                reply.status,
                self.url,
                reply.body.chars().take(300).collect::<String>()
            ));
        }
        if self.session.is_none() {
            self.session = reply.session;
        }
        reply_of(&reply.body)
    }

    fn rpc(&mut self, method: &str, params: Json) -> Result<Json, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = Json::obj([
            ("jsonrpc", Json::from("2.0")),
            ("id", Json::Num(id as f64)),
            ("method", Json::from(method)),
            ("params", params),
        ]);
        let reply = self
            .post(&msg)?
            .ok_or_else(|| format!("{method}: empty reply"))?;
        if let Some(err) = reply.get("error") {
            return Err(format!("{method}: {err}"));
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| format!("{method}: missing result"))
    }

    fn call(&mut self, tool: &str, args: Json) -> Result<(bool, Json), String> {
        let start = Instant::now();
        let params = Json::obj([
            ("name", Json::from(tool)),
            ("arguments", detailed(tool, args)),
        ]);
        let res = self.rpc("tools/call", params)?;
        self.timings
            .entry(tool.to_owned())
            .or_default()
            .push(start.elapsed().as_secs_f64());
        let is_err = res.get("isError").and_then(Json::as_bool) == Some(true);
        let raw = first_text(&res).unwrap_or("");
        let payload = Json::parse(raw).unwrap_or_else(|_| Json::from(raw));
        Ok((!is_err, payload))
    }

    fn ok(&mut self, tool: &str, args: Json) -> Result<Json, String> {
        let (ok, payload) = self.call(tool, args)?;
        if !ok {
            return Err(format!("{} {tool}: {payload}", self.name));
        }
        Ok(payload)
    }

    fn end(&mut self) {
        if let Some(sid) = self.session.take() {
            raw_delete(&self.url, &sid);
        }
    }
}

impl Drop for TimedAgent {
    fn drop(&mut self) {
        self.end();
    }
}

#[derive(Default)]
struct CommsStats {
    own_intent_overlaps: u64,
    port: Option<u64>,
    intent_overlaps_flagged: u64,
    intent_overlaps_missed: u64,
    conflict_help: u64,
    conflict_help_missing: Vec<String>,
    leases: u64,
    notes: u64,
    progress: u64,
    questions: u64,
}

struct WorkerResult {
    index: usize,
    name: String,
    expected: BTreeSet<String>,
    ops: u64,
    rejected: u64,
    leaked: Vec<String>,
    other_errors: Vec<String>,
    undone: u64,
    feed_items: u64,
    feed_gaps: u64,
    comms: CommsStats,
    timings: BTreeMap<String, Vec<f64>>,
    agent: Option<TimedAgent>,
    error: Option<String>,
}

fn intrude(
    a: &mut TimedAgent,
    tool: &str,
    args: Json,
    rejected: &mut u64,
    leaked: &mut Vec<String>,
    other: &mut Vec<String>,
) -> Result<(), String> {
    let (ok, payload) = a.call(tool, args.clone())?;
    let code = payload.get("error").and_then(Json::as_str);
    if ok {
        leaked.push(format!("{tool} {args}"));
    } else if code == Some("claimed") {
        *rejected += 1;
    } else {
        other.push(format!("{tool}: {payload}"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    url: String,
    index: usize,
    count: usize,
    rounds: usize,
    batch: usize,
    feed_on: bool,
    comms_on: bool,
    ready: Arc<AbortBarrier>,
) -> WorkerResult {
    let name = format!("agent_{index:02}");
    let mut res = WorkerResult {
        index,
        name: name.clone(),
        expected: BTreeSet::new(),
        ops: 0,
        rejected: 0,
        leaked: Vec::new(),
        other_errors: Vec::new(),
        undone: 0,
        feed_items: 0,
        feed_gaps: 0,
        comms: CommsStats::default(),
        timings: BTreeMap::new(),
        agent: None,
        error: None,
    };
    let mut agent_opt: Option<TimedAgent> = None;
    let outcome = (|| -> Result<(), String> {
        let mut a = TimedAgent::connect(&url, &name, "swarm-drill")?;
        a.ok(
            "agent_hello",
            Json::obj([("name", Json::from(name.as_str())), ("role", Json::from("builder"))]),
        )?;
        let home = district(index);
        let claim = a.ok(
            "claim_take",
            Json::obj([
                ("path", Json::from(home.as_str())),
                ("lease_s", Json::Num(600.0)),
                ("note", Json::from("swarm drill district")),
            ]),
        )?;
        if text(&claim, "owner") != Some(name.as_str()) {
            return Err(format!("claim owner mismatch: {claim}"));
        }
        let x0 = (index % 8) as f64 * 40.0;
        let z0 = (index / 8) as f64 * 40.0;
        a.ok(
            "world_batch",
            Json::obj([(
                "ops",
                Json::arr([Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("group")),
                    ("path", Json::from(home.as_str())),
                    ("position", vec3([x0, 0.0, z0])),
                ])]),
            )]),
        )?;
        res.ops += 1;
        res.expected.insert(home.clone());

        let mut task_id: Option<String> = None;
        if comms_on {
            let intent = a.ok(
                "intent_declare",
                Json::obj([
                    ("paths", Json::arr([Json::from(home.as_str())])),
                    ("text", Json::from(format!("build {home}"))),
                    ("lease_s", Json::Num(600.0)),
                ]),
            )?;
            res.comms.own_intent_overlaps = intent
                .get("overlap_count")
                .and_then(Json::as_u64)
                .unwrap_or(0);
            let mine = a.ok(
                "task_list",
                Json::obj([
                    ("assignee", Json::from(name.as_str())),
                    ("status", Json::from("open")),
                ]),
            )?;
            if let Some(first_id) = mine
                .get("tasks")
                .and_then(Json::as_array)
                .and_then(|arr| arr.first())
                .and_then(|t| t.get("id").and_then(Json::as_str))
            {
                let taken = a.ok("task_take", Json::obj([("id", Json::from(first_id))]))?;
                task_id = taken.get("id").and_then(Json::as_str).map(str::to_owned);
            }
            let port_lease = a.ok(
                "lease_take",
                Json::obj([
                    ("kind", Json::from("port")),
                    ("note", Json::from("headless playtest engine")),
                ]),
            )?;
            let scratch_lease = a.ok("lease_take", Json::obj([("kind", Json::from("scratch"))]))?;
            res.comms.leases += 2;
            res.comms.port = port_lease
                .get("ports")
                .and_then(Json::as_array)
                .and_then(|arr| arr.first())
                .and_then(Json::as_u64);
            if let Some(dir) = scratch_lease.get("dir").and_then(Json::as_str) {
                let p = Path::new(dir).join("notes.txt");
                std::fs::write(&p, format!("{name} was here\n"))
                    .map_err(|e| format!("{}: {e}", p.display()))?;
            }
            a.ok(
                "note_add",
                Json::obj([
                    ("on_path", Json::from(home.as_str())),
                    ("text", Json::from(format!("{home} is {name}'s; ask before building here"))),
                ]),
            )?;
            res.comms.notes += 1;
        }

        agent_opt = Some(a);
        ready.wait()?;
        let a = agent_opt.as_mut().unwrap();

        let mut cursor = "0".to_owned();
        let neighbour = district((index + 1) % count);
        if comms_on && count > 1 {
            let over = a.ok(
                "intent_declare",
                Json::obj([
                    ("paths", Json::arr([Json::from(format!("{neighbour}/annex"))])),
                    ("text", Json::from("annex")),
                    ("lease_s", Json::Num(30.0)),
                ]),
            )?;
            let kinds: BTreeSet<&str> = over
                .get("overlaps")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|o| o.get("kind").and_then(Json::as_str))
                        .collect()
                })
                .unwrap_or_default();
            if kinds.contains("claim") && kinds.contains("intent") {
                res.comms.intent_overlaps_flagged += 1;
            } else {
                res.comms.intent_overlaps_missed += 1;
            }
            if let Some(iid) = text(&over, "intent.id") {
                a.ok("intent_clear", Json::obj([("id", Json::from(iid))]))?;
            }
        }

        for r in 0..rounds {
            let mut ops = Vec::with_capacity(batch + batch / 4 + 1);
            for k in 0..batch {
                let path = format!("{home}/r{r:02}_c{k:02}");
                ops.push(Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("cube")),
                    ("path", Json::from(path.as_str())),
                    ("position", vec3([(k % 5) as f64 * 1.5, 0.5, (k / 5) as f64 * 1.5 + r as f64 * 8.0])),
                    ("color", vec3([0.2 + 0.6 * (index % 4) as f64 / 3.0, 0.5, 0.7])),
                    ("tags", Json::arr([Json::from("drill")])),
                ]));
                res.expected.insert(path);
            }
            if r > 0 {
                for k in (0..batch).step_by(4) {
                    ops.push(Json::obj([
                        ("op", Json::from("set")),
                        ("path", Json::from(format!("{home}/r{:02}_c{k:02}", r - 1))),
                        ("position", vec3([(k % 5) as f64 * 1.5, 1.0, r as f64 * 8.0])),
                    ]));
                }
            }
            let op_count = ops.len() as u64;
            a.ok("world_batch", Json::obj([("ops", Json::arr(ops))]))?;
            res.ops += op_count;

            if count > 1 && r % 3 == 1 {
                intrude(
                    a,
                    "world_spawn",
                    Json::obj([
                        ("shape", Json::from("cube")),
                        ("path", Json::from(format!("{neighbour}/intruder_{index:02}_{r:02}"))),
                    ]),
                    &mut res.rejected,
                    &mut res.leaked,
                    &mut res.other_errors,
                )?;
                intrude(
                    a,
                    "world_batch",
                    Json::obj([(
                        "ops",
                        Json::arr([Json::obj([
                            ("op", Json::from("spawn")),
                            ("shape", Json::from("cube")),
                            ("path", Json::from(format!("{neighbour}/intruder_b{index:02}_{r:02}"))),
                        ])]),
                    )]),
                    &mut res.rejected,
                    &mut res.leaked,
                    &mut res.other_errors,
                )?;
                intrude(
                    a,
                    "world_set",
                    Json::obj([
                        ("path", Json::from(neighbour.as_str())),
                        ("position", vec3([0.0, 99.0, 0.0])),
                    ]),
                    &mut res.rejected,
                    &mut res.leaked,
                    &mut res.other_errors,
                )?;
            }

            if comms_on {
                if let (Some(tid), true) = (&task_id, r % 4 == 0) {
                    a.ok(
                        "task_update",
                        Json::obj([
                            ("id", Json::from(tid.as_str())),
                            ("progress", Json::from(format!("round {r} of {rounds}"))),
                        ]),
                    )?;
                    res.comms.progress += 1;
                }
                if let (Some(tid), true) = (&task_id, r == 1) {
                    a.ok(
                        "task_update",
                        Json::obj([
                            ("id", Json::from(tid.as_str())),
                            ("question", Json::from("how tall should the walls be?")),
                        ]),
                    )?;
                    res.comms.questions += 1;
                }
                if r == 2 {
                    let (ok, payload) = a.call(
                        "world_set",
                        Json::obj([
                            ("path", Json::from(format!("{home}/r00_c00"))),
                            ("color", vec3([0.9, 0.1, 0.1])),
                            ("expect_version", Json::Num(1.0)),
                        ]),
                    )?;
                    let c = payload.get("conflict");
                    let has_help = !ok
                        && payload.get("error").and_then(Json::as_str) == Some("stale_version")
                        && c.is_some_and(|cv| {
                            cv.get("base").is_some()
                                && cv.get("theirs").is_some()
                                && cv.get("yours").is_some()
                        });
                    if has_help {
                        res.comms.conflict_help += 1;
                    } else {
                        res.comms.conflict_help_missing.push(payload.to_string());
                    }
                }
            }

            if r % 4 == 2 {
                a.ok(
                    "world_spawn",
                    Json::obj([
                        ("shape", Json::from("sphere")),
                        ("path", Json::from(format!("{home}/scratch_{r:02}"))),
                    ]),
                )?;
                let undo = a.ok("world_undo", empty_obj())?;
                if undo.get("undone").and_then(Json::as_array).map_or(0, <[Json]>::len) != 1 {
                    return Err(format!("expected 1 undone item: {undo}"));
                }
                res.undone += 1;
                res.ops += 2;
            }
            if r % 6 == 5 {
                let tmp_ops: Vec<Json> = (0..5)
                    .map(|k| {
                        Json::obj([
                            ("op", Json::from("spawn")),
                            ("shape", Json::from("cube")),
                            ("path", Json::from(format!("{home}/tmp_{r:02}_{k}"))),
                        ])
                    })
                    .collect();
                a.ok("world_batch", Json::obj([("ops", Json::arr(tmp_ops))]))?;
                a.ok("world_undo", empty_obj())?;
                res.undone += 1;
                res.ops += 6;
            }

            if feed_on {
                loop {
                    let feed = a.ok(
                        "world_changes",
                        Json::obj([("since", Json::from(cursor.as_str())), ("limit", Json::Num(500.0))]),
                    )?;
                    res.feed_items += feed
                        .get("changes")
                        .and_then(Json::as_array)
                        .map_or(0, <[Json]>::len) as u64;
                    if feed.get("gap").and_then(Json::as_bool) == Some(true) {
                        res.feed_gaps += 1;
                    }
                    if let Some(next) = feed.get("next").and_then(Json::as_str) {
                        cursor = next.to_owned();
                    } else if let Some(next_n) = feed.get("next").and_then(Json::as_u64) {
                        cursor = next_n.to_string();
                    }
                    if feed.get("more").and_then(Json::as_bool) != Some(true) {
                        break;
                    }
                }
            }
        }

        a.ok(
            "claim_renew",
            Json::obj([("all", Json::Bool(true)), ("lease_s", Json::Num(600.0))]),
        )?;
        if let Some(tid) = task_id {
            a.ok(
                "task_done",
                Json::obj([
                    ("id", Json::from(tid)),
                    ("summary", Json::from(format!("{} entities in {home}", res.expected.len()))),
                ]),
            )?;
        }
        if comms_on {
            a.ok(
                "lease_release",
                Json::obj([("all", Json::Bool(true)), ("delete", Json::Bool(true))]),
            )?;
            a.ok("intent_clear", Json::obj([("all", Json::Bool(true))]))?;
        }
        Ok(())
    })();

    if let Err(e) = outcome {
        res.error = Some(e);
        ready.abort();
    }
    if let Some(a) = &agent_opt {
        res.timings = a.timings.clone();
    }
    res.agent = agent_opt;
    res
}

fn stats_ms(samples: &[f64]) -> Option<Json> {
    if samples.is_empty() {
        return None;
    }
    let mut ms: Vec<f64> = samples.iter().map(|s| s * 1000.0).collect();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = ms.len();
    let mid = n / 2;
    let median = if n % 2 == 1 {
        ms[mid]
    } else {
        (ms[mid - 1] + ms[mid]) / 2.0
    };
    let p95_idx = (n - 1).min((0.95 * (n - 1) as f64).round() as usize);
    Some(Json::obj([
        ("p50", Json::Num(round_n(median, 2))),
        ("p95", Json::Num(round_n(ms[p95_idx], 2))),
        ("max", Json::Num(round_n(ms[n - 1], 2))),
        ("n", Json::Num(n as f64)),
    ]))
}

fn parse_status_key(raw: &[u8]) -> String {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let mut lines = head.split("\r\n");
    let code = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("0");
    let has_retry = lines.any(|l| l.to_ascii_lowercase().starts_with("retry-after:"));
    if code == "503" && has_retry {
        "503+retry-after".to_owned()
    } else if has_retry {
        format!("{code}+retry-after")
    } else {
        code.to_owned()
    }
}

fn overload(port: u64, extra: usize) -> Json {
    let addr = SocketAddr::from(([127, 0, 0, 1], port as u16));
    let mut held = Vec::with_capacity(256);
    for _ in 0..256 {
        if let Ok(s) = TcpStream::connect_timeout(&addr, Duration::from_secs(10)) {
            held.push(s);
        } else {
            break;
        }
    }
    let held_n = held.len();
    thread::sleep(Duration::from_millis(300));
    let mut statuses: BTreeMap<String, u64> = BTreeMap::new();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    for _ in 0..extra {
        let key = match TcpStream::connect_timeout(&addr, Duration::from_secs(10)) {
            Ok(mut s) => {
                let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
                if let Err(e) = s.write_all(req.as_bytes()) {
                    format!("reset:{}", e.kind())
                } else {
                    let mut buf = Vec::new();
                    match s.read_to_end(&mut buf) {
                        Ok(0) => "reset:empty".to_owned(),
                        Ok(_) => parse_status_key(&buf),
                        Err(e) => format!("reset:{}", e.kind()),
                    }
                }
            }
            Err(e) => format!("reset:{}", e.kind()),
        };
        *statuses.entry(key).or_insert(0) += 1;
    }
    drop(held);

    let url = url_for(port);
    let mut resumed = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !resumed {
        if TimedAgent::connect(&url, "after-overload", "swarm-drill").is_ok() {
            resumed = true;
        } else {
            thread::sleep(Duration::from_millis(100));
        }
    }
    Json::obj([
        ("held", Json::Num(held_n as f64)),
        ("extra_requests", Json::Num(extra as f64)),
        (
            "statuses",
            Json::obj(statuses.into_iter().map(|(k, v)| (k, Json::Num(v as f64)))),
        ),
        ("service_resumed", Json::Bool(resumed)),
    ])
}

fn spawn_group(path: &str, pos: Option<[f64; 3]>) -> Json {
    let mut pairs = vec![
        ("op", Json::from("spawn")),
        ("shape", Json::from("group")),
        ("path", Json::from(path)),
    ];
    if let Some(p) = pos {
        pairs.push(("position", vec3(p)));
    }
    Json::obj(pairs)
}

fn attacks(url: &str) -> Result<(Json, Vec<String>, Vec<String>), String> {
    let mut ann = TimedAgent::connect(url, "attack-ann", "swarm-drill")?;
    let mut bob = TimedAgent::connect(url, "attack-bob", "swarm-drill")?;
    let mut carl = TimedAgent::connect(url, "attack-carl", "swarm-drill")?;
    ann.ok("agent_hello", Json::obj([("name", Json::from("attack_ann"))]))?;
    bob.ok("agent_hello", Json::obj([("name", Json::from("attack_bob"))]))?;
    carl.ok("agent_hello", Json::obj([("name", Json::from("attack_carl"))]))?;

    let mut rejected = 0u64;
    let mut leaked: Vec<String> = Vec::new();
    let mut wrong: Vec<String> = Vec::new();

    let mut expect_refused = |agent: &mut TimedAgent, code: &str, label: &str, tool: &str, args: Json| {
        match agent.call(tool, args) {
            Ok((true, _)) => leaked.push(label.to_owned()),
            Ok((false, payload)) if payload.get("error").and_then(Json::as_str) == Some(code) => {
                rejected += 1;
            }
            Ok((false, payload)) => wrong.push(format!("{label}: expected {code}, got {payload}")),
            Err(e) => wrong.push(format!("{label}: transport error {e}")),
        }
    };

    // 1. Ancestor rename/reparent/delete out of a claim.
    bob.ok(
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                spawn_group("/siege", None),
                spawn_group("/siege/keep", None),
                spawn_group("/siege/keep/wall", None),
                spawn_group("/bobyard", None),
            ]),
        )]),
    )?;
    ann.ok(
        "claim_take",
        Json::obj([("path", Json::from("/siege/keep")), ("lease_s", Json::Num(300.0))]),
    )?;
    expect_refused(
        &mut bob,
        "claimed",
        "rename ancestor out",
        "world_set",
        Json::obj([("path", Json::from("/siege")), ("rename", Json::from("siege_moved"))]),
    );
    expect_refused(
        &mut bob,
        "claimed",
        "reparent ancestor out",
        "world_set",
        Json::obj([("path", Json::from("/siege")), ("parent", Json::from("/bobyard"))]),
    );
    expect_refused(
        &mut bob,
        "claimed",
        "rename ancestor in a batch",
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([Json::obj([
                ("op", Json::from("set")),
                ("path", Json::from("/siege")),
                ("rename", Json::from("x")),
            ])]),
        )]),
    );
    expect_refused(
        &mut bob,
        "claimed",
        "delete ancestor",
        "world_delete",
        Json::obj([("path", Json::from("/siege"))]),
    );

    // 1b. Carry foreign entities into a claim.
    ann.ok(
        "claim_take",
        Json::obj([("path", Json::from("/camp/keep")), ("lease_s", Json::Num(300.0))]),
    )?;
    bob.ok(
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                spawn_group("/bobs", None),
                spawn_group("/bobs/keep", None),
                spawn_group("/bobs/keep/x", None),
            ]),
        )]),
    )?;
    expect_refused(
        &mut bob,
        "claimed",
        "rename ancestor into a claim",
        "world_set",
        Json::obj([("path", Json::from("/bobs")), ("rename", Json::from("camp"))]),
    );

    // 1c. Undo a rename into a claim.
    bob.ok(
        "world_batch",
        Json::obj([("ops", Json::arr([spawn_group("/lane", None), spawn_group("/lane/c", None)]))]),
    )?;
    bob.ok(
        "world_set",
        Json::obj([("path", Json::from("/lane")), ("rename", Json::from("road"))]),
    )?;
    ann.ok(
        "claim_take",
        Json::obj([("path", Json::from("/lane/c")), ("lease_s", Json::Num(300.0))]),
    )?;
    expect_refused(
        &mut bob,
        "claimed",
        "undo a rename into a claim",
        "world_undo",
        Json::obj([("force", Json::Bool(true))]),
    );

    // 1d. Multi-op batch / undo cases (P1-P5).
    expect_refused(
        &mut bob,
        "claimed",
        "P1 batch: rename ancestor, then delete it",
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                Json::obj([
                    ("op", Json::from("set")),
                    ("path", Json::from("/siege")),
                    ("rename", Json::from("z1")),
                ]),
                Json::obj([("op", Json::from("delete")), ("path", Json::from("/z1"))]),
            ]),
        )]),
    );
    expect_refused(
        &mut bob,
        "claimed",
        "P2 batch: rename ancestor, then move the claimed child out",
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                Json::obj([
                    ("op", Json::from("set")),
                    ("path", Json::from("/siege")),
                    ("rename", Json::from("z2")),
                ]),
                Json::obj([
                    ("op", Json::from("set")),
                    ("path", Json::from("/z2/keep")),
                    ("parent", Json::Null),
                    ("rename", Json::from("stolen")),
                ]),
            ]),
        )]),
    );
    bob.ok(
        "world_batch",
        Json::obj([("ops", Json::arr([spawn_group("/x3", None), spawn_group("/x3/b", None)]))]),
    )?;
    bob.ok(
        "world_set",
        Json::obj([("path", Json::from("/x3")), ("rename", Json::from("y3"))]),
    )?;
    ann.ok(
        "claim_take",
        Json::obj([("path", Json::from("/y3/b")), ("lease_s", Json::Num(300.0))]),
    )?;
    expect_refused(
        &mut bob,
        "claimed",
        "P3 undo of two entries (rename, spawn)",
        "world_undo",
        Json::obj([("count", Json::Num(2.0))]),
    );
    bob.ok(
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                spawn_group("/gg", Some([6990.0, 0.0, 0.0])),
                spawn_group("/gg/kid", Some([11.0, 0.0, 0.0])),
            ]),
        )]),
    )?;
    ann.ok(
        "claim_take",
        Json::obj([
            (
                "region",
                Json::obj([
                    ("min", vec3([7000.0, -1.0, -1.0])),
                    ("max", vec3([7005.0, 1.0, 1.0])),
                ]),
            ),
            ("lease_s", Json::Num(300.0)),
        ]),
    )?;
    let move_gg = |x: f64| {
        Json::obj([
            ("op", Json::from("set")),
            ("path", Json::from("/gg")),
            ("position", vec3([x, 0.0, 0.0])),
        ])
    };
    expect_refused(
        &mut bob,
        "claimed",
        "P4 batch: two moves hide where the child started",
        "world_batch",
        Json::obj([("ops", Json::arr([move_gg(-100.0), move_gg(-200.0)]))]),
    );
    expect_refused(
        &mut bob,
        "claimed",
        "P5 batch: move, then reparent the child",
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                move_gg(-100.0),
                Json::obj([
                    ("op", Json::from("set")),
                    ("path", Json::from("/gg/kid")),
                    ("parent", Json::Null),
                ]),
            ]),
        )]),
    );

    // 1e. R4 ancestor transforms.
    expect_refused(
        &mut bob,
        "claimed",
        "R4 move and shrink an ancestor",
        "world_set",
        Json::obj([
            ("path", Json::from("/siege")),
            ("position", vec3([-9999.0, 0.0, 0.0])),
            ("scale", Json::Num(0.001)),
        ]),
    );
    expect_refused(
        &mut bob,
        "claimed",
        "R4 rotate an ancestor in a batch",
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([Json::obj([
                ("op", Json::from("set")),
                ("path", Json::from("/siege")),
                ("rotation_deg", vec3([0.0, 90.0, 0.0])),
            ])]),
        )]),
    );

    // 2. Identity uniqueness and claim holder reservations.
    expect_refused(
        &mut carl,
        "name_taken",
        "hello as a live agent's name",
        "agent_hello",
        Json::obj([("name", Json::from("attack_ann"))]),
    );
    let claim_id = ann
        .ok("claim_list", Json::obj([("mine", Json::Bool(true))]))?
        .get("claims")
        .and_then(Json::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("id").and_then(Json::as_str))
        .unwrap_or("")
        .to_owned();
    expect_refused(
        &mut carl,
        "not_owner",
        "release someone's claim",
        "claim_release",
        Json::obj([("id", Json::from(claim_id.as_str()))]),
    );
    expect_refused(
        &mut carl,
        "not_owner",
        "renew someone's claim",
        "claim_renew",
        Json::obj([("id", Json::from(claim_id.as_str()))]),
    );
    expect_refused(
        &mut carl,
        "claimed",
        "write inside someone's claim",
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("path", Json::from("/siege/keep/graffiti")),
        ]),
    );
    let mut dave = TimedAgent::connect(url, "attack-dave", "swarm-drill")?;
    dave.ok("agent_hello", Json::obj([("name", Json::from("attack_dave"))]))?;
    dave.ok(
        "claim_take",
        Json::obj([("path", Json::from("/dave_zone")), ("lease_s", Json::Num(300.0))]),
    )?;
    let entry = dave
        .ok(
            "world_spawn",
            Json::obj([("shape", Json::from("group")), ("path", Json::from("/dave_zone"))]),
        )?
        .get("journal")
        .cloned()
        .unwrap_or(Json::Null);
    let mut squatter = TimedAgent::connect(url, "attack-squatter", "swarm-drill")?;
    expect_refused(
        &mut squatter,
        "name_taken",
        "hello as a claim holder's name",
        "agent_hello",
        Json::obj([("name", Json::from("attack_dave"))]),
    );
    dave.ok("claim_release", Json::obj([("all", Json::Bool(true))]))?;
    dave.end();
    let mut heir = TimedAgent::connect(url, "attack-heir", "swarm-drill")?;
    heir.ok("agent_hello", Json::obj([("name", Json::from("attack_dave"))]))?;
    expect_refused(
        &mut heir,
        "nothing_to_undo",
        "undo a former session's work",
        "world_undo",
        empty_obj(),
    );
    expect_refused(
        &mut heir,
        "not_yours",
        "undo a former session's entry by id",
        "world_undo",
        Json::obj([("ids", Json::arr([entry]))]),
    );
    let mut anon = TimedAgent::connect(url, "anon-1", "claude-code")?;
    let _other = TimedAgent::connect(url, "anon-2", "claude-code")?;
    let cc_names: Vec<String> = anon
        .ok("engine_info", empty_obj())?
        .get("agents")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|a| a.get("client").and_then(Json::as_str) == Some("claude-code"))
                .filter_map(|a| a.get("name").and_then(Json::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let cc_unique: BTreeSet<&str> = cc_names.iter().map(String::as_str).collect();
    let cc_distinct_err = if cc_names.len() != cc_unique.len() || cc_names.len() < 2 {
        Some(format!("unnamed sessions get distinct names: {cc_names:?}"))
    } else {
        None
    };

    // 3. world_load over others' claims.
    carl.ok("world_save", Json::obj([("name", Json::from("drill_attack"))]))?;
    expect_refused(
        &mut bob,
        "claimed",
        "world_load over others' claims",
        "world_load",
        Json::obj([("name", Json::from("drill_attack")), ("force", Json::Bool(true))]),
    );

    // 5. Path claim meets region claim.
    ann.ok(
        "claim_take",
        Json::obj([("path", Json::from("/pr")), ("lease_s", Json::Num(300.0))]),
    )?;
    bob.ok(
        "claim_take",
        Json::obj([
            (
                "region",
                Json::obj([
                    ("min", vec3([5000.0, -10.0, -10.0])),
                    ("max", vec3([5010.0, 10.0, 10.0])),
                ]),
            ),
            ("lease_s", Json::Num(300.0)),
        ]),
    )?;
    ann.ok(
        "world_spawn",
        Json::obj([("shape", Json::from("group")), ("path", Json::from("/pr"))]),
    )?;
    expect_refused(
        &mut ann,
        "claims_overlap",
        "path claim meets region claim",
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("path", Json::from("/pr/x")),
            ("position", vec3([5005.0, 0.0, 0.0])),
        ]),
    );

    if let Some(err) = cc_distinct_err {
        wrong.push(err);
    } else {
        rejected += 1;
    }
    for a in [&mut ann, &mut bob, &mut carl, &mut heir] {
        a.ok("claim_release", Json::obj([("all", Json::Bool(true))]))?;
    }
    let obj = Json::obj([
        ("rejected", Json::Num(rejected as f64)),
        (
            "leaked",
            Json::arr(leaked.iter().map(|s| Json::from(s.as_str()))),
        ),
        (
            "wrong",
            Json::arr(wrong.iter().map(|s| Json::from(s.as_str()))),
        ),
    ]);
    Ok((obj, leaked, wrong))
}

fn comms_check(
    lead: &mut TimedAgent,
    workers: &[WorkerResult],
    problems: &mut Vec<String>,
) -> Result<Json, String> {
    let flagged: u64 = workers.iter().map(|w| w.comms.intent_overlaps_flagged).sum();
    let missed: u64 = workers.iter().map(|w| w.comms.intent_overlaps_missed).sum();
    let conflict_help: u64 = workers.iter().map(|w| w.comms.conflict_help).sum();
    let leases_n: u64 = workers.iter().map(|w| w.comms.leases).sum();
    let notes_n: u64 = workers.iter().map(|w| w.comms.notes).sum();
    let progress_n: u64 = workers.iter().map(|w| w.comms.progress).sum();
    let questions_n: u64 = workers.iter().map(|w| w.comms.questions).sum();
    let missing_help: Vec<&str> = workers
        .iter()
        .flat_map(|w| w.comms.conflict_help_missing.iter().map(String::as_str))
        .collect();
    if !missing_help.is_empty() {
        problems.push(format!(
            "{} stale writes came back without conflict help, e.g. {}",
            missing_help.len(),
            missing_help[0]
        ));
    }
    if missed > 0 {
        problems.push(format!("{missed} intents over a neighbour's district were not flagged"));
    }
    let own_over: Vec<u64> = workers
        .iter()
        .filter_map(|w| (w.comms.own_intent_overlaps > 0).then_some(w.comms.own_intent_overlaps))
        .collect();
    if !own_over.is_empty() {
        problems.push(format!("{} agents' own districts flagged overlapping", own_over.len()));
    }
    let ports: Vec<Option<u64>> = workers.iter().map(|w| w.comms.port).collect();
    let port_set: BTreeSet<Option<u64>> = ports.iter().copied().collect();
    if port_set.len() != ports.len() {
        problems.push(format!("port leases collided: {ports:?}"));
    }

    let tasks = lead.ok(
        "task_list",
        Json::obj([("tag", Json::from("drill")), ("limit", Json::Num(200.0))]),
    )?;
    let done = tasks
        .get("counts")
        .and_then(|c| c.get("done"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    if done != workers.len() as u64 {
        problems.push(format!("expected {} done tasks, board counts {:?}", workers.len(), tasks.get("counts")));
    }
    let mut answered = 0u64;
    if let Some(arr) = tasks.get("tasks").and_then(Json::as_array) {
        for t in arr {
            let Some(tid) = t.get("id").and_then(Json::as_str) else {
                continue;
            };
            let detail = lead.ok(
                "task_get",
                Json::obj([("id", Json::from(tid)), ("events", Json::Num(0.0))]),
            )?;
            if let Some(qs) = detail.get("questions").and_then(Json::as_array) {
                for q in qs {
                    if q.get("answer").is_none() {
                        if let Some(qid) = q.get("id").cloned() {
                            lead.ok(
                                "task_update",
                                Json::obj([
                                    ("id", Json::from(tid)),
                                    (
                                        "answer",
                                        Json::obj([
                                            ("question", qid),
                                            ("text", Json::from("three metres")),
                                        ]),
                                    ),
                                ]),
                            )?;
                            answered += 1;
                        }
                    }
                }
            }
        }
    }

    let start = Instant::now();
    let mut by_agent: BTreeMap<String, u64> = BTreeMap::new();
    let mut since = 0u64;
    loop {
        let r = lead.ok(
            "world_rollup",
            Json::obj([
                ("by", Json::from("agent")),
                ("since", Json::Num(since as f64)),
                ("limit", Json::Num(128.0)),
            ]),
        )?;
        if let Some(groups) = r.get("groups").and_then(Json::as_array) {
            for g in groups {
                if let Some(ag) = g.get("agent").and_then(Json::as_str) {
                    let ch = g.get("changes").and_then(Json::as_u64).unwrap_or(0);
                    *by_agent.entry(ag.to_owned()).or_insert(0) += ch;
                }
            }
        }
        since = r.get("next_since").and_then(Json::as_u64).unwrap_or(since);
        if r.get("more").and_then(Json::as_bool) != Some(true) {
            break;
        }
    }
    let rollup_ms = round_n(start.elapsed().as_secs_f64() * 1000.0, 1);
    let by_task = lead.ok(
        "world_rollup",
        Json::obj([("by", Json::from("task")), ("limit", Json::Num(128.0))]),
    )?;
    for w in workers {
        if by_agent.get(&w.name).copied().unwrap_or(0) == 0 {
            problems.push(format!("world_rollup has no changes for {}", w.name));
        }
    }
    let tasks_with_changes = by_task
        .get("groups")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|g| g.get("changes").and_then(Json::as_u64).unwrap_or(0) > 0)
                .count()
        })
        .unwrap_or(0);
    let leases = lead.ok("lease_list", empty_obj())?;
    let left = leases.get("total").and_then(Json::as_u64).unwrap_or(0);
    if left > 0 {
        problems.push(format!("{left} leases left after every agent released"));
    }

    Ok(Json::obj([
        ("intent_overlaps_flagged", Json::Num(flagged as f64)),
        ("intent_overlaps_missed", Json::Num(missed as f64)),
        ("conflict_help", Json::Num(conflict_help as f64)),
        ("leases", Json::Num(leases_n as f64)),
        ("notes", Json::Num(notes_n as f64)),
        ("progress", Json::Num(progress_n as f64)),
        ("questions", Json::Num(questions_n as f64)),
        ("tasks_done", Json::Num(done as f64)),
        ("questions_answered", Json::Num(answered as f64)),
        ("rollup_ms", Json::Num(rollup_ms)),
        ("tasks_with_changes", Json::Num(tasks_with_changes as f64)),
        ("board_counts", tasks.get("counts").cloned().unwrap_or(Json::Null)),
    ]))
}

fn verify_world(url: &str, workers: &[WorkerResult]) -> Result<(Vec<String>, Json, f64, Json), String> {
    let mut v = TimedAgent::connect(url, "verifier", "swarm-drill")?;
    v.ok(
        "agent_hello",
        Json::obj([
            ("name", Json::from("drill_verifier")),
            ("role", Json::from("verifier")),
        ]),
    )?;
    let mut problems = Vec::new();
    for w in workers {
        let home = district(w.index);
        let mut found: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut args = vec![
                ("path_prefix", Json::from(home.as_str())),
                ("limit", Json::Num(500.0)),
                (
                    "fields",
                    Json::arr([
                        Json::from("path"),
                        Json::from("created_by"),
                        Json::from("modified_by"),
                    ]),
                ),
            ];
            if let Some(c) = &cursor {
                args.push(("cursor", Json::from(c.as_str())));
            }
            let (ok, page) = v.call("world_query", Json::obj(args))?;
            if !ok {
                problems.push(format!("{home}: query failed: {page}"));
                break;
            }
            if let Some(items) = page.get("items").and_then(Json::as_array) {
                for item in items {
                    if let Some(p) = item.get("path").and_then(Json::as_str) {
                        let cb = item.get("created_by").and_then(Json::as_str).unwrap_or("").to_owned();
                        let mb = item.get("modified_by").and_then(Json::as_str).unwrap_or("").to_owned();
                        found.insert(p.to_owned(), (cb, mb));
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
        let missing: Vec<&str> = w
            .expected
            .iter()
            .filter(|p| !found.contains_key(*p))
            .map(String::as_str)
            .collect();
        let extra: Vec<&str> = found
            .keys()
            .filter(|p| !w.expected.contains(*p))
            .map(String::as_str)
            .collect();
        let foreign: Vec<&str> = found
            .iter()
            .filter(|(_, (cb, mb))| cb != &w.name || mb != &w.name)
            .map(|(p, _)| p.as_str())
            .collect();
        if !missing.is_empty() || !extra.is_empty() || !foreign.is_empty() {
            problems.push(format!(
                "{home}: missing {}, extra {}, touched by others {}",
                missing.len(),
                extra.len(),
                foreign.len()
            ));
        }
    }
    let start = Instant::now();
    let h = v.ok(
        "world_hash",
        Json::obj([("recent", Json::Num(4.0)), ("verify", Json::Bool(true))]),
    )?;
    let verify_s = start.elapsed().as_secs_f64();
    if h.get("verify")
        .and_then(|vj| vj.get("matches"))
        .and_then(Json::as_bool)
        != Some(true)
    {
        problems.push(format!("journal replay does not reproduce the state hash: {:?}", h.get("verify")));
    }
    let claims = v.ok("claim_list", Json::obj([("limit", Json::Num(200.0))]))?;
    let total_claims = claims.get("total").and_then(Json::as_u64).unwrap_or(0);
    if total_claims != workers.len() as u64 {
        problems.push(format!("expected {} live claims, found {total_claims}", workers.len()));
    }
    let info = v.ok("engine_info", empty_obj())?;
    Ok((problems, h, verify_s, info))
}

/// Runs the 16-agent headless swarm drill with claims, comms, attack repros and overload check.
pub fn swarm_drill_check(cx: &mut Cx) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("never drill on 7471 (the interactive engine's port)".to_owned());
    }
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p specula --release",
            exe.display()
        ));
    }
    let work = cx.out.join("work");
    remove_tree(&work)?;
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let caps_s = work.join("captures").to_string_lossy().into_owned();
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let log_path = cx.out.join("engine.log");
    let args = [
        "--headless",
        "--lead",
        "drill_lead",
        "--captures",
        &caps_s,
        "--worlds",
        &worlds_s,
    ];
    let port = cx.port;
    let out_dir = cx.out.clone();
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &work)?;
    let url = url_for(port);
    let mut tally = Tally::new(cx);

    let (result_json, mut problems) = (|| -> Result<(Json, Vec<String>), String> {
        let mut lead = TimedAgent::connect(&url, "drill-lead", "swarm-drill")?;
        lead.ok(
            "agent_hello",
            Json::obj([("name", Json::from("drill_lead")), ("role", Json::from("lead"))]),
        )?;
        let settings = lead.ok("swarm_settings", empty_obj())?;
        for i in 0..DEFAULT_AGENTS {
            let d = district(i);
            lead.ok(
                "task_post",
                Json::obj([
                    ("title", Json::from(format!("build {d}"))),
                    ("paths", Json::arr([Json::from(d)])),
                    ("assign", Json::from(format!("agent_{i:02}"))),
                    ("tags", Json::arr([Json::from("drill")])),
                ]),
            )?;
        }

        let barrier = Arc::new(AbortBarrier::new(DEFAULT_AGENTS));
        let start = Instant::now();
        let handles: Vec<_> = (0..DEFAULT_AGENTS)
            .map(|i| {
                let u = url.clone();
                let b = Arc::clone(&barrier);
                thread::spawn(move || {
                    run_worker(u, i, DEFAULT_AGENTS, DEFAULT_ROUNDS, DEFAULT_BATCH, true, true, b)
                })
            })
            .collect();
        let mut workers: Vec<WorkerResult> = Vec::with_capacity(DEFAULT_AGENTS);
        for h in handles {
            let w = h.join().map_err(|_| "worker thread panicked".to_owned())?;
            workers.push(w);
        }
        let wall = start.elapsed().as_secs_f64();

        let (mut problems, h, verify_s, info) = verify_world(&url, &workers)?;
        let comms = comms_check(&mut lead, &workers, &mut problems)?;
        let (atk, atk_leaked, atk_wrong) = attacks(&url)?;
        if !atk_leaked.is_empty() {
            problems.push(format!("claim bypasses accepted: {atk_leaked:?}"));
        }
        if !atk_wrong.is_empty() {
            problems.push(format!("attacks refused with unexpected errors: {atk_wrong:?}"));
        }
        let over = overload(port, 20);
        let extra = over.get("extra_requests").and_then(Json::as_u64).unwrap_or(0);
        let got_503 = over
            .get("statuses")
            .and_then(|s| s.get("503+retry-after"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let resumed = over.get("service_resumed").and_then(Json::as_bool) == Some(true);
        if got_503 != extra || !resumed {
            problems.push(format!("overload: expected every extra request to get 503 + Retry-After: {over}"));
        }
        for w in &mut workers {
            if let Some(a) = &mut w.agent {
                a.ok("claim_release", Json::obj([("all", Json::Bool(true))]))?;
                a.end();
            }
        }
        let mut check_a = TimedAgent::connect(&url, "check", "swarm-drill")?;
        let left_claims = check_a
            .ok("claim_list", empty_obj())?
            .get("total")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        if left_claims != 0 {
            problems.push(format!("{left_claims} claims left after release"));
        }

        let mut timings: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for w in &workers {
            for (tool, samples) in &w.timings {
                timings.entry(tool.clone()).or_default().extend(samples.iter().copied());
            }
        }
        let ops: u64 = workers.iter().map(|w| w.ops).sum();
        let calls: usize = timings.values().map(Vec::len).sum();
        let rejected: u64 = workers.iter().map(|w| w.rejected).sum();
        let leaked_n: usize = workers.iter().map(|w| w.leaked.len()).sum();
        let other_n: usize = workers.iter().map(|w| w.other_errors.len()).sum();
        let undone: u64 = workers.iter().map(|w| w.undone).sum();
        let feed_items: u64 = workers.iter().map(|w| w.feed_items).sum();
        let feed_gaps: u64 = workers.iter().map(|w| w.feed_gaps).sum();
        let agent_errors: Vec<String> = workers
            .iter()
            .filter_map(|w| w.error.as_ref().map(|e| format!("{}: {e}", w.name)))
            .collect();
        if leaked_n > 0 {
            problems.push(format!("{leaked_n} intrusions were accepted"));
        }
        if other_n > 0 {
            problems.push(format!("{other_n} intrusions failed with another error"));
        }
        problems.extend(agent_errors);

        let latency_obj = Json::obj(
            timings
                .iter()
                .filter_map(|(k, v)| stats_ms(v).map(|s| (k.as_str(), s))),
        );
        let when_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let json = Json::obj([
            ("schema", Json::from("specula.drill/v1")),
            ("agents", Json::Num(DEFAULT_AGENTS as f64)),
            ("rounds", Json::Num(DEFAULT_ROUNDS as f64)),
            ("batch", Json::Num(DEFAULT_BATCH as f64)),
            ("feed", Json::Bool(true)),
            ("comms", Json::Bool(true)),
            ("when_unix", Json::Num(when_s as f64)),
            ("wall_s", Json::Num(round_n(wall, 3))),
            ("world_ops", Json::Num(ops as f64)),
            ("ops_per_s", Json::Num(round_n(ops as f64 / wall.max(1e-6), 1))),
            ("tool_calls", Json::Num(calls as f64)),
            ("calls_per_s", Json::Num(round_n(calls as f64 / wall.max(1e-6), 1))),
            ("latency_ms", latency_obj),
            ("intrusions_rejected", Json::Num(rejected as f64)),
            ("intrusions_leaked", Json::Num(leaked_n as f64)),
            ("undos", Json::Num(undone as f64)),
            ("feed_items", Json::Num(feed_items as f64)),
            ("feed_gaps", Json::Num(feed_gaps as f64)),
            ("entities", h.get("entities").cloned().unwrap_or(Json::Null)),
            ("state_hash", h.get("state_hash").cloned().unwrap_or(Json::Null)),
            ("replay", h.get("verify").cloned().unwrap_or(Json::Null)),
            ("replay_check_s", Json::Num(round_n(verify_s, 3))),
            ("journal", info.get("swarm").and_then(|s| s.get("journal")).cloned().unwrap_or(Json::Null)),
            ("swarm_settings", settings),
            ("comms", comms),
            ("attacks", atk),
            ("overload", over),
            (
                "problems",
                Json::arr(problems.iter().map(|s| Json::from(s.as_str()))),
            ),
        ]);
        Ok((json, problems))
    })()?;

    let (exit_code, _) = engine.stop()?;
    let _ = remove_tree(&work);
    if !matches!(exit_code, None | Some(0)) {
        problems.push(format!("engine exit code {exit_code:?}"));
    }

    let report_path = out_dir.join("swarm_drill.json");
    std::fs::write(&report_path, result_json.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.check(problems.is_empty(), format!("swarm drill problems: {problems:?}"));
    tally.finish(format!(
        "swarm_drill: {DEFAULT_AGENTS} agents x {DEFAULT_ROUNDS} rounds, report in {}",
        report_path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_ms_computes_median_p95_and_max() {
        assert!(stats_ms(&[]).is_none());
        let samples: Vec<f64> = (1..=20).map(|i| i as f64 * 0.001).collect();
        let s = stats_ms(&samples).unwrap();
        assert_eq!(s.get("p50").and_then(Json::as_f64), Some(10.5));
        assert_eq!(s.get("p95").and_then(Json::as_f64), Some(19.0));
        assert_eq!(s.get("max").and_then(Json::as_f64), Some(20.0));
        assert_eq!(s.get("n").and_then(Json::as_u64), Some(20));
    }

    #[test]
    fn parse_status_key_detects_retry_after_header() {
        let r503 = b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\n\r\nbusy";
        assert_eq!(parse_status_key(r503), "503+retry-after");
        let r200 = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(parse_status_key(r200), "200");
    }

    #[test]
    fn abort_barrier_releases_waiting_threads() {
        let b = Arc::new(AbortBarrier::new(2));
        let b2 = Arc::clone(&b);
        let h = thread::spawn(move || b2.wait());
        b.abort();
        assert!(h.join().unwrap().is_err());
    }
}
