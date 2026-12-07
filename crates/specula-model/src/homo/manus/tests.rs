//! The fingers as numbers at nodes (FABRICA, "Features at the nodes", sections 6 and 12; build
//! item 23).

use super::*;
use crate::homo::{facies, Homo, SHAPING};
use crate::nervus::planum;
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum::{self, Node, Twin, MAX_NODES};
use specula_corpus::Body;
use std::collections::BTreeMap;

/// The body's asked nodes on each median body (329 placed and 24 buried: vinculum's pin) and the
/// face's (facies' pin).
const BODY_NODES: usize = 353;
const FACE_NODES: usize = 52;
/// The fingers' nodes on two hands: 2 x (4 digits x 5 joints + 3 webs).
const FINGER_NODES: usize = 46;

fn person(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

fn with_faults<T>(f: Faults, run: impl FnOnce() -> T) -> T {
    FAULTS.with(|c| c.set(f));
    let out = run();
    FAULTS.with(|c| c.set(Faults::default()));
    out
}

/// The body's nodes and the person's whole plan's, emitted on the person's skeleton.
fn emitted(man: &Homo) -> (Skeleton, Vec<Node>, Vec<Node>) {
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
    let (body, _) = vinculum::homo_nodes(man, &s);
    let plan = crate::homo::plan_for(man).expect("the plan");
    let out = planum::emit(&plan, &s, &body).expect("the plan emits");
    (s, body, out)
}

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

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f64>().sqrt()
}

// Greiner 1991 as B10 section 2.1 prints it, typed again here from the file (cm; men's row then
// women's; index, middle, ring, little). The index's distal is never typed: section 12, flag (a).
const T_MC: [[f64; 4]; 2] = [[7.68, 8.46, 7.81, 7.39], [6.96, 7.81, 7.16, 6.79]];
const T_P: [[f64; 4]; 2] = [[6.08, 5.48, 5.29, 4.15], [5.65, 4.97, 4.84, 3.78]];
const T_M: [[f64; 4]; 2] = [[2.26, 2.64, 2.43, 1.75], [2.11, 2.51, 2.28, 1.63]];
const T_Q: [[f64; 3]; 2] = [[2.84, 2.96, 2.73], [2.55, 2.61, 2.37]];
const T_INDEX_LINK: [f64; 2] = [10.83, 10.02];
const T_H: [[f64; 4]; 2] = [[18.00, 19.41, 18.02, 14.54], [16.51, 17.79, 16.46, 13.21]];
const T_PIP: [[f64; 4]; 2] = [[2.30, 2.25, 2.14, 1.92], [1.99, 1.93, 1.84, 1.65]];
const T_DIP: [[f64; 4]; 2] = [[2.01, 1.98, 1.85, 1.74], [1.73, 1.71, 1.58, 1.47]];
const T_CROTCH: [[f64; 3]; 2] = [[11.04, 10.99, 9.66], [10.05, 10.03, 8.79]];
const T_D3_TIP_WRIST: [f64; 2] = [19.45, 17.84];
const T_BREADTH: [f64; 2] = [9.04, 7.95];

