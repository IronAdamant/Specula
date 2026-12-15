//! **Build item 4: a part's enclosure** (DISTANCE_FIELDS.md 7.15, rows R1 to R13), written once,
//! generic over the number ([`Num`]): the `Iv` instance encloses the exact field `E_i` of a
//! part's stored numbers, and the `f64` instance is the same expression at one point (I1's
//! second half), its derived numbers the middles of the enclosed ones (points of the operands).
//!
//! - Every selector (the piece, front or back, the end, 7.13's segment) is read at the ends
//!   of its enclosed argument and every branch it allows is carried and hulled (I2). An `f64`
//!   instance's argument is one number, so it has one branch at each and never hulls.
//! - The monotone pieces (`g`, the hold `h`, the gauge at `p = 4` and `8`) are taken at their
//!   two ends (I3); the gauge at any other squareness by I7's corners ([`Iv::gauge`]).
//! - The `f64` instance's root (I6 has no `f64` expression) is the least `y ≥ 1` whose power,
//!   evaluated in `f64` by I5's own products and roots, reaches `s`: that lies inside I6's
//!   bracket at every point of its operand (both ends were tested by an outward enclosure of
//!   the same chain).
//!
//! An `ENTIRE` or unbounded enclosure is "not proved" at that point.

use super::PartDerived;
use crate::caro::{EggNumbers, Flesh, PartNumbers, ShaftNumbers, MAX_STATIONS};
use specula_core::intervallum::{Iv, Iv3};
use std::ops::{Add, Div, Mul, Neg, Sub};

/// A number the enclosure is written in: `f64` (one point, the same expression) or [`Iv`].
pub(crate) trait Num: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> + Div<Output = Self> + Neg<Output = Self> {
    /// A stored parameter, exactly.
    fn of(x: f64) -> Self;
    /// The low end (the value for `f64`).
    fn lo(self) -> f64;
    /// The ends a selector is read at.
    fn ends(self) -> (f64, f64);
    /// The root of the part at or above 0.
    fn sqrt(self) -> Self;
    fn sqr(self) -> Self;
    fn abs(self) -> Self;
    fn min(self, o: Self) -> Self;
    fn max(self, o: Self) -> Self;
    fn clamp(self, a: f64, b: f64) -> Self;
    /// The hull of two branches' values (an `f64` instance has one branch: never asked).
    fn hull(self, o: Self) -> Self;
    /// `num / den` held to `[0, 1]` (the gauge's ratio, `0 ≤ num ≤ den`), 0 where `den` is 0.
    fn ratio01(num: Self, den: Self) -> Self;
    /// A non-decreasing function at the two ends (I3).
    fn rising(self, f: impl Fn(Self) -> Self) -> Self;
    /// A function non-decreasing in both arguments, at the two corners (I3, I7).
    fn rising2(a: Self, b: Self, f: impl Fn(Self, Self) -> Self) -> Self;
    /// `N_p(a, b)` at any squareness `p ∈ [2, 12]` (I5 to I7).
    fn power_gauge(a: Self, b: Self, p: Self) -> Self;
    /// 7.13's segments `k = min(⌊f s⌋, s − 1)` the share `f` allows (R11).
    fn segments(f: Self, sub: usize) -> (usize, usize);
}

impl Num for f64 {
    fn of(x: f64) -> f64 {
        x
    }
    fn lo(self) -> f64 {
        self
    }
    fn ends(self) -> (f64, f64) {
        (self, self)
    }
    fn sqrt(self) -> f64 {
        self.max(0.0).sqrt()
    }
    fn sqr(self) -> f64 {
        self * self
    }
    fn abs(self) -> f64 {
        f64::abs(self)
    }
    fn min(self, o: f64) -> f64 {
        f64::min(self, o)
    }
    fn max(self, o: f64) -> f64 {
        f64::max(self, o)
    }
    fn clamp(self, a: f64, b: f64) -> f64 {
        f64::clamp(self, a, b)
    }
    fn hull(self, _: f64) -> f64 {
        self
    }
    fn ratio01(num: f64, den: f64) -> f64 {
        if den == 0.0 {
            0.0
        } else {
            (num / den).clamp(0.0, 1.0)
        }
    }
    fn rising(self, f: impl Fn(f64) -> f64) -> f64 {
        f(self)
    }
    fn rising2(a: f64, b: f64, f: impl Fn(f64, f64) -> f64) -> f64 {
        f(a, b)
    }
    fn power_gauge(a: f64, b: f64, p: f64) -> f64 {
        let mu = a.max(b);
        let rho = f64::ratio01(a.min(b), mu);
        mu * root64(1.0 + pow64(rho, p), p)
    }
    fn segments(f: f64, sub: usize) -> (usize, usize) {
        let k = ((f * sub as f64) as usize).min(sub - 1);
        (k, k)
    }
}

