//! `sepulcra_play_check`: plays a whole game of Sepulcra windowed over MCP (ported from
//! `scripts/sepulcra_play.py`).
//!
//! Launches release `sepulcra` windowed with `--title off --intro off --mute --rules rust`,
//! follows `games/sepulcra/data/layouts/centre.json`, captures build/wave-3/busy-wave/boss/end
//! views (including `include_ui`), records `perf_frame`/`perf_zones` on the busy wave, pins the
//! owner display and verifies `play_ui` widgets and button presses, verifies enemy animation
//! readiness/transience, records and replays `recordings/sepulcra-play.json`, checks zero
//! validation errors at shutdown, and writes `summary.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::Duration;

use specula_core::Json;

use super::mcp::{exe_path, first_text, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const LAYOUT_REL: &str = "games/sepulcra/data/layouts/centre.json";
const HUD_WANT: &[&str] = &[
    "wave",
    "dust",
    "tombstones",
    "call_wave",
    "build_wall",
    "pause_button",
];
const OVERVIEW_EYE: [f64; 3] = [38.0, 27.0, 52.0];
const OVERVIEW_TARGET: [f64; 3] = [0.0, -9.0, 1.0];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

/// Converts a layout entry (`{"wave": 2, "place": "warding", "at": "top:8,12"}`) to
/// `play_command` arguments.
pub fn to_play_args(entry: &Json) -> Result<Json, String> {
    if let Some(stone) = entry.get("place").and_then(Json::as_str) {
        let cell = entry
            .get("at")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("place entry missing at: {entry}"))?;
        return Ok(Json::obj([
            ("action", Json::from("place")),
            ("stone", Json::from(stone)),
            ("cell", Json::from(cell)),
        ]));
    }
    for action in ["upgrade", "sell", "wall", "unwall"] {
        if let Some(cell) = entry.get(action).and_then(Json::as_str) {
            return Ok(Json::obj([
                ("action", Json::from(action)),
                ("cell", Json::from(cell)),
            ]));
        }
    }
    if entry.get("call_wave").is_some() {
        return Ok(Json::obj([("action", Json::from("call_wave"))]));
    }
    Err(format!("unknown layout entry: {entry}"))
}

fn missing_hud_widgets(ui: &Json) -> (usize, Vec<String>, Vec<Json>) {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut screen_names = Vec::new();
    if let Some(screens) = ui.get("screens").and_then(Json::as_array) {
        for s in screens {
            screen_names.push(s.get("name").cloned().unwrap_or(Json::Null));
            if let Some(widgets) = s.get("widgets").and_then(Json::as_array) {
                for w in widgets {
                    if let Some(id) = w.get("id").and_then(Json::as_str).filter(|s| !s.is_empty()) {
                        ids.insert(id.to_owned());
                    }
                }
            }
        }
    }
    let missing: Vec<String> = HUD_WANT
        .iter()
        .filter(|w| !ids.contains(**w))
        .map(|w| (*w).to_owned())
        .collect();
    (ids.len(), missing, screen_names)
}

fn summarize_enemy_anim(items: &[Json]) -> (Json, bool) {
    let mut clips: BTreeMap<String, u64> = BTreeMap::new();
    let mut ready = 0usize;
    let mut transient = 0usize;
    for e in items {
        let key = if let Some(a) = e.get("anim").and_then(|v| v.as_object().map(|_| v)) {
            if let Some(graph) = a.get("graph").and_then(Json::as_str) {
                let act = at(a, "params.act").and_then(Json::as_str).unwrap_or("?");
                format!("{graph}:{act}")
            } else {
                a.get("clip")
                    .and_then(Json::as_str)
                    .unwrap_or("-")
                    .to_owned()
            }
        } else {
            "-".to_owned()
        };
        *clips.entry(key).or_insert(0) += 1;
        if text(e, "model_state") == Some("ready") {
            ready += 1;
        }
        if e.get("transient").and_then(Json::as_bool) == Some(true) {
            transient += 1;
        }
    }
    let ok = !items.is_empty()
        && ready == items.len()
        && transient == items.len()
        && !clips.contains_key("-");
    let out = Json::obj([
        ("enemies", Json::from(items.len())),
        ("ready", Json::from(ready)),
        ("transient", Json::from(transient)),
        (
            "clips",
            Json::obj(clips.into_iter().map(|(k, v)| (k, Json::from(v)))),
        ),
    ]);
    (out, ok)
}

