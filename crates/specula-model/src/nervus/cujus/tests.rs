//! The rule's calibration (NERVUS.md, "Whose surface"). In closed form: two round bones end to
//! end, bent a right angle at their joint, joined at one level with width `K`, the labels asked
//! along the first bone's surface toward the joint, where the second's value is known exactly.
//! Grouped: a fork whose trunk and one limb are a group of two and whose other limb is alone,
//! every certain label held against the join itself (the parts it says have no share removed).

use super::{with_faults, Faults, Rule, Whose};
use crate::caro::{Bone, Flesh};

const R: f32 = 0.05;
const K: f32 = 0.02;
const DELTA: f64 = 1.0e-3;

fn round(head: [f32; 3], tail: [f32; 3]) -> Bone {
    Bone { head, tail, side: None, square: 2.0, sections: vec![[0.0, R, R], [1.0, R, R]], forms: Vec::new() }
}

/// Bone 0 along Z from the origin to 0.4 m; bone 1 from its tail along X, 0.4 m. No joint is
/// given, so the body has no seam and joins at one level everywhere.
fn body() -> Flesh {
    Flesh::new(&[round([0.0; 3], [0.0, 0.0, 0.4]), round([0.0, 0.0, 0.4], [0.4, 0.0, 0.4])], &[], K, 0.05).unwrap_or_else(|e| panic!("{e}"))
}

/// The point on bone 0's surface toward bone 1, `s` metres below the joint: bone 0 reads 0 there
/// and bone 1 reads `s − R` (its axis is `s` away, square to it).
fn point(s: f64) -> [f32; 3] {
    [R, 0.0, (0.4 - s) as f32]
}

/// What (i) to (iii) say at `s`, with the slack read there: own from `R + K + 2(δ + σ)` up,
/// another's from `R − K − 2(δ + σ)` down, joined between.
fn predicted(f: &Flesh, s: f64) -> (Whose, f64, f64) {
    let margin = 2.0 * (DELTA + f64::from(f.slack(point(s))));
    let (k, r) = (f64::from(K), f64::from(R));
    let (own_from, another_to) = (r + k + margin, r - k - margin);
    let w = if s >= own_from {
        Whose::Own
    } else if s <= another_to {
        Whose::Another
    } else {
        Whose::Joined
    };
    (w, own_from, another_to)
}

/// Runs the case: the values match their closed form within the slack, every label on a grid of
/// half a millimetre from 2 mm to 0.2 m (save within 10 µm of a boundary) is the predicted one, and
/// the labels flip within 10 µm of each boundary. `Err` names the first point that fails.
fn case() -> Result<(), String> {
    let f = body();
    let mut rule = Rule::of(&f, 0).ok_or("no flesh for bone 0")?;
    for i in 4..=400 {
        let s = f64::from(i) * 5.0e-4;
        let x = point(s);
        let sigma = f64::from(f.slack(x));
        let (v0, v1) = (f64::from(f.part_field(0, x)), f64::from(f.part_field(1, x)));
        let truth1 = (0.4 - f64::from(x[2])) - f64::from(R);
        if v0.abs() > sigma || (v1 - truth1).abs() > sigma {
            return Err(format!("at s {s}: the parts read {v0:e} and {v1:e} against 0 and {truth1:e} (slack {sigma:e})"));
        }
        let (want, own_from, another_to) = predicted(&f, s);
        if (s - own_from).abs() < 1.0e-5 || (s - another_to).abs() < 1.0e-5 {
            continue;
        }
        let got = rule.label(x, DELTA);
        if got.whose != want {
            return Err(format!("at s {s}: {:?}, predicted {want:?} (own from {own_from}, another's to {another_to})", got.whose));
        }
        if want != Whose::Own && got.part != 1 {
            return Err(format!("at s {s}: names part {}, not bone 1", got.part));
        }
    }
    let (_, own_from, another_to) = predicted(&f, 0.05);
    for (b, below, above) in [(own_from, Whose::Joined, Whose::Own), (another_to, Whose::Another, Whose::Joined)] {
        let (lo, hi) = (rule.label(point(b - 1.0e-5), DELTA).whose, rule.label(point(b + 1.0e-5), DELTA).whose);
        if (lo, hi) != (below, above) {
            return Err(format!("at the boundary {b}: {lo:?} below and {hi:?} above, predicted {below:?} and {above:?}"));
        }
    }
    Ok(())
}

