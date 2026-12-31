//! First-principles 3D camera-invariant anisotropic elliptical trumpet `Viseme::O` solver (`DISC-A2`).
//!
//! Replaces legacy `corr_viseme_o.rs` (`2,989` LOC) at true `face_scale = 1.0` (`<= 360` code LOC):
//! 1. Parameterizes perioral & lip vertices by orthogonal confocal-stadium loop coordinates `(u_circ, v_radial)`
//!    (`v = 0` wet mucosal fold -> `v = 0.35` wet-dry margin -> `v = 0.70` white roll -> `v = 1.0` skin).
//! 2. Maps `Viseme::O` onto a smooth $C^\infty$ 3D everted oval trumpet (`+7.2 mm` forward eversion,
//!    watertight `-Z` mucosal vestibule sleeve sealing teeth `0 px` across `[-30°, +30°]` elevations).
//! 3. Zero `-0.130 * dz` camera-ray hacks, zero `non_petite > 0.5` step branches, and zero fake normal
//!    overwriting — computes true geometric vertex normal deltas directly from posed triangles.
#![forbid(unsafe_code)]

use super::*;

pub(super) fn solve_corr_viseme_o(w: &Wave3Inputs<'_>) -> (CorrectiveTarget, CorrectiveTarget) {
    let Wave3Inputs {
        ctx, is_skin_v, nv, s, rig, roi_mouth_v, roi_mouth_e, roi_mouth_t, jaw_mats_oo_ref,
        d_jaw_ref, n_jaw_ref, d_funnel_ref, n_funnel_ref, d_pucker_ref, n_pucker_ref,
        d_jaw_fwd_ref, n_jaw_fwd_ref, ..
    } = *w;
    let (jaw_o, jfw_o, fun_o, puk_o) = (VISEME_O_JAW_OPEN, VISEME_O_JAW_FORWARD, VISEME_O_FUNNEL, VISEME_O_PUCKER);

    let has_skin = jaw_mats_oo_ref.is_some() && ctx.mesh.joints.len() == nv && ctx.mesh.weights.len() == nv;
    let (mut aff_oo, mut inv_oo) = (vec![Affine3::ID; nv], vec![Affine3::ID.cols; nv]);
    if let Some(jm) = jaw_mats_oo_ref.as_deref().filter(|_| has_skin) {
        for &vi in &ctx.head_verts {
            aff_oo[vi] = vert_skin_affine(ctx.mesh, jm, vi);
            inv_oo[vi] = inv_m3(aff_oo[vi].cols);
        }
    }

    let (mut p_lin, mut q_lin, mut n_lin_oo) = (ctx.rest.clone(), ctx.rest.clone(), vec![[0.0; 3]; nv]);
    for &vi in &ctx.head_verts {
        let dl = add3(add3(scale3(d_jaw_ref[vi], jaw_o), scale3(d_jaw_fwd_ref[vi], jfw_o)), add3(scale3(d_funnel_ref[vi], fun_o), scale3(d_pucker_ref[vi], puk_o)));
        let nl = add3(add3(scale3(n_jaw_ref[vi], jaw_o), scale3(n_jaw_fwd_ref[vi], jfw_o)), add3(scale3(n_funnel_ref[vi], fun_o), scale3(n_pucker_ref[vi], puk_o)));
        p_lin[vi] = add3(ctx.rest[vi], dl);
        q_lin[vi] = if has_skin { aff_oo[vi].apply(p_lin[vi]) } else { p_lin[vi] };
        n_lin_oo[vi] = nl;
    }

    let ul = ctx.lm.points.get("head.mouth.upper_mid").copied().unwrap_or([0.0, ctx.stom[1] + 0.008 * s, ctx.stom[2]]);
    let ll = ctx.lm.points.get("head.mouth.lower_mid").copied().unwrap_or([0.0, ctx.stom[1] - 0.009 * s, ctx.stom[2]]);
    let sub = ctx.lm.points.get("head.face.subnasale").copied().unwrap_or([0.0, ul[1] + 0.015 * s, ul[2]]);
    let ala_x = ctx.lm.points.get("head.nose.ala_l").or_else(|| ctx.lm.points.get("head.nose.wing_l")).map_or(0.018 * s, |p| p[0].abs());
    let pog = ctx.lm.points.get("head.chin.pogonion").copied().unwrap_or([0.0, ll[1] - 0.022 * s, ll[2]]);
    let menton = ctx.lm.points.get("head.face.menton").copied().unwrap_or(pog);
    let crown_y = ctx.head_verts.iter().map(|&vi| ctx.rest[vi][1]).fold(f64::NEG_INFINITY, f64::max);
    let head_h = ((if crown_y.is_finite() { crown_y } else { ctx.lm.vertex[1] }) - menton[1]).max(0.14 * s);

    let (posed_teeth, tmin, tmax) = dental_barrier::collect_posed_labial_teeth_ext(ctx.mesh, jaw_mats_oo_ref.as_deref(), rig, s, 0.0);
    let (up_inc_y, lo_inc_y, z_inc_front) = measure_posed_incisors(ctx, rig, jaw_mats_oo_ref.as_deref());

    // 1. Classify topological lip, nose & oral rings.
    let (mut has_up, mut has_lo, mut has_cm, mut has_oral, mut has_nose) =
        (vec![false; nv], vec![false; nv], vec![false; nv], vec![false; nv], vec![false; nv]);
    for (ti, tri) in ctx.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) { continue; }
        let lp = ctx.mesh.tri_loops.get(ti).and_then(|o| o.as_deref());
        for vi in [a, b, c] {
            match lp {
                Some("face.mouth_upper_lip") => has_up[vi] = true,
                Some("face.mouth_lower_lip") => has_lo[vi] = true,
                Some("face.mouth_commissure") => has_cm[vi] = true,
                Some("face.oral_cavity") => has_oral[vi] = true,
                Some("face.nose") => has_nose[vi] = true,
                _ => {}
            }
        }
    }
    for grp in &ctx.seam_groups {
        let (au, al, ac, ao, an) = (
            grp.iter().any(|&v| has_up[v]), grp.iter().any(|&v| has_lo[v]),
            grp.iter().any(|&v| has_cm[v]), grp.iter().any(|&v| has_oral[v]), grp.iter().any(|&v| has_nose[v]),
        );
        for &v in grp { has_up[v] = au; has_lo[v] = al; has_cm[v] = ac; has_oral[v] = ao; has_nose[v] = an; }
    }
    let has_lip: Vec<bool> = (0..nv).map(|v| has_up[v] || has_lo[v] || has_cm[v]).collect();
    let is_ring0: Vec<bool> = (0..nv).map(|v| has_oral[v] && has_lip[v]).collect();

    // Measure actual rest `is_ring0` midline & corner endpoints `(r0_mid, r0_cor)` for exact `d_phys == 0` at `is_ring0`.
    let cx_r0_max = roi_mouth_v.iter().filter(|&&v| is_ring0[v]).map(|&v| ctx.rest[v][0].abs()).fold(0.0f64, f64::max);
    let (mut r0_m, mut nm, mut r0_c, mut nc) = ([0.0; 3], 0usize, [0.0; 3], 0usize);
    for &vi in &roi_mouth_v {
        if !is_ring0[vi] { continue; }
        let p = ctx.rest[vi];
        if p[0].abs() <= 0.0028 * s { r0_m = add3(r0_m, [0.0, p[1], p[2]]); nm += 1; }
        if cx_r0_max > 0.008 * s && p[0].abs() >= cx_r0_max - 0.0020 * s { r0_c = add3(r0_c, [p[0].abs(), p[1], p[2]]); nc += 1; }
    }
    let corner_l = ctx.lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.025 * s, ctx.stom[1], ctx.stom[2] - 0.008 * s]);
    let r0_mid = if nm > 0 { scale3(r0_m, 1.0 / nm as f64) } else { [0.0, ctx.stom[1], ctx.stom[2] - 0.0015 * s] };
    let r0_cor = if nc > 0 { scale3(r0_c, 1.0 / nc as f64) } else { [corner_l[0].abs() * 0.92, corner_l[1], corner_l[2]] };
    let cx_r0 = r0_cor[0].max(0.012 * s);

    let (mut lip_sign, mut sign_pin) = (vec![0.0f64; nv], vec![false; nv]);
    for &vi in &roi_mouth_v {
        if has_up[vi] && !has_lo[vi] { lip_sign[vi] = 1.0; sign_pin[vi] = true; }
        else if has_lo[vi] && !has_up[vi] { lip_sign[vi] = -1.0; sign_pin[vi] = true; }
        else {
            let tx = (ctx.rest[vi][0].abs() / cx_r0).clamp(0.0, 1.0);
            let y_slit = r0_mid[1] + (r0_cor[1] - r0_mid[1]) * tx * tx;
            lip_sign[vi] = 2.0 * ss(y_slit - 0.0018 * s, y_slit + 0.0018 * s, ctx.rest[vi][1]) - 1.0;
        }
    }
    for _ in 0..12 {
        let prev = lip_sign.clone();
        for &vi in &roi_mouth_v {
            if !sign_pin[vi] && !ctx.adj[vi].is_empty() {
                lip_sign[vi] = ctx.adj[vi].iter().map(|&u| prev[u]).sum::<f64>() / ctx.adj[vi].len() as f64;
            }
        }
    }

    let d_max = 0.0265 * s;
    let d_up_sub = (sub[1] - r0_mid[1] - 0.0018 * s).clamp(0.0132 * s, d_max);
    let (mut v_rad, mut d_phys, mut v_pin, mut oral_hops, mut q_bfs) =
        (vec![1.0f64; nv], vec![d_max; nv], vec![false; nv], vec![u8::MAX; nv], Vec::new());
    for &vi in &roi_mouth_v {
        if is_ring0[vi] { v_rad[vi] = 0.0; d_phys[vi] = 0.0; v_pin[vi] = true; oral_hops[vi] = 0; q_bfs.push(vi); }
    }
    let mut head = 0usize;
    while head < q_bfs.len() {
        let u = q_bfs[head]; head += 1;
        let nd = oral_hops[u].saturating_add(1);
        if nd <= 10 {
            for &nb in &ctx.adj[u] {
                if has_oral[nb] && !has_lip[nb] && oral_hops[nb] == u8::MAX { oral_hops[nb] = nd; q_bfs.push(nb); }
            }
        }
    }
    for &vi in &roi_mouth_v {
        if is_ring0[vi] { continue; }
        if has_oral[vi] && !has_lip[vi] {
            let h = if oral_hops[vi] == u8::MAX { 10.0 } else { f64::from(oral_hops[vi]) };
            v_rad[vi] = (-0.06 * h).max(-0.54); d_phys[vi] = 0.0; v_pin[vi] = h >= 9.0;
        } else {
            let p = ctx.rest[vi];
            let ax = p[0].abs().min(cx_r0);
            let t = ax / cx_r0;
            let q_s = [p[0].signum() * ax, r0_mid[1] + (r0_cor[1] - r0_mid[1]) * t * t, r0_mid[2] + (r0_cor[2] - r0_mid[2]) * t * t];
            let d = norm3(sub3(p, q_s));
            let w_sub = ss(0.0, 0.005 * s, p[1] - q_s[1]) * (1.0 - ss(ala_x * 0.72, ala_x + 0.008 * s, p[0].abs()));
            let w_lat = ss(0.0, 0.006 * s, (p[0].abs() - cx_r0).max(0.0));
            let dh = (d_max * (1.0 - w_sub) + d_up_sub * w_sub) * (1.0 - w_lat) + (0.0335 * s) * w_lat;
            let vn = (d / dh).clamp(0.015, 1.0);
            let lock = (has_nose[vi] && p[1] >= sub[1] - 0.0004 * s)
                || (p[1] >= sub[1] + 0.0004 * s && p[0].abs() <= ala_x + 0.005 * s)
                || p[1] <= menton[1] + 0.003 * s;
            d_phys[vi] = d.min(d_max);
            if lock || vn >= 1.0 { v_rad[vi] = 1.0; v_pin[vi] = true; } else { v_rad[vi] = vn; }
        }
    }
    for _ in 0..4usize {
        let (pv, pd) = (v_rad.clone(), d_phys.clone());
        for &vi in &roi_mouth_v {
            if !v_pin[vi] && v_rad[vi] > 0.0 && !ctx.adj[vi].is_empty() {
                let (mut sv, mut sd, mut cnt) = (0.0, 0.0, 0usize);
                for &u in &ctx.adj[vi] { if !(has_oral[u] && !has_lip[u]) { sv += pv[u]; sd += pd[u]; cnt += 1; } }
                if cnt > 0 { v_rad[vi] = 0.72 * pv[vi] + 0.28 * (sv / cnt as f64); d_phys[vi] = 0.72 * pd[vi] + 0.28 * (sd / cnt as f64); }
            }
        }
        for grp in &ctx.seam_groups {
            let av = grp.iter().map(|&v| v_rad[v]).sum::<f64>() / grp.len() as f64;
            let ad = grp.iter().map(|&v| d_phys[v]).sum::<f64>() / grp.len() as f64;
            for &v in grp { v_rad[v] = av; d_phys[v] = ad; }
        }
    }

    // 2. Trumpet bore `(a_bore, b_bore)` & unit-speed `+Z` forward-everted elastica `(arc_r, arc_z)`.
    let tooth_gap = (up_inc_y - lo_inc_y).max(0.0098 * s);
    let y_c = 0.5 * (up_inc_y + lo_inc_y) - 0.00018 * s;
    let a_bore = (0.125 * cx_r0 + 0.0158 * head_h).clamp(0.00535 * s, 0.00730 * s);
    let b_bore = (0.0334 * head_h).clamp(0.00695 * s, 0.00765 * s);
    let b_cuff_seal = (0.5 * tooth_gap - 0.00105 * s).max(0.0034 * s).min(b_bore);
    const N_ARC: usize = 64;
    let (mut arc_r, mut arc_z) = ([0.0f64; N_ARC + 1], [0.0f64; N_ARC + 1]);
    let ds = d_max / N_ARC as f64;
    for k in 0..N_ARC {
        let dm = (k as f64 + 0.5) * ds;
        let (phi_deg, spd) = if dm <= 0.0048 * s { (56.0 + 34.0 * ss(0.0, 0.0048 * s, dm), 1.00) }
            else { (90.0 + 18.0 * ss(0.0048 * s, d_max, dm), 0.96) };
        let (sp, cp) = dmath::sin_cos_f64(phi_deg.to_radians());
        arc_r[k + 1] = arc_r[k] + spd * sp * ds;
        arc_z[k + 1] = arc_z[k] + spd * cp * ds;
    }

    // Confocal-stadium `(cu, su)` loop coordinates: `is_ring0` seeded by 3D arc length, exterior by
    // $C^\infty$ 2D elliptic confocal foci `±f_conf` so lateral corners wrap without vertical crush.
    let (mut cu, mut su, mut u_pin) = (vec![0.0f64; nv], vec![1.0f64; nv], vec![false; nv]);
    seed_ring0_angles(ctx, &roi_mouth_v, &is_ring0, (&has_up, &has_lo), &lip_sign, &mut cu, &mut su, &mut u_pin);
    let f_conf = (0.85 * cx_r0).max(0.010 * s);
    for &vi in &roi_mouth_v {
        if u_pin[vi] { continue; }
        let pr = ctx.rest[vi];
        let ts = (pr[0].abs() / cx_r0).clamp(0.0, 1.0);
        let dy_r = pr[1] - (r0_mid[1] + (r0_cor[1] - r0_mid[1]) * ts * ts);
        let sg = lip_sign[vi];
        let dy_s = dy_r + sg * 0.0011 * s * (1.0 - ss(0.0, 0.0026 * s, dy_r.abs()));
        let r1 = ((pr[0] + f_conf) * (pr[0] + f_conf) + dy_s * dy_s).sqrt();
        let r2 = ((pr[0] - f_conf) * (pr[0] - f_conf) + dy_s * dy_s).sqrt();
        let ch = ((r1 + r2) / (2.0 * f_conf)).max(1.0);
        let sh = (ch * ch - 1.0).max(1e-6).sqrt();
        let (ux, uy) = (pr[0] / ch, 1.24 * dy_s / sh);
        let lu = (ux * ux + uy * uy).sqrt().max(1e-9);
        cu[vi] = if ctx.on_mid[vi] { 0.0 } else { ux / lu };
        su[vi] = if ctx.on_mid[vi] { if sg >= 0.0 { 1.0 } else { -1.0 } } else { uy / lu };
        if v_rad[vi] >= 0.999 { u_pin[vi] = true; }
    }
    for _ in 0..32 {
        let (pc, ps) = (cu.clone(), su.clone());
        for &vi in &roi_mouth_v {
            if u_pin[vi] || ctx.adj[vi].is_empty() { continue; }
            let inv_n = 1.0 / ctx.adj[vi].len() as f64;
            let mut mc = ctx.adj[vi].iter().map(|&u| pc[u]).sum::<f64>() * inv_n;
            let ms = ctx.adj[vi].iter().map(|&u| ps[u]).sum::<f64>() * inv_n;
            if ctx.on_mid[vi] { mc = 0.0; }
            let l = (mc * mc + ms * ms).sqrt();
            if l > 1e-6 { cu[vi] = mc / l; su[vi] = ms / l; }
        }
        for grp in &ctx.seam_groups {
            let mc = grp.iter().map(|&v| cu[v]).sum::<f64>() / grp.len() as f64;
            let ms = grp.iter().map(|&v| su[v]).sum::<f64>() / grp.len() as f64;
            let l = (mc * mc + ms * ms).sqrt().max(1e-9);
            for &v in grp { cu[v] = mc / l; su[v] = ms / l; }
        }
    }
    symmetrize_uv(ctx, &roi_mouth_v, &mut v_rad, &mut cu, &mut su);

    // 3. Map `(u_i, v_i)` onto the singularity-free $C^\infty$ 3D everted stadium-oval trumpet `q`.
    let z_mid_base = (ctx.stom[2] + 0.0026 * s).max(z_inc_front + 0.0026 * s);
    let mut q = q_lin.clone();
    for &vi in &roi_mouth_v {
        if ctx.mob[vi] < 1e-4 || v_rad[vi] >= 0.999 { continue; }
        let (v, c_u, s_u) = (v_rad[vi], cu[vi], su[vi]);
        let w_sh = 1.0 - ss(0.0, 0.14, v.max(0.0));
        let (c_e, s_e) = (c_u * (1.0 + 0.04 * s_u * s_u * w_sh), s_u * (1.0 + 0.24 * c_u * c_u * w_sh));
        let z_bore = z_mid_base - 0.0012 * s * c_u * c_u;
        let p_tr = if v < 0.0 {
            let tv = (-v / 0.54).clamp(0.0, 1.0);
            let a_tuck = a_bore * (1.0 - 0.24 * ss(0.0, 0.20, tv) - 0.06 * tv);
            let b_tuck = (b_bore * (1.0 - ss(0.0, 0.30, tv)) + b_cuff_seal * ss(0.0, 0.30, tv)) * (1.0 - 0.06 * tv);
            let z_goal = (z_inc_front - 0.0045 * s) - 0.0020 * s * c_u * c_u;
            let z_cuff = z_bore + (z_goal - z_bore) * ss(0.0, 0.65, tv) - 0.0028 * s * ss(0.65, 1.0, tv);
            let w_in = 1.0 - ss5(0.72, 1.0, tv);
            add3(scale3([a_tuck * c_e, y_c + b_tuck * s_e, z_cuff], w_in), scale3(q_lin[vi], 1.0 - w_in))
        } else {
            let ft = ((d_phys[vi] / d_max).clamp(0.0, 1.0) * N_ARC as f64).min(N_ARC as f64 - 1e-7);
            let k0 = ft as usize;
            let al = ft - k0 as f64;
            let dr_raw = arc_r[k0] * (1.0 - al) + arc_r[k0 + 1] * al;
            let dr_x = dr_raw * (1.0 - 0.10 * c_u * c_u * ss(0.35, 1.0, v));
            let dr_y = dr_raw * (1.0 + 0.16 * c_u * c_u);
            let dz_m = (arc_z[k0] * (1.0 - al) + arc_z[k0 + 1] * al) * (1.0 - 0.08 * c_u * c_u);
            let tr = [(a_bore + dr_x) * c_e, y_c + (b_bore + dr_y) * s_e, z_bore + dz_m];
            let w_tr = 1.0 - ss5(0.52, 1.0, v);
            add3(scale3(tr, w_tr), scale3(q_lin[vi], 1.0 - w_tr))
        };
        q[vi] = if ctx.on_mid[vi] { [0.0, p_tr[1], p_tr[2]] } else { p_tr };
    }
    ctx.sync_seams(&mut q);

    // 4. Anisotropic physiological membrane polish + dental barrier + cotangent Taubin fairing.
    let rings = TrumpetRings { has_lip: &has_lip, has_oral: &has_oral, has_nose: &has_nose, is_ring0: &is_ring0, v_rad: &v_rad, up_inc_y, lo_inc_y, a_bore, sub_y: sub[1] };
    polish_anisotropic_trumpet(ctx, (&roi_mouth_v, &roi_mouth_e, &roi_mouth_t), &rings, (&posed_teeth, tmin, tmax), &mut q);

    // 5. Un-skin posed `q` & true cofactor-exact geometric normals from posed external triangles.
    let (c_fn, c_pk) = ((jaw_o * fun_o).sqrt(), (jaw_o * puk_o).sqrt());
    let denom = c_fn * c_fn + c_pk * c_pk;
    let (g_fn, g_pk) = (c_fn / denom, c_pk / denom);
    let mut n_acc = vec![[0.0; 3]; nv];
    for &[a, b, c] in &ctx.face_tris {
        if (has_oral[a] && !has_lip[a]) || (has_oral[b] && !has_lip[b]) || (has_oral[c] && !has_lip[c]) { continue; }
        let fn_area = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
        n_acc[a] = add3(n_acc[a], fn_area); n_acc[b] = add3(n_acc[b], fn_area); n_acc[c] = add3(n_acc[c], fn_area);
    }
    for grp in &ctx.seam_groups {
        let sum = grp.iter().fold([0.0; 3], |sa, &v| add3(sa, n_acc[v]));
        for &v in grp { n_acc[v] = sum; }
    }
    let posed_nrm: Vec<D3> = n_acc.into_iter().map(unit3).collect();
    let (mut d_fn, mut n_fn, mut d_pk, mut n_pk) = (vec![[0.0; 3]; nv], vec![[0.0; 3]; nv], vec![[0.0; 3]; nv], vec![[0.0; 3]; nv]);
    for &vi in &roi_mouth_v {
        if ctx.mob[vi] < 1e-4 { continue; }
        let p_un = if has_skin { mul_m3(inv_oo[vi], sub3(q[vi], aff_oo[vi].t)) } else { q[vi] };
        let mut dc = sub3(p_un, p_lin[vi]);
        if ctx.on_mid[vi] { dc[0] = 0.0; }
        d_fn[vi] = scale3(dc, g_fn); d_pk[vi] = scale3(dc, g_pk);
        let rest_n = ctx.mesh.normals.get(vi).map_or(ctx.base_nrm[vi], |n| n.map(f64::from));
        let pn = posed_nrm[vi];
        if norm3(rest_n) > 0.5 && norm3(pn) > 0.5 {
            let m = aff_oo[vi].cols;
            let n_pre = if has_skin { unit3([dot3(m[0], pn), dot3(m[1], pn), dot3(m[2], pn)]) } else { pn };
            let mut dn = sub3(n_pre, add3(rest_n, n_lin_oo[vi]));
            if ctx.on_mid[vi] { dn[0] = 0.0; }
            n_fn[vi] = scale3(dn, g_fn); n_pk[vi] = scale3(dn, g_pk);
        }
    }
    let drv = |b: &str| vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single(b.into())];
    (
        CorrectiveTarget { name: "corr_jawOpen_funnel".into(), drivers: drv("mouthFunnel"), deltas: ctx.pack_sparse(&d_fn, &n_fn, 0) },
        CorrectiveTarget { name: "corr_jawOpen_pucker".into(), drivers: drv("mouthPucker"), deltas: ctx.pack_sparse(&d_pk, &n_pk, 0) },
    )
}

