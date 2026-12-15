//! `bird`: flapping, soaring, waterfowl and flightless ratite birds
//! (docs/design/EXEMPLARIA.md, Stage B; research C3, R7-2C, R7-00 DS2).
//!
//! Geometry is emitted through [`BodyPlanBuilder`] (`"op": "body_plan"` + `"rig": {"body_plan": ...}`):
//! a single watertight mirrored body combining a keel-contoured avian torso, 3-bone S-curved
//! neck chain (`neck_0`..`neck_2`), rounded cranium, species-varied beak (`conical`, `hooked`,
//! `flat`, `broad`), paired eye spheres, horizontal feathered tail fan, 3-segment swept
//! feathered wing chains (`wing_upper_l` → `wing_lower_l` → `wing_tip_l`, vestigial folded for
//! flightless ratites), and 3-segment digitigrade avian Z-legs (`thigh_l` → `shin_l` →
//! `tarsus_l` → `foot_l` with 3 forward toes).
//!
//! Flighted kinds generate Pennycuick (1996) wingbeat `fly` (`flap`), optional `glide`, grounded
//! folded-wing `idle` (`flap` with `fold: 1.0`), plus Wave 0 `gait` (`biped_walk` / `hop` / `run`),
//! `attack` (`swing` peck), `hit` (`recoil`) and `death` (`collapse`).

use specula_core::{dmath, Json};

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, ratio, BodyPlanBuilder, BranchBuilder, SectionContour, Writing};

pub struct Bird;

/// The plan.
pub static PLAN: Bird = Bird;

static SIZE: SizeDef = SizeDef {
    name: "body_length",
    unit: Unit::Metre,
    mean: 0.28,
    sd: 0.025,
    range: [0.05, 5.0],
    about: "trunk length from breast keel to rump",
};

static NUMBERS: [NumberDef; 12] = [
    NumberDef { name: "body_depth", unit: Unit::Metre, share: 0.56, exponent: 1.0, traits: &[("build", 1.0)], range: [0.015, 6.0], about: "trunk vertical depth including sternum keel" },
    NumberDef { name: "body_width", unit: Unit::Metre, share: 0.48, exponent: 1.0, traits: &[("build", 1.0)], range: [0.012, 6.0], about: "trunk lateral breadth across the chest" },
    NumberDef { name: "neck_length", unit: Unit::Metre, share: 0.42, exponent: 1.0, traits: &[("neck", 1.0)], range: [0.01, 5.0], about: "cervical neck length from chest to skull" },
    NumberDef { name: "head_length", unit: Unit::Metre, share: 0.22, exponent: 1.0, traits: &[], range: [0.008, 3.0], about: "cranium length behind the beak" },
    NumberDef { name: "beak_length", unit: Unit::Metre, share: 0.17, exponent: 1.0, traits: &[], range: [0.004, 3.0], about: "beak or bill length from skull front to tip" },
    NumberDef { name: "wingspan", unit: Unit::Metre, share: 3.60, exponent: 1.0, traits: &[("wings", 1.0)], range: [0.04, 25.0], about: "tip-to-tip spread wingspan" },
    NumberDef { name: "wing_area", unit: Unit::Ratio, share: 0.50, exponent: 2.0, traits: &[("wings", 1.0)], range: [0.0005, 80.0], about: "total planform wing area in square metres" },
    NumberDef { name: "mass_kg", unit: Unit::Ratio, share: 2.20, exponent: 3.0, traits: &[("build", 1.0)], range: [0.002, 500.0], about: "body mass in kilograms (drives Pennycuick wingbeat frequency)" },
    NumberDef { name: "tail_length", unit: Unit::Metre, share: 0.72, exponent: 1.0, traits: &[("tail", 1.0)], range: [0.01, 6.0], about: "feathered tail fan length behind the rump" },
    NumberDef { name: "leg_length", unit: Unit::Metre, share: 0.85, exponent: 1.0, traits: &[("legs", 1.0)], range: [0.015, 8.0], about: "sum of femur, tibiotarsus and tarsometatarsus lengths" },
    NumberDef { name: "femur_share", unit: Unit::Ratio, share: 0.27, exponent: 0.0, traits: &[], range: [0.12, 0.45], about: "femur share of total leg length" },
    NumberDef { name: "tarsus_share", unit: Unit::Ratio, share: 0.30, exponent: 0.0, traits: &[], range: [0.15, 0.48], about: "tarsometatarsus share of total leg length (tibiotarsus takes the rest)" },
];

static TRAITS: [TraitDef; 5] = [
    TraitDef { name: "build", spread: 0.06, about: "trunk depth, width and mass together" },
    TraitDef { name: "wings", spread: 0.05, about: "wingspan and wing area together" },
    TraitDef { name: "legs", spread: 0.04, about: "leg length" },
    TraitDef { name: "neck", spread: 0.05, about: "neck length" },
    TraitDef { name: "tail", spread: 0.05, about: "tail fan length" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "coat", hint: "#36383e", about: "dorsal plumage, wings and tail" },
    RoleDef { name: "underside", hint: "#c4baa8", about: "breast, belly and under-wing plumage" },
    RoleDef { name: "claw", hint: "#c89634", about: "beak, scaly tarsi and toes" },
    RoleDef { name: "eye", hint: "#d49828", about: "eyes" },
];

static OPTIONS: [OptionDef; 3] = [
    OptionDef { name: "wing_form", values: &["passerine", "soaring", "waterfowl", "ratite"], default: "passerine", about: "wing planform chord, sweep and feathering" },
    OptionDef { name: "beak_form", values: &["conical", "hooked", "flat", "broad"], default: "conical", about: "beak profile attached to the cranium" },
    OptionDef { name: "flight", values: &["flapping", "soaring", "flightless"], default: "flapping", about: "aerial capability and rest wing posture" },
];