/// The person's fingers against Greiner's rows as typed here, re-derived by section 6's words,
/// to 1e-6 m (and the index's derived distal exactly as section 12 prints it, 2.49; 2.26 cm).
fn rows_hold(man: &Homo) -> Result<(), String> {
    let h = Hand::of(man).map_err(|e| e.to_string())?;
    let row = usize::from(man.body().sex() == Sex::Female);
    let d = |name: &str| man.body().dimension(name).unwrap() / 1000.0;
    let (link, breadth) = (d("hand"), d("hand_breadth"));
    let s = link / (T_D3_TIP_WRIST[row] / 100.0);
    let b = breadth / (T_BREADTH[row] / 100.0);
    let index_q = T_INDEX_LINK[row] - T_P[row][0] - T_M[row][0];
    if (index_q - [2.49, 2.26][row]).abs() > 1e-9 {
        return Err(format!("the index's derived distal {index_q} cm"));
    }
    let q = [index_q, T_Q[row][0], T_Q[row][1], T_Q[row][2]];
    let mut out = Vec::new();
    let mut near = |what: String, got: f64, want: f64| {
        if (got - want).abs().partial_cmp(&1e-6).is_none_or(|o| o == std::cmp::Ordering::Greater) {
            out.push(format!("{what}: {got} against {want}"));
        }
    };
    let pip = |k: usize| b * T_PIP[row][k] / 100.0;
    let (first, last) = (breadth / 2.0 - pip(0) / 2.0, -breadth / 2.0 + pip(3) / 2.0);
    for k in 0..4 {
        let f = &h.fingers[k];
        let mcp = h.knuckle - s * (T_MC[row][1] - T_MC[row][k]) / 100.0;
        let tip = link * T_H[row][k] / T_H[row][1];
        let sum = T_P[row][k] + T_M[row][k] + q[k];
        let name = DIGITS[k];
        near(format!("{name} MCP from the wrist"), f.from_wrist, mcp);
        near(format!("{name} tip from the wrist"), f.tip_from_wrist, tip);
        for (j, l) in [T_P[row][k], T_M[row][k], q[k]].into_iter().enumerate() {
            near(format!("{name} segment {j}"), f.segments[j], (tip - mcp) * l / sum);
        }
        near(format!("{name} PIP breadth"), f.breadths[0], pip(k));
        near(format!("{name} DIP breadth"), f.breadths[1], b * T_DIP[row][k] / 100.0);
        near(format!("{name} across"), f.across, first + (last - first) * k as f64 / 3.0);
    }
    for k in 0..3 {
        near(format!("web {} height", k + 2), h.webs[k][0], link * T_CROTCH[row][k] / T_H[row][1]);
    }
    if out.is_empty() { Ok(()) } else { Err(out.join("; ")) }
}

#[test]
fn the_fingers_are_greiners_rows_on_the_median_two() {
    for sex in [Sex::Male, Sex::Female] {
        rows_hold(&person(sex)).unwrap();
    }
}

/// The man against section 6's table as the text prints it (mm, its scale shown as 1, so within
/// half a printed digit plus the scale's effect on the metacarpal differences): the middle's MCP
/// 87.7, tip 191.3 and split 51.8 : 25.0 : 26.8; the woman's middle 48.1 : 24.3 : 24.6. The
/// frame's knuckle reads 87.764 mm on the median man (the frame's ratio of the link): the text prints
/// 87.7 where 87.76 rounds to 87.8, so these are held to 0.07 mm, not to half a digit.
#[test]
fn the_middle_finger_is_section_6s_table() {
    let man = Hand::of(&person(Sex::Male)).unwrap();
    let woman = Hand::of(&person(Sex::Female)).unwrap();
    let mm = |x: f64| x * 1000.0;
    let m = &man.fingers[1];
    for (got, want) in [(mm(m.from_wrist), 87.7), (mm(m.tip_from_wrist), 191.3), (mm(m.segments[0]), 51.8), (mm(m.segments[1]), 25.0), (mm(m.segments[2]), 26.8)] {
        assert!((got - want).abs() < 0.07, "{got} against {want}");
    }
    // The woman's distal: the text prints 24.6, but 97.0 x 2.55 / 10.03 = 24.66 (and her chain is
    // 97.11 here): held to 0.1 mm, the text's rounding reported.
    let w = &woman.fingers[1];
    for (got, want) in [(mm(w.segments[0]), 48.1), (mm(w.segments[1]), 24.3), (mm(w.segments[2]), 24.6)] {
        assert!((got - want).abs() < 0.1, "{got} against {want}");
    }
    // The index's MCP: the text's 79.9 is its 87.7 less 7.8 unscaled; here 87.764 less 7.8 times
    // the scale 0.9836, 80.09 (the knuckle's rounding 0.06, the scale 0.13). The ring's and
    // little's tips (177.5, 143.3): the shares' rounding, under 0.15.
    assert!((mm(man.fingers[0].from_wrist) - 79.9).abs() < 0.2, "{}", mm(man.fingers[0].from_wrist));
    for (got, want) in [(mm(man.fingers[2].tip_from_wrist), 177.5), (mm(man.fingers[3].tip_from_wrist), 143.3)] {
        assert!((got - want).abs() < 0.15, "{got} against {want}");
    }
}

