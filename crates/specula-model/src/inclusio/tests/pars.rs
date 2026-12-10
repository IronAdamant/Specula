//! Build item 4 (DISTANCE_FIELDS.md 7.15): a part's enclosure held as the text prescribes:
//! (a) the `f64` instance inside the `Iv` instance at points, (b) box tests straddling each
//! selector, (c) agreement with caro's `f32` field as a tolerance, (d) an independent `f64`
//! oracle with the exact derived numbers; and each of the seven seeded faults seen failing;
//! (b) again over boxes long along each selector's argument and thin across, with one seeded
//! fault for each branch a selector can drop, each seen failing there.
//! No test asks an enclosure to hold caro's `f32` value.

use super::super::pars::{Faults, Num, FAULTS};
use super::{bodies, Rng};
use crate::caro::{Bone, Facts, Flesh, PartNumbers};
use crate::inclusio::{proved, Derived, Parts};
use specula_core::dmath;
use specula_core::intervallum::{Iv, Iv3};

/// `2⁻⁵³`, the unit roundoff of `f64`.
pub(super) const U64: f64 = 1.0 / 9_007_199_254_740_992.0;

/// (c)'s tolerance, a share of `|x|₁ + W`: five times the worst measured, `6.24e-8` over the
/// 117,836 points of (a) (2026-12-06; 2⁻¹⁷, the text's bound, is `7.6e-6`).
const SAME_AS_CARO: f64 = 5.0 * 6.24e-8;

pub(super) type D3 = [f64; 3];

pub(super) fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(super) fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn unit(a: D3) -> D3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}
pub(super) fn d3(v: [f32; 3]) -> D3 {
    v.map(f64::from)
}

/// The oracle's frame: the exact frame's formulas in `f64` from the stored facts (each rounded
/// once in `f64`), apart from the code under test.
fn frame64(f: Facts) -> [D3; 3] {
    let e = if f.point { [0.0, 1.0, 0.0] } else { unit(sub(d3(f.tail), d3(f.head))) };
    let side = d3(f.side);
    let a = dot(side, e);
    let s = unit([side[0] - a * e[0], side[1] - a * e[1], side[2] - a * e[2]]);
    [e, s, [e[1] * s[2] - e[2] * s[1], e[2] * s[0] - e[0] * s[2], e[0] * s[1] - e[1] * s[0]]]
}

fn cubic(c: [f32; 4], f: f64) -> f64 {
    let [y0, y1, m0, m1] = c.map(f64::from);
    let g = 1.0 - f;
    (1.0 + 2.0 * f) * g * g * y0 + f * f * (3.0 - 2.0 * f) * y1 + f * g * g * m0 - f * f * g * m1
}

/// `N_p` in `f64` by `exp` and `ln` (the exponent `1/p` taken in `f64`).
fn gauge64(p: f64, a: f64, b: f64) -> f64 {
    if p == 2.0 {
        return (a * a + b * b).sqrt();
    }
    let w = a.max(b);
    if w == 0.0 {
        return 0.0;
    }
    let r = a.min(b) / w;
    let rp = if r > 0.0 { dmath::exp_f64(p * dmath::ln_f64(r)) } else { 0.0 };
    w * dmath::exp_f64(dmath::ln_f64(1.0 + rp) / p)
}

