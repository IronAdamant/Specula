//! Every operation against exact truths, on adversarial inputs.
//!
//! Products, quotients and roots are decided exactly by comparing dyadic numbers (a float is
//! `±m · 2^e` with `m < 2^53`, and a product of two is `m₁m₂ · 2^(e₁+e₂)` with `m₁m₂ < 2^106`,
//! which `u128` holds). Sums are decided by [`crate::numerus::exact_sign`].

use super::*;
use crate::numerus::exact_sign;
use std::cmp::Ordering;

/// A seeded stream (SplitMix64).
struct Seq(u64);

impl Seq {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A finite float, adversarially spread: any bit pattern (every exponent, subnormals), small
    /// integers, values near one, the edges (zeros of both signs, the least subnormal, the
    /// least normal), each with either sign. `|x| < 2^limit`.
    fn float(&mut self, limit: i32) -> f64 {
        let sign = if self.next() & 1 == 0 { 1.0 } else { -1.0 };
        let x = match self.next() % 6 {
            0 => f64::from_bits(self.next() & 0x7fff_ffff_ffff_ffff),
            1 => (self.next() % 17) as f64,
            2 => 1.0 + (self.next() >> 12) as f64 / 4_503_599_627_370_496.0,
            3 => [0.0, -0.0, f64::from_bits(1), f64::MIN_POSITIVE, f64::from_bits(0x000f_ffff_ffff_ffff), 0.5][(self.next() % 6) as usize],
            4 => f64::from_bits(self.next() % 0x0040_0000_0000_0000), // subnormal and smallest normals
            _ => {
                let m = 1.0 + (self.next() >> 12) as f64 / 4_503_599_627_370_496.0;
                let e = (self.next() % 200) as i32 - 100;
                m * pow2(e)
            }
        };
        if !x.is_finite() || x.abs() >= pow2(limit) {
            return sign * 3.0;
        }
        sign * x
    }

    /// An interval of two such floats, and a few floats in it (its ends among them).
    fn interval(&mut self, limit: i32) -> (Iv, Vec<f64>) {
        let (a, b) = (self.float(limit), self.float(limit));
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let mut pts = vec![lo, hi];
        for _ in 0..3 {
            let t = (self.next() >> 11) as f64 / 9_007_199_254_740_992.0;
            let v = lo + (hi - lo) * t;
            pts.push(if v.is_finite() { v.clamp(lo, hi) } else { lo * 0.5 + hi * 0.5 });
        }
        (Iv::new(lo, hi).unwrap(), pts)
    }
}

/// `2^e` for `-1022 <= e <= 1024` (infinity at 1024).
fn pow2(e: i32) -> f64 {
    f64::from_bits(((e + 1023) as u64) << 52)
}

/// An exact dyadic value `±m · 2^e`.
#[derive(Clone, Copy, Debug)]
struct Dy {
    neg: bool,
    m: u128,
    e: i32,
}

fn dy(x: f64) -> Dy {
    assert!(x.is_finite());
    let bits = x.to_bits();
    let ex = ((bits >> 52) & 0x7ff) as i32;
    let f = (bits & 0x000f_ffff_ffff_ffff) as u128;
    let (m, e) = if ex == 0 { (f, -1074) } else { (f | (1 << 52), ex - 1075) };
    Dy { neg: x.is_sign_negative() && m != 0, m, e }
}

fn dy_mul(a: Dy, b: Dy) -> Dy {
    let m = a.m * b.m;
    Dy { neg: (a.neg != b.neg) && m != 0, m, e: a.e + b.e }
}

fn bitlen(m: u128) -> i32 {
    128 - m.leading_zeros() as i32
}

/// `|a|` against `|b|`, exactly.
fn mag_cmp(a: Dy, b: Dy) -> Ordering {
    match (a.m == 0, b.m == 0) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        _ => {}
    }
    let (ta, tb) = (a.e + bitlen(a.m), b.e + bitlen(b.m));
    if ta != tb {
        return ta.cmp(&tb);
    }
    // Same top bit: the exponents differ by at most the mantissas' lengths' difference.
    if a.e >= b.e {
        (a.m << (a.e - b.e)).cmp(&b.m)
    } else {
        a.m.cmp(&(b.m << (b.e - a.e)))
    }
}

fn cmp(a: Dy, b: Dy) -> Ordering {
    let sa = if a.m == 0 { 0 } else if a.neg { -1 } else { 1 };
    let sb = if b.m == 0 { 0 } else if b.neg { -1 } else { 1 };
    if sa != sb {
        return sa.cmp(&sb);
    }
    match sa {
        0 => Ordering::Equal,
        1 => mag_cmp(a, b),
        _ => mag_cmp(b, a),
    }
}

