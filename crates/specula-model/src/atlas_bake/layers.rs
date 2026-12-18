//! The anatomical layers of `atlas_bake`: what one texel of skin, eye or coat looks like.
//!
//! Every rule reads the texel's 3D point relative to named landmarks (mirrored to `|x|`, so a
//! `_l` landmark serves both sides) with Gaussian falloffs `exp(-d²/r²)`, so the look follows
//! the body through every morph and scale. A missing landmark removes only its own rule.
//! Radii default to fractions of the head scale `H` (glabella → menton, else 0.12 m).
//! Micro relief (pores, lines, fibres, scales) is faded out where its feature would be smaller
//! than about two texels (`fp`, metres per texel), so nothing aliases into noise.

use super::{AtlasConfig, CoatKind, Shaded, SkinLook, Texel};
use crate::dmath;
use crate::math3::{self, V3};
use crate::noise::{fbm3, hash3, value3};
use crate::shape::Rgba;

const TAU: f32 = std::f32::consts::TAU;

fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gauss(q: V3, p: V3, r: f32) -> f32 {
    let d = math3::sub(q, p);
    let k = math3::dot(d, d) / (r * r);
    if k > 9.0 { 0.0 } else { dmath::exp(-k) }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

fn ab(p: V3) -> V3 {
    [p[0].abs(), p[1], p[2]]
}

/// Cellular noise: distances to the nearest and second-nearest jittered cell point (cell units)
/// and the nearest cell's hash.
pub(super) fn worley3(seed: u64, p: V3) -> (f32, f32, u32) {
    let b = p.map(dmath::floor);
    let (mut f1, mut f2, mut id) = (f32::MAX, f32::MAX, 0u32);
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = [b[0] as i32 + dx, b[1] as i32 + dy, b[2] as i32 + dz];
                let h = hash3(seed, c[0], c[1], c[2]);
                let j = [(h & 1023) as f32, ((h >> 10) & 1023) as f32, ((h >> 20) & 1023) as f32].map(|v| v * (1.0 / 1024.0));
                let d = math3::length([c[0] as f32 + j[0] - p[0], c[1] as f32 + j[1] - p[1], c[2] as f32 + j[2] - p[2]]);
                if d < f1 {
                    (f2, f1, id) = (f1, d, hash3(seed ^ 0xa5a5, c[0], c[1], c[2]));
                } else if d < f2 {
                    f2 = d;
                }
            }
        }
    }
    (f1, f2, id)
}

struct Mouth {
    st: V3,
    w: f32,
    hu: f32,
    hl: f32,
}

/// Landmark-driven human skin rules, prepared once per bake.
pub(super) struct Skin {
    flush: Vec<(V3, f32, f32)>,
    cavity: Vec<(V3, f32, f32, bool)>,
    tzone: Vec<(V3, f32)>,
    face: Vec<(V3, f32)>,
    freckle_zone: Vec<(V3, f32)>,
    cool: Vec<(V3, f32)>,
    under_eye: Vec<(V3, f32)>,
    caruncle: Vec<(V3, f32)>,
    nasolabial: Option<(V3, V3, f32)>,
    mouth: Option<Mouth>,
    lip: Rgba,
    melanin: f32,
    anime: bool,
    freckles: f32,
    blush: f32,
    pore_scale: f32,
    seed: u64,
}

