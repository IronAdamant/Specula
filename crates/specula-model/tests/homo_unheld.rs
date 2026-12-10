//! What the person (`homo`) is not held to, by number (docs/design/FABRICA.md, "What the person
//! is held to, and what it is not"). The median man and woman are built as `homo_bodies.rs` builds
//! them and read by `Homo::unheld`: the measures of the corpus no test of the person holds (the
//! head's height and the cheek bones, the neck's base, the hand, the shoulders' girth, the crotch
//! lengths, the foot and the malleoli), references where the corpus takes nothing (the fingers,
//! the upper arm under the shoulder, the knee, the calf's depth) and readings with no corpus
//! number at all (where the buttocks, the chest and the shoulder blades lie against the waist).
//!
//! **What is asserted:** each reading is the row this file pins for it, within a tenth of a
//! point (a reading with no corpus number, within a millimetre), so that none moves unseen; a
//! corpus measure pinned as out of its tolerance fails when it comes within it (the slice that
//! mends it moves its row knowingly), and one pinned as within fails when it leaves it; and the
//! design page carries every row as this file writes it. None of it is a tolerance the person is
//! held to: `Homo::marks` and `homo::held` are unchanged.
//!
//! The same measures over the bodies at the corpus's limits, the worst of each, are rows of the
//! page too (`the_limit_bodies_worst_unheld_measures`).
//!
//! Also here, by number, what a picture check could not identify (FABRICA.md, the same section):
//! which part holds the cells a build says are thinner than a cell, and what the pair of prongs
//! in front of the median woman's shin in her left side view is.

use std::collections::BTreeMap;

use specula_corpus::{Body, Sex};
use specula_model::homo::{self, Homo, Kind, Measured, Surface};
use specula_model::{build, BuildParams, Model, Style};
use specula_core::json::Json;

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

fn make(text: &str) -> Model {
    let s = style();
    let lib = BTreeMap::new();
    build(text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) }).unwrap_or_else(|e| panic!("{e}"))
}

fn recipe(shape: &str) -> String {
    format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#)
}

