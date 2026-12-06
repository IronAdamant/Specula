//! The enclosures held to what DISTANCE_FIELDS.md 7.15's build list asks: containment only
//! against the same expression in `f64` or an exact oracle, agreement with caro as a tolerance.

use super::*;
use crate::caro::{joints_of, Bone, Form, Swell};

/// `2⁻²⁴`, the unit roundoff of `f32`.
const U32: f64 = 1.0 / 16_777_216.0;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn v3(&mut self, a: f64, b: f64) -> V3 {
        [self.range(a, b) as f32, self.range(a, b) as f32, self.range(a, b) as f32]
    }
}

/// A random bone: slanted any way, a side given (sometimes along the bone, so that the fallback
/// is chosen, sometimes none), one to five stations, forms with backs, offsets and their own
/// squareness now and then, and now and then a point.
fn random_bone(r: &mut Rng, at: V3) -> Bone {
    let point = r.unit() < 0.15;
    let d = r.v3(-0.4, 0.4);
    let tail = if point { at } else { [at[0] + d[0], at[1] + d[1], at[2] + d[2]] };
    let side = match r.pick(3) {
        0 => None,
        1 => Some(d),
        _ => Some(r.v3(-1.0, 1.0)),
    };
    let n = if point { 1 } else { 1 + r.pick(5) };
    let mut t = r.range(-0.1, 0.1);
    let mut sections = Vec::new();
    for _ in 0..n {
        sections.push([t as f32, r.range(0.02, 0.08) as f32, r.range(0.02, 0.08) as f32]);
        t += r.range(0.15, 0.4);
    }
    let square = [2.0, 4.0, 8.0, r.range(2.0, 12.0) as f32][r.pick(4)];
    let forms = if r.unit() < 0.5 {
        let own = r.unit() < 0.5;
        sections
            .iter()
            .map(|s| Form { back: s[2] * r.range(0.6, 1.4) as f32, offset: [r.range(-0.005, 0.005) as f32, r.range(-0.005, 0.005) as f32], square: if own { r.range(2.0, 12.0) as f32 } else { square } })
            .collect()
    } else {
        Vec::new()
    };
    Bone { head: at, tail, side, square, sections, forms }
}

/// A random body: two to six bones (a chain, so that some joints have seams), swells now and
/// then, somewhere within a few metres of the origin.
fn random_body(r: &mut Rng) -> Flesh {
    loop {
        let n = 2 + r.pick(5);
        let mut at = r.v3(-3.0, 3.0);
        let mut bones = Vec::new();
        let mut parents = Vec::new();
        for i in 0..n {
            let b = random_bone(r, at);
            at = b.tail;
            bones.push(b);
            parents.push(i.checked_sub(1));
        }
        let swells: Vec<Swell> = (0..r.pick(3)).map(|_| Swell { bone: r.pick(n), at: [r.range(0.0, 1.0) as f32, r.range(-0.02, 0.02) as f32, r.range(-0.02, 0.02) as f32], radii: r.v3(0.02, 0.06) }).collect();
        let smooth = r.range(0.005, 0.05) as f32;
        if let Ok(f) = Flesh::jointed(&bones, &swells, smooth, 0.04, &joints_of(&bones, &parents)) {
            return f;
        }
    }
}

fn bodies() -> Vec<Flesh> {
    let mut r = Rng(0x15_17_7A);
    let mut out: Vec<Flesh> = (0..200).map(|_| random_body(&mut r)).collect();
    for sex in [specula_corpus::Sex::Male, specula_corpus::Sex::Female] {
        let body = specula_corpus::Body::typical(sex);
        out.push(crate::homo::Homo::new(&body, &crate::homo::SHAPING).field().expect("the median body builds").flesh().clone());
    }
    out
}

/// How far `x` is outside `iv` (0 inside).
fn off(iv: Iv, x: f64) -> f64 {
    (iv.lo() - x).max(x - iv.hi()).max(0.0)
}

