//! The plan's data emits feature nodes from data alone. Every number here is a placeholder, test
//! data only (`test_placeholder`, the engine's own): the human plan's real face, finger and toe
//! numbers are later build items (5, 23, 24).

use super::*;
use crate::caro::{Bone, Flesh};
use crate::homo;
use crate::nervus::sectio::SkeletonBone;
use crate::nervus::vinculum::{place_all, Got, Source, Why};
use specula_core::numerus::Unit;

/// Runs `run` with the faults set to `f`, then puts them back.
fn with<T>(f: Faults, run: impl FnOnce() -> T) -> T {
    FAULTS.with(|c| c.set(f));
    let out = run();
    FAULTS.with(|c| c.set(Faults::default()));
    out
}

/// A round bone: its name, head, tail and side.
type Spec<'a> = (&'a str, [f32; 3], [f32; 3], Option<[f32; 3]>);

/// A body of round bones and its skeleton.
fn body(bones: &[Spec<'_>]) -> (Flesh, Skeleton) {
    let list: Vec<Bone> = bones.iter().map(|&(_, head, tail, side)| Bone { head, tail, side, square: 2.0, sections: vec![[0.0, 0.03, 0.03], [1.0, 0.03, 0.03]], forms: Vec::new() }).collect();
    let flesh = Flesh::new(&list, &[], 0.0, 0.05).unwrap_or_else(|e| panic!("a test body: {e}"));
    let s = Skeleton::new(bones.iter().map(|&(n, head, tail, side)| SkeletonBone { name: n.to_owned(), parent: None, head, tail, side, stations: Vec::new() }).collect());
    (flesh, s.unwrap_or_else(|e| panic!("a test skeleton: {}", e.why())))
}

/// A bone's tail as a joint node.
fn tail(s: &Skeleton, bone: &str) -> Node {
    let b = &s.bones()[s.find(bone).unwrap_or_else(|| panic!("{bone}"))];
    Node { name: format!("{bone}.tail"), kind: Kind::Joint, bone: bone.to_owned(), t: 1.0, offset: [0.0; 2], direction: [0.0; 3], target: Target::Own, twin: Twin::None, station: None, asked: Asked::Point(b.tail.map(f64::from)), parent: None, numbers: Vec::new(), serves: Vec::new(), numbers_only: false }
}

fn placeholder(name: &str, value: f64) -> Number {
    Number { name: name.to_owned(), value, unit: Unit::M, source: Source::Engine }
}

fn pt(name: &str, t: f64, offset: [f64; 2], direction: [f64; 3]) -> Point {
    Point { name: name.to_owned(), kind: Kind::Place, t, offset, direction, numbers: vec![placeholder("test_placeholder", 0.01)] }
}

fn chain(name: &str, parent: &str, joints: &[usize], twinned: bool) -> Chain {
    let digits = joints.iter().enumerate().map(|(i, &n)| Digit { name: format!("d{i}"), joints: (0..n).map(|j| pt(&format!("k{j}"), 0.2, [0.004 * i as f64, 0.002 * j as f64], [0.1, 0.3, 1.0])).collect() }).collect();
    Chain { name: name.to_owned(), parent: parent.to_owned(), target: Target::Own, digits, numbers: vec![placeholder("chain_placeholder", 0.02)], numbers_only: true, twinned }
}

/// The human sample: a head in the mirror plane, two hands mirrored.
fn human() -> (Flesh, Skeleton, Vec<Node>) {
    let (f, s) = body(&[("head", [0.0, 1.5, 0.0], [0.0, 1.7, 0.0], None), ("hand_l", [0.3, 1.0, 0.0], [0.3, 0.8, 0.0], Some([1.0, 0.0, 0.0])), ("hand_r", [-0.3, 1.0, 0.0], [-0.3, 0.8, 0.0], Some([-1.0, 0.0, 0.0]))]);
    let mut head = tail(&s, "head");
    head.name = "head.head".into();
    head.t = 0.0;
    head.asked = Asked::Point([0.0, 1.5, 0.0]);
    let nodes = vec![head, tail(&s, "hand_l"), tail(&s, "hand_r")];
    (f, s, nodes)
}

/// The human plan with a sample: two eyes twinned by the mirror on the head, an unpaired nose, one
/// hand's digit chain of five with joints 2, 3, 3, 3, 3, and the nose below the eye.
fn human_plan(hand_twinned: bool) -> Plan {
    let eye = Feature { name: "eye_l".into(), parent: "head.head".into(), target: Target::Own, points: vec![pt("inner", 0.5, [0.015, 0.08], [0.0, 0.2, 1.0]), pt("outer", 0.5, [0.045, 0.07], [0.0, 0.6, 0.8])], numbers: vec![placeholder("spacing_placeholder", 0.064)], numbers_only: true, twinned: true };
    let nose = Feature { name: "nose".into(), parent: "head.head".into(), target: Target::Own, points: vec![pt("tip", 0.3, [0.0, 0.1], [0.0, 0.0, 1.0])], numbers: Vec::new(), numbers_only: true, twinned: false };
    Plan { chains: vec![chain("hand", "hand_l.tail", &[2, 3, 3, 3, 3], hand_twinned)], features: vec![eye, nose], orders: vec![Order { axis: [0.0, 1.0, 0.0], names: vec!["head.nose.tip".into(), "head.eye_l.inner".into()] }], ..homo::plan() }
}

fn find<'a>(nodes: &'a [Node], name: &str) -> &'a Node {
    nodes.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no node {name}"))
}

