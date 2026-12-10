//! The head-height gauge, asked layer (FABRICA section 11, "The head-height gauge", HG1 to HG6,
//! and "The gauge on the anchor: build item (L-b) made exact"; build item (i)).
//!
//! It reads the **asked** points of a person's nodes (the generator's numbers: the face's nodes as
//! `planum::emit` makes them, and the head bone's tail as the vertex), so it needs no head built,
//! no mesh and no field. Each row is one reading of one of the two instruments here, and the
//! numbers it is read against, each with its source, its sample where it has one, and its kind:
//!
//! - a **regression guard** ([`Kind::Guard`]) compares a number with what it was set from (H1 and
//!   H2 against the corpus, held at 1% with no floor; the four rows that are Kennedy's 1965 men by
//!   construction, L5, each read as a share of the body's own `V` against his share and held at
//!   [`GUARD_SHARE`]): it catches faults of the code and is **never evidence** about the face;
//! - a **reference** ([`Kind::Reference`]) is a measured mean or a design value the anchor is
//!   tested against (H4, and H5 as the L-b list gives it), held on none;
//! - **reported** ([`Kind::Reported`]): H3 against the survey's own eye height, `sitting_height −
//!   eye_height_sitting`, per body, held on none until request 16 is answered.
//!
//! The got layer (the built surface against the asked points, build item (j)) is not here: until a
//! head is built its readings are `not measured: the face is numbers only`.
//!
//! Heights are along the body's frame's `y` (+Y up) and depths along `z` (+Z forward), the frame
//! section 4 places the face in: a height of one asked point over another is their `y`s'
//! difference. The asked points pass through the skeleton's f32 frames, so a guard reads 0 only to
//! about 1e-7 m.
//!
//! Two assumptions, neither checked here:
//!
//! - the vertex is the head bone's tail. It is the point Kennedy's "top of head" names only if the
//!   head bone's up is the body's up with the Frankfurt plane level (FABRICA's assumption A6,
//!   unchecked);
//! - the 1950 sample's eye height to the inner canthus is the right eye's; it is read here on the
//!   left inner corner (`head.eye_l.inner`), by the face's symmetry.

use super::planum;
use super::sectio::Skeleton;
use super::vinculum::{self, Age, Bad, Count, Extension, Licence, Number, Sample, Sexes, Size, Source, Statistic};
use crate::homo::facies::{self, B10_YOUNG, B11_EYE, B11_MENTON, KENNEDY_TO_TOP, MANS_RATIO, MANS_ROW};
use crate::homo::Homo;
use specula_core::numerus::{not_measured, two_sum, up, Calibrated, Case, Dd, Instrument, Measured, Unit};
use specula_corpus::Sex;
use std::collections::BTreeMap;
use std::fmt;

/// One asked point's coordinate less another's along an axis of the body's frame ([`offset`]).
static OFFSET: Instrument = Instrument::new(
    "head.offset",
    Unit::M,
    "two asked points of a person's nodes (numbers; no head built)",
    "one point's coordinate less the other's along an axis of the body's frame, in f64; the difference's rounding is found exactly (TwoSum): exact when there is none",
);

/// The straight distance between two asked points ([`distance`]).
static DISTANCE: Instrument = Instrument::new(
    "head.distance",
    Unit::M,
    "two asked points of a person's nodes (numbers; no head built)",
    "the three differences exact (TwoSum), their squares, sum and root in double-double; the bound is the double-double's low part (what rounding it to f64 leaves) plus 2^-96 of the distance for the double-double's own error",
);

/// `a[axis] − b[axis]`, metres, read by [`OFFSET`]: exact in f64 when TwoSum leaves no rounding,
/// else within it. Not measured for a coordinate that is not a finite number.
pub fn offset(a: [f64; 3], b: [f64; 3], axis: usize, from: &str) -> Measured {
    let (x, y) = (a[axis], b[axis]);
    if !x.is_finite() || !y.is_finite() {
        return not_measured(format!("{from}: a coordinate is not a finite number"));
    }
    let (d, err) = two_sum(x, -y);
    OFFSET.within(d, err.abs(), from)
}

/// The straight distance from `a` to `b`, metres, read by [`DISTANCE`].
pub fn distance(a: [f64; 3], b: [f64; 3], from: &str) -> Measured {
    if a.iter().chain(&b).any(|x| !x.is_finite()) {
        return not_measured(format!("{from}: a coordinate is not a finite number"));
    }
    let sq = (0..3).fold(Dd::new(0.0), |acc, k| {
        let d = Dd::new(a[k]) - Dd::new(b[k]);
        acc + d * d
    });
    let r = sq.sqrt();
    // 2^-96: the double-double's own error is a few U² of the distance (U² = 2^-106); a hundred
    // times that is still under this.
    let e = if r.hi == 0.0 { 0.0 } else { up(r.lo.abs() + r.hi * two_to(-96), 2) };
    DISTANCE.within(r.hi, e, from)
}

