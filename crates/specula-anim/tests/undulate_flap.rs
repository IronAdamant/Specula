//! Verification tests for the `undulate`, `flap` and `glide` procedural motion generators
//! (docs/design/EXEMPLARIA.md Stages C & B; research C3 & C5).
//!
//! Strictly deterministic: uses `specula_core::dmath` and `BTreeMap` only.

#![forbid(unsafe_code)]

use specula_anim::blend::{self, Base};
use specula_anim::checks::{check_clip, MotionRules};
use specula_anim::clip::Clip;
use specula_anim::gen::{cruise_speed_ms, generate, pennycuick_freq_hz, stroke_angle_deg};
use specula_anim::math::{math3, Affine};
use specula_anim::set::{AnimSet, ClipId};
use specula_anim::skeleton::Skeleton;
use specula_core::Json;
use specula_model::rig::{Bone, Rig};

fn chain_rig(n_seg: usize, len: f32, y_ground: f32, with_fins: bool) -> Skeleton {
    let mut bones = Vec::new();
    bones.push(Bone { name: "root".into(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 0.0, 0.05] });
    let seg_l = len / n_seg as f32;
    let z_front = 0.45 * len;
    for i in 0..n_seg {
        let z0 = z_front - seg_l * i as f32;
        let z1 = z_front - seg_l * (i + 1) as f32;
        bones.push(Bone {
            name: format!("seg_{i}"),
            parent: Some(if i == 0 { 0 } else { i }),
            head: [0.0, y_ground, z0],
            tail: [0.0, y_ground, z1],
        });
    }
    bones.push(Bone {
        name: "head".into(),
        parent: Some(1),
        head: [0.0, y_ground, z_front],
        tail: [0.0, y_ground, z_front + 0.12 * len],
    });
    if with_fins {
        let z_pec = z_front - 1.2 * seg_l;
        bones.push(Bone { name: "pec_l".into(), parent: Some(2), head: [0.05, y_ground, z_pec], tail: [0.22, y_ground - 0.02, z_pec - 0.08] });
        bones.push(Bone { name: "pec_r".into(), parent: Some(2), head: [-0.05, y_ground, z_pec], tail: [-0.22, y_ground - 0.02, z_pec - 0.08] });
    }
    Skeleton::from_rig(&Rig { bones }).unwrap()
}

