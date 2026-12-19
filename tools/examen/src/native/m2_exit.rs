//! `m2_exit_check`: the three exit criteria of ROADMAP.md's M2 as one repeatable check
//! (ported from `scripts/m2_exit.py`).
//!
//! 1. A lit, shadowed graveyard vignette with imported glTF and procedural recipe assets and
//!    animated characters under a moon with shadows, height fog, bloom, colour grading and SSAO:
//!    every model entity ready and drawn, bit-identical re-capture at the same `time_s`, moving
//!    pixels across the filmstrip, measured ground shadow darkening vs open ground, zero
//!    validation errors at shutdown.
//! 2. Sight reports 0 visible pixels for a fully hidden object behind a wall while a control box
//!    in view reports `visible_px > 0` (skipped cleanly when subjects carry no `visible_px`).
//! 3. Two 10,000-instance worlds (`mixed` and `tombstones`) spawned in 1,000-op batches hold
//!    `perf.example.toml`'s frame-level budgets on the Intel integrated GPU (discrete measured as
//!    reference), with zero validation errors at shutdown.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use specula_core::png::{self, Image};
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const SEPULCRA_REL: &str = "games/sepulcra/assets";
pub(crate) const PERF_TOML: &str = "perf.example.toml";

const MOON_ELEV_DEG: f64 = 22.0;
const MOON_XZ: [f64; 2] = [-0.92, -0.39];

const GROUND: &str = "#3d434d";

const FENCE_Z: f64 = -12.0;
const FENCE_X: &[f64] = &[-11.0, -9.0, -7.0, -5.0, -3.0, 3.0, 5.0, 7.0, 9.0, 11.0];

const HERO_WIDTH: u32 = 1600;
const HERO_HEIGHT: u32 = 900;
const HERO_EYE: [f64; 3] = [1.8, 1.7, 7.0];
const HERO_TARGET: [f64; 3] = [-0.4, 1.25, -3.0];
const HERO_FOV_Y_DEG: f64 = 46.0;
const HERO_TIME: f64 = 0.45;
const FILM_TIMES: &[f64] = &[0.0, 0.2, 0.4, 0.6, 0.8, 1.0];

const SHADOW_CASTERS: &[(&str, f64)] = &[("ward", 2.4), ("brazier", 2.27)];
const OPEN_GROUND: &[[f64; 3]] = &[[-2.0, 0.0, 1.0], [3.0, 0.0, 2.0]];

const GRID: usize = 100;
const PLOT: f64 = 1.6;
const TOMB_EVERY: usize = 5;
const FIELDS: &[(&str, usize)] = &[("mixed", TOMB_EVERY), ("tombstones", 1)];
const FIELD_EYE: [f64; 3] = [0.0, 9.0, 14.0];
const FIELD_TARGET: [f64; 3] = [0.0, 0.0, -45.0];

const FRAME_METRICS: &[&str] = &[
    "gpu_ms",
    "frame_pacing_p95_ms",
    "draw_calls",
    "triangles",
    "gpu_memory_mb",
    "pipelines_after_warm",
    "zone.frame/draw_list",
];

/// Returns true for budgets required by M2 criterion 3 and M3's exit proof.
pub(crate) fn is_frame_metric(metric: &str) -> bool {
    FRAME_METRICS.contains(&metric)
}

/// Counts other running `specula`/`sepulcra` processes (excluding `own_pid`).
#[cfg(windows)]
pub(crate) fn other_engines(own_pid: u32) -> usize {
    let pid_pat = format!("\"{own_pid}\"");
    let mut n = 0usize;
    for image in ["specula.exe", "sepulcra.exe"] {
        let filter = format!("IMAGENAME eq {image}");
        let Ok(out) = Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        n += text
            .lines()
            .filter(|line| line.starts_with('"') && !line.contains(&pid_pat))
            .count();
    }
    n
}

#[cfg(not(windows))]
pub(crate) fn other_engines(_own_pid: u32) -> usize {
    0
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1]), Json::Num(v[2])])
}

fn moon_dir() -> [f64; 3] {
    let elev = MOON_ELEV_DEG.to_radians();
    [
        elev.cos() * MOON_XZ[0],
        elev.sin(),
        elev.cos() * MOON_XZ[1],
    ]
}

fn night_env(shadows: bool) -> Json {
    Json::obj([
        ("sun_direction", vec3(moon_dir())),
        ("sun_color", Json::from("#c9d6ff")),
        ("sun_intensity", Json::Num(1.5)),
        ("ambient_color", Json::from("#2a3448")),
        ("ambient_intensity", Json::Num(1.6)),
        ("exposure", Json::Num(1.15)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#0b1020")),
        (
            "shadow",
            Json::obj([
                ("enabled", Json::Bool(shadows)),
                ("distance", Json::Num(40.0)),
                ("resolution", Json::Num(4096.0)),
                ("softness", Json::Num(1.5)),
            ]),
        ),
        (
            "bloom",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("threshold", Json::Num(1.0)),
                ("intensity", Json::Num(0.7)),
            ]),
        ),
        ("fxaa", Json::Bool(true)),
        (
            "sky",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("ground", Json::from("#06080e")),
            ]),
        ),
        (
            "fog",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("color", Json::from("#1c2334")),
                ("density", Json::Num(0.09)),
                ("falloff", Json::Num(0.3)),
                ("height", Json::Num(-1.0)),
                ("sun_scatter", Json::Num(0.35)),
            ]),
        ),
        (
            "grading",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("vibrance", Json::Num(-1.0)),
                ("lift", vec3([-0.01, -0.004, 0.012])),
                ("gain", vec3([1.03, 1.0, 0.97])),
                ("vignette", Json::Num(0.3)),
                ("vignette_radius", Json::Num(0.55)),
            ]),
        ),
        (
            "ssao",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("radius", Json::Num(0.6)),
                ("intensity", Json::Num(1.0)),
                ("samples", Json::Num(8.0)),
                ("resolution", Json::Num(0.5)),
            ]),
        ),
    ])
}

