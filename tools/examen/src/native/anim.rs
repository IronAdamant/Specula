//! `anim_check`: animation and textured-asset live check (M2 exit proof), ported from
//! `scripts/anim_check.py`.
//!
//! Exports a textured glTF creature (`specula-gltf`'s `textured_creature` example) into a copy of
//! Sepulcra's style/recipes/anims, starts three headless engines in sequence, and checks:
//! - `model_build` reports bones and clips for every rigged recipe and 3 mip-chained textures for
//!   the glTF asset,
//! - every creature is a sight subject on screen with zero capture warnings and no missing models,
//! - the same `time_s` twice renders identical pixels, and every creature moves across filmstrip
//!   times,
//! - a crossfade (`world_set` `anim` with `crossfade`) starts at the engine clock and moves the
//!   shambler across before/mid-fade/after captures,
//! - deleting and re-spawning the glTF creature re-imports and draws identically,
//! - anim survives `world_save`/`world_load` unchanged in the same session, after a restart, and
//!   after an edit elsewhere + second save + third engine restart (same world hash, identical
//!   pixels at fixed `time_s`, world time resumes, creatures keep moving in phase),
//! - an unknown clip (`moonwalk`) warns in both reply and capture packet,
//! - zero validation errors at each engine shutdown.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use specula_core::png::{self, Image};
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const TIMES: [f64; 5] = [0.0, 0.35, 0.7, 1.05, 1.4];

type CreatureSpec = (&'static str, &'static str, &'static str, f64, [f64; 3], f64);
type PropSpec = (&'static str, Option<(&'static str, f64)>, [f64; 3]);

/// `(entity name, model source, clip, speed, position, yaw_deg)`.
const CREATURES: [CreatureSpec; 6] = [
    ("gltf_shambler", "imported/shambler_tex.glb", "walk", 1.0, [-3.6, 0.0, 0.5], 20.0),
    ("shambler", "recipes/shambler.json", "attack", 1.0, [-1.6, 0.0, 0.3], 10.0),
    ("runner", "recipes/skeleton_runner.json", "sprint", 1.0, [0.2, 0.0, 0.6], -10.0),
    ("wraith", "recipes/wraith.json", "swoop", 1.0, [2.0, 0.0, 0.2], -15.0),
    ("fallen", "recipes/shambler.json", "death", 1.0, [4.0, 0.0, 0.5], -30.0),
    ("colossus", "recipes/bone_colossus.json", "walk", 0.8, [6.5, 0.0, -6.5], -35.0),
];

const PROPS: [PropSpec; 6] = [
    ("recipes/tombstone.json", None, [-4.5, 0.0, -4.0]),
    ("recipes/tombstone.json", None, [-1.5, 0.0, -4.6]),
    ("recipes/warding_stone.json", Some(("tier", 2.0)), [2.0, 0.0, -4.2]),
    ("recipes/brazier_cairn.json", None, [6.0, 0.0, -3.5]),
    ("recipes/rune_pillar.json", Some(("tier", 1.0)), [10.5, 0.0, -4.5]),
    ("recipes/graveyard_fence.json", None, [-8.0, 0.0, -6.0]),
];

const CAM_W: u32 = 1600;
const CAM_H: u32 = 900;
const CLOSE_W: u32 = 1200;
const CLOSE_H: u32 = 900;

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn night_env() -> Json {
    let elev = 32.0_f64.to_radians();
    let az = 60.0_f64.to_radians();
    let sun_dir = [elev.cos() * az.sin(), elev.sin(), elev.cos() * az.cos()];
    Json::obj([
        ("sun_direction", vec3(sun_dir)),
        ("sun_color", Json::from("#c9d6ff")),
        ("sun_intensity", Json::Num(1.4)),
        ("ambient_color", Json::from("#2a3448")),
        ("ambient_intensity", Json::Num(2.2)),
        ("exposure", Json::Num(1.15)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#0b1020")),
        (
            "shadow",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("distance", Json::Num(60.0)),
                ("resolution", Json::Num(4096.0)),
                ("softness", Json::Num(1.5)),
            ]),
        ),
        (
            "bloom",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("threshold", Json::Num(1.0)),
                ("intensity", Json::Num(0.6)),
            ]),
        ),
        ("fxaa", Json::Bool(true)),
        (
            "fog",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("density", Json::Num(0.012)),
                ("height", Json::Num(-1.0)),
                ("falloff", Json::Num(0.3)),
            ]),
        ),
        (
            "sky",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("ground", Json::from("#06080e")),
            ]),
        ),
    ])
}

