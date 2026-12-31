#![forbid(unsafe_code)]
//! Single-source sex-, age-, and adipose-aware craniofacial plane relief (`DISC-B1`).
//!
//! `caput::rete::features` already interpolates the base 54-landmark anthropometric head surface.
//! This module adds dimorphic bony and soft-tissue plane definition without double-stacking:
//! - **Midline-bridged supraorbital/frontal arch (`0.58 + 0.42 * sin^2`):** maintains positive
//!   convex sagittal and coronal curvature across `x = 0` (`~3.6 mm` Male vs `~1.4 mm` Female
//!   brow overhang over cornea) so default recipes (`Valkor`, `Lyra`) and overridden hero recipes
//!   (`Spearman`, `Borin`, `Artemis`) all pass `G1` with zero forehead V-crater.
//! - **Dimorphic mandible/chin & subcutaneous cheek pad:** scales gonial squareness & lateral chin
//!   armor (`1.0` M -> `0.20` F) and restores subcutaneous buccal/malar fullness on females and
//!   fuller builds so narrow female jaws (`Lyra`) never collapse into cadaverous cheek craters.
//! - **Smooth C2 lower-lip vermilion cushion:** continuous midline-peaked cushion across `x = 0`
//!   with zero vertical cleft (`lo_mid_dip` deleted) while preserving stomion and upper-lip seams.

use specula_corpus::Sex;

use super::fairness_cage::smootherstep;
use super::{add, scale, smoothstep_f64};
use crate::dmath;
use crate::homo::caput::HeadLandmarks;

/// Sex, age, build (ANSUR II weight-at-stature SD), and muscular definition driving facial relief.
#[derive(Clone, Copy, Debug)]
pub(super) struct CraniofacialParams { pub sex: Sex, pub age_years: f64, pub build: f64, pub muscle: f64 }

impl CraniofacialParams {
    pub(super) fn from_corpus(body: &specula_corpus::Body, muscle: f64) -> Self {
        Self { sex: body.sex(), age_years: body.age().clamp(17.0, 65.0), build: body.build().clamp(-2.0, 2.5), muscle: muscle.clamp(0.0, 1.0) }
    }
}

#[inline]
fn sq(x: f64) -> f64 { x * x }

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let (tx, ty) = ((x - cx) / sx.max(1e-6), (y - cy) / sy.max(1e-6));
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