/// Every emitted node is listed by `place_all` in numbers only, with no reading taken.
fn placed_in_numbers_only(f: &Flesh, s: &Skeleton, body: &[Node], emitted: &[Node]) {
    let all: Vec<Node> = body.iter().chain(emitted).cloned().collect();
    let n = place_all(f, s, &all, &[1.0e-3]).unwrap_or_else(|e| panic!("{e}"));
    for p in &n.nodes[body.len()..] {
        assert!(matches!(p.got, Got::NotPlaced(Why::InNumbersOnly { .. })) && p.evaluations == 0, "{}: {:?}", p.node.name, p.got);
    }
    assert_eq!(n.nodes.len(), all.len());
}

#[test]
fn the_human_sample_emits_its_names_parents_twins_and_numbers() {
    let (f, s, body) = human();
    let out = emit(&human_plan(false), &s, &body).unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<&str> = out.iter().map(|n| n.name.as_str()).collect();
    let mut want = vec!["head.eye_l.inner", "head.eye_r.inner", "head.eye_l.outer", "head.eye_r.outer", "head.nose.tip"];
    let digits: Vec<String> = [2, 3, 3, 3, 3].iter().enumerate().flat_map(|(i, &n)| (0..n).map(move |j| format!("hand_l.d{i}.k{j}"))).collect();
    want.extend(digits.iter().map(String::as_str));
    assert_eq!(names, want);
    let (l, r) = (find(&out, "head.eye_l.inner"), find(&out, "head.eye_r.inner"));
    assert_eq!((r.parent.as_deref(), &r.twin, &l.twin), (Some("head.head"), &Twin::Of("head.eye_l.inner".into()), &Twin::None));
    // The head runs along +Y with no side: side X, so the mirror X = 0 negates the side components.
    assert_eq!((r.offset, r.direction), ([-l.offset[0], l.offset[1]], [l.direction[0], -l.direction[1], l.direction[2]]));
    assert_eq!(l.numbers.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["spacing_placeholder", "test_placeholder"]);
    assert_eq!(find(&out, "head.eye_l.outer").numbers.len(), 1);
    assert_eq!(find(&out, "hand_l.d0.k0").parent.as_deref(), Some("hand_l.tail"));
    assert_eq!(find(&out, "hand_l.d4.k2").parent.as_deref(), Some("hand_l.d4.k1"));
    assert_eq!(find(&out, "hand_l.d0.k0").numbers.len(), 2);
    assert!(out.iter().all(|n| n.numbers_only && n.kind == Kind::Place && n.asked == Asked::Ray));
    assert!(out.iter().filter(|n| n.name != "head.eye_r.inner" && n.name != "head.eye_r.outer").all(|n| n.twin == Twin::None));
    placed_in_numbers_only(&f, &s, &body, &out);
}

/// A chain on a sided bone, twinned: its twin on the other side's bone, hanging from that bone's
/// node, the across component negated (the two frames are mirrors with their fronts reversed).
#[test]
fn a_twinned_chain_on_a_sided_bone_is_reflected_onto_the_other_side() {
    let (f, s, body) = human();
    let out = emit(&human_plan(true), &s, &body).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out.len(), 4 + 1 + 2 * 14);
    let (l, r) = (find(&out, "hand_l.d3.k1"), find(&out, "hand_r.d3.k1"));
    assert_eq!((r.bone.as_str(), r.parent.as_deref(), &r.twin), ("hand_r", Some("hand_r.d3.k0"), &Twin::Of("hand_l.d3.k1".into())));
    assert_eq!(find(&out, "hand_r.d0.k0").parent.as_deref(), Some("hand_r.tail"));
    assert!((r.t - l.t).abs() < 1e-15 && (r.offset[0] - l.offset[0]).abs() < 1e-15 && (r.offset[1] + l.offset[1]).abs() < 1e-15, "{r:?} {l:?}");
    placed_in_numbers_only(&f, &s, &body, &out);
}

