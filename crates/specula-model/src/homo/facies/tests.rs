//! The face's features as numbers at nodes (FABRICA, "Features at the nodes", section 5; build
//! item 5).

use super::*;
use crate::homo::{Homo, LIMIT_BODIES, SHAPING};
use crate::nervus::planum::{self, Refused as PlanRefused};
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum::{self, Node, Twin, MAX_NODES};
use specula_corpus::Body;
use std::collections::BTreeMap;

/// The nodes the face adds: face 8, eyes 5 x 2, nose 5, mouth 6, ears 5 x 2, jaw 2, brows 3 x 2,
/// cheeks 1 x 2, chin 3.
const FACE_NODES: usize = 52;

fn person(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

/// The body's nodes and the face's, emitted on the person's skeleton.
fn emitted(man: &Homo, face: &Face) -> Result<(Skeleton, Vec<Node>, Vec<Node>), PlanRefused> {
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
    let (body, _) = vinculum::homo_nodes(man, &s);
    let plan = plan_with(man, face).expect("the face's numbers hold");
    let out = planum::emit(&plan, &s, &body)?;
    Ok((s, body, out))
}

/// Every node's asked point, by name (a child's from its parent's).
fn points(s: &Skeleton, nodes: &[Node]) -> BTreeMap<String, [f64; 3]> {
    let mut at = BTreeMap::new();
    for n in nodes {
        let base = n.parent.as_ref().map(|p| at[p]);
        if let Ok(p) = vinculum::asked_at(s, n, base) {
            at.insert(n.name.clone(), p);
        }
    }
    at
}

/// A point above T (the head bone's head), metres.
fn rel(man: &Homo, p: [f64; 3]) -> [f64; 3] {
    let head = man.bones.iter().find(|b| b.name == "head").unwrap();
    [0, 1, 2].map(|k| p[k] - f64::from(head.head[k] as f32))
}

/// Section 5's defaults for the median man and woman, against the person's (the text's values,
/// mm; the woman's jaw by section 4's rule, 54.5 x 2: see the hand-back).
fn defaults_hold(sex: Sex) -> Result<(), String> {
    let man = person(sex);
    let f = Face::of(&man).map_err(|e| e.to_string())?;
    let m = sex == Sex::Male;
    let pick = |a: f64, b: f64| if m { a } else { b } / 1000.0;
    let rows = [
        ("spacing", f.eye_spacing, pick(64.0, 61.7), 0.15e-3),
        ("radius", f.eye_radius, pick(12.01, 11.72), 1e-9),
        ("opening", f.eye_opening, pick(28.56, 27.70), 1e-9),
        ("nose length", f.nose_length, pick(52.0, 48.2), 1e-9),
        ("projection", f.nose_projection, pick(21.1, 19.8), 1e-9),
        ("root", f.nose_root, pick(16.6, 16.3), 1e-9),
        ("nose breadth", f.nose_breadth, pick(36.4, 32.9), 0.1e-3),
        ("mouth breadth", f.mouth_breadth, pick(50.8, 47.5), 0.1e-3),
        ("upper", f.mouth_upper, pick(21.3, 19.6), 0.1e-3),
        ("lower", f.mouth_lower, pick(18.5, 16.9), 0.1e-3),
        ("red_upper", f.mouth_red_upper, pick(7.64, 7.56), 1e-9),
        ("red_lower", f.mouth_red_lower, pick(8.99, 8.88), 1e-9),
        ("jaw", f.jaw_breadth, pick(119.6, 109.0), 0.1e-3),
    ];
    for (name, got, want, tol) in rows {
        if (got - want).abs() > tol {
            return Err(format!("{sex:?} {name}: {got} against {want}"));
        }
    }
    Ok(())
}

#[test]
fn the_defaults_are_their_sources() {
    for sex in [Sex::Male, Sex::Female] {
        defaults_hold(sex).unwrap();
    }
}

#[test]
fn a_filed_number_left_unscaled_is_caught() {
    FAULTS.with(|c| c.set(Faults { unscaled: true }));
    let caught = defaults_hold(Sex::Male);
    FAULTS.with(|c| c.set(Faults::default()));
    assert!(caught.is_err(), "the unscaled mouth breadth passed");
}

#[test]
fn the_median_two_emit_the_face_in_numbers_only() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let (s, body, out) = emitted(&man, &Face::of(&man).unwrap()).unwrap();
        assert_eq!(out.len(), FACE_NODES);
        assert!(body.len() + out.len() <= MAX_NODES, "{} + {}", body.len(), out.len());
        assert!(out.iter().all(|n| n.numbers_only && n.name.starts_with("head.")));
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        // The pupils: half the interpupillary breadth each side of the middle.
        let ipd = pupils(&man).unwrap();
        let (l, r) = (rel(&man, at["head.eye_l.pupil"]), rel(&man, at["head.eye_r.pupil"]));
        assert!((l[0] - ipd / 2.0).abs() < 1e-6 && (r[0] + ipd / 2.0).abs() < 1e-6, "{l:?} {r:?} {ipd}");
        if sex == Sex::Male {
            assert!((l[0] - 0.032).abs() < 0.0002, "{l:?}");
        }
        // Section 4's heights and depths (mm, man; woman), read off the asked points.
        let pick = |a: f64, b: f64| if sex == Sex::Male { a } else { b } / 1000.0;
        let rows = [
            ("head.face.sellion", 1, pick(17.4, 17.5)),
            ("head.face.subnasale", 1, pick(-34.6, -30.7)),
            ("head.mouth.stomion", 1, pick(-55.9, -50.3)),
            ("head.face.menton", 1, pick(-103.7, -94.1)),
            ("head.face.menton", 2, pick(82.1, 77.5)),
            ("head.face.sellion", 2, pick(101.0, 95.7)),
            ("head.jaw.gonion_l", 1, pick(-74.8, -67.2)),
        ];
        for (name, k, want) in rows {
            let got = rel(&man, at[name])[k];
            assert!((got - want).abs() < 0.6e-3, "{sex:?} {name}[{k}]: {got} against {want}");
        }
        // Every number carries its source; the eye's spacing is the corpus's.
        let pupil = out.iter().find(|n| n.name == "head.eye_l.pupil").unwrap();
        let spacing = pupil.numbers.iter().find(|n| n.name == "spacing").unwrap();
        assert_eq!((spacing.value, &spacing.source), (ipd, &Source::Corpus("interpupillary_breadth".into())));
    }
}