#[derive(Clone, Copy)]
struct PropSpec {
    name: &'static str,
    src: &'static str,
    tier: Option<u64>,
    pos: [f64; 3],
    yaw_deg: f64,
    light: Option<(f64, f64, &'static str, [f64; 3])>,
}

const PROPS: &[PropSpec] = &[
    PropSpec {
        name: "ward",
        src: "recipes/warding_stone.json",
        tier: Some(2),
        pos: [-2.4, 0.0, -1.2],
        yaw_deg: 12.0,
        light: Some((1.6, 5.0, "#3fe0d0", [0.0, 1.3, 0.9])),
    },
    PropSpec {
        name: "brazier",
        src: "recipes/brazier_cairn.json",
        tier: Some(2),
        pos: [2.3, 0.0, -1.4],
        yaw_deg: -20.0,
        light: Some((3.0, 8.0, "#ff9a4a", [0.0, 2.1, 0.0])),
    },
    PropSpec {
        name: "ward_gltf",
        src: "imported/warding_stone_t2.glb",
        tier: None,
        pos: [5.6, 0.0, -8.5],
        yaw_deg: -25.0,
        light: None,
    },
    PropSpec {
        name: "pillar",
        src: "recipes/rune_pillar.json",
        tier: Some(1),
        pos: [7.6, 0.0, -8.0],
        yaw_deg: -30.0,
        light: None,
    },
];

const TOMBS: &[([f64; 3], f64, u64, f64)] = &[
    ([-5.2, 0.0, -3.6], 8.0, 1, 0.6),
    ([-3.6, 0.0, -4.4], -6.0, 2, -0.4),
    ([-1.6, 0.0, -4.9], 4.0, 3, 1.0),
    ([0.6, 0.0, -5.4], -10.0, 4, 0.2),
    ([3.4, 0.0, -4.6], 12.0, 5, -0.8),
    ([-6.0, 0.0, -6.8], -4.0, 6, -1.0),
    ([-4.0, 0.0, -7.4], 10.0, 7, 0.5),
    ([-1.0, 0.0, -8.0], -8.0, 8, -0.3),
    ([1.8, 0.0, -7.8], 6.0, 9, 0.9),
    ([0.2, 0.0, -2.6], 18.0, 10, -0.6),
    ([-2.9, 0.0, 3.0], 28.0, 11, 1.0),
    ([-3.9, 0.0, 1.4], -14.0, 12, -0.7),
];

type CharacterSpec<'a> = (&'a str, &'a str, &'a str, f64, [f64; 3], f64);

const CHARACTERS: &[CharacterSpec<'_>] = &[
    ("shambler_gltf", "imported/shambler_tex.glb", "walk", 1.0, [-0.2, 0.0, 1.6], 18.0),
    ("runner", "recipes/skeleton_runner.json", "sprint", 1.0, [3.4, 0.0, 0.6], -35.0),
    ("wraith", "recipes/wraith.json", "float", 1.0, [-4.4, 0.3, -2.4], 25.0),
    ("shambler", "recipes/shambler.json", "attack", 1.0, [0.9, 0.0, -3.6], -10.0),
    ("colossus", "recipes/bone_colossus.json", "walk", 0.7, [-18.0, 0.0, -16.0], 50.0),
];

fn scene_ops() -> Vec<Json> {
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/vignette")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("quad")),
            ("path", Json::from("/vignette/ground")),
            ("position", vec3([0.0, 0.0, -8.0])),
            ("scale", vec3([120.0, 1.0, 120.0])),
            ("color", Json::from(GROUND)),
            ("roughness", Json::Num(0.95)),
        ]),
    ];
    for p in PROPS {
        let params = match p.tier {
            Some(t) => Json::obj([("tier", Json::Num(t as f64))]),
            None => empty_obj(),
        };
        let mut fields = vec![
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/vignette/{}", p.name))),
            ("recipe", Json::from(p.src)),
            ("params", params),
            ("position", vec3(p.pos)),
            ("rotation_deg", vec3([0.0, p.yaw_deg, 0.0])),
        ];
        if let Some((intensity, range, color, offset)) = p.light {
            fields.push((
                "light",
                Json::obj([
                    ("intensity", Json::Num(intensity)),
                    ("range", Json::Num(range)),
                    ("color", Json::from(color)),
                    ("offset", vec3(offset)),
                ]),
            ));
        }
        ops.push(Json::obj(fields));
    }
    for (i, &(pos, yaw, seed, tilt)) in TOMBS.iter().enumerate() {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/vignette/tomb_{i}"))),
            ("recipe", Json::from("recipes/tombstone.json")),
            ("params", Json::obj([("tilt", Json::Num(tilt))])),
            ("seed", Json::Num(seed as f64)),
            ("position", vec3(pos)),
            ("rotation_deg", vec3([0.0, yaw, 0.0])),
        ]));
    }
    for (i, &x) in FENCE_X.iter().enumerate() {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/vignette/fence_{i}"))),
            ("recipe", Json::from("recipes/graveyard_fence.json")),
            ("position", vec3([x, 0.0, FENCE_Z])),
        ]));
    }
    for &(name, src, clip, speed, pos, yaw) in CHARACTERS {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/vignette/{name}"))),
            ("recipe", Json::from(src)),
            ("position", vec3(pos)),
            ("rotation_deg", vec3([0.0, yaw, 0.0])),
            (
                "anim",
                Json::obj([("clip", Json::from(clip)), ("speed", Json::Num(speed))]),
            ),
        ]));
    }
    ops.push(Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("group")),
        ("path", Json::from("/vignette/moon_fill")),
        ("position", vec3([-1.3, 1.6, 3.3])),
        (
            "light",
            Json::obj([
                ("intensity", Json::Num(2.6)),
                ("range", Json::Num(4.0)),
                ("color", Json::from("#9db2f0")),
            ]),
        ),
    ]));
    ops
}

fn decode_png(path: &str) -> Result<Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    png::decode(&bytes).map_err(|e| format!("decode {path}: {e}"))
}

fn box_diff(img_a: &Image, img_b: &Image, rect: [f64; 4]) -> f64 {
    let w = img_a.width as i64;
    let h = img_a.height as i64;
    let x0 = (rect[0] as i64).clamp(0, w);
    let y0 = (rect[1] as i64).clamp(0, h);
    let x1 = (rect[2] as i64 + 1).clamp(0, w);
    let y1 = (rect[3] as i64 + 1).clamp(0, h);
    let mut n = 0usize;
    let mut changed = 0usize;
    for y in y0..y1 {
        let row = (y * w * 4) as usize;
        for x in x0..x1 {
            let k = row + (x * 4) as usize;
            n += 1;
            let dr = (i16::from(img_a.rgba[k]) - i16::from(img_b.rgba[k])).abs();
            let dg = (i16::from(img_a.rgba[k + 1]) - i16::from(img_b.rgba[k + 1])).abs();
            let db = (i16::from(img_a.rgba[k + 2]) - i16::from(img_b.rgba[k + 2])).abs();
            if dr.max(dg).max(db) > 8 {
                changed += 1;
            }
        }
    }
    changed as f64 / n.max(1) as f64
}