/// 2^k, exactly.
fn two_to(k: i64) -> f64 {
    f64::from_bits(((k + 1023) as u64) << 52)
}

/// The instruments of this module with their cases: what the gate calibrates.
pub fn calibrated() -> &'static [Calibrated] {
    static LIST: [Calibrated; 2] = [Calibrated::new(&OFFSET, offset_cases), Calibrated::new(&DISTANCE, distance_cases)];
    &LIST
}

// ── what a row is read against ──────────────────────────────────────────────────────────────

/// What a number a row is read against is to the row (FABRICA section 11, (L-b)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The number the reading was set from: a regression guard, never evidence about the face.
    Guard,
    /// A measured mean or a design value the construction is tested against: held on none.
    Reference,
    /// Reported per body and held on none (H3, until request 16 is answered).
    Reported,
}

impl Kind {
    /// A word for the kind.
    pub fn code(self) -> &'static str {
        match self {
            Kind::Guard => "guard_by_construction",
            Kind::Reference => "reference",
            Kind::Reported => "reported",
        }
    }
}

/// A number a row is read against: its value (in the row's unit), source, sample and extension,
/// as a node's number carries them; its kind; and whether it is held, at what share (no floor:
/// the asked layer reads no mesh).
#[derive(Clone, Debug, PartialEq)]
pub struct Against {
    pub number: Number,
    pub kind: Kind,
    /// Held within this share of the number (H1, H2: 1%); `None`: held on none.
    pub held: Option<f64>,
    /// How it is made, where the number is not a printed value (a difference of two means, a
    /// scaling): empty for a value as printed.
    pub note: &'static str,
}

impl Against {
    /// Whether it may be shown as evidence about the construction: never for a guard.
    pub fn evidence(&self) -> bool {
        self.kind != Kind::Guard
    }
    /// The reading less the number (in the row's unit), or `None` when the reading is not one.
    pub fn departure(&self, reading: &Measured) -> Option<f64> {
        reading.as_ref().ok().map(|r| r.value() - self.number.value)
    }
    /// Whether a held number holds (its departure within its share, the reading's bound added);
    /// `None` when it is not held or the reading is not one.
    pub fn holds(&self, reading: &Measured) -> Option<bool> {
        let share = self.held?;
        let r = reading.as_ref().ok()?;
        Some(r.holds(self.number.value, share * self.number.value.abs()))
    }
}

/// One row of the gauge: its name, what it reads, the reading and what it is read against (none:
/// a pinned reading, read against nothing).
#[derive(Clone, Debug)]
pub struct Row {
    pub name: &'static str,
    pub quantity: &'static str,
    pub reading: Measured,
    pub against: Vec<Against>,
}

impl Row {
    /// The row as lines, millimetres (a ratio as itself): the reading, then each number with its
    /// kind and departure; a guard says it is not evidence.
    pub fn lines(&self) -> String {
        let scale = |u: Unit| if u == Unit::M { 1000.0 } else { 1.0 };
        let mut out = match &self.reading {
            Ok(r) => format!("{} {:.3}: {}\n", self.name, r.value() * scale(r.unit()), self.quantity),
            Err(why) => format!("{} not measured ({}): {}\n", self.name, why.why(), self.quantity),
        };
        for a in &self.against {
            let k = scale(a.number.unit);
            let dep = a.departure(&self.reading).map_or("-".to_owned(), |d| format!("{:+.3}", d * k));
            let held = match (a.held, a.holds(&self.reading)) {
                (Some(t), Some(true)) => format!(", held at {}%: holds", t * 100.0),
                (Some(t), _) => format!(", held at {}%: FAILS", t * 100.0),
                (None, _) => ", held on none".to_owned(),
            };
            let sample = a.number.sample.as_ref().map_or(String::new(), |s| format!(", {} {}", s.study, s.population));
            let what = if a.evidence() { "" } else { " (a regression guard, not evidence)" };
            let extension = a.number.extension.as_ref().map_or(String::new(), |e| format!("; the {}'s rows: {}", e.rows.code(), e.rule));
            out += &format!("  {} {:.3} [{}{held}{what}] departs {dep}{sample}{extension}\n", a.number.name, a.number.value * k, a.kind.code());
        }
        out
    }
}

