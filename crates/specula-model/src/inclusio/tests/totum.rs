//! Build item 5 (DISTANCE_FIELDS.md 7.15): the body's enclosure held as the text prescribes, on
//! `value` (culled) and `whole` (every part): (a) the `f64` instance and both enclosures meet at
//! points (the instance's joins are I4 on its own points, `totum`'s module doc), every
//! enclosure proved; (b) boxes of 1 mm straddling each selector (the cull's edge, a seam's
//! reach, a join of width 0, a boundary of two groups) meet the instance at 508 points each;
//! (c) caro's `f32` `value` and `whole` within a tolerance of the enclosure's middle; (d) an
//! independent `f64` oracle with the exact derived numbers within `64 u₆₄` of the scale; the
//! median man and woman among the bodies; and the four seeded faults, each seen failing (a).
//! No test asks an enclosure to hold caro's `f32` value.

use super::super::totum::{with_faults, Faults};
use super::pars::{all_bodies, at, body, d3, dot, near, oracle, site, sub, unit, Body as Pieces, D3, U64};
use super::{blend64, bodies, Rng};
use crate::caro::{joints_of, Bone, Flesh, Swell};
use crate::inclusio::{crossed_joins, proved, Body};
use specula_core::intervallum::{Iv, Iv3};

/// (c)'s tolerance, a share of `|x|₁ + W`: five times the worst measured, `3.21e-8` (both
/// `value` and `whole`) over the 200,362 points of (a) (2026-12-06; 2⁻¹⁷, the text's bound, is
/// `7.6e-6`).
const SAME_AS_CARO: f64 = 5.0 * 3.21e-8;

/// One body: its flesh, its enclosure and what the oracle reads.
struct Whole {
    pieces: Pieces,
    body: Body,
}

fn whole(flesh: Flesh) -> Whole {
    Whole { body: Body::of(&flesh).expect("a body with no named group is enclosed"), pieces: body(flesh) }
}

fn flesh(w: &Whole) -> &Flesh {
    &w.pieces.flesh
}

/// A leg (thigh and shin) whose knee is a seam of width 0, with a swell on the thigh (its own
/// group, beside the leg's): the join of width 0 and a boundary of two groups.
fn leg_of_width_zero() -> Flesh {
    let thigh = Bone { forms: Vec::new(), head: [0.0, 0.9, 0.0], tail: [0.0, 0.45, 0.0], side: None, square: 2.0, sections: vec![[0.0, 0.08, 0.08], [1.0, 0.05, 0.05]] };
    let shin = Bone { forms: Vec::new(), head: [0.0, 0.45, 0.0], tail: [0.0, 0.05, 0.02], side: None, square: 3.0, sections: vec![[0.0, 0.05, 0.05], [1.0, 0.035, 0.035]] };
    let bones = vec![thigh, shin];
    let joints: Vec<_> = joints_of(&bones, &[None, Some(0)]).into_iter().map(|mut j| {
        j.smooth = Some(0.0);
        j
    }).collect();
    let swell = Swell { bone: 0, at: [0.4, 0.05, 0.0], radii: [0.06, 0.04, 0.04] };
    Flesh::jointed(&bones, &[swell], 0.02, 0.04, &joints).expect("a leg of width 0 at the knee")
}

/// The bodies of item 5: the median man and woman, every random body of item 1's set with a
/// seam, the item-4 legs (seamed) and [`leg_of_width_zero`].
fn the_bodies() -> Vec<Whole> {
    let mut out: Vec<Flesh> = bodies().into_iter().rev().take(2).collect();
    out.extend(all_bodies().into_iter().filter(|f| f.seams() > 0));
    out.push(leg_of_width_zero());
    out.into_iter().map(whole).collect()
}

