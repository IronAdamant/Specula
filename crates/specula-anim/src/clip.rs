//! Clips: keyframed bone tracks, scalar curves and events, as strict JSON data.
//!
//! ```text
//! { "clip": 1, "name": "flinch", "duration": 0.5, "loop": "once",      // once | loop | ping_pong
//!   "distance": 0,                                       // metres travelled per cycle (speed matching)
//!   "events": [ { "name": "hit", "time": 0.1, "data": "chest" } ],
//!   "tracks": [
//!     { "bone": "chest", "channel": "rotation", "interp": "cubic",     // step | linear | cubic
//!       "times": [0, 0.1, 0.5], "values": [[0, 0, 0], [-25, 0, 8], [0, 0, 0]] },
//!     { "bone": "hips", "channel": "translation", "times": [0, 0.5], "values": [[0, 0, 0], [0, -0.05, 0]] } ],
//!   "curves": [ { "name": "opacity", "times": [0, 0.5], "values": [1, 0] } ] }
//! ```
//!
//! - **Rest-relative values.** Translation is an offset from the bone's rest position, rotation
//!   is applied after the rest rotation (`rest · q`), scale multiplies the rest scale. A clip
//!   therefore fits any rig with the same bone names, and missing tracks mean "rest".
//! - Rotations are `[x, y, z]` Euler degrees (X, then Y, then Z) or a `[x, y, z, w]` quaternion;
//!   scale is a number or `[x, y, z]`.
//! - `cubic` is a Catmull–Rom spline through the keys (tangents from neighbouring keys; looping
//!   clips whose first and last keys sit at 0 and `duration` wrap their end tangents). Every
//!   interpolation returns key values **exactly** at key times.
//! - Strict: unknown fields, unsorted times, duplicate tracks and out-of-range numbers are errors
//!   with a path (`tracks[2].times[4]`) and an [`AnimErrorCode`].

use specula_core::Json;

use crate::error::{err, is_ident, num, vecn, AnimError, AnimErrorCode, Obj};
use crate::math::{qalign, qeuler, qnlerp, qnorm, Q};

/// The clip format version this crate reads.
pub const FORMAT_VERSION: u32 = 1;
pub const MAX_DURATION_S: f32 = 600.0;
pub const MAX_KEYS: usize = 8192;
pub const MAX_TRACKS: usize = 512;
pub const MAX_EVENTS: usize = 1024;
pub const MAX_CURVES: usize = 64;
/// Largest translation offset (m) a key may hold.
pub const MAX_OFFSET_M: f32 = 1000.0;
/// At most this many loop cycles are scanned for events in one step.
pub const MAX_EVENT_CYCLES: i64 = 1024;
/// At most this many event occurrences are reported per step (see `Clip::events_between`).
pub const MAX_EVENTS_PER_STEP: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interp {
    Step,
    Linear,
    Cubic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopMode {
    /// Plays once and holds the last pose.
    Once,
    Loop,
    /// Forwards, then backwards, repeatedly.
    PingPong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Channel {
    Translation,
    Rotation,
    Scale,
}

impl Interp {
    pub fn name(self) -> &'static str {
        match self {
            Interp::Step => "step",
            Interp::Linear => "linear",
            Interp::Cubic => "cubic",
        }
    }
}

impl LoopMode {
    pub fn name(self) -> &'static str {
        match self {
            LoopMode::Once => "once",
            LoopMode::Loop => "loop",
            LoopMode::PingPong => "ping_pong",
        }
    }
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Channel::Translation => "translation",
            Channel::Rotation => "rotation",
            Channel::Scale => "scale",
        }
    }
}

/// Key times and values (`[x, y, z, w]` for rotations, `[x, y, z, 0]` for vectors, `[v, 0, 0, 0]`
/// for curves).
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub interp: Interp,
    pub times: Vec<f32>,
    pub values: Vec<[f32; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub bone: String,
    pub channel: Channel,
    pub keys: Keys,
}

/// A named scalar over time (e.g. `opacity` for a fading death), read by the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub name: String,
    pub keys: Keys,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub name: String,
    /// Seconds from the clip start, 0..=duration.
    pub time: f32,
    /// Free text for the game (e.g. which foot).
    pub data: String,
}

/// Expected ground contact of one foot in a gait clip (`GaitMeta::legs`), checked by `footfalls`.
#[derive(Clone, Debug, PartialEq)]
pub struct FootfallSpec {
    /// Skeleton bone name of the foot (whose tip touches the ground).
    pub bone: String,
    /// Expected touchdown phase in `[0, 1)`.
    pub phase: f32,
    /// Expected duty factor in `(0, 1)`.
    pub duty: f32,
}

/// Gait metadata attached to clips generated with a named pattern or Froude number (or declared
/// on a keyed clip). Read by the `footfalls` and `stride` motion checks; `None` on legacy clips.
#[derive(Clone, Debug, PartialEq)]
pub struct GaitMeta {
    pub pattern: Option<String>,
    pub froude: Option<f32>,
    pub hip_height: Option<f32>,
    pub legs: Vec<FootfallSpec>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub looping: LoopMode,
    /// Metres the creature travels per cycle at rate 1 (0 = in place / not a locomotion clip):
    /// the playback rate that keeps feet planted is `speed / (distance / duration)`.
    pub distance: f32,
    pub tracks: Vec<Track>,
    pub curves: Vec<Curve>,
    /// Sorted by time (stable).
    pub events: Vec<Event>,
    /// What the generator that made the clip says about how it made it (a rate held under what a
    /// part needed): not part of the clip's data, nor of its JSON. It reaches an agent only
    /// through `rolling`: [`crate::checks::check_rolling`] repeats each note in its report's
    /// notes, on a rig with wheels (a rig with none gets no `rolling` and so no note).
    pub notes: Vec<String>,
    /// Optional gait pattern / Froude metadata (present when generated with `pattern`/`froude` or
    /// declared in JSON `"gait"`).
    pub gait: Option<GaitMeta>,
    /// True for clips intentionally off the ground (airborne flight or aquatic swimming):
    /// grounded `foot_sliding`/`floating` checks skip cleanly unless an explicit `[motion.hover]`
    /// band is configured, while `ground_penetration`, `joint_limits`, `loop_seam` and
    /// `root_drift` still run.
    pub off_ground: bool,
}

