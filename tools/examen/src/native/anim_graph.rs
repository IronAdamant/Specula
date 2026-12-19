//! `anim_graph_check`: animation stage A3 live check on Sepulcra's creature graphs through the
//! `anim_*` tools, ported from `scripts/anim_graph_check.py`.
//!
//! Starts the release `sepulcra` binary windowed on the integrated GPU, starts a run and calls
//! waves until creatures walk the lanes, then verifies:
//! - the 5 `anim_*` tools are listed,
//! - `anim_get` and `anim_check` pass for every creature's `creature` graph and transitions,
//! - `anim_filmstrip` renders contact sheets for every creature (with `checks_failed == 0`) plus
//!   `shambler` clips,
//! - `anim_state` and `anim_filmstrip` on a live walking creature report graph mode, feet IK
//!   grounds, no warnings, and sheet dimensions <= 2048,
//! - spawning a shambler straddling the graveyard's 12 cm step plants feet at ~0.0 and ~0.12 m,
//!   lowers pelvis (`<= -0.04`), and passes `feet_in_world`,
//! - `anim_set` patches the graph and adds a keyed `wave` clip live, refuses a broken graph with
//!   a path, and `world_undo` removes all world anim assets,
//! - zero validation errors at shutdown.

use specula_core::Json;

use super::mcp::{body_json, exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const ADAPTER: &str = "integrated";
const CREATURES: [(&str, f64); 4] = [
    ("recipes/shambler.json", 0.8),
    ("recipes/skeleton_runner.json", 2.2),
    ("recipes/wraith.json", 1.4),
    ("recipes/bone_colossus.json", 0.4),
];
const EXPECTED_ANIM_TOOLS: [&str; 5] = [
    "anim_check",
    "anim_filmstrip",
    "anim_get",
    "anim_set",
    "anim_state",
];
const STATES: [&str; 5] = ["idle", "move", "attack", "special", "death"];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn creature_rows(speed: f64) -> Vec<Json> {
    let mut rows: Vec<Json> = STATES
        .iter()
        .map(|&s| {
            Json::obj([
                ("state", Json::from(s)),
                (
                    "params",
                    Json::obj([("act", Json::from(s)), ("speed", Json::Num(speed))]),
                ),
            ])
        })
        .collect();
    rows.push(Json::obj([
        ("state", Json::from("move")),
        (
            "params",
            Json::obj([
                ("act", Json::from("move")),
                ("speed", Json::Num(round3(speed * 0.4))),
            ]),
        ),
    ]));
    rows.push(Json::obj([(
        "transition",
        Json::obj([
            (
                "from",
                Json::obj([("act", Json::from("move")), ("speed", Json::Num(speed))]),
            ),
            ("to", Json::obj([("act", Json::from("attack"))])),
        ]),
    )]));
    rows
}

fn has_warnings(pkt: &Json) -> bool {
    pkt.get("warnings")
        .and_then(Json::as_array)
        .is_some_and(|w| !w.is_empty())
}

fn find_feet_ik(state: &Json) -> Option<&Json> {
    state
        .get("ik")
        .and_then(Json::as_array)?
        .iter()
        .find(|s| text(s, "name") == Some("feet"))
}

fn is_walker(enemy: &Json) -> bool {
    if at(enemy, "anim.graph").is_none() {
        return false;
    }
    let Some(path) = text(enemy, "path") else {
        return false;
    };
    let leaf = path.rsplit('/').next().unwrap_or("");
    let ok_name = leaf.starts_with("shambler")
        || leaf.starts_with("runner")
        || leaf.starts_with("colossus");
    let y = at(enemy, "position.1").and_then(Json::as_f64).unwrap_or(-1.0);
    ok_name && y > -0.3
}

fn filmstrip_packet(m: &mut Mcp, args: Json) -> Result<Json, String> {
    let res = m.call("anim_filmstrip", args)?;
    body_json(&res)
}

fn patch_transitions() -> Json {
    let specs: [(&str, f64); 5] = [
        ("death", 0.3),
        ("move", 0.5),
        ("idle", 0.5),
        ("attack", 0.4),
        ("special", 0.4),
    ];
    Json::arr(specs.into_iter().map(|(to, blend)| {
        Json::obj([
            ("from", Json::from("*")),
            ("to", Json::from(to)),
            ("when", Json::Str(format!("act == {to}"))),
            ("blend", Json::Num(blend)),
        ])
    }))
}

fn run_checks(m: &mut Mcp, t: &mut Tally<'_>, summary: &mut Json) -> Result<(), String> {
    let mut anim_tools: Vec<String> = m
        .tools()?
        .into_iter()
        .filter(|n| n.starts_with("anim_"))
        .collect();
    anim_tools.sort();
    t.cx.say(format!("anim tools: {}", anim_tools.join(", ")));
    let expected: Vec<String> = EXPECTED_ANIM_TOOLS.iter().map(|s| (*s).to_owned()).collect();
    if !t.check(anim_tools == expected, format!("anim tools {anim_tools:?}")) {
        return Err(format!("anim tools {anim_tools:?}"));
    }

    let info = m.json("engine_info", empty_obj())?;
    let gpu = text(&info, "gpu.name").unwrap_or("?").to_owned();
    summary.set("gpu", Json::from(gpu.as_str()));

    m.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
    m.json("play_new", Json::obj([("seed", Json::Num(7.0))]))?;
    for _ in 0..40 {
        let st = m.json("play_state", empty_obj())?;
        if st.get("enemies").and_then(Json::as_u64).unwrap_or(0) >= 4 {
            break;
        }
        let _ = m.raw_call("play_command", Json::obj([("action", Json::from("call_wave"))]));
        m.call(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(150.0))]),
        )?;
    }
    let st = m.json("play_state", empty_obj())?;
    t.cx.say(format!(
        "  wave {} enemies {} tick {}",
        st.get("wave").map_or_else(|| "?".to_owned(), Json::to_string),
        st.get("enemies").map_or_else(|| "?".to_owned(), Json::to_string),
        st.get("tick").map_or_else(|| "?".to_owned(), Json::to_string),
    ));

    // anim_get and anim_check for every creature.
    for &(recipe, _) in &CREATURES {
        m.call("model_build", Json::obj([("recipe", Json::from(recipe))]))?;
    }
    let mut checks_out: Vec<(String, Json)> = Vec::new();
    for &(recipe, speed) in &CREATURES {
        let g = m.json("anim_get", Json::obj([("recipe", Json::from(recipe))]))?;
        let graphs: Vec<&str> = g
            .get("graphs")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|x| text(x, "name")).collect())
            .unwrap_or_default();
        t.check(
            graphs.contains(&"creature"),
            format!("{recipe} has creature graph ({graphs:?})"),
        );
        let moving = Json::obj([("act", Json::from("move")), ("speed", Json::Num(speed))]);
        let r = m.json(
            "anim_check",
            Json::obj([
                ("recipe", Json::from(recipe)),
                ("max_checks", Json::Num(5.0)),
                (
                    "transitions",
                    Json::arr([
                        Json::obj([
                            ("from", moving.clone()),
                            ("to", Json::obj([("act", Json::from("attack"))])),
                        ]),
                        Json::obj([
                            ("from", moving),
                            ("to", Json::obj([("act", Json::from("death"))])),
                        ]),
                    ]),
                ),
            ]),
        )?;
        let passed = r.get("passed").and_then(Json::as_bool) == Some(true);
        let counts = r.get("counts").cloned().unwrap_or(Json::Null);
        let errors = r.get("errors").cloned().unwrap_or(Json::Null);
        t.cx.say(format!(
            "  anim_check {recipe}: passed {passed} {counts} rules from {}",
            text(&r, "rules.source").unwrap_or("?"),
        ));
        let err_snippet: String = errors.to_string().chars().take(800).collect();
        t.check(passed, format!("anim_check {recipe}: {err_snippet}"));
        checks_out.push((
            recipe.to_owned(),
            Json::obj([
                ("passed", Json::Bool(passed)),
                ("counts", counts),
                ("errors", errors),
            ]),
        ));
    }
    summary.set("checks", Json::Obj(checks_out));

    // Contact sheets: states + transition per creature, plus shambler clips.
    let mut sheets_out: Vec<(String, Json)> = Vec::new();
    for &(recipe, speed) in &CREATURES {
        let packet = filmstrip_packet(
            m,
            Json::obj([
                ("recipe", Json::from(recipe)),
                ("rows", Json::Arr(creature_rows(speed))),
                ("frames", Json::Num(8.0)),
                ("tile", Json::Num(128.0)),
            ]),
        )?;
        let failed = packet.get("checks_failed");
        let failed_u64 = failed.and_then(Json::as_u64);
        let img_path = text(&packet, "image.path").unwrap_or("");
        let pkt_path = text(&packet, "image.packet_path").unwrap_or("");
        let img_w = at(&packet, "image.width").and_then(Json::as_u64).unwrap_or(0);
        let img_h = at(&packet, "image.height").and_then(Json::as_u64).unwrap_or(0);
        t.cx.say(format!(
            "  filmstrip {recipe}: {img_path} ({img_w}x{img_h}), checks failed {failed_u64:?}"
        ));
        // No count means checks did not run: failure, never a pass.
        t.check(
            failed_u64 == Some(0),
            format!(
                "{recipe} filmstrip checks failed: {}",
                packet
                    .get("checks_error")
                    .or(failed)
                    .map_or_else(|| "null".to_owned(), Json::to_string)
            ),
        );
        sheets_out.push((
            recipe.to_owned(),
            Json::obj([
                ("png", Json::from(img_path)),
                ("packet", Json::from(pkt_path)),
                ("checks_failed", failed.cloned().unwrap_or(Json::Null)),
            ]),
        ));
    }
    let clips_pkt = filmstrip_packet(
        m,
        Json::obj([
            ("recipe", Json::from("recipes/shambler.json")),
            ("frames", Json::Num(8.0)),
            ("tile", Json::Num(112.0)),
        ]),
    )?;
    let clips_png = text(&clips_pkt, "image.path").unwrap_or("");
    let clips_rows = clips_pkt.get("rows").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.cx.say(format!("  filmstrip shambler clips: {clips_png}"));
    sheets_out.push((
        "shambler_clips".to_owned(),
        Json::obj([
            ("png", Json::from(clips_png)),
            ("rows", Json::Num(clips_rows as f64)),
        ]),
    ));
    summary.set("sheets", Json::Obj(sheets_out));

    // A live creature: state, feet IK on the slab, a filmstrip in the world.
    let q = m.json(
        "world_query",
        Json::obj([
            ("tags", Json::arr([Json::from("enemy")])),
            (
                "fields",
                Json::arr([Json::from("path"), Json::from("anim"), Json::from("position")]),
            ),
            ("limit", Json::Num(40.0)),
        ]),
    )?;
    let enemies = q.get("items").and_then(Json::as_array).map_or(&[][..], |a| a);
    let live = enemies
        .iter()
        .find(|e| is_walker(e))
        .and_then(|e| text(e, "path"))
        .ok_or_else(|| {
            let paths: Vec<&str> = enemies.iter().filter_map(|e| text(e, "path")).collect();
            format!("no walking creature on the slab: {paths:?}")
        })?
        .to_owned();
    let state = m.json(
        "anim_state",
        Json::obj([("path", Json::from(live.as_str())), ("window_s", Json::Num(2.0))]),
    )?;
    let feet = find_feet_ik(&state);
    let feet_list = feet
        .and_then(|f| f.get("feet"))
        .and_then(Json::as_array)
        .map_or(&[][..], |a| a);
    let layers_desc: Vec<String> = state
        .get("layers")
        .and_then(Json::as_array)
        .map(|ls| {
            ls.iter()
                .map(|l| {
                    let states: Vec<&str> = l
                        .get("states")
                        .and_then(Json::as_array)
                        .map(|ss| ss.iter().filter_map(|s| text(s, "state")).collect())
                        .unwrap_or_default();
                    format!("({}, {states:?})", text(l, "layer").unwrap_or("?"))
                })
                .collect()
        })
        .unwrap_or_default();
    let ev_len = state.get("events").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.cx.say(format!(
        "  anim_state {live}: {layers_desc:?} events {ev_len} feet {}",
        feet.map_or_else(|| "null".to_owned(), Json::to_string)
    ));
    let live_ok = text(&state, "mode") == Some("graph")
        && feet.is_some()
        && !feet_list.is_empty()
        && feet_list
            .iter()
            .all(|f| f.get("ground_m").is_some_and(|g| !g.is_null()));
    let state_snip: String = state.to_string().chars().take(600).collect();
    t.check(live_ok, format!("live creature state: {state_snip}"));
    summary.set(
        "live_state",
        Json::obj([
            ("entity", Json::from(live.as_str())),
            ("layers", state.get("layers").cloned().unwrap_or(Json::Null)),
            ("ik", state.get("ik").cloned().unwrap_or(Json::Null)),
            (
                "events",
                Json::arr(
                    state
                        .get("events")
                        .and_then(Json::as_array)
                        .map(|a| a.iter().take(6).cloned().collect::<Vec<_>>())
                        .unwrap_or_default(),
                ),
            ),
        ]),
    );
    let live_pkt = filmstrip_packet(
        m,
        Json::obj([
            ("path", Json::from(live.as_str())),
            ("frames", Json::Num(6.0)),
            ("tile", Json::Num(160.0)),
            ("window_s", Json::Num(1.5)),
        ]),
    )?;
    let live_png = text(&live_pkt, "image.path").unwrap_or("");
    let live_w = at(&live_pkt, "image.width").and_then(Json::as_u64).unwrap_or(0);
    let live_h = at(&live_pkt, "image.height").and_then(Json::as_u64).unwrap_or(0);
    summary.set("live_sheet", Json::from(live_png));
    t.cx.say(format!(
        "  filmstrip {live}: {live_png}, checks passed {:?}, warnings {:?}",
        at(&live_pkt, "checks.passed"),
        live_pkt.get("warnings"),
    ));
    t.check(
        !has_warnings(&live_pkt),
        format!(
            "live filmstrip warnings: {}",
            live_pkt.get("warnings").map_or_else(|| "[]".to_owned(), Json::to_string)
        ),
    );
    t.check(live_w.max(live_h) <= 2048, format!("sheet {live_w}x{live_h}"));

    // Feet on uneven ground: shambler straddling the graveyard's 12 cm step.
    let gy_q = m.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/slab/graveyard/ground")),
            (
                "fields",
                Json::arr([Json::from("path"), Json::from("position"), Json::from("scale")]),
            ),
            ("limit", Json::Num(1.0)),
        ]),
    )?;
    let gy = at(&gy_q, "items.0")
        .ok_or_else(|| format!("missing /slab/graveyard/ground: {gy_q}"))?;
    let gy_x = at(gy, "position.0").and_then(Json::as_f64).unwrap_or(0.0);
    let gy_sx = at(gy, "scale.0").and_then(Json::as_f64).unwrap_or(0.0);
    let gy_z = at(gy, "position.2").and_then(Json::as_f64).unwrap_or(0.0);
    let edge_x = gy_x + gy_sx / 2.0;
    let spawn = m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("name", Json::from("step_test")),
            ("recipe", Json::from("recipes/shambler.json")),
            ("position", Json::arr([Json::Num(edge_x), Json::Num(0.06), Json::Num(gy_z)])),
            ("scale", Json::arr([Json::Num(1.2), Json::Num(1.2), Json::Num(1.2)])),
            (
                "anim",
                Json::obj([
                    ("graph", Json::from("creature")),
                    ("params", Json::obj([("act", Json::from("idle"))])),
                ]),
            ),
        ]),
    )?;
    let spawn_id = spawn
        .get("id")
        .cloned()
        .ok_or_else(|| format!("world_spawn step_test missing id: {spawn}"))?;
    m.call(
        "model_build",
        Json::obj([("recipe", Json::from("recipes/shambler.json"))]),
    )?;
    let step = m.json("anim_state", Json::obj([("id", spawn_id.clone())]))?;
    let step_feet = find_feet_ik(&step)
        .ok_or_else(|| format!("step_test missing feet IK: {step}"))?;
    let mut grounds: Vec<f64> = step_feet
        .get("feet")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|f| f.get("ground_m").and_then(Json::as_f64)).collect())
        .unwrap_or_default();
    grounds.sort_by(f64::total_cmp);
    let pelvis_m = step_feet.get("pelvis_m").and_then(Json::as_f64).unwrap_or(0.0);
    t.cx.say(format!(
        "  step test: feet grounds {grounds:?}, pelvis {pelvis_m}"
    ));
    let step_ok = grounds.len() >= 2
        && grounds[0].abs() <= 0.01
        && (grounds[1] - 0.12).abs() <= 0.01
        && pelvis_m <= -0.04;
    t.check(step_ok, format!("feet on the step: {step_feet}"));
    let step_pkt = filmstrip_packet(
        m,
        Json::obj([
            ("id", spawn_id.clone()),
            ("frames", Json::Num(4.0)),
            ("tile", Json::Num(192.0)),
            ("window_s", Json::Num(1.5)),
        ]),
    )?;
    let fiw = step_pkt.get("feet_in_world").cloned().unwrap_or_else(empty_obj);
    let fiw_passed = at(&fiw, "check.passed").and_then(Json::as_bool) == Some(true);
    t.cx.say(format!(
        "  filmstrip step_test: {}, feet_on_ground {:?} cm (limit {:?}) passed {fiw_passed}, warnings {:?}",
        text(&step_pkt, "image.path").unwrap_or(""),
        at(&fiw, "check.value"),
        at(&fiw, "check.limit"),
        step_pkt.get("warnings"),
    ));
    let fiw_snip: String = fiw.to_string().chars().take(600).collect();
    t.check(fiw_passed, format!("feet on the step, in the world: {fiw_snip}"));
    t.check(
        !has_warnings(&step_pkt),
        format!(
            "step filmstrip warnings: {}",
            step_pkt.get("warnings").map_or_else(|| "[]".to_owned(), Json::to_string)
        ),
    );
    summary.set(
        "step_test",
        Json::obj([
            ("feet", step_feet.clone()),
            ("sheet", Json::from(text(&step_pkt, "image.path").unwrap_or(""))),
            ("feet_in_world", fiw),
        ]),
    );
    m.call("world_delete", Json::obj([("id", spawn_id)]))?;

    // Live authoring: graph patch and keyed clip, refused broken graph, then undo.
    let patch = m.json(
        "anim_set",
        Json::obj([
            ("recipe", Json::from("recipes/shambler.json")),
            ("name", Json::from("creature")),
            ("patch", Json::obj([("transitions", patch_transitions())])),
        ]),
    )?;
    t.cx.say(format!(
        "  anim_set patch: {} v{:?} journal {:?} validated {:?}",
        text(&patch, "path").unwrap_or("?"),
        patch.get("version"),
        patch.get("journal"),
        patch.get("validated"),
    ));
    let g_patched = m.json(
        "anim_get",
        Json::obj([
            ("recipe", Json::from("recipes/shambler.json")),
            ("graph", Json::from("creature")),
        ]),
    )?;
    let trans_len = at(&g_patched, "graph.transitions")
        .and_then(Json::as_array)
        .map_or(0, <[Json]>::len);
    let g_snip: String = g_patched.to_string().chars().take(300).collect();
    t.check(
        text(&g_patched, "source") == Some("world") && trans_len == 5,
        format!("the patched graph isn't the world's: {g_snip}"),
    );

    let wave = m.json(
        "anim_set",
        Json::obj([
            ("recipe", Json::from("recipes/shambler.json")),
            ("name", Json::from("wave")),
            (
                "clip",
                Json::obj([
                    ("kind", Json::from("keys")),
                    ("duration", Json::Num(1.2)),
                    ("loop", Json::from("loop")),
                    (
                        "keys",
                        Json::arr([
                            Json::obj([
                                ("time", Json::Num(0.0)),
                                (
                                    "pose",
                                    Json::obj([(
                                        "upperarm_r",
                                        Json::obj([(
                                            "rot",
                                            Json::arr([-120.0, 0.0, -20.0].map(Json::Num)),
                                        )]),
                                    )]),
                                ),
                            ]),
                            Json::obj([
                                ("time", Json::Num(0.6)),
                                (
                                    "pose",
                                    Json::obj([
                                        (
                                            "upperarm_r",
                                            Json::obj([(
                                                "rot",
                                                Json::arr([-120.0, 0.0, 20.0].map(Json::Num)),
                                            )]),
                                        ),
                                        (
                                            "forearm_r",
                                            Json::obj([(
                                                "rot",
                                                Json::arr([-30.0, 0.0, 0.0].map(Json::Num)),
                                            )]),
                                        ),
                                    ]),
                                ),
                            ]),
                        ]),
                    ),
                ]),
            ),
        ]),
    )?;
    t.cx.say(format!(
        "  anim_set clip: {} {:?}",
        text(&wave, "path").unwrap_or("?"),
        wave.get("clip"),
    ));
    let wave_chk = m.json(
        "anim_check",
        Json::obj([
            ("recipe", Json::from("recipes/shambler.json")),
            ("clips", Json::arr([Json::from("wave")])),
            ("states", Json::arr([])),
        ]),
    )?;
    t.cx.say(format!(
        "  anim_check wave: passed {:?} {:?}",
        wave_chk.get("passed"),
        wave_chk.get("counts"),
    ));

    let (is_err, err_json) = m.call_json(
        "anim_set",
        Json::obj([
            ("recipe", Json::from("recipes/shambler.json")),
            ("name", Json::from("broken")),
            (
                "graph",
                Json::obj([
                    ("states", Json::obj([("idle", Json::from("idle"))])),
                    (
                        "transitions",
                        Json::arr([Json::obj([
                            ("from", Json::from("idle")),
                            ("to", Json::from("nowhere")),
                            ("when", Json::from("act == x")),
                        ])]),
                    ),
                ]),
            ),
        ]),
    )?;
    t.cx.say(format!(
        "  anim_set broken graph refused: {is_err} {:?} at {:?}",
        err_json.get("code"),
        err_json.get("path"),
    ));
    t.check(
        is_err && text(&err_json, "path").is_some_and(|p| !p.is_empty()),
        format!("a broken graph was accepted: {err_json}"),
    );

    let undo = m.json("world_undo", Json::obj([("count", Json::Num(2.0))]))?;
    let g_after = m.json(
        "anim_get",
        Json::obj([("recipe", Json::from("recipes/shambler.json"))]),
    )?;
    let world_assets: Vec<&str> = g_after
        .get("assets")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| text(x, "path")).collect())
        .unwrap_or_default();
    t.cx.say(format!(
        "  world_undo {:?}: assets left {world_assets:?}",
        undo.get("undone"),
    ));
    t.check(
        world_assets.is_empty(),
        format!("undo left anim assets: {world_assets:?}"),
    );
    summary.set(
        "authoring",
        Json::obj([
            ("patch", patch),
            ("clip", wave),
            (
                "wave_check",
                wave_chk.get("passed").cloned().unwrap_or(Json::Null),
            ),
            ("refused", err_json),
            ("undo", undo),
        ]),
    );
    Ok(())
}

