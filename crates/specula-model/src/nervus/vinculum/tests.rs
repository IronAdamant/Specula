use super::cases::{body, capsule, dip, ray, round_bone};
use crate::caro::Bone;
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
    let (got, evals) = place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3, 2.0e-3, 4.0e-3, 8.0e-3], Budget::alone(3), None, Hang::default());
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
        let (got, k) = place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3], Budget::alone(ceiling), None, Hang::default());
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
        let (_, c, d) = ray_of(&s, &node, None).unwrap();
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
    place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3], Budget::alone(MAX_NODE_EVALUATIONS), Some(0.1504), Hang::default()).0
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

/// A 5 cm round bone, a 0.4 mm gap, then a rod 1 mm across (0.0504 to 0.0514 m on the ray; caro's
/// least section, review 4 asked 0.8 mm): a
/// pair sought past the rod has its inner point in the rod, whose ball reaches back to the rod's
/// near side, so the gap lies within one band of the inner point's ball.
fn rod() -> (Flesh, Skeleton) {
    body(&[("a", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("b", round_bone([0.0509, 0.0, 0.0], [0.0509, 0.0, 0.4], 0.0005))], 0.0)
}

fn past_the_rod() -> Got {
    let (f, s) = rod();
    let node = Node { target: Target::Any, ..ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]) };
    place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3], Budget::alone(MAX_NODE_EVALUATIONS), Some(0.0514), Hang::default()).0
}

/// The cover is carried all the way to the inner point's ball (review 4, N6): across the gap it
/// cannot be, so the ray is not placed (`CoverFloor`, stopped before the gap).
#[test]
fn a_gap_within_a_band_of_the_inner_ball_is_not_covered() {
    match past_the_rod() {
        Got::NotPlaced(Why::Uncertified(tries)) => {
            assert!(matches!(tries.as_slice(), [Try { miss: Miss::CoverFloor { to, inner, .. }, .. }] if *to <= 0.0504 && *inner > 0.0504), "{tries:?}");
        }
        other => panic!("placed past a gap: {other:?}"),
    }
}

/// Seed (review 4, N6): the cover stopped one band short of the inner point's ball, so the gap is
/// never walked and the far side of the rod is placed (seen failing the test above).
#[test]
fn seed_a_cover_one_band_short_is_caught() {
    match with(Faults { cover_short: true, ..Faults::default() }, past_the_rod) {
        Got::Surface(x) => assert!(x.lo > 0.0504, "{x:?}"),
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

/// A round bone `a` (5 cm) along Z, and beside its side a thinner `b` (2 cm) whose surface passes
/// 0.6 mm from where a ray from `a`'s axis along its side axis (world +X) leaves `a` at 0.05 m:
/// `b`'s axis is at `(0.05, 0.0206)`, so the ray, never nearer than 20.6 mm to that axis, never
/// enters `b`, and the first crossing is `a`'s own surface.
fn near_another() -> (Flesh, Skeleton) {
    body(&[("a", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("b", round_bone([0.05, 0.0206, 0.0], [0.05, 0.0206, 0.4], 0.02))], 0.0)
}

fn by_another() -> Got {
    let (f, s) = near_another();
    place(&f, &s, &ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0e-3]).0
}

/// The label's distance is the pair's half width with its rounding (review 4, N1). The crossing
/// at 0.05 m is known only to within the pair's half width (about half the 1 mm band) of its
/// middle, so the label must hold for every point within that distance of the middle. With no
/// join (`k = 0`) the rule calls a point its bone's own only where every other part reads at least
/// `2 (δ + σ)` above the bone's own value; `b` reads at most its distance, 0.6 mm (caro's divided
/// field is at most the distance), and `δ` is at least the half width, so `2 δ` is about 1 mm, and
/// the crossing is not certainly `a`'s own: `Joined`, naming `b`.
#[test]
fn a_crossing_near_another_part_is_not_called_its_own() {
    match by_another() {
        Got::Surface(x) => {
            assert!(x.lo <= 0.05 && 0.05 <= x.hi && x.hi - x.lo > 0.6e-3, "{x:?}");
            let (f, s) = near_another();
            assert!(matches!(x.flagged, Some(Flag::Joined { part: Some(p) }) if part_name(&f, &s, p) == "b"), "{:?}", x.flagged);
        }
        other => panic!("{other:?}"),
    }
}

/// Seed (review 4, N1): the label's distance without the half width, so `2 δ` is about twice
/// caro's slack, far under `b`'s 0.6 mm: the crossing is called `a`'s own (seen failing the test
/// above).
#[test]
fn seed_the_label_without_its_half_width_is_caught() {
    match with(Faults { label_no_half: true, ..Faults::default() }, by_another) {
        Got::Surface(x) => assert!(x.flagged.is_none(), "{x:?}"),
        other => panic!("{other:?}"),
    }
}

/// `find`'s most readings, built from its loops' limits (review 4, N2: 6 + 129 + 64 + 6).
#[test]
fn the_search_s_most_is_its_loops() {
    assert_eq!(FIND_MOST, 205);
}

/// A station ray of `a` toward the overlapping `b`, asked `a`'s own 5 cm: `b`'s surface is met
/// first (at 0.13 m, past the cap of 2 × 0.05 m and the band), and the asked point `(0.05, 0)` lies
/// 2 cm inside `b`: buried.
fn buried_station() -> Node {
    Node { name: "a.side@0".into(), kind: Kind::Station, station: Some(StationRay { index: 0, ray: 0, rays: RING.len() }), asked: Asked::Distance(0.05), ..ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]) }
}

/// The burial check under every body ceiling (review 4, N2): the count never passes the ceiling,
/// and the station is buried as with no ceiling or not placed for the body's. (On this body the
/// burial's own refusal is not reached: the search's most is kept back before it starts, which
/// leaves room for the burial's one reading a part.)
#[test]
fn the_burial_stops_at_the_body_s_ceiling() {
    let (f, s) = overlap();
    let nodes = [buried_station()];
    let all = place_all(&f, &s, &nodes, &[1.0e-3]).unwrap_or_else(|e| panic!("{e}"));
    assert!(all.nodes.is_empty() && all.buried.len() == 1, "{all:?}");
    let full = &all.buried[0];
    assert!(matches!(full.why, Why::FartherThanCap { .. }) && part_name(&f, &s, full.part) == "b" && (full.depth - 0.02).abs() < 1.0e-3, "{full:?}");
    assert_eq!(all.evaluations, place(&f, &s, &nodes[0], &[1.0e-3]).1 + f.parts(), "{all:?}");
    let (mut stopped, mut buried) = (0, 0);
    for body in 0..=all.evaluations + FIND_MOST {
        let some = place_all_by(&f, &s, &nodes, &[1.0e-3], Limits { body, ..LIMITS }).unwrap_or_else(|e| panic!("{e}"));
        assert!(some.evaluations <= body, "{body}: {some:?}");
        match (some.buried.as_slice(), some.nodes.as_slice()) {
            ([b], []) => {
                assert!(b.depth == full.depth && b.part == full.part && some.evaluations == all.evaluations, "{body}: {b:?}");
                buried += 1;
            }
            ([], [p]) if matches!(p.got, Got::NotPlaced(Why::BodyCeiling { readings }) if readings == body) => stopped += 1,
            other => panic!("{body}: {other:?}"),
        }
    }
    assert!(stopped > FIND_MOST && buried > 0, "{stopped} stopped, {buried} buried");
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
        Kind::Extreme => "extreme",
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
        let shoulders: Vec<String> = nodes
            .nodes
            .iter()
            .filter(|p| p.node.name.starts_with("chest.shoulders@") && p.node.target == Target::Any)
            .map(|p| match (&p.got, p.node.asked) {
                (Got::Surface(x), Asked::Distance(a)) => format!("{} asked {a:.4} got [{:.4}, {:.4}] miss {:.4}", p.node.name, x.lo, x.hi, x.lo + (x.hi - x.lo) / 2.0 - a),
                (got, _) => format!("{} {got:?}", p.node.name),
            })
            .collect();
        let line = format!(
            "{sex:?}: {} nodes ({:?} left out, {} buried), {} readings; placed {:?} ({} flagged); not placed {:?}; buried {buried:?}; widest half width {:.3e} m at {}; station most off its asked distance {:.4} m at {}; the outline's shoulders {shoulders:?}; twins apart {:?}; frame joints at no bone end {:?}\n",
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
        // The flagged count too (review 4, N1: a label's distance without the half width drops
        // the man's from 177 to 173).
        let counts = if sex == Sex::Male { (329, 24, 9316, 177) } else { (329, 24, 8522, 185) };
        assert_eq!((nodes.nodes.len(), nodes.buried.len(), nodes.evaluations, sm.flagged), counts, "{line}");
        assert_eq!(shoulders.len(), 2, "{line}");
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
                assert!(x.lo <= CAP * a.max(0.0) + x.band,"{}: [{}, {}] asked {a}", p.node.name, x.lo, x.hi);
            }
        }
    }
    if let Some(path) = std::env::var_os("SPECULA_VINCULUM_REPORT") {
        std::fs::write(path, &report).unwrap();
    }
}

// Feature nodes (FABRICA, "Features at the nodes", section 2; build item 1).

/// A ray node named `name` on `bone`, hanging from `parent` where one is given.
fn on(bone: &str, name: &str, parent: Option<&str>, t: f64, offset: [f64; 2], direction: [f64; 3]) -> Node {
    Node { name: name.to_owned(), parent: parent.map(str::to_owned), ..ray(bone, t, offset, direction) }
}

/// Places `nodes` on `(f, s)` at one band, refusing nothing.
fn all(f: &Flesh, s: &Skeleton, nodes: &[Node]) -> Nodes {
    place_all(f, s, nodes, &[1.0e-3]).unwrap_or_else(|e| panic!("{e}"))
}

/// The placed crossing of the node named `name`.
fn crossing_of<'a>(n: &'a Nodes, name: &str) -> &'a Crossing {
    match n.nodes.iter().find(|p| p.node.name == name).map(|p| &p.got) {
        Some(Got::Surface(x)) => x,
        other => panic!("{name}: {other:?}"),
    }
}

/// What a node named `name` came to.
fn got_of<'a>(n: &'a Nodes, name: &str) -> &'a Got {
    &n.nodes.iter().find(|p| p.node.name == name).unwrap_or_else(|| panic!("{name} not listed")).got
}

/// A parent on the capsule at `t` (a ray-asked place 1 cm toward the side) and its child 1 cm
/// across from that origin, read toward the side: what is wrong with the child's crossing. The
/// child's origin is the parent's asked point plus its offset in the bone's frame, (0.01, 0.01,
/// 0.4 t); its ray meets the round side at x = √(r² − 0.01²).
fn child_misses(t: f64) -> Vec<String> {
    let (f, s) = capsule();
    let parent = on("capsule", "capsule.eye", None, t, [0.01, 0.0], [0.0, 1.0, 0.0]);
    let child = on("capsule", "capsule.eye.corner", Some("capsule.eye"), 0.0, [0.0, 0.01], [0.0, 1.0, 0.0]);
    let n = all(&f, &s, &[parent, child]);
    let x = crossing_of(&n, "capsule.eye.corner");
    let r = f64::from(0.05f32);
    let truth = (r * r - 1.0e-4).sqrt() - 0.01;
    let mut bad = Vec::new();
    if !(x.lo <= truth && truth <= x.hi) {
        bad.push(format!("the crossing at [{}, {}] misses {truth}", x.lo, x.hi));
    }
    if (x.at[1] - 0.01).abs() > 1.0e-12 || (x.at[2] - 0.4 * t).abs() > 1.0e-7 {
        bad.push(format!("the point {:?} is not at y 0.01, z {}", x.at, 0.4 * t));
    }
    bad
}

/// A child's origin is its parent's asked point plus its offset in the bone's frame, and it moves
/// with its parent's numbers.
#[test]
fn a_child_is_placed_in_its_parent_s_frame_and_moves_with_it() {
    for t in [0.5, 0.25] {
        assert_eq!(child_misses(t), Vec::<String>::new(), "t {t}");
    }
}

/// Seed: a child's offset read from the model's origin (seen failing the test above).
#[test]
fn seed_a_child_in_the_model_s_frame_is_caught() {
    let misses = with(Faults { model_frame: true, ..Faults::default() }, || child_misses(0.5));
    assert!(misses.iter().any(|m| m.contains("is not at")), "{misses:?}");
}

