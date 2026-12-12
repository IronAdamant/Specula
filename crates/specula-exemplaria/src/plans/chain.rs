//! `chain`: elongated limbless and finned vertebrates — snakes, eels, fusiform fish and sharks
//! (docs/design/EXEMPLARIA.md, Stage C; research C5, R7-2E, R7-00 DS3).
//!
//! Geometry is emitted through [`BodyPlanBuilder`] (`"op": "body_plan"` + `"rig": {"body_plan": ...}`):
//! a single watertight mirrored or unmirrored trunk skinned analytically to a 10–14 bone spine
//! chain (`seg_0`..`seg_{N-1}`), `head`, `jaw`, paired eye spheres, openable mouth crease,
//! plus optional mirrored pectoral fins (`Attach::Patch`), caudal fin (`Attach::End`), and closed
//! hydrofoil-lofted midline dorsal fins rigidly bound to the underlying spine segment.
//!
//! Coordinate convention: `+Z` forward (snout), `+Y` up, `+X` left. Spine bones run anterior to
//! posterior (`seg_0` behind the head → `seg_{N-1}` at the tail/peduncle) so travelling waves in
//! the `undulate` generator propagate head-to-tail cleanly without stretching.

use specula_core::{dmath, Json};

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, ratio, v3, BodyPlanBuilder, BranchBuilder, Writing};

pub struct Chain;

/// The plan.
pub static PLAN: Chain = Chain;

static SIZE: SizeDef = SizeDef {
    name: "body_length",
    unit: Unit::Metre,
    mean: 1.0,
    sd: 0.08,
    range: [0.05, 30.0],
    about: "total length from snout tip to tail tip",
};

static NUMBERS: [NumberDef; 10] = [
    NumberDef { name: "head_length", unit: Unit::Metre, share: 0.16, exponent: 1.0, traits: &[], range: [0.004, 8.0], about: "snout tip to back of skull" },
    NumberDef { name: "head_width", unit: Unit::Metre, share: 0.08, exponent: 1.0, traits: &[("build", 0.5)], range: [0.003, 6.0], about: "widest lateral breadth of the head" },
    NumberDef { name: "body_depth", unit: Unit::Metre, share: 0.14, exponent: 1.0, traits: &[("build", 1.0)], range: [0.004, 8.0], about: "deepest vertical height of the trunk" },
    NumberDef { name: "body_width", unit: Unit::Metre, share: 0.09, exponent: 1.0, traits: &[("build", 1.0)], range: [0.003, 6.0], about: "widest horizontal breadth of the trunk" },
    NumberDef { name: "tail_share", unit: Unit::Ratio, share: 0.24, exponent: 0.0, traits: &[("tail", 0.5)], range: [0.05, 0.65], about: "posterior tail share of total body length" },
    NumberDef { name: "fin_span", unit: Unit::Metre, share: 0.26, exponent: 1.0, traits: &[("fins", 1.0)], range: [0.002, 12.0], about: "pectoral fin tip-to-tip span (unused on snakes)" },
    NumberDef { name: "dorsal_height", unit: Unit::Metre, share: 0.10, exponent: 1.0, traits: &[("fins", 1.0)], range: [0.001, 5.0], about: "tallest midline dorsal fin height above the back" },
    NumberDef { name: "caudal_height", unit: Unit::Metre, share: 0.20, exponent: 1.0, traits: &[("fins", 1.0)], range: [0.002, 8.0], about: "vertical span of the caudal tail fin" },
    NumberDef { name: "wave_length", unit: Unit::Ratio, share: 0.90, exponent: 0.0, traits: &[], range: [0.20, 2.00], about: "locomotory body wavelength as a fraction of body length" },
    NumberDef { name: "wave_amplitude", unit: Unit::Ratio, share: 0.09, exponent: 0.0, traits: &[], range: [0.004, 0.30], about: "tail lateral half-amplitude as a fraction of body length" },
];

