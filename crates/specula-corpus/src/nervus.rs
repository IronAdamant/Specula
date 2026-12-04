//! The corpus's numbers on the nerve's record (docs/design/NERVUS.md, "The number record"): a
//! body's dimensions, a row's numbers and a frame's lengths as [`Reading`]s with their bounds, the
//! instruments that read them, and each instrument's calibration cases (listed in the registry,
//! `specula_model::nervus::REGISTRY`, and run by the gate).
//!
//! **Where the bounds come from.** The table's numbers are printed to six significant digits
//! (`examen corpus tables`, `num`): each is off from what was computed from the survey's files
//! by at most half a unit of its sixth digit, at most 5e-6 of itself, and by 1e-9 where it is
//! printed as zero or past twelve decimals ([`printed`]). A number computed from the rows carries
//! that for each coefficient times what it multiplies, and its own arithmetic's rounding. A
//! frame's lengths are geometry on the frame's points: only the rounding of the arithmetic.
//! None of this is how far a person is from the rows: that is the rows' spread, a number of its
//! own ([`spread`]).

use crate::ansur::{self, Sex, TRAIT_COUNT};
use crate::body::Body;
use crate::frame::{Frame, Joint, Side};
use crate::inertia::{distance, P3};
use specula_core::numerus::{not_measured, up, Case, Instrument, Measured, Reading, Unit, U};

/// A body's length from the table's rows ([`Body::measure`]).
pub static DIMENSION: Instrument = Instrument::new(
    "corpus.dimension",
    Unit::M,
    "the survey's rows at a body's stature, weight and traits",
    "each coefficient as printed is within 5e-6 of itself and 1e-9 of the fit; the bound is that times each input, summed, with the sum's rounding (32 u of the terms) and the step to metres",
);

/// A row's own numbers: a length's mean, its spread about the line on stature, the line's value
/// at a stature ([`mean`], [`spread`], [`line`]).
pub static ROW: Instrument = Instrument::new(
    "corpus.row",
    Unit::M,
    "one row of the survey's table",
    "each number as printed is within 5e-6 of itself and 1e-9 of what was computed; on the line, the slope times the stature's own bound is added, and the arithmetic's rounding",
);

/// A length along a frame's joints ([`length`], [`stature`]).
pub static LENGTH: Instrument = Instrument::new(
    "frame.length",
    Unit::M,
    "a frame's joints",
    "the rounding of the arithmetic only: (8 + 2k) u of the length along k segments; an ankle's height above its sole 16 u of the height, the largest coordinate, the foot and the heel-to-ankle line",
);

/// How far a number as the table prints it may be from what was computed: 5e-6 of itself (half
/// a unit of the sixth significant digit, with the 3e-11 that the printed number may be under
/// the computed one), and 1e-9 for a number printed as zero (under 1e-9) or to twelve decimals.
pub fn printed(x: f64) -> f64 {
    5.00003e-6 * x.abs() + 1.0e-9
}

fn from(sex: Sex) -> String {
    format!("corpus {}", sex.name())
}

/// Whether the row at `index` is a length (all are, but weight and age).
fn is_length(name: &str) -> bool {
    name != "weight" && name != "age"
}

/// A body's length named `name`, metres ([`DIMENSION`]).
pub fn dimension(body: &Body, name: &str) -> Measured {
    let Some(row) = ansur::row(body.sex(), name) else { return not_measured(format!("the table has no dimension named {name}")) };
    if !is_length(name) {
        return not_measured(format!("{name} is not measured: it is what the body was made with"));
    }
    let (s, w, z) = body.inputs();
    let mut abs = row.c[0].abs() + (row.c[1] * s).abs() + (row.c[2] * w).abs();
    let mut inputs = 1.0 + s.abs() + w.abs();
    for k in 0..TRAIT_COUNT {
        abs += (row.t[k] * z[k]).abs();
        inputs += z[k].abs();
    }
    let mm = body.dimension(name).unwrap_or(f64::NAN);
    // Each printed coefficient's error times its input; the sum of at most 17 terms; then
    // the division by 1000 (one rounding of the result).
    let e_mm = up(5.00003e-6 * abs + 1.0e-9 * inputs + 32.0 * U * abs, 3);
    let m = mm / 1000.0;
    DIMENSION.within(m, up(up(e_mm / 1000.0, 1) + up(m.abs() * U, 1), 1), from(body.sex()))
}

