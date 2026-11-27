//! Pictura: the measured flash check. An effect's own particles, as the evaluator produces them,
//! drawn on the CPU at the flash reference view and scored by the flash watch's own measure
//! ([`crate::vigil`], the code the engine's window and captures run on real frames). An effect is
//! accepted when written only if this passes (docs/design/VFX.md, "Photosensitivity").
//!
//! **The view.** The camera 3 m from the emitter on +Z, looking at it, 60 degrees tall, 1280 x 720
//! (the watch's reference scale), at 60 frames a second. Two placements: the emitter at the
//! centre with nothing to aim at (beams run `length` along their direction), and, for effects
//! with beams, the emitter low on the left with its target high on the right (a beam across most
//! of the view). Two seeds each. Over black (what brightens) and, for effects with blended
//! particles, over white too (what darkens).
//!
//! **The drawing** follows `particle.vert` and `particle.frag`: camera-facing, stretched and
//! capsule quads in screen space, flat quads by their plane; the built-in texture of each
//! emitter (its flipbook frame); the colour the shader writes, `display(colour x texel)`, at
//! the exposure it is given ([`Scene::exposure`], the world's: 1 when nothing says), drawn twice:
//! with the ACES curve (a world that tone-maps) and as it is (one that
//! does not, as a new world does not); premultiplied blending
//! `dst = c a + dst (1 - a (1 - additive))` in linear light, clamped at white only when the frame
//! is measured (measured against the engine's own frames: a frame clamped after every particle
//! counted a bright additive pink as too blue, and missed its red flashes). Lit particles are taken at [`LIT`] times their colour.
//! An asset texture is drawn from its pixels when the caller gives them ([`Scene::asset`]: the
//! engine reads the project's PNG); without them it is taken as a solid square (the brightest and
//! darkest it could be), and a flipbook over such a texture, whose frames could flash, is refused
//! as unverifiable.
//!
//! **The grid** is coarse: texels [`TEXEL`] pixels across, sampled at their centres, so four of
//! the watch's own texels across one of these. A particle narrower than [`MIN_TEXELS`] texels is
//! drawn that wide at its full brightness (its texture stretched over it): nothing thin can fall
//! between the samples, and a thin moving line counts as many texels as the watch's finer grid
//! gives it or more. How coarse it may be is measured against the watch's own resolution and the
//! engine's frames (docs/design/VFX.md, "The measured check").
//!
//! **When.** Every second the effect can show something new in: windows of [`SPAN_S`] seconds
//! from each emitter's start, each burst's first and last cycle, each stream's end, and the
//! steady state once the longest life has passed; every frame of each is fed to a fresh watch.
//!
//! **Bounded:** at most [`MAX_SECONDS`] seconds of frames for each placement, seed and background,
//! at most [`MAX_PARTICLES`] particles a frame (more are thinned as the engine's budget thins
//! them, by each particle's own hash) and at most [`MAX_FILL`] screens of texels drawn a frame
//! (more are thinned the same way). [`Measured::work`] counts particles evaluated, texels drawn
//! and texels watched; an effect that would need more than [`MAX_WORK`] is refused as
//! unverifiable before any is spent.
//!
//! **What it measures, and only that:** one instance, still, at scale 1, at the reference view, at
//! one stated exposure. **Not seen** (the window's watch sees them, and warns only; only a governor
//! that holds the drawn frame under the limit can say that nothing that flashes is shown): an
//! emitter or a target that moves (a beam swept across the view), several instances together, an
//! entity's scale, a camera closer than 3 m, bloom, grading and LUTs, the effect's light on the
//! surfaces round it (its flicker is the analytic rule's, [`crate::flash`]), and what is behind
//! the effect other than black or white.

use crate::component::Params;
use crate::effect::{Effect, TextureRef};
use crate::eval::{self, EmitterPlan, EvalStats, Instance, Particle, Placement};
use crate::textures;
use crate::vigil::{self, Cells, History, Watch};
use specula_core::dmath;
use std::sync::OnceLock;

/// The reference view: metres from the emitter, vertical field, size (the watch's scale).
pub const EYE_DISTANCE: f32 = 3.0;
pub const FOV_Y_DEG: f32 = 60.0;
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
/// Frames a second (the window's watch at a 60 Hz display).
pub const FPS: f64 = 60.0;
/// Pixels across one texel of the check's grid (the watch's own texel is 2).
pub const TEXEL: u32 = 8;
/// The narrowest a particle is drawn, in texels.
pub const MIN_TEXELS: f32 = 1.5;
/// Seconds of each window.
pub const SPAN_S: f64 = 2.0;
/// Seconds of frames for one placement, seed and background, at most.
pub const MAX_SECONDS: f64 = 24.0;
/// Particles drawn a frame, at most (the discrete adapter's whole budget).
pub const MAX_PARTICLES: usize = 6000;
/// Screens of texels drawn a frame, at most.
pub const MAX_FILL: f32 = 4.0;
/// Lit particles: their colour times this (bright daylight on a volume).
pub const LIT: f32 = 1.5;
/// Seeds each placement of an effect with beams is drawn with (others: one).
pub const SEEDS: u32 = 2;
/// The most work a check may take (particles evaluated, texels drawn and watched): an effect whose
/// [`estimate`] is over it is refused as unverifiable before any is spent. Set from the particle
/// lane's second review (2026-11-25): at about 36 ns a unit on the development laptop under load,
/// 55 million keeps a check near two seconds and refuses only the heaviest beam effects (a beam
/// with eight branches and reshapes, 149 million; random three-emitter beam effects, about 100
/// million); every built-in effect and library entry, the large variants included, was estimated
/// at 6.6 to 29 million (docs/design/VFX.md, "The measured check").
pub const MAX_WORK: u64 = 55_000_000;
/// The near plane (metres): nearer points are not drawn, as on the GPU.
const NEAR: f32 = 0.05;