/// The gauge's rows for one person (FABRICA section 11, HG3 and (L-b)).
#[derive(Clone, Debug)]
pub struct Gauge {
    pub sex: Sex,
    pub rows: Vec<Row>,
}

impl Gauge {
    /// The row named `name`.
    pub fn row(&self, name: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.name == name)
    }
    /// Every row as lines.
    pub fn lines(&self) -> String {
        self.rows.iter().map(Row::lines).collect()
    }
}

/// Why a person's gauge was not read.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// The face's numbers made no plan.
    Face(facies::Refused),
    /// The person's skeleton could not be read.
    Skeleton(String),
    /// The plan did not emit.
    Plan(String),
    /// A node the gauge reads has no asked point.
    Node { name: &'static str },
    /// A corpus dimension the gauge reads is not the body's.
    Dimension { name: &'static str },
    /// A reference fails the node type's checks of a number (its sample, its rows).
    Reference { row: &'static str, bad: Bad },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Face(r) => write!(f, "the face's numbers: {r}"),
            Refused::Skeleton(why) => write!(f, "the person's skeleton: {why}"),
            Refused::Plan(why) => write!(f, "the face's plan: {why}"),
            Refused::Node { name } => write!(f, "the node '{name}' has no asked point"),
            Refused::Dimension { name } => write!(f, "the body has no corpus dimension '{name}'"),
            Refused::Reference { row, bad } => write!(f, "a reference of the row '{row}': {bad}"),
        }
    }
}

// ── Kennedy 1986's samples and values (research file B11) ───────────────────────────────────

/// Kennedy 1986's printed means used here beyond [`KENNEDY_TO_TOP`] (the 1965 men's four), mm
/// (B11 prints cm): (the 1967 rated men's ectocanthus, sellion and menton to the top of the head,
/// B11 sections 15 and 17), (the 1965 and 1967 men's ectocanthus and sellion to the back of the
/// head, section 12), (the 1950 rated men's sellion height and eye height standing, the eye to its
/// inner canthus, section 15), (the 1968 women's and the rated-size women's ectocanthus and
/// menton to the top of the head, sections 15 and 17).
pub const KENNEDY_1967_TO_TOP: [f64; 3] = [119.5, 107.5, 227.7];
pub const KENNEDY_TO_BACK: [[f64; 2]; 2] = [[175.8, 197.7], [177.9, 201.7]];
pub const KENNEDY_1950_STANDING: [f64; 2] = [1650.0, 1643.4];
pub const KENNEDY_WOMEN_TO_TOP: [[f64; 2]; 2] = [[117.6, 219.1], [119.6, 223.1]];

/// Kennedy 1986's depths behind the head (B11 section 12).
pub const B11_DEPTHS: &str = "B11-eye-height-sellion-orbit-toes-fingers.section12";
/// A number made of Kennedy 1986's ectocanthus or sellion (B11 section 15) and his menton (section
/// 17): both sections cited.
pub const B11_EYE_MENTON: &str = "B11-eye-height-sellion-orbit-toes-fingers.section15.section17";
/// A number made of Kennedy 1986's glabella (B11 section 13) and his ectocanthus or sellion
/// (section 15): both sections cited.
pub const B11_GLABELLA_EYE: &str = "B11-eye-height-sellion-orbit-toes-fingers.section13.section15";
/// What a guard by construction is held to: a share of its filed share. The guards read 0 to the
/// skeleton's f32 frames (about 1e-7 m on a V of about 0.11 m, a share of about 1e-6 of a ratio).
pub const GUARD_SHARE: f64 = 1.0e-4;
/// Snyder 1977's head height (research file A2, Table A2-3).
pub const A2_SNYDER: &str = "A2-proportions-by-age.table-a2-3";
/// Snyder 1977's boys of 16.5 to 17.5 years: their head height, mm, and its SD.
pub const SNYDER_17: (f64, f64) = (218.0, 9.0);
/// Young 1988's menton to the top of the head and tragion to the top, mid size, mm (B10 section
/// 1.2, #94 and #129: design values).
pub const YOUNG_MENTON_TRAGION: (f64, f64) = (228.0, 135.0);

fn kennedy(population: &str, sex: Sexes, n: u32) -> Sample {
    let size = match sex {
        Sexes::Women => Size::BySex { men: Count::Absent, women: Count::Of(n) },
        _ => Size::BySex { men: Count::Of(n), women: Count::Absent },
    };
    Sample { study: "kennedy-1986".into(), population: population.into(), sex, size, age: Age::NotGiven, statistic: Statistic::MeasuredMean, licence: Licence::PublicDomain }
}

