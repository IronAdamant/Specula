use core::f32::consts::PI;
use std::collections::BTreeMap;

use specula_core::{dmath, Json};
use specula_model::math3;

use super::hand_proportions::*;
use super::spec_check::*;

fn add_sphere(pos: &mut Vec<[f32; 3]>, idx: &mut Vec<u32>, ctr: [f32; 3], r: f32) -> Vec<usize> {
    let base = pos.len();
    let (st, sl) = (10usize, 14usize);
    for i in 0..=st {
        let (sp, cp) = dmath::sin_cos((i as f32 / st as f32) * PI);
        for j in 0..sl {
            let (st2, ct2) = dmath::sin_cos((j as f32 / sl as f32) * 2.0 * PI);
            pos.push([ctr[0] + r * sp * ct2, ctr[1] + r * cp, ctr[2] + r * sp * st2]);
        }
    }
    for i in 0..st {
        for j in 0..sl {
            let jn = (j + 1) % sl;
            let (a, b) = ((base + i * sl + j) as u32, (base + i * sl + jn) as u32);
            let (c, d) = ((base + (i + 1) * sl + j) as u32, (base + (i + 1) * sl + jn) as u32);
            if i > 0 { idx.extend_from_slice(&[a, d, b]); }
            if i + 1 < st { idx.extend_from_slice(&[a, c, d]); }
        }
    }
    (base..pos.len()).collect()
}

/// Adds a curved upper eyelid margin (`eye_socket` -> `eye_lid` -> [`subdiv` shelf steps] -> `eye_lash` -> `eye_tarsal`)
/// with exact physical shelf thickness `shelf_m` along `+Z` and radial clearance `gap_m` over eyeball `(cx, 0, 0)`.
#[allow(clippy::too_many_arguments)]
fn add_eyelid_patch(
    pos: &mut Vec<[f32; 3]>, idx: &mut Vec<u32>, cx: f32, r_eye: f32,
    gap_m: f32, extra_mid_gap_m: f32, shelf_m: f32, radial_subdiv: usize, dup_seam: bool,
) -> (Vec<usize>, Vec<usize>) {
    let cols = 10usize;
    let r_sub = radial_subdiv.max(1);
    let mut ring_rows: Vec<Vec<u32>> = Vec::new();
    let mut push_ring = |make_pt: &dyn Fn(usize) -> [f32; 3]| -> Vec<u32> {
        let mut row = Vec::with_capacity(cols);
        for k in 0..cols {
            let vi = pos.len() as u32;
            pos.push(make_pt(k));
            row.push(vi);
        }
        row
    };
    let ang_of = |k: usize| -0.65 + 1.30 * (k as f32 / (cols - 1) as f32);
    let lid_pt = |k: usize| -> [f32; 3] {
        let (sa, ca) = dmath::sin_cos(ang_of(k));
        let bump = if k == cols / 2 { extra_mid_gap_m } else { 0.0 };
        let r = r_eye + gap_m + bump;
        [cx + r * sa * 0.72, r * 0.42, r * ca * 0.90]
    };
    // Row 0: rear eye_socket ring behind eye_lid
    let r_sock = push_ring(&|k| { let p = lid_pt(k); [p[0], p[1] + 0.002, p[2] - 0.003] });
    // Row 1: inner lid border (shared with eye_socket); optionally duplicate vertices for UV-seam welding test!
    let r_lid_sock = push_ring(&lid_pt);
    let r_lid_up = if dup_seam { push_ring(&lid_pt) } else { r_lid_sock.clone() };
    ring_rows.push(r_lid_up);
    // Intermediate shelf rings (`r_sub` steps along `+Z` from `p_lid` to `p_lash`, normal faces `-Y`!)
    for s in 1..=r_sub {
        let f = s as f32 / r_sub as f32;
        ring_rows.push(push_ring(&|k| { let p = lid_pt(k); [p[0], p[1], p[2] + shelf_m * f] }));
    }
    // Anterior pretarsal rows (`r_sub` steps along `+Y` from `p_lash`, normal faces `+Z`!)
    for s in 1..=r_sub {
        let f = s as f32 / r_sub as f32;
        ring_rows.push(push_ring(&|k| { let p = lid_pt(k); [p[0], p[1] + 0.006 * f, p[2] + shelf_m] }));
    }
    let mut emit_strip = |a: &[u32], b: &[u32]| -> Vec<usize> {
        let mut tris = Vec::new();
        for k in 0..(cols - 1) {
            let t0 = idx.len() / 3;
            idx.extend_from_slice(&[a[k], a[k + 1], b[k + 1]]);
            let t1 = idx.len() / 3;
            idx.extend_from_slice(&[a[k], b[k + 1], b[k]]);
            tris.push(t0); tris.push(t1);
        }
        tris
    };
    let sock_tris = emit_strip(&r_sock, &r_lid_sock);
    let mut lid_tris = Vec::new();
    for w in ring_rows.windows(2) { lid_tris.extend(emit_strip(&w[0], &w[1])); }
    (lid_tris, sock_tris)
}