/// Whether the float `x` (possibly infinite) is at most the exact value `v`.
fn le(x: f64, v: Dy) -> bool {
    if x == f64::NEG_INFINITY {
        return true;
    }
    if x == f64::INFINITY {
        return false;
    }
    cmp(dy(x), v) != Ordering::Greater
}

fn ge(x: f64, v: Dy) -> bool {
    if x == f64::INFINITY {
        return true;
    }
    if x == f64::NEG_INFINITY {
        return false;
    }
    cmp(dy(x), v) != Ordering::Less
}

fn holds(r: Iv, v: Dy) -> bool {
    le(r.lo(), v) && ge(r.hi(), v)
}

/// Whether `lo ≤ Σ terms ≤ hi`, exactly.
fn holds_sum(r: Iv, terms: &[f64]) -> bool {
    let lo_ok = r.lo() == f64::NEG_INFINITY || {
        let mut t = terms.to_vec();
        t.push(-r.lo());
        exact_sign(&t).expect("no overflow below 2^1020") >= 0
    };
    let hi_ok = r.hi() == f64::INFINITY || {
        let mut t: Vec<f64> = terms.iter().map(|x| -x).collect();
        t.push(r.hi());
        exact_sign(&t).expect("no overflow below 2^1020") >= 0
    };
    lo_ok && hi_ok
}

/// Every float `q` the interval division may give for `x / y` (`y` ≠ 0), checked as
/// `lo · y ≤ x ≤ hi · y` (for `y > 0`; the other way for `y < 0`), exactly.
fn holds_quotient(r: Iv, x: f64, y: f64) -> bool {
    let (vx, vy) = (dy(x), dy(y));
    let side = |q: f64, want_le: bool| -> bool {
        if q.is_infinite() {
            return (q < 0.0) == want_le;
        }
        let prod = dy_mul(dy(q), vy);
        // q ≤ x/y  ⇔  q·y ≤ x when y > 0, and q·y ≥ x when y < 0.
        let o = cmp(prod, vx);
        if (y > 0.0) == want_le {
            o != Ordering::Greater
        } else {
            o != Ordering::Less
        }
    };
    side(r.lo(), true) && side(r.hi(), false)
}

/// Runs `check` over many interval pairs; returns how many points failed.
fn failures(seed: u64, limit: i32, n: usize, op: &dyn Fn(Iv, Iv) -> Iv, truth: &dyn Fn(Iv, f64, f64) -> bool) -> usize {
    let mut s = Seq(seed);
    let mut bad = 0;
    for _ in 0..n {
        let (x, xs) = s.interval(limit);
        let (y, ys) = s.interval(limit);
        let r = op(x, y);
        for &a in &xs {
            for &b in &ys {
                if !truth(r, a, b) {
                    bad += 1;
                }
            }
        }
    }
    bad
}

const N: usize = 4000;

#[test]
fn a_sum_and_a_difference_hold_the_exact_result() {
    assert_eq!(failures(1, 1020, N, &|x, y| x + y, &|r, a, b| holds_sum(r, &[a, b])), 0);
    assert_eq!(failures(2, 1020, N, &|x, y| x - y, &|r, a, b| holds_sum(r, &[a, -b])), 0);
}

#[test]
fn a_product_holds_the_exact_result_over_the_whole_range() {
    // No limit: products overflow and underflow here.
    assert_eq!(failures(3, 1024, N, &|x, y| x * y, &|r, a, b| holds(r, dy_mul(dy(a), dy(b)))), 0);
}

#[test]
fn a_quotient_holds_the_exact_result_or_says_unbounded() {
    let mut unbounded = 0;
    let bad = failures(
        4,
        1024,
        N,
        &|x, y| x / y,
        &|r, a, b| {
            if b == 0.0 {
                return r == Iv::ENTIRE;
            }
            holds_quotient(r, a, b)
        },
    );
    assert_eq!(bad, 0);
    let mut s = Seq(5);
    for _ in 0..N {
        let (x, _) = s.interval(1024);
        let (y, _) = s.interval(1024);
        if y.contains_zero() {
            assert_eq!(x / y, Iv::ENTIRE);
            unbounded += 1;
        }
    }
    assert!(unbounded > 100, "the inputs reach divisors that hold zero ({unbounded})");
}

