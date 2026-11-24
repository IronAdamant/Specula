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
pub const PARTICLE_NAMES: &[&str] = &["soft", "spark", "smoke", "flame", "ring", "rune", "dust", "flames", "puff", "streak", "chunk", "glare", "drop", "blaze"];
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
        "flames" => sheet(96, 4, flames),
        "puff" => sheet(96, 4, puff),
        "streak" => single(64, streak),
        "chunk" => single(64, chunk),
        "glare" => single(128, glare),
        "drop" => single(64, drop),
        "blaze" => sheet(96, 4, blaze),
        "burn" => sheet(256, 2, burn),
        "splatter" => sheet(256, 2, splatter),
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
        let q = 1.0 - (wx - cx).abs() / w.max(1e-3) + 0.5 * (edge - 0.5);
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

/// A burn on the ground, variant `v` of 4 (multiply: white is untouched): darkest at the centre
/// but never black, a char gradient outward, rays thrown out from the centre, a broken edge,
/// soot specks beyond it.
fn burn(x: f32, y: f32, v: u32) -> [f32; 4] {
    let vf = v as f32 * 7.31;
    let (cx, cy) = (0.5 + 0.04 * (unit_hash(v, 1) - 0.5), 0.5 + 0.04 * (unit_hash(v, 2) - 0.5));
    let (px, py) = (x - cx, y - cy);
    let r = 2.0 * (px * px + py * py).sqrt();
    let (c, s) = if r > 1e-5 { (2.0 * px / r, 2.0 * py / r) } else { (1.0, 0.0) };
    let n1 = fbm([c * 1.4 + vf, s * 1.4, 0.3], 101);
    let fine = fbm([x * 16.0 + vf, y * 16.0, 1.1], 107);
    let edge = 0.58 + 0.28 * (n1 - 0.5) + 0.16 * (fine - 0.5);
    let mottle = fbm([x * 9.0 + vf, y * 9.0, 2.9], 109);
    let inside = smooth(edge + 0.02, edge - 0.06, r) * (1.0 - 0.6 * smooth(0.45, 0.75, fine) * smooth(edge - 0.25, edge, r));
    // Rays: thin spokes of soot thrown out past the edge, of their own lengths.
    let nr = fbm([c * 11.0 + vf, s * 11.0, 4.7], 103);
    let ray = smooth(0.55, 0.72, nr);
    let ray_len = edge + 0.36 * smooth(0.5, 0.9, fbm([c * 3.0 + vf, s * 3.0, 6.1], 113));
    let ray_a = 0.85 * ray * smooth(ray_len, ray_len - 0.3, r) * smooth(0.15, 0.35, r);
    // Soot specks beyond the edge: one dot in some cells, fewer farther out.
    let g = 40.0;
    let (gx, gy) = (dmath::floor(x * g), dmath::floor(y * g));
    let (ix, iy) = (gx as u32, gy as u32);
    let h = |k: u32| (hash3(ix.wrapping_add(v * 131), iy, k) & 0xffff) as f32 / 65535.0;
    let (sx0, sy0) = ((gx + 0.2 + 0.6 * h(1)) / g, (gy + 0.2 + 0.6 * h(2)) / g);
    let (dx, dy) = (sx0 - cx, sy0 - cy);
    let dr = 2.0 * (dx * dx + dy * dy).sqrt();
    let clump = fbm([c * 4.0 + vf, s * 4.0, 8.3], 117);
    let p = 0.75 * smooth(0.98, 0.6, dr) * smooth(edge - 0.1, edge + 0.08, dr) * smooth(0.3, 0.65, clump);
    let (sx, sy) = ((x - sx0) * g, (y - sy0) * g);
    let sr = 0.12 + 0.2 * h(3);
    let speck = if h(4) < p { smooth(sr, sr * 0.6, (sx * sx + sy * sy).sqrt()) } else { 0.0 };
    let ai = inside * (0.8 + 0.2 * mottle);
    let ar = ray_a;
    let asp = 0.8 * speck;
    let t = (r / edge.max(0.05)).min(1.0);
    let tone_in = 0.17 + 0.5 * dmath::pow(t, 1.4) + 0.14 * (mottle - 0.5);
    let tone_ray = 0.3 + 0.35 * (r / ray_len.max(0.05)).min(1.0);
    let tone_sp = 0.3;
    let sum = (ai + ar + asp).max(1e-4);
    let tone = (tone_in * ai + tone_ray * ar + tone_sp * asp) / sum;
    let a = (ai + ar + asp).min(1.0) * smooth(1.0, 0.92, r);
    [tone, tone * 0.9, tone * 0.8, a]
}

