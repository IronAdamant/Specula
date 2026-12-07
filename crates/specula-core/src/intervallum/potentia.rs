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
//!
//!   **What is proved and what is only speed** (build item 9, the cost slice). An end is
//!   accepted only when its own I5 test passes (or it is one of the two facts): that is the
//!   whole of the proof, and no guess, estimate or order of trying enters it. The steps are a
//!   fixed ladder from the guess (`L₀` the guess, `L_{k+1}` one step of `2^k` ulps outward
//!   from `L_k`), and the answer is the first rung whose test passes, as it always was. Where
//!   the search *starts* on that ladder is a heuristic: the test at `L₀` gives `↑(L₀^p)`, one
//!   Newton step from it (`y ≈ L₀ (1 − (↑(L₀^p) − s)/(p ↑(L₀^p)))`, which takes the chain's
//!   rounding at `L₀` as its rounding nearby) names the rung to try next, and the rung below it
//!   is tried as well, so that the answer is still the *first* rung that passes. That this
//!   finds the old search's rung rests on the test being monotone along the ladder (every
//!   operation of I5's chain rounds monotonically, so `↑(y^p)` and `↓(y^p)` never fall as `y`
//!   rises); were it not, the end found would still have passed its test. The tests hold both:
//!   every end passes its test, and each equals the plain walk's.
//!   A test computes only the end of I5's chain it reads (`↑` for a low end, `↓` for a high
//!   one), bit for bit the same as that end of the whole chain.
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
    /// I6's search takes its Newton estimate as the end, without the end's test.
    pub(crate) end_unverified: bool,
    /// I6's outward walk returns a rung whose test failed (review 3's S10b).
    pub(crate) outward_unverified: bool,
    /// Where the estimate lies past every rung, the last rung is returned untested (review 3's
    /// S12b).
    pub(crate) past_ladder_unverified: bool,
}

#[cfg(test)]
thread_local! {
    pub(crate) static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { bits_20: false, exponent_f32: false, guess_untested: false, fallback_tested: false, end_unverified: false, outward_unverified: false, past_ladder_unverified: false }) };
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
    let (whole, roots) = split(p, cut);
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

/// `p = mant · 2^exp` exactly: its integer part and the fraction's bits (bit `i` weighs `2⁻ⁱ`),
/// those past `cut` dropped.
fn split(p: f64, cut: u32) -> (u64, u64) {
    let bits = p.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64 - 1075;
    let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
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
    (whole, roots)
}

/// Which end of an enclosure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Low,
    High,
}

/// One end's product, square and square root of [`Iv`]'s (I1's), on that end alone.
struct Ops {
    mul: fn(f64, f64) -> f64,
    sqr: fn(f64) -> f64,
    sqrt: fn(f64) -> f64,
}

impl Ops {
    fn of(end: End) -> Ops {
        use super::{down, prod, up};
        match end {
            End::High => Ops { mul: |a, b| up(prod(a, b)), sqr: |a| up(prod(a, a)), sqrt: |a| up(a.sqrt()) },
            End::Low => Ops { mul: |a, b| down(prod(a, b)), sqr: |a| down(prod(a, a)).max(0.0), sqrt: |a| down(a.max(0.0).sqrt()).max(0.0) },
        }
    }
}

