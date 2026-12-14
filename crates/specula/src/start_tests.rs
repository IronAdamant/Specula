//! The start mount lands before tick 1 (docs/design/WORKERS.md, "The start mount lands before
//! tick 1", section 9; build row 1-A): the gate stays closed and the clock held until the start
//! mount's release, which runs from the loop's pass (`start_pass`), never from the landing; a
//! failed start mount fails the gate with its error; a stop during the read is not a failed
//! start; the ending's messages are joined in their order (`run_end`).
//!
//! Driven as `project_engine.rs`'s start-mount tests are: the project lane held until the test
//! lets the start's read go, and a waiting caller on a thread of its own through a `Tools`
//! holding the gate (`tools.rs`, `a_call_sent_while_the_engine_starts_waits_...`). Each test
//! asserts a property, never a time; a wait is on a condition, with a limit that fails loudly.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_protocol::{SessionInfo, ToolHandler, ToolOutput};

use crate::journal::{self, Writer};
use crate::startgate::{Refused, StartGate};
use crate::tools::{Request, Tools};
use crate::workers::{JobKind, Lane, Offload};
use crate::world::{Shape, SpawnSpec};
use crate::{Engine, StartHold};

/// The fixture's `elements.json`: things tagged `timber` are wood (under the built-in config
/// they are no node at all).
const ELEMENTS: &str = r#"{"elements": 1, "tags": {"timber": "wood"}}"#;

/// How long a test waits for a condition before it fails, saying which.
const LIMIT: Duration = Duration::from_secs(60);

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("specula-start-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    dir
}

fn put(root: &Path, rel: &str, text: &str) {
    let f = root.join(rel);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, text).unwrap();
}

/// A headless engine over a project folder holding the fixture's `elements.json` (`None`,
/// after a skip line, without Vulkan).
fn engine(name: &str) -> Option<(Engine, PathBuf)> {
    let root = scratch(name);
    put(&root, "elements.json", ELEMENTS);
    let e = crate::workers::charge_tests::engine_at(&root.join("assets"))?;
    Some((e, root))
}

/// Holds the project lane until the returned sender is sent to (or dropped); the receiver says
/// when the hold began.
fn hold(e: &mut Engine) -> (Sender<()>, Receiver<()>) {
    let (go, wait) = channel::<()>();
    let (began, began_rx) = channel::<()>();
    e.offload(Offload::engine(JobKind::ProjectSync).lane(Lane::Project), move |_| {
        let _ = began.send(());
        let _ = wait.recv();
    }, |_, _| {})
    .expect("an engine job is never refused");
    began_rx.recv_timeout(LIMIT).expect("the lane's hold began");
    (go, began_rx)
}

/// The start's read, landed (the lane let go first): the hold is `Reading { landed: true }`.
fn landed(e: &mut Engine, go: Sender<()>) {
    drop(go);
    let until = Instant::now() + LIMIT;
    while !matches!(e.start_hold, Some(StartHold::Reading { landed: true, .. })) {
        assert!(Instant::now() < until, "the start's mount landed within a minute: {:?}", e.start_hold);
        e.project_landing_pump();
        e.workers_wait_one(Duration::from_millis(50));
    }
}

fn session(id: &str) -> SessionInfo {
    SessionInfo { id: id.into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "x".into(), ..Default::default() }
}

/// Introduces agents on their sessions (named as their sessions are), every one live.
fn hello(e: &mut Engine, names: &[&str]) {
    let live: Vec<SessionInfo> = names.iter().map(|n| session(n)).collect();
    for s in &live {
        e.swarm.hello(s, s.id.clone(), "builder".into(), None, &live).unwrap();
    }
}

/// The engine's side of the tools: the gate given to both.
fn tools(e: &mut Engine) -> (Arc<Tools>, Receiver<Request>, Arc<StartGate>) {
    let (tx, rx) = channel::<Request>();
    let gate = StartGate::closed();
    e.start_gate = Some(Arc::clone(&gate));
    (Arc::new(Tools::new(tx, Vec::new()).with_start_gate(Arc::clone(&gate))), rx, gate)
}