/// Kennedy 1986's USAF rated officers and cadets of 1967 (n 2,420).
pub fn kennedy_1967_sample() -> Sample {
    kennedy("USAF rated officers and cadets, 1967, standing, Frankfort plane", Sexes::Men, 2420)
}

/// Kennedy 1986's USAF rated men of 1950 (n 4,000).
pub fn kennedy_1950_sample() -> Sample {
    kennedy("USAF rated men, 1950, standing, Frankfort plane", Sexes::Men, 4000)
}

/// Kennedy 1986's USAF women of 1968 (n 1,905).
pub fn kennedy_1968_women_sample() -> Sample {
    kennedy("USAF women, 1968, standing, Frankfort plane", Sexes::Women, 1905)
}

/// Kennedy 1986's women of 1968 meeting the rated officers' size criteria (n 455).
pub fn kennedy_1968_rated_women_sample() -> Sample {
    kennedy("USAF women of 1968 meeting the rated-officer size criteria, standing, Frankfort plane", Sexes::Women, 455)
}

/// Snyder 1977's US boys of 16.5 to 17.5 years (n 38; seated, Frankfurt; read by eye from scans).
pub fn snyder_sample() -> Sample {
    Sample {
        study: "snyder-1977".into(),
        population: "US boys 16.5 to 17.5 years, seated, Frankfurt plane, read by eye from scans".into(),
        sex: Sexes::Men,
        size: Size::BySex { men: Count::Of(38), women: Count::Absent },
        age: Age::Said("16.5 to 17.5 years".into()),
        statistic: Statistic::MeasuredMean,
        licence: Licence::UnclearUsed,
    }
}

// ── the readings ────────────────────────────────────────────────────────────────────────────

/// The nodes the gauge reads, by name.
const NODES: [&str; 9] = ["head.tail", "head.face.tragion_l", "head.face.sellion", "head.face.glabella", "head.face.menton", "head.eye_l.outer", "head.eye_r.outer", "head.eye_l.inner", "head.brow_l.peak"];

/// Every asked point of the person's nodes and the face's, by name, metres in the body's frame.
pub fn asked_points(man: &Homo) -> Result<BTreeMap<String, [f64; 3]>, Refused> {
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).map_err(|e| Refused::Skeleton(e.why().to_owned()))?;
    let (body, _) = vinculum::homo_nodes(man, &s);
    let plan = facies::plan_for(man).map_err(Refused::Face)?;
    let face = planum::emit(&plan, &s, &body).map_err(|e| Refused::Plan(format!("{e:?}")))?;
    let mut at = BTreeMap::new();
    for n in body.iter().chain(&face) {
        let base = n.parent.as_ref().and_then(|p| at.get(p).copied());
        if let Ok(p) = vinculum::asked_at(&s, n, base) {
            at.insert(n.name.clone(), p);
        }
    }
    Ok(at)
}

/// The height (over `T`, metres) of the head bone's widest station, which carries `head_length`
/// (L3): the bone's ends as the skeleton makes them (f32), at the station's `t`.
fn widest_station(man: &Homo) -> Option<[f64; 3]> {
    let head = man.bones.iter().find(|b| b.name == "head")?;
    let t = head.stations.iter().find(|s| s.what == "head")?.t;
    let (o, tail) = (head.head.map(|v| f64::from(v as f32)), head.tail.map(|v| f64::from(v as f32)));
    Some([0, 1, 2].map(|k| o[k] + t * (tail[k] - o[k])))
}

/// The person's gauge on the asked layer (FABRICA section 11, HG3 and (L-b)).
pub fn gauge(man: &Homo) -> Result<Gauge, Refused> {
    let at = asked_points(man)?;
    gauge_on(man, &at)
}

