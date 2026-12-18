//! `tracing_check`: live check of built-in tracing (`docs/design/TRACE.md`) and the debugger role
//! (`docs/design/DEBUGGER.md`) in Sepulcra, ported from `scripts/trace_check.py`.
//!
//! Covers six parts:
//! 1. `swarm` — two builders, a lead, and a scripted debugger agent reconstruct calls via
//!    `trace_call`, inspect `world_history`, trigger & resolve `engine.stall` and `write.refused`
//!    incidents within the 20-call budget;
//! 2. `security` — another agent cannot read resume tokens or string arguments from `trace_call`,
//!    `trace_query`, `trace_incidents`, trace files, or `engine.log`;
//! 3. `journal` — 16 concurrent agents writing 100 `world_set`s each all see their journal entry in
//!    `trace_call`;
//! 4. `replay` — idle replay of a 12k-entity journal runs in budgeted steps without stalling calls;
//! 5. `crash` — a deliberate panic in `games/ambulo` (restored byte-for-byte via [`RestoreFile`])
//!    produces `module.disabled` and a `trace_crash` report after restart;
//! 6. `determinism` — seeded run with tracing at `trace` vs `off` produces the exact same
//!    `state_hash` and verified journal replay.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, ProcEngine, RestoreFile, Tally};
use super::{at, text, Cx};
use crate::run::root;

const PANIC_MARK: &str = "// trace_check: deliberate panic";

/// Injects a deliberate panic into `games/ambulo`'s `tick()` while preserving original line ends.
pub fn inject_panic(original: &[u8]) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(original).map_err(|e| format!("ambulo utf8: {e}"))?;
    let lf_anchor = "    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {\n";
    let crlf_anchor = "    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {\r\n";
    let (anchor, nl) = if text.contains(lf_anchor) {
        (lf_anchor, "\n")
    } else if text.contains(crlf_anchor) {
        (crlf_anchor, "\r\n")
    } else {
        return Err("ambulo's tick not found (its source changed?)".to_owned());
    };
    let inject = format!(
        "{anchor}        {PANIC_MARK}{nl}        if cx.tick() > 0 {{ panic!(\"trace_check: a deliberate module panic\"); }}{nl}"
    );
    Ok(text.replacen(anchor, &inject, 1).into_bytes())
}

/// Parses `"<tool> held the engine thread <ms> ms"` out of an incident summary.
pub fn full_ms(inc: &Json) -> f64 {
    let Some(summary) = inc.get("summary").and_then(Json::as_str) else {
        return 0.0;
    };
    summary
        .split(" held the engine thread ")
        .nth(1)
        .and_then(|rest| rest.split(" ms").next())
        .and_then(|num| num.parse().ok())
        .unwrap_or(0.0)
}

/// Walks a `trace_call` tree breadth/depth-first checking whether any node matches `code`.
pub fn tree_has_code(nodes: &[Json], code: &str) -> bool {
    for n in nodes {
        if n.get("code").and_then(Json::as_str) == Some(code) {
            return true;
        }
        if let Some(children) = n.get("children").and_then(Json::as_array) {
            if tree_has_code(children, code) {
                return true;
            }
        }
    }
    false
}

fn wait_for<T>(timeout: Duration, every: Duration, mut f: impl FnMut() -> Result<Option<T>, String>) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = f()? {
            return Ok(Some(v));
        }
        std::thread::sleep(every);
    }
    Ok(None)
}

struct EnginePaths {
    captures: String,
    trace: String,
    worlds: String,
    saves: String,
}

impl EnginePaths {
    fn new(out: &Path, sub: &str) -> EnginePaths {
        EnginePaths {
            captures: out.join(sub).join("captures").to_string_lossy().into_owned(),
            trace: out.join("trace").to_string_lossy().into_owned(),
            worlds: out.join(sub).join("worlds").to_string_lossy().into_owned(),
            saves: out.join(sub).join("saves").to_string_lossy().into_owned(),
        }
    }

    fn base_args(&self) -> Vec<&str> {
        vec![
            "--headless",
            "--captures",
            &self.captures,
            "--trace",
            &self.trace,
            "--worlds",
            &self.worlds,
            "--saves",
            &self.saves,
        ]
    }
}

