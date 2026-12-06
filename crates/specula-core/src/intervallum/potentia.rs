//! **Powers, roots and the gauge on intervals** (DISTANCE_FIELDS.md 7.15, lemmas I5 to I7),
//! with `×` and `√` only: no `pow`, nothing transcendental relied on.
//!
//! - **I5, [`Iv::pow`]**: for `x ≥ 0` and an `f64` exponent `p ≥ 1`, `p = ⌊p⌋ + Σ b_i 2⁻ⁱ`
//!   exactly (an `f64`'s fraction has at most 52 bits), so `x^p = x^⌊p⌋ · Π_{b_i = 1} x^{2⁻ⁱ}`,
//!   each root by `i` square roots. Every factor is at least 0, so 7.14's lemma (I1) encloses
//!   it; `x^p` rises with `x`, so an interval `x` is taken at its two ends (I3).
//! - **I6, [`Iv::root`]**: for `s ≥ 1` and `p ≥ 2`, `y = s^{1/p}` lies between an `f64` `y_lo`
//!   with `↑(y_lo^p) ≤ s_lo` and a `y_hi` with `↓(y_hi^p) ≥ s_hi` (each power by I5), since
//!   `y ↦ y^p` rises strictly on `y > 0`. The guess comes from `dmath`'s `f64` `exp` and `ln`,
//!   whose accuracy is never relied on: it is stepped outward until each test passes. Where the
//!   steps run out, or the guess falls below 1, a fact is taken in place of a test: `1` is
//!   always a low end (`s ≥ 1`), and `↑√2` a high end where `s ≤ 2` (`p ≥ 2`). They are taken,
//!   never tested: at `y = 1` with `s_lo = 1` the test can fail by the outward rounding alone.
//! - **I7, [`Iv::gauge`]**: `N_p(α, β) = (α^p + β^p)^{1/p}` is non-decreasing in `α, β ≥ 0` and
//!   non-increasing in `p ≥ 1`, so over a box it lies in `[N_{p_hi}(α_lo, β_lo),
//!   N_{p_lo}(α_hi, β_hi)]`, each a point value `μ · I6(1 + I5(ρ))` with `μ = α ∨ β` and
//!   `ρ = (α ∧ β)/μ` by I1, narrowed to `[0, 1]` (which the exact `ρ` is in).
//!
//! An [`Iv::ENTIRE`] answer, or an infinite end, is "not proved" (outside the domain, or a
//! bound that was not found): never a wrong answer.

use super::Iv;
use crate::dmath;

/// The greatest exponent [`Iv::pow`] and [`Iv::root`] take (their work is bounded: at most ten
/// squarings and 52 roots a power).
pub const MOST_POWER: f64 = 1024.0;

/// How many outward steps a root's bracket takes at each end before it takes its fact.
pub const MOST_STEPS: u32 = 64;

/// The seeded faults the tests show failing (DISTANCE_FIELDS.md 7.15, build item 2): each
/// `false` here.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Faults {
    /// I5 keeps only the first 20 fraction bits of the exponent.
    pub(crate) bits_20: bool,
    /// I6 takes the root as the power `fl₃₂(1/p)` (as caro's `f32` gauge does), not by a bracket.
    pub(crate) exponent_f32: bool,
    /// I6's bracket is not tested: the guess, one step up, is both ends.
    pub(crate) guess_untested: bool,
    /// I6's facts are tested as a guess is, and "not proved" where the test fails.
    pub(crate) fallback_tested: bool,
}

#[cfg(test)]
thread_local! {
    pub(crate) static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { bits_20: false, exponent_f32: false, guess_untested: false, fallback_tested: false }) };
}