/// How the check is drawn (the defaults are the check; other values are for measuring it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Pixels across one texel (2 divides it, and it divides 32).
    pub texel: u32,
    /// Frames a second.
    pub fps: f64,
    /// Seeds each placement of an effect with beams is drawn with (other effects: one; a beam's
    /// path is where its randomness shows).
    pub seeds: u32,
    /// Draw thin particles at least [`MIN_TEXELS`] wide.
    pub widen: bool,
    /// Stop at the first frame that fails.
    pub stop_at_failure: bool,
    /// The most work it may take ([`MAX_WORK`]; more only to measure the check itself).
    pub max_work: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options { texel: TEXEL, fps: FPS, seeds: SEEDS, widen: true, stop_at_failure: true, max_work: MAX_WORK }
    }
}

/// What the check found: the worst frame's report and where it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured {
    /// A frame failed: failing cells covered the threshold's area.
    pub over: bool,
    /// Most flashes any cell made in a second (general, red).
    pub flashes: u32,
    pub red_flashes: u32,
    /// The largest share of the view whose cells flashed more than three times a second.
    pub area: f32,
    pub red_area: f32,
    /// Where the worst was: seconds after the effect started, the placement, background, seed.
    pub at_s: f64,
    pub view: &'static str,
    pub background: &'static str,
    pub seed: u32,
    /// Frames drawn and fed.
    pub frames: u32,
    /// Particles evaluated, texels drawn and texels watched.
    pub work: u64,
    /// Not checked, and why (the effect would need more than [`MAX_WORK`] or [`MAX_SECONDS`], or
    /// a flipbook's asset frames are not known).
    pub unverified: Option<String>,
    /// The work [`estimate`] said it would take (what [`MAX_WORK`] is held against).
    pub estimate: u64,
    /// The exposure it was drawn at ([`Scene::exposure`]).
    pub exposure: f32,
}

/// What the check is told of the world the effect will be shown in.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    /// The world's exposure: a colour is multiplied by it before the display curve, as the
    /// shader's `display` does (1: a new world's).
    pub exposure: f32,
    /// An asset texture's pixels by its path, as the engine would load them (`None`, or `None`
    /// for a path: not known).
    pub asset: Option<AssetPixels<'a>>,
}

/// An asset texture's pixels by its path ([`Scene::asset`]).
pub type AssetPixels<'a> = &'a dyn Fn(&str) -> Option<textures::Image>;

impl Default for Scene<'_> {
    fn default() -> Self {
        Scene { exposure: 1.0, asset: None }
    }
}

impl Measured {
    /// Passes: checked, and no frame failed.
    pub fn ok(&self) -> bool {
        !self.over && self.unverified.is_none()
    }

    /// What it found, in words.
    pub fn describe(&self) -> String {
        if let Some(u) = &self.unverified {
            return format!("its flashing could not be measured: {u}");
        }
        let (what, n, area) = if self.red_area > self.area { ("red flashes", self.red_flashes, self.red_area) } else { ("flashes", self.flashes, self.area) };
        format!(
            "one instance drawn still at 3 m at exposure {} and scored as the flash watch scores the screen makes {n} {what} a second over {:.1}% of the view (the limit is 3 over {:.1}%), {:.2} s after it starts ({}, over {})",
            dmath::round_f64(f64::from(self.exposure) * 1000.0) / 1000.0,
            area * 100.0,
            vigil::AREA * 100.0,
            self.at_s,
            self.view,
            self.background
        )
    }
}

/// A built-in texture in linear light (straight alpha), and its flipbook grid.
struct Tex {
    w: usize,
    h: usize,
    grid: [u32; 2],
    rgba: Vec<[f32; 4]>,
}

impl Tex {
    /// The cell of flipbook frame `frame` (in a grid of `frames`), found once for a particle.
    fn cell(&self, frame: u16, frames: [u32; 2]) -> TexCell<'_> {
        let (cols, rows) = (frames[0].max(1) as usize, frames[1].max(1) as usize);
        let (cw, ch) = (self.w / cols, self.h / rows);
        let f = usize::from(frame) % (cols * rows);
        TexCell { tex: self, ox: (f % cols) * cw, oy: (f / cols) * ch, cw, ch }
    }
}

/// One flipbook frame of a texture.
#[derive(Clone, Copy)]
struct TexCell<'a> {
    tex: &'a Tex,
    ox: usize,
    oy: usize,
    cw: usize,
    ch: usize,
}

impl TexCell<'_> {
    /// Bilinear, clamped to the cell.
    #[inline]
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (cw, ch, ox, oy) = (self.cw, self.ch, self.ox, self.oy);
        let x = (u * cw as f32 - 0.5).clamp(0.0, cw as f32 - 1.0);
        let y = (v * ch as f32 - 0.5).clamp(0.0, ch as f32 - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(cw - 1), (y0 + 1).min(ch - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let g = |x: usize, y: usize| self.tex.rgba[(oy + y) * self.tex.w + ox + x];
        let (a, b, c, d) = (g(x0, y0), g(x1, y0), g(x0, y1), g(x1, y1));
        let mut o = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            o[k] = top + (bottom - top) * fy;
        }
        o
    }
}

