//! Hero-tier (`hero_detail`) sculpted multi-row anatomical wrist & 13-column palm cage,
//! pole-free 8-vertex CMC thumb saddle opening, arched MCP knuckle bridge, and Greiner web saddles.

use super::arm_segments::{ArmWristOut, ARM_SEAM_K, ARM_U0, ARM_U1};
use super::super::*;

/// Open 8-vertex thumb CMC and 4-finger MCP sockets + palm layout metrics emitted by
/// [`build_hero_wrist_and_palm`] for downstream 8-sided hero digit extrusion.
pub(super) struct HeroPalmSockets {
    pub(super) lay: HandDigitLayout,
    pub(super) palm_hw: f64,
    pub(super) palm_thick: f64,
    pub(super) knuckle_len: f64,
    pub(super) thumb_base_8: [usize; 8],
    pub(super) p_knuck_thumb_corners: [usize; 3],
    pub(super) finger_sockets_8: [[usize; 8]; 4],
    pub(super) kn_pal: [D3; 13],
    pub(super) kn_dor: [D3; 13],
}

/// Emits the staggered disjoint pure-quad wrist-to-knuckle palm expansion (`10 -> 16 -> 20 -> 19
/// -> 20 -> 28 -> 28`, `max quad valence <= 5`) and sloped Greiner interdigital web saddles.
pub(super) fn build_hero_wrist_and_palm(
    mesh: &mut BodyQuadMesh,
    arm: &ArmWristOut,
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    palm_hw_raw: f64,
    skin_c: Rgba,
) -> HeroPalmSockets {
    let prev = arm.wrist_ring;
    let v_prev = arm.v_prev;
    let (h_ax, h_fwd, h_out) = (arm.h_ax, arm.h_fwd, arm.h_out);
    let hw = &[(BONE_HAND_L, 1.0)];
    let l_palm = arm.loops.palm;
    let l_thenar_web = arm.loops.thenar_web;

    let lay = HandDigitLayout::of(hand, palm_hw_raw, arm.cc_arm);
    let palm_topo = VertexTopoTag::wrist_palm(1);
    let palm_hw = lay.palm_hw_kn;
    let palm_thick = palm_hw * if hand.row == 1 { 0.234 } else { 0.244 };
    let knuckle_len = lay.palm_len;
    let s_h_hand = hand.length.max(0.155) / 0.1955;

    let ring_u_of = |k: usize, n: usize, seam: usize| {
        ARM_U0 + (ARM_U1 - ARM_U0) * (((k + n - seam) % n) as f64 / n as f64)
    };
    let ring_edge_u = |k: usize, n: usize, seam: usize| -> (f64, f64) {
        let idx0 = (k + n - seam) % n;
        (
            ARM_U0 + (ARM_U1 - ARM_U0) * (idx0 as f64 / n as f64),
            ARM_U0 + (ARM_U1 - ARM_U0) * ((idx0 + 1) as f64 / n as f64),
        )
    };

    // Ring 0b (`p_wrist_dist`, 10 verts, pure valence-4 continuation of `prev`): buffers the wrist
    // flexion pivot (`sk.wrist`) from the `10 -> 16` carpal ring expansion.
    let p_wrist_dist = {
        let v_wd = 0.095;
        let along_wd = knuckle_len * 0.080;
        let prev_max_fwd = (0..10)
            .map(|k| dot(sub(mesh.verts[prev[k]].pos, sk.wrist), h_fwd).abs())
            .fold(1e-6_f64, f64::max);
        let prev_max_out = (0..10)
            .map(|k| dot(sub(mesh.verts[prev[k]].pos, sk.wrist), h_out).abs())
            .fold(1e-6_f64, f64::max);
        let s_fwd = 0.50 + 0.50 * ((palm_hw * 0.79) / prev_max_fwd).clamp(0.88, 1.16);
        let s_out = 0.50 + 0.50 * ((palm_thick * 1.14) / prev_max_out).clamp(0.72, 1.12);
        let wd_wgt = &[(BONE_FOREARM_L, 0.24), (BONE_HAND_L, 0.76)];
        let mut r = [0usize; 10];
        for k in 0..10 {
            let d_prev = sub(mesh.verts[prev[k]].pos, sk.wrist);
            let c_fwd = dot(d_prev, h_fwd) * s_fwd;
            let c_out = dot(d_prev, h_out) * s_out + 0.05 * palm_thick;
            let p = add(add(sk.wrist, scale(h_ax, along_wd)), add(scale(h_fwd, c_fwd), scale(h_out, c_out)));
            let u = ARM_U0 + (ARM_U1 - ARM_U0) * (((k + 10 - ARM_SEAM_K) % 10) as f64 / 10.0);
            r[k] = mesh.push_vert_topo(BVert::new_uv(p, skin_c, wd_wgt, [u, v_wd]), palm_topo);
        }
        r
    };
    push_limb_strip(mesh, prev, p_wrist_dist, ARM_SEAM_K, ARM_U0, ARM_U1, v_prev, 0.095, l_palm);

    let w_ring: [usize; 10] = [
        p_wrist_dist[9], p_wrist_dist[0], p_wrist_dist[1], p_wrist_dist[2], p_wrist_dist[3],
        p_wrist_dist[4], p_wrist_dist[5], p_wrist_dist[6], p_wrist_dist[7], p_wrist_dist[8],
    ];

    let palm_dome = |u: f64| -> f64 {
        let u2 = u * u;
        1.0 - 0.12 * u2 - 0.28 * u2 * u2
    };

    // Ring 1 (`p_carpal`, 16 verts: P0..=P6, U_m, D6..=D0, R_m).
    const SEAM_16: usize = 3;
    let p_carpal = {
        const U_CARP: [f64; 7] = [1.00, 0.68, 0.36, 0.02, -0.32, -0.66, -1.00];
        let mut r = [0usize; 16];
        let v_c = 0.088;
        let along_c = knuckle_len * 0.170;
        let hw_c = palm_hw * 0.84;
        let ht_c = palm_thick * 1.06;
        let carp_wgt = &[(BONE_FOREARM_L, 0.08), (BONE_HAND_L, 0.92)];
        for i in 0..7 {
            let u = U_CARP[i];
            let base = add(sk.wrist, scale(h_ax, along_c));
            let dome = palm_dome(u);
            let arch_dor = 0.14 * ht_c * (1.0 - u * u);
            let pal_bulge = match i {
                0 => 0.36 * ht_c,
                1 => 0.56 * ht_c,
                2 => 0.20 * ht_c,
                3 => -0.10 * ht_c,
                4 => 0.06 * ht_c,
                5 => 0.32 * ht_c,
                _ => 0.16 * ht_c,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_c * u), scale(h_out, -(ht_c * dome + pal_bulge) + 0.10 * ht_c)));
            let p_dor = add(base, add(scale(h_fwd, hw_c * u), scale(h_out, ht_c * dome + arch_dor + 0.10 * ht_c)));
            r[i] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, carp_wgt, [ring_u_of(i, 16, SEAM_16), v_c]), palm_topo);
            r[14 - i] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, carp_wgt, [ring_u_of(14 - i, 16, SEAM_16), v_c]), palm_topo);
        }
        let u_mid = add(lerp3(mesh.verts[r[6]].pos, mesh.verts[r[8]].pos, 0.5), scale(h_fwd, -0.055 * palm_hw));
        let r_mid = add(lerp3(mesh.verts[r[14]].pos, mesh.verts[r[0]].pos, 0.5), scale(h_fwd, 0.065 * palm_hw));
        r[7] = mesh.push_vert_topo(BVert::new_uv(u_mid, skin_c, carp_wgt, [ring_u_of(7, 16, SEAM_16), v_c]), palm_topo);
        r[15] = mesh.push_vert_topo(BVert::new_uv(r_mid, skin_c, carp_wgt, [ring_u_of(15, 16, SEAM_16), v_c]), VertexTopoTag::digit_ring(1, 0, 1.0, 0.05, 0.0));
        for &ti in &[0usize, 1, 13, 14] {
            mesh.vert_topo[r[ti]] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.05, if ti <= 1 { 0.8 } else { -0.8 });
        }
        r
    };
    let w_ring_s: [usize; 10] = std::array::from_fn(|j| w_ring[(j + 2) % 10]);
    let p_carpal_s: [usize; 16] = std::array::from_fn(|j| p_carpal[(j + SEAM_16) % 16]);
    push_ring_expand(mesh, &w_ring_s, &p_carpal_s, &[1, 5, 8], ARM_U0, ARM_U1, 0.095, 0.088, |ks| {
        let k = (ks + 2) % 10;
        if k == 9 || k == 0 { l_thenar_web } else { l_palm }
    });

    // Ring 2 (`p_cmc`, 20 verts: P0..=P8, U_m, D8..=D0, R_m).
    const SEAM_20: usize = 3;
    const U_MID_9: [f64; 9] = [1.00, 0.76, 0.50, 0.24, -0.02, -0.28, -0.54, -0.78, -1.00];
    let p_cmc = {
        let mut r = [0usize; 20];
        let v_cmc = 0.082;
        let hw_cmc = palm_hw * 0.90;
        let ht_cmc = palm_thick * 1.05;
        for i in 0..9 {
            let u = if i == 0 { 0.88 } else { U_MID_9[i] };
            let along_i = knuckle_len * if i == 0 { 0.200 } else if i <= 2 { 0.235 } else { 0.270 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let arch_dor = 0.16 * ht_cmc * (1.0 - u * u);
            let pal_bulge = match i {
                0 => 0.54 * ht_cmc,
                1 => 0.78 * ht_cmc,
                2 => 0.42 * ht_cmc,
                3 => -0.08 * ht_cmc,
                4 => -0.18 * ht_cmc,
                5 => -0.10 * ht_cmc,
                6 => 0.14 * ht_cmc,
                7 => 0.42 * ht_cmc,
                _ => 0.20 * ht_cmc,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_cmc * u), scale(h_out, -(ht_cmc * dome + pal_bulge) + 0.14 * ht_cmc)));
            let p_dor = add(base, add(scale(h_fwd, hw_cmc * u), scale(h_out, ht_cmc * dome + arch_dor + 0.14 * ht_cmc)));
            r[i] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 20, SEAM_20), v_cmc]), palm_topo);
            r[18 - i] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(18 - i, 20, SEAM_20), v_cmc]), palm_topo);
        }
        let u_mid = add(lerp3(mesh.verts[r[8]].pos, mesh.verts[r[10]].pos, 0.5), scale(h_fwd, -0.030 * palm_hw));
        let r_mid = add(lerp3(mesh.verts[r[18]].pos, mesh.verts[r[0]].pos, 0.55), add(scale(h_fwd, 0.045 * palm_hw), scale(h_out, -0.18 * ht_cmc)));
        r[9] = mesh.push_vert_topo(BVert::new_uv(u_mid, skin_c, hw, [ring_u_of(9, 20, SEAM_20), v_cmc]), palm_topo);
        r[19] = mesh.push_vert_topo(BVert::new_uv(r_mid, skin_c, hw, [ring_u_of(19, 20, SEAM_20), v_cmc]), VertexTopoTag::digit_ring(1, 0, 1.0, 0.12, 0.0));
        for &ti in &[0usize, 1, 2, 16, 17, 18] {
            mesh.vert_topo[r[ti]] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.12, if ti <= 2 { 0.8 } else { -0.8 });
        }
        r
    };
    let p_cmc_s: [usize; 20] = std::array::from_fn(|j| p_cmc[(j + SEAM_20) % 20]);
    push_ring_expand(mesh, &p_carpal_s, &p_cmc_s, &[1, 9], ARM_U0, ARM_U1, 0.088, 0.082, |ks| {
        let k = (ks + SEAM_16) % 16;
        if k == 14 || k == 15 || k == 0 { l_thenar_web } else { l_palm }
    });

    // Ring 3a (`p_thenar`, 19 verts: P0..=P8, U_m, D8..=D0 — omits radial `R_m` to open `thumb_base_8`).
    let p_thenar = {
        let mut r = [0usize; 19];
        let v_th = 0.075;
        let hw_th = palm_hw * 0.94;
        let ht_th = palm_thick * 1.03;
        for i in 0..9 {
            let u = if i == 0 { 0.89 } else { U_MID_9[i] };
            let along_i = knuckle_len * if i == 0 { 0.285 } else if i <= 2 { 0.345 } else { 0.390 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let arch_dor = 0.17 * ht_th * (1.0 - u * u);
            let pal_bulge = match i {
                0 => 0.68 * ht_th,
                1 => 0.72 * ht_th,
                2 => 0.34 * ht_th,
                3 => -0.14 * ht_th,
                4 => -0.24 * ht_th,
                5 => -0.16 * ht_th,
                6 => 0.12 * ht_th,
                7 => 0.40 * ht_th,
                _ => 0.18 * ht_th,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_th * u), scale(h_out, -(ht_th * dome + pal_bulge) + 0.17 * ht_th)));
            let dor_pull = if i == 0 { -0.22 * ht_th } else { 0.0 };
            let p_dor = add(base, add(scale(h_fwd, hw_th * u), scale(h_out, ht_th * dome + arch_dor + 0.17 * ht_th + dor_pull)));
            r[i] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 20, SEAM_20), v_th]), palm_topo);
            r[18 - i] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(18 - i, 20, SEAM_20), v_th]), palm_topo);
        }
        let u_mid = add(lerp3(mesh.verts[r[8]].pos, mesh.verts[r[10]].pos, 0.5), scale(h_fwd, -0.028 * palm_hw));
        r[9] = mesh.push_vert_topo(BVert::new_uv(u_mid, skin_c, hw, [ring_u_of(9, 20, SEAM_20), v_th]), palm_topo);
        for &ti in &[0usize, 1, 2, 16, 17, 18] {
            mesh.vert_topo[r[ti]] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.16, if ti <= 2 { 0.8 } else { -0.8 });
        }
        r
    };
    for k in 0..18 {
        let kn = k + 1;
        let (ua, ub) = ring_edge_u(k, 20, SEAM_20);
        let lp = if k <= 1 || k >= 16 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([p_cmc[k], p_cmc[kn], p_thenar[kn], p_thenar[k]], [[ua, 0.082], [ub, 0.082], [ub, 0.075], [ua, 0.075]], lp);
    }

    // Ring 3b (`p_mid`, 20 verts: P0..=P8, U_m, D8..=D0, R_m): distal margin of `thumb_base_8`.
    let p_mid = {
        let mut r = [0usize; 20];
        let v_mid = 0.068;
        let hw_mid = palm_hw * 0.96;
        let ht_mid = palm_thick * 0.99;
        for i in 0..9 {
            let u = if i == 0 { 0.88 } else { U_MID_9[i] };
            let along_i = knuckle_len * if i == 0 { 0.365 } else if i <= 2 { 0.475 } else { 0.550 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let arch_dor = 0.18 * ht_mid * (1.0 - u * u);
            let pal_bulge = match i {
                0 => 0.36 * ht_mid,
                1 => 0.30 * ht_mid,
                2 => 0.10 * ht_mid,
                3 => -0.10 * ht_mid,
                4 => -0.18 * ht_mid,
                5 => -0.12 * ht_mid,
                6 => 0.06 * ht_mid,
                7 => 0.28 * ht_mid,
                _ => 0.12 * ht_mid,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, -(ht_mid * dome + pal_bulge) + 0.20 * ht_mid)));
            let dor_pull = if i == 0 { -0.46 * ht_mid } else { 0.0 };
            let p_dor = add(base, add(scale(h_fwd, hw_mid * u), scale(h_out, ht_mid * dome + arch_dor + 0.20 * ht_mid + dor_pull)));
            r[i] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 20, SEAM_20), v_mid]), palm_topo);
            r[18 - i] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(18 - i, 20, SEAM_20), v_mid]), palm_topo);
        }
        let u_mid = add(lerp3(mesh.verts[r[8]].pos, mesh.verts[r[10]].pos, 0.5), scale(h_fwd, -0.024 * palm_hw));
        let r_mid = add(lerp3(mesh.verts[r[18]].pos, mesh.verts[r[0]].pos, 0.54), add(scale(h_fwd, 0.010 * palm_hw), scale(h_out, -0.14 * ht_mid)));
        r[9] = mesh.push_vert_topo(BVert::new_uv(u_mid, skin_c, hw, [ring_u_of(9, 20, SEAM_20), v_mid]), VertexTopoTag::digit_ring(1, 4, 1.0, 0.05, 0.0));
        r[19] = mesh.push_vert_topo(BVert::new_uv(r_mid, skin_c, hw, [ring_u_of(19, 20, SEAM_20), v_mid]), VertexTopoTag::digit_ring(1, 0, 1.0, 0.22, 0.0));
        for &ti in &[0usize, 1, 17, 18] {
            mesh.vert_topo[r[ti]] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.22, if ti <= 1 { 0.8 } else { -0.8 });
        }
        for (col_i, d_id) in [(2usize, 1u8), (3, 2), (4, 2), (5, 3), (6, 3), (7, 4), (8, 4)] {
            mesh.vert_topo[r[col_i]] = VertexTopoTag::digit_ring(1, d_id, 1.0, 0.05, 1.0);
            mesh.vert_topo[r[18 - col_i]] = VertexTopoTag::digit_ring(1, d_id, 1.0, 0.05, -1.0);
        }
        r
    };
    for k in 0..18 {
        let kn = k + 1;
        let (ua, ub) = ring_edge_u(k, 20, SEAM_20);
        let lp = if k <= 1 || k >= 16 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([p_thenar[k], p_thenar[kn], p_mid[kn], p_mid[k]], [[ua, 0.075], [ub, 0.075], [ub, 0.068], [ua, 0.068]], lp);
    }

    // Ring 4 (`p_web`, 28 verts: P0..=P12, U_m, D12..=D0, R_m).
    const SEAM_28: usize = 5;
    let p_web = {
        let mut r = [0usize; 28];
        let v_web = 0.060;
        let hw_web = palm_hw * 0.99;
        let ht_web = palm_thick * 0.94;
        let web1_along = (hand.web1[0] / knuckle_len.max(1e-4)).clamp(0.58, 0.66);
        for i in 0..13 {
            let u = PALM_U_COL_13[i];
            let along_i = knuckle_len * if i == 0 { web1_along } else if i <= 2 { 0.74 } else { 0.78 };
            let base = add(sk.wrist, scale(h_ax, along_i));
            let dome = palm_dome(u);
            let dor_fdi = if i <= 2 { 0.14 * ht_web * (1.0 - 0.35 * i as f64) } else { 0.0 };
            let tendon_hint = match i {
                2 | 5 | 8 | 11 => 0.05 * ht_web,
                3 | 4 | 6 | 7 | 9 | 10 => -0.03 * ht_web,
                _ => 0.0,
            };
            let arch_dor = 0.18 * ht_web * (1.0 - u * u) + dor_fdi + tendon_hint;
            let pal_bulge = match i {
                0 => 0.18 * ht_web,
                1 | 2 => 0.16 * ht_web,
                3 | 4 => 0.04 * ht_web,
                5..=7 => -0.08 * ht_web,
                8 | 9 => 0.04 * ht_web,
                10 | 11 => 0.14 * ht_web,
                _ => 0.06 * ht_web,
            };
            let p_pal = add(base, add(scale(h_fwd, hw_web * u), scale(h_out, -(ht_web * dome + pal_bulge) + 0.22 * ht_web)));
            let p_dor = add(base, add(scale(h_fwd, hw_web * u), scale(h_out, ht_web * dome + arch_dor + 0.22 * ht_web)));
            r[i] = mesh.push_vert_topo(BVert::new_uv(p_pal, skin_c, hw, [ring_u_of(i, 28, SEAM_28), v_web]), palm_topo);
            r[26 - i] = mesh.push_vert_topo(BVert::new_uv(p_dor, skin_c, hw, [ring_u_of(26 - i, 28, SEAM_28), v_web]), palm_topo);
        }
        let u_mid = add(lerp3(mesh.verts[r[12]].pos, mesh.verts[r[14]].pos, 0.5), scale(h_fwd, -0.018 * palm_hw));
        let r_mid = add(lerp3(mesh.verts[r[26]].pos, mesh.verts[r[0]].pos, 0.5), scale(h_fwd, 0.008 * palm_hw));
        r[13] = mesh.push_vert_topo(BVert::new_uv(u_mid, skin_c, hw, [ring_u_of(13, 28, SEAM_28), v_web]), VertexTopoTag::digit_ring(1, 4, 1.0, 0.10, 0.0));
        r[27] = mesh.push_vert_topo(BVert::new_uv(r_mid, skin_c, hw, [ring_u_of(27, 28, SEAM_28), v_web]), VertexTopoTag::digit_ring(1, 0, 1.0, 0.24, 0.0));
        mesh.vert_topo[r[0]] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.24, 0.8);
        mesh.vert_topo[r[26]] = VertexTopoTag::digit_ring(1, 0, 1.0, 0.24, -0.8);
        for fi in 0..4usize {
            let d_id = (fi + 1) as u8;
            let c0 = 3 * fi + 1;
            for dc_i in 0..3 {
                mesh.vert_topo[r[c0 + dc_i]] = VertexTopoTag::digit_ring(1, d_id, 1.0, 0.12, 1.0);
                mesh.vert_topo[r[26 - (c0 + dc_i)]] = VertexTopoTag::digit_ring(1, d_id, 1.0, 0.12, -1.0);
            }
        }
        r
    };
    let p_mid_s: [usize; 20] = std::array::from_fn(|j| p_mid[(j + SEAM_20) % 20]);
    let p_web_s: [usize; 28] = std::array::from_fn(|j| p_web[(j + SEAM_28) % 28]);
    push_ring_expand(mesh, &p_mid_s, &p_web_s, &[2, 9, 12, 18], ARM_U0, ARM_U1, 0.068, 0.060, |ks| {
        let k = (ks + SEAM_20) % 20;
        if k == 18 || k == 19 || k == 0 { l_thenar_web } else { l_palm }
    });

    // Ring 5 (`p_knuck`, 28 verts: P0..=P12, U_m, D12..=D0, R_m): 13-col arched MCP knuckle domes.
    let (kn_pal, kn_dor) = lay.palm_knuckle_ring_13(sk.wrist, h_ax, h_fwd, h_out, palm_thick, s_h_hand);
    let p_knuck = {
        let mut r = [0usize; 28];
        let v_kn = 0.052;
        for i in 0..13 {
            r[i] = mesh.push_vert_topo(BVert::new_uv(kn_pal[i], skin_c, hw, [ring_u_of(i, 28, SEAM_28), v_kn]), palm_topo);
            r[26 - i] = mesh.push_vert_topo(BVert::new_uv(kn_dor[i], skin_c, hw, [ring_u_of(26 - i, 28, SEAM_28), v_kn]), palm_topo);
        }
        let u_mid = add(lerp3(kn_pal[12], kn_dor[12], 0.5), scale(h_fwd, -0.016 * palm_hw));
        let r_mid = add(lerp3(kn_dor[0], kn_pal[0], 0.5), scale(h_fwd, 0.014 * palm_hw));
        r[13] = mesh.push_vert_topo(BVert::new_uv(u_mid, skin_c, hw, [ring_u_of(13, 28, SEAM_28), v_kn]), palm_topo);
        r[27] = mesh.push_vert_topo(BVert::new_uv(r_mid, skin_c, hw, [ring_u_of(27, 28, SEAM_28), v_kn]), palm_topo);
        r
    };
    for k in 0..28 {
        let kn = (k + 1) % 28;
        let (ua, ub) = ring_edge_u(k, 28, SEAM_28);
        let lp = if k == 26 || k == 27 || k == 0 { l_thenar_web } else { l_palm };
        mesh.push_quad_uv([p_web[k], p_web[kn], p_knuck[kn], p_knuck[k]], [[ua, 0.060], [ub, 0.060], [ub, 0.052], [ua, 0.052]], lp);
    }

    // Sloped 2-quad oblique Greiner interdigital web saddles (Webs 2–4) + 2-quad radial bevel.
    let mk_mid_flank = |mesh: &mut BodyQuadMesh, col: usize, rad_bias: f64, ax_bias: f64| -> usize {
        let pp = mesh.verts[p_knuck[col]].pos;
        let pd = mesh.verts[p_knuck[26 - col]].pos;
        let pos = add(lerp3(pp, pd, 0.50), add(scale(h_fwd, rad_bias * palm_hw), scale(h_ax, ax_bias * s_h_hand)));
        mesh.push_vert_topo(BVert::new_uv(pos, skin_c, hw, [ring_u_of(col, 28, SEAM_28), 0.050]), palm_topo)
    };
    let m_idx_rad = mk_mid_flank(mesh, 1, 0.018, 0.0020);
    let m_idx_uln = mk_mid_flank(mesh, 3, 0.0, 0.0020);
    let m_mid_rad = mk_mid_flank(mesh, 4, 0.0, 0.0020);
    let m_mid_uln = mk_mid_flank(mesh, 6, 0.0, 0.0020);
    let m_rng_rad = mk_mid_flank(mesh, 7, 0.004, 0.0005);
    let m_rng_uln = mk_mid_flank(mesh, 9, -0.004, 0.0005);
    let m_pnk_rad = mk_mid_flank(mesh, 10, 0.004, 0.0005);

    {
        let (u0, u1) = ring_edge_u(0, 28, SEAM_28);
        mesh.push_quad_uv([p_knuck[0], p_knuck[1], m_idx_rad, p_knuck[27]], [[u0, 0.052], [u1, 0.052], [u1, 0.050], [u0, 0.050]], l_thenar_web);
        mesh.push_quad_uv([p_knuck[27], m_idx_rad, p_knuck[25], p_knuck[26]], [[u0, 0.050], [u1, 0.050], [u1, 0.048], [u0, 0.048]], l_thenar_web);
    }
    for (col, m_l, m_r) in [(3usize, m_idx_uln, m_mid_rad), (6, m_mid_uln, m_rng_rad), (9, m_rng_uln, m_pnk_rad)] {
        let (u0, u1) = ring_edge_u(col, 28, SEAM_28);
        mesh.push_quad_uv(
            [p_knuck[col], p_knuck[col + 1], m_r, m_l],
            [[u0, 0.052], [u1, 0.052], [u1, 0.050], [u0, 0.050]],
            l_palm,
        );
        mesh.push_quad_uv(
            [m_l, m_r, p_knuck[25 - col], p_knuck[26 - col]],
            [[u0, 0.050], [u1, 0.050], [u1, 0.048], [u0, 0.048]],
            l_palm,
        );
    }

    let thumb_base_8: [usize; 8] = [
        p_cmc[18], p_cmc[19], p_cmc[0],
        p_thenar[0],
        p_mid[0], p_mid[19], p_mid[18],
        p_thenar[18],
    ];
    let p_knuck_thumb_corners = [p_knuck[0], p_knuck[26], p_knuck[27]];
    let finger_sockets_8: [[usize; 8]; 4] = [
        [p_knuck[1], p_knuck[2], p_knuck[3], m_idx_uln, p_knuck[23], p_knuck[24], p_knuck[25], m_idx_rad],
        [p_knuck[4], p_knuck[5], p_knuck[6], m_mid_uln, p_knuck[20], p_knuck[21], p_knuck[22], m_mid_rad],
        [p_knuck[7], p_knuck[8], p_knuck[9], m_rng_uln, p_knuck[17], p_knuck[18], p_knuck[19], m_rng_rad],
        [p_knuck[10], p_knuck[11], p_knuck[12], p_knuck[13], p_knuck[14], p_knuck[15], p_knuck[16], m_pnk_rad],
    ];

    HeroPalmSockets {
        lay,
        palm_hw,
        palm_thick,
        knuckle_len,
        thumb_base_8,
        p_knuck_thumb_corners,
        finger_sockets_8,
        kn_pal,
        kn_dor,
    }
}
