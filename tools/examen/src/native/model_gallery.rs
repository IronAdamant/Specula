//! `model_gallery_check`: every Sepulcra recipe (all tiers) built and rendered in a moonlit
//! gallery scene over MCP (ported from `scripts/model_gallery.py`).
//!
//! Checks:
//! - `model_build` reports for every non-texgraph recipe (and tiers 1..=3 for tiered recipes);
//! - `world_batch` spawns the sorted layout, ground, 3 tombstone twins, a hidden stone, and a
//!   `ui`-layer marker;
//! - broken recipe (`tier: 9`) is refused with `recipe_invalid` / `OutOfRange`;
//! - `overview`, `overview_lod0` (`lod: 0`), `overview_ui` (`include_ui: true`) and `front_row`
//!   captures verify every gallery model is an on-screen subject with its recipe, hidden and UI
//!   markers stay excluded from the default capture, `include_ui` brings `/ui/cursor` back,
//!   forced `lod: 0` builds every model at LOD 0 (`coarser_lod == 0`), zero capture warnings,
//!   and identical specs share one GPU build (`builds_uploaded == entries.len() + 1`);
//! - zero validation errors at shutdown;
//! - shutdown check with a parked capture and a large queue of heavy model builds returns
//!   promptly (`< 5 s`), answers both callers with `"shutting down"`, and logs zero validation
//!   errors.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use specula_core::Json;

use super::mcp::{exe_path, first_text, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ELEV_DEG: f64 = 30.0;
const AZ_DEG: f64 = 60.0;

#[derive(Clone, Debug, PartialEq)]
struct RecipeSpec {
    label: String,
    rel: String,
    tier: Option<u64>,
}

#[derive(Clone, Debug)]
struct Entry {
    spec: RecipeSpec,
    report: Json,
    size: [f64; 3],
    lo: [f64; 3],
    pos: [f64; 3],
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn read_vec3(v: &Json) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

fn params_for(spec: &RecipeSpec) -> Json {
    match spec.tier {
        Some(t) => Json::obj([("tier", Json::Num(t as f64))]),
        None => empty_obj(),
    }
}

fn night_env() -> Json {
    let elev = ELEV_DEG.to_radians();
    let az = AZ_DEG.to_radians();
    let sun_dir = [elev.cos() * az.sin(), elev.sin(), elev.cos() * az.cos()];
    Json::obj([
        ("sun_direction", vec3(sun_dir)),
        ("sun_color", Json::from("#c9d6ff")),
        ("sun_intensity", Json::Num(1.3)),
        ("ambient_color", Json::from("#2a3448")),
        ("ambient_intensity", Json::Num(2.2)),
        ("exposure", Json::Num(1.1)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#0b1020")),
        (
            "shadow",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("distance", Json::Num(160.0)),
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
            "sky",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("ground", Json::from("#06080e")),
            ]),
        ),
    ])
}

fn discover_recipes(assets: &Path) -> Result<Vec<RecipeSpec>, String> {
    let dir = assets.join("recipes");
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            files.push(path);
        }
    }
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let contents =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if contents.contains("\"texgraph\"") {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("non-utf8 filename: {}", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("non-utf8 stem: {}", path.display()))?;
        let rel = format!("recipes/{file_name}");
        if contents.contains("\"tier\"") {
            for t in 1..=3 {
                out.push(RecipeSpec {
                    label: format!("{stem} {t}"),
                    rel: rel.clone(),
                    tier: Some(t),
                });
            }
        } else {
            out.push(RecipeSpec {
                label: stem.to_owned(),
                rel,
                tier: None,
            });
        }
    }
    Ok(out)
}