fn bird_rig() -> Skeleton {
    // Crow-proportioned bird rig with 3-segment wings and 3-segment digitigrade legs + foot.
    let bones = vec![
        Bone { name: "root".into(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 0.0, 0.05] },
        Bone { name: "pelvis".into(), parent: Some(0), head: [0.0, 0.21, -0.02], tail: [0.0, 0.24, 0.04] },
        Bone { name: "spine_0".into(), parent: Some(1), head: [0.0, 0.24, 0.04], tail: [0.0, 0.28, 0.10] },
        Bone { name: "spine_1".into(), parent: Some(2), head: [0.0, 0.26, 0.07], tail: [0.0, 0.30, 0.12] },
        Bone { name: "head".into(), parent: Some(3), head: [0.0, 0.36, 0.14], tail: [0.0, 0.36, 0.20] },
        Bone { name: "tail".into(), parent: Some(1), head: [0.0, 0.19, -0.08], tail: [0.0, 0.17, -0.25] },
        // Left wing (0.45 m half-span)
        Bone { name: "wing_upper_l".into(), parent: Some(3), head: [0.05, 0.29, 0.06], tail: [0.16, 0.30, 0.04] },
        Bone { name: "wing_lower_l".into(), parent: Some(6), head: [0.16, 0.30, 0.04], tail: [0.29, 0.30, 0.02] },
        Bone { name: "wing_tip_l".into(), parent: Some(7), head: [0.29, 0.30, 0.02], tail: [0.46, 0.30, -0.05] },
        // Right wing (-0.45 m half-span)
        Bone { name: "wing_upper_r".into(), parent: Some(3), head: [-0.05, 0.29, 0.06], tail: [-0.16, 0.30, 0.04] },
        Bone { name: "wing_lower_r".into(), parent: Some(9), head: [-0.16, 0.30, 0.04], tail: [-0.29, 0.30, 0.02] },
        Bone { name: "wing_tip_r".into(), parent: Some(10), head: [-0.29, 0.30, 0.02], tail: [-0.46, 0.30, -0.05] },
        // Left 3-segment avian Z-leg + horizontal foot
        Bone { name: "thigh_l".into(), parent: Some(1), head: [0.04, 0.19, -0.02], tail: [0.04, 0.15, 0.02] },
        Bone { name: "shin_l".into(), parent: Some(12), head: [0.04, 0.15, 0.02], tail: [0.04, 0.07, -0.01] },
        Bone { name: "tarsus_l".into(), parent: Some(13), head: [0.04, 0.07, -0.01], tail: [0.04, 0.01, 0.005] },
        Bone { name: "foot_l".into(), parent: Some(14), head: [0.04, 0.01, 0.005], tail: [0.04, 0.01, 0.045] },
        // Right 3-segment avian Z-leg + horizontal foot
        Bone { name: "thigh_r".into(), parent: Some(1), head: [-0.04, 0.19, -0.02], tail: [-0.04, 0.15, 0.02] },
        Bone { name: "shin_r".into(), parent: Some(16), head: [-0.04, 0.15, 0.02], tail: [-0.04, 0.07, -0.01] },
        Bone { name: "tarsus_r".into(), parent: Some(17), head: [-0.04, 0.07, -0.01], tail: [-0.04, 0.01, 0.005] },
        Bone { name: "foot_r".into(), parent: Some(18), head: [-0.04, 0.01, 0.005], tail: [-0.04, 0.01, 0.045] },
    ];
    Skeleton::from_rig(&Rig { bones }).unwrap()
}

fn eval_model(set: &AnimSet, id: ClipId, t: f32) -> Vec<Affine> {
    let mut pose = set.skeleton.rest_pose();
    blend::sample(&set.skeleton, set.clip(id), set.track_bones(id), t, Base::Rest, &mut pose);
    let mut model = Vec::with_capacity(set.skeleton.len());
    set.skeleton.model_space(&pose, &mut model);
    model
}

fn bone_tail_world(skel: &Skeleton, model: &[Affine], b: usize) -> [f32; 3] {
    let tip_local = math3::sub(skel.tails[b], skel.heads[b]);
    model[b].apply_point(tip_local)
}

fn wrap_set_and_check(skel: &Skeleton, rig_name: &str, spec: &Json, rules: &MotionRules) -> (AnimSet, ClipId, Clip, specula_anim::checks::Report) {
    let set_json = Json::obj([("anims", Json::from(1)), ("clips", Json::arr([spec.clone()]))]);
    let set = AnimSet::load(&set_json.to_pretty(), skel.clone()).unwrap_or_else(|e| panic!("load failed: {e}"));
    let id = set.id(spec.get("name").and_then(Json::as_str).unwrap()).unwrap();
    let report = check_clip(&set, rig_name, id, rules, None);
    let clip = set.clip(id).clone();
    (set, id, clip, report)
}

fn chain_names_json(n: usize) -> Json {
    Json::arr((0..n).map(|i| Json::from(format!("seg_{i}"))))
}

