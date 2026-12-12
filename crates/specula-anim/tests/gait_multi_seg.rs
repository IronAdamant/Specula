//! Multi-segment IK, named gait patterns, Froude dynamic similarity, and `footfalls`/`stride`
//! motion checks across quadrupeds (digitigrade, unguligrade, plantigrade, sprawling), biped
//! birds, 6-legged insects, and 8-legged arachnids (docs/design/EXEMPLARIA.md lines 46–58 &
//! A.5; research C2, C3, C6, C7).

use specula_anim::checks::{self, MotionRules};
use specula_anim::clip::{Clip, FootfallSpec, GaitMeta};
use specula_anim::{measure, AnimSet, Skeleton};
use specula_core::Json;
use specula_model::{Bone, Rig};

fn bone(name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]) -> Bone {
    Bone { name: name.into(), parent, head, tail }
}

fn find_check<'a>(rep: &'a checks::Report, name: &str) -> &'a checks::Check {
    rep.checks.iter().find(|c| c.check == name).unwrap_or_else(|| panic!("expected check '{name}' in {:?}", rep.checks))
}

fn assert_clean_gait(set: &AnimSet, rig_name: &str, clip_name: &str, expect_stride: bool) {
    let id = set.id(clip_name).unwrap_or_else(|| panic!("missing clip '{clip_name}'"));
    let rep = checks::check_clip(set, rig_name, id, &MotionRules::default(), None);
    let failures: Vec<String> = rep.failures().map(|c| format!("{}={:.3}{} (limit {:.3}, bone={:?}, detail={:?})", c.check, c.value, c.unit, c.limit, c.bone, c.detail)).collect();
    assert!(failures.is_empty(), "{rig_name}/{clip_name} failed motion checks:\n  {}", failures.join("\n  "));
    let fs = find_check(&rep, "foot_sliding");
    let gp = find_check(&rep, "ground_penetration");
    let fl = find_check(&rep, "floating");
    let ls = find_check(&rep, "loop_seam");
    let ff = find_check(&rep, "footfalls");
    assert!(fs.value < 6.0, "{rig_name}/{clip_name} foot_sliding={:.2} cm/s", fs.value);
    assert!(gp.value < 3.0, "{rig_name}/{clip_name} ground_penetration={:.2} cm", gp.value);
    assert!(fl.value < 2.5, "{rig_name}/{clip_name} floating={:.2} cm", fl.value);
    assert!(ls.value < 1.0, "{rig_name}/{clip_name} loop_seam={:.3} mm", ls.value);
    assert!(ff.passed, "{rig_name}/{clip_name} footfalls failed: {ff:?}");
    if expect_stride {
        let st = find_check(&rep, "stride");
        assert!(st.passed, "{rig_name}/{clip_name} stride failed: {st:?}");
    }
}

/// 18-bone digitigrade dog/wolf rig matching EXEMPLARIA.md lines 46–58 (`h = 0.62 m`; fore wrist
/// at `y = 0.113 m` and hind hock at `y = 0.180 m` — a 6.7 cm height split while all four paw
/// tips rest cleanly on `y = 0`).
fn dog_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.10, 0.0]),
        bone("hips", Some(0), [0.0, 0.62, -0.26], [0.0, 0.62, -0.06]),
        bone("spine", Some(1), [0.0, 0.62, -0.06], [0.0, 0.63, 0.14]),
        bone("chest", Some(2), [0.0, 0.63, 0.14], [0.0, 0.64, 0.32]),
        bone("neck", Some(3), [0.0, 0.64, 0.32], [0.0, 0.78, 0.44]),
        bone("head", Some(4), [0.0, 0.78, 0.44], [0.0, 0.80, 0.62]),
    ];
    for (suf, s) in [("_lh", 1.0f32), ("_rh", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("thigh{suf}"), Some(1), [0.11 * s, 0.62, -0.26], [0.11 * s, 0.40, -0.14]));
        bones.push(bone(&format!("shin{suf}"), Some(i), [0.11 * s, 0.40, -0.14], [0.11 * s, 0.18, -0.29]));
        bones.push(bone(&format!("foot{suf}"), Some(i + 1), [0.11 * s, 0.18, -0.29], [0.11 * s, 0.00, -0.26]));
    }
    for (suf, s) in [("_lf", 1.0f32), ("_rf", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("thigh{suf}"), Some(3), [0.10 * s, 0.62, 0.26], [0.10 * s, 0.40, 0.16]));
        bones.push(bone(&format!("shin{suf}"), Some(i), [0.10 * s, 0.40, 0.16], [0.10 * s, 0.113, 0.24]));
        bones.push(bone(&format!("foot{suf}"), Some(i + 1), [0.10 * s, 0.113, 0.24], [0.10 * s, 0.00, 0.26]));
    }
    assert_eq!(bones.len(), 18);
    Rig { bones }
}