/// One end of [`at_point`]'s enclosure, computing that end alone, the same operations in the
/// same order: bit for bit `at_point(x, p, cut).hi` (or `.lo`). The high end of each product,
/// square and root of [`at_point`] is the rounded-up product, square or root of the high ends
/// (every low end is at least `−` the least subnormal and at most its high end, which is at
/// least 0). The low end is the rounded-down one of the low ends **while every low end stays
/// above 0** (then no interval holds 0 and the least product is the low ends'); where one does
/// not, the whole chain is computed.
fn end_at_point(x: f64, p: f64, cut: u32, end: End) -> f64 {
    let (whole, roots) = split(p, cut);
    let Ops { mul, sqr, sqrt } = Ops::of(end);
    let whole_chain = || {
        let e = at_point(x, p, cut);
        if end == End::High { e.hi } else { e.lo }
    };
    if !x.is_finite() || (end == End::Low && x <= 0.0) {
        return whole_chain();
    }
    let ok = |v: f64| end == End::High || v > 0.0;
    let mut acc: Option<f64> = None;
    let (mut base, mut e) = (x, whole);
    while e > 0 {
        if e & 1 == 1 {
            acc = Some(acc.map_or(base, |a| mul(a, base)));
        }
        e >>= 1;
        if e > 0 {
            base = sqr(base);
            if !ok(base) {
                return whole_chain();
            }
        }
        if !acc.is_none_or(ok) {
            return whole_chain();
        }
    }
    let mut r = x;
    let mut i = 1;
    while roots >> i != 0 {
        r = sqrt(r);
        if roots >> i & 1 == 1 {
            acc = Some(acc.map_or(r, |a| mul(a, r)));
        }
        if !ok(r) || !acc.is_none_or(ok) {
            return whole_chain();
        }
        i += 1;
    }
    acc.unwrap_or(1.0)
}

/// [`end_at_point`] at two values `y ≥ 1` at once, the two chains interleaved (a chain is a
/// run of dependent square roots, so two cost about what one does). Every value of a chain from
/// `y ≥ 1` stays above 0 (not at least 1: on the low chain `↓(1 · 1)` is `1 − 2⁻⁵³`), so
/// neither would fall back to the whole chain, which it does only at a value at or below 0: bit
/// for bit the same.
fn pair_at_point(y: [f64; 2], p: f64, end: End) -> [f64; 2] {
    let (whole, roots) = split(p, 63);
    let Ops { mul, sqr, sqrt } = Ops::of(end);
    let mut acc: Option<[f64; 2]> = None;
    let (mut base, mut e) = (y, whole);
    while e > 0 {
        if e & 1 == 1 {
            acc = Some(acc.map_or(base, |a| [mul(a[0], base[0]), mul(a[1], base[1])]));
        }
        e >>= 1;
        if e > 0 {
            base = base.map(sqr);
        }
    }
    let mut r = y;
    let mut i = 1;
    while roots >> i != 0 {
        r = r.map(sqrt);
        if roots >> i & 1 == 1 {
            acc = Some(acc.map_or(r, |a| [mul(a[0], r[0]), mul(a[1], r[1])]));
        }
        i += 1;
    }
    acc.unwrap_or([1.0; 2])
}

/// `x^p` for an interval `x` of values at least 0, at its two ends (each end's chain alone).
fn power(x: Iv, p: f64, cut: u32) -> Iv {
    let (lo, hi) = (end_at_point(x.lo, p, cut, End::Low), end_at_point(x.hi, p, cut, End::High));
    Iv { lo: lo.max(0.0), hi }
}

/// The ladder of I6's search at one end: `L₀` the guess, `L_{k+1}` one step of `2^k` ulps
/// outward from `L_k`, up to [`MOST_STEPS`] rungs, ended at the first rung that is not a real
/// (or, for a low end, falls below 1): once a rung does not exist, no rung outward of it does
/// (below 1 stays below 1, `NaN` and `∞` stay so). Kept as far as it has been walked.
struct Ladder {
    end: End,
    rungs: [f64; MOST_STEPS as usize],
    walked: usize,
}

impl Ladder {
    fn new(guess: f64, end: End) -> Ladder {
        let mut l = Ladder { end, rungs: [0.0; MOST_STEPS as usize], walked: 1 };
        l.rungs[0] = guess;
        l
    }

    /// Rung `k`, where it exists.
    fn rung(&mut self, k: usize) -> Option<f64> {
        if k >= MOST_STEPS as usize {
            return None;
        }
        while self.walked <= k {
            let (y, s) = (self.rungs[self.walked - 1], f64::from(1u32 << (self.walked as u32 - 1).min(30)));
            self.rungs[self.walked] = match self.end {
                End::Low => (y - y * f64::EPSILON * s).min(y.next_down()),
                End::High => (y + y.abs() * f64::EPSILON * s).max(y.next_up()).max(1.0),
            };
            self.walked += 1;
        }
        let y = self.rungs[k];
        let exists = match self.end {
            End::Low => !(y.is_nan() || y < 1.0),
            End::High => y.is_finite(),
        };
        exists.then_some(y)
    }
}

