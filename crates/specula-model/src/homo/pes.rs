//! The toes as numbers at nodes (FABRICA section 12, "The toes, placed"; text item
//! `fabrica.12.toes`, build item 24): each foot's pternion, the ball's medial and lateral points,
//! and for the hallux and toes 2 to 5 a base (`mtp`) and a tip, in numbers only (no field
//! changes), the right foot the left's mirror twin by the plan's symmetry. The five `mtp` nodes
//! stand at the metatarsophalangeal joints (FABRICA section 12, "The toes' joints and the fingers'
//! distal joints", build item 24b): the hallux's and the fifth's at Parham's two protrusions, toes 2
//! to 4 between them at the shares Domínguez-Maldonado 2014's arcs give.
//!
//! **The frame (part 2).** Origin the pternion, the corpus frame's heel; `u` forward along the
//! foot's axis, `v` across toward the medial side, `w` up, every node at `w` = 0 (the engine's
//! convention, decision (f)). For the left foot a point (`u`, `v`, `w`) is the model point
//! (`x_heel` − `v`, `w`, `z_heel` + `u`). The features' points and the five `mtp` nodes hang from
//! `foot_l.tail` (the frame's ball, `u` = `BL`, `v` = 0); each `tip` hangs from its own `mtp`. Each
//! place and ray is written in `foot_l`'s frame as the built bone gives it ([`Foot::local`]: the
//! bone's direction, side and across read from its head and tail, never a pitch set by hand).
//! Parham's lengths (24, 27), projections on the medial border, are read along `u`: today's frame,
//! the engine's own (section 12, part 3; R0, the reading along the border, is sized there and not
//! applied: build item 24a waits on request 23).
//!
//! **The joints (section 12, part 3).** Ray II's length `R` is Domínguez's row V over its
//! percentage of ray II (A1, inferred: it runs from the pivot to head II's distal point); each
//! head's distal point lies on its arc, at radius `R_k` = `R` + `P_k`, `x_k` = `v_k` − `v_2` across
//! from ray II's axis (A2, the engine's own: that axis through toe 2's across, parallel to `u`; `v_k`
//! the stand-in across), so at `a_k` = √(`R_k`² − `x_k`²) along from the pivot; the joint's share
//! `α_k` = (`a_1` − `a_k`) / (`a_1` − `a_5`) (A3, the engine's own: the heads' shares are the joints'
//! shares) and its along `u_k` = `BL` − `drop` `α_k` (R1, the engine's own: the protrusions stand at
//! the joints' centres along). `R` and `x` are both in metres. The interphalangeal joints are not
//! placed (part 5); the toes' hinge is item 27's.
//!
//! **What each number is (parts 1 to 6).** The corpus's `foot_length` `FL`,
//! `ball_of_foot_length` `BL` and `foot_breadth_horizontal` `B`; Parham 1992's rows (A10 section 1,
//! [`A10_PARHAM`], public domain) for the ball line's slope `d`, the first-to-third toe breadth's
//! share `W` and the heights (scaled by `FL` over his foot length, decision (g)); Seal 2025's
//! heel-to-tip rows (B10 section 2.2, [`B10_SEAL`], licence unclear and used) as shares of his
//! hallux, B10's reading (decision (d)); the bases on a straight ball line at the middle of
//! section 6's shares of `B`, **a labelled stand-in** (decision (c), the engine's own: every
//! joint's `across`, its `share`, `breadth` and `ball_line_along`, and the arcs' `x_k` rest on it);
//! the toes parallel to the foot's axis, **unresolved** ([`TOE_POSE`], decision (e)).
//! Domínguez-Maldonado 2014's protrusions against head II and row V's percentage of ray II (B11
//! section 9 (b), [`B11_DOMINGUEZ`], CC BY) for each joint's `stagger_filed` and the chain's
//! `ray_2_length`; each joint's `stagger` (`α_k`) and `along` are the engine's own. Parham's row 9
//! is on the hallux's `tip` (over the distal phalanx; its place along not filed) and row 10 on the
//! chain's numbers as `greatest_height` (the highest lesser toe's phalanges, the toe recorded, the
//! second on 65.5%; 72.9%; its place along not filed): no node stands where either is read (section
//! 12, part 4). Alabi 2016 (non-commercial) is a "compared against" record only, on each tip's
//! `free`; Parham's heel to the fifth tip (row 28) likewise on the fifth tip's `tip_from_heel`.
//!
//! **Owed by name:** each toe's `breadth` range ([`TOE_SECTIONS`]); each tip's `free` range and the
//! interphalangeal joints and nails ([`TOE_JOINTS`], decision (h); section 12, part 5, request 20).
//! The ball line's drop read along the medial border (R0, build item 24a, request 23); the toes'
//! hinge (build item 27). The arch ([`ARCH`]) is named by part 9 and carried by no number: the text
//! attaches it to none (listed, not guessed).
//!
//! **The height relations** ("the hallux under the greatest toe height", "the toes below the
//! ball") cannot fail on any body today: every height is a fixed share of `FL` (Parham's rows over
//! his row 25), so their order is the rows' order. They are kept, each with a seeded fault, for the
//! day a population's numbers set the heights.
//!
//! **Labels of numbers made of both** (the lead's decisions of 2026-12-08, as the hand's finger
//! lengths are labelled): a filed share or slope times a corpus dimension stays filed, with the
//! filed sample. `drop` is the corpus's `foot_breadth_horizontal` `B` times Parham's slope
//! (24 − 27)/26; the lateral point's `along` is the corpus's `ball_of_foot_length` `BL` less that
//! `drop`; `toe_breadth_13` is `B` times Parham's 33/26; each `height` is `foot_length` `FL` times
//! Parham's row over his 25; each `tip_from_heel` of toes 2 to 5 is `FL` times Seal's share. `scale`
//! (`FL` over Parham's 25) is labelled by the corpus dimension it scales, as the hand's `scale` is
//! (`Corpus("hand")`, the hand link over Greiner's), the filed row beside it. `ankle_along` is the
//! engine's own, as the hand's own constants are: `specula_corpus::body::ANKLE_ALONG_FOOT` is the
//! engine's choice from one survey, not a corpus dimension.

