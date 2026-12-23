//! 15 Standard Speech Visemes (MPEG-4 / Oculus OVR LipSync vocabulary) with deterministic
//! FACS [`AuState`] synthesis and C1-continuous tri-viseme co-articulation.
//!
//! Pure, deterministic, simulation-clean (`#![forbid(unsafe_code)]`, zero platform libm).

use super::au::{Au, AuState};
use super::blendshape::{solve_blendshape_weights, BlendshapeWeights};
use crate::math::smoothstep;

/// 15 standard speech visemes covering silence, bilabial/labiodental/dental/alveolar/velar/
/// postalveolar/sibilant/nasal/rhotic consonants, and the five cardinal vowels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum Viseme {
    /// Silence / neutral resting mouth.
    #[default]
    Sil = 0,
    /// Bilabial plosive/nasal (`/p, b, m/`): sealed pressed lips.
    PP = 1,
    /// Labiodental fricative (`/f, v/`): upper incisors over rolled lower lip.
    FF = 2,
    /// Dental fricative (`/θ, ð/`): lightly parted lips with forward tongue space.
    TH = 3,
    /// Alveolar plosive (`/d, t/`): moderate jaw opening, relaxed neutral lips.
    DD = 4,
    /// Velar plosive (`/k, g/`): mid-back open jaw cavity.
    KK = 5,
    /// Postalveolar affricate/fricative (`/tʃ, dʒ, ʃ/`): protruded funnelled lips.
    CH = 6,
    /// Alveolar sibilant (`/s, z/`): close clenched teeth with laterally spread lips.
    SS = 7,
    /// Alveolar nasal/lateral (`/n, l/`): small parted aperture.
    NN = 8,
    /// Rhotic approximant (`/r/`): mild rounded pucker and funnel.
    RR = 9,
    /// Open back vowel (`/ɑ/`): wide jaw drop and open oral aperture.
    AA = 10,
    /// Mid front vowel (`/ɛ, e/`): medium jaw drop with lateral corner spread.
    E = 11,
    /// Close front vowel (`/i, ɪ/`): narrow jaw with wide horizontal stretch.
    I = 12,
    /// Mid back rounded vowel (`/o, ɔ/`): rounded funnel over pronounced jaw drop.
    O = 13,
    /// Close back rounded vowel (`/u, ʊ/`): tight pucker and narrow rounded funnel.
    U = 14,
}

impl Viseme {
    /// Total number of standard visemes.
    pub const COUNT: usize = 15;

    /// Every standard viseme in canonical MPEG-4 / OVR order.
    pub const ALL: [Viseme; Self::COUNT] = [
        Viseme::Sil,
        Viseme::PP,
        Viseme::FF,
        Viseme::TH,
        Viseme::DD,
        Viseme::KK,
        Viseme::CH,
        Viseme::SS,
        Viseme::NN,
        Viseme::RR,
        Viseme::AA,
        Viseme::E,
        Viseme::I,
        Viseme::O,
        Viseme::U,
    ];

    /// Canonical short name (`sil, PP, FF, TH, DD, kk, CH, SS, nn, RR, aa, E, I, O, U`).
    pub const fn name(self) -> &'static str {
        match self {
            Viseme::Sil => "sil",
            Viseme::PP => "PP",
            Viseme::FF => "FF",
            Viseme::TH => "TH",
            Viseme::DD => "DD",
            Viseme::KK => "kk",
            Viseme::CH => "CH",
            Viseme::SS => "SS",
            Viseme::NN => "nn",
            Viseme::RR => "RR",
            Viseme::AA => "aa",
            Viseme::E => "E",
            Viseme::I => "I",
            Viseme::O => "O",
            Viseme::U => "U",
        }
    }

    /// Parses a viseme name case-insensitively (e.g. `"sil"`, `"PP"`, `"kk"`, `"AA"`).
    pub fn parse(raw: &str) -> Option<Viseme> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sil" => Some(Viseme::Sil),
            "pp" => Some(Viseme::PP),
            "ff" => Some(Viseme::FF),
            "th" => Some(Viseme::TH),
            "dd" => Some(Viseme::DD),
            "kk" => Some(Viseme::KK),
            "ch" => Some(Viseme::CH),
            "ss" => Some(Viseme::SS),
            "nn" => Some(Viseme::NN),
            "rr" => Some(Viseme::RR),
            "aa" => Some(Viseme::AA),
            "e" => Some(Viseme::E),
            "i" => Some(Viseme::I),
            "o" => Some(Viseme::O),
            "u" => Some(Viseme::U),
            _ => None,
        }
    }
}

