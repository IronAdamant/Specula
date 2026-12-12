//! Named gait patterns, canonical leg classification, and Alexander & Jayes dynamic similarity
//! (docs/design/EXEMPLARIA.md A.5; research C2, C3, C6, C7).
//!
//! Shared by the `gait` procedural generator (`gen/gait.rs`) and the `footfalls` / `stride`
//! motion checks (`gait_checks.rs`), so both read the same single source of truth.

use specula_core::dmath;

/// Gravitational acceleration (m/s²), matching `specula-exemplaria::gaits::G`.
pub const GRAVITY: f32 = 9.81;

/// Limb-count class of a gait pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternKind {
    Quadruped,
    Biped,
    Hexapod,
    Octopod,
    /// Supports both 6-legged insects and 8-legged arachnids.
    ArthropodWave,
}

/// One named gait pattern (footfall phases, dynamic-similarity walk/run class, default duty,
/// plausible stride-to-height band, and spine flexion/lateral amplitudes).
#[derive(Clone, Copy, Debug)]
pub struct GaitPattern {
    pub name: &'static str,
    pub kind: PatternKind,
    /// Landing phases `(canonical_leg_key, phase in [0, 1))`, with `lh` / `l` / `l1` / `l3` = 0.
    pub phases: &'static [(&'static str, f32)],
    /// True for walking dynamic-similarity equations; false for running.
    pub walk: bool,
    /// True for asymmetrical / synchronous bounding gaits (1 vertical cycle per stride).
    pub asymmetrical: bool,
    /// Default duty factor when neither `duty` nor `froude` is given.
    pub default_duty: f32,
    /// Typical Froude number for this pattern.
    pub default_froude: f32,
    /// Plausible `[min, max]` ratio of stride over reference height (or leg length for
    /// sprawling/arthropod patterns) when `froude` is not explicitly given.
    pub stride_band: [f32; 2],
    /// Default sagittal spine flexion/extension amplitude (deg, C2 §4).
    pub spine_flex_deg: f32,
    /// Default lateral spine standing-wave yaw amplitude (deg, C6 §5).
    pub spine_lateral_deg: f32,
    /// Primary research source.
    pub source: &'static str,
}

const WAVE_8_PHASES: &[(&str, f32)] = &[
    ("l4", 0.0),
    ("l3", 0.125),
    ("l2", 0.25),
    ("l1", 0.375),
    ("r4", 0.5),
    ("r3", 0.625),
    ("r2", 0.75),
    ("r1", 0.875),
];