/// I6's test of a rung: `↑(y^p) ≤ s` for a low end, `y ≥ 1` and `↓(y^p) ≥ s` for a high one
/// (each by I5 at a point), with the chain's end it read.
fn test(y: f64, p: f64, s: f64, end: End) -> (bool, f64) {
    match end {
        End::Low => {
            let v = end_at_point(y, p, 63, End::High);
            (v <= s, v)
        }
        End::High => {
            if y < 1.0 {
                return (false, f64::NAN);
            }
            let v = end_at_point(y, p, 63, End::Low);
            (v >= s, v)
        }
    }
}

/// **I6's search at one end**: the first rung of the [`Ladder`] whose test passes, or `None`
/// where none does. Started where one Newton step from `L₀` points (a heuristic; the module's
/// doc), every end returned passed its own test.
fn search(s: f64, p: f64, guess: f64, end: End) -> Option<f64> {
    let mut ladder = Ladder::new(guess, end);
    let holds = |ladder: &mut Ladder, k: usize| ladder.rung(k).map(|y| test(y, p, s, end).0);
    // Rung 0: its test, and what its chain read.
    let y0 = ladder.rung(0)?;
    let (held, v0) = test(y0, p, s, end);
    if held {
        return Some(y0);
    }
    // One Newton step from L₀: the chain's end at L₀ is taken as `L₀^p` with its rounding, and
    // `y^p` moved to `s` by the slope `p y^{p−1}`. Only where to start depends on it.
    let estimate = if v0.is_finite() && v0 > 0.0 { y0 - y0 * ((v0 - s) / v0) / p } else { f64::NAN };
    if faults().end_unverified && estimate.is_finite() {
        return Some(estimate);
    }
    // The first rung at or past the estimate (outward), or rung 1 where there is none.
    let past = |y: f64| match end {
        End::Low => y <= estimate,
        End::High => y >= estimate,
    };
    let mut k = 1;
    while estimate.is_finite() && ladder.rung(k).is_some_and(|y| !past(y)) {
        k += 1;
    }
    if ladder.rung(k).is_none() {
        // The estimate lies past every rung: start from the last one.
        if k == 1 {
            return None;
        }
        if faults().past_ladder_unverified {
            return ladder.rung(k - 1);
        }
        k -= 1;
    }
    // Rung k with its inward neighbour, tested in one interleaved pass where both are past rung
    // 0 (each rung that exists is at least 1, and the rungs inward of one that exists exist).
    let first = match (k >= 2).then(|| ladder.rung(k).zip(ladder.rung(k - 1))).flatten() {
        Some((yk, yin)) => {
            let v = pair_at_point([yk, yin], p, if end == End::Low { End::High } else { End::Low });
            let pass = |v: f64| if end == End::Low { v <= s } else { v >= s };
            match (pass(v[0]), pass(v[1])) {
                (true, false) => return Some(yk),
                (true, true) => {
                    k -= 1;
                    Some(true)
                }
                (false, _) => Some(false),
            }
        }
        None => holds(&mut ladder, k),
    };
    match first {
        // It passes: the answer is the first rung that does, at k or inward of it (rung 0 failed).
        // No test holds this walk: no input is known on which it moves (review 3, finding 2).
        // It moves only where a rung two or more inward of the estimate passes. At a low end the
        // estimate is a Newton step from above on the convex `y^p`, which in exact arithmetic
        // never passes the root; at a high end it passes it only by a second-order term (about
        // `(p − 1) ε² / 2` for a guess `ε` off). What is left is the chain's rounding differing
        // between `L₀` and the rungs by more than a rung's gap. That is not ruled out, so the walk
        // stays (it keeps the answer the *first* rung that passes), but 2.1 million draws of `s`
        // from `1` to `f64::MAX` and `p` from 2 to [`MOST_POWER`] (1.1 million of them at `p` below 3,
        // where the rounding is widest in ulps of `y`) and review 3's 201,165 calls found none.
        Some(true) => {
            while k > 1 && holds(&mut ladder, k - 1) == Some(true) {
                k -= 1;
            }
            ladder.rung(k)
        }
        // It fails: walk outward from it.
        Some(false) => {
            k += 1;
            loop {
                match holds(&mut ladder, k)? {
                    true => return ladder.rung(k),
                    false if faults().outward_unverified => return ladder.rung(k),
                    false => k += 1,
                }
            }
        }
        None => None,
    }
}

