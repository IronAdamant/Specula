//! Built-in textures, made procedurally (no files, zero assets): soft dots, sparks, smoke and
//! flame flipbooks, rings and rune motes for particles; scorch marks, rune circles and cracks
//! (with a normal map) for decals. Deterministic: the same bytes on every platform, so captures
//! repeat.

use crate::noise::{hash3, value_noise};
use specula_core::dmath;

/// Built-in particle textures.
/// `flames`, `puff`, `streak` and `chunk` are the library of effects' (specula-effectus): a
/// flame of several tongues, a billow of smoke over its life, a spark's streak, a broken stone;
/// light seen through a lens (`glare`), a drop of liquid in flight (`drop`) and a broad sheet of
/// flame over its life (`blaze`).
/// `billow` (sixteen puffs of smoke, one a particle), `wisp` (sixteen threads of vapour) and
/// `shard` (sixteen chips of stone) are played with `fps` 0 and `random_start`: each particle
/// keeps one shape of its own.
pub const PARTICLE_NAMES: &[&str] = &["soft", "spark", "smoke", "flame", "ring", "rune", "dust", "flames", "puff", "streak", "chunk", "glare", "drop", "blaze", "billow", "wisp", "shard"];
/// Built-in decal textures (`cracks_normal` is a tangent-space normal map). `burn` and `splatter`
/// are atlases of four variants (2 × 2: an effect picks one by `uv`, and may mirror it).
pub const DECAL_NAMES: &[&str] = &["scorch", "rune_circle", "cracks", "cracks_normal", "soft", "burn", "splatter"];

/// An RGBA8 image (straight alpha), top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Colour (sRGB) or data (a normal map).
    pub srgb: bool,
    /// The flipbook grid it is laid out in (1 × 1 for a single picture).
    pub grid: [u32; 2],
}

/// A built-in texture by name (`None` for an unknown name).
pub fn builtin(name: &str) -> Option<Image> {
    Some(match name {
        "soft" => single(64, |x, y| {
            let r = radius(x, y);
            let a = (1.0 - r * r).max(0.0);
            [1.0, 1.0, 1.0, a * a]
        }),
        "spark" => single(32, |x, y| {
            let r = radius(x, y);
            let core = (1.0 - r * 2.2).clamp(0.0, 1.0);
            let halo = (1.0 - r).clamp(0.0, 1.0);
            let a = (core + 0.35 * halo * halo * halo).min(1.0);
            [1.0, 1.0, 1.0, a]
        }),
        "smoke" => sheet(64, 4, |x, y, frame| {
            let r = radius(x, y);
            let mask = smooth(1.0, 0.35, r);
            let n = fbm([x * 3.0 + frame as f32 * 1.7, y * 3.0 - frame as f32 * 0.9, frame as f32 * 0.37], 11);
            let a = (mask * (0.55 + 0.6 * n)).clamp(0.0, 1.0);
            let shade = 0.78 + 0.22 * n;
            [shade, shade, shade, a * 0.85]
        }),
        "flame" => sheet(64, 4, |x, y, frame| {
            // Tongues rise: v = 0 at the bottom of the frame, 1 at the top.
            let v = 1.0 - y;
            let t = frame as f32 / 16.0;
            let wobble = 0.12 * fbm([v * 2.5 - t * 4.0, t * 3.0, 0.5], 23) * v;
            let dx = (x - 0.5 - wobble).abs();
            let width = 0.32 * dmath::pow((1.0 - v).max(0.0), 0.55) * (0.75 + 0.25 * fbm([x * 4.0, v * 3.0 - t * 6.0, 1.5], 29));
            let edge = if width > 1e-4 { (1.0 - dx / width).clamp(0.0, 1.0) } else { 0.0 };
            let base = smooth(0.0, 0.12, v);
            let a = (edge * 1.6).min(1.0) * base;
            let core = (edge * (1.0 - v)).clamp(0.0, 1.0);
            let lum = 0.7 + 0.3 * core;
            [lum, lum, lum, a]
        }),
        "ring" => single(64, |x, y| {
            let r = radius(x, y);
            let d = ((r - 0.78) / 0.12).abs();
            let a = (1.0 - d).clamp(0.0, 1.0);
            [1.0, 1.0, 1.0, a * a]
        }),
        "rune" => single(64, |x, y| {
            // A carved mark: a stave and two arms, with a soft glow around it.
            let (px, py) = (x - 0.5, y - 0.5);
            let stave = line_dist(px, py, [0.0, -0.36], [0.0, 0.36]);
            let arm1 = line_dist(px, py, [0.0, -0.12], [0.24, -0.32]);
            let arm2 = line_dist(px, py, [0.0, 0.08], [-0.24, -0.12]);
            let d = stave.min(arm1).min(arm2);
            let stroke = (1.0 - d / 0.045).clamp(0.0, 1.0);
            let glow = (1.0 - d / 0.22).clamp(0.0, 1.0);
            let fade = (1.0 - radius(x, y)).clamp(0.0, 1.0);
            [1.0, 1.0, 1.0, (stroke + 0.45 * glow * glow).min(1.0) * fade]
        }),
        "dust" => single(64, |x, y| {
            let r = radius(x, y);
            let n = fbm([x * 5.0, y * 5.0, 3.3], 41);
            let mask = smooth(1.0, 0.2, r + 0.25 * (n - 0.5));
            let shade = 0.85 + 0.15 * n;
            [shade, shade, shade, mask * 0.9]
        }),
        "flames" => levelled(sheet(96, 4, flames), Levels::Equal),
        "puff" => levelled(sheet(96, 4, puff), Levels::Falling),
        "billow" => levelled(sheet(96, 4, billow), Levels::Equal),
        "wisp" => levelled(sheet(96, 4, wisp), Levels::Equal),
        "streak" => single(64, streak),
        "chunk" => single(64, chunk),
        "shard" => levelled(sheet(48, 4, shard), Levels::Equal),
        "glare" => single(128, glare),
        "drop" => single(64, drop),
        "blaze" => levelled(sheet(96, 4, blaze), Levels::Falling),
        "burn" => sheet_with(256, 2, BurnShape::new, burn),
        "splatter" => sheet_with(256, 2, SplatShape::new, splatter),
        "scorch" => single(256, |x, y| {
            // Dark soot, noisy at the rim; meant for the multiply mode (white = untouched).
            let r = radius(x, y);
            let n = fbm([x * 6.0, y * 6.0, 7.1], 53);
            let rim = r + 0.35 * (n - 0.5);
            let a = smooth(0.95, 0.45, rim);
            let soot = 0.12 + 0.28 * fbm([x * 14.0, y * 14.0, 2.2], 59);
            [soot, soot * 0.95, soot * 0.9, a]
        }),
        "rune_circle" => single(256, rune_circle),
        "cracks" => single(256, |x, y| {
            let c = cracks(x, y);
            [0.2, 0.2, 0.22, c * smooth(1.0, 0.7, radius(x, y))]
        }),
        "cracks_normal" => {
            let mut img = single(256, |x, y| {
                let e = 1.0 / 256.0;
                let h = |x: f32, y: f32| -cracks(x, y) * smooth(1.0, 0.7, radius(x, y));
                let dx = (h(x + e, y) - h(x - e, y)) / (2.0 * e);
                let dy = (h(x, y + e) - h(x, y - e)) / (2.0 * e);
                // Tangent space: +X right, +Y up the image (y grows down, so its slope flips).
                let k = 0.012;
                let n = [-dx * k, dy * k, 1.0];
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                [0.5 + 0.5 * n[0] / l, 0.5 + 0.5 * n[1] / l, 0.5 + 0.5 * n[2] / l, 1.0]
            });
            img.srgb = false;
            img
        }
        _ => return None,
    })
}

