#![forbid(unsafe_code)]

//! Dynamic 4-quadrant secondary chains (`skirt_front`, `skirt_back`, `skirt_lat_l`, `skirt_lat_r`)
//! and bridged lower-skirt builders for `RobeSkirt` and long-skirt `Tunic` garments (`DISC-C3`).
//!
//! Replaces static LBS thigh-to-thigh rubber-stretching on full skirts and long tunics with four
//! articulated 4-segment `hips`-anchored cloth chains (`16` bones total) weighted smoothly by
//! squared-cosine quadrant affinity and vertical drape station.

use crate::dmath;
use crate::homo::forma::BuiltBody;
use crate::math3::{self, V3};
use crate::rig::Bone;
use crate::shape::Rgba;

use super::trim_ribbon::apply_ring_split_trim;
use super::{
    blend4_skin, rigid_skin, sample_bridged_envelope, FabricPreset, GarmentChain, GarmentMesh,
    HumanMetrics, RingVert,
};

/// Number of articulated bone segments per dynamic skirt chain.
const SKIRT_SEGS: usize = 4;

/// Quadrant skirt chain specs `(chain_prefix, azimuth_rad)` where `ang = atan2(x, z - cz)`:
/// `0` = `+Z` (`skirt_front`), `+PI/2` = `+X` (`skirt_lat_l`), `PI` = `-Z` (`skirt_back`),
/// `-PI/2` = `-X` (`skirt_lat_r`).
const SKIRT_QUADRANTS: [(&str, f32); 4] = [
    ("skirt_front", 0.0),
    ("skirt_lat_l", std::f32::consts::FRAC_PI_2),
    ("skirt_back", std::f32::consts::PI),
    ("skirt_lat_r", -std::f32::consts::FRAC_PI_2),
];

/// Resolved bone indices and emitted [`GarmentChain`] metadata for a 4-quadrant dynamic skirt.
pub(super) struct SkirtChainRig {
    /// Per-quadrant `[bone_idx; SKIRT_SEGS]` in `[front, lat_l, back, lat_r]` order.
    pub(super) quadrant_bones: [[u8; SKIRT_SEGS]; 4],
    /// Appended [`GarmentChain`] descriptors (`4` chains when `enable_chains == true`).
    pub(super) chains: Vec<GarmentChain>,
}

/// Emits `skirt_front`, `skirt_lat_l`, `skirt_back`, and `skirt_lat_r` 4-bone secondary chains
/// along the measured inner skirt rings (`row 0 = hem` .. `row R-1 = waist/hip anchor`).
pub(super) fn emit_quadrant_skirt_chains(
    mesh: &mut GarmentMesh,
    row_ys: &[f32],
    row_cz: &[f32],
    row_r: &[Vec<f32>],
    fabric: FabricPreset,
) -> Option<SkirtChainRig> {
    let rows = row_ys.len();
    if rows < 3 || row_cz.len() != rows || row_r.len() != rows || row_r[0].len() < 8 {
        return None;
    }
    let cols = row_r[0].len();
    let sample_pt = |r_idx: usize, az: f32| -> (V3, f32) {
        let ang = az.rem_euclid(std::f32::consts::TAU);
        let f = (ang / std::f32::consts::TAU) * cols as f32;
        let i0 = (dmath::floor(f) as usize) % cols;
        let i1 = (i0 + 1) % cols;
        let fr = f - dmath::floor(f);
        let rad = (row_r[r_idx][i0] * (1.0 - fr) + row_r[r_idx][i1] * fr).max(0.05);
        ([rad * dmath::sin(az), row_ys[r_idx], row_cz[r_idx] + rad * dmath::cos(az)], rad)
    };

    let mut quadrant_bones = [[0u8; SKIRT_SEGS]; 4];
    let mut chains = Vec::with_capacity(4);
    let top_row = rows - 1;
    for (qi, &(prefix, az)) in SKIRT_QUADRANTS.iter().enumerate() {
        let mut cbones = Vec::with_capacity(SKIRT_SEGS);
        let mut mid_r_sum = 0.0f32;
        for s in 0..SKIRT_SEGS {
            // `row_ys` runs `0 = hem` -> `top_row = waist`, so chains step downward `top_row -> 0`.
            let r_hi = top_row - (s * top_row) / SKIRT_SEGS;
            let r_lo = top_row - ((s + 1) * top_row) / SKIRT_SEGS;
            let (p0, rad0) = sample_pt(r_hi, az);
            let (p1, rad1) = sample_pt(r_lo, az);
            mid_r_sum += 0.5 * (rad0 + rad1);
            cbones.push(Bone {
                name: format!("{prefix}_{s}"),
                parent: if s == 0 { None } else { Some(s - 1) },
                head: p0,
                tail: p1,
            });
        }
        let mean_r = mid_r_sum / SKIRT_SEGS as f32;
        // Each quadrant chain spans 90 deg (`±45 deg`), giving tributary chord half-width `r * sin(45°) * 0.56`.
        let strip_half_width_m = (mean_r * std::f32::consts::FRAC_1_SQRT_2 * 0.56).clamp(0.042, 0.105);
        let ch = GarmentChain {
            bones: cbones,
            host_parent: "hips".into(),
            fabric,
            strip_half_width_m,
        };
        let idxs = mesh.append_chain_bones(&ch);
        for (s, slot) in quadrant_bones[qi].iter_mut().enumerate() {
            *slot = idxs[s.min(idxs.len() - 1)];
        }
        chains.push(ch);
    }
    Some(SkirtChainRig { quadrant_bones, chains })
}

