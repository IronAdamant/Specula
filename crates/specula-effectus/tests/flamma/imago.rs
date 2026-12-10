//! The drawn flame's image (docs/design/EFFECTUS.md 2.5 (2)): the flame emitters' particles drawn
//! as the engine blends them, over black, orthographic from the side (looking along −Z, right +X,
//! up +Y), on square pixels anchored at the origin; and the textures it reads, with the hull
//! support of the per-particle stand-in (2.5 (6)).
//!
//! A seeded fault is chosen at run time by the variable `FLAMMA_FAULT` (unset: the control), so
//! that one build serves every seed (see `Fault`).

use specula_core::dmath;
use specula_scintilla::curve::srgb_to_linear;
use specula_scintilla::eval::Particle;
use specula_scintilla::textures;
use std::sync::OnceLock;

/// A seeded fault (run time, `FLAMMA_FAULT`); `None` is the code as the text says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// The blend's cover term dropped: L ← a·g·Y + L (pure addition).
    CoverDropped,
    /// The cover written a · additive in place of a · (1 − additive) (2.5 (8) test 2's seed).
    CoverAdditive,
    /// The particles drawn near to far.
    NearToFar,
    /// A pixel sampled at its corner (i p, j p) in place of its centre.
    Corner,
    /// Bilinear at the base level within the flipbook cell, in place of the nearest texel.
    Bilinear,
    /// The texels' grey taken as byte / 255, without `srgb_to_linear`.
    NoSrgb,
    /// q_y's sign turned: the texel row read bottom to top.
    QySign,
    /// The hull taken from the threshold's prefix one texel short.
    HullShort,
    /// Seeds split among k threads in chunks of ⌊n / k⌋ (2.5 (8) test 5's seed).
    ChunkFloor,
    /// `head` dropped from the test's list of names that are not flame (test 4's seed).
    HeadDropped,
}

pub fn fault() -> Fault {
    static F: OnceLock<Fault> = OnceLock::new();
    *F.get_or_init(|| match std::env::var("FLAMMA_FAULT").as_deref() {
        Err(_) | Ok("") | Ok("none") => Fault::None,
        Ok("cover_dropped") => Fault::CoverDropped,
        Ok("cover_additive") => Fault::CoverAdditive,
        Ok("near_to_far") => Fault::NearToFar,
        Ok("corner") => Fault::Corner,
        Ok("bilinear") => Fault::Bilinear,
        Ok("no_srgb") => Fault::NoSrgb,
        Ok("qy_sign") => Fault::QySign,
        Ok("hull_short") => Fault::HullShort,
        Ok("chunk_floor") => Fault::ChunkFloor,
        Ok("head_dropped") => Fault::HeadDropped,
        Ok(other) => panic!("FLAMMA_FAULT={other}: no such seeded fault"),
    })
}

/// Y of linear RGB (`heat.luminance`, R8-C5/C5-3).
pub fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// One mip level of an atlas (the engine's chain): alpha linear, grey linear.
pub struct Level {
    pub w: usize,
    pub h: usize,
    pub alpha: Vec<f32>,
    pub grey: Vec<f32>,
}

/// One frame's texels sorted by T = α_t · g (greatest first), and the convex hull of the texel
/// centres of every prefix, kept where it changes (2.5 (6)).
pub struct Hulls {
    /// T of the texels with T > 0, descending.
    pub sorted: Vec<f32>,
    /// (prefix length from which this hull holds, its corners (q_x, q_y), counter-clockwise).
    pub steps: Vec<(usize, Vec<[f32; 2]>)>,
}

fn cross(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// The convex hull (monotone chain, counter-clockwise, collinear points dropped).
pub fn hull(mut pts: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let mut lo: Vec<[f32; 2]> = Vec::new();
    for &p in &pts {
        while lo.len() >= 2 && cross(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0.0 {
            lo.pop();
        }
        lo.push(p);
    }
    let mut up: Vec<[f32; 2]> = Vec::new();
    for &p in pts.iter().rev() {
        while up.len() >= 2 && cross(up[up.len() - 2], up[up.len() - 1], p) <= 0.0 {
            up.pop();
        }
        up.push(p);
    }
    lo.pop();
    up.pop();
    lo.extend(up);
    lo
}

fn inside(h: &[[f32; 2]], p: [f32; 2]) -> bool {
    h.len() >= 3 && (0..h.len()).all(|i| cross(h[i], h[(i + 1) % h.len()], p) >= 0.0)
}

impl Hulls {
    fn of(t: &[(f32, [f32; 2])]) -> Hulls {
        let mut cur: Vec<[f32; 2]> = Vec::new();
        let mut steps = Vec::new();
        for (k, &(_, p)) in t.iter().enumerate() {
            if inside(&cur, p) {
                continue;
            }
            let mut pts = cur.clone();
            pts.push(p);
            let next = hull(pts);
            if next != cur {
                cur = next;
                steps.push((k + 1, cur.clone()));
            }
        }
        Hulls { sorted: t.iter().map(|x| x.0).collect(), steps }
    }

    /// The support at the threshold `t`: the largest q_x sin r + q_y cos r over the corners of
    /// the hull of the texel centres with T ≥ t (`s`, `c` the sine and cosine of r); `None` when
    /// no texel reaches `t`.
    pub fn support(&self, t: f32, s: f32, c: f32) -> Option<f32> {
        let mut n = self.sorted.partition_point(|&x| x >= t);
        if fault() == Fault::HullShort {
            n = n.saturating_sub(1);
        }
        if n == 0 {
            return None;
        }
        let k = self.steps.partition_point(|(len, _)| *len <= n);
        let h = &self.steps[k.checked_sub(1)?].1;
        h.iter().map(|q| q[0] * s + q[1] * c).fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))))
    }
}