#[test]
fn a_square_and_a_root_hold_the_exact_result() {
    assert_eq!(failures(6, 1024, N, &|x, _| x.sqr(), &|r, a, _| holds(r, dy_mul(dy(a), dy(a)))), 0);
    // Root: lo² ≤ a ≤ hi² for every a ≥ 0 inside; nothing for an interval wholly below zero.
    let mut s = Seq(7);
    let mut roots = 0;
    for _ in 0..N {
        let (x, xs) = s.interval(1024);
        match x.sqrt() {
            None => assert!(x.hi() < 0.0),
            Some(r) => {
                assert!(r.lo() >= 0.0);
                for &a in xs.iter().filter(|a| **a >= 0.0) {
                    roots += 1;
                    let v = dy(a);
                    assert!(cmp(dy_mul(dy(r.lo()), dy(r.lo())), v) != Ordering::Greater, "sqrt lo of {a}");
                    assert!(r.hi() == f64::INFINITY || cmp(dy_mul(dy(r.hi()), dy(r.hi())), v) != Ordering::Less, "sqrt hi of {a}");
                }
            }
        }
    }
    assert!(roots > 1000);
}

#[test]
fn the_exact_operations_are_exact() {
    let mut s = Seq(8);
    for _ in 0..N {
        let (x, xs) = s.interval(1024);
        let (y, ys) = s.interval(1024);
        let (mn, mx, ab, cl, hu) = (x.min(y), x.max(y), x.abs(), x.clamp(-1.0, 2.0), x.hull(y));
        for &a in &xs {
            assert!(ab.contains(a.abs()));
            assert!(cl.contains(a.clamp(-1.0, 2.0)));
            assert!(hu.contains(a));
            assert!((-x).contains(-a));
            assert!(x.signed_sqr().lo() <= a * a.abs() && a * a.abs() <= x.signed_sqr().hi());
            for &b in &ys {
                assert!(mn.contains(a.min(b)) && mx.contains(a.max(b)));
            }
        }
        // The ends are reached: nothing is widened.
        assert_eq!(mn.lo(), x.lo().min(y.lo()));
        assert_eq!(mx.hi(), x.hi().max(y.hi()));
        if let Some(i) = x.intersect(y) {
            assert!(i.lo() >= x.lo() && i.hi() <= y.hi().max(x.hi()));
        }
    }
}

#[test]
fn the_edges_of_the_range() {
    let m = Iv::point(f64::MAX);
    assert_eq!((m + m).hi(), f64::INFINITY);
    assert_eq!((m + m).lo(), f64::MAX);
    let tiny = Iv::point(f64::from_bits(1));
    let p = tiny * tiny; // exact value 2^-2148, which rounds to 0
    assert!(p.lo() < 0.0 && p.hi() > 0.0 && p.hi() == f64::from_bits(1));
    let z = Iv::new(0.0, 0.0).unwrap() * Iv::ENTIRE;
    assert_eq!(z.lo(), -f64::from_bits(1));
    assert_eq!(z.hi(), f64::from_bits(1));
    assert_eq!(Iv::ENTIRE + Iv::ENTIRE, Iv::ENTIRE);
    assert_eq!(Iv::ENTIRE - Iv::ENTIRE, Iv::ENTIRE);
    assert_eq!(Iv::point(f64::INFINITY) / Iv::new(1.0, f64::INFINITY).unwrap(), Iv::ENTIRE);
    assert_eq!(Iv::point(f64::NAN), Iv::ENTIRE);
    assert!(Iv::new(1.0, 0.0).is_none() && Iv::new(f64::NAN, 0.0).is_none());
    // An interval that holds no real is refused, as a NaN is.
    assert_eq!(Iv::point(f64::INFINITY), Iv::ENTIRE);
    assert_eq!(Iv::point(f64::NEG_INFINITY), Iv::ENTIRE);
    assert!(Iv::new(f64::INFINITY, f64::INFINITY).is_none() && Iv::new(f64::NEG_INFINITY, f64::NEG_INFINITY).is_none());
    assert!(Iv::new(f64::NEG_INFINITY, 0.0).is_some() && Iv::new(0.0, f64::INFINITY).is_some());
    // The review's case: an empty point at infinity once gave a sum whose low end was MAX.
    assert_eq!((Iv::point(f64::INFINITY) + Iv::point(-f64::MAX)).lo(), f64::NEG_INFINITY);
    assert_eq!(Iv::new(-4.0, -1.0).unwrap().sqrt(), None);
    assert_eq!(Iv::new(-4.0, 4.0).unwrap().sqrt().unwrap().lo(), 0.0);
    assert_eq!(Iv::new(-3.0, 2.0).unwrap().sqr().lo(), 0.0);
}