#[test]
fn two_bones_end_to_end_are_labelled_where_the_join_predicts() {
    if let Err(why) = case() {
        panic!("{why}");
    }
}

/// The width halved and the margin dropped each fail the case.
#[test]
fn every_seeded_fault_of_the_rule_fails_its_case() {
    for (name, faults) in [("width halved", Faults { half_width: true, ..Faults::default() }), ("margin dropped", Faults { no_margin: true, ..Faults::default() })] {
        let got = with_faults(faults, case);
        assert!(got.is_err(), "the seed '{name}' passed the case");
    }
}

/// A small deterministic generator for the grouped case's points.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    /// A point of the unit ball, by rejection.
    fn ball(&mut self) -> [f64; 3] {
        loop {
            let v = [2.0 * self.next() - 1.0, 2.0 * self.next() - 1.0, 2.0 * self.next() - 1.0];
            if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] <= 1.0 {
                return v;
            }
        }
    }
    /// A unit direction.
    fn unit(&mut self) -> [f64; 3] {
        loop {
            let v = self.ball();
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l > 0.1 {
                return v.map(|c| c / l);
            }
        }
    }
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    a.map(|c| c / l)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn f32s(a: [f64; 3]) -> [f32; 3] {
    a.map(|c| c as f32)
}

/// The fork (review 2 of the rule): a trunk, bone 0, up `Z` 0.4 m (r 5 cm); a limb alone, bone 1,
/// from its tail along `+X` 0.4 m (r 3 cm); a second limb, bone 2, from the same point toward
/// `(−0.3, 0, 0.2)` (r 4 to 3.5 cm), joined to the trunk with its own width `0.9 K`, so that bones
/// 0 and 2 are a group of two and bone 1 is alone; the body's width `k`, keep 5 cm.
fn fork(k: f32) -> (Flesh, Vec<Bone>) {
    let taper = |head: [f32; 3], tail: [f32; 3], r0: f32, r1: f32| Bone { head, tail, side: None, square: 2.0, sections: vec![[0.0, r0, r0], [1.0, r1, r1]], forms: Vec::new() };
    let bones = vec![taper([0.0; 3], [0.0, 0.0, 0.4], 0.05, 0.05), taper([0.0, 0.0, 0.4], [0.4, 0.0, 0.4], 0.03, 0.03), taper([0.0, 0.0, 0.4], [-0.3, 0.0, 0.6], 0.04, 0.035)];
    let mut joints = crate::caro::joints_of(&bones, &[None, Some(0), Some(0)]);
    for j in joints.iter_mut() {
        if j.bones.contains(&2) && j.bones.contains(&0) {
            j.smooth = Some(0.9 * k);
        }
    }
    let f = Flesh::jointed(&bones, &[], k, 0.05, &joints).unwrap_or_else(|e| panic!("{e}"));
    (f, bones)
}

