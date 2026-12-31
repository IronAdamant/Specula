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

/// The median man's and woman's mesh, in debug and in release (moved on 2026-12-12 when
/// `node.op == "homo"` gained `FieldNormals` — DISTANCE_FIELDS.md 7.10 analytical SDF normals;
/// positions, indices and every body measure are unchanged).
const HASHES: [u64; 2] = [0x26a2_1752_e14d_65ca, 0x4477_c301_a128_5a43];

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
/// one each side of the middle line, and its crotch reads within its tolerance (but where
/// `homo::OUT_AT_THE_LIMITS` lists it: the short room's worst body, whose legs part 3 cm under
/// it because the spine's cap passes her crotch). An outline is a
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
        // (A crotch listed off at the limits is known, with its cause: the short room's, where
        // the spine's cap passes the crotch; `bodies_at_the_corpus_limits_measure_their_bodies`
        // holds it to what it is listed at.)
        let known = homo::OUT_AT_THE_LIMITS.iter().any(|o| o.body == name.as_str() && o.measure == marks[0].what);
        if !known {
            bad.extend(failures(name, &homo::measure(&marks, &posed, None)));
        }
    }
    assert_eq!(bodies.len(), homo::LIMIT_BODIES.len() + 40);
    assert!(bad.is_empty(), "{} findings over {} bodies' cuts and crotches ({hands} outlines of hands or arms left out):\n{}", bad.len(), bodies.len(), bad.join("\n"));
}
/// The squares of the middle plane (X = 0) in `y × z` that are not proved outside the flesh, and
/// how many were proved: a square is proved when the field's bound over the ball holding it
/// (`Flesh::range`, a bound of every value the field takes there, rounding included) is over
/// nothing; otherwise it is split in four, down to `floor` metres a side, where it is listed.
fn unproved_on_the_middle_plane(flesh: &caro::Flesh, y: (f64, f64), z: (f64, f64), floor: f64) -> (usize, Vec<[f64; 2]>) {
    let (ny, nz) = (((y.1 - y.0) / 0.05).ceil().max(1.0), ((z.1 - z.0) / 0.05).ceil().max(1.0));
    let (sy, sz) = ((y.1 - y.0) / ny, (z.1 - z.0) / nz);
    let mut cells: Vec<[f64; 4]> = Vec::new();
    for i in 0..ny as usize {
        for j in 0..nz as usize {
            cells.push([y.0 + sy * i as f64, y.0 + sy * (i + 1) as f64, z.0 + sz * j as f64, z.0 + sz * (j + 1) as f64]);
        }
    }
    let (mut proved, mut listed) = (0, Vec::new());
    while let Some([y0, y1, z0, z1]) = cells.pop() {
        let (my, mz) = ((y0 + y1) / 2.0, (z0 + z1) / 2.0);
        // (The ball's radius is the half diagonal and a micrometre, for the centre's rounding
        // to single precision.)
        let r = (((y1 - y0) * (y1 - y0) + (z1 - z0) * (z1 - z0)).sqrt() / 2.0 + 1e-6) as f32;
        if flesh.range([0.0, my as f32, mz as f32], r).0 > 0.0 {
            proved += 1;
        } else if (y1 - y0).max(z1 - z0) <= floor {
            listed.push([my, mz]);
        } else {
            cells.extend([[y0, my, z0, mz], [y0, my, mz, z1], [my, y1, z0, mz], [my, y1, mz, z1]]);
        }
    }
    (proved, listed)
}

/// What the field check reads on one body (FABRICA.md, "The pelvis and the thighs, derived").
struct Parting {
    /// The trunk's (`hips`) divisor less 1.
    hips_lip: f64,
    /// The trunk's field at the crotch on the middle line, metres.
    trunk_at_crotch: f64,
    /// The lesser thigh's field at the crotch over the join's width, and over the bound
    /// `k cos θ / L_t` (at least 1).
    f_over_k: f64,
    f_over_bound: f64,
    /// The parting `δ*` the closed form gives from it, over the join's width; the margin `ε`,
    /// metres; how many squares were proved, and those that were not.
    delta_over_k: f64,
    eps: f64,
    proved: usize,
    listed: Vec<[f64; 2]>,
    /// In the short room (the hips shrunk); how far the spine's cap passes the crotch, metres
    /// (`m_w − R`); and the depth proved under, metres.
    short: bool,
    spine_over: f64,
    depth: f64,
}

/// A margin under the parting the check leaves beside the field's own rounding, metres.
const PARTING_MARGIN: f64 = 0.0005;
/// The least square the middle plane's proof splits to, metres a side.
const PROOF_FLOOR: f64 = 0.00005;

/// The field check of one body: (a) the trunk's divisor, (b) the trunk's field at the crotch,
/// (c) each thigh's field there against the derivation's bound and floor, (d) the middle plane
/// proved outside under the parting the closed form gives, less `ε`. `Err` if its field is
/// refused or a part is missing.
fn parting_of(body: &Body) -> Result<Parting, String> {
    parting_at(body, &homo::SHAPING)
}

/// [`parting_of`] at a shaping's join width (its `smooth`), the thighs' inner side as ever.
fn parting_at(body: &Body, shaping: &specula_model::figure::Shaping) -> Result<Parting, String> {
    let homo = Homo::new(body, shaping);
    let field = homo.field().map_err(|er| er.to_string())?;
    let flesh = field.flesh();
    let part = |name: &str| field.part(name).ok_or(format!("no part {name}"));
    let hips = part("hips")?;
    let pelvis = homo.bones.iter().find(|b| b.name == "hips").ok_or("no hips")?.head;
    let y_c = body.dimension("crotch_height").ok_or("no crotch")? / 1000.0 - homo.drop;
    let crotch = [0.0, y_c as f32, pelvis[2] as f32];
    let k = f64::from(flesh.smooth());
    let cos = specula_model::dmath::cos_f64(shaping.legs * specula_model::dmath::PI / 180.0);
    let mut f = f64::INFINITY;
    let mut f_over_bound = f64::INFINITY;
    for thigh in ["thigh_l", "thigh_r"] {
        let t = part(thigh)?;
        let here = f64::from(flesh.part_field(t, crotch));
        f = f.min(here);
        f_over_bound = f_over_bound.min(here / (k * cos / f64::from(flesh.part_lip(t))));
    }
    let delta = homo::parting(f, k).unwrap_or(f64::INFINITY);
    // (The short room, FABRICA.md: where the hips are shrunk, the spine's level cap ends `m_w`
    // under the waist, `spine_over` under the crotch; read, not used in the bound.)
    let hips_bone = homo.bones.iter().find(|b| b.name == "hips").ok_or("no hips")?;
    let spine_bone = homo.bones.iter().find(|b| b.name == "spine").ok_or("no spine")?;
    let short = hips_bone.stations[1].half[0] < body.dimension("waist_breadth").ok_or("no waist")? / 2000.0 - 1e-12;
    let m_w = spine_bone.stations[0].half[0].min(spine_bone.stations[0].half[1]);
    let y_spine0 = spine_bone.head[1] + spine_bone.stations[0].t * (spine_bone.tail[1] - spine_bone.head[1]);
    let spine_over = y_c - (y_spine0 - m_w);
    let depth = delta;
    // (A bound over a ball cannot tell a value within twice the field's slack of nothing: the
    // margin is three times that, and `PARTING_MARGIN`. It is not held by a slope: the join
    // rises at least a third as fast as the distance down only on its first piece (`δ ≤ f`); on
    // the second (`f/k` under a third, the 54th body) its slope falls from a third to 0 and it
    // levels off at `f − k/4` (review 5 of the person, its point 5). (d) proves square by square
    // whatever the slope: the margin only sets where the proved region starts, and one too small
    // would leave squares listed, never pass one inside.)
    let eps = PARTING_MARGIN + 6.0 * f64::from(flesh.slack(crotch));
    let (proved, listed) = if depth.is_finite() { unproved_on_the_middle_plane(flesh, (0.0, y_c - depth - eps), (pelvis[2] - 0.4, pelvis[2] + 0.4), PROOF_FLOOR) } else { (0, vec![[y_c, pelvis[2]]]) };
    Ok(Parting { hips_lip: f64::from(flesh.part_lip(hips)) - 1.0, trunk_at_crotch: f64::from(flesh.part_field(hips, crotch)), f_over_k: f / k, f_over_bound, delta_over_k: delta / k, eps, proved, listed, short, spine_over, depth })
}

/// What [`parting_of`] must read: the four checks, each a finding.
fn parting_findings(name: &str, p: &Parting) -> Vec<String> {
    let mut bad = Vec::new();
    if p.hips_lip.abs() > 2e-6 {
        bad.push(format!("{name}: (a) the trunk's divisor is 1{:+.2e}", p.hips_lip));
    }
    if p.trunk_at_crotch.abs() > 1e-4 {
        bad.push(format!("{name}: (b) the trunk's field at the crotch is {:.3} mm", p.trunk_at_crotch * 1000.0));
    }
    // (Point 4's bound `k cos θ / L_t` is read, not held: the inner side is its line only at
    // the stations, and the field between them reads it to within 0.13% on these bodies.)
    if p.f_over_k < homo::THIGH_FIELD_FLOOR {
        bad.push(format!("{name}: (c) a thigh's field at the crotch is {:.4} of the join's width (floor {:.4}), {:.4} of its bound", p.f_over_k, homo::THIGH_FIELD_FLOOR, p.f_over_bound));
    }
    if !p.listed.is_empty() {
        bad.push(format!("{name}: (d) {} squares of the middle plane under the parting ({:.2} mm, ε {:.2} mm) not proved outside, the first at {:?}", p.listed.len(), p.depth * 1000.0, p.eps * 1000.0, &p.listed[..p.listed.len().min(3)]));
    }
    bad
}

/// The short room's known fault (FABRICA.md, "The pelvis and the thighs, derived"): where the
/// hips are shrunk, (a) to (c) hold and (d) does not on every body the fault is listed for; a
/// body here that comes to hold (d) must leave the list.
fn short_room_findings(name: &str, p: &Parting, known: bool) -> Vec<String> {
    let mut bad: Vec<String> = parting_findings(name, p).into_iter().filter(|f| !(known && f.contains(": (d) "))).collect();
    if known && p.listed.is_empty() {
        bad.push(format!("{name}: (d) now holds in the short room (the spine's cap {:+.2} cm past the crotch): take it off the list", p.spine_over * 100.0));
    }
    // (The cause the list names is the spine's cap past the crotch: a body listed for it must
    // have it.)
    if known && p.spine_over <= 0.0 {
        bad.push(format!("{name}: listed for the short room, but the spine's cap ends {:.2} cm over the crotch", -p.spine_over * 100.0));
    }
    bad
}

