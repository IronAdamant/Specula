//! The face's features as numbers at nodes (FABRICA, "Features at the nodes", section 5; build
//! item 5): eyes, nose, mouth, ears, jaw, brows, cheeks and chin, each a feature of the human plan
//! in numbers only (no field changes: the owner's decision, until the mesher is reopened), its
//! numbers from the person's own corpus dimensions, from filed sources scaled to the person by
//! section 3's rule, or the engine's own estimates, each labelled with its source.
//!
//! **Parents.** The text hangs each feature from a landmark of section 4 (`head.sellion`,
//! `head.subnasale`, ...), which no built node is yet: section 4 is not built. Until it is, those
//! landmarks are the points of one feature `face` on `head.face` (the head joint `T`, at the
//! tragion's height), placed by section 4's derivation (heights from the corpus and the filed
//! nose and lip, depths by the right triangle from the tragion, the menton by bisection), and
//! each feature hangs from the matching `head.face.<landmark>`.
//!
//! **Placement the text does not give** (the engine's own, for the asked points only, which in
//! numbers only are never read): the fissure's corners at the eyeball's centre depth; the nose's
//! tip 0.15 of the nose's length above the subnasale; the alae at the subnasale's height and
//! depth; the mouth's corners 10 mm behind the stomion; the ear's centre half its breadth behind
//! the tragion; the brow's ends at the peak's height and depth; the cheek's apex under the eye's
//! outer corner, 20 mm behind the sellion's depth plus its prominence; the glabella 4 mm in front
//! of half the head's length (section 4's `g_skull`).

use super::Homo;
use crate::nervus::planum::{Feature, Order, Plan, Point};
use crate::nervus::vinculum::{Kind, Number, Source, Target};
use crate::dmath;
use specula_core::numerus::Unit;
use specula_corpus::Sex;
use std::fmt;

/// The chin's end radius `r_ch` (section 4, the engine's own).
const R_CHIN: f64 = 0.010;
/// The gonion's depth `f_go` in front of the tragion's (section 4, the engine's own).
const F_GONION: f64 = 0.010;
/// How far the glabella's depth is in front of half the head's length (section 4's `g_skull`).
const G_SKULL: f64 = 0.004;

/// Why the face's numbers made no plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A corpus dimension the face reads is not the body's.
    Dimension { name: &'static str },
    /// A number out of its range (FABRICA section 5's tables; every range the engine's own).
    Range { feature: &'static str, number: &'static str, value: f64, least: f64, most: f64 },
    /// A validity relation fails: which, and its two sides.
    Relation { feature: &'static str, relation: &'static str, left: f64, right: f64 },
    /// The menton's equation has no root on its interval (section 4).
    Menton,
    /// The person has no head bone.
    NoHead,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Dimension { name } => write!(f, "the body has no corpus dimension '{name}', which the face reads"),
            Refused::Range { feature, number, value, least, most } => write!(f, "the {feature}'s '{number}' is {value}, outside {least} to {most}"),
            Refused::Relation { feature, relation, left, right } => write!(f, "the {feature}'s relation '{relation}' fails: {left} against {right}"),
            Refused::Menton => write!(f, "the menton's equation has no root on its interval (FABRICA section 4)"),
            Refused::NoHead => write!(f, "the person has no head bone"),
        }
    }
}

/// The seeded faults (tests only): each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The mouth's breadth taken as the filed mean, unscaled.
    unscaled: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { unscaled: false }) };
}

