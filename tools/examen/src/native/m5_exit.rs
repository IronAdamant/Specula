//! `m5_exit_check`: M5 exit proof — assets are made once, saved, and reused across engines
//! (ported from `scripts/m5_exit.py`).
//!
//! Creates a new project (`specula new hortus`) outside the repository, has five agents populate
//! 3D (style, prop, rigged creature + clips), 2D (uploaded tileset & hero sheets, tilemap,
//! sprites) and sound assets, saves the world, verifies journal attribution, stops cleanly, opens
//! a second engine on the same project and verifies identical world hash, prop build hash and
//! 3D/2D captures, copies and edits a recipe via terminal (`specula call`), tests `world_undo`,
//! builds a second place (`/annex`) reusing all assets, verifies disk-watcher ingestion of a
//! person's edit, exports and re-imports a `.glb`, and checks zero validation errors, stalls or
//! panics on every adapter (`integrated`, `discrete`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use specula_core::base64;
use specula_core::deflate::Level;
use specula_core::png::{self, Image};
use specula_core::Json;

use super::mcp::{exe_path, remove_tree, url_for, Mcp, ProcEngine, Tally};
use super::two_d::rows_2d;
use super::{at, text, Cx};
use crate::run::{root, said};

const SEPULCRA_REL: &str = "games/sepulcra/assets";
const NAME: &str = "hortus";
const CLI_TIMEOUT: Duration = Duration::from_secs(240);

const GRASS: [u8; 3] = [86, 150, 66];
const DIRT: [u8; 3] = [150, 112, 72];
const WATER: [u8; 3] = [52, 110, 190];
const STONE: [u8; 3] = [128, 132, 140];
const SAND: [u8; 3] = [214, 196, 140];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec2(v: [f64; 2]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1])])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1]), Json::Num(v[2])])
}

fn candle_light() -> Json {
    Json::obj([
        ("intensity", Json::Num(5.0)),
        ("range", Json::Num(6.0)),
        ("color", Json::from("#ffc98a")),
        ("offset", vec3([0.55, 1.85, 0.0])),
    ])
}

fn yard_view() -> Json {
    Json::obj([
        ("width", Json::Num(960.0)),
        ("height", Json::Num(600.0)),
        ("eye", vec3([4.2, 2.6, 5.4])),
        ("target", vec3([0.6, 1.0, 0.0])),
        ("fov_y_deg", Json::Num(45.0)),
        ("time_s", Json::Num(0.4)),
    ])
}

fn board_view() -> Json {
    Json::obj([
        ("width", Json::Num(1024.0)),
        ("height", Json::Num(576.0)),
        (
            "view_2d",
            Json::obj([
                ("center", vec2([400.0, 0.0])),
                ("height_m", Json::Num(18.0)),
            ]),
        ),
        ("time_s", Json::Num(0.0)),
    ])
}

fn annex_view() -> Json {
    Json::obj([
        ("width", Json::Num(960.0)),
        ("height", Json::Num(600.0)),
        ("eye", vec3([104.5, 2.8, 5.6])),
        ("target", vec3([100.6, 1.1, 0.0])),
        ("fov_y_deg", Json::Num(45.0)),
        ("time_s", Json::Num(0.4)),
    ])
}

fn walker_view() -> Json {
    Json::obj([
        ("width", Json::Num(480.0)),
        ("height", Json::Num(480.0)),
        ("eye", vec3([-3.5, 1.0, 4.8])),
        ("target", vec3([-1.2, 0.9, 2.0])),
        ("fov_y_deg", Json::Num(35.0)),
        ("time_s", Json::Num(0.4)),
    ])
}

/// Wrapper around `specula` CLI commands using a dedicated `--settings` directory.
struct Cli {
    exe: String,
    settings: String,
    cwd: PathBuf,
}

impl Cli {
    fn new(exe: &Path, settings: &Path, cwd: &Path) -> Self {
        Self {
            exe: exe.to_string_lossy().into_owned(),
            settings: settings.to_string_lossy().into_owned(),
            cwd: cwd.to_path_buf(),
        }
    }

    fn run(&self, words: &[&str]) -> (Option<i32>, Json) {
        let cut = words.iter().position(|w| *w == "--").unwrap_or(words.len());
        let mut argv: Vec<&str> = Vec::with_capacity(words.len() + 3);
        argv.push(&self.exe);
        argv.extend_from_slice(&words[..cut]);
        argv.extend_from_slice(&["--settings", &self.settings]);
        argv.extend_from_slice(&words[cut..]);
        let Some((code, bytes)) = said(&argv, &self.cwd, CLI_TIMEOUT) else {
            return (
                None,
                Json::obj([
                    ("error", Json::from("no_answer")),
                    ("text", Json::from(format!("no answer in {} s", CLI_TIMEOUT.as_secs()))),
                ]),
            );
        };
        let raw = String::from_utf8_lossy(&bytes);
        let trimmed = raw.trim();
        let json = Json::parse(trimmed)
            .unwrap_or_else(|_| Json::obj([("text", Json::from(trimmed))]));
        (Some(code), json)
    }
}

fn read_png(path: &Path) -> Result<Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    png::decode(&bytes).map_err(|e| format!("decode {}: {e}", path.display()))
}

fn picture_difference(a: &Path, b: &Path) -> Result<Option<f64>, String> {
    let ia = read_png(a)?;
    let ib = read_png(b)?;
    if (ia.width, ia.height) != (ib.width, ib.height) {
        return Ok(None);
    }
    let sum: u64 = ia
        .rgba
        .iter()
        .zip(ib.rgba.iter())
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum();
    Ok(Some(sum as f64 / ia.rgba.len().max(1) as f64))
}

fn lit_share(path: &Path) -> Result<f64, String> {
    let img = read_png(path)?;
    let n = img.rgba.len() / 4;
    let lit = img
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2]) > 60)
        .count();
    Ok(lit as f64 / n.max(1) as f64)
}

