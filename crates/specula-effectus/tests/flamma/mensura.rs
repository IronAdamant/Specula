//! The measuring's runs (docs/design/EFFECTUS.md 2.5 (5), (7)): seeds × instants of one composed
//! fire, each instant's image drawn and counted as integers (per row and floor, the instants with
//! a luminous pixel there; per instant, the highest luminous row), kept by seed and summed in
//! seed order, so that no result depends on which thread drew which seed.

use super::imago::{self, Canvas, Drawn, Fault, Sampler, Textures};
use specula_core::dmath;
use specula_scintilla::effect::{Effect, TextureRef};
use specula_scintilla::eval::{self, EmitterPlan, EvalStats, Instance, Particle, Placement};
use specula_scintilla::Params;

/// The flame emitters (2.5 (1)).
pub const FLAME: [&str; 4] = ["bed", "flames", "licks", "sheets"];
/// The emitters fire composes that are not flame (2.5 (1)).
pub const NOT_FLAME: [&str; 3] = ["head", "embers", "smoke"];

/// One image drawn of every instant: its pixel, its sampler and the rows it draws.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub px: f32,
    pub sampler: Sampler,
    pub j_lo: i64,
    pub j_hi: i64,
}

impl Look {
    /// Rows from the one whose centre is first at or above `z_lo`, up to every row a quad reaches.
    pub fn from(px: f32, sampler: Sampler, z_lo: f64) -> Look {
        let j_lo = if z_lo <= 0.0 { 0 } else { dmath::ceil_f64(z_lo / px as f64 - 0.5) as i64 };
        Look { px, sampler, j_lo, j_hi: i64::MAX }
    }
}

/// A run: one composed effect, its drawn emitters, seeds and instants, the images and floors.
pub struct Spec<'a> {
    pub label: String,
    pub effect: &'a Effect,
    /// Per emitter: is it drawn (a flame emitter, and the one alone when a run says so).
    pub drawn: Vec<bool>,
    pub seeds: std::ops::Range<u32>,
    pub t0: f64,
    pub instants: u32,
    /// The convention's image; its floors are `floors`.
    pub main: Look,
    pub floors: Vec<f32>,
    /// Images paired on the same instants, at the first floor, for seeds under `extras_below`.
    pub extras: Vec<Look>,
    pub extras_below: u32,
    /// The stand-in's top at this floor, each instant (2.5 (6)).
    pub stand_in: Option<f32>,
    /// Draw no image (the stand-in alone).
    pub no_image: bool,
}

/// The emitters `drawn` marks: flame emitters, or only the one named.
pub fn flame_mask(e: &Effect, only: Option<&str>) -> Vec<bool> {
    e.emitters.iter().map(|m| FLAME.contains(&m.name.as_str()) && only.is_none_or(|o| o == m.name)).collect()
}

/// One floor's integer counts over a seed's instants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// lit[j]: instants with a luminous pixel in row j (rows from 0).
    pub lit: Vec<u32>,
    /// tops[instant]: the highest luminous row, −1 with none.
    pub tops: Vec<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeedOut {
    pub seed: u32,
    /// One per floor of the main image.
    pub main: Vec<Counts>,
    /// One per extra image (first floor), when drawn for this seed.
    pub extras: Vec<Counts>,
    /// The stand-in's top each instant (−∞ with none).
    pub stand: Vec<f32>,
}

fn count(cv: &Canvas, floor: f32, c: &mut Counts) {
    let mut top = -1i64;
    for (j, m) in cv.row_max() {
        if m >= floor {
            let j = j as usize;
            if c.lit.len() <= j {
                c.lit.resize(j + 1, 0);
            }
            c.lit[j] += 1;
            top = top.max(j as i64);
        }
    }
    c.tops.push(top);
}

fn texture_name(t: &TextureRef) -> &str {
    match t {
        TextureRef::Builtin(n) => n,
        TextureRef::Asset(a) => panic!("a flame emitter shows an asset texture ({a}); the image reads built-ins only"),
    }
}

