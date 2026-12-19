//! `hash_fuzz_check`: two-fresh-engines hash fuzz (`docs/design/AUTHORITY.md`, class B), ported
//! from `scripts/hash_fuzz.py`.
//!
//! Two fresh headless engines receive the same calls in the same order. They differ only in what
//! must not matter:
//! - A starts with an empty pipeline/model cache (`--cache`, cold); B with one a warm-up engine
//!   filled first (warm);
//! - A runs physics on 1 thread, B on 4 (`--physics-threads`);
//! - B's calls are spaced by injected seeded delays (0-40 ms), A's are sent back to back.
//!
//! The corpus runs one generated call (or a few) per mutating tool family, then the setup and
//! reference calls of every public eval task that needs no hosted game and no variables, each
//! followed by clock steps. After every step the world, physics and navigation hashes per tick
//! (`world_hash recent`) must match, and any refusal must match in error code.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use specula_core::rng::Rng;
use specula_core::Json;

use super::mcp::{exe_path, first_text, remove_tree, Mcp, ProcEngine};
use super::{at, text, Cx};
use crate::run::root;

const SEED: u64 = 7;
const STEPS: u64 = 30;
const STREAM_CORPUS: &str = "hash_fuzz_corpus";
const STREAM_DELAY: &str = "hash_fuzz_delay";