/// Every named gait pattern accepted by `gait` specs and `footfalls`/`stride` checks.
pub const PATTERNS: &[GaitPattern] = &[
    // --- Quadrupeds (C2) ---
    GaitPattern {
        name: "lateral_walk",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.16), ("rh", 0.50), ("rf", 0.67)],
        walk: true,
        asymmetrical: false,
        default_duty: 0.65,
        default_froude: 0.25,
        stride_band: [0.55, 2.60],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Maes et al. 2008, JEB 211:138 Table 2 (Malinois lateral walk, C2 §1a)",
    },
    GaitPattern {
        name: "trot",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.50), ("rh", 0.49), ("rf", 0.01)],
        walk: false,
        asymmetrical: false,
        default_duty: 0.45,
        default_froude: 1.0,
        stride_band: [0.90, 3.40],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Maes et al. 2008, JEB 211:138 Table 2 (Malinois trot, C2 §1a)",
    },
    GaitPattern {
        name: "pace",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.04), ("rh", 0.50), ("rf", 0.55)],
        walk: false,
        asymmetrical: false,
        default_duty: 0.42,
        default_froude: 1.0,
        stride_band: [0.90, 3.40],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Maes et al. 2008, JEB 211:138 Table 2 (Malinois pace, C2 §1a)",
    },
    GaitPattern {
        name: "canter",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.33), ("rh", 0.33), ("rf", 0.60)],
        walk: false,
        asymmetrical: true,
        default_duty: 0.35,
        default_froude: 2.0,
        stride_band: [1.30, 4.40],
        spine_flex_deg: 14.0,
        spine_lateral_deg: 0.0,
        source: "Robilliard, Pfau & Wilson 2007, JEB 210:187 Tables 1 & 4 (right canter, C2 §1c); Faber 2001 (C2 §4)",
    },
    GaitPattern {
        name: "transverse_gallop",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.37), ("rh", 0.20), ("rf", 0.66)],
        walk: false,
        asymmetrical: true,
        default_duty: 0.30,
        default_froude: 3.0,
        stride_band: [1.40, 5.50],
        spine_flex_deg: 18.0,
        spine_lateral_deg: 0.0,
        source: "Maes et al. 2008, JEB 211:138 Table 2 (transverse gallop, C2 §1a)",
    },
    GaitPattern {
        name: "rotary_gallop",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.24), ("rh", 0.82), ("rf", 0.45)],
        walk: false,
        asymmetrical: true,
        default_duty: 0.28,
        default_froude: 3.0,
        stride_band: [1.40, 5.50],
        spine_flex_deg: 22.0,
        spine_lateral_deg: 0.0,
        source: "Maes et al. 2008, JEB 211:138 Table 2 (slow rotary gallop, C2 §1a); Kamimura 2022 (C2 §4)",
    },
    GaitPattern {
        name: "bound",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.45), ("rh", 0.0), ("rf", 0.45)],
        walk: false,
        asymmetrical: true,
        default_duty: 0.30,
        default_froude: 3.0,
        stride_band: [1.40, 5.50],
        spine_flex_deg: 24.0,
        spine_lateral_deg: 0.0,
        source: "Maes et al. 2008 Table 1 / Renous et al. 2004 (bound: FL = 0, HL = 0, C2 §1f)",
    },
    GaitPattern {
        name: "sprawl_walk",
        kind: PatternKind::Quadruped,
        phases: &[("lh", 0.0), ("lf", 0.43), ("rh", 0.50), ("rf", 0.93)],
        walk: true,
        asymmetrical: false,
        default_duty: 0.72,
        default_froude: 0.15,
        stride_band: [0.35, 2.50],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 16.0,
        source: "Ashley-Ross 1994a, JEB 193:255 (sprawling lateral-sequence diagonal-couplet walk, C6 §5)",
    },
    // --- Birds / Bipeds (C3 §7) ---
    GaitPattern {
        name: "biped_walk",
        kind: PatternKind::Biped,
        phases: &[("l", 0.0), ("r", 0.50)],
        walk: true,
        asymmetrical: false,
        default_duty: 0.62,
        default_froude: 0.25,
        stride_band: [0.55, 2.50],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Clark 1975 / Verstappen et al. 2000 (alternating avian/biped walk, C3 §7)",
    },
    GaitPattern {
        name: "biped_run",
        kind: PatternKind::Biped,
        phases: &[("l", 0.0), ("r", 0.50)],
        walk: false,
        asymmetrical: false,
        default_duty: 0.39,
        default_froude: 0.65,
        stride_band: [1.05, 3.60],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Novacheck 1998 (H1 §1: 39% stance) / Nuckols et al. 2020 (H10: 2.25 m/s) / Fukuchi et al. 2017 (H7 Table 4)",
    },
    GaitPattern {
        name: "hop",
        kind: PatternKind::Biped,
        phases: &[("l", 0.0), ("r", 0.0)],
        walk: false,
        asymmetrical: true,
        default_duty: 0.40,
        default_froude: 1.0,
        stride_band: [0.55, 3.80],
        spine_flex_deg: 8.0,
        spine_lateral_deg: 0.0,
        source: "Clark 1975 / Provini & Hoefling 2020 (synchronous avian hopping, C3 §7)",
    },
    // --- Arthropods (C7 §2, §3) ---
    GaitPattern {
        name: "tripod",
        kind: PatternKind::Hexapod,
        phases: &[("l1", 0.0), ("r2", 0.0), ("l3", 0.0), ("r1", 0.50), ("l2", 0.50), ("r3", 0.50)],
        walk: false,
        asymmetrical: false,
        default_duty: 0.55,
        default_froude: 0.5,
        stride_band: [0.15, 2.50],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Mendes et al. 2013 / Wahl et al. 2015 (alternating insect tripod gait, C7 §2)",
    },
    GaitPattern {
        name: "tetrapod",
        kind: PatternKind::Hexapod,
        phases: &[("l3", 0.0), ("r2", 0.0), ("l2", 0.333), ("r1", 0.333), ("l1", 0.667), ("r3", 0.667)],
        walk: true,
        asymmetrical: false,
        default_duty: 0.68,
        default_froude: 0.2,
        stride_band: [0.15, 2.50],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Mendes et al. 2013 (metachronal insect tetrapod gait, C7 §2)",
    },
    GaitPattern {
        name: "wave",
        kind: PatternKind::ArthropodWave,
        phases: &[("l3", 0.0), ("l2", 0.167), ("l1", 0.333), ("r3", 0.50), ("r2", 0.667), ("r1", 0.833)],
        walk: true,
        asymmetrical: false,
        default_duty: 0.78,
        default_froude: 0.15,
        stride_band: [0.15, 2.50],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Mendes et al. 2013 / DeAngelis et al. 2019 (metachronal hind-to-front wave gait, C7 §2)",
    },
    GaitPattern {
        name: "spider",
        kind: PatternKind::Octopod,
        phases: &[
            ("l1", 0.0),
            ("r2", 0.0),
            ("l3", 0.0),
            ("r4", 0.0),
            ("r1", 0.50),
            ("l2", 0.50),
            ("r3", 0.50),
            ("l4", 0.50),
        ],
        walk: true,
        asymmetrical: false,
        default_duty: 0.58,
        default_froude: 0.25,
        stride_band: [0.15, 2.50],
        spine_flex_deg: 0.0,
        spine_lateral_deg: 0.0,
        source: "Weihmann 2013 / Silva-Pereyra et al. 2019 (alternating tetrapod spider gait, C7 §3)",
    },
];