/// **(d)'s oracle**: `E_i` in `f64` with the exact derived numbers (the frame from the facts,
/// the span as the `f64` difference of the stations, `1 + σ²` in `f64`, `1/p` in `f64`), written
/// apart from the generic code.
pub(super) fn oracle(n: &PartNumbers, facts: Facts, x: D3) -> f64 {
    let [e, s, w] = frame64(facts);
    match n {
        PartNumbers::Bone(b) => {
            let d = sub(x, d3(b.origin));
            let l = [dot(d, e), dot(d, s), dot(d, w)];
            let (t0, tj) = (f64::from(b.t0), f64::from(b.t1));
            let tau = l[0].clamp(t0, tj);
            let g = l[0] - tau;
            let c = (g * g + l[1] * l[1] + l[2] * l[2]).sqrt() - f64::from(b.radius);
            let st: Vec<f64> = b.stations[..b.count].iter().map(|&t| f64::from(t)).collect();
            let (i, f) = if b.count == 1 {
                (0, 0.0)
            } else {
                let mut i = 0;
                while i + 2 < b.count && tau > st[i + 1] {
                    i += 1;
                }
                (i, ((tau - st[i]) / (st[i + 1] - st[i])).clamp(0.0, 1.0))
            };
            let p = &b.pieces[i];
            let a = cubic(p.a, f);
            let front = cubic(p.q, f) * a;
            let (back, ou, ov) = if b.plain { (front, 0.0, 0.0) } else { (cubic(p.qb, f) * a, cubic(p.ou, f), cubic(p.ov, f)) };
            let sq = if b.plain || b.one_square { f64::from(b.square) } else { cubic(p.p, f).clamp(2.0, 12.0) };
            let m = a.min(front).min(back);
            let (u, v) = (l[1] - ou, l[2] - ov);
            let ns = gauge64(sq, u.abs() / a, v.abs() / if v >= 0.0 { front } else { back });
            let end = usize::from(l[0] > tj);
            let sigma = f64::from(b.cap[end]);
            let eps = g / m;
            let n = ((1.0 + sigma * sigma) * eps * eps + ns * ns).sqrt() - sigma * eps.abs();
            let held = if n <= 2.0 {
                n
            } else if n < 3.0 {
                n - 0.5 * (n - 2.0) * (n - 2.0)
            } else {
                2.5
            };
            let psi = m * (held - 1.0);
            let weak = if b.local {
                let subs = usize::from(p.sub.max(1));
                let s = f * subs as f64;
                let k = (s as usize).min(subs - 1);
                let at = usize::from(p.base) + k;
                let (r0, r1) = (f64::from(b.knots[at]), f64::from(b.knots[at + 1]));
                psi * (r0 + (s - k as f64) * (r1 - r0))
            } else {
                psi / f64::from(b.lip)
            };
            weak.max(c)
        }
        PartNumbers::Swell(g) => {
            let d = sub(x, d3(g.origin));
            let l = [dot(d, e), dot(d, s), dot(d, w)];
            let k = (0..3).map(|j| { let q = l[j] * f64::from(g.inv[j]); q * q }).sum::<f64>().sqrt();
            (f64::from(g.least) * (k - 1.0)).max(dot(l, l).sqrt() - f64::from(g.most))
        }
    }
}

/// The kinds of point and of part a run met, so that a test can say it covered each.
#[derive(Default, Debug)]
struct Met {
    points: u64,
    plain: u64,
    formed: u64,
    own_square: u64,
    local: u64,
    tilt_up: u64,
    tilt_down: u64,
    point_bone: u64,
    one_station: u64,
    swell: u64,
    four_or_eight: u64,
    axis: u64,
    station: u64,
    middle: u64,
    end: u64,
    knot: u64,
}

/// What a run of points measured.
#[derive(Default, Debug)]
struct Measured {
    met: Met,
    /// (a): points where the `f64` instance was outside, and where the enclosure was unbounded.
    outside: u64,
    unbounded: u64,
    /// (c): the worst `|F − mid[E]| / (|x|₁ + W)`.
    worst_caro: f64,
    /// (d): points where the oracle was outside the enclosure widened by `64 u₆₄` of the scale.
    oracle_off: u64,
    /// The widest enclosure at a point, in metres and as a share of the scale.
    widest: f64,
    widest_share: f64,
    first: Option<String>,
}

/// One body's parts and what each needs, made under the faults set now.
pub(super) struct Body {
    pub(super) flesh: Flesh,
    parts: Parts,
    pub(super) numbers: Vec<PartNumbers>,
    pub(super) facts: Vec<Facts>,
}

pub(super) fn body(flesh: Flesh) -> Body {
    let derived = Derived::of(&flesh);
    let parts = Parts::of(&flesh, &derived);
    let numbers = (0..flesh.parts()).map(|i| flesh.part_numbers(i)).collect();
    let facts = (0..flesh.parts()).map(|i| flesh.part_facts(i)).collect();
    Body { flesh, parts, numbers, facts }
}

/// The bodies of (a): the item-1 set (200 random chains, the median man and woman) and a thigh
/// whose size steps at its top, so that it takes 7.13's local divisor.
pub(super) fn all_bodies() -> Vec<Flesh> {
    let mut out = bodies();
    for top in [0.085f32, 0.12] {
        let thigh = Bone { forms: Vec::new(), head: [0.0, 0.9, 0.0], tail: [0.0, 0.45, 0.0], side: None, square: 2.0, sections: vec![[0.0, top, top], [0.011, 0.08, 0.08], [1.0, 0.05, 0.05]] };
        let shin = Bone { forms: Vec::new(), head: [0.0, 0.45, 0.0], tail: [0.0, 0.24, 0.363_731], side: None, square: 5.5, sections: vec![[0.0, 0.05, 0.05], [1.0, 0.035, 0.035]] };
        let bones = vec![thigh, shin];
        out.push(Flesh::jointed(&bones, &[], 0.02, 0.04, &crate::caro::joints_of(&bones, &[None, Some(0)])).expect("a leg"));
    }
    out.extend(aligned());
    out
}

