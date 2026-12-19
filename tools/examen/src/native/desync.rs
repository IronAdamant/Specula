//! `desync_check`: run the same simulation twice and verify the engine reports where two runs
//! first differ (ported from `scripts/desync_check.py`).
//!
//! Spawns two headless release `specula` engines on `cx.port` and `cx.port + 1`, aligns their
//! paused clocks, runs `/mover` identically (must match) and then perturbed by +0.5 m at tick
//! `start + 40` (must diverge at `start + 41` with component `entity /mover: position`). Both
//! runs are also verified against their own journal replay (`desync_compare b: "replay"`). Writes
//! the combined report to `cx.out.join("desync_check.json")`.

use std::path::Path;

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{text, Cx};

const AT: u64 = 40;
const TICKS: u64 = 80;
const INTERACTIVE_PORT: u64 = 7471;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

/// Copies a file into `mcp`'s captures folder and returns the relative name to pass to tools
/// (mirrors `specula_mcp.share_file`).
fn share_file(mcp: &mut Mcp, path: &Path) -> Result<String, String> {
    let info = mcp.json(
        "engine_info",
        Json::obj([("response_format", Json::from("detailed"))]),
    )?;
    let captures = Path::new(
        text(&info, "captures").ok_or_else(|| format!("engine_info missing captures: {info}"))?,
    );
    std::fs::create_dir_all(captures).map_err(|e| format!("{}: {e}", captures.display()))?;
    let name = path
        .file_name()
        .ok_or_else(|| format!("trace path has no file name: {}", path.display()))?
        .to_string_lossy()
        .into_owned();
    let same_dir = match (path.canonicalize(), captures.canonicalize()) {
        (Ok(p), Ok(c)) => p.parent() == Some(c.as_path()),
        _ => path.parent() == Some(captures),
    };
    if same_dir {
        return Ok(name);
    }
    let shared = format!("shared_{name}");
    let dest = captures.join(&shared);
    std::fs::copy(path, &dest)
        .map_err(|e| format!("{} -> {}: {e}", path.display(), dest.display()))?;
    Ok(shared)
}

/// Pauses both clocks and steps each to the same aligned tick.
fn align(a: &mut Mcp, b: &mut Mcp) -> Result<u64, String> {
    let ta = a
        .json("time_control", Json::obj([("action", Json::from("pause"))]))?
        .get("tick")
        .and_then(Json::as_u64)
        .ok_or_else(|| "time_control pause missing tick on engine a".to_owned())?;
    let tb = b
        .json("time_control", Json::obj([("action", Json::from("pause"))]))?
        .get("tick")
        .and_then(Json::as_u64)
        .ok_or_else(|| "time_control pause missing tick on engine b".to_owned())?;
    let target = ta.max(tb) + 2;
    a.json(
        "time_control",
        Json::obj([
            ("action", Json::from("step")),
            ("ticks", Json::Num((target - ta) as f64)),
        ]),
    )?;
    b.json(
        "time_control",
        Json::obj([
            ("action", Json::from("step")),
            ("ticks", Json::Num((target - tb) as f64)),
        ]),
    )?;
    Ok(target)
}

/// Spawns `/mover` and moves it once per tick; with `at`, shifts X by +0.5 m from that tick on.
fn plain_run(m: &mut Mcp, ticks: u64, at: Option<u64>) -> Result<u64, String> {
    let start = m
        .json("time_control", Json::obj([("action", Json::from("info"))]))?
        .get("tick")
        .and_then(Json::as_u64)
        .ok_or_else(|| "time_control info missing tick".to_owned())?;
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("path", Json::from("/mover")),
        ]),
    )?;
    for i in 0..ticks {
        let tick = start + i;
        let x = i as f64 + if at.is_some_and(|a| tick >= a) { 0.5 } else { 0.0 };
        m.json(
            "world_set",
            Json::obj([
                ("path", Json::from("/mover")),
                ("position", Json::arr([Json::Num(x), Json::Num(0.0), Json::Num(0.0)])),
            ]),
        )?;
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
        )?;
    }
    Ok(start)
}

