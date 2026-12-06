//! The calibration cases of `node.surface` and `node.point` (docs/design/NERVUS.md, "The mesh
//! tied to the field", section 7): caro bodies whose surface along a ray is known in closed form.
//! A round bone (a capsule) read from its axis toward its side, from an offset origin along a
//! direction tilted out of the section's plane, and through a field that errs by 0.99 of caro's
//! slack either way (the case that stresses the bound); two round bones joined at an angle with a
//! smooth join, read on each away from the join, where the join leaves each bone's own surface.
//! Each `node.surface` case's `tight` is half the band and the points' rounding, each
//! `node.point` case's half the band times the direction's component and the rounding: a wider
//! bound fails.

use super::{place_by, ray_of, Asked, Got, Kind, Node, Target, Twin, MAX_NODE_EVALUATIONS};
use crate::caro::{Bone, Flesh};
use crate::nervus::sectio::{Skeleton, SkeletonBone};
use specula_core::numerus::{not_measured, Case, Measured};

/// `2⁻¹⁴`, caro's slack's share, caro's own constant.
const SLACK: f64 = crate::caro::SLACK as f64;
/// The band the cases are read at, metres.
const BAND: f64 = 1.0e-3;
/// The points' rounding a bound may add to half the band: the pair's two points are rounded to
/// `f32` (about `6e-8 |x|₁` each) and η.
const ROUNDING: f64 = 2.0e-7;

/// A round bone of radius `r` from `head` to `tail`.
pub(super) fn round_bone(head: [f32; 3], tail: [f32; 3], r: f32) -> Bone {
    Bone { head, tail, side: None, square: 2.0, sections: vec![[0.0, r, r], [1.0, r, r]], forms: Vec::new() }
}

/// A body of named bones (no parents) joined with `smooth`, and its skeleton.
pub(super) fn body(bones: &[(&str, Bone)], smooth: f32) -> (Flesh, Skeleton) {
    let list: Vec<Bone> = bones.iter().map(|(_, b)| b.clone()).collect();
    let flesh = Flesh::new(&list, &[], smooth, 0.05).unwrap_or_else(|e| panic!("a calibration body: {e}"));
    let s = Skeleton::new(bones.iter().map(|(n, b)| SkeletonBone { name: (*n).to_owned(), parent: None, head: b.head, tail: b.tail, side: b.side, stations: Vec::new() }).collect());
    (flesh, s.unwrap_or_else(|e| panic!("a calibration skeleton: {}", e.why())))
}

/// A ray node on `bone` at `t`, offset `offset`, direction `direction` (bone frame), the bone's own.
pub(super) fn ray(bone: &str, t: f64, offset: [f64; 2], direction: [f64; 3]) -> Node {
    Node { name: format!("{bone}.ray"), kind: Kind::Place, bone: bone.to_owned(), t, offset, direction, target: Target::Own, twin: Twin::None, station: None, asked: Asked::Ray }
}

/// The capsule of the cases: radius 5 cm along Z, 0.4 m long.
pub(super) fn capsule() -> (Flesh, Skeleton) {
    body(&[("capsule", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05))], 0.0)
}

/// Where a ray from `o` (in the section's plane, metres from the axis toward the side and across)
/// along `dir` (bone frame, not unit) meets a cylinder of radius `r` round the axis: the larger root
/// of `|o + t (b, c)|² = r²` with `(a, b, c)` the unit direction.
pub(super) fn cylinder_crossing(o: [f64; 2], dir: [f64; 3], r: f64) -> f64 {
    let n = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    let (b, c) = (dir[1] / n, dir[2] / n);
    let qa = b * b + c * c;
    let qb = o[0] * b + o[1] * c;
    let qc = o[0] * o[0] + o[1] * o[1] - r * r;
    (-qb + (qb * qb - qa * qc).sqrt()) / qa
}

/// One case's ray: what it came to, its origin and unit direction, and the true distance.
struct Ray {
    name: String,
    got: Got,
    c: [f64; 3],
    d: [f64; 3],
    truth: f64,
    why: String,
}

fn one(name: String, field: Option<&dyn Fn([f32; 3]) -> f32>, flesh: &Flesh, s: &Skeleton, node: &Node, truth: f64, why: &str) -> Ray {
    let plain = |q: [f32; 3]| flesh.value(q);
    let f: &dyn Fn([f32; 3]) -> f32 = field.unwrap_or(&plain);
    let got = place_by(f, flesh, s, node, &[BAND], MAX_NODE_EVALUATIONS, None).0;
    let (c, d) = ray_of(s, node).map_or(([f64::NAN; 3], [f64::NAN; 3]), |(_, c, d)| (c, d));
    Ray { name, got, c, d, truth, why: why.to_owned() }
}