fn faults() -> Faults {
    #[cfg(test)]
    {
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// `x^p` at one value `x ≥ 0` (finite) for `0 < p ≤ MOST_POWER` with at most 63 roots: its
/// integer part by squarings, then each set fraction bit's root, every factor enclosed (I1).
fn at_point(x: f64, p: f64, cut: u32) -> Iv {
    let x = Iv::point(x);
    let bits = p.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64 - 1075;
    let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    // p = mant · 2^exp exactly: the integer part and the fraction's bits (bit i weighs 2⁻ⁱ).
    let (mut whole, mut roots) = (0u64, 0u64);
    for j in 0..53i64 {
        if mant >> j & 1 == 1 {
            let power = j + exp;
            if power >= 0 {
                whole += 1u64 << power;
            } else if -power <= 63 && (-power) as u32 <= cut {
                roots |= 1u64 << (-power);
            }
        }
    }
    let mut acc: Option<Iv> = None;
    let mul = |acc: Option<Iv>, f: Iv| Some(acc.map_or(f, |a| a * f));
    let (mut base, mut e) = (x, whole);
    while e > 0 {
        if e & 1 == 1 {
            acc = mul(acc, base);
        }
        e >>= 1;
        if e > 0 {
            base = base.sqr();
        }
    }
    let mut r = x;
    let mut i = 1;
    while roots >> i != 0 {
        r = r.sqrt().unwrap_or(Iv::ZERO);
        if roots >> i & 1 == 1 {
            acc = mul(acc, r);
        }
        i += 1;
    }
    acc.unwrap_or(Iv::ONE)
}

/// `x^p` for an interval `x` of values at least 0, at its two ends.
fn power(x: Iv, p: f64, cut: u32) -> Iv {
    let (lo, hi) = (at_point(x.lo, p, cut).lo, at_point(x.hi, p, cut).hi);
    Iv { lo: lo.max(0.0), hi }
}

impl Iv {
    /// **I5**: `x^p` for `x ≥ 0` and an exponent `1 ≤ p ≤` [`MOST_POWER`], by products and
    /// square roots only (`0^p = 0`). [`Iv::ENTIRE`] ("not proved") where `x` holds a value
    /// below 0 or is unbounded, or `p` is outside its range.
    pub fn pow(self, p: f64) -> Iv {
        if !(self.lo >= 0.0 && self.hi.is_finite() && (1.0..=MOST_POWER).contains(&p)) {
            return Iv::ENTIRE;
        }
        power(self, p, if faults().bits_20 { 20 } else { 63 })
    }

    /// **I6**: `s^{1/p}` for `s ≥ 1` (bounded) and `2 ≤ p ≤` [`MOST_POWER`], by a bracket
    /// whose two ends are tested by I5 (or, where the steps run out, by the facts named in the
    /// module's doc). [`Iv::ENTIRE`] outside that domain; a high end of `+∞` where no bound was
    /// found (`s > 2` and [`MOST_STEPS`] steps all failed).
    pub fn root(self, p: f64) -> Iv {
        if !(self.lo >= 1.0 && self.hi.is_finite() && (2.0..=MOST_POWER).contains(&p)) {
            return Iv::ENTIRE;
        }
        let f = faults();
        if f.exponent_f32 {
            let e = f64::from(1.0f32 / p as f32);
            return power(self, e, 63);
        }
        let guess = |s: f64| dmath::exp_f64(dmath::ln_f64(s) / p);
        if f.guess_untested {
            return Iv { lo: guess(self.lo).next_up(), hi: guess(self.hi).next_up() };
        }
        let low_holds = |y: f64| at_point(y, p, 63).hi <= self.lo;
        let high_holds = |y: f64| at_point(y, p, 63).lo >= self.hi;
        // The low end: the guess stepped down (by 2^k ulps at the k-th step) until it holds;
        // 1 where it falls below 1 or the steps run out.
        let mut lo = None;
        let mut y = guess(self.lo);
        for k in 0..MOST_STEPS {
            if y.is_nan() || y < 1.0 {
                break;
            }
            if low_holds(y) {
                lo = Some(y);
                break;
            }
            y = (y - y * f64::EPSILON * f64::from(1u32 << k.min(30))).min(y.next_down());
        }
        let lo = match lo {
            Some(y) => y,
            None if f.fallback_tested && !low_holds(1.0) => return Iv::ENTIRE,
            None => 1.0,
        };
        let mut hi = None;
        let mut y = guess(self.hi);
        for k in 0..MOST_STEPS {
            if !y.is_finite() {
                break;
            }
            if y >= 1.0 && high_holds(y) {
                hi = Some(y);
                break;
            }
            y = (y + y.abs() * f64::EPSILON * f64::from(1u32 << k.min(30))).max(y.next_up()).max(1.0);
        }
        let root2 = 2f64.sqrt().next_up();
        let hi = match hi {
            Some(y) => y,
            None if self.hi <= 2.0 => {
                if f.fallback_tested && !high_holds(root2) {
                    return Iv::ENTIRE;
                }
                root2
            }
            None => f64::INFINITY,
        };
        Iv { lo, hi }
    }

    /// **I7**: the gauge `N_p(α, β) = (α^p + β^p)^{1/p}` over intervals `α, β ≥ 0` and an
    /// interval `p` within `[2,` [`MOST_POWER`]`]`, from its value at two corners: `(α_lo,
    /// β_lo, p_hi)` for the low end and `(α_hi, β_hi, p_lo)` for the high. [`Iv::ENTIRE`]
    /// outside that domain.
    pub fn gauge(alpha: Iv, beta: Iv, p: Iv) -> Iv {
        if !(alpha.lo >= 0.0 && beta.lo >= 0.0 && p.lo >= 2.0 && p.hi <= MOST_POWER) {
            return Iv::ENTIRE;
        }
        let lo = gauge_at(alpha.lo, beta.lo, p.hi).lo;
        let hi = if alpha.hi.is_finite() && beta.hi.is_finite() { gauge_at(alpha.hi, beta.hi, p.lo).hi } else { f64::INFINITY };
        Iv { lo: lo.max(0.0), hi }
    }
}

/// `N_p` at one point: `μ · I6(1 + I5(ρ))`.
fn gauge_at(a: f64, b: f64, p: f64) -> Iv {
    let mu = a.max(b);
    if mu == 0.0 {
        return Iv::ZERO;
    }
    let rho = (Iv::point(a.min(b)) / Iv::point(mu)).clamp(0.0, 1.0);
    // (The exact `1 + ρ^p` is in `[1, 2]`: narrowed to it, so the root's domain holds.)
    Iv::point(mu) * (Iv::ONE + rho.pow(p)).clamp(1.0, 2.0).root(p)
}

#[cfg(test)]
mod tests;