/// How many bodies [`all_bodies`] adds after [`bodies`] (whose last two are the median man and
/// woman): the two legs and [`aligned`]'s.
const MADE_HERE: usize = 2 + 4;

/// Bones along +X with their side +Y (a frame exact but for rounding, a box in the world a box
/// in the bone's frame): sections that swell and narrow, deeper behind than in front or the
/// reverse, of one squareness and of each station's own.
fn aligned() -> Vec<Flesh> {
    let mut out = Vec::new();
    for back in [0.5f32, 2.0] {
        for own in [false, true] {
            let sections = vec![[0.0, 0.03, 0.03], [0.5, 0.06, 0.04], [1.0, 0.03, 0.03]];
            let forms = sections.iter().enumerate().map(|(j, s)| crate::caro::Form { back: s[2] * back, offset: [0.0, 0.0], square: if own { [3.0, 6.0, 4.5][j] } else { 2.0 } }).collect();
            let bone = Bone { head: [0.0, 0.0, 0.0], tail: [0.4, 0.0, 0.0], side: Some([0.0, 1.0, 0.0]), square: 2.0, sections, forms };
            out.push(Flesh::new(&[bone], &[], 0.0, 0.04).expect("an aligned bone"));
        }
    }
    out
}

/// Where a part sits: its origin, exact frame, first and last station and reach (the oracle's).
pub(super) fn site(b: &Body, i: usize) -> (D3, [D3; 3], f64, f64, f64) {
    let fr = frame64(b.facts[i]);
    match &b.numbers[i] {
        PartNumbers::Bone(s) => (d3(s.origin), fr, f64::from(s.t0), f64::from(s.t1), f64::from(s.radius)),
        PartNumbers::Swell(g) => (d3(g.origin), fr, 0.0, 0.0, f64::from(g.most)),
    }
}

pub(super) fn at(o: D3, fr: [D3; 3], l: D3) -> D3 {
    [0, 1, 2].map(|c| o[c] + l[0] * fr[0][c] + l[1] * fr[1][c] + l[2] * fr[2][c])
}

fn log_range(r: &mut Rng, a: f64, b: f64) -> f64 {
    dmath::exp_f64(r.range(dmath::ln_f64(a), dmath::ln_f64(b)))
}

/// A point near part `i`, from on its axis to several reaches away.
pub(super) fn near(r: &mut Rng, b: &Body, i: usize) -> D3 {
    let (o, fr, t0, t1, reach) = site(b, i);
    let t = r.range(t0 - reach, t1 + reach);
    let off = if r.unit() < 0.1 { log_range(r, reach, 10.0 * reach) } else { log_range(r, 1e-4 * reach, 2.5 * reach) };
    let a = r.range(0.0, std::f64::consts::TAU);
    at(o, fr, [t, off * dmath::cos_f64(a), off * dmath::sin_f64(a)])
}

