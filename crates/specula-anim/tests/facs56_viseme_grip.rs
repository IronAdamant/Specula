//! Comprehensive deterministic tests for:
//! 1. Full Split L/R FACS-56 + Hand PSD Blendshape & 13-rule Nonlinear Corrective Solver (`blendshape.rs`)
//! 2. 15 Standard Speech Visemes & C1-continuous Co-articulation (`viseme.rs`)
//! 3. Hybrid Arc-Bone Eyelid Roll, Mid-Blink Corneal Clearance & Vertical Gaze Follow-Through (`au.rs`)
//! 4. Refined Multi-Prop Thumb Opposition & Staggered Finger Arch across 14/24/28/32 mm handles (`interact.rs`)

#![allow(clippy::disallowed_methods, reason = "test harness, not simulation code")]

use std::collections::BTreeSet;

use specula_anim::facial::blendshape::{idx, BODY_PSD_COUNT, TOTAL_SHAPE_COUNT};
use specula_anim::facial::{
    blend_viseme_sequence, preset_au, solve_blendshape_weights, solve_morph_weights,
    solve_wrinkle_weights, solve_wrinkle_weights_lr, solve_wrinkle_zones_lr, viseme_to_au,
    viseme_to_blendshapes, Au, AuState, FaceBones, SideMask, Viseme, ATOMIC_SHAPES,
    ATOMIC_SHAPE_COUNT, CORRECTIVE_SHAPES, CORRECTIVE_SHAPE_COUNT, FACIAL_ATOMIC_COUNT,
    HAND_PSD_COUNT,
};
use specula_anim::interact::{
    solve_scene, GripKind, HandSide, InteractActor, InteractionContract,
};
use specula_anim::math::{math3, qangle_deg, qeuler, qrot, Affine, V3};
use specula_anim::secondary::WindField;
use specula_anim::Skeleton;
use specula_model::{Bone, ModelLandmark, Rig};

#[test]
fn atomic_and_corrective_vocabularies_are_canonical_and_unique() {
    assert_eq!(FACIAL_ATOMIC_COUNT, 56);
    assert_eq!(HAND_PSD_COUNT, 4);
    assert_eq!(BODY_PSD_COUNT, 6);
    assert_eq!(ATOMIC_SHAPE_COUNT, 66);
    assert_eq!(ATOMIC_SHAPES.len(), 66);
    assert_eq!(CORRECTIVE_SHAPE_COUNT, 13);
    assert_eq!(CORRECTIVE_SHAPES.len(), 13);
    assert_eq!(TOTAL_SHAPE_COUNT, 79);

    let atomic_set: BTreeSet<&str> = ATOMIC_SHAPES.iter().copied().collect();
    assert_eq!(atomic_set.len(), ATOMIC_SHAPE_COUNT, "duplicate atomic blendshape name");
    let corr_set: BTreeSet<&str> = CORRECTIVE_SHAPES.iter().map(|r| r.name).collect();
    assert_eq!(corr_set.len(), CORRECTIVE_SHAPE_COUNT, "duplicate corrective name");
    assert!(atomic_set.is_disjoint(&corr_set), "atomic and corrective names must not collide");

    assert_eq!(ATOMIC_SHAPES[idx::BROW_DOWN_L], "browDownL");
    assert_eq!(ATOMIC_SHAPES[idx::EYE_BLINK_L], "eyeBlinkL");
    assert_eq!(ATOMIC_SHAPES[idx::JAW_OPEN], "jawOpen");
    assert_eq!(ATOMIC_SHAPES[idx::MOUTH_UPPER_LIP_TIGHTEN], "mouthUpperLipTighten");
    assert_eq!(ATOMIC_SHAPES[idx::NOSTRIL_FLARE], "nostrilFlare");
    assert_eq!(ATOMIC_SHAPES[idx::HAND_GRIP_PAD_L], "handGripPadL");
    assert_eq!(ATOMIC_SHAPES[idx::THUMB_OPPOSE_WEB_R], "thumbOpposeWebR");
    assert_eq!(ATOMIC_SHAPES[idx::WRIST_TWIST_PAD_L], "wristTwistPadL");
    assert_eq!(ATOMIC_SHAPES[idx::WRIST_TWIST_PAD_R], "wristTwistPadR");
    assert_eq!(ATOMIC_SHAPES[idx::SHOULDER_RAISE_PAD_L], "shoulderRaisePadL");
    assert_eq!(ATOMIC_SHAPES[idx::SHOULDER_RAISE_PAD_R], "shoulderRaisePadR");
    assert_eq!(ATOMIC_SHAPES[idx::HIP_FLEX_PAD_L], "hipFlexPadL");
    assert_eq!(ATOMIC_SHAPES[idx::HIP_FLEX_PAD_R], "hipFlexPadR");
}

#[test]
fn blendshape_solver_preserves_true_lr_asymmetry_and_gaze_follow_through() {
    // Neutral rest must produce strictly zero weights everywhere.
    let neutral = solve_blendshape_weights(&AuState::zero(), [0.0; 2], [0.0; 2]);
    assert!(neutral.atomic.iter().all(|&w| w == 0.0));
    assert!(neutral.corrective.iter().all(|&w| w == 0.0));
    assert!(neutral.to_weight_map(0.0).is_empty());

    // 1. Left wink fires eyeBlinkL without moving eyeBlinkR.
    let mut wink_l = AuState::zero();
    wink_l.set_lr(Au::Au46, 1.0, 0.0);
    let w_wink = solve_blendshape_weights(&wink_l, [0.0; 2], [0.0; 2]);
    assert!((w_wink.get("eyeBlinkL").unwrap() - 1.0).abs() < 1e-6);
    assert_eq!(w_wink.get("eyeBlinkR").unwrap(), 0.0);

    // 2. Unilateral right sneer + brow furrow fires ONLY right side & right corrective.
    let mut sneer_r = AuState::zero();
    sneer_r.set_masked(Au::Au4, SideMask::Right, 0.85);
    sneer_r.set_masked(Au::Au9, SideMask::Right, 0.70);
    sneer_r.set_masked(Au::Au10, SideMask::Right, 0.60);
    let w_sneer = solve_blendshape_weights(&sneer_r, [0.0; 2], [0.0; 2]);
    assert_eq!(w_sneer.get("browDownL").unwrap(), 0.0);
    assert!(w_sneer.get("browDownR").unwrap() > 0.90);
    assert_eq!(w_sneer.get("noseSneerL").unwrap(), 0.0);
    assert!(w_sneer.get("noseSneerR").unwrap() > 0.90);
    assert_eq!(w_sneer.get("mouthUpperUpL").unwrap(), 0.0);
    assert!(w_sneer.get("mouthUpperUpR").unwrap() > 0.70);
    assert_eq!(w_sneer.get("corr_browDownL_sneerL").unwrap(), 0.0);
    assert!(w_sneer.get("corr_browDownR_sneerR").unwrap() > 0.85);

    // 3. Gaze yaw (+left) and pitch (-up / +down) map to exact ARKit look channels.
    let mut gaze_ul = AuState::zero();
    gaze_ul.gaze_deg = [20.0, -14.4]; // looking left (+X) and up (-pitch)
    let w_ul = solve_blendshape_weights(&gaze_ul, [0.0; 2], [0.0; 2]);
    assert!((w_ul.get("eyeLookOutL").unwrap() - 0.8).abs() < 1e-5);
    assert!((w_ul.get("eyeLookInR").unwrap() - 0.8).abs() < 1e-5);
    assert_eq!(w_ul.get("eyeLookInL").unwrap(), 0.0);
    assert_eq!(w_ul.get("eyeLookOutR").unwrap(), 0.0);
    assert!((w_ul.get("eyeLookUpL").unwrap() - 0.8).abs() < 1e-5);
    assert!((w_ul.get("eyeLookUpR").unwrap() - 0.8).abs() < 1e-5);
    assert_eq!(w_ul.get("eyeLookDownL").unwrap(), 0.0);
    assert_eq!(w_ul.get("eyeLookDownR").unwrap(), 0.0);

    let mut gaze_dr = AuState::zero();
    gaze_dr.gaze_deg = [-12.5, 9.0]; // looking right (-X) and down (+pitch)
    let w_dr = solve_blendshape_weights(&gaze_dr, [0.0; 2], [0.0; 2]);
    assert!((w_dr.get("eyeLookInL").unwrap() - 0.5).abs() < 1e-5);
    assert!((w_dr.get("eyeLookOutR").unwrap() - 0.5).abs() < 1e-5);
    assert!((w_dr.get("eyeLookDownL").unwrap() - 0.5).abs() < 1e-5);
    assert!((w_dr.get("eyeLookDownR").unwrap() - 0.5).abs() < 1e-5);
}

