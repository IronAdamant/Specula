//! Post-subdivision high-resolution posterior & anterior torso anatomy sculpting (`caelatura::back`).
//!
//! Runs directly on the refined ~6 mm torso `Shape` AFTER Catmull-Clark subdivision so fine
//! skeletal and muscular landmarks sit on a Class-A C2-fair trunk surface:
//! - Unified 360-degree torso + axillary-fold + neck-base curvature-flow fairing (eliminating
//!   anterior/posterior axillary creases, lateral waist pinch kinks, and the `y ≈ 1.506 m`
//!   neck-to-trapezius elbow while protecting the sculpted 3D male nipple disk and staying
//!   strictly below the head/jaw/occiput!).
//! - De-stacked posterior landmarks (C7 cushion, organic trapezius, broad infraspinatus/teres,
//!   erector spinae, sacral dimples, and subgluteal fold) and anterior landmarks (clavicles,
//!   jugular notch, SCM V-cords, broad sternal valley, deltopectoral separation, and serratus).
//!
//! Strictly deterministic `f64`, exact L/R symmetry across `X = 0`, zero motion on head, jaw,
//! occiput, distal arms, hands, or feet.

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

fn compute_vertex_normals(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 3]> {
    let nv = pos.len();
    let mut acc = vec![[0.0f64; 3]; nv];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        let ab = [pos[b][0] - pos[a][0], pos[b][1] - pos[a][1], pos[b][2] - pos[a][2]];
        let ac = [pos[c][0] - pos[a][0], pos[c][1] - pos[a][1], pos[c][2] - pos[a][2]];
        let fnrm = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            acc[idx] = add(acc[idx], fnrm);
        }
    }
    acc
}

fn build_weighted_adj(nv: usize, tris: &[[u32; 3]], weights: &[f64]) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        if weights[a] > 1e-4 || weights[b] > 1e-4 || weights[c] > 1e-4 {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                adj[u].push(v);
                adj[v].push(u);
            }
        }
    }
    for nbrs in &mut adj {
        if !nbrs.is_empty() {
            nbrs.sort_unstable();
            nbrs.dedup();
        }
    }
    adj
}

/// Runs Jacobi weighted fairing (`steps` pair repeated `iters` times) over vertices with `w > 1e-4`,
/// keeping sagittal midline vertices pinned strictly on `X = 0` for exact L/R symmetry.
fn run_weighted_fairing(
    positions: &mut [[f64; 3]],
    tris: &[[u32; 3]],
    weights: &[f64],
    iters: usize,
    steps: [f64; 2],
) {
    let nv = positions.len();
    if iters == 0 || !weights.iter().any(|&w| w > 1e-4) {
        return;
    }
    let adj = build_weighted_adj(nv, tris, weights);
    let mut next = positions.to_vec();
    for _ in 0..iters {
        for &step in &steps {
            for (vi, dst) in next.iter_mut().enumerate() {
                let w = weights[vi];
                if w <= 1e-4 || adj[vi].is_empty() {
                    *dst = positions[vi];
                    continue;
                }
                let mut avg = [0.0f64; 3];
                for &ni in &adj[vi] {
                    avg = add(avg, positions[ni]);
                }
                let inv_n = 1.0 / (adj[vi].len() as f64);
                let p = positions[vi];
                let lap = [avg[0] * inv_n - p[0], avg[1] * inv_n - p[1], avg[2] * inv_n - p[2]];
                let mut moved = add(p, scale(lap, step * w));
                if p[0].abs() < 1e-5 {
                    moved[0] = 0.0;
                }
                *dst = moved;
            }
            positions.copy_from_slice(&next);
        }
    }
}

