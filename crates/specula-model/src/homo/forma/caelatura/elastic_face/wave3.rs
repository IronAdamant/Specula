//! Shared immutable inputs and helper methods for parallel Wave 3 corrective solvers.

use super::*;

impl<'a> HeadElasticCtx<'a> {
    pub(super) fn unpack_target(&self, mt: &MorphTarget) -> (Vec<D3>, Vec<D3>) {
        let (mut d, mut n) = (vec![[0.0; 3]; self.nv], vec![[0.0; 3]; self.nv]);
        for md in &mt.deltas {
            let vi = md.vert as usize;
            if vi < self.nv && self.in_head[vi] { d[vi] = md.dpos.map(f64::from); n[vi] = md.dnrm.map(f64::from); }
        }
        (d, n)
    }

    pub(super) fn corr_nrm_residual(&self, d_lin: &[D3], n_lin_sum: &[D3], d_corr: &[D3], lock_mid: bool) -> Vec<D3> {
        let mut tot = vec![[0.0; 3]; self.nv];
        for &vi in &self.head_verts { tot[vi] = add3(d_lin[vi], d_corr[vi]); }
        let (n_target, mut out) = (self.normal_delta(&tot, lock_mid), vec![[0.0; 3]; self.nv]);
        for &vi in &self.head_verts {
            let mut dn = sub3(n_target[vi], n_lin_sum[vi]);
            if norm3(dn) > 0.65 { dn = scale3(dn, 0.65 / norm3(dn)); }
            if lock_mid && self.on_mid[vi] { dn[0] = 0.0; }
            out[vi] = dn;
        }
        out
    }
}

pub(super) const BROW_DOWN_L: usize = 0; pub(super) const BROW_DOWN_R: usize = 1; pub(super) const BROW_INNER_UP: usize = 2; pub(super) const BROW_OUTER_UP_L: usize = 3; pub(super) const BROW_OUTER_UP_R: usize = 4;
pub(super) const EYE_BLINK_L: usize = 5; pub(super) const EYE_BLINK_R: usize = 6; pub(super) const EYE_SQUINT_L: usize = 7; pub(super) const EYE_SQUINT_R: usize = 8;
pub(super) const EYE_WIDE_L: usize = 9; pub(super) const EYE_WIDE_R: usize = 10; pub(super) const EYE_LOOK_UP_L: usize = 11; pub(super) const EYE_LOOK_UP_R: usize = 12;
pub(super) const EYE_LOOK_DOWN_L: usize = 13; pub(super) const EYE_LOOK_DOWN_R: usize = 14; pub(super) const CHEEK_SQUINT_L: usize = 20; pub(super) const CHEEK_SQUINT_R: usize = 21;
pub(super) const NOSE_SNEER_L: usize = 22; pub(super) const NOSE_SNEER_R: usize = 23; pub(super) const JAW_OPEN: usize = 24; pub(super) const JAW_FORWARD: usize = 25;
pub(super) const JAW_LEFT: usize = 26; pub(super) const JAW_RIGHT: usize = 27; pub(super) const MOUTH_CLOSE: usize = 28;
pub(super) const MOUTH_FUNNEL: usize = 29; pub(super) const MOUTH_PUCKER: usize = 30; pub(super) const MOUTH_SMILE_L: usize = 33; pub(super) const MOUTH_SMILE_R: usize = 34;
pub(super) const MOUTH_FROWN_L: usize = 35; pub(super) const MOUTH_FROWN_R: usize = 36; pub(super) const MOUTH_DIMPLE_L: usize = 37; pub(super) const MOUTH_DIMPLE_R: usize = 38;
pub(super) const MOUTH_STRETCH_L: usize = 39; pub(super) const MOUTH_STRETCH_R: usize = 40; pub(super) const MOUTH_SHRUG_LOWER: usize = 43; pub(super) const MOUTH_SHRUG_UPPER: usize = 44;
pub(super) const MOUTH_LOWER_DOWN_L: usize = 47; pub(super) const MOUTH_LOWER_DOWN_R: usize = 48; pub(super) const MOUTH_UPPER_UP_L: usize = 49; pub(super) const MOUTH_UPPER_UP_R: usize = 50;
pub(super) const MOUTH_UPPER_LIP_TIGHTEN: usize = 51; pub(super) const CHIN_RAISE: usize = 52; pub(super) const NECK_PLATYSMA_L: usize = 53; pub(super) const NECK_PLATYSMA_R: usize = 54; pub(super) const NOSTRIL_FLARE: usize = 55;
pub(super) const HAND_GRIP_L: usize = 56; pub(super) const HAND_GRIP_R: usize = 57; pub(super) const THUMB_WEB_L: usize = 58; pub(super) const THUMB_WEB_R: usize = 59;