#[test]
fn undulate_swim_modes_grow_tailward_and_propagate_waves() {
    let skel = chain_rig(12, 1.2, 0.15, true);
    let mut anterior_ratios = Vec::new();
    for mode in ["anguilliform", "subcarangiform", "carangiform", "thunniform"] {
        let spec = Json::obj([
            ("name", Json::from(format!("swim_{mode}"))),
            ("kind", Json::from("undulate")),
            ("mode", Json::from(mode)),
            ("duration", Json::from(0.8)),
            ("chain", chain_names_json(12)),
            ("head_bone", Json::from("head")),
            (
                "fins",
                Json::arr([
                    Json::obj([("bone", Json::from("pec_l")), ("axis", Json::from("y")), ("deg", Json::from(14.0)), ("phase", Json::from(0.0))]),
                    Json::obj([("bone", Json::from("pec_r")), ("axis", Json::from("y")), ("deg", Json::from(-14.0)), ("phase", Json::from(0.5))]),
                ]),
            ),
        ]);
        let (set, id, clip, report) = wrap_set_and_check(&skel, "fish", &spec, &MotionRules::default());
        assert!(report.passed(), "{mode} failed check_clip: {report:#?}");
        assert!(clip.distance > 0.2, "{mode} should compute forward swim distance");

        let steps = 48;
        let mut head_x_max = 0.0f32;
        let mut mid_x_max = 0.0f32;
        let mut tail_x_max = 0.0f32;
        let mut mid_peak_k = 0usize;
        let mut mid_peak_val = f32::NEG_INFINITY;
        let mut tail_peak_k = 0usize;
        let mut tail_peak_val = f32::NEG_INFINITY;

        for k in 0..steps {
            let t = clip.duration * k as f32 / steps as f32;
            let m = eval_model(&set, id, t);
            // Exact bone lengths preserved across every segment.
            for i in 0..12 {
                let bi = i + 1;
                let h = m[bi].t;
                let tip = bone_tail_world(&skel, &m, bi);
                let rest_l = math3::length(math3::sub(skel.tails[bi], skel.heads[bi]));
                let cur_l = math3::length(math3::sub(tip, h));
                assert!((cur_l - rest_l).abs() < 1e-3, "{mode} seg_{i} stretched: {cur_l} vs {rest_l}");
            }
            let x_head = m[1].t[0];
            let x_mid = m[6].t[0];
            let x_tail = bone_tail_world(&skel, &m, 12)[0];
            head_x_max = head_x_max.max(x_head.abs());
            mid_x_max = mid_x_max.max(x_mid.abs());
            tail_x_max = tail_x_max.max(x_tail.abs());
            if x_mid > mid_peak_val {
                mid_peak_val = x_mid;
                mid_peak_k = k;
            }
            if x_tail > tail_peak_val {
                tail_peak_val = x_tail;
                tail_peak_k = k;
            }
        }
        assert!(tail_x_max > mid_x_max * 1.15, "{mode}: tail ({tail_x_max}) should exceed mid ({mid_x_max})");
        assert!(tail_x_max > head_x_max * 1.4, "{mode}: tail ({tail_x_max}) should exceed head ({head_x_max})");
        // Travelling wave propagates anterior -> posterior: tail peak lags midbody peak in time.
        let lag = (tail_peak_k + steps - mid_peak_k) % steps;
        assert!(lag > 0 && lag < steps - 1, "{mode}: wave did not propagate (mid peak {mid_peak_k}, tail peak {tail_peak_k})");
        anterior_ratios.push((mode, mid_x_max / tail_x_max));
    }
    // Anguilliform carries higher anterior/midbody participation than thunniform (C5 §1).
    assert!(
        anterior_ratios[0].1 > anterior_ratios[3].1,
        "anguilliform mid/tail ratio ({}) should exceed thunniform ({})",
        anterior_ratios[0].1,
        anterior_ratios[3].1
    );
}

