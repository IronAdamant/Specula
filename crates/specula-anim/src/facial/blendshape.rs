//! Full Split Left/Right FACS-56 + ARKit-52 Blendshape, Hand PSD, Nonlinear Corrective
//! Combination, and Split L/R Wrinkle Weight Solver (`aaa_sight_retopo_blendshape_plan.md` §7A–7B).
//!
//! Pure, deterministic, simulation-clean (`BTreeMap`, `0.0..=1.5` bounded weights, zero
//! `HashMap`, zero platform libm, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_core::dmath;

use super::antagonist::{bound_perioral_blendshape_weights, inhibit_au_state, AuSolveMode};
use super::au::{Au, AuState};

/// Number of canonical split L/R atomic facial blendshapes (ARKit-52 + FACS superset).
pub const FACIAL_ATOMIC_COUNT: usize = 56;
/// Number of hand pose-space deformation (PSD) atomic shapes.
pub const HAND_PSD_COUNT: usize = 4;
/// Number of body pose-space deformation (PSD) atomic shapes (driven by Quaternion Geodesic RBF).
pub const BODY_PSD_COUNT: usize = 6;
/// Total canonical atomic shapes (`56` facial + `4` hand PSD + `6` body PSD = `66`).
pub const ATOMIC_SHAPE_COUNT: usize = FACIAL_ATOMIC_COUNT + HAND_PSD_COUNT + BODY_PSD_COUNT;
/// Number of canonical nonlinear corrective combination shapes (`11` facial + `2` hand L/R = `13`).
pub const CORRECTIVE_SHAPE_COUNT: usize = 13;
/// Total canonical blendshapes (`66` atomic + `13` corrective = `79`).
pub const TOTAL_SHAPE_COUNT: usize = ATOMIC_SHAPE_COUNT + CORRECTIVE_SHAPE_COUNT;

