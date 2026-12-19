//! `terrain_check`: the terrain renderer and stylised water live (`docs/design/TERRAIN.md`,
//! ported from `scripts/terrain_check.py`).
//!
//! Runs headless by default (matching `python scripts/terrain_check.py`); set
//! `SPECULA_TERRAIN_WINDOW=1` to run the `--window` path (10k cubes draw-list check, windowed
//! `perf_capture`, and far-capture non-eviction/reuse/engine-thread-zone checks; omits the
//! headless-only 8 MB budget step, exactly as the script does).

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::{png, Json};

use super::mcp::{body_json, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const TILES: i32 = 8;
const TILE_M: i32 = 128;

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn dusk_env() -> Json {
    let (elev, az) = (28.0_f64.to_radians(), 55.0_f64.to_radians());
    Json::obj([
        ("sun_direction", num_arr(&[elev.cos() * az.sin(), elev.sin(), elev.cos() * az.cos()])),
        ("sun_color", Json::from("#fff1dc")),
        ("sun_intensity", Json::Num(2.6)),
        ("ambient_color", Json::from("#8fa3bf")),
        ("ambient_intensity", Json::Num(0.9)),
        ("exposure", Json::Num(1.0)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#9fb6d0")),
        ("shadow", Json::obj([("enabled", Json::Bool(true)), ("distance", Json::Num(400.0)), ("resolution", Json::Num(2048.0)), ("softness", Json::Num(1.5))])),
        ("bloom", Json::obj([("enabled", Json::Bool(true)), ("threshold", Json::Num(1.2)), ("intensity", Json::Num(0.35))])),
        ("fog", Json::obj([("enabled", Json::Bool(true)), ("color", Json::from("#a9bccf")), ("density", Json::Num(0.0012)), ("falloff", Json::Num(0.01)), ("height", Json::Num(0.0))])),
        ("fxaa", Json::Bool(true)),
        ("sky", Json::obj([("enabled", Json::Bool(true)), ("zenith", Json::from("#4f73a8")), ("horizon", Json::from("#c3d2e2")), ("ground", Json::from("#55606c"))])),
    ])
}

fn moon_env() -> Json {
    let (elev, az) = (30.0_f64.to_radians(), 60.0_f64.to_radians());
    Json::obj([
        ("sun_direction", num_arr(&[elev.cos() * az.sin(), elev.sin(), elev.cos() * az.cos()])),
        ("sun_color", Json::from("#d0d9f0")),
        ("sun_intensity", Json::Num(0.55)),
        ("ambient_color", Json::from("#2f3850")),
        ("ambient_intensity", Json::Num(1.7)),
        ("exposure", Json::Num(1.0)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#0b1020")),
        ("shadow", Json::obj([("enabled", Json::Bool(true)), ("distance", Json::Num(400.0)), ("resolution", Json::Num(2048.0)), ("softness", Json::Num(1.5))])),
        ("bloom", Json::obj([("enabled", Json::Bool(true)), ("threshold", Json::Num(1.0)), ("intensity", Json::Num(0.6))])),
        ("fog", Json::obj([("enabled", Json::Bool(true)), ("color", Json::from("#2a3448")), ("density", Json::Num(0.0016)), ("falloff", Json::Num(0.01)), ("height", Json::Num(0.0))])),
        ("fxaa", Json::Bool(true)),
        ("sky", Json::obj([("enabled", Json::Bool(true)), ("zenith", Json::from("#070b18")), ("horizon", Json::from("#2a3448")), ("ground", Json::from("#06080e"))])),
    ])
}

fn param_int(min: i32, max: i32) -> Json {
    Json::obj([("default", Json::Num(0.0)), ("min", Json::Num(min as f64)), ("max", Json::Num(max as f64)), ("integer", Json::Bool(true))])
}

fn small_recipe() -> Json {
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("small_t")),
        ("seed", Json::Num(3.0)),
        ("params", Json::obj([("tx", param_int(0, 32)), ("tz", param_int(0, 32))])),
        ("parts", Json::arr([Json::obj([
            ("name", Json::from("ground")),
            ("material", Json::from("slab_stone")),
            ("generate", Json::obj([
                ("op", Json::from("terrain")),
                ("render", Json::from("terrain")),
                ("size", num_arr(&[16.0, 16.0])),
                ("samples", num_arr(&[17.0, 17.0])),
                ("offset", Json::arr([Json::from("tx * 16"), Json::from("tz * 16")])),
                ("layers", Json::arr([Json::obj([("kind", Json::from("fbm")), ("scale", Json::Num(20.0)), ("octaves", Json::Num(3.0)), ("amplitude", Json::Num(2.0))])])),
                ("splat", Json::arr([Json::obj([("name", Json::from("grass")), ("color", Json::from("#5a7a3a"))])])),
            ])),
        ])])),
    ])
}

fn hill_recipe() -> Json {
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("hill")),
        ("seed", Json::Num(4.0)),
        ("parts", Json::arr([Json::obj([
            ("name", Json::from("ground")),
            ("material", Json::from("slab_stone")),
            ("generate", Json::obj([
                ("op", Json::from("terrain")),
                ("render", Json::from("terrain")),
                ("size", num_arr(&[128.0, 128.0])),
                ("samples", num_arr(&[129.0, 129.0])),
                ("layers", Json::arr([Json::obj([("kind", Json::from("fbm")), ("scale", Json::Num(40.0)), ("octaves", Json::Num(4.0)), ("amplitude", Json::Num(8.0))])])),
                ("splat", Json::arr([Json::obj([("name", Json::from("grass")), ("color", Json::from("#5a7a3a"))])])),
            ])),
        ])])),
    ])
}

fn big_recipe() -> Json {
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("big_t")),
        ("seed", Json::Num(3.0)),
        ("params", Json::obj([("tx", param_int(-16, 16)), ("tz", param_int(-16, 16))])),
        ("parts", Json::arr([Json::obj([
            ("name", Json::from("ground")),
            ("material", Json::from("slab_stone")),
            ("generate", Json::obj([
                ("op", Json::from("terrain")),
                ("render", Json::from("terrain")),
                ("size", num_arr(&[256.0, 256.0])),
                ("samples", num_arr(&[257.0, 257.0])),
                ("offset", Json::arr([Json::from("tx * 256"), Json::from("tz * 256")])),
                ("layers", Json::arr([Json::obj([("kind", Json::from("fbm")), ("scale", Json::Num(120.0)), ("octaves", Json::Num(4.0)), ("amplitude", Json::Num(20.0))])])),
                ("splat", Json::arr([
                    Json::obj([("name", Json::from("grass")), ("color", Json::from("#5a7a3a")), ("slope", num_arr(&[0.0, 20.0]))]),
                    Json::obj([("name", Json::from("rock")), ("color", Json::from("#777777")), ("slope", num_arr(&[18.0, 90.0]))]),
                ])),
            ])),
        ])])),
    ])
}