#[test]
fn undulate_snake_four_ground_gaits_hold_ground_plane_and_distinct_kinematics() {
    let y0 = 0.025f32;
    let skel = chain_rig(14, 1.2, y0, false);

    // 1. Lateral undulation: flat on ground plane, broad S-wave.
    let lat_spec = Json::obj([
        ("name", Json::from("slither_lateral")),
        ("kind", Json::from("undulate")),
        ("mode", Json::from("lateral_undulation")),
        ("duration", Json::from(0.9)),
        ("chain", chain_names_json(14)),
        ("head_bone", Json::from("head")),
    ]);
    let (lat_set, lat_id, lat_clip, lat_rep) = wrap_set_and_check(&skel, "snake", &lat_spec, &MotionRules::default());
    assert!(lat_rep.passed(), "lateral_undulation failed check_clip: {lat_rep:#?}");
    let mut lat_max_x = 0.0f32;
    for k in 0..32 {
        let m = eval_model(&lat_set, lat_id, lat_clip.duration * k as f32 / 32.0);
        for (b, aff) in m.iter().enumerate().skip(1) {
            assert!(aff.t[1] >= y0 - 1e-3, "lateral_undulation bone {b} dipped below rest_y: {}", aff.t[1]);
            lat_max_x = lat_max_x.max(aff.t[0].abs());
        }
    }
    assert!(lat_max_x > 0.05, "lateral_undulation should sweep sideways (got {lat_max_x})");

    // 2. Concertina: head-to-tail Z span oscillates as zones coil and extend, staying on ground.
    let con_spec = Json::obj([
        ("name", Json::from("slither_concertina")),
        ("kind", Json::from("undulate")),
        ("mode", Json::from("concertina")),
        ("duration", Json::from(1.2)),
        ("chain", chain_names_json(14)),
        ("head_bone", Json::from("head")),
    ]);
    let (con_set, con_id, con_clip, con_rep) = wrap_set_and_check(&skel, "snake", &con_spec, &MotionRules::default());
    assert!(con_rep.passed(), "concertina failed check_clip: {con_rep:#?}");
    let (mut span_min, mut span_max) = (f32::MAX, f32::MIN);
    for k in 0..36 {
        let m = eval_model(&con_set, con_id, con_clip.duration * k as f32 / 36.0);
        let z_head = m[1].t[2];
        let z_tail = bone_tail_world(&skel, &m, 14)[2];
        let span = (z_head - z_tail).abs();
        span_min = span_min.min(span);
        span_max = span_max.max(span);
        for (b, aff) in m.iter().enumerate().skip(1) {
            assert!(aff.t[1] >= y0 - 1e-3, "concertina bone {b} penetrated ground: {}", aff.t[1]);
        }
    }
    assert!(span_max - span_min > 0.02, "concertina Z span should pulse (min={span_min}, max={span_max})");

    // 3. Sidewinding: lifted arches clear ground while static patches rest on ground, zero penetration.
    let sw_spec = Json::obj([
        ("name", Json::from("slither_sidewinding")),
        ("kind", Json::from("undulate")),
        ("mode", Json::from("sidewinding")),
        ("duration", Json::from(0.95)),
        ("chain", chain_names_json(14)),
        ("head_bone", Json::from("head")),
    ]);
    let (sw_set, sw_id, sw_clip, sw_rep) = wrap_set_and_check(&skel, "snake", &sw_spec, &MotionRules::default());
    assert!(sw_rep.passed(), "sidewinding failed check_clip: {sw_rep:#?}");
    let mut sw_max_y = y0;
    let mut sw_grounded_frames = 0usize;
    for k in 0..36 {
        let m = eval_model(&sw_set, sw_id, sw_clip.duration * k as f32 / 36.0);
        let mut frame_min_y = f32::MAX;
        for (b, aff) in m.iter().enumerate().take(15).skip(1) {
            let y = aff.t[1];
            assert!(y >= y0 - 2e-3, "sidewinding bone {b} penetrated ground: {y}");
            sw_max_y = sw_max_y.max(y);
            frame_min_y = frame_min_y.min(y);
        }
        if frame_min_y <= y0 + 0.008 {
            sw_grounded_frames += 1;
        }
    }
    assert!(sw_max_y > y0 + 0.025, "sidewinding should form lifted arches (max_y={sw_max_y})");
    assert!(sw_grounded_frames >= 30, "sidewinding should keep static ground contacts every frame");

    // 4. Rectilinear: near-zero lateral swing, ground contact maintained.
    let rec_spec = Json::obj([
        ("name", Json::from("slither_rectilinear")),
        ("kind", Json::from("undulate")),
        ("mode", Json::from("rectilinear")),
        ("duration", Json::from(1.8)),
        ("chain", chain_names_json(14)),
        ("head_bone", Json::from("head")),
    ]);
    let (rec_set, rec_id, rec_clip, rec_rep) = wrap_set_and_check(&skel, "snake", &rec_spec, &MotionRules::default());
    assert!(rec_rep.passed(), "rectilinear failed check_clip: {rec_rep:#?}");
    let mut rec_max_x = 0.0f32;
    for k in 0..32 {
        let m = eval_model(&rec_set, rec_id, rec_clip.duration * k as f32 / 32.0);
        for aff in m.iter().take(15).skip(1) {
            assert!(aff.t[1] >= y0 - 1e-3, "rectilinear dipped below ground: {}", aff.t[1]);
            rec_max_x = rec_max_x.max(aff.t[0].abs());
        }
    }
    assert!(rec_max_x < 0.015, "rectilinear should move nearly straight (max_x={rec_max_x})");

    // Determinism check: identical clips across repeated runs.
    let c1 = generate(&lat_spec, "", &skel).unwrap();
    let c2 = generate(&lat_spec, "", &skel).unwrap();
    assert_eq!(c1, c2);
}