/// Item 1: each part's exact frame has orthonormal rows within their widths, and lies within
/// `4u` of caro's stored frame; each seam's normal is a unit within its width and within `4u`
/// of the stored one; the spans hold the `f64` difference of the stored stations; `1 + σ²` and
/// `1/p` hold their `f64` evaluations and lie within `f32` rounding of what caro stores.
#[test]
fn the_derived_numbers_are_enclosed() {
    let (mut widest, mut most_off, mut frames, mut points, mut fallbacks, mut seams, mut spans) = (0.0f64, 0.0f64, 0, 0, 0, 0, 0);
    for flesh in bodies() {
        let d = Derived::of(&flesh);
        assert_eq!(d.parts.len(), flesh.parts());
        for (i, p) in d.parts.iter().enumerate() {
            let facts = flesh.part_facts(i);
            points += usize::from(facts.point);
            fallbacks += usize::from(facts.side == [0.0, 0.0, 1.0] || facts.side == [1.0, 0.0, 0.0]);
            frames += 1;
            for a in 0..3 {
                for b in 0..3 {
                    let dot = p.frame[a].dot(p.frame[b]);
                    let want = if a == b { 1.0 } else { 0.0 };
                    assert!(dot.contains(want), "part {i}: row {a} · row {b} = {dot:?}, not {want}");
                }
            }
            let stored = flesh.part_frame(i);
            for (row, srow) in p.frame.iter().zip(stored) {
                for (c, &sc) in row.0.iter().zip(&srow) {
                    widest = widest.max(c.width());
                    let o = off(*c, f64::from(sc));
                    most_off = most_off.max(o);
                    assert!(o <= 4.0 * U32, "part {i}: stored {sc} is {o:e} off the exact frame's {c:?}");
                }
            }
            let st = flesh.part_stations(i);
            assert_eq!(p.spans.len(), st.len().saturating_sub(1));
            for (s, w) in p.spans.iter().zip(st.windows(2)) {
                spans += 1;
                assert!(s.contains(f64::from(w[1]) - f64::from(w[0])), "part {i}: span {s:?}");
                assert!(s.lo() > 0.0, "part {i}: a span is positive");
            }
            if let (Some(one), Some((cap, stored_one))) = (p.cap_one, flesh.part_caps(i)) {
                for e in 0..2 {
                    let s = f64::from(cap[e]);
                    assert!(one[e].contains(1.0 + s * s), "part {i}: 1 + σ² {:?}", one[e]);
                    assert!(off(one[e], f64::from(stored_one[e])) <= U32 * 2.0, "part {i}: stored 1 + σ² {}", stored_one[e]);
                }
            }
            if let (Some(inv), Some(sq)) = (p.inv_square, flesh.part_square(i)) {
                assert!(inv.contains(1.0 / f64::from(sq)), "part {i}: 1/p {inv:?}");
                assert!(off(inv, f64::from(1.0 / sq)) <= U32, "part {i}: fl(1/p)");
            }
        }
        for (j, n) in d.seam_normals.iter().enumerate() {
            seams += 1;
            assert!(n.dot(*n).contains(1.0), "seam {j}: |ν̂|² = {:?}", n.dot(*n));
            for (c, &sc) in n.0.iter().zip(&flesh.seam_normal(j)) {
                widest = widest.max(c.width());
                assert!(off(*c, f64::from(sc)) <= 4.0 * U32, "seam {j}: stored {sc} off {c:?}");
            }
        }
    }
    assert!(points > 0 && fallbacks > 0 && seams > 0 && spans > 0, "the bodies have point bones ({points}), fallback sides ({fallbacks}), seams ({seams}) and spans ({spans})");
    // Measured: the widest component 8.2e-14 (a side nearly along its bone: the side's row is
    // its part across `e` over that part's length, which the picking allows down to 1e-6 of
    // it), the stored frame at most 2.98e-8 off the exact one (half an f32 step), over 1,096
    // frames (154 point bones, 666 fallback sides) and 21 seams.
    assert!(widest < 1e-12, "widest component {widest:e}");
    assert!(most_off <= U32, "the stored frame is {most_off:e} off: more than f32's rounding");
    assert!(frames > 500, "{frames} frames");
}

