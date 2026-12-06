use super::cases::{body, capsule, dip, ray, round_bone};
use super::*;
use specula_corpus::{Body, Sex};
use std::collections::BTreeSet;

/// Runs `run` with the faults set to `f` (each seed's test), then puts them back.
fn with<T>(f: Faults, run: impl FnOnce() -> T) -> T {
    FAULTS.with(|c| c.set(f));
    let out = run();
    FAULTS.with(|c| c.set(Faults::default()));
    out
}

#[test]
fn the_calibration_holds_and_is_stressed() {
    for entry in calibrated() {
        let run = entry.run();
        assert!(run.failures.is_empty(), "{:?}", run.failures);
    }
}

/// The calibration's failures with the faults set to `f`, every instrument's.
fn calibration_failures(f: Faults) -> Vec<String> {
    with(f, || calibrated().iter().flat_map(|e| e.run().failures).collect())
}

/// The cases whose truth sits near one end of the pair do: on each, `node.surface`'s error is
/// over half its bound, so a bound a quarter as wide excludes the truth.
#[test]
fn the_off_centre_cases_put_the_truth_near_an_end() {
    let run = calibrated()[0].run();
    let held: Vec<(String, f64)> = run.held.iter().filter(|(name, _)| name.contains("held at a sixth")).map(|(name, c)| (name.clone(), c.error / c.bound)).collect();
    assert_eq!(held.len(), 4, "{held:?}");
    assert!(held.iter().all(|(_, used)| *used > 0.5), "{held:?}");
}

/// Seed (review 3, F1, a): the half width reported a quarter as wide: the four off-centre cases
/// fail (and their `node.point` coordinates along the ray), nothing else need.
#[test]
fn seed_a_half_width_reported_narrow_is_caught() {
    let fails = calibration_failures(Faults { narrow: true, ..Faults::default() });
    let surface: Vec<&String> = fails.iter().filter(|f| f.starts_with("node.surface") && f.contains("held at a sixth")).collect();
    assert_eq!(surface.len(), 4, "{fails:?}");
}

/// The ray across the hidden dip, meant for any part's surface (so that no label refuses the far
/// side: the cover alone must).
fn across_the_dip() -> Got {
    let (f, s) = dip();
    place(&f, &s, &Node { target: Target::Any, ..ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]) }, &[1.0e-3]).0
}

/// Seed (review 3, F1, b): balls' reach without the off-ray term and the join loosened to `at +
/// 2r`, with the step read past the ball (`long_step`, at `1.2 r`): the walk steps over the 1.5 mm gap and
/// answers b's far side, and the calibration's hidden-dip case fails. The review's two changes
/// alone answer as the sound code does, bit for bit: the step at `0.9 r` lies inside its ball, so
/// the join holds whatever its slack, and the off-ray term is the rounding's size.
#[test]
fn seed_a_cover_with_gaps_is_caught() {
    let sound = match across_the_dip() {
        Got::Surface(x) => {
            assert!(x.lo <= 0.05 && 0.05 <= x.hi, "{x:?}");
            x
        }
        other => panic!("{other:?}"),
    };
    let gaps = Faults { loose_join: true, long_step: true, ..Faults::default() };
    match with(gaps, across_the_dip) {
        Got::Surface(x) => assert!(x.lo <= 0.1515 && 0.1515 <= x.hi, "{x:?}"),
        other => panic!("the seed did not walk past the dip: {other:?}"),
    }
    let fails = calibration_failures(gaps);
    assert!(fails.iter().any(|f| f.starts_with("node.surface") && f.contains("1.5 mm apart")), "{fails:?}");
    match with(Faults { loose_join: true, ..Faults::default() }, across_the_dip) {
        Got::Surface(x) => assert!(x.lo == sound.lo && x.hi == sound.hi, "{x:?} against {sound:?}"),
        other => panic!("{other:?}"),
    }
}