/// One seed's instants.
pub fn seed_run(spec: &Spec, tex: &Textures, seed: u32) -> SeedOut {
    let e = spec.effect;
    let texs: Vec<Option<&imago::Tex>> =
        e.emitters.iter().zip(&spec.drawn).map(|(m, &d)| if d { Some(tex.get(texture_name(&m.texture)).expect("a flame texture")) } else { None }).collect();
    let plans: Vec<EmitterPlan> = (0..e.emitters.len()).map(|k| EmitterPlan { material: k as u16, ..Default::default() }).collect();
    let inst = Instance::new(e, Params::default(), seed, 0.0, Placement::at([0.0; 3]));
    let with_extras = seed < spec.extras_below;
    let mut out = SeedOut {
        seed,
        main: vec![Counts::default(); spec.floors.len()],
        extras: if with_extras { vec![Counts::default(); spec.extras.len()] } else { Vec::new() },
        stand: Vec::new(),
    };
    let mut ps: Vec<Particle> = Vec::new();
    let mut cv = Canvas::new();
    for j in 0..spec.instants {
        let t = spec.t0 + j as f64 / 8.0;
        ps.clear();
        let mut st = EvalStats::default();
        eval::evaluate(&inst, t, &plans, usize::MAX, u64::MAX, &mut ps, &mut st);
        let mut parts: Vec<Drawn> = ps.iter().filter_map(|p| texs[p.material as usize].map(|tex| Drawn { p, tex })).collect();
        imago::order(&mut parts);
        if let Some(tau) = spec.stand_in {
            let z = parts.iter().filter_map(|d| imago::stand_in_top(d.p, d.tex, tau)).fold(f32::NEG_INFINITY, f32::max);
            out.stand.push(z);
        }
        if spec.no_image {
            continue;
        }
        let m = spec.main;
        imago::draw(&parts, m.px, m.j_lo, m.j_hi, m.sampler, &mut cv);
        for (k, &floor) in spec.floors.iter().enumerate() {
            count(&cv, floor, &mut out.main[k]);
        }
        if with_extras {
            for (k, x) in spec.extras.iter().enumerate() {
                imago::draw(&parts, x.px, x.j_lo, x.j_hi, x.sampler, &mut cv);
                count(&cv, spec.floors[0], &mut out.extras[k]);
            }
        }
    }
    out
}

/// Every seed of the run, on `threads` threads, the seeds split in chunks of ⌈n / k⌉ and the
/// results put back in seed order after every thread has ended.
pub fn run(spec: &Spec, tex: &Textures, threads: usize) -> Vec<SeedOut> {
    let seeds: Vec<u32> = spec.seeds.clone().collect();
    let k = threads.max(1);
    let chunk = if imago::fault() == Fault::ChunkFloor { (seeds.len() / k).max(1) } else { seeds.len().div_ceil(k).max(1) };
    let groups: Vec<&[u32]> = seeds.chunks(chunk).take(k).collect();
    let mut by_group: Vec<Vec<SeedOut>> = Vec::new();
    #[allow(clippy::disallowed_methods, reason = "seeds are drawn on threads by index; each seed's integer counts are kept by seed and summed in seed order after every thread has ended, so no result depends on thread timing (EFFECTUS.md 2.5 (7))")]
    std::thread::scope(|sc| {
        let hs: Vec<_> = groups.iter().map(|g| sc.spawn(move || g.iter().map(|&s| seed_run(spec, tex, s)).collect::<Vec<_>>())).collect();
        for h in hs {
            by_group.push(h.join().expect("a measuring thread panicked"));
        }
    });
    let mut out: Vec<SeedOut> = by_group.into_iter().flatten().collect();
    out.sort_by_key(|o| o.seed);
    out
}

/// Counts summed over seeds: shares by row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum {
    pub n: u64,
    pub lit: Vec<u64>,
    /// top_at[j]: instants whose highest luminous row is j.
    pub top_at: Vec<u64>,
    /// Instants with no luminous pixel.
    pub none: u64,
}