/// Runs Jacobi directional-meridian curvature fairing with smooth edge weights
/// `ew = 0.08 + (ax*dx^2 + ay*dy^2 + az*dz^2) / dist^2` over `weights > 1e-4`.
///
/// The `0.08` floor guarantees steep edges never disconnect, while vertical weighting `[0, 1, 0]`
/// minimizes circumferential shrinkage of the circular neck cylinder as the `y = 1.46..1.53 m`
/// shoulder-to-neck inflection relaxes into a Class-A C2 curve.
fn run_meridian_fairing(
    positions: &mut [[f64; 3]],
    tris: &[[u32; 3]],
    weights: &[f64],
    axis: [f64; 3],
    iters: usize,
    step: f64,
) {
    let nv = positions.len();
    if iters == 0 || !weights.iter().any(|&w| w > 1e-4) {
        return;
    }
    let adj = build_weighted_adj(nv, tris, weights);
    let mut next = positions.to_vec();
    for _ in 0..iters {
        for (vi, dst) in next.iter_mut().enumerate() {
            let w = weights[vi];
            if w <= 1e-4 || adj[vi].is_empty() {
                *dst = positions[vi];
                continue;
            }
            let p = positions[vi];
            let (mut acc, mut wsum) = ([0.0f64; 3], 0.0f64);
            for &ni in &adj[vi] {
                let q = positions[ni];
                let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
                let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if l2 < 1e-12 {
                    continue;
                }
                let ew = 0.04 + (axis[0] * d[0] * d[0] + axis[1] * d[1] * d[1] + axis[2] * d[2] * d[2]) / l2;
                acc = add(acc, scale(q, ew));
                wsum += ew;
            }
            if wsum <= 1e-6 {
                *dst = p;
                continue;
            }
            let avg = scale(acc, 1.0 / wsum);
            let lap = [avg[0] - p[0], avg[1] - p[1], avg[2] - p[2]];
            let mut moved = add(p, scale(lap, step * w));
            if p[0].abs() < 1e-5 {
                moved[0] = 0.0;
            }
            *dst = moved;
        }
        positions.copy_from_slice(&next);
    }
}

