//! `balance_check`: balance lab live check, ported from `scripts/balance_check.py`.
//!
//! Starts a headless release `specula` engine, imports Sepulcra's Lex slice, and verifies:
//! 1. `balance_targets`, `balance_sweep`, and `balance_tune` are listed, targets bind cleanly to
//!    the set, and an archetype typo is caught with `unknown_ref` and a suggestion,
//! 2. `balance_sweep` over a grid of `runner_hp` produces identical points on 1 thread and many,
//!    flags `needs_human_playtest: true`, and keeps a bystander's `world_list` latency low while
//!    the sweep runs off the engine thread,
//! 3. `balance_tune` runs as a kept job across two calls (7 evals each), hits every target on
//!    training and held-out seeds, and refuses another agent with `job_owned`,
//! 4. `slice_styles.targets.json` reports all three play styles, catches `runner_hp = 118` losing
//!    the `braziers` build, lists individual runs when `runs: true` (including 48 runs/point), and
//!    refuses > 128 runs/point with the cap error.
//!
//! Writes its JSON report to `cx.out.join("balance_check.json")`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const SET: &str = "sepulcra_slice";
const TARGETS: &str = "games/sepulcra/lex/slice.targets.json";
const STYLES: &str = "games/sepulcra/lex/slice_styles.targets.json";
const GRID_HP: [f64; 5] = [26.0, 60.0, 100.0, 118.0, 140.0];

fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn probe_world_list(m: &mut Mcp) -> Result<f64, String> {
    let t0 = Instant::now();
    m.json("world_list", Json::obj([("limit", Json::Num(5.0))]))?;
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

fn mutate_target_typo(doc: &Json) -> Result<Json, String> {
    let mut cloned = doc.clone();
    let targets = match &mut cloned {
        Json::Obj(pairs) => pairs
            .iter_mut()
            .find(|(k, _)| k == "targets")
            .and_then(|(_, v)| match v {
                Json::Arr(a) => Some(a),
                _ => None,
            })
            .ok_or_else(|| "targets file missing targets array".to_owned())?,
        _ => return Err("targets file is not a JSON object".to_owned()),
    };
    let t2 = targets
        .get_mut(2)
        .ok_or_else(|| "targets file missing targets[2]".to_owned())?;
    if !t2.set("archetype", Json::from("runer")) {
        return Err("targets[2] is not a JSON object".to_owned());
    }
    Ok(cloned)
}

fn is_truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Num(n) => *n != 0.0,
        Json::Str(s) => !s.is_empty(),
        Json::Arr(a) => !a.is_empty(),
        Json::Obj(o) => !o.is_empty(),
    }
}

fn grid_json() -> Json {
    Json::obj([("runner_hp", Json::arr(GRID_HP.into_iter().map(Json::Num)))])
}