/// Named indices into [`ATOMIC_SHAPES`] and [`BlendshapeWeights::atomic`].
pub mod idx {
    // Brows (5)
    pub const BROW_DOWN_L: usize = 0;
    pub const BROW_DOWN_R: usize = 1;
    pub const BROW_INNER_UP: usize = 2;
    pub const BROW_OUTER_UP_L: usize = 3;
    pub const BROW_OUTER_UP_R: usize = 4;
    // Eyes & Gaze-Lid Follow-Through (14)
    pub const EYE_BLINK_L: usize = 5;
    pub const EYE_BLINK_R: usize = 6;
    pub const EYE_SQUINT_L: usize = 7;
    pub const EYE_SQUINT_R: usize = 8;
    pub const EYE_WIDE_L: usize = 9;
    pub const EYE_WIDE_R: usize = 10;
    pub const EYE_LOOK_UP_L: usize = 11;
    pub const EYE_LOOK_UP_R: usize = 12;
    pub const EYE_LOOK_DOWN_L: usize = 13;
    pub const EYE_LOOK_DOWN_R: usize = 14;
    pub const EYE_LOOK_IN_L: usize = 15;
    pub const EYE_LOOK_IN_R: usize = 16;
    pub const EYE_LOOK_OUT_L: usize = 17;
    pub const EYE_LOOK_OUT_R: usize = 18;
    // Cheeks & Nose (5)
    pub const CHEEK_PUFF: usize = 19;
    pub const CHEEK_SQUINT_L: usize = 20;
    pub const CHEEK_SQUINT_R: usize = 21;
    pub const NOSE_SNEER_L: usize = 22;
    pub const NOSE_SNEER_R: usize = 23;
    // Jaw (4)
    pub const JAW_OPEN: usize = 24;
    pub const JAW_FORWARD: usize = 25;
    pub const JAW_LEFT: usize = 26;
    pub const JAW_RIGHT: usize = 27;
    // Lips & Mouth (24)
    pub const MOUTH_CLOSE: usize = 28;
    pub const MOUTH_FUNNEL: usize = 29;
    pub const MOUTH_PUCKER: usize = 30;
    pub const MOUTH_LEFT: usize = 31;
    pub const MOUTH_RIGHT: usize = 32;
    pub const MOUTH_SMILE_L: usize = 33;
    pub const MOUTH_SMILE_R: usize = 34;
    pub const MOUTH_FROWN_L: usize = 35;
    pub const MOUTH_FROWN_R: usize = 36;
    pub const MOUTH_DIMPLE_L: usize = 37;
    pub const MOUTH_DIMPLE_R: usize = 38;
    pub const MOUTH_STRETCH_L: usize = 39;
    pub const MOUTH_STRETCH_R: usize = 40;
    pub const MOUTH_ROLL_LOWER: usize = 41;
    pub const MOUTH_ROLL_UPPER: usize = 42;
    pub const MOUTH_SHRUG_LOWER: usize = 43;
    pub const MOUTH_SHRUG_UPPER: usize = 44;
    pub const MOUTH_PRESS_L: usize = 45;
    pub const MOUTH_PRESS_R: usize = 46;
    pub const MOUTH_LOWER_DOWN_L: usize = 47;
    pub const MOUTH_LOWER_DOWN_R: usize = 48;
    pub const MOUTH_UPPER_UP_L: usize = 49;
    pub const MOUTH_UPPER_UP_R: usize = 50;
    pub const MOUTH_UPPER_LIP_TIGHTEN: usize = 51;
    // Neck & Chin (4)
    pub const CHIN_RAISE: usize = 52;
    pub const NECK_PLATYSMA_L: usize = 53;
    pub const NECK_PLATYSMA_R: usize = 54;
    pub const NOSTRIL_FLARE: usize = 55;
    // Hand PSD (4)
    pub const HAND_GRIP_PAD_L: usize = 56;
    pub const HAND_GRIP_PAD_R: usize = 57;
    pub const THUMB_OPPOSE_WEB_L: usize = 58;
    pub const THUMB_OPPOSE_WEB_R: usize = 59;
    // Body PSD (6) — driven by Quaternion Geodesic RBF (`rbf.rs`)
    pub const WRIST_TWIST_PAD_L: usize = 60;
    pub const WRIST_TWIST_PAD_R: usize = 61;
    pub const SHOULDER_RAISE_PAD_L: usize = 62;
    pub const SHOULDER_RAISE_PAD_R: usize = 63;
    pub const HIP_FLEX_PAD_L: usize = 64;
    pub const HIP_FLEX_PAD_R: usize = 65;
}

/// Canonical split Left/Right atomic blendshape vocabulary (`56` facial + `4` hand PSD + `6` body PSD = `66`).
pub const ATOMIC_SHAPES: [&str; ATOMIC_SHAPE_COUNT] = [
    // Brows (5)
    "browDownL",
    "browDownR",
    "browInnerUp",
    "browOuterUpL",
    "browOuterUpR",
    // Eyes & Gaze-Lid Follow-Through (14)
    "eyeBlinkL",
    "eyeBlinkR",
    "eyeSquintL",
    "eyeSquintR",
    "eyeWideL",
    "eyeWideR",
    "eyeLookUpL",
    "eyeLookUpR",
    "eyeLookDownL",
    "eyeLookDownR",
    "eyeLookInL",
    "eyeLookInR",
    "eyeLookOutL",
    "eyeLookOutR",
    // Cheeks & Nose (5)
    "cheekPuff",
    "cheekSquintL",
    "cheekSquintR",
    "noseSneerL",
    "noseSneerR",
    // Jaw (4)
    "jawOpen",
    "jawForward",
    "jawLeft",
    "jawRight",
    // Lips & Mouth (24)
    "mouthClose",
    "mouthFunnel",
    "mouthPucker",
    "mouthLeft",
    "mouthRight",
    "mouthSmileL",
    "mouthSmileR",
    "mouthFrownL",
    "mouthFrownR",
    "mouthDimpleL",
    "mouthDimpleR",
    "mouthStretchL",
    "mouthStretchR",
    "mouthRollLower",
    "mouthRollUpper",
    "mouthShrugLower",
    "mouthShrugUpper",
    "mouthPressL",
    "mouthPressR",
    "mouthLowerDownL",
    "mouthLowerDownR",
    "mouthUpperUpL",
    "mouthUpperUpR",
    "mouthUpperLipTighten",
    // Neck & Chin (4)
    "chinRaise",
    "neckPlatysmaL",
    "neckPlatysmaR",
    "nostrilFlare",
    // Hand PSD (4)
    "handGripPadL",
    "handGripPadR",
    "thumbOpposeWebL",
    "thumbOpposeWebR",
    // Body PSD (6)
    "wristTwistPadL",
    "wristTwistPadR",
    "shoulderRaisePadL",
    "shoulderRaisePadR",
    "hipFlexPadL",
    "hipFlexPadR",
];