#[derive(Clone, Debug, PartialEq)]
struct CorpusCall {
    tool: String,
    args: Json,
    agent: Option<String>,
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn range_f64(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    f64::from(rng.range_f32(lo as f32, hi as f32))
}

fn generated_corpus(seed: u64) -> Vec<CorpusCall> {
    let mut rng = Rng::named(seed, STREAM_CORPUS);
    let mut calls = Vec::new();
    for i in 0..6usize {
        let x = range_f64(&mut rng, -4.0, 4.0);
        let z = range_f64(&mut rng, -4.0, 4.0);
        calls.push((
            "world_spawn",
            Json::obj([
                ("name", Json::from(format!("crate{i}"))),
                ("shape", Json::from("cube")),
                ("position", num_arr(&[x, 2.0 + i as f64 * 1.2, z])),
                ("collider", Json::obj([("shape", Json::from("box"))])),
                (
                    "body",
                    Json::obj([
                        ("kind", Json::from("dynamic")),
                        ("mass", Json::Num((1 + i) as f64)),
                    ]),
                ),
            ]),
        ));
    }
    calls.push((
        "world_spawn",
        Json::obj([
            ("name", Json::from("floor")),
            ("shape", Json::from("cube")),
            ("position", num_arr(&[0.0, -0.5, 0.0])),
            ("scale", num_arr(&[40.0, 1.0, 40.0])),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
    ));
    calls.push((
        "world_set",
        Json::obj([
            ("path", Json::from("/crate0")),
            ("color", Json::from("#a05030")),
        ]),
    ));
    let posts: Vec<Json> = (0..5i64)
        .map(|i| {
            Json::obj([
                ("op", Json::from("spawn")),
                ("name", Json::from(format!("post{i}"))),
                ("shape", Json::from("cube")),
                ("position", num_arr(&[(i * 2 - 5) as f64, 0.5, 6.0])),
            ])
        })
        .collect();
    calls.push(("world_batch", Json::obj([("ops", Json::Arr(posts))])));
    calls.push((
        "world_env",
        Json::obj([(
            "physics",
            Json::obj([("gravity", num_arr(&[0.0, -9.81, 0.0]))]),
        )]),
    ));
    calls.push((
        "physics_impulse",
        Json::obj([
            ("path", Json::from("/crate1")),
            ("impulse", num_arr(&[2.0, 0.0, 1.0])),
        ]),
    ));
    calls.push(("world_delete", Json::obj([("path", Json::from("/post4"))])));
    calls.push(("world_undo", empty_obj()));
    for (i, recipe) in ["recipes/tombstone.json", "recipes/slab_cliff.json"]
        .iter()
        .enumerate()
    {
        calls.push((
            "world_spawn",
            Json::obj([
                ("name", Json::from(format!("model{i}"))),
                ("shape", Json::from("model")),
                ("recipe", Json::from(*recipe)),
                ("position", num_arr(&[8.0 + i as f64 * 3.0, 0.0, -6.0])),
            ]),
        ));
    }
    calls.push(("nav_build", Json::obj([("name", Json::from("ground"))])));
    calls.push((
        "world_spawn",
        Json::obj([
            ("name", Json::from("walker")),
            ("shape", Json::from("cube")),
            ("position", num_arr(&[-6.0, 0.5, -6.0])),
            ("scale", num_arr(&[0.5, 1.0, 0.5])),
        ]),
    ));
    calls.push((
        "nav_agent",
        Json::obj([
            ("path", Json::from("/walker")),
            ("goal", num_arr(&[6.0, 0.0, 6.0])),
            ("speed", Json::Num(2.0)),
        ]),
    ));
    calls
        .into_iter()
        .map(|(tool, args)| CorpusCall {
            tool: tool.to_owned(),
            args,
            agent: Some("fuzz".to_owned()),
        })
        .collect()
}

fn is_truthy(v: Option<&Json>) -> bool {
    match v {
        Some(Json::Bool(b)) => *b,
        Some(Json::Num(n)) => *n != 0.0,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Arr(a)) => !a.is_empty(),
        Some(Json::Obj(o)) => !o.is_empty(),
        _ => false,
    }
}

fn eval_corpus(dir: &Path) -> Result<Vec<CorpusCall>, String> {
    let mut files = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    let mut calls = Vec::new();
    for path in files {
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let task = Json::parse(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
        if is_truthy(task.get("game")) || is_truthy(task.get("engine_cwd")) {
            continue;
        }
        let mut steps = Vec::new();
        for key in ["setup", "reference"] {
            if let Some(arr) = task.get(key).and_then(Json::as_array) {
                for s in arr {
                    if let Some(call) = text(s, "call") {
                        steps.push((
                            call.to_owned(),
                            s.get("args").cloned().unwrap_or_else(empty_obj),
                            text(s, "as").map(str::to_owned),
                        ));
                    }
                }
            }
        }
        if steps.iter().any(|(_, args, _)| args.to_string().contains('$')) {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let task_id = text(&task, "id").unwrap_or(&stem).to_owned();
        calls.push(CorpusCall {
            tool: "#".to_owned(),
            args: Json::obj([("task", Json::from(task_id))]),
            agent: None,
        });
        for (tool, args, agent) in steps {
            calls.push(CorpusCall { tool, args, agent });
        }
    }
    Ok(calls)
}

fn extract_error_code(is_error: bool, reply_text: &str) -> Option<String> {
    if !is_error {
        return None;
    }
    match Json::parse(reply_text) {
        Ok(val) => val.get("error").and_then(Json::as_str).map(str::to_owned),
        Err(_) => Some("error".to_owned()),
    }
}

fn top_level_paths(query_reply: &Json) -> Vec<String> {
    let mut tops = BTreeSet::new();
    if let Some(items) = query_reply.get("items").and_then(Json::as_array) {
        for e in items {
            if let Some(p) = text(e, "path") {
                let mut parts = p.split('/');
                let _ = parts.next();
                if let Some(first) = parts.next() {
                    if !first.is_empty() {
                        tops.insert(first.to_owned());
                    }
                }
            }
        }
    }
    tops.into_iter().collect()
}

fn normalize_world_recent(val: Option<&Json>) -> Vec<(Option<i64>, String)> {
    let Some(arr) = val.and_then(Json::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .map(|item| {
            if let Some(pair) = item.as_array() {
                let tick = pair.first().and_then(Json::as_i64);
                let hash = pair
                    .get(1)
                    .map(|h| h.as_str().map_or_else(|| h.to_string(), str::to_owned))
                    .unwrap_or_default();
                (tick, hash)
            } else {
                let tick = item.get("tick").and_then(Json::as_i64);
                let hash = item
                    .get("hash")
                    .map(|h| h.as_str().map_or_else(|| h.to_string(), str::to_owned))
                    .unwrap_or_default();
                (tick, hash)
            }
        })
        .collect()
}

fn world_recent_json(entries: &[(Option<i64>, String)]) -> Json {
    let tail = &entries[entries.len().saturating_sub(3)..];
    Json::arr(tail.iter().map(|(tick, hash)| {
        Json::arr([
            tick.map_or(Json::Null, |t| Json::Num(t as f64)),
            Json::from(hash.as_str()),
        ])
    }))
}

fn json_tail3(val: &Json) -> Json {
    match val.as_array() {
        Some(arr) => Json::arr(arr[arr.len().saturating_sub(3)..].iter().cloned()),
        None => val.clone(),
    }
}

struct HashSnapshot {
    world: Vec<(Option<i64>, String)>,
    physics: Json,
    nav: Json,
}

struct Side<'e> {
    label: &'static str,
    engine: &'e ProcEngine,
    delay_rng: Option<Rng>,
    agents: BTreeMap<String, Mcp>,
}

impl<'e> Side<'e> {
    fn new(label: &'static str, engine: &'e ProcEngine, delay_rng: Option<Rng>) -> Self {
        Side {
            label,
            engine,
            delay_rng,
            agents: BTreeMap::new(),
        }
    }

    fn agent(&mut self, name: &str) -> Result<&mut Mcp, String> {
        if !self.agents.contains_key(name) {
            let mut m = self.engine.mcp(&format!("fuzz-{name}"))?;
            m.call(
                "agent_hello",
                Json::obj([
                    ("name", Json::from(name)),
                    ("role", Json::from("builder")),
                ]),
            )?;
            self.agents.insert(name.to_owned(), m);
        }
        Ok(self.agents.get_mut(name).expect("just inserted"))
    }

    fn call(
        &mut self,
        agent: &str,
        tool: &str,
        args: Json,
    ) -> Result<(Option<String>, String), String> {
        if let Some(rng) = &mut self.delay_rng {
            let ms = (f64::from(rng.f32()) * 40.0) as u64;
            if ms > 0 {
                std::thread::sleep(Duration::from_millis(ms));
            }
        }
        let m = self.agent(agent)?;
        let result = m.raw_call(tool, args)?;
        let reply_text = first_text(&result).unwrap_or("").to_owned();
        let is_err = result.get("isError").and_then(Json::as_bool) == Some(true);
        let code = extract_error_code(is_err, &reply_text);
        Ok((code, reply_text))
    }

    fn step(&mut self, agent: &str, ticks: u64) -> Result<i64, String> {
        let (_, info_text) = self.call(
            agent,
            "time_control",
            Json::obj([("action", Json::from("info"))]),
        )?;
        let info = Json::parse(&info_text)
            .map_err(|e| format!("{}: time_control info not JSON ({e})", self.label))?;
        let before = info.get("tick").and_then(Json::as_i64);
        let (code, step_text) = self.call(
            agent,
            "time_control",
            Json::obj([
                ("action", Json::from("step")),
                ("ticks", Json::Num(ticks as f64)),
            ]),
        )?;
        if code.is_some() {
            let head: String = step_text.chars().take(300).collect();
            return Err(format!("{}: time_control step refused: {head}", self.label));
        }
        let after = Json::parse(&step_text)
            .ok()
            .and_then(|j| j.get("tick").and_then(Json::as_i64));
        if before.is_none() || after != before.map(|b| b + ticks as i64) {
            return Err(format!(
                "{}: the clock went from {before:?} to {after:?}, not by {ticks}",
                self.label
            ));
        }
        Ok(after.expect("checked"))
    }

    fn hashes(&mut self) -> Result<HashSnapshot, String> {
        let (code, text) = self.call("fuzz", "world_hash", Json::obj([("recent", Json::Num(64.0))]))?;
        if code.is_some() {
            let head: String = text.chars().take(300).collect();
            return Err(format!("{}: world_hash refused: {head}", self.label));
        }
        let j = Json::parse(&text)
            .map_err(|e| format!("{}: world_hash not JSON ({e})", self.label))?;
        Ok(HashSnapshot {
            world: normalize_world_recent(j.get("recent")),
            physics: at(&j, "physics.recent").cloned().unwrap_or(Json::Null),
            nav: at(&j, "nav.recent").cloned().unwrap_or(Json::Null),
        })
    }

    fn clear_world(&mut self) -> Result<(), String> {
        for _ in 0..20 {
            let (code, reply) = self.call(
                "fuzz",
                "world_query",
                Json::obj([
                    ("fields", Json::arr([Json::from("path")])),
                    ("limit", Json::Num(100.0)),
                ]),
            )?;
            if code.is_some() {
                let head: String = reply.chars().take(300).collect();
                return Err(format!("world_query: {head}"));
            }
            let parsed = Json::parse(&reply).map_err(|e| format!("world_query JSON: {e}"))?;
            let tops = top_level_paths(&parsed);
            if tops.is_empty() {
                break;
            }
            for top in tops {
                let _ = self.call(
                    "fuzz",
                    "world_delete",
                    Json::obj([("path", Json::from(format!("/{top}")))]),
                )?;
            }
        }
        Ok(())
    }

    fn close_all(&mut self) {
        for m in self.agents.values_mut() {
            m.close();
        }
        self.agents.clear();
    }
}

/// Runs `hash_fuzz_check`: compares cold 1-thread vs warm 4-thread jittered engines on generated
/// and public eval corpora.
pub fn hash_fuzz_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    let port = cx.port;
    let out = cx.out.clone();
    let repo_root = root();
    let assets = repo_root.join("games").join("sepulcra").join("assets");
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;

    let assets_s = assets.to_string_lossy().into_owned();
    let cold = out.join("cache-cold");
    let warm = out.join("cache-warm");
    let warm_s = warm.to_string_lossy().into_owned();
    let cold_s = cold.to_string_lossy().into_owned();

    // Warm B's cache: one engine builds the corpus' models and pipelines, then stops.
    {
        let cap_warm = out.join("cap-warm").to_string_lossy().into_owned();
        let worlds_warm = out.join("worlds-warm").to_string_lossy().into_owned();
        let mut w = ProcEngine::start(
            &exe,
            port + 2,
            &out.join("warmup.log"),
            &[
                "--headless",
                "--paused",
                "--assets",
                &assets_s,
                "--cache",
                &warm_s,
                "--captures",
                &cap_warm,
                "--worlds",
                &worlds_warm,
            ],
            &repo_root,
        )?;
        let res = (|| -> Result<(), String> {
            let mut side = Side::new("warmup", &w, None);
            for call in generated_corpus(SEED) {
                let agent = call.agent.as_deref().unwrap_or("fuzz");
                let _ = side.call(agent, &call.tool, call.args)?;
            }
            let _ = side.step("fuzz", 30)?;
            side.close_all();
            Ok(())
        })();
        let _ = w.stop()?;
        res?;
    }

    let mut corpus = generated_corpus(SEED);
    corpus.extend(eval_corpus(&repo_root.join("evals").join("public"))?);

    let mut calls_count = 0usize;
    let mut compared = 0usize;
    let mut last_tick = 0i64;
    let mut last_world_hashes = Json::arr([] as [Json; 0]);
    let mut physics_ticks = 0usize;
    let mut mismatches: Vec<Json> = Vec::new();
    let mut refusal_mismatches: Vec<Json> = Vec::new();
    let mut refused: Vec<Json> = Vec::new();

    let cap_a = out.join("cap-a").to_string_lossy().into_owned();
    let worlds_a = out.join("worlds-a").to_string_lossy().into_owned();
    let cap_b = out.join("cap-b").to_string_lossy().into_owned();
    let worlds_b = out.join("worlds-b").to_string_lossy().into_owned();

    let mut eng_a = ProcEngine::start(
        &exe,
        port,
        &out.join("a.log"),
        &[
            "--headless",
            "--paused",
            "--assets",
            &assets_s,
            "--cache",
            &cold_s,
            "--physics-threads",
            "1",
            "--captures",
            &cap_a,
            "--worlds",
            &worlds_a,
        ],
        &repo_root,
    )?;
    let mut eng_b = ProcEngine::start(
        &exe,
        port + 1,
        &out.join("b.log"),
        &[
            "--headless",
            "--paused",
            "--assets",
            &assets_s,
            "--cache",
            &warm_s,
            "--physics-threads",
            "4",
            "--captures",
            &cap_b,
            "--worlds",
            &worlds_b,
        ],
        &repo_root,
    )?;

    let run_res = (|| -> Result<(), String> {
        let mut side_a = Side::new("a", &eng_a, None);
        let mut side_b = Side::new("b", &eng_b, Some(Rng::named(SEED * 31 + 1, STREAM_DELAY)));
        let mut task = "generated".to_owned();
        for call in corpus {
            if call.tool == "#" {
                task = text(&call.args, "task").unwrap_or("unknown").to_owned();
                side_a.clear_world()?;
                side_b.clear_world()?;
                continue;
            }
            let agent = call.agent.as_deref().unwrap_or("fuzz");
            let (ca, ta) = side_a.call(agent, &call.tool, call.args.clone())?;
            let (cb, tb) = side_b.call(agent, &call.tool, call.args)?;
            calls_count += 1;
            if let Some(code) = &ca {
                let head: String = ta.chars().take(200).collect();
                refused.push(Json::obj([
                    ("task", Json::from(task.as_str())),
                    ("tool", Json::from(call.tool.as_str())),
                    ("code", Json::from(code.as_str())),
                    ("text", Json::from(head)),
                ]));
            }
            if ca != cb {
                let ha: String = ta.chars().take(300).collect();
                let hb: String = tb.chars().take(300).collect();
                refusal_mismatches.push(Json::obj([
                    ("task", Json::from(task.as_str())),
                    ("tool", Json::from(call.tool.as_str())),
                    ("a", ca.as_deref().map_or(Json::Null, Json::from)),
                    ("b", cb.as_deref().map_or(Json::Null, Json::from)),
                    ("a_text", Json::from(ha)),
                    ("b_text", Json::from(hb)),
                ]));
            }
            if call.tool == "world_hash" || call.tool == "time_control" {
                continue;
            }
            let ta_ = side_a.step(agent, STEPS)?;
            let tb_ = side_b.step(agent, STEPS)?;
            if ta_ != tb_ {
                mismatches.push(Json::obj([
                    ("task", Json::from(task.as_str())),
                    ("after", Json::from(call.tool.as_str())),
                    ("kind", Json::from("tick")),
                    ("a", Json::Num(ta_ as f64)),
                    ("b", Json::Num(tb_ as f64)),
                ]));
            }
            last_tick = ta_;
            let ha = side_a.hashes()?;
            let hb = side_b.hashes()?;
            if ha.world.is_empty() {
                return Err("world_hash has no per-tick hashes after a step: nothing would be compared".to_owned());
            }
            compared += 1;
            let last = &ha.world[ha.world.len() - 1..];
            last_world_hashes = world_recent_json(last);
            physics_ticks = ha.physics.as_array().map_or(0, <[Json]>::len);
            if ha.world != hb.world {
                mismatches.push(Json::obj([
                    ("task", Json::from(task.as_str())),
                    ("after", Json::from(call.tool.as_str())),
                    ("kind", Json::from("world")),
                    ("a", world_recent_json(&ha.world)),
                    ("b", world_recent_json(&hb.world)),
                ]));
            }
            if ha.physics != hb.physics {
                mismatches.push(Json::obj([
                    ("task", Json::from(task.as_str())),
                    ("after", Json::from(call.tool.as_str())),
                    ("kind", Json::from("physics")),
                    ("a", json_tail3(&ha.physics)),
                    ("b", json_tail3(&hb.physics)),
                ]));
            }
            if ha.nav != hb.nav {
                mismatches.push(Json::obj([
                    ("task", Json::from(task.as_str())),
                    ("after", Json::from(call.tool.as_str())),
                    ("kind", Json::from("nav")),
                    ("a", json_tail3(&ha.nav)),
                    ("b", json_tail3(&hb.nav)),
                ]));
            }
        }
        side_a.close_all();
        side_b.close_all();
        Ok(())
    })();

    let _ = eng_a.stop();
    let _ = eng_b.stop();
    run_res?;

    let ok = mismatches.is_empty() && refusal_mismatches.is_empty();
    let summary = format!(
        "hash fuzz: {calls_count} calls, {compared} hash comparisons, {} hash mismatches, {} refusal mismatches, {} calls refused on both (same code); clock at tick {last_tick}",
        mismatches.len(),
        refusal_mismatches.len(),
        refused.len()
    );
    cx.say(summary.clone());
    for m in mismatches.iter().take(10) {
        cx.say(format!(
            "  MISMATCH {} after {} ({})",
            text(m, "kind").unwrap_or("?"),
            text(m, "after").unwrap_or("?"),
            text(m, "task").unwrap_or("?"),
        ));
    }
    for m in refusal_mismatches.iter().take(10) {
        cx.say(format!(
            "  REFUSAL {} ({}): a={} b={}",
            text(m, "tool").unwrap_or("?"),
            text(m, "task").unwrap_or("?"),
            text(m, "a").unwrap_or("None"),
            text(m, "b").unwrap_or("None"),
        ));
    }

    let report_path = out.join("report.json");
    let report = Json::obj([
        ("seed", Json::Num(SEED as f64)),
        ("calls", Json::Num(calls_count as f64)),
        ("compared", Json::Num(compared as f64)),
        ("mismatches", Json::Arr(mismatches)),
        ("refusal_mismatches", Json::Arr(refusal_mismatches)),
        ("refused", Json::Arr(refused)),
        ("ticks", Json::Num(last_tick as f64)),
        ("last_world_hashes", last_world_hashes),
        ("physics_ticks", Json::Num(physics_ticks as f64)),
        ("ok", Json::Bool(ok)),
    ]);
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    cx.say(format!("report: {}", report_path.display()));

    if ok {
        Ok(summary)
    } else {
        Err(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_corpus_is_deterministic_and_in_bounds() {
        let a = generated_corpus(SEED);
        let b = generated_corpus(SEED);
        assert_eq!(a, b);
        assert_eq!(a.len(), 18);
        for c in &a[..6] {
            let x = at(&c.args, "position.0").and_then(Json::as_f64).unwrap();
            let z = at(&c.args, "position.2").and_then(Json::as_f64).unwrap();
            assert!((-4.0..=4.0).contains(&x), "x={x}");
            assert!((-4.0..=4.0).contains(&z), "z={z}");
        }
        assert_ne!(a[0].args, generated_corpus(SEED + 1)[0].args);
    }

    #[test]
    fn eval_corpus_skips_game_cwd_and_dollar_vars() {
        let dir = std::env::temp_dir().join(format!("specula_hash_fuzz_test_{}", std::process::id()));
        let _ = remove_tree(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("01_ok.json"),
            r#"{"id":"ok_task","setup":[{"call":"world_spawn","args":{"name":"a"},"as":"b"}],"reference":[{"call":"world_set","args":{"path":"/a"}}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("02_game.json"),
            r#"{"id":"game_task","game":"sepulcra","setup":[{"call":"world_spawn"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("03_cwd.json"),
            r#"{"id":"cwd_task","engine_cwd":".","setup":[{"call":"world_spawn"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("04_var.json"),
            r#"{"id":"var_task","setup":[{"call":"world_set","args":{"path":"$ref"}}]}"#,
        )
        .unwrap();
        let corpus = eval_corpus(&dir).unwrap();
        let _ = remove_tree(&dir);
        assert_eq!(corpus.len(), 3);
        assert_eq!(corpus[0].tool, "#");
        assert_eq!(text(&corpus[0].args, "task"), Some("ok_task"));
        assert_eq!(corpus[1].tool, "world_spawn");
        assert_eq!(corpus[1].agent.as_deref(), Some("b"));
        assert_eq!(corpus[2].tool, "world_set");
        assert_eq!(corpus[2].agent, None);
    }

    #[test]
    fn extract_error_code_handles_json_and_plain_text() {
        assert_eq!(extract_error_code(false, r#"{"error":"nope"}"#), None);
        assert_eq!(
            extract_error_code(true, r#"{"error":"bad_args"}"#).as_deref(),
            Some("bad_args")
        );
        assert_eq!(
            extract_error_code(true, "not json").as_deref(),
            Some("error")
        );
        assert_eq!(extract_error_code(true, r#"{"msg":"no code"}"#), None);
    }

    #[test]
    fn top_level_paths_dedups_and_sorts() {
        let q = Json::parse(
            r#"{"items":[
                {"path":"/b/child"},
                {"path":"/a"},
                {"path":"/b/other"},
                {"path":"/"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(top_level_paths(&q), vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn normalize_world_hashes_handles_pairs_and_objects() {
        let arr = Json::parse(r#"[[1,"aa"],{"tick":2,"hash":"bb"}]"#).unwrap();
        assert_eq!(
            normalize_world_recent(Some(&arr)),
            vec![(Some(1), "aa".to_owned()), (Some(2), "bb".to_owned())]
        );
        assert!(normalize_world_recent(None).is_empty());
    }
}