#[test]
fn all_13_corrective_rules_activate_as_exact_products_and_stay_bounded() {
    use specula_core::dmath;
    let gmean2 = |a: f32, b: f32| -> f32 {
        if a <= 0.0 || b <= 0.0 { 0.0 } else { (f64::from(a) * f64::from(b)).sqrt().clamp(0.0, 1.5) as f32 }
    };
    let gmean3 = |a: f32, b: f32, c: f32| -> f32 {
        if a <= 0.0 || b <= 0.0 || c <= 0.0 {
            0.0
        } else {
            let p = f64::from(a) * f64::from(b) * f64::from(c);
            dmath::exp_f64(dmath::ln_f64(p) / 3.0).clamp(0.0, 1.5) as f32
        }
    };

    // 1. corr_jawOpen_upperUp_lowerDown (shouting rage): geometric mean scales linearly at u = 0.5!
    let mut shout = AuState::zero();
    shout.set(Au::Au27, 0.9);
    shout.set(Au::Au10, 0.8);
    shout.set(Au::Au16, 0.7);
    let ws = solve_blendshape_weights(&shout, [0.0; 2], [0.0; 2]);
    let exp0 = gmean3(
        ws.atomic[idx::JAW_OPEN],
        0.5 * (ws.atomic[idx::MOUTH_UPPER_UP_L] + ws.atomic[idx::MOUTH_UPPER_UP_R]),
        0.5 * (ws.atomic[idx::MOUTH_LOWER_DOWN_L] + ws.atomic[idx::MOUTH_LOWER_DOWN_R]),
    );
    assert!(exp0 > 0.75, "shouting rage corrective must fire strongly, got {exp0}");
    assert!((ws.get("corr_jawOpen_upperUp_lowerDown").unwrap() - exp0).abs() < 1e-5);
    let mut shout_half = shout;
    shout_half.scale_channels(0.5, 0.5);
    let ws_half = solve_blendshape_weights(&shout_half, [0.0; 2], [0.0; 2]);
    let corr_full = ws.get("corr_jawOpen_upperUp_lowerDown").unwrap();
    let corr_half = ws_half.get("corr_jawOpen_upperUp_lowerDown").unwrap();
    assert!(
        (corr_half - 0.5 * corr_full).abs() < 1e-5,
        "mid-blend u=0.5 shout corrective must scale linearly (half={corr_half}, full={corr_full})"
    );

    // 2 & 3. corr_jawOpen_smileL / R
    let mut laugh_l = AuState::zero();
    laugh_l.set(Au::Au26, 0.8);
    laugh_l.set_lr(Au::Au12, 0.9, 0.0);
    let wl = solve_blendshape_weights(&laugh_l, [0.0; 2], [0.0; 2]);
    assert!((wl.get("corr_jawOpen_smileL").unwrap() - gmean2(wl.atomic[idx::JAW_OPEN], 0.9)).abs() < 1e-5);
    assert_eq!(wl.get("corr_jawOpen_smileR").unwrap(), 0.0);

    let mut laugh_r = AuState::zero();
    laugh_r.set(Au::Au26, 0.8);
    laugh_r.set_lr(Au::Au12, 0.0, 0.85);
    let wr = solve_blendshape_weights(&laugh_r, [0.0; 2], [0.0; 2]);
    assert!((wr.get("corr_jawOpen_smileR").unwrap() - gmean2(wr.atomic[idx::JAW_OPEN], 0.85)).abs() < 1e-5);
    assert_eq!(wr.get("corr_jawOpen_smileL").unwrap(), 0.0);

    // 4 & 5. corr_blinkL_squintL / R
    let mut wince = AuState::zero();
    wince.set_lr(Au::Au45, 0.9, 0.6);
    wince.set_lr(Au::Au6, 0.8, 0.5);
    let ww = solve_blendshape_weights(&wince, [0.0; 2], [0.0; 2]);
    assert!((ww.get("corr_blinkL_squintL").unwrap() - gmean2(0.9, 0.8)).abs() < 1e-5);
    assert!((ww.get("corr_blinkR_squintR").unwrap() - gmean2(0.6, 0.5)).abs() < 1e-5);

    // 6 & 7. corr_browDownL_sneerL / R
    let mut snarl = AuState::zero();
    snarl.set_lr(Au::Au4, 0.7, 0.4);
    snarl.set_lr(Au::Au9, 0.8, 0.5);
    let wsn = solve_blendshape_weights(&snarl, [0.0; 2], [0.0; 2]);
    assert!((wsn.get("corr_browDownL_sneerL").unwrap() - gmean2(wsn.atomic[idx::BROW_DOWN_L], wsn.atomic[idx::NOSE_SNEER_L])).abs() < 1e-5);
    assert!((wsn.get("corr_browDownR_sneerR").unwrap() - gmean2(wsn.atomic[idx::BROW_DOWN_R], wsn.atomic[idx::NOSE_SNEER_R])).abs() < 1e-5);

    // 8 & 9. corr_jawOpen_funnel / corr_jawOpen_pucker
    let mut vocal = AuState::zero();
    vocal.set(Au::Au26, 0.75);
    vocal.set(Au::Au22, 0.80);
    vocal.set(Au::Au18, 0.60);
    let wv = solve_blendshape_weights(&vocal, [0.0; 2], [0.0; 2]);
    assert!((wv.get("corr_jawOpen_funnel").unwrap() - gmean2(wv.atomic[idx::JAW_OPEN], 0.80)).abs() < 1e-5);
    assert!((wv.get("corr_jawOpen_pucker").unwrap() - gmean2(wv.atomic[idx::JAW_OPEN], 0.60)).abs() < 1e-5);

    // 10 & 11. corr_smileL_cheekSquintL / R
    let happy = preset_au("happy").unwrap();
    let wh = solve_blendshape_weights(&happy, [0.0; 2], [0.0; 2]);
    assert!((wh.get("corr_smileL_cheekSquintL").unwrap() - gmean2(wh.atomic[idx::MOUTH_SMILE_L], wh.atomic[idx::CHEEK_SQUINT_L])).abs() < 1e-5);
    assert!((wh.get("corr_smileR_cheekSquintR").unwrap() - gmean2(wh.atomic[idx::MOUTH_SMILE_R], wh.atomic[idx::CHEEK_SQUINT_R])).abs() < 1e-5);
    assert!(wh.get("corr_smileL_cheekSquintL").unwrap() > 0.70);

    // 12 & 13. corr_gripL_thumbL / corr_gripR_thumbR
    let wg = solve_blendshape_weights(&AuState::zero(), [0.9, 0.5], [0.8, 0.4]);
    assert!((wg.get("corr_gripL_thumbL").unwrap() - gmean2(0.9, 0.8)).abs() < 1e-5);
    assert!((wg.get("corr_gripR_thumbR").unwrap() - gmean2(0.5, 0.4)).abs() < 1e-5);

    // Bounds & NaN/Inf sanitization (strictly within 0.0..=1.5).
    let mut hostile = AuState::zero();
    for i in 0..Au::COUNT {
        hostile.l[i] = if i % 3 == 0 { f32::NAN } else if i % 3 == 1 { 99.0 } else { -5.0 };
        hostile.r[i] = if i % 2 == 0 { f32::INFINITY } else { 4.2 };
    }
    hostile.gaze_deg = [f32::NAN, f32::NEG_INFINITY];
    let whost = solve_blendshape_weights(&hostile, [f32::NAN, 8.0], [-2.0, f32::INFINITY]);
    for &w in whost.atomic.iter().chain(whost.corrective.iter()) {
        assert!(w.is_finite() && (0.0..=1.5).contains(&w), "weight {w} violated 0.0..=1.5");
    }
    assert_eq!(whost, solve_blendshape_weights(&hostile, [f32::NAN, 8.0], [-2.0, f32::INFINITY]));
}