/// Constructed points of a bone part (in `f64`, on the selector to its last places): on each
/// station, at `v = o_v`, at each end, on each knot (where `f s` is a whole number) and on the
/// axis. Each with its kind.
fn constructed(r: &mut Rng, b: &Body, i: usize) -> Vec<(D3, &'static str)> {
    let PartNumbers::Bone(s) = &b.numbers[i] else { return Vec::new() };
    let (o, fr, t0, t1, reach) = site(b, i);
    let mut out = Vec::new();
    let off = |r: &mut Rng| [r.range(-1.5, 1.5) * reach, r.range(-1.5, 1.5) * reach];
    for &t in &s.stations[..s.count] {
        let [u, v] = off(r);
        out.push((at(o, fr, [f64::from(t), u, v]), "station"));
    }
    for t in [t0, t1] {
        let [u, v] = off(r);
        out.push((at(o, fr, [t, u, v]), "end"));
    }
    // Past each end, where its cap (tilted by the joint) carries the field.
    for t in [t0 - 0.5 * reach, t1 + 0.5 * reach] {
        let [u, v] = off(r);
        out.push((at(o, fr, [t, u * 0.3, v * 0.3]), "past"));
    }
    let piece_at = |tau: f64| -> (usize, f64) {
        if s.count == 1 {
            return (0, 0.0);
        }
        let mut j = 0;
        while j + 2 < s.count && tau > f64::from(s.stations[j + 1]) {
            j += 1;
        }
        let (a, z) = (f64::from(s.stations[j]), f64::from(s.stations[j + 1]));
        (j, ((tau - a) / (z - a)).clamp(0.0, 1.0))
    };
    for _ in 0..2 {
        let tau = r.range(t0, t1);
        let (j, f) = piece_at(tau);
        let p = &s.pieces[j];
        let (ou, ov) = if s.plain { (0.0, 0.0) } else { (cubic(p.ou, f), cubic(p.ov, f)) };
        let u = r.range(-1.5, 1.5) * reach;
        out.push((at(o, fr, [tau, u, ov]), "middle"));
        out.push((at(o, fr, [tau, ou, ov]), "axis"));
        out.push((at(o, fr, [tau, 0.0, 0.0]), "axis"));
    }
    if s.local {
        for (j, p) in s.pieces[..s.count.saturating_sub(1)].iter().enumerate() {
            let (a, z) = (f64::from(s.stations[j]), f64::from(s.stations[j + 1]));
            for k in 0..=usize::from(p.sub.max(1)) {
                let [u, v] = off(r);
                out.push((at(o, fr, [a + (z - a) * k as f64 / f64::from(p.sub.max(1)), u, v]), "knot"));
            }
        }
    }
    out
}

fn note(m: &mut Met, n: &PartNumbers, facts: Facts, kind: &str) {
    m.points += 1;
    match n {
        PartNumbers::Bone(s) => {
            m.plain += u64::from(s.plain);
            m.formed += u64::from(!s.plain);
            m.own_square += u64::from(!s.plain && !s.one_square);
            m.local += u64::from(s.local);
            m.tilt_up += u64::from(s.cap.iter().any(|&c| c > 0.0));
            m.tilt_down += u64::from(s.cap.iter().any(|&c| c < 0.0));
            m.point_bone += u64::from(facts.point);
            m.one_station += u64::from(s.count == 1);
            m.four_or_eight += u64::from((s.plain || s.one_square) && (s.square == 4.0 || s.square == 8.0));
        }
        PartNumbers::Swell(_) => m.swell += 1,
    }
    match kind {
        "axis" => m.axis += 1,
        "station" => m.station += 1,
        "middle" => m.middle += 1,
        "end" => m.end += 1,
        "knot" => m.knot += 1,
        _ => {}
    }
}

/// (a), (c) and (d) at `count` random points spread over `bodies`, and at every constructed
/// point of each body's bones. (a) and (d) at the point in `f64`; (c) at the point rounded to
/// `f32`, where caro reads it.
fn points(bodies: &[Body], count: usize, seed: u64) -> Measured {
    let mut r = Rng(seed);
    let mut out = Measured::default();
    let look = |out: &mut Measured, b: &Body, i: usize, x: D3, kind: &'static str| {
        note(&mut out.met, &b.numbers[i], b.facts[i], kind);
        let e = b.parts.part(i, Iv3::point(x));
        let v = b.parts.part_f64(i, x);
        let scale = x.iter().map(|c| c.abs()).sum::<f64>() + f64::from(b.flesh.scale());
        let fail = |out: &mut Measured, what: String| {
            if out.first.is_none() {
                out.first = Some(what);
            }
        };
        if !e.is_bounded() {
            out.unbounded += 1;
            fail(out, format!("(a) not proved at {x:?} (part {i}, {kind}): {e:?}"));
            return;
        }
        if !e.contains(v) {
            out.outside += 1;
            fail(out, format!("(a) f64 instance {v} outside {e:?} at {x:?} (part {i}, {kind})"));
        }
        out.widest = out.widest.max(e.width());
        out.widest_share = out.widest_share.max(e.width() / scale);
        let o = oracle(&b.numbers[i], b.facts[i], x);
        let pad = 64.0 * U64 * scale;
        if !(e.lo() - pad <= o && o <= e.hi() + pad) {
            out.oracle_off += 1;
            fail(out, format!("(d) oracle {o} outside {e:?} widened by {pad:e} at {x:?} (part {i}, {kind})"));
        }
        // (c) at the f32 point.
        let x32 = x.map(|c| c as f32);
        let xd = d3(x32);
        let e32 = b.parts.part(i, Iv3::point(xd));
        let scale32 = xd.iter().map(|c| c.abs()).sum::<f64>() + f64::from(b.flesh.scale());
        let caro = f64::from(b.flesh.part_field(i, x32));
        out.worst_caro = out.worst_caro.max((caro - e32.mid()).abs() / scale32);
    };
    for k in 0..count {
        let b = &bodies[k % bodies.len()];
        let i = r.pick(b.numbers.len());
        let x = near(&mut r, b, i);
        look(&mut out, b, i, x, "near");
    }
    for b in bodies {
        for i in 0..b.numbers.len() {
            for (x, kind) in constructed(&mut r, b, i) {
                look(&mut out, b, i, x, kind);
            }
        }
    }
    out
}

