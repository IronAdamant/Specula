//! The particle evaluator: every live particle of an effect instance at time `t`, computed from
//! scratch in closed form (docs/design/VFX.md, "Particles are a pure function of time").
//!
//! Inputs: the effect, the instance's seed and start time, where its emitter is now
//! ([`Placement`]) and, for world-space emitters, where it was ([`Track`]). Nothing is kept
//! between calls, so the same inputs give the same particles, bit for bit, whatever was evaluated
//! before (or culled). The output array is the caller's and is reused: no allocation per call.

use crate::component::Params;
use crate::curve::srgb_to_linear;
use crate::effect::{Beam, Collide, CollideMode, Direction, Effect, Emitter, Facing, Shape, Space, Surface, BRANCH_WIDTH, PLANE_LIFT};
use crate::noise::{curl, hash3, unit};
use specula_core::dmath;
use std::sync::OnceLock;

/// One particle, ready to draw (the GPU layer's `Particle` mirrors it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Particle {
    pub position: [f32; 3],
    /// Quad side in metres.
    pub size: f32,
    /// Linear RGB (HDR: may exceed 1) and straight alpha.
    pub color: [f32; 4],
    /// Radians.
    pub rotation: f32,
    /// World vector the quad is stretched along (zero: square).
    pub stretch: [f32; 3],
    /// 0 = alpha blended, 1 = additive.
    pub additive: f32,
    /// The caller's material index (from the [`EmitterPlan`]).
    pub material: u16,
    /// Flipbook frame.
    pub frame: u16,
    /// The particle's own hash (stable for its life: a later thinning keeps the same ones).
    pub id: u32,
    /// Its rank among its emitter's ([`crate::rarus::rank`]; a beam segment: its stroke's):
    /// fixed for its life; every thinning drops the highest first.
    pub rank: f32,
    /// The quad's normal when it lies flat (`facing` up or plane); zero: it faces the camera.
    pub facing: [f32; 3],
    /// A beam's segment: drawn as a capsule along its stretch, so segments join into one line
    /// (the GPU layer's `Particle::capsule`).
    pub capsule: bool,
}

/// Where an emitter's entity is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub position: [f32; 3],
    /// Unit axes of its world rotation (columns: local X, Y, Z in world space).
    pub axes: [[f32; 3]; 3],
    /// Uniform scale (spawn shapes, speeds and sizes grow with it).
    pub scale: f32,
}

impl Placement {
    pub fn at(position: [f32; 3]) -> Placement {
        Placement { position, axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], scale: 1.0 }
    }

    /// From a column-major model matrix (rotation and uniform scale taken from its columns).
    pub fn from_model(m: &[f32; 16]) -> Placement {
        let col = |c: usize| [m[c * 4], m[c * 4 + 1], m[c * 4 + 2]];
        let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let (x, y, z) = (col(0), col(1), col(2));
        let (lx, ly, lz) = (len(x), len(y), len(z));
        let unit = |v: [f32; 3], l: f32, fallback: [f32; 3]| if l > 1e-12 && l.is_finite() { [v[0] / l, v[1] / l, v[2] / l] } else { fallback };
        let scale = (lx + ly + lz) / 3.0;
        Placement {
            position: [m[12], m[13], m[14]],
            axes: [unit(x, lx, [1.0, 0.0, 0.0]), unit(y, ly, [0.0, 1.0, 0.0]), unit(z, lz, [0.0, 0.0, 1.0])],
            scale: if scale.is_finite() && scale > 0.0 { scale } else { 1.0 },
        }
    }

    /// A local direction in world space (the placement's rotation, no scale).
    pub fn rotate(&self, v: [f32; 3]) -> [f32; 3] {
        let a = &self.axes;
        [
            a[0][0] * v[0] + a[1][0] * v[1] + a[2][0] * v[2],
            a[0][1] * v[0] + a[1][1] * v[1] + a[2][1] * v[2],
            a[0][2] * v[0] + a[1][2] * v[1] + a[2][2] * v[2],
        ]
    }
}

/// Samples of where a world-space emitter's entity was (world time, position), oldest first, at
/// most [`Track::CAPACITY`]. Recorded once per simulation tick by the engine.
#[derive(Clone, Debug)]
pub struct Track {
    times: Vec<f64>,
    points: Vec<[f32; 3]>,
    /// Index of the oldest sample (a ring once full).
    head: usize,
}

impl Default for Track {
    fn default() -> Self {
        Track::new()
    }
}

impl Track {
    pub const CAPACITY: usize = 128;

    pub fn new() -> Track {
        Track { times: Vec::with_capacity(Track::CAPACITY), points: Vec::with_capacity(Track::CAPACITY), head: 0 }
    }

    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    fn get(&self, k: usize) -> (f64, [f32; 3]) {
        let i = (self.head + k) % self.times.len();
        (self.times[i], self.points[i])
    }

    /// Adds a sample; one at the newest sample's time (or earlier: time went back, a load)
    /// replaces it (or starts over).
    pub fn push(&mut self, t: f64, p: [f32; 3]) {
        if let Some((newest, _)) = self.newest() {
            if t < newest {
                self.clear();
            } else if t == newest {
                let n = self.times.len();
                let i = (self.head + n - 1) % n;
                self.points[i] = p;
                return;
            }
        }
        if self.times.len() < Track::CAPACITY {
            self.times.push(t);
            self.points.push(p);
        } else {
            self.times[self.head] = t;
            self.points[self.head] = p;
            self.head = (self.head + 1) % Track::CAPACITY;
        }
    }

    pub fn clear(&mut self) {
        self.times.clear();
        self.points.clear();
        self.head = 0;
    }

    pub fn newest(&self) -> Option<(f64, [f32; 3])> {
        (!self.times.is_empty()).then(|| self.get(self.times.len() - 1))
    }

    pub fn oldest(&self) -> Option<(f64, [f32; 3])> {
        (!self.times.is_empty()).then(|| self.get(0))
    }

    /// The position at `t`, linear between samples, held before the first and after the last;
    /// `now` (the entity's current position at `now_t`) extends the track past its newest sample.
    pub fn at(&self, t: f64, now_t: f64, now: [f32; 3]) -> [f32; 3] {
        let n = self.times.len();
        if n == 0 {
            return now;
        }
        let (t_last, p_last) = self.get(n - 1);
        if t >= t_last {
            return if now_t > t_last && t < now_t { lerp3(p_last, now, ((t - t_last) / (now_t - t_last)) as f32) } else if t >= now_t { now } else { p_last };
        }
        let (t0, p0) = self.get(0);
        if t <= t0 {
            return p0;
        }
        // Binary search for the segment [k, k + 1] holding t.
        let (mut lo, mut hi) = (0usize, n - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.get(mid).0 <= t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (ta, pa) = self.get(lo);
        let (tb, pb) = self.get(hi);
        let f = if tb > ta { ((t - ta) / (tb - ta)) as f32 } else { 1.0 };
        lerp3(pa, pb, f)
    }

    /// The emitter's velocity around `t` (m/s), from the samples on either side.
    pub fn velocity(&self, t: f64, now_t: f64, now: [f32; 3]) -> [f32; 3] {
        let h = 1.0 / 60.0;
        let a = self.at(t - h, now_t, now);
        let b = self.at(t + h, now_t, now);
        let k = (1.0 / (2.0 * h)) as f32;
        [(b[0] - a[0]) * k, (b[1] - a[1]) * k, (b[2] - a[2]) * k]
    }

    /// The fastest the track moved between `from` and `now_t` (m/s; segment by segment, so it
    /// bounds [`Track::velocity`] there).
    pub fn max_speed(&self, from: f64, now_t: f64, now: [f32; 3]) -> f32 {
        let from = from - 1.0 / 60.0;
        let mut prev: Option<(f64, [f32; 3])> = None;
        let mut best = 0.0f32;
        let points = (0..self.times.len()).map(|k| self.get(k)).chain(std::iter::once((now_t, now)));
        for (t, p) in points {
            if let Some((tp, pp)) = prev {
                if t > tp && t >= from && tp <= now_t {
                    let d = [p[0] - pp[0], p[1] - pp[1], p[2] - pp[2]];
                    best = best.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / (t - tp) as f32);
                }
            }
            prev = Some((t, p));
        }
        best
    }

    /// The box around every position in `[from, now_t]`.
    pub fn bounds(&self, from: f64, now_t: f64, now: [f32; 3]) -> ([f32; 3], [f32; 3]) {
        let mut lo = now;
        let mut hi = now;
        let mut grow = |p: [f32; 3]| {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        };
        grow(self.at(from, now_t, now));
        for k in 0..self.times.len() {
            let (t, p) = self.get(k);
            if t >= from && t <= now_t {
                grow(p);
            }
        }
        (lo, hi)
    }
}

fn lerp3(a: [f32; 3], b: [f32; 3], f: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

/// The world's ground for `collide: {ground: true}`.
pub trait Ground {
    /// The ground's height under `(x, z)` near `y` (searching from a little above it), if any.
    fn height(&self, x: f32, z: f32, y: f32) -> Option<f32>;
}

/// An effect playing somewhere.
#[derive(Clone, Copy)]
pub struct Instance<'a> {
    pub effect: &'a Effect,
    pub params: Params,
    /// From [`seed_of`].
    pub seed: u32,
    /// World time the effect started.
    pub start: f64,
    pub placement: Placement,
    /// World-space emitters: where the entity was (`None`: always where it is now).
    pub track: Option<&'a Track>,
    pub ground: Option<&'a dyn Ground>,
    /// Where a beam goes (world point; `None`: `beam.length` along the emitter's direction).
    pub target: Option<[f32; 3]>,
    /// The world's wind and its recent changes: emitters with a `wind` factor drift with it.
    pub wind: Wind,
}

impl<'a> Instance<'a> {
    /// An instance with no track, ground, target or wind (add them with struct update syntax).
    pub fn new(effect: &'a Effect, params: Params, seed: u32, start: f64, placement: Placement) -> Instance<'a> {
        Instance { effect, params, seed, start, placement, track: None, ground: None, target: None, wind: Wind::NONE }
    }
}

/// The world's wind as particles feel it (m/s, world): `direction`'s horizontal part, unit, ×
/// `strength` × [`crate::effect::WIND_M_PER_S`], under the slow gust envelope the foliage's sway
/// has (`frame.glsl`'s `wind_offset` at the origin: `1 + 0.4 × gust × sin(2π × 0.07 t)`), so it
/// changes smoothly in world time.
pub fn wind_at(direction: [f32; 3], strength: f32, gust: f32, t: f64) -> [f32; 3] {
    let len = (direction[0] * direction[0] + direction[2] * direction[2]).sqrt();
    if len < 1e-6 || strength <= 0.0 {
        return [0.0; 3];
    }
    let phase = t * 0.07;
    let frac = (phase - dmath::floor_f64(phase)) as f32;
    let envelope = 1.0 + 0.4 * gust * dmath::sin(std::f32::consts::TAU * frac);
    let k = strength * crate::effect::WIND_M_PER_S * envelope / len;
    [direction[0] * k, 0.0, direction[2] * k]
}

/// The most changes of the wind kept: a particle older than the oldest drifts, before it, with the
/// oldest wind kept.
pub const WIND_CHANGES: usize = 8;

/// The world's wind over time, as its last few changes (`world_env.wind`: direction, strength,
/// gust, each from a world time on). A particle drifts by the wind integrated over its own age,
/// in closed form: a change of the wind moves it only from when it changed, so a particle can
/// never jump (review 1, finding 9: the wind now times the whole age moved a 3 s old particle
/// 24 m in one frame when the wind rose from 0 to 8 m/s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// `(from, direction, strength, gust)`, oldest first; the first holds before its time too.
    steps: [(f64, [f32; 3], f32, f32); WIND_CHANGES],
    len: usize,
}

impl Wind {
    /// No wind, ever.
    pub const NONE: Wind = Wind { steps: [(0.0, [0.0; 3], 0.0, 0.0); WIND_CHANGES], len: 0 };

    /// One wind for all time.
    pub fn steady(direction: [f32; 3], strength: f32, gust: f32) -> Wind {
        let mut w = Wind::NONE;
        w.change(f64::NEG_INFINITY, direction, strength, gust);
        w
    }

    /// The wind from world time `from` on (later than the last change; an equal wind is no
    /// change). Past [`WIND_CHANGES`] the oldest goes.
    pub fn change(&mut self, from: f64, direction: [f32; 3], strength: f32, gust: f32) {
        if let Some(last) = self.steps[..self.len].last() {
            if (last.1, last.2, last.3) == (direction, strength, gust) || from < last.0 {
                return;
            }
        }
        if self.len == WIND_CHANGES {
            self.steps.copy_within(1.., 0);
            self.len -= 1;
        }
        self.steps[self.len] = (from, direction, strength, gust);
        self.len += 1;
    }

    /// The changes kept, oldest first.
    pub fn changes(&self) -> &[(f64, [f32; 3], f32, f32)] {
        &self.steps[..self.len]
    }

    /// The wind at world time `t` (m/s, world: [`wind_at`]).
    pub fn at(&self, t: f64) -> [f32; 3] {
        match self.changes().iter().rev().find(|s| s.0 <= t).or(self.changes().first()) {
            Some(&(_, d, s, g)) => wind_at(d, s, g, t),
            None => [0.0; 3],
        }
    }

    /// Metres the wind carries something from world time `t0` to `t1`: the wind integrated over
    /// the span, change by change, its gust envelope in closed form.
    pub fn drift(&self, t0: f64, t1: f64) -> [f32; 3] {
        let steps = self.changes();
        if steps.is_empty() || t1 <= t0 {
            return [0.0; 3];
        }
        let mut out = [0.0f32; 3];
        for (k, &(from, d, s, g)) in steps.iter().enumerate() {
            let a = if k == 0 { t0 } else { from.max(t0) };
            let b = steps.get(k + 1).map_or(t1, |n| n.0.min(t1));
            if b <= a {
                continue;
            }
            let base = wind_at(d, s, 0.0, 0.0);
            // ∫ (1 + 0.4 g sin(2π 0.07 τ)) dτ = τ − 0.4 g cos(2π 0.07 τ) / (2π 0.07).
            let prim = |tau: f64| {
                let phase = tau * 0.07;
                let frac = phase - dmath::floor_f64(phase);
                tau - 0.4 * f64::from(g) * dmath::cos_f64(std::f64::consts::TAU * frac) / (std::f64::consts::TAU * 0.07)
            };
            let span = (prim(b) - prim(a)) as f32;
            for i in 0..3 {
                out[i] += base[i] * span;
            }
        }
        out
    }