/// One multiplicative factor in a nonlinear [`CorrectiveRule`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectiveFactor {
    /// Reads a single atomic shape weight `atomic[idx]`.
    Single(usize),
    /// Reads the bilateral mean `0.5 * (atomic[left] + atomic[right])`.
    MeanPair(usize, usize),
}

impl CorrectiveFactor {
    #[inline]
    fn eval(self, atomic: &[f32; ATOMIC_SHAPE_COUNT]) -> f32 {
        match self {
            CorrectiveFactor::Single(i) => atomic[i],
            CorrectiveFactor::MeanPair(l, r) => 0.5 * (atomic[l] + atomic[r]),
        }
    }
}

/// Declarative nonlinear corrective combination rule (geometric mean `(∏_k factor_k)^(1/k)`,
/// `0.0` if any factor is `<= 0.0`, clamped to `0.0..=1.5`).
///
/// Using the geometric mean instead of a raw product keeps multi-factor correctives strictly
/// `0.0` when any driver is inactive and `1.0` when all drivers are `1.0`, while scaling
/// **linearly** with uniform blend progress `u` (`(u^k)^(1/k) == u`) so mid-blend poses (`u = 0.5`)
/// receive 50% elastic correction instead of lagging at `0.5^3 = 12.5%`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorrectiveRule {
    pub name: &'static str,
    pub factors: &'static [CorrectiveFactor],
}

impl CorrectiveRule {
    /// Evaluates the deterministic geometric mean of this rule's atomic factors in `0.0..=1.5`.
    #[inline]
    pub fn evaluate(&self, atomic: &[f32; ATOMIC_SHAPE_COUNT]) -> f32 {
        if self.factors.is_empty() {
            return 0.0;
        }
        let mut prod = 1.0f64;
        for f in self.factors {
            let w = f.eval(atomic);
            if !w.is_finite() || w <= 0.0 {
                return 0.0;
            }
            prod *= f64::from(w);
        }
        let val = match self.factors.len() {
            1 => prod,
            2 => prod.sqrt(),
            k => dmath::exp_f64(dmath::ln_f64(prod) / (k as f64)),
        };
        clamp_weight(val as f32)
    }
}

