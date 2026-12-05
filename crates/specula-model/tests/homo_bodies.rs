//! A person made from a measured body (`homo`, docs/design/FABRICA.md, "The base surface from
//! the measured body"): built through a recipe by its numbers, one closed surface, and measured
//! as a tape and calipers measure a person (the old figure's own measuring) against the
//! dimensions `Homo::marks` names: stature, bideltoid, chest, waist and hip breadths and depths,
//! chest, waist, hip, thigh, lower thigh, calf, ankle, biceps, forearm, wrist, neck and head
//! girths, head breadth and length, crotch height, and the arm to the fingertip. Measured inputs
//! not measured on the mesh: hand breadth and girth, heel and foot breadth, ball of foot length,
//! the malleoli's breadth, acromial height and knee height (they place or size stations, and no
//! mark reads them yet). Across the survey's statures and at its limits; refused outside it; the
//! same bytes in debug and release.

#![allow(clippy::disallowed_methods, reason = "a test harness: the build times printed are measurements outside every result")]

use std::collections::BTreeMap;

use specula_corpus::{ansur, Body, Sex};
use specula_model::homo::{self, Homo, Measured, Surface};
use specula_model::{build, caro, BuildParams, ErrorCode, Model, RecipeError, Style};

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// How heavy a body is asked for: by its build (standard errors from the usual weight for its
/// stature) or by its weight in kilograms.
#[derive(Clone, Copy, Debug)]
enum Mass {
    Build(f64),
    Weight(f64),
}

/// The recipe of a person by its numbers, with no levels of detail.
fn recipe(sex: Sex, stature: f64, mass: Mass, traits: &[(&str, f64)], arms: Option<f64>) -> String {
    let traits: Vec<String> = traits.iter().map(|(n, v)| format!("\"{n}\": {v}")).collect();
    let arms = arms.map_or(String::new(), |a| format!(", \"arms\": {a}"));
    let mass = match mass {
        Mass::Build(b) => format!("\"build\": {b}"),
        Mass::Weight(w) => format!("\"weight\": {w}"),
    };
    format!(
        r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {{ "op": "homo", "sex": "{}", "stature": {stature}, {mass}, "traits": {{ {} }}{arms} }} }} ] }}"#,
        sex.name(),
        traits.join(", ")
    )
}

fn make(text: &str) -> Result<Model, RecipeError> {
    let s = style();
    let lib = BTreeMap::new();
    build(text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) })
}

/// A body as the recipe reads it (its numbers in single precision, as a recipe's are).
fn body_of(sex: Sex, stature: f64, mass: Mass, traits: &[(&str, f64)]) -> Body {
    let narrow = |x: f64| f64::from(x as f32);
    let body = match mass {
        Mass::Build(b) => Body::with_build(sex, narrow(stature), narrow(b)),
        Mass::Weight(w) => Body::new(sex, narrow(stature), narrow(w)),
    };
    body.unwrap().with_traits(&traits.iter().map(|(n, v)| (*n, narrow(*v))).collect::<Vec<_>>()).unwrap()
}

/// One person built and measured: the measures, its triangles, its open edges, its pieces,
/// its hash and how long its build took (the hanging build is for the shoulders).
struct Built {
    measures: Vec<Measured>,
    triangles: usize,
    open: usize,
    hash: u64,
    notes: Vec<String>,
    seconds: f64,
}

fn person(sex: Sex, stature: f64, mass: Mass, traits: &[(&str, f64)]) -> Built {
    try_person(sex, stature, mass, traits).unwrap_or_else(|er| panic!("{} {stature} {mass:?} {traits:?}: {er}", sex.name()))
}

