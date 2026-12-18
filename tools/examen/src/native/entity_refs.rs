//! `entity_identity_check`: stable entity identity end to end (`docs/design/EDITOR.md`),
//! ported from `scripts/entity_refs_check.py`.
//!
//! Runs:
//! - `follow` (headless): chains of parent renames, undo, reparent, multi-step batch, delete +
//!   respawn detached, rename + delete detached, and probe 8 across `save_write` + `save_read`;
//! - `tput` (headless): 8,192 notes + 8,192 critiques on paths (control) vs on entities, measuring
//!   `world_set` median, post-1,000-rename-batch latency, `perf_memory` idle allocations and
//!   `note_list` median;
//! - `race` (windowed): 30 concurrent rename-swap batches vs note/critique additions;
//! - `window` (windowed): six 1,000-rename batches with full stores producing zero new stalls.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const N: usize = 8192;

fn on(id: u64, path: &str) -> Json {
    Json::obj([("id", Json::Num(id as f64)), ("path", Json::from(path))])
}

fn detached(path: &str) -> Json {
    Json::obj([("path", Json::from(path)), ("detached", Json::Bool(true))])
}

fn median_f64(mut xs: Vec<f64>) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.sort_by(f64::total_cmp);
    xs[xs.len() / 2]
}

fn paged(m: &mut Mcp, tool: &str, key: &str, extra: Vec<(&str, Json)>) -> Result<Vec<Json>, String> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut pairs = extra.clone();
        pairs.push(("limit", Json::Num(200.0)));
        if let Some(c) = &cursor {
            pairs.push(("cursor", Json::from(c.as_str())));
        }
        let j = m.json(tool, Json::obj(pairs))?;
        let batch = j.get(key).and_then(Json::as_array).unwrap_or(&[]);
        out.extend_from_slice(batch);
        let next = j.get("next_cursor").and_then(Json::as_str).map(str::to_owned);
        if next.is_none() || batch.is_empty() {
            return Ok(out);
        }
        cursor = next;
    }
}

fn notes_map(m: &mut Mcp) -> Result<BTreeMap<String, Option<Json>>, String> {
    let mut map = BTreeMap::new();
    for n in paged(m, "note_list", "notes", Vec::new())? {
        if let Some(txt) = text(&n, "text") {
            map.insert(txt.to_owned(), n.get("entity").cloned());
        }
    }
    Ok(map)
}

fn critiques_map(m: &mut Mcp) -> Result<BTreeMap<String, Option<Json>>, String> {
    let mut map = BTreeMap::new();
    for c in paged(
        m,
        "critique_list",
        "critiques",
        vec![("response_format", Json::from("detailed"))],
    )? {
        if let Some(txt) = text(&c, "text") {
            map.insert(txt.to_owned(), c.get("entity").cloned());
        }
    }
    Ok(map)
}

fn spawn_cube(m: &mut Mcp, name: &str, parent: Option<&str>) -> Result<u64, String> {
    let mut pairs = vec![("name", Json::from(name)), ("shape", Json::from("cube"))];
    if let Some(p) = parent {
        pairs.push(("parent", Json::from(p)));
    }
    let r = m.json("world_spawn", Json::obj(pairs))?;
    r.get("id").and_then(Json::as_u64).ok_or_else(|| "world_spawn missing id".to_owned())
}

fn save_and_read(m: &mut Mcp, name: &str) -> Result<(), String> {
    m.json("save_write", Json::obj([("name", Json::from(name))]))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let listed = m.json("save_list", Json::obj([] as [(&str, Json); 0]))?;
        let found = listed
            .get("saves")
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().any(|s| text(s, "name") == Some(name)));
        if found {
            break;
        }
        if Instant::now() > deadline {
            return Err("save_write never landed".to_owned());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (err, j) = m.call_json("save_read", Json::obj([("name", Json::from(name)), ("force", Json::Bool(true))]))?;
        if !err {
            break;
        }
        let s = j.to_string();
        if (!s.contains("busy") && !s.contains("retry")) || Instant::now() > deadline {
            return Err(format!("save_read: {s}"));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    std::thread::sleep(Duration::from_millis(500));
    Ok(())
}

fn timed_ms(m: &mut Mcp, tool: &str, args: Json) -> Result<f64, String> {
    let t0 = Instant::now();
    let _ = m.call_json(tool, args)?;
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

fn fill_groups(m: &mut Mcp) -> Result<BTreeMap<String, u64>, String> {
    let mut b = 0;
    while b < N {
        let end = N.min(b + 1000);
        let ops: Vec<Json> = (b..end)
            .map(|i| {
                Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("group")),
                    ("path", Json::from(format!("/r{i}").as_str())),
                ])
            })
            .collect();
        m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        b = end;
    }
    let mut ids = BTreeMap::new();
    for e in paged(m, "world_list", "entities", Vec::new())? {
        if let (Some(p), Some(id)) = (text(&e, "path"), e.get("id").and_then(Json::as_u64)) {
            ids.insert(p.to_owned(), id);
        }
    }
    Ok(ids)
}

