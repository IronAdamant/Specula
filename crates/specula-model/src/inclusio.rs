//! **The body's field enclosed** (`inclusio`, a shutting in): the exact field `E` of a body's
//! stored numbers, read in outward-rounded `f64` intervals ([`specula_core::intervallum`]).
//! DISTANCE_FIELDS.md 7.15 is the text this module is built from, and its build list the order:
//!
//! - **Item 1, the derived numbers enclosed once a body** ([`Derived`]): each part's exact frame
//!   from its bone's head, tail and chosen side (7.15, "What is enclosed"; caro keeps those and
//!   the point-bone decision as stored facts), each seam's `ν/|ν|`, a bone's `1/p`, each cap's
//!   `1 + σ²` and each piece's exact span `t_{j+1} − t_j`. caro computes each of these in `f64`
//!   and rounds it to `f32` for its field; `E` takes the exact numbers, and these are intervals
//!   that hold them.
//! - **Item 3, I4: the join enclosed** ([`join`]): 7.9's `J_k` over intervals of values and of
//!   the width, by its two programmes, both bounds at both ends always.
//! - **Item 4, a part's enclosure** ([`Parts`], R1 to R13, in `pars`): written once, generic
//!   over the number, so that its `f64` instance is the same expression.
//! - **Item 5, the body's enclosure** ([`Body`], R14 to R19, in `totum`): `[E]` of the whole
//!   field over a box or at a point, culled ([`Body::value`]) or every part joined
//!   ([`Body::whole`]), both of the same `E`; [`proved`] says whether a reading proves anything.
//!
//! The powers, roots and the gauge (I5 to I7, item 2) are on `Iv` itself ([`Iv::pow`],
//! [`Iv::root`], [`Iv::gauge`]).
//!
//! Only `+ − × ÷ √`, rounded outward, are used on the interval side (7.14's lemma); nothing
//! transcendental, no platform maths. An enclosure that is [`Iv::ENTIRE`] or has an infinite end
//! is "not proved" at that point, never a side.
//!
//! Why the name: the module is the enclosure (`inclusio`) of the field `certa` encloses for
//! cones, for caro's body; `ambitus` (the outline) and `certa` were taken.

use crate::caro::{Flesh, MAX_PARTS};
use crate::math3::V3;
use specula_core::intervallum::{Iv, Iv3};

/// A part's derived numbers, enclosed (DISTANCE_FIELDS.md 7.15, "What is enclosed").
#[derive(Clone, Debug, PartialEq)]
pub struct PartDerived {
    /// The exact frame's rows: the direction `e` (+Y for a point bone), toward the side `s`
    /// (the chosen side less its part along `e`, over its length) and across, `w = e × s`.
    pub frame: [Iv3; 3],
    /// Each piece's exact span `t_{j+1} − t_j` of the stored stations (none for a bone of one
    /// station or a swell).
    pub spans: Vec<Iv>,
    /// Each cap's `1 + σ²` from its stored `σ`, at the head and the tail (`None` for a swell).
    pub cap_one: Option<[Iv; 2]>,
    /// `1/p` of the bone's one squareness (`None` for a swell, or where each point has its own).
    pub inv_square: Option<Iv>,
}

/// A body's derived numbers enclosed once (build item 1): what `E` takes exactly where caro's
/// field reads a rounding.
#[derive(Clone, Debug, PartialEq)]
pub struct Derived {
    /// One a part, in the body's order.
    pub parts: Vec<PartDerived>,
    /// Each seam's unit normal `ν/|ν|` of its stored `ν`, in the body's order.
    pub seam_normals: Vec<Iv3>,
}

fn iv3_sub(a: Iv3, b: Iv3) -> Iv3 {
    Iv3([a.0[0] - b.0[0], a.0[1] - b.0[1], a.0[2] - b.0[2]])
}

fn iv3_cross(a: Iv3, b: Iv3) -> Iv3 {
    let [a0, a1, a2] = a.0;
    let [b0, b1, b2] = b.0;
    Iv3([a1 * b2 - a2 * b1, a2 * b0 - a0 * b2, a0 * b1 - a1 * b0])
}

fn point3(v: V3) -> Iv3 {
    Iv3::point(v.map(f64::from))
}

/// The exact frame of a bone from its head `a`, tail `b`, chosen side and point flag: `e =
/// (b − a)/|b − a|` (+Y for a point), `s` the side less its part along `e` over its length,
/// `w = e × s`, each row enclosed (I1; a direction's components by [`Iv3::direction`], the
/// exact range over its box).
pub fn exact_frame(head: V3, tail: V3, side: V3, point: bool) -> [Iv3; 3] {
    let e = if point { Iv3::point([0.0, 1.0, 0.0]) } else { iv3_sub(point3(tail), point3(head)).direction() };
    let side = point3(side);
    let along = side.dot(e);
    let s = iv3_sub(side, e.times(along)).direction();
    [e, s, iv3_cross(e, s)]
}

