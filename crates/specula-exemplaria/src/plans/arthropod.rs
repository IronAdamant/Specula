//! The arthropod plan: six-legged insects, eight-legged arachnids, and decapod-style crabs
//! (docs/design/EXEMPLARIA.md, stage A; research C7, R7-2F).
//!
//! One species-agnostic `BodyPlanBuilder` topology generates three distinct body architectures
//! (`insect` 3-part head/thorax/abdomen or armoured elytra, `arachnid` 2-part prosoma/opisthosoma,
//! and `crab` wide flattened carapace with twin front chelipeds) with either 6 or 8 radially
//! splayed 4-segment walking legs (`coxa` -> `femur` -> `tibia` -> `tarsus`). Every specimen
//! builds as a pure-quad Catmull-Clark mesh (0 open edges, 0 turned faces), QEM LODs, analytic
//! skinning across 32-42 bones, exact `y = 0` grounding (`|low| < 1 mm`), and 4-segment IK
//! locomotion clips (`tripod`, `tetrapod`, `wave`, `spider`) verified by `footfalls` and `stride`.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::gaits;
use crate::plan::{
    MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit,
};
use crate::write::{BodyPlanBuilder, BranchBuilder, Writing};
use specula_core::Json;

/// The arthropod plan.
pub static PLAN: Arthropod = Arthropod;

pub struct Arthropod;

const SIZE: SizeDef = SizeDef {
    name: "body_length",
    unit: Unit::Metre,
    mean: 0.080,
    sd: 0.008,
    range: [0.02, 12.0],
    about: "total body length from posterior abdomen/carapace rim to anterior head/orbital rim (excluding antennae, horn, and claws)",
};

const NUMBERS: &[NumberDef] = &[
    NumberDef {
        name: "thorax_length",
        unit: Unit::Metre,
        share: 0.36,
        exponent: 1.0,
        traits: &[("build", 0.15)],
        range: [0.005, 8.0],
        about: "length of the leg-bearing thorax, cephalothorax, or central crab carapace",
    },
    NumberDef {
        name: "abdomen_length",
        unit: Unit::Metre,
        share: 0.44,
        exponent: 1.0,
        traits: &[("build", 0.30)],
        range: [0.004, 10.0],
        about: "length of the posterior abdomen, gaster, elytra rear, or tucked crab apron",
    },
    NumberDef {
        name: "head_length",
        unit: Unit::Metre,
        share: 0.20,
        exponent: 1.0,
        traits: &[("head", 0.60)],
        range: [0.003, 5.0],
        about: "length of the anterior head capsule or frontal orbital margin",
    },
    NumberDef {
        name: "thorax_width",
        unit: Unit::Metre,
        share: 0.34,
        exponent: 1.0,
        traits: &[("build", 0.90)],
        range: [0.005, 16.0],
        about: "broadest lateral width of the thorax, cephalothorax, or crab carapace",
    },
    NumberDef {
        name: "thorax_height",
        unit: Unit::Metre,
        share: 0.26,
        exponent: 1.0,
        traits: &[("build", 0.80)],
        range: [0.004, 10.0],
        about: "vertical thickness of the thorax or carapace",
    },
    NumberDef {
        name: "abdomen_width",
        unit: Unit::Metre,
        share: 0.40,
        exponent: 1.0,
        traits: &[("build", 1.00)],
        range: [0.005, 12.0],
        about: "broadest lateral width of the abdomen, domed elytra, or opisthosoma",
    },
    NumberDef {
        name: "abdomen_height",
        unit: Unit::Metre,
        share: 0.32,
        exponent: 1.0,
        traits: &[("build", 0.90)],
        range: [0.004, 10.0],
        about: "vertical thickness of the abdomen or domed elytra",
    },
    NumberDef {
        name: "head_width",
        unit: Unit::Metre,
        share: 0.24,
        exponent: 1.0,
        traits: &[("head", 0.90), ("build", 0.25)],
        range: [0.004, 8.0],
        about: "lateral breadth across the head capsule and eyes",
    },
    NumberDef {
        name: "leg_length",
        unit: Unit::Metre,
        share: 0.95,
        exponent: 1.0,
        traits: &[("legs", 1.00)],
        range: [0.015, 24.0],
        about: "mean straightened walking-leg length (coxa + femur + tibia + tarsus)",
    },
    NumberDef {
        name: "leg_girth",
        unit: Unit::Metre,
        share: 0.065,
        exponent: 1.0,
        traits: &[("build", 0.85)],
        range: [0.0015, 3.0],
        about: "femur diameter at the walking leg's broadest point",
    },
    NumberDef {
        name: "body_clearance",
        unit: Unit::Metre,
        share: 0.26,
        exponent: 1.0,
        traits: &[("legs", 0.60)],
        range: [0.004, 8.0],
        about: "ventral ground clearance of the thorax or carapace above y = 0",
    },
    NumberDef {
        name: "femur_share",
        unit: Unit::Ratio,
        share: 0.33,
        exponent: 0.0,
        traits: &[],
        range: [0.18, 0.50],
        about: "femur (or merus) fraction of total walking-leg length",
    },
    NumberDef {
        name: "tibia_share",
        unit: Unit::Ratio,
        share: 0.32,
        exponent: 0.0,
        traits: &[],
        range: [0.18, 0.48],
        about: "tibia (or patella+tibia / carpus+propodus) fraction of total walking-leg length",
    },
    NumberDef {
        name: "tarsus_share",
        unit: Unit::Ratio,
        share: 0.26,
        exponent: 0.0,
        traits: &[],
        range: [0.12, 0.44],
        about: "tarsus (or metatarsus+tarsus / dactylus) fraction of total walking-leg length",
    },
    NumberDef {
        name: "appendage_length",
        unit: Unit::Metre,
        share: 0.42,
        exponent: 1.0,
        traits: &[("head", 0.70)],
        range: [0.004, 14.0],
        about: "length of the anterior species feature (antennae, beetle horn, pedipalps, or crab chelipeds)",
    },
];

const RELATIONS: &[RelationDef] = &[
    RelationDef {
        name: "legs_clear_body",
        terms: &[("leg_length", 1.0), ("body_clearance", -1.5)],
        margin: 0.003,
        yields: "leg_length",
        about: "walking legs must exceed 1.5x ventral body clearance so arched legs reach y = 0 with IK slack",
    },
    RelationDef {
        name: "thorax_holds_coxae",
        terms: &[("thorax_length", 1.0), ("leg_girth", -1.2)],
        margin: 0.001,
        yields: "thorax_length",
        about: "thorax must stay longer than 1.2x femur diameter so sequential coxa sockets stay separate",
    },
];

const TRAITS: &[TraitDef] = &[
    TraitDef {
        name: "build",
        spread: 0.07,
        about: "exoskeleton breadth, carapace depth, abdomen fullness, and leg stoutness",
    },
    TraitDef {
        name: "legs",
        spread: 0.05,
        about: "walking-leg reach and ventral body clearance",
    },
    TraitDef {
        name: "head",
        spread: 0.05,
        about: "head capsule breadth and anterior appendage length",
    },
];

const ROLES: &[RoleDef] = &[
    RoleDef {
        name: "coat",
        hint: "#4a382c",
        about: "dorsal exoskeleton, chitinous carapace, elytra, and upper leg segments",
    },
    RoleDef {
        name: "underside",
        hint: "#7c6450",
        about: "ventral sternites, waist membranes, and lower carapace rim",
    },
    RoleDef {
        name: "eye",
        hint: "#161414",
        about: "compound eyes, anterior spider ocelli, and crab eyestalk bulbs",
    },
    RoleDef {
        name: "claw",
        hint: "#261e1a",
        about: "mandibles, chelicerae, beetle horn, crab pincers, and distal tarsal tips",
    },
];

const OPTIONS: &[OptionDef] = &[
    OptionDef {
        name: "body_plan",
        values: &["insect", "arachnid", "crab"],
        default: "insect",
        about: "tagma layout: insect (3-part head/thorax/abdomen), arachnid (2-part prosoma/opisthosoma), or crab (wide flattened carapace)",
    },
    OptionDef {
        name: "leg_pairs",
        values: &["three", "four"],
        default: "three",
        about: "walking-leg count: three pairs (6 legs) or four pairs (8 legs)",
    },
    OptionDef {
        name: "head_feature",
        values: &["antennae", "horn", "pedipalps", "claws"],
        default: "antennae",
        about: "anterior morphology: elbowed antennae + mandibles, armoured elytra + dorsal horn, tactile pedipalps + fangs, or twin front chelipeds + eyestalks",
    },
];

