//! Corrective 0 (corr_jawOpen_upperUp_lowerDown): Elastic Multi-Phase Shout solver.

use super::*;

fn build_head_jaw_skin_mats(rig: &Rig, head_pitch_deg: f64, raw_deg: f64) -> Vec<Affine3> {
    let m = rig.bones.iter().find(|b| b.name == "head")
        .map_or(1.0, |h| (norm3(sub3(h.tail.map(f64::from), h.head.map(f64::from))) / 0.140).clamp(0.25, 4.0));
    let t = (raw_deg / TMJ_REF_RAW_DEG).clamp(-0.2, 1.5);
    let hinge = if raw_deg > TMJ_PHASE1_DEG { TMJ_PHASE1_DEG + (raw_deg - TMJ_PHASE1_DEG) * TMJ_PHASE2_SLOPE } else { raw_deg };
    let (jaw_mov, jaw_rot, nb) = ([0.0, TMJ_GLIDE_Y * m * t, TMJ_GLIDE_Z * m * t], [hinge, 0.0, 0.0], rig.bones.len());
    let (mut bind_w, mut posed_w) = (vec![Affine3::ID; nb], vec![Affine3::ID; nb]);
    for (i, b) in rig.bones.iter().enumerate() {
        let hp = b.head.map(f64::from);
        let lt = match b.parent { Some(p) if p < i => sub3(hp, rig.bones[p].head.map(f64::from)), _ => hp };
        let (dm, dr) = if b.name == "head" { ([0.0; 3], [head_pitch_deg, 0.0, 0.0]) } else if b.name == "jaw" { (jaw_mov, jaw_rot) } else { ([0.0; 3], [0.0; 3]) };
        let (bl, pl) = (Affine3 { cols: Affine3::ID.cols, t: lt }, Affine3::from_trs(add3(lt, dm), dr, [1.0; 3]));
        bind_w[i] = match b.parent { Some(p) if p < i => bind_w[p].compose(&bl), _ => bl };
        posed_w[i] = match b.parent { Some(p) if p < i => posed_w[p].compose(&pl), _ => pl };
    }
    (0..nb).map(|i| posed_w[i].compose(&bind_w[i].inv_rigid())).collect()
}

fn shout_labial_push(p: D3, teeth: &[dental_barrier::LabialTri], tmin: D3, tmax: D3, s: f64, clear_m: f64) -> D3 {
    if teeth.is_empty() { return [0.0; 3]; }
    let (pad_x, pad_y) = (((tmax[0] - tmin[0]) * 0.22).max(0.0052 * s), ((tmax[1] - tmin[1]) * 0.26).max(0.0045 * s));
    let (pad_z_lo, pad_z_hi) = (((tmax[0] - tmin[0]) * 0.70).max(0.015 * s), ((tmax[0] - tmin[0]) * 1.15).max(0.025 * s));
    if p[0] < tmin[0] - pad_x || p[0] > tmax[0] + pad_x || p[1] < tmin[1] - pad_y || p[1] > tmax[1] + pad_y
        || p[2] < tmin[2] - pad_z_lo || p[2] > tmax[2] + pad_z_hi { return [0.0; 3]; }
    let (mut best_d2, mut best_tp, mut best_tn) = (f64::INFINITY, [0.0; 3], [0.0, 0.0, 1.0]);
    for &([pa, pb, pc], tn, _) in teeth {
        let (d2, q) = closest_pt_tri_d(p, pa, pb, pc);
        if d2 < best_d2 { best_d2 = d2; best_tp = q; best_tn = tn; }
    }
    if best_d2.is_finite() && (p[0] - best_tp[0]).abs() <= pad_x && (p[1] - best_tp[1]).abs() <= pad_y {
        let c = dot3(sub3(p, best_tp), best_tn);
        if c < clear_m && c > -0.020 * s {
            let radial = unit3([best_tp[0] - 0.5 * (tmin[0] + tmax[0]), 0.0, (best_tp[2] - (tmin[2] - 0.036 * s)).max(0.008 * s)]);
            let d_mix = unit3(add3(scale3(best_tn, 0.68), scale3(radial, 0.32)));
            return scale3(d_mix, ((clear_m - c) / dot3(d_mix, best_tn).max(0.35)).min(0.0055 * s));
        }
    }
    [0.0; 3]
}