#[test]
fn arc_gap_profile_traces_independent_lr_eyes_without_nose_bridge_and_uses_prefix_alias() {
    let (mut pos, mut idx) = (Vec::new(), Vec::new());
    let mut eyes = add_sphere(&mut pos, &mut idx, [0.032, 0.0, 0.0], 0.012);
    eyes.extend(add_sphere(&mut pos, &mut idx, [-0.032, 0.0, 0.0], 0.012));
    // Left eye clean 0.45mm gap; right eye also clean 0.45mm gap; UV-seam duplicated border!
    let (mut lid_t, mut sock_t) = add_eyelid_patch(&mut pos, &mut idx, 0.032, 0.012, 0.00045, 0.0, 0.0021, 1, true);
    let (rl, rs) = add_eyelid_patch(&mut pos, &mut idx, -0.032, 0.012, 0.00045, 0.0, 0.0021, 1, true);
    lid_t.extend(rl); sock_t.extend(rs);

    let mut part_verts = BTreeMap::new();
    part_verts.insert("__specula_eyes+atlas".into(), eyes);
    let mut loop_tris = BTreeMap::new();
    loop_tris.insert("face.eyelid_upper".into(), lid_t);
    loop_tris.insert("face.eye_socket".into(), sock_t);
    let sub = SpecSubjectMesh { name: "lr_eyes".into(), positions: pos, indices: idx, part_verts, loop_tris, ..Default::default() };

    let doc = Json::obj([
        ("name", Json::from("eye_arc")),
        ("rules", Json::arr([Json::obj([
            ("id", Json::from("ARC_UP")), ("kind", Json::from("arc_gap_profile_mm")),
            ("a", Json::from("loop:face.eyelid_upper")), ("b", Json::from("part:__specula_eyes")),
            ("border_with", Json::from("loop:face.eye_socket")),
            ("samples", Json::from(32)), ("max_p95_mm", Json::from(0.85)), ("max_worst_mm", Json::from(1.35)),
        ])])),
    ]);
    let sheet = SpecSheetV1::from_json(&doc).expect("parse arc_gap_profile_mm");
    let rep = evaluate_spec_sheet(&sub, &sheet);
    assert!(rep.passed, "independent L/R clean eyes must pass without nose-bridge jump: {:?}", rep.failures);
    assert!(rep.results[0].detail.contains("2 arc(s)"), "expected 2 independent arcs: {}", rep.results[0].detail);
    assert!(rep.results[0].actual < 0.80, "actual={}", rep.results[0].actual);

    // Inject localized 2.2mm gap on ONLY the right eye while left eye stays clean -> must FAIL!
    let (mut pos2, mut idx2) = (Vec::new(), Vec::new());
    let mut eyes2 = add_sphere(&mut pos2, &mut idx2, [0.032, 0.0, 0.0], 0.012);
    eyes2.extend(add_sphere(&mut pos2, &mut idx2, [-0.032, 0.0, 0.0], 0.012));
    let (mut lt2, mut st2) = add_eyelid_patch(&mut pos2, &mut idx2, 0.032, 0.012, 0.00045, 0.0, 0.0021, 1, false);
    let (rl2, rs2) = add_eyelid_patch(&mut pos2, &mut idx2, -0.032, 0.012, 0.00045, 0.0022, 0.0021, 1, false);
    lt2.extend(rl2); st2.extend(rs2);
    let mut pv2 = BTreeMap::new(); pv2.insert("__specula_eyes+atlas".into(), eyes2);
    let mut lt_m = BTreeMap::new(); lt_m.insert("face.eyelid_upper".into(), lt2); lt_m.insert("face.eye_socket".into(), st2);
    let sub_bad = SpecSubjectMesh { name: "lr_bad".into(), positions: pos2, indices: idx2, part_verts: pv2, loop_tris: lt_m, ..Default::default() };
    let rep_bad = evaluate_spec_sheet(&sub_bad, &sheet);
    assert!(!rep_bad.passed && rep_bad.results[0].actual > 2.0, "right-eye gap must FAIL: {:?}", rep_bad.results[0]);
}

