//! `two_d_check`: 2D sprites, tilemaps, vector shapes, 3D billboards/decals, hot-reload and
//! persistence live check, ported from `scripts/two_d_check.py`.
//!
//! Generates deterministic pixel art (tileset, hero walk sheet, tree, spark), then on each adapter
//! (`discrete`, `integrated`) builds Scene 1 (orthographic `view_2d`) and Scene 2 (3D perspective +
//! ortho with cylindrical billboards, spherical sparks, tile path and vector decal), verifies
//! pixels/subjects/animations/edits/save-load parity, runs the live review probes (missing &
//! reloaded textures, same-length preserved-mtime rewrite, concurrent slow-load edit, off-screen
//! huge PNG header, non-ASCII colour refusal, overflowing `tilemap_get`, 65,536-cell `tilemap_set`
//! + exact undo, hostile world file refusal, shared heavy shapes, and the 2,000,000 world `shape2d`
//!   budget), and asserts zero validation errors at shutdown.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::checksum::{adler32, crc32, crc32_update};
use specula_core::deflate::Level;
use specula_core::png::{self, Image};
use specula_core::Json;

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, short, text, Cx};

const GRASS: [u8; 3] = [86, 150, 66];
const DIRT: [u8; 3] = [150, 112, 72];
const WATER: [u8; 3] = [52, 110, 190];
const STONE: [u8; 3] = [128, 132, 140];
const SAND: [u8; 3] = [214, 196, 140];

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec2(v: [f64; 2]) -> Json {
    Json::arr([Json::Num(v[0]), Json::Num(v[1])])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn num_u64(j: &Json, path: &str) -> Option<u64> {
    at(j, path).and_then(Json::as_u64)
}

fn flag(j: &Json, path: &str) -> Option<bool> {
    at(j, path).and_then(Json::as_bool)
}

fn read_rect(j: &Json) -> Option<[f64; 4]> {
    let a = j.as_array()?;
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

fn pixel(img: &Image, x: usize, y: usize) -> [u8; 4] {
    let i = (y * img.width as usize + x) * 4;
    [
        img.rgba[i],
        img.rgba[i + 1],
        img.rgba[i + 2],
        img.rgba[i + 3],
    ]
}

fn pixel_rgb(img: &Image, x: usize, y: usize) -> [u8; 3] {
    let p = pixel(img, x, y);
    [p[0], p[1], p[2]]
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_update(crc32(kind), data).to_be_bytes());
}

/// Encodes an RGBA8 image as a stored (uncompressed) PNG so output byte length depends only on
/// dimensions, never pixel colour.
pub fn png_stored_rgba8(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = w as usize * 4;
    assert_eq!(rgba.len(), stride * h as usize);
    let mut raw = Vec::with_capacity((stride + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    let mut z = Vec::with_capacity(raw.len() + 32);
    z.extend_from_slice(&[0x78, 0x01]);
    let mut pos = 0usize;
    if raw.is_empty() {
        z.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    } else {
        while pos < raw.len() {
            let len = (raw.len() - pos).min(65_535);
            let last = pos + len == raw.len();
            z.push(u8::from(last));
            let l16 = len as u16;
            z.extend_from_slice(&l16.to_le_bytes());
            z.extend_from_slice(&(!l16).to_le_bytes());
            z.extend_from_slice(&raw[pos..pos + len]);
            pos += len;
        }
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(z.len() + 64);
    out.extend_from_slice(PNG_SIG);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6;
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &z);
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn noise(x: i32, y: i32, s: i32) -> u8 {
    let mut v = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add((s as u32).wrapping_mul(2_147_483_647));
    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
    ((v ^ (v >> 16)) & 0xFF) as u8
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Canvas {
            w,
            h,
            px: vec![0u8; w * h * 4],
        }
    }

    fn set(&mut self, x: usize, y: usize, c: [u8; 4]) {
        if x < self.w && y < self.h {
            let i = (y * self.w + x) * 4;
            self.px[i..i + 4].copy_from_slice(&c);
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let encoded = png::encode_rgba8(self.w as u32, self.h as u32, &self.px, Level::Best);
        fs::write(path, encoded).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn shade(rgb: [u8; 3], k: f64) -> [u8; 4] {
    [
        (rgb[0] as f64 * k).clamp(0.0, 255.0) as u8,
        (rgb[1] as f64 * k).clamp(0.0, 255.0) as u8,
        (rgb[2] as f64 * k).clamp(0.0, 255.0) as u8,
        255,
    ]
}

fn gen_tileset(path: &Path) -> Result<(), String> {
    let mut t = Canvas::new(128, 32);
    let mut tile = |n: usize, f: &dyn Fn(usize, usize) -> Option<[u8; 4]>| {
        let ox = ((n - 1) % 8) * 16;
        let oy = ((n - 1) / 8) * 16;
        for y in 0..16 {
            for x in 0..16 {
                if let Some(c) = f(x, y) {
                    t.set(ox + x, oy + y, c);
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
    t.save(path)
}

fn gen_hero(path: &Path) -> Result<(), String> {
    let mut c = Canvas::new(64, 16);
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
                    c.set(ox + x as usize, y as usize, rgba);
                }
            }
        }
    }
    c.save(path)
}

fn gen_tree(path: &Path) -> Result<(), String> {
    let mut c = Canvas::new(32, 48);
    for y in 0..48usize {
        for x in 0..32usize {
            if y >= 30 && (13..=18).contains(&x) {
                c.set(
                    x,
                    y,
                    shade(
                        [96, 64, 40],
                        0.85 + f64::from(noise(x as i32, y as i32, 11)) / 1000.0,
                    ),
                );
            } else {
                let dx = (x as f64 - 15.5) / 15.0;
                let dy = (y as f64 - 17.0) / 16.0;
                if dx * dx + dy * dy < 1.0 && noise(x as i32, y as i32, 12) > 20 {
                    c.set(
                        x,
                        y,
                        shade(
                            [46, 120, 58],
                            0.7 + f64::from(noise((x / 2) as i32, (y / 2) as i32, 13)) / 600.0,
                        ),
                    );
                }
            }
        }
    }
    c.save(path)
}

fn gen_spark(path: &Path) -> Result<(), String> {
    let mut c = Canvas::new(16, 16);
    for y in 0..16usize {
        for x in 0..16usize {
            let d = (x as f64 - 7.5).hypot(y as f64 - 7.5) / 8.0;
            let a = (1.0 - d).max(0.0).powi(2);
            c.set(x, y, [255, 220, 140, (a * 255.0) as u8]);
        }
    }
    c.save(path)
}

pub fn rows_2d() -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut ground = Vec::with_capacity(18);
    let mut details = Vec::with_capacity(18);
    let mut canopy = Vec::with_capacity(18);
    for y in 0..18usize {
        let mut g = Vec::with_capacity(32);
        let mut d = Vec::with_capacity(32);
        let mut c = Vec::with_capacity(32);
        for x in 0..32usize {
            let pond = (20..=27).contains(&x) && (10..=15).contains(&y);
            let shore = (19..=28).contains(&x) && (9..=16).contains(&y);
            g.push(if pond {
                "3"
            } else if shore {
                "9"
            } else if y == 8 || x == 12 {
                "2"
            } else {
                "1"
            });
            let dv = noise(x as i32, y as i32, 21);
            d.push(if !shore && y != 8 && x != 12 && dv < 30 {
                "6"
            } else if !shore && y != 8 && x != 12 && dv > 245 {
                "7"
            } else {
                "0"
            });
            c.push(if (3..=6).contains(&y) && matches!(x, 3 | 4 | 7 | 8 | 9) {
                "8"
            } else {
                "0"
            });
        }
        ground.push(g.join(","));
        details.push(d.join(","));
        canopy.push(c.join(","));
    }
    (ground, details, canopy)
}

pub fn star(cx: f64, cy: f64, r1: f64, r2: f64) -> Json {
    let pts = (0..10usize).map(|k| {
        let r = if k % 2 == 0 { r1 } else { r2 };
        let ang = std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::PI / 5.0;
        let x = ((cx + r * ang.cos()) * 10_000.0).round() / 10_000.0;
        let y = ((cy + r * ang.sin()) * 10_000.0).round() / 10_000.0;
        vec2([x, y])
    });
    Json::arr(pts)
}

fn build_2d(m: &mut Mcp) -> Result<(), String> {
    m.call(
        "world_spawn",
        Json::obj([("shape", Json::from("group")), ("name", Json::from("two_d"))]),
    )?;
    let (ground, details, canopy) = rows_2d();
    let str_arr = |rows: Vec<String>| Json::arr(rows.into_iter().map(Json::Str));
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("tilemap")),
            ("path", Json::from("/two_d/map")),
            ("position", vec3([-16.0, 9.0, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            (
                "tilemap",
                Json::obj([
                    ("tileset", Json::from("tiles/tileset.png")),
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
                                ("rows", str_arr(ground)),
                            ]),
                            Json::obj([
                                ("name", Json::from("details")),
                                ("z_layer", Json::Num(1.0)),
                                ("rows", str_arr(details)),
                            ]),
                            Json::obj([
                                ("name", Json::from("canopy")),
                                ("z_layer", Json::Num(3.0)),
                                ("rows", str_arr(canopy)),
                            ]),
                        ]),
                    ),
                ]),
            ),
        ]),
    )?;
    let common = || {
        vec![
            ("texture", Json::from("sprites/hero.png")),
            ("size", vec2([1.5, 1.5])),
            ("pivot", vec2([0.5, 0.0])),
            ("sheet", Json::obj([("frame_px", vec2([16.0, 16.0]))])),
            ("filter", Json::from("nearest")),
            ("blend", Json::from("cutout")),
            ("pixel_snap", Json::Bool(true)),
            ("z_layer", Json::Num(2.0)),
        ]
    };
    let mut hero = common();
    hero.push((
        "anim",
        Json::obj([("count", Json::Num(4.0)), ("fps", Json::Num(6.0))]),
    ));
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("path", Json::from("/two_d/hero")),
            ("position", vec3([0.0, 0.0, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            ("sprite", Json::obj(hero)),
        ]),
    )?;
    let mut villager = common();
    villager.push(("frame", Json::Num(1.0)));
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("path", Json::from("/two_d/villager")),
            ("position", vec3([-7.5, 2.4, 0.0])),
            ("color", vec3([1.0, 0.8, 0.8])),
            ("sprite", Json::obj(villager)),
        ]),
    )?;
    let mut twin = common();
    twin.push(("frame", Json::Num(2.0)));
    twin.push((
        "flip",
        Json::arr([Json::Bool(true), Json::Bool(false)]),
    ));
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("path", Json::from("/two_d/twin")),
            ("position", vec3([6.0, -4.0, 0.0])),
            ("color", vec3([0.8, 1.0, 0.8])),
            ("sprite", Json::obj(twin)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("shape2d")),
            ("path", Json::from("/two_d/hud")),
            ("position", vec3([-15.5, 8.5, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            (
                "shape2d",
                Json::obj([
                    ("z_layer", Json::Num(10.0)),
                    (
                        "items",
                        Json::arr([
                            Json::obj([
                                (
                                    "rect",
                                    Json::arr([
                                        Json::Num(0.0),
                                        Json::Num(-3.0),
                                        Json::Num(7.0),
                                        Json::Num(3.0),
                                    ]),
                                ),
                                ("radius", Json::Num(0.4)),
                                ("fill", Json::from("#101820d0")),
                                (
                                    "stroke",
                                    Json::obj([
                                        ("width", Json::Num(0.08)),
                                        ("color", Json::from("#e8d8a0")),
                                    ]),
                                ),
                            ]),
                            Json::obj([
                                ("circle", vec3([1.4, -1.5, 0.9])),
                                (
                                    "stroke",
                                    Json::obj([
                                        ("width", Json::Num(0.25)),
                                        ("color", Json::from("#d04040")),
                                    ]),
                                ),
                            ]),
                            Json::obj([
                                (
                                    "path",
                                    Json::arr([Json::arr([
                                        Json::from("A"),
                                        Json::Num(1.4),
                                        Json::Num(-1.5),
                                        Json::Num(0.9),
                                        Json::Num(0.9),
                                        Json::Num(90.0),
                                        Json::Num(-250.0),
                                    ])]),
                                ),
                                (
                                    "stroke",
                                    Json::obj([
                                        ("width", Json::Num(0.25)),
                                        ("color", Json::from("#60e070")),
                                        ("cap", Json::from("round")),
                                    ]),
                                ),
                            ]),
                            Json::obj([
                                ("polygon", star(4.6, -1.5, 1.1, 0.45)),
                                ("fill", Json::from("#f0c040")),
                                (
                                    "stroke",
                                    Json::obj([
                                        ("width", Json::Num(0.05)),
                                        ("color", Json::from("#805010")),
                                        ("join", Json::from("round")),
                                    ]),
                                ),
                            ]),
                        ]),
                    ),
                ]),
            ),
        ]),
    )?;
    Ok(())
}