/// **(d)'s oracle**: `E` in `f64` apart from the code under test: the parts' oracle (item 4's,
/// exact derived numbers), each seam's width with its normal made a unit in `f64`, caro's join
/// in `f64` ([`blend64`]) for every join, over every part and every seam.
fn oracle_body(w: &Whole, x: D3) -> f64 {
    let f = flesh(w);
    let n = f.parts();
    let values: Vec<f64> = (0..n).map(|i| oracle(&w.pieces.numbers[i], w.pieces.facts[i], x)).collect();
    let k = f64::from(f.smooth());
    let g = if f.seams() == 0 {
        blend64(&values, k)
    } else {
        let mut width = vec![k; n];
        for (g, slot) in width.iter_mut().enumerate() {
            let mut each = vec![k];
            for j in 0..f.seams() {
                let s = f.seam_numbers(j);
                if usize::from(s.group) != g {
                    continue;
                }
                let nu = unit(d3(f.seam_normal(j)));
                let d = sub(x, d3(s.centre));
                let z = dot(d, nu);
                let rho = (dot(d, d) - z * z).max(0.0).sqrt();
                let (dz, dr) = ((z.abs() - f64::from(s.half)).max(0.0), (rho - f64::from(s.radius)).max(0.0));
                let dd = (dz * dz + dr * dr).sqrt();
                let soft = f64::from(s.soft);
                let phi = if dd < soft { dd * dd / (2.0 * soft) } else { dd - 0.5 * soft };
                each.push(f64::from(s.width) + 0.5 * phi);
            }
            if each.len() > 1 {
                *slot = blend64(&each, k / 8.0).max(0.0);
            }
        }
        let outer: Vec<f64> = (0..n)
            .filter_map(|g| {
                let inner: Vec<f64> = (0..n).filter(|&i| usize::from(f.part_group(i)) == g).map(|i| values[i]).collect();
                (!inner.is_empty()).then(|| blend64(&inner, width[g]))
            })
            .collect();
        blend64(&outer, k)
    };
    g.min(f64::from(f.keep())) / f64::from(f.divisor())
}

/// Whether two intervals share a number.
fn meet(a: Iv, b: Iv) -> bool {
    a.lo() <= b.hi() && b.lo() <= a.hi()
}

fn scale(w: &Whole, x: D3) -> f64 {
    x.iter().map(|c| c.abs()).sum::<f64>() + f64::from(flesh(w).scale())
}