impl Num for Iv {
    fn of(x: f64) -> Iv {
        Iv::point(x)
    }
    fn lo(self) -> f64 {
        Iv::lo(self)
    }
    fn ends(self) -> (f64, f64) {
        if faults().midpoint_branch {
            (self.mid(), self.mid())
        } else {
            (Iv::lo(self), Iv::hi(self))
        }
    }
    fn sqrt(self) -> Iv {
        Iv::sqrt(self).unwrap_or(Iv::ENTIRE)
    }
    fn sqr(self) -> Iv {
        Iv::sqr(self)
    }
    fn abs(self) -> Iv {
        Iv::abs(self)
    }
    fn min(self, o: Iv) -> Iv {
        Iv::min(self, o)
    }
    fn max(self, o: Iv) -> Iv {
        Iv::max(self, o)
    }
    fn clamp(self, a: f64, b: f64) -> Iv {
        Iv::clamp(self, a, b)
    }
    fn hull(self, o: Iv) -> Iv {
        Iv::hull(self, o)
    }
    fn ratio01(num: Iv, den: Iv) -> Iv {
        (num / den).clamp(0.0, 1.0)
    }
    fn rising(self, f: impl Fn(Iv) -> Iv) -> Iv {
        Iv::new(f(Iv::point(Iv::lo(self))).lo(), f(Iv::point(Iv::hi(self))).hi()).unwrap_or(Iv::ENTIRE)
    }
    fn rising2(a: Iv, b: Iv, f: impl Fn(Iv, Iv) -> Iv) -> Iv {
        let lo = f(Iv::point(a.lo()), Iv::point(b.lo())).lo();
        let hi = if a.is_bounded() && b.is_bounded() { f(Iv::point(a.hi()), Iv::point(b.hi())).hi() } else { f64::INFINITY };
        Iv::new(lo, hi).unwrap_or(Iv::ENTIRE)
    }
    fn power_gauge(a: Iv, b: Iv, p: Iv) -> Iv {
        if faults().inv_f32 {
            gauge_inv_f32(a, b, p)
        } else {
            Iv::gauge(a, b, p)
        }
    }
    fn segments(f: Iv, sub: usize) -> (usize, usize) {
        let s = Iv::point(sub as f64);
        let (lo, hi) = f.ends();
        let first = if faults().segment_nearest { lo * sub as f64 } else { (Iv::point(lo) * s).lo() };
        let last = if faults().segment_last_dropped { (Iv::point(lo) * s).lo() } else { (Iv::point(hi) * s).hi() };
        // (`f` is in [0, 1], so both are finite and at least 0 but for an outward step: `as`
        // takes the floor of a number at least 0, and 0 for one below.)
        ((first.max(0.0) as usize).min(sub - 1), (last.max(0.0) as usize).min(sub - 1))
    }
}

