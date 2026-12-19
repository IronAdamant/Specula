//! `physics_check`: builds a physics scene over MCP, steps it deterministically across two
//! engines, asserts outcomes with `physics_check`, queries contacts/raycasts/overlaps, captures
//! collider and contact overlays, checks world/physics hash parity, and runs round-1 regressions
//! (ported from `scripts/physics_check.py`).

use std::path::Path;
use std::time::Instant;

use specula_core::Json;

use super::mcp::{exe_path, first_text, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const ADAPTER: &str = "discrete";
const STEPS: u64 = 600;

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn rock_points() -> Vec<Json> {
    let mut pts = Vec::with_capacity(16);
    for i in 0..16usize {
        let y = 1.0 - 2.0 * (i as f64 + 0.5) / 16.0;
        let r = (1.0 - y * y).sqrt();
        let a = i as f64 * 2.39996;
        pts.push(num_arr(&[
            round4(0.61 * r * a.cos()),
            round4(0.61 * y),
            round4(0.61 * r * a.sin()),
        ]));
    }
    pts
}

fn mound_height(r: f64) -> f64 {
    let h = if r <= 2.6 {
        1.2
    } else {
        (1.2 - 1.2 / 2.2 * (r - 2.6)).max(0.0)
    };
    round4(h)
}

fn mound_heights() -> Vec<Json> {
    let mut heights = Vec::with_capacity(81);
    for z in 0..9isize {
        for x in 0..9isize {
            let dx = (x - 4) as f64;
            let dz = (z - 4) as f64;
            let r = 1.25 * (dx * dx + dz * dz).sqrt();
            heights.push(Json::Num(mound_height(r)));
        }
    }
    heights
}

fn scene_ops() -> Vec<Json> {
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("floor")),
            ("position", num_arr(&[0.0, -0.5, 0.0])),
            ("scale", num_arr(&[40.0, 1.0, 40.0])),
            ("color", Json::from("#3a3f47")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("tower")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("pyramid")),
        ]),
    ];

    for i in 0..10usize {
        let color = if i % 2 == 1 { "#c8964b" } else { "#b07a3a" };
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("parent", Json::from("/tower")),
            ("name", Json::from(format!("b{i}").as_str())),
            ("position", num_arr(&[-6.0, 0.5 + i as f64, -4.0])),
            ("color", Json::from(color)),
            ("collider", Json::obj([("shape", Json::from("box"))])),
            (
                "body",
                Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(5.0))]),
            ),
        ]));
    }

    let rows = 6usize;
    for row in 0..rows {
        for col in 0..(rows - row) {
            let x = col as f64 * 1.02 - (rows - row - 1) as f64 * 0.51;
            ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("cube")),
                ("parent", Json::from("/pyramid")),
                ("name", Json::from(format!("p{row}_{col}").as_str())),
                ("position", num_arr(&[x, 0.5 + row as f64, -9.0])),
                ("color", Json::from("#6f8fb0")),
                ("collider", Json::obj([("shape", Json::from("box"))])),
                (
                    "body",
                    Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(2.0))]),
                ),
            ]));
        }
    }

    ops.extend([
        // Bouncing ball.
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("ball")),
            ("position", num_arr(&[3.0, 6.0, -4.0])),
            ("scale", num_arr(&[0.6, 0.6, 0.6])),
            ("color", Json::from("#d04a4a")),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("sphere")),
                    ("radius", Json::Num(0.5)),
                    ("restitution", Json::Num(0.7)),
                ]),
            ),
            (
                "body",
                Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(1.0))]),
            ),
        ]),
        // Thin wall and fast slug (300 m/s: 10 m per tick at 30 Hz).
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("thin_wall")),
            ("position", num_arr(&[8.0, 1.5, 4.0])),
            ("scale", num_arr(&[0.05, 3.0, 3.0])),
            ("color", Json::from("#9aa0aa")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("slug")),
            ("position", num_arr(&[-8.0, 1.5, 4.0])),
            ("scale", num_arr(&[0.2, 0.2, 0.2])),
            ("color", Json::from("#f0d040")),
            (
                "collider",
                Json::obj([("shape", Json::from("sphere")), ("radius", Json::Num(0.5))]),
            ),
            (
                "body",
                Json::obj([
                    ("kind", Json::from("dynamic")),
                    ("mass", Json::Num(0.05)),
                    ("velocity", num_arr(&[300.0, 0.0, 0.0])),
                    ("gravity_scale", Json::Num(0.0)),
                ]),
            ),
        ]),
        // Trigger zone and falling ball.
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from("zone")),
            ("position", num_arr(&[0.0, 3.0, 4.0])),
            ("scale", num_arr(&[2.0, 1.0, 2.0])),
            ("color", Json::from("#c040c0")),
            ("opacity", Json::Num(0.25)),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("box")),
                    ("is_trigger", Json::Bool(true)),
                    ("layer", Json::from("sensors")),
                ]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("drop")),
            ("position", num_arr(&[0.0, 6.0, 4.0])),
            ("scale", num_arr(&[0.4, 0.4, 0.4])),
            ("color", Json::from("#40c0c0")),
            (
                "collider",
                Json::obj([("shape", Json::from("sphere")), ("radius", Json::Num(0.5))]),
            ),
            (
                "body",
                Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(1.0))]),
            ),
        ]),
        // Stairs and walking character.
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("stairs")),
        ]),
    ]);

    for i in 0..4usize {
        let h = 0.2 * (i as f64 + 1.0);
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("parent", Json::from("/stairs")),
            ("name", Json::from(format!("s{i}").as_str())),
            ("position", num_arr(&[6.0 + 0.5 * i as f64, h / 2.0, -4.0])),
            ("scale", num_arr(&[0.5, h, 2.0])),
            ("color", Json::from("#7a7f88")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]));
    }

    ops.extend([
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("parent", Json::from("/stairs")),
            ("name", Json::from("landing")),
            ("position", num_arr(&[9.5, 0.4, -4.0])),
            ("scale", num_arr(&[2.0, 0.8, 2.0])),
            ("color", Json::from("#7a7f88")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("parent", Json::from("/stairs")),
            ("name", Json::from("end_wall")),
            ("position", num_arr(&[10.75, 1.5, -4.0])),
            ("scale", num_arr(&[0.5, 3.0, 2.0])),
            ("color", Json::from("#5a5f68")),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("hero")),
            ("position", num_arr(&[4.0, 0.92, -4.0])),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("capsule")),
                    ("radius", Json::Num(0.3)),
                    ("height", Json::Num(1.8)),
                    ("layer", Json::from("characters")),
                ]),
            ),
            (
                "body",
                Json::obj([
                    ("kind", Json::from("kinematic")),
                    ("mass", Json::Num(70.0)),
                    ("velocity", num_arr(&[1.5, 0.0, 0.0])),
                    ("character", Json::Bool(true)),
                ]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("lathe")),
            ("parent", Json::from("/hero")),
            ("name", Json::from("look")),
            (
                "profile",
                Json::arr([
                    num_arr(&[0.0, -0.9]),
                    num_arr(&[0.3, -0.85]),
                    num_arr(&[0.3, 0.6]),
                    num_arr(&[0.25, 0.85]),
                    num_arr(&[0.0, 0.9]),
                ]),
            ),
            ("segments", Json::Num(16.0)),
            ("color", Json::from("#e0b070")),
        ]),
        // Heightfield mound and hull rock.
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("mound")),
            ("position", num_arr(&[-10.0, 0.0, 10.0])),
            (
                "collider",
                Json::obj([
                    ("shape", Json::from("heightfield")),
                    ("columns", Json::Num(9.0)),
                    ("rows", Json::Num(9.0)),
                    ("cell", num_arr(&[1.25, 1.25])),
                    ("heights", Json::Arr(mound_heights())),
                ]),
            ),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("lathe")),
            ("parent", Json::from("/mound")),
            ("name", Json::from("look")),
            (
                "profile",
                Json::arr([
                    num_arr(&[0.0, 1.2]),
                    num_arr(&[2.6, 1.2]),
                    num_arr(&[4.8, 0.0]),
                ]),
            ),
            ("segments", Json::Num(48.0)),
            ("color", Json::from("#6b5d4a")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("rock")),
            ("position", num_arr(&[-10.0, 3.0, 10.0])),
            ("scale", num_arr(&[0.5, 0.4, 0.5])),
            ("color", Json::from("#8c8170")),
            (
                "collider",
                Json::obj([("shape", Json::from("hull")), ("points", Json::Arr(rock_points()))]),
            ),
            (
                "body",
                Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(20.0))]),
            ),
        ]),
    ]);
    ops
}

