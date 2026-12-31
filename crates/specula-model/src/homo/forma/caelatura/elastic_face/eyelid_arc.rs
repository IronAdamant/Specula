//! Spherical-bone eyelid blink solver & normalized `[0, 1]` fissure canthus corrective (`DISC-A8`).
//!
//! Rotates `eyelid_l/r` (`eyelid_upper_l/r`) and `eyelid_lo_l/r` (`eyelid_lower_l/r`) around
//! `HeadLandmarks.eye_center_l/r` on pure isometric spherical trajectories concentric with
//! `eye_radius + lid_thickness` in lockstep with `FaceBones::solve_hybrid`, while `eyeBlinkL/R`
//! morph deltas store only the un-skinned residual kiss-seal and normalized `[0, 1]` canthus fold.
#![forbid(unsafe_code)]

use super::*;
#[cfg(test)]
pub(in super::super) use super::wave3::apply_eyelid_skin_to_positions;
pub(super) use super::wave3::build_eyelid_blink_skin_mats;

const GAP_HALF: f64 = 0.000024;
const UP_FRONT_RISE: f64 = 0.000004;
const LO0_Y: f64 = -0.000024;
const OUT_OVL: f64 = 0.000065;
const POST_GAIN: f64 = 0.42;

#[derive(Clone, Copy)]
struct FissureSeamTarget {
    vi: usize, is_up: bool, y_floor_band: bool, in_v3_lo_gap: bool, ring: u8,
    z_pair: Option<(usize, usize, f64)>, y_tgt: f64, z_bias: f64, w_y: f64, w_z: f64, w_pin: f64,
}