use super::Homo;
use crate::nervus::planum::{Chain, Digit, Feature, Point};
use crate::nervus::vinculum::{Age, Compared, Count, Kind, Licence, Number, RangeKind, Ranged, Sample, Sexes, Size, Source, SourceRange, Statistic, Target};
use specula_core::numerus::Unit;
use specula_corpus::Sex;
use std::fmt;

/// Parham 1992 as A10 files it (section 1), its id as "Source ids" gives it.
pub const A10_PARHAM: &str = "A10-foot-dimensions.section1";
/// Seal 2025 (and Alabi 2016, compared only) as B10 files them (section 2.2).
pub const B10_SEAL: &str = "B10-measured-landmarks-hands-feet-trunk.section2_2";
/// Domínguez-Maldonado 2014 as B11 files it (section 9 (b)), its id as section 12 part 4 gives it.
pub const B11_DOMINGUEZ: &str = "B11-eye-height-sellion-orbit-toes-fingers.section9";
/// What the toes' direction at rest waits on (decision (e); request 10).
pub const TOE_POSE: &str = "fabrica.12.toe_pose";
/// What the interphalangeal joints, the nails and each toe's free length's range wait on
/// (decision (h); request 9).
pub const TOE_JOINTS: &str = "fabrica.12.toe_joints";
/// What the toes' sections and thickness wait on (part 9; request 10).
pub const TOE_SECTIONS: &str = "fabrica.12.toe_sections";
/// What the arch waits on (part 9: Parham's arch heights, 6 and 7, filed and not read here).
pub const ARCH: &str = "fabrica.12.arch";

/// The toes, medial to lateral (decision (j)).
pub const DIGITS: [&str; 5] = ["hallux", "toe_2", "toe_3", "toe_4", "toe_5"];
/// A toe's joints: its base, then its tip hanging from it.
pub const JOINTS: [&str; 2] = ["mtp", "tip"];
/// The features on `foot_l.tail` and their points.
pub const HEEL: (&str, [&str; 1]) = ("heel", ["pternion"]);
pub const BALL: (&str, [&str; 2]) = ("ball", ["medial", "lateral"]);
/// The nodes one foot adds (part 6): three feature points and five toes of two (13).
pub const FOOT_NODES: usize = 3 + DIGITS.len() * JOINTS.len();

// Parham 1992's rows as A10 section 1 prints them (FABRICA section 12, "The toes, placed", part 1),
// cm, [men, women], each (mean, SD).
/// 8, ball-of-foot height.
const P8: [(f64, f64); 2] = [(3.91, 0.28), (3.59, 0.24)];
/// 9, first toe height.
const P9: [(f64, f64); 2] = [(2.20, 0.21), (1.94, 0.20)];
/// 10, maximum toe height.
const P10: [(f64, f64); 2] = [(2.55, 0.26), (2.30, 0.22)];
/// 11, outside ball-of-foot height.
const P11: [(f64, f64); 2] = [(2.93, 0.28), (2.70, 0.23)];
/// 24, ball-of-foot length.
const P24: [(f64, f64); 2] = [(19.67, 1.07), (17.75, 1.10)];
/// 25, foot length.
const P25: [(f64, f64); 2] = [(26.96, 1.37), (24.38, 1.30)];
/// 26, ball breadth horizontal.
const P26: [(f64, f64); 2] = [(10.09, 0.54), (9.14, 0.46)];
/// 27, outside ball-of-foot length.
const P27: [(f64, f64); 2] = [(16.66, 1.01), (14.92, 0.98)];
/// 28, heel to the fifth toe's tip (compared only).
const P28: [(f64, f64); 2] = [(21.72, 1.14), (19.57, 1.12)];
/// 33, first-to-third toe breadth.
const P33: [(f64, f64); 2] = [(7.19, 0.53), (6.44, 0.43)];

