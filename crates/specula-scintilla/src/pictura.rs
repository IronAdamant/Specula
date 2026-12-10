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
//! at most [`MAX_PARTICLES`] particles a frame and at most [`Options::fill_cap`] screens of fill a frame
//! ([`MAX_FILL`] by default, the engine's own frame's cap),
//! past which they are thinned **as the engine's frame thins them, by the same functions**
//! ([`Thin`]: each particle kept by its rank, the fill cap's share held steady and its edge faded,
//! [`crate::rarus`]), so the check draws what the engine would draw. [`Measured::work`] counts particles evaluated, texels drawn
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
use crate::budget::{self, Candidate, Scratch, Share};
use crate::eval::{self, EmitterPlan, EvalStats, Instance, Particle, Placement};
use crate::rarus;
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
/// Screens of particle pixels drawn a frame, at most, unless told otherwise
/// ([`Options::fill_cap`], [`Thin::fill_cap`]): **the engine's own frame's cap**, `fill_cap` 3.0 in
/// its `[vfx]` budget on a discrete adapter (`crates/specula/src/vfx.rs`, `Budget::defaults`; 1.5
/// on an integrated one), so that the check and the frame do not differ silently. It was 4 until
/// 2026-12-11, while the engine's was 3 (the effects lane's triage, fx11's "not done"). The one
/// named constant for it: the engine may read it.
pub const MAX_FILL: f32 = 3.0;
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
/// What [`estimate`] is held to (by tests) over every effect measured: never under the work the check
/// does (all of it: no stop at the first failing frame); within [`ESTIMATE_FACTOR`] of it where
/// the work is a tenth of the ceiling or more (where an estimate refuses), and within
/// [`ESTIMATE_FACTOR_SMALL`] below that (a small effect's reach, worst-case speeds and noise
/// included, is drawn much smaller than the box the estimate watches).
///
/// Raised from 5 and 16 on 2026-11-28, when the estimate was made never to be under the work: a
/// quad larger than the view is charged the share of its texture the view can show, of the whole
/// quad, where it was charged the texture's mean share of the view alone (a smoke corner was
/// estimated at 12.88 M for 13.83 M of work). Measured over every corner of the effects library
/// (1,915 sets) after: estimate over work at least 1.22; where the work is a tenth of the ceiling
/// or more (687 sets) 1.31 least, 2.16 median, 7.24 greatest (a fire of radius 5 and size 10 laid
/// flat: a flat quad's visible part is not known, so it is charged its frame's whole share of its
/// whole quad, up to its box in the view);
/// 19.01 greatest below that (motes laid flat at size 10).
///
/// Measured again on 2026-11-28, after a flat quad came to be charged its area on the screen in
/// closed form and a large fire's sheets came to be born at its puffing rate (1,915 sets): least
/// 1.22, median 2.29; where the work is a tenth of the ceiling or more (663 sets) 1.31 least, 2.15
/// median, **8.77 greatest, over this factor** (a fire of radius 5, height 3, smoke 1, flicker
/// 0.6, size 10, plane: its sheets now live up to the format's ten seconds, fewer drawn, while the
/// estimate's draw part stays at the fill cap); 19.01 greatest below a tenth (the same motes).
///
/// **The factor is what is measured** (the lead's decision, 2026-11-28): 10 where the work is a
/// tenth of the ceiling or more (8.77 measured, the factor the next round above it), 20 below (19.01
/// measured). It bounds how far the estimate may refuse what the check could have afforded; a
/// check still stops itself at the ceiling whatever the estimate said.
pub const ESTIMATE_FACTOR: f64 = 10.0;
pub const ESTIMATE_FACTOR_SMALL: f64 = 20.0;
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
    /// Screens of particle pixels a frame past which it thins as the engine's frame thins
    /// ([`MAX_FILL`], the engine's discrete default; the engine's own setting where it is known).
    pub fill_cap: f32,
}