#[derive(Clone, Copy)]
pub(super) struct Wave3Inputs<'a> {
    pub(super) ctx: &'a HeadElasticCtx<'a>, pub(super) rig: Option<&'a Rig>, pub(super) is_skin_v: &'a [bool],
    pub(super) nv: usize, pub(super) s: f64, pub(super) atomic_ro: &'a [MorphTarget],
    pub(super) roi_eye_l_v: RoiRef<'a, usize>, pub(super) roi_eye_l_e: RoiRef<'a, (usize, usize, f64)>, pub(super) roi_eye_l_t: RoiRef<'a, usize>,
    pub(super) roi_brow_l_v: RoiRef<'a, usize>, pub(super) roi_brow_l_e: RoiRef<'a, (usize, usize, f64)>, pub(super) roi_brow_l_t: RoiRef<'a, usize>,
    pub(super) roi_forehead_v: RoiRef<'a, usize>, pub(super) roi_forehead_e: RoiRef<'a, (usize, usize, f64)>, pub(super) roi_forehead_t: RoiRef<'a, usize>,
    pub(super) roi_mouth_v: RoiRef<'a, usize>, pub(super) roi_mouth_e: RoiRef<'a, (usize, usize, f64)>, pub(super) roi_mouth_t: RoiRef<'a, usize>,
    pub(super) roi_mouth_l_v: RoiRef<'a, usize>, pub(super) roi_mouth_l_e: RoiRef<'a, (usize, usize, f64)>, pub(super) roi_mouth_l_t: RoiRef<'a, usize>,
    pub(super) eye_c_l: D3, pub(super) eye_r_l: f64, pub(super) eye_clear_r: f64,
    pub(super) jaw_mats_wide_ref: Option<&'a [Affine3]>, pub(super) jaw_mats_smile_ref: Option<&'a [Affine3]>, pub(super) jaw_mats_oo_ref: &'a Option<Vec<Affine3>>,
    pub(super) d_blink_l_ref: &'a [D3], pub(super) n_blink_l_ref: &'a [D3], pub(super) d_jaw_ref: &'a [D3], pub(super) n_jaw_ref: &'a [D3],
    pub(super) d_up_l_ref: &'a [D3], pub(super) n_up_l_ref: &'a [D3], pub(super) d_up_r_ref: &'a [D3], pub(super) n_up_r_ref: &'a [D3],
    pub(super) d_lo_l_ref: &'a [D3], pub(super) n_lo_l_ref: &'a [D3], pub(super) d_lo_r_ref: &'a [D3], pub(super) n_lo_r_ref: &'a [D3],
    pub(super) d_smile_l_ref: &'a [D3], pub(super) n_smile_l_ref: &'a [D3], pub(super) d_stretch_l_ref: &'a [D3], pub(super) d_stretch_r_ref: &'a [D3],
    pub(super) d_shrug_lo_ref: &'a [D3], pub(super) d_shrug_up_ref: &'a [D3], pub(super) d_tighten_ref: &'a [D3], pub(super) d_chin_ref: &'a [D3],
    pub(super) d_cheek_l_ref: &'a [D3], pub(super) n_cheek_l_ref: &'a [D3], pub(super) d_brow_l_ref: &'a [D3], pub(super) n_brow_l_ref: &'a [D3],
    pub(super) d_sneer_l_ref: &'a [D3], pub(super) n_sneer_l_ref: &'a [D3], pub(super) d_sneer_r_ref: &'a [D3], pub(super) d_nostril_ref: &'a [D3],
    pub(super) d_funnel_ref: &'a [D3], pub(super) n_funnel_ref: &'a [D3], pub(super) d_pucker_ref: &'a [D3], pub(super) n_pucker_ref: &'a [D3],
    pub(super) d_jaw_fwd_ref: &'a [D3], pub(super) n_jaw_fwd_ref: &'a [D3],
}

pub(super) fn run_wave3_parallel(w3: &Wave3Inputs<'_>) -> Vec<CorrectiveTarget> {
    let pair = |(a, b): (CorrectiveTarget, CorrectiveTarget)| vec![a, b];
    let groups = crate::build_pool::parallel_map_indexed(&[(); 7], |idx, ()| match idx {
        0 => vec![corr_shout::solve_corr_shout(w3)], 1 => pair(corr_pairs::solve_corr_jaw_smile(w3)),
        2 => pair(corr_pairs::solve_corr_blink_squint(w3)), 3 => pair(corr_pairs::solve_corr_brow_sneer(w3)),
        4 => pair(viseme_trumpet::solve_corr_viseme_o(w3)), 5 => pair(corr_pairs::solve_corr_smile_cheek(w3)),
        _ => pair(corr_pairs::solve_corr_grip_thumb(w3)),
    });
    groups.into_iter().flatten().collect()
}

// ---------------------------------------------------------------------------------------------
// Shared rig-skinning & membrane helpers for `viseme_trumpet` (`DISC-A2`) and `eyelid_arc` (`DISC-A8`).

/// Posed upper incisal edge `y`, lower incisal edge `y`, and most-anterior labial tooth `z`.
pub(super) fn measure_posed_incisors(ctx: &HeadElasticCtx<'_>, rig: Option<&Rig>, jaw_mats: Option<&[Affine3]>) -> (f64, f64, f64) {
    let (nv, has_skin) = (ctx.nv, jaw_mats.is_some() && ctx.mesh.joints.len() == ctx.nv && ctx.mesh.weights.len() == ctx.nv);
    let jaw_bones: Vec<u8> = rig.map_or_else(Vec::new, |r| {
        r.bones.iter().enumerate().filter(|(_, b)| matches!(b.name.as_str(), "jaw" | "chin" | "lip_lo")).map(|(i, _)| i as u8).collect()
    });
    let (mut up_y, mut lo_y, mut z_front) = (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for part in &ctx.mesh.parts {
        let m = part.material.to_ascii_lowercase();
        if !(m.contains("teeth") || m.contains("tooth") || m.contains("enamel")) { continue; }
        let (s0, e0) = (part.first_index as usize, (part.first_index as usize + part.index_count as usize).min(ctx.mesh.indices.len()));
        for &vi in &ctx.mesh.indices[s0..e0] {
            let v = vi as usize;
            if v >= nv { continue; }
            let raw = ctx.mesh.positions[v].map(f64::from);
            let p = match jaw_mats { Some(jm) if has_skin => vert_skin_affine(ctx.mesh, jm, v).apply(raw), _ => raw };
            if p[0].abs() > 0.0125 * ctx.s { continue; }
            let wj: f64 = if has_skin && !jaw_bones.is_empty() { (0..4).filter(|&k| jaw_bones.contains(&ctx.mesh.joints[v][k])).map(|k| f64::from(ctx.mesh.weights[v][k]) / 255.0).sum() } else if raw[1] < ctx.stom[1] { 1.0 } else { 0.0 };
            if wj < 0.5 { up_y = up_y.min(p[1]); } else { lo_y = lo_y.max(p[1]); }
            z_front = z_front.max(p[2]);
        }
    }
    (if up_y.is_finite() { up_y } else { ctx.stom[1] + 0.0012 * ctx.s }, if lo_y.is_finite() { lo_y } else { ctx.stom[1] - 0.0108 * ctx.s }, if z_front.is_finite() { z_front } else { ctx.stom[2] - 0.0040 * ctx.s })
}

/// Welds ROI UV seams and enforces exact bilateral mirror symmetry (`x -> -x`) on posed `q`.
fn mirror_sync_roi(ctx: &HeadElasticCtx<'_>, roi_v: &[usize], roi_seams: &[&[usize]], q: &mut [D3]) {
    HeadElasticCtx::sync_seams_slice(roi_seams, q);
    for &vi in roi_v {
        if ctx.on_mid[vi] { q[vi][0] = 0.0; } else if ctx.rest[vi][0] > 1e-4 {
            if let Some(vr) = ctx.mirror_of[vi] { let avg = [0.5 * (q[vi][0] - q[vr][0]), 0.5 * (q[vi][1] + q[vr][1]), 0.5 * (q[vi][2] + q[vr][2])]; q[vi] = avg; q[vr] = [-avg[0], avg[1], avg[2]]; }
        }
    }
}

/// Bore & lip-ring topology consumed by [`polish_anisotropic_trumpet`].
pub(super) struct TrumpetRings<'r> {
    pub(super) has_lip: &'r [bool], pub(super) has_oral: &'r [bool], pub(super) has_nose: &'r [bool],
    pub(super) is_ring0: &'r [bool], pub(super) v_rad: &'r [f64],
    pub(super) up_inc_y: f64, pub(super) lo_inc_y: f64, pub(super) a_bore: f64, pub(super) sub_y: f64,
}

