//! `timeline_check`: live check of timelines, sequencer tracks and camera rails
//! (`docs/design/TIMELINE.md`), ported from `scripts/timeline_check.py`.
//!
//! Covers authoring and rail checks, windowed playback and claims, determinism and journal
//! replay, the headless and windowed review probes, and Sepulcra's intro/victory cutscenes
//! (using `specula_platform::probe` to post an unbound F13 key press for skip verification).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_platform::probe;

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const F13_KEY: (u32, u32) = (0x7C, 0);

pub fn world_ops() -> Json {
    Json::parse(
        r##"[
          {"op":"spawn","shape":"cube","name":"ground","position":[0,-0.5,0],"scale":[60,1,60],"color":"#5b6470","collider":{"shape":"box"}},
          {"op":"spawn","shape":"cube","name":"pillar","position":[0,3,0],"scale":[2,6,2],"color":"#8c96a3","collider":{"shape":"box"}},
          {"op":"spawn","shape":"cube","name":"door","position":[6,1,0],"scale":[1,2,0.3],"color":"#a07850"},
          {"op":"spawn","shape":"sphere","name":"lamp","position":[-5,1,3],"scale":0.6,"color":"#3fe0d0","emissive":1}
        ]"##,
    )
    .expect("valid world_ops JSON")
}

pub fn good_timeline() -> Json {
    Json::parse(
        r#"{
          "schema":"specula.timeline.v1",
          "description":"an orbit round the pillar: the door rises, the lamp lights, a caption",
          "duration":6,
          "tracks":[
            {"kind":"camera","name":"orbit",
             "rail":{"points":[[18,6,0],[12.7,7,12.7],[0,8,18],[-12.7,9,12.7],[-18,10,0],[-12.7,11,-12.7],[0,12,-18]]},
             "move":[{"t":0,"at":0},{"t":6,"at":1,"ease":"smooth"}],
             "look":{"entity":"/pillar"},"fov":[{"t":0,"value":50},{"t":6,"value":40,"ease":"in_out"}]},
            {"kind":"entity","name":"door","target":"/door",
             "position":[{"t":0,"value":[6,1,0]},{"t":3,"value":[6,4,0],"ease":"in_out"}],
             "emissive":[{"t":0,"value":0},{"t":4,"value":2}],
             "visible":[{"t":0,"value":true},{"t":5,"value":false}]},
            {"kind":"vfx","name":"flame","target":"/lamp","keys":[{"t":1,"vfx":"fire"}]},
            {"kind":"audio","cues":[{"t":0.5,"sound":"bell","at":"/pillar"}]},
            {"kind":"subtitles","lines":[{"t":1,"duration":3,"speaker":"Guide","text":"The pillar stands."}]},
            {"kind":"events","events":[{"t":2,"name":"halfway","data":{"n":1}}]}
          ]
        }"#,
    )
    .expect("valid good_timeline JSON")
}

pub fn bad_timeline() -> Json {
    Json::parse(
        r#"{
          "schema":"specula.timeline.v1",
          "tracks":[
            {"kind":"camera","name":"dive","rail":{"points":[[16,3,0],[-16,3,0]]},
             "move":[{"t":0,"at":0},{"t":2,"at":0.4},{"t":2.5,"at":1,"ease":"step"}],
             "look":{"entity":"/pillar"}},
            {"kind":"camera","name":"flip","rail":{"points":[[0,30,0.01],[0.5,30,0.01]]},
             "move":[{"t":3,"at":0},{"t":5,"at":1,"ease":"smooth"}],"look":{"point":[0,0,0]}}
          ]
        }"#,
    )
    .expect("valid bad_timeline JSON")
}

fn events_timeline(dur: f64) -> Json {
    Json::obj([
        ("schema", Json::from("specula.timeline.v1")),
        ("duration", Json::Num(dur)),
        (
            "tracks",
            Json::arr([Json::obj([
                ("kind", Json::from("events")),
                ("events", Json::arr([Json::obj([("t", Json::Num(1.0)), ("name", Json::from("e"))])])),
            ])]),
        ),
    ])
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn err_of(m: &mut Mcp, tool: &str, args: Json) -> Result<Option<Json>, String> {
    let (is_err, body) = m.call_json(tool, args)?;
    Ok(is_err.then_some(body))
}

fn is_truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) | Some(Json::Bool(false)) => false,
        Some(Json::Bool(true)) => true,
        Some(Json::Num(n)) => *n != 0.0,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Arr(a)) => !a.is_empty(),
        Some(Json::Obj(o)) => !o.is_empty(),
    }
}

fn checks_of(rep: &Json) -> BTreeMap<String, Json> {
    let mut map = BTreeMap::new();
    if let Some(arr) = rep.get("checks").and_then(Json::as_array) {
        for c in arr {
            if let Some(name) = text(c, "check") {
                map.insert(name.to_owned(), c.clone());
            }
        }
    }
    map
}

fn save_preview(m: &mut Mcp, args: Json, out: &Path, name: &str) -> Result<Json, String> {
    let pk = m.json("timeline_preview", args)?;
    if let Some(p) = text(&pk, "image.path") {
        let _ = std::fs::copy(p, out.join(format!("{name}.png")));
    }
    if let Some(p) = text(&pk, "image.packet_path") {
        let _ = std::fs::copy(p, out.join(format!("{name}.json")));
    }
    Ok(pk)
}

fn entity(m: &mut Mcp, path: &str) -> Result<Option<Json>, String> {
    let q = m.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from(path)),
            ("fields", Json::arr(["position", "visible", "emissive", "vfx"].into_iter().map(Json::from))),
            ("limit", Json::Num(1.0)),
        ]),
    )?;
    let items = q.get("entities").or_else(|| q.get("items")).and_then(Json::as_array);
    Ok(items.and_then(|a| a.first().cloned()))
}

fn state_of(e: Option<&Json>) -> [Option<Json>; 4] {
    ["position", "visible", "emissive", "vfx"].map(|k| e.and_then(|v| v.get(k)).cloned())
}

fn vfx_start(m: &mut Mcp, path: &str) -> Result<Option<f64>, String> {
    let e = entity(m, path)?;
    Ok(e.as_ref().and_then(|v| at(v, "vfx.start")).and_then(Json::as_f64))
}

fn same_hash(a: &Json, b: &Json) -> bool {
    let sh = text(a, "state_hash");
    sh.is_some_and(|s| !s.is_empty()) && sh == text(b, "state_hash") && a.get("tick") == b.get("tick")
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn step_ticks(m: &mut Mcp, ticks: u64) -> Result<(), String> {
    m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(ticks as f64))]))?;
    Ok(())
}