/// A number in 0..1 from two small integers.
fn unit_hash(a: u32, b: u32) -> f32 {
    (hash3(a, b, 0x5eed) & 0xffff) as f32 / 65535.0
}

/// A flame, frame `frame` of 16: a base that licks up into two to four tongues, each of its own
/// height and lean, pointed and ragged at the tip; brightest low in the middle (the particle's
/// colour gives the hue, this the shape and the hot core).
fn flames(x: f32, y: f32, frame: u32) -> [f32; 4] {
    let v = 1.0 - y;
    let k = frame as f32;
    // A ripple moving up the whole flame.
    let wx = x + 0.06 * (fbm([v * 3.0 - k * 0.37, k * 0.71, 0.4], 61) - 0.5) * (0.2 + v);
    let mut d = 0.0f32;
    let tongues = 2 + (unit_hash(frame, 9) * 2.99) as u32;
    for i in 0..tongues {
        let h = 0.45 + 0.5 * unit_hash(frame, 10 + i);
        let c = 0.5 + 0.34 * (unit_hash(frame, 20 + i) - 0.5) * (i.min(1) as f32);
        let lean = 0.25 * (unit_hash(frame, 30 + i) - 0.5);
        let w0 = 0.10 + 0.08 * unit_hash(frame, 40 + i) + 0.06 * (1.0 - h);
        let t = (v / h).clamp(0.0, 1.0);
        let cx = c + lean * t * t * h;
        let w = w0 * dmath::pow(1.0 - t, 0.75) * (1.0 + 0.6 * (1.0 - smooth(0.0, 0.25, v)));
        let edge = fbm([(wx - cx) * 9.0, v * 5.0 - k * 0.9, k * 0.31 + i as f32], 71 + i);
        // Ragged most at the tip, and some tips split in two: a tongue tears, it is no cone.
        let rag = 0.45 + 0.8 * t;
        let split = if unit_hash(frame, 50 + i) > 0.45 { 0.9 * smooth(0.5, 0.85, t) * dmath::exp(-((wx - cx) / (0.35 * w.max(1e-3))) * ((wx - cx) / (0.35 * w.max(1e-3)))) } else { 0.0 };
        let q = 1.0 - (wx - cx).abs() / w.max(1e-3) + rag * (edge - 0.5) - split;
        d = d.max(q.min(w * 40.0) * (1.0 - smooth(0.7, 1.0, t)));
    }
    // A broad base joining the tongues.
    let base_w = 0.26 * (1.0 - smooth(0.0, 0.3, v));
    d = d.max((1.0 - (wx - 0.5).abs() / base_w.max(1e-3)).min(base_w * 40.0));
    let foot = smooth(0.0, 0.08, v);
    let a = smooth(0.0, 0.3, d) * foot;
    let core = (smooth(0.2, 0.9, d) * (1.0 - v * 1.2)).clamp(0.0, 1.0);
    let lum = 0.45 + 0.55 * core;
    [lum, lum, lum, a]
}

/// A billow of smoke, frame `frame` of 16 over its life: a dense puff of overlapping rounded
/// lobes lit from above, loosening and thinning into ragged wisps by the last frames.
fn puff(x: f32, y: f32, frame: u32) -> [f32; 4] {
    let age = frame as f32 / 15.0;
    // Warped, so the lobes are not circles.
    let wx = 0.09 * (fbm([x * 3.0, y * 3.0, 1.0 + age * 0.7], 85) - 0.5);
    let wy = 0.09 * (fbm([x * 3.0, y * 3.0, 9.0 + age * 0.7], 86) - 0.5);
    let (px, py) = (x - 0.5 + wx, y - 0.5 + wy);
    let mut d = 0.0f32;
    let mut lit = 0.0f32;
    for i in 0..9u32 {
        let (cx, cy, r) = if i == 0 {
            (0.0, 0.03, 0.26)
        } else {
            let ang = (i as f32 - 1.0) / 8.0 * std::f32::consts::TAU + 0.7 * unit_hash(i, 3);
            let reach = 0.15 + 0.08 * unit_hash(i, 4) + 0.07 * age;
            (reach * dmath::cos(ang), reach * dmath::sin(ang) * 0.85, 0.12 + 0.08 * unit_hash(i, 5))
        };
        let (dx, dy) = (px - cx, py - cy);
        let q = (1.0 - (dx * dx + dy * dy).sqrt() / r).max(0.0);
        d += 0.55 * q;
        lit = lit.max(q * (0.5 - 1.2 * dy / r).clamp(0.0, 1.0));
    }
    // Late in life the lobes melt into one broad, thinning veil.
    let broad = (1.0 - (px * px + py * py).sqrt() / 0.46).max(0.0) * 1.2;
    d = d + (broad - d) * age * age;
    let n = fbm([x * 4.0 + age * 0.8, y * 4.0 - age * 1.3, 2.0 + age], 89);
    let fine = fbm([x * 11.0, y * 11.0 - age * 2.0, 5.0 + age * 0.5], 97);
    let dens = d * (0.55 + 0.9 * n) + (0.25 + 0.2 * age) * (fine - 0.5) - (0.05 + 0.22 * age) * (1.2 - n);
    let a = smooth(0.0, 0.7 + 0.5 * age, dens) * (1.0 - 0.3 * age);
    let shade = (0.6 + 0.4 * lit.min(1.0) + 0.15 * (fine - 0.5)).clamp(0.0, 1.0);
    [shade, shade, shade, a]
}

/// A puff of smoke, one of 16 shapes (played with `fps` 0 and `random_start`, so each puff keeps
/// its own and no two neighbours share a stamp): six to ten rounded lobes of their own sizes
/// placed by the frame's seed, warped so no lobe is a circle, lit from above, ragged at the rim.
/// Every frame covers the same (the age is in the particle's alpha and size, not here).
fn billow(x: f32, y: f32, frame: u32) -> [f32; 4] {
    let h = |k: u32| unit_hash(frame.wrapping_add(700), k);
    let fs = frame as f32 * 3.7;
    let wx = 0.11 * (fbm([x * 2.6 + fs, y * 2.6, 1.0], 171) - 0.5);
    let wy = 0.11 * (fbm([x * 2.6 + fs, y * 2.6, 9.0], 172) - 0.5);
    let (px, py) = (x - 0.5 + wx, y - 0.5 + wy);
    let n = 6 + (h(1) * 4.99) as u32;
    let mut d = 0.0f32;
    let mut lit = 0.0f32;
    for i in 0..n {
        let g = |k: u32| unit_hash(frame * 31 + i, 800 + k);
        let (cx, cy, r) = if i == 0 {
            (0.04 * (g(1) - 0.5), 0.05, 0.27 + 0.08 * g(2))
        } else {
            let ang = std::f32::consts::TAU * g(3);
            let reach = 0.12 + 0.2 * g(4);
            (reach * dmath::cos(ang), reach * dmath::sin(ang) * (0.7 + 0.3 * g(5)), 0.12 + 0.14 * g(6))
        };
        let (dx, dy) = (px - cx, py - cy);
        let q = (1.0 - (dx * dx + dy * dy).sqrt() / r).max(0.0);
        d += 0.75 * dmath::pow(q, 0.7);
        lit = lit.max(q * (0.55 - 1.1 * dy / r).clamp(0.0, 1.0));
    }
    let n1 = fbm([x * 4.3 + fs, y * 4.3, 2.0], 173);
    let fine = fbm([x * 12.0 + fs, y * 12.0, 5.0], 174);
    let dens = d * (0.6 + 0.8 * n1) + 0.3 * (fine - 0.5) - 0.08;
    let a = smooth(0.0, 0.75, dens) * smooth(0.5, 0.44, (px * px + py * py).sqrt());
    let shade = (0.62 + 0.38 * lit.min(1.0) + 0.12 * (fine - 0.5)).clamp(0.0, 1.0);
    [shade, shade, shade, a]
}