impl Skin {
    pub(super) fn new(look: &SkinLook, cfg: &AtlasConfig) -> Skin {
        let find = |name: &str| -> Option<(V3, f32)> {
            let alt = if name.contains("_l.") {
                name.replace("_l.", "_r.")
            } else if let Some(stem) = name.strip_suffix("_l") {
                format!("{stem}_r")
            } else {
                name.to_owned()
            };
            let hit = look.landmarks.iter().find(|m| m.name == name).or_else(|| look.landmarks.iter().find(|m| m.name == alt));
            hit.map(|m| (ab(m.pos), m.radius_m))
        };
        let pt = |name: &str| find(name).map(|f| f.0);
        let dist = |a: Option<V3>, b: Option<V3>| a.zip(b).map(|(a, b)| math3::length(math3::sub(a, b)));
        let h = dist(pt("head.face.glabella"), pt("head.face.menton")).or(dist(pt("head.face.sellion"), pt("head.chin.pogonion"))).unwrap_or(0.12).clamp(0.03, 0.5);
        // A landmark with its own radius keeps it; otherwise `frac · H`.
        let at = |name: &str, frac: f32| find(name).map(|(p, r)| (p, if r > 0.0 { r } else { frac * h }));
        let off = |name: &str, d: V3, frac: f32| at(name, frac).map(|(p, r)| (math3::add(p, math3::scale(d, h)), r));
        let ear_pts: Vec<V3> = ["front", "back", "top", "bottom", "rim"].iter().filter_map(|k| pt(&format!("head.ear_l.{k}"))).collect();
        let ear_half = dist(pt("head.ear_l.top"), pt("head.ear_l.bottom")).map_or(0.25 * h, |d| 0.5 * d);
        let ear = (!ear_pts.is_empty()).then(|| math3::scale(ear_pts.iter().fold([0.0; 3], |a, &p| math3::add(a, p)), 1.0 / ear_pts.len() as f32));
        let mut flush: Vec<(V3, f32, f32)> = Vec::new();
        flush.extend(at("head.cheek_l.apex", 0.28).or_else(|| at("head.cheek_l", 0.28)).map(|(p, r)| (p, r, 1.0)));
        for (name, frac, k) in [("head.nose.tip", 0.12, 0.8), ("head.face.sellion", 0.10, 0.4), ("head.chin.pogonion", 0.15, 0.45)] {
            flush.extend(at(name, frac).map(|(p, r)| (p, r, k)));
        }
        flush.extend(ear.map(|p| (p, 1.2 * ear_half, 0.7)));
        // Mirror-folded landmarks: keep only one side (`_l` or non-`_r`) so bilateral `_l` + `_r`
        // joints never double-stack after `ab(m.pos)` mirroring.
        let is_primary_side = |name: &str| !name.ends_with("_r") && !name.contains("_r.");
        for m in look.landmarks.iter().filter(|m| {
            is_primary_side(&m.name)
                && ["knuckle", "elbow", "knee", "_1_l"].iter().any(|k| m.name.contains(k))
        }) {
            flush.push((ab(m.pos), if m.radius_m > 0.0 { m.radius_m } else { 0.025 }, 0.5));
        }
        let mut cavity: Vec<(V3, f32, f32, bool)> = Vec::new();
        let mut cav = |c: Option<(V3, f32)>, depth: f32, under: bool| cavity.extend(c.map(|(p, r)| (p, r, depth, under)));
        cav(at("head.eye_l.upper", 0.065), 0.42, false);
        cav(at("head.eye_l.lower", 0.052), 0.28, false);
        cav(off("head.eye_l.upper", [0.0, 0.055, -0.02], 0.075), 0.28, false);
        cav(off("head.brow_l.peak", [0.0, -0.05, 0.0], 0.10), 0.16, true);
        let nostril = pt("head.nose.ala_l").zip(pt("head.face.subnasale")).map(|(a, s)| ([a[0] * 0.55, 0.5 * (a[1] + s[1]), 0.5 * (a[2] + s[2])], 0.05 * h));
        cav(nostril, 0.55, true);
        cav(ear.map(|p| (p, 0.35 * ear_half)), 0.45, false);
        cav(off("head.face.menton", [0.0, -0.06, -0.15], 0.25), 0.32, true);
        for m in look.landmarks.iter().filter(|m| {
            is_primary_side(&m.name)
                && ["index_1_", "middle_1_", "ring_1_", "pinky_1_"].iter().any(|k| m.name.contains(k))
        }) {
            cav(Some((ab(m.pos), if m.radius_m > 0.0 { m.radius_m } else { 0.014 })), 0.22, false);
        }
        let tzone = [("head.face.glabella", 0.3), ("head.face.sellion", 0.15), ("head.nose.tip", 0.18)].iter().filter_map(|&(n, f)| at(n, f)).chain(off("head.face.glabella", [0.0, 0.35, -0.05], 0.4)).collect();
        let face = [("head.nose.tip", 0.9), ("head.face.glabella", 0.8), ("head.chin.pogonion", 0.7)].iter().filter_map(|&(n, f)| at(n, f)).collect();
        let freckle_zone = at("head.cheek_l.apex", 0.4).or_else(|| at("head.cheek_l", 0.4)).into_iter().chain([("head.nose.tip", 0.3), ("head.face.sellion", 0.2)].iter().filter_map(|&(n, f)| at(n, f))).collect();
        let mouth = pt("head.mouth.stomion").map(|st| Mouth {
            st,
            w: pt("head.mouth.corner_l").map_or(0.2 * h, |c| (c[0] - st[0]).abs()).max(0.004),
            hu: pt("head.mouth.upper_mid").map_or(0.07 * h, |u| u[1] - st[1]).max(0.002),
            hl: pt("head.mouth.lower_mid").map_or(0.08 * h, |l| st[1] - l[1]).max(0.002),
        });
        let b = look.skin_base;
        Skin {
            flush,
            cavity,
            tzone,
            face,
            freckle_zone,
            cool: off("head.face.glabella", [0.0, 0.35, -0.05], 0.35).into_iter().collect(),
            under_eye: off("head.eye_l.lower", [0.0, -0.04, 0.0], 0.08).into_iter().collect(),
            caruncle: at("head.eye_l.inner", 0.035).into_iter().collect(),
            nasolabial: pt("head.nose.ala_l").zip(pt("head.mouth.corner_l")).map(|(a, c)| (a, c, 0.05 * h)),
            mouth,
            lip: look.lip_color,
            melanin: (1.0 - (0.2126 * b[0] + 0.7152 * b[1] + 0.0722 * b[2])).clamp(0.0, 1.0),
            anime: look.style_anime,
            freckles: cfg.freckles,
            blush: cfg.blush,
            pore_scale: cfg.pore_scale,
            seed: cfg.seed,
        }
    }

