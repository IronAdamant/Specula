//! The record's own tests: its arithmetic and its printing held against exact truths (Shewchuk's
//! expansions and products in integers) over fixed operands that round, its lists, and its
//! calibration rule. The instruments here are the one named exemption from the workspace's rule
//! that instruments live in `nervus` modules (`crates/specula/tests/calibratio.rs`).

use super::*;

static T: Instrument = Instrument::new("test.length", Unit::M, "a test", "as given");
static T2: Instrument = Instrument::new("test.other", Unit::M, "a test", "as given");
static C: Instrument = Instrument::new("test.count", Unit::Count, "a test", "a count is exact");

fn w(v: f64, e: f64) -> Reading {
    T.within(v, e, "here").unwrap()
}

/// A small fixed generator (Knuth's MMIX LCG with an xor of its high bits): the operands are the
/// same on every machine and every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 ^ (self.0 >> 29)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// A float of random mantissa and sign, its exponent of two in `emin..=emax`.
    fn value(&mut self, emin: i64, emax: i64) -> f64 {
        let e = emin + self.below((emax - emin + 1) as u64) as i64;
        let bits = ((e + 1023) as u64) << 52 | (self.next() >> 12);
        let v = f64::from_bits(bits);
        if self.below(2) == 0 {
            -v
        } else {
            v
        }
    }
    /// A share in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * U
    }
}

/// A reading of random value and a bound of one of six kinds: exact, a power-of-two share, one
/// step, larger than the value, a tiny share, or a random share.
fn operand(r: &mut Lcg, by: &'static Instrument) -> Reading {
    let v = r.value(-30, 30);
    let e = match r.below(6) {
        0 | 1 => 0.0,
        2 => v.abs() * f64::from_bits(((1023 - r.below(50)) as u64) << 52),
        3 => v.abs().next_up() - v.abs(),
        4 => v.abs() * (1.0 + 4.0 * r.unit()),
        _ => v.abs() * 1.0e-15 * r.unit(),
    };
    by.within(v, e, "p").unwrap()
}

/// Whether `terms` (an exact sum: the true value at a corner, less the reading's value) lies
/// within ±e, decided exactly.
fn within(terms: &[f64], e: f64) -> bool {
    let mut over = terms.to_vec();
    over.push(-e);
    let mut under = terms.to_vec();
    under.push(e);
    matches!(exact_sign(&over), Some(-1 | 0)) && matches!(exact_sign(&under), Some(0 | 1))
}

fn prod(out: &mut Vec<f64>, a: f64, b: f64) {
    let (p, e) = two_prod(a, b);
    out.push(p);
    out.push(e);
}