/// [`person`], or the recipe's refusal of it (posed or with its arms hanging).
fn try_person(sex: Sex, stature: f64, mass: Mass, traits: &[(&str, f64)]) -> Result<Built, RecipeError> {
    let start = std::time::Instant::now();
    let m = make(&recipe(sex, stature, mass, traits, None))?;
    let seconds = start.elapsed().as_secs_f64();
    let hanging = make(&recipe(sex, stature, mass, traits, Some(0.0)))?;
    let l = &m.lods[0];
    l.validate().unwrap();
    let body = body_of(sex, stature, mass, traits);
    let homo = Homo::new(&body, &homo::SHAPING);
    let posed = Surface::new(&l.positions, &l.indices);
    let down = Surface::new(&hanging.lods[0].positions, &hanging.lods[0].indices);
    let measures = homo::measure(&homo.marks(), &posed, Some(&down));
    Ok(Built { measures, triangles: l.indices.len() / 3, open: l.open_edge_count(), hash: l.content_hash(), notes: m.notes.clone(), seconds })
}

/// The table of one person's measures, as the design page has it.
fn table(measures: &[Measured]) -> Vec<String> {
    measures
        .iter()
        .map(|r| format!("| {} | {} | {:.1} | {:.1} | {:+.1}% | {:+.1}% to {:+.1}% |", r.mark.what, r.mark.dimension, r.mark.want * 100.0, r.got * 100.0, r.off() * 100.0, r.mark.tolerance.0 * 100.0, r.mark.tolerance.1 * 100.0))
        .collect()
}

fn failures(name: &str, measures: &[Measured]) -> Vec<String> {
    measures.iter().filter(|r| !r.holds()).map(|r| format!("{name}: {} is {:.2} cm on the mesh and {:.2} cm on the body ({:+.2}%)", r.mark.what, r.got * 100.0, r.mark.want * 100.0, r.off() * 100.0)).collect()
}

/// The four named bodies: the median man and woman (the survey's mean stature and weight, at
/// which every dimension is its mean), and the 5th-percentile woman and the 95th-percentile man
/// in stature, each at the usual weight for it.
fn named() -> Vec<(&'static str, Sex, f64, f64)> {
    let typical = |sex: Sex| Body::typical(sex).stature();
    let row = |sex: Sex| ansur::row(sex, "stature").unwrap();
    vec![
        ("median man", Sex::Male, typical(Sex::Male), 0.0),
        ("median woman", Sex::Female, typical(Sex::Female), 0.0),
        ("5th-percentile woman", Sex::Female, row(Sex::Female).p5 / 1000.0, 0.0),
        ("95th-percentile man", Sex::Male, row(Sex::Male).p95 / 1000.0, 0.0),
    ]
}

/// What a build outside the range its measures are held over says (`homo::limits_note`).
const OUTSIDE: &str = "outside the range its measures are held over";

/// The design page whose table of measures the median man and woman are held to.
const PAGE: &str = include_str!("../../../docs/design/FABRICA.md");

/// The median man's and woman's mesh, in debug and in release (moved on 2026-12-06 by the
/// pelvis and the thighs, derived: FABRICA.md, the trunk under the waist and the thighs' sections).
const HASHES: [u64; 2] = [0xe8de_2d68_8aae_bfc0, 0xdbfc_f097_ba16_f3c0];

/// The four named bodies build into one closed surface each and measure what their bodies do,
/// each measure within its tolerance; the median man's and woman's measures are the design
/// page's table, and their bytes its pins.
#[test]
fn the_named_bodies_measure_what_their_bodies_do() {
    let mut bad = Vec::new();
    let mut hashes = [0u64; 2];
    let mut printed = String::new();
    for (i, (name, sex, stature, build)) in named().into_iter().enumerate() {
        let b = person(sex, stature, Mass::Build(build), &[]);
        assert_eq!(b.open, 0, "{name}: open edges");
        assert!(homo::held(&body_of(sex, stature, Mass::Build(build), &[])) && !b.notes.iter().any(|n| n.contains(OUTSIDE)), "{name}: {:?}", b.notes);
        let rows = table(&b.measures);
        printed += &format!("{name}: {} triangles, built in {:.2} s\n{}\n", b.triangles, b.seconds, rows.join("\n"));
        bad.extend(failures(name, &b.measures));
        if i < 2 {
            hashes[i] = b.hash;
            for row in &rows {
                if !PAGE.contains(row.as_str()) {
                    bad.push(format!("{name}: the page has not the row {row}"));
                }
            }
        }
    }
    println!("{printed}hashes: {hashes:#x?}");
    assert!(bad.is_empty(), "{}\n\n{printed}", bad.join("\n"));
    assert_eq!(hashes, HASHES, "the median man's and woman's bytes changed");
}

