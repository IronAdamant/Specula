//! Eight-sided anatomical digit cross-section extrusion, watertight 3D curved keratin nail-plate
//! emission, and standard-tier 4-sided digit quad-tube extrusion.

use super::super::*;

/// One 8-vertex anatomical cross-section ring specification for [`extrude_octa_digit_direct`].
#[derive(Clone, Copy)]
pub(in super::super) struct OctaRing {
    center: D3,
    u_ax: D3,
    v_ax: D3,
    hu: f64,
    hv: f64,
    kind: manus::DigitRingKind,
    tip_dir: D3,
    tip_proj: f64,
}

impl OctaRing {
    pub(in super::super) fn new(center: D3, u_ax: D3, v_ax: D3, hu: f64, hv: f64, kind: manus::DigitRingKind) -> Self {
        Self { center, u_ax, v_ax, hu, hv, kind, tip_dir: [0.0; 3], tip_proj: 0.0 }
    }

    pub(in super::super) fn tip(center: D3, u_ax: D3, v_ax: D3, hu: f64, hv: f64, tip_dir: D3, tip_proj: f64) -> Self {
        Self { center, u_ax, v_ax, hu, hv, kind: manus::DigitRingKind::Fingertip, tip_dir, tip_proj }
    }
}

/// Extrudes an 8-sided anatomical digit directly 1-to-1 out of an open 8-vertex CMC/MCP saddle
/// boundary `base_ring` (oriented outward CCW along `out_dir`), automatically selecting the
/// minimum-twist cyclic rotation and closing with a 3-quad rounded dome tip cap (`max valence <= 5`).
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn extrude_octa_digit_direct(
    mesh: &mut BodyQuadMesh,
    base_ring: [usize; 8],
    out_dir: D3,
    rings: &[OctaRing],
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    digit_id: u8,
    ring_s: &[f32],
    ring_alpha: &[f32],
    loop_for_step: impl Fn(usize) -> u16,
) {
    assert!(!rings.is_empty(), "extrude_octa_digit_direct requires at least one ring");
    let [u0, u1] = u_band;
    let [v_start, v_end] = v_band;
    let total_steps = rings.len() as f64;
    let ring_u = |k: usize| u0 + (u1 - u0) * (k as f64 / 8.0);
    let ring_uv = |k: usize, v: f64| -> [f64; 2] { [ring_u(k), v] };

    let emit_ring = |mesh: &mut BodyQuadMesh, r: &OctaRing, ri: usize, v_cur: f64| -> [usize; 8] {
        let mut u = r.u_ax;
        let v = r.v_ax;
        if dot(cross(u, v), out_dir) < 0.0 {
            u = scale(u, -1.0);
        }
        let s_ax = ring_s.get(ri).copied().unwrap_or(1.0);
        let a_base = ring_alpha.get(ri).copied().unwrap_or(1.0);
        let prof = manus::digit_ring_profile(r.kind);
        let mut ids = [0usize; 8];
        for (k, &[su, sv]) in prof.iter().enumerate() {
            let mut p = add(r.center, add(scale(u, su * r.hu), scale(v, sv * r.hv)));
            if r.tip_proj > 0.0 {
                p = add(p, scale(r.tip_dir, r.tip_proj * manus::DIGIT_TIP_AXIAL_PROJ[k]));
            }
            let topo = if digit_id == topo_skin::NO_DIGIT {
                VertexTopoTag::NONE
            } else {
                VertexTopoTag::digit_ring(1, digit_id, a_base, s_ax, (-sv).clamp(-1.0, 1.0) as f32)
            };
            ids[k] = mesh.push_vert_topo(BVert::new_uv(p, color, wgt, ring_uv(k, v_cur)), topo);
        }
        ids
    };

    let v_r0 = v_start + (v_end - v_start) * (1.0 / (total_steps + 0.5));
    let r0 = emit_ring(mesh, &rings[0], 0, v_r0);
    let r0p = r0.map(|id| mesh.verts[id].pos);
    let bp = base_ring.map(|id| mesh.verts[id].pos);
    // Choose the cyclic rotation of `base_ring` minimizing squared edge length to `r0` (zero twist).
    let mut best_shift = 0usize;
    let mut best_d2 = f64::INFINITY;
    for sh in 0..8 {
        let mut d2 = 0.0;
        for k in 0..8 {
            let dv = sub(bp[(k + sh) % 8], r0p[k]);
            d2 += dot(dv, dv);
        }
        if d2 < best_d2 {
            best_d2 = d2;
            best_shift = sh;
        }
    }
    let lp0 = loop_for_step(0);
    for k in 0..8 {
        let kn = (k + 1) % 8;
        let b0 = base_ring[(k + best_shift) % 8];
        let b1 = base_ring[(kn + best_shift) % 8];
        let ua = ring_u(k);
        let ub = ring_u(k + 1);
        mesh.push_quad_uv([b0, b1, r0[kn], r0[k]], [[ua, v_start], [ub, v_start], [ub, v_r0], [ua, v_r0]], lp0);
    }

    let mut prev = r0;
    let mut v_prev = v_r0;
    for (ri, ring) in rings.iter().enumerate().skip(1) {
        let v_cur = v_start + (v_end - v_start) * ((ri as f64 + 1.0) / (total_steps + 0.5)).min(1.0);
        let cur = emit_ring(mesh, ring, ri, v_cur);
        let lp = loop_for_step(ri);
        for k in 0..8 {
            let kn = (k + 1) % 8;
            let ua = ring_u(k);
            let ub = ring_u(k + 1);
            mesh.push_quad_uv([prev[k], prev[kn], cur[kn], cur[k]], [[ua, v_prev], [ub, v_prev], [ub, v_cur], [ua, v_cur]], lp);
        }
        prev = cur;
        v_prev = v_cur;
    }

    let lp_tip = loop_for_step(rings.len());
    let u_cap = |k: usize| [ring_u(k), v_prev];
    mesh.push_quad_uv([prev[7], prev[0], prev[1], prev[6]], [u_cap(7), u_cap(0), u_cap(1), u_cap(6)], lp_tip);
    mesh.push_quad_uv([prev[6], prev[1], prev[2], prev[5]], [u_cap(6), u_cap(1), u_cap(2), u_cap(5)], lp_tip);
    mesh.push_quad_uv([prev[5], prev[2], prev[3], prev[4]], [u_cap(5), u_cap(2), u_cap(3), u_cap(4)], lp_tip);
}