/// **(b)**: over a 1 mm box about each constructed point (straddling its selector), the `Iv`
/// enclosure holds the `f64` instance at its eight corners and 1,000 points inside. At most
/// `per_kind` boxes of each kind a body. `Err` names the first point outside.
fn boxes(bodies: &[Body], per_kind: usize, seed: u64) -> Result<Met, String> {
    let mut r = Rng(seed);
    let mut met = Met::default();
    let h = 0.0005;
    for b in bodies {
        let mut taken = std::collections::BTreeMap::<&str, usize>::new();
        for i in 0..b.numbers.len() {
            for (x, kind) in constructed(&mut r, b, i) {
                let n = taken.entry(kind).or_insert(0);
                if *n >= per_kind {
                    continue;
                }
                *n += 1;
                note(&mut met, &b.numbers[i], b.facts[i], kind);
                let bx = Iv3::new([x[0] - h, x[1] - h, x[2] - h], [x[0] + h, x[1] + h, x[2] + h]).expect("a box");
                let e = b.parts.part(i, bx);
                for k in 0..1008 {
                    let y = if k < 8 { [0, 1, 2].map(|c| x[c] + if k >> c & 1 == 1 { h } else { -h }) } else { [0, 1, 2].map(|c| x[c] + r.range(-h, h)) };
                    let v = b.parts.part_f64(i, y);
                    if !e.contains(v) {
                        return Err(format!("(b) f64 instance {v} at {y:?} outside the box's {e:?} (part {i}, a box about a {kind})"));
                    }
                }
            }
        }
    }
    Ok(met)
}

fn made(flesh: &[Flesh]) -> Vec<Body> {
    flesh.iter().cloned().map(body).collect()
}

/// (a), (c), (d) at 100,000 random points of random bodies and the constructed points: the
/// `f64` instance inside the enclosure everywhere and every enclosure bounded; caro's `f32`
/// field within [`SAME_AS_CARO`] of the enclosure's middle; the oracle within `64 u₆₄` of the
/// scale. Every kind of part and point named in the build list is met.
#[test]
fn a_parts_enclosure_holds_its_f64_instance_caro_and_the_oracle() {
    let all = made(&all_bodies());
    let m = points(&all, 100_000, 0x4E_C1_05);
    assert!(m.first.is_none(), "{}", m.first.unwrap_or_default());
    assert!(m.worst_caro <= SAME_AS_CARO && SAME_AS_CARO <= 1.0 / 131_072.0, "|F − mid[E]| reached {:e} of |x|₁ + W (allowed {SAME_AS_CARO:e})", m.worst_caro);
    let k = &m.met;
    for (name, count) in [
        ("plain", k.plain),
        ("formed", k.formed),
        ("own squareness", k.own_square),
        ("local divisor", k.local),
        ("cap tilted out", k.tilt_up),
        ("cap tilted in", k.tilt_down),
        ("point bone", k.point_bone),
        ("one station", k.one_station),
        ("swell", k.swell),
        ("p = 4 or 8", k.four_or_eight),
        ("on the axis", k.axis),
        ("on a station", k.station),
        ("at v = o_v", k.middle),
        ("at an end", k.end),
        ("on a knot", k.knot),
    ] {
        assert!(count > 0, "no point met: {name}");
    }
    // The measured widths (DISTANCE_FIELDS.md 7.15 estimated 1e-14 m near a thigh).
    assert!(m.widest_share < 1e-12, "an enclosure {:e} of its scale wide", m.widest_share);
}