    fn zone(list: &[(V3, f32)], q: V3) -> f32 {
        list.iter().fold(0.0f32, |m, &(p, r)| m.max(gauss(q, p, r)))
    }

    /// Vermilion mask (feathered border, Cupid's bow), stomion crease and the white roll above.
    fn lips(&self, q: V3) -> (f32, f32, f32) {
        let Some(m) = &self.mouth else { return (0.0, 0.0, 0.0) };
        let dx = (q[0] - m.st[0]).abs() / m.w;
        if dx > 1.15 || q[2] < m.st[2] - 0.8 * m.w {
            return (0.0, 0.0, 0.0);
        }
        let dy = q[1] - m.st[1];
        let prof = (1.0 - dx.min(1.0) * dx.min(1.0)).max(0.0).sqrt();
        let bow = 0.9 + 0.2 * dmath::exp(-((dx - 0.3) / 0.14) * ((dx - 0.3) / 0.14));
        let bound = (if dy >= 0.0 { m.hu * bow } else { m.hl } * prof).max(1e-5);
        let s = dy.abs() / bound;
        let side = 1.0 - ss(0.88, 1.05, dx);
        let lip = (1.0 - ss(0.82, 1.12, s)) * side;
        let crease = dmath::exp(-(dy / (0.14 * m.hu.min(m.hl))) * (dy / (0.14 * m.hu.min(m.hl)))) * (1.0 - ss(0.8, 1.0, dx));
        let roll = if dy > 0.0 { dmath::exp(-((s - 1.15) / 0.12) * ((s - 1.15) / 0.12)) * side } else { 0.0 };
        (lip, crease, roll)
    }