/// A band stops at its ceiling: 3 readings a band over 4 bands take at most 12, each band
/// answering the ceiling (review 3, F7: it took 20).
#[test]
fn a_band_stops_at_its_ceiling() {
    let (f, s) = capsule();
    let node = ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let (got, evals) = place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3, 2.0e-3, 4.0e-3, 8.0e-3], Budget::alone(3), None);
    assert!(evals <= 12, "{evals}");
    match got {
        Got::NotPlaced(Why::Uncertified(tries)) => assert!(tries.len() == 4 && tries.iter().all(|t| matches!(t.miss, Miss::Ceiling { readings: 3, .. })), "{tries:?}"),
        other => panic!("{other:?}"),
    }
    // At every ceiling up to what the node takes and the search's most (counted before it
    // starts), the node takes no more than its ceiling, and is placed as by `place` or stops at
    // the ceiling; at the most, it is placed.
    let (full, n) = place(&f, &s, &node, &[1.0e-3]);
    let Got::Surface(full) = full else { panic!("{full:?}") };
    let mut stopped = 0;
    for ceiling in 0..=n + FIND_MOST {
        let (got, k) = place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3], Budget::alone(ceiling), None);
        assert!(k <= ceiling, "{ceiling}: {k} readings");
        match &got {
            Got::Surface(x) => assert!(x.lo == full.lo && x.hi == full.hi && k == n, "{ceiling}: {x:?}"),
            Got::NotPlaced(Why::Uncertified(t)) if matches!(t.as_slice(), [Try { miss: Miss::Ceiling { readings, .. }, .. }] if *readings == ceiling) => stopped += 1,
            other => panic!("{ceiling}: {other:?}"),
        }
        if ceiling == n + FIND_MOST {
            assert!(matches!(got, Got::Surface(_)), "{got:?}");
        }
    }
    assert!(stopped > FIND_MOST, "{stopped}");
}

/// Three rays on the capsule, named apart.
fn three_rays() -> Vec<Node> {
    [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]].iter().enumerate().map(|(i, &d)| Node { name: format!("capsule.r{i}"), ..ray("capsule", 0.5, [0.0; 2], d) }).collect()
}

/// The body's readings never pass its ceiling: at every ceiling up to all three nodes' readings
/// and the search's most, the count is within it and each node is placed as with no ceiling or
/// not placed for the body's; with room for the first node and the search's most, only the first
/// is placed.
#[test]
fn the_body_stops_at_its_ceiling() {
    let (f, s) = capsule();
    let nodes = three_rays();
    let all = place_all(&f, &s, &nodes, &[1.0e-3]).unwrap_or_else(|e| panic!("{e}"));
    assert!(all.nodes.iter().all(|p| matches!(p.got, Got::Surface(_))), "{all:?}");
    for body in 0..=all.evaluations + FIND_MOST {
        let some = place_all_by(&f, &s, &nodes, &[1.0e-3], Limits { body, ..LIMITS }).unwrap_or_else(|e| panic!("{e}"));
        assert!(some.evaluations <= body && some.evaluations == some.nodes.iter().map(|p| p.evaluations).sum::<usize>(), "{body}: {some:?}");
        for (p, q) in some.nodes.iter().zip(&all.nodes) {
            match (&p.got, &q.got) {
                (Got::Surface(x), Got::Surface(y)) => assert!(x.lo == y.lo && x.hi == y.hi, "{body}: {x:?} against {y:?}"),
                (Got::NotPlaced(Why::BodyCeiling { readings }), _) => assert_eq!(*readings, body),
                (other, _) => panic!("{body}: {other:?}"),
            }
        }
    }
    let body = all.nodes[0].evaluations + FIND_MOST;
    let some = place_all_by(&f, &s, &nodes, &[1.0e-3], Limits { body, ..LIMITS }).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(some.nodes[0].got, Got::Surface(_)), "{some:?}");
    assert!(some.nodes[1..].iter().all(|p| matches!(p.got, Got::NotPlaced(Why::BodyCeiling { .. }))), "{some:?}");
}

/// More nodes than the ceiling: the rest are named as left out, not placed.
#[test]
fn nodes_past_the_ceiling_are_left_out() {
    let (f, s) = capsule();
    let nodes = three_rays();
    let some = place_all_by(&f, &s, &nodes, &[1.0e-3], Limits { nodes: 2, ..LIMITS }).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(some.nodes.len(), 2);
    assert_eq!(some.left_out, Some(LeftOut { first: 2, count: 1 }));
    assert_eq!(place_all(&f, &s, &nodes, &[1.0e-3]).map(|n| n.left_out).ok(), Some(None));
}

