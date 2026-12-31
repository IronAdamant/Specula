//! Local-space elastic PBD configuration (`LocalPbdCfg`) and multi-phase Jacobi relaxation
//! (`HeadElasticCtx::relax_field`), handing off to coupled GS-XPBD sweeps (`gs_xpbd_sweeps`).
#![forbid(unsafe_code)]

use super::gs_xpbd_sweeps::GsSweepWorkspace;
use super::super::*;
use super::HeadElasticCtx;

/// Local-space rest-pose elastic PBD configuration for one atomic shape or corrective pose.
pub(in super::super) struct LocalPbdCfg {
    pub(in super::super) max_stretch: f64,
    pub(in super::super) min_comp: f64,
    pub(in super::super) min_area: f64,
    pub(in super::super) omega: f64,
    pub(in super::super) iters: usize,
    /// Number of coupled alternating Gauss-Seidel edge + XPBD altitude-gradient area sweeps.
    pub(in super::super) gs_sweeps: usize,
    /// `0` = center-symmetric (lock `dx=0` on midline), `1` = left-only (`x <= 0` locked to 0),
    /// `-1` = right-only (`x >= 0` locked to 0), `2` = asymmetric unconstrained (e.g. `jawLeft`).
    pub(in super::super) side_mode: i8,
    /// Optional eyeball sphere `(center, r_clear, strict)` enforced across `u = 0.25, 0.5, 0.75, 1.0`.
    pub(in super::super) eyeball: Option<(D3, f64, bool)>,
    /// Optional dental clearance margin (metres) enforced against labial teeth & dental arches.
    pub(in super::super) dental_margin: Option<f64>,
    /// Optional mandibular `jawForward` advance weight (`0.1375` for pucker, `0.25` for funnel).
    pub(in super::super) dental_jaw_fwd: f64,
    /// Optional multi-phase weights `(u_phase, corr_factor)` for nonlinear corrective coupling.
    pub(in super::super) mid_phases: &'static [(f64, f64)],
}