fn add_refs(t: &mut Tally<'_>, port: u64, own: &mut Mcp, ids: &BTreeMap<String, u64>, on_paths: bool) -> Result<(), String> {
    let url = url_for(port);
    std::thread::scope(|s| {
        for ti in 0..8usize {
            let lo = ti * N / 8;
            let hi = (ti + 1) * N / 8;
            let url = &url;
            s.spawn(move || {
                let Ok(mut m) = Mcp::connect(url, &format!("w{ti}"), true, Some("all")) else {
                    return;
                };
                let _ = m.hello(&format!("w{ti}"), "builder", None);
                for i in lo..hi {
                    let path = format!("/r{i}");
                    let mut pairs = vec![("text", Json::from(format!("n{i}").as_str()))];
                    if on_paths {
                        pairs.push(("on_path", Json::from(path.as_str())));
                    } else if let Some(&id) = ids.get(&path) {
                        pairs.push(("id", Json::Num(id as f64)));
                    }
                    let _ = m.call_json("note_add", Json::obj(pairs));
                }
                m.close();
            });
        }
    });
    let mut b = 0;
    while b < N {
        let end = N.min(b + 32);
        let items: Vec<Json> = (b..end)
            .map(|i| {
                let path = format!("/r{i}");
                let mut pairs = vec![
                    ("text", Json::from(format!("c{i}").as_str())),
                    ("severity", Json::from("note")),
                    ("source", Json::from("probe")),
                ];
                if on_paths {
                    pairs.push(("path", Json::from(path.as_str())));
                } else if let Some(&id) = ids.get(&path) {
                    pairs.push(("entity", Json::Num(id as f64)));
                }
                Json::obj(pairs)
            })
            .collect();
        own.json("critique_add", Json::obj([("items", Json::Arr(items))]))?;
        b = end;
    }
    let nt = own.json("note_list", Json::obj([("limit", Json::Num(1.0))]))?.get("total").and_then(Json::as_u64).unwrap_or(0) as usize;
    let ct = own.json("critique_list", Json::obj([("limit", Json::Num(1.0))]))?.get("total").and_then(Json::as_u64).unwrap_or(0) as usize;
    t.check(
        nt >= N && ct >= N,
        format!("{nt} notes and {ct} critiques {}", if on_paths { "on paths" } else { "on entities" }),
    );
    Ok(())
}

struct TputMetrics {
    idle_mean: Option<f64>,
    set_ms: f64,
    after_batch_ms: f64,
    note_list_ms: f64,
    notes: u64,
}