/// Looks up a named gait pattern.
pub fn pattern(name: &str) -> Option<&'static GaitPattern> {
    PATTERNS.iter().find(|p| p.name == name)
}

/// Comma-separated list of all valid pattern names (for error messages).
pub fn pattern_names() -> String {
    PATTERNS.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")
}

impl GaitPattern {
    /// Phase table for `leg_count` legs (handles both 6-leg and 8-leg `wave`).
    pub fn phases_for(&self, leg_count: usize) -> &'static [(&'static str, f32)] {
        if self.kind == PatternKind::ArthropodWave && leg_count == 8 {
            WAVE_8_PHASES
        } else {
            self.phases
        }
    }

    /// Whether this pattern uses total leg length rather than vertical hip height for its
    /// stride-band reference (sprawling reptiles and splayed arthropods).
    pub fn uses_leg_length(&self) -> bool {
        self.name == "sprawl_walk" || matches!(self.kind, PatternKind::Hexapod | PatternKind::Octopod | PatternKind::ArthropodWave)
    }

    /// True if `leg_count` is valid for this pattern.
    pub fn accepts_legs(&self, leg_count: usize) -> bool {
        match self.kind {
            PatternKind::Quadruped => leg_count == 4,
            PatternKind::Biped => leg_count == 2,
            PatternKind::Hexapod => leg_count == 6,
            PatternKind::Octopod => leg_count == 8,
            PatternKind::ArthropodWave => leg_count == 6 || leg_count == 8,
        }
    }
}

/// Dynamic-similarity stride-length law (Alexander & Jayes 1983; Hutchinson et al. 2006,
/// research C2 §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StrideLaw {
    /// Cursorial mammals: walk `2.4 * Fr^0.34`, run `1.9 * Fr^0.40` (Alexander & Jayes 1983).
    #[default]
    Cursorial,
    /// Non-cursorial / plantigrade mammals (bears, rodents): walk `2.4 * Fr^0.34`,
    /// run `2.7 * Fr^0.28` (Alexander & Jayes 1983, C2 §3).
    NonCursorial,
    /// African elephant (*Loxodonta africana*): `2.0 * u_hat^0.35 = 2.0 * Fr^0.175` across all
    /// speeds (Hutchinson et al. 2006 Table 3, C2 §3).
    Elephant,
}