impl Keys {
    /// The value at `t` (clamped to the first/last key). `wrap`: the clip's duration when the
    /// keys form a closed loop (first key at 0, last at duration), for cubic end tangents.
    pub fn sample(&self, t: f32, rotation: bool, wrap: Option<f32>) -> [f32; 4] {
        let n = self.times.len();
        let v = &self.values;
        if n == 1 || t <= self.times[0] || t.is_nan() {
            return v[0];
        }
        if t >= self.times[n - 1] {
            return v[n - 1];
        }
        let i = self.times.partition_point(|&k| k <= t); // times[i-1] <= t < times[i]
        let (t0, t1) = (self.times[i - 1], self.times[i]);
        let u = (t - t0) / (t1 - t0);
        if u <= 0.0 {
            return v[i - 1];
        }
        let a = v[i - 1];
        match self.interp {
            Interp::Step => a,
            Interp::Linear if rotation => qnlerp(a, v[i], u),
            Interp::Linear => {
                let b = v[i];
                [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u, a[3] + (b[3] - a[3]) * u]
            }
            Interp::Cubic => {
                let al = |q: [f32; 4]| if rotation { qalign(a, q) } else { q };
                let b = al(v[i]);
                let dt = t1 - t0;
                // Neighbours for the finite-difference tangents (wrapping closed loops).
                let closed = wrap.filter(|d| n >= 3 && self.times[0] == 0.0 && self.times[n - 1] == *d);
                let (tp, vp) = if i >= 2 {
                    (self.times[i - 2], al(v[i - 2]))
                } else if let Some(d) = closed {
                    (self.times[n - 2] - d, al(v[n - 2]))
                } else {
                    (t0, a)
                };
                let (tn, vn) = if i + 1 < n {
                    (self.times[i + 1], al(v[i + 1]))
                } else if let Some(d) = closed {
                    (self.times[1] + d, al(v[1]))
                } else {
                    (t1, b)
                };
                let (i0, i1) = (1.0 / (t1 - tp), 1.0 / (tn - t0));
                let m0 = [(b[0] - vp[0]) * i0, (b[1] - vp[1]) * i0, (b[2] - vp[2]) * i0, (b[3] - vp[3]) * i0];
                let m1 = [(vn[0] - a[0]) * i1, (vn[1] - a[1]) * i1, (vn[2] - a[2]) * i1, (vn[3] - a[3]) * i1];
                let (u2, u3) = (u * u, u * u * u);
                let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
                let h10 = u3 - 2.0 * u2 + u;
                let h01 = -2.0 * u3 + 3.0 * u2;
                let h11 = u3 - u2;
                let mut out = [0.0f32; 4];
                for c in 0..4 {
                    out[c] = h00 * a[c] + h10 * dt * m0[c] + h01 * b[c] + h11 * dt * m1[c];
                }
                if rotation {
                    qnorm(out)
                } else {
                    out
                }
            }
        }
    }

