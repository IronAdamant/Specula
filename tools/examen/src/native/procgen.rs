//! `procgen_check`: procedural modelling tiers 2-4 live over MCP (ported from
//! `scripts/procgen_check.py`).
//!
//! Checks:
//! - `model_build` reports for the Sepulcra procgen recipes (headstone variants, SDF rock, ruined
//!   wall, textured crypt, graveyard ground and plot): LOD triangle budgets, >= 2 LODs, no
//!   `bevel_failed`, and a textured (`+`) material on the crypt;
//! - `procgen_texture` bakes `tex_crypt_stone.json`, returns an image and fits within 1 MiB;
//! - lineup spawned via `world_batch` and captured at 1600x900 with zero missing models;
//! - `procgen_terrain` attaches the 65-column heightfield collider to `/procgen/ground` with a
//!   sane walkable share;
//! - `procgen_scatter` places graves and rocks, paginated `world_query` readback confirms every
//!   spawned entity and rock-to-grave clearance (>= 0.89 m), and `physics_raycast` lands on the
//!   heightfield at the graves' feet (>= 6/8);
//! - scattered graveyard captures, `perf_frame` GPU summary, `procgen.json`, and 0 validation
//!   errors at shutdown.

use std::path::Path;
use std::time::Duration;

use specula_core::Json;

use super::mcp::{body_json, exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ELEV_DEG: f64 = 32.0;
const AZ_DEG: f64 = 55.0;
const MAX_TEX_GPU_BYTES: u64 = 1 << 20;

struct RecipeSpec {
    label: &'static str,
    rel: &'static str,
    variant: Option<u64>,
    budget: u64,
}

const RECIPES: &[RecipeSpec] = &[
    RecipeSpec { label: "headstone_arched", rel: "recipes/headstone_carved.json", variant: Some(1), budget: 900 },
    RecipeSpec { label: "headstone_cross", rel: "recipes/headstone_carved.json", variant: Some(2), budget: 900 },
    RecipeSpec { label: "headstone_obelisk", rel: "recipes/headstone_carved.json", variant: Some(3), budget: 900 },
    RecipeSpec { label: "grave_rock", rel: "recipes/grave_rock.json", variant: None, budget: 1600 },
    RecipeSpec { label: "ruined_wall", rel: "recipes/ruined_wall.json", variant: None, budget: 4000 },
    RecipeSpec { label: "crypt", rel: "recipes/crypt.json", variant: None, budget: 2500 },
    RecipeSpec { label: "graveyard_ground", rel: "recipes/graveyard_ground.json", variant: None, budget: 12000 },
    RecipeSpec { label: "graveyard_plot", rel: "recipes/graveyard_plot.json", variant: None, budget: 30000 },
];

const LINEUP: &[(&str, f64, f64)] = &[
    ("headstone_arched", -1.6, 6.0),
    ("headstone_cross", 0.0, 6.0),
    ("headstone_obelisk", 1.6, 6.0),
    ("grave_rock", 3.2, 6.0),
    ("ruined_wall", -6.0, 4.0),
    ("crypt", 7.5, 3.0),
];

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn params_for(spec: &RecipeSpec) -> Json {
    match spec.variant {
        Some(v) => Json::obj([("variant", Json::Num(v as f64))]),
        None => empty_obj(),
    }
}

fn find_recipe(label: &str) -> Option<&'static RecipeSpec> {
    RECIPES.iter().find(|r| r.label == label)
}

fn night_env() -> Json {
    let elev = ELEV_DEG.to_radians();
    let az = AZ_DEG.to_radians();
    let sun_dir = [elev.cos() * az.sin(), elev.sin(), elev.cos() * az.cos()];
    Json::obj([
        ("sun_direction", num_arr(&sun_dir)),
        ("sun_color", Json::from("#c9d6ff")),
        ("sun_intensity", Json::Num(1.6)),
        ("ambient_color", Json::from("#2a3448")),
        ("ambient_intensity", Json::Num(2.4)),
        ("exposure", Json::Num(1.2)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#0b1020")),
        (
            "shadow",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("distance", Json::Num(80.0)),
                ("resolution", Json::Num(4096.0)),
                ("softness", Json::Num(1.5)),
            ]),
        ),
        (
            "bloom",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("threshold", Json::Num(1.0)),
                ("intensity", Json::Num(0.5)),
            ]),
        ),
        ("fxaa", Json::Bool(true)),
        (
            "sky",
            Json::obj([("enabled", Json::Bool(true)), ("ground", Json::from("#06080e"))]),
        ),
    ])
}