/// Bone `arm_k` turned k thirds about +Y (right hand), and its turn word.
fn three_fold() -> (Flesh, Skeleton, Vec<Node>, Symmetry) {
    three_fold_at(0.1, true)
}

/// [`three_fold`] with the arms' heads `r` metres from the axis, and their sides declared (as the
/// first's turned) or not.
fn three_fold_at(r: f64, sided: bool) -> (Flesh, Skeleton, Vec<Node>, Symmetry) {
    let turn = |v: [f64; 3], k: usize| {
        let (sin, cos) = dmath::sin_cos_deg(120.0 * k as f64);
        [v[0] * cos + v[2] * sin, v[1], v[2] * cos - v[0] * sin].map(|x| x as f32)
    };
    let names = ["arm_a", "arm_b", "arm_c"];
    let bones: Vec<_> = (0..3).map(|k| (names[k], turn([r, 0.0, 0.0], k), turn([r + 0.4, 0.05, 0.0], k), sided.then(|| turn([0.0, 0.0, 1.0], k)))).collect();
    let (f, s) = body(&bones);
    let nodes = names.iter().map(|b| tail(&s, b)).collect();
    (f, s, nodes, Symmetry::Turn { axis: [0.0, 1.0, 0.0], words: vec!["_a".into(), "_b".into(), "_c".into()] })
}

fn three_fold_plan(symmetry: Symmetry) -> Plan {
    let crest = Feature { name: "crest".into(), parent: "arm_a.tail".into(), target: Target::Any, points: vec![pt("top", 0.1, [0.01, 0.02], [0.0, 0.0, 1.0])], numbers: Vec::new(), numbers_only: true, twinned: true };
    Plan { symmetry, chains: vec![chain("claws", "arm_a.tail", &[1, 2, 3, 4, 1, 2, 3], true)], features: vec![crest], orders: Vec::new() }
}

/// A three-fold body: seven digits of 1 to 4 joints and a crest, each on the three arms, every
/// turned node paired with the first arm's and the pairs held to the turn.
#[test]
fn a_three_fold_body_emits_turned_twins_that_hold_the_symmetry() {
    let (f, s, body, sym) = three_fold();
    let out = emit(&three_fold_plan(sym.clone()), &s, &body).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out.len(), 3 * (16 + 1));
    let c = find(&out, "arm_c.d6.k2");
    assert_eq!((c.bone.as_str(), c.parent.as_deref(), &c.twin), ("arm_c", Some("arm_c.d6.k1"), &Twin::Of("arm_a.d6.k2".into())));
    assert_eq!(find(&out, "arm_b.d0.k0").parent.as_deref(), Some("arm_b.tail"));
    assert_eq!(find(&out, "arm_b.crest.top").twin, Twin::Of("arm_a.crest.top".into()));
    let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
    assert_eq!(twins_hold(&s, &all, 0, &sym), Ok(()));
    // The same pairs are not a mirror's.
    let mirror = Symmetry::Mirror { normal: [1.0, 0.0, 0.0], sides: ["_l".into(), "_r".into()] };
    assert!(matches!(twins_hold(&s, &all, 0, &mirror), Err(Refused::Symmetry { .. })));
    placed_in_numbers_only(&f, &s, &body, &out);
}

/// A plan with no symmetry: six digits and no eyes emit; a twinned item is refused.
#[test]
fn a_plan_with_no_symmetry_emits_and_refuses_a_twin() {
    let (f, s, body) = human();
    let plan = Plan { symmetry: Symmetry::None, chains: vec![chain("hand", "hand_l.tail", &[3; 6], false)], features: Vec::new(), orders: Vec::new() };
    let out = emit(&plan, &s, &body).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out.len(), 18);
    placed_in_numbers_only(&f, &s, &body, &out);
    let twinned = Plan { chains: vec![chain("hand", "hand_l.tail", &[3; 6], true)], ..plan };
    assert_eq!(emit(&twinned, &s, &body), Err(Refused::Unpaired { name: "hand".into() }));
}

