//! `world_load_guard_check`: whole-world replacement and live Lex runs, ported from
//! `scripts/world_load_check.py`.
//!
//! Covers all three headless checks:
//! 1. `world_load` and `save_read` during a running playtest are refused (`playtest_running` with
//!    `retry_after_ms`), and a playtest spec calling `world_load` is refused up front;
//! 2. `world_load` stops live Lex runs (`lex_live.stopped`) and removes `/lex_live` presentation
//!    entities; a restarted run shows its entities again;
//! 3. playtest replays hash live Lex runs (checkpoint part `lex_live`): matching rate replays
//!    `passed`, differing rate diverges naming `lex_live`.

use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

pub fn coins_set() -> Json {
    Json::parse(
        r#"{"lex":1,"name":"coins","tick_hz":30,"items":{
          "rate":{"kind":"param","type":"int","value":5,"min":0,"max":1000},
          "gold":{"kind":"resource","start":"$rate"},
          "tithe":{"kind":"timer","every":"0.1s","do":[{"add":"gold","amount":3}]}
        }}"#,
    )
    .expect("valid COINS Lex JSON")
}

fn wait_playtest(m: &mut Mcp, mut r: Json) -> Result<Json, String> {
    let deadline = Instant::now() + Duration::from_secs(120);
    while text(&r, "status") == Some("running") {
        if Instant::now() >= deadline {
            return Err("playtest_report timed out waiting for running playtest".into());
        }
        r = m.json("playtest_report", Json::obj([("wait_s", Json::Num(20.0))]))?;
    }
    Ok(r)
}

fn run_replay_probe(
    exe: &std::path::Path,
    port: u64,
    work: &std::path::Path,
    label: &str,
    rate: u64,
    extra: Vec<(&str, Json)>,
) -> Result<Json, String> {
    let caps = work.join("captures").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &work.join(format!("{label}.log")),
        &["--headless", "--paused", "--captures", &caps],
        work,
    )?;
    let out = {
        let mut m = eng.mcp(label)?;
        m.hello("pt", "playtester", None)?;
        m.json("lex_import", Json::obj([("set", Json::from("coins")), ("document", coins_set())]))?;
        m.json(
            "lex_live",
            Json::obj([
                ("action", Json::from("start")),
                ("set", Json::from("coins")),
                ("seed", Json::Num(1.0)),
                ("params", Json::obj([("rate", Json::Num(rate as f64))])),
            ]),
        )?;
        let mut pairs = vec![("wait_s", Json::Num(20.0))];
        pairs.extend(extra);
        let (_, first) = m.call_json("playtest_run", Json::obj(pairs))?;
        let fin = wait_playtest(&mut m, first)?;
        m.close();
        fin
    };
    let _ = eng.stop()?;
    Ok(out)
}