/// Seal 2025's pternion to each toe's most forward point, right foot (B10 section 2.2), cm,
/// [men, women], toes 1 to 5, each (mean, SD).
const SEAL: [[(f64, f64); 5]; 2] = [
    [(23.13, 1.03), (22.74, 1.10), (21.93, 1.13), (20.60, 1.15), (18.99, 1.00)],
    [(21.30, 1.35), (20.85, 1.45), (20.18, 1.48), (19.02, 1.47), (17.53, 1.40)],
];
/// Alabi 2016's tip to MTP crease, right foot (B10 section 2.2), mm, [men, women]: compared only.
const ALABI: [[f64; 5]; 2] = [[49.63, 36.92, 30.35, 25.55, 22.21], [45.73, 33.31, 26.63, 22.89, 19.77]];
/// Domínguez-Maldonado 2014's protrusion of each metatarsal head against head II (B11 section 9
/// (b), Table 3), mm, [men, women], heads I to V (II is 0 by definition): radial differences of the
/// heads' distal points about the pivot (section 12, part 1).
const DOMINGUEZ: [[f64; 5]; 2] = [[0.58, 0.0, -4.87, -12.33, -21.93], [1.43, 0.0, -3.87, -9.60, -17.88]];
/// Row V as a percentage of ray II's length (B11 section 9 (b), from the abstract), [men, women].
const DOMINGUEZ_V_PERCENT: [f64; 2] = [-17.05, -15.54];

/// Section 6's split of `W` over toes 1 to 3, and of the rest over toes 4 and 5 (the engine's own).
const SPLIT_13: [f64; 3] = [0.40, 0.30, 0.30];
const SPLIT_45: [f64; 2] = [0.8, 0.7];
/// Half the last printed digit (Parham's and Seal's values are printed to 0.01 cm).
const HALF_DIGIT: f64 = 0.005;
/// The human ranges' samples, by sex.
const PARHAM_RANGE_SAMPLE: [&str; 2] = ["parham-1992-men", "parham-1992-women"];
const SEAL_RANGE_SAMPLE: [&str; 2] = ["seal-2025-men", "seal-2025-women"];

/// Parham 1992's sample (part 6), the person's sex's rows (0 men, 1 women).
pub fn parham_sample(row: usize) -> Sample {
    Sample {
        study: "parham-1992".into(),
        population: "US Army recruits, Fort Jackson, 1985, standing, weight on both feet".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(293), women: Count::Of(491) },
        age: Age::NotGiven,
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

/// Seal 2025's sample (part 6): Rajasthan, 128 men and 77 women aged 17 to 26, licence unclear and
/// used (the owner's decision).
pub fn seal_sample(row: usize) -> Sample {
    Sample {
        study: "seal-2025".into(),
        population: "Rajasthan, North-west India".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(128), women: Count::Of(77) },
        age: Age::Years { least: 17, most: 26 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::UnclearUsed,
    }
}

/// Domínguez-Maldonado 2014's sample (section 12, parts 1 and 4): 169 feet of 105 Seville students,
/// the people of each sex not filed (the counts by sex are feet), so `NotGiven`; the age as words
/// (B11: mean 23.6 years, SD 2.7, none under 20); CC BY.
pub fn dominguez_sample(row: usize) -> Sample {
    Sample {
        study: "dominguez-maldonado-2014".into(),
        population: "Seville students, 169 feet (97 men's, 72 women's) of 105 people, weight-bearing radiographs".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::NotGiven, women: Count::NotGiven },
        age: Age::Said("students, none under twenty".into()),
        statistic: Statistic::MeasuredMean,
        licence: Licence::CcBy,
    }
}

/// Alabi 2016's sample (part 1): non-commercial, compared against only.
pub fn alabi_sample(row: usize) -> Sample {
    Sample {
        study: "alabi-2016".into(),
        population: "Igbo, Nigeria".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(210), women: Count::Of(210) },
        age: Age::Years { least: 18, most: 65 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::NonCommercial,
    }
}

/// Why the toes' numbers made no plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A corpus dimension the foot reads is not the body's.
    Dimension { name: &'static str },
    /// The person has no such foot bone, or it gives no frame.
    NoFoot { bone: &'static str },
    /// A validity relation fails (part 7): where (a toe, or `ball`), which relation, and its two
    /// sides (metres, or shares).
    Relation { digit: &'static str, relation: &'static str, left: f64, right: f64 },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Dimension { name } => write!(f, "the body has no corpus dimension '{name}', which the toes read"),
            Refused::NoFoot { bone } => write!(f, "the person has no bone '{bone}' with a frame"),
            Refused::Relation { digit, relation, left, right } => write!(f, "the relation '{relation}' fails at the {digit}: {left} against {right}"),
        }
    }
}

