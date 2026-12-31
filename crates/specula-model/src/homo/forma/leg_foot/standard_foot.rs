//! Standard 12-vertex crowd-LOD foot and 5 quad-tube toe cage builder.

use crate::homo::tier_lod::{FootWebLayout, TOE_WIDTH_SHARES};

use super::super::*;
use super::{LEG_SEAM_K, LEG_U0, LEG_U1};

pub(super) fn append_standard_foot(
    mesh: &mut BodyQuadMesh,
    ankle_ring: [usize; 12],
    v_ankle: f64,
    sk: &MorphedSkeleton,
    foot: &pes::Foot,
    skin_c: Rgba,
    l_foot: u16,
) {
    let hx = sk.heel[0];
    let hz = sk.heel[2];
    let fw = &[(BONE_FOOT_L, 1.0)];
    let half_b = foot.breadth * 0.5;
    let heel_hw = half_b * 0.66;
    let foot_s = foot.length / 0.260;
    let ankle_heel_w = &[(BONE_SHIN_L, 0.20), (BONE_FOOT_L, 0.80)];
    let foot_lay = FootWebLayout::of(foot);

    let z_heel_top_base = sk.ankle[2] + 0.145 * foot.length;
    let f_heel = {
        let mut r = [0usize; 12];
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x_b = hx + (-heel_hw + 2.0 * heel_hw * t);
            let round_back = dmath::sin_cos_deg(t * 180.0).0;
            let zb = hz + 0.085 * foot.length * (1.0 - round_back) - 0.032 * foot.length * round_back;
            let yt = sk.ankle[1] * (0.64 - 0.11 * t) + 0.008 * foot.length * round_back;
            let zt = z_heel_top_base + 0.016 * foot.length * round_back;
            let x_t = hx + (-heel_hw * 1.04 + 2.08 * heel_hw * t);
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
            let heel_y = (0.001 + 0.005 * (1.0 - round_back)) * foot_s;
            r[i] = mesh.push_vert(BVert::new_uv([x_b, heel_y, zb], skin_c, fw, [ub, 0.080]));
            r[11 - i] = mesh.push_vert(BVert::new_uv([x_t, yt, zt], skin_c, ankle_heel_w, [ut, 0.080]));
        }
        r
    };
    push_limb_strip(mesh, ankle_ring, f_heel, LEG_SEAM_K, LEG_U0, LEG_U1, v_ankle, 0.080, l_foot);

    let x_frac = foot_lay.x_dividers_6;
    let f_arch = {
        let mut r = [0usize; 12];
        let z_bot = hz + foot.ball * 0.52;
        let z_top = (hz + foot.ball * 0.60).max(z_heel_top_base + 0.085 * foot.length);
        let w_s = 0.86;
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x = hx + (-half_b + 2.0 * half_b * t) * w_s;
            let arch_lift = if i <= 1 { 0.019 * foot.length * (1.0 - 0.5 * i as f64) } else { 0.0 };
            let arch_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = foot.heights[2] * 1.34 * (1.0 - t) + foot.heights[3] * 1.10 * t + 0.024 * foot.length * arch_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, arch_lift, z_bot], skin_c, fw, [ub, 0.060]));
            r[11 - i] = mesh.push_vert(BVert::new_uv([x, yt, z_top], skin_c, fw, [ut, 0.060]));
        }
        r
    };
    let f_ball = {
        let mut r = [0usize; 12];
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x = hx + x_frac[i];
            let z = hz + foot_lay.z_ball_6[i];
            let ball_dome = dmath::sin_cos_deg(t * 180.0).0;
            let yt = foot.heights[2] * (1.0 - t) + foot.heights[3] * t + 0.008 * foot.length * ball_dome;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
            r[i] = mesh.push_vert(BVert::new_uv([x, 0.0, z], skin_c, fw, [ub, 0.044]));
            r[11 - i] = mesh.push_vert(BVert::new_uv([x, yt, z], skin_c, fw, [ut, 0.044]));
        }
        r
    };
    push_limb_strip(mesh, f_heel, f_arch, LEG_SEAM_K, LEG_U0, LEG_U1, 0.080, 0.060, l_foot);
    push_limb_strip(mesh, f_arch, f_ball, LEG_SEAM_K, LEG_U0, LEG_U1, 0.060, 0.044, l_foot);

    let sole_pad = 0.001 * foot_s;
    for (k, toe) in foot.toes.iter().enumerate() {
        let base_q = [f_ball[k], f_ball[k + 1], f_ball[10 - k], f_ball[11 - k]];
        let z_tip = hz + toe.tip;
        let th = foot_lay.toe_heights[k];
        let col_lo = hx + x_frac[k];
        let col_hi = hx + x_frac[k + 1];
        let col_w = (col_hi - col_lo).abs();
        let hw = (foot.breadth * TOE_WIDTH_SHARES[k] * 0.44).min(0.42 * col_w);
        let tx = 0.5 * (col_lo + col_hi);
        let hh = th * 0.48;
        let z_base_max = mesh.verts[base_q[0]].pos[2].max(mesh.verts[base_q[1]].pos[2]);
        let z_r0 = (hz + foot_lay.z_web_ideal[k]).max(z_base_max + 0.0025 * foot_s);
        let z_end = z_tip.max(z_r0 + 0.009 * foot_s);
        let z_span = z_end - z_r0;
        let u_ax = [1.0, 0.0, 0.0];
        let v_ax = [0.0, 1.0, 0.0];
        let rings = [
            ([tx, hh + sole_pad, z_r0], u_ax, v_ax, hw * 0.94, hh * 0.94),
            ([tx, hh + sole_pad, z_r0 + z_span * 0.44], u_ax, v_ax, hw * 0.90, hh * 0.88),
            ([tx, hh * 0.92 + sole_pad, z_r0 + z_span * 0.78], u_ax, v_ax, hw * 0.82, hh * 0.80),
            ([tx, hh * 0.85 + sole_pad, z_end], u_ax, v_ax, hw * 0.45, hh * 0.48),
        ];
        let tu0 = LEG_U0 + (LEG_U1 - LEG_U0) * (k as f64 / 5.0);
        let tu1 = LEG_U0 + (LEG_U1 - LEG_U0) * ((k + 1) as f64 / 5.0);
        extrude_quad_tube(mesh, base_q, &rings, skin_c, fw, [tu0, tu1], [0.042, 0.020], None, |_| l_foot);
    }
}
