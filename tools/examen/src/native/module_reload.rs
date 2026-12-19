//! `module_reload_check`: live check of the module host (M3 exit proof, ported from
//! `scripts/module_reload.py`).
//!
//! Builds `games/ambulo` into a running headless engine as a granted lead, walks and jumps its
//! character, edits `WALK_SPEED` in place (always restored by [`RestoreFile`] even on error or
//! panic), verifies:
//! - a builder's `logic_build` files a proposal (`lead_only`) instead of building;
//! - a builder's `logic_unload` is refused (`lead_only`) and freezes that session
//!   (`session_frozen`) without freezing the editor;
//! - approving after the folder changed fails with `sources_changed`;
//! - approving the matching proposal reloads as generation 2 while keeping entity id, position,
//!   and state store (`jumps == 1`, `loads == 2`), and runs at the new speed;
//! - swapping the source file back and forth during an approved build fails with `sources_changed`
//!   and leaves generation 2 intact;
//! - three concurrent lead rebuild requests all succeed (`<= 3` Cargo runs);
//! - `logic_hook` `ambulo/launch` launches the player and logs its reason;
//! - `world_hash(verify: true)` matches the live hash, a `sight_frame` capture is saved,
//!   `engine_info` lists `ambulo`, shutdown is clean, and `games/ambulo/src/lib.rs` is restored
//!   byte-for-byte.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, url_for, Mcp, ProcEngine, RestoreFile, Tally};
use super::{at, text, Cx};
use crate::run::root;

const WALK_4: &[u8] = b"const WALK_SPEED: f32 = 4.0;";
const WALK_6: &[u8] = b"const WALK_SPEED: f32 = 6.0;";
const WALK_7: &[u8] = b"const WALK_SPEED: f32 = 7.0;";
const WALK_8: &[u8] = b"const WALK_SPEED: f32 = 8.0;";
const WALK_99: &[u8] = b"const WALK_SPEED: f32 = 99.0;";

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn read_vec3(v: &Json) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

/// Replaces the first occurrence of `needle` with `replacement`.
pub fn replace_once(src: &[u8], needle: &[u8], replacement: &[u8]) -> Option<Vec<u8>> {
    let pos = src.windows(needle.len()).position(|w| w == needle)?;
    let mut out = Vec::with_capacity(src.len() - needle.len() + replacement.len());
    out.extend_from_slice(&src[..pos]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&src[pos + needle.len()..]);
    Some(out)
}

fn step(mcp: &mut Mcp, ticks: u64) -> Result<(), String> {
    mcp.json(
        "time_control",
        Json::obj([
            ("action", Json::from("step")),
            ("ticks", Json::Num(ticks as f64)),
        ]),
    )?;
    Ok(())
}

fn build(mcp: &mut Mcp, approve: Option<&Json>) -> Result<(Json, bool), String> {
    let mut pairs = vec![("path", Json::from("games/ambulo"))];
    if let Some(pid) = approve {
        pairs.push(("approve", pid.clone()));
    }
    let (is_err, body) = mcp.call_json("logic_build", Json::obj(pairs))?;
    Ok((body, is_err))
}

fn player(mcp: &mut Mcp, tally: &mut Tally<'_>) -> Result<Json, String> {
    let q = mcp.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/ambulo")),
            ("tags", Json::arr([Json::from("player")])),
            (
                "fields",
                Json::arr([
                    Json::from("id"),
                    Json::from("path"),
                    Json::from("position"),
                    Json::from("props"),
                    Json::from("version"),
                ]),
            ),
        ]),
    )?;
    let items = q
        .get("entities")
        .or_else(|| q.get("items"))
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    if !tally.check(
        items.len() == 1,
        format!("one player entity (got {})", items.len()),
    ) {
        return Err(format!("expected one player entity, got {}", items.len()));
    }
    Ok(items[0].clone())
}

fn error_code_of(r: &Json) -> Option<&str> {
    text(r, "error").or_else(|| text(r, "reload_error.error"))
}

