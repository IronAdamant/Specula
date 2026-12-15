//! `winged`: six-limb winged quadrupeds (`dragon`, `griffin`) and four-limb winged flyers
//! (`wyvern`, `bat`) (docs/design/EXEMPLARIA.md, Stage W; research C4, C10, R7-2D, C3).
//!
//! Geometry is emitted through [`BodyPlanBuilder`] (`"op": "body_plan"` + `"rig": {"body_plan": ...}`):
//! a single watertight mirrored body combining:
//! - `layout`: `six_limb` (4 three-segment digitigrade walking legs + 2 dorsal wings rooted on the
//!   upper chest — dorsal wing root is `own` per `EXEMPLARIA.md`) OR `four_limb` (2 digitigrade
//!   hind legs + 2 forelimb wings).
//! - `wing_style`: `membrane` (angular M-arch humerus/forearm/wrist knuckle + C4 Castillo-Figueroa
//!   2020 digit III/V scaled patagium) OR `feathered` (broad soaring avian wings).
//! - `head_style`: `draconic` (horned snouted reptile skull + openable `jaw`), `chiropteran`
//!   (cupped bat pinnae + muzzle + `jaw`), or `raptor` (hooked eagle beak + feathered ear tufts).
//!
//! Aerodynamic scaling enforces C4 §3/§5 wing loading `Q = M·g/S` and aspect ratio `AR = b²/S`
//! directly into wing chord and Pennycuick (1996) wingbeat frequency. Locomotion uses Wave 0
//! `"body": "auto"` `gait` (auto-detecting the 3-segment legs while ignoring `wing_*` bones),
//! `flap`, `glide`, grounded folded-wing `idle`, steep wing-assisted `launch` (C4 §4), `attack`,
//! `hit`, and `death`.

use specula_core::{dmath, Json};

use crate::draw::{pow, round, Specimen};
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, ratio, BodyPlanBuilder, BranchBuilder, SectionContour, Writing};

pub struct Winged;

/// The plan.
pub static PLAN: Winged = Winged;

/// Standard gravity (m/s²) used for C4 wing loading `Q = M * g / S` and Pennycuick frequency.
const G: f64 = 9.81;
/// Upper well-supported giant-flyer wing loading ceiling (Witton 2008 *Quetzalcoatlus* Table 4,
/// research C4 §3.2 and §5: 223.7 N/m²).
pub const C4_MAX_WING_LOADING: f64 = 223.7;

static SIZE: SizeDef = SizeDef {
    name: "body_length",
    unit: Unit::Metre,
    mean: 2.50,
    sd: 0.14,
    range: [0.03, 30.0],
    about: "trunk length from pelvis to chest front",
};

static NUMBERS: [NumberDef; 14] = [
    NumberDef { name: "body_depth", unit: Unit::Metre, share: 0.36, exponent: 1.0, traits: &[("build", 1.0)], range: [0.01, 20.0], about: "trunk vertical depth at the chest" },
    NumberDef { name: "body_width", unit: Unit::Metre, share: 0.32, exponent: 1.0, traits: &[("build", 1.0)], range: [0.01, 20.0], about: "trunk lateral breadth across the chest" },
    NumberDef { name: "neck_length", unit: Unit::Metre, share: 0.62, exponent: 1.0, traits: &[("neck", 1.0)], range: [0.008, 25.0], about: "neck length from chest front to skull base" },
    NumberDef { name: "head_length", unit: Unit::Metre, share: 0.35, exponent: 1.0, traits: &[("head", 1.0)], range: [0.008, 15.0], about: "head length from skull base to snout or beak tip" },
    NumberDef { name: "tail_length", unit: Unit::Metre, share: 1.25, exponent: 1.0, traits: &[("tail", 1.0)], range: [0.005, 45.0], about: "tail or uropatagium length behind the pelvis" },
    NumberDef { name: "leg_length", unit: Unit::Metre, share: 0.62, exponent: 1.0, traits: &[("legs", 1.0)], range: [0.01, 20.0], about: "standing walking leg length from hip to sole" },
    NumberDef { name: "wingspan", unit: Unit::Metre, share: 4.08, exponent: 1.0, traits: &[("wings", 1.0)], range: [0.08, 60.0], about: "tip-to-tip spread wingspan b (C4 3/5)" },
    NumberDef { name: "wing_area", unit: Unit::Ratio, share: 2.02, exponent: 2.0, traits: &[("wings", 1.0)], range: [0.002, 500.0], about: "projected wing planform area S in m2 (AR = b^2 / S)" },
    NumberDef { name: "mass_kg", unit: Unit::Ratio, share: 13.8, exponent: 3.0, traits: &[("build", 1.0)], range: [0.004, 1500.0], about: "body mass M in kg (drives C4 wing loading Q = Mg/S and Pennycuick wingbeat)" },
    NumberDef { name: "digit3_ratio", unit: Unit::Ratio, share: 2.03, exponent: 0.0, traits: &[], range: [0.80, 3.60], about: "hand-wing digit III / forearm ratio LD3/FL (Castillo-Figueroa 2020, C4 2.1)" },
    NumberDef { name: "digit5_ratio", unit: Unit::Ratio, share: 1.43, exponent: 0.0, traits: &[], range: [0.55, 2.20], about: "wrist-chord digit V / forearm ratio LD5/FL (Castillo-Figueroa 2020, C4 2.1)" },
    NumberDef { name: "horn_or_ear_length", unit: Unit::Metre, share: 0.26, exponent: 1.0, traits: &[("head", 1.0)], range: [0.004, 8.0], about: "horn sweep (draconic), pinna height (chiropteran), or ear-tuft length (raptor)" },
    NumberDef { name: "femur_share", unit: Unit::Ratio, share: 0.35, exponent: 0.0, traits: &[], range: [0.18, 0.48], about: "proximal leg segment share of leg length" },
    NumberDef { name: "metapodial_share", unit: Unit::Ratio, share: 0.24, exponent: 0.0, traits: &[], range: [0.14, 0.45], about: "metapodial/tarsus share of leg length (middle segment takes the remainder)" },
];

