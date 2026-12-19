//! `studio_check`: asset studio check over Sepulcra's props and creatures through the stage,
//! shot set, taste checks and `style.toml` (`docs/design/ASSET_STUDIO.md`), ported from
//! `scripts/studio_check.py`.
//!
//! Runs headless on a copy of Sepulcra's assets under `cx.out/assets` so the draft prop never
//! touches the game:
//! - stage self-description (3 rigs, 5 shots, Sepulcra's `style.toml`),
//! - `style_check` over every recipe at every tier, plus tier-3 budget rule verification,
//! - `studio_check` on all 8 props and 4 creatures (fence flat lighting reported as exempt),
//! - concise vs detailed answer size check,
//! - contact sheets (shot set, turntable), line-ups with sibling distinctness, stage frames,
//!   and lone studio render + immediate capture responsiveness,
//! - violation caught and fixed (`bone_pile` draft -> mark -> revise -> `studio_compare`),
//! - textured glTF palette not-measured reporting and multi-frame sheet rendering,
//! - structured refusals (tile cap, unknown mark, missing recipe, path traversal),
//! - world untouched invariant,
//! - textured glTF studio calls while another agent spawns/deletes model entities (streaming on),
//! - zero validation errors at shutdown and `summary.json` written to `cx.out`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, first_text, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const DEFAULT_ADAPTER: &str = "integrated";
const PROPS: &[&str] = &[
    "warding_stone",
    "rune_pillar",
    "brazier_cairn",
    "sky_obelisk",
    "wall_segment",
    "tombstone",
    "graveyard_fence",
    "slab_cliff",
];
const CREATURES: &[&str] = &["shambler", "skeleton_runner", "wraith", "bone_colossus"];

fn sepulcra_assets() -> PathBuf {
    root().join("games").join("sepulcra").join("assets")
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn round_n(v: f64, places: i32) -> f64 {
    let f = 10_f64.powi(places);
    (v * f).round() / f
}

fn is_truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) | Some(Json::Bool(false)) => false,
        Some(Json::Bool(true)) => true,
        Some(Json::Num(n)) => *n != 0.0,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Arr(a)) => !a.is_empty(),
        Some(Json::Obj(o)) => !o.is_empty(),
    }
}

fn bone_pile_draft() -> Json {
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("bone_pile")),
        ("category", Json::from("graveyard")),
        ("description", Json::from("Draft: a heap of old bones by a grave.")),
        ("seed", Json::Num(808.0)),
        ("lods", num_arr(&[0.5, 0.25])),
        ("collider", Json::from("aabb")),
        (
            "parts",
            Json::arr([
                Json::obj([
                    ("name", Json::from("heap")),
                    ("material", Json::from("bone")),
                    ("color", Json::from("#8b5a2b")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("sphere")),
                            ("radius", Json::Num(0.18)),
                            ("subdivisions", Json::Num(2.0)),
                        ]),
                    ),
                    (
                        "ops",
                        Json::arr([
                            Json::obj([
                                ("op", Json::from("scale")),
                                ("by", num_arr(&[1.5, 0.45, 1.2])),
                            ]),
                            Json::obj([
                                ("op", Json::from("move")),
                                ("by", num_arr(&[0.0, 0.05, 0.0])),
                            ]),
                        ]),
                    ),
                ]),
                Json::obj([
                    ("name", Json::from("bones")),
                    ("material", Json::from("bone")),
                    ("color", Json::from("#8b5a2b")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("capsule")),
                            ("radius", Json::Num(0.025)),
                            ("height", Json::Num(0.34)),
                        ]),
                    ),
                    (
                        "ops",
                        Json::arr([
                            Json::obj([
                                ("op", Json::from("rotate")),
                                ("deg", num_arr(&[0.0, 0.0, 84.0])),
                            ]),
                            Json::obj([
                                ("op", Json::from("move")),
                                ("by", num_arr(&[0.04, 0.1, 0.0])),
                            ]),
                            Json::obj([
                                ("op", Json::from("radial")),
                                ("count", Json::Num(4.0)),
                                (
                                    "jitter",
                                    Json::obj([
                                        ("rotate", num_arr(&[8.0, 20.0, 6.0])),
                                        ("scale", Json::Num(0.2)),
                                    ]),
                                ),
                            ]),
                        ]),
                    ),
                ]),
            ]),
        ),
    ])
}