/// Arranges entries in rows of ~60 m width, small footprints first and tall models at the back.
/// Returns `(width, depth, first_row_len)`.
fn layout_entries(entries: &mut [Entry]) -> (f64, f64, usize) {
    entries.sort_by(|a, b| {
        let tall_a = a.size[1] > 6.0;
        let tall_b = b.size[1] > 6.0;
        tall_a
            .cmp(&tall_b)
            .then_with(|| (a.size[0] * a.size[2]).total_cmp(&(b.size[0] * b.size[2])))
    });
    let gap = 2.0;
    let row_width = 60.0;
    let mut x = 0.0;
    let mut z = 0.0;
    let mut row_depth = 0.0_f64;
    let mut row_widths: Vec<f64> = Vec::new();
    let mut cur_row_sum = 0.0;
    let mut first_row_len = 0usize;
    let mut in_first_row = true;
    for e in entries.iter_mut() {
        let w = e.size[0];
        let d = e.size[2];
        if x > 0.0 && x + w > row_width {
            row_widths.push(cur_row_sum);
            cur_row_sum = 0.0;
            in_first_row = false;
            x = 0.0;
            z -= row_depth + gap * 2.0;
            row_depth = 0.0;
        }
        e.pos = [
            x + w / 2.0 - (e.lo[0] + w / 2.0),
            (-e.lo[1]).max(0.0),
            z - d / 2.0 - (e.lo[2] + d / 2.0),
        ];
        if in_first_row {
            first_row_len += 1;
        }
        cur_row_sum += w + gap;
        x += w + gap;
        row_depth = row_depth.max(d);
    }
    row_widths.push(cur_row_sum);
    let depth = -(z - row_depth);
    let width = row_widths.into_iter().fold(0.0_f64, f64::max);
    (width, depth, first_row_len)
}

fn overview_camera(width: f64, depth: f64) -> ([f64; 3], [f64; 3]) {
    let (lo_x, hi_x, lo_z, hi_z) = (-9.0, width, -depth, 3.0);
    let centre = [(lo_x + hi_x) / 2.0, 2.0, (lo_z + hi_z) / 2.0];
    let radius = (hi_x - lo_x).hypot(hi_z - lo_z) / 2.0 + 2.0;
    let dist = radius / (45.0_f64 / 2.0).to_radians().sin();
    let aim = [0.35_f64, 0.55, 0.9];
    let norm = (aim[0] * aim[0] + aim[1] * aim[1] + aim[2] * aim[2]).sqrt();
    let eye = [
        centre[0] + dist * aim[0] / norm,
        centre[1] + dist * aim[1] / norm,
        centre[2] + dist * aim[2] / norm,
    ];
    (eye, centre)
}

fn heavy_recipe() -> Json {
    let mut ops = vec![
        Json::obj([("op", Json::from("subdivide")), ("levels", Json::Num(4.0))]),
        Json::obj([("op", Json::from("subdivide")), ("levels", Json::Num(2.0))]),
    ];
    for _ in 0..30 {
        ops.push(Json::obj([
            ("op", Json::from("displace")),
            ("amount", Json::Num(0.01)),
            ("scale", Json::Num(0.5)),
            ("octaves", Json::Num(6.0)),
        ]));
    }
    for _ in 0..10 {
        ops.push(Json::obj([
            ("op", Json::from("ao")),
            ("amount", Json::Num(0.3)),
        ]));
    }
    let part = |i: usize| {
        Json::obj([
            ("name", Json::from(format!("p{i}"))),
            ("material", Json::from("carved_stone")),
            (
                "shape",
                Json::obj([
                    ("op", Json::from("box")),
                    ("size", vec3([1.0, 1.0, 1.0])),
                ]),
            ),
            ("ops", Json::arr(ops.clone())),
        ])
    };
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("heavy")),
        ("lods", Json::arr([Json::Num(0.5), Json::Num(0.25)])),
        (
            "budget",
            Json::obj([("max_triangles", Json::Num(200_000.0))]),
        ),
        ("parts", Json::arr([part(0), part(1)])),
    ])
}

fn subject_map(packet: &Json) -> std::collections::BTreeMap<String, &Json> {
    let mut out = std::collections::BTreeMap::new();
    if let Some(arr) = packet.get("subjects").and_then(Json::as_array) {
        for s in arr {
            if let Some(name) = text(s, "name") {
                out.insert(name.to_owned(), s);
            }
        }
    }
    out
}