    /// The most a rotation track turns between `t0` and `t1` (`t0 ≤ t1`) as [`Keys::sample`] plays
    /// it with the same `wrap`, in radians of rotation: an upper bound on the length of the path
    /// its rotation takes (`rolling` uses it to know that a wheel turns under half a turn across
    /// its interval). Over each key interval the window covers, from `u_a` to `u_b` of it:
    /// - `step`: the jump at each key inside `(t0, t1]`, the angle between the two keys;
    /// - `linear` (nlerp): exact, `2 (α(u_b) − α(u_a))` with `α(u) = atan2(u sin φ, 1 − u + u cos φ)`,
    ///   φ the angle between the two (aligned) keys as unit quaternions: nlerp moves along their
    ///   great arc, monotonically;
    /// - `cubic`: the curve `h(u) = c₀ + c₁u + c₂u² + c₃u³` before it is normalised (the same
    ///   Catmull–Rom tangents as `sample`, in f64), whose normalised path on the unit sphere is at
    ///   most `∫|h′|/|h|`: with `M = |c₁| + 2|c₂|u_b + 3|c₃|u_b²` (at least `|h′|` on `[0, u_b]`)
    ///   and `m = |h(u_a)| − M (u_b − u_a)` (at most `|h|` there), `2 M (u_b − u_a) / m`, or
    ///   infinity where `m ≤ 0`.
    ///
    /// (A rotation's angle is twice the arc its unit quaternion travels.) The f64 arithmetic
    /// from the f32 keys differs from `sample`'s f32 by rounding (about 10⁻⁷ of the angle).
    ///
    /// **It also gives its least h** (docs/design/EXEMPLARIA.md, "The rolling check's limit", D1:
    /// `h_i`, the least length of the unnormalised sample over the window, by which a key's
    /// rounding is divided where the sample is normalised): `linear`, over each interval the
    /// window covers, `√((1 + |a·b|)/2)` (the chord's midpoint, a and b its keys made unit);
    /// `cubic`, the least `m` above (where `m ≤ 0` the turn is infinite and h that `m`); `step`,
    /// 1; and 1 for a part of the window where a key is held (before the first key, after the
    /// last, a track of one key), whose sample is that key made unit.
    pub fn turned_at_most(&self, t0: f32, t1: f32, wrap: Option<f32>) -> Turned {
        let n = self.times.len();
        if n < 2 || t1 <= self.times[0] || t0 >= self.times[n - 1] {
            return Turned { most: 0.0, least_h: 1.0 };
        }
        // A part of the window outside the keyed span holds a key: h 1 there.
        let mut least_h: f64 = if t0 < self.times[0] || t1 > self.times[n - 1] { 1.0 } else { f64::INFINITY };
        let q = |i: usize| self.values[i].map(f64::from);
        let mut sum = 0.0;
        if self.interp == Interp::Step {
            // The value is keys[j] from times[j] on: a jump at each key time inside (t0, t1].
            let first = self.times.partition_point(|&k| k <= t0).max(1);
            for (j, &tj) in self.times.iter().enumerate().skip(first) {
                if tj > t1 {
                    break;
                }
                sum += rotation_between(q(j - 1), q(j));
            }
            return Turned { most: sum, least_h: 1.0 };
        }
        // The key intervals [times[i-1], times[i]] that overlap (t0, t1).
        let first = self.times.partition_point(|&k| k <= t0).max(1);
        for i in first..n {
            let (ka, kb) = (self.times[i - 1], self.times[i]);
            if ka >= t1 {
                break;
            }
            let (lo, hi) = (t0.max(ka), t1.min(kb));
            if hi <= lo {
                continue;
            }
            let span = f64::from(kb) - f64::from(ka);
            let (ua, ub) = ((f64::from(lo) - f64::from(ka)) / span, (f64::from(hi) - f64::from(ka)) / span);
            sum += match self.interp {
                Interp::Cubic => {
                    let c = self.cubic_coefficients(i, wrap, true);
                    let norm = |v: [f64; 4]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2] + v[3] * v[3]).sqrt();
                    let most = norm(c[1]) + 2.0 * norm(c[2]) * ub + 3.0 * norm(c[3]) * ub * ub;
                    let at = std::array::from_fn(|k| c[0][k] + ua * (c[1][k] + ua * (c[2][k] + ua * c[3][k])));
                    let least = norm(at) - most * (ub - ua);
                    least_h = least_h.min(least);
                    if least <= 0.0 {
                        return Turned { most: f64::INFINITY, least_h };
                    }
                    2.0 * most * (ub - ua) / least
                }
                _ => {
                    // nlerp: the angle from a along the great arc to b.
                    let unit = |v: [f64; 4]| {
                        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2] + v[3] * v[3]).sqrt();
                        v.map(|x| x / l)
                    };
                    let a = unit(q(i - 1));
                    let mut b = unit(q(i));
                    if (0..4).map(|k| a[k] * b[k]).sum::<f64>() < 0.0 {
                        b = b.map(|x| -x);
                    }
                    let cos = (0..4).map(|k| a[k] * b[k]).sum::<f64>();
                    // The chord's midpoint, the least length of `a + (b − a)u` (cos is |a·b|).
                    least_h = least_h.min(((1.0 + cos) / 2.0).sqrt());
                    let sin = (0..4).map(|k| (b[k] - cos * a[k]) * (b[k] - cos * a[k])).sum::<f64>().sqrt();
                    let alpha = |u: f64| specula_core::dmath::atan2_f64(u * sin, 1.0 - u + u * cos);
                    2.0 * (alpha(ub) - alpha(ua))
                }
            };
        }
        Turned { most: sum, least_h: if least_h.is_finite() { least_h } else { 1.0 } }
    }

    /// `D_i` of the rolling check's rotation term (docs/design/EXEMPLARIA.md, "The rolling
    /// check's limit", D1): how much the keys' rounding can change across the window `[t0, t1]`,
    /// no unit. `linear` and `cubic`: `min(W′ Σ_s len_s/Δk_s, 2 W)` over the key intervals s the
    /// window overlaps (len_s the overlap, Δk_s the interval's length; a window before the first
    /// key or after the last adds nothing), W and W′ by [`Interp::weights`]; `step`: 2 when a key
    /// time lies in `(t0, t1]`, else 0; a track of one key: 0.
    pub fn error_change(&self, t0: f32, t1: f32) -> f64 {
        let n = self.times.len();
        if n < 2 {
            return 0.0;
        }
        if self.interp == Interp::Step {
            return if self.times.iter().any(|&k| k > t0 && k <= t1) { 2.0 } else { 0.0 };
        }
        let (w, w_rate) = self.interp.weights();
        let mut share = 0.0f64;
        for i in 1..n {
            let (ka, kb) = (f64::from(self.times[i - 1]), f64::from(self.times[i]));
            let (lo, hi) = (f64::from(t0).max(ka), f64::from(t1).min(kb));
            if hi > lo && kb > ka {
                share += (hi - lo) / (kb - ka);
            }
        }
        (w_rate * share).min(2.0 * w)
    }
}

/// What [`Keys::turned_at_most`] gives over a window: the most the track turns (rad) and the
/// least length of its unnormalised sample there (`h_i`, D1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub most: f64,
    pub least_h: f64,
}

impl Interp {
    /// `(W, W′)` of the rolling check's rotation term (D1): the most `Σ |w_m(u)|` over u of the
    /// weights by which a sample combines the keys it reads, and the most `Σ |dw_m/du|`. Linear
    /// `(1, 2)`; cubic (Catmull–Rom, the neighbours' weights included) `(1.5, 4)`; step `(1, 0)`
    /// (its D is read from its jumps, not from W′).
    pub fn weights(self) -> (f64, f64) {
        match self {
            Interp::Linear => (1.0, 2.0),
            Interp::Cubic => (1.5, 4.0),
            Interp::Step => (1.0, 0.0),
        }
    }
}

impl Keys {

