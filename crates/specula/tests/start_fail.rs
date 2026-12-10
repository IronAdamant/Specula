//! A start that fails after the port answers: calls waiting at the start gate are refused at
//! once and the process ends (review R1 of m5-perf).
//!
//! The server listens before the engine's loop begins, and a call sent in between waits at the
//! start gate (`startgate.rs`). When the start then fails (the window, the swapchain or the
//! pipelines refused, a panic in the game's start), nothing was left to open the gate: the call
//! sat out its two minutes, and the server, which joins its connection threads when it stops,
//! kept the failed process and its port alive with it. The first fix released the callers when
//! the start's value was dropped, but declared that value before the server, so the server was
//! still dropped first, waiting for the very calls the value would have released. This runs the
//! real executable: the order of two declarations in `run_with` is what it holds.
//!
//! And the refusal has to reach its caller. The engine stops its server as soon as the gate has
//! failed, and the server used to shut a connection's socket before the call on it had written
//! its answer: the refused call's thread usually got there first, and in one gate it did not
//! (the caller read an empty answer). The server now answers every call that is running before
//! it closes anything (`specula-protocol`, `server.rs`), and this test makes the refused call
//! late on purpose, so the order is held in every run and not when a thread happens to win.
//!
//! The engine is started headless on a port of the system's choosing with
//! `SPECULA_TEST_FAIL_START` set (tests only: the start returns an error after the port
//! answers, once a call is waiting at the gate; its value is how many milliseconds late the
//! refused call answers). The call is the executable's own `specula call`, which finds the
//! engine through a settings folder of this test's.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Much less than the start gate's 120 s: a failed start that still held its callers would
/// run past it. (Far more than the second or two it takes: a test run shares the machine.)
const SOON: Duration = Duration::from_secs(60);