fn run_gallery(mcp: &mut Mcp, tally: &mut Tally<'_>, assets: &Path, out: &Path) -> Result<(), String> {
    mcp.call(
        "agent_hello",
        Json::obj([
            ("name", Json::from("gallery")),
            ("role", Json::from("checker")),
        ]),
    )?;
    mcp.call("world_env", night_env())?;

    // 1. Reports for every recipe.
    let specs = discover_recipes(assets)?;
    let mut entries = Vec::with_capacity(specs.len());
    tally.cx.say(format!(
        "{:<24} {:<18} {:<18} {:>8}  materials",
        "model", "tris per LOD", "size (m)", "build ms"
    ));
    for spec in specs {
        let r = mcp.json(
            "model_build",
            Json::obj([
                ("recipe", Json::from(spec.rel.as_str())),
                ("params", params_for(&spec)),
            ]),
        )?;
        let lo = at(&r, "bounds.min")
            .and_then(read_vec3)
            .ok_or_else(|| format!("{} missing bounds.min", spec.label))?;
        let hi = at(&r, "bounds.max")
            .and_then(read_vec3)
            .ok_or_else(|| format!("{} missing bounds.max", spec.label))?;
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let tris = r
            .get("lods")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|l| l.get("triangles").and_then(Json::as_u64).unwrap_or(0).to_string())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default();
        let mats = r
            .get("materials")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Json::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let build_ms = r.get("build_ms").and_then(Json::as_f64).unwrap_or(0.0);
        tally.cx.say(format!(
            "{:<24} {:<18} {:<18} {:>8.1}  {}",
            spec.label,
            tris,
            format!("{:.1} x {:.1} x {:.1}", size[0], size[1], size[2]),
            build_ms,
            mats
        ));
        if let Some(notes) = r.get("notes").and_then(Json::as_array) {
            for note in notes {
                if let Some(s) = note.as_str() {
                    tally.cx.say(format!("{:<24} note: {s}", ""));
                }
            }
        }
        entries.push(Entry {
            spec,
            report: r,
            size,
            lo,
            pos: [0.0; 3],
        });
    }

    // 2. Layout and batch spawn.
    let (width, depth, first_row_len) = layout_entries(&mut entries);
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/gallery")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("quad")),
            ("path", Json::from("/gallery/ground")),
            ("position", vec3([width / 2.0, 0.0, -depth / 2.0])),
            ("scale", vec3([width + 20.0, 1.0, depth + 20.0])),
            ("color", Json::from("#5b6470")),
            ("roughness", Json::Num(0.9)),
        ]),
    ];
    for e in &entries {
        let name = e.spec.label.replace(' ', "_");
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/gallery/{name}"))),
            ("recipe", Json::from(e.spec.rel.as_str())),
            ("params", params_for(&e.spec)),
            ("position", vec3(e.pos)),
            ("tags", Json::arr([Json::from("gallery")])),
        ]));
    }
    for k in 0..3 {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/gallery/twin_{k}"))),
            ("recipe", Json::from("recipes/tombstone.json")),
            ("position", vec3([-4.0 - 2.0 * k as f64, 0.0, 2.0])),
        ]));
    }
    ops.push(Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("model")),
        ("path", Json::from("/gallery/hidden_stone")),
        ("recipe", Json::from("recipes/warding_stone.json")),
        ("position", vec3([-8.0, 0.0, -4.0])),
        ("visible", Json::Bool(false)),
    ]));
    ops.push(Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("group")),
        ("path", Json::from("/ui")),
        ("layer", Json::from("ui")),
    ]));
    ops.push(Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("cube")),
        ("path", Json::from("/ui/cursor")),
        ("position", vec3([width / 2.0, 0.2, 3.0])),
        ("scale", vec3([3.0, 0.2, 3.0])),
        ("color", Json::from("#3fe0d0")),
        ("emissive", Json::Num(2.0)),
    ]));
    let expected_ops = ops.len() as u64;
    let res = mcp.json("world_batch", Json::obj([("ops", Json::arr(ops))]))?;
    let applied = res.get("applied").and_then(Json::as_u64).unwrap_or(0);
    tally.check(
        applied == expected_ops,
        format!("world_batch spawned {applied} of {expected_ops}"),
    );

    // 3. Broken recipe refused with structured error.
    let err = mcp.refused(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/warding_stone.json")),
            ("params", Json::obj([("tier", Json::Num(9.0))])),
        ]),
    )?;
    let e_code = text(&err, "error");
    let r_code = text(&err, "recipe_error.code");
    let r_path = text(&err, "recipe_error.path");
    tally.check(
        e_code == Some("recipe_invalid") && r_code == Some("OutOfRange"),
        format!("tier 9 refused: {e_code:?} {r_code:?} at {r_path:?}"),
    );

    // 4. Captures.
    let (eye, centre) = overview_camera(width, depth);
    let view = |extra: Option<(&str, Json)>| {
        let mut pairs = vec![
            ("width", Json::Num(1920.0)),
            ("height", Json::Num(1080.0)),
            ("eye", vec3(eye)),
            ("target", vec3(centre)),
            ("fov_y_deg", Json::Num(45.0)),
            ("time_s", Json::Num(1.0)),
            ("max_subjects", Json::Num(500.0)),
        ];
        if let Some(ex) = extra {
            pairs.push(ex);
        }
        Json::obj(pairs)
    };
    let overview = mcp.frame(view(None))?;
    let overview_lod0 = mcp.frame(view(Some(("lod", Json::Num(0.0)))))?;
    let overview_ui = mcp.frame(view(Some(("include_ui", Json::Bool(true)))))?;
    for (tag, p) in [
        ("overview", &overview),
        ("overview_lod0", &overview_lod0),
        ("overview_ui", &overview_ui),
    ] {
        tally.cx.say(format!(
            "capture {tag}: {}  models {}",
            text(p, "image.path").unwrap_or("?"),
            p.get("models").map(Json::to_string).unwrap_or_default()
        ));
    }
    let front_slice = &entries[..first_row_len.max(1).min(entries.len())];
    let fx = front_slice.iter().map(|e| e.pos[0]).sum::<f64>() / front_slice.len() as f64;
    let front_row = mcp.frame(Json::obj([
        ("width", Json::Num(1920.0)),
        ("height", Json::Num(1080.0)),
        ("eye", vec3([fx, 3.2, 9.0])),
        ("target", vec3([fx, 1.3, -2.5])),
        ("fov_y_deg", Json::Num(50.0)),
        ("time_s", Json::Num(1.0)),
        ("max_subjects", Json::Num(500.0)),
    ]))?;
    tally.cx.say(format!(
        "capture front_row: {}  models {}",
        text(&front_row, "image.path").unwrap_or("?"),
        front_row.get("models").map(Json::to_string).unwrap_or_default()
    ));

    let subjects = subject_map(&overview);
    let ui_subjects = subject_map(&overview_ui);
    let names: Vec<String> = entries.iter().map(|e| e.spec.label.replace(' ', "_")).collect();
    let missing: Vec<&String> = names.iter().filter(|n| !subjects.contains_key(*n)).collect();
    let offscreen: Vec<&String> = names
        .iter()
        .filter(|n| {
            subjects
                .get(*n)
                .is_some_and(|s| s.get("on_screen").and_then(Json::as_bool) != Some(true))
        })
        .collect();
    tally.check(
        missing.is_empty(),
        format!(
            "every gallery model is a subject ({}/{}; missing {missing:?})",
            names.len() - missing.len(),
            names.len()
        ),
    );
    tally.check(
        offscreen.is_empty(),
        format!("every gallery model is on screen (off: {offscreen:?})"),
    );
    let all_have_recipe = names.iter().all(|n| {
        subjects
            .get(n)
            .is_none_or(|s| text(s, "recipe").is_some_and(|r| r.starts_with("recipes/")))
    });
    tally.check(all_have_recipe, "subjects carry their recipe");
    tally.check(
        !subjects.contains_key("hidden_stone"),
        "the hidden model is not a subject",
    );
    tally.check(
        !subjects.contains_key("cursor"),
        "the ui marker is left out of the default capture",
    );
    tally.check(
        ui_subjects.contains_key("cursor"),
        "include_ui brings the ui marker back",
    );
    let missing_builds = at(&overview, "models.missing").and_then(Json::as_u64).unwrap_or(1);
    tally.check(
        missing_builds == 0,
        format!("no model lacks a build ({missing_builds})"),
    );
    let coarser_lod = at(&overview_lod0, "models.coarser_lod")
        .and_then(Json::as_u64)
        .unwrap_or(1);
    let lod0_count = at(&overview_lod0, "models.lod_histogram.0")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let lod_hist = at(&overview_lod0, "models.lod_histogram")
        .map(Json::to_string)
        .unwrap_or_default();
    tally.check(
        coarser_lod == 0 && lod0_count == (names.len() + 3) as u64,
        format!("lod 0 forced: {lod_hist}, {coarser_lod} drawn coarser, in the one capture that asked"),
    );
    let warnings = overview
        .get("warnings")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    tally.check(warnings.is_empty(), format!("no capture warnings {warnings:?}"));

    let perf = mcp.json("perf_frame", empty_obj())?;
    let builds_uploaded = at(&perf, "models.gpu.builds_uploaded")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    tally.check(
        builds_uploaded == (entries.len() + 1) as u64,
        format!(
            "builds uploaded {builds_uploaded} for {} model entities: twins share one",
            names.len() + 4
        ),
    );
    let offscreen_perf = perf.get("offscreen").map(Json::to_string).unwrap_or_default();
    tally.cx.say(format!("perf: offscreen {offscreen_perf}"));

    let summary = Json::obj([
        (
            "entries",
            Json::arr(entries.iter().map(|e| {
                Json::obj([
                    ("label", Json::from(e.spec.label.as_str())),
                    ("recipe", Json::from(e.spec.rel.as_str())),
                    ("params", params_for(&e.spec)),
                    ("pos", vec3(e.pos)),
                    ("report", e.report.clone()),
                ])
            })),
        ),
        (
            "captures",
            Json::obj([
                ("overview", Json::from(text(&overview, "image.path").unwrap_or(""))),
                ("overview_lod0", Json::from(text(&overview_lod0, "image.path").unwrap_or(""))),
                ("overview_ui", Json::from(text(&overview_ui, "image.path").unwrap_or(""))),
                ("front_row", Json::from(text(&front_row, "image.path").unwrap_or(""))),
            ]),
        ),
        (
            "packets",
            Json::obj([
                ("overview", Json::from(text(&overview, "image.packet_path").unwrap_or(""))),
                ("overview_lod0", Json::from(text(&overview_lod0, "image.packet_path").unwrap_or(""))),
                ("overview_ui", Json::from(text(&overview_ui, "image.packet_path").unwrap_or(""))),
                ("front_row", Json::from(text(&front_row, "image.packet_path").unwrap_or(""))),
            ]),
        ),
        ("models", perf.get("models").cloned().unwrap_or(Json::Null)),
    ]);
    let summary_path = out.join("gallery.json");
    std::fs::write(&summary_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    Ok(())
}

