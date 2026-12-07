//! I5 to I7 held against exact truths and against oracles that need no `pow`: a power of a
//! power of two, an enclosure raised back by I5 (which holds the exact value whenever the
//! enclosure does, so it must meet the enclosure of what that value is), the root chains of
//! `p = 2, 4, 8` by I1. Each seeded fault of the build list is shown failing its check.

use super::*;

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
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
}

fn meets(a: Iv, b: Iv) -> bool {
    a.intersect(b).is_some()
}

/// `[N]/μ` raised by I5 at the point `p` meets `1 + ρ^p` by I5: both hold the exact
/// `(N_p/μ)^p = 1 + ρ^p` whenever `[N]` holds `N_p(α, β)`.
fn raised_meets(n: Iv, a: f64, b: f64, p: f64) -> bool {
    let mu = a.max(b);
    if mu == 0.0 {
        return n.contains(0.0);
    }
    let rho = (Iv::point(a.min(b)) / Iv::point(mu)).clamp(0.0, 1.0);
    let lhs = (n / Iv::point(mu)).max(Iv::ZERO).pow(p);
    meets(lhs, Iv::ONE + rho.pow(p))
}

/// The exact cases of the build list. Each failure is named, so that a seeded fault is seen
/// failing the case it is for.
fn exact_cases() -> Result<(), String> {
    let mut bad = Vec::new();
    // (1/4)^{5/2} = 1/32.
    let e = Iv::point(0.25).pow(2.5);
    if !(e.contains(1.0 / 32.0) && e.width() < 1e-16) {
        bad.push(format!("quarter: (1/4)^(5/2) {e:?}"));
    }
    // (1/4)^{2 + 2⁻²²} = 2^{-4 - 2⁻²¹}: times 16, squared 21 times, it is 1/2.
    let e = Iv::point(0.25).pow(2.0 + 1.0 / 4_194_304.0) * Iv::point(16.0);
    let mut q = e;
    for _ in 0..21 {
        q = q.sqr();
    }
    if !q.contains(0.5) {
        bad.push(format!("bits: (16 (1/4)^(2 + 2^-22))^(2^21) {q:?} misses 1/2"));
    }
    // 16^{1/4} = 2.
    let r = Iv::point(16.0).root(4.0);
    if !(r.contains(2.0) && r.width() < 1e-14) {
        bad.push(format!("sixteen: 16^(1/4) {r:?}"));
    }
    for p in [2.0, 3.0, 4.5, 8.0, 11.7] {
        for a in [0.3, 1.0, 7.0] {
            // ρ = 0: N_p(α, 0) = α.
            let n = Iv::gauge(Iv::point(a), Iv::ZERO, Iv::point(p));
            if !(n.is_bounded() && n.contains(a) && n.width() < 1e-14 * a) {
                bad.push(format!("rho0: N_{p}({a}, 0) {n:?}"));
            }
            // ρ = 1: N_p(α, α) = α 2^{1/p}, so (N/α)^p = 2.
            let n = Iv::gauge(Iv::point(a), Iv::point(a), Iv::point(p));
            if !(n.is_bounded() && (n / Iv::point(a)).pow(p).contains(2.0) && n.width() < 1e-13 * a) {
                bad.push(format!("rho1: N_{p}({a}, {a}) {n:?}"));
            }
        }
    }
    if Iv::gauge(Iv::ZERO, Iv::ZERO, Iv::point(3.0)) != Iv::ZERO {
        bad.push("zero: N_3(0, 0) is not 0".into());
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join("; "))
    }
}

/// The exact cases hold.
#[test]
fn the_exact_cases_hold() {
    exact_cases().unwrap_or_else(|e| panic!("{e}"));
}