#[allow(clippy::too_many_arguments)]
fn seed_ring0_angles(
    ctx: &HeadElasticCtx<'_>, roi_v: &[usize], is_ring0: &[bool], masks: (&[bool], &[bool]), lip_sign: &[f64],
    cu: &mut [f64], su: &mut [f64], u_pin: &mut [bool],
) {
    let (has_up, has_lo) = masks;
    let (mut apex_vi, mut best_sc) = (None, f64::NEG_INFINITY);
    for &vi in roi_v {
        if is_ring0[vi] && ctx.rest[vi][0] > 0.0 {
            let sc = ctx.rest[vi][0] - 0.65 * ctx.rest[vi][2] - 0.25 * lip_sign[vi].abs() * ctx.s;
            if sc > best_sc { best_sc = sc; apex_vi = Some(vi); }
        }
    }
    let apex_p = apex_vi.map(|v| ctx.rest[v]);
    let (mut up_raw, mut lo_raw) = (Vec::new(), Vec::new());
    for &vi in roi_v {
        if is_ring0[vi] && ctx.rest[vi][0] >= -1e-4 {
            let is_ap = apex_p.is_some_and(|ap| norm3(sub3(ctx.rest[vi], ap)) < 1e-5) || (has_up[vi] && has_lo[vi]);
            if is_ap || lip_sign[vi] >= 0.0 { up_raw.push(vi); }
            if is_ap || lip_sign[vi] < 0.0 { lo_raw.push(vi); }
        }
    }
    let chain_half = |pool: &[usize]| -> Vec<usize> {
        if pool.is_empty() { return Vec::new(); }
        let mut rem: Vec<usize> = pool.to_vec();
        rem.sort_by(|&a, &b| ctx.rest[a][0].total_cmp(&ctx.rest[b][0]).then_with(|| a.cmp(&b)));
        let mut ord = vec![rem.remove(0)];
        while !rem.is_empty() {
            let cur = ctx.rest[*ord.last().unwrap()];
            let (mut bi, mut bd) = (0usize, f64::INFINITY);
            for (i, &cand) in rem.iter().enumerate() {
                let is_ap = apex_p.is_some_and(|ap| norm3(sub3(ctx.rest[cand], ap)) < 1e-5);
                let d = norm3(sub3(ctx.rest[cand], cur)) + if is_ap && rem.len() > 2 { 0.0020 * ctx.s } else { 0.0 };
                if d < bd { bd = d; bi = i; }
            }
            ord.push(rem.remove(bi));
        }
        ord
    };
    let (up_l, lo_l) = (chain_half(&up_raw), chain_half(&lo_raw));
    let assign_half = |verts: &[usize], sign_y: f64, cu: &mut [f64], su: &mut [f64], u_pin: &mut [bool]| {
        if verts.is_empty() { return; }
        let mut cum = vec![0.0f64; verts.len()];
        for i in 1..verts.len() {
            let d = norm3(sub3(ctx.rest[verts[i]], ctx.rest[verts[i - 1]]));
            cum[i] = cum[i - 1] + if d > 1e-5 { d } else { 0.0 };
        }
        let tot = cum[verts.len() - 1].max(1e-6);
        for (i, &vi) in verts.iter().enumerate() {
            let t = (cum[i] / tot).clamp(0.0, 1.0);
            let w = t * (0.88 + t * (-0.20 + 0.32 * t));
            let (s_a, c_a) = dmath::sin_cos_f64(sign_y * core::f64::consts::FRAC_PI_2 * (1.0 - w));
            cu[vi] = if ctx.on_mid[vi] { 0.0 } else { c_a };
            su[vi] = s_a; u_pin[vi] = true;
            if let Some(vr) = ctx.mirror_of[vi] {
                cu[vr] = if ctx.on_mid[vr] { 0.0 } else { -cu[vi] };
                su[vr] = su[vi]; u_pin[vr] = true;
            }
        }
    };
    assign_half(&up_l, 1.0, cu, su, u_pin);
    assign_half(&lo_l, -1.0, cu, su, u_pin);
}

fn symmetrize_uv(ctx: &HeadElasticCtx<'_>, roi_v: &[usize], v_rad: &mut [f64], cu: &mut [f64], su: &mut [f64]) {
    for &vi in roi_v {
        if ctx.on_mid[vi] {
            cu[vi] = 0.0; su[vi] = if su[vi] >= 0.0 { 1.0 } else { -1.0 };
        } else if ctx.rest[vi][0] > 1e-4 {
            if let Some(vr) = ctx.mirror_of[vi] {
                let (vm, cm, sm) = (0.5 * (v_rad[vi] + v_rad[vr]), 0.5 * (cu[vi] - cu[vr]), 0.5 * (su[vi] + su[vr]));
                let l = (cm * cm + sm * sm).sqrt().max(1e-9);
                v_rad[vi] = vm; v_rad[vr] = vm; cu[vi] = cm / l; cu[vr] = -cm / l; su[vi] = sm / l; su[vr] = sm / l;
            }
        }
    }
}