fn physics_checks_spec() -> Json {
    Json::arr([
        Json::obj([("check", Json::from("at_rest")), ("entities", Json::from("/tower"))]),
        Json::obj([("check", Json::from("at_rest")), ("entities", Json::from("/pyramid"))]),
        Json::obj([
            ("check", Json::from("inside")),
            ("entity", Json::from("/tower/b9")),
            ("min", num_arr(&[-6.1, 9.3, -4.1])),
            ("max", num_arr(&[-5.9, 9.6, -3.9])),
        ]),
        Json::obj([
            ("check", Json::from("inside")),
            ("entity", Json::from("/slug")),
            ("min", num_arr(&[-20.0, -1.0, -10.0])),
            ("max", num_arr(&[8.0, 10.0, 10.0])),
        ]),
        Json::obj([
            ("check", Json::from("touching")),
            ("a", Json::from("/tower/b0")),
            ("b", Json::from("/floor")),
        ]),
        Json::obj([("check", Json::from("no_penetration")), ("max_depth", Json::Num(0.03))]),
        Json::obj([("check", Json::from("no_tunnelling"))]),
        Json::obj([("check", Json::from("energy")), ("max_gain_j", Json::Num(5.0))]),
        Json::obj([
            ("check", Json::from("inside")),
            ("entity", Json::from("/hero")),
            ("min", num_arr(&[9.5, 1.6, -4.5])),
            ("max", num_arr(&[10.4, 1.8, -3.5])),
        ]),
        Json::obj([
            ("check", Json::from("inside")),
            ("entity", Json::from("/rock")),
            ("min", num_arr(&[-10.6, 1.3, 9.4])),
            ("max", num_arr(&[-9.4, 1.46, 10.6])),
        ]),
    ])
}