fn luma(img: &Image, px: f64, py: f64, r: i64) -> f64 {
    let w = img.width as i64;
    let h = img.height as i64;
    let cx = px as i64;
    let cy = py as i64;
    let y0 = (cy - r).max(0);
    let y1 = (cy + r + 1).min(h);
    let x0 = (cx - r).max(0);
    let x1 = (cx + r + 1).min(w);
    let mut total = 0.0;
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let k = ((y * w + x) * 4) as usize;
            total += 0.2126 * f64::from(img.rgba[k])
                + 0.7152 * f64::from(img.rgba[k + 1])
                + 0.0722 * f64::from(img.rgba[k + 2]);
            n += 1;
        }
    }
    total / n.max(1) as f64
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(a: [f64; 3]) -> [f64; 3] {
    let len = dot3(a, a).sqrt();
    [a[0] / len, a[1] / len, a[2] / len]
}

/// Projects a world point into pixel coordinates (right-handed, +Y up, Vulkan clip Y down).
fn project(width: f64, height: f64, eye: [f64; 3], target: [f64; 3], fov_y_deg: f64, p: [f64; 3]) -> Option<[f64; 2]> {
    let f = norm3(sub3(target, eye));
    let r = norm3(cross3(f, [0.0, 1.0, 0.0]));
    let u = cross3(r, f);
    let d = sub3(p, eye);
    let z = dot3(d, f);
    if z <= 0.0 {
        return None;
    }
    let t = (fov_y_deg.to_radians() / 2.0).tan();
    let aspect = width / height;
    let nx = dot3(d, r) / (z * t * aspect);
    let ny = dot3(d, u) / (z * t);
    Some([(nx + 1.0) / 2.0 * width, (1.0 - ny) / 2.0 * height])
}

fn in_boxes(px: [f64; 2], boxes: &[[f64; 4]], margin: f64) -> bool {
    boxes.iter().any(|b| {
        b[0] - margin <= px[0]
            && px[0] <= b[0] + b[2] + margin
            && b[1] - margin <= px[1]
            && px[1] <= b[1] + b[3] + margin
    })
}

fn shadow_probe(prop_pos: [f64; 3], height: f64, boxes: &[[f64; 4]]) -> Option<([f64; 3], [f64; 2])> {
    let sx = -MOON_XZ[0];
    let sz = -MOON_XZ[1];
    let length = height / MOON_ELEV_DEG.to_radians().tan();
    let w = f64::from(HERO_WIDTH);
    let h = f64::from(HERO_HEIGHT);
    for k in 3..10 {
        let d = length * f64::from(k) / 10.0;
        let p = [prop_pos[0] + sx * d, 0.0, prop_pos[2] + sz * d];
        if let Some(px) = project(w, h, HERO_EYE, HERO_TARGET, HERO_FOV_Y_DEG, p) {
            if (8.0..w - 8.0).contains(&px[0])
                && (8.0..h - 8.0).contains(&px[1])
                && !in_boxes(px, boxes, 8.0)
            {
                return Some((p, px));
            }
        }
    }
    None
}

fn read_rect(v: Option<&Json>) -> Option<[f64; 4]> {
    let a = v?.as_array()?;
    if a.len() < 4 {
        return None;
    }
    Some([
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
    ])
}

fn full_subjects(packet: &Json) -> Vec<Json> {
    if let Some(path) = text(packet, "image.packet_path") {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(parsed) = Json::parse(&raw) {
                if let Some(arr) = parsed.get("subjects").and_then(Json::as_array) {
                    return arr.to_vec();
                }
            }
        }
    }
    packet
        .get("subjects")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

fn round_n(v: f64, places: i32) -> f64 {
    let f = 10_f64.powi(places);
    (v * f).round() / f
}

fn hero_frame_args(width: u32, height: u32, time_s: f64, max_subjects: u64) -> Json {
    Json::obj([
        ("width", Json::Num(f64::from(width))),
        ("height", Json::Num(f64::from(height))),
        ("eye", vec3(HERO_EYE)),
        ("target", vec3(HERO_TARGET)),
        ("fov_y_deg", Json::Num(HERO_FOV_Y_DEG)),
        ("time_s", Json::Num(time_s)),
        ("max_subjects", Json::Num(max_subjects as f64)),
    ])
}

fn make_assets(out: &Path, cx: &mut Cx) -> Result<PathBuf, String> {
    let sepulcra = root().join(SEPULCRA_REL);
    let assets = out.join("assets");
    remove_tree(&assets)?;
    std::fs::create_dir_all(assets.join("imported"))
        .map_err(|e| format!("{}: {e}", assets.display()))?;
    std::fs::copy(sepulcra.join("style.json"), assets.join("style.json"))
        .map_err(|e| format!("copy style.json: {e}"))?;
    copy_tree(&sepulcra.join("recipes"), &assets.join("recipes"))?;
    copy_tree(&sepulcra.join("anims"), &assets.join("anims"))?;

    let sep_s = sepulcra.to_string_lossy().into_owned();
    let shambler_out = assets
        .join("imported/shambler_tex.glb")
        .to_string_lossy()
        .into_owned();
    let ward_out = assets
        .join("imported/warding_stone_t2.glb")
        .to_string_lossy()
        .into_owned();
    let examples: &[(&str, &[&str])] = &[
        (
            "textured_creature",
            &[&sep_s, "shambler", &shambler_out],
        ),
        (
            "export_recipe",
            &[&sep_s, "warding_stone", &ward_out, "tier=2"],
        ),
    ];
    for (example, extra) in examples {
        let out_cmd = Command::new("cargo")
            .args(["run", "-q", "-p", "specula-gltf", "--example", example, "--"])
            .args(*extra)
            .current_dir(root())
            .output()
            .map_err(|e| format!("cargo run --example {example}: {e}"))?;
        if !out_cmd.status.success() {
            let err = String::from_utf8_lossy(&out_cmd.stderr);
            return Err(format!("{example} failed: {err}"));
        }
        let line = String::from_utf8_lossy(&out_cmd.stdout);
        cx.say(format!("  {}", line.trim()));
    }
    Ok(assets)
}

