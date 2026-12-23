//! Named FACS presets (18 basic/social + 17 Du & Martinez 2015 compounds), Kwon 2013 blink
//! kinematics, Schmidt 2009 / Yan 2013 veracity modifiers, Bentivoglio 1997 / Fang 2015 micro-life,
//! temperament spectrum, and B4 speech viseme shaping.

use specula_core::dmath;

use super::au::{Au, AuState};
use crate::math::{cos_turns, sin_turns, smoothstep};

/// 18 basic & social facial expression presets (`ANATOMY_HAIR_EXPRESSIONS.md` §8.2).
pub const BASIC_PRESETS: &[&str] = &[
    "neutral",
    "happy",
    "polite_smile",
    "smirk",
    "skeptical",
    "contempt",
    "angry",
    "disgust",
    "fear",
    "sad",
    "surprised",
    "suspicious",
    "amused",
    "nervous",
    "focused",
    "blink",
    "wink",
    "talk",
];

/// 17 measured compound presets from Du & Martinez 2015 Table I (`B3-facs-expressions.md` Table 3).
pub const COMPOUND_PRESETS: &[&str] = &[
    "happily_surprised",
    "happily_disgusted",
    "sadly_fearful",
    "sadly_angry",
    "sadly_surprised",
    "sadly_disgusted",
    "fearfully_angry",
    "fearfully_surprised",
    "fearfully_disgusted",
    "angrily_surprised",
    "angrily_disgusted",
    "disgustedly_surprised",
    "appalled",
    "hateful",
    "awed",
    "happily_fearful",
    "happily_sad",
];

/// Every built-in preset name (18 basic/social + 17 Du & Martinez compounds = 35).
pub const ALL_PRESETS: &[&str] = &[
    "neutral", "happy", "polite_smile", "smirk", "skeptical", "contempt", "angry", "disgust",
    "fear", "sad", "surprised", "suspicious", "amused", "nervous", "focused", "blink", "wink",
    "talk", "happily_surprised", "happily_disgusted", "sadly_fearful", "sadly_angry",
    "sadly_surprised", "sadly_disgusted", "fearfully_angry", "fearfully_surprised",
    "fearfully_disgusted", "angrily_surprised", "angrily_disgusted", "disgustedly_surprised",
    "appalled", "hateful", "awed", "happily_fearful", "happily_sad",
];

/// Truthfulness vs. deception delivery modifier (`ANATOMY_HAIR_EXPRESSIONS.md` §8.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Veracity {
    /// Spontaneous Schmidt 2009 timing (~0.60 s smile / ~0.74 s brow), Duchenne AU6+12 coupling,
    /// steady gaze, Bentivoglio 1997 blink cadence, coherent head nods.
    #[default]
    Sincere,
    /// Dampened outer-face amplitude (~0.55x), delayed onset, mild AU23 lip baseline, restrained gaze/head.
    Guarded,
    /// Deliberate faster non-Duchenne mask (~0.54 s, stripped AU6), deterministic seeded Yan 2013
    /// `< 0.50 s` leaked micro-expressions, oblique gaze aversion / over-fixation, blink suppression
    /// + double-blink recovery flurry, lip-press/dimpler/chin tension, discordant micro-head-shake.
    Deceptive,
}

impl Veracity {
    pub const NAMES: [&str; 3] = ["sincere", "guarded", "deceptive"];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sincere" | "truthful" => Some(Self::Sincere),
            "guarded" | "restrained" => Some(Self::Guarded),
            "deceptive" | "lying" => Some(Self::Deceptive),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Sincere => "sincere",
            Self::Guarded => "guarded",
            Self::Deceptive => "deceptive",
        }
    }
}

/// Named temperament presets along the `expressiveness: 0.0..=1.5` continuum (§8.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Temperament {
    Static,
    Stoic,
    Reserved,
    #[default]
    Natural,
    Animated,
    Theatrical,
}

impl Temperament {
    pub const NAMES: [&str; 6] = ["static", "stoic", "reserved", "natural", "animated", "theatrical"];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "static" => Some(Self::Static),
            "stoic" => Some(Self::Stoic),
            "reserved" => Some(Self::Reserved),
            "natural" => Some(Self::Natural),
            "animated" => Some(Self::Animated),
            "theatrical" => Some(Self::Theatrical),
            _ => None,
        }
    }

    pub const fn expressiveness(self) -> f32 {
        match self {
            Self::Static => 0.0,
            Self::Stoic => 0.18,
            Self::Reserved => 0.50,
            Self::Natural => 1.00,
            Self::Animated => 1.30,
            Self::Theatrical => 1.50,
        }
    }
}

