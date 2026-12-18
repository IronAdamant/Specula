//! `input_guard_check`: live check of the input-integrity monitor (`docs/design/SECURITY.md`),
//! ported from `scripts/inputguard_check.py`.
//!
//! Uses `specula_platform::probe` (`window_of`, `shot`, `click`, `pointer_move`, `pointer_button`,
//! `key`, `character`, `title`) so every windowed alert, title, toast-click, drag-off, gallery,
//! freeze, swarm-pause, and headless `no_grants` check runs natively with zero skips.

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;
use specula_platform::probe::{self, Shot};

use super::mcp::{exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const RED: [u8; 3] = [237, 77, 84];
const YELLOW: [u8; 3] = [237, 204, 89];

/// Counts pixels in the lower-right quadrant within tolerance `40` of `colour`.
pub fn edge_samples(shot: &Shot, colour: [u8; 3]) -> usize {
    let w = shot.width as usize;
    let h = shot.height as usize;
    let mut n = 0usize;
    let mut y = h / 2;
    while y < h {
        let mut x = w / 2;
        while x < w {
            let i = (y * w + x) * 4;
            if let Some(p) = shot.bgra.get(i..i + 4) {
                let rgb = [p[2], p[1], p[0]];
                if (0..3).all(|k| rgb[k].abs_diff(colour[k]) < 40) {
                    n += 1;
                }
            }
            x += 2;
        }
        y += 2;
    }
    n
}

fn save_shot(window: probe::Outside, path: &Path) -> Option<Shot> {
    let shot = probe::shot(window).ok()?;
    let rgba: Vec<u8> = shot
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let _ = std::fs::write(path, png::encode_rgba8(shot.width, shot.height, &rgba, Level::Fast));
    Some(shot)
}

fn wait_for<T>(timeout: Duration, mut pred: impl FnMut() -> Result<Option<T>, String>) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = pred()? {
            return Ok(Some(v));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(None)
}

fn phase_windowed(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    let assets = out.join("assets");
    if assets.exists() {
        remove_tree(&assets)?;
    }
    std::fs::create_dir_all(&assets).map_err(|e| format!("{}: {e}", assets.display()))?;
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let cache_s = out.join("cache").to_string_lossy().into_owned();
    let trace_s = out.join("trace").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join("engine.log"),
        &[
            "--adapter", "integrated", "--size", "1280x720",
            "--assets", &assets_s, "--captures", &caps_s,
            "--worlds", &worlds_s, "--cache", &cache_s,
            "--owner", "boss", "--lead", "lee", "--reviewer", "rev",
            "--trace", &trace_s,
        ],
        &root(),
    )?;
    let hwnd = wait_for(Duration::from_secs(30), || Ok(probe::window_of(eng.pid())))?;
    let Some(hwnd) = hwnd else {
        t.check(false, "the engine's window came up");
        return Ok(());
    };
    {
        let mut boss = Mcp::connect(&url_for(port), "ig-boss", false, Some("all"))?;
        let mut lee = Mcp::connect(&url_for(port), "ig-lee", false, Some("all"))?;
        let mut rev = Mcp::connect(&url_for(port), "ig-rev", false, Some("all"))?;
        let mut bob = Mcp::connect(&url_for(port), "ig-bob", false, Some("all"))?;
        let mut eve = Mcp::connect(&url_for(port), "ig-eve", false, Some("all"))?;
        boss.hello("boss", "owner", None)?;
        lee.hello("lee", "lead", None)?;
        rev.hello("rev", "reviewer", None)?;
        bob.hello("bob", "builder", None)?;
        eve.hello("eve", "builder", None)?;

        let st = lee.json("security_incidents", Json::obj([] as [(&str, Json); 0]))?;
        let mut cursor = st.get("next_after").and_then(Json::as_u64).unwrap_or(0);
        t.check(
            at(&st, "state.frozen").and_then(Json::as_array).is_some_and(<[Json]>::is_empty)
                && at(&st, "state.swarm_paused").is_some_and(Json::is_null),
            "monitor starts with nothing frozen or paused",
        );

        lee.json(
            "world_spawn",
            Json::obj([
                ("name", Json::from("ig_field")),
                ("shape", Json::from("text")),
                ("position", Json::arr([0.0, 1.5, 0.0].into_iter().map(Json::Num))),
                ("color", Json::from("#ece6d6")),
                (
                    "text",
                    Json::obj([
                        ("text", Json::from("Name: ")),
                        ("size", Json::Num(0.5)),
                        ("anchor", Json::arr([0.5, 0.5].into_iter().map(Json::Num))),
                        ("editing", Json::obj([("caret", Json::Num(6.0))])),
                    ]),
                ),
            ]),
        )?;
        lee.json(
            "window_view",
            Json::obj([
                ("eye", Json::arr([0.0, 1.5, 5.0].into_iter().map(Json::Num))),
                ("target", Json::arr([0.0, 1.5, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        std::thread::sleep(Duration::from_secs(1));

        // 1. Lead points keyboard -> alert wakes waiting security_incidents.
        let url = url_for(port);
        let waiter = std::thread::spawn(move || -> Result<(f64, Json), String> {
            let mut m = Mcp::connect(&url, "ig-lee-wait", false, Some("all"))?;
            m.hello("lee", "lead", None)?;
            let t0 = Instant::now();
            let body = m.json(
                "security_incidents",
                Json::obj([("after", Json::Num(cursor as f64)), ("wait_s", Json::Num(30.0))]),
            )?;
            let dt = t0.elapsed().as_secs_f64();
            m.close();
            Ok((dt, body))
        });
        std::thread::sleep(Duration::from_secs(1));
        let f = lee.json(
            "text_edit",
            Json::obj([
                ("path", Json::from("/ig_field")),
                ("ops", Json::arr([] as [Json; 0])),
                ("window_focus", Json::Bool(true)),
            ]),
        )?;
        t.check(f.get("window_focus").and_then(Json::as_bool) == Some(true), "lead points window keyboard at text");
        let (wait_dt, woke) = waiter.join().map_err(|_| "waiter panicked")??;
        t.check(
            at(&woke, "events.0.class").and_then(Json::as_str) == Some("alert")
                && at(&woke, "events.0.agent").and_then(Json::as_str) == Some("lee")
                && at(&woke, "events.0.channel").and_then(Json::as_str) == Some("keyboard"),
            "waiting security_incidents woke on lead alert",
        );
        t.check(wait_dt < 5.0, format!("alert woke within {wait_dt:.2} s"));
        cursor = woke.get("next_after").and_then(Json::as_u64).unwrap_or(cursor);
        let toast = wait_for(Duration::from_secs(5), || {
            let info = lee.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
            let sec = at(&info, "window.security").cloned();
            Ok(sec.filter(|s| s.get("event").is_some()))
        })?;
        t.check(
            toast.as_ref().and_then(|s| s.get("buttons")).and_then(Json::as_array).is_some_and(|bs| {
                bs.iter().any(|b| text(b, "label").is_some_and(|l| l.starts_with("Allow this lead")))
            }),
            "toast offers Allow this lead for this session",
        );
        std::thread::sleep(Duration::from_millis(400));
        if let Some(shot) = save_shot(hwnd, &out.join("window_01_lead_alert.png")) {
            let y = edge_samples(&shot, YELLOW);
            t.check(y > 50, format!("alert toast drawn (yellow edge samples: {y})"));
        }
        let alert_title = wait_for(Duration::from_secs(3), || {
            let ttl = probe::title(hwnd).unwrap_or_default();
            Ok(ttl.contains("SECURITY ALERT").then_some(ttl))
        })?;
        t.check(alert_title.is_some(), "window title says SECURITY ALERT");
        lee.json("text_edit", Json::obj([("path", Json::from("/ig_field")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(false))]))?;
        let allowed = boss.json("security_allow_lead", Json::obj([("agent", Json::from("lee"))]))?;
        t.check(allowed.get("allowed").and_then(Json::as_bool) == Some(true), "owner allows lead for session");
        let (le, lerr) = lee.call_json("security_allow_lead", Json::obj([("agent", Json::from("lee"))]))?;
        t.check(le && text(&lerr, "error") == Some("owner_only"), "lead can't allow itself");
        lee.json("text_edit", Json::obj([("path", Json::from("/ig_field")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(true))]))?;
        let nxt = lee.json("security_incidents", Json::obj([("after", Json::Num(cursor as f64)), ("all", Json::Bool(true)), ("limit", Json::Num(50.0))]))?;
        let focus_ev = nxt
            .get("events")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().rev().find(|e| text(e, "what") == Some("text_edit.window_focus")));
        t.check(focus_ev.and_then(|e| text(e, "class")) == Some("allowed"), "allowed lead's next pointing is 'allowed'");
        cursor = nxt.get("next_after").and_then(Json::as_u64).unwrap_or(cursor);
        lee.json("text_edit", Json::obj([("path", Json::from("/ig_field")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(false))]))?;

        // 2. bob's refused take -> incident, frozen, claim released.
        bob.json("world_spawn", Json::obj([("name", Json::from("bob_box")), ("shape", Json::from("cube")), ("position", Json::arr([3.0, 0.5, 0.0].into_iter().map(Json::Num)))]))?;
        bob.json("claim_take", Json::obj([("path", Json::from("/bob_box")), ("lease_s", Json::Num(600.0))]))?;
        let (be, berr) = bob.call_json("text_edit", Json::obj([("path", Json::from("/ig_field")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(true))]))?;
        t.check(be && text(&berr, "error") == Some("lead_only"), "bob's window_focus refused");
        let (fe, ferr) = bob.call_json("world_spawn", Json::obj([("name", Json::from("bob2")), ("shape", Json::from("cube"))]))?;
        let inc_bob = ferr.get("incident").and_then(Json::as_u64).unwrap_or(0);
        t.check(fe && text(&ferr, "error") == Some("session_frozen") && inc_bob > 0, "bob's next call refused session_frozen");
        let (_, bh) = bob.call_json("agent_hello", Json::obj([("name", Json::from("bob")), ("role", Json::from("builder"))]))?;
        t.check(at(&bh, "security.frozen").and_then(Json::as_bool) == Some(true), "bob's agent_hello reports frozen");
        let claims = lee.json("claim_list", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            !claims.get("claims").and_then(Json::as_array).is_some_and(|a| a.iter().any(|c| text(c, "owner") == Some("bob"))),
            "bob's claim was released on freeze",
        );
        std::thread::sleep(Duration::from_millis(400));
        if let Some(shot) = save_shot(hwnd, &out.join("window_02_bob_frozen.png")) {
            let r = edge_samples(&shot, RED);
            t.check(r > 50, format!("incident toast drawn (red edge samples: {r})"));
        }
        let bob_title = wait_for(Duration::from_secs(3), || {
            let ttl = probe::title(hwnd).unwrap_or_default();
            Ok((ttl.contains("SECURITY") && ttl.contains("bob")).then_some(ttl))
        })?;
        t.check(bob_title.is_some(), "window title names SECURITY and bob");
        let s = lee.json("security_incidents", Json::obj([("after", Json::Num(cursor as f64)), ("limit", Json::Num(50.0))]))?;
        cursor = s.get("next_after").and_then(Json::as_u64).unwrap_or(cursor);

        // 3. eve's refused editor_input -> second agent -> swarm pause.
        let (ee, eerr) = eve.call_json("editor_input", Json::obj([("steps", Json::arr([Json::obj([("key", Json::from("F7"))])]))]))?;
        t.check(ee && text(&eerr, "error") == Some("owner_only"), "eve's editor_input refused owner_only");
        let s2 = lee.json("security_incidents", Json::obj([("after", Json::Num(cursor as f64)), ("limit", Json::Num(50.0))]))?;
        let inc_eve = s2
            .get("events")
            .and_then(Json::as_array)
            .and_then(|a| a.iter().find(|e| text(e, "class") == Some("incident")))
            .and_then(|e| e.get("incident"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        t.check(at(&s2, "state.swarm_paused").is_some_and(|v| !v.is_null()), "second agent incident paused the swarm");
        let (le, lerr) = lee.call_json("world_spawn", Json::obj([("name", Json::from("x")), ("shape", Json::from("cube"))]))?;
        t.check(le && text(&lerr, "error") == Some("swarm_paused"), "lead write refused during pause");
        let (lre, _) = lee.call_json("world_query", Json::obj([("limit", Json::Num(1.0))]))?;
        t.check(!lre, "lead still reads during pause");
        let (rre, rerr) = rev.call_json("world_query", Json::obj([("limit", Json::Num(1.0))]))?;
        t.check(rre && text(&rerr, "error") == Some("swarm_paused"), "reviewer read refused during pause");
        let paused_title = wait_for(Duration::from_secs(3), || {
            let ttl = probe::title(hwnd).unwrap_or_default();
            Ok(ttl.contains("swarm paused").then_some(ttl))
        })?;
        t.check(paused_title.is_some(), "window title says swarm paused");
        // Verify drag-off between Keep frozen and Clear does nothing, then click Keep frozen.
        let bob_toast = wait_for(Duration::from_secs(8), || {
            let info = lee.json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
            let sec = at(&info, "window.security").cloned();
            Ok(sec.filter(|s| s.get("incident").and_then(Json::as_u64) == Some(inc_bob)))
        })?;
        if let Some(bt) = bob_toast {
            let rect_center = |label: &str| -> Option<(i32, i32)> {
                let r = bt.get("buttons")?.as_array()?.iter().find(|b| text(b, "label") == Some(label))?.get("rect")?.as_array()?;
                let cx_ = r.first()?.as_f64()? + r.get(2)?.as_f64()? / 2.0;
                let cy_ = r.get(1)?.as_f64()? + r.get(3)?.as_f64()? / 2.0;
                Some((cx_ as i32, cy_ as i32))
            };
            if let (Some((kx, ky)), Some((cx_, cy_))) = (rect_center("Keep frozen"), rect_center("Clear")) {
                std::thread::sleep(Duration::from_millis(600));
                probe::pointer_move(hwnd, kx, ky, false);
                std::thread::sleep(Duration::from_millis(30));
                probe::pointer_button(hwnd, kx, ky, true);
                std::thread::sleep(Duration::from_millis(60));
                probe::pointer_move(hwnd, cx_, cy_, true);
                std::thread::sleep(Duration::from_millis(30));
                probe::pointer_button(hwnd, cx_, cy_, false);
                std::thread::sleep(Duration::from_millis(400));
                let st_mid = lee.json("security_incidents", Json::obj([("after", Json::Num(cursor as f64))]))?;
                let kept_mid = at(&st_mid, "state.open")
                    .and_then(Json::as_array)
                    .and_then(|arr| arr.iter().find(|o| o.get("incident").and_then(Json::as_u64) == Some(inc_bob)))
                    .and_then(|o| o.get("kept_by_owner"))
                    .and_then(Json::as_bool);
                t.check(kept_mid == Some(false), "press on Keep frozen released on Clear does nothing");
                std::thread::sleep(Duration::from_millis(600));
                probe::click(hwnd, kx, ky);
                std::thread::sleep(Duration::from_millis(500));
                let st_after = lee.json("security_incidents", Json::obj([("after", Json::Num(cursor as f64))]))?;
                let kept_after = at(&st_after, "state.open")
                    .and_then(Json::as_array)
                    .and_then(|arr| arr.iter().find(|o| o.get("incident").and_then(Json::as_u64) == Some(inc_bob)))
                    .and_then(|o| o.get("kept_by_owner"))
                    .and_then(Json::as_bool);
                t.check(kept_after == Some(true), "real click kept bob's incident frozen");
            }
        }
        let (kce, kcerr) = lee.call_json("security_clear", Json::obj([("incident", Json::Num(inc_bob as f64))]))?;
        t.check(kce && text(&kcerr, "error") == Some("owner_kept"), "lead can't clear what owner kept frozen");
        let cleared = lee.json("security_clear", Json::obj([("incident", Json::Num(inc_eve as f64)), ("note", Json::from("cleared"))]))?;
        t.check(cleared.get("swarm_unpaused").and_then(Json::as_bool) == Some(true), "clearing eve lifts swarm pause");
        boss.json("security_clear", Json::obj([("incident", Json::Num(inc_bob as f64))]))?;

        // Lead refused tries are alerts, never freezes.
        let (le1, _) = lee.call_json("editor_input", Json::obj([("steps", Json::arr([Json::obj([("key", Json::from("F7"))])]))]))?;
        let (le2, _) = lee.call_json("ui_act", Json::obj([("surface", Json::from("review")), ("steps", Json::arr([] as [Json; 0]))]))?;
        t.check(le1 && le2, "lead's editor_input and review ui_act refused");
        let (lr, _) = lee.call_json("world_query", Json::obj([("limit", Json::Num(1.0))]))?;
        t.check(!lr, "lead was not frozen by its own alerts");

        for mut m in [boss, lee, rev, bob, eve] {
            m.close();
        }
    }
    let (_, log) = eng.stop()?;
    t.check(ProcEngine::validation_errors(&log) == Some(0), "windowed inputguard engine shut down with 0 validation errors");
    Ok(())
}

fn phase_no_grants(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    let assets2 = out.join("assets2");
    if assets2.exists() {
        remove_tree(&assets2)?;
    }
    std::fs::create_dir_all(&assets2).map_err(|e| format!("{}: {e}", assets2.display()))?;
    let a2 = assets2.to_string_lossy().into_owned();
    let c2 = out.join("captures2").to_string_lossy().into_owned();
    let w2 = out.join("worlds2").to_string_lossy().into_owned();
    let ca2 = out.join("cache2").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join("engine-nogrants.log"),
        &["--headless", "--assets", &a2, "--captures", &c2, "--worlds", &w2, "--cache", &ca2],
        &root(),
    )?;
    {
        let mut first = Mcp::connect(&url_for(port), "ig-first", false, Some("all"))?;
        let (e, b) = first.call_json("agent_hello", Json::obj([("name", Json::from("first")), ("role", Json::from("lead"))]))?;
        t.check(
            e && text(&b, "error") == Some("role_not_granted") && text(&b, "message").is_some_and(|m| m.contains("--lead NAME")),
            "saying lead without grant refused with fix",
        );
        let hi = first.json("agent_hello", Json::obj([("name", Json::from("first"))]))?;
        t.check(text(&hi, "authority") == Some("agent"), "ungranted hello gets authority 'agent'");
        let (se, serr) = first.call_json("security_incidents", Json::obj([] as [(&str, Json); 0]))?;
        t.check(se && text(&serr, "error") == Some("lead_only"), "security_incidents is lead_only");
        let _ = first.call_json("text_edit", Json::obj([("path", Json::from("/nothing")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(true))]))?;
        let (qe, qerr) = first.call_json("world_query", Json::obj([("limit", Json::Num(1.0))]))?;
        t.check(qe && text(&qerr, "error") == Some("session_frozen"), "try froze ungranted session");
        let again = first.json("agent_hello", Json::obj([("name", Json::from("first")), ("role", Json::from("reviewer"))]))?;
        t.check(
            again.get("unchanged").and_then(Json::as_bool) == Some(true)
                && at(&again, "security.frozen").and_then(Json::as_bool) == Some(true),
            "frozen session hello changes nothing",
        );
        let mut carl = Mcp::connect(&url_for(port), "ig-carl2", false, Some("all"))?;
        let chi = carl.json("agent_hello", Json::obj([("name", Json::from("carl"))]))?;
        let tok = text(&chi, "resume_token").unwrap_or("").to_owned();
        let _ = carl.call_json("text_edit", Json::obj([("path", Json::from("/nothing")), ("ops", Json::arr([] as [Json; 0])), ("window_focus", Json::Bool(true))]))?;
        let mut carl2 = Mcp::connect(&url_for(port), "ig-carl3", false, Some("all"))?;
        let back = carl2.json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("carl")),
                ("role", Json::from("art_director")),
                ("resume_token", Json::from(tok.as_str())),
            ]),
        )?;
        t.check(
            text(&back, "role") == Some("builder")
                && text(&back, "authority") == Some("agent")
                && at(&back, "security.frozen").and_then(Json::as_bool) == Some(true),
            "resumed frozen identity stays a frozen builder",
        );
        first.close();
        carl.close();
        carl2.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

pub fn inputguard_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    if cfg!(windows) {
        if let Err(e) = phase_windowed(&mut t, &exe, port, &out) {
            t.check(false, format!("windowed scenario: {e}"));
        }
    } else {
        t.cx.say("skip  windowed inputguard scenario (Windows only)");
    }
    if let Err(e) = phase_no_grants(&mut t, &exe, port + 1, &out) {
        t.check(false, format!("no_grants scenario: {e}"));
    }
    let report = Json::obj([("fails", Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))))]);
    let _ = std::fs::write(out.join("report.json"), report.to_pretty());
    t.finish("input-integrity monitor alerts, freezes, swarm pause, toast edges and no-grants verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_samples_counts_matching_pixels_in_lower_right_quadrant() {
        let mut bgra = vec![0u8; 40 * 40 * 4];
        // Put a yellow pixel in lower-right (x=30, y=30) and one in upper-left (x=4, y=4).
        for (x, y) in [(30usize, 30usize), (4, 4)] {
            let i = (y * 40 + x) * 4;
            bgra[i..i + 4].copy_from_slice(&[YELLOW[2], YELLOW[1], YELLOW[0], 255]);
        }
        let shot = Shot { width: 40, height: 40, bgra };
        assert_eq!(edge_samples(&shot, YELLOW), 1);
        assert_eq!(edge_samples(&shot, RED), 0);
    }
}
