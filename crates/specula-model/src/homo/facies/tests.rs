//! The face's features as numbers at nodes (FABRICA, "Features at the nodes", section 5; build
//! item 5).

use super::*;
use crate::homo::{Homo, LIMIT_BODIES, SHAPING};
use crate::nervus::planum::{self, Refused as PlanRefused};
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum::{self, Node, Twin, MAX_NODES};
use specula_corpus::Body;
use std::collections::BTreeMap;

/// The nodes the face adds: face 8, eyes 5 x 2, nose 5, mouth 6, ears 5 x 2, jaw 2, brows 4 x 2,
/// cheeks 1 x 2, chin 3.
const FACE_NODES: usize = 54;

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
/// and the chin's reading (index 3: `forward_of_glabella`, P18 as C2 of FABRICA section 11 makes
/// it, in place of `forward` against the stomion, which read −4.212805; −3.787511). The stomion's
/// depth moved on purpose with "The lips in depth" (M3: 1.2 mm behind the rearmost lip's middle,
/// from 104.371752; 98.879555, 2 mm behind the subnasale). FABRICA section 4 prints these rounded
/// to 0.1 mm. The
/// woman's pupil depth moved with build item (c) of section 11 (her `set` 11.1245 mm, from 12:
/// "Item (c)'s text" gives `f_P` 84.6000, from 83.7245). The gonion's depth moved with item (c)
/// (P12), from 10. **Every height and depth moved on purpose with build item (L-a)** (FABRICA
/// section 11, "The anchor after review 19"): the sellion on Kennedy's proportions (from
/// 17.370364; 17.536045 high), the lower face following it (`f_M` 90.158947; 85.092043, from
/// 81.995333; 77.626597), the glabella off its station by P1's rule, the pupil `k` under the outer
/// corner at `ρ_E` of the head's height; the experiment's seventh switch printed the same to 0.01
/// mm. No `x` (index 0) moved.
const SECTION4: [(&str, usize, f64, f64); 22] = [
    ("head.face.sellion", 1, 25.518538, 25.337807),
    ("head.face.sellion", 2, 99.229835, 93.961078),
    ("head.face.subnasale", 1, -26.481651, -22.862329),
    ("head.face.subnasale", 2, 106.371752, 100.879555),
    ("head.mouth.stomion", 1, -47.826748, -42.423419),
    ("head.mouth.stomion", 2, 104.459420, 98.773676),
    ("head.face.menton", 1, -96.790235, -87.408912),
    ("head.face.menton", 2, 90.158947, 85.092043),
    ("head.face.glabella", 1, 41.616149, 40.751044),
    ("head.face.glabella", 2, 101.185759, 95.822056),
    ("head.face.zygion_l", 0, 71.311282, 66.882470),
    ("head.face.zygion_l", 2, 36.063579, 34.036817),
    ("head.face.tragion_l", 0, 74.692760, 70.213374),
    ("head.eye_l.pupil", 0, 32.007786, 30.853797),
    ("head.eye_l.pupil", 2, 87.229835, 82.836601),
    ("head.jaw.gonion_l", 0, 59.831905, 54.505995),
    ("head.jaw.gonion_l", 1, -67.308473, -59.916151),
    ("head.jaw.gonion_l", 2, 8.518956, 9.177756),
    ("head.chin.side_l", 0, 17.949572, 16.351799),
    ("head.chin.side_l", 1, -86.790198, -77.408884),
    ("head.chin.pogonion", 2, 100.158947, 95.092043),
    ("head.chin.pogonion", 3, -1.026812, -0.730012),
];