fn cam_args(time_s: Option<f64>) -> Json {
    let mut pairs = vec![
        ("width", Json::Num(f64::from(CAM_W))),
        ("height", Json::Num(f64::from(CAM_H))),
        ("eye", vec3([1.2, 3.4, 10.5])),
        ("target", vec3([1.4, 2.2, -2.0])),
        ("fov_y_deg", Json::Num(50.0)),
        ("max_subjects", Json::Num(200.0)),
    ];
    if let Some(t) = time_s {
        pairs.push(("time_s", Json::Num(t)));
    }
    Json::obj(pairs)
}

fn close_args(time_s: f64) -> Json {
    Json::obj([
        ("time_s", Json::Num(time_s)),
        ("width", Json::Num(f64::from(CLOSE_W))),
        ("height", Json::Num(f64::from(CLOSE_H))),
        ("eye", vec3([-2.7, 1.6, 3.1])),
        ("target", vec3([-3.6, 0.85, 0.5])),
        ("fov_y_deg", Json::Num(40.0)),
        ("max_subjects", Json::Num(20.0)),
    ])
}

fn decode_png_file(path: &str) -> Result<Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    png::decode(&bytes).map_err(|e| format!("{path}: {e}"))
}

/// Subject `screen` rect `[x, y, w, h]` grown by `grow` of its size on each side as
/// `[x0, y0, x1, y1]`.
fn screen_box(subject: &Json, grow: f64) -> Option<[f64; 4]> {
    let r = subject.get("screen")?.as_array()?;
    if r.len() < 4 {
        return None;
    }
    let (x, y, w, h) = (r[0].as_f64()?, r[1].as_f64()?, r[2].as_f64()?, r[3].as_f64()?);
    let (gx, gy) = (w * grow, h * grow);
    Some([x - gx, y - gy, x + w + gx, y + h + gy])
}

/// Fraction of pixels inside `bx` (`[x0, y0, x1, y1]`) whose RGB differs by more than 8.
fn box_diff(a: &Image, b: &Image, bx: [f64; 4]) -> f64 {
    if a.width != b.width || a.height != b.height {
        return 1.0;
    }
    let (w, h) = (a.width as i64, a.height as i64);
    let x0 = (bx[0].trunc() as i64).clamp(0, w) as usize;
    let y0 = (bx[1].trunc() as i64).clamp(0, h) as usize;
    let x1 = (bx[2].trunc() as i64 + 1).clamp(0, w) as usize;
    let y1 = (bx[3].trunc() as i64 + 1).clamp(0, h) as usize;
    let uw = a.width as usize;
    let mut n: u64 = 0;
    let mut changed: u64 = 0;
    for y in y0..y1 {
        let row = y * uw * 4;
        for x in x0..x1 {
            let k = row + x * 4;
            n += 1;
            let dr = (i16::from(a.rgba[k]) - i16::from(b.rgba[k])).abs();
            let dg = (i16::from(a.rgba[k + 1]) - i16::from(b.rgba[k + 1])).abs();
            let db = (i16::from(a.rgba[k + 2]) - i16::from(b.rgba[k + 2])).abs();
            if dr.max(dg).max(db) > 8 {
                changed += 1;
            }
        }
    }
    changed as f64 / n.max(1) as f64
}

fn find_subject<'a>(frame: &'a Json, name: &str) -> Option<&'a Json> {
    frame
        .get("subjects")
        .and_then(Json::as_array)?
        .iter()
        .find(|s| text(s, "name") == Some(name))
}

fn has_warnings(frame: &Json) -> bool {
    frame
        .get("warnings")
        .and_then(Json::as_array)
        .is_some_and(|w| !w.is_empty())
}