fn bone_pile_revised() -> Json {
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("bone_pile")),
        ("category", Json::from("graveyard")),
        (
            "description",
            Json::from("A heap of old bones with a skull on top, about 0.55 m high (STYLE.md bone neutrals)."),
        ),
        ("seed", Json::Num(808.0)),
        ("lods", num_arr(&[0.5, 0.25])),
        ("collider", Json::from("aabb")),
        ("smooth_angle", Json::Num(35.0)),
        (
            "parts",
            Json::arr([
                Json::obj([
                    ("name", Json::from("heap")),
                    ("material", Json::from("bone")),
                    ("color", Json::from("bone_shadow")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("sphere")),
                            ("radius", Json::Num(0.36)),
                            ("subdivisions", Json::Num(2.0)),
                        ]),
                    ),
                    (
                        "ops",
                        Json::arr([
                            Json::obj([
                                ("op", Json::from("scale")),
                                ("by", num_arr(&[1.3, 0.55, 1.1])),
                            ]),
                            Json::obj([
                                ("op", Json::from("displace")),
                                ("amount", Json::Num(0.04)),
                                ("scale", Json::Num(0.25)),
                            ]),
                            Json::obj([
                                ("op", Json::from("gradient")),
                                ("from", Json::from("bone_shadow")),
                                ("to", Json::from("bone")),
                                ("range", num_arr(&[0.0, 0.3])),
                            ]),
                        ]),
                    ),
                ]),
                Json::obj([
                    ("name", Json::from("long_bones")),
                    ("material", Json::from("bone")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("capsule")),
                            ("radius", Json::Num(0.045)),
                            ("height", Json::Num(0.62)),
                            ("segments", Json::Num(6.0)),
                            ("rings", Json::Num(1.0)),
                        ]),
                    ),
                    (
                        "ops",
                        Json::arr([
                            Json::obj([
                                ("op", Json::from("rotate")),
                                ("deg", num_arr(&[0.0, 0.0, 78.0])),
                            ]),
                            Json::obj([
                                ("op", Json::from("move")),
                                ("by", num_arr(&[0.05, 0.26, 0.0])),
                            ]),
                            Json::obj([
                                ("op", Json::from("radial")),
                                ("count", Json::Num(5.0)),
                                (
                                    "jitter",
                                    Json::obj([
                                        ("rotate", num_arr(&[10.0, 25.0, 8.0])),
                                        ("scale", Json::Num(0.15)),
                                    ]),
                                ),
                            ]),
                            Json::obj([
                                ("op", Json::from("bevel_tint")),
                                ("color", Json::from("bone")),
                                ("amount", Json::Num(0.8)),
                            ]),
                        ]),
                    ),
                ]),
                Json::obj([
                    ("name", Json::from("skull")),
                    ("material", Json::from("bone")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("sphere")),
                            ("radius", Json::Num(0.13)),
                            ("subdivisions", Json::Num(1.0)),
                        ]),
                    ),
                    (
                        "ops",
                        Json::arr([
                            Json::obj([
                                ("op", Json::from("scale")),
                                ("by", num_arr(&[1.0, 1.1, 1.15])),
                            ]),
                            Json::obj([
                                ("op", Json::from("move")),
                                ("by", num_arr(&[0.0, 0.42, 0.03])),
                            ]),
                            Json::obj([
                                ("op", Json::from("gradient")),
                                ("from", Json::from("bone_shadow")),
                                ("to", Json::from("bone")),
                                ("range", num_arr(&[0.3, 0.55])),
                            ]),
                        ]),
                    ),
                ]),
                Json::obj([
                    ("name", Json::from("eye_sockets")),
                    ("material", Json::from("bone")),
                    ("color", Json::from("fissure")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("sphere")),
                            ("radius", Json::Num(0.028)),
                            ("subdivisions", Json::Num(0.0)),
                        ]),
                    ),
                    (
                        "ops",
                        Json::arr([
                            Json::obj([
                                ("op", Json::from("move")),
                                ("by", num_arr(&[0.045, 0.44, 0.15])),
                            ]),
                            Json::obj([("op", Json::from("mirror")), ("axis", Json::from("x"))]),
                        ]),
                    ),
                ]),
            ]),
        ),
        (
            "finish",
            Json::arr([Json::obj([
                ("op", Json::from("ground_shade")),
                ("amount", Json::Num(0.3)),
                ("height", Json::Num(0.2)),
            ])]),
        ),
    ])
}

/// Builds a 1 m textured checker box as a binary glTF 2.0 (GLB) buffer.
pub fn build_textured_glb(size: u32) -> Vec<u8> {
    let cell = (size / 8).max(1);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let odd = !((x / cell) + (y / cell)).is_multiple_of(2);
            if odd {
                rgba.extend_from_slice(&[200, 60, 40, 255]);
            } else {
                rgba.extend_from_slice(&[40, 160, 200, 255]);
            }
        }
    }
    let image = png::encode_rgba8(size, size, &rgba, Level::Default);

    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let corners: [(f32, f32, [f32; 2]); 4] = [
        (-1.0, -1.0, [0.0, 1.0]),
        (1.0, -1.0, [1.0, 1.0]),
        (1.0, 1.0, [1.0, 0.0]),
        (-1.0, 1.0, [0.0, 0.0]),
    ];

    let mut pos: Vec<[f32; 3]> = Vec::with_capacity(24);
    let mut nrm: Vec<[f32; 3]> = Vec::with_capacity(24);
    let mut uv: Vec<[f32; 2]> = Vec::with_capacity(24);
    let mut idx: Vec<u16> = Vec::with_capacity(36);
    for (n, u, v) in faces {
        let base = pos.len() as u16;
        for (su, sv, tuv) in corners {
            let p = [
                0.5 * n[0] + 0.5 * su * u[0] + 0.5 * sv * v[0],
                0.5 * n[1] + 0.5 * su * u[1] + 0.5 * sv * v[1] + 0.5,
                0.5 * n[2] + 0.5 * su * u[2] + 0.5 * sv * v[2],
            ];
            pos.push(p);
            nrm.push(n);
            uv.push(tuv);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in &pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }

    let mut b_pos = Vec::with_capacity(pos.len() * 12);
    for p in &pos {
        for c in p {
            b_pos.extend_from_slice(&c.to_le_bytes());
        }
    }
    let mut b_nrm = Vec::with_capacity(nrm.len() * 12);
    for n in &nrm {
        for c in n {
            b_nrm.extend_from_slice(&c.to_le_bytes());
        }
    }
    let mut b_uv = Vec::with_capacity(uv.len() * 8);
    for t in &uv {
        for c in t {
            b_uv.extend_from_slice(&c.to_le_bytes());
        }
    }
    let mut b_idx = Vec::with_capacity(idx.len() * 2);
    for i in &idx {
        b_idx.extend_from_slice(&i.to_le_bytes());
    }

    let blobs: [&[u8]; 5] = [&b_pos, &b_nrm, &b_uv, &b_idx, &image];
    let mut views = Vec::with_capacity(5);
    let mut buf = Vec::new();
    for blob in blobs {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
        views.push(Json::obj([
            ("buffer", Json::Num(0.0)),
            ("byteOffset", Json::Num(buf.len() as f64)),
            ("byteLength", Json::Num(blob.len() as f64)),
        ]));
        buf.extend_from_slice(blob);
    }
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }

    let doc = Json::obj([
        ("asset", Json::obj([("version", Json::from("2.0"))])),
        ("scene", Json::Num(0.0)),
        (
            "scenes",
            Json::arr([Json::obj([("nodes", Json::arr([Json::Num(0.0)]))])]),
        ),
        (
            "nodes",
            Json::arr([Json::obj([
                ("mesh", Json::Num(0.0)),
                ("name", Json::from("box")),
            ])]),
        ),
        (
            "meshes",
            Json::arr([Json::obj([
                ("name", Json::from("box")),
                (
                    "primitives",
                    Json::arr([Json::obj([
                        (
                            "attributes",
                            Json::obj([
                                ("POSITION", Json::Num(0.0)),
                                ("NORMAL", Json::Num(1.0)),
                                ("TEXCOORD_0", Json::Num(2.0)),
                            ]),
                        ),
                        ("indices", Json::Num(3.0)),
                        ("material", Json::Num(0.0)),
                    ])]),
                ),
            ])]),
        ),
        (
            "materials",
            Json::arr([Json::obj([
                ("name", Json::from("checker")),
                (
                    "pbrMetallicRoughness",
                    Json::obj([
                        (
                            "baseColorTexture",
                            Json::obj([("index", Json::Num(0.0))]),
                        ),
                        ("metallicFactor", Json::Num(0.0)),
                        ("roughnessFactor", Json::Num(0.8)),
                    ]),
                ),
            ])]),
        ),
        (
            "textures",
            Json::arr([Json::obj([
                ("source", Json::Num(0.0)),
                ("sampler", Json::Num(0.0)),
            ])]),
        ),
        ("samplers", Json::arr([empty_obj()])),
        (
            "images",
            Json::arr([Json::obj([
                ("bufferView", Json::Num(4.0)),
                ("mimeType", Json::from("image/png")),
            ])]),
        ),
        (
            "accessors",
            Json::arr([
                Json::obj([
                    ("bufferView", Json::Num(0.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(pos.len() as f64)),
                    ("type", Json::from("VEC3")),
                    ("min", num_arr(&[f64::from(lo[0]), f64::from(lo[1]), f64::from(lo[2])])),
                    ("max", num_arr(&[f64::from(hi[0]), f64::from(hi[1]), f64::from(hi[2])])),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(1.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(nrm.len() as f64)),
                    ("type", Json::from("VEC3")),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(2.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(uv.len() as f64)),
                    ("type", Json::from("VEC2")),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(3.0)),
                    ("componentType", Json::Num(5123.0)),
                    ("count", Json::Num(idx.len() as f64)),
                    ("type", Json::from("SCALAR")),
                ]),
            ]),
        ),
        ("bufferViews", Json::arr(views)),
        (
            "buffers",
            Json::arr([Json::obj([("byteLength", Json::Num(buf.len() as f64))])]),
        ),
    ]);

    let mut js = doc.to_string().into_bytes();
    while !js.len().is_multiple_of(4) {
        js.push(b' ');
    }
    let body_len = 8 + js.len() + 8 + buf.len();
    let total_len = 12 + body_len;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&0x4654_6C67_u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2_u32.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(buf.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&buf);
    out
}

