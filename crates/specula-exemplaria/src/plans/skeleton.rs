//! `skeleton`: an articulated rigid human skeleton built from `specula-corpus` (ANSUR II,
//! NATICK/TR-15/007) proportions and `A7-skeleton.md` landmarks (stage M: rigid undead).
//!
//! Uses a standard 19-bone human skeleton (`root`, `pelvis`, `spine`, `chest`, `neck`, `head`,
//! `jaw`, `upperarm_l/r`, `forearm_l/r`, `hand_l/r`, `thigh_l/r`, `shin_l/r`, `foot_l/r`) driven
//! directly by the anim library's `gait`, `idle`, `swing` and `collapse` generators.
//! Unparameterised landmark ratios (lateral malleolus height, `ANKLE_ALONG_FOOT`, head
//! breadth/length, chest depth/breadth) are read live from `specula_corpus::Body::typical`.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::gaits;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::plans::rigid::{box_bevel, box_between, cyl_along_x, cyl_between, cyl_y, lerp3, sphere_at};
use crate::write::{m, Writing};
use specula_core::Json;
use specula_corpus::{body::ANKLE_ALONG_FOOT, Body as CorpusBody, Joint, Sex, Side};

pub struct SkeletonPlan;

/// The plan.
pub static PLAN: SkeletonPlan = SkeletonPlan;

static SIZE: SizeDef = SizeDef {
    name: "stature",
    unit: Unit::Metre,
    mean: 1.7562,
    sd: 0.0686,
    range: [0.5, 6.0],
    about: "standing height (ANSUR II male mean 1.7562 m, SD 0.0686 m)",
};

static NUMBERS: [NumberDef; 10] = [
    NumberDef { name: "thigh_length", unit: Unit::Metre, share: 0.243, exponent: 1.0, traits: &[("limbs", 1.0)], range: [0.06, 2.5], about: "hip joint centre to knee epicondyle (femur)" },
    NumberDef { name: "shin_length", unit: Unit::Metre, share: 0.246, exponent: 1.0, traits: &[("limbs", 1.0)], range: [0.06, 2.5], about: "knee epicondyle to ankle malleolus (tibia)" },
    NumberDef { name: "torso_height", unit: Unit::Metre, share: 0.333, exponent: 1.0, traits: &[], range: [0.08, 3.0], about: "hip joint centre to cervicale (pelvis + lumbar + thoracic spine)" },
    NumberDef { name: "shoulder_width", unit: Unit::Metre, share: 0.237, exponent: 1.0, traits: &[("frame", 1.0)], range: [0.07, 2.2], about: "biacromial breadth across shoulder joints" },
    NumberDef { name: "pelvis_width", unit: Unit::Metre, share: 0.157, exponent: 1.0, traits: &[("frame", 1.0)], range: [0.05, 1.8], about: "bicristal breadth across iliac crests" },
    NumberDef { name: "upper_arm", unit: Unit::Metre, share: 0.191, exponent: 1.0, traits: &[("limbs", 1.0)], range: [0.05, 2.0], about: "acromion to radiale (humerus)" },
    NumberDef { name: "forearm", unit: Unit::Metre, share: 0.153, exponent: 1.0, traits: &[("limbs", 1.0)], range: [0.04, 1.8], about: "radiale to stylion (radius and ulna)" },
    NumberDef { name: "head_height", unit: Unit::Metre, share: 0.130, exponent: 1.0, traits: &[], range: [0.04, 1.2], about: "menton to vertex (cranium and mandible)" },
    NumberDef { name: "foot_length", unit: Unit::Metre, share: 0.154, exponent: 1.0, traits: &[], range: [0.04, 1.5], about: "heel to longest toe" },
    NumberDef { name: "bone_radius", unit: Unit::Metre, share: 0.014, exponent: 1.0, traits: &[("frame", 1.0)], range: [0.004, 0.15], about: "mean shaft radius of long bones (femur / humerus)" },
];

static RELATIONS: [RelationDef; 2] = [
    RelationDef { name: "pelvis_clears_femurs", terms: &[("pelvis_width", 1.0), ("bone_radius", -2.5)], margin: 0.001, yields: "pelvis_width", about: "hip sockets sit clear of one another across the pelvis" },
    RelationDef { name: "shoulders_clear_arms", terms: &[("shoulder_width", 1.0), ("bone_radius", -3.0)], margin: 0.001, yields: "shoulder_width", about: "shoulder breadth clears the ribcage and humeri" },
];