/// I5's chain in `f64`, in [`Iv::pow`]'s order: the integer part by squarings, then each set
/// fraction bit's root (`x ≥ 0`, `p ≥ 1`). Non-decreasing in `x` (every step is), so its value
/// at a point lies in `Iv::pow`'s enclosure there.
fn pow64(x: f64, p: f64) -> f64 {
    let bits = p.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64 - 1075;
    let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let (mut whole, mut roots) = (0u64, 0u64);
    for j in 0..53i64 {
        if mant >> j & 1 == 1 {
            let power = j + exp;
            if power >= 0 {
                whole += 1u64 << power;
            } else if -power <= 63 {
                roots |= 1u64 << (-power);
            }
        }
    }
    let mut acc: Option<f64> = None;
    let (mut base, mut e) = (x, whole);
    while e > 0 {
        if e & 1 == 1 {
            acc = Some(acc.map_or(base, |a| a * base));
        }
        e >>= 1;
        if e > 0 {
            base *= base;
        }
    }
    let (mut r, mut i) = (x, 1);
    while roots >> i != 0 {
        r = r.max(0.0).sqrt();
        if roots >> i & 1 == 1 {
            acc = Some(acc.map_or(r, |a| a * r));
        }
        i += 1;
    }
    acc.unwrap_or(1.0)
}

/// The `f64` instance's root of `s ∈ [1, 2]`: the least `y` in `[1, ↑√2]` with
/// [`pow64`]`(y, p) ≥ s`, by halving the floats between. (I6's bracket `[y_lo, y_hi]` at any
/// interval holding `s` holds it: `y_lo` was tested by an enclosure whose high end is above
/// `pow64(y_lo)`, so `pow64(y_lo) < s`; `y_hi`'s low end is below `pow64(y_hi)`, so
/// `pow64(y_hi) ≥ s`; and `↑√2` is its fact.)
fn root64(s: f64, p: f64) -> f64 {
    if s <= 1.0 {
        return 1.0;
    }
    let top = 2f64.sqrt().next_up();
    let (mut lo, mut hi) = (1f64.to_bits(), top.to_bits());
    if pow64(top, p) < s {
        return top;
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if pow64(f64::from_bits(mid), p) >= s {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    f64::from_bits(hi)
}

/// The seeded faults of build item 4, which the tests show failing (each `false` here).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Faults {
    /// The stored `f32` span in place of the exact one (fails the oracle, (d)).
    pub(crate) span_f32: bool,
    /// The stored `f32` `1 + σ²` (fails (d) at a cap where it is inexact).
    pub(crate) cap_one_f32: bool,
    /// The root as the power `fl₃₂(1/p)` (fails (d)).
    pub(crate) inv_f32: bool,
    /// Front and back swapped (fails (c) on an asymmetric section).
    pub(crate) front_back_swapped: bool,
    /// The frame's side `s` and across `w` swapped (fails (c)).
    pub(crate) side_across_swapped: bool,
    /// The first segment `⌊f_lo s⌋` with `f_lo s` rounded to nearest (fails at a tie).
    pub(crate) segment_nearest: bool,
    /// R11: the last segment (`⌊↑(f_hi s)⌋`) dropped, set equal to the first (review 3's S11; fails
    /// the selector's upper end).
    pub(crate) segment_last_dropped: bool,
    /// Every selector read at its argument's middle: one branch, no hull (fails (b)).
    pub(crate) midpoint_branch: bool,
    /// R3: the first piece a box allows dropped (only `τ_hi`'s piece read).
    pub(crate) first_piece_dropped: bool,
    /// R3: the last piece a box allows dropped (only `τ_lo`'s piece read).
    pub(crate) last_piece_dropped: bool,
    /// R7: the front's branch taken only where all of `v − o_v` is at or above 0.
    pub(crate) front_dropped: bool,
    /// R7: the back's branch taken only where all of `v − o_v` is below 0.
    pub(crate) back_dropped: bool,
    /// R9: the tail cap taken only where all of `t` is past `t_J` (the review's seed).
    pub(crate) tail_cap_dropped: bool,
}

#[cfg(test)]
static FAULTS_ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    pub(crate) static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { span_f32: false, cap_one_f32: false, inv_f32: false, front_back_swapped: false, side_across_swapped: false, segment_nearest: false, segment_last_dropped: false, midpoint_branch: false, first_piece_dropped: false, last_piece_dropped: false, front_dropped: false, back_dropped: false, tail_cap_dropped: false }) };
}