/// Computes smooth 4-bone LBS `(joints, weights)` for a skirt vertex at azimuth `ang` (`0 = +Z`,
/// `PI/2 = +X`, `PI = -Z`, `3PI/2 = -X`) and vertical station `u_down` (`0.0 = waist/hip anchor`,
/// `1.0 = bottom hem`).
pub(super) fn skin_skirt_vertex(
    rig: &SkirtChainRig,
    b_hips: u8,
    ang: f32,
    u_down: f32,
) -> ([u8; 4], [u8; 4]) {
    let u = u_down.clamp(0.0, 1.0);
    // Top 15% waistband anchors smoothly into `hips`; below `u = 0.15` dynamic skirt chains own 100%.
    let anchor_w = (1.0 - u / 0.15).clamp(0.0, 1.0);
    if anchor_w >= 0.996 {
        return rigid_skin(b_hips);
    }
    let free_w = 1.0 - anchor_w;
    let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
    // Smooth partition-of-unity quadrant weights (`wf + wll + wb + wlr == 1.0` everywhere!):
    // `ca > 0 -> front (ca^2)`, `ca < 0 -> back (ca^2)`, `sa > 0 -> lat_l (sa^2)`, `sa < 0 -> lat_r (sa^2)`.
    let q_weights: [f32; 4] = [
        if ca > 0.0 { ca * ca } else { 0.0 },
        if sa > 0.0 { sa * sa } else { 0.0 },
        if ca < 0.0 { ca * ca } else { 0.0 },
        if sa < 0.0 { sa * sa } else { 0.0 },
    ];
    let s_f = (u * SKIRT_SEGS as f32 - 0.5).clamp(0.0, (SKIRT_SEGS - 1) as f32);
    let s0 = (dmath::floor(s_f) as usize).min(SKIRT_SEGS - 1);
    let s1 = (s0 + 1).min(SKIRT_SEGS - 1);
    let sf = s_f - s0 as f32;

    let mut items: Vec<(u8, f32)> = Vec::with_capacity(9);
    if anchor_w > 0.004 {
        items.push((b_hips, anchor_w));
    }
    for (qi, &qw) in q_weights.iter().enumerate() {
        if qw <= 1e-4 {
            continue;
        }
        if s0 == s1 || sf <= 1e-3 {
            items.push((rig.quadrant_bones[qi][s0], free_w * qw));
        } else {
            items.push((rig.quadrant_bones[qi][s0], free_w * qw * (1.0 - sf)));
            items.push((rig.quadrant_bones[qi][s1], free_w * qw * sf));
        }
    }
    blend4_skin(&items)
}