/// [`gauge`] on asked points already read (`asked_points`).
pub fn gauge_on(man: &Homo, at: &BTreeMap<String, [f64; 3]>) -> Result<Gauge, Refused> {
    let sex = man.body().sex();
    let p = |name: &'static str| at.get(name).copied().ok_or(Refused::Node { name });
    let [vertex, tragion, sellion, glabella, menton, outer_l, outer_r, inner, _] = {
        let mut v = [[0.0; 3]; 9];
        for (k, name) in NODES.iter().enumerate() {
            v[k] = p(name)?;
        }
        v
    };
    let station = widest_station(man).ok_or(Refused::Node { name: "head.head (the widest station)" })?;
    let dim = |name: &'static str| man.body().dimension(name).map(|mm| mm / 1000.0).ok_or(Refused::Dimension { name });
    let (tth, msl, sit, eye) = (dim("tragion_top_of_head")?, dim("menton_sellion_length")?, dim("sitting_height")?, dim("eye_height_sitting")?);
    let (y, z) = (1, 2);
    let man_row = sex == Sex::Female;
    let person = Some(if sex == Sex::Male { Sexes::Men } else { Sexes::Women });
    // A men's row on the woman's gauge: as filed, beside her reading, not scaled (as the plan's
    // Kennedy numbers are labelled).
    let label = |n: Number, rule: &str| if man_row && n.sample.as_ref().is_some_and(|s| s.sex == Sexes::Men) { n.with_extension(Extension { rows: Sexes::Men, rule: rule.to_owned() }) } else { n };
    let mm = |x: f64| x / 1000.0;
    let filed = |name: &str, value: f64, unit: Unit, id: &str, sample: Sample| label(Number::new(name, value, unit, Source::Filed(id.to_owned())).with_sample(sample), MANS_ROW);
    let corpus = |name: &str, value: f64, dimension: &str| Number::new(name, value, Unit::M, Source::Corpus(dimension.to_owned()));
    let against = |number: Number, kind: Kind, held: Option<f64>, note: &'static str| Against { number, kind, held, note };
    let reference = |number: Number, note: &'static str| against(number, Kind::Reference, None, note);
    let (k65, k67, k50) = (facies::kennedy_sample(), kennedy_1967_sample(), kennedy_1950_sample());
    let (w68, w68r) = (kennedy_1968_women_sample(), kennedy_1968_rated_women_sample());
    let [k_corner, k_sellion, k_glabella, k_menton] = KENNEDY_TO_TOP;
    let [k7_corner, k7_sellion, k7_menton] = KENNEDY_1967_TO_TOP;
    let [[b5_corner, b5_sellion], [b7_corner, b7_sellion]] = KENNEDY_TO_BACK;
    let [s50_sellion, s50_inner] = KENNEDY_1950_STANDING;
    let [[w_corner, w_menton], [wr_corner, wr_menton]] = KENNEDY_WOMEN_TO_TOP;
    let women = |rows: Vec<Against>| if sex == Sex::Female { rows } else { Vec::new() };
    let men_only = |rows: Vec<Against>| if sex == Sex::Male { rows } else { Vec::new() };

    let v = offset(vertex, outer_l, y, "the vertex (head.tail) over the outer eye corner (head.eye_l.outer)");
    let mut rows = vec![
        Row {
            name: "head.tragion_to_vertex",
            quantity: "H1: the vertex's height less the tragion's",
            reading: offset(vertex, tragion, y, "the vertex (head.tail) over the tragion (head.face.tragion_l)"),
            against: vec![against(corpus("tragion_top_of_head", tth, "tragion_top_of_head"), Kind::Guard, Some(0.01), "the vertex joint is tth above T by construction")],
        },
        Row {
            name: "head.sellion_to_menton",
            quantity: "H2: the straight distance from the sellion to the menton",
            reading: distance(sellion, menton, "the sellion (head.face.sellion) to the menton (head.face.menton)"),
            against: vec![against(corpus("menton_sellion_length", msl, "menton_sellion_length"), Kind::Guard, Some(0.01), "the menton is solved so that this length is the corpus's")],
        },
    ];
    let corner_refs = || {
        let mut a = vec![against(corpus("sitting_less_eye_sitting", sit - eye, "sitting_height-eye_height_sitting"), Kind::Reported, None, "sitting_height less eye_height_sitting: the survey's own eye height, to the ectocanthus (B11 section 16)")];
        a.push(reference(filed("ectocanthus_to_top_1965", mm(k_corner), Unit::M, B11_EYE, k65.clone()), ""));
        a.push(reference(filed("ectocanthus_to_top_1967", mm(k7_corner), Unit::M, B11_EYE, k67.clone()), ""));
        a.extend(women(vec![
            reference(filed("ectocanthus_to_top_women_1968", mm(w_corner), Unit::M, B11_EYE, w68.clone()), "her vertex not comparable (reading 6)"),
            reference(filed("ectocanthus_to_top_rated_women_1968", mm(wr_corner), Unit::M, B11_EYE, w68r.clone()), "her vertex not comparable (reading 6)"),
        ]));
        a
    };
    rows.push(Row { name: "head.vertex_to_corner_l", quantity: "H3: the vertex's height less the left outer eye corner's", reading: v.clone(), against: corner_refs() });
    rows.push(Row {
        name: "head.vertex_to_corner_r",
        quantity: "H3: the vertex's height less the right outer eye corner's",
        reading: offset(vertex, outer_r, y, "the vertex (head.tail) over the outer eye corner (head.eye_r.outer)"),
        against: corner_refs(),
    });
    // H4: Young's 228 scaled by tth/135 (the woman: the man's ratio on her tth), Snyder's boys
    // (men only), Kennedy's men and women, and the composite (A1's), each a reference.
    let (young_m, young_t) = YOUNG_MENTON_TRAGION;
    let young = label(Number::new("young_scaled", mm(young_m) * (tth * 1000.0) / young_t, Unit::M, Source::Filed(B10_YOUNG.to_owned())).with_sample(facies::young_sample()), MANS_RATIO);
    let mut h4 = vec![
        reference(filed("menton_to_top_1965", mm(k_menton), Unit::M, B11_MENTON, k65.clone()), ""),
        reference(filed("menton_to_top_1967", mm(k7_menton), Unit::M, B11_MENTON, k67.clone()), ""),
        reference(young, "Young's 228 scaled by tragion_top_of_head over his 135 (design value)"),
        reference(Number::new("composite_a1", sit - eye + msl, Unit::M, Source::Engine), "sitting_height less eye_height_sitting plus menton_sellion_length: A1's composite, the face length taken as vertical; never held"),
    ];
    h4.extend(men_only(vec![reference(Number::new("snyder_17", mm(SNYDER_17.0), Unit::M, Source::Filed(A2_SNYDER.to_owned())).with_sample(snyder_sample()), "boys of 16.5 to 17.5 years, SD 9")]));
    h4.extend(women(vec![
        reference(filed("menton_to_top_women_1968", mm(w_menton), Unit::M, B11_MENTON, w68.clone()), "her vertex not comparable (reading 6)"),
        reference(filed("menton_to_top_rated_women_1968", mm(wr_menton), Unit::M, B11_MENTON, w68r.clone()), "her vertex not comparable (reading 6)"),
    ]));
    rows.push(Row { name: "head.vertex_to_menton", quantity: "H4: the vertex's height less the menton's", reading: offset(vertex, menton, y, "the vertex (head.tail) over the menton (head.face.menton)"), against: h4 });
    // H5 (L-b): L5's rows that test the anchor, each a reference; and the four that are Kennedy's
    // 1965 men by construction (L2), guards.
    rows.push(Row {
        name: "head.sellion_over_inner_corner",
        quantity: "H5: the sellion's height less the left inner eye corner's",
        reading: offset(sellion, inner, y, "the sellion (head.face.sellion) over the inner eye corner (head.eye_l.inner)"),
        against: vec![reference(filed("sellion_over_endocanthion_1950", mm(s50_sellion - s50_inner), Unit::M, B11_EYE, k50.clone()), "the sellion height standing less the eye height standing to the inner canthus")],
    });
    rows.push(Row {
        name: "head.sellion_before_corner",
        quantity: "H5: the sellion's depth less the left outer eye corner's",
        reading: offset(sellion, outer_l, z, "the sellion (head.face.sellion) in front of the outer eye corner (head.eye_l.outer)"),
        against: vec![
            reference(filed("sellion_before_ectocanthus_1965", mm(b5_sellion - b5_corner), Unit::M, B11_DEPTHS, k65.clone()), "the sellion to the back of the head less the ectocanthus to it"),
            reference(filed("sellion_before_ectocanthus_1967", mm(b7_sellion - b7_corner), Unit::M, B11_DEPTHS, k67.clone()), "the sellion to the back of the head less the ectocanthus to it"),
        ],
    });
    let mut under = vec![
        reference(filed("menton_under_ectocanthus_1965", mm(k_menton - k_corner), Unit::M, B11_EYE_MENTON, k65.clone()), "the menton to the top less the ectocanthus to the top"),
        reference(filed("menton_under_ectocanthus_1967", mm(k7_menton - k7_corner), Unit::M, B11_EYE_MENTON, k67.clone()), "the menton to the top less the ectocanthus to the top"),
    ];
    under.extend(women(vec![
        reference(filed("menton_under_ectocanthus_women_1968", mm(w_menton - w_corner), Unit::M, B11_EYE_MENTON, w68.clone()), "the menton to the top less the ectocanthus to the top"),
        reference(filed("menton_under_ectocanthus_rated_women_1968", mm(wr_menton - wr_corner), Unit::M, B11_EYE_MENTON, w68r.clone()), "the menton to the top less the ectocanthus to the top"),
    ]));
    rows.push(Row { name: "head.corner_to_menton", quantity: "H5: the left outer eye corner's height less the menton's", reading: offset(outer_l, menton, y, "the outer eye corner (head.eye_l.outer) over the menton (head.face.menton)"), against: under });
    let face = offset(sellion, menton, y, "the sellion (head.face.sellion) over the menton (head.face.menton)");
    rows.push(Row {
        name: "head.sellion_to_menton_over_v",
        quantity: "H5: the sellion's height less the menton's, over the vertex's less the outer corner's (V)",
        reading: face.and_then(|f| f.ratio(&v.clone()?)),
        against: vec![
            reference(filed("sellion_to_menton_over_v_1965", (k_menton - k_sellion) / k_corner, Unit::Ratio, B11_EYE_MENTON, k65.clone()), "the menton to the top less the sellion to the top, over the ectocanthus to the top"),
            reference(filed("sellion_to_menton_over_v_1967", (k7_menton - k7_sellion) / k7_corner, Unit::Ratio, B11_EYE_MENTON, k67.clone()), "the menton to the top less the sellion to the top, over the ectocanthus to the top"),
        ],
    });
    // The four rows that are the 1965 men by construction (L2, L5): each read as a share of this
    // body's own V against the filed share, so that it reads 0 to rounding; guards held at
    // GUARD_SHARE, never evidence. On the woman the share is the man's ratio on her V.
    let share = |m: Measured| m.and_then(|x| x.ratio(&v.clone()?));
    let guards: [(&'static str, &'static str, Measured, &str, f64, &str); 4] = [
        ("head.vertex_to_sellion_over_v", "the vertex's height less the sellion's, over V", share(offset(vertex, sellion, y, "the vertex (head.tail) over the sellion (head.face.sellion)")), "sellion_to_top_over_v_1965", k_sellion / k_corner, B11_EYE),
        ("head.vertex_to_glabella_over_v", "the vertex's height less the glabella's, over V", share(offset(vertex, glabella, y, "the vertex (head.tail) over the glabella (head.face.glabella)")), "glabella_to_top_over_v_1965", k_glabella / k_corner, B11_GLABELLA_EYE),
        ("head.sellion_over_corner_over_v", "the sellion's height less the left outer eye corner's, over V", share(offset(sellion, outer_l, y, "the sellion (head.face.sellion) over the outer eye corner (head.eye_l.outer)")), "sellion_over_ectocanthus_over_v_1965", (k_corner - k_sellion) / k_corner, B11_EYE),
        ("head.glabella_over_sellion_over_v", "the glabella's height less the sellion's, over V", share(offset(glabella, sellion, y, "the glabella (head.face.glabella) over the sellion (head.face.sellion)")), "glabella_over_sellion_over_v_1965", (k_sellion - k_glabella) / k_corner, B11_GLABELLA_EYE),
    ];
    for (name, quantity, reading, number, value, id) in guards {
        let n = label(Number::new(number, value, Unit::Ratio, Source::Filed(id.to_owned())).with_sample(k65.clone()), MANS_RATIO);
        rows.push(Row { name, quantity, reading, against: vec![against(n, Kind::Guard, Some(GUARD_SHARE), "Kennedy's 1965 men's proportion of V by construction (L2): his means over his ectocanthus to the top")] });
    }
    // L3: the glabella over the widest station, a pinned reading read against nothing.
    rows.push(Row {
        name: "head.glabella_over_station",
        quantity: "the glabella's height less the head bone's widest station's, which carries head_length (L3)",
        reading: offset(glabella, station, y, "the glabella (head.face.glabella) over the head bone's widest station"),
        against: Vec::new(),
    });
    for r in &rows {
        let numbers: Vec<Number> = r.against.iter().map(|a| a.number.clone()).collect();
        vinculum::numbers_ok(&numbers, person).map_err(|bad| Refused::Reference { row: r.name, bad })?;
    }
    Ok(Gauge { sex, rows })
}

