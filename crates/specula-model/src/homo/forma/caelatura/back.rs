//! Post-subdivision high-resolution posterior & anterior torso anatomy sculpting (`caelatura::back`).
//!
//! Runs directly on the refined ~6 mm torso `Shape` AFTER Catmull-Clark subdivision so sharp
//! skeletal and muscular landmarks are carved crisply without Catmull-Clark smoothing them away:
//! - Posterior: C7 spinous prominence, upper/mid/lower trapezius diamond to T12, diagonal scapular
//!   spine + infraspinatus + teres major, medial scapular border groove, latissimus V-wing, twin
//!   lumbar erector spinae, sacral triangle/dimples, and subgluteal fold.
//! - Anterior & lateral: S-curved clavicle collarbones, suprasternal (jugular) notch, SCM V-cords,
//!   supraclavicular hollow, deltopectoral groove & infraclavicular fossa, sternal cleft & sculpted
//!   pectoral shelf, serratus anterior sweeps, and costal arch.
//!
//! Strictly deterministic `f64`, exact L/R symmetry across `X = 0`, zero motion on head, arms
//! distal to deltoid, hands, or feet.

use super::{add, scale, smoothstep_f64, MorphedSkeleton};
use crate::dmath;

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

/// Applies fine post-subdivision posterior upper/lower back anatomy directly onto `shape`.
pub(in super::super) fn apply_back_detail_shape(
    shape: &mut crate::shape::Shape,
    sk: &MorphedSkeleton,
    muscle: f64,
) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 || shape.positions.is_empty() {
        return;
    }
    let s = (sk.vertex[1] / 1.75).clamp(0.5, 1.8);
    let y_pelv = sk.pelvis[1];
    let y_waist = sk.waist[1];
    let y_chest = sk.chest[1];
    let y_neck = sk.neck[1];
    let y_sh = sk.shoulder[1];
    let half_sh = sk.shoulder[0].max(0.14 * s);

    let nv = shape.positions.len();
    let mut positions: Vec<[f64; 3]> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let mut n_acc = vec![[0.0f64; 3]; nv];
    for &t in &shape.tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        let ab = [
            positions[b][0] - positions[a][0],
            positions[b][1] - positions[a][1],
            positions[b][2] - positions[a][2],
        ];
        let ac = [
            positions[c][0] - positions[a][0],
            positions[c][1] - positions[a][1],
            positions[c][2] - positions[a][2],
        ];
        let fnrm = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            n_acc[idx] = add(n_acc[idx], fnrm);
        }
    }

    let y_lo = y_pelv - 0.14 * s;
    let y_hi = y_neck + 0.02 * s;
    let x_lim = half_sh + 0.05 * s;

    for (vi, pos_slot) in positions.iter_mut().enumerate() {
        let p = *pos_slot;
        let ax = p[0].abs();
        if p[1] < y_lo || p[1] > y_hi || ax > x_lim {
            continue;
        }
        let n_raw = n_acc[vi];
        let nl = (n_raw[0] * n_raw[0] + n_raw[1] * n_raw[1] + n_raw[2] * n_raw[2]).sqrt();
        if nl < 1e-12 {
            continue;
        }
        let n = scale(n_raw, 1.0 / nl);
        // Strictly posterior torso vertices (`-nz` facing backward).
        let back = smoothstep_f64(0.18, 0.58, -n[2]);
        if back <= 1e-4 {
            continue;
        }
        let x_fade = 1.0 - smoothstep_f64(half_sh * 0.88, x_lim, ax);
        let y = p[1];
        let mut d = 0.0f64;

        // 1. C7 vertebra spinous prominence at base of neck (subtle crisp midline landmark).
        let c7 = gauss2(ax, y, 0.0, y_neck - 0.022 * s, 0.011 * s, 0.012 * s);
        d += 0.0028 * s * c7;

        // 2. Organic Trapezius Plane: smooth mid-to-lower trapezius fullness tapering gently to
        //    T12 without any artificial carved border groove around the trapezius perimeter.
        let trap_lo = y_chest - 0.105 * s;
        let trap_hi = y_sh + 0.035 * s;
        if y >= trap_lo - 0.04 * s && y <= trap_hi + 0.04 * s {
            let ty = ((y - trap_lo) / (trap_hi - trap_lo).max(0.08 * s)).clamp(0.0, 1.0);
            let v_hw = (0.022 + 0.074 * ty) * s;
            let inside_v = (1.0 - smoothstep_f64(v_hw - 0.024 * s, v_hw + 0.034 * s, ax))
                * smoothstep_f64(0.010 * s, 0.030 * s, ax)
                * smoothstep_f64(trap_lo - 0.030 * s, trap_lo + 0.045 * s, y)
                * (1.0 - smoothstep_f64(trap_hi - 0.035 * s, trap_hi + 0.030 * s, y));
            d += 0.0036 * s * inside_v;
        }

        // 3. Crisp Diagonal Scapular Spine -> acromion + Infraspinatus cushion + Teres Major
        //    lateral shoulder-blade wedge + localized medial scapular border recess (never
        //    outlining the trapezius perimeter!).
        let sc_t = ((ax - 0.055 * s) / (half_sh * 0.88 - 0.055 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let sc_spine_y = (y_chest + 0.048 * s) + 0.036 * s * sc_t;
        let sc_span = smoothstep_f64(0.048 * s, 0.078 * s, ax) * (1.0 - smoothstep_f64(half_sh * 0.80, half_sh * 0.96, ax));
        let sc_spine = gauss(y, sc_spine_y, 0.013 * s) * sc_span;
        let infraspin = gauss2(ax, y, 0.102 * s, y_chest + 0.018 * s, 0.036 * s, 0.036 * s);
        let teres_maj = gauss2(ax, y, half_sh * 0.78, y_chest - 0.012 * s, 0.030 * s, 0.030 * s);
        let sc_medial_groove = gauss2(ax, y, 0.054 * s, y_chest + 0.024 * s, 0.017 * s, 0.042 * s);
        d += (0.0054 * sc_spine + 0.0050 * infraspin + 0.0056 * teres_maj - 0.0032 * sc_medial_groove) * s;

        // 4. Crisp dorsal spinal furrow (C7-L5), twin lumbar erector spinae ("Christmas tree"
        //    columns), and sacral dimples of Venus (PSIS hollows) framing the sacral triangle.
        let furrow_env = smoothstep_f64(y_pelv + 0.015 * s, y_pelv + 0.060 * s, y)
            * (1.0 - smoothstep_f64(y_neck - 0.045 * s, y_neck - 0.015 * s, y));
        let furrow = gauss(ax, 0.0, 0.011 * s) * furrow_env;
        let erector = gauss(ax, 0.035 * s, 0.015 * s)
            * smoothstep_f64(y_pelv + 0.020 * s, y_pelv + 0.065 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.030 * s, y_chest + 0.025 * s, y));
        // Sacral dimples (PSIS hollows ~38 mm off midline right above iliac crest / glutes).
        let dimple = gauss2(ax, y, 0.038 * s, y_pelv + 0.026 * s, 0.012 * s, 0.012 * s);
        // Subtle lateral latissimus-to-oblique waist hollow (thoracolumbar fascia recess).
        let tlf = gauss2(ax, y, 0.088 * s, y_waist - 0.010 * s, 0.024 * s, 0.034 * s);
        d += (-0.0066 * furrow + 0.0062 * erector - 0.0042 * dimple - 0.0032 * tlf) * s;

        // 5. Crisp post-subdivision subgluteal fold separation below gluteus maximus.
        let subg_y = y_pelv - 0.106 * s + 0.018 * s * smoothstep_f64(0.030 * s, 0.110 * s, ax);
        let subg_span = smoothstep_f64(0.012 * s, 0.032 * s, ax) * (1.0 - smoothstep_f64(0.108 * s, 0.140 * s, ax));
        d -= 0.0036 * s * gauss(y, subg_y, 0.010 * s) * subg_span;

        let disp = (d * back * x_fade * k).clamp(-0.0088 * s, 0.0096 * s);
        if disp.abs() > 1e-8 {
            let mut moved = add(p, scale(n, disp));
            if p[0].abs() < 1e-5 {
                moved[0] = 0.0;
            }
            *pos_slot = moved;
        }
    }

    for (dst, src) in shape.positions.iter_mut().zip(positions) {
        *dst = crate::shape::canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
}

/// Applies fine post-subdivision anterior & lateral torso anatomy directly onto the refined
/// ~6 mm torso `Shape`: S-curved clavicle collarbones, suprasternal (jugular) notch & SCM V-cords,
/// supraclavicular hollow, oblique deltopectoral groove & infraclavicular fossa, sternal cleft &
/// lower pectoral shelf, costal arch, and oblique serratus anterior digitations.
pub(in super::super) fn apply_torso_detail_shape(
    shape: &mut crate::shape::Shape,
    sk: &MorphedSkeleton,
    muscle: f64,
) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 || shape.positions.is_empty() {
        return;
    }
    let s = (sk.vertex[1] / 1.75).clamp(0.5, 1.8);
    let y_pelv = sk.pelvis[1];
    let y_waist = sk.waist[1];
    let y_chest = sk.chest[1];
    let y_neck = sk.neck[1];
    let y_sh = sk.shoulder[1];
    let half_sh = sk.shoulder[0].max(0.14 * s);
    let trunk_h = (y_neck - y_pelv).max(0.35 * s);

    let nv = shape.positions.len();
    let mut positions: Vec<[f64; 3]> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let mut n_acc = vec![[0.0f64; 3]; nv];
    for &t in &shape.tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        let ab = [
            positions[b][0] - positions[a][0],
            positions[b][1] - positions[a][1],
            positions[b][2] - positions[a][2],
        ];
        let ac = [
            positions[c][0] - positions[a][0],
            positions[c][1] - positions[a][1],
            positions[c][2] - positions[a][2],
        ];
        let fnrm = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            n_acc[idx] = add(n_acc[idx], fnrm);
        }
    }

    let y_lo = y_pelv + 0.01 * s;
    let y_hi = y_neck + 0.065 * s;
    let x_lim = half_sh + 0.045 * s;

    for (vi, pos_slot) in positions.iter_mut().enumerate() {
        let p = *pos_slot;
        let ax = p[0].abs();
        let y = p[1];
        if y < y_lo || y > y_hi || ax > x_lim {
            continue;
        }
        let n_raw = n_acc[vi];
        let nl = (n_raw[0] * n_raw[0] + n_raw[1] * n_raw[1] + n_raw[2] * n_raw[2]).sqrt();
        if nl < 1e-12 {
            continue;
        }
        let n = scale(n_raw, 1.0 / nl);
        let front = smoothstep_f64(0.10, 0.52, n[2]);
        let lat_n = smoothstep_f64(0.15, 0.62, n[0].abs()) * smoothstep_f64(-0.18, 0.35, n[2]);
        if front <= 1e-4 && lat_n <= 1e-4 {
            continue;
        }
        let x_fade = 1.0 - smoothstep_f64(half_sh * 0.90, x_lim, ax);
        let mut d = 0.0f64;

        // 1. Crisp clavicle collarbones, suprasternal (jugular) notch, SCM V-cords & supraclavicular hollow.
        let clav_t = ((ax - 0.015 * s) / (half_sh * 0.90 - 0.015 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let clav_y0 = y_neck - 0.040 * trunk_h;
        let clav_y1 = y_sh + 0.022 * s;
        // Subtle natural S-arch along the clavicle shaft rising toward the acromioclavicular joint.
        let clav_y = clav_y0 + (clav_y1 - clav_y0) * (0.20 * clav_t + 0.80 * clav_t * clav_t);
        let clav_span = smoothstep_f64(0.009 * s, 0.024 * s, ax)
            * (1.0 - smoothstep_f64(half_sh * 0.84, half_sh * 0.98, ax));
        if front > 1e-4 {
            let clav_ridge = gauss(y, clav_y, 0.0072 * s) * clav_span;
            let clav_head = gauss2(ax, y, 0.019 * s, clav_y0 + 0.002 * s, 0.0085 * s, 0.0075 * s);
            let jugular = gauss2(ax, y, 0.0, clav_y0 - 0.004 * s, 0.013 * s, 0.011 * s);
            // Crisp triangular supraclavicular hollow directly above the mid-lateral clavicle.
            let supraclav = gauss(y, clav_y + 0.0155 * s, 0.0085 * s)
                * smoothstep_f64(0.032 * s, 0.056 * s, ax)
                * (1.0 - smoothstep_f64(half_sh * 0.72, half_sh * 0.90, ax));
            // Sternocleidomastoid (SCM) medial V-cords rising cleanly from the sternoclavicular heads.
            let scm_t = ((y - clav_y0) / (0.075 * s)).clamp(0.0, 1.0);
            let scm_x = 0.015 * s + 0.036 * s * scm_t;
            let scm_cord = gauss(ax, scm_x, 0.0072 * s)
                * smoothstep_f64(clav_y0 - 0.004 * s, clav_y0 + 0.012 * s, y)
                * (1.0 - smoothstep_f64(y_neck + 0.025 * s, y_neck + 0.060 * s, y));

            // 2. Crisp sternal cleft, lower pectoral shelf shadow & oblique deltopectoral groove.
            let px = (ax / half_sh.max(0.14 * s)).clamp(0.0, 1.35);
            let sternal_arch = 1.0 - smoothstep_f64(0.04, 0.34, px);
            let axilla_sweep = smoothstep_f64(0.42, 0.98, px);
            let pec_lo = y_chest - 0.044 * s
                + 0.026 * s * sternal_arch * sternal_arch
                + 0.064 * s * axilla_sweep;
            let pec_hi = clav_y - 0.012 * s;
            let pec_v = ((y - pec_lo) / (pec_hi - pec_lo).max(0.036 * s)).clamp(0.0, 1.0);

            let sternum_cleft = gauss(ax, 0.0, 0.0105 * s)
                * smoothstep_f64(pec_lo - 0.006 * s, pec_lo + 0.022 * s, y)
                * (1.0 - smoothstep_f64(pec_hi - 0.010 * s, pec_hi + 0.014 * s, y));
            let pec_shelf = gauss(y, pec_lo + 0.012 * s, 0.012 * s)
                * smoothstep_f64(0.16, 0.36, px)
                * (1.0 - smoothstep_f64(0.68, 0.92, px));
            let pec_under = gauss(y, pec_lo - 0.006 * s, 0.0075 * s)
                * smoothstep_f64(0.18, 0.36, px)
                * (1.0 - smoothstep_f64(0.64, 0.84, px));
            // Oblique deltopectoral groove + infraclavicular (Mohrenheim) triangle beneath lateral clavicle.
            let dp_x = half_sh * (0.74 + 0.16 * pec_v);
            let dp_groove = gauss(ax, dp_x, 0.0095 * s)
                * smoothstep_f64(pec_lo + 0.004 * s, pec_lo + 0.032 * s, y)
                * (1.0 - smoothstep_f64(clav_y - 0.008 * s, clav_y + 0.012 * s, y));
            let infraclav = gauss2(ax, y, half_sh * 0.68, clav_y - 0.015 * s, 0.018 * s, 0.009 * s);

            // 3. Crisp costal arch & linea alba / semilunaris definition on upper abdomen.
            let ab_lo = y_pelv + 0.025 * s;
            let ab_hi = pec_lo - 0.014 * s;
            let arch_y = ab_hi - 0.036 * s * smoothstep_f64(0.018 * s, 0.115 * s, ax);
            let costal_arch = gauss(y, arch_y, 0.0085 * s)
                * smoothstep_f64(0.016 * s, 0.044 * s, ax)
                * (1.0 - smoothstep_f64(0.105 * s, 0.138 * s, ax));
            let linea_alba = gauss(ax, 0.0, 0.0072 * s)
                * smoothstep_f64(ab_lo, ab_lo + 0.035 * s, y)
                * (1.0 - smoothstep_f64(ab_hi - 0.012 * s, ab_hi + 0.010 * s, y));

            d += (0.0034 * clav_ridge
                + 0.0020 * clav_head
                - 0.0044 * jugular
                - 0.0034 * supraclav
                + 0.0022 * scm_cord
                - 0.0032 * sternum_cleft
                + 0.0024 * pec_shelf
                - 0.0024 * pec_under
                - 0.0029 * dp_groove
                - 0.0024 * infraclav
                - 0.0024 * costal_arch
                - 0.0018 * linea_alba)
                * s
                * front;
        }

        // 4. Crisp oblique serratus anterior digitations interlocking with external oblique on lateral ribcage.
        if lat_n > 1e-4 && y >= y_waist + 0.01 * s && y <= y_chest + 0.02 * s {
            let ser_x = smoothstep_f64(0.095 * s, 0.125 * s, ax)
                * (1.0 - smoothstep_f64(half_sh * 0.86, half_sh * 1.02, ax));
            let slope = 0.24 * (ax - 0.115 * s);
            let s1 = gauss(y - slope, y_chest - 0.044 * s, 0.0072 * s);
            let s2 = gauss(y - slope, y_chest - 0.072 * s, 0.0072 * s);
            let s3 = gauss(y - slope, y_chest - 0.100 * s, 0.0074 * s);
            let s_val = gauss(y - slope, y_chest - 0.058 * s, 0.0055 * s)
                + gauss(y - slope, y_chest - 0.086 * s, 0.0055 * s);
            d += (0.0028 * (s1 + s2 + 0.85 * s3) - 0.0016 * s_val) * s * ser_x * lat_n;
        }

        let disp = (d * x_fade * k).clamp(-0.0068 * s, 0.0068 * s);
        if disp.abs() > 1e-8 {
            let mut moved = add(p, scale(n, disp));
            if p[0].abs() < 1e-5 {
                moved[0] = 0.0;
            }
            *pos_slot = moved;
        }
    }

    for (dst, src) in shape.positions.iter_mut().zip(positions) {
        *dst = crate::shape::canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
}