fn noise(x: i32, y: i32, s: i32) -> u8 {
    let mut v = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add((s as u32).wrapping_mul(2_147_483_647));
    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
    ((v ^ (v >> 16)) & 0xFF) as u8
}

fn shade(rgb: [u8; 3], k: f64) -> [u8; 4] {
    [
        (f64::from(rgb[0]) * k).clamp(0.0, 255.0) as u8,
        (f64::from(rgb[1]) * k).clamp(0.0, 255.0) as u8,
        (f64::from(rgb[2]) * k).clamp(0.0, 255.0) as u8,
        255,
    ]
}

fn set_px(buf: &mut [u8], w: usize, x: usize, y: usize, c: [u8; 4]) {
    let i = (y * w + x) * 4;
    buf[i..i + 4].copy_from_slice(&c);
}

fn write_tileset(path: &Path) -> Result<(), String> {
    let (w, h) = (128usize, 32usize);
    let mut px = vec![0u8; w * h * 4];
    let mut tile = |n: usize, f: &dyn Fn(usize, usize) -> Option<[u8; 4]>| {
        let ox = ((n - 1) % 8) * 16;
        let oy = ((n - 1) / 8) * 16;
        for y in 0..16 {
            for x in 0..16 {
                if let Some(c) = f(x, y) {
                    set_px(&mut px, w, ox + x, oy + y, c);
                }
            }
        }
    };
    tile(1, &|x, y| {
        Some(shade(GRASS, 0.85 + f64::from(noise(x as i32, y as i32, 1)) / 900.0))
    });
    tile(2, &|x, y| {
        Some(shade(DIRT, 0.85 + f64::from(noise(x as i32, y as i32, 2)) / 900.0))
    });
    for (k, n) in [(0usize, 3usize), (1, 4)] {
        tile(n, &|x, y| {
            let factor = if (x + 2 * y + 6 * k) % 12 < 2 {
                1.25
            } else {
                0.95 + f64::from(noise(x as i32, y as i32, 3)) / 2000.0
            };
            Some(shade(WATER, factor))
        });
    }
    tile(5, &|x, y| {
        let factor = if y % 8 == 7 || (x + (y / 8) * 8).is_multiple_of(16) {
            0.6
        } else {
            0.95 + f64::from(noise(x as i32, y as i32, 5)) / 1500.0
        };
        Some(shade(STONE, factor))
    });
    tile(6, &|x, y| {
        let h = noise((x / 3) as i32, (y / 3) as i32, 6);
        if h < 40 && x % 3 == 1 && y % 3 == 1 {
            Some(if h < 20 {
                [240, 220, 80, 255]
            } else {
                [230, 90, 120, 255]
            })
        } else {
            None
        }
    });
    tile(7, &|x, y| {
        let dx = x as f64 - 7.5;
        let dy = y as f64 - 9.0;
        if dx * dx + dy * dy < 42.0 {
            Some(shade(
                [48, 112, 52],
                0.8 + f64::from(noise(x as i32, y as i32, 7)) / 800.0,
            ))
        } else {
            None
        }
    });
    tile(8, &|x, y| {
        let dx = x as f64 - 7.5;
        let dy = y as f64 - 7.5;
        if dx * dx + dy * dy < 60.0 {
            Some(shade(
                [34, 92, 46],
                0.75 + f64::from(noise(x as i32, y as i32, 8)) / 700.0,
            ))
        } else {
            None
        }
    });
    tile(9, &|x, y| {
        Some(shade(SAND, 0.92 + f64::from(noise(x as i32, y as i32, 9)) / 1500.0))
    });
    let encoded = png::encode_rgba8(w as u32, h as u32, &px, Level::Best);
    std::fs::write(path, encoded).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_hero(path: &Path) -> Result<(), String> {
    let (w, h) = (64usize, 16usize);
    let mut px = vec![0u8; w * h * 4];
    let swings = [-1i32, 0, 1, 0];
    for (f, &swing) in swings.iter().enumerate() {
        let ox = f * 16;
        for y in 0..16i32 {
            for x in 0..16i32 {
                let lx = 4 + i32::from(swing < 0);
                let rx = 11 - i32::from(swing > 0);
                let col = if (3..=5).contains(&y) && (6..=9).contains(&x) {
                    Some([236, 200, 160, 255])
                } else if (1..=2).contains(&y) && (5..=10).contains(&x) {
                    Some([120, 60, 30, 255])
                } else if (6..=11).contains(&y) && (5..=10).contains(&x) {
                    Some([60, 90, 170, 255])
                } else if (7..=10).contains(&y) && (x == lx || x == rx) {
                    Some([236, 200, 160, 255])
                } else if (12..=15).contains(&y) && (x == 6 + swing || x == 9 - swing) {
                    Some([60, 40, 30, 255])
                } else {
                    None
                };
                if let Some(rgba) = col {
                    set_px(&mut px, w, ox + x as usize, y as usize, rgba);
                }
            }
        }
    }
    let encoded = png::encode_rgba8(w as u32, h as u32, &px, Level::Best);
    std::fs::write(path, encoded).map_err(|e| format!("{}: {e}", path.display()))
}

fn source_text(rel: &str) -> Result<String, String> {
    let p = root().join(SEPULCRA_REL).join(rel);
    std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))
}