/// The grouped case: at points near the fork's surface round its joint (each bone's stations
/// within about 0.2 m of the joint, 48 rays each, half in the plane square to the bone and half
/// in random directions, each bisected to the surface; a point within `0.9 δ` of it, `δ` 0.1 and
/// 1 mm), every certain label is held against the join itself: at the surface point and 24
/// points of the label's `δ`-ball the body's join with the parts the label says have no share
/// set out of reach (the parts outside the bone's own for own, the bone's own for another's) is
/// the full join, bit for bit. `K` 2 and 4 cm. `Ok` gives the certain labels checked (own,
/// another's); `Err` the count of points that fail and the first.
fn grouped_case() -> Result<(usize, usize), String> {
    let mut rng = Rng(0x5eed_1234);
    let (mut owns, mut anothers, mut bad, mut first) = (0usize, 0usize, 0usize, None::<String>);
    for k in [0.02f32, 0.04] {
        let (f, bones) = fork(k);
        if f.seams() == 0 || f.part_group(0) != f.part_group(2) || f.part_group(1) == f.part_group(0) {
            return Err(format!("K {k}: the fork's groups are not {{0, 2}} and {{1}} ({} seams)", f.seams()));
        }
        for (bi, b) in bones.iter().enumerate() {
            let mut rule = Rule::of(&f, bi).ok_or("a bone with no flesh")?;
            let own: Vec<bool> = (0..f.parts()).map(|i| f.part_bone(i) == bi).collect();
            let (outside, inside) = (|i: usize| !own[i], |i: usize| own[i]);
            let (h, tl) = (b.head.map(f64::from), b.tail.map(f64::from));
            let e = unit([tl[0] - h[0], tl[1] - h[1], tl[2] - h[2]]);
            let s = unit(cross(e, if e[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }));
            let w = cross(e, s);
            // The stations nearest the joint: the trunk's tail, the limbs' heads.
            let ts: Vec<f64> = (0..=22).map(|i| f64::from(i) * 0.025).map(|d| if bi == 0 { 1.1 - d } else { -0.1 + d }).collect();
            for t in ts {
                let c = [0, 1, 2].map(|q| h[q] + t * (tl[q] - h[q]));
                if f.value(f32s(c)) >= 0.0 {
                    continue;
                }
                for ri in 0..48 {
                    let d = if ri % 2 == 0 {
                        let (sn, cs) = crate::dmath::sin_cos_f64(2.0 * crate::dmath::PI * f64::from(ri) / 48.0);
                        [0, 1, 2].map(|q| cs * s[q] + sn * w[q])
                    } else {
                        rng.unit()
                    };
                    let at = |r: f64| [0, 1, 2].map(|q| c[q] + r * d[q]);
                    let mut hi = 0.02;
                    while hi < 0.3 && f.value(f32s(at(hi))) <= 0.0 {
                        hi += 0.002;
                    }
                    if hi >= 0.3 {
                        continue;
                    }
                    let mut lo = hi - 0.002;
                    if f.value(f32s(at(lo))) > 0.0 {
                        continue;
                    }
                    for _ in 0..40 {
                        let m = 0.5 * (lo + hi);
                        if f.value(f32s(at(m))) > 0.0 {
                            hi = m;
                        } else {
                            lo = m;
                        }
                    }
                    let sp = at(0.5 * (lo + hi));
                    for delta in [1.0e-4, 1.0e-3] {
                        let u = rng.unit();
                        let r0 = 0.9 * delta * rng.next();
                        let x = [0, 1, 2].map(|q| sp[q] + r0 * u[q]);
                        let l = rule.label(f32s(x), delta);
                        let drop: &dyn Fn(usize) -> bool = match l.whose {
                            Whose::Joined => continue,
                            Whose::Own => {
                                owns += 1;
                                &outside
                            }
                            Whose::Another => {
                                anothers += 1;
                                &inside
                            }
                        };
                        let mut ys = vec![sp];
                        for _ in 0..24 {
                            let v = rng.ball();
                            ys.push([0, 1, 2].map(|q| x[q] + delta * v[q]));
                        }
                        for y in ys {
                            let (all, without) = (f.joined_without(f32s(y), &|_| false), f.joined_without(f32s(y), drop));
                            if all.to_bits() != without.to_bits() {
                                bad += 1;
                                first.get_or_insert_with(|| format!("K {k}, bone {bi} at {t:.3}, delta {delta:e}: {:?} (part {}), the join {all:e} against {without:e} without the parts it says have no share, at {y:?}", l.whose, l.part));
                            }
                        }
                    }
                }
            }
        }
    }
    match first {
        Some(why) => Err(format!("{bad} points differ; the first: {why}")),
        None => Ok((owns, anothers)),
    }
}