/// L6's reading (FABRICA section 11; retired as a relation by BR5, "The brow's own rule"): the
/// left brow's peak's height less (the glabella's less 1 mm), metres. With the peak hung from the
/// glabella it is exactly 1 mm less the brow's `drop`, an identity, held to no bound: a check of
/// the construction.
pub fn brow_margin(at: &BTreeMap<String, [f64; 3]>) -> Option<f64> {
    Some(at.get("head.brow_l.peak")?[1] - (at.get("head.face.glabella")?[1] - 0.001))
}

// ── calibration ─────────────────────────────────────────────────────────────────────────────

/// A small fixed generator (Knuth's MMIX LCG with an xor of its high bits).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 ^ (self.0 >> 29)
    }
    /// A whole number of 2⁻³⁰ m within ±`half` m.
    fn grid(&mut self, half: f64) -> i64 {
        let span = (2.0 * half * two_to(30)) as u64;
        (self.next() % span.max(1)) as i64 - (span / 2) as i64
    }
}

fn failed(name: String, why: String) -> Case {
    Case { name, reading: not_measured(why), truth: 0.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: String::new() }
}

/// [`OFFSET`]'s cases: HG4's closed form (exact inputs: the vertex 130 over the tragion and 230
/// over the menton, in 2⁻¹⁰ m so that every input is exact), the median man's face as section 4
/// places it in mm (exact differences), and points whose two coordinates lie 66 bits apart, where
/// the difference rounds: the truth is the pair, the allowance 0.
fn offset_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let q = two_to(-10);
    let (v, t, m) = ([0.0, 130.0 * q, 0.0], [0.0; 3], [0.0, -100.0 * q, 80.0 * q]);
    for (name, a, b, truth) in [("HG4: the vertex over the tragion", v, t, 130.0 * q), ("HG4: the vertex over the menton", v, m, 230.0 * q)] {
        out.push(Case { name: name.into(), reading: offset(a, b, 1, name), truth, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: "exact".into() });
    }
    for (k, (hi, lo)) in [(1_048_576.125f64, -3.0e-7f64), (0.131_15, -1.0e-17), (2.0e3, 1.0e-13), (-0.096_79, 7.3e-19)].into_iter().enumerate() {
        let (a, b) = ([0.0, hi, 0.0], [0.0, lo, 0.0]);
        out.push(Case { name: format!("a height {hi} over {lo} (case {k})"), reading: offset(a, b, 1, "a case"), truth: hi, truth_low: -lo, allowance: 0.0, tight: 1.0e-9, why: "the pair (hi, −lo) is the difference exactly".into() });
    }
    for axis in [0, 2] {
        let (a, b) = ([0.1, 0.2, 0.3], [0.1, 0.2, 0.3]);
        out.push(Case { name: format!("one point less itself on axis {axis}"), reading: offset(a, b, axis, "a case"), truth: 0.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: "exact".into() });
    }
    out
}