/// A call on a thread of its own, as a connection's thread makes it.
fn send(tools: &Arc<Tools>, who: &str, tool: &'static str, args: &str) -> std::thread::JoinHandle<ToolOutput> {
    let (tools, s, args) = (Arc::clone(tools), session(who), Json::parse(args).unwrap());
    std::thread::spawn(move || ToolHandler::call(&*tools, &s, tool, &args))
}

/// Until `n` calls wait at the gate.
fn waiting(gate: &StartGate, n: usize) {
    let until = Instant::now() + LIMIT;
    while gate.waiting() < n {
        assert!(Instant::now() < until, "{n} call(s) waiting at the gate within a minute");
        std::thread::yield_now();
    }
}

/// Whether the gate lets a call through now (asked with no wait at all: no timing in it).
fn open(gate: &StartGate) -> bool {
    gate.wait(Duration::ZERO).is_ok()
}

/// Serves the next request that reaches the engine, as the loop does.
fn serve(e: &mut Engine, rx: &Receiver<Request>, server: &specula_protocol::Server) {
    let r = rx.recv_timeout(LIMIT).expect("a call reached the engine within a minute");
    e.handle(r, server);
}

fn said(out: &ToolOutput) -> Json {
    let text = out.content.iter().find_map(|c| match c {
        specula_protocol::Content::Text(t) => Some(t.clone()),
        _ => None,
    });
    Json::parse(&text.unwrap_or_default()).unwrap_or(Json::Null)
}

struct NoTools;
impl ToolHandler for NoTools {
    fn tools(&self) -> Vec<specula_protocol::ToolDef> {
        Vec::new()
    }
    fn call(&self, _: &SessionInfo, _: &str, _: &Json) -> ToolOutput {
        ToolOutput::error("no tools")
    }
}

fn server() -> specula_protocol::Server {
    let config = specula_protocol::ServerConfig { bind: "127.0.0.1:0".into(), server_name: "start-tests".into(), server_version: "0".into(), instructions: None, authenticator: None, ..Default::default() };
    specula_protocol::Server::start(config, Arc::new(NoTools)).expect("a loopback server")
}

fn spawn(e: &mut Engine, name: &str, parent: Option<&str>, x: f32, tags: &[&str], element: Option<Json>) {
    let mut s = SpawnSpec::new(Shape::Cube);
    s.name = Some(name.into());
    s.parent = parent.map(|p| crate::world::EntityKey::Path(p.into()));
    s.position = specula_core::math::Vec3::new(x, 0.4, 0.0);
    s.scale = specula_core::math::Vec3::new(0.8, 0.8, 0.8);
    s.tags = tags.iter().map(|t| (*t).to_owned()).collect();
    if let Some(x) = element {
        s.props = Json::obj([(crate::elementa::PROP, x)]);
    }
    let w = Writer::new("t", Some("t"));
    e.world.commit(&mut e.swarm, 0, w, journal::Kind::Spawn, crate::write_policy::Rule::World, |wd| wd.spawn(s, "t").map(|x| x.id)).unwrap();
}