fn shutdown_check(exe: &Path, port: u64, assets_src: &Path, out: &Path, tally: &mut Tally<'_>) -> Result<(), String> {
    let assets = out.join("shutdown_assets");
    let _ = remove_tree(&assets);
    std::fs::create_dir_all(assets.join("recipes"))
        .map_err(|e| format!("{}: {e}", assets.display()))?;
    std::fs::copy(assets_src.join("style.json"), assets.join("style.json"))
        .map_err(|e| format!("copy style.json: {e}"))?;
    std::fs::write(assets.join("recipes").join("heavy.json"), heavy_recipe().to_string())
        .map_err(|e| format!("write heavy.json: {e}"))?;

    let assets_s = assets.to_string_lossy().into_owned();
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let log_path = out.join("shutdown.log");
    let args = [
        "--headless",
        "--assets",
        &assets_s,
        "--captures",
        &captures_s,
        "--worlds",
        &worlds_s,
    ];
    let mut engine = ProcEngine::start(exe, port, &log_path, &args, &root())?;
    let mut mcp = engine.mcp("shutdown-check")?;
    let cpus = thread::available_parallelism().map(|n| n.get()).unwrap_or(8);
    let total = 12 * cpus;
    for s in 0..total {
        mcp.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/heavy.json")),
                ("seed", Json::Num(s as f64)),
                (
                    "position",
                    vec3([((s % 24) * 2) as f64, 0.0, -(((s / 24) * 2) as f64)]),
                ),
            ]),
        )?;
    }

    let url = url_for(port);
    let url_cap = url.clone();
    let url_bld = url;
    let h_cap = thread::spawn(move || {
        let start = Instant::now();
        let res = (|| -> Result<(bool, String), String> {
            let mut c = Mcp::connect(&url_cap, "capture", true, Some("all"))?;
            let r = c.raw_call(
                "sight_frame",
                Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]),
            )?;
            let is_err = r.get("isError").and_then(Json::as_bool) == Some(true);
            let txt = first_text(&r).unwrap_or("").chars().take(120).collect::<String>();
            c.close();
            Ok((is_err, txt))
        })();
        (start.elapsed().as_secs_f64(), res)
    });
    let h_bld = thread::spawn(move || {
        let start = Instant::now();
        let res = (|| -> Result<(bool, String), String> {
            let mut c = Mcp::connect(&url_bld, "build", true, Some("all"))?;
            let r = c.raw_call(
                "model_build",
                Json::obj([
                    ("recipe", Json::from("recipes/heavy.json")),
                    ("seed", Json::Num(99.0)),
                ]),
            )?;
            let is_err = r.get("isError").and_then(Json::as_bool) == Some(true);
            let txt = first_text(&r).unwrap_or("").chars().take(120).collect::<String>();
            c.close();
            Ok((is_err, txt))
        })();
        (start.elapsed().as_secs_f64(), res)
    });

    thread::sleep(Duration::from_millis(500));
    let stopping = Instant::now();
    mcp.close();
    let (_, log) = engine.stop()?;
    let stop_s = stopping.elapsed().as_secs_f64();

    let cap_ans = h_cap.join().ok();
    let bld_ans = h_bld.join().ok();

    tally.check(
        stop_s < 5.0,
        format!("shutdown with a parked capture and a queue of model builds took {stop_s:.2} s (it does not run the queue)"),
    );
    for (name, ans) in [("capture", cap_ans), ("build", bld_ans)] {
        let (took, is_err, txt) = match ans {
            Some((t, Ok((e, s)))) => (Some(t), e, s),
            Some((t, Err(e))) => (Some(t), false, e),
            None => (None, false, "no answer".to_owned()),
        };
        let ok = took.is_some_and(|t| t < 5.0) && is_err && txt.contains("shutting down");
        tally.check(
            ok,
            format!(
                "{name} answered at shutdown: {} s, {txt:?}",
                took.map(|t| format!("{t:.2}")).unwrap_or_else(|| "None".to_owned())
            ),
        );
    }
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(
        val_errors == Some(0),
        format!("validation errors at that shutdown: {val_errors:?}"),
    );
    Ok(())
}