    /// The drift from world time `t0` to `t1` (metres) and the velocity at `t1` (m/s) of
    /// something born at rest at `t0` that lags the wind with the time constant `lag` (seconds,
    /// above 0): the linear lag `dv/dt = (u(t) − v) / lag` (EFFECTUS.md, "Wind, as numbers",
    /// "The drift of a thing that falls"; W2). In closed form, change by change and through the
    /// gust envelope: with `λ = 1 / lag`, the velocity is `v(t1) = λ ∫ u(s) e^(λ (s − t1)) ds` and
    /// the drift `∫ u(s) (1 − e^(λ (s − t1))) ds`, both over `[t0, t1]`. On a change's span
    /// `[a, b]` the wind is `B (1 + c sin(ω s))` (`B` its base, `c = 0.4 × gust`, `ω = 2π × 0.07`:
    /// [`wind_at`]), so the span's share of the exponential integral is `B (E + c S)` with
    /// `E = lag (e^(λ (b − t1)) − e^(λ (a − t1)))` and
    /// `S = [e^(λ (s − t1)) (λ sin(ω s) − ω cos(ω s)) / (λ² + ω²)]` from `a` to `b`. In a steady
    /// wind `u` with no gust the drift after `a` seconds is `u (a − lag (1 − e^(−a / lag)))`.
    pub fn lagged(&self, t0: f64, t1: f64, lag: f32) -> ([f32; 3], [f32; 3]) {
        let steps = self.changes();
        if steps.is_empty() || t1 <= t0 {
            return ([0.0; 3], [0.0; 3]);
        }
        let tau = f64::from(lag);
        let lambda = 1.0 / tau;
        let omega = std::f64::consts::TAU * 0.07;
        // sin and cos of ω s, from the fraction of the period (as `wind_at` takes it), so a large
        // world time loses nothing.
        let sc = |s: f64| {
            let phase = s * 0.07;
            let x = std::f64::consts::TAU * (phase - dmath::floor_f64(phase));
            (dmath::sin_f64(x), dmath::cos_f64(x))
        };
        let prim = |s: f64, g: f64| {
            let (_, cs) = sc(s);
            s - 0.4 * g * cs / omega
        };
        let mut drift = [0.0f32; 3];
        let mut vel = [0.0f32; 3];
        for (k, &(from, d, s, g)) in steps.iter().enumerate() {
            let a = if k == 0 { t0 } else { from.max(t0) };
            let b = steps.get(k + 1).map_or(t1, |n| n.0.min(t1));
            if b <= a {
                continue;
            }
            let base = wind_at(d, s, 0.0, 0.0);
            let c = 0.4 * f64::from(g);
            let (ea, eb) = (dmath::exp_f64(lambda * (a - t1)), dmath::exp_f64(lambda * (b - t1)));
            let e = tau * (eb - ea);
            let (sa, ca) = sc(a);
            let (sb, cb) = sc(b);
            let sine = (eb * (lambda * sb - omega * cb) - ea * (lambda * sa - omega * ca)) / (lambda * lambda + omega * omega);
            let held = e + c * sine;
            let span = prim(b, f64::from(g)) - prim(a, f64::from(g));
            let (dk, vk) = ((span - held) as f32, (lambda * held) as f32);
            for i in 0..3 {
                drift[i] += base[i] * dk;
                vel[i] += base[i] * vk;
            }
        }
        (drift, vel)
    }
}

/// An instance's seed from its entity, its start time and `params.seed`.
pub fn seed_of(entity: u64, start: f64, param_seed: u32) -> u32 {
    let s = start.to_bits();
    hash3(hash3(entity as u32, (entity >> 32) as u32, param_seed), s as u32, (s >> 32) as u32)
}

/// What the caller decided for one emitter this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterPlan {
    /// Fraction of its particles drawn (budget, LOD and fill thinning): a particle is drawn when
    /// its rank is below it ([`crate::rarus::rank`]: fixed for its life, so the same ones stay,
    /// and monotone: one dropped at a lesser keep stays dropped at a greater).
    pub keep: f32,
    /// Size multiplier for the survivors (keeps a thinned effect's weight).
    pub size_boost: f32,
    /// Written into every particle.
    pub material: u16,
    /// The edge's fade ([`crate::rarus::weight`]): a drawn particle's alpha is scaled by
    /// `(fade_top - rank) / fade_band`, at most one. Infinite (the default): no fade.
    pub fade_top: f32,
    pub fade_band: f32,
}

impl Default for EmitterPlan {
    fn default() -> Self {
        EmitterPlan { keep: 1.0, size_boost: 1.0, material: 0, fade_top: f32::INFINITY, fade_band: 0.0 }
    }
}

/// Counts of one evaluation (added to).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvalStats {
    /// Alive at `t` (before thinning).
    pub live: u32,
    /// Written to the output.
    pub drawn: u32,
    /// Left out by the plan's keep fraction.
    pub thinned: u32,
    /// Dead on a collision surface (`collide.mode: kill`).
    pub killed: u32,
    /// Alive but not written: the output was full.
    pub dropped: u32,
    /// Particle indices looked at.
    pub visited: u64,
    /// The work done, in units of one plain particle's evaluation (see [`work_per_particle`]):
    /// every index looked at, each position computed (noise costs more), each bisection step of
    /// `stick`. Evaluation stops when it reaches the caller's budget.
    pub work: u64,
    /// Drawn, then left out by the caller: every one of the instance's particles was out of
    /// view (live = drawn + thinned + killed + dropped + offscreen).
    pub offscreen: u32,
}

// Hash fields of a particle (each its own stream).
const F_LIFE: u32 = 1;
const F_KEEP: u32 = 2;
const F_S1: u32 = 3;
const F_S2: u32 = 4;
const F_S3: u32 = 5;
const F_D1: u32 = 6;
const F_D2: u32 = 7;
const F_SPEED: u32 = 8;
const F_SIZE: u32 = 9;
const F_ROT: u32 = 10;
const F_SPIN: u32 = 11;
const F_FRAME: u32 = 12;
const F_JITTER: u32 = 13;
const F_ORBIT: u32 = 14;
const F_PLANE: u32 = 15;
// A beam's: its shape, each midpoint's two sideways numbers, each branch's start, turn and length.
const F_SHAPE: u32 = 16;
const F_BRANCH: u32 = 17;
const F_ROUGH: u32 = 18;

/// Unit vectors at 4096 angles around the circle (random angles need no more precision), built
/// once with `dmath`.
fn circle() -> &'static [[f32; 2]] {
    static TABLE: OnceLock<Vec<[f32; 2]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..4096)
            .map(|i| {
                let (s, c) = dmath::sin_cos(i as f32 * (std::f32::consts::TAU / 4096.0));
                [c, s]
            })
            .collect()
    })
}

/// The unit vector at angle `u` turns (`u` in 0..1).
#[inline]
fn around(u: f32) -> [f32; 2] {
    circle()[((u * 4096.0) as usize) & 4095]
}

/// A uniformly random direction on the cap within `cos_max` of +Y.
#[inline]
fn cap(u1: f32, u2: f32, cos_max: f32) -> [f32; 3] {
    let c = 1.0 - u1 * (1.0 - cos_max);
    let s = (1.0 - c * c).max(0.0).sqrt();
    let [x, z] = around(u2);
    [x * s, c, z * s]
}

/// `v` without its part along the unit vector `n`.
#[inline]
fn in_plane(v: [f32; 3], n: [f32; 3]) -> [f32; 3] {
    let d = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
    [v[0] - n[0] * d, v[1] - n[1] * d, v[2] - n[2] * d]
}

/// `v` turned by the angle whose sine and cosine are `s`, `c` about the unit axis `k`
/// (Rodrigues).
#[inline]
fn turn(v: [f32; 3], k: [f32; 3], s: f32, c: f32) -> [f32; 3] {
    let kv = cross(k, v);
    let d = (k[0] * v[0] + k[1] * v[1] + k[2] * v[2]) * (1.0 - c);
    [v[0] * c + kv[0] * s + k[0] * d, v[1] * c + kv[1] * s + k[1] * d, v[2] * c + kv[2] * s + k[2] * d]
}

/// An orthonormal basis `(t, d, b)` around the unit vector `d`.
fn basis(d: [f32; 3]) -> [[f32; 3]; 3] {
    let helper = if d[1].abs() < 0.99 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let t = normalize(cross(helper, d));
    [t, d, cross(d, t)]
}

/// `v` (relative to +Y) turned so +Y maps onto `basis[1]`.
#[inline]
fn align(v: [f32; 3], basis: &[[f32; 3]; 3]) -> [f32; 3] {
    let [t, d, b] = basis;
    [t[0] * v[0] + d[0] * v[1] + b[0] * v[2], t[1] * v[0] + d[1] * v[1] + b[1] * v[2], t[2] * v[0] + d[2] * v[1] + b[2] * v[2]]
}

#[inline]
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Where a particle spawns (local, unscaled) from three uniform numbers.
fn spawn(shape: &Shape, u1: f32, u2: f32, u3: f32) -> [f32; 3] {
    match *shape {
        Shape::Point => [0.0; 3],
        Shape::Sphere { radius, surface } => {
            let d = cap(u1, u2, -1.0);
            let r = if surface { radius } else { radius * dmath::pow(u3, 1.0 / 3.0) };
            [d[0] * r, d[1] * r, d[2] * r]
        }
        Shape::Box { size } => [(u1 - 0.5) * size[0], (u2 - 0.5) * size[1], (u3 - 0.5) * size[2]],
        Shape::Disc { radius } | Shape::Cone { radius, .. } => {
            let r = radius * u1.sqrt();
            let [x, z] = around(u2);
            [x * r, 0.0, z * r]
        }
        Shape::Line { length } => [(u1 - 0.5) * length, 0.0, 0.0],
    }
}

/// Displacement and velocity after `a` seconds from `v0` under gravity `g` and linear drag `k`.
#[inline]
fn ballistic(v0: [f32; 3], g: [f32; 3], k: f32, a: f32) -> ([f32; 3], [f32; 3]) {
    // d = v0·S1 + g·S2 and v = v0·e^(−x) + g·S1 with x = k·a, S1 = (1 − e^(−x))/k and
    // S2 = (a − S1)/k; for small x their series (the direct forms cancel catastrophically).
    let x = k * a;
    let (e, s1, s2) = if x < 0.1 {
        let s1 = a * (1.0 - x * (0.5 - x * (1.0 / 6.0 - x * (1.0 / 24.0))));
        let s2 = a * a * (0.5 - x * (1.0 / 6.0 - x * (1.0 / 24.0 - x * (1.0 / 120.0))));
        (1.0 - k * s1, s1, s2)
    } else {
        let e = crate::noise::exp_neg(x);
        let s1 = (1.0 - e) / k;
        (e, s1, (a - s1) / k)
    };
    let d = std::array::from_fn(|i| v0[i] * s1 + g[i] * s2);
    let v = std::array::from_fn(|i| v0[i] * e + g[i] * s1);
    (d, v)
}

/// What evaluation needs of an emitter beyond its data, worked out once per call.
struct Prep {
    rate: f32,
    cos_spread: f32,
    /// Around the emitter's direction (+Y when radial).
    basis: [[f32; 3]; 3],
    tint: [f32; 3],
    gravity: [f32; 3],
    /// The emitter's local Z in the world: the plane variant's normal (and its orbit axis).
    zw: [f32; 3],
    /// The axis particles orbit about (local Y; local Z in the plane variant).
    axis: [f32; 3],
    /// How much of the world's wind the emitter's particles drift with (0: none).
    wind: f32,
    /// Dead particles that touched the surface (kill) count here.
    stick_iters: u32,
    /// Stop once `stats.work` reaches this (the caller's work budget).
    cap: u64,
}

/// Work units, about 10-20 ns each on the reference laptop's CPU (`eval_cost_by_kind`, release):
/// an index looked at; one position (the ballistic part); the curl noise on top of a position;
/// finishing a drawn particle (curves, flipbook, output). A plain drawn particle costs 11, one
/// with noise 26, with `stick` 29, with both 179 (measured about 1 : 2.4 : 2.7 : 12-16).
pub const W_VISIT: u64 = 1;
pub const W_POSITION: u64 = 2;
pub const W_NOISE: u64 = 15;
pub const W_FINISH: u64 = 8;
/// Bisection steps `collide: stick` takes to find the first touch.
pub const STICK_ITERS: u32 = 8;

/// The work one drawn particle of `e` costs (for budgets: expected particles × this).
pub fn work_per_particle(e: &Emitter) -> f32 {
    let at = (W_POSITION + e.noise.map_or(0, |n| if n.centred { 2 * W_NOISE } else { W_NOISE })) as f32;
    let stick = matches!(e.collide, Some(Collide { mode: CollideMode::Stick, .. }));
    (W_VISIT + W_FINISH) as f32 + at * if stick { (STICK_ITERS + 2) as f32 } else { 1.0 }
}

/// Evaluates `inst` at world time `t`, appending its particles to `out` (at most `limit` in
/// total in `out`). `plans` has one entry per emitter (missing ones: defaults).
///
/// `max_work` bounds the work: evaluation stops once `stats.work` reaches it (mid-emitter
/// included), so no effect, however dense, can stall a frame.
pub fn evaluate(inst: &Instance, t: f64, plans: &[EmitterPlan], limit: usize, max_work: u64, out: &mut Vec<Particle>, stats: &mut EvalStats) {
    let tint = inst.params.tint.map(srgb_to_linear);
    for (k, e) in inst.effect.emitters.iter().enumerate() {
        let plan = plans.get(k).copied().unwrap_or_default();
        let cos_spread = match e.shape {
            Shape::Cone { angle_deg, .. } => dmath::cos(angle_deg.to_radians()),
            _ => dmath::cos(e.spread_deg.to_radians()),
        };
        let along = match e.direction {
            Direction::Along(d) => d,
            Direction::Radial | Direction::Inward => [0.0, 1.0, 0.0],
        };
        let zw = inst.placement.rotate([0.0, 0.0, 1.0]);
        let flat = |v: [f32; 3]| if e.plane { in_plane(v, zw) } else { v };
        let wind = e.wind;
        let axis = if e.plane { zw } else { inst.placement.rotate([0.0, 1.0, 0.0]) };
        let prep = Prep { rate: e.rate * inst.params.rate, cos_spread, basis: basis(along), tint, gravity: flat(e.gravity), zw, axis, wind, stick_iters: STICK_ITERS, cap: max_work };
        if stats.work >= max_work || out.len() >= limit {
            return;
        }
        emitter(inst, k, e, &prep, &plan, t, limit, out, stats);
    }
}

/// What seeds emitter `k`'s particles: its name (with how many before it share the name), so an
/// emitter that comes or goes as an argument moves (a fire's sheets from radius 0.4 m, its
/// tongues gone past 1 m) reshuffles none of the others; an emitter with no name is seeded by its
/// index.
fn emitter_key(effect: &Effect, k: usize) -> u32 {
    let e = &effect.emitters[k];
    if e.name.is_empty() {
        return k as u32;
    }
    let mut h = specula_core::hash::StableHasher::with_seed(0xE1A7);
    h.write_str(&e.name);
    h.write_u32(effect.emitters[..k].iter().filter(|o| o.name == e.name).count() as u32);
    let v = h.finish();
    (v ^ (v >> 32)) as u32
}