/// [`DISTANCE`]'s cases: HG4's closed form (the sellion (0, 20, 115) and the menton (0, −100, 80)
/// in 2⁻¹⁰ m: 125 exactly), and points on the grid of 2⁻³⁰ m drawn by the generator within a
/// head's size and far from the origin, whose squared distance is exact in integers and whose
/// root is taken in double-double apart from the instrument (the allowance its own error).
fn distance_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let q = two_to(-10);
    let (s, m) = ([0.0, 20.0 * q, 115.0 * q], [0.0, -100.0 * q, 80.0 * q]);
    out.push(Case { name: "HG4: the sellion to the menton".into(), reading: distance(s, m, "HG4"), truth: 125.0 * q, truth_low: 0.0, allowance: 0.0, tight: 125.0 * q * two_to(-90), why: "120² + 35² = 125²".into() });
    let mut r = Lcg(0x0063_6170_7574);
    for (k, (half, far)) in [(0.15, 0.0), (0.15, 0.0), (0.15, 0.0), (0.02, 0.0), (0.15, 1.7), (0.15, 1.0e3)].into_iter().enumerate() {
        let shift = (far * two_to(30)) as i64;
        let a: [i64; 3] = [0, 1, 2].map(|_| r.grid(half) + shift);
        let b: [i64; 3] = [0, 1, 2].map(|_| r.grid(half) + shift);
        let f = |p: [i64; 3]| p.map(|x| x as f64 * two_to(-30));
        let sq: i128 = (0..3).map(|i| i128::from(a[i] - b[i]) * i128::from(a[i] - b[i])).sum();
        let truth = Dd::from_i128(sq).sqrt() * Dd::new(two_to(-30));
        if sq == 0 {
            out.push(failed(format!("grid points {k}"), "the two points drawn are one".into()));
            continue;
        }
        out.push(Case {
            name: format!("grid points {k}, within ±{half} m about {far} m"),
            reading: distance(f(a), f(b), "a case"),
            truth: truth.hi,
            truth_low: truth.lo,
            allowance: truth.hi * two_to(-100),
            tight: truth.hi * two_to(-50),
            why: "the squared distance in integers, its root in double-double, apart from the instrument".into(),
        });
    }
    out.push(Case { name: "one point to itself".into(), reading: distance(s, s, "a case"), truth: 0.0, truth_low: 0.0, allowance: 0.0, tight: 0.0, why: "exact".into() });
    out
}

#[cfg(test)]
mod tests;
