use super::cases::{body, capsule, ray, round_bone};
use super::*;
use specula_corpus::{Body, Sex};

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

/// Places three rays on the capsule and lists every placed point off its ray, or outside its own
/// interval along it, and every node not placed.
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
    place_by(&|q| f.value(q), &f, &s, &node, &[1.0e-3], MAX_NODE_EVALUATIONS, Some(0.1504)).0
}

#[test]
fn a_crossing_before_the_inner_point_is_not_placed() {
    match past_the_gap() {
        Got::NotPlaced(why) => assert!(why.contains("a crossing before the inner point"), "{why}"),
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
fn another_part_s_surface_is_not_placed_and_any_part_s_is() {
    let (f, s) = overlap();
    let own = ray("a", 0.5, [0.0; 2], [0.0, 1.0, 0.0]);
    match place(&f, &s, &own, &[1.0e-3]).0 {
        Got::NotPlaced(why) => assert!(why.contains("another's surface") && why.contains("'b'"), "{why}"),
        other => panic!("another's surface placed as a's own: {other:?}"),
    }
    let any = Node { target: Target::Any, ..own };
    match place(&f, &s, &any, &[1.0e-3]).0 {
        Got::Surface(x) => assert!(x.lo <= 0.13 && 0.13 <= x.hi, "[{}, {}]", x.lo, x.hi),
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
    for (node, words) in [
        (ray("nothing", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), "no bone"),
        (ray("capsule", 0.5, [0.0; 2], [0.0; 3]), "not a direction"),
        (ray("capsule", f64::NAN, [0.0; 2], [0.0, 1.0, 0.0]), "finite"),
        (ray("capsule", 0.5, [0.2, 0.0], [0.0, 1.0, 0.0]), "origin is not certified inside"),
    ] {
        match place(&f, &s, &node, &[1.0e-3]).0 {
            Got::NotPlaced(why) => assert!(why.contains(words), "{why}"),
            other => panic!("{other:?}"),
        }
    }
    assert!(matches!(place(&f, &s, &ray("capsule", 0.5, [0.0; 2], [0.0, 1.0, 0.0]), &[1.0]).0, Got::NotPlaced(_)));
    assert!(place_all(&f, &s, &[], &[]).is_err());
}

/// What a person's nodes came to: counts by kind, the reasons not placed (by their first words),
/// the widest half width, the twins that disagree, and the largest station's miss of its asked
/// distance.
struct Summary {
    placed: BTreeMap<&'static str, usize>,
    not_placed: BTreeMap<String, Vec<String>>,
    /// The first full reason of each kind of refusal.
    example: BTreeMap<String, String>,
    widest: (f64, String),
    twins_apart: Vec<String>,
    most_off_asked: (f64, String),
}

use std::collections::BTreeMap;

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Joint => "joint",
        Kind::Station => "station",
        Kind::Place => "place",
        Kind::Landmark => "landmark",
    }
}

fn summarise(n: &Nodes) -> Summary {
    let mut sm = Summary { placed: BTreeMap::new(), not_placed: BTreeMap::new(), example: BTreeMap::new(), widest: (0.0, String::new()), twins_apart: Vec::new(), most_off_asked: (0.0, String::new()) };
    let by_name: BTreeMap<&str, &Placed> = n.nodes.iter().map(|p| (p.node.name.as_str(), p)).collect();
    for p in &n.nodes {
        match &p.got {
            Got::NotPlaced(why) => {
                let head: String = why.split([':', '(']).next().unwrap_or(why).trim().to_owned();
                sm.example.entry(head.clone()).or_insert_with(|| format!("{}: {why}", p.node.name));
                sm.not_placed.entry(head).or_default().push(p.node.name.clone());
            }
            got => {
                *sm.placed.entry(kind_word(p.node.kind)).or_default() += 1;
                if let Got::Surface(x) = got {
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
                    if let Twin::Of(l) = &p.node.twin {
                        if let Some(Got::Surface(y)) = by_name.get(l.as_str()).map(|q| &q.got) {
                            if x.lo > y.hi + 1.0e-6 || y.lo > x.hi + 1.0e-6 {
                                sm.twins_apart.push(format!("{} [{}, {}] against {l} [{}, {}]", p.node.name, x.lo, x.hi, y.lo, y.hi));
                            }
                        }
                    }
                }
            }
        }
    }
    sm
}

/// The median man's and woman's nodes: every joint placed, the face placed, most of the stations'
/// rays placed, no interval wider than the widest band's half and its rounding, the twins agreeing
/// with their `_l` nodes. With `SPECULA_VINCULUM_REPORT` naming a file, the counts are written there.
#[test]
fn the_median_man_s_and_woman_s_nodes() {
    let mut report = String::new();
    for sex in [Sex::Male, Sex::Female] {
        let man = Homo::new(&Body::typical(sex), &homo::SHAPING);
        let nodes = of_homo(&man, &BANDS).unwrap_or_else(|e| panic!("{}", e.why()));
        let sm = summarise(&nodes);
        let count = |k: Kind| nodes.nodes.iter().filter(|p| p.node.kind == k).count();
        let line = format!(
            "{sex:?}: {} nodes ({} left out), {} readings; placed {:?}; not placed {:?}; widest half width {:.3e} m at {}; station most off its asked distance {:.4} m at {}; twins apart {:?}; frame joints at no bone end {:?}; examples {:?}\n",
            nodes.nodes.len(),
            nodes.left_out,
            nodes.evaluations,
            sm.placed,
            sm.not_placed,
            sm.widest.0,
            sm.widest.1,
            sm.most_off_asked.0,
            sm.most_off_asked.1,
            sm.twins_apart,
            nodes.unplaced_landmarks,
            sm.example
        );
        report.push_str(&line);
        assert_eq!(sm.placed.get("joint").copied().unwrap_or(0), count(Kind::Joint), "{line}");
        assert_eq!(sm.placed.get("landmark").copied().unwrap_or(0), count(Kind::Landmark), "{line}");
        assert!(nodes.nodes.iter().any(|p| p.node.name == "head.face" && matches!(p.got, Got::Surface(_))), "{line}");
        assert!(2 * sm.placed.get("station").copied().unwrap_or(0) > count(Kind::Station), "{line}");
        assert!(sm.widest.0 <= BANDS[BANDS.len() - 1] / 2.0 + 1.0e-6, "{line}");
        assert!(sm.twins_apart.is_empty(), "{line}");
        assert!(nodes.nodes.iter().all(|p| p.mesh.is_none()), "{line}");
    }
    if let Some(path) = std::env::var_os("SPECULA_VINCULUM_REPORT") {
        std::fs::write(path, &report).unwrap();
    }
}