/// Emits one strictly watertight (`open_edges == 0`, `non_manifold == 0`, outward-CCW) 3D curved
/// embedded translucent keratin fingernail plate (`NC = 4, NR = 4`) tagged [`TAG_NAIL`].
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_nail_plate(
    mesh: &mut BodyQuadMesh,
    p_dip: D3,
    d_ax: D3,
    u_ax: D3,
    v_ax: D3,
    dist_len: f64,
    dorsal_h: f64,
    nail_w: f64,
    transverse_r_m: f64,
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_name: &str,
    topo: VertexTopoTag,
) {
    emit_nail_plate_grid::<4, 4>(
        mesh, p_dip, d_ax, u_ax, v_ax, dist_len, dorsal_h, nail_w, transverse_r_m, color, wgt,
        u_band, v_band, loop_name, topo,
    );
}

/// Emits one strictly watertight 3D curved embedded translucent keratin nail plate on an `NC × NR`
/// dorsal grid (used for both `4 × 4` hero fingernails and `3 × 3` / `2 × 2` hero toenails).
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn emit_nail_plate_grid<const NC: usize, const NR: usize>(
    mesh: &mut BodyQuadMesh,
    p_dip: D3,
    d_ax: D3,
    u_ax: D3,
    v_ax: D3,
    dist_len: f64,
    dorsal_h: f64,
    nail_w: f64,
    transverse_r_m: f64,
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    loop_name: &str,
    topo: VertexTopoTag,
) {
    let hw = (0.5 * nail_w).max(0.0022);
    let r = transverse_r_m.max(hw * 1.25);
    let t0 = dist_len * 0.34;
    let t1 = dist_len * 0.78;
    let nail_len = t1 - t0;
    let mut top = [[0usize; NR]; NC];
    let mut bot = [[0usize; NR]; NC];

    let rv_of = |row: usize| -> f64 {
        match NR {
            5 => [0.0, 0.16, 0.54, 0.88, 1.0][row],
            4 => [0.0, 0.17, 0.88, 1.0][row],
            3 => [0.0, 0.86, 1.0][row],
            _ => row as f64 / (NR - 1) as f64,
        }
    };

    let nail_vert_color = |rv: f64, su: f64| -> Rgba {
        let su2 = su * su;
        let lat_shade = (1.0 - 0.04 * su2) as f32;
        let mut c = [
            (color[0] * lat_shade).clamp(0.0, 1.0),
            (color[1] * lat_shade).clamp(0.0, 1.0),
            (color[2] * lat_shade).clamp(0.0, 1.0),
        ];
        if rv < 0.18 {
            let lun = (((0.18 - rv) / 0.18).clamp(0.0, 1.0) * (1.0 - 0.55 * su2)) as f32;
            let boost = 0.05 * lun;
            c = [
                (c[0] + boost).clamp(0.0, 1.0),
                (c[1] + boost).clamp(0.0, 1.0),
                (c[2] + boost * 0.90).clamp(0.0, 1.0),
            ];
        }
        if rv > 0.88 && NR >= 3 {
            let k = (((rv - 0.88) / 0.12).clamp(0.0, 1.0) * 0.55) as f32;
            let cream = [0.84 * 0.86, 0.84 * 0.81, 0.84 * 0.74];
            c = [
                (c[0] * (1.0 - k) + cream[0] * k).clamp(0.0, 1.0),
                (c[1] * (1.0 - k) + cream[1] * k).clamp(0.0, 1.0),
                (c[2] * (1.0 - k) + cream[2] * k).clamp(0.0, 1.0),
            ];
        }
        [c[0], c[1], c[2], 1.0]
    };

    for c in 0..NC {
        let su = -1.0 + 2.0 * (c as f64 / (NC - 1) as f64);
        let su2 = su * su;
        let phi = (su * hw) / r;
        let (sin_phi, cos_phi) = dmath::sin_cos_deg(phi * (180.0 / dmath::PI));
        let x_u = r * sin_phi;
        let y_curve = 0.65 * r * (cos_phi - 1.0);
        let lat_env = (1.0 - su2).clamp(0.0, 1.0).sqrt();
        let u_uv = u_band[0] + (u_band[1] - u_band[0]) * (c as f64 / (NC - 1) as f64);
        for row in 0..NR {
            let rv = rv_of(row);
            let along = t0 + nail_len * rv + 0.13 * nail_len * su2 * (1.0 - rv) - 0.15 * nail_len * su2 * rv;
            let w_taper = 0.88 - 0.04 * rv + 0.10 * dmath::sin_cos_deg(180.0 * rv).0.max(0.0);
            let prox_t = (rv / 0.22).clamp(0.0, 1.0);
            let prox_s = prox_t * prox_t * (3.0 - 2.0 * prox_t);
            let edge_taper = lat_env * prox_s;
            let thick = 0.00007 + (0.00038 - 0.00010 * rv) * edge_taper;
            let arch_long = 0.00016 * dmath::sin_cos_deg(180.0 * rv.clamp(0.0, 0.96)).0.max(0.0) * lat_env;
            let bed_h = (0.85 * (1.0 - rv) + 0.67 * rv) * dorsal_h;
            let h_bot = bed_h + y_curve - 0.00022;
            let h_top = h_bot + thick + arch_long;
            let base = add(p_dip, add(scale(d_ax, along), scale(u_ax, x_u * w_taper)));
            let v_uv = v_band[0] + (v_band[1] - v_band[0]) * rv;
            let rcol = nail_vert_color(rv, su);
            top[c][row] = mesh.push_vert_topo(BVert::new_uv(add(base, scale(v_ax, h_top)), rcol, wgt, [u_uv, v_uv]), topo);
            bot[c][row] = mesh.push_vert_topo(BVert::new_uv(add(base, scale(v_ax, h_bot)), rcol, wgt, [u_uv, v_uv]), topo);
        }
    }

    let l_nails = mesh.intern_loop(loop_name);
    let flip = dot(cross(u_ax, d_ax), v_ax) < 0.0;
    let push_q = |mesh: &mut BodyQuadMesh, q: [usize; 4], uv: [[f64; 2]; 4]| {
        if flip {
            mesh.push_quad_uv_tag([q[0], q[3], q[2], q[1]], [uv[0], uv[3], uv[2], uv[1]], TAG_NAIL, l_nails);
        } else {
            mesh.push_quad_uv_tag(q, uv, TAG_NAIL, l_nails);
        }
    };
    let uv_at = |c: usize, row: usize| [
        u_band[0] + (u_band[1] - u_band[0]) * (c as f64 / (NC - 1) as f64),
        v_band[0] + (v_band[1] - v_band[0]) * rv_of(row),
    ];

    for c in 0..NC - 1 {
        for row in 0..NR - 1 {
            let uvs = [uv_at(c, row), uv_at(c + 1, row), uv_at(c + 1, row + 1), uv_at(c, row + 1)];
            push_q(mesh, [top[c][row], top[c + 1][row], top[c + 1][row + 1], top[c][row + 1]], uvs);
            push_q(
                mesh,
                [bot[c][row], bot[c][row + 1], bot[c + 1][row + 1], bot[c + 1][row]],
                [uvs[0], uvs[3], uvs[2], uvs[1]],
            );
        }
    }
    for c in 0..NC - 1 {
        let u0 = uv_at(c, 0);
        let u1 = uv_at(c + 1, 0);
        push_q(mesh, [top[c + 1][0], top[c][0], bot[c][0], bot[c + 1][0]], [u1, u0, u0, u1]);
        let l = NR - 1;
        let v0 = uv_at(c, l);
        let v1 = uv_at(c + 1, l);
        push_q(mesh, [top[c][l], top[c + 1][l], bot[c + 1][l], bot[c][l]], [v0, v1, v1, v0]);
    }
    for row in 0..NR - 1 {
        let u0 = uv_at(0, row);
        let u1 = uv_at(0, row + 1);
        push_q(mesh, [top[0][row], top[0][row + 1], bot[0][row + 1], bot[0][row]], [u0, u1, u1, u0]);
        let l = NC - 1;
        let v0 = uv_at(l, row);
        let v1 = uv_at(l, row + 1);
        push_q(mesh, [top[l][row + 1], top[l][row], bot[l][row], bot[l][row + 1]], [v1, v0, v0, v1]);
    }
}