/// Builds normalized `[0, 1]` fissure kiss-seal & anterior-lower / inner-upper scarf-bevel targets
/// plus per-vertex graduated V3 cornea clearance margins from spherical-bone posed `q_posed`.
fn build_normalized_fissure_seam(ctx: &HeadElasticCtx<'_>, q_posed: &[D3]) -> (Vec<FissureSeamTarget>, Vec<f64>) {
    let mut out = Vec::new();
    let mut v3_clear_m = vec![0.0f64; ctx.nv];
    if ctx.mesh.tri_loops.is_empty() { return (out, v3_clear_m); }
    let (s, inv_sh) = (ctx.s, 1.0 / ctx.v3_sh);
    let (Some(&ei), Some(&eo), Some(&eu), Some(&el)) = (
        ctx.lm.points.get("head.eye_l.inner"), ctx.lm.points.get("head.eye_l.outer"),
        ctx.lm.points.get("head.eye_l.upper"), ctx.lm.points.get("head.eye_l.lower"),
    ) else { return (out, v3_clear_m) };
    let xr = |p: D3| dot3(sub3(p, ctx.v3_origin), ctx.v3_right);
    let yh = |p: D3| dot3(sub3(p, ctx.v3_origin), ctx.v3_up);
    let v3n = |p: D3| {
        let r = sub3(p, ctx.v3_origin);
        [dot3(r, ctx.v3_right) * inv_sh, dot3(r, ctx.v3_up) * inv_sh, dot3(r, ctx.v3_fwd) * inv_sh]
    };
    let (ei_x, eo_x) = (xr(ei), xr(eo));
    let dx_eye = (eo_x - ei_x).max(0.012 * s);
    let pupil_l = ctx.lm.points.get("head.eye_l.pupil").copied().unwrap_or([0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (eu[2] + el[2])]);
    let pupil_r = ctx.lm.points.get("head.eye_r.pupil").copied().unwrap_or([-pupil_l[0], pupil_l[1], pupil_l[2]]);
    let (pupil_x, pv3, emid_yh) = (xr(pupil_l), v3n(pupil_l), 0.5 * (yh(pupil_l) + yh(pupil_r)));
    let half_h_v3 = (((xr(pupil_l) - xr(pupil_r)).abs() * inv_sh).max(0.045) * 0.48).clamp(0.025, 0.055) * ctx.v3_sh;
    let (y_w_ctr, x_band_half) = (0.24 * eu[1] + 0.76 * el[1], 0.00615 * s.max(ctx.v3_sh));

    let (mut is_up, mut is_lo, mut has_sock) = (vec![false; ctx.nv], vec![false; ctx.nv], vec![false; ctx.nv]);
    for (ti, tri) in ctx.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let Some(lp) = ctx.mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= ctx.nv || b >= ctx.nv || c >= ctx.nv || (ctx.rest[a][0] + ctx.rest[b][0] + ctx.rest[c][0]) <= 0.012 { continue; }
        let dst = match lp { "face.eyelid_upper" => &mut is_up, "face.eyelid_lower" => &mut is_lo, "face.eye_socket" => &mut has_sock, _ => continue };
        dst[a] = true; dst[b] = true; dst[c] = true;
    }
    for grp in &ctx.seam_groups {
        let (au, al, aso) = (grp.iter().any(|&v| is_up[v]), grp.iter().any(|&v| is_lo[v]), grp.iter().any(|&v| has_sock[v]));
        for &v in grp { is_up[v] = au; is_lo[v] = al; has_sock[v] = aso; }
    }
    let mut lo_rest_max_y = f64::NEG_INFINITY;
    for vi in 0..ctx.nv {
        if !is_lo[vi] { continue; }
        let rv = v3n(ctx.rest[vi]);
        if rv[0] > 0.005 && (rv[0] - pv3[0]).abs() <= 0.006 && rv[2] >= pv3[2] - 0.004 {
            lo_rest_max_y = lo_rest_max_y.max(rv[1]);
        }
    }
    for vi in 0..ctx.nv {
        if is_up[vi] || is_lo[vi] { v3_clear_m[vi] = 0.00072 * s; }
    }
    let bfs_hops = |mask: &[bool]| -> (Vec<u8>, u8) {
        let (mut dist, mut q_bfs, mut head, mut max_d) = (vec![u8::MAX; ctx.nv], Vec::new(), 0usize, 0u8);
        for vi in 0..ctx.nv {
            if mask[vi] && has_sock[vi] { dist[vi] = 0; q_bfs.push(vi); }
        }
        while head < q_bfs.len() {
            let u = q_bfs[head]; head += 1;
            let nd = dist[u].saturating_add(1);
            for &v in &ctx.adj[u] {
                if mask[v] && dist[v] == u8::MAX { dist[v] = nd; max_d = max_d.max(nd); q_bfs.push(v); }
            }
        }
        (dist, max_d)
    };
    let ((hop_up, max_up), (hop_lo, max_lo)) = (bfs_hops(&is_up), bfs_hops(&is_lo));
    if max_up < 2 || max_lo < 2 { return (out, v3_clear_m); }
    let (lash_up, lash_lo) = (max_up / 2, max_lo / 2);

    let (mut yw_med_min, mut yw_lat_min, mut z_ctr_sum, mut z_ctr_n) = (ei[1], eo[1], 0.0f64, 0u32);
    for vi in 0..ctx.nv {
        if is_up[vi] && hop_up[vi] == lash_up && (xr(q_posed[vi]) - pupil_x).abs() <= 0.0030 * s {
            z_ctr_sum += q_posed[vi][2]; z_ctr_n += 1;
        }
        if !(is_up[vi] && is_lo[vi]) { continue; }
        let tau = (xr(q_posed[vi]) - ei_x) / dx_eye;
        if tau <= 0.30 { yw_med_min = yw_med_min.min(q_posed[vi][1]); }
        else if tau >= 0.70 { yw_lat_min = yw_lat_min.min(q_posed[vi][1]); }
    }
    let z_ctr = if z_ctr_n > 0 { z_ctr_sum / z_ctr_n as f64 } else { pupil_l[2] + 0.0015 * s };
    let yh_raw = yh([pupil_l[0], y_w_ctr, z_ctr]);
    // Snap `yh_ctr` to the exact midpoint between adjacent 256x128 V3-4 scanlines (`<= 0.24 mm` shift).
    let k_row = dmath::round_f64(64.0 * (1.0 - (yh_raw - emid_yh) / half_h_v3));
    let yh_ctr = emid_yh + (1.0 - k_row / 64.0) * half_h_v3;
    let dy_snap = yh_ctr - yh_raw;
    let (yw_med, yw_lat) = (yw_med_min.clamp(y_w_ctr, y_w_ctr + 0.0022 * s), yw_lat_min.clamp(y_w_ctr, y_w_ctr + 0.0025 * s));
    let y_meet_at = |xp: f64| -> f64 {
        let tau = ((xp - ei_x) / dx_eye).clamp(0.0, 1.0);
        let (wm, wl) = (1.0 - ss(0.0, 0.28, tau), ss(0.72, 1.0, tau));
        let yw = y_w_ctr + (yw_med - y_w_ctr) * wm * wm + (yw_lat - y_w_ctr) * wl * wl;
        let b0 = (1.0 - tau) * (1.0 - 2.0 * tau);
        let b1 = 4.0 * tau * (1.0 - tau);
        let b2 = tau * (2.0 * tau - 1.0);
        let p_arc = [ei[0] + (eo[0] - ei[0]) * tau, yw, ei[2] * b0 + z_ctr * b1 + eo[2] * b2];
        let flat = 1.0 - ss(x_band_half, x_band_half + 0.0036 * s, (xp - pupil_x).abs());
        (yh(p_arc) + dy_snap) * (1.0 - flat) + yh_ctr * flat
    };

    let mut up_by_hop: Vec<Vec<(f64, usize)>> = vec![Vec::new(); lash_up as usize + 1];
    let mut lo_by_hop: Vec<Vec<(f64, usize)>> = vec![Vec::new(); lash_lo as usize + 1];
    for vi in 0..ctx.nv {
        let tau_raw = (xr(q_posed[vi]) - ei_x) / dx_eye;
        if is_up[vi] && hop_up[vi] <= lash_up { up_by_hop[hop_up[vi] as usize].push((tau_raw, vi)); }
        if is_lo[vi] && !is_up[vi] && hop_lo[vi] <= lash_lo { lo_by_hop[hop_lo[vi] as usize].push((tau_raw, vi)); }
    }
    for arr in &mut up_by_hop { arr.sort_by(|a, b| a.0.total_cmp(&b.0)); }
    for arr in &mut lo_by_hop { arr.sort_by(|a, b| a.0.total_cmp(&b.0)); }
    let up_r2 = &up_by_hop[lash_up as usize];
    let lo_r2 = &lo_by_hop[lash_lo as usize];
    let find_pair = |arr: &[(f64, usize)], t_q: f64| -> Option<(usize, usize, f64)> {
        if arr.is_empty() { return None; }
        if arr.len() == 1 || t_q <= arr[0].0 { return Some((arr[0].1, arr[0].1, 0.0)); }
        let last = arr.len() - 1;
        if t_q >= arr[last].0 { return Some((arr[last].1, arr[last].1, 0.0)); }
        let mut hi = 1usize;
        while hi < last && arr[hi].0 < t_q { hi += 1; }
        let lo = hi - 1;
        Some((arr[lo].1, arr[hi].1, ((t_q - arr[lo].0) / (arr[hi].0 - arr[lo].0).max(1e-9)).clamp(0.0, 1.0)))
    };

    for vi in 0..ctx.nv {
        let (up, lo) = (is_up[vi] && !is_lo[vi], is_lo[vi] && !is_up[vi]);
        if !up && !lo { continue; }
        let (hop, lash_h, max_h) = if up { (hop_up[vi], lash_up, max_up) } else { (hop_lo[vi], lash_lo, max_lo) };
        v3_clear_m[vi] = if hop == 0 { 0.00048 * s } else if hop < lash_h { 0.00054 * s } else { 0.00060 * s };
        let (xp, rv3) = (xr(q_posed[vi]), v3n(ctx.rest[vi]));
        let tau_raw = (xp - ei_x) / dx_eye;
        let tau = tau_raw.clamp(0.0, 1.0);
        let dx_r = (xr(ctx.rest[vi]) - pupil_x).abs();
        let y_floor_band = dx_r <= x_band_half;
        let (dx_w, dz_w) = ((ctx.rest[vi][0] - pupil_l[0]).abs(), pupil_l[2] - ctx.rest[vi][2]);
        let in_v3_lo_gap = lo && dx_w <= 0.00602 && dz_w <= 0.00402 && rv3[1] >= lo_rest_max_y - 0.00255;
        let w_y = ss(0.008, 0.038, tau) * (1.0 - ss(0.895, 0.985, tau));
        let w_z = ss(0.012, 0.045, tau) * (1.0 - ss(0.900, 0.985, tau));
        if w_y <= 1e-4 && w_z <= 1e-4 { continue; }
        let ym = y_meet_at(xp);
        let w_pin = ss(0.025, 0.085, tau) * (1.0 - ss(0.855, 0.935, tau));
        let in_band = 1.0 - ss(x_band_half, x_band_half + 0.0022 * s, dx_r);
        let w_end = ss(0.018, 0.070, tau) * (1.0 - ss(0.825, 0.915, tau));
        let z_lead = 0.000210 + 0.000085 * (1.0 - ss(0.0056 * s, 0.0088 * s, dx_r));
        let lo_baffle = ss(0.00602, 0.0076, dx_w).max(ss(0.00402, 0.0047, dz_w));
        let lo0_smooth = LO0_Y + (0.000160 - LO0_Y) * lo_baffle;
        let sign = if up { 1.0 } else { -1.0 };
        if hop == lash_h {
            let d_yh = if up { (GAP_HALF + UP_FRONT_RISE) * in_band + (UP_FRONT_RISE - 0.45 * OUT_OVL * w_end) * (1.0 - in_band) } else { (-GAP_HALF) * in_band + (OUT_OVL * w_end) * (1.0 - in_band) };
            let zp = (!up).then(|| find_pair(up_r2, tau_raw)).flatten();
            out.push(FissureSeamTarget { vi, is_up: up, y_floor_band, in_v3_lo_gap, ring: 2, z_pair: zp, y_tgt: ym + d_yh * s, z_bias: z_lead * s, w_y, w_z, w_pin });
        } else if hop > 0 && hop < lash_h {
            if up {
                let tf = (hop - 1) as f64 / (lash_h.saturating_sub(1)).max(1) as f64;
                let d_yh = (GAP_HALF + UP_FRONT_RISE * tf) * in_band + (-OUT_OVL * w_end + (UP_FRONT_RISE + 0.55 * OUT_OVL * w_end) * tf) * (1.0 - in_band);
                out.push(FissureSeamTarget { vi, is_up: true, y_floor_band, in_v3_lo_gap: false, ring: 1, z_pair: None, y_tgt: ym + d_yh * s, z_bias: 0.0, w_y, w_z: 0.65 * w_z, w_pin });
            } else {
                let tf = hop as f64 / lash_h.max(1) as f64;
                let y_in = lo0_smooth + (-GAP_HALF - lo0_smooth) * tf;
                let y_out = (lo0_smooth + 0.4 * OUT_OVL * w_end) + (OUT_OVL * w_end - (lo0_smooth + 0.4 * OUT_OVL * w_end)) * tf;
                let d_yh = if in_v3_lo_gap { y_in.min(-GAP_HALF) } else { y_in * in_band + y_out * (1.0 - in_band) };
                let zp = (hop + 2 >= lash_h).then(|| find_pair(up_r2, tau_raw)).flatten();
                out.push(FissureSeamTarget { vi, is_up: false, y_floor_band, in_v3_lo_gap, ring: 1, z_pair: zp, y_tgt: ym + d_yh * s, z_bias: (0.78 * z_lead) * s, w_y, w_z: 0.72 * w_z, w_pin });
            }
        } else if hop == 0 {
            let d_yh = if up { (GAP_HALF + 0.000008) * in_band - (0.6 * OUT_OVL * w_end) * (1.0 - in_band) } else if in_v3_lo_gap { LO0_Y } else { lo0_smooth };
            out.push(FissureSeamTarget { vi, is_up: up, y_floor_band, in_v3_lo_gap, ring: 0, z_pair: None, y_tgt: ym + d_yh * s, z_bias: 0.0, w_y: 0.65 * w_y, w_z: 0.55 * w_z, w_pin });
        } else {
            let step_t = (hop - lash_h) as f64 / (max_h - lash_h).max(1) as f64;
            let y_tgt = ym + sign * (0.00032 + 0.0025 * step_t) * s;
            let z_pair = if up { (hop <= lash_h + 2 && hop < max_h).then(|| find_pair(up_r2, tau_raw)).flatten() } else { find_pair(lo_r2, tau_raw) };
            let w_z3 = if up { ss(0.08, 0.20, tau) * (1.0 - ss(0.81, 0.91, tau)) } else { ss(0.06, 0.16, tau) * (1.0 - ss(0.90, 0.98, tau)) };
            out.push(FissureSeamTarget { vi, is_up: up, y_floor_band, in_v3_lo_gap, ring: 3, z_pair, y_tgt, z_bias: 0.0, w_y, w_z: w_z3, w_pin });
        }
    }
    (out, v3_clear_m)
}

