//! `save_roundtrip_check`: save games end to end (`docs/design/SAVES.md`), ported from
//! `scripts/save_check.py`.
//!
//! Engine A (Sepulcra, seed 7) spawns physics crates, a 6-link swinging chain, a limp ragdoll
//! shambler, a slab navmesh with 3 walkers and a patrolling guard, loads `ambulo`, starts a live
//! Lex run, saves `"proof"` at tick 600, runs 900 more ticks and exports a desync trace.
//! Engine B loads `"proof"`, verifies every hash and subsystem matches across all 900 ticks via
//! `desync_compare`, exercises the Save / Load pause UI + wave autosave, refuses decompression
//! and game-section bombs off the engine thread, runs 8 concurrent inspections, and verifies
//! loads are refused while a playtest runs.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use specula_core::checksum::crc32;
use specula_core::deflate::{zlib_compress, zlib_decompress, Level};
use specula_core::Json;

use super::mcp::{exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const SAVE_AT: u64 = 600;
const RUN_TICKS: u64 = 900;
/// Bounded per-call step batch matching `specula::game::STEPS_AT_MOST` (`8 * 64 = 512`), plus
/// explicit draining if the engine ever returns `queued > 0`.
const STEP_BATCH: u64 = 512;
const CHAIN: usize = 6;
const STRESS: usize = 10_000;

fn step_ticks(m: &mut Mcp, mut n: u64) -> Result<(), String> {
    while n > 0 {
        let k = n.min(STEP_BATCH);
        let ans = m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(k as f64))]))?;
        let queued = ans.get("queued").and_then(Json::as_u64).unwrap_or(0);
        if queued > 0 {
            let cur = ans.get("tick").and_then(Json::as_u64).unwrap_or(0);
            let target = cur + queued;
            let reached = wait_for(Duration::from_secs(120), || {
                let info = m.json("time_control", Json::obj([("action", Json::from("info"))]))?;
                let now = info.get("tick").and_then(Json::as_u64).unwrap_or(0);
                Ok((now >= target).then_some(now))
            })?;
            if reached.is_none() {
                return Err(format!("time_control step did not reach tick {target} within 120 s"));
            }
        }
        n -= k;
    }
    Ok(())
}

fn save_has_subsystem(saved: &Json, name: &str) -> bool {
    saved
        .get("subsystems")
        .and_then(Json::as_object)
        .is_some_and(|obj| obj.iter().any(|(k, v)| k == name && v.as_str().is_some_and(|s| !s.is_empty())))
}

fn save_has_section(saved: &Json, name: &str) -> bool {
    saved
        .get("sections")
        .and_then(Json::as_object)
        .is_some_and(|obj| obj.iter().any(|(k, v)| k == name && v.as_u64().is_some_and(|n| n > 0)))
}

fn wait_for<T>(timeout: Duration, mut probe: impl FnMut() -> Result<Option<T>, String>) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = probe()? {
            return Ok(Some(v));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(None)
}

fn share_file(m: &mut Mcp, src: &Path) -> Result<String, String> {
    let info = m.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?;
    let caps = Path::new(text(&info, "captures").ok_or("engine_info missing captures")?).to_path_buf();
    std::fs::create_dir_all(&caps).map_err(|e| format!("{}: {e}", caps.display()))?;
    let file_name = src.file_name().ok_or("trace path has no file name")?.to_string_lossy();
    let dst_name = if src.parent() == Some(caps.as_path()) {
        file_name.into_owned()
    } else {
        let n = format!("shared_{file_name}");
        std::fs::copy(src, caps.join(&n)).map_err(|e| format!("copy trace: {e}"))?;
        n
    };
    Ok(dst_name)
}