/// Places three rays on the capsule and lists every placed point off its ray, or outside its own
/// interval along it, or apart from its readings, and every node not placed.
fn off_their_rays() -> Vec<String> {
    let (f, s) = capsule();
    let mut bad = Vec::new();
    for node in [ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), ray("capsule", 0.5, [0.01, 0.02], [0.3, 0.6, 0.5]), ray("capsule", 0.3, [0.0; 2], [0.0, -0.6, 0.8])] {
        let (_, c, d) = ray_of(&s, &node).unwrap();
        match place(&f, &s, &node, &[1.0e-3]).0 {
            Got::Surface(x) => {
                let rel = sub(x.at, c);
                let off = norm(cross(rel, d));
                let t = dot(rel, d);
                if off > 1.0e-9 || t < x.lo || t > x.hi {
                    bad.push(format!("{}: {off:e} m off its ray, {t} along it where it lies in [{}, {}]", node.name, x.lo, x.hi));
                }
                let values: Vec<f64> = x.point.iter().map(|m| m.as_ref().map_or(f64::NAN, |r| r.value())).collect();
                if values != x.at {
                    bad.push(format!("{}: readings {values:?} against the point {:?}", node.name, x.at));
                }
            }
            other => bad.push(format!("{}: {other:?}", node.name)),
        }
    }
    bad
}

#[test]
fn a_node_lies_on_its_ray() {
    let bad = off_their_rays();
    assert!(bad.is_empty(), "{bad:?}");
}

/// Seed: the surface point reported one band across its ray (seen failing `a_node_lies_on_its_ray`).
#[test]
fn seed_a_node_off_its_ray_by_one_band_is_caught() {
    let bad = with(Faults { off_ray: true, ..Faults::default() }, off_their_rays);
    assert_eq!(bad.len(), 3, "{bad:?}");
}

/// Two round bones along Z, 0.4 mm apart: a ray from the first's axis toward the second leaves the
/// first at 0.05 m and enters the second at 0.0504 m (a gap under half the band).
fn gap() -> (Flesh, Skeleton) {
    body(&[("a", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("b", round_bone([0.1004, 0.0, 0.0], [0.1004, 0.0, 0.4], 0.05))], 0.0)
}

/// The ray from `a`'s axis across the gap, meant for any part's surface (so that no label refuses
/// it: the cover alone must), with its pair sought past the second bone (0.1504 m).
fn past_the_gap() -> Got {
    let (f, s) = gap();
    let node = Node { target: Target::Any, ..ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]) };
    place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3], Budget::alone(MAX_NODE_EVALUATIONS), Some(0.1504)).0
}

#[test]
fn a_crossing_before_the_inner_point_is_not_placed() {
    match past_the_gap() {
        Got::NotPlaced(Why::Uncertified(tries)) => {
            assert!(matches!(tries.as_slice(), [Try { miss: Miss::CoverFloor { to, inner, .. }, .. }] if *to <= 0.0504 && *inner > 0.1), "{tries:?}");
        }
        other => panic!("placed past a crossing: {other:?}"),
    }
    // Sought from the walk, the ray is placed at the first crossing or not at all, never past it.
    let (f, s) = gap();
    if let Got::Surface(x) = place(&f, &s, &ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0e-3]).0 {
        assert!(x.hi < 0.0504, "placed at [{}, {}], past the first crossing at 0.05", x.lo, x.hi);
    }
}

/// Seed: the segment to the inner point taken as covered (seen failing the test above).
#[test]
fn seed_a_crossing_before_the_inner_point_is_caught() {
    match with(Faults { no_cover: true, ..Faults::default() }, past_the_gap) {
        Got::Surface(x) => assert!(x.lo > 0.1, "{x:?}"),
        other => panic!("the seed did not place the node past the gap: {other:?}"),
    }
}

/// Two round bones along Z overlapping: from `a`'s axis toward `b` the body's surface is first met
/// at 0.13 m, on `b`.
fn overlap() -> (Flesh, Skeleton) {
    body(&[("a", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("b", round_bone([0.08, 0.0, 0.0], [0.08, 0.0, 0.4], 0.05))], 0.0)
}

#[test]
fn another_part_s_surface_is_not_placed_and_any_part_s_is_flagged() {
    let (f, s) = overlap();
    let own = ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    match place(&f, &s, &own, &[1.0e-3]).0 {
        Got::NotPlaced(Why::Another { part, lo, hi }) => assert!(part_name(&f, &s, part) == "b" && lo <= 0.13 && 0.13 <= hi, "{part} [{lo}, {hi}]"),
        other => panic!("another's surface placed as a's own: {other:?}"),
    }
    let any = Node { target: Target::Any, ..own };
    match place(&f, &s, &any, &[1.0e-3]).0 {
        Got::Surface(x) => {
            assert!(x.lo <= 0.13 && 0.13 <= x.hi, "[{}, {}]", x.lo, x.hi);
            assert!(matches!(x.flagged, Some(Flag::Another { part }) if part_name(&f, &s, part) == "b"), "{:?}", x.flagged);
        }
        other => panic!("{other:?}"),
    }
}

/// Seed: the crossing not labelled (seen failing the test above).
#[test]
fn seed_another_part_s_surface_unlabelled_is_caught() {
    let (f, s) = overlap();
    let got = with(Faults { no_label: true, ..Faults::default() }, || place(&f, &s, &ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0e-3]).0);
    assert!(matches!(got, Got::Surface(_)), "{got:?}");
}

