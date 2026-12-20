//! Post-subdivision high-resolution posterior torso anatomy sculpting (`caelatura::back`).
//!
//! Runs directly on the refined ~15 mm torso `Shape` AFTER Catmull-Clark subdivision so sharp
//! back anatomical landmarks (C7 spinous prominence, upper/mid/lower trapezius diamond to T12,
//! diagonal scapular spine + infraspinatus + teres major, medial scapular border groove,
//! latissimus V-wing, twin lumbar erector spinae, sacral triangle/dimples, and subgluteal fold)
//! are carved crisply without Catmull-Clark smoothing them away.
//!
//! Strictly deterministic `f64`, exact L/R symmetry across `X = 0`, zero motion on anterior
//! torso, head, arms, hands, or feet.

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

        // 2. Full Trapezius Diamond: mid-trapezius belly between scapulae + crisp lower-trapezius
        //    V-apex descending smoothly to T12 (`y_chest - 0.095 * s`) with flanking fascial border.
        let trap_lo = y_chest - 0.105 * s;
        let trap_hi = y_sh + 0.025 * s;
        if y >= trap_lo - 0.03 * s && y <= trap_hi + 0.02 * s {
            let ty = ((y - trap_lo) / (trap_hi - trap_lo).max(0.08 * s)).clamp(0.0, 1.0);
            // Diamond half-width narrows cleanly to a V point at T12 (`0.016 m -> 0.088 m`).
            let v_hw = (0.016 + 0.072 * ty) * s;
            let inside_v = (1.0 - smoothstep_f64(v_hw - 0.014 * s, v_hw + 0.014 * s, ax))
                * smoothstep_f64(0.009 * s, 0.026 * s, ax)
                * smoothstep_f64(trap_lo - 0.015 * s, trap_lo + 0.030 * s, y)
                * (1.0 - smoothstep_f64(trap_hi - 0.020 * s, trap_hi + 0.015 * s, y));
            let v_border = gauss(ax, v_hw + 0.008 * s, 0.011 * s)
                * smoothstep_f64(trap_lo, trap_lo + 0.03 * s, y)
                * (1.0 - smoothstep_f64(y_chest + 0.03 * s, trap_hi, y));
            d += (0.0044 * inside_v - 0.0028 * v_border) * s;
        }

        // 3. Diagonal Scapular Spine ridge -> acromion + Infraspinatus cushion + Teres Major
        //    lateral shoulder-blade wedge + crisp medial scapular border groove.
        let sc_t = ((ax - 0.055 * s) / (half_sh * 0.88 - 0.055 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let sc_spine_y = (y_chest + 0.048 * s) + 0.036 * s * sc_t;
        let sc_span = smoothstep_f64(0.048 * s, 0.072 * s, ax) * (1.0 - smoothstep_f64(half_sh * 0.82, half_sh * 0.96, ax));
        let sc_spine = gauss(y, sc_spine_y, 0.012 * s) * sc_span;
        let infraspin = gauss2(ax, y, 0.102 * s, y_chest + 0.018 * s, 0.032 * s, 0.034 * s);
        let teres_maj = gauss2(ax, y, half_sh * 0.78, y_chest - 0.012 * s, 0.028 * s, 0.028 * s);
        let sc_medial_groove = gauss2(ax, y, 0.052 * s, y_chest + 0.024 * s, 0.012 * s, 0.044 * s);
        d += (0.0042 * sc_spine + 0.0048 * infraspin + 0.0052 * teres_maj - 0.0034 * sc_medial_groove) * s;

        // 4. Crisp dorsal spinal furrow (C7-L5), twin lumbar erector spinae ("Christmas tree"
        //    columns), and sacral dimples of Venus (PSIS hollows) framing the sacral triangle.
        let furrow_env = smoothstep_f64(y_pelv + 0.015 * s, y_pelv + 0.060 * s, y)
            * (1.0 - smoothstep_f64(y_neck - 0.045 * s, y_neck - 0.015 * s, y));
        let furrow = gauss(ax, 0.0, 0.013 * s) * furrow_env;
        let erector = gauss(ax, 0.036 * s, 0.017 * s)
            * smoothstep_f64(y_pelv + 0.020 * s, y_pelv + 0.065 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.030 * s, y_chest + 0.025 * s, y));
        // Sacral dimples (PSIS hollows ~38 mm off midline right above iliac crest / glutes).
        let dimple = gauss2(ax, y, 0.038 * s, y_pelv + 0.026 * s, 0.013 * s, 0.013 * s);
        // Subtle lateral latissimus-to-oblique waist hollow (thoracolumbar fascia recess).
        let tlf = gauss2(ax, y, 0.088 * s, y_waist - 0.010 * s, 0.026 * s, 0.036 * s);
        d += (-0.0052 * furrow + 0.0048 * erector - 0.0038 * dimple - 0.0028 * tlf) * s;

        // 5. Crisp post-subdivision subgluteal fold separation below gluteus maximus.
        let subg_y = y_pelv - 0.106 * s + 0.018 * s * smoothstep_f64(0.030 * s, 0.110 * s, ax);
        let subg_span = smoothstep_f64(0.012 * s, 0.032 * s, ax) * (1.0 - smoothstep_f64(0.108 * s, 0.140 * s, ax));
        d -= 0.0036 * s * gauss(y, subg_y, 0.010 * s) * subg_span;

        let disp = (d * back * x_fade * k).clamp(-0.0075 * s, 0.0085 * s);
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