#[test]
fn the_grouped_fork_is_labelled_as_its_join_has_it() {
    let (owns, anothers) = grouped_case().unwrap_or_else(|why| panic!("{why}"));
    // Both kinds of certain label are met, or the case holds nothing.
    assert!(owns > 1000 && anothers > 100, "own {owns}, another's {anothers}");
}

/// (A3)'s `2K` taken as `K`, and the group-of-`n` own bound taken as `o + K`, each fail the grouped
/// case (review 2's seeds, which pass the closed-form case and the median man's).
#[test]
fn the_grouped_seeds_fail_the_grouped_case() {
    for (name, faults) in [("A3 at K", Faults { a3_one_width: true, ..Faults::default() }), ("group bound o + K", Faults { group_bound_k: true, ..Faults::default() })] {
        let got = with_faults(faults, grouped_case);
        assert!(got.is_err(), "the seed '{name}' passed the grouped case: {got:?}");
    }
}

/// A swell on the bone is the bone's: inside it, the bone's own point is not another's.
#[test]
fn a_swell_on_the_bone_is_the_bones_own() {
    let b = round([0.0; 3], [0.0, 0.0, 0.4]);
    let swell = crate::caro::Swell { bone: 0, at: [0.5, 0.0, 0.0], radii: [0.08, 0.07, 0.07] };
    let f = Flesh::new(&[b], &[swell], K, 0.05).unwrap_or_else(|e| panic!("{e}"));
    let mut rule = Rule::of(&f, 0).unwrap_or_else(|| panic!("no flesh for bone 0"));
    // On the swell's surface beside the bone's middle: the bone reads about 2 cm, the swell 0.
    let got = rule.label([0.07, 0.0, 0.2], DELTA);
    assert_eq!(got.whose, Whose::Own, "{got:?}");
}

/// A distance that is not one bounds nothing: the label is uncertain, whatever the point.
#[test]
fn a_delta_that_is_not_a_distance_labels_nothing_certainly() {
    let f = body();
    let mut rule = Rule::of(&f, 0).unwrap_or_else(|| panic!("no flesh for bone 0"));
    // Far from the joint, own at any real distance; and deep in bone 1's surface, another's.
    for x in [point(0.2), point(0.002)] {
        assert_ne!(rule.label(x, DELTA).whose, Whose::Joined, "the case's own labels moved");
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0e-3] {
            let got = rule.label(x, bad);
            assert_eq!(got.whose, Whose::Joined, "delta {bad} at {x:?}: {got:?}");
        }
    }
}

/// `within` refuses a cap that is not a distance, gives the cap as the cap where nothing under it
/// is certified, and a certified distance uncut where it is a little over the cap.
#[test]
fn within_says_which_distance_it_gives() {
    use super::{within, Near};
    let f = body();
    let (x, dir) = ([f64::from(R), 0.0, 0.2], [1.0, 0.0, 0.0]);
    let mut evals = 0;
    for bad in [f64::NAN, -1.0e-3] {
        assert!(within(&f, x, dir, bad, &mut evals).is_err(), "cap {bad}");
    }
    assert_eq!(evals, 0, "a refused cap reads nothing");
    // Under the first step nothing is tried: the cap, said to be the cap.
    assert_eq!(within(&f, x, dir, 1.0e-4, &mut evals), Ok(Near::Cap(1.0e-4)));
    // On the surface, the first step certifies: just over it as the cap, the certified distance
    // (the step and the points' rounding) is given whole, over the cap.
    let cap = 2.5e-4 + 1.0e-12;
    match within(&f, x, dir, cap, &mut evals) {
        Ok(Near::Certified(m)) => assert!(m > cap && m < 2.6e-4, "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(evals, 2);
    // Inside, far from the surface, nothing under 2 mm is certified.
    assert_eq!(within(&f, [0.0, 0.0, 0.2], dir, 2.0e-3, &mut evals), Ok(Near::Cap(2.0e-3)));
}
