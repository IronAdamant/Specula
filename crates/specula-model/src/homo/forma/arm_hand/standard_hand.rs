//! Standard-tier (`!hero_detail`) 10-vertex sculpted palm, collinear volar-opposed 4-sided thumb,
//! and 4 flexion-cascaded 4-sided finger tubes.

use super::arm_segments::{ArmWristOut, ARM_SEAM_K, ARM_U0, ARM_U1};
use super::digit_extrusion::extrude_quad_tube;
use super::super::*;

/// Emits the standard-tier 10-vertex sculpted palm and 5 articulated 4-sided digits onto `mesh`,
/// preserving the exact `HALF_BODY_OWN_QUADS` crowd/game-ready cage budget.
pub(super) fn build_standard_hand(
    mesh: &mut BodyQuadMesh,
    arm: &ArmWristOut,
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    palm_hw_raw: f64,
    subdiv: u32,
    skin_c: Rgba,
) {
    let prev = arm.wrist_ring;
    let v_prev = arm.v_prev;
    let cc_arm = arm.cc_arm;
    let (h_ax, h_fwd, h_out) = (arm.h_ax, arm.h_fwd, arm.h_out);
    let hw = &[(BONE_HAND_L, 1.0)];
    let l_palm = arm.loops.palm;
    let l_thenar_web = arm.loops.thenar_web;

    let lay = HandDigitLayout::of(hand, palm_hw_raw, cc_arm);
    let std_palm = lay.standard_palm();
    let palm_hw = palm_hw_raw * cc_arm;
    let palm_thick = (palm_hw * 0.38).max(palm_hw * 0.24);
    let knuckle_len = hand.knuckle.max(norm(sub(sk.knuckle, sk.wrist)));
    const PALM_IDX: [usize; 5] = [9, 0, 1, 2, 3];
    const DORS_IDX: [usize; 5] = [8, 7, 6, 5, 4];
    let palm_u = |k: usize| ARM_U0 + (ARM_U1 - ARM_U0) * (((k + 10 - ARM_SEAM_K) % 10) as f64 / 10.0);
    let l_thumb_mcp = mesh.intern_loop("hand.thumb_mcp");
    let l_thumb_ip = mesh.intern_loop("hand.thumb_ip");
    let l_thumb_dist = mesh.intern_loop("hand.thumb_dist");
    let l_nails = mesh.intern_loop("hand.nails");
    let finger_loops = [
        (mesh.intern_loop("hand.index_pip"), mesh.intern_loop("hand.index_dip")),
        (mesh.intern_loop("hand.middle_pip"), mesh.intern_loop("hand.middle_dip")),
        (mesh.intern_loop("hand.ring_pip"), mesh.intern_loop("hand.ring_dip")),
        (mesh.intern_loop("hand.little_pip"), mesh.intern_loop("hand.little_dip")),
    ];

    let p_mid = {
        let mut r = [0usize; 10];
        let v_mid = 0.076;
        let along_mid = knuckle_len * 0.48;
        let hw_mid = palm_hw * 0.96;
        let ht_mid = palm_thick * 1.02;
        for i in 0..5 {
            let u = 1.0 - 2.0 * (i as f64 / 4.0);
            let base = add(sk.wrist, scale(h_ax, along_mid));
            let dome = 1.0 - 0.14 * u * u;
            let arch_dor = 0.22 * ht_mid * (1.0 - u * u);
            let pal_bulge = match i {
                0 => 0.48 * ht_mid,
                1 => 0.36 * ht_mid,
                2 => -0.14 * ht_mid,
                3 => 0.12 * ht_mid,
                _ => 0.24 * ht_mid,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, -(ht_mid * dome + pal_bulge) + 0.34 * ht_mid)));
            let p_dor = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, ht_mid * dome + arch_dor + 0.34 * ht_mid)));
            let mid_d = i as u8;
            r[PALM_IDX[i]] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, hw, [palm_u(PALM_IDX[i]), v_mid]), VertexTopoTag::digit_ring(1, mid_d, 1.0, 0.05, 1.0));
            r[DORS_IDX[i]] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, hw, [palm_u(DORS_IDX[i]), v_mid]), VertexTopoTag::digit_ring(1, mid_d, 1.0, 0.05, -1.0));
        }
        r
    };
    let p_knuck = {
        let mut r = [0usize; 10];
        let v_kn = 0.052;
        let ht_kn = palm_thick * 0.66;
        for i in 0..5 {
            let u = std_palm.u_col_5[i];
            let base_p = add(sk.wrist, scale(h_ax, std_palm.along_pal_5[i]));
            let base_d = add(sk.wrist, scale(h_ax, std_palm.along_dor_5[i]));
            let dome = 1.0 - 0.16 * u * u;
            let arch_dor = 0.20 * ht_kn * (1.0 - u * u);
            let pal_pad = 0.06 * ht_kn * (1.0 - 0.5 * u * u);
            let p_pal = add(base_p, add(scale(h_fwd, lay.palm_hw_kn * u), scale(h_out, -(ht_kn * dome + pal_pad) + 0.24 * ht_kn)));
            let p_dor = add(base_d, add(scale(h_fwd, lay.palm_hw_kn * u), scale(h_out, ht_kn * dome + arch_dor + 0.24 * ht_kn)));
            let kn_d = [1u8, 1, 2, 3, 4][i];
            r[PALM_IDX[i]] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, hw, [palm_u(PALM_IDX[i]), v_kn]), VertexTopoTag::digit_ring(1, kn_d, 1.0, 0.15, 1.0));
            r[DORS_IDX[i]] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, hw, [palm_u(DORS_IDX[i]), v_kn]), VertexTopoTag::digit_ring(1, kn_d, 1.0, 0.15, -1.0));
        }
        r
    };
    for k in 0..10 {
        let kn = (k + 1) % 10;
        if k == 8 {
            continue;
        }
        let idx0 = (k + 10 - ARM_SEAM_K) % 10;
        let ua = ARM_U0 + (ARM_U1 - ARM_U0) * (idx0 as f64 / 10.0);
        let ub = ARM_U0 + (ARM_U1 - ARM_U0) * ((idx0 + 1) as f64 / 10.0);
        let lp = if k == 9 || k == 7 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([prev[k], prev[kn], p_mid[kn], p_mid[k]], [[ua, v_prev], [ub, v_prev], [ub, 0.076], [ua, 0.076]], lp);
    }
    push_limb_strip(mesh, p_mid, p_knuck, ARM_SEAM_K, ARM_U0, ARM_U1, 0.076, 0.052, l_palm);

    {
        let thumb_q = [prev[8], prev[9], p_mid[9], p_mid[8]];
        let thumb_q_ctr = scale(
            add(
                add(mesh.verts[thumb_q[0]].pos, mesh.verts[thumb_q[1]].pos),
                add(mesh.verts[thumb_q[2]].pos, mesh.verts[thumb_q[3]].pos),
            ),
            0.25,
        );
        let th = &hand.thumb;
        let (sa, ca) = dmath::sin_cos_deg(th.turn.clamp(REST_THUMB_RADIAL_TURN_MIN_DEG, REST_THUMB_RADIAL_TURN_MAX_DEG));
        let in_plane = unit(add(scale(h_ax, ca), scale(h_fwd, sa)));
        let (sv, cv) = dmath::sin_cos_deg(manus::REST_THUMB_VOLAR_TILT_DEG);
        let t_dir0 = unit(add(scale(in_plane, cv), scale(h_out, -sv)));
        let neg_out = scale(h_out, -1.0);
        let b_palm = unit(sub(neg_out, scale(t_dir0, dot(neg_out, t_dir0))));
        let b_dist = unit(cross(t_dir0, b_palm));
        let (sp, cp) = dmath::sin_cos_deg(manus::REST_THUMB_PRONATION_DEG);
        let t_u0 = unit(add(scale(b_palm, cp), scale(b_dist, sp)));
        let t_v0 = unit(add(scale(b_dist, cp), scale(b_palm, -sp)));
        let (sc, cc) = dmath::sin_cos_deg(4.0);
        let t_dir_dist = unit(add(scale(t_dir0, cc), scale(t_u0, sc)));
        let t_u_dist = unit(sub(t_u0, scale(t_dir_dist, dot(t_u0, t_dir_dist))));
        let t_v_dist = unit(cross(t_dir_dist, t_u_dist));
        let s0 = th.segments[0];
        let s1 = th.segments[1];
        let s2 = th.segments[2];
        let l_sum = (s0 + s1 + s2).max(1e-4);
        let t_len = th.link.clamp(0.60 * knuckle_len, 1.65 * knuckle_len);
        let l_scale = t_len / l_sum;
        let (l_mc, l_px, l_ds) = (s0 * l_scale, s1 * l_scale, s2 * l_scale);
        let p_mcp = add(thumb_q_ctr, scale(t_dir0, l_mc * 1.16));
        let p_r0 = lerp3(thumb_q_ctr, p_mcp, 0.50);
        let p_ip = add(p_mcp, scale(t_dir0, l_px));
        let p_tip = add(p_ip, scale(t_dir_dist, l_ds));
        let cc4 = if subdiv > 0 { 1.14 } else { 1.0 };
        let tr = (th.breadth * 0.50 * cc4).clamp(0.14 * palm_hw, 0.38 * palm_hw);
        let td = (th.depth * 0.50 * cc4).clamp(0.12 * palm_hw, 0.36 * palm_hw);
        let rings = [
            (p_r0, t_u0, t_v0, td * 1.12, tr * 1.16),
            (p_mcp, t_u0, t_v0, td * 0.98, tr * 1.00),
            (p_ip, t_u0, t_v0, td * 0.88, tr * 0.90),
            (p_tip, t_u_dist, t_v_dist, td * 0.46, tr * 0.48),
        ];
        const STD_THUMB_S: [f32; 5] = [0.25, 0.55, 1.00, 2.00, 2.90];
        const STD_THUMB_A: [f32; 5] = [0.30, 0.65, 0.94, 1.00, 1.00];
        extrude_quad_tube(
            mesh,
            thumb_q,
            &rings,
            skin_c,
            hw,
            [ARM_U0, ARM_U0 + 0.042],
            [0.050, 0.020],
            Some((0, &STD_THUMB_S, &STD_THUMB_A)),
            |step| match step {
                0 => l_thenar_web,
                1 => l_thumb_mcp,
                2 => l_thumb_ip,
                3 => l_thumb_dist,
                _ => l_nails,
            },
        );
    }

    let finger_quads: [[usize; 4]; 4] = [
        [p_knuck[9], p_knuck[0], p_knuck[7], p_knuck[8]],
        [p_knuck[0], p_knuck[1], p_knuck[6], p_knuck[7]],
        [p_knuck[1], p_knuck[2], p_knuck[5], p_knuck[6]],
        [p_knuck[2], p_knuck[3], p_knuck[4], p_knuck[5]],
    ];
    const STD_FINGER_S: [f32; 6] = [0.16, 0.42, 1.00, 2.00, 2.78, 3.00];
    const STD_FINGER_A: [f32; 6] = [0.52, 0.92, 1.00, 1.00, 1.00, 1.00];
    for (fi, &fq) in finger_quads.iter().enumerate() {
        let fg = &hand.fingers[fi];
        let (st, ct) = dmath::sin_cos_deg(lay.finger_turns[fi]);
        let f_plane = unit(add(scale(h_ax, ct), scale(h_fwd, st)));
        let f_u = unit(cross(h_out, f_plane));
        let flex_dir = |flex_deg: f64| -> (D3, D3) {
            let (sf, cf) = dmath::sin_cos_deg(flex_deg);
            let dir = unit(add(scale(f_plane, cf), scale(h_out, -sf)));
            let v_n = unit(cross(dir, f_u));
            (dir, v_n)
        };
        let ang_total = manus::REST_FINGER_CASCADE_DEG[fi];
        let (d0, v0) = flex_dir(ang_total * 0.18);
        let (d1, v1) = flex_dir(ang_total * 0.55);
        let (d2, v2) = flex_dir(ang_total);
        let q_raw = scale(add(add(mesh.verts[fq[0]].pos, mesh.verts[fq[1]].pos), add(mesh.verts[fq[2]].pos, mesh.verts[fq[3]].pos)), 0.25);
        let d_ax = lay.f_mcp[fi] - dot(sub(q_raw, sk.wrist), h_ax);
        let d_fwd = lay.palm_hw_kn * std_palm.finger_mcp_u[fi] - dot(sub(q_raw, sk.wrist), h_fwd);
        let q_mid = add(q_raw, add(scale(h_ax, d_ax), scale(h_fwd, d_fwd)));
        let [l0, l1, l2] = lay.finger_segs[fi];
        let p_mid0 = add(q_mid, scale(d0, l0 * 0.42));
        let p_pip = add(q_mid, scale(d0, l0));
        let p_dip = add(p_pip, scale(d1, l1));
        let p_pre_tip = add(p_dip, scale(d2, l2 * 0.78));
        let p_tip = add(p_dip, scale(d2, l2));
        let cc4 = if subdiv > 0 { 1.14 } else { 1.0 };
        // The four bays are unequal. Even the widest ring of the control cage
        // must fit halfway to the next joint before the fingers fan apart.
        let widest_ring = 1.02;
        let half_pitch = std_palm.half_pitch(fi) * lay.palm_hw_kn;
        let rw0 = (fg.breadths[0] * 0.46 * cc4).min(palm_hw * 0.222).min(half_pitch / widest_ring);
        let rd0 = (fg.depths[0] * 0.49 * cc4).min(palm_thick * 0.92);
        let rw1 = (fg.breadths[1] * 0.46 * cc4).min(rw0 * 0.92);
        let rd1 = (fg.depths[1] * 0.47 * cc4).min(rd0 * 0.90);
        let rings = [
            (p_mid0, f_u, v0, rw0 * widest_ring, rd0 * widest_ring),
            (p_pip, f_u, v0, rw0 * 0.96, rd0 * 0.96),
            (p_dip, f_u, v1, rw1 * 0.92, rd1 * 0.90),
            (p_pre_tip, f_u, v2, rw1 * 0.78, rd1 * 0.76),
            (p_tip, f_u, v2, rw1 * 0.44, rd1 * 0.44),
        ];
        let fu0 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * (fi as f64 / 4.0);
        let fu1 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * ((fi + 1) as f64 / 4.0);
        let (l_pip, l_dip) = finger_loops[fi];
        extrude_quad_tube(
            mesh,
            fq,
            &rings,
            skin_c,
            hw,
            [fu0, fu1],
            [0.050, 0.020],
            Some(((fi + 1) as u8, &STD_FINGER_S, &STD_FINGER_A)),
            |step| match step {
                0 => l_palm,
                1 | 2 => l_pip,
                3 | 4 => l_dip,
                _ => l_nails,
            },
        );
    }
}