/// An image in linear light (straight alpha), as the shader samples it.
fn tex_of(img: &textures::Image) -> Option<Tex> {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 || img.pixels.len() != w * h * 4 {
        return None;
    }
    let lin = |c: u8| if img.srgb { vigil::linear(c) } else { f32::from(c) / 255.0 };
    let rgba = img.pixels.as_chunks::<4>().0.iter().map(|p| [lin(p[0]), lin(p[1]), lin(p[2]), f32::from(p[3]) / 255.0]).collect();
    Some(Tex { w, h, grid: img.grid, rgba })
}

fn builtin_tex(name: &str) -> Option<&'static Tex> {
    static TEXS: OnceLock<Vec<(&'static str, Tex)>> = OnceLock::new();
    let all = TEXS.get_or_init(|| textures::PARTICLE_NAMES.iter().filter_map(|n| Some((*n, tex_of(&textures::builtin(n)?)?))).collect());
    all.iter().find(|(n, _)| *n == name).map(|(_, t)| t)
}

/// Each emitter's asset texture, from the caller's pixels (`None`: a built-in, or not known).
fn asset_texs(effect: &Effect, scene: &Scene) -> Vec<Option<Tex>> {
    effect
        .emitters
        .iter()
        .map(|e| match (&e.texture, scene.asset) {
            (TextureRef::Asset(p), Some(f)) => f(p).as_ref().and_then(tex_of),
            _ => None,
        })
        .collect()
}

/// An emitter whose asset texture's pixels are not known and whose flipbook shows more than one
/// frame: its frames could flash, so it can't be checked (its path).
fn unknown_flipbook<'e>(effect: &'e Effect, assets: &[Option<Tex>]) -> Option<&'e str> {
    effect.emitters.iter().zip(assets).find_map(|(e, t)| match (&e.texture, t, &e.flipbook) {
        (TextureRef::Asset(p), None, Some(fb)) if fb.frames.max(1).min(fb.cols.max(1) * fb.rows.max(1)) > 1 => Some(p.as_str()),
        _ => None,
    })
}

/// How each emitter's particles are shaded.
struct Look<'a> {
    tex: Option<&'a Tex>,
    grid: [u32; 2],
    lit: f32,
}

/// The shader's display transform (`effects_light.glsl`, `display`) at exposure 1: the ACES
/// curve when the world tone-maps, else the colour as it is (a new world does not tone-map: the
/// frame clamps at white only when shown, after every particle has been added). Each is drawn
/// and scored: a hue's share of red, and so the red value, is not monotone in either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    Aces,
    Clamp,
}

fn display(curve: Curve, c: f32) -> f32 {
    let c = c.max(0.0);
    match curve {
        Curve::Aces => ((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14)).clamp(0.0, 1.0),
        Curve::Clamp => c,
    }
}

/// One of the frames the check draws at once: a background and a display curve, and its linear
/// display values at texel centres.
struct Layer {
    bg: f32,
    curve: Curve,
    px: Vec<[f32; 3]>,
}

/// The check's frame: one rasterisation of the particles into every layer (each background and
/// curve: the geometry, the coverage and the texture's sample are the same for all of them, and
/// each layer's values are computed by the same operations in the same order as if it were drawn
/// alone), and the texels drawn this frame and the last (only those can differ from the
/// background).
struct Canvas {
    texel: u32,
    gw: u32,
    gh: u32,
    layers: Vec<Layer>,
    /// Texels drawn this frame `[x0, y0, x1, y1)`, and the frame before.
    drawn: Option<[u32; 4]>,
    before: Option<[u32; 4]>,
    focal: f32,
    min_px: f32,
    /// The world's exposure: a particle's colour times it before the display curve.
    exposure: f32,
    /// Texels written this frame (in each layer).
    writes: u64,
}

fn union(a: Option<[u32; 4]>, b: Option<[u32; 4]>) -> Option<[u32; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (x, None) | (None, x) => x,
    }
}

impl Canvas {
    fn new(texel: u32, layers: &[(f32, Curve)], widen: bool) -> Canvas {
        let (gw, gh) = (WIDTH.div_ceil(texel), HEIGHT.div_ceil(texel));
        let focal = HEIGHT as f32 * 0.5 / dmath::tan((FOV_Y_DEG * 0.5).to_radians());
        let min_px = if widen { MIN_TEXELS * texel as f32 } else { 0.0 };
        let layers = layers.iter().map(|&(bg, curve)| Layer { bg, curve, px: vec![[bg; 3]; (gw * gh) as usize] }).collect();
        Canvas { texel, gw, gh, layers, drawn: None, before: None, focal, min_px, exposure: 1.0, writes: 0 }
    }

    /// Back to the background where the last frame drew, ready for the next.
    fn clear(&mut self) {
        if let Some([x0, y0, x1, y1]) = self.drawn {
            for l in &mut self.layers {
                for y in y0..y1 {
                    let row = (y * self.gw) as usize;
                    l.px[row + x0 as usize..row + x1 as usize].iter_mut().for_each(|p| *p = [l.bg; 3]);
                }
            }
        }
        self.before = self.drawn.take();
        self.writes = 0;
    }