fn save_frame(m: &mut Mcp, out: &Path, name: &str, args: Json) -> Result<Json, String> {
    let result = m.call("sight_frame", args)?;
    let content = result
        .get("content")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("sight_frame {name}: missing content array"))?;
    if let Some(b64) = content
        .iter()
        .find(|c| c.get("type").and_then(Json::as_str) == Some("image"))
        .and_then(|c| c.get("data"))
        .and_then(Json::as_str)
    {
        let png = specula_core::base64::decode(b64)
            .map_err(|e| format!("sight_frame {name} base64: {e}"))?;
        let png_path = out.join(format!("{name}.png"));
        std::fs::write(&png_path, png).map_err(|e| format!("{}: {e}", png_path.display()))?;
    }
    let txt = first_text(&result)
        .ok_or_else(|| format!("sight_frame {name}: missing text content"))?;
    let data = Json::parse(txt).map_err(|e| format!("sight_frame {name} JSON: {e}"))?;
    let json_path = out.join(format!("{name}.json"));
    std::fs::write(&json_path, data.to_pretty())
        .map_err(|e| format!("{}: {e}", json_path.display()))?;
    Ok(data)
}

fn frame_args(eye: [f64; 3], target: [f64; 3], width: u32, height: u32, overlays: &[&str]) -> Json {
    Json::obj([
        ("eye", num_arr(&eye)),
        ("target", num_arr(&target)),
        ("width", Json::Num(width as f64)),
        ("height", Json::Num(height as f64)),
        ("overlays", Json::arr(overlays.iter().map(|&o| Json::from(o)))),
    ])
}

