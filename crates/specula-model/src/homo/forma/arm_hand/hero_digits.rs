//! Hero-tier (`hero_detail`) volar-opposed & pronated 8-sided 10-ring thumb, 4 direct 8-to-8
//! pole-free 11-ring fingers, and embedded 3D curved translucent keratin fingernails.

use super::arm_segments::{ArmWristOut, ARM_U0, ARM_U1};
use super::digit_extrusion::{emit_nail_plate, extrude_octa_digit_direct, OctaRing};
use super::wrist_palm::HeroPalmSockets;
use super::super::*;

/// Extrudes the 8-sided hero thumb and 4 8-sided hero fingers out of `palm` onto `mesh`,
/// and emits 5 watertight `TAG_NAIL` fingernail plates onto `nails`.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_hero_thumb_and_fingers(
    mesh: &mut BodyQuadMesh,
    nails: &mut BodyQuadMesh,
    arm: &ArmWristOut,
    palm: &HeroPalmSockets,
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    subdiv: u32,
    skin_c: Rgba,
) {
    let (h_ax, h_fwd, h_out) = (arm.h_ax, arm.h_fwd, arm.h_out);
    let hw = &[(BONE_HAND_L, 1.0)];
    let l_palm = arm.loops.palm;
    let l_thenar_web = arm.loops.thenar_web;
    let l_thumb_mcp = arm.loops.thumb_mcp;
    let l_thumb_ip = arm.loops.thumb_ip;
    let l_thumb_dist = arm.loops.thumb_dist;
    let finger_loops = arm.loops.finger_loops;
    let l_fingertip = arm.loops.fingertip;

    let lay = &palm.lay;
    let palm_hw = palm.palm_hw;
    let palm_thick = palm.palm_thick;
    let knuckle_len = palm.knuckle_len;

    let cc_kn = if subdiv > 0 { 1.095 } else { 1.015 };
    let cc_sh = 0.935;
    let nail_scale = (hand.breadth / 0.0884).clamp(0.70, 1.30);
    let nail_color: Rgba = [
        (skin_c[0] * 1.03).clamp(0.0, 1.0),
        (skin_c[1] * 0.94).clamp(0.0, 1.0),
        (skin_c[2] * 0.93).clamp(0.0, 1.0),
        1.0,
    ];

    // --- True Volar-Opposed & Pronated 8-Sided Rest-Thumb on 2-Row Oblique `thumb_base_8` ---
    {
        let thumb_base_8 = palm.thumb_base_8;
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
        let (smc, cmc_c) = dmath::sin_cos_deg(-1.5);
        let t_dir_mc = unit(add(scale(t_dir0, cmc_c), scale(t_u0, smc)));
        let t_u_mc = unit(sub(t_u0, scale(t_dir_mc, dot(t_u0, t_dir_mc))));
        let t_v_mc = unit(cross(t_dir_mc, t_u_mc));
        let t_dor_mc = scale(t_u_mc, -1.0);

        let (spx, cpx) = dmath::sin_cos_deg(3.2);
        let t_dir_px = unit(add(scale(t_dir0, cpx), scale(t_u0, spx)));
        let t_u_px = unit(sub(t_u0, scale(t_dir_px, dot(t_u0, t_dir_px))));
        let t_v_px = unit(cross(t_dir_px, t_u_px));
        let t_dor_px = scale(t_u_px, -1.0);

        let (sc, cc) = dmath::sin_cos_deg(6.0);
        let t_dir_dist = unit(add(scale(t_dir0, cc), scale(t_u0, sc)));
        let t_u_dist = unit(sub(t_u0, scale(t_dir_dist, dot(t_u0, t_dir_dist))));
        let t_v_dist = unit(cross(t_dir_dist, t_u_dist));
        let t_dor_dist = scale(t_u_dist, -1.0);

        let t_base = add(
            sk.wrist,
            add(
                scale(h_ax, knuckle_len * 0.16),
                add(scale(h_fwd, palm_hw * 0.58), scale(h_out, -palm_thick * 0.16)),
            ),
        );
        let mut cmc_ctr = [0.0; 3];
        for &vid in &thumb_base_8 {
            cmc_ctr = add(cmc_ctr, mesh.verts[vid].pos);
        }
        cmc_ctr = scale(cmc_ctr, 0.125);
        let [l_mc, l_px, l_ds] = lay.thumb_segs;
        let tr = th.breadth * 0.495;
        let td = th.depth * 0.495;
        let p_mcp = add(t_base, scale(t_dir_mc, l_mc));
        let _ = cmc_ctr;
        let p_cmc_c = add(add(t_base, scale(t_dir_mc, l_mc * 0.66)), scale(h_out, 0.42 * td));
        let p_r0 = add(t_base, scale(t_dir_mc, l_mc * 0.78));
        let p_mc_mid = add(t_base, scale(t_dir_mc, l_mc * 0.90));
        let p_px_mid = add(p_mcp, scale(t_dir_px, l_px * 0.46));
        let p_ip_cr = add(p_mcp, scale(t_dir_px, l_px * 0.75));
        let p_ip = add(p_mcp, scale(t_dir_px, l_px));
        let p_ip_d = add(p_ip, scale(t_dir_dist, l_ds * 0.18));
        let p_nf = add(p_ip, scale(t_dir_dist, l_ds * 0.44));
        let p_pad = add(add(p_ip, scale(t_dir_dist, l_ds * 0.78)), scale(t_u_dist, td * 0.03));
        let rings = [
            OctaRing::new(p_cmc_c, t_v_mc, t_dor_mc, tr * 1.05, td * 1.14, manus::DigitRingKind::WebCollar),
            OctaRing::new(p_r0, t_v_mc, t_dor_mc, tr * 1.02, td * 1.10, manus::DigitRingKind::WebCollar),
            OctaRing::new(p_mc_mid, t_v_mc, t_dor_mc, tr * 1.00, td * 1.05, manus::DigitRingKind::Shaft),
            OctaRing::new(p_mcp, t_v_px, t_dor_px, tr * 0.99, td * 0.99, manus::DigitRingKind::Knuckle),
            OctaRing::new(p_px_mid, t_v_px, t_dor_px, tr * 0.965, td * 0.96, manus::DigitRingKind::Shaft),
            OctaRing::new(p_ip_cr, t_v_px, t_dor_px, tr * 0.975, td * 0.95, manus::DigitRingKind::JointCrease),
            OctaRing::new(p_ip, t_v_px, t_dor_px, tr * (cc_kn * 0.950), td * 0.96, manus::DigitRingKind::Knuckle),
            OctaRing::new(p_ip_d, t_v_dist, t_dor_dist, tr * 0.920, td * 0.91, manus::DigitRingKind::JointCrease),
            OctaRing::new(p_nf, t_v_dist, t_dor_dist, tr * 0.845, td * 0.855, manus::DigitRingKind::NailFold),
            OctaRing::tip(p_pad, t_v_dist, t_dor_dist, tr * 0.750, td * 0.760, t_dir_dist, l_ds * 0.24),
        ];
        let [pk0, pk26, pk27] = palm.p_knuck_thumb_corners;
        mesh.vert_topo[pk0] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.25, 0.8);
        mesh.vert_topo[pk26] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.25, -0.8);
        mesh.vert_topo[pk27] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.25, 0.0);
        const HERO_THUMB_S: [f32; 10] = [0.66, 0.78, 0.90, 1.00, 1.46, 1.75, 2.00, 2.18, 2.44, 2.82];
        const HERO_THUMB_A: [f32; 10] = [1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00];
        extrude_octa_digit_direct(
            mesh,
            thumb_base_8,
            t_dir_mc,
            &rings,
            skin_c,
            hw,
            [ARM_U0, ARM_U0 + 0.042],
            [0.050, 0.020],
            0,
            &HERO_THUMB_S,
            &HERO_THUMB_A,
            |step| {
                if step == 0 {
                    l_thenar_web
                } else if step <= 3 {
                    l_thumb_mcp
                } else if step <= 6 {
                    l_thumb_ip
                } else {
                    l_thumb_dist
                }
            },
        );
        emit_nail_plate(
            nails,
            p_ip,
            t_dir_dist,
            t_v_dist,
            t_dor_dist,
            l_ds,
            td * 0.88,
            th.breadth * 0.46,
            0.0114 * nail_scale,
            nail_color,
            hw,
            [ARM_U0 + 0.004, ARM_U0 + 0.038],
            [0.038, 0.022],
            "hand.nails",
            VertexTopoTag::digit_nail(1, 0),
        );
    }

    // --- 4 Fingers: Direct 8-to-8 Pole-Free Sockets on 13-Col Palm + 11-Ring 3-Ring PIP/DIP Cages ---
    let finger_nail_r_m = [0.0089, 0.0088, 0.0073, 0.0058];
    for (fi, &sock8) in palm.finger_sockets_8.iter().enumerate() {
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

        let c_mid = 3 * fi + 2;
        let q_mid_raw = scale(add(palm.kn_pal[c_mid], palm.kn_dor[c_mid]), 0.5);
        let along_corr = lay.f_mcp[fi] - dot(sub(q_mid_raw, sk.wrist), h_ax);
        let q_mid = add(q_mid_raw, scale(h_ax, along_corr));
        let [l0, l1, l2] = lay.finger_segs[fi];
        let p_web_f = add(q_mid, scale(d0, l0 * 0.33));
        let p_px_mid = add(q_mid, scale(d0, l0 * 0.58));
        let p_pip_cr = add(q_mid, scale(d0, l0 * 0.83));
        let p_pip = add(q_mid, scale(d0, l0));
        let p_pip_dist = add(p_pip, scale(d1, l1 * 0.16));
        let p_md_mid = add(p_pip, scale(d1, l1 * 0.50));
        let p_dip_prox = add(p_pip, scale(d1, l1 * 0.82));
        let p_dip = add(p_pip, scale(d1, l1));
        let p_dip_dist = add(p_dip, scale(d2, l2 * 0.18));
        let p_nf = add(p_dip, scale(d2, l2 * 0.44));
        let rw_pip = fg.breadths[0] * 0.495;
        let rd_pip = fg.depths[0] * 0.495;
        let rw_dip = fg.breadths[1] * 0.495;
        let rd_dip = fg.depths[1] * 0.495;
        let p_pad = add(add(p_dip, scale(d2, l2 * 0.78)), scale(v2, -rd_dip * 0.03));
        let rings = [
            OctaRing::new(p_web_f, f_u, v0, rw_pip * 0.935, rd_pip * 0.97, manus::DigitRingKind::WebCollar),
            OctaRing::new(p_px_mid, f_u, v0, rw_pip * cc_sh, rd_pip * 0.98, manus::DigitRingKind::Shaft),
            OctaRing::new(p_pip_cr, f_u, v0, rw_pip * 0.975, rd_pip * 1.00, manus::DigitRingKind::JointCrease),
            OctaRing::new(p_pip, f_u, v0, rw_pip * cc_kn, rd_pip * 1.04, manus::DigitRingKind::Knuckle),
            OctaRing::new(p_pip_dist, f_u, v1, rw_pip * 0.935, rd_pip * 0.97, manus::DigitRingKind::JointCrease),
            OctaRing::new(p_md_mid, f_u, v1, rw_dip * 0.930, rd_dip * 0.95, manus::DigitRingKind::Shaft),
            OctaRing::new(p_dip_prox, f_u, v1, rw_dip * 0.965, rd_dip * 0.99, manus::DigitRingKind::JointCrease),
            OctaRing::new(p_dip, f_u, v1, rw_dip * (cc_kn * 0.965), rd_dip * 1.03, manus::DigitRingKind::Knuckle),
            OctaRing::new(p_dip_dist, f_u, v2, rw_dip * 0.925, rd_dip * 0.94, manus::DigitRingKind::JointCrease),
            OctaRing::new(p_nf, f_u, v2, rw_dip * 0.855, rd_dip * 0.87, manus::DigitRingKind::NailFold),
            OctaRing::tip(p_pad, f_u, v2, rw_dip * 0.755, rd_dip * 0.76, d2, l2 * 0.24),
        ];
        let fu0 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * (fi as f64 / 4.0);
        let fu1 = ARM_U0 + 0.042 + (ARM_U1 - ARM_U0 - 0.042) * ((fi + 1) as f64 / 4.0);
        let (l_pip, l_dip) = finger_loops[fi];
        let d_id = (fi + 1) as u8;
        const SOCK_VOLAR: [f32; 8] = [0.85, 1.00, 0.85, 0.00, -0.85, -1.00, -0.85, 0.00];
        for (sk_i, &svid) in sock8.iter().enumerate() {
            mesh.vert_topo[svid] = VertexTopoTag::digit_ring(1, d_id, 1.0, 0.18, SOCK_VOLAR[sk_i]);
        }
        const HERO_FINGER_S: [f32; 11] = [0.33, 0.58, 0.83, 1.00, 1.16, 1.50, 1.82, 2.00, 2.18, 2.44, 2.82];
        const HERO_FINGER_A: [f32; 11] = [1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00];
        extrude_octa_digit_direct(
            mesh,
            sock8,
            d0,
            &rings,
            skin_c,
            hw,
            [fu0, fu1],
            [0.050, 0.020],
            d_id,
            &HERO_FINGER_S,
            &HERO_FINGER_A,
            |step| {
                if step == 0 {
                    l_palm
                } else if step <= 5 {
                    l_pip
                } else if step <= 8 {
                    l_dip
                } else {
                    l_fingertip
                }
            },
        );
        emit_nail_plate(
            nails,
            p_dip,
            d2,
            f_u,
            v2,
            l2,
            rd_dip * 0.90,
            fg.breadths[1] * 0.46,
            finger_nail_r_m[fi] * nail_scale,
            nail_color,
            hw,
            [fu0 + 0.003, fu1 - 0.003],
            [0.038, 0.022],
            "hand.nails",
            VertexTopoTag::digit_nail(1, d_id),
        );
    }
}