    /// Screen position (pixels, top left) and depth of a point, if in front of the near plane.
    fn project(&self, p: [f32; 3]) -> Option<([f32; 2], f32)> {
        let d = EYE_DISTANCE - p[2];
        if d < NEAR {
            return None;
        }
        Some(([WIDTH as f32 * 0.5 + p[0] * self.focal / d, HEIGHT as f32 * 0.5 - p[1] * self.focal / d], d))
    }

    /// The texel range covering screen box `[x0, y0]..[x1, y1]` (pixels), clipped; `None` when off
    /// the view.
    fn texels(&self, lo: [f32; 2], hi: [f32; 2]) -> Option<[u32; 4]> {
        let t = self.texel as f32;
        // Texel centres inside the box: (i + 0.5) t in [lo, hi].
        let x0 = dmath::ceil(lo[0] / t - 0.5).max(0.0);
        let y0 = dmath::ceil(lo[1] / t - 0.5).max(0.0);
        let x1 = (dmath::floor(hi[0] / t - 0.5) + 1.0).min(self.gw as f32);
        let y1 = (dmath::floor(hi[1] / t - 0.5) + 1.0).min(self.gh as f32);
        if !(x1 > x0 && y1 > y0) {
            return None;
        }
        Some([x0 as u32, y0 as u32, x1 as u32, y1 as u32])
    }

    fn mark(&mut self, r: [u32; 4]) {
        self.drawn = union(self.drawn, Some(r));
    }

    /// Draws one particle (`look` its emitter's), as `particle.vert` and `particle.frag` do.
    fn draw(&mut self, q: &Particle, look: &Look, frames: [u32; 2]) {
        let flat = q.facing != [0.0; 3];
        if flat {
            self.draw_flat(q, look, frames);
            return;
        }
        let Some((c, d)) = self.project(q.position) else { return };
        let mut size = q.size * self.focal / d;
        let e = [q.position[0] + 0.5 * q.stretch[0], q.position[1] + 0.5 * q.stretch[1], q.position[2] + 0.5 * q.stretch[2]];
        let s = match self.project(e) {
            Some((ce, _)) => [2.0 * (ce[0] - c[0]), 2.0 * (ce[1] - c[1])],
            None => [0.0, 0.0],
        };
        let sl = (s[0] * s[0] + s[1] * s[1]).sqrt();
        if size <= 0.0 && sl <= 0.0 {
            return;
        }
        size = size.max(self.min_px);
        let (right, len) = if sl > 1e-3 {
            ([s[0] / sl, s[1] / sl], size + sl)
        } else {
            let (sn, cs) = dmath::sin_cos(q.rotation);
            ([cs, -sn], size)
        };
        let up = [-right[1], right[0]];
        let hx = (right[0].abs() * len + up[0].abs() * size) * 0.5;
        let hy = (right[1].abs() * len + up[1].abs() * size) * 0.5;
        let Some(r) = self.texels([c[0] - hx, c[1] - hy], [c[0] + hx, c[1] + hy]) else { return };
        let capsule = q.capsule && sl > 1e-3;
        let half_body = 0.5 * sl / size;
        let (rgb, alpha) = ([q.color[0] * look.lit, q.color[1] * look.lit, q.color[2] * look.lit], q.color[3]);
        let cell = look.tex.map(|t| t.cell(q.frame, frames));
        let t = self.texel as f32;
        let mut any = false;
        for y in r[1]..r[3] {
            let dy = (y as f32 + 0.5) * t - c[1];
            // The texels of this row the quad can reach: |along| <= len / 2 and |across| <= size / 2
            // are each a band of x, and they meet in a span; it is widened by a quarter of a texel
            // each side (two pixels: far more than the rounding of these sums), and every texel in
            // it is still tested below exactly as before, so the drawing is the same as trying
            // every texel of the box (a long slanted beam's box is mostly empty).
            let (Some(a), Some(b)) = (band(right[0], dy * right[1], 0.5 * len), band(up[0], dy * up[1], 0.5 * size)) else { continue };
            let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
            if hi < lo {
                continue;
            }
            let xa = dmath::ceil((c[0] + lo) / t - 0.75).clamp(r[0] as f32, r[2] as f32) as u32;
            let xb = (dmath::floor((c[0] + hi) / t - 0.25) + 1.0).clamp(xa as f32, r[2] as f32) as u32;
            for x in xa..xb {
                let dd = [(x as f32 + 0.5) * t - c[0], dy];
                let along = dd[0] * right[0] + dd[1] * right[1];
                let v = 0.5 - (dd[0] * up[0] + dd[1] * up[1]) / size;
                let u = if capsule {
                    let xw = along / size;
                    0.5 + xw.signum() * (xw.abs() - half_body).max(0.0)
                } else {
                    along / len + 0.5
                };
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    continue;
                }
                if self.shade(x, y, u, v, cell, q.additive, rgb, alpha) {
                    any = true;
                }
            }
        }
        if any {
            self.mark(r);
        }
    }

    /// A flat quad (facing up, or the plane variant's): every texel centre's ray met with its
    /// plane.
    fn draw_flat(&mut self, q: &Particle, look: &Look, frames: [u32; 2]) {
        let n = q.facing;
        let reference = if n[1].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
        let a0 = normalize(cross(reference, n));
        let b0 = cross(n, a0);
        let (sn, cs) = dmath::sin_cos(q.rotation);
        let a = [a0[0] * cs + b0[0] * sn, a0[1] * cs + b0[1] * sn, a0[2] * cs + b0[2] * sn];
        let b = [b0[0] * cs - a0[0] * sn, b0[1] * cs - a0[1] * sn, b0[2] * cs - a0[2] * sn];
        let h = 0.5 * q.size;
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        for (i, j) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let p = [q.position[0] + h * (i * a[0] + j * b[0]), q.position[1] + h * (i * a[1] + j * b[1]), q.position[2] + h * (i * a[2] + j * b[2])];
            // A corner behind the eye: the quad reaches past the view's edge on that side.
            let s = match self.project(p) {
                Some((s, _)) => s,
                None => {
                    lo = [0.0, 0.0];
                    hi = [WIDTH as f32, HEIGHT as f32];
                    continue;
                }
            };
            lo = [lo[0].min(s[0]), lo[1].min(s[1])];
            hi = [hi[0].max(s[0]), hi[1].max(s[1])];
        }
        let Some(r) = self.texels(lo, hi) else { return };
        let eye = [0.0, 0.0, EYE_DISTANCE];
        let (rgb, alpha) = ([q.color[0] * look.lit, q.color[1] * look.lit, q.color[2] * look.lit], q.color[3]);
        let cell = look.tex.map(|t| t.cell(q.frame, frames));
        let rel = [q.position[0] - eye[0], q.position[1] - eye[1], q.position[2] - eye[2]];
        let num = dot(rel, n);
        let t = self.texel as f32;
        let mut any = false;
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                let dir = [((x as f32 + 0.5) * t - WIDTH as f32 * 0.5) / self.focal, -((y as f32 + 0.5) * t - HEIGHT as f32 * 0.5) / self.focal, -1.0];
                let den = dot(dir, n);
                if den.abs() < 1e-6 {
                    continue;
                }
                let k = num / den;
                if k * 1.0 < NEAR {
                    continue;
                }
                let local = [eye[0] + dir[0] * k - q.position[0], eye[1] + dir[1] * k - q.position[1], eye[2] + dir[2] * k - q.position[2]];
                let u = dot(local, a) / q.size + 0.5;
                let v = 0.5 - dot(local, b) / q.size;
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    continue;
                }
                if self.shade(x, y, u, v, cell, q.additive, rgb, alpha) {
                    any = true;
                }
            }
        }
        if any {
            self.mark(r);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn shade(&mut self, x: u32, y: u32, u: f32, v: f32, cell: Option<TexCell<'_>>, additive: f32, rgb: [f32; 3], alpha: f32) -> bool {
        let tx = match cell {
            Some(c) => c.sample(u, v),
            None => [1.0; 4],
        };
        let a = (tx[3] * alpha).clamp(0.0, 1.0);
        if a < 1.0 / 512.0 {
            return false;
        }
        let e = self.exposure;
        let lin = [rgb[0] * tx[0] * e, rgb[1] * tx[1] * e, rgb[2] * tx[2] * e];
        let mut aces = None;
        let keep = 1.0 - a * (1.0 - additive);
        let i = (y * self.gw + x) as usize;
        for l in &mut self.layers {
            let c = match l.curve {
                Curve::Clamp => lin.map(|v| display(Curve::Clamp, v)),
                Curve::Aces => *aces.get_or_insert_with(|| lin.map(|v| display(Curve::Aces, v))),
            };
            let p = &mut l.px[i];
            for k in 0..3 {
                p[k] = (c[k] * a + p[k] * keep).max(0.0);
            }
        }
        self.writes += 1;
        true
    }
}