    /// The value [`Keys::sample`] plays at `t`, read in f64 (docs/design/EXEMPLARIA.md, "The
    /// rolling check's limit", D1 and build item 3): every decision the player takes is taken as
    /// it takes it, in f32, and the arithmetic after them is done in f64 from the stored keys.
    ///
    /// - **Decided in f32, as the player decides:** a track of one key, a time at or before the
    ///   first key or NaN, at or after the last; which key interval (`times[i-1] ≤ t < times[i]`,
    ///   compared in f32); `u ≤ 0` on the player's own f32 `u = (t − t₀)/(t₁ − t₀)`; whether the
    ///   closed loop's tangents wrap (`wrap`, three keys or more, the first at 0 and the last at
    ///   the duration, compared in f32); **which hemisphere** a key is taken in, by the f32
    ///   [`qdot`](crate::math::qdot) summed left to right as [`qalign`] takes it (never a dot taken
    ///   in f64: for keys about 180° apart the two can disagree, and the reading would then turn
    ///   the other way round); and, for a rotation, the near-zero case of the normalisation
    ///   (`|q|² ≤ 10⁻²⁴`: the identity), read here on the f64 value (it is never met where a
    ///   wheel is judged: a sample that short is read as too fast).
    /// - **In f64:** `u` from the f32 times, `(t − t₀)/(t₁ − t₀)` with each widened (not the
    ///   player's f32 `u` widened); linear: `a + (b − a)u`, then made unit for a rotation (nlerp,
    ///   as the player's); cubic: the curve [`Keys::sample`] plays, with its tangents as
    ///   `cubic_coefficients` takes them, evaluated as `c₀ + u(c₁ + u(c₂ + u c₃))`, then made unit
    ///   for a rotation; step: the key.
    /// - **Where the player returns a stored key as it is, a rotation is made unit here** (a stated
    ///   divergence: it changes the key's length, not the rotation it stands for): a track of one
    ///   key, the clamped ends, `u ≤ 0` and a step track. Translations and scales are the stored
    ///   values widened.
    ///
    /// `rotation` and `wrap` are [`Keys::sample`]'s. `rolling` reads it, through
    /// [`crate::checks::chain_pose_f64`] (build item 5).
    pub fn sample_f64(&self, t: f32, rotation: bool, wrap: Option<f32>) -> [f64; 4] {
        let n = self.times.len();
        let v = &self.values;
        let held = |q: [f32; 4]| {
            let q = q.map(f64::from);
            if rotation {
                unit64(q)
            } else {
                q
            }
        };
        if n == 1 || t <= self.times[0] || t.is_nan() {
            return held(v[0]);
        }
        if t >= self.times[n - 1] {
            return held(v[n - 1]);
        }
        let i = self.times.partition_point(|&k| k <= t); // times[i-1] <= t < times[i], in f32
        let (t0, t1) = (self.times[i - 1], self.times[i]);
        // The player's own u decides `u <= 0`; the arithmetic's u is the f32 times' in f64.
        if (t - t0) / (t1 - t0) <= 0.0 {
            return held(v[i - 1]);
        }
        let u = (f64::from(t) - f64::from(t0)) / (f64::from(t1) - f64::from(t0));
        let out: [f64; 4] = match self.interp {
            Interp::Step => return held(v[i - 1]),
            Interp::Linear => {
                // nlerp, as `qnlerp`: the second key in the first's hemisphere by the f32 dot.
                let (a, b) = (v[i - 1].map(f64::from), if rotation { qalign(v[i - 1], v[i]) } else { v[i] }.map(f64::from));
                std::array::from_fn(|c| a[c] + (b[c] - a[c]) * u)
            }
            Interp::Cubic => {
                let c = self.cubic_coefficients(i, wrap, rotation);
                std::array::from_fn(|k| c[0][k] + u * (c[1][k] + u * (c[2][k] + u * c[3][k])))
            }
        };
        if rotation {
            unit64(out)
        } else {
            out
        }
    }

    /// The coefficients `c₀..c₃` of the cubic `sample` plays over key interval `i` (from key
    /// `i - 1` to key `i`) before it is normalised, in f64, for `u` from 0 to 1. For a rotation
    /// (`rotation`) the second key and the neighbours are taken in the first key's hemisphere,
    /// decided by the f32 dot as `sample` decides it; a translation or a scale is taken as stored.
    fn cubic_coefficients(&self, i: usize, wrap: Option<f32>, rotation: bool) -> [[f64; 4]; 4] {
        let n = self.times.len();
        let v = &self.values;
        let a = v[i - 1];
        let al = |q: [f32; 4]| if rotation { qalign(a, q) } else { q };
        let b = al(v[i]);
        let (t0, t1) = (self.times[i - 1], self.times[i]);
        let closed = wrap.filter(|d| n >= 3 && self.times[0] == 0.0 && self.times[n - 1] == *d);
        let (tp, vp) = if i >= 2 {
            (self.times[i - 2], al(v[i - 2]))
        } else if let Some(d) = closed {
            (self.times[n - 2] - d, al(v[n - 2]))
        } else {
            (t0, a)
        };
        let (tn, vn) = if i + 1 < n {
            (self.times[i + 1], al(v[i + 1]))
        } else if let Some(d) = closed {
            (self.times[1] + d, al(v[1]))
        } else {
            (t1, b)
        };
        let f = |x: f32| f64::from(x);
        let dt = f(t1) - f(t0);
        let (i0, i1) = (dt / (f(t1) - f(tp)), dt / (f(tn) - f(t0)));
        let mut c = [[0.0f64; 4]; 4];
        for k in 0..4 {
            let (a, b) = (f(a[k]), f(b[k]));
            let (m0, m1) = ((b - f(vp[k])) * i0, (f(vn[k]) - a) * i1);
            c[0][k] = a;
            c[1][k] = m0;
            c[2][k] = 3.0 * (b - a) - 2.0 * m0 - m1;
            c[3][k] = 2.0 * (a - b) + m0 + m1;
        }
        c
    }
}

/// `q` made unit in f64, as [`qnorm`] does in f32 (a quaternion with `|q|² ≤ 10⁻²⁴` becomes the
/// identity).
fn unit64(q: [f64; 4]) -> [f64; 4] {
    let l2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if l2 <= 1e-24 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let l = l2.sqrt();
    q.map(|x| x / l)
}

