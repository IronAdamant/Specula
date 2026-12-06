//! The rule's calibration in closed form (NERVUS.md, "Whose surface"): two round bones end to end,
//! bent a right angle at their joint, joined at one level with width `K`, the labels asked along
//! the first bone's surface toward the joint, where the second's value is known exactly.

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