const MOTIONS: &[MotionDef] = &[
    MotionDef {
        name: "walk",
        generator: "gait",
        patterns: &["tripod", "spider", "tetrapod", "wave"],
        presets: &[],
        froude: true,
        about: "primary walking gait (tripod for 6-leg insects; alternating tetrapod spider gait for 8-leg arachnids and crabs)",
    },
    MotionDef {
        name: "crawl",
        generator: "gait",
        patterns: &["wave", "tetrapod", "tripod", "spider"],
        presets: &[],
        froude: true,
        about: "slow metachronal crawl (hind-to-front wave or insect tetrapod)",
    },
    MotionDef {
        name: "idle",
        generator: "idle",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "alert standing idle with gentle breathing and antennae/pedipalp/claw motion",
    },
    MotionDef {
        name: "attack",
        generator: "swing",
        patterns: &[],
        presets: &["bite", "gore", "lunge", "pinch"],
        froude: false,
        about: "anterior strike with planted legs (mandible snap, horn thrust, fang lunge, or twin-claw pinch)",
    },
    MotionDef {
        name: "hit",
        generator: "recoil",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "damped flinch recoil on carapace and head with planted legs",
    },
    MotionDef {
        name: "death",
        generator: "collapse",
        patterns: &[],
        presets: &["curl"],
        froude: false,
        about: "curled-leg collapse lowering the carapace onto the ground",
    },
];

impl Plan for Arthropod {
    fn name(&self) -> &'static str {
        "arthropod"
    }
    fn about(&self) -> &'static str {
        "six- and eight-legged insects, spiders, and crabs with 4-segment IK legs and tripod/tetrapod/wave/spider gaits"
    }
    fn size(&self) -> &'static SizeDef {
        &SIZE
    }
    fn numbers(&self) -> &'static [NumberDef] {
        NUMBERS
    }
    fn relations(&self) -> &'static [RelationDef] {
        RELATIONS
    }
    fn traits(&self) -> &'static [TraitDef] {
        TRAITS
    }
    fn roles(&self) -> &'static [RoleDef] {
        ROLES
    }
    fn options(&self) -> &'static [OptionDef] {
        OPTIONS
    }
    fn motions(&self) -> &'static [MotionDef] {
        MOTIONS
    }
    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        write_arthropod(s, w)
    }
}

/// Unpacked specimen dimensions and options (all lengths in world metres).
struct Dim {
    ov: f64,
    y0: f64,
    body_len: f64,
    tl: f64,
    al: f64,
    hl: f64,
    tw: f64,
    th: f64,
    aw: f64,
    ah: f64,
    hw: f64,
    ll: f64,
    lg: f64,
    clear: f64,
    s_coxa: f64,
    s_femur: f64,
    s_tibia: f64,
    s_tarsus: f64,
    app_len: f64,
    body_plan: &'static str,
    leg_pairs: &'static str,
    head_feature: &'static str,
}

/// One trunk cross-section in world metres (26 rows, `0` rear to `25` front).
#[derive(Clone, Copy)]
struct TrunkRow {
    z: f64,
    yc: f64,
    rx: f64,
    ry_up: f64,
    ry_dn: f64,
    sq: f64,
    w_abd: f64,
    w_core: f64,
    w_head: f64,
}

/// Precomputed 4-segment leg geometry for one `+X` (left) walking leg.
#[derive(Clone, Copy)]
struct LegGeom {
    pair: usize, // 1..=3 or 1..=4 (front to back)
    row_start: usize,
    joints: [[f64; 3]; 5], // coxa head, femur head, tibia head, tarsus head, ground tip
    total_len: f64,
}

/// Shared anatomical landmarks used identically by rig, mesh, and clips.
struct Landmarks {
    core_bone: &'static str,
    rows: [TrunkRow; 26],
    z_abd_back: f64,
    z_abd_front: f64,
    z_core_mid: f64,
    z_head_base: f64,
    z_head_tip: f64,
    y_core: f64,
    y_abd: f64,
    y_head: f64,
    legs: Vec<LegGeom>,
    leg_x_max: f64,
    mean_leg_len: f64,
}

fn opt_str<'a>(s: &Specimen, name: &str, allowed: &[&'a str], fallback: &'a str) -> &'a str {
    let v = s.option(name);
    allowed.iter().copied().find(|&a| a == v).unwrap_or(fallback)
}

#[inline]
fn pt(d: &Dim, p: [f64; 3]) -> [f64; 3] {
    [p[0] / d.ov, p[1] / d.ov, p[2] / d.ov]
}