/// The angle of the rotation from unit quaternion `a` to `b` (radians, 0 to π).
fn rotation_between(a: [f64; 4], b: [f64; 4]) -> f64 {
    let dot: f64 = (0..4).map(|i| a[i] * b[i]).sum();
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    let (mut diff, mut sum) = (0.0f64, 0.0f64);
    for i in 0..4 {
        let (x, y) = (a[i], s * b[i]);
        diff += (y - x) * (y - x);
        sum += (y + x) * (y + x);
    }
    4.0 * specula_core::dmath::atan2_f64(diff.sqrt(), sum.sqrt())
}

impl Clip {
    /// Parses and validates a clip from JSON text.
    pub fn parse(text: &str) -> Result<Clip, AnimError> {
        let json = Json::parse(text).map_err(|e| {
            let mut er = err("", AnimErrorCode::Json, e.message.clone());
            er.offset = Some(e.offset);
            er
        })?;
        Clip::from_json(&json, "")
    }

    /// Parses a clip object at `path` (for clips embedded in other files).
    pub fn from_json(v: &Json, path: &str) -> Result<Clip, AnimError> {
        let mut o = Obj::new(v, path, "a clip")?;
        if let Some(ver) = o.get("clip") {
            if ver.as_f64() != Some(FORMAT_VERSION as f64) {
                return Err(err(&o.at("clip"), AnimErrorCode::OutOfRange, format!("unsupported clip format (this build reads {FORMAT_VERSION})")));
            }
        }
        // Generator specs embedded in anim sets carry `"kind": "clip"`.
        if let Some(k) = o.str("kind")? {
            if k != "clip" {
                return Err(err(&o.at("kind"), AnimErrorCode::UnknownName, "a keyed clip has kind \"clip\""));
            }
        }
        let name = o.req_str("name")?.to_string();
        let duration = o.req_num("duration", 1e-3, MAX_DURATION_S)?;
        let looping = match o.str("loop")? {
            None | Some("once") => LoopMode::Once,
            Some("loop") => LoopMode::Loop,
            Some("ping_pong") => LoopMode::PingPong,
            Some(other) => return Err(err(&o.at("loop"), AnimErrorCode::UnknownName, format!("unknown loop mode '{other}' (once, loop, ping_pong)"))),
        };
        let distance = o.num("distance", 0.0, 0.0, 1000.0)?;
        if o.get("off_ground").is_some() {
            return Err(err(
                &o.at("off_ground"),
                AnimErrorCode::UnknownName,
                "\"off_ground\" is engine-derived only (set by airborne/aquatic generators) and cannot be set in clip JSON",
            ));
        }
        let mut clip = Clip { name, duration, looping, distance, tracks: Vec::new(), curves: Vec::new(), events: Vec::new(), notes: Vec::new(), gait: None, off_ground: false };
        if let Some(items) = o.arr("tracks")? {
            if items.len() > MAX_TRACKS {
                return Err(err(&o.at("tracks"), AnimErrorCode::Limit, format!("{} tracks; at most {MAX_TRACKS}", items.len())).with_numbers(items.len() as f64, MAX_TRACKS as f64));
            }
            for (i, t) in items.iter().enumerate() {
                clip.tracks.push(parse_track(t, &format!("{}[{i}]", o.at("tracks")), duration)?);
            }
        }
        if let Some(items) = o.arr("curves")? {
            if items.len() > MAX_CURVES {
                return Err(err(&o.at("curves"), AnimErrorCode::Limit, format!("{} curves; at most {MAX_CURVES}", items.len())));
            }
            for (i, c) in items.iter().enumerate() {
                let p = format!("{}[{i}]", o.at("curves"));
                let mut co = Obj::new(c, &p, "a curve")?;
                let name = co.req_str("name")?.to_string();
                let keys = parse_keys(&mut co, duration, |v, p| Ok([num(v, p, -1e6, 1e6)?, 0.0, 0.0, 0.0]))?;
                co.finish("name, interp, times, values")?;
                clip.curves.push(Curve { name, keys });
            }
        }
        if let Some(items) = o.arr("events")? {
            if items.len() > MAX_EVENTS {
                return Err(err(&o.at("events"), AnimErrorCode::Limit, format!("{} events; at most {MAX_EVENTS}", items.len())));
            }
            for (i, ev) in items.iter().enumerate() {
                let p = format!("{}[{i}]", o.at("events"));
                let mut eo = Obj::new(ev, &p, "an event")?;
                let name = eo.req_str("name")?.to_string();
                let time = eo.req_num("time", 0.0, duration)?;
                let data = eo.str("data")?.unwrap_or("").to_string();
                eo.finish("name, time, data")?;
                clip.events.push(Event { name, time, data });
            }
        }
        if let Some(gv) = o.get("gait") {
            let gp = o.at("gait");
            let mut go = Obj::new(gv, &gp, "gait metadata")?;
            let pattern = go.str("pattern")?.map(str::to_string);
            let froude = match go.get("froude") {
                Some(v) => Some(num(v, &go.at("froude"), 0.005, 50.0)?),
                None => None,
            };
            let hip_height = match go.get("hip_height") {
                Some(v) => Some(num(v, &go.at("hip_height"), 0.001, 1000.0)?),
                None => None,
            };
            let mut legs = Vec::new();
            if let Some(items) = go.arr("legs")? {
                if items.len() > crate::gen::MAX_LIMBS {
                    return Err(err(&go.at("legs"), AnimErrorCode::Limit, format!("{} legs; at most {}", items.len(), crate::gen::MAX_LIMBS)));
                }
                for (i, lv) in items.iter().enumerate() {
                    let lp = format!("{}[{i}]", go.at("legs"));
                    let mut lo = Obj::new(lv, &lp, "a footfall spec")?;
                    let bone = lo.req_str("bone")?.to_string();
                    let phase = lo.req_num("phase", 0.0, 1.0)?;
                    let duty = lo.req_num("duty", 0.05, 0.98)?;
                    lo.finish("bone, phase, duty")?;
                    legs.push(FootfallSpec { bone, phase: if phase >= 1.0 { 0.0 } else { phase }, duty });
                }
            }
            go.finish("pattern, froude, hip_height, legs")?;
            clip.gait = Some(GaitMeta { pattern, froude, hip_height, legs });
        }
        o.finish("clip, kind, name, duration, loop, distance, tracks, curves, events, gait")?;
        clip.sort_events();
        clip.validate().map_err(|e| e.under(path))?;
        Ok(clip)
    }