/// Channel gains `(macro_facial, micro_life, head_punctuation)` derived from `expressiveness` (§8.4).
/// Strictly continuous and monotonically non-decreasing across `0.0..=1.5`.
pub fn temperament_gains(expressiveness: f32) -> (f32, f32, f32) {
    let e = if expressiveness.is_finite() { expressiveness.clamp(0.0, 1.5) } else { 1.0 };
    let macro_scale = e;
    let micro_scale = if e <= 0.25 {
        0.28 * (e / 0.25)
    } else if e <= 1.0 {
        0.28 + 0.72 * ((e - 0.25) / 0.75)
    } else {
        1.0 + 0.60 * ((e - 1.0) / 0.50)
    };
    let head_scale = if e <= 0.25 {
        0.10 * (e / 0.25)
    } else if e <= 0.50 {
        0.10 + 0.20 * ((e - 0.25) / 0.25)
    } else if e <= 1.0 {
        0.30 + 0.65 * ((e - 0.50) / 0.50)
    } else {
        0.95 + 0.55 * ((e - 1.0) / 0.50)
    };
    (macro_scale, micro_scale, head_scale)
}

/// Deterministic `[0, 1)` hash from `(seed, salt)` via SplitMix64 (zero RNG state allocation).
#[inline]
pub fn hash_u01(seed: u64, salt: u64) -> f32 {
    let mut z = seed.wrapping_add(salt.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 40) as f32 / ((1u64 << 24) as f32)
}

/// Kwon et al. 2013 measured blink kinematics (`B5` Table 2):
/// closing `76 ms`, closed hold `58 ms`, slow eased reopening `438 ms` (total `572 ms`).
pub const BLINK_CLOSE_S: f32 = 0.076;
pub const BLINK_HOLD_S: f32 = 0.058;
pub const BLINK_OPEN_S: f32 = 0.438;
pub const BLINK_TOTAL_S: f32 = BLINK_CLOSE_S + BLINK_HOLD_S + BLINK_OPEN_S; // 0.572 s

/// Evaluates Kwon 2013's asymmetric blink pulse in `[0, 1]` at offset `local_t` inside a blink of
/// duration `pulse_dur` (defaults to `0.572 s`; scales proportionally when `pulse_dur < 0.572 s`).
pub fn kwon_blink_pulse(local_t: f32, pulse_dur: f32) -> f32 {
    if pulse_dur <= 1e-4 || local_t < 0.0 || local_t > pulse_dur {
        return 0.0;
    }
    let scale = pulse_dur / BLINK_TOTAL_S;
    let t_close = BLINK_CLOSE_S * scale;
    let t_hold_end = (BLINK_CLOSE_S + BLINK_HOLD_S) * scale;
    if local_t < t_close {
        // Fast near-constant-speed closure (Kwon 2013: peak 243 mm/s, avg 134 mm/s).
        let u = (local_t / t_close.max(1e-5)).clamp(0.0, 1.0);
        0.35 * u + 0.65 * smoothstep(u)
    } else if local_t < t_hold_end {
        1.0
    } else {
        // Slow reopening with long tail (Kwon 2013: 438 ms total, ~299 ms to 97% reopen).
        let u = ((local_t - t_hold_end) / (pulse_dur - t_hold_end).max(1e-5)).clamp(0.0, 1.0);
        let rem = 1.0 - u;
        rem * rem * (rem * 0.65 + 0.35 * (1.0 - smoothstep(u)))
    }
}

/// Spontaneous blink rate in blinks/minute grounded in Bentivoglio et al. 1997 (`B5` Table 1).
pub fn blink_rate_per_min(preset: &str, speaking: bool, veracity: Veracity) -> f32 {
    let base = if speaking {
        26.0 // Bentivoglio 1997 conversation mean
    } else {
        match preset {
            "focused" | "suspicious" => 4.5, // Bentivoglio 1997 reading/concentration mean
            "nervous" | "fear" | "fearfully_surprised" => 31.0,
            "surprised" | "awed" => 9.0,
            _ => 17.0, // Bentivoglio 1997 resting mean
        }
    };
    match veracity {
        Veracity::Sincere => base,
        Veracity::Guarded => base * 0.72,
        // Deception temporarily suppresses baseline blinking (recovery flurry added separately).
        Veracity::Deceptive => base * 0.45,
    }
}