pub fn anim_graph_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found (cargo build -p sepulcra-app --release)",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let args = [
        "--adapter",
        ADAPTER,
        "--captures",
        &caps_s,
        "--size",
        "1280x720",
        "--",
        "--seed",
        "7",
        "--mute",
        "--title",
        "off",
        "--intro",
        "off",
    ];
    let mut t = Tally::new(cx);
    let mut summary = Json::obj([("adapter", Json::from(ADAPTER))]);
    let res = {
        let mut eng = ProcEngine::start(&exe, t.cx.port, &out.join("engine.log"), &args, &out)?;
        let inner = (|| -> Result<(), String> {
            let mut m = eng.mcp("anim-check")?;
            m.hello("anim-check", "animator", None)?;
            let out_r = run_checks(&mut m, &mut t, &mut summary);
            m.close();
            out_r
        })();
        let (_, log) = eng.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        summary.set(
            "validation_errors",
            errs.map_or(Json::Null, |n| Json::Num(n as f64)),
        );
        t.check(
            errs == Some(0),
            format!("validation errors at shutdown: {errs:?}"),
        );
        inner
    };
    let summary_path = out.join("summary.json");
    std::fs::write(&summary_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.cx.say(format!("summary in {}", summary_path.display()));
    res?;
    t.finish("anim_graph_check: all passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creature_rows_include_all_states_slow_move_and_transition() {
        let rows = creature_rows(0.8);
        assert_eq!(rows.len(), 7);
        assert_eq!(text(&rows[0], "state"), Some("idle"));
        assert_eq!(text(&rows[4], "state"), Some("death"));
        assert_eq!(text(&rows[5], "state"), Some("move"));
        assert_eq!(at(&rows[5], "params.speed").and_then(Json::as_f64), Some(0.32));
        assert_eq!(text(&rows[6], "transition.from.act"), Some("move"));
        assert_eq!(text(&rows[6], "transition.to.act"), Some("attack"));
    }

    #[test]
    fn is_walker_filters_graph_name_and_height() {
        let ok = Json::obj([
            ("path", Json::from("/enemies/shambler_1")),
            ("anim", Json::obj([("graph", Json::from("creature"))])),
            ("position", Json::arr([0.0, 0.1, 0.0].map(Json::Num))),
        ]);
        assert!(is_walker(&ok));

        let no_graph = Json::obj([
            ("path", Json::from("/enemies/shambler_1")),
            ("anim", empty_obj()),
            ("position", Json::arr([0.0, 0.1, 0.0].map(Json::Num))),
        ]);
        assert!(!is_walker(&no_graph));

        let wraith = Json::obj([
            ("path", Json::from("/enemies/wraith_1")),
            ("anim", Json::obj([("graph", Json::from("creature"))])),
            ("position", Json::arr([0.0, 0.5, 0.0].map(Json::Num))),
        ]);
        assert!(!is_walker(&wraith));

        let sunk = Json::obj([
            ("path", Json::from("/enemies/runner_2")),
            ("anim", Json::obj([("graph", Json::from("creature"))])),
            ("position", Json::arr([0.0, -0.5, 0.0].map(Json::Num))),
        ]);
        assert!(!is_walker(&sunk));
    }

    #[test]
    fn patch_transitions_cover_all_five_actions() {
        let tr = patch_transitions();
        let arr = tr.as_array().unwrap();
        assert_eq!(arr.len(), 5);
        assert_eq!(text(&arr[0], "to"), Some("death"));
        assert_eq!(arr[0].get("blend").and_then(Json::as_f64), Some(0.3));
        assert_eq!(text(&arr[1], "when"), Some("act == move"));
        assert_eq!(arr[4].get("blend").and_then(Json::as_f64), Some(0.4));
    }
}