#[test]
fn wrinkle_lr_splits_sides_and_preserves_legacy_compatibility() {
    // Symmetric state: split L/R channels match legacy `solve_wrinkle_weights` exactly.
    let happy = preset_au("happy").unwrap();
    let legacy_w = solve_wrinkle_weights(&happy);
    let legacy_m = solve_morph_weights(&happy);
    let lr8 = solve_wrinkle_weights_lr(&happy);
    let lr9 = solve_wrinkle_zones_lr(&happy);
    assert!((lr8[0] - legacy_w[0]).abs() < 1e-6 && (lr8[1] - legacy_w[0]).abs() < 1e-6);
    assert!((lr8[2] - legacy_w[1]).abs() < 1e-6);
    assert!((lr8[3] - legacy_w[2]).abs() < 1e-6 && (lr8[4] - legacy_w[2]).abs() < 1e-6);
    assert!((lr8[5] - legacy_w[3]).abs() < 1e-6 && (lr8[6] - legacy_w[3]).abs() < 1e-6);
    assert!(legacy_m[3] > 0.8 && legacy_m[6] > 0.8);
    assert_eq!(lr9.to_packed8(), lr8);

    // Unilateral left brow raise, left squint, right sneer: opposite sides stay 0.
    let mut asym = AuState::zero();
    asym.set_lr(Au::Au2, 0.9, 0.0);
    asym.set_lr(Au::Au6, 0.8, 0.0);
    asym.set_lr(Au::Au10, 0.0, 0.9);
    asym.set(Au::Au18, 0.7);
    let z = solve_wrinkle_zones_lr(&asym);
    assert!(z.forehead_l > 0.45 && z.forehead_r == 0.0);
    assert!(z.crowsfeet_l > 0.65 && z.crowsfeet_r == 0.0);
    assert!(z.nasolabial_l == 0.0 && z.nasolabial_r > 0.70);
    assert!(z.lip_pucker > 0.55 && z.neck_platysma == 0.0);
    assert!(z.to_array9().iter().all(|&v| v.is_finite() && (0.0..=1.0).contains(&v)));
}

#[test]
fn all_15_visemes_and_coarticulation_are_distinct_smooth_and_continuous() {
    assert_eq!(Viseme::ALL.len(), 15);
    let names: BTreeSet<&str> = Viseme::ALL.iter().map(|v| v.name()).collect();
    assert_eq!(names.len(), 15);
    for &v in &Viseme::ALL {
        assert_eq!(Viseme::parse(v.name()), Some(v));
        assert_eq!(Viseme::parse(&v.name().to_ascii_uppercase()), Some(v));
    }
    assert_eq!(Viseme::parse("invalid_viseme"), None);

    // Every non-Sil viseme has a unique AU signature and bounded weights.
    let mut aus = Vec::new();
    for &v in &Viseme::ALL {
        let st = viseme_to_au(v, 1.0);
        if v == Viseme::Sil {
            assert_eq!(st, AuState::zero());
        } else {
            assert_ne!(st, AuState::zero(), "{v:?} must activate AUs");
        }
        let bs = viseme_to_blendshapes(v, 1.0);
        for &w in bs.atomic.iter().chain(bs.corrective.iter()) {
            assert!(w.is_finite() && (0.0..=1.5).contains(&w));
        }
        aus.push((v, st));
    }
    for i in 0..aus.len() {
        for j in (i + 1)..aus.len() {
            assert_ne!(aus[i].1, aus[j].1, "visemes {:?} and {:?} must be distinct", aus[i].0, aus[j].0);
        }
    }

    // Key articulatory checks: PP closes lips, AA drops jaw, U puckers, O fires jawOpen*funnel.
    let bs_pp = viseme_to_blendshapes(Viseme::PP, 1.0);
    let bs_aa = viseme_to_blendshapes(Viseme::AA, 1.0);
    let bs_o = viseme_to_blendshapes(Viseme::O, 1.0);
    let bs_u = viseme_to_blendshapes(Viseme::U, 1.0);
    assert_eq!(bs_pp.get("jawOpen").unwrap(), 0.0);
    assert!(bs_pp.get("mouthClose").unwrap() > 0.7);
    assert!(bs_aa.get("jawOpen").unwrap() > 0.6);
    assert!(bs_u.get("mouthPucker").unwrap() > 0.8);
    assert!(bs_o.get("corr_jawOpen_funnel").unwrap() > 0.25);

    // Exact boundary continuity across a multi-viseme stream & exact apex at phase=0.5.
    let seq = [Viseme::Sil, Viseme::PP, Viseme::AA, Viseme::O, Viseme::FF, Viseme::I, Viseme::U, Viseme::Sil];
    for w in seq.windows(4) {
        let end_cur = blend_viseme_sequence(w[0], w[1], w[2], 1.0, 1.0);
        let start_next = blend_viseme_sequence(w[1], w[2], w[3], 0.0, 1.0);
        for i in 0..Au::COUNT {
            assert!(
                (end_cur.l[i] - start_next.l[i]).abs() < 1e-6,
                "boundary discontinuity between {:?}->{:?} at AU {i}",
                w[1],
                w[2]
            );
        }
    }
    // Bilabial PP apex at phase=0.5 stays 100% pure PP (zero open-vowel leak!).
    let pp_apex = blend_viseme_sequence(Viseme::AA, Viseme::PP, Viseme::O, 0.5, 1.0);
    assert_eq!(pp_apex, viseme_to_au(Viseme::PP, 1.0));
    // Constant viseme invariance.
    for p in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let c = blend_viseme_sequence(Viseme::O, Viseme::O, Viseme::O, p, 0.8);
        let ref_o = viseme_to_au(Viseme::O, 0.8);
        for i in 0..Au::COUNT {
            assert!((c.l[i] - ref_o.l[i]).abs() < 1e-5);
        }
    }
    // NaN/Inf resilience.
    let safe = blend_viseme_sequence(Viseme::AA, Viseme::O, Viseme::U, f32::NAN, f32::INFINITY);
    assert!(safe.l.iter().all(|v| v.is_finite()));
}