#[test]
fn the_printed_index_distal_is_caught() {
    let caught = with_faults(Faults { printed_distal: true, ..Faults::default() }, || rows_hold(&person(Sex::Male)));
    assert!(caught.is_err(), "the printed index distal passed");
}

#[test]
fn unscaled_breadths_are_caught() {
    let caught = with_faults(Faults { breadth_unscaled: true, ..Faults::default() }, || rows_hold(&person(Sex::Female)));
    assert!(caught.is_err(), "unscaled breadths passed");
}

/// The median two emit the fingers in numbers only: 46 nodes more than the body and the face,
/// each hand's 23, the right hand's the left's twins, every finger number sourced and filed ones
/// sampled; no thumb, no web 1 and no thickness (owed by name).
#[test]
fn the_median_two_emit_the_fingers_in_numbers_only() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let (s, body, out) = emitted(&man);
        assert_eq!((body.len(), out.len()), (BODY_NODES, FACE_NODES + FINGER_NODES), "{sex:?}");
        assert!(body.len() + out.len() <= MAX_NODES);
        let hands: Vec<&Node> = out.iter().filter(|n| n.name.starts_with("hand_")).collect();
        assert_eq!(hands.len(), FINGER_NODES);
        assert_eq!(2 * HAND_NODES, FINGER_NODES);
        assert!(hands.iter().all(|n| n.numbers_only));
        for digit in DIGITS {
            for joint in JOINTS {
                let (l, r) = (format!("hand_l.{digit}.{joint}"), format!("hand_r.{digit}.{joint}"));
                assert!(hands.iter().any(|n| n.name == l), "{l}");
                assert!(hands.iter().any(|n| n.name == r && n.twin == Twin::Of(l.clone())), "{r}");
            }
        }
        assert!(hands.iter().all(|n| !n.name.contains("thumb") && n.name != "hand_l.web.1" && n.numbers.iter().all(|x| !x.name.contains("thick") && !x.name.contains("depth"))));
        let row = usize::from(sex == Sex::Female);
        for n in &hands {
            for x in &n.numbers {
                if let Source::Filed(id) = &x.source {
                    assert_eq!((id.as_str(), x.sample.as_ref()), (B10_GREINER, Some(&typed_sample(row))), "{} {}", n.name, x.name);
                }
                // The owed and unresolved statements are `the_thumb_the_thickness_and_the_pose_are_stated`'s.
                if !matches!(x.name.as_str(), "turn" | "breadth_scale") && !(x.name == "across" && n.name.ends_with(".index.mcp")) {
                    assert_eq!(x.range, vinculum::SourceRange::NotSourced, "{} {}", n.name, x.name);
                }
            }
        }
        // The asked points: each segment's length between its joints, the mirror across X = 0.
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let hand = Hand::of(&man).unwrap();
        for (k, digit) in DIGITS.iter().enumerate() {
            let p = |j: &str| at[&format!("hand_l.{digit}.{j}")];
            let f = &hand.fingers[k];
            for (j, (a, b)) in [("mcp", "pip"), ("pip", "dip"), ("dip", "tip")].into_iter().enumerate() {
                assert!((far(p(a), p(b)) - f.segments[j]).abs() < 1e-6, "{digit} {a}-{b}");
            }
            assert!((far(p("dip"), p("nail")) - NAIL_AT * f.segments[2]).abs() < 1e-6);
            let (l, r) = (p("tip"), at[&format!("hand_r.{digit}.tip")]);
            assert!((l[0] + r[0]).abs() < 1e-5 && (l[1] - r[1]).abs() < 1e-5 && (l[2] - r[2]).abs() < 1e-5, "{l:?} {r:?}");
        }
        // The middle's MCP at the frame's knuckle's distance from the wrist along the hand, its
        // tip at the link; across, both lie beside the axis by the middle's `across` (10.35; 9.21
        // mm toward the thumb: the row is centred on the hand bone, not on the middle; pinned by
        // `the_knuckle_row_is_centred_on_the_hand_bone`).
        let (wrist, across) = (at["hand_l.head"], hand.fingers[1].across);
        let beside = |along: f64| (along * along + across * across).sqrt();
        assert!((far(wrist, at["hand_l.middle.mcp"]) - beside(hand.knuckle)).abs() < 1e-6);
        assert!((far(wrist, at["hand_l.middle.tip"]) - beside(hand.link)).abs() < 1e-6);
    }
}