impl StrideLaw {
    /// Parses a JSON `"stride_law"` string (`cursorial`, `non_cursorial`, `elephant`).
    pub fn parse(name: &str) -> Option<StrideLaw> {
        match name {
            "cursorial" => Some(StrideLaw::Cursorial),
            "non_cursorial" => Some(StrideLaw::NonCursorial),
            "elephant" => Some(StrideLaw::Elephant),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StrideLaw::Cursorial => "cursorial",
            StrideLaw::NonCursorial => "non_cursorial",
            StrideLaw::Elephant => "elephant",
        }
    }
}

/// Dynamic-similarity cycle parameters (Alexander & Jayes 1983, via Hutchinson et al. 2006
/// Table 6, research C2 §3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FroudeCycle {
    pub speed: f32,
    pub stride: f32,
    pub period: f32,
    pub duty_fore: f32,
    pub duty_hind: f32,
}

/// Computes speed, stride, period, and fore/hind duty factors from Froude number `Fr = v²/(g·h)`
/// and hip/withers height `h` (m) under the cursorial law. Deterministic (`dmath::pow` + IEEE `sqrt`).
pub fn froude_cycle(froude: f32, hip_height: f32, walk: bool) -> FroudeCycle {
    froude_cycle_for(froude, hip_height, walk, StrideLaw::Cursorial)
}

/// Computes speed, stride, period, and fore/hind duty factors under a chosen C2 §3 [`StrideLaw`].
/// Deterministic (`dmath::pow` + IEEE `sqrt`).
pub fn froude_cycle_for(froude: f32, hip_height: f32, walk: bool, law: StrideLaw) -> FroudeCycle {
    let fr = froude.max(1e-4);
    let h = hip_height.max(1e-4);
    let speed = (fr * GRAVITY * h).sqrt();
    let (k, exp) = match law {
        // Hutchinson et al. 2006 Table 3 African elephant: lambda/h = 2.0 * u_hat^0.35 = 2.0 * Fr^0.175.
        StrideLaw::Elephant => (2.0, 0.175),
        // Alexander & Jayes 1983 non-cursorial running: lambda/h = 2.7 * Fr^0.28 (C2 §3).
        StrideLaw::NonCursorial if !walk => (2.7, 0.28),
        _ if walk => (2.4, 0.34),
        _ => (1.9, 0.40),
    };
    let (df_c, df_e, dh_c, dh_e) = if walk {
        (0.52, -0.14, 0.51, -0.18)
    } else {
        (0.52, -0.28, 0.53, -0.28)
    };
    let stride = h * k * dmath::pow(fr, exp);
    let period = stride / speed.max(1e-6);
    let duty_fore = (df_c * dmath::pow(fr, df_e)).clamp(0.20, 0.90);
    let duty_hind = (dh_c * dmath::pow(fr, dh_e)).clamp(0.20, 0.90);
    FroudeCycle { speed, stride, period, duty_fore, duty_hind }
}

/// Whether a canonical leg key represents a forelimb (`lf`, `rf`, `l1`, `r1`).
pub fn is_fore_key(key: &str) -> bool {
    matches!(key, "lf" | "rf" | "l1" | "r1")
}