static TRAITS: [TraitDef; 6] = [
    TraitDef { name: "build", spread: 0.06, about: "trunk depth, breadth and body mass together" },
    TraitDef { name: "wings", spread: 0.06, about: "wingspan and wing area together" },
    TraitDef { name: "legs", spread: 0.04, about: "walking leg length" },
    TraitDef { name: "neck", spread: 0.06, about: "neck length" },
    TraitDef { name: "tail", spread: 0.07, about: "tail length" },
    TraitDef { name: "head", spread: 0.05, about: "skull and horn/ear length together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "coat", hint: "#6e2420", about: "primary scales, fur or dorsal feathers" },
    RoleDef { name: "underside", hint: "#c89c5e", about: "belly plates, patagium membrane or light chest plumage" },
    RoleDef { name: "claw", hint: "#2c2624", about: "horns, claws, beak, talons and tail barb" },
    RoleDef { name: "eye", hint: "#e8a820", about: "eyes" },
];

static OPTIONS: [OptionDef; 3] = [
    OptionDef { name: "layout", values: &["six_limb", "four_limb"], default: "six_limb", about: "limb arrangement: 4 legs + 2 dorsal wings (six_limb) or 2 hind legs + 2 forelimb wings (four_limb)" },
    OptionDef { name: "wing_style", values: &["membrane", "feathered"], default: "membrane", about: "membrane patagium with elongated digits II-V or feathered avian wings" },
    OptionDef { name: "head_style", values: &["draconic", "chiropteran", "raptor"], default: "draconic", about: "horned reptile skull + jaw, large-eared bat head, or hooked raptor beak + tufts" },
];

static MOTIONS: [MotionDef; 9] = [
    MotionDef { name: "walk", generator: "gait", patterns: &["lateral_walk", "biped_walk"], presets: &[], froude: true, about: "grounded walk using Wave 0 3-segment gait auto-detection (ignoring wing_* bones)" },
    MotionDef { name: "trot", generator: "gait", patterns: &["trot"], presets: &[], froude: true, about: "quadruped trot for six-limb winged creatures" },
    MotionDef { name: "fly", generator: "flap", patterns: &[], presets: &["flexed", "tip_reversal", "extended"], froude: false, about: "Pennycuick mass-scaled powered flapping flight" },
    MotionDef { name: "glide", generator: "glide", patterns: &[], presets: &[], froude: false, about: "soaring banking thermal glide" },
    MotionDef { name: "launch", generator: "leap", patterns: &[], presets: &[], froude: false, about: "steep wing-assisted take-off vault (C4 4)" },
    MotionDef { name: "idle", generator: "flap", patterns: &[], presets: &[], froude: false, about: "grounded standing idle with folded wings and alert breathing" },
    MotionDef { name: "attack", generator: "swing", patterns: &[], presets: &[], froude: false, about: "lunge bite or hooked-beak claw strike with wing flare" },
    MotionDef { name: "hit", generator: "recoil", patterns: &[], presets: &[], froude: false, about: "backward flinch recoil with wing mantle" },
    MotionDef { name: "death", generator: "collapse", patterns: &[], presets: &[], froude: false, about: "forward topple onto the ground" },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WingStyle {
    Membrane,
    Feathered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeadStyle {
    Draconic,
    Chiropteran,
    Raptor,
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn rot_pose(deg: [f64; 3]) -> Json {
    Json::obj([("rot", Json::arr(deg.map(Json::from)))])
}

/// Builds a 3-segment digitigrade leg branch (`P = 10` `2x3` patch with 4 horizontal clawed toes).
#[allow(clippy::too_many_arguments)]
fn build_leg_branch(
    name: &str,
    row_start: usize,
    joints: [[f64; 3]; 4],
    bones: [&str; 4],
    parent_bone: &str,
    radii: [f64; 4],
    foot_l: f64,
    toe_rad: f64,
    upper_role: &str,
    lower_role: &str,
    claw_role: &str,
) -> BranchBuilder {
    let [hip, knee, ankle, paw] = joints;
    let [b_up, b_lo, b_me, b_ft] = bones;
    let [r_up, r_lo, r_me, r_ft] = radii;
    let mut leg = BranchBuilder::patch(name, true, row_start, 4, 2, 3, "leg", lower_role);
    leg.station(lerp3(hip, knee, 0.55), 1.06 * r_up, 0.94 * r_up, Some(upper_role), &[(parent_bone, 0.25), (b_up, 0.75)])
        .station(knee, r_lo, r_lo, Some(upper_role), &[(b_up, 0.48), (b_lo, 0.52)])
        .station(lerp3(knee, ankle, 0.55), 0.86 * r_lo, 0.86 * r_lo, Some(lower_role), &[(b_lo, 1.0)])
        .station(ankle, 1.04 * r_me, 1.04 * r_me, Some(lower_role), &[(b_lo, 0.45), (b_me, 0.55)])
        .station(lerp3(ankle, paw, 0.55), 0.92 * r_me, 0.92 * r_me, Some(lower_role), &[(b_me, 1.0)])
        .station(paw, 1.18 * r_ft, 0.90 * r_ft, Some(lower_role), &[(b_ft, 1.0)])
        .station([paw[0], paw[1], paw[2] + 0.58 * foot_l], 1.12 * r_ft, 0.82 * r_ft, Some(lower_role), &[(b_ft, 1.0)])
        .digits(0.55 * foot_l, toe_rad, 0.24, [0.0, 0.0, 1.0], Some(claw_role), &[(b_ft, 1.0)]);
    leg
}

impl Plan for Winged {
    fn name(&self) -> &'static str {
        "winged"
    }
    fn about(&self) -> &'static str {
        "winged flyers and fantasy creatures: six-limb dragon/griffin and four-limb wyvern/bat with C4 wing scaling"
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
        let tail_l = spec.get("tail_length");
        let leg_l = spec.get("leg_length");
        let wingspan = spec.get("wingspan");
        let wing_area_raw = spec.get("wing_area");
        let mass_kg = spec.get("mass_kg");
        let d3_ratio = spec.get("digit3_ratio");
        let d5_ratio = spec.get("digit5_ratio");
        let crest_l = spec.get("horn_or_ear_length");
        let femur_sh = spec.get("femur_share");
        let meta_sh = spec.get("metapodial_share");
        let tibia_sh = (1.0 - femur_sh - meta_sh).max(0.15);

        let six_limb = spec.option("layout") != "four_limb";
        let wing_style = match spec.option("wing_style") {
            "feathered" => WingStyle::Feathered,
            _ => WingStyle::Membrane,
        };
        let head_style = match spec.option("head_style") {
            "chiropteran" => HeadStyle::Chiropteran,
            "raptor" => HeadStyle::Raptor,
            _ => HeadStyle::Draconic,
        };

        // --- 1. C4 §3/§5 aerodynamic scaling (wing loading Q = Mg/S & aspect ratio AR = b^2/S) ---
        // Never silently inflate `wing_area`: refuse nominal kinds that exceed Witton 2008's
        // 223.7 N/m2 giant-flyer ceiling, and explicitly flag any extreme seeded corner that does.
        let wing_area = wing_area_raw.max(0.002);
        let aspect_ratio = (wingspan * wingspan) / wing_area;
        let wing_loading = (mass_kg * G) / wing_area;
        if wing_loading > C4_MAX_WING_LOADING {
            if spec.seed.is_none() {
                return Err(Error::new(
                    "outside_plan",
                    "wing_area",
                    format!(
                        "nominal wing loading {wing_loading:.1} N/m2 exceeds C4 Witton 2008 giant-flyer ceiling {C4_MAX_WING_LOADING:.1} N/m2 (mass {mass_kg:.2} kg, wing_area {wing_area:.3} m2; increase wing_area or reduce mass_kg)"
                    ),
                ));
            }
            w.fact("wing_loading_over_c4_ceiling", wing_loading - C4_MAX_WING_LOADING, "N/m2");
        }
        let freq_hz = pow(mass_kg.max(1e-4), 3.0 / 8.0)
            * G.sqrt()
            * pow(wingspan.max(0.05), -23.0 / 24.0)
            * pow(wing_area.max(1e-4), -1.0 / 3.0)
            * pow(1.23, -3.0 / 8.0);

        let half_w = 0.5 * body_w;
        let half_d = 0.5 * body_d;

        // --- 2. 3-segment digitigrade leg kinematics (exact unit segment lengths matching `leg_length`,
        //        all paws sharing exact sole height `foot_y`) ---
        let unit2 = |dz: f64, dy: f64| {
            let l = (dz * dz + dy * dy).sqrt().max(1e-6);
            (dz / l, dy / l)
        };
        let unit3 = |v: [f64; 3]| -> [f64; 3] {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let step3 = |p: [f64; 3], dir: [f64; 3], len: f64| -> [f64; 3] {
            [p[0] + dir[0] * len, p[1] + dir[1] * len, p[2] + dir[2] * len]
        };
        let l_fe = leg_l * femur_sh;
        let l_ti = leg_l * tibia_sh;
        let l_ta = leg_l * meta_sh;
        let (f_dir, ti_dir, ta_dir) = if six_limb {
            (unit2(0.28, -0.96), unit2(-0.42, -0.91), unit2(0.18, -0.98))
        } else {
            (unit2(0.62, -0.78), unit2(-0.34, -0.94), unit2(0.20, -0.98))
        };
        let (dz_fe, dy_fe) = (f_dir.0 * l_fe, f_dir.1 * l_fe);
        let (dz_ti, dy_ti) = (ti_dir.0 * l_ti, ti_dir.1 * l_ti);
        let (dz_ta, dy_ta) = (ta_dir.0 * l_ta, ta_dir.1 * l_ta);
        let foot_rad = (0.068 * body_w).max(0.004);
        let toe_rad = (0.58 * foot_rad).max(0.0028);
        let foot_l = (0.36 * l_ta).clamp(0.03 * body_l, 0.22 * body_l);
        let foot_y = foot_rad + 0.004;
        let hip_drop = -(dy_fe + dy_ti + dy_ta);
        let hip_y = foot_y + hip_drop;
        let hip_x = (if six_limb { 0.43 * body_w } else { 0.36 * body_w }).max(0.014);
        let net_leg_dz = dz_fe + dz_ti + dz_ta;
        let hip_z = if six_limb { -0.36 * body_l } else { -0.06 * body_l - 0.5 * net_leg_dz };

        let h_hip = [hip_x, hip_y, hip_z];
        let h_knee = [hip_x, h_hip[1] + dy_fe, h_hip[2] + dz_fe];
        let h_ankle = [hip_x, h_knee[1] + dy_ti, h_knee[2] + dz_ti];
        let h_paw = [hip_x, h_ankle[1] + dy_ta, h_ankle[2] + dz_ta];
        let h_tip = [hip_x, h_paw[1], h_paw[2] + foot_l];

        // Six-limb forelegs share exact ground height `foot_y` AND exact 3D bone sum `== leg_l`.
        let f_sh_x = (0.45 * body_w).max(0.015);
        let f_sh_y = (hip_y + 0.02 * body_d).min(foot_y + 0.99 * leg_l);
        let f_sh_z = 0.30 * body_l;
        let fore_drop = (f_sh_y - foot_y).max(1e-4);
        let r_fore = leg_l / fore_drop;
        let k_bend = (r_fore * r_fore - 1.0).max(0.01).sqrt();
        let dy_hu = 0.34 * fore_drop;
        let dy_ra = 0.44 * fore_drop;
        let dy_mc = 0.22 * fore_drop;
        let f_sh = [f_sh_x, f_sh_y, f_sh_z];
        let f_el = [f_sh_x, f_sh[1] - dy_hu, f_sh[2] - k_bend * dy_hu];
        let f_wr = [f_sh_x, f_el[1] - dy_ra, f_el[2] + k_bend * dy_ra];
        let f_paw = [f_sh_x, f_wr[1] - dy_mc, f_wr[2] + k_bend * dy_mc];
        let f_tip = [f_paw[0], f_paw[1], f_paw[2] + foot_l];

        // --- 3. Torso, curved neck, skull & snout/beak centerline ---
        let torso_pitch_deg: f64 = if six_limb {
            4.0
        } else if head_style == HeadStyle::Chiropteran {
            30.0
        } else {
            24.0
        };
        let (sp, cp) = dmath::sin_cos_f64(torso_pitch_deg.to_radians());
        let pelvis_c = [0.0, hip_y + 0.14 * body_d, hip_z];
        let rump = [0.0, pelvis_c[1] - 0.22 * body_l * sp, pelvis_c[2] - 0.22 * body_l * cp];
        let chest_c = [0.0, pelvis_c[1] + 0.78 * body_l * sp, pelvis_c[2] + 0.78 * body_l * cp];
        let spine_c = lerp3(pelvis_c, chest_c, 0.42);
        let chest_bone_h = lerp3(pelvis_c, chest_c, 0.72);

        let (n1_z, n1_y, n2_z, n2_y) = match head_style {
            HeadStyle::Draconic => (0.48, 0.56, 0.62, 0.42),
            HeadStyle::Chiropteran => (0.60, 0.45, 0.72, 0.28),
            HeadStyle::Raptor => (0.38, 0.62, 0.54, 0.48),
        };
        let (u1z, u1y) = unit2(n1_z, n1_y);
        let (u2z, u2y) = unit2(n2_z, n2_y);
        let neck_0_h = [0.0, chest_c[1] + 0.06 * body_d, chest_c[2] - 0.02 * body_l];
        let neck_1_h = [0.0, neck_0_h[1] + 0.52 * neck_l * u1y, neck_0_h[2] + 0.52 * neck_l * u1z];
        let head_h = [0.0, neck_1_h[1] + 0.48 * neck_l * u2y, neck_1_h[2] + 0.48 * neck_l * u2z];

        // Total skull + snout + beak length equals `head_length` for all three head styles.
        let (cranium_l, snout_l, beak_l) = match head_style {
            HeadStyle::Draconic => (0.36 * head_l, 0.64 * head_l, 0.0),
            HeadStyle::Chiropteran => (0.52 * head_l, 0.48 * head_l, 0.0),
            HeadStyle::Raptor => (0.40 * head_l, 0.22 * head_l, 0.38 * head_l),
        };
        let head_mid = [0.0, head_h[1] + 0.04 * head_l, head_h[2] + cranium_l];
        let snout_tip = [0.0, head_mid[1] - 0.04 * head_l, head_mid[2] + snout_l];

        // --- 4. Wing joint layout (dorsal chest root for six_limb is `own` per EXEMPLARIA.md) ---
        let sh_x = if six_limb { 0.72 * half_w } else { 0.88 * half_w };
        let sh_y = if six_limb { chest_c[1] + 0.44 * half_d } else { chest_c[1] + 0.14 * half_d };
        let sh_z = chest_c[2] - 0.22 * body_l;
        let wing_half = (0.5 * wingspan - sh_x).max(0.45 * body_l);

        let (w_sh, w_el, w_wr, w_ti) = match wing_style {
            WingStyle::Membrane => {
                // Exact unit-direction M-arch preserving BOTH tip-to-tip `wingspan` (`2*w_ti[0]`)
                // AND exact C4 §2.1 `|wing_tip| / |wing_lower| == digit3_ratio` (LD3/FL).
                let total = 0.74 + 1.0 + d3_ratio;
                let up_sh = 0.74 / total;
                let lo_sh = 1.0 / total;
                let tip_sh = d3_ratio / total;
                let d1 = unit3([1.0, 0.08, -0.32]);
                let d2 = unit3([1.0, 0.22, 0.36]);
                let d3 = unit3([1.0, -0.05, -0.30]);
                let x_proj = up_sh * d1[0] + lo_sh * d2[0] + tip_sh * d3[0];
                let arm_sum = wing_half / x_proj.max(0.5);
                let p0 = [sh_x, sh_y, sh_z];
                let p1 = step3(p0, d1, up_sh * arm_sum);
                let p2 = step3(p1, d2, lo_sh * arm_sum);
                let p3 = step3(p2, d3, tip_sh * arm_sum);
                (p0, p1, p2, p3)
            }
            WingStyle::Feathered => {
                // Broad soaring eagle wing shares (Wang et al. 2011, C3 §1.2) with unit-length
                // gentle sweep so bone sum == `wing_half` and tip-to-tip span stays within 0.6%.
                let d1 = unit3([1.0, 0.06, -0.05]);
                let d2 = unit3([1.0, 0.04, -0.07]);
                let d3 = unit3([1.0, 0.0, -0.12]);
                let p0 = [sh_x, sh_y, sh_z];
                let p1 = step3(p0, d1, 0.28 * wing_half);
                let p2 = step3(p1, d2, 0.33 * wing_half);
                let p3 = step3(p2, d3, 0.39 * wing_half);
                (p0, p1, p2, p3)
            }
        };

        // --- 5. Tail 3-bone centerline (exact 3D length sum == `tail_length`, kept above y = 0) ---
        let tail_y_floor = foot_y + 0.22 * body_d;
        let tail_step = |p: [f64; 3], slope_y: f64, seg_len: f64| -> [f64; 3] {
            let max_drop = ((p[1] - tail_y_floor).max(0.0) / seg_len.max(1e-6)).min(0.65);
            let sy = slope_y.clamp(-max_drop, 0.45);
            let (uz, uy) = unit2(-1.0, sy);
            [0.0, p[1] + seg_len * uy, p[2] + seg_len * uz]
        };
        let t1 = tail_step(rump, -0.22, 0.33 * tail_l);
        let t2 = tail_step(t1, -0.24, 0.34 * tail_l);
        let t3_slope = match head_style {
            HeadStyle::Draconic => 0.16,
            HeadStyle::Chiropteran => -0.10,
            HeadStyle::Raptor => -0.16,
        };
        let t3 = tail_step(t2, t3_slope, 0.33 * tail_l);

        // --- 6. Build BodyPlanBuilder (mirrored across X = 0, subdiv = 1) ---
        let mut b = BodyPlanBuilder::new(&spec.kind).subdiv(1);
        let sole_factor = if six_limb { 0.929 } else if head_style == HeadStyle::Chiropteran { 0.855 } else { 0.895 };
        let winged_ground_y = round((foot_y - sole_factor * foot_rad).max(0.0005), Unit::Metre);
        b.ground_y(winged_ground_y);

        // Spine, neck, head, jaw and tail bones.
        b.bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.0, 0.18 * body_l], false, "body");
        b.bone("pelvis", Some("root"), pelvis_c, spine_c, false, "body");
        b.bone("spine", Some("pelvis"), spine_c, chest_bone_h, false, "body");
        b.bone("chest", Some("spine"), chest_bone_h, neck_0_h, false, "body");
        b.bone("neck_0", Some("chest"), neck_0_h, neck_1_h, false, "body");
        b.bone("neck_1", Some("neck_0"), neck_1_h, head_h, false, "body");
        b.bone("head", Some("neck_1"), head_h, [0.0, snout_tip[1], snout_tip[2] + beak_l], false, "head");
        let head_r_bone = if head_style == HeadStyle::Raptor {
            (0.29 * head_l).max(0.008)
        } else {
            (0.36 * head_l).max(0.008)
        };
        if head_style == HeadStyle::Raptor {
            let jaw_h = [0.0, snout_tip[1] - 0.24 * head_r_bone, snout_tip[2] - 0.14 * head_l];
            let jaw_t = [0.0, snout_tip[1] - 0.08 * beak_l - 0.135 * head_r_bone, snout_tip[2] + 0.72 * beak_l];
            b.bone("jaw", Some("head"), jaw_h, jaw_t, false, "head");
        } else if head_style == HeadStyle::Chiropteran {
            let jh_b = lerp3(head_mid, snout_tip, 0.22);
            let jt_b = lerp3(head_mid, snout_tip, 0.78);
            let jaw_h = [0.0, jh_b[1] - 0.42 * head_r_bone, jh_b[2]];
            let jaw_t = [0.0, jt_b[1] - 0.30 * head_r_bone, jt_b[2]];
            b.bone("jaw", Some("head"), jaw_h, jaw_t, false, "head");
        } else {
            let jt_b = lerp3(head_mid, snout_tip, 0.78);
            let jaw_h = [0.0, head_mid[1] - 0.48 * head_r_bone, head_mid[2] - 0.04 * head_l];
            let jaw_t = [0.0, jt_b[1] - 0.35 * head_r_bone, jt_b[2]];
            b.bone("jaw", Some("head"), jaw_h, jaw_t, false, "head");
        }
        b.bone("tail_0", Some("pelvis"), rump, t1, false, "tail");
        b.bone("tail_1", Some("tail_0"), t1, t2, false, "tail");
        b.bone("tail_2", Some("tail_1"), t2, t3, false, "tail");

        // 3-segment mirrored wings (auto-detected by `flap`/`glide`, ignored by `gait` `"body": "auto"`).
        b.bone("wing_upper_l", Some("chest"), w_sh, w_el, true, "body");
        b.bone("wing_lower_l", Some("wing_upper_l"), w_el, w_wr, true, "body");
        b.bone("wing_tip_l", Some("wing_lower_l"), w_wr, w_ti, true, "body");

        // 3-segment mirrored walking legs (auto-detected cleanly by Wave 0 `gait` `"body": "auto"`).
        if six_limb {
            b.bone("front_upper_l", Some("chest"), f_sh, f_el, true, "leg");
            b.bone("front_lower_l", Some("front_upper_l"), f_el, f_wr, true, "leg");
            b.bone("front_metacarpal_l", Some("front_lower_l"), f_wr, f_paw, true, "leg");
            b.bone("front_paw_l", Some("front_metacarpal_l"), f_paw, f_tip, true, "leg");

            b.bone("hind_upper_l", Some("pelvis"), h_hip, h_knee, true, "leg");
            b.bone("hind_lower_l", Some("hind_upper_l"), h_knee, h_ankle, true, "leg");
            b.bone("hind_metatarsal_l", Some("hind_lower_l"), h_ankle, h_paw, true, "leg");
            b.bone("hind_paw_l", Some("hind_metatarsal_l"), h_paw, h_tip, true, "leg");
        } else {
            b.bone("thigh_l", Some("pelvis"), h_hip, h_knee, true, "leg");
            b.bone("shin_l", Some("thigh_l"), h_knee, h_ankle, true, "leg");
            b.bone("tarsus_l", Some("shin_l"), h_ankle, h_paw, true, "leg");
            b.bone("foot_l", Some("tarsus_l"), h_paw, h_tip, true, "leg");
        }

        // --- 7. Trunk stations (18 rows: 0..=8 torso, 9..=11 neck, 12..=13 cranium, 14..=17 snout) ---
        let griffin_split = six_limb && head_style == HeadStyle::Raptor;
        let torso_prof: [(f64, f64, f64, f64, f64); 9] = [
            (0.00, 0.56, 0.58, 0.52, 2.0), // r0 rump / tail root
            (0.12, 0.88, 0.84, 0.82, 2.2), // r1 pelvis back
            (0.24, 0.94, 0.90, 0.88, 2.2), // r2 pelvis mid (hind leg patch r1..3)
            (0.36, 0.84, 0.82, 0.78, 2.1), // r3 pelvis front
            (0.49, 0.76, 0.78, 0.72, 2.1), // r4 athletic waist
            (0.62, 0.94, 0.94, 0.98, 2.3), // r5 rear ribcage (wing patch r5..7)
            (0.75, 1.04, 1.02, 1.10, 2.4), // r6 deep chest (front leg patch r6..8)
            (0.88, 1.00, 0.98, 1.06, 2.3), // r7 front chest
            (1.00, 0.80, 0.80, 0.84, 2.1), // r8 chest-neck collar
        ];
        for (r, &(t, rx_f, ry_u_f, ry_d_f, sq)) in torso_prof.iter().enumerate() {
            let c = lerp3(rump, chest_c, t);
            let waist_full = if head_style == HeadStyle::Chiropteran && r == 4 { 1.18 } else { 1.0 };
            let rx = (half_w * rx_f * waist_full).max(0.006);
            let ry_u = (half_d * ry_u_f * waist_full).max(0.006);
            let ry_d = (half_d * ry_d_f * waist_full).max(0.006);
            let weights: Vec<(&str, f64)> = match r {
                0 => vec![("pelvis", 0.70), ("tail_0", 0.30)],
                1..=2 => vec![("pelvis", 1.0)],
                3 => vec![("pelvis", 0.65), ("spine", 0.35)],
                4 => vec![("pelvis", 0.25), ("spine", 0.75)],
                5 => vec![("spine", 0.45), ("chest", 0.55)],
                6..=7 => vec![("chest", 1.0)],
                _ => vec![("chest", 0.70), ("neck_0", 0.30)],
            };
            let top_role = if griffin_split && r >= 6 { "underside" } else { "coat" };
            let mut contour = SectionContour::default();
            match r {
                1..=2 => {
                    contour.haunch_swell = if griffin_split { 0.24 } else if head_style == HeadStyle::Draconic { 0.16 } else { 0.10 };
                    if head_style == HeadStyle::Draconic {
                        contour.dorsal_crest = 0.16;
                    }
                }
                4 => {
                    contour.flank_tuck = if head_style == HeadStyle::Chiropteran { 0.08 } else { 0.22 };
                    if head_style == HeadStyle::Draconic {
                        contour.dorsal_crest = 0.18;
                    }
                }
                5..=7 => {
                    contour.ventral_keel = if griffin_split { 0.24 } else if head_style == HeadStyle::Draconic { 0.22 } else { 0.18 };
                    contour.shoulder_flare = if head_style == HeadStyle::Chiropteran { 0.12 } else { 0.18 };
                    contour.dorsal_crest = if head_style == HeadStyle::Draconic { 0.20 } else if griffin_split { 0.10 } else { 0.06 };
                }
                _ => {}
            }
            b.trunk_contoured(c, rx, ry_u, ry_d, sq, top_role, "underside", &weights, "body", contour);
        }

        // Neck rows 9..=11.
        let neck_r = match head_style {
            HeadStyle::Draconic => (0.34 * body_w).max(0.012),
            HeadStyle::Chiropteran => (0.40 * body_w).max(0.008),
            HeadStyle::Raptor => (0.36 * body_w).max(0.012),
        };
        let neck_role_top = if griffin_split { "underside" } else { "coat" };
        type NeckStation<'a> = ([f64; 3], f64, &'a [(&'a str, f64)]);
        let neck_stations: [NeckStation<'_>; 3] = [
            (lerp3(neck_0_h, neck_1_h, 0.35), 1.15, &[("chest", 0.30), ("neck_0", 0.70)]),
            (neck_1_h, 0.94, &[("neck_0", 0.45), ("neck_1", 0.55)]),
            (lerp3(neck_1_h, head_h, 0.80), 0.88, &[("neck_1", 0.60), ("head", 0.40)]),
        ];
        for (pt, sc, wgts) in neck_stations {
            let nr = neck_r * sc;
            b.trunk(pt, nr, 1.08 * nr, 0.96 * nr, 2.1, neck_role_top, "underside", wgts, "body");
        }

        // Cranium rows 12..=13.
        let head_r = if head_style == HeadStyle::Raptor {
            (0.29 * head_l).max(0.008)
        } else {
            (0.36 * head_l).max(0.008)
        };
        let head_w_r = match head_style {
            HeadStyle::Draconic => 0.92 * head_r,
            HeadStyle::Chiropteran => 1.04 * head_r,
            HeadStyle::Raptor => 0.96 * head_r,
        };
        let h_back = lerp3(head_h, head_mid, 0.25);
        let h_brow = lerp3(head_h, head_mid, 0.82);
        b.trunk(h_back, 0.92 * head_w_r, 0.98 * head_r, 0.84 * head_r, 2.2, neck_role_top, "underside", &[("neck_1", 0.20), ("head", 0.80)], "head");
        b.trunk(h_brow, head_w_r, 1.06 * head_r, 0.88 * head_r, 2.3, neck_role_top, "underside", &[("head", 1.0)], "head");

        // Snout / face rows 14..=17.
        let snout_t = [0.22, 0.50, 0.78, 1.00];
        let snout_w = match head_style {
            HeadStyle::Draconic => [0.76, 0.60, 0.46, 0.30],
            HeadStyle::Chiropteran => [0.78, 0.58, 0.40, 0.24],
            HeadStyle::Raptor => [0.80, 0.66, 0.52, 0.38],
        };
        let snout_d = match head_style {
            HeadStyle::Draconic => [0.76, 0.62, 0.50, 0.34],
            HeadStyle::Chiropteran => [0.74, 0.56, 0.42, 0.28],
            HeadStyle::Raptor => [0.84, 0.70, 0.56, 0.42],
        };
        for i in 0..4 {
            let pt = lerp3(head_mid, snout_tip, snout_t[i]);
            let bot_role = if head_style == HeadStyle::Chiropteran && i == 3 { "claw" } else { "underside" };
            b.trunk(pt, snout_w[i] * head_w_r, snout_d[i] * head_r, 0.92 * snout_d[i] * head_r, 2.3, neck_role_top, bot_role, &[("head", 1.0)], "snout");
        }
        if head_style == HeadStyle::Draconic {
            b.mouth("jaw", 14, 17, 5, 0.34, "claw");
        } else if head_style == HeadStyle::Chiropteran {
            b.mouth("jaw", 15, 17, 5, 0.26, "claw");
        }

        // --- 8. Raptor hooked beak folded into trunk rows 18..=20 with separated jaw/beak & oral cavity ---
        if head_style == HeadStyle::Raptor {
            let br = (0.44 * head_r).max(0.006);
            let min_r = (0.003 * (body_l / 0.80).clamp(0.5, 4.0)).max(0.0025);
            b.trunk([0.0, snout_tip[1] + 0.02 * beak_l, snout_tip[2] + 0.36 * beak_l], (0.70 * br).max(min_r), (0.98 * br).max(min_r), (0.72 * br).max(min_r), 2.15, "claw", "claw", &[("head", 1.0)], "snout");
            b.trunk([0.0, snout_tip[1] - 0.08 * beak_l, snout_tip[2] + 0.72 * beak_l], (0.46 * br).max(min_r), (0.68 * br).max(min_r), (0.46 * br).max(min_r), 2.10, "claw", "claw", &[("head", 1.0)], "snout");
            b.trunk([0.0, snout_tip[1] - 0.28 * beak_l, snout_tip[2] + 0.96 * beak_l], (0.20 * br).max(min_r), (0.26 * br).max(min_r), (0.18 * br).max(min_r), 2.00, "claw", "claw", &[("head", 1.0)], "snout");
            b.mouth("jaw", 17, 20, 4, 0.22, "claw");
        }

        // --- 9. Tail / uropatagium (`Attach::End { front: false }`) ---
        let mut tail = BranchBuilder::end(
            "tail",
            false,
            "tail",
            if head_style == HeadStyle::Chiropteran { "underside" } else { "coat" },
        );
        match head_style {
            HeadStyle::Draconic => {
                // Muscular dragon/wyvern tail flaring into a spade/barbed tip in `claw` role.
                let tr = (0.28 * body_w).max(0.010);
                let spade_w = if six_limb { 1.35 * tr } else { 1.65 * tr };
                tail.station(lerp3(rump, t1, 0.60), 0.95 * tr, 0.95 * tr, None, &[("pelvis", 0.30), ("tail_0", 0.70)])
                    .station(t1, 0.76 * tr, 0.78 * tr, None, &[("tail_0", 0.55), ("tail_1", 0.45)])
                    .station(t2, 0.52 * tr, 0.54 * tr, None, &[("tail_1", 0.50), ("tail_2", 0.50)])
                    .station(lerp3(t2, t3, 0.52), 0.36 * tr, 0.36 * tr, None, &[("tail_2", 1.0)])
                    .station(lerp3(t2, t3, 0.80), spade_w, 0.32 * tr, Some("claw"), &[("tail_2", 1.0)])
                    .station(t3, 0.14 * tr, 0.14 * tr, Some("claw"), &[("tail_2", 1.0)]);
            }
            HeadStyle::Chiropteran => {
                // Broad flat triangular bat uropatagium stretching between the hind legs.
                let uw = (0.72 * body_w).max(0.012);
                let ut = (0.14 * body_d).max(0.004);
                tail.station(t1, 0.95 * uw, 1.20 * ut, Some("underside"), &[("pelvis", 0.35), ("tail_0", 0.65)])
                    .station(t2, 0.78 * uw, 0.80 * ut, Some("underside"), &[("tail_1", 1.0)])
                    .station(t3, 0.24 * uw, 0.45 * ut, Some("underside"), &[("tail_2", 1.0)]);
            }
            HeadStyle::Raptor => {
                // Slender feline lion tail ending in a plump bushy tuft (`claw` accent).
                let tr = (0.14 * body_w).max(0.008);
                tail.station(t1, 0.95 * tr, 0.95 * tr, None, &[("pelvis", 0.25), ("tail_0", 0.75)])
                    .station(t2, 0.72 * tr, 0.72 * tr, None, &[("tail_1", 1.0)])
                    .station(lerp3(t2, t3, 0.62), 0.68 * tr, 0.68 * tr, None, &[("tail_2", 1.0)])
                    .station(lerp3(t2, t3, 0.84), 1.75 * tr, 1.65 * tr, Some("claw"), &[("tail_2", 1.0)])
                    .station(t3, 0.45 * tr, 0.45 * tr, Some("claw"), &[("tail_2", 1.0)]);
            }
        }
        b.branch(tail);

        // --- 10. Swept wings (`Attach::Patch`, dorsal cols 1..3 for six_limb; lateral 2..4 for four_limb) ---
        let chord_lo = 0.08 * wingspan;
        let chord_hi = (0.36 * wingspan).max(0.55 * body_l).max(chord_lo);
        let mean_chord = (wing_area / wingspan.max(0.05)).clamp(chord_lo, chord_hi);
        let wing_col = if six_limb { 1 } else { 2 };
        let mut wing = BranchBuilder::patch("wing", true, 5, wing_col, 2, 2, "body", "coat");
        match wing_style {
            WingStyle::Membrane => {
                // Digit V chord fullness factor from C4 Castillo-Figueroa 2020 (LD5/FL).
                let d5_scale = (d5_ratio / 1.43).clamp(0.74, 1.28);
                let c_arm = 0.58 * mean_chord * d5_scale;
                let c_wrist = 0.74 * mean_chord * d5_scale;
                let c_d4 = 0.56 * mean_chord * d5_scale;
                let c_d3 = 0.26 * mean_chord;
                let thick = (0.11 * mean_chord).max(0.004);
                let w_hand_mid = lerp3(w_wr, w_ti, 0.40);
                let w_hand_out = lerp3(w_wr, w_ti, 0.76);
                wing.station_shaped(lerp3(w_sh, w_el, 0.55), 0.52 * c_arm, thick, Some(0.40 * c_arm), Some(0.66 * c_arm), [0.0, 0.0], Some("coat"), &[("chest", 0.25), ("wing_upper_l", 0.75)])
                    .station_shaped(w_el, c_arm, 0.78 * thick, Some(0.55 * c_arm), Some(1.22 * c_arm), [0.0, 0.0], Some("coat"), &[("wing_upper_l", 0.45), ("wing_lower_l", 0.55)])
                    .station_shaped(w_wr, c_wrist, 0.56 * thick, Some(0.50 * c_wrist), Some(1.18 * c_wrist), [0.0, 0.0], Some("underside"), &[("wing_lower_l", 0.45), ("wing_tip_l", 0.55)])
                    .station(w_hand_mid, c_d4, 0.34 * thick, Some("underside"), &[("wing_tip_l", 1.0)])
                    .station(w_hand_out, c_d3, 0.22 * thick, Some("underside"), &[("wing_tip_l", 1.0)])
                    .station(w_ti, 0.08 * mean_chord, 0.14 * thick, Some("coat"), &[("wing_tip_l", 1.0)]);
            }
            WingStyle::Feathered => {
                let thick = (0.14 * mean_chord).max(0.005);
                let w_mid_tip = lerp3(w_wr, w_ti, 0.52);
                wing.station_shaped(lerp3(w_sh, w_el, 0.55), 0.62 * mean_chord, thick, Some(0.46 * mean_chord), Some(0.78 * mean_chord), [0.0, 0.0], Some("coat"), &[("chest", 0.25), ("wing_upper_l", 0.75)])
                    .station_shaped(w_el, 0.70 * mean_chord, 0.78 * thick, Some(0.52 * mean_chord), Some(0.88 * mean_chord), [0.0, 0.0], Some("coat"), &[("wing_upper_l", 0.45), ("wing_lower_l", 0.55)])
                    .station_shaped(w_wr, 0.62 * mean_chord, 0.56 * thick, Some(0.46 * mean_chord), Some(0.76 * mean_chord), [0.0, 0.0], Some("underside"), &[("wing_lower_l", 0.45), ("wing_tip_l", 0.55)])
                    .station(w_mid_tip, 0.50 * mean_chord, 0.36 * thick, Some("underside"), &[("wing_tip_l", 1.0)])
                    .station(w_ti, 0.24 * mean_chord, 0.20 * thick, Some("underside"), &[("wing_tip_l", 1.0)]);
            }
        }
        b.branch(wing);

        // --- 11. Mirrored walking legs (4 on six_limb, 2 on four_limb) ---
        let h_up_r = (0.24 * body_w).max(0.007);
        let h_lo_r = (0.15 * body_w).max(0.005);
        let h_me_r = (0.088 * body_w).max(0.0038);
        if six_limb {
            let fore_upper_role = if griffin_split { "underside" } else { "coat" };
            let fore_lower_role = if griffin_split { "claw" } else { "coat" };
            let f_up_r = (0.21 * body_w).max(0.007);
            let f_lo_r = (0.13 * body_w).max(0.005);
            let f_me_r = (0.084 * body_w).max(0.0038);
            b.branch(build_leg_branch(
                "front_leg",
                6,
                [f_sh, f_el, f_wr, f_paw],
                ["front_upper_l", "front_lower_l", "front_metacarpal_l", "front_paw_l"],
                "chest",
                [f_up_r, f_lo_r, f_me_r, foot_rad],
                foot_l,
                toe_rad,
                fore_upper_role,
                fore_lower_role,
                "claw",
            ));
            b.branch(build_leg_branch(
                "hind_leg",
                1,
                [h_hip, h_knee, h_ankle, h_paw],
                ["hind_upper_l", "hind_lower_l", "hind_metatarsal_l", "hind_paw_l"],
                "pelvis",
                [h_up_r, h_lo_r, h_me_r, foot_rad],
                foot_l,
                toe_rad,
                "coat",
                "coat",
                "claw",
            ));
        } else {
            b.branch(build_leg_branch(
                "hind_leg",
                1,
                [h_hip, h_knee, h_ankle, h_paw],
                ["thigh_l", "shin_l", "tarsus_l", "foot_l"],
                "pelvis",
                [h_up_r, h_lo_r, h_me_r, foot_rad],
                foot_l,
                toe_rad,
                "coat",
                if head_style == HeadStyle::Chiropteran { "coat" } else { "claw" },
                "claw",
            ));
        }

        // --- 12. Head appendages: horns (draconic), big ears (chiropteran), or tufts (raptor) ---
        let mut crest = BranchBuilder::patch(
            match head_style {
                HeadStyle::Draconic => "horn",
                HeadStyle::Chiropteran => "ear",
                HeadStyle::Raptor => "tuft",
            },
            true,
            12,
            1,
            1,
            1,
            "ear",
            match head_style {
                HeadStyle::Draconic => "claw",
                HeadStyle::Chiropteran => "coat",
                HeadStyle::Raptor => "underside",
            },
        );
        match head_style {
            HeadStyle::Draconic => {
                let hr = (0.19 * head_r).max(0.005);
                let b0 = [0.64 * head_w_r, h_back[1] + 0.85 * head_r, h_back[2] - 0.05 * head_l];
                crest.station([b0[0] + 0.18 * crest_l, b0[1] + 0.28 * crest_l, b0[2] - 0.30 * crest_l], hr, 0.90 * hr, Some("claw"), &[("head", 1.0)])
                    .station([b0[0] + 0.34 * crest_l, b0[1] + 0.46 * crest_l, b0[2] - 0.68 * crest_l], 0.64 * hr, 0.60 * hr, Some("claw"), &[("head", 1.0)])
                    .station([b0[0] + 0.42 * crest_l, b0[1] + 0.56 * crest_l, b0[2] - 1.00 * crest_l], 0.22 * hr, 0.22 * hr, Some("claw"), &[("head", 1.0)]);
            }
            HeadStyle::Chiropteran => {
                let er = (0.42 * head_r).max(0.004);
                let b0 = [0.68 * head_w_r, h_back[1] + 0.88 * head_r, h_back[2] + 0.06 * head_l];
                crest.station([b0[0] + 0.22 * crest_l, b0[1] + 0.38 * crest_l, b0[2] + 0.06 * crest_l], 0.96 * er, 0.42 * er, Some("underside"), &[("head", 1.0)])
                    .station([b0[0] + 0.36 * crest_l, b0[1] + 0.78 * crest_l, b0[2] + 0.04 * crest_l], 0.76 * er, 0.30 * er, Some("underside"), &[("head", 1.0)])
                    .station([b0[0] + 0.42 * crest_l, b0[1] + 1.10 * crest_l, b0[2] - 0.02 * crest_l], 0.26 * er, 0.14 * er, Some("coat"), &[("head", 1.0)]);
            }
            HeadStyle::Raptor => {
                let tr = (0.20 * head_r).max(0.004);
                let b0 = [0.66 * head_w_r, h_back[1] + 0.82 * head_r, h_back[2] - 0.04 * head_l];
                crest.station([b0[0] + 0.24 * crest_l, b0[1] + 0.26 * crest_l, b0[2] - 0.48 * crest_l], 0.90 * tr, 0.52 * tr, Some("underside"), &[("head", 1.0)])
                    .station([b0[0] + 0.40 * crest_l, b0[1] + 0.36 * crest_l, b0[2] - 1.00 * crest_l], 0.34 * tr, 0.22 * tr, Some("coat"), &[("head", 1.0)]);
            }
        }
        b.branch(crest);

        // --- 13. Embedded paired eye spheres ---
        let eye_r = (0.20 * head_r).max(0.0028);
        let eye_x = (0.80 * head_w_r).max(eye_r * 1.05);
        let eye_y = h_brow[1] + 0.18 * head_r;
        let eye_z = h_brow[2] + 0.10 * head_l;
        b.sphere("eye", "head", [eye_x, eye_y, eye_z], eye_r, [0.34, 0.04, 0.94], true, "head", "eye");

        w.body_plan(&b, "coat", &["coat", "underside", "claw", "eye"])?;

        // --- 14. Clips (Wave 0 `"body": "auto"` gait, C3/C4 flap/glide/launch, fold idle, combat) ---
        let clip_mass = mass_kg.clamp(0.002, 495.0);
        let clip_span = wingspan.clamp(0.05, 19.5);
        let clip_area = wing_area.clamp(0.0005, 49.5);

        // Grounded walking / trotting gaits via `"body": "auto"` (auto-detects 3-segment legs,
        // ignores dorsal/pectoral `wing_*` bones).
        for clip_name in ["walk", "trot"] {
            if let Some(mot) = w.motion(clip_name) {
                let default_pat = if clip_name == "trot" {
                    "trot"
                } else if six_limb {
                    "lateral_walk"
                } else {
                    "biped_walk"
                };
                let default_fr = if clip_name == "trot" { 0.90 } else if six_limb { 0.22 } else { 0.18 };
                let pat = mot.pattern.as_deref().unwrap_or(default_pat);
                let fr = mot.froude.unwrap_or(default_fr);
                let lift = (0.20 * hip_drop).max(0.032).min((0.45 * hip_drop).max(0.030));
                let bounce = (0.025 * hip_drop).clamp(0.003, 0.08);
                w.clip(Json::obj([
                    ("name", Json::from(clip_name)),
                    ("kind", Json::from("gait")),
                    ("body", Json::from("auto")),
                    ("pattern", Json::from(pat)),
                    ("froude", ratio(fr)),
                    ("lift", m(lift)),
                    ("bounce", m(bounce)),
                    ("roll", Json::from(1.5)),
                    ("wobble", Json::arr([
                        Json::obj([("bone", Json::from("tail_0")), ("axis", Json::from("y")), ("deg", Json::from(8.0)), ("cycles", Json::from(1.0))]),
                        Json::obj([("bone", Json::from("wing_upper_l")), ("axis", Json::from("z")), ("deg", Json::from(3.0)), ("cycles", Json::from(1.0))]),
                        Json::obj([("bone", Json::from("wing_upper_r")), ("axis", Json::from("z")), ("deg", Json::from(-3.0)), ("cycles", Json::from(1.0))]),
                    ])),
                ]));
            }
        }

        if let Some(mot) = w.motion("fly") {
            let recovery = mot.preset.as_deref().unwrap_or("flexed");
            let raw_stroke = (67.0 * pow(clip_span, -0.24)).clamp(38.0, 66.0);
            let bob = (0.04 * clip_span).clamp(0.028, 0.16);
            // Keep lowest downstroke wingtip strictly above y = 0 across all body scales (bat to dragon).
            let sh_ground = (sh_y - winged_ground_y).max(0.02);
            let max_drop_sin = ((sh_ground + bob - 0.025).max(0.01) / wing_half.max(0.02)).clamp(0.08, 0.85);
            let max_drop_deg = dmath::asin_f64(max_drop_sin).to_degrees();
            let dihedral = (0.5 * raw_stroke - 0.65 * max_drop_deg).clamp(12.0, 26.0);
            let stroke = raw_stroke.min(2.0 * (dihedral + 0.70 * max_drop_deg)).max(32.0);
            w.clip(Json::obj([
                ("name", Json::from("fly")),
                ("kind", Json::from("flap")),
                ("body", Json::from("auto")),
                ("mass_kg", ratio(clip_mass)),
                ("wingspan", m(clip_span)),
                ("wing_area", ratio(clip_area)),
                ("recovery", Json::from(recovery)),
                ("stroke", Json::from(round(stroke, Unit::Degree))),
                ("dihedral", Json::from(round(dihedral, Unit::Degree))),
                ("bob", m(bob)),
                ("tail", Json::from("tail_0")),
                ("tuck_legs", Json::from(true)),
            ]));
        }

        if w.motion("glide").is_some() {
            w.clip(Json::obj([
                ("name", Json::from("glide")),
                ("kind", Json::from("glide")),
                ("body", Json::from("auto")),
                ("duration", Json::from(2.6)),
                ("mass_kg", ratio(clip_mass)),
                ("dihedral", Json::from(10.0)),
                ("bank", Json::from(10.0)),
                ("tail", Json::from("tail_0")),
                ("tuck_legs", Json::from(true)),
            ]));
        }

        if w.motion("launch").is_some() {
            // Steep C4 §4 take-off vault (70-75 deg launch angle) paired with upward wing-power stroke.
            // Durations of 0.60 / 0.80 / 1.00 s with anticipation 0.25 and flight 0.50 align takeoff,
            // apex, and land onto exact 60 Hz sample frames and 48-key generator intervals.
            let height = (0.72 * hip_drop).max(0.14);
            let dist = 0.34 * height;
            let dur = if body_l < 0.40 {
                0.60
            } else if body_l < 2.00 {
                0.80
            } else {
                1.00
            };
            let crouch = (0.13 * hip_drop).clamp(0.012, 0.25);
            let tuck = (0.24 * hip_drop).clamp(0.025, 0.40);
            w.clip(Json::obj([
                ("name", Json::from("launch")),
                ("kind", Json::from("leap")),
                ("body", Json::from("auto")),
                ("duration", ratio(dur)),
                ("height", m(height)),
                ("distance", m(dist)),
                ("crouch", m(crouch)),
                ("tuck", m(tuck)),
                ("split", Json::from(0.0)),
                ("anticipation", Json::from(0.25)),
                ("flight", Json::from(0.50)),
                ("lean", Json::from(16.0)),
                ("arms", Json::arr([
                    Json::obj([("upper", Json::from("wing_upper_l")), ("fore", Json::from("wing_lower_l")), ("swing", Json::from(-14.0)), ("bend", Json::from(12.0)), ("roll", Json::from(32.0))]),
                    Json::obj([("upper", Json::from("wing_upper_r")), ("fore", Json::from("wing_lower_r")), ("swing", Json::from(-14.0)), ("bend", Json::from(12.0)), ("roll", Json::from(-32.0))]),
                ])),
                ("wobble", Json::arr([
                    Json::obj([("bone", Json::from("wing_upper_l")), ("axis", Json::from("z")), ("deg", Json::from(14.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]),
                    Json::obj([("bone", Json::from("wing_upper_r")), ("axis", Json::from("z")), ("deg", Json::from(-14.0)), ("cycles", Json::from(1.0)), ("phase", Json::from(0.0))]),
                ])),
            ]));
        }

        if w.motion("idle").is_some() {
            w.clip(Json::obj([
                ("name", Json::from("idle")),
                ("kind", Json::from("flap")),
                ("body", Json::from("auto")),
                ("duration", Json::from(2.6)),
                ("fold", Json::from(1.0)),
                ("wingspan", m(clip_span)),
                ("tail", Json::from("tail_0")),
                ("tuck_legs", Json::from(false)),
            ]));
        }

        if w.motion("attack").is_some() {
            let mut windup = vec![
                ("spine", rot_pose([-10.0, 0.0, 0.0])),
                ("neck_0", rot_pose([-18.0, 0.0, 0.0])),
                ("neck_1", rot_pose([-14.0, 0.0, 0.0])),
                ("head", rot_pose([-10.0, 0.0, 0.0])),
                ("wing_upper_l", rot_pose([0.0, 12.0, 22.0])),
                ("wing_upper_r", rot_pose([0.0, -12.0, -22.0])),
            ];
            let mut strike = vec![
                ("spine", rot_pose([12.0, 0.0, 0.0])),
                ("neck_0", rot_pose([22.0, 0.0, 0.0])),
                ("neck_1", rot_pose([18.0, 0.0, 0.0])),
                ("head", rot_pose([12.0, 0.0, 0.0])),
                ("wing_upper_l", rot_pose([0.0, -8.0, 14.0])),
                ("wing_upper_r", rot_pose([0.0, 8.0, -14.0])),
            ];
            if head_style != HeadStyle::Raptor {
                windup.push(("jaw", rot_pose([24.0, 0.0, 0.0])));
                strike.push(("jaw", rot_pose([6.0, 0.0, 0.0])));
            }
            w.clip(Json::obj([
                ("name", Json::from("attack")),
                ("kind", Json::from("swing")),
                ("body", Json::from("auto")),
                ("duration", Json::from(0.65)),
                ("windup_pose", Json::obj(windup)),
                ("strike_pose", Json::obj(strike)),
            ]));
        }

        if w.motion("hit").is_some() {
            w.clip(Json::obj([
                ("name", Json::from("hit")),
                ("kind", Json::from("recoil")),
                ("body", Json::from("auto")),
                ("duration", Json::from(0.50)),
                ("pose", Json::obj([
                    ("spine", rot_pose([-14.0, 8.0, 0.0])),
                    ("neck_0", rot_pose([-16.0, -8.0, 0.0])),
                    ("head", rot_pose([-12.0, -10.0, 0.0])),
                    ("wing_upper_l", rot_pose([0.0, 10.0, 18.0])),
                    ("wing_upper_r", rot_pose([0.0, -10.0, -18.0])),
                ])),
            ]));
        }

        if w.motion("death").is_some() {
            // Forward topple keeps wide spread wings horizontal so wingtips stay above y = 0,
            // with `42 deg` on six-limb giants bounding mid-fall concave `sin(theta)` fore-paw sag.
            let fall_deg = if six_limb { 42.0_f64 } else { 58.0_f64 };
            let (sf, cf) = dmath::sin_cos_f64(fall_deg.to_radians());
            let mut probes = vec![
                [0.0, snout_tip[1] - 0.20 * head_r - winged_ground_y, snout_tip[2] + 0.95 * beak_l],
                [0.0, snout_tip[1] - 0.34 * beak_l - winged_ground_y, snout_tip[2] + 0.94 * beak_l],
                [0.0, h_brow[1] - 0.85 * head_r - winged_ground_y, h_brow[2]],
                [0.0, chest_c[1] - 0.90 * half_d - winged_ground_y, chest_c[2]],
                [0.0, h_paw[1] - sole_factor * foot_rad - winged_ground_y, h_paw[2] + foot_l],
                [0.0, w_wr[1] - winged_ground_y, w_wr[2] + 0.25 * mean_chord],
                [0.0, w_ti[1] - winged_ground_y, w_ti[2]],
            ];
            if six_limb {
                probes.push([0.0, f_paw[1] - sole_factor * foot_rad - winged_ground_y, f_paw[2] + foot_l]);
            }
            let mut min_y_fallen = f64::INFINITY;
            for pt in probes {
                let y_f = pt[1] * cf - pt[2] * sf;
                if y_f < min_y_fallen {
                    min_y_fallen = y_f;
                }
            }
            let lie = (-min_y_fallen).max(0.0) + if six_limb { 0.008 } else { 0.004 };
            w.clip(Json::obj([
                ("name", Json::from("death")),
                ("kind", Json::from("collapse")),
                ("body", Json::from("auto")),
                ("style", Json::from("topple")),
                ("direction", Json::from("forward")),
                ("duration", Json::from(1.05)),
                ("fall", Json::from(fall_deg)),
                ("curl", Json::from(0.0)),
                ("drop", Json::from(0.0)),
                ("lie", m(lie)),
            ]));
        }

        w.fact("wingspan", round(wingspan, Unit::Metre), "m");
        w.fact("wing_area", round(wing_area, Unit::Ratio), "m2");
        w.fact("aspect_ratio", round(aspect_ratio, Unit::Ratio), "ratio");
        w.fact("wing_loading_n_m2", round(wing_loading, Unit::Ratio), "N/m2");
        w.fact("pennycuick_hz", round(freq_hz, Unit::Ratio), "Hz");
        Ok(())
    }
}
