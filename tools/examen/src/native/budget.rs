//! `budget_check`: the strict-budget harness (`docs/design/WORKERS.md`, ported from
//! `scripts/budget_check.py`).
//!
//! Runs every tool at its schema maxima and the heavy tools at their largest valid arguments
//! against a headless `--strict-budget` engine, plus live worker probes (600-tick `desync_trace`,
//! 300 scratch releases followed by a 20,000-file delete, 20 concurrent `world_hash {verify}`
//! threads alongside a playtest), and the hosted game's (`sepulcra`) UI tools mid-wave on a
//! second strict-budget engine.
//!
//! Runs in `--known-ok` mode by default (matching `live.rs`): stalls a later lane owns, each
//! within its listed peak in [`KNOWN`], are named and do not fail the check.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ENTITIES: usize = 20_000;
const FILES: usize = 20_000;
const KNOWN_OK: bool = true;
const FUZZ_SKIP: &[&str] = &[
    "tools_invoke",
    "time_control",
    "world_load",
    "save_read",
    "logic_unload",
    "lex_live",
];

/// Known stalls a later lane owns: tool key -> maximum engine-thread peak ms.
const KNOWN: &[(&str, f64)] = &[
    ("sight_frame", 80.0),
    ("sight_compare", 100.0),
    ("sight_orbit", 80.0),
    ("timeline_preview", 80.0),
    ("ui_frame", 80.0),
];