/// Replaces an open 4-vertex quad hole `base_q` (oriented outward CCW) with a cleanly inset root
/// loop, a sequence of oriented 4-vertex tube rings, and a 1-quad tip cap (100% pure quads).
#[allow(clippy::too_many_arguments)]
pub(in super::super) fn extrude_quad_tube(
    mesh: &mut BodyQuadMesh,
    base_q: [usize; 4],
    rings: &[(D3, D3, D3, f64, f64)],
    color: Rgba,
    wgt: &[(u8, f64)],
    u_band: [f64; 2],
    v_band: [f64; 2],
    digit_topo: Option<(u8, &[f32], &[f32])>,
    loop_for_step: impl Fn(usize) -> u16,
) {
    let qpos = base_q.map(|id| mesh.verts[id].pos);
    let q_center = scale(add(add(qpos[0], qpos[1]), add(qpos[2], qpos[3])), 0.25);
    let e01 = sub(qpos[1], qpos[0]);
    let e03 = sub(qpos[3], qpos[0]);
    let q_out = unit(cross(e01, e03));
    let [u0, u1] = u_band;
    let [v_start, v_end] = v_band;
    let total_steps = (rings.len() + 1) as f64;
    let ring_uv = |k: usize, v: f64| -> [f64; 2] { [u0 + (u1 - u0) * (k as f64 * 0.25), v] };
    let quad_corner_topo = |step_i: usize, k: usize| -> VertexTopoTag {
        let Some((d_id, s_arr, a_arr)) = digit_topo else {
            return VertexTopoTag::NONE;
        };
        let s_val = s_arr.get(step_i).copied().unwrap_or(1.0);
        let a_val = a_arr.get(step_i).copied().unwrap_or(1.0);
        let vol = if k <= 1 { 1.0 } else { -1.0 };
        VertexTopoTag::digit_ring(1, d_id, a_val, s_val, vol)
    };
    let push_tube_strip = |mesh: &mut BodyQuadMesh, a_ring: [usize; 4], b_ring: [usize; 4], va: f64, vb: f64, loop_id: u16| {
        for k in 0..4 {
            let kn = (k + 1) % 4;
            let ua = u0 + (u1 - u0) * (k as f64 * 0.25);
            let ub = u0 + (u1 - u0) * ((k + 1) as f64 * 0.25);
            mesh.push_quad_uv([a_ring[k], a_ring[kn], b_ring[kn], b_ring[k]], [[ua, va], [ub, va], [ub, vb], [ua, vb]], loop_id);
        }
    };

    let base_edge = 0.5 * (norm(e01) + norm(e03));
    let v_web = v_start + (v_end - v_start) * (0.5 / total_steps);
    let mut prev = [0usize; 4];
    for (k, (slot, &qp)) in prev.iter_mut().zip(&qpos).enumerate() {
        let p = add(lerp3(q_center, qp, 0.72), scale(q_out, 0.13 * base_edge));
        *slot = mesh.push_vert_topo(BVert::new_uv(p, color, wgt, ring_uv(k, v_web)), quad_corner_topo(0, k));
    }
    push_tube_strip(mesh, base_q, prev, v_start, v_web, loop_for_step(0));
    let mut v_prev = v_web;

    for (ri, &(center, u_in, v_in, hu, hv)) in rings.iter().enumerate() {
        let u = if dot(u_in, e01) >= 0.0 { u_in } else { scale(u_in, -1.0) };
        let mut v = if dot(v_in, e03) >= 0.0 { v_in } else { scale(v_in, -1.0) };
        if dot(cross(u, v), q_out) < 0.0 {
            v = scale(v, -1.0);
        }
        let corners = [
            add(center, add(scale(u, -hu), scale(v, -hv))),
            add(center, add(scale(u, hu), scale(v, -hv))),
            add(center, add(scale(u, hu), scale(v, hv))),
            add(center, add(scale(u, -hu), scale(v, hv))),
        ];
        let v_cur = v_start + (v_end - v_start) * ((ri as f64 + 1.5) / total_steps).min(1.0);
        let mut cur = [0usize; 4];
        for (k, (slot, &c)) in cur.iter_mut().zip(&corners).enumerate() {
            *slot = mesh.push_vert_topo(BVert::new_uv(c, color, wgt, ring_uv(k, v_cur)), quad_corner_topo(ri + 1, k));
        }
        push_tube_strip(mesh, prev, cur, v_prev, v_cur, loop_for_step(ri + 1));
        prev = cur;
        v_prev = v_cur;
    }
    let um = 0.5 * (u0 + u1);
    let u_pad = 0.18 * (u1 - u0);
    let v_pad = 0.002 * (v_start - v_end).signum();
    mesh.push_quad_uv(
        prev,
        [
            [um - u_pad, v_prev],
            [um + u_pad, v_prev],
            [um + u_pad, v_prev - v_pad],
            [um - u_pad, v_prev - v_pad],
        ],
        loop_for_step(rings.len() + 1),
    );
}