fn faults() -> Faults {
    #[cfg(test)]
    {
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// The face's numbers (metres, `tilt`s in degrees, `scale` a ratio), FABRICA section 5.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub scale: f64,
    pub join: f64,
    pub eye_spacing: f64,
    pub eye_drop: f64,
    pub eye_radius: f64,
    pub eye_set: f64,
    pub eye_opening: f64,
    pub eye_height: f64,
    pub eye_tilt: f64,
    pub nose_length: f64,
    pub nose_projection: f64,
    pub nose_breadth: f64,
    pub nose_root: f64,
    pub mouth_breadth: f64,
    pub mouth_upper: f64,
    pub mouth_lower: f64,
    pub mouth_red_upper: f64,
    pub mouth_red_lower: f64,
    pub mouth_forward: f64,
    pub mouth_open: f64,
    pub ear_length: f64,
    pub ear_breadth: f64,
    pub ear_protrusion: f64,
    pub ear_tilt: f64,
    pub ear_thickness: f64,
    pub jaw_breadth: f64,
    pub brow_ridge: f64,
    pub brow_height: f64,
    pub brow_length: f64,
    pub cheek_prominence: f64,
    pub cheek_drop: f64,
    pub chin_breadth: f64,
}

/// A filed mean for the sex: (man, woman), millimetres.
fn by_sex(sex: Sex, (man, woman): (f64, f64)) -> f64 {
    match sex {
        Sex::Male => man,
        Sex::Female => woman,
    }
}

// The filed means (mm, man; woman), each checked against its file as typed.
/// B1 Table 2 (NIOSH): subnasale to sellion.
const NIOSH_NOSE_LENGTH: (f64, f64) = (52.0, 48.2);
/// B1 Table 2: nose protrusion.
const NIOSH_NOSE_PROTRUSION: (f64, f64) = (21.1, 19.8);
/// B1 Table 2: nose breadth (al to al).
const NIOSH_NOSE_BREADTH: (f64, f64) = (36.6, 33.2);
/// B1 Table 2: nasal root breadth.
const NIOSH_NASAL_ROOT: (f64, f64) = (16.6, 16.3);
/// B1 Table 2: lip length (ch to ch, the mouth's breadth).
const NIOSH_LIP_LENGTH: (f64, f64) = (51.1, 48.0);
/// B1 Table 2: bigonial breadth.
const NIOSH_BIGONIAL: (f64, f64) = (120.4, 110.1);
/// B1 Table 2: bizygomatic breadth (the population's mean, for scaling).
const NIOSH_BIZYGOMATIC: (f64, f64) = (143.5, 135.1);
/// B1 Table 3 (3D Facial Norms): palpebral fissure length.
const NORMS_FISSURE: (f64, f64) = (28.56, 27.70);
/// B1 Table 3: upper lip height (sn to sto).
const NORMS_UPPER_LIP: (f64, f64) = (22.03, 20.47);
/// B1 Table 3: lower lip height (sto to sl).
const NORMS_LOWER_LIP: (f64, f64) = (19.10, 17.69);
/// B1 Table 3: upper and lower vermilion heights.
const NORMS_RED_UPPER: (f64, f64) = (7.64, 7.56);
const NORMS_RED_LOWER: (f64, f64) = (8.99, 8.88);
/// B1 Table 3: morphological facial height (n to gn: the population's, for scaling).
const NORMS_FACE_HEIGHT: (f64, f64) = (126.58, 118.35);
/// B1 Table 3: maximum cranial length and width (for scaling the depths).
const NORMS_CRANIAL_LENGTH: (f64, f64) = (198.05, 187.00);
const NORMS_CRANIAL_WIDTH: (f64, f64) = (152.01, 145.72);
/// B1 Table 3: cranial base width (t to t).
const NORMS_BASE_WIDTH: (f64, f64) = (147.14, 138.48);
/// B1 Table 3: upper, middle and lower facial depths (tragion to n, sn, gn).
const NORMS_DEPTH_N: (f64, f64) = (125.87, 118.22);
const NORMS_DEPTH_SN: (f64, f64) = (131.68, 123.16);
const NORMS_DEPTH_GN: (f64, f64) = (150.80, 138.66);
/// B9 section 3: the eye's axial length (adults 40 to 80).
const B9_AXIAL: (f64, f64) = (24.02, 23.44);

const B1_T2: &str = "B1.table2";
const B1_T3: &str = "B1.table3";
const B9_S3: &str = "B9.section3";

/// A corpus dimension of the body, metres.
fn dim(man: &Homo, name: &'static str) -> Result<f64, Refused> {
    man.body().dimension(name).map(|mm| mm / 1000.0).ok_or(Refused::Dimension { name })
}

/// The corpus's `interpupillary_breadth`, metres. On this line the row is stored in tenths of a
/// millimetre (FABRICA build item 2 stores it in millimetres on the main line): the two readings
/// of any accepted body lie apart (40 to 110 mm against 400 to 1,100 tenths), so a value over 200 is
/// read as tenths. To go when item 2's storage is merged here.
fn pupils(man: &Homo) -> Result<f64, Refused> {
    let v = dim(man, "interpupillary_breadth")?;
    Ok(if v > 0.2 { v / 10.0 } else { v })
}

impl Face {
    /// The person's defaults (section 5's tables).
    pub fn of(man: &Homo) -> Result<Face, Refused> {
        let sex = man.body().sex();
        let filed = |m: (f64, f64)| by_sex(sex, m) / 1000.0;
        let bizyg = dim(man, "bizygomatic_breadth")?;
        let by_zygion = |m: (f64, f64)| if faults().unscaled { filed(m) } else { filed(m) * bizyg / filed(NIOSH_BIZYGOMATIC) };
        let by_face = filed(NORMS_FACE_HEIGHT);
        let msl = dim(man, "menton_sellion_length")?;
        let opening = filed(NORMS_FISSURE);
        let jaw = filed(NIOSH_BIGONIAL) * bizyg / filed(NIOSH_BIZYGOMATIC);
        Ok(Face {
            scale: 1.0,
            join: 0.003,
            eye_spacing: pupils(man)?,
            eye_drop: 0.0,
            eye_radius: filed(B9_AXIAL) / 2.0,
            eye_set: 0.012,
            eye_opening: opening,
            eye_height: 0.35 * opening,
            eye_tilt: 4.0,
            nose_length: filed(NIOSH_NOSE_LENGTH),
            nose_projection: filed(NIOSH_NOSE_PROTRUSION),
            nose_breadth: by_zygion(NIOSH_NOSE_BREADTH),
            nose_root: filed(NIOSH_NASAL_ROOT),
            mouth_breadth: by_zygion(NIOSH_LIP_LENGTH),
            mouth_upper: filed(NORMS_UPPER_LIP) * msl / by_face,
            mouth_lower: filed(NORMS_LOWER_LIP) * msl / by_face,
            mouth_red_upper: filed(NORMS_RED_UPPER),
            mouth_red_lower: filed(NORMS_RED_LOWER),
            mouth_forward: -0.002,
            mouth_open: 0.0,
            ear_length: dim(man, "ear_length")?,
            ear_breadth: dim(man, "ear_breadth")?,
            ear_protrusion: dim(man, "ear_protrusion")?,
            ear_tilt: 15.0,
            ear_thickness: 0.006,
            jaw_breadth: jaw,
            brow_ridge: 0.012,
            brow_height: 0.025,
            brow_length: 1.6 * opening,
            cheek_prominence: 0.008,
            cheek_drop: 0.025,
            chin_breadth: 0.30 * jaw,
        })
    }

    /// Every number: its feature, name, value, unit, source and range (section 5's tables).
    fn table(&self) -> Vec<(&'static str, &'static str, f64, Unit, Source, f64, f64)> {
        let c = |d: &str| Source::Corpus(d.to_owned());
        let fl = |id: &str| Source::Filed(id.to_owned());
        let e = || Source::Engine;
        vec![
            ("face", "scale", self.scale, Unit::Ratio, e(), 0.5, 2.0),
            ("face", "join", self.join, Unit::M, e(), 0.001, 0.020),
            ("eye", "spacing", self.eye_spacing, Unit::M, c("interpupillary_breadth"), 0.040, 0.110),
            // The text's source is A1 (the sellion at the eye corners' height): an assumption.
            ("eye", "drop", self.eye_drop, Unit::M, e(), -0.020, 0.060),
            ("eye", "radius", self.eye_radius, Unit::M, fl(B9_S3), 0.008, 0.030),
            ("eye", "set", self.eye_set, Unit::M, e(), -0.005, 0.030),
            ("eye", "opening", self.eye_opening, Unit::M, fl(B1_T3), 0.015, 0.060),
            ("eye", "height", self.eye_height, Unit::M, e(), 0.002, 0.040),
            ("eye", "tilt", self.eye_tilt, Unit::Deg, e(), -15.0, 25.0),
            ("nose", "length", self.nose_length, Unit::M, fl(B1_T2), 0.020, 0.080),
            ("nose", "projection", self.nose_projection, Unit::M, fl(B1_T2), 0.0, 0.040),
            ("nose", "breadth", self.nose_breadth, Unit::M, fl(B1_T2), 0.010, 0.060),
            ("nose", "root", self.nose_root, Unit::M, fl(B1_T2), 0.008, 0.030),
            ("mouth", "breadth", self.mouth_breadth, Unit::M, fl(B1_T2), 0.020, 0.080),
            ("mouth", "upper", self.mouth_upper, Unit::M, fl(B1_T3), 0.008, 0.035),
            ("mouth", "lower", self.mouth_lower, Unit::M, fl(B1_T3), 0.008, 0.035),
            ("mouth", "red_upper", self.mouth_red_upper, Unit::M, fl(B1_T3), 0.0, 0.020),
            ("mouth", "red_lower", self.mouth_red_lower, Unit::M, fl(B1_T3), 0.0, 0.020),
            ("mouth", "forward", self.mouth_forward, Unit::M, e(), -0.015, 0.015),
            // The lead's choice (a closed mouth), refused above 0 until carving exists (G1).
            ("mouth", "open", self.mouth_open, Unit::M, e(), 0.0, 0.0),
            ("ear", "length", self.ear_length, Unit::M, c("ear_length"), 0.030, 0.090),
            ("ear", "breadth", self.ear_breadth, Unit::M, c("ear_breadth"), 0.015, 0.050),
            ("ear", "protrusion", self.ear_protrusion, Unit::M, c("ear_protrusion"), 0.005, 0.040),
            ("ear", "tilt", self.ear_tilt, Unit::Deg, e(), -10.0, 35.0),
            ("ear", "thickness", self.ear_thickness, Unit::M, e(), 0.002, 0.015),
            ("jaw", "breadth", self.jaw_breadth, Unit::M, fl(B1_T2), 0.080, 0.160),
            ("brow", "ridge", self.brow_ridge, Unit::M, e(), 0.0, 0.025),
            ("brow", "height", self.brow_height, Unit::M, e(), 0.010, 0.050),
            ("brow", "length", self.brow_length, Unit::M, e(), 0.020, 0.070),
            ("cheek", "prominence", self.cheek_prominence, Unit::M, e(), 0.0, 0.020),
            ("cheek", "drop", self.cheek_drop, Unit::M, e(), 0.010, 0.050),
            ("chin", "breadth", self.chin_breadth, Unit::M, e(), 0.010, 0.060),
        ]
    }

    /// The ranges and the validity relations (section 5: the fissure lies on the eyeball).
    pub fn check(&self) -> Result<(), Refused> {
        for (feature, number, value, _, _, least, most) in self.table() {
            if !(value >= least && value <= most) {
                return Err(Refused::Range { feature, number, value, least, most });
            }
        }
        if self.eye_opening > 2.6 * self.eye_radius {
            return Err(Refused::Relation { feature: "eye", relation: "opening <= 1.3 x 2 radius", left: self.eye_opening, right: 2.6 * self.eye_radius });
        }
        if self.eye_height > 2.0 * self.eye_radius {
            return Err(Refused::Relation { feature: "eye", relation: "height <= 2 radius", left: self.eye_height, right: 2.0 * self.eye_radius });
        }
        Ok(())
    }

    fn numbers(&self, feature: &str) -> Vec<Number> {
        self.table().into_iter().filter(|r| r.0 == feature).map(|(_, name, value, unit, source, _, _)| Number { name: name.to_owned(), value, unit, source }).collect()
    }
}

/// The human plan with the face (FABRICA, "Features at the nodes", sections 2 and 5): the
/// person's defaults ([`Face::of`]).
pub fn plan_for(man: &Homo) -> Result<Plan, Refused> {
    plan_with(man, &Face::of(man)?)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    a.map(|x| x / n)
}

/// The human plan with `face`'s numbers on `man`, after [`Face::check`]: the face's landmarks
/// (section 4's derivation) and its features, their numbers, and the order of heights menton <
/// chin station < gonion < stomion < subnasale < zygion < sellion < glabella < vertex.
pub fn plan_with(man: &Homo, face: &Face) -> Result<Plan, Refused> {
    face.check()?;
    let sex = man.body().sex();
    let filed = |m: (f64, f64)| by_sex(sex, m) / 1000.0;
    let head = man.bones.iter().find(|b| b.name == "head").ok_or(Refused::NoHead)?;
    // The head bone's frame as the skeleton makes it (its ends in f32, no side: the fallback).
    let (o, tail) = (head.head.map(|v| f64::from(v as f32)), head.tail.map(|v| f64::from(v as f32)));
    let along = sub(tail, o);
    let length = dot(along, along).sqrt();
    let e = unit(along);
    let fallback = if e[0].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let s = unit(sub(fallback, e.map(|x| x * dot(fallback, e))));
    let w = [e[1] * s[2] - e[2] * s[1], e[2] * s[0] - e[0] * s[2], e[0] * s[1] - e[1] * s[0]];

    // Section 4's heights and depths above and in front of T, metres.
    let (head_length, head_breadth) = (dim(man, "head_length")?, dim(man, "head_breadth")?);
    let y_v = dim(man, "tragion_top_of_head")?;
    let y_s = y_v - (dim(man, "sitting_height")? - dim(man, "eye_height_sitting")?);
    let y_sn = y_s - face.nose_length;
    let y_sto = y_sn - face.mouth_upper;
    let y_g = head.stations.iter().find(|st| st.what == "head").map_or(0.25, |st| st.t) * length;
    let w_t = filed(NORMS_BASE_WIDTH) / 2.0 * head_breadth / filed(NORMS_CRANIAL_WIDTH);
    let depth = |d: (f64, f64)| filed(d) * head_length / filed(NORMS_CRANIAL_LENGTH);
    let fp = |d: f64, y: f64| (d * d - w_t * w_t - y * y).max(0.0).sqrt();
    let (f_s, f_sn) = (fp(depth(NORMS_DEPTH_N), y_s), fp(depth(NORMS_DEPTH_SN), y_sn));
    let d_m = depth(NORMS_DEPTH_GN);
    let l = dim(man, "menton_sellion_length")?;
    let h = |y: f64| (y_s - y) * (y_s - y) + (f_s - fp(d_m, y)) * (f_s - fp(d_m, y)) - l * l;
    let (mut lo, mut hi) = (y_s - l, y_s - 0.9 * l);
    if !(h(lo) > 0.0 && h(hi) < 0.0) {
        return Err(Refused::Menton);
    }
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        if hi - lo <= 1.0e-9 {
            break;
        }
        if h(mid) > 0.0 { lo = mid } else { hi = mid }
    }
    let y_m = 0.5 * (lo + hi);
    let f_m = fp(d_m, y_m);
    let y_1 = y_m + R_CHIN;
    let (bizyg, f_c) = (dim(man, "bizygomatic_breadth")?, 0.4 * f_m);
    let f_sto = f_sn + face.mouth_forward;
    let (x_p, y_p, f_p) = (face.eye_spacing / 2.0, y_s - face.eye_drop, f_s - face.eye_set);
    let (sin_e, cos_e) = dmath::sin_cos_f64(face.eye_tilt.to_radians());
    let (sin_a, cos_a) = dmath::sin_cos_f64(face.ear_tilt.to_radians());
    let half_open = face.eye_opening / 2.0;
    let ear_c = [w_t, 0.0, -face.ear_breadth / 2.0];
    let ear_up = [0.0, face.ear_length / 2.0 * cos_a, -face.ear_length / 2.0 * sin_a];

    // A point (x, y, f) above T in the body's frame, the head's scale about T.
    let at = |p: [f64; 3]| [0, 1, 2].map(|k| o[k] + face.scale * p[k]);
    let local = |d: [f64; 3]| [dot(d, e), dot(d, s), dot(d, w)];
    let point = |name: &str, kind: Kind, p: [f64; 3], parent: [f64; 3], dir: [f64; 3]| {
        let d = local(sub(at(p), at(parent)));
        Point { name: name.to_owned(), kind, t: d[0] / length, offset: [d[1], d[2]], direction: local(unit(dir)), numbers: Vec::new() }
    };
    let (fwd, side, down, up) = ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 1.0, 0.0]);
    let (left, back) = ([-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    let (pl, ex) = (Kind::Place, Kind::Extreme);

    let sellion = [0.0, y_s, f_s];
    let subnasale = [0.0, y_sn, f_sn];
    let menton = [0.0, y_m, f_m];
    let glabella = [0.0, y_g, head_length / 2.0 + G_SKULL];
    let (zygion, tragion) = ([bizyg / 2.0, 0.0, f_c], [w_t, 0.0, 0.0]);
    let mirror = |p: [f64; 3]| [-p[0], p[1], p[2]];
    let origin = [0.0; 3];
    let pupil = [x_p, y_p, f_p];
    let stomion = [0.0, y_sto, f_sto];
    let peak = [x_p, y_p + face.brow_height, f_p + face.brow_ridge];
    let x_go = face.jaw_breadth / 2.0;
    let gonion = [x_go, (y_sto + y_1) / 2.0, F_GONION];
    let b_chin = face.chin_breadth / 2.0;
    let pogonion = [0.0, y_m + R_CHIN, f_m + R_CHIN];
    let corner = [face.mouth_breadth / 2.0, y_sto, f_sto - 0.010];

    let feature = |name: &str, parent: &str, points: Vec<Point>, numbers: Vec<Number>, twinned: bool| Feature { name: name.to_owned(), parent: parent.to_owned(), target: Target::Own, points, numbers, numbers_only: true, twinned };
    let mut chin_numbers = face.numbers("chin");
    chin_numbers.push(Number { name: "forward".into(), value: pogonion[2] - f_sto, unit: Unit::M, source: Source::Engine });
    let features = vec![
        feature("face", "head.face", vec![
            point("glabella", pl, glabella, origin, fwd),
            point("sellion", pl, sellion, origin, fwd),
            point("subnasale", pl, subnasale, origin, fwd),
            point("menton", pl, menton, origin, down),
            point("zygion_l", pl, zygion, origin, side),
            point("zygion_r", pl, mirror(zygion), origin, left),
            point("tragion_l", pl, tragion, origin, side),
            point("tragion_r", pl, mirror(tragion), origin, left),
        ], face.numbers("face"), false),
        feature("eye_l", "head.face.sellion", vec![
            point("pupil", ex, pupil, sellion, fwd),
            point("inner", ex, [x_p - half_open * cos_e, y_p - half_open * sin_e, f_p - face.eye_radius], sellion, left),
            point("outer", ex, [x_p + half_open * cos_e, y_p + half_open * sin_e, f_p - face.eye_radius], sellion, side),
            point("upper", pl, [x_p, y_p + face.eye_height / 2.0, f_p], sellion, fwd),
            point("lower", pl, [x_p, y_p - face.eye_height / 2.0, f_p], sellion, fwd),
        ], face.numbers("eye"), true),
        feature("nose", "head.face.sellion", vec![
            point("root", pl, sellion, sellion, fwd),
            point("tip", pl, [0.0, y_sn + 0.15 * face.nose_length, f_sn + face.nose_projection], sellion, fwd),
            point("base", pl, subnasale, sellion, fwd),
            point("ala_l", ex, [face.nose_breadth / 2.0, y_sn, f_sn], sellion, side),
            point("ala_r", ex, [-face.nose_breadth / 2.0, y_sn, f_sn], sellion, left),
        ], face.numbers("nose"), false),
        feature("mouth", "head.face.subnasale", vec![
            point("stomion", pl, stomion, subnasale, fwd),
            point("corner_l", ex, corner, subnasale, side),
            point("corner_r", ex, mirror(corner), subnasale, left),
            point("upper_mid", pl, [0.0, y_sto + face.mouth_red_upper, f_sto], subnasale, fwd),
            point("lower_mid", pl, [0.0, y_sto - face.mouth_red_lower, f_sto], subnasale, fwd),
            point("sublabiale", pl, [0.0, y_sto - face.mouth_lower, f_sto], subnasale, fwd),
        ], face.numbers("mouth"), false),
        feature("ear_l", "head.face.tragion_l", vec![
            point("top", ex, [ear_c[0], ear_c[1] + ear_up[1], ear_c[2] + ear_up[2]], tragion, up),
            point("bottom", ex, [ear_c[0], ear_c[1] - ear_up[1], ear_c[2] - ear_up[2]], tragion, down),
            point("front", ex, [ear_c[0], 0.0, 0.0], tragion, fwd),
            point("back", ex, [ear_c[0], 0.0, -face.ear_breadth], tragion, back),
            point("rim", ex, [w_t + face.ear_protrusion, 0.0, ear_c[2]], tragion, side),
        ], face.numbers("ear"), true),
        feature("jaw", "head.face.menton", vec![
            point("gonion_l", ex, gonion, menton, [1.0, -1.0, 0.0]),
            point("gonion_r", ex, mirror(gonion), menton, [-1.0, -1.0, 0.0]),
        ], face.numbers("jaw"), false),
        feature("brow_l", "head.face.glabella", vec![
            point("inner", ex, [x_p - face.brow_length / 2.0, peak[1], peak[2]], glabella, left),
            point("peak", ex, peak, glabella, fwd),
            point("outer", ex, [x_p + face.brow_length / 2.0, peak[1], peak[2]], glabella, side),
        ], face.numbers("brow"), true),
        feature("cheek_l", "head.face.zygion_l", vec![
            point("apex", ex, [x_p + half_open, y_p - face.cheek_drop, f_s - 0.020 + face.cheek_prominence], zygion, fwd),
        ], face.numbers("cheek"), true),
        feature("chin", "head.face.menton", vec![
            point("pogonion", ex, pogonion, menton, fwd),
            point("side_l", ex, [b_chin, y_1, f_m], menton, side),
            point("side_r", ex, [-b_chin, y_1, f_m], menton, left),
        ], chin_numbers, false),
    ];
    let order = ["head.face.menton", "head.chin.side_l", "head.jaw.gonion_l", "head.mouth.stomion", "head.face.subnasale", "head.face.zygion_l", "head.face.sellion", "head.face.glabella", "head.tail"];
    let base = super::plan();
    Ok(Plan { features, orders: vec![Order { axis: up, names: order.map(str::to_owned).to_vec() }], ..base })
}

#[cfg(test)]
mod tests;