fn tile_recipe() -> Json {
    let m = TILE_M as f64;
    let s = (TILE_M + 1) as f64;
    Json::obj([
        ("recipe", Json::Num(1.0)),
        ("name", Json::from("terrain_tile")),
        ("description", Json::from("One 128 m tile of a 1 km terrain (terrain_check.py): one recipe, offset per tile, eroded with the edges locked.")),
        ("params", Json::obj([("tx", param_int(-16, 16)), ("tz", param_int(-16, 16))])),
        ("textures", Json::obj([("rock", Json::from("tex_terrain_rock"))])),
        ("seed", Json::Num(11.0)),
        ("parts", Json::arr([Json::obj([
            ("name", Json::from("ground")),
            ("material", Json::from("slab_stone")),
            ("generate", Json::obj([
                ("op", Json::from("terrain")),
                ("render", Json::from("terrain")),
                ("size", num_arr(&[m, m])),
                ("samples", num_arr(&[s, s])),
                ("offset", Json::arr([Json::from(format!("tx * {TILE_M}")), Json::from(format!("tz * {TILE_M}"))])),
                ("edge_lock", Json::Num(6.0)),
                ("layers", Json::arr([
                    Json::obj([("kind", Json::from("fbm")), ("scale", Json::Num(260.0)), ("octaves", Json::Num(5.0)), ("amplitude", Json::Num(30.0))]),
                    Json::obj([("kind", Json::from("ridged")), ("scale", Json::Num(90.0)), ("octaves", Json::Num(4.0)), ("amplitude", Json::Num(10.0))]),
                ])),
                ("erosion", Json::obj([("droplets", Json::Num(6000.0)), ("strength", Json::Num(0.5)), ("steps", Json::Num(40.0))])),
                ("skirt", Json::Num(0.5)),
                ("grain", Json::Num(0.5)),
                ("splat", Json::arr([
                    Json::obj([("name", Json::from("grass")), ("color", Json::from("#5a7a3a")), ("slope", num_arr(&[0.0, 16.0])), ("soft", Json::Num(5.0)), ("noise", Json::Num(0.4)), ("noise_scale", Json::Num(14.0)), ("uv_scale", Json::Num(7.0)), ("roughness", Json::Num(0.95))]),
                    Json::obj([("name", Json::from("earth")), ("color", Json::from("roots")), ("slope", num_arr(&[13.0, 30.0])), ("soft", Json::Num(5.0)), ("uv_scale", Json::Num(5.0))]),
                    Json::obj([("name", Json::from("rock")), ("color", Json::from("#ffffff")), ("slope", num_arr(&[26.0, 90.0])), ("soft", Json::Num(5.0)), ("texture", Json::from("rock")), ("uv_scale", Json::Num(6.0)), ("triplanar", Json::Num(32.0)), ("roughness", Json::Num(0.85))]),
                    Json::obj([("name", Json::from("snow")), ("color", Json::from("#dde5ee")), ("height", num_arr(&[30.0, 200.0])), ("soft", Json::Num(5.0)), ("roughness", Json::Num(0.6)), ("specular", Json::Num(0.15))]),
                ])),
            ])),
        ])])),
    ])
}

fn rock_graph() -> Json {
    Json::obj([
        ("texgraph", Json::Num(1.0)),
        ("name", Json::from("terrain_rock")),
        ("description", Json::from("Layered grey rock for terrain slopes (terrain_check.py), tiling, 256 px.")),
        ("size", Json::Num(256.0)),
        ("seed", Json::Num(5.0)),
        ("nodes", Json::obj([
            ("strata", Json::obj([("op", Json::from("noise")), ("kind", Json::from("ridged")), ("scale", Json::Num(3.0)), ("octaves", Json::Num(5.0))])),
            ("grain", Json::obj([("op", Json::from("noise")), ("kind", Json::from("fbm")), ("scale", Json::Num(12.0)), ("octaves", Json::Num(4.0))])),
            ("cracks", Json::obj([("op", Json::from("noise")), ("kind", Json::from("worley_edge")), ("scale", Json::Num(6.0))])),
            ("height", Json::obj([("op", Json::from("blend")), ("a", Json::from("strata")), ("b", Json::from("grain")), ("mode", Json::from("multiply")), ("amount", Json::Num(0.45))])),
            ("cut", Json::obj([("op", Json::from("blend")), ("a", Json::from("height")), ("b", Json::from("cracks")), ("mode", Json::from("min")), ("amount", Json::Num(0.5))])),
            ("albedo", Json::obj([("op", Json::from("gradient_map")), ("in", Json::from("cut")), ("stops", Json::arr([
                Json::arr([Json::Num(0.0), Json::from("fissure")]),
                Json::arr([Json::Num(0.35), Json::from("strata_dark")]),
                Json::arr([Json::Num(0.7), Json::from("carved_shadow")]),
                Json::arr([Json::Num(1.0), Json::from("carved_stone")]),
            ]))])),
        ])),
        ("outputs", Json::obj([("base_color", Json::from("albedo")), ("height", Json::from("cut")), ("normal_strength", Json::Num(2.5)), ("roughness", Json::Num(0.85)), ("metallic", Json::Num(0.0))])),
    ])
}

fn sha16(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let digest = specula_sys::digest::sha256(&bytes).map_err(|e| format!("sha256 {}: {e}", path.display()))?;
    Ok(specula_sys::digest::hex(&digest)[..16].to_owned())
}

fn hit_y(h: &Json) -> Option<f64> {
    let x = h.get("hit").filter(|v| !v.is_null()).or_else(|| at(h, "hits.0"))?;
    at(x, "point.1").and_then(Json::as_f64)
}

fn find_zone<'a>(cap: &'a Json, path: &str) -> &'a Json {
    cap.get("top_zones_by_self_ms")
        .and_then(Json::as_array)
        .and_then(|a| a.iter().find(|z| text(z, "path") == Some(path)))
        .unwrap_or(&Json::Null)
}

fn pick_terrain_fields(t: &Json, keys: &[&str]) -> Json {
    Json::Obj(keys.iter().map(|&k| (k.to_owned(), t.get(k).cloned().unwrap_or(Json::Null))).collect())
}

fn diff_pixels_in_box(bare_path: &Path, post_path: &Path, box_xywh: [i32; 4]) -> Result<u64, String> {
    let bare = std::fs::read(bare_path).map_err(|e| format!("{}: {e}", bare_path.display()))?;
    let post = std::fs::read(post_path).map_err(|e| format!("{}: {e}", post_path.display()))?;
    let a = png::decode(&bare).map_err(|e| format!("{}: {e:?}", bare_path.display()))?;
    let b = png::decode(&post).map_err(|e| format!("{}: {e:?}", post_path.display()))?;
    let (w, h) = (a.width.min(b.width) as i32, a.height.min(b.height) as i32);
    let x0 = (box_xywh[0] - 2).max(0);
    let y0 = (box_xywh[1] - 2).max(0);
    let x1 = (box_xywh[0] + box_xywh[2] + 3).min(w);
    let y1 = (box_xywh[1] + box_xywh[3] + 3).min(h);
    let mut changed = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let ai = ((y as u32 * a.width + x as u32) * 4) as usize;
            let bi = ((y as u32 * b.width + x as u32) * 4) as usize;
            let delta = (a.rgba[ai] as i32 - b.rgba[bi] as i32).abs()
                + (a.rgba[ai + 1] as i32 - b.rgba[bi + 1] as i32).abs()
                + (a.rgba[ai + 2] as i32 - b.rgba[bi + 2] as i32).abs();
            if delta > 30 {
                changed += 1;
            }
        }
    }
    Ok(changed)
}

