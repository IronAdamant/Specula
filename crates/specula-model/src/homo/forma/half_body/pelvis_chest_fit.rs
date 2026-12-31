//! Catmull-Clark subdivided pelvis (`coxa`) monotone-cubic bisection, chest wall tape solver,
//! shoulder girdle invocation, and post-girdle chest re-fit.

use specula_corpus::Sex;

use super::shoulder_axilla::{shape_shoulder_girdle, GirdleIn};
use super::torso_rings::{TorsoRingParams, BACK_ROUND, BACK_X};
use super::super::*;

/// Inputs for [`fit_pelvis_chest_and_girdle`] bridging trunk measurements, leg-root scratch rings,
/// and neck-collar shoulder girdle constraints.
pub(super) struct PelvisChestFitIn<'a> {
    pub(super) sk: &'a MorphedSkeleton,
    pub(super) foot: &'a pes::Foot,
    pub(super) sex: Sex,
    pub(super) skin_c: Rgba,
    pub(super) collar_pos: [D3; COLS],
    pub(super) cr_f: D3,
    pub(super) cr_m: D3,
    pub(super) cr_b: D3,
    pub(super) th_f: D3,
    pub(super) th_m: D3,
    pub(super) th_b: D3,
    pub(super) t_furrow: f64,
    pub(super) t_lower: f64,
    pub(super) thigh_r_raw: f64,
    pub(super) lower_thigh_r_raw: f64,
    pub(super) calf_r_raw: f64,
    pub(super) ankle_r_raw: f64,
    pub(super) malleoli_rx_raw: f64,
    pub(super) y_hip_meas: f64,
    pub(super) y_acromion_girdle: f64,
    pub(super) y_axilla_girdle: f64,
    pub(super) chest_cal_rx: f64,
    pub(super) target_hip_girth: f64,
    pub(super) target_chest_girth: f64,
}