fn compare(a: &mut Mcp, b: &mut Mcp) -> Result<(Json, Json), String> {
    let trace = a.json("desync_trace", empty_obj())?;
    let file = text(&trace, "file").ok_or_else(|| format!("desync_trace missing file: {trace}"))?;
    let shared = share_file(b, Path::new(file))?;
    let result = b.json(
        "desync_compare",
        Json::obj([("a", Json::from(shared)), ("b", Json::from("live"))]),
    )?;
    Ok((result, trace))
}

fn check_replay(m: &mut Mcp, label: &str, side: &str) -> Result<Option<String>, String> {
    let mut replay = m.json(
        "desync_compare",
        Json::obj([("a", Json::from("live")), ("b", Json::from("replay"))]),
    )?;
    let mut steps = 0usize;
    while replay.get("done").and_then(Json::as_bool) == Some(false) {
        steps += 1;
        if steps > 1024 {
            return Ok(Some(format!(
                "{label}: run {side} replay comparison did not finish within {steps} pages"
            )));
        }
        let next = replay
            .get("next_from_tick")
            .cloned()
            .ok_or_else(|| format!("{label}: run {side} replay missing next_from_tick: {replay}"))?;
        replay = m.json(
            "desync_compare",
            Json::obj([
                ("a", Json::from("live")),
                ("b", Json::from("replay")),
                ("from_tick", next),
            ]),
        )?;
    }
    if replay.get("match").and_then(Json::as_bool) != Some(true) {
        return Ok(Some(format!(
            "{label}: run {side} doesn't match its own journal replay: {replay}"
        )));
    }
    Ok(None)
}

/// Evaluates one `desync_compare` result against identical or perturbed expectations.
pub fn eval_compare(
    result: &Json,
    start: u64,
    perturb: Option<u64>,
    game: bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    match perturb {
        None => {
            if result.get("match").and_then(Json::as_bool) != Some(true) {
                problems.push(format!("identical runs diverged: {result}"));
            }
        }
        Some(offset) => {
            let expected = start + offset + 1;
            let got = result.get("first_divergent_tick").and_then(Json::as_u64);
            if got != Some(expected) {
                problems.push(format!(
                    "perturbed run: expected the first divergent tick {expected}, got {got:?}"
                ));
            }
            let comps = result
                .get("components")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Json::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let wanted: &[&str] = if game {
                &["subsystem defences", "subsystem sim"]
            } else {
                &["entity /mover: position"]
            };
            for w in wanted {
                if !comps.contains(w) {
                    problems.push(format!(
                        "perturbed run: expected component '{w}' in {:?}",
                        result.get("components")
                    ));
                }
            }
        }
    }
    problems
}