fn make_eye_and_hand_rig() -> (Skeleton, Vec<ModelLandmark>) {
    let b = |name: &str, parent: Option<usize>, head: V3, tail: V3| Bone { name: name.into(), parent, head, tail };
    let mut bones = vec![
        b("root", None, [0.0, 0.0, 0.0], [0.0, 0.1, 0.0]),
        b("hips", Some(0), [0.0, 0.95, 0.0], [0.0, 1.12, 0.0]),
        b("spine", Some(1), [0.0, 1.12, 0.0], [0.0, 1.30, 0.0]),
        b("chest", Some(2), [0.0, 1.30, 0.0], [0.0, 1.48, 0.0]),
        b("neck", Some(3), [0.0, 1.48, 0.0], [0.0, 1.58, 0.0]),
        b("head", Some(4), [0.0, 1.58, 0.0], [0.0, 1.72, 0.0]),
        b("eye_l", Some(5), [0.032, 1.67, 0.085], [0.032, 1.67, 0.097]),
        b("eye_r", Some(5), [-0.032, 1.67, 0.085], [-0.032, 1.67, 0.097]),
        b("eyelid_l", Some(5), [0.032, 1.67, 0.085], [0.032, 1.675, 0.0985]),
        b("eyelid_r", Some(5), [-0.032, 1.67, 0.085], [-0.032, 1.675, 0.0985]),
        b("eyelid_lo_l", Some(5), [0.032, 1.67, 0.085], [0.032, 1.665, 0.0985]),
        b("eyelid_lo_r", Some(5), [-0.032, 1.67, 0.085], [-0.032, 1.665, 0.0985]),
        b("jaw", Some(5), [0.0, 1.61, 0.02], [0.0, 1.56, 0.08]),
        b("upperarm_l", Some(3), [0.19, 1.43, 0.0], [0.24, 1.14, 0.0]),
        b("forearm_l", Some(13), [0.24, 1.14, 0.0], [0.26, 0.87, 0.02]),
        b("hand_l", Some(14), [0.26, 0.87, 0.02], [0.26, 0.78, 0.02]),
        b("upperarm_r", Some(3), [-0.19, 1.43, 0.0], [-0.24, 1.14, 0.0]),
        b("forearm_r", Some(16), [-0.24, 1.14, 0.0], [-0.26, 0.87, 0.02]),
        b("hand_r", Some(17), [-0.26, 0.87, 0.02], [-0.26, 0.78, 0.02]),
    ];
    for (suf, hand_parent, sx) in [("l", 15usize, 1.0f32), ("r", 18usize, -1.0f32)] {
        let w = bones[hand_parent].head;
        for (di, dname) in ["thumb", "index", "middle", "ring", "pinky"].iter().enumerate() {
            let pts: [V3; 4] = if di == 0 {
                let p0 = [w[0] - sx * 0.008, w[1] - 0.030, w[2] + 0.028];
                let p1 = [p0[0] - sx * 0.008, p0[1] - 0.028, p0[2] + 0.022];
                let p2 = [p1[0] - sx * 0.004, p1[1] - 0.026, p1[2] + 0.012];
                [p0, p1, p2, [p2[0] - sx * 0.002, p2[1] - 0.022, p2[2] + 0.006]]
            } else {
                let z = w[2] + 0.032 - (di as f32 - 1.0) * 0.020;
                [[w[0], w[1] - 0.082, z], [w[0], w[1] - 0.120, z], [w[0], w[1] - 0.146, z], [w[0], w[1] - 0.166, z]]
            };
            let i1 = bones.len();
            bones.push(b(&format!("{dname}_1_{suf}"), Some(hand_parent), pts[0], pts[1]));
            let i2 = bones.len();
            bones.push(b(&format!("{dname}_2_{suf}"), Some(i1), pts[1], pts[2]));
            bones.push(b(&format!("{dname}_3_{suf}"), Some(i2), pts[2], pts[3]));
        }
    }
    let skel = Skeleton::from_rig(&Rig { bones }).expect("rig");
    let lm = |name: &str, bone: u16, pos: V3, frame: [V3; 3], radius_m: f32| ModelLandmark {
        name: name.into(),
        bone_idx: Some(bone),
        pos,
        frame,
        radius_m,
    };
    let lms = vec![
        lm("hand.palm_l", 15, [0.252, 0.825, 0.02], [[0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [-1.0, 0.0, 0.0]], 0.04),
        lm("hand.grip_l", 15, [0.234, 0.825, 0.02], [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]], 0.018),
        lm("hand.palm_r", 18, [-0.252, 0.825, 0.02], [[0.0, 0.0, -1.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]], 0.04),
        lm("hand.grip_r", 18, [-0.234, 0.825, 0.02], [[0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]], 0.018),
    ];
    (skel, lms)
}

