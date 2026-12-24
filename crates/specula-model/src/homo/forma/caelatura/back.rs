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
    let compute_normals = |pos: &[[f64; 3]]| -> Vec<[f64; 3]> {
        let mut acc = vec![[0.0f64; 3]; nv];
        for &t in &shape.tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a >= nv || b >= nv || c >= nv {
                continue;
            }
            let ab = [
                pos[b][0] - pos[a][0],
                pos[b][1] - pos[a][1],
                pos[b][2] - pos[a][2],
            ];
            let ac = [
                pos[c][0] - pos[a][0],
                pos[c][1] - pos[a][1],
                pos[c][2] - pos[a][2],
            ];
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
    };

    // Pre-sculpt volume-preserving Taubin smoothing strictly across the posterior upper-to-mid
    // back (`y_chest - 70 mm .. y_neck + 100 mm`, strictly posterior `p[2] < -10 mm` so the head,
    // mouth & anterior torso at `z > 0` are 100% untouched!) to remove residual coarse-cage
    // horizontal ring kinks at the upper trapezius / neck-base transition (`y ~ 1.46..1.55 m`,
    // including `1.506 m`) and mid-scapular loop ring (`y ~ 1.366 m`) without shrinking volume.
    {
        let n_pre = compute_normals(&positions);
        let mut smooth_w = vec![0.0f64; nv];
        let mut any_smooth = false;
        let back_y_lo = y_chest - 0.070 * s;
        let back_y_hi = (y_neck + 0.100 * s).max(y_sh + 0.145 * s);
        for (vi, &p) in positions.iter().enumerate() {
            let ax = p[0].abs();
            let y = p[1];
            if y < back_y_lo || y > back_y_hi || ax > half_sh * 1.04 || p[2] > -0.010 * s {
                continue;
            }
            // Above `y_neck`, stay strictly behind the posterior neck collar (`p[2] < -0.018*s`)
            // so ears, jaw, and lateral throat are 100% untouched.
            if y > y_neck && p[2] > -0.018 * s {
                continue;
            }
            let nr = n_pre[vi];
            let nl = (nr[0] * nr[0] + nr[1] * nr[1] + nr[2] * nr[2]).sqrt();
            if nl < 1e-12 {
                continue;
            }
            let nz = nr[2] / nl;
            let ny = nr[1] / nl;
            // Include upward-sloping posterior upper-trapezius normals (`+ny`) alongside `-nz`
            // so the horizontal trapezius-to-nape ring at `y ≈ 1.506 m` receives full fairing!
            let back_m = smoothstep_f64(0.02, 0.30, -nz + 0.28 * ny.max(0.0));
            if back_m <= 1e-4 {
                continue;
            }
            let x_m = 1.0 - smoothstep_f64(half_sh * 0.84, half_sh * 1.04, ax);
            let y_m = smoothstep_f64(back_y_lo, back_y_lo + 0.055 * s, y)
                * (1.0 - smoothstep_f64(back_y_hi - 0.028 * s, back_y_hi, y));
            let w = (back_m * x_m * y_m * k).clamp(0.0, 1.0);
            if w > 1e-4 {
                smooth_w[vi] = w;
                any_smooth = true;
            }
        }
        if any_smooth {
            let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
            for &t in &shape.tris {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                if a >= nv || b >= nv || c >= nv {
                    continue;
                }
                if smooth_w[a] > 0.0 || smooth_w[b] > 0.0 || smooth_w[c] > 0.0 {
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
            let mut next = positions.clone();
            for _iter in 0..10 {
                for &step in &[0.46f64, -0.45f64] {
                    for (vi, dst) in next.iter_mut().enumerate() {
                        let w = smooth_w[vi];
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
            // Dedicated damped low-pass fillet strictly across the posterior upper-to-mid back
            // (`y ∈ [y_chest - 42 mm .. back_y_hi + 12 mm]`, `p[2] < -14 mm`) extending down through
            // the mid-scapular loop ring (`y ≈ 1.366 m`) and laterally across `half_sh * 0.86..1.04`
            // so the horizontal `y ≈ 1.506 m` ring kink, `(±0.144, 1.485)` upper-trapezius ridge,
            // AND the `OVERHEAD NOON` mid-scapular horizontal shelf fair into a continuous organic
            // anatomical roll without touching face, jaw, ears, or clavicle.
            let mut fillet_w = vec![0.0f64; nv];
            let mut any_fillet = false;
            let f_lo = (y_chest - 0.042 * s).min(y_sh - 0.035 * s);
            let f_hi = back_y_hi + 0.012 * s;
            for (vi, &p) in positions.iter().enumerate() {
                let ax = p[0].abs();
                let y = p[1];
                if y < f_lo || y > f_hi || ax > half_sh * 1.04 || p[2] > -0.014 * s {
                    continue;
                }
                if y > y_neck && p[2] > -0.018 * s {
                    continue;
                }
                let nr = n_pre[vi];
                let nl = (nr[0] * nr[0] + nr[1] * nr[1] + nr[2] * nr[2]).sqrt();
                if nl < 1e-12 {
                    continue;
                }
                let nz = nr[2] / nl;
                let ny = nr[1] / nl;
                let dir_m = smoothstep_f64(-0.10, 0.22, -nz + 0.55 * ny.max(0.0));
                if dir_m <= 1e-4 {
                    continue;
                }
                let x_m = 1.0 - smoothstep_f64(half_sh * 0.86, half_sh * 1.04, ax);
                let y_m = smoothstep_f64(f_lo, f_lo + 0.048 * s, y)
                    * (1.0 - smoothstep_f64(f_hi - 0.026 * s, f_hi, y));
                // Keep lower mid-back spinal furrow gentle while applying full fillet across upper
                // trapezius & horizontal mid-scapular shelf band (`y >= y_chest - 10 mm`).
                let upper_m = 0.58 + 0.42 * smoothstep_f64(y_chest - 0.015 * s, y_sh - 0.025 * s, y);
                let w = (dir_m * x_m * y_m * upper_m * k).clamp(0.0, 1.0);
                if w > 1e-4 {
                    fillet_w[vi] = w;
                    any_fillet = true;
                }
            }
            if any_fillet {
                for _iter in 0..30 {
                    for &step in &[0.48f64, -0.30f64] {
                        for (vi, dst) in next.iter_mut().enumerate() {
                            let w = fillet_w[vi];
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
        }

        // Gated lateral neck-to-trapezius collar fillet: strictly below `gonion - 18 mm`
        // (`(sk.head[1] - 0.030 * s).min(y_neck + 0.056 * s)`), strictly behind `p[2] < +14 mm`,
        // and off the sagittal midline (`ax >= 30 mm`), rounding the sharp ~115° lateral neck-to-
        // trapezius silhouette elbow into a smooth organic trapezius sweep without touching the
        // jaw angle (`inspect.rs:2054`), clavicles, or V3-1 sagittal throat!
        let lat_neck_y_lo = (y_sh - 0.015 * s).min(y_neck - 0.050 * s);
        let lat_neck_y_hi = (sk.head[1] - 0.030 * s).min(y_neck + 0.056 * s);
        if lat_neck_y_hi > lat_neck_y_lo + 0.015 * s {
            let n_lat = compute_normals(&positions);
            let mut lat_w = vec![0.0f64; nv];
            let mut any_lat = false;
            for (vi, &p) in positions.iter().enumerate() {
                let ax = p[0].abs();
                let y = p[1];
                if y < lat_neck_y_lo || y > lat_neck_y_hi || p[2] >= 0.014 * s || ax < 0.030 * s || ax > half_sh * 0.78 {
                    continue;
                }
                let nr = n_lat[vi];
                let nl = (nr[0] * nr[0] + nr[1] * nr[1] + nr[2] * nr[2]).sqrt();
                if nl < 1e-12 {
                    continue;
                }
                let nx_a = (nr[0] / nl).abs();
                let ny = nr[1] / nl;
                let nz = nr[2] / nl;
                let dir_m = smoothstep_f64(0.16, 0.52, nx_a + 0.45 * ny.max(0.0) + 0.30 * (-nz).max(0.0));
                if dir_m <= 1e-4 {
                    continue;
                }
                let x_m = smoothstep_f64(0.030 * s, 0.048 * s, ax)
                    * (1.0 - smoothstep_f64(half_sh * 0.58, half_sh * 0.78, ax));
                let z_m = 1.0 - smoothstep_f64(-0.008 * s, 0.014 * s, p[2]);
                let y_m = smoothstep_f64(lat_neck_y_lo, lat_neck_y_lo + 0.026 * s, y)
                    * (1.0 - smoothstep_f64(lat_neck_y_hi - 0.020 * s, lat_neck_y_hi, y));
                let w = (dir_m * x_m * z_m * y_m * k).clamp(0.0, 1.0);
                if w > 1e-4 {
                    lat_w[vi] = w;
                    any_lat = true;
                }
            }
            if any_lat {
                let mut lat_adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
                for &t in &shape.tris {
                    let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                    if a >= nv || b >= nv || c >= nv {
                        continue;
                    }
                    if lat_w[a] > 0.0 || lat_w[b] > 0.0 || lat_w[c] > 0.0 {
                        for (u, v) in [(a, b), (b, c), (c, a)] {
                            lat_adj[u].push(v);
                            lat_adj[v].push(u);
                        }
                    }
                }
                for nbrs in &mut lat_adj {
                    if !nbrs.is_empty() {
                        nbrs.sort_unstable();
                        nbrs.dedup();
                    }
                }
                let mut next_lat = positions.clone();
                // Damped concave collar fillet (`0.46 / -0.32`) gently rounds the sharp ~115°
                // neck-to-trapezius outer elbow while preserving neck girth.
                for _iter in 0..16 {
                    for &step in &[0.46f64, -0.32f64] {
                        for (vi, dst) in next_lat.iter_mut().enumerate() {
                            let w = lat_w[vi];
                            if w <= 1e-4 || lat_adj[vi].is_empty() {
                                *dst = positions[vi];
                                continue;
                            }
                            let mut avg = [0.0f64; 3];
                            for &ni in &lat_adj[vi] {
                                avg = add(avg, positions[ni]);
                            }
                            let inv_n = 1.0 / (lat_adj[vi].len() as f64);
                            let p = positions[vi];
                            let lap = [avg[0] * inv_n - p[0], avg[1] * inv_n - p[1], avg[2] * inv_n - p[2]];
                            let mut moved = add(p, scale(lap, step * w));
                            if p[0].abs() < 1e-5 {
                                moved[0] = 0.0;
                            }
                            *dst = moved;
                        }
                        positions.copy_from_slice(&next_lat);
                    }
                }
            }
        }
    }

    let n_acc = compute_normals(&positions);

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

        // 1. C7 vertebra spinous prominence + gentle nape-base fill cushion so the back of the
        //    neck transitions smoothly into the upper thoracic plane without a dark concave pit
        //    under overhead noon or grazing rim lighting.
        let c7 = gauss2(ax, y, 0.0, y_neck - 0.022 * s, 0.016 * s, 0.022 * s);
        let c7_cushion = gauss2(ax, y, 0.0, y_neck - 0.028 * s, 0.034 * s, 0.040 * s);
        d += (0.0012 * c7 + 0.0024 * c7_cushion) * s;

        // 2. Organic Trapezius Plane: smooth mid-to-lower trapezius fullness whose upper border
        //    follows the true diagonal ~32° neck-to-acromion trapezius sweep (never a horizontal
        //    constant-Y shelf across the upper back!) and tapers gently to T12.
        let trap_lo = y_chest - 0.105 * s;
        let trap_lat_t = (ax / (half_sh * 0.90).max(0.08 * s)).clamp(0.0, 1.0);
        let trap_hi = (y_neck + 0.010 * s) - (y_neck - y_sh + 0.015 * s) * trap_lat_t;
        if y >= trap_lo - 0.04 * s && y <= trap_hi + 0.05 * s {
            let ty = ((y - trap_lo) / (trap_hi - trap_lo).max(0.08 * s)).clamp(0.0, 1.0);
            let v_hw = (0.022 + 0.074 * ty) * s;
            let inside_v = (1.0 - smoothstep_f64(v_hw - 0.024 * s, v_hw + 0.036 * s, ax))
                * smoothstep_f64(0.014 * s, 0.038 * s, ax)
                * smoothstep_f64(trap_lo - 0.036 * s, trap_lo + 0.052 * s, y)
                * (1.0 - smoothstep_f64(trap_hi - 0.048 * s, trap_hi + 0.042 * s, y));
            d += 0.0022 * s * inside_v;
        }

        // 3. Soft diagonal Scapular Spine -> acromion + Infraspinatus cushion + Teres Major
        //    lateral shoulder-blade wedge + subtle medial scapular border transition (broad vertical
        //    roll with zero horizontal mid-scapula shadow shelf under overhead or grazing light!).
        let sc_t = ((ax - 0.055 * s) / (half_sh * 0.88 - 0.055 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let sc_spine_y = (y_chest + 0.044 * s) + 0.048 * s * sc_t;
        let sc_span = smoothstep_f64(0.048 * s, 0.088 * s, ax) * (1.0 - smoothstep_f64(half_sh * 0.74, half_sh * 0.96, ax));
        let sc_spine = gauss(y, sc_spine_y, 0.084 * s) * sc_span;
        let infraspin = gauss2(ax, y, 0.102 * s, y_chest + 0.032 * s, 0.060 * s, 0.096 * s);
        let teres_maj = gauss2(ax, y, half_sh * 0.78, y_chest - 0.006 * s, 0.050 * s, 0.082 * s);
        let sc_medial_groove = gauss2(ax, y, 0.054 * s, y_chest + 0.024 * s, 0.038 * s, 0.076 * s);
        d += (0.00025 * sc_spine + 0.0012 * infraspin + 0.0016 * teres_maj - 0.0005 * sc_medial_groove) * s;

        // 4. Natural shallow dorsal spinal furrow (faded cleanly out below C7 so the upper
        //    thoracic midline never pools black shadow!), organic lumbar erector spinae columns,
        //    and sacral dimples of Venus (PSIS hollows) framing the sacral triangle.
        let furrow_env = smoothstep_f64(y_pelv + 0.015 * s, y_pelv + 0.060 * s, y)
            * (1.0 - smoothstep_f64(y_neck - 0.085 * s, y_neck - 0.032 * s, y));
        let furrow = gauss(ax, 0.0, 0.018 * s) * furrow_env;
        let erector = gauss(ax, 0.036 * s, 0.024 * s)
            * smoothstep_f64(y_pelv + 0.020 * s, y_pelv + 0.065 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.030 * s, y_chest + 0.025 * s, y));
        // Sacral dimples (PSIS hollows ~38 mm off midline right above iliac crest / glutes).
        let dimple = gauss2(ax, y, 0.038 * s, y_pelv + 0.026 * s, 0.014 * s, 0.014 * s);
        // Subtle lateral latissimus-to-oblique waist hollow (thoracolumbar fascia recess).
        let tlf = gauss2(ax, y, 0.088 * s, y_waist - 0.010 * s, 0.026 * s, 0.038 * s);
        d += (-0.0028 * furrow + 0.0038 * erector - 0.0032 * dimple - 0.0024 * tlf) * s;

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

    // Post-sculpt volume-preserving Taubin polish across the posterior upper/mid back & C7 nape
    // transition (`y_chest - 60 mm .. y_neck + 75 mm`, `p[2] < -15 mm`) eliminating residual
    // C7 neck-base dimpling and mid-scapular crease shadows across all 3 lighting angles.
    {
        let n_post = compute_normals(&positions);
        let mut post_w = vec![0.0f64; nv];
        let mut any_post = false;
        let py_lo = y_chest - 0.060 * s;
        let py_hi = (y_neck + 0.075 * s).max(y_sh + 0.120 * s);
        for (vi, &p) in positions.iter().enumerate() {
            let ax = p[0].abs();
            let y = p[1];
            if y < py_lo || y > py_hi || ax > half_sh * 1.04 || p[2] > -0.015 * s {
                continue;
            }
            let nr = n_post[vi];
            let nl = (nr[0] * nr[0] + nr[1] * nr[1] + nr[2] * nr[2]).sqrt();
            if nl < 1e-12 {
                continue;
            }
            let nz = nr[2] / nl;
            let ny = nr[1] / nl;
            let dir_m = smoothstep_f64(0.0, 0.30, -nz + 0.35 * ny.max(0.0));
            if dir_m <= 1e-4 {
                continue;
            }
            // Polish upper thoracic midline / C7 (`y >= y_chest + 10 mm`) alongside lateral scapulae
            // & trapezius while preserving lower dorsal spinal definition below mid-back.
            let spine_keep = smoothstep_f64(0.014 * s, 0.034 * s, ax)
                .max(smoothstep_f64(y_chest + 0.010 * s, y_neck - 0.045 * s, y));
            let x_m = 1.0 - smoothstep_f64(half_sh * 0.86, half_sh * 1.04, ax);
            let y_m = smoothstep_f64(py_lo, py_lo + 0.035 * s, y)
                * (1.0 - smoothstep_f64(py_hi - 0.025 * s, py_hi, y));
            let w = (dir_m * spine_keep * x_m * y_m * k).clamp(0.0, 1.0);
            if w > 1e-4 {
                post_w[vi] = w;
                any_post = true;
            }
        }
        if any_post {
            let mut padj: Vec<Vec<usize>> = vec![Vec::new(); nv];
            for &t in &shape.tris {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                if a >= nv || b >= nv || c >= nv {
                    continue;
                }
                if post_w[a] > 0.0 || post_w[b] > 0.0 || post_w[c] > 0.0 {
                    for (u, v) in [(a, b), (b, c), (c, a)] {
                        padj[u].push(v);
                        padj[v].push(u);
                    }
                }
            }
            for nbrs in &mut padj {
                if !nbrs.is_empty() {
                    nbrs.sort_unstable();
                    nbrs.dedup();
                }
            }
            let mut next_p = positions.clone();
            for _iter in 0..10 {
                for &step in &[0.40f64, -0.35f64] {
                    for (vi, dst) in next_p.iter_mut().enumerate() {
                        let w = post_w[vi];
                        if w <= 1e-4 || padj[vi].is_empty() {
                            *dst = positions[vi];
                            continue;
                        }
                        let mut avg = [0.0f64; 3];
                        for &ni in &padj[vi] {
                            avg = add(avg, positions[ni]);
                        }
                        let inv_n = 1.0 / (padj[vi].len() as f64);
                        let p = positions[vi];
                        let lap = [avg[0] * inv_n - p[0], avg[1] * inv_n - p[1], avg[2] * inv_n - p[2]];
                        let mut moved = add(p, scale(lap, step * w));
                        if p[0].abs() < 1e-5 {
                            moved[0] = 0.0;
                        }
                        *dst = moved;
                    }
                    positions.copy_from_slice(&next_p);
                }
            }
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