#[test]
fn margin_thickness_is_invariant_between_1x_and_4x_radial_subdivision() {
    let build = |shelf_m: f32, subdiv: usize| -> SpecSubjectMesh {
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        let (lt, st) = add_eyelid_patch(&mut pos, &mut idx, 0.032, 0.012, 0.0005, 0.0, shelf_m, subdiv, true);
        let mut loop_tris = BTreeMap::new();
        loop_tris.insert("face.eyelid_upper".into(), lt);
        loop_tris.insert("face.eye_socket".into(), st);
        SpecSubjectMesh { name: format!("lid_{subdiv}x"), positions: pos, indices: idx, loop_tris, ..Default::default() }
    };
    let doc = Json::obj([
        ("name", Json::from("lid_thick")),
        ("rules", Json::arr([Json::obj([
            ("id", Json::from("THICK")), ("kind", Json::from("margin_thickness_mm")),
            ("a", Json::from("loop:face.eyelid_upper")), ("border_with", Json::from("face.eye_socket")),
            ("min_mm", Json::from(1.6)), ("max_mm", Json::from(2.8)),
        ])])),
    ]);
    let sheet = SpecSheetV1::from_json(&doc).expect("parse margin_thickness_mm");

    let rep_1x = evaluate_spec_sheet(&build(0.0021, 1), &sheet);
    let rep_4x = evaluate_spec_sheet(&build(0.0021, 4), &sheet);
    assert!(rep_1x.passed && rep_4x.passed, "1x={:?} 4x={:?}", rep_1x.failures, rep_4x.failures);
    assert!((rep_1x.results[0].actual - 2.10).abs() < 0.05, "1x actual={}", rep_1x.results[0].actual);
    assert!((rep_1x.results[0].actual - rep_4x.results[0].actual).abs() < 0.02, "1x={} vs 4x={}", rep_1x.results[0].actual, rep_4x.results[0].actual);

    // Thin 0.95mm dcee65db-like shelf must FAIL `[1.6, 2.8]` at both 1x and 4x!
    let rep_thin = evaluate_spec_sheet(&build(0.00095, 4), &sheet);
    assert!(!rep_thin.passed && (rep_thin.results[0].actual - 0.95).abs() < 0.05, "thin={:?}", rep_thin.results[0]);
}