fn has_overlay(frame: &Json, name: &str) -> bool {
    at(frame, "overlays.drawn")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(name)))
}

fn subject_on_screen(frame: &Json, path: &str) -> bool {
    frame
        .get("subjects")
        .and_then(Json::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|s| text(s, "path") == Some(path) && s.get("on_screen").and_then(Json::as_bool) == Some(true))
        })
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

struct RunResult {
    world_hash: String,
    physics_hash: String,
    summary: Json,
}

fn run_scene(m: &mut Mcp, out: &Path, t: &mut Tally<'_>, label: &str) -> Result<RunResult, String> {
    let start_tick = m
        .json("time_control", Json::obj([("action", Json::from("pause"))]))?
        .get("tick")
        .and_then(Json::as_u64)
        .ok_or_else(|| format!("{label}: time_control pause missing tick"))?;
    m.json(
        "world_env",
        Json::obj([("physics", Json::obj([("gravity", num_arr(&[0.0, -9.81, 0.0]))]))]),
    )?;
    let ops = scene_ops();
    let op_count = ops.len();
    let reply = m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    t.check(
        reply.get("ok").and_then(Json::as_bool) != Some(false) && reply.get("error").is_none(),
        format!("{label}: scene built ({op_count} ops)"),
    );

    let began = Instant::now();
    m.json(
        "time_control",
        Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
    )?;
    let first = save_frame(
        m,
        out,
        &format!("{label}_start"),
        frame_args([6.0, 9.0, 18.0], [0.0, 1.0, -3.0], 1280, 720, &["colliders", "grid"]),
    )?;
    t.check(
        has_overlay(&first, "colliders"),
        format!("{label}: colliders overlay drawn at the start"),
    );
    let rock_start = save_frame(
        m,
        out,
        &format!("{label}_rock_start"),
        frame_args([-7.6, 2.8, 14.0], [-10.0, 2.0, 10.0], 960, 540, &["colliders", "contacts"]),
    )?;
    t.check(
        subject_on_screen(&rock_start, "/rock"),
        format!("{label}: the rock is in the air in its start close-up"),
    );

    for _ in 0..(STEPS / 30) {
        m.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(30.0))]),
        )?;
    }
    let elapsed = began.elapsed().as_secs_f64();
    let info = m.json("physics_info", Json::obj([] as [(&str, Json); 0]))?;
    let clock = m.json("time_control", Json::obj([("action", Json::from("info"))]))?;
    let ticks = clock.get("tick").and_then(Json::as_u64).unwrap_or(0).saturating_sub(start_tick);
    t.check(
        ticks == STEPS + 1,
        format!(
            "{label}: stepped {ticks} ticks at {} Hz",
            clock.get("tick_hz").map_or_else(|| "?".to_owned(), Json::to_string)
        ),
    );
    t.cx.say(format!(
        "  {label}: {ticks} ticks in {elapsed:.2} s wall ({} bodies, {} awake), tick p95 {} ms",
        info.get("bodies").map_or_else(|| "?".to_owned(), Json::to_string),
        info.get("awake").map_or_else(|| "?".to_owned(), Json::to_string),
        at(&info, "tick.p95_ms").map_or_else(|| "null".to_owned(), Json::to_string),
    ));

    let checks = m.json("physics_check", Json::obj([("checks", physics_checks_spec())]))?;
    write_json(&out.join(format!("{label}_checks.json")), &checks)?;
    let results = checks
        .get("results")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{label}: physics_check missing results"))?;
    for r in results {
        let detail: Vec<(String, Json)> = r
            .as_object()
            .map(|pairs| {
                pairs
                    .iter()
                    .filter(|(k, _)| !matches!(k.as_str(), "check" | "pass" | "note"))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let detail_s: String = Json::Obj(detail).to_string().chars().take(160).collect();
        t.check(
            r.get("pass").and_then(Json::as_bool) == Some(true),
            format!(
                "{label}: physics_check {} {detail_s}",
                text(r, "check").unwrap_or("?")
            ),
        );
    }

    let events = m.json("physics_events", Json::obj([("limit", Json::Num(256.0))]))?;
    let ev_list = events.get("events").and_then(Json::as_array).unwrap_or(&[]);
    let mut kinds: Vec<(String, u64)> = Vec::new();
    for ev in ev_list {
        let k = text(ev, "kind").unwrap_or("?").to_owned();
        if let Some((_, count)) = kinds.iter_mut().find(|(name, _)| *name == k) {
            *count += 1;
        } else {
            kinds.push((k, 1));
        }
    }
    t.check(
        ev_list
            .iter()
            .any(|e| text(e, "kind") == Some("ccd") && text(e, "a.path") == Some("/slug")),
        format!("{label}: the tunnelling guard stopped the slug"),
    );
    t.check(
        ev_list.iter().any(|e| {
            text(e, "kind") == Some("trigger_enter")
                && text(e, "a.path") == Some("/zone")
                && text(e, "b.path") == Some("/drop")
        }),
        format!("{label}: the drop entered the zone"),
    );
    t.check(
        ev_list
            .iter()
            .any(|e| text(e, "kind") == Some("trigger_exit") && text(e, "a.path") == Some("/zone")),
        format!("{label}: and left it"),
    );

    let ray = m.json(
        "physics_raycast",
        Json::obj([
            ("origin", num_arr(&[-6.0, 20.0, -4.0])),
            ("direction", num_arr(&[0.0, -1.0, 0.0])),
            ("max_hits", Json::Num(3.0)),
        ]),
    )?;
    let hit0 = at(&ray, "hits.0");
    let ray_ok = hit0.is_some_and(|h| {
        text(h, "path") == Some("/tower/b9")
            && h.get("distance")
                .and_then(Json::as_f64)
                .is_some_and(|d| (d - 10.0).abs() < 0.1)
    });
    t.check(
        ray_ok,
        format!(
            "{label}: a ray down the tower hits its top box ~10 m down: {}",
            hit0.map_or_else(|| "[]".to_owned(), Json::to_string)
        ),
    );

    let ov = m.json(
        "physics_overlap",
        Json::obj([
            (
                "shape",
                Json::obj([("shape", Json::from("box")), ("size", num_arr(&[2.0, 2.0, 2.0]))]),
            ),
            ("at", num_arr(&[0.0, 3.0, 4.0])),
        ]),
    )?;
    let ov_ok = ov
        .get("entities")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|e| text(e, "path") == Some("/zone")));
    t.check(ov_ok, format!("{label}: overlap finds the trigger zone"));

    let ex = m.json("physics_explain", Json::obj([("path", Json::from("/slug"))]))?;
    t.check(
        ex.get("simulated").and_then(Json::as_bool) == Some(true)
            && at(&ex, "tunnelling.guarded").and_then(Json::as_bool) == Some(true),
        format!("{label}: physics_explain on the slug"),
    );

    let contacts = m.json("physics_contacts", Json::obj([("entity", Json::from("/tower/b0"))]))?;
    let ctotal = contacts.get("total").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        ctotal >= 2,
        format!("{label}: the tower's bottom box has its contacts ({ctotal})"),
    );

    let end = save_frame(
        m,
        out,
        &format!("{label}_end"),
        frame_args([6.0, 9.0, 18.0], [0.0, 1.0, -3.0], 1280, 720, &["colliders", "contacts"]),
    )?;
    let cpoints = at(&end, "overlays.contacts.points").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        has_overlay(&end, "contacts") && cpoints > 20,
        format!("{label}: contacts overlay drew {cpoints} points"),
    );
    save_frame(
        m,
        out,
        &format!("{label}_stairs"),
        frame_args([7.0, 3.0, 2.0], [8.0, 1.0, -4.0], 960, 540, &["colliders", "contacts"]),
    )?;
    let rock = save_frame(
        m,
        out,
        &format!("{label}_rock"),
        frame_args([-8.6, 2.2, 11.9], [-10.0, 1.5, 10.0], 960, 540, &["colliders", "contacts"]),
    )?;
    t.check(
        subject_on_screen(&rock, "/rock"),
        format!("{label}: the rock on the mound is in its close-up"),
    );

    let hashes = m.json(
        "world_hash",
        Json::obj([("recent", Json::Num(1.0)), ("verify", Json::Bool(true))]),
    )?;
    t.check(
        at(&hashes, "verify.matches").and_then(Json::as_bool) == Some(true),
        format!("{label}: the journal replays the world exactly"),
    );
    t.check(
        hashes.get("physics").is_some(),
        format!("{label}: world_hash reports the physics state hash"),
    );

    let trace = m.json("desync_trace", Json::obj([] as [(&str, Json); 0]))?;
    let trace_text = text(&trace, "file")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    t.check(
        trace_text.contains("\"physics\""),
        format!("{label}: the desync trace carries a physics subsystem hash"),
    );

    let perf = m.json("perf_frame", Json::obj([] as [(&str, Json); 0]))?;
    t.check(
        at(&perf, "physics.bodies").and_then(Json::as_u64).is_some_and(|n| n > 0),
        format!("{label}: perf_frame has a physics section"),
    );

    write_json(&out.join(format!("{label}_info.json")), &info)?;
    write_json(&out.join(format!("{label}_events.json")), &events)?;

    let world_hash = text(&hashes, "state_hash").unwrap_or("").to_owned();
    let physics_hash = text(&hashes, "physics.state_hash").unwrap_or("").to_owned();
    let kinds_json = Json::Obj(kinds.into_iter().map(|(k, n)| (k, Json::Num(n as f64))).collect());
    let summary = Json::obj([
        ("world_hash", Json::from(world_hash.as_str())),
        ("physics_hash", Json::from(physics_hash.as_str())),
        ("events", kinds_json),
        ("wall_s", Json::Num(elapsed)),
        ("tick_ms", info.get("tick").cloned().unwrap_or(Json::Null)),
        ("stages_ms", info.get("stages_ms").cloned().unwrap_or(Json::Null)),
    ]);
    Ok(RunResult { world_hash, physics_hash, summary })
}