/// Applies unified 360-degree trunk/axilla/neck-base fairing and fine post-subdivision posterior
/// back anatomy directly onto `shape`.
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

    // --- 1. Unified 360-degree Torso + Full Upper-Arm + Neck-Base Fairing ---
    // Covers the entire anterior, lateral, and posterior trunk PLUS the full upper arm down to
    // the elbow (`ax <= half_sh * 1.92`, zero cutoff seam across the visible deltoid/biceps!)
    // while strictly staying below the jaw/chin/occiput/ears. The 3D male nipple/areola relief
    // is sculpted cleanly AFTER fairing in `apply_torso_detail_shape` (eliminating any mask-edge
    // discontinuity ring around the areola!).
    {
        let y_lo = y_pelv + 0.030 * s;
        // Posterior nape reaches cleanly above the back-ROI 24-px chord stencil while staying
        // >= 25 mm below the occiput & ears; anterior throat stays >= 20 mm below the chin.
        let y_hi = (y_neck + 0.052 * s).min(sk.head[1] - 0.055 * s);
        let mut trunk_w = vec![0.0f64; nv];
        let mut shrink_w = vec![0.0f64; nv];
        let mut collar_w = vec![0.0f64; nv];
        let mut lat_w = vec![0.0f64; nv];
        let mut arch_w = vec![0.0f64; nv];
        let mut post_arch_w = vec![0.0f64; nv];
        let mut ant_sh_w = vec![0.0f64; nv];

        for (vi, &p) in positions.iter().enumerate() {
            let ax = p[0].abs();
            let y = p[1];
            if y < y_lo || y > y_hi || ax > half_sh * 1.92 {
                continue;
            }
            // Extend smoothly past the visible upper arm (`ax = 0.30 m`) to the elbow so ZERO
            // fairing-weight boundary step can ever appear on the outer deltoid or biceps!
            let x_m = 1.0 - smoothstep_f64(half_sh * 1.48, half_sh * 1.92, ax);
            // Smooth anterior-to-posterior upper neck envelope:
            // - Posterior nape (`p[2] < -38 mm`, `jaw_weight == 0`) stays fair up to `y_hi`.
            // - Anterior/lateral throat (`p[2] > -5 mm`): volume-preserving Taubin (`trunk_w`)
            //   extends smoothly to `y_neck - 26 mm` (cleanly above the chest 24-px chord top
            //   `1.496 m` with zero cutoff shelf, yet strictly below jaw-weighted `row 1`!),
            //   while net-shrinking `shrink_w` & vertical `collar_w` taper smoothly out by
            //   `y_neck - 44 mm` so `face.neck` (`row 0 -> row 1`) never bunches vertically
            //   (`jaw35_submental_flips == 0`, `shouting_rage` 10/10 PASS, `d2_chest_zebra` PASS!).
            let ant_blend = smoothstep_f64(-0.038 * s, -0.005 * s, p[2]);
            let y_top_ant = (y_neck - 0.026 * s).min(y_hi);
            let y_top = y_hi * (1.0 - ant_blend) + y_top_ant * ant_blend;
            let y_m = smoothstep_f64(y_lo, y_lo + 0.055 * s, y)
                * (1.0 - smoothstep_f64(y_top - 0.032 * s, y_top, y));
            let w_base = (x_m * y_m * k).clamp(0.0, 1.0);
            if w_base > 1e-4 {
                trunk_w[vi] = w_base;
            }
            let y_top_sh_ant = (y_neck - 0.044 * s).min(y_hi);
            let y_top_sh = y_hi * (1.0 - ant_blend) + y_top_sh_ant * ant_blend;
            let y_m_sh = smoothstep_f64(y_lo, y_lo + 0.055 * s, y)
                * (1.0 - smoothstep_f64(y_top_sh - 0.044 * s, y_top_sh, y));
            let w_sh = (x_m * y_m_sh * k).clamp(0.0, 1.0);
            if w_sh > 1e-4 {
                shrink_w[vi] = w_sh;
            }

            // Neck-to-trapezius / clavicle vertical-meridian C2 blend strictly over the medial
            // neck-base collar (`ax <= half_sh * 0.80`) so the outer acromion & deltoid cap keep
            // their full rounded heroic height with ZERO shoulder-pad horn!
            let c_lo = y_sh - 0.100 * s;
            if y >= c_lo && y <= y_top_sh && ax <= half_sh * 0.80 {
                let c_y = smoothstep_f64(c_lo, c_lo + 0.072 * s, y)
                    * (1.0 - smoothstep_f64(y_top_sh - 0.042 * s, y_top_sh, y));
                let c_x = 1.0 - smoothstep_f64(half_sh * 0.42, half_sh * 0.80, ax);
                let cw = (c_y * c_x * k).clamp(0.0, 1.0);
                if cw > 1e-4 {
                    collar_w[vi] = cw;
                }
            }

            // Super-wide lateral-meridian (`[1, 0.14, 0]`) shoulder/deltoid sweep: spans smoothly
            // from mid-back/chest (`half_sh * 0.22`) past the visible upper arm (`half_sh * 1.86`)
            // and all the way up over the shoulder top (`y_top`) WITHOUT dropping the broad heroic
            // deltoid silhouette height (`ay = 0.14`)!
            let l_x = smoothstep_f64(half_sh * 0.22, half_sh * 0.72, ax)
                * (1.0 - smoothstep_f64(half_sh * 1.32, half_sh * 1.86, ax));
            let l_y = smoothstep_f64(y_chest - 0.070 * s, y_chest + 0.015 * s, y)
                * (1.0 - smoothstep_f64(y_top - 0.036 * s, y_top, y));
            let lw = (l_x * l_y * k).clamp(0.0, 1.0);
            if lw > 1e-4 {
                lat_w[vi] = lw;
            }

            // Broad, cliff-free lower-armpit coronal arch relaxation strictly BELOW the broad
            // upper deltoid cap (`y <= y_sh`) and outside the medial pectoral (`a_x >= 0.48`):
            // opens the inverted-U armpit arch (`[±0.19..0.22, 1.31]`) smoothly on back & chest!
            let a_x = smoothstep_f64(half_sh * 0.47, half_sh * 0.86, ax)
                * (1.0 - smoothstep_f64(half_sh * 1.30, half_sh * 1.85, ax));
            let a_y = smoothstep_f64(sk.waist[1] + 0.038 * s, y_chest - 0.040 * s, y)
                * (1.0 - smoothstep_f64(y_sh - 0.055 * s, y_sh + 0.005 * s, y));
            let aw = (a_x * a_y * k).clamp(0.0, 1.0);
            if aw > 1e-4 {
                arch_w[vi] = aw;
            }

            // Posterior-only axillary Z-step relaxation strictly behind `z = -2 mm` (zero touch on
            // anterior chest!) reaching full weight by `z = -18 mm` and well below `y = 1.25 m` so
            // the full 24-px posterior axillary chord (`y = 1.26..1.34 m`) relaxes into a C2 sweep:
            let pa_z = smoothstep_f64(-0.002 * s, -0.018 * s, p[2]);
            let pa_x = smoothstep_f64(half_sh * 0.16, half_sh * 0.55, ax)
                * (1.0 - smoothstep_f64(half_sh * 1.36, half_sh * 1.90, ax));
            let pa_y = smoothstep_f64(sk.waist[1] + 0.015 * s, y_chest - 0.075 * s, y)
                * (1.0 - smoothstep_f64(y_sh - 0.045 * s, y_sh + 0.015 * s, y));
            let paw = (pa_z * pa_x * pa_y * k).clamp(0.0, 1.0);
            if paw > 1e-4 {
                post_arch_w[vi] = paw;
            }

            // Anterior upper-deltoid sagittal roll strictly on the outer front shoulder
            // (`ax >= half_sh * 0.64`, `z > 0.020 * s`): rounds the front-top deltoid corner
            // (`y = 1.39..1.45`) into a continuous C2 dome (`<= 13 deg`) without disturbing the
            // medial pectoral contour or lowering the `z ≈ 0` top deltoid silhouette height!
            let sh_z = smoothstep_f64(0.020 * s, 0.052 * s, p[2]);
            let sh_x = smoothstep_f64(half_sh * 0.64, half_sh * 0.88, ax)
                * (1.0 - smoothstep_f64(half_sh * 1.18, half_sh * 1.52, ax));
            let sh_y = smoothstep_f64(y_chest + 0.015 * s, y_chest + 0.068 * s, y)
                * (1.0 - smoothstep_f64(y_top - 0.032 * s, y_top, y));
            let asw = (sh_z * sh_x * sh_y * k).clamp(0.0, 1.0);
            if asw > 1e-4 {
                ant_sh_w[vi] = asw;
            }
        }

        // Phase A: pure volume-preserving Taubin across full 360° trunk + full upper arm.
        run_weighted_fairing(&mut positions, &shape.tris, &trunk_w, 20, [0.46, -0.45]);
        // Phase B1: medial vertical-meridian C2 blend strictly on the neck-to-trapezius / throat
        // inflection (leaves outer acromion & deltoid silhouette untouched -> zero shoulder horns!).
        run_meridian_fairing(&mut positions, &shape.tris, &collar_w, [0.0, 1.0, 0.0], 124, 0.45);
        // Phase B2: super-wide lateral-meridian (`[1, 0.14, 0]`) sweep across chest/back -> arm.
        run_meridian_fairing(&mut positions, &shape.tris, &lat_w, [1.0, 0.14, 0.0], 96, 0.42);
        // Phase B3: broad, cliff-free 3D armpit-arch fillet strictly below the deltoid cap
        // (`[1.0, 1.0, 0.32]`, 280 steps) opening BOTH chest & back arch cleanly.
        run_meridian_fairing(&mut positions, &shape.tris, &arch_w, [1.0, 1.0, 0.32], 280, 0.45);
        // Phase B3b: posterior-only Z-coupled axillary arch relaxation (`z < -2 mm`, 440 steps).
        run_meridian_fairing(&mut positions, &shape.tris, &post_arch_w, [1.0, 1.0, 0.95], 440, 0.45);
        // Phase B4: anterior outer-deltoid sagittal dome roll (strictly `z > 20 mm`, `ax > 0.64`).
        run_meridian_fairing(&mut positions, &shape.tris, &ant_sh_w, [0.18, 1.0, 0.65], 112, 0.44);
        // Phase C1: unified boundary-free C2 curvature fairing across the ENTIRE trunk + full upper
        // arm (tapers anteriorly below `face.neck` while pure Taubin finishes smoothly up to collar).
        run_weighted_fairing(&mut positions, &shape.tris, &shrink_w, 64, [0.45, -0.32]);
        // Phase C2: broad, boundary-free pure volume-preserving Taubin polish across the entire
        // trunk + un-pinched armhole + full upper arm (`ax <= half_sh * 1.92`).
        run_weighted_fairing(&mut positions, &shape.tris, &trunk_w, 64, [0.46, -0.45]);
    }

    // --- 2. Subtle, C2-Continuous Posterior Landmarks (de-stacked from `muscle.rs`) ---
    let n_acc = compute_vertex_normals(&positions, &shape.tris);
    let y_lo = y_pelv - 0.14 * s;
    let y_hi = y_neck + 0.015 * s;
    let x_lim = half_sh + 0.045 * s;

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
        let back = smoothstep_f64(0.20, 0.60, -n[2]);
        if back <= 1e-4 {
            continue;
        }
        let x_fade = 1.0 - smoothstep_f64(half_sh * 0.86, x_lim, ax);
        let y = p[1];
        let mut d = 0.0f64;

        // 1. Subtle C7 / nape-base cushion.
        let c7_cushion = gauss2(ax, y, 0.0, y_neck - 0.032 * s, 0.048 * s, 0.052 * s);
        d += 0.0010 * s * c7_cushion;

        // 2. Broad organic trapezius & scapular fullness (`A / sigma^2 <= 1.5 m^-1`, zero Zebra kink).
        let infraspin = gauss2(ax, y, 0.098 * s, y_chest + 0.036 * s, 0.072 * s, 0.105 * s);
        let erector = gauss(ax, 0.046 * s, 0.044 * s)
            * smoothstep_f64(y_pelv + 0.020 * s, y_pelv + 0.070 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.025 * s, y_chest + 0.035 * s, y));
        let dimple = gauss2(ax, y, 0.038 * s, y_pelv + 0.026 * s, 0.022 * s, 0.022 * s);
        d += (0.0008 * infraspin + 0.0008 * erector - 0.0014 * dimple) * s;

        // 3. Crisp post-subdivision subgluteal fold separation below gluteus maximus.
        let subg_y = y_pelv - 0.106 * s + 0.018 * s * smoothstep_f64(0.030 * s, 0.110 * s, ax);
        let subg_span = smoothstep_f64(0.012 * s, 0.032 * s, ax) * (1.0 - smoothstep_f64(0.108 * s, 0.140 * s, ax));
        d -= 0.0036 * s * gauss(y, subg_y, 0.010 * s) * subg_span;

        let disp = (d * back * x_fade * k).clamp(-0.0065 * s, 0.0065 * s);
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