#[cfg(test)]
pub(crate) fn with_faults<R>(f: Faults, run: impl FnOnce() -> R) -> R {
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

/// The fault `fl₃₂(1/p)`: I7's corners with the root taken as that power, by its bits' roots.
fn gauge_inv_f32(a: Iv, b: Iv, p: Iv) -> Iv {
    let frac = |x: f64, e: f64| -> Iv {
        let bits = e.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i64 - 1075;
        let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
        let (mut acc, mut r) = (Iv::ONE, Iv::point(x));
        for i in 1..64i64 {
            r = r.sqrt().unwrap_or(Iv::ZERO);
            // (Bit `j` of the mantissa weighs `2^(j + exp)`: the one weighing `2⁻ⁱ`.)
            let shift = -i - exp;
            if (0..53).contains(&shift) && mant >> shift & 1 == 1 {
                acc = acc * r;
            }
        }
        acc
    };
    let at = |a: f64, b: f64, p: f64| -> Iv {
        let mu = a.max(b);
        if mu == 0.0 {
            return Iv::ZERO;
        }
        let rho = (Iv::point(a.min(b)) / Iv::point(mu)).clamp(0.0, 1.0);
        let s = (Iv::ONE + rho.pow(p)).clamp(1.0, 2.0);
        let e = f64::from(1.0f32 / p as f32);
        let y = Iv::new(frac(s.lo(), e).lo(), frac(s.hi(), e).hi()).unwrap_or(Iv::ENTIRE);
        Iv::point(mu) * y
    };
    let hi = if a.is_bounded() && b.is_bounded() { at(a.hi(), b.hi(), p.lo()).hi() } else { f64::INFINITY };
    Iv::new(at(a.lo(), b.lo(), p.hi()).lo(), hi).unwrap_or(Iv::ENTIRE)
}

/// A part's derived numbers as one instance takes them (R1, R3, R9): the exact frame's rows,
/// each piece's span, each cap's `1 + σ²`, and the frame's origin (a stored parameter).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs<N> {
    pub(crate) origin: [f64; 3],
    pub(crate) frame: [[N; 3]; 3],
    pub(crate) spans: [N; MAX_STATIONS - 1],
    pub(crate) cap_one: [N; 2],
}

impl Inputs<Iv> {
    /// The enclosed derived numbers of build item 1 (a bone of one station has no span; a
    /// swell no span and no cap).
    fn enclosed(numbers: &PartNumbers, d: &PartDerived) -> Inputs<Iv> {
        let f = faults();
        let mut frame = d.frame.map(|r| r.0);
        if f.side_across_swapped {
            frame.swap(1, 2);
        }
        let mut spans = [Iv::ONE; MAX_STATIONS - 1];
        let mut cap_one = [Iv::ONE; 2];
        let origin = match numbers {
            PartNumbers::Bone(s) => {
                for (j, slot) in spans.iter_mut().enumerate().take(d.spans.len()) {
                    *slot = if f.span_f32 { Iv::point(f64::from(s.pieces[j].span)) } else { d.spans[j] };
                }
                if let Some(c) = d.cap_one {
                    cap_one = if f.cap_one_f32 { s.cap_one.map(|v| Iv::point(f64::from(v))) } else { c };
                }
                s.origin
            }
            PartNumbers::Swell(e) => e.origin,
        };
        Inputs { origin: origin.map(f64::from), frame, spans, cap_one }
    }

    /// Points of the enclosed numbers (their middles): the `f64` instance's derived numbers.
    fn middles(&self) -> Inputs<f64> {
        Inputs { origin: self.origin, frame: self.frame.map(|r| r.map(Iv::mid)), spans: self.spans.map(Iv::mid), cap_one: self.cap_one.map(Iv::mid) }
    }
}

/// **A body's parts, ready to be enclosed at any point** (build item 4): each part's stored
/// numbers and its derived numbers enclosed, once a body. [`Parts::part`] is `[E_i(x)]` over a
/// box `x`; [`Parts::part_f64`] the same expression at one point.
#[derive(Clone, Debug)]
pub struct Parts {
    numbers: Vec<PartNumbers>,
    enclosed: Vec<Inputs<Iv>>,
    middles: Vec<Inputs<f64>>,
}