/// Applies sex-, age-, and build-aware craniofacial relief onto `positions`.
#[allow(clippy::too_many_arguments)]
pub(super) fn sculpt_craniofacial_positions(
    positions: &mut [[f64; 3]], nrms: &[[f64; 3]], is_oral: &[bool], on_mid: &[bool],
    lm: &HeadLandmarks, params: &CraniofacialParams, _tri_loops: Option<&[Option<String>]>, _tris: &[[u32; 3]],
) {
    let k = params.muscle.clamp(0.0, 1.0);
    if k <= 1e-4 { return; }
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        pt("head.face.sellion"), pt("head.face.glabella"), pt("head.nose.tip"), pt("head.nose.ala_l"), pt("head.face.subnasale"),
    ) else { return; };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.eye_l.inner"), pt("head.eye_l.outer"), pt("head.eye_l.lower"), pt("head.eye_l.upper"),
    ) else { return; };
    let (Some(cheek), Some(gon), Some(pog), Some(sublab), Some(ul), Some(stom), Some(mc)) = (
        pt("head.cheek_l.apex"), pt("head.jaw.gonion_l"), pt("head.chin.pogonion"),
        pt("head.mouth.sublabiale"), pt("head.mouth.upper_mid"), pt("head.mouth.stomion"), pt("head.mouth.corner_l"),
    ) else { return; };

    let s = lm.face_scale.max(0.5);
    let is_fem = params.sex == Sex::Female;
    let d_male = if is_fem { 0.20 } else { 1.00 };
    let build_t = ((params.build + 1.10) / 2.20).clamp(0.0, 1.0);
    let age_t = smootherstep(26.0, 58.0, params.age_years);
    let k_soft = smootherstep(0.0, 0.16, k);

    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * s, glab[2]]);
    let brow_out = pt("head.brow_l.outer").unwrap_or([eo[0] + 0.006 * s, eu[1] + 0.009 * s, eo[2]]);
    let zygo = pt("head.face.zygion_l").unwrap_or([cheek[0] + 0.022 * s, cheek[1] + 0.004 * s, cheek[2] - 0.024 * s]);
    let trag = pt("head.face.tragion_l").unwrap_or([zygo[0] + 0.004 * s, el[1] - 0.006 * s, gon[2] - 0.004 * s]);
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let pup = pt("head.eye_l.pupil").unwrap_or([eye_c[0], eye_c[1], eye_c[2] + 0.0095 * s]);
    let (eye_rx, eye_ry) = ((0.5 * (eo[0] - ei[0])).max(0.012 * s), (0.5 * (eu[1] - el[1])).max(0.005 * s));

    // Measure live pre-sculpt skin brow projection in `G1`'s exact window (`[pup.y + 13..28 mm]`)
    // against exact corneal apex (`pup.z - eye_seat_back + cornea_dome_bulge(0)` from `caput.rs`).
    let seat_back = (0.00145 * s).min(0.00150);
    let cornea_z = pup[2] - seat_back + 0.00102 * (lm.eye_radius / 0.01235);
    let mut raw_brow_z = brow_pk[2];
    let mut found_brow = false;
    for (vi, &p) in positions.iter().enumerate() {
        if !is_oral[vi] && (p[0].abs() - pup[0]).abs() <= 0.0062 * s
            && p[1] >= pup[1] + 0.013 * s && p[1] <= pup[1] + 0.028 * s && p[2] > pup[2] - 0.015 * s
        {
            raw_brow_z = if found_brow { raw_brow_z.max(p[2]) } else { p[2] };
            found_brow = true;
        }
    }
    let tgt_ov = if is_fem { 0.0016 * s } else { (0.0038 + 0.0003 * age_t) * s };
    let brow_delta = tgt_ov - (raw_brow_z - cornea_z);

    let (y_min, y_max, z_temp_mid, x_pk) = (lm.neck_bottom_y + 0.010 * s, lm.vertex[1], 0.5 * (eo[2] + trag[2]), brow_pk[0].max(0.024 * s));

    for (vi, pos_slot) in positions.iter_mut().enumerate() {
        if is_oral[vi] { continue; }
        let p = *pos_slot;
        if p[1] < y_min || p[1] > y_max || p[2] < gon[2] - 0.025 * s { continue; }
        let (ax, n) = (p[0].abs(), nrms[vi]);
        let front_n = smoothstep_f64(-0.15, 0.35, n[2]);
        let eye_guard = smoothstep_f64(0.90, 1.85, (sq((ax - eye_c[0]) / (eye_rx * 1.12)) + sq((p[1] - eye_c[1]) / (eye_ry * 1.32))).sqrt());
        let mouth_guard = smoothstep_f64(0.85, 1.35, (sq(ax / (mc[0] * 1.06).max(0.016 * s)) + sq((p[1] - stom[1]) / (0.0075 * s))).sqrt());
        let stom_seam_guard = smoothstep_f64(0.0018 * s, 0.0038 * s, (p[1] - stom[1]).abs());

        let (mut d_musc, mut d_soft, mut dz_brow) = (0.0f64, 0.0f64, 0.0f64);

        // 1. Midline-bridged supraorbital/frontal arch (`0.58 + 0.42 * sin^2`), zero `glab_dip`.
        if p[1] >= el[1] - 0.015 * s && p[1] <= glab[1] + 0.088 * s && p[2] > trag[2] - 0.022 * s {
            let above_lid = smoothstep_f64(eu[1] - 0.001 * s, eu[1] + 0.007 * s, p[1]);
            let sin_u = dmath::sin_f64(0.5 * dmath::PI * (ax / x_pk).clamp(0.0, 1.0));
            let sin2 = sin_u * sin_u;
            let lat_w = 1.0 - smootherstep(x_pk * 0.94, (brow_out[0] + 0.020 * s).max(x_pk + 0.014 * s), ax);
            if brow_delta >= 0.0 {
                let y_b = (glab[1] - 0.0005 * s) + (brow_pk[1] + 0.0025 * s - (glab[1] - 0.0005 * s)) * sin2;
                let dy_b = p[1] - y_b;
                let arch = gauss(dy_b, 0.0, if dy_b < 0.0 { 0.0125 * s } else { 0.0220 * s }) * (0.58 + 0.42 * sin2) * lat_w * front_n * above_lid;
                d_soft += (brow_delta * 1.12).min(0.0052 * s) * arch * eye_guard;
            } else {
                // Default un-overridden `brow.ridge = 0.012` (`Valkor`, `Lyra`): smoothly level the
                // excessive lateral supraorbital horn into `G1`'s overhang range while bridging `x = 0`
                // convexly so zero forehead V-crater can exist.
                let yc = pup[1] + 0.020 * s;
                let dy_t = p[1] - yc;
                let tuck_y = gauss(dy_t, 0.0, if dy_t < 0.0 { 0.0145 * s } else { 0.0280 * s });
                let tuck_x = (0.34 + 0.66 * sin2) * lat_w;
                dz_brow += (brow_delta * 0.96).max(-0.0135 * s) * tuck_y * tuck_x * front_n * above_lid * eye_guard;
                let para_bridge = gauss2(ax, p[1], 0.0108 * s, glab[1] + 0.012 * s, 0.0080 * s, 0.026 * s) * front_n * above_lid;
                dz_brow += 0.0016 * s * para_bridge * eye_guard;
            }
            let socket_roof = gauss2(ax, p[1], eye_c[0] * 0.96, eye_c[1] + 0.0105 * s, eye_rx * 1.18, 0.0135 * s)
                * front_n * smoothstep_f64(eu[1] + 0.004 * s, eu[1] + 0.012 * s, p[1]);
            let lat_n = smoothstep_f64(0.25, 0.72, n[0].abs());
            let temp_crest = gauss2(p[2], p[1], eo[2] - 0.004 * s, glab[1] + 0.018 * s, 0.0145 * s, 0.026 * s)
                * smoothstep_f64(eo[0] + 0.002 * s, eo[0] + 0.016 * s, ax) * above_lid;
            let temp_hol = gauss2(p[2], p[1], z_temp_mid, glab[1] + 0.018 * s, 0.0205 * s, 0.028 * s)
                * smoothstep_f64(eo[0] + 0.006 * s, eo[0] + 0.024 * s, ax) * lat_n * above_lid;
            let parietal = gauss2(p[2], p[1], trag[2] + 0.004 * s, glab[1] + 0.020 * s, 0.0185 * s, 0.028 * s) * lat_n * above_lid;
            let t_amp = (0.35 + 0.65 * d_male) * (1.0 - 0.45 * build_t);
            d_musc += (-0.0018 * d_male * socket_roof + 0.0028 * (0.35 + 0.65 * d_male) * temp_crest - 0.0062 * t_amp * temp_hol + 0.0018 * parietal) * s * eye_guard;
        }

        // 2. Soft lower-lid orbicularis transition strictly outside `eye_guard` (`blink` safe).
        if p[1] >= cheek[1] - 0.010 * s && p[1] <= brow_pk[1] + 0.004 * s && p[2] > eo[2] - 0.025 * s {
            let tx_eye = ((ax - ei[0]) / (eo[0] - ei[0]).max(0.015 * s)).clamp(0.0, 1.0);
            let arch_eye = (4.0 * tx_eye * (1.0 - tx_eye)).max(0.0).sqrt();
            let eye_x_env = smoothstep_f64(ei[0] - 0.002 * s, ei[0] + 0.006 * s, ax) * (1.0 - smoothstep_f64(eo[0] - 0.005 * s, eo[0] + 0.008 * s, ax));
            let lo_roll = gauss(p[1], el[1] - (0.0030 + 0.0006 * arch_eye) * s, 0.0085 * s) * eye_x_env * front_n;
            let trough = gauss2(ax, p[1], eye_c[0], el[1] - 0.0086 * s - 0.0022 * s * smoothstep_f64(ei[0], eo[0], ax), eye_rx * 1.24, 0.0108 * s) * front_n;
            d_musc += (0.00024 * lo_roll - 0.00028 * trough) * s * eye_guard;
        }

        // 3. Subcutaneous malar/buccal cheek pad & dimorphic mandible (`1.0` M -> `0.20` F).
        if p[1] >= gon[1] - 0.025 * s && p[1] <= eo[1] + 0.010 * s {
            let malar = gauss2(ax, p[1], cheek[0] + 0.004 * s, cheek[1] + 0.001 * s, 0.023 * s, 0.013 * s);
            let arch = gauss2(ax, p[1], zygo[0], zygo[1], 0.015 * s, 0.012 * s) * smoothstep_f64(gon[2] - 0.005 * s, cheek[2], p[2]);
            let buccal = gauss2(ax, p[1], 0.56 * cheek[0] + 0.44 * gon[0], stom[1] + 0.40 * (cheek[1] - stom[1]), 0.024 * s, 0.020 * s)
                * smoothstep_f64(mc[0] + 0.010 * s, mc[0] + 0.028 * s, ax);
            let buc_amp = if is_fem { 0.00145 + 0.00075 * build_t } else { -0.00115 * (1.0 - build_t) + 0.00055 * build_t };
            let jaw_c = gauss2(ax, p[1], gon[0], gon[1] + 0.010 * s, 0.014 * s, 0.012 * s) * gauss(p[2], gon[2] + 0.014 * s, 0.016 * s);
            let mass = gauss2(ax, p[1], gon[0] - 0.004 * s, gon[1] + 0.024 * s, 0.016 * s, 0.020 * s) * gauss(p[2], gon[2] + 0.024 * s, 0.019 * s);
            let sub_g = gauss2(ax, p[1], gon[0] - 0.008 * s, gon[1] - 0.010 * s, 0.018 * s, 0.012 * s) * gauss(p[2], gon[2] + 0.002 * s, 0.018 * s);
            let age_nl = age_t * gauss2(ax, p[1], ala[0] + 0.008 * s, 0.5 * (sub[1] + mc[1]), 0.011 * s, 0.015 * s) * front_n;
            d_soft += (0.0026 * malar + buc_amp * buccal + 0.0005 * age_nl) * s * eye_guard;
            d_musc += (0.0020 * d_male * arch + 0.0030 * d_male * jaw_c + 0.0025 * (0.20 + 0.80 * d_male) * mass - 0.0030 * d_male * (1.0 - 0.55 * build_t) * sub_g) * s * eye_guard;
        }

        // 4. Broad subtle nasal dorsum & de-stacked alar wing transition strictly above nostril sill.
        if p[1] >= sub[1] - 0.002 * s && p[1] <= sel[1] + 0.006 * s && ax <= ala[0] * 1.55 && p[2] > ala[2] - 0.012 * s {
            let mid_span = smoothstep_f64(tip[1] - 0.003 * s, tip[1] + 0.005 * s, p[1]) * (1.0 - smoothstep_f64(sel[1] - 0.004 * s, sel[1] + 0.003 * s, p[1]));
            let above_sill = smoothstep_f64(sub[1] + 0.0006 * s, sub[1] + 0.0038 * s, p[1]);
            d_musc += (0.00035 * gauss(ax, 0.0, 0.0105 * s) * mid_span * front_n
                + 0.00075 * gauss2(ax, p[1], ala[0] * 0.88, sub[1] + 0.0048 * s, 0.0036 * s, 0.0042 * s) * above_sill
                - 0.00110 * gauss2(ax, p[1], ala[0] * 1.07, sub[1] + 0.0048 * s, 0.0038 * s, 0.0044 * s) * above_sill) * s;
        }

        // 5. Dimorphic chin (`1.0` M -> `0.20` F) & smooth C2 lower-lip cushion (zero vertical cleft!).
        if p[1] >= pog[1] - 0.020 * s && p[1] <= sub[1] + 0.002 * s && p[2] > mc[2] - 0.025 * s {
            let chin_mid = gauss2(ax, p[1], 0.0, pog[1] + 0.001 * s, 0.019 * s, 0.0115 * s) * front_n;
            let chin_pad = gauss2(ax, p[1], 0.012 * s, pog[1] + 0.002 * s, 0.015 * s, 0.0100 * s) * front_n;
            let mento = gauss2(ax, p[1], 0.0, sublab[1], 0.020 * s, 0.0052 * s) * front_n;
            let py = smoothstep_f64(ul[1] + 0.0005 * s, ul[1] + 0.0035 * s, p[1]) * (1.0 - smoothstep_f64(sub[1] - 0.003 * s, sub[1], p[1]));
            let phil_col = gauss(ax, 0.0052 * s, 0.0017 * s) * py * front_n;
            let phil_dip = gauss(ax, 0.0, 0.0022 * s) * py * front_n;
            d_musc += (0.0044 * (0.38 + 0.62 * d_male) * chin_mid + 0.0028 * d_male * chin_pad - 0.0016 * (0.50 + 0.50 * d_male) * mento
                + 0.0015 * phil_col - 0.0016 * phil_dip) * s * mouth_guard;

            let lip_x_env = 1.0 - smoothstep_f64(mc[0] * 0.72, mc[0] * 0.96, ax);
            let bow_t = (ax / (mc[0] * 0.85).max(0.010 * s)).clamp(0.0, 1.0);
            let bow_y = ul[1] - 0.0014 * s * bow_t * bow_t + 0.0009 * s * gauss(ax, 0.0048 * s, 0.0032 * s) - 0.0007 * s * gauss(ax, 0.0, 0.0024 * s);
            let white_roll_up = gauss(p[1], bow_y, 0.0015 * s) * front_n;
            let white_roll_trough = gauss(p[1], bow_y + 0.0024 * s, 0.0015 * s) * front_n;
            let lo_border_y = stom[1] - (stom[1] - sublab[1]).max(0.012 * s) * 0.56 + 0.0018 * s * bow_t * bow_t;
            let white_roll_lo = gauss(p[1], lo_border_y, 0.0017 * s) * front_n;
            let up_bow_peak = gauss2(ax, p[1], 0.0046 * s, 0.5 * (stom[1] + ul[1]) + 0.0010 * s, 0.0054 * s, 0.0026 * s) * front_n;
            let up_tubercle = gauss2(ax, p[1], 0.0, stom[1] + 0.0035 * s, 0.0048 * s, 0.0025 * s) * front_n;
            // Smooth C2 midline-peaked lower-lip cushion across `x = 0` (`lo_mid_dip` DELETED!).
            let lo_pillow = gauss2(ax, p[1], 0.0, stom[1] - 0.0050 * s, (mc[0] * 0.52).max(0.0135 * s), 0.0033 * s) * front_n;
            let lo_amp = (if is_fem { 0.00225 } else { 0.00205 }) * (1.0 - 0.12 * age_t);
            d_musc += (0.0011 * white_roll_up - 0.0004 * white_roll_trough + 0.0009 * white_roll_lo
                + 0.00115 * up_bow_peak + 0.00125 * up_tubercle) * s * lip_x_env * stom_seam_guard;
            d_soft += lo_amp * lo_pillow * s * lip_x_env * stom_seam_guard;
        }

        let disp_n = (d_musc * k + d_soft * k_soft).clamp(-0.0105 * s, 0.0085 * s);
        let disp_z = (dz_brow * k_soft).clamp(-0.0155 * s, 0.0045 * s);
        if disp_n.abs() > 1e-9 || disp_z.abs() > 1e-9 {
            let mut moved = add(p, scale(n, disp_n));
            moved[2] += disp_z;
            if on_mid[vi] { moved[0] = 0.0; }
            *pos_slot = moved;
        }
    }
}