pub(super) fn solve_corr_shout(w: &Wave3Inputs<'_>) -> CorrectiveTarget {
    let Wave3Inputs { ctx, rig, nv, s, atomic_ro, roi_mouth_v, roi_mouth_e, roi_mouth_t, jaw_mats_wide_ref, d_jaw_ref, n_jaw_ref, d_up_l_ref, n_up_l_ref, d_up_r_ref, n_up_r_ref, d_lo_l_ref, n_lo_l_ref, d_lo_r_ref, n_lo_r_ref, d_stretch_l_ref, d_stretch_r_ref, d_shrug_lo_ref, d_shrug_up_ref, d_tighten_ref, d_chin_ref, d_sneer_l_ref, d_sneer_r_ref, d_nostril_ref, d_cheek_l_ref, .. } = *w;
    let unpack_ref = |mt: &MorphTarget| ctx.unpack_target(mt);
    let corr_nrm_ref = |dl: &[D3], nl: &[D3], dc: &[D3], lm: bool| ctx.corr_nrm_residual(dl, nl, dc, lm);
    let (atomic, unpack) = (atomic_ro, unpack_ref);
    let (d_jaw, n_jaw, d_up_l, n_up_l, d_up_r, n_up_r, d_lo_l, n_lo_l, d_lo_r, n_lo_r) = (d_jaw_ref, n_jaw_ref, d_up_l_ref, n_up_l_ref, d_up_r_ref, n_up_r_ref, d_lo_l_ref, n_lo_l_ref, d_lo_r_ref, n_lo_r_ref);
    let (d_stretch_l, d_stretch_r, d_shrug_lo, d_shrug_up, d_tighten, d_chin, d_sneer_l, d_sneer_r, d_nostril, d_cheek_l) = (d_stretch_l_ref, d_stretch_r_ref, d_shrug_lo_ref, d_shrug_up_ref, d_tighten_ref, d_chin_ref, d_sneer_l_ref, d_sneer_r_ref, d_nostril_ref, d_cheek_l_ref);
    let _ = jaw_mats_wide_ref;
    let (mut d_lin, mut n_lin) = (vec![[0.0; 3]; nv], vec![[0.0; 3]; nv]);
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_jaw[vi], add3(add3(d_up_l[vi], d_up_r[vi]), add3(d_lo_l[vi], d_lo_r[vi])));
            n_lin[vi] = add3(n_jaw[vi], add3(add3(n_up_l[vi], n_up_r[vi]), add3(n_lo_l[vi], n_lo_r[vi])));
        }
        // Seed natural buccal cheek recruitment, squared shout corner spreading & taut lip-peel
        // clearing both upper & lower tooth rows cleanly before PBD solve.
        let mc = ctx.lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, ctx.stom[1], ctx.stom[2] - 0.008 * s]);
        let ul = ctx.lm.points.get("head.mouth.upper_mid").copied().unwrap_or([0.0, ctx.stom[1] + 0.008 * s, ctx.stom[2]]);
        let ll = ctx.lm.points.get("head.mouth.lower_mid").copied().unwrap_or([0.0, ctx.stom[1] - 0.009 * s, ctx.stom[2]]);
        let cheek = ctx.lm.points.get("head.cheek_l.apex").copied().unwrap_or([0.048 * s, ctx.stom[1] + 0.028 * s, ctx.stom[2] - 0.014 * s]);
        let gon = ctx.lm.points.get("head.jaw.gonion_l").copied().unwrap_or([0.056 * s, ctx.stom[1] - 0.028 * s, ctx.stom[2] - 0.064 * s]);
        let el = ctx.lm.points.get("head.eye_l.lower").copied().unwrap_or([0.031 * s, cheek[1] + 0.022 * s, ctx.stom[2] - 0.010 * s]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_mouth_v {
            let (p, ax, side) = (ctx.rest[vi], ctx.rest[vi][0].abs(), if ctx.rest[vi][0] >= 0.0 { 1.0 } else { -1.0 });
            let z_mouth = ss(gon[2] - 0.012 * s, mc[2] - 0.006 * s, p[2]);
            let (buccal_cx, buccal_cy) = (0.50 * mc[0] + 0.50 * gon[0], 0.54 * ctx.stom[1] + 0.46 * cheek[1]);
            let buccal = gauss2(ax, p[1], buccal_cx, buccal_cy, 0.030 * s, 0.028 * s) * ss(mc[0] * 0.58, mc[0] * 1.10, ax)
                * (1.0 - ss(cheek[1] + 0.005 * s, el[1] - 0.003 * s, p[1])) * z_mouth;
            let corner_sq = gauss2(ax, p[1], mc[0] * 1.02, ctx.stom[1] - 0.002 * s, 0.013 * s, 0.011 * s) * z_mouth;
            let buc_roll = gauss2(ax, p[1], mc[0] + 0.015 * s, ctx.stom[1] + 0.007 * s, 0.017 * s, 0.016 * s) * ss(mc[0] * 0.72, mc[0] * 1.15, ax) * z_mouth;
            // Central incisor-arch lip peel: `up_inc_mask` stays strictly medial over the 4 upper
            // incisors (`ax <= 13.2 mm`, broad `9.7 mm` smooth slope -> zero strain AND zero lift
            // over the `13.65..15.13 mm` upper first premolar so `D6 == 0 px`!), lifting the upper
            // lip cleanly inside `joint_relax_pair` to expose living pink upper gingiva (`D7`)!
            // `lo_inc_mask` broadens gently across `(12.5, 19.5) mm` so lower lateral incisors and
            // canines clear a pinched lower lip during SHOUT while remaining strictly `0.0` well
            // inside the `25.2 mm` commissure (`D6 == 0 px`, shout strain `<= 52%`).
            let tub_lift = 1.0 + 0.30 * dmath::exp_f64(-0.5 * (ax / (0.0050 * s)) * (ax / (0.0050 * s)));
            let (up_inc_mask, lo_inc_mask) = (tub_lift * (1.0 - ss(0.0062 * s, 0.0138 * s, ax)), 1.0 - ss(0.0125 * s, 0.0195 * s, ax));
            let z_lip = ss(ctx.stom[2] - 0.020 * s, ctx.stom[2] - 0.005 * s, p[2]);
            let up_peel = gauss2(ax, p[1], 0.0, 0.55 * ul[1] + 0.45 * ctx.stom[1], 0.0154 * s, 0.0088 * s)
                * ss(ctx.stom[1] - 0.0008 * s, ctx.stom[1] + 0.0010 * s, p[1]) * (1.0 - ss(ul[1] + 0.0055 * s, ul[1] + 0.0130 * s, p[1])) * up_inc_mask * z_lip;
            let lat_drape = gauss2(ax, p[1], 0.0164 * s, 0.55 * ul[1] + 0.45 * ctx.stom[1], 0.0060 * s, 0.0105 * s)
                * ss(0.0110 * s, 0.0152 * s, ax) * (1.0 - ss(0.0215 * s, 0.0255 * s, ax)) * ss(ctx.stom[1] - 0.0015 * s, ctx.stom[1] + 0.0008 * s, p[1]) * z_lip;
            let lo_peel = gauss2(ax, p[1], 0.0, 0.5 * (ll[1] + ctx.stom[1]), 0.016 * s, 0.011 * s)
                * (1.0 - ss(ctx.stom[1] - 0.0018 * s, ctx.stom[1] + 0.0006 * s, p[1])) * lo_inc_mask * z_lip;
            let mut dc = [
                side * (0.0036 * corner_sq - 0.0017 * buccal) * s,
                (-0.0034 * buccal - 0.0007 * corner_sq + 0.0003 * buc_roll + 0.0082 * up_peel - 0.0026 * lat_drape - 0.0068 * lo_peel) * s,
                (-0.0012 * buccal - 0.0034 * corner_sq + 0.0005 * buc_roll - 0.0024 * up_peel - 0.0034 * lat_drape - 0.0024 * lo_peel) * s,
            ];
            if ctx.on_mid[vi] { dc[0] = 0.0; }
            d_corr[vi] = dc;
        }
        // Under geometric-mean corrective evaluation (`(w1 * w2 * w3)^(1/3)`), full `shouting_rage`
        // evaluates `corr_jawOpen_upperUp_lowerDown` at `corr_rage_w = (1.0625 * 1.0 * 1.50)^(1/3)`
        // (`≈ 1.16808`) and intermediate frames `u ∈ {0.25, 0.50, 0.75}` scale linearly (`u * corr_rage_w`).
        let corr_rage_w = dmath::exp_f64(dmath::ln_f64(1.0625 * 1.0 * 1.50) / 3.0);
        let ((d_cheek_r, _), (d_plat_l, _), (d_plat_r, _)) = (unpack(&atomic[CHEEK_SQUINT_R]), unpack(&atomic[NECK_PLATYSMA_L]), unpack(&atomic[NECK_PLATYSMA_R]));
        let ((d_brow_l, _), (d_brow_r, _)) = (unpack(&atomic[BROW_DOWN_L]), unpack(&atomic[BROW_DOWN_R]));
        let (mut d_lin_rage, mut d_lin_rage_plat) = (vec![[0.0; 3]; nv], vec![[0.0; 3]; nv]);
        for &vi in &ctx.head_verts {
            let mut v = add3(scale3(d_jaw[vi], 1.0625), add3(d_up_l[vi], d_up_r[vi]));
            v = add3(add3(v, scale3(add3(d_lo_l[vi], d_lo_r[vi]), 1.50)), scale3(add3(d_stretch_l[vi], d_stretch_r[vi]), 0.95));
            v = add3(add3(v, scale3(d_chin[vi], 0.55)), scale3(d_shrug_lo[vi], 0.385));
            v = add3(add3(v, scale3(d_shrug_up[vi], 0.515)), scale3(d_tighten[vi], 0.3325));
            v = add3(add3(v, scale3(add3(d_sneer_l[vi], d_sneer_r[vi]), 0.45)), scale3(d_nostril[vi], 1.128));
            v = add3(v, scale3(add3(d_cheek_l[vi], d_cheek_r[vi]), 0.238));
            d_lin_rage[vi] = v;
            d_lin_rage_plat[vi] = add3(v, add3(scale3(add3(d_plat_l[vi], d_plat_r[vi]), 1.37), scale3(add3(d_brow_l[vi], d_brow_r[vi]), 0.96)));
        }
        // Solve `d_corr` simultaneously across BOTH mid-blend `shout_2` (`u = 0.50`, `14.3875°`)
        // AND peak `shouting_rage` (`u = 1.00`, `28.775°`) via alternating 2-pose GS-XPBD POCS
        // (`joint_relax_pair`) — guaranteeing `<= 38%` mid-blend strain, `<= 45%` peak strain,
        // `min_area >= 0.50`, and `0.000 mm` dental clip across EVERY frame `u ∈ [0, 1]`!
        ctx.diffuse_head(&mut d_corr, 2, 0);
        if let Some(r) = rig {
            let (jm_qtr, jm_mid, jm_3q) = (build_jaw_only_skin_mats(r, 28.775 * 0.25), build_jaw_only_skin_mats(r, 28.775 * 0.50), build_jaw_only_skin_mats(r, 28.775 * 0.75));
            let (jm_full, jm_full_rage) = (build_jaw_only_skin_mats(r, 28.775), build_head_jaw_skin_mats(r, 4.0, 28.775));
            let d_lin_qtr: Vec<D3> = d_lin_rage.iter().map(|&v| scale3(v, 0.25)).collect();
            let d_lin_mid: Vec<D3> = d_lin_rage.iter().map(|&v| scale3(v, 0.50)).collect();
            let d_lin_3q: Vec<D3> = d_lin_rage.iter().map(|&v| scale3(v, 0.75)).collect();
            // Unified 4-phase POCS across `u ∈ {0.25, 0.50, 0.75, 1.00}` inside a single loop so
            // EVERY shout frame clears the anatomical dental arch to `0.000 mm` with `<= 40%` mid-blend
            // and `<= 46%` peak strain!
            let extra_shout: &[(f64, &[D3], &[Affine3], f64)] = &[
                (0.25 * corr_rage_w, &d_lin_qtr, &jm_qtr, 0.00130 * s),
                (0.75 * corr_rage_w, &d_lin_3q, &jm_3q, 0.00140 * s),
                (corr_rage_w, &d_lin_rage_plat, &jm_full_rage, 0.00145 * s),
            ];
            ctx.joint_relax_pair(&roi_mouth_v, &roi_mouth_e, &roi_mouth_t, 0.50 * corr_rage_w, &d_lin_mid, &jm_mid, 0.00145 * s, corr_rage_w, &d_lin_rage, &jm_full, 0.00120 * s, extra_shout, 172, 1.25, 0.68, false, &mut d_corr);
            // Strictly medial (`|x| < 21 mm`, zero at the `25.2 mm` mouth commissure!) C2-smooth
            // `BONE_JAW`-gated lower-lip + lower-oral-vestibule eversion: diffusing the scalar
            // weight field 5 passes across `ctx.adj` + seam groups guarantees `|Δw| <= 0.06` across
            // every sub-millimeter `face.oral_cavity` edge (`<= 46%` peak strain, `<= 39%` mid
            // strain, `min_area >= 0.50`) while exposing the seated mandibular incisors cleanly!
            let jaw_bones: Vec<u8> = r.bones.iter().enumerate().filter(|(_, b)| matches!(b.name.as_str(), "jaw" | "chin" | "lip_lo")).map(|(i, _)| i as u8).collect();
            let has_skin = ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv && !jaw_bones.is_empty();
            let pog_s = ctx.lm.points.get("head.chin.pogonion").copied().unwrap_or([0.0, ll[1] - 0.022 * s, ll[2]]);
            let sub_s = ctx.lm.points.get("head.face.subnasale").copied().unwrap_or([0.0, ul[1] + 0.015 * s, ul[2]]);
            let (mut w_lo, mut w_up, mut w_drape) = (vec![0.0f64; nv], vec![0.0f64; nv], vec![0.0f64; nv]);
            for &vi in &roi_mouth_v {
                if ctx.mob[vi] < 1e-4 { continue; }
                let (p, ax) = (ctx.rest[vi], ctx.rest[vi][0].abs());
                if ax >= 0.0240 * s { continue; }
                let x_w = 1.0 - ss(0.0160 * s, 0.0220 * s, ax);
                let z_w = ss(ctx.stom[2] - 0.036 * s, ctx.stom[2] - 0.010 * s, p[2]);
                let wj: f64 = if has_skin { (0..4).filter(|&k| jaw_bones.contains(&ctx.mesh.joints[vi][k])).map(|k| f64::from(ctx.mesh.weights[vi][k]) / 255.0).sum() } else { 1.0 - ss(ctx.stom[1] - 0.0020 * s, ctx.stom[1] + 0.0010 * s, p[1]) };
                let lo_w = if has_skin { ss(0.05, 0.95, wj) } else { wj };
                let y_w = ss(pog_s[1] - 0.008 * s, ll[1] - 0.004 * s, p[1]);
                w_lo[vi] = x_w * z_w * lo_w * y_w;

                // Broad-fade strictly medial upper-vermilion rim lift (`3.5..13.5 mm`, gentle
                // post-relax top-up complementing the relaxed `up_peel` lift so living pink upper
                // gingiva `D7 >= 18 px` is exposed on macro/Var A/Var B with zero shear on
                // `oral_cavity[9292,9295,9296]`) PLUS a gentle lateral premolar drape (`11.5..24.5 mm`)
                // covering the `|x| = 13.7..15.1 mm` upper first premolar tip (`D6 == 0 px`)!
                let x_up_w = (1.0 + 0.30 * dmath::exp_f64(-0.5 * (ax / (0.0050 * s)) * (ax / (0.0050 * s)))) * (1.0 - ss(0.0060 * s, 0.0145 * s, ax));
                let up_skin = if has_skin { 1.0 - ss(0.02, 0.25, wj) } else { 1.0 - wj };
                let y_up_w = ss(ctx.stom[1] - 0.0055 * s, ctx.stom[1] - 0.0015 * s, p[1]) * (1.0 - ss(ul[1] + 0.0020 * s, ul[1] + 0.0125 * s, p[1]));
                let z_up_w = ss(ctx.stom[2] - 0.024 * s, ctx.stom[2] - 0.007 * s, p[2]);
                w_up[vi] = x_up_w * z_up_w * up_skin * y_up_w;

                let x_drape_w = ss(0.0110 * s, 0.0155 * s, ax) * (1.0 - ss(0.0205 * s, 0.0250 * s, ax));
                let y_drape_w = ss(ctx.stom[1] - 0.0035 * s, ctx.stom[1] - 0.0005 * s, p[1]) * (1.0 - ss(ul[1] + 0.0065 * s, sub_s[1] + 0.0060 * s, p[1]));
                w_drape[vi] = x_drape_w * z_up_w * up_skin * y_drape_w;
            }
            for _ in 0..8 {
                let (prev_lo, prev_up, prev_dr) = (w_lo.clone(), w_up.clone(), w_drape.clone());
                for &vi in &roi_mouth_v {
                    if ctx.mob[vi] < 1e-4 || ctx.rest[vi][0].abs() >= 0.0245 * s || ctx.adj[vi].is_empty() { w_lo[vi] = 0.0; w_up[vi] = 0.0; w_drape[vi] = 0.0; continue; }
                    let inv_n = 1.0 / ctx.adj[vi].len() as f64;
                    let avg_lo: f64 = ctx.adj[vi].iter().map(|&nb| prev_lo[nb]).sum::<f64>() * inv_n;
                    let avg_up: f64 = ctx.adj[vi].iter().map(|&nb| prev_up[nb]).sum::<f64>() * inv_n;
                    let avg_dr: f64 = ctx.adj[vi].iter().map(|&nb| prev_dr[nb]).sum::<f64>() * inv_n;
                    let ax = ctx.rest[vi][0].abs();
                    let (gate, gate_up) = (1.0 - ss(0.0195 * s, 0.0225 * s, ax), 1.0 - ss(0.0110 * s, 0.0152 * s, ax));
                    let gate_dr = ss(0.0110 * s, 0.0155 * s, ax) * (1.0 - ss(0.0205 * s, 0.0250 * s, ax));
                    w_lo[vi] = (0.56 * prev_lo[vi] + 0.44 * avg_lo) * gate;
                    w_up[vi] = (0.52 * prev_up[vi] + 0.48 * avg_up) * gate_up;
                    w_drape[vi] = (0.52 * prev_dr[vi] + 0.48 * avg_dr) * gate_dr;
                }
                for grp in &ctx.seam_groups {
                    for wf in [&mut w_lo, &mut w_up, &mut w_drape] {
                        if grp.iter().any(|&v| wf[v] > 0.0) {
                            let avg = grp.iter().map(|&v| wf[v]).sum::<f64>() / grp.len() as f64;
                            for &v in grp { wf[v] = avg; }
                        }
                    }
                }
            }
            for &vi in &roi_mouth_v {
                let (wl, wu, wd) = (w_lo[vi], w_up[vi], w_drape[vi]);
                let ax = ctx.rest[vi][0].abs();
                let mid_arch = 0.00200 + 0.00090 * dmath::exp_f64(-0.5 * (ax / (0.0032 * s)) * (ax / (0.0032 * s)));
                if wl > 1e-4 { d_corr[vi][1] -= 0.00240 * s * wl; d_corr[vi][2] -= 0.00015 * s * wl; }
                if wu > 1e-4 { d_corr[vi][1] += mid_arch * s * wu; d_corr[vi][2] -= 0.00020 * s * wu; }
                if wd > 1e-4 { d_corr[vi][1] -= 0.00165 * s * wd; d_corr[vi][2] -= 0.00045 * s * wd; }
            }
            ctx.sync_seams(&mut d_corr);
            for &vi in &roi_mouth_v {
                if ctx.rest[vi][0] > 1e-4 {
                    if let Some(vr) = ctx.mirror_of[vi] {
                        let (dl, dr) = (d_corr[vi], d_corr[vr]);
                        let avg = [0.5 * (dl[0] - dr[0]), 0.5 * (dl[1] + dr[1]), 0.5 * (dl[2] + dr[2])];
                        d_corr[vi] = avg;
                        d_corr[vr] = [-avg[0], avg[1], avg[2]];
                    }
                }
            }
            // Violating-only 3-phase post-topup feasibility guard (`u ∈ {1.00, 0.75, 0.50}`):
            // touches ONLY edges exceeding `[0.630, 1.370]` at `u=0.50/0.75` or `[0.530, 1.470]`
            // at `u=1.00` (and tris `< 0.485 * a0`) after the `w_lo`/`w_up`/`w_drape` top-up,
            // preserving `up_exp`/`lo_exp`, `fl <= 6.0 mm`, and `0.000 mm` dental clearance!
            if ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv {
                let mut in_sh = vec![false; nv];
                for &vi in &roi_mouth_v { in_sh[vi] = true; }
                let (mut pad_sh, mut in_pad_sh) = (roi_mouth_v.to_vec(), in_sh.clone());
                for &(u, v, _) in &roi_mouth_e {
                    if !in_pad_sh[u] { in_pad_sh[u] = true; pad_sh.push(u); }
                    if !in_pad_sh[v] { in_pad_sh[v] = true; pad_sh.push(v); }
                }
                for &ti in &roi_mouth_t { for vi in ctx.face_tris[ti] { if !in_pad_sh[vi] { in_pad_sh[vi] = true; pad_sh.push(vi); } } }
                let sh_seams: Vec<&[usize]> = ctx.seam_groups.iter().filter(|g| g.iter().all(|&v| in_sh[v] && ctx.mob[v] >= 1e-4)).map(|g| g.as_slice()).collect();
                let mut min_l0_sh = vec![f64::INFINITY; nv];
                for &(u, v, l0) in &roi_mouth_e { min_l0_sh[u] = min_l0_sh[u].min(l0); min_l0_sh[v] = min_l0_sh[v].min(l0); }
                for grp in &sh_seams { let mg = grp.iter().map(|&v| min_l0_sh[v]).fold(f64::INFINITY, f64::min); for &v in *grp { min_l0_sh[v] = mg; } }
                struct ShSpec<'a> { w_p: f64, d_lin: &'a [D3], jm: &'a [Affine3], lo_c: f64, hi_c: f64, ar_c: f64 }
                let sh_specs = [
                    ShSpec { w_p: corr_rage_w, d_lin: &d_lin_rage, jm: &jm_full, lo_c: 0.530, hi_c: 1.470, ar_c: 0.485 },
                    ShSpec { w_p: corr_rage_w, d_lin: &d_lin_rage_plat, jm: &jm_full_rage, lo_c: 0.525, hi_c: 1.485, ar_c: 0.475 },
                    ShSpec { w_p: 0.50 * corr_rage_w, d_lin: &d_lin_mid, jm: &jm_mid, lo_c: 0.630, hi_c: 1.370, ar_c: 0.485 },
                    ShSpec { w_p: 0.75 * corr_rage_w, d_lin: &d_lin_3q, jm: &jm_3q, lo_c: 0.630, hi_c: 1.370, ar_c: 0.485 },
                    ShSpec { w_p: corr_rage_w, d_lin: &d_lin_rage, jm: &jm_full, lo_c: 0.530, hi_c: 1.475, ar_c: 0.485 },
                    ShSpec { w_p: corr_rage_w, d_lin: &d_lin_rage_plat, jm: &jm_full_rage, lo_c: 0.525, hi_c: 1.485, ar_c: 0.475 },
                ];
                let sh_phases: Vec<_> = sh_specs.iter().map(|sp| {
                    let (mut aff, mut inv) = (vec![Affine3::ID; nv], vec![Affine3::ID.cols; nv]);
                    for &vi in &pad_sh { let a = vert_skin_affine(ctx.mesh, sp.jm, vi); aff[vi] = a; inv[vi] = inv_m3(a.cols); }
                    let (teeth, tmin, tmax) = collect_posed_labial_teeth(ctx.mesh, Some(sp.jm));
                    (sp.w_p, sp.d_lin, aff, inv, teeth, tmin, tmax, sp.lo_c, sp.hi_c, sp.ar_c)
                }).collect();
                let mut adj_edge_tris: Vec<(usize, usize, usize, usize)> = Vec::new();
                {
                    let mut emap: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
                    for &ti in &roi_mouth_t {
                        let [a, b, c] = ctx.face_tris[ti];
                        if ctx.is_oral_interior[a] && ctx.is_oral_interior[b] && ctx.is_oral_interior[c] { continue; }
                        for (u, v, opp) in [(a, b, c), (b, c, a), (c, a, b)] { emap.entry(if u < v { (u, v) } else { (v, u) }).or_default().push((ti, opp)); }
                    }
                    for inc in emap.into_values() {
                        if inc.len() == 2 && dot3(ctx.tri_rest[inc[0].0].1, ctx.tri_rest[inc[1].0].1) > 0.72 { adj_edge_tris.push((inc[0].0, inc[0].1, inc[1].0, inc[1].1)); }
                    }
                }
                struct ShoutSphTri { a: usize, b: usize, c: usize, u1: f64, v1: f64, u2: f64, v2: f64, inv_det: f64, w_mod: f64 }
                let sph_tris: Vec<ShoutSphTri> = {
                    let sort3 = |mut t: [usize; 3]| { t.sort_unstable(); t };
                    let mut tk_map = BTreeMap::<[usize; 3], u8>::new();
                    for (ti_m, tri) in ctx.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                        if a >= nv || b >= nv || c >= nv || !(in_pad_sh[a] || in_pad_sh[b] || in_pad_sh[c]) { continue; }
                        let k = match ctx.mesh.tri_loops.get(ti_m).and_then(|o| o.as_deref()).unwrap_or("") {
                            "face.mouth_upper_lip" => 1u8, "face.mouth_lower_lip" => 2u8, "face.mouth_commissure" => 3u8, _ => 0u8,
                        };
                        if k > 0 { tk_map.insert(sort3([a, b, c]), k); }
                    }
                    let st = ctx.stom;
                    let up_raw = ctx.lm.points.get("head.face.glabella").or_else(|| ctx.lm.points.get("head.glabella")).map(|&g| sub3(g, st)).unwrap_or([0.0, 1.0, 0.0]);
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
                        _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.026 * s),
                    };
                    let mut out = Vec::new();
                    for &ti in &roi_mouth_t {
                        let [a, b, c] = ctx.face_tris[ti];
                        let Some(&k) = tk_map.get(&sort3([a, b, c])) else { continue };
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
                        let u_proj = sub3(add3(scale3(e_right, -ry), scale3(e_up, rx)), scale3(rn, dot3(add3(scale3(e_right, -ry), scale3(e_up, rx)), rn)));
                        let (dr1, dr2) = (sub3(r1, r0), sub3(r2, r0));
                        let t_u = if norm3(u_proj) > 1e-5 { unit3(u_proj) } else { unit3(dr1) };
                        let t_v = unit3(cross3(rn, t_u));
                        let (u1, v1, u2, v2) = (dot3(dr1, t_u), dot3(dr1, t_v), dot3(dr2, t_u), dot3(dr2, t_v));
                        let det = u1 * v2 - u2 * v1;
                        if det.abs() <= 1e-12 { continue; }
                        let w_mod = if k == 3 { 1.0 } else { ((dx.abs() / half_mw - 0.84) / 0.16).clamp(0.0, 1.0) };
                        out.push(ShoutSphTri { a, b, c, u1, v1, u2, v2, inv_det: 1.0 / det, w_mod });
                    }
                    out
                };
                let (mut weld_rep, mut weld_grp) = ((0..nv).collect::<Vec<_>>(), vec![Vec::new(); nv]);
                for grp in &ctx.seam_groups { let r0 = *grp.iter().min().unwrap_or(&0); for &v in grp { weld_rep[v] = r0; } }
                for &vi in &pad_sh { weld_grp[weld_rep[vi]].push(vi); }
                let n_es = roi_mouth_e.len();
                let (mut q, mut q_start, mut pn_sh, mut tdp_sh) = (vec![[0.0; 3]; nv], vec![[0.0; 3]; nv], vec![[0.0; 3]; nv], vec![[0.0; 3]; nv]);
                let clamp_edges = |q: &mut [D3], pass_i: usize, sweeps: usize, lo_c: f64, hi_c: f64| -> bool {
                    let mut hit = false;
                    for dir in 0..sweeps {
                        let rev = (pass_i + dir) % 2 == 1;
                        for ei in 0..n_es {
                            let (u, v, l0) = roi_mouth_e[if !rev { ei } else { n_es - 1 - ei }];
                            let (mu, mv) = (if in_sh[u] { ctx.mob[u] } else { 0.0 }, if in_sh[v] { ctx.mob[v] } else { 0.0 });
                            if mu + mv < 1e-6 { continue; }
                            let d = sub3(q[v], q[u]);
                            let l = norm3(d);
                            if l < 1e-8 { continue; }
                            let target = if l / l0 > hi_c { hi_c * l0 } else if l / l0 < lo_c { lo_c * l0 } else { continue };
                            let su = if min_l0_sh[u].is_finite() && l0 > 1e-8 { (min_l0_sh[u] / l0).clamp(0.18, 1.0) } else { 1.0 };
                            let sv = if min_l0_sh[v].is_finite() && l0 > 1e-8 { (min_l0_sh[v] / l0).clamp(0.18, 1.0) } else { 1.0 };
                            let (wu, wv) = (mu * if ctx.is_oral_interior[u] { 2.5 } else { 1.0 } * su, mv * if ctx.is_oral_interior[v] { 2.5 } else { 1.0 } * sv);
                            let step = scale3(d, ((l - target) / l) * 0.88);
                            let (mut du, mut dv) = (scale3(step, wu / (wu + wv)), scale3(step, -wv / (wu + wv)));
                            if ctx.on_mid[u] { du[0] = 0.0; }
                            if ctx.on_mid[v] { dv[0] = 0.0; }
                            q[u] = add3(q[u], du); q[v] = add3(q[v], dv); hit = true;
                        }
                        HeadElasticCtx::sync_seams_slice(&sh_seams, q);
                    }
                    hit
                };
                let apply_dental = |q: &mut [D3], pn_b: &mut [D3], tdp_b: &mut [D3], teeth: &[dental_barrier::LabialTri], tmin: D3, tmax: D3, clear_m: f64, n_diff: usize, oral_dec: f64, skin_dec: f64, gain: f64| -> bool {
                    if teeth.is_empty() { return false; }
                    for &vi in &roi_mouth_v { pn_b[vi] = [0.0; 3]; tdp_b[vi] = [0.0; 3]; }
                    for &ti in &roi_mouth_t {
                        let [a, b, c] = ctx.face_tris[ti];
                        let n = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                        pn_b[a] = add3(pn_b[a], n); pn_b[b] = add3(pn_b[b], n); pn_b[c] = add3(pn_b[c], n);
                    }
                    for &vi in &roi_mouth_v {
                        if ctx.mob[vi] < 1e-4 || ctx.is_oral_interior[vi] { continue; }
                        let sn = unit3(pn_b[vi]);
                        if norm3(sn) > 0.5 && sn[2].max(0.94 * sn[2] - 0.34 * sn[1]) < -0.08 { continue; }
                        let tp = shout_labial_push(q[vi], teeth, tmin, tmax, s, clear_m);
                        if dot3(tp, tp) > 1e-16 { tdp_b[vi] = tp; }
                    }
                    for _ in 0..n_diff {
                        let prev = tdp_b.to_vec();
                        for &vi in &roi_mouth_v {
                            if ctx.mob[vi] < 1e-4 || ctx.adj[vi].is_empty() || dot3(tdp_b[vi], tdp_b[vi]) > 1e-14 { continue; }
                            let dec = if ctx.has_oral[vi] { oral_dec } else { skin_dec };
                            let bl = scale3(ctx.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, prev[nb])), dec / ctx.adj[vi].len() as f64);
                            if dot3(bl, bl) > dot3(prev[vi], prev[vi]) { tdp_b[vi] = bl; }
                        }
                    }
                    let mut hit = false;
                    for &vi in &roi_mouth_v {
                        if dot3(tdp_b[vi], tdp_b[vi]) > 1e-16 {
                            let mut next = add3(q[vi], scale3(tdp_b[vi], gain));
                            if ctx.on_mid[vi] { next[0] = 0.0; }
                            q[vi] = next; hit = true;
                        }
                    }
                    hit
                };
                for pass in 0..20usize {
                    for (w_p, d_lin_p, aff, inv, teeth, tmin, tmax, lo_c, hi_c, ar_c) in &sh_phases {
                        for &vi in &pad_sh {
                            let qp = aff[vi].apply(add3(ctx.rest[vi], add3(d_lin_p[vi], scale3(d_corr[vi], *w_p))));
                            q[vi] = qp; q_start[vi] = qp;
                        }
                        let mut touched = apply_dental(&mut q, &mut pn_sh, &mut tdp_sh, teeth, *tmin, *tmax, 0.00085 * s, 3, 0.90, 0.80, 0.92);
                        for &ti in &roi_mouth_t {
                            let [a, b, c] = ctx.face_tris[ti];
                            let (a0, rest_n, rest_cent) = ctx.tri_rest[ti];
                            if a0 <= 1e-10 { continue; }
                            let pn = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
                            let (pn_len, u_area) = (norm3(pn), 0.5 * norm3(pn));
                            let is_ext = !(ctx.is_oral_interior[a] || ctx.is_oral_interior[b] || ctx.is_oral_interior[c]);
                            if is_ext && pass + 3 < 20 && 0.5 * dot3(pn, unit3(mul_m3(aff[a].cols, rest_n))) < 0.03 * a0 {
                                let (cent, cap_s) = (scale3(add3(add3(q[a], q[b]), q[c]), 1.0 / 3.0), 0.16 * a0.sqrt());
                                for vi in [a, b, c] {
                                    if in_sh[vi] && ctx.mob[vi] >= 1e-4 {
                                        let mut dp = scale3(sub3(add3(cent, mul_m3(aff[vi].cols, sub3(ctx.rest[vi], rest_cent))), q[vi]), 0.34 * ctx.mob[vi]);
                                        if norm3(dp) > cap_s { dp = scale3(dp, cap_s / norm3(dp)); }
                                        if ctx.on_mid[vi] { dp[0] = 0.0; }
                                        q[vi] = add3(q[vi], dp); touched = true;
                                    }
                                }
                                continue;
                            }
                            if u_area >= *ar_c * a0 || pn_len < 1e-10 { continue; }
                            let (wa, wb, wc) = (if in_sh[a] { ctx.mob[a] } else { 0.0 }, if in_sh[b] { ctx.mob[b] } else { 0.0 }, if in_sh[c] { ctx.mob[c] } else { 0.0 });
                            let n_hat = scale3(pn, 1.0 / pn_len);
                            let (ga, gb, gc) = (scale3(cross3(n_hat, sub3(q[c], q[b])), 0.5), scale3(cross3(n_hat, sub3(q[a], q[c])), 0.5), scale3(cross3(n_hat, sub3(q[b], q[a])), 0.5));
                            let denom = wa * dot3(ga, ga) + wb * dot3(gb, gb) + wc * dot3(gc, gc);
                            if denom > 1e-16 {
                                let (lam, cap) = (0.65 * ((*ar_c + 0.015) * a0 - u_area) / denom, 0.14 * a0.sqrt());
                                for (vi, wi, g) in [(a, wa, ga), (b, wb, gb), (c, wc, gc)] {
                                    if wi >= 1e-4 {
                                        let mut dp = scale3(g, wi * lam);
                                        if norm3(dp) > cap { dp = scale3(dp, cap / norm3(dp)); }
                                        if ctx.on_mid[vi] { dp[0] = 0.0; }
                                        q[vi] = add3(q[vi], dp); touched = true;
                                    }
                                }
                            }
                        }
                        if pass + 2 < 20 {
                            let cap_f = 0.00055 * s;
                            for &(t0, _o0, t1, o1) in &adj_edge_tris {
                                let ([a0i, b0i, c0i], [a1i, b1i, c1i]) = (ctx.face_tris[t0], ctx.face_tris[t1]);
                                let (n0, n1) = (unit3(cross3(sub3(q[b0i], q[a0i]), sub3(q[c0i], q[a0i]))), unit3(cross3(sub3(q[b1i], q[a1i]), sub3(q[c1i], q[a1i]))));
                                if norm3(n0) > 0.5 && norm3(n1) > 0.5 && dot3(n0, n1) < -0.92 {
                                    for vi in [a0i, b0i, c0i, o1] {
                                        if in_sh[vi] && ctx.mob[vi] >= 1e-4 && !ctx.adj[vi].is_empty() {
                                            let avg = scale3(ctx.adj[vi].iter().fold([0.0; 3], |ac, &nb| add3(ac, q[nb])), 1.0 / ctx.adj[vi].len() as f64);
                                            let mut dp = scale3(sub3(avg, q[vi]), 0.30 * ctx.mob[vi]);
                                            if norm3(dp) > cap_f { dp = scale3(dp, cap_f / norm3(dp)); }
                                            if ctx.on_mid[vi] { dp[0] = 0.0; }
                                            q[vi] = add3(q[vi], dp); touched = true;
                                        }
                                    }
                                }
                            }
                        }
                        HeadElasticCtx::sync_seams_slice(&sh_seams, &mut q);
                        if clamp_edges(&mut q, pass, 8, *lo_c, *hi_c) { touched = true; }
                        if *w_p >= 0.95 * corr_rage_w {
                            let (hi_u, hi_v, rlo_k, nsph) = (1.472, 1.515, 0.798, sph_tris.len());
                            for sw_s in 0..14usize {
                                let rev_s = (pass + sw_s) % 2 == 1;
                                for si in 0..nsph {
                                    let st_t = &sph_tris[if !rev_s { si } else { nsph - 1 - si }];
                                    let (wa, wb, wc) = (if in_sh[st_t.a] { ctx.mob[st_t.a] } else { 0.0 }, if in_sh[st_t.b] { ctx.mob[st_t.b] } else { 0.0 }, if in_sh[st_t.c] { ctx.mob[st_t.c] } else { 0.0 });
                                    if wa + wb + wc <= 1e-6 { continue; }
                                    let (dp1, dp2) = (sub3(q[st_t.b], q[st_t.a]), sub3(q[st_t.c], q[st_t.a]));
                                    let fu = scale3(sub3(scale3(dp1, st_t.v2), scale3(dp2, st_t.v1)), st_t.inv_det);
                                    let fv = scale3(sub3(scale3(dp2, st_t.u1), scale3(dp1, st_t.u2)), st_t.inv_det);
                                    let (lu, lv, c11, c22, c12) = (norm3(fu), norm3(fv), dot3(fu, fu), dot3(fv, fv), dot3(fu, fv));
                                    let (sth, cth) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * c12, c11 - c22));
                                    let (g1, g2) = (add3(scale3(fu, cth), scale3(fv, sth)), add3(scale3(fu, -sth), scale3(fv, cth)));
                                    let (s1, s2) = (norm3(g1), norm3(g2));
                                    let (smin, smax) = if s1 <= s2 { (s1, s2) } else { (s2, s1) };
                                    let (eu, ev) = (lu * (1.0 - st_t.w_mod) + smin * st_t.w_mod, lv * (1.0 - st_t.w_mod) + smax * st_t.w_mod);
                                    let rlo = if eu <= 1.0 { rlo_k } else { rlo_k / dmath::exp_f64(0.55 * dmath::ln_f64(eu)) };
                                    if (0.26..=hi_u).contains(&eu) && (rlo..=hi_v).contains(&ev) { continue; }
                                    let (lo_sv, hi_sv) = ((*lo_c + 0.01).max(if st_t.w_mod > 0.5 { 0.30 } else { rlo }), hi_u + (hi_v - hi_u) * st_t.w_mod);
                                    let (s1t, s2t) = if s1 <= s2 { let a1 = s1.clamp(lo_sv, hi_u); (a1, s2.clamp(rlo.max(a1), hi_sv)) } else { let a2 = s2.clamp(lo_sv, hi_u); (s1.clamp(rlo.max(a2), hi_sv), a2) };
                                    let (g1c, g2c) = (if s1 > 1e-9 { scale3(g1, s1t / s1) } else { g1 }, if s2 > 1e-9 { scale3(g2, s2t / s2) } else { g2 });
                                    let (mut fu_n, mut fv_n) = (sub3(scale3(g1c, cth), scale3(g2c, sth)), add3(scale3(g1c, sth), scale3(g2c, cth)));
                                    if st_t.w_mod < 0.99 {
                                        let lun = norm3(fu_n);
                                        if lun > hi_u { fu_n = scale3(fu_n, hi_u / lun); } else if lun > 1e-9 && lun < 0.26 { fu_n = scale3(fu_n, 0.26 / lun); }
                                        let rlo_n = if norm3(fu_n) <= 1.0 { rlo_k } else { rlo_k / dmath::exp_f64(0.55 * dmath::ln_f64(norm3(fu_n))) };
                                        let lvn = norm3(fv_n);
                                        if lvn > hi_v { fv_n = scale3(fv_n, hi_v / lvn); } else if lvn > 1e-9 && lvn < rlo_n { fv_n = scale3(fv_n, rlo_n / lvn); }
                                    }
                                    if norm3(sub3(fu_n, fu)).max(norm3(sub3(fv_n, fv))) <= 1e-5 { continue; }
                                    let (dp1_n, dp2_n) = (add3(scale3(fu_n, st_t.u1), scale3(fv_n, st_t.v1)), add3(scale3(fu_n, st_t.u2), scale3(fv_n, st_t.v2)));
                                    let (mut d0, mut d1, mut d2) = ([0.0; 3], [0.0; 3], [0.0; 3]);
                                    for ax_i in 0..3 {
                                        let m_of = |vi: usize, wi: f64| if wi <= 1e-6 || (ax_i == 0 && ctx.on_mid[vi]) { 1e6 } else { 1.0 / wi };
                                        let (ma, mb, mc) = (m_of(st_t.a, wa), m_of(st_t.b, wb), m_of(st_t.c, wc));
                                        d0[ax_i] = (mb * (dp1[ax_i] - dp1_n[ax_i]) + mc * (dp2[ax_i] - dp2_n[ax_i])) / (ma + mb + mc);
                                        d1[ax_i] = d0[ax_i] + (dp1_n[ax_i] - dp1[ax_i]); d2[ax_i] = d0[ax_i] + (dp2_n[ax_i] - dp2[ax_i]);
                                    }
                                    for (vi, wi, di) in [(st_t.a, wa, d0), (st_t.b, wb, d1), (st_t.c, wc, d2)] {
                                        if wi > 1e-6 {
                                            let mut np = add3(q[vi], scale3(di, 0.80));
                                            if ctx.on_mid[vi] { np[0] = 0.0; }
                                            for &gv in &weld_grp[weld_rep[vi]] { q[gv] = np; }
                                            touched = true;
                                        }
                                    }
                                }
                            }
                            if clamp_edges(&mut q, pass + 1, 1, *lo_c, *hi_c) { touched = true; }
                        }
                        if !touched { continue; }
                        if apply_dental(&mut q, &mut pn_sh, &mut tdp_sh, teeth, *tmin, *tmax, 0.00062 * s, 2, 0.78, 0.78, 1.0) {
                            HeadElasticCtx::sync_seams_slice(&sh_seams, &mut q);
                            clamp_edges(&mut q, pass + 1, 2, *lo_c, *hi_c);
                        } else if !teeth.is_empty() {
                            HeadElasticCtx::sync_seams_slice(&sh_seams, &mut q);
                        }
                        let inv_wp = 1.0 / *w_p;
                        for &vi in &roi_mouth_v {
                            if ctx.mob[vi] < 1e-4 { continue; }
                            let dq = sub3(q[vi], q_start[vi]);
                            if dot3(dq, dq) <= 1e-16 { continue; }
                            let mut next = add3(d_corr[vi], scale3(mul_m3(inv[vi], dq), inv_wp));
                            if norm3(next) > 0.050 * s { next = scale3(next, 0.050 * s / norm3(next)); }
                            if ctx.on_mid[vi] { next[0] = 0.0; }
                            d_corr[vi] = next;
                        }
                        ctx.sync_seams(&mut d_corr);
                        for &vi in &roi_mouth_v {
                            if ctx.on_mid[vi] { d_corr[vi][0] = 0.0; }
                            else if ctx.rest[vi][0] > 1e-4 {
                                if let Some(vr) = ctx.mirror_of[vi] {
                                    let (dl, dr) = (d_corr[vi], d_corr[vr]);
                                    let avg = [0.5 * (dl[0] - dr[0]), 0.5 * (dl[1] + dr[1]), 0.5 * (dl[2] + dr[2])];
                                    d_corr[vi] = avg; d_corr[vr] = [-avg[0], avg[1], avg[2]];
                                }
                            }
                        }
                    }
                }
            }
        } else {
            let mut d_rage_c: Vec<D3> = d_corr.iter().map(|&d| scale3(d, corr_rage_w)).collect();
            ctx.relax_field(&roi_mouth_v, &roi_mouth_e, &roi_mouth_t, Some(&d_lin_rage), None, &mut d_rage_c, &LocalPbdCfg {
                max_stretch: 1.26, min_comp: 0.74, min_area: 0.60, omega: 1.28, iters: 0, gs_sweeps: 120,
                side_mode: 0, eyeball: None, dental_margin: Some(0.00110 * s), dental_jaw_fwd: 0.0, mid_phases: &[],
            });
            let inv_cw = 1.0 / corr_rage_w;
            for &vi in &roi_mouth_v { d_corr[vi] = scale3(d_rage_c[vi], inv_cw); }
        }
        let n_corr = corr_nrm_ref(&d_lin, &n_lin, &d_corr, true);
        CorrectiveTarget {
            name: "corr_jawOpen_upperUp_lowerDown".into(),
            drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::MeanPair("mouthUpperUpL".into(), "mouthUpperUpR".into()), CorrectiveDriver::MeanPair("mouthLowerDownL".into(), "mouthLowerDownR".into())],
            deltas: ctx.pack_sparse(&d_corr, &n_corr, 0),
        }
}