#[test]
fn signed_axis_delta_and_span_ratio_evaluate_orbital_depth_and_vehicle_ratios() {
    let mut landmarks = BTreeMap::new();
    landmarks.insert("brow_ridge".into(), [0.032, 0.020, 0.0115]);
    landmarks.insert("eye_pupil".into(), [0.032, 0.000, 0.0000]);
    landmarks.insert("shallow_brow".into(), [0.032, 0.020, 0.0037]);
    let positions = vec![
        [0.0, 0.0, 0.0], [0.0, 0.25, 0.0], // wheel Y-span = 0.25m
        [0.0, 0.0, 0.0], [0.0, 0.0, 1.00], // wheelbase Z-span = 1.00m
    ];
    let mut part_verts = BTreeMap::new();
    part_verts.insert("wheel".into(), vec![0, 1]);
    part_verts.insert("chassis".into(), vec![2, 3]);
    let sub = SpecSubjectMesh { name: "multi".into(), positions, landmarks, part_verts, ..Default::default() };

    let doc = Json::obj([
        ("name", Json::from("delta_ratio")),
        ("rules", Json::arr([
            Json::obj([
                ("id", Json::from("ORB_OK")), ("kind", Json::from("signed_axis_delta_mm")),
                ("a", Json::from("landmark:brow_ridge")), ("b", Json::from("landmark:eye_pupil")),
                ("axis", Json::from("z")), ("min_mm", Json::from(9.0)), ("max_mm", Json::from(24.0)),
            ]),
            Json::obj([
                ("id", Json::from("ORB_BAD")), ("kind", Json::from("signed_axis_delta_mm")),
                ("a", Json::from("landmark:shallow_brow")), ("b", Json::from("landmark:eye_pupil")),
                ("axis", Json::from("z")), ("min_mm", Json::from(9.0)), ("max_mm", Json::from(24.0)),
            ]),
            Json::obj([
                ("id", Json::from("WHL")), ("kind", Json::from("span_ratio")),
                ("num", Json::from("part:wheel")), ("num_axis", Json::from("y")),
                ("den", Json::from("part:chassis")), ("den_axis", Json::from("z")),
                ("min_ratio", Json::from(0.20)), ("max_ratio", Json::from(0.30)),
            ]),
        ])),
    ]);
    let sheet = SpecSheetV1::from_json(&doc).expect("parse delta+ratio");
    let rep = evaluate_spec_sheet(&sub, &sheet);
    assert!(rep.results[0].passed && (rep.results[0].actual - 11.5).abs() < 0.05);
    assert!(!rep.results[1].passed && (rep.results[1].actual - 3.7).abs() < 0.05);
    assert!(rep.results[2].passed && (rep.results[2].actual - 0.25).abs() < 0.005);
}

struct SynthHand {
    pos: Vec<[f32; 3]>, idx: Vec<u32>, sj: Vec<[u16; 4]>, sw: Vec<[f32; 4]>,
    names: Vec<String>, heads: Vec<[f32; 3]>, tails: Vec<[f32; 3]>,
}