/// A built-in particle texture as the image reads it.
pub struct Tex {
    pub name: &'static str,
    pub cols: usize,
    pub rows: usize,
    pub cw: usize,
    pub ch: usize,
    /// The engine's chain: level 0 is the atlas, the rest box mips as `specula_gpu::generate_mips`
    /// makes them (sRGB averaged in linear light, 8-bit), read back as alpha and linear grey.
    pub levels: Vec<Level>,
    /// Per frame (reading order), the hull support's data.
    pub hulls: Vec<Hulls>,
}

impl Tex {
    pub fn load(name: &'static str) -> Tex {
        let img = textures::builtin(name).unwrap_or_else(|| panic!("no built-in texture {name}"));
        assert!(img.srgb, "{name}: the particle textures are sRGB (their alpha linear)");
        let (cols, rows) = (img.grid[0] as usize, img.grid[1] as usize);
        let (w, h) = (img.width as usize, img.height as usize);
        let grey_of = |b: u8| if fault() == Fault::NoSrgb { b as f32 / 255.0 } else { srgb_to_linear(b as f32 / 255.0) };
        let chain = specula_gpu::generate_mips(img.width, img.height, specula_gpu::TextureFormat::Rgba8Srgb, &img.pixels).expect("mips");
        let mut levels = Vec::new();
        let (mut lw, mut lh) = (w, h);
        for bytes in &chain {
            let n = lw * lh;
            let mut alpha = vec![0.0; n];
            let mut grey = vec![0.0; n];
            for k in 0..n {
                let px = &bytes[4 * k..4 * k + 4];
                assert!(px[0] == px[1] && px[1] == px[2], "{name}: the texture is grey");
                alpha[k] = px[3] as f32 / 255.0;
                grey[k] = grey_of(px[0]);
            }
            levels.push(Level { w: lw, h: lh, alpha, grey });
            (lw, lh) = ((lw / 2).max(1), (lh / 2).max(1));
        }
        let (cw, ch) = (w / cols, h / rows);
        let base = &levels[0];
        let mut hulls = Vec::with_capacity(cols * rows);
        for f in 0..cols * rows {
            let (x0, y0) = ((f % cols) * cw, (f / cols) * ch);
            let mut t: Vec<(f32, [f32; 2])> = Vec::new();
            for r in 0..ch {
                for c in 0..cw {
                    let k = (y0 + r) * w + x0 + c;
                    let v = base.alpha[k] * base.grey[k];
                    if v > 0.0 {
                        t.push((v, [(c as f32 + 0.5) / cw as f32 - 0.5, 0.5 - (r as f32 + 0.5) / ch as f32]));
                    }
                }
            }
            // Greatest T first; equal T in reading order (a stable sort keeps it).
            t.sort_by(|a, b| b.0.total_cmp(&a.0));
            hulls.push(Hulls::of(&t));
        }
        Tex { name, cols, rows, cw, ch, levels, hulls }
    }

    pub fn frames(&self) -> usize {
        self.cols * self.rows
    }

    /// The nearest texel at the base level within frame `f`'s cell: (α_t, g).
    fn nearest(&self, f: usize, qx: f32, qy: f32) -> (f32, f32) {
        let (x0, y0) = ((f % self.cols) * self.cw, (f / self.cols) * self.ch);
        let col = (((qx + 0.5) * self.cw as f32) as usize).min(self.cw - 1);
        let v = if fault() == Fault::QySign { 0.5 + qy } else { 0.5 - qy };
        let row = ((v * self.ch as f32) as usize).min(self.ch - 1);
        let l = &self.levels[0];
        let k = (y0 + row) * l.w + x0 + col;
        (l.alpha[k], l.grey[k])
    }