/// Schmidt et al. 2009 measured onset duration (seconds) by preset and veracity (`B3` Table 5):
/// spontaneous smile `0.600 s` / brow `0.738 s`, deliberate/deceptive smile `0.544 s` / brow `0.489 s`.
pub fn default_onset_s(preset: &str, veracity: Veracity, duration: f32) -> f32 {
    if matches!(preset, "neutral" | "blink" | "wink" | "talk") {
        return 0.0;
    }
    let smile_like = matches!(preset, "happy" | "polite_smile" | "amused" | "smirk" | "happily_surprised" | "happily_disgusted" | "happily_fearful" | "happily_sad");
    let brow_like = matches!(preset, "surprised" | "skeptical" | "awed" | "fear" | "fearfully_surprised" | "disgustedly_surprised");
    let raw: f32 = match veracity {
        Veracity::Sincere => {
            if smile_like {
                0.600
            } else if brow_like {
                0.738
            } else {
                0.480
            }
        }
        Veracity::Deceptive => {
            if smile_like {
                0.544
            } else if brow_like {
                0.489
            } else {
                0.380
            }
        }
        Veracity::Guarded => {
            if smile_like {
                0.750
            } else if brow_like {
                0.850
            } else {
                0.620
            }
        }
    };
    // Cap at 35% of clip duration so short 1.0 s clips still reach full apex cleanly.
    raw.min(0.35 * duration)
}

/// Contextual default concealed emotion when `veracity == Deceptive` and caller omits `concealed_emotion`.
pub fn default_concealed_emotion(mask_preset: &str) -> &'static str {
    match mask_preset {
        "happy" | "polite_smile" | "amused" => "contempt",
        "sad" | "sadly_angry" => "smirk", // duping delight
        "angry" | "hateful" => "fear",
        "neutral" | "focused" => "nervous",
        _ => "fear",
    }
}