impl Derived {
    /// Encloses `flesh`'s derived numbers. Bounded: at most [`MAX_PARTS`] parts of at most
    /// [`crate::caro::MAX_STATIONS`] stations, and [`crate::caro::MAX_SEAMS`] seams.
    pub fn of(flesh: &Flesh) -> Derived {
        let parts = (0..flesh.parts().min(MAX_PARTS))
            .map(|i| {
                let f = flesh.part_facts(i);
                let st = flesh.part_stations(i);
                PartDerived {
                    frame: exact_frame(f.head, f.tail, f.side, f.point),
                    spans: st.windows(2).map(|w| Iv::point(f64::from(w[1])) - Iv::point(f64::from(w[0]))).collect(),
                    cap_one: flesh.part_caps(i).map(|(cap, _)| cap.map(|s| Iv::ONE + Iv::point(f64::from(s)).sqr())),
                    inv_square: flesh.part_square(i).map(|p| Iv::ONE / Iv::point(f64::from(p))),
                }
            })
            .collect();
        let seam_normals = (0..flesh.seams())
            .map(|j| {
                let n = point3(flesh.seam_normal(j));
                n.direction()
            })
            .collect();
        Derived { parts, seam_normals }
    }
}

/// The seeded faults of build item 3, which the tests show failing (each `false` here).
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// `[k]`'s ends swapped: `D` (and its fallback) at `k_lo`, `P` at `k_hi`.
    k_swapped: bool,
    /// `D` taken at the values' high ends.
    d_at_hi: bool,
    /// The shares `t_i` not divided by their sum.
    shares_unnormalised: bool,
    /// Neither end's fallback (`min a_hi`; `min a_lo − (k_hi/2)(1 − 1/n)`; `k = [0, 0]`).
    no_fallbacks: bool,
}

#[cfg(test)]
static FAULTS_ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { k_swapped: false, d_at_hi: false, shares_unnormalised: false, no_fallbacks: false }) };
}

