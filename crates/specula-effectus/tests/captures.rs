//! Deterministic CPU filmstrip PNG captures for visual inspection of the effects library
//! (`SPECULA_FX_CAPTURES=<dir>`): renders 4-frame filmstrips for `fire`, `bonfire`, `explosion`,
//! `smoke`, `sparks`, and WCAG-governed `lightning` (`sky_lightning` + `arc_lightning`).
//!
//! When `SPECULA_FX_CAPTURES` is unset, runs a fast non-disk smoke check that every effect renders
//! visible pixels and that governed lightning passes an independent `vigil::Watch`.

use specula_core::{deflate, dmath, png};
use specula_effectus::compose_word;
use specula_scintilla::effect::Effect;
use specula_scintilla::pictura;
use specula_scintilla::vigil::{Cells, Governor, History, Watch};
use specula_scintilla::Params;
use std::path::Path;

fn srgb_u8(linear: f32) -> u8 {
    let x = linear.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * dmath::pow(x, 1.0 / 2.4) - 0.055 };
    dmath::round(s.clamp(0.0, 1.0) * 255.0) as u8
}

/// Renders a horizontal filmstrip of `frames` linear RGB tiles (`tw × th` each), separated by a
/// 2 px neutral border, and returns `(width, height, rgba8)`.
fn assemble_strip(frames: &[Vec<[f32; 3]>], tw: u32, th: u32) -> (u32, u32, Vec<u8>) {
    let gap = 2u32;
    let count = frames.len() as u32;
    let width = count * tw + count.saturating_sub(1) * gap;
    let height = th;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let p = ((y * width + x) * 4) as usize;
            rgba[p] = 44;
            rgba[p + 1] = 48;
            rgba[p + 2] = 56;
            rgba[p + 3] = 255;
        }
    }
    for (idx, tile) in frames.iter().enumerate() {
        let ox = idx as u32 * (tw + gap);
        for y in 0..th {
            for x in 0..tw {
                let c = tile[(y * tw + x) as usize];
                let p = ((y * width + ox + x) * 4) as usize;
                rgba[p] = srgb_u8(c[0]);
                rgba[p + 1] = srgb_u8(c[1]);
                rgba[p + 2] = srgb_u8(c[2]);
                rgba[p + 3] = 255;
            }
        }
    }
    (width, height, rgba)
}

fn render_strip(effect: &Effect, at: [f32; 3], target: Option<[f32; 3]>, times: &[f64], texel: u32, bg: f32) -> (u32, u32, Vec<u8>) {
    let (tw, th) = (pictura::WIDTH / texel, pictura::HEIGHT / texel);
    let tiles: Vec<Vec<[f32; 3]>> = times.iter().map(|&t| pictura::frame(effect, &Params::default(), 7, at, target, t, texel, bg, true)).collect();
    // Verify at least one tile draws visible contrast against the background.
    let diff = tiles.iter().flat_map(|f| f.iter()).any(|p| (p[0] - bg).abs() > 0.04 || (p[1] - bg).abs() > 0.04 || (p[2] - bg).abs() > 0.04);
    assert!(diff, "effect rendered no visible contrast against background {bg}");
    assemble_strip(&tiles, tw, th)
}

fn render_governed_lightning(texel: u32) -> (u32, u32, Vec<u8>) {
    let sky = compose_word("sky_lightning", None, None).expect("sky_lightning").effect;
    let arc = compose_word("arc_lightning", None, None).expect("arc_lightning").effect;
    let (tw, th) = (pictura::WIDTH / texel, pictura::HEIGHT / texel);
    let bg = 0.025f32;
    let mut gov = Governor::new();
    let (mut ih, mut iw, mut ic) = (History::default(), Watch::new("capture_lightning"), Cells::default());
    // Sample 4 frames: 2 sky-to-ground bolts + 2 caster-to-target arcs, all passed through the
    // active WCAG 2.3.1 Governor and verified against an independent Watch.
    let specs: [(f64, u32, bool); 4] = [(0.02, 11, true), (0.42, 23, true), (0.85, 37, false), (1.35, 53, false)];
    let mut tiles = Vec::with_capacity(4);
    for (t, seed, is_sky) in specs {
        let mut tile = if is_sky {
            pictura::frame(&sky, &Params::default(), seed, [0.0, 2.2, -3.5], Some([0.0, -2.0, -3.5]), 0.03, texel, bg, true)
        } else {
            pictura::frame(&arc, &Params::default(), seed, [-2.0, 0.0, -1.5], Some([2.0, 0.0, -1.5]), 0.15, texel, bg, true)
        };
        gov.govern_linear(&mut tile, tw, th, t);
        ih.update_texels(1, (tw, th), [0, 0, tw, th], (0.0, 0.0), &mut ic, |x, y| {
            let p = tile[(y * tw + x) as usize];
            specula_scintilla::vigil::measure(p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0), p[2].clamp(0.0, 1.0))
        });
        iw.feed(&ic, t);
        assert!(!iw.report.over && iw.report.flashes <= 3, "governed lightning capture failed WCAG: {:?}", iw.report);
        tiles.push(tile);
    }
    let diff = tiles.iter().flat_map(|f| f.iter()).any(|p| (p[0] - bg).abs() > 0.05 || (p[2] - bg).abs() > 0.05);
    assert!(diff, "governed lightning rendered no visible bolt");
    assemble_strip(&tiles, tw, th)
}

fn write_png(dir: &Path, name: &str, w: u32, h: u32, rgba: &[u8]) {
    let bytes = png::encode_rgba8(w, h, rgba, deflate::Level::Fast);
    std::fs::write(dir.join(name), bytes).expect("write capture PNG");
}

#[test]
fn render_effect_library_filmstrips() {
    let out_dir = std::env::var_os("SPECULA_FX_CAPTURES");
    let texel = if out_dir.is_some() { 4u32 } else { 16u32 };

    let fire = compose_word("fire", None, None).expect("fire").effect;
    let bonfire = compose_word("bonfire", None, None).expect("bonfire").effect;
    let explosion = compose_word("explosion", None, None).expect("explosion").effect;
    let smoke = compose_word("smoke", None, None).expect("smoke").effect;
    let sparks = compose_word("sparks", None, None).expect("sparks").effect;

    let strips = [
        ("fire.png", render_strip(&fire, [0.0, -0.25, 1.5], None, &[0.6, 0.9, 1.2, 1.5], texel, 0.025)),
        ("bonfire.png", render_strip(&bonfire, [0.0, -1.5, -5.0], None, &[1.5, 2.2, 2.9, 3.6], texel, 0.025)),
        ("explosion.png", render_strip(&explosion, [0.0, -1.1, -3.5], None, &[0.04, 0.22, 0.55, 1.10], texel, 0.03)),
        ("smoke.png", render_strip(&smoke, [0.0, -1.1, -2.5], None, &[1.0, 2.0, 3.0, 4.0], texel, 0.38)),
        ("sparks.png", render_strip(&sparks, [0.0, -0.35, 0.4], None, &[0.4, 0.7, 1.0, 1.3], texel, 0.025)),
        ("lightning.png", render_governed_lightning(texel)),
    ];

    if let Some(dir) = out_dir {
        let dir = Path::new(&dir);
        std::fs::create_dir_all(dir).expect("create SPECULA_FX_CAPTURES dir");
        for (name, (w, h, rgba)) in &strips {
            write_png(dir, name, *w, *h, rgba);
        }
    }
}