fn journal_entries(m: &mut Mcp, limit: u64) -> Result<Vec<(String, String, Vec<String>)>, String> {
    let r = m.json("world_history", Json::obj([("limit", Json::Num(limit as f64))]))?;
    Ok(r.get("entries")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .map(|e| {
                    let by = e.get("by").and_then(Json::as_str).unwrap_or("").to_owned();
                    let kind = e.get("kind").and_then(Json::as_str).unwrap_or("").to_owned();
                    let paths = e
                        .get("paths")
                        .and_then(Json::as_array)
                        .map(|ps| {
                            ps.iter()
                                .filter_map(Json::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    (by, kind, paths)
                })
                .collect()
        })
        .unwrap_or_default())
}

fn shot(m: &mut Mcp, out: &Path, name: &str, view: Json) -> Result<(PathBuf, Json), String> {
    let p = m.frame(view)?;
    let kept = out.join(format!("{name}.png"));
    if let Some(src_png) = text(&p, "image.path") {
        std::fs::copy(src_png, &kept).map_err(|e| format!("copy {src_png}: {e}"))?;
    }
    if let Some(src_pkt) = text(&p, "image.packet_path") {
        std::fs::copy(src_pkt, out.join(format!("{name}.json")))
            .map_err(|e| format!("copy {src_pkt}: {e}"))?;
    }
    Ok((kept, p))
}

fn parse_glb_header(bytes: &[u8]) -> Option<(&[u8], u32, u32)> {
    if bytes.len() < 12 {
        return None;
    }
    let magic = &bytes[0..4];
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let length = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    Some((magic, version, length))
}

#[allow(clippy::too_many_arguments)]
fn first_session(
    exe: &Path,
    port: u64,
    adapter: &str,
    project: &Path,
    settings: &Path,
    out: &Path,
    cli: &Cli,
    tally: &mut Tally<'_>,
) -> Result<(Json, Json), String> {
    let art = out.join("art");
    std::fs::create_dir_all(&art).map_err(|e| format!("{}: {e}", art.display()))?;
    write_tileset(&art.join("tileset.png"))?;
    write_hero(&art.join("hero.png"))?;

    let proj_s = project.to_string_lossy().into_owned();
    let set_s = settings.to_string_lossy().into_owned();
    let trace_s = out.join("trace").to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--adapter",
        adapter,
        "--project",
        &proj_s,
        "--settings",
        &set_s,
        "--lead",
        "director",
        "--trace",
        &trace_s,
    ];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-1.log"), &args, out)?;

    let work_res = (|| -> Result<(Json, Json), String> {
        let (code, j) = cli.run(&["list"]);
        let mine: Vec<&Json> = j
            .get("engines")
            .and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter(|e| e.get("port").and_then(Json::as_u64) == Some(port))
                    .collect()
            })
            .unwrap_or_default();
        tally.check(
            code == Some(0) && mine.len() == 1 && text(mine[0], "project.name") == Some(NAME),
            format!("the engine that has the project open is found from a terminal (port {port})"),
        );

        let url = url_for(port);
        let mut director = Mcp::connect(&url, "director", true, Some("all"))?;
        let mut sculptor = Mcp::connect(&url, "sculptor", true, Some("all"))?;
        let mut painter = Mcp::connect(&url, "painter", true, Some("all"))?;
        let mut composer = Mcp::connect(&url, "composer", true, Some("all"))?;
        let mut auditor = Mcp::connect(&url, "auditor", false, Some("all"))?;
        director.hello("director", "lead", None)?;
        sculptor.hello("sculptor", "builder", None)?;
        painter.hello("painter", "builder", None)?;
        composer.hello("composer", "builder", None)?;
        auditor.hello("auditor", "builder", None)?;

        let info = director.json("engine_info", empty_obj())?;
        tally.check(
            text(&info, "project.name") == Some(NAME)
                && info.get("entities").and_then(Json::as_u64) == Some(0),
            format!(
                "it is the project's engine, with an empty world ({:?}, {:?} entities)",
                text(&info, "project.name"),
                info.get("entities").and_then(Json::as_u64)
            ),
        );

        // 3D: style, prop, rigged creature + clips.
        for rel in [
            "style.json",
            "recipes/lantern_post.json",
            "recipes/shambler.json",
            "anims/shambler.json",
        ] {
            sculptor.json(
                "project_write",
                Json::obj([
                    ("path", Json::from(format!("assets/{rel}"))),
                    ("text", Json::from(source_text(rel)?)),
                ]),
            )?;
        }
        let lantern = sculptor.json(
            "model_build",
            Json::obj([("recipe", Json::from("recipes/lantern_post.json"))]),
        )?;
        let walker = sculptor.json(
            "model_build",
            Json::obj([("recipe", Json::from("recipes/shambler.json"))]),
        )?;
        let rig = sculptor.json(
            "anim_get",
            Json::obj([("recipe", Json::from("recipes/shambler.json"))]),
        )?;
        let clips: Vec<String> = rig
            .get("clips")
            .and_then(Json::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.get("name").and_then(Json::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let l_tris = at(&lantern, "lods.0.triangles").and_then(Json::as_u64).unwrap_or(0);
        let w_tris = at(&walker, "lods.0.triangles").and_then(Json::as_u64).unwrap_or(0);
        let bones = rig.get("bones").and_then(Json::as_u64).unwrap_or(0);
        tally.check(
            l_tris > 100 && w_tris > 100 && bones >= 10 && clips.iter().any(|c| c == "walk"),
            format!("3D assets build in the new project: prop {l_tris} tris, creature {w_tris} tris, {bones} bones"),
        );

        director.call(
            "world_env",
            Json::obj([
                ("sun_intensity", Json::Num(0.35)),
                ("sun_direction", vec3([0.5, 0.7, 0.4])),
                ("ambient_intensity", Json::Num(0.16)),
                ("tonemap", Json::Bool(true)),
                ("sky", Json::obj([("enabled", Json::Bool(true))])),
                ("shadow", Json::obj([("enabled", Json::Bool(true))])),
                ("bloom", Json::obj([("enabled", Json::Bool(true))])),
            ]),
        )?;
        sculptor.call(
            "world_spawn",
            Json::obj([("shape", Json::from("group")), ("path", Json::from("/yard"))]),
        )?;
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("path", Json::from("/yard/ground")),
                ("position", vec3([0.0, -0.1, 0.0])),
                ("scale", vec3([14.0, 0.2, 10.0])),
                ("color", Json::from("#4f5a48")),
            ]),
        )?;
        for (k, x) in [-1.6, 0.4, 2.4].into_iter().enumerate() {
            sculptor.call(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("model")),
                    ("recipe", Json::from("recipes/lantern_post.json")),
                    ("path", Json::from(format!("/yard/lantern_{k}"))),
                    ("position", vec3([x, 0.0, -1.0 + 0.5 * k as f64])),
                    ("rotation_deg", vec3([0.0, 40.0 * k as f64, 0.0])),
                    ("light", candle_light()),
                ]),
            )?;
        }
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/shambler.json")),
                ("path", Json::from("/yard/walker")),
                ("position", vec3([-1.2, 0.0, 2.0])),
                ("rotation_deg", vec3([0.0, 50.0, 0.0])),
                ("anim", Json::obj([("clip", Json::from("walk"))])),
            ]),
        )?;
        let playing = sculptor.json(
            "anim_state",
            Json::obj([("path", Json::from("/yard/walker")), ("time_s", Json::Num(0.4))]),
        )?;
        std::fs::write(out.join("yard_walker_anim.json"), playing.to_pretty())
            .map_err(|e| e.to_string())?;
        let (walk_png, _) = shot(&mut sculptor, out, "walker_walk", walker_view())?;
        sculptor.call(
            "world_set",
            Json::obj([
                ("path", Json::from("/yard/walker")),
                ("anim", Json::obj([("clip", Json::from("idle"))])),
            ]),
        )?;
        let resting = sculptor.json(
            "anim_state",
            Json::obj([("path", Json::from("/yard/walker")), ("time_s", Json::Num(0.4))]),
        )?;
        std::fs::write(out.join("walker_idle_anim.json"), resting.to_pretty())
            .map_err(|e| e.to_string())?;
        let (idle_png, _) = shot(&mut sculptor, out, "walker_idle", walker_view())?;
        sculptor.call(
            "world_set",
            Json::obj([
                ("path", Json::from("/yard/walker")),
                ("anim", Json::obj([("clip", Json::from("walk"))])),
            ]),
        )?;
        let moved = picture_difference(&walk_png, &idle_png)?;
        tally.check(
            text(&playing, "clip") == Some("walk")
                && text(&resting, "clip") == Some("idle")
                && moved.is_some_and(|d| d > 0.25),
            format!("the creature is drawn in its clip's pose (mean diff {moved:?})"),
        );

        // 2D: upload sheets, spawn tilemap and sprites.
        for f in ["tileset.png", "hero.png"] {
            let bytes = std::fs::read(art.join(f)).map_err(|e| format!("{f}: {e}"))?;
            painter.json(
                "project_upload",
                Json::obj([
                    ("path", Json::from(format!("assets/textures/{f}"))),
                    ("data", Json::from(base64::encode(&bytes))),
                ]),
            )?;
        }
        let (ground, details, canopy) = rows_2d();
        let to_arr = |rows: Vec<String>| Json::arr(rows.into_iter().map(Json::Str));
        painter.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("group")),
                ("path", Json::from("/board")),
                ("position", vec3([400.0, 0.0, 0.0])),
            ]),
        )?;
        painter.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("tilemap")),
                ("path", Json::from("/board/map")),
                ("position", vec3([-16.0, 9.0, 0.0])),
                ("color", vec3([1.0, 1.0, 1.0])),
                (
                    "tilemap",
                    Json::obj([
                        ("tileset", Json::from("textures/tileset.png")),
                        ("tile_px", vec2([16.0, 16.0])),
                        ("size", vec2([32.0, 18.0])),
                        ("pixel_snap", Json::Bool(true)),
                        (
                            "animations",
                            Json::arr([Json::obj([
                                ("tile", Json::Num(3.0)),
                                ("frames", Json::Num(2.0)),
                                ("frame_ms", Json::Num(400.0)),
                            ])]),
                        ),
                        (
                            "layers",
                            Json::arr([
                                Json::obj([
                                    ("name", Json::from("ground")),
                                    ("z_layer", Json::Num(0.0)),
                                    ("rows", to_arr(ground)),
                                ]),
                                Json::obj([
                                    ("name", Json::from("details")),
                                    ("z_layer", Json::Num(1.0)),
                                    ("rows", to_arr(details)),
                                ]),
                                Json::obj([
                                    ("name", Json::from("canopy")),
                                    ("z_layer", Json::Num(3.0)),
                                    ("rows", to_arr(canopy)),
                                ]),
                            ]),
                        ),
                    ]),
                ),
            ]),
        )?;
        let mk_sprite = |anim: Option<Json>, frame: Option<u64>| {
            let mut pairs = vec![
                ("texture", Json::from("textures/hero.png")),
                ("size", vec2([1.5, 1.5])),
                ("pivot", vec2([0.5, 0.0])),
                ("sheet", Json::obj([("frame_px", vec2([16.0, 16.0]))])),
                ("filter", Json::from("nearest")),
                ("blend", Json::from("cutout")),
                ("pixel_snap", Json::Bool(true)),
                ("z_layer", Json::Num(2.0)),
            ];
            if let Some(a) = anim {
                pairs.push(("anim", a));
            }
            if let Some(f) = frame {
                pairs.push(("frame", Json::Num(f as f64)));
            }
            Json::obj(pairs)
        };
        painter.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sprite")),
                ("path", Json::from("/board/hero")),
                ("position", vec3([0.0, 0.0, 0.0])),
                ("color", vec3([1.0, 1.0, 1.0])),
                (
                    "sprite",
                    mk_sprite(
                        Some(Json::obj([("count", Json::Num(4.0)), ("fps", Json::Num(6.0))])),
                        None,
                    ),
                ),
            ]),
        )?;
        painter.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sprite")),
                ("path", Json::from("/board/villager")),
                ("position", vec3([5.0, 4.0, 0.0])),
                ("color", vec3([1.0, 0.8, 0.8])),
                ("sprite", mk_sprite(None, Some(1))),
            ]),
        )?;
        let cells = painter.json(
            "tilemap_get",
            Json::obj([("path", Json::from("/board/map")), ("layer", Json::from("ground"))]),
        )?;
        let rows_n = cells.get("rows").and_then(Json::as_array).map_or(0, <[Json]>::len);
        let region_ok = cells.get("region").and_then(Json::as_array).is_some_and(|a| {
            a.iter().filter_map(Json::as_u64).collect::<Vec<_>>() == [0, 0, 32, 18]
        });
        tally.check(
            rows_n == 18 && region_ok,
            format!("2D assets are in the world ({rows_n} rows read back)"),
        );

        // Sound.
        let sound_src = source_text("sounds/bolt_hit.json")?;
        let target_lufs = Json::parse(&sound_src)
            .ok()
            .and_then(|j| j.get("loudness").and_then(Json::as_f64))
            .unwrap_or(0.0);
        composer.json(
            "project_write",
            Json::obj([
                ("path", Json::from("assets/sounds/chime.json")),
                ("text", Json::from(sound_src)),
            ]),
        )?;
        let heard = composer.json(
            "audio_preview",
            Json::obj([("path", Json::from("assets/sounds/chime.json"))]),
        )?;
        let clipped = at(&heard, "metrics.clipped").and_then(Json::as_u64).unwrap_or(1);
        let lufs = at(&heard, "metrics.lufs").and_then(Json::as_f64).unwrap_or(999.0);
        tally.check(
            clipped == 0 && (lufs - target_lufs).abs() <= 1.5,
            format!("the sound renders at its loudness with no clipped sample ({lufs} LUFS for {target_lufs})"),
        );

        // Captures, save, journal attribution.
        let (yard_png, yard_pkt) = shot(&mut sculptor, out, "yard_1", yard_view())?;
        let drawn_3d: Vec<&str> = ["/yard/lantern_0", "/yard/lantern_1", "/yard/lantern_2", "/yard/walker"]
            .into_iter()
            .filter(|&path| {
                yard_pkt
                    .get("subjects")
                    .and_then(Json::as_array)
                    .and_then(|arr| arr.iter().find(|s| text(s, "path") == Some(path)))
                    .and_then(|s| s.get("visible_px"))
                    .and_then(Json::as_u64)
                    .unwrap_or(0)
                    > 200
            })
            .collect();
        let yard_lit = lit_share(&yard_png)?;
        tally.check(
            drawn_3d.len() == 4 && yard_lit > 0.2,
            format!("the 3D picture has the three props and the creature ({drawn_3d:?}, lit {yard_lit:.2})"),
        );
        let (board_png, _) = shot(&mut painter, out, "board_1", board_view())?;
        let board_lit = lit_share(&board_png)?;
        tally.check(
            board_lit > 0.5,
            format!("the 2D picture has the map in it ({board_lit:.2} lit)"),
        );
        let saved = director.json("world_save", Json::obj([("name", Json::from("yard"))]))?;
        let before = director.json("world_hash", empty_obj())?;
        tally.check(
            text(&saved, "saved") == Some("yard")
                && before.get("entities").and_then(Json::as_u64).unwrap_or(0) >= 9,
            format!(
                "the world is saved as 'yard' ({:?} entities, hash {:?})",
                before.get("entities").and_then(Json::as_u64),
                text(&before, "state_hash")
            ),
        );
        let mut by: BTreeMap<String, String> = BTreeMap::new();
        for (who, _, paths) in journal_entries(&mut auditor, 200)? {
            for p in paths {
                by.entry(p).or_insert_with(|| who.clone());
            }
        }
        let want = [
            ("/project/assets/recipes/lantern_post.json", "sculptor"),
            ("/project/assets/anims/shambler.json", "sculptor"),
            ("/project/assets/textures/tileset.png", "painter"),
            ("/project/assets/sounds/chime.json", "composer"),
            ("/board/hero", "painter"),
            ("/yard/walker", "sculptor"),
        ];
        let all_attr = want.iter().all(|(k, v)| by.get(*k).map(String::as_str) == Some(*v));
        tally.check(
            all_attr,
            "every asset and every entity names the agent that made it",
        );

        director.close();
        sculptor.close();
        painter.close();
        composer.close();
        auditor.close();
        Ok((before, lantern))
    })();

    let (_, shut_log) = eng.stop()?;
    let errs = ProcEngine::validation_errors(&shut_log);
    tally.check(
        errs == Some(0),
        format!("the first engine shut down with no validation message ({errs:?})"),
    );
    let (code, j) = cli.run(&["list"]);
    let still_listed = j
        .get("engines")
        .and_then(Json::as_array)
        .is_some_and(|a| a.iter().any(|e| e.get("port").and_then(Json::as_u64) == Some(port)));
    tally.check(
        code == Some(0) && !still_listed,
        "after the stop no engine is listed for the project",
    );
    work_res
}