/// Canonical 13 nonlinear corrective combination shapes (`11` facial + symmetric L/R hand grip-thumb).
pub const CORRECTIVE_SHAPES: [CorrectiveRule; CORRECTIVE_SHAPE_COUNT] = [
    CorrectiveRule {
        name: "corr_jawOpen_upperUp_lowerDown",
        factors: &[
            CorrectiveFactor::Single(idx::JAW_OPEN),
            CorrectiveFactor::MeanPair(idx::MOUTH_UPPER_UP_L, idx::MOUTH_UPPER_UP_R),
            CorrectiveFactor::MeanPair(idx::MOUTH_LOWER_DOWN_L, idx::MOUTH_LOWER_DOWN_R),
        ],
    },
    CorrectiveRule {
        name: "corr_jawOpen_smileL",
        factors: &[CorrectiveFactor::Single(idx::JAW_OPEN), CorrectiveFactor::Single(idx::MOUTH_SMILE_L)],
    },
    CorrectiveRule {
        name: "corr_jawOpen_smileR",
        factors: &[CorrectiveFactor::Single(idx::JAW_OPEN), CorrectiveFactor::Single(idx::MOUTH_SMILE_R)],
    },
    CorrectiveRule {
        name: "corr_blinkL_squintL",
        factors: &[CorrectiveFactor::Single(idx::EYE_BLINK_L), CorrectiveFactor::Single(idx::CHEEK_SQUINT_L)],
    },
    CorrectiveRule {
        name: "corr_blinkR_squintR",
        factors: &[CorrectiveFactor::Single(idx::EYE_BLINK_R), CorrectiveFactor::Single(idx::CHEEK_SQUINT_R)],
    },
    CorrectiveRule {
        name: "corr_browDownL_sneerL",
        factors: &[CorrectiveFactor::Single(idx::BROW_DOWN_L), CorrectiveFactor::Single(idx::NOSE_SNEER_L)],
    },
    CorrectiveRule {
        name: "corr_browDownR_sneerR",
        factors: &[CorrectiveFactor::Single(idx::BROW_DOWN_R), CorrectiveFactor::Single(idx::NOSE_SNEER_R)],
    },
    CorrectiveRule {
        name: "corr_jawOpen_funnel",
        factors: &[CorrectiveFactor::Single(idx::JAW_OPEN), CorrectiveFactor::Single(idx::MOUTH_FUNNEL)],
    },
    CorrectiveRule {
        name: "corr_jawOpen_pucker",
        factors: &[CorrectiveFactor::Single(idx::JAW_OPEN), CorrectiveFactor::Single(idx::MOUTH_PUCKER)],
    },
    CorrectiveRule {
        name: "corr_smileL_cheekSquintL",
        factors: &[CorrectiveFactor::Single(idx::MOUTH_SMILE_L), CorrectiveFactor::Single(idx::CHEEK_SQUINT_L)],
    },
    CorrectiveRule {
        name: "corr_smileR_cheekSquintR",
        factors: &[CorrectiveFactor::Single(idx::MOUTH_SMILE_R), CorrectiveFactor::Single(idx::CHEEK_SQUINT_R)],
    },
    CorrectiveRule {
        name: "corr_gripL_thumbL",
        factors: &[
            CorrectiveFactor::Single(idx::HAND_GRIP_PAD_L),
            CorrectiveFactor::Single(idx::THUMB_OPPOSE_WEB_L),
        ],
    },
    CorrectiveRule {
        name: "corr_gripR_thumbR",
        factors: &[
            CorrectiveFactor::Single(idx::HAND_GRIP_PAD_R),
            CorrectiveFactor::Single(idx::THUMB_OPPOSE_WEB_R),
        ],
    },
];

/// Complete solved atomic (`66`) and nonlinear corrective (`13`) blendshape weights in `0.0..=1.5`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendshapeWeights {
    pub atomic: [f32; ATOMIC_SHAPE_COUNT],
    pub corrective: [f32; CORRECTIVE_SHAPE_COUNT],
}

impl Default for BlendshapeWeights {
    fn default() -> Self {
        Self::zero()
    }
}

impl BlendshapeWeights {
    pub const fn zero() -> Self {
        Self { atomic: [0.0; ATOMIC_SHAPE_COUNT], corrective: [0.0; CORRECTIVE_SHAPE_COUNT] }
    }

    /// Looks up the index of an atomic shape name in [`ATOMIC_SHAPES`].
    pub fn atomic_index(name: &str) -> Option<usize> {
        ATOMIC_SHAPES.iter().position(|&n| n == name)
    }

    /// Looks up the index of a corrective shape name in [`CORRECTIVE_SHAPES`].
    pub fn corrective_index(name: &str) -> Option<usize> {
        CORRECTIVE_SHAPES.iter().position(|r| r.name == name)
    }

    /// Returns the solved weight for either an atomic or corrective shape name.
    pub fn get(&self, name: &str) -> Option<f32> {
        if let Some(i) = Self::atomic_index(name) {
            return Some(self.atomic[i]);
        }
        Self::corrective_index(name).map(|i| self.corrective[i])
    }