    /// Sorts events by time (stable, so equal times keep their order).
    pub fn sort_events(&mut self) {
        self.events.sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    /// Checks every rule `parse` enforces; use it on clips built in code.
    pub fn validate(&self) -> Result<(), AnimError> {
        if self.name.is_empty() {
            return Err(err("name", AnimErrorCode::MissingField, "a clip needs a name"));
        }
        if !(self.duration > 0.0 && self.duration <= MAX_DURATION_S) {
            return Err(err("duration", AnimErrorCode::OutOfRange, format!("{} is outside (0, {MAX_DURATION_S}] s", self.duration)));
        }
        if !(self.distance >= 0.0 && self.distance <= 1000.0) {
            return Err(err("distance", AnimErrorCode::OutOfRange, "distance must be 0..1000 m"));
        }
        if self.tracks.len() > MAX_TRACKS {
            return Err(err("tracks", AnimErrorCode::Limit, format!("{} tracks; at most {MAX_TRACKS}", self.tracks.len())));
        }
        for (i, t) in self.tracks.iter().enumerate() {
            let p = format!("tracks[{i}]");
            if self.tracks[..i].iter().any(|o| o.bone == t.bone && o.channel == t.channel) {
                return Err(err(&p, AnimErrorCode::Duplicate, format!("a second {} track for '{}'", t.channel.name(), t.bone)));
            }
            validate_keys(&t.keys, &p, self.duration)?;
            for (k, v) in t.keys.values.iter().enumerate() {
                let vp = format!("{p}.values[{k}]");
                let ok = match t.channel {
                    Channel::Translation => v[..3].iter().all(|x| x.abs() <= MAX_OFFSET_M),
                    Channel::Scale => v[..3].iter().all(|x| (0.0..=100.0).contains(x)),
                    Channel::Rotation => v.iter().all(|x| x.is_finite()) && ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2] + v[3] * v[3]) - 1.0).abs() < 1e-3,
                };
                if !ok {
                    return Err(err(&vp, AnimErrorCode::OutOfRange, format!("{} value {v:?} is out of range", t.channel.name())));
                }
            }
        }
        for (i, c) in self.curves.iter().enumerate() {
            let p = format!("curves[{i}]");
            if !is_ident(&c.name) {
                return Err(err(&format!("{p}.name"), AnimErrorCode::WrongType, "curve names are identifiers"));
            }
            if self.curves[..i].iter().any(|o| o.name == c.name) {
                return Err(err(&format!("{p}.name"), AnimErrorCode::Duplicate, format!("a second curve '{}'", c.name)));
            }
            validate_keys(&c.keys, &p, self.duration)?;
        }
        if self.events.len() > MAX_EVENTS {
            return Err(err("events", AnimErrorCode::Limit, format!("{} events; at most {MAX_EVENTS}", self.events.len())));
        }
        for (i, e) in self.events.iter().enumerate() {
            if e.name.is_empty() || !(0.0..=self.duration).contains(&e.time) {
                return Err(err(&format!("events[{i}]"), AnimErrorCode::OutOfRange, format!("event '{}' at {} s is outside 0..{} s (or unnamed)", e.name, e.time, self.duration)));
            }
            if i > 0 && self.events[i - 1].time > e.time {
                return Err(err(&format!("events[{i}]"), AnimErrorCode::NotIncreasing, "events must be sorted by time"));
            }
        }
        if let Some(g) = &self.gait {
            if let Some(pat) = &g.pattern {
                if crate::gait_patterns::pattern(pat).is_none() {
                    return Err(err("gait.pattern", AnimErrorCode::UnknownName, format!("unknown gait pattern '{pat}' ({})", crate::gait_patterns::pattern_names())));
                }
            }
            if let Some(fr) = g.froude {
                if !(0.005..=50.0).contains(&fr) {
                    return Err(err("gait.froude", AnimErrorCode::OutOfRange, format!("froude {fr} is outside 0.005..50")));
                }
            }
            if let Some(h) = g.hip_height {
                if !(0.001..=1000.0).contains(&h) {
                    return Err(err("gait.hip_height", AnimErrorCode::OutOfRange, format!("hip_height {h} is outside 0.001..1000")));
                }
            }
            if g.legs.len() > crate::gen::MAX_LIMBS {
                return Err(err("gait.legs", AnimErrorCode::Limit, format!("{} legs; at most {}", g.legs.len(), crate::gen::MAX_LIMBS)));
            }
            for (i, l) in g.legs.iter().enumerate() {
                if l.bone.is_empty() || !(0.0..1.0).contains(&l.phase) || !(0.05..=0.98).contains(&l.duty) {
                    return Err(err(&format!("gait.legs[{i}]"), AnimErrorCode::OutOfRange, "footfall needs bone, phase in [0, 1) and duty in 0.05..0.98"));
                }
            }
        }
        Ok(())
    }

    /// Ground speed (m/s) at rate 1, from `distance`.
    pub fn speed(&self) -> f32 {
        self.distance / self.duration
    }

    /// The `duration` to use as the cubic wrap, if this clip loops.
    pub fn wrap(&self) -> Option<f32> {
        (self.looping == LoopMode::Loop).then_some(self.duration)
    }

    /// Clip-local time for an unwrapped playhead `u` ≥ 0 (seconds since the clip started).
    pub fn local_time(&self, u: f64) -> f32 {
        let d = self.duration as f64;
        let u = u.max(0.0);
        match self.looping {
            LoopMode::Once => u.min(d) as f32,
            LoopMode::Loop => {
                let r = (u - specula_core::dmath::floor_f64(u / d) * d) as f32;
                if r >= self.duration || r < 0.0 {
                    0.0
                } else {
                    r
                }
            }
            LoopMode::PingPong => {
                let c = specula_core::dmath::floor_f64(u / d);
                let r = (u - c * d).clamp(0.0, d);
                let even = (c as i64) % 2 == 0;
                (if even { r } else { d - r }) as f32
            }
        }
    }

    /// Indices of the events the playhead crosses moving from `u0` to `u1` (unwrapped seconds,
    /// `u1 ≥ u0`), appended to `out` as `(event index, cycle)` in time order, without allocating
    /// beyond `out`'s growth.
    ///
    /// - An occurrence at unwrapped time `a` fires when `u0 ≤ a < u1`, so each fires exactly once
    ///   however the movement is split into steps.
    /// - `once` clips: events at exactly `duration` fire in the step that **reaches** the end
    ///   (`u0 < duration ≤ u1`), so they arrive together with `finished()`.
    /// - `loop` clips: an event at `duration` fires at the end of each cycle (not at its start).
    /// - `ping_pong` clips: an event at 0 or `duration` fires once per turnaround.
    ///
    /// At most [`MAX_EVENTS_PER_STEP`] occurrences are reported per call; returns `true` if more
    /// were crossed and dropped (a huge step or an event flood).
    pub fn events_between(&self, u0: f64, u1: f64, out: &mut Vec<(u16, u32)>) -> bool {
        if self.events.is_empty() || u1.is_nan() || u0.is_nan() || u1 <= u0 {
            return false;
        }
        let d = self.duration as f64;
        let mut n = 0usize;
        // Pushes one occurrence; false once the cap is hit.
        let mut push = |i: usize, c: i64, out: &mut Vec<(u16, u32)>| -> bool {
            if n == MAX_EVENTS_PER_STEP {
                return false;
            }
            n += 1;
            out.push((i as u16, c.max(0) as u32));
            true
        };
        match self.looping {
            LoopMode::Once => {
                for (i, e) in self.events.iter().enumerate() {
                    let a = e.time as f64;
                    let hit = if a >= d { u0 < d && d <= u1 } else { a >= u0 && a < u1 };
                    if hit && !push(i, 0, out) {
                        return true;
                    }
                }
            }
            LoopMode::Loop | LoopMode::PingPong => {
                // Start one cycle early: an end-of-cycle occurrence of cycle c0−1 sits at c0·d.
                let c0 = (specula_core::dmath::floor_f64(u0 / d) as i64 - 1).max(0);
                let c_last = specula_core::dmath::floor_f64(u1 / d) as i64;
                let c1 = c_last.min(c0 + MAX_EVENT_CYCLES);
                for c in c0..=c1 {
                    let base = c as f64 * d;
                    let backward = self.looping == LoopMode::PingPong && c % 2 == 1;
                    let count = self.events.len();
                    for k in 0..count {
                        // Backward ping-pong cycles meet events in reverse clip order.
                        let i = if backward { count - 1 - k } else { k };
                        let e = self.events[i].time as f64;
                        if self.looping == LoopMode::PingPong {
                            // Turnarounds: the end of one cycle is the start of the next.
                            if (backward && e >= d) || (!backward && c > 0 && e <= 0.0) {
                                continue;
                            }
                        }
                        let a = base + if backward { d - e } else { e };
                        if a >= u0 && a < u1 && !push(i, c, out) {
                            return true;
                        }
                    }
                }
                if c1 < c_last {
                    return true;
                }
            }
        }
        false
    }

    /// The clip as JSON (rotations as quaternions); `Clip::from_json` reads it back identically.
    pub fn to_json(&self) -> Json {
        let keys_json = |k: &Keys, width: usize| -> Vec<(&'static str, Json)> {
            vec![
                ("interp", Json::Str(k.interp.name().into())),
                ("times", Json::arr(k.times.iter().map(|t| Json::Num(*t as f64)))),
                (
                    "values",
                    Json::arr(k.values.iter().map(|v| if width == 1 { Json::Num(v[0] as f64) } else { Json::arr(v[..width].iter().map(|x| Json::Num(*x as f64))) })),
                ),
            ]
        };
        let tracks = self.tracks.iter().map(|t| {
            let mut pairs = vec![("bone", Json::Str(t.bone.clone())), ("channel", Json::Str(t.channel.name().into()))];
            pairs.extend(keys_json(&t.keys, if t.channel == Channel::Rotation { 4 } else { 3 }));
            Json::obj(pairs)
        });
        let curves = self.curves.iter().map(|c| {
            let mut pairs = vec![("name", Json::Str(c.name.clone()))];
            pairs.extend(keys_json(&c.keys, 1));
            Json::obj(pairs)
        });
        let events = self.events.iter().map(|e| {
            let mut pairs = vec![("name", Json::Str(e.name.clone())), ("time", Json::Num(e.time as f64))];
            if !e.data.is_empty() {
                pairs.push(("data", Json::Str(e.data.clone())));
            }
            Json::obj(pairs)
        });
        let mut out = vec![
            ("clip", Json::Num(FORMAT_VERSION as f64)),
            ("name", Json::Str(self.name.clone())),
            ("duration", Json::Num(self.duration as f64)),
            ("loop", Json::Str(self.looping.name().into())),
            ("distance", Json::Num(self.distance as f64)),
            ("events", Json::arr(events)),
            ("tracks", Json::arr(tracks)),
            ("curves", Json::arr(curves)),
        ];
        // `off_ground` is engine-derived only (from airborne/aquatic generators) and is never
        // serialized into or accepted from clip JSON so hand-keyed clips cannot spoof it.
        if let Some(g) = &self.gait {
            let mut gp = Vec::new();
            if let Some(pat) = &g.pattern {
                gp.push(("pattern", Json::Str(pat.clone())));
            }
            if let Some(fr) = g.froude {
                gp.push(("froude", Json::Num(fr as f64)));
            }
            if let Some(h) = g.hip_height {
                gp.push(("hip_height", Json::Num(h as f64)));
            }
            if !g.legs.is_empty() {
                gp.push((
                    "legs",
                    Json::arr(g.legs.iter().map(|l| {
                        Json::obj([
                            ("bone", Json::Str(l.bone.clone())),
                            ("phase", Json::Num(l.phase as f64)),
                            ("duty", Json::Num(l.duty as f64)),
                        ])
                    })),
                ));
            }
            out.push(("gait", Json::obj(gp)));
        }
        Json::obj(out)
    }
}