/// Builds a small `SPECSAVE` whose single zlib `world` section inflates to `mib` MiB of zeros.
pub fn write_bomb(path: &Path, mib: usize) -> Result<usize, String> {
    let data = vec![0u8; mib << 20];
    let comp = zlib_compress(&data, Level::Default);
    let hdr = Json::obj([
        ("format", Json::from("specula.save")),
        ("game", Json::from("sepulcra")),
        ("tick", Json::Num(0.0)),
        ("tick_hz", Json::Num(30.0)),
        (
            "sections",
            Json::arr([Json::obj([
                ("name", Json::from("world")),
                ("codec", Json::from("zlib")),
                ("bytes", Json::Num(data.len() as f64)),
                ("stored", Json::Num(comp.len() as f64)),
                ("crc32", Json::from(format!("{:08x}", crc32(&data)).as_str())),
            ])]),
        ),
    ]);
    let hdr_bytes = hdr.to_string().into_bytes();
    let mut out = Vec::with_capacity(16 + hdr_bytes.len() + comp.len() + 4);
    out.extend_from_slice(b"SPECSAVE");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(hdr_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&hdr_bytes);
    out.extend_from_slice(&comp);
    let sum = crc32(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    std::fs::write(path, &out).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(out.len())
}

/// One decoded section of a `SPECSAVE` archive: `(name, raw_bytes)`.
pub type SaveSection = (String, Vec<u8>);

/// Reads `(version, header_json, sections)` from a `SPECSAVE` buffer.
pub fn sections_of(bytes: &[u8]) -> Result<(u32, Json, Vec<SaveSection>), String> {
    if bytes.len() < 16 || &bytes[0..8] != b"SPECSAVE" {
        return Err("not a SPECSAVE file".to_owned());
    }
    let ver = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let hl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let hdr_str = std::str::from_utf8(bytes.get(16..16 + hl).ok_or("truncated header")?)
        .map_err(|e| format!("header utf8: {e}"))?;
    let hdr = Json::parse(hdr_str).map_err(|e| format!("header json: {e}"))?;
    let mut pos = 16 + hl;
    let mut secs = Vec::new();
    for s in hdr.get("sections").and_then(Json::as_array).unwrap_or(&[]) {
        let name = text(s, "name").unwrap_or("").to_owned();
        let codec = text(s, "codec").unwrap_or("");
        let stored = s.get("stored").and_then(Json::as_u64).unwrap_or(0) as usize;
        let raw = bytes.get(pos..pos + stored).ok_or("truncated section")?;
        pos += stored;
        let decoded = if codec == "zlib" {
            zlib_decompress(raw).map_err(|e| format!("inflate {name}: {e:?}"))?
        } else {
            raw.to_vec()
        };
        secs.push((name, decoded));
    }
    Ok((ver, hdr, secs))
}

/// Builds a compressed `SPECSAVE` from `(version, header, sections)` with valid checksums.
pub fn build_save(ver: u32, mut hdr: Json, secs: &[SaveSection]) -> Vec<u8> {
    let mut table = Vec::new();
    let mut body = Vec::new();
    for (name, data) in secs {
        let st = zlib_compress(data, Level::Default);
        table.push(Json::obj([
            ("name", Json::from(name.as_str())),
            ("codec", Json::from("zlib")),
            ("bytes", Json::Num(data.len() as f64)),
            ("stored", Json::Num(st.len() as f64)),
            ("crc32", Json::from(format!("{:08x}", crc32(data)).as_str())),
        ]));
        body.extend_from_slice(&st);
    }
    hdr.set("sections", Json::Arr(table));
    let t = hdr.to_string().into_bytes();
    let mut out = Vec::with_capacity(16 + t.len() + body.len() + 4);
    out.extend_from_slice(b"SPECSAVE");
    out.extend_from_slice(&ver.to_le_bytes());
    out.extend_from_slice(&(t.len() as u32).to_le_bytes());
    out.extend_from_slice(&t);
    out.extend_from_slice(&body);
    let sum = crc32(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    out
}

/// Rewrites `src` save with a `mib` MiB JSON recording inside its `game` section.
fn write_game_bomb(src: &Path, dst: &Path, mib: usize) -> Result<usize, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let (ver, hdr, mut secs) = sections_of(&bytes)?;
    let (_, g) = secs.iter_mut().find(|(n, _)| n == "game").ok_or("save missing game section")?;
    let sl = u32::from_le_bytes(g.get(4..8).ok_or("short game section")?.try_into().unwrap()) as usize;
    let at_ = 8 + sl;
    let rl = u32::from_le_bytes(g.get(at_..at_ + 4).ok_or("short recording length")?.try_into().unwrap()) as usize;
    let mut rec = Vec::with_capacity((mib << 20) + 16);
    rec.extend_from_slice(br#"{"x":["#);
    for _ in 0..((mib << 20) >> 1) {
        rec.extend_from_slice(b"0,");
    }
    rec.extend_from_slice(b"0]}");
    let mut g2 = Vec::with_capacity(at_ + 4 + rec.len() + g.len());
    g2.extend_from_slice(&g[..at_]);
    g2.extend_from_slice(&(rec.len() as u32).to_le_bytes());
    g2.extend_from_slice(&rec);
    g2.extend_from_slice(&g[at_ + 4 + rl..]);
    *g = g2;
    let built = build_save(ver, hdr, &secs);
    std::fs::write(dst, &built).map_err(|e| format!("{}: {e}", dst.display()))?;
    Ok(built.len())
}

pub fn start_live(m: &mut Mcp) -> Result<(), String> {
    m.json("lex_import", Json::obj([("set", Json::from("save_live")), ("document", live_set())]))?;
    m.json(
        "lex_live",
        Json::obj([
            ("action", Json::from("start")),
            ("set", Json::from("save_live")),
            ("seed", Json::Num(3.0)),
            ("input", Json::from("controls")),
            (
                "present",
                Json::arr([
                    Json::obj([
                        ("tags", Json::arr([Json::from("enemy")])),
                        ("spawn", Json::obj([("shape", Json::from("sphere")), ("scale", Json::arr([0.4, 0.4, 0.4].into_iter().map(Json::Num)))])),
                    ]),
                    Json::obj([
                        ("tags", Json::arr([Json::from("tower")])),
                        ("spawn", Json::obj([("shape", Json::from("cube"))])),
                    ]),
                ]),
            ),
        ]),
    )?;
    m.json(
        "lex_live",
        Json::obj([
            ("action", Json::from("command")),
            ("set", Json::from("save_live")),
            ("command", Json::from("build")),
            ("args", Json::obj([("at", Json::from("a"))])),
        ]),
    )?;
    Ok(())
}

fn live_set() -> Json {
    Json::parse(
        r#"{"lex":1,"name":"save_live","tick_hz":30,"items":{
          "gold":{"kind":"resource","start":20},
          "lane":{"kind":"path","points":[[300,0,0],[330,0,0]]},
          "spots":{"kind":"sites","points":{"a":[310,0,4],"b":[320,0,4]}},
          "walker":{"kind":"archetype","tags":["enemy"],"attributes":{"hp":"40pt"},"behaviours":[{"type":"health","attribute":"hp"},{"type":"follow_path","path":"@spawn","speed":"1m/s","on_arrive":[{"despawn":"self"}]}]},
          "tower":{"kind":"archetype","tags":["tower"],"behaviours":[{"type":"attack","targets":["enemy"],"range":"8m","cooldown":"0.5s","delivery":"pulse","payload":[{"damage":"3pt"}]}]},
          "build":{"kind":"command","args":{"at":"site"},"cost":{"gold":5},"do":[{"spawn":"tower","at":"arg.at"}]},
          "tithe":{"kind":"timer","every":"1s","do":[{"add":"gold","amount":"rand(loot, 0, 2)"}]},
          "waves":{"kind":"waves","waves":[{"groups":[{"archetype":"walker","count":60,"at":["lane"],"every":"0.5s"}]}]},
          "controls":{"kind":"data","value":{"actions":{"format":"specula.input.v1","actions":[{"name":"build","kind":"button","bindings":["Key.B"]}]},"bindings":[{"action":"build","command":"build","args":{"at":"b"}}]}}
        }}"#,
    )
    .expect("valid LIVE_SET JSON")
}