#[test]
fn eyelid_spherical_roll_clears_cornea_at_mid_blink_and_follows_vertical_gaze() {
    let (skel, _) = make_eye_and_hand_rig();
    let fb = FaceBones::of(&skel);
    let lid_l = fb.eyelid_l.unwrap();
    let lid_r = fb.eyelid_r.unwrap();
    let lo_l = fb.eyelid_lo_l.unwrap();
    let lo_r = fb.eyelid_lo_r.unwrap();
    let mut deltas = Vec::new();

    // 1. Blink sweep (Au45) & eyes closed (Au43): monotonic pitch and positive mid-blink +Z arc.
    let mut prev_pitch = -1.0f32;
    let mut z_mid = 0.0f32;
    let mut z_full = 0.0f32;
    for &u in &[0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let mut st = AuState::zero();
        st.set(Au::Au45, u);
        fb.solve(&st, None, &mut deltas);
        let d_up = deltas.iter().find(|d| d.bone == lid_l).copied();
        let d_lo = deltas.iter().find(|d| d.bone == lo_l).copied();
        if u == 0.0 {
            assert!(d_up.is_none() && d_lo.is_none(), "neutral rest must have zero lid deltas");
            prev_pitch = 0.0;
        } else {
            let up = d_up.expect("upper lid delta");
            let lo = d_lo.expect("lower lid delta");
            assert!(up.rot_deg[0] > prev_pitch, "upper lid pitch must increase monotonically at u={u}");
            assert!(lo.rot_deg[0] < 0.0, "lower lid must roll upward during blink at u={u}");
            assert!(up.mov[2] > 0.0005, "upper lid must maintain positive +Z corneal clearance at u={u}, got {:.4}", up.mov[2]);
            prev_pitch = up.rot_deg[0];
            if (u - 0.5).abs() < 1e-4 {
                z_mid = up.mov[2];
            }
            if (u - 1.0).abs() < 1e-4 {
                z_full = up.mov[2];
            }
        }
    }
    // Mid-blink (u=0.5) must carry a corneal-dome arc hump strictly above the linear midpoint 0.5 * z_full!
    assert!(
        z_mid > 0.5 * z_full + 0.0004,
        "mid-blink +Z ({:.3} mm) must arch anteriorly above linear half ({:.3} mm)",
        z_mid * 1000.0,
        0.5 * z_full * 1000.0
    );

    // 2. Au43 (eyes closed) matches full spherical closure.
    let mut st43 = AuState::zero();
    st43.set(Au::Au43, 1.0);
    fb.solve(&st43, None, &mut deltas);
    let up43 = deltas.iter().find(|d| d.bone == lid_l).unwrap();
    assert!(up43.rot_deg[0] >= 18.0 && up43.mov[2] >= 0.0007);

    // 3. Unilateral wink (Au46_L) rolls ONLY left upper & lower lids; right side stays at rest.
    let mut wink = AuState::zero();
    wink.set_lr(Au::Au46, 1.0, 0.0);
    fb.solve(&wink, None, &mut deltas);
    assert!(deltas.iter().any(|d| d.bone == lid_l && d.rot_deg[0] >= 18.0));
    assert!(deltas.iter().any(|d| d.bone == lo_l && d.rot_deg[0] < -8.0));
    assert!(!deltas.iter().any(|d| d.bone == lid_r || d.bone == lo_r), "left wink must not move right eyelids");

    // 4. Vertical gaze follow-through drives BOTH upper and lower lids physiologically.
    let mut look_up = AuState::zero();
    look_up.gaze_deg = [0.0, -15.0]; // negative pitch = looking UP
    fb.solve(&look_up, None, &mut deltas);
    let up_lu = deltas.iter().find(|d| d.bone == lid_l).expect("upper lid look-up");
    let lo_lu = deltas.iter().find(|d| d.bone == lo_l).expect("lower lid look-up");
    assert!(up_lu.rot_deg[0] < -5.0, "looking up must lift upper lid, got {}", up_lu.rot_deg[0]);
    assert!(lo_lu.rot_deg[0] < -1.5, "looking up must gently follow lower lid up, got {}", lo_lu.rot_deg[0]);
    assert!(up_lu.mov[2] > 0.0, "spherical chord compensation must stay positive on look-up");

    let mut look_dn = AuState::zero();
    look_dn.gaze_deg = [0.0, 15.0]; // positive pitch = looking DOWN
    fb.solve(&look_dn, None, &mut deltas);
    let up_ld = deltas.iter().find(|d| d.bone == lid_l).expect("upper lid look-down");
    let lo_ld = deltas.iter().find(|d| d.bone == lo_l).expect("lower lid look-down");
    assert!(up_ld.rot_deg[0] > 5.0, "looking down must lower upper lid, got {}", up_ld.rot_deg[0]);
    assert!(lo_ld.rot_deg[0] > 2.0, "looking down must gently lower lower lid, got {}", lo_ld.rot_deg[0]);
    assert!(up_ld.mov[2] > 0.0, "spherical chord compensation must stay positive on look-down");

    // 5. Exact LBS eyelid-strip spherical clearance over a 12.0 mm eyeball + 12.6 mm anterior cornea:
    //    blend weights w ∈ [0.0..0.92] spanning the ~9.4 mm supratarsal-to-lash orbital shell.
    let eyec = skel.heads[lid_l];
    let r_globe = 0.0120f32;
    let r_lid_shell = 0.0135f32;
    let strip_deg_w: [(f32, f32); 5] = [
        (58.0, 0.00),
        (48.0, 0.23),
        (38.0, 0.46),
        (28.0, 0.69),
        (18.0, 0.92),
    ];
    let rest_pts: Vec<V3> = strip_deg_w
        .iter()
        .map(|&(deg, _)| [eyec[0], eyec[1] + r_lid_shell * deg.to_radians().sin(), eyec[2] + r_lid_shell * deg.to_radians().cos()])
        .collect();
    let rest_edges: Vec<f32> = rest_pts.windows(2).map(|w| math3::length(math3::sub(w[1], w[0]))).collect();

    for &u in &[0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let mut st = AuState::zero();
        st.set(Au::Au45, u);
        fb.solve(&st, None, &mut deltas);
        let (mov, rot_deg) = deltas.iter().find(|d| d.bone == lid_l).map_or(([0.0; 3], [0.0; 3]), |d| (d.mov, d.rot_deg));
        let q = qeuler(rot_deg);
        let posed_pts: Vec<V3> = strip_deg_w
            .iter()
            .enumerate()
            .map(|(i, &(_, w))| math3::lerp(rest_pts[i], math3::add(math3::add(eyec, mov), qrot(q, math3::sub(rest_pts[i], eyec))), w))
            .collect();
        for (i, &p) in posed_pts.iter().enumerate() {
            let rel = math3::sub(p, eyec);
            let dist = math3::length(rel);
            let corneal_r = r_globe + 0.0006 * (1.0 - (rel[1].abs() / 0.006).min(1.0));
            assert!(dist >= corneal_r, "eyelid v{i} poked cornea at u={u}: {:.3} < {:.3} mm", dist * 1000.0, corneal_r * 1000.0);
        }
        for (e, w) in posed_pts.windows(2).enumerate() {
            let strain_pct = ((math3::length(math3::sub(w[1], w[0])) - rest_edges[e]).abs() / rest_edges[e]) * 100.0;
            assert!(strain_pct <= 45.0, "eyelid strip edge {e} strain {strain_pct:.1}% > 45% at u={u}");
        }
    }
}

#[test]
fn multi_prop_grips_across_14_24_28_32_mm_handles_achieve_tight_opposed_thumb_and_zero_penetration() {
    let (skel, lms) = make_eye_and_hand_rig();
    // 5 canonical cylindrical diameters: 14 mm cup, 24 mm spear, 28 mm hammer, 32 mm sword, 35 mm spear.
    let diameters_mm: &[(&str, f32)] = &[
        ("cup_14mm", 14.0),
        ("spear_24mm", 24.0),
        ("hammer_28mm", 28.0),
        ("sword_32mm", 32.0),
        ("spear_35mm", 35.0),
    ];

    for side in [HandSide::Right, HandSide::Left] {
        let sx = side.sign();
        let suf = side.suffix();
        let mut mid_curls = Vec::new();
        for &(label, dia_mm) in diameters_mm {
            let radius_m = (dia_mm * 0.5) * 0.001;
            let prop_lms = [ModelLandmark {
                name: "prop.grip".into(),
                bone_idx: None,
                pos: [0.0; 3],
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m,
            }];
            let grip = [InteractionContract::Grip {
                hand: side,
                target_entity: 2,
                target_landmark: "prop.grip".into(),
                grip_kind: GripKind::Power,
                grip_shape: None,
                grip_radius_m: radius_m,
                thumb_oppose: true,
                pole_hint: None,
            }];
            let make_actor = |id, xf, sk, base, lms_ref, acts| InteractActor {
                entity_id: id, world_transform: xf, skeleton: sk, base_pose: base, landmarks: lms_ref,
                parent_socket: None, interactions: acts, facial: None, time_s: 0.0, lip_flap: 0.0,
                secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0,
            };
            let run = || {
                let mut actors = [
                    make_actor(1, Affine::IDENTITY, Some(&skel), Some(skel.rest_pose()), &lms, &grip),
                    make_actor(2, Affine::translate([sx * 0.22, 1.05, 0.34]), None, None, &prop_lms, &[]),
                ];
                solve_scene(&mut actors)
            };
            let res = run();
            let res2 = run();
            assert_eq!(res.actors[&1].pose, res2.actors[&1].pose, "{label} {suf}: determinism failed");

            let g = &res.actors[&1].grips[0];
            assert!(g.has_hand_bones && !g.missing_target, "{label} {suf}: {g:?}");
            assert!(g.grip_penetration_mm <= 0.01, "{label} {suf}: pen {:.3} mm", g.grip_penetration_mm);
            let thumb_gap = g.grip_thumb_wrap_mm.expect("thumb wrap telemetry");
            assert!(thumb_gap <= 1.8, "{label} {suf}: thumb gap {thumb_gap:.2} mm > 1.8 mm");
            let opp_dot = g.thumb_finger_dot.expect("thumb opposition dot");
            assert!(opp_dot < -0.20, "{label} {suf}: thumb must oppose fingers, dot={opp_dot:.3}");
            assert!(g.grip_contact_mm <= 3.0, "{label} {suf}: palm contact {:.2} mm > 3.0", g.grip_contact_mm);

            let (t1, t2, t3) = (
                skel.find(&format!("thumb_1_{suf}")).unwrap(),
                skel.find(&format!("thumb_2_{suf}")).unwrap(),
                skel.find(&format!("thumb_3_{suf}")).unwrap(),
            );
            let tail3 = skel.inverse_bind[t3].apply_point(skel.tails[t3]);
            let mb = &res.actors[&1].model_bones;
            let t1_dir = math3::normalize(math3::sub(mb[t2].t, mb[t1].t));
            let t2_dir = math3::normalize(math3::sub(mb[t3].t, mb[t2].t));
            let t3_dir = math3::normalize(math3::sub(mb[t3].apply_point(tail3), mb[t3].t));
            assert!(t3_dir[1].abs() < 0.72, "{label} {suf}: vertical peg thumb |dy|={:.3}", t3_dir[1].abs());
            assert!(
                math3::dot(t1_dir, t2_dir) < 0.97 && math3::dot(t2_dir, t3_dir) < 0.98,
                "{label} {suf}: stiff peg thumb joints ({:.3}, {:.3})",
                math3::dot(t1_dir, t2_dir),
                math3::dot(t2_dir, t3_dir)
            );

            let pose = res.actors[&1].pose.as_ref().unwrap();
            let idx_curl = qangle_deg(pose.local[skel.find(&format!("index_2_{suf}")).unwrap()].r);
            let mid_curl = qangle_deg(pose.local[skel.find(&format!("middle_2_{suf}")).unwrap()].r);
            let pnk_curl = qangle_deg(pose.local[skel.find(&format!("pinky_2_{suf}")).unwrap()].r);
            assert!(pnk_curl + 1.0 >= idx_curl, "{label} {suf}: pinky {pnk_curl:.1} < index {idx_curl:.1}");
            mid_curls.push(mid_curl);
        }
        assert!(mid_curls[0] > mid_curls[3], "{suf}: 14mm ({:.1}) <= 32mm ({:.1})", mid_curls[0], mid_curls[3]);
    }
}

