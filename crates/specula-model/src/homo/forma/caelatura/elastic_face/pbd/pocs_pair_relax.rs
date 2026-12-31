//! Multi-pose alternating POCS elastic relaxer (`HeadElasticCtx::joint_relax_pair`) across
//! `BONE_JAW`-skinned coupled poses (`jawOpen` and 4-phase `corr_shout`).
#![forbid(unsafe_code)]

use super::pocs_pose_step::PocsPoseStep;
use super::super::*;
use super::HeadElasticCtx;

/// Shared ROI topology, rest edge floors, and scratch buffers for multi-pose POCS relaxation.
pub(super) struct PocsPairWorkspace<'a> {
    pub(super) roi_verts: &'a [usize],
    pub(super) roi_edges: &'a [(usize, usize, f64)],
    pub(super) roi_tris: &'a [usize],
    pub(super) pad_verts: &'a [usize],
    pub(super) in_core: &'a [bool],
    pub(super) roi_seams: &'a [&'a [usize]],
    pub(super) min_l0: &'a [f64],
    pub(super) total_iters: usize,
    pub(super) cap_hi: f64,
    pub(super) cap_lo: f64,
    pub(super) max_disp: f64,
    pub(super) q: &'a mut [D3],
    pub(super) posed_n: &'a mut [D3],
    pub(super) teeth_dp: &'a mut [D3],
}