/// Solves the 3-handle `coxa` pelvis section (`kh, kd, fill`), fits the pre-girdle chest wall,
/// shapes the shoulder girdle (`rows 5..=14`), and re-fits chest row 7 depth & girth.
/// Returns `hip_x_leg` for downstream `build_leg_and_foot`.
pub(super) fn fit_pelvis_chest_and_girdle(
    tpos: &mut [[D3; COLS]; TORSO_ROWS],
    row_z_off: &[f64; TORSO_ROWS],
    p: &TorsoRingParams,
    fit: &PelvisChestFitIn<'_>,
) -> f64 {
    const AZ: [f64; COLS] = TORSO_AZ;

    // 2) The pelvis (FORM_MEND_RELIEF, the lead's rulings 12 to 14). Three sizes meet at the
    // buttock's level, all MEASURED: the hip's breadth, the buttock's depth and the hip's girth.
    const HIP_SIDE_MAX: f64 = 1.03;
    const FILL: [f64; 2] = [1.7, 4.0];
    let y_bh = p.y_buttock_posed.max(p.y_crotch + 0.004 * p.s_h);
    let (h_rx, h_rzf, h_rzb, _, h_zoff) = p.row_spec(1);
    let hip_sec = |kh: f64, kd: f64, fill: f64| -> [[f64; 2]; COLS] {
        std::array::from_fn(|c| {
            let az = AZ[c];
            let (rx, rz) = (kh * h_rx, kd * if az <= 90.0 { h_rzf } else { h_rzb });
            let (mut x, mut z) = superellipse_pt(rx, rz, fill, az);
            if c == 0 || c == COLS - 1 {
                x = 0.0;
            }
            if (7..=9).contains(&c) {
                let xt = BACK_X[c];
                let pw = |v: f64, e: f64| if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * e) };
                let z_sq = pw(1.0 - pw(xt, fill), 1.0 / fill);
                let z_el = (1.0 - xt * xt).max(0.0).sqrt();
                x = xt * rx;
                z = -rz * (z_sq + (z_el - z_sq) * BACK_ROUND[c]) - kd * p.glute_amp * [0.1, 1.0, 0.75][c - 7];
            }
            z += h_zoff;
            if c == COLS - 1 {
                z += 0.55 * p.glute_amp + 0.20 * p.seat_rz;
            }
            [x, z]
        })
    };
    let leg_r0_pos = |row0: &[D3; COLS]| -> [D3; 12] {
        std::array::from_fn(|k| match k {
            0 => fit.th_f,
            1 => fit.th_m,
            2 => fit.th_b,
            _ => row0[12 - k],
        })
    };
    let plan_leg = |row0: &[D3; COLS], hip_x: f64| -> [[D3; 12]; 2] {
        let mut m = BodyQuadMesh::default();
        let r0p = leg_r0_pos(row0);
        let ids: [usize; 12] = std::array::from_fn(|k| m.push_vert(BVert::new_uv(r0p[k], fit.skin_c, &[(BONE_HIPS, 1.0)], [0.0, 0.0])));
        let mut scratch_nails = BodyQuadMesh::default();
        let (_, top) = build_leg_and_foot(
            &mut m,
            &mut scratch_nails,
            ids,
            fit.sk,
            fit.foot,
            p.y_crotch,
            hip_x,
            p.s_h,
            fit.t_furrow,
            fit.t_lower,
            p.subdiv,
            fit.thigh_r_raw,
            fit.lower_thigh_r_raw,
            fit.calf_r_raw,
            fit.ankle_r_raw,
            fit.malleoli_rx_raw,
            p.inner_x,
            fit.skin_c,
            false,
        );
        top.map(|ring| ring.map(|i| m.verts[i].pos))
    };
    let patch = |tp: &[[D3; COLS]; TORSO_ROWS], legs: &[[D3; 12]; 2]| -> [[D3; COLS]; 9] {
        let leg = |i: usize| -> [D3; COLS] {
            std::array::from_fn(|c| match c {
                0 => if i == 0 { fit.cr_f } else { fit.cr_m },
                10 => if i == 0 { fit.cr_b } else { fit.cr_m },
                _ => legs[i][12 - c],
            })
        };
        let (t0, t1) = (leg(0), leg(1));
        let t2: [D3; COLS] = std::array::from_fn(|c| std::array::from_fn(|i| 2.0 * t1[c][i] - t0[c][i]));
        [t2, t1, t0, tp[0], tp[1], tp[2], tp[3], tp[4], tp[5]]
    };
    let row_y: [[f64; COLS]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| tpos[r][c][1]));
    let lay = |tp: &mut [[D3; COLS]; TORSO_ROWS], legs: &[[D3; 12]; 2], kh: f64, kd: f64, fill: f64| {
        let s = hip_sec(kh, kd, fill);
        for c in 0..COLS {
            let midline = c == 0 || c == COLS - 1;
            let mut knots: Vec<D3> = Vec::with_capacity(5);
            if midline {
                knots.push([tp[0][c][1], tp[0][c][0], tp[0][c][2]]);
            } else {
                for pt in [legs[1][12 - c], legs[0][12 - c]] {
                    knots.push([pt[1], pt[0], pt[2]]);
                }
            }
            knots.push([y_bh, s[c][0], s[c][1]]);
            for r in [3usize, 4] {
                knots.push([tp[r][c][1], tp[r][c][0], tp[r][c][2]]);
            }
            let (mut ys, mut xs, mut zs) = (Vec::with_capacity(5), Vec::with_capacity(5), Vec::with_capacity(5));
            for k in knots {
                if ys.last().is_none_or(|&l: &f64| k[0] > l + 1e-6) {
                    ys.push(k[0]);
                    xs.push(k[1]);
                    zs.push(k[2]);
                }
            }
            for r in if midline { 1..=2 } else { 0..=2 } {
                let y = row_y[r][c];
                tp[r][c][0] = coxa::monotone_cubic(&ys, &xs, y);
                tp[r][c][2] = coxa::monotone_cubic(&ys, &zs, y);
            }
        }
    };
    let (mut kh, mut kd, mut fill) = (1.0f64, 1.0f64, p.p_hip.clamp(FILL[0], FILL[1]));
    let hip_x_at = |kh: f64, kd: f64, fill: f64| hip_sec(kh, kd, fill).iter().fold(0.0f64, |m, pt| m.max(pt[0])).min(HIP_SIDE_MAX * p.hip_rx);
    let hip_x_leg = hip_x_at(kh, kd, fill);
    let legs = plan_leg(&tpos[0], hip_x_leg);
    let size_of = |tp: &[[D3; COLS]; TORSO_ROWS]| coxa::sizes(&patch(tp, &legs), p.subdiv.min(2), y_bh, p.y_crotch, fit.y_hip_meas);
    for _ in 0..3 {
        let mut tp = *tpos;
        kh = coxa::bisect(0.85, 1.15, |k| {
            lay(&mut tp, &legs, k, kd, fill);
            size_of(&tp).breadth >= 2.0 * p.hip_rx
        });
        kd = coxa::bisect(0.80, 1.25, |k| {
            lay(&mut tp, &legs, kh, k, fill);
            size_of(&tp).depth >= 2.0 * p.seat_rz
        });
        fill = coxa::bisect(FILL[0], FILL[1], |f| {
            lay(&mut tp, &legs, kh, kd, f);
            size_of(&tp).girth >= fit.target_hip_girth
        });
    }
    lay(tpos, &legs, kh, kd, fill);

    // 3) FORM_MEND 2.2, the chest's section (`chest_rule`), solved on the finished section.
    let mut relief = *chest_relief(fit.sex);
    if p.m_male > 0.0 {
        relief[0] *= 1.0 - 0.15 * p.m_male;
        relief[10] *= 1.0 - 0.10 * p.m_male;
    }
    if p.is_female {
        let (_, r8_rzf, _, _, _) = p.row_spec(8);
        tpos[8][0][2] = tpos[8][0][2].min(row_z_off[8] + 0.78 * r8_rzf);
    }
    let place_chest = |tpos: &mut [[D3; COLS]; TORSO_ROWS], rx: f64, rz: f64, n: f64| -> (f64, f64, f64) {
        let out: [f64; COLS] = std::array::from_fn(|c| relief[c] * rz * if AZ[c] <= 90.0 { 1.0 } else { -1.0 });
        let target: [[f64; 2]; COLS] = std::array::from_fn(|c| {
            let (x, z) = superellipse_pt(rx, rz, n, AZ[c]);
            [if c == 0 || c == COLS - 1 { 0.0 } else { x }, row_z_off[7] + z]
        });
        for c in 0..COLS {
            tpos[7][c][0] = target[c][0];
            tpos[7][c][2] = target[c][1];
        }
        if p.subdiv > 0 {
            let step = p.subdiv.min(2);
            for _ in 0..8 {
                let pts = chest_ring_points(&tpos[6], &tpos[7], &tpos[8], &p.arm0_bot, p.subdiv);
                for c in 0..COLS {
                    let got = pts[c << step];
                    if c != 0 && c != COLS - 1 {
                        tpos[7][c][0] += target[c][0] - got[0];
                    }
                    tpos[7][c][2] += target[c][1] - got[1];
                }
            }
        }
        for (pt, o) in tpos[7].iter_mut().zip(out) {
            pt[2] += o;
        }
        chest_ring_metrics(&tpos[6], &tpos[7], &tpos[8], &p.arm0_bot, p.subdiv)
    };
    let halve = |lo: f64, hi: f64, longer: &mut dyn FnMut(f64) -> bool| -> f64 {
        let (mut lo, mut hi) = (lo, hi);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if longer(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let mut wall_rx = p.chest_rx;
    let mut wall_rz = p.chest_half_depth;
    let mut wall_n = p.n_chest;
    for _ in 0..3 {
        let (_, d, _) = place_chest(tpos, wall_rx, wall_rz, wall_n);
        wall_rz *= 2.0 * p.chest_rz / d.max(1e-6);
        let rz = wall_rz;
        wall_rx = halve(0.80 * wall_rx, 1.25 * wall_rx, &mut |rx| place_chest(tpos, rx, rz, wall_n).2 >= fit.target_chest_girth);
        let (b, _, _) = place_chest(tpos, wall_rx, wall_rz, wall_n);
        if b < 2.0 * fit.chest_cal_rx {
            wall_rx *= 2.0 * fit.chest_cal_rx / b.max(1e-6);
            let rx = wall_rx;
            if place_chest(tpos, rx, rz, 2.0).2 >= fit.target_chest_girth {
                wall_n = 2.0;
            } else {
                wall_n = halve(2.0, wall_n, &mut |n| place_chest(tpos, rx, rz, n).2 >= fit.target_chest_girth);
            }
        }
    }
    let _ = place_chest(tpos, wall_rx, wall_rz, wall_n);

    // 4) FORM_MEND 2.1: the shoulder girdle.
    shape_shoulder_girdle(
        tpos,
        &GirdleIn {
            joint: fit.sk.shoulder,
            biacromial_rx: p.biacromial_rx,
            fold_rx: p.chest_rx,
            chest_rz: p.chest_rz,
            y_acromion: fit.y_acromion_girdle,
            y_axilla: fit.y_axilla_girdle,
            row_spec: [p.row_spec(9), p.row_spec(10)],
            y_rows: p.y_rows,
            s_h: p.s_h * p.trunk_scale,
            collar: fit.collar_pos,
            muscle: p.m_male,
        },
    );

    // 5) Re-fit chest row 7 depth and girth after the girdle positioned row 8 and the armhole floor.
    for _ in 0..3 {
        let (_, got_d, _) = chest_ring_metrics(&tpos[6], &tpos[7], &tpos[8], &p.arm0_bot, p.subdiv);
        let kz = if got_d > 1e-6 { (2.0 * p.chest_rz / got_d).clamp(0.9, 1.1) } else { 1.0 };
        for pt in tpos[7].iter_mut() {
            pt[2] = row_z_off[7] + (pt[2] - row_z_off[7]) * kz;
        }
        let row7 = tpos[7];
        let tape_at = |kx: f64| {
            let mut r = row7;
            for pt in r.iter_mut() {
                pt[0] *= kx;
            }
            chest_ring_metrics(&tpos[6], &r, &tpos[8], &p.arm0_bot, p.subdiv)
        };
        let mut kx = halve(0.9, 1.1, &mut |kx| tape_at(kx).2 >= fit.target_chest_girth);
        let b = tape_at(kx).0;
        if b < 2.0 * fit.chest_cal_rx {
            kx *= 2.0 * fit.chest_cal_rx / b.max(1e-6);
        }
        for pt in tpos[7].iter_mut() {
            pt[0] *= kx;
        }
    }

    hip_x_leg
}
