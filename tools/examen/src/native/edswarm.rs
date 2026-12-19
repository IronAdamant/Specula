//! `edswarm_check`: the editor's swarm panels and "highlight and ask" end to end in the real
//! window (`docs/design/EDITOR.md`, "Swarm panels" and "Highlight and ask"), ported from
//! `scripts/edswarm_check.py`.
//!
//! Uses `specula_platform::probe` (hands-off posted window messages only: `window_of`, `shot`,
//! `key`, `character`, `pointer_move`, `pointer_button`). Reuses shared helpers from
//! `super::editor`.

use std::path::PathBuf;
use std::time::Duration;

use specula_core::Json;
use specula_platform::probe;

use super::editor::{
    call, cpu_frame_metrics, empty_obj, find_window, is_frame_metric, json_f64, json_pt2,
    json_pt3, json_rect, os_click, os_key, other_engines, park_cursor, perf_toml, pt3_json, raw,
    rect_centre, screen_centre, short_str, wait_for, wait_hello, Editor, VK_F7, VK_F9, VK_TAB,
};
use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const WORDS: &str = "Make the head bigger and rounder";
const RECIPE: &str = "assets/recipes/edswarm_statue.json";

fn statue_recipe() -> Json {
    Json::parse(
        r#"{
  "recipe": 1,
  "name": "edswarm_statue",
  "category": "prop",
  "seed": 5,
  "description": "edswarm_check: a plinth, a body and a head (head_size scales the head).",
  "params": {"head_size": {"default": 1, "min": 0.5, "max": 2.5}},
  "collider": "aabb",
  "parts": [
    {"name": "plinth", "material": "graveyard_stone", "shape": {"op": "box", "size": [0.9, 0.4, 0.9], "bevel": 0.03}},
    {"name": "body", "material": "graveyard_stone", "shape": {"op": "cylinder", "radius": 0.24, "height": 1.0, "sides": 10, "bevel": 0.02},
     "ops": [{"op": "move", "by": [0, 0.4, 0]}]},
    {"name": "head", "material": "graveyard_stone", "shape": {"op": "sphere", "radius": "0.2 * head_size", "subdivisions": 1},
     "ops": [{"op": "move", "by": [0, 1.36, 0]}]}
  ]
}"#,
    )
    .expect("valid statue recipe JSON")
}

fn leftover_path() -> PathBuf {
    root().join("games/sepulcra").join(RECIPE)
}

/// Removes the temporary test recipe from `games/sepulcra/assets/recipes/` if a run exits early.
struct LeftoverGuard(PathBuf);

impl Drop for LeftoverGuard {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

/// Posts characters one by one via `specula_platform::probe::character` (WM_CHAR).
fn os_chars(hwnd: probe::Outside, s: &str) {
    for ch in s.chars() {
        let _ = probe::character(hwnd, ch);
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(200));
}

fn ui_click(owner: &mut Mcp, widget: &str) -> Result<(Option<String>, Json), String> {
    raw(
        owner,
        "ui_act",
        Json::obj([
            ("surface", Json::from("editor")),
            (
                "steps",
                Json::arr([
                    Json::obj([("click", Json::from(widget))]),
                    Json::obj([("wait", Json::Num(3.0))]),
                ]),
            ),
        ]),
    )
}

fn expected_head_part() -> Json {
    Json::arr([Json::obj([
        ("kind", Json::from("recipe_part")),
        ("entity", Json::Num(0.0)),
        ("name", Json::from("head")),
    ])])
}

fn contains_typed_words(haystack: &str) -> bool {
    haystack.contains(WORDS) || haystack.contains("head bigger")
}

fn is_frame_error(e: &Json) -> bool {
    text(e, "metric").is_some_and(is_frame_metric)
}

fn submission_pending(sculptor: &mut Mcp, sub_id: u64) -> Result<bool, String> {
    let listed = call(
        sculptor,
        "review_list",
        Json::obj([("status", Json::from("pending"))]),
    )?;
    Ok(listed
        .get("submissions")
        .and_then(Json::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|x| x.get("id").and_then(Json::as_u64) == Some(sub_id))
        }))
}