/// The cases' rays.
fn rays() -> Vec<Ray> {
    let mut out = Vec::new();
    let (f, s) = capsule();
    let r = f64::from(0.05f32);
    let side = ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    out.push(one("capsule r 0.05 from its axis toward its side".into(), None, &f, &s, &side, r, "the radius, exact in f64 from the f32 0.05"));
    for (t, offset, dir) in [(0.5, [0.01, 0.02], [0.3, 0.6, 0.5]), (0.25, [-0.02, 0.0], [-0.2, 0.3, -0.7])] {
        let node = ray("capsule", t, offset, dir);
        let truth = cylinder_crossing(offset, dir, r);
        out.push(one(format!("capsule r 0.05 at {t} from {offset:?} along {dir:?}"), None, &f, &s, &node, truth, "the larger root of the circle's quadratic in f64 (a few u)"));
    }
    // The worst slack: a field that errs by 0.99 of caro's slack away from zero and toward it.
    let w = f64::from(f.scale());
    let slack = |q: [f32; 3]| SLACK * (f64::from(q[0]).abs() + f64::from(q[1]).abs() + f64::from(q[2]).abs() + w);
    let away = |q: [f32; 3]| {
        let v = f64::from(f.value(q));
        (v + 0.99 * slack(q) * if v < 0.0 { -1.0 } else { 1.0 }) as f32
    };
    let toward = |q: [f32; 3]| {
        let v = f64::from(f.value(q));
        (v - 0.99 * slack(q) * if v < 0.0 { -1.0 } else { 1.0 }) as f32
    };
    for (name, field) in [("away from zero", &away as &dyn Fn([f32; 3]) -> f32), ("toward zero", &toward)] {
        out.push(one(format!("capsule r 0.05 toward its side, read at the worst slack {name}"), Some(field), &f, &s, &side, r, "the radius; the field errs by 0.99 of the slack, which the certificates allow"));
    }
    // Two links joined at an angle, each read away from the join.
    let (f, s) = body(&[("a", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("b", round_bone([0.0, 0.0, 0.4], [0.3, 0.0, 0.5], 0.04))], 0.02);
    out.push(one("two joined links: a at 0.25 toward its side".into(), None, &f, &s, &ray("a", 0.25, [0.0; 2], [0.0, 1.0, 0.0]), f64::from(0.05f32), "a's radius: b's field is over 0.25 m there, past the 0.02 m join"));
    out.push(one("two joined links: b at 0.5 toward its front".into(), None, &f, &s, &ray("b", 0.5, [0.0; 2], [0.0, 0.0, 1.0]), f64::from(0.04f32), "b's radius: a's field is over 0.1 m there, past the 0.02 m join"));
    out
}

fn case(name: String, reading: Measured, truth: f64, tight: f64, why: &str) -> Case {
    Case { name, reading, truth, truth_low: 0.0, allowance: 1.0e-12, tight, why: why.to_owned() }
}

/// The cases of `node.surface`.
pub(super) fn surface_cases() -> Vec<Case> {
    rays()
        .into_iter()
        .map(|r| {
            let reading = match r.got {
                Got::Surface(c) => c.along,
                Got::NotPlaced(why) => not_measured(why.to_string()),
                Got::Point(_) => not_measured("a point, not a crossing"),
            };
            case(r.name, reading, r.truth, BAND / 2.0 + ROUNDING, &r.why)
        })
        .collect()
}

/// The cases of `node.point`: each coordinate of each ray's crossing, the truth `c_k + T d_k` in
/// f64 from the ray's own origin and unit direction (its rounding, a few u, in the allowance).
pub(super) fn point_cases() -> Vec<Case> {
    let mut out = Vec::new();
    for r in rays() {
        for k in 0..3 {
            let reading = match &r.got {
                Got::Surface(c) => c.point[k].clone(),
                Got::NotPlaced(why) => not_measured(why.to_string()),
                Got::Point(_) => not_measured("a point, not a crossing"),
            };
            let truth = r.c[k] + r.truth * r.d[k];
            out.push(case(format!("{}, coordinate {k}", r.name), reading, truth, BAND / 2.0 * r.d[k].abs() + ROUNDING, &format!("{}; the point on its ray", r.why)));
        }
    }
    out
}
