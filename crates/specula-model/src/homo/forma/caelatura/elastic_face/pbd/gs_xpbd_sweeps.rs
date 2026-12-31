//! Coupled alternating Gauss-Seidel edge-strain + XPBD altitude-gradient triangle-area sweeps,
//! micro-area polish, bidirectional short-edge clamping, and un-skinned writeback.
#![forbid(unsafe_code)]

use super::super::*;
use super::{HeadElasticCtx, LocalPbdCfg};

/// Pre-allocated ROI buffers and skinning state shared across coupled GS-XPBD sweeps.
pub(super) struct GsSweepWorkspace<'a> {
    pub(super) roi_verts: &'a [usize],
    pub(super) roi_edges: &'a [(usize, usize, f64)],
    pub(super) roi_tris: &'a [usize],
    pub(super) pad_verts: &'a [usize],
    pub(super) roi_seams: &'a [&'a [usize]],
    pub(super) is_locked: &'a dyn Fn(usize) -> bool,
    pub(super) base_lin: Option<&'a [D3]>,
    pub(super) has_skin: bool,
    pub(super) v_aff: &'a [Affine3],
    pub(super) v_inv: &'a [Mat3],
    pub(super) labial_teeth: &'a [dental_barrier::LabialTri],
    pub(super) tmin: D3,
    pub(super) tmax: D3,
    pub(super) max_disp: f64,
    pub(super) cfg: &'a LocalPbdCfg,
    pub(super) q: &'a mut [D3],
    pub(super) posed_n: &'a mut [D3],
    pub(super) teeth_dp: &'a mut [D3],
}