    /// Collects all active `(name, weight)` entries strictly above `threshold` into a deterministic `BTreeMap`.
    pub fn to_weight_map(&self, threshold: f32) -> BTreeMap<String, f32> {
        let th = if threshold.is_finite() { threshold.max(0.0) } else { 0.0 };
        let mut out = BTreeMap::new();
        for (i, &name) in ATOMIC_SHAPES.iter().enumerate() {
            let w = self.atomic[i];
            if w > th {
                out.insert(name.to_owned(), w);
            }
        }
        for (i, rule) in CORRECTIVE_SHAPES.iter().enumerate() {
            let w = self.corrective[i];
            if w > th {
                out.insert(rule.name.to_owned(), w);
            }
        }
        out
    }
}

#[inline]
fn clamp_weight(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.5) } else { 0.0 }
}

#[inline]
fn clamp_unit(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// Deterministically solves all `66` atomic blendshape weights (preserving full Left/Right
/// asymmetry; body PSD slots `60..66` default to `0.0` until overridden by `BodyPsdRbfBank`)
/// and all `13` nonlinear corrective combination weights in `0.0..=1.5` using physiological
/// antagonist simplex normalization ([`AuSolveMode::Physiological`]).
pub fn solve_blendshape_weights(
    st: &AuState,
    hand_grip_lr: [f32; 2],
    thumb_oppose_lr: [f32; 2],
) -> BlendshapeWeights {
    solve_blendshape_weights_with_mode(st, hand_grip_lr, thumb_oppose_lr, AuSolveMode::Physiological)
}

/// Solves all `66` atomic and `13` corrective blendshape weights under explicit [`AuSolveMode`].
pub fn solve_blendshape_weights_with_mode(
    st: &AuState,
    hand_grip_lr: [f32; 2],
    thumb_oppose_lr: [f32; 2],
    mode: AuSolveMode,
) -> BlendshapeWeights {
    let (st_eff, demand) = inhibit_au_state(st, mode);
    let st = &st_eff;
    let mut a = [0.0f32; ATOMIC_SHAPE_COUNT];
    let l = |au: Au| clamp_weight(st.get_l(au));
    let r = |au: Au| clamp_weight(st.get_r(au));
    let m = |au: Au| clamp_weight(st.mean(au));

    // Brows (5)
    a[idx::BROW_DOWN_L] = clamp_weight(l(Au::Au4) + 0.20 * l(Au::Au9));
    a[idx::BROW_DOWN_R] = clamp_weight(r(Au::Au4) + 0.20 * r(Au::Au9));
    a[idx::BROW_INNER_UP] = m(Au::Au1);
    a[idx::BROW_OUTER_UP_L] = l(Au::Au2);
    a[idx::BROW_OUTER_UP_R] = r(Au::Au2);

    // Eyes & Gaze-Lid Follow-Through (14)
    // Right-handed +X left, +Y up, +Z forward: gaze_deg[0] > 0 looks left (L out, R in);
    // gaze_deg[1] < 0 looks up (`eyeLookUp`), gaze_deg[1] > 0 looks down (`eyeLookDown`).
    a[idx::EYE_BLINK_L] = clamp_unit(l(Au::Au45) + l(Au::Au43) + l(Au::Au46) + 0.45 * l(Au::Au41));
    a[idx::EYE_BLINK_R] = clamp_unit(r(Au::Au45) + r(Au::Au43) + r(Au::Au46) + 0.45 * r(Au::Au41));
    let open_l = (1.0 - 0.85 * a[idx::EYE_BLINK_L]).clamp(0.0, 1.0);
    let open_r = (1.0 - 0.85 * a[idx::EYE_BLINK_R]).clamp(0.0, 1.0);
    a[idx::EYE_SQUINT_L] = clamp_weight((l(Au::Au7) + 0.40 * l(Au::Au6)) * open_l);
    a[idx::EYE_SQUINT_R] = clamp_weight((r(Au::Au7) + 0.40 * r(Au::Au6)) * open_r);
    a[idx::EYE_WIDE_L] = l(Au::Au5) * open_l;
    a[idx::EYE_WIDE_R] = r(Au::Au5) * open_r;

    let yaw = if st.gaze_deg[0].is_finite() { (st.gaze_deg[0] / 25.0).clamp(-1.0, 1.0) } else { 0.0 };
    let pitch = if st.gaze_deg[1].is_finite() { (st.gaze_deg[1] / 18.0).clamp(-1.0, 1.0) } else { 0.0 };
    let look_up = (-pitch).max(0.0);
    let look_dn = pitch.max(0.0);
    a[idx::EYE_LOOK_UP_L] = look_up;
    a[idx::EYE_LOOK_UP_R] = look_up;
    a[idx::EYE_LOOK_DOWN_L] = look_dn;
    a[idx::EYE_LOOK_DOWN_R] = look_dn;
    a[idx::EYE_LOOK_IN_L] = (-yaw).max(0.0);
    a[idx::EYE_LOOK_IN_R] = yaw.max(0.0);
    a[idx::EYE_LOOK_OUT_L] = yaw.max(0.0);
    a[idx::EYE_LOOK_OUT_R] = (-yaw).max(0.0);

    // Cheeks & Nose (5)
    a[idx::CHEEK_PUFF] = clamp_weight(0.45 * (m(Au::Au18) * m(Au::Au24)).min(1.5));
    a[idx::CHEEK_SQUINT_L] = clamp_weight(l(Au::Au6) + 0.35 * l(Au::Au7));
    a[idx::CHEEK_SQUINT_R] = clamp_weight(r(Au::Au6) + 0.35 * r(Au::Au7));
    a[idx::NOSE_SNEER_L] = clamp_weight(l(Au::Au9) + 0.45 * l(Au::Au10));
    a[idx::NOSE_SNEER_R] = clamp_weight(r(Au::Au9) + 0.45 * r(Au::Au10));

    // Jaw (4): AU26 (drop) & AU27 (wide stretch) are nested grades of opening, not stacked jaws.
    let jaw_open_raw = (0.16 * m(Au::Au25) + 0.70 * m(Au::Au26) + 0.12 * m(Au::Au16))
        .max(0.95 * m(Au::Au27) + 0.15 * m(Au::Au26))
        - 0.15 * m(Au::Au24);
    a[idx::JAW_OPEN] = clamp_weight(jaw_open_raw);
    a[idx::JAW_FORWARD] = clamp_weight(0.30 * (m(Au::Au17) * m(Au::Au24)).min(1.5) + 0.25 * m(Au::Au22));
    let lat_shift = 0.25 * (l(Au::Au14) - r(Au::Au14)) + 0.15 * (l(Au::Au12) - r(Au::Au12));
    a[idx::JAW_LEFT] = clamp_weight(lat_shift);
    a[idx::JAW_RIGHT] = clamp_weight(-lat_shift);

    // Lips & Mouth (24)
    a[idx::MOUTH_CLOSE] = clamp_weight(m(Au::Au24) * (1.0 - 0.5 * m(Au::Au27)).max(0.0));
    a[idx::MOUTH_FUNNEL] = m(Au::Au22);
    a[idx::MOUTH_PUCKER] = m(Au::Au18);
    let mouth_lat = 0.45 * (l(Au::Au12) - r(Au::Au12)) + 0.45 * (l(Au::Au20) - r(Au::Au20));
    a[idx::MOUTH_LEFT] = clamp_weight(mouth_lat);
    a[idx::MOUTH_RIGHT] = clamp_weight(-mouth_lat);
    a[idx::MOUTH_SMILE_L] = l(Au::Au12);
    a[idx::MOUTH_SMILE_R] = r(Au::Au12);
    a[idx::MOUTH_FROWN_L] = l(Au::Au15);
    a[idx::MOUTH_FROWN_R] = r(Au::Au15);
    a[idx::MOUTH_DIMPLE_L] = l(Au::Au14);
    a[idx::MOUTH_DIMPLE_R] = r(Au::Au14);
    a[idx::MOUTH_STRETCH_L] = l(Au::Au20);
    a[idx::MOUTH_STRETCH_R] = r(Au::Au20);
    a[idx::MOUTH_ROLL_LOWER] = clamp_weight(0.55 * m(Au::Au23) + 0.45 * m(Au::Au24));
    a[idx::MOUTH_ROLL_UPPER] = clamp_weight(0.45 * m(Au::Au23) + 0.45 * m(Au::Au24));
    let bi_au9 = l(Au::Au9).min(r(Au::Au9));
    let bi_au10 = l(Au::Au10).min(r(Au::Au10));
    let round_suppress = 1.0 - (0.85 * m(Au::Au18) + 0.85 * m(Au::Au22)).clamp(0.0, 1.0);
    a[idx::MOUTH_SHRUG_LOWER] = clamp_weight(0.70 * m(Au::Au17));
    a[idx::MOUTH_SHRUG_UPPER] = clamp_weight(0.35 * bi_au10 + 0.30 * m(Au::Au17));
    a[idx::MOUTH_PRESS_L] = clamp_weight(l(Au::Au24) + 0.50 * l(Au::Au23));
    a[idx::MOUTH_PRESS_R] = clamp_weight(r(Au::Au24) + 0.50 * r(Au::Au23));
    a[idx::MOUTH_LOWER_DOWN_L] = clamp_weight(l(Au::Au16) + 0.25 * l(Au::Au25) * round_suppress + 0.25 * l(Au::Au27));
    a[idx::MOUTH_LOWER_DOWN_R] = clamp_weight(r(Au::Au16) + 0.25 * r(Au::Au25) * round_suppress + 0.25 * r(Au::Au27));
    a[idx::MOUTH_UPPER_UP_L] = clamp_weight(l(Au::Au10) + 0.25 * l(Au::Au9));
    a[idx::MOUTH_UPPER_UP_R] = clamp_weight(r(Au::Au10) + 0.25 * r(Au::Au9));
    a[idx::MOUTH_UPPER_LIP_TIGHTEN] = clamp_weight(m(Au::Au23) + 0.35 * m(Au::Au20));

    // Neck & Chin (4)
    a[idx::CHIN_RAISE] = m(Au::Au17);
    a[idx::NECK_PLATYSMA_L] = clamp_weight(0.60 * l(Au::Au20) + 0.45 * l(Au::Au27) + 0.35 * l(Au::Au16));
    a[idx::NECK_PLATYSMA_R] = clamp_weight(0.60 * r(Au::Au20) + 0.45 * r(Au::Au27) + 0.35 * r(Au::Au16));
    a[idx::NOSTRIL_FLARE] = clamp_weight(0.55 * m(Au::Au4) + 0.45 * bi_au9 + 0.35 * bi_au10 + 0.25 * m(Au::Au27));

    // Body / Hand PSD (4)
    a[idx::HAND_GRIP_PAD_L] = clamp_weight(hand_grip_lr[0]);
    a[idx::HAND_GRIP_PAD_R] = clamp_weight(hand_grip_lr[1]);
    a[idx::THUMB_OPPOSE_WEB_L] = clamp_weight(thumb_oppose_lr[0]);
    a[idx::THUMB_OPPOSE_WEB_R] = clamp_weight(thumb_oppose_lr[1]);

    // Nonlinear corrective combinations (13)
    let mut c = [0.0f32; CORRECTIVE_SHAPE_COUNT];
    for (i, rule) in CORRECTIVE_SHAPES.iter().enumerate() {
        c[i] = rule.evaluate(&a);
    }

    let mut bw = BlendshapeWeights { atomic: a, corrective: c };
    bound_perioral_blendshape_weights(&mut bw, &demand, mode);
    bw
}

/// Complete 9-zone split Left/Right dynamic wrinkle activation weights in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WrinkleWeightsLr {
    pub forehead_l: f32,
    pub forehead_r: f32,
    pub glabella: f32,
    pub crowsfeet_l: f32,
    pub crowsfeet_r: f32,
    pub nasolabial_l: f32,
    pub nasolabial_r: f32,
    pub lip_pucker: f32,
    pub neck_platysma: f32,
}