    pub(super) fn shade(&self, t: &Texel) -> Shaded {
        if t.oral {
            return Shaded { albedo: [t.c[0] * 0.72, t.c[1] * 0.6, t.c[2] * 0.6, 1.0], height: 0.0, ao: 0.45, rough: 0.32 };
        }
        let (q, n) = (ab(t.p), t.n);
        let mut a = [t.c[0], t.c[1], t.c[2], 1.0];
        let f = self.flush.iter().fold(0.0, |s, &(p, r, k)| s + k * gauss(q, p, r)).min(1.0) * self.blush * (1.0 - 0.55 * self.melanin);
        a = [a[0] * (1.0 + 0.12 * f), a[1] * (1.0 - 0.10 * f), a[2] * (1.0 - 0.08 * f), 1.0];
        let cool = Self::zone(&self.cool, q) * (1.0 - self.melanin);
        a = [a[0] * (1.0 - 0.02 * cool), a[1], a[2] * (1.0 + 0.03 * cool), 1.0];
        let ue = Self::zone(&self.under_eye, q) * (0.03 + 0.05 * self.melanin);
        a = [a[0] * (1.0 - ue), a[1] * (1.0 - ue), a[2] * (1.0 - ue), 1.0];
        a = mix(a, [0.85, 0.45, 0.45, 1.0], 0.3 * Self::zone(&self.caruncle, q));
        let mut ao = 1.0f32;
        for &(p, r, depth, under) in &self.cavity {
            let w = if under { (0.35 - 1.2 * n[1]).clamp(0.0, 1.0) } else { 1.0 };
            ao -= depth * w * gauss(q, p, r);
        }
        if let Some((s0, s1, r)) = self.nasolabial {
            let d = math3::sub(s1, s0);
            let k = (math3::dot(math3::sub(q, s0), d) / math3::dot(d, d).max(1e-12)).clamp(0.0, 1.0);
            let w = gauss(q, math3::add(s0, math3::scale(d, k)), r);
            ao -= 0.08 * w;
            a = mix(a, [a[0] * 0.96, a[1] * 0.95, a[2] * 0.95, 1.0], w);
        }
        ao -= (t.cav * 1.5).clamp(0.0, 0.45);
        let (lip, crease, roll) = self.lips(q);
        a = mix(a, self.lip, 0.90 * lip);
        a = mix(a, [a[0] * 0.50, a[1] * 0.44, a[2] * 0.46, 1.0], 0.52 * crease * lip.max(0.5));
        a = mix(a, [a[0] * 1.04, a[1] * 1.04, a[2] * 1.03, 1.0], roll);
        ao = (ao - 0.34 * crease * lip).clamp(0.15, 1.0);
        let dark = 0.65 + 0.35 * ao;
        a = [a[0] * dark, a[1] * dark, a[2] * dark, 1.0];
        let nlo = fbm3(self.seed ^ 0x51, math3::scale(t.p, 1.0 / 0.012), 2);
        let tz = Self::zone(&self.tzone, q);
        // Melanin-rich skin (Fitzpatrick IV–VI, melanin > 0.45) ramps softly higher in roughness so
        // dielectric Fresnel highlights read satin rather than oily on dark complexions, while
        // fair/medium skin stays in the calibrated 0.48..0.58 cheek / 0.34..0.42 T-zone bands.
        let dark_skin = ss(0.45, 0.85, self.melanin);
        let mut rough = 0.53 + 0.12 * dark_skin + 0.045 * nlo;
        rough += (0.38 + 0.12 * dark_skin + 0.035 * nlo - rough) * tz * (1.0 - lip);
        rough += (0.30 + 0.02 * nlo - rough) * lip;
        let mut height = 0.0;
        if !self.anime {
            let face = Self::zone(&self.face, q);
            let fp = t.fp.max(1e-7);
            let fine = 0.0008 * self.pore_scale * (1.4 - 0.6 * face);
            let aa_fine = ss(0.45, 1.8, fine / fp);
            if aa_fine > 0.0 {
                let (f1, _, _) = worley3(self.seed ^ 0x9e, math3::scale(t.p, 1.0 / fine));
                height -= 0.000064 * (1.0 - ss(0.0, 0.42, f1)) * (0.45 + 0.55 * face) * aa_fine * (1.0 - lip);
            }
            let grain = (0.0030 * self.pore_scale).max(1.8 * fp);
            let (g1, _, _) = worley3(self.seed ^ 0x6c, math3::scale(t.p, 1.0 / grain));
            height -= 0.000046 * (1.0 - ss(0.0, 0.45, g1)) * (0.35 + 0.45 * face) * (1.0 - lip);
            let line_scale = (0.0045 * self.pore_scale).max(2.0 * fp);
            height += 0.000032 * fbm3(self.seed ^ 0x2b, math3::scale(t.p, 1.0 / line_scale), 2);
            let lip_wave = 0.0022f32.max(2.2 * fp);
            height += 0.000045 * lip * dmath::sin(TAU * t.p[0] / lip_wave);
        }
        if !self.anime && self.freckles > 0.0 {
            let zone = 0.25 + 0.75 * Self::zone(&self.freckle_zone, q);
            let (f1, _, id) = worley3(self.seed ^ 0xf3, math3::scale(t.p, 1.0 / 0.003));
            let spot = if unit(id) < 0.5 * self.freckles * zone { 1.0 - ss(0.18, 0.42, f1) } else { 0.0 };
            let mottle = 1.0 + 0.035 * self.freckles * fbm3(self.seed ^ 0x4d, math3::scale(t.p, 1.0 / 0.02), 2);
            a = [a[0] * (1.0 - 0.22 * spot) * mottle, a[1] * (1.0 - 0.34 * spot) * mottle, a[2] * (1.0 - 0.42 * spot) * mottle, 1.0];
        }
        Shaded { albedo: a, height, ao, rough }
    }
}