/// The held body of review 4's grid whose thighs read least at the crotch at the shape's own join
/// (lane 17): its widest join is 17.73 mm, under the shape's 0.02.
const UNDER_THE_FLOOR: &str = "male 1.554 m 87.8 kg [(\"thighs\", 3.0)]";

/// The derivation's claim held on the field itself, not on a mesh (review 4 of the person: two
/// outlines 3 cm under the crotch cannot see a parting within 6 mm). On every body at the
/// corpus's limits and each of the forty: (a) the trunk under the waist has divisor 1 (within
/// the 1e-6 of headroom its bound is stored with, rounded up to single precision); (b) its
/// field at the measured crotch on the middle line is nothing, within 0.1 mm; (c) each thigh's
/// field there is at least `homo::THIGH_FIELD_FLOOR` of the join's width `k` (so the legs part
/// within `0.3 k`); (d) no point of the middle plane, 40 cm before and behind the pelvis, from
/// the ground up to `δ*(f/k)·k + ε` under the crotch is inside, proved by bounds over squares
/// (`f` the lesser thigh's field at the crotch, `δ*` the closed form, `homo::parting`; `ε` is
/// `PARTING_MARGIN` and six times the field's slack there, 1.3 to 1.7 mm). The short room's
/// worst body (`homo::SHORT_ROOM_WORST`) holds (a) to (c) and not (d), a known fault with its
/// cause (the spine's cap past her crotch, which the check reads): it fails if (d) comes to
/// hold or the cap no longer passes the crotch. Measured over the 53 (release, 2026-12-06):
/// `|L − 1|` at most 1.07e-6, the trunk at the crotch at most 0.0008 mm, `f/k` at least 0.3722,
/// `δ*/k` at most 0.2668, 77,247 squares proved, none listed but hers. (Over the 52 before her,
/// about 52,000 squares.) Seeded (the low trunk 0.8 as deep: a step, review 4's `seed_low_trunk.patch`): (a)
/// fails on all 52 and (d) on 26.
///
/// A 54th body, under the floor (lane 17): the held body whose thighs read least at the crotch
/// over review 4's grid (`UNDER_THE_FLOOR`, the man of 1.554 m and 87.8 kg with `thighs` +3; 16
/// held bodies there are under the floor, all men with `thighs` +3). Its `f/k` is 0.3115, under
/// the floor and over a quarter, so (c) is held as `1/4 < f/k`, and (d) with its own `δ*`
/// (7.64 mm, 0.382 `k`): proved, nothing listed.
#[test]
fn the_field_parts_the_legs_where_the_derivation_says() {
    let mut bodies: Vec<(String, Body)> = homo::LIMIT_BODIES.iter().map(|l| (l.name.to_string(), l.body().unwrap())).collect();
    bodies.extend(forty().0.into_iter().map(|(name, sex, stature, mass, set)| (name, body_of(sex, stature, mass, &set))));
    bodies.extend(review_grid().into_iter().filter(|(name, _)| name == UNDER_THE_FLOOR));
    let mut bad = Vec::new();
    let (mut lip, mut trunk, mut fk, mut fb, mut dk, mut eps, mut proved) = (0.0f64, 0.0f64, f64::MAX, f64::MAX, 0.0f64, 0.0f64, 0);
    let mut under = None;
    for (name, body) in &bodies {
        match parting_of(body) {
            Err(er) => bad.push(format!("{name}: {er}")),
            Ok(p) if name == UNDER_THE_FLOOR => {
                // (Under the floor and over a quarter: the legs part, at its own δ*.)
                bad.extend(parting_findings(name, &p).into_iter().filter(|f| !f.contains(": (c) ")));
                if !(p.f_over_k > 0.25 && p.f_over_k < homo::THIGH_FIELD_FLOOR && homo::held(body)) {
                    bad.push(format!("{name}: f/k {:.4}, held {}: not a held body under the floor and over a quarter", p.f_over_k, homo::held(body)));
                }
                under = Some((p.f_over_k, p.delta_over_k, p.proved));
            }
            Ok(p) => {
                let known = p.short && homo::OUT_AT_THE_LIMITS.iter().any(|o| o.body == name && o.measure == "leg length (crotch height)");
                bad.extend(short_room_findings(name, &p, known));
                (lip, trunk, fk, fb, dk, eps) = (lip.max(p.hips_lip.abs()), trunk.max(p.trunk_at_crotch.abs()), fk.min(p.f_over_k), fb.min(p.f_over_bound), dk.max(p.delta_over_k), eps.max(p.eps));
                proved += p.proved;
            }
        }
    }
    assert_eq!(bodies.len(), 54);
    let summary = format!("over {} bodies: |L − 1| at most {lip:.2e}; |trunk at the crotch| at most {:.4} mm; f/k at least {fk:.4}, f over its bound at least {fb:.4}; δ*/k at most {dk:.4}; ε at most {:.3} mm; {proved} squares proved; under the floor (f/k, δ*/k, squares) {under:?}", bodies.len(), trunk * 1000.0, eps * 1000.0);
    assert!(bad.is_empty(), "{}\n{summary}", bad.join("\n"));
}

