//! **Intervals of `f64` with outward rounding**: a closed interval `[lo, hi]` that is proved to
//! hold the exact real result of every operation applied to any reals its operands hold.
//!
//! # What is proved, and how
//!
//! Every operation works out its result's two ends with ordinary `f64` arithmetic (rounded to
//! nearest, as IEEE 754 requires of `+`, `−`, `×`, `÷` and `sqrt`; Rust gives exactly these,
//! with no fused multiply-add and no fast-maths) and then **steps each end one float outward**
//! (`next_down` for the low end, `next_up` for the high). That is enough:
//!
//! - *One step covers one rounding.* Let `r` be `v` rounded to nearest. If `v < r`, `v` is at
//!   most half the spacing below `r` from it, which is less than the whole spacing, so
//!   `v > r.next_down()`. If `v > r`, likewise `v < r.next_up()`. This holds where `r` is a power
//!   of two (the spacing below is half that above: half of the smaller still falls short of it),
//!   in the subnormal range (the spacing there is the least subnormal, and results that round to
//!   zero are within half of it) and at overflow (a `v` past `f64::MAX` rounds to `MAX` or to
//!   infinity, and `MAX.next_up()` is infinity).
//! - *The ends are where the exact range ends.* Each operation's exact range over its operands
//!   is reached at their ends (`+`, `−`, `×`, `÷`: at the four corners; `sqr`: at an end or at
//!   zero; `sqrt`, `min`, `max`, `abs`: monotone or piecewise so), so rounding those ends outward
//!   bounds the whole range.
//! - *Rounding is monotone*, so the `f64` evaluation of the same expression at any point of the
//!   operands also lies in the result: an interval evaluation of an expression holds both the
//!   exact value and the plain `f64` evaluation of that expression, at every point of its box.
//!
//! `min`, `max`, `abs`, `hull`, `intersect` and `clamp` round nothing and step nothing.
//!
//! **Infinities and the unknown.** An end may be infinite. `0 × ∞` is taken as `0` (the
//! operands hold reals only, and `0 × x = 0` for every real `x`). Any other undefined end
//! (`∞ − ∞`, `∞ / ∞`) and a division by an interval that holds zero give [`Iv::ENTIRE`], the
//! whole line: never a wrong answer, only no answer. A NaN never enters an interval, and
//! neither does an interval that holds no real (`[∞, ∞]`, `[−∞, −∞]`): [`Iv::point`] turns a
//! NaN or an infinite value into `ENTIRE`, and [`Iv::new`] refuses them.
//!
//! **What is assumed.** That the hardware rounds `+ − × ÷ sqrt` to nearest (the IEEE 754
//! default; Rust never changes the rounding mode), and that `f64::sqrt` is correctly rounded
//! (IEEE 754 requires it; Rust documents it). Nothing transcendental is offered here: a bound of
//! a `dmath` function would need that function's own error bound, which `dmath` does not state.
//! **Powers, roots and the gauge** ([`Iv::pow`], [`Iv::root`], [`Iv::gauge`]; DISTANCE_FIELDS.md
//! 7.15, I5 to I7) are built of the operations above alone, in `potentia`; a root's guess comes
//! from `dmath` and is tested, never relied on.
//!
//! The tests hold every operation against exact truths (dyadic values compared exactly, sums
//! by [`crate::numerus::exact_sign`]), on adversarial inputs (subnormals, huge values, mixed
//! signs, zeros of both signs), and show the checker failing an operation without the outward
//! step.

use std::ops::{Add, Div, Mul, Neg, Sub};

/// A closed interval of reals, `lo ≤ hi`, either end possibly infinite; never NaN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iv {
    lo: f64,
    hi: f64,
}

/// The low end of an exact value computed as `x` (rounded to nearest): one float below, and
/// minus infinity for an undefined one.
#[inline]
fn down(x: f64) -> f64 {
    if x.is_nan() {
        f64::NEG_INFINITY
    } else {
        x.next_down()
    }
}

/// The high end, likewise.
#[inline]
fn up(x: f64) -> f64 {
    if x.is_nan() {
        f64::INFINITY
    } else {
        x.next_up()
    }
}

/// `a × b`, with `0 × ∞ = 0` (the operands are reals).
#[inline]
fn prod(a: f64, b: f64) -> f64 {
    if a == 0.0 || b == 0.0 {
        0.0
    } else {
        a * b
    }
}