fn row_of(sex: Sex, name: &str) -> Result<&'static ansur::Row, specula_core::numerus::NotMeasured> {
    match ansur::row(sex, name) {
        Some(r) if is_length(name) => Ok(r),
        Some(_) => Err(specula_core::numerus::NotMeasured::new(format!("{name} is not a length"))),
        None => Err(specula_core::numerus::NotMeasured::new(format!("the table has no dimension named {name}"))),
    }
}

/// The mean of the people measured for the length `name`, metres ([`ROW`]).
pub fn mean(sex: Sex, name: &str) -> Measured {
    let row = row_of(sex, name)?;
    let m = row.mean / 1000.0;
    ROW.within(m, up(up(printed(row.mean) / 1000.0, 1) + up(m.abs() * U, 1), 1), from(sex))
}

/// How far people of one stature are spread about the line for the length `name` (one standard
/// error), metres ([`ROW`]).
pub fn spread(sex: Sex, name: &str) -> Measured {
    let row = row_of(sex, name)?;
    let m = row.see / 1000.0;
    ROW.within(m, up(up(printed(row.see) / 1000.0, 1) + up(m.abs() * U, 1), 1), from(sex))
}

/// What people of `stature` have of the length `name` on average, metres: the row's line on
/// stature, computed as [`ansur::Row::at_stature`] is (`(a + b × 1000 S) / 1000`), its bound the
/// printing of `a` and `b`, the slope times the stature's own bound, and the rounding ([`ROW`]).
pub fn line(sex: Sex, name: &str, stature: &Reading) -> Measured {
    let row = row_of(sex, name)?;
    if stature.unit() != Unit::M {
        return not_measured("a stature is a length");
    }
    let s = stature.value();
    let s_mm = s * 1000.0;
    let mm = row.at_stature(s_mm);
    let m = mm / 1000.0;
    let Some(e_s) = stature.error() else {
        return Reading::estimate(m, Unit::M, from(sex));
    };
    // In millimetres: a's printing; b's printing times the stature (with its bound); b times the
    // stature's bound; the rounding of 1000 S, b × that and the sum (4 u of the terms).
    let s_far = up(s_mm.abs() + up(1000.0 * e_s, 1), 1);
    let e_mm = up(printed(row.a) + up(printed(row.b) * s_far, 1) + up(row.b.abs() * 1000.0 * e_s, 2) + 4.0 * U * (row.a.abs() + (row.b * s_mm).abs()), 3);
    ROW.within(m, up(up(e_mm / 1000.0, 1) + up(m.abs() * U, 1), 1), from(sex))
}

/// A path along a frame's joints that a length is taken on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Path {
    /// Straight between two joints.
    Between(Joint, Joint),
    /// Along the spine, pelvis to neck ([`Frame::trunk`]).
    Trunk,
    /// Wrist to fingertip by way of the knuckle ([`Frame::hand`]).
    Hand(Side),
    /// Heel to toe by way of the ball ([`Frame::foot`]).
    Foot(Side),
    /// The ankle above its sole ([`Frame::ankle_height`]).
    AnkleHeight(Side),
}

impl Path {
    /// The length as the frame computes it.
    pub fn value(self, frame: &Frame) -> f64 {
        match self {
            Path::Between(a, b) => distance(frame.at(a), frame.at(b)),
            Path::Trunk => frame.trunk(),
            Path::Hand(side) => frame.hand(side),
            Path::Foot(side) => frame.foot(side),
            Path::AnkleHeight(side) => frame.ankle_height(side),
        }
    }