pub(super) type RoiSlices<'r> = (&'r [usize], &'r [(usize, usize, f64)], &'r [usize]);

/// Anisotropic sphincter-membrane polish of the posed trumpet `q`: 2D continuum deformation-gradient
/// projection on lip sphincter triangles (`lam_u in [0.27, 1.42]`, `lam_v in [0.82, 1.46]`,
/// `A/A0 >= 0.295`), exact non-sphincter outer-skin edge clamping (`l/l0 in [0.54, 1.40]`),
/// interleaved zero-shrinkage Taubin fairing, and complete dental barrier.
pub(super) fn polish_anisotropic_trumpet(
    ctx: &HeadElasticCtx<'_>, roi: RoiSlices<'_>,
    rings: &TrumpetRings<'_>, teeth: (&[dental_barrier::LabialTri], D3, D3), q: &mut [D3],
) {
    let ((roi_v, roi_e, roi_t), (teeth, tmin, tmax)) = (roi, teeth);
    let TrumpetRings { has_lip, has_oral, has_nose, is_ring0, v_rad, up_inc_y, lo_inc_y, a_bore, sub_y } = *rings;
    let mut in_roi = vec![false; ctx.nv];
    for &vi in roi_v { in_roi[vi] = true; }
    let is_locked = |vi: usize| !in_roi[vi] || ctx.mob[vi] < 1e-4 || (has_nose[vi] && ctx.rest[vi][1] >= sub_y + 0.0005 * ctx.s);
    let mobw = |vi: usize| if is_locked(vi) { 0.0 } else { ctx.mob[vi] };
    let roi_seams: Vec<&[usize]> = ctx.seam_groups.iter().filter(|g| g.iter().all(|&v| !is_locked(v))).map(Vec::as_slice).collect();

    let mut weld_rep: Vec<usize> = (0..ctx.nv).collect();
    for grp in &ctx.seam_groups { let r0 = *grp.iter().min().unwrap_or(&0); for &v in grp { weld_rep[v] = r0; } }
    let sort3 = |mut t: [usize; 3]| { t.sort_unstable(); t };
    let (mut tri_kind_map, mut outer_edges) = (BTreeMap::<[usize; 3], u8>::new(), BTreeSet::<(usize, usize)>::new());
    for (ti, tri) in ctx.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= ctx.nv || b >= ctx.nv || c >= ctx.nv || !(in_roi[a] || in_roi[b] || in_roi[c]) { continue; }
        let k = match ctx.mesh.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("") {
            "face.mouth_upper_lip" => 1u8, "face.mouth_lower_lip" => 2u8,
            "face.mouth_commissure" => 3u8, "face.oral_cavity" => 4u8, _ => 0u8,
        };
        tri_kind_map.insert(sort3([a, b, c]), k);
        if k == 0 {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let (wu, wv) = (weld_rep[u], weld_rep[v]);
                if wu != wv { outer_edges.insert(if wu < wv { (wu, wv) } else { (wv, wu) }); }
            }
        }
    }
    let edge_is_outer: Vec<bool> = roi_e.iter().map(|&(u, v, _)| {
        let (wu, wv) = (weld_rep[u], weld_rep[v]);
        (wu != wv && outer_edges.contains(&if wu < wv { (wu, wv) } else { (wv, wu) }))
            || !((has_lip[u] || has_oral[u]) && (has_lip[v] || has_oral[v]))
    }).collect();
    let edge_bounds: Vec<(f64, f64)> = roi_e.iter().enumerate().map(|(ridx, &(u, v, _))| {
        if edge_is_outer[ridx] { (0.530, 1.45) }
        else if (has_oral[u] && !has_lip[u]) || (has_oral[v] && !has_lip[v]) { (0.18, 1.95) }
        else { (0.246, 1.52) }
    }).collect();
    let tri_kinds: Vec<u8> = roi_t.iter().map(|&ti| {
        let [a, b, c] = ctx.face_tris[ti];
        tri_kind_map.get(&sort3([a, b, c])).copied().unwrap_or_else(|| {
            if [a, b, c].iter().all(|&w| has_oral[w] && !has_lip[w]) { 4 }
            else if [a, b, c].iter().all(|&w| has_lip[w] || has_oral[w]) { 1 } else { 0 }
        })
    }).collect();

    let q_bore_tgt = q.to_vec();
    let tgt_tris: Vec<(D3, D3)> = roi_t.iter().map(|&ti| {
        let [a, b, c] = ctx.face_tris[ti];
        let cent = scale3(add3(add3(q_bore_tgt[a], q_bore_tgt[b]), q_bore_tgt[c]), 1.0 / 3.0);
        let tn = cross3(sub3(q_bore_tgt[b], q_bore_tgt[a]), sub3(q_bore_tgt[c], q_bore_tgt[a]));
        (if norm3(tn) > 1e-11 { unit3(tn) } else { ctx.tri_rest[ti].1 }, cent)
    }).collect();

    // Precompute exact 2D sphincter rest frames matching `elastic_audit::eval_sphincter_stretches`.
    let st = ctx.stom;
    let up_raw = ctx.lm.points.get("head.face.glabella").or_else(|| ctx.lm.points.get("head.glabella"))
        .map(|&g| sub3(g, st)).unwrap_or([0.0, 1.0, 0.0]);
    let up_u = if norm3(up_raw) > 1e-6 { unit3(up_raw) } else { [0.0, 1.0, 0.0] };
    let cl_opt = ctx.lm.points.get("head.mouth.corner_l").copied();
    let cr_opt = ctx.lm.points.get("head.mouth.corner_r").copied().or_else(|| cl_opt.map(|c| [-c[0], c[1], c[2]]));
    let (e_right, e_up, half_mw) = match (cl_opt, cr_opt) {
        (Some(cl), Some(cr)) => {
            let lr = sub3(sub3(cl, cr), scale3(up_u, dot3(sub3(cl, cr), up_u)));
            let l = norm3(lr).max(1e-5);
            let er = scale3(lr, 1.0 / l);
            (er, unit3(sub3(up_u, scale3(er, dot3(up_u, er)))), (0.5 * l).max(1e-4))
        }
        _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.026 * ctx.s),
    };
    struct SphTri { a: usize, b: usize, c: usize, u1: f64, v1: f64, u2: f64, v2: f64, inv_det: f64, w_mod: f64, w_tc: f64, tgt_n: D3 }
    let mut sph_tris = Vec::with_capacity(roi_t.len());
    for (idx_t, &ti) in roi_t.iter().enumerate() {
        let k = tri_kinds[idx_t];
        if !(1..=3).contains(&k) { continue; }
        let [a, b, c] = ctx.face_tris[ti];
        let (r0, r1, r2) = (ctx.rest[a], ctx.rest[b], ctx.rest[c]);
        let rn_raw = cross3(sub3(r1, r0), sub3(r2, r0));
        let ra2 = norm3(rn_raw);
        if ra2 <= 1e-10 { continue; }
        let (rn, c_rest) = (scale3(rn_raw, 1.0 / ra2), scale3(add3(add3(r0, r1), r2), 1.0 / 3.0));
        let rel = sub3(c_rest, st);
        let (dx, dy_raw, eps, f) = (dot3(rel, e_right), dot3(rel, e_up), 0.04 * half_mw, 0.98 * half_mw);
        let dy = if dy_raw.abs() >= eps { dy_raw } else if k == 1 { eps } else if k == 2 { -eps } else if dy_raw >= 0.0 { eps } else { -eps };
        let n2 = |x: f64, y: f64| { let l = (x * x + y * y).sqrt(); if l > 1e-9 { (x / l, y / l) } else { (0.0, 1.0) } };
        let ((u1x, u1y), (u2x, u2y)) = (n2(dx + f, dy), n2(dx - f, dy));
        let (rx, ry) = n2(u1x + u2x, u1y + u2y);
        let u_3d = add3(scale3(e_right, -ry), scale3(e_up, rx));
        let u_proj = sub3(u_3d, scale3(rn, dot3(u_3d, rn)));
        let (dr1, dr2) = (sub3(r1, r0), sub3(r2, r0));
        let t_u = if norm3(u_proj) > 1e-5 { unit3(u_proj) } else { unit3(dr1) };
        let t_v = unit3(cross3(rn, t_u));
        let (u1, v1, u2, v2) = (dot3(dr1, t_u), dot3(dr1, t_v), dot3(dr2, t_u), dot3(dr2, t_v));
        let det = u1 * v2 - u2 * v1;
        if det.abs() <= 1e-12 { continue; }
        let w_mod = if k == 3 { 1.0 } else { ((dx.abs() / half_mw - 0.84) / 0.16).clamp(0.0, 1.0) };
        let v_avg = (v_rad[a].max(0.0) + v_rad[b].max(0.0) + v_rad[c].max(0.0)) / 3.0;
        let w_tc = 0.42 * (1.0 - ss5(0.34, 0.68, v_avg)) * (1.0 - ss5(0.14, 0.76, dx.abs() / half_mw));
        sph_tris.push(SphTri { a, b, c, u1, v1, u2, v2, inv_det: 1.0 / det, w_mod, w_tc, tgt_n: tgt_tris[idx_t].0 });
    }

    // Precompute seam-welded rest cotangent weights (`cot(90°) == 0` on quad diagonals -> zero valence bias!).
    let mut cot_map: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for &ti in roi_t {
        let [a, b, c] = ctx.face_tris[ti];
        if [a, b, c].iter().any(|&v| has_oral[v] && !has_lip[v]) { continue; }
        for (p, u, v) in [(a, b, c), (b, c, a), (c, a, b)] {
            let (wu, wv) = (weld_rep[u], weld_rep[v]);
            if wu == wv { continue; }
            let (e1, e2) = (sub3(ctx.rest[u], ctx.rest[p]), sub3(ctx.rest[v], ctx.rest[p]));
            let cr = norm3(cross3(e1, e2));
            if cr > 1e-11 {
                let ct = (dot3(e1, e2) / cr).clamp(0.02, 4.0);
                *cot_map.entry(if wu < wv { (wu, wv) } else { (wv, wu) }).or_insert(0.0) += 0.5 * ct;
            }
        }
    }
    let mut cot_adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); ctx.nv];
    for (&(wu, wv), &w) in &cot_map { cot_adj[wu].push((wv, w)); cot_adj[wv].push((wu, w)); }
    let eps_aniso = (0.00018 * ctx.s) * (0.00018 * ctx.s);

    let (mut posed_n, mut teeth_dp, mut svd_dp, mut svd_cnt) =
        (vec![[0.0; 3]; ctx.nv], vec![[0.0; 3]; ctx.nv], vec![[0.0; 3]; ctx.nv], vec![0.0f64; ctx.nv]);
    let n_e = roi_e.len();
    for it in 0..32usize {
        // 1. Wide $C^2$ bore, mucosal-sleeve & incisal tooth-seal guard.
        let r0_gain = if it < 22 { 0.78 * (1.0 - 0.55 * (it as f64 / 22.0)) } else { 0.16 * (1.0 - (it - 22) as f64 / 10.0) };
        for &vi in roi_v {
            if is_locked(vi) { continue; }
            let ax = q_bore_tgt[vi][0].abs();
            let w_cen = 1.0 - 0.18 * ss5(0.55 * a_bore, 1.00 * a_bore, ax);
            let ka = if is_ring0[vi] { r0_gain * w_cen }
                else if v_rad[vi] < 0.0 { 0.62 * w_cen * (1.0 - (-v_rad[vi] / 0.54).clamp(0.0, 1.0)) }
                else if it < 10 && v_rad[vi] <= 0.55 { 0.15 * w_cen * (1.0 - it as f64 / 10.0) }
                else { 0.0 };
            if ka > 1e-4 { q[vi] = add3(scale3(q_bore_tgt[vi], ka), scale3(q[vi], 1.0 - ka)); }
            if it < 28 && is_ring0[vi] {
                let wg = 1.0 - ss5(0.68 * a_bore, 0.92 * a_bore, q[vi][0].abs());
                let y_mid = 0.5 * (up_inc_y + lo_inc_y);
                if wg > 1e-4 && q_bore_tgt[vi][1] > y_mid && q[vi][1] > up_inc_y - 0.00032 * ctx.s {
                    q[vi][1] += ((up_inc_y - 0.00032 * ctx.s) - q[vi][1]) * wg;
                } else if wg > 1e-4 && q_bore_tgt[vi][1] <= y_mid && q[vi][1] < lo_inc_y + 0.00032 * ctx.s {
                    q[vi][1] += ((lo_inc_y + 0.00032 * ctx.s) - q[vi][1]) * wg;
                }
            }
        }

        // 2. Seam-welded cotangent × inverse-posed-length zero-shrinkage Taubin fairing!
        {
            let k_tau = if it % 2 == 0 { 0.36 } else { -0.373 };
            let tau_w = if it < 20 { 1.0 } else { 0.55 };
            let prev = q.to_vec();
            for &vi in roi_v {
                if is_locked(vi) || is_ring0[vi] || (has_oral[vi] && !has_lip[vi]) || v_rad[vi] >= 0.995 { continue; }
                let (mut sum, mut wsum) = ([0.0; 3], 0.0);
                for &(nb_r, w_cot) in &cot_adj[weld_rep[vi]] {
                    let d = sub3(prev[nb_r], prev[vi]);
                    let w = w_cot / (dot3(d, d) + eps_aniso);
                    sum = add3(sum, scale3(prev[nb_r], w)); wsum += w;
                }
                if wsum <= 1e-9 { continue; }
                let mut np = add3(prev[vi], scale3(sub3(scale3(sum, 1.0 / wsum), prev[vi]), k_tau * tau_w));
                if ctx.on_mid[vi] { np[0] = 0.0; }
                q[vi] = np;
            }
        }

        // 3. Complete dental SDF barrier BEFORE continuum/edge clamping so final edges never tear!
        dental_barrier::project_dental_barrier_roi(ctx, roi_v, roi_t, &is_locked, teeth, tmin, tmax, 0.00080 * ctx.s, 0.88, true, q, &mut posed_n, &mut teeth_dp);

        // 4. Area (`min_ar = 0.33`), one-way oral edge bounds, and seam-welded Jacobi 2D SVD LAST!
        let n_sub = if it >= 20 { 12usize } else { 4usize };
        for sub in 0..n_sub {
            for (idx_t, &ti) in roi_t.iter().enumerate() {
                let k = tri_kinds[idx_t];
                if k == 4 { continue; }
                let [a, b, c] = ctx.face_tris[ti];
                let a0 = ctx.tri_rest[ti].0;
                if a0 <= 1e-10 { continue; }
                let (tgt_n, tgt_cent) = tgt_tris[idx_t];
                let min_ar = if k == 0 { 0.33 } else { 0.315 };
                let pn = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                let (pnl, ua) = (norm3(pn), 0.5 * norm3(pn));
                let bad_orient = pnl <= 1e-10 || dot3(pn, tgt_n) < 0.05 * pnl;
                if ua >= min_ar * a0 && !bad_orient { continue; }
                if bad_orient {
                    let cent = scale3(add3(add3(q[a], q[b]), q[c]), 1.0 / 3.0);
                    for vi in [a, b, c] {
                        if mobw(vi) > 0.0 {
                            q[vi] = add3(q[vi], scale3(sub3(add3(cent, sub3(q_bore_tgt[vi], tgt_cent)), q[vi]), 0.35 * mobw(vi)));
                            if ctx.on_mid[vi] { q[vi][0] = 0.0; }
                        }
                    }
                    continue;
                }
                let nh = scale3(pn, 1.0 / pnl);
                let g = [scale3(cross3(nh, sub3(q[c], q[b])), 0.5), scale3(cross3(nh, sub3(q[a], q[c])), 0.5), scale3(cross3(nh, sub3(q[b], q[a])), 0.5)];
                let w = [mobw(a), mobw(b), mobw(c)];
                let den = w[0] * dot3(g[0], g[0]) + w[1] * dot3(g[1], g[1]) + w[2] * dot3(g[2], g[2]);
                if den <= 1e-16 { continue; }
                let (lam, cap) = (0.72 * (min_ar * a0 - ua) / den, 0.20 * a0.sqrt());
                for (ki, vi) in [a, b, c].into_iter().enumerate().filter(|&(ki, _)| w[ki] > 0.0) {
                    let mut dp = scale3(g[ki], w[ki] * lam);
                    if norm3(dp) > cap { dp = scale3(dp, cap / norm3(dp)); }
                    if ctx.on_mid[vi] { dp[0] = 0.0; }
                    q[vi] = add3(q[vi], dp);
                }
            }

            for ei in 0..n_e {
                let ridx = if (it + sub) % 2 == 0 { ei } else { n_e - 1 - ei };
                let (u, v, l0) = roi_e[ridx];
                let (u_in, v_in) = (has_oral[u] && !has_lip[u], has_oral[v] && !has_lip[v]);
                let (mu, mv) = (if !u_in && v_in { 0.0 } else { mobw(u) }, if !v_in && u_in { 0.0 } else { mobw(v) });
                if mu + mv < 1e-6 { continue; }
                let ((lo_r, hi_r), d) = (edge_bounds[ridx], sub3(q[v], q[u]));
                let l = norm3(d);
                if l < 1e-8 { continue; }
                let tgt = if l / l0 > hi_r { hi_r * l0 } else if l / l0 < lo_r { lo_r * l0 } else { continue };
                let step = scale3(d, ((l - tgt) / l) * 0.85);
                let (mut du, mut dv) = (scale3(step, mu / (mu + mv)), scale3(step, -mv / (mu + mv)));
                if ctx.on_mid[u] { du[0] = 0.0; }
                if ctx.on_mid[v] { dv[0] = 0.0; }
                q[u] = add3(q[u], du); q[v] = add3(q[v], dv);
            }
            HeadElasticCtx::sync_seams_slice(&roi_seams, q);

            for &vi in roi_v { let r = weld_rep[vi]; svd_dp[r] = [0.0; 3]; svd_cnt[r] = 0.0; }
            for st_t in &sph_tris {
                let (wa, wb, wc) = (mobw(st_t.a), mobw(st_t.b), mobw(st_t.c));
                if wa + wb + wc <= 1e-6 { continue; }
                let (dp1, dp2) = (sub3(q[st_t.b], q[st_t.a]), sub3(q[st_t.c], q[st_t.a]));
                let fu = scale3(sub3(scale3(dp1, st_t.v2), scale3(dp2, st_t.v1)), st_t.inv_det);
                let fv = scale3(sub3(scale3(dp2, st_t.u1), scale3(dp1, st_t.u2)), st_t.inv_det);
                let (lu, lv) = (norm3(fu), norm3(fv));
                let fv_d = if lv > 1e-9 { scale3(fv, lv.clamp(0.870, 1.42) / lv) } else { fv };
                let fu_d = if st_t.w_tc <= 1e-4 {
                    let mut fd = if lu > 1e-9 { scale3(fu, lu.clamp(0.268, 1.40) / lu) } else { fu };
                    if norm3(cross3(fd, fv_d)) < 0.298 && norm3(fv_d) > 1e-8 {
                        let fh = unit3(fv_d);
                        let fp = sub3(fd, scale3(fh, dot3(fd, fh)));
                        if norm3(fp) > 1e-8 {
                            fd = add3(scale3(fh, dot3(fd, fh)), scale3(unit3(fp), 0.304 / norm3(fv_d)));
                            if norm3(fd) > 1.40 { fd = scale3(fd, 1.40 / norm3(fd)); }
                        }
                    }
                    fd
                } else {
                    let lv_d = norm3(fv_d).max(1e-8);
                    let fv_h = scale3(fv_d, 1.0 / lv_d);
                    let fu_par = dot3(fu, fv_h);
                    let fu_pr = sub3(fu, scale3(fv_h, fu_par));
                    let tc_raw = cross3(fv_h, st_t.tgt_n);
                    let tc = if dot3(tc_raw, fu_pr) < 0.0 { scale3(tc_raw, -1.0) } else { tc_raw };
                    let p_raw = if norm3(tc) > 0.25 && norm3(fu_pr) > 1e-8 {
                        add3(scale3(unit3(fu_pr), 1.0 - st_t.w_tc), scale3(unit3(tc), st_t.w_tc))
                    } else if norm3(fu_pr) > 1e-8 { unit3(fu_pr) } else { unit3(tc) };
                    let p_dir = unit3(sub3(p_raw, scale3(fv_h, dot3(p_raw, fv_h))));
                    let wp_tgt = dot3(fu, p_dir).max(0.0).clamp((0.304 / lv_d).max(0.245), 1.36);
                    let wp_min = (0.268 * 0.268 - fu_par * fu_par).max(wp_tgt * wp_tgt).sqrt();
                    let mut fd = add3(scale3(fv_h, fu_par), scale3(p_dir, wp_min));
                    if norm3(fd) > 1.40 { fd = scale3(fd, 1.40 / norm3(fd)); }
                    fd
                };
                let (fu_n, fv_n) = if st_t.w_mod <= 1e-4 { (fu_d, fv_d) } else {
                    let (c11, c22, c12) = (dot3(fu, fu), dot3(fv, fv), dot3(fu, fv));
                    let (sth, cth) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * c12, c11 - c22));
                    let (g1, g2) = (add3(scale3(fu, cth), scale3(fv, sth)), add3(scale3(fu, -sth), scale3(fv, cth)));
                    let (s1, s2) = (norm3(g1), norm3(g2));
                    let (s1t, s2t) = if s1 <= s2 {
                        let a1 = s1.clamp(0.268, 1.40); (a1, s2.clamp((0.304 / a1).max(0.870), 1.42))
                    } else {
                        let a2 = s2.clamp(0.268, 1.40); (s1.clamp((0.304 / a2).max(0.870), 1.42), a2)
                    };
                    let (g1c, g2c) = (if s1 > 1e-9 { scale3(g1, s1t / s1) } else { g1 }, if s2 > 1e-9 { scale3(g2, s2t / s2) } else { g2 });
                    let (fup, fvp) = (sub3(scale3(g1c, cth), scale3(g2c, sth)), add3(scale3(g1c, sth), scale3(g2c, cth)));
                    (add3(scale3(fu_d, 1.0 - st_t.w_mod), scale3(fup, st_t.w_mod)), add3(scale3(fv_d, 1.0 - st_t.w_mod), scale3(fvp, st_t.w_mod)))
                };
                let sev = norm3(sub3(fu_n, fu)).max(norm3(sub3(fv_n, fv)));
                if sev <= 1e-5 { continue; }
                let (dp1_n, dp2_n) = (add3(scale3(fu_n, st_t.u1), scale3(fv_n, st_t.v1)), add3(scale3(fu_n, st_t.u2), scale3(fv_n, st_t.v2)));
                let (mut d0, mut d1, mut d2) = ([0.0; 3], [0.0; 3], [0.0; 3]);
                for ax_i in 0..3 {
                    let m_of = |vi: usize, wi: f64| if wi <= 1e-6 || (ax_i == 0 && ctx.on_mid[vi]) { 1e6 } else { 1.0 / wi };
                    let (ma, mb, mc) = (m_of(st_t.a, wa), m_of(st_t.b, wb), m_of(st_t.c, wc));
                    d0[ax_i] = (mb * (dp1[ax_i] - dp1_n[ax_i]) + mc * (dp2[ax_i] - dp2_n[ax_i])) / (ma + mb + mc);
                    d1[ax_i] = d0[ax_i] + (dp1_n[ax_i] - dp1[ax_i]); d2[ax_i] = d0[ax_i] + (dp2_n[ax_i] - dp2[ax_i]);
                }
                let wt = 1.0 + 18.0 * sev;
                for (vi, wi, di) in [(st_t.a, wa, d0), (st_t.b, wb, d1), (st_t.c, wc, d2)] {
                    if wi > 1e-6 { let r = weld_rep[vi]; svd_dp[r] = add3(svd_dp[r], scale3(di, wt)); svd_cnt[r] += wt; }
                }
            }
            for &vi in roi_v {
                let r = weld_rep[vi];
                if svd_cnt[r] > 1e-8 && !is_locked(vi) {
                    let mut step = scale3(svd_dp[r], 0.80 / svd_cnt[r]);
                    if ctx.on_mid[vi] { step[0] = 0.0; }
                    q[vi] = add3(q[vi], step);
                }
            }
        }
        mirror_sync_roi(ctx, roi_v, &roi_seams, q);
    }

    // 5. Final strain-safe cotangent × inverse-posed-length Taubin polish (`sw = 0..14`).
    let (mut v_sph, mut v_edg, mut v_tri, mut weld_grp) = (vec![Vec::new(); ctx.nv], vec![Vec::new(); ctx.nv], vec![Vec::new(); ctx.nv], vec![Vec::new(); ctx.nv]);
    for &vi in roi_v { weld_grp[weld_rep[vi]].push(vi); }
    for (si, st_t) in sph_tris.iter().enumerate() { for vi in [st_t.a, st_t.b, st_t.c] { v_sph[weld_rep[vi]].push(si); } }
    for (idx_t, &ti) in roi_t.iter().enumerate() { if tri_kinds[idx_t] != 4 { for vi in ctx.face_tris[ti] { v_tri[weld_rep[vi]].push(idx_t); } } }
    for (ei, &(u, v, _)) in roi_e.iter().enumerate() { if !((has_oral[u] && !has_lip[u]) || (has_oral[v] && !has_lip[v])) { v_edg[weld_rep[u]].push(ei); v_edg[weld_rep[v]].push(ei); } }
    for sw in 0..14usize {
        let (k_tau, prev) = (if sw % 2 == 0 { 0.22 } else { -0.226 }, q.to_vec());
        let mut next_q = prev.clone();
        for &vi in roi_v {
            let r = weld_rep[vi];
            if vi != r || is_locked(vi) || is_ring0[vi] || (has_oral[vi] && !has_lip[vi]) || v_rad[vi] >= 0.995 || ctx.rest[vi][0] < -1e-4 { continue; }
            let (mut sum, mut wsum) = ([0.0; 3], 0.0);
            for &(nb_r, w_cot) in &cot_adj[r] { let d = sub3(prev[nb_r], prev[vi]); let w = w_cot / (dot3(d, d) + eps_aniso); sum = add3(sum, scale3(prev[nb_r], w)); wsum += w; }
            if wsum <= 1e-9 { continue; }
            let mut delta = scale3(sub3(scale3(sum, 1.0 / wsum), prev[vi]), k_tau);
            if ctx.on_mid[vi] { delta[0] = 0.0; }
            let (rm_opt, old_p) = (if ctx.on_mid[vi] { None } else { ctx.mirror_of[vi].map(|m| weld_rep[m]) }, prev[vi]);
            for al in [1.0, 0.5, 0.25] {
                let cand = add3(old_p, scale3(delta, al));
                for &gv in &weld_grp[r] { q[gv] = cand; }
                if let Some(rm) = rm_opt { for &gv in &weld_grp[rm] { q[gv] = [-cand[0], cand[1], cand[2]]; } }
                let tri_ok = v_tri[r].iter().all(|&idx_t| {
                    let ([a, b, c], a0) = (ctx.face_tris[roi_t[idx_t]], ctx.tri_rest[roi_t[idx_t]].0);
                    a0 <= 1e-10 || (0.5 * norm3(cross3(sub3(q[b], q[a]), sub3(q[c], q[a]))) >= 0.270 * a0
                        && dot3(unit3(cross3(sub3(q[b], q[a]), sub3(q[c], q[a]))), unit3(cross3(sub3(prev[b], prev[a]), sub3(prev[c], prev[a])))) > 0.35)
                });
                let edg_ok = tri_ok && v_edg[r].iter().all(|&ei| {
                    let (u, v, l0) = roi_e[ei];
                    let er = norm3(sub3(q[v], q[u])) / l0.max(1e-9);
                    if edge_is_outer[ei] { (0.514..=1.86).contains(&er) } else { (0.228..=1.56).contains(&er) }
                });
                let sph_ok = edg_ok && v_sph[r].iter().all(|&si| {
                    let st_t = &sph_tris[si];
                    let (dp1, dp2) = (sub3(q[st_t.b], q[st_t.a]), sub3(q[st_t.c], q[st_t.a]));
                    let fu = scale3(sub3(scale3(dp1, st_t.v2), scale3(dp2, st_t.v1)), st_t.inv_det);
                    let fv = scale3(sub3(scale3(dp2, st_t.u1), scale3(dp1, st_t.u2)), st_t.inv_det);
                    let (lu, lv, ar) = (norm3(fu), norm3(fv), norm3(cross3(fu, fv)));
                    let (eu, ev) = if st_t.w_mod <= 1e-4 { (lu, lv) } else {
                        let (c11, c22, c12) = (dot3(fu, fu), dot3(fv, fv), dot3(fu, fv));
                        let disc = ((c11 - c22) * (c11 - c22) + 4.0 * c12 * c12).max(0.0).sqrt();
                        let (smin, smax) = ((0.5 * (c11 + c22 - disc)).max(0.0).sqrt(), (0.5 * (c11 + c22 + disc)).max(0.0).sqrt());
                        (lu * (1.0 - st_t.w_mod) + smin * st_t.w_mod, lv * (1.0 - st_t.w_mod) + smax * st_t.w_mod)
                    };
                    let rlo = if eu <= 1.0 { 0.785 } else { 0.785 / dmath::exp_f64(0.55 * dmath::ln_f64(eu)) };
                    (0.245..=1.482).contains(&eu) && (rlo..=1.536).contains(&ev) && ar >= 0.270
                });
                if sph_ok && (ctx.is_oral_interior[vi] || norm3(dental_barrier::labial_teeth_push_barrier(cand, teeth, tmin, tmax, ctx.s, 0.00055 * ctx.s)) <= 1e-9) {
                    for &gv in &weld_grp[r] { next_q[gv] = cand; }
                    if let Some(rm) = rm_opt { for &gv in &weld_grp[rm] { next_q[gv] = [-cand[0], cand[1], cand[2]]; } }
                    break;
                }
            }
            for &gv in &weld_grp[r] { q[gv] = old_p; }
            if let Some(rm) = rm_opt { for &gv in &weld_grp[rm] { q[gv] = [-old_p[0], old_p[1], old_p[2]]; } }
        }
        q.copy_from_slice(&next_q);
        mirror_sync_roi(ctx, roi_v, &roi_seams, q);
    }
}