#[test]
fn a_vectors_length_and_dot_hold_every_value_in_the_box() {
    let mut s = Seq(9);
    for _ in 0..N {
        let mut parts = Vec::new();
        for _ in 0..3 {
            parts.push(s.interval(400));
        }
        let b = Iv3([parts[0].0, parts[1].0, parts[2].0]);
        let (len2, dot) = (b.sqr_len(), b.dot(b));
        for i in 0..5 {
            let p = [parts[0].1[i], parts[1].1[(i + 1) % 5], parts[2].1[(i + 2) % 5]];
            // The plain evaluation of the same expression is inside (rounding is monotone).
            assert!(len2.contains(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]), "{len2:?}");
            assert!(dot.contains(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]) || !dot.is_bounded());
            let l = b.len();
            let n = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            assert!(l.lo() <= n && n <= l.hi(), "length {n} outside {l:?}");
        }
    }
}

#[test]
fn a_directions_components_hold_every_direction_in_the_box() {
    let mut s = Seq(10);
    let mut checked = 0;
    for round in 0..N {
        // Boxes near the origin (where the direction swings) and away from it.
        let c = [s.float(3), s.float(3), s.float(3)];
        let h = [0.001, 0.1, 1.0, 4.0][round % 4];
        let b = Iv3::new(c.map(|x| x - h), c.map(|x| x + h)).unwrap();
        let d = b.direction();
        for _ in 0..8 {
            let p: [f64; 3] = std::array::from_fn(|k| b.0[k].lo() + (b.0[k].hi() - b.0[k].lo()) * ((s.next() >> 11) as f64 / 9_007_199_254_740_992.0));
            let n = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if n == 0.0 {
                continue;
            }
            for k in 0..3 {
                // The pointwise direction is itself rounded: allow it four steps.
                let v = p[k] / n;
                assert!(d.0[k].lo() <= v + 4.0 * f64::EPSILON && v - 4.0 * f64::EPSILON <= d.0[k].hi(), "component {k} {v} outside {:?} of {b:?}", d.0[k]);
            }
            checked += 1;
        }
    }
    assert!(checked > 20_000);
}

#[test]
fn a_direction_is_tight_away_from_the_origin() {
    // A box around (1, 0, 0) of half side 0.01: the x component is at least
    // 0.99 / sqrt(0.99^2 + 2 * 0.01^2) and the others within ±0.01 / 0.99 or so.
    let b = Iv3::new([0.99, -0.01, -0.01], [1.01, 0.01, 0.01]).unwrap();
    let d = b.direction();
    assert!(d.0[0].lo() > 0.9998 && d.0[0].hi() <= 1.0);
    assert!(d.0[1].hi() < 0.0102 && d.0[1].lo() > -0.0102);
}

/// **The seeded fault: an operation without the outward step fails the checker.** The same
/// checks as above, run on a product and a sum that round to nearest and stop there: the
/// checker must find points outside (so a test above that passes is not passing because its
/// checker cannot fail).
#[test]
fn the_checker_fails_an_operation_with_no_outward_step() {
    let naive_mul = |x: Iv, y: Iv| {
        let c = [x.lo() * y.lo(), x.lo() * y.hi(), x.hi() * y.lo(), x.hi() * y.hi()].map(|v| if v.is_nan() { 0.0 } else { v });
        Iv::new(c.iter().copied().fold(f64::INFINITY, f64::min), c.iter().copied().fold(f64::NEG_INFINITY, f64::max)).unwrap()
    };
    let bad = failures(3, 1024, N, &naive_mul, &|r, a, b| holds(r, dy_mul(dy(a), dy(b))));
    assert!(bad > 100, "a product rounded to nearest is caught ({bad})");
    let naive_add = |x: Iv, y: Iv| Iv::new(x.lo() + y.lo(), x.hi() + y.hi()).unwrap();
    let bad = failures(1, 1020, N, &naive_add, &|r, a, b| holds_sum(r, &[a, b]));
    assert!(bad > 100, "a sum rounded to nearest is caught ({bad})");
    let naive_sqrt = |x: Iv| Iv::new(x.lo().max(0.0).sqrt(), x.hi().sqrt()).unwrap();
    let mut s = Seq(7);
    let mut caught = 0;
    for _ in 0..N {
        let (x, xs) = s.interval(1024);
        if x.hi() < 0.0 {
            continue;
        }
        let r = naive_sqrt(x);
        for &a in xs.iter().filter(|a| **a >= 0.0) {
            let v = dy(a);
            if cmp(dy_mul(dy(r.lo()), dy(r.lo())), v) == Ordering::Greater || cmp(dy_mul(dy(r.hi()), dy(r.hi())), v) == Ordering::Less {
                caught += 1;
            }
        }
    }
    assert!(caught > 100, "a root rounded to nearest is caught ({caught})");
}
