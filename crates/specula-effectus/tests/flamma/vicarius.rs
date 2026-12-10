//! The stand-in's formula (docs/design/EFFECTUS.md 2.5 (6)): with the noise left out, the chance
//! that a particle of age a has its luminous top at or above z, by draws of its own numbers at
//! each age; μ(z), the bracket it gives, and the exact product with the slots independent.
//! Written apart from the evaluator: its ages, draws, ballistic form and product are this file's;
//! it shares with the stand-in only the hull support (held apart by the brute texel scan).

use super::imago::{luminance, Textures};
use super::mensura::FLAME;
use specula_core::dmath;
use specula_scintilla::curve::srgb_to_linear;
use specula_scintilla::effect::{Direction, Effect, Shape, TextureRef};

/// The z grid's step, metres.
pub const DZ: f64 = 0.001;
/// Ages a life is cut into.
pub const AGES: usize = 300;

/// A deterministic sequence of draws (SplitMix64).
struct Draws(u64);

impl Draws {
    fn u(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// One emitter's C_e(z, a) on the z grid at the ages' ends.
pub struct Em {
    pub rate: f64,
    pub da: f64,
    /// cum[k][i] = ∫₀^(i da) P(a′ < ℓ and Z_top(a′) ≥ k DZ) da′.
    pub cum: Vec<Vec<f64>>,
}

impl Em {
    fn c(&self, k: usize, a: f64) -> f64 {
        let row = &self.cum[k];
        let m = row.len() - 1;
        let x = (a / self.da).clamp(0.0, m as f64);
        let i = (dmath::floor_f64(x) as usize).min(m - 1);
        row[i] + (row[i + 1] - row[i]) * (x - i as f64)
    }

    fn lmax(&self) -> f64 {
        self.da * (self.cum[0].len() - 1) as f64
    }
}

pub struct Quad {
    pub ems: Vec<Em>,
    pub nz: usize,
}

/// The quadrature at floor `tau`, `draws` draws an age, for the flame emitters `drawn` marks.
pub fn quadrature(e: &Effect, drawn: &[bool], tex: &Textures, tau: f32, draws: usize) -> Quad {
    let tint = srgb_to_linear(1.0);
    let mut built: Vec<(f64, f64, Vec<Vec<u32>>)> = Vec::new();
    let mut zmax = 0usize;
    for (k, em) in e.emitters.iter().enumerate() {
        if !drawn[k] {
            continue;
        }
        assert!(FLAME.contains(&em.name.as_str()));
        assert!(matches!(em.shape, Shape::Disc { .. } | Shape::Cone { .. }), "{}: the formula assumes a disc (spawn at height 0)", em.name);
        assert_eq!(em.direction, Direction::Along([0.0, 1.0, 0.0]), "{}: the formula assumes particles sent up", em.name);
        assert!(em.bursts.is_empty() && em.delay == 0.0 && em.duration.is_none() && em.orbit_deg == [0.0, 0.0] && em.collide.is_none());
        let name = match &em.texture {
            TextureRef::Builtin(n) => *n,
            TextureRef::Asset(_) => panic!("asset texture"),
        };
        let tx = tex.get(name).expect("flame texture");
        let cos_spread = match em.shape {
            Shape::Cone { angle_deg, .. } => dmath::cos(angle_deg.to_radians()),
            _ => dmath::cos(em.spread_deg.to_radians()),
        };
        let (k_drag, g) = (em.drag as f64, em.gravity[1] as f64);
        let lmax = em.lifetime[1] as f64;
        let da = lmax / AGES as f64;
        let mut rng = Draws(0x5EED_F1A3_0000 + k as u64);
        // hist[i][k]: draws alive at age i whose top falls in z bin k.
        let mut hist: Vec<Vec<u32>> = Vec::with_capacity(AGES);
        for i in 0..AGES {
            let a = (i as f64 + 0.5) * da;
            let (s1, s2) = if k_drag > 0.0 {
                let s1 = (1.0 - dmath::exp_f64(-k_drag * a)) / k_drag;
                (s1, (a - s1) / k_drag)
            } else {
                (a, 0.5 * a * a)
            };
            let mut h: Vec<u32> = Vec::new();
            for _ in 0..draws {
                let (u_life, u_speed, u_dir, u_size, u_frame, u_rot, u_spin) = (rng.u(), rng.u(), rng.u(), rng.u(), rng.u(), rng.u(), rng.u());
                let life = em.lifetime[0] + (em.lifetime[1] - em.lifetime[0]) * u_life;
                let af = a as f32;
                if af >= life {
                    continue;
                }
                let u = af / life;
                let cos_phi = 1.0 - u_dir * (1.0 - cos_spread);
                let v = em.speed[0] + (em.speed[1] - em.speed[0]) * u_speed;
                let y = (v * cos_phi) as f64 * s1 + g * s2;
                let size = em.size.eval(u) * (em.size_random[0] + (em.size_random[1] - em.size_random[0]) * u_size);
                let col = em.color.eval(u);
                let glow = em.emissive;
                let p = em.alpha.eval(u).clamp(0.0, 1.0) * luminance([col[0] * tint * glow, col[1] * tint * glow, col[2] * tint * glow]);
                if p <= 0.0 {
                    continue;
                }
                let n = tx.frames() as u32;
                let frame = match &em.flipbook {
                    None => 0,
                    Some(fb) if fb.over_life => ((u * fb.frames.max(1) as f32) as u32).min(fb.frames.max(1) - 1),
                    Some(fb) => {
                        let nf = fb.frames.max(1);
                        let start = if fb.random_start { u_frame * nf as f32 } else { 0.0 };
                        (dmath::floor(af * fb.fps + start).max(0.0) as u32) % nf
                    }
                } % n;
                let rot = em.rotation_deg[0] + (em.rotation_deg[1] - em.rotation_deg[0]) * u_rot;
                let spin = em.spin_deg[0] + (em.spin_deg[1] - em.spin_deg[0]) * u_spin;
                let (s, c) = dmath::sin_cos((rot + spin * af).to_radians());
                let Some(sup) = tx.hulls[frame as usize].support(tau / p, s, c) else { continue };
                let top = y + (size * sup) as f64;
                if top < 0.0 {
                    continue;
                }
                let bin = dmath::floor_f64(top / DZ) as usize;
                if h.len() <= bin {
                    h.resize(bin + 1, 0);
                }
                h[bin] += 1;
                zmax = zmax.max(bin + 1);
            }
            hist.push(h);
        }
        built.push((em.rate as f64, da, hist));
    }
    let nz = zmax + 1;
    let ems = built
        .into_iter()
        .map(|(rate, da, hist)| {
            // p[k][i]: the share of draws alive at age i with top ≥ k DZ.
            let mut cum = vec![vec![0.0f64; AGES + 1]; nz];
            for (i, h) in hist.iter().enumerate() {
                let mut acc = 0u64;
                for k in (0..nz).rev() {
                    acc += h.get(k).copied().unwrap_or(0) as u64;
                    let p = acc as f64 / draws as f64;
                    cum[k][i + 1] = cum[k][i] + p * da;
                }
            }
            Em { rate, da, cum }
        })
        .collect();
    Quad { ems, nz }
}

impl Quad {
    /// μ(z_k): the mean number of flame particles whose top is at or above k DZ.
    pub fn mu(&self, k: usize) -> f64 {
        self.ems.iter().map(|e| e.rate * e.cum[k][AGES]).sum()
    }

    /// I_B(z_k) = 1 − E_t Π (1 − q_i(t, z)) with the slots independent (the noise off): E_t over
    /// one second when every rate is whole, else ten, at 1,000 instants a second.
    pub fn product(&self, k: usize) -> f64 {
        let whole = self.ems.iter().all(|e| e.rate == dmath::floor_f64(e.rate));
        let n = if whole { 1000 } else { 10_000 };
        let mut s = 0.0;
        for m in 0..n {
            let t = 1000.0 + m as f64 / 1000.0;
            let mut none = 1.0;
            for e in &self.ems {
                let (r, lmax) = (e.rate, e.lmax());
                let mut i = dmath::floor_f64(t * r) as i64;
                loop {
                    let (a_lo, a_hi) = (t - (i + 1) as f64 / r, t - i as f64 / r);
                    if a_lo >= lmax {
                        break;
                    }
                    let q = r * (e.c(k, a_hi.max(0.0)) - e.c(k, a_lo.max(0.0)));
                    none *= 1.0 - q.clamp(0.0, 1.0);
                    i -= 1;
                }
            }
            s += 1.0 - none;
        }
        s / n as f64
    }

    /// The greatest z on the grid with f ≥ level, read linearly to the next point up.
    pub fn crossing(&self, f: &dyn Fn(usize) -> f64, level: f64) -> f64 {
        let vals: Vec<f64> = (0..self.nz).map(f).collect();
        let Some(k) = (0..self.nz).rev().find(|&k| vals[k] >= level) else { return f64::NAN };
        let next = vals.get(k + 1).copied().unwrap_or(0.0);
        k as f64 * DZ + DZ * (vals[k] - level) / (vals[k] - next)
    }

    /// (z(μ = ln 2), z(μ = ½), the product's 50% height).
    pub fn heights(&self) -> (f64, f64, f64) {
        (self.crossing(&|k| self.mu(k), std::f64::consts::LN_2), self.crossing(&|k| self.mu(k), 0.5), self.crossing(&|k| self.product(k), 0.5))
    }
}