pub fn world_load_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build --release -p specula", exe.display()));
    }
    let work = cx.out.clone();
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let caps_s = work.join("captures").to_string_lossy().into_owned();
    let saves_s = work.join("saves").to_string_lossy().into_owned();
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let port = cx.port;
    let common = [
        "--headless",
        "--paused",
        "--lead",
        "other",
        "--lead",
        "ll",
        "--captures",
        &caps_s,
        "--saves",
        &saves_s,
        "--worlds",
        &worlds_s,
    ];
    let mut t = Tally::new(cx);

    // 1. world_load / save_read during a running playtest.
    {
        let mut eng = ProcEngine::start(&exe, port, &work.join("playtest.log"), &common, &work)?;
        let mut a = eng.mcp("pt-a")?;
        let mut b = eng.mcp("pt-b")?;
        a.hello("tester", "builder", None)?;
        b.hello("other", "lead", None)?;
        b.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("other_world_marker")),
                ("position", Json::arr([5.0, 0.0, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        b.json("world_save", Json::obj([("name", Json::from("otherw")), ("overwrite", Json::Bool(true))]))?;
        b.json("world_delete", Json::obj([("path", Json::from("/other_world_marker"))]))?;
        a.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("ball")),
                ("position", Json::arr([0.0, 3.0, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        for i in 0..200usize {
            a.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("faller_{i}").as_str())),
                    (
                        "position",
                        Json::arr([(i % 20) as f64 * 2.0, 50.0 + (i / 20) as f64 * 2.0, 0.0].into_iter().map(Json::Num)),
                    ),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                    ("body", Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(1.0))])),
                ]),
            )?;
        }
        let long_spec = Json::obj([
            ("name", Json::from("long")),
            ("ticks", Json::Num(1_000_000.0)),
            ("checkpoint_every", Json::Num(1000.0)),
            (
                "steps",
                Json::arr([Json::obj([
                    ("at", Json::Num(1.0)),
                    ("call", Json::from("world_query")),
                    ("args", Json::obj([("path_prefix", Json::from("/ball"))])),
                    ("expect", Json::obj([("total", Json::Num(1.0))])),
                ])]),
            ),
            (
                "end",
                Json::arr([Json::obj([
                    ("call", Json::from("world_query")),
                    ("args", Json::obj([("path_prefix", Json::from("/ball"))])),
                    ("expect", Json::obj([("total", Json::Num(1.0))])),
                ])]),
            ),
        ]);
        a.json("playtest_run", Json::obj([("spec", long_spec), ("wait_s", Json::Num(0.0))]))?;
        std::thread::sleep(Duration::from_millis(300));
        t.check(
            text(&a.json("playtest_report", Json::obj([("wait_s", Json::Num(0.0))]))?, "status") == Some("running"),
            "playtest is running",
        );
        let (e1, r1) = b.call_json("world_load", Json::obj([("name", Json::from("otherw")), ("force", Json::Bool(true))]))?;
        t.check(
            e1 && text(&r1, "error") == Some("playtest_running") && r1.get("retry_after_ms").is_some(),
            "world_load refused during playtest with retry_after_ms",
        );
        let (e2, r2) = b.call_json("save_read", Json::obj([("name", Json::from("whatever")), ("force", Json::Bool(true))]))?;
        t.check(e2 && text(&r2, "error") == Some("playtest_running"), "save_read refused during playtest");
        t.check(
            text(&a.json("playtest_report", Json::obj([("wait_s", Json::Num(0.0))]))?, "status") == Some("running"),
            "playtest stayed running across both refusals",
        );
        let cancel_rep = a.json("playtest_report", Json::obj([("cancel", Json::Bool(true))]))?;
        let cancelled = wait_playtest(&mut a, cancel_rep)?;
        t.check(text(&cancelled, "status") == Some("cancelled"), "starter cancelled playtest");
        let in_spec = Json::obj([
            ("name", Json::from("loads")),
            ("ticks", Json::Num(10.0)),
            (
                "steps",
                Json::arr([Json::obj([
                    ("at", Json::Num(1.0)),
                    ("call", Json::from("world_load")),
                    ("args", Json::obj([("name", Json::from("otherw")), ("force", Json::Bool(true))])),
                ])]),
            ),
        ]);
        let (e3, r3) = a.call_json("playtest_run", Json::obj([("spec", in_spec)]))?;
        t.check(e3 && r3.to_string().contains("world_load"), "spec calling world_load refused up front");
        a.close();
        b.close();
        let _ = eng.stop()?;
    }

    // 2. live Lex runs across world_load.
    {
        let mut eng = ProcEngine::start(&exe, port, &work.join("livelex.log"), &common, &work)?;
        let mut m = eng.mcp("ll")?;
        m.hello("ll", "lead", None)?;
        super::save::start_live(&mut m)?;
        m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(300.0))]))?;
        let shown = at(&m.json("lex_live", Json::obj([("action", Json::from("status")), ("set", Json::from("save_live"))]))?, "runs.0.shown")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let before = m
            .json("world_query", Json::obj([("path_prefix", Json::from("/lex_live")), ("limit", Json::Num(500.0))]))?
            .get("total")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        t.check(shown > 0 && before > shown, format!("live Lex run shows {shown} entities ({before} under /lex_live)"));
        m.json("world_save", Json::obj([("name", Json::from("w1")), ("overwrite", Json::Bool(true))]))?;
        let loaded = m.json("world_load", Json::obj([("name", Json::from("w1")), ("force", Json::Bool(true))]))?;
        let stopped: Vec<&str> = at(&loaded, "lex_live.stopped")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        t.check(stopped == ["save_live"], "world_load stopped save_live");
        t.check(
            at(&loaded, "lex_live.presentation_removed").and_then(Json::as_u64) == Some(before),
            "world_load removed /lex_live presentation entities",
        );
        let (ge, gone) = m.call_json("world_query", Json::obj([("path_prefix", Json::from("/lex_live")), ("limit", Json::Num(500.0))]))?;
        t.check(ge && text(&gone, "error") == Some("not_found"), "no orphan /lex_live entities remain");
        let runs_empty = m
            .json("lex_live", Json::obj([("action", Json::from("status"))]))?
            .get("runs")
            .and_then(Json::as_array)
            .is_none_or(<[Json]>::is_empty);
        t.check(runs_empty, "no live run remains after world_load");
        m.json(
            "lex_live",
            Json::obj([
                ("action", Json::from("start")),
                ("set", Json::from("save_live")),
                ("seed", Json::Num(3.0)),
                (
                    "present",
                    Json::arr([Json::obj([
                        ("tags", Json::arr([Json::from("enemy")])),
                        ("spawn", Json::obj([("shape", Json::from("sphere"))])),
                    ])]),
                ),
            ]),
        )?;
        m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(300.0))]))?;
        let st_shown = at(&m.json("lex_live", Json::obj([("action", Json::from("status")), ("set", Json::from("save_live"))]))?, "runs.0.shown")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let after = m
            .json("world_query", Json::obj([("path_prefix", Json::from("/lex_live")), ("limit", Json::Num(500.0))]))?
            .get("total")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        t.check(st_shown > 0 && after > 0, "restarted live Lex run shows entities again");
        m.close();
        let _ = eng.stop()?;
    }

    // 3. Playtest replays hash live Lex runs.
    let pt_spec = Json::obj([
        ("name", Json::from("livelex")),
        ("ticks", Json::Num(900.0)),
        ("checkpoint_every", Json::Num(300.0)),
        (
            "steps",
            Json::arr([Json::obj([
                ("at", Json::Num(1.0)),
                ("call", Json::from("world_spawn")),
                ("args", Json::obj([("shape", Json::from("cube")), ("name", Json::from("box"))])),
            ])]),
        ),
    ]);
    let rec = run_replay_probe(
        &exe,
        port,
        &work,
        "record",
        5,
        vec![
            ("spec", pt_spec),
            ("record", Json::from("livelex.json")),
            ("overwrite", Json::Bool(true)),
        ],
    )?;
    t.check(text(&rec, "status") == Some("passed"), "recorded playtest with live Lex run passed");
    let replay_doc = Json::parse(&std::fs::read_to_string(work.join("playtests/livelex.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let has_lex_live = replay_doc
        .get("checkpoints")
        .and_then(Json::as_array)
        .and_then(|arr| arr.first())
        .is_some_and(|c| c.to_string().contains("lex_live"));
    t.check(has_lex_live, "replay checkpoint hashes lex_live");
    let same = run_replay_probe(&exe, port, &work, "replay_same", 5, vec![("replay", Json::from("playtests/livelex.json"))])?;
    t.check(text(&same, "status") == Some("passed"), "matching live Lex rate replays passed");
    let diff = run_replay_probe(&exe, port, &work, "replay_diff", 50, vec![("replay", Json::from("playtests/livelex.json"))])?;
    let diff_str = diff.get("replay").unwrap_or(&diff).to_string();
    t.check(
        text(&diff, "status") == Some("diverged") && diff_str.contains("lex_live"),
        "differing live Lex rate diverges naming lex_live",
    );
    t.finish("world_load playtest refusal, live Lex cleanup and replay hashing verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coins_set_defines_rate_param_and_timer() {
        let doc = coins_set();
        assert_eq!(text(&doc, "name"), Some("coins"));
        assert_eq!(at(&doc, "items.rate.value").and_then(Json::as_u64), Some(5));
        assert_eq!(text(&doc, "items.tithe.kind"), Some("timer"));
    }
}