struct Debugger {
    mcp: super::mcp::Mcp,
    calls: usize,
    handled: Vec<(u64, Option<u64>, Option<String>, usize)>,
}

impl Debugger {
    fn tool(&mut self, name: &str, args: Json) -> Result<Json, String> {
        self.calls += 1;
        self.mcp.json(name, args)
    }

    fn active(&mut self, code: &str) -> Result<Vec<Json>, String> {
        let out = self.tool("trace_incidents", Json::obj([("code", Json::from(code))]))?;
        Ok(out
            .get("incidents")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default())
    }

    fn triage(
        &mut self,
        incident: &Json,
        critique_text: &str,
        metric: Option<Json>,
    ) -> Result<(Option<u64>, Json, Json), String> {
        let start = self.calls;
        let iid = incident.get("id").and_then(Json::as_u64).unwrap_or(0);
        let code = text(incident, "code").unwrap_or("");
        let _ = self.tool(
            "trace_incident",
            Json::obj([
                ("id", Json::Num(iid as f64)),
                ("action", Json::from("ack")),
                ("note", Json::from("debugger: looking")),
            ]),
        )?;
        let full = self.tool(
            "trace_incident",
            Json::obj([
                ("id", Json::Num(iid as f64)),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        let calls = full.get("calls").and_then(Json::as_array).unwrap_or(&[]);
        let tree = if let Some(last_call) = calls.last() {
            self.tool("trace_call", Json::obj([("call", last_call.clone())]))?
        } else {
            Json::obj([] as [(&str, Json); 0])
        };
        let evidence = full
            .get("evidence")
            .cloned()
            .unwrap_or_else(|| Json::obj([] as [(&str, Json); 0]));
        let owner = full
            .get("agents")
            .and_then(Json::as_array)
            .and_then(|a| a.last())
            .and_then(Json::as_str)
            .map(str::to_owned);
        let ev_str: String = evidence.to_string().chars().take(600).collect();
        let calls_str = Json::Arr(calls.to_vec()).to_string();
        let txt = format!(
            "[incident {iid} {code}] {critique_text} Evidence: {ev_str}. Calls: {calls_str}. Fix owner: {}.",
            owner.as_deref().unwrap_or("unknown")
        );
        let severity = if text(incident, "level") == Some("error") {
            "error"
        } else {
            "warning"
        };
        let mut item = vec![
            ("text", Json::from(txt.as_str())),
            ("severity", Json::from(severity)),
            ("source", Json::from("debugger")),
        ];
        if let Some(m) = metric {
            item.push(("metric", m));
        }
        let added = self.tool("critique_add", Json::obj([("items", Json::arr([Json::obj(item)]))]))?;
        let cid = at(&added, "added.0").and_then(Json::as_u64);
        if let Some(c) = cid {
            let _ = self.tool(
                "trace_incident",
                Json::obj([
                    ("id", Json::Num(iid as f64)),
                    ("action", Json::from("link")),
                    ("critique", Json::Num(c as f64)),
                    ("note", Json::from("filed")),
                ]),
            )?;
        }
        self.handled.push((iid, cid, owner, self.calls - start));
        Ok((cid, full, tree))
    }

    fn resolve(&mut self, iid: u64, critique: Option<u64>, note: &str) -> Result<(), String> {
        let _ = self.tool(
            "trace_incident",
            Json::obj([
                ("id", Json::Num(iid as f64)),
                ("action", Json::from("resolve")),
                ("note", Json::from(note)),
            ]),
        )?;
        if let Some(c) = critique {
            let _ = self.tool(
                "critique_update",
                Json::obj([
                    ("id", Json::Num(c as f64)),
                    ("action", Json::from("resolve")),
                    ("note", Json::from(note)),
                ]),
            )?;
        }
        Ok(())
    }
}

fn part_swarm(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("swarm, correlation and the debugger:");
    let paths = EnginePaths::new(out, "swarm");
    let mut args = paths.base_args();
    args.extend([
        "--lead",
        "trace-lead",
        "--reviewer",
        "debugger",
        "--",
        "--seed",
        "7",
        "--title",
        "off",
    ]);
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-swarm.log"), &args, &root())?;
    let mut tracked_ids = Vec::<(&'static str, u64)>::new();
    {
        let mut lead = eng.mcp("trace-lead")?;
        let mut ann = eng.mcp("trace-ann")?;
        let mut bob = eng.mcp("trace-bob")?;
        let dbg_mcp = eng.mcp("trace-debugger")?;
        lead.hello("trace-lead", "lead", None)?;
        ann.hello("ann", "builder", None)?;
        bob.hello("bob", "builder", None)?;
        let mut debugger = Debugger {
            mcp: dbg_mcp,
            calls: 0,
            handled: Vec::new(),
        };
        debugger.mcp.hello("debugger", "reviewer", None)?;

        for group in ["/trace_check", "/trace_check/ann", "/trace_check/bob"] {
            lead.json("world_spawn", Json::obj([("shape", Json::from("group")), ("path", Json::from(group))]))?;
        }
        ann.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("path", Json::from("/trace_check/ann/crate")),
                ("position", Json::arr([0.0, 0.5, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        bob.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sphere")),
                ("path", Json::from("/trace_check/bob/orb")),
                ("position", Json::arr([2.0, 0.5, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        bob.json("claim_take", Json::obj([("path", Json::from("/trace_check/bob"))]))?;
        ann.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/trace_check/ann/crate")),
                ("position", Json::arr([0.0, 1.0, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        let tree = ann.json("trace_call", Json::obj([] as [(&str, Json); 0]))?;
        let j_len = tree.get("journal").and_then(Json::as_array).map_or(0, <[Json]>::len);
        t.check(
            text(&tree, "call.tool") == Some("world_set") && j_len == 1,
            "ann's trace_call shows her world_set and its journal entry",
        );
        let hist = ann.json(
            "world_history",
            Json::obj([
                ("path_prefix", Json::from("/trace_check/ann/crate")),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        let has_call = hist
            .get("entries")
            .or_else(|| hist.get("items"))
            .and_then(Json::as_array)
            .is_some_and(|es| es.iter().any(|e| e.get("call").is_some()));
        t.check(has_call, "world_history shows the call on the entry");
        let (c_err, conflict) = ann.call_json(
            "world_set",
            Json::obj([
                ("path", Json::from("/trace_check/bob/orb")),
                ("position", Json::arr([5.0, 5.0, 5.0].into_iter().map(Json::Num))),
            ]),
        )?;
        t.check(
            c_err && text(&conflict, "error") == Some("claimed"),
            "ann's write to bob's claimed orb is refused (claimed)",
        );
        bob.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("path", Json::from("/trace_check/bob/wall")),
                ("position", Json::arr([3.0, 0.5, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        let btree = bob.json("trace_call", Json::obj([] as [(&str, Json); 0]))?;
        t.check(text(&btree, "call.agent") == Some("bob"), "bob reconstructs his own spawn");
        let (_, ps) = lead.call_json("play_state", Json::obj([] as [(&str, Json); 0]))?;
        t.check(ps.as_object().is_some(), "play_state answers as a traced game tool");
        ann.frame(Json::obj([("width", Json::Num(320.0)), ("height", Json::Num(240.0))]))?;
        let ftree = ann.json("trace_call", Json::obj([("response_format", Json::from("detailed"))]))?;
        t.check(text(&ftree, "call.tool") == Some("sight_frame"), "a capture is one traced call");

        let mut bad_path: Option<&'static str> = None;
        for p in ["/nav", "/project", "/lex", "/nav/trace_probe", "/project/trace_probe", "/lex/trace_probe"] {
            let shape = if p.matches('/').count() == 1 { "group" } else { "cube" };
            let (err, r) = ann.call_json("world_spawn", Json::obj([("shape", Json::from(shape)), ("path", Json::from(p))]))?;
            if err && text(&r, "error") == Some("reserved") {
                bad_path = Some(p);
                break;
            }
        }
        t.check(bad_path.is_some(), format!("a write into reserved data is refused ({bad_path:?})"));

        lead.json(
            "trace_settings",
            Json::obj([("budgets_ms", Json::obj([("render", Json::Num(1.0))]))]),
        )?;
        ann.frame(Json::obj([
            ("width", Json::Num(2048.0)),
            ("height", Json::Num(2048.0)),
            ("max_subjects", Json::Num(1.0)),
        ]))?;
        let stalls = wait_for(Duration::from_secs(20), Duration::from_millis(250), || {
            let hits: Vec<Json> = debugger
                .active("engine.stall")?
                .into_iter()
                .filter(|i| text(i, "key") == Some("sight_frame"))
                .collect();
            Ok((!hits.is_empty()).then_some(hits))
        })?
        .unwrap_or_default();
        t.check(!stalls.is_empty(), "the debugger sees engine.stall for sight_frame");
        let refusals = wait_for(Duration::from_secs(20), Duration::from_millis(250), || {
            let hits: Vec<Json> = debugger
                .active("write.refused")?
                .into_iter()
                .filter(|i| text(i, "key").is_some_and(|k| k.starts_with("reserved")))
                .collect();
            Ok((!hits.is_empty()).then_some(hits))
        })?
        .unwrap_or_default();
        t.check(!refusals.is_empty(), "the debugger sees write.refused for the reserved path");
        let perf = lead.json("perf_frame", Json::obj([] as [(&str, Json); 0]))?;
        let has_stall = at(&perf, "trace.recent_stalls")
            .and_then(Json::as_array)
            .is_some_and(|arr| {
                arr.iter().any(|s| {
                    text(s, "tool") == Some("sight_frame")
                        && text(s, "args").is_some_and(|a| a.contains("2048"))
                })
            });
        t.check(has_stall, "perf_frame lists the stall with its argument digest");
        let follow = debugger.mcp.json("trace_follow", Json::obj([("level", Json::from("warn"))]))?;
        let has_ev = follow
            .get("events")
            .and_then(Json::as_array)
            .is_some_and(|es| es.iter().any(|e| text(e, "code") == Some("engine.stall")));
        t.check(has_ev, "trace_follow shows the stall event");

        if let Some(inc) = stalls.first() {
            let iid = inc.get("id").and_then(Json::as_u64).unwrap_or(0);
            let metric = Json::obj([
                ("name", Json::from("ms")),
                ("value", Json::Num(full_ms(inc))),
                ("limit", Json::Num(30.0)),
            ]);
            let (cid, _, tree) = debugger.triage(
                inc,
                "sight_frame at 2048x2048 held the engine thread past the render budget.",
                Some(metric),
            )?;
            t.check(cid.is_some(), format!("stall filed as critique {cid:?}"));
            t.check(text(&tree, "call.tool") == Some("sight_frame"), "trace_call on stall names sight_frame");
            t.check(
                debugger.handled.last().and_then(|h| h.2.as_deref()) == Some("ann"),
                "stall fix owner is ann",
            );
            lead.json(
                "trace_settings",
                Json::obj([("budgets_ms", Json::obj([("render", Json::Num(2000.0))]))]),
            )?;
            let before = debugger
                .mcp
                .json("trace_incident", Json::obj([("id", Json::Num(iid as f64))]))?
                .get("count")
                .and_then(Json::as_u64);
            ann.frame(Json::obj([
                ("width", Json::Num(2048.0)),
                ("height", Json::Num(2048.0)),
                ("max_subjects", Json::Num(1.0)),
            ]))?;
            let after = debugger
                .mcp
                .json("trace_incident", Json::obj([("id", Json::Num(iid as f64))]))?
                .get("count")
                .and_then(Json::as_u64);
            t.check(after == before, "after raising budget the capture no longer stalls");
            debugger.resolve(iid, cid, "render budget raised; re-ran 2048 capture: no stall")?;
            tracked_ids.push(("stall", iid));
        }
        if let Some(inc) = refusals.first() {
            let iid = inc.get("id").and_then(Json::as_u64).unwrap_or(0);
            let (cid, full, tree) =
                debugger.triage(inc, "a world write into reserved data was refused.", None)?;
            t.check(
                at(&full, "evidence.path").and_then(Json::as_str) == bad_path
                    && at(&full, "evidence.rule").and_then(Json::as_str) == Some("world"),
                "refusal incident explains rule 'world' and path",
            );
            let has_node = tree
                .get("tree")
                .and_then(Json::as_array)
                .is_some_and(|nodes| tree_has_code(nodes, "write.refused"));
            t.check(has_node, "trace_call on refused call shows write.refused decision");
            t.check(
                debugger.handled.last().and_then(|h| h.2.as_deref()) == Some("ann"),
                "refusal fix owner is ann",
            );
            ann.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("path", Json::from("/trace_check/ann/probe")),
                ]),
            )?;
            std::thread::sleep(Duration::from_millis(1500));
            let again = debugger
                .mcp
                .json("trace_incident", Json::obj([("id", Json::Num(iid as f64))]))?
                .get("count")
                .and_then(Json::as_u64);
            t.check(
                again == full.get("count").and_then(Json::as_u64),
                "redone write is not refused",
            );
            debugger.resolve(iid, cid, "ann spawned under her own subtree; no refusal since")?;
            tracked_ids.push(("refusal", iid));
        }
        for (name, iid) in tracked_ids {
            let fin = debugger
                .mcp
                .json("trace_incident", Json::obj([("id", Json::Num(iid as f64))]))?;
            t.check(
                text(&fin, "status") == Some("resolved"),
                format!("the {name} incident is resolved"),
            );
        }
        t.check(
            debugger.handled.iter().all(|h| h.3 <= 20),
            "each incident took the debugger at most 20 calls",
        );
        let q = debugger.mcp.json(
            "trace_query",
            Json::obj([("agent", Json::from("ann")), ("code", Json::from("write."))]),
        )?;
        t.check(
            q.get("matched").and_then(Json::as_u64).unwrap_or(0) >= 1,
            "trace_query by agent finds ann's write decisions",
        );
        for mut m in [lead, ann, bob, debugger.mcp] {
            m.close();
        }
    }
    let (code, _) = eng.stop()?;
    t.check(code == Some(0), format!("swarm engine shut down cleanly (exit {code:?})"));
    Ok(())
}

fn part_security(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("no agent reads another's secrets through the trace:");
    let paths = EnginePaths::new(out, "security");
    let mut args = paths.base_args();
    args.extend(["--", "--seed", "7", "--title", "off"]);
    let mut eng = ProcEngine::start(exe, port + 6, &out.join("engine-security.log"), &args, &root())?;
    let token = {
        let mut ann = eng.mcp("sec-ann")?;
        let tok = ann
            .hello("ann", "builder", None)?
            .get("resume_token")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned();
        ann.close();
        let mut ann2 = eng.mcp("sec-ann-2")?;
        ann2.json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("ann")),
                ("resume_token", Json::from(tok.as_str())),
            ]),
        )?;
        ann2.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("path", Json::from("/ann_box"))]))?;
        ann2.json("claim_take", Json::obj([("path", Json::from("/ann_box"))]))?;
        ann2.frame(Json::obj([
            ("width", Json::Num(2048.0)),
            ("height", Json::Num(2048.0)),
            ("max_subjects", Json::Num(1.0)),
        ]))?;
        let mut mal = eng.mcp("sec-mallory")?;
        mal.json("agent_hello", Json::obj([("name", Json::from("mallory"))]))?;
        let mut seen = String::new();
        let mut other_digests = Vec::new();
        for c in 1..80u64 {
            let (err, tr) = mal.call_json(
                "trace_call",
                Json::obj([
                    ("call", Json::Num(c as f64)),
                    ("response_format", Json::from("detailed")),
                ]),
            )?;
            if !err {
                seen.push_str(&tr.to_string());
                let agent = text(&tr, "call.agent").unwrap_or("");
                if !agent.starts_with("mallory") && !agent.starts_with("sec-mallory") {
                    other_digests.push(text(&tr, "call.args").unwrap_or("").to_owned());
                }
            }
        }
        let (_, q) = mal.call_json(
            "trace_query",
            Json::obj([
                ("limit", Json::Num(200.0)),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        seen.push_str(&q.to_string());
        let (_, inc) = mal.call_json(
            "trace_incidents",
            Json::obj([
                ("status", Json::from("all")),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        seen.push_str(&inc.to_string());
        t.check(
            !tok.is_empty() && !seen.contains(&tok),
            "mallory finds ann's resume token in no trace answer",
        );
        let texty = other_digests.iter().any(|d| d.contains('"'));
        t.check(
            !other_digests.is_empty() && !texty,
            format!("digests another agent sees hold no text ({} probed)", other_digests.len()),
        );
        let own = ann2.json("trace_call", Json::obj([] as [(&str, Json); 0]))?;
        t.check(at(&own, "call.args").is_some(), "ann sees her own call's digest");
        mal.close();
        ann2.close();
        tok
    };
    let (_, log) = eng.stop()?;
    let mut leaked_file = false;
    for entry in std::fs::read_dir(out.join("trace")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".jsonl") || (name.starts_with("crash-") && name.ends_with(".json")) {
            let content = std::fs::read_to_string(entry.path()).unwrap_or_default();
            if content.contains(&token) {
                leaked_file = true;
            }
        }
    }
    t.check(!leaked_file, "no trace file holds ann's resume token");
    t.check(!log.contains(&token), "engine.log does not hold ann's resume token");
    Ok(())
}

fn part_journal(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("every write's call names its journal entry, 16 agents at once:");
    let paths = EnginePaths::new(out, "journal");
    let mut args = paths.base_args();
    args.extend(["--lead", "journal-lead"]);
    let mut eng = ProcEngine::start(exe, port + 6, &out.join("engine-journal.log"), &args, &root())?;
    {
        let mut lead = eng.mcp("journal-lead")?;
        lead.hello("journal-lead", "lead", None)?;
        lead.json("world_spawn", Json::obj([("path", Json::from("/j")), ("shape", Json::from("group"))]))?;
        let ops: Vec<Json> = (0..16)
            .map(|k| {
                Json::obj([
                    ("op", Json::from("spawn")),
                    ("path", Json::from(format!("/j/e{k}").as_str())),
                    ("shape", Json::from("cube")),
                ])
            })
            .collect();
        lead.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        let missing = Arc::new(Mutex::new(Vec::<Option<u64>>::new()));
        let total = Arc::new(Mutex::new(0usize));
        let url = super::mcp::url_for(port + 6);
        std::thread::scope(|s| {
            for k in 0..16usize {
                let missing = Arc::clone(&missing);
                let total = Arc::clone(&total);
                let url = &url;
                s.spawn(move || {
                    let Ok(mut m) = super::mcp::Mcp::connect(url, &format!("journal-{k}"), true, Some("all")) else {
                        return;
                    };
                    let _ = m.json("agent_hello", Json::obj([("name", Json::from(format!("journal-{k}").as_str()))]));
                    for i in 0..100usize {
                        let _ = m.json(
                            "world_set",
                            Json::obj([
                                ("path", Json::from(format!("/j/e{k}").as_str())),
                                ("position", Json::arr([(i % 7) as f64, k as f64, 1.0].into_iter().map(Json::Num))),
                            ]),
                        );
                        if let Ok(tr) = m.json("trace_call", Json::obj([] as [(&str, Json); 0])) {
                            *total.lock().unwrap() += 1;
                            let jlen = tr.get("journal").and_then(Json::as_array).map_or(0, <[Json]>::len);
                            if text(&tr, "call.tool") != Some("world_set") || jlen != 1 {
                                missing.lock().unwrap().push(at(&tr, "call.call").and_then(Json::as_u64));
                            }
                        }
                    }
                    m.close();
                });
            }
        });
        let got_total = *total.lock().unwrap();
        let got_missing = missing.lock().unwrap().len();
        t.check(
            got_total == 1600 && got_missing == 0,
            format!("all {got_total} writes show their journal entry in trace_call (missing: {got_missing})"),
        );
        lead.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn part_replay(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("the idle replay spot-check runs in steps:");
    let paths = EnginePaths::new(out, "replay");
    let args = paths.base_args();
    let mut eng = ProcEngine::start(exe, port + 7, &out.join("engine-replay.log"), &args, &root())?;
    {
        let mut m = eng.mcp("replay-probe")?;
        m.json("agent_hello", Json::obj([("name", Json::from("replay-builder"))]))?;
        for b in 0..12usize {
            m.json("world_spawn", Json::obj([("path", Json::from(format!("/b{b}").as_str())), ("shape", Json::from("group"))]))?;
            let ops: Vec<Json> = (0..1000)
                .map(|i| {
                    Json::obj([
                        ("op", Json::from("spawn")),
                        ("path", Json::from(format!("/b{b}/e{i}").as_str())),
                        ("shape", Json::from("cube")),
                        ("position", Json::arr([(i % 100) as f64, b as f64, (i / 100) as f64].into_iter().map(Json::Num))),
                    ])
                })
                .collect();
            m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        }
        for i in 0..2000usize {
            m.json(
                "world_set",
                Json::obj([
                    ("path", Json::from(format!("/b0/e{}", i % 1000).as_str())),
                    ("position", Json::arr([(i % 7) as f64, 1.0, 2.0].into_iter().map(Json::Num))),
                ]),
            )?;
        }
        let mut lats = Vec::new();
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(2050));
            let t0 = Instant::now();
            m.json("world_hash", Json::obj([] as [(&str, Json); 0]))?;
            lats.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let rc = wait_for(Duration::from_secs(60), Duration::from_secs(1), || {
            let pf = m.json("perf_frame", Json::obj([] as [(&str, Json); 0]))?;
            Ok(at(&pf, "trace.replay_check.last_total_ms").and_then(Json::as_f64))
        })?;
        let pf = m.json("perf_frame", Json::obj([] as [(&str, Json); 0]))?;
        t.check(rc.is_some(), "the idle replay finished");
        let max_lat = lats.iter().copied().fold(0.0f64, f64::max);
        t.check(max_lat < 40.0, format!("calls during replay aren't held up (max {max_lat:.1} ms)"));
        let longest = at(&pf, "trace.replay_check.last_longest_step_ms")
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        t.check(longest < 10.0, format!("longest replay step near 2 ms budget ({longest:.2} ms)"));
        let mism = m.json(
            "trace_incidents",
            Json::obj([("status", Json::from("all")), ("code", Json::from("world.replay_mismatch"))]),
        )?;
        t.check(
            mism.get("matched").and_then(Json::as_u64) == Some(0),
            "idle replay matches the live world",
        );
        m.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn part_crash(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("a module panic leaves a crash report readable after a restart:");
    let ambulo = root().join("games/ambulo/src/lib.rs");
    let guard = RestoreFile::snapshot(ambulo.clone())?;
    let panicking = inject_panic(guard.original())?;
    {
        guard.write(&panicking)?;
        let paths = EnginePaths::new(out, "crash");
        let mut args = paths.base_args();
        args.extend(["--paused", "--lead", "crash-lead", "--", "--seed", "7", "--title", "off"]);
        let mut eng = ProcEngine::start(exe, port + 1, &out.join("engine-crash.log"), &args, &root())?;
        let mut m = eng.mcp("trace-crash")?;
        m.hello("crash-lead", "lead", None)?;
        let (err, _) = m.call_json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
        t.check(!err, "panicking module builds and loads");
        m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(3.0))]))?;
        let inc = wait_for(Duration::from_secs(20), Duration::from_millis(250), || {
            let out = m.json("trace_incidents", Json::obj([("code", Json::from("module.disabled"))]))?;
            let list = out.get("incidents").and_then(Json::as_array).unwrap_or(&[]);
            Ok((!list.is_empty()).then_some(list.to_vec()))
        })?;
        t.check(inc.is_some(), "module.disabled is recorded as an incident");
        m.close();
        let _ = eng.stop()?;
    }
    let original_bytes = guard.original().to_vec();
    drop(guard);

    let paths = EnginePaths::new(out, "restart");
    let mut args = paths.base_args();
    args.extend(["--paused", "--", "--seed", "7", "--title", "off"]);
    let mut eng = ProcEngine::start(exe, port + 2, &out.join("engine-restart.log"), &args, &root())?;
    {
        let mut m = eng.mcp("trace-restart")?;
        let report = m.json("trace_crash", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            text(&report, "reason") == Some("module_panic")
                && text(&report, "message").is_some_and(|s| s.contains("deliberate")),
            "after restart trace_crash reads the module panic",
        );
        let kept = report.get("events_kept").and_then(Json::as_u64).unwrap_or(0);
        let has_ev = report.get("events").and_then(Json::as_array).is_some_and(|es| {
            es.iter().any(|e| {
                text(e, "code") == Some("module.disabled")
                    || text(e, "sub").is_some_and(|s| s.starts_with("module:") || s == "logic")
            })
        });
        t.check(has_ev || kept > 0, format!("crash report keeps last events ({kept})"));
        m.close();
    }
    let _ = eng.stop()?;
    t.check(
        std::fs::read(&ambulo).ok().as_deref() == Some(original_bytes.as_slice()),
        "ambulo's source is restored byte for byte",
    );
    Ok(())
}

fn run_seeded(exe: &Path, port: u64, out: &Path, sub: &str, level: &str) -> Result<(Json, u64), String> {
    let paths = EnginePaths::new(out, sub);
    let mut args = paths.base_args();
    args.extend(["--paused", "--lead", "det-lead", "--", "--seed", "7", "--title", "off"]);
    let mut eng = ProcEngine::start(exe, port, &out.join(format!("engine-{sub}.log")), &args, &root())?;
    let res = {
        let mut m = eng.mcp("trace-det")?;
        m.hello("det-lead", "lead", None)?;
        m.json(
            "trace_settings",
            Json::obj([
                ("level", Json::from(level)),
                (
                    "subsystems",
                    Json::obj([
                        ("mcp", Json::from(level)),
                        ("write_policy", Json::from(level)),
                        ("jobs", Json::from(level)),
                    ]),
                ),
            ]),
        )?;
        m.json("play_new", Json::obj([("seed", Json::Num(7.0))]))?;
        m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(240.0))]))?;
        let h = m.json("world_hash", Json::obj([("recent", Json::Num(4.0)), ("verify", Json::Bool(true))]))?;
        let q = m.json("trace_query", Json::obj([("limit", Json::Num(1.0))]))?;
        let n = at(&q, "ring.next_id").and_then(Json::as_u64).unwrap_or(0);
        m.close();
        (h, n)
    };
    let _ = eng.stop()?;
    Ok(res)
}

fn part_determinism(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("determinism with tracing at full verbosity and off:");
    let (full, n_full) = run_seeded(exe, port + 3, out, "det-trace", "trace")?;
    let (off, n_off) = run_seeded(exe, port + 4, out, "det-off", "off")?;
    t.check(
        text(&full, "state_hash") == text(&off, "state_hash")
            && full.get("tick") == off.get("tick"),
        "same world_hash with tracing at trace and off",
    );
    t.check(
        at(&full, "verify.matches").and_then(Json::as_bool) == Some(true)
            && at(&off, "verify.matches").and_then(Json::as_bool) == Some(true),
        "both journals replay to their live world",
    );
    t.check(n_full > n_off, format!("full verbosity recorded more events ({n_full} vs {n_off})"));
    Ok(())
}

pub fn trace_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p sepulcra-app)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    for (name, part) in [
        ("swarm", part_swarm as fn(&mut Tally<'_>, &Path, u64, &Path) -> Result<(), String>),
        ("security", part_security),
        ("journal", part_journal),
        ("replay", part_replay),
        ("crash", part_crash),
        ("determinism", part_determinism),
    ] {
        if let Err(e) = part(&mut t, &exe, port, &out) {
            t.check(false, format!("{name}: {e}"));
        }
    }
    let summary = Json::obj([(
        "failures",
        Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
    )]);
    let _ = std::fs::write(out.join("summary.json"), summary.to_pretty());
    t.finish("tracing, debugger loop, secret scrubbing, 16-agent journal, idle replay, crash report and determinism verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inject_panic_preserves_line_endings() {
        let lf = b"impl Mod for A {\n    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {\n        Ok(())\n    }\n}\n";
        let out_lf = String::from_utf8(inject_panic(lf).unwrap()).unwrap();
        assert!(out_lf.contains(PANIC_MARK) && !out_lf.contains("\r\n"));

        let crlf = b"impl Mod for A {\r\n    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {\r\n        Ok(())\r\n    }\r\n}\r\n";
        let out_crlf = String::from_utf8(inject_panic(crlf).unwrap()).unwrap();
        assert!(out_crlf.contains(PANIC_MARK) && out_crlf.contains("\r\n"));

        assert!(inject_panic(b"fn other() {}").is_err());
    }

    #[test]
    fn parses_stall_duration_and_walks_trace_tree() {
        let inc = Json::obj([("summary", Json::from("sight_frame held the engine thread 42.5 ms (budget 1)"))]);
        assert_eq!(full_ms(&inc), 42.5);
        assert_eq!(full_ms(&Json::obj([] as [(&str, Json); 0])), 0.0);

        let nodes = vec![Json::obj([
            ("code", Json::from("call.start")),
            (
                "children",
                Json::arr([Json::obj([("code", Json::from("write.refused"))])]),
            ),
        ])];
        assert!(tree_has_code(&nodes, "write.refused"));
        assert!(!tree_has_code(&nodes, "other"));
    }
}