fn build_3d(m: &mut Mcp) -> Result<(), String> {
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("name", Json::from("three_d")),
            ("position", vec3([200.0, 0.0, 0.0])),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("path", Json::from("/three_d/ground")),
            ("position", vec3([0.0, -0.1, 0.0])),
            ("scale", vec3([30.0, 0.2, 30.0])),
            ("color", Json::from("#5d7a4a")),
        ]),
    )?;
    for k in 0..12usize {
        let x = (k % 4) as f64 * 5.0 - 7.5;
        let z = (k / 4) as f64 * 5.0 - 6.0;
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sprite")),
                ("path", Json::from(format!("/three_d/tree_{k:02}").as_str())),
                ("position", vec3([x + (k % 3) as f64 * 0.7, 0.0, z])),
                ("color", vec3([1.0, 1.0, 1.0])),
                (
                    "sprite",
                    Json::obj([
                        ("texture", Json::from("sprites/tree.png")),
                        ("size", vec2([3.0, 4.5])),
                        ("pivot", vec2([0.5, 0.0])),
                        ("billboard", Json::from("cylindrical")),
                        ("blend", Json::from("cutout")),
                        ("lit", Json::Bool(true)),
                        ("cast_shadows", Json::Bool(true)),
                        ("filter", Json::from("nearest")),
                    ]),
                ),
            ]),
        )?;
    }
    for k in 0..20usize {
        let x = (k % 5) as f64 - 2.0;
        let y = 1.0 + (k / 5) as f64 * 0.6;
        let z = 4.0 + (k % 3) as f64 * 0.5;
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sprite")),
                ("path", Json::from(format!("/three_d/spark_{k:02}").as_str())),
                ("position", vec3([x, y, z])),
                ("color", vec3([1.0, 0.9, 0.6])),
                ("opacity", Json::Num(0.9)),
                (
                    "sprite",
                    Json::obj([
                        ("texture", Json::from("sprites/spark.png")),
                        ("size", vec2([0.6, 0.6])),
                        ("billboard", Json::from("spherical")),
                    ]),
                ),
            ]),
        )?;
    }
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("tilemap")),
            ("path", Json::from("/three_d/path")),
            ("position", vec3([-6.0, 0.01, 7.0])),
            ("rotation_deg", vec3([-90.0, 0.0, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            (
                "tilemap",
                Json::obj([
                    ("tileset", Json::from("tiles/tileset.png")),
                    ("tile_px", vec2([16.0, 16.0])),
                    ("size", vec2([12.0, 3.0])),
                    ("lit", Json::Bool(true)),
                    (
                        "layers",
                        Json::arr([Json::obj([
                            ("name", Json::from("ground")),
                            (
                                "rows",
                                Json::arr([
                                    Json::from("2*12"),
                                    Json::from("9,2*10,9"),
                                    Json::from("2*12"),
                                ]),
                            ),
                        ])]),
                    ),
                ]),
            ),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("shape2d")),
            ("path", Json::from("/three_d/decal")),
            ("position", vec3([4.0, 0.02, 7.0])),
            ("rotation_deg", vec3([-90.0, 0.0, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            (
                "shape2d",
                Json::obj([(
                    "items",
                    Json::arr([
                        Json::obj([
                            ("circle", vec3([0.0, 0.0, 1.6])),
                            (
                                "stroke",
                                Json::obj([
                                    ("width", Json::Num(0.15)),
                                    ("color", Json::from("#f0e0a0")),
                                ]),
                            ),
                        ]),
                        Json::obj([
                            (
                                "path",
                                Json::arr([
                                    Json::arr([Json::from("M"), Json::Num(-1.0), Json::Num(-0.3)]),
                                    Json::arr([Json::from("L"), Json::Num(0.3), Json::Num(-0.3)]),
                                    Json::arr([Json::from("L"), Json::Num(0.3), Json::Num(-0.8)]),
                                    Json::arr([Json::from("L"), Json::Num(1.2), Json::Num(0.0)]),
                                    Json::arr([Json::from("L"), Json::Num(0.3), Json::Num(0.8)]),
                                    Json::arr([Json::from("L"), Json::Num(0.3), Json::Num(0.3)]),
                                    Json::arr([Json::from("L"), Json::Num(-1.0), Json::Num(0.3)]),
                                    Json::arr([Json::from("Z")]),
                                ]),
                            ),
                            ("fill", Json::from("#f0e0a0c0")),
                        ]),
                    ]),
                )]),
            ),
        ]),
    )?;
    Ok(())
}

fn save_shot(
    t: &mut Tally<'_>,
    m: &mut Mcp,
    out: &Path,
    adapter: &str,
    name: &str,
    args: Json,
) -> Result<(Image, Json), String> {
    let f = m.frame(args)?;
    let src = text(&f, "image.path")
        .ok_or_else(|| format!("{adapter}_{name}: missing image.path: {}", short(&f)))?;
    let bytes = fs::read(src).map_err(|e| format!("{src}: {e}"))?;
    let dst_png = out.join(format!("{adapter}_{name}.png"));
    let dst_json = out.join(format!("{adapter}_{name}.json"));
    fs::write(&dst_png, &bytes).map_err(|e| format!("{}: {e}", dst_png.display()))?;
    fs::write(&dst_json, f.to_string()).map_err(|e| format!("{}: {e}", dst_json.display()))?;
    if let Some(warnings) = f.get("warnings").and_then(Json::as_array) {
        for w in warnings.iter().filter_map(Json::as_str) {
            t.cx.say(format!("  warning: {w}"));
            if w.contains("vulkan Error") {
                t.check(false, format!("{name}: {w}"));
            }
        }
    }
    let img = png::decode(&bytes).map_err(|e| format!("{}: {e:?}", dst_png.display()))?;
    Ok((img, f))
}

fn centre_probe(m: &mut Mcp, center: [f64; 2]) -> Result<([u8; 3], Vec<String>), String> {
    let p = m.frame(Json::obj([
        ("width", Json::Num(64.0)),
        ("height", Json::Num(64.0)),
        (
            "view_2d",
            Json::obj([("center", vec2(center)), ("height_m", Json::Num(2.0))]),
        ),
        ("max_subjects", Json::Num(3.0)),
    ]))?;
    let path = text(&p, "image.path")
        .ok_or_else(|| format!("centre probe missing image.path: {}", short(&p)))?;
    let bytes = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let img = png::decode(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
    let warn = p
        .get("warnings")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok((pixel_rgb(&img, 32, 32), warn))
}

fn heavy_shape(tag: Option<u32>) -> Json {
    let item = Json::obj([
        ("circle", vec3([0.0, 0.0, 100.0])),
        ("fill", Json::from("#ffffff")),
    ]);
    let mut pairs = vec![
        ("items", Json::arr(std::iter::repeat_n(item, 90))),
        ("tolerance", Json::Num(0.001)),
    ];
    if let Some(z) = tag {
        pairs.push(("z_layer", Json::Num(f64::from(z))));
    }
    Json::obj(pairs)
}

fn probe_bounds(m: &mut Mcp) -> Result<Vec<(String, String)>, String> {
    let page = m.json(
        "world_query",
        Json::obj([
            ("shape", Json::from("shape2d")),
            ("fields", Json::arr([Json::from("path"), Json::from("bounds")])),
            ("limit", Json::Num(200.0)),
        ]),
    )?;
    let mut out: Vec<(String, String)> = page
        .get("items")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|i| {
                    let p = text(i, "path")?;
                    if p.starts_with("/probe_d") {
                        Some((p.to_owned(), i.get("bounds").map(Json::to_string).unwrap_or_default()))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    Ok(out)
}

fn probes(
    t: &mut Tally<'_>,
    m: &mut Mcp,
    eng: &ProcEngine,
    assets: &Path,
    worlds: &Path,
) -> Result<(), String> {
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/two_d")), ("visible", Json::Bool(false))]),
    )?;
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/three_d")), ("visible", Json::Bool(false))]),
    )?;
    m.call(
        "world_env",
        Json::obj([
            ("tonemap", Json::Bool(false)),
            ("sky", Json::obj([("enabled", Json::Bool(false))])),
            ("background", vec3([0.0, 0.0, 0.0])),
        ]),
    )?;
    let probe = assets.join("probe");
    fs::create_dir_all(&probe).map_err(|e| format!("{}: {e}", probe.display()))?;
    let tex = probe.join("a.png");
    if tex.exists() {
        fs::remove_file(&tex).map_err(|e| format!("{}: {e}", tex.display()))?;
    }
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("name", Json::from("probe_sprite")),
            ("position", vec3([500.0, 0.0, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            (
                "sprite",
                Json::obj([
                    ("texture", Json::from("probe/a.png")),
                    ("size", vec2([2.0, 2.0])),
                ]),
            ),
        ]),
    )?;
    let (px, warn) = centre_probe(m, [500.0, 0.0])?;
    t.check(
        px == [0, 0, 0] && warn.iter().any(|w| w.contains("probe/a.png")),
        format!("a missing texture draws nothing and says so {px:?} {warn:?}"),
    );

    let solid = |rgba: [u8; 4]| -> Vec<u8> { rgba.repeat(4) };
    fs::write(&tex, png_stored_rgba8(2, 2, &solid([255, 0, 0, 255]))).map_err(|e| e.to_string())?;
    let (px, warn) = centre_probe(m, [500.0, 0.0])?;
    t.check(
        px == [255, 0, 0] && warn.is_empty(),
        format!("once written it is drawn {px:?} {warn:?}"),
    );
    let mut seen = Vec::new();
    for colour in [[0, 0, 255], [0, 255, 0], [255, 255, 0], [0, 0, 255]] {
        let rgba = [colour[0], colour[1], colour[2], 255];
        fs::write(&tex, png_stored_rgba8(2, 2, &solid(rgba))).map_err(|e| e.to_string())?;
        let (got, _) = centre_probe(m, [500.0, 0.0])?;
        seen.push(got == colour);
    }
    t.check(
        seen.iter().all(|&b| b),
        format!("every edit shows in the next capture {seen:?}"),
    );

    // Same-length stored PNG rewrite with preserved modification time.
    fs::write(&tex, png_stored_rgba8(2, 2, &solid([255, 255, 255, 255])))
        .map_err(|e| e.to_string())?;
    let _ = centre_probe(m, [500.0, 0.0])?;
    let st = fs::metadata(&tex).map_err(|e| e.to_string())?;
    let saved_mtime = st.modified().map_err(|e| e.to_string())?;
    {
        let mut f = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&tex)
            .map_err(|e| e.to_string())?;
        f.write_all(&png_stored_rgba8(2, 2, &solid([255, 0, 255, 255])))
            .map_err(|e| e.to_string())?;
        f.set_modified(saved_mtime).map_err(|e| e.to_string())?;
    }
    let st_after = fs::metadata(&tex).map_err(|e| e.to_string())?;
    let same_stamp = st_after.len() == st.len()
        && st_after.modified().map_err(|e| e.to_string())? == saved_mtime;
    let (px, _) = centre_probe(m, [500.0, 0.0])?;
    t.check(
        same_stamp && px == [255, 0, 255],
        format!("a same-length rewrite with the same timestamp shows {px:?} (stamp kept: {same_stamp})"),
    );

    // Concurrent edit while another agent's capture is loading a large PNG.
    let slow = probe.join("slow.png");
    let big_rgba = [0u8, 0, 255, 255].repeat(2048 * 2048);
    fs::write(&slow, png::encode_rgba8(2048, 2048, &big_rgba, Level::Fastest))
        .map_err(|e| e.to_string())?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("name", Json::from("probe_slow")),
            ("position", vec3([700.0, 0.0, 0.0])),
            ("color", vec3([1.0, 1.0, 1.0])),
            (
                "sprite",
                Json::obj([
                    ("texture", Json::from("probe/slow.png")),
                    ("size", vec2([2.0, 2.0])),
                ]),
            ),
        ]),
    )?;
    {
        let mut m2 = eng.mcp("two_d_check_other")?;
        let (other_px, main_res) = std::thread::scope(|s| {
            let h = s.spawn(|| centre_probe(&mut m2, [700.0, 0.0]));
            std::thread::sleep(Duration::from_millis(50));
            let _ = fs::write(&slow, png_stored_rgba8(2, 2, &solid([0, 255, 0, 255])));
            let main = centre_probe(m, [700.0, 0.0]);
            let other = h.join().ok().and_then(Result::ok).map(|(p, _)| p);
            (other, main)
        });
        m2.close();
        let (px, warn) = main_res?;
        t.check(
            px == [0, 255, 0] && warn.is_empty(),
            format!("an edit during another capture's load shows next: {px:?} (that capture saw {other_px:?})"),
        );
    }

    // Off-screen huge or missing textures neither hold up a capture nor warn.
    let mut head = Vec::with_capacity(33);
    head.extend_from_slice(PNG_SIG);
    head.extend_from_slice(&[0, 0, 0, 13]);
    head.extend_from_slice(b"IHDR");
    head.extend_from_slice(&16_384u32.to_be_bytes());
    head.extend_from_slice(&16_384u32.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    fs::write(probe.join("huge.png"), head).map_err(|e| e.to_string())?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("name", Json::from("probe_far")),
            ("position", vec3([10_000.0, 0.0, 0.0])),
            ("sprite", Json::obj([("texture", Json::from("probe/huge.png"))])),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sprite")),
            ("name", Json::from("probe_far2")),
            ("position", vec3([-10_000.0, 0.0, 0.0])),
            ("sprite", Json::obj([("texture", Json::from("probe/nowhere.png"))])),
        ]),
    )?;
    let t0 = Instant::now();
    let (_, warn) = centre_probe(m, [500.0, 0.0])?;
    let took = t0.elapsed().as_secs_f64();
    t.check(
        took < 2.0 && !warn.iter().any(|w| w.contains("probe/huge") || w.contains("nowhere")),
        format!("off-screen textures don't hold up or warn ({took:.2} s) {warn:?}"),
    );
    let (_, warn) = centre_probe(m, [10_000.0, 0.0])?;
    t.check(
        warn.iter().any(|w| w.contains("16384x16384")),
        format!("on screen, a huge texture is refused from its header: {warn:?}"),
    );

    // Non-ASCII colour refusal.
    let (bad, body) = m.call_json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("shape2d")),
            (
                "shape2d",
                Json::obj([(
                    "items",
                    Json::arr([Json::obj([
                        (
                            "rect",
                            Json::arr([
                                Json::Num(0.0),
                                Json::Num(0.0),
                                Json::Num(1.0),
                                Json::Num(1.0),
                            ]),
                        ),
                        ("fill", Json::from("#12345\u{00e9}a")),
                    ])]),
                )]),
            ),
        ]),
    )?;
    t.check(
        bad && body.to_string().contains("fill"),
        "a non-ASCII colour is an argument error",
    );

    // Tilemap overflowing region refusal + 65,536-cell edit + undo parity.
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("tilemap")),
            ("name", Json::from("probe_map")),
            (
                "tilemap",
                Json::obj([
                    ("tileset", Json::from("probe/a.png")),
                    ("tile_px", vec2([1.0, 1.0])),
                    ("size", vec2([1024.0, 1024.0])),
                    ("layers", Json::arr([Json::obj([("name", Json::from("g"))])])),
                ]),
            ),
        ]),
    )?;
    let (bad, _) = m.call_json(
        "tilemap_get",
        Json::obj([
            ("name", Json::from("probe_map")),
            ("layer", Json::from("g")),
            (
                "region",
                Json::arr([
                    Json::Num(0.0),
                    Json::Num(0.0),
                    Json::Num(4_294_967_296.0),
                    Json::Num(4_294_967_296.0),
                ]),
            ),
        ]),
    )?;
    t.check(bad, "tilemap_get refuses an overflowing region");
    let before = m
        .json(
            "tilemap_get",
            Json::obj([
                ("name", Json::from("probe_map")),
                ("layer", Json::from("g")),
                (
                    "region",
                    Json::arr([
                        Json::Num(0.0),
                        Json::Num(0.0),
                        Json::Num(64.0),
                        Json::Num(64.0),
                    ]),
                ),
            ]),
        )?
        .get("rows")
        .cloned()
        .unwrap_or(Json::Null);
    let mut cells = Vec::with_capacity(64 * 1024);
    for y in 0..64usize {
        for x in 0..1024usize {
            cells.push(Json::arr([
                Json::Num(x as f64),
                Json::Num(y as f64),
                Json::Num((1 + (x + y) % 3) as f64),
            ]));
        }
    }
    let t0 = Instant::now();
    m.call(
        "tilemap_set",
        Json::obj([
            ("name", Json::from("probe_map")),
            ("layer", Json::from("g")),
            ("cells", Json::Arr(cells)),
        ]),
    )?;
    let set_s = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    let _ = centre_probe(m, [512.0, -32.0])?;
    let frame_s = t0.elapsed().as_secs_f64();
    t.check(
        set_s < 5.0 && frame_s < 5.0,
        format!("65,536-cell tilemap_set {set_s:.2} s, next frame {frame_s:.2} s"),
    );
    m.call("world_undo", empty_obj())?;
    let after = m
        .json(
            "tilemap_get",
            Json::obj([
                ("name", Json::from("probe_map")),
                ("layer", Json::from("g")),
                (
                    "region",
                    Json::arr([
                        Json::Num(0.0),
                        Json::Num(0.0),
                        Json::Num(64.0),
                        Json::Num(64.0),
                    ]),
                ),
            ]),
        )?
        .get("rows")
        .cloned()
        .unwrap_or(Json::Null);
    t.check(after == before, "world_undo restores the cells exactly");

    // Hostile world file refused cleanly on load.
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("shape2d")),
            ("name", Json::from("probe_shape")),
            (
                "shape2d",
                Json::obj([(
                    "items",
                    Json::arr([Json::obj([
                        (
                            "rect",
                            Json::arr([
                                Json::Num(0.0),
                                Json::Num(0.0),
                                Json::Num(1.0),
                                Json::Num(1.0),
                            ]),
                        ),
                        ("fill", Json::from("#123456")),
                    ])]),
                )]),
            ),
        ]),
    )?;
    m.json(
        "world_save",
        Json::obj([("name", Json::from("probe_world")), ("overwrite", Json::Bool(true))]),
    )?;
    if let Ok(entries) = fs::read_dir(worlds.join("probe_world")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "json") {
                if let Ok(txt) = fs::read_to_string(&p) {
                    if txt.contains("#123456") {
                        let _ = fs::write(&p, txt.replace("#123456", "#12345\u{00e9}a"));
                    }
                }
            }
        }
    }
    let (bad, body) = m.call_json(
        "world_load",
        Json::obj([("name", Json::from("probe_world")), ("force", Json::Bool(true))]),
    )?;
    t.check(
        bad,
        format!("loading the edited world fails cleanly: {}", short(&body)),
    );
    let info = m.json("engine_info", empty_obj())?;
    t.check(
        info.to_string().to_ascii_lowercase().contains("specula"),
        "the engine is still running",
    );

    // 100 entities sharing one heavy shape.
    let shared = heavy_shape(None);
    let ops: Vec<Json> = (0..100usize)
        .map(|i| {
            Json::obj([
                ("op", Json::from("spawn")),
                ("shape", Json::from("shape2d")),
                ("name", Json::from(format!("probe_heavy_{i}").as_str())),
                ("position", vec3([i as f64 * 300.0, 2000.0, 0.0])),
                ("shape2d", shared.clone()),
            ])
        })
        .collect();
    let t0 = Instant::now();
    m.call("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
    let batch_s = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    m.json(
        "world_save",
        Json::obj([("name", Json::from("probe_heavy")), ("overwrite", Json::Bool(true))]),
    )?;
    let save_s = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    m.json(
        "world_load",
        Json::obj([("name", Json::from("probe_heavy")), ("force", Json::Bool(true))]),
    )?;
    let load_s = t0.elapsed().as_secs_f64();
    t.check(
        batch_s < 3.0 && save_s < 3.0 && load_s < 3.0,
        format!("100 shared heavy shapes: batch {batch_s:.2} s, save {save_s:.2} s, load {load_s:.2} s"),
    );
    let t0 = Instant::now();
    let p = m.frame(Json::obj([
        ("width", Json::Num(64.0)),
        ("height", Json::Num(64.0)),
        (
            "view_2d",
            Json::obj([
                ("center", vec2([0.0, 2000.0])),
                ("height_m", Json::Num(300.0)),
            ]),
        ),
        ("max_subjects", Json::Num(3.0)),
    ]))?;
    let no_warn = p
        .get("warnings")
        .and_then(Json::as_array)
        .is_none_or(<[Json]>::is_empty);
    t.check(
        t0.elapsed().as_secs_f64() < 5.0 && no_warn,
        format!(
            "after loading, they draw (tessellated on the loader) {:?}",
            p.get("warnings")
        ),
    );

    // Distinct heavy shapes fill the 2,000,000 world budget.
    let mut refused: Option<(u32, Json)> = None;
    for k in 1..40u32 {
        let (bad, body) = m.call_json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("shape2d")),
                ("name", Json::from(format!("probe_d{k}").as_str())),
                ("position", vec3([f64::from(k) * 1000.0, 5000.0, 0.0])),
                ("shape2d", heavy_shape(Some(k))),
            ]),
        )?;
        if bad {
            refused = Some((k, body));
            break;
        }
    }
    let budget_ok = refused.as_ref().is_some_and(|(_, e)| {
        text(e, "error") == Some("limit")
            && text(e, "field") == Some("shape2d")
            && num_u64(e, "limit") == Some(2_000_000)
            && num_u64(e, "value").unwrap_or(0) > 2_000_000
    });
    t.check(
        budget_ok,
        format!(
            "distinct heavy shapes fill the world budget, then a structured refusal: {:?}",
            refused.as_ref().map(|(k, e)| (*k, text(e, "error"), num_u64(e, "value")))
        ),
    );
    let bounds_before = probe_bounds(m)?;
    m.json(
        "world_save",
        Json::obj([("name", Json::from("probe_budget")), ("overwrite", Json::Bool(true))]),
    )?;
    m.json(
        "world_load",
        Json::obj([("name", Json::from("probe_budget")), ("force", Json::Bool(true))]),
    )?;
    let bounds_loaded = probe_bounds(m)?;
    let (bad, body) = m.call_json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("shape2d")),
            ("name", Json::from("probe_late")),
            ("shape2d", heavy_shape(Some(999))),
        ]),
    )?;
    t.check(
        bad && text(&body, "error") == Some("limit"),
        format!("after a reload, the loaded shapes keep their budget: {}", short(&body)),
    );
    m.frame(Json::obj([
        ("width", Json::Num(64.0)),
        ("height", Json::Num(64.0)),
        (
            "view_2d",
            Json::obj([
                ("center", vec2([1000.0, 5000.0])),
                ("height_m", Json::Num(300.0)),
            ]),
        ),
        ("max_subjects", Json::Num(3.0)),
    ]))?;
    let bounds_drawn = probe_bounds(m)?;
    t.check(
        bounds_before == bounds_loaded && bounds_loaded == bounds_drawn,
        "shape bounds are the same saved, loaded, and drawn",
    );
    let (del_err, _) = m.call_json("world_delete", Json::obj([("path", Json::from("/probe_d1"))]))?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("shape2d")),
            ("name", Json::from("probe_late")),
            ("shape2d", heavy_shape(Some(999))),
        ]),
    )?;
    t.check(!del_err, "deleting a shape frees its budget for another");
    Ok(())
}

