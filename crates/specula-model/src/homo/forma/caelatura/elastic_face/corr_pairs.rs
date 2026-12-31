//! Paired nonlinear corrective residual solvers.

use super::*;

pub(super) fn solve_corr_jaw_smile(w: &Wave3Inputs<'_>) -> (CorrectiveTarget, CorrectiveTarget) {
    let Wave3Inputs { ctx, nv, s, roi_mouth_l_v, roi_mouth_l_e, roi_mouth_l_t, jaw_mats_smile_ref, d_jaw_ref, n_jaw_ref, d_smile_l_ref, n_smile_l_ref, .. } = *w;
    let corr_nrm_ref = |dl: &[D3], nl: &[D3], dc: &[D3], lm: bool| ctx.corr_nrm_residual(dl, nl, dc, lm);
        let (d_jaw, n_jaw, d_smile_l, n_smile_l) = (d_jaw_ref, n_jaw_ref, d_smile_l_ref, n_smile_l_ref);
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_jaw[vi], d_smile_l[vi]);
            n_lin[vi] = add3(n_jaw[vi], n_smile_l[vi]);
        }
        let mut d_corr = vec![[0.0; 3]; nv];
        let mc = ctx.lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, ctx.stom[1], ctx.stom[2] - 0.008 * s]);
        for &vi in &roi_mouth_l_v {
            let p = ctx.rest[vi];
            let g = gauss2(p[0], p[1], mc[0] + 0.008 * s, ctx.stom[1] - 0.003 * s, 0.020 * s, 0.018 * s)
                * ss(0.0, 0.004 * s, p[0]);
            d_corr[vi] = [0.0008 * s * g, -0.0022 * s * g, -0.0010 * s * g];
        }
        ctx.relax_field(
            &roi_mouth_l_v,
            &roi_mouth_l_e,
            &roi_mouth_l_t,
            Some(&d_lin),
            jaw_mats_smile_ref,
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.34,
                min_comp: 0.70,
                min_area: 0.56,
                omega: 1.25,
                iters: 14,
                gs_sweeps: 36,
                side_mode: 1,
                eyeball: None,
                dental_margin: None,
                dental_jaw_fwd: 0.0,
                mid_phases: &[(0.5, 0.25)],
            },
        );
        let n_corr_l = corr_nrm_ref(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        (
            CorrectiveTarget {
                name: "corr_jawOpen_smileL".into(),
                drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthSmileL".into())],
                deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
            },
            CorrectiveTarget {
                name: "corr_jawOpen_smileR".into(),
                drivers: vec![CorrectiveDriver::Single("jawOpen".into()), CorrectiveDriver::Single("mouthSmileR".into())],
                deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
            },
        )
}