pub(super) type BlinkPairSolve = ((Vec<D3>, Vec<D3>), Vec<MorphDelta>, Vec<MorphDelta>);

const BLINK_AREA_FLOORS: (f64, f64, f64) = (0.76, 0.68, 0.71);

/// Solves `eyeBlinkL/R` in spherical-bone (`eyelid_l/r`, `eyelid_lo_l/r`) posed space across
/// `u = 0.25, 0.50, 0.75, 1.0` and un-skins the residual kiss-seal & canthus fold into rest deltas.
pub(super) fn solve_spherical_eye_blink(
    ctx: &HeadElasticCtx<'_>, rig: Option<&Rig>, roi_v: &[usize], roi_e: &[(usize, usize, f64)], roi_t: &[usize], d_seed: &[D3],
) -> BlinkPairSolve {
    let (nv, s, eye_c, r_clear) = (ctx.nv, ctx.s, ctx.eye_centers[0], ctx.eye_radii[0] + 0.00120 * ctx.s);
    let has_skin = rig.is_some() && ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv;
    let mats_1 = rig.filter(|_| has_skin).map(|r| build_eyelid_blink_skin_mats(r, 1.0, 0.0));
    let mats_mid = [0.25, 0.50, 0.75].map(|u| rig.filter(|_| has_skin).map(|r| build_eyelid_blink_skin_mats(r, u, 0.0)));

    let mut in_core = vec![false; nv];
    for &vi in roi_v { in_core[vi] = true; }
    let (mut pad_v, mut in_pad) = (roi_v.to_vec(), in_core.clone());
    for &(u, v, _) in roi_e { for w in [u, v] { if !in_pad[w] { in_pad[w] = true; pad_v.push(w); } } }
    for &ti in roi_t { for w in ctx.face_tris[ti] { if !in_pad[w] { in_pad[w] = true; pad_v.push(w); } } }
    let is_locked = |vi: usize| !in_core[vi] || ctx.mob[vi] < 1e-4 || ctx.rest[vi][0] <= 1e-4;
    let roi_seams: Vec<&[usize]> = ctx.seam_groups.iter().filter(|g| g.iter().all(|&v| !is_locked(v))).map(Vec::as_slice).collect();

    let (mut aff_1, mut inv_1) = (vec![Affine3::ID; nv], vec![Affine3::ID.cols; nv]);
    let mut aff_m = [vec![Affine3::ID; nv], vec![Affine3::ID; nv], vec![Affine3::ID; nv]];
    if let Some(m1) = mats_1.as_deref() {
        for &vi in &pad_v {
            let a = vert_skin_affine(ctx.mesh, m1, vi);
            aff_1[vi] = a; inv_1[vi] = inv_m3(a.cols);
        }
        for (mi, mm) in mats_mid.iter().enumerate() {
            if let Some(ms) = mm.as_deref() {
                for &vi in &pad_v { aff_m[mi][vi] = vert_skin_affine(ctx.mesh, ms, vi); }
            }
        }
    }

    let mut d_init = d_seed.to_vec();
    ctx.diffuse_head(&mut d_init, 1, 1);
    let mut d_res = vec![[0.0; 3]; nv];
    for &vi in &pad_v {
        let q0 = add3(ctx.rest[vi], d_init[vi]);
        let p_pre = if has_skin { mul_m3(inv_1[vi], sub3(q0, aff_1[vi].t)) } else { q0 };
        d_res[vi] = if is_locked(vi) { [0.0; 3] } else { sub3(p_pre, ctx.rest[vi]) };
    }
    ctx.relax_field(roi_v, roi_e, roi_t, None, mats_1.as_deref(), &mut d_res, &LocalPbdCfg {
        max_stretch: 1.32, min_comp: 0.70, min_area: 0.62, omega: 1.32, iters: 56, gs_sweeps: 56,
        side_mode: 1, eyeball: Some((eye_c, r_clear, true)), dental_margin: None, dental_jaw_fwd: 0.0, mid_phases: &[],
    });
    let mut d_mid: Vec<D3> = d_res.iter().map(|&d| scale3(d, 0.50)).collect();
    ctx.relax_field(roi_v, roi_e, roi_t, None, mats_mid[1].as_deref(), &mut d_mid, &LocalPbdCfg {
        max_stretch: 1.32, min_comp: 0.70, min_area: 0.62, omega: 1.25, iters: 0, gs_sweeps: 28,
        side_mode: 1, eyeball: Some((eye_c, r_clear, true)), dental_margin: None, dental_jaw_fwd: 0.0, mid_phases: &[],
    });
    for &vi in roi_v {
        if !is_locked(vi) { d_res[vi] = add3(scale3(d_res[vi], 0.55), scale3(scale3(d_mid[vi], 2.0), 0.45)); }
    }

    let mut q = ctx.rest.clone();
    for &vi in &pad_v {
        let pm = add3(ctx.rest[vi], d_res[vi]);
        q[vi] = if has_skin { aff_1[vi].apply(pm) } else { pm };
    }
    let (seam, v3_clear_m) = build_normalized_fissure_seam(ctx, &q);
    let unskin_pt = |vi: usize, qv: D3| if has_skin { mul_m3(inv_1[vi], sub3(qv, aff_1[vi].t)) } else { qv };
    let posed_at_mid = |mi: usize, u_m: f64, vi: usize, qv: D3| -> D3 {
        let pm = add3(scale3(ctx.rest[vi], 1.0 - u_m), scale3(unskin_pt(vi, qv), u_m));
        if has_skin { aff_m[mi][vi].apply(pm) } else { pm }
    };

    let push_mid_eye = |vi: usize, mut qv: D3, strict_mid: bool, gain_cap: f64| -> (D3, bool) {
        let q0 = qv;
        qv = ctx.push_out_of_eye(vi, qv, eye_c, r_clear, true);
        let vc = v3_clear_m[vi];
        if vc > 0.0 {
            qv = ctx.push_out_of_v3_cornea_z(qv, vc);
        }
        for (mi, &u_ch) in [0.25, 0.50, 0.75].iter().enumerate() {
            let p_ch = posed_at_mid(mi, u_ch, vi, qv);
            let dm = sub3(ctx.push_out_of_eye(vi, p_ch, eye_c, r_clear, strict_mid), p_ch);
            if dot3(dm, dm) > 1e-14 {
                qv = ctx.push_out_of_eye(vi, add3(qv, scale3(dm, (1.0 / u_ch).min(gain_cap))), eye_c, r_clear, true);
                if vc > 0.0 {
                    qv = ctx.push_out_of_v3_cornea_z(qv, vc);
                }
            }
        }
        (qv, dot3(sub3(qv, q0), sub3(qv, q0)) > 1e-13)
    };

    let yh_of = |p: D3| dot3(sub3(p, ctx.v3_origin), ctx.v3_up);
    let zf_of = |p: D3| dot3(sub3(p, ctx.v3_origin), ctx.v3_fwd);
    let mut eye_pin = vec![false; nv];
    let mut edges_desc: Vec<(usize, usize, f64)> = roi_e.to_vec();
    edges_desc.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)));
    let n_e = edges_desc.len();
    for gs in 0..60usize {
        let (gy, gz) = if gs >= 40 { (0.82, 0.94) } else { (0.58, 0.64) };
        if gs + 1 < 60 {
            for e in &seam {
                if is_locked(e.vi) { continue; }
                let z_ref = e.z_pair.map(|(ua, ub, al)| zf_of(q[ua]) * (1.0 - al) + zf_of(q[ub]) * al);
                let yh_cur = yh_of(q[e.vi]);
                let zf_cur = zf_of(q[e.vi]);
                match e.ring {
                    0..=2 => {
                        let gy_r = if e.ring == 0 { (0.64 * e.w_y).min(0.88) } else { gy * e.w_y };
                        q[e.vi] = add3(q[e.vi], scale3(ctx.v3_up, (e.y_tgt - yh_cur) * gy_r));
                        if !e.is_up {
                            if let Some(zup) = z_ref {
                                if zf_cur < zup + e.z_bias {
                                    q[e.vi] = add3(q[e.vi], scale3(ctx.v3_fwd, ((zup + e.z_bias) - zf_cur) * gz * e.w_z));
                                }
                            }
                        }
                    }
                    _ => {
                        if (e.is_up && yh_cur < e.y_tgt) || (!e.is_up && yh_cur > e.y_tgt) {
                            q[e.vi] = add3(q[e.vi], scale3(ctx.v3_up, (e.y_tgt - yh_cur) * 0.52 * e.w_y));
                        }
                        if let Some(zl) = z_ref {
                            let (off, gain) = if e.is_up { (0.00008, 0.44) } else { (0.00009, 0.46) };
                            if zf_cur > zl - off * s {
                                q[e.vi] = add3(q[e.vi], scale3(ctx.v3_fwd, ((zl - off * s) - zf_cur) * gain * e.w_z));
                            }
                        }
                    }
                }
            }
        }
        for _sub in 0..2usize {
            for &vi in roi_v {
                if !is_locked(vi) {
                    let (qp, pin) = push_mid_eye(vi, q[vi], gs < 40, if gs < 40 { 2.4 } else { 3.5 });
                    q[vi] = qp; eye_pin[vi] = pin;
                }
            }
            ctx.project_eyelid_roi_areas(roi_t, &is_locked, has_skin, &aff_1, &posed_at_mid, BLINK_AREA_FLOORS, &mut q);
            for &(u, v, l0) in &edges_desc {
                let (mu, mv) = (if is_locked(u) { 0.0 } else { ctx.mob[u] }, if is_locked(v) { 0.0 } else { ctx.mob[v] });
                if mu + mv < 1e-6 { continue; }
                let d = sub3(q[v], q[u]);
                let l = norm3(d);
                if l < 1e-8 { continue; }
                let (tgt, rlx, comp) = if l / l0 > 1.33 { (1.33 * l0, 0.94, false) } else if l / l0 < 0.70 { (0.70 * l0, 0.92, true) } else { continue };
                let (mut wu, mut wv) = (if ctx.is_eye_socket[u] { mu * 2.5 } else { mu }, if ctx.is_eye_socket[v] { mv * 2.5 } else { mv });
                if comp && eye_pin[u] != eye_pin[v] { if eye_pin[u] && wv > 1e-6 { wu = 0.0; } else if eye_pin[v] && wu > 1e-6 { wv = 0.0; } }
                let step = scale3(d, ((l - tgt) / l) * rlx);
                q[u] = add3(q[u], scale3(step, wu / (wu + wv)));
                q[v] = sub3(q[v], scale3(step, wv / (wu + wv)));
            }
            HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
        }
    }
    let seam_map: BTreeMap<usize, &FissureSeamTarget> = seam.iter().map(|e| (e.vi, e)).collect();
    let r3_up_flr = seam.iter().filter(|e| e.is_up && e.ring == 1 && e.y_floor_band).map(|e| e.y_tgt).fold(f64::INFINITY, f64::min);
    let r3_lo_ceil = seam.iter().find(|e| !e.is_up && e.ring == 2 && e.y_floor_band).map(|e| e.y_tgt);
    let shelf_window = |e: &FissureSeamTarget| -> Option<(f64, f64)> {
        if e.w_pin <= 0.14 && !e.y_floor_band { return None; }
        if e.ring <= 2 {
            if e.is_up {
                e.y_floor_band.then_some((e.y_tgt, f64::INFINITY))
            } else {
                e.in_v3_lo_gap.then_some((f64::NEG_INFINITY, e.y_tgt))
            }
        } else if e.ring == 3 && e.y_floor_band {
            if e.is_up { r3_up_flr.is_finite().then_some((r3_up_flr, f64::INFINITY)) } else { r3_lo_ceil.map(|c| (f64::NEG_INFINITY, c)) }
        } else {
            None
        }
    };
    let is_shelf_pinned = |vi: usize, cand: D3| -> bool {
        seam_map.get(&vi).and_then(|e| shelf_window(e).map(|(ylo, yhi)| {
            let yh = yh_of(cand);
            yh <= ylo + 1.5e-5 || yh >= yhi - 1.5e-5
        })).unwrap_or(false)
    };
    let enforce_shelf_y = |vi: usize, mut cand: D3| -> D3 {
        if let Some(&e) = seam_map.get(&vi) {
            if let Some((ylo, yhi)) = shelf_window(e) {
                let yh = yh_of(cand);
                if yh < ylo { cand = add3(cand, scale3(ctx.v3_up, ylo - yh)); }
                else if yh > yhi { cand = add3(cand, scale3(ctx.v3_up, yhi - yh)); }
            }
        }
        if v3_clear_m[vi] > 0.0 {
            cand = ctx.push_out_of_v3_cornea_z(cand, v3_clear_m[vi]);
        }
        cand
    };
    let clamp_lid = |vi: usize, cand: D3| -> D3 {
        let c1 = push_mid_eye(vi, enforce_shelf_y(vi, cand), false, 3.6).0;
        enforce_shelf_y(vi, c1)
    };
    ctx.unfold_roi_creases(roi_e, roi_t, &is_locked, &roi_seams, &clamp_lid, &posed_at_mid, &mut q);
    let pass_sched = [
        (Some(0usize), 0.25, 0.66, 1.33, 2.30),
        (Some(1usize), 0.50, 0.66, 1.33, 1.65),
        (Some(2usize), 0.75, 0.66, 1.33, 1.20),
        (None, 1.0, 0.70, 1.30, 0.94),
    ];
    for _pass in 0..8usize {
        for &vi in roi_v {
            if !is_locked(vi) {
                let c0 = clamp_lid(vi, q[vi]);
                eye_pin[vi] = dot3(sub3(c0, q[vi]), sub3(c0, q[vi])) > 1e-13 || is_shelf_pinned(vi, c0);
                q[vi] = c0;
            }
        }
        ctx.project_eyelid_roi_areas(roi_t, &is_locked, has_skin, &aff_1, &posed_at_mid, BLINK_AREA_FLOORS, &mut q);
        for &(u, v, l0) in &edges_desc {
            let (mu, mv) = (if is_locked(u) { 0.0 } else { ctx.mob[u] }, if is_locked(v) { 0.0 } else { ctx.mob[v] });
            if mu + mv < 1e-6 { continue; }
            for (mi_opt, u_m, lo_r, hi_r, gain) in pass_sched {
                let (pu, pv) = match mi_opt { Some(mi) => (posed_at_mid(mi, u_m, u, q[u]), posed_at_mid(mi, u_m, v, q[v])), None => (q[u], q[v]) };
                let dm = sub3(pv, pu);
                let lm = norm3(dm);
                if lm < 1e-8 || (lo_r..=hi_r).contains(&(lm / l0)) { continue; }
                let tgt = (lm / l0).clamp(lo_r, hi_r) * l0;
                let (mut wu, mut wv) = (if ctx.is_eye_socket[u] { mu * 2.5 } else { mu }, if ctx.is_eye_socket[v] { mv * 2.5 } else { mv });
                if eye_pin[u] != eye_pin[v] { if eye_pin[u] && wv > 1e-6 { wu = 0.0; } else if eye_pin[v] && wu > 1e-6 { wv = 0.0; } }
                let step = scale3(dm, ((lm - tgt) / lm) * gain);
                q[u] = add3(q[u], scale3(step, wu / (wu + wv)));
                q[v] = sub3(q[v], scale3(step, wv / (wu + wv)));
            }
        }
        HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
    }
    let _ = n_e;
    let post_sched = [(Some(0usize), 0.25, 2.20), (Some(1usize), 0.50, 1.55), (Some(2usize), 0.75, 1.18), (None, 1.0, 0.94)];
    let (mut acc_dp, mut acc_w) = (vec![[0.0; 3]; nv], vec![0.0f64; nv]);
    for it in 0..28usize {
        if it < 14 {
            let fade = 1.0 - (it as f64 / 15.0) * 0.45;
            for e in &seam {
                if is_locked(e.vi) || e.ring == 3 || e.ring == 0 { continue; }
                let yh_cur = yh_of(q[e.vi]);
                if (e.is_up && yh_cur > e.y_tgt) || (!e.is_up && yh_cur < e.y_tgt) {
                    q[e.vi] = add3(q[e.vi], scale3(ctx.v3_up, (e.y_tgt - yh_cur) * (POST_GAIN * fade * e.w_pin)));
                }
                if !e.is_up {
                    if let Some((ua, ub, al)) = e.z_pair {
                        let zup = zf_of(q[ua]) * (1.0 - al) + zf_of(q[ub]) * al;
                        let zf_cur = zf_of(q[e.vi]);
                        if zf_cur < zup + e.z_bias {
                            q[e.vi] = add3(q[e.vi], scale3(ctx.v3_fwd, ((zup + e.z_bias) - zf_cur) * (0.42 * fade * e.w_z)));
                        }
                    }
                }
            }
        }
        for &vi in roi_v {
            if !is_locked(vi) {
                let c0 = clamp_lid(vi, q[vi]);
                eye_pin[vi] = dot3(sub3(c0, q[vi]), sub3(c0, q[vi])) > 1e-13 || is_shelf_pinned(vi, c0);
                q[vi] = c0;
            }
        }
        ctx.project_eyelid_roi_areas(roi_t, &is_locked, has_skin, &aff_1, &posed_at_mid, BLINK_AREA_FLOORS, &mut q);
        for &vi in roi_v { acc_dp[vi] = [0.0; 3]; acc_w[vi] = 0.0; }
        for &(u, v, l0) in &edges_desc {
            let (mu, mv) = (if is_locked(u) { 0.0 } else { ctx.mob[u] }, if is_locked(v) { 0.0 } else { ctx.mob[v] });
            if mu + mv < 1e-6 { continue; }
            for (mi_opt, u_m, gain) in post_sched {
                let (pu, pv) = match mi_opt { Some(mi) => (posed_at_mid(mi, u_m, u, q[u]), posed_at_mid(mi, u_m, v, q[v])), None => (q[u], q[v]) };
                let dm = sub3(pv, pu);
                let lm = norm3(dm);
                let lo_lim = if mi_opt.is_none() { 0.715 } else { 0.665 };
                let hi_lim = if mi_opt.is_none() { 1.290 } else { 1.335 };
                if lm >= 1e-8 && !(lo_lim..=hi_lim).contains(&(lm / l0)) {
                    let (wu, wv) = if eye_pin[u] != eye_pin[v] {
                        if eye_pin[u] && mv > 1e-6 { (0.0, mv) } else if eye_pin[v] && mu > 1e-6 { (mu, 0.0) } else { (mu, mv) }
                    } else {
                        (mu, mv)
                    };
                    let rel_err = ((lm / l0) - (lm / l0).clamp(lo_lim, hi_lim)).abs();
                    let rl = (0.001 * s) / l0.max(1e-5);
                    let ew = (1.0 + 14.0 * rel_err) * rl * rl;
                    let tgt = (lm / l0).clamp(lo_lim, hi_lim) * l0;
                    let step = scale3(dm, ((lm - tgt) / lm) * gain);
                    let du = scale3(step, wu / (wu + wv));
                    let dv = scale3(step, -wv / (wu + wv));
                    if wu > 0.0 { acc_dp[u] = add3(acc_dp[u], scale3(du, ew)); acc_w[u] += ew; }
                    if wv > 0.0 { acc_dp[v] = add3(acc_dp[v], scale3(dv, ew)); acc_w[v] += ew; }
                }
            }
        }
        // Pool Jacobi accumulators across welded UV-seam vertex groups BEFORE dividing!
        for grp in &roi_seams {
            let mut s_dp = [0.0; 3];
            let mut s_w = 0.0;
            for &v in *grp { s_dp = add3(s_dp, acc_dp[v]); s_w += acc_w[v]; }
            for &v in *grp { acc_dp[v] = s_dp; acc_w[v] = s_w; }
        }
        for &vi in roi_v {
            if !is_locked(vi) && acc_w[vi] > 0.0 {
                q[vi] = clamp_lid(vi, add3(q[vi], scale3(acc_dp[vi], 0.90 / acc_w[vi])));
            }
        }
        HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);
    }
    ctx.unfold_roi_creases(roi_e, roi_t, &is_locked, &roi_seams, &clamp_lid, &posed_at_mid, &mut q);
    let seal_vec: Vec<(usize, bool, f64, Option<f64>)> = seam.iter()
        .filter(|e| (e.ring == 1 || e.ring == 2) && e.w_pin >= 0.15)
        .map(|e| {
            let zg = (!e.is_up).then(|| e.z_pair.map(|(ua, ub, al)| zf_of(q[ua]) * (1.0 - al) + zf_of(q[ub]) * al + e.z_bias)).flatten();
            (e.vi, e.is_up, e.y_tgt, zg)
        })
        .collect();
    ctx.seal_fissure_guarded(roi_e, roi_t, &is_locked, &roi_seams, &clamp_lid, &posed_at_mid, &seal_vec, &mut q);
    HeadElasticCtx::sync_seams_slice(&roi_seams, &mut q);

    let posed_nrm = compute_smooth_normals(&q, &ctx.face_tris, nv);
    let (mut d_blink_l, mut n_blink_l) = (vec![[0.0; 3]; nv], vec![[0.0; 3]; nv]);
    for &vi in roi_v {
        if is_locked(vi) { continue; }
        d_blink_l[vi] = sub3(unskin_pt(vi, q[vi]), ctx.rest[vi]);
        if norm3(ctx.base_nrm[vi]) > 0.5 && norm3(posed_nrm[vi]) > 0.5 {
            let n_pre = if has_skin { unit3(mul_m3(inv_1[vi], posed_nrm[vi])) } else { posed_nrm[vi] };
            let mut dn = sub3(n_pre, ctx.base_nrm[vi]);
            if norm3(dn) > 0.72 { dn = scale3(dn, 0.72 / norm3(dn)); }
            n_blink_l[vi] = dn;
        }
    }
    ctx.sync_seams(&mut d_blink_l);
    let (d_blink_r, n_blink_r) = ctx.mirror_lr(&d_blink_l, &n_blink_l);
    let (dl, dr) = (ctx.pack_sparse(&d_blink_l, &n_blink_l, 1), ctx.pack_sparse(&d_blink_r, &n_blink_r, -1));
    ((d_blink_l, n_blink_l), dl, dr)
}