fn run_adapter(
    t: &mut Tally<'_>,
    exe: &Path,
    adapter: &str,
    out: &Path,
    port: u64,
    assets: &Path,
) -> Result<(), String> {
    let worlds = out.join("worlds");
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = worlds.to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join(format!("engine_{adapter}.log")),
        &[
            "--headless",
            "--lead",
            "two-d-check",
            "--adapter",
            adapter,
            "--assets",
            &assets_s,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
        ],
        out,
    )?;
    let res = {
        let mut m = eng.mcp("two_d_check")?;
        let r = run_adapter_session(t, &mut m, &eng, adapter, out, assets, &worlds);
        m.close();
        r
    };
    let (_, log) = eng.stop()?;
    let errors = ProcEngine::validation_errors(&log);
    t.check(
        errors == Some(0),
        format!("shutdown with {errors:?} validation errors"),
    );
    res
}

fn run_adapter_session(
    t: &mut Tally<'_>,
    m: &mut Mcp,
    eng: &ProcEngine,
    adapter: &str,
    out: &Path,
    assets: &Path,
    worlds: &Path,
) -> Result<(), String> {
    m.hello("two-d-check", "lead", None)?;
    let info = m.json("engine_info", empty_obj())?;
    let gpu = text(&info, "gpu.name").unwrap_or("?");
    let val = if flag(&info, "validation") == Some(true) {
        "on"
    } else {
        "OFF"
    };
    t.cx.say(format!("adapter {adapter}: {gpu} (validation {val})"));
    build_2d(m)?;
    build_3d(m)?;
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/three_d")), ("visible", Json::Bool(false))]),
    )?;

    let view2d = |time_s: f64| {
        Json::obj([
            ("width", Json::Num(1024.0)),
            ("height", Json::Num(576.0)),
            ("max_subjects", Json::Num(100.0)),
            (
                "view_2d",
                Json::obj([("center", vec2([0.0, 0.0])), ("height_m", Json::Num(18.0))]),
            ),
            ("time_s", Json::Num(time_s)),
        ])
    };
    let (img, f) = save_shot(t, m, out, adapter, "2d_t0", view2d(0.0))?;
    let px = |x: f64, y: f64| pixel(&img, ((x + 16.0) * 32.0) as usize, ((9.0 - y) * 32.0) as usize);
    let g = px(-5.3, -5.3);
    t.check(
        i32::from(g[1]) > i32::from(g[0]) + 30 && i32::from(g[1]) > i32::from(g[2]) + 30,
        format!("grass is green {g:?}"),
    );
    let wa = px(8.5, -3.5);
    t.check(
        i32::from(wa[2]) > i32::from(wa[0]) + 60,
        format!("pond is blue {wa:?}"),
    );
    let d = px(-3.97, 0.5);
    t.check(
        i32::from(d[0]) > i32::from(d[2]) + 30,
        format!("the dirt column x=-4 is brown {d:?}"),
    );
    let panel = px(-9.5, 6.0);
    t.check(
        panel[0] < 60 && panel[2] < 70,
        format!("the HUD panel darkens what's under it {panel:?}"),
    );
    let starc = px(-10.9, 7.0);
    t.check(
        starc[0] > 200 && starc[1] > 150 && starc[2] < 120,
        format!("the star is gold {starc:?}"),
    );
    let subjects = f
        .get("subjects")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let find_name = |name: &str| subjects.iter().find(|s| text(s, "name") == Some(name));
    t.check(
        ["map", "hero", "villager", "twin", "hud"]
            .into_iter()
            .all(|n| find_name(n).is_some_and(|s| flag(s, "on_screen") == Some(true))),
        "2D subjects are on screen",
    );
    let hero_rect = find_name("hero")
        .and_then(|s| s.get("screen"))
        .and_then(read_rect);
    t.check(
        hero_rect.is_some_and(|r| (r[2] - 48.0).abs() <= 2.0 && (r[3] - 48.0).abs() <= 2.0),
        format!("hero's rect is 1.5 m = 48 px: {hero_rect:?}"),
    );

    let (img2, _) = save_shot(t, m, out, adapter, "2d_t45", view2d(0.45))?;
    let mut moved = 0usize;
    for y in (9 * 32 - 48)..(9 * 32) {
        for x in (512 - 24)..(512 + 24) {
            if pixel(&img, x, y) != pixel(&img2, x, y) {
                moved += 1;
            }
        }
    }
    t.check(moved > 20, format!("the hero's walk frame changes ({moved} px)"));
    let pond_changed = pixel(&img, ((8.5 + 16.0) * 32.0) as usize, ((9.0 + 3.5) * 32.0) as usize)
        != pixel(&img2, ((8.5 + 16.0) * 32.0) as usize, ((9.0 + 3.5) * 32.0) as usize)
        || (4..12usize).any(|x| {
            let sx = (x + 16) * 32 + 3;
            let sy = ((9.0 + 3.5) * 32.0) as usize + 5;
            pixel(&img, sx, sy) != pixel(&img2, sx, sy)
        });
    t.check(pond_changed, "the pond animates");

    // Edit: stone wall across row 12 (y = -3.5), then read back.
    let wall_cells: Vec<Json> = (0..12usize)
        .map(|x| Json::arr([Json::Num(x as f64), Json::Num(12.0), Json::Num(5.0)]))
        .collect();
    let r = m.json(
        "tilemap_set",
        Json::obj([
            ("path", Json::from("/two_d/map")),
            ("layer", Json::from("ground")),
            ("cells", Json::Arr(wall_cells)),
        ]),
    )?;
    let ver = num_u64(&r, "version").unwrap_or(0);
    t.check(ver >= 2, format!("tilemap_set made version {ver}"));
    let got = m.json(
        "tilemap_get",
        Json::obj([
            ("path", Json::from("/two_d/map")),
            ("layer", Json::from("ground")),
            (
                "region",
                Json::arr([
                    Json::Num(0.0),
                    Json::Num(12.0),
                    Json::Num(14.0),
                    Json::Num(1.0),
                ]),
            ),
        ]),
    )?;
    let rows: Vec<&str> = got
        .get("rows")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    t.check(
        rows == ["5*12,2,1"],
        format!("tilemap_get reads the wall back: {rows:?}"),
    );
    let (img3, _) = save_shot(t, m, out, adapter, "2d_edited", view2d(0.0))?;
    let wall = pixel(
        &img3,
        ((-10.0 + 16.0) * 32.0) as usize + 8,
        ((9.0 + 3.5) * 32.0) as usize + 4,
    );
    t.check(
        wall[0].abs_diff(wall[2]) < 30 && wall[0] > 60,
        format!("the wall is grey {wall:?}"),
    );
    let listing = m
        .json(
            "world_query",
            Json::obj([
                ("path_prefix", Json::from("/two_d/map")),
                ("fields", Json::arr([Json::from("tilemap")])),
            ]),
        )?
        .to_string();
    t.check(
        !listing.contains("rows") && listing.len() < 2000,
        "listings stay bounded (no cells)",
    );

    // 3D scene.
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/two_d")), ("visible", Json::Bool(false))]),
    )?;
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/three_d")), ("visible", Json::Bool(true))]),
    )?;
    m.call(
        "world_env",
        Json::obj([
            ("sun_direction", vec3([-0.5, 0.8, 0.4])),
            ("tonemap", Json::Bool(true)),
            ("sky", Json::obj([("enabled", Json::Bool(true))])),
            ("shadow", Json::obj([("enabled", Json::Bool(true))])),
            (
                "fog",
                Json::obj([("enabled", Json::Bool(true)), ("density", Json::Num(0.01))]),
            ),
        ]),
    )?;
    let (_, f4) = save_shot(
        t,
        m,
        out,
        adapter,
        "3d_persp",
        Json::obj([
            ("width", Json::Num(1024.0)),
            ("height", Json::Num(576.0)),
            ("max_subjects", Json::Num(100.0)),
            ("eye", vec3([212.0, 8.0, 16.0])),
            ("target", vec3([200.0, 1.5, 0.0])),
            ("time_s", Json::Num(0.0)),
        ]),
    )?;
    let trees: Vec<&Json> = f4
        .get("subjects")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|s| {
                    text(s, "name").is_some_and(|n| n.starts_with("tree_"))
                        && flag(s, "on_screen") == Some(true)
                })
                .collect()
        })
        .unwrap_or_default();
    t.check(trees.len() >= 8, format!("{} trees on screen", trees.len()));
    t.check(
        trees
            .iter()
            .all(|s| text(s, "two_d.billboard") == Some("cylindrical")),
        "tree subjects say cylindrical",
    );
    let (_, f5) = save_shot(
        t,
        m,
        out,
        adapter,
        "3d_ortho",
        Json::obj([
            ("width", Json::Num(1024.0)),
            ("height", Json::Num(576.0)),
            ("max_subjects", Json::Num(100.0)),
            ("eye", vec3([215.0, 12.0, 15.0])),
            ("target", vec3([200.0, 0.0, 0.0])),
            ("ortho", Json::obj([("height_m", Json::Num(22.0))])),
            ("time_s", Json::Num(0.0)),
        ]),
    )?;
    let widths: Vec<f64> = f5
        .get("subjects")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|s| text(s, "name").is_some_and(|n| n.starts_with("tree_")))
                .filter_map(|s| s.get("screen").and_then(read_rect).map(|r| r[2]))
                .collect()
        })
        .unwrap_or_default();
    t.check(
        !widths.is_empty() && widths.iter().all(|&w| (70.0..=90.0).contains(&w)),
        format!("billboard subject rects are the drawn card: widths {widths:?}"),
    );
    let perf = m.json("perf_frame", empty_obj())?;
    fs::write(out.join(format!("{adapter}_perf.json")), perf.to_string())
        .map_err(|e| e.to_string())?;

    // Persistence: 2D scene saved, loaded, and renders identically.
    m.call(
        "world_env",
        Json::obj([
            ("fog", Json::obj([("enabled", Json::Bool(false))])),
            ("shadow", Json::obj([("enabled", Json::Bool(false))])),
        ]),
    )?;
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/two_d")), ("visible", Json::Bool(true))]),
    )?;
    m.call(
        "world_set",
        Json::obj([("path", Json::from("/three_d")), ("visible", Json::Bool(false))]),
    )?;
    let (img_saved, _) = save_shot(t, m, out, adapter, "2d_saved", view2d(0.0))?;
    let before = m.json("world_hash", empty_obj())?;
    m.json(
        "world_save",
        Json::obj([("name", Json::from("two_d_check")), ("overwrite", Json::Bool(true))]),
    )?;
    m.json(
        "world_load",
        Json::obj([("name", Json::from("two_d_check")), ("force", Json::Bool(true))]),
    )?;
    let after = m.json("world_hash", empty_obj())?;
    let hb = text(&before, "state_hash");
    let ha = text(&after, "state_hash");
    t.check(
        hb.is_some() && hb == ha,
        format!("the state hash survives save + load ({hb:?} / {ha:?})"),
    );
    let (img5, _) = save_shot(t, m, out, adapter, "2d_reloaded", view2d(0.0))?;
    let mut diff = 0usize;
    let mut k = 0usize;
    while k + 3 <= img5.rgba.len() && k + 3 <= img_saved.rgba.len() {
        if img_saved.rgba[k..k + 3] != img5.rgba[k..k + 3] {
            diff += 1;
        }
        k += 4 * 97;
    }
    t.check(
        diff == 0,
        format!("the reloaded 2D world renders the same ({diff} sampled pixels differ)"),
    );

    probes(t, m, eng, assets, worlds)
}

