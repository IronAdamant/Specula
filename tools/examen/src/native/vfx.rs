//! `vfx_check`: live check of particles/VFX, decals and the final-image flash watch
//! (`docs/design/VFX.md`), ported from `scripts/vfx_check.py`.
//!
//! Covers: cosmetic `--vfx on`/`off` hash parity and byte-identical capture repeatability, tiny
//! `[vfx]` budgets and edge probes, default bounds (work/fill/library/photosensitivity/textures/
//! concurrent previews/playtest preview outliving session/stale conflicts), final-image flash
//! watch (captures + windowed strobes, inverting checkerboards, and narrow bars), and Sepulcra
//! windowed perf/calm check + headless hash parity.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::{png, Json};

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const WALLS: &[&str] = &["top:10,7", "top:12,10", "top:9,12", "top:7,9"];
const CHECKER_FX: &str = r##"{"emitters":[{"bursts":[{"count":1}],"lifetime":10,"speed":0,"size":0.55,"color":"#ffffff","texture":"fx/checker.png","flipbook":{"cols":2,"rows":1,"frames":2,"fps":10},"blend":"alpha","alpha":[[0,1],[1,1]]}]}"##;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn jparse(s: &str) -> Json {
    Json::parse(s).expect("valid static JSON fixture")
}

fn sha256_hex(bytes: &[u8]) -> Result<String, String> {
    let d = specula_sys::digest::sha256(bytes).map_err(|e| format!("sha256: {e}"))?;
    Ok(specula_sys::digest::hex(&d))
}

fn png_solid(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let buf: Vec<u8> = rgba.iter().copied().cycle().take((w * h * 4) as usize).collect();
    png::encode_rgba8(w, h, &buf, Level::Fast)
}

pub fn checker_rgba(w: u32, h: u32, a: u8, b: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut on = ((x % 64) / 8 + y / 8) % 2 == 0;
            if x >= 64 {
                on = !on;
            }
            let g = if on { a } else { b };
            out.extend_from_slice(&[g, g, g, 255]);
        }
    }
    out
}

pub fn world_ops() -> Json {
    jparse(
        r##"[
          {"op":"spawn","shape":"cube","name":"ground","position":[0,-0.5,0],"scale":[40,1,40],"color":"#5b6470","tags":["ground"]},
          {"op":"spawn","shape":"cube","name":"pillar","position":[-2,1,0],"scale":[1,2,1],"color":"#8c96a3"},
          {"op":"spawn","shape":"group","name":"fire","position":[0,0,0],"vfx":"fire"},
          {"op":"spawn","shape":"group","name":"embers","position":[0,0.1,0],"vfx":"embers"},
          {"op":"spawn","shape":"group","name":"smoke","position":[0,0.6,0],"vfx":"smoke"},
          {"op":"spawn","shape":"group","name":"motes","position":[-2,1.5,0],"vfx":{"effect":"motes","params":{"tint":"#3fe0d0"}}},
          {"op":"spawn","shape":"sphere","name":"wisp","position":[-6,1.2,3],"scale":0.4,"color":"#9cff4f","emissive":2,"vfx":{"effect":"trail","params":{"tint":"#9cff4f"}}},
          {"op":"spawn","shape":"group","name":"sparks","position":[3,1.5,-1],"vfx":"sparks"},
          {"op":"spawn","shape":"group","name":"scorch","position":[2,0,1.5],"scale":[2,1,2],"decal":"scorch"},
          {"op":"spawn","shape":"group","name":"rune","position":[-1.5,0,2.5],"scale":[2,1,2],"decal":{"texture":"rune_circle","color":"#3fe0d0","emissive":2}},
          {"op":"spawn","shape":"group","name":"cracks","position":[4,0,3],"scale":[2.5,1,2.5],"decal":{"texture":"cracks","normal":"cracks_normal","specular":0.4,"roughness":0.5}}
        ]"##,
    )
}

fn step_ticks(m: &mut Mcp, ticks: u64) -> Result<(), String> {
    m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(ticks as f64))]))?;
    Ok(())
}

fn refusal(m: &mut Mcp, tool: &str, args: Json) -> Result<String, String> {
    let (err, body) = m.call_json(tool, args)?;
    Ok(if err { text(&body, "error").unwrap_or("").to_owned() } else { "accepted".to_owned() })
}

fn frame_of(m: &mut Mcp, eye: [f64; 3], target: [f64; 3]) -> Result<Json, String> {
    m.call(
        "sight_frame",
        Json::obj([
            ("width", Json::Num(640.0)),
            ("height", Json::Num(360.0)),
            ("eye", Json::arr(eye.into_iter().map(Json::Num))),
            ("target", Json::arr(target.into_iter().map(Json::Num))),
        ]),
    )?;
    Ok(m.json("vfx_info", empty_obj())?.get("capture").cloned().unwrap_or(Json::Null))
}