pub fn model_gallery_check(cx: &mut Cx) -> Result<String, String> {
    if cx.port == 7471 {
        return Err("port 7471 belongs to the live engine; pick another".to_owned());
    }
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found: cargo build -p specula", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = root().join("games").join("sepulcra").join("assets");
    let assets_s = assets.to_string_lossy().into_owned();
    let captures_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let log_path = out.join("engine.log");
    let args = [
        "--headless",
        "--assets",
        &assets_s,
        "--captures",
        &captures_s,
        "--worlds",
        &worlds_s,
    ];
    let port = cx.port;
    let mut engine = ProcEngine::start(&exe, port, &log_path, &args, &root())?;
    let mut tally = Tally::new(cx);
    let body_res = {
        let mut mcp = engine.mcp("model-gallery")?;
        let r = run_gallery(&mut mcp, &mut tally, &assets, &out);
        mcp.close();
        r
    };
    let (_, log) = engine.stop()?;
    body_res?;
    let val_errors = ProcEngine::validation_errors(&log);
    tally.check(
        val_errors == Some(0),
        format!("validation errors at shutdown: {val_errors:?}"),
    );
    shutdown_check(&exe, port, &assets, &out, &mut tally)?;
    tally.cx.say(format!("summary: {}", out.join("gallery.json").display()));
    tally.finish("model gallery: all checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_entry(label: &str, w: f64, h: f64, d: f64, lo: [f64; 3]) -> Entry {
        Entry {
            spec: RecipeSpec {
                label: label.to_owned(),
                rel: format!("recipes/{label}.json"),
                tier: None,
            },
            report: empty_obj(),
            size: [w, h, d],
            lo,
            pos: [0.0; 3],
        }
    }

    #[test]
    fn sorts_and_wraps_gallery_rows_with_tall_models_last() {
        let mut entries = vec![
            mk_entry("giant", 2.0, 8.0, 2.0, [-1.0, 0.0, -1.0]),
            mk_entry("wide_a", 35.0, 2.0, 4.0, [0.0, -0.5, 0.0]),
            mk_entry("wide_b", 35.0, 2.0, 6.0, [0.0, 0.0, 0.0]),
            mk_entry("tiny", 1.0, 1.0, 1.0, [-0.5, -0.25, -0.5]),
        ];
        let (width, depth, first_row) = layout_entries(&mut entries);
        assert_eq!(entries[0].spec.label, "tiny");
        assert_eq!(entries[3].spec.label, "giant");
        assert_eq!(first_row, 2);
        // Tiny's negative min-y is lifted to rest on y = 0.
        assert!((entries[0].pos[1] - 0.25).abs() < 1e-9);
        assert!(width > 30.0);
        assert!(depth > 10.0);
    }

    #[test]
    fn overview_camera_backs_out_for_larger_layout() {
        let (eye_small, c_small) = overview_camera(20.0, 10.0);
        let (eye_big, c_big) = overview_camera(80.0, 60.0);
        let dist = |e: [f64; 3], c: [f64; 3]| {
            ((e[0] - c[0]).powi(2) + (e[1] - c[1]).powi(2) + (e[2] - c[2]).powi(2)).sqrt()
        };
        assert!(dist(eye_big, c_big) > dist(eye_small, c_small) * 2.0);
    }

    #[test]
    fn heavy_recipe_has_expected_structure() {
        let r = heavy_recipe();
        assert_eq!(r.get("name").and_then(Json::as_str), Some("heavy"));
        assert_eq!(at(&r, "parts.0.ops").and_then(Json::as_array).map(|a| a.len()), Some(42));
        assert_eq!(at(&r, "parts.1.name").and_then(Json::as_str), Some("p1"));
    }

    #[test]
    fn discovers_sepulcra_recipes_and_expands_tiers() {
        let assets = root().join("games").join("sepulcra").join("assets");
        if !assets.join("recipes").is_dir() {
            return;
        }
        let found = discover_recipes(&assets).unwrap();
        assert!(!found.is_empty());
        assert!(found.iter().any(|r| r.label == "warding_stone 1" && r.tier == Some(1)));
        assert!(found.iter().any(|r| r.label == "warding_stone 3" && r.tier == Some(3)));
        assert!(!found.iter().any(|r| r.rel.contains("tex_")));
    }
}