/// (b): boxes of 1 mm straddling every selector: stations (the piece), `v = o_v` (front or
/// back), the ends (the cap), the knots (7.13's segment) and the axis.
#[test]
fn a_box_straddling_each_selector_holds_the_f64_instance() {
    let all = made(&all_bodies());
    let met = boxes(&all, 2, 0xB0_7E5).unwrap_or_else(|e| panic!("{e}"));
    for (name, count) in [("station", met.station), ("v = o_v", met.middle), ("end", met.end), ("knot", met.knot), ("axis", met.axis)] {
        assert!(count > 0, "no box about a {name}");
    }
}

/// T6: the segment selector rounds outward. At `f = fl(1/3)`, `3f = 1 − 2⁻⁵⁴` exactly, which
/// rounds to nearest (a tie, to even) to 1: `E` is on segment 0, and the enclosure's segments
/// must hold it. (The `f64` instance reads `fl(3f)`, segment 1, so (a) cannot see this fault:
/// its first segment is never above the `f64` instance's; the exact selector is checked here.)
fn the_tie() -> Result<(), String> {
    let f = 1.0f64 / 3.0;
    assert_eq!(f.to_bits(), 0x3FD5_5555_5555_5555);
    let (k0, k1) = <Iv as Num>::segments(Iv::point(f), 3);
    // Exactly: 3 · mantissa against 2^54 (f = mantissa · 2⁻⁵⁴).
    let exact = if 3 * 6_004_799_503_160_661u128 < 1u128 << 54 { 0 } else { 1 };
    if (k0..=k1).contains(&exact) {
        Ok(())
    } else {
        Err(format!("segments {k0}..={k1} miss the exact segment {exact}"))
    }
}

#[test]
fn the_segment_selector_rounds_outward() {
    the_tie().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(<f64 as Num>::segments(1.0 / 3.0, 3), (1, 1), "the f64 instance reads fl(3f)");
}

/// The seven seeded faults of build item 4, each seen failing what the text says it fails: the
/// `f32` span, the stored `1 + σ²` and `fl₃₂(1/p)` fail (d); front and back swapped and the
/// frame's side and across swapped fail (c); `⌊f_lo s⌋` rounded to nearest fails the tie (not
/// (a): see [`the_tie`]); the hull dropped to the midpoint's branch fails (b).
#[test]
fn every_seeded_fault_of_item_4_fails() {
    let flesh = all_bodies();
    let none = Faults::default();
    let failed = |f: Faults, which: &str| -> bool {
        FAULTS.with(|c| c.set(f));
        let few = made(&flesh[..40].iter().chain(&flesh[flesh.len() - MADE_HERE - 2..]).cloned().collect::<Vec<_>>());
        let seen = match which {
            "d" => points(&few, 4_000, 7).oracle_off > 0,
            "c" => points(&few, 4_000, 7).worst_caro > SAME_AS_CARO,
            "b" => boxes(&few, 2, 9).is_err(),
            "tie" => the_tie().is_err(),
            _ => unreachable!(),
        };
        FAULTS.with(|c| c.set(Faults::default()));
        seen
    };
    for (name, f, which) in [
        ("the f32 span", Faults { span_f32: true, ..none }, "d"),
        ("the stored 1 + σ²", Faults { cap_one_f32: true, ..none }, "d"),
        ("fl32(1/p)", Faults { inv_f32: true, ..none }, "d"),
        ("front and back swapped", Faults { front_back_swapped: true, ..none }, "c"),
        ("side and across swapped", Faults { side_across_swapped: true, ..none }, "c"),
        ("⌊f_lo s⌋ rounded to nearest", Faults { segment_nearest: true, ..none }, "tie"),
        ("the hull dropped to the midpoint's branch", Faults { midpoint_branch: true, ..none }, "b"),
    ] {
        assert!(failed(f, which), "{name}: not seen failing ({which})");
    }
    // And with none set, each check passes on the same bodies.
    for which in ["d", "c", "b", "tie"] {
        assert!(!failed(none, which), "the check {which} fails with no fault");
    }
}

/// The bodies of the long boxes: the first ten of item 1's set, the median man and woman, the
/// legs (7.13's local divisor) and the aligned bones (a box in the world a box in the frame).
fn long_box_bodies() -> Vec<Body> {
    let all = all_bodies();
    made(&all[..10].iter().chain(&all[all.len() - MADE_HERE - 2..]).cloned().collect::<Vec<_>>())
}