/// Unguligrade horse rig (`h = 1.35 m`, 4-bone legs: `femur`/`humerus` → `tibia`/`radius` →
/// `metatarsal`/`metacarpal` → `hoof`, with distinct fore/hind fetlock heights).
fn horse_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.15, 0.0]),
        bone("hips", Some(0), [0.0, 1.35, -0.60], [0.0, 1.35, -0.10]),
        bone("spine", Some(1), [0.0, 1.35, -0.10], [0.0, 1.37, 0.35]),
        bone("chest", Some(2), [0.0, 1.37, 0.35], [0.0, 1.45, 0.65]),
        bone("neck", Some(3), [0.0, 1.45, 0.65], [0.0, 1.78, 0.95]),
        bone("head", Some(4), [0.0, 1.78, 0.95], [0.0, 1.72, 1.25]),
    ];
    for (suf, s) in [("_lh", 1.0f32), ("_rh", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("femur{suf}"), Some(1), [0.22 * s, 1.35, -0.60], [0.22 * s, 0.95, -0.40]));
        bones.push(bone(&format!("tibia{suf}"), Some(i), [0.22 * s, 0.95, -0.40], [0.22 * s, 0.52, -0.70]));
        bones.push(bone(&format!("metatarsal{suf}"), Some(i + 1), [0.22 * s, 0.52, -0.70], [0.22 * s, 0.09, -0.62]));
        bones.push(bone(&format!("hoof{suf}"), Some(i + 2), [0.22 * s, 0.09, -0.62], [0.22 * s, 0.00, -0.58]));
    }
    for (suf, s) in [("_lf", 1.0f32), ("_rf", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("humerus{suf}"), Some(3), [0.20 * s, 1.35, 0.55], [0.20 * s, 0.92, 0.30]));
        bones.push(bone(&format!("radius{suf}"), Some(i), [0.20 * s, 0.92, 0.30], [0.20 * s, 0.46, 0.50]));
        bones.push(bone(&format!("metacarpal{suf}"), Some(i + 1), [0.20 * s, 0.46, 0.50], [0.20 * s, 0.08, 0.54]));
        bones.push(bone(&format!("hoof{suf}"), Some(i + 2), [0.20 * s, 0.08, 0.54], [0.20 * s, 0.00, 0.58]));
    }
    Rig { bones }
}

/// Plantigrade bear rig (`h = 0.85 m`, flat paws with 4 cm fore-vs-hind ankle height difference).
fn bear_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.12, 0.0]),
        bone("hips", Some(0), [0.0, 0.85, -0.45], [0.0, 0.87, 0.0]),
        bone("spine", Some(1), [0.0, 0.87, 0.0], [0.0, 0.90, 0.40]),
        bone("chest", Some(2), [0.0, 0.90, 0.40], [0.0, 0.92, 0.62]),
        bone("neck", Some(3), [0.0, 0.92, 0.62], [0.0, 0.95, 0.80]),
        bone("head", Some(4), [0.0, 0.95, 0.80], [0.0, 0.92, 1.05]),
    ];
    for (suf, s) in [("_lh", 1.0f32), ("_rh", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("thigh{suf}"), Some(1), [0.24 * s, 0.85, -0.45], [0.24 * s, 0.46, -0.32]));
        bones.push(bone(&format!("shin{suf}"), Some(i), [0.24 * s, 0.46, -0.32], [0.24 * s, 0.10, -0.48]));
        bones.push(bone(&format!("foot{suf}"), Some(i + 1), [0.24 * s, 0.10, -0.48], [0.24 * s, 0.00, -0.28]));
    }
    for (suf, s) in [("_lf", 1.0f32), ("_rf", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("thigh{suf}"), Some(3), [0.24 * s, 0.85, 0.45], [0.24 * s, 0.45, 0.30]));
        bones.push(bone(&format!("shin{suf}"), Some(i), [0.24 * s, 0.45, 0.30], [0.24 * s, 0.06, 0.44]));
        bones.push(bone(&format!("foot{suf}"), Some(i + 1), [0.24 * s, 0.06, 0.44], [0.24 * s, 0.00, 0.62]));
    }
    Rig { bones }
}

/// Sprawling lizard rig with laterally splayed limbs and a two-segment lumbar spine.
fn lizard_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.04, 0.0]),
        bone("hips", Some(0), [0.0, 0.16, -0.22], [0.0, 0.16, -0.07]),
        bone("spine_0", Some(1), [0.0, 0.16, -0.07], [0.0, 0.16, 0.07]),
        bone("spine_1", Some(2), [0.0, 0.16, 0.07], [0.0, 0.16, 0.22]),
        bone("chest", Some(3), [0.0, 0.16, 0.22], [0.0, 0.17, 0.34]),
        bone("head", Some(4), [0.0, 0.17, 0.34], [0.0, 0.18, 0.46]),
    ];
    for (suf, s) in [("_lh", 1.0f32), ("_rh", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("thigh{suf}"), Some(1), [0.06 * s, 0.16, -0.22], [0.22 * s, 0.17, -0.22]));
        bones.push(bone(&format!("shin{suf}"), Some(i), [0.22 * s, 0.17, -0.22], [0.24 * s, 0.02, -0.22]));
        bones.push(bone(&format!("foot{suf}"), Some(i + 1), [0.24 * s, 0.02, -0.22], [0.28 * s, 0.00, -0.14]));
    }
    for (suf, s) in [("_lf", 1.0f32), ("_rf", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("thigh{suf}"), Some(4), [0.06 * s, 0.16, 0.22], [0.22 * s, 0.17, 0.22]));
        bones.push(bone(&format!("shin{suf}"), Some(i), [0.22 * s, 0.17, 0.22], [0.24 * s, 0.02, 0.22]));
        bones.push(bone(&format!("foot{suf}"), Some(i + 1), [0.24 * s, 0.02, 0.22], [0.28 * s, 0.00, 0.30]));
    }
    Rig { bones }
}