/// Each way a parent gives no asked point, named with the parent; a joint with a parent and a
/// child placed by itself are refused.
#[test]
fn a_child_with_no_parent_point_is_refused_with_its_parent_named() {
    let (f, s) = dip();
    let station = Node { name: "a.ring@0".into(), kind: Kind::Station, asked: Asked::Distance(0.05), station: Some(StationRay { index: 0, ray: 0, rays: 4 }), ..ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]) };
    let nodes = vec![
        on("a", "a.early", Some("a.late"), 0.0, [0.0; 2], [0.0, 1.0, 0.0]),
        on("a", "a.late", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]),
        on("a", "a.lost", Some("a.nothing"), 0.0, [0.0; 2], [0.0, 1.0, 0.0]),
        station,
        on("a", "a.ring_child", Some("a.ring@0"), 0.0, [0.0; 2], [0.0, 1.0, 0.0]),
        on("b", "b.other", Some("a.late"), 0.0, [0.0; 2], [0.0, 1.0, 0.0]),
        on("nobone", "nobone.root", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]),
        on("nobone", "nobone.root.child", Some("nobone.root"), 0.0, [0.0; 2], [0.0, 1.0, 0.0]),
        on("a", "a.early.grand", Some("a.early"), 0.0, [0.0; 2], [0.0, 1.0, 0.0]),
        Node { kind: Kind::Joint, direction: [0.0; 3], ..on("a", "a.joint_child", Some("a.late"), 0.0, [0.0; 2], [0.0; 3]) },
    ];
    let n = all(&f, &s, &nodes);
    let miss = |name: &str| match got_of(&n, name) {
        Got::NotPlaced(Why::ParentNotPlaced { parent, miss }) => (parent.clone(), miss.clone()),
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(miss("a.early"), ("a.late".into(), ParentMiss::NotBefore));
    assert_eq!(miss("a.lost"), ("a.nothing".into(), ParentMiss::NotBefore));
    assert_eq!(miss("a.ring_child"), ("a.ring@0".into(), ParentMiss::AsksADistance));
    assert_eq!(miss("b.other"), ("a.late".into(), ParentMiss::OtherBone { bone: "a".into() }));
    assert_eq!(miss("nobone.root.child"), ("nobone.root".into(), ParentMiss::NoPoint { code: "bad" }));
    assert_eq!(miss("a.early.grand"), ("a.early".into(), ParentMiss::NoPoint { code: "parent_not_placed" }));
    assert!(matches!(got_of(&n, "a.joint_child"), Got::NotPlaced(Why::Bad(Bad::Child { kind: Kind::Joint }))), "{:?}", got_of(&n, "a.joint_child"));
    assert!(n.nodes.iter().filter(|p| matches!(p.got, Got::NotPlaced(Why::ParentNotPlaced { .. }))).all(|p| p.evaluations == 0));
    let alone = place(&f, &s, &nodes[0], &[1.0e-3]).0;
    assert!(matches!(&alone, Got::NotPlaced(Why::ParentNotPlaced { miss: ParentMiss::Alone, .. })), "{alone:?}");
}

/// A landmark read by a ray is a place that serves its dimensions: placed and certified, with its
/// dimensions and numbers returned; a table out of form is refused by index.
#[test]
fn a_ray_landmark_is_a_place_that_serves_and_its_table_is_checked() {
    let (f, s) = capsule();
    let numbers = vec![Number::new("depth", 0.012, Unit::M, Source::Engine), Number::new("spacing", 0.064, Unit::M, Source::Corpus("interpupillary_breadth".into()))];
    let sellion = Node { serves: vec!["menton_sellion_length".into()], numbers: numbers.clone(), ..on("capsule", "capsule.sellion", None, 0.5, [0.0; 2], [0.0, 0.0, 1.0]) };
    let n = all(&f, &s, std::slice::from_ref(&sellion));
    let x = crossing_of(&n, "capsule.sellion");
    let half = x.along.as_ref().ok().and_then(|r| r.error()).unwrap_or(f64::INFINITY);
    let r = f64::from(0.05f32);
    assert!(x.lo <= r && r <= x.hi && half <= 5.0e-4 + 1.0e-6, "{x:?}");
    assert_eq!((&n.nodes[0].node.serves, &n.nodes[0].node.numbers), (&sellion.serves, &numbers));
    let bad = |node: Node| place(&f, &s, &node, &[1.0e-3]).0;
    let station = Node { kind: Kind::Station, ..sellion.clone() };
    assert!(matches!(bad(station), Got::NotPlaced(Why::Bad(Bad::Serves { index: None }))));
    assert!(matches!(bad(Node { serves: vec!["ok".into(), "not a word".into()], ..sellion.clone() }), Got::NotPlaced(Why::Bad(Bad::Serves { index: Some(1) }))));
    let mut twice = numbers.clone();
    twice[1].name = "depth".into();
    assert!(matches!(bad(Node { numbers: twice, ..sellion.clone() }), Got::NotPlaced(Why::Bad(Bad::Numbers { index: 1 }))));
    let mut nan = numbers;
    nan[0].value = f64::NAN;
    assert!(matches!(bad(Node { numbers: nan, ..sellion.clone() }), Got::NotPlaced(Why::Bad(Bad::Numbers { index: 0 }))));
}

/// One link of a twin chain on the bone `head`: its name, its parent's, `t`, offset, direction.
type Link = (&'static str, Option<&'static str>, f64, [f64; 2], [f64; 3]);

/// The chain's nodes, each followed by its mirror twin across X = 0 made by [`mirror_twin`] (an
/// `eye_l` name's `eye_r` twin, hanging from its parent's twin).
fn mirrored(s: &Skeleton, chain: &[Link]) -> Vec<Node> {
    let r = |name: &str| name.replacen("eye_l", "eye_r", 1);
    let mut nodes = Vec::new();
    for &(name, parent, t, offset, direction) in chain {
        let node = on("head", name, parent, t, offset, direction);
        let twin = mirror_twin(s, &node, &r(name), parent.map(r).as_deref(), [1.0, 0.0, 0.0]).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        nodes.push(node);
        nodes.push(twin);
    }
    nodes
}

/// Twins on a middle bone `head` (in the mirror plane X = 0), made by [`mirror_twin`]: what is not
/// the exact X mirror, bit for bit, of each pair's crossing.
fn middle_twin_misses(head: Bone, chain: &[Link]) -> Vec<String> {
    let (f, s) = body(&[("head", head)], 0.0);
    let n = all(&f, &s, &mirrored(&s, chain));
    let mut bad = Vec::new();
    for &(name, ..) in chain {
        let (l, r) = (crossing_of(&n, name), crossing_of(&n, &name.replacen("eye_l", "eye_r", 1)));
        if !(r.at == [-l.at[0], l.at[1], l.at[2]] && r.lo == l.lo && r.hi == l.hi && l.at[0].abs() > 1.0e-3) {
            bad.push(format!("{name}: {:?} against {:?}", l.at, r.at));
        }
    }
    bad
}

/// A chain three deep (a twin's child's child) for a bone whose side is X: off the plane by its
/// side offsets.
const SIDE_X: [Link; 3] = [
    ("head.eye_l", None, 0.5, [0.02, 0.02], [0.2, 0.5, 0.8]),
    ("head.eye_l.lid", Some("head.eye_l"), 0.05, [0.005, 0.01], [0.0, 0.3, 1.0]),
    ("head.eye_l.lid.edge", Some("head.eye_l.lid"), 0.0, [-0.005, -0.045], [0.1, 0.2, 1.0]),
];

/// The human plan's middle bones: along +Y with no side given, so side X and across −Z (review
/// 11's B1). The twins [`mirror_twin`] makes are the exact X mirrors, bit for bit, to depth three
/// (its side components negated, since the normal is the bone's side).
#[test]
fn twins_on_a_middle_bone_along_y_with_the_default_side_are_exact_mirrors() {
    let head = Bone { side: None, ..round_bone([0.0; 3], [0.0, 0.4, 0.0], 0.05) };
    assert_eq!(middle_twin_misses(head, &SIDE_X), Vec::<String>::new());
}

/// Seed: the old rule (the across components negated on the same bone, whatever the normal) on
/// the bone along +Y mirrors front to back: seen failing the test above.
#[test]
fn seed_the_twin_by_the_across_components_is_caught() {
    let head = Bone { side: None, ..round_bone([0.0; 3], [0.0, 0.4, 0.0], 0.05) };
    let misses = with(Faults { twin_across: true, ..Faults::default() }, || middle_twin_misses(head, &SIDE_X));
    assert_eq!(misses.len(), SIDE_X.len(), "{misses:?}");
}

/// A bone along +Z whose side is Y (across −X: the normal is the across axis) and a bone leaning
/// 30° forward in the mirror plane (no side given: side X exactly, since its along has no X): the
/// twins are exact X mirrors, bit for bit.
#[test]
fn twins_on_a_middle_bone_whose_normal_is_its_across_or_leaning_in_the_plane_are_exact() {
    let across: [Link; 3] = [
        ("head.eye_l", None, 0.5, [0.0, 0.02], [0.2, 0.5, 0.8]),
        ("head.eye_l.lid", Some("head.eye_l"), 0.05, [0.005, 0.01], [0.0, 0.3, 1.0]),
        ("head.eye_l.lid.edge", Some("head.eye_l.lid"), 0.0, [-0.005, 0.005], [0.1, 0.0, 1.0]),
    ];
    let side_y = Bone { side: Some([0.0, 1.0, 0.0]), ..round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05) };
    assert_eq!(middle_twin_misses(side_y, &across), Vec::<String>::new());
    let h = (3.0f64).sqrt() / 2.0;
    let leaning = Bone { side: None, ..round_bone([0.0; 3], [0.0, (0.4 * h) as f32, 0.2], 0.05) };
    assert_eq!(middle_twin_misses(leaning, &SIDE_X), Vec::<String>::new());
}

/// A bone tilted 30° in the frontal plane (head at the origin, on the mirror plane; tail at X =
/// 0.2): its normal in the bone's frame is no unit axis, so the twin is the reflection within the
/// roundings of the dot products, not bit for bit. Its crossings are not compared (one tilted bone
/// is no symmetric body): the asked rays are, each twin's origin and direction against the
/// node's reflected in the model's frame, within 1e-14 (some twenty roundings of numbers under
/// 0.5 m, each at most 2^-53 of its size, are under 2e-15).
#[test]
fn a_twin_on_a_bone_tilted_out_of_the_plane_is_its_reflection_within_the_roundings() {
    let h = (3.0f64).sqrt() / 2.0;
    let tilted = Bone { side: None, ..round_bone([0.0; 3], [0.2, (0.4 * h) as f32, 0.0], 0.05) };
    let (_, s) = body(&[("head", tilted)], 0.0);
    let nodes = mirrored(&s, &SIDE_X[..2]);
    let reflect = |p: [f64; 3]| [-p[0], p[1], p[2]];
    let base = |node: &Node| node.parent.as_ref().map(|p| nodes.iter().find(|m| &m.name == p).and_then(|m| asked_at(&s, m, None).ok()).unwrap_or_else(|| panic!("{p}")));
    for pair in nodes.chunks(2) {
        let (l, r) = (&pair[0], &pair[1]);
        let ((_, lc, ld), (_, rc, rd)) = (ray_of(&s, l, base(l)).unwrap_or_else(|e| panic!("{e}")), ray_of(&s, r, base(r)).unwrap_or_else(|e| panic!("{e}")));
        let off = norm(sub(rc, reflect(lc))).max(norm(sub(rd, reflect(ld))));
        assert!(lc[0].abs() > 1.0e-3 && off <= 1.0e-14, "{}: {lc:?} {ld:?} against {rc:?} {rd:?}, {off:e} apart", l.name);
    }
}