fn scripted(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    t.cx.say("== scripted world: authoring, checks, preview, playback, claims ==");
    let assets = out.join("assets1");
    if assets.exists() {
        remove_tree(&assets)?;
    }
    std::fs::create_dir_all(assets.join("timelines")).map_err(|e| format!("{}: {e}", assets.display()))?;
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures1").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds1").to_string_lossy().into_owned();
    let mut summary = Json::obj([] as [(&str, Json); 0]);
    let flags = ["--adapter", ADAPTER, "--size", "1280x720", "--assets", &assets_s, "--captures", &caps_s, "--worlds", &worlds_s, "--paused"];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine1.log"), &flags, out)?;
    {
        let mut alice = eng.mcp("alice")?;
        alice.hello("alice", "builder", None)?;
        let mut bob = eng.mcp("bob")?;
        bob.hello("bob", "builder", None)?;
        alice.json("world_batch", Json::obj([("ops", world_ops())]))?;
        let w = alice.json("timeline_set", Json::obj([("path", Json::from("orbit")), ("timeline", good_timeline()), ("expect_version", Json::Num(0.0))]))?;
        t.check(w.get("version").and_then(Json::as_u64) == Some(1), format!("timeline_set wrote assets/timelines/orbit.json (version {:?})", w.get("version")));
        t.check(assets.join("timelines/orbit.json").exists(), "the file is on disk");
        let broken = Json::parse(r#"{"schema":"specula.timeline.v1","tracks":[{"kind":"camera","rail":{"points":[[0,0,0]]}}]}"#).expect("valid broken JSON");
        let bad_err = err_of(&mut alice, "timeline_set", Json::obj([("path", Json::from("broken")), ("timeline", broken)]))?;
        let bad_field = bad_err.as_ref().and_then(|e| text(e, "field"));
        t.check(bad_field.is_some_and(|f| f.starts_with("tracks[0]")), format!("a broken timeline is refused with its field: {bad_field:?}"));
        alice.json("timeline_set", Json::obj([("path", Json::from("bad")), ("timeline", bad_timeline())]))?;
        let v = alice.json("timeline_validate", Json::obj([("path", Json::from("orbit"))]))?;
        let probs = v.get("problems").and_then(Json::as_array).map_or(0, <[Json]>::len);
        t.check(v.get("ok").and_then(Json::as_bool) == Some(true), format!("timeline_validate: ok ({probs} problems)"));
        let lst = alice.json("timeline_get", empty_obj())?;
        t.check(lst.get("total").and_then(Json::as_u64) == Some(2), format!("timeline_get lists {:?} timelines", lst.get("total")));
        let eval = alice.json("timeline_get", Json::obj([("path", Json::from("orbit")), ("at", Json::Num(1.5))]))?;
        let door_y = at(&eval, "at.tracks")
            .and_then(Json::as_array)
            .and_then(|a| a.iter().find(|tr| text(tr, "track") == Some("door")))
            .and_then(|tr| at(tr, "position.1"))
            .and_then(Json::as_f64);
        t.check(door_y.is_some_and(|y| (y - 2.5).abs() < 1e-3), format!("evaluated at 1.5 s without playing: the door is at y {door_y:?}"));
        let good = alice.json("timeline_check", Json::obj([("path", Json::from("orbit")), ("subject", Json::from("/pillar"))]))?;
        write_json(&out.join("check_orbit.json"), &good)?;
        let good_desc: Vec<String> = good
            .get("checks")
            .and_then(Json::as_array)
            .map(|a| a.iter().map(|c| format!("{} {:?}", text(c, "check").unwrap_or("?"), c.get("value"))).collect())
            .unwrap_or_default();
        t.check(good.get("ok").and_then(Json::as_bool) == Some(true), format!("the orbit passes every rail check: {}", good_desc.join(", ")));
        let considered = good.get("colliders_considered").and_then(Json::as_u64).unwrap_or(0);
        t.check(considered >= 2, format!("colliders considered: {considered}"));
        let badc = alice.json("timeline_check", Json::obj([("path", Json::from("bad")), ("subject", Json::from("/pillar"))]))?;
        write_json(&out.join("check_bad.json"), &badc)?;
        let bc = checks_of(&badc);
        let ok_of = |name: &str| bc.get(name).and_then(|c| c.get("ok")).and_then(Json::as_bool);
        t.check(badc.get("ok").and_then(Json::as_bool) == Some(false), "the bad rail fails");
        let pillar_hit = bc
            .get("clearance")
            .and_then(|c| c.get("failures"))
            .and_then(Json::as_array)
            .is_some_and(|a| a.iter().any(|f| text(f, "entity").is_some_and(|e| e.contains("/pillar"))));
        t.check(ok_of("clearance") == Some(false) && pillar_hit, "clearance: the camera passes through /pillar (physics raycasts)");
        t.check(ok_of("jump") == Some(false) && ok_of("speed") == Some(false), "jump and speed fail on step");
        t.check(ok_of("upright") == Some(false), "upright: pitch flips");
        let cuts = badc.get("cuts").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_f64).collect::<Vec<_>>()).unwrap_or_default();
        t.check(cuts == [3.0], format!("the cut between the two cameras isn't measured as a jump: cuts {cuts:?}"));

        let pk = save_preview(&mut alice, Json::obj([("path", Json::from("orbit")), ("frames", Json::Num(8.0)), ("tile", Json::Num(320.0))]), out, "orbit_preview")?;
        let frames = pk.get("frames").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
        t.check(frames.len() == 8 && frames.iter().all(|f| at(f, "subject.on_screen").and_then(Json::as_bool) == Some(true)), "the preview's 8 frames all have /pillar on screen");
        t.check(frames.iter().all(|f| at(f, "subject.visible_px").and_then(Json::as_u64).unwrap_or(0) > 0 && at(f, "subject.drawn").and_then(Json::as_bool) == Some(true)), "and visible (ID buffer) and drawn (frame record) in each");
        save_preview(&mut alice, Json::obj([("path", Json::from("bad")), ("frames", Json::Num(6.0)), ("tile", Json::Num(320.0)), ("subject", Json::from("/pillar"))]), out, "bad_preview")?;

        let claim = bob.json("claim_take", Json::obj([("path", Json::from("/door"))]))?;
        let ce = err_of(&mut alice, "timeline_play", Json::obj([("path", Json::from("orbit"))]))?;
        t.check(ce.as_ref().and_then(|e| text(e, "error")) == Some("claimed"), format!("a start writing a claimed entity is refused: {:?}", ce.as_ref().and_then(|e| text(e, "error"))));
        bob.json("claim_release", Json::obj([("id", claim.get("id").cloned().unwrap_or(Json::Null))]))?;

        let cam0 = alice.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
        let p = alice.json("timeline_play", Json::obj([("path", Json::from("orbit"))]))?;
        t.check(text(&p, "state") == Some("playing") && p.get("window").and_then(Json::as_bool) == Some(true), "timeline_play: playing, driving the window");
        alice.json("time_control", Json::obj([("action", Json::from("resume"))]))?;
        std::thread::sleep(Duration::from_secs(1));
        let w1 = alice.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
        std::thread::sleep(Duration::from_secs(1));
        let w2 = alice.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
        t.check(text(&w1, "timeline") == Some("assets/timelines/orbit.json"), format!("the window looks through the timeline: {:?}", text(&w1, "timeline")));
        t.check(w1.get("camera") != w2.get("camera"), "the window camera moves along the rail");
        let st = alice.json("timeline_get", Json::obj([("path", Json::from("orbit"))]))?.get("playback").cloned().unwrap_or(Json::Null);
        let st_t = st.get("t").and_then(Json::as_f64).unwrap_or(0.0);
        t.check(is_truthy(st.get("subtitles")) || st_t > 4.0, format!("subtitles at t {st_t}: {:?}", st.get("subtitles")));

        let se = err_of(&mut bob, "timeline_stop", Json::obj([("path", Json::from("orbit"))]))?;
        t.check(se.as_ref().and_then(|e| text(e, "owner")) == Some("alice"), format!("another agent can't stop it: {:?} (owner {:?})", se.as_ref().and_then(|e| text(e, "error")), se.as_ref().and_then(|e| text(e, "owner"))));
        alice.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
        let claim = bob.json("claim_take", Json::obj([("path", Json::from("/door"))]))?;
        step_ticks(&mut alice, 5)?;
        let st = alice.json("timeline_get", Json::obj([("path", Json::from("orbit"))]))?.get("playback").cloned().unwrap_or(Json::Null);
        let b_err = at(&st, "blocked.error").and_then(Json::as_str);
        t.check(text(&st, "state") == Some("blocked") && b_err == Some("claimed"), format!("a claim taken mid-play pauses it as blocked: {:?} {:?}", text(&st, "state"), b_err));
        bob.json("claim_release", Json::obj([("id", claim.get("id").cloned().unwrap_or(Json::Null))]))?;
        alice.json("timeline_pause", Json::obj([("path", Json::from("orbit")), ("paused", Json::Bool(false))]))?;
        alice.json("time_control", Json::obj([("action", Json::from("resume"))]))?;
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end && is_truthy(at(&alice.json("timeline_get", empty_obj())?, "player.playing")) {
            std::thread::sleep(Duration::from_millis(250));
        }
        let player = alice.json("timeline_get", empty_obj())?.get("player").cloned().unwrap_or(Json::Null);
        let last_ended = player.get("ended").and_then(Json::as_array).and_then(|a| a.last());
        t.check(!is_truthy(player.get("playing")) && last_ended.and_then(|e| text(e, "how")) == Some("finished"), format!("it ends: {last_ended:?}"));
        let w3 = alice.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
        t.check(w3.get("timeline").is_none_or(Json::is_null) && w3.get("camera") == cam0.get("camera"), format!("the window has its camera back: {:?}", w3.get("camera")));
        let wf = player.get("window_frames").and_then(Json::as_u64).unwrap_or(0);
        t.check(wf > 30, format!("window frames drawn through the rail: {wf}"));
        alice.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
        let door_end = entity(&mut alice, "/door")?;
        t.check(door_end.as_ref().and_then(|d| d.get("visible")).and_then(Json::as_bool) == Some(false), "the door's visibility key at 5 s took effect");

        alice.json("timeline_play", Json::obj([("path", Json::from("orbit")), ("window", Json::Bool(false))]))?;
        step_ticks(&mut alice, 45)?;
        let played = (state_of(entity(&mut alice, "/door")?.as_ref()), entity(&mut alice, "/lamp")?.and_then(|v| v.get("vfx").cloned()));
        alice.json("timeline_scrub", Json::obj([("path", Json::from("orbit")), ("t", Json::Num(5.0))]))?;
        alice.json("timeline_scrub", Json::obj([("path", Json::from("orbit")), ("t", Json::Num(1.5))]))?;
        let scrubbed = (state_of(entity(&mut alice, "/door")?.as_ref()), entity(&mut alice, "/lamp")?.and_then(|v| v.get("vfx").cloned()));
        t.check(played == scrubbed, format!("scrubbing to 1.5 s equals playing to it: {:?} / lamp vfx {:?}", played.0, played.1));
        alice.json("timeline_stop", Json::obj([("path", Json::from("orbit"))]))?;

        alice.json("timeline_play", Json::obj([("path", Json::from("orbit")), ("window", Json::Bool(false))]))?;
        step_ticks(&mut alice, 60)?;
        let h1 = alice.json("world_hash", empty_obj())?;
        let ver = alice.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
        t.check(at(&ver, "verify.matches").and_then(Json::as_bool) == Some(true), format!("world_hash verify replays the journal to the live hash ({:?} entries): {:?}", at(&ver, "verify.entries"), at(&ver, "verify.replay_hash")));
        summary.set("windowed_hash", h1);
        let info = alice.json("engine_info", empty_obj())?;
        if let Some(gpu) = text(&info, "gpu.name") {
            summary.set("gpu", Json::from(gpu));
        }
        alice.close();
        bob.close();
    }
    let (_, log1) = eng.stop()?;
    let ve1 = ProcEngine::validation_errors(&log1);
    t.check(ve1 == Some(0), format!("engine 1 shut down with {ve1:?} validation errors"));

    let assets2 = out.join("assets2");
    if assets2.exists() {
        remove_tree(&assets2)?;
    }
    copy_tree(&assets, &assets2)?;
    let a2_s = assets2.to_string_lossy().into_owned();
    let run_fresh = |p: u64, log_name: &str, cap_name: &str, w_name: &str| -> Result<(Json, Json), String> {
        let caps = out.join(cap_name).to_string_lossy().into_owned();
        let worlds = out.join(w_name).to_string_lossy().into_owned();
        let mut e = ProcEngine::start(exe, p, &out.join(log_name), &["--headless", "--assets", &a2_s, "--captures", &caps, "--worlds", &worlds, "--paused"], out)?;
        let res = {
            let mut a = e.mcp("alice")?;
            a.hello("alice", "builder", None)?;
            a.json("world_batch", Json::obj([("ops", world_ops())]))?;
            let hb = a.json("world_hash", empty_obj())?;
            a.json("timeline_play", Json::obj([("path", Json::from("orbit")), ("window", Json::Bool(false))]))?;
            step_ticks(&mut a, 60)?;
            let ha = a.json("world_hash", empty_obj())?;
            a.close();
            (hb, ha)
        };
        let _ = e.stop()?;
        Ok(res)
    };
    let (h_before, h2) = run_fresh(port + 1, "engine2.log", "captures2", "worlds2")?;
    let (_, h3) = run_fresh(port + 2, "engine3.log", "captures3", "worlds3")?;
    t.check(same_hash(&h2, &h3), format!("two fresh engines playing the timeline agree on world_hash at tick {:?}: {:?}", h3.get("tick"), text(&h3, "state_hash")));
    t.check(text(&h2, "state_hash") != text(&h_before, "state_hash"), "and the playback did change the world (the door moved)");
    summary.set("headless_before", h_before);
    summary.set("headless_hash", h2);
    summary.set("fresh_hash", h3);
    Ok(summary)
}