/// Builds and appends a watertight bridged flared lower-skirt shell (with split-seam hem trim and
/// optional 4-quadrant dynamic `skirt_*` chains) for `RobeSkirt` or long-skirt `Tunic` (`hem >= 0.55`).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_bridged_skirt_shell(
    mesh: &mut GarmentMesh,
    host: &BuiltBody,
    hm: &HumanMetrics,
    top_y: f32,
    hem_y: f32,
    ease: f32,
    thick: f32,
    flare_span: f32,
    base_col: Rgba,
    trim_col: Rgba,
    trim_top: bool,
    trim_bottom: bool,
    enable_chains: bool,
    fabric: FabricPreset,
) -> Vec<GarmentChain> {
    let rows = 14usize;
    let cols = 32usize;
    let b_hips = mesh.bone_index(&["hips", "root"]);
    let b_thigh_l = mesh.bone_index(&["thigh_l", "hips"]);
    let b_thigh_r = mesh.bone_index(&["thigh_r", "hips"]);
    let b_shin_l = mesh.bone_index(&["shin_l", "thigh_l", "hips"]);
    let b_shin_r = mesh.bone_index(&["shin_r", "thigh_r", "hips"]);

    let span_y = (top_y - hem_y).max(0.06 * hm.scale);
    let band = (span_y / rows as f32).max(0.032 * hm.scale);
    let mut row_ys = Vec::with_capacity(rows);
    let mut row_cz = Vec::with_capacity(rows);
    let mut row_r = Vec::with_capacity(rows);
    for r in 0..rows {
        let t = r as f32 / (rows - 1) as f32; // 0 = hem, 1 = top anchor
        let y = hem_y + span_y * t;
        let (cz, mut rad) = sample_bridged_envelope(host, y, band, cols, 0.075 * hm.scale);
        let flare = (1.0 - t) * (1.0 - t) * flare_span;
        for rv in &mut rad {
            *rv += ease + flare;
        }
        row_ys.push(y);
        row_cz.push(cz);
        row_r.push(rad);
    }
    for r in (0..(rows - 1)).rev() {
        for c in 0..cols {
            let above = row_r[r + 1][c];
            if row_r[r][c] < above * 0.965 {
                row_r[r][c] = above * 0.965;
            }
        }
    }

    let skirt_rig = if enable_chains {
        emit_quadrant_skirt_chains(mesh, &row_ys, &row_cz, &row_r, fabric)
    } else {
        None
    };

    let mut outer_rings: Vec<Vec<RingVert>> = Vec::with_capacity(rows + 4);
    let mut inner_rings: Vec<Vec<RingVert>> = Vec::with_capacity(rows + 4);
    let in_base = [base_col[0] * 0.78, base_col[1] * 0.78, base_col[2] * 0.78, 1.0];
    for r in 0..rows {
        let t = r as f32 / (rows - 1) as f32; // 0 = hem, 1 = top
        let u_down = 1.0 - t;
        let y = row_ys[r];
        let cz = row_cz[r];
        let mut oring = Vec::with_capacity(cols);
        let mut iring = Vec::with_capacity(cols);
        for (c, &base_r) in row_r[r].iter().enumerate() {
            let ang = (c as f32 / cols as f32) * std::f32::consts::TAU;
            let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
            let pleat = u_down * 0.0055 * hm.scale * dmath::cos(ang * 8.0);
            let ri = (base_r + pleat).max(0.045 * hm.scale);
            let ro = ri + thick;
            let po = [ro * sa, y, cz + ro * ca];
            let pi = [ri * sa, y, cz + ri * ca];
            let (j, w) = if let Some(ref srig) = skirt_rig {
                skin_skirt_vertex(srig, b_hips, ang, u_down)
            } else {
                let left_w = (0.5 + 0.5 * (po[0] / (0.10 * hm.scale)).clamp(-1.0, 1.0)).clamp(0.0, 1.0);
                let right_w = 1.0 - left_w;
                let w_hips = ((y - hm.thigh_y) / (top_y - hm.thigh_y).max(0.05 * hm.scale)).clamp(0.0, 1.0);
                let w_shin = ((hm.knee_y + 0.05 * hm.scale - y) / (0.16 * hm.scale)).clamp(0.0, 1.0) * (1.0 - w_hips);
                let w_thigh = (1.0 - w_hips - w_shin).max(0.0);
                blend4_skin(&[
                    (b_hips, w_hips),
                    (b_thigh_l, w_thigh * left_w),
                    (b_thigh_r, w_thigh * right_w),
                    (b_shin_l, w_shin * left_w),
                    (b_shin_r, w_shin * right_w),
                ])
            };
            let nrm = [sa, 0.0, ca];
            oring.push((math3::add(pi, math3::scale(nrm, thick)), base_col, j, w));
            iring.push((pi, in_base, j, w));
        }
        outer_rings.push(oring);
        inner_rings.push(iring);
    }

    let trim_w = 0.012 * hm.scale;
    apply_ring_split_trim(&mut outer_rings, &mut inner_rings, trim_col, trim_w, trim_bottom, trim_top);
    mesh.add_solidified_ring_shell(&outer_rings, &inner_rings);
    skirt_rig.map_or_else(Vec::new, |r| r.chains)
}