fn measure_tput(t: &mut Tally<'_>, eng: &ProcEngine, port: u64, on_paths: bool) -> Result<(TputMetrics, TputMetrics), String> {
    let mut own = eng.mcp("t")?;
    own.hello("tput", "builder", None)?;
    let ids = fill_groups(&mut own)?;
    let spot = spawn_cube(&mut own, "spot", None)?;
    let run_one = |own: &mut Mcp| -> Result<TputMetrics, String> {
        std::thread::sleep(Duration::from_secs(14));
        let mem = own.json("perf_memory", Json::obj([] as [(&str, Json); 0]))?;
        let idle_mean = at(&mem, "per_frame.allocations.mean").and_then(Json::as_f64);
        let mut sets = Vec::with_capacity(200);
        for k in 0..200 {
            sets.push(timed_ms(
                own,
                "world_set",
                Json::obj([
                    ("id", Json::Num(spot as f64)),
                    ("position", Json::arr([f64::from(k) * 0.01, 0.0, 0.0].into_iter().map(Json::Num))),
                ]),
            )?);
        }
        let mut lat = Vec::with_capacity(4);
        for rnd in 0..4 {
            let (a, b) = if rnd % 2 == 0 { ("r", "z") } else { ("z", "r") };
            let ops: Vec<Json> = (0..1000)
                .map(|i| {
                    Json::obj([
                        ("op", Json::from("set")),
                        ("path", Json::from(format!("/{a}{i}").as_str())),
                        ("rename", Json::from(format!("{b}{i}").as_str())),
                    ])
                })
                .collect();
            own.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
            lat.push(timed_ms(own, "claim_list", Json::obj([] as [(&str, Json); 0]))?);
        }
        let mut nls = Vec::with_capacity(9);
        for _ in 0..9 {
            nls.push(timed_ms(own, "note_list", Json::obj([("limit", Json::Num(50.0))]))?);
        }
        let notes = own
            .json("note_list", Json::obj([("limit", Json::Num(50.0))]))?
            .get("total")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        Ok(TputMetrics {
            idle_mean,
            set_ms: median_f64(sets),
            after_batch_ms: median_f64(lat),
            note_list_ms: median_f64(nls),
            notes,
        })
    };
    let empty = run_one(&mut own)?;
    add_refs(t, port, &mut own, &ids, on_paths)?;
    let full = run_one(&mut own)?;
    own.close();
    Ok((empty, full))
}