fn probes(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("== review probes ==");
    let assets = out.join("assets_probes");
    if assets.exists() {
        remove_tree(&assets)?;
    }
    std::fs::create_dir_all(assets.join("timelines")).map_err(|e| format!("{}: {e}", assets.display()))?;
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures_probes").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds_probes").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(exe, port + 6, &out.join("engine_probes.log"), &["--headless", "--assets", &assets_s, "--captures", &caps_s, "--worlds", &worlds_s, "--paused"], out)?;
    {
        let mut a = eng.mcp("alice")?;
        a.hello("alice", "builder", None)?;
        let mut b = eng.mcp("bob")?;
        b.hello("bob", "builder", None)?;
        // 1. Cache follows undo.
        a.json("timeline_set", Json::obj([("path", Json::from("stale")), ("timeline", events_timeline(5.0))]))?;
        a.json("timeline_set", Json::obj([("path", Json::from("stale")), ("timeline", events_timeline(7.0))]))?;
        a.json("world_undo", Json::obj([("count", Json::Num(1.0))]))?;
        let d = a.json("timeline_get", Json::obj([("path", Json::from("stale"))]))?.get("duration").and_then(Json::as_f64);
        t.check(d == Some(5.0), format!("after world_undo, timeline_get reads the restored file (duration {d:?})"));
        // 2. Blocked then resumed.
        let ops = Json::parse(r#"[{"op":"spawn","shape":"cube","name":"pa"},{"op":"spawn","shape":"cube","name":"pb","position":[3,0,0]}]"#).expect("valid JSON");
        a.json("world_batch", Json::obj([("ops", ops)]))?;
        let blk = Json::parse(r#"{"schema":"specula.timeline.v1","duration":4,"tracks":[{"kind":"entity","name":"mv","target":"/pa","position":[{"t":0,"value":[0,0,0]},{"t":1,"value":[0,5,0]}]},{"kind":"vfx","name":"fx","target":"/pb","keys":[{"t":2,"vfx":"fire"}]}]}"#).expect("valid JSON");
        a.json("timeline_set", Json::obj([("path", Json::from("blk")), ("timeline", blk)]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("blk")), ("window", Json::Bool(false))]))?;
        step_ticks(&mut a, 10)?;
        let claim = b.json("claim_take", Json::obj([("path", Json::from("/pa"))]))?;
        step_ticks(&mut a, 10)?;
        let st = text(&a.json("timeline_get", Json::obj([("path", Json::from("blk"))]))?, "playback.state").map(str::to_owned);
        step_ticks(&mut a, 300)?;
        b.json("claim_release", Json::obj([("id", claim.get("id").cloned().unwrap_or(Json::Null))]))?;
        a.json("timeline_pause", Json::obj([("path", Json::from("blk")), ("paused", Json::Bool(false))]))?;
        step_ticks(&mut a, 60)?;
        let played = vfx_start(&mut a, "/pb")?;
        let tt = at(&a.json("timeline_get", Json::obj([("path", Json::from("blk"))]))?, "playback.t").and_then(Json::as_f64).unwrap_or(0.0);
        a.json("timeline_scrub", Json::obj([("path", Json::from("blk")), ("t", Json::Num(tt))]))?;
        let scrubbed = vfx_start(&mut a, "/pb")?;
        t.check(st.as_deref() == Some("blocked") && matches!((played, scrubbed), (Some(p), Some(s)) if (p - s).abs() < 1e-3), format!("a blocked playback resumed starts its effect where a scrub does ({played:?} vs {scrubbed:?})"));
        a.json("timeline_stop", Json::obj([("path", Json::from("blk"))]))?;
        // 3. Scrubs, pauses, edits and restarts replay.
        let ops = Json::parse(r#"[{"op":"spawn","shape":"cube","name":"pc","position":[6,0,0]},{"op":"spawn","shape":"sphere","name":"pd","position":[-3,0,0]}]"#).expect("valid JSON");
        a.json("world_batch", Json::obj([("ops", ops)]))?;
        let mut det = Json::parse(r##"{"schema":"specula.timeline.v1","duration":6,"tracks":[{"kind":"entity","name":"mv","target":"/pc","position":[{"t":0,"value":[6,0,0]},{"t":5,"value":[6,4,2],"ease":"smooth"}],"rotation":[{"t":0,"value":[0,0,0]},{"t":5,"value":[0,270,0]}],"visible":[{"t":0,"value":true},{"t":3,"value":false}],"color":[{"t":0,"value":"#ff0000"},{"t":4,"value":"#00ff00"}],"emissive":[{"t":0,"value":0},{"t":4,"value":3}]},{"kind":"vfx","name":"fx","target":"/pd","keys":[{"t":1,"vfx":"fire"},{"t":4,"vfx":false}]}]}"##).expect("valid JSON");
        a.json("timeline_set", Json::obj([("path", Json::from("det")), ("timeline", det.clone())]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("det")), ("window", Json::Bool(false))]))?;
        step_ticks(&mut a, 20)?;
        a.json("timeline_scrub", Json::obj([("path", Json::from("det")), ("t", Json::Num(3.3))]))?;
        step_ticks(&mut a, 5)?;
        if let Json::Obj(ref mut root_pairs) = det {
            if let Some((_, Json::Arr(tracks))) = root_pairs.iter_mut().find(|(k, _)| k == "tracks") {
                if let Some(Json::Obj(t0)) = tracks.first_mut() {
                    if let Some((_, Json::Arr(pos))) = t0.iter_mut().find(|(k, _)| k == "position") {
                        if let Some(p1) = pos.get_mut(1) {
                            p1.set("value", Json::arr([6.0, 9.0, 2.0].into_iter().map(Json::Num)));
                        }
                    }
                }
            }
        }
        a.json("timeline_set", Json::obj([("path", Json::from("det")), ("timeline", det)]))?;
        a.json("timeline_pause", Json::obj([("path", Json::from("det"))]))?;
        step_ticks(&mut a, 5)?;
        a.json("timeline_pause", Json::obj([("path", Json::from("det")), ("paused", Json::Bool(false))]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("det")), ("window", Json::Bool(false)), ("from", Json::Num(0.5))]))?;
        step_ticks(&mut a, 15)?;
        a.json("timeline_scrub", Json::obj([("path", Json::from("det")), ("t", Json::Num(0.2))]))?;
        a.json("timeline_stop", Json::obj([("path", Json::from("det"))]))?;
        let ver = a.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
        t.check(at(&ver, "verify.matches").and_then(Json::as_bool) == Some(true), "scrubs, pauses, an edit and a restart replay from the journal (world_hash verify)");
        // 4. Deleted target blocks playback.
        let del = Json::parse(r#"{"schema":"specula.timeline.v1","tracks":[{"kind":"entity","target":"/pc","position":[{"t":0,"value":[0,0,0]},{"t":3,"value":[0,3,0]}]}]}"#).expect("valid JSON");
        a.json("timeline_set", Json::obj([("path", Json::from("del")), ("timeline", del)]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("del")), ("window", Json::Bool(false))]))?;
        step_ticks(&mut a, 5)?;
        a.json("world_delete", Json::obj([("path", Json::from("/pc"))]))?;
        step_ticks(&mut a, 5)?;
        let pb = a.json("timeline_get", Json::obj([("path", Json::from("del"))]))?.get("playback").cloned().unwrap_or(Json::Null);
        t.check(text(&pb, "state") == Some("blocked"), format!("a deleted target blocks the playback: {:?}", at(&pb, "blocked.error")));
        t.check(err_of(&mut a, "timeline_scrub", Json::obj([("path", Json::from("del")), ("t", Json::Num(1.0))]))?.is_some(), "and a scrub onto it is refused, not silent");
        a.json("timeline_stop", Json::obj([("path", Json::from("del"))]))?;
        // 5. Scrub puts back what bob moved.
        a.json("world_batch", Json::obj([("ops", Json::parse(r#"[{"op":"spawn","shape":"cube","name":"pe","position":[9,0,0]}]"#).expect("valid JSON"))]))?;
        let fw = Json::parse(r#"{"schema":"specula.timeline.v1","duration":4,"tracks":[{"kind":"entity","target":"/pe","position":[{"t":0,"value":[9,0,0]},{"t":2,"value":[9,4,0]}]}]}"#).expect("valid JSON");
        a.json("timeline_set", Json::obj([("path", Json::from("fw")), ("timeline", fw)]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("fw")), ("window", Json::Bool(false))]))?;
        step_ticks(&mut a, 30)?;
        a.json("timeline_pause", Json::obj([("path", Json::from("fw"))]))?;
        b.json("world_set", Json::obj([("path", Json::from("/pe")), ("position", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        let tt = at(&a.json("timeline_get", Json::obj([("path", Json::from("fw"))]))?, "playback.t").and_then(Json::as_f64).unwrap_or(0.0);
        a.json("timeline_scrub", Json::obj([("path", Json::from("fw")), ("t", Json::Num(tt))]))?;
        let pe = entity(&mut a, "/pe")?;
        let px = pe.as_ref().and_then(|e| at(e, "position.0")).and_then(Json::as_f64);
        let py = pe.as_ref().and_then(|e| at(e, "position.1")).and_then(Json::as_f64);
        t.check(matches!((px, py), (Some(x), Some(y)) if (x - 9.0).abs() < 1e-3 && (y - 2.0 * tt).abs() < 1e-2), format!("a scrub puts back what bob moved: ({px:?}, {py:?})"));
        a.json("timeline_stop", Json::obj([("path", Json::from("fw"))]))?;
        // 6. Closed session frees slots.
        for n in ["q1", "q2", "q3"] {
            a.json("timeline_set", Json::obj([("path", Json::from(n)), ("timeline", events_timeline(5.0))]))?;
        }
        a.json("timeline_play", Json::obj([("path", Json::from("q1")), ("paused", Json::Bool(true))]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("q2")), ("paused", Json::Bool(true))]))?;
        let qe = err_of(&mut a, "timeline_play", Json::obj([("path", Json::from("q3")), ("paused", Json::Bool(true))]))?;
        t.check(qe.as_ref().and_then(|e| text(e, "error")) == Some("job_busy"), "an agent plays at most 2 at once");
        a.close();
        std::thread::sleep(Duration::from_secs(1));
        let ok = err_of(&mut b, "timeline_play", Json::obj([("path", Json::from("q3"))]))?.is_none();
        let left: Vec<String> = at(&b.json("timeline_get", empty_obj())?, "player.playing")
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|p| text(p, "path").map(str::to_owned)).collect())
            .unwrap_or_default();
        t.check(ok && !left.iter().any(|x| x.contains("q1") || x.contains("q2")), format!("alice's session closed: her playbacks ended and bob plays ({left:?})"));
        b.close();
    }
    let (_, plog) = eng.stop()?;
    let pve = ProcEngine::validation_errors(&plog);
    t.check(pve == Some(0), format!("the probes' engine shut down with {pve:?} validation errors"));

    // Windowed probe: two window timelines, a lead's force, the camera, a world load.
    let w2_dir = out.join("worlds_probes2");
    if w2_dir.exists() {
        remove_tree(&w2_dir)?;
    }
    let caps2 = out.join("captures_probes2").to_string_lossy().into_owned();
    let w2_s = w2_dir.to_string_lossy().into_owned();
    let flags = ["--adapter", ADAPTER, "--size", "640x360", "--lead", "boss", "--assets", &assets_s, "--captures", &caps2, "--worlds", &w2_s];
    let mut eng = ProcEngine::start(exe, port + 7, &out.join("engine_probes2.log"), &flags, out)?;
    {
        let mut a = eng.mcp("alice")?;
        a.hello("alice", "builder", None)?;
        let mut b = eng.mcp("bob")?;
        b.hello("bob", "builder", None)?;
        let mut lead = eng.mcp("boss")?;
        lead.hello("boss", "lead", None)?;
        let cam_tl = |pts: [[f64; 3]; 2]| {
            Json::obj([
                ("schema", Json::from("specula.timeline.v1")),
                ("duration", Json::Num(30.0)),
                (
                    "tracks",
                    Json::arr([Json::obj([
                        ("kind", Json::from("camera")),
                        ("rail", Json::obj([("points", Json::arr(pts.into_iter().map(|p| Json::arr(p.into_iter().map(Json::Num)))))])),
                        ("move", Json::arr([Json::obj([("t", Json::Num(0.0)), ("at", Json::Num(0.0))]), Json::obj([("t", Json::Num(30.0)), ("at", Json::Num(1.0))])])),
                        ("look", Json::obj([("point", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))])),
                    ])]),
                ),
            ])
        };
        a.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("c"))]))?;
        a.json("window_view", Json::obj([("eye", Json::arr([0.0, 3.0, 12.0].into_iter().map(Json::Num))), ("target", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num)))]))?;
        let w0 = a.json("engine_info", empty_obj())?.get("window").and_then(|w| w.get("camera")).cloned();
        a.json("timeline_set", Json::obj([("path", Json::from("ta")), ("timeline", cam_tl([[20.0, 5.0, 0.0], [0.0, 6.0, 20.0]]))]))?;
        b.json("timeline_set", Json::obj([("path", Json::from("tb")), ("timeline", cam_tl([[-20.0, 5.0, 0.0], [0.0, 9.0, -20.0]]))]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("ta"))]))?;
        std::thread::sleep(Duration::from_millis(400));
        b.json("timeline_play", Json::obj([("path", Json::from("tb"))]))?;
        std::thread::sleep(Duration::from_millis(400));
        let win_tl = text(&a.json("engine_info", empty_obj())?, "window.timeline").map(str::to_owned);
        t.check(win_tl.as_deref() == Some("assets/timelines/tb.json"), "a second window timeline takes the view");
        let ae = err_of(&mut a, "timeline_stop", Json::obj([("path", Json::from("tb"))]))?;
        t.check(ae.as_ref().and_then(|e| text(e, "owner")) == Some("bob"), "alice can't stop bob's");
        t.check(err_of(&mut lead, "timeline_stop", Json::obj([("path", Json::from("tb")), ("force", Json::Bool(true))]))?.is_none(), "the lead's force stops it");
        a.json("timeline_stop", Json::obj([("path", Json::from("ta"))]))?;
        std::thread::sleep(Duration::from_millis(300));
        let info = a.json("engine_info", empty_obj())?;
        t.check(at(&info, "window.camera") == w0.as_ref() && at(&info, "window.timeline").is_none_or(Json::is_null), "with both stopped the window has the camera from before");
        a.json("world_save", Json::obj([("name", Json::from("w1"))]))?;
        a.json("timeline_play", Json::obj([("path", Json::from("ta"))]))?;
        std::thread::sleep(Duration::from_millis(300));
        let _ = a.call_json("world_load", Json::obj([("name", Json::from("w1"))]))?;
        std::thread::sleep(Duration::from_millis(300));
        let info = a.json("engine_info", empty_obj())?;
        let ended = at(&a.json("timeline_get", empty_obj())?, "player.ended").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
        t.check(at(&info, "window.timeline").is_none_or(Json::is_null) && ended.iter().any(|x| text(x, "how") == Some("world_replaced")), "a world load ends the playback and frees the window");
        a.close();
        b.close();
        lead.close();
    }
    let (_, wlog) = eng.stop()?;
    let wve = ProcEngine::validation_errors(&wlog);
    t.check(wve == Some(0), format!("the windowed probe's engine shut down with {wve:?} validation errors"));
    Ok(())
}