#[test]
fn a_node_that_is_not_one_is_not_placed() {
    let (f, s) = capsule();
    let bad = |node: Node, bands: &[f64]| match place(&f, &s, &node, bands).0 {
        Got::NotPlaced(Why::Bad(b)) => b,
        other => panic!("{other:?}"),
    };
    assert_eq!(bad(ray("nothing", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0e-3]), Bad::NoBone);
    assert_eq!(bad(ray("capsule", 0.5, [0.0; 2], [0.0; 3]), &[1.0e-3]), Bad::NoDirection);
    assert!(matches!(bad(ray("capsule", f64::NAN, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0e-3]), Bad::OutOfReach { t, .. } if t.is_nan()));
    assert_eq!(bad(ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0]), Bad::Bands { count: 1 });
    for name in ["capsule", "capsule.wrist, a fifth on@0", "capsule.a@01", "capsule.a@-1", "capsule.a b", "capsule..a", "capsule.a@"] {
        assert!(matches!(bad(Node { name: name.into(), ..ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]) }, &[1.0e-3]), Bad::Name { .. }), "{name}");
    }
    assert!(name_ok("hand_l.wrist_a_fifth_on@0") && name_ok("chest.shoulders@63") && name_ok("landmark.knee_l"));
    match place(&f, &s, &ray("capsule", 0.5, [0.2, 0.0], [0.0, 1.0, 0.0]), &[1.0e-3]).0 {
        Got::NotPlaced(Why::Uncertified(tries)) => assert!(matches!(tries.as_slice(), [Try { miss: Miss::Origin { v, .. }, .. }] if *v > 0.0), "{tries:?}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(place_all(&f, &s, &[], &[]), Err(Refused::Bands(Bad::Bands { count: 0 }))));
}

#[test]
fn duplicate_names_are_refused() {
    let (f, s) = capsule();
    let n = ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let other = Node { name: "capsule.other".into(), ..n.clone() };
    match place_all(&f, &s, &[n.clone(), other, n], &[1.0e-3]) {
        Err(Refused::Duplicate { name, first, second }) => assert_eq!((name.as_str(), first, second), ("capsule.ray", 0, 2)),
        other => panic!("{other:?}"),
    }
}

/// A joint on the capsule 3 cm off its head: no such point is built, so it is refused by name.
fn joint_off_its_bone() -> Got {
    let (f, s) = capsule();
    let node = Node { kind: Kind::Joint, t: 0.0, offset: [0.03, 0.0], direction: [0.0; 3], ..ray("capsule", 0.0, [0.0; 2], [0.0; 3]) };
    place(&f, &s, &node, &[1.0e-3]).0
}

#[test]
fn a_joint_off_its_bone_is_refused() {
    match joint_off_its_bone() {
        Got::NotPlaced(Why::Bad(Bad::OffBone { offset, .. })) => assert_eq!(offset, [0.03, 0.0]),
        other => panic!("{other:?}"),
    }
    let (f, s) = capsule();
    let along = Node { kind: Kind::Landmark, t: 0.0, direction: [0.0, 1.0, 0.0], ..ray("capsule", 0.0, [0.0; 2], [0.0; 3]) };
    assert!(matches!(place(&f, &s, &along, &[1.0e-3]).0, Got::NotPlaced(Why::Bad(Bad::OffBone { .. }))));
    let mid = Node { kind: Kind::Joint, t: 0.5, direction: [0.0; 3], ..ray("capsule", 0.5, [0.0; 2], [0.0; 3]) };
    assert!(matches!(place(&f, &s, &mid, &[1.0e-3]).0, Got::NotPlaced(Why::NotBuilt { t }) if t == 0.5));
    let end = Node { kind: Kind::Joint, t: 1.0, direction: [0.0; 3], ..ray("capsule", 1.0, [0.0; 2], [0.0; 3]) };
    assert!(matches!(place(&f, &s, &end, &[1.0e-3]).0, Got::Point(_)));
}

/// Seed: the offset ignored, the bone's head returned (seen failing the test above).
#[test]
fn seed_a_joint_s_offset_ignored_is_caught() {
    let got = with(Faults { off_bone: true, ..Faults::default() }, joint_off_its_bone);
    assert!(matches!(got, Got::Point(_)), "{got:?}");
}

/// The capsule read along its axis from its middle, asked 5 cm: its end cap is met at 0.25 m,
/// past the cap of 2 × 0.05 + the band.
fn along_the_axis() -> Got {
    let (f, s) = capsule();
    let node = Node { asked: Asked::Distance(0.05), ..ray("capsule", 0.5, [0.0; 2], [1.0, 0.0, 0.0]) };
    place(&f, &s, &node, &[1.0e-3]).0
}

#[test]
fn a_crossing_past_the_cap_is_not_placed() {
    match along_the_axis() {
        Got::NotPlaced(Why::FartherThanCap { lo, hi, cap }) => assert!(lo <= 0.25 && 0.25 <= hi && (cap - 0.101).abs() < 1.0e-12, "[{lo}, {hi}] cap {cap}"),
        other => panic!("{other:?}"),
    }
}

/// Seed: the cap dropped (seen failing the test above: the end cap placed at 0.25 m).
#[test]
fn seed_the_cap_dropped_is_caught() {
    match with(Faults { no_cap: true, ..Faults::default() }, along_the_axis) {
        Got::Surface(x) => assert!(x.lo <= 0.25 && 0.25 <= x.hi, "{x:?}"),
        other => panic!("{other:?}"),
    }
}

/// What a person's nodes came to: counts by kind, the reasons not placed by code, the widest half
/// width, the twins that disagree, and the largest station's miss of its asked distance.
struct Summary {
    placed: BTreeMap<&'static str, usize>,
    not_placed: BTreeMap<&'static str, Vec<String>>,
    flagged: usize,
    widest: (f64, String),
    twins_apart: Vec<String>,
    most_off_asked: (f64, String),
}

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Joint => "joint",
        Kind::Station => "station",
        Kind::Place => "place",
        Kind::Landmark => "landmark",
    }
}

