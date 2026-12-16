//! Part 11b animation verification tests:
//! - Biped walk & run arm-carry fix on real `homo_body` Male & Female rigs (natural adduction,
//!   zero thigh clipping, intact H10 shoulder/elbow ROM, sagittal-aligned forearm flexion).
//! - Dynamic FACS expressions: all 18 basic/social + 17 Du & Martinez 2015 compound presets,
//!   graceful 41 -> 29 -> 19 rig fallback, Duchenne `happy` vs non-Duchenne `polite_smile`,
//!   truthfulness vs. deception (`veracity`: `sincere`/`guarded`/`deceptive` with Yan 2013
//!   `< 0.50 s` leaked micro-expressions), temperament spectrum, Kwon 2013 blink kinematics,
//!   Kwon 2023 natural 86.7% asymmetry, and runtime [`FacialController`] speech `lip_flap` sync.

#![allow(clippy::disallowed_methods, reason = "test harness, not simulation code")]

use specula_anim::blend::{self, Base};
use specula_anim::facial::{
    evaluate_params_at, kwon_blink_pulse, natural_asymmetry, Au, FaceBones, FacialController,
    FacialParams, RigTier, Temperament, Veracity, ALL_PRESETS, BASIC_PRESETS, BLINK_CLOSE_S,
    BLINK_HOLD_S, BLINK_TOTAL_S, COMPOUND_PRESETS,
};
use specula_anim::gen;
use specula_anim::math::{math3, Affine};
use specula_anim::{Clip, Pose, Skeleton};
use specula_core::{dmath, Json};
use specula_model::{build, Bone as RigBone, BuildParams, MeshData, Rig, Style};

fn build_homo_body_rig(sex: &str, stature_m: f64, weight_kg: f64, expressions: bool) -> (Rig, Skeleton, MeshData) {
    let text = format!(
        r#"{{
            "name": "test_homo",
            "rig": {{
                "homo": {{
                    "sex": "{sex}",
                    "stature": {stature_m},
                    "weight": {weight_kg},
                    "jaw": true,
                    "expressions": {expressions}
                }}
            }},
            "parts": [{{
                "name": "body",
                "material": "skin",
                "shape": {{
                    "op": "homo_body",
                    "sex": "{sex}",
                    "stature": {stature_m},
                    "weight": {weight_kg},
                    "subdiv": 0,
                    "expressions": {expressions}
                }}
            }}]
        }}"#
    );
    let style = Style::parse(r##"{"style":"t","palette":{"dark":"#202020"},"materials":{"skin":{"color":"#cfa68e","roughness":0.65}}}"##).expect("style");
    let model = build(&text, &BuildParams::new(&style)).expect("build homo_body");
    let rig = model.rig.expect("homo_body produces a rig");
    let skel = Skeleton::from_rig(&rig).expect("valid skeleton");
    (rig, skel, model.lods[0].clone())
}

fn sample_clip(skel: &Skeleton, clip: &Clip, t: f32, pose: &mut Pose) {
    let bones: Vec<u16> = clip.tracks.iter().map(|tr| skel.find(&tr.bone).expect("track bone") as u16).collect();
    blend::sample(skel, clip, &bones, t, Base::Rest, pose);
}

fn add_41_bones(base: &Rig) -> Rig {
    let mut rig = base.clone();
    let head_idx = rig.bones.iter().position(|b| b.name == "head").expect("head");
    let h = rig.bones[head_idx].head;
    let extra = [
        ("brow_in_l", [h[0] + 0.014, h[1] + 0.085, h[2] + 0.095]),
        ("brow_in_r", [h[0] - 0.014, h[1] + 0.085, h[2] + 0.095]),
        ("brow_out_l", [h[0] + 0.044, h[1] + 0.086, h[2] + 0.082]),
        ("brow_out_r", [h[0] - 0.044, h[1] + 0.086, h[2] + 0.082]),
        ("eyelid_lo_l", [h[0] + 0.031, h[1] + 0.062, h[2] + 0.092]),
        ("eyelid_lo_r", [h[0] - 0.031, h[1] + 0.062, h[2] + 0.092]),
        ("nose_l", [h[0] + 0.016, h[1] + 0.040, h[2] + 0.102]),
        ("nose_r", [h[0] - 0.016, h[1] + 0.040, h[2] + 0.102]),
        ("lip_up", [h[0], h[1] + 0.022, h[2] + 0.106]),
        ("lip_lo", [h[0], h[1] + 0.012, h[2] + 0.104]),
        ("chin", [h[0], h[1] - 0.012, h[2] + 0.098]),
        ("tongue", [h[0], h[1] + 0.016, h[2] + 0.075]),
    ];
    for (name, pos) in extra {
        rig.bones.push(RigBone {
            name: name.into(),
            parent: Some(head_idx),
            head: pos,
            tail: [pos[0], pos[1], pos[2] + 0.015],
        });
    }
    rig
}