fn sepulcra(t: &mut Tally<'_>, game: &Path, port: u64, out: &Path) -> Result<Json, String> {
    t.cx.say("== Sepulcra: intro flyover, skip, rail checks, victory shot, replay ==");
    let assets = out.join("sepulcra_assets");
    if assets.exists() {
        remove_tree(&assets)?;
    }
    copy_tree(&root().join("games/sepulcra/assets"), &assets)?;
    let assets_s = assets.to_string_lossy().into_owned();
    let mut summary = Json::obj([] as [(&str, Json); 0]);
    let start_game = |n: usize, log: &str| -> Result<ProcEngine, String> {
        let caps = out.join(format!("sep_captures{n}")).to_string_lossy().into_owned();
        let worlds = out.join(format!("sep_worlds{n}")).to_string_lossy().into_owned();
        let saves = out.join(format!("sep_saves{n}")).to_string_lossy().into_owned();
        let flags = ["--adapter", ADAPTER, "--size", "1280x720", "--assets", &assets_s, "--captures", &caps, "--worlds", &worlds, "--saves", &saves, "--", "--seed", "7", "--mute", "--title", "off"];
        ProcEngine::start(game, port + 3 + n as u64, &out.join(log), &flags, out)
    };

    // A: intro plays, run waits, unbound F13 key skips it.
    let mut eng = start_game(0, "sepulcra0.log")?;
    {
        let mut mcp = eng.mcp("cutter")?;
        mcp.hello("cutter", "builder", None)?;
        let end = Instant::now() + Duration::from_secs(60);
        let mut st = empty_obj();
        while Instant::now() < end {
            st = mcp.json("play_state", empty_obj())?;
            if is_truthy(at(&st, "cutscene.playing")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let cs = st.get("cutscene").cloned().unwrap_or(Json::Null);
        t.check(text(&cs, "playing") == Some("assets/timelines/intro.json") && cs.get("holds_run").and_then(Json::as_bool) == Some(true), format!("the intro plays at the start and holds the run: {cs}"));
        let tick0 = st.get("tick").and_then(Json::as_u64);
        std::thread::sleep(Duration::from_millis(1500));
        let st = mcp.json("play_state", empty_obj())?;
        let w = mcp.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
        t.check(st.get("tick").and_then(Json::as_u64) == tick0, format!("wave 1 waits: the simulation stays at tick {:?}", st.get("tick")));
        t.check(text(&w, "timeline") == Some("assets/timelines/intro.json"), "the window looks through the intro's rail camera");
        let pb = mcp.json("timeline_get", Json::obj([("path", Json::from("intro"))]))?.get("playback").cloned().unwrap_or(Json::Null);
        summary.set("intro_playback", pb);
        let hwnd = probe::window_of(eng.pid());
        if t.check(hwnd.is_some(), "found the game's window") {
            if let Some(win) = hwnd {
                let _ = probe::key(win, F13_KEY, true);
                std::thread::sleep(Duration::from_millis(50));
                let _ = probe::key(win, F13_KEY, false);
            }
            std::thread::sleep(Duration::from_secs(1));
            let st = mcp.json("play_state", empty_obj())?;
            let ended_how = at(&st, "cutscene.last_ended.how").and_then(Json::as_str);
            t.check(ended_how == Some("skipped") && !is_truthy(at(&st, "cutscene.playing")), format!("a key skips it: {:?}", at(&st, "cutscene.last_ended")));
            std::thread::sleep(Duration::from_secs(1));
            let st2 = mcp.json("play_state", empty_obj())?;
            let t1 = st.get("tick").and_then(Json::as_u64).unwrap_or(0);
            let t2 = st2.get("tick").and_then(Json::as_u64).unwrap_or(0);
            t.check(t2 > t1, format!("and the run starts: tick {t1} -> {t2}"));
            let win_tl = at(&mcp.json("engine_info", empty_obj())?, "window.timeline").cloned();
            t.check(win_tl.as_ref().is_none_or(Json::is_null), "the window has its camera back");
        }
        mcp.close();
    }
    let (_, slog0) = eng.stop()?;
    let sve0 = ProcEngine::validation_errors(&slog0);
    t.check(sve0 == Some(0), format!("Sepulcra (skip) shut down with {sve0:?} validation errors"));

    // B: intro to its end, rail checks, previews, victory, replay.
    let mut eng = start_game(1, "sepulcra1.log")?;
    {
        let mut mcp = eng.mcp("cutter")?;
        mcp.hello("cutter", "builder", None)?;
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end && !is_truthy(at(&mcp.json("engine_info", empty_obj())?, "window.timeline")) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let intro_perf = mcp.json("perf_capture", Json::obj([("frames", Json::Num(120.0)), ("trace", Json::Bool(false)), ("label", Json::from("timeline_intro"))]))?;
        let mut cams = Vec::new();
        let mut distinct = BTreeSet::new();
        let mut ended: Option<Json> = None;
        let end = Instant::now() + Duration::from_secs(90);
        while Instant::now() < end {
            let st = mcp.json("play_state", empty_obj())?;
            let win = mcp.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
            if is_truthy(win.get("timeline")) {
                if let Some(eye) = at(&win, "camera.eye") {
                    distinct.insert(eye.to_string());
                    cams.push(eye.clone());
                }
            }
            if is_truthy(at(&st, "cutscene.last_ended")) {
                ended = at(&st, "cutscene.last_ended").cloned();
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        t.check(ended.as_ref().and_then(|e| text(e, "how")) == Some("finished"), format!("the intro plays to its end: {ended:?}"));
        t.check(distinct.len() >= 5, format!("the window followed the rail ({} samples, {} distinct eyes)", cams.len(), distinct.len()));
        std::thread::sleep(Duration::from_secs(1));
        let st = mcp.json("play_state", empty_obj())?;
        t.check(st.get("tick").and_then(Json::as_u64).unwrap_or(0) > 0, format!("the run started after it: tick {:?}", st.get("tick")));
        let win = mcp.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
        t.check(win.get("timeline").is_none_or(Json::is_null) && text(&win, "camera") != Some("auto"), format!("the player's camera after it: {:?}", win.get("camera")));
        let play_perf = mcp.json("perf_capture", Json::obj([("frames", Json::Num(120.0)), ("trace", Json::Bool(false)), ("label", Json::from("timeline_after_intro"))]))?;
        for (lbl, pf) in [("intro", &intro_perf), ("after", &play_perf)] {
            t.cx.say(format!(
                "  perf {lbl}: {:?} frames on {:?}, GPU mean {:?} p95 {:?} ms, frame p95 {:?} ms",
                pf.get("frames"),
                text(pf, "adapter"),
                at(pf, "gpu_ms.mean"),
                at(pf, "gpu_ms.p95"),
                at(pf, "frame_ms.p95"),
            ));
        }
        summary.set("perf_intro", intro_perf);
        summary.set("perf_after_intro", play_perf);
        summary.set("intro_rail_eyes", Json::Arr(cams.into_iter().take(40).collect()));

        for name in ["intro", "victory"] {
            let graveyard_min = if name == "intro" { 0.015 } else { 0.1 };
            for (subject, lo, hi) in [("/slab", 0.3, 1.5), ("/slab/graveyard", graveyard_min, 1.0)] {
                let rep = mcp.json("timeline_check", Json::obj([("path", Json::from(name)), ("subject", Json::from(subject)), ("min_size", Json::Num(lo)), ("max_size", Json::Num(hi))]))?;
                let tag = subject.trim_matches('/').replace('/', "_");
                write_json(&out.join(format!("check_{name}_{tag}.json")), &rep)?;
                let failed: Vec<String> = rep
                    .get("checks")
                    .and_then(Json::as_array)
                    .map(|a| {
                        a.iter()
                            .filter(|c| c.get("ok").and_then(Json::as_bool) == Some(false) && text(c, "severity") == Some("error"))
                            .map(|c| format!("{}: {}", text(c, "check").unwrap_or("?"), text(c, "message").unwrap_or("")))
                            .collect()
                    })
                    .unwrap_or_default();
                let ok = rep.get("ok").and_then(Json::as_bool) == Some(true);
                let suffix = if ok { String::new() } else { format!(": {}", failed.join("; ")) };
                t.check(ok, format!("{name} with {subject}: every rail check passes (size {lo}..{hi}){suffix}"));
            }
            let pk = save_preview(&mut mcp, Json::obj([("path", Json::from(name)), ("frames", Json::Num(8.0)), ("tile", Json::Num(400.0)), ("subject", Json::from("/slab"))]), out, &format!("sepulcra_{name}_preview"))?;
            let all_on = pk.get("frames").and_then(Json::as_array).is_some_and(|a| !a.is_empty() && a.iter().all(|f| at(f, "subject.on_screen").and_then(Json::as_bool) == Some(true)));
            t.check(all_on, format!("{name} preview: the slab is on screen in all 8 frames"));
        }

        let dive = Json::parse(r#"{"schema":"specula.timeline.v1","tracks":[{"kind":"camera","rail":{"points":[[0,30,30],[0,-12,-30]]},"move":[{"t":0,"at":0},{"t":4,"at":1,"ease":"smooth"}],"look":{"ahead":10}}]}"#).expect("valid dive JSON");
        mcp.json("timeline_set", Json::obj([("path", Json::from("dive")), ("timeline", dive)]))?;
        let rep = mcp.json("timeline_check", Json::obj([("path", Json::from("dive")), ("subject", Json::from("/slab"))]))?;
        write_json(&out.join("check_dive.json"), &rep)?;
        let cl = checks_of(&rep).get("clearance").cloned().unwrap_or(Json::Null);
        t.check(cl.get("ok").and_then(Json::as_bool) == Some(false), "a rail diving through the slab fails clearance");

        mcp.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
        mcp.json("play_new", Json::obj([("seed", Json::Num(7.0)), ("layout", Json::from("centre"))]))?;
        let mut outcome = "running".to_owned();
        let mut last_wave = None;
        for _ in 0..400 {
            let st = mcp.json("play_state", empty_obj())?;
            outcome = text(&st, "outcome").unwrap_or("running").to_owned();
            last_wave = st.get("wave").and_then(Json::as_u64);
            if outcome != "running" {
                break;
            }
            step_ticks(&mut mcp, 600)?;
        }
        t.check(outcome == "won", format!("the autoplayed run ends: {outcome} at wave {last_wave:?}"));
        if outcome == "won" {
            mcp.json("time_control", Json::obj([("action", Json::from("resume"))]))?;
            let mut seen = Vec::new();
            let end = Instant::now() + Duration::from_secs(20);
            let mut last_ended = Json::Null;
            while Instant::now() < end {
                let st = mcp.json("play_state", empty_obj())?;
                let win = mcp.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
                if is_truthy(win.get("timeline")) {
                    if let Some(eye) = at(&win, "camera.eye") {
                        seen.push(eye.clone());
                    }
                }
                if let Some(le) = at(&st, "cutscene.last_ended") {
                    last_ended = le.clone();
                    if text(le, "path").is_some_and(|p| p.ends_with("victory.json")) {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(400));
            }
            let st = mcp.json("play_state", empty_obj())?;
            let ended_how = at(&st, "cutscene.last_ended.how").and_then(Json::as_str);
            t.check(seen.len() >= 3 && ended_how == Some("finished"), format!("the victory shot plays in the window and ends: {last_ended} ({} samples)", seen.len()));
            mcp.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
        }

        let rec = mcp.json("play_record", Json::obj([("path", Json::from("recordings/timeline-check.json")), ("overwrite", Json::Bool(true))]))?;
        let rep = mcp.json("play_replay", Json::obj([("path", Json::from("recordings/timeline-check.json"))]))?;
        t.check(text(&rep, "status") == Some("verified"), format!("play_replay verifies the recorded run: {:?}", text(&rep, "status")));
        let ver = mcp.json("world_hash", Json::obj([("verify", Json::Bool(true))]))?;
        t.check(at(&ver, "verify.matches").and_then(Json::as_bool) == Some(true), format!("Sepulcra: world_hash verify replays the journal to the live hash: {:?}", at(&ver, "verify.replay_hash")));
        summary.set("sepulcra_hash_verify", ver);
        summary.set("recording_commands", rec.get("commands").cloned().unwrap_or(Json::Null));
        mcp.close();
    }
    let (_, slog1) = eng.stop()?;
    let sve1 = ProcEngine::validation_errors(&slog1);
    t.check(sve1 == Some(0), format!("Sepulcra shut down with {sve1:?} validation errors"));
    Ok(summary)
}

pub fn timeline_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build --release -p specula", exe.display()));
    }
    let game = exe_path("sepulcra", true);
    if !game.is_file() {
        return Err(format!("{} not found: cargo build --release -p sepulcra-app", game.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut summary = Json::obj([("adapter", Json::from(ADAPTER))]);
    let s1 = scripted(&mut t, &exe, port, &out)?;
    summary.set("scripted", s1);
    probes(&mut t, &exe, port, &out)?;
    let s2 = sepulcra(&mut t, &game, port, &out)?;
    summary.set("sepulcra", s2);
    let passed = t.fails.is_empty();
    summary.set("failures", Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))));
    summary.set("passed", Json::Bool(passed));
    write_json(&out.join("summary.json"), &summary)?;
    t.finish("timeline authoring, rail checks, playback, determinism, probes and Sepulcra cutscenes verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_parse_and_have_expected_tracks() {
        assert_eq!(world_ops().as_array().map(<[Json]>::len), Some(4));
        assert_eq!(text(&good_timeline(), "schema"), Some("specula.timeline.v1"));
        assert_eq!(good_timeline().get("tracks").and_then(Json::as_array).map(<[Json]>::len), Some(6));
        assert_eq!(bad_timeline().get("tracks").and_then(Json::as_array).map(<[Json]>::len), Some(2));
        assert_eq!(at(&events_timeline(5.0), "duration").and_then(Json::as_f64), Some(5.0));
    }

    #[test]
    fn helpers_handle_truthiness_checks_and_hashes() {
        assert!(!is_truthy(None));
        assert!(!is_truthy(Some(&Json::Null)));
        assert!(!is_truthy(Some(&Json::Bool(false))));
        assert!(!is_truthy(Some(&Json::arr([] as [Json; 0]))));
        assert!(is_truthy(Some(&Json::arr([Json::Num(1.0)]))));
        assert!(is_truthy(Some(&Json::from("intro"))));

        let rep = Json::parse(r#"{"checks":[{"check":"clearance","ok":false},{"check":"upright","ok":true}]}"#).unwrap();
        let map = checks_of(&rep);
        assert_eq!(map.get("clearance").and_then(|c| c.get("ok")).and_then(Json::as_bool), Some(false));
        assert_eq!(map.get("upright").and_then(|c| c.get("ok")).and_then(Json::as_bool), Some(true));

        let h1 = Json::parse(r#"{"tick":60,"state_hash":"abc"}"#).unwrap();
        let h2 = Json::parse(r#"{"tick":60,"state_hash":"abc"}"#).unwrap();
        let h3 = Json::parse(r#"{"tick":61,"state_hash":"abc"}"#).unwrap();
        assert!(same_hash(&h1, &h2));
        assert!(!same_hash(&h1, &h3));
    }
}