/// `N_2` meets `√(α² + β²)`, and `N_4` and `N_8` meet their root chains `w (1 + r⁴)^{1/4}` and
/// `w (1 + r⁸)^{1/8}` (the chains by I1, at points, `r` narrowed to `[0, 1]`): each pair holds
/// the exact gauge, so they meet.
#[test]
fn the_gauge_meets_the_chains() {
    let mut s = Seq(0x1717);
    for _ in 0..5_000 {
        let (a, b) = (s.range(0.0, 2.0), s.range(0.0, 2.0));
        let (ia, ib) = (Iv::point(a), Iv::point(b));
        let two = (ia.sqr() + ib.sqr()).sqrt().unwrap_or(Iv::ENTIRE);
        assert!(meets(Iv::gauge(ia, ib, Iv::point(2.0)), two), "N_2({a}, {b})");
        let w = Iv::point(a.max(b));
        let r = (Iv::point(a.min(b)) / w).clamp(0.0, 1.0);
        let r4 = r.sqr().sqr();
        let four = w * (Iv::ONE + r4).sqrt().and_then(Iv::sqrt).unwrap_or(Iv::ENTIRE);
        let eight = w * (Iv::ONE + r4.sqr()).sqrt().and_then(Iv::sqrt).and_then(Iv::sqrt).unwrap_or(Iv::ENTIRE);
        let n4 = Iv::gauge(ia, ib, Iv::point(4.0));
        let n8 = Iv::gauge(ia, ib, Iv::point(8.0));
        assert!(meets(n4, four) && n4.width() <= 1e-13 * a.max(b).max(1e-300), "N_4({a}, {b}) {n4:?} against {four:?}");
        assert!(meets(n8, eight) && n8.width() <= 1e-13 * a.max(b).max(1e-300), "N_8({a}, {b}) {n8:?} against {eight:?}");
    }
}

/// Monotone on a grid, as I7 says: the gauge of a greater `p` is nowhere above that of a
/// lesser, nor that of a lesser `r` above that of a greater (each read soundly: the greater's
/// low end at most the lesser's high end).
#[test]
fn the_gauge_is_monotone_in_p_and_r() {
    let ps: Vec<f64> = (0..=40).map(|i| 2.0 + 0.25 * f64::from(i)).collect();
    let rs: Vec<f64> = (0..=40).map(|i| f64::from(i) / 40.0).collect();
    let n = |r: f64, p: f64| Iv::gauge(Iv::ONE, Iv::point(r), Iv::point(p));
    for &r in &rs {
        for w in ps.windows(2) {
            assert!(n(r, w[1]).lo() <= n(r, w[0]).hi(), "r {r}: p {} then {}", w[0], w[1]);
        }
    }
    for &p in &ps {
        for w in rs.windows(2) {
            assert!(n(w[0], p).lo() <= n(w[1], p).hi(), "p {p}: r {} then {}", w[0], w[1]);
        }
    }
}

/// 20,000 draws with a point `p` and 20,000 with an interval `p` four steps wide: every
/// enclosure holds the exact gauge (it meets `1 + ρ^p` when raised back, at each corner of `p`)
/// and is under `1e-13` of its value wide.
#[test]
fn the_gauge_is_narrow_and_holds_its_value() {
    let mut s = Seq(0x5eed);
    let mut widest = 0.0f64;
    for i in 0..40_000 {
        let (a, b) = (s.range(1e-6, 1.0), s.range(0.0, 1.0));
        let p0 = s.range(2.0, 12.0);
        let p = if i % 2 == 0 { Iv::point(p0) } else { Iv::new(p0, p0.next_up().next_up().next_up().next_up()).expect("p") };
        let n = Iv::gauge(Iv::point(a), Iv::point(b), p);
        assert!(n.is_bounded(), "N({a}, {b}, {p:?}) not proved");
        for pc in [p.lo(), p.hi()] {
            assert!(raised_meets(n, a, b, pc), "N({a}, {b}, {p:?}) {n:?} misses its value at p = {pc}");
        }
        let rel = n.width() / n.mid();
        widest = widest.max(rel);
    }
    // Measured: the widest 3.4e-14 of its value (over 40,000 draws, half with an interval `p`).
    assert!(widest < 1e-13, "widest {widest:e}");
}