/// A twin that names no node of the list, or itself, refuses the list with both names.
#[test]
fn a_twin_of_no_node_or_of_itself_is_refused() {
    let (f, s) = capsule();
    let a = on("capsule", "capsule.a", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    for (of, want) in [("capsule.none", TwinMiss::NoSuchNode), ("capsule.b", TwinMiss::Itself)] {
        let b = Node { twin: Twin::Of(of.into()), ..on("capsule", "capsule.b", None, 0.5, [0.0; 2], [0.0, -1.0, 0.0]) };
        match place_all(&f, &s, &[a.clone(), b], &[1.0e-3]) {
            Err(Refused::Twin { node, index: 1, twin, why }) => assert!(node == "capsule.b" && twin == of && why == want, "{node} {twin} {why:?}"),
            other => panic!("{of}: {other:?}"),
        }
    }
    let b = Node { twin: Twin::Of("capsule.a".into()), ..on("capsule", "capsule.b", None, 0.5, [0.0; 2], [0.0, -1.0, 0.0]) };
    assert!(place_all(&f, &s, &[a, b], &[1.0e-3]).is_ok());
}

/// A node in numbers only past the body's ceiling takes no reading, so it is listed as in numbers
/// only (with its asked point), not as stopped by the ceiling; the node beside it that reads is.
#[test]
fn a_node_in_numbers_only_past_the_ceiling_is_listed_as_numbers_only() {
    let (f, s) = capsule();
    let feature = Node { numbers_only: true, ..on("capsule", "capsule.horn", None, 0.5, [0.01, 0.0], [0.0, 1.0, 0.0]) };
    let read = on("capsule", "capsule.eye", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let n = place_all_by(&f, &s, &[read, feature], &[1.0e-3], Limits { body: 0, ..LIMITS }).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(got_of(&n, "capsule.eye"), Got::NotPlaced(Why::BodyCeiling { readings: 0 })), "{n:?}");
    assert!(matches!(got_of(&n, "capsule.horn"), Got::NotPlaced(Why::InNumbersOnly { .. })), "{n:?}");
    assert_eq!(n.evaluations, 0);
}

/// A joint with a missing parent is refused as a joint that may not hang (`Bad::Child`), in a list
/// and by itself; a number's source out of its grammar is refused by index.
#[test]
fn a_joint_with_a_missing_parent_is_a_bad_child_and_sources_are_checked() {
    let (f, s) = capsule();
    let joint = Node { kind: Kind::Joint, direction: [0.0; 3], ..on("capsule", "capsule.joint", Some("capsule.nothing"), 0.0, [0.0; 2], [0.0; 3]) };
    let n = all(&f, &s, std::slice::from_ref(&joint));
    assert!(matches!(got_of(&n, "capsule.joint"), Got::NotPlaced(Why::Bad(Bad::Child { kind: Kind::Joint }))), "{n:?}");
    assert!(matches!(place(&f, &s, &joint, &[1.0e-3]).0, Got::NotPlaced(Why::Bad(Bad::Child { kind: Kind::Joint }))));
    let place_ = on("capsule", "capsule.p", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let number = |source| Number::new("depth", 0.01, Unit::M, source);
    let long = "e".repeat(MAX_NAME + 1);
    for bad in [Source::Corpus(String::new()), Source::Filed("R11 sources".into()), Source::Corpus(long), Source::Filed("a/b".into())] {
        let mut second = number(bad);
        second.name = "width".into();
        let got = place(&f, &s, &Node { numbers: vec![number(Source::Engine), second], ..place_.clone() }, &[1.0e-3]).0;
        assert!(matches!(got, Got::NotPlaced(Why::Bad(Bad::Source { index: 1 }))), "{got:?}");
    }
    for good in [Source::Corpus("stature".into()), Source::Filed("R11-certified-meshing-sources".into()), Source::Filed("R8-A.3".into())] {
        let got = place(&f, &s, &Node { numbers: vec![number(good)], ..place_.clone() }, &[1.0e-3]).0;
        assert!(matches!(got, Got::Surface(_)), "{got:?}");
    }
}

/// A source range (FABRICA section 11, build item (a)) is checked with the node's table: each way
/// it can fail is refused as `Bad::Range` with the number's index; each kind passes when whole.
#[test]
fn source_ranges_are_checked_and_read() {
    let (f, s) = capsule();
    let place_ = on("capsule", "capsule.p", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let id = "B10-measured-landmarks-hands-feet-trunk.section1_3".to_owned();
    let ranged = |kind: RangeKind, least: f64, most: f64, sum: Option<Sum>| {
        let sample = sample_of(if matches!(kind, RangeKind::Human { .. }) { Statistic::MeasuredMean } else { Statistic::DesignValue });
        SourceRange::Range(Ranged { kind, least, most, source: id.clone(), sample, sum })
    };
    let human = || RangeKind::Human { sample: "vasanthakumar-2013-men-n100".into() };
    let sum = |terms: &[&str], value: f64| Some(Sum { name: "set_back".into(), terms: terms.iter().map(|t| (*t).to_owned()).collect(), value, unit: Unit::M });
    let with = |r: SourceRange| {
        let numbers = vec![Number::new("depth", 0.01, Unit::M, Source::Engine), Number::new("width", 0.02, Unit::M, Source::Engine).with_range(r)];
        place(&f, &s, &Node { numbers, ..place_.clone() }, &[1.0e-3]).0
    };
    let long = "e".repeat(MAX_NAME + 1);
    for bad in [
        ranged(human(), 0.03, 0.01, None),
        ranged(human(), f64::NAN, 0.01, None),
        ranged(RangeKind::Human { sample: "a sample".into() }, 0.0, 0.1, None),
        ranged(RangeKind::Spread { points: 1 }, 0.0, 0.1, None),
        SourceRange::Range(Ranged { source: long.clone(), ..match ranged(human(), 0.0, 0.1, None) { SourceRange::Range(r) => r, _ => unreachable!() } }),
        ranged(human(), 0.0, 0.1, sum(&["set"], 0.02)),
        ranged(human(), 0.0, 0.1, sum(&["set", "set"], 0.02)),
        ranged(human(), 0.0, 0.1, sum(&["a", "b", "c", "d", "e"], 0.02)),
        ranged(human(), 0.0, 0.1, sum(&["set", "back"], f64::INFINITY)),
        SourceRange::Unresolved { item: String::new() },
        SourceRange::Owed { item: long.clone() },
    ] {
        let got = with(bad.clone());
        assert!(matches!(got, Got::NotPlaced(Why::Bad(Bad::Range { index: 1 }))), "{bad:?}: {got:?}");
    }
    for good in [SourceRange::NotSourced, SourceRange::Unresolved { item: "fabrica.11.f".into() }, SourceRange::Owed { item: "fabrica.11.c".into() }, ranged(human(), 0.0, 0.1, None), ranged(RangeKind::Spread { points: 3 }, 0.0, 0.1, sum(&["set", "back"], 0.05))] {
        assert!(matches!(with(good.clone()), Got::Surface(_)), "{good:?}");
    }
    // Read against its value, or its sum's; the ends are inside.
    let n = Number::new("width", 0.02, Unit::M, Source::Engine);
    assert!(n.clone().with_range(ranged(human(), 0.0, 0.02, None)).outside().is_none());
    assert_eq!(n.clone().with_range(ranged(human(), 0.0, 0.019, None)).outside().map(|(v, _)| v), Some(0.02));
    assert_eq!(n.clone().with_range(ranged(human(), 0.0, 0.03, sum(&["set", "back"], 0.05))).outside().map(|(v, _)| v), Some(0.05));
    assert!(n.outside().is_none());
}

/// A whole sample with the statistic given (a design value's or a measured mean's).
fn sample_of(statistic: Statistic) -> Sample {
    Sample {
        study: "vasanthakumar-2013".into(),
        population: "South Indian".into(),
        sex: Sexes::Men,
        size: Size::BySex { men: Count::Of(100), women: Count::Of(100) },
        age: Age::Years { least: 18, most: 26 },
        statistic,
        licence: Licence::UnclearUsed,
    }
}

/// A sample on a filed number, a range's sample and "compared against" records (FABRICA section
/// 11, build item (b)) are checked with the node's table: each way one can fail is refused as
/// `Bad::Sample` with the number's index, and each whole one passes.
#[test]
fn samples_and_comparisons_are_checked() {
    let (f, s) = capsule();
    let place_ = on("capsule", "capsule.p", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    // A number filed in B10 carries its sample (`Bad::Unsampled` otherwise): the cases below that
    // do not set one keep this one.
    let filed = || Number::new("width", 0.02, Unit::M, Source::Filed("B10-measured-landmarks-hands-feet-trunk.section1_3".into())).with_sample(sample_of(Statistic::MeasuredMean));
    let with = |n: Number| place(&f, &s, &Node { numbers: vec![Number::new("depth", 0.01, Unit::M, Source::Engine), n], ..place_.clone() }, &[1.0e-3]).0;
    let ranged_with = |sample: Sample| SourceRange::Range(Ranged { kind: RangeKind::Human { sample: "vasanthakumar-2013-men-n100".into() }, least: 0.0, most: 0.1, source: "B10-measured-landmarks-hands-feet-trunk.section1_3".into(), sample, sum: None });
    let ranged = |kind: RangeKind, statistic: Statistic| SourceRange::Range(Ranged { kind, least: 0.0, most: 0.1, source: "B10-measured-landmarks-hands-feet-trunk.section1_2".into(), sample: sample_of(statistic), sum: None });
    let human = || RangeKind::Human { sample: "vasanthakumar-2013-men-n100".into() };
    let compared = |sample: Sample| Compared { source: "B10-measured-landmarks-hands-feet-trunk.section1_3".into(), sample, reads: 0.37, unit: Unit::Ratio, note: String::new() };
    let gao = Sample { study: "gao-2025".into(), population: "Caucasian".into(), size: Size::BySex { men: Count::Of(42), women: Count::Of(59) }, age: Age::Years { least: 18, most: 30 }, licence: Licence::NonCommercial, ..sample_of(Statistic::MeasuredMean) };
    let s_ = sample_of(Statistic::MeasuredMean);
    let long = "e".repeat(MAX_NAME + 1);
    for bad in [
        // A sample on a number whose source is not filed.
        Number::new("width", 0.02, Unit::M, Source::Engine).with_sample(s_.clone()),
        Number::new("width", 0.02, Unit::M, Source::Corpus("stature".into())).with_sample(s_.clone()),
        // A field outside its grammar.
        filed().with_sample(Sample { study: "a study".into(), ..s_.clone() }),
        filed().with_sample(Sample { population: String::new(), ..s_.clone() }),
        filed().with_sample(Sample { population: long.clone(), ..s_.clone() }),
        filed().with_sample(Sample { population: "line\nbreak".into(), ..s_.clone() }),
        filed().with_sample(Sample { age: Age::Years { least: 26, most: 18 }, ..s_.clone() }),
        filed().with_sample(Sample { age: Age::Said(String::new()), ..s_.clone() }),
        filed().with_sample(Sample { size: Size::Pooled { n: 0 }, ..s_.clone() }),
        filed().with_sample(Sample { size: Size::BySex { men: Count::Of(0), women: Count::Of(100) }, ..s_.clone() }),
        filed().with_sample(Sample { size: Size::BySex { men: Count::Absent, women: Count::Of(100) }, ..s_.clone() }),
        filed().with_sample(Sample { sex: Sexes::Both, size: Size::BySex { men: Count::NotGiven, women: Count::Absent }, ..s_.clone() }),
        // A count of 0 in the other sex's rows (review 17, finding 3).
        filed().with_sample(Sample { sex: Sexes::Women, size: Size::BySex { men: Count::Of(0), women: Count::Of(100) }, ..s_.clone() }),
        // A range's malformed sample (review 17, finding 2): population, study, ages.
        filed().with_range(ranged_with(Sample { population: String::new(), ..s_.clone() })),
        filed().with_range(ranged_with(Sample { population: long.clone(), ..s_.clone() })),
        filed().with_range(ranged_with(Sample { study: "a study".into(), ..s_.clone() })),
        filed().with_range(ranged_with(Sample { age: Age::Years { least: 26, most: 18 }, ..s_.clone() })),
        // A range's statistic against its kind: a human range is a measured mean's; a spread is not.
        filed().with_range(ranged(human(), Statistic::DesignValue)),
        filed().with_range(ranged(RangeKind::Spread { points: 3 }, Statistic::MeasuredMean)),
        // Records: too many, an id, a reading, a note.
        (0..=MAX_COMPARED).fold(filed(), |n, _| n.with_compared(compared(s_.clone()))),
        filed().with_compared(Compared { source: String::new(), ..compared(s_.clone()) }),
        filed().with_compared(Compared { reads: f64::NAN, ..compared(s_.clone()) }),
        filed().with_compared(Compared { note: long.clone(), ..compared(s_.clone()) }),
        filed().with_compared(compared(Sample { study: long.clone(), ..s_.clone() })),
    ] {
        let got = with(bad.clone());
        assert!(matches!(got, Got::NotPlaced(Why::Bad(Bad::Sample { index: 1 }))), "{bad:?}: {got:?}");
    }
    for good in [
        filed().with_sample(s_.clone()),
        filed().with_sample(Sample { sex: Sexes::Both, size: Size::Pooled { n: 40 }, age: Age::Said("young adults".into()), ..s_.clone() }),
        filed().with_sample(Sample { size: Size::NoPeople, age: Age::NotGiven, statistic: Statistic::DummySpecification, ..s_.clone() }),
        filed().with_sample(Sample { size: Size::BySex { men: Count::NotGiven, women: Count::Absent }, statistic: Statistic::DesignValue, licence: Licence::PublicDomain, ..s_.clone() }),
        filed().with_range(ranged(human(), Statistic::MeasuredMean)),
        filed().with_range(ranged(RangeKind::Spread { points: 3 }, Statistic::ClayPoint)),
        filed().with_range(ranged_with(s_.clone())),
        // A non-commercial study compared against is no source.
        (0..MAX_COMPARED).fold(filed(), |n, _| n.with_compared(compared(gao.clone()))),
    ] {
        let got = with(good.clone());
        assert!(matches!(got, Got::Surface(_)), "{good:?}: {got:?}");
    }
}

/// A non-commercial study (Gao 2025, Alabi 2016) taken as a source, by any id that names it or by
/// a sample licensed non-commercial, refuses the node by name (`Bad::NonCommercial`, with the
/// id); the same study compared against does not. FABRICA section 11, build item (b).
#[test]
fn a_non_commercial_source_is_refused_by_name() {
    let (f, s) = capsule();
    let place_ = on("capsule", "capsule.p", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let with = |n: Number| place(&f, &s, &Node { numbers: vec![Number::new("depth", 0.01, Unit::M, Source::Engine), n], ..place_.clone() }, &[1.0e-3]).0;
    let filed = |id: &str| Number::new("width", 0.02, Unit::M, Source::Filed(id.into()));
    let ranged = |source: &str, kind: RangeKind, sample: Sample| SourceRange::Range(Ranged { kind, least: 0.0, most: 0.1, source: source.into(), sample, sum: None });
    let eye = "B10-measured-landmarks-hands-feet-trunk.section1_3";
    let mean = sample_of(Statistic::MeasuredMean);
    let gao = Sample { study: "gao-2025".into(), licence: Licence::NonCommercial, ..mean.clone() };
    let human = |sample: &str| RangeKind::Human { sample: sample.into() };
    for (bad, id) in [
        (filed("gao-2025.table2"), "gao-2025.table2"),
        (filed("Gao2025_qims_webfetch"), "Gao2025_qims_webfetch"),
        (filed("gao-et-al-2025.table2"), "gao-et-al-2025.table2"),
        (filed("alabi-2016"), "alabi-2016"),
        (filed("PMC4995814"), "PMC4995814"),
        (filed(eye).with_sample(gao.clone()), "gao-2025"),
        (filed(eye).with_sample(Sample { study: "alabi_2016".into(), ..mean.clone() }), "alabi_2016"),
        (filed(eye).with_sample(Sample { study: "a-study".into(), licence: Licence::NonCommercial, ..mean.clone() }), "a-study"),
        (filed(eye).with_sample(mean.clone()).with_range(ranged("Alabi-2016.table3", human("toes-n100"), mean.clone())), "Alabi-2016.table3"),
        (filed(eye).with_sample(mean.clone()).with_range(ranged(eye, human("gao-2025-caucasian-men-n42"), mean.clone())), "gao-2025-caucasian-men-n42"),
        (Number::new("width", 0.02, Unit::M, Source::Engine).with_range(ranged(eye, human("caucasian-men-n42"), gao.clone())), "gao-2025"),
    ] {
        let got = with(bad.clone());
        assert!(matches!(&got, Got::NotPlaced(Why::Bad(Bad::NonCommercial { index: 1, id: i })) if i == id), "{bad:?}: {got:?}");
    }
    assert_eq!(non_commercial("gao-2025"), Some(NON_COMMERCIAL[0].0));
    assert_eq!(non_commercial("ALABI-2016"), Some(NON_COMMERCIAL[1].0));
    // Every way review 17 named the two studies: the DOIs, the author "et al." and the year, the
    // author with an initial and the year.
    for (id, want) in [
        ("10.4103_0300-1652.188351", 1),
        ("10.21037_qims-24-1113", 0),
        ("alabi-et-al-2016", 1),
        ("alabi-sa-2016", 1),
        ("gao-y-2025", 0),
        ("gao_t_2025", 0),
        ("Gao2025_qims_webfetch", 0),
        ("gao-et-al-2025.table2", 0),
    ] {
        assert_eq!(non_commercial(id), Some(NON_COMMERCIAL[want].0), "{id}");
        let got = with(filed(id));
        assert!(matches!(&got, Got::NotPlaced(Why::Bad(Bad::NonCommercial { index: 1, id: i })) if i == id), "{id}: {got:?}");
    }
    // A name that merely holds the author's is another's; the author and the year are both needed;
    // a two-digit year is not caught (the doc of `NON_COMMERCIAL`).
    for id in [eye, "young-1988", "gao-2024", "alabi-2015", "B1-face-measurements.table2", "zhigao-2025", "zhigao2025", "gaol-2025", "alabian-2016", "gao-25.table2"] {
        assert_eq!(non_commercial(id), None, "{id}");
    }
    assert!(matches!(with(filed("zhigao-2025")), Got::Surface(_)));
    let compared = Compared { source: eye.into(), sample: gao, reads: 0.37, unit: Unit::Ratio, note: String::new() };
    assert!(matches!(with(filed(eye).with_sample(mean).with_compared(compared)), Got::Surface(_)));
}

/// A target that lists a feature's parts but not the bone's own, on a ray that meets the bone's
/// own surface first, is not placed for its own reason, naming the bone's own part.
#[test]
fn the_bone_s_own_surface_left_out_of_a_target_has_its_own_reason() {
    let (f, s) = body(&[("head", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("nose", round_bone([0.0, 0.0, 0.2], [0.1, 0.0, 0.2], 0.02))], 0.0);
    let back = Node { target: Target::Parts(vec!["nose".into()]), ..on("head", "head.back", None, 0.5, [0.0; 2], [0.0, -1.0, 0.0]) };
    let (head, r) = (s.find("head").unwrap_or(usize::MAX), f64::from(0.05f32));
    match place(&f, &s, &back, &[1.0e-3]).0 {
        Got::NotPlaced(Why::OwnNotListed { part, lo, hi }) => assert!(f.part_bone(part) == head && lo <= r && r <= hi, "{part} [{lo}, {hi}]"),
        other => panic!("{other:?}"),
    }
}

/// A node in numbers only is listed with its asked point (its parent's and its own numbers) and
/// never placed, its child too, with no reading taken.
#[test]
fn a_node_in_numbers_only_is_listed_and_not_placed() {
    assert_eq!(numbers_only_misses(), Vec::<String>::new());
}

fn numbers_only_misses() -> Vec<String> {
    let (f, s) = capsule();
    let feature = Node { numbers_only: true, ..on("capsule", "capsule.horn", None, 0.5, [0.01, 0.0], [0.0, 1.0, 0.0]) };
    let tip = on("capsule", "capsule.horn.tip", Some("capsule.horn"), 0.25, [0.0, 0.02], [0.0, 1.0, 0.0]);
    let n = all(&f, &s, &[feature, tip]);
    let mut bad = Vec::new();
    for (name, want) in [("capsule.horn", [0.01, 0.0, 0.2]), ("capsule.horn.tip", [0.01, 0.02, 0.3])] {
        match got_of(&n, name) {
            Got::NotPlaced(Why::InNumbersOnly { at }) if (0..3).all(|k| (at[k] - want[k]).abs() < 1.0e-7) => {}
            other => bad.push(format!("{name}: {other:?}, its asked point {want:?}")),
        }
    }
    if n.evaluations != 0 {
        bad.push(format!("{} readings taken", n.evaluations));
    }
    bad
}

/// Seed: a node in numbers only placed on the field (seen failing the test above).
#[test]
fn seed_a_node_in_numbers_only_placed_is_caught() {
    let misses = with(Faults { numbers_placed: true, ..Faults::default() }, numbers_only_misses);
    assert!(misses.iter().any(|m| m.contains("Surface")), "{misses:?}");
}

/// Three-fold symmetry about Z: three arms at 120°, each with a node the plan pairs with the
/// first's (no left or right in any name). Each twin's crossing is the first's turned, within the
/// two readings' bounds.
#[test]
fn three_fold_twins_need_no_left_or_right() {
    let h = (3.0f64).sqrt() / 2.0;
    let tails = [[0.2f32, 0.0, 0.0], [-0.1, (0.2 * h) as f32, 0.0], [-0.1, -(0.2 * h) as f32, 0.0]];
    let arms: Vec<(String, Bone)> = tails.iter().enumerate().map(|(k, &tail)| (format!("arm{k}"), Bone { side: Some([0.0, 0.0, 1.0]), ..round_bone([0.0; 3], tail, 0.03) })).collect();
    let named: Vec<(&str, Bone)> = arms.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    let (f, s) = body(&named, 0.0);
    let nodes: Vec<Node> = (0..3).map(|k| Node { twin: if k == 0 { Twin::None } else { Twin::Of("arm0.mark".into()) }, ..on(&format!("arm{k}"), &format!("arm{k}.mark"), None, 0.5, [0.0; 2], [0.0, 0.3, 1.0]) }).collect();
    let n = all(&f, &s, &nodes);
    let first = crossing_of(&n, "arm0.mark");
    let bound = |x: &Crossing| x.along.as_ref().ok().and_then(|r| r.error()).unwrap_or(f64::INFINITY);
    for (k, sin) in [(1, h), (2, -h)] {
        let x = crossing_of(&n, &format!("arm{k}.mark"));
        let p = first.at;
        let turned = [-0.5 * p[0] - sin * p[1], sin * p[0] - 0.5 * p[1], p[2]];
        let off = norm(sub(turned, x.at));
        assert!(off <= bound(first) + bound(x) + 1.0e-6, "arm{k}: {:?} against the turn {turned:?}, {off:e} m apart", x.at);
        assert_eq!(n.nodes[k].node.twin, Twin::Of("arm0.mark".into()));
    }
}

/// Names a level deeper pass the grammar; ill-formed ones do not; a repeated deep name refuses
/// the list.
#[test]
fn deep_names_pass_and_ill_formed_or_repeated_ones_do_not() {
    for good in ["head.eye_l.inner_corner", "hand_l.index.tip", "foot_r.hallux.nail", "head.eye_l.inner", "torso.fin-2.ray.tip", "hand_l.index.mcp@3"] {
        assert!(name_ok(good), "{good}");
    }
    let long = format!("head.{}", "e".repeat(MAX_NAME - 4));
    for bad in ["head", "head..eye", "head.eye_l.", ".head.eye", "head.eye l.inner", "head.eye_l.inner@01", "head.eye.inner,x", long.as_str()] {
        assert!(!name_ok(bad), "{bad}");
    }
    let (f, s) = capsule();
    let nodes = [on("capsule", "capsule.eye_l.inner", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]), on("capsule", "capsule.eye_l.outer", None, 0.5, [0.0; 2], [0.0, 0.0, 1.0]), on("capsule", "capsule.eye_l.inner", None, 0.3, [0.0; 2], [0.0, 1.0, 0.0])];
    assert!(matches!(place_all(&f, &s, &nodes, &[1.0e-3]), Err(Refused::Duplicate { first: 0, second: 2, .. })));
}

/// An extreme is asked and not read (no instrument yet); a target naming a feature's own parts
/// takes a crossing of those parts that the bone's own target refuses, and names a part that is
/// not there.
#[test]
fn an_extreme_is_not_read_and_a_feature_s_parts_are_its_target() {
    let (f, s) = body(&[("head", round_bone([0.0; 3], [0.0, 0.0, 0.4], 0.05)), ("nose", round_bone([0.0, 0.0, 0.2], [0.1, 0.0, 0.2], 0.02))], 0.0);
    let tip = on("head", "head.nose.tip", None, 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    let extreme = place(&f, &s, &Node { kind: Kind::Extreme, ..tip.clone() }, &[1.0e-3]);
    assert!(matches!(extreme, (Got::NotPlaced(Why::NotRead { at }), 0) if at[0].abs() + at[1].abs() + (at[2] - 0.2).abs() < 1.0e-6), "{extreme:?}");
    let nose = s.find("nose").unwrap_or(usize::MAX);
    match place(&f, &s, &tip, &[1.0e-3]).0 {
        Got::NotPlaced(Why::Another { part, lo, hi }) => assert!(f.part_bone(part) == nose && lo <= 0.12 && 0.12 <= hi, "{part} [{lo}, {hi}]"),
        other => panic!("{other:?}"),
    }
    match place(&f, &s, &Node { target: Target::Parts(vec!["nose".into()]), ..tip.clone() }, &[1.0e-3]).0 {
        Got::Surface(x) => assert!(x.lo <= 0.12 && 0.12 <= x.hi && x.flagged.is_none(), "{x:?}"),
        other => panic!("{other:?}"),
    }
    let head_only = place(&f, &s, &Node { target: Target::Parts(vec!["head".into()]), ..tip.clone() }, &[1.0e-3]).0;
    assert!(matches!(head_only, Got::NotPlaced(Why::Another { .. })), "{head_only:?}");
    let chin = place(&f, &s, &Node { target: Target::Parts(vec!["chin".into()]), ..tip }, &[1.0e-3]).0;
    assert!(matches!(&chin, Got::NotPlaced(Why::Bad(Bad::NoPart { name })) if name == "chin"), "{chin:?}");
}

// ── The mesh at a node (NERVUS 8a, part 2; build item 8a.2) ─────────────────────────────────

use crate::mesh::MeshData;
use crate::nervus::proximus::{Judged, Proximus};

/// Rays round the capsule's rings: a ring has this many vertices.
const RING_N: usize = 32;
/// Rows on each of the capsule's caps, the pole and the side's end ring left out.
const CAP_ROWS: usize = 8;
/// The side's rings: every 5 cm from 0 to 0.4 m along the capsule's axis.
const SIDE_ROWS: usize = 9;
/// The f32 rounding of a vertex, and the flatness of a face of them, at most (metres).
const TOL: f64 = 1.0e-7;

/// The capsule's radius as the field has it.
fn radius() -> f64 {
    f64::from(0.05f32)
}

/// The chord's sag of a ring of [`RING_N`]: how far a face's middle lies inside the circle.
fn sag() -> f64 {
    radius() * (1.0 - specula_core::dmath::cos_f64(std::f64::consts::PI / RING_N as f64))
}

/// The angle of ring vertex `j`, from the capsule bone's side axis toward its across axis.
fn alpha(j: f64) -> f64 {
    2.0 * std::f64::consts::PI * j / RING_N as f64
}

/// The capsule of the cases meshed by rings in its bone's frame: a pole and [`CAP_ROWS`] rings on
/// each cap, [`SIDE_ROWS`] on the side (`moved(row, j)` metres outward on side row `row`, 0 at
/// `z = 0`), every vertex on the surface but for its `f32` rounding, every face wound outward.
fn ring_mesh(s: &Skeleton, moved: &dyn Fn(usize, usize) -> f64) -> MeshData {
    let [e, side, w] = frame(&s.bones()[0]).unwrap();
    let r = radius();
    // (radius, height along the axis, side row) of each row, from the south pole up.
    let mut rows: Vec<(f64, f64, Option<usize>)> = vec![(0.0, -r, None)];
    for i in 1..CAP_ROWS {
        let (sb, cb) = specula_core::dmath::sin_cos_f64(std::f64::consts::FRAC_PI_2 * i as f64 / CAP_ROWS as f64);
        rows.push((r * sb, -r * cb, None));
    }
    for k in 0..SIDE_ROWS {
        rows.push((r, 0.05 * k as f64, Some(k)));
    }
    for i in (1..CAP_ROWS).rev() {
        let (sb, cb) = specula_core::dmath::sin_cos_f64(std::f64::consts::FRAC_PI_2 * i as f64 / CAP_ROWS as f64);
        rows.push((r * sb, 0.4 + r * cb, None));
    }
    rows.push((0.0, 0.4 + r, None));
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut first = Vec::new();
    for &(rho, z, k) in &rows {
        first.push(positions.len());
        let count = if rho == 0.0 { 1 } else { RING_N };
        for j in 0..count {
            let (sa, ca) = specula_core::dmath::sin_cos_f64(alpha(j as f64));
            let rr = rho + k.map_or(0.0, |k| moved(k, j));
            positions.push([0, 1, 2].map(|x| (z * e[x] + rr * (ca * side[x] + sa * w[x])) as f32));
        }
    }
    // Outward where the frame is right-handed (side × across = along).
    let right = dot(cross(side, w), e) > 0.0;
    let mut indices = Vec::new();
    let mut tri = |a: usize, b: usize, c: usize| indices.extend(if right { [a, b, c] } else { [a, c, b] }.map(|v| v as u32));
    for k in 0..rows.len() - 1 {
        let (at, up) = (first[k], first[k + 1]);
        for j in 0..RING_N {
            let jn = (j + 1) % RING_N;
            if rows[k].0 == 0.0 {
                tri(at, up + jn, up + j);
            } else if rows[k + 1].0 == 0.0 {
                tri(at + j, at + jn, up);
            } else {
                tri(at + j, at + jn, up + jn);
                tri(at + j, up + jn, up + j);
            }
        }
    }
    MeshData { positions, indices, ..MeshData::default() }
}

/// A ray across the capsule's axis at height `z`, at ring angle `j` (a vertex's at a whole `j`, a
/// face's middle at a half), asked the radius.
fn ring_ray(name: &str, z: f64, j: f64) -> Node {
    let (sa, ca) = specula_core::dmath::sin_cos_f64(alpha(j));
    Node { name: name.to_owned(), asked: Asked::Distance(radius()), ..ray("capsule", z / 0.4, [0.0; 2], [0.0, ca, sa]) }
}

/// A joint of the capsule (its head at `t = 0`, its tail at 1).
fn capsule_joint(name: &str, t: f64, at: [f64; 3]) -> Node {
    Node { name: name.to_owned(), kind: Kind::Joint, direction: [0.0; 3], asked: Asked::Point(at), ..ray("capsule", t, [0.0; 2], [0.0; 3]) }
}

/// The capsule's nodes: rays at its rings' vertices and faces' middles halfway between two side
/// rings, its two joints, and a point in numbers only 1 cm past its north cap.
fn capsule_nodes() -> Vec<Node> {
    let mut out = Vec::new();
    for j in [0.0, 3.0, 8.0, 17.0] {
        out.push(ring_ray(&format!("capsule.vertex_{j}"), 0.225, j));
    }
    for j in [0.5, 5.5, 20.5] {
        out.push(ring_ray(&format!("capsule.face_{}", j as usize), 0.125, j));
    }
    out.push(capsule_joint("capsule.head", 0.0, [0.0; 3]));
    out.push(capsule_joint("capsule.tail", 1.0, [0.0, 0.0, 0.4]));
    out.push(Node { name: "capsule.past_cap".into(), asked: Asked::Ray, numbers_only: true, ..ray("capsule", 0.46 / 0.4, [0.0; 2], [0.0, 1.0, 0.0]) });
    out
}

/// The capsule's nodes placed at one band and the mesh read at them.
fn capsule_mesh_at(moved: &dyn Fn(usize, usize) -> f64) -> Nodes {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, moved);
    let mut nodes = all(&f, &s, &capsule_nodes());
    mesh_at(&f, &ToModel::identity(), &mesh, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
    nodes
}

fn mesh_of<'a>(n: &'a Nodes, name: &str) -> &'a MeshAt {
    n.nodes.iter().find(|p| p.node.name == name).and_then(|p| p.mesh.as_ref()).unwrap_or_else(|| panic!("{name}: no mesh read"))
}

fn measured(m: &MeshAt) -> AlongRay {
    match m.along {
        Some(Along::Measured(a)) => a,
        other => panic!("not measured along the ray: {other:?}"),
    }
}

/// The ring mesh is closed and wound outward: its winding number is 1 at the axis and 0 past a cap.
#[test]
fn the_capsule_s_ring_mesh_is_closed_and_wound_outward() {
    let (_, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let p = Proximus::new(&mesh.positions, &mesh.indices).unwrap();
    assert_eq!(p.side([0.0, 0.0, 0.2]).unwrap().judged, Judged::Inside);
    assert_eq!(p.side([0.0, 0.0, 0.6]).unwrap().judged, Judged::Outside);
}

/// NERVUS 8a.2's first test: a capsule's nodes on its ring mesh with every vertex on the surface.
/// Each crossing's true point is on the true cylinder, so its true distance from the mesh is in
/// closed form: 0 at a ring vertex's angle (the crossing is on the mesh's edge there) and the
/// chord's sag `r (1 − cos(π/n))` at a face's middle (the face is flat, its middle the nearest point
/// to a point straight out from it); each interval holds it, none reads above the sag, and the
/// error along the ray holds 0 and `−sag` (the mesh inside the surface there). The ray's origin, on
/// the axis, is inside.
#[test]
fn a_capsule_s_nodes_on_its_ring_mesh_read_within_the_chord_s_sag() {
    let nodes = capsule_mesh_at(&|_, _| 0.0);
    let sag = sag();
    let mut crossings = 0;
    for p in &nodes.nodes {
        let Got::Surface(_) = &p.got else { continue };
        crossings += 1;
        let m = p.mesh.as_ref().unwrap_or_else(|| panic!("{}: no mesh read", p.node.name));
        let truth = if p.node.name.contains("vertex") { 0.0 } else { sag };
        let a = measured(m);
        let name = &p.node.name;
        assert_eq!(m.of, Of::Crossing, "{name}");
        assert!(m.lo <= sag + TOL, "{name}: [{}, {}] reads above the sag {sag}", m.lo, m.hi);
        assert!(m.lo <= truth + TOL && truth <= m.hi + TOL, "{name}: the distance {truth} outside [{}, {}]", m.lo, m.hi);
        assert!(a.lo <= -truth + TOL && -truth <= a.hi + TOL, "{name}: the error along the ray {} outside [{}, {}]", -truth, a.lo, a.hi);
        assert_eq!(m.side.judged, Judged::Inside, "{name}: the ray's origin");
        // From an origin inside the mesh the first hit is an exit (review `rev-meshat/1`, M1).
        assert!(!a.entering, "{name}: the first hit from an inside origin entered");
        assert!(m.depth.is_none() && m.vertices.len() == MESH_AT_VERTICES && m.weights == Weights::NotBound, "{name}");
        assert!(m.vertices.windows(2).all(|v| v[0].distance < v[1].distance || (v[0].distance == v[1].distance && v[0].index < v[1].index)), "{name}: {:?}", m.vertices);
    }
    // A distance is never below 0 (review `rev-meshat/1`, M1: `lo` clamped).
    for p in &nodes.nodes {
        if let Some(m) = &p.mesh {
            assert!(m.lo >= 0.0, "{}: lo {} below 0", p.node.name, m.lo);
        }
    }
    assert_eq!(crossings, 7, "{nodes:?}");
}

/// NERVUS 8a.2's second test: the same mesh with the vertices near one node moved out by 2 mm
/// (on the two side rings about it, the node's vertex and its two neighbours): the error along
/// that node's ray reads 2 mm within its bound, the mesh outside the surface.
#[test]
fn a_mesh_moved_out_by_2_mm_reads_2_mm_along_the_ray() {
    let eps = 2.0e-3;
    // The node `capsule.vertex_8` is at ring angle 8, halfway between side rows 4 (0.2 m) and 5.
    let nodes = capsule_mesh_at(&|k, j| if (k == 4 || k == 5) && (7..=9).contains(&j) { eps } else { 0.0 });
    let m = mesh_of(&nodes, "capsule.vertex_8");
    let a = measured(m);
    assert!(a.lo <= eps + TOL && eps <= a.hi + TOL, "the error along the ray: {eps} outside [{}, {}]", a.lo, a.hi);
    assert!(a.lo > 0.0, "the mesh is outside the surface: [{}, {}]", a.lo, a.hi);
    assert!(a.hi - a.lo <= 2.0 * m.spread + TOL, "[{}, {}] wider than the crossing's band {}", a.lo, a.hi, m.spread);
    // A node away from the moved vertices still reads 0.
    let b = measured(mesh_of(&nodes, "capsule.vertex_0"));
    assert!(b.lo <= TOL && -TOL <= b.hi, "[{}, {}]", b.lo, b.hi);
}

/// NERVUS 8a.2's third test: a joint of the capsule is inside its mesh, and a point past its cap
/// outside. The past-cap point is asked (a node in numbers only), labelled so: its distance from
/// the mesh (the north pole's vertex 1 cm below it) and the field's depth there are both 1 cm.
#[test]
fn a_joint_of_the_capsule_is_inside_and_a_point_past_its_cap_outside() {
    let nodes = capsule_mesh_at(&|_, _| 0.0);
    for joint in ["capsule.head", "capsule.tail"] {
        let m = mesh_of(&nodes, joint);
        assert_eq!((m.of, m.side.judged), (Of::Point, Judged::Inside), "{joint}: {m:?}");
        assert!(m.along.is_none() && m.depth.is_some(), "{joint}");
        // The cap's sphere is radius r about the joint: the mesh within r of it.
        assert!(m.lo <= radius() + TOL && m.hi > 0.0, "{joint}: [{}, {}]", m.lo, m.hi);
    }
    let m = mesh_of(&nodes, "capsule.past_cap");
    assert_eq!((m.of, m.side.judged), (Of::Asked, Judged::Outside), "{m:?}");
    assert_eq!(m.spread, 0.0, "an asked point is exact");
    assert!(m.lo <= 0.01 + TOL && 0.01 <= m.hi + TOL, "the distance [{}, {}]", m.lo, m.hi);
    let d = m.depth.as_ref().unwrap();
    assert!(d.lo <= 0.01 + TOL && d.hi.is_some_and(|h| 0.01 <= h + TOL), "the field's depth {d:?}");
}

/// The seed of the crossing's bound left out of the distance is caught here (NERVUS 8a.2's seeds;
/// item 2's calibration): the capsule read through its field held flat a sixth of a band inside
/// (`max(F, −m)`), so that the node's point lies off the true crossing by most of its half width,
/// outward. The true crossing, at a ring vertex's angle, is on the mesh's edge (distance 0 within
/// the vertices' rounding); the node's point reads `d̂` above its `η_M`, so only the crossing's
/// spread puts the truth inside the interval.
///
/// The error along the ray holds its truth too (review `rev-meshat/1`, M1 (a)): `(t_M − t*) · |A
/// d|`, `t*` = r the true crossing and `t_M` the mesh's first hit found here by brute force: an
/// interval without the crossing's bound leaves it out.
#[test]
fn a_crossing_held_off_its_truth_keeps_the_truth_in_its_distance() {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let mut placed = [held_off(&f, &s)];
    mesh_at_by(&|q| side(&f, q), Some(&f), &ToModel::identity(), &mesh, &mut placed).unwrap_or_else(|e| panic!("{e}"));
    let at = placed[0].mesh.as_ref().unwrap();
    // The case has teeth: without the spread the interval would leave the truth out.
    assert!(at.distance - at.eta > TOL && at.distance > at.spread / 2.0, "{at:?}");
    assert!(at.lo <= TOL, "the true distance 0 outside [{}, {}]", at.lo, at.hi);
    let Got::Surface(x) = &placed[0].got else { unreachable!() };
    let t_m = rev_ray_first(x.origin, x.direction, &mesh).unwrap_or_else(|| panic!("no hit"));
    let truth = (t_m - radius()) * norm(x.direction);
    let a = measured(at);
    // Teeth: the crossing's middle is off the truth by more than the slack.
    let mid = x.along.as_ref().map_or(f64::NAN, |r| r.value());
    assert!(((t_m - mid) - truth).abs() > 10.0 * TOL, "no teeth: mid {mid}");
    assert!(a.lo <= truth + TOL && truth <= a.hi + TOL, "the error along the ray {truth:e} outside [{:e}, {:e}]", a.lo, a.hi);
}

/// The band at which the held-off crossings are placed.
const HELD_BAND: f64 = 1.0e-3;

/// `capsule.vertex_8` placed through the capsule's field held flat a sixth of a band inside
/// (`max(F, −m)`): its point off the true crossing by most of its half width, outward.
fn held_off(f: &Flesh, s: &Skeleton) -> Placed {
    let m = (HELD_BAND / 6.0) as f32;
    let held = |q: [f32; 3]| f.value(q).max(-m);
    let node = ring_ray("capsule.vertex_8", 0.225, 8.0);
    let (got, evals) = place_by(&held, f, s, &node, &[HELD_BAND], Budget::alone(MAX_NODE_EVALUATIONS), None, Hang::default());
    assert!(matches!(got, Got::Surface(_)), "{got:?}");
    Placed { node, bone: Some(0), got, evaluations: evals, mesh: None }
}

// Truth computed outside the code (review `rev-meshat/1`'s probes): Ericson's closest point on a
// triangle and Möller–Trumbore over every face, in plain `f64`.

/// Ericson's closest point on a triangle (Real-Time Collision Detection 5.1.5): its distance.
fn rev_tri_dist(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let q = |x: [f64; 3]| norm(sub(p, x));
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return q(a);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return q(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return q([0, 1, 2].map(|k| a[k] + v * ab[k]));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return q(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return q([0, 1, 2].map(|k| a[k] + w * ac[k]));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return q([0, 1, 2].map(|k| b[k] + w * (c[k] - b[k])));
    }
    let den = 1.0 / (va + vb + vc);
    let (v, w) = (vb * den, vc * den);
    q([0, 1, 2].map(|k| a[k] + ab[k] * v + ac[k] * w))
}

/// The distance from `p` to the mesh, every face read.
fn rev_mesh_dist(p: [f64; 3], m: &MeshData) -> f64 {
    let v = |i: u32| m.positions[i as usize].map(f64::from);
    m.indices.as_chunks::<3>().0.iter().map(|t| rev_tri_dist(p, v(t[0]), v(t[1]), v(t[2]))).fold(f64::INFINITY, f64::min)
}

/// Möller–Trumbore: the least `t ≥ 0` over every face, edges taken with a small tolerance.
fn rev_ray_first(o: [f64; 3], d: [f64; 3], m: &MeshData) -> Option<f64> {
    let v = |i: u32| m.positions[i as usize].map(f64::from);
    let mut best: Option<f64> = None;
    for t in m.indices.as_chunks::<3>().0 {
        let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
        let (e1, e2) = (sub(b, a), sub(c, a));
        let pv = cross(d, e2);
        let det = dot(e1, pv);
        if det.abs() < 1.0e-300 {
            continue;
        }
        let inv = 1.0 / det;
        let tv = sub(o, a);
        let u = dot(tv, pv) * inv;
        if !(-1.0e-9..=1.0 + 1.0e-9).contains(&u) {
            continue;
        }
        let qv = cross(tv, e1);
        let w = dot(d, qv) * inv;
        if w < -1.0e-9 || u + w > 1.0 + 1.0e-9 {
            continue;
        }
        let tt = dot(e2, qv) * inv;
        if tt >= 0.0 && best.is_none_or(|b| tt < b) {
            best = Some(tt);
        }
    }
    best
}

/// `A`'s linear part applied, in plain `f64`.
fn rev_lin(a: &crate::math3::Affine, x: [f64; 3]) -> [f64; 3] {
    let c = a.cols.map(|v| v.map(f64::from));
    [0, 1, 2].map(|k| c[0][k] * x[0] + c[1][k] * x[1] + c[2][k] * x[2])
}

/// `A x`, in plain `f64`.
fn rev_apply(a: &crate::math3::Affine, x: [f64; 3]) -> [f64; 3] {
    let l = rev_lin(a, x);
    [0, 1, 2].map(|k| l[k] + f64::from(a.t[k]))
}

/// A rotation by `ang` about `axis` (columns, `f32`).
fn rev_rot(axis: [f64; 3], ang: f64) -> [[f32; 3]; 3] {
    let n = norm(axis);
    let [x, y, z] = axis.map(|v| v / n);
    let (s, c) = specula_core::dmath::sin_cos_f64(ang);
    let k = 1.0 - c;
    [
        [(c + x * x * k) as f32, (y * x * k + z * s) as f32, (z * x * k - y * s) as f32],
        [(x * y * k - z * s) as f32, (c + y * y * k) as f32, (z * y * k + x * s) as f32],
        [(x * z * k + y * s) as f32, (y * z * k - x * s) as f32, (c + z * z * k) as f32],
    ]
}

/// `base` moved by `aff`, its corners rounded to `f32`.
fn rev_moved_mesh(base: &MeshData, aff: &crate::math3::Affine) -> MeshData {
    MeshData { positions: base.positions.iter().map(|p| rev_apply(aff, p.map(f64::from)).map(|x| x as f32)).collect(), indices: base.indices.clone(), ..MeshData::default() }
}

/// The review's seven transforms, each with the scale of a depth (`None`: not read).
fn seven_transforms() -> Vec<(&'static str, crate::math3::Affine, Option<f64>)> {
    use crate::math3::Affine;
    let rot = rev_rot([1.0, 2.0, 3.0], 0.7);
    let id = Affine::IDENTITY.cols;
    vec![
        ("identity", Affine::IDENTITY, Some(1.0)),
        ("scale 0.01", Affine { cols: [[0.01, 0.0, 0.0], [0.0, 0.01, 0.0], [0.0, 0.0, 0.01]], t: [0.0; 3] }, Some(f64::from(0.01f32))),
        ("scale 100", Affine { cols: [[100.0, 0.0, 0.0], [0.0, 100.0, 0.0], [0.0, 0.0, 100.0]], t: [0.0; 3] }, Some(100.0)),
        ("rotation", Affine { cols: rot, t: [0.0; 3] }, None),
        ("diag 1 2 0.5", Affine { cols: [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 0.5]], t: [0.0; 3] }, None),
        ("rotation + 1 km", Affine { cols: rot, t: [1000.0, -700.0, 1000.0] }, None),
        ("translation 1 km z", Affine { cols: id, t: [0.0, 0.0, 1000.0] }, Some(1.0)),
    ]
}

/// The slack of a truth computed here under `aff`: the corners' and the closed form's `f32`
/// rounding, scaled, and the translation's rounding.
fn slack(a: &ToModel, aff: &crate::math3::Affine) -> f64 {
    let big = aff.t.iter().fold(0.0f64, |m, x| m.max(f64::from(*x).abs()));
    1.0e-7 * a.s_max() + 1.0e-14 * (1.0 + big)
}

/// Every interval of `nodes` (the capsule's, read on `mesh` = the ring mesh moved by `aff`) against
/// its truth computed here: the distance from the closed-form point mapped, by brute force; the
/// error along a ray from its first hit by brute force; the depth from the closed form scaled
/// (`depth_scale`), where given. Its misses, and a line of the least margins.
fn truth_misses(name: &str, aff: &crate::math3::Affine, depth_scale: Option<f64>, mesh: &MeshData, nodes: &[Placed], depth_only: bool) -> (Vec<String>, String) {
    let a = ToModel::of(aff).unwrap();
    let r = radius();
    let slack = slack(&a, aff);
    let mut bad = Vec::new();
    let (mut worst_d, mut worst_a, mut worst_z) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
    for p in nodes {
        let Some(m) = &p.mesh else { continue };
        let nm = &p.node.name;
        let x_true = match &p.got {
            Got::Surface(x) => {
                let xs = [0, 1, 2].map(|k| x.origin[k] + r * x.direction[k]);
                let ad = rev_lin(aff, x.direction);
                match (rev_ray_first(rev_apply(aff, x.origin), ad, mesh), &m.along) {
                    (Some(th), Some(Along::Measured(al))) => {
                        let truth = (th - r) * norm(ad);
                        let margin = (truth - al.lo).min(al.hi - truth);
                        worst_a = worst_a.min(margin);
                        if margin < -slack && !depth_only {
                            bad.push(format!("{name} {nm}: along truth {truth:e} outside [{:e}, {:e}]", al.lo, al.hi));
                        }
                    }
                    other => bad.push(format!("{name} {nm}: along {other:?}")),
                }
                xs
            }
            Got::Point(_) => {
                if nm.ends_with("tail") {
                    [0.0, 0.0, f64::from(0.4f32)]
                } else {
                    [0.0; 3]
                }
            }
            Got::NotPlaced(Why::InNumbersOnly { at }) => *at,
            other => panic!("{other:?}"),
        };
        let truth = rev_mesh_dist(rev_apply(aff, x_true), mesh);
        let margin = (truth - m.lo).min(m.hi - truth);
        worst_d = worst_d.min(margin);
        if margin < -slack && !depth_only {
            bad.push(format!("{name} {nm}: distance truth {truth:e} outside [{:e}, {:e}] (d {:e}, spread {:e}, eta {:e})", m.lo, m.hi, m.distance, m.spread, m.eta));
        }
        if let (Some(sc), Some(dp)) = (depth_scale, &m.depth) {
            let fz = if matches!(p.got, Got::Point(_)) { r } else { x_true[2] - (f64::from(0.4f32) + r) };
            let truth = sc * fz;
            // `hi` not measured (`None`) claims nothing above.
            let margin = (truth - dp.lo).min(dp.hi.map_or(f64::INFINITY, |h| h - truth));
            worst_z = worst_z.min(margin);
            if margin < -slack {
                bad.push(format!("{name} {nm}: depth truth {truth:e} outside [{:e}, {:?}]", dp.lo, dp.hi));
            }
        }
    }
    (bad, format!("{name}: s_max {:e}, slack {slack:e}; least margins: distance {worst_d:e}, along {worst_a:e}, depth {worst_z:e}", a.s_max()))
}

/// The capsule's nodes read on its ring mesh moved by each of the seven transforms.
fn transformed_misses(depth_only: bool, which: &[&str]) -> Vec<String> {
    let (f, s) = capsule();
    let base = ring_mesh(&s, &|_, _| 0.0);
    let mut bad = Vec::new();
    for (name, aff, depth_scale) in seven_transforms() {
        if !which.is_empty() && !which.contains(&name) {
            continue;
        }
        let mesh = rev_moved_mesh(&base, &aff);
        let mut nodes = all(&f, &s, &capsule_nodes());
        mesh_at(&f, &ToModel::of(&aff).unwrap(), &mesh, &mut nodes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (b, line) = truth_misses(name, &aff, depth_scale, &mesh, &nodes.nodes, depth_only);
        if !b.is_empty() {
            bad.push(line);
        }
        bad.extend(b);
    }
    bad
}

/// The capsule read through seven transforms (identity, scales 0.01 and 100, a rotation, diag(1,
/// 2, 0.5), a rotation with 1 km of translation, 1 km along Z; review `rev-meshat/1`, M1 (b)):
/// every distance, error along a ray and depth holds its truth computed here.
#[test]
fn the_capsule_read_through_seven_transforms_holds_every_truth() {
    let bad = transformed_misses(false, &[]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The held-off crossing read through a scale of 100 and through a rotation 1 km away (review
/// `rev-meshat/1`, M1 (b)): its distance and its error along the ray hold their truths computed
/// here. At scale 100 the crossing's spread is `s_max` times its field-frame ball: without
/// `s_max`, the truth is left out.
fn held_off_moved_misses() -> Vec<String> {
    let (f, s) = capsule();
    let base = ring_mesh(&s, &|_, _| 0.0);
    let mut bad = Vec::new();
    for (name, aff, _) in seven_transforms() {
        if name != "scale 100" && name != "rotation + 1 km" {
            continue;
        }
        let mesh = rev_moved_mesh(&base, &aff);
        let mut placed = [held_off(&f, &s)];
        mesh_at_by(&|q| side(&f, q), Some(&f), &ToModel::of(&aff).unwrap(), &mesh, &mut placed).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (b, line) = truth_misses(name, &aff, None, &mesh, &placed, false);
        if !b.is_empty() {
            bad.push(line);
        }
        bad.extend(b);
    }
    bad
}

#[test]
fn a_held_off_crossing_scaled_100_and_turned_1_km_away_holds_its_truths() {
    let bad = held_off_moved_misses();
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The depth at 1 km (review `rev-meshat/1`, M1 (f)): the capsule moved 1 km along Z, each joint's
/// and the past-cap point's depth holds the closed form, the rounding of `A o` to `f32` (about 3e-5
/// m there) counted outward.
#[test]
fn the_depth_1_km_away_holds_its_truth() {
    let bad = transformed_misses(true, &["translation 1 km z"]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// `ρ_A` held exactly (review `rev-meshat/1`, M1 (c)): the asked point past the cap, the mesh moved
/// 1 km and 3 km along the axis; the truth (`A o` exact) by TwoSum against the pole's height. At 1
/// km the review's figures: truth 9.98779982328413e-3, and without `ρ_A` the interval
/// [9.98779982330663e-3, 9.98779982330714e-3] leaves it out.
#[test]
fn the_asked_point_1_km_away_holds_its_truth_by_two_sum() {
    use crate::math3::Affine;
    let (f, s) = capsule();
    let base = ring_mesh(&s, &|_, _| 0.0);
    let mut bad = Vec::new();
    for tz in [1000.0f32, 3000.0] {
        let aff = Affine { cols: Affine::IDENTITY.cols, t: [0.0, 0.0, tz] };
        let mesh = rev_moved_mesh(&base, &aff);
        let mut nodes = all(&f, &s, &capsule_nodes());
        mesh_at(&f, &ToModel::of(&aff).unwrap(), &mesh, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
        let p = nodes.nodes.iter().find(|p| p.node.name == "capsule.past_cap").unwrap();
        let Got::NotPlaced(Why::InNumbersOnly { at }) = p.got else { panic!("{:?}", p.got) };
        let m = p.mesh.as_ref().unwrap();
        let vz = mesh.positions.iter().map(|q| f64::from(q[2])).fold(f64::NEG_INFINITY, f64::max);
        let (sum, err) = specula_core::numerus::two_sum(at[2], f64::from(tz));
        let truth = (sum - vz) + err;
        if !(m.lo <= truth && truth <= m.hi) {
            bad.push(format!("tz {tz}: truth {truth:.17e} outside [{:.17e}, {:.17e}] (rho_a {:e})", m.lo, m.hi, m.rho_a));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// A node refused in the middle of the list (an asked point of NaN at index 5; review
/// `rev-meshat/1`, M1 (e)): the call is refused naming it, and nothing is written.
#[test]
fn a_refusal_mid_list_writes_nothing() {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let mut v = all(&f, &s, &capsule_nodes()).nodes;
    let mut bad = v[7].clone();
    bad.got = Got::NotPlaced(Why::InNumbersOnly { at: [f64::NAN; 3] });
    v.insert(5, bad);
    let r = mesh_at_by(&|q| side(&f, q), Some(&f), &ToModel::identity(), &mesh, &mut v);
    let written = v.iter().filter(|p| p.mesh.is_some()).count();
    assert!(matches!(r, Err(NotAt::Query { node: 5, .. })) && written == 0, "{r:?}, written {written}");
}

/// A closed cube `[0, 0.1]³`, every face wound outward.
fn cube() -> MeshData {
    let positions = (0..8u32).map(|i| [(i & 1) as f32 * 0.1, ((i >> 1) & 1) as f32 * 0.1, ((i >> 2) & 1) as f32 * 0.1]).collect();
    let indices = vec![0, 2, 3, 0, 3, 1, 4, 5, 7, 4, 7, 6, 0, 1, 5, 0, 5, 4, 2, 6, 7, 2, 7, 3, 0, 4, 6, 0, 6, 2, 1, 3, 7, 1, 7, 5];
    MeshData { positions, indices, ..MeshData::default() }
}

/// A joint whose three readings each have a bound `e` (review `rev-meshat/1`, M1 (g)): its point
/// is `e` off the truth on every coordinate, outward along the diagonal of a cube's corner, so its
/// distance is off by `e √3`. The interval holds the truth only with the ball of the three bounds
/// as its spread, not one reading's bound.
#[test]
fn a_joint_s_spread_is_the_ball_of_its_readings() {
    let (f, _) = capsule();
    let mesh = cube();
    let e = 1.0e-3;
    let truth_at = [0.11f64; 3];
    let pts = truth_at.map(|x| POINT.within(x + e, e * (1.0 + 1.0e-6), "a joint e off the truth".to_owned()));
    let node = capsule_joint("capsule.head", 0.0, [0.0; 3]);
    let mut placed = [Placed { node, bone: Some(0), got: Got::Point(pts), evaluations: 0, mesh: None }];
    mesh_at_by(&|q| side(&f, q), Some(&f), &ToModel::identity(), &mesh, &mut placed).unwrap_or_else(|e| panic!("{e}"));
    let m = placed[0].mesh.as_ref().unwrap();
    let truth = rev_mesh_dist(truth_at, &mesh);
    // Teeth: the node's point reads its distance e √3 farther than the truth.
    assert!(m.distance - truth > 1.5 * e, "no teeth: d {} truth {truth}", m.distance);
    assert!(m.lo <= truth && truth <= m.hi, "the truth {truth:e} outside [{:e}, {:e}] (spread {:e})", m.lo, m.hi, m.spread);
}

/// `η_M` is 8a.1's `eta` plus `ρ_A(o)`, by its formula (review `rev-meshat/1`, M1 (h)), on the
/// capsule's nodes at the identity and 1 km away. **An assertion on the formula, not a case that
/// leaves the truth out:** no such case was built. Near the mesh, `ρ_A(o)` is of the size of the
/// coordinates' rounding, which is what 8a.1's `eta` bounds, so dropping `eta` did not exclude a
/// truth computed here on any of the seven transforms.
#[test]
fn the_distance_s_eta_is_8a1_s_eta_plus_rho() {
    use crate::math3::Affine;
    let (f, s) = capsule();
    let base = ring_mesh(&s, &|_, _| 0.0);
    let mut bad = Vec::new();
    for aff in [Affine::IDENTITY, Affine { cols: Affine::IDENTITY.cols, t: [0.0, 0.0, 1000.0] }] {
        let mesh = rev_moved_mesh(&base, &aff);
        let p = Proximus::new(&mesh.positions, &mesh.indices).unwrap();
        let mut nodes = all(&f, &s, &capsule_nodes());
        mesh_at(&f, &ToModel::of(&aff).unwrap(), &mesh, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
        for q in &nodes.nodes {
            let Some(m) = &q.mesh else { continue };
            let n = p.nearest(m.at).unwrap();
            let want = up(n.eta + m.rho_a, 1);
            if m.eta != want || n.eta <= 0.0 {
                bad.push(format!("{} at t {:?}: eta {:e}, 8a.1's {:e} plus rho {:e} is {want:e}", q.node.name, aff.t, m.eta, n.eta, m.rho_a));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A crossing whose place along its ray was not measured is said so (review `rev-meshat/1`, m1):
/// never `Along::Measured` with NaN bounds, as before this fix.
#[test]
fn a_crossing_not_measured_along_its_ray_says_so() {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let nodes = all(&f, &s, &capsule_nodes());
    let mut p0 = nodes.nodes.iter().find(|p| p.node.name == "capsule.vertex_0").unwrap().clone();
    let Got::Surface(x) = &mut p0.got else { panic!() };
    x.along = specula_core::numerus::not_measured("a crossing not measured along its ray");
    let mut v = [p0];
    mesh_at_by(&|q| side(&f, q), Some(&f), &ToModel::identity(), &mesh, &mut v).unwrap_or_else(|e| panic!("{e}"));
    let m = v[0].mesh.as_ref().unwrap();
    assert_eq!(m.along, Some(Along::NotMeasured), "{m:?}");
    assert!(!m.lo.is_nan() && !m.hi.is_nan(), "{m:?}");
}

/// The nearest vertices list each place once with its copies (review `rev-meshat/1`, m4): every
/// vertex of the ring mesh given a copy, each node lists the same places as without the copies,
/// each with 2 copies and its lower index.
#[test]
fn copies_of_a_place_are_listed_once_with_their_count() {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let mut doubled = mesh.clone();
    let n = mesh.positions.len();
    doubled.positions.extend(mesh.positions.clone());
    let mut once = all(&f, &s, &capsule_nodes());
    mesh_at(&f, &ToModel::identity(), &mesh, &mut once).unwrap_or_else(|e| panic!("{e}"));
    let mut twice = all(&f, &s, &capsule_nodes());
    mesh_at(&f, &ToModel::identity(), &doubled, &mut twice).unwrap_or_else(|e| panic!("{e}"));
    for (a, b) in once.nodes.iter().zip(&twice.nodes) {
        let (Some(ma), Some(mb)) = (&a.mesh, &b.mesh) else { continue };
        assert_eq!(ma.vertices.len(), mb.vertices.len(), "{}", a.node.name);
        for (va, vb) in ma.vertices.iter().zip(&mb.vertices) {
            assert!(va.copies == 1 && vb.copies == 2 && (vb.index as usize) < n && va.index == vb.index && va.distance == vb.distance, "{}: {va:?} against {vb:?}", a.node.name);
        }
    }
}

/// Each reading names the level it was read on, and a call on another level overwrites every
/// node's (review `rev-meshat/1`, m8).
#[test]
fn the_level_read_is_recorded_and_another_level_overwrites_it() {
    let (f, s) = capsule();
    let first = ring_mesh(&s, &|_, _| 0.0);
    let second = ring_mesh(&s, &|k, _| if k == 4 { 2.0e-3 } else { 0.0 });
    let (l1, l2) = (Level::of(&first), Level::of(&second));
    assert!(l1 != l2 && l1.vertices == first.positions.len() && l1.triangles == first.indices.len() / 3, "{l1:?} {l2:?}");
    let mut nodes = all(&f, &s, &capsule_nodes());
    mesh_at(&f, &ToModel::identity(), &first, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
    assert!(nodes.nodes.iter().filter_map(|p| p.mesh.as_ref()).all(|m| m.level == l1));
    mesh_at(&f, &ToModel::identity(), &second, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
    let read: Vec<Level> = nodes.nodes.iter().filter_map(|p| p.mesh.as_ref()).map(|m| m.level).collect();
    assert!(read.len() == 10 && read.iter().all(|l| *l == l2), "{read:?}");
}

/// The work of a call (review `rev-meshat/1`, m5): the winding is summed once an origin (the
/// capsule's seven rays share two origins; its two joints and its asked point are three points:
/// five sums, not ten), each over every face; every node reads every place.
#[test]
fn the_winding_is_summed_once_an_origin() {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let mut nodes = all(&f, &s, &capsule_nodes());
    let work = mesh_at(&f, &ToModel::identity(), &mesh, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
    let faces = (mesh.indices.len() / 3) as u64;
    assert_eq!(work, MeshWork { nodes: 10, windings: 5, winding_faces: 5 * faces, places: mesh.positions.len(), vertex_reads: 10 * mesh.positions.len() as u64 });
}

/// Runs `run` (a test's body) with the faults set to `f`: what it panicked with, or nothing.
fn panic_of(f: Faults, run: fn()) -> String {
    let got = with(f, || std::panic::catch_unwind(run));
    match got {
        Ok(()) => String::new(),
        Err(e) => e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_else(|| "a panic".to_owned()),
    }
}

/// The seeds of 8a.2 (the builder's four and review `rev-meshat/1`'s ten): each fails the test
/// named beside it, with the words given.
#[test]
fn seeds_of_the_mesh_at_a_node_are_caught() {
    type Seed = (&'static str, Faults, fn(), &'static str);
    let d = Faults::default();
    let seeds: [Seed; 14] = [
        ("at_no_e", Faults { at_no_e: true, ..d }, a_crossing_held_off_its_truth_keeps_the_truth_in_its_distance, "the true distance 0 outside"),
        ("at_along_sign", Faults { at_along_sign: true, ..d }, a_mesh_moved_out_by_2_mm_reads_2_mm_along_the_ray, "the error along the ray"),
        ("at_winding_negated", Faults { at_winding_negated: true, ..d }, a_joint_of_the_capsule_is_inside_and_a_point_past_its_cap_outside, "capsule.head"),
        ("at_asked_as_crossing", Faults { at_asked_as_crossing: true, ..d }, a_joint_of_the_capsule_is_inside_and_a_point_past_its_cap_outside, "Crossing"),
        ("at_lo_unclamped", Faults { at_lo_unclamped: true, ..d }, a_capsule_s_nodes_on_its_ring_mesh_read_within_the_chord_s_sag, "below 0"),
        ("at_one_reading", Faults { at_one_reading: true, ..d }, a_joint_s_spread_is_the_ball_of_its_readings, "outside"),
        ("at_no_rho", Faults { at_no_rho: true, ..d }, the_asked_point_1_km_away_holds_its_truth_by_two_sum, "tz 1000"),
        ("at_no_eta", Faults { at_no_eta: true, ..d }, the_distance_s_eta_is_8a1_s_eta_plus_rho, "8a.1's"),
        ("at_spread_no_s_max", Faults { at_spread_no_s_max: true, ..d }, a_held_off_crossing_scaled_100_and_turned_1_km_away_holds_its_truths, "scale 100 capsule.vertex_8: distance truth"),
        ("at_along_no_ball", Faults { at_along_no_ball: true, ..d }, a_crossing_held_off_its_truth_keeps_the_truth_in_its_distance, "the error along the ray"),
        ("at_entering_flipped", Faults { at_entering_flipped: true, ..d }, a_capsule_s_nodes_on_its_ring_mesh_read_within_the_chord_s_sag, "entered"),
        ("at_depth_inward", Faults { at_depth_inward: true, ..d }, the_depth_1_km_away_holds_its_truth, "depth truth"),
        ("at_ties_high", Faults { at_ties_high: true, ..d }, a_capsule_s_nodes_on_its_ring_mesh_read_within_the_chord_s_sag, "NearVertex"),
        ("at_half_write", Faults { at_half_write: true, ..d }, a_refusal_mid_list_writes_nothing, "written 5"),
    ];
    let mut missed = Vec::new();
    for (name, f, run, words) in seeds {
        let said = panic_of(f, run);
        if !said.contains(words) {
            missed.push(format!("{name}: wanted '{words}', got '{}'", said.chars().take(300).collect::<String>()));
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}

/// The bounds: past [`MAX_NODES`] nodes, or a level that is no mesh, the call is refused by name,
/// and nothing is written.
#[test]
fn the_mesh_at_nodes_is_refused_past_its_bounds() {
    let (f, s) = capsule();
    let mesh = ring_mesh(&s, &|_, _| 0.0);
    let one = all(&f, &s, &capsule_nodes()).nodes.swap_remove(0);
    let mut many = vec![one; MAX_NODES + 1];
    assert_eq!(mesh_at_by(&|q| side(&f, q), Some(&f), &ToModel::identity(), &mesh, &mut many), Err(NotAt::Nodes { count: MAX_NODES + 1 }));
    let mut nodes = all(&f, &s, &capsule_nodes());
    let empty = MeshData { positions: mesh.positions.clone(), ..MeshData::default() };
    let refused = mesh_at(&f, &ToModel::identity(), &empty, &mut nodes);
    assert_eq!(refused.map_err(|e| e.code()), Err("no_triangles"));
    assert!(nodes.nodes.iter().all(|p| p.mesh.is_none()));
}

/// What a node's mesh reading came to, as words to count by: a crossing hit or not along its ray
/// and how its ray's origin was judged; a point or an asked point and how it was judged; none, with
/// the node's reason.
fn outcome(p: &Placed) -> String {
    let Some(m) = &p.mesh else {
        return format!("none: {}", if let Got::NotPlaced(w) = &p.got { w.code() } else { "placed" });
    };
    let judged = match m.side.judged {
        Judged::Inside => "inside".to_owned(),
        Judged::Outside => "outside".to_owned(),
        Judged::Wrapped { times } => format!("wrapped {times}"),
        Judged::NotJudged(u) => format!("not judged ({u:?})"),
    };
    match (m.of, &m.along) {
        (Of::Crossing, Some(Along::Measured(_))) => format!("crossing hit, origin {judged}"),
        (Of::Crossing, _) => format!("crossing not hit, origin {judged}"),
        (of, _) => format!("{} {judged}", of.code()),
    }
}

/// NERVUS 8a.2's fourth test: the median man's nodes (his plan's) at his level 0, his field's frame
/// the model's. The count by what each came to is pinned; every crossing has its `MeshAt`; the
/// numbers (the worst error along a ray and where, the widest interval, the farthest node) are
/// reported, not held: with `SPECULA_MESH_AT_REPORT` naming a file they are written there, and the
/// line is in every assertion's message.
#[test]
#[allow(clippy::disallowed_methods, reason = "a measurement of this build's speed, reported and never held (review rev-meshat/1, m5): timed from outside the call")]
fn the_median_man_s_nodes_at_his_level_0() {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let plan = homo::plan_for(&man).unwrap_or_else(|e| panic!("{e:?}"));
    let mut nodes = of_homo_planned(&man, &plan, &BANDS).unwrap_or_else(|e| panic!("{e}"));
    let shape = man.recipe(homo::resolution_for(&body));
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let style = crate::Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap();
    let lib = BTreeMap::new();
    let model = crate::build(&text, &crate::BuildParams { library: Some(&lib), ..crate::BuildParams::new(&style) }).unwrap();
    let level = &model.lods[0];
    let field = man.field().unwrap_or_else(|e| panic!("his field: {e}"));
    let start = std::time::Instant::now();
    let work = mesh_at(field.flesh(), &ToModel::identity(), level, &mut nodes).unwrap_or_else(|e| panic!("{e}"));
    let took = start.elapsed();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for p in &nodes.nodes {
        *counts.entry(outcome(p)).or_default() += 1;
    }
    let mut worst_along = (0.0f64, String::new(), [0.0f64; 2]);
    let (mut widest, mut farthest, mut farthest_crossing) = ((0.0f64, String::new()), (0.0f64, String::new()), (0.0f64, String::new()));
    let mut findings = Vec::new();
    for p in &nodes.nodes {
        let Some(m) = &p.mesh else { continue };
        let name = &p.node.name;
        if let Some(Along::Measured(a)) = &m.along {
            let mid = a.lo + (a.hi - a.lo) / 2.0;
            if mid.abs() > worst_along.0.abs() {
                worst_along = (mid, name.clone(), [a.lo, a.hi]);
            }
        }
        if m.hi - m.lo > widest.0 {
            widest = (m.hi - m.lo, name.clone());
        }
        if m.distance > farthest.0 {
            farthest = (m.distance, name.clone());
        }
        if m.of == Of::Crossing && m.distance > farthest_crossing.0 {
            farthest_crossing = (m.distance, name.clone());
        }
        if m.of != Of::Crossing && m.side.judged != Judged::Inside {
            findings.push(format!("{name} ({}) {:?}", m.of.code(), m.side.judged));
        }
    }
    let line = format!(
        "{took:?} a call (this build; reported, not held), {work:?}; {} nodes, level 0 of {} triangles: {counts:?}; the worst error along a ray {:.6e} m at {} ([{:.6e}, {:.6e}]); the widest distance interval {:.6e} m at {}; the farthest node {:.6e} m at {}, the farthest crossing {:.6e} m at {}; points and asked points not inside: {findings:?}\n",
        nodes.nodes.len(),
        level.indices.len() / 3,
        worst_along.0,
        worst_along.1,
        worst_along.2[0],
        worst_along.2[1],
        widest.0,
        widest.1,
        farthest.0,
        farthest.1,
        farthest_crossing.0,
        farthest_crossing.1,
    );
    if let Some(path) = std::env::var_os("SPECULA_MESH_AT_REPORT") {
        std::fs::write(path, &line).unwrap();
    }
    assert!(nodes.nodes.iter().all(|p| !matches!(p.got, Got::Surface(_)) || p.mesh.as_ref().is_some_and(|m| m.of == Of::Crossing)), "{line}");
    assert!(nodes.nodes.iter().all(|p| p.mesh.is_some() == matches!(p.got, Got::Surface(_) | Got::Point(_) | Got::NotPlaced(Why::InNumbersOnly { .. } | Why::NotRead { .. }))), "{line}");
    let pinned: BTreeMap<String, usize> = PINNED_MAN.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
    assert_eq!(counts, pinned, "{line}");
}

/// The median man's nodes at his level 0 by what each came to (2026-12-11, m6-mesh-at, as the
/// code reads him: 467 nodes, 21,112 triangles; two nodes not placed for want of a pair).
const PINNED_MAN: [(&str, usize); 6] = [("asked inside", 39), ("asked outside", 99), ("crossing hit, origin inside", 261), ("none: no_pair", 2), ("point inside", 62), ("point outside", 4)];