impl<'a> HeadElasticCtx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn relax_field(
        &self,
        roi_verts: &[usize],
        roi_edges: &[(usize, usize, f64)],
        roi_tris: &[usize],
        base_lin: Option<&[D3]>,
        skin_mats: Option<&[Affine3]>,
        disp: &mut [D3],
        cfg: &LocalPbdCfg,
    ) {
        if roi_verts.is_empty() || (cfg.iters == 0 && cfg.gs_sweeps == 0) { return; }
        let mut q = vec![[0.0; 3]; self.nv];
        let mut corr = vec![[0.0; 3]; self.nv];
        let mut w_acc = vec![0.0; self.nv];
        let mut teeth_dp = vec![[0.0; 3]; self.nv];
        let mut posed_n = vec![[0.0; 3]; self.nv];
        let mut in_roi = vec![false; self.nv];
        for &vi in roi_verts { in_roi[vi] = true; }
        let in_core = in_roi.clone();
        let mut pad_verts: Vec<usize> = roi_verts.to_vec();
        for &(u, v, _) in roi_edges {
            if !in_roi[u] { in_roi[u] = true; pad_verts.push(u); }
            if !in_roi[v] { in_roi[v] = true; pad_verts.push(v); }
        }
        for &ti in roi_tris {
            for vi in self.face_tris[ti] {
                if !in_roi[vi] { in_roi[vi] = true; pad_verts.push(vi); }
            }
        }
        let has_skin = skin_mats.is_some()
            && self.mesh.joints.len() == self.nv
            && self.mesh.weights.len() == self.nv;
        let mut v_aff = vec![Affine3::ID; self.nv];
        let mut v_inv = vec![Affine3::ID.cols; self.nv];
        if let Some(mats) = skin_mats {
            if has_skin {
                for &vi in &pad_verts {
                    let a = vert_skin_affine(self.mesh, mats, vi);
                    v_aff[vi] = a;
                    v_inv[vi] = inv_m3(a.cols);
                }
            }
        }
        let posed_teeth_storage = if cfg.dental_margin.is_some() && (has_skin || cfg.dental_jaw_fwd.abs() > 1e-6) {
            Some(dental_barrier::collect_posed_labial_teeth_ext(
                self.mesh,
                skin_mats,
                self.rig,
                self.s,
                cfg.dental_jaw_fwd,
            ))
        } else {
            None
        };
        let (labial_teeth, tmin, tmax): (&[dental_barrier::LabialTri], D3, D3) = match posed_teeth_storage.as_ref() {
            Some((t, lo, hi)) => (t.as_slice(), *lo, *hi),
            None => (self.labial_teeth.as_slice(), self.tmin, self.tmax),
        };
        let max_disp = if has_skin { 0.050 * self.s } else { 0.036 * self.s };
        let is_locked = |vi: usize| -> bool {
            if !in_core[vi] || self.mob[vi] < 1e-4 { return true; }
            match cfg.side_mode {
                1 => self.rest[vi][0] <= 1e-4,
                -1 => self.rest[vi][0] >= -1e-4,
                _ => false,
            }
        };
        let roi_seams: Vec<&[usize]> = self.seam_groups.iter()
            .filter(|g| g.iter().all(|&v| !is_locked(v)))
            .map(|g| g.as_slice())
            .collect();

        let project_phase = |u_ph: f64, alpha_c: f64, pull: f64, dental_gain: f64, disp: &mut [D3],
                             q: &mut [D3], corr: &mut [D3], w_acc: &mut [f64], teeth_dp: &mut [D3], posed_n: &mut [D3]| {
            let eff_scale = if base_lin.is_some() { alpha_c } else { u_ph };
            if eff_scale < 1e-4 { return; }
            for &vi in &pad_verts {
                let d_tot = match base_lin {
                    Some(lin) => add3(scale3(lin[vi], u_ph), scale3(disp[vi], alpha_c)),
                    None => scale3(disp[vi], u_ph),
                };
                let p_m = add3(self.rest[vi], d_tot);
                q[vi] = if has_skin { v_aff[vi].apply(p_m) } else { p_m };
                corr[vi] = [0.0; 3];
                w_acc[vi] = 0.0;
            }

            if let Some(margin) = cfg.dental_margin {
                dental_barrier::project_dental_barrier_roi(
                    self, roi_verts, roi_tris, &is_locked, labial_teeth, tmin, tmax,
                    margin, dental_gain, cfg.side_mode == 0, q, posed_n, teeth_dp,
                );
            }

            if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                for &vi in roi_verts {
                    if is_locked(vi) { continue; }
                    q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                }
            }

            for &(u, v, l0) in roi_edges {
                let mu = if is_locked(u) { 0.0 } else { self.mob[u] };
                let mv = if is_locked(v) { 0.0 } else { self.mob[v] };
                let msum = mu + mv;
                if msum < 1e-6 { continue; }
                let d = sub3(q[v], q[u]);
                let l = norm3(d);
                if l < 1e-8 { continue; }
                let s_uv = l / l0;
                let (target, ew) = if s_uv > cfg.max_stretch {
                    (cfg.max_stretch * l0, (1.0 + 10.0 * (s_uv - cfg.max_stretch)).min(14.0))
                } else if s_uv < cfg.min_comp {
                    (cfg.min_comp * l0, (1.0 + 4.5 * (cfg.min_comp - s_uv)).min(8.0))
                } else { continue };
                let step = scale3(d, ((l - target) / l) * 0.85 * ew);
                corr[u] = add3(corr[u], scale3(step, mu / msum));
                corr[v] = sub3(corr[v], scale3(step, mv / msum));
                w_acc[u] += ew;
                w_acc[v] += ew;
            }

            let s_min = if cfg.eyeball.is_some() { 0.30 } else { -0.35 };
            for &ti in roi_tris {
                let [a, b, c] = self.face_tris[ti];
                let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                if a0 <= 1e-10 { continue; }
                let (pa, pb, pc) = (q[a], q[b], q[c]);
                let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                let ref_n = if has_skin { unit3(mul_m3(v_aff[a].cols, rest_n)) } else { rest_n };
                let s_area = 0.5 * dot3(pn, ref_n);
                let u_area = 0.5 * norm3(pn);
                if u_area >= cfg.min_area * a0 && s_area >= s_min * a0 { continue; }
                let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                if s_area < s_min * a0 {
                    let tw = 4.0;
                    for vi in [a, b, c] {
                        if !is_locked(vi) {
                            let off = sub3(self.rest[vi], rest_cent);
                            let tgt = add3(cent, if has_skin { mul_m3(v_aff[a].cols, off) } else { off });
                            corr[vi] = add3(corr[vi], scale3(sub3(tgt, q[vi]), 0.68 * tw * self.mob[vi]));
                            w_acc[vi] += tw;
                        }
                    }
                } else {
                    let ratio = (u_area / a0).max(0.04);
                    let tw = (2.5 + 6.0 * (cfg.min_area - ratio).max(0.0)).min(7.0);
                    let sn = ((cfg.min_area / ratio).sqrt() - 1.0).min(0.65) * 0.85;
                    for vi in [a, b, c] {
                        if !is_locked(vi) {
                            corr[vi] = add3(corr[vi], scale3(sub3(q[vi], cent), sn * tw * self.mob[vi]));
                            w_acc[vi] += tw;
                        }
                    }
                }
            }

            let step_gain = pull * eff_scale.min(1.0);
            for &vi in roi_verts {
                if is_locked(vi) {
                    if cfg.side_mode == 1 || cfg.side_mode == -1 { disp[vi] = [0.0; 3]; }
                    continue;
                }
                let p_m0 = add3(self.rest[vi], match base_lin {
                    Some(lin) => add3(scale3(lin[vi], u_ph), scale3(disp[vi], alpha_c)),
                    None => scale3(disp[vi], u_ph),
                });
                let q0 = if has_skin { v_aff[vi].apply(p_m0) } else { p_m0 };
                if w_acc[vi] > 0.0 {
                    q[vi] = add3(q[vi], scale3(corr[vi], (cfg.omega / w_acc[vi].max(1.0)).min(0.92)));
                }
                if let Some((eye_c, r_clear, strict)) = cfg.eyeball {
                    q[vi] = self.push_out_of_eye(vi, q[vi], eye_c, r_clear, strict);
                }
                let dq = sub3(q[vi], q0);
                if dot3(dq, dq) < 1e-14 { continue; }
                let dq_rest = if has_skin { mul_m3(v_inv[vi], dq) } else { dq };
                let mut next = add3(disp[vi], scale3(dq_rest, step_gain));
                let mag = norm3(next);
                if mag > max_disp { next = scale3(next, max_disp / mag); }
                if cfg.side_mode == 0 && self.on_mid[vi] { next[0] = 0.0; }
                disp[vi] = next;
            }
            Self::sync_seams_slice(&roi_seams, disp);
        };

        for iter in 0..cfg.iters {
            if let Some((eye_c, r_clear, strict)) = cfg.eyeball.filter(|_| !has_skin) {
                let mut push_acc = vec![[0.0; 3]; self.nv];
                let mut any_push = false;
                for &u_c in &[0.25f64, 0.50, 0.75, 1.0] {
                    let a_c = u_c;
                    for &vi in roi_verts {
                        if is_locked(vi) { continue; }
                        let p_u = add3(self.rest[vi], match base_lin {
                            Some(lin) => add3(scale3(lin[vi], u_c), scale3(disp[vi], a_c)),
                            None => scale3(disp[vi], u_c),
                        });
                        let p_ok = self.push_out_of_eye(vi, p_u, eye_c, r_clear, strict);
                        let delta = sub3(p_ok, p_u);
                        if dot3(delta, delta) > 1e-14 {
                            let need = scale3(delta, (1.0 / a_c).min(2.4));
                            if dot3(need, need) > dot3(push_acc[vi], push_acc[vi]) {
                                push_acc[vi] = need;
                                any_push = true;
                            }
                        }
                    }
                }
                if any_push {
                    for &vi in roi_verts {
                        if is_locked(vi) { continue; }
                        let dp = push_acc[vi];
                        let step = if dot3(dp, dp) > 1e-14 {
                            scale3(dp, 0.85)
                        } else if !self.adj[vi].is_empty() {
                            let avg = self.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, push_acc[nb]));
                            scale3(avg, 0.45 / self.adj[vi].len() as f64)
                        } else { [0.0; 3] };
                        if dot3(step, step) > 1e-14 {
                            disp[vi] = add3(disp[vi], step);
                        }
                    }
                }
            }
            let d_gain = if iter % 3 == 0 || iter + 3 >= cfg.iters { 0.68 } else { 0.0 };
            project_phase(1.0, 1.0, 1.0, d_gain, disp, &mut q, &mut corr, &mut w_acc, &mut teeth_dp, &mut posed_n);
            for &(u_mid, a_mid) in cfg.mid_phases {
                if iter >= 4 && iter % 4 == 2 && iter + 12 < cfg.iters {
                    project_phase(u_mid, a_mid, 0.35, 0.0, disp, &mut q, &mut corr, &mut w_acc, &mut teeth_dp, &mut posed_n);
                }
            }
        }

        if cfg.gs_sweeps > 0 {
            if cfg.dental_margin.is_some() {
                project_phase(1.0, 1.0, 1.0, 0.88, disp, &mut q, &mut corr, &mut w_acc, &mut teeth_dp, &mut posed_n);
            }
            let mut ws = GsSweepWorkspace {
                roi_verts,
                roi_edges,
                roi_tris,
                pad_verts: &pad_verts,
                roi_seams: &roi_seams,
                is_locked: &is_locked,
                base_lin,
                has_skin,
                v_aff: &v_aff,
                v_inv: &v_inv,
                labial_teeth,
                tmin,
                tmax,
                max_disp,
                cfg,
                q: &mut q,
                posed_n: &mut posed_n,
                teeth_dp: &mut teeth_dp,
            };
            self.run_gs_xpbd_sweeps(&mut ws, disp);
        }
    }
}