#[allow(clippy::too_many_arguments)]
fn second_session(
    exe: &Path,
    port: u64,
    adapter: &str,
    project: &Path,
    settings: &Path,
    out: &Path,
    cli: &Cli,
    before: &Json,
    lantern: &Json,
    tally: &mut Tally<'_>,
) -> Result<Json, String> {
    let proj_s = project.to_string_lossy().into_owned();
    let set_s = settings.to_string_lossy().into_owned();
    let trace_s = out.join("trace").to_string_lossy().into_owned();
    let args = [
        "--headless",
        "--adapter",
        adapter,
        "--project",
        &proj_s,
        "--settings",
        &set_s,
        "--lead",
        "director",
        "--trace",
        &trace_s,
    ];
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-2.log"), &args, out)?;

    let work_res = (|| -> Result<Json, String> {
        let url = url_for(port);
        let mut director = Mcp::connect(&url, "director", true, Some("all"))?;
        let mut sculptor = Mcp::connect(&url, "sculptor", true, Some("all"))?;
        let mut auditor = Mcp::connect(&url, "auditor", false, Some("all"))?;
        director.hello("director", "lead", None)?;
        sculptor.hello("sculptor", "builder", None)?;
        auditor.hello("auditor", "builder", None)?;

        let listed_json = director.json("project_list", empty_obj())?;
        let mut listed: BTreeMap<String, String> = BTreeMap::new();
        if let Some(files) = listed_json.get("files").and_then(Json::as_array) {
            for f in files {
                if let Some(p) = f.get("path").and_then(Json::as_str) {
                    listed.insert(
                        p.to_owned(),
                        f.get("by").and_then(Json::as_str).unwrap_or("").to_owned(),
                    );
                }
            }
        }
        let want_files = [
            "assets/style.json",
            "assets/recipes/lantern_post.json",
            "assets/recipes/shambler.json",
            "assets/anims/shambler.json",
            "assets/textures/tileset.png",
            "assets/textures/hero.png",
            "assets/sounds/chime.json",
        ];
        tally.check(
            want_files.iter().all(|k| listed.contains_key(*k)),
            format!("a new engine finds every asset in the project ({} files)", listed.len()),
        );
        tally.check(
            director
                .json("engine_info", empty_obj())?
                .get("entities")
                .and_then(Json::as_u64)
                == Some(0),
            "and starts with an empty world: nothing is loaded behind an agent's back",
        );

        director.json("world_load", Json::obj([("name", Json::from("yard"))]))?;
        let after = director.json("world_hash", empty_obj())?;
        tally.check(
            text(&after, "state_hash") == text(before, "state_hash")
                && after.get("entities").and_then(Json::as_u64)
                    == before.get("entities").and_then(Json::as_u64),
            format!(
                "the saved world loads to the same hash ({:?})",
                text(&after, "state_hash")
            ),
        );
        let again = sculptor.json(
            "model_build",
            Json::obj([("recipe", Json::from("recipes/lantern_post.json"))]),
        )?;
        tally.check(
            text(&again, "hash") == text(lantern, "hash"),
            format!("the prop builds to the same model as before the restart ({:?})", text(&again, "hash")),
        );
        let (yard2, _) = shot(&mut sculptor, out, "yard_2", yard_view())?;
        let (board2, _) = shot(&mut sculptor, out, "board_2", board_view())?;
        let d3 = picture_difference(&out.join("yard_1.png"), &yard2)?;
        let d2 = picture_difference(&out.join("board_1.png"), &board2)?;
        tally.check(
            d3.is_some_and(|v| v < 0.05) && d2.is_some_and(|v| v < 0.05),
            format!("and draws the same pictures, 3D and 2D (diff {d3:?} and {d2:?})"),
        );
        tally.check(
            text(
                &sculptor.json(
                    "anim_state",
                    Json::obj([("path", Json::from("/yard/walker")), ("time_s", Json::Num(0.4))]),
                )?,
                "clip",
            ) == Some("walk"),
            "with the creature still playing its clip",
        );

        // Reuse: copy and modify a recipe from the terminal, then undo and rewrite.
        let port_s = port.to_string();
        let args_file = out.join("args.json");
        let at_args = format!("@{}", args_file.display());
        let terminal = |tool: &str, args: Json| -> (Option<i32>, Json) {
            let _ = std::fs::write(&args_file, args.to_string());
            cli.run(&["call", tool, &at_args, "--port", &port_s, "--as", "decorator"])
        };

        let (code, read_res) = terminal(
            "project_read",
            Json::obj([("path", Json::from("assets/recipes/lantern_post.json"))]),
        );
        let recipe_txt = read_res.get("text").and_then(Json::as_str).unwrap_or("").to_owned();
        tally.check(
            code == Some(0)
                && recipe_txt.contains("\"name\": \"lantern_post\"")
                && recipe_txt.contains("\"seed\": 3115"),
            "an agent with only a terminal reads the prop's recipe",
        );
        let iron = recipe_txt
            .replace("\"name\": \"lantern_post\"", "\"name\": \"lantern_iron\"")
            .replace("\"material\": \"wood\"", "\"material\": \"iron\"");
        let wood_before = recipe_txt.matches("\"material\": \"wood\"").count();
        let wood_after = iron.matches("\"material\": \"wood\"").count();
        tally.check(
            wood_after == 0 && wood_before >= 3,
            "the copy's timber parts are changed to iron in its text",
        );
        let (c1, _) = terminal(
            "project_write",
            Json::obj([
                ("path", Json::from("assets/recipes/lantern_iron.json")),
                ("text", Json::from(iron.as_str())),
            ]),
        );
        let (c2, built) = terminal(
            "model_build",
            Json::obj([("recipe", Json::from("recipes/lantern_iron.json"))]),
        );
        let built_mats: Vec<&str> = built
            .get("materials")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        let lantern_mats: Vec<&str> = lantern
            .get("materials")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        tally.check(
            c1 == Some(0)
                && c2 == Some(0)
                && text(&built, "hash").is_some()
                && text(&built, "hash") != text(lantern, "hash")
                && !built_mats.contains(&"wood")
                && lantern_mats.contains(&"wood"),
            "copies it, changes it and builds the copy with no timber in it",
        );
        let (cu, _) = terminal("world_undo", Json::obj([("count", Json::Num(1.0))]));
        let iron_path = project.join("assets/recipes/lantern_iron.json");
        let gone = !iron_path.exists();
        let (cm, _) = terminal(
            "project_read",
            Json::obj([("path", Json::from("assets/recipes/lantern_iron.json"))]),
        );
        tally.check(
            cu == Some(0) && gone && cm == Some(1),
            "world_undo takes the new file back, in the engine and on disk",
        );
        let (cw, _) = terminal(
            "project_write",
            Json::obj([
                ("path", Json::from("assets/recipes/lantern_iron.json")),
                ("text", Json::from(iron.as_str())),
            ]),
        );
        tally.check(cw == Some(0) && iron_path.is_file(), "and it is written again");

        // Second place (/annex) reusing every asset.
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("group")),
                ("path", Json::from("/annex")),
                ("position", vec3([100.0, 0.0, 0.0])),
            ]),
        )?;
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("path", Json::from("/annex/ground")),
                ("position", vec3([0.0, -0.1, 0.0])),
                ("scale", vec3([14.0, 0.2, 10.0])),
                ("color", Json::from("#5a5148")),
            ]),
        )?;
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/lantern_post.json")),
                ("path", Json::from("/annex/lantern")),
                ("position", vec3([-1.2, 0.0, 0.0])),
                ("light", candle_light()),
            ]),
        )?;
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/lantern_iron.json")),
                ("path", Json::from("/annex/lantern_iron")),
                ("position", vec3([0.6, 0.0, -0.4])),
                ("light", candle_light()),
            ]),
        )?;
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from("recipes/shambler.json")),
                ("path", Json::from("/annex/walker")),
                ("position", vec3([2.2, 0.0, 0.8])),
                ("rotation_deg", vec3([0.0, 35.0, 0.0])),
                ("anim", Json::obj([("clip", Json::from("idle"))])),
            ]),
        )?;
        let annex_anim = sculptor.json(
            "anim_state",
            Json::obj([("path", Json::from("/annex/walker")), ("time_s", Json::Num(0.4))]),
        )?;
        std::fs::write(out.join("annex_walker_anim.json"), annex_anim.to_pretty())
            .map_err(|e| e.to_string())?;
        sculptor.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sprite")),
                ("path", Json::from("/annex/sign")),
                ("position", vec3([-2.6, 0.0, 1.0])),
                ("color", vec3([1.0, 1.0, 1.0])),
                (
                    "sprite",
                    Json::obj([
                        ("texture", Json::from("textures/hero.png")),
                        ("size", vec2([1.2, 1.2])),
                        ("pivot", vec2([0.5, 0.0])),
                        ("sheet", Json::obj([("frame_px", vec2([16.0, 16.0]))])),
                        ("filter", Json::from("nearest")),
                        ("blend", Json::from("cutout")),
                        ("billboard", Json::from("cylindrical")),
                        ("lit", Json::Bool(true)),
                        ("cast_shadows", Json::Bool(true)),
                    ]),
                ),
            ]),
        )?;
        let (annex_png, annex_pkt) = shot(&mut sculptor, out, "annex", annex_view())?;
        let drawn_annex: Vec<&str> = [
            "/annex/lantern",
            "/annex/lantern_iron",
            "/annex/walker",
            "/annex/sign",
        ]
        .into_iter()
        .filter(|&path| {
            annex_pkt
                .get("subjects")
                .and_then(Json::as_array)
                .and_then(|arr| arr.iter().find(|s| text(s, "path") == Some(path)))
                .and_then(|s| s.get("visible_px"))
                .and_then(Json::as_u64)
                .unwrap_or(0)
                > 150
        })
        .collect();
        tally.check(
            drawn_annex.len() == 4,
            format!("a second place is built from the same assets ({drawn_annex:?})"),
        );

        // A person's edit on disk comes in, journaled as "disk".
        let chime_path = project.join("assets/sounds/chime.json");
        let chime_txt = std::fs::read_to_string(&chime_path).map_err(|e| e.to_string())?;
        std::fs::write(
            &chime_path,
            chime_txt.replace("\"loudness\": -21", "\"loudness\": -24"),
        )
        .map_err(|e| e.to_string())?;
        let t0 = Instant::now();
        let mut took: Option<f64> = None;
        let mut outside_n = 0usize;
        while t0.elapsed() < Duration::from_secs(30) && took.is_none() {
            let entries = journal_entries(&mut auditor, 50)?;
            let hits = entries
                .iter()
                .filter(|(who, _, paths)| {
                    who == "disk" && paths.iter().any(|p| p == "/project/assets/sounds/chime.json")
                })
                .count();
            if hits > 0 {
                outside_n = hits;
                took = Some(t0.elapsed().as_secs_f64());
            } else {
                thread::sleep(Duration::from_millis(250));
            }
        }
        let seen_txt = director
            .json(
                "project_read",
                Json::obj([("path", Json::from("assets/sounds/chime.json"))]),
            )?
            .get("text")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned();
        tally.check(
            took.is_some() && seen_txt.contains("\"loudness\": -24"),
            format!("a file edited on disk is taken in and journaled as 'disk' ({took:?} s, {outside_n} entries)"),
        );
        let quieter = director.json(
            "audio_preview",
            Json::obj([("path", Json::from("assets/sounds/chime.json"))]),
        )?;
        let q_lufs = at(&quieter, "metrics.lufs").and_then(Json::as_f64).unwrap_or(999.0);
        tally.check(
            (q_lufs + 24.0).abs() <= 1.5,
            format!("and the sound is the edited one ({q_lufs} LUFS)"),
        );

        // Export .glb and read it back.
        let export = sculptor.json(
            "model_export",
            Json::obj([("recipe", Json::from("recipes/lantern_iron.json"))]),
        )?;
        let glb_path = project.join("assets/models/exports/lantern_iron.glb");
        let exp_bytes = export.get("bytes").and_then(Json::as_u64);
        let exp_tris = export.get("triangles").and_then(Json::as_u64);
        let glb_ok = glb_path.is_file()
            && std::fs::read(&glb_path).ok().is_some_and(|raw| {
                matches!(
                    parse_glb_header(&raw),
                    Some((b"glTF", 2, len))
                        if u64::from(len) == raw.len() as u64 && Some(u64::from(len)) == exp_bytes
                )
            });
        let back_tris = if glb_path.is_file() {
            at(
                &sculptor.json(
                    "model_build",
                    Json::obj([("recipe", Json::from("models/exports/lantern_iron.glb"))]),
                )?,
                "lods.0.triangles",
            )
            .and_then(Json::as_u64)
        } else {
            None
        };
        tally.check(
            glb_ok && back_tris == exp_tris,
            format!("the changed copy exports as valid .glb ({exp_bytes:?} bytes) and re-imports with {exp_tris:?} triangles"),
        );

        let saved_annex = director.json("world_save", Json::obj([("name", Json::from("annex"))]))?;
        let worlds: BTreeSet<String> = std::fs::read_dir(project.join("worlds"))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        tally.check(
            text(&saved_annex, "saved") == Some("annex")
                && worlds.contains("yard")
                && worlds.contains("annex"),
            format!("both worlds are saved in the project ({worlds:?})"),
        );
        let final_list = director.json("project_list", empty_obj())?;
        let final_by = |path: &str| -> Option<String> {
            final_list
                .get("files")
                .and_then(Json::as_array)?
                .iter()
                .find(|f| f.get("path").and_then(Json::as_str) == Some(path))
                .and_then(|f| f.get("by").and_then(Json::as_str).map(str::to_owned))
        };
        let iron_by = final_by("assets/recipes/lantern_iron.json");
        let chime_by = final_by("assets/sounds/chime.json");
        tally.check(
            iron_by.as_deref() == Some("decorator") && chime_by.as_deref() == Some("disk"),
            format!("the project says who last changed each file (copy: {iron_by:?}, sound: {chime_by:?})"),
        );

        director.close();
        sculptor.close();
        auditor.close();
        Ok(Json::obj([
            ("yard", Json::from(yard2.to_string_lossy().into_owned())),
            ("board", Json::from(board2.to_string_lossy().into_owned())),
            ("annex", Json::from(annex_png.to_string_lossy().into_owned())),
        ]))
    })();

    let (_, shut_log) = eng.stop()?;
    let errs = ProcEngine::validation_errors(&shut_log);
    tally.check(
        errs == Some(0),
        format!("the second engine shut down with no validation message ({errs:?})"),
    );
    for n in [1, 2] {
        let log_path = out.join(format!("engine-{n}.log"));
        let log = std::fs::read_to_string(&log_path).unwrap_or_default();
        let stalls = log.matches("engine.stall").count();
        let panicked = log.contains("panicked");
        tally.check(
            stalls == 0 && !panicked,
            format!("engine {n} raised no stall and no panic ({stalls} stalls)"),
        );
    }
    work_res
}