impl Parts {
    /// Every part of `flesh`, with its derived numbers from `derived` ([`super::Derived::of`]
    /// of the same body).
    pub fn of(flesh: &Flesh, derived: &super::Derived) -> Parts {
        let n = flesh.parts().min(derived.parts.len());
        let numbers: Vec<PartNumbers> = (0..n).map(|i| flesh.part_numbers(i)).collect();
        let enclosed: Vec<Inputs<Iv>> = numbers.iter().zip(&derived.parts).map(|(p, d)| Inputs::enclosed(p, d)).collect();
        let middles = enclosed.iter().map(Inputs::middles).collect();
        Parts { numbers, enclosed, middles }
    }

    /// How many parts.
    pub fn len(&self) -> usize {
        self.numbers.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.numbers.is_empty()
    }

    /// **`[E_i(x)]`**: part `i`'s exact field over the box `x`, enclosed (R1 to R13). `ENTIRE`
    /// or an infinite end is "not proved".
    pub fn part(&self, i: usize, x: Iv3) -> Iv {
        part(&self.numbers[i], &self.enclosed[i], x.0)
    }

    /// The same expression in `f64` at the point `x`, with the derived numbers at their
    /// enclosures' middles: inside [`Parts::part`] at any box holding `x` (I1's second half).
    pub fn part_f64(&self, i: usize, x: [f64; 3]) -> f64 {
        part(&self.numbers[i], &self.middles[i], x)
    }

    /// Part `i`'s capsule term over the box, enclosed (R14's cull reads it).
    pub(crate) fn capsule(&self, i: usize, x: Iv3) -> Iv {
        capsule(&self.numbers[i], &self.enclosed[i], x.0)
    }
}

/// R1: the point in the part's exact frame; then the bone's rows or the swell's.
pub(crate) fn part<N: Num>(numbers: &PartNumbers, inp: &Inputs<N>, x: [N; 3]) -> N {
    let l = local(inp, x);
    match numbers {
        PartNumbers::Bone(s) => bone(s, inp, l),
        PartNumbers::Swell(e) => swell(e, l),
    }
}

/// The part's capsule term alone, the same expression as [`part_and_capsule`]'s (R14's cull
/// reads it before the part's value is asked).
pub(crate) fn capsule<N: Num>(numbers: &PartNumbers, inp: &Inputs<N>, x: [N; 3]) -> N {
    let l = local(inp, x);
    match numbers {
        PartNumbers::Bone(s) => bone_capsule(s, l),
        PartNumbers::Swell(e) => swell_capsule(e, l),
    }
}

/// R1: the point in the part's exact frame.
fn local<N: Num>(inp: &Inputs<N>, x: [N; 3]) -> [N; 3] {
    let o = inp.origin;
    let d = [x[0] - N::of(o[0]), x[1] - N::of(o[1]), x[2] - N::of(o[2])];
    let row = |r: [N; 3]| d[0] * r[0] + d[1] * r[1] + d[2] * r[2];
    [row(inp.frame[0]), row(inp.frame[1]), row(inp.frame[2])]
}

/// R2's capsule term `√(g² + v² + w²) − R`, `g(t) = t − clamp(t, t₀, t_J)` non-decreasing (I3).
fn bone_capsule<N: Num>(s: &ShaftNumbers, l: [N; 3]) -> N {
    let (t0, tj) = (f64::from(s.t0), f64::from(s.t1));
    let past = move |x: N| x - x.clamp(t0, tj);
    let g = l[0].rising(past);
    (g.sqr() + l[1].sqr() + l[2].sqr()).sqrt() - N::of(f64::from(s.radius))
}

/// A swell's capsule term `|l| − most`.
fn swell_capsule<N: Num>(e: &EggNumbers, l: [N; 3]) -> N {
    (l[0].sqr() + l[1].sqr() + l[2].sqr()).sqrt() - N::of(f64::from(e.most))
}