#[test]
fn the_arithmetic_holds_every_value_its_operands_allow_against_exact_truths() {
    let mut r = Lcg(0x5eed);
    let (mut tried, mut rounded, mut exact) = ([0usize; 5], [0usize; 5], [0usize; 5]);
    for i in 0..5_000 {
        let a = operand(&mut r, &T);
        let other: &'static Instrument = if r.below(2) == 0 { &T } else { &T2 };
        let b = operand(&mut r, other);
        let k = match r.below(4) {
            0 => -0.1,
            1 => 1.0 / 3.0,
            2 => r.value(-10, 10),
            _ => f64::from(r.below(9) as u32) - 4.0,
        };
        let op = i % 5;
        let res = match op {
            0 => a.add(&b),
            1 => a.sub(&b),
            2 => a.scale(k),
            3 => a.mul(&b),
            _ => a.ratio(&b),
        };
        let Ok(res) = res else { continue };
        tried[op] += 1;
        let (va, ea, vb, eb, v) = (a.value(), a.error().unwrap(), b.value(), b.error().unwrap(), res.value());
        let e = res.error().unwrap();
        if e == 0.0 {
            exact[op] += 1;
        }
        let mut rounds = false;
        for s1 in [-1.0, 1.0] {
            for s2 in [-1.0, 1.0] {
                let ok = match op {
                    0 | 1 => {
                        let sb = if op == 0 { 1.0 } else { -1.0 };
                        within(&[va, s1 * ea, sb * vb, sb * s2 * eb, -v], e)
                    }
                    2 => {
                        let mut t = Vec::new();
                        prod(&mut t, va, k);
                        prod(&mut t, s1 * ea, k);
                        t.push(-v);
                        within(&t, e)
                    }
                    3 => {
                        let mut t = Vec::new();
                        prod(&mut t, va, vb);
                        prod(&mut t, va, s2 * eb);
                        prod(&mut t, s1 * ea, vb);
                        prod(&mut t, s1 * ea, s2 * eb);
                        t.push(-v);
                        within(&t, e)
                    }
                    _ => {
                        // x / y within v ± e, y = vb + s2 eb of b's sign: x − v y − e y and
                        // x − v y + e y on either side of zero, the order turned when y < 0.
                        let y_neg = vb < 0.0;
                        let mut base = vec![va, s1 * ea];
                        prod(&mut base, -v, vb);
                        prod(&mut base, -v, s2 * eb);
                        let mut hi = base.clone();
                        prod(&mut hi, -e, vb);
                        prod(&mut hi, -e, s2 * eb);
                        let mut lo = base;
                        prod(&mut lo, e, vb);
                        prod(&mut lo, e, s2 * eb);
                        let (h, l) = (exact_sign(&hi), exact_sign(&lo));
                        if y_neg {
                            matches!(h, Some(0 | 1)) && matches!(l, Some(-1 | 0))
                        } else {
                            matches!(h, Some(-1 | 0)) && matches!(l, Some(0 | 1))
                        }
                    }
                };
                assert!(ok, "op {op}: {va:e} ±{ea:e} with {vb:e} ±{eb:e} (k {k}) gave {v:e} ±{e:e}, which does not hold the corner ({s1}, {s2})");
            }
        }
        // Where both operands are exact, the result is exact only if nothing rounded.
        if ea == 0.0 && (eb == 0.0 || op == 2) {
            let mut t = Vec::new();
            match op {
                0 => t.extend([va, vb]),
                1 => t.extend([va, -vb]),
                2 => prod(&mut t, va, k),
                3 => prod(&mut t, va, vb),
                _ => {}
            }
            if op < 4 {
                t.push(-v);
                rounds = exact_sign(&t) != Some(0);
            } else {
                let mut t = vec![va];
                prod(&mut t, -v, vb);
                rounds = exact_sign(&t) != Some(0);
            }
            assert!(!(rounds && e == 0.0), "op {op}: {va:e} and {vb:e} (k {k}) rounded to {v:e} and claimed exact");
        }
        if rounds {
            rounded[op] += 1;
        }
    }
    for op in 0..5 {
        assert!(tried[op] > 500 && rounded[op] > 50 && (op > 2 || exact[op] > 2), "op {op}: {} tried, {} rounded from exact operands, {} exact", tried[op], rounded[op], exact[op]);
    }
}

/// `(mantissa, exponent)` of a normal float: `x = m 2^e` exactly.
fn parts(x: f64) -> (i128, i64) {
    if x == 0.0 {
        return (0, 0);
    }
    let bits = x.to_bits();
    let m = ((bits & ((1 << 52) - 1)) | (1 << 52)) as i128;
    let e = ((bits >> 52) & 0x7ff) as i64 - 1075;
    (if x < 0.0 { -m } else { m }, e)
}