#[test]
fn flap_pennycuick_scaling_stroke_phases_fold_and_glide() {
    // 1. Pennycuick (1996) frequency verified against C3 §3.1 table.
    let f_crow = pennycuick_freq_hz(0.553, Some(0.925), Some(0.147), 1.23, 1.0);
    let f_eagle = pennycuick_freq_hz(4.069, Some(2.03), Some(0.5970), 1.23, 1.0);
    let f_duck = pennycuick_freq_hz(1.082, Some(0.88), Some(0.1062), 1.23, 1.0);
    let f_finch = pennycuick_freq_hz(0.021, Some(0.26), Some(0.0114), 1.23, 0.5);
    assert!((f_crow - 4.74).abs() < 0.08, "crow Pennycuick f={f_crow}");
    assert!((f_eagle - 2.96).abs() < 0.08, "eagle Pennycuick f={f_eagle}");
    assert!((f_duck - 7.12).abs() < 0.12, "duck Pennycuick f={f_duck}");
    assert!((f_finch - 15.6).abs() < 0.6, "bounding chaffinch Pennycuick f={f_finch}");
    assert!(f_eagle < f_crow && f_crow < f_duck && f_duck < f_finch);
    assert!(stroke_angle_deg(2.03) < stroke_angle_deg(0.91));
    assert!(cruise_speed_ms(4.069) > cruise_speed_ms(0.566));

    // 2. Active `flap` clip with Pennycuick auto-duration (omitting `duration`).
    let skel = bird_rig();
    let fly_spec = Json::obj([
        ("name", Json::from("fly")),
        ("kind", Json::from("flap")),
        ("body", Json::from("auto")),
        ("mass_kg", Json::from(0.566)),
        ("wingspan", Json::from(0.91)),
        ("wing_area", Json::from(0.1378)),
        ("recovery", Json::from("flexed")),
        ("tuck_legs", Json::from(true)),
    ]);
    let (fly_set, fly_id, fly_clip, fly_rep) = wrap_set_and_check(&skel, "bird", &fly_spec, &MotionRules::default());
    assert!(fly_rep.passed(), "fly clip failed check_clip under default rules: {fly_rep:#?}");
    assert!(fly_clip.off_ground, "airborne flap clip must set off_ground");
    let expected_freq = pennycuick_freq_hz(0.566, Some(0.91), Some(0.1378), 1.23, 1.0);
    let expected_dur = 1.0 / expected_freq;
    assert!((fly_clip.duration - expected_dur).abs() < 1e-3, "auto-duration {} != {}", fly_clip.duration, expected_dur);
    assert!(fly_clip.events.iter().any(|e| e.name == "wingbeat"), "missing wingbeat event");

    // Verify downstroke extension vs upstroke elbow/wrist fold (C3 §4).
    let tip_l = skel.find("wing_tip_l").unwrap();
    let m_top = eval_model(&fly_set, fly_id, 0.0);
    let m_down = eval_model(&fly_set, fly_id, 0.275 * fly_clip.duration);
    let m_bot = eval_model(&fly_set, fly_id, 0.55 * fly_clip.duration);
    let m_up = eval_model(&fly_set, fly_id, 0.775 * fly_clip.duration);
    let y_top = bone_tail_world(&skel, &m_top, tip_l)[1];
    let y_bot = bone_tail_world(&skel, &m_bot, tip_l)[1];
    let x_down = bone_tail_world(&skel, &m_down, tip_l)[0];
    let x_up = bone_tail_world(&skel, &m_up, tip_l)[0];
    assert!(y_top > y_bot + 0.18, "wingtip should sweep down from top ({y_top}) to bottom ({y_bot})");
    assert!(x_down > x_up + 0.06, "downstroke span ({x_down}) should exceed folded upstroke span ({x_up})");

    // 3. Grounded wing-tuck fold (`fold: 1.0`, C3 §5) keeps feet planted and slashes wingspan.
    let fold_spec = Json::obj([
        ("name", Json::from("idle_folded")),
        ("kind", Json::from("flap")),
        ("body", Json::from("auto")),
        ("duration", Json::from(2.4)),
        ("fold", Json::from(1.0)),
        ("tuck_legs", Json::from(false)),
    ]);
    let (fold_set, fold_id, _fold_clip, fold_rep) = wrap_set_and_check(&skel, "bird", &fold_spec, &MotionRules::default());
    assert!(fold_rep.passed(), "grounded folded idle failed check_clip: {fold_rep:#?}");
    let m_fold = eval_model(&fold_set, fold_id, 0.5);
    let x_folded = bone_tail_world(&skel, &m_fold, tip_l)[0].abs();
    let x_rest = skel.tails[tip_l][0].abs();
    assert!(x_folded < 0.45 * x_rest, "Z-fold should slash half-span from {x_rest} to < 45% (got {x_folded})");

    // 4. Soaring `glide` clip with gentle banking and horizon-stabilised head.
    let glide_spec = Json::obj([
        ("name", Json::from("glide")),
        ("kind", Json::from("glide")),
        ("body", Json::from("auto")),
        ("duration", Json::from(2.4)),
        ("mass_kg", Json::from(4.069)),
        ("dihedral", Json::from(8.0)),
        ("bank", Json::from(14.0)),
    ]);
    let (glide_set, glide_id, glide_clip, glide_rep) = wrap_set_and_check(&skel, "bird", &glide_spec, &MotionRules::default());
    assert!(glide_rep.passed(), "glide failed check_clip under default rules: {glide_rep:#?}");
    assert!(glide_clip.off_ground, "glide clip must set off_ground");
    assert!(glide_clip.distance > 20.0, "glide should compute Alerstam cruise distance");
    let m_bank = eval_model(&glide_set, glide_id, 0.25 * glide_clip.duration);
    let tip_r = skel.find("wing_tip_r").unwrap();
    let yl = bone_tail_world(&skel, &m_bank, tip_l)[1];
    let yr = bone_tail_world(&skel, &m_bank, tip_r)[1];
    assert!((yl - yr).abs() > 0.08, "banking glide should tilt left ({yl}) vs right ({yr}) wingtips");

    // Determinism check.
    assert_eq!(generate(&fly_spec, "", &skel).unwrap(), generate(&fly_spec, "", &skel).unwrap());
    assert_eq!(generate(&glide_spec, "", &skel).unwrap(), generate(&glide_spec, "", &skel).unwrap());
}