/// **(b), long and thin**: at each selector of every bone part, a box long along the
/// selector's argument (the hull of a segment 2 mm and 2 cm long across it) and thin across
/// (a point on the aligned bones; the hull of the segment elsewhere), so that a branch the box
/// allows and the enclosure dropped leaves the `f64` instance outside (1 mm cubes hide it:
/// the spread across is wider than the dropped branch's difference). Along `t` across every
/// station (the piece, R3), each end (the cap, R9) and each knot (the segment, R11); along `v`
/// across `o_v` (front or back, R7). Where the enclosure is proved it holds the instance at 21
/// points of the segment. Returns the kinds met; `Err` names the first point outside.
fn long_boxes(bodies: &[Body], seed: u64) -> Result<std::collections::BTreeMap<&'static str, usize>, String> {
    let mut r = Rng(seed);
    let mut met = std::collections::BTreeMap::new();
    for b in bodies {
        for i in 0..b.numbers.len() {
            let PartNumbers::Bone(s) = &b.numbers[i] else { continue };
            let (o, fr, t0, t1, reach) = site(b, i);
            // (kind, the point's [t, u, v], the axis the segment runs along)
            let mut sites: Vec<(&'static str, D3, usize)> = Vec::new();
            let across = |r: &mut Rng| [r.range(-1.0, 1.0) * reach, r.range(-1.0, 1.0) * reach];
            for &(u, v) in &[(0.0, 0.6), (0.6, -0.3), (0.0, 0.0)] {
                let (u, v) = (u * reach, v * reach);
                for &t in &s.stations[1..s.count.saturating_sub(1).max(1)] {
                    sites.push(("station", [f64::from(t), u, v], 0));
                }
                for t in [t0, t1] {
                    sites.push(("end", [t, u, v], 0));
                }
            }
            if s.local {
                for (j, p) in s.pieces[..s.count.saturating_sub(1)].iter().enumerate() {
                    let (a, z) = (f64::from(s.stations[j]), f64::from(s.stations[j + 1]));
                    for k in 1..usize::from(p.sub.max(1)) {
                        // (On the axis too, where `ψ` is largest and the divisor's slope shows.)
                        let t = a + (z - a) * k as f64 / f64::from(p.sub.max(1));
                        let [u, v] = across(&mut r);
                        sites.push(("knot", [t, u, v], 0));
                        sites.push(("knot", [t, 0.0, 0.0], 0));
                    }
                }
            }
            if !s.plain {
                for _ in 0..3 {
                    let tau = r.range(t0, t1);
                    let mut j = 0;
                    while j + 2 < s.count && tau > f64::from(s.stations[j + 1]) {
                        j += 1;
                    }
                    let f = if s.count == 1 { 0.0 } else { ((tau - f64::from(s.stations[j])) / f64::from(s.stations[j + 1] - s.stations[j])).clamp(0.0, 1.0) };
                    let p = &s.pieces[j];
                    let u = cubic(p.ou, f) + r.range(-1.0, 1.0) * reach;
                    sites.push(("middle", [tau, u, cubic(p.ov, f)], 2));
                }
            }
            for (kind, l, axis) in sites {
                // Both ways, and (across a knot) one way past it: the segment's own spread.
                let reaches: &[(f64, f64)] = if kind == "knot" { &[(0.001, 0.001), (0.01, 0.01), (1e-6, 0.01), (0.01, 1e-6)] } else { &[(0.001, 0.001), (0.01, 0.01)] };
                for &(below, above) in reaches {
                    let half = below.max(above);
                    let (mut a, mut z) = (l, l);
                    a[axis] -= below;
                    z[axis] += above;
                    let (a, z) = (at(o, fr, a), at(o, fr, z));
                    let (lo, hi) = ([0, 1, 2].map(|c| a[c].min(z[c])), [0, 1, 2].map(|c| a[c].max(z[c])));
                    let bx = Iv3::new(lo, hi).expect("a box");
                    let e = b.parts.part(i, bx);
                    // (Over a box this long on a tilted bone an enclosure may be unbounded, a
                    // division by an interval that holds 0: "not proved", which holds anything,
                    // so it tests nothing and is not counted.)
                    if !proved(e) {
                        *met.entry("not proved").or_insert(0) += 1;
                        continue;
                    }
                    *met.entry(kind).or_insert(0) += 1;
                    for q in 0..=20 {
                        let y = [0, 1, 2].map(|c| (a[c] + (z[c] - a[c]) * f64::from(q) / 20.0).clamp(lo[c], hi[c]));
                        let v = b.parts.part_f64(i, y);
                        if !e.contains(v) {
                            return Err(format!("(b) f64 instance {v} at {y:?} outside the long box's {e:?} (part {i}, across a {kind}, {half} m each way)"));
                        }
                    }
                }
            }
        }
    }
    Ok(met)
}