/// A frame whose numbers are exact in `f32` (along X, the side Y) is enclosed as itself, and a
/// point bone's direction is +Y exactly.
#[test]
fn an_exact_frame_is_itself() {
    let f = exact_frame([1.0, 2.0, 3.0], [3.0, 2.0, 3.0], [0.5, 4.0, 0.0], false);
    for (row, want) in f.iter().zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]) {
        for (c, w) in row.0.iter().zip(want) {
            assert!(c.contains(w) && c.width() < 4e-15, "{c:?} against {w}");
        }
    }
    let p = exact_frame([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.0, 0.0, 0.0], true);
    assert_eq!(p[0], Iv3::point([0.0, 1.0, 0.0]));
}

// ---------------------------------------------------------------------------------------
// Item 3: the join (I4), against the exact join of dyadic values.

/// The values of the exact tests are integers in units of `2⁻²⁰` m (dyadic, exact in `f64`).
const Q: i32 = 20;

fn unit(x: i64) -> f64 {
    x as f64 / f64::from(1u32 << Q)
}

/// The exact `J_k(a)` of integers as `num / den` (`den > 0`), by 7.9 (7) in integers: the support
/// is the first `s` sorted values with `s a_(s) < k + Σ_{i ≤ s} a_i`, `L = k + Σ_{i ≤ s} a_i`, and
/// `J · 2ks² = 2ksL − k²s² − Σ (L − s a_i)²`. `k = 0` gives the least.
fn exact_join(a: &[i64], k: i64) -> (i128, i128) {
    let mut a: Vec<i128> = a.iter().map(|&x| i128::from(x)).collect();
    a.sort_unstable();
    let k = i128::from(k);
    if k == 0 {
        return (a[0], 1);
    }
    let mut s = 1usize;
    let mut sum = a[0];
    while s < a.len() && (s as i128 + 1) * a[s] < k + sum + a[s] {
        sum += a[s];
        s += 1;
    }
    let (si, l) = (s as i128, k + sum);
    let num = 2 * k * si * l - k * k * si * si - a[..s].iter().map(|&x| (l - si * x) * (l - si * x)).sum::<i128>();
    (num, 2 * k * si * si)
}

/// The order of `x` against `num / (den 2^Q)` (`den > 0`), exactly: `x = m 2^e`, and the two
/// sides compared in integers (a side too large for `i128` is decided by its sign).
fn order(x: f64, num: i128, den: i128) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if x == f64::INFINITY {
        return Ordering::Greater;
    }
    if x == f64::NEG_INFINITY {
        return Ordering::Less;
    }
    if x == 0.0 {
        return 0.cmp(&num);
    }
    let bits = x.to_bits();
    let raw = ((bits >> 52) & 0x7ff) as i32;
    let (mant, exp) = if raw == 0 { ((bits & ((1 << 52) - 1)) as i128, -1074) } else { (((bits & ((1 << 52) - 1)) | (1 << 52)) as i128, raw - 1075) };
    let m = if x < 0.0 { -mant } else { mant };
    let lhs = m * den;
    let shift = exp + Q;
    let room = |v: i128| 126 - (128 - v.unsigned_abs().leading_zeros() as i32);
    if shift >= 0 {
        if shift > room(lhs) {
            return if m > 0 { Ordering::Greater } else { Ordering::Less };
        }
        (lhs << shift).cmp(&num)
    } else {
        let up = -shift;
        if num != 0 && up > room(num) {
            return if num > 0 { Ordering::Less } else { Ordering::Greater };
        }
        lhs.cmp(&(num << up.min(126)))
    }
}

/// Whether the enclosure holds `num / (den 2^Q)`.
fn holds(e: Iv, (num, den): (i128, i128)) -> bool {
    order(e.lo(), num, den).is_le() && order(e.hi(), num, den).is_ge()
}

/// A random set: `n` values clustered so that the join acts (within a few widths of each other),
/// a width `k`, and widths of the values' intervals up to `w`.
struct Set {
    lo: Vec<i64>,
    hi: Vec<i64>,
    k: (i64, i64),
}

impl Set {
    fn ivs(&self) -> Vec<Iv> {
        self.lo.iter().zip(&self.hi).map(|(&l, &h)| Iv::new(unit(l), unit(h)).expect("a value")).collect()
    }
    fn width(&self) -> Iv {
        Iv::new(unit(self.k.0), unit(self.k.1)).expect("a width")
    }
}

