//! `eddraw_check`: the editor's draw tools end to end in the real window (`docs/design/EDITOR.md`,
//! "Draw tools"), ported from `scripts/eddraw_check.py`.
//!
//! Uses `specula_platform::probe` (hands-off posted window messages only: `window_of`, `shot`,
//! `pointer_move`, `pointer_button`, `focus`, `foreground_pid`). Reuses shared helpers from
//! `super::editor`.

use std::path::Path;
use std::time::Duration;

use specula_core::Json;
use specula_platform::probe;

use super::editor::{
    call, empty_obj, find_window, json_f64, json_pt3, json_rect, os_click, park_cursor,
    patch_colour, pt2_json, pt3_json, raw, rect_centre, short_str, wait_for, wait_hello, Editor,
};
use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const FIELD_FILE: &str = "assets/recipes/draw_field.json";
const CRATE_FILE: &str = "assets/recipes/draw_crate.json";
const FENCE_FILE: &str = "assets/recipes/draw_fence.json";
const BARREL_FILE: &str = "assets/recipes/draw_barrel.json";
const KEG_FILE: &str = "assets/recipes/draw_keg.json";
const DOTS_FILE: &str = "assets/recipes/draw_dots.json";

fn field_recipe() -> Json {
    Json::parse(
        r##"{
  "recipe": 1,
  "name": "draw_field",
  "seed": 9,
  "parts": [{
    "name": "ground",
    "material": "slab_stone",
    "generate": {
      "op": "terrain",
      "render": "terrain",
      "size": [96, 96],
      "samples": [97, 97],
      "layers": [{"kind": "fbm", "scale": 60, "octaves": 3, "amplitude": 3}],
      "splat": [
        {"name": "grass", "color": "#5a7a3a"},
        {"name": "earth", "color": "#6b5138"}
      ]
    }
  }]
}"##,
    )
    .expect("valid field recipe JSON")
}

fn crate_recipe(name: &str) -> Json {
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from(name)),
        ("collider", Json::from("none")),
        ("lods", Json::arr([])),
        (
            "parts",
            Json::arr([Json::obj([
                ("name", Json::from("box")),
                ("material", Json::from("slab_stone")),
                (
                    "shape",
                    Json::obj([
                        ("op", Json::from("box")),
                        ("size", pt3_json([6.0, 6.0, 6.0])),
                        ("bevel", Json::Num(0.0)),
                    ]),
                ),
            ])]),
        ),
    ])
}

fn barrel_recipe(name: &str) -> Json {
    let mut profile = Vec::with_capacity(11);
    profile.push(pt2_json([0.0, 0.0]));
    for k in 0..9 {
        profile.push(pt2_json([3.0, 0.75 * k as f64]));
    }
    profile.push(pt2_json([0.0, 6.0]));
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from(name)),
        ("collider", Json::from("none")),
        ("lods", Json::arr([])),
        (
            "parts",
            Json::arr([Json::obj([
                ("name", Json::from("side")),
                ("material", Json::from("slab_stone")),
                (
                    "shape",
                    Json::obj([
                        ("op", Json::from("lathe")),
                        ("segments", Json::Num(32.0)),
                        ("profile", Json::arr(profile)),
                    ]),
                ),
            ])]),
        ),
    ])
}

fn fence_recipe() -> Json {
    Json::parse(
        r#"{
  "recipe": 1,
  "name": "draw_fence",
  "collider": "none",
  "lods": [],
  "parts": [
    {"name": "slab", "material": "slab_stone", "shape": {"op": "box", "size": [14, 0.2, 8], "bevel": 0.0}},
    {"name": "rail", "material": "slab_stone", "shape": {"op": "sweep", "profile": {"rect": [0.3, 0.3]}, "path": [[-5, 1.5, 0], [0, 1.5, 0], [5, 1.5, 0]], "scales": [1, 0.6, 1]}},
    {"name": "wire", "material": "slab_stone", "shape": {"op": "sweep", "profile": {"rect": [0.1, 0.1]}, "path": [[-5, 0.6, 2], [5, 0.6, 2]]}}
  ]
}"#,
    )
    .expect("valid fence recipe JSON")
}

fn fence_rail_original_path() -> Json {
    Json::arr([
        pt3_json([-5.0, 1.5, 0.0]),
        pt3_json([0.0, 1.5, 0.0]),
        pt3_json([5.0, 1.5, 0.0]),
    ])
}

fn fence_rail_original_scales() -> Json {
    Json::arr([Json::Num(1.0), Json::Num(0.6), Json::Num(1.0)])
}

fn arc_points(cx: f64, cy: f64) -> Vec<[f64; 2]> {
    (0..17)
        .map(|k| {
            let kf = k as f64;
            let u = 2.0 * kf / 16.0 - 1.0;
            [cx - 170.0 + 340.0 * kf / 16.0, cy + 40.0 - 90.0 * (1.0 - u * u)]
        })
        .collect()
}

fn edits_of(mcp: &mut Mcp, path: &str, json_path: &str) -> Result<(Json, Option<u64>), String> {
    let (err, j) = raw(
        mcp,
        "project_read",
        Json::obj([
            ("path", Json::from(path)),
            ("json_path", Json::from(json_path)),
            ("problems", Json::Bool(false)),
        ]),
    )?;
    if err.is_some() {
        return Ok((Json::arr([]), None));
    }
    let val = j.get("value").cloned().unwrap_or_else(|| Json::arr([]));
    let ver = j.get("version").and_then(Json::as_u64);
    Ok((val, ver))
}

fn edits_list(mcp: &mut Mcp, path: &str, json_path: &str) -> Result<Vec<Json>, String> {
    let (val, _) = edits_of(mcp, path, json_path)?;
    Ok(val.as_array().map(<[Json]>::to_vec).unwrap_or_default())
}

fn recipe_version(mcp: &mut Mcp, file: &str) -> Result<Option<u64>, String> {
    Ok(edits_of(mcp, file, "name")?.1)
}

fn model_ready(mcp: &mut Mcp, path: &str) -> Result<bool, String> {
    let (_, j) = raw(
        mcp,
        "world_query",
        Json::obj([
            ("path_prefix", Json::from(path)),
            (
                "fields",
                Json::arr([Json::from("path"), Json::from("model_state")]),
            ),
            ("limit", Json::Num(4.0)),
        ]),
    )?;
    let ready = j
        .get("items")
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|e| text(e, "path") == Some(path)))
        .is_some_and(|e| text(e, "model_state") == Some("ready"));
    Ok(ready)
}

