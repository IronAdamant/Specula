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
    FAULTS.with(|c| c.set(Faults { unscaled: true, ..Faults::default() }));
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
        // Section 4's landmarks: the item's own f64 values, pinned (the text prints them to 0.1 mm).
        section4_holds(&man, &at, &out).unwrap();
        // Every number carries its source; the eye's spacing is the corpus's.
        let pupil = out.iter().find(|n| n.name == "head.eye_l.pupil").unwrap();
        let spacing = pupil.numbers.iter().find(|n| n.name == "spacing").unwrap();
        assert_eq!((spacing.value, &spacing.source), (ipd, &Source::Corpus("interpupillary_breadth".into())));
    }
}

/// Section 4's landmarks and the face's points on them, millimetres above `T` (x left, y up, f
/// forward), man; woman: the item's own f64 values (debug and release alike), held to 1e-6 m,
/// and the chin's derived `forward`. FABRICA section 4 prints these rounded to 0.1 mm.
const SECTION4: [(&str, usize, f64, f64); 22] = [
    ("head.face.sellion", 1, 17.370364, 17.536045),
    ("head.face.sellion", 2, 100.975401, 95.724498),
    ("head.face.subnasale", 1, -34.629825, -30.664091),
    ("head.face.subnasale", 2, 104.004875, 98.788117),
    ("head.mouth.stomion", 1, -55.974921, -50.225181),
    ("head.mouth.stomion", 2, 102.004875, 96.788117),
    ("head.face.menton", 1, -103.796760, -94.101524),
    ("head.face.menton", 2, 81.995333, 77.626597),
    ("head.face.glabella", 1, 32.786250, 31.618387),
    ("head.face.glabella", 2, 103.752136, 98.909846),
    ("head.face.zygion_l", 0, 71.311282, 66.882470),
    ("head.face.zygion_l", 2, 32.798133, 31.050639),
    ("head.face.tragion_l", 0, 74.692760, 70.213374),
    ("head.eye_l.pupil", 0, 32.007786, 30.853797),
    ("head.eye_l.pupil", 2, 88.975401, 83.724498),
    ("head.jaw.gonion_l", 0, 59.831905, 54.505995),
    ("head.jaw.gonion_l", 1, -74.885823, -67.163339),
    ("head.jaw.gonion_l", 2, 10.000000, 10.000000),
    ("head.chin.side_l", 0, 17.949572, 16.351799),
    ("head.chin.side_l", 1, -93.796724, -84.101496),
    ("head.chin.pogonion", 2, 91.995333, 87.626597),
    ("head.chin.pogonion", 3, -10.009542, -9.161521),
];

/// [`SECTION4`] against the emitted nodes (index 3: the chin's `forward` number).
fn section4_holds(man: &Homo, at: &BTreeMap<String, [f64; 3]>, out: &[Node]) -> Result<(), String> {
    let male = man.body().sex() == Sex::Male;
    let mut off = Vec::new();
    let mut all = String::new();
    for (name, k, a, b) in SECTION4 {
        let got = if k == 3 {
            out.iter().find(|n| n.name == name).and_then(|n| n.numbers.iter().find(|x| x.name == "forward")).map_or(f64::NAN, |x| x.value)
        } else {
            rel(man, at[name])[k]
        } * 1000.0;
        let want = if male { a } else { b };
        all.push_str(&format!("{name}[{k}] {got:.6}\n"));
        if (got - want).abs().is_nan() || (got - want).abs() >= 1e-3 {
            off.push(format!("{name}[{k}] {got:.6} against {want}"));
        }
    }
    if off.is_empty() { Ok(()) } else { Err(format!("{:?}: {}\nall:\n{all}", man.body().sex(), off.join("; "))) }
}