fn scene_ops() -> Vec<Json> {
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/scene")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("quad")),
            ("path", Json::from("/scene/ground")),
            ("position", vec3([3.0, 0.0, -2.0])),
            ("scale", vec3([60.0, 1.0, 40.0])),
            ("color", Json::from("#4a525e")),
            ("roughness", Json::Num(0.9)),
        ]),
    ];
    for (i, &(src, param, pos)) in PROPS.iter().enumerate() {
        let params = match param {
            Some((k, v)) => Json::obj([(k, Json::Num(v))]),
            None => empty_obj(),
        };
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::Str(format!("/scene/prop_{i}"))),
            ("recipe", Json::from(src)),
            ("params", params),
            ("position", vec3(pos)),
        ]));
    }
    for &(name, src, clip, speed, pos, yaw) in &CREATURES {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::Str(format!("/scene/{name}"))),
            ("recipe", Json::from(src)),
            ("position", vec3(pos)),
            ("rotation_deg", vec3([0.0, yaw, 0.0])),
            (
                "anim",
                Json::obj([("clip", Json::from(clip)), ("speed", Json::Num(speed))]),
            ),
        ]));
    }
    ops
}

fn make_assets(out: &Path, cx: &mut Cx) -> Result<PathBuf, String> {
    let sepulcra = root().join("games").join("sepulcra").join("assets");
    let assets = out.join("assets");
    remove_tree(&assets)?;
    std::fs::create_dir_all(&assets).map_err(|e| format!("{}: {e}", assets.display()))?;
    copy_tree(&sepulcra.join("style.json"), &assets.join("style.json"))?;
    copy_tree(&sepulcra.join("recipes"), &assets.join("recipes"))?;
    copy_tree(&sepulcra.join("anims"), &assets.join("anims"))?;
    let imported = assets.join("imported");
    std::fs::create_dir_all(&imported).map_err(|e| format!("{}: {e}", imported.display()))?;
    let out_glb = imported.join("shambler_tex.glb");
    let output = Command::new("cargo")
        .args([
            "run",
            "-q",
            "-p",
            "specula-gltf",
            "--example",
            "textured_creature",
            "--",
        ])
        .arg(&sepulcra)
        .arg("shambler")
        .arg(&out_glb)
        .current_dir(root())
        .output()
        .map_err(|e| format!("running textured_creature example: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("exporting shambler failed: {stderr}"));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.trim();
    if !line.is_empty() {
        cx.say(line.to_owned());
    }
    Ok(assets)
}

fn query_shambler_anim(m: &mut Mcp) -> Result<Json, String> {
    let q = m.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/scene/shambler")),
            ("fields", Json::arr([Json::from("anim")])),
        ]),
    )?;
    at(&q, "items.0.anim")
        .cloned()
        .ok_or_else(|| format!("world_query /scene/shambler missing items.0.anim: {q}"))
}