impl WrinkleWeightsLr {
    /// Returns all 9 unmerged split-L/R wrinkle channels in canonical order.
    #[inline]
    pub const fn to_array9(self) -> [f32; 9] {
        [
            self.forehead_l,
            self.forehead_r,
            self.glabella,
            self.crowsfeet_l,
            self.crowsfeet_r,
            self.nasolabial_l,
            self.nasolabial_r,
            self.lip_pucker,
            self.neck_platysma,
        ]
    }

    /// Returns all 10 unmerged split-L/R wrinkle channels matching
    /// `WrinkleAtlasLr::composite_normal_orm_lr10`:
    /// `[forehead_l, forehead_r, glabella, crowsfeet_l, crowsfeet_r, nasolabial_l, nasolabial_r, lip_pucker, neck_platysma_l, neck_platysma_r]`.
    #[inline]
    pub const fn to_array10(self) -> [f32; 10] {
        [
            self.forehead_l,
            self.forehead_r,
            self.glabella,
            self.crowsfeet_l,
            self.crowsfeet_r,
            self.nasolabial_l,
            self.nasolabial_r,
            self.lip_pucker,
            self.neck_platysma,
            self.neck_platysma,
        ]
    }

    /// Packs into two GPU `vec4` uniforms (`[f32; 8]`):
    /// `[forehead_l, forehead_r, glabella, crowsfeet_l, crowsfeet_r, nasolabial_l, nasolabial_r, lip_pucker]`.
    ///
    /// Note: `lip_pucker` is kept strictly separate from `neck_platysma` (never `max(...)`) so
    /// shouting neck strain can NEVER trigger radial lip-pucker wrinkles on stretched shout lips.
    /// Use [`Self::to_array9`] or [`Self::to_array10`] to evaluate both channels independently.
    #[inline]
    pub fn to_packed8(self) -> [f32; 8] {
        [
            self.forehead_l,
            self.forehead_r,
            self.glabella,
            self.crowsfeet_l,
            self.crowsfeet_r,
            self.nasolabial_l,
            self.nasolabial_r,
            self.lip_pucker,
        ]
    }
}