fn known_limit(key: &str) -> Option<f64> {
    KNOWN.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

/// A raw `tools/call` whose errors are answers: `(json, is_error, seconds, text_chars)`.
fn call_raw(mcp: &mut Mcp, tool: &str, args: Json) -> Result<(Option<Json>, bool, f64, usize), String> {
    let t0 = Instant::now();
    let params = Json::obj([("name", Json::from(tool)), ("arguments", args)]);
    let result = mcp.request("tools/call", params)?;
    let took = t0.elapsed().as_secs_f64();
    let content = result.get("content").and_then(Json::as_array).unwrap_or(&[]);
    let first = content
        .iter()
        .find(|c| c.get("type").and_then(Json::as_str) == Some("text"))
        .and_then(|c| c.get("text"))
        .and_then(Json::as_str)
        .unwrap_or("");
    let size: usize = content
        .iter()
        .filter_map(|c| c.get("text").and_then(Json::as_str))
        .map(|s| s.chars().count())
        .sum();
    let parsed = if first.is_empty() {
        None
    } else {
        Json::parse(first).ok()
    };
    let is_err = result.get("isError").and_then(Json::as_bool) == Some(true);
    Ok((parsed, is_err, took, size))
}

/// The largest value a property's schema allows (strings and arrays; `None` otherwise).
pub fn schema_max(prop: &Json) -> Option<Json> {
    let types: Vec<&str> = match prop.get("type") {
        Some(Json::Str(s)) => vec![s.as_str()],
        Some(Json::Arr(arr)) => arr.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    };
    if types.contains(&"string") {
        if let Some(max_len) = prop.get("maxLength").and_then(Json::as_u64) {
            return Some(Json::Str("a".repeat(max_len as usize)));
        }
    }
    if types.contains(&"array") {
        if let Some(max_items) = prop.get("maxItems").and_then(Json::as_u64) {
            let n = max_items as usize;
            let item_type = prop
                .get("items")
                .and_then(|i| i.get("type"))
                .and_then(Json::as_str);
            if item_type == Some("string") {
                return Some(Json::arr((0..n).map(|i| Json::Str(format!("x{i}")))));
            }
            return Some(Json::arr((0..n).map(|i| Json::Num(i as f64))));
        }
    }
    None
}

fn fuzz(mcp: &mut Mcp, tools: &[Json], slow: &mut Vec<Json>) -> Result<usize, String> {
    let mut calls = 0usize;
    let long_key = "k".repeat(64);
    for tool in tools {
        let Some(name) = tool.get("name").and_then(Json::as_str) else {
            continue;
        };
        if FUZZ_SKIP.contains(&name) {
            continue;
        }
        let mut cases = vec![(
            Json::obj([(long_key.as_str(), Json::Num(1.0))]),
            "a 64-character argument name".to_owned(),
        )];
        if let Some(props) = tool
            .get("inputSchema")
            .and_then(|s| s.get("properties"))
            .and_then(Json::as_object)
        {
            for (k, p) in props {
                if let Some(v) = schema_max(p) {
                    cases.push((
                        Json::obj([(k.as_str(), v)]),
                        format!("{k} at its maximum"),
                    ));
                }
            }
        }
        for (args, what) in cases {
            let (_, _, took, size) = call_raw(mcp, name, args)?;
            calls += 1;
            if size > 64 * 1024 || took > 5.0 {
                slow.push(Json::obj([
                    ("tool", Json::from(name)),
                    ("case", Json::from(what)),
                    ("s", Json::Num(round3(took))),
                    ("bytes", Json::Num(size as f64)),
                ]));
            }
        }
    }
    Ok(calls)
}

fn stalls(mcp: &mut Mcp) -> Result<Vec<Json>, String> {
    let out = mcp.json(
        "trace_incidents",
        Json::obj([
            ("code", Json::from("engine.stall")),
            ("limit", Json::Num(50.0)),
        ]),
    )?;
    Ok(out
        .get("incidents")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default())
}

/// Classifies stall incidents into `(known, new)` using [`KNOWN`].
pub fn classify_stalls(incidents: Vec<Json>) -> (Vec<Json>, Vec<Json>) {
    let mut known = Vec::new();
    let mut new = Vec::new();
    for s in incidents {
        let key = s.get("key").and_then(Json::as_str).unwrap_or("");
        let peak = s.get("peak_ms").and_then(Json::as_f64);
        let within = match (known_limit(key), peak) {
            (Some(most), Some(p)) => p <= most,
            _ => false,
        };
        if within {
            known.push(s);
        } else {
            new.push(s);
        }
    }
    (known, new)
}

fn attach_incident_details(mcp: &mut Mcp, mut list: Vec<Json>) -> Result<Vec<Json>, String> {
    for item in &mut list {
        if let Some(id) = item.get("id").cloned() {
            let detail = mcp.json("trace_incident", Json::obj([("id", id)]))?;
            let peak = detail.get("peak_ms").cloned().unwrap_or(Json::Null);
            let ev = detail
                .get("evidence")
                .cloned()
                .unwrap_or_else(empty_obj);
            item.set("peak_ms", peak);
            item.set("evidence", ev);
        }
    }
    Ok(list)
}

fn vfx_definition(tracks: usize, keys: usize) -> Json {
    let ts: Vec<Json> = (0..tracks)
        .map(|k| {
            let ks: Vec<Json> = (0..keys)
                .map(|i| {
                    Json::obj([
                        ("t", Json::Num(round3(i as f64 * 0.5))),
                        (
                            "vfx",
                            Json::obj([
                                ("effect", Json::from("fire")),
                                ("params", Json::obj([("rate", Json::Num(1.0))])),
                            ]),
                        ),
                    ])
                })
                .collect();
            Json::obj([
                ("kind", Json::from("vfx")),
                ("name", Json::from(format!("v{k}"))),
                ("target", Json::from(format!("/c0_{k}"))),
                ("keys", Json::Arr(ks)),
            ])
        })
        .collect();
    Json::obj([
        ("schema", Json::from("specula.timeline.v1")),
        ("tracks", Json::Arr(ts)),
    ])
}

fn fat_timeline() -> Json {
    let ts: Vec<Json> = (0..13)
        .map(|k| {
            let ks: Vec<Json> = (0..512)
                .map(|i| {
                    Json::obj([
                        ("t", Json::Num(round3(i as f64 * 1.1))),
                        ("vfx", Json::obj([("effect", Json::from("fire"))])),
                    ])
                })
                .collect();
            Json::obj([
                ("kind", Json::from("vfx")),
                ("name", Json::from(format!("v{k}"))),
                ("target", Json::from(format!("/c0_{k}"))),
                ("keys", Json::Arr(ks)),
            ])
        })
        .collect();
    Json::obj([
        ("schema", Json::from("specula.timeline.v1")),
        ("tracks", Json::Arr(ts)),
    ])
}

fn fill_scratch(dir: &Path, count: usize, payload: &[u8]) -> Result<(), String> {
    for i in 0..count {
        let sub = dir.join(format!("d{}", i / 1000));
        if i % 1000 == 0 {
            std::fs::create_dir_all(&sub).map_err(|e| format!("{}: {e}", sub.display()))?;
        }
        let path = sub.join(format!("f{i}.bin"));
        std::fs::write(&path, payload).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

fn game_ui(exe: &Path, port: u64, out: &Path, tally: &mut Tally<'_>) -> Result<(Json, Vec<Json>), String> {
    if !exe.is_file() {
        tally.cx.say(format!(
            "SKIP the hosted game's UI tools: {} not built (cargo build -p sepulcra-app --release)",
            exe.display()
        ));
        return Ok((
            Json::obj([("skipped", Json::from(exe.to_string_lossy().into_owned()))]),
            Vec::new(),
        ));
    }
    let captures = out.join("game-captures").to_string_lossy().into_owned();
    let saves = out.join("game-saves").to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--strict-budget",
        "--captures",
        &captures,
        "--saves",
        &saves,
        "--",
        "--seed",
        "7",
        "--mute",
    ];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-game.log"), &args, out)?;
    let mut ui_act_results = Vec::new();
    let (state_json, ui_check_ms, found) = {
        let mut m = eng.mcp("budget-game")?;
        m.json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("budget_game")),
                ("role", Json::from("playtester")),
            ]),
        )?;
        m.json("play_control", Json::obj([("speed", Json::Num(4.0))]))?;
        for _ in 0..3 {
            let _ = call_raw(
                &mut m,
                "play_command",
                Json::obj([("action", Json::from("call_wave"))]),
            )?;
            thread::sleep(Duration::from_secs(4));
        }
        let (st, _, _, _) = call_raw(&mut m, "play_state", empty_obj())?;
        let state_json = Json::obj([
            ("tick", st.as_ref().and_then(|s| s.get("tick")).cloned().unwrap_or(Json::Null)),
            ("wave", st.as_ref().and_then(|s| s.get("wave")).cloned().unwrap_or(Json::Null)),
            ("enemies", st.as_ref().and_then(|s| s.get("enemies")).cloned().unwrap_or(Json::Null)),
        ]);
        for _ in 0..4 {
            let (j, err, _, _) = call_raw(
                &mut m,
                "ui_act",
                Json::obj([
                    (
                        "steps",
                        Json::arr([
                            Json::obj([("wait", Json::Num(120.0))]),
                            Json::obj([("wait", Json::Num(40.0))]),
                        ]),
                    ),
                    ("settle", Json::Num(0.0)),
                ]),
            )?;
            let ms = j.as_ref().and_then(|v| v.get("ms")).cloned().unwrap_or(Json::Null);
            let frames = j.as_ref().and_then(|v| v.get("frames")).cloned().unwrap_or(Json::Null);
            let stopped = j.as_ref().and_then(|v| v.get("stopped")).cloned().unwrap_or(Json::Null);
            let e = if err {
                j.as_ref().and_then(|v| v.get("error")).cloned().unwrap_or(Json::Null)
            } else {
                Json::Null
            };
            tally.check(
                !err,
                format!("ui_act at its cap mid-wave answers ({ms} ms, {frames} frames, stopped {stopped})"),
            );
            ui_act_results.push(Json::obj([
                ("ms", ms),
                ("frames", frames),
                ("stopped", stopped),
                ("error", e),
            ]));
        }
        let (j, err, _, _) = call_raw(
            &mut m,
            "ui_check",
            Json::obj([
                ("screens", Json::arr([Json::from("hud"), Json::from("pause"), Json::from("saves")])),
                (
                    "targets",
                    Json::arr([
                        Json::from("deck"),
                        Json::from("1080p"),
                        Json::from("4k"),
                        Json::from("ultrawide"),
                    ]),
                ),
                ("scales", Json::arr([Json::Num(1.0), Json::Num(1.25), Json::Num(1.5), Json::Num(2.0)])),
                ("max_findings", Json::Num(1.0)),
            ]),
        )?;
        let ui_check_ms = j.as_ref().and_then(|v| v.get("ms")).cloned().unwrap_or(Json::Null);
        tally.check(
            !err,
            format!("ui_check's largest call answers ({ui_check_ms} ms over 16 slices)"),
        );
        thread::sleep(Duration::from_secs(2));
        let found_raw = stalls(&mut m)?;
        let found = attach_incident_details(&mut m, found_raw)?;
        m.close();
        (state_json, ui_check_ms, found)
    };
    let (exit_code, _) = eng.stop()?;
    let stall_entries: Vec<Json> = found
        .iter()
        .map(|x| {
            Json::obj([
                ("key", x.get("key").cloned().unwrap_or(Json::Null)),
                ("summary", x.get("summary").cloned().unwrap_or(Json::Null)),
                ("peak_ms", x.get("peak_ms").cloned().unwrap_or(Json::Null)),
            ])
        })
        .collect();
    let res = Json::obj([
        ("ui_act", Json::Arr(ui_act_results)),
        ("state", state_json),
        ("ui_check_16_ms", ui_check_ms),
        ("stalls", Json::Arr(stall_entries)),
        ("exit_code", exit_code.map_or(Json::Null, |c| Json::Num(f64::from(c)))),
    ]);
    tally.cx.say(format!("the game's UI tools mid-wave: {res}"));
    Ok((res, found))
}