/// The least of four (NaN never reaches here but through `∞/∞`, which the caller refuses).
#[inline]
fn least4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    a.min(b).min(c.min(d))
}

#[inline]
fn most4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    a.max(b).max(c.max(d))
}

mod potentia;
pub use potentia::{MOST_POWER, MOST_STEPS};

impl Iv {
    /// Every real.
    pub const ENTIRE: Iv = Iv { lo: f64::NEG_INFINITY, hi: f64::INFINITY };
    /// `[0, 0]`.
    pub const ZERO: Iv = Iv { lo: 0.0, hi: 0.0 };
    /// `[1, 1]`.
    pub const ONE: Iv = Iv { lo: 1.0, hi: 1.0 };
    /// `[−1, 1]`: what a component of a unit vector can be.
    pub const UNIT: Iv = Iv { lo: -1.0, hi: 1.0 };

    /// The one value `x` (exactly: no step outward). A NaN or an infinite `x` (which is no
    /// real) gives [`Iv::ENTIRE`].
    pub fn point(x: f64) -> Iv {
        if !x.is_finite() {
            Iv::ENTIRE
        } else {
            Iv { lo: x, hi: x }
        }
    }

    /// `[lo, hi]`, or `None` when an end is NaN, `lo > hi`, or the interval holds no real
    /// (`lo = +∞` or `hi = −∞`).
    pub fn new(lo: f64, hi: f64) -> Option<Iv> {
        (lo <= hi && lo < f64::INFINITY && hi > f64::NEG_INFINITY).then_some(Iv { lo, hi })
    }

    /// The low end.
    pub fn lo(self) -> f64 {
        self.lo
    }

    /// The high end.
    pub fn hi(self) -> f64 {
        self.hi
    }

    /// `hi − lo`, rounded up (so never less than the true width).
    pub fn width(self) -> f64 {
        up(self.hi - self.lo).max(0.0)
    }

    /// The middle, rounded (a value inside for any finite interval; not a bound).
    pub fn mid(self) -> f64 {
        (self.lo * 0.5 + self.hi * 0.5).clamp(self.lo, self.hi)
    }

    /// Whether `x` is inside.
    pub fn contains(self, x: f64) -> bool {
        self.lo <= x && x <= self.hi
    }

    /// Whether zero is inside.
    pub fn contains_zero(self) -> bool {
        self.contains(0.0)
    }

    /// Whether both ends are finite.
    pub fn is_bounded(self) -> bool {
        self.lo.is_finite() && self.hi.is_finite()
    }