#[inline]
fn sc(d: &Dim, v: f64) -> f64 {
    v / d.ov
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

#[inline]
fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Smooth dome profile `sin(pi * u)^p` over `u in [0, 1]` using deterministic `dmath::sin_f64`.
fn dome(u: f64, min_end: f64) -> f64 {
    let s = specula_core::dmath::sin_f64(std::f64::consts::PI * u.clamp(0.0, 1.0)).max(0.0);
    min_end + (1.0 - min_end) * s.sqrt()
}

/// Evaluates the outward surface point on trunk row `r` at angular column `col` (`0..=8`:
/// `0` = dorsal midline, `4` = lateral `+X`, `8` = ventral midline).
fn trunk_surface(r: &TrunkRow, col_f: f64) -> [f64; 3] {
    let ang = std::f64::consts::PI * (col_f / 8.0);
    let sx = specula_core::dmath::sin_f64(ang);
    let cy = specula_core::dmath::cos_f64(ang);
    let ry = if cy >= 0.0 { r.ry_up } else { r.ry_dn };
    [r.rx * sx, r.yc + ry * cy, r.z]
}

fn build_trunk_rows(d: &Dim) -> ([TrunkRow; 26], f64, f64, f64, f64, f64, f64, f64, f64) {
    let is_beetle = d.body_plan == "insect" && d.head_feature == "horn";
    let is_arachnid = d.body_plan == "arachnid";
    let is_crab = d.body_plan == "crab";

    // Centre the leg-bearing thorax/carapace around z = 0 (`rows 9..=19`).
    let z_core_back = -0.50 * d.tl;
    let z_core_front = 0.50 * d.tl;
    let z_abd_back = z_core_back - d.al;
    let z_head_tip = z_core_front + d.hl;

    let y_belly = d.y0 + d.clear;
    let y_core = y_belly + 0.45 * d.th;
    let y_abd = if is_arachnid {
        y_belly + 0.44 * d.ah
    } else if is_beetle {
        y_belly + 0.46 * d.ah
    } else if is_crab {
        y_belly + 0.44 * d.th
    } else {
        y_belly + 0.48 * d.ah
    };
    let y_head = if is_crab {
        y_core
    } else if is_beetle {
        y_belly + 0.36 * d.th
    } else {
        y_core + 0.04 * d.th
    };

    let mut rows = [TrunkRow {
        z: 0.0,
        yc: y_core,
        rx: 0.5 * d.tw,
        ry_up: 0.5 * d.th,
        ry_dn: 0.5 * d.th,
        sq: 2.2,
        w_abd: 0.0,
        w_core: 1.0,
        w_head: 0.0,
    }; 26];

    // --- Rows 0..=8: posterior abdomen / gaster / elytra / tucked crab rear ---
    for (idx, row) in rows.iter_mut().enumerate().take(9) {
        let u = idx as f64 / 8.0; // 0 = rear tip, 1 = waist at row 8
        let z = lerp(z_abd_back, z_core_back - 0.04 * d.tl, u);
        let (rx, ry_up, ry_dn, yc, sq) = if is_crab {
            // Crab: narrow tucked rear apron widening rapidly into the broad lateral carapace.
            let t = 0.20 + 0.80 * u.sqrt();
            let rx = 0.5 * lerp(0.32 * d.aw, 0.92 * d.tw, t);
            let h_scale = 0.48 + 0.52 * t;
            (rx, 0.58 * d.th * h_scale, 0.36 * d.th * h_scale, y_core, 2.7)
        } else if is_beetle {
            // Beetle: broad domed armoured elytra shell meeting the pronotum at row 8.
            let p = if idx <= 6 {
                dome((idx as f64 + 0.35) / 7.5, 0.16)
            } else if idx == 7 {
                0.96
            } else {
                0.89 // crisp anatomical elytra-pronotum groove
            };
            let rx = 0.5 * d.aw * p;
            let ry_up = 0.68 * d.ah * p;
            let ry_dn = 0.30 * d.ah * (0.45 + 0.55 * p);
            let yc = y_belly + ry_dn;
            (rx, ry_up, ry_dn, yc, 2.6)
        } else if is_arachnid {
            // Spider: large plump opisthosoma tapering sharply into a narrow pedicel waist.
            let (p, h_k) = match idx {
                0 => (0.20, 0.24),
                1 => (0.64, 0.68),
                2 => (0.94, 0.96),
                3 => (1.00, 1.00),
                4 => (0.96, 0.95),
                5 => (0.78, 0.78),
                6 => (0.46, 0.48),
                7 => (0.22, 0.26), // narrow pedicel waist
                _ => (0.26, 0.30),
            };
            let yc = lerp(y_abd, y_core, u * u);
            (0.5 * d.aw * p, 0.56 * d.ah * h_k, 0.44 * d.ah * h_k, yc, 2.0)
        } else {
            // Ant / slender insect: teardrop gaster + crisp pinched wasp-waist petiole!
            let (p, h_k) = match idx {
                0 => (0.14, 0.16),
                1 => (0.60, 0.62),
                2 => (0.94, 0.94),
                3 => (1.00, 1.00),
                4 => (0.92, 0.90),
                5 => (0.66, 0.66),
                6 => (0.34, 0.36),
                7 => (0.16, 0.22), // pinched petiole node
                _ => (0.20, 0.26),
            };
            let yc = lerp(y_abd - 0.04 * d.ah, y_core, idx as f64 / 8.0);
            (0.5 * d.aw * p, 0.54 * d.ah * h_k, 0.46 * d.ah * h_k, yc, 2.0)
        };
        let (w_abd, w_core) = if idx <= 6 {
            (1.0, 0.0)
        } else if idx == 7 {
            (0.65, 0.35)
        } else {
            (0.30, 0.70)
        };
        *row = TrunkRow { z, yc, rx, ry_up, ry_dn, sq, w_abd, w_core, w_head: 0.0 };
    }

    // --- Rows 9..=19: leg-bearing thorax / cephalothorax / wide crab carapace ---
    for (idx, row) in rows.iter_mut().enumerate().take(20).skip(9) {
        let u = (idx - 9) as f64 / 10.0; // 0..=1 along thorax
        let z = lerp(z_core_back, z_core_front, u);
        let (rx, ry_up, ry_dn, yc, sq) = if is_crab {
            // Wide oval/hexagonal brachyuran carapace: widest across middle leg pairs.
            let bulge = 0.84 + 0.16 * specula_core::dmath::sin_f64(std::f64::consts::PI * u);
            let taper_front = if idx >= 18 { lerp(1.0, 0.78, (idx - 17) as f64 / 2.0) } else { 1.0 };
            let rx = 0.5 * d.tw * bulge * taper_front;
            (rx, 0.62 * d.th * bulge, 0.38 * d.th * bulge, y_core, 2.8)
        } else if is_beetle {
            // Domed pronotum shield covering the thorax.
            let p = 0.84 + 0.16 * specula_core::dmath::sin_f64(std::f64::consts::PI * u);
            let taper = if idx >= 18 { lerp(1.0, 0.76, (idx - 17) as f64 / 2.0) } else { 1.0 };
            let rx = 0.5 * d.tw * p * taper;
            let ry_up = 0.66 * d.th * p * taper;
            let ry_dn = 0.34 * d.th * p;
            (rx, ry_up, ry_dn, y_belly + ry_dn, 2.5)
        } else if is_arachnid {
            // Compact oval prosoma / cephalothorax.
            let p = 0.68 + 0.32 * specula_core::dmath::sin_f64(std::f64::consts::PI * u);
            let rx = 0.5 * d.tw * p;
            (rx, 0.56 * d.th * p, 0.44 * d.th * p, y_core, 2.1)
        } else {
            // Muscular arched ant mesosoma (pronounced pronotal/mesonotal arch).
            let p = 0.64 + 0.36 * specula_core::dmath::sin_f64(std::f64::consts::PI * u);
            let hump = 0.12 * d.th * specula_core::dmath::sin_f64(std::f64::consts::PI * u);
            let rx = 0.5 * d.tw * p;
            (rx, 0.58 * d.th * p + hump, 0.44 * d.th * p, y_core, 2.1)
        };
        let (w_core, w_head) = if idx == 19 { (0.80, 0.20) } else { (1.0, 0.0) };
        *row = TrunkRow { z, yc, rx, ry_up, ry_dn, sq, w_abd: 0.0, w_core, w_head };
    }

    // --- Rows 20..=25: neck collar (row 20) + head capsule / anterior orbital margin ---
    for (idx, row) in rows.iter_mut().enumerate().skip(20) {
        let u = (idx - 20) as f64 / 5.0; // 0 = neck/collar, 1 = front tip
        let z = lerp(z_core_front + 0.05 * d.hl, z_head_tip, u);
        let (rx, ry_up, ry_dn, yc, sq) = if is_crab {
            // Broad frontal orbital margin of crab carapace.
            let p = match idx {
                20 => 1.00,
                21 => 0.94,
                22 => 0.86,
                23 => 0.74,
                24 => 0.52,
                _ => 0.22,
            };
            let h_p = 0.36 + 0.54 * p;
            (0.5 * d.hw * p, 0.52 * d.th * h_p, 0.34 * d.th * h_p, y_core, 2.7)
        } else if is_beetle {
            // Compact armoured head emerging from pronotum.
            let p = match idx {
                20 => 0.88,
                21 => 0.96,
                22 => 1.00,
                23 => 0.86,
                24 => 0.60,
                _ => 0.28,
            };
            let rx = 0.5 * d.hw * p;
            let ry_up = 0.44 * d.th * p;
            let ry_dn = 0.34 * d.th * p;
            (rx, ry_up, ry_dn, y_head, 2.3)
        } else if is_arachnid {
            // Smooth front of cephalothorax (no pinched neck), flat broad eye/chelicera front.
            let p = match idx {
                20 => 0.96,
                21 => 0.98,
                22 => 0.92,
                23 => 0.76,
                24 => 0.50,
                _ => 0.22,
            };
            let rx = 0.5 * d.hw * p;
            (rx, 0.50 * d.th * p, 0.42 * d.th * p, y_core, 2.2)
        } else {
            // Ant: crisp narrow neck collar (row 20) opening into broad prognathous head capsule!
            let (p, h_p) = match idx {
                20 => (0.36, 0.42), // pinched neck
                21 => (0.82, 0.82),
                22 => (1.00, 0.96),
                23 => (0.94, 0.90),
                24 => (0.66, 0.66),
                _ => (0.28, 0.34),
            };
            let rx = 0.5 * d.hw * p;
            let yc = lerp(y_core, y_head - 0.04 * d.th, u);
            (rx, 0.46 * d.hw * h_p, 0.38 * d.hw * h_p, yc, 2.1)
        };
        let (w_core, w_head) = if idx == 20 { (0.45, 0.55) } else { (0.0, 1.0) };
        *row = TrunkRow { z, yc, rx, ry_up, ry_dn, sq, w_abd: 0.0, w_core, w_head };
    }

    (rows, z_abd_back, z_core_back, 0.0, z_core_front, z_head_tip, y_core, y_abd, y_head)
}

fn compute_landmarks(d: &Dim) -> Landmarks {
    let core_bone = if d.body_plan == "insect" { "thorax" } else { "cephalothorax" };
    let (rows, z_abd_back, z_abd_front, z_core_mid, z_head_base, z_head_tip, y_core, y_abd, y_head) =
        build_trunk_rows(d);

    let is_ant = d.body_plan == "insect" && d.head_feature == "antennae";
    let is_beetle = d.body_plan == "insect" && d.head_feature == "horn";
    let is_arachnid = d.body_plan == "arachnid";
    let is_crab = d.body_plan == "crab";

    // Femur upward elevation (sin, cos) giving each class its unmistakable leg silhouette.
    let (sin_f_pref, _cos_f_pref) = if is_arachnid {
        (0.62, 0.7846)
    } else if is_ant {
        (0.56, 0.8285)
    } else if is_crab {
        (0.44, 0.8980)
    } else if is_beetle {
        (0.42, 0.9075)
    } else {
        (0.50, 0.8660)
    };

    // Walking-leg pair specs: (pair_num 1..=N front-to-back, row_start, dir_xz [dx, dz], length_mul).
    // Patch rows sit strictly inside `10..=17` with >= 1 uncut trunk ring separating every pair.
    let specs: Vec<(usize, usize, [f64; 2], f64)> = if d.leg_pairs == "four" {
        let muls = if is_arachnid {
            // Grammostola rosea measured L1..L4 profile (Hao et al. 2019 Table 1: 60.4, 50.4, 50.5, 57.7).
            [1.10, 0.92, 0.92, 1.06]
        } else if is_crab {
            [1.04, 1.08, 1.02, 0.86]
        } else {
            [1.04, 0.98, 0.98, 1.00]
        };
        vec![
            (1, 16, [0.6691, 0.7431], muls[0]),  // +48 deg forward
            (2, 14, [0.9613, 0.2756], muls[1]),  // +16 deg
            (3, 12, [0.9613, -0.2756], muls[2]), // -16 deg
            (4, 10, [0.6691, -0.7431], muls[3]), // -48 deg backward
        ]
    } else {
        let muls = if is_ant {
            // Cataglyphis fortis measured L1..L3 profile (Guo et al. 2018 Table 1: 7.44, 8.94, 10.93).
            [0.84, 0.98, 1.18]
        } else {
            [0.92, 1.00, 1.08]
        };
        vec![
            (1, 16, [0.8090, 0.5878], muls[0]),  // +36 deg forward
            (2, 13, [1.0000, 0.0000], muls[1]),  //   0 deg lateral
            (3, 10, [0.7880, -0.6157], muls[2]), // -38 deg backward
        ]
    };

    let mut legs = Vec::with_capacity(specs.len());
    let mut leg_x_max = 0.5 * d.tw;
    let mut len_sum = 0.0;

    for (pair, row_start, dir_xz, mul) in specs {
        let r0 = &rows[row_start];
        let r1 = &rows[row_start + 1];
        let z_mid = 0.5 * (r0.z + r1.z);
        let rx_mid = 0.5 * (r0.rx + r1.rx);
        let yc_mid = 0.5 * (r0.yc + r1.yc);
        let rydn_mid = 0.5 * (r0.ry_dn + r1.ry_dn);

        // Place coxa head right at the ventrolateral carapace socket (`col ~ 5`, 112.5 deg)
        // so every segment extends strictly outward with zero fold-back into wide crab shells.
        let x0 = 0.92 * rx_mid;
        let y_sock = (yc_mid - 0.34 * rydn_mid).max(d.y0 + 0.65 * d.clear);
        let p0 = [x0, y_sock, z_mid];

        let l_tot = d.ll * mul;
        let l_coxa = l_tot * d.s_coxa;
        let l_femur = l_tot * d.s_femur;
        let l_tibia = l_tot * d.s_tibia;
        let l_tarsus = l_tot * d.s_tarsus;

        let p1 = [p0[0] + dir_xz[0] * l_coxa, p0[1], p0[2] + dir_xz[1] * l_coxa];

        // Cap femur elevation so tibia + tarsus always reach exact `y = y0` with crisp knee angle.
        let h_sock = p1[1] - d.y0;
        let h_tarsus = (0.84 * l_tarsus).min(0.60 * (h_sock + l_femur * sin_f_pref)).max(0.32 * l_tarsus);
        let max_knee_h = (0.86 * l_tibia + h_tarsus).max(h_sock + 0.12 * l_femur);
        let dy_femur = (l_femur * sin_f_pref).min((max_knee_h - h_sock).max(0.10 * l_femur));
        let dr_femur = (l_femur * l_femur - dy_femur * dy_femur).max(0.08 * l_femur * l_femur).sqrt();
        let p2 = [p1[0] + dir_xz[0] * dr_femur, p1[1] + dy_femur, p1[2] + dir_xz[1] * dr_femur];

        let y3_lo = d.y0 + 0.25 * l_tarsus;
        let y3_hi = (d.y0 + 0.90 * l_tarsus).min(p2[1] - 0.15 * l_tibia).max(y3_lo);
        let y3 = (d.y0 + h_tarsus).clamp(y3_lo, y3_hi);
        let dy_tibia = (p2[1] - y3).clamp(0.15 * l_tibia, 0.92 * l_tibia);
        let y3 = (p2[1] - dy_tibia).clamp(y3_lo, d.y0 + 0.92 * l_tarsus);
        let dy_tibia_eff = (p2[1] - y3).min(0.98 * l_tibia);
        let dr_tibia = (l_tibia * l_tibia - dy_tibia_eff * dy_tibia_eff).max(0.0).sqrt();
        let p3 = [p2[0] + dir_xz[0] * dr_tibia, y3, p2[2] + dir_xz[1] * dr_tibia];

        let dy_tarsus = (p3[1] - d.y0).min(0.98 * l_tarsus);
        let dr_tarsus = (l_tarsus * l_tarsus - dy_tarsus * dy_tarsus).max(0.0).sqrt();
        let p4 = [p3[0] + dir_xz[0] * dr_tarsus, d.y0, p3[2] + dir_xz[1] * dr_tarsus];

        let actual_len = dist3(p0, p1) + dist3(p1, p2) + dist3(p2, p3) + dist3(p3, p4);
        leg_x_max = leg_x_max.max(p4[0]).max(p3[0]).max(p2[0]);
        len_sum += actual_len;

        legs.push(LegGeom {
            pair,
            row_start,
            joints: [p0, p1, p2, p3, p4],
            total_len: actual_len,
        });
    }

    let mean_leg_len = len_sum / legs.len().max(1) as f64;
    Landmarks {
        core_bone,
        rows,
        z_abd_back,
        z_abd_front,
        z_core_mid,
        z_head_base,
        z_head_tip,
        y_core,
        y_abd,
        y_head,
        legs,
        leg_x_max,
        mean_leg_len,
    }
}

fn write_arthropod(s: &Specimen, w: &mut Writing) -> Result<(), Error> {
    let tl = s.get("thorax_length");
    let al = s.get("abdomen_length");
    let hl = s.get("head_length");
    let body_len = (tl + al + hl).max(0.01);
    let ov = (body_len / 0.65).clamp(0.05, 20.0);
    // Explicit ground offset (> 1e-6) so BodyPlanBuilder writes identical `ground_y` to both
    // `rig_json()` and `to_json()`, aligning mesh soles and tarsus tips at exact `y = 0.0000`.
    let y0 = round(0.02 * ov, Unit::Metre).max(0.002);

    let f_raw = s.get("femur_share");
    let t_raw = s.get("tibia_share");
    let ta_raw = s.get("tarsus_share");
    let c_raw = (1.0 - f_raw - t_raw - ta_raw).max(0.06);
    let s_sum = c_raw + f_raw + t_raw + ta_raw;

    let d = Dim {
        ov,
        y0,
        body_len,
        tl,
        al,
        hl,
        tw: s.get("thorax_width"),
        th: s.get("thorax_height"),
        aw: s.get("abdomen_width"),
        ah: s.get("abdomen_height"),
        hw: s.get("head_width"),
        ll: s.get("leg_length"),
        lg: s.get("leg_girth"),
        clear: s.get("body_clearance"),
        s_coxa: c_raw / s_sum,
        s_femur: f_raw / s_sum,
        s_tibia: t_raw / s_sum,
        s_tarsus: ta_raw / s_sum,
        app_len: s.get("appendage_length"),
        body_plan: opt_str(s, "body_plan", &["insect", "arachnid", "crab"], "insect"),
        leg_pairs: opt_str(s, "leg_pairs", &["three", "four"], "three"),
        head_feature: opt_str(s, "head_feature", &["antennae", "horn", "pedipalps", "claws"], "antennae"),
    };
    let lm = compute_landmarks(&d);

    let mut bp = BodyPlanBuilder::new(&s.kind).subdiv(1);
    bp.scale("overall", d.ov);
    bp.ground_y(d.y0);

    add_bones(&mut bp, &d, &lm);
    add_trunk(&mut bp, &d, &lm);
    add_legs(&mut bp, &d, &lm);
    add_head_features(&mut bp, &d, &lm);
    add_eyes(&mut bp, &d, &lm);

    w.body_plan(&bp, "coat", &["coat", "underside", "eye", "claw"])?;
    write_clips(w, &d, &lm)?;

    w.fact("body_length_built", d.body_len, "m");
    w.fact("leg_length_built", lm.mean_leg_len, "m");
    w.fact("body_clearance_built", d.clear, "m");
    w.fact("leg_count", (lm.legs.len() * 2) as f64, "count");
    Ok(())
}

fn add_bones(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    // Root at exact origin (`expand_rig` keeps `dy = 0.0` for bone 0).
    bp.bone("root", None, pt(d, [0.0, 0.0, 0.0]), pt(d, [0.0, 0.14 * d.body_len, 0.0]), false, "body");
    bp.bone(
        lm.core_bone,
        Some("root"),
        pt(d, [0.0, lm.y_core, lm.z_core_mid]),
        pt(d, [0.0, lm.y_core, lm.z_head_base]),
        false,
        "body",
    );
    bp.bone(
        "abdomen",
        Some(lm.core_bone),
        pt(d, [0.0, lm.y_core, lm.z_abd_front]),
        pt(d, [0.0, lm.y_abd, lm.z_abd_back]),
        false,
        "body",
    );
    bp.bone(
        "head",
        Some(lm.core_bone),
        pt(d, [0.0, lm.y_head, lm.z_head_base]),
        pt(d, [0.0, lm.y_head, lm.z_head_tip]),
        false,
        "body",
    );

    // Anterior feature bones (all disjoint from `coxa*`/`femur*`/`tibia*`/`tarsus*`).
    match d.head_feature {
        "antennae" => {
            let r22 = &lm.rows[22];
            let a0 = trunk_surface(r22, 2.0);
            let a1 = [a0[0] + 0.55 * d.app_len, a0[1] + 0.42 * d.app_len, a0[2] + 0.65 * d.app_len];
            bp.bone("antenna_l", Some("head"), pt(d, a0), pt(d, a1), true, "body");
            let m0 = trunk_surface(r22, 6.0);
            let m1 = [m0[0] * 0.45, m0[1] - 0.10 * d.hl, lm.z_head_tip + 0.48 * d.hl];
            bp.bone("mandible_l", Some("head"), pt(d, m0), pt(d, m1), true, "body");
        }
        "horn" => {
            let h0 = [0.0, lm.rows[25].yc + 0.20 * lm.rows[25].ry_up, lm.z_head_tip];
            let h1 = [0.0, h0[1] + 0.68 * d.app_len, h0[2] + 0.72 * d.app_len];
            bp.bone("horn", Some("head"), pt(d, h0), pt(d, h1), false, "body");
            let r22 = &lm.rows[22];
            let a0 = trunk_surface(r22, 2.0);
            let a1 = [a0[0] + 0.24 * d.app_len, a0[1] + 0.14 * d.app_len, a0[2] + 0.26 * d.app_len];
            bp.bone("antenna_l", Some("head"), pt(d, a0), pt(d, a1), true, "body");
            let m0 = trunk_surface(r22, 6.0);
            let m1 = [m0[0] * 0.55, m0[1] - 0.06 * d.hl, lm.z_head_tip + 0.30 * d.hl];
            bp.bone("mandible_l", Some("head"), pt(d, m0), pt(d, m1), true, "body");
        }
        "pedipalps" => {
            let r20 = &lm.rows[20];
            let p0 = trunk_surface(r20, 5.0);
            let p1 = [p0[0] + 0.32 * d.app_len, (p0[1] - 0.18 * d.app_len).max(d.y0 + 0.25 * d.clear), lm.z_head_tip + 0.78 * d.app_len];
            bp.bone("pedipalp_l", Some("head"), pt(d, p0), pt(d, p1), true, "body");
            let r22 = &lm.rows[22];
            let c0 = trunk_surface(r22, 6.0);
            let c1 = [c0[0] * 0.65, (c0[1] - 0.45 * d.hl).max(d.y0 + 0.22 * d.clear), lm.z_head_tip + 0.24 * d.hl];
            bp.bone("chelicera_l", Some("head"), pt(d, c0), pt(d, c1), true, "body");
        }
        "claws" => {
            let r18 = &lm.rows[18];
            let c0 = trunk_surface(r18, 4.0);
            let elbow = [c0[0] + 0.30 * d.app_len, c0[1] + 0.06 * d.th, c0[2] + 0.46 * d.app_len];
            let tip = [0.42 * d.hw, (c0[1] + 0.02 * d.th).max(d.y0 + 0.55 * d.clear), lm.z_head_tip + 0.68 * d.app_len];
            bp.bone("cheliped_l", Some(lm.core_bone), pt(d, c0), pt(d, elbow), true, "body");
            bp.bone("claw_l", Some("cheliped_l"), pt(d, elbow), pt(d, tip), true, "body");
            let r22 = &lm.rows[22];
            let e0 = trunk_surface(r22, 2.0);
            let e1 = [e0[0] + 0.04 * d.hw, e0[1] + 0.36 * d.th, e0[2] + 0.08 * d.hl];
            bp.bone("eyestalk_l", Some("head"), pt(d, e0), pt(d, e1), true, "body");
        }
        _ => {}
    }

    // 6 or 8 walking legs (`coxa_k_l` -> `femur_k_l` -> `tibia_k_l` -> `tarsus_k_l`, mirrored `_r`).
    for leg in &lm.legs {
        let k = leg.pair;
        let coxa = format!("coxa_{k}_l");
        let femur = format!("femur_{k}_l");
        let tibia = format!("tibia_{k}_l");
        let tarsus = format!("tarsus_{k}_l");
        bp.bone(&coxa, Some(lm.core_bone), pt(d, leg.joints[0]), pt(d, leg.joints[1]), true, "body");
        bp.bone(&femur, Some(&coxa), pt(d, leg.joints[1]), pt(d, leg.joints[2]), true, "body");
        bp.bone(&tibia, Some(&femur), pt(d, leg.joints[2]), pt(d, leg.joints[3]), true, "body");
        bp.bone(&tarsus, Some(&tibia), pt(d, leg.joints[3]), pt(d, leg.joints[4]), true, "body");
    }
}

fn add_trunk(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    for row in &lm.rows {
        let mut wts: Vec<(&str, f64)> = Vec::with_capacity(3);
        if row.w_abd > 0.0 {
            wts.push(("abdomen", row.w_abd));
        }
        if row.w_core > 0.0 {
            wts.push((lm.core_bone, row.w_core));
        }
        if row.w_head > 0.0 {
            wts.push(("head", row.w_head));
        }
        bp.trunk(
            pt(d, [0.0, row.yc, row.z]),
            sc(d, row.rx),
            sc(d, row.ry_up),
            sc(d, row.ry_dn),
            row.sq,
            "coat",
            "underside",
            &wts,
            "body",
        );
    }
}

fn add_legs(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let min_r = (0.0005 * d.ov).max(0.08 * d.lg);
    for leg in &lm.legs {
        let k = leg.pair;
        let coxa = format!("coxa_{k}_l");
        let femur = format!("femur_{k}_l");
        let tibia = format!("tibia_{k}_l");
        let tarsus = format!("tarsus_{k}_l");
        let [p0, p1, p2, p3, p4] = leg.joints;

        // `1x2` ventrolateral patch (`p_len = 6`, zero-bulge pure flat bottom cap!).
        let mut br = BranchBuilder::patch(
            &format!("leg_{k}_l"),
            true,
            leg.row_start,
            4,
            1,
            2,
            "body",
            "coat",
        );

        let r_coxa = (0.50 * d.lg).max(min_r);
        let r_fem_mid = (0.60 * d.lg).max(min_r);
        let r_knee = (0.42 * d.lg).max(min_r);
        let r_tib_mid = (0.34 * d.lg).max(min_r);
        let r_ankle = (0.26 * d.lg).max(min_r);
        let r_tar_mid = (0.20 * d.lg).max(min_r);
        let r_pretip = (0.16 * d.lg).max(min_r * 0.85);
        let r_tip = (0.12 * d.lg).max(min_r * 0.70);

        let s0 = lerp3(p0, p1, 0.55);
        br.station(pt(d, s0), sc(d, r_coxa), sc(d, r_coxa), None, &[(lm.core_bone, 0.35), (&coxa, 0.65)]);
        br.station(pt(d, p1), sc(d, r_coxa * 0.92), sc(d, r_coxa * 0.92), None, &[(&coxa, 0.55), (&femur, 0.45)]);
        br.station(pt(d, lerp3(p1, p2, 0.50)), sc(d, r_fem_mid), sc(d, r_fem_mid * 1.10), None, &[(&femur, 1.0)]);
        br.station(pt(d, p2), sc(d, r_knee), sc(d, r_knee), None, &[(&femur, 0.50), (&tibia, 0.50)]);
        br.station(pt(d, lerp3(p2, p3, 0.52)), sc(d, r_tib_mid), sc(d, r_tib_mid), None, &[(&tibia, 1.0)]);
        br.station(pt(d, p3), sc(d, r_ankle), sc(d, r_ankle), Some("claw"), &[(&tibia, 0.50), (&tarsus, 0.50)]);

        // Upper tarsus + two strictly vertical distal rings directly above `p4` so the terminal
        // `p_len = 6` flat cap lies at exact `y = y0` (`low == 0.000000 m` across every seed).
        let h_pre = (0.045 * leg.total_len).min(0.32 * (p3[1] - d.y0)).max(0.0008 * d.ov);
        let mid_tar = lerp3(p3, p4, 0.62);
        let mid_tar_y = mid_tar[1].max(d.y0 + 1.65 * h_pre);
        br.station(pt(d, [mid_tar[0], mid_tar_y, mid_tar[2]]), sc(d, r_tar_mid), sc(d, r_tar_mid), Some("claw"), &[(&tarsus, 1.0)]);
        br.station(pt(d, [p4[0], d.y0 + h_pre, p4[2]]), sc(d, r_pretip), sc(d, r_pretip), Some("claw"), &[(&tarsus, 1.0)]);
        br.station(pt(d, [p4[0], d.y0, p4[2]]), sc(d, r_tip), sc(d, r_tip), Some("claw"), &[(&tarsus, 1.0)]);

        bp.branch(br);
    }
}

fn add_head_features(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let min_r = (0.0005 * d.ov).max(0.08 * d.lg);
    match d.head_feature {
        "antennae" => {
            // Long elbowed ant antennae (scape sweeping up+out, funiculus bending forward+out).
            let r22 = &lm.rows[22];
            let base = trunk_surface(r22, 2.0);
            let mut ant = BranchBuilder::patch("antenna_l", true, 22, 1, 1, 2, "body", "coat");
            let ra = (0.28 * d.lg).max(min_r);
            let p1 = [base[0] + 0.16 * d.app_len, base[1] + 0.18 * d.app_len, base[2] + 0.16 * d.app_len];
            let elbow = [base[0] + 0.36 * d.app_len, base[1] + 0.40 * d.app_len, base[2] + 0.34 * d.app_len];
            let mid = [base[0] + 0.50 * d.app_len, base[1] + 0.36 * d.app_len, base[2] + 0.66 * d.app_len];
            let tip = [base[0] + 0.58 * d.app_len, base[1] + 0.24 * d.app_len, base[2] + 0.92 * d.app_len];
            ant.station(pt(d, p1), sc(d, ra), sc(d, ra), None, &[("head", 0.35), ("antenna_l", 0.65)]);
            ant.station(pt(d, elbow), sc(d, ra * 0.85), sc(d, ra * 0.85), None, &[("antenna_l", 1.0)]);
            ant.station(pt(d, mid), sc(d, ra * 0.72), sc(d, ra * 0.72), None, &[("antenna_l", 1.0)]);
            ant.station(pt(d, tip), sc(d, ra * 0.52), sc(d, ra * 0.52), Some("claw"), &[("antenna_l", 1.0)]);
            bp.branch(ant);

            // Curved pinching mandibles below the antennae (`cols 5..7`, disjoint from `1..3`).
            let mb = trunk_surface(r22, 6.0);
            let mut mand = BranchBuilder::patch("mandible_l", true, 22, 5, 1, 2, "body", "claw");
            let rm = (0.36 * d.lg).max(min_r);
            let m1 = [mb[0] + 0.14 * d.hw, mb[1] - 0.04 * d.hl, mb[2] + 0.20 * d.hl];
            let m2 = [mb[0] + 0.10 * d.hw, (mb[1] - 0.08 * d.hl).max(d.y0 + 0.45 * d.clear), lm.z_head_tip + 0.26 * d.hl];
            let m3 = [(0.16 * d.hw).max(rm * 1.4), (mb[1] - 0.10 * d.hl).max(d.y0 + 0.45 * d.clear), lm.z_head_tip + 0.46 * d.hl];
            mand.station(pt(d, m1), sc(d, rm), sc(d, rm * 0.85), Some("claw"), &[("head", 0.35), ("mandible_l", 0.65)]);
            mand.station(pt(d, m2), sc(d, rm * 0.85), sc(d, rm * 0.70), Some("claw"), &[("mandible_l", 1.0)]);
            mand.station(pt(d, m3), sc(d, rm * 0.48), sc(d, rm * 0.40), Some("claw"), &[("mandible_l", 1.0)]);
            bp.branch(mand);
        }
        "horn" => {
            // Central curved rhinoceros beetle cephalic horn sweeping forward and proudly upward!
            let r25 = &lm.rows[25];
            let h0 = [0.0, r25.yc + 0.10 * r25.ry_up, lm.z_head_tip];
            let mut horn = BranchBuilder::end("horn", true, "body", "claw");
            let rh = (0.22 * d.hw).max(min_r * 1.4);
            let p1 = [0.0, h0[1] + 0.08 * d.app_len, h0[2] + 0.26 * d.app_len];
            let p2 = [0.0, h0[1] + 0.28 * d.app_len, h0[2] + 0.56 * d.app_len];
            let p3 = [0.0, h0[1] + 0.58 * d.app_len, h0[2] + 0.74 * d.app_len];
            let p4 = [0.0, h0[1] + 0.84 * d.app_len, h0[2] + 0.68 * d.app_len];
            horn.station(pt(d, p1), sc(d, rh), sc(d, rh * 0.92), Some("claw"), &[("head", 0.35), ("horn", 0.65)]);
            horn.station(pt(d, p2), sc(d, rh * 0.76), sc(d, rh * 0.80), Some("claw"), &[("horn", 1.0)]);
            horn.station(pt(d, p3), sc(d, rh * 0.50), sc(d, rh * 0.54), Some("claw"), &[("horn", 1.0)]);
            horn.station(pt(d, p4), sc(d, rh * 0.26), sc(d, rh * 0.26), Some("claw"), &[("horn", 1.0)]);
            bp.branch(horn);

            // Short clubbed beetle antennae + stout lateral mandibles.
            let r22 = &lm.rows[22];
            let ab = trunk_surface(r22, 2.0);
            let mut ant = BranchBuilder::patch("antenna_l", true, 22, 1, 1, 2, "body", "coat");
            let ra = (0.24 * d.lg).max(min_r);
            ant.station(pt(d, [ab[0] + 0.12 * d.app_len, ab[1] + 0.08 * d.app_len, ab[2] + 0.10 * d.app_len]), sc(d, ra), sc(d, ra), None, &[("head", 0.40), ("antenna_l", 0.60)]);
            ant.station(pt(d, [ab[0] + 0.26 * d.app_len, ab[1] + 0.14 * d.app_len, ab[2] + 0.24 * d.app_len]), sc(d, ra * 1.15), sc(d, ra * 0.90), Some("claw"), &[("antenna_l", 1.0)]);
            bp.branch(ant);

            let mb = trunk_surface(r22, 6.0);
            let mut mand = BranchBuilder::patch("mandible_l", true, 22, 5, 1, 2, "body", "claw");
            let rm = (0.34 * d.lg).max(min_r);
            mand.station(pt(d, [mb[0] + 0.10 * d.hw, mb[1] - 0.04 * d.hl, mb[2] + 0.16 * d.hl]), sc(d, rm), sc(d, rm * 0.85), Some("claw"), &[("head", 0.40), ("mandible_l", 0.60)]);
            mand.station(pt(d, [(0.24 * d.hw).max(rm * 1.5), (mb[1] - 0.06 * d.hl).max(d.y0 + 0.40 * d.clear), lm.z_head_tip + 0.26 * d.hl]), sc(d, rm * 0.55), sc(d, rm * 0.48), Some("claw"), &[("mandible_l", 1.0)]);
            bp.branch(mand);
        }
        "pedipalps" => {
            // Tactile arachnid pedipalps curving forward and dipping gently clear of the floor.
            let r20 = &lm.rows[20];
            let pb = trunk_surface(r20, 5.0);
            let mut palp = BranchBuilder::patch("pedipalp_l", true, 20, 4, 1, 2, "body", "coat");
            let rp = (0.44 * d.lg).max(min_r);
            let floor_p = d.y0 + 0.34 * d.clear;
            let p1 = [pb[0] + 0.18 * d.app_len, pb[1] + 0.10 * d.app_len, pb[2] + 0.26 * d.app_len];
            let p2 = [pb[0] + 0.30 * d.app_len, (pb[1] + 0.06 * d.app_len).max(floor_p), lm.z_head_tip + 0.46 * d.app_len];
            let p3 = [pb[0] + 0.22 * d.app_len, (pb[1] - 0.16 * d.app_len).max(floor_p), lm.z_head_tip + 0.78 * d.app_len];
            palp.station(pt(d, p1), sc(d, rp), sc(d, rp), None, &[("head", 0.35), ("pedipalp_l", 0.65)]);
            palp.station(pt(d, p2), sc(d, rp * 0.90), sc(d, rp * 0.90), None, &[("pedipalp_l", 1.0)]);
            palp.station(pt(d, p3), sc(d, rp * 0.68), sc(d, rp * 0.68), Some("claw"), &[("pedipalp_l", 1.0)]);
            bp.branch(palp);

            // Twin downward-curving front chelicerae / fangs.
            let r22 = &lm.rows[22];
            let cb = trunk_surface(r22, 6.0);
            let mut chel = BranchBuilder::patch("chelicera_l", true, 22, 5, 1, 2, "body", "claw");
            let rc = (0.42 * d.lg).max(min_r);
            let floor_c = d.y0 + 0.30 * d.clear;
            let c1 = [cb[0] + 0.06 * d.hw, (cb[1] - 0.12 * d.hl).max(floor_c), lm.z_head_tip + 0.14 * d.hl];
            let c2 = [(0.18 * d.hw).max(rc * 1.4), (cb[1] - 0.38 * d.hl).max(floor_c), lm.z_head_tip + 0.20 * d.hl];
            chel.station(pt(d, c1), sc(d, rc), sc(d, rc), Some("claw"), &[("head", 0.35), ("chelicera_l", 0.65)]);
            chel.station(pt(d, c2), sc(d, rc * 0.54), sc(d, rc * 0.54), Some("claw"), &[("chelicera_l", 1.0)]);
            bp.branch(chel);
        }
        "claws" => {
            // Massive curved crab front chelipeds (merus arm -> elbow -> broad crushing pincer hand).
            let r18 = &lm.rows[18];
            let cb = trunk_surface(r18, 4.0);
            let mut claw = BranchBuilder::patch("cheliped_l", true, 18, 3, 1, 2, "body", "coat");
            let r_arm = (0.78 * d.lg).max(min_r);
            let r_palm = (1.50 * d.lg).max(min_r * 2.0);
            let floor_cl = d.y0 + 0.45 * d.clear;
            let p1 = [cb[0] + 0.14 * d.app_len, (cb[1] + 0.04 * d.th).max(floor_cl), cb[2] + 0.22 * d.app_len];
            let elbow = [cb[0] + 0.30 * d.app_len, (cb[1] + 0.06 * d.th).max(floor_cl), cb[2] + 0.46 * d.app_len];
            let palm = [(0.68 * d.hw).max(r_palm * 1.35), (cb[1] + 0.08 * d.th).max(floor_cl), lm.z_head_tip + 0.46 * d.app_len];
            let pincer = [(0.36 * d.hw).max(r_arm * 1.40), (cb[1] + 0.02 * d.th).max(floor_cl), lm.z_head_tip + 0.68 * d.app_len];
            claw.station(pt(d, p1), sc(d, r_arm), sc(d, r_arm * 0.90), None, &[(lm.core_bone, 0.35), ("cheliped_l", 0.65)]);
            claw.station(pt(d, elbow), sc(d, r_arm * 1.08), sc(d, r_arm * 0.96), Some("claw"), &[("cheliped_l", 0.50), ("claw_l", 0.50)]);
            claw.station(pt(d, palm), sc(d, r_palm), sc(d, r_palm * 0.74), Some("claw"), &[("claw_l", 1.0)]);
            claw.station(pt(d, pincer), sc(d, r_arm * 0.68), sc(d, r_arm * 0.56), Some("claw"), &[("claw_l", 1.0)]);
            bp.branch(claw);

            // Twin upright crab eyestalks rising from the frontal orbital rim.
            let r22 = &lm.rows[22];
            let eb = trunk_surface(r22, 2.0);
            let mut stalk = BranchBuilder::patch("eyestalk_l", true, 22, 1, 1, 2, "body", "coat");
            let rs = (0.30 * d.lg).max(min_r);
            let e1 = [eb[0] + 0.02 * d.hw, eb[1] + 0.18 * d.th, eb[2] + 0.04 * d.hl];
            let e2 = [eb[0] + 0.04 * d.hw, eb[1] + 0.36 * d.th, eb[2] + 0.08 * d.hl];
            stalk.station(pt(d, e1), sc(d, rs), sc(d, rs), None, &[("head", 0.40), ("eyestalk_l", 0.60)]);
            stalk.station(pt(d, e2), sc(d, rs * 0.85), sc(d, rs * 0.85), None, &[("eyestalk_l", 1.0)]);
            bp.branch(stalk);
        }
        _ => {}
    }
}

fn add_eyes(bp: &mut BodyPlanBuilder, d: &Dim, lm: &Landmarks) {
    let r22 = &lm.rows[22];
    match d.head_feature {
        "claws" => {
            // Glossy dark eye bulbs perched atop the twin upright crab eyestalks.
            let eb = trunk_surface(r22, 2.0);
            let pos = [eb[0] + 0.04 * d.hw, eb[1] + 0.40 * d.th, eb[2] + 0.09 * d.hl];
            let er = (0.38 * d.lg).max(0.002 * d.ov);
            bp.solid_sphere("eye_l", "eyestalk_l", pt(d, pos), sc(d, er), [0.15, 0.15, 0.98], true, "body", "eye");
        }
        "pedipalps" => {
            // Four forward-facing glossy dark spider ocelli (2 anterior median + 2 anterior lateral).
            let r24 = &lm.rows[24];
            let er_med = (0.14 * d.hw).max(0.002 * d.ov);
            let er_lat = (0.10 * d.hw).max(0.0016 * d.ov);
            let pm = [0.22 * r24.rx, r24.yc + 0.48 * r24.ry_up, r24.z + 0.18 * d.hl];
            let pl = [0.68 * r24.rx, r24.yc + 0.34 * r24.ry_up, r24.z + 0.06 * d.hl];
            bp.solid_sphere("eye_med_l", "head", pt(d, pm), sc(d, er_med), [0.12, 0.10, 0.99], true, "body", "eye");
            bp.solid_sphere("eye_lat_l", "head", pt(d, pl), sc(d, er_lat), [0.42, 0.12, 0.90], true, "body", "eye");
        }
        _ => {
            // Glossy dark lateral insect compound eyes on the sides of the head capsule.
            let er = (0.20 * d.hw).max(0.0025 * d.ov);
            let pos = [0.84 * r22.rx, r22.yc + 0.28 * r22.ry_up, r22.z + 0.08 * d.hl];
            bp.solid_sphere("eye_l", "head", pt(d, pos), sc(d, er), [0.68, 0.12, 0.72], true, "body", "eye");
        }
    }
}

fn appendage_wobble(d: &Dim, deg_scale: f64) -> Vec<Json> {
    let mut wob = vec![Json::obj([
        ("bone", Json::from("abdomen")),
        ("axis", Json::from("x")),
        ("deg", Json::from(round(2.5 * deg_scale, Unit::Degree))),
        ("cycles", Json::from(1.0)),
        ("phase", Json::from(0.15)),
    ])];
    match d.head_feature {
        "antennae" => {
            wob.push(Json::obj([("bone", Json::from("antenna_l")), ("axis", Json::from("x")), ("deg", Json::from(round(10.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]));
            wob.push(Json::obj([("bone", Json::from("antenna_r")), ("axis", Json::from("x")), ("deg", Json::from(round(10.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.35))]));
        }
        "horn" => {
            wob.push(Json::obj([("bone", Json::from("antenna_l")), ("axis", Json::from("y")), ("deg", Json::from(round(7.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]));
            wob.push(Json::obj([("bone", Json::from("antenna_r")), ("axis", Json::from("y")), ("deg", Json::from(round(7.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.40))]));
        }
        "pedipalps" => {
            wob.push(Json::obj([("bone", Json::from("pedipalp_l")), ("axis", Json::from("x")), ("deg", Json::from(round(8.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]));
            wob.push(Json::obj([("bone", Json::from("pedipalp_r")), ("axis", Json::from("x")), ("deg", Json::from(round(8.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.50))]));
        }
        "claws" => {
            wob.push(Json::obj([("bone", Json::from("cheliped_l")), ("axis", Json::from("y")), ("deg", Json::from(round(5.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]));
            wob.push(Json::obj([("bone", Json::from("cheliped_r")), ("axis", Json::from("y")), ("deg", Json::from(round(5.0 * deg_scale, Unit::Degree))), ("cycles", Json::from(1.0)), ("phase", Json::from(0.50))]));
        }
        _ => {}
    }
    wob
}

fn write_clips(w: &mut Writing, d: &Dim, lm: &Landmarks) -> Result<(), Error> {
    let leg_ref = lm.mean_leg_len.max(0.05);
    let default_walk = if d.leg_pairs == "four" { "spider" } else { "tripod" };

    for name in ["walk", "crawl"] {
        let Some(m) = w.motion(name) else { continue };
        let is_crawl = name == "crawl";
        let raw_pat = m.pattern.as_deref().unwrap_or(if is_crawl { "wave" } else { default_walk });
        // Keep pattern compatible with leg count if a caller overrides options on an existing kind.
        let pat = match (d.leg_pairs, raw_pat) {
            ("four", "tripod" | "tetrapod") => if is_crawl { "wave" } else { "spider" },
            ("three", "spider") => "tripod",
            (_, p) => p,
        };
        let info = gaits::pattern(pat).ok_or_else(|| {
            Error::new("unknown_name", format!("motion.{name}.pattern"), format!("no pattern '{pat}'"))
        })?;
        let fr = m.froude.unwrap_or(if is_crawl { 0.14 } else { 0.30 });

        // Stride inside the pattern's `[0.15, 2.50]` leg-length band and comfortably inside
        // 4-segment radial reach; duration >= 0.45 s (walk) / 0.78 s (crawl) so 60 Hz sampling
        // resolves every leg's contact interval cleanly for `footfalls` and `foot_sliding`.
        let stride_k = if is_crawl { 0.44 } else { 0.56 };
        let stride = round(
            (stride_k * lm.mean_leg_len).clamp(0.22 * leg_ref, 0.68 * lm.mean_leg_len),
            Unit::Metre,
        )
        .max(0.012);
        let speed = (0.38 * (fr * gaits::G * lm.mean_leg_len).sqrt()).clamp(0.04, 2.5);
        let min_dur = if is_crawl { 0.78 } else { 0.46 };
        let dur = round((stride / speed).clamp(min_dur, 2.60), Unit::Ratio);
        // Lift clears `MotionRules::contact_m` (2.5 cm) whenever leg reach permits, and always
        // stays far above `gait_checks`'s 4 mm minimum lift span while staying well inside reach.
        let lift = round(
            (0.32 * lm.mean_leg_len).max(0.026_f64.min(0.45 * lm.mean_leg_len)).max(0.009),
            Unit::Metre,
        );
        let bounce = round((0.010 * d.clear).min(0.012), Unit::Metre);
        let sway = round((0.008 * d.clear).min(0.010), Unit::Metre);

        w.clip(Json::obj([
            ("name", Json::from(name)),
            ("kind", Json::from("gait")),
            ("body", Json::from("auto")),
            ("pattern", Json::from(pat)),
            ("stride", Json::from(stride)),
            ("duration", Json::from(dur)),
            ("lift", Json::from(lift)),
            ("bounce", Json::from(bounce)),
            ("sway", Json::from(sway)),
            ("wobble", Json::Arr(appendage_wobble(d, 1.0))),
            (
                "note",
                Json::from(format!(
                    "{pat} ({} legs) at Froude {fr:.2}: stride {stride:.3} m over {dur:.2} s for mean leg {:.3} m. Phases: {}",
                    lm.legs.len() * 2,
                    lm.mean_leg_len,
                    info.source
                )),
            ),
        ]));
    }

    if w.motion("idle").is_some() {
        w.clip(Json::obj([
            ("name", Json::from("idle")),
            ("kind", Json::from("idle")),
            ("body", Json::from("auto")),
            ("duration", Json::from(2.4)),
            ("bounce", Json::from(round((0.012 * d.clear).min(0.012), Unit::Metre))),
            ("sway", Json::from(round((0.008 * d.clear).min(0.010), Unit::Metre))),
            ("wobble", Json::Arr(appendage_wobble(d, 0.85))),
        ]));
    }

    let rot = |x: f64, y: f64, z: f64| Json::obj([("rot", Json::arr([Json::from(x), Json::from(y), Json::from(z)]))]);

    if w.motion("attack").is_some() {
        let dur = round((0.52 + 0.14 * d.body_len.sqrt()).clamp(0.52, 0.95), Unit::Ratio);
        let (windup, strike) = match d.head_feature {
            "horn" => (
                Json::obj([("head", rot(16.0, 0.0, 0.0)), ("horn", rot(8.0, 0.0, 0.0))]),
                Json::obj([("head", rot(-22.0, 0.0, 0.0)), ("horn", rot(-14.0, 0.0, 0.0))]),
            ),
            "pedipalps" => (
                Json::obj([
                    ("head", rot(-10.0, 0.0, 0.0)),
                    ("pedipalp_l", rot(-26.0, 10.0, 0.0)),
                    ("pedipalp_r", rot(-26.0, -10.0, 0.0)),
                    ("chelicera_l", rot(-20.0, 0.0, 0.0)),
                    ("chelicera_r", rot(-20.0, 0.0, 0.0)),
                ]),
                Json::obj([
                    ("head", rot(10.0, 0.0, 0.0)),
                    ("pedipalp_l", rot(14.0, -6.0, 0.0)),
                    ("pedipalp_r", rot(14.0, 6.0, 0.0)),
                    ("chelicera_l", rot(16.0, 0.0, 0.0)),
                    ("chelicera_r", rot(16.0, 0.0, 0.0)),
                ]),
            ),
            "claws" => (
                Json::obj([
                    ("cheliped_l", rot(-14.0, 20.0, 0.0)),
                    ("cheliped_r", rot(-14.0, -20.0, 0.0)),
                    ("claw_l", rot(0.0, 16.0, 0.0)),
                    ("claw_r", rot(0.0, -16.0, 0.0)),
                ]),
                Json::obj([
                    ("cheliped_l", rot(8.0, -22.0, 0.0)),
                    ("cheliped_r", rot(8.0, 22.0, 0.0)),
                    ("claw_l", rot(0.0, -20.0, 0.0)),
                    ("claw_r", rot(0.0, 20.0, 0.0)),
                ]),
            ),
            _ => (
                Json::obj([
                    ("head", rot(-10.0, 0.0, 0.0)),
                    ("mandible_l", rot(0.0, 26.0, 0.0)),
                    ("mandible_r", rot(0.0, -26.0, 0.0)),
                    ("antenna_l", rot(-16.0, 0.0, 0.0)),
                    ("antenna_r", rot(-16.0, 0.0, 0.0)),
                ]),
                Json::obj([
                    ("head", rot(12.0, 0.0, 0.0)),
                    ("mandible_l", rot(0.0, -12.0, 0.0)),
                    ("mandible_r", rot(0.0, 12.0, 0.0)),
                    ("antenna_l", rot(10.0, 0.0, 0.0)),
                    ("antenna_r", rot(10.0, 0.0, 0.0)),
                ]),
            ),
        };
        w.clip(Json::obj([
            ("name", Json::from("attack")),
            ("kind", Json::from("swing")),
            ("body", Json::from("auto")),
            ("duration", Json::from(dur)),
            ("windup", Json::from(0.30)),
            ("strike", Json::from(0.16)),
            ("hold", Json::from(0.10)),
            ("windup_pose", windup),
            ("strike_pose", strike),
            ("event", Json::from("hit")),
        ]));
    }

    if w.motion("hit").is_some() {
        w.clip(Json::obj([
            ("name", Json::from("hit")),
            ("kind", Json::from("recoil")),
            ("body", Json::from("auto")),
            ("duration", Json::from(0.45)),
            ("attack", Json::from(0.06)),
            ("frequency", Json::from(3.0)),
            ("damping", Json::from(0.42)),
            (
                "pose",
                Json::obj([
                    ("head", rot(-12.0, 8.0, 0.0)),
                    ("abdomen", rot(8.0, -6.0, 0.0)),
                ]),
            ),
            ("event", Json::from("hit_react")),
        ]));
    }

    if w.motion("death").is_some() {
        // Curled-leg collapse: dropping the thorax/carapace toward `y = 0` while `planted`
        // drives the 4-segment IK folds every femur sharply up and every tibia/tarsus inward
        // before settling into a slight sideways slump whose exact `lie` keeps the resting tips
        // on `y = 0` (neither penetrating > 3 cm nor floating > 2.5 cm at any size).
        let dur = round((0.82 + 0.18 * d.body_len.sqrt()).clamp(0.82, 1.30), Unit::Ratio);
        let drop = round(0.62 * d.clear, Unit::Metre);
        let fall_deg = 14.0;
        let sin_f = 0.2419219; // sin(14 deg)
        let lie = round((lm.leg_x_max * sin_f).max(0.0), Unit::Metre);
        w.clip(Json::obj([
            ("name", Json::from("death")),
            ("kind", Json::from("collapse")),
            ("body", Json::from("auto")),
            ("duration", Json::from(dur)),
            ("style", Json::from("topple")),
            ("direction", Json::from("right")),
            ("fall", Json::from(fall_deg)),
            ("curl", Json::from(20.0)),
            ("drop", Json::from(drop)),
            ("lie", Json::from(lie)),
        ]));
    }

    Ok(())
}