fn criterion_scene(mcp: &mut Mcp, tally: &mut Tally<'_>, tag: &str) -> Result<Json, String> {
    tally.cx.say(format!(
        "[1] lit, shadowed scene with imported + procedural assets and animated characters ({tag})"
    ));
    mcp.call("world_env", night_env(true))?;
    for src in ["imported/shambler_tex.glb", "imported/warding_stone_t2.glb"] {
        let r = mcp.json("model_build", Json::obj([("recipe", Json::from(src))]))?;
        let clips: Vec<String> = r
            .get("clips")
            .and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.get("name").and_then(Json::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let source = r.get("source").and_then(Json::as_str).unwrap_or("");
        let bones = r.get("bones").and_then(Json::as_u64).unwrap_or(0);
        let tex_n = r.get("textures").and_then(Json::as_array).map_or(0, <[Json]>::len);
        tally.cx.say(format!(
            "    {src}: source {source}, bones {bones}, clips {clips:?}, textures {tex_n}"
        ));
        tally.check(
            source == "gltf",
            format!("{src} imported from glTF (source {source})"),
        );
        if src.contains("shambler") {
            tally.check(
                bones > 0 && clips.iter().any(|c| c == "walk") && tex_n == 3,
                "the creature GLB has a skin, a walk clip and 3 textures",
            );
        }
    }

    let ops = scene_ops();
    let expected_models = ops
        .iter()
        .filter(|op| op.get("shape").and_then(Json::as_str) == Some("model"))
        .count();
    if let Err(e) = mcp.call("world_delete", Json::obj([("path", Json::from("/vignette"))])) {
        if !e.contains("not_found") {
            return Err(e);
        }
    }
    let res = mcp.json("world_batch", Json::obj([("ops", Json::arr(ops.clone()))]))?;
    let applied = res.get("applied").and_then(Json::as_u64).unwrap_or(0) as usize;
    tally.check(
        applied == ops.len(),
        format!("world_batch built the vignette ({applied} of {} ops)", ops.len()),
    );

    let hero = mcp.frame(hero_frame_args(HERO_WIDTH, HERO_HEIGHT, HERO_TIME, 100))?;
    let hero_png = text(&hero, "image.path").unwrap_or("").to_owned();
    let hero_pkt = text(&hero, "image.packet_path").unwrap_or("").to_owned();
    tally
        .cx
        .say(format!("    hero: {hero_png}  models {:?}", hero.get("models")));
    let small = mcp.frame(hero_frame_args(1280, 720, HERO_TIME, 1))?;
    let small_png = text(&small, "image.path").unwrap_or("").to_owned();
    let small_pkt = text(&small, "image.packet_path").unwrap_or("").to_owned();

    let states = mcp.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from("/vignette")),
            ("shape", Json::from("model")),
            ("fields", Json::arr([Json::from("path"), Json::from("model_state")])),
            ("limit", Json::Num(500.0)),
        ]),
    )?;
    let items = states
        .get("items")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let not_ready: Vec<String> = items
        .iter()
        .filter(|s| text(s, "model_state") != Some("ready"))
        .map(|s| {
            format!(
                "({}, {})",
                text(s, "path").unwrap_or("?"),
                text(s, "model_state").unwrap_or("?")
            )
        })
        .collect();
    tally.check(
        items.len() == expected_models && not_ready.is_empty(),
        format!(
            "all {} model entities ready (not ready: {not_ready:?})",
            items.len()
        ),
    );
    let missing = at(&hero, "models.missing").and_then(Json::as_u64).unwrap_or(1);
    let pipe_fail = at(&hero, "models.pipeline_failed")
        .and_then(Json::as_u64)
        .unwrap_or(1);
    tally.check(
        missing == 0 && pipe_fail == 0,
        format!("every model drawn (missing {missing}, pipeline_failed {pipe_fail})"),
    );
    let warnings_empty = hero
        .get("warnings")
        .and_then(Json::as_array)
        .is_none_or(<[Json]>::is_empty);
    let problems_empty = hero
        .get("problems")
        .and_then(Json::as_array)
        .is_none_or(<[Json]>::is_empty);
    tally.check(
        warnings_empty && problems_empty,
        format!(
            "no capture warnings/problems {:?} {:?}",
            hero.get("warnings"),
            hero.get("problems")
        ),
    );

    let mut film = Vec::with_capacity(FILM_TIMES.len());
    let mut film_json = Vec::with_capacity(FILM_TIMES.len());
    let mut imgs = Vec::with_capacity(FILM_TIMES.len());
    for &t in FILM_TIMES {
        let p = mcp.frame(hero_frame_args(HERO_WIDTH, HERO_HEIGHT, t, 100))?;
        let png_p = text(&p, "image.path").unwrap_or("").to_owned();
        let pkt_p = text(&p, "image.packet_path").unwrap_or("").to_owned();
        imgs.push(decode_png(&png_p)?);
        film_json.push(Json::obj([
            ("time_s", Json::Num(t)),
            ("png", Json::from(png_p)),
            ("packet", Json::from(pkt_p)),
        ]));
        film.push(p);
    }
    let again_pkt = mcp.frame(hero_frame_args(HERO_WIDTH, HERO_HEIGHT, FILM_TIMES[2], 1))?;
    let again = decode_png(text(&again_pkt, "image.path").unwrap_or(""))?;
    tally.check(
        imgs[2].rgba == again.rgba,
        "the same time_s renders bit-identical pixels",
    );

    let mut subjects_map: BTreeMap<String, Json> = BTreeMap::new();
    for s in full_subjects(&film[0]) {
        if let Some(name) = s.get("name").and_then(Json::as_str) {
            subjects_map.insert(name.to_owned(), s);
        }
    }
    let mut motion_pairs = Vec::new();
    for &(name, ..) in CHARACTERS {
        let s = subjects_map.get(name);
        let on_screen = s.and_then(|v| v.get("on_screen")).and_then(Json::as_bool) == Some(true);
        if !tally.check(on_screen, format!("{name} is on screen")) {
            continue;
        }
        let Some([x, y, w, h]) = s.and_then(|v| read_rect(v.get("screen"))) else {
            tally.check(false, format!("{name} has a screen box"));
            continue;
        };
        let rect = [x - 0.2 * w, y - 0.2 * h, x + 1.2 * w, y + 1.2 * h];
        let moved: Vec<f64> = (0..imgs.len() - 1)
            .map(|k| box_diff(&imgs[k], &imgs[k + 1], rect))
            .collect();
        let moved_count = moved.iter().filter(|&&m| m > 0.01).count();
        tally.check(
            moved_count >= moved.len() - 1,
            format!("{name}'s pose moves across the filmstrip"),
        );
        motion_pairs.push((
            name,
            Json::obj([
                (
                    "box",
                    Json::arr(rect.into_iter().map(|v| Json::Num(v.round()))),
                ),
                (
                    "changed",
                    Json::arr(moved.into_iter().map(|m| Json::Num(round_n(m, 4)))),
                ),
            ]),
        ));
    }

    if let Some(ward) = subjects_map.get("ward") {
        if let (Some(centre), Some([x, y, w, h])) = (
            project(
                f64::from(HERO_WIDTH),
                f64::from(HERO_HEIGHT),
                HERO_EYE,
                HERO_TARGET,
                HERO_FOV_Y_DEG,
                [PROPS[0].pos[0], 1.2, PROPS[0].pos[2]],
            ),
            read_rect(ward.get("screen")),
        ) {
            tally.check(
                x <= centre[0] && centre[0] <= x + w && y <= centre[1] && centre[1] <= y + h,
                format!(
                    "camera maths agrees with the packet (ward centre at [{:.0}, {:.0}], box [{x:.0}, {y:.0}, {w:.0}, {h:.0}])",
                    centre[0], centre[1]
                ),
            );
        }
    }

    mcp.call(
        "world_env",
        Json::obj([("shadow", Json::obj([("enabled", Json::Bool(false))]))]),
    )?;
    let flat = mcp.frame(hero_frame_args(HERO_WIDTH, HERO_HEIGHT, HERO_TIME, 1))?;
    mcp.call(
        "world_env",
        Json::obj([("shadow", Json::obj([("enabled", Json::Bool(true))]))]),
    )?;
    let flat_png = text(&flat, "image.path").unwrap_or("").to_owned();
    let flat_pkt = text(&flat, "image.packet_path").unwrap_or("").to_owned();
    let lit = decode_png(&hero_png)?;
    let unlit = decode_png(&flat_png)?;
    let boxes: Vec<[f64; 4]> = full_subjects(&hero)
        .into_iter()
        .filter(|s| {
            s.get("on_screen").and_then(Json::as_bool) == Some(true)
                && s.get("name").and_then(Json::as_str) != Some("ground")
        })
        .filter_map(|s| read_rect(s.get("screen")))
        .collect();
    let mut probes = Vec::new();
    for &(name, height) in SHADOW_CASTERS {
        let Some(pos) = PROPS.iter().find(|p| p.name == name).map(|p| p.pos) else {
            continue;
        };
        let Some((world, px)) = shadow_probe(pos, height, &boxes) else {
            tally.check(
                false,
                format!("{name}: a patch of its shadow is in view, clear of every subject box"),
            );
            continue;
        };
        let on = luma(&lit, px[0], px[1], 5);
        let off = luma(&unlit, px[0], px[1], 5);
        let ratio = on / off.max(1e-3);
        tally.check(
            on < 0.75 * off,
            format!("{name} casts a shadow on the ground: x{ratio:.2} (needs < 0.75)"),
        );
        probes.push(Json::obj([
            ("kind", Json::from("shadow")),
            ("of", Json::from(name)),
            ("world", Json::arr(world.into_iter().map(|v| Json::Num(round_n(v, 2))))),
            ("px", Json::arr([Json::Num(px[0].round()), Json::Num(px[1].round())])),
            ("luma_shadows_on", Json::Num(round_n(on, 1))),
            ("luma_shadows_off", Json::Num(round_n(off, 1))),
            ("ratio", Json::Num(round_n(ratio, 3))),
        ]));
    }
    for &world in OPEN_GROUND {
        let px_opt = project(
            f64::from(HERO_WIDTH),
            f64::from(HERO_HEIGHT),
            HERO_EYE,
            HERO_TARGET,
            HERO_FOV_Y_DEG,
            world,
        );
        let valid = px_opt.is_some_and(|px| {
            (0.0..f64::from(HERO_WIDTH)).contains(&px[0])
                && (0.0..f64::from(HERO_HEIGHT)).contains(&px[1])
                && !in_boxes(px, &boxes, 8.0)
        });
        if !tally.check(
            valid,
            format!("open ground {world:?} is in view, clear of every subject box"),
        ) {
            continue;
        }
        let px = px_opt.unwrap();
        let on = luma(&lit, px[0], px[1], 5);
        let off = luma(&unlit, px[0], px[1], 5);
        let ratio = on / off.max(1e-3);
        tally.check(
            (ratio - 1.0).abs() < 0.1,
            format!("open ground keeps its light: x{ratio:.2} (needs 0.9..1.1)"),
        );
        probes.push(Json::obj([
            ("kind", Json::from("open")),
            ("world", vec3(world)),
            ("px", Json::arr([Json::Num(px[0].round()), Json::Num(px[1].round())])),
            ("luma_shadows_on", Json::Num(round_n(on, 1))),
            ("luma_shadows_off", Json::Num(round_n(off, 1))),
            ("ratio", Json::Num(round_n(ratio, 3))),
        ]));
    }

    Ok(Json::obj([
        (
            "captures",
            Json::obj([
                (
                    "hero",
                    Json::obj([("png", Json::from(hero_png)), ("packet", Json::from(hero_pkt))]),
                ),
                (
                    "hero_1280",
                    Json::obj([
                        ("png", Json::from(small_png)),
                        ("packet", Json::from(small_pkt)),
                    ]),
                ),
                ("filmstrip", Json::arr(film_json)),
                (
                    "no_shadows",
                    Json::obj([("png", Json::from(flat_png)), ("packet", Json::from(flat_pkt))]),
                ),
            ]),
        ),
        ("motion", Json::obj(motion_pairs)),
        ("shadow_probes", Json::arr(probes)),
    ]))
}