fn run_checks(
    lab: &mut Mcp,
    other: Mcp,
    t: &mut Tally<'_>,
    report: &mut Json,
) -> Result<(), String> {
    let mut other = Some(other);
    let tools = lab.tools()?;
    let listed_ok = ["balance_targets", "balance_sweep", "balance_tune"]
        .iter()
        .all(|name| tools.iter().any(|x| x == name));
    t.check(listed_ok, "the three balance tools are listed");

    let repo = root();
    let slice_path = repo.join("games").join("sepulcra").join("lex").join("slice.lex.json");
    let slice_text = std::fs::read_to_string(&slice_path)
        .map_err(|e| format!("{}: {e}", slice_path.display()))?;
    let slice_doc = Json::parse(&slice_text)
        .map_err(|e| format!("{}: {e}", slice_path.display()))?;
    let imported = lab.json(
        "lex_import",
        Json::obj([("set", Json::from(SET)), ("document", slice_doc)]),
    )?;
    t.check(
        imported.get("valid").and_then(Json::as_bool) == Some(true),
        "the slice is imported",
    );

    // 1. balance_targets + typo suggestion.
    let bound = lab.json(
        "balance_targets",
        Json::obj([
            ("targets_file", Json::from(TARGETS)),
            ("set", Json::from(SET)),
        ]),
    )?;
    let has_runner_hp = bound
        .get("params")
        .and_then(Json::as_array)
        .is_some_and(|ps| ps.iter().any(|p| text(p, "id") == Some("runner_hp")));
    t.check(
        bound.get("valid").and_then(Json::as_bool) == Some(true) && has_runner_hp,
        "targets bind to the set; runner_hp is tunable",
    );

    let targets_path = repo.join(TARGETS);
    let targets_text = std::fs::read_to_string(&targets_path)
        .map_err(|e| format!("{}: {e}", targets_path.display()))?;
    let targets_doc = Json::parse(&targets_text)
        .map_err(|e| format!("{}: {e}", targets_path.display()))?;
    let bad_doc = mutate_target_typo(&targets_doc)?;
    let (is_err, err_json) = lab.call_json(
        "balance_targets",
        Json::obj([("targets", bad_doc), ("set", Json::from(SET))]),
    )?;
    let diag_code = at(&err_json, "diagnostics.0.code").and_then(Json::as_str);
    let diag_sugg = at(&err_json, "diagnostics.0.suggestion")
        .and_then(Json::as_str)
        .unwrap_or("");
    t.check(
        is_err && diag_code == Some("unknown_ref") && diag_sugg.contains("runner"),
        format!("a typo is caught with a suggestion ({diag_sugg})"),
    );

    // 2. Grid sweep determinism (1 thread vs default) and bystander latency.
    let grid = grid_json();
    let one = lab.json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(TARGETS)),
            ("grid", grid.clone()),
            ("threads", Json::Num(1.0)),
        ]),
    )?;
    let mut probe_client = other.take().ok_or_else(|| "bystander client missing".to_owned())?;
    let mut idle = Vec::with_capacity(20);
    for _ in 0..20 {
        idle.push(probe_world_list(&mut probe_client)?);
    }
    let done = Arc::new(AtomicBool::new(false));
    let done_bg = Arc::clone(&done);
    let handle = std::thread::spawn(move || -> Result<(Mcp, Vec<f64>), String> {
        let mut lats = Vec::new();
        while !done_bg.load(Ordering::Relaxed) {
            lats.push(probe_world_list(&mut probe_client)?);
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok((probe_client, lats))
    });
    let many_res = lab.json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(TARGETS)),
            ("grid", grid),
        ]),
    );
    done.store(true, Ordering::Relaxed);
    let (returned_other, latencies) = handle
        .join()
        .map_err(|_| "bystander probe thread panicked".to_owned())??;
    other = Some(returned_other);
    let many = many_res?;

    let one_pts = one.get("points");
    let many_pts = many.get("points");
    let many_threads = many.get("threads").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        one_pts.is_some() && one_pts == many_pts,
        format!("the same numbers on 1 thread and on {many_threads}"),
    );
    t.check(
        one.get("needs_human_playtest").and_then(Json::as_bool) == Some(true),
        "results are flagged needs_human_playtest",
    );
    let one_rps = one.get("runs_per_s").cloned().unwrap_or(Json::Null);
    let many_rps = many.get("runs_per_s").cloned().unwrap_or(Json::Null);
    t.cx.say(format!(
        "  sweep: {:?} runs, 1 thread {one_rps} runs/s, {many_threads} threads {many_rps} runs/s",
        many.get("runs"),
    ));
    let idle_med = median(&idle);
    let lat_med = median(&latencies);
    let lat_max = latencies.iter().copied().fold(0.0_f64, f64::max);
    t.cx.say(format!(
        "  bystander world_list: idle median {idle_med:.1} ms; during the sweep {} calls, median {lat_med:.1} ms, max {lat_max:.1} ms",
        latencies.len(),
    ));
    t.check(
        !latencies.is_empty() && lat_med < idle_med * 5.0 + 25.0,
        "other agents' calls still answer during a sweep (the engine thread isn't doing the work)",
    );
    report.set(
        "sweep",
        Json::obj([
            ("runs", many.get("runs").cloned().unwrap_or(Json::Null)),
            ("runs_per_s_1", one_rps),
            ("runs_per_s_many", many_rps),
            ("threads", Json::Num(many_threads as f64)),
            (
                "bystander_ms",
                Json::obj([
                    ("idle_median", Json::Num(idle_med)),
                    ("median", Json::Num(lat_med)),
                    ("max", Json::Num(lat_max)),
                ]),
            ),
        ]),
    );
    if let Some(pts) = many.get("points").and_then(Json::as_array) {
        for p in pts {
            if let Some(tomb) = p
                .get("targets")
                .and_then(Json::as_array)
                .and_then(|ts| ts.iter().find(|x| text(x, "id") == Some("tombstones_left")))
            {
                t.cx.say(format!(
                    "    runner_hp {:?}: loss {:?}, tombstones {:?} +- {:?}, hit {:?}",
                    at(p, "params.runner_hp"),
                    p.get("loss"),
                    tomb.get("mean"),
                    tomb.get("stdev"),
                    p.get("hit"),
                ));
            }
        }
    }

    // 3. balance_tune kept job across two calls + job_owned check.
    let tune = Json::arr([Json::obj([
        ("param", Json::from("runner_hp")),
        ("min", Json::Num(40.0)),
        ("max", Json::Num(160.0)),
        ("step", Json::Num(1.0)),
    ])]);
    let a = lab.json(
        "balance_tune",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(TARGETS)),
            ("tune", tune),
            ("budget", Json::Num(14.0)),
            ("seed", Json::Num(7.0)),
            ("job", Json::from("proof")),
            ("evals", Json::Num(7.0)),
        ]),
    )?;
    t.check(
        a.get("evaluations").and_then(Json::as_u64) == Some(7)
            && a.get("done").and_then(Json::as_bool) == Some(false),
        "the first call ran 7 evaluations and kept the job",
    );
    let b = lab.json(
        "balance_tune",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(TARGETS)),
            ("job", Json::from("proof")),
        ]),
    )?;
    t.check(
        b.get("done").and_then(Json::as_bool) == Some(true)
            && b.get("evaluations").and_then(Json::as_u64) == Some(14),
        "the second call finished the job",
    );
    let best = b.get("best").cloned().unwrap_or(Json::Null);
    let held = b.get("held_out").cloned().unwrap_or(Json::Null);
    t.cx.say(format!(
        "  tuned: {:?} train loss {:?} hit {:?}; held-out loss {:?} hit {:?}",
        best.get("params"),
        best.get("loss"),
        best.get("hit"),
        held.get("loss"),
        b.get("held_out_hit"),
    ));
    t.check(
        best.get("hit").and_then(Json::as_bool) == Some(true),
        "the best point hits every target on the training seeds",
    );
    t.check(
        b.get("held_out_hit").and_then(Json::as_bool) == Some(true),
        "and on the held-out seeds",
    );

    let mut other_c = other.take().ok_or_else(|| "bystander client missing".to_owned())?;
    let (owned_err, owned_json) = other_c.call_json(
        "balance_tune",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(TARGETS)),
            ("job", Json::from("proof")),
        ]),
    )?;
    t.check(
        owned_err && owned_json.to_string().contains("job_owned"),
        "another agent can't continue the job",
    );
    report.set(
        "tune",
        Json::obj([
            ("best", best),
            ("held_out", held),
            (
                "seconds",
                Json::arr([
                    a.get("seconds").cloned().unwrap_or(Json::Null),
                    b.get("seconds").cloned().unwrap_or(Json::Null),
                ]),
            ),
        ]),
    );

    // 4. Multiple play styles and per-run listings.
    let st = lab.json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(STYLES)),
            ("points", Json::arr([Json::obj([("runner_hp", Json::Num(118.0))])])),
        ]),
    )?;
    let p0 = at(&st, "points.0").ok_or_else(|| format!("styles sweep missing points.0: {st}"))?;
    let policies = p0.get("policies").and_then(Json::as_array).map_or(&[][..], |a| a);
    let names: Vec<&str> = policies.iter().filter_map(|q| text(q, "policy")).collect();
    t.check(
        names == ["dust_gated", "braziers", "rusher"],
        format!("each play style's numbers are listed ({names:?})"),
    );
    let brz_lost = policies
        .iter()
        .find(|q| text(q, "policy") == Some("braziers"))
        .and_then(|q| at(q, "outcomes.lost"))
        .is_some_and(is_truthy);
    t.check(
        p0.get("hit").and_then(Json::as_bool) == Some(false) && brz_lost,
        "runner_hp 118 (tuned for one build order) loses the brazier build: the point misses",
    );

    let listed = lab.json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(STYLES)),
            (
                "points",
                Json::arr([Json::obj([
                    ("runner_hp", Json::Num(61.0)),
                    ("shambler_hp", Json::Num(139.0)),
                ])]),
            ),
            ("seeds", Json::arr([Json::Num(10001.0), Json::Num(10002.0)])),
            ("runs", Json::Bool(true)),
        ]),
    )?;
    let runs = at(&listed, "points.0.runs_listed")
        .and_then(Json::as_array)
        .map_or(&[][..], |a| a);
    let listed_policies = listed
        .get("policies")
        .and_then(Json::as_array)
        .map_or(0, <[Json]>::len);
    let runs_ok = runs.len() == 6
        && listed_policies == 3
        && runs.iter().all(|r| {
            r.get("applied").is_some_and(is_truthy) && r.get("outcome").is_some_and(is_truthy)
        });
    t.check(
        runs_ok,
        format!("runs: true lists each run with the steps it applied ({} runs)", runs.len()),
    );

    let (train_err, _) = lab.call_json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(STYLES)),
            ("seeds", Json::from("train")),
            ("runs", Json::Bool(true)),
            (
                "points",
                Json::arr([
                    Json::obj([("runner_hp", Json::Num(61.0))]),
                    Json::obj([("runner_hp", Json::Num(61.0))]),
                ]),
            ),
        ]),
    )?;
    t.check(
        !train_err,
        "runs: true with 48 runs a point (16 seeds x 3 styles) is answered",
    );

    let (cap_err, cap_json) = lab.call_json(
        "balance_sweep",
        Json::obj([
            ("set", Json::from(SET)),
            ("targets_file", Json::from(STYLES)),
            ("seeds", Json::arr((1..50).map(|i| Json::Num(f64::from(i))))),
            ("runs", Json::Bool(true)),
        ]),
    )?;
    t.check(
        cap_err && cap_json.to_string().contains("at most 128"),
        "a point with more runs than can be listed is refused with the cap",
    );

    let style_summary: Vec<(String, Json)> = policies
        .iter()
        .filter_map(|q| {
            Some((
                text(q, "policy")?.to_owned(),
                Json::obj([
                    ("loss", q.get("loss").cloned().unwrap_or(Json::Null)),
                    ("hit", q.get("hit").cloned().unwrap_or(Json::Null)),
                    ("outcomes", q.get("outcomes").cloned().unwrap_or(Json::Null)),
                ]),
            ))
        })
        .collect();
    report.set(
        "styles",
        Json::obj([("runner_hp_118", Json::Obj(style_summary))]),
    );
    other_c.close();
    Ok(())
}