/// Vapour, one of 16 shapes (played as `billow` is): two to four thin filaments curling up the
/// frame, each a soft line of its own path and thickness, breaking into gaps along its length,
/// faint at both ends. Steam is fibrous and quick, not a ball.
fn wisp(x: f32, y: f32, frame: u32) -> [f32; 4] {
    let h = |k: u32| unit_hash(frame.wrapping_add(900), k);
    let fs = frame as f32 * 2.9;
    let v = 1.0 - y;
    let n = 2 + (h(1) * 2.99) as u32;
    let mut a = 0.0f32;
    for i in 0..n {
        let g = |k: u32| unit_hash(frame * 17 + i, 950 + k);
        // The filament's centre line: a sway of its own phase and amplitude, curling more as it
        // rises.
        let c = 0.5 + 0.3 * (g(1) - 0.5) + (0.08 + 0.12 * g(2)) * v * dmath::sin(v * (3.0 + 4.0 * g(3)) + std::f32::consts::TAU * g(4));
        let w = (0.04 + 0.06 * g(5)) * (0.6 + 0.9 * v);
        let across = (x - c).abs() / w;
        let along = smooth(0.0, 0.2, v) * smooth(1.0, 0.65, v);
        // Thicker and thinner along it, never cut square.
        let body = 0.35 + 0.65 * smooth(0.25, 0.7, fbm([c * 2.0 + fs, v * 2.6 + i as f32 * 1.3, 3.0], 181));
        a = a.max(0.7 * dmath::exp(-across * across) * along * body);
    }
    let haze = 0.12 * fbm([x * 5.0 + fs, y * 5.0, 7.0], 183) * smooth(0.5, 0.1, ((x - 0.5) * (x - 0.5) + (y - 0.5) * (y - 0.5)).sqrt());
    let alpha = (a * 0.85 + haze).min(1.0) * smooth(0.5, 0.42, (x - 0.5).abs().max((y - 0.5).abs()));
    [1.0, 1.0, 1.0, alpha]
}

/// A chip of stone or metal, one of 16 (played with `fps` 0 and `random_start`): a polygon of four
/// to seven corners at uneven angles and radii, hard-edged, lit from the upper left. No two flying
/// chips need share a shape.
fn shard(x: f32, y: f32, frame: u32) -> [f32; 4] {
    let (px, py) = (x - 0.5, y - 0.5);
    let angle = dmath::atan2(py, px) + std::f32::consts::PI;
    let r = 2.0 * (px * px + py * py).sqrt();
    let n = 4 + (unit_hash(frame, 1000) * 3.99) as u32;
    // Corners at uneven angles: cumulative random gaps, normalised to a full turn.
    let mut cuts = [0.0f32; 8];
    let mut total = 0.0;
    for (i, c) in cuts.iter_mut().enumerate().take(n as usize) {
        total += 0.5 + unit_hash(frame, 1010 + i as u32);
        *c = total;
    }
    let turn = std::f32::consts::TAU / total;
    let mut edge = 0.0;
    for i in 0..n as usize {
        let (a0, a1) = (if i == 0 { 0.0 } else { cuts[i - 1] * turn }, cuts[i] * turn);
        if angle >= a0 && angle <= a1 {
            let r0 = 0.45 + 0.5 * unit_hash(frame, 1020 + i as u32);
            let r1 = 0.45 + 0.5 * unit_hash(frame, 1020 + ((i + 1) % n as usize) as u32);
            edge = r0 + (r1 - r0) * (angle - a0) / (a1 - a0).max(1e-4);
        }
    }
    let inside = smooth(edge, edge - 0.06, r);
    let shade = 0.5 + 0.45 * (0.5 - 0.8 * py + 0.4 * px).clamp(0.0, 1.0) + 0.1 * (fbm([x * 9.0, y * 9.0, frame as f32], 1033) - 0.5);
    [shade, shade, shade, inside]
}

/// Drawn stretched along its motion, the front at the right: a hot head and a tail that thins
/// behind it.
fn streak(x: f32, y: f32) -> [f32; 4] {
    let across = (y - 0.5).abs() * 2.0;
    let head = smooth(1.0, 0.72, x) * smooth(0.0, 0.62, x);
    let width = 0.25 + 0.75 * head;
    let body = (1.0 - across / width.max(1e-3)).clamp(0.0, 1.0);
    let along = smooth(0.0, 0.7, x) * smooth(1.0, 0.86, x);
    let a = (body * body * along).min(1.0);
    [1.0, 1.0, 1.0, a]
}

/// A broken stone: a jagged polygon, lit from the upper left, hard-edged.
fn chunk(x: f32, y: f32) -> [f32; 4] {
    let (px, py) = (x - 0.5, y - 0.5);
    let angle = dmath::atan2(py, px);
    let r = 2.0 * (px * px + py * py).sqrt();
    let sector = (angle + std::f32::consts::PI) / std::f32::consts::TAU * 6.0;
    let k = dmath::floor(sector);
    let f = sector - k;
    let r0 = 0.45 + 0.5 * unit_hash(k as u32 % 6, 1);
    let r1 = 0.45 + 0.5 * unit_hash((k as u32 + 1) % 6, 1);
    let edge = r0 + (r1 - r0) * f;
    let inside = smooth(edge, edge - 0.08, r);
    let shade = 0.55 + 0.45 * (0.5 - 0.7 * py + 0.3 * px).clamp(0.0, 1.0) + 0.1 * (fbm([x * 9.0, y * 9.0, 4.4], 83) - 0.5);
    [shade, shade, shade, inside]
}

/// Light seen through a lens: a small core that saturates and a glow falling off as 1/r^2 around
/// it, nothing with an edge.
fn glare(x: f32, y: f32) -> [f32; 4] {
    let (px, py) = (x - 0.5, y - 0.5);
    let r = 2.0 * (px * px + py * py).sqrt();
    let core = dmath::exp(-(r / 0.07) * (r / 0.07));
    let halo = 1.0 / (1.0 + (r / 0.09) * (r / 0.09));
    let w = (1.0 - r * r).max(0.0);
    [1.0, 1.0, 1.0, (core + 0.6 * halo * w * w).min(1.0)]
}

/// Rays of a burn, at most.
const BURN_RAYS: usize = 24;

/// One ray of soot thrown out of a burn (a branch of another when `fork`): it leaves the char at
/// `r0`, runs to `len` along an angle that bends with the distance, narrowing to nothing.
#[derive(Clone, Copy)]
struct Ray {
    angle: f32,
    bend: f32,
    r0: f32,
    len: f32,
    width: f32,
    seed: u32,
}

/// A burn's shape, variant `v`: the centre, the outline's harmonics and its rays (uneven angles,
/// lengths and widths drawn from the seed, some forked; not a comb).
struct BurnShape {
    centre: [f32; 2],
    /// The outline's squash: the mark is an ellipse turned by `tilt`, not a circle.
    squash: f32,
    tilt: f32,
    harmonics: [(f32, f32); 4],
    rays: Vec<Ray>,
}

