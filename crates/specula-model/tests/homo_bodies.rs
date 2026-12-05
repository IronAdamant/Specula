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
    Ok(Built { measures, triangles: l.indices.len() / 3, open: l.open_edge_count(), hash: l.content_hash(), seconds })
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

/// The design page whose table of measures the median man and woman are held to.
const PAGE: &str = include_str!("../../../docs/design/FABRICA.md");

/// The median man's and woman's mesh, in debug and in release (moved on 2026-12-05 by
/// DISTANCE_FIELDS.md 7.13 alone: with `caro::LOCAL_FROM` infinite the pins before it held).
const HASHES: [u64; 2] = [0x6d2f_9e1d_542a_0083, 0x9dba_fae7_0b4b_ea59];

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

/// Forty bodies across the survey's range, of both sexes, short to tall, light to heavy, some
/// with a trait at three spreads either way: every one builds closed and measures its body.
#[test]
fn forty_bodies_across_the_range_measure_their_bodies() {
    // A fixed draw (no randomness that could differ between runs): statures spread over each
    // sex's range, builds from light to heavy, and a trait at an extreme on every fifth.
    let traits = ["legs", "shoulders", "hips", "waist", "chest", "thighs", "arms", "neck"];
    let mut bad = Vec::new();
    let mut worst: (f32, String) = (0.0, String::new());
    let mut by_mark = BTreeMap::<&str, (f32, f32)>::new();
    let mut printed = String::new();
    let mut built = 0;
    for k in 0..40 {
        let sex = Sex::BOTH[k % 2];
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        let i = k / 2;
        let stature = short + 0.005 + (tall - short - 0.01) * ((i * 7) % 20) as f64 / 19.0;
        let mut build = -1.8 + 4.0 * ((i * 11) % 20) as f64 / 19.0;
        let set: Vec<(&str, f64)> = if i % 5 == 4 { vec![(traits[(i / 5) % traits.len()], if i % 2 == 0 { 3.0 } else { -3.0 })] } else { Vec::new() };
        // (A body the corpus refuses, lighter than anyone of its stature measured, is drawn again
        // half a spread heavier until it is one, and the draw says so: forty are built.)
        while Body::with_build(sex, stature, build).and_then(|b| b.with_traits(&set)).is_err() {
            printed += &format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}: refused by the corpus, drawn half a spread heavier\n", sex.name());
            build += 0.5;
            assert!(build < 3.0, "{k}: no build of {stature} m is a body");
        }
        built += 1;
        let b = person(sex, stature, Mass::Build(build), &set);
        let name = format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}", sex.name());
        if b.open != 0 {
            bad.push(format!("{name}: {} open edges", b.open));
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

/// What the bodies at the corpus's limits read off their tolerances, named, each with what it
/// read (the share off) and why; not mended in this slice (FABRICA.md, "At the corpus's
/// limits"). A named measure must read what it is listed at (within a tenth of a point), so it
/// cannot grow worse unseen, and one that comes within its tolerance must leave the list.
const OUT_AT_THE_LIMITS: &[(&str, &str, f32, &str)] = &[
    ("female shortest 1.409 m heaviest 80.9 kg", "ankle girth", 0.1002, "the forty's ankle (7.3's 3g/2 charge), on the shortest shin"),
    ("female tallest 1.829 m lightest 54.8 kg", "shoulder breadth", 0.0651, "the arm as round as its biceps hangs under the acromion; the survey's deltoids reach 1 cm past it"),
    ("female tallest 1.829 m lightest 54.8 kg", "upper-arm girth", 0.0269, "the shoulder's section only as deep outside as the deltoids reach: the arm's field is weaker"),
    ("male tallest 1.993 m lightest 61.1 kg", "shoulder breadth", 0.0602, "the arm as round as its biceps hangs under the acromion; the survey's deltoids reach 1 cm past it"),
    ("male shortest 1.492 m heaviest 96.5 kg", "thigh girth", 0.5290, "the thighs are one piece 2.2 cm under the crotch, where the cut square to the thigh meets the middle line"),
    ("male shortest 1.492 m heaviest 96.5 kg", "leg length (crotch height)", -0.0327, "the thighs' tops cross the middle line 4.5 cm over the crotch, and the join holds them together under it"),
    ("male shortest 1.492 m heaviest 96.5 kg", "buttock depth", 0.0169, "swelled by the join"),
    ("male shortest 1.492 m heaviest 96.5 kg", "waist depth", 0.0252, "swelled by the join at the trunk's level joint"),
    ("male shortest 1.492 m heaviest 96.5 kg", "chest girth", -0.1744, "research A13: no outline of the survey's chest breadth and depth is as far round"),
    ("male tallest 1.993 m heaviest 172.2 kg", "chest girth", -0.1740, "research A13: no outline of the survey's chest breadth and depth is as far round"),
    ("median man, thighs +3 hips -3", "waist depth", 0.0215, "swelled by the join at the trunk's level joint"),
    ("median man, legs -3 arms +3 hands +3", "hip breadth", -0.0106, "the thighs' tops reach only 0.985 of the hips: on short legs the greatest is under the band"),
    ("female tallest lightest, shoulders +3 biceps -3", "shoulder breadth", 0.1017, "the corpus's deltoids are 0.9 cm narrower than its acromions (reach −0.43 cm); the shoulder's outer side is held to its floor and the arm hangs under the acromion"),
    ("female tallest lightest, shoulders +3 biceps -3", "upper-arm girth", 0.0819, "not traced: the thinnest biceps under the broadest shoulder, the shoulder's section swelling the arm by the join"),
    ("female tallest lightest, shoulders +3 biceps -3", "neck girth", 0.0294, "not traced: the broadest collar bones' join swells the neck's foot"),
    ("male tallest lightest, shoulders +3 biceps -3", "shoulder breadth", 0.0836, "the corpus's deltoids are 0.3 cm narrower than its acromions (reach −0.17 cm); the shoulder's outer side is held to its floor and the arm hangs under the acromion"),
    ("male tallest lightest, shoulders +3 biceps -3", "upper-arm girth", 0.0508, "not traced: the thinnest biceps under the broadest shoulder, the shoulder's section swelling the arm by the join"),
    ("male tallest lightest, shoulders +3 biceps -3", "neck girth", 0.0224, "not traced: the broadest collar bones' join swells the neck's foot"),
];

/// A body asked for by name, sex, stature, mass and traits.
type Asked = (String, Sex, f64, Mass, Vec<(&'static str, f64)>);

/// The bodies at the corpus's limits (review 2 of the person): each sex at its shortest and
/// tallest stature (half a millimetre inside) and its lightest and heaviest weight for that
/// stature (a fifth of a percent inside: the body mass indices of the lightest and the heaviest
/// person measured), and two median men with several traits at their limits at once. Each builds
/// at the shape's own defaults into one closed surface and measures its body as the forty do,
/// but for the measures [`OUT_AT_THE_LIMITS`] names.
#[test]
fn bodies_at_the_corpus_limits_measure_their_bodies() {
    let narrow = |x: f64| f64::from(x as f32);
    let mut bodies: Vec<Asked> = Vec::new();
    for sex in Sex::BOTH {
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        for (sname, stature) in [("shortest", short + 0.0005), ("tallest", tall - 0.0005)] {
            let [lo, hi] = Body::weights(sex, narrow(stature));
            for (wname, weight) in [("lightest", lo * 1.002), ("heaviest", hi * 0.998)] {
                bodies.push((format!("{} {sname} {stature:.3} m {wname} {weight:.1} kg", sex.name()), sex, stature, Mass::Weight(weight), Vec::new()));
            }
        }
    }
    let man = Body::typical(Sex::Male).stature();
    bodies.push(("median man, thighs +3 hips -3".into(), Sex::Male, man, Mass::Build(0.0), vec![("thighs", 3.0), ("hips", -3.0)]));
    bodies.push(("median man, legs -3 arms +3 hands +3".into(), Sex::Male, man, Mass::Build(0.0), vec![("legs", -3.0), ("arms", 3.0), ("hands", 3.0)]));
    // (Review 3 of the person: the corpus accepts deltoids narrower than the acromions here, and
    // the shoulder's outer depth is held to its floor, `homo::SHOULDER_OUTER_LEAST`.)
    for sex in Sex::BOTH {
        let tall = ansur::statures(sex)[1] / 1000.0 - 0.0005;
        let weight = Body::weights(sex, narrow(tall))[0] * 1.002;
        bodies.push((format!("{} tallest lightest, shoulders +3 biceps -3", sex.name()), sex, tall, Mass::Weight(weight), vec![("shoulders", 3.0), ("biceps", -3.0)]));
    }
    let mut bad = Vec::new();
    let mut printed = String::new();
    for (name, sex, stature, mass, set) in &bodies {
        let b = match try_person(*sex, *stature, *mass, set) {
            Ok(b) => b,
            Err(er) => {
                printed += &format!("{name}: refused: {er}\n");
                bad.push(format!("{name}: refused at the shape's defaults: {er}"));
                continue;
            }
        };
        if b.open != 0 {
            bad.push(format!("{name}: {} open edges", b.open));
        }
        let worst = b.measures.iter().filter(|r| r.mark.what != "chest girth").max_by(|x, y| x.off().abs().total_cmp(&y.off().abs())).map_or(String::new(), |r| format!("{} {:+.2}%", r.mark.what, r.off() * 100.0));
        printed += &format!("{name}: {} triangles, {:.2} s; worst (but the chest's girth) {worst}
", b.triangles, b.seconds);
        for r in &b.measures {
            match OUT_AT_THE_LIMITS.iter().find(|(body, what, _, _)| body == name && *what == r.mark.what) {
                Some((_, _, listed, why)) if r.holds() => bad.push(format!("{name}: {} now holds ({:+.2}%; listed at {:+.2}%, {why}): take it off the list", r.mark.what, r.off() * 100.0, listed * 100.0)),
                Some((_, _, listed, _)) if (r.off() - listed).abs() > 0.001 => bad.push(format!("{name}: {} reads {:+.2}%, listed at {:+.2}%", r.mark.what, r.off() * 100.0, listed * 100.0)),
                Some(_) => {}
                None => bad.extend(failures(name, std::slice::from_ref(r))),
            }
        }
    }
    for (body, what, _, _) in OUT_AT_THE_LIMITS {
        assert!(bodies.iter().any(|(name, ..)| name == body), "{body} ({what}) is no body of the test");
    }
    println!("{printed}");
    assert_eq!(bodies.len(), 12);
    assert!(bad.is_empty(), "{}

{printed}", bad.join("
"));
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

/// Every body the corpus accepts builds at the shape's own defaults (review 2 of the person:
/// the tallest heaviest woman, and the median man with the widest join, needed more work at
/// the stature's grid than a build may spend): the grid is lowered until the work fits. A
/// resolution the recipe gives is kept, and refused for work with the largest that fits.
#[test]
fn every_body_builds_at_the_shapes_defaults() {
    let wrap = |shape: String| format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let stat = |m: &Model, key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap();
    let tall = ansur::statures(Sex::Female)[1] / 1000.0 - 0.0005;
    let heaviest = Body::weights(Sex::Female, f64::from(tall as f32))[1] * 0.998;
    let woman = wrap(format!(r#"{{ "op": "homo", "sex": "female", "stature": {tall}, "weight": {heaviest} }}"#));
    let man = wrap(r#"{ "op": "homo", "sex": "male", "smooth": 0.2 }"#.to_string());
    let mut fits = 0.0;
    for (name, text) in [("the tallest heaviest woman", &woman), ("the median man with smooth 0.2", &man)] {
        let m = make(text).unwrap_or_else(|er| panic!("{name}: {er}"));
        let res = stat(&m, "resolution");
        fits = res;
        assert!(res < f64::from(homo::RESOLUTION) && res >= f64::from(homo::LEAST_RESOLUTION), "{name}: resolution {res}");
        assert_eq!(m.lods[0].open_edge_count(), 0, "{name}");
        println!("{name}: built at resolution {res}");
    }
    let given = wrap(r#"{ "op": "homo", "sex": "male", "smooth": 0.2, "resolution": 128 }"#.to_string());
    let er = make(&given).expect_err("a resolution the recipe gives is kept");
    assert_eq!(er.code, ErrorCode::Limit, "{er}");
    assert!(er.message.contains(&format!("resolution {fits} fits")), "{er}");
}
