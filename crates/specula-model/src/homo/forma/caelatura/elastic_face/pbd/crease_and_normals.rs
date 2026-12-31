//! Local ROI extraction (`RoiMesh`), posed/rest smooth normal residuals, bilateral L/R mirroring,
//! sparse morph packing, Laplacian head diffusion, crease unfolding, and eyelid area floors.
#![forbid(unsafe_code)]

use super::super::*;
use super::HeadElasticCtx;

/// Compact local region-of-interest vertex, edge, and face-triangle index lists.
pub(in super::super) struct RoiMesh {
    pub(in super::super) verts: Vec<usize>,
    pub(in super::super) edges: Vec<(usize, usize, f64)>,
    pub(in super::super) tris: Vec<usize>,
}

impl<'a> HeadElasticCtx<'a> {
    pub(in super::super) fn build_roi(&self, pred: impl Fn(usize) -> bool) -> RoiMesh {
        let mut mask = vec![false; self.nv];
        let mut verts = Vec::new();
        for &vi in &self.head_verts {
            if pred(vi) {
                mask[vi] = true;
                verts.push(vi);
            }
        }
        let edges: Vec<(usize, usize, f64)> = self.edges.iter().copied().filter(|&(u, v, _)| mask[u] || mask[v]).collect();
        let tris: Vec<usize> = self.face_tris.iter().enumerate()
            .filter_map(|(ti, &[a, b, c])| (mask[a] || mask[b] || mask[c]).then_some(ti))
            .collect();
        RoiMesh { verts, edges, tris }
    }

    pub(in super::super) fn corr_nrm_residual_skinned(
        &self,
        d_lin: &[D3],
        n_lin_sum: &[D3],
        d_corr: &[D3],
        skin_mats: Option<&[Affine3]>,
        lock_mid: bool,
    ) -> Vec<D3> {
        let Some(mats) = skin_mats.filter(|_| self.mesh.joints.len() == self.nv && self.mesh.weights.len() == self.nv) else {
            return self.corr_nrm_residual(d_lin, n_lin_sum, d_corr, lock_mid);
        };
        let mut q = self.rest.clone();
        for &vi in &self.head_verts {
            let pm = add3(self.rest[vi], add3(d_lin[vi], d_corr[vi]));
            q[vi] = vert_skin_affine(self.mesh, mats, vi).apply(pm);
        }
        let posed_n = compute_smooth_normals(&q, &self.face_tris, self.nv);
        let mut out = vec![[0.0; 3]; self.nv];
        for &vi in &self.head_verts {
            if norm3(self.base_nrm[vi]) > 0.5 && norm3(posed_n[vi]) > 0.5 {
                let inv = inv_m3(vert_skin_affine(self.mesh, mats, vi).cols);
                let n_pre = unit3(mul_m3(inv, posed_n[vi]));
                let mut dn = sub3(n_pre, add3(self.base_nrm[vi], n_lin_sum[vi]));
                let m = norm3(dn);
                if m > 0.65 { dn = scale3(dn, 0.65 / m); }
                if lock_mid && self.on_mid[vi] { dn[0] = 0.0; }
                out[vi] = dn;
            }
        }
        out
    }

    pub(in super::super) fn normal_delta(&self, disp: &[D3], lock_mid_x: bool) -> Vec<D3> {
        let mut pos = self.rest.clone();
        for &vi in &self.head_verts { pos[vi] = add3(pos[vi], disp[vi]); }
        let new_n = compute_smooth_normals(&pos, &self.face_tris, self.nv);
        let mut out = vec![[0.0; 3]; self.nv];
        for &vi in &self.head_verts {
            if norm3(self.base_nrm[vi]) > 0.5 && norm3(new_n[vi]) > 0.5 {
                let mut dn = sub3(new_n[vi], self.base_nrm[vi]);
                let m = norm3(dn);
                if m > 0.72 { dn = scale3(dn, 0.72 / m); }
                if lock_mid_x && self.on_mid[vi] { dn[0] = 0.0; }
                out[vi] = dn;
            }
        }
        out
    }