#[allow(clippy::too_many_arguments)]
fn emitter(inst: &Instance, k: usize, e: &Emitter, prep: &Prep, plan: &EmitterPlan, t: f64, limit: usize, out: &mut Vec<Particle>, stats: &mut EvalStats) {
    let em_start = inst.start + e.delay as f64;
    let local = t - em_start;
    if local < 0.0 {
        return;
    }
    let lmax = e.lifetime[1] as f64;
    let stream_seed = hash3(inst.seed, emitter_key(inst.effect, k), 0xE1A7_0000);
    // Thinned emitters visit only the indices that can rank below their keep (multiples of a
    // power of two: `rarus::stride`, at most twice what is kept), each kept by its rank: the work
    // follows what is drawn, not what would live, and the set kept is nested as the keep falls.
    if plan.keep <= 0.0 {
        return;
    }
    // A beam's strokes are never skipped (a thinned one is drawn lighter: `stroke`).
    let stride = if plan.keep >= 1.0 || e.beam.is_some() { 1u64 } else { crate::rarus::stride(plan.keep) };
    // Indices the stride steps over are never looked at: each one visited stands for `stride`,
    // so the live it finds are counted `stride` times, the extra as thinned (review 1, finding 7:
    // an agent read "thinned 0" while three quarters were).
    let live_before = stats.live;
    let counted = |stats: &mut EvalStats| {
        let extra = (stats.live - live_before) * (stride as u32 - 1);
        stats.live += extra;
        stats.thinned += extra;
    };
    if prep.rate > 0.0 {
        let rate = prep.rate as f64;
        let end = e.duration.map_or(f64::INFINITY, |d| d as f64);
        let from = (local - lmax).max(0.0);
        let to = local.min(end);
        if to >= from {
            let first = (dmath::floor_f64(from * rate) - 1.0).max(0.0) as u64;
            let first = first.div_ceil(stride) * stride;
            let last = dmath::floor_f64(to * rate).max(0.0) as u64;
            for i in (first..=last).step_by(stride as usize) {
                if stats.work >= prep.cap || out.len() >= limit {
                    counted(stats);
                    return;
                }
                let id = hash3(stream_seed, i as u32, (i >> 32) as u32);
                let birth = (i as f64 + unit(id, F_JITTER, 0) as f64) / rate;
                if birth > to || birth >= end {
                    continue;
                }
                match &e.beam {
                    None => particle(inst, e, prep, plan, id, crate::rarus::rank(i, unit(id, F_KEEP, 0)), em_start, birth, local, t, limit, out, stats),
                    Some(b) => {
                        let path = hash3(hash3(inst.seed ^ PATH_RATE, prep.rate.to_bits(), e.delay.to_bits()), i as u32, (i >> 32) as u32);
                        stroke(inst, e, b, prep, plan, id, path, birth, local, limit, out, stats)
                    }
                }
            }
        }
    }
    for (bi, b) in e.bursts.iter().enumerate() {
        let count = dmath::round(b.count as f32 * inst.params.rate) as u32;
        if count == 0 || local < b.time as f64 {
            continue;
        }
        let (lo, hi) = if b.interval > 0.0 {
            let iv = b.interval as f64;
            let hi = dmath::floor_f64((local - b.time as f64) / iv).max(0.0) as u64;
            let hi = if b.cycles == 0 { hi } else { hi.min(u64::from(b.cycles) - 1) };
            let lo = dmath::ceil_f64((local - lmax - b.time as f64) / iv).max(0.0) as u64;
            (lo, hi)
        } else {
            (0, 0)
        };
        // Cycles × count flattened into one index, so the stride thins across cycles too (a
        // burst of 1 repeating fast is thinned like a rate); aligned to absolute indices, so the
        // kept subset is stable as old cycles die.
        let n = u64::from(count);
        let first = (lo * n).div_ceil(stride) * stride;
        let end = (hi + 1) * n;
        let mut cycle = u64::MAX;
        let (mut fired, mut cycle_seed, mut alive) = (0.0f64, 0u32, false);
        for idx in (first..end).step_by(stride as usize) {
            if stats.work >= prep.cap || out.len() >= limit {
                counted(stats);
                return;
            }
            let (c, j) = (idx / n, (idx % n) as u32);
            if c != cycle {
                cycle = c;
                fired = b.time as f64 + c as f64 * b.interval as f64;
                alive = fired <= local && local - fired < lmax;
                cycle_seed = hash3(stream_seed, 0xB000 + bi as u32, c as u32);
            }
            if !alive {
                continue;
            }
            let id = hash3(cycle_seed, j, 0x0B57);
            match &e.beam {
                None => particle(inst, e, prep, plan, id, crate::rarus::rank(idx, unit(id, F_KEEP, 0)), em_start, fired, local, t, limit, out, stats),
                Some(beam) => {
                    let path = hash3(hash3(hash3(inst.seed ^ PATH_BURST, (b.time + e.delay).to_bits(), b.interval.to_bits()), bi as u32, c as u32), j, 0x0B57);
                    stroke(inst, e, beam, prep, plan, id, path, fired, local, limit, out, stats)
                }
            }
        }
    }
    counted(stats);
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn particle(
    inst: &Instance,
    e: &Emitter,
    prep: &Prep,
    plan: &EmitterPlan,
    id: u32,
    rank: f32,
    em_start: f64,
    birth: f64,
    local: f64,
    t: f64,
    limit: usize,
    out: &mut Vec<Particle>,
    stats: &mut EvalStats,
) {
    stats.visited += 1;
    stats.work += W_VISIT;
    let age = (local - birth) as f32;
    let life = e.lifetime[0] + (e.lifetime[1] - e.lifetime[0]) * unit(id, F_LIFE, 0);
    if !(0.0..life).contains(&age) {
        return;
    }
    stats.live += 1;
    if rank >= plan.keep {
        stats.thinned += 1;
        return;
    }
    // Full output: counted, never computed (a dropped particle costs a visit, not a position).
    if out.len() >= limit {
        stats.dropped += 1;
        return;
    }
    let at_cost = W_POSITION + e.noise.map_or(0, |n| if n.centred { 2 * W_NOISE } else { W_NOISE });
    stats.work += at_cost + W_FINISH;
    let u = age / life;
    let pl = &inst.placement;
    let scale = pl.scale;
    let mut off = spawn(&e.shape, unit(id, F_S1, 0), unit(id, F_S2, 0), unit(id, F_S3, 0));
    if e.plane {
        off[2] = 0.0;
    }
    let mut dir = match e.direction {
        Direction::Along(_) => align(cap(unit(id, F_D1, 0), unit(id, F_D2, 0), prep.cos_spread), &prep.basis),
        Direction::Radial | Direction::Inward => {
            let l = (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt();
            let out = if l > 1e-6 { [off[0] / l, off[1] / l, off[2] / l] } else { cap(unit(id, F_D1, 0), unit(id, F_D2, 0), -1.0) };
            if e.direction == Direction::Inward {
                out.map(|v| -v)
            } else {
                out
            }
        }
    };
    if e.plane {
        // In the plane, at the same speed (a direction straight out of it: a random one in it).
        let l = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
        dir = if l > 1e-4 {
            [dir[0] / l, dir[1] / l, 0.0]
        } else {
            let [x, y] = around(unit(id, F_PLANE, 0));
            [x, y, 0.0]
        };
    }
    let speed = (e.speed[0] + (e.speed[1] - e.speed[0]) * unit(id, F_SPEED, 0)) * inst.params.speed * scale;
    let off_w = pl.rotate([off[0] * scale, off[1] * scale, off[2] * scale]);
    let dir_w = pl.rotate(dir);
    let mut v0 = [dir_w[0] * speed, dir_w[1] * speed, dir_w[2] * speed];
    let birth_abs = em_start + birth;
    let origin = match (e.space, inst.track) {
        (Space::World, Some(track)) => {
            if e.inherit_velocity > 0.0 {
                let v = track.velocity(birth_abs, t, pl.position);
                for i in 0..3 {
                    v0[i] += v[i] * e.inherit_velocity;
                }
            }
            track.at(birth_abs, t, pl.position)
        }
        _ => pl.position,
    };
    let omega = if e.orbit_deg != [0.0, 0.0] { (e.orbit_deg[0] + (e.orbit_deg[1] - e.orbit_deg[0]) * unit(id, F_ORBIT, 0)).to_radians() } else { 0.0 };
    let at = |a: f32| -> ([f32; 3], [f32; 3]) {
        let (d, mut v) = ballistic(v0, prep.gravity, e.drag, a);
        let mut rel = [off_w[0] + d[0], off_w[1] + d[1], off_w[2] + d[2]];
        if omega != 0.0 {
            // The ballistic position turned by ω·age about the axis through the emitter; the
            // velocity turned with it, plus ω × r.
            let (s, c) = dmath::sin_cos(omega * a);
            rel = turn(rel, prep.axis, s, c);
            let w = cross(prep.axis, rel);
            let vt = turn(v, prep.axis, s, c);
            v = [vt[0] + w[0] * omega, vt[1] + w[1] * omega, vt[2] + w[2] * omega];
        }
        let mut p = [origin[0] + rel[0], origin[1] + rel[1], origin[2] + rel[2]];
        if let Some(n) = &e.noise {
            // Local emitters' field moves with them; world ones' stays in the world.
            let q = if e.space == Space::Local { rel } else { p };
            let phase = (birth + f64::from(a)) * f64::from(n.speed);
            let mut c = curl([q[0] * n.frequency, q[1] * n.frequency, q[2] * n.frequency], phase, inst.seed);
            if n.centred {
                // The field on the emitter's axis at this height, taken away (the plume stays upright).
                let o = if e.space == Space::Local { [0.0; 3] } else { inst.placement.position };
                let axis = curl([o[0] * n.frequency, q[1] * n.frequency, o[2] * n.frequency], phase, inst.seed);
                c = [c[0] - axis[0], c[1] - axis[1], c[2] - axis[2]];
            }
            let c = if e.plane { in_plane(c, prep.zw) } else { c };
            let s = n.strength * a * scale;
            p = [p[0] + c[0] * s, p[1] + c[1] * s, p[2] + c[2] * s];
        }
        if prep.wind > 0.0 {
            // The wind integrated over the particle's own age (closed form, change by change: a
            // change moves it only from when it changed), × the emitter's factor; in the plane
            // variant, in its plane.
            let born = em_start + birth;
            let flat = |w: [f32; 3]| if e.plane { in_plane(w, prep.zw) } else { w };
            // With a lag (W2) the particle is born at rest and lags the wind (linear lag, closed
            // form); with none it is carried at once, exactly as before.
            let (d, w) = if e.wind_lag > 0.0 {
                let (d, w) = inst.wind.lagged(born, born + f64::from(a), e.wind_lag);
                (flat(d), flat(w))
            } else {
                (flat(inst.wind.drift(born, born + f64::from(a))), flat(inst.wind.at(born + f64::from(a))))
            };
            let k = prep.wind;
            p = [p[0] + d[0] * k, p[1] + d[1] * k, p[2] + d[2] * k];
            v = [v[0] + w[0] * k, v[1] + w[1] * k, v[2] + w[2] * k];
        }
        if e.plane {
            let z = prep.zw;
            p = [p[0] + z[0] * PLANE_LIFT, p[1] + z[1] * PLANE_LIFT, p[2] + z[2] * PLANE_LIFT];
        }
        (p, v)
    };
    let (mut p, mut vel) = at(age);
    if let Some(col) = &e.collide {
        let surface = |p: [f32; 3]| -> Option<f32> {
            match col.surface {
                Surface::Plane(h) => Some(origin[1] + h * scale),
                Surface::Ground => inst.ground.and_then(|g| g.height(p[0], p[2], p[1] + 0.5)),
            }
        };
        if let Some(s) = surface(p) {
            let floor = s + col.radius;
            if p[1] < floor {
                match col.mode {
                    CollideMode::Kill => {
                        stats.killed += 1;
                        return;
                    }
                    CollideMode::Slide => {
                        p[1] = floor;
                        vel[1] = vel[1].max(0.0);
                    }
                    CollideMode::Stick => {
                        // The first touch, by bisection on the age (below the surface at `age`).
                        let (mut lo, mut hi) = (0.0f32, age);
                        stats.work += at_cost * u64::from(prep.stick_iters + 1);
                        for _ in 0..prep.stick_iters {
                            let mid = 0.5 * (lo + hi);
                            let (q, _) = at(mid);
                            if surface(q).is_some_and(|s| q[1] < s + col.radius) {
                                hi = mid;
                            } else {
                                lo = mid;
                            }
                        }
                        p = at(lo).0;
                        p[1] = p[1].max(floor);
                        vel = [0.0; 3];
                    }
                }
            }
        }
    }
    let size = e.size.eval(u) * (e.size_random[0] + (e.size_random[1] - e.size_random[0]) * unit(id, F_SIZE, 0)) * inst.params.size * scale * plan.size_boost;
    let c = e.color.eval(u);
    let glow = e.emissive * inst.params.intensity;
    let alpha = (e.alpha.eval(u) * inst.params.alpha).clamp(0.0, 1.0) * crate::rarus::weight(rank, plan.fade_top, plan.fade_band);
    let rot0 = e.rotation_deg[0] + (e.rotation_deg[1] - e.rotation_deg[0]) * unit(id, F_ROT, 0);
    let spin = e.spin_deg[0] + (e.spin_deg[1] - e.spin_deg[0]) * unit(id, F_SPIN, 0);
    let frame = match &e.flipbook {
        None => 0,
        Some(fb) => {
            let n = fb.frames.max(1);
            let f = if fb.over_life {
                ((u * n as f32) as u32).min(n - 1)
            } else {
                let start = if fb.random_start { unit(id, F_FRAME, 0) * n as f32 } else { 0.0 };
                (dmath::floor(age * fb.fps + start).max(0.0) as u32) % n
            };
            f as u16
        }
    };
    let stretch = if e.stretch > 0.0 { [vel[0] * e.stretch, vel[1] * e.stretch, vel[2] * e.stretch] } else { [0.0; 3] };
    out.push(Particle {
        position: p,
        size,
        color: [c[0] * prep.tint[0] * glow, c[1] * prep.tint[1] * glow, c[2] * prep.tint[2] * glow, alpha],
        rotation: (rot0 + spin * age).to_radians(),
        stretch,
        additive: e.additive,
        material: plan.material,
        frame,
        id,
        rank,
        facing: match e.facing {
            Facing::Camera => [0.0; 3],
            Facing::Up => pl.rotate([0.0, 1.0, 0.0]),
            Facing::Plane => prep.zw,
        },
        capsule: false,
    });
    stats.drawn += 1;
}

/// Where an instance's beams run: from the emitter to its target, or `length` (scaled) along
/// its direction.
pub fn beam_ends(inst: &Instance, e: &Emitter, b: &Beam) -> ([f32; 3], [f32; 3]) {
    let a = inst.placement.position;
    let end = match inst.target {
        Some(t) => t,
        None => {
            let d = match e.direction {
                Direction::Along(d) => inst.placement.rotate(d),
                _ => inst.placement.rotate([0.0, 1.0, 0.0]),
            };
            let l = b.length * inst.placement.scale;
            [a[0] + d[0] * l, a[1] + d[1] * l, a[2] + d[2] * l]
        }
    };
    (a, end)
}

/// The points of a path from `a` to `b` cut into `n` segments (`out[0..=n]`), each midpoint
/// displaced sideways by up to `jag` × the span it splits along `p1` and `p2` (seeded midpoint
/// displacement: the same seed, the same path). The ends stay where they are.
#[allow(clippy::too_many_arguments)]
fn displace(a: [f32; 3], b: [f32; 3], n: usize, jag: f32, p1: [f32; 3], p2: [f32; 3], seed: u32, out: &mut [[f32; 3]; 65]) {
    out[0] = a;
    out[n] = b;
    let len = ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1]) + (b[2] - a[2]) * (b[2] - a[2])).sqrt();
    // Spans to split (an explicit stack: one entry per level and side, at most 2 × log2(64)).
    let mut stack = [(0usize, 0usize); 16];
    let mut top = 1;
    stack[0] = (0, n);
    while top > 0 {
        top -= 1;
        let (lo, hi) = stack[top];
        if hi - lo < 2 {
            continue;
        }
        let mid = (lo + hi) / 2;
        let f = (mid - lo) as f32 / (hi - lo) as f32;
        let span = jag * len * (hi - lo) as f32 / n as f32;
        let r1 = (unit(seed, mid as u32, F_SHAPE) - 0.5) * span;
        let r2 = (unit(seed, mid as u32 + 64, F_SHAPE) - 0.5) * span;
        let (pa, pb) = (out[lo], out[hi]);
        out[mid] = std::array::from_fn(|k| pa[k] + (pb[k] - pa[k]) * f + p1[k] * r1 + p2[k] * r2);
        stack[top] = (lo, mid);
        stack[top + 1] = (mid, hi);
        top += 2;
    }
}