/// The seeded faults (tests only): each `false` here, each meant to break one relation.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// `d` negated: the ball line rises to the lateral side.
    drop_negative: bool,
    /// `d` ten times: the lateral point behind the pternion.
    drop_tenfold: bool,
    /// Toe 5's share split as toe 4's (0.8 : 0.8): the shares overfill the ball.
    shares_overfill: bool,
    /// The hallux's tip at Seal's printed length, not `FL`.
    hallux_at_seal: bool,
    /// The medial point at Parham's ball length scaled, not `BL`.
    medial_at_parham: bool,
    /// Seal's hallux typed as 22.00 cm (men): toe 2 longer.
    hallux_short: bool,
    /// Toes 3 and 4's Seal rows swapped.
    tips_swapped: bool,
    /// Toe 5's tip at its share of `BL`, not `FL`: behind its base.
    tip_of_ball: bool,
    /// The lateral point at `BL` + `d`.
    lateral_forward: bool,
    /// The greatest toe height typed as the ball's (row 8 for 10).
    toe_height_of_ball: bool,
    /// The hallux's height typed as the greatest toe height (row 10 for 9).
    hallux_height_of_greatest: bool,
    /// The feet left out of the person's plan (the plan before the toes were placed).
    omitted: bool,
    /// The joints placed by Domínguez's millimetres, `u_k` = `BL` + `P_k` − `P_I` (section 12,
    /// part 9).
    stagger_unshared: bool,
    /// Heads III and IV's protrusions swapped.
    stagger_swapped: bool,
    /// `α_k` of toes 2 to 4 the ball line's share: each joint on the first-to-fifth line.
    joints_on_the_ball_line: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { drop_negative: false, drop_tenfold: false, shares_overfill: false, hallux_at_seal: false, medial_at_parham: false, hallux_short: false, tips_swapped: false, tip_of_ball: false, lateral_forward: false, toe_height_of_ball: false, hallux_height_of_greatest: false, omitted: false, stagger_unshared: false, stagger_swapped: false, joints_on_the_ball_line: false }) };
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

/// Whether the feet are left out of the person's plan (a test-only fault; `false` otherwise).
pub(super) fn left_out() -> bool {
    faults().omitted
}

/// `a > b`, false for a NaN.
fn above(a: f64, b: f64) -> bool {
    a.partial_cmp(&b) == Some(std::cmp::Ordering::Greater)
}

/// `a <= b`, false for a NaN.
fn at_most(a: f64, b: f64) -> bool {
    matches!(a.partial_cmp(&b), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal))
}