/// Biped bird rig with 3-segment avian Z-legs (`femur` → `tibiotarsus` → `tarsometatarsus`)
/// plus elevated wings (`humerus` → `ulna`) that `auto_body` must NOT treat as legs.
fn bird_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.05, 0.0]),
        bone("hips", Some(0), [0.0, 0.36, -0.02], [0.0, 0.40, 0.04]),
        bone("spine", Some(1), [0.0, 0.40, 0.04], [0.0, 0.46, 0.10]),
        bone("chest", Some(2), [0.0, 0.46, 0.10], [0.0, 0.54, 0.14]),
        bone("head", Some(3), [0.0, 0.54, 0.14], [0.0, 0.58, 0.24]),
    ];
    // Elevated wings: must be ignored by leg auto-detection.
    for (suf, s) in [("_l", 1.0f32), ("_r", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("humerus{suf}"), Some(3), [0.08 * s, 0.46, 0.08], [0.22 * s, 0.46, 0.02]));
        bones.push(bone(&format!("ulna{suf}"), Some(i), [0.22 * s, 0.46, 0.02], [0.36 * s, 0.44, -0.04]));
    }
    // 3-segment avian Z-legs.
    for (suf, s) in [("_l", 1.0f32), ("_r", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("femur{suf}"), Some(1), [0.06 * s, 0.36, -0.02], [0.06 * s, 0.27, 0.06]));
        bones.push(bone(&format!("tibiotarsus{suf}"), Some(i), [0.06 * s, 0.27, 0.06], [0.06 * s, 0.13, -0.04]));
        bones.push(bone(&format!("tarsometatarsus{suf}"), Some(i + 1), [0.06 * s, 0.13, -0.04], [0.06 * s, 0.00, 0.02]));
    }
    Rig { bones }
}

struct LegShape {
    coxa_r: f32,
    femur_r: f32,
    femur_up: f32,
    tibia_r: f32,
    tibia_drop: f32,
    tarsus_r: f32,
}

/// Helper for radially fanned 4-segment arthropod legs (`coxa` → `femur` → `tibia` → `tarsus`).
fn push_arthropod_leg(bones: &mut Vec<Bone>, parent: usize, side: &str, root: [f32; 3], dir_xz: [f32; 2], s: LegShape) {
    let i = bones.len();
    let p0 = root;
    let p1 = [p0[0] + dir_xz[0] * s.coxa_r, p0[1], p0[2] + dir_xz[1] * s.coxa_r];
    let p2 = [p1[0] + dir_xz[0] * s.femur_r, p1[1] + s.femur_up, p1[2] + dir_xz[1] * s.femur_r];
    let p3 = [p2[0] + dir_xz[0] * s.tibia_r, p2[1] - s.tibia_drop, p2[2] + dir_xz[1] * s.tibia_r];
    let p4 = [p3[0] + dir_xz[0] * s.tarsus_r, 0.0, p3[2] + dir_xz[1] * s.tarsus_r];
    bones.push(bone(&format!("coxa_{side}"), Some(parent), p0, p1));
    bones.push(bone(&format!("femur_{side}"), Some(i), p1, p2));
    bones.push(bone(&format!("tibia_{side}"), Some(i + 1), p2, p3));
    bones.push(bone(&format!("tarsus_{side}"), Some(i + 2), p3, p4));
}

/// 6-legged ant rig (`coxa` → `femur` → `tibia` → `tarsus`).
fn ant_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.04, 0.0]),
        bone("thorax", Some(0), [0.0, 0.16, 0.0], [0.0, 0.17, 0.14]),
        bone("head", Some(1), [0.0, 0.17, 0.16], [0.0, 0.17, 0.28]),
        bone("abdomen", Some(1), [0.0, 0.16, -0.14], [0.0, 0.16, -0.32]),
    ];
    let layout = [
        ("l1", [0.06, 0.16, 0.10], [0.85, 0.52]),
        ("r1", [-0.06, 0.16, 0.10], [-0.85, 0.52]),
        ("l2", [0.06, 0.16, 0.00], [1.00, 0.00]),
        ("r2", [-0.06, 0.16, 0.00], [-1.00, 0.00]),
        ("l3", [0.06, 0.16, -0.10], [0.85, -0.52]),
        ("r3", [-0.06, 0.16, -0.10], [-0.85, -0.52]),
    ];
    for (side, root, dir) in layout {
        push_arthropod_leg(&mut bones, 1, side, root, dir, LegShape { coxa_r: 0.045, femur_r: 0.115, femur_up: 0.07, tibia_r: 0.095, tibia_drop: 0.11, tarsus_r: 0.035 });
    }
    Rig { bones }
}