#[test]
fn two_prod_is_the_exact_product_in_integers() {
    let mut r = Lcg(42);
    let mut rounded = 0;
    for _ in 0..20_000 {
        let (a, b) = (r.value(-200, 200), r.value(-200, 200));
        let (p, err) = two_prod(a, b);
        let ((ma, ea), (mb, eb)) = (parts(a), parts(b));
        let base = ea + eb;
        // A float as a whole number of the product's last bit (it is one: the product and its
        // rounding are).
        let at_base = |x: f64| {
            let (m, e) = parts(x);
            if e >= base {
                m << (e - base)
            } else {
                assert_eq!(m % (1 << (base - e)), 0, "{x:e} has bits under the product's last");
                m >> (base - e)
            }
        };
        assert_eq!(at_base(p) + at_base(err), ma * mb, "{a:e} × {b:e}");
        if err != 0.0 {
            rounded += 1;
        }
    }
    assert!(rounded > 10_000, "{rounded}");
    // The reviewer's case, where this toolchain's f64::mul_add is not correctly rounded: the
    // residual is found by the split, exactly.
    let (a, b) = (497_171_198.002_685_8, 1.0 / 3.0);
    let (p, err) = two_prod(a, b);
    let ((ma, ea), (mb, eb)) = (parts(a), parts(b));
    let base = ea + eb;
    let shift = |x: f64| {
        let (m, e) = parts(x);
        if e >= base {
            m << (e - base)
        } else {
            m >> (base - e)
        }
    };
    assert_eq!(shift(p) + shift(err), ma * mb);
}

#[test]
fn a_bound_comes_from_an_instrument_and_a_number_is_finite() {
    assert_eq!(T.within(1.0, 0.0, "x").unwrap().bound(), Bound::Exact);
    assert!(T.within(1.0, -1.0, "x").is_err());
    assert!(T.within(1.0, f64::NAN, "x").is_err());
    assert!(T.exact(f64::INFINITY, "x").is_err());
    assert!(Reading::estimate(f64::NAN, Unit::M, "x").is_err());
    let r = T.exact(-0.0, "x").unwrap();
    assert_eq!(r.value().to_bits(), 0.0f64.to_bits());
    assert_eq!(r.by(), Some("test.length"));
    assert_eq!(Reading::estimate(1.0, Unit::M, "x").unwrap().by(), None);
}