fn verify_lex_outcome(st: &Json, rec: &Json, rep: &Json) -> bool {
    let lex = st.get("rules");
    let parity = lex.and_then(|r| text(r, "parity")) == Some("ok");
    let outcome_eq = lex.and_then(|r| text(r, "outcome")) == text(st, "outcome");
    let rec_hash = at(rec, "lex.end_hash").and_then(Json::as_str);
    let rep_hash = at(rep, "lex.end_hash").and_then(Json::as_str);
    let matches_ref = at(rep, "lex.matches_reference").and_then(Json::as_bool) == Some(true);
    parity && outcome_eq && rec_hash.is_some() && rec_hash == rep_hash && matches_ref
}

struct PlayRun<'a> {
    mcp: &'a mut Mcp,
    entries: Vec<Json>,
    next: usize,
    captures: Vec<Json>,
    applied: usize,
    skipped: Vec<(usize, String)>,
}

impl<'a> PlayRun<'a> {
    fn new(mcp: &'a mut Mcp) -> Result<Self, String> {
        let layout_path = root().join(LAYOUT_REL);
        let raw = std::fs::read_to_string(&layout_path)
            .map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let layout = Json::parse(&raw).map_err(|e| format!("{}: {e}", layout_path.display()))?;
        let entries = layout
            .get("commands")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .ok_or_else(|| "centre.json missing commands array".to_owned())?;
        Ok(Self {
            mcp,
            entries,
            next: 0,
            captures: Vec::new(),
            applied: 0,
            skipped: Vec::new(),
        })
    }

    fn state(&mut self, args: Json) -> Result<Json, String> {
        self.mcp.json("play_state", args)
    }

    fn drive(&mut self) -> Result<(), String> {
        let mut st = self.state(empty_obj())?;
        while self.next < self.entries.len() {
            let e = &self.entries[self.next];
            if let Some(w) = e.get("wave").and_then(Json::as_u64) {
                if st.get("wave").and_then(Json::as_u64).unwrap_or(0) < w {
                    return Ok(());
                }
            }
            if let Some(t) = e.get("tick").and_then(Json::as_u64) {
                if st.get("tick").and_then(Json::as_u64).unwrap_or(0) < t {
                    return Ok(());
                }
            }
            let args = to_play_args(e)?;
            let res = self.mcp.raw_call("play_command", args)?;
            if res.get("isError").and_then(Json::as_bool) == Some(true) {
                let err_txt = first_text(&res).unwrap_or("{}");
                let err = Json::parse(err_txt).unwrap_or_else(|_| empty_obj());
                let code = err
                    .get("code")
                    .and_then(Json::as_str)
                    .unwrap_or("unknown")
                    .to_owned();
                if code == "not_enough_dust" {
                    return Ok(());
                }
                self.skipped.push((self.next, code));
            } else {
                self.applied += 1;
            }
            self.next += 1;
            st = self.state(empty_obj())?;
        }
        Ok(())
    }

