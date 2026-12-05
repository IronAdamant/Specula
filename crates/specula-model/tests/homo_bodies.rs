//! A person made from a measured body (`homo`, docs/design/FABRICA.md, "The base surface from
//! the measured body"): built through a recipe by its numbers, one closed surface, and measured
//! as a tape and calipers measure a person (the old figure's own measuring) against every
//! dimension it was asked for; across the survey's range; refused outside it; the same bytes in
//! debug and release.

#![allow(clippy::disallowed_methods, reason = "a test harness: the build times printed are measurements outside every result")]

use std::collections::BTreeMap;

use specula_corpus::{ansur, Body, Sex};
use specula_model::homo::{self, Homo, Measured, Surface};
use specula_model::{build, BuildParams, ErrorCode, Model, RecipeError, Style};

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// The recipe of a person by its numbers, with no levels of detail.
fn recipe(sex: Sex, stature: f64, build: f64, traits: &[(&str, f64)], arms: Option<f64>) -> String {
    let traits: Vec<String> = traits.iter().map(|(n, v)| format!("\"{n}\": {v}")).collect();
    let arms = arms.map_or(String::new(), |a| format!(", \"arms\": {a}"));
    format!(
        r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {{ "op": "homo", "sex": "{}", "stature": {stature}, "build": {build}, "traits": {{ {} }}{arms} }} }} ] }}"#,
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
fn body_of(sex: Sex, stature: f64, build: f64, traits: &[(&str, f64)]) -> Body {
    let narrow = |x: f64| f64::from(x as f32);
    Body::with_build(sex, narrow(stature), narrow(build)).unwrap().with_traits(&traits.iter().map(|(n, v)| (*n, narrow(*v))).collect::<Vec<_>>()).unwrap()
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

fn person(sex: Sex, stature: f64, build: f64, traits: &[(&str, f64)]) -> Built {
    let start = std::time::Instant::now();
    let m = make(&recipe(sex, stature, build, traits, None)).unwrap_or_else(|er| panic!("{} {stature} {build} {traits:?}: {er}", sex.name()));
    let seconds = start.elapsed().as_secs_f64();
    let hanging = make(&recipe(sex, stature, build, traits, Some(0.0))).unwrap_or_else(|er| panic!("hanging {}: {er}", sex.name()));
    let l = &m.lods[0];
    l.validate().unwrap();
    let body = body_of(sex, stature, build, traits);
    let homo = Homo::new(&body, &homo::SHAPING);
    let posed = Surface::new(&l.positions, &l.indices);
    let down = Surface::new(&hanging.lods[0].positions, &hanging.lods[0].indices);
    let measures = homo::measure(&homo.marks(), &posed, Some(&down));
    Built { measures, triangles: l.indices.len() / 3, open: l.open_edge_count(), hash: l.content_hash(), seconds }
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
        let b = person(sex, stature, build, &[]);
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
    for k in 0..40 {
        let sex = Sex::BOTH[k % 2];
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        let i = k / 2;
        let stature = short + 0.005 + (tall - short - 0.01) * ((i * 7) % 20) as f64 / 19.0;
        let build = -1.8 + 4.0 * ((i * 11) % 20) as f64 / 19.0;
        let set: Vec<(&str, f64)> = if i % 5 == 4 { vec![(traits[(i / 5) % traits.len()], if i % 2 == 0 { 3.0 } else { -3.0 })] } else { Vec::new() };
        // (A body the survey's rows fold is refused by the corpus before it is built: the draw
        // keeps it out and says so.)
        if Body::with_build(sex, stature, build).and_then(|b| b.with_traits(&set)).is_err() {
            printed += &format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}: refused by the corpus\n", sex.name());
            continue;
        }
        let b = person(sex, stature, build, &set);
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
            let span = by_mark.entry(r.mark.what).or_insert((0.0f32, 0.0f32));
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
    assert!(bad.is_empty(), "{}\n\n{printed}", bad.join("\n"));
}

/// A body outside the survey is refused by the corpus through the recipe, with the number and
/// the limit it broke, at the field's path.
#[test]
fn a_body_outside_the_survey_is_refused_by_its_number() {
    let er = make(&recipe(Sex::Female, 2.1, 0.0, &[], None)).expect_err("a woman of 2.1 m is refused");
    assert_eq!(er.code, ErrorCode::OutOfRange, "{er}");
    assert!(er.path.ends_with("shape.stature"), "{}", er.path);
    let tallest = ansur::statures(Sex::Female)[1] / 1000.0;
    assert_eq!((er.measured, er.limit.map(|l| (l - tallest).abs() < 1e-9)), (Some(2.1f64 as f32 as f64), Some(true)), "{er}");
    let er = make(&recipe(Sex::Male, 1.75, 0.0, &[("legs", 4.0)], None)).expect_err("a trait four spreads out is refused");
    assert_eq!(er.code, ErrorCode::OutOfRange, "{er}");
    assert!(er.path.ends_with("traits.legs"), "{}", er.path);
}