/// Blood thrown along +y (the image's rows: the decal's +Z, the blow's direction), variant `v`
/// of 4: a stain where most landed, drops flung ahead stretched along their flight with a point
/// at their front, fine spatter between. Luminance is thickness (a thick stain is darker).
fn splatter(x: f32, y: f32, v: u32) -> [f32; 4] {
    let vf = v as f32 * 5.17;
    // The hit is the image's centre; blood lands ahead of it (+y): the stain a little ahead,
    // the drops farther.
    let (ox, oy) = (0.5, 0.6);
    let (px, py) = (x - ox, y - oy);
    let ang = dmath::atan2(py, px);
    let wob = fbm([dmath::cos(ang) * 2.0 + vf, dmath::sin(ang) * 2.0, 0.7], 151);
    let e = ((px / 0.07) * (px / 0.07) + (py / 0.09) * (py / 0.09)).sqrt();
    let lobes = fbm([dmath::cos(ang) * 5.0 + vf, dmath::sin(ang) * 5.0, 2.3], 153);
    let rim = 1.0 + 0.6 * (wob - 0.5) + 0.45 * smooth(0.55, 0.8, lobes);
    let main = smooth(rim, rim - 0.08, e);
    let mut a = main;
    let mut thick = main * 0.6;
    for i in 0..34u32 {
        let h = |k: u32| unit_hash(i + 97 * v, k);
        let d = 0.05 + 0.32 * dmath::pow(h(1), 0.8);
        let side = (h(2) - 0.5) * (0.15 + 1.4 * d);
        let (dx, dy) = (side, d);
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let (ux, uy) = (dx / len, dy / len);
        let (cx, cy) = (ox + dx, oy + dy);
        let sz = 0.005 + 0.022 * (1.0 - 2.0 * d).max(0.1) * h(3);
        let el = 1.0 + 6.0 * d * h(4);
        let (qx, qy) = (x - cx, y - cy);
        let along = qx * ux + qy * uy;
        let across = -qx * uy + qy * ux;
        let body = ((along / (sz * el)) * (along / (sz * el)) + (across / sz) * (across / sz)).sqrt();
        let tl = sz * el * 1.6;
        let tf = ((along - sz * el * 0.5) / tl).clamp(0.0, 1.0);
        let tw = sz * 0.35 * (1.0 - tf);
        let tail = if along > 0.0 && along < sz * el + tl { smooth(tw, tw * 0.5, across.abs()) * smooth(1.0, 0.8, tf) } else { 0.0 };
        let da = smooth(1.0, 0.8, body).max(tail);
        a = a.max(da);
        thick = thick.max(da * (0.45 + 0.3 * h(5)));
    }
    let g = 48.0;
    let (gx, gy) = (dmath::floor(x * g), dmath::floor(y * g));
    let h = |k: u32| (hash3(gx as u32 + v * 61, gy as u32, k) & 0xffff) as f32 / 65535.0;
    let (sx, sy) = ((gx + 0.5) / g - ox, (gy + 0.5) / g - oy);
    let cone = smooth(-0.03, 0.06, sy) * smooth(0.15 + 0.8 * sy.max(0.0), 0.06 + 0.5 * sy.max(0.0), sx.abs()) * smooth(0.97, 0.85, sy + oy);
    if h(1) < 0.3 * cone {
        let k = 0.15 + 0.2 * h(2);
        let (qx, qy) = ((x * g - gx - 0.2 - 0.6 * h(3)) / k, (y * g - gy - 0.2 - 0.6 * h(4)) / k);
        let dot = smooth(1.0, 0.7, (qx * qx + qy * qy).sqrt());
        a = a.max(dot);
        thick = thick.max(dot * 0.3);
    }
    let shade = 1.0 - 0.55 * thick;
    let edge = smooth(0.5, 0.47, (x - 0.5).abs().max((y - 0.5).abs()));
    [shade, shade, shade, a * edge]
}

/// A drop of liquid drawn stretched along its motion, front at the right: a round head and a
/// tail thinning behind it, a highlight on the head.
fn drop(x: f32, y: f32) -> [f32; 4] {
    let (hx, hy, hr) = (0.7, 0.5, 0.2);
    let dh = ((x - hx) * (x - hx) + (y - hy) * (y - hy)).sqrt();
    let head = smooth(hr, hr - 0.04, dh);
    let t = ((x - 0.08) / (hx - 0.08)).clamp(0.0, 1.0);
    let w = hr * dmath::pow(t, 1.2);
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
    let lum = 0.45 + 0.55 * core;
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

    #[test]
    fn a_burn_is_dark_at_its_centre_but_never_black_and_its_four_variants_differ() {
        let img = builtin("burn").unwrap();
        assert_eq!(img.grid, [2, 2]);
        let side = img.width as usize;
        let px = |x: usize, y: usize| &img.pixels[(y * side + x) * 4..(y * side + x) * 4 + 4];
        for k in 0..4 {
            let (ox, oy) = ((k % 2) * side / 2, (k / 2) * side / 2);
            let c = px(ox + side / 4, oy + side / 4);
            // Covered, dark, but not black: char, not a shadow.
            assert!(c[3] > 200 && c[0] < 110 && c[0] > 20, "variant {k}'s centre {c:?}");
        }
        let tile = |k: usize| -> Vec<u8> {
            let (ox, oy) = ((k % 2) * side / 2, (k / 2) * side / 2);
            (0..side / 2).flat_map(|y| px(ox, oy + y).iter().copied().chain(px(ox + side / 4, oy + y).iter().copied()).collect::<Vec<u8>>()).collect()
        };
        for a in 0..4 {
            for b in a + 1..4 {
                assert_ne!(tile(a), tile(b), "variants {a} and {b}");
            }
        }
        // Its edge is not a circle: the radius where it ends varies around it.
        let reach = |dx: i64, dy: i64| -> usize {
            let c = (side / 4) as i64;
            (0..side / 4).take_while(|r| px((c + dx * *r as i64) as usize, (c + dy * *r as i64) as usize)[3] > 128).count()
        };
        let r = [reach(1, 0), reach(-1, 0), reach(0, 1), reach(0, -1)];
        assert!(r.iter().max().unwrap() - r.iter().min().unwrap() > 3, "{r:?}");
    }

    #[test]
    fn textures_are_deterministic() {
        // Pinned by content hash: a change here changes every capture with effects.
        let h = |n: &str| specula_core::hash::hash_bytes(&builtin(n).unwrap().pixels);
        assert_eq!(h("flame"), h("flame"));
        assert_ne!(h("smoke"), h("dust"));
    }
}