/// The offsets `dx` with `|dx k + c| <= h` (a band across a row): `None` when there are none (`k`
/// is 0 and `|c| > h`), every offset when `k` is 0 and `|c| <= h`.
fn band(k: f32, c: f32, h: f32) -> Option<(f32, f32)> {
    if k.abs() < 1e-6 {
        return if c.abs() <= h { Some((f32::MIN, f32::MAX)) } else { None };
    }
    let (a, b) = ((-h - c) / k, (h - c) / k);
    Some((a.min(b), a.max(b)))
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt();
    if l > 1e-9 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// The seconds the check draws: windows of [`SPAN_S`] round every moment something can begin or
/// end, merged where they overlap, in order.
pub fn windows(effect: &Effect, params: &Params) -> Vec<(f64, f64)> {
    let life = f64::from(effect.max_lifetime());
    let mut starts: Vec<f64> = vec![0.0];
    let mut last_onset = 0.0f64;
    for e in &effect.emitters {
        let d = f64::from(e.delay);
        starts.push(d);
        last_onset = last_onset.max(d);
        if e.rate * params.rate > 0.0 {
            if let Some(dur) = e.duration {
                starts.push(d + f64::from(dur) - 0.5);
                starts.push(d + f64::from(dur) + f64::from(e.lifetime[1]) - 0.5);
            }
        }
        for b in &e.bursts {
            let t0 = d + f64::from(b.time);
            starts.push(t0);
            last_onset = last_onset.max(t0);
            if b.interval > 0.0 && b.cycles > 1 {
                let last = t0 + f64::from(b.cycles - 1) * f64::from(b.interval);
                starts.push(last - 0.5);
                starts.push(last + f64::from(e.lifetime[1]) - 0.5);
            }
        }
    }
    // The steady state: every onset passed and the longest life over.
    starts.push(last_onset + life);
    let end = effect.finished_after().map(f64::from);
    let mut spans: Vec<(f64, f64)> = starts
        .into_iter()
        .map(|s| {
            let a = (s - 0.25).max(0.0);
            let b = a + SPAN_S;
            (a, end.map_or(b, |e| b.min(e + 0.1)))
        })
        .filter(|(a, b)| b > a)
        .collect();
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
    for (a, b) in spans {
        match merged.last_mut() {
            Some(m) if a <= m.1 => m.1 = m.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}

/// A placement the check draws from.
struct View {
    name: &'static str,
    at: [f32; 3],
    target: Option<[f32; 3]>,
}

fn views(effect: &Effect) -> Vec<View> {
    let mut v = vec![View { name: "the emitter at the centre", at: [0.0; 3], target: None }];
    if effect.emitters.iter().any(|e| e.beam.is_some()) {
        // Corner to corner over 80% of the view's diagonal (7.07 m at 3 m): a longer path sways
        // more (its displacement is a share of its length), and this one's sway stays in view.
        v.push(View { name: "a beam across the view", at: [-2.45, -1.38, 0.0], target: Some([2.45, 1.38, 0.0]) });
    }
    v
}

/// The work a check of `effect` would take at most (an estimate made before any is spent: frames
/// × (particles evaluated + the texels drawn and watched)).
pub fn estimate(effect: &Effect, params: &Params, opts: &Options) -> u64 {
    let seconds: f64 = windows(effect, params).iter().map(|(a, b)| b - a).sum();
    let frames = seconds * opts.fps;
    // Each frame of each placement and seed is evaluated and drawn once, into every layer at once
    // (a background and a curve), and every layer is watched.
    let passes = views(effect).len() as f64 * f64::from(seeds(effect, opts));
    let layers = layers(effect).len() as f64;
    let texels = f64::from(WIDTH.div_ceil(opts.texel) * HEIGHT.div_ceil(opts.texel));
    let per_particle = effect.emitters.iter().map(|e| eval::work_per_particle(e) as f64).fold(1.0, f64::max);
    let particles = (f64::from(effect.peak()) * f64::from(params.rate.max(0.0))).min(MAX_PARTICLES as f64);
    (frames * passes * (particles * per_particle + texels * (f64::from(MAX_FILL) + 1.1 * layers))) as u64
}

fn seeds(effect: &Effect, opts: &Options) -> u32 {
    if effect.emitters.iter().any(|e| e.beam.is_some()) {
        opts.seeds.max(1)
    } else {
        1
    }
}

fn blended(effect: &Effect) -> bool {
    effect.emitters.iter().any(|e| e.additive < 1.0)
}

/// The measured flash check of `effect` played with `params` (see the module docs).
pub fn measure(effect: &Effect, params: &Params) -> Measured {
    measure_with(effect, params, &Options::default())
}

/// [`measure`] with other options (for measuring the check itself).
pub fn measure_with(effect: &Effect, params: &Params, opts: &Options) -> Measured {
    measure_in(effect, params, opts, &Scene::default())
}

/// [`measure_with`] in a world: its exposure, and the pixels of the effect's asset textures.
pub fn measure_in(effect: &Effect, params: &Params, opts: &Options, scene: &Scene) -> Measured {
    let mut out = Measured { view: "", background: "", exposure: scene.exposure, ..Measured::default() };
    let spans = windows(effect, params);
    let seconds: f64 = spans.iter().map(|(a, b)| b - a).sum();
    if seconds > MAX_SECONDS {
        out.unverified = Some(format!("it would take {seconds:.0} s of frames to see every start and end (at most {MAX_SECONDS:.0}): fewer separate bursts and delays"));
        return out;
    }
    let need = estimate(effect, params, opts);
    out.estimate = need;
    if need > opts.max_work {
        out.unverified = Some(format!(
            "it is estimated at {need} units of work to draw and score, over the check's ceiling of {} (pictura::MAX_WORK, about two seconds of a laptop's core): fewer, smaller or shorter-lived particles, or fewer beam branches and reshapes",
            opts.max_work
        ));
        return out;
    }
    let assets = asset_texs(effect, scene);
    if let Some(p) = unknown_flipbook(effect, &assets) {
        out.unverified = Some(format!("the frames of its asset texture '{p}' could not be read, and a flipbook's frames can flash: the check draws an asset flipbook only from its pixels"));
        return out;
    }
    let looks = looks(effect, &assets);
    let layers = layers(effect);
    let mut particles = Vec::new();
    let mut expected = vec![0.0f32; effect.emitters.len()];
    let mut cells = Cells::default();
    for view in views(effect) {
        for s in 0..seeds(effect, opts) {
            let seed = eval::seed_of(1, 0.0, s);
            let inst = Instance { target: view.target, ..Instance::new(effect, *params, seed, 0.0, Placement::at(view.at)) };
            for &(a, b) in &spans {
                // One canvas draws every background and curve; each has its own history and watch,
                // fed exactly as if it were drawn alone.
                let mut canvas = Canvas::new(opts.texel, &layers, opts.widen);
                canvas.exposure = scene.exposure;
                let mut watched: Vec<(History, Watch)> = layers.iter().map(|_| (History::default(), Watch::new("check"))).collect();
                let n = dmath::ceil_f64((b - a) * opts.fps) as u32;
                for i in 0..n {
                    let t = a + f64::from(i) / opts.fps;
                    out.work += frame_particles(&inst, effect, t, &mut expected, &mut particles);
                    canvas.clear();
                    draw_frame(&mut canvas, &particles, &looks, effect);
                    out.work += canvas.writes;
                    let region = union(canvas.drawn, canvas.before).unwrap_or([0, 0, 0, 0]);
                    out.frames += 1;
                    for (layer, (history, watch)) in canvas.layers.iter().zip(&mut watched) {
                        let bg = layer.bg;
                        let (bl, br) = vigil::measure(bg, bg, bg);
                        let (gw, px) = (canvas.gw, &layer.px);
                        history.update_texels(opts.texel, (WIDTH, HEIGHT), region, (bl, br), &mut cells, |x, y| {
                            let p = px[(y * gw + x) as usize];
                            if p == [bg; 3] {
                                return (bl, br);
                            }
                            vigil::measure(p[0].min(1.0), p[1].min(1.0), p[2].min(1.0))
                        });
                        out.work += u64::from((region[2] - region[0]) * (region[3] - region[1])) + u64::from(cells.width * cells.height);
                        watch.feed(&cells, t);
                        let r = watch.report;
                        let worse = r.area.max(r.red_area) > out.area.max(out.red_area) || (r.over && !out.over);
                        out.flashes = out.flashes.max(r.flashes);
                        out.red_flashes = out.red_flashes.max(r.red_flashes);
                        if worse || out.view.is_empty() {
                            let bg_name = match (layer.curve, bg == 0.0) {
                                (Curve::Aces, true) => "black",
                                (Curve::Aces, false) => "white",
                                (Curve::Clamp, true) => "black, not tone-mapped",
                                (Curve::Clamp, false) => "white, not tone-mapped",
                            };
                            (out.at_s, out.view, out.background, out.seed) = (t, view.name, bg_name, s);
                        }
                        (out.area, out.red_area) = (out.area.max(r.area), out.red_area.max(r.red_area));
                        if r.over {
                            out.over = true;
                        }
                    }
                    if out.over && opts.stop_at_failure {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// The frames the check draws of `effect` at once: over black (what brightens) and, for effects
/// with blended particles, over white (what darkens), each with the ACES curve and without.
fn layers(effect: &Effect) -> Vec<(f32, Curve)> {
    let bgs: &[f32] = if blended(effect) { &[0.0, 1.0] } else { &[0.0] };
    bgs.iter().flat_map(|&b| [(b, Curve::Aces), (b, Curve::Clamp)]).collect()
}

/// What a flash governor over several effects needs of one effect (the next stage's, docs/design/
/// VFX.md "Photosensitivity"): the same frames the check draws, summarised 60 times a second
/// from the effect's start for [`COVERAGE_S`] (or until it ends), at the reference view (the
/// emitter at the centre; with beams, the larger of that and a beam across the view), one seed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coverage {
    /// Seconds between samples (1/60).
    pub step_s: f32,
    /// The share of the view the effect shows on (over black it brightens a texel by at least
    /// 0.1 of luminance or by a red value over 20; over white it darkens one by 0.1).
    pub cover: Vec<f32>,
    /// The share of the view that changed by a transition's worth (0.1 of luminance, either way,
    /// or a red value of 20) since the sample before: what a start, an end, a flicker or a beam
    /// taking a new shape does to the view.
    pub changed: Vec<f32>,
    /// The mean luminance it adds to the view over black, and takes from it over white.
    pub up: Vec<f32>,
    pub down: Vec<f32>,
    /// The share of the view it makes saturated red with a red value over 20.
    pub red: Vec<f32>,
    /// The largest share its start changes at once (from nothing before it).
    pub onset: f32,
    /// Work done (as [`Measured::work`]).
    pub work: u64,
}

/// Seconds of an effect's onset [`coverage`] follows.
pub const COVERAGE_S: f64 = 1.0;

/// The covered share, its changes and its light of `effect` played with `params` over its onset
/// (a pure function of the effect: the same numbers on every machine; see [`Coverage`]).
pub fn coverage(effect: &Effect, params: &Params) -> Coverage {
    let looks = looks(effect, &[]);
    let end = effect.finished_after().map_or(COVERAGE_S, |f| f64::from(f).min(COVERAGE_S));
    let n = dmath::floor_f64(end * FPS) as usize + 1;
    let mut out = Coverage { step_s: (1.0 / FPS) as f32, cover: vec![0.0; n], changed: vec![0.0; n], up: vec![0.0; n], down: vec![0.0; n], red: vec![0.0; n], onset: 0.0, work: 0 };
    let seed = eval::seed_of(1, 0.0, 0);
    let mut particles = Vec::new();
    let mut expected = vec![0.0f32; effect.emitters.len()];
    for view in views(effect) {
        let inst = Instance { target: view.target, ..Instance::new(effect, *params, seed, 0.0, Placement::at(view.at)) };
        let mut canvas = Canvas::new(TEXEL, &[(0.0, Curve::Aces), (1.0, Curve::Aces)], true);
        let texels = (canvas.gw * canvas.gh) as f32;
        let mut last: Vec<(f32, f32)> = vec![(0.0, 0.0); (canvas.gw * canvas.gh) as usize];
        for i in 0..n {
            let t = i as f64 / FPS;
            out.work += frame_particles(&inst, effect, t, &mut expected, &mut particles);
            canvas.clear();
            draw_frame(&mut canvas, &particles, &looks, effect);
            out.work += 2 * canvas.writes + 2 * texels as u64;
            let (mut cover, mut changed, mut up, mut down, mut red) = (0u32, 0u32, 0.0f32, 0.0f32, 0u32);
            let (black, white) = (&canvas.layers[0], &canvas.layers[1]);
            for (k, (b, w)) in black.px.iter().zip(&white.px).enumerate() {
                let (lb, rb) = vigil::measure(b[0].min(1.0), b[1].min(1.0), b[2].min(1.0));
                let (lw, _) = vigil::measure(w[0].min(1.0), w[1].min(1.0), w[2].min(1.0));
                let shows = lb >= 0.1 || rb > 20.0 / 320.0 || 1.0 - lw >= 0.1;
                cover += u32::from(shows);
                red += u32::from(rb > 20.0 / 320.0);
                up += lb;
                down += 1.0 - lw;
                let (pl, pr) = last[k];
                changed += u32::from((lb - pl).abs() >= 0.1 || (rb - pr).abs() > 20.0 / 320.0);
                last[k] = (lb, rb);
            }
            let share = |c: u32| c as f32 / texels;
            out.cover[i] = out.cover[i].max(share(cover));
            out.changed[i] = out.changed[i].max(share(changed));
            out.up[i] = out.up[i].max(up / texels);
            out.down[i] = out.down[i].max(down / texels);
            out.red[i] = out.red[i].max(share(red));
            out.onset = out.onset.max(share(cover));
        }
    }
    out
}

/// Each emitter's look (texture, flipbook grid, light); `assets`: each emitter's asset texture
/// when its pixels are known (none: every asset texture a solid square).
fn looks<'a>(effect: &Effect, assets: &'a [Option<Tex>]) -> Vec<Look<'a>> {
    effect
        .emitters
        .iter()
        .enumerate()
        .map(|(k, e)| {
            let tex = match &e.texture {
                TextureRef::Builtin(n) => builtin_tex(n),
                TextureRef::Asset(_) => assets.get(k).and_then(Option::as_ref),
            };
            let grid = match (&e.flipbook, tex) {
                (Some(fb), _) => [fb.cols, fb.rows],
                (None, Some(t)) => t.grid,
                (None, None) => [1, 1],
            };
            Look { tex, grid, lit: if e.lit { LIT } else { 1.0 } }
        })
        .collect()
}

/// The particles of `inst` at `t` into `particles`, thinned as the engine's budget thins them
/// past [`MAX_PARTICLES`]; the work done.
fn frame_particles(inst: &Instance, effect: &Effect, t: f64, expected: &mut [f32], particles: &mut Vec<Particle>) -> u64 {
    eval::expected(inst, t, expected);
    let total: f32 = expected.iter().sum();
    let keep = if total > MAX_PARTICLES as f32 { MAX_PARTICLES as f32 / total } else { 1.0 };
    let plans: Vec<EmitterPlan> = (0..effect.emitters.len()).map(|k| EmitterPlan { keep, material: k as u16, ..EmitterPlan::default() }).collect();
    particles.clear();
    let mut st = EvalStats::default();
    eval::evaluate(inst, t, &plans, MAX_PARTICLES * 2, u64::MAX, particles, &mut st);
    st.work
}

/// One frame: every particle, in order, with the fill thinned past [`MAX_FILL`] screens.
fn draw_frame(canvas: &mut Canvas, particles: &[Particle], looks: &[Look], effect: &Effect) {
    let screen = f64::from(canvas.gw * canvas.gh);
    // The fill each would take (its quad's texels); past the cap, each is kept by its own hash.
    let mut fill = 0.0f64;
    for q in particles {
        fill += footprint(canvas, q);
    }
    let cap = f64::from(MAX_FILL) * screen;
    let keep = if fill > cap { (cap / fill) as f32 } else { 1.0 };
    for q in particles {
        if keep < 1.0 && (q.id >> 8) as f32 / 16_777_216.0 >= keep {
            continue;
        }
        let k = usize::from(q.material).min(looks.len() - 1);
        let frames = effect.emitters[k].flipbook.map_or(looks[k].grid, |fb| [fb.cols, fb.rows]);
        canvas.draw(q, &looks[k], frames);
    }
}

/// Texels a particle's quad covers (an estimate for the fill cap).
fn footprint(canvas: &Canvas, q: &Particle) -> f64 {
    let Some((_, d)) = canvas.project(q.position) else { return 0.0 };
    let size = (q.size * canvas.focal / d).max(canvas.min_px);
    let s = q.stretch;
    let sl = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt() * canvas.focal / d;
    let t = canvas.texel as f32;
    f64::from((size * (size + sl)) / (t * t)).min(f64::from(canvas.gw * canvas.gh))
}

/// One frame as the check draws it, for comparing with the engine's own frames: the effect at
/// `t` seconds after it starts, the emitter at `at` aiming at `target`, `seed` (the instance's),
/// over `background` (linear grey), tone-mapped or not, at `texel` pixels a sample, not widened.
/// Linear display values, row by row, `WIDTH / texel` across.
#[allow(clippy::too_many_arguments)]
pub fn frame(effect: &Effect, params: &Params, seed: u32, at: [f32; 3], target: Option<[f32; 3]>, t: f64, texel: u32, background: f32, tone_mapped: bool) -> Vec<[f32; 3]> {
    let looks = looks(effect, &[]);
    let inst = Instance { target, ..Instance::new(effect, *params, seed, 0.0, Placement::at(at)) };
    let mut particles = Vec::new();
    let mut expected = vec![0.0f32; effect.emitters.len()];
    frame_particles(&inst, effect, t, &mut expected, &mut particles);
    let mut canvas = Canvas::new(texel, &[(background, if tone_mapped { Curve::Aces } else { Curve::Clamp })], false);
    draw_frame(&mut canvas, &particles, &looks, effect);
    canvas.layers.swap_remove(0).px
}

#[cfg(test)]
mod tests;
