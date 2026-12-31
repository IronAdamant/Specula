//! Single-pose skinned POCS projection step (`HeadElasticCtx::step_pocs_pose`) with 4-ring
//! cushioned commissure-aware dental clearance, XPBD area gradients, and multi-directional strain caps.
#![forbid(unsafe_code)]

use super::pocs_pair_relax::PocsPairWorkspace;
use super::super::*;
use super::HeadElasticCtx;

/// Per-pose skinning, dental barrier, and sweep parameters for one POCS projection step.
pub(super) struct PocsPoseStep<'a> {
    pub(super) iter: usize,
    pub(super) scale_w: f64,
    pub(super) lin: &'a [D3],
    pub(super) v_aff: &'a [Affine3],
    pub(super) v_inv: &'a [Mat3],
    pub(super) teeth: &'a [LabialTri],
    pub(super) tmin: D3,
    pub(super) tmax: D3,
    pub(super) margin: f64,
    pub(super) do_dental: bool,
    pub(super) skip_commissure_dental: bool,
    pub(super) sub_passes: usize,
    pub(super) cap_passes: usize,
}

impl<'a> HeadElasticCtx<'a> {
    pub(super) fn step_pocs_pose(
        &self,
        ws: &mut PocsPairWorkspace<'_>,
        step: &PocsPoseStep<'_>,
        d_out: &mut [D3],
    ) {
        let (roi_verts, roi_edges, roi_tris, pad_verts, in_core, roi_seams, min_l0) = (
            ws.roi_verts, ws.roi_edges, ws.roi_tris, ws.pad_verts, ws.in_core, ws.roi_seams, ws.min_l0,
        );
        let (total_iters, cap_hi, cap_lo, max_disp, n_e) = (
            ws.total_iters, ws.cap_hi, ws.cap_lo, ws.max_disp, ws.roi_edges.len(),
        );
        let (q, posed_n, teeth_dp) = (&mut *ws.q, &mut *ws.posed_n, &mut *ws.teeth_dp);
        let PocsPoseStep {
            iter, scale_w, lin, v_aff, v_inv, teeth, tmin, tmax, margin,
            do_dental, skip_commissure_dental, sub_passes, cap_passes,
        } = *step;
        let eff_mob = |vi: usize| -> f64 { if in_core[vi] { self.mob[vi] } else { 0.0 } };
        let edge_w = |vi: usize, l0: f64, base_m: f64| -> f64 {
            let ml = min_l0[vi];
            let s_len = if ml.is_finite() && l0 > 1e-8 { (ml / l0).clamp(0.18, 1.0) } else { 1.0 };
            let oral_m = if self.is_oral_interior[vi] { 2.5 } else { 1.0 };
            base_m * oral_m * s_len
        };

        for &vi in pad_verts {
            let pm = add3(self.rest[vi], add3(lin[vi], scale3(d_out[vi], scale_w)));
            q[vi] = v_aff[vi].apply(pm);
        }
        if do_dental && !teeth.is_empty() {
            for &vi in roi_verts { posed_n[vi] = [0.0; 3]; teeth_dp[vi] = [0.0; 3]; }
            for &ti in roi_tris {
                let [a, b, c] = self.face_tris[ti];
                let n = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                posed_n[a] = add3(posed_n[a], n);
                posed_n[b] = add3(posed_n[b], n);
                posed_n[c] = add3(posed_n[c], n);
            }
            for &vi in roi_verts {
                if self.mob[vi] < 1e-4 || self.is_oral_interior[vi] || (self.rest[vi][1] - self.stom[1]).abs() > 0.068 * self.s {
                    continue;
                }
                let comm_w = if skip_commissure_dental {
                    let below_stom = 1.0 - ss(self.stom[1] - 0.0020 * self.s, self.stom[1] - 0.0006 * self.s, self.rest[vi][1]);
                    let not_corner = 1.0 - ss(0.014 * self.s, 0.020 * self.s, self.rest[vi][0].abs())
                        * ss(self.stom[1] - 0.006 * self.s, self.stom[1] - 0.003 * self.s, self.rest[vi][1]);
                    below_stom * not_corner
                } else {
                    1.0
                };
                if comm_w <= 1e-4 { continue; }
                let sn = unit3(posed_n[vi]);
                let n_w = if norm3(sn) > 0.5 { ss(-0.08, 0.14, sn[2]) } else { 1.0 };
                if n_w <= 1e-4 { continue; }
                let tp = dental_barrier::labial_teeth_push_barrier(q[vi], teeth, tmin, tmax, self.s, margin);
                teeth_dp[vi] = scale3(tp, n_w * comm_w);
            }
            let mut cushion = vec![[0.0; 3]; self.nv];
            for &vi in roi_verts { cushion[vi] = teeth_dp[vi]; }
            for _ in 0..4 {
                let prev = cushion.clone();
                for &vi in roi_verts {
                    if self.mob[vi] < 1e-4 || self.adj[vi].is_empty() { continue; }
                    if dot3(teeth_dp[vi], teeth_dp[vi]) > 1e-14 {
                        cushion[vi] = teeth_dp[vi];
                        continue;
                    }
                    let avg = self.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, prev[nb]));
                    let decay = if self.is_oral_interior[vi] {
                        0.80
                    } else if self.has_oral[vi] {
                        0.94
                    } else {
                        0.84
                    };
                    let bl = scale3(avg, decay / self.adj[vi].len() as f64);
                    if dot3(bl, bl) > dot3(prev[vi], prev[vi]) {
                        cushion[vi] = bl;
                    }
                }
            }
            for &vi in roi_verts {
                if self.mob[vi] < 1e-4 { continue; }
                let comm_w = if skip_commissure_dental {
                    let below_stom = 1.0 - ss(self.stom[1] - 0.0020 * self.s, self.stom[1] - 0.0006 * self.s, self.rest[vi][1]);
                    let not_corner = 1.0 - ss(0.014 * self.s, 0.020 * self.s, self.rest[vi][0].abs())
                        * ss(self.stom[1] - 0.006 * self.s, self.stom[1] - 0.003 * self.s, self.rest[vi][1]);
                    below_stom * not_corner
                } else {
                    1.0
                };
                if comm_w <= 1e-4 { continue; }
                let push = scale3(cushion[vi], 0.86 * comm_w);
                if dot3(push, push) > 1e-14 { q[vi] = add3(q[vi], push); }
            }
        }

        let min_area = 0.60;
        let max_stretch = 1.25;
        let short_thresh = 0.0010 * self.s;
        let min_comp = cap_lo.max(0.70);
        let do_hooke = iter + 14 < total_iters;
        for sub in 0..sub_passes {
            for &ti in roi_tris {
                let [a, b, c] = self.face_tris[ti];
                let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                if a0 <= 1e-10 { continue; }
                let (pa, pb, pc) = (q[a], q[b], q[c]);
                let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                let pn_len = norm3(pn);
                let u_area = 0.5 * pn_len;
                let ref_n = unit3(mul_m3(v_aff[a].cols, rest_n));
                let s_area = 0.5 * dot3(pn, ref_n);
                let target_area = min_area * a0;
                if u_area >= target_area && s_area >= -0.35 * a0 { continue; }
                if s_area < -0.35 * a0 || pn_len < 1e-10 {
                    let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                    for vi in [a, b, c] {
                        let wv = eff_mob(vi);
                        if wv >= 1e-4 {
                            let tgt = add3(cent, mul_m3(v_aff[a].cols, sub3(self.rest[vi], rest_cent)));
                            q[vi] = add3(q[vi], scale3(sub3(tgt, q[vi]), 0.38 * wv));
                        }
                    }
                } else {
                    let n_hat = scale3(pn, 1.0 / pn_len);
                    let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                    let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                    let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                    let (wa, wb, wc) = (eff_mob(a), eff_mob(b), eff_mob(c));
                    let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                    if denom > 1e-16 {
                        let lam = 0.70 * (target_area - u_area) / denom;
                        let cap = 0.28 * a0.sqrt();
                        for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                            if wi >= 1e-4 {
                                let mut dp = scale3(g, wi * lam);
                                let dm = norm3(dp);
                                if dm > cap { dp = scale3(dp, cap / dm); }
                                q[vi] = add3(q[vi], dp);
                            }
                        }
                    }
                }
            }
            for dir in 0..2 {
                let rev = (iter + sub + dir) % 2 == 1;
                for ei in 0..n_e {
                    let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                    let (mu, mv) = (eff_mob(u), eff_mob(v));
                    if mu + mv < 1e-6 { continue; }
                    let d = sub3(q[v], q[u]);
                    let l = norm3(d);
                    if l < 1e-8 { continue; }
                    let s_uv = l / l0;
                    let (target, relax) = if s_uv > max_stretch {
                        (max_stretch * l0, 0.94)
                    } else if s_uv < min_comp {
                        (min_comp * l0, 0.90)
                    } else if sub == 0 && dir == 0 && do_hooke && s_uv > 1.12 {
                        (1.12 * l0, 0.20)
                    } else if sub == 0 && dir == 0 && do_hooke && s_uv < 0.86 {
                        (0.86 * l0, 0.14)
                    } else {
                        continue;
                    };
                    let wu = edge_w(u, l0, mu);
                    let wv = edge_w(v, l0, mv);
                    let wsum = wu + wv;
                    let step = scale3(d, ((l - target) / l) * relax);
                    if self.on_mid[u] && !self.on_mid[v] {
                        q[u][1] += step[1] * (wu / wsum);
                        q[u][2] += step[2] * (wu / wsum);
                        q[v][0] -= step[0];
                        q[v][1] -= step[1] * (wv / wsum);
                        q[v][2] -= step[2] * (wv / wsum);
                    } else if self.on_mid[v] && !self.on_mid[u] {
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
            }
            let short_hi = cap_hi.min(1.29);
            for &(u, v, l0) in roi_edges {
                if l0 >= short_thresh { continue; }
                let (mu, mv) = (eff_mob(u), eff_mob(v));
                if mu + mv < 1e-6 { continue; }
                let d = sub3(q[v], q[u]);
                let l = norm3(d);
                if l < 1e-8 { continue; }
                let s_uv = l / l0;
                let target = if s_uv > short_hi { short_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                let wu = edge_w(u, l0, mu);
                let wv = edge_w(v, l0, mv);
                let wsum = wu + wv;
                let step = scale3(d, ((l - target) / l) * 0.90);
                q[u] = add3(q[u], scale3(step, wu / wsum));
                q[v] = sub3(q[v], scale3(step, wv / wsum));
            }
            Self::sync_seams_slice(roi_seams, q);
            for &vi in roi_verts {
                if self.on_mid[vi] {
                    q[vi][0] = 0.0;
                } else if self.rest[vi][0] > 1e-4 {
                    if let Some(vr) = self.mirror_of[vi] {
                        let (ql, qr) = (q[vi], q[vr]);
                        let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                        q[vi] = avg;
                        q[vr] = [-avg[0], avg[1], avg[2]];
                    }
                }
            }
        }

        for cp in 0..cap_passes {
            if cap_passes < 8 || cp + 1 < cap_passes {
                for &ti in roi_tris {
                    let [a, b, c] = self.face_tris[ti];
                    let (a0, _, _) = self.tri_rest[ti];
                    if a0 <= 1e-10 { continue; }
                    let (pa, pb, pc) = (q[a], q[b], q[c]);
                    let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                    let pn_len = norm3(pn);
                    let u_area = 0.5 * pn_len;
                    let target_area = if self.has_oral[a] || self.has_oral[b] || self.has_oral[c] {
                        if cap_passes >= 8 { 0.62 * a0 } else { 0.66 * a0 }
                    } else if cap_passes >= 8 {
                        0.58 * a0
                    } else {
                        0.62 * a0
                    };
                    if u_area >= target_area || pn_len < 1e-10 { continue; }
                    let n_hat = scale3(pn, 1.0 / pn_len);
                    let ga = scale3(cross3(n_hat, sub3(pc, pb)), 0.5);
                    let gb = scale3(cross3(n_hat, sub3(pa, pc)), 0.5);
                    let gc = scale3(cross3(n_hat, sub3(pb, pa)), 0.5);
                    let (wa, wb, wc) = (eff_mob(a), eff_mob(b), eff_mob(c));
                    let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                    if denom > 1e-16 {
                        let lam = 0.65 * (target_area - u_area) / denom;
                        let cap = 0.14 * a0.sqrt();
                        for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                            if wi >= 1e-4 {
                                let mut dp = scale3(g, wi * lam);
                                let dm = norm3(dp);
                                if dm > cap { dp = scale3(dp, cap / dm); }
                                q[vi] = add3(q[vi], dp);
                            }
                        }
                    }
                }
            }
            let dirs = if cap_passes >= 8 { 6 } else if cap_passes >= 4 { 4 } else { 2 };
            let short_hi = cap_hi.min(1.29);
            for dir in 0..dirs {
                let rev = (iter + cp + dir) % 2 == 1;
                for ei in 0..n_e {
                    let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                    let (mu, mv) = (eff_mob(u), eff_mob(v));
                    if mu + mv < 1e-6 { continue; }
                    let d = sub3(q[v], q[u]);
                    let l = norm3(d);
                    if l < 1e-8 { continue; }
                    let s_uv = l / l0;
                    let target = if s_uv > cap_hi { cap_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                    let wu = edge_w(u, l0, mu);
                    let wv = edge_w(v, l0, mv);
                    let wsum = wu + wv;
                    let step = scale3(d, ((l - target) / l) * 0.90);
                    if self.on_mid[u] && !self.on_mid[v] {
                        q[u][1] += step[1] * (wu / wsum); q[u][2] += step[2] * (wu / wsum);
                        q[v][0] -= step[0]; q[v][1] -= step[1] * (wv / wsum); q[v][2] -= step[2] * (wv / wsum);
                    } else if self.on_mid[v] && !self.on_mid[u] {
                        q[u][0] += step[0]; q[u][1] += step[1] * (wu / wsum); q[u][2] += step[2] * (wu / wsum);
                        q[v][1] -= step[1] * (wv / wsum); q[v][2] -= step[2] * (wv / wsum);
                    } else {
                        q[u] = add3(q[u], scale3(step, wu / wsum));
                        q[v] = sub3(q[v], scale3(step, wv / wsum));
                    }
                }
                Self::sync_seams_slice(roi_seams, q);
            }
            for sdir in 0..2 {
                let rev = (cp + sdir) % 2 == 1;
                for ei in 0..n_e {
                    let (u, v, l0) = roi_edges[if !rev { ei } else { n_e - 1 - ei }];
                    if l0 >= short_thresh { continue; }
                    let (mu, mv) = (eff_mob(u), eff_mob(v));
                    if mu + mv < 1e-6 { continue; }
                    let d = sub3(q[v], q[u]);
                    let l = norm3(d);
                    if l < 1e-8 { continue; }
                    let s_uv = l / l0;
                    let target = if s_uv > short_hi { short_hi * l0 } else if s_uv < cap_lo { cap_lo * l0 } else { continue };
                    let wu = edge_w(u, l0, mu);
                    let wv = edge_w(v, l0, mv);
                    let wsum = wu + wv;
                    let step = scale3(d, ((l - target) / l) * 0.90);
                    q[u] = add3(q[u], scale3(step, wu / wsum));
                    q[v] = sub3(q[v], scale3(step, wv / wsum));
                }
                Self::sync_seams_slice(roi_seams, q);
            }
            if margin > 0.0 && !teeth.is_empty() {
                for &vi in roi_verts {
                    if self.mob[vi] < 1e-4 || self.is_oral_interior[vi] || (self.rest[vi][1] - self.stom[1]).abs() > 0.068 * self.s {
                        continue;
                    }
                    if skip_commissure_dental {
                        let below_stom = 1.0 - ss(self.stom[1] - 0.0020 * self.s, self.stom[1] - 0.0006 * self.s, self.rest[vi][1]);
                        let not_corner = 1.0 - ss(0.014 * self.s, 0.020 * self.s, self.rest[vi][0].abs())
                            * ss(self.stom[1] - 0.006 * self.s, self.stom[1] - 0.003 * self.s, self.rest[vi][1]);
                        if below_stom * not_corner <= 0.10 { continue; }
                    }
                    let tp = dental_barrier::labial_teeth_push_barrier(q[vi], teeth, tmin, tmax, self.s, margin * 0.85);
                    if dot3(tp, tp) > 1e-16 {
                        q[vi] = add3(q[vi], scale3(tp, 0.85));
                    }
                }
                Self::sync_seams_slice(roi_seams, q);
            }
            for &vi in roi_verts {
                if self.on_mid[vi] {
                    q[vi][0] = 0.0;
                } else if self.rest[vi][0] > 1e-4 {
                    if let Some(vr) = self.mirror_of[vi] {
                        let (ql, qr) = (q[vi], q[vr]);
                        let avg = [0.5 * (ql[0] - qr[0]), 0.5 * (ql[1] + qr[1]), 0.5 * (ql[2] + qr[2])];
                        q[vi] = avg;
                        q[vr] = [-avg[0], avg[1], avg[2]];
                    }
                }
            }
        }

        let inv_sw = 1.0 / scale_w;
        for &vi in roi_verts {
            if self.mob[vi] < 1e-4 { continue; }
            let p_un = mul_m3(v_inv[vi], sub3(q[vi], v_aff[vi].t));
            let mut next = scale3(sub3(sub3(p_un, self.rest[vi]), lin[vi]), inv_sw);
            let mag = norm3(next);
            if mag > max_disp { next = scale3(next, max_disp / mag); }
            if self.on_mid[vi] { next[0] = 0.0; }
            d_out[vi] = next;
        }
        Self::sync_seams_slice(roi_seams, d_out);
        for &vi in roi_verts {
            if self.rest[vi][0] > 1e-4 {
                if let Some(vr) = self.mirror_of[vi] {
                    let (dl, dr) = (d_out[vi], d_out[vr]);
                    let avg = [0.5 * (dl[0] - dr[0]), 0.5 * (dl[1] + dr[1]), 0.5 * (dl[2] + dr[2])];
                    d_out[vi] = avg;
                    d_out[vr] = [-avg[0], avg[1], avg[2]];
                }
            }
        }
    }
}