static MOTIONS: [MotionDef; 9] = [
    MotionDef { name: "fly", generator: "flap", patterns: &[], presets: &["flexed", "tip_reversal", "extended"], froude: false, about: "Pennycuick mass-scaled flapping wingbeat cycle" },
    MotionDef { name: "glide", generator: "glide", patterns: &[], presets: &[], froude: false, about: "gentle soaring bank and thermal glide" },
    MotionDef { name: "walk", generator: "gait", patterns: &["biped_walk"], presets: &[], froude: true, about: "alternating avian bipedal walk" },
    MotionDef { name: "hop", generator: "gait", patterns: &["hop"], presets: &[], froude: true, about: "synchronous saltatorial passerine hop" },
    MotionDef { name: "run", generator: "gait", patterns: &["biped_walk"], presets: &[], froude: true, about: "fast cursorial running stride" },
    MotionDef { name: "idle", generator: "flap", patterns: &[], presets: &[], froude: false, about: "grounded standing idle with folded wings and alert look" },
    MotionDef { name: "attack", generator: "swing", patterns: &[], presets: &[], froude: false, about: "forward neck-and-beak peck strike" },
    MotionDef { name: "hit", generator: "recoil", patterns: &[], presets: &[], froude: false, about: "backward flinch recoil" },
    MotionDef { name: "death", generator: "collapse", patterns: &[], presets: &[], froude: false, about: "sideways topple onto the ground" },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WingForm {
    Passerine,
    Soaring,
    Waterfowl,
    Ratite,
}

impl WingForm {
    fn parse(s: &str) -> Self {
        match s {
            "soaring" => Self::Soaring,
            "waterfowl" => Self::Waterfowl,
            "ratite" => Self::Ratite,
            _ => Self::Passerine,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BeakForm {
    Conical,
    Hooked,
    Flat,
    Broad,
}

impl BeakForm {
    fn parse(s: &str) -> Self {
        match s {
            "hooked" => Self::Hooked,
            "flat" => Self::Flat,
            "broad" => Self::Broad,
            _ => Self::Conical,
        }
    }
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn legs_spec_json(with_phases: Option<(f64, f64)>) -> Json {
    let make = |side: &str, phase: Option<f64>| {
        let mut o = vec![
            ("thigh", Json::from(format!("thigh_{side}"))),
            ("shin", Json::from(format!("shin_{side}"))),
            ("metapodial", Json::from(format!("tarsus_{side}"))),
            ("foot", Json::from(format!("foot_{side}"))),
            ("foot_posture", Json::from("digitigrade")),
        ];
        if let Some(ph) = phase {
            o.push(("phase", Json::from(ph)));
        }
        Json::obj(o)
    };
    let (pl, pr) = match with_phases {
        Some((l, r)) => (Some(l), Some(r)),
        None => (None, None),
    };
    Json::arr([make("l", pl), make("r", pr)])
}

impl Plan for Bird {
    fn name(&self) -> &'static str {
        "bird"
    }
    fn about(&self) -> &'static str {
        "birds: keel torso, S-neck, varied beak, swept feathered wings, tail fan and 3-segment avian legs"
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
        let body_l = spec.get("body_length");
        let body_d = spec.get("body_depth");
        let body_w = spec.get("body_width");
        let neck_l = spec.get("neck_length");
        let head_l = spec.get("head_length");
        let beak_l = spec.get("beak_length");
        let wingspan = spec.get("wingspan");
        let wing_area = spec.get("wing_area");
        let mass_kg = spec.get("mass_kg");
        let tail_l = spec.get("tail_length");
        let leg_l = spec.get("leg_length");
        let femur_sh = spec.get("femur_share");
        let tarsus_sh = spec.get("tarsus_share");
        let tibia_sh = (1.0 - femur_sh - tarsus_sh).max(0.10);

        let wing_form = WingForm::parse(spec.option("wing_form"));
        let beak_form = BeakForm::parse(spec.option("beak_form"));
        let flightless = spec.option("flight") == "flightless" || wing_form == WingForm::Ratite;

        let half_w = 0.5 * body_w;
        let half_d = 0.5 * body_d;

        // --- 1. Avian 3-segment Z-leg kinematics (femur forward-down, tibiotarsus back-down,
        //        tarsometatarsus forward-down, exact unit segment lengths matching `leg_length`) ---
        let l_fe = leg_l * femur_sh;
        let l_ti = leg_l * tibia_sh;
        let l_ta = leg_l * tarsus_sh;
        let unit2 = |dz: f64, dy: f64| {
            let l = (dz * dz + dy * dy).sqrt().max(1e-6);
            (dz / l, dy / l)
        };
        let (f_dir, ti_dir, ta_dir) = if flightless {
            (unit2(0.64, -0.77), unit2(-0.32, -0.95), unit2(0.16, -0.99))
        } else {
            (unit2(0.72, -0.69), unit2(-0.34, -0.94), unit2(0.20, -0.98))
        };
        let (dz_fe, dy_fe) = (f_dir.0 * l_fe, f_dir.1 * l_fe);
        let (dz_ti, dy_ti) = (ti_dir.0 * l_ti, ti_dir.1 * l_ti);
        let (dz_ta, dy_ta) = (ta_dir.0 * l_ta, ta_dir.1 * l_ta);
        let foot_rad = (0.045 * body_w).max(0.004);
        let toe_rad = (0.62 * foot_rad).max(0.003);
        let foot_l = (0.34 * l_ta).clamp(0.025 * body_l, 0.35 * body_l);
        let hip_drop = -(dy_fe + dy_ti + dy_ta);
        let foot_y = foot_rad + 0.004;
        let hip_y = foot_y + hip_drop;
        let hip_x = (0.34 * body_w).max(0.015);
        // Place hips slightly aft so the Z-leg places feet directly under the center of mass.
        let net_leg_dz = dz_fe + dz_ti + dz_ta;
        let hip_z = -0.08 * body_l - 0.5 * net_leg_dz;

        let hip = [hip_x, hip_y, hip_z];
        let knee = [hip_x, hip[1] + dy_fe, hip[2] + dz_fe];
        let ankle = [hip_x, knee[1] + dy_ti, knee[2] + dz_ti];
        let foot_j = [hip_x, ankle[1] + dy_ta, ankle[2] + dz_ta];
        let foot_tip = [hip_x, foot_j[1], foot_j[2] + foot_l];

        // --- 2. Torso pitch, spine, S-curved neck and cranium centerline ---
        let torso_pitch_deg: f64 = match wing_form {
            WingForm::Waterfowl => 14.0,
            WingForm::Ratite => 12.0,
            WingForm::Passerine => 26.0,
            WingForm::Soaring => 30.0,
        };
        let (sp, cp) = dmath::sin_cos_f64(torso_pitch_deg.to_radians());
        let pelvis_c = [0.0, hip_y + 0.14 * body_d, hip_z - 0.04 * body_l];
        let rump = [0.0, pelvis_c[1] - 0.34 * body_l * sp, pelvis_c[2] - 0.34 * body_l * cp];
        let chest = [0.0, pelvis_c[1] + 0.66 * body_l * sp, pelvis_c[2] + 0.66 * body_l * cp];
        let spine_mid = lerp3(pelvis_c, chest, 0.50);

        // S-curved avian neck rising gracefully from chest to cranium base.
        let (n1_dz, n1_dy, n2_dz, n2_dy, n3_dz, n3_dy) = match wing_form {
            WingForm::Ratite => (0.14, 0.34, 0.10, 0.36, 0.14, 0.30),
            WingForm::Waterfowl => (0.28, 0.34, -0.04, 0.38, 0.20, 0.28),
            WingForm::Soaring => (0.22, 0.36, 0.08, 0.36, 0.24, 0.28),
            WingForm::Passerine => (0.20, 0.38, 0.10, 0.35, 0.22, 0.27),
        };
        let n_scale = |dz: f64, dy: f64| {
            let l = (dz * dz + dy * dy).sqrt().max(1e-6);
            (dz / l, dy / l)
        };
        let (u1z, u1y) = n_scale(n1_dz, n1_dy);
        let (u2z, u2y) = n_scale(n2_dz, n2_dy);
        let (u3z, u3y) = n_scale(n3_dz, n3_dy);
        let neck_0_h = [0.0, chest[1] + 0.08 * body_d, chest[2] - 0.02 * body_l];
        let neck_1_h = [0.0, neck_0_h[1] + 0.34 * neck_l * u1y, neck_0_h[2] + 0.34 * neck_l * u1z];
        let neck_2_h = [0.0, neck_1_h[1] + 0.35 * neck_l * u2y, neck_1_h[2] + 0.35 * neck_l * u2z];
        let head_h = [0.0, neck_2_h[1] + 0.31 * neck_l * u3y, neck_2_h[2] + 0.31 * neck_l * u3z];
        let head_front = [0.0, head_h[1] + 0.06 * head_l, head_h[2] + head_l];

        // --- 3. Wing joint layout ---
        let sh_y = chest[1] + 0.16 * body_d;
        let sh_z = chest[2] - 0.16 * body_l;
        let sh_x = 0.88 * half_w;
        let wing_half = (0.5 * wingspan - sh_x).max(0.18 * body_l);
        // Feathered segment shares guided by Wang et al. 2011/2013 (C3 §1.2).
        // Unit-length 3D bone directions guarantee `|upper| + |lower| + |tip| == wing_half`
        // (0% bone-length drift) while gentle natural flight sweep keeps tip-to-tip span within 0.6%.
        let unit3 = |v: [f64; 3]| -> [f64; 3] {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let step3 = |p: [f64; 3], dir: [f64; 3], len: f64| -> [f64; 3] {
            [p[0] + dir[0] * len, p[1] + dir[1] * len, p[2] + dir[2] * len]
        };
        let (w_up_sh, w_lo_sh, w_tip_sh, sw_lo, sw_tip) = match wing_form {
            WingForm::Soaring => (0.28, 0.33, 0.39, 0.06, 0.10),
            WingForm::Waterfowl => (0.28, 0.26, 0.46, 0.08, 0.14),
            WingForm::Passerine => (0.25, 0.30, 0.45, 0.06, 0.11),
            WingForm::Ratite => (0.34, 0.34, 0.32, 0.0, 0.0),
        };
        let (w_sh, w_el, w_wr, w_ti) = if flightless {
            // Vestigial plumed ostrich wings naturally tucked along the upper flanks.
            let wl = (0.68 * body_l).min(wing_half);
            let p0 = [sh_x, sh_y, sh_z];
            let p1 = [sh_x + 0.12 * body_w, sh_y - 0.10 * body_d, sh_z - 0.36 * wl];
            let p2 = [sh_x + 0.16 * body_w, sh_y - 0.08 * body_d, sh_z - 0.70 * wl];
            let p3 = [sh_x + 0.10 * body_w, sh_y - 0.16 * body_d, sh_z - 1.00 * wl];
            (p0, p1, p2, p3)
        } else {
            let d1 = unit3([1.0, 0.04, -0.04]);
            let d2 = unit3([1.0, 0.02, -sw_lo]);
            let d3 = unit3([1.0, 0.0, -sw_tip]);
            let p0 = [sh_x, sh_y, sh_z];
            let p1 = step3(p0, d1, w_up_sh * wing_half);
            let p2 = step3(p1, d2, w_lo_sh * wing_half);
            let p3 = step3(p2, d3, w_tip_sh * wing_half);
            (p0, p1, p2, p3)
        };

        // --- 4. Build BodyPlanBuilder (mirrored across X = 0, subdiv = 1) ---
        let mut b = BodyPlanBuilder::new(&spec.kind).subdiv(1);
        // Set explicit ground_y matching the subdivided flat sole within 0.5 mm across all seeds.
        let sole_k = match wing_form {
            WingForm::Ratite => 0.602,
            WingForm::Waterfowl => 0.625,
            _ => 0.595,
        };
        let bird_ground_y = round((foot_j[1] - sole_k * foot_rad).max(0.0005), Unit::Metre);
        b.ground_y(bird_ground_y);

        // Bones (parents before children).
        b.bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.0, 0.15 * body_l], false, "body");
        b.bone("pelvis", Some("root"), pelvis_c, spine_mid, false, "body");
        b.bone("spine_0", Some("pelvis"), spine_mid, chest, false, "body");
        b.bone("spine_1", Some("spine_0"), lerp3(spine_mid, chest, 0.5), neck_0_h, false, "body");
        b.bone("neck_0", Some("spine_1"), neck_0_h, neck_1_h, false, "body");
        b.bone("neck_1", Some("neck_0"), neck_1_h, neck_2_h, false, "body");
        b.bone("neck_2", Some("neck_1"), neck_2_h, head_h, false, "body");
        b.bone("head", Some("neck_2"), head_h, head_front, false, "head");
        let head_r_bone = (0.44 * head_l).max(0.008);
        let (jaw_h, jaw_t) = match beak_form {
            BeakForm::Conical => (
                [0.0, head_front[1] - 0.20 * head_r_bone, head_front[2] - 0.16 * head_l],
                [0.0, head_front[1] - 0.06 * beak_l - 0.105 * head_r_bone, head_front[2] + 0.72 * beak_l],
            ),
            BeakForm::Hooked => (
                [0.0, head_front[1] - 0.24 * head_r_bone, head_front[2] - 0.16 * head_l],
                [0.0, head_front[1] - 0.08 * beak_l - 0.133 * head_r_bone, head_front[2] + 0.72 * beak_l],
            ),
            BeakForm::Flat => (
                [0.0, head_front[1] - 0.24 * head_r_bone, head_front[2] - 0.16 * head_l],
                [0.0, head_front[1] - 0.217 * head_r_bone, head_front[2] + 0.72 * beak_l],
            ),
            BeakForm::Broad => (
                [0.0, head_front[1] - 0.20 * head_r_bone, head_front[2] - 0.16 * head_l],
                [0.0, head_front[1] - 0.167 * head_r_bone, head_front[2] + 0.70 * beak_l],
            ),
        };
        b.bone("jaw", Some("head"), jaw_h, jaw_t, false, "head");
        let tail_end = [0.0, rump[1] - 0.10 * tail_l, rump[2] - tail_l];
        b.bone("tail", Some("pelvis"), rump, tail_end, false, "tail");

        // 3-segment mirrored wings.
        b.bone("wing_upper_l", Some("spine_1"), w_sh, w_el, true, "body");
        b.bone("wing_lower_l", Some("wing_upper_l"), w_el, w_wr, true, "body");
        b.bone("wing_tip_l", Some("wing_lower_l"), w_wr, w_ti, true, "body");

        // 3-segment mirrored digitigrade avian legs + flat foot.
        b.bone("thigh_l", Some("pelvis"), hip, knee, true, "leg");
        b.bone("shin_l", Some("thigh_l"), knee, ankle, true, "leg");
        b.bone("tarsus_l", Some("shin_l"), ankle, foot_j, true, "leg");
        b.bone("foot_l", Some("tarsus_l"), foot_j, foot_tip, true, "leg");

        // --- 5. Trunk stations (16 rows: back rump -> keel torso -> S-neck -> cranium front) ---
        // Torso rows 0..=8 (leg patch at rows 2..4, wing patch at rows 5..7).
        const TORSO_ROWS: usize = 9;
        let mut leg_belly_y = pelvis_c[1] - half_d;
        for r in 0..TORSO_ROWS {
            let t = r as f64 / (TORSO_ROWS - 1) as f64;
            let c = lerp3(rump, chest, t);
            // Streamlined avian teardrop profile with prominent ventral breast keel near t = 0.62.
            let rx_f = 0.24 + 0.76 * dmath::sin_f64(core::f64::consts::PI * (0.08 + 0.84 * t));
            let ry_up_f = 0.24 + 0.68 * dmath::sin_f64(core::f64::consts::PI * (0.10 + 0.80 * t));
            let keel = 0.28 + 0.86 * dmath::sin_f64(core::f64::consts::PI * (0.06 + 0.88 * t));
            let rx = (half_w * rx_f).max(0.006);
            let ry_up = (half_d * ry_up_f).max(0.006);
            let ry_dn = (half_d * keel).max(0.006);
            let sq = match wing_form {
                WingForm::Waterfowl => 2.55,
                WingForm::Ratite => 2.15,
                WingForm::Soaring => 1.95,
                WingForm::Passerine => 1.90,
            };
            let weights: Vec<(&str, f64)> = if t < 0.35 {
                vec![("pelvis", 1.0)]
            } else if t < 0.65 {
                let f = (t - 0.35) / 0.30;
                vec![("pelvis", 1.0 - f), ("spine_0", f)]
            } else {
                let f = (t - 0.65) / 0.35;
                vec![("spine_0", 1.0 - f), ("spine_1", f)]
            };
            let mut contour = SectionContour::default();
            if (4..=7).contains(&r) {
                // Prominent avian pectoral sternum keel & muscular flight-muscle shoulder flare.
                contour.ventral_keel = match wing_form {
                    WingForm::Soaring => 0.26,
                    WingForm::Passerine => 0.24,
                    WingForm::Waterfowl => 0.18,
                    WingForm::Ratite => 0.14,
                };
                contour.shoulder_flare = if flightless { 0.08 } else { 0.14 };
                contour.dorsal_crest = 0.06;
            } else if (1..=2).contains(&r) {
                contour.haunch_swell = if flightless { 0.22 } else { 0.12 };
            }
            if r == 3 {
                leg_belly_y = c[1] - ry_dn * (1.0 + contour.ventral_keel - 0.55 * contour.flank_tuck).max(0.15);
            }
            b.trunk_contoured(c, rx, ry_up, ry_dn, sq, "coat", "underside", &weights, "body", contour);
        }

        // S-curved neck rows 9..=12 (4 rows centered cleanly along the neck bone chain).
        let neck_r_base = match wing_form {
            WingForm::Ratite => (0.17 * body_w).max(0.022),
            WingForm::Waterfowl => (0.24 * body_w).max(0.012),
            WingForm::Soaring => (0.34 * body_w).max(0.014),
            WingForm::Passerine => (0.32 * body_w).max(0.010),
        };
        let neck_pts = [
            lerp3(neck_0_h, neck_1_h, 0.45),
            neck_1_h,
            neck_2_h,
            lerp3(neck_2_h, head_h, 0.72),
        ];
        let neck_scales = [1.22, 0.96, 0.88, 0.90];
        let neck_bones: [&[(&str, f64)]; 4] = [
            &[("spine_1", 0.35), ("neck_0", 0.65)],
            &[("neck_0", 0.45), ("neck_1", 0.55)],
            &[("neck_1", 0.40), ("neck_2", 0.60)],
            &[("neck_2", 0.55), ("head", 0.45)],
        ];
        for i in 0..4 {
            let nr = neck_r_base * neck_scales[i];
            let neck_role = if wing_form == WingForm::Ratite { "claw" } else { "coat" };
            let under_role = if wing_form == WingForm::Ratite { "claw" } else { "underside" };
            b.trunk(neck_pts[i], nr, 1.05 * nr, 0.95 * nr, 2.00, neck_role, under_role, neck_bones[i], "body");
        }

        // Cranium rows 13..=15 (3 rows: back skull, brow/eye plane, beak base).
        let head_r = (0.44 * head_l).max(0.008);
        let head_w_r = match wing_form {
            WingForm::Ratite => 0.88 * head_r,
            WingForm::Waterfowl => 0.92 * head_r,
            _ => 0.96 * head_r,
        };
        let h_back = lerp3(head_h, head_front, 0.15);
        let h_mid = lerp3(head_h, head_front, 0.58);
        let h_fore = head_front;
        b.trunk(h_back, 0.88 * head_w_r, 0.95 * head_r, 0.82 * head_r, 2.05, "coat", "underside", &[("neck_2", 0.20), ("head", 0.80)], "head");
        b.trunk(h_mid, head_w_r, 1.05 * head_r, 0.86 * head_r, 2.10, "coat", "underside", &[("head", 1.0)], "head");
        b.trunk(h_fore, 0.52 * head_w_r, 0.58 * head_r, 0.48 * head_r, 2.20, "coat", "claw", &[("head", 1.0)], "head");

        // --- 6. Species-varied openable beak folded into trunk rows 16..=18 (`b.mouth("jaw", ...)`) ---
        // Separated upper/lower beak halves + watertight closed oral cavity!
        let min_r = (0.003 * (body_l / 0.30).clamp(0.6, 4.0)).max(0.0022);
        match beak_form {
            BeakForm::Conical => {
                let br = (0.38 * head_r).max(0.005);
                b.trunk([0.0, h_fore[1] - 0.02 * beak_l, h_fore[2] + 0.36 * beak_l], (0.74 * br).max(min_r), (0.82 * br).max(min_r), (0.70 * br).max(min_r), 2.15, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.06 * beak_l, h_fore[2] + 0.72 * beak_l], (0.44 * br).max(min_r), (0.50 * br).max(min_r), (0.42 * br).max(min_r), 2.10, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.11 * beak_l, h_fore[2] + beak_l], (0.20 * br).max(min_r), (0.22 * br).max(min_r), (0.18 * br).max(min_r), 2.00, "claw", "claw", &[("head", 1.0)], "snout");
            }
            BeakForm::Hooked => {
                let br = (0.44 * head_r).max(0.006);
                b.trunk([0.0, h_fore[1] + 0.02 * beak_l, h_fore[2] + 0.36 * beak_l], (0.70 * br).max(min_r), (0.98 * br).max(min_r), (0.72 * br).max(min_r), 2.15, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.08 * beak_l, h_fore[2] + 0.72 * beak_l], (0.46 * br).max(min_r), (0.68 * br).max(min_r), (0.46 * br).max(min_r), 2.10, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.28 * beak_l, h_fore[2] + 0.96 * beak_l], (0.20 * br).max(min_r), (0.26 * br).max(min_r), (0.18 * br).max(min_r), 2.00, "claw", "claw", &[("head", 1.0)], "snout");
            }
            BeakForm::Flat => {
                let br = (0.46 * head_r).max(0.006);
                b.trunk([0.0, h_fore[1] - 0.07 * head_r, h_fore[2] + 0.35 * beak_l], (0.92 * br).max(min_r), (0.48 * br).max(min_r), (0.42 * br).max(min_r), 2.40, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.12 * head_r, h_fore[2] + 0.72 * beak_l], (0.96 * br).max(min_r), (0.36 * br).max(min_r), (0.32 * br).max(min_r), 2.45, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.14 * head_r, h_fore[2] + beak_l], (0.64 * br).max(min_r), (0.24 * br).max(min_r), (0.22 * br).max(min_r), 2.35, "claw", "claw", &[("head", 1.0)], "snout");
            }
            BeakForm::Broad => {
                let br = (0.44 * head_r).max(0.007);
                b.trunk([0.0, h_fore[1] - 0.05 * head_r, h_fore[2] + 0.35 * beak_l], (0.88 * br).max(min_r), (0.48 * br).max(min_r), (0.42 * br).max(min_r), 2.30, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.08 * head_r, h_fore[2] + 0.70 * beak_l], (0.66 * br).max(min_r), (0.34 * br).max(min_r), (0.30 * br).max(min_r), 2.25, "claw", "claw", &[("head", 1.0)], "snout");
                b.trunk([0.0, h_fore[1] - 0.10 * head_r, h_fore[2] + beak_l], (0.44 * br).max(min_r), (0.24 * br).max(min_r), (0.22 * br).max(min_r), 2.15, "claw", "claw", &[("head", 1.0)], "snout");
            }
        }
        b.mouth("jaw", 15, 18, 4, 0.22, "claw");

        // --- 7. Horizontal feathered tail fan (`Attach::End { front: false }`) ---
        let mut tail = BranchBuilder::end("tail", false, "tail", if flightless { "underside" } else { "coat" });
        let (fan_w, fan_t, droop) = match wing_form {
            WingForm::Soaring => (0.44 * tail_l, (0.06 * body_d).max(0.004), -0.06 * tail_l),
            WingForm::Passerine => (0.32 * tail_l, (0.06 * body_d).max(0.004), -0.08 * tail_l),
            WingForm::Waterfowl => (0.28 * tail_l, (0.08 * body_d).max(0.004), 0.04 * tail_l),
            WingForm::Ratite => (0.36 * body_w, (0.24 * body_d).max(0.015), -0.28 * tail_l),
        };
        tail.station([0.0, rump[1] + 0.25 * droop, rump[2] - 0.28 * tail_l], 0.55 * fan_w, 1.30 * fan_t, None, &[("pelvis", 0.35), ("tail", 0.65)])
            .station([0.0, rump[1] + 0.65 * droop, rump[2] - 0.68 * tail_l], 0.92 * fan_w, 0.90 * fan_t, None, &[("tail", 1.0)])
            .station([0.0, rump[1] + droop, rump[2] - tail_l], if flightless { 0.55 * fan_w } else { fan_w }, 0.45 * fan_t, None, &[("tail", 1.0)]);
        b.branch(tail);

        // --- 8. Mirrored swept feathered wings (`Attach::Patch` on upper chest shoulder, rows 5..7, col 2..3) ---
        let chord_lo = 0.08 * wingspan;
        let chord_hi = (0.48 * body_l).max(0.24 * wingspan).max(chord_lo);
        let mean_chord = (wing_area / wingspan.max(0.04)).clamp(chord_lo, chord_hi);
        let chord = if flightless { 0.42 * body_d } else { mean_chord };
        let mut wing = BranchBuilder::patch("wing", true, 5, 2, 2, 1, "body", "coat");
        if flightless {
            // Plumed vestigial folded wings hugging the flanks: parallel-transporting the shoulder
            // patch backward along -Z maps `ru` to lateral X thickness and `rv` to vertical height.
            let t0 = (0.12 * body_w).max(0.015);
            wing.station(lerp3(w_sh, w_el, 0.65), t0, 0.52 * chord, None, &[("spine_1", 0.25), ("wing_upper_l", 0.75)])
                .station(w_wr, 0.85 * t0, 0.58 * chord, None, &[("wing_upper_l", 0.40), ("wing_lower_l", 0.60)])
                .station(w_ti, 0.45 * t0, 0.32 * chord, Some("underside"), &[("wing_tip_l", 1.0)]);
        } else {
            let (mid_c, hand_c, tip_c) = match wing_form {
                WingForm::Soaring => (0.68, 0.52, 0.26),
                WingForm::Waterfowl => (0.58, 0.34, 0.11),
                WingForm::Passerine => (0.64, 0.44, 0.18),
                WingForm::Ratite => (0.50, 0.35, 0.15),
            };
            let t_base = (0.14 * chord).max(0.004);
            let w_mid_tip = lerp3(w_wr, w_ti, 0.52);
            wing.station_shaped(lerp3(w_sh, w_el, 0.55), 0.62 * chord, t_base, Some(0.48 * chord), Some(0.76 * chord), [0.0, 0.0], None, &[("spine_1", 0.25), ("wing_upper_l", 0.75)])
                .station_shaped(w_el, mid_c * chord, 0.78 * t_base, Some(0.52 * mid_c * chord), Some(1.18 * mid_c * chord), [0.0, 0.0], None, &[("wing_upper_l", 0.45), ("wing_lower_l", 0.55)])
                .station_shaped(w_wr, (0.86 * mid_c) * chord, 0.56 * t_base, Some(0.48 * mid_c * chord), Some(1.06 * mid_c * chord), [0.0, 0.0], None, &[("wing_lower_l", 0.45), ("wing_tip_l", 0.55)])
                .station(w_mid_tip, hand_c * chord, 0.36 * t_base, None, &[("wing_tip_l", 1.0)])
                .station(w_ti, tip_c * chord, 0.20 * t_base, None, &[("wing_tip_l", 1.0)]);
        }
        b.branch(wing);

        // --- 9. Mirrored 3-segment avian legs with 3 forward toes (`Attach::Patch` rows 2..4, col 5..7) ---
        let thigh_r = (0.24 * body_w).max(0.008);
        let shin_r = (0.14 * body_w).max(0.005);
        let tarsus_r = (0.068 * body_w).max(0.0035);
        let mut leg = BranchBuilder::patch("leg", true, 2, 5, 2, 2, "leg", "claw");
        let y_leg_exit = leg_belly_y - 0.01 * body_d;
        let thigh_mid = lerp3(hip, knee, 0.55);
        if knee[1] < y_leg_exit {
            let s0 = if thigh_mid[1] > y_leg_exit {
                let dy = (hip[1] - knee[1]).max(1e-6);
                let t = ((hip[1] - y_leg_exit) / dy).clamp(0.55, 0.90);
                lerp3(hip, knee, t)
            } else {
                thigh_mid
            };
            leg.station(s0, 1.05 * thigh_r, 0.90 * thigh_r, Some("coat"), &[("pelvis", 0.25), ("thigh_l", 0.75)])
                .station(knee, 0.85 * shin_r, 0.85 * shin_r, Some("coat"), &[("thigh_l", 0.45), ("shin_l", 0.55)]);
        } else {
            // Avian femur & knee tucked inside deep feathered pelvis (waterfowl/ratites):
            // emerge monotonically downward along `knee -> ankle` below `y_leg_exit`.
            let dy = (knee[1] - ankle[1]).max(1e-6);
            let t = ((knee[1] - y_leg_exit) / dy).clamp(0.15, 0.75);
            let s0 = lerp3(knee, ankle, t);
            leg.station(s0, 0.95 * thigh_r, 0.85 * thigh_r, Some("coat"), &[("pelvis", 0.20), ("thigh_l", 0.40), ("shin_l", 0.40)]);
        }
        leg.station(ankle, 1.05 * tarsus_r, 1.05 * tarsus_r, None, &[("shin_l", 0.45), ("tarsus_l", 0.55)])
            .station(lerp3(ankle, foot_j, 0.55), 0.90 * tarsus_r, 0.90 * tarsus_r, None, &[("tarsus_l", 1.0)])
            .station(foot_j, 1.15 * foot_rad, 0.90 * foot_rad, None, &[("foot_l", 1.0)])
            .digits(foot_l, toe_rad, 0.32, [0.0, 0.0, 1.0], Some("claw"), &[("foot_l", 1.0)]);
        b.branch(leg);

        // --- 10. Paired eye spheres (ratites carry proportionally large avian eyes) ---
        let eye_r = (if wing_form == WingForm::Ratite { 0.32 } else { 0.24 } * head_r).max(0.003);
        let eye_x = (0.78 * head_w_r).max(eye_r * 1.05);
        let eye_y = h_mid[1] + 0.18 * head_r;
        let eye_z = h_mid[2] + 0.14 * head_l;
        b.sphere("eye", "head", [eye_x, eye_y, eye_z], eye_r, [0.35, 0.05, 0.93], true, "head", "eye");

        w.body_plan(&b, "coat", &["coat", "underside", "claw", "eye"])?;

        // --- 11. Clips ---
        let spine_json = Json::arr([Json::from("spine_0"), Json::from("spine_1")]);
        // Pennycuick (1996, C3 §3): f = m^(3/8) * g^(1/2) * b^(-23/24) * S^(-1/3) * rho^(-3/8).
        let freq_hz = crate::draw::pow(mass_kg.max(1e-4), 3.0 / 8.0)
            * 9.81_f64.sqrt()
            * crate::draw::pow(wingspan.max(0.02), -23.0 / 24.0)
            * crate::draw::pow(wing_area.max(1e-4), -1.0 / 3.0)
            * crate::draw::pow(1.23, -3.0 / 8.0);

        if let Some(mot) = w.motion("fly") {
            if !flightless {
                let recovery = mot.preset.as_deref().unwrap_or("flexed");
                w.clip(Json::obj([
                    ("name", Json::from("fly")),
                    ("kind", Json::from("flap")),
                    ("mass_kg", ratio(mass_kg)),
                    ("wingspan", m(wingspan)),
                    ("wing_area", ratio(wing_area)),
                    ("recovery", Json::from(recovery)),
                    ("pelvis", Json::from("pelvis")),
                    ("spine", spine_json.clone()),
                    ("head", Json::from("head")),
                    ("tail", Json::from("tail")),
                    ("legs", legs_spec_json(None)),
                    ("tuck_legs", Json::from(true)),
                ]));
            }
        }

        if w.motion("glide").is_some() && !flightless {
            let (dihedral, bank) = if wing_form == WingForm::Soaring { (8.0, 14.0) } else { (5.0, 8.0) };
            w.clip(Json::obj([
                ("name", Json::from("glide")),
                ("kind", Json::from("glide")),
                ("duration", Json::from(2.4)),
                ("mass_kg", ratio(mass_kg)),
                ("dihedral", Json::from(dihedral)),
                ("bank", Json::from(bank)),
                ("pelvis", Json::from("pelvis")),
                ("head", Json::from("head")),
                ("tail", Json::from("tail")),
                ("legs", legs_spec_json(None)),
                ("tuck_legs", Json::from(true)),
            ]));
        }

        // Grounded bipedal gaits via Wave 0 `gait` (3-segment digitigrade IK + Froude similarity).
        for clip_name in ["walk", "hop", "run"] {
            if let Some(mot) = w.motion(clip_name) {
                let default_fr = match clip_name {
                    "hop" => 0.55,
                    "run" => 0.85,
                    _ => 0.16,
                };
                let fr = mot.froude.unwrap_or(default_fr);
                let mut o = vec![
                    ("name", Json::from(clip_name)),
                    ("kind", Json::from("gait")),
                    ("froude", ratio(fr)),
                    ("pelvis", Json::from("pelvis")),
                    ("spine", spine_json.clone()),
                    ("head", Json::from("head")),
                ];
                if let Some(pat) = &mot.pattern {
                    o.push(("pattern", Json::from(pat.as_str())));
                    o.push(("legs", legs_spec_json(None)));
                } else {
                    o.push(("legs", legs_spec_json(Some((0.0, 0.5)))));
                }
                let lift = if clip_name == "hop" {
                    (0.34 * hip_drop).max(0.055)
                } else {
                    (0.22 * hip_drop).max(0.045)
                };
                o.push(("lift", m(lift)));
                o.push(("bounce", m((0.028 * hip_drop).max(0.004))));
                w.clip(Json::obj(o));
            }
        }

        if w.motion("idle").is_some() {
            if flightless {
                // Ostrich wings are already sculpted folded at rest; standard grounded idle keeps feet planted.
                w.clip(Json::obj([
                    ("name", Json::from("idle")),
                    ("kind", Json::from("idle")),
                    ("duration", Json::from(2.6)),
                    ("pelvis", Json::from("pelvis")),
                    ("spine", spine_json.clone()),
                    ("head", Json::from("head")),
                    ("legs", legs_spec_json(Some((0.0, 0.5)))),
                    ("sway", m(0.012 * body_w)),
                    ("look", Json::from(14.0)),
                ]));
            } else {
                // Flighted birds fold wings cleanly into the C3 §5 Z-fold while standing planted.
                w.clip(Json::obj([
                    ("name", Json::from("idle")),
                    ("kind", Json::from("flap")),
                    ("duration", Json::from(2.4)),
                    ("fold", Json::from(1.0)),
                    ("wingspan", m(wingspan)),
                    ("pelvis", Json::from("pelvis")),
                    ("spine", spine_json.clone()),
                    ("head", Json::from("head")),
                    ("tail", Json::from("tail")),
                    ("legs", legs_spec_json(Some((0.0, 0.5)))),
                    ("tuck_legs", Json::from(false)),
                ]));
            }
        }

        if w.motion("attack").is_some() {
            w.clip(Json::obj([
                ("name", Json::from("attack")),
                ("kind", Json::from("swing")),
                ("duration", Json::from(0.55)),
                ("pelvis", Json::from("pelvis")),
                ("legs", legs_spec_json(Some((0.0, 0.5)))),
                ("windup_pose", Json::obj([
                    ("spine_0", Json::obj([("rot", Json::arr([Json::from(-12.0), Json::from(0.0), Json::from(0.0)]))])),
                    ("neck_0", Json::obj([("rot", Json::arr([Json::from(-18.0), Json::from(0.0), Json::from(0.0)]))])),
                    ("neck_1", Json::obj([("rot", Json::arr([Json::from(-14.0), Json::from(0.0), Json::from(0.0)]))])),
                    ("head", Json::obj([("rot", Json::arr([Json::from(-10.0), Json::from(0.0), Json::from(0.0)]))])),
                ])),
                ("strike_pose", Json::obj([
                    ("spine_0", Json::obj([("rot", Json::arr([Json::from(16.0), Json::from(0.0), Json::from(0.0)]))])),
                    ("neck_0", Json::obj([("rot", Json::arr([Json::from(24.0), Json::from(0.0), Json::from(0.0)]))])),
                    ("neck_1", Json::obj([("rot", Json::arr([Json::from(18.0), Json::from(0.0), Json::from(0.0)]))])),
                    ("head", Json::obj([("rot", Json::arr([Json::from(14.0), Json::from(0.0), Json::from(0.0)]))])),
                ])),
            ]));
        }

        if w.motion("hit").is_some() {
            w.clip(Json::obj([
                ("name", Json::from("hit")),
                ("kind", Json::from("recoil")),
                ("duration", Json::from(0.45)),
                ("pelvis", Json::from("pelvis")),
                ("legs", legs_spec_json(Some((0.0, 0.5)))),
                ("pose", Json::obj([
                    ("spine_0", Json::obj([("rot", Json::arr([Json::from(-16.0), Json::from(10.0), Json::from(0.0)]))])),
                    ("neck_0", Json::obj([("rot", Json::arr([Json::from(-18.0), Json::from(-8.0), Json::from(0.0)]))])),
                    ("head", Json::obj([("rot", Json::arr([Json::from(-12.0), Json::from(-10.0), Json::from(0.0)]))])),
                ])),
            ]));
        }

        if w.motion("death").is_some() {
            // Forward topple keeps spread wings horizontal instead of swinging a wingtip into y < 0.
            // With `curl: 0.0` and `drop: 0.0`, the beak/breast lowest point at `fall_deg` is exact,
            // landing within 0..1.5 cm of y = 0 (passing both `floating` and `ground_penetration`).
            let fall_deg = 68.0_f64;
            let (sf, cf) = dmath::sin_cos_f64(fall_deg.to_radians());
            let mut min_y_fallen = f64::INFINITY;
            for pt in [
                [0.0, h_fore[1] - bird_ground_y, h_fore[2] + beak_l],
                [0.0, h_mid[1] - head_r - bird_ground_y, h_mid[2]],
                [0.0, chest[1] - half_d - bird_ground_y, chest[2]],
                [0.0, foot_j[1] - bird_ground_y, foot_j[2]],
                [0.0, foot_j[1] - bird_ground_y, foot_j[2] + foot_l],
            ] {
                let y_f = pt[1] * cf - pt[2] * sf;
                if y_f < min_y_fallen {
                    min_y_fallen = y_f;
                }
            }
            let lie = (-min_y_fallen).max(0.0) + 0.005;
            w.clip(Json::obj([
                ("name", Json::from("death")),
                ("kind", Json::from("collapse")),
                ("style", Json::from("topple")),
                ("direction", Json::from("forward")),
                ("duration", Json::from(0.90)),
                ("pelvis", Json::from("pelvis")),
                ("spine", spine_json),
                ("head", Json::from("head")),
                ("legs", legs_spec_json(Some((0.0, 0.5)))),
                ("fall", Json::from(fall_deg)),
                ("curl", Json::from(0.0)),
                ("drop", Json::from(0.0)),
                ("lie", m(lie)),
            ]));
        }

        w.fact("wingspan", round(wingspan, Unit::Metre), "m");
        w.fact("leg_length", round(leg_l, Unit::Metre), "m");
        w.fact("pennycuick_hz", round(freq_hz, Unit::Ratio), "Hz");
        Ok(())
    }
}