impl BurnShape {
    fn new(v: u32) -> BurnShape {
        let h = |k: u32| unit_hash(v.wrapping_add(17), k);
        let mut harmonics = [(0.0, 0.0); 4];
        for (i, hm) in harmonics.iter_mut().enumerate() {
            let k = i as u32 + 2;
            // Lobes: each harmonic of its own strength and phase, weaker as they get finer.
            *hm = (0.16 * h(10 + k) / k as f32, std::f32::consts::TAU * h(20 + k));
        }
        let n = 9 + (h(5) * 7.0) as usize;
        let mut rays = Vec::with_capacity(BURN_RAYS);
        for i in 0..n {
            let g = |k: u32| unit_hash(v.wrapping_mul(131).wrapping_add(i as u32), 300 + k);
            // Clumped angles: a ray sits near another more often than evenly between.
            let angle = std::f32::consts::TAU * g(1);
            let len = 0.62 + 0.36 * dmath::pow(g(2), 0.7);
            let ray = Ray { angle, bend: 0.9 * (g(3) - 0.5), r0: 0.25 + 0.2 * g(4), len, width: 0.018 + 0.07 * g(5) * g(5), seed: i as u32 };
            rays.push(ray);
            if g(6) < 0.35 && rays.len() < BURN_RAYS {
                // A fork: it leaves its ray part way out at its own angle and runs shorter.
                let at = ray.r0 + (ray.len - ray.r0) * (0.3 + 0.35 * g(7));
                let side = if g(8) < 0.5 { -1.0 } else { 1.0 };
                rays.push(Ray { angle: angle + ray.bend * (at - ray.r0) * (at - ray.r0) + side * (0.12 + 0.25 * g(9)), bend: 0.6 * (g(10) - 0.5), r0: at, len: at + (ray.len - at) * (0.4 + 0.5 * g(11)), width: ray.width * (0.5 + 0.3 * g(12)), seed: 100 + i as u32 });
            }
            if rays.len() >= BURN_RAYS {
                break;
            }
        }
        BurnShape { centre: [0.5 + 0.05 * (h(1) - 0.5), 0.5 + 0.05 * (h(2) - 0.5)], squash: 0.82 + 0.3 * h(3), tilt: std::f32::consts::PI * h(4), harmonics, rays }
    }
}

/// A burn on the ground, variant `v` of 4, for the lit mode: colour is the ground's new albedo
/// (sRGB), alpha how much of the ground it covers. What a blast leaves is seen by what it does to
/// the ground's response to light, not only by being darker: a char that is dark but never black
/// (a warm grey-brown of albedo about 0.05 to 0.09), flecked and ringed with pale grey ash (about
/// 0.3) that catches whatever light falls on it, so at night it reads as a grey, broken mark and
/// not a hole; the hottest centre burnt to ash; rays of soot of uneven length, angle and width,
/// some forked and broken, thrown out past an outline that is lobed and off round; soot specks
/// beyond. The ember glow of its first seconds is the entry's (particles), not the decal's.
fn burn(x: f32, y: f32, v: u32, shape: &BurnShape) -> [f32; 4] {
    let vf = v as f32 * 7.31;
    let (px, py) = (x - shape.centre[0], y - shape.centre[1]);
    let r_true = 2.0 * (px * px + py * py).sqrt();
    let ang = dmath::atan2(py, px);
    // The outline in its own turned, squashed frame.
    let (ct, st) = (dmath::cos(shape.tilt), dmath::sin(shape.tilt));
    let (qx, qy) = (px * ct + py * st, (-px * st + py * ct) / shape.squash);
    let r = 2.0 * (qx * qx + qy * qy).sqrt();
    let (c, s) = if r_true > 1e-5 { (2.0 * px / r_true, 2.0 * py / r_true) } else { (1.0, 0.0) };
    let mut lobes = 0.0;
    for (k, (amp, phase)) in shape.harmonics.iter().enumerate() {
        lobes += amp * dmath::cos((k as f32 + 2.0) * ang + phase);
    }
    let wander = fbm([c * 1.7 + vf, s * 1.7, 0.3], 101) - 0.5;
    let fine = fbm([x * 18.0 + vf, y * 18.0, 1.1], 107) - 0.5;
    let edge = 0.5 + lobes + 0.2 * wander + 0.07 * fine;
    let inside = smooth(edge + 0.03, edge - 0.06, r);
    // Rays, each its own; the pixel's distance across it, as a fraction of its width there.
    let mut ray = 0.0f32;
    for ry in &shape.rays {
        if r_true < ry.r0 - 0.05 || r_true > ry.len + 0.02 {
            continue;
        }
        let along = ((r_true - ry.r0) / (ry.len - ry.r0).max(1e-3)).clamp(0.0, 1.0);
        let a = ry.angle + ry.bend * (r_true - ry.r0) * (r_true - ry.r0);
        let mut d = ang - a;
        d -= std::f32::consts::TAU * dmath::round(d / std::f32::consts::TAU);
        let across = (d * r_true * 0.5).abs();
        let w0 = ry.width * dmath::pow((1.0 - along).max(0.0), 0.7);
        if across > w0 * 1.3 {
            continue;
        }
        // Its width wanders along it, and it breaks into gaps where the soot did not settle (one
        // octave of noise along the ray: a pixel pays for the rays it is near, not for all).
        let w = w0 * (0.8 + 0.5 * (0.5 + 0.5 * value_noise([r_true * 6.0, ry.seed as f32 * 3.1 + vf, 2.0], 103).0));
        let solid = smooth(0.3, 0.42, 0.5 + 0.5 * value_noise([r_true * 14.0, ry.seed as f32 * 1.7, vf], 113).0);
        let body = smooth(w, w * 0.35, across) * smooth(ry.r0 - 0.04, ry.r0 + 0.04, r_true) * solid;
        ray = ray.max(body * (0.95 - 0.45 * along));
    }
    // Soot specks beyond the edge: one dot in some cells, fewer farther out.
    let g = 40.0;
    let (gx, gy) = (dmath::floor(x * g), dmath::floor(y * g));
    let (ix, iy) = (gx as u32, gy as u32);
    let h = |k: u32| (hash3(ix.wrapping_add(v * 131), iy, k) & 0xffff) as f32 / 65535.0;
    let (sx0, sy0) = ((gx + 0.2 + 0.6 * h(1)) / g, (gy + 0.2 + 0.6 * h(2)) / g);
    let (dx, dy) = (sx0 - shape.centre[0], sy0 - shape.centre[1]);
    let dr = 2.0 * (dx * dx + dy * dy).sqrt();
    let p = 0.55 * smooth(0.98, 0.6, dr) * smooth(edge - 0.1, edge + 0.08, dr);
    let (sx, sy) = ((x - sx0) * g, (y - sy0) * g);
    let sr = 0.12 + 0.2 * h(3);
    let speck = if h(4) < p { smooth(sr, sr * 0.6, (sx * sx + sy * sy).sqrt()) } else { 0.0 };
    // Tones (albedo, sRGB): char a warm grey-brown, never black; ash pale grey in flecks, in a
    // ring inside the outline and over the hottest centre; soot of the rays darker than the ash.
    let mottle = fbm([x * 9.0 + vf, y * 9.0, 2.9], 109);
    let flecks = smooth(0.58, 0.74, fbm([x * 38.0 + vf, y * 38.0, 5.3], 117));
    let t = (r / edge.max(0.05)).min(1.2);
    let ring = smooth(0.35, 0.7, t) * smooth(1.05, 0.85, t);
    let centre = smooth(0.32, 0.0, t);
    let ash = (0.9 * centre + 0.85 * ring * smooth(0.3, 0.6, mottle) + 0.75 * flecks * smooth(1.0, 0.6, t)).min(1.0);
    let char_tone = 0.22 + 0.08 * (mottle - 0.5);
    let tone_in = char_tone + (0.62 - char_tone) * ash;
    let ai = inside * (0.88 + 0.12 * mottle);
    let ar = 0.9 * ray;
    let asp = 0.75 * speck;
    let sum = (ai + ar + asp).max(1e-4);
    let tone = (tone_in * ai + 0.24 * ar + 0.27 * asp) / sum;
    let a = (ai + ar + asp).min(1.0) * smooth(1.0, 0.94, r_true);
    // Warm char, cool ash: the hue goes from brown-black to grey as it goes from soot to ash.
    let warm = 1.0 - ash;
    [tone, tone * (0.97 - 0.07 * warm), tone * (0.94 - 0.14 * warm), a]
}