fn phase_follow(t: &mut Tally<'_>, eng: &ProcEngine) -> Result<(), String> {
    let mut m = eng.mcp("f")?;
    m.hello("own", "owner", None)?;
    let p = spawn_cube(&mut m, "p", None)?;
    let pc = spawn_cube(&mut m, "kid", Some("/p"))?;
    m.json("note_add", Json::obj([("id", Json::Num(pc as f64)), ("text", Json::from("chain"))]))?;
    for nm in ["q", "r", "s"] {
        m.json("world_set", Json::obj([("id", Json::Num(p as f64)), ("rename", Json::from(nm))]))?;
    }
    t.check(notes_map(&mut m)?.get("chain") == Some(&Some(on(pc, "/s/kid"))), "follow: chain of parent renames");
    let u = spawn_cube(&mut m, "u", None)?;
    let uc = spawn_cube(&mut m, "kid", Some("/u"))?;
    m.json("note_add", Json::obj([("id", Json::Num(uc as f64)), ("text", Json::from("undo"))]))?;
    m.json("world_set", Json::obj([("id", Json::Num(u as f64)), ("rename", Json::from("v"))]))?;
    let seq = at(&m.json("world_history", Json::obj([("limit", Json::Num(1.0))]))?, "entries.0.id")
        .and_then(Json::as_u64)
        .ok_or("world_history missing entry id")?;
    m.json("world_undo", Json::obj([("ids", Json::arr([Json::Num(seq as f64)]))]))?;
    t.check(notes_map(&mut m)?.get("undo") == Some(&Some(on(uc, "/u/kid"))), "follow: undone rename");
    spawn_cube(&mut m, "s1", None)?;
    spawn_cube(&mut m, "s2", None)?;
    let k = spawn_cube(&mut m, "k", Some("/s1"))?;
    let kk = spawn_cube(&mut m, "kk", Some("/s1/k"))?;
    m.json("note_add", Json::obj([("id", Json::Num(kk as f64)), ("text", Json::from("reparent"))]))?;
    m.json("world_set", Json::obj([("id", Json::Num(k as f64)), ("parent", Json::from("/s2"))]))?;
    t.check(notes_map(&mut m)?.get("reparent") == Some(&Some(on(kk, "/s2/k/kk"))), "follow: reparented");
    let b = spawn_cube(&mut m, "bp", None)?;
    let bc = spawn_cube(&mut m, "bc", Some("/bp"))?;
    m.json("note_add", Json::obj([("id", Json::Num(bc as f64)), ("text", Json::from("batch"))]))?;
    m.json(
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([
                Json::obj([("op", Json::from("set")), ("id", Json::Num(b as f64)), ("rename", Json::from("bp2"))]),
                Json::obj([("op", Json::from("set")), ("id", Json::Num(bc as f64)), ("rename", Json::from("bc2"))]),
                Json::obj([("op", Json::from("set")), ("id", Json::Num(b as f64)), ("rename", Json::from("bp3"))]),
            ]),
        )]),
    )?;
    t.check(notes_map(&mut m)?.get("batch") == Some(&Some(on(bc, "/bp3/bc2"))), "follow: batch rename parent/child/parent");
    let g = spawn_cube(&mut m, "gate", None)?;
    m.json("note_add", Json::obj([("id", Json::Num(g as f64)), ("text", Json::from("gate"))]))?;
    m.json(
        "critique_add",
        Json::obj([(
            "items",
            Json::arr([Json::obj([
                ("text", Json::from("gate")),
                ("severity", Json::from("note")),
                ("source", Json::from("probe")),
                ("entity", Json::Num(g as f64)),
            ])]),
        )]),
    )?;
    m.json("world_delete", Json::obj([("id", Json::Num(g as f64))]))?;
    spawn_cube(&mut m, "gate", None)?;
    t.check(
        notes_map(&mut m)?.get("gate") == Some(&Some(detached("/gate")))
            && critiques_map(&mut m)?.get("gate") == Some(&Some(detached("/gate"))),
        "follow: deleted -> detached, never attached to new /gate",
    );
    let d = spawn_cube(&mut m, "dd", None)?;
    m.json("note_add", Json::obj([("id", Json::Num(d as f64)), ("text", Json::from("dd"))]))?;
    m.json("world_set", Json::obj([("id", Json::Num(d as f64)), ("rename", Json::from("ee"))]))?;
    m.json("world_delete", Json::obj([("id", Json::Num(d as f64))]))?;
    spawn_cube(&mut m, "ee", None)?;
    t.check(
        notes_map(&mut m)?.get("dd") == Some(&Some(detached("/ee"))),
        "follow: renamed then deleted -> detached at last path",
    );
    let g8 = spawn_cube(&mut m, "gate8", None)?;
    m.json("note_add", Json::obj([("id", Json::Num(g8 as f64)), ("text", Json::from("hinges are placeholders"))]))?;
    m.json("world_set", Json::obj([("id", Json::Num(g8 as f64)), ("rename", Json::from("door8"))]))?;
    let g8_new = spawn_cube(&mut m, "gate8", None)?;
    save_and_read(&mut m, "follow")?;
    let n = notes_map(&mut m)?;
    t.check(
        n.get("chain") == Some(&Some(on(pc, "/s/kid")))
            && n.get("undo") == Some(&Some(on(uc, "/u/kid")))
            && n.get("reparent") == Some(&Some(on(kk, "/s2/k/kk")))
            && n.get("batch") == Some(&Some(on(bc, "/bp3/bc2"))),
        "follow: attached notes survive save_read",
    );
    t.check(
        n.get("gate") == Some(&Some(detached("/gate"))) && n.get("dd") == Some(&Some(detached("/ee"))),
        "follow: detached notes stay detached after save_read",
    );
    t.check(
        n.get("hinges are placeholders") == Some(&Some(on(g8, "/door8"))),
        "probe 8: note stays on /door8 after save_read",
    );
    let total_new = m
        .json("note_list", Json::obj([("entity", Json::Num(g8_new as f64)), ("limit", Json::Num(1.0))]))?
        .get("total")
        .and_then(Json::as_u64);
    t.check(total_new == Some(0), "probe 8: nothing on the new /gate8");
    m.close();
    Ok(())
}