/// 8-legged spider rig (`coxa` → `femur` → `tibia` → `tarsus`, `MAX_LIMBS = 8`).
fn spider_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.04, 0.0]),
        bone("cephalothorax", Some(0), [0.0, 0.18, 0.05], [0.0, 0.18, 0.15]),
        bone("head", Some(1), [0.0, 0.18, 0.15], [0.0, 0.18, 0.22]),
        bone("abdomen", Some(1), [0.0, 0.19, -0.08], [0.0, 0.21, -0.30]),
    ];
    let pairs: [(&str, &str, f32, f32); 4] = [
        ("l1", "r1", 0.12, 55.0_f32.to_radians()),
        ("l2", "r2", 0.07, 18.0_f32.to_radians()),
        ("l3", "r3", 0.02, -18.0_f32.to_radians()),
        ("l4", "r4", -0.03, -55.0_f32.to_radians()),
    ];
    for (ls, rs, z, ang) in pairs {
        let (dz, dx) = specula_core::dmath::sin_cos(ang);
        let shape = || LegShape { coxa_r: 0.05, femur_r: 0.13, femur_up: 0.10, tibia_r: 0.11, tibia_drop: 0.14, tarsus_r: 0.04 };
        push_arthropod_leg(&mut bones, 1, ls, [0.06, 0.18, z], [dx, dz], shape());
        push_arthropod_leg(&mut bones, 1, rs, [-0.06, 0.18, z], [-dx, dz], shape());
    }
    Rig { bones }
}

/// Exact EXEMPLARIA.md lines 46–58 probe: 18-bone digitigrade wolf/dog (`h = 0.62 m`) across
/// `lateral_walk` (`Fr = 0.25`), `trot` (`Fr = 1.0`), and `rotary_gallop` (`Fr = 3.0`), using
/// `"body": "auto"` and Froude-derived stride/period/fore-hind duties.
#[test]
fn exemplaria_quadruped_probe_passes_all_checks() {
    let skel = Skeleton::from_rig(&dog_rig()).unwrap();
    let json = r#"{
        "anims": 1,
        "clips": [
            { "name": "walk", "kind": "gait", "body": "auto", "pattern": "lateral_walk", "froude": 0.25 },
            { "name": "trot", "kind": "gait", "body": "auto", "pattern": "trot", "froude": 1.0 },
            { "name": "gallop", "kind": "gait", "body": "auto", "pattern": "rotary_gallop", "froude": 3.0 },
            { "name": "pace", "kind": "gait", "body": "auto", "pattern": "pace", "froude": 1.0 },
            { "name": "transverse", "kind": "gait", "body": "auto", "pattern": "transverse_gallop", "froude": 2.8 },
            { "name": "bound", "kind": "gait", "body": "auto", "pattern": "bound", "froude": 2.6 }
        ]
    }"#;
    let set = AnimSet::load(json, skel.clone()).unwrap_or_else(|e| panic!("{e}"));
    // Verify Alexander & Jayes Froude stride & period on lateral_walk (Fr=0.25, h=0.62 -> 0.93 m, 0.75 s).
    let walk = set.clip(set.id("walk").unwrap());
    assert!((walk.distance - 0.93).abs() < 0.01, "walk stride {}", walk.distance);
    assert!((walk.duration - 0.75).abs() < 0.01, "walk period {}", walk.duration);
    for clip_name in ["walk", "trot", "gallop", "pace", "transverse", "bound"] {
        assert_clean_gait(&set, "wolf", clip_name, true);
    }
    // Verify rotary_gallop actively flexes and extends the lumbar spine (C2 §4).
    let gallop_id = set.id("gallop").unwrap();
    let spine_idx = set.skeleton.find("spine").unwrap();
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    let mut pose = set.skeleton.rest_pose();
    for k in 0..=24 {
        let t = set.clip(gallop_id).duration * k as f32 / 24.0;
        specula_anim::blend::sample(&set.skeleton, set.clip(gallop_id), set.track_bones(gallop_id), t, specula_anim::blend::Base::Rest, &mut pose);
        let pitch = specula_anim::math::euler_of(pose.local[spine_idx].r)[0];
        min_x = min_x.min(pitch);
        max_x = max_x.max(pitch);
    }
    assert!(max_x - min_x > 20.0, "rotary_gallop should visibly flex/extend spine, got range [{min_x:.1}, {max_x:.1}] deg");
    // Determinism: reloading produces identical pose hashes bit-for-bit.
    let again = AnimSet::load(json, skel).unwrap();
    for clip_name in ["walk", "trot", "gallop"] {
        assert_eq!(
            measure::pose_hash(&set, set.id(clip_name).unwrap(), 0.01).unwrap(),
            measure::pose_hash(&again, again.id(clip_name).unwrap(), 0.01).unwrap(),
            "non-deterministic {clip_name}"
        );
    }
}