fn hull<N: Num>(acc: Option<N>, v: N) -> Option<N> {
    Some(acc.map_or(v, |a| a.hull(v)))
}

/// The piece `τ` is on: the count of stations `t₁ … t_{J−1}` strictly below it (caro's
/// `locate`, read on the exact `τ`).
fn piece_of(s: &ShaftNumbers, tau: f64) -> usize {
    let mut i = 0;
    while i + 2 < s.count && tau > f64::from(s.stations[i + 1]) {
        i += 1;
    }
    i
}

/// A bone part (R2 to R12).
fn bone<N: Num>(s: &ShaftNumbers, inp: &Inputs<N>, l: [N; 3]) -> N {
    let (t0, tj) = (f64::from(s.t0), f64::from(s.t1));
    let t = l[0];
    // R2: the capsule term.
    let c = bone_capsule(s, l);
    // R3: τ, every piece its interval allows (I2), `f` with the exact span.
    let tau = t.clamp(t0, tj);
    let (lo, hi) = tau.ends();
    let (first, last) = if s.count <= 1 { (0, 0) } else { (piece_of(s, lo), piece_of(s, hi)) };
    let fl = faults();
    let (first, last) = if fl.first_piece_dropped { (last, last) } else if fl.last_piece_dropped { (first, first) } else { (first, last) };
    let mut acc = None;
    for i in first..=last {
        let f = if s.count <= 1 { N::of(0.0) } else { ((tau - N::of(f64::from(s.pieces[i].t0))) / inp.spans[i]).clamp(0.0, 1.0) };
        acc = hull(acc, weak(s, inp, l, i, f));
    }
    // R12: the part's value.
    acc.map_or(c, |w| w.max(c))
}

/// A Hermite piece `[y0, y1, Δ s0, Δ s1]` at the share `f` (caro's `hermite`, R4).
fn hermite<N: Num>(c: [f32; 4], f: N) -> N {
    let one = N::of(1.0);
    let g = one - f;
    let h00 = (one + N::of(2.0) * f) * g * g;
    let h01 = f * f * (N::of(3.0) - N::of(2.0) * f);
    let h10 = f * g * g;
    let h11 = -(f * f * g);
    h00 * N::of(f64::from(c[0])) + h01 * N::of(f64::from(c[1])) + h10 * N::of(f64::from(c[2])) + h11 * N::of(f64::from(c[3]))
}

/// 7.3's hold, eased (`eased`): its branch decided at a number (I3 hands it points).
fn eased<N: Num>(n: N) -> N {
    let v = n.lo();
    if v <= 2.0 {
        n
    } else if v < 3.0 {
        let o = n - N::of(2.0);
        n - N::of(0.5) * o * o
    } else {
        N::of(2.5)
    }
}

/// R8: `N_p(a, b)`: `p = 2` by I1 on `√(a² + b²)`; 4 and 8 by caro's root chains at I7's two
/// corners (the ratio held to `[0, 1]`); any other by I7.
fn gauge<N: Num>(square: Option<f32>, a: N, b: N, p: N) -> N {
    let one = N::of(1.0);
    match square {
        Some(2.0) => (a.sqr() + b.sqr()).sqrt(),
        Some(4.0) => N::rising2(a, b, |a, b| {
            let w = a.max(b);
            let r = N::ratio01(a.min(b), w);
            let r2 = r * r;
            w * (one + r2 * r2).sqrt().sqrt()
        }),
        Some(8.0) => N::rising2(a, b, |a, b| {
            let w = a.max(b);
            let r = N::ratio01(a.min(b), w);
            let r4 = r * r * (r * r);
            w * (one + r4 * r4).sqrt().sqrt().sqrt()
        }),
        _ => N::power_gauge(a, b, p),
    }
}