/// FABRICA "Features at the nodes", section 5 and the module's doc: every point asked from an
/// estimate of the engine's own that is not a number of its feature carries that estimate as a
/// number with [`Source::Engine`]; every other point is listed here as placed by the corpus, the
/// filed numbers, section 4's derivation and its feature's own numbers alone.
const ENGINE_PLACED: [(&str, &[&str]); 33] = [
    ("head.face.glabella", &["skull_forward"]),
    ("head.face.zygion_l", &["depth", "rise"]),
    ("head.face.zygion_r", &["depth", "rise"]),
    ("head.face.tragion_l", &["depth"]),
    ("head.face.tragion_r", &["depth"]),
    ("head.eye_l.inner", &["back"]),
    ("head.eye_l.outer", &["back"]),
    ("head.eye_r.inner", &["back"]),
    ("head.eye_r.outer", &["back"]),
    ("head.nose.tip", &["rise"]),
    ("head.nose.ala_l", &["rise", "back"]),
    ("head.nose.ala_r", &["rise", "back"]),
    ("head.mouth.corner_l", &["back", "rise"]),
    ("head.mouth.corner_r", &["back", "rise"]),
    ("head.ear_l.top", &["centre_back", "centre_rise"]),
    ("head.ear_l.bottom", &["centre_back", "centre_rise"]),
    ("head.ear_l.back", &["centre_back", "centre_rise"]),
    ("head.ear_l.rim", &["centre_back", "centre_rise"]),
    ("head.ear_r.top", &["centre_back", "centre_rise"]),
    ("head.ear_r.bottom", &["centre_back", "centre_rise"]),
    ("head.ear_r.back", &["centre_back", "centre_rise"]),
    ("head.ear_r.rim", &["centre_back", "centre_rise"]),
    ("head.jaw.gonion_l", &["depth", "rise"]),
    ("head.jaw.gonion_r", &["depth", "rise"]),
    ("head.brow_l.inner", &["end_drop", "end_back"]),
    ("head.brow_l.outer", &["end_drop", "end_back"]),
    ("head.brow_r.inner", &["end_drop", "end_back"]),
    ("head.brow_r.outer", &["end_drop", "end_back"]),
    ("head.cheek_l.apex", &["out", "back"]),
    ("head.cheek_r.apex", &["out", "back"]),
    ("head.chin.pogonion", &["end_radius", "forward"]),
    ("head.chin.side_l", &["end_radius"]),
    ("head.chin.side_r", &["end_radius"]),
];

/// The points with no hidden estimate (their feature's numbers, the corpus, the files, section 4).
const DERIVED: [&str; 19] = [
    "head.face.sellion", "head.face.subnasale", "head.face.menton",
    "head.eye_l.pupil", "head.eye_l.upper", "head.eye_l.lower",
    "head.eye_r.pupil", "head.eye_r.upper", "head.eye_r.lower",
    "head.nose.root", "head.nose.base",
    "head.mouth.upper_mid", "head.mouth.lower_mid", "head.mouth.sublabiale",
    "head.ear_l.front", "head.ear_r.front",
    "head.brow_l.peak", "head.brow_r.peak",
    // (The stomion's depth is the mouth's `forward`, its height the mouth's `upper`: both numbers
    // of its feature, on it.)
    "head.mouth.stomion",
];

#[test]
fn every_estimate_behind_an_asked_point_is_a_labelled_number() {
    let man = person(Sex::Male);
    let (_, _, out) = emitted(&man, &Face::of(&man).unwrap()).unwrap();
    for n in &out {
        let listed = ENGINE_PLACED.iter().find(|(name, _)| *name == n.name);
        assert!(listed.is_some() || DERIVED.contains(&n.name.as_str()), "{} is in neither list", n.name);
        for want in listed.map_or(&[][..], |l| l.1) {
            let got = n.numbers.iter().find(|x| x.name == *want).unwrap_or_else(|| panic!("{} has no number '{want}'", n.name));
            assert_eq!(got.source, Source::Engine, "{}'s '{want}'", n.name);
        }
    }
    let gonion = out.iter().find(|n| n.name == "head.jaw.gonion_l").unwrap();
    assert_eq!(gonion.numbers.iter().find(|x| x.name == "depth").map(|x| x.value), Some(0.010));
}

#[test]
fn a_scaled_filed_number_carries_the_files_value_and_its_scale() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let face = Face::of(&man).unwrap();
        let (_, _, out) = emitted(&man, &face).unwrap();
        let number = |node: &str, name: &str| out.iter().find(|n| n.name == node).and_then(|n| n.numbers.iter().find(|x| x.name == name)).cloned().unwrap_or_else(|| panic!("{node} {name}"));
        let m = sex == Sex::Male;
        for (node, name, value, mean) in [
            ("head.nose.root", "breadth", face.nose_breadth, if m { 36.6 } else { 33.2 }),
            ("head.mouth.stomion", "breadth", face.mouth_breadth, if m { 51.1 } else { 48.0 }),
            ("head.mouth.stomion", "upper", face.mouth_upper, if m { 22.03 } else { 20.47 }),
            ("head.mouth.stomion", "lower", face.mouth_lower, if m { 19.10 } else { 17.69 }),
            ("head.jaw.gonion_l", "breadth", face.jaw_breadth, if m { 120.4 } else { 110.1 }),
        ] {
            let (filed, scale) = (number(node, &format!("{name}_filed")), number(node, &format!("{name}_scale")));
            assert!(matches!(&filed.source, Source::Filed(id) if id.starts_with("B1-face-measurements.table")), "{node} {name}: {:?}", filed.source);
            assert!((filed.value - mean / 1000.0).abs() < 1e-12, "{node} {name}: {}", filed.value);
            assert!((filed.value * scale.value - value).abs() < 1e-12, "{node} {name}: {} x {} against {value}", filed.value, scale.value);
        }
    }
}