    /// The least interval holding both.
    pub fn hull(self, o: Iv) -> Iv {
        Iv { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }

    /// The values in both, or `None` when they share none.
    pub fn intersect(self, o: Iv) -> Option<Iv> {
        Iv::new(self.lo.max(o.lo), self.hi.min(o.hi))
    }

    /// `self ∩ o`, or `self` when they share nothing (for narrowing by a fact known to hold:
    /// when both are sound they always meet, and an empty meet can only come of a fault, which
    /// this then does not hide by inventing a value).
    pub fn narrow(self, o: Iv) -> Iv {
        self.intersect(o).unwrap_or(self)
    }

    /// The square: the exact range of `x²` over the interval, rounded outward (never below 0).
    pub fn sqr(self) -> Iv {
        let (a, b) = (prod(self.lo, self.lo), prod(self.hi, self.hi));
        if self.contains_zero() {
            Iv { lo: 0.0, hi: up(a.max(b)) }
        } else {
            Iv { lo: down(a.min(b)).max(0.0), hi: up(a.max(b)) }
        }
    }

    /// The square root of the part at or above zero; `None` when the whole interval is below
    /// zero. (A negative part is dropped: what it holds has no real root.)
    pub fn sqrt(self) -> Option<Iv> {
        if self.hi < 0.0 {
            return None;
        }
        let lo = self.lo.max(0.0);
        Some(Iv { lo: down(lo.sqrt()).max(0.0), hi: up(self.hi.sqrt()) })
    }

    /// The lesser of two values from each (exact).
    pub fn min(self, o: Iv) -> Iv {
        Iv { lo: self.lo.min(o.lo), hi: self.hi.min(o.hi) }
    }

    /// The greater (exact).
    pub fn max(self, o: Iv) -> Iv {
        Iv { lo: self.lo.max(o.lo), hi: self.hi.max(o.hi) }
    }

    /// `|x|` (exact).
    pub fn abs(self) -> Iv {
        if self.lo >= 0.0 {
            self
        } else if self.hi <= 0.0 {
            Iv { lo: -self.hi, hi: -self.lo }
        } else {
            Iv { lo: 0.0, hi: (-self.lo).max(self.hi) }
        }
    }

    /// `x` held to `[a, b]` (`a ≤ b`), as `max(min(x, b), a)` (exact).
    pub fn clamp(self, a: f64, b: f64) -> Iv {
        Iv { lo: self.lo.min(b).max(a), hi: self.hi.min(b).max(a) }
    }

    /// `x × c` for one value `c` (a scale), rounded outward.
    pub fn scale(self, c: f64) -> Iv {
        self * Iv::point(c)
    }

    /// `x |x|`: increasing, so its range is its ends' (rounded outward).
    pub fn signed_sqr(self) -> Iv {
        Iv { lo: down(prod(self.lo, self.lo.abs())), hi: up(prod(self.hi, self.hi.abs())) }
    }
}

impl Add for Iv {
    type Output = Iv;
    fn add(self, o: Iv) -> Iv {
        Iv { lo: down(self.lo + o.lo), hi: up(self.hi + o.hi) }
    }
}

impl Sub for Iv {
    type Output = Iv;
    fn sub(self, o: Iv) -> Iv {
        Iv { lo: down(self.lo - o.hi), hi: up(self.hi - o.lo) }
    }
}

impl Neg for Iv {
    type Output = Iv;
    fn neg(self) -> Iv {
        Iv { lo: -self.hi, hi: -self.lo }
    }
}

impl Mul for Iv {
    type Output = Iv;
    fn mul(self, o: Iv) -> Iv {
        let (a, b, c, d) = (prod(self.lo, o.lo), prod(self.lo, o.hi), prod(self.hi, o.lo), prod(self.hi, o.hi));
        Iv { lo: down(least4(a, b, c, d)), hi: up(most4(a, b, c, d)) }
    }
}

impl Div for Iv {
    type Output = Iv;
    /// `x / y` for `y` an interval that excludes zero; [`Iv::ENTIRE`] ("unbounded") when it
    /// holds zero, or when an end is undefined (`∞ / ∞`).
    fn div(self, o: Iv) -> Iv {
        if o.contains_zero() {
            return Iv::ENTIRE;
        }
        let q = [self.lo / o.lo, self.lo / o.hi, self.hi / o.lo, self.hi / o.hi];
        if q.iter().any(|v| v.is_nan()) {
            return Iv::ENTIRE;
        }
        Iv { lo: down(least4(q[0], q[1], q[2], q[3])), hi: up(most4(q[0], q[1], q[2], q[3])) }
    }
}

/// A 3-vector of intervals: a box of points or of vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iv3(pub [Iv; 3]);

impl Add for Iv3 {
    type Output = Iv3;
    /// The sum, component by component.
    fn add(self, o: Iv3) -> Iv3 {
        Iv3([self.0[0] + o.0[0], self.0[1] + o.0[1], self.0[2] + o.0[2]])
    }
}

impl Iv3 {
    /// The box `[lo, hi]` (corner by corner), or `None` when a side is empty or NaN.
    pub fn new(lo: [f64; 3], hi: [f64; 3]) -> Option<Iv3> {
        Some(Iv3([Iv::new(lo[0], hi[0])?, Iv::new(lo[1], hi[1])?, Iv::new(lo[2], hi[2])?]))
    }

    /// The one point `p`.
    pub fn point(p: [f64; 3]) -> Iv3 {
        Iv3(p.map(Iv::point))
    }

    /// Each component minus a point's (rounded outward).
    pub fn sub_point(self, p: [f64; 3]) -> Iv3 {
        Iv3([self.0[0] - Iv::point(p[0]), self.0[1] - Iv::point(p[1]), self.0[2] - Iv::point(p[2])])
    }

    /// Each component times one interval.
    pub fn times(self, s: Iv) -> Iv3 {
        Iv3(self.0.map(|c| c * s))
    }