#[test]
fn each_refusal_is_structured() {
    let (_, s, body) = human();
    let plan = human_plan(false);
    let refused = |p: &Plan| emit(p, &s, &body).err();
    let mut p = plan.clone();
    p.features[0].parent = "head.nothing".into();
    assert_eq!(refused(&p), Some(Refused::NoParent { of: "eye_l".into(), parent: "head.nothing".into() }));
    let mut p = plan.clone();
    p.features[1].name = "eye_l".into();
    p.features[1].twinned = true;
    p.features[1].points[0].name = "inner".into();
    assert_eq!(refused(&p), Some(Refused::Duplicate { name: "head.eye_l.inner".into() }));
    let mut p = plan.clone();
    p.chains[0].digits.clear();
    assert_eq!(refused(&p), Some(Refused::Count { what: "digits", index: Some(0), count: 0, least: 1, most: MAX_DIGITS }));
    let mut p = plan.clone();
    p.chains[0].digits[2].joints.clear();
    assert_eq!(refused(&p), Some(Refused::Count { what: "joints", index: Some(0), count: 0, least: 1, most: MAX_JOINTS }));
    let mut p = plan.clone();
    p.features[0].points.clear();
    assert!(matches!(refused(&p), Some(Refused::Count { what: "points", .. })));
    let p = Plan { features: vec![plan.features[1].clone(); MAX_FEATURES + 1], ..plan.clone() };
    assert!(matches!(refused(&p), Some(Refused::Count { what: "features", count, .. }) if count == MAX_FEATURES + 1));
    let p = Plan { symmetry: Symmetry::Mirror { normal: [0.0; 3], sides: ["_l".into(), "_r".into()] }, ..plan.clone() };
    assert_eq!(refused(&p), Some(Refused::Normal { normal: [0.0; 3] }));
    let p = Plan { symmetry: Symmetry::Turn { axis: [0.0, 1.0, 0.0], words: vec!["_a".into()] }, ..plan.clone() };
    assert!(matches!(refused(&p), Some(Refused::Count { what: "turn", count: 1, .. })));
    let p = Plan { symmetry: Symmetry::Mirror { normal: [1.0, 0.0, 0.0], sides: ["_l".into(), "_l".into()] }, ..plan.clone() };
    assert_eq!(refused(&p), Some(Refused::Words));
    let mut p = plan.clone();
    p.features[1].twinned = true;
    assert_eq!(refused(&p), Some(Refused::Unpaired { name: "head.nose.tip".into() }));
    let mut p = plan.clone();
    p.features[1].points[0].kind = Kind::Joint;
    assert_eq!(refused(&p), Some(Refused::Kind { name: "head.nose.tip".into(), kind: Kind::Joint }));
    let mut p = plan.clone();
    p.features[1].name = "no.se".into();
    assert!(matches!(refused(&p), Some(Refused::Name { .. })));
    let mut p = plan.clone();
    p.orders[0].names.reverse();
    // Both heights measured: the eye's inner point at 1.5 + 0.5 · 0.2, the nose's tip at 1.5 + 0.3 · 0.2 (the tail stored in f32).
    assert!(matches!(refused(&p), Some(Refused::Order { order: 0, ref below, ref above, below_at, above_at }) if below == "head.eye_l.inner" && above == "head.nose.tip" && (below_at - 1.6).abs() < 1e-6 && (above_at - 1.56).abs() < 1e-6), "{:?}", refused(&p));
    // A tie is refused too.
    let mut p = plan.clone();
    p.orders[0].names = vec!["head.eye_l.inner".into(), "head.eye_r.inner".into()];
    assert!(matches!(refused(&p), Some(Refused::Order { below_at, above_at, .. }) if below_at == above_at), "{:?}", refused(&p));
    // A twinned feature declared on the second side is said so, not called unpaired.
    let mut p = plan.clone();
    p.features[0].name = "eye_r".into();
    assert_eq!(refused(&p), Some(Refused::SecondSide { name: "head.eye_r.inner".into(), word: "_r".into() }));
    // Every point's numbers are counted, not only the first's: a second point with 65 is refused.
    let mut p = plan.clone();
    p.features[0].points[1].numbers = (0..MAX_NUMBERS + 1).map(|i| placeholder(&format!("n{i}"), 0.0)).collect();
    assert_eq!(refused(&p), Some(Refused::Count { what: "numbers", index: Some(0), count: MAX_NUMBERS + 1, least: 0, most: MAX_NUMBERS }));
    let mut p = plan.clone();
    p.chains[0].digits[3].joints[2].numbers = (0..MAX_NUMBERS + 1).map(|i| placeholder(&format!("n{i}"), 0.0)).collect();
    assert_eq!(refused(&p), Some(Refused::Count { what: "numbers", index: Some(0), count: MAX_NUMBERS + 1, least: 0, most: MAX_NUMBERS }));
    // The node type's other per-node limits: a number repeated, a point out of reach.
    let mut p = plan.clone();
    p.features[0].points[1].numbers.push(placeholder("test_placeholder", 0.0));
    assert_eq!(refused(&p), Some(Refused::Point { name: "head.eye_l.outer".into(), bad: Bad::Numbers { index: 1 } }));
    let mut p = plan.clone();
    p.features[1].points[0].t = 100.0;
    assert!(matches!(refused(&p), Some(Refused::Point { ref name, bad: Bad::OutOfReach { .. } }) if name == "head.nose.tip"), "{:?}", refused(&p));
    let mut p = plan.clone();
    p.orders[0].names[0] = "head.nowhere".into();
    assert_eq!(refused(&p), Some(Refused::NoNode { order: 0, name: "head.nowhere".into() }));
    // The ceiling: the body's nodes and the plan's together past 1,024, refused and never cut.
    let many: Vec<Node> = (0..MAX_NODES - 19 + 1).map(|i| Node { name: format!("head.n{i}"), ..body[0].clone() }).chain(body.iter().cloned()).collect();
    assert_eq!(emit(&plan, &s, &many), Err(Refused::TooManyNodes { count: MAX_NODES + 1 + body.len(), limit: MAX_NODES }));
    let fits: Vec<Node> = many[3 + 1..].to_vec();
    assert!(emit(&plan, &s, &fits).is_ok(), "{:?}", emit(&plan, &s, &fits).err());
}