/// The median body of a sex (the survey's mean stature at build 0), as a recipe reads it.
fn median(sex: Sex) -> (Body, String) {
    let stature = f64::from(Body::typical(sex).stature() as f32);
    let body = Body::with_build(sex, stature, 0.0).unwrap();
    (body, format!(r#"{{ "op": "homo", "sex": "{}", "stature": {stature}, "build": 0 }}"#, sex.name()))
}

/// One median person built: posed and with its arms hanging, its person and its build's answer.
struct Built {
    homo: Homo,
    model: Model,
    posed: Surface,
    hanging: Surface,
}

fn built(sex: Sex) -> Built {
    let (body, shape) = median(sex);
    let model = make(&recipe(&shape));
    let down = make(&recipe(&shape.replace(" }", r#", "arms": 0 }"#)));
    let posed = Surface::new(&model.lods[0].positions, &model.lods[0].indices);
    let hanging = Surface::new(&down.lods[0].positions, &down.lods[0].indices);
    Built { homo: Homo::new(&body, &homo::SHAPING), model, posed, hanging }
}

/// A row as the design page has it: measure, dimension, body (cm), mesh (cm), off, and what it
/// should meet (a corpus measure), what it is read against (a reference) or the reading alone.
fn row(kind: Kind, r: &Measured) -> String {
    let (lo, hi) = r.mark.tolerance;
    match kind {
        Kind::Corpus => {
            let state = if r.holds() { "within" } else { "out" };
            format!("| {} | {} | {:.1} | {:.1} | {:+.1}% | {:+.1}% to {:+.1}% | {state} |", r.mark.what, r.mark.dimension, r.mark.want * 100.0, r.got * 100.0, r.off() * 100.0, lo * 100.0, hi * 100.0)
        }
        Kind::Reference => format!("| {} | {} (a reference) | {:.1} | {:.1} | {:+.1}% | none | reference |", r.mark.what, r.mark.dimension, r.mark.want * 100.0, r.got * 100.0, r.off() * 100.0),
        Kind::Reading => format!("| {} | none | | {:.1} | | none | reading |", r.mark.what, r.got * 100.0),
    }
}

/// The pinned readings: who, what, and its share off (a corpus measure or a reference) or its
/// reading in metres (a reading), with whether a corpus measure is out of what it should meet.
/// Moved only by a slice that changes the person, knowingly.
const PINS: &[(&str, &str, f32, bool)] = &[
    ("median man", "head height, vertex to menton", -0.4920, true),
    ("median man", "bizygomatic breadth (at the tragion's height)", -0.0600, true),
    ("median man", "neck girth at its base", 0.0590, true),
    ("median man", "hand length (wrist centre to fingertip)", -0.0090, false),
    ("median man", "hand breadth (at the knuckles)", 0.0120, false),
    ("median man", "hand girth (at the knuckles)", 0.0090, false),
    ("median man", "fingers' breadth halfway from the knuckles to the tip", -0.0860, false),
    ("median man", "fingers' thickness halfway from the knuckles to the tip", -0.6340, false),
    ("median man", "shoulder girth (arms hanging)", 0.0560, true),
    ("median man", "crotch length, front of the waist to the back", -0.1020, true),
    ("median man", "crotch length, behind", -0.2020, true),
    ("median man", "buttocks behind the small of the back", 0.0040, false),
    ("median man", "chest in front of the waist", 0.0080, false),
    ("median man", "shoulder blades behind the small of the back", 0.0080, false),
    ("median man", "upper arm girth under the shoulder (a fifth down the bone)", 0.0090, false),
    ("median man", "knee girth at the knee joint", -0.0250, false),
    ("median man", "calf depth (front to back) at the calf station", 0.0040, false),
    ("median man", "foot length", 0.0020, false),
    ("median man", "foot breadth", 0.0760, true),
    ("median man", "ankle breadth (malleoli)", 0.1680, true),
    ("median woman", "head height, vertex to menton", -0.4690, true),
    ("median woman", "bizygomatic breadth (at the tragion's height)", -0.1890, true),
    ("median woman", "neck girth at its base", 0.0640, true),
    ("median woman", "hand length (wrist centre to fingertip)", 0.0180, true),
    ("median woman", "hand breadth (at the knuckles)", 0.0150, false),
    ("median woman", "hand girth (at the knuckles)", 0.0170, false),
    ("median woman", "fingers' breadth halfway from the knuckles to the tip", -0.0670, false),
    ("median woman", "fingers' thickness halfway from the knuckles to the tip", -0.6420, false),
    ("median woman", "shoulder girth (arms hanging)", 0.0750, true),
    ("median woman", "crotch length, front of the waist to the back", -0.1620, true),
    ("median woman", "crotch length, behind", -0.2390, true),
    ("median woman", "buttocks behind the small of the back", 0.0100, false),
    ("median woman", "chest in front of the waist", 0.0170, false),
    ("median woman", "shoulder blades behind the small of the back", 0.0170, false),
    ("median woman", "upper arm girth under the shoulder (a fifth down the bone)", 0.0230, false),
    ("median woman", "knee girth at the knee joint", 0.0020, false),
    ("median woman", "calf depth (front to back) at the calf station", 0.0070, false),
    ("median woman", "foot length", -0.0020, false),
    ("median woman", "foot breadth", 0.1460, true),
    ("median woman", "ankle breadth (malleoli)", 0.1820, true),
];

/// The design page whose section the rows are.
const PAGE: &str = include_str!("../../../docs/design/FABRICA.md");

/// The median man's and woman's unheld measures read what they are pinned at, each corpus
/// measure on its side of its tolerance, and the page carries every row.
#[test]
fn the_person_is_not_yet_held_to_these() {
    let mut bad = Vec::new();
    let mut table = String::new();
    let mut seen = 0;
    for (who, b) in ["median man", "median woman"].into_iter().zip(people()) {
        let unheld = b.homo.unheld();
        let marks: Vec<_> = unheld.iter().map(|u| u.mark.clone()).collect();
        let read = homo::measure(&marks, &b.posed, Some(&b.hanging));
        assert_eq!(read.len(), unheld.len(), "{who}: every unheld measure is read");
        table += &format!("{who}:\n");
        for (u, r) in unheld.iter().zip(&read) {
            let line = row(u.kind, r);
            table += &format!("{line}\n");
            if !PAGE.contains(line.as_str()) {
                bad.push(format!("{who}: the page has not the row {line}"));
            }
            let now = if u.kind == Kind::Reading { r.got } else { r.off() };
            let Some(&(_, _, pinned, out)) = PINS.iter().find(|p| p.0 == who && p.1 == u.mark.what) else {
                bad.push(format!("{who}: {} is pinned nowhere (now {now:+.4})", u.mark.what));
                continue;
            };
            seen += 1;
            if (now - pinned).abs() > 0.001 {
                bad.push(format!("{who}: {} reads {now:+.4}, pinned at {pinned:+.4}: move its row knowingly", u.mark.what));
            }
            if u.kind == Kind::Corpus && r.holds() == out {
                bad.push(format!("{who}: {} is {} its tolerance now: move its row knowingly", u.mark.what, if r.holds() { "within" } else { "out of" }));
            }
        }
    }
    if seen != PINS.len() {
        bad.push(format!("{} pins, {seen} read: a pin names no measure", PINS.len()));
    }
    assert!(bad.is_empty(), "{}\n\n{table}", bad.join("\n"));
}

/// The two median people, built once for every test here.
fn people() -> &'static [Built; 2] {
    static PEOPLE: std::sync::OnceLock<[Built; 2]> = std::sync::OnceLock::new();
    PEOPLE.get_or_init(|| [built(Sex::Male), built(Sex::Female)])
}

/// The pinned ratios (FABRICA.md's table of the sexes): what, the corpus's and the built
/// person's, each to three decimals.
const RATIOS: &[(&str, f32, f32)] = &[
    ("stature (as posed) (stature), man over woman", 1.079, 1.078),
    ("shoulder breadth (bideltoid_breadth), man over woman", 1.133, 1.139),
    ("chest breadth (chest_breadth), man over woman", 1.075, 1.072),
    ("chest depth (chest_depth), man over woman", 1.026, 1.023),
    ("chest girth (chest_circumference), man over woman", 1.118, 1.043),
    ("waist breadth (waist_breadth), man over woman", 1.089, 1.086),
    ("waist depth (waist_depth), man over woman", 1.116, 1.114),
    ("waist girth (waist_circumference), man over woman", 1.093, 1.091),
    ("hip breadth (hip_breadth), man over woman", 0.977, 0.978),
    ("buttock depth (buttock_depth), man over woman", 1.055, 1.058),
    ("hip girth (buttock_circumference), man over woman", 0.998, 1.000),
    ("leg length (crotch height) (crotch_height), man over woman", 1.081, 1.083),
    ("thigh girth (thigh_circumference), man over woman", 1.015, 1.015),
    ("knee girth (lower thigh) (lower_thigh_circumference), man over woman", 1.021, 1.02),
    ("calf girth (calf_circumference), man over woman", 1.051, 1.051),
    ("ankle girth (ankle_circumference), man over woman", 1.063, 1.052),
    ("upper-arm girth (biceps_circumference_flexed), man over woman", 1.172, 1.171),
    ("forearm girth (forearm_circumference_flexed), man over woman", 1.174, 1.176),
    ("wrist girth (wrist_circumference), man over woman", 1.136, 1.144),
    ("neck girth (neck_circumference), man over woman", 1.206, 1.205),
    ("head breadth (head_breadth), man over woman", 1.044, 1.039),
    ("head length (head_length), man over woman", 1.051, 1.05),
    ("head girth (head_circumference), man over woman", 1.024, 1.016),
    ("arm, shoulder joint to fingertip (upper_arm + forearm + hand), man over woman", 1.085, 1.078),
    ("head height, vertex to menton (sitting_height - eye_height_sitting + menton_sellion_length), man over woman", 1.065, 1.017),
    ("bizygomatic breadth (at the tragion's height) (bizygomatic_breadth), man over woman", 1.066, 1.236),
    ("neck girth at its base (neck_circumference_base), man over woman", 1.171, 1.165),
    ("hand length (wrist centre to fingertip) (hand), man over woman", 1.067, 1.038),
    ("hand breadth (at the knuckles) (hand_breadth), man over woman", 1.129, 1.126),
    ("hand girth (at the knuckles) (hand_circumference), man over woman", 1.138, 1.13),
    ("shoulder girth (arms hanging) (shoulder_circumference), man over woman", 1.146, 1.125),
    ("crotch length, front of the waist to the back (crotch_length_omphalion), man over woman", 1.002, 1.074),
    ("crotch length, behind (crotch_length_posterior_omphalion), man over woman", 1.041, 1.091),
    ("foot length (foot_length), man over woman", 1.101, 1.106),
    ("foot breadth (foot_breadth_horizontal), man over woman", 1.099, 1.031),
    ("ankle breadth (malleoli) (bimalleolar_breadth), man over woman", 1.115, 1.103),
    ("man: shoulder breadth over hip breadth", 1.476, 1.53),
    ("man: chest breadth over waist breadth", 0.887, 0.884),
    ("man: hip breadth over waist breadth", 1.059, 1.05),
    ("man: buttock depth over waist depth", 1.034, 1.035),
    ("man: chest depth over waist depth", 1.068, 1.064),
    ("man: shoulder girth (arms hanging) over hip girth", 1.156, 1.221),
    ("woman: shoulder breadth over hip breadth", 1.273, 1.314),
    ("woman: chest breadth over waist breadth", 0.898, 0.896),
    ("woman: hip breadth over waist breadth", 1.18, 1.167),
    ("woman: buttock depth over waist depth", 1.093, 1.09),
    ("woman: chest depth over waist depth", 1.161, 1.158),
    ("woman: shoulder girth (arms hanging) over hip girth", 1.007, 1.085),
];

/// How the sexes differ, by number: for every measure the person is held to and every corpus
/// measure it is not, the man's over the woman's on the corpus and on the built people; and within
/// each sex the outline's ratios (shoulders over hips, chest over waist, hips over waist, the
/// seat's depth over the waist's). Pinned to three decimals; the page carries every row.
#[test]
fn the_sexes_differ_by_these_ratios() {
    let [man, woman] = people();
    let read = |b: &Built| {
        let mut marks = b.homo.marks();
        marks.extend(b.homo.unheld().into_iter().filter(|u| u.kind == Kind::Corpus).map(|u| u.mark));
        homo::measure(&marks, &b.posed, Some(&b.hanging))
    };
    let (m, w) = (read(man), read(woman));
    let mut rows = Vec::new();
    for (a, b) in m.iter().zip(&w) {
        assert_eq!(a.mark.what, b.mark.what);
        rows.push((format!("{} ({}), man over woman", a.mark.what, a.mark.dimension), a.mark.want / b.mark.want, a.got / b.got));
    }
    let by = |r: &[Measured], what: &str| r.iter().find(|x| x.mark.what == what).map(|x| (x.mark.want, x.got)).unwrap();
    for (who, r) in [("man", &m), ("woman", &w)] {
        for (top, bottom) in [("shoulder breadth", "hip breadth"), ("chest breadth", "waist breadth"), ("hip breadth", "waist breadth"), ("buttock depth", "waist depth"), ("chest depth", "waist depth"), ("shoulder girth (arms hanging)", "hip girth")] {
            let (a, b) = (by(r, top), by(r, bottom));
            rows.push((format!("{who}: {top} over {bottom}"), a.0 / b.0, a.1 / b.1));
        }
    }
    let mut bad = Vec::new();
    let mut table = String::new();
    for (what, corpus, mesh) in &rows {
        let line = format!("| {what} | {corpus:.3} | {mesh:.3} | {:+.1}% |", (mesh / corpus - 1.0) * 100.0);
        table += &format!("{line}\n");
        if !PAGE.contains(line.as_str()) {
            bad.push(format!("the page has not the row {line}"));
        }
        match RATIOS.iter().find(|p| p.0 == what) {
            Some(&(_, c, b)) if (c - corpus).abs() <= 0.0015 && (b - mesh).abs() <= 0.0015 => {}
            Some(p) => bad.push(format!("{what}: {corpus:.3} and {mesh:.3}, pinned at {:.3} and {:.3}", p.1, p.2)),
            None => bad.push(format!("{what}: pinned nowhere ({corpus:.3}, {mesh:.3})")),
        }
    }
    assert!(bad.is_empty(), "{}\n\n{table}", bad.join("\n"));
}

/// The stats of a build's one shape (its `thin_cells` and where), as its answer gives them.
fn thin(m: &Model) -> (u64, Option<Json>, f64) {
    let st = m.extras.stats.iter().map(|(_, j)| j).find(|j| j.get("resolution").is_some()).expect("a shape's stats");
    (st.get("thin_cells").and_then(Json::as_u64).unwrap_or(0), st.get("thin_at").cloned(), st.get("resolution").and_then(Json::as_f64).unwrap())
}

/// Which part holds the cells the median people's builds say are thinner than a cell
/// (FABRICA.md, "What the person is held to, and what it is not", item (i)). The mesher keeps only
/// the box round them, so this is told by building the same body at the same resolution again
/// with a part left out (which can move the grid, since the bounds move): as built, the man has 6
/// (one box from a foot to a hand) and the woman 10; without the soles every one starts at the
/// height of the hands, between a cell under the fingertips and a cell over the knuckles; without
/// the hands the woman has none.
#[test]
fn the_cells_thinner_than_a_cell_are_the_hands() {
    for (b, built_count) in people().iter().zip([6, 10]) {
        let (count, _, res) = thin(&b.model);
        let tip = b.homo.frame.at(specula_corpus::Joint::Fingertip(specula_corpus::Side::Left));
        let knuckle = b.homo.frame.at(specula_corpus::Joint::Knuckle(specula_corpus::Side::Left));
        let cell = b.model.extras.stats.iter().find_map(|(_, j)| j.get("cell_m").and_then(Json::as_f64)).unwrap();
        let without = |drop: &dyn Fn(&mut Homo)| {
            let mut h = b.homo.clone();
            drop(&mut h);
            let (n, at, _) = thin(&make(&recipe(&h.recipe(res as u32).to_string())));
            let y = |i: usize| at.as_ref().and_then(|a| a.as_array()?[i].as_array()?[1].as_f64()).unwrap_or(0.0);
            (n, y(0), y(1))
        };
        let same = without(&|_| {});
        let no_soles = without(&|h| h.bones.retain(|x| x.name != "sole_l"));
        let said = format!("{:?}: {count} thin cells at resolution {res}; again {same:?}; without the soles {no_soles:?}; fingertip y {:.3}, knuckle y {:.3}, cell {cell}", b.homo.body().sex(), tip[1], knuckle[1]);
        assert_eq!((count, same.0), (built_count, built_count), "{said}");
        assert!(no_soles.0 > 0 && no_soles.1 >= tip[1] - cell && no_soles.2 <= knuckle[1] + 2.0 * cell, "{said}");
        if b.homo.body().sex() == Sex::Female {
            assert_eq!(without(&|h| h.bones.retain(|x| x.name != "hand_l")).0, 0, "{said}");
        }
    }
}

/// The pair of prongs in front of the median woman's shin in her left side view
/// (`woman_clay_side_left.png` of the picture check: camera at (5.894, 0.811, 0) looking at
/// (2, 0.811, 0), 25° high, 1024 pixels square, the woman at x = +2 and the man at x = −2, both
/// facing +Z): in the rows where they are (730 to 760) nothing of hers reaches left of her shin's
/// edge, and the man's toes, 7.9 m from the camera, reach 25 pixels further: the prongs are his.
#[test]
fn the_prongs_by_the_womans_knee_are_the_mans_toes() {
    let [man, woman] = people();
    // (tan 12.5°, half the camera's 25° height, as a number: no platform float maths here.)
    let (eye, tan) = ([5.894f32, 0.811, 0.0], 0.221_694_67f32);
    let pixel = |p: [f32; 3], at_x: f32| {
        let d = [p[0] + at_x - eye[0], p[1] - eye[1], p[2] - eye[2]];
        let depth = -d[0];
        let (sx, sy) = (-d[2] / (depth * tan), d[1] / (depth * tan));
        ((sx + 1.0) * 512.0, (1.0 - sy) * 512.0)
    };
    let band = |(_, y): (f32, f32)| (730.0..=760.0).contains(&y);
    let leftmost = |s: &Surface, at_x: f32| s.positions.iter().map(|p| pixel(*p, at_x)).filter(|q| band(*q)).fold(f32::MAX, |m, q| m.min(q.0));
    let (hers, his_px) = (leftmost(&woman.posed, 2.0), leftmost(&man.posed, -2.0));
    let inside = |(x, y): (f32, f32)| (445.0..=480.0).contains(&x) && band((x, y)) && x < hers;
    let his: Vec<[f32; 3]> = man.posed.positions.iter().filter(|p| inside(pixel(**p, -2.0))).copied().collect();
    let (lo, hi) = his.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])]));
    let said = format!("her leftmost pixel in rows 730 to 760: {hers:.1}; his {his_px:.1}; his vertices left of hers there: {}, from {lo:?} to {hi:?}", his.len());
    // Hers ends at her shin (about pixel 476); his reach 25 pixels further, and every one of his
    // there is a toe: within 4 cm of the ground, 12 cm or more in front of his middle.
    assert!(hers > 470.0 && his_px < 455.0 && !his.is_empty() && hi[1] < 0.04 && lo[2] > 0.12, "{said}");
}