static TRAITS: [TraitDef; 3] = [
    TraitDef { name: "build", spread: 0.06, about: "trunk depth and breadth together" },
    TraitDef { name: "tail", spread: 0.04, about: "tail share" },
    TraitDef { name: "fins", spread: 0.06, about: "fin span and height together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "coat", hint: "#4a6448", about: "dorsal scales, skin, or back" },
    RoleDef { name: "underside", hint: "#c8c2a8", about: "ventral belly and pale lower flank" },
    RoleDef { name: "claw", hint: "#2c3438", about: "fin tips, dorsal spines, or dark markings" },
    RoleDef { name: "eye", hint: "#d4a830", about: "eyes" },
];

static OPTIONS: [OptionDef; 2] = [
    OptionDef { name: "body_form", values: &["snake", "eel", "trout", "shark"], default: "trout", about: "cross-section taper, head profile, and fin set" },
    OptionDef {
        name: "undulation",
        values: &[
            "anguilliform",
            "subcarangiform",
            "carangiform",
            "thunniform",
            "lateral_undulation",
            "concertina",
            "sidewinding",
            "rectilinear",
        ],
        default: "carangiform",
        about: "default travelling-wave locomotion mode",
    },
];

static MOTIONS: [MotionDef; 6] = [
    MotionDef {
        name: "swim",
        generator: "undulate",
        patterns: &[],
        presets: &["anguilliform", "subcarangiform", "carangiform", "thunniform"],
        froude: false,
        about: "swimming travelling wave along the spine and fins",
    },
    MotionDef {
        name: "slither",
        generator: "undulate",
        patterns: &[],
        presets: &["lateral_undulation", "concertina", "sidewinding", "rectilinear"],
        froude: false,
        about: "terrestrial snake ground gait along the spine",
    },
    MotionDef {
        name: "idle",
        generator: "undulate",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "gentle resting or hovering micro-undulation",
    },
    MotionDef {
        name: "attack",
        generator: "swing",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "anterior strike lunge with jaw opening",
    },
    MotionDef {
        name: "hit",
        generator: "recoil",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "sharp lateral flinch recoil",
    },
    MotionDef {
        name: "death",
        generator: "collapse",
        patterns: &[],
        presets: &[],
        froude: false,
        about: "sideways topple onto the flank",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyForm {
    Snake,
    Eel,
    Trout,
    Shark,
}

impl BodyForm {
    fn parse(s: &str) -> Self {
        match s {
            "snake" => Self::Snake,
            "eel" => Self::Eel,
            "shark" => Self::Shark,
            _ => Self::Trout,
        }
    }

    fn spine_count(self) -> usize {
        match self {
            Self::Snake => 14,
            Self::Eel => 14,
            Self::Trout => 10,
            Self::Shark => 12,
        }
    }

    fn has_pectorals(self) -> bool {
        !matches!(self, Self::Snake)
    }

    fn has_caudal(self) -> bool {
        matches!(self, Self::Trout | Self::Shark)
    }
}

/// Evaluates normalized trunk half-dimensions `(rx_frac, ry_up_frac, ry_dn_frac, square)` at
/// longitudinal parameter `u in [0, 1]` where `u = 0` is posterior end (tail or caudal peduncle)
/// and `u = 1` is snout tip.
fn profile_at(form: BodyForm, u: f64, head_frac: f64, head_w_ratio: f64, tail_share: f64) -> (f64, f64, f64, f64) {
    let snout_start = (1.0 - head_frac).clamp(0.60, 0.94);
    match form {
        BodyForm::Snake => {
            // Smooth muscular viper body: slender pointed tail, plump midbody, slight neck
            // constriction behind a wider triangular viperid head, flat ventral scale belly.
            if u >= snout_start {
                let h = (u - snout_start) / (1.0 - snout_start).max(1e-4);
                let tri = if h < 0.35 {
                    0.70 + 0.30 * (h / 0.35)
                } else {
                    let s = (h - 0.35) / 0.65;
                    1.0 - 0.72 * s * s
                };
                let w = head_w_ratio * tri;
                let up = 0.62 * (1.0 - 0.55 * h * h);
                let dn = 0.50 * (1.0 - 0.50 * h * h);
                (w.max(0.18), up.max(0.18), dn.max(0.16), 2.40)
            } else {
                let s = u / snout_start; // 0 = tail tip, 1 = neck behind head
                let tail_u = tail_share.clamp(0.08, 0.40);
                let girth = if s < tail_u {
                    0.12 + 0.72 * (s / tail_u).sqrt()
                } else if s < 0.85 {
                    let mid = (s - tail_u) / (0.85 - tail_u);
                    0.84 + 0.16 * dmath::sin_f64(core::f64::consts::PI * mid)
                } else {
                    // Slight neck narrowing just behind the triangular head.
                    let nk = (s - 0.85) / 0.15;
                    0.84 - 0.18 * nk
                };
                (girth, 0.95 * girth, 0.85 * girth, 2.70)
            }
        }
        BodyForm::Eel => {
            // Cylindrical anterior body transitioning into a laterally compressed ribbon tail.
            if u >= snout_start {
                let h = (u - snout_start) / (1.0 - snout_start).max(1e-4);
                let taper = (1.0 - 0.74 * h * h).max(0.18);
                (head_w_ratio * taper, 0.82 * taper, 0.72 * taper, 2.05)
            } else {
                let s = u / snout_start;
                let w = 0.16 + 0.84 * dmath::sin_f64(0.5 * core::f64::consts::PI * s).sqrt();
                // Tall continuous dorsal/ventral ribbon fin silhouette along posterior 60%.
                let ribbon_up = if s < 0.65 { 0.88 + 0.28 * (1.0 - s / 0.65) } else { 0.92 };
                let ribbon_dn = if s < 0.55 { 0.75 + 0.20 * (1.0 - s / 0.55) } else { 0.85 };
                let tip_fade = if s < 0.08 { (s / 0.08).max(0.22) } else { 1.0 };
                (w * tip_fade, ribbon_up * tip_fade, ribbon_dn * tip_fade, 1.95)
            }
        }
        BodyForm::Trout => {
            // Deep streamlined salmonid fusiform curve peaking near u = 0.58 (mid-anterior).
            let peak = 0.58;
            let env = if u < peak {
                let t = u / peak;
                0.22 + 0.78 * dmath::sin_f64(0.5 * core::f64::consts::PI * t)
            } else {
                let t = (u - peak) / (1.0 - peak);
                (0.16 + 0.84 * dmath::cos_f64(0.5 * core::f64::consts::PI * t)).max(0.14)
            };
            let w = if u >= snout_start {
                let h = (u - snout_start) / (1.0 - snout_start).max(1e-4);
                (head_w_ratio * (1.0 - 0.72 * h * h)).max(0.14)
            } else {
                (0.18 + 0.82 * env).max(0.14)
            };
            let up = 1.02 * env;
            let dn = 0.98 * env;
            (w, up, dn, 1.85)
        }
        BodyForm::Shark => {
            // Sleek torpedo body peaking near u = 0.62, tapering cleanly to narrow caudal peduncle
            // and pointed overhanging conical snout with flat underside.
            let peak = 0.62;
            let env = if u < peak {
                let t = u / peak;
                0.18 + 0.82 * dmath::sin_f64(0.5 * core::f64::consts::PI * t)
            } else {
                let t = (u - peak) / (1.0 - peak);
                (0.12 + 0.88 * dmath::cos_f64(0.5 * core::f64::consts::PI * t)).max(0.12)
            };
            let w = if u >= snout_start {
                let h = (u - snout_start) / (1.0 - snout_start).max(1e-4);
                (head_w_ratio * (1.0 - 0.78 * h * h)).max(0.12)
            } else {
                (0.18 + 0.82 * env).max(0.14)
            };
            let up = 1.10 * env;
            let dn = 0.82 * env;
            (w, up, dn, 2.25)
        }
    }
}

/// Builds a closed, swept hydrofoil dorsal fin (`"op": "loft"`) rooted slightly inside the back
/// so there is zero gap while keeping `open_edges == 0` and outward-oriented normals.
#[allow(clippy::too_many_arguments)]
fn add_dorsal_fin(
    w: &mut Writing,
    name: &str,
    role: &str,
    bone: &str,
    z_base: f64,
    y_root: f64,
    chord: f64,
    height: f64,
    half_thick: f64,
    sweep_back: f64,
) -> Result<(), Error> {
    let c = chord.max(0.008);
    let h = height.max(0.006);
    let t = half_thick.max(0.002);
    // Symmetric NACA-like hydrofoil outline in XZ (leading edge at +Z, trailing edge at -Z).
    let pts = [
        [0.0, 0.50 * c],
        [t, 0.22 * c],
        [0.85 * t, -0.15 * c],
        [0.35 * t, -0.44 * c],
        [0.0, -0.50 * c],
        [-0.35 * t, -0.44 * c],
        [-0.85 * t, -0.15 * c],
        [-t, 0.22 * c],
    ];
    let outline = Json::obj([(
        "points",
        Json::arr(pts.iter().map(|p| Json::arr([m(p[0]), m(p[1])]))),
    )]);
    // Swept stations: [scale, y, dx, dz] rising along +Y and sweeping toward -Z.
    let stations = Json::arr([
        Json::arr([ratio(1.0), m(0.0), m(0.0), m(0.0)]),
        Json::arr([ratio(0.76), m(0.32 * h), m(0.0), m(-0.30 * sweep_back)]),
        Json::arr([ratio(0.46), m(0.70 * h), m(0.0), m(-0.72 * sweep_back)]),
        Json::arr([ratio(0.16), m(h), m(0.0), m(-sweep_back)]),
    ]);
    let shape = Json::obj([
        ("op", Json::from("loft")),
        ("outline", outline),
        ("stations", stations),
    ]);
    let ops = vec![Json::obj([("op", Json::from("move")), ("by", v3([0.0, y_root, z_base]))])];
    w.part(name, role, bone, shape, ops)
}

impl Plan for Chain {
    fn name(&self) -> &'static str {
        "chain"
    }
    fn about(&self) -> &'static str {
        "snakes, eels, fish and sharks: a single watertight spine chain with optional fins"
    }
    fn size(&self) -> &'static SizeDef {
        &SIZE
    }
    fn numbers(&self) -> &'static [NumberDef] {
        &NUMBERS
    }
    fn traits(&self) -> &'static [TraitDef] {
        &TRAITS
    }
    fn roles(&self) -> &'static [RoleDef] {
        &ROLES
    }
    fn options(&self) -> &'static [OptionDef] {
        &OPTIONS
    }
    fn motions(&self) -> &'static [MotionDef] {
        &MOTIONS
    }

    fn write(&self, spec: &Specimen, w: &mut Writing) -> Result<(), Error> {
        let len = spec.get("body_length");
        let head_l = spec.get("head_length").min(0.35 * len);
        let head_w = spec.get("head_width");
        let body_d = spec.get("body_depth");
        let body_w = spec.get("body_width");
        let tail_share = spec.get("tail_share");
        let fin_span = spec.get("fin_span");
        let dorsal_h = spec.get("dorsal_height");
        let caudal_h = spec.get("caudal_height");
        let wave_l = spec.get("wave_length");
        let wave_a = spec.get("wave_amplitude");

        let form = BodyForm::parse(spec.option("body_form"));
        let n_spine = form.spine_count();
        let has_pec = form.has_pectorals();
        let has_caudal = form.has_caudal();

        // Reserve posterior length for the end-attached caudal fin on trout & shark so total
        // snout-to-tail-tip equals `body_length`.
        let caudal_l = match form {
            BodyForm::Trout => (0.16 * len).max(0.02),
            BodyForm::Shark => (0.22 * len).max(0.03),
            BodyForm::Snake | BodyForm::Eel => 0.0,
        };
        let trunk_l = (len - caudal_l).max(0.5 * len);
        let z_snout = 0.5 * len;
        let z_peduncle = z_snout - trunk_l;
        let z_neck = z_snout - head_l;

        // Place trunk centerline high enough that all trunk + fin control vertices sit >= y_pad
        // above 0, then apply one exact `ground_y` shared with any lofted dorsal fin parts.
        let y_pad = 0.01;
        let half_d = 0.5 * body_d;
        let half_w = 0.5 * body_w;
        let caudal_dn = match form {
            BodyForm::Shark => 0.34 * caudal_h,
            BodyForm::Trout => 0.50 * caudal_h,
            _ => 0.0,
        };
        let pec_drop = if has_pec {
            match form {
                BodyForm::Shark => (0.34 * half_d).min(0.10 * fin_span),
                BodyForm::Trout => (0.28 * half_d).min(0.10 * fin_span),
                BodyForm::Eel => (0.20 * half_d).min(0.08 * fin_span),
                BodyForm::Snake => 0.0,
            }
        } else {
            0.0
        };
        let cy = half_d.max(caudal_dn).max(0.45 * half_d + pec_drop) + y_pad;
        let head_frac = head_l / trunk_l;
        let head_w_ratio = (head_w / body_w.max(1e-4)).clamp(0.45, 2.2);

        // Precompute exact trunk profile across all 16 rows so `ground_y` matches the Catmull-Clark
        // `subdiv = 1` lowest surface to within 0.5 mm across every species and seed.
        const N_ROWS: usize = 16;
        let mut trunk_spec = [(0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64); N_ROWS]; // (z, y_c, rx, ry_up, ry_dn, sq)
        let mut min_subdiv_y = f64::INFINITY;
        for (row, slot) in trunk_spec.iter_mut().enumerate() {
            let u = row as f64 / (N_ROWS - 1) as f64;
            let z = z_peduncle + trunk_l * u;
            let (rx_f, ry_up_f, ry_dn_f, sq) = profile_at(form, u, head_frac, head_w_ratio, tail_share);
            let rx = (half_w * rx_f).max(0.002);
            let ry_up = (half_d * ry_up_f).max(0.002);
            let ry_dn = (half_d * ry_dn_f).max(0.002);
            let y_c = if form == BodyForm::Snake { y_pad + ry_dn } else { cy };
            *slot = (z, y_c, rx, ry_up, ry_dn, sq);
            // Catmull-Clark subdiv=1 radial contraction on a 16-segment superellipse ring
            // (`6/8 + 2/8 * cos(22.5°)^(2/sq)` stencil minus slight axial taper).
            let cc = 0.746 + 0.25 * crate::draw::pow(0.92388, 2.0 / sq.clamp(1.6, 4.0));
            min_subdiv_y = min_subdiv_y.min(y_c - cc * ry_dn);
        }
        if has_caudal {
            // Catmull-Clark subdiv=1 along 3 caudal stations contracts peak rv (~0.915 trout, ~0.9016 shark).
            let caud_low = match form {
                BodyForm::Shark => (cy + 0.16 * caudal_h) - 0.9016 * (0.48 * caudal_h),
                BodyForm::Trout => cy - 0.915 * (0.48 * caudal_h),
                _ => f64::INFINITY,
            };
            min_subdiv_y = min_subdiv_y.min(caud_low);
        }
        let ground_y = round(min_subdiv_y.max(0.002), Unit::Metre);

        let mut b = BodyPlanBuilder::new(&spec.kind).subdiv(1);
        if !has_pec {
            b = b.no_mirror();
        }
        b.ground_y(ground_y);

        let center_y_at = |z: f64| -> f64 {
            if form == BodyForm::Snake {
                let u = ((z - z_peduncle) / trunk_l).clamp(0.0, 1.0);
                let (_, _, ry_dn_f, _) = profile_at(form, u, head_frac, head_w_ratio, tail_share);
                y_pad + (half_d * ry_dn_f).max(0.002)
            } else {
                cy
            }
        };

        // --- 1. Skeleton (anterior-to-posterior spine chain so waves propagate head -> tail) ---
        b.bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.0, 0.05 * len], false, "body");

        let spine_span = (z_neck - z_peduncle).max(0.4 * trunk_l);
        let seg_z = |i: usize| z_neck - spine_span * (i as f64 / n_spine as f64);
        let mut spine_names: Vec<String> = Vec::with_capacity(n_spine);
        for i in 0..n_spine {
            let name = format!("seg_{i}");
            let parent = if i == 0 { "root".to_string() } else { format!("seg_{}", i - 1) };
            let z0 = seg_z(i);
            let z1 = seg_z(i + 1);
            b.bone(&name, Some(&parent), [0.0, center_y_at(z0), z0], [0.0, center_y_at(z1), z1], false, "body");
            spine_names.push(name);
        }

        // Caudal fin bone continues seamlessly from the last spine segment on fish.
        if has_caudal {
            let last_seg = spine_names.last().expect("spine non-empty").clone();
            let tail_tip_y = if form == BodyForm::Shark { cy + 0.18 * caudal_h } else { cy };
            b.bone("caudal", Some(&last_seg), [0.0, cy, z_peduncle], [0.0, tail_tip_y, z_peduncle - caudal_l], false, "body");
        }

        // Head & lower jaw parented to `seg_0` pointing forward (+Z).
        let y_neck = center_y_at(z_neck);
        let y_snout = center_y_at(z_snout);
        b.bone("head", Some("seg_0"), [0.0, y_neck, z_neck], [0.0, y_snout, z_snout], false, "head");
        let jaw_y = y_neck - 0.14 * body_d;
        let jaw_z0 = z_neck + 0.22 * head_l;
        let jaw_z1 = z_snout - 0.06 * head_l;
        b.bone("jaw", Some("head"), [0.0, jaw_y.max(ground_y + 0.002), jaw_z0], [0.0, (y_snout - 0.10 * body_d).max(ground_y + 0.002), jaw_z1], false, "head");

        // Mirrored pectoral fins on eel/trout/shark parented to `seg_1`.
        let pec_z = seg_z(1) - 0.15 * (spine_span / n_spine as f64);
        let pec_y = cy - 0.30 * half_d;
        let pec_len = (0.5 * fin_span - 0.78 * half_w).max(0.02 * len);
        if has_pec {
            let pec_sweep = match form {
                BodyForm::Shark => 0.42 * pec_len,
                BodyForm::Trout => 0.35 * pec_len,
                BodyForm::Eel => 0.45 * pec_len,
                BodyForm::Snake => 0.0,
            };
            let pec_head = [0.78 * half_w, pec_y, pec_z];
            let pec_tail = [0.78 * half_w + pec_len, pec_y - pec_drop, pec_z - pec_sweep];
            b.bone("pec_l", Some("seg_1"), pec_head, pec_tail, true, "body");
        }

        // --- 2. Trunk stations (back `-Z` to front `+Z`, 16 rows) ---
        let mut row_top_y = [cy; N_ROWS];
        let mut row_z = [0.0; N_ROWS];
        let mut row_rx = [half_w; N_ROWS];

        for row in 0..N_ROWS {
            let (z, y_c, rx, ry_up, ry_dn, sq) = trunk_spec[row];
            row_z[row] = z;
            row_rx[row] = rx;
            row_top_y[row] = y_c + ry_up;

            // Smooth dual-bone blending along the spine / head so there is zero crease pinching.
            let (w_a_name, w_b_name, w_a, w_b): (String, String, f64, f64) = if z >= z_neck {
                let h = ((z - z_neck) / head_l.max(1e-4)).clamp(0.0, 1.0);
                if h < 0.25 {
                    ("seg_0".to_string(), "head".to_string(), 1.0 - h / 0.25, h / 0.25)
                } else {
                    ("head".to_string(), "head".to_string(), 1.0, 0.0)
                }
            } else {
                let s = ((z_neck - z) / spine_span).clamp(0.0, 1.0);
                let pos = s * (n_spine - 1) as f64;
                let idx = (dmath::floor_f64(pos) as usize).min(n_spine - 1);
                let nxt = (idx + 1).min(n_spine - 1);
                let f = pos - idx as f64;
                (format!("seg_{idx}"), format!("seg_{nxt}"), 1.0 - f, f)
            };
            let group = if z >= z_neck { "head" } else { "body" };
            if w_b > 0.01 && w_a_name != w_b_name {
                b.trunk([0.0, y_c, z], rx, ry_up, ry_dn, sq, "coat", "underside", &[(&w_a_name, w_a), (&w_b_name, w_b)], group);
            } else {
                b.trunk([0.0, y_c, z], rx, ry_up, ry_dn, sq, "coat", "underside", &[(&w_a_name, 1.0)], group);
            }
        }

        // Openable mouth crease on front trunk rows.
        let split_col = if matches!(form, BodyForm::Shark) { 5 } else { 4 };
        b.mouth("jaw", N_ROWS - 3, N_ROWS - 1, split_col, 0.16, "underside");

        // --- 3. Mirrored pectoral fins (`Attach::Patch` on lower lateral flank) ---
        if has_pec {
            // Find trunk rows straddling `pec_z`, clamped to `2..=(N_ROWS - 5)` so the 2-row
            // patch never touches the front mouth crease at `N_ROWS - 3 ..= N_ROWS - 1`.
            let mut r0 = 10usize.min(N_ROWS - 5);
            for r in 2..=(N_ROWS - 5) {
                if row_z[r] <= pec_z && row_z[r + 2] >= pec_z {
                    r0 = r;
                    break;
                }
            }
            let base_x = row_rx[r0 + 1].max(0.004);
            let chord = match form {
                BodyForm::Shark => (0.14 * len).max(0.02),
                BodyForm::Trout => (0.09 * len).max(0.012),
                BodyForm::Eel => (0.045 * len).max(0.008),
                BodyForm::Snake => 0.01,
            };
            let thick = (0.16 * chord).max(0.002);
            let sweep = match form {
                BodyForm::Shark => 0.45 * pec_len,
                BodyForm::Trout => 0.36 * pec_len,
                BodyForm::Eel => 0.40 * pec_len,
                BodyForm::Snake => 0.0,
            };
            let mut pec = BranchBuilder::patch("pectoral", true, r0, 5, 2, 1, "body", "claw");
            pec.station([base_x + 0.25 * pec_len, pec_y - 0.20 * pec_drop, pec_z - 0.18 * sweep], 0.55 * chord, thick, None, &[("seg_1", 0.35), ("pec_l", 0.65)])
                .station([base_x + 0.65 * pec_len, pec_y - 0.65 * pec_drop, pec_z - 0.58 * sweep], 0.44 * chord, 0.72 * thick, None, &[("pec_l", 1.0)])
                .station([base_x + pec_len, pec_y - pec_drop, pec_z - sweep], 0.18 * chord, 0.38 * thick, None, &[("pec_l", 1.0)]);
            b.branch(pec);
        }

        // --- 4. End-attached caudal tail fin (trout homocercal fan; shark heterocercal lobe) ---
        if has_caudal {
            let last_seg = spine_names.last().expect("spine non-empty").clone();
            let fin_t = (0.010 * len).max(0.0025);
            let mut caud = BranchBuilder::end("caudal", false, "body", "claw");
            match form {
                BodyForm::Shark => {
                    // Asymmetric heterocercal shark caudal fin: tall sweeping upper lobe.
                    caud.station([0.0, cy + 0.04 * caudal_h, z_peduncle - 0.28 * caudal_l], 1.15 * fin_t, 0.28 * caudal_h, None, &[(&last_seg, 0.45), ("caudal", 0.55)])
                        .station([0.0, cy + 0.16 * caudal_h, z_peduncle - 0.68 * caudal_l], 0.75 * fin_t, 0.48 * caudal_h, None, &[("caudal", 1.0)])
                        .station([0.0, cy + 0.30 * caudal_h, z_peduncle - caudal_l], 0.35 * fin_t, 0.24 * caudal_h, None, &[("caudal", 1.0)]);
                }
                BodyForm::Trout => {
                    // Broad homocercal salmonid tail fan.
                    caud.station([0.0, cy, z_peduncle - 0.30 * caudal_l], 1.10 * fin_t, 0.28 * caudal_h, None, &[(&last_seg, 0.45), ("caudal", 0.55)])
                        .station([0.0, cy, z_peduncle - 0.72 * caudal_l], 0.70 * fin_t, 0.48 * caudal_h, None, &[("caudal", 1.0)])
                        .station([0.0, cy, z_peduncle - caudal_l], 0.35 * fin_t, 0.42 * caudal_h, None, &[("caudal", 1.0)]);
                }
                _ => {}
            }
            b.branch(caud);
        }

        // --- 5. Paired eye spheres (embedded cleanly into actual head cross-section at `eye_z`) ---
        let eye_z = z_neck + 0.48 * head_l;
        let eye_u = ((eye_z - z_peduncle) / trunk_l).clamp(0.0, 1.0);
        let (eye_rx_f, eye_ry_up_f, _, _) = profile_at(form, eye_u, head_frac, head_w_ratio, tail_share);
        let head_rx_here = (half_w * eye_rx_f).max(0.003);
        let head_ry_here = (half_d * eye_ry_up_f).max(0.003);
        let eye_r = match form {
            BodyForm::Snake => (0.24 * head_rx_here).max(0.0022),
            BodyForm::Eel => (0.24 * head_rx_here).max(0.0022),
            BodyForm::Trout => (0.22 * head_rx_here).max(0.0028),
            BodyForm::Shark => (0.14 * head_rx_here).max(0.004),
        };
        let eye_y = center_y_at(eye_z) + 0.34 * head_ry_here;
        let eye_x = (0.76 * head_rx_here).max(eye_r * 0.9);
        b.sphere("eye", "head", [eye_x, eye_y, eye_z], eye_r, [0.35, 0.05, 0.93], true, "head", "eye");

        // Emit rig + primary watertight body_plan part.
        w.body_plan(&b, "coat", &["coat", "underside", "claw", "eye"])?;

        // --- 6. Closed midline dorsal fins for trout & shark (shifted by `-ground_y`) ---
        if matches!(form, BodyForm::Trout | BodyForm::Shark) {
            let find_spine_at = |z_target: f64| -> (String, f64) {
                let s = ((z_neck - z_target) / spine_span).clamp(0.0, 0.999);
                let idx = (dmath::floor_f64(s * n_spine as f64) as usize).min(n_spine - 1);
                let u = ((z_target - z_peduncle) / trunk_l).clamp(0.0, 1.0);
                let row = (dmath::round_f64(u * (N_ROWS - 1) as f64) as usize).min(N_ROWS - 1);
                (format!("seg_{idx}"), row_top_y[row] - ground_y)
            };

            match form {
                BodyForm::Trout => {
                    // Kara et al. 2011 (R7-2E Q24): predorsal ~46% SL, dorsal base ~13.4% SL.
                    let z_dorsal = z_snout - 0.46 * trunk_l;
                    let (bone, top_y) = find_spine_at(z_dorsal);
                    add_dorsal_fin(
                        w,
                        "dorsal_fin",
                        "claw",
                        &bone,
                        z_dorsal,
                        top_y - 0.12 * body_d,
                        0.135 * trunk_l,
                        dorsal_h,
                        0.008 * len,
                        0.06 * trunk_l,
                    )?;
                    // Small salmonid adipose fin behind dorsal.
                    let z_adipose = z_snout - 0.76 * trunk_l;
                    let (abone, atop_y) = find_spine_at(z_adipose);
                    add_dorsal_fin(
                        w,
                        "adipose_fin",
                        "coat",
                        &abone,
                        z_adipose,
                        atop_y - 0.08 * body_d,
                        0.055 * trunk_l,
                        0.32 * dorsal_h,
                        0.005 * len,
                        0.03 * trunk_l,
                    )?;
                }
                BodyForm::Shark => {
                    // Tall iconic swept falcate first dorsal fin.
                    let z_d1 = z_snout - 0.42 * trunk_l;
                    let (b1, top1) = find_spine_at(z_d1);
                    add_dorsal_fin(
                        w,
                        "first_dorsal",
                        "coat",
                        &b1,
                        z_d1,
                        top1 - 0.14 * body_d,
                        0.14 * trunk_l,
                        dorsal_h,
                        0.011 * len,
                        0.095 * trunk_l,
                    )?;
                    // Smaller second dorsal fin ahead of caudal peduncle.
                    let z_d2 = z_snout - 0.78 * trunk_l;
                    let (b2, top2) = find_spine_at(z_d2);
                    add_dorsal_fin(
                        w,
                        "second_dorsal",
                        "coat",
                        &b2,
                        z_d2,
                        top2 - 0.10 * body_d,
                        0.065 * trunk_l,
                        0.34 * dorsal_h,
                        0.007 * len,
                        0.045 * trunk_l,
                    )?;
                }
                _ => {}
            }
        }

        // --- 7. Clips ---
        let mut chain_bones: Vec<Json> = spine_names.iter().map(|s| Json::from(s.as_str())).collect();
        if has_caudal {
            chain_bones.push(Json::from("caudal"));
        }
        let pec_fins_json = || {
            Json::arr([
                Json::obj([
                    ("bone", Json::from("pec_l")),
                    ("axis", Json::from("y")),
                    ("deg", Json::from(if form == BodyForm::Shark { 8.0 } else { 15.0 })),
                    ("phase", Json::from(0.0)),
                ]),
                Json::obj([
                    ("bone", Json::from("pec_r")),
                    ("axis", Json::from("y")),
                    ("deg", Json::from(if form == BodyForm::Shark { -8.0 } else { -15.0 })),
                    ("phase", Json::from(0.5)),
                ]),
            ])
        };

        // Primary locomotion clip: `slither` (snakes) or `swim` (eel/trout/shark).
        let default_mode = spec.option("undulation");
        for clip_name in ["swim", "slither"] {
            if let Some(mot) = w.motion(clip_name) {
                let mode = mot.preset.as_deref().unwrap_or(default_mode);
                let dur = match form {
                    BodyForm::Snake => 0.90,
                    BodyForm::Eel => 0.55,
                    BodyForm::Trout => 0.45,
                    BodyForm::Shark => 0.85,
                };
                let mut o = vec![
                    ("name", Json::from(clip_name)),
                    ("kind", Json::from("undulate")),
                    ("mode", Json::from(mode)),
                    ("duration", Json::from(dur)),
                    ("chain", Json::Arr(chain_bones.clone())),
                    ("head_bone", Json::from("head")),
                    ("wavelength", ratio(wave_l)),
                    ("amplitude", ratio(wave_a)),
                    ("ground_align", Json::from(form == BodyForm::Snake)),
                ];
                if has_pec {
                    o.push(("fins", pec_fins_json()));
                }
                w.clip(Json::obj(o));
            }
        }

        if w.motion("idle").is_some() {
            let idle_mode = if form == BodyForm::Snake { "lateral_undulation" } else { default_mode };
            let mut o = vec![
                ("name", Json::from("idle")),
                ("kind", Json::from("undulate")),
                ("mode", Json::from(idle_mode)),
                ("duration", Json::from(2.2)),
                ("chain", Json::Arr(chain_bones.clone())),
                ("head_bone", Json::from("head")),
                ("wavelength", ratio(wave_l)),
                ("amplitude", ratio((0.18 * wave_a).clamp(0.008, 0.025))),
                ("distance", Json::from(0.0)),
                ("roll", Json::from(if form == BodyForm::Snake { 0.0 } else { 2.0 })),
                ("ground_align", Json::from(form == BodyForm::Snake)),
            ];
            if has_pec {
                o.push(("fins", Json::arr([
                    Json::obj([("bone", Json::from("pec_l")), ("axis", Json::from("y")), ("deg", Json::from(8.0)), ("phase", Json::from(0.0))]),
                    Json::obj([("bone", Json::from("pec_r")), ("axis", Json::from("y")), ("deg", Json::from(-8.0)), ("phase", Json::from(0.5))]),
                ])));
            }
            w.clip(Json::obj(o));
        }

        if w.motion("attack").is_some() {
            let lunge = (0.12 * len).min(0.35);
            let lift = (0.04 * len).min(0.10);
            w.clip(Json::obj([
                ("name", Json::from("attack")),
                ("kind", Json::from("swing")),
                ("duration", Json::from(0.55)),
                ("windup_pose", Json::obj([
                    ("seg_0", Json::obj([("rot", Json::arr([Json::from(0.0), Json::from(18.0), Json::from(0.0)])), ("move", v3([0.0, 0.6 * lift, -0.4 * lunge]))])),
                    ("seg_1", Json::obj([("rot", Json::arr([Json::from(0.0), Json::from(-28.0), Json::from(0.0)]))])),
                    ("head", Json::obj([("rot", Json::arr([Json::from(-12.0), Json::from(-10.0), Json::from(0.0)]))])),
                    ("jaw", Json::obj([("rot", Json::arr([Json::from(14.0), Json::from(0.0), Json::from(0.0)]))])),
                ])),
                ("strike_pose", Json::obj([
                    ("seg_0", Json::obj([("rot", Json::arr([Json::from(0.0), Json::from(-8.0), Json::from(0.0)])), ("move", v3([0.0, lift, lunge]))])),
                    ("seg_1", Json::obj([("rot", Json::arr([Json::from(0.0), Json::from(12.0), Json::from(0.0)]))])),
                    ("head", Json::obj([("rot", Json::arr([Json::from(-8.0), Json::from(4.0), Json::from(0.0)]))])),
                    ("jaw", Json::obj([("rot", Json::arr([Json::from(32.0), Json::from(0.0), Json::from(0.0)]))])),
                ])),
            ]));
        }

        if w.motion("hit").is_some() {
            w.clip(Json::obj([
                ("name", Json::from("hit")),
                ("kind", Json::from("recoil")),
                ("duration", Json::from(0.45)),
                ("pose", Json::obj([
                    ("seg_0", Json::obj([("rot", Json::arr([Json::from(0.0), Json::from(-22.0), Json::from(0.0)])), ("move", v3([0.0, 0.02 * len, -0.04 * len]))])),
                    ("seg_1", Json::obj([("rot", Json::arr([Json::from(0.0), Json::from(18.0), Json::from(0.0)]))])),
                    ("head", Json::obj([("rot", Json::arr([Json::from(-8.0), Json::from(-14.0), Json::from(0.0)]))])),
                ])),
            ]));
        }

        if w.motion("death").is_some() {
            let lie = if has_pec { (0.60 * fin_span).max(0.60 * body_w) } else { 0.60 * body_w };
            w.clip(Json::obj([
                ("name", Json::from("death")),
                ("kind", Json::from("collapse")),
                ("style", Json::from("topple")),
                ("direction", Json::from("left")),
                ("duration", Json::from(0.85)),
                ("pelvis", Json::from("seg_0")),
                ("spine", Json::arr([Json::from("seg_1"), Json::from("seg_2"), Json::from("seg_3")])),
                ("head", Json::from("head")),
                ("fall", Json::from(65.0)),
                ("drop", Json::from(0.0)),
                ("curl", Json::from(18.0)),
                ("lie", m(lie)),
            ]));
        }

        w.fact("body_length", round(len, Unit::Metre), "m");
        w.fact("spine_bones", n_spine as f64, "count");
        w.fact("wave_length", round(wave_l, Unit::Ratio), "ratio");
        Ok(())
    }
}