fn parse_track(v: &Json, path: &str, duration: f32) -> Result<Track, AnimError> {
    let mut o = Obj::new(v, path, "a track")?;
    let bone = o.req_str("bone")?.to_string();
    let channel = match o.req_str("channel")? {
        "translation" => Channel::Translation,
        "rotation" => Channel::Rotation,
        "scale" => Channel::Scale,
        other => return Err(err(&o.at("channel"), AnimErrorCode::UnknownName, format!("unknown channel '{other}' (translation, rotation, scale)"))),
    };
    let keys = parse_keys(&mut o, duration, |v, p| match channel {
        Channel::Translation => {
            let t: [f32; 3] = vecn(v, p, -MAX_OFFSET_M, MAX_OFFSET_M)?;
            Ok([t[0], t[1], t[2], 0.0])
        }
        Channel::Scale => match v {
            Json::Num(_) => {
                let s = num(v, p, 0.0, 100.0)?;
                Ok([s, s, s, 0.0])
            }
            _ => {
                let s: [f32; 3] = vecn(v, p, 0.0, 100.0)?;
                Ok([s[0], s[1], s[2], 0.0])
            }
        },
        Channel::Rotation => match v.as_array().map(|a| a.len()) {
            Some(3) => Ok(qeuler(vecn(v, p, -36_000.0, 36_000.0)?)),
            Some(4) => {
                let q: [f32; 4] = vecn(v, p, -1e3, 1e3)?;
                let l2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
                if l2 < 1e-12 {
                    return Err(err(p, AnimErrorCode::OutOfRange, "a zero quaternion is not a rotation"));
                }
                // Already-unit quaternions keep their exact bits (lossless round trips).
                Ok(if (l2 - 1.0).abs() > 1e-6 { qnorm(q) } else { q })
            }
            _ => Err(err(p, AnimErrorCode::WrongType, "a rotation is [x, y, z] Euler degrees or an [x, y, z, w] quaternion")),
        },
    })?;
    o.finish("bone, channel, interp, times, values")?;
    Ok(Track { bone, channel, keys })
}