fn json_vec3(v: &Json) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

// Direct port of `capture_shot()` carrying both summary maps alongside camera pose.
#[allow(clippy::too_many_arguments)]
fn capture_shot(
    mcp: &mut Mcp,
    t: &mut Tally<'_>,
    captures: &mut Json,
    packets: &mut Json,
    tag: &str,
    eye: [f64; 3],
    target: [f64; 3],
    fov_y_deg: f64,
) -> Result<Json, String> {
    let args = Json::obj([
        ("width", Json::Num(1600.0)),
        ("height", Json::Num(900.0)),
        ("time_s", Json::Num(1.0)),
        ("max_subjects", Json::Num(200.0)),
        ("eye", num_arr(&eye)),
        ("target", num_arr(&target)),
        ("fov_y_deg", Json::Num(fov_y_deg)),
    ]);
    let p = mcp.frame(args)?;
    let img_path = text(&p, "image.path").unwrap_or("");
    let pkt_path = text(&p, "image.packet_path").unwrap_or("");
    captures.set(tag, Json::from(img_path));
    packets.set(tag, Json::from(pkt_path));
    let models = p.get("models").cloned().unwrap_or(Json::Null);
    t.cx.say(format!("capture {tag}: {img_path}  models {models}"));
    let missing = at(&p, "models.missing").and_then(Json::as_u64);
    t.check(missing == Some(0), format!("{tag}: every model built ({models})"));
    Ok(p)
}

fn query_positions(mcp: &mut Mcp, prefix: &str, name_tag: &str) -> Result<Vec<[f64; 3]>, String> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut pairs = vec![
            ("path_prefix", Json::from(prefix)),
            ("limit", Json::Num(100.0)),
        ];
        if let Some(c) = cursor.as_deref() {
            pairs.push(("cursor", Json::from(c)));
        }
        let q = mcp.json("world_query", Json::obj(pairs))?;
        if let Some(items) = q.get("items").and_then(Json::as_array) {
            for e in items {
                let matches_tag = text(e, "path").is_some_and(|p| p.contains(name_tag));
                if matches_tag {
                    if let Some(pos) = e.get("position").and_then(json_vec3) {
                        out.push(pos);
                    }
                }
            }
        }
        cursor = text(&q, "next_cursor").filter(|s| !s.is_empty()).map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(out)
}

fn min_rock_grave_gap(rocks: &[[f64; 3]], graves: &[[f64; 3]]) -> f64 {
    let mut gap = f64::INFINITY;
    for r in rocks {
        for g in graves {
            let d = (r[0] - g[0]).hypot(r[2] - g[2]);
            if d < gap {
                gap = d;
            }
        }
    }
    if gap.is_finite() { gap } else { 99.0 }
}

fn lineup_ops() -> Result<Vec<Json>, String> {
    let mut ops = vec![
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("path", Json::from("/procgen")),
        ]),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("quad")),
            ("path", Json::from("/procgen/floor")),
            ("position", num_arr(&[0.0, 0.0, 0.0])),
            ("scale", num_arr(&[60.0, 1.0, 40.0])),
            ("color", Json::from("#3d434d")),
            ("roughness", Json::Num(0.95)),
        ]),
    ];
    for &(label, x, z) in LINEUP {
        let spec = find_recipe(label).ok_or_else(|| format!("missing recipe spec: {label}"))?;
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("model")),
            ("path", Json::from(format!("/procgen/{label}"))),
            ("recipe", Json::from(spec.rel)),
            ("params", params_for(spec)),
            ("position", num_arr(&[x, 0.0, z])),
        ]));
    }
    ops.push(Json::obj([
        ("op", Json::from("spawn")),
        ("shape", Json::from("model")),
        ("path", Json::from("/procgen/graveyard_plot")),
        ("recipe", Json::from("recipes/graveyard_plot.json")),
        ("position", num_arr(&[-2.0, 0.0, -6.0])),
    ]));
    Ok(ops)
}