fn select_path(ed: &mut Editor<'_>, path: &str) -> Result<bool, String> {
    let prefix_match = |p: &str| path.starts_with(p) && path.as_bytes().get(p.len()) == Some(&b'/');
    for _ in 0..6 {
        let s = ed.settled(Duration::from_secs(10))?;
        let sel: Vec<&str> = s
            .get("selection")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| text(x, "path")).collect())
            .unwrap_or_default();
        if sel == [path] {
            return Ok(true);
        }
        let rows = at(&s, "outliner.rows")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        let detailed = ed.state(true)?;
        let widgets = detailed.get("widgets");
        if let Some(hit) = rows.iter().find(|r| text(r, "path") == Some(path)) {
            if let Some(row) = hit.get("row").and_then(Json::as_u64) {
                let key = format!("ol_row[{row}]");
                if let Some(rect) = json_rect(widgets.and_then(|w| w.get(&key))) {
                    ed.input(vec![
                        Json::obj([("click", pt2_json(rect_centre(rect)))]),
                        Json::obj([("wait", Json::Num(3.0))]),
                    ])?;
                    continue;
                }
            }
        }
        if let Some(parent) = rows.iter().find(|r| {
            text(r, "path").is_some_and(prefix_match)
                && r.get("has_children").and_then(Json::as_bool) == Some(true)
                && r.get("expanded").and_then(Json::as_bool) != Some(true)
        }) {
            if let Some(row) = parent.get("row").and_then(Json::as_u64) {
                let key = format!("ol_x[{row}]");
                if let Some(rect) = json_rect(widgets.and_then(|w| w.get(&key))) {
                    ed.input(vec![
                        Json::obj([("click", pt2_json(rect_centre(rect)))]),
                        Json::obj([("wait", Json::Num(3.0))]),
                    ])?;
                    continue;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(false)
}

fn press_ui(ed: &mut Editor<'_>, widget: &str) -> Result<Option<String>, String> {
    let (err, _) = raw(
        ed.owner,
        "ui_act",
        Json::obj([
            ("surface", Json::from("editor")),
            (
                "steps",
                Json::arr([
                    Json::obj([("click", Json::from(widget))]),
                    Json::obj([("wait", Json::Num(2.0))]),
                ]),
            ),
        ]),
    )?;
    Ok(err)
}

fn stroke_done(ed: &mut Editor<'_>, words: &str, timeout: Duration) -> Result<Json, String> {
    let got = wait_for(timeout, Duration::from_millis(100), || {
        let s = ed.state(false)?;
        let busy_edits = at(&s, "busy.edits").and_then(Json::as_bool).unwrap_or(false);
        let txt = text(&s, "status.text").unwrap_or("");
        if !busy_edits && (txt.contains(words) || txt.contains("not done") || txt.contains("Not sent"))
        {
            Ok(Some(s))
        } else {
            Ok(None)
        }
    })?;
    match got {
        Some(s) => Ok(s),
        None => ed.state(false),
    }
}

/// Posts a left-button drag via `specula_platform::probe` (never moves the global pointer).
fn os_drag(hwnd: probe::Outside, a: [f64; 2], b: [f64; 2], steps: usize) {
    let _ = probe::pointer_move(hwnd, a[0] as i32, a[1] as i32, false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = probe::pointer_button(hwnd, a[0] as i32, a[1] as i32, true);
    for k in 1..=steps {
        std::thread::sleep(Duration::from_millis(30));
        let t = k as f64 / steps as f64;
        let x = a[0] + (b[0] - a[0]) * t;
        let y = a[1] + (b[1] - a[1]) * t;
        let _ = probe::pointer_move(hwnd, x as i32, y as i32, true);
    }
    std::thread::sleep(Duration::from_millis(50));
    let _ = probe::pointer_button(hwnd, b[0] as i32, b[1] as i32, false);
    std::thread::sleep(Duration::from_millis(200));
}

fn path_bends(path: &[Json]) -> bool {
    let mut zs: Vec<i64> = path
        .iter()
        .filter_map(Json::as_array)
        .filter_map(|p| p.get(2).and_then(Json::as_f64))
        .map(|z| (z * 100.0).round() as i64)
        .collect();
    zs.sort_unstable();
    zs.dedup();
    zs.len() >= 3
}

fn with_extra(base: Json, extra: &[(&str, Json)]) -> Json {
    let mut pairs = match base {
        Json::Obj(p) => p,
        _ => Vec::new(),
    };
    for (k, v) in extra {
        pairs.push(((*k).to_owned(), v.clone()));
    }
    Json::Obj(pairs)
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn run_eddraw(
    t: &mut Tally<'_>,
    eng: &ProcEngine,
    out: &Path,
) -> Result<(Vec<String>, Json), String> {
    let mut owner = eng.mcp("owner")?;
    let mut builder = eng.mcp("builder")?;
    wait_hello(&mut owner, "owner-proxy", "owner")?;
    wait_hello(&mut builder, "bob", "builder")?;
    let mut report_pairs: Vec<(&str, Json)> = vec![("adapter", Json::from("integrated"))];

    let hwnd = wait_for(Duration::from_secs(30), Duration::from_millis(100), || {
        Ok(find_window(eng.pid()))
    })?;
    let Some(hwnd) = hwnd else {
        t.check(false, "the engine has a window");
        return Ok((Vec::new(), Json::obj(report_pairs)));
    };
    let front = probe::foreground_pid();
    t.check(
        front != Some(eng.pid()),
        "the engine's window opened without taking the keyboard (it is not the foreground window)",
    );

    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::from("/field")),
            ("recipe", Json::from("recipes/draw_field.json")),
        ]),
    )?;
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::from("/crate")),
            ("recipe", Json::from("recipes/draw_crate.json")),
            ("position", pt3_json([0.0, 12.0, 0.0])),
        ]),
    )?;
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::from("/fence")),
            ("recipe", Json::from("recipes/draw_fence.json")),
            ("position", pt3_json([60.0, 20.0, 0.0])),
        ]),
    )?;
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::from("/barrel")),
            ("recipe", Json::from("recipes/draw_barrel.json")),
            ("position", pt3_json([0.0, 12.0, 40.0])),
        ]),
    )?;
    call(
        &mut builder,
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::from("/keg")),
            ("recipe", Json::from("recipes/draw_keg.json")),
            ("position", pt3_json([0.0, 30.0, -80.0])),
            ("scale", pt3_json([3.0, 3.0, 3.0])),
        ]),
    )?;
    let tools = builder.tools()?;
    t.check(
        tools.iter().any(|x| x == "model_paint")
            && tools.iter().any(|x| x == "terrain_edit")
            && tools.iter().any(|x| x == "model_path"),
        "model_paint, model_path and terrain_edit are listed",
    );

    // ---- tool guards: wrong-typed dry_run or expect_version refused, writes nothing ----
    let stroke3 = Json::obj([
        ("at", pt3_json([3.0, 6.0, 3.0])),
        ("radius", Json::Num(0.5)),
        ("color", Json::from("#ff0000")),
    ]);
    let guard_calls: Vec<(&str, &str, Json)> = vec![
        (
            "model_paint",
            DOTS_FILE,
            Json::obj([
                ("recipe", Json::from("recipes/draw_dots.json")),
                ("strokes", Json::arr([stroke3.clone()])),
            ]),
        ),
        (
            "model_path",
            FENCE_FILE,
            Json::obj([
                ("recipe", Json::from("recipes/draw_fence.json")),
                ("part", Json::from("wire")),
                ("points", Json::arr([pt2_json([0.0, 0.0]), pt2_json([1.0, 0.0])])),
            ]),
        ),
        (
            "terrain_edit",
            FIELD_FILE,
            Json::obj([
                ("recipe", Json::from("recipes/draw_field.json")),
                (
                    "strokes",
                    Json::arr([Json::obj([
                        ("op", Json::from("raise")),
                        ("at", pt2_json([0.0, 0.0])),
                        ("radius", Json::Num(2.0)),
                        ("amount", Json::Num(0.1)),
                    ])]),
                ),
            ]),
        ),
    ];
    let bad_args: Vec<(&str, Json)> = vec![
        ("dry_run", Json::from("true")),
        ("dry_run", Json::Num(1.0)),
        ("expect_version", Json::from("1")),
        ("expect_version", Json::Num(-1.0)),
        ("expect_version", Json::Num(1.5)),
    ];
    let mut slipped = Vec::new();
    for (tool, file, base) in &guard_calls {
        for (bk, bv) in &bad_args {
            let v0 = recipe_version(&mut builder, file)?;
            let args = with_extra(base.clone(), &[(*bk, bv.clone())]);
            let (err, _) = raw(&mut builder, tool, args)?;
            let v1 = recipe_version(&mut builder, file)?;
            let refused = err.as_deref().is_some_and(|e| e.contains("invalid_argument"));
            if !refused || v1 != v0 {
                slipped.push(format!(
                    "({tool}, {bk}={bv}, {})",
                    short_str(err.as_deref().unwrap_or("it ran"), 80)
                ));
            }
        }
    }
    t.check(
        slipped.is_empty(),
        format!(
            "model_paint, model_path and terrain_edit refuse a wrong-typed dry_run or expect_version and write nothing ({:?})",
            &slipped[..slipped.len().min(3)]
        ),
    );
    let (dry_err, _) = raw(
        &mut builder,
        "model_paint",
        Json::obj([
            ("recipe", Json::from("recipes/draw_dots.json")),
            ("strokes", Json::arr([stroke3])),
            ("dry_run", Json::Bool(true)),
        ]),
    )?;
    t.check(
        dry_err.is_none() && recipe_version(&mut builder, DOTS_FILE)? == Some(1),
        format!("a real dry run writes nothing ({dry_err:?})"),
    );

    // ---- 512 strokes a recipe: reachable with full-precision numbers ----
    let fine: Vec<Json> = (0..64)
        .map(|k| {
            Json::obj([
                (
                    "at",
                    pt3_json([1.2345678901234567 + k as f64 * 1e-3, 2.345_678_901_234_568, 3.456_789_012_345_679]),
                ),
                ("radius", Json::Num(0.123456789)),
                ("color", Json::from("#c8a060")),
                ("amount", Json::Num(0.87654321)),
            ])
        })
        .collect();
    let mut errs = Vec::new();
    for _ in 0..8 {
        let (e, _) = raw(
            &mut builder,
            "model_paint",
            Json::obj([
                ("recipe", Json::from("recipes/draw_dots.json")),
                ("strokes", Json::arr(fine.clone())),
            ]),
        )?;
        if let Some(e) = e {
            errs.push(short_str(&e, 60));
        }
    }
    let (over, _) = raw(
        &mut builder,
        "model_paint",
        Json::obj([
            ("recipe", Json::from("recipes/draw_dots.json")),
            ("strokes", Json::arr([fine[0].clone()])),
        ]),
    )?;
    let (kept, _) = edits_of(&mut builder, DOTS_FILE, "edits[0]")?;
    let kept_at = json_pt3(kept.get("at"));
    t.check(
        errs.is_empty()
            && over.as_deref().is_some_and(|e| e.contains("too_many"))
            && kept_at == Some([1.2346, 2.3457, 3.4568]),
        format!(
            "512 full-precision strokes fit in 8 calls (kept to a tenth of a millimetre), and the 513th is refused too_many ({:?}; {}; {kept_at:?})",
            &errs[..errs.len().min(2)],
            short_str(over.as_deref().unwrap_or("it ran"), 80)
        ),
    );

    let mut ed = Editor::new(&mut owner, hwnd, out.to_path_buf());
    ed.input(vec![
        Json::obj([("key", Json::from("F7"))]),
        Json::obj([("wait", Json::Num(6.0))]),
    ])?;
    t.check(
        ed.state(false)?.get("open").and_then(Json::as_bool) == Some(true),
        "F7 opens the editor",
    );

    // ---- sculpt: one drag, one terrain_edit ----
    if !t.check(
        select_path(&mut ed, "/field")?,
        "the terrain is selected from the outliner",
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    ed.input(vec![
        Json::obj([("key", Json::from("F"))]),
        Json::obj([("wait", Json::Num(20.0))]),
    ])?;
    t.check(
        press_ui(&mut ed, "tb_draw")?.is_none(),
        "the toolbar's Draw opens the draw bar",
    );
    t.check(
        press_ui(&mut ed, "br_sculpt")?.is_none(),
        "Sculpt puts a brush in hand",
    );
    for _ in 0..7 {
        let _ = press_ui(&mut ed, "br_r_up")?;
    }
    let st = ed.settled(Duration::from_secs(10))?;
    let brush = st.get("brush").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&brush, "kind") == Some("raise")
            && json_f64(brush.get("radius")).unwrap_or(0.0) > 6.0,
        format!("editor_state names the brush ({brush})"),
    );
    let vp = json_rect(ed.state(false)?.get("viewport")).unwrap_or([0.0; 4]);
    let (cx, cy) = (vp[0] + vp[2] / 2.0, vp[1] + vp[3] / 2.0);
    let (a0, a1) = ([cx - 150.0, cy + 20.0], [cx + 150.0, cy + 20.0]);
    let (before_val, v0) = edits_of(&mut builder, FIELD_FILE, "parts[0].generate.edits")?;
    let before = before_val.as_array().map(<[Json]>::to_vec).unwrap_or_default();
    ed.shot(t, "field_before")?;
    ed.input(vec![
        Json::obj([("move", pt2_json(a1))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    ed.shot(t, "brush_hover")?;
    ed.input(vec![
        Json::obj([
            ("drag", pt2_json(a0)),
            ("to", pt2_json(a1)),
            ("frames", Json::Num(24.0)),
        ]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = stroke_done(&mut ed, "Sculpted the terrain", Duration::from_secs(60))?;
    let (after_val, v1) = edits_of(&mut builder, FIELD_FILE, "parts[0].generate.edits")?;
    let after = after_val.as_array().map(<[Json]>::to_vec).unwrap_or_default();
    let added = after.len() as isize - before.len() as isize;
    let all_raise = after[before.len()..]
        .iter()
        .all(|s| text(s, "op") == Some("raise"));
    t.check(
        (2..=64).contains(&added) && all_raise,
        format!(
            "the drag appended raise strokes to the recipe ({added}; status: {:?})",
            text(&st, "status.text")
        ),
    );
    let hist = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(4.0))]),
    )?;
    let top = at(&hist, "entries.0").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&top, "by") == Some("window:owner") && text(&top, "via") == Some("owner-proxy"),
        format!(
            "it is one journal entry by window:owner, via the agent that drove it ({:?}: {:?} via {:?})",
            top.get("id"),
            text(&top, "by"),
            text(&top, "via")
        ),
    );
    report_pairs.push((
        "sculpt",
        Json::obj([
            ("added", Json::Num(added as f64)),
            ("journal", top.get("id").cloned().unwrap_or(Json::Null)),
            (
                "version",
                Json::arr([
                    v0.map(|n| Json::Num(n as f64)).unwrap_or(Json::Null),
                    v1.map(|n| Json::Num(n as f64)).unwrap_or(Json::Null),
                ]),
            ),
        ]),
    ));
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(4.0))]),
    ])?;
    let back = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        let e = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?;
        Ok((e.len() == before.len()).then_some(e.len()))
    })?;
    let cur_len = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?.len();
    t.check(
        back.is_some() || (before.is_empty() && cur_len == 0),
        format!(
            "Ctrl+Z takes the stroke back ({cur_len} strokes, {} before)",
            before.len()
        ),
    );

    // ---- a ridge worth seeing: three strokes over the same line ----
    for _ in 0..5 {
        let _ = press_ui(&mut ed, "br_a_up")?;
    }
    let mut landed = Vec::new();
    let mut rebuilt = false;
    for _ in 0..3 {
        let n = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?.len();
        ed.input(vec![
            Json::obj([
                ("drag", pt2_json(a0)),
                ("to", pt2_json(a1)),
                ("frames", Json::Num(24.0)),
            ]),
            Json::obj([("wait", Json::Num(2.0))]),
        ])?;
        let st = stroke_done(&mut ed, "Sculpted the terrain", Duration::from_secs(60))?;
        let n_after = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?.len();
        landed.push((
            n_after as isize - n as isize,
            short_str(text(&st, "status.text").unwrap_or(""), 60),
        ));
        rebuilt = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
            Ok(model_ready(&mut builder, "/field")?.then_some(true))
        })? == Some(true);
    }
    t.check(
        landed.iter().all(|(n, _)| *n > 0),
        format!("three strokes over the same line each land ({landed:?})"),
    );
    let rhist = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(2.0))]),
    )?;
    report_pairs.push((
        "ridge",
        Json::obj([
            (
                "strokes",
                Json::arr(landed.iter().map(|(n, _)| Json::Num(*n as f64))),
            ),
            (
                "journal",
                at(&rhist, "entries.0.id").cloned().unwrap_or(Json::Null),
            ),
        ]),
    ));
    t.check(
        rebuilt,
        "the terrain says when it is rebuilt (model_state: ready)",
    );
    std::thread::sleep(Duration::from_millis(1500));
    ed.shot(t, "field_sculpted")?;

    // ---- splat: the next ground layer ----
    let e1 = press_ui(&mut ed, "br_splat")?;
    let e2 = press_ui(&mut ed, "br_splat_on")?;
    t.check(
        e1.is_none() && e2.is_none(),
        "Splat, pressed again, takes the next layer",
    );
    let st = ed.settled(Duration::from_secs(10))?;
    let brush = st.get("brush").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&brush, "kind") == Some("splat") && brush.get("layer").and_then(Json::as_u64) == Some(1),
        format!("the splat brush holds layer 1 ({brush})"),
    );
    let n0 = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?.len();
    ed.input(vec![
        Json::obj([
            ("drag", pt2_json(a0)),
            ("to", pt2_json(a1)),
            ("frames", Json::Num(24.0)),
        ]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = stroke_done(&mut ed, "Painted the terrain", Duration::from_secs(60))?;
    let now = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?;
    let all_paint_1 = now[n0.min(now.len())..]
        .iter()
        .all(|s| text(s, "op") == Some("paint") && s.get("layer").and_then(Json::as_u64) == Some(1));
    t.check(
        now.len() > n0 && all_paint_1,
        format!(
            "the drag appended paint strokes on layer 1 ({}; status: {:?})",
            now.len() as isize - n0 as isize,
            text(&st, "status.text")
        ),
    );
    std::thread::sleep(Duration::from_millis(1500));
    ed.shot(t, "field_splat")?;

    // ---- the human's own mouse: a stroke with no via ----
    park_cursor(hwnd);
    let n1 = now.len();
    os_drag(hwnd, [cx - 120.0, cy - 60.0], [cx + 120.0, cy - 60.0], 14);
    let now = wait_for(Duration::from_secs(30), Duration::from_millis(100), || {
        let e = edits_list(&mut builder, FIELD_FILE, "parts[0].generate.edits")?;
        Ok((e.len() > n1).then_some(e))
    })?
    .unwrap_or_else(|| now.clone());
    let h = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(2.0))]),
    )?;
    let top = at(&h, "entries.0").cloned().unwrap_or_else(empty_obj);
    let has_via = top
        .get("via")
        .is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
    let st_now = ed.state(false)?;
    t.check(
        now.len() > n1 && text(&top, "by") == Some("window:owner") && !has_via,
        format!(
            "the human's own drag is a stroke by window:owner with no via ({} strokes; via {:?}; status: {:?}; brush {:?})",
            now.len() as isize - n1 as isize,
            top.get("via"),
            text(&st_now, "status.text"),
            st_now.get("brush")
        ),
    );

    // ---- nothing to draw on, and nothing selected by the brush ----
    ed.input(vec![
        Json::obj([("click", pt2_json([vp[0] + 30.0, vp[1] + 12.0]))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    let st = ed.settled(Duration::from_secs(10))?;
    let sel: Vec<&str> = st
        .get("selection")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| text(x, "path")).collect())
        .unwrap_or_default();
    t.check(
        sel == ["/field"]
            && text(&st, "status.text")
                .unwrap_or("")
                .contains("Nothing to draw on"),
        format!(
            "a press on what the brush can't draw on says so and selects nothing ({sel:?}; {:?})",
            text(&st, "status.text")
        ),
    );

    // ---- paint: the crate's colours ----
    ed.input(vec![
        Json::obj([("key", Json::from("Escape"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    t.check(
        ed.settled(Duration::from_secs(10))?
            .get("brush")
            .is_none_or(Json::is_null),
        "Escape puts the brush down",
    );
    if !t.check(
        select_path(&mut ed, "/crate")?,
        "the crate is selected from the outliner",
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    ed.input(vec![
        Json::obj([("key", Json::from("F"))]),
        Json::obj([("wait", Json::Num(20.0))]),
    ])?;
    t.check(
        press_ui(&mut ed, "br_paint")?.is_none(),
        "Paint puts the paint brush in hand",
    );
    for _ in 0..10 {
        let _ = press_ui(&mut ed, "br_r_down")?;
    }
    let brush = ed
        .settled(Duration::from_secs(10))?
        .get("brush")
        .cloned()
        .unwrap_or_else(empty_obj);
    let brush_color = text(&brush, "color").unwrap_or("").to_owned();
    let brush_radius = json_f64(brush.get("radius")).unwrap_or(0.0);
    t.check(
        text(&brush, "kind") == Some("paint") && brush_color.starts_with('#'),
        format!("the paint brush has a colour ({brush})"),
    );
    let vp = json_rect(ed.state(false)?.get("viewport")).unwrap_or([0.0; 4]);
    let (cx, cy) = (vp[0] + vp[2] / 2.0, vp[1] + vp[3] / 2.0);
    let p0 = edits_list(&mut builder, CRATE_FILE, "edits")?;
    ed.input(vec![
        Json::obj([
            ("drag", pt2_json([cx - 40.0, cy])),
            ("to", pt2_json([cx + 40.0, cy])),
            ("frames", Json::Num(16.0)),
        ]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    let st = ed.settled(Duration::from_secs(10))?;
    let p_now = edits_list(&mut builder, CRATE_FILE, "edits")?;
    t.check(
        text(&st, "status.text")
            .unwrap_or("")
            .contains("Nothing to paint there")
            && p_now.len() == p0.len(),
        format!(
            "a paint stroke that reaches no vertex is not sent, and says why ({:?})",
            text(&st, "status.text")
        ),
    );
    ed.shot(t, "crate_no_vertex")?;

    // ---- barrel: vertices every 0.75 m, so the same brush paints it ----
    if !t.check(
        select_path(&mut ed, "/barrel")?,
        "the barrel is selected from the outliner",
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    ed.input(vec![
        Json::obj([("key", Json::from("F"))]),
        Json::obj([("wait", Json::Num(20.0))]),
    ])?;
    let vp = json_rect(ed.state(false)?.get("viewport")).unwrap_or([0.0; 4]);
    let (cx, cy) = (vp[0] + vp[2] / 2.0, vp[1] + vp[3] / 2.0);
    let sky = [vp[0] + 30.0, vp[1] + 12.0];
    ed.input(vec![
        Json::obj([("move", pt2_json(sky))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    ed.shot(t, "barrel_before")?;
    let probe_pt = [cx - 20.0, cy];
    let c0 = ed
        .last_shot
        .as_ref()
        .map(|s| patch_colour(s, probe_pt, 4))
        .unwrap_or([0; 3]);
    let p0 = edits_list(&mut builder, BARREL_FILE, "edits")?;
    ed.input(vec![
        Json::obj([
            ("drag", pt2_json([cx - 40.0, cy])),
            ("to", pt2_json([cx + 40.0, cy])),
            ("frames", Json::Num(16.0)),
        ]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = stroke_done(&mut ed, "Painted the model", Duration::from_secs(60))?;
    let p1 = edits_list(&mut builder, BARREL_FILE, "edits")?;
    let paint_added = p1.len() as isize - p0.len() as isize;
    let all_color = p1[p0.len().min(p1.len())..]
        .iter()
        .all(|s| text(s, "color") == Some(brush_color.as_str()));
    t.check(
        paint_added >= 2 && all_color,
        format!(
            "the drag appended paint strokes in the brush's colour to the recipe's edits ({paint_added}; status: {:?})",
            text(&st, "status.text")
        ),
    );
    let h = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(2.0))]),
    )?;
    let top = at(&h, "entries.0").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&top, "by") == Some("window:owner") && text(&top, "via") == Some("owner-proxy"),
        format!(
            "one journal entry by window:owner via the agent ({:?} via {:?})",
            text(&top, "by"),
            text(&top, "via")
        ),
    );
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        Ok(model_ready(&mut builder, "/barrel")?.then_some(true))
    })?;
    ed.input(vec![
        Json::obj([("move", pt2_json(sky))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    std::thread::sleep(Duration::from_millis(1500));
    ed.shot(t, "barrel_painted")?;
    let c1 = ed
        .last_shot
        .as_ref()
        .map(|s| patch_colour(s, probe_pt, 4))
        .unwrap_or([0; 3]);
    let moved: i32 = (0..3).map(|k| (c0[k] - c1[k]).abs()).sum();
    report_pairs.push((
        "paint",
        Json::obj([
            ("added", Json::Num(paint_added as f64)),
            ("color", Json::from(brush_color.as_str())),
            ("journal", top.get("id").cloned().unwrap_or(Json::Null)),
            (
                "pixel",
                Json::obj([
                    (
                        "before",
                        Json::arr(c0.into_iter().map(|v| Json::Num(v as f64))),
                    ),
                    (
                        "after",
                        Json::arr(c1.into_iter().map(|v| Json::Num(v as f64))),
                    ),
                ]),
            ),
        ]),
    ));
    t.check(
        moved >= 30 && (c1[0] - c1[2]) > (c0[0] - c0[2]) + 10,
        format!(
            "the paint shows: the barrel's side under the stroke went from {c0:?} to {c1:?} (warmer, toward {brush_color})"
        ),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(4.0))]),
    ])?;
    let back = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        let e = edits_list(&mut builder, BARREL_FILE, "edits")?;
        Ok((e.len() == p0.len()).then_some(true))
    })?;
    let b_len = edits_list(&mut builder, BARREL_FILE, "edits")?.len();
    t.check(
        back == Some(true),
        format!("Ctrl+Z takes the paint back ({b_len} strokes, {} before)", p0.len()),
    );

    // ---- scaled entity (3x): brush radius in world metres -> 1/3 in entity units ----
    if !t.check(
        select_path(&mut ed, "/keg")?,
        "the keg (a barrel three times the size) is selected from the outliner",
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    ed.input(vec![
        Json::obj([("key", Json::from("F"))]),
        Json::obj([("wait", Json::Num(20.0))]),
    ])?;
    let vp = json_rect(ed.state(false)?.get("viewport")).unwrap_or([0.0; 4]);
    let (cx, cy) = (vp[0] + vp[2] / 2.0, vp[1] + vp[3] / 2.0);
    let k0 = edits_list(&mut builder, KEG_FILE, "edits")?;
    ed.input(vec![
        Json::obj([
            ("drag", pt2_json([cx - 40.0, cy])),
            ("to", pt2_json([cx + 40.0, cy])),
            ("frames", Json::Num(16.0)),
        ]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = stroke_done(&mut ed, "Painted the model", Duration::from_secs(60))?;
    let k1 = edits_list(&mut builder, KEG_FILE, "edits")?;
    let mut radii: Vec<f64> = k1[k0.len().min(k1.len())..]
        .iter()
        .filter_map(|s| json_f64(s.get("radius")))
        .collect();
    radii.sort_by(|a, b| a.total_cmp(b));
    radii.dedup();
    let want = brush_radius / 3.0;
    t.check(
        k1.len() > k0.len() && !radii.is_empty() && radii.iter().all(|r| (r - want).abs() < 2e-3),
        format!(
            "on an entity scaled 3x the strokes are a third of the brush's radius in its own units ({radii:?}, brush {brush_radius}; status: {:?})",
            text(&st, "status.text")
        ),
    );
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        Ok(model_ready(&mut builder, "/keg")?.then_some(true))
    })?;
    let (err, r) = raw(
        ed.owner,
        "ui_act",
        Json::obj([
            ("surface", Json::from("editor")),
            (
                "steps",
                Json::arr([
                    Json::obj([("click", pt2_json([cx, cy - 30.0]))]),
                    Json::obj([("wait", Json::Num(2.0))]),
                ]),
            ),
        ]),
    )?;
    let edit = r.get("edit").cloned().unwrap_or_else(empty_obj);
    let queued_paint = edit
        .get("queued")
        .and_then(Json::as_array)
        .is_some_and(|a| a.len() == 1 && a[0].as_str() == Some("model_paint"));
    t.check(
        err.is_none()
            && queued_paint
            && edit.get("done").and_then(Json::as_bool) == Some(true)
            && edit.get("journal").and_then(Json::as_i64).is_some(),
        format!(
            "ui_act's click with the paint brush answers with the stroke's tool and outcome ({})",
            err.unwrap_or_else(|| edit.to_string())
        ),
    );

    // ---- the path tool: an agent's model_path ----
    let (err, r) = raw(
        &mut builder,
        "model_path",
        Json::obj([
            ("recipe", Json::from("recipes/draw_fence.json")),
            ("part", Json::from("wire")),
            (
                "points",
                Json::arr([pt2_json([-5.0, 2.0]), pt2_json([0.0, 3.5]), pt2_json([5.0, 2.0])]),
            ),
            ("smooth", Json::Num(3.0)),
        ]),
    )?;
    let (wire, _) = edits_of(&mut builder, FENCE_FILE, "parts[2].shape")?;
    let expected_wire = Json::arr([
        pt3_json([-5.0, 0.6, 2.0]),
        pt3_json([0.0, 0.6, 3.5]),
        pt3_json([5.0, 0.6, 2.0]),
    ]);
    t.check(
        err.is_none()
            && text(&r, "part") == Some("wire")
            && wire.get("path") == Some(&expected_wire)
            && wire.get("smooth").and_then(Json::as_u64) == Some(3),
        format!(
            "an agent's model_path redraws the wire and keeps its height ({}; {:?})",
            err.unwrap_or_else(|| r.to_string()),
            wire.get("path")
        ),
    );
    let (err, _) = raw(
        &mut builder,
        "model_path",
        Json::obj([
            ("recipe", Json::from("recipes/draw_fence.json")),
            ("sweep", Json::Num(5.0)),
            ("points", Json::arr([pt2_json([0.0, 0.0]), pt2_json([1.0, 0.0])])),
        ]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("rail, wire")),
        format!(
            "a sweep the recipe doesn't have is refused, naming the ones it has ({})",
            short_str(err.as_deref().unwrap_or(""), 140)
        ),
    );
    let (err, _) = raw(
        &mut builder,
        "model_path",
        Json::obj([
            ("recipe", Json::from("recipes/draw_fence.json")),
            ("part", Json::from("slab")),
            ("points", Json::arr([pt2_json([0.0, 0.0]), pt2_json([1.0, 0.0])])),
        ]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("not a sweep")),
        format!(
            "a part that isn't a sweep is refused ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let (err, _) = raw(
        &mut builder,
        "model_path",
        Json::obj([
            ("recipe", Json::from("recipes/draw_crate.json")),
            ("points", Json::arr([pt2_json([0.0, 0.0]), pt2_json([1.0, 0.0])])),
        ]),
    )?;
    t.check(
        err.as_deref().is_some_and(|e| e.contains("no sweep part")),
        format!(
            "a recipe with no sweep is refused ({})",
            short_str(err.as_deref().unwrap_or(""), 120)
        ),
    );
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        Ok(model_ready(&mut builder, "/fence")?.then_some(true))
    })?;

    // ---- the path tool: the editor's drag ----
    if !t.check(
        select_path(&mut ed, "/fence")?,
        "the fence is selected from the outliner",
    ) {
        return Ok((ed.shots, Json::obj(report_pairs)));
    }
    ed.input(vec![
        Json::obj([("key", Json::from("F"))]),
        Json::obj([("wait", Json::Num(20.0))]),
    ])?;
    t.check(
        press_ui(&mut ed, "br_path")?.is_none(),
        "Path puts the path tool in hand",
    );
    let st = ed.settled(Duration::from_secs(10))?;
    let brush = st.get("brush").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&brush, "kind") == Some("path")
            && brush.get("sweep").and_then(Json::as_u64) == Some(0)
            && text(&st, "status.text")
                .unwrap_or("")
                .contains("'rail' (sweep 1 of 2)"),
        format!(
            "the path tool names the sweep it will redraw ({brush}; {:?})",
            text(&st, "status.text")
        ),
    );
    let _ = press_ui(&mut ed, "br_path_on")?;
    let second = ed.settled(Duration::from_secs(10))?;
    let _ = press_ui(&mut ed, "br_path_on")?;
    let third = ed.settled(Duration::from_secs(10))?;
    t.check(
        at(&second, "brush.sweep").and_then(Json::as_u64) == Some(1)
            && text(&second, "status.text").unwrap_or("").contains("'wire'")
            && at(&third, "brush.sweep").and_then(Json::as_u64) == Some(0),
        format!(
            "pressed again it steps through the model's sweeps only ({:?}, then {:?})",
            at(&second, "brush.sweep"),
            at(&third, "brush.sweep")
        ),
    );
    for _ in 0..4 {
        let _ = press_ui(&mut ed, "br_r_up")?;
    }
    let brush = ed
        .settled(Duration::from_secs(10))?
        .get("brush")
        .cloned()
        .unwrap_or_else(empty_obj);
    let brush_amount = json_f64(brush.get("amount")).unwrap_or(0.0);
    let brush_r = json_f64(brush.get("radius")).unwrap_or(0.0);
    let vp = json_rect(ed.state(false)?.get("viewport")).unwrap_or([0.0; 4]);
    let (cx, cy) = (vp[0] + vp[2] / 2.0, vp[1] + vp[3] / 2.0);
    ed.shot(t, "fence_before")?;
    let original = fence_rail_original_path();
    let original_scales = fence_rail_original_scales();
    ed.input(vec![
        Json::obj([("click", pt2_json([cx, cy + 30.0]))]),
        Json::obj([("wait", Json::Num(3.0))]),
    ])?;
    let st = ed.settled(Duration::from_secs(10))?;
    let (rail_now, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    t.check(
        text(&st, "status.text")
            .unwrap_or("")
            .contains("A path needs a drag")
            && rail_now.get("path") == Some(&original),
        format!(
            "a click sends nothing and says a path needs a drag ({:?})",
            text(&st, "status.text")
        ),
    );

    let arc = arc_points(cx, cy);
    let mut steps = vec![Json::obj([("press", pt2_json(arc[0]))])];
    for p in &arc[1..] {
        steps.push(Json::obj([("move", pt2_json(*p))]));
    }
    steps.push(Json::obj([("wait", Json::Num(1.0))]));
    ed.input(steps)?;
    ed.shot(t, "fence_sketching")?;
    ed.input(vec![
        Json::obj([("release", pt2_json(arc[arc.len() - 1]))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = stroke_done(&mut ed, "Sketched the path", Duration::from_secs(60))?;
    let (rail, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    let path_arr = rail
        .get("path")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let all_y_15 = path_arr
        .iter()
        .filter_map(Json::as_array)
        .all(|p| p.get(1).and_then(Json::as_f64) == Some(1.5));
    t.check(
        path_arr.len() >= 4 && all_y_15 && path_bends(&path_arr),
        format!(
            "the drag redrew the rail's path, at its own height ({} points; status: {:?})",
            path_arr.len(),
            text(&st, "status.text")
        ),
    );
    let want_smooth = (brush_amount * 8.0).round() as i64;
    let ones = Json::arr([Json::Num(1.0), Json::Num(1.0)]);
    t.check(
        rail.get("smooth").and_then(Json::as_i64) == Some(want_smooth)
            && rail.get("scales") == Some(&ones),
        format!(
            "smoothing follows the Strength control, and the per-point scales are reset to their ends (smooth {:?}, scales {:?})",
            rail.get("smooth"),
            rail.get("scales")
        ),
    );
    let h = call(
        &mut builder,
        "world_history",
        Json::obj([("limit", Json::Num(2.0))]),
    )?;
    let top = at(&h, "entries.0").cloned().unwrap_or_else(empty_obj);
    t.check(
        text(&top, "by") == Some("window:owner") && text(&top, "via") == Some("owner-proxy"),
        format!(
            "one journal entry by window:owner via the agent ({:?} via {:?})",
            text(&top, "by"),
            text(&top, "via")
        ),
    );
    report_pairs.push((
        "path",
        Json::obj([
            ("points", Json::Num(path_arr.len() as f64)),
            ("smooth", rail.get("smooth").cloned().unwrap_or(Json::Null)),
            ("journal", top.get("id").cloned().unwrap_or(Json::Null)),
        ]),
    ));
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        Ok(model_ready(&mut builder, "/fence")?.then_some(true))
    })?;
    std::thread::sleep(Duration::from_millis(1500));
    ed.shot(t, "fence_sketched")?;
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(4.0))]),
    ])?;
    let back = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        let (r, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
        Ok((r.get("path") == Some(&original)).then_some(true))
    })?;
    let (r_back, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    t.check(
        back == Some(true) && r_back.get("scales") == Some(&original_scales),
        format!(
            "Ctrl+Z takes the sketch back, scales and all ({:?}, {:?})",
            r_back.get("path"),
            r_back.get("scales")
        ),
    );

    // ---- a path ends where the pointer was let go, not at its last sample ----
    let mut ends: Vec<Option<[f64; 3]>> = Vec::new();
    for extra in [0.0, 12.0] {
        let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
            Ok(model_ready(&mut builder, "/fence")?.then_some(true))
        })?;
        let mid = [cx + extra, cy - 50.0];
        let mut steps = vec![
            Json::obj([("press", pt2_json(arc[0]))]),
            Json::obj([("move", pt2_json([cx, cy - 50.0]))]),
        ];
        if extra > 0.0 {
            steps.push(Json::obj([("move", pt2_json(mid))]));
        }
        steps.push(Json::obj([("release", pt2_json(mid))]));
        steps.push(Json::obj([("wait", Json::Num(2.0))]));
        ed.input(steps)?;
        stroke_done(&mut ed, "Sketched the path", Duration::from_secs(60))?;
        let got = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
            let (r, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
            let p = r.get("path");
            if p.is_some() && p != Some(&original) {
                Ok(p.and_then(Json::as_array).map(<[Json]>::to_vec))
            } else {
                Ok(None)
            }
        })?
        .unwrap_or_default();
        ends.push(got.last().and_then(|v| json_pt3(Some(v))));
        ed.input(vec![
            Json::obj([("key", Json::from("Ctrl+Z"))]),
            Json::obj([("wait", Json::Num(4.0))]),
        ])?;
        let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
            let (r, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
            Ok((r.get("path") == Some(&original)).then_some(true))
        })?;
    }
    let moved = match (ends.first().copied().flatten(), ends.get(1).copied().flatten()) {
        (Some(e0), Some(e1)) => {
            let dx = e0[0] - e1[0];
            let dz = e0[2] - e1[2];
            Some((dx * dx + dz * dz).sqrt())
        }
        _ => None,
    };
    t.check(
        moved.is_some_and(|d| d > 0.02 && d < brush_r * 2.0),
        format!(
            "a path ends where the pointer was let go: 12 pixels on, its end is {moved:?} m further ({ends:?})"
        ),
    );

    // ---- window focus: agent stroke holds through focus loss, human stroke is let go ----
    let mid = [cx, cy - 50.0];
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        Ok(model_ready(&mut builder, "/fence")?.then_some(true))
    })?;
    ed.input(vec![
        Json::obj([("press", pt2_json(arc[0]))]),
        Json::obj([("move", pt2_json(mid))]),
        Json::obj([("wait", Json::Num(1.0))]),
    ])?;
    let _ = probe::focus(hwnd, false); // WM_KILLFOCUS
    std::thread::sleep(Duration::from_millis(500));
    let _ = probe::focus(hwnd, true); // WM_SETFOCUS
    ed.input(vec![
        Json::obj([("release", pt2_json(mid))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let st = stroke_done(&mut ed, "Sketched the path", Duration::from_secs(60))?;
    let got = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        let (r, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
        let p = r.get("path");
        Ok((p.is_some() && p != Some(&original)).then_some(true))
    })?;
    t.check(
        got == Some(true)
            && text(&st, "status.text")
                .unwrap_or("")
                .contains("Sketched the path"),
        format!(
            "an agent's stroke holds through the window's focus loss and lands ({:?})",
            text(&st, "status.text")
        ),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Ctrl+Z"))]),
        Json::obj([("wait", Json::Num(4.0))]),
    ])?;
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        let (r, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
        Ok((r.get("path") == Some(&original)).then_some(true))
    })?;
    let _ = wait_for(Duration::from_secs(20), Duration::from_millis(100), || {
        Ok(model_ready(&mut builder, "/fence")?.then_some(true))
    })?;

    // Human's own drag, then focus loss.
    park_cursor(hwnd);
    let _ = probe::pointer_move(hwnd, arc[0][0] as i32, arc[0][1] as i32, false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = probe::pointer_button(hwnd, arc[0][0] as i32, arc[0][1] as i32, true);
    for k in 1..=8 {
        std::thread::sleep(Duration::from_millis(30));
        let u = k as f64 / 8.0;
        let x = arc[0][0] + (mid[0] - arc[0][0]) * u;
        let y = arc[0][1] + (mid[1] - arc[0][1]) * u;
        let _ = probe::pointer_move(hwnd, x as i32, y as i32, true);
    }
    std::thread::sleep(Duration::from_millis(200));
    let _ = probe::focus(hwnd, false);
    std::thread::sleep(Duration::from_millis(500));
    let st = ed.settled(Duration::from_secs(10))?;
    let _ = probe::focus(hwnd, true);
    let _ = probe::pointer_button(hwnd, mid[0] as i32, mid[1] as i32, false);
    std::thread::sleep(Duration::from_millis(500));
    let (r_focus, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    t.check(
        text(&st, "status.text")
            .unwrap_or("")
            .contains("Stroke let go (the window lost focus)")
            && r_focus.get("path") == Some(&original),
        format!(
            "the human's own stroke is let go, unsent, when the window loses focus, and the status says why ({:?})",
            text(&st, "status.text")
        ),
    );

    // An agent that pressed and went quiet: the human's own press takes the viewport back.
    ed.input(vec![
        Json::obj([("press", pt2_json(arc[0]))]),
        Json::obj([("move", pt2_json(mid))]),
        Json::obj([("wait", Json::Num(1.0))]),
    ])?;
    std::thread::sleep(Duration::from_millis(5600));
    os_click(hwnd, mid[0], mid[1]);
    std::thread::sleep(Duration::from_millis(400));
    let st = ed.settled(Duration::from_secs(10))?;
    let (r_quiet, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    t.check(
        text(&st, "status.text").unwrap_or("").contains("went quiet")
            && r_quiet.get("path") == Some(&original),
        format!(
            "an agent's hold that went quiet ends when the human presses: its stroke is let go, unsent ({:?})",
            text(&st, "status.text")
        ),
    );
    ed.input(vec![
        Json::obj([("release", pt2_json(mid))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;
    let (r_late, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    t.check(
        r_late.get("path") == Some(&original),
        "... and its late release sends nothing",
    );

    // The human's own hand holds the viewport: an agent's press is refused with retry: true.
    park_cursor(hwnd);
    let _ = probe::pointer_move(hwnd, arc[0][0] as i32, arc[0][1] as i32, false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = probe::pointer_button(hwnd, arc[0][0] as i32, arc[0][1] as i32, true);
    std::thread::sleep(Duration::from_millis(300));
    let (err, r) = raw(
        ed.owner,
        "editor_input",
        Json::obj([(
            "steps",
            Json::arr([
                Json::obj([("press", pt2_json(mid))]),
                Json::obj([("move", pt2_json(arc[arc.len() - 1]))]),
                Json::obj([("release", pt2_json(arc[arc.len() - 1]))]),
                Json::obj([("wait", Json::Num(2.0))]),
            ]),
        )]),
    )?;
    let refused = r.get("presses_refused").cloned().unwrap_or_else(empty_obj);
    let _ = probe::pointer_button(hwnd, arc[0][0] as i32, arc[0][1] as i32, false);
    std::thread::sleep(Duration::from_millis(500));
    let (r_hold, _) = edits_of(&mut builder, FENCE_FILE, "parts[1].shape")?;
    t.check(
        err.is_none()
            && refused.get("count").and_then(Json::as_u64).unwrap_or(0) >= 1
            && refused.get("retry").and_then(Json::as_bool) == Some(true)
            && r_hold.get("path") == Some(&original),
        format!(
            "an agent's press while the human holds the viewport is not taken, and its call says so ({})",
            err.unwrap_or_else(|| refused.to_string())
        ),
    );
    ed.input(vec![
        Json::obj([("key", Json::from("Escape"))]),
        Json::obj([("wait", Json::Num(2.0))]),
    ])?;

    // ---- ui_act on the editor answers with how its edit went ----
    let (err, r) = raw(
        ed.owner,
        "ui_act",
        Json::obj([
            ("surface", Json::from("editor")),
            (
                "steps",
                Json::arr([
                    Json::obj([("click", Json::from("tb_delete"))]),
                    Json::obj([("wait", Json::Num(2.0))]),
                ]),
            ),
        ]),
    )?;
    let edit = r.get("edit").cloned().unwrap_or_else(empty_obj);
    let fence_exists = |b: &mut Mcp| -> Result<bool, String> {
        let (_, q) = raw(
            b,
            "world_query",
            Json::obj([
                ("path_prefix", Json::from("/fence")),
                ("fields", Json::arr([Json::from("path")])),
                ("limit", Json::Num(4.0)),
            ]),
        )?;
        Ok(q.get("items")
            .and_then(Json::as_array)
            .is_some_and(|a| a.iter().any(|e| text(e, "path") == Some("/fence"))))
    };
    let gone = !fence_exists(&mut builder)?;
    let queued_batch = edit
        .get("queued")
        .and_then(Json::as_array)
        .is_some_and(|a| a.iter().any(|x| x.as_str() == Some("world_batch")));
    t.check(
        err.is_none()
            && edit.get("done").and_then(Json::as_bool) == Some(true)
            && edit.get("journal").and_then(Json::as_i64).is_some()
            && queued_batch
            && gone,
        format!(
            "ui_act's press on Delete answers with the edit's outcome: done, its journal entry ({})",
            err.unwrap_or_else(|| edit.to_string())
        ),
    );
    let (err, r) = raw(
        ed.owner,
        "ui_act",
        Json::obj([
            ("surface", Json::from("editor")),
            (
                "steps",
                Json::arr([
                    Json::obj([("click", Json::from("tb_undo"))]),
                    Json::obj([("wait", Json::Num(2.0))]),
                ]),
            ),
        ]),
    )?;
    let edit = r.get("edit").cloned().unwrap_or_else(empty_obj);
    let back = fence_exists(&mut builder)?;
    t.check(
        err.is_none() && edit.get("done").and_then(Json::as_bool) == Some(true) && back,
        format!(
            "... and its press on Undo, with the fence back ({})",
            err.unwrap_or_else(|| edit.to_string())
        ),
    );

    // ---- only the owner drives it ----
    let (err, _) = raw(
        &mut builder,
        "editor_input",
        Json::obj([(
            "steps",
            Json::arr([Json::obj([
                ("drag", pt2_json([cx - 40.0, cy])),
                ("to", pt2_json([cx + 40.0, cy])),
            ])]),
        )]),
    )?;
    t.check(
        err.is_some(),
        format!(
            "a builder can't drive the brush ({})",
            short_str(err.as_deref().unwrap_or("it ran"), 100)
        ),
    );
    let shots = ed.shots;
    owner.close();
    builder.close();
    Ok((shots, Json::obj(report_pairs)))
}

pub fn eddraw_check(cx: &mut Cx) -> Result<String, String> {
    if !cfg!(windows) {
        return Ok(
            "skip: the draw tools check drives the real window (Windows only for now)".to_owned(),
        );
    }
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p specula --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    if out.exists() {
        let _ = remove_tree(&out);
    }
    let assets = out.join("assets");
    let recipes = assets.join("recipes");
    std::fs::create_dir_all(&recipes).map_err(|e| format!("{}: {e}", recipes.display()))?;
    let src_style = root().join("games/sepulcra/assets/style.json");
    std::fs::copy(&src_style, assets.join("style.json"))
        .map_err(|e| format!("copy {}: {e}", src_style.display()))?;
    write_json(&recipes.join("draw_field.json"), &field_recipe())?;
    write_json(&recipes.join("draw_crate.json"), &crate_recipe("draw_crate"))?;
    write_json(&recipes.join("draw_fence.json"), &fence_recipe())?;
    write_json(&recipes.join("draw_barrel.json"), &barrel_recipe("draw_barrel"))?;
    write_json(&recipes.join("draw_keg.json"), &barrel_recipe("draw_keg"))?;
    write_json(&recipes.join("draw_dots.json"), &crate_recipe("draw_dots"))?;

    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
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
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--owner",
            "owner-proxy",
        ],
        &out,
    )?;
    let (shots, report_json) = run_eddraw(&mut t, &eng, &out)?;
    let (_, log) = eng.stop()?;
    t.check(
        log.contains("(0 validation errors)"),
        "validation errors at shutdown: 0",
    );
    let mut report_pairs: Vec<(String, Json)> = match report_json {
        Json::Obj(p) => p,
        _ => Vec::new(),
    };
    report_pairs.push((
        "screens".to_owned(),
        Json::arr(shots.into_iter().map(Json::from)),
    ));
    let report = Json::Obj(report_pairs);
    let _ = std::fs::write(out.join("report.json"), report.to_pretty());
    t.finish(format!("eddraw check finished; report in {}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_are_valid_and_match_python_defs() {
        let field = field_recipe();
        assert_eq!(text(&field, "name"), Some("draw_field"));
        assert_eq!(
            at(&field, "parts.0.generate.splat")
                .and_then(Json::as_array)
                .map(<[Json]>::len),
            Some(2)
        );
        let barrel = barrel_recipe("draw_barrel");
        assert_eq!(
            at(&barrel, "parts.0.shape.profile")
                .and_then(Json::as_array)
                .map(<[Json]>::len),
            Some(11)
        );
        let fence = fence_recipe();
        assert_eq!(
            at(&fence, "parts.1.shape.path"),
            Some(&fence_rail_original_path())
        );
        assert_eq!(
            at(&fence, "parts.1.shape.scales"),
            Some(&fence_rail_original_scales())
        );
        let keg = barrel_recipe("draw_keg");
        assert_eq!(text(&keg, "name"), Some("draw_keg"));
    }

    #[test]
    fn arc_points_form_symmetric_parabola() {
        let pts = arc_points(640.0, 400.0);
        assert_eq!(pts.len(), 17);
        assert!((pts[0][0] - 470.0).abs() < 1e-9);
        assert!((pts[0][1] - 440.0).abs() < 1e-9);
        assert!((pts[8][0] - 640.0).abs() < 1e-9);
        assert!((pts[8][1] - 350.0).abs() < 1e-9);
        assert!((pts[16][0] - 810.0).abs() < 1e-9);
        assert!((pts[16][1] - 440.0).abs() < 1e-9);
    }

    #[test]
    fn path_bends_detects_distinct_z_values() {
        let straight = vec![
            pt3_json([-5.0, 1.5, 0.0]),
            pt3_json([0.0, 1.5, 0.0]),
            pt3_json([5.0, 1.5, 0.0]),
        ];
        assert!(!path_bends(&straight));
        let bent = vec![
            pt3_json([-5.0, 1.5, 0.0]),
            pt3_json([0.0, 1.5, 1.2]),
            pt3_json([5.0, 1.5, 2.4]),
        ];
        assert!(path_bends(&bent));
    }

    #[test]
    fn with_extra_appends_fields() {
        let base = Json::obj([("a", Json::Num(1.0))]);
        let out = with_extra(base, &[("dry_run", Json::from("true"))]);
        assert_eq!(out.get("a").and_then(Json::as_u64), Some(1));
        assert_eq!(text(&out, "dry_run"), Some("true"));
    }
}