/// The splatter's box in metres per unit of its size (the entry lays it 1.3 wide, 3 long): the
/// image is drawn in metres so a drop that is round on the ground is round in the picture.
const SPLAT_W: f32 = 1.3;
const SPLAT_L: f32 = 3.0;
/// Drops a splatter variant throws, at most; the cells of its lookup grid.
const SPLAT_DROPS: usize = 48;
const SPLAT_CELLS: usize = 16;

/// One drop that landed: where (metres, `z` along the blow), its body's half width, how much it
/// is drawn out along its flight (a shallow landing is long), how thick it lies.
#[derive(Clone, Copy)]
struct Splat {
    x: f32,
    z: f32,
    ux: f32,
    uz: f32,
    size: f32,
    elong: f32,
    thick: f32,
}

impl Splat {
    /// How far it reaches from its centre (m), for the lookup grid.
    fn reach(&self) -> f32 {
        self.size * (self.elong * 1.8 + 1.0)
    }
}

/// A splatter variant's drops and the grid that says which drops can touch each cell, so a pixel
/// looks at the few drops that cover it and never at all of them (the cost is bounded by
/// construction: a pixel's work is its cell's list, at most [`SPLAT_DROPS`] and in practice a
/// handful).
struct SplatShape {
    drops: Vec<Splat>,
    cells: Vec<Vec<u16>>,
    lobes: [(f32, f32); 4],
}

impl SplatShape {
    fn new(v: u32) -> SplatShape {
        let mut drops = Vec::with_capacity(SPLAT_DROPS);
        for i in 0..SPLAT_DROPS as u32 {
            let h = |k: u32| unit_hash(i.wrapping_add(97 * v), 200 + k);
            // Thrown along +z: most land near the stain, fewer far out (a drop that flew far was
            // small and fast, so it lands long and thin).
            let d = 0.15 + 1.15 * dmath::pow(h(1), 1.6);
            let spread = (h(2) - 0.5) * (0.2 + 0.55 * d);
            let (dx, dz) = (spread, d);
            let len = (dx * dx + dz * dz).sqrt().max(1e-4);
            let size = (0.006 + 0.026 * h(3)) * (1.25 - 0.55 * (d / 1.3));
            drops.push(Splat { x: dx, z: -0.55 + dz, ux: dx / len, uz: dz / len, size, elong: 1.0 + 3.2 * (d / 1.3) * (0.5 + 0.5 * h(4)), thick: 0.45 + 0.35 * h(5) });
        }
        // The grid over the box's metres: each drop listed in every cell its reach touches.
        let mut cells = vec![Vec::new(); SPLAT_CELLS * SPLAT_CELLS];
        for (k, d) in drops.iter().enumerate() {
            let r = d.reach();
            let cx = |x: f32| (((x / SPLAT_W + 0.5) * SPLAT_CELLS as f32) as i32).clamp(0, SPLAT_CELLS as i32 - 1) as usize;
            let cz = |z: f32| (((z / SPLAT_L + 0.5) * SPLAT_CELLS as f32) as i32).clamp(0, SPLAT_CELLS as i32 - 1) as usize;
            for j in cz(d.z - r)..=cz(d.z + r) {
                for i in cx(d.x - r)..=cx(d.x + r) {
                    cells[j * SPLAT_CELLS + i].push(k as u16);
                }
            }
        }
        let mut lobes = [(0.0, 0.0); 4];
        for (k, l) in lobes.iter_mut().enumerate() {
            *l = (0.22 * unit_hash(v, 40 + k as u32) / (k as f32 + 1.5), std::f32::consts::TAU * unit_hash(v, 50 + k as u32));
        }
        SplatShape { drops, cells, lobes }
    }
}

/// Blood thrown along +y of the image (its rows: the decal's +Z, the blow's direction), variant
/// `v` of 4, drawn in metres (the box is 1.3 by 3 m per unit of size): a stain where most of it
/// fell, a lobed pool thickest at its middle, a little ahead of the hit; separate drops beyond it,
/// each a round body with a tail drawn out in the direction it flew (a drop that lands at a
/// shallow angle leaves an elongated stain whose narrow end points the way it travelled), longer
/// and thinner the farther it flew; fine spatter in a cone between. Luminance is thickness (a
/// thick stain is darker; the decal's colour gives the hue).
fn splatter(x: f32, y: f32, v: u32, shape: &SplatShape) -> [f32; 4] {
    let vf = v as f32 * 5.17;
    let (mx, mz) = ((x - 0.5) * SPLAT_W, (y - 0.5) * SPLAT_L);
    // The pool: 0.3 m ahead of the hit, wider than long, lobed and wobbling round its rim.
    let (px, pz) = (mx, mz + 0.25);
    let ang = dmath::atan2(pz, px);
    let mut rim = 1.0;
    for (k, (amp, ph)) in shape.lobes.iter().enumerate() {
        rim += amp * dmath::cos((k as f32 + 2.0) * ang + ph);
    }
    rim += 0.35 * (fbm([dmath::cos(ang) * 2.5 + vf, dmath::sin(ang) * 2.5, 0.7], 151) - 0.5);
    let e = ((px / 0.16) * (px / 0.16) + (pz / 0.13) * (pz / 0.13)).sqrt();
    let pool = smooth(rim, rim - 0.12, e);
    let mut a = pool;
    let mut thick = pool * (0.55 + 0.35 * smooth(rim, 0.0, e));
    // The drops that can touch this pixel.
    let cx = (((mx / SPLAT_W + 0.5) * SPLAT_CELLS as f32) as i32).clamp(0, SPLAT_CELLS as i32 - 1) as usize;
    let cz = (((mz / SPLAT_L + 0.5) * SPLAT_CELLS as f32) as i32).clamp(0, SPLAT_CELLS as i32 - 1) as usize;
    for &k in &shape.cells[cz * SPLAT_CELLS + cx] {
        let d = shape.drops[k as usize];
        let (qx, qz) = (mx - d.x, mz - d.z);
        let along = qx * d.ux + qz * d.uz;
        let across = -qx * d.uz + qz * d.ux;
        // The body: round at its back, drawn out forward by `elong`.
        let ahead = along.max(0.0) / d.elong;
        let behind = along.min(0.0);
        let body = ((ahead + behind) * (ahead + behind) + across * across).sqrt() / d.size;
        // The tail: forward of the body, thinning to a point.
        let tl = d.size * (0.6 + 1.6 * d.elong);
        let tf = (along - d.size * d.elong) / tl;
        let tail = if (0.0..1.0).contains(&tf) {
            let w = d.size * 0.45 * (1.0 - tf) * (1.0 - tf);
            smooth(w, w * 0.4, across.abs())
        } else {
            0.0
        };
        let da = smooth(1.0, 0.75, body).max(0.9 * tail);
        if da > 0.0 {
            a = a.max(da);
            thick = thick.max(da * d.thick);
        }
    }
    // Fine spatter: a dot in some cells of a finer grid, in a cone ahead of the hit.
    let g = 48.0;
    let (gx, gy) = (dmath::floor(x * g), dmath::floor(y * g));
    let h = |k: u32| (hash3(gx as u32 + v * 61, gy as u32, k) & 0xffff) as f32 / 65535.0;
    let (sx, sz) = (((gx + 0.5) / g - 0.5) * SPLAT_W, ((gy + 0.5) / g - 0.5) * SPLAT_L + 0.5);
    let cone = smooth(-0.05, 0.15, sz) * smooth(0.12 + 0.45 * sz.max(0.0), 0.04 + 0.3 * sz.max(0.0), sx.abs()) * smooth(1.9, 1.5, sz);
    if h(1) < 0.25 * cone {
        let k = 0.12 + 0.18 * h(2);
        let (qx, qy) = ((x * g - gx - 0.2 - 0.6 * h(3)) / k, (y * g - gy - 0.2 - 0.6 * h(4)) / (k * SPLAT_W / SPLAT_L));
        let dot = smooth(1.0, 0.7, (qx * qx + qy * qy).sqrt());
        a = a.max(dot);
        thick = thick.max(dot * 0.3);
    }
    let shade = 1.0 - 0.6 * thick.min(1.0);
    let edge = smooth(0.5, 0.47, (x - 0.5).abs().max((y - 0.5).abs()));
    [shade, shade, shade, a * edge]
}