/// Extracts a canonical leg key from a bone name if unambiguous for `leg_count`.
fn name_key(name: &str, leg_count: usize) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let tail = lower.rsplit_once('_').map_or(lower.as_str(), |(_, s)| s);
    match leg_count {
        2 => match tail {
            "l" | "left" => Some("l"),
            "r" | "right" => Some("r"),
            _ => None,
        },
        4 => {
            if lower.ends_with("_lh")
                || lower.ends_with("_hl")
                || lower.ends_with("_bl")
                || lower.ends_with("_hind_l")
                || lower.ends_with("_back_l")
                || lower.ends_with("_rear_l")
                || ((lower.starts_with("hind_") || lower.starts_with("rear_") || lower.starts_with("back_")) && lower.ends_with("_l"))
            {
                Some("lh")
            } else if lower.ends_with("_lf")
                || lower.ends_with("_fl")
                || lower.ends_with("_fore_l")
                || lower.ends_with("_front_l")
                || ((lower.starts_with("front_") || lower.starts_with("fore_")) && lower.ends_with("_l"))
            {
                Some("lf")
            } else if lower.ends_with("_rh")
                || lower.ends_with("_hr")
                || lower.ends_with("_br")
                || lower.ends_with("_hind_r")
                || lower.ends_with("_back_r")
                || lower.ends_with("_rear_r")
                || ((lower.starts_with("hind_") || lower.starts_with("rear_") || lower.starts_with("back_")) && lower.ends_with("_r"))
            {
                Some("rh")
            } else if lower.ends_with("_rf")
                || lower.ends_with("_fr")
                || lower.ends_with("_fore_r")
                || lower.ends_with("_front_r")
                || ((lower.starts_with("front_") || lower.starts_with("fore_")) && lower.ends_with("_r"))
            {
                Some("rf")
            } else {
                None
            }
        }
        6 | 8 => match tail {
            "l1" | "1l" | "fl" => Some("l1"),
            "r1" | "1r" | "fr" => Some("r1"),
            "l2" | "2l" | "ml" => Some("l2"),
            "r2" | "2r" | "mr" => Some("r2"),
            "l3" | "3l" | "hl" | "bl" => Some("l3"),
            "r3" | "3r" | "hr" | "br" => Some("r3"),
            "l4" | "4l" if leg_count == 8 => Some("l4"),
            "r4" | "4r" if leg_count == 8 => Some("r4"),
            _ => None,
        },
        _ => None,
    }
}