/// Post-sculpt nasal-bridge, volume-preserving forehead/cheek Taubin, and outer-canthus fairing.
pub(super) fn fair_post_sculpt_face(
    positions: &mut [[f64; 3]], tris: &[[u32; 3]], is_oral: &[bool], on_mid: &[bool],
    lm: &HeadLandmarks, k: f64, _tri_loops: Option<&[Option<String>]>,
) {
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(glab), Some(tip), Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.face.glabella"), pt("head.nose.tip"), pt("head.eye_l.inner"),
        pt("head.eye_l.outer"), pt("head.eye_l.lower"), pt("head.eye_l.upper"),
    ) else { return; };
    let s = lm.face_scale.max(0.5);
    let ear_top = pt("head.ear_l.top").unwrap_or([eo[0] + 0.040 * s, glab[1] - 0.010 * s, eo[2] - 0.085 * s]);
    let ear_back = pt("head.ear_l.back").unwrap_or([ear_top[0], el[1], ear_top[2] - 0.030 * s]);
    let ear_rim_x = pt("head.ear_l.rim").map_or(eo[0] + 0.048 * s, |e| e[0]);
    let gon = pt("head.jaw.gonion_l").unwrap_or([eo[0] + 0.012 * s, tip[1] - 0.040 * s, eo[2] - 0.065 * s]);
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let (eye_rx, eye_ry) = ((0.5 * (eo[0] - ei[0])).max(0.012 * s), (0.5 * (eu[1] - el[1])).max(0.005 * s));
    let (y_lo_f, y_hi_f, x_lim_f) = (el[1] - 0.036 * s, (glab[1] + 0.068 * s).min(lm.vertex[1] - 0.010 * s), ear_rim_x + 0.012 * s);
    let k_f = smootherstep(0.0, 0.18, k);

    let nv = positions.len();
    let (mut w_nb, mut w_fh, mut w_face, mut any) = (vec![0.0f64; nv], vec![0.0f64; nv], vec![0.0f64; nv], false);
    let r_sac_g = lm.eye_radius + 0.0022 * s;
    for (vi, &p) in positions.iter().enumerate() {
        if is_oral[vi] { continue; }
        let ax = p[0].abs();
        let tilt_y = (eo[1] - ei[1]) * ((ax - eye_c[0]) / (2.0 * eye_rx)).clamp(-0.6, 0.6);
        let r_fiss = (sq((ax - eye_c[0]) / (eye_rx * 1.06)) + sq((p[1] - (eye_c[1] + tilt_y)) / (eye_ry * 1.14))).sqrt();
        let r_sac_xy = (sq((ax - eye_c[0]) / r_sac_g) + sq((p[1] - eye_c[1]) / r_sac_g)).sqrt();
        let in_sac = (1.0 - smoothstep_f64(0.98, 1.14, r_sac_xy)) * (1.0 - smoothstep_f64(eo[2] - 0.003 * s, eo[2], p[2])) * smoothstep_f64(eye_c[2] - 0.032 * s, eye_c[2] - 0.022 * s, p[2]);
        let fg_nb = (smoothstep_f64(1.02, 1.26, r_fiss) * (1.0 - in_sac)).clamp(0.0, 1.0);
        let fg = (smoothstep_f64(1.12, 1.64, r_fiss) * (1.0 - in_sac)).clamp(0.0, 1.0);
        let d_ei = (sq(ax - ei[0]) + sq(p[1] - ei[1]) + sq(p[2] - ei[2])).sqrt();
        let d_eo = (sq(ax - eo[0]) + sq(p[1] - eo[1]) + sq(p[2] - eo[2])).sqrt();
        let cg_nb = smoothstep_f64(0.0006 * s, 0.0020 * s, d_ei) * smoothstep_f64(0.0008 * s, 0.0022 * s, d_eo);
        let cg = smoothstep_f64(0.0016 * s, 0.0050 * s, d_ei) * smoothstep_f64(0.0018 * s, 0.0044 * s, d_eo);

        let (y_lo_nb, y_hi_nb, x_lim_nb) = (tip[1] - 0.001 * s, glab[1] + 0.014 * s, ei[0] + 0.0090 * s);
        if p[1] >= y_lo_nb && p[1] <= y_hi_nb && p[2] >= ei[2] - 0.014 * s && ax <= x_lim_nb {
            let x_env = 1.0 - smoothstep_f64(ei[0] + 0.0015 * s, x_lim_nb, ax);
            let y_env = smoothstep_f64(y_lo_nb, y_lo_nb + 0.008 * s, p[1]) * (1.0 - smoothstep_f64(y_hi_nb - 0.007 * s, y_hi_nb, p[1]));
            let w = (x_env * y_env * fg_nb * cg_nb * k_f).clamp(0.0, 1.0);
            if w > 1e-4 { w_nb[vi] = w; any = true; }
        }
        let x_lim_fh = (eo[0] * 0.92).max(0.032 * s);
        if p[1] >= glab[1] - 0.005 * s && p[1] <= y_hi_f && p[2] >= ei[2] - 0.006 * s && ax <= x_lim_fh {
            let x_env = 1.0 - smootherstep(x_lim_fh * 0.62, x_lim_fh, ax);
            let y_env = smootherstep(glab[1] - 0.005 * s, glab[1] + 0.008 * s, p[1]) * (1.0 - smootherstep(y_hi_f - 0.018 * s, y_hi_f, p[1]));
            let w = (x_env * y_env * fg * k_f).clamp(0.0, 1.0);
            if w > 1e-4 { w_fh[vi] = w; any = true; }
        }
        let z_ear_fwd = gon[2] + (0.016 + 0.030 * smoothstep_f64(0.054 * s, 0.068 * s, ax)) * s;
        if p[1] >= y_lo_f && p[1] <= y_hi_f && p[2] >= ear_back[2] - 0.020 * s && ax <= x_lim_f {
            let y_e = smootherstep(y_lo_f, y_lo_f + 0.016 * s, p[1]) * (1.0 - smootherstep(y_hi_f - 0.026 * s, y_hi_f, p[1]));
            let z_e = smoothstep_f64(ear_back[2] - 0.020 * s, ear_back[2] + 0.004 * s, p[2]);
            let nose_g = 1.0 - (1.0 - smoothstep_f64(0.014 * s, 0.026 * s, ax)) * (1.0 - smoothstep_f64(tip[1] + 0.004 * s, tip[1] + 0.014 * s, p[1]));
            let wf = (y_e * z_e * nose_g * fg * cg * smoothstep_f64(z_ear_fwd - 0.022 * s, z_ear_fwd, p[2]) * k_f).clamp(0.0, 1.0);
            if wf > 1e-4 { w_face[vi] = wf; any = true; }
        }
    }
    if any {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < nv && b < nv && c < nv && (w_nb[a] + w_nb[b] + w_nb[c] + w_fh[a] + w_fh[b] + w_fh[c] + w_face[a] + w_face[b] + w_face[c] > 0.0) {
                for (u, v) in [(a, b), (b, c), (c, a)] { adj[u].push(v); adj[v].push(u); }
            }
        }
        for nb in &mut adj { if !nb.is_empty() { nb.sort_unstable(); nb.dedup(); } }
        let mut next_p = positions.to_vec();
        for (weights, iters, steps) in [(&w_face, 44usize, [0.42f64, -0.432]), (&w_nb, 28, [0.44, -0.36]), (&w_fh, 24, [0.42, -0.38])] {
            for _ in 0..iters {
                for step in steps {
                    for (vi, dst) in next_p.iter_mut().enumerate() {
                        let w = weights[vi];
                        if w <= 1e-4 || adj[vi].is_empty() { *dst = positions[vi]; continue; }
                        let p = positions[vi];
                        let (mut sum, mut ws) = ([0.0f64; 3], 0.0f64);
                        for &ni in &adj[vi] {
                            let q = positions[ni];
                            let ew = 1.0 / (sq(q[0] - p[0]) + sq(q[1] - p[1]) + sq(q[2] - p[2])).sqrt().max(1e-4);
                            sum = add(sum, scale(q, ew));
                            ws += ew;
                        }
                        let avg = scale(sum, 1.0 / ws.max(1e-12));
                        let mut moved = add(p, scale([avg[0] - p[0], avg[1] - p[1], avg[2] - p[2]], step * w));
                        if on_mid[vi] { moved[0] = 0.0; }
                        *dst = moved;
                    }
                    positions.copy_from_slice(&next_p);
                }
            }
        }
    }

    // Outer-canthus Z + slight lateral-X harmonic fairing (`Y` 100% frozen).
    let eyec_l = pt("head.eye_l.center").unwrap_or([eye_c[0], eye_c[1], eo[2] - 0.0019 * s]);
    let (mut w_oc, mut z_orig, mut back_allow, mut r_min_oc, mut any_oc) =
        (vec![0.0f64; nv], vec![0.0f64; nv], vec![0.0f64; nv], vec![0.0f64; nv], false);
    for (vi, &p) in positions.iter().enumerate() {
        if is_oral[vi] { continue; }
        let ax = p[0].abs();
        let x_env = smoothstep_f64(eo[0] - 0.0024 * s, eo[0] - 0.0012 * s, ax) * (1.0 - smoothstep_f64(eo[0] + 0.0035 * s, eo[0] + 0.0075 * s, ax));
        let y_env = 1.0 - smoothstep_f64(0.0011 * s, 0.0030 * s, (p[1] - eo[1]).abs());
        let z_floor = eo[2] + 0.0001 * s - 0.35 * (ax - eo[0]).max(0.0);
        let w = (x_env * y_env * smoothstep_f64(z_floor - 0.0005 * s, z_floor + 0.0005 * s, p[2]) * k_f).clamp(0.0, 1.0);
        if w > 1e-4 {
            w_oc[vi] = w; z_orig[vi] = p[2];
            back_allow[vi] = 0.00048 * s * smoothstep_f64(eo[0] - 0.0017 * s, eo[0] - 0.0004 * s, ax);
            let r_orig = (sq(ax - eyec_l[0]) + sq(p[1] - eyec_l[1]) + sq(p[2] - eyec_l[2])).sqrt();
            r_min_oc[vi] = (lm.eye_radius + 0.00045 * s).min(r_orig);
            any_oc = true;
        }
    }
    if any_oc {
        let mut adj_oc: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < nv && b < nv && c < nv && (w_oc[a] + w_oc[b] + w_oc[c] > 0.0) {
                for (u, v) in [(a, b), (b, c), (c, a)] { adj_oc[u].push(v); adj_oc[v].push(u); }
            }
        }
        for nb in &mut adj_oc { if !nb.is_empty() { nb.sort_unstable(); nb.dedup(); } }
        let mut next_p = positions.to_vec();
        for _ in 0..64 {
            for (vi, dst) in next_p.iter_mut().enumerate() {
                let (p, w) = (positions[vi], w_oc[vi]);
                if w <= 1e-4 || adj_oc[vi].is_empty() { *dst = p; continue; }
                let (mut xs, mut zs, mut ws) = (0.0f64, 0.0f64, 0.0f64);
                for &ni in &adj_oc[vi] {
                    let q = positions[ni];
                    let ew = 1.0 / (sq(q[0] - p[0]) + sq(q[1] - p[1]) + sq(q[2] - p[2])).sqrt().max(1e-4);
                    xs += q[0] * ew; zs += q[2] * ew; ws += ew;
                }
                let wx = w * smoothstep_f64(eo[0] - 0.0018 * s, eo[0] - 0.0006 * s, p[0].abs());
                let x_new = p[0] + (xs / ws - p[0]) * 0.10 * wx;
                let mut z_new = (p[2] + (zs / ws - p[2]) * 0.40 * w).max(z_orig[vi] - back_allow[vi]);
                let under = r_min_oc[vi] * r_min_oc[vi] - sq(x_new.abs() - eyec_l[0]) - sq(p[1] - eyec_l[1]);
                if under > 0.0 { z_new = z_new.max(eyec_l[2] + under.sqrt()); }
                *dst = [x_new, p[1], z_new];
            }
            positions.copy_from_slice(&next_p);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use specula_corpus::{Body, Sex};
    use crate::dmath;
    use crate::homo::{self, forma::{build_staged, BodyStyleOverrides, HeadLandmarks, Relief}, Homo};

    fn build_hero(sex: Sex, stature: f64, build: f64, age: f64, muscle: f64, brow_ov: Option<f64>) -> crate::homo::forma::BuiltBody {
        let body = Body::with_build(sex, stature, build).unwrap().with_age(age).unwrap();
        let man = Homo::new(&body, &homo::SHAPING);
        let mut style = BodyStyleOverrides { head_detail: true, muscle, ..Default::default() };
        if let Some(br) = brow_ov { style.head_style.face.numbers.insert("brow.ridge".into(), br); }
        let lm = HeadLandmarks::of_overrides(&man, &style.head_style.face).unwrap();
        build_staged(&man, lm, 1, &style, Relief::On).unwrap()
    }

    #[test]
    fn disc_b1_forehead_convexity_dimorphism_cheek_and_smooth_lower_lip() {
        let valkor = build_hero(Sex::Male, 1.95, 0.85, 28.0, 1.00, None);
        let spearman = build_hero(Sex::Male, 1.80, -0.10, 20.0, 0.95, Some(0.009));
        let borin = build_hero(Sex::Male, 1.72, 0.65, 52.0, 0.80, Some(0.0105));
        let artemis = build_hero(Sex::Female, 1.66, -0.25, 26.0, 0.55, Some(0.0072));
        let lyra = build_hero(Sex::Female, 1.54, -0.75, 23.0, 0.25, None);

        for (lbl, b, is_fem) in [("valkor", &valkor, false), ("spearman", &spearman, false), ("borin", &borin, false), ("artemis", &artemis, true), ("lyra", &lyra, true)] {
            let lm = &b.head_landmarks;
            let menton = lm.points["head.face.menton"];
            let s_h = (((lm.vertex[1] - menton[1]) / 0.2315) as f32).max(0.75);
            let s = lm.face_scale as f32;
            let glab = lm.points["head.face.glabella"].map(|v| v as f32);
            let pup = lm.points["head.eye_l.pupil"].map(|v| v as f32);
            let stom = lm.points["head.mouth.stomion"].map(|v| v as f32);

            let cornea_z = b.eyes.positions.iter().filter(|p| p[0] > 0.0).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            let brow_z = b.body.positions.iter().filter(|p| (p[0] - pup[0]).abs() <= 0.006 * s_h && p[1] >= pup[1] + 0.013 * s_h && p[1] <= pup[1] + 0.028 * s_h && p[2] > pup[2] - 0.015 * s_h).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            let ov_mm = (brow_z - cornea_z) * 1000.0;
            let (lo, hi) = if is_fem { (-2.0 * s_h, 5.5 * s_h) } else { (1.8 * s_h, 5.5 * s_h) };
            assert!(ov_mm >= lo && ov_mm <= hi, "{lbl}: brow_overhang={ov_mm:.2} mm outside [{lo:.2}, {hi:.2}]");

            let fh_y = glab[1] + 0.024 * s;
            let z_mid = b.body.positions.iter().filter(|p| p[0].abs() <= 0.0035 * s && (p[1] - fh_y).abs() <= 0.006 * s && p[2] > glab[2] - 0.02 * s).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            let z_lat = b.body.positions.iter().filter(|p| (p[0].abs() - 0.022 * s).abs() <= 0.004 * s && (p[1] - fh_y).abs() <= 0.006 * s && p[2] > glab[2] - 0.02 * s).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            assert!(z_mid >= z_lat + 0.0001 * s, "{lbl}: forehead V-crater! z_mid={z_mid:.5} < z_lat={z_lat:.5}");

            let lo_y = stom[1] - 0.0048 * s;
            let lip_mid = b.body.positions.iter().filter(|p| p[0].abs() <= 0.0018 * s && (p[1] - lo_y).abs() <= 0.0022 * s && p[2] > stom[2] - 0.006 * s).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            let lip_lat = b.body.positions.iter().filter(|p| (p[0].abs() - 0.0065 * s).abs() <= 0.0018 * s && (p[1] - lo_y).abs() <= 0.0022 * s && p[2] > stom[2] - 0.006 * s).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            assert!(lip_mid >= lip_lat - 0.00005 * s, "{lbl}: lower-lip vertical cleft! mid={lip_mid:.5} < lat={lip_lat:.5}");

            let mut edges: BTreeMap<(u32, u32), Vec<[f32; 3]>> = BTreeMap::new();
            for (ti, &t) in b.body.tris.iter().enumerate() {
                if b.body_tri_loops.get(ti).and_then(|x| x.as_deref()) != Some("face.forehead") { continue; }
                let (pa, pb, pc) = (b.body.positions[t[0] as usize], b.body.positions[t[1] as usize], b.body.positions[t[2] as usize]);
                let (ab, ac) = ([pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]], [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]]);
                let n = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if l > 1e-9 {
                    let un = [n[0] / l, n[1] / l, n[2] / l];
                    for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] { edges.entry((u.min(v), u.max(v))).or_default().push(un); }
                }
            }
            let mut angs: Vec<f32> = edges.values().filter(|ns| ns.len() == 2).map(|ns| dmath::acos((ns[0][0] * ns[1][0] + ns[0][1] * ns[1][1] + ns[0][2] * ns[1][2]).clamp(-1.0, 1.0)).to_degrees()).collect();
            angs.sort_by(f32::total_cmp);
            let p95 = angs[(angs.len() * 95 / 100).min(angs.len() - 1)];
            assert!(p95 <= 20.0, "{lbl}: forehead p95 dihedral {p95:.2} > 20 deg");
        }
    }
}