/// Converts a single [`Viseme`] scaled by `strength` (`0.0..=1.5`) into a deterministic [`AuState`].
pub fn viseme_to_au(v: Viseme, strength: f32) -> AuState {
    let s = if strength.is_finite() { strength.clamp(0.0, 1.5) } else { 0.0 };
    let mut st = AuState::zero();
    if s <= 1e-6 || v == Viseme::Sil {
        return st;
    }
    match v {
        Viseme::Sil => {}
        Viseme::PP => {
            st.set(Au::Au24, 0.95 * s);
            st.set(Au::Au23, 0.50 * s);
            st.set(Au::Au17, 0.14 * s);
        }
        Viseme::FF => {
            st.set(Au::Au10, 0.28 * s);
            st.set(Au::Au23, 0.55 * s);
            st.set(Au::Au24, 0.35 * s);
            st.set(Au::Au17, 0.25 * s);
            st.set(Au::Au25, 0.14 * s);
            st.set(Au::Au26, 0.08 * s);
        }
        Viseme::TH => {
            st.set(Au::Au25, 0.42 * s);
            st.set(Au::Au26, 0.22 * s);
            st.set(Au::Au16, 0.16 * s);
            st.set(Au::Au20, 0.15 * s);
        }
        Viseme::DD => {
            st.set(Au::Au25, 0.48 * s);
            st.set(Au::Au26, 0.30 * s);
            st.set(Au::Au10, 0.12 * s);
            st.set(Au::Au16, 0.18 * s);
        }
        Viseme::KK => {
            st.set(Au::Au25, 0.55 * s);
            st.set(Au::Au26, 0.44 * s);
            st.set(Au::Au16, 0.12 * s);
        }
        Viseme::CH => {
            st.set(Au::Au22, 0.72 * s);
            st.set(Au::Au18, 0.28 * s);
            st.set(Au::Au25, 0.44 * s);
            st.set(Au::Au26, 0.22 * s);
            st.set(Au::Au10, 0.14 * s);
        }
        Viseme::SS => {
            st.set(Au::Au20, 0.52 * s);
            st.set(Au::Au12, 0.22 * s);
            st.set(Au::Au10, 0.22 * s);
            st.set(Au::Au16, 0.24 * s);
            st.set(Au::Au25, 0.36 * s);
            st.set(Au::Au26, 0.08 * s);
        }
        Viseme::NN => {
            st.set(Au::Au25, 0.34 * s);
            st.set(Au::Au26, 0.18 * s);
            st.set(Au::Au23, 0.12 * s);
        }
        Viseme::RR => {
            st.set(Au::Au18, 0.36 * s);
            st.set(Au::Au22, 0.44 * s);
            st.set(Au::Au25, 0.36 * s);
            st.set(Au::Au26, 0.24 * s);
        }
        Viseme::AA => {
            st.set(Au::Au25, 0.82 * s);
            st.set(Au::Au26, 0.85 * s);
            st.set(Au::Au27, 0.22 * s);
            st.set(Au::Au16, 0.32 * s);
            st.set(Au::Au10, 0.15 * s);
        }
        Viseme::E => {
            st.set(Au::Au25, 0.62 * s);
            st.set(Au::Au26, 0.46 * s);
            st.set(Au::Au20, 0.48 * s);
            st.set(Au::Au12, 0.30 * s);
            st.set(Au::Au16, 0.20 * s);
        }
        Viseme::I => {
            st.set(Au::Au25, 0.46 * s);
            st.set(Au::Au26, 0.20 * s);
            st.set(Au::Au20, 0.65 * s);
            st.set(Au::Au12, 0.45 * s);
            st.set(Au::Au10, 0.20 * s);
        }
        Viseme::O => {
            st.set(Au::Au22, 0.98 * s);
            st.set(Au::Au18, 0.82 * s);
            st.set(Au::Au25, 0.34 * s);
            st.set(Au::Au26, 0.78 * s);
        }
        Viseme::U => {
            st.set(Au::Au18, 1.00 * s);
            st.set(Au::Au22, 0.86 * s);
            st.set(Au::Au25, 0.18 * s);
            st.set(Au::Au26, 0.18 * s);
        }
    }
    st.clamp_all();
    st
}

/// Evaluates smooth C1-continuous co-articulation across `(prev, cur, next)` at `phase_0_1` in `[0, 1]`.
///
/// Partition-of-unity cubic Hermite basis:
/// - `phase = 0.0`: `0.5 * prev + 0.5 * cur` (matches the end of the preceding segment cleanly)
/// - `phase = 0.5`: `1.0 * cur` (full pure phoneme apex, preserving bilabial `PP` closure)
/// - `phase = 1.0`: `0.5 * cur + 0.5 * next` (matches the start of the following segment cleanly)
pub fn blend_viseme_sequence(
    prev: Viseme,
    cur: Viseme,
    next: Viseme,
    phase_0_1: f32,
    strength: f32,
) -> AuState {
    let u = if phase_0_1.is_finite() { phase_0_1.clamp(0.0, 1.0) } else { 0.5 };
    let w_prev = if u < 0.5 { 0.5 * smoothstep(1.0 - 2.0 * u) } else { 0.0 };
    let w_next = if u > 0.5 { 0.5 * smoothstep(2.0 * u - 1.0) } else { 0.0 };
    let w_cur = (1.0 - w_prev - w_next).clamp(0.0, 1.0);

    let au_prev = viseme_to_au(prev, strength);
    let au_cur = viseme_to_au(cur, strength);
    let au_next = viseme_to_au(next, strength);

    let mut out = AuState::zero();
    out.add_scaled(&au_prev, w_prev);
    out.add_scaled(&au_cur, w_cur);
    out.add_scaled(&au_next, w_next);
    out.clamp_all();
    out
}

/// Convenience helper: solves full FACS-56 + corrective [`BlendshapeWeights`] directly for a viseme.
pub fn viseme_to_blendshapes(v: Viseme, strength: f32) -> BlendshapeWeights {
    let au = viseme_to_au(v, strength);
    solve_blendshape_weights(&au, [0.0; 2], [0.0; 2])
}