/// The bodies at the corpus's limits (`homo::LIMIT_BODIES`), each built at the shape's own
/// defaults as `homo_bodies.rs` builds them, read by `Homo::unheld`: for each corpus measure and
/// reference the worst share off over the thirteen and whose it is, for each reading its least and
/// greatest. The page carries every row as written here (to a tenth of a point and a millimetre),
/// so none moves unseen.
#[test]
fn the_limit_bodies_worst_unheld_measures() {
    let mut worst = BTreeMap::<&str, (Kind, f32, f32, f32, &str)>::new();
    let mut order = Vec::new();
    for l in &homo::LIMIT_BODIES {
        let stature = f64::from(l.stature() as f32);
        let mass = l.weight().map_or("\"build\": 0".to_string(), |w| format!("\"weight\": {}", f64::from(w as f32)));
        let traits: Vec<String> = l.traits.iter().map(|(n, v)| format!("\"{n}\": {v}")).collect();
        let shape = format!(r#"{{ "op": "homo", "sex": "{}", "stature": {stature}, {mass}, "traits": {{ {} }} }}"#, l.sex.name(), traits.join(", "));
        let model = make(&recipe(&shape));
        let down = make(&recipe(&shape.replace(" } }", r#" }, "arms": 0 }"#)));
        let posed = Surface::new(&model.lods[0].positions, &model.lods[0].indices);
        let hanging = Surface::new(&down.lods[0].positions, &down.lods[0].indices);
        let h = Homo::new(&l.body().unwrap(), &homo::SHAPING);
        let unheld = h.unheld();
        let read = homo::measure(&unheld.iter().map(|u| u.mark.clone()).collect::<Vec<_>>(), &posed, Some(&hanging));
        for (u, r) in unheld.iter().zip(&read) {
            let now = if u.kind == Kind::Reading { r.got } else { r.off() };
            let e = worst.entry(u.mark.what).or_insert_with(|| {
                order.push(u.mark.what);
                (u.kind, now, now, now, l.name)
            });
            e.2 = e.2.min(now);
            e.3 = e.3.max(now);
            if u.kind != Kind::Reading && now.abs() > e.1.abs() {
                (e.1, e.4) = (now, l.name);
            }
        }
    }
    let mut bad = Vec::new();
    let mut table = String::new();
    for what in order {
        let (kind, w, lo, hi, who) = worst[what];
        let line = match kind {
            Kind::Reading => format!("| {what} | reading | {:.1} to {:.1} cm | |", lo * 100.0, hi * 100.0),
            _ => format!("| {what} | {} | {:+.1}% to {:+.1}% | {:+.1}%, {who} |", if kind == Kind::Corpus { "corpus" } else { "reference" }, lo * 100.0, hi * 100.0, w * 100.0),
        };
        table += &format!("{line}\n");
        if !PAGE.contains(line.as_str()) {
            bad.push(format!("the page has not the row {line}"));
        }
    }
    assert!(bad.is_empty(), "{}\n\n{table}", bad.join("\n"));
}