fn seg_dist(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = math3::sub(b, a);
    let len2 = math3::dot(ab, ab);
    let t = if len2 > 1e-10 { (math3::dot(math3::sub(p, a), ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    math3::length(math3::sub(p, math3::add(a, math3::scale(ab, t))))
}

#[test]
fn biped_walk_and_run_adduct_arms_naturally_without_thigh_clipping() {
    let configs = [
        ("male", 1.756, 85.5),
        ("female", 1.628, 67.8),
        ("female", 1.54, 52.0),
        ("male", 1.91, 108.0),
    ];
    for (sex, stature, weight) in configs {
        let (_rig, skel, _mesh) = build_homo_body_rig(sex, stature, weight, false);
        let u_l = skel.find("upperarm_l").expect("upperarm_l");
        let f_l = skel.find("forearm_l").expect("forearm_l");
        let h_l = skel.find("hand_l").expect("hand_l");
        let th_l = skel.find("thigh_l").expect("thigh_l");
        let sh_l = skel.find("shin_l").expect("shin_l");
        let hip_l_x = skel.heads[th_l][0].abs();

        // Confirm rest pose actually starts in A-pose (> 25 deg frontal abduction).
        let rest_arm = math3::sub(skel.tails[u_l], skel.heads[u_l]);
        let rest_abd = dmath::atan2(rest_arm[0].abs(), (-rest_arm[1]).max(1e-4)).to_degrees();
        assert!(rest_abd > 25.0, "{sex} ({stature}m) rest A-pose expected > 25 deg, got {rest_abd:.1}");

        // Generate measured walk, measured run, and plain auto-body walk clips.
        let walk_stride = (0.76 * stature) as f32;
        let cases = [
            ("walk_plain", format!(r#"{{"name":"walk_plain","kind":"gait","body":"auto","duration":1.02,"stride":{walk_stride:.3}}}"#)),
            ("walk_measured", format!(r#"{{"name":"walk_measured","kind":"gait","body":"auto","style":"human_walk","duration":1.02,"stride":{walk_stride:.3}}}"#)),
            ("run_measured", r#"{"name":"run_measured","kind":"gait","body":"auto","style":"human_run","pattern":"biped_run","froude":0.95}"#.to_string()),
        ];
        for (label, spec_str) in cases {
            let spec = Json::parse(&spec_str).expect("spec json");
            let clip = gen::generate(&spec, label, &skel).expect("generate gait");
            let dur = clip.duration;

            let mut pose = skel.rest_pose();
            let mut model: Vec<Affine> = Vec::new();
            let mut min_abd = f32::MAX;
            let mut max_abd = 0.0_f32;
            let mut min_pitch = f32::MAX;
            let mut max_pitch = f32::MIN;
            let mut max_outward_forearm_x = f32::MIN;
            let mut min_hand_clearance_m = f32::MAX;
            let thigh_r = (hip_l_x * 0.72).clamp(0.055, 0.095);

            for step in 0..32 {
                let t = dur * (step as f32 / 32.0);
                sample_clip(&skel, &clip, t, &mut pose);
                skel.model_space(&pose, &mut model);

                let shoulder = model[u_l].t;
                let elbow = model[f_l].t;
                let wrist = model[h_l].t;
                let hand_tip = model[h_l].apply_point(math3::sub(skel.tails[h_l], skel.heads[h_l]));
                let thigh_a = model[th_l].t;
                let thigh_b = model[sh_l].t;

                let ua = math3::sub(elbow, shoulder);
                let abd = dmath::atan2(ua[0].abs(), (-ua[1]).max(1e-4)).to_degrees();
                min_abd = min_abd.min(abd);
                max_abd = max_abd.max(abd);

                // Sagittal swing angle of upper arm (positive = forward +Z, negative = back -Z).
                let pitch = dmath::atan2(ua[2], (-ua[1]).max(1e-4)).to_degrees();
                min_pitch = min_pitch.min(pitch);
                max_pitch = max_pitch.max(pitch);

                // Forearm lateral vector should not flare far outward when elbow bends.
                let fa = math3::sub(wrist, elbow);
                let fa_out_deg = dmath::atan2(fa[0], math3::length([0.0, fa[1], fa[2]]).max(1e-4)).to_degrees();
                max_outward_forearm_x = max_outward_forearm_x.max(fa_out_deg);

                // Hand & wrist must stay clear of thigh centerline capsule.
                let d_wrist = seg_dist(wrist, thigh_a, thigh_b) - thigh_r;
                let d_tip = seg_dist(hand_tip, thigh_a, thigh_b) - thigh_r;
                min_hand_clearance_m = min_hand_clearance_m.min(d_wrist.min(d_tip));
            }

            let swing_rom = max_pitch - min_pitch;
            assert!(
                min_abd <= 17.0 && max_abd <= 22.0,
                "{sex} {stature}m {label}: arms still abducted too wide (min={min_abd:.1}°, max={max_abd:.1}°; rest={rest_abd:.1}°)"
            );
            assert!(
                min_hand_clearance_m > 0.005,
                "{sex} {stature}m {label}: hand/wrist clipped thigh (clearance={:.1} mm)",
                min_hand_clearance_m * 1000.0
            );
            assert!(
                swing_rom >= 22.0,
                "{sex} {stature}m {label}: H10 arm swing ROM collapsed ({swing_rom:.1}° < 22°)"
            );
            assert!(
                max_outward_forearm_x <= 24.0,
                "{sex} {stature}m {label}: flexed forearm flared outward ({max_outward_forearm_x:.1}°)"
            );
        }
    }
}

#[test]
fn all_35_presets_generate_across_41_29_and_19_bone_rigs_with_zero_foot_motion() {
    assert_eq!(BASIC_PRESETS.len(), 18);
    assert_eq!(COMPOUND_PRESETS.len(), 17);
    assert_eq!(ALL_PRESETS.len(), 35);

    let (_rig_19, skel_19, _) = build_homo_body_rig("male", 1.75, 80.0, false);
    let (rig_29, skel_29, _) = build_homo_body_rig("female", 1.65, 64.0, true);
    let rig_41 = add_41_bones(&rig_29);
    let skel_41 = Skeleton::from_rig(&rig_41).expect("41-bone skeleton");

    assert_eq!(FaceBones::of(&skel_41).tier, RigTier::Full41);
    assert_eq!(FaceBones::of(&skel_29).tier, RigTier::Standard29);
    assert_eq!(FaceBones::of(&skel_19).tier, RigTier::Jaw19);

    for (tier_name, skel) in [("41-bone", &skel_41), ("29-bone", &skel_29), ("19-bone", &skel_19)] {
        let foot_l = skel.find("foot_l").expect("foot_l");
        let foot_r = skel.find("foot_r").expect("foot_r");
        let hips = skel.find("hips").expect("hips");
        let mut pose = skel.rest_pose();
        let mut rest_m = Vec::new();
        skel.model_space(&pose, &mut rest_m);
        let mut cur_m = Vec::new();

        for &preset in ALL_PRESETS {
            let spec = Json::parse(&format!(r#"{{"name":"e","kind":"expression","preset":"{preset}","duration":1.0}}"#)).unwrap();
            let clip = gen::generate(&spec, preset, skel)
                .unwrap_or_else(|e| panic!("{tier_name} failed on preset '{preset}': {e}"));
            for step in 0..=4 {
                let t = step as f32 * 0.25;
                sample_clip(skel, &clip, t, &mut pose);
                skel.model_space(&pose, &mut cur_m);
                for &b in &[hips, foot_l, foot_r] {
                    let drift = math3::length(math3::sub(cur_m[b].t, rest_m[b].t));
                    assert!(drift < 1e-5, "{tier_name} '{preset}' moved lower body bone {} by {drift} m", skel.names[b]);
                }
            }
        }
    }
}

#[test]
fn duchenne_happy_vs_non_duchenne_polite_smile() {
    let (_rig, skel, _) = build_homo_body_rig("female", 1.65, 64.0, true);
    let fb = FaceBones::of(&skel);
    let cheek_l = fb.cheek_l.expect("cheek_l");
    let lid_l = fb.eyelid_l.expect("eyelid_l");
    let mouth_l = fb.mouth_l.expect("mouth_l");

    let eval_peak = |preset: &str| {
        let p = FacialParams {
            preset: preset.into(),
            asymmetry: Some(0.0),
            micro_life: false,
            ..FacialParams::default()
        };
        let au = evaluate_params_at(&p, 0.5, 0.0);
        let mut deltas = Vec::new();
        fb.solve(&au, None, &mut deltas);
        (au, deltas)
    };

    let (au_happy, d_happy) = eval_peak("happy");
    let (au_polite, d_polite) = eval_peak("polite_smile");

    assert!(au_happy.mean(Au::Au6) > 0.70, "happy must engage AU6 (got {})", au_happy.mean(Au::Au6));
    assert!(au_happy.mean(Au::Au12) > 0.85, "happy must engage AU12");
    assert!(au_polite.mean(Au::Au6) < 1e-4, "polite_smile must NOT engage AU6 (got {})", au_polite.mean(Au::Au6));
    assert!(au_polite.mean(Au::Au12) > 0.65, "polite_smile must still pull AU12");

    let cheek_y_happy = d_happy.iter().find(|d| d.bone == cheek_l).map_or(0.0, |d| d.mov[1]);
    let cheek_y_polite = d_polite.iter().find(|d| d.bone == cheek_l).map_or(0.0, |d| d.mov[1]);
    let lid_happy = d_happy.iter().find(|d| d.bone == lid_l).map_or(0.0, |d| d.rot_deg[0]);
    let lid_polite = d_polite.iter().find(|d| d.bone == lid_l).map_or(0.0, |d| d.rot_deg[0]);
    let mouth_y_polite = d_polite.iter().find(|d| d.bone == mouth_l).map_or(0.0, |d| d.mov[1]);

    assert!(cheek_y_happy > cheek_y_polite + 0.003, "Duchenne happy should raise cheek >= 3 mm more than polite_smile");
    assert!(lid_happy > lid_polite + 2.0, "Duchenne happy should narrow orbital lid more than polite_smile");
    assert!(mouth_y_polite > 0.003, "polite_smile should still pull mouth corners upward");
}

#[test]
fn deceptive_veracity_strips_au6_and_leaks_sub_half_second_micro_expression() {
    let sincere = FacialParams {
        preset: "happy".into(),
        veracity: Veracity::Sincere,
        asymmetry: Some(0.0),
        micro_life: false,
        ..FacialParams::default()
    };

    let deceptive = FacialParams {
        veracity: Veracity::Deceptive,
        concealed_emotion: Some("contempt".into()),
        tell_intensity: 0.9,
        seed: 42,
        ..sincere.clone()
    };

    let guarded = FacialParams { veracity: Veracity::Guarded, ..sincere.clone() };

    let mut au14_leak_samples = 0usize;
    let mut peak_au14_diff = 0.0_f32;
    let mut max_gaze_yaw = 0.0_f32;
    let mut blink_peaks = 0usize;
    let mut in_blink = false;

    for i in 0..320 {
        let t = i as f64 * 0.01;
        let st_s = evaluate_params_at(&sincere, t, 0.0);
        let st_d = evaluate_params_at(&deceptive, t, 0.0);
        let st_g = evaluate_params_at(&guarded, t, 0.0);

        assert!(st_g.mean(Au::Au12) < 0.65 * st_s.mean(Au::Au12), "guarded must dampen AU12");
        assert!(st_d.mean(Au::Au6) < 0.25 * st_s.mean(Au::Au6), "deceptive happy must strip AU6");

        let au14_asym = (st_d.get_l(Au::Au14) - st_d.get_r(Au::Au14)).abs();
        peak_au14_diff = peak_au14_diff.max(au14_asym);
        if au14_asym > 0.35 {
            au14_leak_samples += 1;
        }
        max_gaze_yaw = max_gaze_yaw.max(st_d.gaze_deg[0].abs());

        let blink_now = st_d.mean(Au::Au45) > 0.45;
        if blink_now && !in_blink {
            blink_peaks += 1;
        }
        in_blink = blink_now;
    }

    let leak_dur_s = au14_leak_samples as f32 * 0.01;
    assert!(peak_au14_diff > 0.50, "expected unilateral AU14 contempt micro-leak, got {peak_au14_diff:.3}");
    assert!(
        leak_dur_s > 0.08 && leak_dur_s < 0.50,
        "Yan 2013 leaked micro-expression must be strictly < 0.50 s, measured {leak_dur_s:.3} s"
    );
    assert!(max_gaze_yaw > 5.0, "deceptive gaze aversion expected > 5 deg, got {max_gaze_yaw:.2}");
    assert!(blink_peaks >= 2, "expected post-statement double-blink recovery flurry (>= 2 peaks), got {blink_peaks}");

    assert_eq!(evaluate_params_at(&deceptive, 1.37, 0.0), evaluate_params_at(&deceptive, 1.37, 0.0));
}

#[test]
fn expressiveness_spectrum_asymmetry_and_kwon_blink_kinematics() {
    let levels = [
        Temperament::Static,
        Temperament::Stoic,
        Temperament::Reserved,
        Temperament::Natural,
        Temperament::Animated,
        Temperament::Theatrical,
    ];
    let mut prev_au12 = -1.0_f32;
    for temp in levels {
        let p = FacialParams {
            preset: "happy".into(),
            expressiveness: temp.expressiveness(),
            asymmetry: Some(0.0),
            micro_life: false,
            ..FacialParams::default()
        };
        let st = evaluate_params_at(&p, 0.5, 0.0);
        let au12 = st.mean(Au::Au12);
        assert!(au12 > prev_au12, "expressiveness spectrum should increase monotonically at {temp:?}: {au12} <= {prev_au12}");
        prev_au12 = au12;
    }

    let asym_count = (1..=200u64).filter(|&s| natural_asymmetry(s, 1.0, None).abs() > 0.05).count();
    assert!(
        (155..=190).contains(&asym_count),
        "expected ~86.7% (173/200) natural asymmetry, got {asym_count}/200"
    );
    assert_eq!(natural_asymmetry(42, 0.18, None), 0.0, "stoic <= 0.25 suppresses natural asymmetry");
    assert_eq!(natural_asymmetry(42, 1.0, Some(0.0)), 0.0, "explicit asymmetry=0 forces symmetry");

    assert_eq!(kwon_blink_pulse(-0.01, BLINK_TOTAL_S), 0.0);
    assert!(kwon_blink_pulse(BLINK_CLOSE_S * 0.5, BLINK_TOTAL_S) > 0.35);
    assert_eq!(kwon_blink_pulse(BLINK_CLOSE_S + 0.02, BLINK_TOTAL_S), 1.0);
    assert_eq!(kwon_blink_pulse(BLINK_CLOSE_S + BLINK_HOLD_S - 0.005, BLINK_TOTAL_S), 1.0);
    let reopen_100ms = kwon_blink_pulse(BLINK_CLOSE_S + BLINK_HOLD_S + 0.10, BLINK_TOTAL_S);
    assert!(reopen_100ms > 0.25 && reopen_100ms < 0.85, "slow asymmetric reopen expected at +100ms, got {reopen_100ms}");
    assert_eq!(kwon_blink_pulse(BLINK_TOTAL_S + 0.001, BLINK_TOTAL_S), 0.0);
}

#[test]
fn facial_controller_blends_deterministically_and_drives_lip_flap() {
    let (_rig, skel, _) = build_homo_body_rig("male", 1.75, 80.0, true);
    let jaw = skel.find("jaw").expect("jaw");
    let foot_l = skel.find("foot_l").expect("foot_l");

    let p0 = FacialParams { preset: "neutral".into(), micro_life: false, ..FacialParams::default() };
    let mut ctrl = FacialController::new(p0, 0.0);

    let p1 = FacialParams { preset: "surprised".into(), micro_life: false, ..FacialParams::default() };
    ctrl.set_params(p1.clone(), 1.0, 0.5);

    let au_mid = ctrl.evaluate_au(1.25, 0.0);
    let au_end = ctrl.evaluate_au(1.60, 0.0);
    assert!(au_mid.mean(Au::Au1) > 0.2 && au_mid.mean(Au::Au1) < au_end.mean(Au::Au1));

    let quiet = FacialParams { preset: "neutral".into(), micro_life: false, ..FacialParams::default() };
    let talk_ctrl = FacialController::new(quiet, 0.0);
    let mut pose_quiet = skel.rest_pose();
    let mut pose_loud = skel.rest_pose();
    talk_ctrl.evaluate(&skel, 2.0, 0.0, &mut pose_quiet);
    talk_ctrl.evaluate(&skel, 2.0, 0.85, &mut pose_loud);
    assert_eq!(pose_quiet.local[foot_l], pose_loud.local[foot_l], "facial controller must never touch feet");
    assert!(pose_loud.local[jaw].r[0].abs() > pose_quiet.local[jaw].r[0].abs() + 0.05, "lip_flap must open jaw");

    let rt = FacialParams::from_json(&p1.to_json(), "expr").expect("round-trip FacialParams");
    assert_eq!(rt.preset, "surprised");

    // Monotonicity & continuity of temperament_gains across 0.0..=1.5 + NaN/Inf/negative time safety.
    let mut prev = specula_anim::facial::temperament_gains(0.0);
    for i in 1..=150 {
        let e = i as f32 * 0.01;
        let cur = specula_anim::facial::temperament_gains(e);
        assert!(cur.0 >= prev.0 - 1e-6 && cur.1 >= prev.1 - 1e-6 && cur.2 >= prev.2 - 1e-6, "non-monotonic at e={e}: {prev:?} -> {cur:?}");
        assert!((cur.1 - prev.1).abs() < 0.05, "discontinuous micro_scale jump at e={e}: {prev:?} -> {cur:?}");
        prev = cur;
    }
    let st_inf = evaluate_params_at(&p1, f64::INFINITY, f32::NAN);
    assert!(st_inf.gaze_deg.iter().all(|v| v.is_finite()));
    let st_neg = evaluate_params_at(&FacialParams { veracity: Veracity::Deceptive, ..p1.clone() }, -5.4, 0.0);
    assert!(st_neg.head_deg.iter().all(|v| v.is_finite()));

    // Smooth jaw_deg transition (no frame-0 snap) and jaw_deg: Some(0.0) does not silence lip_flap.
    let mut jctrl = FacialController::new(FacialParams { jaw_deg: Some(0.0), micro_life: false, ..FacialParams::default() }, 0.0);
    jctrl.set_params(FacialParams { jaw_deg: Some(24.0), micro_life: false, ..FacialParams::default() }, 1.0, 1.0);
    let mut p_start = skel.rest_pose();
    let mut p_mid = skel.rest_pose();
    let mut p_end = skel.rest_pose();
    jctrl.evaluate(&skel, 1.0, 0.0, &mut p_start);
    jctrl.evaluate(&skel, 1.5, 0.0, &mut p_mid);
    jctrl.evaluate(&skel, 2.0, 0.0, &mut p_end);
    assert!(p_start.local[jaw].r[0].abs() < 0.01, "jaw must not snap at t=start");
    assert!(p_mid.local[jaw].r[0].abs() > 0.05 && p_mid.local[jaw].r[0].abs() < p_end.local[jaw].r[0].abs());

    let zero_jaw_ctrl = FacialController::new(FacialParams { jaw_deg: Some(0.0), micro_life: false, ..FacialParams::default() }, 0.0);
    let mut p_lip = skel.rest_pose();
    zero_jaw_ctrl.evaluate(&skel, 2.0, 0.9, &mut p_lip);
    assert!(p_lip.local[jaw].r[0].abs() > 0.05, "jaw_deg: Some(0.0) must not silence live lip_flap speech");
}