/// R4 to R11 on piece `i` at share `f`: `ψ/L` or `ψ r(τ)`.
fn weak<N: Num>(s: &ShaftNumbers, inp: &Inputs<N>, l: [N; 3], i: usize, f: N) -> N {
    let p = &s.pieces[i];
    let zero = N::of(0.0);
    // R4: the profile. (A plain bone's back is its front, its offsets 0: 7.12 with `qb = q`.)
    let a = hermite(p.a, f);
    let front = hermite(p.q, f) * a;
    let (back, ou, ov) = if s.plain { (front, zero, zero) } else { (hermite(p.qb, f) * a, hermite(p.ou, f), hermite(p.ov, f)) };
    // R5: the squareness; R6: the least half size.
    let one = (s.plain || s.one_square).then_some(s.square);
    let square = match one {
        Some(q) => N::of(f64::from(q)),
        None => hermite(p.p, f).clamp(2.0, 12.0),
    };
    let m = a.min(front).min(back);
    // R7: the offset, front or back by the sign of `v − o_v` (I2 over both where it holds 0).
    let (u, v) = if s.plain { (l[1], l[2]) } else { (l[1] - ou, l[2] - ov) };
    // (I5's `x ≥ 0`, T8: each ratio is at least 0 exactly, but an outward step takes a quotient
    // of 0 to the least subnormal below it; held to `[0, ∞)`, which loses nothing.)
    let alpha = (u.abs() / a).clamp(0.0, f64::INFINITY);
    let (front, back) = if faults().front_back_swapped { (back, front) } else { (front, back) };
    let (vlo, vhi) = v.ends();
    let fl = faults();
    let (front_from, back_from) = (if fl.front_dropped { vlo } else { vhi }, if fl.back_dropped { vhi } else { vlo });
    let mut ns = None;
    if front_from >= 0.0 {
        ns = hull(ns, gauge(one, alpha, (v.clamp(0.0, f64::INFINITY).abs() / front).clamp(0.0, f64::INFINITY), square));
    }
    if back_from < 0.0 {
        ns = hull(ns, gauge(one, alpha, (v.clamp(f64::NEG_INFINITY, 0.0).abs() / back).clamp(0.0, f64::INFINITY), square));
    }
    let ns = ns.unwrap_or(zero);
    // R9: past an end, its cap (I2 over both where `t` may be `t_J`).
    let (t0, tj) = (f64::from(s.t0), f64::from(s.t1));
    let past = move |x: N| x - x.clamp(t0, tj);
    let t = l[0];
    let (tlo, thi) = t.ends();
    let mut n = None;
    let tail_from = if fl.tail_cap_dropped { tlo } else { thi };
    for (end, take, part) in [(0, tlo <= tj, t.clamp(f64::NEG_INFINITY, tj)), (1, tail_from > tj, t.clamp(tj, f64::INFINITY))] {
        if take {
            let eps = part.rising(past) / m;
            let sigma = N::of(f64::from(s.cap[end]));
            n = hull(n, (inp.cap_one[end] * eps.sqr() + ns.sqr()).sqrt() - sigma * eps.abs());
        }
    }
    let n = n.unwrap_or(ns);
    // R10: the hold; R11: `ψ` and its divisor.
    let psi = m * (n.rising(eased) - N::of(1.0));
    if s.local {
        let sub = usize::from(p.sub.max(1));
        let (k0, k1) = N::segments(f, sub);
        let mut r = None;
        for k in k0..=k1 {
            let w = f * N::of(sub as f64) - N::of(k as f64);
            let at = usize::from(p.base) + k;
            let (r0, r1) = (N::of(f64::from(s.knots[at])), N::of(f64::from(s.knots[at + 1])));
            r = hull(r, r0 + w * (r1 - r0));
        }
        psi * r.unwrap_or(zero)
    } else {
        psi / N::of(f64::from(s.lip))
    }
}

/// R13: a swell, `max(least (|l ⊙ inv| − 1), |l| − most)`.
fn swell<N: Num>(e: &EggNumbers, l: [N; 3]) -> N {
    let inv = e.inv.map(|v| N::of(f64::from(v)));
    let k = ((l[0] * inv[0]).sqr() + (l[1] * inv[1]).sqr() + (l[2] * inv[2]).sqr()).sqrt();
    let c = swell_capsule(e, l);
    (N::of(f64::from(e.least)) * (k - N::of(1.0))).max(c)
}