/// Unguligrade horse (`lateral_walk`, `trot`, `canter`), plantigrade bear (`lateral_walk`), and
/// sprawling lizard (`sprawl_walk`) all pass `check_clip`, `footfalls`, `stride`, and determinism.
#[test]
fn unguligrade_plantigrade_and_sprawling_quadrupeds_pass() {
    let horse_json = r#"{
        "anims": 1,
        "clips": [
            { "name": "walk", "kind": "gait", "body": "auto", "foot_posture": "unguligrade", "pattern": "lateral_walk", "froude": 0.25 },
            { "name": "trot", "kind": "gait", "body": "auto", "foot_posture": "unguligrade", "pattern": "trot", "froude": 1.0 },
            { "name": "canter", "kind": "gait", "body": "auto", "foot_posture": "unguligrade", "pattern": "canter", "froude": 2.0 }
        ]
    }"#;
    let horse = AnimSet::load(horse_json, Skeleton::from_rig(&horse_rig()).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    for clip_name in ["walk", "trot", "canter"] {
        assert_clean_gait(&horse, "horse", clip_name, true);
    }
    let horse_again = AnimSet::load(horse_json, Skeleton::from_rig(&horse_rig()).unwrap()).unwrap();
    assert_eq!(measure::pose_hash(&horse, horse.id("canter").unwrap(), 0.01).unwrap(), measure::pose_hash(&horse_again, horse_again.id("canter").unwrap(), 0.01).unwrap());

    let bear_json = r#"{
        "anims": 1,
        "clips": [
            { "name": "walk", "kind": "gait", "body": "auto", "foot_posture": "plantigrade", "pattern": "lateral_walk", "froude": 0.20, "duties": { "fore": 0.66, "hind": 0.69 } }
        ]
    }"#;
    let bear = AnimSet::load(bear_json, Skeleton::from_rig(&bear_rig()).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    assert_clean_gait(&bear, "bear", "walk", true);
    let bear_again = AnimSet::load(bear_json, Skeleton::from_rig(&bear_rig()).unwrap()).unwrap();
    assert_eq!(measure::pose_hash(&bear, bear.id("walk").unwrap(), 0.01).unwrap(), measure::pose_hash(&bear_again, bear_again.id("walk").unwrap(), 0.01).unwrap());

    let lizard_json = r#"{
        "anims": 1,
        "clips": [
            { "name": "crawl", "kind": "gait", "body": "auto", "pattern": "sprawl_walk", "stride": 0.24, "duration": 1.0 }
        ]
    }"#;
    let lizard = AnimSet::load(lizard_json, Skeleton::from_rig(&lizard_rig()).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    assert_clean_gait(&lizard, "lizard", "crawl", true);
    let lizard_again = AnimSet::load(lizard_json, Skeleton::from_rig(&lizard_rig()).unwrap()).unwrap();
    assert_eq!(measure::pose_hash(&lizard, lizard.id("crawl").unwrap(), 0.01).unwrap(), measure::pose_hash(&lizard_again, lizard_again.id("crawl").unwrap(), 0.01).unwrap());
}

/// Biped bird (`hop` and `biped_walk`), 6-leg ant (`tripod`, `tetrapod`, `wave`), and 8-leg
/// spider (`spider`, 8-leg `wave`) all pass `check_clip`, `footfalls`, `stride`, and determinism.
#[test]
fn bird_ant_and_spider_gaits_pass() {
    let bird_json = r#"{
        "anims": 1,
        "clips": [
            { "name": "hop", "kind": "gait", "body": "auto", "pattern": "hop", "stride": 0.42, "duration": 0.45 },
            { "name": "walk", "kind": "gait", "body": "auto", "pattern": "biped_walk", "froude": 0.25 }
        ]
    }"#;
    let bird = AnimSet::load(bird_json, Skeleton::from_rig(&bird_rig()).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    // Confirm wings were NOT detected as legs (only 2 footstep events: left & right tarsometatarsus).
    assert_eq!(bird.clip(bird.id("hop").unwrap()).events.len(), 2);
    assert_clean_gait(&bird, "bird", "hop", true);
    assert_clean_gait(&bird, "bird", "walk", true);
    let bird_again = AnimSet::load(bird_json, Skeleton::from_rig(&bird_rig()).unwrap()).unwrap();
    assert_eq!(measure::pose_hash(&bird, bird.id("hop").unwrap(), 0.01).unwrap(), measure::pose_hash(&bird_again, bird_again.id("hop").unwrap(), 0.01).unwrap());

    let ant_json = r#"{
        "anims": 1,
        "clips": [
            { "name": "tripod", "kind": "gait", "body": "auto", "pattern": "tripod", "stride": 0.22, "duration": 0.6 },
            { "name": "tetrapod", "kind": "gait", "body": "auto", "pattern": "tetrapod", "stride": 0.18, "duration": 0.8 },
            { "name": "wave", "kind": "gait", "body": "auto", "pattern": "wave", "stride": 0.16, "duration": 1.0 }
        ]
    }"#;
    let ant = AnimSet::load(ant_json, Skeleton::from_rig(&ant_rig()).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    for clip_name in ["tripod", "tetrapod", "wave"] {
        assert_clean_gait(&ant, "ant", clip_name, true);
    }
    let ant_again = AnimSet::load(ant_json, Skeleton::from_rig(&ant_rig()).unwrap()).unwrap();
    assert_eq!(measure::pose_hash(&ant, ant.id("tripod").unwrap(), 0.01).unwrap(), measure::pose_hash(&ant_again, ant_again.id("tripod").unwrap(), 0.01).unwrap());

    let spider_json = r#"{
        "anims": 1,
        "clips": [
            { "name": "spider", "kind": "gait", "body": "auto", "pattern": "spider", "stride": 0.26, "duration": 0.7 },
            { "name": "wave", "kind": "gait", "body": "auto", "pattern": "wave", "stride": 0.20, "duration": 1.1 }
        ]
    }"#;
    let spider = AnimSet::load(spider_json, Skeleton::from_rig(&spider_rig()).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    assert_clean_gait(&spider, "spider", "spider", true);
    assert_clean_gait(&spider, "spider", "wave", true);
    let spider_again = AnimSet::load(spider_json, Skeleton::from_rig(&spider_rig()).unwrap()).unwrap();
    assert_eq!(measure::pose_hash(&spider, spider.id("spider").unwrap(), 0.01).unwrap(), measure::pose_hash(&spider_again, spider_again.id("spider").unwrap(), 0.01).unwrap());
}