fn phase_race(t: &mut Tally<'_>, eng: &ProcEngine, port: u64) -> Result<(), String> {
    let mut a = eng.mcp("a")?;
    a.hello("own", "owner", None)?;
    let mut pairs = Vec::new();
    let url = url_for(port);
    for k in 0..30usize {
        let a_id = spawn_cube(&mut a, &format!("a{k}"), None)?;
        let _ax = spawn_cube(&mut a, "x", Some(&format!("/a{k}")))?;
        let c_id = spawn_cube(&mut a, &format!("c{k}"), None)?;
        let cx_id = spawn_cube(&mut a, "x", Some(&format!("/c{k}")))?;
        let (ok_b, ok_n, ok_c) = std::thread::scope(|s| {
            let h1 = s.spawn(|| -> bool {
                let Ok(mut ma) = Mcp::connect(&url, &format!("race-a-{k}"), true, Some("all")) else {
                    return false;
                };
                let _ = ma.hello("own", "owner", None);
                let (e, _) = ma
                    .call_json(
                        "world_batch",
                        Json::obj([(
                            "ops",
                            Json::arr([
                                Json::obj([("op", Json::from("set")), ("id", Json::Num(a_id as f64)), ("rename", Json::from(format!("b{k}").as_str()))]),
                                Json::obj([("op", Json::from("set")), ("id", Json::Num(c_id as f64)), ("rename", Json::from(format!("a{k}").as_str()))]),
                            ]),
                        )]),
                    )
                    .unwrap_or((true, Json::Null));
                ma.close();
                !e
            });
            std::thread::sleep(Duration::from_micros(500 * (k as u64 % 4)));
            let h2 = s.spawn(|| -> (bool, bool) {
                let Ok(mut mb) = Mcp::connect(&url, &format!("race-b-{k}"), true, Some("all")) else {
                    return (false, false);
                };
                let _ = mb.hello("other", "builder", None);
                let (en, _) = mb
                    .call_json(
                        "note_add",
                        Json::obj([("id", Json::Num(cx_id as f64)), ("text", Json::from(format!("race{k}").as_str()))]),
                    )
                    .unwrap_or((true, Json::Null));
                let (ec, _) = mb
                    .call_json(
                        "critique_add",
                        Json::obj([(
                            "items",
                            Json::arr([Json::obj([
                                ("text", Json::from(format!("race{k}").as_str())),
                                ("severity", Json::from("note")),
                                ("source", Json::from("probe")),
                                ("entity", Json::Num(cx_id as f64)),
                            ])]),
                        )]),
                    )
                    .unwrap_or((true, Json::Null));
                mb.close();
                (!en, !ec)
            });
            let ok_b = h1.join().unwrap_or(false);
            let (ok_n, ok_c) = h2.join().unwrap_or((false, false));
            (ok_b, ok_n, ok_c)
        });
        if !t.check(ok_b && ok_n && ok_c, format!("race{k}: batch, note and critique went in")) {
            a.close();
            return Ok(());
        }
        pairs.push((k, cx_id));
    }
    let n = notes_map(&mut a)?;
    let c = critiques_map(&mut a)?;
    let bad: Vec<usize> = pairs
        .iter()
        .filter(|(k, cx_id)| {
            let key = format!("race{k}");
            let want = Some(Some(on(*cx_id, &format!("/a{k}/x"))));
            n.get(&key) != want.as_ref() || c.get(&key) != want.as_ref()
        })
        .map(|(k, _)| *k)
        .collect();
    t.check(bad.is_empty(), format!("race: every note and critique is on /aK/x (wrong: {bad:?})"));
    save_and_read(&mut a, "race")?;
    let n2 = notes_map(&mut a)?;
    let c2 = critiques_map(&mut a)?;
    let bad2: Vec<usize> = pairs
        .iter()
        .filter(|(k, cx_id)| {
            let key = format!("race{k}");
            let want = Some(Some(on(*cx_id, &format!("/a{k}/x"))));
            n2.get(&key) != want.as_ref() || c2.get(&key) != want.as_ref()
        })
        .map(|(k, _)| *k)
        .collect();
    t.check(bad2.is_empty(), format!("race: still right after save_read (wrong: {bad2:?})"));
    a.close();
    Ok(())
}

fn phase_window(t: &mut Tally<'_>, eng: &ProcEngine, port: u64) -> Result<(), String> {
    let mut own = eng.mcp("win")?;
    own.hello("own", "owner", None)?;
    let ids = fill_groups(&mut own)?;
    add_refs(t, port, &mut own, &ids, false)?;
    std::thread::sleep(Duration::from_secs(2));
    let stall_count = |m: &mut Mcp| -> Result<u64, String> {
        let j = m.json("trace_query", Json::obj([("code", Json::from("engine.stall")), ("limit", Json::Num(50.0))]))?;
        Ok(j.get("matched").and_then(Json::as_u64).unwrap_or(0))
    };
    let s0 = stall_count(&mut own)?;
    let t0 = Instant::now();
    for rnd in 0..6 {
        let (a, b) = if rnd % 2 == 0 { ("r", "z") } else { ("z", "r") };
        let ops: Vec<Json> = (0..1000)
            .map(|i| {
                Json::obj([
                    ("op", Json::from("set")),
                    ("path", Json::from(format!("/{a}{i}").as_str())),
                    ("rename", Json::from(format!("{b}{i}").as_str())),
                ])
            })
            .collect();
        own.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    }
    let took_ms = t0.elapsed().as_secs_f64() * 1000.0;
    std::thread::sleep(Duration::from_secs(1));
    let s1 = stall_count(&mut own)?;
    t.check(
        s1 == s0,
        format!("window: six 1000-rename batches in {took_ms:.0} ms, no new stall ({} new)", s1 - s0),
    );
    let r5 = ids.get("/r5").copied().unwrap_or(0);
    let n = own.json("note_list", Json::obj([("entity", Json::Num(r5 as f64)), ("limit", Json::Num(1.0))]))?;
    t.check(
        n.get("total").and_then(Json::as_u64) == Some(1) && at(&n, "notes.0.entity") == Some(&on(r5, "/r5")),
        "window: notes still name their entities",
    );
    own.close();
    Ok(())
}