fn run_engine1(
    m: &mut Mcp,
    t: &mut Tally<'_>,
    summary: &mut Json,
) -> Result<(Json, f64, f64, String, Image), String> {
    m.call(
        "agent_hello",
        Json::obj([
            ("name", Json::from("anim_check")),
            ("role", Json::from("checker")),
        ]),
    )?;
    m.call("world_env", night_env())?;

    // 1. Reports: bones and clips.
    let mut reports: Vec<(String, Json)> = Vec::new();
    for &(_name, src, clip, ..) in &CREATURES {
        if reports.iter().any(|(k, _)| k == src) {
            continue;
        }
        let r = m.json("model_build", Json::obj([("recipe", Json::from(src))]))?;
        let clips: Vec<&str> = r
            .get("clips")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|c| text(c, "name")).collect())
            .unwrap_or_default();
        let bones = r.get("bones").and_then(Json::as_u64).unwrap_or(0);
        let tex_count = r.get("textures").and_then(Json::as_array).map_or(0, <[Json]>::len);
        let (sx, sy, sz) = match (at(&r, "bounds.min"), at(&r, "bounds.max")) {
            (Some(lo), Some(hi)) => (
                at(hi, "0").and_then(Json::as_f64).unwrap_or(0.0)
                    - at(lo, "0").and_then(Json::as_f64).unwrap_or(0.0),
                at(hi, "1").and_then(Json::as_f64).unwrap_or(0.0)
                    - at(lo, "1").and_then(Json::as_f64).unwrap_or(0.0),
                at(hi, "2").and_then(Json::as_f64).unwrap_or(0.0)
                    - at(lo, "2").and_then(Json::as_f64).unwrap_or(0.0),
            ),
            _ => (0.0, 0.0, 0.0),
        };
        t.cx.say(format!(
            "{src:<34} {} bones {bones} clips {clips:?} textures {tex_count} size {sx:.1} x {sy:.1} x {sz:.1}",
            text(&r, "source").unwrap_or("?"),
        ));
        t.check(
            clips.contains(&clip) && bones > 0,
            format!("{src}: {bones} bones, clips include '{clip}'"),
        );
        reports.push((src.to_owned(), r));
    }
    let gltf_rep = reports
        .iter()
        .find(|(k, _)| k == "imported/shambler_tex.glb")
        .map(|(_, v)| v)
        .ok_or_else(|| "missing report for imported/shambler_tex.glb".to_owned())?;
    let tex_arr = gltf_rep
        .get("textures")
        .and_then(Json::as_array)
        .map_or(&[][..], |a| a);
    let gltf_ok = text(gltf_rep, "source") == Some("gltf")
        && tex_arr.len() == 3
        && tex_arr.iter().all(|tx| tx.get("mips").and_then(Json::as_u64) == Some(9));
    t.check(
        gltf_ok,
        format!(
            "glTF asset: source {:?}, textures {}",
            text(gltf_rep, "source"),
            Json::arr(tex_arr.iter().cloned())
        ),
    );
    summary.set("reports", Json::Obj(reports));

    // 2. Spawn scene.
    let ops = scene_ops();
    let expected_ops = ops.len() as u64;
    let res = m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    let applied = res.get("applied").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        applied == expected_ops,
        format!("world_batch spawned {applied} of {expected_ops}"),
    );

    // 3. Filmstrip.
    let mut filmstrip: Vec<Json> = Vec::new();
    let mut frames: Vec<Json> = Vec::new();
    for time_s in TIMES {
        let p = m.frame(cam_args(Some(time_s)))?;
        let png_path = text(&p, "image.path").unwrap_or("");
        let pkt_path = text(&p, "image.packet_path").unwrap_or("");
        filmstrip.push(Json::obj([
            ("time_s", Json::Num(time_s)),
            ("png", Json::from(png_path)),
            ("packet", Json::from(pkt_path)),
        ]));
        t.cx.say(format!(
            "t={time_s:<5} {png_path}  models {}  warnings {}",
            p.get("models").map_or_else(|| "null".to_owned(), Json::to_string),
            p.get("warnings").map_or_else(|| "[]".to_owned(), Json::to_string),
        ));
        frames.push(p);
    }
    for &(name, ..) in &CREATURES {
        let on_screen = find_subject(&frames[0], name)
            .and_then(|s| s.get("on_screen"))
            .and_then(Json::as_bool)
            == Some(true);
        t.check(on_screen, format!("{name} is a subject on screen"));
    }
    let warn_frames: Vec<String> = frames
        .iter()
        .filter(|f| has_warnings(f))
        .map(|f| f.get("warnings").map_or_else(|| "[]".to_owned(), Json::to_string))
        .collect();
    t.check(
        warn_frames.is_empty(),
        format!("no capture warnings: {warn_frames:?}"),
    );
    t.check(
        frames
            .iter()
            .all(|f| at(f, "models.missing").and_then(Json::as_u64) == Some(0)),
        "every model drawn",
    );
    let again = m.frame(cam_args(Some(TIMES[1])))?;
    let mut imgs: Vec<Image> = Vec::with_capacity(frames.len());
    for f in &frames {
        let p = text(f, "image.path").ok_or_else(|| "filmstrip frame missing image.path".to_owned())?;
        imgs.push(decode_png_file(p)?);
    }
    let same_path =
        text(&again, "image.path").ok_or_else(|| "repeat frame missing image.path".to_owned())?;
    let same_img = decode_png_file(same_path)?;
    let full = [0.0, 0.0, f64::from(CAM_W - 1), f64::from(CAM_H - 1)];
    t.check(
        box_diff(&imgs[1], &same_img, full) == 0.0,
        "the same time_s renders identical pixels",
    );
    for &(name, ..) in &CREATURES {
        let Some(sub) = find_subject(&frames[0], name) else {
            continue;
        };
        let Some(bx) = screen_box(sub, 0.3) else {
            continue;
        };
        let moved: Vec<f64> = (0..imgs.len() - 1)
            .map(|k| box_diff(&imgs[k], &imgs[k + 1], bx))
            .collect();
        let moved_r: Vec<String> = moved.iter().map(|v| format!("{v:.3}")).collect();
        let bx_r: Vec<i64> = bx.iter().map(|v| v.round() as i64).collect();
        t.cx.say(format!(
            "  {name:<14} box {bx_r:?}  changed between frames [{}]",
            moved_r.join(", ")
        ));
        t.check(
            moved.iter().filter(|&&d| d > 0.01).count() >= 2,
            format!("{name} moves across the filmstrip"),
        );
    }

    // Close-up of the imported textured creature.
    let mut first_close_png = String::new();
    for (idx, time_s) in [0.2, 0.75].into_iter().enumerate() {
        let p = m.frame(close_args(time_s))?;
        let png_path = text(&p, "image.path").unwrap_or("").to_owned();
        let pkt_path = text(&p, "image.packet_path").unwrap_or("");
        if idx == 0 {
            first_close_png = png_path.clone();
        }
        filmstrip.push(Json::obj([
            ("time_s", Json::Num(time_s)),
            ("closeup", Json::Bool(true)),
            ("png", Json::from(png_path.as_str())),
            ("packet", Json::from(pkt_path)),
        ]));
        t.cx.say(format!("closeup t={time_s}: {png_path}"));
    }
    summary.set("filmstrip", Json::Arr(filmstrip));

    // 4. Crossfade: shambler switches from attack to walk over 0.4 s.
    m.call(
        "world_set",
        Json::obj([
            ("path", Json::from("/scene/shambler")),
            (
                "anim",
                Json::obj([("clip", Json::from("walk")), ("crossfade", Json::Num(0.4))]),
            ),
        ]),
    )?;
    let anim = query_shambler_anim(m)?;
    let start = anim
        .get("start")
        .and_then(Json::as_f64)
        .ok_or_else(|| format!("shambler anim missing start: {anim}"))?;
    t.check(
        text(&anim, "from.clip") == Some("attack")
            && anim.get("crossfade").and_then(Json::as_f64) == Some(0.4),
        format!("crossfade recorded: {anim}"),
    );
    let mut crossfade_log: Vec<Json> = Vec::new();
    let mut shot_pkts: Vec<(&str, Json)> = Vec::new();
    let mut shot_imgs: Vec<(&str, Image)> = Vec::new();
    for (tag, time_s) in [
        ("before", start - 0.5),
        ("mid_fade", start + 0.2),
        ("after", start + 0.9),
    ] {
        let p = m.frame(cam_args(Some(time_s)))?;
        let png_path = text(&p, "image.path").unwrap_or("").to_owned();
        let pkt_path = text(&p, "image.packet_path").unwrap_or("");
        crossfade_log.push(Json::obj([
            ("tag", Json::from(tag)),
            ("time_s", Json::Num(time_s)),
            ("png", Json::from(png_path.as_str())),
            ("packet", Json::from(pkt_path)),
        ]));
        t.cx.say(format!("crossfade {tag} t={time_s:.2}: {png_path}"));
        shot_imgs.push((tag, decode_png_file(&png_path)?));
        shot_pkts.push((tag, p));
    }
    summary.set("crossfade", Json::Arr(crossfade_log));
    let bx = find_subject(&shot_pkts[0].1, "shambler")
        .and_then(|s| screen_box(s, 0.3))
        .ok_or_else(|| "shambler missing screen box in before crossfade capture".to_owned())?;
    let d_mid = box_diff(&shot_imgs[0].1, &shot_imgs[1].1, bx);
    let d_after = box_diff(&shot_imgs[1].1, &shot_imgs[2].1, bx);
    t.check(
        d_mid > 0.01 && d_after > 0.01,
        format!("the crossfade moves the shambler (before->mid {d_mid:.3}, mid->after {d_after:.3})"),
    );

    // Delete and re-spawn the imported glTF creature.
    m.call(
        "world_delete",
        Json::obj([("path", Json::from("/scene/gltf_shambler"))]),
    )?;
    m.frame(close_args(0.2))?;
    let (g_name, g_src, g_clip, g_speed, g_pos, g_yaw) = CREATURES[0];
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::Str(format!("/scene/{g_name}"))),
            ("recipe", Json::from(g_src)),
            ("position", vec3(g_pos)),
            ("rotation_deg", vec3([0.0, g_yaw, 0.0])),
            (
                "anim",
                Json::obj([("clip", Json::from(g_clip)), ("speed", Json::Num(g_speed))]),
            ),
        ]),
    )?;
    let back = m.frame(close_args(0.2))?;
    let back_path = text(&back, "image.path").unwrap_or("");
    let d = box_diff(
        &decode_png_file(&first_close_png)?,
        &decode_png_file(back_path)?,
        [0.0, 0.0, f64::from(CLOSE_W - 1), f64::from(CLOSE_H - 1)],
    );
    t.check(
        at(&back, "models.missing").and_then(Json::as_u64) == Some(0) && d < 0.002,
        format!("the textured asset spawned again draws as before ({d:.4} of pixels differ): {back_path}"),
    );

    // 5. Save and load preserve anim unchanged.
    let fixed_t = start + 1.3;
    let saved_shot = m.frame(cam_args(Some(fixed_t)))?;
    let saved_png_path =
        text(&saved_shot, "image.path").ok_or_else(|| "saved_shot missing image.path".to_owned())?;
    let saved_img = decode_png_file(saved_png_path)?;
    let info = m.json("engine_info", empty_obj())?;
    let saved_hash = text(&info, "world.state_hash")
        .ok_or_else(|| "engine_info missing world.state_hash".to_owned())?
        .to_owned();
    m.call("world_save", Json::obj([("name", Json::from("anim_check"))]))?;
    let loaded = m.json("world_load", Json::obj([("name", Json::from("anim_check"))]))?;
    let after = query_shambler_anim(m)?;
    t.check(
        after == anim,
        format!("anim survives save/load unchanged (starts are world time): {after}"),
    );
    let loaded_hash = text(&loaded, "state_hash").unwrap_or("");
    t.check(
        loaded_hash == saved_hash,
        format!("world_load gives the saved world hash ({loaded_hash} vs {saved_hash})"),
    );
    let same_session = m.frame(cam_args(Some(fixed_t)))?;
    let same_session_path = text(&same_session, "image.path").unwrap_or("");
    t.check(
        decode_png_file(same_session_path)? == saved_img,
        format!("the same pixels at time_s {fixed_t:.2} after world_load: {same_session_path}"),
    );
    summary.set(
        "save_load",
        Json::obj([
            ("time_s", Json::Num(fixed_t)),
            ("saved", Json::from(saved_png_path)),
            ("loaded", Json::from(same_session_path)),
        ]),
    );

    // Unknown clip warning in reply and capture.
    let reply = m.json(
        "world_set",
        Json::obj([
            ("path", Json::from("/scene/fallen")),
            ("anim", Json::from("moonwalk")),
        ]),
    )?;
    let warn_pkt = m.frame(cam_args(Some(1.0)))?;
    let warns = warn_pkt
        .get("warnings")
        .and_then(Json::as_array)
        .map_or(&[][..], |a| a);
    let anim_warn = text(&reply, "anim_warning").unwrap_or("");
    t.check(
        anim_warn.contains("moonwalk")
            && warns
                .iter()
                .any(|w| w.as_str().is_some_and(|s| s.contains("moonwalk"))),
        format!(
            "an unknown clip is reported: {anim_warn} / {}",
            Json::arr(warns.iter().cloned())
        ),
    );
    m.call(
        "world_set",
        Json::obj([
            ("path", Json::from("/scene/fallen")),
            (
                "anim",
                Json::obj([("clip", Json::from("death")), ("start", Json::Num(0.0))]),
            ),
        ]),
    )?;
    let perf = m.json("perf_frame", empty_obj())?;
    let models = perf.get("models").cloned().unwrap_or(Json::Null);
    t.cx.say(format!("perf models: {models}"));
    summary.set("models", models);
    Ok((anim, start, fixed_t, saved_hash, saved_img))
}