/// Fine jitter: every interior point of `path` moved sideways (along `p1` and `p2`) by up to
/// `amount` metres either way, seeded; the ends stay where they are (a bolt always lands).
fn roughen(path: &mut [[f32; 3]], amount: f32, p1: [f32; 3], p2: [f32; 3], seed: u32) {
    if amount <= 0.0 || path.len() < 3 {
        return;
    }
    let last = path.len() - 1;
    for (i, p) in path.iter_mut().enumerate().take(last).skip(1) {
        let r1 = (unit(seed, i as u32, F_ROUGH) - 0.5) * 2.0 * amount;
        let r2 = (unit(seed, i as u32 + 64, F_ROUGH) - 0.5) * 2.0 * amount;
        *p = std::array::from_fn(|k| p[k] + p1[k] * r1 + p2[k] * r2);
    }
}

/// The two sideways directions of a path along the unit `dir`; in the plane variant only the
/// one in the plane whose normal is `zw`.
fn sideways(dir: [f32; 3], plane: bool, zw: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    if plane {
        let p = cross(zw, dir);
        let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        (if l > 1e-6 { p.map(|v| v / l) } else { [0.0; 3] }, [0.0; 3])
    } else {
        let [t, _, b] = basis(dir);
        (t, b)
    }
}

/// The seeds of beams' paths: the instance's, the schedule (rate and delay; or a burst's time
/// and interval) and the stroke's place in it (its birth number; or its burst, cycle and place
/// in the burst), never its emitter's, so beam emitters born on the same schedule with the same
/// `segments`, `jag` and `reshape` take the same path: a glow under its bolt.
const PATH_RATE: u32 = 0x9A7B_0001;
const PATH_BURST: u32 = 0x9A7B_0002;

/// One beam stroke born at `birth`: its main path and branches (shaped from `path_seed`), one
/// capsule per segment at the segment's middle, stretched along it (the quad is the segment
/// plus a width, so joints are covered). Thinned as a whole stroke.
#[allow(clippy::too_many_arguments)]
fn stroke(inst: &Instance, e: &Emitter, b: &Beam, prep: &Prep, plan: &EmitterPlan, id: u32, path_seed: u32, birth: f64, local: f64, limit: usize, out: &mut Vec<Particle>, stats: &mut EvalStats) {
    stats.visited += 1;
    stats.work += W_VISIT;
    let age = (local - birth) as f32;
    let life = e.lifetime[0] + (e.lifetime[1] - e.lifetime[0]) * unit(id, F_LIFE, 0);
    if !(0.0..life).contains(&age) {
        return;
    }
    let n = b.particles();
    stats.live += n;
    // Thinned past the keep fraction, a stroke loses its branches and every other segment of its
    // main path, never the path itself: a beam on screen never vanishes for the budget (review 1,
    // finding 8).
    let thin = unit(id, F_KEEP, 0) >= plan.keep;
    let u = age / life;
    let scale = inst.placement.scale;
    let width = e.size.eval(u) * (e.size_random[0] + (e.size_random[1] - e.size_random[0]) * unit(id, F_SIZE, 0)) * inst.params.size * scale * plan.size_boost;
    let c = e.color.eval(u);
    let glow = e.emissive * inst.params.intensity;
    let color = [c[0] * prep.tint[0] * glow, c[1] * prep.tint[1] * glow, c[2] * prep.tint[2] * glow, (e.alpha.eval(u) * inst.params.alpha).clamp(0.0, 1.0)];
    // A new shape `reshape` times a second of the stroke's age.
    let k = if b.reshape > 0.0 { dmath::floor(age * b.reshape) as u32 } else { 0 };
    let shape = hash3(path_seed, k, 0x5EA7);
    let (a, end) = beam_ends(inst, e, b);
    let axis = [end[0] - a[0], end[1] - a[1], end[2] - a[2]];
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let dir = if len > 1e-6 { axis.map(|v| v / len) } else { inst.placement.rotate([0.0, 1.0, 0.0]) };
    let (p1, p2) = sideways(dir, e.plane, prep.zw);
    let lift = if e.plane { prep.zw.map(|z| z * PLANE_LIFT) } else { [0.0; 3] };
    let before = out.len();
    // Width and brightness along a path (`s`: 0 at its root, 1 at its end): from `w0` and `g0`
    // to `w0 × wt` and `g0 × gt`, linearly (defaults: even).
    let emit = |path: &[[f32; 3]], w0: f32, wt: f32, g0: f32, gt: f32, tag: u32, out: &mut Vec<Particle>, stats: &mut EvalStats| -> bool {
        let m = path.len() - 1;
        for i in 0..m {
            if out.len() >= limit || stats.work >= prep.cap {
                return false;
            }
            stats.work += W_POSITION + W_FINISH;
            let (p, q) = (path[i], path[i + 1]);
            let s = (i as f32 + 0.5) / m as f32;
            let (w, g) = if wt == 1.0 && g0 == 1.0 && gt == 1.0 { (w0, 1.0) } else { (w0 * (1.0 + (wt - 1.0) * s), g0 * (1.0 + (gt - 1.0) * s)) };
            out.push(Particle {
                position: std::array::from_fn(|j| 0.5 * (p[j] + q[j]) + lift[j]),
                size: w,
                color: if g == 1.0 { color } else { [color[0] * g, color[1] * g, color[2] * g, color[3]] },
                rotation: 0.0,
                stretch: std::array::from_fn(|j| q[j] - p[j]),
                additive: e.additive,
                material: plan.material,
                frame: 0,
                id: hash3(id, tag, i as u32),
                rank: unit(id, F_KEEP, 0),
                facing: [0.0; 3],
                capsule: true,
            });
            stats.drawn += 1;
        }
        true
    };
    let segs = b.segments as usize;
    let mut main = [[0.0f32; 3]; 65];
    displace(a, end, segs, b.jag, p1, p2, shape, &mut main);
    roughen(&mut main[..=segs], len / segs as f32 * b.roughness, p1, p2, hash3(shape, 0, F_ROUGH));
    let mut whole = if thin {
        // Every other point: half the segments, the same ends.
        let mut half = [[0.0f32; 3]; 33];
        let hs = segs.div_ceil(2);
        for (i, p) in half.iter_mut().enumerate().take(hs + 1) {
            *p = main[(2 * i).min(segs)];
        }
        let drawn = hs as u32;
        stats.thinned += n - drawn;
        emit(&half[..=hs], width, b.taper, 1.0, b.brightness_end, 0, out, stats)
    } else {
        emit(&main[..=segs], width, b.taper, 1.0, b.brightness_end, 0, out, stats)
    };
    let bs = b.branch_segments() as usize;
    let mut path = [[0.0f32; 3]; 65];
    for j in 0..b.branches {
        if !whole || thin {
            break;
        }
        // From a point of the middle half of the main path (or, with `branch_from`, one of as many
        // even stretches of that range as there are branches), turned 20° to 50° off it towards a
        // random side, half to all of `branch_length` × the main path long.
        let h = hash3(shape, j, F_BRANCH);
        let root = match b.branch_from {
            None => segs / 4 + (h as usize % (segs / 2 + 1)),
            Some([lo, hi]) => {
                let f = lo + (hi - lo) * (j as f32 + unit(h, 4, F_BRANCH)) / b.branches as f32;
                (dmath::round(f * segs as f32) as usize).min(segs)
            }
        };
        let from = main[root];
        // Its width and brightness where it leaves (the trunk's there, tapered).
        let at = root as f32 / segs as f32;
        let root_width = width * (1.0 + (b.taper - 1.0) * at) * b.branch_width;
        let root_glow = (1.0 + (b.brightness_end - 1.0) * at) * b.branch_brightness;
        let (ts, tc) = dmath::sin_cos((20.0 + 30.0 * unit(h, 1, F_BRANCH)).to_radians());
        let (ss, sc) = dmath::sin_cos(unit(h, 2, F_BRANCH) * std::f32::consts::TAU);
        let perp: [f32; 3] = if e.plane { p1.map(|v| if ss >= 0.0 { v } else { -v }) } else { std::array::from_fn(|k| p1[k] * sc + p2[k] * ss) };
        let bdir: [f32; 3] = std::array::from_fn(|k| dir[k] * tc + perp[k] * ts);
        let bl = b.branch_length * len * (0.5 + 0.5 * unit(h, 3, F_BRANCH));
        let to: [f32; 3] = std::array::from_fn(|k| from[k] + bdir[k] * bl);
        let (q1, q2) = sideways(bdir, e.plane, prep.zw);
        displace(from, to, bs, b.jag, q1, q2, hash3(shape, j, F_BRANCH + 1), &mut path);
        roughen(&mut path[..=bs], bl / bs as f32 * b.roughness, q1, q2, hash3(shape, j + 1, F_ROUGH));
        let root_width = if b.branch_width == BRANCH_WIDTH && b.taper == 1.0 { width * BRANCH_WIDTH } else { root_width };
        whole = emit(&path[..=bs], root_width, b.branch_taper, root_glow, b.branch_taper, 1 + j, out, stats);
    }
    if !whole && out.len() >= limit {
        // Alive, not drawn: the output was full.
        stats.dropped += n - (out.len() - before) as u32;
    }
}

/// The world box an instance's particles can be in at `t` (for culling): the emitter (or its
/// track over the longest lifetime) grown by the effect's reach.
pub fn bounds(inst: &Instance, t: f64) -> ([f32; 3], [f32; 3]) {
    let p = inst.placement.position;
    let life = inst.effect.max_lifetime();
    let (lo, hi, thrown) = match (inst.effect.world_space(), inst.track) {
        (true, Some(track)) => {
            let (lo, hi) = track.bounds(t - life as f64, t, p);
            // Inherited velocity throws particles ahead of the track, and stretches them.
            let thrown = inst.effect.emitters.iter().map(|e| e.inherit_velocity * (life + e.stretch)).fold(0.0, f32::max);
            let thrown = if thrown > 0.0 { thrown * track.max_speed(t - life as f64, t, p) } else { 0.0 };
            (lo, hi, thrown)
        }
        _ => (p, p, 0.0),
    };
    let params = &inst.params;
    let mut r = inst.effect.reach() * inst.placement.scale * params.speed.max(1.0) * params.size.max(1.0) + thrown;
    // Wind drift: the strongest wind kept (its gusts at their highest) × the emitter's factor ×
    // the longest age. A lag (`wind_lag`) only lessens it: a lagged velocity is a weighted mean
    // of the wind since birth, the weights summing to less than one.
    let w = inst.wind.changes().iter().map(|&(_, d, s, g)| { let v = wind_at(d, s, 0.0, 0.0); (v[0] * v[0] + v[2] * v[2]).sqrt() * (1.0 + 0.4 * g.abs()) }).fold(0.0, f32::max);
    let drift = inst.effect.emitters.iter().map(|e| e.wind * e.lifetime[1]).fold(0.0, f32::max) * w;
    if drift > 0.0 {
        r += drift;
    }
    let (mut lo, mut hi) = (lo.map(|v| v - r), hi.map(|v| v + r));
    // Beams to a target: the line to it, its sway and branches, and a width each side.
    for e in &inst.effect.emitters {
        let (Some(b), Some(_)) = (&e.beam, inst.target) else { continue };
        let (a, end) = beam_ends(inst, e, b);
        let len = ((end[0] - a[0]) * (end[0] - a[0]) + (end[1] - a[1]) * (end[1] - a[1]) + (end[2] - a[2]) * (end[2] - a[2])).sqrt();
        let width = e.size.max() * e.size_random[1] * params.size.max(1.0) * inst.placement.scale * crate::budget::MAX_SIZE_BOOST;
        let grow = b.sway_per_m() * len * (1.0 + b.branch_length) + b.branch_length * len + width + len / b.segments as f32;
        for k in 0..3 {
            lo[k] = lo[k].min(a[k].min(end[k]) - grow);
            hi[k] = hi[k].max(a[k].max(end[k]) + grow);
        }
    }
    (lo, hi)
}

/// Particles an instance is expected to have alive at `t` (analytic, before thinning), per
/// emitter.
pub fn expected(inst: &Instance, t: f64, out: &mut [f32]) {
    expected_of(inst.effect, &inst.params, inst.start, t, out);
}