fn summarise(n: &Nodes) -> Summary {
    let mut sm = Summary { placed: BTreeMap::new(), not_placed: BTreeMap::new(), flagged: 0, widest: (0.0, String::new()), twins_apart: Vec::new(), most_off_asked: (0.0, String::new()) };
    let by_name: BTreeMap<&str, &Placed> = n.nodes.iter().map(|p| (p.node.name.as_str(), p)).collect();
    let buried: BTreeSet<&str> = n.buried.iter().map(|b| b.node.name.as_str()).collect();
    for b in &n.buried {
        if let Twin::Of(l) = &b.node.twin {
            if !buried.contains(l.as_str()) {
                sm.twins_apart.push(format!("{} buried, {l} not", b.node.name));
            }
        }
    }
    for p in &n.nodes {
        if let Twin::Of(l) = &p.node.twin {
            match (by_name.get(l.as_str()).map(|q| &q.got), &p.got) {
                (Some(Got::Surface(y)), Got::Surface(x)) => {
                    if x.at != [-y.at[0], y.at[1], y.at[2]] || x.lo != y.lo || x.hi != y.hi {
                        sm.twins_apart.push(format!("{} at {:?} [{}, {}] is not the mirror of {l} at {:?} [{}, {}]", p.node.name, x.at, x.lo, x.hi, y.at, y.lo, y.hi));
                    }
                }
                (Some(Got::NotPlaced(a)), Got::NotPlaced(b)) if a.code() == b.code() => {}
                (Some(Got::Point(_)), Got::Point(_)) => {}
                (theirs, ours) => sm.twins_apart.push(format!("{} {ours:?} against {l} {theirs:?}", p.node.name)),
            }
        }
        match &p.got {
            Got::NotPlaced(why) => sm.not_placed.entry(why.code()).or_default().push(p.node.name.clone()),
            got => {
                *sm.placed.entry(kind_word(p.node.kind)).or_default() += 1;
                if let Got::Surface(x) = got {
                    sm.flagged += usize::from(x.flagged.is_some());
                    let half = x.along.as_ref().ok().and_then(|r| r.error()).unwrap_or(f64::INFINITY);
                    if half > sm.widest.0 {
                        sm.widest = (half, p.node.name.clone());
                    }
                    if let Asked::Distance(a) = p.node.asked {
                        let off = (x.lo + (x.hi - x.lo) / 2.0 - a).abs();
                        if off > sm.most_off_asked.0 {
                            sm.most_off_asked = (off, p.node.name.clone());
                        }
                    }
                }
            }
        }
    }
    sm
}