fn random_set(r: &mut Rng, positive: bool, k: (i64, i64), w: i64) -> Set {
    let n = 1 + r.pick(64);
    let base = if positive { 200_000 + r.pick(600_000) as i64 } else { r.pick(2_000_000) as i64 - 1_000_000 };
    let spread = (k.1 * (1 + r.pick(3) as i64)).max(1);
    let mid: Vec<i64> = (0..n).map(|_| base + r.pick(spread as usize + 1) as i64).collect();
    let lo = mid.iter().map(|&m| m - if w > 0 { r.pick(w as usize + 1) as i64 } else { 0 }).collect();
    let hi = mid.iter().map(|&m| m + if w > 0 { r.pick(w as usize + 1) as i64 } else { 0 }).collect();
    Set { lo, hi, k }
}

/// The enclosure of each set holds the exact join at its two corners (`a_lo` with `k_hi`, `a_hi`
/// with `k_lo`) and at a point inside, and is bounded: the check the corner faults fail.
fn corners(seed: u64, k: (i64, i64), w: i64, positive: bool, sets: usize) -> Result<f64, String> {
    let mut r = Rng(seed);
    let mut widest = 0.0f64;
    for i in 0..sets {
        let s = random_set(&mut r, positive, k, w);
        let e = join(&s.ivs(), s.width());
        if !e.is_bounded() {
            return Err(format!("set {i}: not proved {e:?}"));
        }
        let inner: Vec<i64> = s.lo.iter().zip(&s.hi).map(|(&l, &h)| l + r.pick((h - l) as usize + 1) as i64).collect();
        let kin = s.k.0 + r.pick((s.k.1 - s.k.0) as usize + 1) as i64;
        for (name, a, kk) in [("low corner", &s.lo, s.k.1), ("high corner", &s.hi, s.k.0), ("inside", &inner, kin)] {
            if !holds(e, exact_join(a, kk)) {
                let (num, den) = exact_join(a, kk);
                return Err(format!("set {i} ({} values): {e:?} misses the exact join at the {name}, {:e}", a.len(), num as f64 / den as f64 / f64::from(1u32 << Q)));
            }
        }
        let scale = s.hi.iter().map(|&h| unit(h).abs()).fold(0.0, f64::max) + unit(s.k.1);
        if w == 0 && s.k.0 == s.k.1 {
            widest = widest.max(e.width() / scale);
        }
    }
    Ok(widest)
}

/// The enclosure holds the exact join, on 3,000 random sets of up to 64 values: point values and
/// width; widths of values and of `k`; `k = [0.01, 0.02]` (in `2⁻²⁰` units); positive values.
#[test]
fn the_join_holds_the_exact_value() {
    let widest = corners(1, (40_000, 40_000), 0, false, 1_000).unwrap_or_else(|e| panic!("{e}"));
    corners(2, (20_000, 60_000), 3_000, false, 1_000).unwrap_or_else(|e| panic!("{e}"));
    corners(3, (10_486, 20_972), 5_000, true, 1_000).unwrap_or_else(|e| panic!("{e}"));
    // Measured: point values and width, the widest 1.6e-14 of the values' scale (64 values:
    // each sum of 64 terms is rounded outward at every term).
    assert!(widest < 5e-14, "widest {widest:e}");
}