fn vel_x(val: &Json) -> Option<f64> {
    at(val, "velocity.0").and_then(Json::as_f64)
}

fn regressions(exe: &Path, port: u64, out: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    let worlds = out.join("worlds-regress");
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = worlds.to_string_lossy().into_owned();
    let args = [
        "--adapter",
        ADAPTER,
        "--headless",
        "--captures",
        &caps_s,
        "--worlds",
        &worlds_s,
        "--world",
        "plate",
    ];

    {
        let mut eng = ProcEngine::start(exe, port, &out.join("engine-regress.log"), &args, out)?;
        let res = (|| -> Result<(), String> {
            let mut m = eng.mcp("physics-regress")?;
            m.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("floor")),
                    ("position", num_arr(&[0.0, -0.5, 0.0])),
                    ("scale", num_arr(&[20.0, 1.0, 20.0])),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                ]),
            )?;
            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("crate")),
                    ("position", num_arr(&[0.0, 0.5, 0.0])),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                    (
                        "body",
                        Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(2.0))]),
                    ),
                ]),
            )?;
            m.json(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(2.0))]),
            )?;
            let (_, a) = m.call_json(
                "physics_impulse",
                Json::obj([("path", Json::from("/crate")), ("impulse", num_arr(&[2.0, 0.0, 0.0]))]),
            )?;
            let (_, b) = m.call_json(
                "physics_impulse",
                Json::obj([("path", Json::from("/crate")), ("impulse", num_arr(&[2.0, 0.0, 0.0]))]),
            )?;
            let va = vel_x(&a).unwrap_or(f64::NAN);
            let vb = vel_x(&b).unwrap_or(f64::NAN);
            t.check(
                (va - 1.0).abs() < 1e-4 && (vb - 2.0).abs() < 1e-4,
                format!("regress: two impulses in one tick add up ({va}, {vb})"),
            );

            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("k")),
                    ("position", num_arr(&[5.0, 0.5, 0.0])),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                    ("body", Json::from("kinematic")),
                ]),
            )?;
            m.json(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
            )?;
            m.json(
                "world_set",
                Json::obj([("path", Json::from("/k")), ("body", Json::from("dynamic"))]),
            )?;
            let (err_c, c) = m.call_json(
                "physics_impulse",
                Json::obj([("path", Json::from("/k")), ("impulse", num_arr(&[1.0, 0.0, 0.0]))]),
            )?;
            let vc = vel_x(&c).unwrap_or(f64::NAN);
            t.check(
                !err_c && (vc - 1.0).abs() < 1e-4,
                format!("regress: an impulse right after a kind change works ({c})"),
            );

            let (err_d, d) = m.call_json(
                "physics_impulse",
                Json::obj([("path", Json::from("/floor")), ("impulse", num_arr(&[1.0, 0.0, 0.0]))]),
            )?;
            t.check(
                err_d && d.to_string().contains("not_dynamic"),
                "regress: an impulse on a static body is a structured error",
            );

            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("plate")),
                    ("position", num_arr(&[30.0, 0.0, 0.0])),
                    ("scale", num_arr(&[1000.0, 0.01, 1000.0])),
                    ("collider", Json::obj([("shape", Json::from("box"))])),
                ]),
            )?;
            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("sliver")),
                    ("position", num_arr(&[0.0, 20.0, 0.0])),
                    ("scale", num_arr(&[0.001, 0.001, 0.001])),
                    (
                        "collider",
                        Json::obj([
                            ("shape", Json::from("box")),
                            ("size", num_arr(&[0.0001, 0.0001, 0.0001])),
                        ]),
                    ),
                ]),
            )?;
            m.json(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
            )?;
            let (err_ov, ov) = m.call_json(
                "physics_overlap",
                Json::obj([
                    (
                        "shape",
                        Json::obj([
                            ("shape", Json::from("box")),
                            ("size", num_arr(&[10_000.0, 0.0001, 10_000.0])),
                        ]),
                    ),
                    ("at", num_arr(&[0.0, 0.0, 0.0])),
                ]),
            )?;
            let found_plate = ov
                .get("entities")
                .and_then(Json::as_array)
                .is_some_and(|arr| arr.iter().any(|e| text(e, "path") == Some("/plate")));
            t.check(
                !err_ov && found_plate,
                "regress: a huge thin query box works",
            );
            let (err_info, _) = m.call_json("engine_info", Json::obj([] as [(&str, Json); 0]))?;
            t.check(!err_info, "regress: the engine is alive");
            m.json("world_save", Json::obj([] as [(&str, Json); 0]))?;
            m.close();
            Ok(())
        })();
        let (code, log) = eng.stop()?;
        let val_errs = ProcEngine::validation_errors(&log);
        t.check(
            matches!(code, Some(0) | None) && matches!(val_errs, Some(0) | None),
            "regress: clean shutdown",
        );
        res?;
    }

    {
        let mut eng =
            ProcEngine::start(exe, port, &out.join("engine-regress-reload.log"), &args, out)?;
        let res = (|| -> Result<(), String> {
            let mut m = eng.mcp("physics-regress")?;
            m.json(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(5.0))]),
            )?;
            let info = m.json("physics_info", Json::obj([] as [(&str, Json); 0]))?;
            let bodies = info.get("bodies").and_then(Json::as_u64).unwrap_or(0);
            let not_sim = info.get("not_simulated_total").and_then(Json::as_u64).unwrap_or(u64::MAX);
            t.check(
                bodies >= 5 && not_sim == 0,
                format!("regress: the plate world reloads and simulates ({bodies} bodies)"),
            );
            m.close();
            Ok(())
        })();
        let (code, _) = eng.stop()?;
        t.check(matches!(code, Some(0) | None), "regress: clean shutdown after the reload");
        res?;
    }
    Ok(())
}