/// Computes `eyelid_l/r` (`eyelid_upper_l/r`) and `eyelid_lo_l/r` (`eyelid_lower_l/r`) LBS skinning
/// matrices in exact lockstep with `FaceBones::solve_hybrid` (`DISC-A8`).
pub(super) fn build_eyelid_blink_skin_mats(rig: &Rig, close_l: f64, close_r: f64) -> Vec<Affine3> {
    let has_lo = rig.bones.iter().any(|b| matches!(b.name.as_str(), "eyelid_lo_l" | "eyelid_lo_r" | "eyelid_lower_l" | "eyelid_lower_r"));
    let arc = |u: f64, up: bool| if u.clamp(0.0, 1.0) <= 1e-6 || (!up && !has_lo) { ([0.0; 3], [0.0; 3]) }
        else { ([0.0; 3], [if up { 10.0 } else { -4.0 } * u.clamp(0.0, 1.0), 0.0, 0.0]) };
    let (nb, mut bind_w, mut posed_w) = (rig.bones.len(), vec![Affine3::ID; rig.bones.len()], vec![Affine3::ID; rig.bones.len()]);
    for (i, b) in rig.bones.iter().enumerate() {
        let hp = b.head.map(f64::from);
        let lt = match b.parent { Some(p) if p < i => sub3(hp, rig.bones[p].head.map(f64::from)), _ => hp };
        let (dm, dr) = match b.name.as_str() {
            "eyelid_l" | "eyelid_upper_l" => arc(close_l, true), "eyelid_r" | "eyelid_upper_r" => arc(close_r, true),
            "eyelid_lo_l" | "eyelid_lower_l" => arc(close_l, false), "eyelid_lo_r" | "eyelid_lower_r" => arc(close_r, false),
            _ => ([0.0; 3], [0.0; 3]),
        };
        let (bl, pl) = (Affine3 { cols: Affine3::ID.cols, t: lt }, Affine3::from_trs(add3(lt, dm), dr, [1.0; 3]));
        bind_w[i] = match b.parent { Some(p) if p < i => bind_w[p].compose(&bl), _ => bl };
        posed_w[i] = match b.parent { Some(p) if p < i => posed_w[p].compose(&pl), _ => pl };
    }
    (0..nb).map(|i| posed_w[i].compose(&bind_w[i].inv_rigid())).collect()
}

/// Applies spherical eyelid-bone LBS skinning in place to `positions` for unit-test verification.
#[cfg(test)]
#[allow(dead_code)]
pub(in super::super) fn apply_eyelid_skin_to_positions(mesh: &MeshData, rig: &Rig, close_l: f64, close_r: f64, positions: &mut [[f32; 3]]) {
    let nv = positions.len();
    if mesh.joints.len() != nv || mesh.weights.len() != nv || rig.bones.is_empty() { return; }
    let mats = build_eyelid_blink_skin_mats(rig, close_l, close_r);
    for (vi, p) in positions.iter_mut().enumerate() {
        *p = vert_skin_affine(mesh, &mats, vi).apply(p.map(f64::from)).map(|v| v as f32);
    }
}