fn spawn_crates_and_chain(m: &mut Mcp) -> Result<(), String> {
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("crates")),
            ("position", Json::arr([70.0, 0.0, 0.0].into_iter().map(Json::Num))),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("parent", Json::from("/crates")),
            ("name", Json::from("floor")),
            ("position", Json::arr([0.0, -0.5, 0.0].into_iter().map(Json::Num))),
            ("scale", Json::arr([40.0, 1.0, 40.0].into_iter().map(Json::Num))),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
    ];
    for i in 0..24usize {
        let is_sphere = i.is_multiple_of(4);
        let collider = if is_sphere {
            Json::obj([("shape", Json::from("sphere")), ("radius", Json::Num(0.5))])
        } else {
            Json::obj([("shape", Json::from("box"))])
        };
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from(if is_sphere { "sphere" } else { "cube" })),
            ("parent", Json::from("/crates")),
            ("name", Json::from(format!("c{i}").as_str())),
            (
                "position",
                Json::arr([
                    (i % 4) as f64 * 0.8 - 1.2,
                    0.6 + (i / 4) as f64 * 1.15,
                    (i % 3) as f64 * 0.35 - 0.35,
                ].into_iter().map(Json::Num)),
            ),
            (
                "rotation_deg",
                Json::arr([0.0, (i * 13) as f64, 4.0].into_iter().map(Json::Num)),
            ),
            ("collider", collider),
            ("body", Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num((2 + i) as f64))])),
        ]));
    }
    m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;

    let links: Vec<Json> = (0..CHAIN)
        .map(|i| {
            Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("cube")),
                ("parent", Json::from("/crates")),
                ("name", Json::from(format!("l{i}").as_str())),
                (
                    "position",
                    Json::arr([10.0 + 0.5 * i as f64 + 0.25, 6.0, -8.0].into_iter().map(Json::Num)),
                ),
                ("scale", Json::arr([0.5, 0.1, 0.1].into_iter().map(Json::Num))),
                ("collider", Json::obj([("shape", Json::from("box"))])),
                ("body", Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(1.0))])),
            ])
        })
        .collect();
    m.json("world_batch", Json::obj([("ops", Json::Arr(links))]))?;
    m.json(
        "physics_joint",
        Json::obj([
            ("kind", Json::from("ball")),
            ("a", Json::Null),
            ("b", Json::from("/crates/l0")),
            ("anchor", Json::arr([80.0, 6.0, -8.0].into_iter().map(Json::Num))),
        ]),
    )?;
    for i in 1..CHAIN {
        m.json(
            "physics_joint",
            Json::obj([
                ("kind", Json::from("hinge")),
                ("a", Json::from(format!("/crates/l{}", i - 1).as_str())),
                ("b", Json::from(format!("/crates/l{i}").as_str())),
                ("anchor", Json::arr([80.0 + 0.5 * i as f64, 6.0, -8.0].into_iter().map(Json::Num))),
                ("axis", Json::arr([0.0, 0.0, 1.0].into_iter().map(Json::Num))),
                ("limit", Json::arr([-60.0, 60.0].into_iter().map(Json::Num))),
            ]),
        )?;
    }
    Ok(())
}