fn run_edswarm(
    t: &mut Tally<'_>,
    eng: &ProcEngine,
    out: &std::path::Path,
    frames: usize,
    bulk: usize,
) -> Result<(Vec<String>, Json), String> {
    let mut owner = eng.mcp("owner")?;
    let mut sculptor = eng.mcp("sculptor")?;
    let mut other = eng.mcp("other")?;
    let mut rev = eng.mcp("rev")?;
    let mut lead = eng.mcp("lead")?;
    wait_hello(&mut owner, "owner-proxy", "owner")?;
    wait_hello(&mut sculptor, "sculptor", "builder")?;
    wait_hello(&mut other, "other", "builder")?;
    wait_hello(&mut rev, "rev-1", "reviewer")?;
    wait_hello(&mut lead, "lead-1", "lead")?;

    let info = call(&mut owner, "engine_info", empty_obj())?;
    let gpu = text(&info, "gpu.name").unwrap_or("").to_owned();
    t.cx.say(format!("GPU: {gpu}"));
    let mut report_pairs: Vec<(&str, Json)> = vec![("adapter", Json::from("integrated"))];

    let hwnd = wait_for(Duration::from_secs(30), Duration::from_millis(100), || {
        Ok(find_window(eng.pid()))
    })?;
    let Some(hwnd) = hwnd else {
        t.check(false, "the engine's window is up");
        return Ok((Vec::new(), Json::obj(report_pairs)));
    };
    park_cursor(hwnd);
    call(
        &mut owner,
        "time_control",
        Json::obj([("action", Json::from("pause"))]),
    )?;

    // -- a statue with a head, in front of the game's camera --
    call(
        &mut sculptor,
        "project_write",
        Json::obj([
            ("path", Json::from(RECIPE)),
            ("text", Json::from(statue_recipe().to_pretty())),
        ]),
    )?;
    let init_cam = at(&info, "window.camera").cloned();
    let target = init_cam
        .as_ref()
        .and_then(|c| json_pt3(c.get("target")))
        .unwrap_or([0.0, 0.0, 0.0]);
    call(
        &mut sculptor,
        "world_spawn",
        Json::obj([
            ("name", Json::from("edswarm")),
            ("shape", Json::from("group")),
            ("position", pt3_json([target[0], target[1] + 1.0, target[2]])),
        ]),
    )?;
    let st_ = call(
        &mut sculptor,
        "world_spawn",
        Json::obj([
            ("name", Json::from("statue")),
            ("parent", Json::from("/edswarm")),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/edswarm_statue.json")),
            ("scale", pt3_json([3.0, 3.0, 3.0])),
        ]),
    )?;
    let statue = st_.get("id").and_then(Json::as_u64).unwrap_or(0);
    if let Some(cam) = init_cam.as_ref().filter(|c| matches!(c, Json::Obj(_))) {
        let fov = json_f64(cam.get("fov_y_deg")).unwrap_or(50.0);
        for up in [3.0, 5.0, 8.0, 12.0, 17.0] {
            call(
                &mut sculptor,
                "world_set",
                Json::obj([
                    ("path", Json::from("/edswarm")),
                    ("position", pt3_json([target[0], target[1] + up, target[2]])),
                ]),
            )?;
            let q = call(
                &mut sculptor,
                "sight_query",
                Json::obj([
                    ("path", Json::from("/edswarm/statue")),
                    ("eye", cam.get("eye").cloned().unwrap_or(Json::Null)),
                    ("target", cam.get("target").cloned().unwrap_or(Json::Null)),
                    ("fov_y_deg", Json::Num(fov)),
                    ("width", Json::Num(1280.0)),
                    ("height", Json::Num(800.0)),
                ]),
            )?;
            if q.get("visible_px").and_then(Json::as_u64).unwrap_or(0) >= 400 {
                report_pairs.push(("raised_m", Json::Num(up)));
                break;
            }
        }
    }
    call(
        &mut other,
        "world_spawn",
        Json::obj([
            ("name", Json::from("other_work")),
            ("parent", Json::from("/edswarm")),
            ("shape", Json::from("cube")),
            ("position", pt3_json([3.0, 0.0, 0.0])),
            ("color", Json::from("#3c78c8")),
        ]),
    )?;
    call(
        &mut other,
        "claim_take",
        Json::obj([
            ("path", Json::from("/edswarm/other_work")),
            ("lease_s", Json::Num(900.0)),
            ("note", Json::from("painting it")),
        ]),
    )?;

    // -- the human opens the editor and highlights the statue (the OS path) --
    os_key(hwnd, VK_F7);
    let opened = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = call(&mut owner, "editor_state", empty_obj())?;
        Ok((s.get("open").and_then(Json::as_bool) == Some(true)).then_some(s))
    })?;
    if !t.check(opened.is_some(), "F7 in the window opens the editor") {
        return Ok((Vec::new(), Json::obj(report_pairs)));
    }
    let mut ed = Editor::new(&mut owner, hwnd, out.to_path_buf());
    let st = ed.settled(Duration::from_secs(10))?;
    let size = json_pt2(st.get("window")).unwrap_or([1280.0, 800.0]);
    let ecam = st.get("camera").cloned().unwrap_or(Json::Null);
    let (cs, qs) = screen_centre(&mut sculptor, "/edswarm/statue", &ecam, size)?;
    if !t.check(
        cs.is_some(),
        format!(
            "the statue is on screen in the editor's view ({:?} px)",
            qs.get("visible_px")
        ),
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    let cs = cs.unwrap_or([0.0; 2]);
    park_cursor(hwnd);
    os_click(hwnd, cs[0], cs[1]);
    let s = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = ed.settled(Duration::from_secs(10))?;
        let sel: Vec<u64> = s
            .get("selection")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| x.get("id").and_then(Json::as_u64)).collect())
            .unwrap_or_default();
        Ok((sel == [statue]).then_some(s))
    })?
    .unwrap_or_else(empty_obj);
    let sel: Vec<u64> = s
        .get("selection")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("id").and_then(Json::as_u64)).collect())
        .unwrap_or_default();
    if !t.check(
        sel == [statue],
        format!("the human's click selects the statue ({:?})", s.get("selection")),
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }

    // -- Ask: only the human opens it; an agent's injected press can't --
    let (err, _) = ui_click(ed.owner, "tb_ask")?;
    let st = ed.settled(Duration::from_secs(10))?;
    t.check(
        at(&st, "ask.open").and_then(Json::as_bool) != Some(true),
        format!(
            "the owner's agent pressing Ask through ui_act opens nothing ({:?}, {err:?})",
            st.get("ask")
        ),
    );
    let tb = ed.widget("tb_ask")?;
    if !t.check(tb.is_some(), "the toolbar shows Ask...") {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    let tb = tb.unwrap_or([0.0; 4]);
    let tc = rect_centre(tb);
    park_cursor(hwnd);
    os_click(hwnd, tc[0], tc[1]);
    let st = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = ed.state(false)?;
        Ok((at(&s, "ask.open").and_then(Json::as_bool) == Some(true)).then_some(s))
    })?
    .unwrap_or_else(empty_obj);
    let ask = st.get("ask").cloned().unwrap_or_else(empty_obj);
    let about_s = ask.get("about").map(ToString::to_string).unwrap_or_default();
    if !t.check(
        ask.get("open").and_then(Json::as_bool) == Some(true) && about_s.contains("/edswarm/statue"),
        format!("the human's click opens the Ask box about the statue ({ask})"),
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }

    // Tab to the head part, waiting for each press to change the part.
    let first_part = at(&ed.state(false)?, "ask.part").cloned().unwrap_or(Json::Null);
    let mut seen = vec![first_part];
    let mut lost = false;
    for _ in 0..6 {
        if seen.last().unwrap_or(&Json::Null).to_string().contains("head") {
            break;
        }
        let prev = seen.last().cloned().unwrap_or(Json::Null);
        os_key(hwnd, VK_TAB);
        let nxt = wait_for(Duration::from_secs(5), Duration::from_millis(100), || {
            let cur = at(&ed.state(false)?, "ask.part").cloned().unwrap_or(Json::Null);
            Ok((cur != prev).then_some(cur))
        })?;
        match nxt {
            Some(p) => seen.push(p),
            None => {
                lost = true;
                break;
            }
        }
    }
    let final_part = seen.last().map(ToString::to_string).unwrap_or_default();
    t.check(
        !lost,
        format!("every Tab the human presses in the Ask box changes its part ({seen:?})"),
    );
    t.check(
        final_part.contains("head"),
        format!("Tab picks the statue's head part ({seen:?})"),
    );

    os_chars(hwnd, WORDS);
    std::thread::sleep(Duration::from_millis(300));
    ed.shot(t, "ask_typing")?;

    // The words are the human's alone while they type.
    let est = ed.state(true)?.to_string();
    t.check(
        !contains_typed_words(&est),
        "editor_state (detailed) never contains the words being typed",
    );
    let (err, tree) = raw(
        ed.owner,
        "ui_tree",
        Json::obj([
            ("surface", Json::from("editor")),
            ("limit", Json::Num(200.0)),
        ]),
    )?;
    let tree_s = tree.to_string();
    t.check(
        err.is_none() && !contains_typed_words(&tree_s),
        format!(
            "ui_tree on the editor reads its panels and never contains them ({}, {} bytes)",
            short_str(err.as_deref().unwrap_or("read"), 120),
            tree_s.len()
        ),
    );
    let (err, _) = raw(
        ed.owner,
        "editor_input",
        Json::obj([("steps", Json::arr([Json::obj([("wait", Json::Num(2.0))])]))]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("window_held")),
        format!(
            "the owner's agent is refused editor_input while the box is open ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let (err, _) = raw(
        ed.owner,
        "ui_act",
        Json::obj([
            ("surface", Json::from("editor")),
            ("steps", Json::arr([Json::obj([("wait", Json::Num(2.0))])])),
        ]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("window_held")),
        format!(
            "... and ui_act on the editor ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let (err, _) = raw(
        &mut rev,
        "review_screen",
        Json::obj([("action", Json::from("open"))]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("window_typing")),
        format!(
            "a reviewer can't put the review screen over the box while the human types ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let (err, _) = raw(
        &mut sculptor,
        "ui_tree",
        Json::obj([
            ("surface", Json::from("editor")),
            ("limit", Json::Num(5.0)),
        ]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("owner_only")),
        format!(
            "a builder can't read the editor's screen ({})",
            short_str(err.as_deref().unwrap_or("it read it"), 100)
        ),
    );
    let (err, tree) = raw(&mut sculptor, "ui_tree", Json::obj([("limit", Json::Num(5.0))]))?;
    t.check(
        err.is_none() && text(&tree, "surface") == Some("game"),
        format!(
            "... and its ui_tree with no surface reads the game ({})",
            err.as_deref()
                .unwrap_or_else(|| text(&tree, "surface").unwrap_or("none"))
        ),
    );

    os_key(hwnd, probe::ENTER);
    let st = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = ed.settled(Duration::from_secs(10))?;
        Ok((at(&s, "ask.open").and_then(Json::as_bool) != Some(true)).then_some(s))
    })?
    .unwrap_or_else(empty_obj);
    t.check(
        text(&st, "status.text")
            .unwrap_or("")
            .contains("Asked the agents"),
        format!("Enter sends it ({:?})", text(&st, "status.text")),
    );
    let tl = call(
        &mut sculptor,
        "task_list",
        Json::obj([("tag", Json::from("ask"))]),
    )?;
    let tasks = tl
        .get("tasks")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    if !t.check(
        tasks.len() == 1,
        format!("one 'ask' task is on the board ({})", tasks.len()),
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    let first_tid = tasks[0].get("id").and_then(Json::as_u64).unwrap_or(0);
    let task_doc = call(
        &mut sculptor,
        "task_get",
        Json::obj([("id", Json::Num(first_tid as f64))]),
    )?;
    let task = task_doc.get("task").cloned().unwrap_or(task_doc);
    report_pairs.push((
        "task",
        Json::obj([
            ("id", task.get("id").cloned().unwrap_or(Json::Null)),
            ("title", task.get("title").cloned().unwrap_or(Json::Null)),
            (
                "posted_by",
                task.get("posted_by").cloned().unwrap_or(Json::Null),
            ),
            (
                "entities",
                task.get("entities").cloned().unwrap_or(Json::Null),
            ),
            ("parts", task.get("parts").cloned().unwrap_or(Json::Null)),
            ("tags", task.get("tags").cloned().unwrap_or(Json::Null)),
        ]),
    ));
    t.check(
        text(&task, "posted_by") == Some("window:owner"),
        format!("the human posted it ({:?})", text(&task, "posted_by")),
    );
    t.check(
        text(&task, "detail").unwrap_or("").contains(WORDS),
        "the task carries the request",
    );
    let ents = task
        .get("entities")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    t.check(
        ents.len() == 1
            && ents[0].get("id").and_then(Json::as_u64) == Some(statue)
            && text(&ents[0], "path") == Some("/edswarm/statue"),
        format!("the statue is its entity, by identity ({ents:?})"),
    );
    let parts = task.get("parts").cloned().unwrap_or_else(|| Json::arr([]));
    t.check(
        parts == expected_head_part(),
        format!("the head is its part descriptor ({parts})"),
    );

    // -- the sculptor takes it, claims, edits and submits --
    let tid = task.get("id").and_then(Json::as_u64).unwrap_or(first_tid);
    call(
        &mut sculptor,
        "task_take",
        Json::obj([("id", Json::Num(tid as f64))]),
    )?;
    let claim = call(
        &mut sculptor,
        "claim_take",
        Json::obj([
            ("path", Json::from("/edswarm/statue")),
            ("lease_s", Json::Num(900.0)),
            ("note", Json::from(format!("task {tid}: the head"))),
        ]),
    )?;
    let h0 = call(
        &mut sculptor,
        "world_history",
        Json::obj([("limit", Json::Num(1.0))]),
    )?;
    let since = at(&h0, "entries.0.id").and_then(Json::as_u64).unwrap_or(0);
    let wp_q = call(
        &mut sculptor,
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/edswarm/statue")),
            ("fields", Json::arr([Json::from("world_position")])),
        ]),
    )?;
    let wp = json_pt3(at(&wp_q, "items.0.world_position")).unwrap_or([0.0; 3]);
    let close_args = || {
        Json::obj([
            ("eye", pt3_json([wp[0] + 6.0, wp[1] + 6.5, wp[2] + 10.0])),
            ("target", pt3_json([wp[0], wp[1] + 3.4, wp[2]])),
            ("fov_y_deg", Json::Num(40.0)),
            ("width", Json::Num(480.0)),
            ("height", Json::Num(360.0)),
            ("response_format", Json::from("detailed")),
        ])
    };
    let before_doc = call(&mut sculptor, "sight_frame", close_args())?;
    let before_path = text(&before_doc, "image.path").map(str::to_owned);
    call(
        &mut sculptor,
        "world_set",
        Json::obj([
            ("path", Json::from("/edswarm/statue")),
            ("params", Json::obj([("head_size", Json::Num(1.8))])),
        ]),
    )?;
    std::thread::sleep(Duration::from_secs(2));
    let after_doc = call(&mut sculptor, "sight_frame", close_args())?;
    let after_path = text(&after_doc, "image.path").map(str::to_owned);
    let mut caps = Vec::new();
    if let Some(p) = &after_path {
        caps.push(Json::obj([
            ("path", Json::from(p.as_str())),
            ("kind", Json::from("frame")),
            ("caption", Json::from("after: head_size 1.8")),
        ]));
    }
    if let Some(p) = &before_path {
        caps.push(Json::obj([
            ("path", Json::from(p.as_str())),
            ("kind", Json::from("frame")),
            ("caption", Json::from("before: head_size 1.0")),
        ]));
    }
    report_pairs.push((
        "closeups",
        Json::obj([
            (
                "before",
                before_path.as_deref().map(Json::from).unwrap_or(Json::Null),
            ),
            (
                "after",
                after_path.as_deref().map(Json::from).unwrap_or(Json::Null),
            ),
        ]),
    ));
    let sub = call(
        &mut sculptor,
        "review_submit",
        Json::obj([
            ("title", Json::from("A bigger, rounder head")),
            ("kind", Json::from("asset")),
            ("task", Json::Num(tid as f64)),
            ("paths", Json::arr([Json::from("/edswarm/statue")])),
            ("journal_since", Json::Num(since as f64)),
            ("summary", Json::from("head_size 1.0 -> 1.8, as asked")),
            ("captures", Json::arr(caps)),
        ]),
    )?;
    let sub_id = sub.get("id").and_then(Json::as_u64);
    report_pairs.push((
        "submission",
        sub.get("id").cloned().unwrap_or(Json::Null),
    ));
    let hist_doc = call(
        &mut sculptor,
        "world_history",
        Json::obj([
            ("path_prefix", Json::from("/edswarm/statue")),
            ("limit", Json::Num(20.0)),
        ]),
    )?;
    let hist = hist_doc
        .get("entries")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let mine = hist.iter().any(|h| text(h, "by") == Some("sculptor"));
    let preview: Vec<_> = hist
        .iter()
        .take(4)
        .map(|h| (h.get("id").and_then(Json::as_u64), text(h, "by")))
        .collect();
    t.check(
        mine,
        format!("world_history names the sculptor's edit ({preview:?})"),
    );
    t.check(
        sub_id.is_some(),
        format!("the sculptor submits it for review ({sub_id:?})"),
    );
    let sub_id_u = sub_id.unwrap_or(0);

    // -- review R1, B2: a lead's review screen over the Ask box takes none of the human's keys --
    let tb = ed.widget("tb_ask")?.unwrap_or([0.0; 4]);
    let tc = rect_centre(tb);
    park_cursor(hwnd);
    os_click(hwnd, tc[0], tc[1]);
    let st = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
        let s = ed.state(false)?;
        Ok((at(&s, "ask.open").and_then(Json::as_bool) == Some(true)).then_some(s))
    })?
    .unwrap_or_else(empty_obj);
    t.check(
        at(&st, "ask.open").and_then(Json::as_bool) == Some(true),
        "the human opens the Ask box again",
    );
    os_chars(hwnd, "and paint it ");
    let (err, _) = raw(
        &mut lead,
        "review_screen",
        Json::obj([
            ("action", Json::from("open")),
            ("id", Json::Num(sub_id_u as f64)),
        ]),
    )?;
    t.check(
        err.is_none(),
        format!(
            "a granted lead opens the review screen while the human types ({})",
            short_str(err.as_deref().unwrap_or("opened"), 100)
        ),
    );
    os_chars(hwnd, "red");
    os_key(hwnd, probe::ENTER);
    std::thread::sleep(Duration::from_millis(500));
    t.check(
        submission_pending(&mut sculptor, sub_id_u)?,
        "the human's Enter approved nothing: the submission still waits",
    );
    let asks_n = call(
        &mut sculptor,
        "task_list",
        Json::obj([("tag", Json::from("ask"))]),
    )?
    .get("tasks")
    .and_then(Json::as_array)
    .map(<[Json]>::len)
    .unwrap_or(0);
    t.check(
        asks_n == 1,
        format!("... and posted nothing ({asks_n} ask task)"),
    );
    t.check(
        at(&ed.state(false)?, "ask.open").and_then(Json::as_bool) != Some(true),
        "the box closed when the screen took the window",
    );
    // Pause past key hold, then press Enter: focus moved to Close, decides nothing.
    std::thread::sleep(Duration::from_millis(1200));
    os_key(hwnd, probe::ENTER);
    std::thread::sleep(Duration::from_millis(600));
    t.check(
        submission_pending(&mut sculptor, sub_id_u)?,
        "an Enter after a pause approves nothing either",
    );
    let rv_st = call(
        ed.owner,
        "review_screen",
        Json::obj([("action", Json::from("status"))]),
    )?;
    t.check(
        rv_st.get("open").and_then(Json::as_bool) != Some(true),
        "... it closes the review screen (its focus was moved to Close)",
    );
    // Dismiss the lead alert toast.
    let toast = wait_for(Duration::from_secs(5), Duration::from_millis(100), || {
        let ei = call(ed.owner, "engine_info", empty_obj())?;
        Ok(at(&ei, "window.security")
            .filter(|v| !v.is_null())
            .cloned())
    })?;
    let dismiss = toast.as_ref().and_then(|s| {
        s.get("buttons")?.as_array()?.iter().find(|b| text(b, "label") == Some("Dismiss")).cloned()
    });
    let btn_labels: Vec<&str> = toast
        .as_ref()
        .and_then(|s| s.get("buttons"))
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|b| text(b, "label")).collect())
        .unwrap_or_default();
    if t.check(
        dismiss.is_some(),
        format!("the lead's open raised an alert the human can dismiss ({btn_labels:?})"),
    ) {
        if let Some(rect) = dismiss.as_ref().and_then(|b| json_rect(b.get("rect"))) {
            std::thread::sleep(Duration::from_millis(600));
            let dc = rect_centre(rect);
            park_cursor(hwnd);
            os_click(hwnd, dc[0], dc[1]);
            let gone = wait_for(Duration::from_secs(5), Duration::from_millis(100), || {
                let ei = call(ed.owner, "engine_info", empty_obj())?;
                let sec = at(&ei, "window.security");
                Ok(sec.is_none_or(Json::is_null).then_some(true))
            })?;
            t.check(gone == Some(true), "the human's click dismisses it");
        }
    }

    // -- the panels, driven by the owner's agent (ui_act on the editor) --
    let (err, _) = ui_click(ed.owner, "tab_swarm")?;
    t.check(
        err.is_none(),
        format!(
            "ui_act presses tab_swarm ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let _ = ui_click(ed.owner, "sw_place")?;
    let sw = ed
        .settled(Duration::from_secs(10))?
        .get("swarm")
        .cloned()
        .unwrap_or_else(empty_obj);
    t.check(
        sw.get("shown").and_then(Json::as_bool) == Some(true)
            && text(&sw, "view") == Some("journal")
            && at(&sw, "place.entity_path").and_then(Json::as_str) == Some("/edswarm/statue"),
        format!(
            "the journal timeline filters to the statue ({:?}, {:?})",
            text(&sw, "view"),
            sw.get("place")
        ),
    );
    let rows = sw
        .get("rows")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let sculpt: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| text(r, "label").unwrap_or("").contains("sculptor"))
        .map(|(i, _)| i)
        .collect();
    let task_badge = format!("task {tid}");
    let has_badge = sculpt
        .iter()
        .any(|&i| text(&rows[i], "badge").unwrap_or("").contains(&task_badge));
    let labels6: Vec<&str> = rows
        .iter()
        .take(6)
        .filter_map(|r| text(r, "label"))
        .collect();
    t.check(
        !sculpt.is_empty() && has_badge,
        format!("the timeline names the sculptor on the statue, with the task ({labels6:?})"),
    );
    if let Some(&first_i) = sculpt.first() {
        let _ = ui_click(ed.owner, &format!("sw_row[{first_i}]"))?;
        let sw = ed
            .settled(Duration::from_secs(10))?
            .get("swarm")
            .cloned()
            .unwrap_or_else(empty_obj);
        let highlighted = sw
            .get("highlight")
            .and_then(Json::as_array)
            .is_some_and(|a| a.iter().any(|x| x.as_u64() == Some(statue)));
        let detail = text(&sw, "detail").unwrap_or("");
        t.check(
            highlighted && detail.contains("sculptor"),
            format!(
                "selecting it highlights the statue and names the agent ({:?}, {})",
                sw.get("highlight"),
                short_str(detail, 100)
            ),
        );
    }
    ed.shot(t, "journal_timeline")?;

    // The claim map and the Claims view.
    let _ = ui_click(ed.owner, "tb_claims")?;
    let _ = ui_click(ed.owner, "sw_claims")?;
    let sw = ed
        .settled(Duration::from_secs(10))?
        .get("swarm")
        .cloned()
        .unwrap_or_else(empty_obj);
    let claims_rows = sw
        .get("rows")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let has_sculptor_claim = claims_rows
        .iter()
        .any(|r| text(r, "label").unwrap_or("").starts_with("sculptor:"));
    let cl_labels: Vec<&str> = claims_rows
        .iter()
        .take(5)
        .filter_map(|r| text(r, "label"))
        .collect();
    t.check(
        sw.get("claim_map").and_then(Json::as_bool) == Some(true) && has_sculptor_claim,
        format!("the claim map is on and the Claims view lists the sculptor's claim ({cl_labels:?})"),
    );
    ed.shot(t, "claim_map")?;

    // The cost dashboard.
    let _ = ui_click(ed.owner, "sw_cost")?;
    let sw = ed
        .settled(Duration::from_secs(10))?
        .get("swarm")
        .cloned()
        .unwrap_or_else(empty_obj);
    let cost_row = sw
        .get("rows")
        .and_then(Json::as_array)
        .and_then(|a| {
            a.iter()
                .find(|r| text(r, "label").unwrap_or("").starts_with("sculptor:"))
                .and_then(|r| text(r, "label"))
        })
        .map(str::to_owned);
    t.check(
        cost_row
            .as_deref()
            .is_some_and(|l| !l.contains(" 0 commits") && !l.contains(" 0 calls")),
        format!("the cost dashboard counts the sculptor's calls and commits ({cost_row:?})"),
    );
    report_pairs.push((
        "cost_row",
        cost_row.as_deref().map(Json::from).unwrap_or(Json::Null),
    ));
    ed.shot(t, "cost")?;

    // Paired perf capture: inspector (claim map off) vs panels (claim map on).
    let caps_dir = out.join("captures");
    let mut insp_cpu = None;
    let mut pan_cpu = None;
    let mut insp_errs: Vec<Json> = Vec::new();
    let mut pan_errs: Vec<Json> = Vec::new();
    let mut insp_frame_ms = Json::Null;
    let mut pan_frame_ms = Json::Null;
    for mode in ["inspector", "panels"] {
        let tab = if mode == "inspector" {
            "tab_inspector"
        } else {
            "tab_swarm"
        };
        let _ = ui_click(ed.owner, tab)?;
        let cm_on = at(&ed.settled(Duration::from_secs(10))?, "swarm.claim_map")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if (mode == "panels") != cm_on {
            let btn = if mode == "inspector" {
                "tb_claims_on"
            } else {
                "tb_claims"
            };
            let _ = ui_click(ed.owner, btn)?;
        }
        let label = format!("edswarm_{mode}");
        let perf = call(
            &mut other,
            "perf_capture",
            Json::obj([
                ("frames", Json::Num(frames as f64)),
                ("trace", Json::Bool(false)),
                ("label", Json::from(label.as_str())),
            ]),
        )?;
        let errs: Vec<Json> = perf
            .get("budget_errors")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter(|e| is_frame_error(e)).cloned().collect())
            .unwrap_or_default();
        let cpu = cpu_frame_metrics(&caps_dir, &label).cpu_frame_p95_ms;
        if mode == "inspector" {
            insp_frame_ms = perf.get("frame_ms").cloned().unwrap_or(Json::Null);
            insp_cpu = cpu;
            insp_errs = errs;
        } else {
            pan_frame_ms = perf.get("frame_ms").cloned().unwrap_or(Json::Null);
            pan_cpu = cpu;
            pan_errs = errs;
        }
    }
    let others_n = other_engines(eng.pid());
    report_pairs.push((
        "perf",
        Json::arr([Json::obj([
            (
                "inspector",
                Json::obj([
                    ("frame_ms", insp_frame_ms),
                    (
                        "cpu_frame_p95_ms",
                        insp_cpu.map(Json::Num).unwrap_or(Json::Null),
                    ),
                    ("frame_budget_errors", Json::arr(insp_errs.clone())),
                ]),
            ),
            (
                "panels",
                Json::obj([
                    ("frame_ms", pan_frame_ms),
                    (
                        "cpu_frame_p95_ms",
                        pan_cpu.map(Json::Num).unwrap_or(Json::Null),
                    ),
                    ("frame_budget_errors", Json::arr(pan_errs.clone())),
                ]),
            ),
            ("other_engines_running", Json::Num(others_n as f64)),
        ])]),
    ));
    t.check(
        pan_errs.is_empty(),
        format!(
            "the window's frame budgets hold with the panels and claim map on ({pan_errs:?}; inspector alone then: {insp_errs:?})"
        ),
    );
    t.check(
        match (insp_cpu, pan_cpu) {
            (Some(b), Some(p)) => p - b <= 1.0,
            _ => false,
        },
        format!(
            "the panels and claim map add at most 1 ms to the engine thread's frame, p95 ({insp_cpu:?} -> {pan_cpu:?} ms)"
        ),
    );

    let _ = ui_click(ed.owner, "tab_swarm")?;

    // Cost at the limits: bulk journal scan.
    if bulk > 0 {
        call(
            &mut other,
            "world_spawn",
            Json::obj([
                ("name", Json::from("bulk")),
                ("shape", Json::from("group")),
            ]),
        )?;
        for b in 0..(bulk / 1000) {
            let ops: Vec<Json> = (0..1000)
                .map(|i| {
                    Json::obj([
                        ("op", Json::from("spawn")),
                        ("name", Json::from(format!("b{b}_{i:04}"))),
                        ("shape", Json::from("group")),
                        ("parent", Json::from("/bulk")),
                    ])
                })
                .collect();
            call(&mut other, "world_batch", Json::obj([("ops", Json::arr(ops))]))?;
        }
        let _ = ui_click(ed.owner, "sw_journal")?;
        let _ = ui_click(ed.owner, "sw_place")?;
        let sw = ed
            .settled(Duration::from_secs(10))?
            .get("swarm")
            .cloned()
            .unwrap_or_else(empty_obj);
        let scan = call(
            &mut other,
            "perf_capture",
            Json::obj([
                ("frames", Json::Num(120.0)),
                ("trace", Json::Bool(false)),
                ("label", Json::from("edswarm_scan")),
            ]),
        )?;
        report_pairs.push((
            "scan",
            Json::obj([
                ("place", sw.get("place").cloned().unwrap_or(Json::Null)),
                ("note", sw.get("note").cloned().unwrap_or(Json::Null)),
                ("frame_ms", scan.get("frame_ms").cloned().unwrap_or(Json::Null)),
                (
                    "budget_errors",
                    scan.get("budget_errors").cloned().unwrap_or(Json::Null),
                ),
            ]),
        ));
        let serrs: Vec<Json> = scan
            .get("budget_errors")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter(|e| is_frame_error(e)).cloned().collect())
            .unwrap_or_default();
        t.check(
            serrs.is_empty(),
            format!(
                "the frame budgets hold while the timeline filters {bulk} bulk changes ({serrs:?}; {:?})",
                sw.get("note")
            ),
        );
    }

    // -- the human opens it from the Review view and approves it in the review screen --
    let _ = ui_click(ed.owner, "sw_review")?;
    let sw = ed
        .settled(Duration::from_secs(10))?
        .get("swarm")
        .cloned()
        .unwrap_or_else(empty_obj);
    let rrows = sw
        .get("rows")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let prefix = format!("#{sub_id_u} ");
    let rrow = rrows
        .iter()
        .position(|r| text(r, "label").unwrap_or("").starts_with(&prefix));
    let rlabels: Vec<&str> = rrows
        .iter()
        .take(4)
        .filter_map(|r| text(r, "label"))
        .collect();
    if t.check(
        rrow.is_some(),
        format!("the Review view lists the submission ({rlabels:?})"),
    ) {
        let idx = rrow.unwrap_or(0);
        let _ = ui_click(ed.owner, &format!("sw_row[{idx}]"))?;
        ed.settled(Duration::from_secs(10))?;
        let ow = ed.widget("sw_open_review")?;
        if t.check(ow.is_some(), "the Review view offers Open in the review screen") {
            let oc = rect_centre(ow.unwrap_or([0.0; 4]));
            park_cursor(hwnd);
            os_click(hwnd, oc[0], oc[1]);
            let rs = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
                let r = call(
                    ed.owner,
                    "review_screen",
                    Json::obj([("action", Json::from("status"))]),
                )?;
                Ok((r.get("open").and_then(Json::as_bool) == Some(true)).then_some(r))
            })?
            .unwrap_or_else(empty_obj);
            t.check(
                rs.get("open").and_then(Json::as_bool) == Some(true),
                format!(
                    "the human's click opens the review screen on it ({})",
                    rs.get("shown").unwrap_or(&rs)
                ),
            );
            std::thread::sleep(Duration::from_millis(1500));
            ed.shot(t, "review_screen")?;
            os_key(hwnd, probe::ENTER);
            let dec = wait_for(Duration::from_secs(10), Duration::from_millis(100), || {
                let s = call(
                    &mut sculptor,
                    "review_list",
                    Json::obj([("id", Json::Num(sub_id_u as f64))]),
                )?;
                Ok((text(&s, "status") == Some("approved")).then_some(s))
            })?;
            let dec = match dec {
                Some(d) => d,
                None => call(
                    &mut sculptor,
                    "review_list",
                    Json::obj([("id", Json::Num(sub_id_u as f64))]),
                )?,
            };
            t.check(
                text(&dec, "status") == Some("approved")
                    && text(&dec, "decided_by") == Some("window:owner"),
                format!(
                    "the human approved it at the window ({:?}, {:?})",
                    text(&dec, "status"),
                    text(&dec, "decided_by")
                ),
            );
            os_key(hwnd, VK_F9);
            std::thread::sleep(Duration::from_millis(500));
            let st = wait_for(Duration::from_secs(5), Duration::from_millis(100), || {
                let s = ed.settled(Duration::from_secs(10))?;
                Ok(at(&s, "swarm.selected")
                    .is_none_or(Json::is_null)
                    .then_some(s))
            })?;
            let st = match st {
                Some(s) => s,
                None => ed.state(false)?,
            };
            t.check(
                at(&st, "swarm.selected").is_none_or(Json::is_null)
                    && text(&st, "status.text")
                        .unwrap_or("")
                        .contains("was approved"),
                format!(
                    "the decided submission leaves the Review view and the status says so ({:?}, {:?})",
                    at(&st, "swarm.selected"),
                    text(&st, "status.text")
                ),
            );
            ed.shot(t, "approved")?;
        }
    }

    call(
        &mut sculptor,
        "claim_release",
        Json::obj([("id", claim.get("id").cloned().unwrap_or(Json::Null))]),
    )?;
    call(
        &mut sculptor,
        "task_done",
        Json::obj([
            ("id", Json::Num(tid as f64)),
            ("summary", Json::from("head_size 1.8, approved")),
        ]),
    )?;
    let (del_err, _) = raw(
        &mut sculptor,
        "project_delete",
        Json::obj([("path", Json::from(RECIPE))]),
    )?;
    t.check(
        del_err.is_none(),
        format!(
            "the test recipe is deleted from the game's assets ({})",
            short_str(del_err.as_deref().unwrap_or(""), 120)
        ),
    );
    let shots = ed.shots;
    owner.close();
    sculptor.close();
    other.close();
    rev.close();
    lead.close();
    Ok((shots, Json::obj(report_pairs)))
}