/// The lemma itself, exactly: `D(λ) ≤ J ≤ P(w)` for random integer levels and random shares.
#[test]
fn the_two_programmes_bound_the_join() {
    let mut r = Rng(0xd0a1);
    for _ in 0..2_000 {
        let kk = 1 + r.pick(50_000) as i64;
        let s = random_set(&mut r, false, (kk, kk), 0);
        let (a, k) = (&s.lo, i128::from(s.k.0));
        let (num, den) = exact_join(a, s.k.0);
        let at = |x: i64| i128::from(x);
        // D(λ) 2k = 2kλ − k² − Σ ((λ − a)⁺)², against J = num/den: D ≤ J ⟺ D2k · den ≤ num · 2k.
        let lam = at(*a.iter().min().unwrap()) + r.pick(200_000) as i128 - 50_000;
        let d2k = 2 * k * lam - k * k - a.iter().map(|&x| (lam - at(x)).max(0).pow(2)).sum::<i128>();
        assert!(d2k * den <= num * 2 * k, "D({lam}) above J");
        // P(c/C) 2C² = 2C Σ c a − k (C² − Σ c²): J ≤ P ⟺ num · 2C² ≤ P2C² · den.
        let c: Vec<i128> = a.iter().map(|_| r.pick(1_024) as i128).collect();
        let total: i128 = c.iter().sum();
        if total > 0 {
            let p2 = 2 * total * c.iter().zip(a).map(|(&ci, &x)| ci * at(x)).sum::<i128>() - k * (total * total - c.iter().map(|&ci| ci * ci).sum::<i128>());
            assert!(num * 2 * total * total <= p2 * den, "J above P");
        }
    }
}

/// caro's join (`blend`, transcribed here in `f64`).
fn blend64(values: &[f64], k: f64) -> f64 {
    let m = values.iter().copied().fold(f64::INFINITY, f64::min);
    if k <= 0.0 {
        return m;
    }
    let mut d: Vec<f64> = values.iter().map(|v| v - m).filter(|&e| e < k).collect();
    d.sort_by(f64::total_cmp);
    if d.len() == 1 {
        return m;
    }
    let (mut sum, mut lambda, mut s) = (0.0f64, k, 1usize);
    for (i, &e) in d.iter().enumerate().skip(1) {
        let next = sum + e;
        let l = (k + next) / (i + 1) as f64;
        if e < l {
            (sum, lambda, s) = (next, l, i + 1);
        } else {
            break;
        }
    }
    let sq: f64 = d[..s].iter().map(|&e| (lambda - e) * (lambda - e)).sum();
    m + ((lambda - 0.5 * k) - sq / (2.0 * k))
}

/// caro's join in `f64` lies within the enclosure widened by `8 u₆₄` of its scale (a tolerance,
/// not containment), on random sets of any `f64` values; and for two values the enclosure holds
/// section 5's quadratic join exactly.
#[test]
fn the_join_agrees_with_caros_and_with_section_five() {
    let mut r = Rng(0xb1e4d);
    let u64_ = f64::EPSILON / 2.0;
    for _ in 0..5_000 {
        let n = 1 + r.pick(64);
        let base = r.range(-1.0, 1.0);
        let k = r.range(0.001, 0.1);
        let v: Vec<f64> = (0..n).map(|_| base + r.range(0.0, 2.0 * k)).collect();
        let e = join(&v.iter().map(|&x| Iv::point(x)).collect::<Vec<_>>(), Iv::point(k));
        let b = blend64(&v, k);
        let scale = v.iter().map(|x| x.abs()).fold(0.0, f64::max) + k;
        let tol = 8.0 * u64_ * scale;
        assert!(e.lo() - tol <= b && b <= e.hi() + tol, "blend {b} outside {e:?} by more than {tol:e}");
    }
    for _ in 0..5_000 {
        let k = 1 + r.pick(100_000) as i64;
        let a = r.pick(2_000_000) as i64 - 1_000_000;
        let b = a + r.pick(2 * k as usize) as i64 - k / 2;
        // q(a, b) 4k = 2k(a + b) − k² − (a − b)² where |a − b| < k, else the least.
        let q = if (a - b).abs() < k { (i128::from(2 * k * (a + b)) - i128::from(k) * i128::from(k) - i128::from(a - b) * i128::from(a - b), i128::from(4 * k)) } else { (i128::from(a.min(b)), 1) };
        let e = join(&[Iv::point(unit(a)), Iv::point(unit(b))], Iv::point(unit(k)));
        assert!(holds(e, q), "q({a}, {b}; {k}) outside {e:?}");
    }
}