#[test]
fn off_ground_checks_skip_floating_but_catch_penetration_and_honor_hover_band() {
    let skel = bird_rig();
    let fly_spec = Json::obj([
        ("name", Json::from("fly")),
        ("kind", Json::from("flap")),
        ("body", Json::from("auto")),
        ("mass_kg", Json::from(0.566)),
        ("wingspan", Json::from(0.91)),
        ("wing_area", Json::from(0.1378)),
        ("tuck_legs", Json::from(true)),
    ]);

    // 1. Default rules: airborne flap passes, skips grounded foot_sliding/floating cleanly,
    //    and still runs ground_penetration, loop_seam and root_drift.
    let (fly_set, fly_id, fly_clip, def_rep) = wrap_set_and_check(&skel, "bird", &fly_spec, &MotionRules::default());
    assert!(fly_clip.off_ground);
    assert!(def_rep.passed(), "airborne flap must pass default MotionRules: {def_rep:#?}");
    assert!(def_rep.skipped.iter().any(|s| s.starts_with("foot_sliding:") && s.contains("off-ground")), "{:?}", def_rep.skipped);
    assert!(def_rep.skipped.iter().any(|s| s.starts_with("floating:") && s.contains("off-ground")), "{:?}", def_rep.skipped);
    for ran in ["ground_penetration", "loop_seam", "root_drift"] {
        assert!(def_rep.checks.iter().any(|c| c.check == ran && c.passed), "expected '{ran}' to run and pass: {def_rep:#?}");
    }

    // 2. Engine-derived `off_ground` is NEVER serialized into clip JSON and cannot be set there.
    let rt_json = fly_clip.to_json();
    assert!(rt_json.get("off_ground").is_none(), "off_ground must not serialize into clip JSON");
    let decoded = Clip::from_json(&rt_json, "").unwrap();
    assert!(!decoded.off_ground, "decoded plain clip JSON never carries engine-only off_ground");

    // 3. Grounded folded flap stays off_ground == false — even when `tuck_legs: true` (N6 fix) —
    //    and still runs floating/foot_sliding checks.
    let fold_spec = Json::obj([
        ("name", Json::from("idle_folded")),
        ("kind", Json::from("flap")),
        ("body", Json::from("auto")),
        ("duration", Json::from(2.4)),
        ("fold", Json::from(1.0)),
        ("tuck_legs", Json::from(false)),
    ]);
    let (_, _, fold_clip, fold_rep) = wrap_set_and_check(&skel, "bird", &fold_spec, &MotionRules::default());
    assert!(!fold_clip.off_ground);
    assert!(fold_clip.to_json().get("off_ground").is_none());
    assert!(fold_rep.passed(), "grounded fold should pass: {fold_rep:#?}");
    assert!(fold_rep.checks.iter().any(|c| c.check == "floating"), "grounded fold must run floating: {fold_rep:#?}");
    assert!(fold_rep.checks.iter().any(|c| c.check == "foot_sliding"), "grounded fold must run foot_sliding: {fold_rep:#?}");

    let grounded_tucked = Json::obj([
        ("name", Json::from("grounded_tucked")),
        ("kind", Json::from("flap")),
        ("body", Json::from("auto")),
        ("duration", Json::from(1.2)),
        ("fold", Json::from(1.0)),
        ("tuck_legs", Json::from(true)),
    ]);
    let (_, _, gt_clip, gt_rep) = wrap_set_and_check(&skel, "bird", &grounded_tucked, &MotionRules::default());
    assert!(!gt_clip.off_ground, "grounded flap with tuck_legs=true must NOT set off_ground");
    assert!(gt_rep.checks.iter().any(|c| c.check == "floating"), "grounded flap with tuck_legs must still run floating: {gt_rep:#?}");
    assert!(gt_rep.checks.iter().any(|c| c.check == "foot_sliding"), "grounded flap with tuck_legs must still run foot_sliding: {gt_rep:#?}");

    // 4. Explicit [motion.hover] band is still enforced on off_ground clips.
    let in_band = MotionRules { hover: vec![("*/*".to_string(), [0.0, 200.0])], ..Default::default() };
    let in_rep = check_clip(&fly_set, "bird", fly_id, &in_band, None);
    assert!(in_rep.passed() && in_rep.checks.iter().any(|c| c.check == "hover"), "in-band hover should run and pass: {in_rep:#?}");
    let out_band = MotionRules { hover: vec![("*/*".to_string(), [200.0, 400.0])], ..Default::default() };
    let out_rep = check_clip(&fly_set, "bird", fly_id, &out_band, None);
    assert!(!out_rep.passed() && out_rep.checks.iter().any(|c| c.check == "hover" && !c.passed), "out-of-band hover must fail: {out_rep:#?}");

    // 5. Engine-derived off-ground clips STILL catch ground_penetration when geometry dips below y = 0.
    let low_glide = Json::obj([
        ("name", Json::from("dip_glide")),
        ("kind", Json::from("glide")),
        ("body", Json::from("auto")),
        ("duration", Json::from(1.0)),
        ("bank", Json::from(45.0)),
        ("dihedral", Json::from(-30.0)),
        ("bob", Json::from(0.0)),
    ]);
    let (_, _, dip_clip, dip_rep) = wrap_set_and_check(&skel, "bird", &low_glide, &MotionRules::default());
    assert!(dip_clip.off_ground);
    assert!(!dip_rep.passed(), "off-ground clip dipping below y=0 must fail ground_penetration: {dip_rep:#?}");
    assert!(
        dip_rep.checks.iter().any(|c| c.check == "ground_penetration" && !c.passed),
        "expected ground_penetration failure: {dip_rep:#?}"
    );
}