#[test]
fn homo_body_multi_prop_grips_distribute_thumb_flexion_smoothly_without_kink() {
    use std::collections::BTreeMap;
    use specula_model::recipe::{build, BuildParams};
    use specula_model::style::Style;

    let style = Style::parse(
        r##"{ "palette": { "skin": "#b3907c", "wood": "#5e4028" }, "materials": { "skin": { "color": "#b3907c", "roughness": 0.9 }, "wood": { "color": "#5e4028", "roughness": 0.7 } } }"##,
    )
    .expect("style");
    let recipe = r##"{
      "name": "homo_grip_test",
      "rig": { "homo": { "sex": "male", "stature": 1.80, "build": -0.25, "age": 20, "hands": true } },
      "parts": [
        { "name": "body", "material": "skin", "shape": { "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.25, "age": 20, "hands": true } }
      ]
    }"##;
    let built = build(recipe, &BuildParams::new(&style)).expect("build homo_body");
    let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
    let lms = &built.extras.landmarks;
    let base_mesh = built.lods.first().expect("homo_body lod0");

    let hand_r_id = skel.find("hand_r").expect("hand_r") as u8;
    let digit_bones: [(&str, [u8; 3]); 5] = [
        ("thumb", ["thumb_1_r", "thumb_2_r", "thumb_3_r"].map(|n| skel.find(n).expect(n) as u8)),
        ("index", ["index_1_r", "index_2_r", "index_3_r"].map(|n| skel.find(n).expect(n) as u8)),
        ("middle", ["middle_1_r", "middle_2_r", "middle_3_r"].map(|n| skel.find(n).expect(n) as u8)),
        ("ring", ["ring_1_r", "ring_2_r", "ring_3_r"].map(|n| skel.find(n).expect(n) as u8)),
        ("pinky", ["pinky_1_r", "pinky_2_r", "pinky_3_r"].map(|n| skel.find(n).expect(n) as u8)),
    ];
    let mut all_hand_bones = vec![hand_r_id];
    for (_, ids) in &digit_bones { all_hand_bones.extend_from_slice(ids); }
    let v_weight = |vi: usize, targets: &[u8]| -> f32 {
        let (js, ws) = (base_mesh.joints[vi], base_mesh.weights[vi]);
        (0..4).filter(|&k| ws[k] > 0 && targets.contains(&js[k])).map(|k| f32::from(ws[k]) / 255.0).sum()
    };

    let (t1, t2, t3) = (
        skel.find("thumb_1_r").expect("thumb_1_r"),
        skel.find("thumb_2_r").expect("thumb_2_r"),
        skel.find("thumb_3_r").expect("thumb_3_r"),
    );
    let tail3 = skel.inverse_bind[t3].apply_point(skel.tails[t3]);
    let rest_pose = skel.rest_pose();
    let mut rest_mb = Vec::with_capacity(skel.len());
    skel.model_space(&rest_pose, &mut rest_mb);
    let l1 = math3::length(math3::sub(rest_mb[t2].t, rest_mb[t1].t));
    let l2 = math3::length(math3::sub(rest_mb[t3].t, rest_mb[t2].t));
    let _l3 = math3::length(math3::sub(rest_mb[t3].apply_point(tail3), rest_mb[t3].t));

    // Pre-apply hand grip pad morph deltas before per-diameter LBS skinning.
    let mut morphed_mesh = base_mesh.clone();
    if let Some(ref lib) = built.extras.blendshapes {
        let wmap = solve_blendshape_weights(&AuState::zero(), [0.0, 1.0], [0.0, 1.0]).to_weight_map(1e-4);
        lib.eval_library_cpu(&wmap, &mut morphed_mesh.positions, Some(&mut morphed_mesh.normals));
    } else if !built.extras.morphs.is_empty() {
        let mut wmap = BTreeMap::new();
        wmap.insert("grip_pad_r".to_owned(), 1.0f32);
        specula_model::morph::apply_morphs(&built.extras.morphs, &wmap, &mut morphed_mesh.positions, Some(&mut morphed_mesh.normals));
    }

    let mut skin_grip_failures: Vec<String> = Vec::new();
    let (mut posed_pos, mut posed_nrm, mut skin_aff) = (Vec::new(), Vec::new(), Vec::with_capacity(skel.len()));

    for &(label, dia_mm) in &[
        ("cup_14mm", 14.0f32),
        ("spear_24mm", 24.0),
        ("hammer_28mm", 28.0),
        ("sword_32mm", 32.0),
        ("spear_35mm", 35.0),
    ] {
        let radius_m = (dia_mm * 0.5) * 0.001;
        let handle_origin = [-0.26f32, 1.05, 0.32];
        let half_len_m = 0.14f32;
        // Build the actual gripped prop cylinder surface mesh at `handle_origin` (`height = 0.28 m`, 32 sides).
        let prop_recipe = format!(
            r#"{{"name":"prop_{label}","parts":[{{"name":"shaft","material":"wood","shape":{{"op":"cylinder","radius":{radius_m:.5},"height":{:.3},"sides":32}},"ops":[{{"op":"move","by":[{:.4},{:.4},{:.4}]}}]}}]}}"#,
            half_len_m * 2.0, handle_origin[0], handle_origin[1] - half_len_m, handle_origin[2]
        );
        let prop_built = build(&prop_recipe, &BuildParams { geometry_only: true, ..BuildParams::new(&style) }).expect("build prop cylinder");
        let prop_md = prop_built.lods.first().expect("prop lod0");
        assert!(prop_md.triangle_count() >= 64, "{label}: prop cylinder surface missing");

        let prop_lms = [ModelLandmark {
            name: "prop.grip".into(),
            bone_idx: None,
            pos: [0.0; 3],
            frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            radius_m,
        }];
        let grip = [InteractionContract::Grip {
            hand: HandSide::Right,
            target_entity: 2,
            target_landmark: "prop.grip".into(),
            grip_kind: GripKind::Power,
            grip_shape: None,
            grip_radius_m: radius_m,
            thumb_oppose: true,
            pole_hint: None,
        }];
        let mut actors = [
            InteractActor {
                entity_id: 1,
                world_transform: Affine::IDENTITY,
                skeleton: Some(&skel),
                base_pose: Some(skel.rest_pose()),
                landmarks: lms,
                parent_socket: None,
                interactions: &grip,
                facial: None,
                time_s: 0.0,
                lip_flap: 0.0,
                secondary: None,
                wind: WindField::calm(),
                secondary_dt_s: 0.0,
            },
            InteractActor {
                entity_id: 2,
                world_transform: Affine::translate(handle_origin),
                skeleton: None,
                base_pose: None,
                landmarks: &prop_lms,
                parent_socket: None,
                interactions: &[],
                facial: None,
                time_s: 0.0,
                lip_flap: 0.0,
                secondary: None,
                wind: WindField::calm(),
                secondary_dt_s: 0.0,
            },
        ];
        let res = solve_scene(&mut actors);
        let pose = res.actors[&1].pose.as_ref().expect("pose");
        let mb = &res.actors[&1].model_bones;
        let g = &res.actors[&1].grips[0];
        assert!(g.has_hand_bones && !g.missing_target, "{label}: {g:?}");
        assert!(g.grip_penetration_mm <= 0.01, "{label}: bone pen {:.3} mm", g.grip_penetration_mm);
        let opp_dot = g.thumb_finger_dot.expect("thumb_finger_dot");
        assert!(
            opp_dot < -0.22,
            "{label}: thumb must oppose fingers across opposite hemisphere, dot={opp_dot:.3}"
        );
        let thumb_wrap_mm = g.grip_thumb_wrap_mm.expect("grip_thumb_wrap_mm");
        assert!(
            thumb_wrap_mm <= 4.0,
            "{label}: thumb wrap distance {thumb_wrap_mm:.2} mm > 4.0 mm"
        );

        let cmc_deg = qangle_deg(pose.local[t1].r);
        let mcp_deg = qangle_deg(pose.local[t2].r);
        let ip_deg = qangle_deg(pose.local[t3].r);
        let t1_d = math3::normalize(math3::sub(mb[t2].t, mb[t1].t));
        let t2_d = math3::normalize(math3::sub(mb[t3].t, mb[t2].t));
        let t3_d = math3::normalize(math3::sub(mb[t3].apply_point(tail3), mb[t3].t));
        let mcp_bend = math3::dot(t1_d, t2_d).clamp(-1.0, 1.0).acos().to_degrees();
        let ip_bend = math3::dot(t2_d, t3_d).clamp(-1.0, 1.0).acos().to_degrees();
        let ip_cmc_mm = math3::length(math3::sub(mb[t3].t, mb[t1].t)) * 1000.0;
        let min_ip_cmc_mm = (0.82 * (l1 + l2) * 1000.0).max(68.0);

        assert!(cmc_deg <= 52.0, "{label}: CMC {cmc_deg:.1}° > 52.0°");
        assert!(mcp_deg <= 52.0 && mcp_bend <= 52.0, "{label}: MCP {mcp_deg:.1}° / bend {mcp_bend:.1}° > 52.0°");
        assert!(ip_deg <= 60.0 && ip_bend <= 60.0, "{label}: IP {ip_deg:.1}° / bend {ip_bend:.1}° > 60.0°");
        assert!(
            ip_cmc_mm >= min_ip_cmc_mm,
            "{label}: collapsed thumb hairpin |ip-cmc|={ip_cmc_mm:.1} mm < {min_ip_cmc_mm:.1} mm"
        );
        assert!(t3_d[1].abs() < 0.72, "{label}: vertical peg thumb |dy|={:.3}", t3_d[1].abs());

        // Skin the real `homo_body` hand mesh and audit posed skin vs the gripped prop cylinder surface!
        skel.skin_matrices(mb, &mut skin_aff);
        specula_anim::skin::skin_into(&morphed_mesh, &skin_aff, &mut posed_pos, &mut posed_nrm);
        let mut tri_nrm = vec![[0.0f32; 3]; posed_pos.len()];
        for tri in morphed_mesh.indices.as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if v_weight(a, &all_hand_bones) >= 0.35 || v_weight(b, &all_hand_bones) >= 0.35 || v_weight(c, &all_hand_bones) >= 0.35 {
                let fnrm = math3::cross(math3::sub(posed_pos[b], posed_pos[a]), math3::sub(posed_pos[c], posed_pos[a]));
                for v in [a, b, c] { tri_nrm[v] = math3::add(tri_nrm[v], fnrm); }
            }
        }
        // Verify prop cylinder mesh surface radius & axial bounds match `(handle_origin, radius_m, half_len_m)`.
        let prop_side_r = prop_md.positions.iter()
            .map(|p| ((p[0] - handle_origin[0]).powi(2) + (p[2] - handle_origin[2]).powi(2)).sqrt())
            .fold(0.0f32, f32::max);
        let prop_y_min = prop_md.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let prop_y_max = prop_md.positions.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (prop_side_r - radius_m).abs() < 1e-4
                && (prop_y_min - (handle_origin[1] - half_len_m)).abs() < 1e-4
                && (prop_y_max - (handle_origin[1] + half_len_m)).abs() < 1e-4,
            "{label}: prop cylinder surface mismatch r={prop_side_r:.5} vs {radius_m:.5}, y=[{prop_y_min:.4}, {prop_y_max:.4}]"
        );

        let (mut max_skin_pen_mm, mut prox_n, mut contact_n) = (0.0f32, 0usize, 0usize);
        let mut digit_min_gaps = [f32::INFINITY; 5];
        for (vi, &p) in posed_pos.iter().enumerate() {
            if v_weight(vi, &all_hand_bones) < 0.35 || (p[1] - handle_origin[1]).abs() > half_len_m {
                continue;
            }
            let (dx, dz) = (p[0] - handle_origin[0], p[2] - handle_origin[2]);
            let r_perp = (dx * dx + dz * dz).sqrt();
            if r_perp <= 1e-6 { continue; }
            let sd_mm = (r_perp - prop_side_r) * 1000.0;
            if sd_mm < 0.0 {
                max_skin_pen_mm = max_skin_pen_mm.max(-sd_mm);
            }
            let n_v = math3::normalize(tri_nrm[vi]);
            let inward = [-dx / r_perp, 0.0, -dz / r_perp];
            // Volar contact is measured over the gripping digit phalanges only (aligned with
            // `specula-sight::hand_audit::audit_hand_grip`): the wide proximal palm basin curves
            // away from thin rods by sagitta `x^2 / 2r`, so `hand_r` vertices are excluded.
            let on_phalanx = v_weight(vi, &all_hand_bones[1..]) >= 0.35 && v_weight(vi, &digit_bones[0].1[..1]) < 0.5;
            if on_phalanx && sd_mm <= 6.0 && math3::dot(n_v, inward) >= 0.45 {
                prox_n += 1;
                if (-0.5..=2.2).contains(&sd_mm) { contact_n += 1; }
            }
            for (di, (_, dbones)) in digit_bones.iter().enumerate() {
                let phalanges = if di == 0 { &dbones[1..] } else { &dbones[..] };
                if v_weight(vi, phalanges) >= 0.35 && math3::dot(n_v, inward) >= 0.20 {
                    digit_min_gaps[di] = digit_min_gaps[di].min(sd_mm.max(0.0));
                }
            }
        }
        let volar_contact_pct = if prox_n > 0 { 100.0 * contact_n as f32 / prox_n as f32 } else { 0.0 };
        // Measure 4-finger total curl cascade (MCP+PIP+DIP cumulative bend, degrees) and volar pad station contact%.
        let finger_total_curl = |names: [&str; 3]| -> f32 {
            names.iter().map(|n| qangle_deg(pose.local[skel.find(n).unwrap()].r)).sum()
        };
        let idx_curl = finger_total_curl(["index_1_r", "index_2_r", "index_3_r"]);
        let mid_curl = finger_total_curl(["middle_1_r", "middle_2_r", "middle_3_r"]);
        let rng_curl = finger_total_curl(["ring_1_r", "ring_2_r", "ring_3_r"]);
        let pnk_curl = finger_total_curl(["pinky_1_r", "pinky_2_r", "pinky_3_r"]);

        // Measure per-phalanx volar pad contact across all 12 finger phalanges + distal thumb + palm seat (14 stations).
        let mut pad_stations = 1usize; // palmar seat
        let mut pad_hits = usize::from(g.grip_contact_mm <= 2.2);
        for (di, &(_, dbones)) in digit_bones.iter().enumerate() {
            let start_j = if di == 0 { 1 } else { 0 };
            for &bid in &dbones[start_j..] {
                let mut seg_min = f32::INFINITY;
                for (vi, &p) in posed_pos.iter().enumerate() {
                    if v_weight(vi, &[bid]) < 0.35 || (p[1] - handle_origin[1]).abs() > half_len_m { continue; }
                    let (dx, dz) = (p[0] - handle_origin[0], p[2] - handle_origin[2]);
                    let rp = (dx * dx + dz * dz).sqrt();
                    if rp <= 1e-6 { continue; }
                    let n_v = math3::normalize(tri_nrm[vi]);
                    if math3::dot(n_v, [-dx / rp, 0.0, -dz / rp]) >= 0.20 {
                        seg_min = seg_min.min((rp - prop_side_r).max(0.0) * 1000.0);
                    }
                }
                pad_stations += 1;
                if seg_min <= 2.5 { pad_hits += 1; }
            }
        }
        let pad_contact_pct = 100.0 * pad_hits as f32 / pad_stations as f32;
        eprintln!(
            "[DISC-C1] {label}: pad_contact={pad_contact_pct:.1}% ({pad_hits}/{pad_stations}) mesh_contact={volar_contact_pct:.1}% ({contact_n}/{prox_n}) max_skin_pen={max_skin_pen_mm:.3}mm gaps=[T:{:.2}, I:{:.2}, M:{:.2}, R:{:.2}, P:{:.2}]mm curls=[P:{pnk_curl:.1} > R:{rng_curl:.1} > M:{mid_curl:.1} > I:{idx_curl:.1}]deg",
            digit_min_gaps[0], digit_min_gaps[1], digit_min_gaps[2], digit_min_gaps[3], digit_min_gaps[4]
        );

        if !(pnk_curl > rng_curl && rng_curl > mid_curl && mid_curl > idx_curl) {
            skin_grip_failures.push(format!(
                "{label}: non-monotone curl cascade pinky={pnk_curl:.1} ring={rng_curl:.1} middle={mid_curl:.1} index={idx_curl:.1}"
            ));
        }
        if pad_contact_pct < 65.0 {
            skin_grip_failures.push(format!("{label}: volar pad station contact {pad_contact_pct:.1}% < 65.0% ({pad_hits}/{pad_stations})"));
        }
        if max_skin_pen_mm > 0.50 {
            skin_grip_failures.push(format!("{label}: skin penetrated prop cylinder by {max_skin_pen_mm:.2} mm > 0.50 mm"));
        }
        if volar_contact_pct < 20.0 {
            skin_grip_failures.push(format!("{label}: volar skin-to-prop contact {volar_contact_pct:.1}% < 20.0% ({contact_n}/{prox_n})"));
        }
        for (di, &(dname, _)) in digit_bones.iter().enumerate() {
            let gap = digit_min_gaps[di];
            if !gap.is_finite() || gap > 2.0 {
                skin_grip_failures.push(format!("{label}: {dname} skin gap {gap:.2} mm > 2.00 mm off prop cylinder"));
            }
        }
    }

    // Also verify thick 42 mm haft + non-cylindrical GripShape cross-sections (TaperedHaft, EllipticalHilt, CurvedRiser).
    for (shape_label, base_r, extra_lm) in [
        ("haft_42mm_cyl", 0.021f32, None),
        ("spear_tapered", 0.013, Some(("prop.grip.taper", [0.0, 0.16, 0.0], 0.016f32))),
        ("sword_elliptical", 0.014, Some(("prop.grip.ellipse", [0.011, 0.0, 0.017], 0.014))),
        ("bow_curved_riser", 0.014, Some(("prop.grip.riser", [0.0, 0.0, 3.0], 0.014))),
    ] {
        let mut prop_lms = vec![ModelLandmark {
            name: "prop.grip".into(),
            bone_idx: None,
            pos: [0.0; 3],
            frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            radius_m: base_r,
        }];
        if let Some((nm, p, r)) = extra_lm {
            prop_lms.push(ModelLandmark {
                name: nm.into(),
                bone_idx: None,
                pos: p,
                frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                radius_m: r,
            });
        }
        let grip = [InteractionContract::Grip {
            hand: HandSide::Right,
            target_entity: 2,
            target_landmark: "prop.grip".into(),
            grip_kind: GripKind::Power,
            grip_shape: None,
            grip_radius_m: base_r,
            thumb_oppose: true,
            pole_hint: None,
        }];
        let mut actors = [
            InteractActor {
                entity_id: 1,
                world_transform: Affine::IDENTITY,
                skeleton: Some(&skel),
                base_pose: Some(skel.rest_pose()),
                landmarks: lms,
                parent_socket: None,
                interactions: &grip,
                facial: None,
                time_s: 0.0,
                lip_flap: 0.0,
                secondary: None,
                wind: WindField::calm(),
                secondary_dt_s: 0.0,
            },
            InteractActor {
                entity_id: 2,
                world_transform: Affine::translate([-0.26, 1.05, 0.32]),
                skeleton: None,
                base_pose: None,
                landmarks: &prop_lms,
                parent_socket: None,
                interactions: &[],
                facial: None,
                time_s: 0.0,
                lip_flap: 0.0,
                secondary: None,
                wind: WindField::calm(),
                secondary_dt_s: 0.0,
            },
        ];
        let res = solve_scene(&mut actors);
        let g = &res.actors[&1].grips[0];
        let pose = res.actors[&1].pose.as_ref().expect("pose");
        let curl = |ns: [&str; 3]| -> f32 { ns.iter().map(|n| qangle_deg(pose.local[skel.find(n).unwrap()].r)).sum() };
        let (ic, mc, rc, pc) = (
            curl(["index_1_r", "index_2_r", "index_3_r"]),
            curl(["middle_1_r", "middle_2_r", "middle_3_r"]),
            curl(["ring_1_r", "ring_2_r", "ring_3_r"]),
            curl(["pinky_1_r", "pinky_2_r", "pinky_3_r"]),
        );
        eprintln!("[DISC-C1] {shape_label}: skin_pen={:.3}mm wrap={:?} curls=[P:{pc:.1} > R:{rc:.1} > M:{mc:.1} > I:{ic:.1}]deg", g.grip_penetration_mm, g.grip_thumb_wrap_mm);
        if g.grip_penetration_mm > 0.01 {
            skin_grip_failures.push(format!("{shape_label}: skin pen {:.3} mm > 0.01 mm", g.grip_penetration_mm));
        }
        if !(pc > rc && rc > mc && mc > ic) {
            skin_grip_failures.push(format!("{shape_label}: curl cascade [P:{pc:.1}, R:{rc:.1}, M:{mc:.1}, I:{ic:.1}]"));
        }
    }

    assert!(
        skin_grip_failures.is_empty(),
        "homo_body skin-to-prop cylinder grip failures ({}):\n{}",
        skin_grip_failures.len(),
        skin_grip_failures.join("\n")
    );
}