/// I5 over an interval `x` holds the power at points inside (the same expression in `f64` is
/// not a power here, so it is held against I5 at those points, which hold the exact values).
#[test]
fn a_power_over_an_interval_holds_its_points() {
    let mut s = Seq(0xbeef);
    for _ in 0..5_000 {
        let (lo, hi) = {
            let (x, y) = (s.range(0.0, 3.0), s.range(0.0, 3.0));
            (x.min(y), x.max(y))
        };
        let p = s.range(1.0, 12.0);
        let whole = Iv::new(lo, hi).expect("x").pow(p);
        let x = s.range(lo, hi);
        assert!(meets(whole, Iv::point(x).pow(p)), "[{lo}, {hi}]^{p} misses {x}^{p}");
    }
    let z = Iv::ZERO.pow(3.5);
    assert!(z.lo() == 0.0 && z.hi() < 1e-300, "0^3.5 {z:?}");
    assert_eq!(Iv::new(-0.1, 1.0).expect("x").pow(2.0), Iv::ENTIRE);
    assert_eq!(Iv::ONE.pow(0.5), Iv::ENTIRE);
    assert_eq!(Iv::ONE.root(1.5), Iv::ENTIRE);
}

/// Each seeded fault of the build list fails the exact case it is for: the fraction cut at 20
/// bits (`p = 2 + 2⁻²²`), the root as the power `fl₃₂(1/p)` (`r = 1`, `p = 3`), the bracket's test
/// skipped with a guess one step off (`16^{1/4}`), and the fallback tested instead of taken
/// (`ρ = 0`, where `s_lo = 1`).
#[test]
fn every_seeded_fault_fails_its_case() {
    let none = Faults::default();
    for (name, f, case) in [
        ("fraction bits cut at 20", Faults { bits_20: true, ..none }, "bits:"),
        ("the exponent fl(1/p)", Faults { exponent_f32: true, ..none }, "rho1: N_3("),
        ("the bracket untested", Faults { guess_untested: true, ..none }, "sixteen:"),
        ("the fallback tested", Faults { fallback_tested: true, ..none }, "rho0: N_3("),
    ] {
        FAULTS.with(|c| c.set(f));
        let got = exact_cases();
        FAULTS.with(|c| c.set(Faults::default()));
        let e = got.err().unwrap_or_default();
        assert!(e.contains(case), "{name}: the case '{case}' did not fail: {e}");
    }
    exact_cases().unwrap_or_else(|e| panic!("with no fault: {e}"));
}

/// **What a gauge call costs** (DISTANCE_FIELDS.md 7.15, build item 9), at `p = 4.5` (one root
/// in I5's chain) and at `p = 2.718551`, a squareness homo solves (52 roots): 2,000 draws of
/// `α, β ∈ [0, 1]` each. The budgets are five times the quiet measurement (named beside each);
/// the figures are in the message, which shows only on a failure.
#[test]
fn a_gauge_call_is_within_its_budget() {
    use std::time::{Duration, Instant};
    let mut r = Seq(0x6a09_e667);
    let draws: Vec<(f64, f64)> = (0..2_000).map(|_| (r.unit(), r.unit())).collect();
    let time = |p: f64| {
        let start = Instant::now();
        let mut held = 0.0;
        for &(a, b) in &draws {
            held += std::hint::black_box(Iv::gauge(Iv::point(a), Iv::point(b), Iv::point(p))).hi();
        }
        (start.elapsed(), held)
    };
    let (dyadic, h1) = time(4.5);
    let (solved, h2) = time(2.718_551);
    assert!(h1.is_finite() && h2.is_finite());
    let per = |d: Duration| d.as_secs_f64() * 1e6 / draws.len() as f64;
    let said = format!("a gauge call: {:.2} us at p = 4.5, {:.2} us at p = 2.718551", per(dyadic), per(solved));
    // Measured quiet (2026-12-06, this machine, the test profile): 0.79 to 0.83 us a call at
    // p = 4.5 (1.15 us before the cost slice), 5.33 to 5.47 us at p = 2.718551 (20.45 us
    // before): 2,000 calls 1.6 ms and 10.9 ms; the budgets five times those.
    assert!(dyadic < crate::speed_budget(Duration::from_millis(8)), "{said}");
    assert!(solved < crate::speed_budget(Duration::from_millis(55)), "{said}");
}