/// [`expected`] of an instance of `effect` with `params` started at `start`.
pub fn expected_of(effect: &Effect, params: &Params, start: f64, t: f64, out: &mut [f32]) {
    let age = (t - start) as f32;
    for (k, e) in effect.emitters.iter().enumerate() {
        if let Some(slot) = out.get_mut(k) {
            *slot = e.expected(age) * params.rate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::Json;

    fn effect(text: &str) -> Effect {
        Effect::parse(&Json::parse(text).unwrap()).unwrap()
    }

    fn run(e: &Effect, t: f64, placement: Placement, track: Option<&Track>) -> (Vec<Particle>, EvalStats) {
        let inst = Instance { effect: e, params: Params::default(), seed: seed_of(7, 0.0, 0), start: 0.0, placement, track, ground: None, target: None, wind: Wind::NONE };
        let mut out = Vec::new();
        let mut stats = EvalStats::default();
        evaluate(&inst, t, &[EmitterPlan::default(); 8], usize::MAX, u64::MAX, &mut out, &mut stats);
        (out, stats)
    }

    const FOUNTAIN: &str = r#"{"emitters": [{"rate": 100, "lifetime": [1, 2], "speed": [2, 3], "spread_deg": 30,
        "gravity": [0, -9.8, 0], "drag": 0.5, "noise": {"strength": 0.2}, "size": 0.1}]}"#;

    #[test]
    fn the_same_inputs_give_the_same_particles() {
        let e = effect(FOUNTAIN);
        let (a, sa) = run(&e, 3.25, Placement::at([1.0, 2.0, 3.0]), None);
        let (b, sb) = run(&e, 3.25, Placement::at([1.0, 2.0, 3.0]), None);
        assert_eq!(a, b);
        assert_eq!(sa, sb);
        // Steady state: rate × mean lifetime alive (within sampling noise).
        assert!((120..=180).contains(&sa.live), "{sa:?}");
        // Evaluating other times in between changes nothing (no hidden state).
        let _ = run(&e, 1.0, Placement::at([0.0; 3]), None);
        assert_eq!(run(&e, 3.25, Placement::at([1.0, 2.0, 3.0]), None).0, a);
        // Pinned: a checksum of every bit of the output (a change here changes every capture).
        let mut h = 0x5EEDu32;
        for p in &a {
            for v in p.position.iter().chain([p.size, p.rotation].iter()).chain(p.color.iter()).chain(p.stretch.iter()) {
                h = crate::noise::hash3(h, v.to_bits(), 0x601D);
            }
            h = crate::noise::hash3(h, u32::from(p.frame), u32::from(p.material));
        }
        assert_eq!((a.len(), h), GOLDEN_FOUNTAIN, "{sa:?}");
    }

    // Re-pinned on purpose (2026-11-28): particles are seeded by their emitter's name, not its
    // index (an emitter with no name is named `emitter_0` by the parser), so every particle's
    // stream moved; nothing of the effect did (the effects library's golden hash of its composed
    // effects' text holds unchanged across the change). Was (147, 450_199_383).
    const GOLDEN_FOUNTAIN: (usize, u32) = (145, 259_498_739);

    /// Every bit of every particle in `ps`, folded into `h`.
    fn fold(mut h: u32, ps: &[Particle]) -> u32 {
        for p in ps {
            for v in p.position.iter().chain([p.size, p.rotation, p.additive].iter()).chain(p.color.iter()).chain(p.stretch.iter()) {
                h = crate::noise::hash3(h, v.to_bits(), 0x601D);
            }
            h = crate::noise::hash3(h, u32::from(p.frame), u32::from(p.material));
            h = crate::noise::hash3(h, p.id, 0xB117);
        }
        h
    }

    /// The eight built-in effects evaluated at several times, turned and scaled, with and without
    /// params, a world-space one along a track and one on the ground: pinned before beams, flat
    /// particles, orbits, the plane variant and wind were added, so none of them changed a
    /// particle of what was already there.
    #[test]
    fn the_built_in_effects_evaluate_exactly_as_before() {
        struct Flat;
        impl Ground for Flat {
            fn height(&self, _x: f32, _z: f32, _y: f32) -> Option<f32> {
                Some(-0.2)
            }
        }
        let mut track = Track::new();
        for i in 0..=150 {
            let t = i as f64 / 30.0;
            track.push(t, [t as f32 * 1.5, 0.5, dmath::sin(t as f32 * 0.7)]);
        }
        // Turned 30° about Y, scaled 1.5, at (2, 1, -3).
        let (s, c) = (0.5f32 * 1.5, 0.866_025_4f32 * 1.5);
        let model = [c, 0.0, -s, 0.0, 0.0, 1.5, 0.0, 0.0, s, 0.0, c, 0.0, 2.0, 1.0, -3.0, 1.0];
        let tinted = Params { rate: 1.5, size: 0.8, speed: 1.2, alpha: 0.9, intensity: 1.3, tint: [0.4, 0.9, 1.0], light: true, seed: 5 };
        let mut counts = Vec::new();
        let mut h = 0x0B11_7111u32;
        for (name, effect) in crate::library::builtins() {
            for params in [Params::default(), tinted] {
                for placement in [Placement::at([0.0; 3]), Placement::from_model(&model)] {
                    for t in [0.05, 0.4, 1.3, 3.7, 12.25] {
                        let inst = Instance { effect, params, seed: seed_of(11, 0.25, params.seed), start: 0.25, placement, track: Some(&track), ground: Some(&Flat), target: None, wind: Wind::NONE };
                        let mut out = Vec::new();
                        let mut stats = EvalStats::default();
                        evaluate(&inst, t, &[EmitterPlan::default(); 8], usize::MAX, u64::MAX, &mut out, &mut stats);
                        h = fold(h, &out);
                        let (lo, hi) = bounds(&inst, t);
                        for v in lo.iter().chain(hi.iter()) {
                            h = crate::noise::hash3(h, v.to_bits(), 0xB0B0);
                        }
                        counts.push(out.len());
                    }
                }
            }
            let _ = name;
        }
        let total: usize = counts.iter().sum();
        assert_eq!((total, h), GOLDEN_BUILTINS, "{counts:?}");
    }

    // Re-pinned on purpose (2026-11-28) for the seeding by an emitter's name and nothing else (see
    // GOLDEN_FOUNTAIN): the built-ins' text is untouched. Was (1969, 3_001_444_252).
    const GOLDEN_BUILTINS: (usize, u32) = (1952, 264_341_479);

    /// A horizontal wind `w` (m/s) for all time.
    fn steady(w: [f32; 3]) -> Wind {
        if w == [0.0; 3] {
            Wind::NONE
        } else {
            Wind::steady(w, len3(w) / crate::effect::WIND_M_PER_S, 0.0)
        }
    }

    fn eval_with(e: &Effect, t: f64, placement: Placement, target: Option<[f32; 3]>, wind: [f32; 3]) -> (Vec<Particle>, EvalStats) {
        let inst = Instance { target, wind: steady(wind), ..Instance::new(e, Params::default(), seed_of(3, 0.0, 0), 0.0, placement) };
        let mut out = Vec::new();
        let mut stats = EvalStats::default();
        evaluate(&inst, t, &[EmitterPlan::default(); 8], usize::MAX, u64::MAX, &mut out, &mut stats);
        (out, stats)
    }

    fn len3(v: [f32; 3]) -> f32 {
        (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
    }

    /// Orbiting particles are the ballistic ones turned by ω·age about the emitter's axis, and
    /// their positions over a short step move by the velocity the closed form gives (stepping
    /// agrees with the closed form).
    #[test]
    fn orbits_turn_the_ballistic_path_and_agree_with_stepping() {
        let base = r#""bursts": [{"count": 12}], "lifetime": 4, "shape": {"kind": "disc", "radius": 0.5}, "speed": [0.5, 1], "spread_deg": 40, "gravity": [0, -1, 0], "drag": 0.3, "stretch": 1"#;
        let still = effect(&format!(r#"{{"emitters": [{{{base}}}]}}"#));
        let turning = effect(&format!(r#"{{"emitters": [{{{base}, "orbit_deg": 90}}]}}"#));
        let at = Placement::at([1.0, 2.0, 3.0]);
        let t = 1.5f32;
        let (a, _) = eval_with(&still, f64::from(t), at, None, [0.0; 3]);
        let (b, _) = eval_with(&turning, f64::from(t), at, None, [0.0; 3]);
        assert_eq!(a.len(), b.len());
        let (s, c) = dmath::sin_cos(90f32.to_radians() * t);
        for (p, q) in a.iter().zip(&b) {
            let r = [p.position[0] - 1.0, p.position[1] - 2.0, p.position[2] - 3.0];
            // About +Y: x' = x c + z s, z' = −x s + z c.
            let want = [1.0 + r[0] * c + r[2] * s, p.position[1], 3.0 - r[0] * s + r[2] * c];
            for k in 0..3 {
                assert!((q.position[k] - want[k]).abs() < 1e-4, "{:?} vs {want:?}", q.position);
            }
        }
        // Stepping: the position a millisecond on is where the velocity (stretch 1 s = velocity)
        // says.
        let h = 1e-3f32;
        let (c2, _) = eval_with(&turning, f64::from(t + h), at, None, [0.0; 3]);
        for (p, q) in b.iter().zip(&c2) {
            for k in 0..3 {
                let stepped = p.position[k] + p.stretch[k] * h;
                assert!((q.position[k] - stepped).abs() < 2e-4, "{k}: {} vs {stepped}", q.position[k]);
            }
        }
        // Integrated by small steps from birth (Euler on the turned frame's velocity): lands where
        // the closed form does.
        let one = effect(r#"{"emitters": [{"bursts": [{"count": 1}], "lifetime": 4, "speed": 1, "direction": [1, 0, 0], "orbit_deg": 120}]}"#);
        let (start, _) = eval_with(&one, 0.0, Placement::at([0.0; 3]), None, [0.0; 3]);
        let mut x = start[0].position;
        let steps = 20_000;
        let dt = 2.0 / steps as f32;
        let w = 120f32.to_radians();
        for i in 0..steps {
            let a = i as f32 * dt;
            // Velocity: the turned launch velocity plus ω × r.
            let (s, c) = dmath::sin_cos(w * a);
            let v = [c, 0.0, -s];
            let wr = [w * x[2], 0.0, -w * x[0]];
            x = [x[0] + (v[0] + wr[0]) * dt, x[1], x[2] + (v[2] + wr[2]) * dt];
        }
        let (end, _) = eval_with(&one, 2.0, Placement::at([0.0; 3]), None, [0.0; 3]);
        assert!(len3([end[0].position[0] - x[0], 0.0, end[0].position[2] - x[2]]) < 2e-3, "{:?} vs {x:?}", end[0].position);
        // Within the analytic reach still.
        let (ps, _) = eval_with(&turning, 3.9, Placement::at([0.0; 3]), None, [0.0; 3]);
        assert!(ps.iter().all(|p| len3(p.position) <= turning.reach()));
    }

    #[test]
    fn inward_particles_gather() {
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 30}], "lifetime": 1, "shape": {"kind": "sphere", "radius": 2, "surface": true}, "direction": "inward", "speed": 1.5}]}"#);
        let (ps, _) = eval_with(&e, 0.9, Placement::at([0.0; 3]), None, [0.0; 3]);
        assert_eq!(ps.len(), 30);
        // Each moved 1.35 m towards the centre from 2 m out.
        assert!(ps.iter().all(|p| (len3(p.position) - 0.65).abs() < 1e-3), "{:?}", ps.iter().map(|p| len3(p.position)).collect::<Vec<_>>());
        assert_eq!(Effect::parse(&e.to_json()).unwrap(), e);
    }

    /// The plane variant: nothing moves along the emitter's local Z, whatever shape, direction,
    /// gravity, noise, orbit and wind push that way; drawn a fixed lift in front of its plane.
    #[test]
    fn the_plane_variant_never_moves_along_z() {
        let e = effect(
            r#"{"emitters": [{"rate": 40, "lifetime": [0.5, 2], "shape": {"kind": "sphere", "radius": 0.4}, "direction": "radial", "speed": [0.5, 2],
                "gravity": [0.3, -2, 1.5], "drag": 0.5, "noise": {"strength": 0.6}, "orbit_deg": [-40, 60], "wind": 1, "plane": true, "soft": 0.3},
                {"rate": 10, "lifetime": 1, "spread_deg": 80, "speed": 2, "plane": true, "direction": [0, 0, 1]}]}"#,
        );
        assert_eq!(e.emitters[0].soft_edge(), 0.0, "no soft edge against coplanar sprites");
        for t in [0.3, 1.0, 2.7, 6.0] {
            let (ps, s) = eval_with(&e, t, Placement::at([1.0, 2.0, -4.0]), None, [3.0, 0.0, 2.0]);
            assert!(s.drawn > 10);
            for p in &ps {
                assert_eq!(p.position[2], -4.0 + PLANE_LIFT, "{p:?}");
            }
        }
        // Turned: the emitter's own Z, whatever it is in the world.
        let m = [0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let (ps, _) = eval_with(&e, 1.5, Placement::from_model(&m), None, [3.0, 0.0, 2.0]);
        assert!(ps.iter().all(|p| (p.position[0] - PLANE_LIFT).abs() < 1e-5), "local Z is world X here");
        assert_eq!(Effect::parse(&e.to_json()).unwrap(), e);
    }

    #[test]
    fn flat_particles_carry_their_normal() {
        for (facing, want) in [("camera", [0.0; 3]), ("up", [0.0, 1.0, 0.0]), ("plane", [0.0, 0.0, 1.0])] {
            let e = effect(&format!(r#"{{"emitters": [{{"bursts": [{{"count": 3}}], "lifetime": 1, "facing": "{facing}", "rotation_deg": [0, 90]}}]}}"#));
            let (ps, _) = eval_with(&e, 0.5, Placement::at([0.0; 3]), None, [0.0; 3]);
            assert!(ps.iter().all(|p| p.facing == want), "{facing}");
            assert_eq!(Effect::parse(&e.to_json()).unwrap(), e);
        }
        // A flat particle isn't stretched.
        assert!(Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "facing": "up", "stretch": 0.1}]}"#).unwrap()).is_err());
    }

    /// Wind: a steady wind's drift is the wind × age × the emitter's factor; emitters without a
    /// factor don't feel it; a change of the wind acts from when it changed, so no particle jumps.
    #[test]
    fn wind_drifts_particles_by_the_wind_over_their_age() {
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 8}], "lifetime": 3, "speed": [0.2, 0.5], "spread_deg": 30, "wind": 0.5}, {"name": "still", "bursts": [{"count": 4}], "lifetime": 3, "speed": 0.3}]}"#);
        let w = [2.0, 0.0, -1.0];
        let (calm, _) = eval_with(&e, 1.25, Placement::at([0.0; 3]), None, [0.0; 3]);
        let (windy, _) = eval_with(&e, 1.25, Placement::at([0.0; 3]), None, w);
        for (i, (a, b)) in calm.iter().zip(&windy).enumerate() {
            let k = if i < 8 { 0.5 * 1.25 } else { 0.0 };
            for j in 0..3 {
                assert!((b.position[j] - (a.position[j] + w[j] * k)).abs() < 1e-5, "{i}");
            }
        }
        let inst = Instance { wind: steady(w), ..Instance::new(&e, Params::default(), 1, 0.0, Placement::at([0.0; 3])) };
        let (lo, hi) = bounds(&inst, 1.0);
        assert!(windy.iter().all(|p| (0..3).all(|k| p.position[k] >= lo[k] && p.position[k] <= hi[k])));
        // The world's wind: strength 1 is 4 m/s along its horizontal direction, smooth in time.
        let v = wind_at([1.0, 0.5, 0.0], 1.0, 0.0, 3.0);
        assert_eq!(v, [4.0, 0.0, 0.0]);
        let g = |t: f64| wind_at([0.6, 0.0, 0.8], 2.0, 1.0, t);
        let steps: Vec<f32> = (0..200).map(|i| len3(std::array::from_fn(|k| g(f64::from(i) * 0.05 + 0.05)[k] - g(f64::from(i) * 0.05)[k]))).collect();
        assert!(steps.iter().all(|d| *d < 0.1), "smooth: {steps:?}");
        assert_eq!(wind_at([0.0, 1.0, 0.0], 3.0, 0.5, 1.0), [0.0; 3], "no horizontal part: no wind");
        // A step: calm until t = 5, then 8 m/s with gusts. A frame (1/60 s) on, no particle has
        // moved more than its own speed and the wind's allow in that frame.
        let smoke = effect(r#"{"emitters": [{"rate": 20, "lifetime": 3, "speed": [0.2, 0.5], "spread_deg": 20, "wind": 1}]}"#);
        let mut gusty = Wind::steady([1.0, 0.0, 0.0], 0.0, 0.0);
        gusty.change(5.0, [0.6, 0.0, 0.8], 2.0, 1.0);
        let calm = Instance { wind: Wind::NONE, ..Instance::new(&smoke, Params::default(), 1, 0.0, Placement::at([0.0; 3])) };
        let step = Instance { wind: gusty, ..calm };
        for t in [4.99, 5.0, 5.001, 6.5] {
            let frame = 1.0 / 60.0;
            let mut a = Vec::new();
            let mut b = Vec::new();
            evaluate(&step, t, &[], 10_000, u64::MAX, &mut a, &mut EvalStats::default());
            evaluate(&step, t + frame, &[], 10_000, u64::MAX, &mut b, &mut EvalStats::default());
            for (p, q) in a.iter().filter_map(|p| b.iter().find(|q| q.id == p.id).map(|q| (p, q))) {
                let moved = len3(std::array::from_fn(|k| q.position[k] - p.position[k]));
                // Speed at most 0.5 m/s, the wind at most 8 × 1.4 m/s.
                assert!(moved <= (0.5 + 8.0 * 1.4) * frame as f32 + 1e-4, "{t}: {moved}");
            }
        }
        // Before the change it is calm (the particles are where calm puts them); after it they
        // drift only by the wind since then.
        let (mut a, mut b) = (Vec::new(), Vec::new());
        evaluate(&calm, 4.9, &[], 10_000, u64::MAX, &mut a, &mut EvalStats::default());
        evaluate(&step, 4.9, &[], 10_000, u64::MAX, &mut b, &mut EvalStats::default());
        assert_eq!(a, b);
        let d = gusty.drift(5.0, 6.0);
        let direct: f32 = (0..6000).map(|i| len3(gusty.at(5.0 + (f64::from(i) + 0.5) / 6000.0))).sum::<f32>() / 6000.0;
        assert!((len3(d) - direct).abs() < 1e-3, "{} {direct}", len3(d));
        assert_eq!(gusty.drift(0.0, 5.0), [0.0; 3]);
        // Kept bounded: the oldest change goes.
        for k in 0..20 {
            gusty.change(10.0 + f64::from(k), [1.0, 0.0, 0.0], 0.1 * k as f32, 0.0);
        }
        assert_eq!(gusty.changes().len(), WIND_CHANGES);
    }

    /// W1b (EFFECTUS.md, "Wind, as numbers"): Scintilla's wind unit is the core's. A `wind` 1
    /// particle in a steady world wind of strength `8 / specula_core::math::WIND_M_PER_S`, no
    /// gust, drifts at 8 m/s × its age. The strength is taken from the core's constant by its
    /// own path, so a unit of Scintilla's own that differs from it fails here.
    #[test]
    fn a_strength_of_8_over_the_cores_unit_drifts_at_8_m_per_s() {
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 1}], "lifetime": 10, "speed": 0, "wind": 1}]}"#);
        let wind = Wind::steady([1.0, 0.0, 0.0], 8.0 / specula_core::math::WIND_M_PER_S, 0.0);
        for age in [0.5f64, 1.5, 4.0, 9.0] {
            let inst = Instance { wind, ..Instance::new(&e, Params::default(), 1, 0.0, Placement::at([0.0; 3])) };
            let mut out = Vec::new();
            evaluate(&inst, age, &[], 10, u64::MAX, &mut out, &mut EvalStats::default());
            assert_eq!(out.len(), 1);
            let want = 8.0 * age as f32;
            let x = out[0].position[0];
            assert!(((x - want) / want).abs() <= 1e-4, "at {age} s the drift is {x} m, not {want} m (8 m/s × its age)");
        }
    }

    /// One particle of factor 1 and speed 0 born at the instance's start (`start`), evaluated
    /// `age` seconds later: its position is its wind drift.
    fn lone_drift(wind: Wind, lag: f32, start: f64, age: f64) -> [f32; 3] {
        let e = effect(&format!(r#"{{"emitters": [{{"bursts": [{{"count": 1}}], "lifetime": 10, "speed": 0, "wind": 1, "wind_lag": {lag}}}]}}"#));
        let inst = Instance { wind, ..Instance::new(&e, Params::default(), 1, start, Placement::at([0.0; 3])) };
        let mut out = Vec::new();
        evaluate(&inst, start + age, &[], 10, u64::MAX, &mut out, &mut EvalStats::default());
        assert_eq!(out.len(), 1);
        out[0].position
    }

    /// W2: in a steady wind `u` with no gust, a particle lagging it by `τ` (`wind_lag`) drifts
    /// `u (a − τ (1 − e^(−a/τ)))` after `a` seconds, to 10⁻⁴.
    #[test]
    fn a_lagged_particle_in_a_steady_wind_drifts_as_the_closed_form() {
        for (strength, tau) in [(1.0f32, 0.306f32), (2.5, 2.0394), (0.5, 10.0), (4.0, 0.01)] {
            let u = f64::from(strength * crate::effect::WIND_M_PER_S);
            for a in [0.1f64, 1.0, 2.5, 6.0, 9.5] {
                let t = f64::from(tau);
                let want = u * (a - t * (1.0 - dmath::exp_f64(-a / t)));
                for start in [0.0, 1234.5] {
                    let p = lone_drift(Wind::steady([1.0, 0.0, 0.0], strength, 0.0), tau, start, a);
                    let got = f64::from(p[0]);
                    assert!(((got - want) / want).abs() <= 1e-4, "u {u} m/s, τ {tau} s, a {a} s, start {start}: {got} m, the closed form {want} m");
                    assert_eq!((p[1], p[2]), (0.0, 0.0));
                }
            }
        }
    }

    /// The linear lag stepped 1 ms at a time (`dv/dt = (u − v) / τ`, the wind taken at each
    /// step's middle and held over it, the step solved exactly): drift and velocity at `t0 + n ms`.
    fn stepped(w: &Wind, t0: f64, n: usize, tau: f64) -> ([f64; 3], [f64; 3]) {
        let h = 1e-3;
        let decay = dmath::exp_f64(-h / tau);
        let (mut x, mut v) = ([0.0f64; 3], [0.0f64; 3]);
        for k in 0..n {
            let u = w.at(t0 + (k as f64 + 0.5) * h).map(f64::from);
            for i in 0..3 {
                x[i] += u[i] * h + (v[i] - u[i]) * tau * (1.0 - decay);
                v[i] = u[i] + (v[i] - u[i]) * decay;
            }
        }
        (x, v)
    }

    /// W2: through the wind's changes and its gust envelope, the closed form equals the lag
    /// integrated step by step (1 ms) to 10⁻⁵ of the length (taken as at least 1 mm), drift and
    /// velocity, near world time 0 and far
    /// from it, and for a particle born before the oldest change kept; and the particle drawn
    /// drifts by it.
    #[test]
    fn a_lagged_drift_through_changes_and_gusts_equals_a_1_ms_integration() {
        for t_base in [0.0f64, 1000.0] {
            let mut w = Wind::steady([1.0, 0.0, 0.0], 1.0, 0.5);
            w.change(t_base + 0.8, [0.6, 0.0, 0.8], 2.5, 1.0);
            w.change(t_base + 1.7, [-1.0, 0.0, 0.2], 0.5, 0.0);
            w.change(t_base + 2.9, [0.0, 0.0, 1.0], 3.0, 2.0);
            // Nine changes: the steady wind goes, the oldest change kept (at `t_base + 1`) holds
            // before its own time too, and the particle is born before it (rev-fxnum/4,
            // finding 4, w2b: no wind of the other cases reaches that span).
            let mut nine = Wind::steady([0.0, 0.0, 1.0], 2.0, 0.0);
            for (i, from) in [1.0f64, 1.4, 1.9, 2.3, 2.8, 3.2, 3.9, 4.5].into_iter().enumerate() {
                let turn = i as f32 * 0.7;
                nine.change(t_base + from, [dmath::cos(turn), 0.0, dmath::sin(turn)], 0.5 + 0.3 * i as f32, if i % 2 == 0 { 1.5 } else { 0.0 });
            }
            assert_eq!((nine.changes().len(), nine.changes()[0].0), (WIND_CHANGES, t_base + 1.0), "the steady wind is no longer kept");
            for (w, t0) in [(w, t_base + 0.3), (nine, t_base + 0.2)] {
            for tau in [0.306f32, 0.6, 2.0394, 10.0] {
                for n in [400usize, 1500, 3500, 6000] {
                    let t1 = t0 + n as f64 * 1e-3;
                    let (d, v) = w.lagged(t0, t1, tau);
                    let (sd, sv) = stepped(&w, t0, n, f64::from(tau));
                    // The difference over the length, the length taken as at least `floor` metres.
                    let off = |a: [f32; 3], b: [f64; 3], floor: f64| {
                        let e = (0..3).map(|i| (f64::from(a[i]) - b[i]) * (f64::from(a[i]) - b[i])).sum::<f64>();
                        let m = (0..3).map(|i| b[i] * b[i]).sum::<f64>();
                        e.sqrt() / m.sqrt().max(floor)
                    };
                    // 10⁻⁵ relative, floor 1 mm (rev-fxnum/4, finding 5: an independent RK4
                    // agreed with the closed form to 7 × 10⁻⁸).
                    assert!(off(d, sd, 1e-3) <= 1e-5, "base {t_base}, τ {tau}, {n} ms: drift {d:?}, stepped {sd:?}");
                    assert!(off(v, sv, 1e-3) <= 1e-5, "base {t_base}, τ {tau}, {n} ms: velocity {v:?}, stepped {sv:?}");
                    let p = lone_drift(w, tau, t0, n as f64 * 1e-3);
                    assert!(off(p, d.map(f64::from), 1.0) <= 1e-4, "the particle {p:?}, the closed form {d:?}");
                }
            }
            }
        }
    }

    /// W2: a lagged particle's velocity is `Wind::lagged`'s × the emitter's `wind`, so its streak
    /// (`stretch` 1, speed 0, no gravity) is that velocity and lags with its drift (rev-fxnum/4,
    /// finding 4, w2d: the 1 ms test reads `lagged` directly and `lone_drift` reads positions).
    #[test]
    fn a_lagged_particles_streak_is_the_lagged_velocity_times_its_wind() {
        let mut w = Wind::steady([1.0, 0.0, 0.0], 1.0, 0.5);
        w.change(0.8, [0.6, 0.0, 0.8], 2.5, 1.0);
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 1}], "lifetime": 10, "speed": 0, "stretch": 1, "wind": 0.7, "wind_lag": 2.0394}]}"#);
        for t in [0.5f64, 1.5, 4.0] {
            let inst = Instance { wind: w, ..Instance::new(&e, Params::default(), 1, 0.0, Placement::at([0.0; 3])) };
            let mut out = Vec::new();
            evaluate(&inst, t, &[], 10, u64::MAX, &mut out, &mut EvalStats::default());
            assert_eq!(out.len(), 1);
            // Born at 0: the evaluator's age is `t as f32`.
            let (_, v) = w.lagged(0.0, f64::from(t as f32), 2.0394);
            let want = v.map(|x| x * 0.7);
            let s = out[0].stretch;
            for j in 0..3 {
                assert!((s[j] - want[j]).abs() <= 1e-6 * (1.0 + want[j].abs()), "at {t} s the streak is {s:?}, the lagged velocity × 0.7 is {want:?}");
            }
        }
    }

    /// W2: `wind_lag` 0 (or left out) is today's drift, bit for bit: the wind integrated over the
    /// age, × the factor, added to where the calm particle is; a strength-1 wind carries a
    /// particle 4 m in 1 s.
    #[test]
    fn wind_lag_0_is_bit_for_bit_todays_drift() {
        assert_eq!(lone_drift(Wind::steady([1.0, 0.0, 0.0], 1.0, 0.0), 0.0, 0.0, 1.0), [4.0, 0.0, 0.0]);
        let mut w = Wind::steady([1.0, 0.0, 0.3], 1.5, 0.8);
        w.change(1.1, [-0.4, 0.0, 1.0], 2.0, 1.5);
        let base = r#""bursts": [{"count": 6}], "lifetime": 5, "speed": [0.2, 1.5], "spread_deg": 40, "gravity": [0, -1, 0], "wind": 0.7"#;
        let left_out = effect(&format!("{{\"emitters\": [{{{base}}}]}}"));
        let zero = effect(&format!("{{\"emitters\": [{{{base}, \"wind_lag\": 0}}]}}"));
        assert_eq!(left_out, zero);
        for t in [0.4f64, 1.0, 2.7, 4.9] {
            let eval_in = |e: &Effect, wind: Wind| {
                let inst = Instance { wind, ..Instance::new(e, Params::default(), 1, 0.0, Placement::at([0.0; 3])) };
                let mut out = Vec::new();
                evaluate(&inst, t, &[], 100, u64::MAX, &mut out, &mut EvalStats::default());
                out
            };
            let calm = eval_in(&left_out, Wind::NONE);
            let a = eval_in(&left_out, w);
            let b = eval_in(&zero, w);
            assert_eq!(calm.len(), 6);
            // Born at 0: the evaluator's age is `t as f32`.
            let d = w.drift(0.0, f64::from(t as f32));
            for ((c, p), q) in calm.iter().zip(&a).zip(&b) {
                assert_eq!(p.position.map(f32::to_bits), q.position.map(f32::to_bits));
                for j in 0..3 {
                    assert!(p.position[j] == c.position[j] + d[j] * 0.7, "at {t} s: {:?} is not the calm {:?} + {d:?} × 0.7", p.position, c.position);
                }
            }
        }
    }

    /// W2: `wind_lag` is held to [`crate::effect::MAX_WIND_LAG`], 10 s: 10 and `fall` 20's lag,
    /// 2.0394 s, are accepted and written back; the next `f32` above 10 is refused, as is a
    /// negative lag, and a lag with `wind` 0 or on a beam's strokes, where it does nothing.
    #[test]
    fn wind_lag_is_held_to_its_limit() {
        assert_eq!(crate::effect::MAX_WIND_LAG, 10.0);
        let with = |lag: &str| Effect::parse(&Json::parse(&format!(r#"{{"emitters": [{{"rate": 2, "lifetime": 3, "wind": 1, "wind_lag": {lag}}}]}}"#)).unwrap());
        for (text, want) in [("2.0394", 2.0394f32), ("10", 10.0)] {
            let e = with(text).unwrap_or_else(|err| panic!("wind_lag {text} refused: {err:?}"));
            assert_eq!(e.emitters[0].wind_lag, want);
            let back = Effect::parse(&e.to_json()).unwrap();
            assert_eq!(back.emitters[0].wind_lag, want, "written by to_json and read back");
        }
        let next = f32::from_bits(10.0f32.to_bits() + 1);
        for text in [format!("{}", f64::from(next)), "-0.001".to_owned()] {
            let err = with(&text).expect_err(&format!("wind_lag {text} accepted"));
            assert_eq!((err.code, err.field.as_str()), ("invalid_value", "emitters[0].wind_lag"));
        }
        let none = with("0").unwrap();
        assert!(!none.to_json().to_string().contains("wind_lag"), "a lag of 0 is not written");
        // A lag that does nothing is refused, as `stretch` on a flat particle is (rev-fxnum/4,
        // finding 1): with `wind` 0 there is no drift to slow, and a beam's strokes take no wind.
        let refused = |text: &str, says: &str| {
            let err = Effect::parse(&Json::parse(text).unwrap()).expect_err(&format!("{text} accepted"));
            assert_eq!((err.code, err.field.as_str()), ("invalid_value", "emitters[0].wind_lag"), "{text}: {err:?}");
            assert!(err.message.contains(says), "{text}: the message {:?} does not say {says:?}", err.message);
        };
        refused(r#"{"emitters": [{"rate": 2, "lifetime": 3, "wind_lag": 5}]}"#, "with 'wind' 0 there is none");
        refused(r#"{"emitters": [{"rate": 2, "lifetime": 3, "wind": 0, "wind_lag": 0.5}]}"#, "with 'wind' 0 there is none");
        refused(
            r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.5}], "lifetime": 0.5, "size": 0.04, "color": "#ffffff", "texture": "soft", "beam": {"segments": 16, "jag": 0.3}, "wind_lag": 1}]}"##,
            "a beam's strokes",
        );
    }

    const ARC: &str = r##""lifetime": 0.5, "size": 0.04, "color": "#bfe6ff", "emissive": 3, "alpha": [[0, 1], [1, 1]], "texture": "soft""##;

    /// Beam emitters born on the same schedule with the same segments, jag and reshape take the
    /// same path (a glow under its bolt), whatever else differs; another schedule, another path.
    /// Their segments are drawn as capsules; other particles never are.
    #[test]
    fn beams_born_together_share_their_path() {
        let bolt = r##"{"bursts": [{"count": 1, "cycles": 0, "interval": 0.5}], "lifetime": 0.5, "size": 0.04, "color": "#ffffff", "texture": "soft", "beam": {"segments": 16, "jag": 0.3, "branches": 2, "reshape": 4}}"##;
        let glow = r##"{"bursts": [{"count": 1, "cycles": 0, "interval": 0.5}], "lifetime": 0.5, "size": 0.3, "color": "#4080ff", "alpha": [[0, 0.3], [1, 0.3]], "texture": "soft", "beam": {"segments": 16, "jag": 0.3, "reshape": 4}}"##;
        let late = r##"{"bursts": [{"time": 0.05, "count": 1, "cycles": 0, "interval": 0.5}], "lifetime": 0.5, "size": 0.3, "color": "#4080ff", "alpha": [[0, 0.3], [1, 0.3]], "texture": "soft", "beam": {"segments": 16, "jag": 0.3, "reshape": 4}}"##;
        let e = effect(&format!(r#"{{"emitters": [{bolt}, {glow}, {late}, {{"rate": 5, "lifetime": 1}}]}}"#));
        for t in [0.1, 0.3, 0.7, 1.45] {
            let (ps, _) = eval_with(&e, t, Placement::at([0.0, 1.0, 0.0]), Some([4.0, 2.0, 0.0]), [0.0; 3]);
            let beams: Vec<&Particle> = ps.iter().filter(|p| p.capsule).collect();
            assert_eq!(beams.len(), 16 + 2 * 8 + 16 + 16, "{t}");
            assert!(ps.iter().filter(|p| !p.capsule).all(|p| p.stretch == [0.0; 3]), "only beams are capsules");
            let (bolt, glow, late) = (&beams[..16], &beams[32..48], &beams[48..]);
            assert!(bolt.iter().zip(glow).all(|(a, b)| a.position == b.position && a.stretch == b.stretch), "{t}: the glow lies on the bolt");
            assert!(bolt.iter().zip(late).any(|(a, b)| a.position != b.position), "{t}: another schedule takes another path");
        }
    }

    /// Lightning (the owner, 2026-11-24: "make each lightning random in appearance, but they're
    /// always struck at their targets"): every stroke is a new bolt, its trunk's last point is the
    /// target to the last bit, wherever it moves, and the same stroke evaluated twice is the same.
    #[test]
    fn every_bolt_is_new_and_strikes_its_target() {
        let bolt = r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.5}], "lifetime": 0.2, "size": 0.05, "color": "#ffffff", "texture": "soft",
            "beam": {"segments": 64, "jag": 0.5, "branches": 6, "branch_length": 0.5, "taper": 0.3, "branch_taper": 0, "branch_brightness": 0.5, "branch_from": [0.1, 0.8], "roughness": 0.3, "brightness_end": 0.7}}]}"##;
        let e = effect(bolt);
        let b = e.emitters[0].beam.unwrap();
        let mut last_paths: Vec<Vec<[f32; 3]>> = Vec::new();
        for seed in 0..40u32 {
            let target = [3.0 + seed as f32 * 0.37, -1.0 + (seed % 7) as f32 * 0.9, -2.0 + (seed % 3) as f32];
            let mut previous: Option<Vec<[f32; 3]>> = None;
            for stroke in 0..10 {
                let t = 0.5 * stroke as f64 + 0.1;
                let inst = Instance { target: Some(target), ..Instance::new(&e, Params::default(), seed, 0.0, Placement::at([0.0, 1.0, 0.0])) };
                let mut ps = Vec::new();
                let mut st = EvalStats::default();
                evaluate(&inst, t, &[], 10_000, u64::MAX, &mut ps, &mut st);
                let trunk: Vec<&Particle> = ps.iter().take(b.segments as usize).collect();
                // The path's own points: the trunk ends on the target exactly.
                let (a, end) = beam_ends(&inst, &e.emitters[0], &b);
                assert_eq!(end, target);
                let p = trunk.last().unwrap();
                let tip: [f32; 3] = std::array::from_fn(|k| p.position[k] + 0.5 * p.stretch[k]);
                assert!((0..3).all(|k| (tip[k] - target[k]).abs() < 1e-4), "{seed} {stroke}: {tip:?} {target:?}");
                let q = trunk[0];
                let root: [f32; 3] = std::array::from_fn(|k| q.position[k] - 0.5 * q.stretch[k]);
                assert!((0..3).all(|k| (root[k] - a[k]).abs() < 1e-4));
                // Tapered: thinner and dimmer towards the strike; branches thinner than the trunk.
                assert!(trunk[63].size < trunk[0].size * 0.4 && trunk[63].color[0] < trunk[0].color[0]);
                assert!(ps[64..].iter().all(|x| x.size < trunk[0].size));
                let path: Vec<[f32; 3]> = trunk.iter().map(|x| x.position).collect();
                if let Some(prev) = &previous {
                    assert_ne!(prev, &path, "{seed}: stroke {stroke} is a new bolt");
                }
                // The same stroke again: the same bolt.
                let mut again = Vec::new();
                evaluate(&inst, t, &[], 10_000, u64::MAX, &mut again, &mut EvalStats::default());
                assert_eq!(again, ps);
                previous = Some(path);
            }
            last_paths.push(previous.unwrap());
        }
        // Exactly on the target, as the path is made: the displaced points keep their ends.
        let mut out = [[0.0f32; 3]; 65];
        for s in 0..200u32 {
            let to = [s as f32 * 0.731 - 50.0, 1.0 / (s as f32 + 3.0), -7.25];
            displace([0.1, 0.2, 0.3], to, 64, 0.6, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], s, &mut out);
            roughen(&mut out[..=64], 0.5, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], s);
            assert_eq!(out[64], to);
            assert_eq!(out[0], [0.1, 0.2, 0.3]);
        }
    }

    /// Smoke in still air: a noise field a metre or more across moves a whole column one way (the
    /// picture check saw a 30° lean); `centred` takes the field on the emitter's axis away, so the
    /// plume rises straight and keeps its swirl.
    #[test]
    fn centred_noise_keeps_a_plume_upright() {
        let smoke = |centred: bool| {
            effect(&format!(
                r#"{{"emitters": [{{"rate": 4, "lifetime": [3, 4.5], "shape": {{"kind": "disc", "radius": 0.15}}, "spread_deg": 12, "speed": [0.25, 0.5], "gravity": [0, 0.12, 0], "drag": 0.4, "noise": {{"strength": 0.25, "frequency": 0.6, "speed": 0.3, "centred": {centred}}}}}]}}"#
            ))
        };
        let lean = |e: &Effect| {
            let mut sum = 0.0f32;
            let mut n = 0;
            for seed in 0..32u32 {
                let inst = Instance::new(e, Params::default(), seed * 7919 + 3, 0.0, Placement::at([0.0; 3]));
                let mut ps = Vec::new();
                evaluate(&inst, 6.0, &[], 10_000, u64::MAX, &mut ps, &mut EvalStats::default());
                let up: Vec<&Particle> = ps.iter().filter(|p| p.position[1] > 0.5).collect();
                if up.is_empty() {
                    continue;
                }
                let k = up.len() as f32;
                let (x, y, z) = up.iter().fold((0.0, 0.0, 0.0), |a, p| (a.0 + p.position[0] / k, a.1 + p.position[1] / k, a.2 + p.position[2] / k));
                sum += (x * x + z * z).sqrt() / y;
                n += 1;
            }
            sum / n as f32
        };
        let (leaning, upright) = (lean(&smoke(false)), lean(&smoke(true)));
        assert!(leaning > 0.3, "a coherent field leans the plume: {leaning}");
        assert!(upright < 0.12, "centred: within about 7 degrees on average: {upright}");
        assert_eq!(Effect::parse(&smoke(true).to_json()).unwrap(), smoke(true));
    }

    /// Thinned by the budget, a beam loses its branches and half its segments, never its
    /// stroke (review 1, finding 8); and what a stride skips is counted (finding 7).
    #[test]
    fn thinned_beams_stay_and_every_particle_is_counted() {
        let e = effect(&format!(r#"{{"emitters": [{{"bursts": [{{"count": 1, "cycles": 0, "interval": 1}}], "lifetime": 1, "beam": {{"segments": 64, "jag": 0.3, "branches": 8, "branch_length": 0.5}}, {ARC}}}]}}"#));
        for keep in [0.51f32, 0.49, 0.24, 0.05] {
            for s in 0..8 {
                let inst = Instance { target: Some([3.0, 0.0, 0.0]), ..Instance::new(&e, Params::default(), 5, 0.0, Placement::at([0.0; 3])) };
                let mut ps = Vec::new();
                let mut st = EvalStats::default();
                evaluate(&inst, s as f64 + 0.5, &[EmitterPlan { keep, ..EmitterPlan::default() }], 10_000, u64::MAX, &mut ps, &mut st);
                assert!(ps.len() >= 32, "keep {keep}, second {s}: a stroke is on screen ({} drawn)", ps.len());
                assert_eq!(st.live, st.drawn + st.thinned, "{st:?}");
            }
        }
        // Plain particles: live = drawn + thinned however few are kept.
        let fire = effect(r#"{"emitters": [{"rate": 200, "lifetime": 2}]}"#);
        let inst = Instance::new(&fire, Params::default(), 3, 0.0, Placement::at([0.0; 3]));
        for keep in [1.0f32, 0.6, 0.3, 0.1, 0.01] {
            let mut ps = Vec::new();
            let mut st = EvalStats::default();
            evaluate(&inst, 5.0, &[EmitterPlan { keep, ..EmitterPlan::default() }], 10_000, u64::MAX, &mut ps, &mut st);
            assert_eq!(st.live, st.drawn + st.thinned, "{keep}: {st:?}");
            assert!((st.live as f32 - 400.0).abs() < 60.0, "{keep}: about 400 alive, counted {}", st.live);
        }
    }

    /// A beam runs from the emitter to its target, follows the target as it moves, and draws
    /// exactly the particles its cost says.
    #[test]
    fn beams_follow_their_target_and_cost_what_they_say() {
        let e = effect(&format!(r#"{{"emitters": [{{"bursts": [{{"count": 1}}], "beam": {{"segments": 16, "jag": 0.3, "branches": 3, "branch_length": 0.4, "reshape": 6}}, {ARC}}}]}}"#));
        let b = e.emitters[0].beam.unwrap();
        assert_eq!(b.particles(), 16 + 3 * 8);
        assert_eq!(e.peak(), 40.0, "the cost before spawning");
        let from = [1.0, 1.0, 0.0];
        for target in [[5.0, 1.0, 0.0], [2.0, 4.0, -3.0], [1.0, 1.0, 0.0]] {
            let (ps, s) = eval_with(&e, 0.2, Placement::at(from), Some(target), [0.0; 3]);
            assert_eq!((ps.len(), s.live, s.drawn), (40, 40, 40));
            assert!(ps.len() as f32 <= e.peak());
            // The main path: segment ends meet, the first starts at the emitter, the last ends at
            // the target.
            let ends: Vec<([f32; 3], [f32; 3])> = ps[..16].iter().map(|p| (std::array::from_fn(|k| p.position[k] - 0.5 * p.stretch[k]), std::array::from_fn(|k| p.position[k] + 0.5 * p.stretch[k]))).collect();
            for k in 0..3 {
                assert!((ends[0].0[k] - from[k]).abs() < 1e-4 && (ends[15].1[k] - target[k]).abs() < 1e-4, "{target:?}: {ends:?}");
                for w in ends.windows(2) {
                    assert!((w[0].1[k] - w[1].0[k]).abs() < 1e-4);
                }
            }
            let inst = Instance { target: Some(target), ..Instance::new(&e, Params::default(), 1, 0.0, Placement::at(from)) };
            let (lo, hi) = bounds(&inst, 0.2);
            for p in &ps {
                for k in 0..3 {
                    assert!(p.position[k] >= lo[k] && p.position[k] <= hi[k], "{p:?} outside {lo:?}..{hi:?}");
                }
            }
        }
        // A new shape 6 times a second; the same shape within one sixth.
        let shape = |t: f64| eval_with(&e, t, Placement::at(from), Some([5.0, 1.0, 0.0]), [0.0; 3]).0.iter().map(|p| p.position).collect::<Vec<_>>();
        assert_eq!(shape(0.01), shape(0.16));
        assert_ne!(shape(0.16), shape(0.17));
        // Without a target: `length` along its direction.
        let (ps, _) = eval_with(&e, 0.2, Placement::at([0.0; 3]), None, [0.0; 3]);
        let last = ps[15];
        assert!((last.position[1] + 0.5 * last.stretch[1] - 1.0).abs() < 1e-4);
        // Thinned as whole strokes.
        let inst = Instance { target: Some([5.0, 1.0, 0.0]), ..Instance::new(&e, Params::default(), 1, 0.0, Placement::at(from)) };
        let mut out = Vec::new();
        let mut st = EvalStats::default();
        evaluate(&inst, 0.2, &[EmitterPlan { keep: 0.0, ..Default::default() }], usize::MAX, u64::MAX, &mut out, &mut st);
        assert!(out.is_empty());
        // A full output drops the rest of a stroke, counted.
        let mut st = EvalStats::default();
        evaluate(&inst, 0.2, &[EmitterPlan::default()], 10, u64::MAX, &mut out, &mut st);
        assert_eq!((out.len(), st.dropped), (10, 30));
        // The plane variant keeps the sway in its plane.
        let flat = effect(&format!(r#"{{"emitters": [{{"bursts": [{{"count": 1}}], "plane": true, "beam": {{"segments": 32, "jag": 0.6, "branches": 8}}, {ARC}}}]}}"#));
        let (ps, _) = eval_with(&flat, 0.2, Placement::at([0.0, 0.0, 2.0]), Some([4.0, 3.0, 2.0]), [0.0; 3]);
        assert!(ps.iter().all(|p| p.position[2] == 2.0 + PLANE_LIFT && p.stretch[2] == 0.0));
        assert_eq!(Effect::parse(&flat.to_json()).unwrap(), flat);
    }

    #[test]
    fn beams_refuse_what_they_cannot_do() {
        for extra in [r#""speed": 1"#, r#""noise": {"strength": 1}"#, r#""space": "world""#, r#""facing": "up""#, r#""shape": "sphere""#, r#""direction": "radial""#, r#""wind": 1"#, r#""flipbook": {"cols": 2, "rows": 2}"#, r#""rotation_deg": [0, 90]"#, r#""spin_deg": [10, 20]"#] {
            let text = format!(r#"{{"emitters": [{{"rate": 1, "beam": true, {extra}}}]}}"#);
            let e = Effect::parse(&Json::parse(&text).unwrap()).unwrap_err();
            assert_eq!(e.code, "invalid_value", "{extra}: {e:?}");
        }
        let e = Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "beam": {"segments": 65}}]}"#).unwrap()).unwrap_err();
        assert_eq!(e.field, "emitters[0].beam.segments");
        assert!(Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "beam": {"reshape": 31}}]}"#).unwrap()).is_err());
        assert!(Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "beam": {"branch_from": [0.8, 0.2]}}]}"#).unwrap()).is_err());
        assert!(Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "beam": {"taper": 1.5}}]}"#).unwrap()).is_err());
        // A bolt's look reads and writes back; unset, nothing is written (older effects hash as before).
        let bolt = Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "beam": {"taper": 0.3, "branch_width": 0.4, "branch_taper": 0, "branch_brightness": 0.5, "branch_from": [0.1, 0.9], "roughness": 0.2, "brightness_end": 0.6}}]}"#).unwrap()).unwrap();
        assert_eq!(Effect::parse(&bolt.to_json()).unwrap(), bolt);
        let plain = Effect::parse(&Json::parse(r#"{"emitters": [{"rate": 1, "beam": true}]}"#).unwrap()).unwrap();
        assert_eq!(plain.to_json().to_string().matches("taper").count(), 0);
    }

    #[test]
    fn particles_stay_within_the_analytic_reach() {
        let e = effect(FOUNTAIN);
        let (ps, _) = run(&e, 5.0, Placement::at([0.0; 3]), None);
        let reach = e.reach();
        for p in &ps {
            let d = (p.position[0] * p.position[0] + p.position[1] * p.position[1] + p.position[2] * p.position[2]).sqrt();
            assert!(d <= reach, "{d} > {reach}");
        }
        let inst = Instance { effect: &e, params: Params::default(), seed: 1, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: Wind::NONE };
        let (lo, hi) = bounds(&inst, 5.0);
        assert!(lo[1] <= -reach + 1e-4 && hi[1] >= reach - 1e-4);
    }

    #[test]
    fn ballistic_matches_the_no_drag_limit() {
        let (d, v) = ballistic([1.0, 2.0, 0.0], [0.0, -10.0, 0.0], 0.0, 0.5);
        assert_eq!(d, [0.5, 1.0 - 1.25, 0.0]);
        assert_eq!(v, [1.0, -3.0, 0.0]);
        let (d2, _) = ballistic([1.0, 2.0, 0.0], [0.0, -10.0, 0.0], 1e-3, 0.5);
        assert!((d2[1] - d[1]).abs() < 1e-3, "{d2:?}");
    }

    #[test]
    fn thinning_keeps_a_stable_subset() {
        let e = effect(FOUNTAIN);
        let inst = Instance { effect: &e, params: Params::default(), seed: 3, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: Wind::NONE };
        let (mut all, mut half) = (Vec::new(), Vec::new());
        let mut s = EvalStats::default();
        evaluate(&inst, 4.0, &[EmitterPlan::default()], usize::MAX, u64::MAX, &mut all, &mut s);
        let mut sh = EvalStats::default();
        evaluate(&inst, 4.0, &[EmitterPlan { keep: 0.5, ..Default::default() }], usize::MAX, u64::MAX, &mut half, &mut sh);
        assert!(sh.visited * 2 <= s.visited + 2, "thinned emitters visit only what they may keep: {sh:?} vs {s:?}");
        assert_eq!(sh.drawn + sh.thinned, sh.live);
        assert!(half.iter().all(|p| all.contains(p)), "the kept ones are a subset");
        let ratio = sh.drawn as f32 / s.drawn as f32;
        assert!((0.35..0.65).contains(&ratio), "{ratio}");
        // A limit drops the rest (counted).
        let mut few = Vec::new();
        let mut sf = EvalStats::default();
        evaluate(&inst, 4.0, &[EmitterPlan::default()], 10, u64::MAX, &mut few, &mut sf);
        // The output fills, then the emitter stops (the rest is never computed).
        assert_eq!(few.len(), 10);
        assert!(sf.visited < s.visited / 2, "{sf:?} vs {s:?}");
    }

    #[test]
    fn fast_repeating_bursts_thin_across_cycles_and_work_is_capped() {
        // One particle every 1/100 s living 10 s: 1,000 alive, all from separate cycles.
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.01}], "lifetime": 10}]}"#);
        let inst = Instance { effect: &e, params: Params::default(), seed: 3, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: Wind::NONE };
        let (mut all, mut few) = (Vec::new(), Vec::new());
        let (mut s, mut sf) = (EvalStats::default(), EvalStats::default());
        evaluate(&inst, 20.0, &[EmitterPlan::default()], usize::MAX, u64::MAX, &mut all, &mut s);
        assert!((995..=1001).contains(&s.live), "{s:?}");
        evaluate(&inst, 20.0, &[EmitterPlan { keep: 0.01, ..Default::default() }], usize::MAX, u64::MAX, &mut few, &mut sf);
        // Indices visited: the multiples of a power of two (`rarus::stride`), at most twice what
        // is kept (about 10 of 1,000).
        assert!(sf.visited <= 22, "the stride thins across cycles: {sf:?}");
        assert!(few.iter().all(|p| all.contains(p)), "a subset");
        // The caller's work budget stops evaluation mid-emitter.
        let (mut capped, mut sc) = (Vec::new(), EvalStats::default());
        evaluate(&inst, 20.0, &[EmitterPlan::default()], usize::MAX, 100, &mut capped, &mut sc);
        assert!((100..=120).contains(&sc.work), "{sc:?}");
    }

    #[test]
    fn bursts_fire_once_and_end() {
        let e = effect(r#"{"emitters": [{"bursts": [{"time": 0.5, "count": 40}], "lifetime": 1, "direction": "radial", "shape": {"kind": "sphere", "radius": 0.1}, "speed": 1}]}"#);
        assert_eq!(run(&e, 0.4, Placement::at([0.0; 3]), None).1.live, 0);
        let (ps, s) = run(&e, 1.0, Placement::at([0.0; 3]), None);
        assert_eq!(s.live, 40);
        // Radial: every particle moved outward by 0.5 s × 1 m/s.
        for p in &ps {
            let d = (p.position[0] * p.position[0] + p.position[1] * p.position[1] + p.position[2] * p.position[2]).sqrt();
            assert!((0.45..=0.61).contains(&d), "{d}");
        }
        assert_eq!(run(&e, 1.6, Placement::at([0.0; 3]), None).1.live, 0);
    }

    #[test]
    fn collisions_kill_slide_and_stick() {
        let make = |mode: &str| effect(&format!(r#"{{"emitters": [{{"rate": 50, "lifetime": 3, "speed": 0, "gravity": [0, -10, 0], "collide": {{"plane": -1, "mode": "{mode}"}}}}]}}"#));
        let (k, sk) = run(&make("kill"), 3.0, Placement::at([0.0; 3]), None);
        assert!(sk.killed > 0 && k.iter().all(|p| p.position[1] >= -1.0));
        let (s, _) = run(&make("slide"), 3.0, Placement::at([0.0; 3]), None);
        assert!(s.iter().all(|p| p.position[1] >= -1.0) && s.iter().any(|p| p.position[1] == -1.0));
        let (st, _) = run(&make("stick"), 3.0, Placement::at([0.0; 3]), None);
        assert!(st.iter().all(|p| p.position[1] >= -1.0 - 1e-3 && p.stretch == [0.0; 3]));
    }

    #[test]
    fn world_space_particles_stay_where_they_were_born() {
        let e = effect(r#"{"emitters": [{"rate": 20, "lifetime": 2, "space": "world", "speed": 0}]}"#);
        let mut track = Track::new();
        for i in 0..=60 {
            let t = i as f64 / 30.0;
            track.push(t, [t as f32 * 3.0, 0.0, 0.0]);
        }
        let (ps, _) = run(&e, 2.0, Placement::at([6.0, 0.0, 0.0]), Some(&track));
        // Born along the path from x = 0 to 6: spread out behind the emitter.
        let xs: Vec<f32> = ps.iter().map(|p| p.position[0]).collect();
        assert!(xs.iter().any(|x| *x < 2.0) && xs.iter().any(|x| *x > 4.0), "{xs:?}");
        // Local space: all at the emitter.
        let local = effect(r#"{"emitters": [{"rate": 20, "lifetime": 2, "speed": 0}]}"#);
        let (ps, _) = run(&local, 2.0, Placement::at([6.0, 0.0, 0.0]), Some(&track));
        assert!(ps.iter().all(|p| p.position == [6.0, 0.0, 0.0]));
    }

    #[test]
    fn tracks_interpolate_wrap_and_reset() {
        let mut t = Track::new();
        t.push(0.0, [0.0; 3]);
        t.push(1.0, [10.0, 0.0, 0.0]);
        assert_eq!(t.at(0.5, 1.0, [10.0, 0.0, 0.0]), [5.0, 0.0, 0.0]);
        assert_eq!(t.at(-1.0, 1.0, [10.0, 0.0, 0.0]), [0.0; 3]);
        assert_eq!(t.at(1.5, 2.0, [20.0, 0.0, 0.0]), [15.0, 0.0, 0.0], "past the newest sample: towards now");
        for i in 0..300 {
            t.push(2.0 + i as f64, [i as f32; 3]);
        }
        assert_eq!(t.len(), Track::CAPACITY);
        assert_eq!(t.oldest().unwrap().0, 2.0 + (300 - Track::CAPACITY) as f64);
        t.push(0.0, [1.0; 3]);
        assert_eq!(t.len(), 1, "time going back starts over");
    }

    #[test]
    fn flipbooks_and_spin_follow_age() {
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 1}], "lifetime": 2, "flipbook": {"cols": 4, "rows": 2, "fps": 4}, "spin_deg": 90}]}"#);
        let (ps, _) = run(&e, 0.75, Placement::at([0.0; 3]), None);
        assert_eq!(ps[0].frame, 3);
        assert!((ps[0].rotation - 67.5f32.to_radians()).abs() < 1e-5);
        let (ps, _) = run(&e, 1.9, Placement::at([0.0; 3]), None);
        assert_eq!(ps[0].frame, 7);
    }

    #[test]
    fn placement_rotates_and_scales_emission() {
        // A model turned 90° about Z (local +Y → world −X) and scaled 2.
        let m = [0.0, 2.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 5.0, 0.0, 0.0, 1.0];
        let pl = Placement::from_model(&m);
        assert_eq!(pl.scale, 2.0);
        let e = effect(r#"{"emitters": [{"bursts": [{"count": 4}], "lifetime": 2, "speed": 1, "size": 0.5}]}"#);
        let (ps, _) = run(&e, 1.0, pl, None);
        for p in &ps {
            assert!((p.position[0] - 3.0).abs() < 1e-4 && p.position[1].abs() < 1e-4, "{:?}", p.position);
            assert!((p.size - 1.0).abs() < 1e-6);
        }
    }

    /// Timing report: `cargo test --release -p specula-scintilla eval_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing report"]
    #[allow(clippy::disallowed_methods, reason = "a timing report, outside the results")]
    fn eval_cost_by_kind() {
        let base = r##""rate": 2000, "lifetime": [2, 3], "speed": [1, 2], "spread_deg": 40, "gravity": [0, -3, 0], "size": 0.1"##;
        for (label, extra) in [
            ("plain", ""),
            ("noise", r#", "noise": {"strength": 0.3}"#),
            ("stick", r#", "collide": {"plane": -0.5, "mode": "stick"}"#),
            ("noise+stick", r#", "noise": {"strength": 0.3}, "collide": {"plane": -0.5, "mode": "stick"}"#),
            ("kill", r#", "collide": {"plane": -0.5, "mode": "kill"}"#),
        ] {
            let e = effect(&format!(r#"{{"emitters": [{{{base}{extra}}}]}}"#));
            let inst = Instance { effect: &e, params: Params::default(), seed: 3, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: Wind::NONE };
            let mut out = Vec::with_capacity(8000);
            let mut s = EvalStats::default();
            let start = std::time::Instant::now();
            for i in 0..50 {
                out.clear();
                s = EvalStats::default();
                evaluate(&inst, 10.0 + i as f64 / 60.0, &[EmitterPlan::default()], usize::MAX, u64::MAX, &mut out, &mut s);
            }
            let ms = start.elapsed().as_secs_f64() * 1e3 / 50.0;
            eprintln!("{label}: {} drawn, {} visited, work {}: {:.3} ms, {:.1} ns per visit, {:.2} ns per work unit", s.drawn, s.visited, s.work, ms, ms * 1e6 / s.visited as f64, ms * 1e6 / s.work.max(1) as f64);
        }
        // Thinned: visits only.
        let e = effect(&format!(r#"{{"emitters": [{{{base}}}]}}"#));
        let inst = Instance { effect: &e, params: Params::default(), seed: 3, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: Wind::NONE };
        let mut out = Vec::new();
        let mut s = EvalStats::default();
        let start = std::time::Instant::now();
        for i in 0..50 {
            s = EvalStats::default();
            evaluate(&inst, 10.0 + i as f64 / 60.0, &[EmitterPlan { keep: 1.0, ..Default::default() }], 0, u64::MAX, &mut out, &mut s);
        }
        let ms = start.elapsed().as_secs_f64() * 1e3 / 50.0;
        eprintln!("dropped (limit 0): {} visited: {:.1} ns per visit", s.visited, ms * 1e6 / s.visited as f64);
    }

    #[test]
    #[ignore = "timing report"]
    #[allow(clippy::disallowed_methods, reason = "a timing report, outside the results")]
    fn eval_cost_of_5000_particles() {
        let e = effect(r##"{"emitters": [{"rate": 2000, "lifetime": [2, 3], "speed": [1, 2], "spread_deg": 40, "gravity": [0, 1, 0], "drag": 1, "noise": {"strength": 0.3}, "size": [[0, 0.1], [1, 0.3]], "color": [[0, "#ffd27a"], [1, "#c2410c"]]}]}"##);
        let inst = Instance { effect: &e, params: Params::default(), seed: 3, start: 0.0, placement: Placement::at([0.0; 3]), track: None, ground: None, target: None, wind: Wind::NONE };
        let mut out = Vec::with_capacity(8000);
        let mut s = EvalStats::default();
        evaluate(&inst, 10.0, &[EmitterPlan::default()], usize::MAX, u64::MAX, &mut out, &mut s);
        let start = std::time::Instant::now();
        for i in 0..50 {
            out.clear();
            evaluate(&inst, 10.0 + i as f64 / 60.0, &[EmitterPlan::default()], usize::MAX, u64::MAX, &mut out, &mut s);
        }
        eprintln!("evaluate: {} particles in {:.3} ms", out.len(), start.elapsed().as_secs_f64() * 1e3 / 50.0);
        let quiet = effect(r##"{"emitters": [{"rate": 2000, "lifetime": [2, 3], "speed": [1, 2], "spread_deg": 40, "gravity": [0, 1, 0], "drag": 1, "size": [[0, 0.1], [1, 0.3]], "color": [[0, "#ffd27a"], [1, "#c2410c"]]}]}"##);
        let inst = Instance { effect: &quiet, ..inst };
        let start = std::time::Instant::now();
        for i in 0..50 {
            out.clear();
            evaluate(&inst, 10.0 + i as f64 / 60.0, &[EmitterPlan::default()], usize::MAX, u64::MAX, &mut out, &mut s);
        }
        eprintln!("evaluate without noise: {} particles in {:.3} ms", out.len(), start.elapsed().as_secs_f64() * 1e3 / 50.0);
    }
}