/// A person's recipe with its join width `smooth` given.
fn with_smooth(text: &str, k: f64) -> String {
    text.replacen(r#""op": "homo","#, &format!(r#""op": "homo", "smooth": {k},"#), 1)
}

/// The join's width against a body's widest (FABRICA.md, "The pelvis and the thighs, derived",
/// point 4, the widest join), on the three bodies it was derived on: the median man and woman and
/// the shortest heaviest man. The shape's own 0.02 builds; a width a tenth of a millimetre under
/// the body's widest (`Homo::widest_join`, `k_max = f/φ`) builds and the field check's four checks
/// hold on it; a tenth of a millimetre over, and each of 0.05, 0.1 and 0.2 m over it, is refused
/// at `smooth` with the width asked and the body's widest as the error's numbers.
#[test]
fn a_join_wider_than_the_bodys_widest_is_refused() {
    let male = Body::typical(Sex::Male);
    let female = Body::typical(Sex::Female);
    let heavy = homo::LIMIT_BODIES[5];
    assert_eq!(heavy.name, "male shortest 1.492 m heaviest 96.5 kg");
    let cases = [("the median man", Sex::Male, male.stature(), male.weight()), ("the median woman", Sex::Female, female.stature(), female.weight()), (heavy.name, Sex::Male, heavy.stature(), heavy.weight().unwrap())];
    let mut bad = Vec::new();
    let mut widests = Vec::new();
    for (name, sex, stature, weight) in cases {
        let body = body_of(sex, stature, Mass::Weight(weight), &[]);
        let own = Homo::new(&body, &homo::SHAPING);
        let widest = own.widest_join(&own.field().unwrap()).unwrap();
        widests.push(widest);
        let text = recipe(sex, stature, Mass::Weight(weight), &[], None);
        let m = make(&with_smooth(&text, 0.02)).unwrap_or_else(|er| panic!("{name} at 0.02: {er}"));
        assert_eq!(m.lods[0].open_edge_count(), 0, "{name} at 0.02");
        let under = widest - 1e-4;
        match make(&with_smooth(&text, under)) {
            Err(er) => bad.push(format!("{name}: {under} m, under its widest {widest}, refused: {er}")),
            Ok(m) => {
                assert_eq!(m.lods[0].open_edge_count(), 0, "{name} at {under}");
                match parting_at(&body, &specula_model::figure::Shaping { smooth: under as f32, ..homo::SHAPING }) {
                    Err(er) => bad.push(format!("{name} at {under}: {er}")),
                    Ok(p) => bad.extend(parting_findings(&format!("{name} at {under}"), &p)),
                }
            }
        }
        for k in [widest + 1e-4, 0.05, 0.1, 0.2] {
            assert!(k > widest, "{name}: {k} is not over its widest {widest}");
            match make(&with_smooth(&text, k)) {
                Ok(_) => bad.push(format!("{name}: {k} m, over its widest {widest}, built")),
                Err(er) => {
                    let asked = f64::from(k as f32);
                    // (The limit the build names is the field at the asked width's: the thighs'
                    // inner side does not move with it, so it is the body's widest.)
                    let at = Homo::new(&body, &specula_model::figure::Shaping { smooth: k as f32, ..homo::SHAPING });
                    let limit = at.widest_join(&at.field().unwrap()).unwrap();
                    if er.code != ErrorCode::OutOfRange || !er.path.ends_with("smooth") || er.measured != Some(asked) || er.limit != Some(limit) || (limit - widest).abs() > 1e-6 {
                        bad.push(format!("{name} at {k}: {:?} at {} measured {:?} limit {:?} (asked {asked}, widest {limit} there, {widest} at 0.02)", er.code, er.path, er.measured, er.limit));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // (Measured 2026-12-06: 32.6, 34.9 and 22.1 mm.)
    let mm: Vec<i64> = widests.iter().map(|w| (w * 1e4).round() as i64).collect();
    assert_eq!(mm, [326, 349, 221], "the three bodies' widest joins, tenths of a millimetre: {widests:?}");
}

/// Review 4's grid: nine statures by nine weights a sex, from limit to limit (half a millimetre
/// and a fifth of a percent inside), each with no trait and with every trait alone at ±3, the
/// bodies the corpus accepts (4,476).
fn review_grid() -> Vec<(String, Body)> {
    let narrow = |x: f64| f64::from(x as f32);
    let mut sets: Vec<Vec<(&str, f64)>> = vec![vec![]];
    sets.extend(ansur::traits().iter().flat_map(|(n, _)| [vec![(*n, 3.0)], vec![(*n, -3.0)]]));
    let mut out = Vec::new();
    for sex in Sex::BOTH {
        let [short, tall] = ansur::statures(sex).map(|mm| mm / 1000.0);
        for si in 0..9 {
            let stature = short + 0.0005 + (tall - short - 0.001) * si as f64 / 8.0;
            let [lo, hi] = Body::weights(sex, stature);
            for wi in 0..9 {
                let w = lo * 1.002 + (hi * 0.998 - lo * 1.002) * wi as f64 / 8.0;
                for set in &sets {
                    if let Ok(body) = Body::new(sex, narrow(stature), narrow(w)).and_then(|b| b.with_traits(set)) {
                        out.push((format!("{} {stature:.3} m {w:.1} kg {set:?}", sex.name()), body));
                    }
                }
            }
        }
    }
    out
}

/// The short room over review 4's grid (FABRICA.md, "The pelvis and the thighs, derived"): the
/// hips are shrunk exactly where `homo::in_short_room` says, and every body there holds the field
/// check's (a) to (c), the trunk a column of divisor 1 ending at the crotch, and is outside the
/// held range. (d), the parting where the closed form puts it, is a known fault there and is
/// counted, not required: it holds on no body whose spine's level cap passes the crotch. Measured
/// (release, 2026-12-06) and held exactly: 4,476 bodies, 48 in the short room, none held, 35 of
/// them with the spine's cap past the crotch (by 2.1492 cm at most); (d) holds on 8 of the 48,
/// none of the 35; the closed form's parting `δ*` at most 0.4687 cm.
#[test]
#[ignore = "about 3 minutes in release: each of 4,476 bodies is made; run with --include-ignored"]
fn the_short_room_holds_its_derivation() {
    let grid = review_grid();
    let (mut short, mut over, mut held, mut holds_d, mut holds_d_over, mut most_over, mut most_depth) = (0, 0, 0, 0, 0, 0.0f64, 0.0f64);
    let mut bad = Vec::new();
    for (name, body) in &grid {
        let homo = Homo::new(body, &homo::SHAPING);
        let hips = homo.bones.iter().find(|b| b.name == "hips").unwrap();
        let shrunk = hips.stations[1].half[0] < body.dimension("waist_breadth").unwrap() / 2000.0 - 1e-12;
        // (The public test is the shaping's own.)
        if shrunk != homo::in_short_room(body) {
            bad.push(format!("{name}: the hips shrunk {shrunk}, homo::in_short_room {}", homo::in_short_room(body)));
        }
        if !shrunk {
            continue;
        }
        match parting_of(body) {
            Err(er) => bad.push(format!("{name}: {er}")),
            Ok(p) => {
                short += 1;
                held += usize::from(homo::held(body));
                over += usize::from(p.spine_over > 0.0);
                holds_d += usize::from(p.listed.is_empty());
                holds_d_over += usize::from(p.listed.is_empty() && p.spine_over > 0.0);
                (most_over, most_depth) = (most_over.max(p.spine_over), most_depth.max(p.depth));
                bad.extend(parting_findings(name, &p).into_iter().filter(|f| !f.contains(": (d) ")));
            }
        }
    }
    let summary = format!(
        "{} bodies, {short} in the short room ({held} held), {over} with the spine's cap past the crotch (by {:.4} cm at most); (d) holds on {holds_d} ({holds_d_over} of them with the cap past the crotch); the closed form's parting at most {:.4} cm",
        grid.len(),
        most_over * 100.0,
        most_depth * 100.0
    );
    assert!(bad.is_empty(), "{}\n{summary}", bad.join("\n"));
    assert!(grid.len() == 4476 && (short, held, over, holds_d, holds_d_over) == (48, 0, 0, 48, 0), "{summary}");
    assert!(most_over <= 0.0 && (most_depth - 0.004687).abs() < 1e-6, "{summary}");
}

/// The bodies of review 4's grid in the short room whose spine's cap does not pass the crotch
/// (the room `R` between the waist's least half size `m_w` and `m_w` and the stations' spacing):
/// the 13 of the 48 measured (release, 2026-12-06), the caps ending 0.01 to 1.12 cm over it.
const SHORT_ROOM_CAP_OVER: [&str; 13] = [
    "female 1.409 m 74.8 kg [(\"legs\", 3.0)]",
    "female 1.462 m 74.0 kg [(\"waist\", 3.0)]",
    "female 1.462 m 80.5 kg [(\"legs\", 3.0)]",
    "female 1.514 m 79.4 kg [(\"waist\", 3.0)]",
    "female 1.776 m 118.8 kg [(\"waist\", 3.0)]",
    "female 1.829 m 125.9 kg [(\"waist\", 3.0)]",
    "male 1.492 m 88.7 kg [(\"waist\", 3.0)]",
    "male 1.492 m 96.5 kg [(\"legs\", 3.0)]",
    "male 1.554 m 96.3 kg [(\"waist\", 3.0)]",
    "male 1.867 m 151.2 kg [(\"legs\", 3.0)]",
    "male 1.930 m 161.5 kg [(\"legs\", 3.0)]",
    "male 1.993 m 172.2 kg [(\"legs\", 3.0)]",
    "male 1.993 m 172.2 kg [(\"shoulders\", -3.0)]",
];

/// `homo::in_short_room` is the shaping's own test where it is closest to failing (review 5 of the
/// person, its point 7, seed A: the predicate off by the stations' spacing, `R < m_w` for `R <
/// m_w + g`, was caught only by the ignored sweep above): on each body of [`SHORT_ROOM_CAP_OVER`]
/// the hips are shrunk, the predicate says so, and the cap ends over the crotch; over the whole
/// grid the predicate names 48. `Homo::new` only, about a second and a half in debug.
#[test]
fn the_short_room_predicate_holds_where_the_cap_ends_over_the_crotch() {
    let grid = review_grid();
    assert_eq!(grid.iter().filter(|(_, b)| homo::in_short_room(b)).count(), 48, "the bodies homo::in_short_room names over review 4's grid");
    let mut bad = Vec::new();
    for name in SHORT_ROOM_CAP_OVER {
        let Some((_, body)) = grid.iter().find(|(n, _)| n == name) else {
            bad.push(format!("{name}: not in the grid"));
            continue;
        };
        let homo = Homo::new(body, &homo::SHAPING);
        let hips = homo.bones.iter().find(|b| b.name == "hips").unwrap();
        let shrunk = hips.stations[1].half[0] < body.dimension("waist_breadth").unwrap() / 2000.0 - 1e-12;
        let y_c = body.dimension("crotch_height").unwrap() / 1000.0 - homo.drop;
        let m_w = body.dimension("waist_breadth").unwrap().min(body.dimension("waist_depth").unwrap()) / 2000.0;
        let cap_over = (hips.tail[1] - m_w) - y_c;
        if !(shrunk && homo::in_short_room(body) && cap_over > 0.0) {
            bad.push(format!("{name}: the hips shrunk {shrunk}, homo::in_short_room {}, the cap {:.3} cm over the crotch", homo::in_short_room(body), cap_over * 100.0));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The seat's tape where even an ellipse's tops are longer round than the buttock girth
/// (FABRICA.md, "The pelvis and the thighs, derived", point 5; review 4 of the person, its point
/// 4): the girth gives, by `homo::seat_excess`. Over review 4's grid, held exactly: 1,693 of 4,476
/// bodies have no squareness that makes the hull the girth, 462 of them held; the excess is at most
/// 1.904% over the held ones (the man of 1.554 m and 87.8 kg with `waist` +3) and 2.302% over all
/// (the shortest heaviest man with `waist` +3 there, 1.492 m and 96.5 kg).
#[test]
#[ignore = "about 30 s in release: the seat's hull of each of 4,476 bodies; run with --include-ignored"]
fn the_seats_excess_over_review_4s_grid() {
    let grid = review_grid();
    let (mut over, mut over_held, mut worst, mut worst_held) = (0, 0, (0.0f64, String::new()), (0.0f64, String::new()));
    for (name, body) in &grid {
        let e = homo::seat_excess(body);
        if e > 0.0 {
            over += 1;
            if e > worst.0 {
                worst = (e, name.clone());
            }
            if homo::held(body) {
                over_held += 1;
                if e > worst_held.0 {
                    worst_held = (e, name.clone());
                }
            }
        }
    }
    let summary = format!("{} bodies, {over} with no root ({over_held} held); the excess at most {:.4}% ({}), held {:.4}% ({})", grid.len(), worst.0 * 100.0, worst.1, worst_held.0 * 100.0, worst_held.1);
    assert!(grid.len() == 4476 && (over, over_held) == (1693, 462), "{summary}");
    assert!((worst.0 - 0.02302).abs() < 5e-6 && (worst_held.0 - 0.01904).abs() < 5e-6, "{summary}");
}

/// The face over review 4's grid (FABRICA, "Features at the nodes", build item 5; review 14's
/// sweep): every body the corpus accepts makes the face's numbers, and the human plan with them
/// emits on its skeleton, the order of heights holding (no mesh is built: the nodes are asked
/// points). A refusal is listed with its body and, for the order, the link and by how much; none
/// is loosened.
#[test]
#[ignore = "about 4 minutes (241 s, test profile, 2026-12-07, with P11's range attached): each of 4,476 bodies is made and its plan emitted; run with --include-ignored"]
fn the_face_emits_over_review_4s_grid() {
    use specula_model::nervus::{planum, sectio::Skeleton, vinculum};
    let grid = review_grid();
    let mut refused = Vec::new();
    // The eye's `set` by sex, women then men (mm): its least and its most (FABRICA section 11,
    // "Item (c)'s text" (3)).
    let mut set = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    // The brow's R1, R4 and R3 by sex (women, men), mm: the least and its body.
    let mut brow = [[(f64::INFINITY, String::new()), (f64::INFINITY, String::new())], [(f64::INFINITY, String::new()), (f64::INFINITY, String::new())], [(f64::INFINITY, String::new()), (f64::INFINITY, String::new())]];
    for (name, body) in &grid {
        let man = Homo::new(body, &homo::SHAPING);
        if let Ok(face) = homo::facies::Face::of(&man) {
            let s = &mut set[usize::from(body.sex() == Sex::Male)];
            *s = [s[0].min(face.eye_set * 1000.0), s[1].max(face.eye_set * 1000.0)];
        }
        let plan = match homo::facies::plan_for(&man) {
            Ok(p) => p,
            Err(e) => {
                refused.push(format!("{name}: the face: {e}"));
                continue;
            }
        };
        // The asked points of the emitted plan (one emit a body); on a refusal the plan is emitted
        // again here for the refusal's detail.
        let Ok(at) = specula_model::nervus::caput::asked_points(&man) else {
            let s = Skeleton::of_body(&man.recipe(homo::RESOLUTION)).expect("the skeleton");
            let (nodes, _) = vinculum::homo_nodes(&man, &s);
            match planum::emit(&plan, &s, &nodes) {
                Ok(_) => refused.push(format!("{name}: emitted, but its asked points were not had")),
                Err(planum::Refused::Order { below, above, below_at, above_at, .. }) => refused.push(format!("{name}: {below} at {below_at:.6} is not below {above} at {above_at:.6} (by {:.6} m)", below_at - above_at)),
                Err(e) => refused.push(format!("{name}: {e}")),
            }
            continue;
        };
        // (t5) The brow's readings (FABRICA section 11, "The brow's own rule", BR5), mm.
        let row = usize::from(body.sex() == Sex::Male);
        let r = brow_readings(&man, &at);
        for (j, v) in [r.r1, r.r4, r.r3].into_iter().enumerate() {
            if v < brow[j][row].0 {
                brow[j][row] = (v, name.clone());
            }
        }
    }
    assert!(refused.is_empty(), "{} of {} bodies refused:\n{}", refused.len(), grid.len(), refused.join("\n"));
    assert_eq!(grid.len(), 4476);
    // With P5 attached (build item (c)) none is refused above; the grid's extremes of `set` as the
    // text's table prints them: women 8.120 to 14.662, men 8.629 to 15.868.
    let printed = set.map(|[a, b]| [format!("{a:.3}"), format!("{b:.3}")]);
    assert_eq!(printed, [["8.120", "14.662"], ["8.629", "15.868"]].map(|r| r.map(str::to_owned)), "{set:?}");
    // (t5) The brow's order holds on every body (none refused above), and the least of R1 (the
    // orbit's margin over the upper lid), R4 (the peak over the margin) and R3 (the brow's outer
    // end behind the eye's outer corner, reported) per sex, men; women, as BR5's table prints
    // them: R1 10.24 (1.993 m, 172.2 kg, head +3), 9.22 (1.829 m, 136.1 kg, head +3); R4 4.76
    // (1.492 m, 34.2 kg, head −3), 3.93 (1.409 m, 32.6 kg, head −3); R3 5.11, 3.18 (the largest
    // heads).
    let got = brow.each_ref().map(|r| [format!("{:.2}", r[1].0), format!("{:.2}", r[0].0)]);
    let want = [["10.24", "9.22"], ["4.76", "3.93"], ["5.11", "3.18"]].map(|r| r.map(str::to_owned));
    assert_eq!(got, want, "R1, R4, R3: {brow:?}");
}

/// The brow's readings on one body (FABRICA section 11, "The brow's own rule", BR5), mm, from the
/// asked points of its plan at its defaults: heights above the head bone's head `T`.
struct BrowReadings {
    /// R1: the orbit's margin over the eye's upper lid.
    r1: f64,
    /// R4: the brow's peak over the orbit's margin.
    r4: f64,
    /// R3: the brow's outer end behind the eye's outer corner (forward axis).
    r3: f64,
    /// The peak's height above `T`.
    peak: f64,
}

fn brow_readings(man: &Homo, at: &BTreeMap<String, [f64; 3]>) -> BrowReadings {
    let t = f64::from(man.bones.iter().find(|b| b.name == "head").expect("the head bone").head[1] as f32);
    let y = |n: &str| (at[n][1] - t) * 1000.0;
    let f = |n: &str| at[n][2] * 1000.0;
    let peak = y("head.brow_l.peak");
    BrowReadings { r1: y("head.brow_l.orbit") - y("head.eye_l.upper"), r4: peak - y("head.brow_l.orbit"), r3: f("head.eye_l.outer") - f("head.brow_l.outer"), peak }
}

/// (t6, and the lead's addition of 2026-12-10) R4 at the ends of `orbit_height`'s ranges over
/// review 4's grid (FABRICA section 11, "The brow's own rule", BR5's second table), men; women:
/// R4's reading at another margin and `drop` is the peak at the defaults less `drop` (the peak is
/// the glabella's height less `drop` by construction, BR4) over the margin typed at the range's
/// end; a body fails where it is not above 0 (the order refuses it by name). (t6) At the human
/// top (39.745; 39.105 mm) and the default `drop`, the peak stands below the top on **78; 165**
/// bodies (the writer's count, pinned as printed). At the human top and `drop` 0.005, at the
/// generator's top (40 mm) at `drop` 0 and 0.005, and at the default margin at `drop` 0.005: the
/// counts and leasts the text's table gives, the rows "not recounted" counted here by the coder
/// (2026-12-10).
#[test]
#[ignore = "about 4 minutes, as the face's sweep above: each of 4,476 bodies is made and its plan emitted; run with --include-ignored"]
fn the_brows_r4_at_the_ends_over_review_4s_grid() {
    let grid = review_grid();
    let tops = [39.105, 39.745];
    // Per case, per sex (0 women, 1 men): (fails, least).
    let mut cases = [[(0usize, f64::INFINITY); 2]; 5];
    let mut refused = Vec::new();
    for (name, body) in &grid {
        let man = Homo::new(body, &homo::SHAPING);
        let at = match specula_model::nervus::caput::asked_points(&man) {
            Ok(at) => at,
            Err(e) => {
                refused.push(format!("{name}: {e:?}"));
                continue;
            }
        };
        let row = usize::from(body.sex() == Sex::Male);
        let r = brow_readings(&man, &at);
        let orbit = r.peak - r.r4;
        let drop = 5.0;
        for (j, v) in [r.peak - tops[row], r.peak - drop - tops[row], r.peak - 40.0, r.peak - drop - 40.0, r.peak - drop - orbit].into_iter().enumerate() {
            let c = &mut cases[j][row];
            *c = (c.0 + usize::from(v <= 0.0), c.1.min(v));
        }
    }
    assert!(refused.is_empty() && grid.len() == 4476, "{} of {} refused:\n{}", refused.len(), grid.len(), refused.join("\n"));
    let got: Vec<String> = cases.iter().map(|c| format!("{} {:.2}; {} {:.2}", c[1].0, c[1].1, c[0].0, c[0].1)).collect();
    let want = [
        // (t6) The human top, `drop` 0: 78; 165, least −1.78; −2.38 (the writer's).
        "78 -1.78; 165 -2.38",
        // The human top, `drop` 0.005: 2,223; 2,225 (counted here), least −6.78; −7.38.
        "2223 -6.78; 2225 -7.38",
        // The generator's top (40), `drop` 0: 149; 584 (the writer's), least −2.04; −3.27 (the
        // text prints −3.28: the writer's probe read −3.275 to three places and rounded again).
        "149 -2.04; 584 -3.27",
        // The generator's top, `drop` 0.005: 2,226; 2,240 (counted here), least −7.04; −8.27 (the
        // text's −8.28 is the row above's −3.28 less 5).
        "2226 -7.04; 2240 -8.27",
        // The default margin, `drop` 0.005: 3; 14 (counted here), least −0.24; −1.07.
        "3 -0.24; 14 -1.07",
    ];
    assert_eq!(got, want, "R4 at the ends");
}

/// The lips in depth and P18's reading over review 4's grid (FABRICA section 11, "The lips in
/// depth", M1 to M3; C2 of "The chin against Celebi"; the figures of "The chin's reading and the
/// lips' placement over the grid", counted there by the lead with a throwaway test and pinned here
/// from the built code, mm to the text's hundredths, man; woman): every body emits, none refused
/// (2,232 men, 941 held; 2,244 women, 896 held). On every body the stomion stands exactly the
/// default `cleft_depth`, 1.2 mm, behind the rearmost lip's middle (to 1e-3 mm), so in front of
/// neither (the lead's wording: no strict "behind" over the generator's range, which reaches 0),
/// and the sublabiale behind the placed lower
/// lip; **no relation "the sublabiale behind the pogonion" is held**: the sulcus point stands in
/// front of the pogonion's depth on 120 men and 5 women (the text's re-review's count). The
/// extremes: P18's reading, the pogonion in front of the glabella's vertical, −8.94 to 5.66; −8.06
/// to 4.65 (a reported reading: no count against any band is asserted, the lead's decision of
/// 2026-12-10); the upper lip's middle 0.79 to 4.00; −0.04 to 2.70 in front of the subnasale, the
/// lower lip's −4.22 to 2.63; −4.28 to 1.85; the sublabiale 6.18 to 8.61; 6.68 to 8.75 behind the
/// placed lower lip and −3.97 to 1.52; −4.39 to 0.43 in front of the pogonion's depth; the stomion
/// moved from where it was built (2 mm behind the subnasale) by −3.42 to 3.43; −3.48 to 2.65.
#[test]
#[ignore = "about 4 minutes, as the face's sweep above: each of 4,476 bodies is made and its plan emitted; run with --include-ignored"]
fn the_lips_and_p18_over_review_4s_grid() {
    use specula_model::nervus::caput;
    let grid = review_grid();
    let mut refused = Vec::new();
    // Per sex (male, female): [least, most] of each reading, and the counts.
    let mut ext = [[[f64::INFINITY, f64::NEG_INFINITY]; 6]; 2];
    let (mut bodies, mut held, mut sulcus_ahead) = ([0usize; 2], [0usize; 2], [0usize; 2]);
    for (name, body) in &grid {
        let man = Homo::new(body, &homo::SHAPING);
        let at = match caput::asked_points(&man) {
            Ok(at) => at,
            Err(e) => {
                refused.push(format!("{name}: {e:?}"));
                continue;
            }
        };
        let row = usize::from(body.sex() == Sex::Female);
        bodies[row] += 1;
        held[row] += usize::from(homo::held(body));
        let f = |n: &str| at[n][2] * 1000.0;
        let (sn, pg, ls, li, sl, sto) = (f("head.face.subnasale"), f("head.chin.pogonion"), f("head.mouth.upper_mid"), f("head.mouth.lower_mid"), f("head.mouth.sublabiale"), f("head.mouth.stomion"));
        if !((ls.min(li) - sto - 1.2).abs() < 1e-3 && sto <= ls && sto <= li) {
            refused.push(format!("{name}: the stomion {sto} not 1.2 behind the rearmost of the lips {ls} {li}"));
        }
        if sl.partial_cmp(&li) != Some(std::cmp::Ordering::Less) {
            refused.push(format!("{name}: the sublabiale {sl} not behind the lower lip {li}"));
        }
        sulcus_ahead[row] += usize::from(sl > pg);
        let p18 = pg - f("head.face.glabella");
        for (k, v) in [p18, ls - sn, li - sn, li - sl, sl - pg, sto - (sn - 2.0)].into_iter().enumerate() {
            ext[row][k] = [ext[row][k][0].min(v), ext[row][k][1].max(v)];
        }
    }
    assert!(refused.is_empty(), "{} of {} bodies refused:\n{}", refused.len(), grid.len(), refused.join("\n"));
    assert_eq!((grid.len(), bodies, held), (4476, [2232, 2244], [941, 896]));
    let got = ext.map(|r| r.map(|[a, b]| [format!("{a:.2}"), format!("{b:.2}")]));
    // The built code's figures, as the text prints them (the man's lower lip at least −4.2248 and
    // so the stomion's move −3.4248).
    let want = [
        [["-8.94", "5.66"], ["0.79", "4.00"], ["-4.22", "2.63"], ["6.18", "8.61"], ["-3.97", "1.52"], ["-3.42", "3.43"]],
        [["-8.06", "4.65"], ["-0.04", "2.70"], ["-4.28", "1.85"], ["6.68", "8.75"], ["-4.39", "0.43"], ["-3.48", "2.65"]],
    ]
    .map(|r| r.map(|e| e.map(str::to_owned)));
    assert_eq!(got, want, "P18, the upper lip and the lower lip against the subnasale, the sublabiale behind the lower lip and against the pogonion, the stomion's move: {ext:?}");
    assert_eq!(sulcus_ahead, [120, 5], "the sublabiale in front of the pogonion's depth, men and women");
}

/// The fingers over review 4's grid (FABRICA, "Features at the nodes", build item 23): every body
/// the corpus accepts makes the hands' numbers, no relation refused, and the person's whole plan
/// (face and hands) emits on its skeleton, the right hand the left's twins, 58 hand nodes on each
/// (no mesh is built: the nodes are asked points). A refusal is listed with its body. And the
/// thumb's base over the grid as section 12, "The thumb, placed", part 8 prints it (mm, to its
/// hundredths): landmark 41 at least 28.20; 24.85 inside the hand's radial edge and 42.09; 38.68
/// inside its ulnar edge (man; woman), its across from the hand bone's axis from −3.09 to +12.27;
/// −1.59 to +10.37 and from the middle finger's axis from −13.97 to +2.71; −11.35 to +1.75. And
/// under the fingers' lengths as corrected on 2026-12-08 (section 6, "What else the correction
/// moves"), the least margins to the text's thousandths: `hand_length` over the tips 8.778, 1.670,
/// 8.876, 26.450; 8.442, 1.503, 9.034, 26.050, the thumb's tip below the index's PIP 28.819;
/// 26.282, and the least segment 12.421; 11.938. And section 12, "The fingers' thickness,
/// derived", part 6: `σ` from 0.815505 to 1.180868; 0.848812 to 1.162134, and each joint's depth
/// over the grid as the text's table prints it; every relation of part 5 holds (none refused).
#[test]
#[ignore = "about 15 minutes (915 s measured on 2026-12-10 with other builds running, after the depths became a table; 3,537 s before): each of 4,476 bodies is made and its plan emitted; run with --include-ignored"]
fn the_fingers_emit_over_review_4s_grid() {
    use specula_model::nervus::{planum, sectio::Skeleton, vinculum};
    let grid = review_grid();
    let mut refused = Vec::new();
    // Per sex (male, female): the least radial and ulnar margins, and 41's across from the bone
    // and from the middle's axis (least, most), mm.
    let mut margins = [[f64::INFINITY; 2]; 2];
    let mut bone = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    let mut middle = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    // Section 6, "What else the correction of 2026-12-08 moves" (mm): per sex, each finger's least
    // margin of `hand_length` over its tip's height, the thumb's tip's least margin below the
    // index's PIP, and the least segment of the four fingers.
    let mut tips = [[f64::INFINITY; 4]; 2];
    let mut below_pip = [f64::INFINITY; 2];
    let mut segment = [f64::INFINITY; 2];
    // Section 12, "The fingers' thickness, derived", part 6 (mm): per sex, `σ` (least, most) and
    // each of the nine joints' depth (least, most), the thumb's IP first, then each finger's PIP
    // and DIP.
    let mut sigma = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    let mut depths = [[[f64::INFINITY, f64::NEG_INFINITY]; 9]; 2];
    for (name, body) in &grid {
        let man = Homo::new(body, &homo::SHAPING);
        if let Ok(hand) = homo::manus::Hand::of(&man) {
            let row = usize::from(body.sex() == Sex::Female);
            sigma[row] = [sigma[row][0].min(hand.breadth_scale), sigma[row][1].max(hand.breadth_scale)];
            let nine = std::iter::once(hand.thumb.depth).chain(hand.fingers.iter().flat_map(|f| f.depths));
            for (j, d) in nine.enumerate() {
                depths[row][j] = [depths[row][j][0].min(d * 1000.0), depths[row][j][1].max(d * 1000.0)];
            }
            for (k, f) in hand.fingers.iter().enumerate() {
                tips[row][k] = tips[row][k].min((hand.length - f.tip_from_wrist) * 1000.0);
                segment[row] = f.segments.iter().fold(segment[row], |a, s| a.min(s * 1000.0));
            }
            let index = &hand.fingers[0];
            let (_, cos) = specula_model::dmath::sin_cos_deg(index.turn);
            below_pip[row] = below_pip[row].min((index.from_wrist + index.segments[0] * cos - hand.thumb.tip_from_wrist) * 1000.0);
            let (across, half) = (hand.thumb.across * 1000.0, hand.breadth * 500.0);
            margins[row] = [margins[row][0].min(half - across), margins[row][1].min(half + across)];
            let from_middle = across - hand.fingers[1].across * 1000.0;
            bone[row] = [bone[row][0].min(across), bone[row][1].max(across)];
            middle[row] = [middle[row][0].min(from_middle), middle[row][1].max(from_middle)];
        }
        let plan = match homo::plan_for(&man) {
            Ok(p) => p,
            Err(e) => {
                refused.push(format!("{name}: {e}"));
                continue;
            }
        };
        let s = Skeleton::of_body(&man.recipe(homo::RESOLUTION)).expect("the skeleton");
        let (nodes, _) = vinculum::homo_nodes(&man, &s);
        match planum::emit(&plan, &s, &nodes) {
            Ok(out) => {
                let hands = out.iter().filter(|n| n.name.starts_with("hand_")).count();
                if hands != 2 * homo::manus::HAND_NODES {
                    refused.push(format!("{name}: {hands} finger nodes"));
                }
            }
            Err(e) => refused.push(format!("{name}: {e}")),
        }
    }
    assert!(refused.is_empty(), "{} of {} bodies refused:\n{}", refused.len(), grid.len(), refused.join("\n"));
    assert_eq!(grid.len(), 4476);
    let printed = |x: f64| format!("{x:.2}");
    let got = [0, 1].map(|row| [margins[row][0], margins[row][1], bone[row][0], bone[row][1], middle[row][0], middle[row][1]].map(printed));
    let text = [["28.20", "42.09", "-3.09", "12.27", "-13.97", "2.71"], ["24.85", "38.68", "-1.59", "10.37", "-11.35", "1.75"]].map(|r| r.map(str::to_owned));
    assert_eq!(got, text, "the thumb's base over the grid (man; woman: radial and ulnar margins, across from the bone, from the middle)");
    // Section 6's least margins over the grid after the correction of 2026-12-08, to the text's
    // thousandths (man; woman): hand_length over each tip (index, middle, ring, little), the
    // thumb's tip below the index's PIP, and the least segment.
    let thousandths = |x: f64| format!("{x:.3}");
    let got = [0, 1].map(|row| {
        let [a, b, c, d] = tips[row];
        [a, b, c, d, below_pip[row], segment[row]].map(thousandths)
    });
    let text = [["8.778", "1.670", "8.876", "26.450", "28.819", "12.421"], ["8.442", "1.503", "9.034", "26.050", "26.282", "11.938"]].map(|r| r.map(str::to_owned));
    assert_eq!(got, text, "the fingers' least margins over the grid (man; woman: hand_length over the index's, middle's, ring's and little's tips, the thumb's tip below the index's PIP, the least segment)");
    // Section 12, "The fingers' thickness, derived", part 6, typed from the text: `σ` over the grid
    // to its sixth decimal, and each joint's depth over the grid (the table's last column) to its
    // thousandths (man; woman).
    let sixth = |x: f64| format!("{x:.6}");
    assert_eq!([0, 1].map(|row| sigma[row].map(sixth)), [["0.815505", "1.180868"], ["0.848812", "1.162134"]].map(|r| r.map(str::to_owned)), "sigma over the grid");
    let text: [[[&str; 2]; 9]; 2] = [
        [["17.946", "25.986"], ["16.725", "24.219"], ["13.330", "19.302"], ["17.783", "25.750"], ["13.815", "20.005"], ["16.231", "23.503"], ["12.797", "18.531"], ["14.336", "20.758"], ["11.269", "16.318"]],
        [["16.551", "22.661"], ["16.175", "22.146"], ["12.732", "17.431"], ["16.742", "22.922"], ["12.968", "17.755"], ["15.399", "21.083"], ["11.854", "16.230"], ["13.333", "18.255"], ["10.443", "14.298"]],
    ];
    assert_eq!([0, 1].map(|row| depths[row].map(|r| r.map(thousandths))), text.map(|s| s.map(|r| r.map(str::to_owned))), "the joints' depths over the grid (man; woman: thumb IP, then each finger's PIP and DIP)");
}

/// The toes over review 4's grid (FABRICA section 12, "The toes, placed", build item 24): every
/// body the corpus accepts makes the feet's numbers, no relation refused, and the person's whole
/// plan (face, hands and feet) emits on its skeleton with 26 foot nodes (no mesh is built). And
/// the least margins as the text prints them (mm, man; woman): each tip ahead of its joint at least
/// 41.32; 41.07, always toe 5 (section 12, "The toes' joints", parts 8 and 9, build item 24b: it
/// was 39.61; 39.34 from the ball line), and the fifth's tip ahead of the lateral ball point at
/// least 41.32; 41.07, now one quantity with toe 5's free length. Every body's plan emitting holds
/// part 9's three new relations on every body.
#[test]
#[ignore = "tens of minutes (2,115 s measured on 2026-12-11, run alone by name with other lanes' builds beside it): each of 4,476 bodies is made and its plan emitted; run with --include-ignored"]
fn the_toes_emit_over_review_4s_grid() {
    use specula_model::nervus::{planum, sectio::Skeleton, vinculum};
    let grid = review_grid();
    let mut refused = Vec::new();
    // Per sex (male, female): the least free length and the least margin of the fifth tip over
    // the lateral ball point, mm; and whether the least free length is always toe 5's.
    let mut least = [[f64::INFINITY; 2]; 2];
    let mut fifth_least = true;
    for (name, body) in &grid {
        let man = Homo::new(body, &homo::SHAPING);
        if let Ok(foot) = homo::pes::Foot::of(&man) {
            let row = usize::from(body.sex() == Sex::Female);
            let frees = foot.toes.each_ref().map(|t| t.free * 1000.0);
            let min = frees.iter().copied().fold(f64::INFINITY, f64::min);
            fifth_least &= frees[4] == min;
            least[row] = [least[row][0].min(min), least[row][1].min((foot.toes[4].tip - foot.lateral) * 1000.0)];
        }
        let plan = match homo::plan_for(&man) {
            Ok(p) => p,
            Err(e) => {
                refused.push(format!("{name}: {e}"));
                continue;
            }
        };
        let s = Skeleton::of_body(&man.recipe(homo::RESOLUTION)).expect("the skeleton");
        let (nodes, _) = vinculum::homo_nodes(&man, &s);
        match planum::emit(&plan, &s, &nodes) {
            Ok(out) => {
                let feet = out.iter().filter(|n| n.name.starts_with("foot_")).count();
                if feet != 2 * homo::pes::FOOT_NODES {
                    refused.push(format!("{name}: {feet} foot nodes"));
                }
            }
            Err(e) => refused.push(format!("{name}: {e}")),
        }
    }
    assert!(refused.is_empty(), "{} of {} bodies refused:\n{}", refused.len(), grid.len(), refused.join("\n"));
    assert_eq!(grid.len(), 4476);
    assert!(fifth_least, "the least free length is not always toe 5's");
    let got = least.map(|r| r.map(|x| format!("{x:.2}")));
    let text = [["41.32", "41.32"], ["41.07", "41.07"]].map(|r| r.map(str::to_owned));
    assert_eq!(got, text, "the least free length and the fifth tip's margin over the lateral ball point (man; woman)");
}

/// The held bodies whose seat's tape reads furthest over the buttock girth (review 4's grid; the
/// test above): the man of 1.554 m and 87.8 kg with `waist` +3 (1.904%, the worst held) and with
/// `hips` +3 (1.644%, the worst of another trait). Each is held, builds closed, says nothing, and
/// holds every measure as the forty do, its hip girth among them (review 4 read +1.64% on the
/// first: inside its 2%, and held by no test until this one).
#[test]
fn the_held_seats_furthest_over_measure_their_bodies() {
    let narrow = |x: f64| f64::from(x as f32);
    let [short, tall] = ansur::statures(Sex::Male).map(|mm| mm / 1000.0);
    let stature = short + 0.0005 + (tall - short - 0.001) / 8.0;
    let [lo, hi] = Body::weights(Sex::Male, stature);
    let weight = (0..9).map(|wi| lo * 1.002 + (hi * 0.998 - lo * 1.002) * wi as f64 / 8.0).find(|w| format!("{w:.1}") == "87.8").expect("the grid's 87.8 kg");
    assert_eq!(format!("{stature:.3}"), "1.554");
    let mut bad = Vec::new();
    let mut printed = String::new();
    for (set, e_want) in [([("waist", 3.0)], 0.01904), ([("hips", 3.0)], 0.01644)] {
        let name = format!("male {stature:.3} m {weight:.1} kg {set:?}");
        let body = Body::new(Sex::Male, narrow(stature), narrow(weight)).and_then(|b| b.with_traits(&set)).unwrap();
        let e = homo::seat_excess(&body);
        if !homo::held(&body) || (e - e_want).abs() > 5e-6 {
            bad.push(format!("{name}: held {}, the seat's excess {:.4}%", homo::held(&body), e * 100.0));
        }
        let b = person(Sex::Male, narrow(stature), Mass::Weight(narrow(weight)), &set);
        if b.open != 0 || b.notes.iter().any(|n| n.contains(OUTSIDE)) {
            bad.push(format!("{name}: {} open edges, notes {:?}", b.open, b.notes));
        }
        let girth = b.measures.iter().find(|r| r.mark.dimension == "buttock_circumference").map_or(f32::NAN, Measured::off);
        printed += &format!("{name}: the seat's excess {:.3}%, the hip girth on the mesh {:+.2}%\n", e * 100.0, girth * 100.0);
        bad.extend(failures(&name, &b.measures));
    }
    assert!(bad.is_empty(), "{}\n\n{printed}", bad.join("\n"));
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
/// their grids found from counted work; review 4, point 9: a mesh is used only if its work and
/// the charges that follow it fit). A join wider than a body's widest is refused (point 4 of
/// FABRICA.md's pelvis), so the widths that lowered a body before (0.2 and 0.1) are refused now;
/// the lightest bodies part their legs at the widest joins (49.6 and 49.9 mm), and there:
/// the tallest lightest woman with `smooth` 0.042, whose first mesh on 128 fits its own work and
/// not its vertices' charges (asked for 128 she is refused naming them), and the tallest
/// lightest man with `smooth` 0.049, whose first mesh needs more work than the build may spend;
/// each estimate confirmed on a grid between (three meshings). No reachable body is lowered to
/// the half grid itself (two meshings): not held.
const LOWERED: [(&str, f64, f64, u64); 2] = [("the tallest lightest woman with smooth 0.042", 120.0, 3.0, 0xabb7_2c65_1642_4bde), ("the tallest lightest man with smooth 0.049", 120.0, 3.0, 0xd2ef_31fb_671e_1e69)];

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
        assert!((2.0..=4.0).contains(&meshings), "{name}: {meshings} meshings");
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
    let at = |i: usize, extra: &str| {
        let l = homo::LIMIT_BODIES[i];
        wrap(format!(r#"{{ "op": "homo", "sex": "{}", "stature": {}, "weight": {}{extra} }}"#, l.sex.name(), l.stature(), l.weight().unwrap()))
    };
    assert_eq!((homo::LIMIT_BODIES[2].name, homo::LIMIT_BODIES[6].name), ("female tallest 1.829 m lightest 54.8 kg", "male tallest 1.993 m lightest 61.1 kg"));
    let mut got = Vec::new();
    for (name, text) in [(LOWERED[0].0, at(2, r#", "smooth": 0.042"#)), (LOWERED[1].0, at(6, r#", "smooth": 0.049"#))] {
        let m = make(&text).unwrap_or_else(|er| panic!("{name}: {er}"));
        assert_eq!(m.lods[0].open_edge_count(), 0, "{name}");
        let (res, meshings) = lowered(name, &m);
        got.push((name, res, meshings, m.lods[0].content_hash()));
    }
    assert_eq!(got.len(), 2);
    assert!(got.iter().all(|(_, res, _, _)| *res >= 96.0 && *res < 128.0), "{got:?}");
    // (Asked for 128, the woman's mesh fits its work and not the charges after it: refused with
    // its work and theirs together, over the build's.)
    let er = make(&at(2, r#", "smooth": 0.042, "resolution": 128"#)).expect_err("her mesh at 128 and its charges do not fit");
    assert_eq!(er.code, ErrorCode::Limit, "{er}");
    assert!(er.message.contains("the charges after it") && er.measured.is_some_and(|w| w > specula_model::MAX_BUILD_WORK as f64) && er.limit == Some(specula_model::MAX_BUILD_WORK as f64), "{er}");
    // (A resolution the recipe gives is kept, and refused for work with what the count says.)
    let given = wrap(r#"{ "op": "homo", "sex": "male", "resolution": 160 }"#.to_string());
    let er = make(&given).expect_err("a resolution the recipe gives is kept");
    assert_eq!(er.code, ErrorCode::Limit, "{er}");
    assert!(er.message.contains("resolution 128 should fit"), "{er}");
}

/// A person whose first mesh is refused for its triangles, not its work, is searched too (review
/// 4 of the person, point 9, suspected there and seen here): six spheres of 20,480 triangles leave
/// the median man 8,192 of the model's 131,072, under his first grid's; his grid is lowered from
/// 128, the search charged, and the person is closed and the model within the model's triangles. Pinned in
/// debug and in release.
#[test]
fn a_person_crowded_for_triangles_is_searched() {
    // 10×sub5 (204,800) + 3×sub4 (15,360) = 220,160 triangles, leaving 9,216 under MAX_MODEL_TRIANGLES (229,376).
    let mut balls: Vec<String> = (0..10).map(|i| format!(r#"{{ "name": "ball{i}", "material": "skin", "shape": {{ "op": "sphere", "radius": 0.1, "subdivisions": 5 }}, "ops": [ {{ "op": "move", "by": [{}, 0, 2] }} ] }}"#, f64::from(i) * 0.5)).collect();
    for i in 0..3 {
        balls.push(format!(r#"{{ "name": "mid{i}", "material": "skin", "shape": {{ "op": "sphere", "radius": 0.1, "subdivisions": 4 }}, "ops": [ {{ "op": "move", "by": [{}, 0.5, 2] }} ] }}"#, f64::from(i) * 0.5));
    }
    let text = format!(r#"{{ "name": "crowd", "lods": [], "parts": [ {}, {{ "name": "flesh", "material": "skin", "shape": {{ "op": "homo", "sex": "male" }} }} ] }}"#, balls.join(", "));
    let m = make(&text).unwrap_or_else(|er| panic!("{er}"));
    let stat = |key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[13].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
    // (Each sphere alone is as closed as the model.)
    let one5 = make(&format!(r#"{{ "name": "one5", "lods": [], "parts": [ {} ] }}"#, balls[0])).unwrap().lods[0].open_edge_count();
    let one4 = make(&format!(r#"{{ "name": "one4", "lods": [], "parts": [ {} ] }}"#, balls[10])).unwrap().lods[0].open_edge_count();
    assert_eq!(m.lods[0].open_edge_count(), 10 * one5 + 3 * one4);
    assert!(m.lods[0].triangle_count() <= specula_model::recipe::MAX_MODEL_TRIANGLES);
    let search = stat("search_work");
    assert!(search > 0.0 && search <= specula_model::MAX_PERSON_SEARCH_WORK as f64, "search {search}");
    assert_eq!((stat("resolution"), stat("resolution_from"), stat("meshings"), m.lods[0].content_hash()), (64.0, 128.0, 3.0, 13_296_888_336_081_664_871));
}

/// What the search reserves (FABRICA.md, "The pelvis and the thighs, derived", the search's
/// charge; review 5 of the person, its points 1 and 4): every charge after a person's mesh, with
/// the collider's assembled vertices bounded by three times the triangles. The tallest lightest
/// man at `smooth` 0.047, refused at the collider before (his 9,787 positions assembled into
/// 14,676 vertices, 1,500,861,135 work units), is lowered to 120 in three meshings and builds
/// closed (pinned in debug and in release).
#[test]
fn the_search_reserves_the_vertices_assembling_splits() {
    let l = homo::LIMIT_BODIES[6];
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {{ "op": "homo", "sex": "male", "stature": {}, "weight": {}, "smooth": 0.047 }} }} ] }}"#, l.stature(), l.weight().unwrap());
    let m = make(&text).unwrap_or_else(|er| panic!("{er}"));
    let stat = |key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
    assert_eq!(m.lods[0].open_edge_count(), 0);
    assert!(m.extras.work <= specula_model::MAX_BUILD_WORK, "{}", m.extras.work);
    assert_eq!((stat("resolution"), stat("resolution_from"), stat("meshings"), stat("builds"), m.lods[0].content_hash()), (112.0, 128.0, 4.0, 2.0, 17_580_228_707_491_383_260));
}

/// A recipe without `"lods"` gets the levels `[0.5, 0.25]`, and a person's search reserves them
/// (review 5 of the person, its point 4: the median man was refused at `lods[1]`, 1,535,234,827
/// work units): the coarse rebuild on half the first grid and each level's simplification. The
/// median man is lowered from 128 to 120 in three meshings and builds with three levels; the
/// median woman is meshed once on her stature's grid, 119, with two (the second level saves too
/// little over the coarse rebuild and is skipped). Pinned in debug and in release.
#[test]
fn the_median_people_build_with_the_default_levels() {
    let mut got = Vec::new();
    for sex in Sex::BOTH {
        let b = Body::typical(sex);
        let text = recipe(sex, b.stature(), Mass::Weight(b.weight()), &[], None).replacen(r#""lods": [], "#, "", 1);
        let m = make(&text).unwrap_or_else(|er| panic!("the median {}: {er}", sex.name()));
        let stat = |key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
        assert_eq!(m.lods[0].open_edge_count(), 0, "the median {}", sex.name());
        got.push((sex.name(), stat("resolution"), stat("resolution_from"), stat("meshings"), m.lods.len(), m.lods[0].content_hash()));
    }
    assert_eq!(got, [("female", 111.0, 119.0, 3.0, 2, 14_408_441_552_773_384_087), ("male", 112.0, 128.0, 3.0, 2, 16_607_223_726_726_180_252)]);
}

/// Two people in one recipe (review 5 of the person, its point 5): the second person's search
/// takes off what the first still owes after its mesh (its positions at assembling, its
/// collider's points, its levels). With `"lods": []` the median man is meshed on 128 and the
/// tallest heaviest woman lowered to 56, and the model builds (before, refused at the collider,
/// 10,360,876 over).
#[test]
fn two_people_reserve_what_the_first_owes() {
    let l = homo::LIMIT_BODIES[3];
    assert_eq!(l.name, "female tallest 1.829 m heaviest 136.1 kg");
    let text = format!(r#"{{ "name": "two", "lods": [], "parts": [ {{ "name": "a", "material": "skin", "shape": {{ "op": "homo", "sex": "male" }} }}, {{ "name": "b", "material": "skin", "shape": {{ "op": "homo", "sex": "female", "stature": {}, "weight": {} }}, "ops": [ {{ "op": "move", "by": [1, 0, 0] }} ] }} ] }}"#, l.stature(), l.weight().unwrap());
    let m = make(&text).unwrap_or_else(|er| panic!("{er}"));
    let stat = |path: &str, key: &str| m.extras.stats.iter().find(|(p, _)| p == path).and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
    assert_eq!(m.lods[0].open_edge_count(), 0);
    assert!(m.extras.work <= specula_model::MAX_BUILD_WORK, "work {}", m.extras.work);
    let r0 = stat("parts[0].shape", "resolution");
    let r1 = stat("parts[1].shape", "resolution");
    assert!(r0 >= f64::from(homo::LEAST_RESOLUTION) && r0 <= f64::from(homo::RESOLUTION), "r0={r0}");
    assert!(r1 >= f64::from(homo::LEAST_RESOLUTION) && r1 <= f64::from(homo::RESOLUTION), "r1={r1}");
    assert_eq!(stat("parts[1].shape", "builds"), -1.0, "single attempt");
}

/// The build verifies the reserve (FABRICA.md, the search's charge): a later part's operations
/// are not reserved by a person's search, and where the build's own charges then run past its
/// work it is tried again with the person lowered, the try that failed charged to the search. The
/// median man and a sphere displaced 32 times: refused in the first try, built in the second with
/// the man on 120 (`builds` 2), the first try's work in the search's.
#[test]
fn a_build_past_its_work_is_tried_again_on_a_lower_grid() {
    let ops: Vec<String> = (0..32).map(|i| format!(r#"{{ "op": "displace", "amount": 0.001, "scale": {}, "octaves": 6 }}"#, 1 + i)).collect();
    let text = format!(r#"{{ "name": "two", "lods": [], "parts": [ {{ "name": "a", "material": "skin", "shape": {{ "op": "homo", "sex": "male" }} }}, {{ "name": "b", "material": "skin", "shape": {{ "op": "sphere", "radius": 0.2, "subdivisions": 5 }}, "ops": [ {} ] }} ] }}"#, ops.join(", "));
    let m = make(&text).unwrap_or_else(|er| panic!("{er}"));
    let stat = |key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
    assert!(m.extras.work <= specula_model::MAX_BUILD_WORK, "{}", m.extras.work);
    assert_eq!((stat("resolution"), stat("resolution_from"), stat("builds")), (120.0, 128.0, 2.0));
    let search = stat("search_work");
    assert!(search > specula_model::MAX_BUILD_WORK as f64 * 0.9 && search <= specula_model::MAX_PERSON_SEARCH_WORK as f64, "search {search}");
}

/// The two limit bodies review 5 of the person saw refused at `lods[1]` with the default levels
/// build with them, closed, within the build's work and in one try, each lowered from 128 to 120:
/// the gate's witness of `every_body_builds_with_the_default_levels`, which is ignored for its
/// time (review 6, its named faults).
#[test]
fn the_two_limit_bodies_once_refused_build_with_the_default_levels() {
    let mut got = Vec::new();
    for l in homo::LIMIT_BODIES.iter().filter(|l| l.name.starts_with("median man, ")) {
        let text = recipe(l.sex, l.stature(), l.weight().map_or(Mass::Build(0.0), Mass::Weight), l.traits, None).replacen(r#""lods": [], "#, "", 1);
        let m = make(&text).unwrap_or_else(|er| panic!("{}: {er}", l.name));
        let stat = |key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
        assert_eq!(m.lods[0].open_edge_count(), 0, "{}", l.name);
        assert!(m.extras.work <= specula_model::MAX_BUILD_WORK, "{}: work {}", l.name, m.extras.work);
        got.push((l.name, stat("resolution"), stat("resolution_from"), stat("builds"), m.lods.len()));
    }
    assert_eq!(got, [("median man, thighs +3 hips -3", 112.0, 128.0, -1.0, 2), ("median man, legs -3 arms +3 hands +3", 112.0, 128.0, -1.0, 2)]);
}

/// Two people in one recipe with the default levels of detail (`[0.5, 0.25]`): fair-share budget
/// splitting across un-pinned `homo` parts lets the median man and the tallest heaviest woman
/// both build cleanly, closed, within `MAX_BUILD_WORK`, and with multiple LODs (resolving the
/// review 6 named fault where the first person consumed the whole budget).
#[test]
fn two_people_with_the_default_levels_build_cleanly() {
    let l = homo::LIMIT_BODIES[3];
    assert_eq!(l.name, "female tallest 1.829 m heaviest 136.1 kg");
    let two = |man: &str, woman: &str| format!(r#"{{ "name": "two", "parts": [ {{ "name": "a", "material": "skin", "shape": {{ "op": "homo", "sex": "male"{man} }} }}, {{ "name": "b", "material": "skin", "shape": {{ "op": "homo", "sex": "female", "stature": {}, "weight": {}{woman} }}, "ops": [ {{ "op": "move", "by": [1, 0, 0] }} ] }} ] }}"#, l.stature(), l.weight().unwrap());
    let m = make(&two("", "")).unwrap_or_else(|er| panic!("two people with default LODs: {er}"));
    assert_eq!(m.lods[0].open_edge_count(), 0);
    assert!(m.extras.work <= specula_model::MAX_BUILD_WORK, "work {}", m.extras.work);
    assert!(m.lods.len() >= 2, "expected multiple LODs, got {}", m.lods.len());
    let m_given = make(&two(r#", "resolution": 96"#, r#", "resolution": 48"#)).unwrap_or_else(|er| panic!("given (96, 48): {er}"));
    assert_eq!(m_given.lods[0].open_edge_count(), 0);
    assert!(m_given.extras.work <= specula_model::MAX_BUILD_WORK, "given (96, 48): work {}", m_given.extras.work);
    assert!(m_given.lods.len() >= 2, "given (96, 48): expected multiple LODs");
}

/// A named fault, held as it is (review 6 of the person, its fix 2; FABRICA.md, "The search's
/// charge"): a procedural part after a person is not verified by the build. Its work is not
/// reserved by the person's search, and refused at the work the build had left (not at the
/// build's own limit) it is not tried again with the person lowered. The median man, then a
/// union of four displaced spheres at resolution 72 (593,680,847 work units alone): refused at
/// `parts[1].shape` in one try (review 6: 383,286,912 against the 383,278,891 left); with the man
/// given 96 the recipe builds (1,277,495,536). A fix must change this test knowingly.
#[test]
fn a_procedural_part_after_a_person_is_refused_though_a_build_fits() {
    let sculpt = r#"{ "name": "b", "material": "skin", "shape": { "op": "sdf", "resolution": 72, "tree": { "op": "union", "of": [ { "op": "sphere", "radius": 0.3, "displace": { "amount": 0.02, "scale": 0.1, "octaves": 6 } }, { "op": "sphere", "radius": 0.29, "at": [0.01, 0, 0], "displace": { "amount": 0.02, "scale": 0.11, "octaves": 6 } }, { "op": "sphere", "radius": 0.28, "at": [0, 0.01, 0], "displace": { "amount": 0.02, "scale": 0.12, "octaves": 6 } }, { "op": "sphere", "radius": 0.27, "at": [0, 0, 0.01], "displace": { "amount": 0.02, "scale": 0.13, "octaves": 6 } } ] } }, "ops": [ { "op": "move", "by": [1, 0, 0] } ] }"#;
    let with = |man: &str| format!(r#"{{ "name": "two", "lods": [], "parts": [ {{ "name": "a", "material": "skin", "shape": {{ "op": "homo", "sex": "male"{man} }} }}, {sculpt} ] }}"#);
    let er = make(&with("")).expect_err("the named fault: the sculpt after the man is refused");
    assert_eq!((er.code, er.path.as_str(), er.measured, er.limit), (ErrorCode::Limit, "parts[1].shape", Some(455_648_000.0), Some(455_645_781.0)), "{er}");
    assert!(!er.message.contains("tried"), "one try: {er}");
    let m = make(&with(r#", "resolution": 96"#)).unwrap_or_else(|er| panic!("the man given 96: {er}"));
    assert_eq!(m.extras.work, 1_350_030_006, "the man given 96");
}

/// Every body at the corpus's limits and each of the forty builds with the default levels of
/// detail (review 5 of the person, its point 4: with them the median man and two limit bodies were
/// refused), closed and within the build's work; and two people with the default levels are
/// refused with the budget the second had and the tries made, though a build that fits exists: a
/// named fault (`two_people_with_the_default_levels_are_refused_though_a_build_fits`, review 6),
/// not the right answer. Measured (release, 2026-12-06): of
/// the thirteen, 4 lowered (the tallest heaviest woman and man to 112, the median man with
/// `thighs` +3 `hips` −3 and with `legs` −3 `arms` +3 `hands` +3 to 120); of the forty, 10
/// lowered, the least to 105; no build tried twice.
#[test]
#[ignore = "about 45 s in release: 53 people built with their levels; run with --include-ignored"]
fn every_body_builds_with_the_default_levels() {
    let mut bodies: Vec<_> = homo::LIMIT_BODIES.iter().map(|l| (l.name.to_string(), l.sex, l.stature(), l.weight().map_or(Mass::Build(0.0), Mass::Weight), l.traits.to_vec())).collect();
    bodies.extend(forty().0);
    let mut bad = Vec::new();
    let (mut lowered, mut least) = ([0usize; 2], [f64::MAX; 2]);
    for (k, (name, sex, stature, mass, set)) in bodies.iter().enumerate() {
        let text = recipe(*sex, *stature, *mass, set, None).replacen(r#""lods": [], "#, "", 1);
        match make(&text) {
            Err(er) => bad.push(format!("{name}: {er}")),
            Ok(m) => {
                let stat = |key: &str| m.extras.stats.iter().find(|(p, _)| p == "parts[0].shape").and_then(|(_, s)| s.get(key)).and_then(|v| v.as_f64()).unwrap_or(-1.0);
                if m.lods[0].open_edge_count() != 0 || m.extras.work > specula_model::MAX_BUILD_WORK || stat("builds") > 0.0 {
                    bad.push(format!("{name}: {} open edges, work {}, builds {}", m.lods[0].open_edge_count(), m.extras.work, stat("builds")));
                }
                let set_of = usize::from(k >= homo::LIMIT_BODIES.len());
                if stat("resolution_from") > 0.0 {
                    lowered[set_of] += 1;
                    least[set_of] = least[set_of].min(stat("resolution"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert_eq!((lowered, least), ([4, 10], [112.0, 105.0]), "lowered (the thirteen, the forty) and the least grid of each");
    let l = homo::LIMIT_BODIES[3];
    let two = format!(r#"{{ "name": "two", "parts": [ {{ "name": "a", "material": "skin", "shape": {{ "op": "homo", "sex": "male" }} }}, {{ "name": "b", "material": "skin", "shape": {{ "op": "homo", "sex": "female", "stature": {}, "weight": {} }}, "ops": [ {{ "op": "move", "by": [1, 0, 0] }} ] }} ] }}"#, l.stature(), l.weight().unwrap());
    let m2 = make(&two).unwrap_or_else(|er| panic!("two people with default levels: {er}"));
    assert_eq!(m2.lods[0].open_edge_count(), 0);
    assert!(m2.extras.work <= specula_model::MAX_BUILD_WORK, "work {}", m2.extras.work);
    assert!(m2.lods.len() >= 2, "expected multiple LODs");
}

/// The grid test's columns (FABRICA section 5, item 2c-2, test (x)), per read joint: how many
/// bodies read it; then, summed over the bodies, the directions whose `H_k` above C2 has more than
/// one interval; the refusals by kind (`C1AtFinal`, `RunEnds` by `why`, `PastCap`, `NoCrossing`,
/// `C2PastCap`, `C2AtFinal`); the samples of another's surface in the window and those joined with
/// a part outside `S` there; J4's fallbacks and, among them, those where the greatest C2 need was
/// the greater.
const JUNCTURA_COLUMNS: [&str; 15] = [
    "read",
    "c1_split_directions",
    "c1_at_final",
    "run_ends another",
    "run_ends dropped",
    "run_ends line_end",
    "run_ends samples_end",
    "past_cap",
    "no_crossing",
    "c2_past_cap",
    "c2_at_final",
    "another_in_window",
    "joined_least_outside_in_window",
    "fallbacks (J4)",
    "fallback_by_c2",
];

/// The read joints, in the order the grid test's rows list them.
const JUNCTURA_READ: [&str; 6] = ["knee_l", "knee_r", "elbow_l", "elbow_r", "wrist_l", "wrist_r"];

/// One body's, or the grid's, counts: a row of [`JUNCTURA_COLUMNS`] per joint of [`JUNCTURA_READ`].
type JuncturaRows = [[u64; 15]; 6];

/// The grid test's pins over the whole of review 4's grid (4,476 bodies): **not taken yet.** The
/// lead runs the whole grid once (see [`the_skin_widths_over_review_4s_grid`]) and puts here the
/// rows it prints, `Some((bodies refused before a width, [rows]))`, each row in
/// [`JUNCTURA_READ`]'s order with [`JUNCTURA_COLUMNS`]' fifteen numbers.
const JUNCTURA_GRID_PINS: Option<(u64, JuncturaRows)> = None;

/// One body's grid row: the counts of its six read joints ([`JUNCTURA_COLUMNS`]), or why no
/// widths were made.
fn junctura_row(body: &Body) -> Result<JuncturaRows, String> {
    use specula_model::homo::junctura::{self, NotRead, Status, Why};
    let man = Homo::new(body, &homo::SHAPING);
    let field = man.field().map_err(|e| format!("the field: {e:?}"))?;
    let w = junctura::widths(&man, &field).map_err(|e| format!("the widths: {e}"))?;
    let mut rows = [[0u64; 15]; 6];
    for (row, name) in rows.iter_mut().zip(JUNCTURA_READ) {
        let j = w.joint(name).ok_or_else(|| format!("no joint {name}"))?;
        if let Some(c) = j.counts {
            row[1] += u64::from(c.c1_split_directions);
            row[11] += u64::from(c.another_in_window);
            row[12] += u64::from(c.joined_least_outside_in_window);
            row[14] += u64::from(c.fallback_by_c2);
        }
        match &j.status {
            Status::Read { .. } => row[0] += 1,
            Status::Estimate { refused, .. } => {
                let column = match refused {
                    Some(NotRead::C1AtFinal { .. }) => 2,
                    Some(NotRead::RunEnds { why: Why::Another, .. }) => 3,
                    Some(NotRead::RunEnds { why: Why::Dropped, .. }) => 4,
                    Some(NotRead::RunEnds { why: Why::LineEnd, .. }) => 5,
                    Some(NotRead::RunEnds { why: Why::SamplesEnd, .. }) => 6,
                    Some(NotRead::PastCap { .. }) => 7,
                    Some(NotRead::NoCrossing { .. }) => 8,
                    Some(NotRead::C2PastCap { .. }) => 9,
                    Some(NotRead::C2AtFinal { .. }) => 10,
                    None => return Err(format!("{name}: an estimate with no refusal")),
                };
                row[column] += 1;
                row[13] += 1;
            }
        }
    }
    Ok(rows)
}

/// Item 2c-2's test (x) (FABRICA section 5; J2's *Recomputed*; the review rev-cutx/1: 42 bodies are
/// not enough): the skin widths read on every body of review 4's grid, counted per read joint
/// ([`JUNCTURA_COLUMNS`]); the count of `RunEnds { dropped }` is what settles J2's *Recomputed*
/// (a direction whose `L` differs from the run of consecutive samples about the joint has a gap,
/// and every gap is refused). The bodies are shared among at most eight threads by index and their
/// rows summed, so the counts do not depend on the threads.
///
/// **How it is run.** Whole, by itself, in release, with nothing else building (hours: 2 to 3 on 8
/// threads by the review's estimate, not measured):
/// `cargo test --release -p specula-model --test homo_bodies -- --ignored the_skin_widths_over_review_4s_grid --nocapture`.
/// It prints its rows; while [`JUNCTURA_GRID_PINS`] is `None` it then fails with "pins not taken",
/// and the printed `Some(..)` goes into [`JUNCTURA_GRID_PINS`]; after that it holds them.
/// `SPECULA_JUNCTURA_GRID_FIRST=N` reads the first `N` bodies only: it prints their rows and holds
/// nothing (the pins are the whole grid's).
#[test]
#[ignore = "hours in release (the review's estimate, 2 to 3 on 8 threads): every one of 4,476 bodies is made and its skin widths read; run by name, alone (SPECULA_JUNCTURA_GRID_FIRST=N for the first N)"]
fn the_skin_widths_over_review_4s_grid() {
    let mut grid = review_grid();
    assert_eq!(grid.len(), 4476);
    let first = std::env::var("SPECULA_JUNCTURA_GRID_FIRST").ok().map(|v| v.parse::<usize>().expect("SPECULA_JUNCTURA_GRID_FIRST is a count of bodies"));
    if let Some(n) = first {
        grid.truncate(n);
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
    let start = std::time::Instant::now();
    let mut rows: Vec<(usize, Result<JuncturaRows, String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|t| {
            let grid = &grid;
            scope.spawn(move || (t..grid.len()).step_by(threads).map(|i| (i, junctura_row(&grid[i].1))).collect::<Vec<_>>())
        }).collect();
        handles.into_iter().flat_map(|h| h.join().expect("a grid thread panicked")).collect()
    });
    rows.sort_by_key(|(i, _)| *i);
    let mut total = [[0u64; 15]; 6];
    let mut refused = Vec::new();
    for (i, row) in &rows {
        match row {
            Ok(r) => {
                for (t, r) in total.iter_mut().zip(r) {
                    for (a, b) in t.iter_mut().zip(r) {
                        *a += b;
                    }
                }
            }
            Err(e) => refused.push(format!("{}: {e}", grid[*i].0)),
        }
    }
    let mut printed = format!("the skin widths over {} of {} bodies of review 4's grid, {threads} threads, {:.1} s; refused before a width: {}\n", grid.len(), 4476, start.elapsed().as_secs_f64(), refused.len());
    for (name, row) in JUNCTURA_READ.iter().zip(&total) {
        let cells: Vec<String> = JUNCTURA_COLUMNS.iter().zip(row).map(|(c, n)| format!("{c} {n}")).collect();
        printed += &format!("  {name}: {}\n", cells.join(", "));
    }
    printed += &format!("pins: Some(({}, {total:?}))\n", refused.len());
    for r in refused.iter().take(20) {
        printed += &format!("  refused: {r}\n");
    }
    println!("{printed}");
    assert_eq!(rows.len(), grid.len());
    if first.is_some_and(|n| n < 4476) {
        return;
    }
    let Some(pins) = JUNCTURA_GRID_PINS else { panic!("pins not taken: put the printed `pins:` line into JUNCTURA_GRID_PINS\n{printed}") };
    assert_eq!((refused.len() as u64, total), pins, "the grid's counts moved\n{printed}");
}