/// Evaluates all 9 split Left/Right dynamic wrinkle zone weights (`0.0..=1.0`, `0.0` at rest).
pub fn solve_wrinkle_zones_lr(st: &AuState) -> WrinkleWeightsLr {
    let l = |au: Au| st.get_l(au);
    let r = |au: Au| st.get_r(au);
    let m = |au: Au| st.mean(au);
    let jaw_strain = m(Au::Au26);
    WrinkleWeightsLr {
        forehead_l: clamp_unit(0.65 * l(Au::Au1) + 0.55 * l(Au::Au2) + 0.45 * l(Au::Au4) * jaw_strain),
        forehead_r: clamp_unit(0.65 * r(Au::Au1) + 0.55 * r(Au::Au2) + 0.45 * r(Au::Au4) * jaw_strain),
        glabella: clamp_unit(m(Au::Au4) + 0.65 * m(Au::Au9)),
        crowsfeet_l: clamp_unit(0.85 * l(Au::Au6) + 0.45 * l(Au::Au7)),
        crowsfeet_r: clamp_unit(0.85 * r(Au::Au6) + 0.45 * r(Au::Au7)),
        nasolabial_l: clamp_unit(0.80 * l(Au::Au10) + 0.80 * l(Au::Au12) + 0.35 * l(Au::Au20) + 0.20 * l(Au::Au17)),
        nasolabial_r: clamp_unit(0.80 * r(Au::Au10) + 0.80 * r(Au::Au12) + 0.35 * r(Au::Au20) + 0.20 * r(Au::Au17)),
        lip_pucker: clamp_unit(0.85 * m(Au::Au18) + 0.55 * m(Au::Au22) + 0.35 * m(Au::Au23)),
        neck_platysma: clamp_unit(0.65 * m(Au::Au20) + 0.55 * m(Au::Au27) + 0.40 * m(Au::Au16)),
    }
}

/// Evaluates legacy 8-channel split Left/Right wrinkle weights (`[forehead_l, forehead_r,
/// glabella, crowsfeet_l, crowsfeet_r, nasolabial_l, nasolabial_r, lip_pucker]`).
///
/// Use [`solve_wrinkle_zones_lr`] for all 9 independent channels (`lip_pucker` + `neck_platysma`).
pub fn solve_wrinkle_weights_lr(st: &AuState) -> [f32; 8] {
    solve_wrinkle_zones_lr(st).to_packed8()
}