fn criterion_hidden(mcp: &mut Mcp, tally: &mut Tally<'_>) -> Result<(&'static str, Json), String> {
    tally
        .cx
        .say("[2] sight reports 0 visible pixels for a fully hidden object");
    let at_base = |dx: f64, dy: f64, dz: f64| vec3([200.0 + dx, dy, dz]);
    let ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/hidden_test")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("quad")),
            ("path", Json::from("/hidden_test/floor")),
            ("position", at_base(0.0, 0.0, 0.0)),
            ("scale", vec3([30.0, 1.0, 30.0])),
            ("color", Json::from(GROUND)),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("path", Json::from("/hidden_test/wall")),
            ("position", at_base(0.0, 1.5, 0.0)),
            ("scale", vec3([6.0, 3.0, 0.3])),
            ("color", Json::from("#8c96a3")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("path", Json::from("/hidden_test/hidden_box")),
            ("position", at_base(0.0, 0.6, -2.0)),
            ("scale", vec3([1.0, 1.0, 1.0])),
            ("color", Json::from("#ff3030")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("path", Json::from("/hidden_test/control_box")),
            ("position", at_base(4.5, 0.5, 1.0)),
            ("scale", vec3([1.0, 1.0, 1.0])),
            ("color", Json::from("#30ff60")),
        ]),
    ];
    mcp.json("world_batch", Json::obj([("ops", Json::arr(ops))]))?;
    let p = mcp.frame(Json::obj([
        ("width", Json::Num(960.0)),
        ("height", Json::Num(540.0)),
        ("eye", at_base(0.5, 1.6, 9.0)),
        ("target", at_base(0.5, 1.2, 0.0)),
        ("fov_y_deg", Json::Num(50.0)),
        ("time_s", Json::Num(0.0)),
        ("max_subjects", Json::Num(500.0)),
    ]))?;
    let subs = full_subjects(&p);
    let hidden = subs
        .iter()
        .find(|s| s.get("name").and_then(Json::as_str) == Some("hidden_box"))
        .cloned();
    let control = subs
        .iter()
        .find(|s| s.get("name").and_then(Json::as_str) == Some("control_box"))
        .cloned();
    let info = Json::obj([
        (
            "png",
            at(&p, "image.path").cloned().unwrap_or(Json::Null),
        ),
        (
            "packet",
            at(&p, "image.packet_path").cloned().unwrap_or(Json::Null),
        ),
        ("hidden", hidden.clone().unwrap_or(Json::Null)),
        ("control", control.clone().unwrap_or(Json::Null)),
    ]);
    mcp.call(
        "world_delete",
        Json::obj([("path", Json::from("/hidden_test"))]),
    )?;
    let (Some(hidden), Some(control)) = (hidden, control) else {
        tally.check(false, "both hidden_box and control_box are subjects");
        return Ok(("FAIL", info));
    };
    if hidden.get("visible_px").is_none() {
        tally.cx.say("    subjects carry no visible_px (SKIPPED)");
        return Ok(("SKIPPED", info));
    }
    let h_on = hidden.get("on_screen").and_then(Json::as_bool) == Some(true);
    let h_px = hidden.get("visible_px").and_then(Json::as_u64);
    let h_occ = hidden.get("occluded").and_then(Json::as_bool) == Some(true);
    let c_px = control.get("visible_px").and_then(Json::as_u64).unwrap_or(0);
    let ok1 = tally.check(
        h_on && h_px == Some(0) && h_occ,
        format!("the box behind the wall: in view ({h_on}), visible_px {h_px:?}, occluded {h_occ}"),
    );
    let ok2 = tally.check(
        c_px > 0,
        format!("the control box: visible_px {c_px} > 0"),
    );
    Ok((if ok1 && ok2 { "PASS" } else { "FAIL" }, info))
}