/// Coat micro relief flowing along +V (snout → tail, proximal → distal) in a 256-texel frame,
/// cavity AO, and roughness by coat (dark leather, claws and eyes glossier).
pub(super) fn creature(t: &Texel, coat: CoatKind, seed: u64) -> Shaded {
    if t.oral {
        return Shaded { albedo: [t.c[0] * 0.7, t.c[1] * 0.6, t.c[2] * 0.6, 1.0], height: 0.0, ao: 0.45, rough: 0.3 };
    }
    let (u, v) = (t.uv[0] * 256.0, t.uv[1] * 256.0);
    let nlo = value3(seed ^ 0x77, [u * 0.05, v * 0.05, 0.0]) * 2.0 - 1.0;
    let (h, rough) = match coat {
        CoatKind::Fur => (0.65 * value3(seed, [u * 1.4, v * 0.22, 0.0]) + 0.35 * value3(seed ^ 7, [u * 2.8, v * 0.45, 3.0]), 0.80 + 0.06 * nlo),
        CoatKind::Feathers => (0.60 * dmath::fract(v / 5.5 + 0.14 * dmath::sin(u * 0.6)) + 0.20 * (1.0 + dmath::sin(u * 2.4 + v * 1.1)), 0.64 + 0.06 * nlo),
        CoatKind::Scales => {
            let (f1, f2, _) = worley3(seed, [u / 4.2, v / 5.8, 0.5]);
            (ss(0.0, 0.32, f2 - f1), 0.36 + 0.075 * nlo)
        }
        CoatKind::Chitin => (0.75 * ss(0.0, 0.16, dmath::fract(v / 22.0)) + 0.25 * value3(seed, [u * 0.25, v * 0.25, 1.0]), 0.28 + 0.06 * nlo),
        CoatKind::Hide => (0.6 * value3(seed, [u / 3.0, v / 3.0, 2.0]) + 0.4 * value3(seed ^ 3, [u / 1.5, v / 1.5, 4.0]), 0.64 + 0.06 * nlo),
    };
    let lum = 0.2126 * t.c[0] + 0.7152 * t.c[1] + 0.0722 * t.c[2];
    let (h, rough) = if lum < 0.09 { (h * 0.2, 0.26 + 0.05 * nlo) } else { (h, rough) };
    let strand = if coat == CoatKind::Fur { 0.08 * (1.0 - h) } else { 0.0 };
    let ao = (1.0 - (t.cav * 1.5).clamp(0.0, 0.5) - strand).clamp(0.2, 1.0);
    let k = (0.92 + 0.08 * h) * (0.65 + 0.35 * ao);
    Shaded { albedo: [t.c[0] * k, t.c[1] * k, t.c[2] * k, 1.0], height: h * t.fp, ao, rough }
}