/// A body a test draws: its name, sex, stature, mass and traits.
type Drawn = (String, Sex, f64, Mass, Vec<(&'static str, f64)>);

/// The forty bodies' draw (no randomness that could differ between runs): statures spread over
/// each sex's range, builds from light to heavy, and a trait at an extreme on every fifth. A body
/// the corpus refuses, lighter than anyone of its stature measured, is drawn again half a spread
/// heavier until it is one, and the draw says so (the second value).
fn forty() -> (Vec<Drawn>, String) {
    let traits = ["legs", "shoulders", "hips", "waist", "chest", "thighs", "arms", "neck"];
    let mut printed = String::new();
    let mut out = Vec::new();
    for k in 0..40 {
        let sex = Sex::BOTH[k % 2];
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        let i = k / 2;
        let stature = short + 0.005 + (tall - short - 0.01) * ((i * 7) % 20) as f64 / 19.0;
        let mut build = -1.8 + 4.0 * ((i * 11) % 20) as f64 / 19.0;
        let set: Vec<(&str, f64)> = if i % 5 == 4 { vec![(traits[(i / 5) % traits.len()], if i % 2 == 0 { 3.0 } else { -3.0 })] } else { Vec::new() };
        while Body::with_build(sex, stature, build).and_then(|b| b.with_traits(&set)).is_err() {
            printed += &format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}: refused by the corpus, drawn half a spread heavier\n", sex.name());
            build += 0.5;
            assert!(build < 3.0, "{k}: no build of {stature} m is a body");
        }
        out.push((format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}", sex.name()), sex, stature, Mass::Build(build), set));
    }
    (out, printed)
}

/// Forty bodies across the survey's range, of both sexes, short to tall, light to heavy, some
/// with a trait at three spreads either way: every one builds closed and measures its body.
#[test]
fn forty_bodies_across_the_range_measure_their_bodies() {
    let mut bad = Vec::new();
    let mut worst: (f32, String) = (0.0, String::new());
    let mut by_mark = BTreeMap::<&str, (f32, f32)>::new();
    let (drawn, mut printed) = forty();
    let mut built = 0;
    for (name, sex, stature, mass, set) in drawn {
        built += 1;
        let b = person(sex, stature, mass, &set);
        if b.open != 0 {
            bad.push(format!("{name}: {} open edges", b.open));
        }
        if !homo::held(&body_of(sex, stature, mass, &set)) || b.notes.iter().any(|n| n.contains(OUTSIDE)) {
            bad.push(format!("{name}: outside the held range, or said so: {:?}", b.notes));
        }
        for r in &b.measures {
            if r.off().abs() > worst.0 && r.mark.what != "chest girth" {
                worst = (r.off().abs(), format!("{name}: {}", r.mark.what));
            }
        }
        for r in &b.measures {
            let span = by_mark.entry(r.mark.what).or_insert((f32::MAX, f32::MIN));
            *span = (span.0.min(r.off()), span.1.max(r.off()));
        }
        printed += &format!("{name}: {} triangles, {:.2} s\n", b.triangles, b.seconds);
        bad.extend(failures(&name, &b.measures));
    }
    let spans: Vec<String> = by_mark.iter().map(|(what, (lo, hi))| format!("  {what}: {:+.2}% to {:+.2}%", lo * 100.0, hi * 100.0)).collect();
    println!("{printed}worst (but the chest's girth): {:+.2}% at {}
over the forty, each measure's least and greatest share off:
{}", worst.0 * 100.0, worst.1, spans.join("
"));
    assert_eq!(built, 40, "{printed}");
    assert!(bad.is_empty(), "{}\n\n{printed}", bad.join("\n"));
}

/// The bodies at the corpus's limits (`homo::LIMIT_BODIES`; review 2 of the person, the last two
/// from review 3): each sex at its shortest and tallest stature (half a millimetre inside) and
/// its lightest and heaviest weight for that stature (a fifth of a percent inside: the body mass
/// indices of the lightest and the heaviest person measured), two median men with several traits
/// at their limits at once, and the tallest lightest man and woman with `shoulders` +3 and
/// `biceps` -3. Each builds at the shape's own defaults into one closed surface and measures its
/// body as the forty do, but for the measures `homo::OUT_AT_THE_LIMITS` names: a named measure
/// must read what it is listed at (within a tenth of a point), so it cannot grow worse unseen,
/// and one that comes within its tolerance must leave the list. Each lies outside the range the
/// measures are held over, and its answer says so.
#[test]
fn bodies_at_the_corpus_limits_measure_their_bodies() {
    let mut bad = Vec::new();
    let mut matched = [0usize; homo::OUT_AT_THE_LIMITS.len()];
    let mut printed = String::new();
    for l in &homo::LIMIT_BODIES {
        let (name, stature) = (l.name, l.stature());
        let mass = l.weight().map_or(Mass::Build(0.0), Mass::Weight);
        if let homo::At::Corner { tall, heavy } = l.at {
            let asked = format!("{} {} {stature:.3} m {} {:.1} kg", l.sex.name(), if tall { "tallest" } else { "shortest" }, if heavy { "heaviest" } else { "lightest" }, l.weight().unwrap_or(0.0));
            assert!(l.traits.is_empty() == (asked == name), "{name}: asked as {asked}");
        }
        let body = l.body().unwrap_or_else(|er| panic!("{name}: {er}"));
        let b = match try_person(l.sex, stature, mass, l.traits) {
            Ok(b) => b,
            Err(er) => {
                printed += &format!("{name}: refused: {er}
");
                bad.push(format!("{name}: refused at the shape's defaults: {er}"));
                continue;
            }
        };
        if b.open != 0 {
            bad.push(format!("{name}: {} open edges", b.open));
        }
        // (Outside the held range, and its answer says so, bounded.)
        let said: Vec<&String> = b.notes.iter().filter(|n| n.contains(OUTSIDE)).collect();
        if homo::held(&body) || said.len() != 1 || said[0].len() > homo::MAX_LIMITS_NOTE + 32 || !said[0].contains("FABRICA.md") {
            bad.push(format!("{name}: held {}, its answer's notes {:?}", homo::held(&body), b.notes));
        }
        let worst = b.measures.iter().filter(|r| r.mark.what != "chest girth").max_by(|x, y| x.off().abs().total_cmp(&y.off().abs())).map_or(String::new(), |r| format!("{} {:+.2}%", r.mark.what, r.off() * 100.0));
        printed += &format!("{name}: {} triangles, {:.2} s; worst (but the chest's girth) {worst}
", b.triangles, b.seconds);
        for r in &b.measures {
            let listed = homo::OUT_AT_THE_LIMITS.iter().position(|o| o.body == name && o.measure == r.mark.what);
            if let Some(k) = listed {
                matched[k] += 1;
            }
            match listed.map(|k| &homo::OUT_AT_THE_LIMITS[k]) {
                Some(o) if r.holds() => bad.push(format!("{name}: {} now holds ({:+.2}%; listed at {:+.2}%, {}): take it off the list", r.mark.what, r.off() * 100.0, o.off * 100.0, o.why)),
                Some(o) if (r.off() - o.off).abs() > 0.001 => bad.push(format!("{name}: {} reads {:+.2}%, listed at {:+.2}%", r.mark.what, r.off() * 100.0, o.off * 100.0)),
                Some(_) => {}
                None => bad.extend(failures(name, std::slice::from_ref(r))),
            }
        }
    }
    // (Every listed measure was read off its body once: a mark renamed or dropped fails here.)
    for (o, seen) in homo::OUT_AT_THE_LIMITS.iter().zip(matched) {
        assert!(homo::LIMIT_BODIES.iter().any(|l| l.name == o.body), "{} ({}) is no body of the test", o.body, o.measure);
        if seen != 1 {
            bad.push(format!("{}: {} is listed and was read {seen} times", o.body, o.measure));
        }
    }
    println!("{printed}");
    assert!(bad.is_empty(), "{}

{printed}", bad.join("
"));
}

/// The closed outlines a level plane at `y` cuts from a closed mesh (its vertices shared by
/// place): each crossing edge is a point, each crossing triangle joins two, and on a closed
/// surface every point has two neighbours, so the points fall into loops. A vertex on the plane
/// counts as above it. Each loop's middle across the body (X), or an error if a point does not
/// have two neighbours.
fn outlines_at(s: &Surface, y: f32) -> Result<Vec<f32>, String> {
    let above = |v: u32| s.positions[v as usize][1] >= y;
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    let mut next = BTreeMap::<(u32, u32), Vec<(u32, u32)>>::new();
    for t in &s.tris {
        let crossing: Vec<(u32, u32)> = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].into_iter().filter(|&(a, b)| above(a) != above(b)).map(|(a, b)| key(a, b)).collect();
        if let [p, q] = crossing[..] {
            next.entry(p).or_default().push(q);
            next.entry(q).or_default().push(p);
        }
    }
    let x_at = |(a, b): (u32, u32)| {
        let (pa, pb) = (s.positions[a as usize], s.positions[b as usize]);
        pa[0] + (pb[0] - pa[0]) * (y - pa[1]) / (pb[1] - pa[1])
    };
    if let Some((p, n)) = next.iter().find(|(_, n)| n.len() != 2) {
        return Err(format!("the cut at {y:.4} m is not closed: the edge {p:?} has {} neighbours", n.len()));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut middles = Vec::new();
    for &start in next.keys() {
        if !seen.insert(start) {
            continue;
        }
        let (mut at, mut sum, mut count) = (start, x_at(start), 1.0f32);
        while let Some(&n) = next[&at].iter().find(|n| !seen.contains(*n)) {
            seen.insert(n);
            sum += x_at(n);
            count += 1.0;
            at = n;
        }
        middles.push(sum / count);
    }
    Ok(middles)
}

/// Two thighs never one piece (FABRICA.md, "The pelvis and the thighs, derived"): every body at
/// the corpus's limits and each of the forty, cut level halfway between the measured crotch and
/// the knee's middle and 3 cm under the measured crotch, has exactly two closed outlines of legs,
/// one each side of the middle line, and its crotch reads within its tolerance. An outline is a
/// leg's when its middle lies within half the hip breadth of the middle line; one farther out is
/// a hand or an arm, counted apart.
#[test]
fn the_thighs_are_two_outlines_under_the_crotch() {
    let mut bodies: Vec<Drawn> = homo::LIMIT_BODIES.iter().map(|l| (l.name.to_string(), l.sex, l.stature(), l.weight().map_or(Mass::Build(0.0), Mass::Weight), l.traits.to_vec())).collect();
    bodies.extend(forty().0);
    let mut bad = Vec::new();
    let mut hands = 0;
    for (name, sex, stature, mass, set) in &bodies {
        let m = make(&recipe(*sex, *stature, *mass, set, None)).unwrap_or_else(|er| panic!("{name}: {er}"));
        let body = body_of(*sex, *stature, *mass, set);
        let homo = Homo::new(&body, &homo::SHAPING);
        let posed = Surface::new(&m.lods[0].positions, &m.lods[0].indices);
        let h = |dim: &str| (body.dimension(dim).unwrap() / 1000.0 - homo.drop) as f32;
        let (crotch, knee, half_hips) = (h("crotch_height"), h("knee_height_midpatella"), (body.dimension("hip_breadth").unwrap() / 2000.0) as f32);
        for (at, y) in [("halfway to the knee", (crotch + knee) / 2.0), ("3 cm under the crotch", crotch - 0.03)] {
            match outlines_at(&posed, y) {
                Err(er) => bad.push(format!("{name}: {at}: {er}")),
                Ok(middles) => {
                    let legs: Vec<f32> = middles.iter().copied().filter(|x| x.abs() < half_hips).collect();
                    hands += middles.len() - legs.len();
                    if !(legs.len() == 2 && legs.iter().any(|x| *x < 0.0) && legs.iter().any(|x| *x > 0.0)) {
                        bad.push(format!("{name}: {at} ({y:.4} m; crotch {crotch:.4} m): {} outlines of legs, their middles {legs:?} m off the middle line", legs.len()));
                    }
                }
            }
        }
        let marks: Vec<_> = homo.marks().into_iter().filter(|k| k.dimension == "crotch_height").collect();
        assert_eq!(marks.len(), 1, "{name}: the crotch's mark");
        bad.extend(failures(name, &homo::measure(&marks, &posed, None)));
    }
    assert_eq!(bodies.len(), homo::LIMIT_BODIES.len() + 40);
    assert!(bad.is_empty(), "{} findings over {} bodies' cuts and crotches ({hands} outlines of hands or arms left out):\n{}", bad.len(), bodies.len(), bad.join("\n"));
}


/// The sections the shape gives a body the corpus accepts, each against what the field accepts
/// (`caro::SIZE`, and stations in order along their bone): the bodies swept and what is wrong.
/// `statures` and `weights` are how many of each, from limit to limit (half a millimetre and a
/// fifth of a percent inside), and `sets` the traits each is asked with.
fn sweep(statures: usize, weights: usize, sets: &[Vec<(&'static str, f64)>]) -> (usize, Vec<String>) {
    let narrow = |x: f64| f64::from(x as f32);
    let fits = |x: f64| x >= f64::from(caro::SIZE.0) && x <= f64::from(caro::SIZE.1);
    let (mut swept, mut bad) = (0, Vec::new());
    for sex in Sex::BOTH {
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        for i in 0..statures {
            let stature = narrow(short + 0.0005 + (tall - short - 0.001) * i as f64 / (statures - 1) as f64);
            let [lo, hi] = Body::weights(sex, stature);
            for j in 0..weights {
                let weight = narrow(lo * 1.002 + (hi * 0.998 - lo * 1.002) * j as f64 / (weights - 1) as f64);
                for set in sets {
                    let Ok(body) = Body::new(sex, stature, weight).and_then(|b| b.with_traits(set)) else { continue };
                    swept += 1;
                    for bone in &Homo::new(&body, &homo::SHAPING).bones {
                        let mut last = f64::MIN;
                        for s in &bone.stations {
                            let back = s.form.back.unwrap_or(s.half[1]);
                            if !(s.t > last && fits(s.half[0]) && fits(s.half[1]) && fits(back)) {
                                bad.push(format!("{} {stature:.4} m {weight:.2} kg {set:?}: {} {} at {:.4}, half {:?}, back {back:.5}", sex.name(), bone.name, s.what, s.t, s.half));
                            }
                            last = s.t;
                        }
                    }
                }
            }
        }
    }
    (swept, bad)
}

/// `shoulders`, `biceps` and `chest` at −3, 0 and +3 each, every one of the 27 (review 3 of the
/// person's probe: the least reach of the deltoids past the acromions is among them).
fn shoulder_sets() -> Vec<Vec<(&'static str, f64)>> {
    const AT: [f64; 3] = [-3.0, 0.0, 3.0];
    AT.into_iter().flat_map(|sh| AT.into_iter().flat_map(move |bi| AT.into_iter().map(move |ch| vec![("shoulders", sh), ("biceps", bi), ("chest", ch)]))).collect()
}

/// No body the corpus accepts at its four corners of stature and weight, with the shoulders,
/// biceps and chest at their limits alone and together, is given a section the field refuses
/// (review 3 of the person: deltoids narrower than the acromions gave the shoulder a depth of
/// nothing). About three seconds: each body's shape takes some 45 ms to make.
#[test]
fn the_shoulders_at_their_limits_give_sections_the_field_takes() {
    let sets: Vec<_> = shoulder_sets().into_iter().filter(|s| s.iter().all(|(_, v)| *v != 0.0)).collect();
    let (swept, bad) = sweep(2, 2, &sets);
    assert!(swept >= 40, "{swept} bodies swept");
    assert!(bad.is_empty(), "{} of {swept}:\n{}", bad.len(), bad.join("\n"));
}

/// The same over the corpus's range: three statures and three weights a sex, every trait alone
/// at ±3 and the 27 of [`shoulder_sets`]: about 990 bodies, 45 s (run with the ignored tests).
#[test]
#[ignore = "about 45 s; run with --include-ignored"]
fn every_trait_at_its_limits_gives_sections_the_field_takes() {
    let mut sets: Vec<Vec<(&'static str, f64)>> = ansur::traits().iter().flat_map(|(name, _)| [vec![(*name, -3.0)], vec![(*name, 3.0)]]).collect();
    sets.extend(shoulder_sets());
    let (swept, bad) = sweep(3, 3, &sets);
    println!("{swept} bodies swept, {} given a section the field refuses", bad.len());
    assert!(swept >= 900, "{swept} bodies swept");
    assert!(bad.is_empty(), "{} of {swept}:\n{}", bad.len(), bad.join("\n"));
}

/// A body outside the survey is refused by the corpus through the recipe, with the number and
/// the limit it broke, at the field's path.
#[test]
fn a_body_outside_the_survey_is_refused_by_its_number() {
    let er = make(&recipe(Sex::Female, 2.1, Mass::Build(0.0), &[], None)).expect_err("a woman of 2.1 m is refused");
    assert_eq!(er.code, ErrorCode::OutOfRange, "{er}");
    assert!(er.path.ends_with("shape.stature"), "{}", er.path);
    let tallest = ansur::statures(Sex::Female)[1] / 1000.0;
    assert_eq!((er.measured, er.limit.map(|l| (l - tallest).abs() < 1e-9)), (Some(2.1f64 as f32 as f64), Some(true)), "{er}");
    let er = make(&recipe(Sex::Male, 1.75, Mass::Build(0.0), &[("legs", 4.0)], None)).expect_err("a trait four spreads out is refused");
    assert_eq!(er.code, ErrorCode::OutOfRange, "{er}");
    assert!(er.path.ends_with("traits.legs"), "{}", er.path);
}

/// The bodies whose grids are lowered, pinned in debug and in release (review 3 of the person:
/// their grids found from counted work): the median man with `smooth` 0.2, whose estimate is the
/// half grid itself (two meshings), and the tallest heaviest woman with `smooth` 0.1, whose
/// estimate is confirmed on a grid between (three meshings). At the shape's defaults no body at
/// the corpus's limits needs lowering since the pelvis slice (the tallest heaviest woman builds at
/// 128 in one meshing); these keep the path held.
const LOWERED: [(&str, f64, f64, u64); 2] = [("the median man with smooth 0.2", 64.0, 2.0, 0x7427_89c5_aa46_db43), ("the tallest heaviest woman with smooth 0.1", 88.0, 3.0, 0xd1f9_5be9_9cdd_15b2)];

/// Every body the corpus accepts builds at the shape's own defaults (review 2 of the person):
/// each body at the corpus's limits is closed, on a grid between the least and the most; one
/// meshed once is on its stature's grid with no search; one whose first grid needs more work than
/// a build may spend is lowered from it, its grid found from counted work in at most three
/// meshings (review 3), every one charged, and the answer says the grid first tried. A
/// resolution the recipe gives is kept, and refused for work with what the count says fits,
/// meshed no further than the count needs.
#[test]
fn every_body_builds_at_the_shapes_defaults() {
    let stat = |m: &Model, key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
    let lowered = |name: &str, m: &Model| {
        let (res, meshings, from, search) = (stat(m, "resolution"), stat(m, "meshings"), stat(m, "resolution_from"), stat(m, "search_work"));
        assert!(res < f64::from(homo::RESOLUTION) && res >= f64::from(homo::LEAST_RESOLUTION), "{name}: resolution {res}");
        assert!((2.0..=3.0).contains(&meshings), "{name}: {meshings} meshings");
        assert_eq!(from, f64::from(homo::RESOLUTION), "{name}: the grid first tried");
        // (The first try alone needed more than the build may spend: charged to the search.)
        assert!(search > specula_model::MAX_BUILD_WORK as f64 && search <= specula_model::MAX_PERSON_SEARCH_WORK as f64, "{name}: search {search}");
        (res, meshings)
    };
    for l in &homo::LIMIT_BODIES {
        let m = make(&recipe(l.sex, l.stature(), l.weight().map_or(Mass::Build(0.0), Mass::Weight), l.traits, None)).unwrap_or_else(|er| panic!("{}: {er}", l.name));
        assert_eq!(m.lods[0].open_edge_count(), 0, "{}", l.name);
        let res = stat(&m, "resolution");
        assert!(res >= f64::from(homo::LEAST_RESOLUTION) && res <= f64::from(homo::RESOLUTION), "{}: resolution {res}", l.name);
        if stat(&m, "resolution_from") < 0.0 {
            // (Meshed once, on its stature's grid: no `resolution_from`, and nothing searched.)
            assert_eq!(res, f64::from(homo::resolution_for(&l.body().unwrap())), "{}: its stature's grid", l.name);
            assert_eq!((stat(&m, "meshings"), stat(&m, "search_work")), (1.0, 0.0), "{}", l.name);
        } else {
            lowered(l.name, &m);
        }
    }
    let wrap = |shape: String| format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let man = wrap(r#"{ "op": "homo", "sex": "male", "smooth": 0.2 }"#.to_string());
    let tall = homo::LIMIT_BODIES[3];
    assert_eq!(tall.name, "female tallest 1.829 m heaviest 136.1 kg");
    let woman = wrap(format!(r#"{{ "op": "homo", "sex": "female", "stature": {}, "weight": {}, "smooth": 0.1 }}"#, tall.stature(), tall.weight().unwrap()));
    let mut got = Vec::new();
    for (name, text) in [(LOWERED[0].0, &man), (LOWERED[1].0, &woman)] {
        let m = make(text).unwrap_or_else(|er| panic!("{name}: {er}"));
        assert_eq!(m.lods[0].open_edge_count(), 0, "{name}");
        let (res, meshings) = lowered(name, &m);
        got.push((name, res, meshings, m.lods[0].content_hash()));
    }
    assert_eq!(got, LOWERED, "the lowered bodies' resolutions, meshings and bytes changed");
    let fits = LOWERED[0].1;
    let given = wrap(r#"{ "op": "homo", "sex": "male", "smooth": 0.2, "resolution": 128 }"#.to_string());
    let er = make(&given).expect_err("a resolution the recipe gives is kept");
    assert_eq!(er.code, ErrorCode::Limit, "{er}");
    assert!(er.message.contains(&format!("resolution {fits} fits")), "{er}");
}