fn write_textured_glb(path: &Path, size: u32) -> Result<(), String> {
    std::fs::write(path, build_textured_glb(size))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn copy_assets(dest: &Path) -> Result<(), String> {
    let src = sepulcra_assets();
    if dest.exists() {
        remove_tree(dest)?;
    }
    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    for name in ["recipes", "anims"] {
        copy_tree(&src.join(name), &dest.join(name))?;
    }
    let characters = src.join("characters");
    if characters.is_dir() {
        copy_tree(&characters, &dest.join("characters"))?;
    }
    let models = dest.join("models");
    std::fs::create_dir_all(&models).map_err(|e| format!("{}: {e}", models.display()))?;
    for name in ["style.json", "style.toml"] {
        let from = src.join(name);
        let to = dest.join(name);
        std::fs::copy(&from, &to)
            .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))?;
    }
    Ok(())
}

fn call_error(m: &mut Mcp, tool: &str, args: Json) -> Result<Option<Json>, String> {
    let (is_err, parsed) = m.call_json(tool, args)?;
    if is_err {
        Ok(Some(parsed))
    } else {
        Ok(None)
    }
}

fn timed(m: &mut Mcp, tool: &str, args: Json) -> Result<(Json, f64), String> {
    let t0 = Instant::now();
    let r = m.json(tool, args)?;
    Ok((r, t0.elapsed().as_secs_f64() * 1000.0))
}