pub fn anim_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = make_assets(&out, cx)?;
    let worlds = out.join("worlds");
    remove_tree(&worlds)?;
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = worlds.to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--worlds",
        &worlds_s,
    ];
    let cwd = root();
    let mut t = Tally::new(cx);
    let mut summary = Json::obj([
        ("filmstrip", Json::arr([])),
        ("crossfade", Json::arr([])),
        ("reports", empty_obj()),
    ]);

    let (anim, start, fixed_t, saved_hash, saved_img) = {
        let mut eng = ProcEngine::start(&exe, cx_port(&t), &out.join("engine.log"), &args, &cwd)?;
        let res = (|| {
            let mut m = eng.mcp("anim-check")?;
            let out_v = run_engine1(&mut m, &mut t, &mut summary)?;
            m.close();
            Ok::<_, String>(out_v)
        })();
        let (_, log) = eng.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(errs == Some(0), format!("validation errors at shutdown: {errs:?}"));
        res?
    };

    // 6. Restart: world file records saved world time, load resumes from it.
    let resaved_t = {
        let mut eng2 = ProcEngine::start(&exe, cx_port(&t), &out.join("engine2.log"), &args, &cwd)?;
        let res = (|| -> Result<f64, String> {
            let mut m = eng2.mcp("anim-check")?;
            let reloaded = m.json("world_load", Json::obj([("name", Json::from("anim_check"))]))?;
            let rhash = text(&reloaded, "state_hash").unwrap_or("");
            t.check(
                rhash == saved_hash,
                format!("after a restart world_load gives the saved hash ({rhash} vs {saved_hash})"),
            );
            let loaded = query_shambler_anim(&mut m)?;
            t.check(
                loaded == anim,
                format!("after a restart the anim is unchanged: {loaded}"),
            );
            let restarted = m.frame(cam_args(Some(fixed_t)))?;
            let rpath = text(&restarted, "image.path").unwrap_or("");
            t.check(
                decode_png_file(rpath)? == saved_img,
                format!("after a restart the same pixels at time_s {fixed_t:.2}: {rpath}"),
            );
            let mut shots: Vec<Json> = Vec::with_capacity(3);
            for _ in 0..3 {
                shots.push(m.frame(cam_args(None))?);
                std::thread::sleep(Duration::from_millis(400));
            }
            let bx = find_subject(&shots[0], "shambler")
                .and_then(|s| screen_box(s, 0.3))
                .ok_or_else(|| "shambler missing screen box after restart".to_owned())?;
            let mut r_imgs: Vec<Image> = Vec::with_capacity(3);
            let mut r_paths: Vec<Json> = Vec::with_capacity(3);
            let mut times: Vec<f64> = Vec::with_capacity(3);
            for s in &shots {
                let p = text(s, "image.path").unwrap_or("");
                r_imgs.push(decode_png_file(p)?);
                r_paths.push(Json::from(p));
                times.push(s.get("time_s").and_then(Json::as_f64).unwrap_or(0.0));
            }
            let moved = [
                box_diff(&r_imgs[0], &r_imgs[1], bx),
                box_diff(&r_imgs[1], &r_imgs[2], bx),
            ];
            t.cx.say(format!(
                "after restart: anim {loaded}; captures at clock {times:?}; shambler changed [{:.3}, {:.3}]",
                moved[0], moved[1]
            ));
            t.check(
                moved.iter().all(|&m| m > 0.01),
                "after a restart and world_load the walk keeps moving (no freeze)",
            );
            t.check(
                times[0] >= start,
                format!(
                    "world time resumes from the save (capture at {:.2} s, the crossfade started at {start:.2} s)",
                    times[0]
                ),
            );
            let clock = m.json("time_control", Json::obj([("action", Json::from("info"))]))?;
            let info_clock = m.json("engine_info", empty_obj())?;
            let wt = clock.get("world_time_s").and_then(Json::as_f64).unwrap_or(-1.0);
            let secs = clock.get("seconds").and_then(Json::as_f64).unwrap_or(f64::INFINITY);
            let info_wt = at(&info_clock, "clock.world_time_s")
                .and_then(Json::as_f64)
                .unwrap_or(-1.0);
            t.check(
                wt >= times[2] && info_wt >= wt && secs < wt,
                format!("time_control and engine_info report world time ({wt:.2} s; engine clock {secs:.2} s)"),
            );
            summary.set("restart", Json::Arr(r_paths));
            m.call(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("path", Json::from("/marker")),
                    ("position", vec3([0.0, -40.0, 0.0])),
                ]),
            )?;
            m.call("world_save", Json::obj([("name", Json::from("anim_check"))]))?;
            let resaved = m.frame(cam_args(None))?;
            let rt = resaved.get("time_s").and_then(Json::as_f64).unwrap_or(0.0);
            m.close();
            Ok(rt)
        })();
        let (_, log) = eng2.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(
            errs == Some(0),
            format!("validation errors at the second shutdown: {errs:?}"),
        );
        res?
    };

    // 7. Third engine: creatures stay in phase after an edit elsewhere and second save.
    {
        let mut eng3 = ProcEngine::start(&exe, cx_port(&t), &out.join("engine3.log"), &args, &cwd)?;
        let res = (|| -> Result<(), String> {
            let mut m = eng3.mcp("anim-check")?;
            m.call("world_load", Json::obj([("name", Json::from("anim_check"))]))?;
            let third = query_shambler_anim(&mut m)?;
            t.check(
                third == anim,
                format!("after the second save and restart the anim is unchanged: {third}"),
            );
            let again = m.frame(cam_args(Some(fixed_t)))?;
            let apath = text(&again, "image.path").unwrap_or("");
            t.check(
                decode_png_file(apath)? == saved_img,
                format!("after an edit elsewhere, a save and a restart, the same pixels at time_s {fixed_t:.2}: {apath}"),
            );
            let now_pkt = m.frame(cam_args(None))?;
            let now_t = now_pkt.get("time_s").and_then(Json::as_f64).unwrap_or(-1.0);
            t.check(
                now_t >= resaved_t,
                format!("world time resumes from the second save ({now_t:.2} >= {resaved_t:.2})"),
            );
            m.close();
            Ok(())
        })();
        let (_, log) = eng3.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(
            errs == Some(0),
            format!("validation errors at the third shutdown: {errs:?}"),
        );
        res?;
    }

    let summary_path = out.join("anim_check.json");
    std::fs::write(&summary_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.cx.say(format!("summary: {}", summary_path.display()));
    t.finish("anim check: all checks passed".to_owned())
}