impl Sum {
    pub fn of<'a>(cs: impl Iterator<Item = &'a Counts>) -> Sum {
        let mut s = Sum::default();
        for c in cs {
            if s.lit.len() < c.lit.len() {
                s.lit.resize(c.lit.len(), 0);
            }
            for (j, &v) in c.lit.iter().enumerate() {
                s.lit[j] += v as u64;
            }
            for &t in &c.tops {
                s.n += 1;
                if t < 0 {
                    s.none += 1;
                } else {
                    let t = t as usize;
                    if s.top_at.len() <= t {
                        s.top_at.resize(t + 1, 0);
                    }
                    s.top_at[t] += 1;
                }
            }
        }
        s
    }

    /// I_A by row (rows from 0 up to one past the highest counted).
    pub fn i_a(&self) -> Vec<f64> {
        let rows = self.lit.len().max(self.top_at.len()) + 1;
        (0..rows).map(|j| self.lit.get(j).copied().unwrap_or(0) as f64 / self.n as f64).collect()
    }

    /// I_B by row: the share of instants whose highest luminous row is at or above it.
    pub fn i_b(&self) -> Vec<f64> {
        let rows = self.lit.len().max(self.top_at.len()) + 1;
        let mut out = vec![0.0; rows];
        let mut acc = 0u64;
        for j in (0..rows).rev() {
            acc += self.top_at.get(j).copied().unwrap_or(0);
            out[j] = acc as f64 / self.n as f64;
        }
        out
    }
}

/// The 50% crossing read linearly (2.5 (5)): j* the greatest row from `j_lo` with I ≥ ½,
/// L = z_j* + p (I(j*) − ½) / (I(j*) − I(j* + 1)); NaN when no row reaches ½.
pub fn crossing(share: &[f64], px: f64, j_lo: i64) -> f64 {
    let lo = j_lo.max(0) as usize;
    let Some(j) = (lo..share.len()).rev().find(|&j| share[j] >= 0.5) else { return f64::NAN };
    let next = share.get(j + 1).copied().unwrap_or(0.0);
    (j as f64 + 0.5) * px + px * (share[j] - 0.5) / (share[j] - next)
}

/// Downward crossings of ½ over the rows drawn (a row past the last counted reads 0).
pub fn downward(share: &[f64], j_lo: i64) -> usize {
    let lo = j_lo.max(0) as usize;
    (lo..share.len()).filter(|&j| share[j] >= 0.5 && share.get(j + 1).copied().unwrap_or(0.0) < 0.5).count()
}

/// A reading of one image at one floor over a set of seeds.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub a: f64,
    pub b: f64,
    pub down_a: usize,
    pub i_b_lowest: f64,
}

pub fn read(sum: &Sum, look: &Look) -> Reading {
    let (ia, ib) = (sum.i_a(), sum.i_b());
    let px = look.px as f64;
    let lo = look.j_lo.max(0) as usize;
    Reading { a: crossing(&ia, px, look.j_lo), b: crossing(&ib, px, look.j_lo), down_a: downward(&ia, look.j_lo), i_b_lowest: ib.get(lo).copied().unwrap_or(0.0) }
}

/// Mean, standard deviation (n − 1), least and greatest.
pub fn spread(v: &[f64]) -> (f64, f64, f64, f64) {
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    let sd = if v.len() > 1 { (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (n - 1.0)).sqrt() } else { 0.0 };
    (m, sd, v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max))
}

/// Reading (B) of the stand-in: the greatest z with the share of instants whose top is at or
/// above it at least ½ (the (n/2)-th highest top).
pub fn stand_in_median(tops: &[f32]) -> f64 {
    let mut v: Vec<f32> = tops.to_vec();
    v.sort_by(|a, b| b.total_cmp(a));
    let n = v.len();
    if n == 0 {
        return f64::NAN;
    }
    v[n.div_ceil(2) - 1] as f64
}