pub fn edswarm_check(cx: &mut Cx) -> Result<String, String> {
    if !cfg!(windows) {
        return Ok(
            "skip: the edswarm check drives the real window (Windows only for now)".to_owned(),
        );
    }
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        let _ = remove_tree(&out);
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let leftover = leftover_path();
    if leftover.exists() {
        let _ = std::fs::remove_file(&leftover);
    }
    let _guard = LeftoverGuard(leftover);

    let perf_s = perf_toml().to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);

    let mut eng = ProcEngine::start(
        &exe,
        port,
        &out.join("engine.log"),
        &[
            "--adapter",
            "integrated",
            "--size",
            "1280x800",
            "--perf",
            &perf_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--saves",
            &saves_s,
            "--owner",
            "owner-proxy",
            "--reviewer",
            "rev-1",
            "--lead",
            "lead-1",
            "--",
            "--seed",
            "7",
            "--mute",
            "--intro",
            "off",
            "--title",
            "off",
        ],
        &out,
    )?;
    let (shots, report_json) = run_edswarm(&mut t, &eng, &out, 240, 100_000)?;
    let (_, log) = eng.stop()?;
    let val_errs = ProcEngine::validation_errors(&log);
    t.check(
        val_errs == Some(0),
        format!("validation errors at shutdown: {val_errs:?}"),
    );
    let mut report_pairs: Vec<(String, Json)> = match report_json {
        Json::Obj(p) => p,
        _ => Vec::new(),
    };
    report_pairs.push((
        "validation_errors".to_owned(),
        val_errs.map(|n| Json::Num(n as f64)).unwrap_or(Json::Null),
    ));
    report_pairs.push((
        "shots".to_owned(),
        Json::arr(shots.into_iter().map(Json::from)),
    ));
    let report = Json::Obj(report_pairs);
    let _ = std::fs::write(out.join("report.json"), report.to_pretty());
    t.finish(format!("edswarm check finished; report in {}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statue_recipe_has_expected_parts_and_params() {
        let s = statue_recipe();
        assert_eq!(text(&s, "name"), Some("edswarm_statue"));
        assert_eq!(
            at(&s, "params.head_size.default").and_then(Json::as_f64),
            Some(1.0)
        );
        let parts = at(&s, "parts").and_then(Json::as_array).unwrap();
        let names: Vec<&str> = parts.iter().filter_map(|p| text(p, "name")).collect();
        assert_eq!(names, ["plinth", "body", "head"]);
    }

    #[test]
    fn expected_head_part_descriptor_matches_contract() {
        let p = expected_head_part();
        assert_eq!(
            p,
            Json::parse(r#"[{"kind":"recipe_part","entity":0,"name":"head"}]"#).unwrap()
        );
    }

    #[test]
    fn typed_words_redaction_check_matches_full_and_partial_phrases() {
        assert!(contains_typed_words("Make the head bigger and rounder"));
        assert!(contains_typed_words("... head bigger ..."));
        assert!(!contains_typed_words(r#"{"open":true,"len":32}"#));
    }

    #[test]
    fn frame_error_filter_keeps_only_frame_metrics() {
        let gpu = Json::parse(r#"{"metric":"gpu_ms","actual":20.0}"#).unwrap();
        let cpu = Json::parse(r#"{"metric":"cpu_frame_p95_ms","actual":12.0}"#).unwrap();
        assert!(is_frame_error(&gpu));
        assert!(!is_frame_error(&cpu));
    }
}