    fn step(&mut self, ticks: u64) -> Result<(), String> {
        let mut left = ticks;
        while left > 0 {
            let n = left.min(500);
            self.mcp.call(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num(n as f64))]),
            )?;
            left -= n;
        }
        Ok(())
    }

    fn capture(
        &mut self,
        tally: &mut Tally<'_>,
        label: &str,
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        ui: bool,
    ) -> Result<(), String> {
        let mut args = vec![
            ("width", Json::Num(1280.0)),
            ("height", Json::Num(720.0)),
            ("eye", vec3(eye)),
            ("target", vec3(target)),
            ("fov_y_deg", Json::Num(fov)),
            ("max_subjects", Json::Num(12.0)),
        ];
        if ui {
            args.push(("include_ui", Json::Bool(true)));
        }
        let packet = self.mcp.frame(Json::obj(args))?;
        let st = self.state(empty_obj())?;
        let png = at(&packet, "image.path").cloned().unwrap_or(Json::Null);
        let pkt_path = at(&packet, "image.packet_path")
            .cloned()
            .unwrap_or(Json::Null);
        let warnings = packet
            .get("warnings")
            .cloned()
            .unwrap_or_else(|| Json::arr([]));
        tally.cx.say(format!(
            "  capture {label}: tick {:?} wave {:?} enemies {:?} -> {png}",
            st.get("tick").and_then(Json::as_u64),
            st.get("wave").and_then(Json::as_u64),
            st.get("enemies").and_then(Json::as_u64)
        ));
        if warnings.as_array().is_some_and(|a| !a.is_empty()) {
            tally.cx.say(format!("    warnings: {warnings}"));
        }
        self.captures.push(Json::obj([
            ("label", Json::from(label)),
            ("png", png),
            ("packet", pkt_path),
            ("tick", st.get("tick").cloned().unwrap_or(Json::Null)),
            ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
            ("enemies", st.get("enemies").cloned().unwrap_or(Json::Null)),
            ("dust", st.get("dust").cloned().unwrap_or(Json::Null)),
            (
                "tombstones",
                st.get("tombstones").cloned().unwrap_or(Json::Null),
            ),
            (
                "subjects_on_screen",
                packet
                    .get("subjects_on_screen")
                    .cloned()
                    .unwrap_or(Json::Null),
            ),
            ("warnings", warnings),
        ]));
        Ok(())
    }
}

fn check_hud(mcp: &mut Mcp, owner: &mut Mcp, tally: &mut Tally<'_>) -> Result<Json, String> {
    let pinned = owner.raw_call(
        "ui_act",
        Json::obj([
            (
                "display",
                Json::obj([
                    ("diagonal_in", Json::Null),
                    ("touch", Json::Bool(false)),
                    ("os_scale", Json::Num(1.0)),
                ]),
            ),
            ("steps", Json::arr([])),
        ]),
    )?;
    if pinned.get("isError").and_then(Json::as_bool) == Some(true) {
        return Err(format!("HUD check: the display could not be pinned: {pinned}"));
    }
    let ui_wrap = mcp.json("play_ui", Json::obj([("limit", Json::Num(200.0))]))?;
    let ui = ui_wrap
        .get("ui")
        .ok_or_else(|| format!("play_ui missing ui field: {ui_wrap}"))?;
    let (widget_count, missing, screens) = missing_hud_widgets(ui);
    let pressed = mcp.json("play_ui", Json::obj([("press", Json::from("build_wall"))]))?;
    let st_wall = mcp.json("play_state", empty_obj())?;
    let sel_wall = at(&st_wall, "presentation.hud.selected")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_owned();
    mcp.json(
        "play_ui",
        Json::obj([("press", Json::from("build_warding"))]),
    )?;
    let st_back = mcp.json("play_state", empty_obj())?;
    let sel_back = at(&st_back, "presentation.hud.selected")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_owned();
    let hud = Json::obj([
        ("screens", Json::arr(screens)),
        ("widgets", Json::from(widget_count)),
        (
            "missing",
            Json::arr(missing.iter().map(|s| Json::from(s.as_str()))),
        ),
        (
            "pressed_action",
            pressed.get("action").cloned().unwrap_or(Json::Null),
        ),
        ("selected_after_wall", Json::from(sel_wall.as_str())),
        ("selected_after_warding", Json::from(sel_back.as_str())),
    ]);
    let ok = missing.is_empty() && sel_wall == "wall" && sel_back == "warding";
    tally.check(ok, format!("hud: {hud}"));
    Ok(hud)
}

fn check_anim(mcp: &mut Mcp, tally: &mut Tally<'_>) -> Result<Json, String> {
    let q = mcp.json(
        "world_query",
        Json::obj([
            ("tags", Json::arr([Json::from("enemy")])),
            (
                "fields",
                Json::arr([
                    Json::from("path"),
                    Json::from("anim"),
                    Json::from("model_state"),
                    Json::from("transient"),
                ]),
            ),
            ("limit", Json::Num(60.0)),
        ]),
    )?;
    let items = q
        .get("items")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let (out, ok) = summarize_enemy_anim(&items);
    tally.check(ok, format!("anim: {out}"));
    Ok(out)
}