/// I6 at one end, with its facts: `Some` end, or `None` for "not proved" (only under the seeded
/// fault that tests a fact). A high end with no bound found is `+∞`.
fn root_end(s: f64, p: f64, end: End) -> Option<f64> {
    let f = faults();
    let guess = dmath::exp_f64(dmath::ln_f64(s) / p);
    match (search(s, p, guess, end), end) {
        (Some(y), _) => Some(y),
        (None, End::Low) => (!(f.fallback_tested && !test(1.0, p, s, End::Low).0)).then_some(1.0),
        (None, End::High) if s <= 2.0 => {
            let root2 = 2f64.sqrt().next_up();
            (!(f.fallback_tested && !test(root2, p, s, End::High).0)).then_some(root2)
        }
        (None, End::High) => Some(f64::INFINITY),
    }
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
        match (root_end(self.lo, p, End::Low), root_end(self.hi, p, End::High)) {
            (Some(lo), Some(hi)) => Iv { lo, hi },
            _ => Iv::ENTIRE,
        }
    }

    /// I6 as it was before the cost slice (the plain walk outward from the guess, each end of
    /// the whole chain), kept for the tests to compare the search with.
    #[cfg(test)]
    pub(crate) fn root_walk(self, p: f64) -> Iv {
        if !(self.lo >= 1.0 && self.hi.is_finite() && (2.0..=MOST_POWER).contains(&p)) {
            return Iv::ENTIRE;
        }
        let f = faults();
        let guess = |s: f64| dmath::exp_f64(dmath::ln_f64(s) / p);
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
        let lo = gauge_at(alpha.lo, beta.lo, p.hi, End::Low);
        let hi = if alpha.hi.is_finite() && beta.hi.is_finite() { gauge_at(alpha.hi, beta.hi, p.lo, End::High) } else { f64::INFINITY };
        Iv { lo: lo.max(0.0), hi }
    }
}

/// One end of `N_p` at one point: that end of `μ · I6(1 + I5(ρ))`, with I6 asked for that end
/// alone (the other end of a corner is never read).
fn gauge_at(a: f64, b: f64, p: f64, end: End) -> f64 {
    let mu = a.max(b);
    if mu == 0.0 {
        return 0.0;
    }
    let rho = (Iv::point(a.min(b)) / Iv::point(mu)).clamp(0.0, 1.0);
    // (The exact `1 + ρ^p` is in `[1, 2]`: narrowed to it, so the root's domain holds.)
    let s = (Iv::ONE + rho.pow(p)).clamp(1.0, 2.0);
    let f = faults();
    if f.exponent_f32 || f.guess_untested {
        let n = Iv::point(mu) * s.root(p);
        return if end == End::Low { n.lo } else { n.hi };
    }
    // `μ > 0` and the root's end at least 1: the product's end is that end's product, rounded
    // outward (as `Iv::point(μ) × [y_lo, y_hi]` gives it).
    match (end, root_end(if end == End::Low { s.lo } else { s.hi }, p, end)) {
        (End::Low, Some(y)) => super::down(super::prod(mu, y)),
        (End::High, Some(y)) => super::up(super::prod(mu, y)),
        (End::Low, None) => f64::NEG_INFINITY,
        (End::High, None) => f64::INFINITY,
    }
}

#[cfg(test)]
mod tests;
