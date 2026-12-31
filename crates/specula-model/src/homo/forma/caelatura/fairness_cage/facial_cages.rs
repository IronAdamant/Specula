//! Surgical rest-pose facial fairness cages (volume-preserving glabella/forehead Taubin fairing
//! and topological-ring medial-orbital / nasal-sidewall C2 smoothing).

use crate::homo::caput::HeadLandmarks;
use crate::homo::forma::caelatura::D3;
use crate::shape::{canon, Shape, TAG_ORAL};

use super::{build_adjacency, compute_ring_hops, dist3, smootherstep, FairnessCage, FairnessCageConfig};

/// Applies the two surgical rest-pose facial fairness cages (glabella dimple elimination and
/// medial-orbital / nasal-sidewall crease smoothing) on `shape` with optional semantic triangle
/// loop provenance (`tri_loops`) for explicit loop-level hard-pinning and `face.brow_ridge` Y-locking.
pub(crate) fn apply_facial_fairness_cages_with_loops(
    shape: &mut Shape,
    lm: &HeadLandmarks,
    tri_loops: Option<&[Option<String>]>,
) {
    let nv = shape.positions.len();
    if nv == 0 || shape.tris.is_empty() {
        return;
    }
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(glab), Some(sel), Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.face.glabella"), pt("head.face.sellion"), pt("head.eye_l.inner"),
        pt("head.eye_l.outer"), pt("head.eye_l.lower"), pt("head.eye_l.upper"),
    ) else {
        return;
    };
    let s = lm.face_scale.max(0.5);
    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * s, glab[2]]);
    let brow_in = pt("head.brow_l.inner").unwrap_or([ei[0] * 0.62, glab[1] - 0.002 * s, brow_pk[2]]);

    let mut positions: Vec<D3> = shape.positions.iter().map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]).collect();
    let (mut is_oral, mut is_eye_socket) = (vec![false; nv], vec![false; nv]);
    let (mut is_eyelid_up, mut is_eyelid_lo, mut is_eyelid_crease, mut is_brow_ridge, mut is_nose) =
        (vec![false; nv], vec![false; nv], vec![false; nv], vec![false; nv], vec![false; nv]);
    let loops_valid = tri_loops.filter(|tl| tl.len() == shape.tris.len());
    let has_loops = loops_valid.is_some();

    for (ti, &t) in shape.tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        if shape.tags.get(ti).copied().unwrap_or(0) == TAG_ORAL {
            for idx in [a, b, c] { is_oral[idx] = true; }
        }
        if let Some(name) = loops_valid.and_then(|l| l[ti].as_deref()) {
            let target = match name {
                "face.eye_socket" => Some(&mut is_eye_socket),
                "face.eyelid_upper" => Some(&mut is_eyelid_up),
                "face.eyelid_lower" => Some(&mut is_eyelid_lo),
                "face.eyelid_crease" => Some(&mut is_eyelid_crease),
                "face.brow_ridge" => Some(&mut is_brow_ridge),
                "face.nose" => Some(&mut is_nose),
                _ => None,
            };
            if let Some(mask) = target {
                for idx in [a, b, c] { mask[idx] = true; }
            }
        }
    }

    let in_roi: Vec<bool> = positions
        .iter()
        .map(|p| p[1] >= el[1] - 0.025 * s && p[1] <= glab[1] + 0.082 * s && p[0].abs() <= eo[0] + 0.036 * s && p[2] >= ei[2] - 0.045 * s)
        .collect();
    let adj = build_adjacency(nv, &shape.tris, Some(&in_roi));

    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_ry = (0.5 * (eu[1] - el[1])).max(0.005 * s);
    let r_sac_g = lm.eye_radius + 0.0022 * s;
    let fissure_metrics = |p: D3| -> (f64, bool) {
        let ax = p[0].abs();
        let tilt_y = (eo[1] - ei[1]) * ((ax - eye_c[0]) / (2.0 * eye_rx)).clamp(-0.6, 0.6);
        let (dex, dey) = ((ax - eye_c[0]) / (eye_rx * 1.06), (p[1] - (eye_c[1] + tilt_y)) / (eye_ry * 1.14));
        let (sx, sy) = ((ax - eye_c[0]) / r_sac_g, (p[1] - eye_c[1]) / r_sac_g);
        let in_sac = (sx * sx + sy * sy).sqrt() < 1.14 && p[2] < eo[2] && p[2] > eye_c[2] - 0.032 * s;
        ((dex * dex + dey * dey).sqrt(), in_sac)
    };

    // --- Cage 1: Volume-preserving glabella & forehead Taubin fairing (`DISC-B1`: exact
    // volume-preserving `lambda = 0.36, mu = -0.376` replacing net-shrinking `[0.42, -0.14]`,
    // with a wide C2 quintic vertical & lateral feather across the entire frontal dome so
    // neutral foreheads maintain smooth positive convexity with zero midline V-crater, while Y is
    // strictly locked for `BROW_TO_LID_RATIO <= 2.80` and periorbital rings remain hard-pinned).
    let mut cage1 = FairnessCage::new(nv, FairnessCageConfig {
        lambda: 0.36, mu: -0.376, passes: 24, lock_x_midline: true, lock_x: true, lock_y: true,
        lock_z: false, preserve_y_range: true, max_disp_m: 0.0035 * s, max_retreat_z_m: None,
    });
    let g_x_hi = (brow_pk[0] * 1.24).max(0.038 * s);
    let g_x_out = (brow_pk[0] * 0.58).clamp(0.012 * s, g_x_hi - 0.010 * s);
    let g_y_fade_lo = (sel[1] + 0.0010 * s).min(glab[1] - 0.0060 * s);
    let g_y_fade_in = (glab[1] + 0.0060 * s).max(g_y_fade_lo + 0.0100 * s);
    let g_y_hi = (glab[1] + 0.0760 * s).min(lm.vertex[1] - 0.0100 * s).max(g_y_fade_in + 0.0240 * s);
    let g_y_out = (glab[1] + 0.0300 * s).min(g_y_hi - 0.0160 * s).max(g_y_fade_in + 0.0040 * s);

    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        let (r_fiss, in_sac) = fissure_metrics(p);
        let loop_eye = has_loops && (is_eye_socket[vi] || is_eyelid_up[vi] || is_eyelid_lo[vi] || is_eyelid_crease[vi]);
        let loop_nose_lo = has_loops && is_nose[vi] && p[1] < glab[1] - 0.0015 * s;
        let pinned = is_oral[vi] || ax >= g_x_hi || loop_eye || loop_nose_lo || r_fiss <= 1.75 || in_sac || p[1] <= g_y_fade_lo || p[1] >= g_y_hi;
        cage1.pinned[vi] = pinned;
        if !pinned && p[2] > ei[2] - 0.005 * s {
            let wx = 1.0 - smootherstep(g_x_out, g_x_hi, ax);
            let wy = smootherstep(g_y_fade_lo, g_y_fade_in, p[1]) * (1.0 - smootherstep(g_y_out, g_y_hi, p[1]));
            let wz = smootherstep(ei[2] - 0.005 * s, ei[2] + 0.003 * s, p[2]);
            let w_fiss = smootherstep(1.75, 2.25, r_fiss);
            cage1.weights[vi] = (wx * wy * wz * w_fiss).clamp(0.0, 1.0);
        }
    }
    cage1.apply(&mut positions, &adj);

    // --- Cage 2: Medial-orbital / nasal-sidewall crease smoothing (topological-ring C2 ramp from
    // protected eyelid/crease/socket/canthus/midline seed mask; Y locked on `face.brow_ridge` & upper lid).
    let sock_hops = if has_loops { compute_ring_hops(&adj, &is_eye_socket, 4) } else { vec![5u32; nv] };
    let mut eye_seed = vec![false; nv];
    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        let p_abs = [ax, p[1], p[2]];
        let (r_fiss, in_sac) = fissure_metrics(p);
        let (d_ei, d_eo) = (dist3(p_abs, ei), dist3(p_abs, eo));
        let loop_lid_core = has_loops && (is_eye_socket[vi] || is_eyelid_crease[vi] || ((is_eyelid_up[vi] || is_eyelid_lo[vi]) && sock_hops[vi] <= 4));
        let canth_pin = d_eo <= 0.0035 * s || d_ei <= 0.0020 * s || (d_ei <= 0.0035 * s && ax >= ei[0] - 0.0014 * s);
        eye_seed[vi] = is_oral[vi] || ax <= 0.0012 * s || loop_lid_core || r_fiss <= 1.25 || in_sac || canth_pin;
    }
    let hops = compute_ring_hops(&adj, &eye_seed, 6);

    let mut cage2 = FairnessCage::new(nv, FairnessCageConfig {
        lambda: 0.36, mu: -0.28, passes: 20, lock_x_midline: true, lock_x: false, lock_y: false,
        lock_z: false, preserve_y_range: true, max_disp_m: 0.0028 * s, max_retreat_z_m: None,
    });
    let (m_x_lo, m_x_hi) = (0.0055 * s, ei[0] + 0.0055 * s);
    let (m_y_lo, m_y_hi) = (el[1] - 0.0050 * s, brow_in[1] - 0.0020 * s);

    for (vi, &p) in positions.iter().enumerate() {
        let ax = p[0].abs();
        cage2.lock_y_vert[vi] = (has_loops && (is_brow_ridge[vi] || is_eyelid_up[vi])) || p[1] >= eu[1] - 0.0010 * s;
        let pinned = eye_seed[vi] || hops[vi] <= 1;
        cage2.pinned[vi] = pinned;
        if !pinned && ax > m_x_lo && ax < m_x_hi && p[1] > m_y_lo && p[1] < m_y_hi && p[2] > ei[2] - 0.0080 * s {
            let w_hop = smootherstep(1.5, 4.0, f64::from(hops[vi]));
            let wx = smootherstep(m_x_lo, m_x_lo + 0.0035 * s, ax) * (1.0 - smootherstep(ei[0] - 0.0015 * s, m_x_hi, ax));
            let wy = smootherstep(m_y_lo, m_y_lo + 0.0040 * s, p[1]) * (1.0 - smootherstep(m_y_hi - 0.0040 * s, m_y_hi, p[1]));
            let wz = smootherstep(ei[2] - 0.0080 * s, ei[2] - 0.0010 * s, p[2]);
            cage2.weights[vi] = (w_hop * wx * wy * wz).clamp(0.0, 1.0);
        }
    }
    cage2.apply(&mut positions, &adj);

    for (vi, (dst, src)) in shape.positions.iter_mut().zip(positions).enumerate() {
        if cage1.is_active(vi) || cage2.is_active(vi) {
            *dst = canon([src[0] as f32, src[1] as f32, src[2] as f32]);
        }
    }
}