impl<'a> HeadElasticCtx<'a> {
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub(in super::super) fn joint_relax_pair(
        &self,
        roi_verts: &[usize],
        roi_edges: &[(usize, usize, f64)],
        roi_tris: &[usize],
        w_a: f64,
        lin_a: &[D3],
        mats_a: &[Affine3],
        margin_a: f64,
        w_b: f64,
        lin_b: &[D3],
        mats_b: &[Affine3],
        margin_b: f64,
        extra: &[(f64, &[D3], &[Affine3], f64)],
        total_iters: usize,
        cap_hi: f64,
        cap_lo: f64,
        end_on_a: bool,
        disp: &mut [D3],
    ) {
        if roi_verts.is_empty() || self.mesh.joints.len() != self.nv || self.mesh.weights.len() != self.nv {
            return;
        }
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
        let roi_seams: Vec<&[usize]> = self.seam_groups.iter()
            .filter(|g| g.iter().all(|&v| in_core[v] && self.mob[v] >= 1e-4))
            .map(|g| g.as_slice())
            .collect();
        let build_affs = |mats: &[Affine3]| -> (Vec<Affine3>, Vec<Mat3>) {
            let mut aff = vec![Affine3::ID; self.nv];
            let mut inv = vec![Affine3::ID.cols; self.nv];
            for &vi in &pad_verts {
                let a = vert_skin_affine(self.mesh, mats, vi);
                aff[vi] = a;
                inv[vi] = inv_m3(a.cols);
            }
            (aff, inv)
        };
        let (aff_a, inv_a) = build_affs(mats_a);
        let (aff_b, inv_b) = build_affs(mats_b);
        let (teeth_a, tmin_a, tmax_a) = dental_barrier::collect_posed_labial_teeth_ext(self.mesh, Some(mats_a), self.rig, self.s, 0.0);
        let (teeth_b, tmin_b, tmax_b) = dental_barrier::collect_posed_labial_teeth_ext(self.mesh, Some(mats_b), self.rig, self.s, 0.0);
        let extra_pre: Vec<_> = extra
            .iter()
            .map(|&(we, le, me, mg)| {
                let (ae, ie) = build_affs(me);
                let (te, tmn, tmx) = dental_barrier::collect_posed_labial_teeth_ext(self.mesh, Some(me), self.rig, self.s, 0.0);
                (we, le, ae, ie, te, tmn, tmx, mg)
            })
            .collect();

        let mut q = vec![[0.0; 3]; self.nv];
        let mut posed_n = vec![[0.0; 3]; self.nv];
        let mut teeth_dp = vec![[0.0; 3]; self.nv];
        let max_disp = 0.050 * self.s;
        let mut min_l0 = vec![f64::INFINITY; self.nv];
        for &(u, v, l0) in roi_edges {
            if l0 < min_l0[u] { min_l0[u] = l0; }
            if l0 < min_l0[v] { min_l0[v] = l0; }
        }
        for grp in &roi_seams {
            let m_grp = grp.iter().map(|&v| min_l0[v]).fold(f64::INFINITY, f64::min);
            for &v in *grp { min_l0[v] = m_grp; }
        }

        let mut ws = PocsPairWorkspace {
            roi_verts,
            roi_edges,
            roi_tris,
            pad_verts: &pad_verts,
            in_core: &in_core,
            roi_seams: &roi_seams,
            min_l0: &min_l0,
            total_iters,
            cap_hi,
            cap_lo,
            max_disp,
            q: &mut q,
            posed_n: &mut posed_n,
            teeth_dp: &mut teeth_dp,
        };
        let mut step_pose = |iter: usize,
                             scale_w: f64,
                             lin: &[D3],
                             v_aff: &[Affine3],
                             v_inv: &[Mat3],
                             teeth: &[LabialTri],
                             tmin: D3,
                             tmax: D3,
                             margin: f64,
                             do_dental: bool,
                             skip_commissure_dental: bool,
                             sub_passes: usize,
                             cap_passes: usize,
                             d_out: &mut [D3]| {
            let step = PocsPoseStep {
                iter, scale_w, lin, v_aff, v_inv, teeth, tmin, tmax, margin,
                do_dental, skip_commissure_dental, sub_passes, cap_passes,
            };
            self.step_pocs_pose(&mut ws, &step, d_out);
        };

        for iter in 0..total_iters {
            let dental_now = iter % 4 == 0 || iter + 12 >= total_iters;
            let extra_now = iter + 24 < total_iters && iter % 4 == 0;
            let extra_3q_dental = iter % 3 == 0;
            let extra_3q_subs = if iter + 12 >= total_iters { 2 } else { 1 };
            let subs = if iter + 12 >= total_iters { 3 } else { 2 };
            let caps = if iter + 1 == total_iters { 2 } else { 0 };
            for (we, le, ae, ie, te, tmn, tmx, mg) in &extra_pre {
                if *we < 0.5 {
                    if extra_now {
                        step_pose(iter, *we, le, ae, ie, te, *tmn, *tmx, *mg, true, true, 0, 0, disp);
                    }
                } else if extra_3q_dental || extra_3q_subs > 0 {
                    step_pose(iter, *we, le, ae, ie, te, *tmn, *tmx, *mg, extra_3q_dental, true, extra_3q_subs, 0, disp);
                }
            }
            step_pose(iter, w_a, lin_a, &aff_a, &inv_a, &teeth_a, tmin_a, tmax_a, margin_a, dental_now, false, subs, caps, disp);
            step_pose(iter, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, margin_b, dental_now, false, subs, caps, disp);
        }
        for k in 0..10 {
            if k == 5 || k == 8 {
                for (we, le, ae, ie, te, tmn, tmx, mg) in &extra_pre {
                    if *we >= 0.5 {
                        step_pose(total_iters + k, *we, le, ae, ie, te, *tmn, *tmx, *mg, true, true, 0, 0, disp);
                    }
                }
            }
            step_pose(total_iters + k, w_a, lin_a, &aff_a, &inv_a, &teeth_a, tmin_a, tmax_a, margin_a, false, false, 0, 2, disp);
            for (we, le, ae, ie, te, tmn, tmx, mg) in &extra_pre {
                if *we >= 0.5 {
                    step_pose(total_iters + k, *we, le, ae, ie, te, *tmn, *tmx, *mg, false, false, 0, 3, disp);
                }
            }
            step_pose(total_iters + k, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, margin_b, false, false, 0, 4, disp);
        }
        if end_on_a {
            step_pose(total_iters + 10, w_a, lin_a, &aff_a, &inv_a, &teeth_a, tmin_a, tmax_a, margin_a, false, false, 0, 4, disp);
        } else {
            step_pose(total_iters + 10, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, margin_b, false, false, 0, 8, disp);
            for (we, le, ae, ie, te, tmn, tmx, mg) in &extra_pre {
                if *we >= 0.5 {
                    step_pose(total_iters + 11, *we, le, ae, ie, te, *tmn, *tmx, *mg, false, false, 0, 4, disp);
                }
            }
            step_pose(total_iters + 12, w_b, lin_b, &aff_b, &inv_b, &teeth_b, tmin_b, tmax_b, margin_b, false, false, 0, 3, disp);
        }
    }
}
