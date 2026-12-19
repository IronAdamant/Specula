//! `fidelity_t3_check`: the Fidelity track's T3 contact sheet (M4), ported from
//! `scripts/fidelity_t3.py`.
//!
//! Rebuilds the asset studio's stage in a headless engine's world and renders the five benchmark
//! subjects at T0, T1 and T3 through the studio's own shot set (`close_up`, `gameplay`,
//! `worst_light`), plus T3's indirect GI view and per-subject iGPU A/B budget lines.
//!
//! Unlike the Python script's default of writing into tracked `docs/fidelity/`, this native port
//! generates decal/particle textures into `cx.out/t3_assets/fx` and writes `benchmark_t3_m4.png`,
//! `benchmark_t3_m4.json`, and `t3_summary.json` inside `cx.out` (never modifying tracked files).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const SUBJECTS: &[&str] = &["runestone", "barrel", "lantern", "tree", "skeleton_warrior"];
const TIERS: &[&str] = &["t0", "t1", "t3"];
const SHOTS: &[&str] = &["close_up", "gameplay", "worst_light"];
const TIME_S: f64 = 6.0;
const TILE: usize = 184;
const CLOSE_PX: u32 = 368;
const FIT_FOV: f64 = 30.0;
const FIT_AZ: f64 = 35.0;
const FIT_EL: f64 = 20.0;
const FIT_MARGIN: f64 = 1.08;
const CROP_CLASSES: &[u32] = &[32, 64, 96, 128, 192, 256, 384, 512];
const GPU_REPEATS: usize = 3;
const GPU_ROUNDS: usize = 8;
const ADAPTER: &str = "integrated";