static TRAITS: [TraitDef; 2] = [
    TraitDef { name: "frame", spread: 0.03, about: "shoulder width, pelvis width and bone thickness together" },
    TraitDef { name: "limbs", spread: 0.03, about: "thigh, shin, upper arm and forearm lengths together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "bone", hint: "#ddd4be", about: "skull, vertebrae, ribs, pelvis, limb bones, hands and feet" },
    RoleDef { name: "underside", hint: "#3a352e", about: "recessed eye sockets, nasal cavity and joint darks" },
    RoleDef { name: "iron", hint: "#484c52", about: "worn iron pauldrons, waist belt, buckler and short sword" },
    RoleDef { name: "eye", hint: "#98e060", about: "undead socket embers" },
];

static OPTIONS: [OptionDef; 2] = [
    OptionDef { name: "build", values: &["male", "female"], default: "male", about: "ANSUR II reference sex read from specula-corpus" },
    OptionDef { name: "gear", values: &["warrior", "bare"], default: "warrior", about: "worn iron warrior equipment (pauldrons, belt, buckler, short blade) or bare anatomical skeleton" },
];

static MOTIONS: [MotionDef; 4] = [
    MotionDef { name: "walk", generator: "gait", patterns: &[], presets: &[], froude: true, about: "bipedal human walk cycle at a Froude number on hip height" },
    MotionDef { name: "idle", generator: "idle", patterns: &[], presets: &[], froude: false, about: "standing bone rattle with jaw chatter and slow head look" },
    MotionDef { name: "swing", generator: "swing", patterns: &[], presets: &[], froude: false, about: "right-arm weapon slash with feet planted" },
    MotionDef { name: "collapse", generator: "collapse", patterns: &[], presets: &["topple", "scatter"], froude: false, about: "death collapse (forward topple or bone scatter)" },
];

impl Plan for SkeletonPlan {
    fn name(&self) -> &'static str {
        "skeleton"
    }
    fn about(&self) -> &'static str {
        "articulated rigid human skeletons from ANSUR II corpus proportions (skull, ribcage, limbs, iron gear)"
    }
    fn category(&self) -> &'static str {
        "creature"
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
    fn relations(&self) -> &'static [RelationDef] {
        &RELATIONS
    }

    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        let sex = if s.option("build") == "female" { Sex::Female } else { Sex::Male };
        let warrior = s.option("gear") == "warrior";

        // Read exact ANSUR II landmark ratios directly from `specula-corpus` (note: `Body::dimension`
        // returns millimetres while `Body::stature` and `Frame` return metres).
        let corpus = CorpusBody::typical(sex);
        let cframe = corpus.frame();
        let ch = corpus.stature();
        let ch_mm = corpus.dimension("stature").unwrap_or(ch * 1000.0);
        let ankle_share = cframe.at(Joint::Ankle(Side::Left))[1] / ch;
        let head_l_mm = corpus.dimension("head_length").unwrap_or(200.0);
        let head_w_ratio = corpus.dimension("head_breadth").unwrap_or(154.0) / head_l_mm;
        let head_l_share = head_l_mm / ch_mm;
        let foot_w_ratio = corpus.dimension("foot_breadth_horizontal").unwrap_or(101.0) / corpus.dimension("foot_length").unwrap_or(270.0);
        let chest_d_share = corpus.dimension("chest_depth").unwrap_or(245.0) / ch_mm;

        let n = |k: &str| s.get(k);
        let stature = s.size.value;
        let (thigh_l, shin_l, torso_h) = (n("thigh_length"), n("shin_length"), n("torso_height"));
        let (sh_w, pel_w, ua_l, fa_l) = (n("shoulder_width"), n("pelvis_width"), n("upper_arm"), n("forearm"));
        let (head_h, foot_l, br) = (n("head_height"), n("foot_length"), n("bone_radius"));

        let ankle_y = round((ankle_share * stature).max(0.025), Unit::Metre);
        let knee_y = ankle_y + shin_l;
        let hip_y = knee_y + thigh_l;
        let waist_y = hip_y + 0.24 * torso_h;
        let ribs_y = hip_y + 0.42 * torso_h;
        let sh_y = hip_y + 0.88 * torso_h;
        let neck_y = hip_y + torso_h;
        let head_y = neck_y + 0.28 * head_h;
        let vertex_y = head_y + 0.72 * head_h;

        let hip_x = (0.34 * pel_w).max(1.1 * br);
        let sh_x = 0.50 * sh_w;
        let head_l = (head_l_share * stature).clamp(0.75 * head_h, 1.05 * head_h);
        let head_w = head_l * head_w_ratio;
        let rib_w = 0.72 * sh_w;
        let rib_d = (0.78 * chest_d_share * stature).max(3.5 * br);
        let hand_l = 0.11 * stature;

        // Standard 19-bone human rig (matches `auto_body`, `gait`, `idle`, `swing`, `collapse`).
        w.bone("root", None, [0.0; 3], Some([0.0, 0.1 * stature, 0.0]));
        w.bone("pelvis", Some("root"), [0.0, hip_y, 0.0], Some([0.0, waist_y, 0.0]));
        w.bone("spine", Some("pelvis"), [0.0, waist_y, 0.0], Some([0.0, ribs_y, 0.0]));
        w.bone("chest", Some("spine"), [0.0, ribs_y, 0.0], Some([0.0, neck_y, 0.0]));
        w.bone("neck", Some("chest"), [0.0, neck_y, 0.0], Some([0.0, head_y, 0.0]));
        w.bone("head", Some("neck"), [0.0, head_y, 0.0], Some([0.0, vertex_y, 0.0]));
        let jaw_hinge = [0.0, head_y + 0.04 * head_h, 0.06 * head_l];
        let chin_pt = [0.0, head_y - 0.22 * head_h, 0.48 * head_l];
        w.bone("jaw", Some("head"), jaw_hinge, Some(chin_pt));

        // 1. Pelvis: sacrum, flared left/right iliac wings, pubic arch, dark hip sockets.
        let spine_z = -0.22 * rib_d;
        box_bevel(w, "sacrum", "bone", "pelvis", [0.34 * pel_w, 0.16 * torso_h, 0.28 * rib_d], 0.3 * br, [0.0, hip_y - 0.03 * torso_h, spine_z])?;
        box_bevel(w, "pubic_bridge", "bone", "pelvis", [0.52 * pel_w, 0.06 * torso_h, 0.22 * rib_d], 0.2 * br, [0.0, hip_y - 0.05 * torso_h, 0.12 * rib_d])?;
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            box_between(
                w,
                &format!("ilium_{side}"),
                "bone",
                "pelvis",
                [sx * 0.26 * pel_w, hip_y - 0.02 * torso_h, spine_z + 0.06 * rib_d],
                [sx * 0.48 * pel_w, hip_y + 0.18 * torso_h, 0.10 * rib_d],
                0.22 * pel_w,
                0.38 * rib_d,
            )?;
            sphere_at(w, &format!("hip_socket_{side}"), "underside", "pelvis", [sx * hip_x, hip_y, 0.0], 1.15 * br, 1)?;
        }
        if warrior {
            w.block("iron_belt", "iron", "pelvis", [1.04 * pel_w, 0.055 * torso_h, 0.92 * rib_d], [0.0, hip_y + 0.09 * torso_h, -0.02 * rib_d])?;
            w.block("belt_buckle", "iron", "pelvis", [0.22 * pel_w, 0.08 * torso_h, 0.12 * rib_d], [0.0, hip_y + 0.08 * torso_h, 0.46 * rib_d])?;
        }

        // 2. Lumbar spine (4 segmented vertebrae + dark intervertebral discs).
        for k in 0..4 {
            let t = (k as f64 + 0.5) / 4.0;
            let vy = hip_y + 0.10 * torso_h + t * (ribs_y - hip_y - 0.08 * torso_h);
            let vz = spine_z + 0.04 * rib_d * (1.0 - (2.0 * t - 1.0).abs());
            cyl_y(w, &format!("lumbar_{k}"), "bone", "spine", [0.0, vy, vz], 1.25 * br, 1.20 * br, 0.045 * torso_h, 8)?;
            w.block(&format!("lumbar_fin_{k}"), "bone", "spine", [0.45 * br, 0.03 * torso_h, 1.3 * br], [0.0, vy + 0.008 * torso_h, vz - 1.2 * br])?;
            cyl_y(w, &format!("lumbar_disc_{k}"), "underside", "spine", [0.0, vy - 0.014 * torso_h, vz], 1.05 * br, 1.05 * br, 0.015 * torso_h, 8)?;
        }

        // 3. Thoracic spine, sternum, 6 discrete arched rib pairs, clavicles and scapulae.
        let chest_h = neck_y - ribs_y;
        for k in 0..6 {
            let t = (k as f64 + 0.5) / 6.0;
            let vy = ribs_y + t * chest_h;
            cyl_y(w, &format!("thoracic_{k}"), "bone", "chest", [0.0, vy, spine_z], 1.15 * br, 1.12 * br, 0.065 * chest_h, 8)?;
            w.block(&format!("thoracic_fin_{k}"), "bone", "chest", [0.42 * br, 0.045 * chest_h, 1.2 * br], [0.0, vy + 0.01 * chest_h, spine_z - 1.1 * br])?;
        }
        // Sternum plate (manubrium + body) along front +Z of ribcage.
        let stern_z = 0.46 * rib_d;
        box_bevel(w, "sternum", "bone", "chest", [0.16 * rib_w, 0.66 * chest_h, 0.14 * rib_d], 0.15 * br, [0.0, ribs_y + 0.24 * chest_h, stern_z])?;
        // 6 curved rib pairs wrapping cleanly from thoracic spine to sternum (with open intercostal gaps).
        let rib_profile = [
            (0.16, 0.78, false),
            (0.30, 0.92, true),
            (0.45, 1.00, true),
            (0.60, 1.00, true),
            (0.75, 0.94, true),
            (0.89, 0.80, true),
        ];
        let rib_t = (0.48 * br).max(0.005);
        for (ri, &(frac, width_scale, joins_sternum)) in rib_profile.iter().enumerate() {
            let ry = ribs_y + frac * chest_h;
            let half_w = 0.50 * rib_w * width_scale;
            let front_y = ry - 0.04 * chest_h;
            for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
                let p_back = [sx * 0.8 * br, ry, spine_z];
                let p_lat = [sx * half_w, ry - 0.02 * chest_h, 0.04 * rib_d];
                box_between(w, &format!("rib_b_{ri}_{side}"), "bone", "chest", p_back, p_lat, rib_t, 1.45 * rib_t)?;
                let p_front = if joins_sternum {
                    [sx * 0.07 * rib_w, front_y, stern_z]
                } else {
                    [sx * 0.30 * rib_w, front_y - 0.03 * chest_h, 0.34 * rib_d]
                };
                box_between(w, &format!("rib_f_{ri}_{side}"), "bone", "chest", p_lat, p_front, rib_t, 1.45 * rib_t)?;
            }
        }
        // Clavicles + shoulder scapulae.
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            cyl_between(w, &format!("clavicle_{side}"), "bone", "chest", [sx * 0.05 * rib_w, ribs_y + 0.92 * chest_h, stern_z - 0.02 * rib_d], [sx * sh_x, sh_y + 0.02 * torso_h, 0.0], 0.52 * br, 0.58 * br, 8)?;
            box_bevel(w, &format!("scapula_{side}"), "bone", "chest", [0.24 * rib_w, 0.34 * chest_h, 0.14 * rib_d], 0.15 * br, [sx * 0.34 * rib_w, ribs_y + 0.50 * chest_h, spine_z - 0.10 * rib_d])?;
        }

        // 4. Cervical neck vertebrae (3 segments).
        for k in 0..3 {
            let vy = neck_y + (k as f64 + 0.1) * (head_y - neck_y) / 3.0;
            cyl_y(w, &format!("cervical_{k}"), "bone", "neck", [0.0, vy, spine_z * 0.6], 0.92 * br, 0.90 * br, 0.28 * (head_y - neck_y), 8)?;
        }

        // 5. Skull (cranium, brow ridge, cheekbones, maxilla/upper teeth, dark sockets + glowing eyes, hinged jaw).
        let skull_r = 0.44 * head_h;
        let skull_cy = head_y + 0.30 * head_h;
        sphere_at(w, "cranium", "bone", "head", [0.0, skull_cy, -0.04 * head_l], skull_r, 2)?;
        box_bevel(w, "brow_ridge", "bone", "head", [0.84 * head_w, 0.15 * head_h, 0.24 * head_l], 0.02 * head_h, [0.0, skull_cy + 0.04 * head_h, 0.34 * head_l])?;
        box_bevel(w, "maxilla", "bone", "head", [0.56 * head_w, 0.20 * head_h, 0.28 * head_l], 0.02 * head_h, [0.0, head_y - 0.06 * head_h, 0.30 * head_l])?;
        w.block("upper_teeth", "bone", "head", [0.46 * head_w, 0.07 * head_h, 0.10 * head_l], [0.0, head_y - 0.12 * head_h, 0.43 * head_l])?;
        // Recessed dark eye sockets, glowing ember eyes, cheekbones & triangular nasal cavity.
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            box_bevel(w, &format!("cheek_{side}"), "bone", "head", [0.22 * head_w, 0.14 * head_h, 0.22 * head_l], 0.015 * head_h, [sx * 0.33 * head_w, head_y + 0.06 * head_h, 0.26 * head_l])?;
            sphere_at(w, &format!("socket_{side}"), "underside", "head", [sx * 0.22 * head_w, skull_cy - 0.06 * head_h, 0.38 * head_l], 0.12 * head_h, 1)?;
            sphere_at(w, &format!("eye_ember_{side}"), "eye", "head", [sx * 0.22 * head_w, skull_cy - 0.06 * head_h, 0.44 * head_l], 0.042 * head_h, 1)?;
        }
        w.block("nasal_cavity", "underside", "head", [0.14 * head_w, 0.14 * head_h, 0.12 * head_l], [0.0, head_y + 0.06 * head_h, 0.40 * head_l])?;
        // Hinged mandible (`jaw` bone).
        box_bevel(w, "mandible_chin", "bone", "jaw", [0.48 * head_w, 0.11 * head_h, 0.18 * head_l], 0.015 * head_h, [0.0, head_y - 0.24 * head_h, 0.37 * head_l])?;
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            box_between(w, &format!("jaw_ramus_{side}"), "bone", "jaw", [sx * 0.28 * head_w, jaw_hinge[1], jaw_hinge[2]], [sx * 0.22 * head_w, head_y - 0.19 * head_h, 0.36 * head_l], 0.08 * head_w, 0.11 * head_h)?;
        }

        // 6. Articulated legs (femur, knee condyles + patella, paired tibia + fibula, grounded bony feet).
        let foot_w = (foot_w_ratio * foot_l).max(2.2 * br);
        let heel_z = -ANKLE_ALONG_FOOT * foot_l;
        let toe_z = (1.0 - ANKLE_ALONG_FOOT) * foot_l;
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            let lx = sx * hip_x;
            let p_hip = [lx, hip_y, 0.0];
            let p_knee = [lx, knee_y, 0.015 * thigh_l];
            let p_ankle = [lx, ankle_y, 0.0];
            let th = format!("thigh_{side}");
            let sh = format!("shin_{side}");
            let ft = format!("foot_{side}");
            w.bone(&th, Some("pelvis"), p_hip, Some(p_knee));
            w.bone(&sh, Some(&th), p_knee, Some(p_ankle));
            w.bone(&ft, Some(&sh), p_ankle, Some([lx, 0.0, toe_z]));

            // Femur head, shaft & distal knee condyles.
            sphere_at(w, &format!("femur_head_{side}"), "bone", &th, p_hip, 1.32 * br, 1)?;
            cyl_between(w, &format!("femur_{side}"), "bone", &th, p_hip, p_knee, 1.05 * br, 0.92 * br, 10)?;
            cyl_along_x(w, &format!("femur_condyle_{side}"), "bone", &th, lx - 1.75 * br, knee_y + 0.5 * br, p_knee[2], 1.18 * br, 3.5 * br, 10)?;
            // Patella + paired tibia & lateral fibula.
            sphere_at(w, &format!("patella_{side}"), "bone", &sh, [lx, knee_y, p_knee[2] + 1.35 * br], 0.85 * br, 1)?;
            cyl_between(w, &format!("tibia_{side}"), "bone", &sh, p_knee, p_ankle, 1.02 * br, 0.78 * br, 10)?;
            cyl_between(w, &format!("fibula_{side}"), "bone", &sh, [lx + sx * 1.15 * br, knee_y - 0.04 * shin_l, p_knee[2] - 0.4 * br], [lx + sx * 0.95 * br, ankle_y, -0.3 * br], 0.48 * br, 0.42 * br, 6)?;
            // Skeletal foot grounded strictly at y = 0.0: calcaneus heel + metatarsal arch + toe bar.
            w.block(&format!("foot_heel_{side}"), "bone", &ft, [0.70 * foot_w, ankle_y, 0.36 * foot_l], [lx, 0.0, heel_z + 0.18 * foot_l])?;
            box_bevel(w, &format!("foot_arch_{side}"), "bone", &ft, [0.88 * foot_w, 0.52 * ankle_y, 0.66 * foot_l], 0.08 * ankle_y, [lx, 0.0, heel_z + 0.64 * foot_l])?;
            w.block(&format!("foot_toes_{side}"), "bone", &ft, [0.96 * foot_w, 0.30 * ankle_y, 0.22 * foot_l], [lx, 0.0, toe_z - 0.11 * foot_l])?;
        }

        // 7. Articulated arms (humerus, paired radius + ulna, skeletal hands, optional warrior gear).
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            let p_sh = [sx * sh_x, sh_y, 0.0];
            let p_el = [sx * (sh_x + 0.02 * stature), sh_y - ua_l, -0.015 * ua_l];
            let p_wr = [sx * (sh_x + 0.03 * stature), sh_y - ua_l - fa_l, 0.02 * ua_l];
            let p_hand_end = if warrior && side == "r" {
                [p_wr[0], p_wr[1] + 0.18 * stature, p_wr[2] + 0.36 * stature]
            } else {
                [p_wr[0], p_wr[1] - hand_l, p_wr[2] + 0.03 * hand_l]
            };
            let ua = format!("upperarm_{side}");
            let fa = format!("forearm_{side}");
            let ha = format!("hand_{side}");
            w.bone(&ua, Some("chest"), p_sh, Some(p_el));
            w.bone(&fa, Some(&ua), p_el, Some(p_wr));
            w.bone(&ha, Some(&fa), p_wr, Some(p_hand_end));

            sphere_at(w, &format!("humerus_head_{side}"), "bone", &ua, p_sh, 1.18 * br, 1)?;
            cyl_between(w, &format!("humerus_{side}"), "bone", &ua, p_sh, p_el, 0.85 * br, 0.72 * br, 8)?;
            cyl_along_x(w, &format!("elbow_condyle_{side}"), "bone", &ua, p_el[0] - 1.3 * br, p_el[1], p_el[2], 0.82 * br, 2.6 * br, 8)?;
            // Paired ulna & radius shafts.
            cyl_between(w, &format!("ulna_{side}"), "bone", &fa, [p_el[0] - sx * 0.45 * br, p_el[1], p_el[2] - 0.3 * br], [p_wr[0] - sx * 0.45 * br, p_wr[1], p_wr[2]], 0.52 * br, 0.44 * br, 6)?;
            cyl_between(w, &format!("radius_{side}"), "bone", &fa, [p_el[0] + sx * 0.55 * br, p_el[1], p_el[2] + 0.3 * br], [p_wr[0] + sx * 0.55 * br, p_wr[1], p_wr[2]], 0.46 * br, 0.52 * br, 6)?;
            // Skeletal hand: carpal palm + 3 bony finger digits.
            box_bevel(w, &format!("palm_{side}"), "bone", &ha, [0.22 * hand_l, 0.45 * hand_l, 0.40 * hand_l], 0.04 * hand_l, [p_wr[0], p_wr[1] - 0.45 * hand_l, p_wr[2]])?;
            for f in 0..3 {
                let fz = p_wr[2] + (-0.12 + 0.12 * f as f64) * hand_l;
                w.block(&format!("finger_{f}_{side}"), "bone", &ha, [0.10 * hand_l, 0.48 * hand_l, 0.08 * hand_l], [p_wr[0], p_wr[1] - 0.90 * hand_l, fz])?;
            }

            if warrior {
                // Worn iron shoulder pauldron.
                box_bevel(w, &format!("pauldron_{side}"), "iron", &ua, [3.2 * br, 2.8 * br, 4.4 * br], 0.4 * br, [p_sh[0] + sx * 0.8 * br, p_sh[1] - 0.8 * br, p_sh[2]])?;
                if side == "l" {
                    // Compact round iron buckler strapped to outer left forearm.
                    let sh_c = lerp3(p_el, p_wr, 0.60);
                    let buckler_r = 0.095 * stature;
                    cyl_along_x(w, "iron_buckler", "iron", &fa, sh_c[0] + 1.3 * br, sh_c[1], sh_c[2], buckler_r, 0.9 * br, 16)?;
                    sphere_at(w, "buckler_boss", "iron", &fa, [sh_c[0] + 2.1 * br, sh_c[1], sh_c[2]], 0.28 * buckler_r, 1)?;
                } else {
                    // Short iron warrior sword gripped in right hand, angled forward & up.
                    let hilt_a = [p_wr[0], p_wr[1] - 0.06 * stature, p_wr[2] - 0.06 * stature];
                    let guard_p = [p_wr[0], p_wr[1] - 0.01 * stature, p_wr[2] + 0.04 * stature];
                    cyl_between(w, "sword_hilt", "iron", &ha, hilt_a, guard_p, 0.55 * br, 0.60 * br, 8)?;
                    w.block("sword_guard", "iron", &ha, [4.6 * br, 1.0 * br, 1.2 * br], [guard_p[0], guard_p[1] - 0.5 * br, guard_p[2]])?;
                    box_between(w, "sword_blade", "iron", &ha, guard_p, p_hand_end, 1.8 * br, 0.42 * br)?;
                }
            }
        }

        w.fact("stature_built", vertex_y, "m");
        w.fact("hip_height", hip_y, "m");

        // Clips: standard human walk, idle, swing, collapse.
        let legs_json = Json::arr([
            Json::obj([("thigh", Json::from("thigh_l")), ("shin", Json::from("shin_l")), ("foot", Json::from("foot_l")), ("phase", Json::from(0.0))]),
            Json::obj([("thigh", Json::from("thigh_r")), ("shin", Json::from("shin_r")), ("foot", Json::from("foot_r")), ("phase", Json::from(0.5))]),
        ]);
        let arms_json = Json::arr([
            Json::obj([("upper", Json::from("upperarm_l")), ("fore", Json::from("forearm_l")), ("phase", Json::from(0.5)), ("swing", Json::from(16.0)), ("bend", Json::from(14.0))]),
            Json::obj([("upper", Json::from("upperarm_r")), ("fore", Json::from("forearm_r")), ("phase", Json::from(0.0)), ("swing", Json::from(14.0)), ("bend", Json::from(16.0))]),
        ]);
        let jaw_wobble = Json::arr([Json::obj([("bone", Json::from("jaw")), ("axis", Json::from("x")), ("deg", Json::from(6.0)), ("cycles", Json::from(2))])]);

        for def in &MOTIONS {
            let Some(motion) = w.motion(def.name) else { continue };
            match def.name {
                "walk" => {
                    let fr = motion.froude.unwrap_or(0.24);
                    let c = gaits::cycle(fr, hip_y, true);
                    w.clip(Json::obj([
                        ("name", Json::from("walk")),
                        ("kind", Json::from("gait")),
                        ("pattern", Json::from("biped_walk")),
                        ("froude", Json::from(round(fr, Unit::Ratio))),
                        ("duration", Json::from(round(c.period, Unit::Ratio))),
                        ("stride", m(c.stride)),
                        ("duty", Json::from(round(c.duty, Unit::Ratio))),
                        ("note", Json::from(format!("human skeleton walk at Froude {fr}: {:.2} m/s for hips {:.3} m high", c.speed, hip_y))),
                        ("pelvis", Json::from("pelvis")),
                        ("spine", Json::arr([Json::from("spine"), Json::from("chest")])),
                        ("head", Json::from("head")),
                        ("legs", legs_json.clone()),
                        ("arms", arms_json.clone()),
                        ("lift", m(0.11 * hip_y)),
                        ("bounce", m(0.028 * hip_y)),
                        ("sway", m(0.018 * hip_y)),
                        ("wobble", jaw_wobble.clone()),
                    ]));
                }
                "idle" => {
                    w.clip(Json::obj([
                        ("name", Json::from("idle")),
                        ("kind", Json::from("idle")),
                        ("duration", Json::from(2.4)),
                        ("note", Json::from("standing bone rattle and jaw chatter with feet planted")),
                        ("pelvis", Json::from("pelvis")),
                        ("spine", Json::arr([Json::from("spine"), Json::from("chest")])),
                        ("head", Json::from("head")),
                        ("legs", legs_json.clone()),
                        ("arms", arms_json.clone()),
                        ("bounce", m(0.006 * hip_y)),
                        ("sway", m(0.010 * hip_y)),
                        ("breathe", Json::from(2.0)),
                        ("breathe_scale", Json::from(0.0)),
                        ("look", Json::from(16.0)),
                        ("wobble", jaw_wobble.clone()),
                    ]));
                }
                "swing" => {
                    w.clip(Json::obj([
                        ("name", Json::from("swing")),
                        ("kind", Json::from("swing")),
                        ("duration", Json::from(1.0)),
                        ("windup", Json::from(0.34)),
                        ("strike", Json::from(0.14)),
                        ("hold", Json::from(0.10)),
                        ("note", Json::from("right-arm blade slash with buckler raised and feet planted")),
                        ("pelvis", Json::from("pelvis")),
                        ("legs", legs_json.clone()),
                        ("windup_pose", Json::obj([
                            ("upperarm_r", Json::obj([("rot", Json::arr([Json::from(-105.0), Json::from(0.0), Json::from(-18.0)]))])),
                            ("forearm_r", Json::obj([("rot", Json::arr([Json::from(-28.0), Json::from(0.0), Json::from(0.0)]))])),
                            ("upperarm_l", Json::obj([("rot", Json::arr([Json::from(-35.0), Json::from(0.0), Json::from(18.0)]))])),
                            ("chest", Json::obj([("rot", Json::arr([Json::from(-10.0), Json::from(-18.0), Json::from(0.0)]))])),
                            ("jaw", Json::obj([("rot", Json::arr([Json::from(16.0), Json::from(0.0), Json::from(0.0)]))])),
                        ])),
                        ("strike_pose", Json::obj([
                            ("upperarm_r", Json::obj([("rot", Json::arr([Json::from(20.0), Json::from(0.0), Json::from(12.0)]))])),
                            ("forearm_r", Json::obj([("rot", Json::arr([Json::from(-12.0), Json::from(0.0), Json::from(0.0)]))])),
                            ("upperarm_l", Json::obj([("rot", Json::arr([Json::from(-50.0), Json::from(0.0), Json::from(22.0)]))])),
                            ("chest", Json::obj([("rot", Json::arr([Json::from(12.0), Json::from(20.0), Json::from(0.0)]))])),
                            ("jaw", Json::obj([("rot", Json::arr([Json::from(6.0), Json::from(0.0), Json::from(0.0)]))])),
                        ])),
                    ]));
                }
                _ => {
                    let style = motion.preset.as_deref().unwrap_or("topple");
                    let mut clip = vec![
                        ("name", Json::from("collapse")),
                        ("kind", Json::from("collapse")),
                        ("style", Json::from(style)),
                        ("duration", Json::from(1.6)),
                        ("pelvis", Json::from("pelvis")),
                        ("spine", Json::arr([Json::from("spine"), Json::from("chest")])),
                        ("head", Json::from("head")),
                        ("legs", legs_json.clone()),
                        ("arms", arms_json.clone()),
                    ];
                    if style == "scatter" {
                        clip.push(("note", Json::from("bone scatter collapse")));
                        clip.push(("floor", m((0.05 * stature).max(0.03))));
                        clip.push(("spread", Json::from(1.6)));
                        clip.push(("seed", Json::from(7)));
                    } else {
                        clip.push(("note", Json::from("backward topple collapse onto ground")));
                        clip.push(("direction", Json::from("back")));
                        clip.push(("fall", Json::from(78.0)));
                        clip.push(("lie", m(0.082 * stature)));
                        clip.push(("reach", Json::from(20.0)));
                    }
                    w.clip(Json::obj(clip));
                }
            }
        }
        Ok(())
    }
}