pub(super) fn solve_corr_blink_squint(w: &Wave3Inputs<'_>) -> (CorrectiveTarget, CorrectiveTarget) {
    let Wave3Inputs { ctx, rig, nv, s, roi_eye_l_v, roi_eye_l_e, roi_eye_l_t, eye_c_l, eye_r_l, eye_clear_r, d_blink_l_ref, n_blink_l_ref, d_cheek_l_ref, n_cheek_l_ref, .. } = *w;
        let (d_blink_l, n_blink_l, d_cheek_l, n_cheek_l) = (d_blink_l_ref, n_blink_l_ref, d_cheek_l_ref, n_cheek_l_ref);
        let eyelid_mats = rig.map(|r| eyelid_arc::build_eyelid_blink_skin_mats(r, 1.0, 0.0));
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_blink_l[vi], d_cheek_l[vi]);
            n_lin[vi] = add3(n_blink_l[vi], n_cheek_l[vi]);
        }
        let el = ctx.lm.points.get("head.eye_l.lower").copied().unwrap_or([eye_c_l[0], eye_c_l[1] - 0.005 * s, eye_c_l[2] + eye_r_l]);
        let eu = ctx.lm.points.get("head.eye_l.upper").copied().unwrap_or([eye_c_l[0], eye_c_l[1] + 0.005 * s, eye_c_l[2] + eye_r_l]);
        let y_mid = 0.5 * (el[1] + eu[1]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_eye_l_v {
            let p = ctx.rest[vi];
            let g_lo = gauss2(p[0], p[1], eye_c_l[0], el[1] - 0.002 * s, 0.015 * s, 0.006 * s)
                * (1.0 - ss(y_mid - 0.002 * s, y_mid + 0.002 * s, p[1]));
            let g_up = gauss2(p[0], p[1], eye_c_l[0], eu[1] + 0.002 * s, 0.015 * s, 0.006 * s)
                * ss(y_mid - 0.002 * s, y_mid + 0.002 * s, p[1]);
            d_corr[vi] = [0.0, (-0.0006 * g_lo + 0.0005 * g_up) * s, 0.0004 * (g_lo + g_up) * s];
        }
        ctx.relax_field(
            &roi_eye_l_v,
            &roi_eye_l_e,
            &roi_eye_l_t,
            Some(&d_lin),
            eyelid_mats.as_deref(),
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.30,
                min_comp: 0.71,
                min_area: 0.58,
                omega: 1.28,
                iters: 36,
                gs_sweeps: 52,
                side_mode: 1,
                eyeball: Some((eye_c_l, eye_clear_r, true)),
                dental_margin: None,
                dental_jaw_fwd: 0.0,
                mid_phases: &[],
            },
        );
        let n_corr_l = ctx.corr_nrm_residual_skinned(&d_lin, &n_lin, &d_corr, eyelid_mats.as_deref(), false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        (
            CorrectiveTarget {
                name: "corr_blinkL_squintL".into(),
                drivers: vec![CorrectiveDriver::Single("eyeBlinkL".into()), CorrectiveDriver::Single("cheekSquintL".into())],
                deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
            },
            CorrectiveTarget {
                name: "corr_blinkR_squintR".into(),
                drivers: vec![CorrectiveDriver::Single("eyeBlinkR".into()), CorrectiveDriver::Single("cheekSquintR".into())],
                deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
            },
        )
}