fn run_play(
    cx: &mut Cx,
    adapter: &str,
    seed: &str,
    rules: &str,
) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("use another port than 7471 (reserved for your working engine)".to_owned());
    }
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p sepulcra-app --release",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--adapter",
        adapter,
        "--captures",
        &captures_s,
        "--size",
        "1280x720",
        "--owner",
        "play-owner",
        "--",
        "--seed",
        seed,
        "--title",
        "off",
        "--intro",
        "off",
        "--mute",
        "--rules",
        rules,
    ];
    let mut engine = ProcEngine::start(&exe, cx.port, &log_path, &args, &out)?;
    let mut tally = Tally::new(cx);
    let mut summary_pairs: Vec<(&str, Json)> = vec![
        ("adapter", Json::from(adapter)),
        ("seed", Json::from(seed)),
        ("rules", Json::from(rules)),
    ];

    let work_res = (|| -> Result<(), String> {
        let mut mcp = engine.mcp("sepulcra-play")?;
        let mut play_tools: Vec<String> = mcp
            .tools()?
            .into_iter()
            .filter(|t| t.starts_with("play_"))
            .collect();
        play_tools.sort();
        tally
            .cx
            .say(format!("game tools: {}", play_tools.join(", ")));
        summary_pairs.push((
            "tools",
            Json::arr(play_tools.iter().map(|t| Json::from(t.as_str()))),
        ));
        let info = mcp.json("engine_info", empty_obj())?;
        let gpu = text(&info, "gpu.name").unwrap_or("unknown").to_owned();
        tally.cx.say(format!("GPU: {gpu}"));
        summary_pairs.push(("gpu", Json::from(gpu)));

        mcp.call("time_control", Json::obj([("action", Json::from("pause"))]))?;
        let first = mcp.json("play_state", empty_obj())?;
        let first_seed = text(&first, "seed").unwrap_or("").to_owned();
        if !tally.check(
            first_seed == seed,
            format!("--seed {seed} reached the game (got {first_seed})"),
        ) {
            return Err(format!("--seed {seed} did not reach the game (it has {first_seed})"));
        }
        summary_pairs.push(("first_seed", Json::from(first_seed)));
        if rules == "lex" {
            let r_ok = first.get("rules").is_some_and(|r| {
                text(r, "rules") == Some("lex") && r.get("hash").is_some()
            });
            if !tally.check(r_ok, "--rules lex reached the game") {
                return Err(format!("--rules lex did not reach the game: {:?}", first.get("rules")));
            }
        }
        mcp.json("play_new", Json::obj([("seed", Json::from(seed))]))?;

        let mut run = PlayRun::new(&mut mcp)?;
        run.drive()?;
        run.capture(&mut tally, "build_overview", OVERVIEW_EYE, OVERVIEW_TARGET, 45.0, false)?;
        run.capture(&mut tally, "build_closeup", [16.0, 14.0, 20.0], [1.0, 0.0, 1.0], 40.0, false)?;

        // Real time briefly so the window animates, then deterministic steps again.
        run.mcp
            .call("time_control", Json::obj([("action", Json::from("resume"))]))?;
        thread::sleep(Duration::from_secs(2));
        run.mcp
            .call("time_control", Json::obj([("action", Json::from("pause"))]))?;

        let (mut wave3_done, mut busy_done, mut boss_done) = (false, false, false);
        let mut hud_res: Option<Json> = None;
        let mut anim_res: Option<Json> = None;
        let mut perf_busy: Option<Json> = None;

        loop {
            let st = run.state(empty_obj())?;
            if text(&st, "outcome") != Some("running") {
                break;
            }
            run.drive()?;
            let st = run.state(empty_obj())?;
            let wave = st.get("wave").and_then(Json::as_u64).unwrap_or(0);
            let enemies = st.get("enemies").and_then(Json::as_u64).unwrap_or(0);
            if !wave3_done && wave == 3 && enemies >= 8 {
                run.capture(&mut tally, "wave3_overview", OVERVIEW_EYE, OVERVIEW_TARGET, 45.0, false)?;
                run.capture(&mut tally, "wave3_east_cliff", [40.0, 2.0, 6.0], [16.0, -6.0, 2.0], 50.0, false)?;
                run.capture(&mut tally, "wave3_north_west", [-34.0, 14.0, -34.0], [-6.0, -6.0, -6.0], 50.0, false)?;
                wave3_done = true;
            }
            if !busy_done && wave >= 6 && enemies >= 18 {
                run.mcp
                    .call("time_control", Json::obj([("action", Json::from("resume"))]))?;
                thread::sleep(Duration::from_secs(4));
                let perf = run.mcp.json("perf_frame", empty_obj())?;
                let zones_doc = run.mcp.json(
                    "perf_zones",
                    Json::obj([("min_ms", Json::Num(0.0)), ("limit", Json::Num(200.0))]),
                )?;
                let main_zones: BTreeMap<String, Json> = zones_doc
                    .get("zones")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter(|z| text(z, "thread") == Some("main"))
                            .filter_map(|z| Some((text(z, "path")?.to_owned(), z.clone())))
                            .collect()
                    })
                    .unwrap_or_default();
                let draw_zone = main_zones.get("frame/draw_list");
                run.capture(&mut tally, "busy_wave_live", [14.0, 16.0, 22.0], [0.0, 0.0, 2.0], 45.0, false)?;
                run.mcp
                    .call("time_control", Json::obj([("action", Json::from("pause"))]))?;
                let stream_zones = Json::obj(
                    main_zones
                        .iter()
                        .filter(|(k, _)| k.contains("sync_meshes") || k.contains("/stream"))
                        .map(|(k, z)| {
                            (
                                k.clone(),
                                Json::obj([
                                    ("calls", z.get("calls").cloned().unwrap_or(Json::Null)),
                                    ("mean", z.get("mean_ms").cloned().unwrap_or(Json::Null)),
                                    ("p95", z.get("p95_ms").cloned().unwrap_or(Json::Null)),
                                    ("max", z.get("max_ms").cloned().unwrap_or(Json::Null)),
                                ]),
                            )
                        }),
                );
                perf_busy = Some(Json::obj([
                    ("wave", Json::from(wave)),
                    ("enemies", Json::from(enemies)),
                    ("entities", perf.get("entities").cloned().unwrap_or(Json::Null)),
                    ("window", perf.get("window").cloned().unwrap_or(Json::Null)),
                    ("frame_pacing", perf.get("frame_pacing").cloned().unwrap_or(Json::Null)),
                    ("sim_tick", perf.get("sim_tick").cloned().unwrap_or(Json::Null)),
                    ("game_frame", perf.get("game_frame").cloned().unwrap_or(Json::Null)),
                    ("errors", perf.get("errors").cloned().unwrap_or(Json::Null)),
                    ("draw_list", perf.get("draw_list").cloned().unwrap_or(Json::Null)),
                    (
                        "draw_list_zone_ms",
                        Json::obj([
                            ("mean", draw_zone.and_then(|z| z.get("mean_ms")).cloned().unwrap_or(Json::Null)),
                            ("p95", draw_zone.and_then(|z| z.get("p95_ms")).cloned().unwrap_or(Json::Null)),
                        ]),
                    ),
                    ("draw_cache", perf.get("draw_cache").cloned().unwrap_or(Json::Null)),
                    ("physics", perf.get("physics").cloned().unwrap_or(Json::Null)),
                    (
                        "physics_zone_ms",
                        Json::obj([
                            ("frame/sim", main_zones.get("frame/sim").and_then(|z| z.get("p95_ms")).cloned().unwrap_or(Json::Null)),
                            ("frame/sim/physics", main_zones.get("frame/sim/physics").and_then(|z| z.get("p95_ms")).cloned().unwrap_or(Json::Null)),
                        ]),
                    ),
                    ("streaming_zones_ms", stream_zones),
                ]));
                run.capture(&mut tally, "busy_wave", OVERVIEW_EYE, OVERVIEW_TARGET, 45.0, false)?;
                run.capture(&mut tally, "busy_wave_hud", [14.0, 16.0, 22.0], [0.0, 0.0, 2.0], 45.0, true)?;
                let mut owner = engine.mcp("play-owner")?;
                owner.hello("play-owner", "owner", None)?;
                hud_res = Some(check_hud(run.mcp, &mut owner, &mut tally)?);
                owner.close();
                anim_res = Some(check_anim(run.mcp, &mut tally)?);
                busy_done = true;

                // Fast-forward a stretch with scale.
                run.mcp.call(
                    "time_control",
                    Json::obj([("action", Json::from("scale")), ("scale", Json::Num(8.0))]),
                )?;
                run.mcp
                    .call("time_control", Json::obj([("action", Json::from("resume"))]))?;
                thread::sleep(Duration::from_secs(2));
                run.mcp
                    .call("time_control", Json::obj([("action", Json::from("pause"))]))?;
                run.mcp.call(
                    "time_control",
                    Json::obj([("action", Json::from("scale")), ("scale", Json::Num(1.0))]),
                )?;
                continue;
            }
            if !boss_done && wave == 10 {
                let st_e = run.state(Json::obj([
                    ("include", Json::arr([Json::from("enemies")])),
                    ("limit", Json::Num(200.0)),
                ]))?;
                let boss = at(&st_e, "enemies.items")
                    .and_then(Json::as_array)
                    .and_then(|arr| {
                        arr.iter().find(|e| {
                            text(e, "kind") == Some("colossus")
                                && at(e, "pos.1").and_then(Json::as_f64).unwrap_or(-2.0) > -1.0
                        })
                    });
                if let Some(b) = boss {
                    let x = at(b, "pos.0").and_then(Json::as_f64).unwrap_or(0.0);
                    let z = at(b, "pos.2").and_then(Json::as_f64).unwrap_or(0.0);
                    run.capture(&mut tally, "boss_wave", [x + 14.0, 12.0, z + 16.0], [x, 3.0, z], 50.0, false)?;
                    run.capture(&mut tally, "boss_overview", OVERVIEW_EYE, OVERVIEW_TARGET, 45.0, false)?;
                    boss_done = true;
                }
            }
            run.step(30)?;
        }

        if let Some(p) = perf_busy {
            summary_pairs.push(("perf_busy_wave", p));
        }
        if let Some(h) = hud_res {
            summary_pairs.push(("hud", h));
        }
        if let Some(a) = anim_res {
            summary_pairs.push(("anim", a));
        }

        let st_end = run.state(Json::obj([
            ("include", Json::arr([Json::from("waves"), Json::from("log")])),
            ("limit", Json::Num(12.0)),
        ]))?;
        run.capture(&mut tally, "end", OVERVIEW_EYE, OVERVIEW_TARGET, 45.0, false)?;
        let end_obj = Json::obj([
            ("outcome", st_end.get("outcome").cloned().unwrap_or(Json::Null)),
            ("tick", st_end.get("tick").cloned().unwrap_or(Json::Null)),
            ("wave", st_end.get("wave").cloned().unwrap_or(Json::Null)),
            ("tombstones", st_end.get("tombstones").cloned().unwrap_or(Json::Null)),
            ("dust", st_end.get("dust").cloned().unwrap_or(Json::Null)),
            ("state_hash", st_end.get("state_hash").cloned().unwrap_or(Json::Null)),
            ("rules", st_end.get("rules").cloned().unwrap_or(Json::Null)),
        ]);
        summary_pairs.push(("end", end_obj));
        summary_pairs.push((
            "log",
            at(&st_end, "log.items")
                .cloned()
                .unwrap_or_else(|| Json::arr([])),
        ));
        summary_pairs.push(("layout_applied", Json::from(run.applied)));
        summary_pairs.push((
            "layout_skipped",
            Json::arr(
                run.skipped
                    .iter()
                    .map(|(i, c)| Json::arr([Json::from(*i), Json::from(c.as_str())])),
            ),
        ));
        tally.cx.say(format!(
            "end: {:?} at tick {:?}, tombstones {:?}, hash {:?}",
            text(&st_end, "outcome"),
            st_end.get("tick").and_then(Json::as_u64),
            st_end.get("tombstones").and_then(Json::as_u64),
            text(&st_end, "state_hash")
        ));

        let rec = run.mcp.json(
            "play_record",
            Json::obj([
                ("path", Json::from("recordings/sepulcra-play.json")),
                ("overwrite", Json::Bool(true)),
            ]),
        )?;
        let rep = run.mcp.json(
            "play_replay",
            Json::obj([("path", Json::from("recordings/sepulcra-play.json"))]),
        )?;
        let rep_status = text(&rep, "status").unwrap_or("?").to_owned();
        tally.check(
            rep_status == "verified",
            format!(
                "replay: {rep_status} (end tick {:?}, hash {:?})",
                rep.get("end_tick").and_then(Json::as_u64),
                text(&rep, "end_hash")
            ),
        );
        if rules == "lex" {
            let lex_ok = verify_lex_outcome(&st_end, &rec, &rep);
            summary_pairs.push(("lex_verified", Json::Bool(lex_ok)));
            tally.check(lex_ok, "lex rules parity and replay match reference");
        }
        summary_pairs.push(("recording", rec));
        summary_pairs.push(("replay", rep));
        summary_pairs.push(("captures", Json::arr(run.captures)));
        run.mcp.close();
        Ok(())
    })();

    let (_, log) = engine.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    summary_pairs.push((
        "validation_errors",
        val_errors.map_or(Json::Null, |n| Json::Num(n as f64)),
    ));
    tally.check(
        val_errors == Some(0),
        format!("validation errors at shutdown: {val_errors:?}"),
    );
    let sum_path = out.join("summary.json");
    let summary = Json::obj(summary_pairs);
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    work_res?;
    tally.finish("sepulcra_play: verified".to_owned())
}