    pub(in super::super) fn mirror_lr(&self, src_d: &[D3], src_n: &[D3]) -> (Vec<D3>, Vec<D3>) {
        let mut dst_d = vec![[0.0; 3]; self.nv];
        let mut dst_n = vec![[0.0; 3]; self.nv];
        for &vi in &self.head_verts {
            if let Some(mj) = self.mirror_of[vi] {
                let d = src_d[vi];
                let n = src_n[vi];
                dst_d[mj] = [-d[0], d[1], d[2]];
                dst_n[mj] = [-n[0], n[1], n[2]];
            }
        }
        (dst_d, dst_n)
    }

    pub(in super::super) fn pack_sparse(&self, disp: &[D3], dnrm: &[D3], side_lock: i8) -> Vec<MorphDelta> {
        let mut out = Vec::new();
        for vi in 0..self.nv {
            if !self.in_head[vi] { continue; }
            if side_lock == 1 && self.rest[vi][0] <= 1e-4 { continue; }
            if side_lock == -1 && self.rest[vi][0] >= -1e-4 { continue; }
            let (mut d, mut dn) = (disp[vi], dnrm[vi]);
            if side_lock == 0 && self.on_mid[vi] { d[0] = 0.0; dn[0] = 0.0; }
            if norm3(d) > 1.5e-5 || norm3(dn) > 2.5e-3 {
                out.push(MorphDelta { vert: vi as u32, dpos: d.map(|v| v as f32), dnrm: dn.map(|v| v as f32) });
            }
        }
        out
    }