/// Builds the static peak [`AuState`] for any of the 35 built-in presets (`BASIC_PRESETS` + `COMPOUND_PRESETS`).
/// Returns `None` for an unknown preset name. Dynamic presets (`blink`, `wink`, `talk`) return
/// their peak AU signature here; their time modulation is applied by the evaluator.
pub fn preset_au(name: &str) -> Option<AuState> {
    let mut s = AuState::zero();
    match name {
        // ---- 18 Basic & Social Presets ----
        "neutral" => {}
        "happy" => {
            // Genuine Duchenne smile (Sheet 10): AU6 cheek/lower-lid raise + smooth curved AU12
            // smile arc + subtle AU10 upper-lip curve + AU25/26 teeth-revealing part.
            s.set(Au::Au6, 0.88);
            s.set(Au::Au12, 0.90);
            s.set(Au::Au10, 0.14);
            s.set(Au::Au25, 0.36);
            s.set(Au::Au26, 0.09);
            s.set(Au::Au1, 0.14);
        }
        "polite_smile" => {
            // Non-Duchenne social smile: AU12 ONLY, zero AU6 eye/cheek engagement!
            s.set(Au::Au12, 0.72);
            s.set(Au::Au24, 0.12);
        }
        "smirk" => {
            // Asymmetric unilateral AU12 + AU14 dimpler + slight contralateral brow drop.
            s.set_lr(Au::Au12, 0.68, 0.10);
            s.set_lr(Au::Au14, 0.58, 0.12);
            s.set_lr(Au::Au4, 0.0, 0.24);
            s.set_lr(Au::Au7, 0.22, 0.10);
            s.head_deg = [-1.5, -3.5, 3.0];
        }
        "skeptical" => {
            // Unilateral outer brow raise AU2 + contralateral AU4 + AU7 tighten + AU14/17 + ~6 deg tilt.
            s.set_lr(Au::Au2, 0.90, 0.0);
            s.set_lr(Au::Au1, 0.22, 0.0);
            s.set_lr(Au::Au4, 0.0, 0.60);
            s.set(Au::Au7, 0.38);
            s.set_lr(Au::Au14, 0.34, 0.14);
            s.set(Au::Au17, 0.30);
            s.set(Au::Au23, 0.25);
            s.head_deg = [-2.0, 5.5, 6.0];
            s.neck_deg = [0.0, 2.5, 2.0];
        }
        "contempt" => {
            // CK+ Lucey 2010 Table 2 & Sheet 11 Sneer: clean unilateral AU14 dimpler + AU10
            // upper-lip sneer + gentle ipsilateral AU12 lift (keeps mouth corner clear of canine).
            s.set_lr(Au::Au14, 0.72, 0.06);
            s.set_lr(Au::Au10, 0.56, 0.0);
            s.set_lr(Au::Au12, 0.22, 0.0);
            s.set_lr(Au::Au7, 0.42, 0.12);
            s.set(Au::Au41, 0.28);
            s.head_deg = [-2.5, -4.0, -2.0];
        }
        "angry" => {
            // B3 Table 2 (Clark + CK+): AU4 furrow + AU5/7 fierce glare/tighten + AU23+24 lip press + AU17 chin.
            s.set(Au::Au4, 0.96);
            s.set(Au::Au5, 0.25);
            s.set(Au::Au7, 0.68);
            s.set(Au::Au17, 0.48);
            s.set(Au::Au23, 0.78);
            s.set(Au::Au24, 0.72);
            s.head_deg = [4.0, 0.0, 0.0];
        }
        "disgust" => {
            // B3 Table 2: AU9 nose scrunch + AU10 upper lip raise + AU17 chin + AU7 squint.
            s.set(Au::Au9, 0.92);
            s.set(Au::Au10, 0.86);
            s.set(Au::Au17, 0.58);
            s.set(Au::Au7, 0.54);
            s.set(Au::Au4, 0.32);
            s.head_deg = [-2.5, -3.0, 1.5];
        }
        "fear" => {
            // B3 Table 2: AU1+2+4 brows up+together + AU5 wide eyes + AU20 stretch + AU25/26.
            s.set(Au::Au1, 0.88);
            s.set(Au::Au2, 0.76);
            s.set(Au::Au4, 0.62);
            s.set(Au::Au5, 0.88);
            s.set(Au::Au20, 0.86);
            s.set(Au::Au25, 0.58);
            s.set(Au::Au26, 0.48);
            s.head_deg = [-3.0, 0.0, 0.0];
        }
        "sad" => {
            // B3 Table 2: AU1 inner brow up + AU4 + AU15 corner depressor + AU17 + AU41 lid droop.
            s.set(Au::Au1, 0.92);
            s.set(Au::Au4, 0.52);
            s.set(Au::Au15, 0.88);
            s.set(Au::Au17, 0.36);
            s.set(Au::Au41, 0.48);
            s.head_deg = [5.0, 0.0, -2.5];
        }
        "surprised" => {
            // B3 Table 2 & da Cruz 2004 (8.6 mm brow raise): AU1+2 + AU5 + AU25 + AU26 jaw drop.
            s.set(Au::Au1, 0.98);
            s.set(Au::Au2, 0.98);
            s.set(Au::Au5, 0.84);
            s.set(Au::Au25, 0.60);
            s.set(Au::Au26, 0.98);
            s.head_deg = [-3.5, 0.0, 0.0];
        }
        "suspicious" => {
            s.set(Au::Au4, 0.66);
            s.set(Au::Au7, 0.78);
            s.set(Au::Au23, 0.56);
            s.set(Au::Au24, 0.42);
            s.gaze_deg = [-12.0, 0.0];
            s.head_deg = [2.0, 5.0, -2.0];
        }
        "amused" => {
            s.set_lr(Au::Au6, 0.58, 0.46);
            s.set_lr(Au::Au12, 0.70, 0.54);
            s.set(Au::Au25, 0.16);
            s.head_deg = [-1.5, 2.0, 4.0];
        }
        "nervous" => {
            s.set(Au::Au1, 0.38);
            s.set(Au::Au4, 0.44);
            s.set(Au::Au20, 0.46);
            s.set(Au::Au23, 0.48);
            s.set(Au::Au17, 0.28);
            s.gaze_deg = [8.0, -2.0];
        }
        "focused" => {
            s.set(Au::Au4, 0.38);
            s.set(Au::Au7, 0.44);
            s.set(Au::Au23, 0.26);
            s.set(Au::Au24, 0.28);
            s.head_deg = [2.5, 0.0, 0.0];
        }
        "blink" => {
            s.set(Au::Au45, 1.0);
        }
        "wink" => {
            // Natural ipsilateral orbicularis squint + subtle brow-dip coupling while keeping
            // the contralateral eye wide open.
            s.set_lr(Au::Au46, 1.0, 0.0);
            s.set_lr(Au::Au6, 0.32, 0.0);
            s.set_lr(Au::Au7, 0.42, 0.0);
            s.set_lr(Au::Au4, 0.22, 0.0);
            s.set_lr(Au::Au12, 0.24, 0.08);
            s.head_deg = [0.0, -2.0, 3.0];
        }
        "talk" => {
            s.set(Au::Au25, 0.45);
            s.set(Au::Au26, 0.40);
        }

        // ---- 17 Du & Martinez 2015 Compound Presets (B3 Table 3) ----
        "happily_surprised" => {
            s.set(Au::Au1, 0.90);
            s.set(Au::Au2, 0.82);
            s.set(Au::Au5, 0.55);
            s.set(Au::Au6, 0.65);
            s.set(Au::Au12, 0.95);
            s.set(Au::Au25, 0.85);
            s.set(Au::Au26, 0.55);
            s.head_deg = [-3.0, 0.0, 2.0];
        }
        "happily_disgusted" => {
            s.set(Au::Au6, 0.60);
            s.set(Au::Au9, 0.55);
            s.set(Au::Au10, 0.92);
            s.set(Au::Au12, 0.92);
            s.set(Au::Au25, 0.82);
            s.set(Au::Au7, 0.45);
        }
        "sadly_fearful" => {
            s.set(Au::Au1, 0.86);
            s.set(Au::Au4, 0.90);
            s.set(Au::Au15, 0.55);
            s.set(Au::Au20, 0.70);
            s.set(Au::Au25, 0.82);
            s.set(Au::Au41, 0.25);
        }
        "sadly_angry" => {
            s.set(Au::Au4, 0.94);
            s.set(Au::Au7, 0.60);
            s.set(Au::Au15, 0.84);
            s.set(Au::Au17, 0.48);
            s.set(Au::Au23, 0.45);
            s.head_deg = [4.0, 0.0, -2.0];
        }
        "sadly_surprised" => {
            s.set(Au::Au1, 0.86);
            s.set(Au::Au4, 0.84);
            s.set(Au::Au15, 0.45);
            s.set(Au::Au25, 0.90);
            s.set(Au::Au26, 0.82);
        }
        "sadly_disgusted" => {
            s.set(Au::Au4, 0.94);
            s.set(Au::Au9, 0.65);
            s.set(Au::Au10, 0.84);
            s.set(Au::Au15, 0.60);
            s.set(Au::Au17, 0.45);
        }
        "fearfully_angry" => {
            s.set(Au::Au4, 0.96);
            s.set(Au::Au5, 0.62);
            s.set(Au::Au7, 0.58);
            s.set(Au::Au20, 0.84);
            s.set(Au::Au25, 0.88);
            s.set(Au::Au26, 0.35);
        }
        "fearfully_surprised" => {
            s.set(Au::Au1, 0.92);
            s.set(Au::Au2, 0.80);
            s.set(Au::Au5, 0.80);
            s.set(Au::Au20, 0.88);
            s.set(Au::Au25, 0.92);
            s.set(Au::Au26, 0.72);
            s.head_deg = [-4.0, 0.0, 0.0];
        }
        "fearfully_disgusted" => {
            s.set(Au::Au1, 0.75);
            s.set(Au::Au4, 0.75);
            s.set(Au::Au9, 0.65);
            s.set(Au::Au10, 0.90);
            s.set(Au::Au20, 0.86);
            s.set(Au::Au25, 0.88);
        }
        "angrily_surprised" => {
            s.set(Au::Au4, 0.96);
            s.set(Au::Au5, 0.65);
            s.set(Au::Au7, 0.55);
            s.set(Au::Au25, 0.95);
            s.set(Au::Au26, 0.88);
        }
        "angrily_disgusted" => {
            s.set(Au::Au4, 0.96);
            s.set(Au::Au7, 0.65);
            s.set(Au::Au9, 0.78);
            s.set(Au::Au10, 0.92);
            s.set(Au::Au17, 0.78);
            s.set(Au::Au23, 0.40);
        }
        "disgustedly_surprised" => {
            s.set(Au::Au1, 0.92);
            s.set(Au::Au2, 0.88);
            s.set(Au::Au5, 0.74);
            s.set(Au::Au9, 0.60);
            s.set(Au::Au10, 0.88);
            s.set(Au::Au25, 0.50);
        }
        "appalled" => {
            s.set(Au::Au4, 0.84);
            s.set(Au::Au9, 0.72);
            s.set(Au::Au10, 0.92);
            s.set(Au::Au16, 0.35);
            s.set(Au::Au25, 0.45);
        }
        "hateful" => {
            s.set(Au::Au4, 0.92);
            s.set(Au::Au7, 0.75);
            s.set(Au::Au10, 0.86);
            s.set(Au::Au23, 0.68);
            s.set(Au::Au24, 0.55);
        }
        "awed" => {
            s.set(Au::Au1, 0.94);
            s.set(Au::Au2, 0.88);
            s.set(Au::Au5, 0.78);
            s.set(Au::Au25, 0.92);
            s.set(Au::Au26, 0.72);
            s.head_deg = [-4.5, 0.0, 1.5];
        }
        "happily_fearful" => {
            s.set(Au::Au1, 0.88);
            s.set(Au::Au2, 0.84);
            s.set(Au::Au12, 0.94);
            s.set(Au::Au25, 0.90);
            s.set(Au::Au26, 0.78);
        }
        "happily_sad" => {
            s.set(Au::Au1, 0.55);
            s.set(Au::Au4, 0.82);
            s.set(Au::Au6, 0.74);
            s.set(Au::Au12, 0.92);
            s.set(Au::Au25, 0.68);
        }
        _ => return None,
    }
    Some(s)
}