/// Each end of I5's chain computed alone is bit for bit that end of the whole chain: at 0, at
/// subnormals, below and above 1 and near overflow, at dyadic and non-dyadic `p`, with the
/// fraction cut at 63 and at 20 bits.
#[test]
fn one_end_of_the_chain_is_the_whole_chains_end() {
    let mut r = Seq(0x3c6e_f372);
    let mut xs = vec![0.0, f64::from_bits(1), f64::MIN_POSITIVE, 1e-300, 1e-12, 0.5, 1.0, 1.0f64.next_up(), 2.0, 1e10, 1e300];
    xs.extend((0..2_000).map(|_| 10f64.powf(r.range(-320.0, 300.0))));
    xs.extend((0..2_000).map(|_| r.range(1.0, 2.0)));
    let mut ps = vec![1.0, 2.0, 2.5, 4.5, 2.718_551, 2.341_748, 2.038_227, 1023.999, MOST_POWER];
    ps.extend((0..40).map(|_| r.range(1.0, 12.0)));
    for &x in &xs {
        for &p in &ps {
            for cut in [63, 20] {
                let whole = at_point(x, p, cut);
                let (lo, hi) = (end_at_point(x, p, cut, End::Low), end_at_point(x, p, cut, End::High));
                assert!(lo.to_bits() == whole.lo.to_bits() && hi.to_bits() == whole.hi.to_bits(), "x {x:e}, p {p}, cut {cut}: [{lo:e}, {hi:e}] against {whole:?}");
            }
            if (1.0..1e10).contains(&x) && p >= 2.0 {
                let y = [x, x * r.range(1.0, 1.0 + 1e-12)];
                for end in [End::Low, End::High] {
                    let two = pair_at_point(y, p, end);
                    assert!((0..2).all(|i| two[i].to_bits() == end_at_point(y[i], p, 63, end).to_bits()), "pair at {y:?}, p {p}, {end:?}: {two:?}");
                }
            }
        }
    }
}

/// 40,000 draws of `s` (a point, or 4 ulps wide; in `[1, 2]` as the gauge asks, and up to
/// `10⁶`) and `p` (non-dyadic in `[2, 12]` and up to [`MOST_POWER`], and dyadic): every end
/// I6 gives passes its own I5 test (or is one of the two facts), and lies at or inside the end
/// the plain walk ([`Iv::root_walk`]) gives.
fn the_search_holds() -> Result<(), String> {
    let mut r = Seq(0xa54f_f53a);
    for n in 0..40_000 {
        let s_lo = match n % 4 {
            0 | 1 => r.range(1.0, 2.0),
            2 => 1.0 + r.unit() * 1e-6,
            _ => 10f64.powf(r.range(0.0, 6.0)),
        };
        let mut s_hi = s_lo;
        if n % 2 == 1 {
            for _ in 0..4 {
                s_hi = s_hi.next_up();
            }
        }
        let p = match n % 5 {
            0 => [2.0, 2.5, 3.0, 4.5, 8.0][(r.next() % 5) as usize],
            1 => r.range(2.0, MOST_POWER),
            _ => r.range(2.0, 12.0),
        };
        let s = Iv { lo: s_lo, hi: s_hi };
        let (new, old) = (s.root(p), s.root_walk(p));
        let lo_ok = new.lo == 1.0 || at_point(new.lo, p, 63).hi <= s_lo;
        let hi_ok = new.hi == f64::INFINITY || (s_hi <= 2.0 && new.hi == 2f64.sqrt().next_up()) || (new.hi >= 1.0 && at_point(new.hi, p, 63).lo >= s_hi);
        if !(lo_ok && hi_ok) {
            return Err(format!("unverified end: s [{s_lo:e}, {s_hi:e}], p {p}: {new:?}"));
        }
        if !(new.lo >= old.lo && new.hi <= old.hi) {
            return Err(format!("outside the walk's ends: s [{s_lo:e}, {s_hi:e}], p {p}: {new:?} against {old:?}"));
        }
    }
    Ok(())
}

#[test]
fn the_searchs_ends_pass_their_tests_and_lie_inside_the_walks() {
    the_search_holds().unwrap_or_else(|e| panic!("{e}"));
}

/// The seeded fault of the cost slice: an end taken from the search's Newton estimate without
/// its test is seen failing.
#[test]
fn an_end_accepted_without_its_test_fails() {
    FAULTS.with(|c| c.set(Faults { end_unverified: true, ..Faults::default() }));
    let got = the_search_holds();
    FAULTS.with(|c| c.set(Faults::default()));
    let e = got.err().unwrap_or_default();
    assert!(e.contains("unverified end") || e.contains("outside the walk"), "the fault was not seen: {e}");
}