pub fn sepulcra_play_check(cx: &mut Cx) -> Result<String, String> {
    run_play(cx, "discrete", "7", "rust")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_layout_entries_to_play_command_args() {
        let p = to_play_args(&Json::parse(r#"{"wave":2,"place":"warding","at":"top:8,12"}"#).unwrap()).unwrap();
        assert_eq!(text(&p, "action"), Some("place"));
        assert_eq!(text(&p, "stone"), Some("warding"));
        assert_eq!(text(&p, "cell"), Some("top:8,12"));

        let w = to_play_args(&Json::parse(r#"{"wall":"top:1,1"}"#).unwrap()).unwrap();
        assert_eq!(text(&w, "action"), Some("wall"));
        assert_eq!(text(&w, "cell"), Some("top:1,1"));

        let cw = to_play_args(&Json::parse(r#"{"call_wave":true}"#).unwrap()).unwrap();
        assert_eq!(text(&cw, "action"), Some("call_wave"));
        assert!(to_play_args(&Json::parse(r#"{"bogus":1}"#).unwrap()).is_err());
    }

    #[test]
    fn checks_hud_widgets_and_enemy_anim_summary() {
        let ui = Json::parse(r#"{"screens":[{"name":"hud","widgets":[{"id":"wave"},{"id":"dust"},{"id":"tombstones"}]}]}"#).unwrap();
        let (count, missing, screens) = missing_hud_widgets(&ui);
        assert_eq!(count, 3);
        assert_eq!(screens.len(), 1);
        assert_eq!(missing, vec!["call_wave", "build_wall", "pause_button"]);

        let good = vec![Json::parse(r#"{"model_state":"ready","transient":true,"anim":{"graph":"shambler","params":{"act":"walk"}}}"#).unwrap()];
        let (summary, ok) = summarize_enemy_anim(&good);
        assert!(ok);
        assert_eq!(at(&summary, "clips.shambler:walk").and_then(Json::as_u64), Some(1));

        let bad = vec![Json::parse(r#"{"model_state":"ready","transient":false,"anim":{}}"#).unwrap()];
        let (_, ok_bad) = summarize_enemy_anim(&bad);
        assert!(!ok_bad);
    }

    #[test]
    fn verifies_lex_parity_and_replay_hash() {
        let st = Json::parse(r#"{"outcome":"won","rules":{"parity":"ok","outcome":"won"}}"#).unwrap();
        let rec = Json::parse(r#"{"lex":{"end_hash":"abc"}}"#).unwrap();
        let rep = Json::parse(r#"{"lex":{"end_hash":"abc","matches_reference":true}}"#).unwrap();
        assert!(verify_lex_outcome(&st, &rec, &rep));
        let bad_rep = Json::parse(r#"{"lex":{"end_hash":"xyz","matches_reference":true}}"#).unwrap();
        assert!(!verify_lex_outcome(&st, &rec, &bad_rep));
    }
}