    /// `Σ xᵢ yᵢ`, rounded outward: holds every `x · y` with `x` in one box and `y` in the
    /// other (taken independently: the exact range of that when the boxes are independent).
    pub fn dot(self, o: Iv3) -> Iv {
        self.0[0] * o.0[0] + self.0[1] * o.0[1] + self.0[2] * o.0[2]
    }

    /// `Σ xᵢ c_i` with `c` a fixed vector.
    pub fn dot_point(self, c: [f64; 3]) -> Iv {
        self.dot(Iv3::point(c))
    }

    /// `|x|²`: each square is its component's exact range, and the components vary
    /// independently, so this is the exact range over the box (rounded outward).
    pub fn sqr_len(self) -> Iv {
        self.0[0].sqr() + self.0[1].sqr() + self.0[2].sqr()
    }

    /// `|x|`: a sound enclosure of the length over the box, exact but for rounding (the root
    /// of [`Iv3::sqr_len`]; never below zero).
    pub fn len(self) -> Iv {
        self.sqr_len().sqrt().unwrap_or(Iv::ZERO)
    }

    /// The hull of two boxes.
    pub fn hull(self, o: Iv3) -> Iv3 {
        Iv3([self.0[0].hull(o.0[0]), self.0[1].hull(o.0[1]), self.0[2].hull(o.0[2])])
    }

    /// [`Iv::narrow`] component by component.
    pub fn narrow(self, o: Iv3) -> Iv3 {
        Iv3([self.0[0].narrow(o.0[0]), self.0[1].narrow(o.0[1]), self.0[2].narrow(o.0[2])])
    }

    /// Whether the point is inside.
    pub fn contains(self, p: [f64; 3]) -> bool {
        (0..3).all(|k| self.0[k].contains(p[k]))
    }

    /// **The range of each component of `x / |x|` over the box**, exact but for rounding.
    ///
    /// `xᵢ / sqrt(xᵢ² + R)` (with `R` the sum of the other components' squares) rises with
    /// `xᵢ` (its derivative is `R / (xᵢ² + R)^(3/2) ≥ 0`), and for fixed `xᵢ` falls as `R`
    /// grows when `xᵢ > 0` and rises when `xᵢ < 0`. So its least is at `xᵢ`'s low end with
    /// `R` at its greatest if that end is positive and at its least otherwise, and its
    /// greatest likewise at the high end. Each is evaluated as an interval and held to
    /// `[−1, 1]`.
    ///
    /// Where the box holds the zero vector the direction is undefined at that point. What is
    /// returned is still the monotone bound above, not `[−1, 1]`: at a low end of zero, `R` is
    /// taken at its greatest, where the component is `0`, the least of its values at that end
    /// over every non-zero point (likewise at a high end of zero). It holds the component of
    /// every non-zero point of the box, so every limit of them (about `[0, 1]` for a side
    /// `[0, h]` whose other sides reach off zero). Where `R` is zero all over the box (the other
    /// components are zero) an end of zero gives `0 / 0`, and that end is `∓1`: loose, never
    /// wrong.
    pub fn direction(self) -> Iv3 {
        let sq = [self.0[0].sqr(), self.0[1].sqr(), self.0[2].sqr()];
        let mut out = [Iv::UNIT; 3];
        for (i, slot) in out.iter_mut().enumerate() {
            let rest = sq[(i + 1) % 3] + sq[(i + 2) % 3];
            let at = |x: f64, r: f64| -> Iv {
                let x = Iv::point(x);
                let den = (x.sqr() + Iv::point(r)).sqrt().unwrap_or(Iv::ZERO);
                (x / den).clamp(-1.0, 1.0)
            };
            let (xl, xh) = (self.0[i].lo, self.0[i].hi);
            // (At an end of zero the component is zero for every R > 0, and the directions
            // near the zero vector have it of that end's sign; R at its greatest keeps 0/0
            // away unless the whole box is the zero vector, where `at` gives [-1, 1].)
            let lo = at(xl, if xl >= 0.0 { rest.hi } else { rest.lo }).lo;
            let hi = at(xh, if xh > 0.0 { rest.lo } else { rest.hi }).hi;
            *slot = if lo <= hi { Iv { lo, hi } } else { Iv::UNIT };
        }
        Iv3(out)
    }
}

#[cfg(test)]
mod tests;