/// Applies B4 viseme speech modulation (MPEG-4 / Oculus viseme blend: `PP`, `FF`, `aa`, `E`, `O/U`)
/// driven by syllable phase `cyc` and open envelope `open` in `[0, 1]`, plus subtle brow/head beats.
pub fn apply_speech_visemes(st: &mut AuState, cyc: f32, open: f32, expressiveness: f32) {
    let open = open.clamp(0.0, 1.2);
    if open < 1e-4 {
        return;
    }
    let (_, _, head_scale) = temperament_gains(expressiveness);
    // Cycle across vowel shapes: spread E (+1) vs rounded O/U (-1), plus labiodental/bilabial edges.
    let vowel = sin_turns(0.5 * cyc);
    let accent = 0.75 + 0.25 * cos_turns(0.37 * cyc);
    let jaw_open = open * accent;
    st.add(Au::Au25, 0.65 * jaw_open);
    st.add(Au::Au26, 0.72 * jaw_open);
    if vowel >= 0.0 {
        // Spread vowel / E / I
        st.add(Au::Au20, 0.42 * vowel * open);
        st.add(Au::Au10, 0.18 * vowel * open);
    } else {
        // Rounded vowel / O / U / CH
        let r = -vowel;
        st.add(Au::Au18, 0.45 * r * open);
        st.add(Au::Au22, 0.52 * r * open);
    }
    // Brief bilabial PP closure hint when `open` dips very low inside speech.
    if open < 0.18 {
        let press = (1.0 - open / 0.18) * 0.35;
        st.add(Au::Au24, press);
    }
    // Conversational brow beats & speech-beat head/chest punctuation (Fang 2015 / §8.4).
    let beat = (0.5 + 0.5 * sin_turns(0.5 * cyc)) * open;
    st.add(Au::Au1, 0.22 * beat * expressiveness.min(1.3));
    st.add(Au::Au2, 0.18 * beat * expressiveness.min(1.3));
    st.head_deg[0] += 2.2 * (beat - 0.35) * head_scale;
    st.head_deg[2] += 1.4 * sin_turns(0.25 * cyc) * head_scale;
    st.chest_deg[0] += 0.9 * (beat - 0.35) * head_scale;
}