fn str_set(v: Option<&Json>) -> BTreeSet<String> {
    v.and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn obj_keys(v: Option<&Json>) -> BTreeSet<String> {
    v.and_then(Json::as_object)
        .map(|pairs| pairs.iter().map(|(k, _)| k.clone()).collect())
        .unwrap_or_default()
}

fn json_contains_enabled_true_only(v: &Json) -> bool {
    let mut saw_true = false;
    let mut saw_false = false;
    fn walk(node: &Json, saw_true: &mut bool, saw_false: &mut bool) {
        match node {
            Json::Obj(pairs) => {
                for (k, val) in pairs {
                    if k == "enabled" {
                        if let Some(b) = val.as_bool() {
                            if b {
                                *saw_true = true;
                            } else {
                                *saw_false = true;
                            }
                        }
                    }
                    walk(val, saw_true, saw_false);
                }
            }
            Json::Arr(items) => {
                for item in items {
                    walk(item, saw_true, saw_false);
                }
            }
            _ => {}
        }
    }
    walk(v, &mut saw_true, &mut saw_false);
    saw_true && !saw_false
}

struct ChurnGuard {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ChurnGuard {
    fn finish(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for ChurnGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Runs `studio_check`: Sepulcra's props and creatures through the stage, taste checks,
/// violation-and-fix cycle, textured glTF, refusals, world invariance, and concurrent churn.
pub fn studio_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    let port = cx.port;
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = out.join("assets");
    copy_assets(&assets)?;

    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--adapter",
        DEFAULT_ADAPTER,
    ];

    let mut summary = Json::obj([
        ("adapter", Json::from(DEFAULT_ADAPTER)),
        ("subjects", empty_obj()),
        ("timings_ms", empty_obj()),
        ("captures", empty_obj()),
    ]);
    let mut subjects_obj = empty_obj();
    let mut timings_obj = empty_obj();
    let mut captures_obj = empty_obj();

    let mut tally = Tally::new(cx);
    let mut eng = ProcEngine::start(&exe, port, &out.join("engine.log"), &args, &root())?;
    let res = (|| -> Result<(), String> {
        let mut m = Mcp::connect(&url_for(port), "studio-check", false, Some("all"))?;
        let world0 = m
            .json(
                "engine_info",
                Json::obj([("response_format", Json::from("detailed"))]),
            )?
            .get("world")
            .cloned()
            .unwrap_or_else(empty_obj);

        // 1. The stage (`studio_stage` returns `rigs` and `shots` as keyed JSON objects)
        tally.cx.say("the stage");
        let stage = m.json("studio_stage", empty_obj())?;
        let rigs = obj_keys(stage.get("rigs"));
        let expected_rigs: BTreeSet<String> = ["neutral", "game", "worst"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        tally.check(
            rigs == expected_rigs,
            "three light rigs (neutral, game, worst)",
        );
        let shots = obj_keys(stage.get("shots"));
        let expected_shots: BTreeSet<String> = ["close_up", "gameplay", "worst_light", "phone", "igpu"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        tally.check(shots == expected_shots, "the shot set has five shots");
        tally.check(
            text(&stage, "rules_source") == Some("style.toml")
                && is_truthy(at(&stage, "rules.palette.families.player")),
            "Sepulcra's style.toml is read (families, taste thresholds)",
        );

        // 2. style_check: every recipe, every tier
        tally.cx.say("style_check: every recipe, every tier");
        let (sc, sc_ms) = timed(&mut m, "style_check", Json::obj([("folder", Json::from("recipes"))]))?;
        timings_obj.set("style_check_folder", Json::Num(round_n(sc_ms, 1)));
        let sc_passed = sc.get("passed").and_then(Json::as_bool) == Some(true);
        let sc_subjects = sc.get("subjects").and_then(Json::as_u64).unwrap_or(0);
        let sc_failed = sc.get("failed").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            sc_passed && sc_subjects >= 30,
            format!("{sc_subjects} subjects, {sc_failed} failing ({sc_ms:.0} ms)"),
        );
        let w3 = m.json(
            "style_check",
            Json::obj([
                ("recipe", Json::from("recipes/warding_stone.json")),
                ("params", Json::obj([("tier", Json::Num(3.0))])),
                ("variants", Json::Bool(false)),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        let tri = at(&w3, "results.0.all")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|c| text(c, "check") == Some("triangles")))
            .ok_or_else(|| format!("warding_stone tier 3 missing triangles check: {w3}"))?;
        let tri_max = tri.get("max").and_then(Json::as_u64).unwrap_or(0);
        let tri_val = tri.get("value").cloned().unwrap_or(Json::Null);
        let tri_rule = text(tri, "rule").unwrap_or("");
        tally.check(
            tri_max == 3000 && tri_rule.ends_with("budget[2].max_triangles"),
            format!("tier III takes the tier-3 budget ({tri_val} of {tri_max}, {tri_rule})"),
        );

        // 3. studio_check: props and creatures
        tally.cx.say("studio_check: props and creatures");
        let mut fence_exempt: Vec<String> = Vec::new();
        for &name in PROPS.iter().chain(CREATURES.iter()) {
            let (r, ms) = timed(
                &mut m,
                "studio_check",
                Json::obj([
                    ("recipe", Json::from(format!("recipes/{name}.json"))),
                    ("response_format", Json::from("detailed")),
                    ("image", Json::Bool(false)),
                ]),
            )?;
            let exempt: Vec<String> = at(&r, "report.all")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|c| is_truthy(c.get("exempt")))
                        .filter_map(|c| text(c, "check").map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if name == "graveyard_fence" {
                fence_exempt = exempt.clone();
            }
            let errs: Vec<Json> = r
                .get("errors")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| text(e, "check").map(Json::from))
                        .collect()
                })
                .unwrap_or_default();
            let siblings = Json::Obj(
                r.get("siblings")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| {
                                Some((
                                    text(s, "subject")?.to_owned(),
                                    s.get("iou_with_subject").cloned().unwrap_or(Json::Null),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            );
            let img_path = at(&r, "image.path").cloned().unwrap_or(Json::Null);
            subjects_obj.set(
                name,
                Json::obj([
                    ("passed", r.get("passed").cloned().unwrap_or(Json::Null)),
                    ("errors", Json::arr(errs)),
                    (
                        "exempt",
                        Json::arr(exempt.iter().map(|s| Json::from(s.as_str()))),
                    ),
                    ("ms", Json::Num(round_n(ms, 1))),
                    (
                        "px_gameplay",
                        at(&r, "measures.gameplay.px_height").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "px_phone",
                        at(&r, "measures.phone.px_height").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "contrast",
                        at(&r, "measures.gameplay.contrast").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "contrast_worst",
                        at(&r, "measures.worst_light.contrast").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "spread",
                        at(&r, "measures.game_light.spread").cloned().unwrap_or(Json::Null),
                    ),
                    (
                        "solidity",
                        at(&r, "measures.thumbnails.solidity").cloned().unwrap_or(Json::Null),
                    ),
                    ("siblings", siblings),
                    ("image", img_path.clone()),
                    (
                        "lod_gameplay",
                        at(&r, "measures.gameplay.lod").cloned().unwrap_or(Json::Null),
                    ),
                ]),
            );
            captures_obj.set(format!("check_{name}"), img_path);
            let note = if exempt.is_empty() {
                String::new()
            } else {
                format!(" (exempt: {})", exempt.join(", "))
            };
            let px_g = at(&r, "measures.gameplay.px_height")
                .and_then(Json::as_f64)
                .unwrap_or(0.0);
            let c_g = at(&r, "measures.gameplay.contrast")
                .and_then(Json::as_f64)
                .unwrap_or(0.0);
            let c_w = at(&r, "measures.worst_light.contrast")
                .and_then(Json::as_f64)
                .unwrap_or(0.0);
            let failed = r.get("failed").and_then(Json::as_u64).unwrap_or(0);
            tally.check(
                r.get("passed").and_then(Json::as_bool) == Some(true),
                format!(
                    "{name}: {failed} errors{note}; {px_g:.0} px from the game camera, contrast {c_g:.3} / backlit {c_w:.3} ({ms:.0} ms)"
                ),
            );
        }
        tally.check(
            fence_exempt == ["flat_lighting"],
            "the fence's flat lighting is reported, as exempt (deliberate style)",
        );

        let conc = m.call(
            "studio_check",
            Json::obj([
                ("recipe", Json::from("recipes/shambler.json")),
                ("image", Json::Bool(false)),
            ]),
        )?;
        let det = m.call(
            "studio_check",
            Json::obj([
                ("recipe", Json::from("recipes/shambler.json")),
                ("image", Json::Bool(false)),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        let conc_len = first_text(&conc).map(str::len).unwrap_or(0);
        let det_len = first_text(&det).map(str::len).unwrap_or(0);
        summary.set(
            "answer_bytes",
            Json::obj([
                ("concise", Json::Num(conc_len as f64)),
                ("detailed", Json::Num(det_len as f64)),
            ]),
        );
        tally.check(
            conc_len < det_len && conc_len < 6000,
            format!("concise answers are small ({conc_len} bytes; detailed {det_len})"),
        );

        // 4. Sheets, line-ups and stage frames
        tally.cx.say("sheets, line-ups and stage frames");
        let (shots_res, shots_ms) = timed(
            &mut m,
            "studio_sheet",
            Json::obj([
                (
                    "subjects",
                    Json::arr([
                        Json::from("recipes/warding_stone.json"),
                        Json::obj([
                            ("recipe", Json::from("recipes/warding_stone.json")),
                            ("params", Json::obj([("tier", Json::Num(3.0))])),
                        ]),
                        Json::from("recipes/sky_obelisk.json"),
                        Json::from("recipes/shambler.json"),
                        Json::from("recipes/skeleton_runner.json"),
                        Json::from("recipes/wraith.json"),
                    ]),
                ),
                ("views", Json::from("shots")),
                ("tile", Json::Num(160.0)),
            ]),
        )?;
        timings_obj.set("sheet_shot_set_6", Json::Num(round_n(shots_ms, 1)));
        captures_obj.set(
            "shot_set",
            at(&shots_res, "image.path").cloned().unwrap_or(Json::Null),
        );
        let tiles: Vec<&Json> = shots_res
            .get("subjects")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("tiles").and_then(Json::as_array))
                    .flatten()
                    .collect()
            })
            .unwrap_or_default();
        let game_ok = tiles
            .iter()
            .filter(|t| text(t, "view") == Some("gameplay"))
            .all(|t| t.get("px_height").and_then(Json::as_f64).unwrap_or(0.0) > 0.0);
        tally.check(
            tiles.len() == 30 && game_ok,
            format!("shot-set sheet: 6 subjects x 5 shots, px heights from the game camera ({shots_ms:.0} ms)"),
        );

        let (turn, turn_ms) = timed(
            &mut m,
            "studio_sheet",
            Json::obj([
                ("recipe", Json::from("recipes/brazier_cairn.json")),
                ("params", Json::obj([("tier", Json::Num(2.0))])),
                ("views", Json::Num(8.0)),
                (
                    "passes",
                    Json::arr([
                        Json::from("colour"),
                        Json::from("value"),
                        Json::from("silhouette"),
                    ]),
                ),
                ("tile", Json::Num(128.0)),
                ("references", Json::Bool(true)),
            ]),
        )?;
        captures_obj.set(
            "turntable",
            at(&turn, "image.path").cloned().unwrap_or(Json::Null),
        );
        let turn_tiles = at(&turn, "subjects.0.tiles")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        tally.check(
            turn_tiles == 24,
            format!("turntable: 8 angles x 3 passes ({turn_ms:.0} ms)"),
        );

        let stones: &[&str] = &[
            "warding_stone",
            "rune_pillar",
            "brazier_cairn",
            "sky_obelisk",
            "wall_segment",
            "tombstone",
        ];
        for (label, list) in [("stones", stones), ("creatures", CREATURES)] {
            let (lu, ms) = timed(
                &mut m,
                "studio_lineup",
                Json::obj([
                    (
                        "subjects",
                        Json::arr(list.iter().map(|s| Json::from(format!("recipes/{s}.json")))),
                    ),
                    ("response_format", Json::from("detailed")),
                ]),
            )?;
            captures_obj.set(
                format!("lineup_{label}"),
                at(&lu, "image.path").cloned().unwrap_or(Json::Null),
            );
            summary.set(
                format!("silhouette_iou_{label}"),
                lu.get("silhouette_iou").cloned().unwrap_or(Json::Null),
            );
            let heights = Json::Obj(
                lu.get("subjects")
                    .and_then(Json::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| {
                                Some((
                                    text(s, "subject")?.to_owned(),
                                    s.get("height_m").cloned().unwrap_or(Json::Null),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            );
            let count = lu
                .get("subjects")
                .and_then(Json::as_array)
                .map(<[Json]>::len)
                .unwrap_or(0);
            tally.check(
                count == list.len() && !is_truthy(lu.get("alike")),
                format!("line-up of {label}: heights {heights}, no sibling pair alike ({ms:.0} ms)"),
            );
        }

        let fr = m.json(
            "studio_stage",
            Json::obj([
                (
                    "subjects",
                    Json::arr([
                        Json::from("recipes/shambler.json"),
                        Json::from("recipes/warding_stone.json"),
                        Json::from("recipes/tombstone.json"),
                    ]),
                ),
                ("view", Json::from("three_quarter")),
                ("width", Json::Num(960.0)),
                ("height", Json::Num(540.0)),
            ]),
        )?;
        captures_obj.set("stage", at(&fr, "image.path").cloned().unwrap_or(Json::Null));
        let all_boxed = fr
            .get("subjects")
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().all(|s| s.get("px_height").is_some()));
        tally.check(all_boxed, "stage frame with the references: every subject boxed");

        let gp = m.json(
            "studio_stage",
            Json::obj([
                (
                    "subjects",
                    Json::arr([
                        Json::from("recipes/shambler.json"),
                        Json::from("recipes/warding_stone.json"),
                    ]),
                ),
                ("view", Json::from("gameplay")),
                ("width", Json::Num(640.0)),
                ("height", Json::Num(360.0)),
                ("references", Json::Bool(false)),
            ]),
        )?;
        captures_obj.set(
            "stage_gameplay",
            at(&gp, "image.path").cloned().unwrap_or(Json::Null),
        );
        let all_pos_px = gp
            .get("subjects")
            .and_then(Json::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .all(|s| s.get("px_height").and_then(Json::as_f64).unwrap_or(0.0) > 0.0)
            });
        tally.check(
            all_pos_px,
            "stage through the game camera reports pixel heights in its viewport",
        );

        let t0 = Instant::now();
        let one = m.json(
            "studio_stage",
            Json::obj([
                ("subjects", Json::arr([Json::from("recipes/tombstone.json")])),
                ("view", Json::from("front")),
                ("width", Json::Num(320.0)),
                ("height", Json::Num(240.0)),
            ]),
        )?;
        let d_one = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let after = m.json(
            "sight_frame",
            Json::obj([("width", Json::Num(320.0)), ("height", Json::Num(180.0))]),
        )?;
        let d_after = t1.elapsed().as_secs_f64();
        tally.check(
            one.get("image").is_some_and(|i| !i.is_null()) && d_one < 20.0,
            format!("a lone studio render lands ({d_one:.1} s)"),
        );
        tally.check(
            after.get("image").is_some_and(|i| !i.is_null()) && d_after < 10.0,
            format!("a capture right after a studio render answers ({d_after:.1} s)"),
        );

        // 5. A violation caught and fixed: a new graveyard prop
        tally.cx.say("a violation caught and fixed: a new graveyard prop");
        let recipe = assets.join("recipes").join("bone_pile.json");
        std::fs::write(&recipe, bone_pile_draft().to_pretty())
            .map_err(|e| format!("{}: {e}", recipe.display()))?;
        let draft_style = m.json(
            "style_check",
            Json::obj([("recipe", Json::from("recipes/bone_pile.json"))]),
        )?;
        let mut caught_rules = BTreeSet::new();
        if let Some(failing) = draft_style.get("failing").and_then(Json::as_array) {
            for f in failing {
                if let Some(errs) = f.get("errors").and_then(Json::as_array) {
                    for e in errs {
                        if let Some(c) = text(e, "check") {
                            caught_rules.insert(c.to_owned());
                        }
                    }
                }
            }
        }
        tally.check(
            draft_style.get("passed").and_then(Json::as_bool) == Some(false),
            format!("style_check catches the draft: {caught_rules:?}"),
        );
        let mark = m.json(
            "studio_sheet",
            Json::obj([
                ("recipe", Json::from("recipes/bone_pile.json")),
                (
                    "views",
                    Json::arr([
                        Json::from("front"),
                        Json::from("three_quarter"),
                        Json::from("gameplay"),
                        Json::from("phone"),
                    ]),
                ),
                (
                    "passes",
                    Json::arr([Json::from("colour"), Json::from("silhouette")]),
                ),
                ("tile", Json::Num(160.0)),
                ("mark", Json::from("bone_pile_v1")),
            ]),
        )?;
        tally.check(
            text(&mark, "mark") == Some("bone_pile_v1"),
            "the draft's sheet is marked",
        );
        let draft = m.json(
            "studio_check",
            Json::obj([
                ("recipe", Json::from("recipes/bone_pile.json")),
                (
                    "siblings",
                    Json::arr([
                        Json::from("recipes/tombstone.json"),
                        Json::from("recipes/graveyard_fence.json"),
                    ]),
                ),
            ]),
        )?;
        captures_obj.set(
            "bone_pile_draft_check",
            at(&draft, "image.path").cloned().unwrap_or(Json::Null),
        );
        let caught: BTreeSet<String> = draft
            .get("errors")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| text(e, "check").map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        summary.set(
            "draft",
            Json::obj([
                ("errors", draft.get("errors").cloned().unwrap_or(Json::Null)),
                ("next", at(&draft, "critique.next").cloned().unwrap_or(Json::Null)),
            ]),
        );
        let required: BTreeSet<String> = ["family_forbidden", "px_gameplay", "height", "triangles"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        tally.check(
            draft.get("passed").and_then(Json::as_bool) == Some(false)
                && required.is_subset(&caught),
            format!("studio_check catches the draft: {caught:?}"),
        );
        tally.cx.say("    critique, next steps:");
        if let Some(steps) = at(&draft, "critique.next").and_then(Json::as_array) {
            for s in steps {
                if let Some(line) = s.as_str() {
                    let clip: String = line.chars().take(150).collect();
                    tally.cx.say(format!("      - {clip}"));
                }
            }
        }

        std::fs::write(&recipe, bone_pile_revised().to_pretty())
            .map_err(|e| format!("{}: {e}", recipe.display()))?;
        let revised = m.json(
            "studio_check",
            Json::obj([
                ("recipe", Json::from("recipes/bone_pile.json")),
                (
                    "siblings",
                    Json::arr([
                        Json::from("recipes/tombstone.json"),
                        Json::from("recipes/graveyard_fence.json"),
                    ]),
                ),
            ]),
        )?;
        captures_obj.set(
            "bone_pile_revised_check",
            at(&revised, "image.path").cloned().unwrap_or(Json::Null),
        );
        summary.set(
            "revised",
            Json::obj([("errors", revised.get("errors").cloned().unwrap_or(Json::Null))]),
        );
        let rev_errs: Vec<&str> = revised
            .get("errors")
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|e| text(e, "check")).collect())
            .unwrap_or_default();
        let rev_failed = revised.get("failed").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            revised.get("passed").and_then(Json::as_bool) == Some(true),
            format!("the revision passes ({rev_failed} errors: {rev_errs:?})"),
        );

        let cmp = m.json(
            "studio_compare",
            Json::obj([("mark", Json::from("bone_pile_v1"))]),
        )?;
        captures_obj.set(
            "bone_pile_compare",
            at(&cmp, "image.path").cloned().unwrap_or(Json::Null),
        );
        let fixed_set = str_set(at(&cmp, "subjects.0.fixed"));
        let new_errs = at(&cmp, "subjects.0.new_errors").cloned().unwrap_or(Json::Null);
        let tiles_changed = cmp.get("tiles_changed").and_then(Json::as_u64).unwrap_or(0);
        let tiles_len = cmp
            .get("tiles")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0) as u64;
        summary.set(
            "compare",
            Json::obj([
                (
                    "fixed",
                    at(&cmp, "subjects.0.fixed").cloned().unwrap_or(Json::Null),
                ),
                ("new", new_errs.clone()),
                ("tiles_changed", Json::Num(tiles_changed as f64)),
                (
                    "facts_changed",
                    at(&cmp, "subjects.0.facts_changed")
                        .cloned()
                        .unwrap_or(Json::Null),
                ),
            ]),
        );
        tally.check(
            caught_rules.is_subset(&fixed_set)
                && !is_truthy(Some(&new_errs))
                && tiles_changed == tiles_len,
            format!("studio_compare against the mark: fixed {fixed_set:?}, every tile changed"),
        );

        // 6. Textured glTF
        tally
            .cx
            .say("a textured glTF (palette not measured, renders across frames)");
        write_textured_glb(&assets.join("models").join("checker_box.glb"), 8)?;
        let tex = m.json(
            "studio_check",
            Json::obj([
                ("recipe", Json::from("models/checker_box.glb")),
                ("siblings", Json::arr([])),
                ("image", Json::Bool(false)),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        captures_obj.set(
            "textured_check",
            at(&tex, "image.path").cloned().unwrap_or(Json::Null),
        );
        let notes: Vec<&str> = at(&tex, "report.not_measured")
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        let has_palette_err = tex
            .get("errors")
            .and_then(Json::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .any(|e| text(e, "check").is_some_and(|c| c.starts_with("palette")))
            });
        tally.check(
            notes.iter().any(|n| n.contains("not measured")) && !has_palette_err,
            format!("its palette checks are reported as not measured ({:?})", notes.first()),
        );
        let sheet_t = m.json(
            "studio_sheet",
            Json::obj([
                ("recipe", Json::from("models/checker_box.glb")),
                ("views", Json::Num(6.0)),
                (
                    "passes",
                    Json::arr([Json::from("colour"), Json::from("silhouette")]),
                ),
                ("tile", Json::Num(128.0)),
            ]),
        )?;
        let tex_tiles = at(&sheet_t, "subjects.0.tiles")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        tally.check(
            tex_tiles == 12,
            "a 12-tile sheet of it renders (its upload stays pinned between frames)",
        );
        captures_obj.set(
            "textured_sheet",
            at(&sheet_t, "image.path").cloned().unwrap_or(Json::Null),
        );

        // 7. Refusals
        tally.cx.say("refusals");
        let e1 = call_error(
            &mut m,
            "studio_sheet",
            Json::obj([
                (
                    "subjects",
                    Json::arr(PROPS[..7].iter().map(|s| Json::from(format!("recipes/{s}.json")))),
                ),
                ("views", Json::Num(16.0)),
            ]),
        )?;
        tally.check(
            e1.as_ref()
                .and_then(|e| text(e, "message"))
                .is_some_and(|msg| msg.contains("at most 96")),
            "a sheet over 96 tiles is refused",
        );
        let e2 = call_error(
            &mut m,
            "studio_compare",
            Json::obj([("mark", Json::from("never_made"))]),
        )?;
        tally.check(
            e2.as_ref().and_then(|e| text(e, "error")) == Some("unknown_mark"),
            "an unknown mark is refused (unknown_mark)",
        );
        let e3 = call_error(
            &mut m,
            "studio_check",
            Json::obj([("recipe", Json::from("recipes/nope.json"))]),
        )?;
        let e3_code = e3.as_ref().and_then(|e| text(e, "error"));
        tally.check(
            e3_code.is_some_and(|c| !c.is_empty() && c != "?"),
            format!("a missing recipe is a structured error ({e3_code:?})"),
        );
        let e4 = call_error(
            &mut m,
            "style_check",
            Json::obj([("folder", Json::from("../outside"))]),
        )?;
        tally.check(e4.is_some(), "a folder outside the assets root is refused");

        // 8. World untouched
        let world1 = m
            .json(
                "engine_info",
                Json::obj([("response_format", Json::from("detailed"))]),
            )?
            .get("world")
            .cloned()
            .unwrap_or_else(empty_obj);
        let h0 = text(&world0, "state_hash");
        let h1 = text(&world1, "state_hash");
        let ent0 = world0.get("entities").and_then(Json::as_u64);
        let ent1 = world1.get("entities").and_then(Json::as_u64);
        tally.check(
            h1 == h0 && ent1 == Some(0) && ent0 == Some(0),
            format!("the world is untouched (hash {h1:?}, {ent1:?} entities)"),
        );

        // 9. Textured glTF calls while another agent edits the world (streaming on)
        tally
            .cx
            .say("textured glTF calls while another agent edits the world (streaming on)");
        let st = m.json("stream_state", empty_obj())?;
        tally.check(
            json_contains_enabled_true_only(&st),
            "streaming is on (the default path)",
        );
        write_textured_glb(&assets.join("models").join("checker_cold.glb"), 8)?;
        std::thread::sleep(Duration::from_secs(11));

        let stop = Arc::new(AtomicBool::new(false));
        let edits = Arc::new(AtomicUsize::new(0));
        let churn_errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let stop_th = Arc::clone(&stop);
        let edits_th = Arc::clone(&edits);
        let errs_th = Arc::clone(&churn_errors);
        let handle = std::thread::spawn(move || {
            let Ok(mut c) = Mcp::connect(&url_for(port), "churn", false, Some("all")) else {
                errs_th
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("churn failed to connect".to_owned());
                return;
            };
            while !stop_th.load(Ordering::Acquire) {
                let n = edits_th.load(Ordering::Relaxed);
                let spawned = c.json(
                    "world_spawn",
                    Json::obj([
                        ("shape", Json::from("model")),
                        ("recipe", Json::from("recipes/tombstone.json")),
                        ("position", num_arr(&[(n % 20) as f64, 0.0, -5.0])),
                    ]),
                );
                match spawned {
                    Ok(ent) => {
                        if let Some(id) = ent.get("id").cloned() {
                            if let Err(ex) = c.call("world_delete", Json::obj([("id", id)])) {
                                let clip: String = ex.chars().take(160).collect();
                                errs_th
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(clip);
                            } else {
                                edits_th.fetch_add(1, Ordering::Relaxed);
                            }
                        } else {
                            errs_th
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push("world_spawn missing id".to_owned());
                        }
                    }
                    Err(ex) => {
                        let clip: String = ex.chars().take(160).collect();
                        errs_th
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(clip);
                    }
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            c.close();
        });

        let churn = ChurnGuard {
            stop,
            handle: Some(handle),
        };
        while edits.load(Ordering::Relaxed) < 5
            && !churn
                .handle
                .as_ref()
                .is_none_or(std::thread::JoinHandle::is_finished)
            && churn_errors
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
        {
            std::thread::sleep(Duration::from_millis(50));
        }

        let mut churned = Vec::new();
        let mut during: usize = 0;
        for recipe in ["models/checker_cold.glb", "models/checker_box.glb"] {
            let short_name = recipe.rsplit('/').next().unwrap_or(recipe);
            let calls: [(&str, Json); 3] = [
                (
                    "studio_sheet",
                    Json::obj([
                        ("recipe", Json::from(recipe)),
                        ("views", Json::Num(8.0)),
                        (
                            "passes",
                            Json::arr([Json::from("colour"), Json::from("silhouette")]),
                        ),
                        ("tile", Json::Num(128.0)),
                    ]),
                ),
                (
                    "studio_check",
                    Json::obj([
                        ("recipe", Json::from(recipe)),
                        ("siblings", Json::arr([])),
                        ("image", Json::Bool(false)),
                    ]),
                ),
                (
                    "studio_stage",
                    Json::obj([
                        ("subjects", Json::arr([Json::from(recipe)])),
                        ("view", Json::from("front")),
                    ]),
                ),
            ];
            for (tool, args) in calls {
                let before = edits.load(Ordering::Relaxed);
                let err = call_error(&mut m, tool, args)?;
                during += edits.load(Ordering::Relaxed).saturating_sub(before);
                let status = match err {
                    None => "ok".to_owned(),
                    Some(e) => text(&e, "error").unwrap_or("?").to_owned(),
                };
                churned.push(format!("{short_name} {tool}: {status}"));
            }
        }
        churn.finish();
        let errs = churn_errors.lock().unwrap_or_else(|e| e.into_inner());
        let bad: Vec<&str> = churned
            .iter()
            .filter(|c| !c.ends_with(": ok"))
            .map(String::as_str)
            .collect();
        let ok_note = if bad.is_empty() {
            "all ok".to_owned()
        } else {
            bad.join("; ")
        };
        tally.check(
            bad.is_empty() && during >= 3 && errs.is_empty(),
            format!("every call ok while entities were spawned and deleted ({during} during the calls; {ok_note})"),
        );

        m.close();
        Ok(())
    })();

    let (_, log) = eng.stop()?;
    let val_errors = ProcEngine::validation_errors(&log);
    res?;
    tally.check(
        val_errors == Some(0),
        format!("zero validation errors at shutdown ({val_errors:?})"),
    );

    summary.set("subjects", subjects_obj);
    summary.set("timings_ms", timings_obj);
    summary.set("captures", captures_obj);
    summary.set(
        "failures",
        Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))),
    );
    let sum_path = out.join("summary.json");
    std::fs::write(&sum_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", sum_path.display()))?;
    tally.cx.say(format!("\nsummary: {}", sum_path.display()));
    tally.finish("all studio checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_glb_with_embedded_checker_png() {
        let glb = build_textured_glb(8);
        assert!(glb.len() > 28);
        let magic = u32::from_le_bytes([glb[0], glb[1], glb[2], glb[3]]);
        let version = u32::from_le_bytes([glb[4], glb[5], glb[6], glb[7]]);
        let total = u32::from_le_bytes([glb[8], glb[9], glb[10], glb[11]]) as usize;
        assert_eq!(magic, 0x4654_6C67);
        assert_eq!(version, 2);
        assert_eq!(total, glb.len());

        let json_len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        let doc_str = std::str::from_utf8(&glb[20..20 + json_len]).unwrap().trim_end();
        let doc = Json::parse(doc_str).unwrap();
        assert_eq!(text(&doc, "asset.version"), Some("2.0"));
        assert_eq!(at(&doc, "accessors.0.count").and_then(Json::as_u64), Some(24));
        assert_eq!(at(&doc, "accessors.3.count").and_then(Json::as_u64), Some(36));

        let bin_hdr = 20 + json_len;
        let bin_len = u32::from_le_bytes([
            glb[bin_hdr],
            glb[bin_hdr + 1],
            glb[bin_hdr + 2],
            glb[bin_hdr + 3],
        ]) as usize;
        assert_eq!(&glb[bin_hdr + 4..bin_hdr + 8], b"BIN\0");
        assert_eq!(bin_hdr + 8 + bin_len, glb.len());

        let img_off = at(&doc, "bufferViews.4.byteOffset").and_then(Json::as_u64).unwrap() as usize;
        let img_len = at(&doc, "bufferViews.4.byteLength").and_then(Json::as_u64).unwrap() as usize;
        let bin = &glb[bin_hdr + 8..bin_hdr + 8 + bin_len];
        let decoded = png::decode(&bin[img_off..img_off + img_len]).unwrap();
        assert_eq!((decoded.width, decoded.height), (8, 8));
        assert_eq!(&decoded.rgba[0..4], &[40, 160, 200, 255]);
        assert_eq!(&decoded.rgba[4..8], &[200, 60, 40, 255]);
    }

    #[test]
    fn bone_pile_recipes_have_expected_parts_and_materials() {
        let draft = bone_pile_draft();
        let revised = bone_pile_revised();
        assert_eq!(text(&draft, "name"), Some("bone_pile"));
        assert_eq!(at(&draft, "parts").and_then(Json::as_array).map(<[Json]>::len), Some(2));
        assert_eq!(at(&revised, "parts").and_then(Json::as_array).map(<[Json]>::len), Some(4));
        assert_eq!(text(&revised, "finish.0.op"), Some("ground_shade"));
    }

    #[test]
    fn checks_enabled_true_without_false() {
        let on = Json::obj([("enabled", Json::Bool(true)), ("hlod", Json::obj([] as [(&str, Json); 0]))]);
        assert!(json_contains_enabled_true_only(&on));
        let mixed = Json::obj([
            ("enabled", Json::Bool(true)),
            ("hlod", Json::obj([("enabled", Json::Bool(false))])),
        ]);
        assert!(!json_contains_enabled_true_only(&mixed));
        let off = Json::obj([("enabled", Json::Bool(false))]);
        assert!(!json_contains_enabled_true_only(&off));
    }

    #[test]
    fn obj_keys_matches_studio_stage_rigs_and_shots_objects() {
        let stage = Json::obj([
            (
                "rigs",
                Json::obj([
                    ("neutral", empty_obj()),
                    ("game", empty_obj()),
                    ("worst", empty_obj()),
                ]),
            ),
            (
                "shots",
                Json::obj([
                    ("close_up", Json::from("desc")),
                    ("gameplay", Json::from("desc")),
                    ("worst_light", Json::from("desc")),
                    ("phone", Json::from("desc")),
                    ("igpu", Json::from("desc")),
                ]),
            ),
        ]);
        let expected_rigs: BTreeSet<String> = ["neutral", "game", "worst"].into_iter().map(str::to_owned).collect();
        let expected_shots: BTreeSet<String> = ["close_up", "gameplay", "worst_light", "phone", "igpu"].into_iter().map(str::to_owned).collect();
        assert_eq!(obj_keys(stage.get("rigs")), expected_rigs);
        assert_eq!(obj_keys(stage.get("shots")), expected_shots);
        assert!(obj_keys(Some(&Json::arr([Json::from("neutral")]))).is_empty());
    }

    #[test]
    fn copy_assets_copies_characters_dna_when_present() {
        let dest = std::env::temp_dir().join(format!("specula-studio-copy-{}", std::process::id()));
        copy_assets(&dest).unwrap();
        assert!(dest.join("recipes").is_dir());
        assert!(dest.join("anims").is_dir());
        if sepulcra_assets().join("characters").is_dir() {
            assert!(dest.join("characters").is_dir(), "characters/ must be copied alongside recipes/ and anims/");
            assert!(
                dest.join("characters").join("oathbreaker.dna.json").is_file(),
                "oathbreaker.dna.json must be copied for style_check DNA lock"
            );
        }
        let _ = remove_tree(&dest);
    }
}