fn run_body(mcp: &mut Mcp, out: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    mcp.call(
        "agent_hello",
        Json::obj([("name", Json::from("procgen")), ("role", Json::from("builder"))]),
    )?;
    mcp.call("world_env", night_env())?;
    let tools = mcp.tools()?;
    let has_tools = ["procgen_texture", "procgen_terrain", "procgen_scatter"]
        .iter()
        .all(|name| tools.iter().any(|x| x == name));
    t.check(has_tools, "procgen tools are listed");

    let mut reports = empty_obj();
    let mut captures = empty_obj();
    let mut packets = empty_obj();

    // 1. Model reports.
    t.cx.say(format!("{:<20} {:<20} {:<20} {:>9}", "model", "tris per LOD", "size (m)", "build ms"));
    for spec in RECIPES {
        let r = mcp.json(
            "model_build",
            Json::obj([("recipe", Json::from(spec.rel)), ("params", params_for(spec))]),
        )?;
        let lo = at(&r, "bounds.min").and_then(json_vec3).ok_or_else(|| format!("{}: missing bounds.min", spec.label))?;
        let hi = at(&r, "bounds.max").and_then(json_vec3).ok_or_else(|| format!("{}: missing bounds.max", spec.label))?;
        let tris: Vec<u64> = r
            .get("lods")
            .and_then(Json::as_array)
            .map(|arr| arr.iter().filter_map(|l| l.get("triangles").and_then(Json::as_u64)).collect())
            .unwrap_or_default();
        let tris0 = tris.first().copied().unwrap_or(u64::MAX);
        let tris_str = tris.iter().map(u64::to_string).collect::<Vec<_>>().join("/");
        let size_str = format!("{:.2} x {:.2} x {:.2}", hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
        let build_ms = r.get("build_ms").and_then(Json::as_f64).unwrap_or(0.0);
        t.cx.say(format!("{:<20} {:<20} {:<20} {:>9.1}", spec.label, tris_str, size_str, build_ms));
        t.check(tris0 <= spec.budget, format!("{}: {tris0} triangles within {}", spec.label, spec.budget));
        t.check(tris.len() >= 2, format!("{}: {} LODs", spec.label, tris.len()));
        t.check(!r.to_string().contains("bevel_failed"), format!("{}: every boolean's bevel went through", spec.label));
        reports.set(spec.label, r);
    }
    let crypt_mats = at(&reports, "crypt.materials").and_then(Json::as_array);
    let has_textured = crypt_mats.is_some_and(|arr| arr.iter().any(|m| m.as_str().is_some_and(|s| s.contains('+'))));
    t.check(
        has_textured,
        format!("the crypt draws a textured material: {}", at(&reports, "crypt.materials").map_or_else(|| "[]".to_owned(), Json::to_string)),
    );

    // 2. Crypt stone procedural texture.
    let tex_res = mcp.call(
        "procgen_texture",
        Json::obj([
            ("file", Json::from("recipes/tex_crypt_stone.json")),
            ("save", Json::Bool(true)),
            ("name", Json::from("crypt_stone")),
        ]),
    )?;
    let info = body_json(&tex_res)?;
    let has_img = tex_res
        .get("content")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|c| text(c, "type") == Some("image")));
    t.check(has_img, "procgen_texture returns an image");
    let gpu_bytes = info.get("gpu_bytes").and_then(Json::as_u64).unwrap_or(u64::MAX);
    t.check(
        gpu_bytes <= MAX_TEX_GPU_BYTES,
        format!(
            "crypt stone: {} px, {gpu_bytes} GPU bytes, {} ms",
            info.get("size").map_or_else(|| "?".to_owned(), Json::to_string),
            info.get("bake_ms").map_or_else(|| "?".to_owned(), Json::to_string),
        ),
    );
    if let Some(saved) = info.get("saved").cloned() {
        captures.set("texture_strip", saved);
    }

    // 3. Lineup of pieces.
    let ops = lineup_ops()?;
    let expected_ops = ops.len() as u64;
    let res = mcp.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    let applied = res.get("applied").and_then(Json::as_u64).unwrap_or(0);
    t.check(applied == expected_ops, format!("lineup spawned ({applied} ops)"));

    let shots: &[(&str, [f64; 3], [f64; 3], f64)] = &[
        ("headstones", [0.8, 1.5, 10.8], [0.8, 0.55, 6.0], 42.0),
        ("crypt", [3.2, 2.6, 9.5], [7.5, 1.6, 3.0], 45.0),
        ("ruined_wall", [-3.5, 1.6, 8.0], [-6.0, 1.0, 4.0], 45.0),
        ("graveyard_plot", [-2.0, 6.5, 2.5], [-2.0, 0.0, -6.0], 50.0),
        ("lineup", [0.0, 6.0, 16.0], [0.0, 1.0, 2.0], 55.0),
    ];
    for &(tag, eye, target, fov) in shots {
        capture_shot(mcp, t, &mut captures, &mut packets, tag, eye, target, fov)?;
    }

    // 4. Scattered graveyard: ground entity + heightfield collider + scattered graves & rocks.
    let (gx, gz) = (0.0, -40.0);
    mcp.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("path", Json::from("/procgen/ground")),
            ("recipe", Json::from("recipes/graveyard_ground.json")),
            ("position", num_arr(&[gx, 0.0, gz])),
        ]),
    )?;
    let tr = mcp.call(
        "procgen_terrain",
        Json::obj([
            ("recipe", Json::from("recipes/graveyard_ground.json")),
            ("collider", Json::obj([("entity", Json::from("/procgen/ground"))])),
            ("preview", Json::Bool(true)),
        ]),
    )?;
    let tinfo = body_json(&tr)?;
    t.check(
        at(&tinfo, "collider.columns").and_then(Json::as_u64) == Some(65),
        format!("heightfield collider on the ground: {}", tinfo.get("collider").map_or_else(|| "null".to_owned(), Json::to_string)),
    );
    let walkable = tinfo.get("walkable_share").and_then(Json::as_f64).unwrap_or(-1.0);
    t.check(
        walkable > 0.3 && walkable <= 1.0,
        format!(
            "walkable share {walkable} at {} deg",
            tinfo.get("max_slope_deg").map_or_else(|| "?".to_owned(), Json::to_string),
        ),
    );

    mcp.json(
        "world_spawn",
        Json::obj([("shape", Json::from("group")), ("path", Json::from("/procgen/graves"))]),
    )?;
    let sc = mcp.json(
        "procgen_scatter",
        Json::obj([
            ("area", Json::obj([("rect", num_arr(&[21.0, 15.0]))])),
            ("at", num_arr(&[gx, 0.0, gz])),
            ("min_distance", Json::Num(1.3)),
            ("count", Json::Num(90.0)),
            ("seed", Json::Num(7.0)),
            ("slope", num_arr(&[0.0, 16.0])),
            ("avoid", Json::arr([num_arr(&[gx, gz, 1.6]), num_arr(&[gx, gz + 6.0, 1.2])])),
            ("yaw", num_arr(&[-10.0, 10.0])),
            ("tilt", Json::Num(4.0)),
            ("align", Json::Num(0.6)),
            ("sink", Json::Num(0.03)),
            (
                "ground",
                Json::obj([
                    ("recipe", Json::from("recipes/graveyard_ground.json")),
                    ("at", num_arr(&[gx, 0.0, gz])),
                ]),
            ),
            (
                "items",
                Json::arr([
                    Json::obj([
                        (
                            "model",
                            Json::obj([
                                ("recipe", Json::from("recipes/headstone_carved.json")),
                                ("params", Json::obj([("variant", Json::Num(1.0)), ("tilt", num_arr(&[-1.0, 1.0]))])),
                            ]),
                        ),
                        ("weight", Json::Num(3.0)),
                    ]),
                    Json::obj([
                        (
                            "model",
                            Json::obj([
                                ("recipe", Json::from("recipes/headstone_carved.json")),
                                ("params", Json::obj([("variant", Json::Num(2.0)), ("tilt", num_arr(&[-1.0, 1.0]))])),
                            ]),
                        ),
                        ("weight", Json::Num(1.5)),
                    ]),
                    Json::obj([
                        (
                            "model",
                            Json::obj([
                                ("recipe", Json::from("recipes/headstone_carved.json")),
                                ("params", Json::obj([("variant", Json::Num(3.0)), ("tilt", num_arr(&[-1.0, 1.0]))])),
                            ]),
                        ),
                        ("weight", Json::Num(1.0)),
                    ]),
                ]),
            ),
            ("spawn", Json::obj([("parent", Json::from("/procgen/graves")), ("name", Json::from("grave"))])),
        ]),
    )?;
    let graves_spawned = sc.get("spawned").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        graves_spawned >= 30,
        format!(
            "scattered {graves_spawned} graves ({} placed, rejected {})",
            sc.get("placed").map_or_else(|| "?".to_owned(), Json::to_string),
            sc.get("rejected").map_or_else(|| "?".to_owned(), Json::to_string),
        ),
    );
    let graves = query_positions(mcp, "/procgen/graves", "/grave_")?;
    t.check(graves.len() as u64 == graves_spawned, format!("read back {} graves", graves.len()));

    let mut rock_avoid = vec![num_arr(&[gx, gz, 2.0])];
    rock_avoid.extend(graves.iter().map(|g| num_arr(&[g[0], g[2], 0.9])));
    let rocks = mcp.json(
        "procgen_scatter",
        Json::obj([
            ("area", Json::obj([("rect", num_arr(&[22.0, 16.0]))])),
            ("at", num_arr(&[gx, 0.0, gz])),
            ("min_distance", Json::Num(2.5)),
            ("count", Json::Num(14.0)),
            ("seed", Json::Num(8.0)),
            ("align", Json::Num(1.0)),
            ("sink", Json::Num(0.05)),
            ("scale", num_arr(&[0.4, 0.9])),
            (
                "ground",
                Json::obj([
                    ("recipe", Json::from("recipes/graveyard_ground.json")),
                    ("at", num_arr(&[gx, 0.0, gz])),
                ]),
            ),
            ("avoid", Json::Arr(rock_avoid)),
            (
                "items",
                Json::arr([Json::obj([("model", Json::obj([("recipe", Json::from("recipes/grave_rock.json"))]))])]),
            ),
            ("spawn", Json::obj([("parent", Json::from("/procgen/graves")), ("name", Json::from("rock"))])),
        ]),
    )?;
    let rocks_spawned = rocks.get("spawned").and_then(Json::as_u64).unwrap_or(0);
    t.check(rocks_spawned >= 3, format!("scattered {rocks_spawned} rocks"));
    let rock_pos = query_positions(mcp, "/procgen/graves", "/rock_")?;
    let gap = min_rock_grave_gap(&rock_pos, &graves);
    t.check(
        rock_pos.len() as u64 == rocks_spawned && gap >= 0.89,
        format!("rocks keep clear of every grave (nearest {gap:.2} m)"),
    );

    // Wait for a physics tick after the collider arrived.
    std::thread::sleep(Duration::from_millis(500));
    let mut hits = 0u64;
    if let Some(placements) = sc.get("placements").and_then(Json::as_array) {
        for p in placements.iter().take(8) {
            if let Some(pos) = p.get("position").and_then(json_vec3) {
                let hit = mcp.json(
                    "physics_raycast",
                    Json::obj([
                        ("origin", num_arr(&[pos[0] + 0.4, pos[1] + 5.0, pos[2] + 0.4])),
                        ("direction", num_arr(&[0.0, -1.0, 0.0])),
                        ("max_distance", Json::Num(20.0)),
                    ]),
                )?;
                let h = hit.get("hit").filter(|v| !v.is_null()).or_else(|| at(&hit, "hits.0"));
                if let Some(pt_y) = h.and_then(|x| at(x, "point.1")).and_then(Json::as_f64) {
                    if (pt_y - (pos[1] + 0.03)).abs() < 0.35 {
                        hits += 1;
                    }
                }
            }
        }
    }
    t.check(hits >= 6, format!("physics rays land on the heightfield at the graves' feet ({hits}/8)"));

    capture_shot(mcp, t, &mut captures, &mut packets, "scattered_graveyard", [gx + 9.0, 7.0, gz + 13.0], [gx, 0.3, gz], 50.0)?;
    capture_shot(mcp, t, &mut captures, &mut packets, "scattered_graveyard_close", [gx + 3.5, 1.7, gz + 5.5], [gx, 0.4, gz + 1.5], 45.0)?;

    let perf = mcp.json("perf_frame", empty_obj())?;
    let gpu_ms = at(&perf, "offscreen.gpu.total_ms").cloned().unwrap_or(Json::Null);
    let draws = at(&perf, "offscreen.draws").cloned().unwrap_or(Json::Null);
    t.cx.say(format!("perf: last capture (1600x900, the scattered graveyard close-up) GPU {gpu_ms} ms; draws {draws}"));

    let summary = Json::obj([
        ("reports", reports),
        ("texture", info),
        ("captures", captures),
        ("packets", packets),
        ("terrain", tinfo),
        (
            "scatter",
            Json::obj([
                (
                    "graves",
                    Json::obj([
                        ("placed", sc.get("placed").cloned().unwrap_or(Json::Null)),
                        ("sampled", sc.get("sampled").cloned().unwrap_or(Json::Null)),
                        ("rejected", sc.get("rejected").cloned().unwrap_or(Json::Null)),
                        ("spawned", sc.get("spawned").cloned().unwrap_or(Json::Null)),
                    ]),
                ),
                ("rocks", Json::Num(rocks_spawned as f64)),
                ("nearest_rock_to_grave_m", Json::Num((gap * 1000.0).round() / 1000.0)),
            ]),
        ),
        (
            "perf",
            Json::obj([
                ("capture_gpu_ms", gpu_ms),
                ("draws", draws),
                ("models", perf.get("models").cloned().unwrap_or(Json::Null)),
            ]),
        ),
    ]);
    let summary_path = out.join("procgen.json");
    std::fs::write(&summary_path, summary.to_pretty()).map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.cx.say(format!("summary: {}", summary_path.display()));
    Ok(())
}