/// Generates 10,000 deterministic entity spawn ops in 10 batches of 1,000.
fn field_batch(batch_idx: usize, tomb_every: usize) -> Vec<Json> {
    let mut ops = Vec::with_capacity(1000);
    for k in 0..1000 {
        let i = batch_idx * 1000 + k;
        let gx = i % GRID;
        let gz = i / GRID;
        let h = (i as u32).wrapping_mul(2_654_435_761);
        let jx = (f64::from(h & 0xFF) / 255.0 - 0.5) * 0.5;
        let jz = (f64::from((h >> 8) & 0xFF) / 255.0 - 0.5) * 0.5;
        let px = (gx as f64 - GRID as f64 / 2.0) * PLOT + jx;
        let pz = -(gz as f64 * PLOT) + jz;
        let yaw = f64::from((h >> 16) & 0xFF) / 255.0 * 24.0 - 12.0;
        if i.is_multiple_of(tomb_every) {
            ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("model")),
                ("path", Json::from(format!("/field/t{i:05}"))),
                ("recipe", Json::from("recipes/tombstone.json")),
                ("position", vec3([px, 0.0, pz])),
                ("rotation_deg", vec3([0.0, yaw, 0.0])),
            ]));
        } else {
            let shade = 0x80 + ((h >> 24) & 0x1F) as u8;
            let color = format!(
                "#{:02x}{:02x}{:02x}",
                shade,
                shade - 4,
                shade - 12
            );
            ops.push(Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("cube")),
                ("path", Json::from(format!("/field/m{i:05}"))),
                ("position", vec3([px, 0.3, pz])),
                ("rotation_deg", vec3([0.0, yaw, 0.0])),
                ("scale", vec3([0.45, 0.6, 0.14])),
                ("color", Json::from(color)),
                ("roughness", Json::Num(0.85)),
            ]));
        }
    }
    ops
}