    /// Bilinear at the base level, clamped to frame `f`'s cell (the seeded fault's sampler).
    fn bilinear_in_cell(&self, f: usize, qx: f32, qy: f32) -> (f32, f32) {
        let (x0, y0) = ((f % self.cols) * self.cw, (f / self.cols) * self.ch);
        let (x, y) = ((qx + 0.5) * self.cw as f32 - 0.5, (0.5 - qy) * self.ch as f32 - 0.5);
        let (xf, yf) = (dmath::floor(x), dmath::floor(y));
        let (fx, fy) = (x - xf, y - yf);
        let cl = |n: f32, m: usize| (n.max(0.0) as usize).min(m - 1);
        let (xa, xb) = (cl(xf, self.cw) + x0, cl(xf + 1.0, self.cw) + x0);
        let (ya, yb) = (cl(yf, self.ch) + y0, cl(yf + 1.0, self.ch) + y0);
        bilerp(&self.levels[0], xa, xb, ya, yb, fx, fy)
    }

    /// The engine's sampler (`vfx.rs`'s `sampler()`: linear, trilinear mipmaps, clamp to the
    /// atlas's edge): at `lod` ≤ 0 bilinear at the base level, else linear between the two levels
    /// about `lod`, each bilinear; across the atlas (a cell's neighbours are read as the GPU does).
    fn engine(&self, f: usize, qx: f32, qy: f32, lod: f32) -> (f32, f32) {
        let ax = (f % self.cols) as f32 * self.cw as f32 + (qx + 0.5) * self.cw as f32;
        let ay = (f / self.cols) as f32 * self.ch as f32 + (0.5 - qy) * self.ch as f32;
        let at = |k: usize| {
            let l = &self.levels[k];
            let s = (1u32 << k) as f32;
            let (x, y) = (ax / s - 0.5, ay / s - 0.5);
            let (xf, yf) = (dmath::floor(x), dmath::floor(y));
            let cl = |n: f32, m: usize| (n.max(0.0) as usize).min(m - 1);
            bilerp(l, cl(xf, l.w), cl(xf + 1.0, l.w), cl(yf, l.h), cl(yf + 1.0, l.h), x - xf, y - yf)
        };
        if lod <= 0.0 {
            return at(0);
        }
        let top = (self.levels.len() - 1) as f32;
        let lc = lod.min(top);
        let k0 = dmath::floor(lc) as usize;
        let fr = lc - k0 as f32;
        let k1 = (k0 + 1).min(self.levels.len() - 1);
        let (a0, g0) = at(k0);
        let (a1, g1) = at(k1);
        (a0 + (a1 - a0) * fr, g0 + (g1 - g0) * fr)
    }
}

fn bilerp(l: &Level, xa: usize, xb: usize, ya: usize, yb: usize, fx: f32, fy: f32) -> (f32, f32) {
    let at = |v: &[f32]| {
        let t0 = v[ya * l.w + xa] * (1.0 - fx) + v[ya * l.w + xb] * fx;
        let t1 = v[yb * l.w + xa] * (1.0 - fx) + v[yb * l.w + xb] * fx;
        t0 * (1.0 - fy) + t1 * fy
    };
    (at(&l.alpha), at(&l.grey))
}

/// The four textures the flame emitters use, loaded once.
pub struct Textures {
    pub all: Vec<Tex>,
}

impl Textures {
    pub fn load() -> Textures {
        Textures { all: ["soft", "flames", "billow", "blaze"].into_iter().map(Tex::load).collect() }
    }

    pub fn get(&self, name: &str) -> Option<&Tex> {
        self.all.iter().find(|t| t.name == name)
    }
}

/// How a texel is read: the convention (nearest at the base level) or the engine's filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampler {
    Nearest,
    Engine,
}

/// One instant's image: scene-linear luminance on the pixels from row `j0` up.
pub struct Canvas {
    pub px: f32,
    pub i0: i64,
    pub j0: i64,
    pub nx: usize,
    pub ny: usize,
    pub light: Vec<f32>,
}

impl Canvas {
    pub fn new() -> Canvas {
        Canvas { px: 0.0, i0: 0, j0: 0, nx: 0, ny: 0, light: Vec::new() }
    }

    /// Each row's brightest pixel, from row `j0` up.
    pub fn row_max(&self) -> impl Iterator<Item = (i64, f32)> + '_ {
        (0..self.ny).map(move |r| (self.j0 + r as i64, self.light[r * self.nx..(r + 1) * self.nx].iter().fold(0.0f32, |m, &v| m.max(v))))
    }
}

/// A particle to draw and the texture it shows.
#[derive(Clone, Copy)]
pub struct Drawn<'a> {
    pub p: &'a Particle,
    pub tex: &'a Tex,
}