/// The edge cases, each a named failure: `k = [0, 0]`, `k = [0, x]`, all equal, one value, an
/// `ENTIRE` value (finite or not proved, never NaN), `Σt` holding 0.
fn edges() -> Result<(), String> {
    let mut bad = Vec::new();
    let a = [Iv::new(0.25, 0.375).unwrap(), Iv::new(0.3125, 0.5).unwrap(), Iv::new(0.5, 0.75).unwrap()];
    let e = join(&a, Iv::ZERO);
    if e != Iv::new(0.25, 0.375).unwrap() {
        bad.push(format!("k0: k = [0, 0] gives {e:?}, not [min lo, min hi]"));
    }
    let x = 40_000;
    let e = join(&a, Iv::new(0.0, unit(x)).unwrap());
    let lo: Vec<i64> = [0.25f64, 0.3125, 0.5].iter().map(|v| (v * f64::from(1u32 << Q)) as i64).collect();
    let hi: Vec<i64> = [0.375f64, 0.5, 0.75].iter().map(|v| (v * f64::from(1u32 << Q)) as i64).collect();
    if !(e.is_bounded() && holds(e, exact_join(&lo, x)) && holds(e, exact_join(&hi, 0))) {
        bad.push(format!("k0x: k = [0, x] gives {e:?}"));
    }
    for n in [2usize, 7, 64] {
        let e = join(&vec![Iv::point(unit(300_000)); n], Iv::point(unit(x)));
        if !(e.is_bounded() && holds(e, exact_join(&vec![300_000; n], x)) && e.width() < 1e-14) {
            bad.push(format!("equal: {n} equal values give {e:?}"));
        }
    }
    let e = join(&[Iv::point(0.3)], Iv::point(0.05));
    if !(e.contains(0.3) && e.width() < 1e-15) {
        bad.push(format!("one: one value gives {e:?}"));
    }
    let with = [Iv::point(0.3), Iv::ENTIRE, Iv::point(0.31)];
    let e = join(&with, Iv::point(0.05));
    let real = [-1e3, 0.2, 0.3, 1e3];
    if e.lo().is_nan() || e.hi().is_nan() || !e.hi().is_finite() || real.iter().any(|&v| e.hi() < blend64(&[0.3, v, 0.31], 0.05) - 1e-15) {
        bad.push(format!("entire: an ENTIRE value gives {e:?}"));
    }
    // A width so small that every share rounds to 0: P's sum holds 0, and the least serves.
    let tiny = 1e-300;
    let e = join(&[Iv::point(0.5), Iv::point(0.5)], Iv::point(tiny));
    if !(e.is_bounded() && e.lo() <= 0.5 - tiny / 4.0 && e.hi() >= 0.5) {
        bad.push(format!("sum0: Σt holding 0 gives {e:?}"));
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join("; "))
    }
}

#[test]
fn the_join_holds_at_its_edges() {
    edges().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(join(&[], Iv::point(0.1)), Iv::ENTIRE);
    assert_eq!(join(&[Iv::ONE], Iv::new(-0.1, 0.1).unwrap()), Iv::ENTIRE);
}

/// Each seeded fault of the build list fails: `[k]`'s ends swapped (at `k = [0.01, 0.02]`), `D`
/// taken at the values' high ends, the shares not divided by their sum (each failing the
/// corners: the first and the third cross their ends, which is "not proved" on finite values;
/// the second misses the exact join at the low corner), and the fallbacks removed (failing the
/// edges, which need them: `k = [0, 0]`, `k = [0, x]` and `Σt` holding 0 come out unbounded).
#[test]
fn every_seeded_fault_fails_the_join() {
    let none = Faults::default();
    for (name, f, edge) in [
        ("[k]'s ends swapped", Faults { k_swapped: true, ..none }, None),
        ("D at the high ends", Faults { d_at_hi: true, ..none }, None),
        ("shares not divided by their sum", Faults { shares_unnormalised: true, ..none }, None),
        ("the fallbacks removed", Faults { no_fallbacks: true, ..none }, Some("k0:")),
    ] {
        FAULTS.with(|c| c.set(f));
        let failed = match edge {
            None => corners(3, (10_486, 20_972), 5_000, true, 1_000).err(),
            Some(case) => edges().err().filter(|e| e.contains(case)),
        };
        FAULTS.with(|c| c.set(Faults::default()));
        assert!(failed.is_some(), "{name}: not seen failing");
    }
}

mod pars;
mod totum;