fn measure_field(
    mcp: &mut Mcp,
    engine_pid: u32,
    name: &str,
    tomb_every: usize,
    adapter: &str,
    tally: &mut Tally<'_>,
) -> Result<Json, String> {
    mcp.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("path", Json::from("/field")),
        ]),
    )?;
    let span = GRID as f64 * PLOT;
    mcp.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("path", Json::from("/field/ground")),
            ("position", vec3([0.0, 0.0, -span / 2.0])),
            ("scale", vec3([span + 40.0, 1.0, span + 40.0])),
            ("color", Json::from(GROUND)),
            ("roughness", Json::Num(0.95)),
        ]),
    )?;
    let mut spawned = 0usize;
    for b in 0..(GRID * GRID / 1000) {
        let ops = field_batch(b, tomb_every);
        let r = mcp.json("world_batch", Json::obj([("ops", Json::arr(ops))]))?;
        spawned += r.get("applied").and_then(Json::as_u64).unwrap_or(0) as usize;
    }
    tally.check(
        spawned == GRID * GRID,
        format!("{name}: spawned {spawned} entities in 1,000-op batches"),
    );

    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let q = mcp.json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from("/field/t00000")),
                ("fields", Json::arr([Json::from("model_state")])),
            ]),
        )?;
        if q.get("items")
            .and_then(Json::as_array)
            .and_then(|a| a.first())
            .and_then(|it| text(it, "model_state"))
            == Some("ready")
        {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    thread::sleep(Duration::from_secs(3));

    let cap = mcp.json(
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(120.0)),
            ("trace", Json::Bool(false)),
            ("label", Json::from(format!("m2exit_{adapter}_{name}"))),
        ]),
    )?;
    let frame = mcp.json("perf_frame", empty_obj())?;
    let zones = mcp.json(
        "perf_zones",
        Json::obj([("min_ms", Json::Num(0.0)), ("limit", Json::Num(200.0))]),
    )?;
    let draw_list = zones
        .get("zones")
        .and_then(Json::as_array)
        .and_then(|arr| {
            arr.iter().find(|z| {
                text(z, "thread") == Some("main") && text(z, "path") == Some("frame/draw_list")
            })
        })
        .cloned()
        .unwrap_or_else(empty_obj);
    let win = frame.get("window").cloned().unwrap_or_else(empty_obj);
    let draws = win.get("draws").cloned().unwrap_or_else(empty_obj);
    let shot = mcp.frame(Json::obj([
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("eye", vec3(FIELD_EYE)),
        ("target", vec3(FIELD_TARGET)),
        ("fov_y_deg", Json::Num(50.0)),
        ("time_s", Json::Num(1.0)),
        ("max_subjects", Json::Num(1.0)),
    ]))?;

    let frames_n = cap.get("frames").and_then(Json::as_u64).unwrap_or(0);
    let has_win = win.as_object().is_some_and(|o| !o.is_empty());
    if frames_n < 60 || !has_win {
        tally.check(
            false,
            format!(
                "{name}: the window produced frames (captured {frames_n}, stopped early: {:?})",
                cap.get("stopped_early")
            ),
        );
    }
    let instances = draws.get("instances").and_then(Json::as_u64).unwrap_or(0);
    let draw_calls = draws
        .get("draw_calls")
        .and_then(Json::as_u64)
        .unwrap_or(u64::MAX);
    tally.check(
        instances >= 5000 && draw_calls <= 10,
        format!("{name}: instanced: {instances} instances in {draw_calls} draw calls"),
    );

    let errors = cap
        .get("budget_errors")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let mut required = Vec::new();
    let mut notes = Vec::new();
    for e in errors {
        let metric = e.get("metric").and_then(Json::as_str).unwrap_or("");
        if is_frame_metric(metric) {
            required.push(e);
        } else {
            notes.push(e);
        }
    }
    for e in &required {
        tally.cx.say(format!("    {name}: budget miss: {e}"));
    }
    for e in &notes {
        tally.cx.say(format!(
            "    {name}: note (per-pass or other CPU budget): {e}"
        ));
    }
    let others = other_engines(engine_pid);
    if others > 0 {
        tally.cx.say(format!(
            "    warning: {others} other engine process(es) were running and may share the GPU"
        ));
    }
    let gpu_p95 = at(&cap, "gpu_ms.p95").cloned().unwrap_or(Json::Null);
    let frame_p95 = at(&cap, "frame_ms.p95").cloned().unwrap_or(Json::Null);
    let dl_p95 = draw_list.get("p95_ms").cloned().unwrap_or(Json::Null);
    let adapter_kind = cap.get("adapter").cloned().unwrap_or(Json::Null);
    let passed = tally.check(
        required.is_empty(),
        format!(
            "{name}: no frame/GPU/draw-list budget errors over {frames_n} window frames ({adapter_kind}; GPU p95 {gpu_p95} ms, frame p95 {frame_p95} ms, draw list p95 {dl_p95} ms)"
        ),
    );
    mcp.call("world_delete", Json::obj([("path", Json::from("/field"))]))?;

    Ok(Json::obj([
        ("field", Json::from(name)),
        ("adapter_kind", adapter_kind),
        ("frames", Json::Num(frames_n as f64)),
        ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)),
        ("gpu_ms", cap.get("gpu_ms").cloned().unwrap_or(Json::Null)),
        ("gpu_passes_ms", cap.get("gpu_passes_ms").cloned().unwrap_or(Json::Null)),
        ("draw_calls", cap.get("draw_calls").cloned().unwrap_or(Json::Null)),
        ("triangles", cap.get("triangles").cloned().unwrap_or(Json::Null)),
        (
            "draw_list_cpu_ms",
            Json::obj([
                ("mean", draw_list.get("mean_ms").cloned().unwrap_or(Json::Null)),
                ("p95", dl_p95),
            ]),
        ),
        (
            "window_last_frame",
            Json::obj([
                ("submitted", draws.get("submitted").cloned().unwrap_or(Json::Null)),
                ("culled", draws.get("culled").cloned().unwrap_or(Json::Null)),
                ("draw_calls", draws.get("draw_calls").cloned().unwrap_or(Json::Null)),
                ("instances", draws.get("instances").cloned().unwrap_or(Json::Null)),
                ("triangles", draws.get("triangles").cloned().unwrap_or(Json::Null)),
            ]),
        ),
        ("window_size", win.get("size").cloned().unwrap_or(Json::Null)),
        ("budget_errors", cap.get("budget_errors").cloned().unwrap_or(Json::Null)),
        ("other_budget_misses", Json::arr(notes)),
        ("budgets_checked", at(&frame, "budgets.checked").cloned().unwrap_or(Json::Null)),
        ("budgets_checked_on", cap.get("budgets_checked_on").cloned().unwrap_or(Json::Null)),
        ("entities", frame.get("entities").cloned().unwrap_or(Json::Null)),
        ("models", at(&frame, "models.window").cloned().unwrap_or(Json::Null)),
        ("draw_cache", frame.get("draw_cache").cloned().unwrap_or(Json::Null)),
        ("other_engines_running", Json::Num(others as f64)),
        ("capture_png", at(&shot, "image.path").cloned().unwrap_or(Json::Null)),
        ("passed", Json::Bool(passed)),
    ]))
}

fn criterion_instances(
    exe: &Path,
    adapter: &str,
    port: u64,
    out: &Path,
    tally: &mut Tally<'_>,
) -> Result<Json, String> {
    tally
        .cx
        .say(format!("[3] 10k-instance worlds within budget, window path ({adapter})"));
    let log = out.join(format!("engine_window_{adapter}.log"));
    let perf_s = root().join(PERF_TOML).to_string_lossy().into_owned();
    let assets_s = out.join("assets").to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let args = [
        "--adapter",
        adapter,
        "--size",
        "1280x720",
        "--perf",
        &perf_s,
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--worlds",
        &worlds_s,
    ];
    let mut engine = ProcEngine::start(exe, port, &log, &args, &root())?;
    let mut fields = Vec::new();
    let work_res = (|| -> Result<(), String> {
        let mut mcp = engine.mcp("m2-exit-instances")?;
        mcp.hello("m2_exit", "checker", None)?;
        mcp.call("world_env", night_env(true))?;
        mcp.call(
            "window_view",
            Json::obj([
                ("eye", vec3(FIELD_EYE)),
                ("target", vec3(FIELD_TARGET)),
                ("fov_y_deg", Json::Num(50.0)),
            ]),
        )?;
        for &(name, every) in FIELDS {
            fields.push(measure_field(&mut mcp, engine.pid(), name, every, adapter, tally)?);
        }
        Ok(())
    })();
    let (_, shut_log) = engine.stop()?;
    let errs = ProcEngine::validation_errors(&shut_log);
    tally.check(
        errs == Some(0),
        format!("validation errors at shutdown: {errs:?}"),
    );
    work_res?;
    Ok(Json::obj([
        ("fields", Json::arr(fields)),
        (
            "validation_errors",
            errs.map_or(Json::Null, |n| Json::Num(n as f64)),
        ),
    ]))
}