pub(super) fn solve_corr_brow_sneer(w: &Wave3Inputs<'_>) -> (CorrectiveTarget, CorrectiveTarget) {
    let Wave3Inputs { ctx, nv, s, atomic_ro, roi_brow_l_v, roi_brow_l_e, roi_brow_l_t, roi_forehead_v, roi_forehead_e, roi_forehead_t, eye_c_l, d_brow_l_ref, n_brow_l_ref, d_sneer_l_ref, n_sneer_l_ref, d_sneer_r_ref, .. } = *w;
    let unpack_ref = |mt: &MorphTarget| ctx.unpack_target(mt);
    let corr_nrm_ref = |dl: &[D3], nl: &[D3], dc: &[D3], lm: bool| ctx.corr_nrm_residual(dl, nl, dc, lm);
        let (d_brow_l, n_brow_l, d_sneer_l, n_sneer_l, d_sneer_r) =
            (d_brow_l_ref, n_brow_l_ref, d_sneer_l_ref, n_sneer_l_ref, d_sneer_r_ref);
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_brow_l[vi], d_sneer_l[vi]);
            n_lin[vi] = add3(n_brow_l[vi], n_sneer_l[vi]);
        }
        let sel = ctx.lm.points.get("head.face.sellion").copied().unwrap_or([0.0, eye_c_l[1] + 0.008 * s, eye_c_l[2] + 0.015 * s]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_brow_l_v {
            let p = ctx.rest[vi];
            let sm = ss(0.0, 0.004 * s, p[0]);
            let g = gauss2(p[0], p[1], 0.008 * s, sel[1] + 0.001 * s, 0.010 * s, 0.005 * s) * sm;
            d_corr[vi] = [-0.0005 * s * g, 0.0, -0.0009 * s * g];
        }
        ctx.relax_field(
            &roi_brow_l_v,
            &roi_brow_l_e,
            &roi_brow_l_t,
            Some(&d_lin),
            None,
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.24,
                min_comp: 0.78,
                min_area: 0.68,
                omega: 1.25,
                iters: 14,
                gs_sweeps: 36,
                side_mode: 1,
                eyeball: None,
                dental_margin: None,
                dental_jaw_fwd: 0.0,
                mid_phases: &[],
            },
        );
        {
            let (d_brow_r, _) = unpack_ref(&atomic_ro[BROW_DOWN_R]);
            let mut d_br_lin = vec![[0.0; 3]; nv];
            for &vi in &ctx.head_verts {
                let b = add3(d_brow_l[vi], d_brow_r[vi]);
                let sn = add3(d_sneer_l[vi], d_sneer_r[vi]);
                d_br_lin[vi] = add3(scale3(b, 0.96), scale3(sn, 0.45));
            }
            let w_bs = (0.96f64 * 0.45f64).sqrt();
            let (d_cr_r, _) = ctx.mirror_lr(&d_corr, &d_corr);
            let mut d_bs_c: Vec<D3> = (0..nv).map(|vi| scale3(add3(d_corr[vi], d_cr_r[vi]), w_bs)).collect();
            ctx.relax_field(
                &roi_forehead_v,
                &roi_forehead_e,
                &roi_forehead_t,
                Some(&d_br_lin),
                None,
                &mut d_bs_c,
                &LocalPbdCfg {
                    max_stretch: 1.24,
                    min_comp: 0.78,
                    min_area: 0.64,
                    omega: 1.25,
                    iters: 0,
                    gs_sweeps: 36,
                    side_mode: 0,
                    eyeball: None,
                    dental_margin: None,
                    dental_jaw_fwd: 0.0,
                    mid_phases: &[],
                },
            );
            for &vi in &roi_brow_l_v {
                if ctx.rest[vi][0] > 1e-4 {
                    d_corr[vi] = scale3(d_bs_c[vi], 1.0 / w_bs);
                }
            }
        }
        let n_corr_l = corr_nrm_ref(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        (
            CorrectiveTarget {
                name: "corr_browDownL_sneerL".into(),
                drivers: vec![CorrectiveDriver::Single("browDownL".into()), CorrectiveDriver::Single("noseSneerL".into())],
                deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
            },
            CorrectiveTarget {
                name: "corr_browDownR_sneerR".into(),
                drivers: vec![CorrectiveDriver::Single("browDownR".into()), CorrectiveDriver::Single("noseSneerR".into())],
                deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
            },
        )
}