#[test]
fn arithmetic_names_no_instrument_and_its_sources_are_bounded() {
    let a = w(0.1, 1e-3);
    let b = w(0.2, 2e-4);
    assert_eq!(a.add(&b).unwrap().by(), None, "a sum is the arithmetic's, not the instrument's");
    assert_eq!(a.scale(2.0).unwrap().by(), None);
    assert_eq!(a.to_json().to_string(), r#"{"value":0.1,"within":0.001,"unit":"m","from":"here","by":"test.length"}"#);
    let sum = a.add(&b).unwrap();
    assert!(!sum.to_json().to_string().contains("by"), "no \"by\":null");
    // Ten sources: four named, the rest counted.
    let mut total = T.exact(1.0, "s0").unwrap();
    for k in 1..10 {
        total = total.add(&T.exact(1.0, format!("s{k}")).unwrap()).unwrap();
    }
    assert_eq!(total.from(), "s0 and s1 and s2 and s3 and 6 more");
    // Two readings of one source name it once.
    assert_eq!(w(1.0, 0.1).add(&w(2.0, 0.1)).unwrap().from(), "here");
}

#[test]
fn units_are_checked_on_every_operation() {
    let m = w(2.0, 0.01);
    let kg = Reading::make(3.0, Bound::Exact, Unit::Kg, Sources::one("x".into()), Lineage::Mixed).unwrap();
    let m2 = m.mul(&m).unwrap();
    assert_eq!(m2.unit(), Unit::M2);
    assert_eq!(m.mul(&m2).unwrap().unit(), Unit::M3);
    assert_eq!(m2.mul(&m).unwrap().unit(), Unit::M3);
    let share = m.ratio(&w(4.0, 0.0)).unwrap();
    assert_eq!(share.unit(), Unit::Ratio);
    assert_eq!(kg.mul(&share).unwrap().unit(), Unit::Kg);
    let three = C.exact(3.0, "a mesh").unwrap();
    assert_eq!(m.mul(&three).unwrap().unit(), Unit::M);
    assert_eq!(three.mul(&three).unwrap().unit(), Unit::Count);
    let why = m.mul(&kg).unwrap_err();
    assert!(why.why().contains("m and kg"), "{}", why.why());
    assert!(m2.mul(&m2).is_err(), "m4 is not kept");
    assert!(m.add(&kg).unwrap_err().why().contains("m and kg"));
    assert!(m.sub(&m2).is_err());
    assert!(m.ratio(&kg).is_err());
    // A product's bound holds the corners: (2 ± 0.01)² is within 4 ± 0.0401.
    assert!(m2.holds(2.01 * 2.01, 1e-15) && m2.holds(1.99 * 1.99, 1e-15));
    assert!(m2.error().unwrap() < 0.0402);
}

#[test]
fn an_exact_count_reads_as_a_whole_number() {
    let three = C.exact(3.0, "a mesh").unwrap();
    assert_eq!(three.to_json().to_string(), r#"{"value":3,"exact":true,"unit":"count","from":"a mesh","by":"test.count"}"#);
    let mut list = Readings::new();
    list.push("turned", C.exact(3.0, "a mesh")).unwrap();
    assert_eq!(list.to_json().to_string(), r#"{"unit":"count","from":"a mesh","by":"test.count","read":{"turned":{"value":3,"exact":true}}}"#);
}

#[test]
fn a_decimal_as_printed_is_within_half_a_step_and_its_rounding() {
    // The reviewer's case: 0.1 and 0.2 read as exact binary numbers sum to a number that does
    // not hold the decimal 0.3; read as decimals, it does.
    let decimal_03 = Dd { hi: 0.3, lo: 1.110_223_024_625_156_5e-17 };
    let binary = T.exact(0.1, "t").unwrap().add(&T.exact(0.2, "t").unwrap()).unwrap();
    assert!(!binary.holds_dd(decimal_03, 1e-32));
    let decimal = T.decimal(0.1, 0.0, "t").unwrap().add(&T.decimal(0.2, 0.0, "t").unwrap()).unwrap();
    assert!(decimal.holds_dd(decimal_03, 1e-32), "{:?}", decimal.bound());
    assert_eq!(T.decimal(0.1, 0.0, "t").unwrap().error(), Some(half_step(0.1)));
    assert!(T.decimal(1.5, 0.005, "t").unwrap().holds(1.505, 0.0));
    assert!(T.decimal(1.5, -1.0, "t").is_err());
}

#[test]
fn a_band_is_passed_only_by_every_value_the_bound_allows() {
    let band = Band { lo: 1.0, hi: 2.0, unit: Unit::M };
    assert_eq!(w(1.5, 0.1).against(band), Against::Inside);
    assert_eq!(w(1.05, 0.1).against(band), Against::Straddles);
    match w(2.5, 0.1).against(band) {
        Against::Outside(by) => assert!(by.holds(0.5, 0.0) && by.value() > 0.0 && by.by().is_none()),
        other => panic!("{other:?}"),
    }
    match w(0.5, 0.1).against(band) {
        Against::Outside(by) => assert!(by.value() < 0.0),
        other => panic!("{other:?}"),
    }
    assert_eq!(T.exact(2.0, "x").unwrap().against(band), Against::Inside);
    assert!(matches!(Reading::estimate(1.5, Unit::M, "x").unwrap().against(band), Against::Unknown(_)));
    assert!(matches!(w(1.5, 0.1).against(Band { unit: Unit::M2, ..band }), Against::Unknown(_)));
    assert!(matches!(w(1.5, 0.1).against(Band { lo: 3.0, hi: 1.0, unit: Unit::M }), Against::Unknown(_)));
}

fn significant(text: &str) -> usize {
    let t = text.trim_start_matches('-');
    let (mant, _) = t.split_once(['e', 'E']).unwrap_or((t, ""));
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_start_matches('0');
    if mant.contains('.') {
        digits.len()
    } else {
        digits.trim_end_matches('0').len()
    }
}

#[test]
fn what_is_printed_is_still_true_short_and_never_minus_zero() {
    let mut values: Vec<f64> = Vec::new();
    for p in -20..=20 {
        let t: f64 = format!("1e{p}").parse().unwrap();
        for v in [t, t.next_up(), t.next_down(), t * 9.999_999_5, t * 9.999_999_49, t * 9.999_999_6, t * 0.999_999_95, t * 1.234_567_890_1, t * 5.5] {
            values.push(v);
            values.push(-v);
        }
    }
    values.extend([5e-324, 1e-310, 1e-300, 1e300, 1.7e308, -1e-9, 1e-18, 1.0, 0.5, 0.0, 123_456_789.0, 98_765_432_109.0, -1e-20]);
    let mut r = Lcg(9);
    for _ in 0..3_000 {
        values.push(r.value(-70, 70));
    }
    let (mut n, mut formats) = (0usize, 0usize);
    for &v in &values {
        for k in [0i32, 1, 3, 6, 7, 9, 12, 15, 17, 20, 30, -1, -3] {
            let e = if v == 0.0 { 1.0 / f64::from(1u32 << k.unsigned_abs().min(30)) } else { v.abs() * format!("1e{}", -k).parse::<f64>().unwrap() };
            if e <= 0.0 || !e.is_finite() {
                continue;
            }
            let Ok(rd) = T.within(v, e, "x") else { continue };
            n += 1;
            let before = FORMATS.with(|c| c.get());
            let text = rd.to_json().to_string();
            formats += FORMATS.with(|c| c.get()) - before;
            let j = Json::parse(&text).unwrap();
            let pv = j.get("value").unwrap().as_f64().unwrap();
            let pb = j.get("within").and_then(|x| x.as_f64()).unwrap_or(0.0);
            // |pv − v| + e ≤ pb, exactly.
            assert!(
                matches!(exact_sign(&[pv, -v, e, -pb]), Some(-1 | 0)) && matches!(exact_sign(&[-pv, v, e, -pb]), Some(-1 | 0)),
                "{text}: the printed bound does not reach the value {v:e} ±{e:e}"
            );
            let vt = text.split("\"value\":").nth(1).unwrap().split(',').next().unwrap();
            assert!(significant(vt) <= SIGNIFICANT as usize, "{text}: more than seven significant digits for {v:e} ±{e:e}");
            assert_ne!(vt, "-0", "{text}");
        }
    }
    assert!(n > 30_000, "{n}");
    assert!(formats <= 6 * n, "{formats} formatting calls for {n} readings");
    assert_eq!(w(0.412_345_678_9, 5e-5).to_json().to_string(), r#"{"value":0.412346,"within":0.000051,"unit":"m","from":"here","by":"test.length"}"#);
    assert_eq!(w(123_456_789.0, 1.0).to_json().to_string(), r#"{"value":123456800,"within":12,"unit":"m","from":"here","by":"test.length"}"#);
    assert_eq!(w(-1e-20, 1e-15).to_json().to_string(), r#"{"value":0,"within":0.0000000000000011,"unit":"m","from":"here","by":"test.length"}"#);
    assert_eq!(T.exact(1.75, "table").unwrap().to_json().to_string(), r#"{"value":1.75,"exact":true,"unit":"m","from":"table","by":"test.length"}"#);
    assert_eq!(Reading::estimate(0.123_456_789, Unit::Ratio, "x").unwrap().to_json().to_string(), r#"{"value":0.123457,"estimate":true,"unit":"ratio","from":"x"}"#);
    assert_eq!(Reading::estimate(-1.234_567e-7, Unit::Ratio, "x").unwrap().to_json().to_string(), r#"{"value":-0.000000123457,"estimate":true,"unit":"ratio","from":"x"}"#);
}

#[test]
fn a_list_names_its_units_sources_and_instruments_once_and_refuses_a_name_twice() {
    let mut list = Readings::new();
    list.push("a", T.within(1.0, 0.01, "mesh")).unwrap();
    list.push("b", T.within(2.0, 0.01, "mesh")).unwrap();
    list.push("c", w(1.0, 0.01).ratio(&w(2.0, 0.01))).unwrap();
    list.push("d", not_measured("nothing to measure")).unwrap();
    assert_eq!(list.push("a", T.exact(5.0, "mesh")), Err(DuplicateName("a".into())));
    let text = list.to_json().to_string();
    assert_eq!(
        text,
        r#"{"unit":"m","from":["mesh","here"],"by":["test.length"],"read":{"a":{"value":1,"within":0.01,"by":0},"b":{"value":2,"within":0.01,"by":0},"c":{"value":0.5,"within":0.0076,"unit":"ratio","from":1},"d":{"not_measured":"nothing to measure"}}}"#
    );
    assert_eq!(text, list.clone().to_json().to_string());
    assert_eq!(list.len(), 4);
    assert!(list.get("d").unwrap().is_err());
    // One instrument for all: said once, items say nothing.
    let mut one = Readings::new();
    one.push("x", T.within(1.0, 0.5, "mesh")).unwrap();
    one.push("y", T.exact(2.0, "mesh")).unwrap();
    assert_eq!(one.to_json().to_string(), r#"{"unit":"m","from":"mesh","by":"test.length","read":{"x":{"value":1,"within":0.5},"y":{"value":2,"exact":true}}}"#);
}

#[test]
fn a_list_prints_in_one_pass() {
    // Formatting and parsing calls for 1,000 and 10,000 readings of distinct sources: a constant
    // a reading (the value once and the bound at most twice, each written and read back).
    for n in [1_000usize, 10_000] {
        let mut list = Readings::new();
        for i in 0..n {
            list.push(format!("r{i}"), T.within(0.1 * i as f64 + 0.5, 1e-6, format!("mesh {i}"))).unwrap();
        }
        let before = FORMATS.with(|c| c.get());
        let text = list.to_json().to_string();
        let calls = FORMATS.with(|c| c.get()) - before;
        assert!(calls <= 6 * n, "{calls} formatting calls for {n} readings");
        assert!(text.len() > 30 * n);
    }
}

#[test]
fn a_case_fails_on_a_loose_claim_a_wrong_reading_or_another_instrument() {
    let case = |reading: Measured, truth: f64, allowance: f64, tight: f64| Case { name: "c".into(), reading, truth, truth_low: 0.0, allowance, tight, why: "test".into() };
    assert!(case(T.within(1.0, 0.01, "here"), 1.005, 0.0, 0.1).check(&T).is_ok());
    assert!(case(T.within(1.0, 0.01, "here"), 1.02, 0.0, 0.1).check(&T).is_err(), "outside the bound");
    assert!(case(T.within(1.0, 0.01, "here"), 1.02, 0.015, 0.1).check(&T).is_ok(), "inside with the allowance");
    assert!(case(T.within(1.0, 0.5, "here"), 1.0, 0.0, 0.1).check(&T).is_err(), "looser than the case allows");
    assert!(case(T.within(1.0, 0.01, "here"), 1.0, 0.0, 0.1).check(&T2).is_err(), "another instrument's reading");
    assert!(case(Reading::estimate(1.0, Unit::M, "x"), 1.0, 0.0, 0.1).check(&T).is_err());
    assert!(case(not_measured("no"), 1.0, 0.0, 0.1).check(&T).is_err());
    // Arithmetic on the instrument's own readings is its case; mixed with another's is not.
    assert!(case(w(1.0, 0.01).sub(&w(0.5, 0.01)), 0.5, 0.0, 0.1).check(&T).is_ok());
    assert!(case(w(1.0, 0.01).sub(&T2.within(0.5, 0.01, "x").unwrap()), 0.5, 0.0, 0.1).check(&T).is_err());
    let c = case(T.within(1.0, 0.01, "here"), 1.005, 0.0, 0.1).check(&T).unwrap();
    assert!((c.used() - 0.5).abs() < 1e-9);
    // A truth in two parts.
    let two = Case { truth_low: 1e-20, ..case(T.within(1.0, 1e-20, "here"), 1.0, 0.0, 0.1) };
    assert!(two.check(&T).is_ok());
    let off = Case { truth_low: 3e-20, ..case(T.within(1.0, 1e-20, "here"), 1.0, 0.0, 0.1) };
    assert!(off.check(&T).is_err());
}

fn stressed_cases() -> Vec<Case> {
    vec![Case { name: "rounds".into(), reading: T.within(1.0, 1e-3, "x"), truth: 1.0005, truth_low: 0.0, allowance: 0.0, tight: 1.0, why: String::new() }]
}
fn idle_cases() -> Vec<Case> {
    vec![Case { name: "exact input".into(), reading: T.within(1.0, 1e-3, "x"), truth: 1.0, truth_low: 0.0, allowance: 0.0, tight: 1.0, why: String::new() }]
}
fn loose_cases() -> Vec<Case> {
    vec![Case { name: "allowance swamps".into(), reading: T.within(1.0, 1e-3, "x"), truth: 1.05, truth_low: 0.0, allowance: 0.1, tight: 1.0, why: String::new() }]
}
fn exact_cases() -> Vec<Case> {
    vec![Case { name: "count".into(), reading: C.exact(3.0, "x"), truth: 3.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: String::new() }]
}
fn naive_wrong() -> Vec<(usize, f64)> {
    vec![(0, 2.0)]
}
fn naive_right() -> Vec<(usize, f64)> {
    vec![(0, 3.0)]
}

#[test]
fn a_bound_no_case_exercises_fails_its_calibration() {
    let ok = Calibrated::new(&T, stressed_cases).run();
    assert!(ok.failures.is_empty(), "{:?}", ok.failures);
    assert_eq!(ok.stress.as_ref().map(|s| s.0.as_str()), Some("rounds"));
    for cases in [idle_cases as fn() -> Vec<Case>, loose_cases] {
        let run = Calibrated::new(&T, cases).run();
        assert!(run.failures.iter().any(|f| f.contains("no case stresses")), "{:?}", run.failures);
    }
    assert!(Calibrated::new(&T, Vec::new).run().failures.iter().any(|f| f.contains("no calibration case")));
    assert!(Calibrated::exact_everywhere(&C, exact_cases, naive_wrong).run().failures.is_empty());
    assert!(!Calibrated::exact_everywhere(&C, exact_cases, naive_right).run().failures.is_empty());
    assert!(!Calibrated::exact_everywhere(&T, stressed_cases, naive_wrong).run().failures.is_empty(), "read within a bound");
}

#[test]
fn the_float_tools_are_exact() {
    let (s, e) = two_sum(0.1, 0.2);
    assert_eq!(s, 0.300_000_000_000_000_04);
    assert!(e != 0.0);
    assert_eq!(two_prod(0.5, 3.0), (1.5, 0.0));
    assert_eq!(up(1.0, 1), 1.0f64.next_up());
    assert_eq!(exact_sign(&[1e300, 1.0, -1e300]), Some(1));
    assert_eq!(exact_sign(&[0.1, 0.2, -0.300_000_000_000_000_04]), Some(-1));
    assert_eq!(exact_sign(&[]), Some(0));
    assert_eq!(Dd::from_i128((1i128 << 100) + 3).sub(Dd::from_i128(1i128 << 100)), Dd::new(3.0));
}