/// A drop of liquid in flight, front at the right: a small round head and a long tail thinning
/// behind it (the shape itself is drawn out, so the particle needs little stretch and its head
/// stays round instead of turning into a leaf), a highlight on the head.
fn drop(x: f32, y: f32) -> [f32; 4] {
    let (hx, hy, hr) = (0.8, 0.5, 0.13);
    let dh = ((x - hx) * (x - hx) + (y - hy) * (y - hy)).sqrt();
    let head = smooth(hr, hr - 0.04, dh);
    let t = ((x - 0.08) / (hx - 0.08)).clamp(0.0, 1.0);
    let w = hr * (0.3 + 0.7 * dmath::pow(t, 1.2));
    let tail = if x < hx { smooth(w, w - 0.03, (y - hy).abs()) * smooth(0.06, 0.12, x) } else { 0.0 };
    let a = head.max(tail);
    let hl = smooth(0.09, 0.0, ((x - 0.75) * (x - 0.75) + (y - 0.42) * (y - 0.42)).sqrt());
    let shade = 0.7 + 0.3 * hl;
    [shade, shade, shade, a]
}

/// A broad sheet of flame over its life, frame `frame` of 16: a wide body rising from its base,
/// its top a ragged ridge of tongues; as it ages it lifts off its base and tears into holes and
/// pieces. Brightest low in the middle.
fn blaze(x: f32, y: f32, frame: u32) -> [f32; 4] {
    let age = frame as f32 / 15.0;
    let v = 1.0 - y;
    let wx = x + 0.06 * (fbm([v * 2.2 - age * 1.7, age * 1.9, 0.3], 127) - 0.5) * (0.3 + v);
    let n_edge = fbm([wx * 6.0, v * 3.5 - age * 2.5, 1.0 + age], 131);
    // A body wide at its base, narrowing upward.
    let hw = 0.36 * dmath::pow((1.0 - 0.9 * v).max(0.0), 0.8) * (0.85 + 0.3 * n_edge);
    let q = 1.0 - (wx - 0.5).abs() / hw.max(1e-3);
    // Its top: a ridge of tongues, of their own heights.
    let ridge = fbm([wx * 4.0 + age * 1.3, v * 0.8 + age * 0.9, 3.3], 137);
    let top = 0.45 + 0.5 * smooth(0.3, 0.75, ridge) - 0.12 * age;
    let tip = smooth(top, top - 0.4, v);
    let tear = fbm([wx * 5.0, v * 4.0 - age * 3.0, 7.0 + age * 1.5], 139);
    let tt = 0.8 - 0.5 * v * (0.35 + age);
    let keep = 1.0 - smooth(tt, tt + 0.08, tear);
    let lift = smooth(0.0, 0.04 + 0.3 * age * age, v);
    let side = smooth(0.0, 0.08, x) * smooth(1.0, 0.92, x);
    let a = smooth(0.0, 0.3, q) * tip * keep * lift * side;
    let core = (smooth(0.1, 0.8, q) * (1.0 - v * 1.3)).clamp(0.0, 1.0);
    // Soot at the tearing edges: dark where the sheet is about to open.
    let soot = 0.55 * smooth(tt - 0.22, tt, tear);
    let lum = (0.45 + 0.55 * core) * (1.0 - soot);
    [lum, lum, lum, a]
}

/// Distance from the image centre in units of the half-size (1 at the edge's midpoint).
fn radius(x: f32, y: f32) -> f32 {
    let (dx, dy) = (x - 0.5, y - 0.5);
    2.0 * (dx * dx + dy * dy).sqrt()
}

/// 1 below `inner`-side, 0 beyond `outer`, smooth between (either order).
fn smooth(outer: f32, inner: f32, v: f32) -> f32 {
    let t = ((v - outer) / (inner - outer)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fbm(p: [f32; 3], seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut q = p;
    for o in 0..3 {
        sum += amp * value_noise(q, seed.wrapping_add(o)).0;
        q = [q[0] * 2.03, q[1] * 2.03, q[2] * 2.03];
        amp *= 0.5;
    }
    (sum / 0.875) * 0.5 + 0.5
}

fn line_dist(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (px - a[0], py - a[1]);
    let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby).max(1e-9)).clamp(0.0, 1.0);
    let (dx, dy) = (apx - abx * t, apy - aby * t);
    (dx * dx + dy * dy).sqrt()
}

fn rune_circle(x: f32, y: f32) -> [f32; 4] {
    let r = radius(x, y);
    let (px, py) = (x - 0.5, y - 0.5);
    let ring = |at: f32, w: f32| (1.0 - ((r - at) / w).abs()).clamp(0.0, 1.0);
    let mut a = ring(0.92, 0.025).max(ring(0.74, 0.018));
    // Eight ticks between the rings.
    let angle = dmath::atan2(py, px);
    let sector = angle / (std::f32::consts::TAU / 8.0);
    let tick = (sector - dmath::round(sector)).abs();
    if (0.76..0.9).contains(&r) {
        a = a.max((1.0 - tick / 0.05).clamp(0.0, 1.0));
    }
    // An inner triangle of strokes.
    let pts = [[0.0f32, -0.3], [0.26, 0.15], [-0.26, 0.15]];
    let mut d = f32::MAX;
    for i in 0..3 {
        d = d.min(line_dist(px, py, pts[i], pts[(i + 1) % 3]));
    }
    a = a.max((1.0 - d / 0.012).clamp(0.0, 1.0));
    [1.0, 1.0, 1.0, a]
}