fn spawn_navigation(m: &mut Mcp) -> Result<(), String> {
    let q = m.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/slab")),
            ("fields", Json::arr([Json::from("path"), Json::from("props")])),
            ("limit", Json::Num(1.0)),
        ]),
    )?;
    let cell = at(&q, "items.0.props.cell_m").and_then(Json::as_f64).ok_or("slab missing cell_m")?;
    let half = cell * 10.0;
    let centre = |c: f64, r: f64, y: f64| {
        Json::arr([-half + (c + 0.5) * cell, y, -half + (r + 0.5) * cell].into_iter().map(Json::Num))
    };
    m.json(
        "nav_build",
        Json::obj([
            ("name", Json::from("slab")),
            ("sources", Json::obj([("under", Json::from("/slab"))])),
        ]),
    )?;
    for _ in 0..600 {
        let info = m.json("nav_info", Json::obj([("mesh", Json::from("slab"))]))?;
        let ready = info
            .get("navmeshes")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|n| text(n, "path") == Some("/nav/slab")))
            .is_some_and(|n| {
                n.get("ready").and_then(Json::as_bool) == Some(true)
                    && n.get("dirty_tiles").and_then(Json::as_u64) == Some(0)
            });
        if ready {
            break;
        }
        m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(5.0))]))?;
    }
    let mut ops = Vec::new();
    for (i, (c, r)) in [(4.0, 19.0), (9.0, 19.0), (15.0, 19.0)].into_iter().enumerate() {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("name", Json::from(format!("walker{i}").as_str())),
            ("position", centre(c, r, 0.6)),
            ("scale", Json::arr([0.4, 0.8, 0.4].into_iter().map(Json::Num))),
            (
                "props",
                Json::obj([(
                    "nav_agent",
                    Json::obj([
                        ("mesh", Json::from("slab")),
                        ("speed", Json::Num(1.2 + 0.3 * i as f64)),
                        ("goal", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num))),
                    ]),
                )]),
            ),
        ]));
    }
    ops.push(Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("cube")),
        ("name", Json::from("guard")),
        ("position", centre(9.0, 18.0, 0.6)),
        ("scale", Json::arr([0.5, 1.0, 0.5].into_iter().map(Json::Num))),
        (
            "props",
            Json::obj([
                (
                    "nav_agent",
                    Json::obj([("mesh", Json::from("slab")), ("speed", Json::Num(2.0))]),
                ),
                (
                    "mind",
                    Json::obj([(
                        "def",
                        Json::obj([
                            ("do", Json::from("patrol")),
                            ("points", Json::arr([centre(4.0, 19.0, 0.0), centre(15.0, 19.0, 0.0), centre(9.0, 12.0, 0.0)])),
                        ]),
                    )]),
                ),
            ]),
        ),
    ]));
    m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    Ok(())
}

fn spawn_stress(m: &mut Mcp, n: usize) -> Result<(), String> {
    let mut made = 0usize;
    let mut g = 0usize;
    while made < n {
        let mut ops = vec![Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from(format!("stress_{g}").as_str())),
        ])];
        for i in 0..999.min(n - made) {
            let k = made + i;
            ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("cube")),
                ("parent", Json::from(format!("/stress_{g}").as_str())),
                ("name", Json::from(format!("s{k}").as_str())),
                (
                    "position",
                    Json::arr([200.0 + (k % 100) as f64 * 1.5, 0.0, (k / 100) as f64 * 1.5].into_iter().map(Json::Num)),
                ),
                ("color", Json::from("#808890")),
            ]));
        }
        made += ops.len() - 1;
        m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        g += 1;
    }
    Ok(())
}

fn wait_slot(b: &mut Mcp, name: &str, want: bool) -> Result<Option<Json>, String> {
    wait_for(Duration::from_secs(10), || {
        let listed = b.json("save_list", Json::obj([] as [(&str, Json); 0]))?;
        let found = listed
            .get("saves")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|s| text(s, "name") == Some(name)))
            .cloned();
        if want {
            Ok(found.filter(|s| s.get("writing").and_then(Json::as_bool) != Some(true)))
        } else {
            Ok(found.is_none().then_some(Json::obj([("gone", Json::Bool(true))])))
        }
    })
}