impl Default for Options {
    fn default() -> Self {
        Options { texel: TEXEL, fps: FPS, seeds: SEEDS, widen: true, stop_at_failure: true, max_work: MAX_WORK, fill_cap: MAX_FILL }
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
    /// The largest share whose cells flashed more than three times a second of either kind
    /// ([`vigil::Report::any_area`]: what the check fails on).
    pub any_area: f32,
    /// Where the worst was: seconds after the effect started, the placement, background, seed.
    pub at_s: f64,
    pub view: &'static str,
    pub background: &'static str,
    pub seed: u32,
    /// Frames drawn and fed.
    pub frames: u32,
    /// Particles evaluated, texels drawn and texels watched.
    pub work: u64,
    /// [`Measured::work`] by its parts: particles evaluated, texels drawn, texels watched.
    pub work_parts: [u64; 3],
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
        let (what, n, area) = if self.any_area > self.area.max(self.red_area) + 1e-6 {
            ("flashes and red flashes", self.flashes.max(self.red_flashes), self.any_area)
        } else if self.red_area > self.area {
            ("red flashes", self.red_flashes, self.red_area)
        } else {
            ("flashes", self.flashes, self.area)
        };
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

    /// The texels a particle's quad can touch (a box round it, as [`Canvas::draw`] bounds its
    /// rows), how many it can write in the view, and how many its whole quad covers, in the view
    /// or out of it, and for a quad unstretched (a square turned any way) the nearest and farthest
    /// its visible part reaches from its centre, in half sides (`None`: off the view or behind the eye).
    fn extent(&self, q: &Particle) -> Option<Extent> {
        let area = |r: [u32; 4]| f64::from((r[2] - r[0]) * (r[3] - r[1]));
        if q.facing != [0.0; 3] {
            // The quad as `draw_flat` lays it (its own turn about its normal), corner by corner.
            let n = q.facing;
            let reference = if n[1].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
            let a0 = normalize(cross(reference, n));
            let b0 = cross(n, a0);
            let (sn, cs) = dmath::sin_cos(q.rotation);
            let a = [a0[0] * cs + b0[0] * sn, a0[1] * cs + b0[1] * sn, a0[2] * cs + b0[2] * sn];
            let b = [b0[0] * cs - a0[0] * sn, b0[1] * cs - a0[1] * sn, b0[2] * cs - a0[2] * sn];
            let h = 0.5 * q.size;
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            let mut corners = [[0.0f32; 2]; 4];
            let mut near = f32::MAX;
            let mut behind = false;
            // In order round the square, so that the projected corners are the quadrilateral's.
            for (k, (i, j)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().enumerate() {
                let p = [q.position[0] + h * (i * a[0] + j * b[0]), q.position[1] + h * (i * a[1] + j * b[1]), q.position[2] + h * (i * a[2] + j * b[2])];
                match self.project(p) {
                    Some((s, z)) => {
                        corners[k] = s;
                        near = near.min(z);
                        lo = [lo[0].min(s[0]), lo[1].min(s[1])];
                        hi = [hi[0].max(s[0]), hi[1].max(s[1])];
                    }
                    None => {
                        behind = true;
                        lo = [0.0, 0.0];
                        hi = [WIDTH as f32, HEIGHT as f32];
                    }
                }
            }
            let r = self.texels(lo, hi)?;
            let t = self.texel as f32;
            if behind {
                // A corner behind the eye: the quad reaches past the view's edge; all of it.
                return Some((r, area(r), area(r), None));
            }
            // **Its area on the screen in closed form** (the doubt of 2026-11-28: a flat quad was
            // charged the box of every turn of it, about twice its area face on and far more
            // slanted). A square seen in perspective is a convex quadrilateral whose corners are
            // the projected ones: its area A (the shoelace formula) and perimeter P, in texels.
            // Texel centres inside a convex region number at most A + P/2 + 1 (the lattice-point
            // bound for convex sets), which is what is charged for the whole quad.
            //
            // Its texture is not spread evenly over that area: a plane element dS at depth z
            // (along the view's axis) is drawn over f²·D·dS / z³ pixels, D the eye's distance from
            // the quad's plane (the solid angle dS·cos θ / r², over cos³ α of the image plane off
            // the axis, with r cos α = z and r cos θ = D). So a share s of the texture's texels
            // covers at most s·size²·f²·D / z_near³ pixels, z_near its nearest corner's depth (z is
            // linear over the plane), however the texture lies on it: the quad is charged A·κ
            // with κ = (size²·f²·D / z_near³) / A ≥ 1, so that [`sample_extent`]'s share of it is
            // that bound, and the A + P/2 + 1 of its outline on top.
            let shoelace = (0..4).map(|k| corners[k][0] * corners[(k + 1) % 4][1] - corners[(k + 1) % 4][0] * corners[k][1]).sum::<f32>().abs() * 0.5;
            let perimeter: f32 = (0..4).map(|k| dist2(corners[k], corners[(k + 1) % 4])).sum();
            let eye = [0.0, 0.0, EYE_DISTANCE];
            let d = dot([q.position[0] - eye[0], q.position[1] - eye[1], q.position[2] - eye[2]], n).abs();
            let most = q.size * q.size * self.focal * self.focal * d / (near * near * near);
            let px = f64::from(shoelace.max(most).max(0.0)) / f64::from(t * t);
            let whole = px + f64::from(perimeter / t) * 0.5 + 1.0;
            return Some((r, area(r), whole, None));
        }
        let (c, d) = self.project(q.position)?;
        let size = (q.size * self.focal / d).max(self.min_px);
        let e = [q.position[0] + 0.5 * q.stretch[0], q.position[1] + 0.5 * q.stretch[1], q.position[2] + 0.5 * q.stretch[2]];
        let s = match self.project(e) {
            Some((ce, _)) => [2.0 * (ce[0] - c[0]), 2.0 * (ce[1] - c[1])],
            None => [0.0, 0.0],
        };
        let sl = (s[0] * s[0] + s[1] * s[1]).sqrt();
        let len = if sl > 1e-3 { size + sl } else { size };
        let h = 0.5 * (len + size);
        let r = self.texels([c[0] - h, c[1] - h], [c[0] + h, c[1] + h])?;
        let t = self.texel as f32;
        let whole = f64::from((len / t + 1.5) * (size / t + 1.5));
        // Unstretched, the quad is its texture turned and scaled: what of it is in the view lies
        // between the nearest and the farthest point of the visible box from its centre.
        let reach = (sl <= 1e-3).then(|| {
            let b = [r[0] as f32 * t, r[1] as f32 * t, r[2] as f32 * t, r[3] as f32 * t];
            let dx = (b[0] - c[0]).max(c[0] - b[2]).max(0.0);
            let dy = (b[1] - c[1]).max(c[1] - b[3]).max(0.0);
            let fx = (c[0] - b[0]).abs().max((b[2] - c[0]).abs());
            let fy = (c[1] - b[1]).abs().max((b[3] - c[1]).abs());
            let half = (0.5 * size).max(1e-3);
            [(dx * dx + dy * dy).sqrt() / half, (fx * fx + fy * fy).sqrt() / half]
        });
        Some((r, area(r).min(whole), whole, reach))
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

/// The distance between two screen points.
fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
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

/// The work a check of `effect` would take at most, said before any is spent: a bound computed
/// from the effect's own extent at the check's own view, frame by frame over the frames it draws.
/// For each emitter at each frame: what the evaluator visits of it then and how many of those can
/// be alive (its stream's births over its longest life, its bursts' cycles still alive), each at
/// its own cost ([`eval::work_per_particle`]); the texels each of them can write (its largest
/// size and streak at the nearest depth its box reaches, widened to [`MIN_TEXELS`], with the
/// rounding of a slanted quad to texels), the frame's sum held to the fill cap; and, for every
/// layer, the texels watched (the projected box of every emitter alive this frame or the last,
/// and the watch's cells; a window's first frame watches the whole view). An emitter whose box
/// reaches behind the near plane covers the view. Held against [`Measured::work`] by tests over
/// the built-ins, random effects and the effects library's corners: never under it, and within
/// a stated factor of it (docs/design/VFX.md, "The measured check").
pub fn estimate(effect: &Effect, params: &Params, opts: &Options) -> u64 {
    estimate_parts(effect, params, opts).iter().sum::<f64>() as u64
}

/// One emitter's particles in one sampled frame ([`sample_extent`]): their texels' box and how
/// many texels they can write (`None`: none drawn).
type Sampled = Option<([f32; 4], f64)>;
/// What [`Canvas::extent`] says of one particle: its texels' box in the view, the texels it can
/// write there, the texels its whole quad covers, and (unstretched) how far from its centre its
/// visible part reaches, in half sides.
type Extent = ([u32; 4], f64, f64, Option<[f32; 2]>);

/// Rings of a frame's texels by their distance from its centre, out to a corner (√2 half sides).
const RINGS: usize = 32;

/// One flipbook frame's alphas, sorted: all of them, and ring by ring of distance from the
/// frame's centre.
struct FrameAlphas {
    all: Vec<f32>,
    rings: Vec<Vec<f32>>,
}

impl FrameAlphas {
    /// Frame `f` of `t` in a grid of `frames`, its texels sampled to about 4,096.
    fn of(t: &Tex, f: usize, frames: [u32; 2]) -> Self {
        let c = t.cell(f as u16, frames);
        let (cw, ch) = (c.cw.max(1), c.ch.max(1));
        let n = cw * ch;
        let (mut all, mut rings) = (Vec::new(), vec![Vec::new(); RINGS]);
        for i in (0..n).step_by((n / 4096).max(1)) {
            let (x, y) = (i % cw, i / cw);
            let a = t.rgba.get((c.oy + y) * t.w + c.ox + x).map_or(0.0, |p| p[3]);
            let (u, v) = ((x as f32 + 0.5) / cw as f32 * 2.0 - 1.0, (y as f32 + 0.5) / ch as f32 * 2.0 - 1.0);
            let ring = ((u * u + v * v).sqrt() / std::f32::consts::SQRT_2 * RINGS as f32) as usize;
            all.push(a);
            rings[ring.min(RINGS - 1)].push(a);
        }
        all.sort_by(f32::total_cmp);
        rings.iter_mut().for_each(|r| r.sort_by(f32::total_cmp));
        FrameAlphas { all, rings }
    }

    /// The share of the frame's texels whose alpha is at least `need`: of all of them, or (with
    /// `reach`, half sides from the centre) of those in the rings that reach overlaps, counted
    /// whole (never fewer than the part of the frame the view shows).
    fn share(&self, need: f32, reach: Option<[f32; 2]>) -> f64 {
        let over = |v: &Vec<f32>| v.len() - v.partition_point(|&a| a < need);
        let total = self.all.len().max(1) as f64;
        match reach {
            None => over(&self.all) as f64 / total,
            Some([near, far]) => {
                let ring = |r: f32| ((r / std::f32::consts::SQRT_2 * RINGS as f32).max(0.0) as usize).min(RINGS);
                let (a, b) = (ring(near), (ring(far) + 1).min(RINGS));
                self.rings[a.min(b)..b].iter().map(over).sum::<usize>() as f64 / total
            }
        }
    }
}
/// One emitter at one view: the texels one particle writes on the mean, its screen box in texels,
/// how far its particles move and grow between two samples, and where one born since can be.
type Bound = (f64, [f32; 4], [f32; 2], [f32; 4]);

/// [`estimate`] by its parts, as [`Measured::work_parts`]: particles evaluated, texels drawn,
/// texels watched.
pub fn estimate_parts(effect: &Effect, params: &Params, opts: &Options) -> [f64; 3] {
    let spans = windows(effect, params);
    let texel = opts.texel.max(1);
    let (gw, gh) = (WIDTH.div_ceil(texel), HEIGHT.div_ceil(texel));
    let texels = f64::from(gw * gh);
    let t = texel as f32;
    let focal = HEIGHT as f32 * 0.5 / dmath::tan((FOV_Y_DEG * 0.5).to_radians());
    let min_px = if opts.widen { MIN_TEXELS * t } else { 0.0 };
    let n_layers = layers(effect).len() as f64;
    let per = (vigil::CELL / texel).max(1);
    let cells = f64::from(gw.div_ceil(per) * gh.div_ceil(per));
    let rate = params.rate.max(0.0);
    let seeds = f64::from(seeds(effect, opts));
    let mut total = [0.0f64; 3];
    let mut alive: Vec<(f64, f64)> = vec![(0.0, 0.0); effect.emitters.len()];
    let mut before: Vec<bool> = vec![false; effect.emitters.len()];
    // The evaluation first (cheap, closed form): an effect whose evaluation alone is over the
    // ceiling is refused without sampling anything.
    let mut analytic_eval = 0.0;
    for _ in views(effect) {
        for &(a, b) in &spans {
            let n = dmath::ceil_f64((b - a) * opts.fps) as u32;
            for i in 0..n {
                analytic_eval += seeds * frame_eval_bound(effect, rate, a + f64::from(i) / opts.fps, &mut alive);
            }
        }
    }
    total[0] = analytic_eval;
    let sample = analytic_eval <= opts.max_work as f64;
    let canvas = Canvas::new(texel, &[], opts.widen);
    // Each emitter's built-in texture's alphas, frame by frame of its flipbook and ring by ring
    // (an asset's: not known, all written).
    let alphas: Vec<Option<Vec<FrameAlphas>>> = effect
        .emitters
        .iter()
        .map(|e| match &e.texture {
            TextureRef::Builtin(n) => builtin_tex(n).map(|t| {
                let frames = e.flipbook.map_or(t.grid, |fb| [fb.cols, fb.rows]);
                (0..(frames[0].max(1) * frames[1].max(1)) as usize).map(|f| FrameAlphas::of(t, f, frames)).collect()
            }),
            TextureRef::Asset(_) => None,
        })
        .collect();
    let mut particles = Vec::new();
    let mut thin = Thin::with_cap(opts.fill_cap);
    let mut samples: Vec<(u32, Vec<Sampled>)> = Vec::new();
    for view in views(effect) {
        let inst0 = Instance { target: view.target, ..Instance::new(effect, *params, eval::seed_of(1, 0.0, 0), 0.0, Placement::at(view.at)) };
        // Per emitter at this view: the texels one of its particles writes on the mean, its
        // screen box in texels (a margin of one for widening and rounding), and how far (texels)
        // its particles can move or grow between two samples.
        let bound: Vec<Bound> = effect
            .emitters
            .iter()
            .map(|e| {
                let q = f64::from(particle_texels(&inst0, e, focal / EYE_DISTANCE, min_px, t)).min(texels);
                let r = match emitter_rect(&inst0, e, focal) {
                    None => [0.0, 0.0, gw as f32, gh as f32],
                    Some([x0, y0, x1, y1]) => [(x0 / t - 1.0).max(0.0), (y0 / t - 1.0).max(0.0), (x1 / t + 1.0).min(gw as f32), (y1 / t + 1.0).min(gh as f32)],
                };
                let g = (e.gravity[0] * e.gravity[0] + e.gravity[1] * e.gravity[1] + e.gravity[2] * e.gravity[2]).sqrt();
                let v = e.speed[1] * params.speed.max(1.0) + g * e.lifetime[1] + e.noise.map_or(0.0, |n| 4.0 * n.strength) + e.beam.map_or(0.0, |b| (1.0 + b.reshape) * b.length);
                let gap = SAMPLE_EVERY as f32 / opts.fps as f32;
                let size = e.size.max() * e.size_random[1] * params.size.max(1.0) * crate::budget::MAX_SIZE_BOOST;
                // Texels a second its particles move (at 1.5 m: nearer than the emitter), and the
                // most they grow between two samples.
                let move_px = [v * focal / 1.5 / t, size * (2.0 * gap / e.lifetime[1].max(1e-3)).min(1.0) * focal / 1.5 / t + 1.0];
                // Where a particle born since the last sample can be: about its spawn shape (a
                // beam's stroke: its whole path).
                let born = match &e.beam {
                    Some(_) => r,
                    None => {
                        let (travel, streak) = e.travel_and_streak(gap);
                        let radius = (e.shape.extent() + travel * params.speed.max(1.0) + streak + size) * inst0.placement.scale;
                        match sphere_rect(view.at, radius, focal) {
                            None => [0.0, 0.0, gw as f32, gh as f32],
                            Some([x0, y0, x1, y1]) => [(x0 / t - 1.0).max(0.0), (y0 / t - 1.0).max(0.0), (x1 / t + 1.0).min(gw as f32), (y1 / t + 1.0).min(gh as f32)],
                        }
                    }
                };
                (q, r, move_px, born)
            })
            .collect();
        for s in 0..self::seeds(effect, opts) {
            let inst = Instance { target: view.target, ..Instance::new(effect, *params, eval::seed_of(1, 0.0, s), 0.0, Placement::at(view.at)) };
            for &(a, b) in &spans {
                let n = dmath::ceil_f64((b - a) * opts.fps) as u32;
                // A window's first frame watches the whole view (its watch is new).
                total[2] += n_layers * texels;
                // The particles themselves, every SAMPLE_EVERY frames and at the last: where each
                // emitter's are drawn (texels) and how many texels they write.
                samples.clear();
                if sample {
                    for i in (0..n).step_by(SAMPLE_EVERY as usize).chain([n.saturating_sub(1)]) {
                        if samples.last().is_some_and(|x| x.0 == i) {
                            continue;
                        }
                        frame_particles(&inst, a + f64::from(i) / opts.fps, &mut thin, &mut particles);
                        samples.push((i, sample_extent(&canvas, &particles, effect.emitters.len(), &alphas)));
                    }
                }
                before.iter_mut().for_each(|x| *x = false);
                let mut next = 0usize;
                for i in 0..n {
                    let at = a + f64::from(i) / opts.fps;
                    for (slot, e) in alive.iter_mut().zip(&effect.emitters) {
                        *slot = alive_bound(e, rate, at);
                    }
                    while next + 1 < samples.len() && samples[next + 1].0 <= i {
                        next += 1;
                    }
                    // The samples either side of this frame.
                    let (lo, hi) = (samples.get(next), samples.get(next + 1));
                    let since = lo.map_or(a, |x| a + f64::from(x.0) / opts.fps);
                    let (mut writes, mut region) = (0.0, None::<[f32; 4]>);
                    for k in 0..effect.emitters.len() {
                        let now = alive[k].1 > 0.0;
                        if now || before[k] {
                            let (q, r, [speed, swell], born_rect) = bound[k];
                            let grow = speed * (at - since) as f32 + swell;
                            let (mut u, mut w, mut seen) = ([f32::MAX, f32::MAX, f32::MIN, f32::MIN], 0.0f64, false);
                            for x in [lo, hi].into_iter().flatten().filter_map(|x| x.1[k]) {
                                u = [u[0].min(x.0[0]), u[1].min(x.0[1]), u[2].max(x.0[2]), u[3].max(x.0[3])];
                                w = w.max(x.1);
                                seen = true;
                            }
                            let union = |a: Option<[f32; 4]>, b: [f32; 4]| Some(a.map_or(b, |x| [x[0].min(b[0]), x[1].min(b[1]), x[2].max(b[2]), x[3].max(b[3])]));
                            let (rk, wk) = if lo.is_none() {
                                // Nothing sampled: as its extent allows.
                                (Some(r), alive[k].1 * q)
                            } else {
                                // What the samples either side saw (moved and grown), and what
                                // it can have given birth to since the sample before.
                                let mut rk = seen.then(|| [(u[0] - grow).max(0.0), (u[1] - grow).max(0.0), (u[2] + grow).min(gw as f32), (u[3] + grow).min(gh as f32)]);
                                let born = births(&effect.emitters[k], rate, since, at);
                                if born > 0.0 {
                                    rk = union(rk, born_rect);
                                }
                                (rk, 1.25 * w + (born + f64::from(u8::from(seen))) * q)
                            };
                            writes += wk;
                            if let Some(rk) = rk {
                                region = union(region, rk);
                            }
                        }
                        before[k] = now;
                    }
                    let region = region.map_or(0.0, |r| f64::from((r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0)));
                    total[1] += writes;
                    total[2] += n_layers * (region.min(texels) + cells);
                }
            }
        }
    }
    total
}

/// Particles (as drawn: a beam's stroke draws all its segments) one emitter can give birth to in
/// `(t0, t1]` seconds after the effect starts, `rate` the instance's rate.
fn births(e: &crate::effect::Emitter, rate: f32, t0: f64, t1: f64) -> f64 {
    let (a, b) = (t0 - f64::from(e.delay), t1 - f64::from(e.delay));
    if b < 0.0 || t1 <= t0 {
        return 0.0;
    }
    let per = f64::from(e.per_birth());
    let mut n = 0.0;
    let r = f64::from(e.rate * rate);
    if r > 0.0 {
        let end = e.duration.map_or(f64::INFINITY, f64::from);
        let (from, to) = (a.max(0.0), b.min(end));
        if to >= from {
            n += (to - from) * r + 2.0;
        }
    }
    for burst in &e.bursts {
        let count = f64::from(dmath::round(burst.count as f32 * rate));
        let t = f64::from(burst.time);
        if count <= 0.0 || b < t {
            continue;
        }
        let fired = if burst.interval > 0.0 {
            let iv = f64::from(burst.interval);
            let last = |x: f64| if x < t { -1.0 } else { let k = dmath::floor_f64((x - t) / iv); if burst.cycles == 0 { k } else { k.min(f64::from(burst.cycles) - 1.0) } };
            last(b) - last(a)
        } else {
            f64::from(u8::from(a < t && t <= b))
        };
        n += fired.max(0.0) * count;
    }
    n * per
}

/// The screen box (pixels, clipped) of a sphere seen from the reference eye (its tangent cone);
/// `None` when it reaches the near plane.
fn sphere_rect(p: [f32; 3], r: f32, focal: f32) -> Option<[f32; 4]> {
    let d = EYE_DISTANCE - p[2];
    if r >= d - NEAR {
        return None;
    }
    let c = [WIDTH as f32 * 0.5 + p[0] * focal / d, HEIGHT as f32 * 0.5 - p[1] * focal / d];
    let off = (p[0] * p[0] + p[1] * p[1]).sqrt();
    let h = focal * r / (d * d - r * r).sqrt() * (1.0 + off / d);
    Some([(c[0] - h).max(0.0), (c[1] - h).max(0.0), (c[0] + h).min(WIDTH as f32), (c[1] + h).min(HEIGHT as f32)])
}

/// Frames between two samples of the particles in [`estimate`] (6: ten a second).
const SAMPLE_EVERY: u32 = 6;

/// The work the evaluator can do at `at`, all emitters (`alive`: each one's visits and particles).
fn frame_eval_bound(effect: &Effect, rate: f32, at: f64, alive: &mut [(f64, f64)]) -> f64 {
    for (slot, e) in alive.iter_mut().zip(&effect.emitters) {
        *slot = alive_bound(e, rate, at);
    }
    // Past the particle cap the evaluator thins by the expected count (a beam's strokes never:
    // they are drawn lighter), visiting every stride-th: at most twice the share it keeps.
    let expected: f64 = effect.emitters.iter().map(|e| f64::from(e.expected(at as f32) * rate)).sum();
    let keep = if expected > MAX_PARTICLES as f64 { (2.0 * MAX_PARTICLES as f64 / expected).min(1.0) } else { 1.0 };
    let visit = eval::W_VISIT as f64;
    effect
        .emitters
        .iter()
        .zip(alive.iter())
        .map(|(e, &(visits, live))| {
            let kept = if e.beam.is_some() { 1.0 } else { keep };
            kept * (visits * visit + live * (f64::from(eval::work_per_particle(e)) - visit).max(0.0))
        })
        .sum()
}

/// Where each emitter's particles of one frame are drawn (their texels' box) and how many texels
/// they can write: the particles as the engine's frame thins what is expected ([`plans`]), before
/// the cut of what was evaluated (which only drops more).
fn sample_extent(canvas: &Canvas, particles: &[Particle], emitters: usize, alphas: &[Option<Vec<FrameAlphas>>]) -> Vec<Sampled> {
    let mut out: Vec<Sampled> = vec![None; emitters];
    for q in particles {
        // A texel is written where the texture's alpha times the particle's is at least 1/512
        // (`Canvas::shade`): the share of its frame's texels that are, of the whole quad.
        if q.color[3] < 1.0 / 512.0 {
            continue;
        }
        let k = usize::from(q.material).min(emitters.saturating_sub(1));
        let Some((r, w, whole, reach)) = canvas.extent(q) else { continue };
        let frame = alphas.get(k).and_then(Option::as_ref).and_then(|cells| cells.get(usize::from(q.frame) % cells.len().max(1)));
        let share = frame.map_or(1.0, |a| a.share(1.0 / 512.0 / q.color[3], reach));
        if share <= 0.0 {
            continue;
        }
        // The share is of the whole quad and of the part of its texture the view shows: a quad
        // larger than the view shows only part of its texture, often its fuller middle (smoke at
        // size 10 and spread 10 emitting for 0.1 s, whose few puffs each cover the view, wrote a
        // quarter more than the texture's mean share of the view allowed: 13.83 M of work against
        // 12.88 M estimated, 2026-11-28). A texel's worth to spare for the texture's sampling
        // between its own texels.
        let w = (whole * share + 1.0).min(w);
        let r = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        out[k] = Some(match out[k] {
            None => (r, w),
            Some((x, sum)) => ([x[0].min(r[0]), x[1].min(r[1]), x[2].max(r[2]), x[3].max(r[3])], sum + w),
        });
    }
    out
}

/// The texels one particle of `e` writes on the mean over its life at the view's centre depth
/// (`k` pixels a metre there): its root-mean-square width and drawn length (its streak at its
/// mean speed, or a beam segment's share of its path and its displacement), widened to
/// [`MIN_TEXELS`], with a texel of rounding each way, and half again for the particles nearer the
/// eye than the emitter. Not a bound on one particle: over the many a frame draws, a bound on
/// their sum (held by the tests).
fn particle_texels(inst: &Instance, e: &crate::effect::Emitter, k: f32, min_px: f32, t: f32) -> f32 {
    const N: usize = 32;
    let r = e.size_random;
    let r2 = (r[0] * r[0] + r[0] * r[1] + r[1] * r[1]) / 3.0;
    let ms = (0..N).map(|i| e.size.eval((i as f32 + 0.5) / N as f32)).map(|x| x * x).sum::<f32>() / N as f32 * r2;
    let scale = inst.params.size.max(0.0) * inst.placement.scale;
    let width = ms.sqrt() * scale;
    let long = match &e.beam {
        Some(b) => {
            let (a, end) = eval::beam_ends(inst, e, b);
            let len = dist(a, end).max(b.length * inst.placement.scale);
            len / b.segments.max(1) as f32 * (1.0 + std::f32::consts::SQRT_2 * b.jag + 2.0 * b.roughness)
        }
        None => {
            let g = (e.gravity[0] * e.gravity[0] + e.gravity[1] * e.gravity[1] + e.gravity[2] * e.gravity[2]).sqrt();
            e.stretch * (0.5 * (e.speed[0] + e.speed[1]) * inst.params.speed.max(0.0) + 0.5 * g * e.lifetime[1]) * inst.placement.scale
        }
    };
    let w = (width * k).max(min_px) / t;
    let h = ((width + long) * k).max(min_px) / t;
    1.5 * (w + 1.0) * (h + 1.0)
}

/// The screen box (pixels, clipped to the view) one emitter's particles can be drawn in, for an
/// instance (`eval::bounds` for one emitter): the sphere of its reach about the emitter, as the
/// eye sees it (its tangent cone), and a beam's line to its target with its sway, branches and
/// width; `None` when either reaches the near plane (the whole view).
fn emitter_rect(inst: &Instance, e: &crate::effect::Emitter, focal: f32) -> Option<[f32; 4]> {
    let p = inst.placement.position;
    let params = &inst.params;
    let r = e.reach() * inst.placement.scale * params.speed.max(1.0) * params.size.max(1.0);
    let d = EYE_DISTANCE - p[2];
    if r >= d - NEAR {
        return None;
    }
    let c = [WIDTH as f32 * 0.5 + p[0] * focal / d, HEIGHT as f32 * 0.5 - p[1] * focal / d];
    // The tangent cone's half angle is asin(r / d); a point off the axis sees it a little wider,
    // so the half extent is taken at the cone's edge and widened by the centre's own offset.
    let off = (p[0] * p[0] + p[1] * p[1]).sqrt();
    let h = focal * r / (d * d - r * r).sqrt() * (1.0 + off / d);
    let mut rect = [c[0] - h, c[1] - h, c[0] + h, c[1] + h];
    if let (Some(b), Some(_)) = (&e.beam, inst.target) {
        let (a, end) = eval::beam_ends(inst, e, b);
        let len = dist(a, end);
        let width = e.size.max() * e.size_random[1] * params.size.max(1.0) * inst.placement.scale * crate::budget::MAX_SIZE_BOOST;
        let grow = b.sway_per_m() * len * (1.0 + b.branch_length) + b.branch_length * len + width + len / b.segments as f32;
        let lo: [f32; 3] = std::array::from_fn(|k| a[k].min(end[k]) - grow);
        let hi: [f32; 3] = std::array::from_fn(|k| a[k].max(end[k]) + grow);
        let line = screen_box(lo, hi, focal)?.0;
        rect = [rect[0].min(line[0]), rect[1].min(line[1]), rect[2].max(line[2]), rect[3].max(line[3])];
    }
    Some([rect[0].max(0.0), rect[1].max(0.0), rect[2].min(WIDTH as f32), rect[3].min(HEIGHT as f32)])
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    dot(d, d).sqrt()
}

/// The screen box (pixels, clipped to the view) of a world box and the nearest depth it reaches;
/// `None` when it reaches behind the near plane (it may cover the whole view).
fn screen_box(lo: [f32; 3], hi: [f32; 3], focal: f32) -> Option<([f32; 4], f32)> {
    let nearest = EYE_DISTANCE - hi[2];
    if nearest < NEAR {
        return None;
    }
    let (mut a, mut b) = ([f32::MAX; 2], [f32::MIN; 2]);
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                let d = EYE_DISTANCE - z;
                let s = [WIDTH as f32 * 0.5 + x * focal / d, HEIGHT as f32 * 0.5 - y * focal / d];
                a = [a[0].min(s[0]), a[1].min(s[1])];
                b = [b[0].max(s[0]), b[1].max(s[1])];
            }
        }
    }
    Some(([a[0].max(0.0), a[1].max(0.0), b[0].min(WIDTH as f32), b[1].min(HEIGHT as f32)], nearest))
}

/// What the evaluator visits of one emitter `t` seconds after the effect starts, and how many
/// particles those can draw (a beam's stroke draws all its segments), `rate` the instance's rate.
fn alive_bound(e: &crate::effect::Emitter, rate: f32, t: f64) -> (f64, f64) {
    let local = t - f64::from(e.delay);
    if local < 0.0 {
        return (0.0, 0.0);
    }
    let lmax = f64::from(e.lifetime[1]);
    let per = f64::from(e.per_birth());
    let (mut visits, mut live) = (0.0, 0.0);
    let r = f64::from(e.rate * rate);
    if r > 0.0 {
        let end = e.duration.map_or(f64::INFINITY, f64::from);
        let (from, to) = ((local - lmax).max(0.0), local.min(end));
        if to >= from {
            let n = (to - from) * r + 2.0;
            visits += n;
            live += n * per;
        }
    }
    for b in &e.bursts {
        let count = f64::from(dmath::round(b.count as f32 * rate));
        let t0 = f64::from(b.time);
        if count <= 0.0 || local < t0 {
            continue;
        }
        let cycles = if b.interval > 0.0 {
            let iv = f64::from(b.interval);
            let hi = dmath::floor_f64((local - t0) / iv).max(0.0);
            let hi = if b.cycles == 0 { hi } else { hi.min(f64::from(b.cycles) - 1.0) };
            let lo = dmath::ceil_f64((local - lmax - t0) / iv).max(0.0);
            (hi - lo + 1.0).max(0.0)
        } else {
            f64::from(u8::from(local - t0 < lmax))
        };
        visits += cycles * count;
        live += cycles * count * per;
    }
    (visits, live)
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
    run(effect, params, opts, scene, &spans, out)
}

/// [`measure_in`] without the estimate before it (tests: the ceiling while the check runs).
#[cfg(test)]
pub(crate) fn measure_in_unestimated(effect: &Effect, params: &Params, opts: &Options, scene: &Scene) -> Measured {
    let out = Measured { view: "", background: "", exposure: scene.exposure, ..Measured::default() };
    run(effect, params, opts, scene, &windows(effect, params), out)
}

/// The check's frames, drawn and scored, after the estimate: stopped once its work passes the
/// ceiling (so the ceiling bounds the time a check takes whatever the estimate said).
fn run(effect: &Effect, params: &Params, opts: &Options, scene: &Scene, spans: &[(f64, f64)], mut out: Measured) -> Measured {
    let assets = asset_texs(effect, scene);
    if let Some(p) = unknown_flipbook(effect, &assets) {
        out.unverified = Some(format!("the frames of its asset texture '{p}' could not be read, and a flipbook's frames can flash: the check draws an asset flipbook only from its pixels"));
        return out;
    }
    let looks = looks(effect, &assets);
    let layers = layers(effect);
    let mut particles = Vec::new();
    let mut thin = Thin::with_cap(opts.fill_cap);
    let mut cells = Cells::default();
    for view in views(effect) {
        for s in 0..self::seeds(effect, opts) {
            let seed = eval::seed_of(1, 0.0, s);
            let inst = Instance { target: view.target, ..Instance::new(effect, *params, seed, 0.0, Placement::at(view.at)) };
            for &(a, b) in spans {
                // One canvas draws every background and curve; each has its own history and watch,
                // fed exactly as if it were drawn alone.
                let mut canvas = Canvas::new(opts.texel, &layers, opts.widen);
                canvas.exposure = scene.exposure;
                let mut watched: Vec<(History, Watch)> = layers.iter().map(|_| (History::default(), Watch::new("check"))).collect();
                let n = dmath::ceil_f64((b - a) * opts.fps) as u32;
                for i in 0..n {
                    let t = a + f64::from(i) / opts.fps;
                    let evaluated = frame_particles(&inst, t, &mut thin, &mut particles);
                    out.work += evaluated;
                    out.work_parts[0] += evaluated;
                    canvas.clear();
                    draw_frame(&mut canvas, &particles, &looks, effect, &mut thin);
                    out.work += canvas.writes;
                    out.work_parts[1] += canvas.writes;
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
                        let watched = u64::from((region[2] - region[0]) * (region[3] - region[1])) + u64::from(cells.width * cells.height);
                        out.work += watched;
                        out.work_parts[2] += watched;
                        watch.feed(&cells, t);
                        let r = watch.report;
                        let worse = r.any_area > out.any_area || (r.over && !out.over);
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
                        (out.area, out.red_area, out.any_area) = (out.area.max(r.area), out.red_area.max(r.red_area), out.any_area.max(r.any_area));
                        if r.over {
                            out.over = true;
                        }
                    }
                    if out.over && opts.stop_at_failure {
                        return out;
                    }
                    if out.work > opts.max_work {
                        out.unverified = Some(format!("its work passed the check's ceiling of {} (pictura::MAX_WORK) at {:.2} s, over the estimate of {} said before it: the estimate is wrong for this effect, and it is not measured", opts.max_work, t, out.estimate));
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
    let mut thin = Thin::default();
    for view in views(effect) {
        let inst = Instance { target: view.target, ..Instance::new(effect, *params, seed, 0.0, Placement::at(view.at)) };
        let mut canvas = Canvas::new(TEXEL, &[(0.0, Curve::Aces), (1.0, Curve::Aces)], true);
        let texels = (canvas.gw * canvas.gh) as f32;
        let mut last: Vec<(f32, f32)> = vec![(0.0, 0.0); (canvas.gw * canvas.gh) as usize];
        for i in 0..n {
            let t = i as f64 / FPS;
            out.work += frame_particles(&inst, t, &mut thin, &mut particles);
            canvas.clear();
            draw_frame(&mut canvas, &particles, &looks, effect, &mut thin);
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

/// How the check thins a frame: **the engine's way, by the same functions**
/// ([`crate::budget::allocate_steady`] for what is expected, held steady; [`rarus::fill_cut`] for
/// what was evaluated), at the check's view ([`rarus::Sight::check`]) with the check's caps
/// ([`MAX_PARTICLES`], [`Thin::fill_cap`] screens, no work budget). Scratch, reused.
#[derive(Debug)]
pub struct Thin {
    /// Screens of particle pixels a frame past which it thins ([`MAX_FILL`] by default; the
    /// check's [`Options::fill_cap`]).
    pub fill_cap: f32,
    cands: Vec<Candidate>,
    shares: Vec<Share>,
    /// The plans of the last [`plans`].
    pub plans: Vec<EmitterPlan>,
    expected: Vec<f32>,
    scratch: Scratch,
    cut: Vec<(f32, f32)>,
    /// The instance's pixels a metre at its distance, and whether it has beams (how the fill cap
    /// counts a quad: [`rarus::quad_px`]).
    pub ppm: f32,
    pub long: bool,
}

impl Default for Thin {
    fn default() -> Self {
        Thin::with_cap(MAX_FILL)
    }
}

impl Thin {
    /// Scratch that thins past `fill_cap` screens.
    pub fn with_cap(fill_cap: f32) -> Self {
        Thin { fill_cap, cands: Vec::new(), shares: Vec::new(), plans: Vec::new(), expected: Vec::new(), scratch: Scratch::default(), cut: Vec::new(), ppm: 0.0, long: false }
    }
}

/// The plans the engine's frame gives `inst` at `t` seconds (the effect's own clock: it starts at
/// `inst.start`) seen from the check's eye, into `thin.plans`: one candidate an emitter at the
/// instance's distance (the middle of its bounds), shared out by [`crate::budget::allocate_steady`]
/// as the engine shares its frame (with this instance alone in view).
pub fn plans(inst: &Instance, t: f64, thin: &mut Thin) {
    let effect = inst.effect;
    let sight = rarus::Sight::check();
    let (lo, hi) = eval::bounds(inst, t);
    let centre = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let distance = dist(centre, sight.eye);
    let px = sight.px_per_m(distance);
    let n = effect.emitters.len();
    thin.expected.clear();
    thin.expected.resize(n, 0.0);
    eval::expected(inst, t, &mut thin.expected);
    thin.cands.clear();
    for (k, m) in effect.emitters.iter().enumerate() {
        thin.cands.push(Candidate {
            priority: m.priority,
            distance,
            key: 1 << 3 | k as u64,
            expected: thin.expected[k],
            px_per_particle: budget::px_per_particle(inst, m, px, sight.screen()),
            work: eval::work_per_particle(m),
            lod_keep: budget::lod_keep(distance, &m.lod),
        });
    }
    let mut at = |s: f64, out: &mut [f32]| eval::expected(inst, s, out);
    budget::allocate_steady(&thin.cands, MAX_PARTICLES as f32, f32::MAX, thin.fill_cap * sight.screen(), t, &mut at, &mut thin.scratch, &mut thin.shares);
    thin.plans.clear();
    thin.plans.extend(thin.shares.iter().enumerate().map(|(k, s)| EmitterPlan { keep: s.keep, size_boost: s.size_boost, material: k as u16, fade_top: s.fade_top, fade_band: s.fade_band }));
    thin.ppm = px;
    thin.long = effect.emitters.iter().any(|e| e.beam.is_some());
}

/// The particles of `inst` at `t` into `particles`, thinned as the engine's frame thins them
/// ([`plans`]); the work done.
fn frame_particles(inst: &Instance, t: f64, thin: &mut Thin, particles: &mut Vec<Particle>) -> u64 {
    plans(inst, t, thin);
    particles.clear();
    let mut st = EvalStats::default();
    eval::evaluate(inst, t, &thin.plans, MAX_PARTICLES * 2, u64::MAX, particles, &mut st);
    st.work
}

/// One frame: every particle, in order, past [`Thin::fill_cap`] screens of what was evaluated cut by
/// rank as the engine cuts its frame ([`rarus::fill_cut`]).
fn draw_frame(canvas: &mut Canvas, particles: &[Particle], looks: &[Look], effect: &Effect, thin: &mut Thin) {
    let sight = rarus::Sight::check();
    thin.cut.clear();
    let (ppm, long) = (thin.ppm, thin.long);
    thin.cut.extend(particles.iter().map(|q| (q.rank, rarus::quad_px(q, ppm, long, &sight))));
    let cut = rarus::fill_cut(&mut thin.cut, thin.fill_cap * sight.screen());
    for q in particles {
        if q.rank >= cut {
            continue;
        }
        let k = usize::from(q.material).min(looks.len() - 1);
        let frames = effect.emitters[k].flipbook.map_or(looks[k].grid, |fb| [fb.cols, fb.rows]);
        canvas.draw(q, &looks[k], frames);
    }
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
    let mut thin = Thin::default();
    frame_particles(&inst, t, &mut thin, &mut particles);
    let mut canvas = Canvas::new(texel, &[(background, if tone_mapped { Curve::Aces } else { Curve::Clamp })], false);
    draw_frame(&mut canvas, &particles, &looks, effect, &mut thin);
    canvas.layers.swap_remove(0).px
}

#[cfg(test)]
mod tests;