pub fn desync_check(cx: &mut Cx) -> Result<String, String> {
    let ports = [cx.port, cx.port + 1];
    if ports.contains(&INTERACTIVE_PORT) {
        return Err("never run on 7471 (the interactive engine's port)".to_owned());
    }
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p specula",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let work = out.join("work");
    if work.exists() {
        remove_tree(&work)?;
    }
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;

    let mut report = Vec::new();
    let mut tally = Tally::new(cx);
    let run_res = (|| -> Result<(), String> {
        for (label, perturb) in [("identical", None), ("perturbed", Some(AT))] {
            let cap0 = work.join(format!("cap-{label}-0")).to_string_lossy().into_owned();
            let wld0 = work.join(format!("worlds-{label}-0")).to_string_lossy().into_owned();
            let cap1 = work.join(format!("cap-{label}-1")).to_string_lossy().into_owned();
            let wld1 = work.join(format!("worlds-{label}-1")).to_string_lossy().into_owned();
            let mut ea = ProcEngine::start(
                &exe,
                ports[0],
                &work.join(format!("{label}-0.log")),
                &["--headless", "--captures", &cap0, "--worlds", &wld0],
                &work,
            )?;
            let mut eb = ProcEngine::start(
                &exe,
                ports[1],
                &work.join(format!("{label}-1.log")),
                &["--headless", "--captures", &cap1, "--worlds", &wld1],
                &work,
            )?;
            let inner = (|| -> Result<(), String> {
                let mut a = ea.mcp(&format!("desync-{label}-0"))?;
                let mut b = eb.mcp(&format!("desync-{label}-1"))?;
                a.json("agent_hello", Json::obj([("name", Json::from("desync_a"))]))?;
                b.json("agent_hello", Json::obj([("name", Json::from("desync_b"))]))?;
                let start = align(&mut a, &mut b)?;
                plain_run(&mut a, TICKS, None)?;
                plain_run(&mut b, TICKS, perturb.map(|p| start + p))?;
                let (result, trace) = compare(&mut a, &mut b)?;
                tally.cx.say(format!(
                    "[{label}] trace {} ticks ({}..{}), {} entity changes, {} bytes",
                    trace.get("ticks").map(Json::to_string).unwrap_or_default(),
                    trace.get("from_tick").map(Json::to_string).unwrap_or_default(),
                    trace.get("to_tick").map(Json::to_string).unwrap_or_default(),
                    trace.get("entity_changes").map(Json::to_string).unwrap_or_default(),
                    trace.get("bytes").map(Json::to_string).unwrap_or_default(),
                ));
                tally.cx.say(format!(
                    "  -> match={} first_divergent_tick={} components={}",
                    result.get("match").map(Json::to_string).unwrap_or_default(),
                    result.get("first_divergent_tick").map(Json::to_string).unwrap_or_default(),
                    result.get("components").map(Json::to_string).unwrap_or_default(),
                ));
                for (side, m) in [("a", &mut a), ("b", &mut b)] {
                    let prob = check_replay(m, label, side)?;
                    let ok = prob.is_none();
                    tally.check(
                        ok,
                        prob.unwrap_or_else(|| format!("{label}: run {side} matches its own journal replay")),
                    );
                }
                let probs = eval_compare(&result, start, perturb, false);
                if probs.is_empty() {
                    tally.check(true, format!("{label}: desync_compare matched expectation"));
                } else {
                    for p in probs {
                        tally.check(false, p);
                    }
                }
                report.push((label.to_owned(), result));
                a.close();
                b.close();
                Ok(())
            })();
            let _ = ea.stop();
            let _ = eb.stop();
            inner?;
        }
        Ok(())
    })();

    let _ = remove_tree(&work);
    run_res?;

    let report_path = out.join("desync_check.json");
    let mut text_out = Json::Obj(report).to_pretty();
    text_out.push('\n');
    std::fs::write(&report_path, text_out)
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.finish("desync_check: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_identical_and_perturbed_compare_results() {
        let matched = Json::obj([("match", Json::Bool(true))]);
        assert!(eval_compare(&matched, 10, None, false).is_empty());

        let diverged = Json::obj([("match", Json::Bool(false))]);
        assert_eq!(eval_compare(&diverged, 10, None, false).len(), 1);

        let good_plain = Json::obj([
            ("match", Json::Bool(false)),
            ("first_divergent_tick", Json::Num(51.0)),
            ("components", Json::arr([Json::from("entity /mover: position")])),
        ]);
        assert!(eval_compare(&good_plain, 10, Some(40), false).is_empty());

        let wrong_tick = Json::obj([
            ("match", Json::Bool(false)),
            ("first_divergent_tick", Json::Num(50.0)),
            ("components", Json::arr([Json::from("entity /mover: position")])),
        ]);
        let errs = eval_compare(&wrong_tick, 10, Some(40), false);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].contains("expected the first divergent tick 51"));

        let good_game = Json::obj([
            ("match", Json::Bool(false)),
            ("first_divergent_tick", Json::Num(51.0)),
            (
                "components",
                Json::arr([
                    Json::from("subsystem defences"),
                    Json::from("subsystem sim"),
                ]),
            ),
        ]);
        assert!(eval_compare(&good_game, 10, Some(40), true).is_empty());

        let missing_comp = Json::obj([
            ("match", Json::Bool(false)),
            ("first_divergent_tick", Json::Num(51.0)),
            ("components", Json::arr([Json::from("subsystem economy")])),
        ]);
        assert_eq!(eval_compare(&missing_comp, 10, Some(40), true).len(), 2);
    }
}