    fn points(self, frame: &Frame) -> Vec<P3> {
        match self {
            Path::Between(a, b) => vec![frame.at(a), frame.at(b)],
            Path::Trunk => frame.spine().to_vec(),
            Path::Hand(side) => [Joint::Wrist(side), Joint::Knuckle(side), Joint::Fingertip(side)].map(|j| frame.at(j)).to_vec(),
            Path::Foot(side) => [Joint::Heel(side), Joint::Ball(side), Joint::Toe(side)].map(|j| frame.at(j)).to_vec(),
            Path::AnkleHeight(side) => [Joint::Ankle(side), Joint::Heel(side), Joint::Ball(side)].map(|j| frame.at(j)).to_vec(),
        }
    }
}

fn len3(a: P3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// A length along a frame, metres ([`LENGTH`]). A distance's differences are each one rounding
/// of an exact difference, its squares, sum and root four more: within 5 u of itself; a path of k
/// segments adds k for its sum: (8 + 2k) u of the length covers both with room. An ankle's height
/// projects the ankle on the heel-to-ball line: the projected point is off by the rounding of
/// the heel's coordinates and of the line's parameter (8 u of the heel-to-ankle line over the
/// foot's length, times the foot): 16 u of each of the height, the largest coordinate, the foot
/// and the heel-to-ankle line covers it.
pub fn length(frame: &Frame, path: Path) -> Measured {
    let pts = path.points(frame);
    if pts.iter().flatten().any(|x| !x.is_finite()) {
        return not_measured("a joint of the frame is not a finite point");
    }
    let v = path.value(frame);
    let e = match path {
        Path::AnkleHeight(_) => {
            let (ankle, heel, ball) = (pts[0], pts[1], pts[2]);
            let reach = pts.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
            let foot = len3([ball[0] - heel[0], ball[1] - heel[1], ball[2] - heel[2]]);
            let to_ankle = len3([ankle[0] - heel[0], ankle[1] - heel[1], ankle[2] - heel[2]]);
            up(16.0 * U * (v + reach + foot + to_ankle), 3)
        }
        _ => {
            let k = (pts.len() - 1) as f64;
            up((8.0 + 2.0 * k) * U * v, 2)
        }
    };
    LENGTH.within(v, e, "a frame")
}

/// A frame's stature as [`Frame::stature`] gives it, on the record: the two legs (each the
/// ankle's height, the shank and the thigh) averaged, the trunk and the neck to the top of the
/// head, summed by the record's arithmetic in the order the frame sums them.
pub fn stature(frame: &Frame) -> Measured {
    let leg = |side: Side| -> Measured {
        length(frame, Path::AnkleHeight(side))?.add(&length(frame, Path::Between(Joint::Ankle(side), Joint::Knee(side)))?)?.add(&length(frame, Path::Between(Joint::Knee(side), Joint::Hip(side)))?)
    };
    leg(Side::Left)?.add(&leg(Side::Right)?)?.scale(0.5)?.add(&length(frame, Path::Trunk)?)?.add(&length(frame, Path::Between(Joint::Neck, Joint::Vertex))?)
}

// ── calibration ──────────────────────────────────────────────────────────────────────────

/// The lengths every row of the table has, by name (all but weight and age).
fn lengths() -> impl Iterator<Item = &'static str> {
    ansur::names().iter().copied().filter(|n| is_length(n))
}

/// The bodies the identities are held on: plain and with traits, at three statures.
fn bodies(sex: Sex) -> Vec<(String, Body)> {
    let mut out = vec![("typical".to_owned(), Body::typical(sex))];
    for (stature, build) in [(1.55, -1.0), (1.70, 0.0), (1.82, 2.0)] {
        let Ok(plain) = Body::with_build(sex, stature, build) else { continue };
        let mut traited = plain.clone();
        for (k, (name, _)) in ansur::traits().iter().enumerate().skip(1) {
            traited = traited.clone().with_trait(name, [1.2, -1.4, 0.7, -0.4, 1.1, -0.9][k % 6]).unwrap_or(traited);
        }
        out.push((format!("{stature} m build {build}"), plain));
        out.push((format!("{stature} m build {build} with traits"), traited));
    }
    out
}