pub fn entity_refs_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build -p specula --release", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    for d in ["saves", "worlds"] {
        let p = out.join(d);
        if p.exists() {
            remove_tree(&p)?;
        }
    }
    let cap_s = out.join("cap").to_string_lossy().into_owned();
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let port = cx.port;
    let mut t = Tally::new(cx);

    let common = ["--owner", "own", "--captures", &cap_s, "--saves", &saves_s, "--worlds", &worlds_s];
    let mut h_args = vec!["--headless"];
    h_args.extend(common);

    // follow + probe 8
    {
        let mut eng = ProcEngine::start(&exe, port, &out.join("follow.log"), &h_args, &out)?;
        phase_follow(&mut t, &eng)?;
        let _ = eng.stop()?;
    }
    // tput (control on paths, then test on entities)
    let control = {
        let mut eng = ProcEngine::start(&exe, port, &out.join("tput_control.log"), &h_args, &out)?;
        let (_, full) = measure_tput(&mut t, &eng, port, true)?;
        let _ = eng.stop()?;
        full
    };
    let (empty, full) = {
        let mut eng = ProcEngine::start(&exe, port, &out.join("tput.log"), &h_args, &out)?;
        let res = measure_tput(&mut t, &eng, port, false)?;
        let _ = eng.stop()?;
        res
    };
    t.check(
        full.after_batch_ms <= empty.after_batch_ms + 10.0 && full.after_batch_ms < 30.0,
        format!("tput: post-1000-rename call {:.1} ms full vs {:.1} ms empty", full.after_batch_ms, empty.after_batch_ms),
    );
    t.check(
        full.set_ms <= empty.set_ms + 2.0,
        format!("tput: world_set median {:.2} ms full vs {:.2} ms empty", full.set_ms, empty.set_ms),
    );
    if t.check(
        full.idle_mean.is_some() && control.idle_mean.is_some(),
        "tput: perf_memory counts allocations",
    ) {
        let (fm, cm) = (full.idle_mean.unwrap_or(0.0), control.idle_mean.unwrap_or(0.0));
        t.check(
            fm <= cm + 2.0,
            format!("tput: idle allocs mean {fm:.2} on entities vs {cm:.2} on paths"),
        );
    }
    t.check(
        full.notes >= N as u64 && full.note_list_ms < 20.0,
        format!("tput: note_list over {} notes in {:.1} ms", full.notes, full.note_list_ms),
    );

    // windowed: race + window cost
    let mut w_args = vec!["--adapter", "integrated", "--size", "640x400"];
    w_args.extend(common);
    {
        let mut eng = ProcEngine::start(&exe, port + 1, &out.join("race.log"), &w_args, &out)?;
        phase_race(&mut t, &eng, port + 1)?;
        let _ = eng.stop()?;
    }
    {
        let mut eng = ProcEngine::start(&exe, port + 1, &out.join("window.log"), &w_args, &out)?;
        phase_window(&mut t, &eng, port + 1)?;
        let _ = eng.stop()?;
    }
    t.finish("stable entity identity (follow, probe 8, tput, race, window) verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_attached_and_detached_entity_refs_and_median() {
        assert_eq!(on(7, "/door8"), Json::parse(r#"{"id":7,"path":"/door8"}"#).unwrap());
        assert_eq!(detached("/gate"), Json::parse(r#"{"path":"/gate","detached":true}"#).unwrap());
        assert_eq!(median_f64(vec![30.0, 10.0, 20.0]), 20.0);
        assert_eq!(median_f64(Vec::new()), 0.0);
    }
}