/// The inputs that reach the two branches of the search the draws above never do (review 3,
/// finding 1). **The outward walk**: `s` at `f64::MAX` with `p = 2` and the next `p` above it,
/// where `↑(L₀^p)` overflows, the Newton estimate is `NaN`, the search starts at rung 1 and rung 1
/// fails. **The estimate past every rung**: `s` within about `10⁻¹²` of 1 (`1 + ρ^p` at a small
/// `ρ`, the gauge's usual range), and `s` some ulps above 1. Every end passes its own I5 test (or
/// is one of the two facts), equals the plain walk's bit for bit, and encloses the root where it
/// is exactly known (`y^p` at integer `p`); every low end is at most `fl(√s)`, which the root
/// (`p ≥ 2`, `s ≥ 1`) never exceeds.
fn the_search_holds_at_its_edges() -> Result<(), String> {
    let mut r = Seq(0x510e_527f);
    let max = f64::MAX;
    let mut cases: Vec<(Iv, f64)> = Vec::new();
    for p in [2.0, 2f64.next_up(), 2.5, 3.0, 2.718_551, MOST_POWER] {
        cases.extend([(Iv::point(max), p), (Iv { lo: max.next_down(), hi: max }, p), (Iv::point(max.next_down()), p)]);
    }
    cases.push((Iv::point(1.000_000_000_000_016), 2.8636));
    let mut s = 1.0f64;
    for _ in 0..=64 {
        for p in [2.0, 2.8636, 2.718_551, 7.0, 100.5] {
            cases.push((Iv::point(s), p));
        }
        s = s.next_up();
    }
    for n in 0..4_000 {
        let p = r.range(2.0, 12.0);
        let s = if n % 2 == 0 { 1.0 + r.unit() * 1e-12 } else { 1.0 + r.range(1e-4, 1e-2).powf(p) };
        cases.push((Iv::point(s), p));
    }
    let exact = [(1.0, 2.0, 1.0), (1.0, 2.8636, 1.0), (2f64.powi(1022), 2.0, 2f64.powi(511)), (2f64.powi(1023), 3.0, 2f64.powi(341)), (2f64.powi(1020), 4.0, 2f64.powi(255)), (2f64.powi(1020), 1020.0, 2.0), (9.0, 2.0, 3.0)];
    cases.extend(exact.iter().map(|&(s, p, _)| (Iv::point(s), p)));
    for (s, p) in cases {
        let (new, old) = (s.root(p), s.root_walk(p));
        let lo_ok = new.lo == 1.0 || at_point(new.lo, p, 63).hi <= s.lo;
        let hi_ok = new.hi == f64::INFINITY || (s.hi <= 2.0 && new.hi == 2f64.sqrt().next_up()) || (new.hi >= 1.0 && at_point(new.hi, p, 63).lo >= s.hi);
        if !(lo_ok && hi_ok) {
            return Err(format!("unverified end: s [{:e}, {:e}], p {p}: {new:?}", s.lo, s.hi));
        }
        if new.lo.to_bits() != old.lo.to_bits() || new.hi.to_bits() != old.hi.to_bits() {
            return Err(format!("not the walk's ends: s [{:e}, {:e}], p {p}: {new:?} against {old:?}", s.lo, s.hi));
        }
        if new.lo > s.lo.sqrt() {
            return Err(format!("above the square root: s [{:e}, {:e}], p {p}: {new:?}", s.lo, s.hi));
        }
    }
    for (s, p, y) in exact {
        let got = Iv::point(s).root(p);
        if !(got.lo <= y && y <= got.hi) {
            return Err(format!("the exact root {y:e} outside: s {s:e}, p {p}: {got:?}"));
        }
    }
    Ok(())
}

#[test]
fn the_searchs_edges_hold_and_their_seeded_faults_fail() {
    the_search_holds_at_its_edges().unwrap_or_else(|e| panic!("with no fault: {e}"));
    let none = Faults::default();
    for (name, f) in [
        ("S10b, the outward walk returns a failing rung", Faults { outward_unverified: true, ..none }),
        ("S12b, the last rung returned untested", Faults { past_ladder_unverified: true, ..none }),
    ] {
        FAULTS.with(|c| c.set(f));
        let got = the_search_holds_at_its_edges();
        FAULTS.with(|c| c.set(Faults::default()));
        assert!(got.is_err(), "{name}: not seen");
    }
}