fn flash_gpu_ms(win: &Json) -> Option<f64> {
    let passes = at(win, "gpu.passes")?;
    let vals: Vec<f64> = ["flash", "flash_cells", "flash_copy"].iter().filter_map(|k| passes.get(k).and_then(Json::as_f64)).collect();
    if vals.is_empty() {
        None
    } else {
        Some((vals.into_iter().sum::<f64>() * 1000.0).round() / 1000.0)
    }
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn scripted(m: &mut Mcp, out: &Path, capture: bool, label: &str) -> Result<(BTreeMap<u64, String>, Vec<String>), String> {
    m.json("world_env", jparse(r##"{"tonemap":true,"exposure":1.1,"ambient_intensity":0.45,"sun_intensity":0.6,"background":"#0b1020","bloom":{"enabled":true},"shadow":{"enabled":true}}"##))?;
    m.json("world_batch", Json::obj([("ops", world_ops())]))?;
    let mut hashes = BTreeMap::new();
    let mut digests = Vec::new();
    for k in 0..6u64 {
        let pos = [-6.0 + 2.0 * k as f64, 1.2 + 0.3 * (k % 2) as f64, 3.0];
        m.json("world_set", Json::obj([("path", Json::from("/wisp")), ("position", Json::arr(pos.into_iter().map(Json::Num)))]))?;
        step_ticks(m, 20)?;
        let h = m.json("world_hash", empty_obj())?;
        if let (Some(tick), Some(sh)) = (h.get("tick").and_then(Json::as_u64), text(&h, "state_hash")) {
            hashes.insert(tick, sh.to_owned());
        }
        if capture {
            let overlays = if k == 5 { Json::arr([Json::from("effects")]) } else { Json::arr([] as [Json; 0]) };
            let (raw, pk) = m.frame_bytes(Json::obj([
                ("width", Json::Num(640.0)),
                ("height", Json::Num(400.0)),
                ("eye", Json::arr([5.0, 4.0, 9.0].into_iter().map(Json::Num))),
                ("target", Json::arr([-0.5, 0.8, 0.5].into_iter().map(Json::Num))),
                ("fov_y_deg", Json::Num(55.0)),
                ("overlays", overlays),
            ]))?;
            std::fs::write(out.join(format!("{label}_{k}.png")), &raw).map_err(|e| e.to_string())?;
            write_json(&out.join(format!("{label}_{k}.json")), &pk)?;
            digests.push(sha256_hex(&raw)?);
        }
    }
    Ok((hashes, digests))
}

fn part_cosmetic(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let mut hashes_map = BTreeMap::new();
    let mut digests_map = BTreeMap::new();
    let mut val_errs = Vec::new();
    let mut cap_info = Json::Null;
    for (label, flag) in [("on", "on"), ("off", "off"), ("again", "on")] {
        let d = out.join(format!("world_{label}"));
        std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        let caps = d.join("captures").to_string_lossy().into_owned();
        let flags = ["--headless", "--paused", "--adapter", ADAPTER, "--captures", &caps, "--lead", "vfx-check", "--vfx", flag];
        let mut eng = ProcEngine::start(exe, port, &d.join("engine.log"), &flags, &d)?;
        {
            let mut m = eng.mcp("vfx-check")?;
            m.hello("vfx-check", "lead", None)?;
            let (hashes, digests) = scripted(&mut m, &d, label != "off", label)?;
            let info = m.json("vfx_info", empty_obj())?;
            if label == "on" {
                cap_info = info.get("capture").cloned().unwrap_or(Json::Null);
            }
            hashes_map.insert(label, hashes);
            digests_map.insert(label, digests);
            m.close();
        }
        let (_, log) = eng.stop()?;
        let ve = ProcEngine::validation_errors(&log);
        t.check(ve == Some(0), format!("cosmetic world_{label}: validation errors {ve:?}"));
        val_errs.push((label, ve.map_or(Json::Null, |n| Json::Num(n as f64))));
    }
    let hash_eq = hashes_map["on"] == hashes_map["off"];
    let cap_rep = digests_map["on"] == digests_map["again"] && digests_map["on"].len() == 6;
    t.check(hash_eq, "cosmetic: world_hash with --vfx on equals --vfx off");
    t.check(cap_rep, "repeatable: captures repeat byte-for-byte across fresh engines");
    Ok(Json::obj([
        ("hash_on_equals_off", Json::Bool(hash_eq)),
        ("captures_repeat", Json::Bool(cap_rep)),
        ("capture_info", cap_info),
        ("validation_errors", Json::obj(val_errs)),
    ]))
}

fn edge_probes(t: &mut Tally<'_>, m: &mut Mcp, late: &Path) -> Result<Json, String> {
    let fast_burst = refusal(m, "vfx_set", jparse(r#"{"name":"dos","effect":{"emitters":[{"bursts":[{"count":1,"cycles":0,"interval":1e-7}],"lifetime":10}]}}"#))? == "invalid_argument";
    let strobe = refusal(m, "vfx_set", jparse(r#"{"name":"strobe","effect":{"emitters":[{"rate":1}],"light":{"flicker":0.8,"flicker_hz":8}}}"#))? == "photosensitive";
    t.check(fast_burst, "edges: burst repeating faster than a frame refused (invalid_argument)");
    t.check(strobe, "edges: strobing light refused (photosensitive)");

    m.json("world_spawn", jparse(r#"{"shape":"group","name":"tinted_decal","position":[0,0,-6],"decal":{"texture":"rune_circle","color":[0.3,0.5,0.7],"start":0}}"#))?;
    let before = text(&m.json("world_hash", empty_obj())?, "state_hash").unwrap_or("").to_owned();
    m.call("world_save", jparse(r#"{"name":"vfx_edges","overwrite":true}"#))?;
    m.json("world_load", jparse(r#"{"name":"vfx_edges"}"#))?;
    let decal_kept = text(&m.json("world_hash", empty_obj())?, "state_hash") == Some(before.as_str());
    t.check(decal_kept, "edges: decal with float colour keeps world_hash through save/load");

    for i in 0..12 {
        m.call("world_delete", Json::obj([("path", Json::from(format!("/h{i}").as_str()))]))?;
    }
    m.json("vfx_set", jparse(r##"{"name":"late","effect":{"emitters":[{"rate":40,"lifetime":1,"speed":0.5,"size":0.5,"texture":"fx/late.png","color":"#ffffff"}]}}"##))?;
    m.json("world_spawn", jparse(r#"{"shape":"group","name":"late_fx","position":[0,1,0],"vfx":"late"}"#))?;
    step_ticks(m, 30)?;

    let drawn_late = |mcp: &mut Mcp| -> Result<(u64, Vec<String>), String> {
        let (_, pk) = mcp.frame_bytes(jparse(r#"{"width":320,"height":200,"eye":[0,3,6],"target":[0,1,0]}"#))?;
        let d = at(&pk, "effects.effects")
            .and_then(Json::as_array)
            .and_then(|a| a.iter().find(|e| text(e, "effect") == Some("late")))
            .and_then(|e| e.get("drawn"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let probs = at(&pk, "effects.frame.problems")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        Ok((d, probs))
    };
    let (missing, probs) = drawn_late(m)?;
    std::fs::write(late, png_solid(8, 8, [255, 255, 255, 255])).map_err(|e| format!("{}: {e}", late.display()))?;
    let (appeared, _) = drawn_late(m)?;
    let missing_rep = missing == 0 && probs.iter().any(|p| p.contains("late.png"));
    let late_drawn = appeared > 0;
    t.check(missing_rep, "edges: missing late.png reported as problem with 0 drawn");
    t.check(late_drawn, format!("edges: late.png drawn once it appears ({appeared})"));

    let loaded = at(&m.json("vfx_info", empty_obj())?, "textures.loaded").and_then(Json::as_u64).unwrap_or(0);
    for _ in 0..12 {
        m.call("sight_frame", jparse(r#"{"width":64,"height":64,"eye":[0,3,6],"target":[0,3,20]}"#))?;
    }
    let named_kept = at(&m.json("vfx_info", empty_obj())?, "textures.loaded").and_then(Json::as_u64) == Some(loaded);
    t.check(named_kept, "edges: named textures stay loaded while out of view");

    m.json("vfx_set", jparse(r##"{"name":"streak","effect":{"emitters":[{"rate":400,"lifetime":0.02,"speed":20,"direction":[1,0,0],"size":0.1,"stretch":1,"blend":"additive","color":"#ffffff"}]}}"##))?;
    m.json("world_spawn", jparse(r#"{"shape":"group","name":"streak_fx","position":[-11.8,0.5,30],"vfx":"streak"}"#))?;
    step_ticks(m, 2)?;
    let (_, pk) = m.frame_bytes(jparse(r#"{"width":320,"height":180,"eye":[0,0.5,40],"target":[0,0.5,30]}"#))?;
    let streak_drawn = at(&pk, "effects.effects")
        .and_then(Json::as_array)
        .is_some_and(|a| a.iter().any(|e| text(e, "effect") == Some("streak") && e.get("drawn").and_then(Json::as_u64).unwrap_or(0) > 0));
    t.check(streak_drawn, "edges: streak born out of view reaching into view is drawn");

    Ok(Json::obj([
        ("fast_burst_refused", Json::Bool(fast_burst)),
        ("strobe_refused", Json::Bool(strobe)),
        ("decal_colour_hash_kept", Json::Bool(decal_kept)),
        ("missing_texture_reported", Json::Bool(missing_rep)),
        ("late_texture_drawn", Json::Bool(late_drawn)),
        ("named_textures_kept", Json::Bool(named_kept)),
        ("streak_into_view_drawn", Json::Bool(streak_drawn)),
    ]))
}

fn part_budgets(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let d = out.join("budgets");
    let assets = d.join("assets");
    std::fs::create_dir_all(assets.join("fx")).map_err(|e| format!("{}: {e}", assets.display()))?;
    let perf = d.join("perf.toml");
    std::fs::write(&perf, "[vfx]\nmax_particles = 600\nfill_cap = 0.5\nmax_decals = 4\n").map_err(|e| e.to_string())?;
    let late = assets.join("fx/late.png");
    if late.exists() {
        let _ = std::fs::remove_file(&late);
    }
    let caps = d.join("captures").to_string_lossy().into_owned();
    let perf_s = perf.to_string_lossy().into_owned();
    let assets_s = assets.to_string_lossy().into_owned();
    let worlds_s = d.join("worlds").to_string_lossy().into_owned();
    let flags = ["--headless", "--paused", "--adapter", ADAPTER, "--captures", &caps, "--perf", &perf_s, "--assets", &assets_s, "--worlds", &worlds_s, "--lead", "vfx-budget"];
    let mut eng = ProcEngine::start(exe, port, &d.join("engine.log"), &flags, &d)?;
    let (frame, within, thinned, decals_cap, check_flags, unk_refused, edges);
    {
        let mut m = eng.mcp("vfx-budget")?;
        m.hello("vfx-budget", "lead", None)?;
        m.json("world_env", jparse(r##"{"tonemap":true,"background":"#0b1020"}"##))?;
        m.json("vfx_set", jparse(r##"{"name":"heavy","effect":{"emitters":[{"rate":600,"lifetime":[1,2],"speed":[0.5,1.5],"spread_deg":60,"size":0.6,"color":"#5aa9ff","texture":"soft","blend":"additive"}]}}"##))?;
        let mut ops = vec![jparse(r##"{"op":"spawn","shape":"cube","name":"ground","position":[0,-0.5,0],"scale":[40,1,40],"color":"#5b6470"}"##)];
        for i in 0..12 {
            let x = (i % 4) as f64 * 3.0 - 4.5;
            let z = (i / 4) as f64 * 3.0 - 3.0;
            ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("group")),
                ("name", Json::from(format!("h{i}").as_str())),
                ("position", Json::arr([x, 0.0, z].into_iter().map(Json::Num))),
                ("vfx", Json::from("heavy")),
            ]));
        }
        for i in 0..10 {
            ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("group")),
                ("name", Json::from(format!("d{i}").as_str())),
                ("position", Json::arr([(i - 5) as f64, 0.0, 5.0].into_iter().map(Json::Num))),
                ("decal", Json::from("scorch")),
            ]));
        }
        m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        step_ticks(&mut m, 90)?;
        let (raw, pk) = m.frame_bytes(jparse(r#"{"width":640,"height":400,"eye":[0,12,16],"target":[0,0,0]}"#))?;
        std::fs::write(d.join("budget.png"), &raw).map_err(|e| e.to_string())?;
        frame = at(&pk, "effects.frame").cloned().unwrap_or(Json::Null);
        let drawn = at(&frame, "particles.drawn").and_then(Json::as_u64).unwrap_or(u64::MAX);
        let p_thinned = at(&frame, "particles.thinned").and_then(Json::as_u64).unwrap_or(0);
        let over_p = frame.get("over_particles").and_then(Json::as_bool) == Some(true);
        let over_f = frame.get("over_fill").and_then(Json::as_bool) == Some(true);
        let decals = frame.get("decals").and_then(Json::as_u64).unwrap_or(u64::MAX);
        let skipped = frame.get("decals_skipped").and_then(Json::as_u64).unwrap_or(0);
        within = drawn <= 600;
        thinned = p_thinned > 0 && (over_p || over_f);
        decals_cap = decals <= 4 && skipped >= 6;
        let chk = m.json("vfx_check", jparse(r#"{"effect":"heavy"}"#))?;
        check_flags = chk.get("ok").and_then(Json::as_bool) == Some(false);
        let (ue, ub) = m.call_json("world_spawn", jparse(r#"{"shape":"group","name":"bad","vfx":"no_such_effect"}"#))?;
        unk_refused = ue && ub.to_string().contains("unknown_effect");
        t.check(within, format!("budgets: drawn {drawn} <= 600"));
        t.check(thinned, format!("budgets: thinned {p_thinned} > 0 (over_particles={over_p}, over_fill={over_f})"));
        t.check(decals_cap, format!("budgets: decals {decals} <= 4 and skipped {skipped} >= 6"));
        t.check(check_flags, "budgets: vfx_check flags heavy effect");
        t.check(unk_refused, "budgets: unknown effect name refused");
        edges = edge_probes(t, &mut m, &late)?;
        m.close();
    }
    let (_, log) = eng.stop()?;
    let ve = ProcEngine::validation_errors(&log);
    t.check(ve == Some(0), format!("budgets: validation errors {ve:?}"));
    Ok(Json::obj([
        ("frame", frame),
        ("drawn_within_budget", Json::Bool(within)),
        ("thinned", Json::Bool(thinned)),
        ("decals_capped", Json::Bool(decals_cap)),
        ("check_flags_heavy", Json::Bool(check_flags)),
        ("unknown_effect_refused", Json::Bool(unk_refused)),
        ("edges", edges),
        ("validation_errors", ve.map_or(Json::Null, |n| Json::Num(n as f64))),
    ]))
}

fn part_bounds(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let d = out.join("bounds");
    let fx_dir = d.join("assets/fx");
    std::fs::create_dir_all(&fx_dir).map_err(|e| format!("{}: {e}", fx_dir.display()))?;
    std::fs::write(fx_dir.join("big.png"), png_solid(64, 64, [255, 255, 255, 255])).map_err(|e| e.to_string())?;
    for i in 0..70 {
        let p = fx_dir.join(format!("t{i}.png"));
        if !p.exists() {
            std::fs::write(&p, png_solid(8, 8, [200, 200, 255, 255])).map_err(|e| e.to_string())?;
        }
    }
    let assets_s = d.join("assets").to_string_lossy().into_owned();
    let caps_s = d.join("captures").to_string_lossy().into_owned();
    let worlds_s = d.join("worlds").to_string_lossy().into_owned();
    let flags = ["--headless", "--paused", "--lead", "alpha", "--adapter", ADAPTER, "--assets", &assets_s, "--captures", &caps_s, "--worlds", &worlds_s];
    let mut eng = ProcEngine::start(exe, port, &d.join("engine.log"), &flags, &d)?;
    let mut res = empty_obj();
    {
        let mut a = eng.mcp("vfx-bounds-a")?;
        let mut b = eng.mcp("vfx-bounds-b")?;
        a.hello("alpha", "lead", None)?;
        b.hello("beta", "builder", None)?;
        let budget = a.json("vfx_info", empty_obj())?.get("budget").cloned().unwrap_or(Json::Null);
        let max_work = budget.get("max_work").and_then(Json::as_u64).unwrap_or(0);
        let fill_cap = budget.get("fill_cap").and_then(Json::as_f64).unwrap_or(0.0);
        let decal_fill_cap = budget.get("decal_fill_cap").and_then(Json::as_f64).unwrap_or(0.0);
        a.json("world_batch", jparse(r#"{"ops":[{"op":"spawn","shape":"cube","name":"ground","position":[0,-0.5,0],"scale":[40,1,40],"tags":["ground"]}]}"#))?;

        // 1. Bounded preview.
        let noisy = jparse(r#"{"definition":{"emitters":[{"name":"a","rate":2000,"lifetime":10,"size":0.05,"speed":[0,2],"shape":{"kind":"sphere","radius":2},"noise":{"strength":1},"collide":{"plane":-1,"mode":"stick"},"gravity":[0,-10,0]},{"name":"b","rate":2000,"lifetime":10,"size":0.05,"speed":[0,2],"shape":{"kind":"sphere","radius":2},"noise":{"strength":1},"collide":{"plane":-1,"mode":"stick"},"gravity":[0,-10,0]}]},"params":{"rate":10},"frames":16,"tile":160}"#);
        let t0 = Instant::now();
        let (pe, pj) = a.call_json("vfx_preview", noisy)?;
        let took = t0.elapsed().as_secs_f64();
        let pframes = if pe { Vec::new() } else { pj.get("frames").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default() };
        let preview_work = !pframes.is_empty() && pframes.iter().all(|f| f.get("work").and_then(Json::as_u64).unwrap_or(u64::MAX) <= 2 * max_work);
        t.check(preview_work, "bounds: preview work bounded to 2 * max_work");
        t.check(took < 5.0, format!("bounds: preview fast ({took:.2} s < 5 s)"));
        res.set("preview_work_bounded", Json::Bool(preview_work));
        res.set("preview_fast", Json::Bool(took < 5.0));

        // 1b. Concurrent interleaved previews.
        let fire_prev = jparse(r#"{"effect":"fire","frames":6,"tile":128}"#);
        let alone = a.json("vfx_preview", fire_prev.clone())?.get("frames").cloned().unwrap_or(Json::Null);
        let (ra, rb) = std::thread::scope(|s| {
            let ta = s.spawn(|| a.call_json("vfx_preview", fire_prev.clone()));
            let tb = s.spawn(|| b.call_json("vfx_preview", fire_prev.clone()));
            (ta.join().expect("thread a"), tb.join().expect("thread b"))
        });
        let (ea, ja) = ra?;
        let (eb, jb) = rb?;
        let interleave = !ea && !eb && ja.get("frames") == Some(&alone) && jb.get("frames") == Some(&alone);
        t.check(interleave, "bounds: concurrent previews interleave identically");
        res.set("previews_interleave", Json::Bool(interleave));

        // 1c. Playtest preview outlives starter session.
        let mut st = eng.mcp("vfx-pt-starter")?;
        st.hello("pt-starter", "playtester", None)?;
        let spec = jparse(r#"{"spec":{"name":"preview_after_close","ticks":600,"steps":[{"at":300,"call":"vfx_preview","args":{"effect":"fire","frames":4,"tile":96}},{"at":300,"call":"world_list"}]},"wait_s":0}"#);
        let rid = st.json("playtest_run", spec)?.get("id").cloned().unwrap_or(Json::Null);
        st.close();
        let mut rep = Json::Null;
        for _ in 0..300 {
            rep = b.json("playtest_report", Json::obj([("id", rid.clone()), ("response_format", Json::from("detailed"))]))?;
            let status = text(&rep, "status");
            if status != Some("running") && status.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let outlived = text(&rep, "status") == Some("passed");
        t.check(outlived, format!("bounds: playtest preview outlives closed session (status={:?})", text(&rep, "status")));
        res.set("playtest_preview_outlives_session", Json::Bool(outlived));

        // 2. Fill capped after evaluation.
        a.json("vfx_set", jparse(r##"{"name":"spike","effect":{"emitters":[{"bursts":[{"count":300,"cycles":1}],"lifetime":1,"speed":0,"shape":{"kind":"sphere","radius":1},"size":[[0,0.05],[0.4,0.05],[0.45,4],[0.55,4],[0.6,0.05],[1,0.05]],"alpha":[[0,0],[0.1,1],[0.9,1],[1,0]],"color":"#606060","blend":"alpha"}]}}"##))?;
        let now = frame_of(&mut a, [0.0, 3.0, 8.0], [0.0, 1.0, 0.0])?.get("time_s").and_then(Json::as_f64).unwrap_or(0.0);
        a.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from("spiky")), ("position", Json::arr([0.0, 1.0, 0.0].into_iter().map(Json::Num))), ("vfx", Json::obj([("effect", Json::from("spike")), ("start", Json::Num(now - 0.5))]))]))?;
        let f = frame_of(&mut a, [0.0, 3.0, 8.0], [0.0, 1.0, 0.0])?;
        let fill_ok = f.get("fill_screens").and_then(Json::as_f64).unwrap_or(f64::MAX) <= fill_cap * 1.02 && at(&f, "particles.fill_thinned").and_then(Json::as_u64).unwrap_or(0) > 0;
        t.check(fill_ok, format!("bounds: fill capped after spike evaluation ({:?}, thinned={:?})", f.get("fill_screens"), at(&f, "particles.fill_thinned")));
        res.set("fill_capped_after_evaluation", Json::Bool(fill_ok));
        a.call("world_delete", jparse(r#"{"path":"/spiky"}"#))?;

        // 3. Library tag refused and claim holds.
        a.json("vfx_set", jparse(r##"{"name":"glow","effect":{"emitters":[{"rate":5,"color":"#00ff00"}]}}"##))?;
        a.json("claim_take", jparse(r#"{"path":"/vfx"}"#))?;
        let e1 = refusal(&mut b, "world_spawn", jparse(r#"{"shape":"group","name":"glow","tags":["vfx_effect"],"props":{"vfx_effect":{"emitters":[{"rate":50}]}}}"#))?;
        let e2 = refusal(&mut b, "world_batch", jparse(r#"{"ops":[{"op":"spawn","shape":"group","name":"b"},{"op":"spawn","shape":"group","name":"glow","parent":"/b","tags":["vfx_effect"],"props":{"vfx_effect":{"emitters":[{"rate":50}]}}}]}"#))?;
        let (e3, _) = b.call_json("vfx_set", jparse(r##"{"name":"glow","effect":{"emitters":[{"rate":50,"color":"#ff00ff"}]}}"##))?;
        let g = a.json("vfx_get", jparse(r#"{"name":"glow"}"#))?;
        let tag_refused = e1 == "reserved" && e2 == "reserved";
        let claim_holds = e3 && text(&g, "path") == Some("/vfx/glow") && text(&g, "effect.emitters.0.color") == Some("#00ff00");
        t.check(tag_refused, "bounds: vfx_effect tag outside /vfx refused (reserved)");
        t.check(claim_holds, "bounds: claim on /vfx protects effect definition");
        res.set("library_tag_refused", Json::Bool(tag_refused));
        res.set("library_claim_holds", Json::Bool(claim_holds));
        a.json("claim_release", jparse(r#"{"all":true}"#))?;

        // 4. Photosensitivity covers particles and instance params.
        let ps = refusal(&mut a, "vfx_set", jparse(r##"{"name":"strobe","effect":{"emitters":[{"bursts":[{"count":1,"cycles":0,"interval":0.1}],"lifetime":0.05,"size":2,"emissive":6,"color":"#ffffff","alpha":[[0,1],[1,1]],"blend":"additive"}]}}"##))? == "photosensitive";
        a.json("vfx_set", jparse(r##"{"name":"calm","effect":{"emitters":[{"bursts":[{"count":1,"cycles":0,"interval":0.25}],"lifetime":0.05,"size":0.05,"color":"#ffffff","alpha":[[0,1],[1,1]],"blend":"additive"}]}}"##))?;
        let pps = refusal(&mut a, "world_spawn", jparse(r#"{"shape":"group","name":"loud","vfx":{"effect":"calm","params":{"size":20,"rate":4}}}"#))? == "photosensitive";
        t.check(ps && pps, format!("bounds: particle strobe ({ps}) and params strobe ({pps}) refused"));
        res.set("particle_strobe_refused", Json::Bool(ps));
        res.set("params_strobe_refused", Json::Bool(pps));

        // 5. Case aliases share one texture; texture budget capped at 64 + 8.
        let names = ["fx/big.png", "FX/big.png", "fx/BIG.png", "Fx/Big.png", "fX/bIg.png"];
        let before = at(&a.json("vfx_info", empty_obj())?, "textures.loaded").and_then(Json::as_u64).unwrap_or(0);
        let ops: Vec<Json> = names.iter().enumerate().map(|(i, n)| {
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from(format!("al{i}").as_str())), ("position", Json::arr([i as f64 * 0.5 - 1.0, 0.0, 0.0].into_iter().map(Json::Num))), ("decal", Json::obj([("texture", Json::from(*n))]))])
        }).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        frame_of(&mut a, [0.0, 5.0, 5.0], [0.0, 0.0, 0.0])?;
        let loaded = at(&a.json("vfx_info", empty_obj())?, "textures.loaded").and_then(Json::as_u64).unwrap_or(0);
        let aliases_ok = if cfg!(windows) { loaded == before + 1 } else { true };
        t.check(aliases_ok, format!("bounds: case aliases share one texture (before={before}, after={loaded})"));
        res.set("aliases_share_one_texture", Json::Bool(aliases_ok));
        let dels: Vec<Json> = (0..names.len()).map(|i| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/al{i}").as_str()))])).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(dels))]))?;
        let tx_ops: Vec<Json> = (0..70).map(|i| {
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from(format!("tx{i}").as_str())), ("position", Json::arr([(i % 10) as f64 - 5.0, 0.0, (i / 10) as f64 - 3.0].into_iter().map(Json::Num))), ("decal", Json::obj([("texture", Json::from(format!("fx/t{i}.png").as_str()))]))])
        }).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(tx_ops))]))?;
        frame_of(&mut a, [0.0, 12.0, 8.0], [0.0, 0.0, 0.0])?;
        let info = a.json("vfx_info", empty_obj())?;
        let tex_loaded = at(&info, "textures.loaded").and_then(Json::as_u64).unwrap_or(u64::MAX);
        let has_tb = at(&info, "capture.problems").and_then(Json::as_array).is_some_and(|arr| arr.iter().any(|p| p.as_str().is_some_and(|s| s.contains("texture_budget"))));
        let tex_cap = tex_loaded <= 72 && has_tb;
        t.check(tex_cap, format!("bounds: textures capped ({tex_loaded} <= 72, budget problem={has_tb})"));
        res.set("textures_capped", Json::Bool(tex_cap));
        let tx_del: Vec<Json> = (0..70).map(|i| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/tx{i}").as_str()))])).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(tx_del))]))?;

        // 6. CPU work capped.
        a.json("vfx_set", jparse(r##"{"name":"dear","effect":{"emitters":[{"rate":300,"lifetime":5,"size":0.05,"speed":[0,2],"color":"#383838","shape":{"kind":"sphere","radius":1.5},"noise":{"strength":1},"gravity":[0,-10,0],"collide":{"plane":-0.9,"mode":"stick"}}]}}"##))?;
        let dear_ops: Vec<Json> = (0..16).map(|i| {
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from(format!("dear{i}").as_str())), ("position", Json::arr([(i % 4) as f64 - 1.5, 1.0, (i / 4) as f64 - 1.5].into_iter().map(Json::Num))), ("vfx", Json::from("dear"))])
        }).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(dear_ops))]))?;
        step_ticks(&mut a, 200)?;
        let f = frame_of(&mut a, [4.0, 4.0, 6.0], [0.0, 0.5, 0.0])?;
        let work_ok = at(&f, "work.done").and_then(Json::as_u64).unwrap_or(u64::MAX) <= 2 * max_work && at(&f, "work.over").and_then(Json::as_bool) == Some(true);
        t.check(work_ok, format!("bounds: work capped ({:?})", f.get("work")));
        res.set("work_capped", Json::Bool(work_ok));
        let dear_del: Vec<Json> = (0..16).map(|i| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/dear{i}").as_str()))])).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(dear_del))]))?;

        // 7. Decal fill capped.
        let big_ops: Vec<Json> = (0..12).map(|i| {
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from(format!("big{i}").as_str())), ("position", Json::arr([0.0, 0.0, 0.0].into_iter().map(Json::Num))), ("scale", Json::arr([12.0, 1.0, 12.0].into_iter().map(Json::Num))), ("decal", Json::obj([("texture", Json::from("rune_circle")), ("mode", Json::from("lit"))]))])
        }).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(big_ops))]))?;
        let f = frame_of(&mut a, [0.0, 4.0, 4.0], [0.0, 0.0, 0.0])?;
        let df_ok = f.get("decals").and_then(Json::as_u64).unwrap_or(u64::MAX) <= 1 || f.get("decal_fill_screens").and_then(Json::as_f64).unwrap_or(f64::MAX) <= decal_fill_cap * 1.01;
        t.check(df_ok, format!("bounds: decal fill capped (decals={:?}, fill={:?})", f.get("decals"), f.get("decal_fill_screens")));
        res.set("decal_fill_capped", Json::Bool(df_ok));
        let big_del: Vec<Json> = (0..12).map(|i| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/big{i}").as_str()))])).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(big_del))]))?;

        // 9. One big near particle skips instead of stopping all.
        a.json("vfx_set", jparse(r##"{"name":"puff","effect":{"emitters":[{"bursts":[{"count":1}],"lifetime":10,"speed":0,"size":6,"color":"#808080","blend":"alpha","alpha":[[0,0.5],[1,0.5]]}]}}"##))?;
        a.json("vfx_set", jparse(r##"{"name":"dots","effect":{"emitters":[{"rate":200,"lifetime":5,"speed":[0.5,1],"size":0.05,"color":"#ffaa00","emissive":2,"alpha":[[0,0],[0.1,1],[1,0]]}]}}"##))?;
        let now = frame_of(&mut a, [0.0, 1.0, 2.5], [0.0, 1.0, -6.0])?.get("time_s").and_then(Json::as_f64).unwrap_or(0.0);
        let ops = Json::arr([
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from("dots")), ("position", Json::arr([0.0, 1.0, -6.0].into_iter().map(Json::Num))), ("vfx", Json::obj([("effect", Json::from("dots")), ("start", Json::Num(now - 6.0))]))]),
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from("puff")), ("position", Json::arr([0.0, 1.0, 0.0].into_iter().map(Json::Num))), ("vfx", Json::obj([("effect", Json::from("puff")), ("start", Json::Num(now - 1.0))]))]),
        ]);
        a.json("world_batch", Json::obj([("ops", ops)]))?;
        let f = frame_of(&mut a, [0.0, 1.0, 2.5], [0.0, 1.0, -6.0])?;
        let thinned_n = at(&f, "particles.fill_thinned").and_then(Json::as_f64).unwrap_or(f64::MAX);
        let live_n = at(&f, "particles.live").and_then(Json::as_f64).unwrap_or(0.0);
        let skip_ok = thinned_n < 0.5 * live_n;
        t.check(skip_ok, format!("bounds: fill skips one big puff (thinned={thinned_n}, live={live_n})"));
        res.set("fill_skips_one_big", Json::Bool(skip_ok));
        a.json("world_batch", jparse(r#"{"ops":[{"op":"delete","path":"/dots"},{"op":"delete","path":"/puff"}]}"#))?;

        // 10. Legal costly effect validated quickly.
        let emitters: Vec<Json> = (0..8).map(|k| {
            let bursts: Vec<Json> = (0..8).map(|_| jparse(r#"{"count":1,"cycles":0,"interval":0.008333334}"#)).collect();
            Json::obj([("name", Json::from(format!("e{k}").as_str())), ("bursts", Json::Arr(bursts)), ("lifetime", Json::Num(6.0)), ("size", Json::Num(0.01)), ("color", Json::from("#101010"))])
        }).collect();
        let t0 = Instant::now();
        let (ce, _) = a.call_json("vfx_set", Json::obj([("name", Json::from("costly")), ("effect", Json::obj([("emitters", Json::Arr(emitters))]))]))?;
        let costly_s = t0.elapsed().as_secs_f64();
        let costly_ok = !ce && costly_s < 1.0;
        t.check(costly_ok, format!("bounds: costly vfx_set fast ({costly_s:.3} s < 1 s)"));
        res.set("costly_vfx_set_fast", Json::Bool(costly_ok));

        // 11. vfx_set re-checks instances; loaded flashing caught by watch.
        a.json("vfx_set", jparse(r##"{"name":"e1","effect":{"emitters":[{"rate":1,"lifetime":1,"size":0.05,"color":"#202020"}]}}"##))?;
        a.json("world_spawn", jparse(r#"{"shape":"group","name":"inst","position":[0,1,0],"vfx":{"effect":"e1","params":{"size":10}}}"#))?;
        let small = r##"{"emitters":[{"bursts":[{"count":1,"cycles":0,"interval":0.1}],"lifetime":0.05,"size":0.15,"emissive":6,"color":"#ffffff","alpha":[[0,1],[1,1]]}]}"##;
        let rechk = refusal(&mut a, "vfx_set", jparse(&format!(r#"{{"name":"e1","effect":{small}}}"#)))? == "photosensitive";
        t.check(rechk, "bounds: vfx_set re-checks existing instances");
        res.set("vfx_set_rechecks_instances", Json::Bool(rechk));
        a.call("world_delete", jparse(r#"{"path":"/inst"}"#))?;
        a.json("vfx_set", jparse(&format!(r#"{{"name":"small","effect":{small}}}"#)))?;
        a.json("world_spawn", jparse(r#"{"shape":"group","name":"inst2","position":[0,1,0],"vfx":{"effect":"small"}}"#))?;
        a.call("world_save", jparse(r#"{"name":"flashy","overwrite":true}"#))?;
        let wf = d.join("worlds/flashy/world.json");
        let orig = std::fs::read_to_string(&wf).map_err(|e| format!("{}: {e}", wf.display()))?;
        let edited = orig.replacen(r#""vfx":{"effect":"small""#, r#""vfx":{"effect":"small","params":{"size":10}"#, 1);
        std::fs::write(&wf, &edited).map_err(|e| format!("{}: {e}", wf.display()))?;
        a.json("world_load", jparse(r#"{"name":"flashy","force":true}"#))?;
        a.json("world_env", jparse(r##"{"tonemap":true,"background":"#000000"}"##))?;
        let f = frame_of(&mut a, [0.0, 1.0, 3.0], [0.0, 1.0, 0.0])?;
        let mut over_loaded = false;
        for _ in 0..45 {
            step_ticks(&mut a, 1)?;
            a.call("sight_frame", jparse(r#"{"width":320,"height":180,"eye":[0,1,3],"target":[0,1,0],"max_subjects":1}"#))?;
            if at(&a.json("vfx_info", empty_obj())?, "flash.capture.over").and_then(Json::as_bool) == Some(true) {
                over_loaded = true;
                break;
            }
        }
        let caught = edited != orig && f.get("rule_flashing").is_some() && over_loaded;
        t.check(caught, format!("bounds: loaded flashing params caught by watch (rule_flashing={}, over={over_loaded})", f.get("rule_flashing").is_some()));
        res.set("loaded_flashing_caught_by_watch", Json::Bool(caught));

        // 12. Refused texture retried when room opens.
        let rt_ops: Vec<Json> = (0..70).map(|i| {
            Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from(format!("rt{i}").as_str())), ("position", Json::arr([(i % 10) as f64 - 5.0, 0.0, (i / 10) as f64 - 3.0].into_iter().map(Json::Num))), ("decal", Json::obj([("texture", Json::from(format!("fx/t{i}.png").as_str()))]))])
        }).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(rt_ops))]))?;
        frame_of(&mut a, [0.0, 12.0, 8.0], [0.0, 0.0, 0.0])?;
        let rt_del: Vec<Json> = (0..20).map(|i| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/rt{i}").as_str()))])).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(rt_del))]))?;
        let mut last_f = Json::Null;
        for _ in 0..15 {
            last_f = frame_of(&mut a, [0.0, 12.0, 8.0], [0.0, 0.0, 0.0])?;
        }
        let retried = !last_f.get("problems").and_then(Json::as_array).is_some_and(|arr| arr.iter().any(|p| p.as_str().is_some_and(|s| s.contains("texture_budget"))));
        t.check(retried, "bounds: refused texture retried once room opens");
        res.set("refused_texture_retried", Json::Bool(retried));
        let rt_rest: Vec<Json> = (20..70).map(|i| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/rt{i}").as_str()))])).collect();
        a.json("world_batch", Json::obj([("ops", Json::Arr(rt_rest))]))?;

        // 8. Stale vfx_set conflict help.
        let ver = a.json("vfx_set", jparse(r#"{"name":"c1","effect":{"emitters":[{"rate":1}]}}"#))?.get("version").cloned().unwrap_or(Json::Null);
        a.json("vfx_set", jparse(r#"{"name":"c1","effect":{"emitters":[{"rate":2}]}}"#))?;
        let (ce, cb) = a.call_json("vfx_set", Json::obj([("name", Json::from("c1")), ("effect", jparse(r#"{"emitters":[{"rate":3}]}"#)), ("expect_version", ver)]))?;
        let cstr = cb.to_string();
        let conflict_ok = ce && cstr.contains("conflict") && cstr.contains("theirs");
        t.check(conflict_ok, "bounds: stale vfx_set returns conflict with theirs");
        res.set("conflict_help", Json::Bool(conflict_ok));
        a.close();
        b.close();
    }
    let (_, log) = eng.stop()?;
    let ve = ProcEngine::validation_errors(&log);
    t.check(ve == Some(0), format!("bounds: validation errors {ve:?}"));
    res.set("validation_errors", ve.map_or(Json::Null, |n| Json::Num(n as f64)));
    Ok(res)
}

fn strobe_pair(m: &mut Mcp, colour: &str, emissive: f64) -> Result<(), String> {
    let pulse = Json::obj([("emitters", Json::arr([Json::obj([
        ("bursts", Json::arr([jparse(r#"{"count":1,"cycles":0,"interval":0.4}"#)])),
        ("lifetime", Json::Num(0.12)),
        ("speed", Json::Num(0.0)),
        ("size", Json::Num(1.2)),
        ("color", Json::from(colour)),
        ("emissive", Json::Num(emissive)),
        ("alpha", jparse("[[0,1],[1,1]]")),
        ("texture", Json::from("soft")),
        ("blend", Json::from("additive")),
    ])]))]);
    m.json("vfx_set", Json::obj([("name", Json::from("pulse")), ("effect", pulse)]))?;
    let now = at(&m.json("vfx_info", empty_obj())?, "capture.time_s").and_then(Json::as_f64).unwrap_or(0.0);
    let ops = Json::arr([
        jparse(r##"{"op":"spawn","shape":"cube","name":"backdrop","position":[0,1,-0.6],"scale":[6,4,0.2],"color":"#101010"}"##),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from("p1")), ("position", Json::arr([0.0, 1.0, 0.0].into_iter().map(Json::Num))), ("vfx", Json::obj([("effect", Json::from("pulse")), ("start", Json::Num(now))]))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from("p2")), ("position", Json::arr([0.0, 1.0, 0.0].into_iter().map(Json::Num))), ("vfx", Json::obj([("effect", Json::from("pulse")), ("start", Json::Num(now + 0.2))]))]),
    ]);
    m.json("world_batch", Json::obj([("ops", ops)]))?;
    Ok(())
}

fn part_watch(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let d = out.join("watch");
    let fx_dir = d.join("assets/fx");
    std::fs::create_dir_all(&fx_dir).map_err(|e| format!("{}: {e}", fx_dir.display()))?;
    std::fs::write(fx_dir.join("checker.png"), png::encode_rgba8(128, 64, &checker_rgba(128, 64, 90, 150), Level::Fast)).map_err(|e| e.to_string())?;
    let assets_s = d.join("assets").to_string_lossy().into_owned();
    let mut res = empty_obj();

    // 1. Capture strobe pair.
    let caps1 = d.join("captures").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(exe, port, &d.join("engine.log"), &["--headless", "--paused", "--adapter", ADAPTER, "--captures", &caps1], &d)?;
    let (alone_passes, cap_rep);
    {
        let mut m = eng.mcp("vfx-watch")?;
        m.json("world_env", jparse(r##"{"tonemap":true,"background":"#000000"}"##))?;
        alone_passes = refusal(&mut m, "vfx_check", jparse(r##"{"definition":{"emitters":[{"bursts":[{"count":1,"cycles":0,"interval":0.4}],"lifetime":0.12,"speed":0,"size":1.2,"color":"#ffffff","emissive":4,"alpha":[[0,1],[1,1]]}]}}"##))? == "accepted";
        strobe_pair(&mut m, "#ffffff", 4.0)?;
        let mut over_at = None;
        for i in 0..75u64 {
            step_ticks(&mut m, 1)?;
            m.call("sight_frame", jparse(r#"{"width":320,"height":180,"eye":[0,1,3],"target":[0,1,0],"max_subjects":1}"#))?;
            if at(&m.json("vfx_info", empty_obj())?, "flash.capture.over").and_then(Json::as_bool) == Some(true) && over_at.is_none() {
                over_at = Some(i);
            }
        }
        let watch = m.json("vfx_info", empty_obj())?.get("flash").cloned().unwrap_or(Json::Null);
        cap_rep = over_at.is_some() && watch.get("events").and_then(Json::as_array).is_some_and(|a| a.iter().any(|e| text(e, "source") == Some("capture")));
        m.close();
    }
    let (_, log1) = eng.stop()?;
    let ve1 = ProcEngine::validation_errors(&log1);
    t.check(alone_passes, "watch: single strobe pulse passes per-effect vfx_check");
    t.check(cap_rep, "watch: paired strobe reported in captures");
    t.check(ve1 == Some(0), format!("watch capture: validation errors {ve1:?}"));
    res.set("alone_passes", Json::Bool(alone_passes));
    res.set("capture_reported", Json::Bool(cap_rep));
    res.set("validation_errors", ve1.map_or(Json::Null, |n| Json::Num(n as f64)));

    // 2. Capture inverting checkerboard.
    let caps2 = d.join("captures_checker").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(exe, port, &d.join("engine_checker.log"), &["--headless", "--paused", "--adapter", ADAPTER, "--assets", &assets_s, "--captures", &caps2], &d)?;
    let cap_chk;
    {
        let mut m = eng.mcp("vfx-watch-checker")?;
        m.json("world_env", jparse(r##"{"tonemap":true,"background":"#000000"}"##))?;
        m.json("vfx_set", Json::obj([("name", Json::from("checker")), ("effect", jparse(CHECKER_FX))]))?;
        m.json("world_spawn", jparse(r#"{"shape":"group","name":"c","position":[0,1,0],"vfx":{"effect":"checker","start":0}}"#))?;
        let mut best = empty_obj();
        for _ in 0..60 {
            step_ticks(&mut m, 1)?;
            m.call("sight_frame", jparse(r#"{"width":320,"height":180,"eye":[0,1,0.7],"target":[0,1,0],"max_subjects":1}"#))?;
            let cap = at(&m.json("vfx_info", empty_obj())?, "flash.capture").cloned().unwrap_or(Json::Null);
            if cap.get("pattern_flashes").and_then(Json::as_u64).unwrap_or(0) >= best.get("pattern_flashes").and_then(Json::as_u64).unwrap_or(0) {
                best = cap;
            }
        }
        cap_chk = best.get("over").and_then(Json::as_bool) == Some(true) && best.get("pattern_flashes").and_then(Json::as_u64).unwrap_or(0) > 3;
        m.close();
    }
    let (_, log2) = eng.stop()?;
    let ve2 = ProcEngine::validation_errors(&log2);
    t.check(cap_chk, "watch: inverting checkerboard reported in captures");
    t.check(ve2 == Some(0), format!("watch checker capture: validation errors {ve2:?}"));
    res.set("capture_checker_reported", Json::Bool(cap_chk));
    res.set("validation_errors_checker", ve2.map_or(Json::Null, |n| Json::Num(n as f64)));

    // 3. Window dim strobe pair.
    let caps3 = d.join("captures_window").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(exe, port + 1, &d.join("engine_window.log"), &["--adapter", ADAPTER, "--size", "320x180", "--captures", &caps3], &d)?;
    let (win_rep, win_unsup);
    {
        let mut m = eng.mcp("vfx-watch-window")?;
        m.json("world_env", jparse(r##"{"tonemap":true,"background":"#000000"}"##))?;
        strobe_pair(&mut m, "#808080", 1.2)?;
        m.call("window_view", jparse(r#"{"eye":[0,1,3],"target":[0,1,0]}"#))?;
        std::thread::sleep(Duration::from_millis(2500));
        let perf = m.json("perf_frame", empty_obj())?;
        let watch = perf.get("flash").cloned().unwrap_or(Json::Null);
        win_rep = watch.get("events").and_then(Json::as_array).is_some_and(|a| a.iter().any(|e| text(e, "source") == Some("window"))) || at(&watch, "window.over").and_then(Json::as_bool) == Some(true);
        win_unsup = watch.get("window_unsupported").and_then(Json::as_bool) == Some(true);
        res.set("window_gpu_ms", flash_gpu_ms(perf.get("window").unwrap_or(&Json::Null)).map_or(Json::Null, Json::Num));
        m.json("world_batch", jparse(r#"{"ops":[{"op":"delete","path":"/p1"},{"op":"delete","path":"/p2"}]}"#))?;
        m.close();
    }
    let (_, log3) = eng.stop()?;
    let ve3 = ProcEngine::validation_errors(&log3);
    t.check(win_rep && !win_unsup, format!("watch: dim strobe reported in window (unsupported={win_unsup})"));
    t.check(ve3 == Some(0), format!("watch window: validation errors {ve3:?}"));
    res.set("window_reported", Json::Bool(win_rep));
    res.set("window_unsupported", Json::Bool(win_unsup));
    res.set("validation_errors_window", ve3.map_or(Json::Null, |n| Json::Num(n as f64)));

    // 4. Window inverting checkerboard.
    let caps4 = d.join("captures_window_checker").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(exe, port + 1, &d.join("engine_window_checker.log"), &["--adapter", ADAPTER, "--size", "320x180", "--assets", &assets_s, "--captures", &caps4], &d)?;
    let win_chk;
    {
        let mut m = eng.mcp("vfx-watch-window-checker")?;
        m.json("world_env", jparse(r##"{"tonemap":true,"background":"#000000"}"##))?;
        m.json("vfx_set", Json::obj([("name", Json::from("checker")), ("effect", jparse(CHECKER_FX))]))?;
        m.json("world_spawn", jparse(r#"{"shape":"group","name":"c","position":[0,1,0],"vfx":{"effect":"checker"}}"#))?;
        m.call("window_view", jparse(r#"{"eye":[0,1,0.7],"target":[0,1,0]}"#))?;
        let mut best = empty_obj();
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(100));
            let w = at(&m.json("perf_frame", empty_obj())?, "flash.window").cloned().unwrap_or(Json::Null);
            if w.get("pattern_flashes").and_then(Json::as_u64).unwrap_or(0) >= best.get("pattern_flashes").and_then(Json::as_u64).unwrap_or(0) {
                best = w;
            }
        }
        win_chk = best.get("over").and_then(Json::as_bool) == Some(true) && best.get("pattern_flashes").and_then(Json::as_u64).unwrap_or(0) > 3;
        m.call("world_delete", jparse(r#"{"path":"/c"}"#))?;
        m.close();
    }
    let (_, log4) = eng.stop()?;
    let ve4 = ProcEngine::validation_errors(&log4);
    t.check(win_chk, "watch: inverting checkerboard reported in window");
    t.check(ve4 == Some(0), format!("watch window checker: validation errors {ve4:?}"));
    res.set("window_checker_reported", Json::Bool(win_chk));
    res.set("validation_errors_window_checker", ve4.map_or(Json::Null, |n| Json::Num(n as f64)));

    // 5. Window narrow strobing bars at shift 0 and 16.
    let half_h = 10.0 * 0.577_350_269_189_625_7_f64;
    let y_of = |row: f64| (360.0 - row) / 360.0 * half_h;
    for shift in [0i32, 16i32] {
        let caps_b = d.join(format!("captures_bars_{shift}")).to_string_lossy().into_owned();
        let mut eng = ProcEngine::start(exe, port + 1, &d.join(format!("engine_bars_{shift}.log")), &["--adapter", ADAPTER, "--size", "1280x720", "--captures", &caps_b], &d)?;
        let mut over = false;
        {
            let mut m = eng.mcp("vfx-watch-bars")?;
            m.json("world_env", jparse(r##"{"tonemap":false,"background":"#000000","bloom":{"enabled":false}}"##))?;
            let mut ys = Vec::new();
            let mut ops = Vec::new();
            for (k, (r0, r1)) in [(320.0, 336.0), (352.0, 368.0), (384.0, 400.0)].into_iter().enumerate() {
                let ya = y_of(r0 + shift as f64 + 1.0);
                let yb = y_of(r1 + shift as f64 - 1.0);
                let yc = (ya + yb) * 0.5;
                ys.push(yc);
                ops.push(Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("bar{k}").as_str())),
                    ("position", Json::arr([0.0, yc, 0.0].into_iter().map(Json::Num))),
                    ("scale", Json::arr([30.0, ya - yb, 0.01].into_iter().map(Json::Num))),
                    ("color", Json::from("#808080")),
                    ("emissive", Json::Num(1.0)),
                ]));
            }
            m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
            m.call("window_view", jparse(r#"{"eye":[0,0,10],"target":[0,0,0],"fov_y_deg":60}"#))?;
            std::thread::sleep(Duration::from_millis(500));
            let t0 = Instant::now();
            let mut on = true;
            while t0.elapsed() < Duration::from_secs(2) {
                on = !on;
                let x = if on { 0.0 } else { 100.0 };
                let move_ops: Vec<Json> = ys.iter().enumerate().map(|(k, &yc)| {
                    Json::obj([("op", Json::from("set")), ("path", Json::from(format!("/bar{k}").as_str())), ("position", Json::arr([x, yc, 0.0].into_iter().map(Json::Num)))])
                }).collect();
                m.json("world_batch", Json::obj([("ops", Json::Arr(move_ops))]))?;
                std::thread::sleep(Duration::from_millis(50));
                if at(&m.json("perf_frame", empty_obj())?, "flash.window.over").and_then(Json::as_bool) == Some(true) {
                    over = true;
                }
            }
            m.close();
        }
        let (_, log_b) = eng.stop()?;
        let veb = ProcEngine::validation_errors(&log_b);
        t.check(over, format!("watch: strobing bars (shift {shift}) reported in 1280x720 window"));
        t.check(veb == Some(0), format!("watch bars_{shift}: validation errors {veb:?}"));
        res.set(format!("bars_{shift}_reported"), Json::Bool(over));
        res.set(format!("validation_errors_bars_{shift}"), veb.map_or(Json::Null, |n| Json::Num(n as f64)));
    }
    Ok(res)
}

struct Game<'m> {
    m: &'m mut Mcp,
    entries: Vec<Json>,
    next: usize,
}

impl<'m> Game<'m> {
    fn new(m: &'m mut Mcp) -> Result<Self, String> {
        let centre_path = root().join("games/sepulcra/data/layouts/centre.json");
        let raw = std::fs::read_to_string(&centre_path).map_err(|e| format!("{}: {e}", centre_path.display()))?;
        let doc = Json::parse(&raw).map_err(|e| format!("{}: {e}", centre_path.display()))?;
        let mut entries: Vec<Json> = WALLS.iter().map(|w| Json::obj([("wave", Json::Num(0.0)), ("wall", Json::from(*w))])).collect();
        if let Some(cmds) = doc.get("commands").and_then(Json::as_array) {
            entries.extend(cmds.iter().cloned());
        }
        Ok(Self { m, entries, next: 0 })
    }

    fn state(&mut self, args: Json) -> Result<Json, String> {
        self.m.json("play_state", args)
    }

    fn drive(&mut self) -> Result<(), String> {
        let mut st = self.state(empty_obj())?;
        while self.next < self.entries.len() {
            let e = &self.entries[self.next];
            if st.get("wave").and_then(Json::as_u64).unwrap_or(0) < e.get("wave").and_then(Json::as_u64).unwrap_or(0) {
                return Ok(());
            }
            let args = if let Some(stone) = e.get("place") {
                Json::obj([("action", Json::from("place")), ("stone", stone.clone()), ("cell", e.get("at").cloned().unwrap_or(Json::Null))])
            } else if let Some(cell) = e.get("wall") {
                Json::obj([("action", Json::from("wall")), ("cell", cell.clone())])
            } else if let Some(cell) = e.get("upgrade") {
                Json::obj([("action", Json::from("upgrade")), ("cell", cell.clone())])
            } else if e.get("call_wave").is_some() {
                Json::obj([("action", Json::from("call_wave"))])
            } else {
                self.next += 1;
                continue;
            };
            let (is_err, body) = self.m.call_json("play_command", args)?;
            if is_err && body.to_string().contains("not_enough_dust") {
                return Ok(());
            }
            self.next += 1;
            st = self.state(empty_obj())?;
        }
        Ok(())
    }

    fn step(&mut self, mut n: u64) -> Result<(), String> {
        while n > 0 {
            let k = n.min(300);
            step_ticks(self.m, k)?;
            n -= k;
        }
        Ok(())
    }
}

fn part_sepulcra(t: &mut Tally<'_>, game: &Path, port: u64, out: &Path) -> Result<Json, String> {
    let d = out.join("sepulcra");
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let caps_s = d.join("captures").to_string_lossy().into_owned();
    let mut res = empty_obj();
    let flags = ["--adapter", ADAPTER, "--size", "1280x720", "--captures", &caps_s, "--", "--seed", "7", "--mute", "--title", "off"];
    let mut eng = ProcEngine::start(game, port + 1, &d.join("engine.log"), &flags, &d)?;
    {
        let mut m = eng.mcp("vfx-sepulcra")?;
        if let Some(gpu) = text(&m.json("engine_info", empty_obj())?, "gpu.name") {
            res.set("gpu", Json::from(gpu));
        }
        m.call("time_control", jparse(r#"{"action":"pause"}"#))?;
        m.json("play_new", jparse(r#"{"seed":"7"}"#))?;
        let mut g = Game::new(&mut m)?;
        g.drive()?;
        let mut caps = Vec::new();
        let capture = |g: &mut Game<'_>, caps: &mut Vec<Json>, label: &str, eye: [f64; 3], target: [f64; 3], fov: f64, overlays: Json| -> Result<(), String> {
            let pk = g.m.frame(Json::obj([
                ("width", Json::Num(1280.0)),
                ("height", Json::Num(720.0)),
                ("eye", Json::arr(eye.into_iter().map(Json::Num))),
                ("target", Json::arr(target.into_iter().map(Json::Num))),
                ("fov_y_deg", Json::Num(fov)),
                ("max_subjects", Json::Num(4.0)),
                ("overlays", overlays),
            ]))?;
            let fx_n = at(&pk, "effects.effects").and_then(Json::as_array).map_or(0, <[Json]>::len);
            let dec_n = at(&pk, "effects.decals").and_then(Json::as_array).map_or(0, <[Json]>::len);
            caps.push(Json::obj([("label", Json::from(label)), ("effects", Json::Num(fx_n as f64)), ("decals", Json::Num(dec_n as f64))]));
            Ok(())
        };

        g.step(20)?;
        capture(&mut g, &mut caps, "build", [16.0, 14.0, 20.0], [1.0, 0.0, 1.0], 40.0, Json::arr([] as [Json; 0]))?;
        loop {
            let st = g.state(empty_obj())?;
            if text(&st, "outcome") != Some("running") || (st.get("wave").and_then(Json::as_u64).unwrap_or(0) >= 4 && st.get("enemies").and_then(Json::as_u64).unwrap_or(0) >= 10) {
                break;
            }
            g.drive()?;
            g.step(30)?;
        }
        g.m.call("time_control", jparse(r#"{"action":"resume"}"#))?;
        std::thread::sleep(Duration::from_secs(6));
        let perf = g.m.json("perf_frame", empty_obj())?;
        let info = g.m.json("vfx_info", empty_obj())?;
        g.m.call("time_control", jparse(r#"{"action":"pause"}"#))?;
        let watch = perf.get("flash").cloned().unwrap_or(Json::Null);
        let win_over = at(&watch, "window.over").and_then(Json::as_bool) == Some(true);
        let win_ev = watch.get("events").and_then(Json::as_array).is_some_and(|a| a.iter().any(|e| text(e, "source") == Some("window")));
        let calm = !win_over && !win_ev;
        t.check(calm, "sepulcra: calm session does not trip flash watch");
        res.set("calm", Json::Bool(calm));
        res.set("vfx_window", info.get("window").cloned().unwrap_or(Json::Null));
        capture(&mut g, &mut caps, "wave_overview", [38.0, 27.0, 52.0], [0.0, -9.0, 1.0], 45.0, Json::arr([] as [Json; 0]))?;
        capture(&mut g, &mut caps, "wave_close", [14.0, 12.0, 20.0], [0.0, 0.0, 2.0], 45.0, Json::arr([Json::from("effects")]))?;
        capture(&mut g, &mut caps, "wave_close_plain", [14.0, 12.0, 20.0], [0.0, 0.0, 2.0], 45.0, Json::arr([] as [Json; 0]))?;
        let enemies = g.state(jparse(r#"{"include":["enemies"],"limit":200}"#))?;
        if let Some(wraith) = at(&enemies, "enemies.items").and_then(Json::as_array).and_then(|a| a.iter().find(|e| text(e, "kind") == Some("wraith"))) {
            if let (Some(x), Some(y), Some(z)) = (at(wraith, "pos.0").and_then(Json::as_f64), at(wraith, "pos.1").and_then(Json::as_f64), at(wraith, "pos.2").and_then(Json::as_f64)) {
                capture(&mut g, &mut caps, "wraith", [x + 6.0, y + 4.0, z + 7.0], [x, y + 1.0, z], 50.0, Json::arr([] as [Json; 0]))?;
            }
        }
        let any_effects = caps.iter().any(|c| c.get("effects").and_then(Json::as_u64).unwrap_or(0) > 0);
        t.check(any_effects, "sepulcra: captures recorded active effects");
        res.set("captures", Json::Arr(caps));
        m.close();
    }
    let (_, slog) = eng.stop()?;
    let sve = ProcEngine::validation_errors(&slog);
    t.check(sve == Some(0), format!("sepulcra windowed: validation errors {sve:?}"));
    res.set("validation_errors", sve.map_or(Json::Null, |n| Json::Num(n as f64)));

    // Headless hash parity across 40 checkpoints.
    type HashStep = (Option<u64>, Option<String>, Option<String>);
    let mut seqs: BTreeMap<&str, Vec<HashStep>> = BTreeMap::new();
    for flag in ["on", "off"] {
        let dd = d.join(format!("hash_{flag}"));
        std::fs::create_dir_all(&dd).map_err(|e| format!("{}: {e}", dd.display()))?;
        let hcaps = dd.join("captures").to_string_lossy().into_owned();
        let hflags = ["--headless", "--paused", "--adapter", ADAPTER, "--vfx", flag, "--captures", &hcaps, "--", "--seed", "7", "--mute"];
        let mut e2 = ProcEngine::start(game, port + 2, &dd.join("engine.log"), &hflags, &dd)?;
        let mut seq = Vec::new();
        {
            let mut m = e2.mcp("vfx-hash")?;
            m.json("play_new", jparse(r#"{"seed":"7"}"#))?;
            let mut g = Game::new(&mut m)?;
            for _ in 0..40 {
                g.drive()?;
                g.step(30)?;
                let st = g.state(empty_obj())?;
                let wh = text(&g.m.json("world_hash", empty_obj())?, "state_hash").map(str::to_owned);
                seq.push((st.get("tick").and_then(Json::as_u64), text(&st, "state_hash").map(str::to_owned), wh));
                if flag == "on" && seq.len() % 10 == 0 {
                    g.m.frame(jparse(r#"{"width":320,"height":200,"eye":[16,14,20],"target":[1,0,1]}"#))?;
                }
            }
            m.close();
        }
        let (_, hlog) = e2.stop()?;
        let hve = ProcEngine::validation_errors(&hlog);
        t.check(hve == Some(0), format!("sepulcra hash_{flag}: validation errors {hve:?}"));
        res.set(format!("validation_errors_hash_{flag}"), hve.map_or(Json::Null, |n| Json::Num(n as f64)));
        seqs.insert(flag, seq);
    }
    let eq = seqs["on"] == seqs["off"];
    t.check(eq, "sepulcra: world+game hashes agree between --vfx on and off across 40 checkpoints");
    res.set("hash_on_equals_off", Json::Bool(eq));
    Ok(res)
}

pub fn vfx_check(cx: &mut Cx) -> Result<String, String> {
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
    let w = part_cosmetic(&mut t, &exe, port, &out)?;
    summary.set("world", w);
    let b = part_budgets(&mut t, &exe, port, &out)?;
    summary.set("budgets", b);
    let bo = part_bounds(&mut t, &exe, port, &out)?;
    summary.set("bounds", bo);
    let wa = part_watch(&mut t, &exe, port, &out)?;
    summary.set("watch", wa);
    let s = part_sepulcra(&mut t, &game, port, &out)?;
    summary.set("sepulcra", s);
    write_json(&out.join("summary.json"), &summary)?;
    t.finish("VFX cosmetic parity, repeatability, budgets, bounds, flash watch and Sepulcra verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checker_rgba_inverts_between_halves_and_world_ops_parse() {
        let img = checker_rgba(128, 64, 90, 150);
        assert_eq!(img.len(), 128 * 64 * 4);
        assert_eq!(&img[0..4], &[90, 90, 90, 255]);
        let right = (64 * 4) as usize;
        assert_eq!(&img[right..right + 4], &[150, 150, 150, 255]);
        assert_eq!(world_ops().as_array().map(<[Json]>::len), Some(11));
        assert!(jparse(CHECKER_FX).get("emitters").is_some());
    }

    #[test]
    fn flash_gpu_ms_sums_present_watch_passes() {
        let w = jparse(r#"{"gpu":{"passes":{"flash":0.1,"flash_cells":0.05,"other":2.0}}}"#);
        assert_eq!(flash_gpu_ms(&w), Some(0.15));
        assert_eq!(flash_gpu_ms(&jparse(r#"{"gpu":{"passes":{"other":2.0}}}"#)), None);
    }

    #[test]
    fn png_solid_writes_valid_png_signature_and_dimensions() {
        let p = png_solid(8, 8, [255, 255, 255, 255]);
        assert!(p.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&p[16..24], &[0, 0, 0, 8, 0, 0, 0, 8]);
    }
}