fn short_str(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

type MainEngineResult = (Json, Option<i32>, Vec<Json>, Vec<Json>);

fn run_main_engine(
    exe: &Path,
    port: u64,
    out: &Path,
    assets: &Path,
    tally: &mut Tally<'_>,
) -> Result<MainEngineResult, String> {
    let captures = out.join("captures").to_string_lossy().into_owned();
    let worlds = out.join("worlds").to_string_lossy().into_owned();
    let assets_s = assets.to_string_lossy().into_owned();
    let saves = out.join("saves").to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--strict-budget",
        "--lead",
        "budget_lead",
        "--captures",
        &captures,
        "--worlds",
        &worlds,
        "--assets",
        &assets_s,
        "--saves",
        &saves,
    ];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine.log"), &args, &root())?;
    let mut slow = Vec::new();
    let mut heavy_map = Vec::new();
    let (flood_json, all_stalls, known, new) = {
        let mut lead = eng.mcp("budget-lead")?;
        lead.json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("budget_lead")),
                ("role", Json::from("lead")),
            ]),
        )?;
        let tools = lead
            .request("tools/list", empty_obj())?
            .get("tools")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        tally.cx.say(format!("{} tools", tools.len()));

        // 1. Build the 20,000-entity world.
        let per = 1000usize;
        for b in 0..(ENTITIES / per) {
            let ops: Vec<Json> = (0..per)
                .map(|i| {
                    Json::obj([
                        ("op", Json::from("spawn")),
                        ("shape", Json::from("cube")),
                        ("name", Json::from(format!("c{b}_{i}"))),
                        (
                            "position",
                            Json::arr([
                                Json::Num((i % 100) as f64),
                                Json::Num(b as f64),
                                Json::Num((i / 100) as f64),
                            ]),
                        ),
                        ("tags", Json::arr([Json::from("bulk")])),
                    ])
                })
                .collect();
            let (j, err, _, _) = call_raw(&mut lead, "world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
            if err {
                tally.check(false, format!("world_batch {b} spawned ({j:?})"));
                break;
            }
        }
        let mut scope_ops = vec![Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("scope")),
        ])];
        for i in 0..5 {
            scope_ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("cube")),
                ("name", Json::from(format!("k{i}"))),
                ("parent", Json::from("/scope")),
            ]));
        }
        lead.json("world_batch", Json::obj([("ops", Json::Arr(scope_ops))]))?;
        let info = lead.json(
            "engine_info",
            Json::obj([("response_format", Json::from("detailed"))]),
        )?;
        let entities = info.get("entities").and_then(Json::as_u64).unwrap_or(0);
        tally.check(entities >= ENTITIES as u64, format!("{entities} entities in the world"));

        let lease = lead.json(
            "lease_take",
            Json::obj([("kind", Json::from("scratch")), ("lease_s", Json::Num(600.0))]),
        )?;
        let scratch = Path::new(
            text(&lease, "dir").ok_or_else(|| format!("lease_take missing dir: {lease}"))?,
        );
        fill_scratch(scratch, FILES, &[b'x'; 64])?;
        tally.cx.say(format!("scratch lease filled: {FILES} files"));

        let base = stalls(&mut lead)?;
        tally.check(
            base.is_empty(),
            format!("no stalls while the world was built ({})", base.len()),
        );

        // 2. Fuzz with schema maxima.
        let n = fuzz(&mut lead, &tools, &mut slow)?;
        tally.cx.say(format!("fuzz: {n} calls"));
        let preview = Json::arr(slow.iter().take(5).cloned());
        tally.check(
            slow.is_empty(),
            format!("every fuzz answer under 64 KiB and 5 s ({preview})"),
        );

        // 3. Heavy tools at their largest valid arguments.
        let lease_id = lease.get("id").cloned().unwrap_or(Json::Null);
        let mut tracks = 64usize;
        while tracks > 1 && vfx_definition(tracks, 64).to_pretty().len() > 200_000 {
            tracks -= 1;
        }
        let under = vfx_definition(tracks, 64);
        let over = vfx_definition(64, 512);
        let points: Vec<Json> = (0..64)
            .map(|x| {
                Json::arr([
                    Json::Num(x as f64 * 3.0 - 90.0),
                    Json::Num(30.0 + (x % 3) as f64),
                    Json::Num(120.0 - (x % 5) as f64),
                ])
            })
            .collect();
        let rail = Json::obj([
            ("schema", Json::from("specula.timeline.v1")),
            ("duration", Json::Num(600.0)),
            (
                "tracks",
                Json::arr([Json::obj([
                    ("kind", Json::from("camera")),
                    ("name", Json::from("long")),
                    ("rail", Json::obj([("points", Json::Arr(points))])),
                    (
                        "move",
                        Json::arr([
                            Json::obj([("t", Json::Num(0.0)), ("at", Json::Num(0.0))]),
                            Json::obj([
                                ("t", Json::Num(600.0)),
                                ("at", Json::Num(1.0)),
                                ("ease", Json::from("smooth")),
                            ]),
                        ]),
                    ),
                    ("look", Json::obj([("entity", Json::from("/c0_10"))])),
                ])]),
            ),
        ]);
        lead.json(
            "timeline_set",
            Json::obj([("path", Json::from("budget_rail")), ("timeline", rail)]),
        )?;
        let spheres: Vec<Json> = (0..1000)
            .map(|i| {
                Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("sphere")),
                    ("name", Json::from(format!("s{i}"))),
                    (
                        "position",
                        Json::arr([
                            Json::Num((i % 50) as f64),
                            Json::Num(30.0),
                            Json::Num((i / 50) as f64),
                        ]),
                    ),
                ])
            })
            .collect();
        let note_text = Json::obj([("note", Json::Str("n".repeat(1_000_000)))]).to_string();
        let heavy: Vec<(&str, Json)> = vec![
            ("sight_frame", Json::obj([("width", Json::Num(2048.0)), ("height", Json::Num(2048.0))])),
            (
                "sight_orbit",
                Json::obj([
                    ("point", Json::arr([Json::Num(50.0), Json::Num(10.0), Json::Num(5.0)])),
                    ("views", Json::Num(12.0)),
                    ("tile_width", Json::Num(1024.0)),
                    ("tile_height", Json::Num(1024.0)),
                ]),
            ),
            (
                "sight_compare",
                Json::obj([
                    ("action", Json::from("mark")),
                    ("name", Json::from("before")),
                    ("width", Json::Num(2048.0)),
                    ("height", Json::Num(2048.0)),
                ]),
            ),
            (
                "sight_compare",
                Json::obj([("action", Json::from("diff")), ("name", Json::from("before"))]),
            ),
            (
                "world_query",
                Json::obj([("limit", Json::Num(500.0)), ("fields", Json::arr([Json::from("all")]))]),
            ),
            (
                "world_query",
                Json::obj([
                    ("path_prefix", Json::from("/scope")),
                    ("shape", Json::from("cube")),
                    ("limit", Json::Num(10.0)),
                ]),
            ),
            ("world_batch", Json::obj([("ops", Json::Arr(spheres))])),
            ("anim_check", Json::obj([("recipe", Json::from("recipes/shambler.json"))])),
            (
                "anim_filmstrip",
                Json::obj([
                    ("recipe", Json::from("recipes/shambler.json")),
                    ("frames", Json::Num(16.0)),
                    ("tile", Json::Num(256.0)),
                ]),
            ),
            ("world_save", Json::obj([("name", Json::from("budget"))])),
            ("world_hash", Json::obj([("verify", Json::Bool(true))])),
            ("lease_release", Json::obj([("id", lease_id), ("delete", Json::Bool(true))])),
            (
                "project_write",
                Json::obj([
                    ("path", Json::from("assets/ui/zz_budget_note.json")),
                    ("text", Json::Str(note_text)),
                    ("allow_errors", Json::Bool(true)),
                ]),
            ),
            ("timeline_validate", Json::obj([("definition", under)])),
            ("timeline_validate", Json::obj([("definition", over)])),
            (
                "timeline_check",
                Json::obj([
                    ("path", Json::from("budget_rail")),
                    ("rate", Json::Num(120.0)),
                    ("subject", Json::from("/c0_10")),
                ]),
            ),
            (
                "timeline_preview",
                Json::obj([
                    ("path", Json::from("budget_rail")),
                    ("frames", Json::Num(16.0)),
                    ("tile", Json::Num(480.0)),
                ]),
            ),
            ("timeline_get", Json::obj([("limit", Json::Num(200.0))])),
            ("timeline_validate", Json::obj([("path", Json::from("fat"))])),
            (
                "timeline_get",
                Json::obj([("path", Json::from("fat")), ("at", Json::Num(100.0))]),
            ),
        ];
        // Build the creature first (anim tools answer model_building until it is built).
        let _ = call_raw(
            &mut lead,
            "model_build",
            Json::obj([("recipe", Json::from("recipes/shambler.json"))]),
        )?;
        for (tool, args_) in heavy {
            let label = if tool == "sight_compare" {
                format!("{tool}:{}", text(&args_, "action").unwrap_or(""))
            } else if tool.starts_with("timeline_") {
                format!("{tool}:{}", args_.to_string().len())
            } else {
                tool.to_owned()
            };
            let (j, err, took, size) = call_raw(&mut lead, tool, args_)?;
            let err_val = if err {
                j.as_ref().and_then(|v| v.get("error")).cloned().unwrap_or(Json::Null)
            } else {
                Json::Null
            };
            let msg = if err {
                format!(
                    " ERROR {} {}",
                    err_val,
                    short_str(j.as_ref().and_then(|v| text(v, "message")).unwrap_or(""), 200)
                )
            } else {
                String::new()
            };
            tally.cx.say(format!("{tool}: {:.0} ms{msg}", took * 1000.0));
            heavy_map.push((
                label,
                Json::obj([
                    ("s", Json::Num(round3(took))),
                    ("error", err_val),
                    ("bytes", Json::Num(size as f64)),
                ]),
            ));
        }

        // 4. Live probes.
        lead.json(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(600.0))]),
        )?;
        let (j, err, took, _) = call_raw(&mut lead, "desync_trace", empty_obj())?;
        let has_file = j.as_ref().and_then(|v| text(v, "file")).is_some_and(|s| !s.is_empty());
        let bytes = j.as_ref().and_then(|v| v.get("bytes")).cloned().unwrap_or(Json::Null);
        tally.check(
            !err && has_file,
            format!("desync_trace of 600 ticks answers from its worker ({:.0} ms, {bytes} bytes)", took * 1000.0),
        );
        for _ in 0..300 {
            let l = lead.json(
                "lease_take",
                Json::obj([("kind", Json::from("scratch")), ("lease_s", Json::Num(600.0))]),
            )?;
            let id = l.get("id").cloned().unwrap_or(Json::Null);
            lead.json(
                "lease_release",
                Json::obj([("id", id), ("delete", Json::Bool(true))]),
            )?;
        }
        let big = lead.json(
            "lease_take",
            Json::obj([("kind", Json::from("scratch")), ("lease_s", Json::Num(600.0))]),
        )?;
        let bd = Path::new(
            text(&big, "dir").ok_or_else(|| format!("lease_take missing dir: {big}"))?,
        );
        fill_scratch(bd, FILES, b"x")?;
        let big_id = big.get("id").cloned().unwrap_or(Json::Null);
        let (_, err, took, _) = call_raw(
            &mut lead,
            "lease_release",
            Json::obj([("id", big_id), ("delete", Json::Bool(true))]),
        )?;
        tally.check(
            !err && took < 1.0,
            format!("a 20,000-file delete after 300 releases answers at once ({:.0} ms)", took * 1000.0),
        );
        let (_, err, took, _) = call_raw(
            &mut lead,
            "world_save",
            Json::obj([("name", Json::from("budget"))]),
        )?;
        tally.check(
            !err && took < 5.0,
            format!("a world_save right after answers ({:.0} ms)", took * 1000.0),
        );
        let info = lead.json(
            "engine_info",
            Json::obj([("response_format", Json::from("detailed"))]),
        )?;
        let pool = at(&info, "workers.pool").cloned().unwrap_or_else(empty_obj);
        let inline = pool.get("inline").and_then(Json::as_u64);
        tally.check(inline == Some(0), format!("no worker job ran inline ({pool})"));

        // 20 agents looping world_hash {verify: true} while a playtest runs 12 verify steps.
        let stop_at = Instant::now() + Duration::from_secs(12);
        let codes: Arc<Mutex<BTreeMap<String, u64>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let url = url_for(port);
        let mut handles = Vec::new();
        for i in 0..20 {
            let codes = Arc::clone(&codes);
            let url = url.clone();
            handles.push(thread::spawn(move || {
                let Ok(mut m) = Mcp::connect(&url, &format!("flood{i}"), true, Some("all")) else {
                    if let Ok(mut map) = codes.lock() {
                        *map.entry("connect_error".to_owned()).or_insert(0) += 1;
                    }
                    return;
                };
                if m.json("agent_hello", Json::obj([("name", Json::from(format!("flood_{i}")))]))
                    .is_err()
                {
                    if let Ok(mut map) = codes.lock() {
                        *map.entry("hello_error".to_owned()).or_insert(0) += 1;
                    }
                    m.close();
                    return;
                }
                while Instant::now() < stop_at {
                    let code = match m.call_json("world_hash", Json::obj([("verify", Json::Bool(true))])) {
                        Ok((false, _)) => "ok".to_owned(),
                        Ok((true, body)) => text(&body, "error").unwrap_or("error").to_owned(),
                        Err(_) => "transport_error".to_owned(),
                    };
                    if let Ok(mut map) = codes.lock() {
                        *map.entry(code).or_insert(0) += 1;
                    }
                }
                m.close();
            }));
        }
        thread::sleep(Duration::from_secs(1));
        let steps: Vec<Json> = (5..120)
            .step_by(10)
            .map(|t| {
                Json::obj([
                    ("at", Json::Num(t as f64)),
                    ("call", Json::from("world_hash")),
                    ("args", Json::obj([("verify", Json::Bool(true))])),
                ])
            })
            .collect();
        let spec = Json::obj([
            ("name", Json::from("verify_under_load")),
            ("ticks", Json::Num(120.0)),
            ("steps", Json::Arr(steps)),
        ]);
        lead.json(
            "playtest_run",
            Json::obj([("spec", spec), ("wait_s", Json::Num(0.0))]),
        )?;
        let mut rep = empty_obj();
        for _ in 0..120 {
            rep = lead.json("playtest_report", Json::obj([("wait_s", Json::Num(5.0))]))?;
            if text(&rep, "status") != Some("running") {
                break;
            }
        }
        for h in handles {
            let _ = h.join();
        }
        let map = codes.lock().map(|g| g.clone()).unwrap_or_default();
        let total: u64 = map.values().sum();
        let busy = map.get("job_busy").copied().unwrap_or(0);
        let flood_json = Json::obj(map.into_iter().map(|(k, v)| (k, Json::Num(v as f64))));
        let status = text(&rep, "status").unwrap_or("?");
        tally.check(
            status == "passed",
            format!("a playtest's verify steps pass while 20 agents loop verify ({status})"),
        );
        tally.check(
            busy * 20 <= total,
            format!("the looping agents are served ({flood_json})"),
        );

        thread::sleep(Duration::from_secs(2));
        let found_raw = stalls(&mut lead)?;
        let detailed_stalls = attach_incident_details(&mut lead, found_raw)?;
        let (known, new) = classify_stalls(detailed_stalls.clone());
        for s in &new {
            let key = text(s, "key").unwrap_or("?");
            let ev = s.get("evidence");
            let zone = ev.and_then(|e| e.get("zone")).map(Json::to_string).unwrap_or_default();
            let args_s = short_str(
                &ev.and_then(|e| e.get("args")).map(Json::to_string).unwrap_or_default(),
                120,
            );
            tally.cx.say(format!(
                "STALL NEW   x{}: {} (peak {} ms, known at most {:?}; zone {zone}, args {args_s})",
                s.get("count").map(Json::to_string).unwrap_or_default(),
                text(s, "summary").unwrap_or("?"),
                s.get("peak_ms").map(Json::to_string).unwrap_or_default(),
                known_limit(key),
            ));
        }
        for s in &known {
            let key = text(s, "key").unwrap_or("?");
            tally.cx.say(format!(
                "STALL KNOWN x{}: {} (peak {} ms, at most {:?}; follow-up lane)",
                s.get("count").map(Json::to_string).unwrap_or_default(),
                text(s, "summary").unwrap_or("?"),
                s.get("peak_ms").map(Json::to_string).unwrap_or_default(),
                known_limit(key),
            ));
        }
        tally.check(
            new.is_empty() && (KNOWN_OK || known.is_empty()),
            format!("no engine-thread stall past its budget ({} new, {} known)", new.len(), known.len()),
        );
        lead.close();
        (flood_json, detailed_stalls, known, new)
    };
    let (exit_code, _) = eng.stop()?;
    let summary = Json::obj([
        ("stalls", Json::Arr(all_stalls)),
        ("slow", Json::Arr(slow)),
        ("heavy", Json::Obj(heavy_map)),
        ("flood", flood_json),
        (
            "stalls_known",
            Json::arr(known.iter().map(|s| s.get("key").cloned().unwrap_or(Json::Null))),
        ),
        (
            "stalls_new",
            Json::arr(new.iter().map(|s| s.get("key").cloned().unwrap_or(Json::Null))),
        ),
        ("exit_code", exit_code.map_or(Json::Null, |c| Json::Num(f64::from(c)))),
    ]);
    Ok((summary, exit_code, known, new))
}