#[derive(Clone, Debug, PartialEq)]
struct Cam {
    eye: [f64; 3],
    target: [f64; 3],
    fov_y_deg: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct GameCam {
    pitch: f64,
    yaw: f64,
    distance: f64,
    fov: f64,
    viewport: [u32; 2],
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

fn json_vec3(v: Option<&Json>) -> Option<[f64; 3]> {
    let a = v?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

fn rel(p: &Path) -> String {
    let repo = std::fs::canonicalize(root()).unwrap_or_else(|_| root());
    let full = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    match full.strip_prefix(&repo) {
        Ok(r) => r.to_string_lossy().replace('\\', "/"),
        Err(_) => format!(
            "<out>/{}",
            p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ),
    }
}

fn encode_rgba_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let bytes = png::encode_rgba8(w, h, rgba, Level::Best);
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn decode_png_rgba(path: &Path) -> Result<png::Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    png::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

// --- 5x7 bitmap font for the sheet's labels -------------------------------------------------------

fn glyph(ch: char) -> &'static str {
    let key = if ch == 'x' { 'x' } else { ch.to_ascii_uppercase() };
    match key {
        'A' => "01110 10001 10001 11111 10001 10001 10001",
        'B' => "11110 10001 10001 11110 10001 10001 11110",
        'C' => "01110 10001 10000 10000 10000 10001 01110",
        'D' => "11110 10001 10001 10001 10001 10001 11110",
        'E' => "11111 10000 10000 11110 10000 10000 11111",
        'F' => "11111 10000 10000 11110 10000 10000 10000",
        'G' => "01110 10001 10000 10111 10001 10001 01111",
        'H' => "10001 10001 10001 11111 10001 10001 10001",
        'I' => "01110 00100 00100 00100 00100 00100 01110",
        'J' => "00111 00010 00010 00010 00010 10010 01100",
        'K' => "10001 10010 10100 11000 10100 10010 10001",
        'L' => "10000 10000 10000 10000 10000 10000 11111",
        'M' => "10001 11011 10101 10101 10001 10001 10001",
        'N' => "10001 11001 10101 10011 10001 10001 10001",
        'O' => "01110 10001 10001 10001 10001 10001 01110",
        'P' => "11110 10001 10001 11110 10000 10000 10000",
        'Q' => "01110 10001 10001 10001 10101 10010 01101",
        'R' => "11110 10001 10001 11110 10100 10010 10001",
        'S' => "01111 10000 10000 01110 00001 00001 11110",
        'T' => "11111 00100 00100 00100 00100 00100 00100",
        'U' => "10001 10001 10001 10001 10001 10001 01110",
        'V' => "10001 10001 10001 10001 10001 01010 00100",
        'W' => "10001 10001 10001 10101 10101 10101 01010",
        'X' => "10001 10001 01010 00100 01010 10001 10001",
        'Y' => "10001 10001 01010 00100 00100 00100 00100",
        'Z' => "11111 00001 00010 00100 01000 10000 11111",
        '0' => "01110 10001 10011 10101 11001 10001 01110",
        '1' => "00100 01100 00100 00100 00100 00100 01110",
        '2' => "01110 10001 00001 00010 00100 01000 11111",
        '3' => "11111 00010 00100 00010 00001 10001 01110",
        '4' => "00010 00110 01010 10010 11111 00010 00010",
        '5' => "11111 10000 11110 00001 00001 10001 01110",
        '6' => "00110 01000 10000 11110 10001 10001 01110",
        '7' => "11111 00001 00010 00100 01000 01000 01000",
        '8' => "01110 10001 10001 01110 10001 10001 01110",
        '9' => "01110 10001 10001 01111 00001 00010 01100",
        '.' => "00000 00000 00000 00000 00000 01100 01100",
        ',' => "00000 00000 00000 00000 01100 00100 01000",
        ':' => "00000 01100 01100 00000 01100 01100 00000",
        '/' => "00001 00010 00010 00100 01000 01000 10000",
        '(' => "00010 00100 01000 01000 01000 00100 00010",
        ')' => "01000 00100 00010 00010 00010 00100 01000",
        '+' => "00000 00100 00100 11111 00100 00100 00000",
        '-' => "00000 00000 00000 11111 00000 00000 00000",
        '%' => "11000 11001 00010 00100 01000 10011 00011",
        '_' => "00000 00000 00000 00000 00000 00000 11111",
        '=' => "00000 00000 11111 00000 11111 00000 00000",
        '\'' => "00100 00100 01000 00000 00000 00000 00000",
        '~' => "00000 00000 01000 10101 00010 00000 00000",
        ';' => "00000 01100 01100 00000 01100 00100 01000",
        'x' => "00000 00000 10001 01010 00100 01010 10001",
        _ => "00000 00000 00000 00000 00000 00000 00000",
    }
}

fn draw_text(img: &mut [u8], w: usize, x0: usize, y0: usize, label: &str, color: [u8; 3]) {
    let h = img.len() / (w * 4);
    let mut x = x0;
    for ch in label.chars() {
        for (gy, row) in glyph(ch).split(' ').enumerate() {
            for (gx, bit) in row.bytes().enumerate() {
                if bit == b'1' {
                    let px = x + gx;
                    let py = y0 + gy;
                    if px < w && py < h {
                        let k = (py * w + px) * 4;
                        img[k..k + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
                    }
                }
            }
        }
        x += 6;
    }
}

fn blit_nn(
    dst: &mut [u8],
    dw_total: usize,
    x0: usize,
    y0: usize,
    src: &png::Image,
    dw: usize,
    dh: usize,
) {
    let sw = src.width as usize;
    let sh = src.height as usize;
    for y in 0..dh {
        let sy = y * sh / dh;
        let srow = sy * sw;
        let drow = (y0 + y) * dw_total + x0;
        for x in 0..dw {
            let sx = x * sw / dw;
            let s = (srow + sx) * 4;
            let d = (drow + x) * 4;
            dst[d..d + 3].copy_from_slice(&src.rgba[s..s + 3]);
            dst[d + 3] = 255;
        }
    }
}

// --- Decal and particle textures (deterministic, generated inside cx.out/t3_assets/fx) -----------

fn fx_hash(ix: i32, iy: i32, seed: i32) -> f64 {
    let mut h = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        .wrapping_add((seed as u32).wrapping_mul(2_147_483_647));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0x00FF_FFFF) as f64 / (0x0100_0000 as f64)
}

fn vnoise(x: f64, y: f64, seed: i32) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - f64::from(ix);
    let fy = y - f64::from(iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = fx_hash(ix, iy, seed);
    let b = fx_hash(ix + 1, iy, seed);
    let c = fx_hash(ix, iy + 1, seed);
    let d = fx_hash(ix + 1, iy + 1, seed);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

fn fbm(mut x: f64, mut y: f64, seed: i32, octaves: i32) -> f64 {
    let mut v = 0.0;
    let mut amp = 1.0;
    let mut tot = 0.0;
    for o in 0..octaves {
        v += vnoise(x, y, seed + o * 17) * amp;
        tot += amp;
        x *= 2.0;
        y *= 2.0;
        amp *= 0.5;
    }
    v / tot
}

fn smooth(e0: f64, e1: f64, v: f64) -> f64 {
    let t = ((v - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn to_u8(c: f64) -> u8 {
    (c * 255.0).round().clamp(0.0, 255.0) as u8
}

fn write_fx_tex(dest: &Path, name: &str, size: u32, f: impl Fn(f64, f64) -> [f64; 4]) -> Result<(), String> {
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    let inv = 1.0 / f64::from(size);
    for y in 0..size {
        for x in 0..size {
            let c = f(f64::from(x) * inv, f64::from(y) * inv);
            px.extend_from_slice(&[to_u8(c[0]), to_u8(c[1]), to_u8(c[2]), to_u8(c[3])]);
        }
    }
    encode_rgba_png(&dest.join(name), size, size, &px)
}

fn make_fx(dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    write_fx_tex(dest, "moss_patch.png", 128, |u, v| {
        let r = (u - 0.5).hypot(v - 0.5) * 2.0;
        let f = fbm(u * 6.0, v * 6.0, 7, 4);
        let lump = fbm(u * 18.0, v * 18.0, 9, 3);
        let a = smooth(0.42, 0.52, f * 0.75 + (1.0 - r) * 0.45 - 0.05) * (0.75 + 0.25 * lump);
        let g = 0.72 + 0.28 * lump;
        [g, g, g, a]
    })?;
    write_fx_tex(dest, "lichen.png", 128, |u, v| {
        let mut a = 0.0_f64;
        for i in 0..9 {
            let cx = 0.15 + 0.7 * fx_hash(i, 1, 3);
            let cy = 0.15 + 0.7 * fx_hash(i, 2, 3);
            let rad = 0.06 + 0.08 * fx_hash(i, 3, 3);
            let d = (u - cx).hypot(v - cy) / rad;
            let ring = smooth(1.0, 0.85, d) * (0.55 + 0.45 * smooth(0.4, 0.9, d));
            a = a.max(ring * (0.7 + 0.3 * fbm(u * 30.0, v * 30.0, 5, 2)));
        }
        let g = 0.85 + 0.15 * fbm(u * 20.0, v * 20.0, 4, 2);
        [g, g, g * 0.92, a]
    })?;
    write_fx_tex(dest, "grime.png", 128, |u, v| {
        let streak = fbm(u * 14.0, v * 2.5, 11, 3);
        let h = v + (streak - 0.5) * 0.35;
        let a = smooth(0.35, 1.0, h) * (0.55 + 0.45 * fbm(u * 8.0, v * 8.0, 12, 3));
        [0.22, 0.19, 0.16, (a * 1.2).min(0.95)]
    })?;
    write_fx_tex(dest, "stain.png", 128, |u, v| {
        let r = (u - 0.5).hypot(v - 0.5) * 2.0;
        let f = fbm(u * 5.0, v * 5.0, 21, 4);
        let a = smooth(0.0, 0.45, (1.0 - r) * 0.7 + f * 0.3 - 0.15) * 0.75;
        [0.34, 0.32, 0.28, a]
    })?;
    write_fx_tex(dest, "scuffs.png", 128, |u, v| {
        let mut a = 0.0_f64;
        for i in 0..14 {
            let y0 = fx_hash(i, 7, 5);
            let x0 = fx_hash(i, 8, 5);
            let ln = 0.15 + 0.3 * fx_hash(i, 9, 5);
            let slope = (fx_hash(i, 10, 5) - 0.5) * 0.3;
            if u >= x0 && u <= x0 + ln {
                let d = (v - (y0 + (u - x0) * slope)).abs();
                let edge = smooth(0.0, 0.05, (u - x0).min(x0 + ln - u));
                a = a.max(smooth(0.012, 0.0, d) * edge * 0.9);
            }
        }
        [1.0, 1.0, 1.0, a]
    })?;
    write_fx_tex(dest, "leaf.png", 64, |u, v| {
        let x = (u - 0.5) * 2.0;
        let y = (v - 0.5) * 2.0;
        let half = if y.abs() < 1.0 {
            0.55 * (1.0 - y * y).powf(0.8)
        } else {
            0.0
        };
        let a = if half > 0.0 {
            smooth(half, half - 0.06, x.abs())
        } else {
            0.0
        };
        let rib = if x.abs() < 0.04 { 0.8 } else { 1.0 };
        [rib, rib, rib, a]
    })
}

// --- The studio's cameras (ported from crates/specula/src/studio.rs) ------------------------------

fn v_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn v_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn v_mul(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

fn dir_of(az: f64, el: f64) -> [f64; 3] {
    let a = az.to_radians();
    let e = el.to_radians();
    [e.cos() * a.sin(), e.sin(), e.cos() * a.cos()]
}

fn fit(lo: [f64; 3], hi: [f64; 3], az: f64, el: f64, fov: f64, aspect: f64, margin: f64) -> Cam {
    let centre = v_mul(v_add(lo, hi), 0.5);
    let d = dir_of(az, el);
    let fwd = v_mul(d, -1.0);
    let c = cross(fwd, [0.0, 1.0, 0.0]);
    let right = if dot(c, c).sqrt() < 1e-3 {
        [1.0, 0.0, 0.0]
    } else {
        norm(c)
    };
    let up = norm(cross(right, fwd));
    let (mut ex, mut ey, mut ez) = (0.0_f64, 0.0_f64, 0.0_f64);
    for i in 0..8 {
        let p = [
            if i & 1 != 0 { hi[0] } else { lo[0] },
            if i & 2 != 0 { hi[1] } else { lo[1] },
            if i & 4 != 0 { hi[2] } else { lo[2] },
        ];
        let q = v_sub(p, centre);
        ex = ex.max(dot(q, right).abs());
        ey = ey.max(dot(q, up).abs());
        ez = ez.max(dot(q, d));
    }
    let tv = (fov.to_radians() * 0.5).tan();
    let th = tv * aspect.max(0.05);
    let dist = (ex / th).max(ey / tv).max(0.05) * margin + ez;
    Cam {
        eye: v_add(centre, v_mul(d, dist)),
        target: centre,
        fov_y_deg: fov,
    }
}

fn game_shot(lo: [f64; 3], hi: [f64; 3], cam: &GameCam) -> (Cam, u32, f64) {
    let vh = f64::from(cam.viewport[1]);
    let centre = v_mul(v_add(lo, hi), 0.5);
    let span = v_sub(hi, lo);
    let radius = (dot(span, span).sqrt() * 0.5).max(0.05);
    let eye = v_add(centre, v_mul(dir_of(cam.yaw, cam.pitch), cam.distance));
    let px = (radius / (cam.distance * (cam.fov.to_radians() * 0.5).tan()) * vh).min(vh * 8.0);
    let want = (px * 1.3).ceil() as u32 + 10;
    let last = *CROP_CLASSES.last().unwrap_or(&512);
    if want >= cam.viewport[1] {
        let crop = cam.viewport[1].min(last);
        return (
            Cam {
                eye,
                target: centre,
                fov_y_deg: cam.fov,
            },
            crop,
            vh / f64::from(crop),
        );
    }
    let crop = CROP_CLASSES
        .iter()
        .copied()
        .find(|&c| c >= want)
        .unwrap_or(last)
        .min(cam.viewport[1]);
    let fov = 2.0
        * ((cam.fov.to_radians() * 0.5).tan() * f64::from(crop) / vh)
            .atan()
            .to_degrees();
    (
        Cam {
            eye,
            target: centre,
            fov_y_deg: fov,
        },
        crop,
        1.0,
    )
}

fn rig_env(rig: &Json, cam: &Cam) -> Json {
    let d = v_sub(cam.eye, cam.target);
    let yaw = d[0].atan2(d[2]).to_degrees();
    let az = (yaw + rig.get("key_azimuth_deg").and_then(Json::as_f64).unwrap_or(0.0)).to_radians();
    let el = rig
        .get("key_elevation_deg")
        .and_then(Json::as_f64)
        .unwrap_or(0.0)
        .to_radians();
    let reach = dot(d, d).sqrt() * 2.0 + 8.0;
    Json::obj([
        (
            "sun_direction",
            num_arr(&[el.cos() * az.sin(), el.sin(), el.cos() * az.cos()]),
        ),
        (
            "sun_color",
            rig.get("key_color").cloned().unwrap_or(Json::Null),
        ),
        (
            "sun_intensity",
            rig.get("key_intensity").cloned().unwrap_or(Json::Num(1.0)),
        ),
        (
            "ambient_color",
            rig.get("ambient_color").cloned().unwrap_or(Json::Null),
        ),
        (
            "ambient_intensity",
            rig.get("ambient_intensity")
                .cloned()
                .unwrap_or(Json::Num(0.2)),
        ),
        (
            "exposure",
            rig.get("exposure").cloned().unwrap_or(Json::Num(1.0)),
        ),
        ("tonemap", Json::Bool(true)),
        (
            "background",
            rig.get("background").cloned().unwrap_or(Json::Null),
        ),
        (
            "shadow",
            Json::obj([
                (
                    "enabled",
                    rig.get("shadows").cloned().unwrap_or(Json::Bool(true)),
                ),
                ("resolution", Json::Num(2048.0)),
                ("cascades", Json::Num(1.0)),
                ("distance", Json::Num(reach)),
                ("softness", Json::Num(1.5)),
                ("bias", Json::Num(1.0)),
            ]),
        ),
        (
            "bloom",
            Json::obj([
                (
                    "enabled",
                    rig.get("bloom").cloned().unwrap_or(Json::Bool(false)),
                ),
                ("threshold", Json::Num(1.0)),
                ("intensity", Json::Num(0.6)),
            ]),
        ),
        ("fxaa", Json::Bool(true)),
    ])
}

/// Parses `"pitch 42 deg, yaw 0 deg, 14 m, fov 45 deg, 1280x720"`.
fn parse_gameplay_shot(s: &str) -> Result<GameCam, String> {
    let err = || format!("unexpected studio_stage gameplay shot format: '{s}'");
    fn after<'a>(src: &'a str, prefix: &str, s: &str) -> Result<&'a str, String> {
        src.split_once(prefix)
            .map(|(_, r)| r.trim_start())
            .ok_or_else(|| format!("unexpected studio_stage gameplay shot format: '{s}'"))
    }
    fn take_num<'a>(src: &'a str, s: &str) -> Result<(f64, &'a str), String> {
        let end = src
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap_or(src.len());
        let n: f64 = src[..end]
            .parse()
            .map_err(|_| format!("unexpected studio_stage gameplay shot format: '{s}'"))?;
        Ok((n, &src[end..]))
    }
    let (pitch, rest) = take_num(after(s, "pitch ", s)?, s)?;
    let (yaw, rest) = take_num(after(rest, "yaw ", s)?, s)?;
    let rest = after(rest, "deg,", s)?;
    let (distance, rest) = take_num(rest, s)?;
    let (fov, rest) = take_num(after(rest, "fov ", s)?, s)?;
    let dims = after(rest, "deg,", s)?;
    let (vw_s, vh_s) = dims.split_once('x').ok_or_else(err)?;
    let vw: u32 = vw_s.trim().parse().map_err(|_| err())?;
    let vh_end = vh_s
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(vh_s.len());
    let vh: u32 = vh_s[..vh_end].parse().map_err(|_| err())?;
    Ok(GameCam {
        pitch,
        yaw,
        distance,
        fov,
        viewport: [vw, vh],
    })
}

fn image_delta(a: &Path, b: &Path) -> Result<Option<Json>, String> {
    let ia = decode_png_rgba(a)?;
    let ib = decode_png_rgba(b)?;
    if (ia.width, ia.height) != (ib.width, ib.height) {
        return Ok(None);
    }
    let n = (ia.width as usize) * (ia.height as usize);
    let mut changed = 0usize;
    let mut total = 0.0_f64;
    let mut peak = 0.0_f64;
    for i in 0..n {
        let k = i * 4;
        let la = 0.2126 * f64::from(ia.rgba[k])
            + 0.7152 * f64::from(ia.rgba[k + 1])
            + 0.0722 * f64::from(ia.rgba[k + 2]);
        let lb = 0.2126 * f64::from(ib.rgba[k])
            + 0.7152 * f64::from(ib.rgba[k + 1])
            + 0.0722 * f64::from(ib.rgba[k + 2]);
        let d = la - lb;
        total += d;
        peak = peak.max(d.abs());
        if d.abs() > 4.0 {
            changed += 1;
        }
    }
    Ok(Some(Json::obj([
        ("changed_share", Json::Num(round_n(changed as f64 / n as f64, 4))),
        ("mean_luma_delta", Json::Num(round_n(total / n as f64, 2))),
        ("max_luma_delta", Json::Num(round_n(peak, 1))),
        ("pixels", Json::Num(n as f64)),
    ])))
}

fn scrub(v: &Json) -> Json {
    match v {
        Json::Obj(pairs) => Json::Obj(
            pairs
                .iter()
                .map(|(k, x)| (k.clone(), scrub(x)))
                .collect(),
        ),
        Json::Arr(items) => Json::Arr(items.iter().map(scrub).collect()),
        Json::Str(s)
            if (s.contains(":\\") || s.contains(":/") || s.starts_with('/'))
                && !s.starts_with("/stage") =>
        {
            let name = s.replace('\\', "/");
            let base = name.rsplit('/').next().unwrap_or(s);
            Json::Str(format!("<out>/{base}"))
        }
        other => other.clone(),
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("{n} {word}")
    } else {
        format!("{n} {word}S")
    }
}

fn fmt_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(windows)]
fn other_engines() -> usize {
    let mut n = 0usize;
    for image in ["specula.exe", "sepulcra.exe"] {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {image}"), "/FO", "CSV", "/NH"])
            .output();
        if let Ok(o) = out {
            let text = String::from_utf8_lossy(&o.stdout);
            n += text.lines().filter(|l| l.starts_with('"')).count();
        }
    }
    n.saturating_sub(1)
}

#[cfg(not(windows))]
fn other_engines() -> usize {
    0
}

fn wait_bake(m: &mut Mcp, timeout: Duration) -> Result<(Json, f64), String> {
    let start = Instant::now();
    loop {
        let info = m.json("gi_info", empty_obj())?;
        if info.get("job").is_none_or(|j| matches!(j, Json::Null)) {
            let loading = info
                .get("volumes")
                .and_then(Json::as_array)
                .and_then(|arr| arr.iter().find(|v| text(v, "name") == Some("stage")))
                .and_then(|v| text(v, "status"))
                == Some("loading");
            if loading && start.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            return Ok((info, start.elapsed().as_secs_f64()));
        }
        if start.elapsed() > timeout {
            return Err(format!("bake did not finish: {:?}", info.get("job")));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wait_pipelines(m: &mut Mcp, timeout: Duration) -> Result<(), String> {
    let start = Instant::now();
    while at(&m.json("gi_info", empty_obj())?, "runtime.pipelines_ready").and_then(Json::as_bool)
        != Some(true)
    {
        if start.elapsed() > timeout {
            return Err("GI pipelines never became ready".to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

struct RunCtx<'m> {
    m: &'m mut Mcp,
    caps: PathBuf,
}

impl<'m> RunCtx<'m> {
    fn frame(
        &mut self,
        label: &str,
        cam: &Cam,
        w: u32,
        h: u32,
        gi: Option<&str>,
    ) -> Result<(PathBuf, Json), String> {
        let mut fov = cam.fov_y_deg;
        let (mut rw, mut rh) = (w, h);
        if fov < 10.0 {
            let t = (fov.to_radians() * 0.5).tan() / f64::from(h);
            let mut side = (5.0_f64.to_radians().tan() / t).ceil() as u32;
            if !side.wrapping_sub(w).is_multiple_of(2) {
                side += 1;
            }
            fov = 2.0 * (t * f64::from(side)).atan().to_degrees();
            rw = side;
            rh = side;
        }
        let mut pairs = vec![
            ("width", Json::Num(f64::from(rw))),
            ("height", Json::Num(f64::from(rh))),
            ("eye", num_arr(&cam.eye)),
            ("target", num_arr(&cam.target)),
            ("fov_y_deg", Json::Num(fov)),
            ("time_s", Json::Num(TIME_S)),
            ("max_subjects", Json::Num(8.0)),
        ];
        if let Some(g) = gi {
            pairs.push(("gi", Json::from(g)));
        }
        let (png_bytes, mut packet) = self.m.frame_bytes(Json::obj(pairs))?;
        let path = self.caps.join(format!("{label}.png"));
        std::fs::write(&path, &png_bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if (rw, rh) != (w, h) {
            let img = png::decode(&png_bytes).map_err(|e| format!("{label}: {e}"))?;
            let (sw, sh) = (img.width as usize, img.height as usize);
            let x0 = (sw - w as usize) / 2;
            let y0 = (sh - h as usize) / 2;
            let mut crop = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                let start = ((y0 + y) * sw + x0) * 4;
                crop.extend_from_slice(&img.rgba[start..start + (w as usize) * 4]);
            }
            let full_path = self.caps.join(format!("{label}_full.png"));
            std::fs::write(&full_path, &png_bytes)
                .map_err(|e| format!("{}: {e}", full_path.display()))?;
            encode_rgba_png(&path, w, h, &crop)?;
            packet.set(
                "t3_crop",
                Json::obj([
                    ("rendered", num_arr(&[f64::from(img.width), f64::from(img.height)])),
                    ("fov_y_deg", Json::Num(round_n(fov, 4))),
                    ("kept_centre", num_arr(&[f64::from(w), f64::from(h)])),
                ]),
            );
        }
        let json_path = self.caps.join(format!("{label}.json"));
        std::fs::write(&json_path, packet.to_pretty())
            .map_err(|e| format!("{}: {e}", json_path.display()))?;
        Ok((path, packet))
    }

    fn gpu_frames(
        &mut self,
        cam: &Cam,
        w: u32,
        h: u32,
        n: usize,
        into: &mut BTreeMap<String, Vec<f64>>,
    ) -> Result<(), String> {
        for i in 0..=n {
            self.m.call(
                "sight_frame",
                Json::obj([
                    ("width", Json::Num(f64::from(w))),
                    ("height", Json::Num(f64::from(h))),
                    ("eye", num_arr(&cam.eye)),
                    ("target", num_arr(&cam.target)),
                    ("fov_y_deg", Json::Num(cam.fov_y_deg)),
                    ("time_s", Json::Num(TIME_S)),
                    ("ids", Json::Bool(false)),
                    ("max_subjects", Json::Num(1.0)),
                ]),
            )?;
            let pf = self.m.json(
                "perf_frame",
                Json::obj([("response_format", Json::from("detailed"))]),
            )?;
            let Some(g) = at(&pf, "offscreen.gpu") else {
                continue;
            };
            if i == 0 || !matches!(g, Json::Obj(_)) {
                continue;
            }
            let total = g.get("total_ms").and_then(Json::as_f64).unwrap_or(0.0);
            into.entry("total_ms".to_owned()).or_default().push(total);
            if let Some(Json::Obj(passes)) = g.get("passes") {
                for (k, v) in passes {
                    if let Some(ms) = v.as_f64() {
                        into.entry(k.clone()).or_default().push(ms);
                    }
                }
            }
        }
        Ok(())
    }

    fn gpu_ab(
        &mut self,
        cam: &Cam,
        w: u32,
        h: u32,
        homes: &[(String, [f64; 3])],
    ) -> Result<Json, String> {
        let mut on = BTreeMap::new();
        let mut off = BTreeMap::new();
        for _ in 0..GPU_ROUNDS {
            for (side, into) in [(0.0_f64, &mut on), (1.0_f64, &mut off)] {
                for (p, pos) in homes {
                    self.m.json(
                        "world_set",
                        Json::obj([
                            ("path", Json::from(p.as_str())),
                            (
                                "position",
                                num_arr(&[pos[0] + 1000.0 * side, pos[1], pos[2] + 1000.0 * side]),
                            ),
                        ]),
                    )?;
                }
                self.gpu_frames(cam, w, h, GPU_REPEATS, into)?;
            }
        }
        for (p, pos) in homes {
            self.m.json(
                "world_set",
                Json::obj([("path", Json::from(p.as_str())), ("position", num_arr(pos))]),
            )?;
        }
        let lo = |xs: &[f64]| -> Option<f64> {
            xs.iter()
                .copied()
                .reduce(f64::min)
                .map(|v| round_n(v, 3))
        };
        let med = |xs: &[f64]| -> Option<f64> {
            if xs.is_empty() {
                return None;
            }
            let mut s = xs.to_vec();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            Some(round_n(s[s.len() / 2], 3))
        };
        let pack = |d: &BTreeMap<String, Vec<f64>>| -> (Option<f64>, Json) {
            let totals = d.get("total_ms").map(Vec::as_slice).unwrap_or(&[]);
            let low = lo(totals);
            let mut pass_pairs = Vec::new();
            for (k, v) in d {
                if k != "total_ms" {
                    pass_pairs.push((
                        k.clone(),
                        lo(v).map_or(Json::Null, Json::Num),
                    ));
                }
            }
            (
                low,
                Json::obj([
                    ("lowest_ms", low.map_or(Json::Null, Json::Num)),
                    ("median_ms", med(totals).map_or(Json::Null, Json::Num)),
                    ("frames", Json::Num(totals.len() as f64)),
                    ("passes_lowest", Json::Obj(pass_pairs)),
                ]),
            )
        };
        let (a_low, a_json) = pack(&on);
        let (b_low, b_json) = pack(&off);
        let a_med = a_json.get("median_ms").and_then(Json::as_f64);
        let b_med = b_json.get("median_ms").and_then(Json::as_f64);
        let delta = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(x), Some(y)) => Json::Num(round_n(x - y, 3)),
            _ => Json::Null,
        };
        Ok(Json::obj([
            ("with", a_json),
            ("without", b_json),
            ("added_lowest_ms", delta(a_low, b_low)),
            ("added_median_ms", delta(a_med, b_med)),
            ("other_engines", Json::Num(other_engines() as f64)),
        ]))
    }

    fn lantern_bounce(&mut self, dress: &Json, subject: &str) -> Result<Json, String> {
        let pts = Json::arr([
            Json::obj([("p", num_arr(&[0.0, 0.35, -0.385])), ("n", num_arr(&[0.0, 0.0, 1.0]))]),
            Json::obj([("p", num_arr(&[-0.435, 0.35, 0.0])), ("n", num_arr(&[1.0, 0.0, 0.0]))]),
            Json::obj([("p", num_arr(&[-0.25, 0.0, -0.2])), ("n", num_arr(&[0.0, 1.0, 0.0]))]),
            Json::obj([("p", num_arr(&[0.5, 0.0, 0.5])), ("n", num_arr(&[0.0, 1.0, 0.0]))]),
        ]);
        let lit_r = self.m.json(
            "gi_check",
            Json::obj([("volume", Json::from("stage")), ("points", pts.clone())]),
        )?;
        let mut dark_light = dress.get("light").cloned().unwrap_or_else(empty_obj);
        dark_light.set("intensity", Json::Num(0.0));
        self.m.json(
            "world_set",
            Json::obj([("path", Json::from(subject)), ("light", dark_light)]),
        )?;
        self.m.json("gi_bake", Json::obj([("volume", Json::from("stage"))]))?;
        wait_bake(self.m, Duration::from_secs(600))?;
        let dark_r = self.m.json(
            "gi_check",
            Json::obj([("volume", Json::from("stage")), ("points", pts)]),
        )?;
        self.m.json(
            "world_set",
            Json::obj([
                ("path", Json::from(subject)),
                ("light", dress.get("light").cloned().unwrap_or_else(empty_obj)),
            ]),
        )?;
        self.m.json("gi_bake", Json::obj([("volume", Json::from("stage"))]))?;
        wait_bake(self.m, Duration::from_secs(600))?;
        let names = ["back_wall", "side_wall", "ground_corner", "ground_open"];
        let lit = lit_r.get("points").and_then(Json::as_array).unwrap_or(&[]);
        let dark = dark_r.get("points").and_then(Json::as_array).unwrap_or(&[]);
        let mut rows = Vec::new();
        for ((name, a), b) in names.iter().zip(lit.iter()).zip(dark.iter()) {
            let la = a.get("luminance").and_then(Json::as_f64);
            let lb = b.get("luminance").and_then(Json::as_f64);
            let bounce = round_n(la.unwrap_or(0.0) - lb.unwrap_or(0.0), 4);
            rows.push(Json::obj([
                ("at", Json::from(*name)),
                ("with_light", la.map_or(Json::Null, Json::Num)),
                ("without", lb.map_or(Json::Null, Json::Num)),
                ("bounce", Json::Num(bounce)),
            ]));
        }
        Ok(Json::Arr(rows))
    }
}

fn first_tri(val: Option<&Json>) -> u64 {
    val.and_then(|v| v.get("triangles"))
        .and_then(Json::as_array)
        .and_then(|a| a.first())
        .and_then(Json::as_u64)
        .unwrap_or(0)
}

fn opt_f2(v: Option<f64>) -> String {
    v.map_or_else(|| "?".to_owned(), |x| format!("{x:.2}"))
}

fn opt_s2(v: Option<f64>) -> String {
    v.map_or_else(|| "?".to_owned(), |x| format!("{x:+.2}"))
}

fn compose(
    sheet_dir: &Path,
    tiles: &BTreeMap<(String, String, String), (PathBuf, f64)>,
    summary: &Json,
    gm: &GameCam,
) -> Result<PathBuf, String> {
    let pad = 6usize;
    let head = 54usize;
    let label_h = 40usize;
    let gap = 10usize;
    let groups = [
        ("CLOSE-UP (NEUTRAL RIG)", "close_up"),
        ("GAMEPLAY (GAME RIG)", "gameplay"),
        ("WORST LIGHT (BACKLIT)", "worst_light"),
    ];
    let cols = groups.len() * TIERS.len() + 1;
    let w = pad * 2 + cols * TILE + groups.len() * gap;
    let h = head + SUBJECTS.len() * (TILE + label_h + pad) + pad;
    let mut img = vec![0u8; w * h * 4];
    for p in img.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[14, 16, 20, 255]);
    }
    let title = "FIDELITY T3 (M4): DETAILED STYLISED - SDF SCULPTS, NORMAL MAPS, BAKED GI, DECALS, PARTICLES. T0 / T1 / T3 IN THE STAGE WORLD, STUDIO SHOTS";
    draw_text(&mut img, w, pad, 6, title, [230, 232, 236]);
    let gi_q = at(summary, "gi_info.quality")
        .and_then(Json::as_str)
        .unwrap_or("?")
        .to_ascii_uppercase();
    let sub = format!(
        "GAME CAMERA {:.0} DEG DOWN, {:.0} M, FOV {:.0}, {}x{}: CROPS AT TRUE PIXEL SIZE, MAGNIFIED. ADAPTER {}, GI TIER {gi_q}. T={TIME_S:.0} S",
        gm.pitch,
        gm.distance,
        gm.fov,
        gm.viewport[0],
        gm.viewport[1],
        ADAPTER.to_ascii_uppercase()
    );
    draw_text(&mut img, w, pad, 18, &sub, [150, 156, 166]);

    let mut x = pad;
    for (gname, _) in groups {
        draw_text(&mut img, w, x + 2, 34, gname, [200, 205, 214]);
        for (i, t) in TIERS.iter().enumerate() {
            let col = if *t == "t3" { [120, 200, 230] } else { [150, 156, 166] };
            draw_text(&mut img, w, x + i * TILE + 4, 44, &t.to_ascii_uppercase(), col);
        }
        x += TIERS.len() * TILE + gap;
    }
    draw_text(&mut img, w, x + 2, 34, "T3 GI: INDIRECT", [200, 205, 214]);
    draw_text(&mut img, w, x + 4, 44, "GAMEPLAY", [150, 156, 166]);

    let mut y = head;
    for name in SUBJECTS {
        let mut x = pad;
        for (_, shot) in groups {
            for t in TIERS {
                let (path, scale) = tiles
                    .get(&((*name).to_owned(), (*t).to_owned(), shot.to_owned()))
                    .ok_or_else(|| format!("missing tile {name}/{t}/{shot}"))?;
                let src = decode_png_rgba(path)?;
                blit_nn(&mut img, w, x, y, &src, TILE, TILE);
                if (*scale - 1.0).abs() > f64::EPSILON {
                    draw_text(&mut img, w, x + 3, y + TILE - 10, &format!("x{scale:.1} VIEW"), [240, 240, 240]);
                }
                x += TILE;
            }
            x += gap;
        }
        let (ipath, _) = tiles
            .get(&((*name).to_owned(), "t3".to_owned(), "irradiance".to_owned()))
            .ok_or_else(|| format!("missing irradiance tile for {name}"))?;
        let isrc = decode_png_rgba(ipath)?;
        blit_nn(&mut img, w, x, y, &isrc, TILE, TILE);

        let row = at(summary, &format!("subjects.{name}"));
        let t0 = first_tri(row.and_then(|r| at(r, "tiers.t0")));
        let t1 = first_tri(row.and_then(|r| at(r, "tiers.t1")));
        let tris: Vec<u64> = row
            .and_then(|r| at(r, "budget.triangles"))
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_u64).collect())
            .unwrap_or_default();
        let t3_0 = tris.first().copied().unwrap_or(0);
        let lods = tris
            .iter()
            .skip(1)
            .map(|&v| fmt_commas(v))
            .collect::<Vec<_>>()
            .join(" ");
        let tex_kb = row.and_then(|r| at(r, "budget.texture_kb")).and_then(Json::as_f64).unwrap_or(0.0);
        let mats = row.and_then(|r| at(r, "budget.materials")).and_then(Json::as_u64).unwrap_or(0);
        let line1 = format!(
            "{}  T0 {} / T1 {} / T3 {} TRIS (T3 LODS {lods}), TEXTURES {tex_kb:.0} KB, {mats} MATERIALS",
            name.replace('_', " ").to_ascii_uppercase(),
            fmt_commas(t0),
            fmt_commas(t1),
            fmt_commas(t3_0)
        );
        let gpl = row.and_then(|r| at(r, "gpu.gameplay_720p"));
        let gcl = row.and_then(|r| at(r, "gpu.close_up_720p"));
        let pk = row.and_then(|r| at(r, "packets.gameplay"));
        let decals = pk.and_then(|p| p.get("decals")).and_then(Json::as_u64).unwrap_or(0) as usize;
        let effects = pk.and_then(|p| p.get("effects")).and_then(Json::as_u64).unwrap_or(0) as usize;
        let line2 = format!(
            "IGPU 1280x720 GPU (LOWEST OF {}): GAMEPLAY VIEW {} MS, {} OVER THE BARE STAGE; CLOSE-UP FILLING IT {} MS, {} ({} OTHER ENGINES ON THE GPU); GI {gi_q}; {}, {} IN VIEW",
            gpl.and_then(|g| at(g, "with.frames")).and_then(Json::as_u64).unwrap_or(0),
            opt_f2(gpl.and_then(|g| at(g, "with.lowest_ms")).and_then(Json::as_f64)),
            opt_s2(gpl.and_then(|g| g.get("added_lowest_ms")).and_then(Json::as_f64)),
            opt_f2(gcl.and_then(|g| at(g, "with.lowest_ms")).and_then(Json::as_f64)),
            opt_s2(gcl.and_then(|g| g.get("added_lowest_ms")).and_then(Json::as_f64)),
            gpl.and_then(|g| g.get("other_engines")).and_then(Json::as_u64).unwrap_or(0),
            plural(decals, "DECAL"),
            plural(effects, "EFFECT"),
        );
        let ge = row.and_then(|r| r.get("gi_effect"));
        let changed_pct = 100.0 * ge.and_then(|g| g.get("changed_share")).and_then(Json::as_f64).unwrap_or(0.0);
        let mean_d = ge.and_then(|g| g.get("mean_luma_delta")).and_then(Json::as_f64).unwrap_or(0.0);
        let mut parts = vec![format!(
            "T3 BAKED GI (GAMEPLAY, LIT AGAINST GI OFF): {changed_pct:.0}% OF PIXELS CHANGED, MEAN {mean_d:+.1} LUMA"
        )];
        if let Some(arr) = row.and_then(|r| r.get("bounce")).and_then(Json::as_array) {
            let walls: Vec<f64> = arr
                .iter()
                .filter(|b| text(b, "at").is_some_and(|a| a.contains("wall")))
                .filter_map(|b| b.get("bounce").and_then(Json::as_f64))
                .collect();
            if !walls.is_empty() {
                let lo = walls.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = walls.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                parts.push(format!(
                    "THE LANTERN'S LIGHT BOUNCES +{lo:.2} TO +{hi:.2} ONTO THE WALLS (PROBE LUMINANCE)"
                ));
            }
        }
        if let Some(Json::Obj(pkts)) = row.and_then(|r| r.get("packets")) {
            let sum: u64 = pkts
                .iter()
                .filter_map(|(_, v)| v.get("particles").and_then(Json::as_u64))
                .sum();
            let live = sum / pkts.len().max(1) as u64;
            if live > 0 {
                parts.push(format!("ABOUT {live} PARTICLES LIVE"));
            }
        }
        draw_text(&mut img, w, pad, y + TILE + 5, &line1, [226, 228, 232]);
        draw_text(&mut img, w, pad, y + TILE + 16, &line2, [160, 200, 170]);
        draw_text(&mut img, w, pad, y + TILE + 27, &parts.join("; "), [170, 190, 215]);
        y += TILE + label_h + pad;
    }
    let out_path = sheet_dir.join("benchmark_t3_m4.png");
    encode_rgba_png(&out_path, w as u32, h as u32, &img)?;
    Ok(out_path)
}

/// Runs `fidelity_t3_check`: renders the T0/T1/T3 benchmark contact sheet and iGPU budget lines
/// entirely inside `cx.out`.
pub fn fidelity_t3_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", true);
    let port = cx.port;
    let out = cx.out.clone();
    let repo = root();
    let src_assets = repo.join("docs").join("fidelity").join("assets");
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;

    // Copy assets first and generate fx textures into the scratch copy (never touch docs/fidelity).
    let assets = out.join("t3_assets");
    remove_tree(&assets)?;
    copy_tree(&src_assets, &assets)?;
    make_fx(&assets.join("fx"))?;
    let caps_dir = out.join("t3_captures");
    std::fs::create_dir_all(&caps_dir).map_err(|e| format!("{}: {e}", caps_dir.display()))?;
    let cache = out.join("t3_cache");
    remove_tree(&cache)?;

    let stage_raw = std::fs::read_to_string(assets.join("stage_t3.json"))
        .map_err(|e| format!("stage_t3.json: {e}"))?;
    let stage = Json::parse(&stage_raw).map_err(|e| format!("stage_t3.json: {e}"))?;
    let style_raw = std::fs::read_to_string(assets.join("style.json"))
        .map_err(|e| format!("style.json: {e}"))?;
    let style_json = Json::parse(&style_raw).map_err(|e| format!("style.json: {e}"))?;

    let mut summary = Json::obj([
        ("adapter", Json::from(ADAPTER)),
        ("time_s", Json::Num(TIME_S)),
        ("subjects", empty_obj()),
    ]);
    let mut tiles: BTreeMap<(String, String, String), (PathBuf, f64)> = BTreeMap::new();
    let game_cam_out: Option<GameCam>;
    let mut t = Tally::new(cx);

    let assets_s = assets.to_string_lossy().into_owned();
    let eng_caps_s = out.join("captures").to_string_lossy().into_owned();
    let cache_s = cache.to_string_lossy().into_owned();
    let val_errors;
    {
        let mut eng = ProcEngine::start(
            &exe,
            port,
            &out.join("t3_engine.log"),
            &[
                "--headless",
                "--paused",
                "--assets",
                &assets_s,
                "--captures",
                &eng_caps_s,
                "--cache",
                &cache_s,
                "--adapter",
                ADAPTER,
                "--lead",
                "fidelity-lead",
            ],
            &out,
        )?;
        let res = (|| -> Result<GameCam, String> {
            let mut m = eng.mcp("fidelity-t3")?;
            m.hello("fidelity-lead", "lead", None)?;
            let desc = m.json("studio_stage", empty_obj())?;
            let rigs = desc.get("rigs").cloned().unwrap_or_else(empty_obj);
            let gm_str = text(&desc, "shots.gameplay")
                .ok_or_else(|| "studio_stage missing shots.gameplay".to_owned())?;
            let cam = parse_gameplay_shot(gm_str)?;
            summary.set(
                "stage",
                Json::obj([
                    ("rigs", rigs.clone()),
                    (
                        "game_camera",
                        Json::obj([
                            ("pitch", Json::Num(cam.pitch)),
                            ("yaw", Json::Num(cam.yaw)),
                            ("distance", Json::Num(cam.distance)),
                            ("fov", Json::Num(cam.fov)),
                            (
                                "viewport",
                                num_arr(&[f64::from(cam.viewport[0]), f64::from(cam.viewport[1])]),
                            ),
                        ]),
                    ),
                    (
                        "shots",
                        desc.get("shots").cloned().unwrap_or_else(empty_obj),
                    ),
                ]),
            );

            // Taste and rules on the studio's own stage first.
            let sc = m.json(
                "style_check",
                Json::obj([
                    ("folder", Json::from("recipes")),
                    ("response_format", Json::from("detailed")),
                ]),
            )?;
            let sc_passed = sc.get("passed").and_then(Json::as_bool) == Some(true);
            let sc_subjects = sc.get("subjects").and_then(Json::as_u64).unwrap_or(0);
            let bad: Vec<String> = sc
                .get("results")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|r| r.get("passed").and_then(Json::as_bool) != Some(true))
                        .map(|r| {
                            let errs: Vec<&str> = r
                                .get("errors")
                                .and_then(Json::as_array)
                                .map(|es| es.iter().filter_map(|e| text(e, "check")).collect())
                                .unwrap_or_default();
                            format!("{}: {errs:?}", text(r, "subject").unwrap_or("?"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            t.check(
                sc_passed,
                format!(
                    "style_check: {sc_subjects} benchmark recipes keep the set's style.toml {}",
                    if bad.is_empty() { String::new() } else { format!("{bad:?}") }
                ),
            );
            summary.set(
                "style_check",
                Json::obj([
                    ("subjects", Json::Num(sc_subjects as f64)),
                    ("failed", sc.get("failed").cloned().unwrap_or(Json::Num(0.0))),
                ]),
            );

            let mut facts: BTreeMap<(String, String), Json> = BTreeMap::new();
            let mut subjects_obj = Json::obj([] as [(&str, Json); 0]);
            for name in SUBJECTS {
                let mut row = empty_obj();
                for tier in TIERS {
                    let r = m.json(
                        "studio_check",
                        Json::obj([
                            ("recipe", Json::from(format!("recipes/{name}_{tier}.json"))),
                            ("siblings", Json::arr([] as [Json; 0])),
                            ("image", Json::Bool(*tier == "t3")),
                            ("response_format", Json::from("detailed")),
                        ]),
                    )?;
                    facts.insert(
                        ((*name).to_owned(), (*tier).to_owned()),
                        r.get("facts").cloned().unwrap_or_else(empty_obj),
                    );
                    if *tier == "t3" {
                        let errs: Vec<Json> = r
                            .get("errors")
                            .and_then(Json::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|e| {
                                        Json::arr([
                                            e.get("check").cloned().unwrap_or(Json::Null),
                                            e.get("value").cloned().unwrap_or(Json::Null),
                                        ])
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let err_names: Vec<&str> = r
                            .get("errors")
                            .and_then(Json::as_array)
                            .map(|arr| arr.iter().filter_map(|e| text(e, "check")).collect())
                            .unwrap_or_default();
                        let marginal: Vec<Json> = at(&r, "report.all")
                            .and_then(Json::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter(|c| c.get("marginal").and_then(Json::as_bool) == Some(true))
                                    .filter_map(|c| c.get("check").cloned())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let sheet_p = text(&r, "image.path").map(PathBuf::from).unwrap_or_default();
                        row.set(
                            "studio_check",
                            Json::obj([
                                ("passed", r.get("passed").cloned().unwrap_or(Json::Bool(false))),
                                ("errors", Json::Arr(errs)),
                                ("marginal", Json::Arr(marginal)),
                                ("px_gameplay", at(&r, "measures.gameplay.px_height").cloned().unwrap_or(Json::Null)),
                                ("contrast", at(&r, "measures.gameplay.contrast").cloned().unwrap_or(Json::Null)),
                                ("contrast_worst", at(&r, "measures.worst_light.contrast").cloned().unwrap_or(Json::Null)),
                                ("spread", at(&r, "measures.game_light.spread").cloned().unwrap_or(Json::Null)),
                                ("solidity", at(&r, "measures.thumbnails.solidity").cloned().unwrap_or(Json::Null)),
                                ("sheet", Json::Str(rel(&sheet_p))),
                            ]),
                        );
                        t.check(
                            r.get("passed").and_then(Json::as_bool) == Some(true),
                            format!(
                                "{name} T3 studio_check: {} errors {err_names:?}",
                                r.get("failed").and_then(Json::as_u64).unwrap_or(0)
                            ),
                        );
                    }
                }
                subjects_obj.set(*name, row);
            }

            // Library effects.
            let mut vfx_summary = empty_obj();
            if let Some(Json::Obj(effects)) = stage.get("effects") {
                for (ename, file_v) in effects {
                    let file = file_v.as_str().unwrap_or("");
                    let eff_raw = std::fs::read_to_string(assets.join(file))
                        .map_err(|e| format!("{file}: {e}"))?;
                    let eff_json = Json::parse(&eff_raw).map_err(|e| format!("{file}: {e}"))?;
                    m.json(
                        "vfx_set",
                        Json::obj([
                            ("name", Json::from(ename.as_str())),
                            ("effect", eff_json),
                        ]),
                    )?;
                    let family: &[&str] = if ename.starts_with("lantern") {
                        &["flame", "flame_core"]
                    } else {
                        &["leaf", "leaf_dark", "leaf_light"]
                    };
                    let pal_arr = Json::arr(
                        family
                            .iter()
                            .map(|k| at(&style_json, &format!("palette.{k}")).cloned().unwrap_or(Json::Null)),
                    );
                    let chk = m.json(
                        "vfx_check",
                        Json::obj([
                            ("effect", Json::from(ename.as_str())),
                            ("palette", pal_arr),
                        ]),
                    )?;
                    let failed = chk.get("failed").and_then(Json::as_array).unwrap_or(&[]);
                    let passed: Vec<Json> = chk
                        .get("passed")
                        .and_then(Json::as_array)
                        .map(|arr| arr.iter().filter_map(|c| c.get("check").cloned()).collect())
                        .unwrap_or_default();
                    vfx_summary.set(
                        ename,
                        Json::obj([
                            ("ok", chk.get("ok").cloned().unwrap_or(Json::Bool(false))),
                            ("failed", Json::Arr(failed.to_vec())),
                            ("passed", Json::Arr(passed)),
                        ]),
                    );
                    let fail_pairs: Vec<String> = failed
                        .iter()
                        .map(|e| {
                            format!(
                                "({}, {})",
                                text(e, "check").unwrap_or("?"),
                                e.get("value").map_or_else(|| "null".to_owned(), Json::to_string)
                            )
                        })
                        .collect();
                    t.check(
                        chk.get("ok").and_then(Json::as_bool) == Some(true) && failed.is_empty(),
                        format!(
                            "vfx_check {ename} (palette {family:?}): {}",
                            if fail_pairs.is_empty() {
                                "all checks pass".to_owned()
                            } else {
                                fail_pairs.join(", ")
                            }
                        ),
                    );
                }
            }
            summary.set("vfx_check", vfx_summary);

            let gi_settings = m.json("gi_settings", empty_obj())?;
            let mut gs_out = Vec::new();
            for k in ["quality", "default", "adapter_default", "tier"] {
                if let Some(v) = gi_settings.get(k) {
                    gs_out.push((k, v.clone()));
                }
            }
            summary.set("gi_settings", Json::obj(gs_out));

            m.json(
                "world_spawn",
                Json::obj([("shape", Json::from("group")), ("path", Json::from("/stage"))]),
            )?;
            m.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("quad")),
                    ("path", Json::from("/stage/ground")),
                    ("position", num_arr(&[0.0, 0.0, 0.0])),
                    ("scale", num_arr(&[200.0, 1.0, 200.0])),
                    ("color", at(&rigs, "game.ground").cloned().unwrap_or(Json::Null)),
                    ("roughness", Json::Num(0.9)),
                ]),
            )?;

            let mut run = RunCtx { m: &mut m, caps: caps_dir.clone() };
            for name in SUBJECTS {
                let dress = at(&stage, &format!("subjects.{name}"))
                    .cloned()
                    .unwrap_or_else(empty_obj);
                let mut row = subjects_obj
                    .get(name)
                    .cloned()
                    .unwrap_or_else(empty_obj);
                let mut set_paths = Vec::new();
                if let Some(pieces) = dress.get("set").and_then(Json::as_array) {
                    for piece in pieces {
                        let pname = text(piece, "name").unwrap_or("piece");
                        let p = format!("/stage/set_{pname}");
                        let mut pairs = vec![("path".to_owned(), Json::from(p.as_str()))];
                        if let Json::Obj(obj) = piece {
                            for (k, v) in obj {
                                if k != "name" {
                                    pairs.push((k.clone(), v.clone()));
                                }
                            }
                        }
                        run.m.json("world_spawn", Json::Obj(pairs))?;
                        set_paths.push(p);
                    }
                }
                let mut gi_rows = empty_obj();
                let mut packet_rows = empty_obj();
                for tier in TIERS {
                    let recipe = format!("recipes/{name}_{tier}.json");
                    let model = run
                        .m
                        .json("model_build", Json::obj([("recipe", Json::from(recipe.as_str()))]))?;
                    let lo = json_vec3(at(&model, "bounds.min")).unwrap_or([0.0; 3]);
                    let hi = json_vec3(at(&model, "bounds.max")).unwrap_or([1.0; 3]);
                    let subject = format!("/stage/{name}_{tier}");
                    let mut sp = vec![
                        ("shape", Json::from("model")),
                        ("path", Json::from(subject.as_str())),
                        ("recipe", Json::from(recipe.as_str())),
                        ("position", num_arr(&[0.0, 0.0, 0.0])),
                    ];
                    if *tier == "t3" {
                        if let Some(light) = dress.get("light") {
                            sp.push(("light", light.clone()));
                        }
                        if let Some(anim) = dress.get("anim") {
                            sp.push(("anim", anim.clone()));
                        }
                    }
                    run.m.json("world_spawn", Json::obj(sp))?;
                    let mut dressing = Vec::new();
                    if *tier == "t3" {
                        if let Some(decals) = dress.get("decals").and_then(Json::as_array) {
                            for d in decals {
                                let p = format!("{subject}_decal_{}", text(d, "name").unwrap_or("d"));
                                run.m.json(
                                    "world_spawn",
                                    Json::obj([
                                        ("shape", Json::from("group")),
                                        ("path", Json::from(p.as_str())),
                                        ("position", d.get("position").cloned().unwrap_or(num_arr(&[0.0; 3]))),
                                        ("rotation_deg", d.get("rotation_deg").cloned().unwrap_or(num_arr(&[0.0; 3]))),
                                        ("decal", d.get("decal").cloned().unwrap_or_else(empty_obj)),
                                    ]),
                                )?;
                                dressing.push(p);
                            }
                        }
                        if let Some(effects) = dress.get("effects").and_then(Json::as_array) {
                            for e in effects {
                                let p = format!("{subject}_fx_{}", text(e, "name").unwrap_or("e"));
                                run.m.json(
                                    "world_spawn",
                                    Json::obj([
                                        ("shape", Json::from("group")),
                                        ("path", Json::from(p.as_str())),
                                        ("position", e.get("position").cloned().unwrap_or(num_arr(&[0.0; 3]))),
                                        ("vfx", e.get("vfx").cloned().unwrap_or_else(empty_obj)),
                                    ]),
                                )?;
                                dressing.push(p);
                            }
                        }
                    }
                    let close = fit(lo, hi, FIT_AZ, FIT_EL, FIT_FOV, 1.0, FIT_MARGIN);
                    let (game, crop, scale) = game_shot(lo, hi, &cam);
                    for shot in SHOTS {
                        let (c, px, rig_name) = match *shot {
                            "close_up" => (&close, CLOSE_PX, "neutral"),
                            "gameplay" => (&game, crop, "game"),
                            _ => (&game, crop, "worst"),
                        };
                        let rig = rigs.get(rig_name).ok_or_else(|| format!("missing rig {rig_name}"))?;
                        run.m.json("world_env", rig_env(rig, c))?;
                        run.m.json(
                            "world_set",
                            Json::obj([
                                ("path", Json::from("/stage/ground")),
                                ("color", rig.get("ground").cloned().unwrap_or(Json::Null)),
                            ]),
                        )?;
                        let gi_mode = (*tier != "t3").then_some("off");
                        if *tier == "t3" {
                            let gb = dress.get("gi").ok_or_else(|| format!("{name} missing gi box"))?;
                            run.m.json(
                                "gi_bake",
                                Json::obj([
                                    ("volume", Json::from("stage")),
                                    ("min", gb.get("min").cloned().unwrap_or(num_arr(&[0.0; 3]))),
                                    ("max", gb.get("max").cloned().unwrap_or(num_arr(&[1.0; 3]))),
                                    ("spacing", gb.get("spacing").cloned().unwrap_or(Json::Num(0.5))),
                                    ("rays", Json::Num(256.0)),
                                    ("bounces", Json::Num(2.0)),
                                ]),
                            )?;
                            let (info, wall) = wait_bake(run.m, Duration::from_secs(600))?;
                            wait_pipelines(run.m, Duration::from_secs(600))?;
                            let vol = info
                                .get("volumes")
                                .and_then(Json::as_array)
                                .and_then(|arr| arr.iter().find(|v| text(v, "name") == Some("stage")))
                                .ok_or_else(|| "volume 'stage' missing".to_owned())?;
                            let tier_val = at(&info, "runtime.quality")
                                .or_else(|| at(&info, "runtime.tier"))
                                .cloned()
                                .unwrap_or(Json::Null);
                            gi_rows.set(
                                rig_name,
                                Json::obj([
                                    ("status", vol.get("status").cloned().unwrap_or(Json::Null)),
                                    ("probes", at(vol, "baked.probes").cloned().unwrap_or(Json::Null)),
                                    ("hash", at(vol, "baked.hash").cloned().unwrap_or(Json::Null)),
                                    ("bake_wall_s", Json::Num(round_n(wall, 2))),
                                    ("tier", tier_val),
                                ]),
                            );
                        }
                        let (path, packet) =
                            run.frame(&format!("{name}_{tier}_{shot}"), c, px, px, gi_mode)?;
                        tiles.insert(
                            ((*name).to_owned(), (*tier).to_owned(), (*shot).to_owned()),
                            (path.clone(), if *shot == "close_up" { 1.0 } else { scale }),
                        );
                        if *tier == "t3" {
                            let fx = packet.get("effects");
                            let eff_arr = fx.and_then(|f| f.get("effects")).and_then(Json::as_array).unwrap_or(&[]);
                            let dec_arr = fx.and_then(|f| f.get("decals")).and_then(Json::as_array).unwrap_or(&[]);
                            let particles: u64 = eff_arr
                                .iter()
                                .map(|e| {
                                    e.get("live")
                                        .or_else(|| e.get("particles"))
                                        .and_then(Json::as_u64)
                                        .unwrap_or(0)
                                })
                                .sum();
                            let pkt_path = path.with_extension("json");
                            packet_rows.set(
                                *shot,
                                Json::obj([
                                    ("gi", packet.get("gi").cloned().unwrap_or(Json::Null)),
                                    ("effects", Json::Num(eff_arr.len() as f64)),
                                    ("decals", Json::Num(dec_arr.len() as f64)),
                                    ("decals_skipped", fx.and_then(|f| at(f, "frame.decals_skipped")).cloned().unwrap_or(Json::Null)),
                                    ("decal_fill_screens", fx.and_then(|f| at(f, "frame.decal_fill_screens")).cloned().unwrap_or(Json::Null)),
                                    ("particles", Json::Num(particles as f64)),
                                    ("warnings", packet.get("warnings").cloned().unwrap_or(Json::Null)),
                                    ("packet", Json::Str(rel(&pkt_path))),
                                ]),
                            );
                        }
                        if *tier == "t3" && *shot == "gameplay" {
                            let mut moved_decals = Vec::new();
                            if let Some(decals) = dress.get("decals").and_then(Json::as_array) {
                                for d in decals {
                                    let p = format!("{subject}_decal_{}", text(d, "name").unwrap_or("d"));
                                    let pos = json_vec3(d.get("position")).unwrap_or([0.0; 3]);
                                    run.m.json(
                                        "world_set",
                                        Json::obj([
                                            ("path", Json::from(p.as_str())),
                                            ("position", num_arr(&[pos[0] + 1000.0, pos[1], pos[2] + 1000.0])),
                                        ]),
                                    )?;
                                    moved_decals.push((p, pos));
                                }
                            }
                            let (ipath, _) = run.frame(
                                &format!("{name}_t3_gameplay_irradiance"),
                                c,
                                px,
                                px,
                                Some("irradiance"),
                            )?;
                            for (p, pos) in moved_decals {
                                run.m.json(
                                    "world_set",
                                    Json::obj([("path", Json::from(p.as_str())), ("position", num_arr(&pos))]),
                                )?;
                            }
                            tiles.insert(
                                ((*name).to_owned(), "t3".to_owned(), "irradiance".to_owned()),
                                (ipath, scale),
                            );
                            let (opath, _) = run.frame(
                                &format!("{name}_t3_gameplay_gi_off"),
                                c,
                                px,
                                px,
                                Some("off"),
                            )?;
                            row.set("gi_off_capture", Json::Str(rel(&opath)));
                            let delta = image_delta(&path, &opath)?.unwrap_or(Json::Null);
                            row.set("gi_effect", delta);
                        }
                    }
                    if *tier == "t3" {
                        let rig = rigs.get("game").ok_or_else(|| "missing rig game".to_owned())?;
                        let full_game = Cam {
                            eye: game.eye,
                            target: game.target,
                            fov_y_deg: cam.fov,
                        };
                        run.m.json("world_env", rig_env(rig, &full_game))?;
                        run.m.json(
                            "world_set",
                            Json::obj([
                                ("path", Json::from("/stage/ground")),
                                ("color", rig.get("ground").cloned().unwrap_or(Json::Null)),
                            ]),
                        )?;
                        let gb = dress.get("gi").ok_or_else(|| format!("{name} missing gi box"))?;
                        run.m.json(
                            "gi_bake",
                            Json::obj([
                                ("volume", Json::from("stage")),
                                ("min", gb.get("min").cloned().unwrap_or(num_arr(&[0.0; 3]))),
                                ("max", gb.get("max").cloned().unwrap_or(num_arr(&[1.0; 3]))),
                                ("spacing", gb.get("spacing").cloned().unwrap_or(Json::Num(0.5))),
                                ("rays", Json::Num(256.0)),
                                ("bounces", Json::Num(2.0)),
                            ]),
                        )?;
                        wait_bake(run.m, Duration::from_secs(600))?;
                        wait_pipelines(run.m, Duration::from_secs(600))?;
                        let close16 = fit(lo, hi, FIT_AZ, FIT_EL, FIT_FOV, 16.0 / 9.0, FIT_MARGIN);
                        let mut homes = vec![(subject.clone(), [0.0, 0.0, 0.0])];
                        if let Some(decals) = dress.get("decals").and_then(Json::as_array) {
                            for d in decals {
                                homes.push((
                                    format!("{subject}_decal_{}", text(d, "name").unwrap_or("d")),
                                    json_vec3(d.get("position")).unwrap_or([0.0; 3]),
                                ));
                            }
                        }
                        if let Some(effects) = dress.get("effects").and_then(Json::as_array) {
                            for e in effects {
                                homes.push((
                                    format!("{subject}_fx_{}", text(e, "name").unwrap_or("e")),
                                    json_vec3(e.get("position")).unwrap_or([0.0; 3]),
                                ));
                            }
                        }
                        run.gpu_frames(&full_game, 1280, 720, 1, &mut BTreeMap::new())?;
                        let perf = run.m.json(
                            "perf_frame",
                            Json::obj([("response_format", Json::from("detailed"))]),
                        )?;
                        let gpl = run.gpu_ab(&full_game, 1280, 720, &homes)?;
                        let gcl = run.gpu_ab(&close16, 1280, 720, &homes)?;
                        row.set(
                            "gpu",
                            Json::obj([
                                ("gameplay_720p", gpl),
                                ("close_up_720p", gcl),
                                ("draws", at(&perf, "offscreen.draws").cloned().unwrap_or(Json::Null)),
                                (
                                    "method",
                                    Json::from(format!(
                                        "{GPU_ROUNDS} rounds alternating with and without the subject, {GPU_REPEATS} frames each"
                                    )),
                                ),
                            ]),
                        );
                        if *name == "lantern" {
                            row.set("bounce", run.lantern_bounce(&dress, &subject)?);
                        }
                        if let Some(f3) = facts.get(&((*name).to_owned(), "t3".to_owned())) {
                            let mat_len = f3
                                .get("materials")
                                .and_then(Json::as_array)
                                .map_or(0, <[Json]>::len);
                            row.set(
                                "budget",
                                Json::obj([
                                    ("triangles", f3.get("triangles").cloned().unwrap_or(Json::Null)),
                                    ("texture_kb", f3.get("texture_kb").cloned().unwrap_or(Json::Null)),
                                    ("materials", Json::Num(mat_len as f64)),
                                    ("size_m", f3.get("size_m").cloned().unwrap_or(Json::Null)),
                                ]),
                            );
                        }
                    }
                    run.m.json("world_delete", Json::obj([("path", Json::from(subject.as_str()))]))?;
                    for p in dressing {
                        run.m.json("world_delete", Json::obj([("path", Json::from(p.as_str()))]))?;
                    }
                }
                row.set("gi", gi_rows);
                row.set("packets", packet_rows);
                for p in set_paths {
                    run.m.json("world_delete", Json::obj([("path", Json::from(p.as_str()))]))?;
                }
                let mut tier_map = empty_obj();
                for tier in TIERS {
                    if let Some(ft) = facts.get(&((*name).to_owned(), (*tier).to_owned())) {
                        tier_map.set(
                            *tier,
                            Json::obj([
                                ("triangles", ft.get("triangles").cloned().unwrap_or(Json::Null)),
                                ("texture_kb", ft.get("texture_kb").cloned().unwrap_or(Json::Null)),
                            ]),
                        );
                    }
                }
                row.set("tiers", tier_map);
                subjects_obj.set(*name, row);
            }
            summary.set("subjects", subjects_obj);
            let gi_info = run.m.json("gi_info", empty_obj())?;
            summary.set("gi_info", gi_info.get("runtime").cloned().unwrap_or(Json::Null));
            run.m.close();
            Ok(cam)
        })();
        let (_, log) = eng.stop()?;
        val_errors = ProcEngine::validation_errors(&log);
        game_cam_out = Some(res?);
    }

    t.check(
        val_errors == Some(0),
        format!("zero validation errors at shutdown ({val_errors:?})"),
    );
    summary.set(
        "validation_errors",
        val_errors.map_or(Json::Null, |n| Json::Num(n as f64)),
    );
    let cam = game_cam_out.expect("returned ok");
    let sheet_path = compose(&out, &tiles, &summary, &cam)?;
    summary.set("sheet", Json::Str(rel(&sheet_path)));
    std::fs::write(out.join("benchmark_t3_m4.json"), format!("{}\n", scrub(&summary).to_pretty()))
        .map_err(|e| format!("benchmark_t3_m4.json: {e}"))?;
    std::fs::write(out.join("t3_summary.json"), summary.to_pretty())
        .map_err(|e| format!("t3_summary.json: {e}"))?;
    t.cx.say(format!("sheet: {}", sheet_path.display()));
    t.finish("fidelity T3 checked".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gameplay_shot_reads_camera_fields() {
        let gm = parse_gameplay_shot("pitch 42 deg, yaw -15.5 deg, 14 m, fov 45 deg, 1280x720").unwrap();
        assert_eq!(gm.pitch, 42.0);
        assert_eq!(gm.yaw, -15.5);
        assert_eq!(gm.distance, 14.0);
        assert_eq!(gm.fov, 45.0);
        assert_eq!(gm.viewport, [1280, 720]);
        assert!(parse_gameplay_shot("bad string").is_err());
    }

    #[test]
    fn fit_and_game_shot_match_studio_math() {
        let lo = [-0.5, 0.0, -0.5];
        let hi = [0.5, 1.5, 0.5];
        let close = fit(lo, hi, FIT_AZ, FIT_EL, FIT_FOV, 1.0, FIT_MARGIN);
        assert!((close.target[1] - 0.75).abs() < 1e-6);
        assert!(close.eye[2] > close.target[2] && close.eye[1] > close.target[1]);
        assert_eq!(close.fov_y_deg, FIT_FOV);
        let cam = GameCam { pitch: 42.0, yaw: 0.0, distance: 14.0, fov: 45.0, viewport: [1280, 720] };
        let (shot, crop, scale) = game_shot(lo, hi, &cam);
        assert!(CROP_CLASSES.contains(&crop));
        assert_eq!(scale, 1.0);
        assert!(shot.fov_y_deg > 0.0 && shot.fov_y_deg < cam.fov);
    }

    #[test]
    fn fx_textures_generate_expected_png_sizes() {
        let dir = std::env::temp_dir().join(format!("specula_fidelity_fx_{}", std::process::id()));
        let _ = remove_tree(&dir);
        make_fx(&dir).unwrap();
        for (name, side) in [
            ("moss_patch.png", 128),
            ("lichen.png", 128),
            ("grime.png", 128),
            ("stain.png", 128),
            ("scuffs.png", 128),
            ("leaf.png", 64),
        ] {
            let img = decode_png_rgba(&dir.join(name)).unwrap();
            assert_eq!((img.width, img.height), (side, side), "{name}");
        }
        let _ = remove_tree(&dir);
    }

    #[test]
    fn image_delta_measures_luma_change() {
        let dir = std::env::temp_dir().join(format!("specula_fidelity_delta_{}", std::process::id()));
        let _ = remove_tree(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("a.png");
        let pb = dir.join("b.png");
        let a = vec![200u8, 200, 200, 255, 100, 100, 100, 255];
        let b = vec![100u8, 100, 100, 255, 100, 100, 100, 255];
        encode_rgba_png(&pa, 2, 1, &a).unwrap();
        encode_rgba_png(&pb, 2, 1, &b).unwrap();
        let d = image_delta(&pa, &pb).unwrap().unwrap();
        let _ = remove_tree(&dir);
        assert_eq!(d.get("changed_share").and_then(Json::as_f64), Some(0.5));
        assert_eq!(d.get("mean_luma_delta").and_then(Json::as_f64), Some(50.0));
        assert_eq!(d.get("max_luma_delta").and_then(Json::as_f64), Some(100.0));
        assert_eq!(d.get("pixels").and_then(Json::as_u64), Some(2));
    }

    #[test]
    fn scrub_strips_absolute_paths_but_keeps_stage_paths() {
        let input = Json::parse(
            r#"{"win":"C:\\foo\\bar.png","unix":"/tmp/baz.json","stage":"/stage/lantern_t3","list":["/x/y.png"]}"#,
        )
        .unwrap();
        let out = scrub(&input);
        assert_eq!(text(&out, "win"), Some("<out>/bar.png"));
        assert_eq!(text(&out, "unix"), Some("<out>/baz.json"));
        assert_eq!(text(&out, "stage"), Some("/stage/lantern_t3"));
        assert_eq!(text(&out, "list.0"), Some("<out>/y.png"));
    }

    #[test]
    fn font_and_blit_compose_valid_pixels() {
        let mut buf = vec![0u8; 40 * 12 * 4];
        draw_text(&mut buf, 40, 2, 2, "T3 x2", [255, 200, 100]);
        assert!(buf.as_chunks::<4>().0.contains(&[255, 200, 100, 255]));
        let src = png::Image { width: 1, height: 1, rgba: vec![10, 20, 30, 255] };
        blit_nn(&mut buf, 40, 0, 0, &src, 2, 2);
        assert_eq!(&buf[0..4], &[10, 20, 30, 255]);
        assert_eq!(&buf[(40 + 1) * 4..(40 + 1) * 4 + 4], &[10, 20, 30, 255]);
    }

    #[test]
    fn plural_and_thousands_formatting() {
        assert_eq!(plural(1, "DECAL"), "1 DECAL");
        assert_eq!(plural(0, "DECAL"), "0 DECALS");
        assert_eq!(plural(3, "EFFECT"), "3 EFFECTS");
        assert_eq!(fmt_commas(999), "999");
        assert_eq!(fmt_commas(1234), "1,234");
        assert_eq!(fmt_commas(1_234_567), "1,234,567");
    }
}