/// A corpus dimension of the body, metres.
fn dim(man: &Homo, name: &'static str) -> Result<f64, Refused> {
    man.body().dimension(name).map(|mm| mm / 1000.0).ok_or(Refused::Dimension { name })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// One toe's numbers (metres, in the foot's frame from the pternion).
#[derive(Clone, Debug, PartialEq)]
pub struct Toe {
    /// Its share of `B` (section 6's split, the engine's own), and `c`, its base's distance from
    /// the medial point in shares of `B` (the shares before it plus half its own).
    pub share: f64,
    pub c: f64,
    /// The ball-line point: along (`BL − d c`) and across (`B (1/2 − c)`, the joint's across too),
    /// where `share` and `breadth` are taken (section 12, part 4).
    pub ball_line: [f64; 2],
    /// The joint's (`mtp`'s) along, `u_k` = `BL` − `drop` `α_k` (section 12, part 3).
    pub joint: f64,
    /// `α_k`, the joint's share of `drop` from the hallux's (0) to the fifth's (1).
    pub stagger: f64,
    /// The tip's along (`FL` for the hallux, `FL T_k / T_1` for the others); across, its joint's.
    pub tip: f64,
    /// `T_k / T_1` (Seal's shares; 1 for the hallux).
    pub tip_share: f64,
    /// `tip − joint`.
    pub free: f64,
}

/// One foot's numbers (part 2 to 5), the same for both feet (the right is the left's twin).
#[derive(Clone, Debug, PartialEq)]
pub struct Foot {
    /// The sex's row of the filed tables (0 men, 1 women).
    pub row: usize,
    /// The corpus's `FL`, `BL` and `B`.
    pub length: f64,
    pub ball: f64,
    pub breadth: f64,
    /// `s_f`: `FL` over Parham's foot length (25).
    pub scale: f64,
    /// `d`: the ball line's drop to the lateral side.
    pub drop: f64,
    /// `W`, Parham's first-to-third toe breadth over his ball breadth.
    pub w: f64,
    /// The ball's medial point's along and the lateral point's along.
    pub medial: f64,
    pub lateral: f64,
    /// Hallux, toe 2 (the greatest toe height), the ball's medial and lateral heights.
    pub heights: [f64; 4],
    /// Hallux to toe 5.
    pub toes: [Toe; 5],
    /// `R`, ray II's length (metres): Domínguez's row V over its percentage (section 12, part 3).
    pub ray_2: f64,
    /// `foot_l` as built: its direction, side and across (the model's frame) and its length.
    pub frame: [[f64; 3]; 3],
    pub bone_length: f64,
}

impl Foot {
    /// The person's foot (parts 2 to 5), checked by [`Foot::check`].
    pub fn of(man: &Homo) -> Result<Foot, Refused> {
        let row = usize::from(man.body().sex() == Sex::Female);
        let fault = faults();
        let (length, ball, breadth) = (dim(man, "foot_length")?, dim(man, "ball_of_foot_length")?, dim(man, "foot_breadth_horizontal")?);
        let no_foot = Refused::NoFoot { bone: "foot_l" };
        let bone = man.bones.iter().find(|b| b.name == "foot_l").ok_or(no_foot.clone())?;
        // The built bone's frame, as the skeleton reads it (f32 ends; `nervus::sectio::frame`):
        // the direction, the side (the bone's, else +X, else +Z, square to the direction), across.
        let (h, t) = (bone.head.map(|v| f64::from(v as f32)), bone.tail.map(|v| f64::from(v as f32)));
        let along = [0, 1, 2].map(|k| t[k] - h[k]);
        let bone_length = dot(along, along).sqrt();
        if !at_most(f64::from(crate::caro::LEAST_LENGTH), bone_length) {
            return Err(no_foot);
        }
        let e = along.map(|x| x / bone_length);
        let pick = |side: [f64; 3]| {
            let d = dot(side, e);
            let s = [0, 1, 2].map(|k| side[k] - d * e[k]);
            let l = dot(s, s).sqrt();
            (l > 1e-6 * dot(side, side).sqrt().max(1e-30)).then(|| s.map(|x| x / l))
        };
        let fallback = if e[0].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let side = bone.side.map(|v| v.map(|x| f64::from(x as f32))).and_then(pick).or_else(|| pick(fallback)).unwrap_or([1.0, 0.0, 0.0]);
        let frame = [e, side, cross(e, side)];

        let cm = |v: f64| v / 100.0;
        let scale = length / cm(P25[row].0);
        let mut drop = breadth * (P24[row].0 - P27[row].0) / P26[row].0;
        if fault.drop_negative {
            drop = -drop;
        }
        let ball_drop = if fault.drop_tenfold { 10.0 * drop } else { drop };
        let w = P33[row].0 / P26[row].0;
        let rest = 1.0 - w;
        let fifth = if fault.shares_overfill { SPLIT_45[0] } else { SPLIT_45[1] };
        let shares = [SPLIT_13[0] * w, SPLIT_13[1] * w, SPLIT_13[2] * w, rest * SPLIT_45[0] / (SPLIT_45[0] + SPLIT_45[1]), rest * fifth / (SPLIT_45[0] + SPLIT_45[1])];
        let mut seal = SEAL[row].map(|(mean, _)| mean);
        if fault.hallux_short {
            seal[0] = 22.00;
        }
        if fault.tips_swapped {
            seal.swap(2, 3);
        }
        let medial = if fault.medial_at_parham { scale * cm(P24[row].0) } else { ball };
        let lateral = if fault.lateral_forward { ball + ball_drop } else { ball - ball_drop };
        let mut before = 0.0;
        let cs: [f64; 5] = std::array::from_fn(|k| {
            let c = before + shares[k] / 2.0;
            before += shares[k];
            c
        });
        // The ball-line points (`BL − d c`, `B (1/2 − c)`): the stand-in's across of every joint.
        let lines = cs.map(|c| [ball - drop * c, breadth * (0.5 - c)]);
        // The joints (section 12, part 3), `R` and `x` in metres. `R` is row V over its percentage
        // of ray II: both are negative, so their quotient is the length (21.93 / 0.1705 = 128.62;
        // 17.88 / 0.1554 = 115.06 mm).
        let mut protrusion = DOMINGUEZ[row].map(|p| p / 1000.0);
        if fault.stagger_swapped {
            protrusion.swap(2, 3);
        }
        let ray_2 = protrusion[4] / (DOMINGUEZ_V_PERCENT[row] / 100.0);
        let arc: [f64; 5] = std::array::from_fn(|k| {
            let (radius, x) = (ray_2 + protrusion[k], lines[k][1] - lines[1][1]);
            (radius * radius - x * x).sqrt()
        });
        let staggers: [f64; 5] = std::array::from_fn(|k| match k {
            1..=3 if fault.joints_on_the_ball_line => (cs[k] - cs[0]) / (cs[4] - cs[0]),
            _ => (arc[0] - arc[k]) / (arc[0] - arc[4]),
        });
        let toes = std::array::from_fn(|k| {
            // `u_k` from `drop`, the same `drop` the ball-line points use, never from `lateral`.
            let joint = if fault.stagger_unshared { ball + protrusion[k] - protrusion[0] } else { ball - drop * staggers[k] };
            let tip_share = seal[k] / seal[0];
            let tip = match k {
                0 if fault.hallux_at_seal => cm(SEAL[row][0].0),
                0 => length,
                4 if fault.tip_of_ball => ball * tip_share,
                _ => length * tip_share,
            };
            Toe { share: shares[k], c: cs[k], ball_line: lines[k], joint, stagger: staggers[k], tip, tip_share, free: tip - joint }
        });
        let greatest = if fault.toe_height_of_ball { P8[row].0 } else { P10[row].0 };
        let first = if fault.hallux_height_of_greatest { P10[row].0 } else { P9[row].0 };
        let heights = [first, greatest, P8[row].0, P11[row].0].map(|h| length * h / P25[row].0);
        let foot = Foot { row, length, ball, breadth, scale, drop: ball_drop, w, medial, lateral, heights, toes, ray_2, frame, bone_length };
        foot.check()?;
        Ok(foot)
    }

    /// The validity relations (part 7), each refused by name, never clamped.
    pub fn check(&self) -> Result<(), Refused> {
        let fail = |digit: &'static str, relation: &'static str, left: f64, right: f64| Err(Refused::Relation { digit, relation, left, right });
        if !above(self.drop, 0.0) {
            return fail("ball", "the ball line falls back to the lateral side", self.drop, 0.0);
        }
        if !above(self.lateral, 0.0) {
            return fail("ball", "the lateral ball point ahead of the pternion", self.lateral, 0.0);
        }
        let sum: f64 = self.toes.iter().map(|t| t.share).sum();
        if !at_most((sum - 1.0).abs(), 1.0e-12) {
            return fail("ball", "the shares fill the ball", sum, 1.0);
        }
        if !at_most((self.toes[0].tip - self.length).abs(), 1.0e-12 * self.length) {
            return fail(DIGITS[0], "the hallux's tip at FL", self.toes[0].tip, self.length);
        }
        if !at_most((self.medial - self.ball).abs(), 1.0e-12 * self.ball) {
            return fail("ball", "the medial point at BL", self.medial, self.ball);
        }
        // Section 12, part 9: the joints, before the tips are judged against them.
        let protrusions = "the first and fifth joints at the protrusions";
        if !at_most((self.toes[0].joint - self.ball).abs(), 1.0e-12 * self.ball) {
            return fail(DIGITS[0], protrusions, self.toes[0].joint, self.ball);
        }
        let fifth = self.ball - self.drop;
        if !at_most((self.toes[4].joint - fifth).abs(), 1.0e-12 * self.ball) {
            return fail(DIGITS[4], protrusions, self.toes[4].joint, fifth);
        }
        for k in 2..5 {
            if !above(self.toes[k - 1].joint, self.toes[k].joint) {
                return fail(DIGITS[k], "the lesser toes' joints in order", self.toes[k].joint, self.toes[k - 1].joint);
            }
        }
        let (c1, c5) = (self.toes[0].c, self.toes[4].c);
        for k in 1..4 {
            let line = (self.toes[k].c - c1) / (c5 - c1);
            if !above(line, self.toes[k].stagger) {
                return fail(DIGITS[k], "the middle joints ahead of the first-to-fifth line", self.toes[k].stagger, line);
            }
        }
        for k in 1..5 {
            if !above(1.0, self.toes[k].tip_share) {
                return fail(DIGITS[k], "the hallux the longest", self.toes[k].tip_share, 1.0);
            }
        }
        for k in 1..5 {
            if !above(self.toes[k - 1].tip, self.toes[k].tip) {
                return fail(DIGITS[k], "tips in order", self.toes[k].tip, self.toes[k - 1].tip);
            }
        }
        for (k, t) in self.toes.iter().enumerate() {
            if !above(t.free, 0.0) {
                return fail(DIGITS[k], "each tip ahead of its base", t.free, 0.0);
            }
        }
        if !above(self.toes[4].tip, self.lateral) {
            return fail(DIGITS[4], "the fifth's tip ahead of the lateral ball point", self.toes[4].tip, self.lateral);
        }
        // 22.0 < 25.5 < 39.1 (man; Parham's units): the hallux under the greatest toe height,
        // that under the ball's (part 7's chain, two relations by name).
        let [hallux, greatest, ball, _] = self.heights;
        if !above(greatest, hallux) {
            return fail(DIGITS[0], "the hallux under the greatest toe height", hallux, greatest);
        }
        if !above(ball, greatest) {
            return fail(DIGITS[1], "the toes below the ball", greatest, ball);
        }
        Ok(())
    }

    /// Alabi 2016 interdigital web-to-tip free toe lengths (metres, toes 1 to 5), scaled by this
    /// foot's length over Parham's row 25 (`FL / 0.2696` men, `FL / 0.2438` women) so 3D hero feet
    /// place the interdigital web commissure ring (`f_web`) at the true anatomical free-toe line
    /// without altering the filed MTP `joint` / `free` plan nodes.
    pub fn alabi_free_lengths(&self) -> [f64; 5] {
        ALABI[self.row].map(|mm| (mm / 1000.0) * self.scale)
    }

    /// A step on the ground of `du` forward and `dv` toward the medial side (`dw` up) in the
    /// left foot's frame, as `foot_l`'s `t` (bone lengths) and offset (side, across; metres): the
    /// model vector (−`dv`, `dw`, `du`) read on the built bone's axes (part 2's conversion).
    pub fn local(&self, [du, dv, dw]: [f64; 3]) -> (f64, [f64; 2]) {
        let v = [-dv, dw, du];
        let [e, s, a] = self.frame;
        (dot(v, e) / self.bone_length, [dot(v, s), dot(v, a)])
    }

    /// A direction (`u`, `v`, `w`) of the left foot in `foot_l`'s frame.
    pub fn ray(&self, [u, v, w]: [f64; 3]) -> [f64; 3] {
        let m = [-v, w, u];
        self.frame.map(|axis| dot(m, axis))
    }

    /// A human range of a filed sample on a share (part 8, section 11's rounding rule: every printed
    /// mean and SD widened by half its last digit), times the person's own `of`, its most cut at
    /// `cut` (part 8: a share's end above 1 is cut at 1).
    fn human(&self, mean_sd: (f64, f64), over: f64, of: f64, cut: Option<f64>, seal: bool) -> SourceRange {
        let (least, most) = super::facies::human_ratio(mean_sd.0, mean_sd.1, over, HALF_DIGIT);
        let most = cut.map_or(most, |c| most.min(c));
        let (kind, source, sample) = if seal {
            (RangeKind::Human { sample: SEAL_RANGE_SAMPLE[self.row].to_owned() }, B10_SEAL, seal_sample(self.row))
        } else {
            (RangeKind::Human { sample: PARHAM_RANGE_SAMPLE[self.row].to_owned() }, A10_PARHAM, parham_sample(self.row))
        };
        SourceRange::Range(Ranged { kind, least: least * of, most: most * of, source: source.to_owned(), sample, sum: None })
    }

    /// The left foot's toe chain and its two features (heel, ball); the right's are their twins by
    /// the plan's mirror.
    pub fn plan_parts(&self) -> (Chain, [Feature; 2]) {
        let row = self.row;
        let (m, r, deg) = (Unit::M, Unit::Ratio, Unit::Deg);
        let cm = |v: f64| v / 100.0;
        let parham = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(A10_PARHAM.to_owned())).with_sample(parham_sample(row));
        let seal = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(B10_SEAL.to_owned())).with_sample(seal_sample(row));
        let dominguez = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(B11_DOMINGUEZ.to_owned())).with_sample(dominguez_sample(row));
        let own = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Engine);
        let corpus = |name: &str, value: f64, unit: Unit, d: &str| Number::new(name, value, unit, Source::Corpus(d.to_owned()));
        let owed = |item: &str| SourceRange::Owed { item: item.to_owned() };
        let point = |name: &str, kind: Kind, (t, offset): (f64, [f64; 2]), direction: [f64; 3], numbers: Vec<Number>| Point { name: name.to_owned(), kind, t, offset, direction, numbers };
        let fl = self.length;
        let height = |name: &str, k: usize, mean_sd: (f64, f64)| parham(name, self.heights[k], m).with_range(self.human(mean_sd, P25[row].0, fl, None, false));
        let ball_u = self.ball;
        // The features (part 2), from the ball (`u` = `BL`, `v` = 0).
        let pternion = point(HEEL.1[0], Kind::Extreme, self.local([-ball_u, 0.0, 0.0]), self.ray([-1.0, 0.0, 0.0]), vec![own("ankle_along", specula_corpus::body::ANKLE_ALONG_FOOT, r)]);
        let medial = point(
            BALL.1[0],
            Kind::Extreme,
            self.local([self.medial - ball_u, self.breadth / 2.0, 0.0]),
            self.ray([0.0, 1.0, 0.0]),
            vec![corpus("along", self.medial, m, "ball_of_foot_length"), own("across", self.breadth / 2.0, m), height("height", 2, P8[row]), parham("height_filed", cm(P8[row].0), m)],
        );
        let lateral = point(
            BALL.1[1],
            Kind::Extreme,
            self.local([self.lateral - ball_u, -self.breadth / 2.0, 0.0]),
            self.ray([0.0, -1.0, 0.0]),
            vec![
                // `BL` (corpus) less `drop`; `drop` is `B` (corpus `foot_breadth_horizontal`)
                // times Parham's slope (24 − 27)/26: filed, with Parham's sample (module doc).
                parham("along", self.lateral, m),
                parham("drop", self.drop, m),
                parham("outside_ball_filed", cm(P27[row].0), m),
                parham("ball_length_filed", cm(P24[row].0), m),
                own("across", -self.breadth / 2.0, m),
                height("height", 3, P11[row]),
                parham("height_filed", cm(P11[row].0), m),
            ],
        );
        let feature = |name: &str, points: Vec<Point>| Feature { name: name.to_owned(), parent: "foot_l.tail".into(), target: Target::Own, points, numbers: Vec::new(), numbers_only: true, twinned: true };
        let features = [feature(HEEL.0, vec![pternion]), feature(BALL.0, vec![medial, lateral])];

        // The toes (parts 3 to 6).
        let alabi = |k: usize, rests: bool| Compared {
            source: B10_SEAL.to_owned(),
            sample: alabi_sample(row),
            reads: ALABI[row][k] / 1000.0,
            unit: m,
            note: if rests { "tip to the MTP crease, not the joint; ours rests on the arcs with the stand-in's across (section 12, part 3)".into() } else { "tip to the MTP crease, not the joint (part 3)".into() },
        };
        let digits = self
            .toes
            .iter()
            .enumerate()
            .map(|(k, toe)| {
                // Section 12, part 4: the joint's along (R1, A1 to A3, today's frame: the engine's
                // own), the ball-line point's along (where `share` and `breadth` are taken), the
                // joint's share `α_k` and Domínguez's printed protrusion it is made from.
                let mtp = vec![
                    own("along", toe.joint, m),
                    own("across", toe.ball_line[1], m),
                    own("share", toe.share, r),
                    own("breadth", toe.share * self.breadth, m).with_range(owed(TOE_SECTIONS)),
                    own("turn", 0.0, deg).with_range(SourceRange::Unresolved { item: TOE_POSE.to_owned() }),
                    own("ball_line_along", toe.ball_line[0], m),
                    own("stagger", toe.stagger, r),
                    dominguez("stagger_filed", DOMINGUEZ[row][k] / 1000.0, m),
                ];
                let free = own("free", toe.free, m).with_range(owed(TOE_JOINTS)).with_compared(alabi(k, (1..4).contains(&k)));
                let tip = if k == 0 {
                    // Parham's row 9, over the distal phalanx; its place along not filed: the tip
                    // is the only node on the hallux's distal phalanx (section 12, part 4).
                    vec![corpus("tip_from_heel", toe.tip, m, "foot_length"), free, height("height", 0, P9[row]), parham("height_filed", cm(P9[row].0), m)]
                } else {
                    let (mean, sd) = SEAL[row][k];
                    let mut from_heel = seal("tip_from_heel", toe.tip, m).with_range(self.human((mean, sd), SEAL[row][0].0, fl, Some(1.0), true));
                    if k == 4 {
                        from_heel = from_heel.with_compared(Compared {
                            source: A10_PARHAM.to_owned(),
                            sample: parham_sample(row),
                            reads: fl * P28[row].0 / P25[row].0,
                            unit: m,
                            note: "Parham's heel to the fifth toe's tip (28) over his foot length (25), times foot_length".into(),
                        });
                    }
                    vec![from_heel, seal("share", toe.tip_share, r), seal("tip_filed", cm(SEAL[row][k].0), m), seal("hallux_filed", cm(SEAL[row][0].0), m), free]
                };
                let start = self.local([toe.joint - ball_u, toe.ball_line[1], 0.0]);
                let step = self.local([toe.tip - toe.joint, 0.0, 0.0]);
                Digit {
                    name: DIGITS[k].to_owned(),
                    joints: vec![point(JOINTS[0], Kind::Place, start, self.ray([0.0, 0.0, 1.0]), mtp), point(JOINTS[1], Kind::Extreme, step, self.ray([1.0, 0.0, 0.0]), tip)],
                }
            })
            .collect();
        let chain_numbers = vec![
            corpus("foot_length", fl, m, "foot_length"),
            corpus("ball_length", self.ball, m, "ball_of_foot_length"),
            corpus("ball_breadth", self.breadth, m, "foot_breadth_horizontal"),
            // `FL` over Parham's 25 (beside it): labelled by the dimension it scales, as the hand's.
            corpus("scale", self.scale, r, "foot_length"),
            parham("foot_length_filed", cm(P25[row].0), m),
            parham("ball_breadth_filed", cm(P26[row].0), m),
            parham("toe_breadth_13", self.w * self.breadth, m).with_range(self.human(P33[row], P26[row].0, self.breadth, None, false)),
            parham("toe_breadth_13_filed", cm(P33[row].0), m),
            // Parham's row 10: the highest lesser toe's phalanges, the toe recorded (the second on
            // 65.5%; 72.9%); its place along not filed, so at no node (section 12, part 4).
            height("greatest_height", 1, P10[row]),
            parham("greatest_height_filed", cm(P10[row].0), m),
            // `R`: row V over its percentage; what it runs between (the pivot to head II's distal
            // point) is A1, the engine's reading (section 12, part 3).
            dominguez("ray_2_length", self.ray_2, m),
        ];
        let chain = Chain { name: "toes".into(), parent: "foot_l.tail".into(), target: Target::Own, digits, numbers: chain_numbers, numbers_only: true, twinned: true };
        (chain, features)
    }
}

#[cfg(test)]
mod tests;