    pub(in super::super) fn diffuse_head(&self, buf: &mut [D3], passes: usize, side_mode: i8) {
        for _ in 0..passes {
            let prev = buf.to_vec();
            for &vi in &self.head_verts {
                if (side_mode == 1 && self.rest[vi][0] <= 1e-4) || (side_mode == -1 && self.rest[vi][0] >= -1e-4) {
                    buf[vi] = [0.0; 3];
                    continue;
                }
                let nb = &self.adj[vi];
                let avg = nb.iter().fold([0.0; 3], |acc, &u| add3(acc, prev[u]));
                let mut next = add3(scale3(prev[vi], 0.68), scale3(avg, 0.32 / nb.len() as f64));
                if side_mode == 0 && self.on_mid[vi] { next[0] = 0.0; }
                buf[vi] = next;
            }
            if side_mode == 0 {
                self.sync_seams(buf);
            } else {
                for grp in &self.seam_groups {
                    if (side_mode == 1 && self.rest[grp[0]][0] > 1e-4)
                        || (side_mode == -1 && self.rest[grp[0]][0] < -1e-4)
                    {
                        let inv = 1.0 / grp.len() as f64;
                        let mut sum = [0.0; 3];
                        for &v in grp { sum = add3(sum, buf[v]); }
                        let avg = scale3(sum, inv);
                        for &v in grp { buf[v] = avg; }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn unfold_roi_creases<F, C, M>(
        &self, roi_e: &[(usize, usize, f64)], roi_t: &[usize], is_locked: &F, roi_seams: &[&[usize]],
        clamp_pt: &C, posed_at_mid: &M, q: &mut [D3],
    ) where F: Fn(usize) -> bool, C: Fn(usize, D3) -> D3, M: Fn(usize, f64, usize, D3) -> D3 {
        let (mut edge_tris, mut vert_tris, mut vert_edges) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for &ti in roi_t {
            let [a, b, c] = self.face_tris[ti];
            for vi in [a, b, c] { vert_tris.entry(vi).or_insert_with(Vec::new).push(ti); }
            for (u, v, opp) in [(a, b, c), (b, c, a), (c, a, b)] {
                edge_tris.entry(if u < v { (u, v) } else { (v, u) }).or_insert_with(Vec::new).push((ti, opp));
            }
        }
        for &(u, v, l0) in roi_e {
            vert_edges.entry(u).or_insert_with(Vec::new).push((v, l0));
            vert_edges.entry(v).or_insert_with(Vec::new).push((u, l0));
        }
        for _ in 0..24usize {
            let (mut push_dir, mut folded_v, mut vert_pairs) = (BTreeMap::new(), BTreeSet::new(), BTreeMap::new());
            for (&(u, v), inc) in &edge_tris {
                if inc.len() != 2 { continue; }
                let tn = |ti: usize| { let [a, b, c] = self.face_tris[ti]; unit3(cross3(sub3(q[b], q[a]), sub3(q[c], q[a]))) };
                let (n0, n1) = (tn(inc[0].0), tn(inc[1].0));
                if norm3(n0) > 0.5 && norm3(n1) > 0.5 && dot3(n0, n1) < -0.68 {
                    let (o0, o1) = (inc[0].1, inc[1].1);
                    for vi in [u, v, o0, o1] { if !is_locked(vi) { folded_v.insert(vi); } }
                    let sgn = if dot3(sub3(q[o0], q[o1]), n0) >= 0.0 { 1.0 } else { -1.0 };
                    if !is_locked(o0) { let e = push_dir.entry(o0).or_insert([0.0; 3]); *e = add3(*e, scale3(n0, sgn)); }
                    if !is_locked(o1) { let e = push_dir.entry(o1).or_insert([0.0; 3]); *e = add3(*e, scale3(n1, sgn)); }
                    let nb = add3(n0, n1);
                    if norm3(nb) > 0.05 {
                        let dc = scale3(unit3(nb), -0.45 * sgn);
                        for vi in [u, v] { if !is_locked(vi) { let e = push_dir.entry(vi).or_insert([0.0; 3]); *e = add3(*e, dc); } }
                    }
                }
            }
            if folded_v.is_empty() { break; }
            for (&(u, v), inc) in &edge_tris {
                if inc.len() == 2 {
                    for vi in [u, v, inc[0].1, inc[1].1] {
                        if folded_v.contains(&vi) { vert_pairs.entry(vi).or_insert_with(Vec::new).push((inc[0].0, inc[1].0)); }
                    }
                }
            }
            let mut moved_any = false;
            for &vi in &folded_v {
                let orig = q[vi];
                let inc_t = vert_tris.get(&vi).map_or(&[][..], Vec::as_slice);
                let inc_e = vert_edges.get(&vi).map_or(&[][..], Vec::as_slice);
                let inc_p = vert_pairs.get(&vi).map_or(&[][..], Vec::as_slice);
                let eval_vi = |cand: D3, qc: &[D3]| -> (f64, f64, f64) {
                    let (mut min_ar, mut max_st, mut min_dot) = (f64::INFINITY, 0.0f64, 1.0f64);
                    for (mi_opt, u_m) in [(Some(0usize), 0.25), (Some(1usize), 0.50), (Some(2), 0.75), (None, 1.0)] {
                        let pos_at = |k: usize| {
                            let qk = if k == vi { cand } else { qc[k] };
                            match mi_opt { Some(mi) => posed_at_mid(mi, u_m, k, qk), None => qk }
                        };
                        for &ti in inc_t {
                            let [a, b, c] = self.face_tris[ti];
                            let a0 = self.tri_rest[ti].0;
                            if a0 > 1e-10 { min_ar = min_ar.min(0.5 * norm3(cross3(sub3(pos_at(b), pos_at(a)), sub3(pos_at(c), pos_at(a)))) / a0); }
                        }
                        let pv = pos_at(vi);
                        for &(w, l0) in inc_e { max_st = max_st.max((norm3(sub3(pos_at(w), pv)) / l0 - 1.0).abs()); }
                    }
                    let tnc = |ti: usize| {
                        let [a, b, c] = self.face_tris[ti];
                        let (pa, pb, pc) = (if a == vi { cand } else { qc[a] }, if b == vi { cand } else { qc[b] }, if c == vi { cand } else { qc[c] });
                        unit3(cross3(sub3(pb, pa), sub3(pc, pa)))
                    };
                    for &(t0, t1) in inc_p { min_dot = min_dot.min(dot3(tnc(t0), tnc(t1))); }
                    (min_ar, max_st, min_dot)
                };
                let (cur_ar, cur_st, cur_dot) = eval_vi(orig, q);
                let (ar_flr, st_cl) = (cur_ar.min(0.525), cur_st.max(0.440));
                let mut best: Option<(f64, D3)> = None;
                let mut try_pt = |cand_in: D3, qc: &[D3]| {
                    let cand = clamp_pt(vi, cand_in);
                    if norm3(sub3(cand, orig)) < 1e-7 { return; }
                    let (na, ns, nd) = eval_vi(cand, qc);
                    if na >= ar_flr && ns <= st_cl && nd > cur_dot + 1e-4 && best.is_none_or(|(bd, _)| nd > bd) { best = Some((nd, cand)); }
                };
                if !self.adj[vi].is_empty() {
                    let avg = scale3(self.adj[vi].iter().fold([0.0; 3], |acc, &w| add3(acc, q[w])), 1.0 / self.adj[vi].len() as f64);
                    for alpha in [0.35, 0.22, 0.12, 0.05] { try_pt(add3(orig, scale3(sub3(avg, orig), alpha)), q); }
                }
                if let Some(&rd) = push_dir.get(&vi) {
                    let dir = unit3(rd);
                    if norm3(dir) >= 0.5 {
                        for st in [0.00045, 0.00028, 0.00016, 0.00008, 0.00004] { try_pt(add3(orig, scale3(dir, st * self.s)), q); }
                    }
                }
                if let Some((_, win)) = best { q[vi] = win; moved_any = true; }
            }
            Self::sync_seams_slice(roi_seams, q);
            if !moved_any { break; }
        }
    }

    /// Strain-, area-, and dihedral-guarded fissure kiss-seal polish (`area >= 0.505`, `strain <= 44.5%`,
    /// `dihedral_dot >= -0.78` across `u in {0.25, 0.50, 0.75, 1.0}`).
    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn seal_fissure_guarded<F, C, M>(
        &self, roi_e: &[(usize, usize, f64)], roi_t: &[usize], is_locked: &F, roi_seams: &[&[usize]],
        clamp_pt: &C, posed_at_mid: &M, targets: &[(usize, bool, f64, Option<f64>)], q: &mut [D3],
    ) where F: Fn(usize) -> bool, C: Fn(usize, D3) -> D3, M: Fn(usize, f64, usize, D3) -> D3 {
        let mut grp_of: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for g in roi_seams { for &v in *g { grp_of.insert(v, g.to_vec()); } }
        let (mut v_tris, mut v_edges, mut e_tris, mut v_pairs) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for &ti in roi_t {
            let [a, b, c] = self.face_tris[ti];
            for vi in [a, b, c] { v_tris.entry(vi).or_insert_with(Vec::new).push(ti); }
            for (u, v, opp) in [(a, b, c), (b, c, a), (c, a, b)] {
                e_tris.entry(if u < v { (u, v) } else { (v, u) }).or_insert_with(Vec::new).push((ti, opp));
            }
        }
        for &(u, v, l0) in roi_e {
            v_edges.entry(u).or_insert_with(Vec::new).push((v, l0));
            v_edges.entry(v).or_insert_with(Vec::new).push((u, l0));
        }
        for (&(u, v), inc) in &e_tris {
            if inc.len() == 2 {
                for vi in [u, v, inc[0].1, inc[1].1] { v_pairs.entry(vi).or_insert_with(Vec::new).push((inc[0].0, inc[1].0)); }
            }
        }
        for _ in 0..8usize {
            for &(vi, is_up, y_goal, z_min) in targets {
                if is_locked(vi) { continue; }
                let grp = grp_of.get(&vi).cloned().unwrap_or_else(|| vec![vi]);
                let orig = q[vi];
                let rel_o = sub3(orig, self.v3_origin);
                let (yh, zf) = (dot3(rel_o, self.v3_up), dot3(rel_o, self.v3_fwd));
                let dy = if (is_up && yh > y_goal) || (!is_up && yh < y_goal) { y_goal - yh } else { 0.0 };
                let dz = z_min.filter(|&zm| zf < zm).map_or(0.0, |zm| zm - zf);
                if dy.abs() < 1e-6 && dz.abs() < 1e-6 { continue; }
                let eval = |qc: &[D3]| -> (f64, f64, f64) {
                    let (mut ma, mut ms, mut md) = (f64::INFINITY, 0.0f64, 1.0f64);
                    for &gv in &grp {
                        for (mi_opt, u_m) in [(Some(0usize), 0.25), (Some(1), 0.50), (Some(2), 0.75), (None, 1.0)] {
                            let pa = |k: usize| match mi_opt { Some(mi) => posed_at_mid(mi, u_m, k, qc[k]), None => qc[k] };
                            for &ti in v_tris.get(&gv).map_or(&[][..], Vec::as_slice) {
                                let ([a, b, c], a0) = (self.face_tris[ti], self.tri_rest[ti].0);
                                if a0 > 1e-10 { ma = ma.min(0.5 * norm3(cross3(sub3(pa(b), pa(a)), sub3(pa(c), pa(a)))) / a0); }
                            }
                            let pg = pa(gv);
                            for &(w, l0) in v_edges.get(&gv).map_or(&[][..], Vec::as_slice) { ms = ms.max((norm3(sub3(pa(w), pg)) / l0 - 1.0).abs()); }
                        }
                        for &(t0, t1) in v_pairs.get(&gv).map_or(&[][..], Vec::as_slice) {
                            let tn = |t: usize| { let [a, b, c] = self.face_tris[t]; unit3(cross3(sub3(qc[b], qc[a]), sub3(qc[c], qc[a]))) };
                            md = md.min(dot3(tn(t0), tn(t1)));
                        }
                    }
                    (ma, ms, md)
                };
                let (ca, cs, cd) = eval(q);
                for al in [1.0, 0.72, 0.48, 0.28, 0.14] {
                    let cand = clamp_pt(vi, add3(orig, add3(scale3(self.v3_up, dy * al), scale3(self.v3_fwd, dz * al))));
                    for &gv in &grp { q[gv] = cand; }
                    let (na, ns, nd) = eval(q);
                    if na >= 0.525 && ns <= 0.440 && nd >= -0.72 && na >= ca.min(0.525) && ns <= cs.max(0.440) && nd >= cd.min(-0.72) { break; }
                    for &gv in &grp { q[gv] = orig; }
                }
            }
            Self::sync_seams_slice(roi_seams, q);
        }
    }

    /// Enforces closed (`u = 1.0`) and mid-blink (`u = 0.50, 0.75`) signed-orientation and minimum
    /// triangle-area floors on `roi_t` so eyelid seam closure never flattens or inverts canthus tris.
    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn project_eyelid_roi_areas<F, M>(
        &self, roi_t: &[usize], is_locked: &F, has_skin: bool, aff_1: &[Affine3], posed_at_mid: &M,
        floors: (f64, f64, f64), q: &mut [D3],
    ) where F: Fn(usize) -> bool, M: Fn(usize, f64, usize, D3) -> D3 {
        let (f10, f50, f75) = floors;
        for (mi, u_m, fm) in [(1usize, 0.50f64, f50), (2usize, 0.75f64, f75)] {
            let inv_u = 1.0 / u_m;
            for &ti in roi_t {
                let [a, b, c] = self.face_tris[ti];
                let (a0, rest_n, rest_cent) = self.tri_rest[ti];
                if a0 <= 1e-10 { continue; }
                let (pa, pb, pc) = (posed_at_mid(mi, u_m, a, q[a]), posed_at_mid(mi, u_m, b, q[b]), posed_at_mid(mi, u_m, c, q[c]));
                let pn = cross3(sub3(pb, pa), sub3(pc, pa));
                let (pnl, ua, sa) = (norm3(pn), 0.5 * norm3(pn), 0.5 * dot3(pn, rest_n));
                if ua >= fm * a0 && sa >= 0.25 * a0 { continue; }
                if sa < 0.25 * a0 || pnl <= 1e-10 {
                    let cent = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
                    for (vi, pm) in [(a, pa), (b, pb), (c, pc)] {
                        if !is_locked(vi) {
                            let tgt = add3(cent, sub3(self.rest[vi], rest_cent));
                            q[vi] = add3(q[vi], scale3(sub3(tgt, pm), (0.35 * inv_u) * self.mob[vi]));
                        }
                    }
                } else {
                    let nh = scale3(pn, 1.0 / pnl);
                    let g = [scale3(cross3(nh, sub3(pc, pb)), 0.5), scale3(cross3(nh, sub3(pa, pc)), 0.5), scale3(cross3(nh, sub3(pb, pa)), 0.5)];
                    let w = [if is_locked(a) { 0.0 } else { self.mob[a] }, if is_locked(b) { 0.0 } else { self.mob[b] }, if is_locked(c) { 0.0 } else { self.mob[c] }];
                    let den = w[0] * dot3(g[0], g[0]) + w[1] * dot3(g[1], g[1]) + w[2] * dot3(g[2], g[2]);
                    if den > 1e-16 {
                        let (lam, cap) = ((0.58 * inv_u) * (fm * a0 - ua) / den, 0.28 * a0.sqrt());
                        for (k, vi) in [a, b, c].into_iter().enumerate() {
                            if w[k] > 0.0 {
                                let mut dp = scale3(g[k], w[k] * lam);
                                if norm3(dp) > cap { dp = scale3(dp, cap / norm3(dp)); }
                                q[vi] = add3(q[vi], dp);
                            }
                        }
                    }
                }
            }
        }
        for &ti in roi_t {
            let [a, b, c] = self.face_tris[ti];
            let (a0, rest_n, rest_cent) = self.tri_rest[ti];
            if a0 <= 1e-10 { continue; }
            let pn = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
            let (pnl, ua) = (norm3(pn), 0.5 * norm3(pn));
            let ref_n = if has_skin { unit3(mul_m3(aff_1[a].cols, rest_n)) } else { rest_n };
            let sa = 0.5 * dot3(pn, ref_n);
            if ua >= f10 * a0 && sa >= 0.30 * a0 { continue; }
            if sa < 0.30 * a0 || pnl <= 1e-10 {
                let cent = scale3(add3(add3(q[a], q[b]), q[c]), 1.0 / 3.0);
                for vi in [a, b, c] {
                    if !is_locked(vi) {
                        let off = sub3(self.rest[vi], rest_cent);
                        let tgt = add3(cent, if has_skin { mul_m3(aff_1[a].cols, off) } else { off });
                        q[vi] = add3(q[vi], scale3(sub3(tgt, q[vi]), 0.40 * self.mob[vi]));
                    }
                }
                continue;
            }
            let nh = scale3(pn, 1.0 / pnl);
            let g = [scale3(cross3(nh, sub3(q[c], q[b])), 0.5), scale3(cross3(nh, sub3(q[a], q[c])), 0.5), scale3(cross3(nh, sub3(q[b], q[a])), 0.5)];
            let w = [if is_locked(a) { 0.0 } else { self.mob[a] }, if is_locked(b) { 0.0 } else { self.mob[b] }, if is_locked(c) { 0.0 } else { self.mob[c] }];
            let den = w[0] * dot3(g[0], g[0]) + w[1] * dot3(g[1], g[1]) + w[2] * dot3(g[2], g[2]);
            if den > 1e-16 {
                let (lam, cap) = (0.72 * (f10 * a0 - ua) / den, 0.36 * a0.sqrt());
                for (k, vi) in [a, b, c].into_iter().enumerate() {
                    if w[k] > 0.0 {
                        let mut dp = scale3(g[k], w[k] * lam);
                        if norm3(dp) > cap { dp = scale3(dp, cap / norm3(dp)); }
                        q[vi] = add3(q[vi], dp);
                    }
                }
            }
        }
    }
}