/// [`SECTION4`] against the emitted nodes (index 3: the chin's `forward_of_glabella` number).
fn section4_holds(man: &Homo, at: &BTreeMap<String, [f64; 3]>, out: &[Node]) -> Result<(), String> {
    let male = man.body().sex() == Sex::Male;
    let mut off = Vec::new();
    let mut all = String::new();
    for (name, k, a, b) in SECTION4 {
        let got = if k == 3 {
            out.iter().find(|n| n.name == name).and_then(|n| n.numbers.iter().find(|x| x.name == "forward_of_glabella")).map_or(f64::NAN, |x| x.value)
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
const ENGINE_PLACED: [(&str, &[&str]); 36] = [
    ("head.face.glabella", &["skull_forward"]),
    ("head.face.zygion_l", &["depth", "rise"]),
    ("head.face.zygion_r", &["depth", "rise"]),
    ("head.face.tragion_l", &["depth"]),
    ("head.face.tragion_r", &["depth"]),
    ("head.eye_l.inner", &["back"]),
    ("head.eye_l.outer", &["back"]),
    ("head.eye_r.inner", &["back"]),
    ("head.eye_r.outer", &["back"]),
    ("head.nose.ala_l", &["rise", "back"]),
    ("head.nose.ala_r", &["rise", "back"]),
    ("head.mouth.corner_l", &["back", "rise"]),
    ("head.mouth.corner_r", &["back", "rise"]),
    ("head.ear_l.top", &["centre_back"]),
    ("head.ear_l.bottom", &["centre_back"]),
    ("head.ear_l.back", &["centre_back"]),
    ("head.ear_l.rim", &["centre_back"]),
    ("head.ear_r.top", &["centre_back"]),
    ("head.ear_r.bottom", &["centre_back"]),
    ("head.ear_r.back", &["centre_back"]),
    ("head.ear_r.rim", &["centre_back"]),
    ("head.jaw.gonion_l", &["rise"]),
    ("head.jaw.gonion_r", &["rise"]),
    ("head.brow_l.inner", &["end_drop", "end_back", "behind_sellion"]),
    ("head.brow_l.peak", &["behind_sellion"]),
    ("head.brow_l.outer", &["end_drop"]),
    ("head.brow_l.orbit", &["behind_sellion"]),
    ("head.brow_r.inner", &["end_drop", "end_back", "behind_sellion"]),
    ("head.brow_r.peak", &["behind_sellion"]),
    ("head.brow_r.outer", &["end_drop"]),
    ("head.brow_r.orbit", &["behind_sellion"]),
    ("head.cheek_l.apex", &["out", "back"]),
    ("head.cheek_r.apex", &["out", "back"]),
    ("head.chin.pogonion", &["end_radius", "forward_of_glabella"]),
    ("head.chin.side_l", &["end_radius"]),
    ("head.chin.side_r", &["end_radius"]),
];

/// The points with no hidden estimate (their feature's numbers, the corpus, the files, section 4).
const DERIVED: [&str; 15] = [
    "head.face.sellion", "head.face.subnasale", "head.face.menton",
    "head.eye_l.pupil", "head.eye_l.upper", "head.eye_l.lower",
    "head.eye_r.pupil", "head.eye_r.upper", "head.eye_r.lower",
    "head.nose.root", "head.nose.base",
    // (The lips' middles and the sublabiale are placed by the mouth's own `upper_protrusion`,
    // `lower_protrusion` and `sulcus_depth`, filed: FABRICA section 11, M1 and M2.)
    "head.mouth.upper_mid", "head.mouth.lower_mid", "head.mouth.sublabiale",
    // (The stomion's depth is the mouth's `cleft_depth` behind the lips, the engine's own, its
    // height the mouth's `upper`: both numbers of its feature, on it. M3.)
    "head.mouth.stomion",
];

/// The points placed by a filed number of section 11's build item (c) beside the feature's own
/// (P6, the tip's `rise`, Young's; P11, the ear's `centre_rise` on its five nodes, Young's; P12,
/// the gonion's `depth`, Robbins's Table A): each with its source id. A point may be in this list
/// and in [`ENGINE_PLACED`] (the gonion's `rise` and the ear's `centre_back` are the engine's own).
const FILED_PLACED: [(&str, &str, &str); 13] = [
    ("head.nose.tip", "rise", B10_YOUNG),
    ("head.ear_l.top", "centre_rise", B10_YOUNG),
    ("head.ear_l.bottom", "centre_rise", B10_YOUNG),
    ("head.ear_l.front", "centre_rise", B10_YOUNG),
    ("head.ear_l.back", "centre_rise", B10_YOUNG),
    ("head.ear_l.rim", "centre_rise", B10_YOUNG),
    ("head.ear_r.top", "centre_rise", B10_YOUNG),
    ("head.ear_r.bottom", "centre_rise", B10_YOUNG),
    ("head.ear_r.front", "centre_rise", B10_YOUNG),
    ("head.ear_r.back", "centre_rise", B10_YOUNG),
    ("head.ear_r.rim", "centre_rise", B10_YOUNG),
    ("head.jaw.gonion_l", "depth", B10_TABLE_A),
    ("head.jaw.gonion_r", "depth", B10_TABLE_A),
];

#[test]
fn every_estimate_behind_an_asked_point_is_a_labelled_number() {
    let man = person(Sex::Male);
    let (_, _, out) = emitted(&man, &Face::of(&man).unwrap()).unwrap();
    for n in &out {
        let listed = ENGINE_PLACED.iter().find(|(name, _)| *name == n.name);
        let filed: Vec<_> = FILED_PLACED.iter().filter(|(name, ..)| *name == n.name).collect();
        assert!(listed.is_some() || !filed.is_empty() || DERIVED.contains(&n.name.as_str()), "{} is in no list", n.name);
        for want in listed.map_or(&[][..], |l| l.1) {
            let got = n.numbers.iter().find(|x| x.name == *want).unwrap_or_else(|| panic!("{} has no number '{want}'", n.name));
            assert_eq!(got.source, Source::Engine, "{}'s '{want}'", n.name);
        }
        for (_, want, id) in filed {
            let got = n.numbers.iter().find(|x| x.name == *want).unwrap_or_else(|| panic!("{} has no number '{want}'", n.name));
            assert_eq!(got.source, Source::Filed((*id).to_owned()), "{}'s '{want}'", n.name);
        }
    }
    // P12's default on the man, 648/6858 (section 11's table: 7.264/76.882 levelled, the mid male).
    let gonion = out.iter().find(|n| n.name == "head.jaw.gonion_l").unwrap();
    let depth = gonion.numbers.iter().find(|x| x.name == "depth").map_or(f64::NAN, |x| x.value);
    assert!((depth - 648.0 / 6858.0).abs() < 1e-12, "{depth}");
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
    // Eyes 5, ears 5, brows 4, cheeks 1.
    assert_eq!(pairs, 15);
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

// ---------------------------------------------------------------------------------------------
// FABRICA section 11, build item (a): the source range on a number.

/// The forty bodies of `tests/homo_bodies.rs` (`forty`), drawn the same way (no mesh built here):
/// statures spread over each sex's range, builds light to heavy, a trait at an extreme on every
/// fifth, a body the corpus refuses drawn again half a spread heavier.
pub(crate) fn forty() -> Vec<(String, Homo)> {
    let traits = ["legs", "shoulders", "hips", "waist", "chest", "thighs", "arms", "neck"];
    let narrow = |x: f64| f64::from(x as f32);
    (0..40)
        .map(|k| {
            let sex = Sex::BOTH[k % 2];
            let [short, tall] = specula_corpus::ansur::statures(sex).map(|mm| mm / 1000.0);
            let i = k / 2;
            let stature = short + 0.005 + (tall - short - 0.01) * ((i * 7) % 20) as f64 / 19.0;
            let mut build = -1.8 + 4.0 * ((i * 11) % 20) as f64 / 19.0;
            let set: Vec<(&str, f64)> = if i % 5 == 4 { vec![(traits[(i / 5) % traits.len()], if i % 2 == 0 { 3.0 } else { -3.0 })] } else { Vec::new() };
            let body = |build: f64| Body::with_build(sex, narrow(stature), narrow(build)).and_then(|b| b.with_traits(&set.iter().map(|(n, v)| (*n, narrow(*v))).collect::<Vec<_>>()));
            while body(build).is_err() {
                build += 0.5;
                assert!(build < 3.0, "{k}: no build of {stature} m is a body");
            }
            (format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}", sex.name()), Homo::new(&body(build).unwrap(), &SHAPING))
        })
        .collect()
}

/// Every number of a plan's features with its feature and point: (feature, point, number).
fn every_number(plan: &Plan) -> Vec<(String, Option<String>, Number)> {
    let mut out = Vec::new();
    for f in &plan.features {
        out.extend(f.numbers.iter().map(|n| (f.name.clone(), None, n.clone())));
        for p in &f.points {
            out.extend(p.numbers.iter().map(|n| (f.name.clone(), Some(p.name.clone()), n.clone())));
        }
    }
    out
}

/// The numbers carrying each statement, by (feature, number), once each.
fn carrying(plan: &Plan, code: &str) -> Vec<(String, String)> {
    let mut seen = Vec::new();
    for (f, _, n) in every_number(plan) {
        if n.range.code() == code && !seen.contains(&(f.clone(), n.name.clone())) {
            seen.push((f, n.name));
        }
    }
    seen
}

/// The person's plan holds every source range by its defaults, with every statement the text
/// gives where it gives it.
fn ranges_hold(man: &Homo) -> Result<(), String> {
    let plan = plan_for(man).map_err(|e| e.to_string())?;
    let outside = outside_sources(&plan);
    if !outside.is_empty() {
        return Err(format!("{outside:?}"));
    }
    let want = |code: &str, rows: &[(&str, &str)]| {
        let got = carrying(&plan, code);
        (got == rows.iter().map(|(f, n)| ((*f).to_owned(), (*n).to_owned())).collect::<Vec<_>>()).then_some(()).ok_or(format!("{code}: {got:?}"))
    };
    want("human", &[("eye_l", "height"), ("eye_l", "tilt"), ("mouth", "upper_protrusion"), ("mouth", "lower_protrusion"), ("mouth", "sulcus_depth"), ("brow_l", "orbit_height"), ("brow_l", "rim_back")])?;
    want("spread", &[("face", "skull_forward"), ("eye_l", "set"), ("eye_l", "back"), ("nose", "rise"), ("ear_l", "centre_rise"), ("jaw", "depth"), ("jaw", "rise")])?;
    want("unresolved", &[("chin", "forward_of_glabella")])?;
    // Build item (c) paid every owed range (P5, P6, P11, P12): none is owed.
    want("owed", &[])
}

/// A number of the person's plan by feature, point (`None`: any) and name.
fn number_of(plan: &Plan, feature: &str, point: Option<&str>, name: &str) -> Number {
    every_number(plan).into_iter().find(|(f, p, n)| f == feature && (point.is_none() || p.as_deref() == point) && n.name == name).map(|(_, _, n)| n).unwrap_or_else(|| panic!("{feature}.{point:?}.{name}"))
}

/// F5 and F6 off the person's plan against hand sums from B10's rows, each sex its own sample:
/// F5 the man's 6.300 / 31.085 to 16.300 / 31.075 and the woman's 6.610 / 29.905 to 16.550 /
/// 29.895 of the eye's opening; F6 the man's 5.05 ± 7.43 and the woman's 6.10 ± 8.57 degrees.
fn f5_f6_hold(sex: Sex) -> Result<(), String> {
    let man = person(sex);
    let plan = plan_for(&man).map_err(|e| e.to_string())?;
    let opening = Face::of(&man).map_err(|e| e.to_string())?.eye_opening;
    let (f5, f6, sample) = match sex {
        Sex::Male => ((6.300 / 31.085, 16.300 / 31.075), (5.05 - 7.43, 5.05 + 7.43), "vasanthakumar-2013-south-indian-men-n100"),
        Sex::Female => ((6.610 / 29.905, 16.550 / 29.895), (6.10 - 8.57, 6.10 + 8.57), "vasanthakumar-2013-south-indian-women-n100"),
    };
    for (name, (lo, hi)) in [("height", (f5.0 * opening, f5.1 * opening)), ("tilt", f6)] {
        let n = number_of(&plan, "eye_l", None, name);
        let SourceRange::Range(r) = &n.range else { return Err(format!("{name}: {:?}", n.range)) };
        let held = (r.least - lo).abs() < 1e-9 && (r.most - hi).abs() < 1e-9 && r.kind == RangeKind::Human { sample: sample.into() } && r.source == B10_EYE;
        if !held {
            return Err(format!("{sex:?} {name}: {r:?} against [{lo}, {hi}] of {sample}"));
        }
    }
    Ok(())
}

#[test]
fn both_sexes_f5_and_f6_are_read_off_the_plan() {
    for sex in [Sex::Male, Sex::Female] {
        f5_f6_hold(sex).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Review 11's seeds, each seen failing the checks above: 2, the woman's F6 rounded inward; 4,
/// the woman's F5 from the men's row. (Seed 5, P11's default moved inside the text's range with
/// its range left owed, went with the owed mark: P11 is attached, [`p11_and_f9_are_re_sourced_as_typed`].)
#[test]
fn review_11s_seeds_fail_the_plan_read_checks() {
    let seeded = |faults: Faults, check: &dyn Fn() -> Result<(), String>| {
        FAULTS.with(|c| c.set(faults));
        let r = check();
        FAULTS.with(|c| c.set(Faults::default()));
        r
    };
    assert!(seeded(Faults { f6_inward: true, ..Faults::default() }, &|| f5_f6_hold(Sex::Female)).is_err(), "seed 2 passed");
    assert!(seeded(Faults { f5_mens_row: true, ..Faults::default() }, &|| f5_f6_hold(Sex::Female)).is_err(), "seed 4 passed");
}

/// P12 is attached with build item (c): its default is a share of `f_M` (read off the plan, with
/// its range), so it lies inside its spread on every head, the smallest of review 4's grid the
/// corpus accepts (the woman of 1.409 m and 32.6 kg with `head` −3) among them, where the fixed
/// 10 mm before the item lay above it (with the face of that time). Since build item (L-a) her
/// lower face follows the risen sellion and her `f_M` is larger: her range's top is 10.376 mm, the
/// 10 mm now inside it (pinned below, moved on purpose). The gonion's depth in metres, read off the
/// emitted node, is the ratio times `f_M`.
#[test]
fn p12s_default_lies_inside_its_spread_on_a_small_head() {
    let (a, b) = gonion_depth_spread();
    let depth = |man: &Homo| {
        let plan = plan_for(man).unwrap();
        let n = number_of(&plan, "jaw", Some("gonion_l"), "depth");
        let f_m = F_M.with(std::cell::Cell::get);
        let SourceRange::Range(range) = n.range.clone() else { panic!("{:?}", n.range) };
        assert_eq!((n.unit, range.least, range.most, range.source.as_str()), (Unit::Ratio, a, b, B10_TABLE_A));
        let (s, body, out) = emitted(man, &Face::of(man).unwrap()).unwrap();
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let f_go = rel(man, points(&s, &all)["head.jaw.gonion_l"])[2];
        assert!((f_go - n.value * f_m).abs() < 1e-9, "{f_go} against {} x {f_m}", n.value);
        (n.value, f_m)
    };
    for sex in [Sex::Male, Sex::Female] {
        let (v, f_m) = depth(&person(sex));
        assert!(v >= a && v <= b, "{sex:?} {v} {f_m}");
    }
    let narrow = |x: f64| f64::from(x as f32);
    let [short, _] = specula_corpus::ansur::statures(Sex::Female).map(|mm| mm / 1000.0);
    let stature = short + 0.0005;
    let weight = Body::weights(Sex::Female, stature)[0] * 1.002;
    assert_eq!((format!("{stature:.3}"), format!("{weight:.1}")), ("1.409".to_owned(), "32.6".to_owned()));
    let body = Body::new(Sex::Female, narrow(stature), narrow(weight)).and_then(|b| b.with_traits(&[("head", -3.0)])).expect("the corpus accepts her");
    let (v, f_m) = depth(&Homo::new(&body, &SHAPING));
    assert!(v >= a && v <= b, "{v} against [{a}, {b}]");
    // The fixed 10 mm before item (c) lay above her range until item (L-a); her range's top now.
    assert_eq!(format!("{:.3}", b * f_m * 1000.0), "10.376", "her range's top");
}

#[test]
fn every_default_with_a_source_range_lies_inside_it() {
    for sex in [Sex::Male, Sex::Female] {
        ranges_hold(&person(sex)).unwrap_or_else(|e| panic!("{sex:?}: {e}"));
    }
    for (name, man) in forty() {
        ranges_hold(&man).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// The seed: a default tilt of 13° (inside the generator's range, outside the man's human range)
/// fails the check above and refuses the plan by name, with the range's numbers.
#[test]
fn a_seeded_default_outside_its_source_range_is_refused() {
    let man = person(Sex::Male);
    FAULTS.with(|c| c.set(Faults { tilt_outside: true, ..Faults::default() }));
    let (held, refused) = (ranges_hold(&man), plan_for(&man));
    FAULTS.with(|c| c.set(Faults::default()));
    assert!(held.is_err(), "the seeded tilt passed");
    match refused {
        Err(Refused::Source { feature, number, value, least, most, kind, source }) => {
            assert_eq!((feature.as_str(), number.as_str(), value, source.as_str()), ("eye_l", "tilt", 13.0, B10_EYE));
            assert_eq!(kind, RangeKind::Human { sample: "vasanthakumar-2013-south-indian-men-n100".into() });
            assert!((least + 2.38).abs() < 1e-9 && (most - 12.48).abs() < 1e-9, "{least} {most}");
        }
        other => panic!("{other:?}"),
    }
}

/// A face that is not the person's defaults, outside a source range and inside the generator's,
/// builds: the number is reported, never refused.
#[test]
fn a_recipes_value_outside_its_source_range_is_reported() {
    let man = person(Sex::Male);
    let face = Face { eye_tilt: 13.0, ..Face::of(&man).unwrap() };
    let plan = plan_with(&man, &face).expect("reported, not refused");
    let out = outside_sources(&plan);
    assert_eq!(out.iter().map(|o| (o.feature.as_str(), o.number.as_str(), o.read)).collect::<Vec<_>>(), [("eye_l", "tilt", 13.0)]);
    assert!(emitted(&man, &face).is_ok());
}

/// P18 carries no range and names the text item that resolves it; F3 (the eye's `drop`) is a
/// guard by construction and carries none ([`f3_is_a_guard_by_construction`]); P1, P5 (the eye's
/// `set` and its corners' `back`, its sum), P6, P11 and P12 are attached
/// ([`p1_sits_on_the_glabella_less_the_sellion`], [`p5s_range_sits_on_the_sum_of_set_and_back`],
/// [`p6_and_p12_are_re_sourced_as_typed`], [`p11_and_f9_are_re_sourced_as_typed`]), and no
/// number is owed.
#[test]
fn the_unresolved_carry_no_range_and_name_their_item_and_none_is_owed() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let plan = plan_for(&man).unwrap();
        let item = |feature: &str, number: &str| every_number(&plan).into_iter().find(|(f, _, n)| f == feature && n.name == number).map(|(_, _, n)| n.range).unwrap();
        assert_eq!(item("face", "skull_forward").code(), "spread");
        assert_eq!(item("eye_l", "drop"), SourceRange::NotSourced);
        assert_eq!(item("chin", "forward_of_glabella"), SourceRange::Unresolved { item: ITEM_CHIN.into() });
        assert_eq!((item("nose", "rise").code(), item("ear_l", "centre_rise").code(), item("jaw", "depth").code()), ("spread", "spread", "spread"));
        assert_eq!(item("ear_l", "tilt"), SourceRange::NotSourced);
        assert!(carrying(&plan, "owed").is_empty(), "{sex:?}");
    }
}

/// P5's range ([`corner_range`]), on the sum `set + back` (metres), read as that sum, attached
/// with build item (c) to the eye's `set` and both corners' `back` (read off the person's plan):
/// Young's 23 to 25 ±1 times the head length over his 204, "Item (c)'s text" (1): man [21.515,
/// 25.427], woman [20.471, 24.193] mm, ours 24.010; 22.8445 inside it. The sum is [`corner_ratio`]
/// of the head length, so no body of the forty lies outside it (under the old fixed 12 mm, seven
/// did: six women and the shortest man). A face whose sum leaves it reads the sum.
#[test]
fn p5s_range_sits_on_the_sum_of_set_and_back() {
    let head = |man: &Homo| man.body().dimension("head_length").unwrap() / 1000.0;
    let back = |face: &Face, h: f64| Number::new("back", EYE_CORNER_BACK, Unit::Ratio, Source::Engine).with_range(corner_range(face, h));
    for (sex, lo, hi, sum) in [(Sex::Male, 21.515, 25.427, 24.01), (Sex::Female, 20.471, 24.193, 22.8445)] {
        let man = person(sex);
        let face = Face::of(&man).unwrap();
        let n = back(&face, head(&man));
        let SourceRange::Range(r) = &n.range else { panic!("{:?}", n.range) };
        let s = r.sum.as_ref().unwrap();
        assert_eq!((s.name.as_str(), s.terms.as_slice(), r.kind.clone(), r.source.as_str()), ("set_back", ["set".to_owned(), "back".to_owned()].as_slice(), RangeKind::Spread { points: 3 }, B10_YOUNG));
        assert!((r.least * 1000.0 - lo).abs() < 0.0006 && (r.most * 1000.0 - hi).abs() < 0.0006 && (s.value * 1000.0 - sum).abs() < 1e-3, "{sex:?} {r:?}");
        assert!(n.outside().is_none(), "{sex:?}");
        // Attached on the plan, the same range on `set` and both corners' `back`.
        let plan = plan_for(&man).unwrap();
        let on_plan = every_number(&plan).into_iter().filter(|(f, _, x)| f == "eye_l" && (x.name == "set" || x.name == "back")).map(|(_, _, x)| x.range).collect::<Vec<_>>();
        assert_eq!(on_plan, vec![n.range.clone(); 3], "{sex:?}");
        let wide = Face { eye_set: 0.016, ..face };
        assert_eq!(back(&wide, head(&man)).outside().map(|(read, _)| read), Some(0.016 + wide.eye_radius), "{sex:?}");
    }
    let outside: Vec<String> = forty().into_iter().filter(|(_, man)| back(&Face::of(man).unwrap(), head(man)).outside().is_some()).map(|(name, _)| name).collect();
    assert!(outside.is_empty(), "the default P5 sum outside its range on {outside:?}");
}

// ---------------------------------------------------------------------------------------------
// FABRICA section 11, build item (c), the eye's half: F5, F6 and the corner's depth as a ratio.

/// B10's values as typed from section 1.3 (Vasanthakumar 2013), man; woman: the fissure's height
/// over the pupil (mm), its width (mm), its tilt (degrees).
const B10_FISSURE: [(f64, f64, f64); 2] = [(11.30, 31.08, 5.05), (11.58, 29.90, 6.10)];

/// The eye's item (c) defaults off the person's plan, against B10's values as typed and section
/// 11's arithmetic, to 1e-6 m: `height` 11.30/31.08 and 11.58/29.90 of the opening (10.383784;
/// 10.727960 mm), `tilt` 5.05; 6.10 degrees, both filed under `.section1_3` with the person's own
/// sex's Vasanthakumar sample, the file's values beside them; `ρ` 0.120348300; the median two's
/// `set` 12; 11.1245 mm and its sum 24.010; 22.8445 mm, `set` and `back` the engine's own.
fn eye_defaults_hold(sex: Sex) -> Result<(), String> {
    let man = person(sex);
    let plan = plan_for(&man).map_err(|e| e.to_string())?;
    let row = usize::from(sex == Sex::Female);
    let (h, w, t) = B10_FISSURE[row];
    let opening = [0.02856, 0.02770][row];
    let eye = |name: &str| number_of(&plan, "eye_l", None, name);
    let mut off = Vec::new();
    let mut near = |what: &str, got: f64, want: f64, tol: f64| {
        if (got - want).abs().is_nan() || (got - want).abs() > tol {
            off.push(format!("{what} {got} against {want}"));
        }
    };
    near("rho", corner_ratio().map_err(|e| e.to_string())?, 0.120_348_300, 1e-9);
    near("height", eye("height").value, h / w * opening, 1e-12);
    near("height (text, m)", eye("height").value, [10.383784e-3, 10.727960e-3][row], 1e-6);
    near("tilt", eye("tilt").value, t, 1e-12);
    near("set", eye("set").value, [12.0e-3, 11.1245e-3][row], 1e-6);
    near("set + back", eye("set").value + EYE_CORNER_BACK * eye("radius").value, [24.010e-3, 22.8445e-3][row], 1e-6);
    near("height_filed", eye("height_filed").value, h / 1000.0, 1e-12);
    near("fissure_width_filed", eye("fissure_width_filed").value, w / 1000.0, 1e-12);
    near("tilt_filed", eye("tilt_filed").value, t, 1e-12);
    for name in ["height", "tilt", "height_filed", "fissure_width_filed", "tilt_filed"] {
        let n = eye(name);
        if (n.source.clone(), n.sample.clone()) != (Source::Filed(B10_EYE.into()), Some(vasanthakumar_sample(row))) {
            off.push(format!("{name}: {:?} {:?}", n.source, n.sample));
        }
    }
    for name in ["set", "radius"] {
        let want = if name == "set" { Source::Engine } else { Source::Filed("B9-face-teeth-eye-ear-dimensions.section3".into()) };
        if eye(name).source != want {
            off.push(format!("{name}: {:?}", eye(name).source));
        }
    }
    if off.is_empty() { Ok(()) } else { Err(format!("{sex:?}: {}", off.join("; "))) }
}

#[test]
fn the_eyes_item_c_defaults_are_b10s_as_typed() {
    for sex in [Sex::Male, Sex::Female] {
        eye_defaults_hold(sex).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Section 11's "What the pictures should show after the change", items 3 and 5, as pins of the
/// asked points on the median two, against the same person with the old eye defaults (`set` 12
/// mm, `height` 0.35 of the opening, `tilt` 4°): on each side the outer corner rises against the
/// inner by opening × (sin `tilt` − sin 4°) more (0.52; 1.01 mm) and `upper` and `lower` are
/// (ratio − 0.35) × opening farther apart (0.39; 1.03 mm); every face node not of an eye is
/// exactly where it was, the brows included (they hang from the glabella's height and the
/// sellion's depth less 12 mm, never the pupil: [`brows_stand`]). **Not in the text** (the
/// lead's): the woman's `set` falls by
/// 0.8755 mm, so her eyes' five nodes come forward by that much, at the same `x` and `y` save the
/// eye's rise; the man's eye depths do not move (his `set` stays 12 mm). Item 5 lists "the eyes'
/// corners' depth" among what does not move: true of the man only.
///
/// Items 1 and 4 likewise, the "before" with P6's and P12's old defaults (`Faults::before_c`):
/// `head.nose.tip` is (13/53 − 0.15) × the nose's length higher (4.95; 4.59 mm) at the same `x`
/// and depth; each gonion is 10 mm less 648/6858; 696/6453 of `f_M` nearer the tragion in depth
/// (1.48; 0.82 mm on the anchor of item (L-a); 2.25; 1.63 before it) at the `x` and height it had; `head.nose.base` and `head.face.sellion` do not
/// move (nor any other node: the loop below). Item 2 likewise, the "before" with P11's centre at
/// the tragion's height and F9's 15°: the ear's five nodes, and only they, move with its centre
/// (and `top` and `bottom` with the turn as well), the tragion not at all.
/// The rim's crest (the lead's ruling of 2026-12-17) on the ear tilted `tilt` degrees: its back
/// reach `along` and its rise `up` in the ear's plane as it lies back by [`ear_lie`] about its
/// front edge; `(rise above the ear's centre, depth)`.
fn rim_crest(face: &Face, tilt: f64) -> (f64, f64) {
    let (sin_a, cos_a) = dmath::sin_cos_f64(tilt.to_radians());
    let (back, crest) = (face.ear_breadth * cos_a, EAR_CREST * face.ear_thickness);
    let (st, ct) = dmath::sin_cos_f64(ear_lie(back, crest, face.ear_protrusion));
    let (along, up) = (back * ct - crest * st, face.ear_breadth * sin_a);
    (-along * sin_a + up * cos_a, -along * cos_a - up * sin_a)
}

fn rim_rise(face: &Face, tilt: f64) -> f64 {
    rim_crest(face, tilt).0
}

fn rim_back(face: &Face, tilt: f64) -> f64 {
    rim_crest(face, tilt).1
}

fn pictures_hold(sex: Sex) -> Result<(), String> {
    let man = person(sex);
    let now = Face::of(&man).map_err(|e| e.to_string())?;
    let before = Face { eye_set: 0.012, eye_height: 0.35 * now.eye_opening, eye_tilt: 4.0, ear_tilt: 15.0, ..now.clone() };
    let at = |face: &Face| -> Result<BTreeMap<String, [f64; 3]>, String> {
        let (s, body, out) = emitted(&man, face).map_err(|e| e.to_string())?;
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        Ok(points(&s, &all).into_iter().filter(|(k, _)| k.starts_with("head.")).map(|(k, p)| (k, rel(&man, p))).collect())
    };
    FAULTS.with(|c| c.set(Faults { before_c: true, ..Faults::default() }));
    let a = at(&before);
    FAULTS.with(|c| c.set(Faults::default()));
    let (a, b) = (a?, at(&now)?);
    let row = usize::from(sex == Sex::Female);
    let (h, w, t) = B10_FISSURE[row];
    let opening = [0.02856, 0.02770][row];
    let sin = |deg: f64| dmath::sin_cos_f64(deg.to_radians()).0;
    let forward = 0.012 - now.eye_set;
    let mut off = Vec::new();
    for side in ["l", "r"] {
        let p = |m: &BTreeMap<String, [f64; 3]>, n: &str| m[&format!("head.eye_{side}.{n}")];
        let rise = |m: &BTreeMap<String, [f64; 3]>| p(m, "outer")[1] - p(m, "inner")[1];
        let apart = |m: &BTreeMap<String, [f64; 3]>| p(m, "upper")[1] - p(m, "lower")[1];
        let (more, wider) = (rise(&b) - rise(&a), apart(&b) - apart(&a));
        if (more - opening * (sin(t) - sin(4.0))).abs() > 1e-6 || (more * 1000.0 - [0.52, 1.01][row]).abs() > 0.005 {
            off.push(format!("eye_{side}: the outer corner rises {more} more"));
        }
        if (wider - (h / w - 0.35) * opening).abs() > 1e-6 || (wider * 1000.0 - [0.39, 1.03][row]).abs() > 0.005 {
            off.push(format!("eye_{side}: upper and lower {wider} farther apart"));
        }
    }
    // Items 1 and 4: the tip's rise and the gonion's depth, from the values typed from section
    // 11's table and B10 (Young 13/53; Robbins levelled 648/6858, 696/6453), the nose's length
    // and `f_M` read off the person.
    let tip_up = (13.0 / 53.0 - 0.15) * now.nose_length;
    let f_m = a["head.face.menton"][2];
    let nearer = 0.010 - [648.0 / 6858.0, 696.0 / 6453.0][row] * f_m;
    if (tip_up * 1000.0 - [4.95, 4.59][row]).abs() > 0.005 || (nearer * 1000.0 - [1.48, 0.82][row]).abs() > 0.005 {
        off.push(format!("the tip {tip_up} m higher, the gonion {nearer} m nearer"));
    }
    // Item 2: the ear's centre −4/66 of its length below the tragion (Young #43, #44), so
    // `front`, `back` and `rim` are 3.89; 3.60 mm lower at the same `x` and depth. `top` and
    // `bottom` are not "at the same depth", as the text's item 2 says: they also turn with F9's
    // tilt, 15° to 14.85°, half the ear's length about its centre, so each moves by the centre's
    // drop plus ±(L/2)(cos 14.85° − cos 15°) in height and ±(L/2)(sin 15° − sin 14.85°) in depth
    // (`top` up and forward, `bottom` down and back): derived here from the two angles typed and the
    // ear's length, not from the code.
    let drop = 4.0 / 66.0 * now.ear_length;
    if (drop * 1000.0 - [3.89, 3.60][row]).abs() > 0.005 {
        off.push(format!("the ear's centre {drop} m lower"));
    }
    let (sin_now, cos_now) = dmath::sin_cos_f64(14.85f64.to_radians());
    let (sin_old, cos_old) = dmath::sin_cos_f64(15.0f64.to_radians());
    let half = now.ear_length / 2.0;
    let (turn_up, turn_fwd) = (half * (cos_now - cos_old), half * (sin_old - sin_now));
    for (k, p) in &a {
        let q = b[k];
        // An eye's inner and outer corners turn with the tilt and its upper and lower part with
        // the height (the pins above): only their depth is read here. The brows hang from the
        // sellion's depth, not the pupil's, and stay where they were. The tip moves up by
        // `tip_up` and each gonion back by `nearer`, to 1e-6 m, nothing else of theirs.
        let same = |i: usize| (q[i] - p[i]).abs() <= 1e-12;
        let held_xy = k.ends_with(".pupil");
        let moved = if k.starts_with("head.eye_") {
            (q[2] - p[2] - forward).abs() > 1e-12 || (held_xy && !(same(0) && same(1)))
        } else if k == "head.nose.tip" {
            (q[1] - p[1] - tip_up).abs() > 1e-6 || !(same(0) && same(2))
        } else if k.starts_with("head.jaw.gonion_") {
            (p[2] - q[2] - nearer).abs() > 1e-6 || !(same(0) && same(1))
        } else if k.starts_with("head.ear_") {
            // The ear's five nodes, each by its own rule above; the tragion is not one of them.
            let (up, fwd) = match k.rsplit('.').next() {
                Some("top") => (turn_up - drop, turn_fwd),
                Some("bottom") => (-turn_up - drop, -turn_fwd),
                // The rim (the lead's ruling of 2026-12-17) also moves with the tilt: its rise
                // above the centre and its depth are the crest's on the ear lying back.
                Some("rim") => (rim_rise(&now, 14.85) - rim_rise(&before, 15.0) - drop, rim_back(&now, 14.85) - rim_back(&before, 15.0)),
                _ => (-drop, 0.0),
            };
            (q[1] - p[1] - up).abs() > 1e-6 || (q[2] - p[2] - fwd).abs() > 1e-6 || !same(0)
        } else {
            !(0..3).all(same)
        };
        if moved {
            off.push(format!("{k} {p:?} to {q:?}"));
        }
    }
    if (forward * 1000.0 - [0.0, 0.8755][row]).abs() > 1e-3 {
        off.push(format!("the eyes came forward {forward} m"));
    }
    if off.is_empty() { Ok(()) } else { Err(format!("{sex:?}: {}", off.join("; "))) }
}

/// (t1) The brow's four nodes by its own rule (FABRICA section 11, "The brow's own rule", BR4 and
/// BR7), on both sides, to 1e-6 m: the peak at the pupil's `x`, the glabella's height less `drop`,
/// and `ridge` in front of the sellion's depth less 12 mm; `inner` and `outer` at the peak's
/// height, half the brow's length to each side, `inner` at the peak's depth and `outer` at the
/// sellion's depth less `rim_back`, typed here by sex (Young 1993: 32.99; 29.56 mm); `orbit` at
/// the pupil's `x`, Scarlat's OBH above T typed here by sex (33.2; 32.8 mm), at the peak's depth.
/// The typed values are the defaults' (`orbit_height`, `rim_back`): `face` may change any other
/// number. And the nodes' asks (review rev-brow/2, finding 1): `orbit` a [`vinculum::Kind::Place`]
/// with the peak's direction, `outer` carrying exactly `end_drop` (its depth is a number of its
/// feature). `Err` with what is off.
fn brows_stand(man: &Homo, face: &Face) -> Result<(), String> {
    let (s, body, out) = emitted(man, face).map_err(|e| e.to_string())?;
    let node = |name: String| out.iter().find(|n| n.name == name).ok_or(format!("no {name}"));
    let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
    let at: BTreeMap<String, [f64; 3]> = points(&s, &all).into_iter().map(|(k, p)| (k, rel(man, p))).collect();
    let row = usize::from(man.body().sex() == Sex::Female);
    let (orbit, rim_back) = ([0.0332, 0.0328][row], [0.03299, 0.02956][row]);
    let mut off = Vec::new();
    for (side, x) in [("l", 1.0), ("r", -1.0)] {
        let pupil = at[&format!("head.eye_{side}.pupil")];
        let (y_peak, f_sellion) = (at["head.face.glabella"][1] - face.brow_drop, at["head.face.sellion"][2]);
        let f_peak = f_sellion - 0.012 + face.brow_ridge;
        for (point, want) in [
            ("inner", [pupil[0] - x * 0.5 * face.brow_length, y_peak, f_peak]),
            ("peak", [pupil[0], y_peak, f_peak]),
            ("outer", [pupil[0] + x * 0.5 * face.brow_length, y_peak, f_sellion - rim_back]),
            ("orbit", [pupil[0], orbit, f_peak]),
        ] {
            let got = at[&format!("head.brow_{side}.{point}")];
            if (0..3).any(|k| (got[k] - want[k]).abs() > 1e-6) {
                off.push(format!("brow_{side}.{point} {got:?} against {want:?}"));
            }
        }
        let (orbit, peak, outer) = (node(format!("head.brow_{side}.orbit"))?, node(format!("head.brow_{side}.peak"))?, node(format!("head.brow_{side}.outer"))?);
        if orbit.kind != vinculum::Kind::Place || orbit.direction != peak.direction {
            off.push(format!("brow_{side}.orbit is {:?} toward {:?}, the peak toward {:?}", orbit.kind, orbit.direction, peak.direction));
        }
        let names: Vec<&str> = outer.numbers.iter().map(|x| x.name.as_str()).collect();
        if names != ["end_drop"] {
            off.push(format!("brow_{side}.outer carries {names:?}"));
        }
    }
    if off.is_empty() { Ok(()) } else { Err(off.join("; ")) }
}

#[test]
fn the_brows_stand_on_the_glabella_and_the_orbit() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let face = Face::of(&man).unwrap();
        brows_stand(&man, &face).unwrap_or_else(|e| panic!("{sex:?}: {e}"));
        // At the default `ridge`, 12 mm, the peak's depth is the sellion's: a `ridge` of 5 mm
        // tells the orbit at the peak's depth from one at the sellion's (rev-brow/2, seed r1).
        brows_stand(&man, &Face { brow_ridge: 0.005, ..face }).unwrap_or_else(|e| panic!("{sex:?}, ridge 5 mm: {e}"));
    }
    for (name, man) in forty() {
        brows_stand(&man, &Face::of(&man).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// (t2) The brow's two human ranges (BR5, rule (1)), off the person's plan, to 1e-9 m:
/// `orbit_height` Scarlat's 33.2 ± (6.48 + 0.015) widened by 0.05, [26.655, 39.745]; 32.8 ± (6.24 +
/// 0.015) widened by 0.05, [26.495, 39.105] (the mean's half digit 0.05, the SD's 0.005), printed
/// whole; `rim_back` Young 1993's 32.99 ± (10.32 + 0.015) widened by 0.005, [22.65, 43.33]; 29.56 ±
/// (11.40 + 0.015) widened by 0.005, [18.14, 40.98]. Each a human range of its sample by sex, filed
/// under B11's section 14 and 15, its default the sample's mean, the number and the range carrying
/// the same sample; `drop` carries none (the engine's own). On the median two and on the forty,
/// whose body 0 (a woman) has her peak at 38.83 mm, under her sex's top: the ends are the sex's on
/// every body, cut on none (rev-brow/2, seed r6).
#[test]
fn the_brows_ranges_are_the_rules() {
    let mut bodies: Vec<(String, Homo)> = [Sex::Male, Sex::Female].map(|sex| (format!("{sex:?}"), person(sex))).into();
    bodies.extend(forty());
    let mut under_the_top = Vec::new();
    for (who, man) in &bodies {
        let row = usize::from(man.body().sex() == Sex::Female);
        let sex = man.body().sex();
        let plan = plan_for(man).unwrap();
        let brow = |name: &str| number_of(&plan, "brow_l", None, name);
        let cases = [
            ("orbit_height", [(26.655, 39.745), (26.495, 39.105)][row], [0.0332, 0.0328][row], ["scarlat-2026-romanian-men-n78", "scarlat-2026-romanian-women-n85"][row], "B11-eye-height-sellion-orbit-toes-fingers.section14", scarlat_sample(row)),
            ("rim_back", [(22.65, 43.33), (18.14, 40.98)][row], [0.03299, 0.02956][row], ["young-1993-us-civilian-men-n38", "young-1993-us-civilian-women-n58"][row], "B11-eye-height-sellion-orbit-toes-fingers.section15", young_1993_sample(row)),
        ];
        for (name, (lo, hi), value, kind, id, sample) in cases {
            let n = brow(name);
            let SourceRange::Range(r) = &n.range else { panic!("{who} {name}: {:?}", n.range) };
            assert!((r.least - lo / 1000.0).abs() < 1e-9 && (r.most - hi / 1000.0).abs() < 1e-9, "{who} {name}: [{}, {}]", r.least, r.most);
            assert_eq!((&r.kind, r.source.as_str(), &r.sample, r.sum.as_ref()), (&RangeKind::Human { sample: kind.into() }, id, &sample, None), "{who} {name}");
            assert!((n.value - value).abs() < 1e-12, "{who} {name}: {}", n.value);
            assert_eq!((&n.source, n.sample.as_ref()), (&Source::Filed(id.into()), Some(&sample)), "{who} {name}");
        }
        assert_eq!(brow("drop").range, SourceRange::NotSourced, "{who}");
        assert_eq!((brow("drop").value, &brow("drop").source), (0.0, &Source::Engine), "{who}");
        // The bodies whose peak stands under the sex's top: the whole range is printed on them too.
        let face = Face::of(man).unwrap();
        let (s, body, out) = emitted(man, &face).unwrap();
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let peak = rel(man, points(&s, &all)["head.brow_l.peak"])[1] * 1000.0;
        if peak < [39.745, 39.105][row] {
            under_the_top.push((who.clone(), format!("{sex:?} {peak:.2}")));
        }
    }
    // The case is reached: body 0, the woman whose peak is 38.83 mm, is among them.
    assert!(under_the_top.iter().any(|(who, p)| who.starts_with("0: ") && p.ends_with("38.83")), "{under_the_top:?}");
    // The samples as B11 gives them: Scarlat's 78 men and 85 women (adults, CT, CC BY 4.0), Young
    // 1993's row of 38 men and 58 women (17 to 69, public domain), both measured means.
    for (row, sex) in [(0, Sexes::Men), (1, Sexes::Women)] {
        let (a, b) = (scarlat_sample(row), young_1993_sample(row));
        assert_eq!((a.study.as_str(), a.sex, a.size, &a.age, a.statistic, a.licence), ("scarlat-2026", sex, Size::BySex { men: Count::Of(78), women: Count::Of(85) }, &Age::Said("adults".into()), Statistic::MeasuredMean, Licence::CcBy));
        assert_eq!((b.study.as_str(), b.sex, b.size, &b.age, b.statistic, b.licence), ("young-1993", sex, Size::BySex { men: Count::Of(38), women: Count::Of(58) }, &Age::Years { least: 17, most: 69 }, Statistic::MeasuredMean, Licence::PublicDomain));
    }
}

/// (t3) Refused by name (BR5): the median man with the eye's `drop` −10 mm (his upper lid then at
/// 39.67 since the form mend's `FISSURE_DROP` lowered the upper lid by a tenth of the fissure, 40.71 in FABRICA's text; the margin at 33.20) by order 1, `head.eye_l.upper` against `head.brow_l.orbit` (R1);
/// the median woman with `orbit_height` 40 mm and `drop` 1 mm (the peak at 39.75) by order 1,
/// `head.brow_l.orbit` against `head.brow_l.peak` (R4); a face with `drop` 5.1 mm by
/// [`Face::check`], `brow.drop` out of its range (the range, the engine's own, and no relation).
#[test]
fn the_brows_order_refuses_by_name() {
    let man = person(Sex::Male);
    let face = Face::of(&man).unwrap();
    match emitted(&man, &Face { eye_drop: -0.010, ..face.clone() }) {
        Err(PlanRefused::Order { order, below, above, below_at, above_at }) => {
            assert_eq!((order, below.as_str(), above.as_str()), (1, "head.eye_l.upper", "head.brow_l.orbit"));
            let t = rel(&man, [0.0; 3])[1];
            assert_eq!((format!("{:.2}", (below_at + t) * 1000.0), format!("{:.2}", (above_at + t) * 1000.0)), ("39.67".to_owned(), "33.20".to_owned()));
        }
        other => panic!("R1: {:?}", other.map(|o| o.2.len())),
    }
    let woman = person(Sex::Female);
    let hers = Face::of(&woman).unwrap();
    match emitted(&woman, &Face { brow_orbit_height: 0.040, brow_drop: 0.001, ..hers.clone() }) {
        Err(PlanRefused::Order { order, below, above, above_at, .. }) => {
            assert_eq!((order, below.as_str(), above.as_str()), (1, "head.brow_l.orbit", "head.brow_l.peak"));
            assert_eq!(format!("{:.2}", (above_at + rel(&woman, [0.0; 3])[1]) * 1000.0), "39.75");
        }
        other => panic!("R4: {:?}", other.map(|o| o.2.len())),
    }
    match (Face { brow_drop: 0.0051, ..hers.clone() }).check() {
        Err(Refused::Range { feature: "brow", number: "drop", value, least, most }) => assert_eq!((value, least, most), (0.0051, -0.005, 0.005)),
        other => panic!("drop 5.1 mm: {other:?}"),
    }
    // The generator's ranges of the two measured numbers (BR5: the sexes' human ranges joined and
    // rounded out to the millimetre): `orbit_height` 26 to 40 mm, `rim_back` 18 to 44 mm, each
    // end accepted and a tenth of a millimetre past it refused (rev-brow/2, seeds r9 and r11).
    for (number, past, end, least, most) in [("orbit_height", 0.0401, 0.040, 0.026, 0.040), ("rim_back", 0.0179, 0.018, 0.018, 0.044)] {
        let with = |v: f64| if number == "orbit_height" { Face { brow_orbit_height: v, ..hers.clone() } } else { Face { brow_rim_back: v, ..hers.clone() } };
        match with(past).check() {
            Err(Refused::Range { feature: "brow", number: n, value, least: l, most: m }) if n == number => assert_eq!((value, l, m), (past, least, most), "{number}"),
            other => panic!("{number} {past}: {other:?}"),
        }
        assert!(with(end).check().is_ok(), "{number} {end}: {:?}", with(end).check());
    }
}

#[test]
fn the_pictures_items_1_to_5_hold_as_pins() {
    for sex in [Sex::Male, Sex::Female] {
        pictures_hold(sex).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// P6 and P12 re-sourced (FABRICA section 11, build item (c)), each value typed here from the
/// table and B10, not read from the code: the tip's `rise` 13/53 of the nose's length (Young's mid
/// size by heights: #120 − #106 = 161 − 148 over #120 − #111 = 161 − 108), its spread 12/54 to
/// 16/54, 12.75; 11.82 mm on the median two, Young's design values with his printed rows beside it
/// (the woman's labelled: the man's ratio on her nose, the man's rows as filed); the gonion's
/// `depth` 648/6858; 696/6453 of `f_M` (Robbins's mid male and small female, levelled 7.264/76.882
/// and 9.020/83.629), its spread [0.071578, 0.154134], 8.52; 9.18 mm on the anchor of item (L-a) (7.75; 8.37 before it), with Table A's tabulated
/// depths (12; 13 and 84; 89 in front of the tragion), the levelled ones and the pitch (its
/// tangent 6/89; 5/77) beside it. Positions read off the emitted nodes, to 1e-6 m.
#[test]
fn p6_and_p12_are_re_sourced_as_typed() {
    for (sex, row) in [(Sex::Male, 0), (Sex::Female, 1)] {
        let man = person(sex);
        let plan = plan_for(&man).unwrap();
        let face = Face::of(&man).unwrap();
        let her = |rule: &str| (sex == Sex::Female).then(|| Extension { rows: Sexes::Men, rule: rule.to_owned() });
        // P6.
        let tip = number_of(&plan, "nose", Some("tip"), "rise");
        assert!((tip.value - 13.0 / 53.0).abs() < 1e-12 && tip.unit == Unit::Ratio, "{sex:?} {tip:?}");
        assert_eq!((&tip.source, tip.sample.as_ref().map(|s| (s.study.as_str(), s.statistic)), &tip.extension), (&Source::Filed(B10_YOUNG.into()), Some(("young-1988", Statistic::DesignValue)), &her(MANS_RATIO)), "{sex:?}");
        let SourceRange::Range(r) = &tip.range else { panic!("{sex:?} {:?}", tip.range) };
        assert!((r.least - 12.0 / 54.0).abs() < 1e-12 && (r.most - 16.0 / 54.0).abs() < 1e-12 && r.kind == RangeKind::Spread { points: 3 } && r.source == B10_YOUNG && r.sum.is_none(), "{sex:?} {r:?}");
        for (name, mm) in [("sellion_filed", 108.0), ("pronasale_filed", 148.0), ("subnasale_filed", 161.0)] {
            let n = number_of(&plan, "nose", None, name);
            assert!((n.value - mm / 1000.0).abs() < 1e-12 && n.unit == Unit::M && n.source == Source::Filed(B10_YOUNG.into()) && n.extension == her(MANS_ROW), "{sex:?} {n:?}");
            assert_eq!(n.sample.as_ref().map(|s| s.study.as_str()), Some("young-1988"));
        }
        // P12.
        let depth = number_of(&plan, "jaw", Some("gonion_l"), "depth");
        let ratio = [648.0 / 6858.0, 696.0 / 6453.0][row];
        assert!((depth.value - ratio).abs() < 1e-12 && depth.unit == Unit::Ratio && depth.extension.is_none(), "{sex:?} {depth:?}");
        assert_eq!((&depth.source, depth.sample.as_ref().map(|s| (s.study.as_str(), s.statistic))), (&Source::Filed(B10_TABLE_A.into()), Some(("robbins-1983", Statistic::DummySpecification))), "{sex:?}");
        let SourceRange::Range(r) = &depth.range else { panic!("{sex:?} {:?}", depth.range) };
        assert!((r.least - 0.071_578).abs() < 1e-6 && (r.most - 0.154_134).abs() < 1e-6 && r.kind == RangeKind::Spread { points: 3 } && r.source == B10_TABLE_A, "{sex:?} {r:?}");
        let typed = [[12.0, 84.0, 7.264, 76.882], [13.0, 89.0, 9.020, 83.629]][row];
        for (name, mm, within) in [("gonion_depth_filed", typed[0], 1e-9), ("gnathion_depth_filed", typed[1], 1e-9), ("gonion_depth_levelled_filed", typed[2], 5e-4), ("gnathion_depth_levelled_filed", typed[3], 5e-4)] {
            let n = number_of(&plan, "jaw", None, name);
            assert!((n.value * 1000.0 - mm).abs() < within && n.unit == Unit::M && n.source == Source::Filed(B10_TABLE_A.into()) && n.extension.is_none(), "{sex:?} {n:?} against {mm}");
        }
        let pitch = number_of(&plan, "jaw", None, "pitch_filed");
        let (sin, cos) = dmath::sin_cos_f64(pitch.value.to_radians());
        assert!((sin / cos - [6.0 / 89.0, 5.0 / 77.0][row]).abs() < 1e-12 && pitch.unit == Unit::Deg, "{sex:?} {pitch:?}");
        // The nodes, read off the emitted plan (metres above `T`).
        let (s, body, out) = emitted(&man, &face).unwrap();
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at: BTreeMap<String, [f64; 3]> = points(&s, &all).into_iter().map(|(k, p)| (k, rel(&man, p))).collect();
        let up = at["head.nose.tip"][1] - at["head.nose.base"][1];
        assert!((up - 13.0 / 53.0 * face.nose_length).abs() < 1e-6 && (up * 1000.0 - [12.75, 11.82][row]).abs() < 0.005, "{sex:?} tip {up}");
        let f_go = at["head.jaw.gonion_l"][2];
        assert!((f_go - ratio * at["head.face.menton"][2]).abs() < 1e-6 && (f_go * 1000.0 - [8.52, 9.18][row]).abs() < 0.005, "{sex:?} gonion {f_go}");
    }
}

/// P11 and F9 re-sourced (FABRICA section 11, build item (c)), each value typed here from the
/// table and B10, not read from the code: the ear's `centre_rise` −4/66 of its length (Young's mid
/// size, #44 29 less half #43 66), its spread −5.25/68.5 to −2.25/64.5 (the large size's centre
/// −4.5 ± 0.75 over 69 ∓ 0.5, the small's −3 over 64), −3.89; −3.60 mm on the median two, on
/// every one of the ear's five nodes, with Young's printed #43 and #44 beside it (the woman's
/// labelled); the ear's `tilt` 14.85° on both sexes ((15.1 + 14.6)/2, Acharya, sexes pooled, n 40),
/// not sourced, with the two sides as printed beside it. Positions read off the emitted nodes, to
/// 1e-6 m: `front`, `back` and `rim` at the centre's height, `top` and `bottom` half the ear's
/// length from it along the tilt.
#[test]
fn p11_and_f9_are_re_sourced_as_typed() {
    for (sex, row) in [(Sex::Male, 0), (Sex::Female, 1)] {
        let man = person(sex);
        let plan = plan_for(&man).unwrap();
        let face = Face::of(&man).unwrap();
        let her = |rule: &str| (sex == Sex::Female).then(|| Extension { rows: Sexes::Men, rule: rule.to_owned() });
        // P11, on every ear node.
        for point in ["top", "bottom", "front", "back", "rim"] {
            let rise = number_of(&plan, "ear_l", Some(point), "centre_rise");
            assert!((rise.value + 4.0 / 66.0).abs() < 1e-12 && rise.unit == Unit::Ratio, "{sex:?} {point} {rise:?}");
            assert_eq!((&rise.source, rise.sample.as_ref().map(|s| (s.study.as_str(), s.statistic)), &rise.extension), (&Source::Filed(B10_YOUNG.into()), Some(("young-1988", Statistic::DesignValue)), &her(MANS_RATIO)), "{sex:?} {point}");
            let SourceRange::Range(r) = &rise.range else { panic!("{sex:?} {:?}", rise.range) };
            assert!((r.least + 5.25 / 68.5).abs() < 1e-12 && (r.most + 2.25 / 64.5).abs() < 1e-12 && r.kind == RangeKind::Spread { points: 3 } && r.source == B10_YOUNG && r.sum.is_none(), "{sex:?} {r:?}");
            assert!((r.least + 0.0766).abs() < 5e-5 && (r.most + 0.0349).abs() < 5e-5, "the text's [-0.0766, -0.0349]: {r:?}");
        }
        for (name, mm) in [("length_filed", 66.0), ("above_tragion_filed", 29.0)] {
            let n = number_of(&plan, "ear_l", None, name);
            assert!((n.value - mm / 1000.0).abs() < 1e-12 && n.unit == Unit::M && n.source == Source::Filed(B10_YOUNG.into()) && n.extension == her(MANS_ROW), "{sex:?} {n:?}");
            assert_eq!(n.sample.as_ref().map(|s| s.study.as_str()), Some("young-1988"));
        }
        // F9.
        let acharya = Sample {
            study: "acharya-2025".into(),
            population: "South Indian".into(),
            sex: Sexes::Both,
            size: Size::Pooled { n: 40 },
            age: Age::Said("young adults".into()),
            statistic: Statistic::MeasuredMean,
            licence: Licence::CcBy,
        };
        let id = "B10-measured-landmarks-hands-feet-trunk.section1_7";
        let tilt = number_of(&plan, "ear_l", None, "tilt");
        assert!((tilt.value - 14.85).abs() < 1e-12 && tilt.unit == Unit::Deg && tilt.range == SourceRange::NotSourced && tilt.extension.is_none(), "{sex:?} {tilt:?}");
        assert_eq!((&tilt.source, tilt.sample.as_ref()), (&Source::Filed(id.into()), Some(&acharya)), "{sex:?}");
        for (name, deg) in [("tilt_right_filed", 15.1), ("tilt_left_filed", 14.6)] {
            let n = number_of(&plan, "ear_l", None, name);
            assert!((n.value - deg).abs() < 1e-12 && n.unit == Unit::Deg && n.source == Source::Filed(id.into()) && n.sample.as_ref() == Some(&acharya) && n.extension.is_none(), "{sex:?} {n:?}");
        }
        // The nodes, read off the emitted plan (metres above `T`), against the tragion.
        let (s, body, out) = emitted(&man, &face).unwrap();
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at: BTreeMap<String, [f64; 3]> = points(&s, &all).into_iter().map(|(k, p)| (k, rel(&man, p))).collect();
        let tragion = at["head.face.tragion_l"];
        let centre = -4.0 / 66.0 * face.ear_length;
        assert!((centre * 1000.0 + [3.89, 3.60][row]).abs() < 0.005, "{sex:?} centre {centre}");
        for point in ["front", "back"] {
            let y = at[&format!("head.ear_l.{point}")][1] - tragion[1];
            assert!((y - centre).abs() < 1e-6, "{sex:?} {point} {y}");
        }
        // The rim since the lead's ruling of 2026-12-17 (the form mend): the crest of the back rim
        // on the ear as it lies back about its front edge, level with the ear's centre up its
        // tilted axis, so it stands `rim_rise` above the centre.
        let y_rim = at["head.ear_l.rim"][1] - tragion[1];
        assert!((y_rim - centre - rim_rise(&face, 14.85)).abs() < 1e-6, "{sex:?} rim {y_rim}");
        let (sin, cos) = dmath::sin_cos_f64(14.85f64.to_radians());
        let c_back = 0.5 * face.ear_breadth;
        for (point, sign) in [("top", 1.0), ("bottom", -1.0)] {
            let p = at[&format!("head.ear_l.{point}")];
            let (y, f) = (p[1] - tragion[1], p[2] - tragion[2]);
            let (want_y, want_f) = (centre + sign * face.ear_length / 2.0 * cos, -c_back - sign * face.ear_length / 2.0 * sin);
            assert!((y - want_y).abs() < 1e-6 && (f - want_f).abs() < 1e-6, "{sex:?} {point} ({y}, {f}) against ({want_y}, {want_f})");
        }
    }
}


/// The rounding rule on one worked row by hand from the text's printed numbers: F5's man,
/// (11.30 − 0.005 − 3 × (1.66 + 0.005)) / (31.08 + 0.005) = 6.300 / 31.085 and (11.30 + 0.005 +
/// 4.995) / (31.08 − 0.005) = 16.300 / 31.075; the woman's 6.610 / 29.905 and 16.550 / 29.895.
#[test]
fn the_rounding_rule_on_f5_by_hand() {
    let (lo, hi) = human_ratio(11.30, 1.66, 31.08, HALF_CENTI);
    assert!((lo - 6.300 / 31.085).abs() < 1e-12 && (hi - 16.300 / 31.075).abs() < 1e-12, "{lo} {hi}");
    let (lo, hi) = human_ratio(11.58, 1.65, 29.90, HALF_CENTI);
    assert!((lo - 6.610 / 29.905).abs() < 1e-12 && (hi - 16.550 / 29.895).abs() < 1e-12, "{lo} {hi}");
    // F6: 5.05 ± (0.005 + 3 × 2.475), 6.10 ± (0.005 + 3 × 2.855).
    let (lo, hi) = human(5.05, 2.47, HALF_CENTI);
    assert!((lo - (5.05 - 7.43)).abs() < 1e-12 && (hi - (5.05 + 7.43)).abs() < 1e-12, "{lo} {hi}");
    let man = person(Sex::Male);
    let plan = plan_for(&man).unwrap();
    let height = every_number(&plan).into_iter().find(|(f, _, n)| f == "eye_l" && n.name == "height").unwrap().2;
    let SourceRange::Range(r) = height.range else { panic!() };
    assert!((r.least - 6.300 / 31.085 * 0.02856).abs() < 1e-12 && (r.most - 16.300 / 31.075 * 0.02856).abs() < 1e-12, "{r:?}");
}

/// The three ranges the text left to this item, computed: Robbins's three specifications
/// levelled as the text prints them (7.26, 9.02, 13.65 and 76.88, 83.63, 99.55 in front; 37.77 /
/// 108.42, 23.89 / 85.60, 25.11 / 95.84 for `p`), the rounding rule by its letter (every printed
/// Table A coordinate ±0.5 mm, at the 2⁸ corners): P12's spread [0.071578, 0.154134] of `f_M`
/// (recorded for item (c), P12 being owed; on the anchor of item (L-a) the median man 6.453 to 13.897 mm, the woman 6.091 to
/// 13.116; before it 5.869 to 12.638 and 5.556 to 11.965), `p` in [0.243320, 0.362930], and so the woman's `rise` in [0.322, 0.621] (and the
/// man's [0.348, 0.645]; before it [0.381, 0.713] and [0.403, 0.732]).
#[test]
fn p12s_spread_and_p13s_widened_rise_are_computed() {
    let l = robbins_levelled();
    for (got, want) in l.iter().zip([[7.26, 76.88, 37.77, 108.42], [9.02, 83.63, 23.89, 85.60], [13.65, 99.55, 25.11, 95.84]]) {
        assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.006), "{got:?} {want:?}");
    }
    let (a, b) = gonion_depth_spread();
    assert!((a - 0.071_578).abs() < 1e-6 && (b - 0.154_134).abs() < 1e-6, "{a} {b}");
    let (pa, pb) = gonion_share_spread();
    assert!((pa - 0.243_320).abs() < 1e-6 && (pb - 0.362_930).abs() < 1e-6, "{pa} {pb}");
    // Every point of each box (three steps a coordinate, 3⁸) lies within the corners' spread: the
    // ratios are monotone enough over ±0.5 mm that the corners bound them.
    for t in ROBBINS_TABLE_A {
        for k in 0..6561u32 {
            let at: [f64; 8] = std::array::from_fn(|i| t[i] + 0.5 * (f64::from(k / 3u32.pow(i as u32) % 3) - 1.0));
            let v = level(&at);
            let (d, p) = (v[0] / v[1], v[2] / v[3]);
            assert!(d >= a && d <= b && p >= pa && p <= pb, "{at:?}: {d} {p}");
        }
    }
    for (sex, lo, hi, f_lo, f_hi) in [(Sex::Male, 0.348, 0.645, 6.453, 13.897), (Sex::Female, 0.322, 0.621, 6.091, 13.116)] {
        let plan = plan_for(&person(sex)).unwrap();
        let f_m = F_M.with(std::cell::Cell::get);
        let SourceRange::Range(rise) = number_of(&plan, "jaw", Some("gonion_l"), "rise").range else { panic!("{sex:?}") };
        assert!((rise.least - lo).abs() < 1e-3 && (rise.most - hi).abs() < 1e-3, "{sex:?} rise {rise:?}");
        assert!((a * f_m * 1000.0 - f_lo).abs() < 0.001 && (b * f_m * 1000.0 - f_hi).abs() < 0.001, "{sex:?} depth {} {}; rise {rise:?}", a * f_m * 1000.0, b * f_m * 1000.0);
    }
}

// ---------------------------------------------------------------------------------------------
// FABRICA section 11, build item (b): the sample on a filed number, and "compared against"
// records that never feed a value.

/// The stem of B10's source ids ("Source ids").
const B10_STEM: &str = "B10-measured-landmarks-hands-feet-trunk.";

/// Every Young and Robbins number of the person's plan says its statistic: a filed number or a
/// source range whose source is Young's design values (`.section1_2`) is a design value of
/// `young-1988`, one whose source is Robbins's Table A (`.table-a`) a dummy specification of
/// `robbins-1983`; every filed number of B10 carries its sample; a sample by sex (a number's or its
/// range's) is of the person's rows, or of the man's on the woman with the extension that says so
/// ([`MANS_RATIO`]). P5's range is read on `set` and both corners' `back`, where it is attached.
/// How many were read.
fn statistics_hold(man: &Homo) -> Result<usize, String> {
    let plan = plan_for(man).map_err(|e| e.to_string())?;
    let rows = if man.body().sex() == Sex::Male { Sexes::Men } else { Sexes::Women };
    let says = |id: &str, sample: Option<&Sample>, at: &str| -> Result<usize, String> {
        let want = match id {
            B10_YOUNG => ("young-1988", Statistic::DesignValue),
            B10_TABLE_A => ("robbins-1983", Statistic::DummySpecification),
            _ => return Ok(0),
        };
        match sample {
            Some(s) if s.study == want.0 && s.statistic == want.1 => Ok(1),
            s => Err(format!("{at}: {id} is {want:?}, and says {s:?}")),
        }
    };
    let mut read = 0;
    for (f, p, n) in every_number(&plan) {
        let at = format!("{f}.{p:?}.{}", n.name);
        if let Source::Filed(id) = &n.source {
            if id.starts_with(B10_STEM) && n.sample.is_none() {
                return Err(format!("{at}: a number filed in B10 with no sample"));
            }
            read += says(id, n.sample.as_ref(), &at)?;
        }
        let range = match &n.range {
            SourceRange::Range(r) => {
                read += says(&r.source, Some(&r.sample), &at)?;
                Some(&r.sample)
            }
            _ => None,
        };
        // A sample of the other sex's rows (the man's, Young's: no women) is given to the woman
        // only with the extension that says so, worded as section 11 words it; the man's numbers
        // carry none.
        for s in n.sample.iter().chain(range) {
            let labelled = n.extension.as_ref().is_some_and(|e| e.rows == s.sex && e.rule.starts_with("the man's"));
            if s.sex != Sexes::Both && s.sex != rows && !labelled {
                return Err(format!("{at}: a sample of {:?} with no extension", s.sex));
            }
        }
        if rows == Sexes::Men && n.extension.is_some() {
            return Err(format!("{at}: the man's number carries an extension"));
        }
    }
    Ok(read)
}

/// Every Young and Robbins number says its statistic, on the median two and the forty (P13 on
/// both gonions, P5: at least three a person); the seed (Robbins's Table A labelled clay points)
/// fails it.
#[test]
fn every_young_and_robbins_number_says_its_statistic() {
    for sex in [Sex::Male, Sex::Female] {
        let read = statistics_hold(&person(sex)).unwrap_or_else(|e| panic!("{sex:?}: {e}"));
        assert!(read >= 3, "{sex:?}: {read} read");
    }
    for (name, man) in forty() {
        statistics_hold(&man).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    FAULTS.with(|c| c.set(Faults { table_a_as_clay: true, ..Faults::default() }));
    let seeded = statistics_hold(&person(Sex::Male));
    FAULTS.with(|c| c.set(Faults::default()));
    assert!(seeded.as_ref().is_err_and(|e| e.contains("table-a is (\"robbins-1983\", DummySpecification)")), "the seed: {seeded:?}");
}

/// A source id naming Gao 2025 or Alabi 2016 as a source refuses the person's plan by name (a
/// filed number's id, a range's source, a human range's sample, a range's sample licensed
/// non-commercial); the plan as made, with Gao compared against, emits.
#[test]
fn a_source_naming_gao_or_alabi_refuses_the_plan() {
    let man = person(Sex::Male);
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
    let (body, _) = vinculum::homo_nodes(&man, &s);
    let plan = plan_for(&man).expect("the plan");
    planum::emit(&plan, &s, &body).expect("Gao compared against is no source");
    let edit = |feature: &str, name: &str, change: &dyn Fn(&mut Number)| {
        let mut p = plan.clone();
        let f = p.features.iter_mut().find(|f| f.name == feature).expect("the feature");
        let mut hit = 0;
        for n in f.numbers.iter_mut().chain(f.points.iter_mut().flat_map(|q| q.numbers.iter_mut())).filter(|n| n.name == name) {
            change(n);
            hit += 1;
        }
        assert!(hit > 0, "{feature}.{name}");
        p
    };
    let in_range = |change: fn(&mut Ranged, &[Compared])| move |n: &mut Number| {
        let SourceRange::Range(r) = &mut n.range else { panic!("{} has no range", n.name) };
        change(r, &n.compared);
    };
    let cases = [
        (edit("nose", "length", &|n| n.source = Source::Filed("alabi-2016.table3".into())), "alabi-2016.table3"),
        (edit("mouth", "breadth_filed", &|n| n.source = Source::Filed("Gao2025_qims_webfetch".into())), "Gao2025_qims_webfetch"),
        (edit("eye_l", "height", &in_range(|r, _| r.source = "gao-2025.table2".into())), "gao-2025.table2"),
        (edit("eye_l", "tilt", &in_range(|r, _| r.kind = RangeKind::Human { sample: "gao-2025-caucasian-men-n42".into() })), "gao-2025-caucasian-men-n42"),
        (edit("eye_l", "tilt", &in_range(|r, c| r.sample = c[0].sample.clone())), "gao-2025"),
    ];
    for (p, want) in cases {
        match planum::emit(&p, &s, &body) {
            Err(PlanRefused::Point { bad: vinculum::Bad::NonCommercial { id, .. }, .. }) if id == want => {}
            other => panic!("{want}: {:?}", other.map(|n| n.len())),
        }
    }
}

/// The four samples as typed, pinned field by field against FABRICA section 11's "What each source
/// is" and B10 (§1.2, §1.1's Table A, §1.3): n by sex, ages, statistic and licence (review 17,
/// finding 5).
#[test]
fn the_samples_are_pinned_as_the_sources_give_them() {
    let pin = |s: &Sample, study: &str, sex: Sexes, size: Size, age: Age, statistic: Statistic, licence: Licence| {
        assert_eq!((s.study.as_str(), s.sex, s.size, &s.age, s.statistic, s.licence), (study, sex, size, &age, statistic, licence), "{s:?}");
    };
    // Young 1988: US male aviators, no women, n not given; design values; public domain.
    pin(&young_sample(), "young-1988", Sexes::Men, Size::BySex { men: Count::NotGiven, women: Count::Absent }, Age::NotGiven, Statistic::DesignValue, Licence::PublicDomain);
    assert!(young_sample().population.starts_with("US male aviators"));
    // Robbins 1983, Table A: specifications, no people; unclear, used.
    pin(&robbins_table_a_sample(), "robbins-1983", Sexes::Both, Size::NoPeople, Age::NotGiven, Statistic::DummySpecification, Licence::UnclearUsed);
    // Vasanthakumar 2013: South Indian; 100 men, 100 women; 18 to 26; measured means; unclear, used.
    for (row, sex) in [(0, Sexes::Men), (1, Sexes::Women)] {
        let s = vasanthakumar_sample(row);
        pin(&s, "vasanthakumar-2013", sex, Size::BySex { men: Count::Of(100), women: Count::Of(100) }, Age::Years { least: 18, most: 26 }, Statistic::MeasuredMean, Licence::UnclearUsed);
        assert_eq!(s.population, "South Indian");
    }
    // Gao 2025: Caucasian men 42, women 59; Chinese men 19, women 27; 18 to 30; measured means;
    // non-commercial.
    for (population, name, men, women) in [(0, "Caucasian", 42, 59), (1, "Chinese", 19, 27)] {
        for (row, sex) in [(0, Sexes::Men), (1, Sexes::Women)] {
            let s = gao_sample(population, row);
            pin(&s, "gao-2025", sex, Size::BySex { men: Count::Of(men), women: Count::Of(women) }, Age::Years { least: 18, most: 30 }, Statistic::MeasuredMean, Licence::NonCommercial);
            assert_eq!(s.population, name);
        }
    }
}

/// A number filed in B10 with no sample refuses the plan through `planum::emit`
/// (`Bad::Unsampled`, with its id); the same with its sample emits; a number filed in B9 with no
/// sample still emits (its samples are owed); the person's plan as made emits.
#[test]
fn a_number_filed_in_b10_carries_its_sample() {
    let man = person(Sex::Male);
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
    let (body, _) = vinculum::homo_nodes(&man, &s);
    let plan = plan_for(&man).expect("the plan");
    planum::emit(&plan, &s, &body).expect("the plan as made");
    let edit = |change: &dyn Fn(&mut Number)| {
        let mut p = plan.clone();
        let f = p.features.iter_mut().find(|f| f.name == "nose").expect("the nose");
        let mut hit = 0;
        for n in f.numbers.iter_mut().chain(f.points.iter_mut().flat_map(|q| q.numbers.iter_mut())).filter(|n| n.name == "length") {
            change(n);
            hit += 1;
        }
        assert!(hit > 0, "the nose's length");
        p
    };
    match planum::emit(&edit(&|n| n.source = Source::Filed(B10_EYE.into())), &s, &body) {
        Err(PlanRefused::Point { bad: vinculum::Bad::Unsampled { id, .. }, .. }) if id == B10_EYE => {}
        other => panic!("B10 with no sample: {:?}", other.map(|n| n.len())),
    }
    let sampled = edit(&|n| {
        n.source = Source::Filed(B10_EYE.into());
        n.sample = Some(vasanthakumar_sample(0));
    });
    planum::emit(&sampled, &s, &body).expect("B10 with its sample");
    planum::emit(&edit(&|n| n.source = Source::Filed("B9-face-teeth-eye-ear-dimensions.section3".into())), &s, &body).expect("B9 with no sample");
}

/// The man's rows given to the woman (FABRICA section 11, "Women"): her `set`, carrying P5's
/// range of Young's men, says so in its extension and emits; stripped of it, her plan is refused
/// through `planum::emit` (`Bad::OtherRows`, men's rows to a woman); an extension of her own rows,
/// of both, or on the man (his own rows) is `Bad::Extension`; a plan of no sex does not compare
/// rows.
#[test]
fn a_sample_of_the_other_sexs_rows_is_taken_only_with_its_extension() {
    let emit_with = |sex: Sex, change: &dyn Fn(&mut Plan)| {
        let man = person(sex);
        let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
        let (body, _) = vinculum::homo_nodes(&man, &s);
        let mut plan = plan_for(&man).expect("the plan");
        change(&mut plan);
        planum::emit(&plan, &s, &body)
    };
    let on_set = |change: fn(&mut Number)| move |p: &mut Plan| {
        let eye = p.features.iter_mut().find(|f| f.name == "eye_l").expect("the eye");
        change(eye.numbers.iter_mut().find(|n| n.name == "set").expect("set"));
    };
    let bad = |r: Result<Vec<Node>, PlanRefused>| match r {
        Err(PlanRefused::Point { bad, .. }) => Some(bad),
        _ => None,
    };
    // As made: the woman's `set` labelled, the man's not.
    let out = emit_with(Sex::Female, &|_| {}).expect("the woman's plan as made");
    let set = out.iter().find(|n| n.name == "head.eye_l.pupil").and_then(|n| n.numbers.iter().find(|x| x.name == "set")).expect("her set");
    assert_eq!(set.extension, Some(Extension { rows: Sexes::Men, rule: MANS_RATIO.into() }));
    assert_eq!(MANS_RATIO, "the man's ratio, her dimension: the engine's own extension");
    emit_with(Sex::Male, &|_| {}).expect("the man's plan as made");
    // Stripped: refused, naming the rows.
    let stripped = emit_with(Sex::Female, &on_set(|n| n.extension = None));
    assert!(matches!(bad(stripped.clone()), Some(vinculum::Bad::OtherRows { rows: Sexes::Men, person: Sexes::Women, .. })), "{stripped:?}");
    // An extension of her own rows (it labels no sample of those rows), of both sexes, with no rule.
    for e in [Extension { rows: Sexes::Women, rule: MANS_RATIO.into() }, Extension { rows: Sexes::Both, rule: MANS_RATIO.into() }, Extension { rows: Sexes::Men, rule: String::new() }] {
        let got = emit_with(Sex::Female, &|p: &mut Plan| {
            let eye = p.features.iter_mut().find(|f| f.name == "eye_l").expect("the eye");
            eye.numbers.iter_mut().find(|n| n.name == "set").expect("set").extension = Some(e.clone());
        });
        assert!(matches!(bad(got.clone()), Some(vinculum::Bad::Extension { .. })), "{e:?}: {got:?}");
    }
    // On the man, an extension of the men's rows: his own.
    let his = emit_with(Sex::Male, &on_set(|n| n.extension = Some(Extension { rows: Sexes::Men, rule: MANS_RATIO.into() })));
    assert!(matches!(bad(his.clone()), Some(vinculum::Bad::Extension { .. })), "{his:?}");
    // A plan of no sex does not compare rows: the stripped number emits.
    emit_with(Sex::Female, &|p: &mut Plan| {
        on_set(|n| n.extension = None)(p);
        p.rows = None;
    })
    .expect("no person, no rows compared");
}

/// Gao 2025 on the eye, compared against only, on the eye and its twin: `height`'s PFH/PFW (Caucasian) and `tilt`'s two
/// readings (Caucasian, Chinese: 180° less the 2D canthal angle), the person's rows, licensed
/// non-commercial, filed in B10's eye section, as B10's Table 2 prints them; every reading moved by
/// 1 moves no asked point, no number's value and no range. `Err` with what moved.
fn compared_feed_nothing(man: &Homo) -> Result<(), String> {
    let row = usize::from(man.body().sex() == Sex::Female);
    let run = || emitted(man, &Face::of(man).expect("the face")).map_err(|e| format!("{e:?}"));
    let (s, body, out) = run()?;
    let now = FAULTS.with(std::cell::Cell::get);
    FAULTS.with(|c| c.set(Faults { gao_moved: true, ..now }));
    let moved = run();
    FAULTS.with(|c| c.set(now));
    let (_, _, moved) = moved?;
    let records: Vec<&Compared> = out.iter().flat_map(|n| n.numbers.iter().flat_map(|x| x.compared.iter())).collect();
    let want = [([0.37, 0.39][row], "Caucasian"), ([0.78, 2.40][row], "Caucasian"), ([4.89, 6.01][row], "Chinese")];
    let rows = if row == 0 { Sexes::Men } else { Sexes::Women };
    // The eye and its twin, each with the three.
    let as_typed = records.len() == 6
        && records.iter().zip(want.iter().cycle()).all(|(c, &(reads, population))| {
            (c.reads - reads).abs() < 1e-9 && c.sample.population == population && c.sample.study == "gao-2025" && c.sample.licence == Licence::NonCommercial && c.sample.sex == rows && c.source == B10_EYE
        });
    if !as_typed {
        return Err(format!("the records: {records:?}"));
    }
    let reads = |nodes: &[Node]| nodes.iter().flat_map(|n| n.numbers.iter().flat_map(|x| x.compared.iter().map(|c| c.reads))).collect::<Vec<_>>();
    if reads(&out).iter().zip(reads(&moved)).any(|(a, b)| (b - a - 1.0).abs() > 1e-9) {
        return Err("the readings did not move".into());
    }
    if points(&s, &[body.clone(), out.clone()].concat()) != points(&s, &[body, moved.clone()].concat()) {
        return Err("an asked point moved with Gao's readings".into());
    }
    let strip = |nodes: &[Node]| nodes.iter().map(|n| n.numbers.iter().map(|x| Number { compared: Vec::new(), ..x.clone() }).collect::<Vec<_>>()).collect::<Vec<_>>();
    if strip(&out) != strip(&moved) {
        return Err("a number moved with Gao's readings".into());
    }
    Ok(())
}

/// The comparisons feed no value, on the median two and the forty; the seed (the default eye tilt
/// read from Gao's comparison) fails it.
#[test]
fn the_compared_records_feed_no_value() {
    for sex in [Sex::Male, Sex::Female] {
        compared_feed_nothing(&person(sex)).unwrap_or_else(|e| panic!("{sex:?}: {e}"));
    }
    for (name, man) in forty() {
        compared_feed_nothing(&man).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    FAULTS.with(|c| c.set(Faults { gao_feeds: true, ..Faults::default() }));
    let seeded = compared_feed_nothing(&person(Sex::Male));
    FAULTS.with(|c| c.set(Faults::default()));
    assert!(seeded.as_ref().is_err_and(|e| e.ends_with("moved with Gao's readings")), "the seed: {seeded:?}");
}

// ---------------------------------------------------------------------------------------------
// FABRICA section 11, build item (L-a): the face's anchor (Kennedy's men of 1965).

/// `ρ_E` is computed from each sex's median body and rounds to the text's 0.132453; 0.138654 (L1).
#[test]
fn the_eye_corners_share_is_the_median_bodys() {
    let got = [Sex::Male, Sex::Female].map(|sex| format!("{:.6}", eye_corner_ratio(sex).unwrap()));
    assert_eq!(got, ["0.132453".to_owned(), "0.138654".to_owned()]);
}

/// The median two's head nodes as the anchor builds them (L5's built column; the experiment's
/// seventh switch's landmark print), mm above the tragion and in front of it, to 0.01:
/// (node, axis, man, woman). The stomion's depth moved on purpose with "The lips in depth" (M3:
/// from 104.37; 98.88, 0.09 forward and 0.11 back).
const ANCHOR: [(&str, usize, f64, f64); 26] = [
    ("head.face.glabella", 1, 41.62, 40.75),
    ("head.face.glabella", 2, 101.19, 95.82),
    ("head.face.sellion", 1, 25.52, 25.34),
    ("head.face.sellion", 2, 99.23, 93.96),
    ("head.eye_l.outer", 1, 17.37, 17.54),
    ("head.eye_l.outer", 2, 75.22, 71.12),
    ("head.eye_l.inner", 1, 14.86, 14.59),
    ("head.eye_l.pupil", 1, 16.11, 16.06),
    ("head.eye_l.pupil", 2, 87.23, 82.84),
    // The brow's own rule (FABRICA section 11, BR6): the glabella's height at `drop` 0 (41.11;
    // 41.06 before it, the pupil's plus 25).
    ("head.brow_l.peak", 1, 41.62, 40.75),
    ("head.nose.tip", 1, -13.73, -11.04),
    ("head.nose.tip", 2, 127.47, 120.68),
    ("head.face.subnasale", 1, -26.48, -22.86),
    ("head.face.subnasale", 2, 106.37, 100.88),
    ("head.mouth.stomion", 1, -47.83, -42.42),
    ("head.mouth.stomion", 2, 104.46, 98.77),
    ("head.chin.pogonion", 1, -86.79, -77.41),
    ("head.chin.pogonion", 2, 100.16, 95.09),
    ("head.face.menton", 1, -96.79, -87.41),
    ("head.face.menton", 2, 90.16, 85.09),
    ("head.jaw.gonion_l", 1, -67.31, -59.92),
    ("head.jaw.gonion_l", 2, 8.52, 9.18),
    ("head.face.zygion_l", 2, 36.06, 34.04),
    ("head.cheek_l.apex", 1, -8.89, -8.94),
    ("head.cheek_l.apex", 2, 87.23, 81.96),
    ("head.face.tragion_l", 1, 0.0, 0.0),
];

/// Every asked point of the person's face, above `T`, by name (mm).
fn face_points(man: &Homo) -> BTreeMap<String, [f64; 3]> {
    let (s, body, out) = emitted(man, &Face::of(man).unwrap()).unwrap();
    let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
    points(&s, &all).into_iter().map(|(name, p)| (name, rel(man, p).map(|x| x * 1000.0))).collect()
}

#[test]
fn the_median_two_stand_on_the_anchor() {
    for sex in [Sex::Male, Sex::Female] {
        let at = face_points(&person(sex));
        let off: Vec<String> = ANCHOR
            .iter()
            .filter_map(|&(name, k, a, b)| {
                let (got, want) = (at[name][k], if sex == Sex::Male { a } else { b });
                ((got - want).abs() > 0.005).then(|| format!("{name}[{k}] {got:.4} against {want}"))
            })
            .collect();
        assert!(off.is_empty(), "{sex:?}: {}", off.join("; "));
    }
}

/// The anchor on every body of the forty and the median two (L1, L2, L7): the outer corner at
/// `ρ_E` × `tragion_top_of_head`; the sellion (106.3/114.5) `V` and the glabella (90.1/114.5) `V`
/// under the vertex; and **F3, a guard by construction**: the sellion over the outer corner is
/// (8.2/114.5) `V` on every body (no source range can fail on it, so none is carried). To 1e-3 mm,
/// as [`SECTION4`]: the asked points pass through the skeleton's f32 frames.
fn anchor_holds(man: &Homo) -> Result<(), String> {
    let tth = man.body().dimension("tragion_top_of_head").unwrap();
    let rho = eye_corner_ratio(man.body().sex()).unwrap();
    let v = tth - rho * tth;
    let at = face_points(man);
    let height = |name: &str| at[name][1];
    let rows = [
        ("outer corner", height("head.eye_l.outer"), rho * tth),
        ("sellion", height("head.face.sellion"), tth - 106.3 / 114.5 * v),
        ("glabella", height("head.face.glabella"), tth - 90.1 / 114.5 * v),
        ("F3: sellion over the corner", height("head.face.sellion") - height("head.eye_l.outer"), 8.2 / 114.5 * v),
    ];
    for (what, got, want) in rows {
        if (got - want).abs() > 1e-3 {
            return Err(format!("{what}: {got} against {want}"));
        }
    }
    Ok(())
}

#[test]
fn f3_is_a_guard_by_construction() {
    for sex in [Sex::Male, Sex::Female] {
        anchor_holds(&person(sex)).unwrap_or_else(|e| panic!("{sex:?}: {e}"));
    }
    for (name, man) in forty() {
        anchor_holds(&man).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// P1 (item (f), 7), attached with (L-a): `skull_forward` puts the glabella Young's 2/204 of the
/// head's length in front of the sellion; its range [1/208.5, 3/199.5] of the head's length sits on
/// that reading (1.96; 1.86 mm on the median two), Young's design values, the woman's the man's
/// ratio, labelled.
#[test]
fn p1_sits_on_the_glabella_less_the_sellion() {
    assert_eq!(glabella_forward_spread(), (1.0 / 208.5, 3.0 / 199.5));
    assert_eq!(glabella_forward(), 2.0 / 204.0);
    for (sex, reads) in [(Sex::Male, "1.96"), (Sex::Female, "1.86")] {
        let man = person(sex);
        let h = man.body().dimension("head_length").unwrap() / 1000.0;
        let n = number_of(&plan_for(&man).unwrap(), "face", Some("glabella"), "skull_forward");
        let SourceRange::Range(r) = &n.range else { panic!("{:?}", n.range) };
        let s = r.sum.as_ref().unwrap();
        assert_eq!((s.name.as_str(), r.kind.clone(), r.source.as_str(), r.sample.clone()), ("glabella_less_sellion", RangeKind::Spread { points: 3 }, B10_YOUNG, young_sample()));
        assert!((r.least - h / 208.5).abs() < 1e-12 && (r.most - 3.0 * h / 199.5).abs() < 1e-12, "{sex:?} {r:?}");
        assert!((s.value - 2.0 / 204.0 * h).abs() < 1e-12 && n.outside().is_none(), "{sex:?} {}", s.value);
        assert_eq!(format!("{:.2}", s.value * 1000.0), reads);
        let at = face_points(&man);
        assert!((at["head.face.glabella"][2] - at["head.face.sellion"][2] - s.value * 1000.0).abs() < 1e-6);
        // Her `skull_forward` is the man's ratio on her own head length (the label as a literal).
        assert_eq!(n.extension.as_ref().map(|e| e.rule.as_str()), (sex == Sex::Female).then_some("the man's ratio, her dimension: the engine's own extension"), "{sex:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// FABRICA section 11, "The lips in depth" (M1 to M3) and C2 of "The chin against Celebi" (P18 as
// a reading).

/// The distance of `p` from the line through `a` and `b` (each `(height, depth)`, `a` above `b`),
/// positive in front of it: a cross product, not the placement's own arithmetic.
fn in_front(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dy, df) = (a.0 - b.0, a.1 - b.1);
    ((p.1 - a.1) * dy - (p.0 - a.0) * df) / (dy * dy + df * df).sqrt()
}

/// The lips' readings on a person, mm (heights above `T`, depths in front of it): the depths of
/// the upper lip's middle, the lower lip's, the sublabiale's, the stomion's and the left corner's;
/// the upper lip in front of the subnasale, the lower lip behind it, the sublabiale behind the
/// pogonion's depth; the stomion's move from where it was built (2 mm behind the subnasale; +:
/// forward); P18's reading, the pogonion in front of the glabella's vertical; and the heights of
/// the lips' middles, the sublabiale and the stomion (unmoved). In [`LIPS`]' order.
fn lips(man: &Homo) -> [f64; 14] {
    let at = face_points(man);
    let (y, f) = (|n: &str| at[n][1], |n: &str| at[n][2]);
    let (sn, pg) = (f("head.face.subnasale"), f("head.chin.pogonion"));
    [
        f("head.mouth.upper_mid"),
        f("head.mouth.lower_mid"),
        f("head.mouth.sublabiale"),
        f("head.mouth.stomion"),
        f("head.mouth.corner_l"),
        f("head.mouth.upper_mid") - sn,
        sn - f("head.mouth.lower_mid"),
        pg - f("head.mouth.sublabiale"),
        f("head.mouth.stomion") - (sn - 2.0),
        pg - f("head.face.glabella"),
        y("head.mouth.upper_mid"),
        y("head.mouth.lower_mid"),
        y("head.mouth.sublabiale"),
        y("head.mouth.stomion"),
    ]
}

/// What [`lips`] reads on the median two, mm (man; woman): the code's own f64 values, held to
/// 1e-3 mm (1e-6 m), as [`SECTION4`] is.
const LIPS: [(&str, f64, f64); 14] = [
    ("upper_mid depth", 108.880537, 102.421931),
    ("lower_mid depth", 105.659420, 99.973676),
    ("sublabiale depth", 98.422919, 92.470851),
    ("stomion depth", 104.459420, 98.773676),
    ("corner_l depth", 94.459420, 88.773676),
    ("upper lip in front of the subnasale", 2.508785, 1.542377),
    ("lower lip behind the subnasale", 0.712332, 0.905878),
    ("sublabiale behind the pogonion", 1.736028, 2.621192),
    ("stomion moved forward", 0.087668, -0.105878),
    ("P18: pogonion in front of the glabella's vertical", -1.026812, -0.730012),
    ("upper_mid height", -40.186720, -34.863398),
    ("lower_mid height", -56.816780, -51.303444),
    ("sublabiale height", -66.332937, -59.327947),
    ("stomion height", -47.826748, -42.423419),
];

/// The figures "The lips in depth" prints for the median two (M1 to M3, to 0.01 mm) and C2's
/// reading, in [`LIPS`]' order (the first ten rows; the stomion's 0.11 back is −0.11). The
/// stomion's and the corner's depths are not printed: they are the built 104.37; 98.88 moved as
/// M3 prints, and that less the corner's 10.
const LIPS_PRINTED: [(f64, f64); 10] = [
    (108.88, 102.42),
    (105.66, 99.97),
    (98.42, 92.47),
    (104.46, 98.77),
    (94.46, 88.77),
    (2.51, 1.54),
    (0.71, 0.91),
    (1.74, 2.62),
    (0.09, -0.11),
    (-1.03, -0.73),
];

fn lips_hold(sex: Sex) -> Result<(), String> {
    let got = lips(&person(sex));
    let m = sex == Sex::Male;
    let mut off = Vec::new();
    for (k, (name, a, b)) in LIPS.iter().enumerate() {
        let want = if m { a } else { b };
        if (got[k] - want).abs() >= 1e-3 || got[k].is_nan() {
            off.push(format!("{name}: {:.6} against {want}", got[k]));
        }
    }
    if off.is_empty() { Ok(()) } else { Err(format!("{sex:?}: {}", off.join("; "))) }
}

/// M1 to M3 on the median two: the depths the code gives, pinned to 1e-6 m, the heights unmoved
/// (the stomion's as [`SECTION4`] has it; the lips' middles and the sublabiale to the text's
/// 0.01); and each against the text's printed figure to 0.02 mm.
#[test]
fn the_lips_stand_in_depth_on_the_median_two() {
    for sex in [Sex::Male, Sex::Female] {
        lips_hold(sex).unwrap_or_else(|e| panic!("{e}"));
        let got = lips(&person(sex));
        for (k, (a, b)) in LIPS_PRINTED.iter().enumerate() {
            let want = if sex == Sex::Male { a } else { b };
            assert!((got[k] - want).abs() <= 0.02, "{sex:?} {}: {:.4} against the text's {want}", LIPS[k].0, got[k]);
        }
    }
}

/// M1 to M3 by construction on the median two and the forty, read by a cross product: each lip's
/// middle stands Celebi's distance in front of the line from the subnasale to the pogonion (3.9;
/// 2.8 and 2.4; 2.1 mm), the sublabiale his sulcus's depth behind the line from the placed lower
/// lip to the pogonion (5.4; 5.9), all at their own heights; the stomion exactly `cleft_depth`
/// (1.2 mm by default) behind the rearmost lip's middle, so never in front of either; the corners
/// 10 mm behind the stomion at its height.
fn lips_by_construction(man: &Homo) -> Result<(), String> {
    let at = face_points(man);
    let p = |n: &str| (at[n][1], at[n][2]);
    let row = usize::from(man.body().sex() == Sex::Female);
    let (sn, pg, ls, li, sl, sto, corner) = (p("head.face.subnasale"), p("head.chin.pogonion"), p("head.mouth.upper_mid"), p("head.mouth.lower_mid"), p("head.mouth.sublabiale"), p("head.mouth.stomion"), p("head.mouth.corner_l"));
    let readings = [
        ("upper lip", in_front(sn, pg, ls), [3.9, 2.8][row]),
        ("lower lip", in_front(sn, pg, li), [2.4, 2.1][row]),
        ("sublabiale", in_front(li, pg, sl), -[5.4, 5.9][row]),
        ("stomion behind the rearmost lip", ls.1.min(li.1) - sto.1, 1.2),
        ("corner behind the stomion", sto.1 - corner.1, 10.0),
        ("corner's height", corner.0 - sto.0, 0.0),
    ];
    for (name, got, want) in readings {
        // To 1e-3 mm (1e-6 m), as [`SECTION4`]: the asked points pass through the skeleton's f32
        // frames.
        if (got - want).abs() >= 1e-3 || got.is_nan() {
            return Err(format!("{name}: {got} against {want}"));
        }
    }
    // The stomion is never in front of either lip (strictly behind both only where `cleft_depth`
    // is above 0: the lead's wording of 2026-12-10); the sublabiale behind the placed lower lip.
    if !(sto.1 <= ls.1 && sto.1 <= li.1 && sl.1 < li.1) {
        return Err(format!("the stomion {sto:?} not in front of the lips {ls:?} {li:?}, the sublabiale {sl:?} behind the lower"));
    }
    Ok(())
}

#[test]
fn the_lips_are_placed_by_their_distances() {
    for sex in [Sex::Male, Sex::Female] {
        lips_by_construction(&person(sex)).unwrap_or_else(|e| panic!("{sex:?}: {e}"));
        // At the generator's least `cleft_depth`, 0, the stomion stands exactly at the rearmost
        // lip's depth: not in front of it.
        let man = person(sex);
        let (s, body, out) = emitted(&man, &Face { mouth_cleft_depth: 0.0, ..Face::of(&man).unwrap() }).unwrap();
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let f = |n: &str| rel(&man, at[n])[2] * 1000.0;
        let (ls, li, sto) = (f("head.mouth.upper_mid"), f("head.mouth.lower_mid"), f("head.mouth.stomion"));
        assert!((ls.min(li) - sto).abs() < 1e-3, "{sex:?}: {sto} against {ls} {li}");
    }
    for (name, man) in forty() {
        lips_by_construction(&man).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// The mouth's three new numbers filed as M1 and M2 say (Celebi's means by sex, not scaled, under
/// B10 section 1.1 with his sample and his human range by the one rounding rule: the mean ± 3 SD,
/// each printed value widened by 0.05 mm: the lead's figures of 2026-12-10); `forward` is no number
/// of the plan; the mouth's `cleft_depth` is 1.2 mm, the engine's own. The generator's ranges (the
/// lead's choice): the protrusions −10 to 15 mm, `sulcus_depth` 0 to 15, `cleft_depth` 0 to 6, each
/// refused just outside. And P18 as a reading (C2): the chin's `forward_of_glabella`, the engine's,
/// unresolved (not attached), with Celebi's printed mean and the rule's range (his mean ± 3 SD,
/// widened: −24.9 to 21.1; −24.4 to 17.4 mm) beside it, filed with his sample, and how many of his
/// SDs the reading lies from his mean. Every value and the sample typed here as literals.
#[test]
fn the_lips_and_p18_are_filed_as_the_text_says() {
    assert_eq!(B10_CELEBI, "B10-measured-landmarks-hands-feet-trunk.section1_1");
    for (row, sex, sexes, samples) in [(0, Sex::Male, Sexes::Men, "celebi-2013-turkish-men-n48"), (1, Sex::Female, Sexes::Women, "celebi-2013-turkish-women-n48")] {
        let s = celebi_sample(row);
        assert_eq!((s.study.as_str(), s.sex, s.size, &s.age, s.statistic, s.licence), ("celebi-2013", sexes, Size::BySex { men: Count::Of(48), women: Count::Of(48) }, &Age::Years { least: 20, most: 27 }, Statistic::MeasuredMean, Licence::CcBy), "{s:?}");
        assert!(s.population.starts_with("Turkish adults"));
        let plan = plan_for(&person(sex)).unwrap();
        let rows: [(&str, f64, f64, f64); 3] = if row == 0 {
            [("upper_protrusion", 3.9, -1.4, 9.2), ("lower_protrusion", 2.4, -3.5, 8.3), ("sulcus_depth", 5.4, 0.4, 10.4)]
        } else {
            [("upper_protrusion", 2.8, -3.7, 9.3), ("lower_protrusion", 2.1, -2.9, 7.1), ("sulcus_depth", 5.9, 0.9, 10.9)]
        };
        for (name, mean, least, most) in rows {
            let n = number_of(&plan, "mouth", None, name);
            let SourceRange::Range(r) = &n.range else { panic!("{sex:?} {name}: {:?}", n.range) };
            assert_eq!((n.unit, &n.source, n.sample.as_ref(), n.extension.as_ref()), (Unit::M, &Source::Filed(B10_CELEBI.into()), Some(&s), None), "{sex:?} {name}");
            assert_eq!((&r.kind, r.source.as_str(), &r.sample, &r.sum), (&RangeKind::Human { sample: samples.into() }, B10_CELEBI, &s, &None), "{sex:?} {name}");
            assert!((n.value - mean / 1000.0).abs() < 1e-15 && (r.least - least / 1000.0).abs() < 1e-12 && (r.most - most / 1000.0).abs() < 1e-12, "{sex:?} {name}: {} in [{}, {}]", n.value, r.least, r.most);
        }
        assert!(every_number(&plan).iter().all(|(f, _, n)| !(f == "mouth" && n.name == "forward")), "{sex:?}: the mouth's `forward` is still a number");
        let cleft = number_of(&plan, "mouth", None, "cleft_depth");
        assert_eq!((cleft.value, cleft.unit, &cleft.source, &cleft.range), (0.0012, Unit::M, &Source::Engine, &SourceRange::NotSourced));
        let face = Face::of(&person(sex)).unwrap();
        for (name, edit) in [
            ("upper_protrusion", Face { mouth_upper_protrusion: -0.0101, ..face.clone() }),
            ("upper_protrusion", Face { mouth_upper_protrusion: 0.0151, ..face.clone() }),
            ("lower_protrusion", Face { mouth_lower_protrusion: -0.0101, ..face.clone() }),
            ("lower_protrusion", Face { mouth_lower_protrusion: 0.0151, ..face.clone() }),
            ("sulcus_depth", Face { mouth_sulcus_depth: -0.0001, ..face.clone() }),
            ("sulcus_depth", Face { mouth_sulcus_depth: 0.0151, ..face.clone() }),
            ("cleft_depth", Face { mouth_cleft_depth: -0.0001, ..face.clone() }),
            ("cleft_depth", Face { mouth_cleft_depth: 0.0061, ..face.clone() }),
        ] {
            assert!(matches!(edit.check(), Err(Refused::Range { feature: "mouth", number, .. }) if number == name), "{sex:?} {name}: {:?}", edit.check());
        }
        for edit in [Face { mouth_upper_protrusion: -0.010, mouth_lower_protrusion: 0.015, mouth_sulcus_depth: 0.0, mouth_cleft_depth: 0.006, ..face.clone() }, Face { mouth_sulcus_depth: 0.015, mouth_cleft_depth: 0.0, ..face }] {
            assert!(edit.check().is_ok(), "{sex:?}: the generator's ends are inside");
        }
        let (mean, least, most) = if row == 0 { (-1.9, -24.9, 21.1) } else { (-3.5, -24.4, 17.4) };
        let reading = number_of(&plan, "chin", None, "forward_of_glabella");
        assert_eq!((&reading.source, &reading.range, reading.sample.as_ref()), (&Source::Engine, &SourceRange::Unresolved { item: "fabrica.11.g".into() }, None), "{sex:?}");
        // How many of his SDs (7.6; 6.9 mm) the reading lies from his mean, typed: 0.1149; 0.4014
        // on the median two.
        let sds = number_of(&plan, "chin", None, "forward_of_glabella_sds");
        assert_eq!((sds.unit, &sds.source, &sds.range), (Unit::Ratio, &Source::Engine, &SourceRange::NotSourced), "{sex:?}");
        assert!((sds.value - (reading.value * 1000.0 - mean) / [7.6, 6.9][row]).abs() < 1e-12, "{sex:?}: {}", sds.value);
        assert_eq!(format!("{:.4}", sds.value), ["0.1149", "0.4014"][row], "{sex:?}");
        for (name, mm) in [("forward_of_glabella_filed", mean), ("forward_of_glabella_least", least), ("forward_of_glabella_most", most)] {
            let n = number_of(&plan, "chin", None, name);
            assert_eq!((n.unit, &n.source, n.sample.as_ref(), &n.range), (Unit::M, &Source::Filed(B10_CELEBI.into()), Some(&s), &SourceRange::NotSourced), "{sex:?} {name}");
            assert!((n.value - mm / 1000.0).abs() < 1e-12, "{sex:?} {name}: {}", n.value);
        }
    }
}

/// A recipe's lower lip whose middle falls under the pogonion while the stomion stays above it
/// (the nose 80 mm, the upper lip 20, the lower red 15: the stomion about 12 mm above the chin
/// station) is refused by name: the sublabiale's line would be upside down. A stomion under the
/// chin station is still refused by the plan's order ([`a_broken_order_is_refused_by_name`]).
#[test]
fn a_lower_lip_under_the_pogonion_is_refused() {
    let man = person(Sex::Male);
    let face = Face { nose_length: 0.080, mouth_upper: 0.020, mouth_red_lower: 0.015, ..Face::of(&man).unwrap() };
    match plan_with(&man, &face) {
        Err(Refused::Relation { feature: "mouth", relation, left, right }) => assert!(relation.starts_with("lower lip's middle above the pogonion") && left < right, "{relation} {left} {right}"),
        other => panic!("{:?}", other.map(|p| p.features.len())),
    }
    // A red of 5 mm leaves the lower lip above the pogonion: placed, and the order holds.
    assert!(emitted(&man, &Face { mouth_red_lower: 0.005, ..face }).is_ok());
}

/// The refusal's boundary (review 58, finding 3): a lower lip's middle 0.1 mm above the pogonion
/// is placed, 0.1 mm under it refused by name. The heights are the refusal's own (its `left` is
/// the lower lip's middle, its `right` the pogonion), so the stomion is the lower lip plus its red.
#[test]
fn the_lower_lips_refusal_sits_at_the_pogonions_height() {
    let man = person(Sex::Male);
    let face = Face { nose_length: 0.080, mouth_upper: 0.020, mouth_red_lower: 0.015, ..Face::of(&man).unwrap() };
    let Err(Refused::Relation { left: y_li, right: y_pg, .. }) = plan_with(&man, &face) else { panic!("the red of 15 mm is refused") };
    let y_sto = y_li + face.mouth_red_lower;
    let red = |gap: f64| Face { mouth_red_lower: y_sto - y_pg - gap, ..face.clone() };
    assert!(emitted(&man, &red(0.0001)).is_ok(), "0.1 mm above the pogonion is placed");
    match plan_with(&man, &red(-0.0001)) {
        Err(Refused::Relation { feature: "mouth", relation, left, right }) => assert!(relation.starts_with("lower lip's middle above the pogonion") && (right - left - 0.0001).abs() < 1e-9, "{relation} {left} {right}"),
        other => panic!("0.1 mm under the pogonion: {:?}", other.map(|p| p.features.len())),
    }
}

/// P18 scales with the face (review 58, finding 4): at a face `scale` of 1.5 the chin's
/// `forward_of_glabella` is 1.5 times the reading at the default scale of 1.
#[test]
fn p18_scales_with_the_face() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let face = Face::of(&man).unwrap();
        assert_eq!(face.scale, 1.0);
        let at = |scale: f64| number_of(&plan_with(&man, &Face { scale, ..face.clone() }).unwrap(), "chin", None, "forward_of_glabella").value;
        let (one, half_again) = (at(1.0), at(1.5));
        assert!(one.abs() > 1e-4 && (half_again - 1.5 * one).abs() < 1e-9, "{sex:?}: {half_again} against 1.5 times {one}");
    }
}

/// Kennedy's four means, filed beside the face's numbers with their sample (B11, cm there): 11.45,
/// 10.63, 9.01, 22.39; the woman's labelled the man's rows.
#[test]
fn kennedys_means_are_filed_with_their_sample() {
    // The sample, field by field, and the three section ids as literals: a test that compared
    // them with themselves could not fail (review of build item (L-a)).
    let s = kennedy_sample();
    assert_eq!((s.study.as_str(), s.sex, s.size, &s.age, s.statistic, s.licence), ("kennedy-1986", Sexes::Men, Size::BySex { men: Count::Of(1236), women: Count::Absent }, &Age::NotGiven, Statistic::MeasuredMean, Licence::PublicDomain), "{s:?}");
    assert!(s.population.starts_with("USAF nonrated officers and enlisted men, 1965"));
    assert_eq!((B11_EYE, B11_GLABELLA, B11_MENTON), ("B11-eye-height-sellion-orbit-toes-fingers.section15", "B11-eye-height-sellion-orbit-toes-fingers.section13", "B11-eye-height-sellion-orbit-toes-fingers.section17"));
    for sex in [Sex::Male, Sex::Female] {
        let plan = plan_for(&person(sex)).unwrap();
        for (name, mm, id) in [("ectocanthus_to_top_filed", 114.5, B11_EYE), ("sellion_to_top_filed", 106.3, B11_EYE), ("glabella_to_top_filed", 90.1, B11_GLABELLA), ("menton_to_top_filed", 223.9, B11_MENTON)] {
            let n = number_of(&plan, "face", None, name);
            assert_eq!((n.value, &n.source, n.sample.as_ref()), (mm / 1000.0, &Source::Filed(id.into()), Some(&kennedy_sample())), "{sex:?} {name}");
            assert!(vinculum::SAMPLED_FILES.iter().any(|p| id.starts_with(p)));
            // Her rows are the man's rows as filed, not scaled (the label is read as a literal).
            assert_eq!(n.extension.as_ref().map(|e| e.rule.as_str()), (sex == Sex::Female).then_some("the man's row as filed, beside her number; not scaled"), "{sex:?} {name}");
        }
    }
}