/// One eye texel at polar `(u, v)`: shading and its analytic tangent-space normal.
pub(super) fn eye(uv: (f32, f32), iris: Rgba, sclera: Rgba, iris_v: f32, seed: u64) -> (Shaded, [f32; 3]) {
    let (u, v) = uv;
    let pv = iris_v * 0.42;
    let ang = u * TAU;
    let r = ((v - pv) / (iris_v - pv)).clamp(0.0, 1.0);
    let fib = value3(seed, [u * 96.0, r * 3.0, 0.0]);
    let fib2 = 0.5 + 0.5 * dmath::sin(ang * 53.0 + 6.0 * value3(seed ^ 1, [u * 20.0, r * 2.0, 1.0]));
    let mut col = math3::scale([iris[0], iris[1], iris[2]], 0.65 + 0.2 * fib + 0.15 * fib2);
    let warm = 0.35 * (1.0 - ss(0.2, 0.45, r));
    col = math3::lerp(col, [iris[0] * 1.25 + 0.08, iris[1] * 0.95 + 0.04, iris[2] * 0.6], warm);
    col = math3::scale(col, 1.0 + 0.18 * dmath::exp(-((r - 0.38) / 0.05) * ((r - 0.38) / 0.05)));
    let (f1, _, id) = worley3(seed ^ 2, [u * 40.0, r * 5.0, 0.0]);
    if unit(id) < 0.3 {
        col = math3::scale(col, 1.0 - 0.25 * (1.0 - ss(0.15, 0.4, f1)));
    }
    col = math3::lerp(col, math3::scale([iris[0], iris[1], iris[2]], 0.22), 0.85 * ss(0.8, 1.0, r));
    let mut sc = math3::scale([sclera[0], sclera[1], sclera[2]], 1.0 - 0.22 * ss(0.3, 0.85, v));
    let c4 = dmath::cos(ang) * dmath::cos(ang) * dmath::cos(ang) * dmath::cos(ang);
    let cap = c4 * ss(0.12, 0.3, v) * (1.0 - ss(0.4, 0.55, v)) * (0.4 + 0.6 * value3(seed ^ 3, [u * 60.0, v * 30.0, 2.0]));
    sc = math3::lerp(sc, [0.85, 0.52, 0.48], 0.10 * cap);
    let a = math3::lerp(math3::lerp([0.02, 0.018, 0.02], col, ss(pv - 0.006, pv + 0.006, v)), sc, ss(iris_v, iris_v + 0.012, v));
    let rough = 0.04 + 0.10 * ss(iris_v + 0.005, iris_v + 0.03, v);
    let vc = iris_v * 1.15;
    let ny = -0.25 * (v / vc).min(1.0) * (1.0 - ss(vc * 0.85, vc * 1.05, v));
    let nx = 0.06 * (fib2 - 0.5) * (1.0 - ss(iris_v - 0.01, iris_v, v)) * ss(pv, pv + 0.01, v);
    (Shaded { albedo: [a[0], a[1], a[2], 1.0], height: 0.0, ao: 1.0, rough }, math3::normalize([nx, ny, 1.0]))
}

/// Tangent-space normal from the height field: slope = Δheight / footprint, only between
/// texels showing neighbouring surface (never across a UV seam). x = +u, y = towards top row.
pub(super) fn height_normal(g: &[Texel], sh: &[Shaded], s: usize, x: usize, y: usize, gain: f32) -> [f32; 3] {
    let i = y * s + x;
    let t = &g[i];
    if t.ring == 0 || t.fp <= 0.0 {
        return [0.0, 0.0, 1.0];
    }
    let near = |j: usize| g[j].ring != 0 && math3::length(math3::sub(g[j].p, t.p)) <= 4.0 * t.fp + 1e-6;
    let slope = |a: Option<usize>, b: Option<usize>| -> f32 {
        let (a, b) = (a.filter(|&j| near(j)), b.filter(|&j| near(j)));
        match (a, b) {
            (Some(a), Some(b)) => (sh[b].height - sh[a].height) / (2.0 * t.fp),
            (Some(a), None) => (sh[i].height - sh[a].height) / t.fp,
            (None, Some(b)) => (sh[b].height - sh[i].height) / t.fp,
            (None, None) => 0.0,
        }
    };
    let du = slope((x > 0).then(|| i - 1), (x + 1 < s).then_some(i + 1));
    let dup = slope((y + 1 < s).then_some(i + s), (y > 0).then(|| i - s));
    math3::normalize([-du * gain, -dup * gain, 1.0])
}

/// One dilation pass: an empty texel copies its first filled neighbour (edges before corners).
pub(super) fn dilate_row(src: &[Texel], s: usize, y: usize, pass: u8, row: &mut [Texel]) {
    const ORDER: [(isize, isize); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];
    for (x, o) in row.iter_mut().enumerate() {
        *o = src[y * s + x];
        if o.ring != 0 {
            continue;
        }
        for (dx, dy) in ORDER {
            let (nx, ny) = (x as isize + dx, y as isize + dy);
            if nx < 0 || ny < 0 || nx >= s as isize || ny >= s as isize {
                continue;
            }
            let n = src[ny as usize * s + nx as usize];
            if n.ring != 0 && n.ring <= pass {
                *o = Texel { ring: pass + 1, ..n };
                break;
            }
        }
    }
}