/// Constructed points of a body, each with its kind: on the cull's edge of every part (its
/// capsule term at `ε`), about every seam (its disc's rim, the softening's end, and where its
/// width reaches `K + K/8`, past which it changes nothing: where caro's ball does its work),
/// and on the boundary of two groups (two parts of different groups at about one value).
fn constructed(r: &mut Rng, w: &Whole) -> Vec<(D3, &'static str)> {
    let f = flesh(w);
    let (t, k) = (f64::from(f.keep()), f64::from(f.smooth()));
    let eps = t + if f.seams() == 0 { 1.5 } else { 3.5 } * k;
    let mut out = Vec::new();
    for i in 0..f.parts() {
        let (o, fr, t0, t1, reach) = site(&w.pieces, i);
        let a = r.range(0.0, std::f64::consts::TAU);
        let along = r.range(t0, t1);
        let off = reach + eps;
        out.push((at(o, fr, [along, off * specula_core::dmath::cos_f64(a), off * specula_core::dmath::sin_f64(a)]), "cull edge"));
    }
    for j in 0..f.seams() {
        let s = f.seam_numbers(j);
        let nu = unit(d3(f.seam_normal(j)));
        // A direction square to the normal.
        let any = if nu[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let a = unit(sub(any, nu.map(|c| c * dot(any, nu))));
        let c = d3(s.centre);
        let (half, radius, soft) = (f64::from(s.half), f64::from(s.radius), f64::from(s.soft));
        // Where `width + Λ φ(d) = K + K/8` (φ past the softening, or under it).
        let target = (1.125 * k - f64::from(s.width)) / 0.5;
        let d_far = if target >= 0.5 * soft { target + 0.5 * soft } else { (2.0 * soft * target.max(0.0)).sqrt() };
        for (rim, kind) in [(radius, "seam rim"), (radius + soft, "seam softening"), (radius + d_far, "seam reach")] {
            let z = r.range(-half, half);
            out.push(([0, 1, 2].map(|q| c[q] + a[q] * rim + nu[q] * z), kind));
        }
        out.push((c, "seam centre"));
    }
    for i in 0..f.parts() {
        for j in i + 1..f.parts() {
            if f.part_group(i) == f.part_group(j) {
                continue;
            }
            let (oi, oj) = (site(&w.pieces, i).0, site(&w.pieces, j).0);
            if dot(sub(oi, oj), sub(oi, oj)) > 0.09 {
                continue;
            }
            let best = (0..=64)
                .map(|s| {
                    let p = [0, 1, 2].map(|q| oi[q] + (oj[q] - oi[q]) * f64::from(s) / 64.0);
                    let (vi, vj) = (w.body.parts().part_f64(i, p), w.body.parts().part_f64(j, p));
                    ((vi - vj).abs() + vi.abs(), p)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, p)) = best {
                out.push((p, "group boundary"));
            }
        }
    }
    out
}

#[derive(Default)]
struct Measured {
    points: u64,
    /// (a): an enclosure that does not meet the instance, or does not meet the other.
    apart: u64,
    unproved: u64,
    oracle_off: u64,
    widest: f64,
    widest_share: f64,
    worst_value: f64,
    worst_whole: f64,
    first: Option<String>,
}

fn fail(m: &mut Measured, what: String) {
    if m.first.is_none() {
        m.first = Some(what);
    }
}

/// (a), (c), (d) at one point (an `f32` point, where caro reads too).
fn look(m: &mut Measured, w: &Whole, x32: [f32; 3], kind: &str) {
    m.points += 1;
    let x = d3(x32);
    let (ev, ew, inst) = (w.body.value_at(x), w.body.whole_at(x), w.body.instance(x));
    if !(proved(ev) && proved(ew) && proved(inst)) {
        m.unproved += 1;
        fail(m, format!("(a) not proved at {x:?} ({kind}): value {ev:?}, whole {ew:?}, instance {inst:?}"));
        return;
    }
    if !(meet(ev, inst) && meet(ew, inst) && meet(ev, ew)) {
        m.apart += 1;
        fail(m, format!("(a) at {x:?} ({kind}): value {ev:?}, whole {ew:?}, instance {inst:?}"));
    }
    let sc = scale(w, x);
    m.widest = m.widest.max(ev.width()).max(ew.width());
    m.widest_share = m.widest_share.max(ev.width().max(ew.width()) / sc);
    let o = oracle_body(w, x);
    let pad = 64.0 * U64 * sc;
    for e in [ev, ew] {
        if !(e.lo() - pad <= o && o <= e.hi() + pad) {
            m.oracle_off += 1;
            fail(m, format!("(d) oracle {o} outside {e:?} widened by {pad:e} at {x:?} ({kind})"));
        }
    }
    m.worst_value = m.worst_value.max((f64::from(flesh(w).value(x32)) - ev.mid()).abs() / sc);
    m.worst_whole = m.worst_whole.max((f64::from(flesh(w).whole(x32)) - ew.mid()).abs() / sc);
}

/// (a), (c), (d) at `count` random points near the bodies' parts and every constructed point.
/// Generates points deterministically in exact sequence order, evaluates across worker threads
/// when large, and merges statistics in exact index order.
#[allow(clippy::disallowed_methods, reason = "test harness evaluates independent points by index and merges in exact index order")]
fn points(all: &[Whole], count: usize, seed: u64) -> Measured {
    let mut r = Rng(seed);
    let mut items: Vec<(usize, [f32; 3], &'static str)> = Vec::with_capacity(count + 256);
    for q in 0..count {
        let wi = q % all.len();
        let w = &all[wi];
        let i = r.pick(flesh(w).parts());
        let x = near(&mut r, &w.pieces, i).map(|c| c as f32);
        items.push((wi, x, "near"));
    }
    for (wi, w) in all.iter().enumerate() {
        for (x, kind) in constructed(&mut r, w) {
            items.push((wi, x.map(|c| c as f32), kind));
        }
    }
    if items.len() < 16_000 {
        let mut m = Measured::default();
        for &(wi, x, kind) in &items {
            look(&mut m, &all[wi], x, kind);
        }
        return m;
    }
    let n_threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
    let chunk = items.len().div_ceil(n_threads).max(1);
    let partials: Vec<(Measured, u64)> = std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk)
            .map(|slice| {
                scope.spawn(move || {
                    let crossed_before = crossed_joins();
                    let mut local = Measured::default();
                    for &(wi, x, kind) in slice {
                        look(&mut local, &all[wi], x, kind);
                    }
                    (local, crossed_joins() - crossed_before)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("worker")).collect()
    });
    let mut m = Measured::default();
    for (p, dc) in partials {
        assert_eq!(dc, 0, "a join's ends crossed on unfaulted input");
        m.points += p.points;
        m.apart += p.apart;
        m.unproved += p.unproved;
        m.oracle_off += p.oracle_off;
        m.widest = m.widest.max(p.widest);
        m.widest_share = m.widest_share.max(p.widest_share);
        m.worst_value = m.worst_value.max(p.worst_value);
        m.worst_whole = m.worst_whole.max(p.worst_whole);
        if m.first.is_none() {
            m.first = p.first;
        }
    }
    m
}

/// **(b)**: a 1 mm box about each constructed point; `value`'s and `whole`'s enclosures over it
/// meet the instance at its eight corners and 500 points inside. Returns the kinds met.
fn boxes(all: &[Whole], seed: u64) -> Result<std::collections::BTreeMap<&'static str, usize>, String> {
    let mut r = Rng(seed);
    let mut met = std::collections::BTreeMap::new();
    let h = 0.0005;
    for w in all {
        for (x, kind) in constructed(&mut r, w) {
            *met.entry(kind).or_insert(0) += 1;
            let bx = Iv3::new([x[0] - h, x[1] - h, x[2] - h], [x[0] + h, x[1] + h, x[2] + h]).expect("a box");
            let (ev, ew) = (w.body.value(bx), w.body.whole(bx));
            if !(proved(ev) && proved(ew)) {
                return Err(format!("(b) not proved over the box about {x:?} ({kind}): {ev:?}, {ew:?}"));
            }
            for q in 0..508 {
                let y = if q < 8 { [0, 1, 2].map(|c| x[c] + if q >> c & 1 == 1 { h } else { -h }) } else { [0, 1, 2].map(|c| x[c] + r.range(-h, h)) };
                let inst = w.body.instance(y);
                if !proved(inst) {
                    return Err(format!("(b) instance not proved at {y:?} ({kind}): {inst:?}"));
                }
                if !(meet(ev, inst) && meet(ew, inst)) {
                    return Err(format!("(b) instance {inst:?} at {y:?} apart from the box's {ev:?} / {ew:?} ({kind})"));
                }
            }
        }
    }
    Ok(met)
}

/// (a), (c), (d) at 100,000 points near the median man and woman and the seamed bodies (and at
/// every constructed point): the instance and both enclosures meet, every enclosure proved;
/// caro's `value` and `whole` within [`SAME_AS_CARO`]; the oracle within `64 u₆₄` of the scale.
#[test]
fn the_bodys_enclosure_holds_its_f64_instance_caro_and_the_oracle() {
    let all = the_bodies();
    assert!(all.len() > 4 && all.iter().skip(2).all(|w| flesh(w).seams() > 0), "the seamed bodies");
    let crossed = crossed_joins();
    let m = points(&all, 100_000, 0x7_07_A1);
    assert_eq!(crossed_joins(), crossed, "a join's ends crossed on unfaulted input");
    assert!(m.first.is_none(), "{} ({} apart, {} unproved, {} off the oracle of {})", m.first.unwrap_or_default(), m.apart, m.unproved, m.oracle_off, m.points);
    assert!(
        m.worst_value <= SAME_AS_CARO && m.worst_whole <= SAME_AS_CARO && SAME_AS_CARO <= 1.0 / 131_072.0,
        "|F − mid[E]| reached {:e} (value) and {:e} (whole) of |x|₁ + W (allowed {SAME_AS_CARO:e})",
        m.worst_value,
        m.worst_whole
    );
    assert!(m.widest_share < 1e-12, "an enclosure {:e} of its scale wide ({:e} m)", m.widest_share, m.widest);
}

/// (b): boxes straddling each selector of the body: the cull's edge, a seam's rim, softening
/// and reach, its centre, a join of width 0 (the knee of [`leg_of_width_zero`]) and a
/// boundary of two groups.
#[test]
fn a_box_straddling_each_selector_of_the_body_meets_the_f64_instance() {
    let all = the_bodies();
    let crossed = crossed_joins();
    let met = boxes(&all, 0xB0_7E5).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(crossed_joins(), crossed, "a join's ends crossed on unfaulted input");
    for kind in ["cull edge", "seam rim", "seam softening", "seam reach", "seam centre", "group boundary"] {
        assert!(met.get(kind).copied().unwrap_or(0) > 0, "no box about a {kind}: {met:?}");
    }
    // The join of width 0: the knee's seam has width 0, so its group's width holds 0 there.
    let leg = all.last().expect("the leg");
    assert!(flesh(leg).seams() == 1 && flesh(leg).seam_numbers(0).width == 0.0, "the knee's seam is of width 0");
}

/// T12: an enclosure with an unbounded end is "not proved", never a side and never NaN. (Over
/// any box `E` is bounded, held at `T` above and by the parts' capsules below, so an unbounded
/// box still proves; what does not is a part's enclosure unbounded, as a division by an interval
/// holding 0 can give: such a value is joined here, on a body with seams and one without.)
#[test]
fn an_unbounded_reading_is_not_proved() {
    let all = the_bodies();
    let plain = whole(super::pars::all_bodies().pop().expect("an aligned bone"));
    for w in [&all[0], &plain] {
        let n = flesh(w).seams();
        let widths = vec![Iv::point(0.01); n];
        for values in [vec![(Iv::ENTIRE, 0u8)], vec![(Iv::point(0.01), 0u8), (Iv::new(f64::NEG_INFINITY, 0.02).expect("an interval"), 0u8)]] {
            let e = w.body.combine(&values, &widths, Faults::default());
            assert!(!proved(e), "an unbounded part's value read {e:?}");
            assert!(!e.lo().is_nan() && !e.hi().is_nan(), "NaN in {e:?}");
        }
    }
    // An unbounded box proves: E is bounded there.
    let x = Iv3([Iv::ENTIRE, Iv::point(0.5), Iv::point(0.0)]);
    assert!(proved(all[0].body.whole(x)), "E over an unbounded box is bounded");
}

/// The four seeded faults of build item 5, each seen failing (a): the cull at `T`, seam 0 left
/// out, the divisor dropped, two groups' widths exchanged; with none, (a) passes on the same.
#[test]
fn every_seeded_fault_of_item_5_fails() {
    let all = the_bodies();
    let none = Faults::default();
    let apart = |f: Faults| -> u64 {
        with_faults(f, || points(&all, 10_000, 11).apart)
    };
    for (name, f) in [
        ("the cull at T", Faults { cull_at_keep: true, ..none }),
        ("a seam left out", Faults { seam_left_out: true, ..none }),
        ("the divisor dropped", Faults { divisor_dropped: true, ..none }),
        ("two groups' widths exchanged", Faults { widths_exchanged: true, ..none }),
    ] {
        assert!(apart(f) > 0, "{name}: not seen failing (a)");
    }
    let crossed = crossed_joins();
    assert_eq!(apart(none), 0, "(a) fails with no fault");
    assert_eq!(crossed_joins(), crossed, "a join's ends crossed on unfaulted input");
}

/// **(b) long and thin across the cull**: for each part of the median man and woman and of the
/// last three seamed bodies, a box long along the capsule term (the hull of a radial segment
/// from half the part's reach to 1 mm past the cull's edge `ε`) and thin across. `value` and
/// `whole` are proved and meet the instance at 41 points of the segment. `Err` names the first
/// that does not.
fn long_cull_boxes(all: &[Whole], seed: u64) -> Result<usize, String> {
    let mut r = Rng(seed);
    let mut count = 0;
    for w in all.iter().take(2).chain(all.iter().rev().take(3)) {
        let f = flesh(w);
        let eps = f64::from(f.keep()) + if f.seams() == 0 { 1.5 } else { 3.5 } * f64::from(f.smooth());
        for i in 0..f.parts() {
            let (o, fr, t0, t1, reach) = site(&w.pieces, i);
            let ang = r.range(0.0, std::f64::consts::TAU);
            let (c, s) = (specula_core::dmath::cos_f64(ang), specula_core::dmath::sin_f64(ang));
            let along = r.range(t0, t1);
            let (a, z) = (at(o, fr, [along, 0.5 * reach * c, 0.5 * reach * s]), at(o, fr, [along, (reach + eps + 0.001) * c, (reach + eps + 0.001) * s]));
            let (lo, hi) = ([0, 1, 2].map(|q| a[q].min(z[q])), [0, 1, 2].map(|q| a[q].max(z[q])));
            let bx = Iv3::new(lo, hi).expect("a box");
            let (ev, ew) = (w.body.value(bx), w.body.whole(bx));
            if !(proved(ev) && proved(ew)) {
                return Err(format!("(b) not proved over the long box {lo:?} to {hi:?} (part {i}): {ev:?}, {ew:?}"));
            }
            count += 1;
            for q in 0..=40 {
                let y = [0, 1, 2].map(|k| (a[k] + (z[k] - a[k]) * f64::from(q) / 40.0).clamp(lo[k], hi[k]));
                let inst = w.body.instance(y);
                if !(proved(inst) && meet(ev, inst) && meet(ew, inst)) {
                    return Err(format!("(b) instance {inst:?} at {y:?} apart from the long box's {ev:?} / {ew:?} (part {i})"));
                }
            }
        }
    }
    Ok(count)
}

/// (b) across the cull's edge, long along the capsule term; and its seeded fault, the cull
/// read at the term's high end (the kept branch dropped), seen failing there.
#[test]
fn a_long_box_across_the_cull_meets_the_f64_instance() {
    let all = the_bodies();
    let crossed = crossed_joins();
    let n = long_cull_boxes(&all, 0xC0_11).unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 0, "no long box across the cull");
    assert_eq!(crossed_joins(), crossed, "a join's ends crossed on unfaulted input");
    let seen = with_faults(Faults { cull_at_high_end: true, ..Faults::default() }, || long_cull_boxes(&all, 0xC0_11).is_err());
    assert!(seen, "the cull at the capsule term's high end: not seen failing a long box");
}