fn wait_for_exit(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let asked = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if asked.elapsed() >= limit {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_start_that_fails_after_the_port_answers_refuses_its_callers_and_ends() {
    let exe = env!("CARGO_BIN_EXE_specula");
    let dir = std::env::temp_dir().join(format!("specula-start-fail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let at = |name: &str| dir.join(name).display().to_string();
    let settings = at("settings");
    let mut engine = Command::new(exe)
        .args(["--headless", "--port", "0", "--settings", &settings, "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace")])
        .env("SPECULA_TEST_FAIL_START", "300")
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the engine's own executable starts");
    // Its console lines, read to the end on a thread (the pipe never fills).
    let (line_tx, lines) = mpsc::channel::<String>();
    let stderr = engine.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    // It listens (or it could not start at all: no Vulkan here).
    let mut seen = Vec::new();
    let listening = loop {
        match lines.recv_timeout(SOON) {
            Ok(line) => {
                let found = line.contains("MCP at http://127.0.0.1:");
                seen.push(line);
                if found {
                    break true;
                }
            }
            Err(_) => break false,
        }
    };
    if !listening {
        let _ = engine.kill();
        let _ = engine.wait();
        let _ = reader.join();
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("skipped: the engine did not get as far as listening (no Vulkan or no GPU here?): {}", seen.join(" | "));
        return;
    }
    // A call, sent while the engine is still starting: it waits at the gate, the start fails,
    // and it is told so. The engine ends.
    let asked = Instant::now();
    let call = Command::new(exe).args(["call", "engine_info", "--settings", &settings]).current_dir(&dir).stdin(Stdio::null()).output().expect("the command runs");
    let answered = asked.elapsed();
    // (What the command says when it reached no engine goes to its stderr: shown with a failure.)
    let said = String::from_utf8_lossy(&call.stdout).into_owned();
    let complained = String::from_utf8_lossy(&call.stderr).into_owned();
    let ended = wait_for_exit(&mut engine, SOON);
    let rest: Vec<String> = lines.iter().collect();
    let _ = reader.join();
    if ended.is_none() {
        let _ = engine.kill();
        let _ = engine.wait();
    }
    let _ = std::fs::remove_dir_all(Path::new(&dir));
    assert!(said.contains("engine_start_failed"), "the waiting call is told the start failed: {said} {complained} (the engine said: {} | {})", seen.join(" | "), rest.join(" | "));
    assert_eq!(call.status.code(), Some(1), "a refused call: {said}");
    assert!(answered < SOON, "and told at once, not after its two minutes at the gate: {answered:?}");
    let status = ended.unwrap_or_else(|| panic!("the failed engine is still running {SOON:?} after its start failed: its server waited for a call at the gate"));
    assert!(!status.success(), "a failed start is a failed run: {status:?}");
    assert!(rest.iter().chain(&seen).any(|l| l.contains("SPECULA_TEST_FAIL_START")), "it failed where this test asked it to: {}", rest.join(" | "));
}

/// What a start whose read `SPECULA_TEST_START_READ` shapes did, headless on a fixture
/// project, with one call sent once it listens: the call's answer, how the engine ended, and
/// its console lines. `None` (after a skip line) when it never listened.
struct Read {
    said: String,
    complained: String,
    status: Option<std::process::ExitStatus>,
    lines: Vec<String>,
}

fn start_read(how: &str) -> Option<Read> {
    let exe = env!("CARGO_BIN_EXE_specula");
    let dir = std::env::temp_dir().join(format!("specula-start-read-{how}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("project")).unwrap();
    std::fs::write(dir.join("project/elements.json"), r#"{"elements": 1, "tags": {"timber": "wood"}}"#).unwrap();
    let at = |name: &str| dir.join(name).display().to_string();
    let settings = at("settings");
    let mut engine = Command::new(exe)
        .args(["--headless", "--port", "0", "--project", &at("project"), "--settings", &settings, "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace")])
        .env("SPECULA_TEST_START_READ", how)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the engine's own executable starts");
    let (line_tx, lines) = mpsc::channel::<String>();
    let stderr = engine.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut seen = Vec::new();
    let listening = loop {
        match lines.recv_timeout(SOON) {
            Ok(line) => {
                let found = line.contains("MCP at http://127.0.0.1:");
                seen.push(line);
                if found {
                    break true;
                }
            }
            Err(_) => break false,
        }
    };
    if !listening {
        let _ = engine.kill();
        let _ = engine.wait();
        let _ = reader.join();
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("skipped: the engine did not get as far as listening (no Vulkan or no GPU here?): {}", seen.join(" | "));
        return None;
    }
    // One call, sent while the start reads: it waits at the gate (and lets the hook go on).
    let call = Command::new(exe).args(["call", "engine_info", "--settings", &settings]).current_dir(&dir).stdin(Stdio::null()).output().expect("the command runs");
    let status = wait_for_exit(&mut engine, SOON);
    if status.is_none() {
        let _ = engine.kill();
        let _ = engine.wait();
    }
    let _ = reader.join();
    seen.extend(lines.iter());
    let _ = std::fs::remove_dir_all(&dir);
    Some(Read { said: String::from_utf8_lossy(&call.stdout).into_owned(), complained: String::from_utf8_lossy(&call.stderr).into_owned(), status, lines: seen })
}

/// docs/design/WORKERS.md, "The start mount lands before tick 1", section 9: a stop during the
/// start's read (`held`: the read waits for its stop and reads nothing; `late`: then 15 s more,
/// past the drain) is not a failed start. The waiting call is told the engine is stopping, at
/// once, and the engine exits 0 within a minute. (Seeds: the gate not failed at the loop's end,
/// so the server waits out the call's 120 s; `Failed` set from the drain's continuation, so
/// `held` exits 1.)
#[test]
fn a_stop_during_the_starts_read_ends_the_engine_cleanly() {
    for how in ["held", "late"] {
        let Some(r) = start_read(how) else { return };
        let status = r.status.unwrap_or_else(|| panic!("{how}: still running {SOON:?} after it was told to stop: {}", r.lines.join(" | ")));
        assert!(r.said.contains("engine_start_failed"), "{how}: the waiting call is told the engine is stopping: {} {} ({})", r.said, r.complained, r.lines.join(" | "));
        assert!(status.success(), "{how}: a stop during the read is no failed start: {status:?} ({})", r.lines.join(" | "));
    }
}

/// A start mount whose read panics fails the gate with its error, and the run: the call is
/// refused `start_mount_failed`, the engine exits 1, and its last line says why. (Seed:
/// `run_with` returns the loop's result.)
#[test]
fn a_start_whose_read_fails_refuses_its_call_and_exits_1() {
    let Some(r) = start_read("panic") else { return };
    let status = r.status.unwrap_or_else(|| panic!("still running {SOON:?} after its start mount failed: {}", r.lines.join(" | ")));
    assert!(r.said.contains("start_mount_failed"), "the call is refused with the mount's failure: {} {} ({})", r.said, r.complained, r.lines.join(" | "));
    assert_eq!(status.code(), Some(1), "a failed start mount is a failed run: {}", r.lines.join(" | "));
    let last = r.lines.last().map(String::as_str).unwrap_or_default();
    assert!(last.starts_with("specula: the project's folders could not be read at the start"), "the last line says why: {last}");
}