#[cfg(test)]
fn with_faults<R>(f: Faults, run: impl FnOnce() -> R) -> R {
    FAULTS_ACTIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let old = FAULTS.with(|c| c.replace(f));
    struct Restore(Faults);
    impl Drop for Restore {
        fn drop(&mut self) {
            FAULTS.with(|c| c.set(self.0));
            FAULTS_ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _r = Restore(old);
    run()
}

#[inline]
fn faults() -> Faults {
    #[cfg(test)]
    {
        if FAULTS_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return Faults::default();
        }
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

thread_local! {
    /// How many joins on this thread found their two ends crossed ([`crossed_joins`]).
    static CROSSED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// **How many [`join`]s on this thread found their low end above their high end** (or either
/// NaN) and so
/// answered [`Iv::ENTIRE`] ("not proved" rather than wrong). The two ends bound the same exact
/// join from below and above, so on sound input they never cross: a count that moves is a
/// fault (a value that went NaN, an enclosure that does not hold its number), made visible here
/// instead of hidden in "not proved". Tests read it before and after their points and assert
/// it did not move; it changes no answer.
pub fn crossed_joins() -> u64 {
    CROSSED.with(std::cell::Cell::get)
}

/// 7.9 (7)'s level `λ` in `f64` for `values` at a width `k > 0`, as a level of the values (the
/// least plus the support's `λ`): the `λ̃` I4 takes, whose error costs only width. `None` where
/// the least is not finite, `k` is not positive or the level is not finite.
fn level(values: &[f64], k: f64) -> Option<f64> {
    let m = values.iter().copied().fold(f64::INFINITY, f64::min);
    if !(m.is_finite() && k > 0.0 && k.is_finite()) {
        return None;
    }
    let mut d = [0.0f64; MAX_PARTS];
    let mut n = 0;
    for &v in values.iter().take(MAX_PARTS) {
        let e = v - m;
        if e < k {
            let mut j = n;
            while j > 0 && d[j - 1] > e {
                d[j] = d[j - 1];
                j -= 1;
            }
            d[j] = e;
            n += 1;
        }
    }
    let (mut sum, mut lambda) = (0.0f64, k);
    for (i, &e) in d[..n].iter().enumerate().skip(1) {
        let next = sum + e;
        let l = (k + next) / (i + 1) as f64;
        if e < l {
            (sum, lambda) = (next, l);
        } else {
            break;
        }
    }
    let at = m + lambda;
    at.is_finite().then_some(at)
}

/// `D(λ) = λ − k/2 − Σ ((λ − a_i)⁺)² / (2k)` enclosed (I1), for a point `λ`, values and `k > 0`.
fn dual(values: &[f64], k: f64, lambda: f64) -> Iv {
    let (lam, kk) = (Iv::point(lambda), Iv::point(k));
    let mut sq = Iv::ZERO;
    for &a in values {
        sq = sq + (lam - Iv::point(a)).max(Iv::ZERO).sqr();
    }
    lam - kk * Iv::point(0.5) - sq / (kk * Iv::point(2.0))
}

/// `P(w̃) = Σ w̃_i a_i − (k/2)(1 − Σ w̃_i²)` enclosed (I1) at the exact shares `w̃_i = t_i / Σ t_j`
/// of non-negative `t_i` (whatever rounding the `t_i` had, these shares are non-negative and add
/// to one exactly); [`Iv::ENTIRE`] where `Σ t` may be 0.
fn primal(values: &[f64], k: f64, t: &[f64], normalised: bool) -> Iv {
    let kk = Iv::point(k);
    let (mut sum, mut dot, mut sq) = (Iv::ZERO, Iv::ZERO, Iv::ZERO);
    for (&a, &ti) in values.iter().zip(t) {
        let ti = Iv::point(ti);
        sum = sum + ti;
        dot = dot + ti * Iv::point(a);
        sq = sq + ti.sqr();
    }
    if !normalised {
        return dot - kk * Iv::point(0.5) * (Iv::ONE - sq);
    }
    dot / sum - kk * Iv::point(0.5) * (Iv::ONE - sq / sum.sqr())
}

/// **I4: the join `J_k` of [`MAX_PARTS`] or fewer values enclosed**, over intervals `[a_i]` and a
/// width `[k]` with `k_lo ≥ 0` (DISTANCE_FIELDS.md 7.15, I4; 7.9). `J_k` is non-decreasing in
/// each value and non-increasing in `k`, and for every `λ` and every shares `w`,
/// `D(λ) ≤ J_k(a) ≤ P(w)`; so, always taking the better of both bounds at each end:
///
/// - high `= min(↑P(w̃), min a_hi)`, `P` at the values' high ends and `k_lo`, the shares
///   `w̃_i = t_i / Σ t_j`, `t_i = (λ̃ − a_hi,i)⁺` from 7.9 (7)'s level at those numbers;
/// - low `= max(↓D(λ̃), ↓(min a_lo − (k_hi/2)(1 − 1/n)))`, `D` at the values' low ends and
///   `k_hi` with its own level (the second bound is 7.9 (4)).
///
/// Where a level is not finite (a value unbounded below), where `Σ t` may be 0 or where `k`
/// is `[0, 0]` (then `[min a_lo, min a_hi]`), the fallbacks alone serve, so it never fails.
/// Its width is at most the widest `[a_i]` plus `(1 − 1/n)` half the width of `[k]`, the two
/// programmes' gaps and the roundings. [`Iv::ENTIRE`] ("not proved") for no values, more than
/// [`MAX_PARTS`], or a `[k]` that holds a value below 0 or is unbounded.
pub fn join(values: &[Iv], k: Iv) -> Iv {
    let n = values.len();
    if n == 0 || n > MAX_PARTS || k.lo() < 0.0 || !k.is_bounded() {
        return Iv::ENTIRE;
    }
    let f = faults();
    let (mut lo_v, mut hi_v) = ([0.0f64; MAX_PARTS], [0.0f64; MAX_PARTS]);
    for (i, v) in values.iter().enumerate() {
        (lo_v[i], hi_v[i]) = (v.lo(), v.hi());
    }
    let (lo_v, hi_v) = (&lo_v[..n], &hi_v[..n]);
    let least_lo = lo_v.iter().copied().fold(f64::INFINITY, f64::min);
    let least_hi = hi_v.iter().copied().fold(f64::INFINITY, f64::min);
    if k.hi() == 0.0 && !f.no_fallbacks {
        return Iv::new(least_lo, least_hi).unwrap_or(Iv::ENTIRE);
    }
    let (k_d, k_p) = if f.k_swapped { (k.lo(), k.hi()) } else { (k.hi(), k.lo()) };
    // The low end: D at the low ends and k_hi, and 7.9 (4).
    let d_values = if f.d_at_hi { hi_v } else { lo_v };
    let mut low = f64::NEG_INFINITY;
    if let Some(lambda) = level(d_values, k_d) {
        low = dual(d_values, k_d, lambda).lo();
    }
    if !f.no_fallbacks {
        let dip = Iv::point(k_d) * Iv::point(0.5) * (Iv::ONE - Iv::ONE / Iv::point(n as f64));
        low = low.max((Iv::point(least_lo) - dip).lo());
    }
    // The high end: P at the high ends and k_lo, at shares from its own level, and the least's
    // share alone.
    let mut high = f64::INFINITY;
    if let Some(lambda) = level(hi_v, k_p) {
        let mut t = [0.0f64; MAX_PARTS];
        for (ti, &a) in t.iter_mut().zip(hi_v) {
            *ti = (lambda - a).max(0.0);
        }
        high = primal(hi_v, k_p, &t[..n], !f.shares_unnormalised).hi();
    }
    if !f.no_fallbacks {
        high = high.min(least_hi);
    }
    // Crossed ends (or a NaN end) are a fault, never sound input: "not proved", and counted
    // (`crossed_joins`).
    Iv::new(low, high).unwrap_or_else(|| {
        if low > high || low.is_nan() || high.is_nan() {
            CROSSED.with(|c| c.set(c.get() + 1));
        }
        Iv::ENTIRE
    })
}

mod pars;
pub use pars::Parts;

mod totum;
pub use totum::{proved, Body, Refused};

#[cfg(test)]
mod tests;