/// Runs the M5 exit proof on `integrated` and `discrete` adapters.
pub fn m5_exit_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    if !exe.is_file() {
        return Err(format!(
            "{} not found: cargo build -p specula --release",
            exe.display()
        ));
    }
    let out_root = cx.out.clone();
    let base_port = cx.port;
    std::fs::create_dir_all(&out_root).map_err(|e| format!("{}: {e}", out_root.display()))?;
    let mut adapter_reports = Vec::new();
    let mut tally = Tally::new(cx);

    for (i, adapter) in ["integrated", "discrete"].into_iter().enumerate() {
        tally.cx.say(format!("\n== adapter: {adapter} =="));
        let out = out_root.join(adapter);
        remove_tree(&out)?;
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        let settings = out.join("settings");
        let projects_dir = out.join("projects");
        let project = projects_dir.join(NAME);
        let port = base_port + i as u64;
        let cli = Cli::new(&exe, &settings, &out);

        let proj_in_s = projects_dir.to_string_lossy().into_owned();
        let (code, _) = cli.run(&["new", NAME, "--in", &proj_in_s]);
        tally.check(
            code == Some(0)
                && project.join("specula.project.json").is_file()
                && project.join("assets").is_dir(),
            format!("specula new makes the project outside the repository ({code:?})"),
        );
        let (code, list_j) = cli.run(&["projects"]);
        let first_proj = at(&list_j, "projects.0.name").and_then(Json::as_str);
        tally.check(code == Some(0) && first_proj == Some(NAME), "and lists it");

        let before_fails = tally.fails.len();
        let pictures = match first_session(&exe, port, adapter, &project, &settings, &out, &cli, &mut tally) {
            Ok((before, lantern)) => match second_session(
                &exe, port, adapter, &project, &settings, &out, &cli, &before, &lantern, &mut tally,
            ) {
                Ok(pics) => pics,
                Err(e) => {
                    tally.check(false, format!("{adapter} second_session stopped: {e}"));
                    empty_obj()
                }
            },
            Err(e) => {
                tally.check(false, format!("{adapter} first_session stopped: {e}"));
                empty_obj()
            }
        };
        let ad_fails: Vec<Json> = tally.fails[before_fails..]
            .iter()
            .map(|s| Json::from(s.as_str()))
            .collect();
        adapter_reports.push((
            adapter,
            Json::obj([
                ("problems", Json::arr(ad_fails)),
                ("pictures", pictures),
            ]),
        ));
    }

    let report = Json::obj([
        ("exe", Json::from(exe.to_string_lossy().into_owned())),
        ("adapters", Json::obj(adapter_reports)),
        (
            "problems",
            Json::arr(tally.fails.iter().map(|s| Json::from(s.as_str()))),
        ),
    ]);
    let report_path = out_root.join("report.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    tally.finish(format!("m5_exit: report in {}", report_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glb_header_parser_validates_magic_version_and_length() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"glTF");
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&12u32.to_le_bytes());
        assert_eq!(parse_glb_header(&buf), Some((&b"glTF"[..], 2, 12)));
        assert_eq!(parse_glb_header(&buf[..8]), None);
    }

    #[test]
    fn generated_tileset_and_hero_decode_to_expected_dimensions() {
        let dir = std::env::temp_dir().join(format!("specula-m5-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ts = dir.join("tileset.png");
        let hr = dir.join("hero.png");
        write_tileset(&ts).unwrap();
        write_hero(&hr).unwrap();
        let img_ts = read_png(&ts).unwrap();
        let img_hr = read_png(&hr).unwrap();
        assert_eq!((img_ts.width, img_ts.height), (128, 32));
        assert_eq!((img_hr.width, img_hr.height), (64, 16));
        assert_eq!(picture_difference(&ts, &ts).unwrap(), Some(0.0));
        assert_eq!(picture_difference(&ts, &hr).unwrap(), None);
        let ts_lit = lit_share(&ts).unwrap();
        assert!((0.4..0.6).contains(&ts_lit), "expected 6 full + 3 partial tiles lit, got {ts_lit}");
        let _ = remove_tree(&dir);
    }
}