pub(super) fn solve_corr_smile_cheek(w: &Wave3Inputs<'_>) -> (CorrectiveTarget, CorrectiveTarget) {
    let Wave3Inputs { ctx, nv, s, roi_mouth_l_v, roi_mouth_l_e, roi_mouth_l_t, eye_c_l, eye_clear_r, d_smile_l_ref, n_smile_l_ref, d_cheek_l_ref, n_cheek_l_ref, .. } = *w;
    let corr_nrm_ref = |dl: &[D3], nl: &[D3], dc: &[D3], lm: bool| ctx.corr_nrm_residual(dl, nl, dc, lm);
        let (d_smile_l, n_smile_l, d_cheek_l, n_cheek_l) = (d_smile_l_ref, n_smile_l_ref, d_cheek_l_ref, n_cheek_l_ref);
        let mut d_lin = vec![[0.0; 3]; nv];
        let mut n_lin = vec![[0.0; 3]; nv];
        for &vi in &ctx.head_verts {
            d_lin[vi] = add3(d_smile_l[vi], d_cheek_l[vi]);
            n_lin[vi] = add3(n_smile_l[vi], n_cheek_l[vi]);
        }
        let cheek = ctx.lm.points.get("head.cheek_l.apex").copied().unwrap_or([0.048 * s, ctx.stom[1] + 0.028 * s, ctx.stom[2] - 0.014 * s]);
        let mut d_corr = vec![[0.0; 3]; nv];
        for &vi in &roi_mouth_l_v {
            let p = ctx.rest[vi];
            let g = gauss2(p[0], p[1], cheek[0], cheek[1] - 0.005 * s, 0.022 * s, 0.016 * s)
                * ss(0.0, 0.004 * s, p[0]);
            d_corr[vi] = [0.0005 * s * g, -0.0009 * s * g, 0.0012 * s * g];
        }
        ctx.relax_field(
            &roi_mouth_l_v,
            &roi_mouth_l_e,
            &roi_mouth_l_t,
            Some(&d_lin),
            None,
            &mut d_corr,
            &LocalPbdCfg {
                max_stretch: 1.32,
                min_comp: 0.72,
                min_area: 0.58,
                omega: 1.25,
                iters: 14,
                gs_sweeps: 36,
                side_mode: 1,
                eyeball: Some((eye_c_l, eye_clear_r, false)),
                dental_margin: None,
                dental_jaw_fwd: 0.0,
                mid_phases: &[],
            },
        );
        let n_corr_l = corr_nrm_ref(&d_lin, &n_lin, &d_corr, false);
        let (d_corr_r, n_corr_r) = ctx.mirror_lr(&d_corr, &n_corr_l);
        (
            CorrectiveTarget {
                name: "corr_smileL_cheekSquintL".into(),
                drivers: vec![CorrectiveDriver::Single("mouthSmileL".into()), CorrectiveDriver::Single("cheekSquintL".into())],
                deltas: ctx.pack_sparse(&d_corr, &n_corr_l, 1),
            },
            CorrectiveTarget {
                name: "corr_smileR_cheekSquintR".into(),
                drivers: vec![CorrectiveDriver::Single("mouthSmileR".into()), CorrectiveDriver::Single("cheekSquintR".into())],
                deltas: ctx.pack_sparse(&d_corr_r, &n_corr_r, -1),
            },
        )
}

pub(super) fn solve_corr_grip_thumb(w: &Wave3Inputs<'_>) -> (CorrectiveTarget, CorrectiveTarget) {
    let Wave3Inputs { atomic_ro, .. } = *w;
        let mut pair = Vec::with_capacity(2);
        for &(name, grip_i, thumb_i, g_name, t_name) in &[
            ("corr_gripL_thumbL", HAND_GRIP_L, THUMB_WEB_L, "handGripPadL", "thumbOpposeWebL"),
            ("corr_gripR_thumbR", HAND_GRIP_R, THUMB_WEB_R, "handGripPadR", "thumbOpposeWebR"),
        ] {
            let mut grip_map: BTreeMap<u32, MorphDelta> = BTreeMap::new();
            for d in &atomic_ro[grip_i].deltas { grip_map.insert(d.vert, *d); }
            let mut deltas = Vec::new();
            for td in &atomic_ro[thumb_i].deltas {
                if let Some(gd) = grip_map.get(&td.vert) {
                    let dp = [
                        -0.32 * (f64::from(gd.dpos[0]) + f64::from(td.dpos[0])),
                        -0.32 * (f64::from(gd.dpos[1]) + f64::from(td.dpos[1])),
                        -0.32 * (f64::from(gd.dpos[2]) + f64::from(td.dpos[2])),
                    ];
                    let dn = [
                        -0.25 * (f64::from(gd.dnrm[0]) + f64::from(td.dnrm[0])),
                        -0.25 * (f64::from(gd.dnrm[1]) + f64::from(td.dnrm[1])),
                        -0.25 * (f64::from(gd.dnrm[2]) + f64::from(td.dnrm[2])),
                    ];
                    if norm3(dp) > 1.5e-5 || norm3(dn) > 2.5e-3 {
                        deltas.push(MorphDelta { vert: td.vert, dpos: dp.map(|v| v as f32), dnrm: dn.map(|v| v as f32) });
                    }
                }
            }
            pair.push(CorrectiveTarget {
                name: name.into(),
                drivers: vec![CorrectiveDriver::Single(g_name.into()), CorrectiveDriver::Single(t_name.into())],
                deltas,
            });
        }
        let c12 = pair.pop().expect("c12");
        let c11 = pair.pop().expect("c11");
        (c11, c12)
}