/// The six hand-mirrored pairs inside features that are not twinned (review 14): each pair's
/// points are mirror images across the middle plane.
fn hand_mirrors_hold(man: &Homo) -> Result<(), String> {
    let (s, body, out) = emitted(man, &Face::of(man).unwrap()).map_err(|e| e.to_string())?;
    let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
    let at = points(&s, &all);
    for (l, r) in [("head.face.zygion_l", "head.face.zygion_r"), ("head.face.tragion_l", "head.face.tragion_r"), ("head.nose.ala_l", "head.nose.ala_r"), ("head.mouth.corner_l", "head.mouth.corner_r"), ("head.jaw.gonion_l", "head.jaw.gonion_r"), ("head.chin.side_l", "head.chin.side_r")] {
        let (p, q) = (rel(man, at[l]), rel(man, at[r]));
        if !((p[0] + q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6 && (p[2] - q[2]).abs() < 1e-6 && p[0] > 0.0) {
            return Err(format!("{l} {p:?} {r} {q:?}"));
        }
    }
    Ok(())
}

#[test]
fn the_hand_mirrored_pairs_are_mirror_images() {
    for sex in [Sex::Male, Sex::Female] {
        hand_mirrors_hold(&person(sex)).unwrap();
    }
}

#[test]
fn a_right_point_with_its_sign_flipped_is_caught() {
    FAULTS.with(|c| c.set(Faults { twin_sign: true, ..Faults::default() }));
    let caught = hand_mirrors_hold(&person(Sex::Male));
    FAULTS.with(|c| c.set(Faults::default()));
    assert!(caught.is_err(), "ala_r on the left passed");
}

#[test]
fn an_eye_fissure_across_the_middle_is_refused() {
    let man = person(Sex::Male);
    let f = Face::of(&man).unwrap();
    // Review 14's example: the fissure's inner corner would be 9.9 mm across the middle.
    let crossed = Face { eye_spacing: 0.040, eye_opening: 0.060, eye_radius: 0.025, ..f.clone() };
    match crossed.check() {
        Err(Refused::Relation { feature: "eye", relation, left, right }) => {
            assert!(relation.starts_with("inner corner on its own side") && (left + 0.0099).abs() < 1e-4 && right == 0.0, "{relation} {left} {right}");
        }
        other => panic!("{other:?}"),
    }
    // Just on its own side passes.
    assert!(Face { eye_spacing: 0.062, eye_opening: 0.060, eye_radius: 0.025, ..f }.check().is_ok());
}

#[test]
fn the_dimension_menton_and_head_refusals_are_reached() {
    let man = person(Sex::Male);
    assert_eq!(dim(&man, "no_such_dimension"), Err(Refused::Dimension { name: "no_such_dimension" }));
    // A bracket on which h does not fall through 0: the refusal carries its numbers.
    match menton_root(|y| y * y + 1.0, 0.12, -0.10, -0.09) {
        Err(Refused::Menton { length, lo, hi, h_lo, h_hi, halvings }) => {
            assert_eq!((length, lo, hi, halvings), (0.12, -0.10, -0.09, 0));
            assert!((h_lo - 1.01).abs() < 1e-12 && (h_hi - 1.0081).abs() < 1e-12, "{h_lo} {h_hi}");
        }
        other => panic!("{other:?}"),
    }
    // One that falls through 0 is solved to 1e-9 m.
    assert!(menton_root(|y| -y - 0.095, 0.12, -0.10, -0.09).is_ok_and(|y| (y + 0.095).abs() < 1e-9));
    let mut headless = person(Sex::Male);
    headless.bones.retain(|b| b.name != "head");
    assert_eq!(plan_with(&headless, &Face::of(&man).unwrap()).err(), Some(Refused::NoHead));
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