/// A call sent before the landing waits at the gate, the engine's channel stays empty, and it
/// is answered after the release, from tick 0. (Seed: the gate opened as the loop begins, i.e.
/// at the first pass during the read: the gate is found open before the landing.)
#[test]
fn a_call_sent_before_the_landing_is_answered_after_the_release() {
    let Some((mut e, root)) = engine("call") else { return };
    let server = server();
    e.clock.set_paused(true);
    let (tools, rx, gate) = tools(&mut e);
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    let step = send(&tools, "ann", "time_control", r#"{"action": "step", "ticks": 3}"#);
    waiting(&gate, 1);
    // A loop's pass during the read.
    assert!(e.start_pass(), "the hold is there");
    e.advance_clock();
    assert!(!open(&gate), "the gate is closed while the start's mount reads");
    assert!(rx.try_recv().is_err(), "nothing reached the engine");
    landed(&mut e, go);
    assert!(!open(&gate), "the landing does not open it: the release does");
    assert!(e.start_pass(), "the release's pass");
    assert!(open(&gate), "the release opened the gate");
    serve(&mut e, &rx, &server);
    let out = step.join().unwrap();
    let j = said(&out);
    assert!(!out.is_error, "{j}");
    assert_eq!(j.get("ran").and_then(Json::as_u64), Some(3), "three ticks from tick 0: {j}");
    assert_eq!(e.clock.tick(), 3);
    let _ = std::fs::remove_dir_all(&root);
}

/// The start's mount brings a project's `elements.json` into the store, and Elementa runs by it
/// from the release, before tick 1 and at it. The root mount is never walked (`project.rs`
/// `scan_within` walks the assets mount only): its files reach the store at the start only as
/// its own places (`own_places`), so the file must be one of them. (Seed: `Place::File(FILE)`
/// taken out of the root mount's places: the store holds no file and Elementa runs the built-in
/// config.)
#[test]
fn a_projects_elements_json_is_in_the_store_at_the_release() {
    let Some((mut e, root)) = engine("own-file") else { return };
    put(&root, "game.json", r#"{"format": "specula.game.v1", "title": "Probe"}"#);
    e.clock.set_paused(true);
    let file: specula_elementa::Config = crate::elementa::parse_config(ELEMENTS).unwrap_or_else(|_| panic!("the fixture parses"));
    assert!(file != specula_elementa::Config::default(), "the fixture is not the built-in config");
    e.project_mount_start(root.join("assets"), Some(&root));
    e.project_mount_landed_now();
    assert!(e.start_hold.is_none(), "released");
    let stored = e.world.files().get(crate::elementa::FILE).map(|f| f.text.to_string());
    assert_eq!(stored.as_deref(), Some(ELEMENTS), "the start's mount brought elements.json into the store");
    assert!(e.world.files().get("game.json").is_some(), "and the game file beside it");
    assert!(e.elementa.config() == file, "Elementa follows the file at the release");
    e.clock.step(1);
    e.advance_clock();
    assert_eq!(e.clock.tick(), 1, "one tick ran");
    assert!(e.elementa.config() == file, "and runs by it at its first tick");
    let _ = std::fs::remove_dir_all(&root);
}

/// A write let through at the release is judged by the project's `elements.json`, not by the
/// built-in config. (Seed: the release's step 3 dropped: the write is let through.)
#[test]
fn a_write_let_through_at_the_release_is_judged_by_the_file() {
    let Some((mut e, root)) = engine("judged") else { return };
    let server = server();
    e.clock.set_paused(true);
    hello(&mut e, &["alice", "bob"]);
    spawn(&mut e, "house", None, 0.0, &[], None);
    spawn(&mut e, "door", Some("/house"), 0.0, &[], None);
    let (tools, rx, gate) = tools(&mut e);
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    let claim = send(&tools, "bob", "claim_take", r#"{"path": "/house/door"}"#);
    waiting(&gate, 1);
    landed(&mut e, go);
    e.start_pass();
    serve(&mut e, &rx, &server);
    let taken = claim.join().unwrap();
    assert!(!taken.is_error, "bob's claim, answered after the release: {}", said(&taken));
    let set = send(&tools, "alice", "world_set", r#"{"path": "/house", "tags": ["timber"]}"#);
    serve(&mut e, &rx, &server);
    let out = set.join().unwrap();
    let j = said(&out);
    assert!(out.is_error, "timber is wood by the file, and bob holds the door below: {j}");
    assert_eq!(j.get("error").and_then(Json::as_str), Some("claimed"), "{j}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Elementa's state and the world's hash at tick N, from the fixture: a thing tagged timber
/// touching a lit one; `late`: the steps queued and the clock advanced before the start's read
/// has come back.
fn burn(name: &str, late: bool, ticks: u64) -> Option<(Option<u64>, u64)> {
    let (mut e, root) = engine(name)?;
    e.clock.set_paused(true);
    spawn(&mut e, "timber", None, 0.0, &["timber"], None);
    let lit = Json::obj([("material", Json::from("wood")), ("heat", Json::from(1.0)), ("fuel_s", Json::from(2.0))]);
    spawn(&mut e, "brand", None, 0.8, &[], Some(lit));
    if late {
        let (go, _) = hold(&mut e);
        e.project_mount_start(root.join("assets"), Some(&root));
        e.clock.step(ticks);
        e.advance_clock();
        landed(&mut e, go);
        e.start_pass();
    } else {
        e.project_mount_start(root.join("assets"), Some(&root));
        e.project_mount_landed_now();
        e.clock.step(ticks);
    }
    let until = Instant::now() + LIMIT;
    while e.clock.queued() > 0 {
        assert!(Instant::now() < until, "the steps ran within a minute");
        e.advance_clock();
    }
    assert_eq!(e.clock.tick(), ticks, "{name}: every step ran");
    let out = (e.elementa.hash(), e.world.state_hash());
    let _ = std::fs::remove_dir_all(&root);
    Some(out)
}

/// Elementa after N ticks is the same however late the mount landed. (Seed: the hold's
/// `return` deleted: the late twin ticks under the built-in config, where timber is no node.)
#[test]
fn elementa_after_n_ticks_is_the_same_however_late_the_mount_landed() {
    let Some(late) = burn("late", true, 120) else { return };
    let Some(first) = burn("first", false, 120) else { return };
    assert!(first.0.is_some(), "Elementa runs");
    assert_eq!(late, first, "the same elementa.hash() and world hash at tick 120");
}

/// Held time does not become ticks: with the clock running, time held before the release is
/// not run after it. (Seed: step 2's `last_advance = now` dropped: ten seconds' ticks, capped
/// at 8, run in one advance.)
#[test]
fn held_time_does_not_become_ticks() {
    let Some((mut e, root)) = engine("held-time") else { return };
    assert!(!e.clock.paused(), "the clock runs");
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    e.last_advance = Instant::now().checked_sub(Duration::from_secs(10)).expect("ten seconds after the clock's epoch");
    e.advance_clock();
    assert_eq!(e.clock.tick(), 0, "no tick while held");
    landed(&mut e, go);
    let from = Instant::now();
    e.start_pass();
    let before = e.clock.tick();
    e.advance_clock();
    let ran = e.clock.tick() - before;
    // (At most the ticks the time since the release holds, and one carried: what the machine
    // took between the two lines is the only time there is to run.)
    let due = (from.elapsed().as_secs_f64() * f64::from(e.clock.hz())).ceil() as u64 + 1;
    assert!(ran <= due, "{ran} tick(s) ran in the advance after the release, at most {due} due: held time became ticks");
    let _ = std::fs::remove_dir_all(&root);
}

/// A paused engine is still paused after the release. (Seed: the release unpauses.)
#[test]
fn a_paused_engine_is_still_paused_after_the_release() {
    let Some((mut e, root)) = engine("paused") else { return };
    e.clock.set_paused(true);
    e.project_mount_start(root.join("assets"), Some(&root));
    e.project_mount_landed_now();
    assert!(e.start_hold.is_none(), "released");
    assert!(e.clock.paused(), "the hold is not the clock's pause, and the release leaves it");
    let _ = std::fs::remove_dir_all(&root);
}

/// With no worker thread the landing happens inside the begin: the hold is `Reading { landed:
/// true }`, the gate closed, and Elementa follows the file only at the loop's `start_pass`.
/// (Seed: the landing runs the release.)
#[test]
fn a_mount_that_lands_inside_its_begin_is_released_by_the_loop() {
    let root = scratch("inline");
    put(&root, "elements.json", ELEMENTS);
    let Some(mut e) = crate::workers::charge_tests::engine_inline_at(&root.join("assets")) else { return };
    let gate = StartGate::closed();
    e.start_gate = Some(Arc::clone(&gate));
    let built_in = Arc::clone(&e.swarm.fire);
    e.project_mount_start(root.join("assets"), Some(&root));
    assert!(matches!(e.start_hold, Some(StartHold::Reading { landed: true, .. })), "landed inside the begin: {:?}", e.start_hold);
    assert!(e.world.files().get(crate::elementa::FILE).is_some(), "the landing put elements.json in the store");
    assert!(!open(&gate), "the gate is closed");
    assert!(Arc::ptr_eq(&built_in, &e.swarm.fire), "Elementa has not followed the file yet");
    assert!(e.start_pass(), "the release's pass");
    assert!(open(&gate) && e.start_hold.is_none(), "released by the pass");
    assert!(!Arc::ptr_eq(&built_in, &e.swarm.fire), "Elementa follows the file at the release");
    let _ = std::fs::remove_dir_all(&root);
}

/// The release's own pass still holds the window's input (review 3, finding 5): `start_pass`
/// says what it read before the pump. (Seed: it says whether the hold is there after the pump.)
#[test]
fn the_releases_pass_still_holds_the_input() {
    let Some((mut e, root)) = engine("pass") else { return };
    let gate = StartGate::closed();
    e.start_gate = Some(Arc::clone(&gate));
    e.project_mount_start(root.join("assets"), Some(&root));
    let (go, _) = channel::<()>();
    landed(&mut e, go);
    assert!(e.start_pass(), "the pass that releases holds the input");
    assert!(open(&gate), "and the gate is open after it");
    assert!(!e.start_pass(), "the passes after it do not");
    let _ = std::fs::remove_dir_all(&root);
}

/// The start's job answered `worker_failed` as its worker's continuation answers a panic.
fn fail_the_start(e: &mut Engine) {
    let id = e.project_mount_id().expect("the start's mount runs");
    e.project_mount_answered(id, crate::workers::Failed::Panicked("the read panicked (this test's own)".into()));
}

/// A failed start mount refuses every call `start_mount_failed`, with its error: a caller that
/// was waiting at once, and a later one at once; no tick runs; a headless engine with no script
/// is told to end (`start_stop`), and the window's input stays held. Under a script the flag
/// stays unset (the script asks for the stop after its answer). (Seeds: the pump opens the gate
/// on `Failed`; the flag not set; set under a script.)
#[test]
fn a_failed_start_mount_refuses_every_call() {
    let Some((mut e, root)) = engine("failed") else { return };
    e.clock.set_paused(true);
    let (tools, rx, gate) = tools(&mut e);
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    let early = send(&tools, "ann", "engine_info", "{}");
    waiting(&gate, 1);
    fail_the_start(&mut e);
    assert!(matches!(&e.start_hold, Some(StartHold::Failed { error, .. }) if error.contains("worker_failed")), "{:?}", e.start_hold);
    assert!(!open(&gate), "nothing is told before the pass");
    e.clock.step(2);
    assert!(e.start_pass(), "a failed read holds the window's input in every pass");
    e.advance_clock();
    let refused = |out: &ToolOutput| {
        let j = said(out);
        assert!(out.is_error, "{j}");
        assert_eq!(j.get("error").and_then(Json::as_str), Some("start_mount_failed"), "{j}");
        assert_eq!(j.get("retry"), Some(&Json::Bool(false)), "{j}");
        assert!(j.get("mount_error").and_then(Json::as_str).is_some_and(|m| m.contains("worker_failed")), "with the mount's error: {j}");
    };
    refused(&early.join().unwrap());
    refused(&send(&tools, "bob", "engine_info", "{}").join().unwrap());
    assert!(rx.try_recv().is_err(), "no call reached the engine");
    assert_eq!(e.clock.tick(), 0, "no tick ran");
    assert!(e.start_stop, "a headless engine with no script ends");
    assert!(e.start_pass(), "the input stays held after a failed read");
    assert!(matches!(e.start_hold, Some(StartHold::Failed { .. })), "the hold stays");
    let _ = std::fs::remove_dir_all(&root);
    drop(go);
    // Under a script: the flag stays unset.
    let Some((mut e, root)) = engine("failed-script") else { return };
    e.script_clock = Some(false);
    let gate = StartGate::closed();
    e.start_gate = Some(Arc::clone(&gate));
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    fail_the_start(&mut e);
    assert!(e.start_pass());
    assert_eq!(gate.wait(Duration::ZERO).map_err(|r| matches!(r, Refused::MountFailed(_))), Err(true), "the script's wait is refused start_mount_failed");
    assert!(!e.start_stop, "never set under a script: its thread asks for the stop after its answer");
    drop(go);
    let _ = std::fs::remove_dir_all(&root);
}

/// The joined branch's half of the test above (build rows 1-A and 1-B together): after a failed
/// read, with 1-A's pump telling the failure (the gate failed, `start_stop` set), every pass
/// still says the hold was there and `game_frame`'s clearing (`hold_window_input`, where it is
/// called held by `tests/start_pass_guard.rs`) leaves no press for the game, the editor or
/// anything else under the start screen: on the pass that tells the failure and on every pass
/// after it. (`game_frame` itself needs a window; the press is held at its clearing. Seed: the
/// clearing only while `Reading`.)
#[test]
fn after_a_failed_read_a_press_reaches_neither_game_nor_editor() {
    use specula_platform::{Event, MouseButton};
    let Some((mut e, root)) = engine("failed-press") else { return };
    let gate = StartGate::closed();
    e.start_gate = Some(Arc::clone(&gate));
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    fail_the_start(&mut e);
    let presses = || vec![Event::KeyDown { code: 0x41, repeat: false }, Event::MouseDown { button: MouseButton::Left, x: 1, y: 1 }];
    for pass in 0..3 {
        e.input = presses();
        let held = e.start_pass();
        assert!(held, "pass {pass}: a failed start holds every pass");
        e.hold_window_input(held);
        assert!(e.input.is_empty(), "pass {pass}: no press is left for the game or the editor: {:?}", e.input);
        assert!(matches!(gate.wait(Duration::ZERO), Err(Refused::MountFailed(_))), "pass {pass}: the failure was told at the first pass");
        assert!(e.start_stop, "pass {pass}: a headless engine with no script ends");
    }
    drop(go);
    let _ = std::fs::remove_dir_all(&root);
}

/// What waited through a real start's read is taken at the release, and not before (the joined
/// branch: 1-A's release with 1-B's holds; section 2, steps 2 and 5, and section 3). Between the
/// landing and the release, an outside edit the watcher saw is not imported, a forced asset scan
/// begins none and is kept, and a store change made meanwhile starts no sync; the release's own
/// list starts the sync (step 5, `project_mount_after`'s `project_after_request`), the first
/// `project_pump` after it imports the edit, and the first poll after it begins the kept scan.
/// (Seeds: the watcher's hold check dropped; the scan's hold check dropped; the release's step 5
/// dropped.)
#[test]
fn what_waited_through_the_read_is_taken_at_the_release() {
    let Some((mut e, root)) = engine("waited") else { return };
    let hud = "assets/ui/hud.json";
    let other = "assets/ui/other.json";
    put(&root, hud, "{\"v\": 1}");
    e.project.watch_by_hand();
    let gate = StartGate::closed();
    e.start_gate = Some(Arc::clone(&gate));
    let (go, _) = hold(&mut e);
    e.project_mount_start(root.join("assets"), Some(&root));
    landed(&mut e, go);
    let text = |e: &Engine, p: &str| e.world.files().get(p).map(|f| f.text.to_string());
    assert_eq!(text(&e, hud).as_deref(), Some("{\"v\": 1}"), "the start's mount landed");
    // An outside edit (a longer text: the watcher tells it by its length), seen by the watcher.
    put(&root, hud, "{\"v\": 22222}");
    e.project.watch_now();
    // A store change made between the landing and the release (the engine's own), not on disk.
    let file = crate::project::ProjectFile::new(crate::project::FileKind::UiScreen, "{}".into(), 1, "t".into());
    e.world.commit(&mut e.swarm, 0, Writer::new("t", Some("t")), journal::Kind::File, crate::write_policy::Rule::Project, |wd| {
        wd.put_file(other, Some(file), false);
        Ok(())
    })
    .unwrap();
    e.project_pump();
    e.poll_assets_async(true);
    assert_eq!(text(&e, hud).as_deref(), Some("{\"v\": 1}"), "no outside edit is imported before the release");
    assert_eq!(e.assets_scan.seen(), (false, true), "no scan begins before the release; the forced one is kept");
    assert!(!e.project_syncing, "no sync starts before the release");
    assert!(e.start_pass(), "the release's pass");
    assert!(e.start_hold.is_none() && open(&gate), "released");
    assert!(e.project_syncing, "the release's step 5 starts the sync asked for meanwhile");
    e.poll_assets_async(false);
    assert_eq!(e.assets_scan.seen(), (true, false), "the first poll after the release begins the kept scan");
    let until = Instant::now() + LIMIT;
    while text(&e, hud).as_deref() != Some("{\"v\": 22222}") {
        assert!(Instant::now() < until, "the outside edit was imported within a minute of the release: {:?}", text(&e, hud));
        e.pump_workers(None);
        e.workers_wait_one(Duration::from_millis(50));
        e.project_pump();
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A stop during the read is not a failed start (finding 3): `start_end` takes the hold and
/// gives `None`; the workers' shutdown stops the mount, and the start job's answer delivered as
/// the drain's continuation would deliver it (the slot already empty) sets nothing. A second
/// case delivers no answer at all. (Seed: `start_end` reads the hold without taking it, and
/// `run_with` reads it again after the drain.)
#[test]
fn a_stop_during_the_read_is_not_a_failed_start() {
    for answered in [true, false] {
        let Some((mut e, root)) = engine(if answered { "stop-answered" } else { "stop-silent" }) else { return };
        let gate = StartGate::closed();
        e.start_gate = Some(Arc::clone(&gate));
        let (go, _) = hold(&mut e);
        e.project_mount_start(root.join("assets"), Some(&root));
        let id = e.project_mount_id().expect("the start's mount runs");
        assert_eq!(e.start_end(), None, "a stop during the read is no failed start");
        assert_eq!(gate.wait(Duration::ZERO), Err(Refused::Failed), "the waiting calls are told the engine is stopping");
        e.shutdown_workers(Duration::ZERO);
        if answered {
            e.project_mount_answered(id, crate::workers::Failed::Cancelled);
        }
        assert!(e.start_hold.is_none(), "answered {answered}: the hold is gone and nothing set Failed: {:?}", e.start_hold);
        assert_eq!(e.start_end(), None, "answered {answered}: and nothing is read after the drain");
        drop(go);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The ending's messages (finding 14): every one that applies, in order, joined by "; ".
/// (Seeds: a failed respawn returns before the rest, the mount's error lost; the strict-budget
/// error replaces the mount's.)
#[test]
fn the_endings_messages_are_joined_in_their_order() {
    let err = |s: &str| Err::<(), String>(s.to_owned());
    let mount = "the project's folders could not be read at the start, so its simulation did not run: M";
    assert_eq!(crate::run_end(Ok(()), None, None, None), Ok(()));
    assert_eq!(crate::run_end(err("L"), None, None, None), err("L"));
    assert_eq!(crate::run_end(Ok(()), Some("M".into()), None, None), err(mount));
    assert_eq!(crate::run_end(Ok(()), None, Some("R".into()), None), err("the chosen project was not started: R"));
    assert_eq!(crate::run_end(Ok(()), None, None, Some("S".into())), err("S"));
    assert_eq!(crate::run_end(Ok(()), Some("M".into()), Some("R".into()), Some("S".into())), err(&format!("{mount}; the chosen project was not started: R; S")));
    assert_eq!(crate::run_end(err("L"), Some("M".into()), None, Some("S".into())), err(&format!("L; {mount}")), "the strict-budget error only when the loop ended Ok");
}