pub fn save_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build --release -p sepulcra-app", exe.display()));
    }
    let out = cx.out.clone();
    if out.exists() {
        remove_tree(&out)?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let cap_a = out.join("cap-a").to_string_lossy().into_owned();
    let cap_b = out.join("cap-b").to_string_lossy().into_owned();
    let world_a = out.join("worlds-a").to_string_lossy().into_owned();
    let world_b = out.join("worlds-b").to_string_lossy().into_owned();
    let (pa, pb) = (cx.port, cx.port + 1);
    let mut t = Tally::new(cx);

    // ---- Engine A ----
    let (tick, rag_a, live_a, live_after_a, trace_a_file) = {
        let mut eng_a = ProcEngine::start(
            &exe,
            pa,
            &out.join("a.log"),
            &[
                "--saves", &saves_s, "--headless", "--adapter", "integrated",
                "--captures", &cap_a, "--worlds", &world_a, "--lead", "save-lead",
                "--", "--seed", "7",
            ],
            &root(),
        )?;
        let res = {
            let mut a = eng_a.mcp("save-check-a")?;
            a.hello("saver", "builder", None)?;
            a.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
            a.json("play_new", Json::obj([("seed", Json::Num(7.0)), ("layout", Json::from("centre"))]))?;
            spawn_crates_and_chain(&mut a)?;
            a.json("model_build", Json::obj([("recipe", Json::from("recipes/shambler.json"))]))?;
            a.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("recipe", Json::from("recipes/shambler.json")),
                    ("parent", Json::from("/crates")),
                    ("name", Json::from("sh")),
                    ("position", Json::arr([3.0, 0.0, 3.0].into_iter().map(Json::Num))),
                    (
                        "anim",
                        Json::obj([
                            ("graph", Json::from("creature")),
                            ("params", Json::obj([("act", Json::from("move")), ("speed", Json::Num(0.9))])),
                        ]),
                    ),
                ]),
            )?;
            spawn_navigation(&mut a)?;
            let mut ml = eng_a.mcp("save-check-lead")?;
            ml.hello("save-lead", "lead", None)?;
            ml.json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
            ml.close();

            start_live(&mut a)?;
            a.json(
                "logic_input",
                Json::obj([
                    ("module", Json::from("ambulo")),
                    ("actions", Json::obj([("move", Json::arr([Json::Num(1.0), Json::Num(0.3)]))])),
                    ("ticks", Json::Num((SAVE_AT + RUN_TICKS) as f64)),
                ]),
            )?;
            step_ticks(&mut a, SAVE_AT / 4)?;
            a.json(
                "lex_live",
                Json::obj([
                    ("action", Json::from("input")),
                    ("set", Json::from("save_live")),
                    ("actions", Json::obj([("build", Json::Bool(true))])),
                    ("ticks", Json::Num(1.0)),
                ]),
            )?;
            step_ticks(&mut a, SAVE_AT / 2 - SAVE_AT / 4)?;
            a.json("play_command", Json::obj([("action", Json::from("call_wave"))]))?;
            a.json(
                "logic_input",
                Json::obj([
                    ("module", Json::from("ambulo")),
                    ("actions", Json::obj([("jump", Json::Bool(true))])),
                    ("ticks", Json::Num(2.0)),
                ]),
            )?;
            step_ticks(&mut a, SAVE_AT - SAVE_AT / 2 - 8)?;
            a.json(
                "physics_impulse",
                Json::obj([
                    ("path", Json::from(format!("/crates/l{}", CHAIN - 1).as_str())),
                    ("impulse", Json::arr([0.0, 2.0, 3.0].into_iter().map(Json::Num))),
                ]),
            )?;
            a.json(
                "ragdoll_set",
                Json::obj([
                    ("path", Json::from("/crates/sh")),
                    ("mode", Json::from("limp")),
                    (
                        "hit",
                        Json::obj([
                            ("bone", Json::from("chest")),
                            ("impulse", Json::arr([0.0, 12.0, -80.0].into_iter().map(Json::Num))),
                        ]),
                    ),
                ]),
            )?;
            step_ticks(&mut a, 8)?;
            let tick = a
                .json("time_control", Json::obj([("action", Json::from("info"))]))?
                .get("tick")
                .and_then(Json::as_u64)
                .unwrap_or(0);
            let joints_a = a.json("physics_joints", Json::obj([("limit", Json::Num(50.0))]))?;
            let moved = joints_a
                .get("joints")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|j| j.get("made_by").is_some() && j.to_string().contains("/crates/l"))
                        .count()
                })
                .unwrap_or(0);
            t.check(moved == CHAIN, format!("chain's {CHAIN} joints are in the save ({moved})"));
            let rag_a = a.json("ragdoll_info", Json::obj([("path", Json::from("/crates/sh")), ("checks", Json::Bool(false))]))?;
            t.check(
                rag_a.get("active").and_then(Json::as_bool) == Some(true)
                    && rag_a.get("cosmetic").and_then(Json::as_bool) != Some(true),
                "shambler is a live, saved ragdoll at save time",
            );
            let saved = a.json(
                "save_write",
                Json::obj([("name", Json::from("proof")), ("label", Json::from("save_check"))]),
            )?;
            t.check(saved.get("tick").and_then(Json::as_u64) == Some(tick), "save is at the current tick");
            for name in ["sim", "physics", "logic", "nav", "lex_live"] {
                t.check(save_has_subsystem(&saved, name), format!("save covers subsystem {name}"));
            }
            t.check(save_has_section(&saved, "nav"), "save has a nav section");
            let live_a = at(&a.json("lex_live", Json::obj([("action", Json::from("status")), ("set", Json::from("save_live"))]))?, "runs.0")
                .cloned()
                .unwrap_or(Json::Null);
            t.check(
                live_a.get("commands").and_then(Json::as_u64) == Some(2)
                    && live_a.get("shown").and_then(Json::as_u64).unwrap_or(0) > 0,
                "live Lex run commanded twice and showing entities",
            );
            step_ticks(&mut a, RUN_TICKS)?;
            let trace_a = a.json(
                "desync_trace",
                Json::obj([
                    ("from_tick", Json::Num((tick + 1) as f64)),
                    ("to_tick", Json::Num((tick + RUN_TICKS) as f64)),
                ]),
            )?;
            let live_after_a = at(&a.json("lex_live", Json::obj([("action", Json::from("status")), ("set", Json::from("save_live"))]))?, "runs.0")
                .cloned()
                .unwrap_or(Json::Null);
            let trace_a_file = text(&trace_a, "file").ok_or("trace_a missing file")?.to_owned();
            if STRESS > 0 {
                spawn_stress(&mut a, STRESS)?;
                let _ = a.json(
                    "save_write",
                    Json::obj([("name", Json::from("stress")), ("label", Json::from("stress"))]),
                )?;
            }
            a.close();
            (tick, rag_a, live_a, live_after_a, trace_a_file)
        };
        let _ = eng_a.stop()?;
        res
    };

    // ---- Engine B ----
    let mut eng_b = ProcEngine::start(
        &exe,
        pb,
        &out.join("b.log"),
        &[
            "--saves", &saves_s, "--headless", "--adapter", "integrated",
            "--captures", &cap_b, "--worlds", &world_b, "--lead", "loader",
            "--", "--seed", "99",
        ],
        &root(),
    )?;
    {
        let mut b = eng_b.mcp("save-check-b")?;
        b.hello("loader", "lead", None)?;
        b.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
        b.json("logic_build", Json::obj([("path", Json::from("games/ambulo"))]))?;
        let loaded = b.json("save_read", Json::obj([("name", Json::from("proof")), ("force", Json::Bool(true))]))?;
        t.check(loaded.get("match").and_then(Json::as_bool) == Some(true), "every saved hash matches on load");
        t.check(
            loaded.get("notes").and_then(Json::as_array).is_none_or(<[Json]>::is_empty),
            "no notes on load",
        );
        let b_tick = b
            .json("time_control", Json::obj([("action", Json::from("info"))]))?
            .get("tick")
            .and_then(Json::as_u64);
        t.check(b_tick == Some(tick), "clock restored to save tick");
        let rag_b = b.json("ragdoll_info", Json::obj([("path", Json::from("/crates/sh")), ("checks", Json::Bool(false))]))?;
        t.check(
            rag_b.get("active").and_then(Json::as_bool) == Some(true)
                && rag_b.get("started_tick") == rag_a.get("started_tick")
                && rag_b.get("parts") == rag_a.get("parts"),
            "shambler ragdoll restored mid-fall with matching parts",
        );
        let nav_ok = loaded.get("subsystems").and_then(Json::as_array).is_some_and(|arr| {
            arr.iter()
                .find(|s| text(s, "name") == Some("nav"))
                .is_some_and(|s| {
                    s.get("pending").and_then(Json::as_bool) == Some(true)
                        || s.get("match").and_then(Json::as_bool) == Some(true)
                })
        });
        t.check(nav_ok, "nav restored or pending navmesh build");
        let live_b = at(&b.json("lex_live", Json::obj([("action", Json::from("status")), ("set", Json::from("save_live"))]))?, "runs.0")
            .cloned()
            .unwrap_or(Json::Null);
        t.check(
            ["tick", "hash", "commands", "shown"].iter().all(|k| live_b.get(k) == live_a.get(k)),
            "live Lex run restored bit-identically",
        );
        step_ticks(&mut b, RUN_TICKS)?;
        let restored = b.json("nav_info", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            at(&restored, "last_restore.restored").and_then(Json::as_bool) == Some(true),
            "navigation restored with saved hash",
        );
        let trace_b = b.json(
            "desync_trace",
            Json::obj([
                ("from_tick", Json::Num((tick + 1) as f64)),
                ("to_tick", Json::Num((tick + RUN_TICKS) as f64)),
            ]),
        )?;
        let trace_b_file = text(&trace_b, "file").ok_or("trace_b missing file")?.to_owned();
        let sa = share_file(&mut b, Path::new(&trace_a_file))?;
        let sb = share_file(&mut b, Path::new(&trace_b_file))?;
        let cmp = b.json("desync_compare", Json::obj([("a", Json::from(sa.as_str())), ("b", Json::from(sb.as_str()))]))?;
        t.check(cmp.get("match").and_then(Json::as_bool) == Some(true), "loaded run matches saving run on every tick");
        t.check(
            cmp.get("common_ticks").and_then(Json::as_u64) == Some(RUN_TICKS),
            format!("matched across all {RUN_TICKS} ticks"),
        );
        let trace_doc = Json::parse(&std::fs::read_to_string(&trace_b_file).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let sub_names: Vec<String> = trace_doc
            .get("ticks")
            .and_then(Json::as_array)
            .and_then(|rows| rows.last())
            .and_then(|r| r.as_array())
            .and_then(|cols| cols.get(2))
            .and_then(Json::as_object)
            .map(|o| o.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default();
        for name in ["sim", "economy", "enemies", "defences", "projectiles", "physics", "logic", "nav", "lex_live"] {
            t.check(sub_names.iter().any(|n| n == name), format!("subsystem {name} compared"));
        }
        let live_end = at(&b.json("lex_live", Json::obj([("action", Json::from("status")), ("set", Json::from("save_live"))]))?, "runs.0")
            .cloned()
            .unwrap_or(Json::Null);
        t.check(
            ["tick", "hash", "commands", "shown", "work"]
                .iter()
                .all(|k| live_end.get(k) == live_after_a.get(k)),
            "live Lex run matches after N ticks",
        );

        // Save / Load pause UI + autosave.
        b.json("play_ui", Json::obj([("press", Json::from("menu_button"))]))?;
        let pressed = b.json("play_ui", Json::obj([("press", Json::from("saves"))]))?;
        t.check(text(&pressed, "action") == Some("open_saves"), "pause menu opens Save / Load screen");
        let before = b.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
        b.json("play_ui", Json::obj([("press", Json::from("save_1"))]))?;
        let s1 = wait_slot(&mut b, "sepulcra_slot_1", true)?;
        let cur_t = b.json("time_control", Json::obj([("action", Json::from("info"))]))?.get("tick").cloned();
        t.check(
            s1.as_ref().is_some_and(|s| text(s, "created_by") == Some("sepulcra") && s.get("tick") == cur_t.as_ref()),
            "Save on empty slot 1 writes at current tick",
        );
        t.check(
            s1.as_ref().and_then(|s| text(s, "label")).is_some_and(|l| l.contains("Wave")),
            "slot 1 label names Wave",
        );
        b.json("play_ui", Json::obj([("press", Json::from("save_2"))]))?;
        t.check(wait_slot(&mut b, "sepulcra_slot_2", true)?.is_some(), "second save slot written");
        b.json("play_ui", Json::obj([("press", Json::from("save_1"))]))?;
        let ui = b.json("play_ui", Json::obj([] as [(&str, Json); 0]))?;
        t.check(ui.to_string().contains("confirm"), "saving over slot 1 asks confirmation");
        b.json("play_ui", Json::obj([("press", Json::from("confirm_no"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("delete_2"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("confirm_yes"))]))?;
        t.check(wait_slot(&mut b, "sepulcra_slot_2", false)?.is_some(), "Delete (confirmed) removes slot 2");
        b.json("play_ui", Json::obj([("press", Json::from("saves_back"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("resume"))]))?;
        step_ticks(&mut b, 300)?;
        let moved = b.json("play_state", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            moved.get("tick").and_then(Json::as_u64) > before.get("tick").and_then(Json::as_u64),
            "run advances after saving",
        );
        b.json("play_ui", Json::obj([("press", Json::from("menu_button"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("saves"))]))?;
        std::thread::sleep(Duration::from_millis(200));
        b.json("play_ui", Json::obj([("press", Json::from("load_1"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("confirm_yes"))]))?;
        let target_tick = before.get("tick").cloned();
        let after = wait_for(Duration::from_secs(10), || {
            let st = b.json("play_state", Json::obj([("include", Json::arr([Json::from("log")]))]))?;
            Ok((st.get("tick") == target_tick.as_ref()).then_some(st))
        })?
        .unwrap_or(Json::Null);
        t.check(
            after.get("state_hash") == before.get("state_hash") && after.get("tick") == before.get("tick"),
            "Load (confirmed) restores saved run",
        );
        t.check(after.get("paused").and_then(Json::as_bool) == Some(true), "loaded run waits paused under menu");
        b.json("play_ui", Json::obj([("press", Json::from("settings"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("autosave"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("settings_back"))]))?;
        b.json("play_ui", Json::obj([("press", Json::from("resume"))]))?;
        b.json("play_command", Json::obj([("action", Json::from("call_wave"))]))?;
        step_ticks(&mut b, 2)?;
        let auto = wait_for(Duration::from_secs(10), || {
            let listed = b.json("save_list", Json::obj([] as [(&str, Json); 0]))?;
            Ok(listed.get("saves").and_then(Json::as_array).and_then(|arr| {
                arr.iter()
                    .find(|s| {
                        text(s, "name").is_some_and(|n| n.starts_with("sepulcra_autosave_"))
                            && s.get("writing").and_then(Json::as_bool) != Some(true)
                    })
                    .cloned()
            }))
        })?;
        t.check(
            auto.as_ref().and_then(|s| text(s, "label")).is_some_and(|l| l.contains("Autosave")),
            "wave start triggers autosave",
        );

        // Bombs, concurrent inspections, and playtest load refusal.
        let mut other = eng_b.mcp("save-check-bystander")?;
        let done = Arc::new(AtomicBool::new(false));
        let done_bg = Arc::clone(&done);
        let url_b = url_for(pb);
        let poker = std::thread::spawn(move || {
            let Ok(mut m) = Mcp::connect(&url_b, "save-check-poke", true, Some("all")) else {
                return;
            };
            while !done_bg.load(Ordering::Relaxed) {
                let _ = m.json("world_list", Json::obj([("limit", Json::Num(1.0))]));
                std::thread::sleep(Duration::from_millis(10));
            }
            m.close();
        });
        let bomb_size = write_bomb(&out.join("saves/bomb.specsave"), 300)?;
        let (be, berr) = b.call_json("save_read", Json::obj([("name", Json::from("bomb")), ("force", Json::Bool(true))]))?;
        t.check(
            be && matches!(text(&berr, "error"), Some("too_large" | "corrupt_section")),
            format!("{bomb_size}-byte decompression bomb refused off engine thread"),
        );
        let gsize = write_game_bomb(
            &out.join("saves/sepulcra_slot_1.specsave"),
            &out.join("saves/gamebomb.specsave"),
            32,
        )?;
        let (ge, gerr) = b.call_json("save_read", Json::obj([("name", Json::from("gamebomb")), ("force", Json::Bool(true))]))?;
        t.check(
            ge && text(&gerr, "error") == Some("game_state") && gerr.to_string().contains("recording"),
            format!("{gsize}-byte game-section bomb refused"),
        );
        let target_name = if STRESS > 0 { "stress" } else { "sepulcra_slot_1" };
        let answers = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|i| {
                    let url_b = url_for(pb);
                    s.spawn(move || -> (bool, Json) {
                        let Ok(mut c) = Mcp::connect(&url_b, &format!("save-inspect-{i}"), true, Some("all")) else {
                            return (true, Json::Null);
                        };
                        let r = c
                            .call_json(
                                "save_read",
                                Json::obj([("name", Json::from(target_name)), ("inspect", Json::Bool(true))]),
                            )
                            .unwrap_or((true, Json::Null));
                        c.close();
                        r
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or((true, Json::Null))).collect::<Vec<_>>()
        });
        let ok_n = answers.iter().filter(|(e, j)| !e && j.get("reads").is_some()).count();
        let busy_n = answers.iter().filter(|(e, j)| *e && text(j, "error") == Some("busy")).count();
        t.check(ok_n + busy_n == 8 && ok_n >= 1, format!("8 concurrent inspections: {ok_n} read, {busy_n} busy"));
        if STRESS > 0 {
            let big = b.json("save_read", Json::obj([("name", Json::from("stress")), ("force", Json::Bool(true))]))?;
            t.check(big.get("match").and_then(Json::as_bool) == Some(true), "stress save loads with matching hashes");
        }
        done.store(true, Ordering::Relaxed);
        let _ = poker.join();

        let spec = Json::obj([
            ("name", Json::from("long")),
            ("ticks", Json::Num(60_000.0)),
            (
                "steps",
                Json::arr([
                    Json::obj([("at", Json::Num(0.0)), ("call", Json::from("play_state"))]),
                    Json::obj([("at", Json::Num(50_000.0)), ("call", Json::from("play_state"))]),
                ]),
            ),
        ]);
        let _ = b.raw_call("playtest_run", Json::obj([("spec", spec), ("wait_s", Json::Num(0.0))]))?;
        let (pe, perr) = other.call_json("save_read", Json::obj([("name", Json::from("sepulcra_slot_1")), ("force", Json::Bool(true))]))?;
        t.check(pe && text(&perr, "error") == Some("playtest_running"), "load during playtest refused");
        let _ = b.raw_call("playtest_report", Json::obj([("cancel", Json::Bool(true)), ("wait_s", Json::Num(5.0))]))?;
        other.close();
        b.close();
    }
    let _ = eng_b.stop()?;
    t.finish("save roundtrip, subsystem parity, Save/Load UI, bombs and inspections verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_bomb_and_sections_roundtrip() {
        let path = std::env::temp_dir().join(format!("specula-save-bomb-{}.specsave", std::process::id()));
        let len = write_bomb(&path, 1).unwrap();
        assert!(len < 4096, "1 MiB of zeros should compress tightly ({len} bytes)");
        let raw = std::fs::read(&path).unwrap();
        let (ver, hdr, secs) = sections_of(&raw).unwrap();
        assert_eq!(ver, 1);
        assert_eq!(text(&hdr, "game"), Some("sepulcra"));
        assert_eq!(secs.len(), 1);
        assert_eq!(secs[0].0, "world");
        assert_eq!(secs[0].1.len(), 1 << 20);
        let rebuilt = build_save(ver, hdr, &secs);
        let (_, _, secs2) = sections_of(&rebuilt).unwrap();
        assert_eq!(secs2[0].1.len(), 1 << 20);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn save_write_checks_parse_subsystems_and_sections_objects() {
        let saved = Json::obj([
            (
                "subsystems",
                Json::obj([
                    ("sim", Json::from("0123456789abcdef")),
                    ("physics", Json::from("fedcba9876543210")),
                    ("logic", Json::from("0011223344556677")),
                    ("nav", Json::from("8899aabbccddeeff")),
                    ("lex_live", Json::from("deadbeefcafebabe")),
                ]),
            ),
            (
                "sections",
                Json::obj([
                    ("world", Json::Num(4096.0)),
                    ("nav", Json::Num(512.0)),
                    ("empty", Json::Num(0.0)),
                ]),
            ),
        ]);
        for name in ["sim", "physics", "logic", "nav", "lex_live"] {
            assert!(save_has_subsystem(&saved, name), "missing subsystem {name}");
        }
        assert!(!save_has_subsystem(&saved, "missing"));
        assert!(save_has_section(&saved, "nav"));
        assert!(!save_has_section(&saved, "empty"));
        assert!(!save_has_section(&saved, "missing"));
    }
}