#[test]
fn twins_mirror() {
    let man = person(Sex::Male);
    let (s, body, out) = emitted(&man, &Face::of(&man).unwrap()).unwrap();
    let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
    let at = points(&s, &all);
    let mut pairs = 0;
    for n in &out {
        let Twin::Of(partner) = &n.twin else { continue };
        let (p, q) = (rel(&man, at[&n.name]), rel(&man, at[partner]));
        assert!((p[0] + q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6 && (p[2] - q[2]).abs() < 1e-6, "{} {p:?} {partner} {q:?}", n.name);
        assert_eq!(n.numbers, all.iter().find(|m| &m.name == partner).unwrap().numbers);
        pairs += 1;
    }
    // Eyes 5, ears 5, brows 3, cheeks 1.
    assert_eq!(pairs, 14);
}

#[test]
fn the_order_holds_at_the_corpus_limits() {
    for l in LIMIT_BODIES {
        let man = Homo::new(&l.body().expect("a limit body"), &SHAPING);
        let face = Face::of(&man).unwrap_or_else(|e| panic!("{}: {e}", l.name));
        emitted(&man, &face).unwrap_or_else(|e| panic!("{}: {e}", l.name));
    }
}

#[test]
fn a_broken_order_is_refused_by_name() {
    let man = person(Sex::Male);
    let face = Face { nose_length: 0.080, mouth_upper: 0.035, ..Face::of(&man).unwrap() };
    match emitted(&man, &face) {
        Err(PlanRefused::Order { below, above, .. }) => assert_eq!((below.as_str(), above.as_str()), ("head.chin.side_l", "head.jaw.gonion_l")),
        other => panic!("{:?}", other.map(|o| o.2.len())),
    }
}

#[test]
fn numbers_out_of_range_or_relation_are_refused() {
    let man = person(Sex::Female);
    let f = Face::of(&man).unwrap();
    let range = |g: Face| matches!(g.check(), Err(Refused::Range { .. }));
    let relation = |g: Face| matches!(g.check(), Err(Refused::Relation { feature: "eye", .. }));
    assert!(f.check().is_ok());
    assert!(range(Face { eye_spacing: 0.2, ..f.clone() }));
    assert!(range(Face { mouth_open: 0.001, ..f.clone() }));
    assert!(range(Face { ear_tilt: 40.0, ..f.clone() }));
    assert!(relation(Face { eye_opening: 0.04, ..f.clone() }));
    assert!(relation(Face { eye_height: 0.03, ..f.clone() }));
    assert!(plan_with(&man, &Face { scale: 3.0, ..f }).is_err());
}