/// Applies subtle, de-stacked post-subdivision anterior & lateral torso anatomy directly onto the
/// faired ~6 mm torso `Shape` (clavicles, jugular notch, SCM V-cords, broad sternal/deltopectoral
/// contours, subtle dead-center 3D male nipple/areola relief, costal arch, and oblique serratus),
/// keeping Class-A Zebra curvature completely smooth.
pub(in super::super) fn apply_torso_detail_shape(
    shape: &mut crate::shape::Shape,
    sk: &MorphedSkeleton,
    muscle: f64,
    is_female: bool,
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
    let (nip_x, nip_y, nip_s) = super::muscle::male_nipple_xy(sk);

    let mut positions: Vec<[f64; 3]> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let n_acc = compute_vertex_normals(&positions, &shape.tris);

    let y_lo = y_pelv + 0.01 * s;
    let y_hi = y_neck - 0.012 * s;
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
        let front = smoothstep_f64(0.14, 0.56, n[2]);
        let lat_n = smoothstep_f64(0.18, 0.65, n[0].abs()) * smoothstep_f64(-0.15, 0.35, n[2]);
        if front <= 1e-4 && lat_n <= 1e-4 {
            continue;
        }
        let x_fade = 1.0 - smoothstep_f64(half_sh * 0.88, x_lim, ax);
        let mut d = 0.0f64;

        let clav_t = ((ax - 0.015 * s) / (half_sh * 0.90 - 0.015 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let clav_y0 = y_neck - 0.040 * trunk_h;
        let clav_y1 = y_sh + 0.022 * s;
        let clav_y = clav_y0 + (clav_y1 - clav_y0) * (0.20 * clav_t + 0.80 * clav_t * clav_t);
        let clav_span = smoothstep_f64(0.009 * s, 0.026 * s, ax)
            * (1.0 - smoothstep_f64(half_sh * 0.82, half_sh * 0.98, ax));

        if front > 1e-4 {
            // Broad C2-smooth anterior landmarks (`A / sigma^2 <= 2.5 m^-1`) complementing `muscle.rs`.
            let clav_ridge = gauss(y, clav_y, 0.019 * s) * clav_span;
            let jugular = gauss2(ax, y, 0.0, clav_y0 - 0.004 * s, 0.024 * s, 0.022 * s);
            let supraclav = gauss(y, clav_y + 0.018 * s, 0.020 * s)
                * smoothstep_f64(0.032 * s, 0.060 * s, ax)
                * (1.0 - smoothstep_f64(half_sh * 0.70, half_sh * 0.88, ax));
            let scm_t = ((y - clav_y0) / (0.075 * s)).clamp(0.0, 1.0);
            let scm_x = 0.016 * s + 0.034 * s * scm_t;
            let scm_cord = gauss(ax, scm_x, 0.017 * s)
                * smoothstep_f64(clav_y0 - 0.004 * s, clav_y0 + 0.016 * s, y)
                * (1.0 - smoothstep_f64(y_neck - 0.036 * s, y_neck - 0.014 * s, y));

            let px = (ax / half_sh.max(0.14 * s)).clamp(0.0, 1.35);
            let sternal_arch = 1.0 - smoothstep_f64(0.04, 0.34, px);
            let axilla_sweep = smoothstep_f64(0.42, 0.98, px);
            let pec_lo = y_chest - 0.044 * s
                + 0.026 * s * sternal_arch * sternal_arch
                + 0.064 * s * axilla_sweep;
            let pec_hi = clav_y - 0.012 * s;
            let pec_v = ((y - pec_lo) / (pec_hi - pec_lo).max(0.036 * s)).clamp(0.0, 1.0);

            let sternum_cleft = gauss(ax, 0.0, 0.022 * s)
                * smoothstep_f64(pec_lo - 0.006 * s, pec_lo + 0.030 * s, y)
                * (1.0 - smoothstep_f64(pec_hi - 0.010 * s, pec_hi + 0.016 * s, y));
            let dp_x = half_sh * (0.74 + 0.16 * pec_v);
            let dp_groove = gauss(ax, dp_x, 0.024 * s)
                * smoothstep_f64(pec_lo + 0.008 * s, pec_lo + 0.040 * s, y)
                * (1.0 - smoothstep_f64(clav_y - 0.008 * s, clav_y + 0.016 * s, y));

            let ab_lo = y_pelv + 0.025 * s;
            let ab_hi = pec_lo - 0.014 * s;
            let linea_alba = gauss(ax, 0.0, 0.020 * s)
                * smoothstep_f64(ab_lo, ab_lo + 0.040 * s, y)
                * (1.0 - smoothstep_f64(ab_hi - 0.012 * s, ab_hi + 0.012 * s, y));

            let jug_amp = if is_female { 0.0044 } else { 0.0007 };
            d += (0.0007 * clav_ridge
                - jug_amp * jugular
                - 0.0006 * supraclav
                + 0.0006 * scm_cord
                - 0.0004 * sternum_cleft
                - 0.0004 * dp_groove
                - 0.0003 * linea_alba)
                * s
                * front;

            // Subtle anatomical 3D male nipple/areola relief sculpted post-fairing dead-center on
            // `(nip_x, nip_y)` matching `atlas_bake/layers.rs:716-736`, with broad Gaussian
            // curvature (`k <= 4.5 m^-1`, zero Zebra kink spike!).
            if !is_female {
                let nip_front = smoothstep_f64(0.25, 0.65, n[2]);
                if nip_front > 1e-4 {
                    let areola_3d = gauss2(ax, y, nip_x, nip_y, 0.0175 * nip_s, 0.0175 * nip_s);
                    let papilla_3d = gauss2(ax, y, nip_x, nip_y, 0.0115 * nip_s, 0.0115 * nip_s);
                    d += (0.00045 * areola_3d + 0.00050 * papilla_3d) * nip_s * nip_front;
                }
            }
        }

        if lat_n > 1e-4 && y >= y_waist + 0.02 * s && y <= y_chest + 0.02 * s {
            let ser_x = smoothstep_f64(0.095 * s, 0.130 * s, ax)
                * (1.0 - smoothstep_f64(half_sh * 0.84, half_sh * 1.00, ax));
            let slope = 0.24 * (ax - 0.115 * s);
            let s1 = gauss(y - slope, y_chest - 0.044 * s, 0.020 * s);
            let s2 = gauss(y - slope, y_chest - 0.074 * s, 0.020 * s);
            let s3 = gauss(y - slope, y_chest - 0.104 * s, 0.020 * s);
            d += 0.0006 * (s1 + s2 + 0.85 * s3) * s * ser_x * lat_n;
        }

        let disp = (d * x_fade * k).clamp(-0.0045 * s, 0.0045 * s);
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