/// A pair that is not the mirror's image is refused, naming both nodes and the difference.
#[test]
fn a_twin_off_its_image_is_refused_with_the_measured_difference() {
    let (_, s, body) = human();
    let out = emit(&human_plan(false), &s, &body).unwrap_or_else(|e| panic!("{e}"));
    let mut all: Vec<Node> = body.iter().chain(&out).cloned().collect();
    let i = all.iter().position(|n| n.name == "head.eye_r.inner").unwrap_or(0);
    all[i].offset[0] -= 1.0e-3;
    let sym = homo::plan().symmetry;
    match twins_hold(&s, &all, 0, &sym) {
        Err(Refused::Symmetry { node, twin, point, .. }) => assert!(node == "head.eye_r.inner" && twin == "head.eye_l.inner" && (point - 1.0e-3).abs() < 1e-9, "{node} {twin} {point}"),
        other => panic!("{other:?}"),
    }
    all[i].offset[0] += 1.0e-3;
    assert_eq!(twins_hold(&s, &all, 0, &sym), Ok(()));
}

/// Seed: a mirror twin emitted without its reflection is refused by the symmetry check.
#[test]
fn seed_a_mirror_twin_unreflected_is_caught() {
    let (_, s, body) = human();
    let got = with(Faults { unreflected: true, ..Faults::default() }, || emit(&human_plan(true), &s, &body));
    assert!(matches!(&got, Err(Refused::Symmetry { node, .. }) if node == "head.eye_r.inner"), "{got:?}");
}

/// Seed: a turned twin paired with the node declared before its own is refused.
#[test]
fn seed_a_turned_twin_with_the_wrong_partner_is_caught() {
    let (_, s, body, sym) = three_fold();
    let got = with(Faults { wrong_partner: true, ..Faults::default() }, || emit(&three_fold_plan(sym), &s, &body));
    assert!(matches!(&got, Err(Refused::Symmetry { .. })), "{got:?}");
}

/// The rule for symmetry (FABRICA, build item 3; review 12's probe P1): a turned twin's bone with
/// no side declared is refused by name, whatever the distance from the axis; the same body with
/// its sides declared as the first's turned holds at every distance from 0.1 m to 100 m (the f32
/// bound grows with the magnitudes).
#[test]
fn a_turned_twin_needs_its_bone_frame_turned() {
    for r in [0.1, 1.0, 10.0, 50.0, 100.0] {
        let (_, s, body, sym) = three_fold_at(r, false);
        let got = emit(&three_fold_plan(sym), &s, &body);
        assert!(matches!(&got, Err(Refused::Frame { bone, twin_bone, why: FrameWhy::NoSide, .. }) if bone == "arm_a" && twin_bone == "arm_b"), "{r}: {got:?}");
        let (_, s, body, sym) = three_fold_at(r, true);
        let out = emit(&three_fold_plan(sym.clone()), &s, &body).unwrap_or_else(|e| panic!("{r}: {e}"));
        assert_eq!(out.len(), 3 * (16 + 1), "{r}");
    }
}