/// The five parts that give the stature, floor to the top of the head, and that every person
/// measured adds up to (`ansur`'s identities).
const STATURE_PARTS: [&str; 5] = ["lateral_malleolus_height", "shank", "thigh", "trunk", "vertex_to_cervicale"];

fn sum(parts: impl IntoIterator<Item = Measured>) -> Measured {
    let mut it = parts.into_iter();
    let mut total = it.next().unwrap_or_else(|| not_measured("nothing to sum"))?;
    for p in it {
        total = total.add(&p?)?;
    }
    Ok(total)
}

/// [`DIMENSION`]'s cases. (1) The typical body of each sex is at the survey's mean stature and
/// weight, and a least-squares plane passes through the means: every length of it is the
/// row's mean, up to the printing of the mean, and of the stature's and weight's means it was
/// made at (times the plane's slopes). (2) On every body, plain or with traits, the five parts
/// from the floor to the top of the head add up to the body's stature exactly in the fit (each
/// person's parts add up, and fits are linear): the sum's bound, from the parts' bounds by the
/// record's arithmetic, must hold it with no allowance but the stature's step to metres.
pub fn dimension_cases() -> Vec<Case> {
    let mut out = Vec::new();
    for sex in Sex::BOTH {
        let typical = Body::typical(sex);
        let (s_row, w_row) = (ansur::row(sex, "stature").map_or(0.0, |r| r.mean), ansur::row(sex, "weight").map_or(0.0, |r| r.mean));
        for name in lengths() {
            let Some(row) = ansur::row(sex, name) else { continue };
            let allowance_mm = printed(row.mean) + row.c[1].abs() * printed(s_row) + row.c[2].abs() * printed(w_row);
            out.push(Case {
                name: format!("{} typical: {name}", sex.name()),
                reading: typical.measure(name),
                truth: row.mean / 1000.0,
                allowance: up(allowance_mm / 1000.0 + 2.0 * U * row.mean.abs() / 1000.0, 2),
                tight: 2.0e-5,
                why: "the plane passes through the means; the mean, the stature and the weight are printed to six digits".into(),
            });
        }
        for (what, body) in bodies(sex) {
            out.push(Case {
                name: format!("{} {what}: five parts give the stature", sex.name()),
                reading: sum(STATURE_PARTS.iter().map(|n| body.measure(n))),
                truth: body.stature(),
                allowance: up(2.0 * U * body.stature(), 1),
                tight: 1.0e-4,
                why: "each person's parts add up to the stature, and the fits are linear".into(),
            });
        }
    }
    out
}

