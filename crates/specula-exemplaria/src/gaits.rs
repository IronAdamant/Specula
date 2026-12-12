//! Footfall patterns and dynamic similarity: a gait written in a plan's terms (a phase for each
//! foot, at a Froude number), so its stride and period come from the specimen's own legs
//! (docs/design/EXEMPLARIA.md, A.5; research C2, C6, C7).
//!
//! Quadruped legs are named `lh`, `lf`, `rh`, `rf` (left hind, left fore, right hind, right fore;
//! `lh` at phase 0, research C2's convention). Arthropod legs are named front-to-back per side as
//! `l1`..`l4` and `r1`..`r4` (research C7).

use crate::draw::pow;

/// Gravity, m/s².
pub const G: f64 = 9.81;

/// A footfall pattern.
#[derive(Debug)]
pub struct Pattern {
    pub name: &'static str,
    /// Landing phase of each foot (`lh` at 0).
    pub phases: &'static [(&'static str, f64)],
    /// Where the phases came from.
    pub source: &'static str,
    /// A walk (the walking stride and duty equations) or a run.
    pub walk: bool,
}

/// The patterns a plan's gaits take.
pub const PATTERNS: &[Pattern] = &[
    Pattern {
        name: "lateral_walk",
        phases: &[("lh", 0.0), ("lf", 0.16), ("rh", 0.50), ("rf", 0.67)],
        source: "Maes et al. 2008, J Exp Biol 211:138, Table 2: Malinois lateral walk, 189 sequences (research C2 1a, converted to LH = 0)",
        walk: true,
    },
    Pattern {
        name: "trot",
        phases: &[("lh", 0.0), ("lf", 0.50), ("rh", 0.49), ("rf", 0.01)],
        source: "Maes et al. 2008, J Exp Biol 211:138, Table 2: Malinois trot, 180 sequences (research C2 1a, converted to LH = 0)",
        walk: false,
    },
    Pattern {
        name: "pace",
        phases: &[("lh", 0.0), ("lf", 0.04), ("rh", 0.50), ("rf", 0.55)],
        source: "Maes et al. 2008, J Exp Biol 211:138, Table 2: Malinois pace, 30 sequences (research C2 1a, converted to LH = 0)",
        walk: false,
    },
    Pattern {
        name: "canter",
        phases: &[("lh", 0.0), ("lf", 0.33), ("rh", 0.33), ("rf", 0.60)],
        source: "Robilliard, Pfau and Wilson 2007, J Exp Biol 210:187, Tables 1 and 4: Icelandic horse right canter (research C2 1c)",
        walk: false,
    },
    Pattern {
        name: "transverse_gallop",
        phases: &[("lh", 0.0), ("lf", 0.37), ("rh", 0.20), ("rf", 0.66)],
        source: "Maes et al. 2008, J Exp Biol 211:138, Table 2: Malinois transverse gallop, 29 sequences (research C2 1a, converted to LH = 0)",
        walk: false,
    },
    Pattern {
        name: "rotary_gallop",
        phases: &[("lh", 0.0), ("lf", 0.24), ("rh", 0.82), ("rf", 0.45)],
        source: "Maes et al. 2008, J Exp Biol 211:138, Table 2: Malinois slow rotary gallop, 39 sequences (research C2 1a, converted to LH = 0)",
        walk: false,
    },
    Pattern {
        name: "bound",
        phases: &[("lh", 0.0), ("lf", 0.45), ("rh", 0.0), ("rf", 0.45)],
        source: "Maes et al. 2008 Table 1 and Renous, Herbin and Gasc 2004: bound with synchronous fore and hind pairs (research C2 1f)",
        walk: false,
    },
    Pattern {
        name: "sprawl_walk",
        phases: &[("lh", 0.0), ("lf", 0.43), ("rh", 0.50), ("rf", 0.93)],
        source: "Ashley-Ross 1994a, J Exp Biol 193:255: sprawling lateral-sequence diagonal-couplet walk (research C6 5)",
        walk: true,
    },
    Pattern {
        name: "biped_walk",
        phases: &[("l", 0.0), ("r", 0.50)],
        source: "Clark 1975; Verstappen, Aerts and Van Damme 2000; Andrada et al. 2015 (research C3 7): symmetric alternating avian biped stride",
        walk: true,
    },
    Pattern {
        name: "hop",
        phases: &[("l", 0.0), ("r", 0.0)],
        source: "Clark 1975; Verstappen, Aerts and Van Damme 2000; Provini and Hoefling 2020 (research C3 7): synchronous saltatorial passerine hop",
        walk: false,
    },
    Pattern {
        name: "tripod",
        phases: &[("l1", 0.0), ("r2", 0.0), ("l3", 0.0), ("r1", 0.50), ("l2", 0.50), ("r3", 0.50)],
        source: "Mendes et al. 2013, eLife 2:e00231, and Wahl et al. 2015, J Comp Physiol A 201:645-656: alternating insect tripod gait (research C7 2)",
        walk: false,
    },
    Pattern {
        name: "tetrapod",
        phases: &[("l3", 0.0), ("r2", 0.0), ("l2", 0.333), ("r1", 0.333), ("l1", 0.667), ("r3", 0.667)],
        source: "Mendes et al. 2013, eLife 2:e00231: metachronal insect tetrapod gait (research C7 2)",
        walk: true,
    },
    Pattern {
        name: "wave",
        phases: &[("l3", 0.0), ("l2", 0.167), ("l1", 0.333), ("r3", 0.50), ("r2", 0.667), ("r1", 0.833)],
        source: "Mendes et al. 2013, eLife 2:e00231, and DeAngelis et al. 2019, eLife 8:e46409: metachronal hind-to-front wave gait (research C7 2)",
        walk: true,
    },
    Pattern {
        name: "spider",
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
        source: "Weihmann 2013, PLoS ONE 8(6):e65788, and Silva-Pereyra et al. 2019, PeerJ 7:e7748: alternating tetrapod spider gait (research C7 3, R7-2F A1/A4)",
        walk: true,
    },
];