/// Applies deterministic Yan 2013 leaked micro-expressions (`< 0.50 s`: `0.08–0.24 s` onset,
/// `0.25–0.42 s` total) plus B5 deceptive gaze aversion, double-blink recovery flurry, micro-tension,
/// and discordant micro-head-shake when `veracity == Deceptive`.
#[allow(clippy::too_many_arguments)]
pub fn apply_veracity_modifiers(
    st: &mut AuState,
    veracity: Veracity,
    mask_preset: &str,
    concealed: Option<&str>,
    tell_intensity: f32,
    t: f32,
    window_dur: f32,
    seed: u64,
) {
    let tell = tell_intensity.clamp(0.0, 1.0);
    match veracity {
        Veracity::Sincere => {}
        Veracity::Guarded => {
            // Dampened outer-face amplitude (~0.55x), mild AU23 tight baseline, restrained gaze/head.
            st.scale_channels(0.55, 0.35);
            st.add(Au::Au23, 0.22);
            st.gaze_deg[0] *= 0.6;
            st.gaze_deg[1] *= 0.6;
        }
        Veracity::Deceptive => {
            // 1. Non-Duchenne positive mask: strip AU6 orbicularis oculi involvement!
            if matches!(mask_preset, "happy" | "amused" | "happily_surprised" | "happily_disgusted") {
                let keep = (1.0 - 0.90 * tell).clamp(0.05, 1.0);
                st.l[Au::Au6 as usize] *= keep;
                st.r[Au::Au6 as usize] *= keep;
            }
            if tell < 1e-4 {
                return;
            }
            // 2. Yan 2013 leaked micro-expression (< 0.50 s total, 0.08-0.24 s onset, 0.25-0.42 s total).
            let t = if t.is_finite() { t } else { 0.0 };
            let cycle_len = window_dur.max(1.2);
            let cyc_f = dmath::floor(t / cycle_len);
            let cyc_idx = (cyc_f as i64) as u64;
            let local_t = t - cyc_f * cycle_len;
            let u_start = hash_u01(seed ^ cyc_idx, 101);
            let u_dur = hash_u01(seed ^ cyc_idx, 102);
            let u_onset = hash_u01(seed ^ cyc_idx, 103);
            let micro_dur = (0.25 + 0.17 * u_dur).min(0.42).min(cycle_len * 0.45); // strictly < 0.50 s!
            let micro_onset = (0.08 + 0.16 * u_onset).min(micro_dur * 0.55);
            let micro_start = (0.18 + 0.44 * u_start) * (cycle_len - micro_dur).max(0.05);
            let mt = local_t - micro_start;
            if mt >= 0.0 && mt <= micro_dur {
                let env = if mt < micro_onset {
                    smoothstep((mt / micro_onset.max(1e-4)).clamp(0.0, 1.0))
                } else {
                    1.0 - smoothstep(((mt - micro_onset) / (micro_dur - micro_onset).max(1e-4)).clamp(0.0, 1.0))
                };
                let leak_name = concealed.unwrap_or_else(|| default_concealed_emotion(mask_preset));
                if let Some(leak_au) = preset_au(leak_name) {
                    // Briefly attenuate the deceptive mask smile/expression during the `< 0.50 s`
                    // leaked micro-expression so the concealed AU (e.g. AU4 angry furrow) reads
                    // unmistakably against the mask rather than widening the fake smile.
                    let damp = (1.0 - 0.55 * env * tell).clamp(0.30, 1.0);
                    st.l[Au::Au12 as usize] *= damp;
                    st.r[Au::Au12 as usize] *= damp;
                    st.add_scaled(&leak_au, env * tell * 0.92);
                }
            }

            // 3. B5 Gaze aversion (brief oblique 8-16 deg saccade with restrained Fang head lag)
            //    or stiff over-fixation, plus post-statement double-blink recovery flurry (2x spaced 0.35 s).
            let avert_side = if hash_u01(seed, 201) < 0.5 { -1.0 } else { 1.0 };
            let avert_mag = 8.0 + 8.0 * hash_u01(seed, 202);
            let avert_start = micro_start + 0.06;
            let avert_dur = (0.45_f32).min(cycle_len * 0.35);
            let at = local_t - avert_start;
            if at >= 0.0 && at <= avert_dur {
                let u = at / avert_dur.max(1e-4);
                let g_env = smoothstep((u / 0.18).clamp(0.0, 1.0)) * (1.0 - smoothstep(((u - 0.72) / 0.28).clamp(0.0, 1.0)));
                let yaw = avert_side * avert_mag * g_env * tell;
                let pitch = (-3.0 + 6.0 * hash_u01(seed, 203)) * g_env * tell;
                st.gaze_deg[0] += yaw;
                st.gaze_deg[1] += pitch;
                // Restrained head lag (Fang 2015: ~0.18x horizontal head follow, lagging gaze).
                st.head_deg[1] += yaw * 0.15;
            }
            // Post-statement double-blink recovery flurry (two Kwon blinks spaced 0.35 s near end of window).
            let flurry_t0 = (cycle_len - 0.85).max(micro_start + micro_dur + 0.05);
            if flurry_t0 + 0.18 < cycle_len {
                let b1 = kwon_blink_pulse(local_t - flurry_t0, 0.30);
                let b2 = kwon_blink_pulse(local_t - (flurry_t0 + 0.35), 0.30);
                let flurry = b1.max(b2) * tell;
                st.l[Au::Au45 as usize] = st.l[Au::Au45 as usize].max(flurry);
                st.r[Au::Au45 as usize] = st.r[Au::Au45 as usize].max(flurry);
            }

            // 4. Micro-tension tells (AU23/24 lip press, unilateral AU14 dimpler, AU17 chin clench)
            //    and discordant micro-head-shake (±2.5 deg yaw).
            st.add(Au::Au23, 0.26 * tell);
            st.add(Au::Au24, 0.22 * tell);
            if avert_side > 0.0 {
                st.add_lr(Au::Au14, 0.32 * tell, 0.04 * tell);
            } else {
                st.add_lr(Au::Au14, 0.04 * tell, 0.32 * tell);
            }
            st.add(Au::Au17, 0.24 * tell);
            // Subtle discordant micro-head-shake near the micro-expression window.
            let shake_env = smoothstep(((local_t - 0.12 * cycle_len) / 0.15).clamp(0.0, 1.0))
                * (1.0 - smoothstep(((local_t - 0.65 * cycle_len) / 0.20).clamp(0.0, 1.0)));
            st.head_deg[1] += 2.6 * tell * shake_env * sin_turns(2.5 * (local_t / cycle_len));
        }
    }
}