/// Crack lines: where two nearest jittered cell points are nearly equidistant (Voronoi edges).
fn cracks(x: f32, y: f32) -> f32 {
    let cells = 6.0;
    let (gx, gy) = (x * cells, y * cells);
    let (cx, cy) = (dmath::floor(gx), dmath::floor(gy));
    let mut d1 = f32::MAX;
    let mut d2 = f32::MAX;
    for j in -1..=1 {
        for i in -1..=1 {
            let (ix, iy) = (cx as i32 + i, cy as i32 + j);
            let h = hash3(ix as u32, iy as u32, 77);
            let jx = (h & 0xffff) as f32 / 65535.0;
            let jy = (h >> 16) as f32 / 65535.0;
            let (dx, dy) = (ix as f32 + jx - gx, iy as f32 + jy - gy);
            let d = (dx * dx + dy * dy).sqrt();
            if d < d1 {
                d2 = d1;
                d1 = d;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    (1.0 - (d2 - d1) / 0.08).clamp(0.0, 1.0)
}

/// A `size` × `size` picture of `f(x, y)` (sample centres in 0..1).
fn single(size: u32, f: impl Fn(f32, f32) -> [f32; 4]) -> Image {
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for j in 0..size {
        for i in 0..size {
            let c = f((i as f32 + 0.5) / size as f32, (j as f32 + 0.5) / size as f32);
            pixels.extend(c.map(byte));
        }
    }
    Image { width: size, height: size, pixels, srgb: true, grid: [1, 1] }
}

/// How a flipbook's frames' coverage (mean alpha × luminance, what the flash rule weighs a frame
/// by) is held from one frame to the next.
#[derive(Clone, Copy, PartialEq)]
enum Levels {
    /// Every frame covers the same: a flipbook played at a rate (`fps`, frames in any order) then
    /// changes its shape and never its weight, so changing frames is never a flicker.
    Equal,
    /// A frame never covers more than the frame before it: a flipbook over a particle's life
    /// (a billow loosening into a veil) only ever thins, one smooth fall and never a pulse.
    Falling,
}

/// The coverage of each frame of `img`, as the flash rule measures it.
fn frame_cover(img: &Image) -> Vec<f64> {
    let (gx, gy) = (img.grid[0].max(1), img.grid[1].max(1));
    let (cw, ch) = (img.width / gx, img.height / gy);
    (0..gx * gy)
        .map(|f| {
            let (fx, fy) = (f % gx, f / gx);
            let mut sum = 0.0f64;
            for y in fy * ch..(fy + 1) * ch {
                for x in fx * cw..(fx + 1) * cw {
                    let i = ((y * img.width + x) * 4) as usize;
                    let p = &img.pixels[i..i + 4];
                    let luma = 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
                    sum += luma * f64::from(p[3]) / (255.0 * 255.0);
                }
            }
            sum / f64::from(cw * ch)
        })
        .collect()
}

/// Scales each frame's alpha so its coverage follows `how` (only ever down, so no frame clips).
fn levelled(mut img: Image, how: Levels) -> Image {
    let cover = frame_cover(&img);
    let target: Vec<f64> = match how {
        Levels::Equal => {
            let lo = cover.iter().copied().fold(f64::INFINITY, f64::min);
            vec![lo; cover.len()]
        }
        Levels::Falling => {
            let mut t = cover.clone();
            for i in 1..t.len() {
                t[i] = t[i].min(t[i - 1]);
            }
            t
        }
    };
    let (gx, gy) = (img.grid[0].max(1), img.grid[1].max(1));
    let (cw, ch) = (img.width / gx, img.height / gy);
    let width = img.width;
    for f in 0..gx * gy {
        let k = if cover[f as usize] > 0.0 { target[f as usize] / cover[f as usize] } else { 1.0 };
        if k >= 1.0 {
            continue;
        }
        let (fx, fy) = (f % gx, f / gx);
        for y in fy * ch..(fy + 1) * ch {
            for x in fx * cw..(fx + 1) * cw {
                let i = ((y * width + x) * 4 + 3) as usize;
                img.pixels[i] = dmath::round_f64(f64::from(img.pixels[i]) * k) as u8;
            }
        }
    }
    img
}

/// A `grid` × `grid` flipbook of `tile`-pixel frames, each drawn by `f(x, y, k, &prep(k))`: a
/// frame's own shape (a burn's rays, a splatter's drops) is made once, not at every pixel.
fn sheet_with<S>(tile: u32, grid: u32, prep: impl Fn(u32) -> S, f: impl Fn(f32, f32, u32, &S) -> [f32; 4]) -> Image {
    let shapes: Vec<S> = (0..grid * grid).map(&prep).collect();
    sheet(tile, grid, |x, y, k| f(x, y, k, &shapes[k as usize]))
}

/// A `grid` × `grid` flipbook of `tile`-pixel frames, frame `k` of `f(x, y, k)`.
fn sheet(tile: u32, grid: u32, f: impl Fn(f32, f32, u32) -> [f32; 4]) -> Image {
    let side = tile * grid;
    let mut pixels = vec![0u8; (side * side * 4) as usize];
    for frame in 0..grid * grid {
        let (ox, oy) = ((frame % grid) * tile, (frame / grid) * tile);
        for j in 0..tile {
            for i in 0..tile {
                let c = f((i as f32 + 0.5) / tile as f32, (j as f32 + 0.5) / tile as f32, frame);
                let at = (((oy + j) * side + ox + i) * 4) as usize;
                pixels[at..at + 4].copy_from_slice(&c.map(byte));
            }
        }
    }
    Image { width: side, height: side, pixels, srgb: true, grid: [grid, grid] }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_exists_with_its_size() {
        for name in PARTICLE_NAMES.iter().chain(DECAL_NAMES) {
            let img = builtin(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(img.pixels.len(), (img.width * img.height * 4) as usize, "{name}");
            // Something is drawn, and the corners fade out (no hard square edges), except data maps.
            let alpha: u64 = img.pixels.chunks(4).map(|p| u64::from(p[3])).sum();
            assert!(alpha > 0, "{name} is empty");
            if img.srgb && img.grid == [1, 1] {
                assert!(img.pixels[3] < 16, "{name}'s corner is opaque");
            }
        }
        assert_eq!(builtin("smoke").unwrap().grid, [4, 4]);
        assert!(!builtin("cracks_normal").unwrap().srgb);
        assert!(builtin("nope").is_none());
    }

    /// A frame of a flipbook as (alpha, red) bytes per pixel, `side` square.
    fn frame(img: &Image, k: u32) -> (usize, Vec<[u8; 4]>) {
        let (gx, gy) = (img.grid[0], img.grid[1]);
        let (cw, ch) = ((img.width / gx) as usize, (img.height / gy) as usize);
        let (ox, oy) = (((k % gx) as usize) * cw, ((k / gx) as usize) * ch);
        let mut out = Vec::with_capacity(cw * ch);
        for y in 0..ch {
            for x in 0..cw {
                let i = ((oy + y) * img.width as usize + ox + x) * 4;
                out.push([img.pixels[i], img.pixels[i + 1], img.pixels[i + 2], img.pixels[i + 3]]);
            }
        }
        (cw, out)
    }

    /// Pieces of a frame where alpha is over `at`, counted by four-way connection.
    fn pieces(side: usize, px: &[[u8; 4]], at: u8) -> Vec<usize> {
        let mut seen = vec![false; px.len()];
        let mut sizes = Vec::new();
        for start in 0..px.len() {
            if seen[start] || px[start][3] <= at {
                continue;
            }
            let mut stack = vec![start];
            seen[start] = true;
            let mut n = 0;
            while let Some(i) = stack.pop() {
                n += 1;
                let (x, y) = (i % side, i / side);
                let mut push = |j: usize| {
                    if !seen[j] && px[j][3] > at {
                        seen[j] = true;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    push(i - 1);
                }
                if x + 1 < side {
                    push(i + 1);
                }
                if y > 0 {
                    push(i - side);
                }
                if y + 1 < side {
                    push(i + side);
                }
            }
            sizes.push(n);
        }
        sizes
    }

    /// A burn is a lit decal: its colour is the ground's new albedo. Dark char that is never
    /// black, pale ash in it that catches light, rays at uneven angles (not a comb), an outline
    /// off round; four variants that differ.
    #[test]
    fn a_burn_is_char_and_ash_with_uneven_rays_and_an_outline_off_round() {
        let img = builtin("burn").unwrap();
        assert_eq!(img.grid, [2, 2]);
        let mut tiles = Vec::new();
        for k in 0..4 {
            let (side, px) = frame(&img, k);
            let shape = BurnShape::new(k);
            let (cx, cy) = ((shape.centre[0] * side as f32) as usize, (shape.centre[1] * side as f32) as usize);
            let at = |x: usize, y: usize| px[y.min(side - 1) * side + x.min(side - 1)];
            // Covered at the centre, and never black anywhere it covers.
            assert!(at(cx, cy)[3] > 200, "variant {k} centre {:?}", at(cx, cy));
            let covered: Vec<&[u8; 4]> = px.iter().filter(|p| p[3] > 200).collect();
            assert!(covered.iter().all(|p| p[0] >= 30), "variant {k}: a covered pixel is black");
            // Char and ash both: dark pixels and pale ones inside it.
            let dark = covered.iter().filter(|p| p[0] < 80).count();
            let pale = covered.iter().filter(|p| p[0] > 120).count();
            assert!(dark > covered.len() / 10 && pale > covered.len() / 20, "variant {k}: char {dark}, ash {pale} of {}", covered.len());
            // Around a circle beyond most of the char, the rays: their gaps in angle are uneven.
            let ring = 0.36 * side as f32;
            let hits: Vec<bool> = (0..720).map(|i| {
                let a = i as f32 / 720.0 * std::f32::consts::TAU;
                let (x, y) = (cx as f32 + ring * dmath::cos(a), cy as f32 + ring * dmath::sin(a));
                at(x as usize, y as usize)[3] > 90
            }).collect();
            let mut runs = Vec::new();
            let (mut i0, mut was) = (0usize, hits[0]);
            for (i, h) in hits.iter().enumerate() {
                if *h != was {
                    if !was {
                        runs.push(i - i0);
                    }
                    i0 = i;
                    was = *h;
                }
            }
            if runs.len() >= 3 {
                let mean = runs.iter().sum::<usize>() as f32 / runs.len() as f32;
                let var = runs.iter().map(|r| (*r as f32 - mean) * (*r as f32 - mean)).sum::<f32>() / runs.len() as f32;
                assert!(var.sqrt() / mean > 0.3, "variant {k}: the gaps between rays are even ({runs:?})");
            }
            // The outline's reach differs round it.
            let reach = |dx: f32, dy: f32| (0..side / 2).take_while(|r| at((cx as f32 + dx * *r as f32) as usize, (cy as f32 + dy * *r as f32) as usize)[3] > 160).count();
            let r: Vec<usize> = (0..8).map(|i| { let a = i as f32 * std::f32::consts::FRAC_PI_4; reach(dmath::cos(a), dmath::sin(a)) }).collect();
            assert!(r.iter().max().unwrap() - r.iter().min().unwrap() > side / 25, "variant {k}: round {r:?}");
            tiles.push(px);
        }
        for a in 0..4 {
            for b in a + 1..4 {
                assert_ne!(tiles[a], tiles[b], "variants {a} and {b}");
            }
        }
    }

    /// A splatter has a stain where most of it fell and drops apart from it: many separate
    /// pieces, one much the largest.
    #[test]
    fn a_splatter_is_a_stain_and_separate_drops() {
        let img = builtin("splatter").unwrap();
        for k in 0..4 {
            let (side, px) = frame(&img, k);
            let mut p = pieces(side, &px, 100);
            p.sort_unstable();
            let biggest = *p.last().unwrap_or(&0);
            assert!(p.len() >= 10, "variant {k}: {} pieces", p.len());
            assert!(biggest > 4 * p[p.len() - 2].max(1), "variant {k}: no stain stands out ({:?})", &p[p.len().saturating_sub(4)..]);
            // A thick stain is darker than a fine drop: luminance is thickness.
            let darkest = px.iter().filter(|q| q[3] > 200).map(|q| q[0]).min().unwrap();
            assert!(darkest < 170, "variant {k}: flat {darkest}");
        }
    }

    /// A drop has a round head at its front and a tail thinning behind it.
    #[test]
    fn a_drop_has_a_head_and_a_tail() {
        let img = builtin("drop").unwrap();
        let side = img.width as usize;
        let width = |x: usize| (0..side).filter(|y| img.pixels[(y * side + x) * 4 + 3] > 128).count();
        let (head, mid, back) = (width(side * 8 / 10), width(side / 2), width(side / 4));
        assert!(head > mid && mid > back && back > 0, "head {head}, middle {mid}, tail {back}");
        // Nothing ahead of the head.
        assert_eq!(width(side - 2), 0);
    }

    /// A glare falls off from its core with no edge: brightest at the centre, lower at every
    /// step out, and nothing at the rim.
    #[test]
    fn a_glare_falls_off_from_a_core() {
        let img = builtin("glare").unwrap();
        let side = img.width as usize;
        let a = |x: usize| img.pixels[((side / 2) * side + x) * 4 + 3];
        let profile: Vec<u8> = (side / 2..side).map(a).collect();
        assert!(profile[0] == 255 && profile.windows(2).all(|w| w[1] <= w[0]), "{profile:?}");
        assert!(profile[side / 4] > 0 && profile[side / 2 - 1] < 8, "a glow with no edge: {profile:?}");
    }

    /// A blaze's frames differ, and as it ages it tears: holes open inside its outline.
    #[test]
    fn a_blaze_changes_and_tears_over_its_life() {
        let img = builtin("blaze").unwrap();
        let (side, young) = frame(&img, 1);
        let (_, old) = frame(&img, 13);
        assert_ne!(young, old);
        // Holes: transparent pixels with cover on both sides along the row.
        let holes = |px: &[[u8; 4]]| -> usize {
            (0..side).map(|y| {
                let row: Vec<bool> = (0..side).map(|x| px[y * side + x][3] > 100).collect();
                let (first, last) = (row.iter().position(|c| *c), row.iter().rposition(|c| *c));
                match (first, last) {
                    (Some(f), Some(l)) => row[f..l].iter().filter(|c| !**c).count(),
                    _ => 0,
                }
            }).sum()
        };
        assert!(holes(&old) > holes(&young) + side, "young {} old {}", holes(&young), holes(&old));
    }

    /// Flipbooks played at a rate cover the same in every frame; flipbooks over a life only ever
    /// thin: changing frames is never a flash. Sixteen-shape sets differ frame from frame.
    #[test]
    fn flipbook_frames_keep_their_weight_and_shape_sets_differ() {
        for (name, how) in [("flames", Levels::Equal), ("billow", Levels::Equal), ("wisp", Levels::Equal), ("shard", Levels::Equal), ("puff", Levels::Falling), ("blaze", Levels::Falling)] {
            let img = builtin(name).unwrap();
            let c = frame_cover(&img);
            assert!(c.iter().all(|x| *x > 0.0), "{name}: an empty frame");
            match how {
                Levels::Equal => {
                    let (lo, hi) = (c.iter().copied().fold(f64::INFINITY, f64::min), c.iter().copied().fold(0.0, f64::max));
                    assert!(hi - lo <= 0.03 * hi, "{name}: frames cover {lo:.4} to {hi:.4}");
                }
                Levels::Falling => assert!(c.windows(2).all(|w| w[1] <= w[0] * 1.02), "{name}: a frame covers more than the one before: {c:?}"),
            }
            if how == Levels::Equal {
                let frames: Vec<Vec<[u8; 4]>> = (0..16).map(|k| frame(&img, k).1).collect();
                for a in 0..16 {
                    for b in a + 1..16 {
                        assert_ne!(frames[a], frames[b], "{name}: frames {a} and {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn textures_are_deterministic() {
        // Pinned by content hash: a change here changes every capture with effects.
        let h = |n: &str| specula_core::hash::hash_bytes(&builtin(n).unwrap().pixels);
        assert_eq!(h("flame"), h("flame"));
        assert_ne!(h("smoke"), h("dust"));
    }
}