/// (b) over long thin boxes across every selector: the stations, the ends, the knots and
/// `v = o_v`.
#[test]
fn a_long_thin_box_across_each_selector_holds_the_f64_instance() {
    let met = long_boxes(&long_box_bodies(), 0x10_96).unwrap_or_else(|e| panic!("{e}"));
    for kind in ["station", "end", "knot", "middle"] {
        assert!(met.get(kind).copied().unwrap_or(0) > 0, "no long box across a {kind}: {met:?}");
    }
}

/// One seeded fault for each branch a selector can drop (R3's first and last piece, R7's front
/// and back, R9's tail cap), each seen failing the long boxes; with none, they pass on the same
/// bodies. **R11's segments are not held here:** a first or last segment dropped was not seen
/// failing at 17,712 knot boxes of these bodies (both ways and one way past the knot, 1 mm to
/// 3 cm, on the axis and off it; 2026-12-06): the dropped branch differs from the kept one's
/// extension by the divisor's kink times the distance, which stayed under the enclosure's own
/// spread over the box. Only the midpoint fault and [`the_tie`] hold that selector. (R9's head side is not among them: where a box
/// straddles `t_J` and the tail's branch is taken, that branch at a point of the shaft reads `t`
/// held to `t_J`, `ε = 0`, `n = n_s`: the head side's own value. Dropping it changes no
/// enclosure, so no test can hold it and it is not a fault.)
#[test]
fn every_dropped_branch_fails_a_long_box() {
    let none = Faults::default();
    let failed = |f: Faults| -> bool {
        FAULTS.with(|c| c.set(f));
        let seen = long_boxes(&long_box_bodies(), 0x10_96).is_err();
        FAULTS.with(|c| c.set(Faults::default()));
        seen
    };
    for (name, f) in [
        ("R3's first piece dropped", Faults { first_piece_dropped: true, ..none }),
        ("R3's last piece dropped", Faults { last_piece_dropped: true, ..none }),
        ("R7's front dropped", Faults { front_dropped: true, ..none }),
        ("R7's back dropped", Faults { back_dropped: true, ..none }),
        ("R9's tail cap dropped", Faults { tail_cap_dropped: true, ..none }),
    ] {
        assert!(failed(f), "{name}: not seen failing a long box");
    }
    assert!(!failed(none), "the long boxes fail with no fault");
}


/// R11's upper end (review 3, finding 3): the last segment is `⌊↑(f_hi s)⌋`, so an argument
/// that reaches past a knot holds the segment beyond it. `f = [0.3, 0.4]` at `s = 3`: `3f` runs
/// from about 0.9 to about 1.2, segments 0 and 1. `f_hi` one ulp past the knot `1/4` at `s = 4`
/// (exact: `4 f_hi = 1 + 2⁻⁵⁰ > 1`) holds segment 1, from `f_lo = 0.1` in segment 0.
fn the_upper_end() -> Result<(), String> {
    let iv = |lo: f64, hi: f64| Iv::new(lo, hi).expect("an interval");
    let got = <Iv as Num>::segments(iv(0.3, 0.4), 3);
    if got != (0, 1) {
        return Err(format!("[0.3, 0.4] at 3: segments {got:?}, not (0, 1)"));
    }
    let (k0, k1) = <Iv as Num>::segments(iv(0.1, 0.25f64.next_up()), 4);
    if !(k0 == 0 && k1 >= 1) {
        return Err(format!("[0.1, 1/4 + ulp] at 4: segments {k0}..={k1} miss segment 1"));
    }
    Ok(())
}

#[test]
fn the_segment_selector_holds_its_upper_end() {
    the_upper_end().unwrap_or_else(|e| panic!("{e}"));
    FAULTS.with(|c| c.set(Faults { segment_last_dropped: true, ..Faults::default() }));
    let got = the_upper_end();
    FAULTS.with(|c| c.set(Faults::default()));
    assert!(got.is_err(), "the last segment dropped: not seen");
}