/// [`ROW`]'s cases: the survey's own identities, which hold for every person and so for the
/// means and the lines (a sum or difference of rows is the row of the sum or difference), held
/// as the record's sum of the parts' readings less the whole's, against zero, with no allowance.
/// Means; lines at three statures; and the spread is held against the stature's own row, whose
/// spread about its own line is zero.
pub fn row_cases() -> Vec<Case> {
    let identities: [(&str, &[&str], &[&str]); 6] = [
        ("stature", &STATURE_PARTS, &[]),
        ("arm", &["upper_arm", "forearm"], &[]),
        ("thigh", &["hip_height"], &["knee_height"]),
        ("neck_link", &["tragion_height"], &["cervicale_height"]),
        ("subischial_leg", &["stature"], &["sitting_height"]),
        ("trunk", &["cervicale_height"], &["hip_height"]),
    ];
    let mut out = Vec::new();
    for sex in Sex::BOTH {
        for (whole, plus, minus) in identities {
            let of = |read: &dyn Fn(&str) -> Measured| -> Measured {
                let mut total = sum(plus.iter().map(|n| read(n)))?;
                for n in minus {
                    total = total.sub(&read(n)?)?;
                }
                total.sub(&read(whole)?)
            };
            out.push(Case {
                name: format!("{} mean: {whole} from its parts", sex.name()),
                reading: of(&|n| mean(sex, n)),
                truth: 0.0,
                allowance: 0.0,
                tight: 1.0e-4,
                why: "the row of a sum is the sum of the rows".into(),
            });
            for s in [1.5, 1.7, 1.9] {
                let Ok(stature) = ROW.exact(s, "a stature given") else { continue };
                out.push(Case {
                    name: format!("{} line at {s} m: {whole} from its parts", sex.name()),
                    reading: of(&|n| line(sex, n, &stature)),
                    truth: 0.0,
                    allowance: 0.0,
                    tight: 1.0e-4,
                    why: "the line of a sum is the sum of the lines".into(),
                });
            }
        }
        out.push(Case {
            name: format!("{} spread: stature about its own line", sex.name()),
            reading: spread(sex, "stature"),
            truth: 0.0,
            allowance: 0.0,
            tight: 1.0e-9,
            why: "stature on stature has no spread".into(),
        });
        if let Ok(stature) = ROW.exact(1.75, "a stature given") {
            out.push(Case {
                name: format!("{} line: stature at 1.75 m", sex.name()),
                reading: line(sex, "stature", &stature),
                truth: 1.75,
                allowance: 0.0,
                tight: 2.0e-5,
                why: "stature on stature is the stature".into(),
            });
        }
    }
    out
}

/// A frame with every joint at the origin but those given.
fn frame_with(points: &[(Joint, P3)]) -> Frame {
    let mut f = Frame::empty();
    for &(j, p) in points {
        f.set(j, p);
    }
    f
}

/// Turns a point about the Y axis then the X axis (by `dmath`): the turned frame's lengths are
/// the same, and its coordinates are no longer exact.
fn turned(p: P3, about_y: f64, about_x: f64) -> P3 {
    let (sy, cy) = specula_core::dmath::sin_cos_f64(about_y);
    let (sx, cx) = specula_core::dmath::sin_cos_f64(about_x);
    let q = [p[0] * cy + p[2] * sy, p[1], -p[0] * sy + p[2] * cy];
    [q[0], q[1] * cx - q[2] * sx, q[1] * sx + q[2] * cx]
}