/// Per-leg duty arrays (`duties: [...]`) and Clip JSON serialization round-trip `gait` metadata
/// losslessly.
#[test]
fn per_leg_duties_and_gait_meta_json_round_trip() {
    let skel = Skeleton::from_rig(&dog_rig()).unwrap();
    let json = r#"{
        "anims": 1,
        "clips": [
            { "name": "walk", "kind": "gait", "body": "auto", "pattern": "lateral_walk", "stride": 0.90, "duration": 0.75, "duties": [0.68, 0.68, 0.62, 0.62] }
        ]
    }"#;
    let set = AnimSet::load(json, skel.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert_clean_gait(&set, "wolf", "walk", true);
    let clip = set.clip(set.id("walk").unwrap());
    let encoded = clip.to_json();
    let decoded = Clip::from_json(&encoded, "").unwrap();
    assert_eq!(decoded.gait, clip.gait);
    assert_eq!(decoded.gait.as_ref().unwrap().pattern.as_deref(), Some("lateral_walk"));
    assert_eq!(decoded.gait.as_ref().unwrap().legs.len(), 4);
}

/// Fault-catching tests: `footfalls` catches fake lunges, mismatched patterns, and swapped legs;
/// `stride` catches out-of-band tiny shuffles and impossible splits.
#[test]
fn footfalls_and_stride_checks_catch_faults() {
    let skel = Skeleton::from_rig(&dog_rig()).unwrap();
    let rules = MotionRules::default();

    // 1. Fake lunge: all four legs move simultaneously (phase 0.0) while tagged as `lateral_walk`.
    let lunge_set = AnimSet::load(
        r#"{
            "anims": 1,
            "clips": [{
                "name": "fake_lunge", "kind": "gait", "duration": 0.8, "stride": 0.9,
                "pelvis": "hips", "spine": ["spine", "chest", "neck"], "head": "head",
                "pattern": "lateral_walk",
                "legs": [
                    { "thigh": "thigh_lh", "shin": "shin_lh", "foot": "foot_lh", "phase": 0.0 },
                    { "thigh": "thigh_rh", "shin": "shin_rh", "foot": "foot_rh", "phase": 0.0 },
                    { "thigh": "thigh_lf", "shin": "shin_lf", "foot": "foot_lf", "phase": 0.0 },
                    { "thigh": "thigh_rf", "shin": "shin_rf", "foot": "foot_rf", "phase": 0.0 }
                ]
            }]
        }"#,
        skel.clone(),
    )
    .unwrap();
    let rep = checks::check_clip(&lunge_set, "wolf", lunge_set.id("fake_lunge").unwrap(), &rules, None);
    let ff = find_check(&rep, "footfalls");
    assert!(!ff.passed, "fake lunge with simultaneous feet must fail footfalls: {ff:?}");

    // 2. Swapped forelegs: `lf` and `rf` phases swapped relative to `lateral_walk`.
    let swapped_set = AnimSet::load(
        r#"{
            "anims": 1,
            "clips": [{
                "name": "swapped", "kind": "gait", "duration": 0.75, "stride": 0.92,
                "pelvis": "hips", "spine": ["spine", "chest", "neck"], "head": "head",
                "pattern": "lateral_walk",
                "legs": [
                    { "thigh": "thigh_lh", "shin": "shin_lh", "foot": "foot_lh", "phase": 0.0 },
                    { "thigh": "thigh_rh", "shin": "shin_rh", "foot": "foot_rh", "phase": 0.50 },
                    { "thigh": "thigh_lf", "shin": "shin_lf", "foot": "foot_lf", "phase": 0.67 },
                    { "thigh": "thigh_rf", "shin": "shin_rf", "foot": "foot_rf", "phase": 0.16 }
                ]
            }]
        }"#,
        skel.clone(),
    )
    .unwrap();
    let rep = checks::check_clip(&swapped_set, "wolf", swapped_set.id("swapped").unwrap(), &rules, None);
    let ff = find_check(&rep, "footfalls");
    assert!(!ff.passed && ff.value > 0.4, "swapped forelegs must fail footfalls: {ff:?}");

    // 3. Mismatched gait pattern: trot motion re-tagged as `lateral_walk`.
    let mut trot_clip = AnimSet::load(
        r#"{ "anims": 1, "clips": [{ "name": "trot", "kind": "gait", "body": "auto", "pattern": "trot", "froude": 1.0 }] }"#,
        skel.clone(),
    )
    .unwrap()
    .clip(specula_anim::ClipId(0))
    .clone();
    trot_clip.gait = Some(GaitMeta { pattern: Some("lateral_walk".into()), froude: Some(1.0), hip_height: Some(0.62), legs: Vec::new() });
    let mut retagged = AnimSet::new(skel.clone());
    let id = retagged.add(trot_clip).unwrap();
    let rep = checks::check_footfalls(&retagged, "wolf", id, &rules, None);
    let ff = find_check(&rep, "footfalls");
    assert!(!ff.passed, "trot motion tagged as lateral_walk must fail footfalls: {ff:?}");

    // 4. Out-of-band stride: tiny shuffle (0.15 m vs expected 0.93 m at Fr = 0.25, h = 0.62 m).
    let shuffle = AnimSet::load(
        r#"{ "anims": 1, "clips": [{ "name": "shuffle", "kind": "gait", "body": "auto", "pattern": "lateral_walk", "froude": 0.25, "stride": 0.15, "duration": 0.75 }] }"#,
        skel.clone(),
    )
    .unwrap();
    let rep = checks::check_clip(&shuffle, "wolf", shuffle.id("shuffle").unwrap(), &rules, None);
    let st = find_check(&rep, "stride");
    assert!(!st.passed && st.value > 0.7, "tiny shuffle must fail stride check: {st:?}");

    // 5. Out-of-band stride: impossible split (2.60 m declared on a Fr = 0.25 walk clip).
    let mut split_clip = AnimSet::load(
        r#"{ "anims": 1, "clips": [{ "name": "walk", "kind": "gait", "body": "auto", "pattern": "lateral_walk", "froude": 0.25 }] }"#,
        skel.clone(),
    )
    .unwrap()
    .clip(specula_anim::ClipId(0))
    .clone();
    split_clip.distance = 2.60;
    let mut split_set = AnimSet::new(skel.clone());
    let sid = split_set.add(split_clip).unwrap();
    let rep = checks::check_stride(&split_set, "wolf", sid, &rules);
    let st = find_check(&rep, "stride");
    assert!(!st.passed && st.value > 1.0, "impossible split stride must fail stride check: {st:?}");

    // 6. Frozen/dragging lunge (feet never lift off ground) fails `footfalls` with missing_contact.
    let frozen = Clip::from_json(
        &Json::parse(
            r#"{
                "name": "drag", "duration": 0.8, "loop": "loop", "distance": 0.9,
                "tracks": [{ "bone": "chest", "channel": "rotation", "times": [0, 0.8], "values": [[0, 0, 0], [0, 0, 0]] }],
                "gait": {
                    "pattern": "lateral_walk", "hip_height": 0.62,
                    "legs": [
                        { "bone": "foot_lh", "phase": 0.0, "duty": 0.65 },
                        { "bone": "foot_lf", "phase": 0.16, "duty": 0.63 },
                        { "bone": "foot_rh", "phase": 0.50, "duty": 0.65 },
                        { "bone": "foot_rf", "phase": 0.67, "duty": 0.63 }
                    ]
                }
            }"#,
        )
        .unwrap(),
        "",
    )
    .unwrap();
    assert_eq!(frozen.gait.as_ref().unwrap().legs[0], FootfallSpec { bone: "foot_lh".into(), phase: 0.0, duty: 0.65 });
    let mut drag_set = AnimSet::new(skel);
    let did = drag_set.add(frozen).unwrap();
    let rep = checks::check_footfalls(&drag_set, "wolf", did, &rules, None);
    let ff = find_check(&rep, "footfalls");
    assert!(!ff.passed && ff.value >= 1.0, "frozen/dragging feet must fail footfalls: {ff:?}");
}