/// The draw order: far to near, as `vfx.rs` sorts a frame (the particle's distance along the
/// view's forward (0, 0, −1) falls as its z rises: z ascending), equal z by index, the lower first.
pub fn order(parts: &mut [Drawn]) {
    // A stable sort keeps the evaluator's order among equal z.
    parts.sort_by(|a, b| a.p.position[2].total_cmp(&b.p.position[2]));
    if fault() == Fault::NearToFar {
        parts.reverse();
    }
}

/// Draws `parts` (already in draw order) on pixels of side `px` anchored at the origin, rows
/// `j_lo..=j_hi` only (row j at height (j + ½) px). Every pixel a quad reaches is in the canvas:
/// it has no frame edge.
pub fn draw(parts: &[Drawn], px: f32, j_lo: i64, j_hi: i64, sampler: Sampler, cv: &mut Canvas) {
    let (mut ia, mut ib, mut ja, mut jb) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
    for d in parts {
        let half = d.p.size * std::f32::consts::FRAC_1_SQRT_2;
        let [x, y, _] = d.p.position;
        ia = ia.min(dmath::floor((x - half) / px) as i64);
        ib = ib.max(dmath::ceil((x + half) / px) as i64);
        ja = ja.min(dmath::floor((y - half) / px) as i64);
        jb = jb.max(dmath::ceil((y + half) / px) as i64);
    }
    let (ja, jb) = (ja.max(j_lo), jb.min(j_hi));
    cv.px = px;
    if parts.is_empty() || jb < ja || ib < ia {
        cv.nx = 0;
        cv.ny = 0;
        cv.light.clear();
        return;
    }
    cv.i0 = ia;
    cv.j0 = ja;
    cv.nx = (ib - ia + 1) as usize;
    cv.ny = (jb - ja + 1) as usize;
    cv.light.clear();
    cv.light.resize(cv.nx * cv.ny, 0.0);
    let f = fault();
    let at_centre = if f == Fault::Corner { 0.0 } else { 0.5 };
    for d in parts {
        let p = d.p;
        let tex = d.tex;
        let ap = p.color[3].clamp(0.0, 1.0);
        let y_p = luminance([p.color[0], p.color[1], p.color[2]]);
        let frame = p.frame as usize % tex.frames();
        let (s, c) = dmath::sin_cos(p.rotation);
        let half = p.size * std::f32::consts::FRAC_1_SQRT_2;
        let [x, y, _] = p.position;
        let i_a = (dmath::floor((x - half) / px) as i64).max(ia);
        let i_b = (dmath::ceil((x + half) / px) as i64).min(ib);
        let j_a = (dmath::floor((y - half) / px) as i64).max(ja);
        let j_b = (dmath::ceil((y + half) / px) as i64).min(jb);
        let lod = if sampler == Sampler::Engine { dmath::log2(px * tex.cw as f32 / p.size) } else { 0.0 };
        let keep = 1.0 - p.additive;
        for j in j_a..=j_b {
            let dy = (j as f32 + at_centre) * px - y;
            let row = (j - ja) as usize * cv.nx;
            for i in i_a..=i_b {
                let dx = (i as f32 + at_centre) * px - x;
                let qx = (dx * c + dy * s) / p.size;
                let qy = (-dx * s + dy * c) / p.size;
                if qx.abs() >= 0.5 || qy.abs() >= 0.5 {
                    continue;
                }
                let (a_t, g) = match (sampler, f) {
                    (Sampler::Engine, _) => tex.engine(frame, qx, qy, lod),
                    (Sampler::Nearest, Fault::Bilinear) => tex.bilinear_in_cell(frame, qx, qy),
                    (Sampler::Nearest, _) => tex.nearest(frame, qx, qy),
                };
                let a = (a_t * ap).clamp(0.0, 1.0);
                if a < 1.0 / 512.0 {
                    continue;
                }
                let l = &mut cv.light[row + (i - ia) as usize];
                let cover = match f {
                    Fault::CoverDropped => 0.0,
                    Fault::CoverAdditive => a * p.additive,
                    _ => a * keep,
                };
                *l = a * g * y_p + (1.0 - cover) * *l;
            }
        }
    }
}

/// The stand-in's top of one particle (2.5 (6)): y_p + size · S(frame, r; τ / P), `None` when
/// none of its texels is luminous by its own light alone.
pub fn stand_in_top(p: &Particle, tex: &Tex, tau: f32) -> Option<f32> {
    let pl = p.color[3].clamp(0.0, 1.0) * luminance([p.color[0], p.color[1], p.color[2]]);
    if pl <= 0.0 {
        return None;
    }
    let (s, c) = dmath::sin_cos(p.rotation);
    let sup = tex.hulls[p.frame as usize % tex.frames()].support(tau / pl, s, c)?;
    Some(p.position[1] + p.size * sup)
}