fn run_reload_flow(
    port: u64,
    restore: &RestoreFile,
    tally: &mut Tally<'_>,
) -> Result<Json, String> {
    let original = restore.original();
    let mut summary = empty_obj();
    let mut builder = Mcp::connect(&url_for(port), "module-builder", true, Some("all"))?;
    let mut editor = Mcp::connect(&url_for(port), "module-editor", true, Some("all"))?;
    builder.hello("ambulo-lead", "lead", None)?;
    editor.hello("ambulo-editor", "builder", None)?;

    let tools = builder.tools()?;
    tally.check(
        tools.iter().any(|t| t == "logic_build"),
        "the engine lists logic_build",
    );

    tally.cx.say("builder: logic_build games/ambulo");
    let (r, is_err) = build(&mut builder, None)?;
    let ok = !is_err && r.get("ok").and_then(Json::as_bool) == Some(true);
    if !tally.check(ok, format!("built and loaded ({:?})", r.get("error"))) {
        return Err(format!("first logic_build failed: {r}"));
    }
    tally.check(
        text(&r, "reload.status") == Some("running") && text(&r, "reload.event") == Some("load"),
        "module running, first load",
    );
    if let Some(t) = r.get("timings_ms") {
        summary.set("first_build_ms", t.clone());
        tally.cx.say(format!("  timings: {t}"));
    }

    // Walk, jump, land.
    builder.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let p0 = player(&mut builder, tally)?;
    let p0_pos = read_vec3(p0.get("position").unwrap_or(&Json::Null))
        .ok_or_else(|| format!("player missing position: {p0}"))?;
    builder.json(
        "logic_input",
        Json::obj([
            ("module", Json::from("ambulo")),
            ("actions", Json::obj([("move", Json::arr([Json::Num(1.0), Json::Num(0.0)]))])),
            ("ticks", Json::Num(30.0)),
        ]),
    )?;
    step(&mut builder, 30)?;
    let p1 = player(&mut builder, tally)?;
    let p1_pos = read_vec3(p1.get("position").unwrap_or(&Json::Null))
        .ok_or_else(|| format!("player missing position: {p1}"))?;
    let dx = p1_pos[0] - p0_pos[0];
    tally.check(
        (dx - 4.0).abs() < 0.2,
        format!("walked 4 m/s for 1 s (dx = {dx:.3})"),
    );
    builder.json(
        "logic_input",
        Json::obj([
            ("module", Json::from("ambulo")),
            ("actions", Json::obj([("jump", Json::Bool(true))])),
            ("ticks", Json::Num(1.0)),
        ]),
    )?;
    step(&mut builder, 5)?;
    let jump_y = at(&player(&mut builder, tally)?, "position.1")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    tally.check(jump_y > 0.3, "jumped");
    step(&mut builder, 40)?;
    let landed = player(&mut builder, tally)?;
    let landed_y = at(&landed, "position.1").and_then(Json::as_f64).unwrap_or(99.0);
    tally.check(landed_y.abs() < 0.006, format!("landed (y = {landed_y})"));

    // Proposal gating and session freeze.
    tally.cx.say("editor: WALK_SPEED 4 -> 8 and proposes it; the lead approves while the world runs");
    builder.json("time_control", Json::obj([("action", Json::from("resume"))]))?;
    let t0 = Instant::now();
    let edited = replace_once(original, WALK_4, WALK_8)
        .ok_or_else(|| "could not find WALK_SPEED = 4.0 in games/ambulo/src/lib.rs".to_owned())?;
    restore.write(&edited)?;
    let (r, is_err) = build(&mut editor, None)?;
    let is_prop = is_err
        && text(&r, "error") == Some("lead_only")
        && r.get("proposal").is_some_and(|p| p.as_object().is_some());
    if !tally.check(
        is_prop,
        format!(
            "a builder's logic_build builds nothing: it files a proposal ({})",
            r.to_string().chars().take(200).collect::<String>()
        ),
    ) {
        return Err(format!("builder proposal check failed: {r}"));
    }
    let pid = r
        .get("proposal")
        .and_then(|p| p.get("id"))
        .cloned()
        .ok_or_else(|| format!("proposal missing id: {r}"))?;

    let mut prober = Mcp::connect(&url_for(port), "module-prober", true, Some("all"))?;
    prober.hello("ambulo-prober", "builder", None)?;
    let u = prober.raw_call("logic_unload", Json::obj([("module", Json::from("ambulo"))]))?;
    let u_err = u.get("isError").and_then(Json::as_bool) == Some(true);
    tally.check(
        u_err && u.to_string().contains("lead_only"),
        "a builder can't unload the module",
    );
    let u2 = prober.raw_call("logic_status", empty_obj())?;
    let u2_err = u2.get("isError").and_then(Json::as_bool) == Some(true);
    tally.check(
        u2_err && u2.to_string().contains("session_frozen"),
        "... and the try froze the session that made it (session_frozen)",
    );
    prober.close();
    let ed_st = editor.raw_call("logic_status", empty_obj())?;
    tally.check(
        ed_st.get("isError").and_then(Json::as_bool) != Some(true),
        "the editor, who only proposed, is not frozen",
    );

    let listed = builder.json("logic_status", empty_obj())?;
    let proposals = listed
        .get("proposals")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    let saw_prop = proposals
        .iter()
        .any(|p| p.get("id") == Some(&pid) && text(p, "by") == Some("ambulo-editor"));
    tally.check(
        saw_prop,
        format!("the lead sees the proposal ({})", Json::arr(proposals.iter().cloned())),
    );

    let mut tampered = edited.clone();
    tampered.extend_from_slice(b"\n// changed after the proposal\n");
    restore.write(&tampered)?;
    let (r, is_err) = build(&mut builder, Some(&pid))?;
    tally.check(
        is_err && text(&r, "error") == Some("sources_changed"),
        format!("a folder changed since the proposal is refused ({:?})", r.get("error")),
    );

    restore.write(&edited)?;
    let (r, is_err) = build(&mut builder, Some(&pid))?;
    let edit_to_reload_ms = t0.elapsed().as_secs_f64() * 1000.0;
    tally.check(
        !is_err && text(&r, "approved.by") == Some("ambulo-editor"),
        format!(
            "the lead approved the proposal ({})",
            r.get("error").or_else(|| r.get("approved")).map(Json::to_string).unwrap_or_default()
        ),
    );
    summary.set(
        "proposal",
        Json::obj([
            ("id", pid),
            ("approved", r.get("approved").cloned().unwrap_or(Json::Null)),
        ]),
    );
    tally.check(
        !is_err
            && text(&r, "reload.event") == Some("reload")
            && at(&r, "reload.generation").and_then(Json::as_u64) == Some(2),
        "reloaded as generation 2",
    );

    builder.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let p2 = player(&mut builder, tally)?;
    tally.check(p2.get("id") == landed.get("id"), "same player entity across the reload");
    tally.check(p2.get("position") == landed.get("position"), "position kept across the reload");
    let status = builder.json(
        "logic_status",
        Json::obj([
            ("module", Json::from("ambulo")),
            ("detailed", Json::Bool(true)),
        ]),
    )?;
    let m0 = at(&status, "modules.0").cloned().unwrap_or(Json::Null);
    let jumps = at(&m0, "state.jumps").and_then(Json::as_u64);
    let loads = at(&m0, "state.loads").and_then(Json::as_u64);
    tally.check(
        jumps == Some(1) && loads == Some(2),
        format!("state store survived ({})", m0.get("state").map(Json::to_string).unwrap_or_default()),
    );

    let p2_pos = read_vec3(p2.get("position").unwrap_or(&Json::Null))
        .ok_or_else(|| format!("p2 missing position: {p2}"))?;
    builder.json(
        "logic_input",
        Json::obj([
            ("module", Json::from("ambulo")),
            ("actions", Json::obj([("move", Json::arr([Json::Num(1.0), Json::Num(0.0)]))])),
            ("ticks", Json::Num(15.0)),
        ]),
    )?;
    step(&mut builder, 15)?;
    let p3_x = at(&player(&mut builder, tally)?, "position.0")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    let dx2 = p3_x - p2_pos[0];
    tally.check(
        (dx2 - 4.0).abs() < 0.2,
        format!("new code: 8 m/s for 0.5 s (dx = {dx2:.3})"),
    );
    summary.set("edit_to_reload_ms", Json::Num(edit_to_reload_ms));
    summary.set("rebuild_timings_ms", r.get("timings_ms").cloned().unwrap_or(Json::Null));
    summary.set("reload_engine_ms", at(&r, "reload.timings_ms").cloned().unwrap_or(Json::Null));

    // Swap-during-build check (review R2 of m5-gmods).
    tally.cx.say("editor: proposes WALK_SPEED 7, then swaps the file back and forth while the lead's approved build runs");
    let proposed = replace_once(original, WALK_4, WALK_7).unwrap();
    let evil = replace_once(original, WALK_4, WALK_99).unwrap();
    restore.write(&proposed)?;
    let (r, is_err) = build(&mut editor, None)?;
    if !tally.check(
        is_err && r.get("proposal").is_some_and(|p| p.as_object().is_some()),
        format!(
            "proposed ({is_err}; {})",
            r.to_string().chars().take(400).collect::<String>()
        ),
    ) {
        return Err(format!("swap proposal failed: {r}"));
    }
    let swap_pid = r
        .get("proposal")
        .and_then(|p| p.get("id"))
        .cloned()
        .ok_or_else(|| format!("swap proposal missing id: {r}"))?;
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let src_bg = root().join("games").join("ambulo").join("src").join("lib.rs");
    let evil_bg = evil;
    let prop_bg = proposed;
    let swapper = thread::spawn(move || {
        while !stop_bg.load(Ordering::Relaxed) {
            let _ = std::fs::write(&src_bg, &evil_bg);
            thread::sleep(Duration::from_millis(30));
            let _ = std::fs::write(&src_bg, &prop_bg);
            thread::sleep(Duration::from_millis(30));
        }
    });
    thread::sleep(Duration::from_millis(100));
    let swap_res = build(&mut builder, Some(&swap_pid));
    stop.store(true, Ordering::Relaxed);
    let _ = swapper.join();
    let (r, is_err) = swap_res?;
    let code = error_code_of(&r).map(str::to_owned);
    tally.check(
        is_err && code.as_deref() == Some("sources_changed"),
        format!(
            "a swap during the approved build loads nothing ({code:?}; {})",
            r.to_string().chars().take(160).collect::<String>()
        ),
    );
    let after_swap = builder.json(
        "logic_status",
        Json::obj([
            ("module", Json::from("ambulo")),
            ("detailed", Json::Bool(true)),
        ]),
    )?;
    let loads_after = at(&after_swap, "modules.0.state.loads").and_then(Json::as_u64);
    tally.check(
        loads_after == Some(2),
        format!(
            "the module is the one approved before ({})",
            at(&after_swap, "modules.0.state").map(Json::to_string).unwrap_or_default()
        ),
    );
    summary.set(
        "swap_during_build",
        code.as_deref().map_or(Json::Null, Json::from),
    );

    // Three concurrent lead rebuild requests.
    tally.cx.say("three agents rebuild at once (WALK_SPEED 8 -> 6)");
    let before_status = builder.json("logic_status", empty_obj())?;
    let builds_before = at(&before_status, "builds.recent")
        .and_then(Json::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let walk6 = replace_once(original, WALK_4, WALK_6).unwrap();
    restore.write(&walk6)?;
    let mut handles = Vec::new();
    for i in 0..3 {
        let mut ag = Mcp::connect(&url_for(port), &format!("module-swarm-{i}"), true, Some("all"))?;
        ag.hello(&format!("swarm-{i}"), "lead", None)?;
        handles.push(thread::spawn(move || {
            let res = build(&mut ag, None);
            ag.close();
            res
        }));
    }
    let mut answers = Vec::with_capacity(3);
    for h in handles {
        let ans = h.join().map_err(|_| "concurrent build thread panicked".to_owned())??;
        answers.push(ans);
    }
    let merged: Vec<Json> = answers
        .iter()
        .map(|(a, _)| a.get("requests_merged").cloned().unwrap_or(Json::Null))
        .collect();
    let all_ok = answers
        .iter()
        .all(|(a, e)| !*e && a.get("ok").and_then(Json::as_bool) == Some(true));
    tally.check(all_ok, "all three builds answered ok");
    let after_status = builder.json("logic_status", empty_obj())?;
    let builds_after = at(&after_status, "builds.recent")
        .and_then(Json::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let runs = builds_after.saturating_sub(builds_before);
    tally.check(
        runs <= 3,
        format!(
            "{runs} cargo runs for 3 requests (requests_merged per answer: {})",
            Json::arr(merged.iter().cloned())
        ),
    );
    summary.set(
        "swarm_rebuild",
        Json::obj([
            ("requests_merged", Json::arr(merged)),
            ("cargo_runs", Json::Num(runs as f64)),
        ]),
    );

    // Native hook with a reason.
    tally.cx.say("native hook with a reason");
    let launched = builder.json(
        "logic_hook",
        Json::obj([
            ("hook", Json::from("ambulo/launch")),
            ("args", Json::obj([("speed", Json::Num(10.0))])),
            (
                "reason",
                Json::from("demo: a knockback launch has no Lex effect yet"),
            ),
        ]),
    )?;
    tally.check(
        launched.get("vy").and_then(Json::as_f64) == Some(10.0),
        "hook answered",
    );
    step(&mut builder, 3)?;
    let launched_y = at(&player(&mut builder, tally)?, "position.1")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    tally.check(launched_y > 0.5, "the hook launched the player");
    step(&mut builder, 60)?;
    let st = builder.json("logic_status", Json::obj([("module", Json::from("ambulo"))]))?;
    let hook_count = st
        .get("hook_counts")
        .and_then(|hc| hc.get("ambulo/launch"))
        .and_then(Json::as_u64);
    let last_reason = st
        .get("hook_uses")
        .and_then(Json::as_array)
        .and_then(|a| a.last())
        .and_then(|u| text(u, "reason"))
        .unwrap_or("");
    tally.check(
        hook_count == Some(1) && last_reason.starts_with("demo"),
        "hook use logged with its reason",
    );
    let mod0 = at(&st, "modules.0").cloned().unwrap_or(Json::Null);
    summary.set("tick_us", mod0.get("tick_us").cloned().unwrap_or(Json::Null));
    summary.set("generation", mod0.get("generation").cloned().unwrap_or(Json::Null));

    // Journal replay verification.
    let h = builder.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
    tally.check(
        at(&h, "verify.matches").and_then(Json::as_bool) == Some(true),
        format!(
            "the journal replays to the live hash ({})",
            h.get("verify").map(Json::to_string).unwrap_or_default()
        ),
    );

    // Capture the player with labels overlay.
    let pos = read_vec3(player(&mut builder, tally)?.get("position").unwrap_or(&Json::Null))
        .ok_or_else(|| "player missing position for capture".to_owned())?;
    let frame = builder.frame(Json::obj([
        ("width", Json::Num(960.0)),
        ("height", Json::Num(540.0)),
        ("eye", vec3([pos[0] + 4.0, 3.0, pos[2] + 6.0])),
        ("target", vec3([pos[0], 0.9, pos[2]])),
        ("overlays", Json::arr([Json::from("labels")])),
    ]))?;
    summary.set("capture", frame.get("image").cloned().unwrap_or(empty_obj()));
    tally.cx.say(format!(
        "  capture: {}",
        text(&frame, "image.path").unwrap_or("?")
    ));

    let info = builder.json("engine_info", empty_obj())?;
    let has_ambulo = info
        .get("modules")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|x| text(x, "name") == Some("ambulo")));
    tally.check(has_ambulo, "engine_info lists the module");

    builder.close();
    editor.close();
    Ok(summary)
}