pub fn two_d_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let assets = out.join("assets");
    gen_tileset(&assets.join("tiles").join("tileset.png"))?;
    gen_hero(&assets.join("sprites").join("hero.png"))?;
    gen_tree(&assets.join("sprites").join("tree.png"))?;
    gen_spark(&assets.join("sprites").join("spark.png"))?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    for adapter in ["discrete", "integrated"] {
        run_adapter(&mut t, &exe, adapter, &out, port, &assets)?;
    }
    t.finish("2D tilemap/sprites/shapes, 3D billboards/decals, persistence and probes verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_png_roundtrips_with_colour_independent_length() {
        let a = png_stored_rgba8(2, 2, &[255, 255, 255, 255].repeat(4));
        let b = png_stored_rgba8(2, 2, &[255, 0, 255, 255].repeat(4));
        assert_eq!(a.len(), b.len());
        let da = png::decode(&a).expect("decode stored png a");
        let db = png::decode(&b).expect("decode stored png b");
        assert_eq!((da.width, da.height), (2, 2));
        assert_eq!(pixel(&da, 0, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&db, 1, 1), [255, 0, 255, 255]);
    }

    #[test]
    fn rows_2d_and_star_dimensions_match_spec() {
        let (ground, details, canopy) = rows_2d();
        assert_eq!(ground.len(), 18);
        assert_eq!(details.len(), 18);
        assert_eq!(canopy.len(), 18);
        assert_eq!(ground[0].split(',').count(), 32);
        // Pond tile at (20, 10) is "3", shore at (19, 9) is "9".
        assert_eq!(ground[10].split(',').nth(20), Some("3"));
        assert_eq!(ground[9].split(',').nth(19), Some("9"));
        let s = star(4.6, -1.5, 1.1, 0.45);
        assert_eq!(s.as_array().map(<[Json]>::len), Some(10));
    }

    #[test]
    fn noise_and_shade_are_deterministic_and_bounded() {
        assert_eq!(noise(3, 5, 1), noise(3, 5, 1));
        assert_eq!(shade([200, 100, 50], 2.0), [255, 200, 100, 255]);
        assert_eq!(shade([200, 100, 50], 0.0), [0, 0, 0, 255]);
    }
}