/// The forty bodies of `tests/homo_bodies.rs` (as `facies`'s tests draw them).
fn forty() -> Vec<(String, Homo)> {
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

/// Every relation holds on the median two and the forty, and the whole plan emits on each (the
/// face's included: its refusals are its own).
#[test]
fn the_relations_hold_on_the_forty() {
    let mut bodies = forty();
    bodies.extend([Sex::Male, Sex::Female].map(|sex| (format!("median {sex:?}"), person(sex))));
    for (name, man) in &bodies {
        rows_hold(man).unwrap_or_else(|e| panic!("{name}: {e}"));
        let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
        let (body, _) = vinculum::homo_nodes(man, &s);
        let plan = crate::homo::plan_for(man).unwrap_or_else(|e| panic!("{name}: {e}"));
        let out = planum::emit(&plan, &s, &body).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(out.len(), FACE_NODES + FINGER_NODES, "{name}");
    }
}

/// Each relation refuses, by name, a default seeded to break it, on the median man; and the whole
/// plan says it is the fingers'.
#[test]
fn each_relation_refuses_by_name() {
    let man = person(Sex::Male);
    for (fault, digit, relation) in [
        (Faults { medial_negative: true, ..Faults::default() }, "ring", "links positive"),
        (Faults { unsplit: true, ..Faults::default() }, "index", "segments sum to the chain"),
        (Faults { tip_from_knuckle: true, ..Faults::default() }, "index", "tip within the hand's length (hand_length)"),
        (Faults { spread_wide: true, ..Faults::default() }, "index", "knuckle within the hand's breadth (hand_breadth / 2)"),
        // Review 19: the fifth relation, and the breadth on the little finger's side (an offset
        // away from the thumb is negative: the relation reads its size).
        (Faults { mcp_behind_wrist: true, ..Faults::default() }, "little", "tip beyond the knuckle, the knuckle beyond the wrist"),
        (Faults { little_out: true, ..Faults::default() }, "little", "knuckle within the hand's breadth (hand_breadth / 2)"),
    ] {
        let got = with_faults(fault, || crate::homo::plan_for(&man));
        match got {
            Err(crate::homo::PlanRefused::Hand(Refused::Relation { digit: d, relation: r, .. })) => assert_eq!((d, r), (digit, relation)),
            other => panic!("{relation}: {other:?}"),
        }
    }
    // The face's refusals stay the face's.
    assert!(facies::plan_for(&man).is_ok());
}

/// Greiner 1991's sample typed here from FABRICA section 12 and B10 section 2.1 (and A9's "Who
/// was measured"): the 1987-88 ANSUR survey, 1,003 men and 1,304 women, measured means, public
/// domain, ages not given.
fn typed_sample(row: usize) -> Sample {
    Sample {
        study: "greiner-1991".into(),
        population: "US Army personnel, the 1987-88 ANSUR survey, hands digitised from photographs".into(),
        sex: [Sexes::Men, Sexes::Women][row],
        size: Size::BySex { men: Count::Of(1003), women: Count::Of(1304) },
        age: Age::NotGiven,
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

#[test]
fn greiners_sample_is_the_survey_as_typed() {
    for row in [0, 1] {
        assert_eq!(greiner_sample(row), typed_sample(row));
    }
}

/// Each knuckle's offset from the hand bone's axis toward the thumb, by section 6's words from
/// `hand_breadth` and Greiner's PIP breadths typed here (the row centred on the bone: index at the
/// thumb's edge less half its PIP breadth, little at the other edge less half its own, middle and
/// ring evenly between).
fn across_typed(man: &Homo) -> [f64; 4] {
    let row = usize::from(man.body().sex() == Sex::Female);
    let breadth = man.body().dimension("hand_breadth").unwrap() / 1000.0;
    let pip = |k: usize| breadth * T_PIP[row][k] / T_BREADTH[row];
    let (first, last) = (breadth / 2.0 - pip(0) / 2.0, -breadth / 2.0 + pip(3) / 2.0);
    std::array::from_fn(|k| first + (last - first) * k as f64 / 3.0)
}

/// Review 19, finding 1, with the lead's decision (2026-12-07): the knuckle row stays centred on
/// the hand bone, so the frame's knuckle gives the row's place along the hand and, across, the
/// middle's MCP lies 10.35; 9.21 mm toward the thumb on the median man; woman (the engine's own).
/// The figures are this test's own derivation, held to the code at 1e-9 m and to the two printed
/// figures at half their last digit.
#[test]
fn the_knuckle_row_is_centred_on_the_hand_bone() {
    for (sex, printed) in [(Sex::Male, 10.35), (Sex::Female, 9.21)] {
        let man = person(sex);
        let (hand, want) = (Hand::of(&man).unwrap(), across_typed(&man));
        for k in 0..4 {
            assert!((hand.fingers[k].across - want[k]).abs() < 1e-9, "{sex:?} {}: {} against {}", DIGITS[k], hand.fingers[k].across, want[k]);
        }
        assert!((want[1] * 1000.0 - printed).abs() < 0.005, "{sex:?}: the middle's MCP {} mm toward the thumb, the text's {printed}", want[1] * 1000.0);
        // The row's middle is the bone's axis: index and little equally far from it, less their
        // own half breadths.
        let row = usize::from(sex == Sex::Female);
        let breadth = man.body().dimension("hand_breadth").unwrap() / 1000.0;
        let half = |k: usize| breadth * T_PIP[row][k] / T_BREADTH[row] / 2.0;
        assert!((want[0] + half(0) - breadth / 2.0).abs() < 1e-12 && (want[3] - half(3) + breadth / 2.0).abs() < 1e-12);
    }
}

/// Review 19, finding 2, and the pose: the thumb and web 1 (`fabrica.6.thumb`) and the thickness
/// (`fabrica.12.thickness`) are stated as owed in the emitted plan on each hand, and every digit's
/// turn is unresolved (`fabrica.12.pose`). The items are typed here, not read from the module.
#[test]
fn the_thumb_the_thickness_and_the_pose_are_stated() {
    use vinculum::SourceRange as R;
    for sex in [Sex::Male, Sex::Female] {
        let (_, _, out) = emitted(&person(sex));
        let number = |node: &str, name: &str| {
            let n = out.iter().find(|n| n.name == node).unwrap_or_else(|| panic!("no node {node}"));
            n.numbers.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("no number {name} on {node}")).clone()
        };
        for hand in ["hand_l", "hand_r"] {
            let mcp = format!("{hand}.index.mcp");
            assert_eq!(number(&mcp, "across").range, R::Owed { item: "fabrica.6.thumb".into() }, "{sex:?} {hand}");
            assert_eq!(number(&mcp, "breadth_scale").range, R::Owed { item: "fabrica.12.thickness".into() }, "{sex:?} {hand}");
            for digit in DIGITS {
                assert_eq!(number(&format!("{hand}.{digit}.mcp"), "turn").range, R::Unresolved { item: "fabrica.12.pose".into() }, "{sex:?} {hand} {digit}");
            }
        }
    }
}

/// Review 19, findings 4 and 5: the rest pose's turn and the webs, read off the emitted nodes'
/// asked points across the hand. Each tip lies off its MCP by its chain's length times the sine of
/// its turn (6 degrees: the index toward the thumb, the ring and little away, the middle straight),
/// and webs 2 to 4 midway between their two digits' axes at Greiner's crotch heights; each nail's
/// width 0.8 of its DIP breadth. Expected values are derived here from the typed rows.
#[test]
fn the_turn_the_webs_and_the_nails_are_held_on_the_nodes() {
    let turn = [6.0, 0.0, -6.0, -6.0];
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let row = usize::from(sex == Sex::Female);
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let hand = Hand::of(&man).unwrap();
        let link = man.body().dimension("hand").unwrap() / 1000.0;
        let breadth = man.body().dimension("hand_breadth").unwrap() / 1000.0;
        let scale = link / (T_D3_TIP_WRIST[row] / 100.0);
        let across = across_typed(&man);
        // The hand's frame: along the bone, and across toward the thumb (the middle's MCP lies
        // across from the tail, by the test above).
        let (head, tail) = (at["hand_l.head"], at["hand_l.tail"]);
        let unit = |v: [f64; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            v.map(|x| x / l)
        };
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (along, side) = (unit(sub(tail, head)), unit(sub(at["hand_l.middle.mcp"], tail)));
        assert!(dot(along, side).abs() < 1e-6, "{sex:?}: the middle's MCP is not square across from the tail");
        let off = |name: &str| dot(sub(at[name], tail), side);
        let mut from_wrist = [0.0; 4];
        for (k, digit) in DIGITS.iter().enumerate() {
            from_wrist[k] = hand.knuckle - scale * (T_MC[row][1] - T_MC[row][k]) / 100.0;
            let length = link * T_H[row][k] / T_H[row][1] - from_wrist[k];
            let (sin, _) = dmath::sin_cos_deg(turn[k]);
            let (mcp, tip) = (off(&format!("hand_l.{digit}.mcp")), off(&format!("hand_l.{digit}.tip")));
            assert!((mcp - across[k]).abs() < 1e-6, "{sex:?} {digit} MCP across {mcp} against {}", across[k]);
            assert!((tip - (across[k] + length * sin)).abs() < 1e-6, "{sex:?} {digit} tip across {tip} against {}", across[k] + length * sin);
            // The sign alone: the index's tip toward the thumb, the ring's and little's away.
            let swing = tip - mcp;
            match k {
                0 => assert!(swing > 0.005, "{sex:?} index swing {swing}"),
                1 => assert!(swing.abs() < 1e-6, "{sex:?} middle swing {swing}"),
                _ => assert!(swing < -0.005, "{sex:?} {digit} swing {swing}"),
            }
            // The nail's width.
            let nail = out.iter().find(|n| n.name == format!("hand_l.{digit}.nail")).unwrap();
            let width = nail.numbers.iter().find(|x| x.name == "width").unwrap().value;
            let dip = breadth * T_DIP[row][k] / T_BREADTH[row];
            assert!((width - 0.8 * dip).abs() < 1e-12, "{sex:?} {digit} nail width {width} against {}", 0.8 * dip);
        }
        for (k, crotch) in T_CROTCH[row].iter().enumerate() {
            let y = link * crotch / T_H[row][1];
            let axis = |d: usize| {
                let (sin, cos) = dmath::sin_cos_deg(turn[d]);
                across[d] + (y - from_wrist[d]) * sin / cos
            };
            let want = (axis(k) + axis(k + 1)) / 2.0;
            let got = off(&format!("hand_l.web.{}", k + 2));
            assert!((got - want).abs() < 1e-6, "{sex:?} web {} across {got} against {want}", k + 2);
        }
    }
}