/// Mirrors `exemplaria/plans/wolf.plan.json`'s exact bone layout (`front_upper_l/r` →
/// `front_lower_l/r` → `front_paw_l/r`, `hind_upper_l/r` → `hind_lower_l/r` → `hind_paw_l/r`,
/// plus `jaw` and `tail_base`/`tail_tip`), proving `"body": "auto"` and `feet_of` work out of
/// the box for Wave 1 Track A+B integration.
fn wolf_plan_rig() -> Rig {
    let mut bones = vec![
        bone("root", None, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        bone("pelvis", Some(0), [0.0, 0.70, -0.35], [0.0, 0.71, -0.15]),
        bone("spine", Some(1), [0.0, 0.71, -0.15], [0.0, 0.70, 0.08]),
        bone("chest", Some(2), [0.0, 0.70, 0.08], [0.0, 0.74, 0.32]),
        bone("neck", Some(3), [0.0, 0.74, 0.32], [0.0, 0.85, 0.45]),
        bone("head", Some(4), [0.0, 0.85, 0.45], [0.0, 0.84, 0.70]),
        bone("jaw", Some(5), [0.0, 0.83, 0.51], [0.0, 0.81, 0.69]),
        bone("tail_base", Some(1), [0.0, 0.69, -0.50], [0.0, 0.58, -0.76]),
        bone("tail_tip", Some(7), [0.0, 0.58, -0.76], [0.0, 0.36, -1.02]),
    ];
    for (suf, s) in [("_l", 1.0f32), ("_r", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("front_upper{suf}"), Some(3), [0.135 * s, 0.62, 0.20], [0.120 * s, 0.44, 0.13]));
        bones.push(bone(&format!("front_lower{suf}"), Some(i), [0.120 * s, 0.44, 0.13], [0.112 * s, 0.13, 0.16]));
        bones.push(bone(&format!("front_paw{suf}"), Some(i + 1), [0.112 * s, 0.13, 0.16], [0.112 * s, 0.03, 0.25]));
    }
    for (suf, s) in [("_l", 1.0f32), ("_r", -1.0)] {
        let i = bones.len();
        bones.push(bone(&format!("hind_upper{suf}"), Some(1), [0.138 * s, 0.63, -0.35], [0.125 * s, 0.45, -0.31]));
        bones.push(bone(&format!("hind_lower{suf}"), Some(i), [0.125 * s, 0.45, -0.31], [0.114 * s, 0.23, -0.47]));
        bones.push(bone(&format!("hind_paw{suf}"), Some(i + 1), [0.114 * s, 0.23, -0.47], [0.114 * s, 0.03, -0.38]));
    }
    Rig { bones }
}