fn parse_keys(o: &mut Obj, duration: f32, value: impl Fn(&Json, &str) -> Result<[f32; 4], AnimError>) -> Result<Keys, AnimError> {
    let interp = match o.str("interp")? {
        None | Some("linear") => Interp::Linear,
        Some("step") => Interp::Step,
        Some("cubic") => Interp::Cubic,
        Some(other) => return Err(err(&o.at("interp"), AnimErrorCode::UnknownName, format!("unknown interp '{other}' (step, linear, cubic)"))),
    };
    let tp = o.at("times");
    let vp = o.at("values");
    let times_j = o.req("times")?.as_array().ok_or_else(|| err(&tp, AnimErrorCode::WrongType, "expected a list of key times (s)"))?;
    let values_j = o.req("values")?.as_array().ok_or_else(|| err(&vp, AnimErrorCode::WrongType, "expected a list of key values"))?;
    if times_j.is_empty() {
        return Err(err(&tp, AnimErrorCode::MissingField, "at least one key"));
    }
    if times_j.len() > MAX_KEYS {
        return Err(err(&tp, AnimErrorCode::Limit, format!("{} keys; at most {MAX_KEYS}", times_j.len())).with_numbers(times_j.len() as f64, MAX_KEYS as f64));
    }
    if values_j.len() != times_j.len() {
        return Err(err(&vp, AnimErrorCode::WrongType, format!("{} values for {} times", values_j.len(), times_j.len())));
    }
    let mut times = Vec::with_capacity(times_j.len());
    for (i, t) in times_j.iter().enumerate() {
        times.push(num(t, &format!("{tp}[{i}]"), 0.0, duration)?);
    }
    let values = values_j.iter().enumerate().map(|(i, v)| value(v, &format!("{vp}[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    let keys = Keys { interp, times, values };
    validate_keys(&keys, &o.path, duration)?;
    Ok(keys)
}

fn validate_keys(k: &Keys, path: &str, duration: f32) -> Result<(), AnimError> {
    if k.times.is_empty() || k.times.len() != k.values.len() {
        return Err(err(path, AnimErrorCode::WrongType, format!("{} times and {} values (at least one key)", k.times.len(), k.values.len())));
    }
    if k.times.len() > MAX_KEYS {
        return Err(err(&format!("{path}.times"), AnimErrorCode::Limit, format!("{} keys; at most {MAX_KEYS}", k.times.len())));
    }
    for (i, t) in k.times.iter().enumerate() {
        if !(0.0..=duration).contains(t) {
            return Err(err(&format!("{path}.times[{i}]"), AnimErrorCode::OutOfRange, format!("{t} is outside 0..{duration} s")));
        }
        if i > 0 && k.times[i - 1] >= *t {
            return Err(err(&format!("{path}.times[{i}]"), AnimErrorCode::NotIncreasing, format!("{t} s is not after {} s", k.times[i - 1])));
        }
    }
    if let Some(i) = k.values.iter().position(|v| v.iter().any(|x| !x.is_finite())) {
        return Err(err(&format!("{path}.values[{i}]"), AnimErrorCode::OutOfRange, "values must be finite"));
    }
    Ok(())
}

/// A rotation key value from Euler degrees (helper for code-built clips).
pub fn rot_key(deg: [f32; 3]) -> Q {
    qeuler(deg)
}