/// [`LENGTH`]'s cases: frames whose lengths are known exactly. Paths of 3-4-5 steps in binary
/// fractions (every coordinate and length exact in floats: no allowance); the same turned by
/// two angles (each coordinate then off by at most 4 u of the frame's reach: two turns of two
/// products and a sum, with `dmath`'s sine and cosine within a step; the allowance is that at
/// both ends of every segment, 1.8 > √3 for the three coordinates); an ankle above a sole line
/// at a known height, level and turned; and a whole figure's stature, level and turned, which
/// runs the record's sum, average and projection together.
pub fn length_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let s = 0.125;
    // A spine of four segments of 3-4-5 triangles: 0.625 each, 2.5 in all.
    let spine = [[0.0, 0.0, 0.0], [3.0 * s, 4.0 * s, 0.0], [3.0 * s, 8.0 * s, 3.0 * s], [0.0, 12.0 * s, 3.0 * s], [0.0, 12.0 * s + 5.0 * s, 3.0 * s]];
    let joints = [Joint::Pelvis, Joint::Waist, Joint::Ribs, Joint::Chest, Joint::Neck];
    for (turn, (ay, ax)) in [(false, (0.0, 0.0)), (true, (0.7, -0.4))] {
        let place = |p: P3| if turn { turned(p, ay, ax) } else { p };
        let frame = frame_with(&joints.iter().zip(spine).map(|(&j, p)| (j, place([p[0], p[1] + 1.0, p[2]]))).collect::<Vec<_>>());
        let reach = 2.75;
        let moved = |segments: f64| if turn { up(segments * 2.0 * 1.8 * 4.0 * U * reach, 2) } else { 0.0 };
        let name = if turn { "turned" } else { "level" };
        out.push(Case { name: format!("trunk of four 3-4-5 steps, {name}"), reading: length(&frame, Path::Trunk), truth: 4.0 * 5.0 * s, allowance: moved(4.0), tight: 1.0e-12, why: "four segments of 0.625".into() });
        out.push(Case { name: format!("one 3-4-5 step, {name}"), reading: length(&frame, Path::Between(Joint::Pelvis, Joint::Waist)), truth: 5.0 * s, allowance: moved(1.0), tight: 1.0e-12, why: "a segment of 0.625".into() });
        // An ankle 0.0625 above a sole line along +Z, a quarter of the way along a foot of 0.25.
        let left = Side::Left;
        let foot = frame_with(&[(Joint::Heel(left), place([0.1, 0.0, 0.0])), (Joint::Ball(left), place([0.1, 0.0, 0.25])), (Joint::Ankle(left), place([0.1, 0.0625, 0.0625]))]);
        out.push(Case {
            name: format!("an ankle above its sole, {name}"),
            reading: length(&foot, Path::AnkleHeight(left)),
            truth: 0.0625,
            allowance: if turn { up(3.0 * 2.0 * 1.8 * 4.0 * U * 0.3, 2) } else { 0.0 },
            tight: 1.0e-12,
            why: "the ankle stands square above the sole line".into(),
        });
    }
    // A whole figure in binary fractions: legs of 1 (ankle 0.0625 above the sole, shank 0.5,
    // thigh 0.4375), a trunk of four steps of 0.125, the neck to the top of the head 0.25: 1.75.
    for (turn, (ay, ax)) in [(false, (0.0, 0.0)), (true, (-1.1, 0.3))] {
        let place = |p: P3| if turn { turned(p, ay, ax) } else { p };
        let mut points = Vec::new();
        for (side, x) in [(Side::Left, 0.125), (Side::Right, -0.125)] {
            for (j, p) in [(Joint::Heel(side), [x, 0.0, 0.0]), (Joint::Ball(side), [x, 0.0, 0.25]), (Joint::Ankle(side), [x, 0.0625, 0.0625]), (Joint::Knee(side), [x, 0.5625, 0.0625]), (Joint::Hip(side), [x, 1.0, 0.0625])] {
                points.push((j, place(p)));
            }
        }
        for (k, j) in [Joint::Pelvis, Joint::Waist, Joint::Ribs, Joint::Chest, Joint::Neck].into_iter().enumerate() {
            points.push((j, place([0.0, 1.0 + 0.125 * k as f64, 0.0625])));
        }
        points.push((Joint::Vertex, place([0.0, 1.75, 0.0625])));
        let frame = frame_with(&points);
        out.push(Case {
            name: format!("a figure's stature, {}", if turn { "turned" } else { "level" }),
            reading: stature(&frame),
            truth: 1.75,
            // Eleven segments, each end moved by the turn's rounding (as above).
            allowance: if turn { up(11.0 * 2.0 * 1.8 * 4.0 * U * 1.8, 2) } else { 0.0 },
            tight: 1.0e-12,
            why: "legs of 1, a trunk of 0.5, the neck to the top of the head 0.25".into(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_measures_its_lengths_on_the_record() {
        let body = Body::typical(Sex::Female);
        let r = body.measure("stature").unwrap();
        assert_eq!(r.by(), Some("corpus.dimension"));
        assert!((r.value() - body.stature()).abs() < 1e-9);
        assert!(r.error().unwrap() > 0.0 && r.error().unwrap() < 2e-5);
        assert!(body.measure("weight").is_err());
        assert!(body.measure("tail_length").is_err());
    }

    #[test]
    fn every_case_holds() {
        for (name, cases, instrument) in [("dimension", dimension_cases(), &DIMENSION), ("row", row_cases(), &ROW), ("length", length_cases(), &LENGTH)] {
            assert!(!cases.is_empty(), "{name}");
            for c in &cases {
                if let Err(why) = c.check(instrument) {
                    panic!("{why}");
                }
            }
        }
    }
}