/// Assigns a canonical key (`l`/`r`, `lh`/`lf`/`rh`/`rf`, or `l1..l4`/`r1..r4`) to each leg from
/// its bone names, falling back to left (+X) / right (-X) and front (+Z) / back (-Z) positions.
pub fn classify_legs(legs: &[(&str, [f32; 3])]) -> Vec<&'static str> {
    let n = legs.len();
    if n == 0 {
        return Vec::new();
    }
    // Try unambiguous name matching first.
    let named: Vec<Option<&'static str>> = legs.iter().map(|(nm, _)| name_key(nm, n)).collect();
    if named.iter().all(Option::is_some) {
        let keys: Vec<&'static str> = named.into_iter().map(Option::unwrap).collect();
        let all_unique = (0..keys.len()).all(|i| !keys[..i].contains(&keys[i]));
        if all_unique {
            return keys;
        }
    }
    // Geometric fallback: partition left (+X) vs right (-X), sort each side front (+Z) to back (-Z).
    let mut out = vec!["lh"; n];
    let mut by_x: Vec<usize> = (0..n).collect();
    by_x.sort_by(|&a, &b| legs[b].1[0].total_cmp(&legs[a].1[0]).then(a.cmp(&b)));
    let half = n / 2;
    let mut left: Vec<usize> = by_x[..half].to_vec();
    let mut right: Vec<usize> = by_x[half..].to_vec();
    left.sort_by(|&a, &b| legs[b].1[2].total_cmp(&legs[a].1[2]).then(a.cmp(&b)));
    right.sort_by(|&a, &b| legs[b].1[2].total_cmp(&legs[a].1[2]).then(a.cmp(&b)));
    let (l_keys, r_keys): (&[&str], &[&str]) = match n {
        2 => (&["l"], &["r"]),
        4 => (&["lf", "lh"], &["rf", "rh"]),
        6 => (&["l1", "l2", "l3"], &["r1", "r2", "r3"]),
        8 => (&["l1", "l2", "l3", "l4"], &["r1", "r2", "r3", "r4"]),
        _ => (&["l1", "l2", "l3", "l4"], &["r1", "r2", "r3", "r4"]),
    };
    for (idx, &leg_i) in left.iter().enumerate() {
        out[leg_i] = l_keys[idx.min(l_keys.len() - 1)];
    }
    for (idx, &leg_i) in right.iter().enumerate() {
        out[leg_i] = r_keys[idx.min(r_keys.len() - 1)];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_froude_matches_alexander_jayes() {
        let walk = froude_cycle(0.25, 0.62, true);
        assert!((walk.stride - 0.93).abs() < 0.005, "{walk:?}");
        assert!((walk.period - 0.75).abs() < 0.005, "{walk:?}");
        assert!((walk.duty_hind - 0.65).abs() < 0.01, "{walk:?}");
        assert!((walk.duty_fore - 0.63).abs() < 0.01, "{walk:?}");
        let trot = froude_cycle(1.0, 0.62, false);
        assert!((trot.stride - 1.178).abs() < 0.005, "{trot:?}");
        let gallop = froude_cycle(3.0, 0.62, false);
        assert!((gallop.stride - 1.828).abs() < 0.01, "{gallop:?}");
    }

    #[test]
    fn non_cursorial_and_elephant_stride_laws_match_c2() {
        // C2 §3 non-cursorial running (Alexander & Jayes 1983): 2.7 * Fr^0.28 * h.
        let bear_trot = froude_cycle_for(0.90, 0.90, false, StrideLaw::NonCursorial);
        let want_bear = 0.90 * 2.7 * dmath::pow(0.90, 0.28);
        assert!((bear_trot.stride - want_bear).abs() < 1e-4, "{bear_trot:?} vs {want_bear}");
        assert!((bear_trot.period - bear_trot.stride / bear_trot.speed).abs() < 1e-4);
        // Non-cursorial walking keeps Alexander & Jayes 2.4 * Fr^0.34 * h.
        let bear_walk = froude_cycle_for(0.25, 0.90, true, StrideLaw::NonCursorial);
        assert_eq!(bear_walk, froude_cycle(0.25, 0.90, true));

        // C2 §3 elephant (Hutchinson et al. 2006 Table 3 African elephant): 2.0 * u_hat^0.35 = 2.0 * Fr^0.175.
        let ele = froude_cycle_for(0.14, 2.20, true, StrideLaw::Elephant);
        let want_ele = 2.20 * 2.0 * dmath::pow(0.14, 0.175);
        assert!((ele.stride - want_ele).abs() < 1e-4, "{ele:?} vs {want_ele}");
        let ele_fast = froude_cycle_for(1.0, 2.20, false, StrideLaw::Elephant);
        assert!((ele_fast.stride - 4.40).abs() < 1e-4, "{ele_fast:?}");
        assert_eq!(StrideLaw::parse("non_cursorial"), Some(StrideLaw::NonCursorial));
        assert_eq!(StrideLaw::parse("elephant"), Some(StrideLaw::Elephant));
        assert_eq!(StrideLaw::parse("unknown"), None);
    }

    #[test]
    fn all_named_patterns_exist_and_classify_cleanly() {
        for name in [
            "lateral_walk",
            "trot",
            "pace",
            "canter",
            "transverse_gallop",
            "rotary_gallop",
            "bound",
            "sprawl_walk",
            "biped_walk",
            "hop",
            "tripod",
            "tetrapod",
            "wave",
            "spider",
        ] {
            let p = pattern(name).unwrap_or_else(|| panic!("missing pattern {name}"));
            assert!(p.phases.iter().all(|(_, ph)| (0.0..1.0).contains(ph)), "{name}");
        }
        // Geometric fallback handles humerus_l / femur_l naming without _lf/_lh suffixes.
        let keys = classify_legs(&[
            ("humerus_l", [0.12, 0.5, 0.3]),
            ("humerus_r", [-0.12, 0.5, 0.3]),
            ("femur_l", [0.12, 0.5, -0.3]),
            ("femur_r", [-0.12, 0.5, -0.3]),
        ]);
        assert_eq!(keys, ["lf", "rf", "lh", "rh"]);
    }
}