/// A twin bone moved off its partner's image by ten times the bound is refused with the
/// measures; moved by a tenth of it, held.
#[test]
fn a_twin_bone_off_its_image_by_ten_bounds_is_refused() {
    for r in [0.1, 50.0] {
        let (_, s, body, sym) = three_fold_at(r, true);
        let bound = twin_bound(2.0 * size(&s.bones()[0]).1);
        // arm_b lifted along the axis by `by` metres.
        let moved = |by: f64| {
            let mut b = s.bones().to_vec();
            let arm = &mut b[1];
            for end in [&mut arm.head, &mut arm.tail] {
                end[1] = (f64::from(end[1]) + by) as f32;
            }
            Skeleton::new(b).unwrap_or_else(|e| panic!("{}", e.why()))
        };
        let got = emit(&three_fold_plan(sym.clone()), &moved(10.0 * bound), &body);
        assert!(matches!(&got, Err(Refused::Frame { twin_bone, why: FrameWhy::NotImage, ends, bound: b, .. }) if twin_bone == "arm_b" && *ends > 5.0 * b && (*b - bound).abs() < 1e-3 * bound), "{r}: {got:?}");
        assert!(emit(&three_fold_plan(sym), &moved(0.1 * bound), &body).is_ok(), "{r}");
    }
}

/// Side bones under a mirror are held the same way (review 12's probe P4): `hand_r`'s head a
/// centimetre forward, its tail mirrored, is refused, not given a world mirror.
#[test]
fn a_side_bone_that_is_not_the_mirror_is_refused() {
    let (_, s, body) = human();
    let mut bones = s.bones().to_vec();
    bones[2].head[2] += 0.01;
    let moved = Skeleton::new(bones).unwrap_or_else(|e| panic!("{}", e.why()));
    let got = emit(&human_plan(true), &moved, &body);
    assert!(matches!(&got, Err(Refused::Frame { bone, twin_bone, why: FrameWhy::NotImage, ends, .. }) if bone == "hand_l" && twin_bone == "hand_r" && (*ends - 0.01).abs() < 1e-6), "{got:?}");
}

/// Every twin whose numbers differ from its partner's, by name.
fn twin_numbers_differ(out: &[Node]) -> Vec<String> {
    out.iter().filter_map(|n| match &n.twin {
        Twin::Of(p) if find(out, p).numbers != n.numbers => Some(n.name.clone()),
        _ => None,
    }).collect()
}

/// A twin's numbers table is its partner's: a mirror twin on the same bone, one on the other
/// side's bone and a turned twin.
#[test]
fn a_twins_numbers_are_its_partners() {
    let (_, s, body) = human();
    let out = emit(&human_plan(true), &s, &body).unwrap_or_else(|e| panic!("{e}"));
    assert!(out.iter().any(|n| n.name == "head.eye_r.inner") && out.iter().any(|n| n.name == "hand_r.d0.k0"));
    assert_eq!(find(&out, "head.eye_r.inner").numbers.len(), 2);
    assert_eq!(find(&out, "hand_r.d0.k0").numbers.len(), 2);
    assert_eq!(twin_numbers_differ(&out), Vec::<String>::new());
    let (_, s, body, sym) = three_fold();
    let out = emit(&three_fold_plan(sym), &s, &body).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(find(&out, "arm_c.d0.k0").numbers.len(), 2);
    assert_eq!(twin_numbers_differ(&out), Vec::<String>::new());
}

/// Seed S2 (review 12): a mirror twin with its numbers cleared is seen by the check above.
#[test]
fn seed_a_mirror_twin_with_its_numbers_cleared_is_caught() {
    let (_, s, body) = human();
    let out = with(Faults { cleared_numbers: true, ..Faults::default() }, || emit(&human_plan(true), &s, &body)).unwrap_or_else(|e| panic!("{e}"));
    let differ = twin_numbers_differ(&out);
    assert!(differ.contains(&"head.eye_r.inner".to_owned()) && differ.contains(&"hand_r.d0.k0".to_owned()), "{differ:?}");
}