/// Builds a skinned 5-digit hand (side `"l"` or `"r"`), optionally curled, rotated in 3D, or defective.
#[allow(clippy::too_many_arguments)]
fn build_synth_hand(
    side: &str, palm_len: f32, palm_w: f32, palm_t: f32, middle_len: f32,
    curl_deg: f32, web_gap_m: f32, cmc_outside_m: f32, rot_euler_deg: [f32; 3], zero_tails: bool,
) -> SynthHand {
    let sx = if side == "r" { -1.0f32 } else { 1.0f32 };
    let (mut pos, mut idx, mut sj, mut sw) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut names, mut heads, mut tails) = (Vec::new(), Vec::new(), Vec::new());
    let mut add_bone = |n: String, h: [f32; 3], t: [f32; 3]| -> u16 {
        let id = names.len() as u16;
        names.push(n); heads.push(h); tails.push(if zero_tails { h } else { t }); id
    };
    // Hand local: X_radial = +sx*X, Y_distal = +Y, Z_dorsal = +Z (note cross(X_rad, Y_dist) = +sx*Z!).
    //Wait: for left (sx=+1), cross(+X, +Y) = +Z; for right (sx=-1), cross(+Y, -X) = +Z -> Z_dorsal = +Z for BOTH!
    let hand_id = add_bone(format!("hand_{side}"), [0.0, 0.0, 0.0], [0.0, palm_len, 0.0]);
    // Palm box skinned 100% to hand_id (including central dorsal/palmar grid vertices)
    let (hw, ht) = (palm_w * 0.5, palm_t * 0.5);
    for yi in 0..=4 {
        let y = palm_len * (0.20 + 0.72 * yi as f32 / 4.0);
        for &(x, z) in &[(-hw, -ht), (0.0, -ht), (hw, -ht), (hw, ht), (0.0, ht), (-hw, ht)] {
            pos.push([sx * x, y, z]); sj.push([hand_id, 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]);
        }
    }
    // Helper: add a tapered 10-sided segmented digit tube along 3 phalanges with optional curl around -sx*X (toward -Z palmar)
    let mut add_digit = |dname: &str, base: [f32; 3], segs: [f32; 3], r0: f32, r1: f32, d_curl: f32, is_thumb: bool| {
        let mut p = base;
        let mut pitch = 0.0f32;
        let mut bs = [0u16; 3];
        let mut pts = [base; 4];
        for s in 0..3 {
            if s > 0 { pitch += d_curl.to_radians(); }
            let (sp, cp) = dmath::sin_cos(pitch);
            let dir = if is_thumb && s == 0 { math3::normalize([sx * 0.55, 0.80, -0.22]) } else { [0.0, cp, -sp] };
            let nxt = math3::add(p, math3::scale(dir, segs[s]));
            bs[s] = add_bone(format!("{dname}_{}_{side}", s + 1), p, nxt);
            pts[s] = p; pts[s + 1] = nxt; p = nxt;
        }
        let sub_r = 4usize; let nseg = 10usize;
        let vbase = pos.len();
        let total = segs[0] + segs[1] + segs[2];
        let mut ring_cnt = 0usize;
        for seg_i in 0..3 {
            let ax = math3::normalize(math3::sub(pts[seg_i + 1], pts[seg_i]));
            let u_v = if is_thumb && seg_i == 0 {
                math3::normalize(math3::cross(ax, [0.0, 0.0, 1.0]))
            } else { [1.0, 0.0, 0.0] };
            let v_v = math3::normalize(math3::cross(ax, u_v));
            let s_start = if seg_i == 0 { 0 } else { 1 };
            let seg_base: f32 = segs[..seg_i].iter().sum();
            for s in s_start..=sub_r {
                let st = s as f32 / sub_r as f32;
                let u = ((seg_base + segs[seg_i] * st) / total.max(1e-5)).clamp(0.0, 1.0);
                let ctr = math3::lerp(pts[seg_i], pts[seg_i + 1], st);
                let r = r0 + (r1 - r0) * u;
                for si in 0..nseg {
                    let (sn, cs) = dmath::sin_cos((si as f32 / nseg as f32) * 2.0 * PI);
                    pos.push(math3::add(ctr, math3::add(math3::scale(u_v, r * cs), math3::scale(v_v, r * sn))));
                    sj.push([bs[seg_i], 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]);
                }
                ring_cnt += 1;
            }
        }
        for ri in 0..(ring_cnt - 1) {
            for si in 0..nseg {
                let a = (vbase + ri * nseg + si) as u32;
                let b = (vbase + ri * nseg + (si + 1) % nseg) as u32;
                let c = (vbase + (ri + 1) * nseg + (si + 1) % nseg) as u32;
                let d = (vbase + (ri + 1) * nseg + si) as u32;
                idx.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
    };
    let r_f0 = 0.0085f32;
    let pitch_x = (2.0 * r_f0 + web_gap_m).max(0.015);
    add_digit("thumb", [sx * (hw * 0.55 + cmc_outside_m), palm_len * 0.22, -0.004], [0.042, 0.032, 0.022], 0.0125, 0.0070, curl_deg * 0.45, true);
    add_digit("index", [sx * (1.5 * pitch_x), palm_len, 0.0], [middle_len * 0.45, middle_len * 0.27, middle_len * 0.20], r_f0, 0.0063, curl_deg, false);
    add_digit("middle", [sx * (0.5 * pitch_x), palm_len, 0.0], [middle_len * 0.49, middle_len * 0.30, middle_len * 0.21], r_f0, 0.0063, curl_deg, false);
    add_digit("ring", [sx * (-0.5 * pitch_x), palm_len, 0.0], [middle_len * 0.47, middle_len * 0.28, middle_len * 0.20], r_f0, 0.0063, curl_deg, false);
    add_digit("pinky", [sx * (-1.5 * pitch_x), palm_len, 0.0], [middle_len * 0.38, middle_len * 0.22, middle_len * 0.16], r_f0 * 0.88, 0.0052, curl_deg, false);

    // Apply arbitrary 3D Euler rotation + translation to prove pose invariance!
    let (sx_r, cx_r) = dmath::sin_cos(rot_euler_deg[0].to_radians());
    let (sy_r, cy_r) = dmath::sin_cos(rot_euler_deg[1].to_radians());
    let (sz_r, cz_r) = dmath::sin_cos(rot_euler_deg[2].to_radians());
    let xform = |p: [f32; 3]| -> [f32; 3] {
        let p1 = [p[0], p[1] * cx_r - p[2] * sx_r, p[1] * sx_r + p[2] * cx_r];
        let p2 = [p1[0] * cy_r + p1[2] * sy_r, p1[1], -p1[0] * sy_r + p1[2] * cy_r];
        [p2[0] * cz_r - p2[1] * sz_r + 0.35, p2[0] * sz_r + p2[1] * cz_r + 1.10, p2[2] - 0.20]
    };
    for p in &mut pos { *p = xform(*p); }
    for h in &mut heads { *h = xform(*h); }
    for t in &mut tails { *t = xform(*t); }
    SynthHand { pos, idx, sj, sw, names, heads, tails }
}

#[test]
fn hand_proportions_is_curl_rotation_and_lr_mirror_invariant_with_tip_fallback_and_defect_gates() {
    let run = |h: &SynthHand, side: &str, gripped: bool| {
        audit_hand_proportions(
            &HandProportionsInput {
                label: "hero", positions: &h.pos, indices: &h.idx, skin_joints: &h.sj,
                skin_weights: &h.sw, bone_names: &h.names, bone_heads: &h.heads, bone_tails: &h.tails,
            },
            &HandProportionsConfig { side: side.into(), is_gripped: gripped, ..Default::default() },
        )
    };
    let h_l_rest = build_synth_hand("l", 0.106, 0.088, 0.030, 0.090, 0.0, 0.0028, 0.0, [0.0, 0.0, 0.0], false);
    let h_l_pose = build_synth_hand("l", 0.106, 0.088, 0.030, 0.090, 52.0, 0.0028, 0.0, [37.0, -64.0, 29.0], false);
    let h_r_pose = build_synth_hand("r", 0.106, 0.088, 0.030, 0.090, 48.0, 0.0028, 0.0, [-42.0, 51.0, -33.0], false);
    let r_l0 = run(&h_l_rest, "l", false);
    let r_l1 = run(&h_l_pose, "l", false);
    let r_r1 = run(&h_r_pose, "r", false);
    assert!(r_l0.passed && r_l1.passed && r_r1.passed, "L0={:?} L1={:?} R1={:?}", r_l0.failures, r_l1.failures, r_r1.failures);
    assert!((r_l0.palm_len_mm - r_l1.palm_len_mm).abs() < 0.05);
    assert!((r_l0.palm_thick_to_width - r_l1.palm_thick_to_width).abs() < 0.005);
    assert!((r_l0.palm_thick_to_width - r_r1.palm_thick_to_width).abs() < 0.005);
    for k in 0..5 {
        assert!((r_l0.digits[k].length_mm - r_l1.digits[k].length_mm).abs() < 0.1, "digit {k} curl drift");
        assert!((r_l0.digits[k].length_mm - r_r1.digits[k].length_mm).abs() < 0.1, "digit {k} L/R drift");
    }
    assert!(r_l1.digits[2].curl_deg > 80.0 && r_l0.to_json().get("passed").and_then(Json::as_bool) == Some(true));

    // Distal skinned vertex projection fallback when `tail == head`
    let h_notail = build_synth_hand("l", 0.106, 0.088, 0.030, 0.090, 30.0, 0.0028, 0.0, [15.0, 20.0, -10.0], true);
    let r_nt = run(&h_notail, "l", false);
    assert!(r_nt.passed && r_nt.digits.iter().all(|d| d.used_skinned_tip_fallback));
    assert!((r_nt.digits[2].length_mm - r_l0.digits[2].length_mm).abs() < 1.0);

    // Fat palm + stubby fingers + protruding club thumb CMC must FAIL
    let h_bad = build_synth_hand("l", 0.116, 0.088, 0.046, 0.078, 0.0, 0.0028, 0.030, [0.0, 0.0, 0.0], false);
    let r_bad = run(&h_bad, "l", false);
    assert!(!r_bad.passed && r_bad.palm_thick_to_width > 0.45 && r_bad.middle_to_palm_ratio < 0.72 && r_bad.cmc_outside_palm_mm > 5.0);

    // Narrow web gap (< 1.2mm): FAILS on rest/open hand, info-only (PASSES) on gripped hand!
    let h_tight = build_synth_hand("l", 0.106, 0.088, 0.030, 0.090, 0.0, 0.0004, 0.0, [0.0, 0.0, 0.0], false);
    assert!(!run(&h_tight, "l", false).passed, "fused rest web gap must FAIL");
    assert!(run(&h_tight, "l", true).passed, "gripped web gap must be info-only");
}