#[test]
fn wolf_plan_bone_layout_auto_detects_and_passes() {
    let skel = Skeleton::from_rig(&wolf_plan_rig()).unwrap();
    // Verify `feet_of` fallback finds all four `*_paw_*` bones even on a clip without footstep events.
    let empty = AnimSet::new(skel.clone());
    let fallback_feet: Vec<&str> = checks::feet_of(&empty, None, None).into_iter().map(|b| empty.skeleton.names[b].as_str()).collect();
    assert_eq!(fallback_feet, ["front_paw_l", "front_paw_r", "hind_paw_l", "hind_paw_r"]);

    let json = r#"{
        "anims": 1,
        "clips": [
            { "name": "walk", "kind": "gait", "body": "auto", "pattern": "lateral_walk", "froude": 0.25 },
            { "name": "trot", "kind": "gait", "body": "auto", "pattern": "trot", "froude": 1.0 }
        ]
    }"#;
    let set = AnimSet::load(json, skel).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(set.clip(set.id("walk").unwrap()).events.len(), 4, "auto_body should detect all 4 wolf.plan.json legs");
    assert_clean_gait(&set, "wolf_plan", "walk", true);
    assert_clean_gait(&set, "wolf_plan", "trot", true);
}

#[test]
fn non_cursorial_and_elephant_stride_laws_wire_through_gait_generator() {
    let skel = Skeleton::from_rig(&dog_rig()).unwrap();
    let json = r#"{
        "anims": 1,
        "clips": [
            { "name": "trot_curs", "kind": "gait", "body": "auto", "pattern": "trot", "froude": 0.90, "stride_law": "cursorial" },
            { "name": "trot_nonc", "kind": "gait", "body": "auto", "pattern": "trot", "froude": 0.90, "stride_law": "non_cursorial", "duration": 0.695 },
            { "name": "walk_ele", "kind": "gait", "body": "auto", "pattern": "lateral_walk", "froude": 0.14, "stride_law": "elephant", "duration": 0.952 }
        ]
    }"#;
    let set = AnimSet::load(json, skel).unwrap_or_else(|e| panic!("{e}"));
    let c_curs = set.clip(set.id("trot_curs").unwrap());
    let c_nonc = set.clip(set.id("trot_nonc").unwrap());
    let c_ele = set.clip(set.id("walk_ele").unwrap());
    // C2 §3 non-cursorial (2.7 * Fr^0.28) gives ~44% longer running stride than cursorial (1.9 * Fr^0.40) at Fr = 0.90.
    let ratio = c_nonc.distance / c_curs.distance;
    assert!((ratio - 1.438).abs() < 0.03, "expected ~1.438 non-cursorial/cursorial stride ratio, got {ratio:.3}");
    assert_clean_gait(&set, "dog", "trot_nonc", true);
    assert_clean_gait(&set, "dog", "walk_ele", true);
    assert!(c_ele.distance > 0.7 && c_ele.distance < 1.1, "elephant stride={}", c_ele.distance);
}