impl<'a> HeadElasticCtx<'a> {
    pub(super) fn run_gs_xpbd_sweeps(&self, ws: &mut GsSweepWorkspace<'_>, disp: &mut [D3]) {
        let (roi_verts, roi_edges, roi_tris, pad_verts, roi_seams, is_locked, base_lin) = (
            ws.roi_verts, ws.roi_edges, ws.roi_tris, ws.pad_verts, ws.roi_seams, ws.is_locked, ws.base_lin,
        );
        let (has_skin, v_aff, v_inv, labial_teeth, tmin, tmax, max_disp, cfg) = (
            ws.has_skin, ws.v_aff, ws.v_inv, ws.labial_teeth, ws.tmin, ws.tmax, ws.max_disp, ws.cfg,
        );
        let (q, posed_n, teeth_dp) = (&mut *ws.q, &mut *ws.posed_n, &mut *ws.teeth_dp);

        for &vi in pad_verts {
            let p_m = add3(self.rest[vi], match base_lin {
                Some(lin) => add3(lin[vi], disp[vi]),
                None => disp[vi],
            });
            q[vi] = if has_skin { v_aff[vi].apply(p_m) } else { p_m };
        }
        let s_min = if cfg.eyeball.is_some() { 0.30 } else { -0.35 };
        let n_e = roi_edges.len();
        let gs_n = if n_e > 4000 { (cfg.gs_sweeps * 4) / 3 } else { cfg.gs_sweeps };
        let sub_passes = if gs_n >= 72 { 3usize } else { 2usize };
        let hooke_stop = if cfg.iters == 0 && cfg.omega == 0.0 {
            0
        } else if cfg.dental_margin.is_some() {
            gs_n.saturating_sub(10)
        } else {
            gs_n
        };
        for gs in 0..gs_n {
            // Keep dental barrier active across 100% of GS sweeps (`DISC-A5`).
            let do_dental = cfg.dental_margin.is_some() && (gs % 4 == 0 || gs + 6 >= gs_n);
            if do_dental {
                if let Some(margin) = cfg.dental_margin {
                    dental_barrier::project_dental_barrier_roi(
                        self, roi_verts, roi_tris, is_locked, labial_teeth, tmin, tmax,
                        margin * 1.08, 0.90, cfg.side_mode == 0, q, posed_n, teeth_dp,
                    );
                }
            }
            for sub in 0..sub_passes {
                for &ti in roi_tris {
                    let [a, b, c] = self.face_tris[ti];
                    let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                    if a0 <= 1e-10 { continue; }
                    let (pa, pb, pc) = (q[a], q[b], q[c]);
                    let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                    let pn_len = norm3(pn);
                    let u_area = 0.5 * pn_len;
                    let ref_n = if has_skin { unit3(mul_m3(v_aff[a].cols, rest_n)) } else { rest_n };
                    let s_area = 0.5 * dot3(pn, ref_n);
                    let target_area = cfg.min_area * a0;
                    if u_area >= target_area && s_area >= s_min * a0 { continue; }
                    if s_area < s_min * a0 || pn_len < 1e-10 {
                        let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                        for vi in [a, b, c] {
                            if !is_locked(vi) {
                                let off = sub3(self.rest[vi], rest_cent);
                                let tgt = add3(cent, if has_skin { mul_m3(v_aff[a].cols, off) } else { off });
                                q[vi] = add3(q[vi], scale3(sub3(tgt, q[vi]), 0.40 * self.mob[vi]));
                            }
                        }
                    } else {
                        let n_hat = scale3(pn, 1.0 / pn_len);
                        let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                        let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                        let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                        let wa = if is_locked(a) { 0.0 } else { self.mob[a] };
                        let wb = if is_locked(b) { 0.0 } else { self.mob[b] };
                        let wc = if is_locked(c) { 0.0 } else { self.mob[c] };
                        let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                        if denom > 1e-16 {
                            let lam = 0.72 * (target_area - u_area) / denom;
                            let cap = 0.36 * a0.sqrt();
                            for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                if wi > 0.0 {
                                    let mut dp = scale3(g, wi * lam);
                                    let dm = norm3(dp);
                                    if dm > cap { dp = scale3(dp, cap / dm); }
                                    q[vi] = add3(q[vi], dp);
                                }
                            }
                        }
                    }
                }
                let rev = (gs + sub) % 2 == 1;
                for ei in 0..n_e {
                    let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                    let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                    let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                    let msum = mu + mv;
                    if msum < 1e-6 { continue; }
                    let d = sub3(q[v], q[u]);
                    let l = norm3(d);
                    if l < 1e-8 { continue; }
                    let s_uv = l / l0;
                    let (target, relax) = if s_uv > cfg.max_stretch {
                        (cfg.max_stretch * l0, 0.94)
                    } else if s_uv < cfg.min_comp {
                        (cfg.min_comp * l0, 0.90)
                    } else if sub == 0 && gs < hooke_stop && s_uv > 1.12 {
                        (1.12 * l0, 0.22)
                    } else if sub == 0 && gs < hooke_stop && s_uv < 0.86 {
                        (0.86 * l0, 0.14)
                    } else {
                        continue;
                    };
                    let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                    let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                    let wsum = wu + wv;
                    let step = scale3(d, ((l - target) / l) * relax);
                    if cfg.side_mode == 0 && self.on_mid[u] && !self.on_mid[v] {
                        q[u][1] += step[1] * (wu / wsum);
                        q[u][2] += step[2] * (wu / wsum);
                        q[v][0] -= step[0];
                        q[v][1] -= step[1] * (wv / wsum);
                        q[v][2] -= step[2] * (wv / wsum);
                    } else if cfg.side_mode == 0 && self.on_mid[v] && !self.on_mid[u] {
                        q[u][0] += step[0];
                        q[u][1] += step[1] * (wu / wsum);
                        q[u][2] += step[2] * (wu / wsum);
                        q[v][1] -= step[1] * (wv / wsum);
                        q[v][2] -= step[2] * (wv / wsum);
                    } else {
                        q[u] = add3(q[u], scale3(step, wu / wsum));
                        q[v] = sub3(q[v], scale3(step, wv / wsum));
                    }
                }
                Self::sync_seams_slice(roi_seams, q);
                if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                    for &vi in roi_verts {
                        if is_locked(vi) { continue; }
                        q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                        if !has_skin {
                            for &u_ch in &[0.50f64, 0.25f64, 0.75f64] {
                                let p_ch = add3(scale3(self.rest[vi], 1.0 - u_ch), scale3(q[vi], u_ch));
                                let p_ok = self.push_out_of_eye(vi, p_ch, eye_c, r_clear, strict);
                                let dm = sub3(p_ok, p_ch);
                                if dot3(dm, dm) > 1e-14 {
                                    q[vi] = add3(q[vi], scale3(dm, (1.0 / u_ch).min(2.4)));
                                }
                            }
                        }
                    }
                }
            }
            if gs + 1 == gs_n {
                for _mp in 0..3usize {
                    for &ti in roi_tris {
                        let [a, b, c] = self.face_tris[ti];
                        let (a0, _, _) = self.tri_rest[ti];
                        if a0 <= 1e-10 { continue; }
                        let (pa, pb, pc) = (q[a], q[b], q[c]);
                        let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                        let pn_len = norm3(pn);
                        let u_area = 0.5 * pn_len;
                        let target_area = (cfg.min_area * 0.96) * a0;
                        if u_area >= target_area || pn_len < 1e-10 { continue; }
                        let n_hat = scale3(pn, 1.0 / pn_len);
                        let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                        let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                        let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                        let wa = if is_locked(a) { 0.0 } else { self.mob[a] };
                        let wb = if is_locked(b) { 0.0 } else { self.mob[b] };
                        let wc = if is_locked(c) { 0.0 } else { self.mob[c] };
                        let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                        if denom > 1e-16 {
                            let lam = 0.65 * (target_area - u_area) / denom;
                            let cap = 0.16 * a0.sqrt();
                            for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                if wi > 0.0 {
                                    let mut dp = scale3(g, wi * lam);
                                    let dm = norm3(dp);
                                    if dm > cap { dp = scale3(dp, cap / dm); }
                                    q[vi] = add3(q[vi], dp);
                                }
                            }
                        }
                    }
                    let cap_hi = (cfg.max_stretch * 1.06).min(1.42);
                    let cap_lo = if cfg.min_comp < 0.60 { cfg.min_comp } else { (cfg.min_comp * 0.94).max(0.60) };
                    for &(u, v, l0) in roi_edges {
                        let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                        let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                        if mu + mv < 1e-6 { continue; }
                        let d = sub3(q[v], q[u]);
                        let l = norm3(d);
                        if l < 1e-8 { continue; }
                        let s_uv = l / l0;
                        let target = if s_uv > cap_hi { cap_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                        let step = scale3(d, ((l - target) / l) * 0.85);
                        let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                        let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                        let wsum = wu + wv;
                        q[u] = add3(q[u], scale3(step, wu / wsum));
                        q[v] = sub3(q[v], scale3(step, wv / wsum));
                    }
                    if let Some(margin) = cfg.dental_margin {
                        dental_barrier::project_dental_barrier_roi(
                            self, roi_verts, roi_tris, is_locked, labial_teeth, tmin, tmax,
                            margin, 0.94, cfg.side_mode == 0, q, posed_n, teeth_dp,
                        );
                    }
                    Self::sync_seams_slice(roi_seams, q);
                    if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                        for &vi in roi_verts {
                            if is_locked(vi) { continue; }
                            q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                            if !has_skin {
                                for &u_ch in &[0.50f64, 0.25f64, 0.75f64] {
                                    let p_ch = add3(scale3(self.rest[vi], 1.0 - u_ch), scale3(q[vi], u_ch));
                                    let p_ok = self.push_out_of_eye(vi, p_ch, eye_c, r_clear, strict);
                                    let dm = sub3(p_ok, p_ch);
                                    if dot3(dm, dm) > 1e-14 {
                                        q[vi] = add3(q[vi], scale3(dm, (1.0 / u_ch).min(2.4)));
                                    }
                                }
                            }
                        }
                    }
                }
                // Final seam-convergent edge-strain polish with dental barrier active (`DISC-A5`).
                if cfg.eyeball.is_none() && cfg.gs_sweeps >= 72 {
                    let cap_hi = (cfg.max_stretch * 1.03).min(1.36);
                    let cap_lo = if cfg.min_comp < 0.58 { cfg.min_comp } else { (cfg.min_comp * 0.94).max(0.58) };
                    for ep in 0..16usize {
                        let rev = ep % 2 == 1;
                        for ei in 0..n_e {
                            let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                            let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                            let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                            if mu + mv < 1e-6 { continue; }
                            let d = sub3(q[v], q[u]);
                            let l = norm3(d);
                            if l < 1e-8 { continue; }
                            let s_uv = l / l0;
                            let target = if s_uv > cap_hi { cap_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                            let step = scale3(d, ((l - target) / l) * 0.92);
                            let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                            let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                            let wsum = wu + wv;
                            q[u] = add3(q[u], scale3(step, wu / wsum));
                            q[v] = sub3(q[v], scale3(step, wv / wsum));
                        }
                        if let Some(margin) = cfg.dental_margin {
                            dental_barrier::project_dental_barrier_roi(
                                self, roi_verts, roi_tris, is_locked, labial_teeth, tmin, tmax,
                                margin, 0.95, cfg.side_mode == 0, q, posed_n, teeth_dp,
                            );
                        }
                        Self::sync_seams_slice(roi_seams, q);
                    }
                    let short_hi = cap_hi.min(1.32);
                    for _sp in 0..10usize {
                        for &(u, v, l0) in roi_edges {
                            if l0 >= 0.0014 * self.s { continue; }
                            let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                            let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                            if mu + mv < 1e-6 { continue; }
                            let d = sub3(q[v], q[u]);
                            let l = norm3(d);
                            if l < 1e-8 || l <= short_hi * l0 { continue; }
                            let step = scale3(d, ((l - short_hi * l0) / l) * 0.85);
                            let wu = if self.is_oral_interior[u] || self.is_eye_socket[u] { mu * 2.5 } else { mu };
                            let wv = if self.is_oral_interior[v] || self.is_eye_socket[v] { mv * 2.5 } else { mv };
                            let wsum = wu + wv;
                            q[u] = add3(q[u], scale3(step, wu / wsum));
                            q[v] = sub3(q[v], scale3(step, wv / wsum));
                        }
                        if let Some(margin) = cfg.dental_margin {
                            dental_barrier::project_dental_barrier_roi(
                                self, roi_verts, roi_tris, is_locked, labial_teeth, tmin, tmax,
                                margin, 0.96, cfg.side_mode == 0, q, posed_n, teeth_dp,
                            );
                        }
                        Self::sync_seams_slice(roi_seams, q);
                    }
                }
            }
            if cfg.eyeball.is_none() {
                Self::sync_seams_slice(roi_seams, q);
            }
            if cfg.side_mode == 0 {
                for &vi in roi_verts {
                    if self.on_mid[vi] {
                        q[vi][0] = 0.0;
                    } else if self.rest[vi][0] > 1e-4 {
                        if let Some(vr) = self.mirror_of[vi] {
                            let ql = q[vi];
                            let qr = q[vr];
                            let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                            q[vi] = avg;
                            q[vr] = [-avg[0], avg[1], avg[2]];
                        }
                    }
                }
            }
        }
        for &vi in roi_verts {
            if is_locked(vi) { continue; }
            let p_unskinned = if has_skin {
                mul_m3(v_inv[vi], sub3(q[vi], v_aff[vi].t))
            } else {
                q[vi]
            };
            let mut next = match base_lin {
                Some(lin) => sub3(sub3(p_unskinned, self.rest[vi]), lin[vi]),
                None => sub3(p_unskinned, self.rest[vi]),
            };
            let mag = norm3(next);
            if mag > max_disp { next = scale3(next, max_disp / mag); }
            if cfg.side_mode == 0 && self.on_mid[vi] { next[0] = 0.0; }
            disp[vi] = next;
        }
        Self::sync_seams_slice(roi_seams, disp);
    }
}