/// The pattern of this name.
pub fn pattern(name: &str) -> Option<&'static Pattern> {
    PATTERNS.iter().find(|p| p.name == name)
}

/// Dynamic-similarity stride-length law (Alexander & Jayes 1983; Hutchinson et al. 2006,
/// research C2 §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StrideLaw {
    /// Cursorial mammals: walk `2.4 Fr^0.34`, run `1.9 Fr^0.40` (Alexander & Jayes 1983).
    #[default]
    Cursorial,
    /// Non-cursorial / plantigrade mammals (bears, rodents): walk `2.4 Fr^0.34`,
    /// run `2.7 Fr^0.28` (Alexander & Jayes 1983, research C2 §3).
    NonCursorial,
    /// African elephant (*Loxodonta africana*): `2.0 u_hat^0.35 = 2.0 Fr^0.175` across all
    /// speeds (Hutchinson et al. 2006 Table 3, research C2 §3).
    Elephant,
}

impl StrideLaw {
    pub fn name(self) -> &'static str {
        match self {
            StrideLaw::Cursorial => "cursorial",
            StrideLaw::NonCursorial => "non_cursorial",
            StrideLaw::Elephant => "elephant",
        }
    }
}

/// A gait at a Froude number for hips `h` metres high: stride (m), period (s), duty factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cycle {
    pub stride: f64,
    pub period: f64,
    pub duty: f64,
    pub speed: f64,
}

/// Where the cursorial stride and duty equations came from.
pub const SIMILARITY: &str = "Alexander and Jayes 1983, J Zool 201:135, via Hutchinson et al. 2006 Table 6 (research C2 3): walk stride/h = 2.4 Fr^0.34, duty 0.51 Fr^-0.18; run stride/h = 1.9 Fr^0.40 (cursorial), duty 0.53 Fr^-0.28";

/// Where the non-cursorial running stride equation came from.
pub const SIMILARITY_NON_CURSORIAL: &str = "Alexander and Jayes 1983, J Zool 201:135 (research C2 3): non-cursorial running stride/h = 2.7 Fr^0.28, duty 0.53 Fr^-0.28";

/// Where the African elephant stride equation came from.
pub const SIMILARITY_ELEPHANT: &str = "Hutchinson et al. 2006, J Exp Biol 209:3812 Table 3 (research C2 3): Loxodonta africana stride/h = 2.0 u_hat^0.35 = 2.0 Fr^0.175";

/// Alexander and Jayes's dynamic similarity ([`SIMILARITY`]): speed from the Froude number,
/// stride and duty from the walking or running equations, the period from the two.
pub fn cycle(froude: f64, h: f64, walk: bool) -> Cycle {
    cycle_for(froude, h, walk, StrideLaw::Cursorial)
}

/// Dynamic similarity under a chosen C2 §3 [`StrideLaw`].
pub fn cycle_for(froude: f64, h: f64, walk: bool, law: StrideLaw) -> Cycle {
    let speed = (froude * G * h).sqrt();
    let (k, e) = match law {
        StrideLaw::Elephant => (2.0, 0.175),
        StrideLaw::NonCursorial if !walk => (2.7, 0.28),
        _ if walk => (2.4, 0.34),
        _ => (1.9, 0.40),
    };
    let (d, de) = if walk { (0.51, -0.18) } else { (0.53, -0.28) };
    let stride = h * k * pow(froude, e);
    let duty = (d * pow(froude, de)).clamp(0.2, 0.9);
    Cycle { stride, period: stride / speed, duty, speed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probes_walk() {
        // The design note's probe: Fr 0.25, h 0.62 m gives 0.93 m, 0.75 s, duty 0.65.
        let c = cycle(0.25, 0.62, true);
        assert!((c.stride - 0.93).abs() < 0.005 && (c.period - 0.75).abs() < 0.005 && (c.duty - 0.65).abs() < 0.005, "{c:?}");
        for p in PATTERNS {
            assert_eq!(p.phases[0].1, 0.0, "{}", p.name);
            assert!(p.phases.iter().all(|(_, x)| (0.0..1.0).contains(x)), "{}", p.name);
        }
        for name in ["lateral_walk", "trot", "pace", "canter", "transverse_gallop", "rotary_gallop", "bound", "sprawl_walk"] {
            assert_eq!(pattern(name).unwrap().phases[0], ("lh", 0.0));
        }
        for name in ["biped_walk", "hop"] {
            assert_eq!(pattern(name).unwrap().phases[0], ("l", 0.0));
        }
        for name in ["tripod", "tetrapod", "wave", "spider"] {
            assert!(pattern(name).is_some(), "missing pattern {name}");
        }
        let nonc = cycle_for(0.90, 0.90, false, StrideLaw::NonCursorial);
        assert!((nonc.stride - 0.90 * 2.7 * pow(0.90, 0.28)).abs() < 1e-6);
        let ele = cycle_for(0.14, 2.20, true, StrideLaw::Elephant);
        assert!((ele.stride - 2.20 * 2.0 * pow(0.14, 0.175)).abs() < 1e-6);
    }
}