/// Applies deterministic living micro-life (Bentivoglio 1997 spontaneous blinks using Kwon 2013
/// pulse, subtle micro-saccades with Fang 2015 eye–head lead/follow, and gentle breathing sway)
/// scaled by `expressiveness` and `veracity`.
pub fn apply_micro_life(
    st: &mut AuState,
    time_s: f64,
    preset: &str,
    speaking: bool,
    veracity: Veracity,
    expressiveness: f32,
    seed: u64,
) {
    if !time_s.is_finite() {
        return;
    }
    let (_, micro_scale, head_scale) = temperament_gains(expressiveness);
    if micro_scale < 1e-4 {
        return;
    }
    // 1. Spontaneous Bentivoglio 1997 blinks (deterministic jittered interval per cycle).
    let rate_bpm = blink_rate_per_min(preset, speaking, veracity);
    let mean_period = (60.0 / rate_bpm.max(1.0)).clamp(1.2, 16.0);
    let period_f64 = f64::from(mean_period);
    let slot_f = dmath::floor_f64(time_s / period_f64);
    let slot = (slot_f as i64) as u64;
    let slot_start = slot_f * period_f64;
    let offset = (0.15 + 0.55 * hash_u01(seed ^ slot, 301)) * mean_period;
    let blink_local = (time_s - slot_start) as f32 - offset;
    let blink_v = kwon_blink_pulse(blink_local, BLINK_TOTAL_S) * micro_scale.min(1.0);
    st.l[Au::Au45 as usize] = st.l[Au::Au45 as usize].max(blink_v);
    st.r[Au::Au45 as usize] = st.r[Au::Au45 as usize].max(blink_v);

    // 2. Micro-saccades (free-viewing subtle gaze drift, Fang 2015 horizontal 0.23 / vertical 0.11 head share).
    let sacc_period = if preset == "nervous" { 0.85 } else { 1.9 };
    let s_f = dmath::floor_f64(time_s / sacc_period);
    let s_idx = (s_f as i64) as u64;
    let s_frac = ((time_s / sacc_period) - s_f).clamp(0.0, 1.0) as f32;
    let g0_yaw = (hash_u01(seed ^ s_idx, 401) - 0.5) * 7.0;
    let g1_yaw = (hash_u01(seed ^ s_idx.wrapping_add(1), 401) - 0.5) * 7.0;
    let g0_pit = (hash_u01(seed ^ s_idx, 402) - 0.5) * 3.5;
    let g1_pit = (hash_u01(seed ^ s_idx.wrapping_add(1), 402) - 0.5) * 3.5;
    let sacc_env = smoothstep((s_frac / 0.12).clamp(0.0, 1.0));
    let head_env = smoothstep(((s_frac - 0.04) / 0.28).clamp(0.0, 1.0)); // Freedman 2008: eye leads head by ~30-40 ms!
    let d_yaw = (g0_yaw + (g1_yaw - g0_yaw) * sacc_env) * micro_scale;
    let d_pit = (g0_pit + (g1_pit - g0_pit) * sacc_env) * micro_scale;
    let h_yaw = (g0_yaw + (g1_yaw - g0_yaw) * head_env) * 0.23 * head_scale;
    let h_pit = (g0_pit + (g1_pit - g0_pit) * head_env) * 0.11 * head_scale;
    st.gaze_deg[0] += d_yaw;
    st.gaze_deg[1] += d_pit;
    st.head_deg[1] += h_yaw;
    st.head_deg[0] += h_pit;

    // 3. Soft resting breathing cadence (~0.24 Hz = ~14 breaths/min), wrapped in f64 for long uptime.
    let breath_turns = (time_s * 0.24 - dmath::floor_f64(time_s * 0.24)) as f32;
    let breath = sin_turns(breath_turns + hash_u01(seed, 501));
    st.head_deg[0] += 0.45 * breath * head_scale;
    st.neck_deg[0] += 0.30 * breath * head_scale;
    st.chest_deg[0] += 0.70 * breath * head_scale;
}
