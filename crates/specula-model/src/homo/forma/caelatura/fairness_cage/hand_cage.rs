//! Surgical volume-preserving Taubin fairness cage for wrist, carpal, and Web-1 hand seams.

use crate::homo::forma::caelatura::{dot, norm, scale, sub, unit, HandFrame, D3};
use crate::shape::{canon, Shape, TAG_NAIL, TAG_ORAL};

use super::{build_adjacency, smootherstep, FairnessCage, FairnessCageConfig};

/// Applies volume-preserving Taubin fairness (`lambda = 0.34, mu = -0.36`, 10 passes,
/// `max_disp = 1.8 mm`) strictly on wrist, carpal, and Web-1 transition rings of both hands,
/// hard-pinning MCP knuckle domes, dorsal extensor tendons, PIP/DIP/IP joint apexes, and nail folds.
pub(crate) fn apply_hand_fairness_cage(
    shape: &mut Shape,
    hand_l: &HandFrame,
    tri_loops: Option<&[Option<String>]>,
) {
    let nv = shape.positions.len();
    if nv == 0 || shape.tris.is_empty() {
        return;
    }
    let hand_r = hand_l.mirrored();
    let hands = [*hand_l, hand_r];
    let mut positions: Vec<D3> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();

    // Hard-pin nail plates, oral cavity, fingertips, and PIP/DIP/IP finger joint loops.
    let mut loop_pin = vec![false; nv];
    let loops_valid = tri_loops.filter(|tl| tl.len() == shape.tris.len());
    for (ti, &t) in shape.tris.iter().enumerate() {
        let tag = shape.tags.get(ti).copied().unwrap_or(0);
        let pin_tri = tag == TAG_NAIL
            || tag == TAG_ORAL
            || loops_valid.and_then(|tl| tl[ti].as_deref()).is_some_and(|lp| {
                matches!(
                    lp,
                    "hand.nails"
                        | "hand.fingertip"
                        | "hand.index_pip"
                        | "hand.index_dip"
                        | "hand.middle_pip"
                        | "hand.middle_dip"
                        | "hand.ring_pip"
                        | "hand.ring_dip"
                        | "hand.little_pip"
                        | "hand.little_dip"
                        | "hand.thumb_ip"
                        | "hand.thumb_dist"
                )
            });
        if pin_tri {
            for &vi in &t {
                if (vi as usize) < nv {
                    loop_pin[vi as usize] = true;
                }
            }
        }
    }

    let mut in_roi = vec![false; nv];
    let mut cage = FairnessCage::new(
        nv,
        FairnessCageConfig {
            lambda: 0.34,
            mu: -0.36,
            passes: 10,
            lock_x_midline: true,
            lock_x: false,
            lock_y: false,
            lock_z: false,
            preserve_y_range: false,
            max_disp_m: 0.0018,
            max_retreat_z_m: None,
        },
    );

    for (vi, &p) in positions.iter().enumerate() {
        if loop_pin[vi] {
            cage.pinned[vi] = true;
            continue;
        }
        let d_l = norm(sub(p, hands[0].wrist));
        let d_r = norm(sub(p, hands[1].wrist));
        let hf = if d_l <= d_r { &hands[0] } else { &hands[1] };
        let d_w = d_l.min(d_r);
        let palm_len = norm(sub(hf.digits[2].joints[0], hf.wrist)).max(0.065);
        if d_w > palm_len * 1.15 {
            cage.pinned[vi] = true;
            continue;
        }
        in_roi[vi] = true;
        let ax = unit(sub(hf.digits[2].joints[0], hf.wrist));
        let rad_raw = sub(hf.digits[1].joints[0], hf.digits[4].joints[0]);
        let rad = unit(sub(rad_raw, scale(ax, dot(rad_raw, ax))));
        let dor = unit(scale(hf.palmar, -1.0));
        let rel = sub(p, hf.wrist);
        let along = dot(rel, ax);
        let across = dot(rel, rad);
        let dor_h = dot(rel, dor);
        let s = (palm_len / 0.106).clamp(0.65, 1.35);

        // Pin dorsal MCP knuckles (along >= 0.72 * palm_len), dorsal extensor tendons across the
        // central dorsum, and radial/ulnar styloid peaks (`along in [-16, +4] mm` on dorsal flanks).
        let on_dorsal = dor_h > 0.002 * s;
        let pin_mcp = along >= 0.72 * palm_len;
        let pin_tendon = on_dorsal && along >= 0.22 * palm_len && across.abs() <= hf.palm_half_width * 0.92;
        let pin_styloid = on_dorsal && (-0.016 * s..=0.006 * s).contains(&along) && across.abs() >= hf.palm_half_width * 0.58;
        if pin_mcp || pin_tendon || pin_styloid {
            cage.pinned[vi] = true;
            continue;
        }
        // Soft weight on wrist/carpal transition (`[-26, +26] mm`) and palmar/radial Web-1
        // transition (`[+20, +68] mm`, `across >= 0.20 * palm_hw` or palmar hollow).
        let w_wrist = smootherstep(-0.028 * s, -0.012 * s, along) * (1.0 - smootherstep(0.014 * s, 0.032 * s, along));
        let w_web1 = smootherstep(0.18 * palm_len, 0.34 * palm_len, along)
            * (1.0 - smootherstep(0.58 * palm_len, 0.72 * palm_len, along))
            * smootherstep(0.15 * hf.palm_half_width, 0.55 * hf.palm_half_width, across);
        let w_palmar = if !on_dorsal {
            smootherstep(0.12 * palm_len, 0.28 * palm_len, along)
                * (1.0 - smootherstep(0.58 * palm_len, 0.72 * palm_len, along))
                * 0.55
        } else {
            0.0
        };
        let w = w_wrist.max(w_web1).max(w_palmar).clamp(0.0, 1.0);
        if w > 1e-4 {
            cage.weights[vi] = w;
        } else {
            cage.pinned[vi] = true;
        }
    }

    let adj = build_adjacency(nv, &shape.tris, Some(&in_roi));
    cage.apply(&mut positions, &adj);
    for (vi, (dst, src)) in shape.positions.iter_mut().zip(positions).enumerate() {
        if cage.is_active(vi) {
            *dst = canon([src[0] as f32, src[1] as f32, src[2] as f32]);
        }
    }
}