pub fn balance_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found (cargo build --release -p specula)",
            exe.display()
        ));
    }
    let work = cx.out.clone();
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let worlds_s = work.join("worlds").to_string_lossy().into_owned();
    let caps_s = work.join("captures").to_string_lossy().into_owned();
    let args = ["--headless", "--worlds", &worlds_s, "--captures", &caps_s];
    let mut t = Tally::new(cx);
    let mut report = Json::obj([] as [(&str, Json); 0]);
    let res = {
        let mut eng = ProcEngine::start(&exe, t.cx.port, &work.join("engine.log"), &args, &root())?;
        let inner = (|| -> Result<(), String> {
            let mut lab = eng.mcp("balance-lab")?;
            let mut other = eng.mcp("balance-other")?;
            lab.hello("tuner", "builder", None)?;
            other.hello("bystander", "builder", None)?;
            let out_r = run_checks(&mut lab, other, &mut t, &mut report);
            lab.close();
            out_r
        })();
        let _ = eng.stop()?;
        inner
    };
    let report_path = work.join("balance_check.json");
    let mut text_out = report.to_pretty();
    text_out.push('\n');
    std::fs::write(&report_path, text_out)
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    t.cx.say(format!("report: {}", report_path.display()));
    res?;
    t.finish("balance_check: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_sorts_without_mutating_input() {
        let data = [30.0, 5.0, 12.0, 20.0, 1.0];
        assert_eq!(median(&data), 12.0);
        assert_eq!(data[0], 30.0);
        assert_eq!(median(&[]), 0.0);
    }

    #[test]
    fn mutate_target_typo_updates_third_entry_only() {
        let doc = Json::obj([(
            "targets",
            Json::arr([
                Json::obj([("archetype", Json::from("a"))]),
                Json::obj([("archetype", Json::from("b"))]),
                Json::obj([("archetype", Json::from("runner"))]),
            ]),
        )]);
        let bad = mutate_target_typo(&doc).unwrap();
        assert_eq!(text(&bad, "targets.0.archetype"), Some("a"));
        assert_eq!(text(&bad, "targets.2.archetype"), Some("runer"));
        assert_eq!(text(&doc, "targets.2.archetype"), Some("runner"));
    }

    #[test]
    fn grid_json_matches_script_hp_values() {
        let g = grid_json();
        let vals: Vec<u64> = at(&g, "runner_hp")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .filter_map(Json::as_u64)
            .collect();
        assert_eq!(vals, vec![26, 60, 100, 118, 140]);
    }
}