pub fn budget_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build -p specula", exe.display()));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = out.join("assets");
    copy_tree(&root().join("games").join("sepulcra").join("assets"), &assets)?;
    let timelines = assets.join("timelines");
    std::fs::create_dir_all(&timelines).map_err(|e| format!("{}: {e}", timelines.display()))?;
    let fat_path = timelines.join("fat.json");
    std::fs::write(&fat_path, fat_timeline().to_string())
        .map_err(|e| format!("{}: {e}", fat_path.display()))?;

    let port = cx.port;
    let mut tally = Tally::new(cx);
    tally.cx.say(format!("budget check: {} on port {port}", exe.display()));
    let (mut summary, exit_code, _known, new) = run_main_engine(&exe, port, &out, &assets, &mut tally)?;

    // A strict run with stalls exits non-zero: with --known-ok, only when they include new ones.
    let clean = exit_code == Some(0) || (KNOWN_OK && new.is_empty());
    let why = if exit_code == Some(0) {
        ""
    } else if clean {
        ", from known stalls only"
    } else {
        ", new stalls"
    };
    tally.check(
        clean,
        format!("the strict run exits as expected (exit code {exit_code:?}{why})"),
    );

    // 5. Hosted game's UI tools mid-wave on a second strict-budget engine.
    let game_exe = exe_path("sepulcra", true);
    let (game_res, game_stalls) = game_ui(&game_exe, port + 1, &out, &mut tally)?;
    if game_res.get("skipped").is_none() {
        for s in &game_stalls {
            let zone = s
                .get("evidence")
                .and_then(|e| e.get("zone"))
                .map(Json::to_string)
                .unwrap_or_default();
            tally.cx.say(format!(
                "STALL NEW   x{}: {} (peak {} ms; zone {zone})",
                s.get("count").map(Json::to_string).unwrap_or_default(),
                text(s, "summary").unwrap_or("?"),
                s.get("peak_ms").map(Json::to_string).unwrap_or_default(),
            ));
        }
        tally.check(
            game_stalls.is_empty(),
            format!("no engine-thread stall in the game's UI tools mid-wave ({})", game_stalls.len()),
        );
        let game_exit = game_res.get("exit_code").and_then(Json::as_i64);
        tally.check(
            game_exit == Some(0),
            format!("the game's strict run exits cleanly (exit code {game_exit:?})"),
        );
    }
    summary.set("game_ui", game_res);
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.finish("budget_check: PASS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_max_generates_strings_and_arrays() {
        let s = Json::obj([("type", Json::from("string")), ("maxLength", Json::Num(5.0))]);
        assert_eq!(schema_max(&s), Some(Json::from("aaaaa")));

        let a = Json::obj([
            ("type", Json::arr([Json::from("array"), Json::from("null")])),
            ("maxItems", Json::Num(3.0)),
            ("items", Json::obj([("type", Json::from("string"))])),
        ]);
        assert_eq!(
            schema_max(&a),
            Some(Json::arr([Json::from("x0"), Json::from("x1"), Json::from("x2")]))
        );

        let nums = Json::obj([
            ("type", Json::from("array")),
            ("maxItems", Json::Num(3.0)),
            ("items", Json::obj([("type", Json::from("integer"))])),
        ]);
        assert_eq!(
            schema_max(&nums),
            Some(Json::arr([Json::Num(0.0), Json::Num(1.0), Json::Num(2.0)]))
        );

        let other = Json::obj([("type", Json::from("boolean"))]);
        assert_eq!(schema_max(&other), None);
    }

    #[test]
    fn classifies_known_and_new_stalls_strictly() {
        let incidents = vec![
            Json::obj([("key", Json::from("sight_frame")), ("peak_ms", Json::Num(75.0))]),
            Json::obj([("key", Json::from("sight_frame")), ("peak_ms", Json::Num(85.0))]),
            Json::obj([("key", Json::from("world_save")), ("peak_ms", Json::Num(40.0))]),
            Json::obj([("key", Json::from("ui_frame")), ("peak_ms", Json::Null)]),
        ];
        let (known, new) = classify_stalls(incidents);
        assert_eq!(known.len(), 1);
        assert_eq!(text(&known[0], "key"), Some("sight_frame"));
        assert_eq!(known[0].get("peak_ms").and_then(Json::as_f64), Some(75.0));
        assert_eq!(new.len(), 3);
    }

    #[test]
    fn fat_timeline_has_expected_shape() {
        let fat = fat_timeline();
        assert_eq!(text(&fat, "schema"), Some("specula.timeline.v1"));
        let tracks = fat.get("tracks").and_then(Json::as_array).unwrap();
        assert_eq!(tracks.len(), 13);
        let keys = tracks[0].get("keys").and_then(Json::as_array).unwrap();
        assert_eq!(keys.len(), 512);
    }
}