pub fn physics_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);
    let mut runs = Vec::with_capacity(2);

    for i in 0..2usize {
        let worlds_s = out.join(format!("worlds{i}")).to_string_lossy().into_owned();
        let mut eng = ProcEngine::start(
            &exe,
            port,
            &out.join(format!("engine{i}.log")),
            &[
                "--adapter",
                ADAPTER,
                "--headless",
                "--captures",
                &caps_s,
                "--worlds",
                &worlds_s,
            ],
            &out,
        )?;
        let res = (|| -> Result<RunResult, String> {
            let mut m = eng.mcp("physics-check")?;
            let r = run_scene(&mut m, &out, &mut t, &format!("run{i}"));
            m.close();
            r
        })();
        let (_, log) = eng.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(
            matches!(errs, Some(0) | None),
            format!("run{i}: clean shutdown ({errs:?} validation errors)"),
        );
        runs.push(res?);
    }

    t.check(
        !runs[0].world_hash.is_empty()
            && runs[0].world_hash == runs[1].world_hash
            && runs[0].physics_hash == runs[1].physics_hash,
        format!(
            "two runs end in the same world and physics hashes ({} / {})",
            runs[0].world_hash, runs[0].physics_hash
        ),
    );

    regressions(&exe, port + 1, &out, &mut t)?;

    let summary = Json::obj([
        ("runs", Json::arr(runs.into_iter().map(|r| r.summary))),
        ("failures", Json::arr(t.fails.iter().map(|f| Json::from(f.as_str())))),
    ]);
    write_json(&out.join("summary.json"), &summary)?;
    t.finish("physics_check: scene, determinism and regressions verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mound_and_rock_geometry_helpers_match_python_formulas() {
        assert_eq!(mound_height(0.0), 1.2);
        assert_eq!(mound_height(2.6), 1.2);
        assert!((mound_height(3.7) - 0.6).abs() < 1e-4);
        assert_eq!(mound_height(4.8), 0.0);
        assert_eq!(mound_height(10.0), 0.0);

        let heights = mound_heights();
        assert_eq!(heights.len(), 81);
        assert_eq!(heights[40].as_f64(), Some(1.2));
        assert_eq!(heights[0].as_f64(), Some(0.0));

        let pts = rock_points();
        assert_eq!(pts.len(), 16);
        for p in &pts {
            let coords = p.as_array().unwrap();
            let norm = (coords[0].as_f64().unwrap().powi(2)
                + coords[1].as_f64().unwrap().powi(2)
                + coords[2].as_f64().unwrap().powi(2))
            .sqrt();
            assert!((norm - 0.61).abs() < 1e-3);
        }
    }

    #[test]
    fn scene_ops_and_checks_cover_every_fixture_entity() {
        let ops = scene_ops();
        // 3 (floor, tower, pyramid) + 10 (b0..b9) + 21 (pyramid) + 5 (ball, wall, slug, zone, drop)
        // + 1 (stairs) + 4 (s0..s3) + 4 (landing, end_wall, hero, hero/look) + 3 (mound, look, rock) = 51
        assert_eq!(ops.len(), 51);
        assert_eq!(text(&ops[0], "name"), Some("floor"));
        assert_eq!(text(&ops[ops.len() - 1], "name"), Some("rock"));

        let checks = physics_checks_spec();
        assert_eq!(checks.as_array().map(<[Json]>::len), Some(10));
        assert_eq!(text(&checks, "0.check"), Some("at_rest"));
        assert_eq!(text(&checks, "9.entity"), Some("/rock"));
    }
}