/// **What a reading costs** (DISTANCE_FIELDS.md 7.15, build item 9): [`Body::value`] (culled)
/// and [`Body::whole`] at 2,000 points near the parts of the median man and of the median
/// woman (a part drawn, a place along it and up to twice its reach off its axis). The budgets
/// are five times the quiet measurement (named beside each); the figures are in the message,
/// which shows only on a failure.
#[test]
#[allow(clippy::disallowed_methods, reason = "a measurement of this build's speed, outside every result: timed from outside the code timed")]
fn a_reading_of_the_median_bodies_is_within_its_budget() {
    use std::time::{Duration, Instant};
    let people: Vec<Whole> = bodies().into_iter().rev().take(2).map(whole).collect();
    let mut said = String::new();
    let mut worst = [Duration::ZERO; 2];
    for (w, name) in people.iter().zip(["woman", "man"]) {
        let mut r = Rng(0xbb67_ae85);
        let n = flesh(w).parts();
        let xs: Vec<D3> = (0..2_000)
            .map(|_| {
                let i = ((r.unit() * n as f64) as usize).min(n - 1);
                let (o, fr, t0, t1, reach) = site(&w.pieces, i);
                let a = r.range(0.0, std::f64::consts::TAU);
                let off = r.range(0.0, 2.0 * reach);
                let along = r.range(t0 - reach, t1 + reach);
                at(o, fr, [along, off * specula_core::dmath::cos_f64(a), off * specula_core::dmath::sin_f64(a)])
            })
            .collect();
        let mut took = [Duration::ZERO; 2];
        for (k, culled) in [true, false].into_iter().enumerate() {
            let start = Instant::now();
            let mut proved_count = 0usize;
            for &x in &xs {
                let e = if culled { w.body.value_at(x) } else { w.body.whole_at(x) };
                proved_count += usize::from(proved(std::hint::black_box(e)));
            }
            took[k] = start.elapsed();
            assert!(proved_count > 0, "{name}: no reading proved");
        }
        let per = |d: Duration| d.as_secs_f64() * 1e6 / xs.len() as f64;
        said += &format!("{name}: value {:.1} us, whole {:.1} us a reading; ", per(took[0]), per(took[1]));
        worst = [worst[0].max(took[0]), worst[1].max(took[1])];
    }
    // Measured quiet (2026-12-06, this machine, the test profile): value 40.7 to 48.1 us a
    // reading, whole 93.1 to 99.7 us (before the cost slice 71.2 to 77.8 and 213.4 to 216.3):
    // 2,000 readings at most 96 ms and 200 ms; the budgets five times those.
    assert!(worst[0] < specula_core::speed_budget(Duration::from_millis(480)), "{said}");
    assert!(worst[1] < specula_core::speed_budget(Duration::from_millis(1000)), "{said}");
}