#[test]
fn clip_json_rejects_off_ground_spoofing_on_sliding_walk() {
    let skel = bird_rig();
    // A hand-keyed sliding clip attempting to bypass foot_sliding/floating via `"off_ground": true`.
    let spoof_clip = Json::obj([
        ("name", Json::from("sliding_walk")),
        ("kind", Json::from("clip")),
        ("duration", Json::from(1.0)),
        ("loop", Json::from("loop")),
        ("distance", Json::from(1.2)),
        ("off_ground", Json::from(true)),
        (
            "tracks",
            Json::arr([Json::obj([
                ("bone", Json::from("pelvis")),
                ("channel", Json::from("translation")),
                ("interp", Json::from("linear")),
                ("times", Json::arr([Json::from(0.0), Json::from(1.0)])),
                ("values", Json::arr([Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)]), Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])])),
            ])]),
        ),
    ]);
    let err = Clip::from_json(&spoof_clip, "").expect_err("clip JSON must refuse off_ground");
    assert!(err.message.contains("off_ground"), "unexpected error: {err}");

    let set_json = Json::obj([("anims", Json::from(1)), ("clips", Json::arr([spoof_clip]))]).to_pretty();
    let set_err = AnimSet::load(&set_json, skel.clone()).expect_err("AnimSet::load must refuse off_ground in clip JSON");
    assert!(set_err.message.contains("off_ground"), "unexpected set error: {set_err}");

    // Without `"off_ground"`, the same sliding walk loads cleanly and FAILS foot_sliding as required.
    let honest_clip = Json::obj([
        ("name", Json::from("sliding_walk")),
        ("kind", Json::from("clip")),
        ("duration", Json::from(1.0)),
        ("loop", Json::from("loop")),
        ("distance", Json::from(1.2)),
        (
            "tracks",
            Json::arr([Json::obj([
                ("bone", Json::from("pelvis")),
                ("channel", Json::from("translation")),
                ("interp", Json::from("linear")),
                ("times", Json::arr([Json::from(0.0), Json::from(1.0)])),
                ("values", Json::arr([Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)]), Json::arr([Json::from(0.0), Json::from(0.0), Json::from(0.0)])])),
            ])]),
        ),
    ]);
    let (_, _, clip, rep) = wrap_set_and_check(&skel, "bird", &honest_clip, &MotionRules::default());
    assert!(!clip.off_ground);
    assert!(
        rep.checks.iter().any(|c| c.check == "foot_sliding" && !c.passed),
        "sliding hand-keyed walk must fail foot_sliding: {rep:#?}"
    );
}