fn cx_port(t: &Tally<'_>) -> u64 {
    t.cx.port
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_box_grows_around_subject_rect() {
        let sub = Json::obj([("screen", Json::arr([10.0, 20.0, 100.0, 50.0].map(Json::Num)))]);
        assert_eq!(screen_box(&sub, 0.3), Some([-20.0, 5.0, 140.0, 85.0]));
        assert_eq!(screen_box(&empty_obj(), 0.3), None);
    }

    #[test]
    fn box_diff_respects_threshold_and_bounds() {
        let mut a = Image { width: 4, height: 4, rgba: vec![100; 4 * 4 * 4] };
        let mut b = a.clone();
        assert_eq!(box_diff(&a, &b, [0.0, 0.0, 3.0, 3.0]), 0.0);
        // Delta of exactly 8 is not counted; delta of 9 is counted.
        b.rgba[0] = 108;
        b.rgba[4] = 109;
        // Alpha-only change is ignored.
        a.rgba[11] = 255;
        b.rgba[11] = 0;
        let diff = box_diff(&a, &b, [0.0, 0.0, 1.0, 0.0]);
        assert!((diff - 0.5).abs() < 1e-9);
    }

    #[test]
    fn scene_ops_and_night_env_match_script() {
        let ops = scene_ops();
        assert_eq!(ops.len(), 2 + PROPS.len() + CREATURES.len());
        assert_eq!(text(&ops[0], "path"), Some("/scene"));
        assert_eq!(text(&ops[2], "recipe"), Some("recipes/tombstone.json"));
        assert_eq!(at(&ops[4], "params.tier").and_then(Json::as_u64), Some(2));
        assert_eq!(text(&ops[8], "path"), Some("/scene/gltf_shambler"));
        assert_eq!(text(&ops[13], "anim.clip"), Some("walk"));
        let env = night_env();
        assert_eq!(text(&env, "sun_color"), Some("#c9d6ff"));
        assert_eq!(at(&env, "shadow.resolution").and_then(Json::as_u64), Some(4096));
    }
}