pub fn procgen_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets_s = root().join("games").join("sepulcra").join("assets").to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        &exe,
        cx.port,
        &out.join("engine.log"),
        &["--headless", "--assets", &assets_s, "--captures", &caps_s, "--worlds", &worlds_s],
        &root(),
    )?;
    let mut t = Tally::new(cx);
    let res = (|| -> Result<(), String> {
        let mut mcp = eng.mcp("procgen-check")?;
        let r = run_body(&mut mcp, &out, &mut t);
        mcp.close();
        r
    })();
    let (_, log) = eng.stop()?;
    let errors = ProcEngine::validation_errors(&log);
    t.check(errors == Some(0), format!("validation errors at shutdown: {errors:?}"));
    res?;
    t.finish("procgen check: all checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_and_lineup_match_script() {
        assert_eq!(RECIPES.len(), 8);
        assert_eq!(find_recipe("headstone_arched").and_then(|r| r.variant), Some(1));
        assert_eq!(find_recipe("headstone_cross").and_then(|r| r.variant), Some(2));
        assert_eq!(find_recipe("headstone_obelisk").and_then(|r| r.variant), Some(3));
        assert_eq!(find_recipe("graveyard_plot").map(|r| r.budget), Some(30_000));
        let ops = lineup_ops().expect("lineup ops");
        assert_eq!(ops.len(), 9);
    }

    #[test]
    fn night_env_sun_direction_is_unit_length() {
        let env = night_env();
        let dir = env.get("sun_direction").and_then(json_vec3).expect("sun_direction");
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-12);
        assert_eq!(at(&env, "shadow.resolution").and_then(Json::as_u64), Some(4096));
        assert_eq!(at(&env, "sky.ground").and_then(Json::as_str), Some("#06080e"));
    }

    #[test]
    fn min_rock_grave_gap_handles_empty_and_pairs() {
        assert_eq!(min_rock_grave_gap(&[], &[[0.0, 0.0, 0.0]]), 99.0);
        let rocks = [[3.0, 0.0, 4.0], [0.0, 0.0, 1.0]];
        let graves = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
        assert!((min_rock_grave_gap(&rocks, &graves) - 1.0).abs() < 1e-12);
    }
}