fn prepare_assets(out: &Path) -> Result<std::path::PathBuf, String> {
    let assets = out.join("assets");
    remove_tree(&assets)?;
    let recipes = assets.join("recipes");
    std::fs::create_dir_all(&recipes).map_err(|e| format!("{}: {e}", recipes.display()))?;
    let style_src = root().join("games").join("sepulcra").join("assets").join("style.json");
    std::fs::copy(&style_src, assets.join("style.json")).map_err(|e| format!("copy style.json: {e}"))?;
    for (name, doc) in [
        ("terrain_tile.json", tile_recipe()),
        ("tex_terrain_rock.json", rock_graph()),
        ("small_t.json", small_recipe()),
        ("hill.json", hill_recipe()),
        ("big_t.json", big_recipe()),
    ] {
        let p = recipes.join(name);
        std::fs::write(&p, doc.to_pretty()).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(assets)
}

fn recipe_edits(mcp: &mut Mcp) -> Result<(Option<u64>, usize), String> {
    let v = mcp.json("project_read", Json::obj([("path", Json::from("assets/recipes/terrain_tile.json")), ("json_path", Json::from("parts"))]))?;
    let ver = v.get("version").and_then(Json::as_u64);
    let len = at(&v, "value.0.generate.edits").and_then(Json::as_array).map_or(0, <[Json]>::len);
    Ok((ver, len))
}

struct CaptureCtx {
    captures: Json,
    packets: Json,
    perf: Json,
}

impl CaptureCtx {
    fn new() -> Self {
        Self { captures: empty_obj(), packets: empty_obj(), perf: empty_obj() }
    }

    fn capture(&mut self, mcp: &mut Mcp, cx: &mut Cx, tag: &str, eye: [f64; 3], target: [f64; 3], fov_y_deg: f64) -> Result<Json, String> {
        let p = mcp.frame(Json::obj([
            ("width", Json::Num(1600.0)),
            ("height", Json::Num(900.0)),
            ("time_s", Json::Num(2.0)),
            ("max_subjects", Json::Num(200.0)),
            ("eye", num_arr(&eye)),
            ("target", num_arr(&target)),
            ("fov_y_deg", Json::Num(fov_y_deg)),
        ]))?;
        let img_path = text(&p, "image.path").unwrap_or("");
        let pkt_path = text(&p, "image.packet_path").unwrap_or("");
        self.captures.set(tag, Json::from(img_path));
        self.packets.set(tag, Json::from(pkt_path));
        let pf = mcp.json("perf_frame", empty_obj())?;
        let g_total = at(&pf, "offscreen.gpu.total_ms").cloned().unwrap_or(Json::Null);
        let passes = at(&pf, "offscreen.gpu.passes").cloned().unwrap_or_else(empty_obj);
        let draws = at(&pf, "offscreen.draws").cloned().unwrap_or_else(empty_obj);
        let terr = pf.get("terrain").cloned().unwrap_or(Json::Null);
        cx.say(format!(
            "capture {tag}: {img_path}  gpu {g_total} ms {passes}  patches {} tris {} water {}",
            draws.get("terrain_patches").map_or_else(|| "null".to_owned(), Json::to_string),
            draws.get("terrain_triangles").map_or_else(|| "null".to_owned(), Json::to_string),
            draws.get("water_draws").map_or_else(|| "null".to_owned(), Json::to_string),
        ));
        self.perf.set(tag, Json::obj([("gpu_ms", g_total), ("passes", passes), ("draws", draws), ("terrain", terr)]));
        Ok(p)
    }
}

fn check_window_10k_cubes(mcp: &mut Mcp, t: &mut Tally<'_>) -> Result<Json, String> {
    let (n, side) = (10_000i32, 101i32);
    for k0 in (0..n).step_by(1000) {
        let ops: Vec<Json> = (k0..k0 + 1000).map(|k| Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("path", Json::from(format!("/cubes_{k}"))), ("position", num_arr(&[(k % side) as f64 * 1.5 - 75.0, 0.0, (k / side) as f64 * 1.5 - 75.0])), ("scale", num_arr(&[0.5, 0.5, 0.5]))])).collect();
        mcp.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    }
    mcp.call("window_view", Json::obj([("eye", num_arr(&[0.0, 120.0, 90.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?;
    std::thread::sleep(Duration::from_secs(3));
    let cap = mcp.json("perf_capture", Json::obj([("frames", Json::Num(300.0)), ("trace", Json::Bool(false)), ("label", Json::from("terrain_cubes"))]))?;
    let dl = find_zone(&cap, "frame/draw_list").clone();
    let zs = mcp.json("perf_zones", Json::obj([("thread", Json::from("main")), ("min_ms", Json::Num(0.0)), ("limit", Json::Num(500.0))]))?;
    let tw: Vec<Json> = zs.get("zones").and_then(Json::as_array).map(|a| a.iter().filter(|z| matches!(text(z, "path").and_then(|p| p.rsplit('/').next()), Some("terrain" | "terrain_draws"))).cloned().collect()).unwrap_or_default();
    let tw_mean: f64 = tw.iter().filter_map(|z| z.get("mean_ms").and_then(Json::as_f64)).sum();
    let tw_no_alloc = tw.iter().all(|z| z.get("allocs_per_frame").and_then(Json::as_u64).unwrap_or(0) == 0);
    let tz = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
    t.cx.say(format!("10k cubes: draw_list {dl}; terrain zones {}", Json::Arr(tw.clone())));
    t.check(tw.len() == 2 && tw_mean <= 0.02 && tw_no_alloc, format!("10k cubes: terrain and water cost the frame {tw_mean:.4} ms (<= 0.02: no entity visited), no allocations"));
    let dl_mean = dl.get("mean_ms").and_then(Json::as_f64).unwrap_or(99.0);
    let dl_p95 = dl.get("p95_ms").and_then(Json::as_f64).unwrap_or(99.0);
    t.check(dl_mean <= 1.0 && dl_p95 <= 1.5, format!("10k cubes: the window's draw list within budget (mean {dl_mean} ms <= 1.0, p95 {dl_p95} ms <= 1.5)"));
    t.check(tz.get("indexed").and_then(Json::as_u64) == Some(0), format!("no terrain indexed among 10k cubes: {:?}", tz.get("indexed")));
    for k0 in (0..n).step_by(1000) {
        let ops: Vec<Json> = (k0..k0 + 1000).map(|k| Json::obj([("op", Json::from("delete")), ("path", Json::from(format!("/cubes_{k}")))])).collect();
        mcp.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    }
    Ok(Json::obj([("draw_list", dl), ("terrain_zones", Json::Arr(tw)), ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)), ("terrain", tz)]))
}

fn check_window_perf(mcp: &mut Mcp, t: &mut Tally<'_>, lake_y: f64, lo: f64, hi: f64) -> Result<Json, String> {
    let mut win_sum = empty_obj();
    for (tag, eye, target, fov) in [
        ("close", [-20.0, lake_y + 14.0, 70.0], [25.0, lake_y + 2.0, 0.0], 50.0),
        ("overview", [-700.0, 380.0, -700.0], [0.0, 0.0, 0.0], 55.0),
        ("seam", [64.0, hi + 12.0, 30.0], [64.0, lo + 4.0, -20.0], 55.0),
    ] {
        mcp.call("window_view", Json::obj([("eye", num_arr(&eye)), ("target", num_arr(&target)), ("fov_y_deg", Json::Num(fov))]))?;
        std::thread::sleep(Duration::from_secs(2));
        let cap = mcp.json("perf_capture", Json::obj([("frames", Json::Num(240.0)), ("trace", Json::Bool(false)), ("label", Json::from(format!("terrain_{tag}")))]))?;
        let fr = cap.get("frame_ms").cloned().unwrap_or_else(empty_obj);
        let g = cap.get("gpu_ms").cloned().unwrap_or_else(empty_obj);
        let g_p95 = g.get("p95").and_then(Json::as_f64).unwrap_or(99.0);
        t.cx.say(format!("window {tag}: frame p95 {:?} ms, GPU p95 {g_p95} ms, passes {:?}", fr.get("p95"), cap.get("gpu_passes_ms")));
        t.check(g_p95 < 16.6, format!("window {tag}: GPU p95 {g_p95} ms under a 60 Hz frame"));
        win_sum.set(tag, Json::obj([("frame_ms", fr), ("gpu_ms", g), ("gpu_passes_ms", cap.get("gpu_passes_ms").cloned().unwrap_or(Json::Null)), ("budget_errors", cap.get("budget_errors").cloned().unwrap_or(Json::Null))]));
    }
    mcp.call("window_view", Json::obj([("eye", num_arr(&[-20.0, lake_y + 14.0, 70.0])), ("target", num_arr(&[25.0, lake_y + 2.0, 0.0])), ("fov_y_deg", Json::Num(50.0))]))?;
    std::thread::sleep(Duration::from_secs(3));
    let before = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
    let (far_eye, far_target) = ([-480.0, hi + 20.0, 480.0], [-440.0, lo, 440.0]);
    let (mut walls, mut made) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        let t0 = Instant::now();
        mcp.frame(Json::obj([("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("eye", num_arr(&far_eye)), ("target", num_arr(&far_target)), ("time_s", Json::Num(2.0)), ("max_subjects", Json::Num(4.0))]))?;
        walls.push((t0.elapsed().as_secs_f64() * 10_000.0).round() / 10.0);
        made.push(at(&mcp.json("perf_frame", empty_obj())?, "terrain.capture_uploads").and_then(Json::as_u64));
        std::thread::sleep(Duration::from_millis(1500));
    }
    let t0 = Instant::now();
    mcp.frame(Json::obj([("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("eye", num_arr(&[-20.0, lake_y + 14.0, 70.0])), ("target", num_arr(&[25.0, lake_y + 2.0, 0.0])), ("time_s", Json::Num(2.0)), ("max_subjects", Json::Num(4.0))]))?;
    let near_wall = (t0.elapsed().as_secs_f64() * 10_000.0).round() / 10.0;
    t.cx.say(format!("far captures {walls:?} ms (sets uploaded by captures so far: {made:?}), a near one {near_wall} ms"));
    t.check(made[0].is_some() && made[1] == made[0] && made[2] == made[0], format!("repeated far captures don't make their sets again: captures' uploads so far {made:?} (wall {walls:?} ms, near {near_wall} ms)"));
    let zs = mcp.json("perf_zones", Json::obj([("thread", Json::from("main")), ("min_ms", Json::Num(0.0)), ("limit", Json::Num(500.0))]))?;
    let req: Vec<Json> = zs.get("zones").and_then(Json::as_array).map(|a| a.iter().filter(|z| {
        let p = text(z, "path").unwrap_or("");
        let tail = p.rsplit('/').next().unwrap_or(p);
        (p.starts_with("requests") || p.starts_with("parked")) && (tail == "terrain" || tail == "terrain_wait")
    }).cloned().collect()).unwrap_or_default();
    let worst = req.iter().filter_map(|z| z.get("max_call_ms").and_then(Json::as_f64)).fold(0.0_f64, f64::max);
    t.check(!req.is_empty() && worst <= 10.0, format!("captures' terrain work on the engine thread stays small (max {worst} ms)"));
    let after = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
    let cap = mcp.json("perf_capture", Json::obj([("frames", Json::Num(120.0)), ("trace", Json::Bool(false)), ("label", Json::from("terrain_after_far_capture"))]))?;
    let zs2 = mcp.json("perf_zones", Json::obj([("thread", Json::from("main")), ("min_ms", Json::Num(0.0)), ("limit", Json::Num(500.0))]))?;
    let tz = zs2.get("zones").and_then(Json::as_array).and_then(|a| a.iter().find(|z| text(z, "path") == Some("frame/draw_list"))).cloned().unwrap_or_else(empty_obj);
    let (bg, ag) = (before.get("gpu_bytes").and_then(Json::as_u64).unwrap_or(0), after.get("gpu_bytes").and_then(Json::as_u64).unwrap_or(0));
    t.check(ag >= bg, format!("a far capture evicts nothing ({bg} -> {ag} bytes)"));
    let max_dl = tz.get("max_call_ms").and_then(Json::as_f64).unwrap_or(99.0);
    t.check(max_dl < 8.0, format!("no re-upload hitch in the window after it (draw list max {max_dl} ms)"));
    win_sum.set("far_captures_ms", Json::obj([("far", num_arr(&walls)), ("near", Json::Num(near_wall)), ("capture_uploads", Json::arr(made.iter().map(|m| m.map_or(Json::Null, |v| Json::Num(v as f64)))))]));
    win_sum.set("capture_terrain_zones", Json::Arr(req));
    win_sum.set("after_far_capture", Json::obj([("before", before), ("after", after), ("frame_ms", cap.get("frame_ms").cloned().unwrap_or(Json::Null)), ("draw_list", tz)]));
    Ok(win_sum)
}

fn check_shared_many_budget(mcp: &mut Mcp, t: &mut Tally<'_>, cap: &mut CaptureCtx, summary: &mut Json, window: bool) -> Result<(), String> {
    mcp.call("world_delete", Json::obj([("path", Json::from("/terrain"))]))?;
    mcp.call("world_delete", Json::obj([("path", Json::from("/lake"))]))?;
    mcp.json("world_spawn", Json::obj([("shape", Json::from("model")), ("path", Json::from("/pair_a")), ("recipe", Json::from("recipes/hill.json"))]))?;
    mcp.json("world_spawn", Json::obj([("shape", Json::from("model")), ("path", Json::from("/pair_b")), ("recipe", Json::from("recipes/hill.json")), ("position", num_arr(&[1000.0, 0.0, 0.0]))]))?;
    if window {
        mcp.call("window_view", Json::obj([("eye", num_arr(&[0.0, 70.0, 110.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?;
    }
    let mut samples = Vec::new();
    for k in 0..60 {
        if window { std::thread::sleep(Duration::from_millis(500)); } else { mcp.frame(Json::obj([("width", Json::Num(480.0)), ("height", Json::Num(270.0)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(4.0)), ("eye", num_arr(&[0.0, 70.0, 110.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?; }
        let tr = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
        samples.push(pick_terrain_fields(&tr, &["terrains", "records", "waiting", "uploads"]));
        let tail_ok = samples.len() >= 4 && samples[samples.len() - 4..].iter().all(|s| s.get("uploads").and_then(Json::as_u64) == Some(0));
        if k >= 8 && tr.get("waiting").and_then(Json::as_u64) == Some(0) && tr.get("terrains").and_then(Json::as_u64).unwrap_or(0) >= 1 && tail_ok { break; }
    }
    let ia = mcp.json("terrain_info", Json::obj([("path", Json::from("/pair_a"))]))?;
    let alive = mcp.json("engine_info", empty_obj()).is_ok();
    let tail4 = &samples[samples.len().saturating_sub(4)..];
    t.check(text(&ia, "drawn_by") == Some("terrain") && alive, format!("one build near and 1 km away: the near one drawn as terrain, the engine alive ({:?}, last {:?})", text(&ia, "drawn_by"), samples.last()));
    t.check(tail4.iter().all(|s| s.get("uploads").and_then(Json::as_u64) == Some(0)), format!("and nothing re-uploads once settled: {}", Json::Arr(tail4.to_vec())));
    summary.set("shared_pair", Json::obj([("samples", Json::Arr(samples[samples.len().saturating_sub(6)..].to_vec())), ("a", ia.get("drawn_by").cloned().unwrap_or(Json::Null))]));
    mcp.call("world_delete", Json::obj([("path", Json::from("/pair_a"))]))?;
    mcp.call("world_delete", Json::obj([("path", Json::from("/pair_b"))]))?;

    let mut gops = vec![Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("path", Json::from("/grid"))])];
    for i in 0..3 { for j in 0..3 { gops.push(Json::obj([("op", Json::from("spawn")), ("shape", Json::from("model")), ("path", Json::from(format!("/grid/h{i}_{j}"))), ("recipe", Json::from("recipes/hill.json")), ("position", num_arr(&[i as f64 * 128.0, 0.0, j as f64 * 128.0]))])); } }
    mcp.json("world_batch", Json::obj([("ops", Json::Arr(gops))]))?;
    if window {
        mcp.call("window_view", Json::obj([("eye", num_arr(&[128.0, 90.0, 330.0])), ("target", num_arr(&[128.0, 0.0, 128.0]))]))?;
    }
    let mut gsamples = Vec::new();
    for k in 0..60 {
        if window { std::thread::sleep(Duration::from_millis(500)); } else { mcp.frame(Json::obj([("width", Json::Num(480.0)), ("height", Json::Num(270.0)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(4.0)), ("eye", num_arr(&[128.0, 90.0, 330.0])), ("target", num_arr(&[128.0, 0.0, 128.0]))]))?; }
        let tr = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
        gsamples.push(pick_terrain_fields(&tr, &["terrains", "records", "waiting", "uploads", "upload_bytes"]));
        let tail_ok = gsamples.len() >= 8 && gsamples[gsamples.len() - 8..].iter().all(|s| s.get("uploads").and_then(Json::as_u64) == Some(0));
        if k >= 8 && tr.get("terrains").and_then(Json::as_u64) == Some(9) && tr.get("waiting").and_then(Json::as_u64) == Some(0) && tail_ok { break; }
    }
    let tail8 = &gsamples[gsamples.len().saturating_sub(8)..];
    t.check(gsamples.last().and_then(|s| s.get("terrains")).and_then(Json::as_u64) == Some(9) && tail8.iter().all(|s| s.get("uploads").and_then(Json::as_u64) == Some(0)), format!("3 x 3 tiles of one build: drawn, and uploads stop ({})", Json::Arr(tail8.to_vec())));
    summary.set("shared_grid", Json::Arr(tail8.to_vec()));
    mcp.call("world_delete", Json::obj([("path", Json::from("/grid"))]))?;

    let mut mops = vec![Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("path", Json::from("/g"))])];
    for i in 0..20 { for j in 0..15 { mops.push(Json::obj([("op", Json::from("spawn")), ("shape", Json::from("model")), ("path", Json::from(format!("/g/t{i}_{j}"))), ("recipe", Json::from("recipes/small_t.json")), ("params", Json::obj([("tx", Json::Num(i as f64)), ("tz", Json::Num(j as f64))])), ("position", num_arr(&[i as f64 * 16.0 - 160.0, 0.0, j as f64 * 16.0 - 120.0]))])); } }
    mcp.json("world_batch", Json::obj([("ops", Json::Arr(mops))]))?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let (mut many, mut last_t) = (Json::Null, empty_obj());
    while Instant::now() < deadline {
        many = mcp.frame(Json::obj([("width", Json::Num(800.0)), ("height", Json::Num(600.0)), ("eye", num_arr(&[0.0, 300.0, 260.0])), ("target", num_arr(&[0.0, 0.0, 0.0])), ("fov_y_deg", Json::Num(60.0)), ("max_subjects", Json::Num(400.0)), ("time_s", Json::Num(1.0))]))?;
        last_t = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
        if last_t.get("terrains").and_then(Json::as_u64).unwrap_or(0) + last_t.get("waiting").and_then(Json::as_u64).unwrap_or(0) == 300 && last_t.get("records").and_then(Json::as_u64) == Some(256) { break; }
        std::thread::sleep(Duration::from_secs(1));
    }
    let subs: Vec<&Json> = many.get("subjects").and_then(Json::as_array).map(|a| a.iter().filter(|s| text(s, "path").is_some_and(|p| p.starts_with("/g/"))).collect()).unwrap_or_default();
    let zero: Vec<String> = subs.iter().filter(|s| s.get("visible_px").and_then(Json::as_u64).unwrap_or(0) == 0).filter_map(|s| text(s, "path").map(str::to_owned)).collect();
    let many_img = text(&many, "image.path").unwrap_or("").to_owned();
    cap.captures.set("many", Json::from(many_img.as_str()));
    summary.set("many", Json::obj([("terrain", last_t.clone()), ("subjects", Json::Num(subs.len() as f64)), ("zero_px", Json::arr(zero.iter().take(5).map(|s| Json::from(s.as_str())))), ("image", Json::from(many_img))]));
    t.check(last_t.get("records").and_then(Json::as_u64) == Some(256) && last_t.get("terrains").and_then(Json::as_u64) == Some(256) && last_t.get("waiting").and_then(Json::as_u64) == Some(44), format!("300 tiles: 256 records drawn as terrain, 44 by their stand-ins ({:?} drawn, {:?} records, {:?} waiting)", last_t.get("terrains"), last_t.get("records"), last_t.get("waiting")));
    t.check(subs.len() == 300 && zero.is_empty(), format!("every one is visible ({} in the packet, {} with no pixels: {:?})", subs.len(), zero.len(), &zero[..zero.len().min(3)]));
    mcp.call("world_delete", Json::obj([("path", Json::from("/g"))]))?;

    if !window {
        mcp.call("stream_settings", Json::obj([("memory_mb", Json::Num(8.0))]))?;
        let mut bops = vec![Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("path", Json::from("/b"))])];
        for i in -2..=2 { for j in -2..=2 { bops.push(Json::obj([("op", Json::from("spawn")), ("shape", Json::from("model")), ("path", Json::from(format!("/b/t{}_{}", i + 2, j + 2))), ("recipe", Json::from("recipes/big_t.json")), ("params", Json::obj([("tx", Json::Num(i as f64)), ("tz", Json::Num(j as f64))])), ("position", num_arr(&[i as f64 * 256.0, 0.0, j as f64 * 256.0]))])); } }
        mcp.json("world_batch", Json::obj([("ops", Json::Arr(bops))]))?;
        let corners = [("A", [-560.0, 80.0, -560.0], [-450.0, 0.0, -450.0]), ("B", [560.0, 80.0, 560.0], [450.0, 0.0, 450.0]), ("A2", [-560.0, 80.0, -560.0], [-450.0, 0.0, -450.0])];
        let mut budget = empty_obj();
        for (tag, eye, target) in corners {
            let mut tr = empty_obj();
            for k in 0..60 {
                mcp.frame(Json::obj([("width", Json::Num(480.0)), ("height", Json::Num(270.0)), ("eye", num_arr(&eye)), ("target", num_arr(&target)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(8.0))]))?;
                tr = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
                if k > 3 && tr.get("waiting").and_then(Json::as_u64) == Some(0) { break; }
                std::thread::sleep(Duration::from_millis(500));
            }
            budget.set(tag, pick_terrain_fields(&tr, &["terrains", "waiting", "gpu_bytes", "blocked_bytes", "evicted_for_memory"]));
        }
        let mut tr_end = empty_obj();
        for _ in 0..3 {
            mcp.frame(Json::obj([("width", Json::Num(480.0)), ("height", Json::Num(270.0)), ("eye", num_arr(&corners[2].1)), ("target", num_arr(&corners[2].2)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(8.0))]))?;
            tr_end = mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or_else(empty_obj);
        }
        budget.set("A2_settled", pick_terrain_fields(&tr_end, &["terrains", "waiting", "uploads", "evicted_for_memory"]));
        t.cx.say(format!("budget: {budget}"));
        t.check(at(&budget, "A2_settled.evicted_for_memory") == at(&budget, "A2.evicted_for_memory") && at(&budget, "A2_settled.uploads").and_then(Json::as_u64) == Some(0), format!("a settled view under the budget frees and makes nothing more: {:?}", budget.get("A2")));
        let all_drawn = ["A", "B", "A2", "A2_settled"].iter().all(|k| at(&budget, &format!("{k}.waiting")).and_then(Json::as_u64) == Some(0));
        let evicted = at(&budget, "A2.evicted_for_memory").and_then(Json::as_u64).unwrap_or(0);
        t.check(all_drawn && evicted > 0, format!("an 8 MB budget: every view drawn (full sets or coarse copies), old sets freed to make room: {budget}"));
        summary.set("budget", budget);
        mcp.call("stream_settings", Json::obj([("memory_mb", Json::Num(512.0))]))?;
        mcp.call("world_delete", Json::obj([("path", Json::from("/b"))]))?;
    }
    Ok(())
}

fn run_terrain(cx: &mut Cx, window: bool) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula --release)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = prepare_assets(&out)?;
    let (assets_s, caps_s, worlds_s) = (assets.to_string_lossy().into_owned(), out.join("captures").to_string_lossy().into_owned(), out.join("worlds").to_string_lossy().into_owned());
    let mut args = vec!["--assets", &assets_s, "--captures", &caps_s, "--worlds", &worlds_s, "--lead", "terrain"];
    if window { args.extend(["--size", "1600x900"]); } else { args.push("--headless"); }
    let mut eng = ProcEngine::start(&exe, cx.port, &out.join("engine.log"), &args, &root())?;
    let mut t = Tally::new(cx);
    let mut summary = empty_obj();
    let res = (|| -> Result<(), String> {
        let mut mcp = eng.mcp("terrain-check")?;
        mcp.call("agent_hello", Json::obj([("name", Json::from("terrain")), ("role", Json::from("lead"))]))?;
        mcp.call("world_env", dusk_env())?;
        let tools = mcp.tools()?;
        t.check(tools.iter().any(|x| x == "terrain_info") && tools.iter().any(|x| x == "terrain_edit"), "terrain tools are listed");
        if window {
            summary.set("cubes_10k", check_window_10k_cubes(&mut mcp, &mut t)?);
        }

        let mut ops = vec![Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("path", Json::from("/terrain"))])];
        let half = TILES / 2;
        for i in -half..half {
            for j in -half..half {
                ops.push(Json::obj([("op", Json::from("spawn")), ("shape", Json::from("model")), ("path", Json::from(format!("/terrain/t_{i}_{j}").replace('-', "m"))), ("recipe", Json::from("recipes/terrain_tile.json")), ("params", Json::obj([("tx", Json::Num(i as f64)), ("tz", Json::Num(j as f64))])), ("position", num_arr(&[(i * TILE_M) as f64, 0.0, (j * TILE_M) as f64]))]));
            }
        }
        let expected_ops = ops.len() as u64;
        let t0 = Instant::now();
        let spawned = mcp.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        t.check(spawned.get("applied").and_then(Json::as_u64) == Some(expected_ops), format!("{} tiles spawned ({:?} ops)", TILES * TILES, spawned.get("applied")));
        let centre = "/terrain/t_0_0";
        let tr = mcp.call("procgen_terrain", Json::obj([("recipe", Json::from("recipes/terrain_tile.json")), ("params", Json::obj([("tx", Json::Num(0.0)), ("tz", Json::Num(0.0))])), ("collider", Json::obj([("entity", Json::from(centre))]))]))?;
        let tinfo = body_json(&tr)?;
        let lo = at(&tinfo, "height_range_m.0").and_then(Json::as_f64).ok_or_else(|| "missing height_range_m.0".to_owned())?;
        let hi = at(&tinfo, "height_range_m.1").and_then(Json::as_f64).ok_or_else(|| "missing height_range_m.1".to_owned())?;
        t.check(at(&tinfo, "collider.columns").and_then(Json::as_u64) == Some((TILE_M + 1) as u64), format!("centre tile's collider: {:?} (heights {lo:.1}..{hi:.1} m)", tinfo.get("collider")));
        let lake_y = lo + 0.3 * (hi - lo);
        let lake_size = (TILES * TILE_M) as f64;
        mcp.json("world_spawn", Json::obj([("shape", Json::from("group")), ("path", Json::from("/lake")), ("position", num_arr(&[-64.0, lake_y, -64.0])), ("water", Json::obj([("preset", Json::from("lake")), ("size", num_arr(&[lake_size, lake_size]))]))]))?;

        let mut cap = CaptureCtx::new();
        let deadline = Instant::now() + Duration::from_secs(240);
        let (mut drawn, mut ghost) = (None, Vec::new());
        while Instant::now() < deadline {
            let p = cap.capture(&mut mcp, t.cx, "warmup", [-700.0, 380.0, -700.0], [0.0, 0.0, 0.0], 55.0)?;
            let wt = at(&cap.perf, "warmup.terrain").cloned().unwrap_or_else(empty_obj);
            let lake_px: u64 = p.get("subjects").and_then(Json::as_array).map(|a| a.iter().filter(|s| text(s, "path") == Some("/lake")).filter_map(|s| s.get("visible_px").and_then(Json::as_u64)).sum()).unwrap_or(0);
            if lake_px > 0 && wt.get("water").and_then(Json::as_u64).unwrap_or(0) == 0 { ghost.push(lake_px); }
            drawn = wt.get("terrains").and_then(Json::as_u64);
            if drawn == Some((TILES * TILES) as u64) && wt.get("waiting").and_then(Json::as_u64) == Some(0) { break; }
            std::thread::sleep(Duration::from_secs(1));
        }
        let build_s = (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0;
        summary.set("build_s", Json::Num(build_s));
        t.check(drawn == Some((TILES * TILES) as u64), format!("all {} tiles drawn as terrain after {build_s} s (last: {drawn:?})", TILES * TILES));
        t.check(ghost.is_empty(), format!("no packet counted lake pixels in a frame without water drawn ({:?})", &ghost[..ghost.len().min(4)]));

        let over = cap.capture(&mut mcp, t.cx, "overview", [-700.0, 380.0, -700.0], [0.0, 0.0, 0.0], 55.0)?;
        let subs = over.get("subjects").and_then(Json::as_array).unwrap_or(&[]);
        let terr: Vec<&Json> = subs.iter().filter(|s| text(s, "kind").or_else(|| text(s, "shape")) == Some("terrain")).collect();
        let wat: Vec<&Json> = subs.iter().filter(|s| text(s, "kind").or_else(|| text(s, "shape")) == Some("water")).collect();
        t.check(terr.len() >= 20, format!("sight lists the tiles as kind terrain ({} in the packet)", terr.len()));
        t.check(terr.iter().any(|s| s.get("visible_px").and_then(Json::as_u64).unwrap_or(0) > 0), "tiles have visible pixels in the ID buffer");
        t.check(wat.len() == 1 && wat[0].get("visible_px").and_then(Json::as_u64).unwrap_or(0) > 0, format!("the lake is kind water and visible ({} entries)", wat.len()));

        let close = cap.capture(&mut mcp, t.cx, "close", [-20.0, lake_y + 14.0, 70.0], [25.0, lake_y + 2.0, 0.0], 50.0)?;
        cap.capture(&mut mcp, t.cx, "slopes", [150.0, hi + 25.0, 150.0], [40.0, lo + 8.0, 40.0], 50.0)?;
        cap.capture(&mut mcp, t.cx, "seam", [64.0, hi + 12.0, 30.0], [64.0, lo + 4.0, -20.0], 55.0)?;
        let again = cap.capture(&mut mcp, t.cx, "close_again", [-20.0, lake_y + 14.0, 70.0], [25.0, lake_y + 2.0, 0.0], 50.0)?;
        let (p1, p2) = (text(&close, "image.path").unwrap_or(""), text(&again, "image.path").unwrap_or(""));
        t.check(sha16(Path::new(p1))? == sha16(Path::new(p2))?, "the same view at the same time: the same bytes");

        for preset in ["murk", "frozen", "lava", "swamp", "lake"] {
            mcp.json("world_set", Json::obj([("path", Json::from("/lake")), ("water", Json::obj([("preset", Json::from(preset)), ("size", num_arr(&[lake_size, lake_size]))]))]))?;
            cap.capture(&mut mcp, t.cx, &format!("water_{preset}"), [-20.0, lake_y + 14.0, 70.0], [25.0, lake_y + 2.0, 0.0], 50.0)?;
        }
        mcp.call("world_env", moon_env())?;
        mcp.json("world_set", Json::obj([("path", Json::from("/lake")), ("water", Json::obj([("preset", Json::from("murk")), ("size", num_arr(&[lake_size, lake_size]))]))]))?;
        cap.capture(&mut mcp, t.cx, "moon_overview", [-700.0, 380.0, -700.0], [0.0, 0.0, 0.0], 55.0)?;
        cap.capture(&mut mcp, t.cx, "moon_close", [-20.0, lake_y + 14.0, 70.0], [25.0, lake_y + 2.0, 0.0], 50.0)?;
        cap.capture(&mut mcp, t.cx, "moon_slopes", [150.0, hi + 25.0, 150.0], [40.0, lo + 8.0, 40.0], 50.0)?;
        cap.capture(&mut mcp, t.cx, "moon_near_ground", [30.0, hi + 3.0, 30.0], [60.0, lo, 60.0], 55.0)?;
        mcp.call("world_env", dusk_env())?;
        mcp.json("world_set", Json::obj([("path", Json::from("/lake")), ("water", Json::obj([("preset", Json::from("lake")), ("size", num_arr(&[lake_size, lake_size]))]))]))?;
        cap.capture(&mut mcp, t.cx, "waves_near", [-260.0, lake_y + 3.0, -260.0], [-210.0, lake_y, -235.0], 55.0)?;
        cap.capture(&mut mcp, t.cx, "waves_mid", [-200.0, lake_y + 30.0, -200.0], [-60.0, lake_y, -60.0], 55.0)?;
        cap.capture(&mut mcp, t.cx, "waves_far", [-500.0, lake_y + 60.0, -500.0], [0.0, lake_y, 0.0], 55.0)?;
        cap.capture(&mut mcp, t.cx, "near_ground", [30.0, hi + 3.0, 30.0], [60.0, lo, 60.0], 55.0)?;

        // Thin post in water 125 m away stays visible (both packet and pixels).
        let bare = mcp.frame(Json::obj([("width", Json::Num(1600.0)), ("height", Json::Num(900.0)), ("time_s", Json::Num(2.0)), ("max_subjects", Json::Num(8.0)), ("eye", num_arr(&[-200.0, lake_y + 30.0, -200.0])), ("target", num_arr(&[-60.0, lake_y, -60.0])), ("fov_y_deg", Json::Num(55.0))]))?;
        mcp.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("path", Json::from("/post")), ("position", num_arr(&[-182.4, lake_y + 0.85, -80.6])), ("scale", num_arr(&[0.2, 2.3, 0.2])), ("color", Json::from("#c8482c"))]))?;
        let post = mcp.frame(Json::obj([("width", Json::Num(1600.0)), ("height", Json::Num(900.0)), ("time_s", Json::Num(2.0)), ("max_subjects", Json::Num(200.0)), ("eye", num_arr(&[-200.0, lake_y + 30.0, -200.0])), ("target", num_arr(&[-60.0, lake_y, -60.0])), ("fov_y_deg", Json::Num(55.0))]))?;
        mcp.call("world_delete", Json::obj([("path", Json::from("/post"))]))?;
        let ps = post.get("subjects").and_then(Json::as_array).and_then(|a| a.iter().find(|s| text(s, "path") == Some("/post"))).cloned().unwrap_or_else(empty_obj);
        let box_xywh = ps.get("screen_box_exact").and_then(Json::as_array).map(|a| [a.first().and_then(Json::as_f64).unwrap_or(0.0) as i32, a.get(1).and_then(Json::as_f64).unwrap_or(0.0) as i32, a.get(2).and_then(Json::as_f64).unwrap_or(1600.0) as i32, a.get(3).and_then(Json::as_f64).unwrap_or(900.0) as i32]).unwrap_or([0, 0, 1600, 900]);
        let changed = diff_pixels_in_box(Path::new(text(&bare, "image.path").unwrap_or("")), Path::new(text(&post, "image.path").unwrap_or("")), box_xywh)?;
        let post_px = ps.get("visible_px").and_then(Json::as_u64).unwrap_or(0);
        t.check(post_px >= 8 && changed >= 8, format!("a thin post in the water 125 m away stays visible: {post_px} px in the packet, {changed} px changed in the image"));
        let post_img = text(&post, "image.path").unwrap_or("").to_owned();
        cap.captures.set("post", Json::from(post_img.as_str()));
        summary.set("post", Json::obj([("subject", pick_terrain_fields(&ps, &["visible_px", "occluded", "screen_box_exact"])), ("changed_px", Json::Num(changed as f64)), ("image", Json::from(post_img))]));

        let info = mcp.json("terrain_info", Json::obj([("path", Json::from(centre))]))?;
        summary.set("terrain_info", info.clone());
        t.check(text(&info, "drawn_by") == Some("terrain"), format!("the centre tile is drawn by the terrain renderer ({:?}, {:?})", text(&info, "drawn_by"), text(&info, "why")));
        t.check(at(&info, "collider.matches").and_then(Json::as_bool) == Some(true) && at(&info, "collider.same_grid").and_then(Json::as_bool) == Some(true), format!("its collider is the drawn surface: {:?}", info.get("collider")));
        t.check(info.get("layers").and_then(Json::as_array).is_some_and(|l| l.len() == 4 && l[2].get("texture").is_some_and(|x| !x.is_null())), "four layers, the rock one textured");

        // 4. Sculpt refusals, edit, rebuild, undo.
        let v0 = recipe_edits(&mut mcp)?;
        let stroke = Json::arr([Json::obj([("op", Json::from("raise")), ("at", num_arr(&[0.0, 0.0])), ("radius", Json::Num(8.0)), ("amount", Json::Num(3.0))])]);
        let bad0 = mcp.call_json("terrain_edit", Json::obj([("recipe", Json::from("recipes/terrain_tile.json")), ("strokes", stroke.clone()), ("collider", Json::from("/no_such_entity"))]))?;
        let bad1 = mcp.call_json("terrain_edit", Json::obj([("recipe", Json::from("recipes/terrain_tile.json")), ("strokes", stroke.clone()), ("collider", Json::from("/no_such_entity"))]))?;
        let bad_ok = [&bad0, &bad1].iter().all(|(e, j)| *e && j.get("error").is_some() && j.get("message").is_some() && j.get("recipe_committed").and_then(Json::as_bool) == Some(false));
        let v_after_bad = recipe_edits(&mut mcp)?;
        t.check(bad_ok && v_after_bad == v0, format!("terrain_edit with a missing collider entity: a structured error, nothing committed ({}; recipe {v0:?} -> {v_after_bad:?})", bad0.1));
        let mut other = eng.mcp("terrain-other")?;
        other.call("agent_hello", Json::obj([("name", Json::from("other")), ("role", Json::from("builder"))]))?;
        other.json("claim_take", Json::obj([("path", Json::from("/project/assets/recipes/terrain_tile.json"))]))?;
        let (ce, cj) = mcp.call_json("terrain_edit", Json::obj([("recipe", Json::from("recipes/terrain_tile.json")), ("strokes", stroke), ("collider", Json::from(centre))]))?;
        let v_after_claim = recipe_edits(&mut mcp)?;
        t.check(ce && matches!(text(&cj, "error"), Some("claimed" | "claims_overlap")) && v_after_claim == v0, format!("terrain_edit on a claimed recipe is refused, nothing changed: {:?}", text(&cj, "error")));
        other.json("claim_release", Json::obj([("all", Json::Bool(true))]))?;
        other.close();

        let before_h = mcp.json("physics_raycast", Json::obj([("origin", num_arr(&[10.0, 400.0, 10.0])), ("direction", num_arr(&[0.0, -1.0, 0.0])), ("max_distance", Json::Num(800.0))]))?;
        let ed = mcp.json("terrain_edit", Json::obj([("recipe", Json::from("recipes/terrain_tile.json")), ("collider", Json::from(centre)), ("strokes", Json::arr([Json::obj([("op", Json::from("raise")), ("at", num_arr(&[10.0, 10.0])), ("radius", Json::Num(20.0)), ("amount", Json::Num(12.0))]), Json::obj([("op", Json::from("paint")), ("at", num_arr(&[10.0, 10.0])), ("radius", Json::Num(10.0)), ("layer", Json::Num(3.0)), ("amount", Json::Num(1.0))])]))]))?;
        summary.set("terrain_edit", ed.clone());
        t.check(ed.get("added").and_then(Json::as_u64) == Some(2) && ed.get("collider").is_some_and(|x| !x.is_null()), format!("terrain_edit: {ed}"));
        let edit_t0 = Instant::now();
        let edit_deadline = edit_t0 + Duration::from_secs(240);
        let mut info_e = empty_obj();
        while Instant::now() < edit_deadline {
            cap.capture(&mut mcp, t.cx, "after_edit", [-30.0, lake_y + 40.0, 80.0], [10.0, lake_y + 10.0, 10.0], 50.0)?;
            let wt = at(&cap.perf, "after_edit.terrain").cloned().unwrap_or_else(empty_obj);
            info_e = mcp.json("terrain_info", Json::obj([("path", Json::from(centre))]))?;
            if wt.get("terrains").and_then(Json::as_u64) == Some((TILES * TILES) as u64) && wt.get("waiting").and_then(Json::as_u64) == Some(0) && at(&info_e, "collider.matches").and_then(Json::as_bool) == Some(true) { break; }
            std::thread::sleep(Duration::from_secs(1));
        }
        summary.set("edit_rebuild_s", Json::Num((edit_t0.elapsed().as_secs_f64() * 10.0).round() / 10.0));
        cap.capture(&mut mcp, t.cx, "after_edit", [-30.0, lake_y + 40.0, 80.0], [10.0, lake_y + 10.0, 10.0], 50.0)?;
        t.check(at(&info_e, "collider.matches").and_then(Json::as_bool) == Some(true), format!("after the edit the collider is still the drawn surface: {:?}", info_e.get("collider")));
        std::thread::sleep(Duration::from_millis(300));
        let after_h = mcp.json("physics_raycast", Json::obj([("origin", num_arr(&[10.0, 400.0, 10.0])), ("direction", num_arr(&[0.0, -1.0, 0.0])), ("max_distance", Json::Num(800.0))]))?;
        let (b, c) = (hit_y(&before_h), hit_y(&after_h));
        t.check(matches!((b, c), (Some(bv), Some(cv)) if cv - bv > 10.0), format!("a physics ray lands on the mound: {b:?} -> {c:?} m"));
        let hist = mcp.json("world_history", Json::obj([("agent", Json::from("terrain")), ("limit", Json::Num(1.0))]))?;
        let entry_id = at(&hist, "entries.0.id");
        t.check(entry_id.is_some() && entry_id == ed.get("journal"), format!("the edit is one journal entry ({:?}; newest {entry_id:?})", ed.get("journal")));

        mcp.json("world_undo", empty_obj())?;
        let undo_deadline = Instant::now() + Duration::from_secs(240);
        let mut info_u = empty_obj();
        while Instant::now() < undo_deadline {
            cap.capture(&mut mcp, t.cx, "after_undo", [-30.0, lake_y + 40.0, 80.0], [10.0, lake_y + 10.0, 10.0], 50.0)?;
            let wt = at(&cap.perf, "after_undo.terrain").cloned().unwrap_or_else(empty_obj);
            info_u = mcp.json("terrain_info", Json::obj([("path", Json::from(centre))]))?;
            let hr_ok = at(&info_u, "height_range.1").and_then(Json::as_f64).is_some_and(|h1| h1 < hi + 1.0);
            if wt.get("waiting").and_then(Json::as_u64) == Some(0) && at(&info_u, "collider.matches").and_then(Json::as_bool) == Some(true) && hr_ok { break; }
            std::thread::sleep(Duration::from_secs(1));
        }
        cap.capture(&mut mcp, t.cx, "after_undo", [-30.0, lake_y + 40.0, 80.0], [10.0, lake_y + 10.0, 10.0], 50.0)?;
        std::thread::sleep(Duration::from_millis(300));
        let undone_h = hit_y(&mcp.json("physics_raycast", Json::obj([("origin", num_arr(&[10.0, 400.0, 10.0])), ("direction", num_arr(&[0.0, -1.0, 0.0])), ("max_distance", Json::Num(800.0))]))?);
        let edits_u = recipe_edits(&mut mcp)?.1;
        t.check(at(&info_u, "collider.matches").and_then(Json::as_bool) == Some(true) && edits_u == v0.1, format!("after one world_undo: the recipe's strokes ({edits_u}) and the collider (matches: {:?}) are both back", at(&info_u, "collider.matches")));
        t.check(matches!((b, undone_h), (Some(bv), Some(uv)) if (uv - bv).abs() < 0.05), format!("the ray lands on the old height again: {b:?} -> {c:?} -> {undone_h:?} m"));
        summary.set("mound", Json::obj([("before", b.map_or(Json::Null, Json::Num)), ("after", c.map_or(Json::Null, Json::Num)), ("undone", undone_h.map_or(Json::Null, Json::Num))]));
        summary.set("perf_frame_terrain", mcp.json("perf_frame", empty_obj())?.get("terrain").cloned().unwrap_or(Json::Null));

        if window {
            summary.set("window", check_window_perf(&mut mcp, &mut t, lake_y, lo, hi)?);
        }
        check_shared_many_budget(&mut mcp, &mut t, &mut cap, &mut summary, window)?;
        summary.set("captures", cap.captures);
        summary.set("packets", cap.packets);
        summary.set("perf", cap.perf);
        let summary_path = out.join("terrain.json");
        std::fs::write(&summary_path, summary.to_pretty()).map_err(|e| format!("{}: {e}", summary_path.display()))?;
        t.cx.say(format!("summary: {}", summary_path.display()));
        mcp.close();
        Ok(())
    })();
    let (_, log) = eng.stop()?;
    let errors = ProcEngine::validation_errors(&log);
    t.check(errors == Some(0), format!("validation errors at shutdown: {errors:?}"));
    res?;
    t.finish("terrain check: all checks passed".to_owned())
}

pub fn terrain_check(cx: &mut Cx) -> Result<String, String> {
    let window = std::env::var("SPECULA_TERRAIN_WINDOW").is_ok_and(|v| v == "1");
    run_terrain(cx, window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_and_envs_have_expected_shape() {
        let tile = tile_recipe();
        assert_eq!(at(&tile, "parts.0.generate.size.0").and_then(Json::as_u64), Some(128));
        assert_eq!(at(&tile, "parts.0.generate.samples.0").and_then(Json::as_u64), Some(129));
        assert_eq!(at(&tile, "parts.0.generate.splat").and_then(Json::as_array).map(<[Json]>::len), Some(4));
        assert_eq!(text(&rock_graph(), "outputs.base_color"), Some("albedo"));
        assert_eq!(at(&small_recipe(), "parts.0.generate.samples.0").and_then(Json::as_u64), Some(17));
        assert_eq!(at(&hill_recipe(), "parts.0.generate.samples.0").and_then(Json::as_u64), Some(129));
        assert_eq!(at(&big_recipe(), "parts.0.generate.samples.0").and_then(Json::as_u64), Some(257));
        assert_eq!(text(&dusk_env(), "background"), Some("#9fb6d0"));
        assert_eq!(text(&moon_env(), "background"), Some("#0b1020"));
    }

    #[test]
    fn hit_y_and_find_zone_helpers_work() {
        let single = Json::obj([("hit", Json::obj([("point", num_arr(&[1.0, 2.5, 3.0]))]))]);
        assert_eq!(hit_y(&single), Some(2.5));
        let multi = Json::obj([("hits", Json::arr([Json::obj([("point", num_arr(&[0.0, -4.25, 0.0]))])]))]);
        assert_eq!(hit_y(&multi), Some(-4.25));
        assert_eq!(hit_y(&empty_obj()), None);
        let cap = Json::obj([("top_zones_by_self_ms", Json::arr([Json::obj([("path", Json::from("frame/draw_list")), ("mean_ms", Json::Num(0.5))])]))]);
        assert_eq!(find_zone(&cap, "frame/draw_list").get("mean_ms").and_then(Json::as_f64), Some(0.5));
        assert!(find_zone(&cap, "missing").is_null());
    }
}