/// The median man's and woman's nodes: names in the grammar and unique, stations carrying their
/// identity as fields, every joint placed, the face placed, most of the stations' rays placed, no
/// interval wider than the widest band's half and its rounding, no crossing past its cap, every
/// `_r` node the exact mirror of its `_l` (bit for bit, placed or not alike, buried alike). With
/// `SPECULA_VINCULUM_REPORT` naming a file, the counts are written there.
#[test]
fn the_median_man_s_and_woman_s_nodes() {
    let mut report = String::new();
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        let nodes = of_homo(&man, &BANDS).unwrap_or_else(|e| panic!("{e}"));
        let sm = summarise(&nodes);
        let listed = || nodes.nodes.iter().map(|p| &p.node).chain(nodes.buried.iter().map(|b| &b.node));
        let count = |k: Kind| nodes.nodes.iter().filter(|p| p.node.kind == k).count();
        let buried: Vec<String> = nodes.buried.iter().map(|b| format!("{} in {} by {:.4} ({})", b.node.name, nodes.parts[b.part], b.depth, b.why.code())).collect();
        let line = format!(
            "{sex:?}: {} nodes ({:?} left out, {} buried), {} readings; placed {:?} ({} flagged); not placed {:?}; buried {buried:?}; widest half width {:.3e} m at {}; station most off its asked distance {:.4} m at {}; twins apart {:?}; frame joints at no bone end {:?}\n",
            nodes.nodes.len(),
            nodes.left_out,
            nodes.buried.len(),
            nodes.evaluations,
            sm.placed,
            sm.flagged,
            sm.not_placed,
            sm.widest.0,
            sm.widest.1,
            sm.most_off_asked.0,
            sm.most_off_asked.1,
            sm.twins_apart,
            nodes.unplaced_landmarks,
        );
        report.push_str(&line);
        // The hard ceilings change nothing where none is reached (review 3, F7; the counts of
        // `073b7edf`).
        let counts = if sex == Sex::Male { (329, 24, 9316) } else { (329, 24, 8522) };
        assert_eq!((nodes.nodes.len(), nodes.buried.len(), nodes.evaluations), counts, "{line}");
        assert_eq!(nodes.left_out, None, "{line}");
        assert!(listed().all(|n| name_ok(&n.name)), "{line}");
        assert_eq!(listed().map(|n| n.name.as_str()).collect::<BTreeSet<_>>().len(), listed().count(), "{line}");
        assert!(listed().all(|n| (n.kind == Kind::Station) == n.station.is_some_and(|st| st.rays == RING.len() && st.ray < st.rays)), "{line}");
        assert!(nodes.nodes.iter().all(|p| p.bone.is_some_and(|b| nodes.bones[b].name == p.node.bone)), "{line}");
        assert!(nodes.bones.iter().enumerate().all(|(i, b)| b.parent.is_none_or(|p| p != i && p < nodes.bones.len())), "{line}");
        assert_eq!(sm.placed.get("joint").copied().unwrap_or(0), count(Kind::Joint), "{line}");
        assert_eq!(sm.placed.get("landmark").copied().unwrap_or(0), count(Kind::Landmark), "{line}");
        assert!(nodes.nodes.iter().any(|p| p.node.name == "head.face" && matches!(p.got, Got::Surface(_))), "{line}");
        assert!(2 * sm.placed.get("station").copied().unwrap_or(0) > count(Kind::Station), "{line}");
        assert!(sm.widest.0 <= BANDS[BANDS.len() - 1] / 2.0 + 1.0e-6, "{line}");
        assert!(sm.twins_apart.is_empty(), "{line}");
        assert!(nodes.nodes.iter().all(|p| p.mesh.is_none()), "{line}");
        // No crossing is answered past its cap.
        for p in &nodes.nodes {
            if let (Got::Surface(x), Asked::Distance(a)) = (&p.got, p.node.asked) {
                let k = if p.node.target == Target::Own { CAP.0 } else { CAP.1 };
                assert!(x.lo <= k * a.max(0.0) + x.band, "{}: [{}, {}] asked {a}", p.node.name, x.lo, x.hi);
            }
        }
    }
    if let Some(path) = std::env::var_os("SPECULA_VINCULUM_REPORT") {
        std::fs::write(path, &report).unwrap();
    }
}