pub fn module_reload_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build -p specula", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let src_path = root().join("games").join("ambulo").join("src").join("lib.rs");
    let restore = RestoreFile::snapshot(src_path.clone())?;
    let original_copy = restore.original().to_vec();

    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--captures",
        &captures_s,
        "--lead",
        "ambulo-lead",
        "--lead",
        "swarm-0",
        "--lead",
        "swarm-1",
        "--lead",
        "swarm-2",
        "--headless",
    ];
    let port = cx.port;
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &root())?;
    let mut tally = Tally::new(cx);
    let flow_res = run_reload_flow(port, &restore, &mut tally);
    let (exit_code, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(
        exit_code == Some(0) || val_errors == Some(0),
        format!("clean shutdown (exit {exit_code:?})"),
    );

    drop(restore);
    let after = std::fs::read(&src_path).map_err(|e| format!("{}: {e}", src_path.display()))?;
    tally.check(after == original_copy, "module source restored");

    let summary = flow_res?;
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish(format!("module_reload: passed; summary in {}", sum_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_walk_speed_constant_once() {
        let src = b"const WALK_SPEED: f32 = 4.0;\n// const WALK_SPEED: f32 = 4.0;\n";
        let out = replace_once(src, WALK_4, WALK_8).unwrap();
        let text = std::str::from_utf8(&out).unwrap();
        assert!(text.starts_with("const WALK_SPEED: f32 = 8.0;\n"));
        assert!(text.contains("// const WALK_SPEED: f32 = 4.0;"));
        assert!(replace_once(b"nothing here", WALK_4, WALK_8).is_none());
    }

    #[test]
    fn extracts_error_code_from_top_or_reload_error() {
        let top = Json::obj([("error", Json::from("sources_changed"))]);
        assert_eq!(error_code_of(&top), Some("sources_changed"));
        let nested = Json::obj([(
            "reload_error",
            Json::obj([("error", Json::from("sources_changed"))]),
        )]);
        assert_eq!(error_code_of(&nested), Some("sources_changed"));
        assert_eq!(error_code_of(&empty_obj()), None);
    }

    #[test]
    fn ambulo_source_contains_expected_walk_speed_constant() {
        let path = root().join("games").join("ambulo").join("src").join("lib.rs");
        if !path.is_file() {
            return;
        }
        let bytes = std::fs::read(&path).unwrap();
        assert!(replace_once(&bytes, WALK_4, WALK_8).is_some());
    }
}