/// Runs all three M2 exit criteria on `integrated` and `discrete` adapters.
pub fn m2_exit_check(cx: &mut Cx) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("port 7471 belongs to the live engine; pick another".to_owned());
    }
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build --release -p specula",
            exe.display()
        ));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    cx.say("assets:");
    make_assets(&out, cx)?;

    let adapters = ["integrated", "discrete"];
    let mut status: [Vec<(&'static str, &'static str)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut summary_pairs = Vec::new();
    let mut total_fails = 0usize;

    for adapter in adapters {
        cx.say(format!("== {adapter}"));
        let mut s_pairs = vec![("adapter", Json::from(adapter))];

        let log = out.join(format!("engine_scene_{adapter}.log"));
        let assets_s = out.join("assets").to_string_lossy().into_owned();
        let caps_s = out.join("captures").to_string_lossy().into_owned();
        let worlds_s = out.join("worlds").to_string_lossy().into_owned();
        let scene_args = [
            "--headless",
            "--adapter",
            adapter,
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
        ];
        let mut engine = ProcEngine::start(&exe, cx.port, &log, &scene_args, &root())?;
        let mut tally1 = Tally::new(cx);
        let mut hidden_status = "FAIL";
        let scene_work = (|| -> Result<(Json, Json, Json), String> {
            let mut mcp = engine.mcp("m2-exit")?;
            mcp.hello("m2_exit", "checker", None)?;
            let gpu = mcp
                .json("engine_info", empty_obj())?
                .get("gpu")
                .cloned()
                .unwrap_or(Json::Null);
            let scene = criterion_scene(&mut mcp, &mut tally1, adapter)?;
            let (hs, hidden) = criterion_hidden(&mut mcp, &mut tally1)?;
            hidden_status = hs;
            Ok((gpu, scene, hidden))
        })();
        let (_, shut_log) = engine.stop()?;
        let errs = ProcEngine::validation_errors(&shut_log);
        tally1.check(
            errs == Some(0),
            format!("validation errors at shutdown: {errs:?}"),
        );
        let fails1 = tally1.fails.len();
        total_fails += fails1;
        let (gpu, scene, hidden) = scene_work?;
        s_pairs.push(("gpu", gpu));
        s_pairs.push(("scene", scene));
        s_pairs.push(("hidden_status", Json::from(hidden_status)));
        s_pairs.push(("hidden", hidden));
        s_pairs.push((
            "validation_errors",
            errs.map_or(Json::Null, |n| Json::Num(n as f64)),
        ));
        status[0].push((if fails1 == 0 { "PASS" } else { "FAIL" }, adapter));
        status[1].push((hidden_status, adapter));

        let port3 = cx.port + 1;
        let mut tally3 = Tally::new(cx);
        let instances = criterion_instances(&exe, adapter, port3, &out, &mut tally3)?;
        let fails3 = tally3.fails.len();
        total_fails += fails3;
        s_pairs.push(("instances", instances));
        status[2].push((if fails3 == 0 { "PASS" } else { "FAIL" }, adapter));
        summary_pairs.push((adapter, Json::obj(s_pairs)));
    }

    let summary_path = out.join("m2_exit.json");
    std::fs::write(&summary_path, Json::obj(summary_pairs).to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    cx.say(format!("summary: {}", summary_path.display()));

    let names = [
        "lit, shadowed scene: imported + procedural assets, animated character",
        "0 visible pixels for a fully hidden object",
        "10k-instance world holds its budget on the Intel iGPU",
    ];
    let mut any_fail = total_fails > 0;
    let mut lines = Vec::new();
    for (idx, results) in status.iter().enumerate() {
        let verdict = if results.iter().any(|(v, _)| *v == "FAIL") {
            any_fail = true;
            "FAIL"
        } else if results.iter().any(|(v, _)| *v == "SKIPPED") {
            "SKIPPED"
        } else {
            "PASS"
        };
        let detail = results
            .iter()
            .map(|(v, ad)| format!("{ad} {v}"))
            .collect::<Vec<_>>()
            .join(", ");
        let line = format!("{verdict:<8} criterion {}: {} ({detail})", idx + 1, names[idx]);
        cx.say(line.as_str());
        lines.push(line);
    }
    if any_fail {
        Err(lines.join(" | "))
    } else {
        Ok(lines.join(" | "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_metric_classification_matches_spec() {
        for m in [
            "gpu_ms",
            "frame_pacing_p95_ms",
            "draw_calls",
            "triangles",
            "gpu_memory_mb",
            "pipelines_after_warm",
            "zone.frame/draw_list",
        ] {
            assert!(is_frame_metric(m), "expected frame metric: {m}");
        }
        assert!(!is_frame_metric("cpu_frame"));
        assert!(!is_frame_metric("gpu_passes.shadow"));
        assert!(!is_frame_metric("allocations"));
    }

    #[test]
    fn camera_projection_and_shadow_probe_are_consistent() {
        let centre = project(
            f64::from(HERO_WIDTH),
            f64::from(HERO_HEIGHT),
            HERO_EYE,
            HERO_TARGET,
            HERO_FOV_Y_DEG,
            HERO_TARGET,
        )
        .unwrap();
        assert!((centre[0] - f64::from(HERO_WIDTH) / 2.0).abs() < 1e-6);
        assert!((centre[1] - f64::from(HERO_HEIGHT) / 2.0).abs() < 1e-6);
        assert!(project(1600.0, 900.0, HERO_EYE, HERO_TARGET, HERO_FOV_Y_DEG, [0.0, 0.0, 20.0]).is_none());

        let (p, px) = shadow_probe(PROPS[0].pos, 2.4, &[]).unwrap();
        assert_eq!(p[1], 0.0);
        assert!(p[0] > PROPS[0].pos[0]);
        assert!(px[0] > 8.0 && px[1] > 8.0);
    }

    #[test]
    fn scene_ops_and_field_batches_match_expected_counts() {
        let ops = scene_ops();
        let models = ops
            .iter()
            .filter(|op| op.get("shape").and_then(Json::as_str) == Some("model"))
            .count();
        assert_eq!(models, PROPS.len() + TOMBS.len() + FENCE_X.len() + CHARACTERS.len());
        assert_eq!(ops.len(), models + 3); // group + ground + moon_fill

        let mixed = field_batch(0, TOMB_EVERY);
        assert_eq!(mixed.len(), 1000);
        let tombs = mixed
            .iter()
            .filter(|op| op.get("shape").and_then(Json::as_str) == Some("model"))
            .count();
        assert_eq!(tombs, 200);
        let all_tombs = field_batch(0, 1);
        assert!(all_tombs
            .iter()
            .all(|op| op.get("shape").and_then(Json::as_str) == Some("model")));
    }

    #[test]
    fn box_diff_and_luma_compute_expected_values() {
        let mut a = Image {
            width: 4,
            height: 4,
            rgba: [100, 100, 100, 255].repeat(16),
        };
        let b = a.clone();
        assert_eq!(box_diff(&a, &b, [0.0, 0.0, 3.0, 3.0]), 0.0);
        a.rgba[0] = 120;
        assert!((box_diff(&a, &b, [0.0, 0.0, 3.0, 3.0]) - 1.0 / 16.0).abs() < 1e-9);
        assert!((luma(&b, 1.0, 1.0, 1) - 100.0).abs() < 1e-6);
    }
}
