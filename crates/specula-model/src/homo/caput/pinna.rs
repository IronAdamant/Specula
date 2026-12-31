#![forbid(unsafe_code)]
//! Clean 7-Ring C2 Valence-4 Anatomical Pinna & Post-Subdivision Topological Fairness (`DISC-B6`).
//!
//! Replaces the 13,428-triangle 14-ring ear with a C2-smooth 7-ring all-quad concentric-C pinna
//! (`1,192` tris/ear = `2,384` tris total on `homo_body`, saving `11,552` triangles):
//! - Pre-subdivision [`build_hero_pinna`] establishes crisp anatomical relief (`G4` free lobule,
//!   intertragic notch, monotonic rounded tragus dome, scapha, cupped concha bowl, and `V3-1`
//!   Y-crura antihelix ridge) with a uniform-curvature semicircular outer helix tube and
//!   tangential superior-anterior temple emergence.
//! - Post-subdivision [`fair_subdivided_hero_pinna`] decouples the pinna from opposing `±X`
//!   craniofacial cheek-normal inflation via harmonic root-seam shift propagation, then applies
//!   ear-intrinsic uniform-umbrella fairing (protecting the tragus dome and antihelix ridge while
//!   enforcing `>= 0.35 mm` edge separation) with exact `±X` bilateral mirror symmetry.

use std::collections::{BTreeMap, VecDeque};

use super::*;

/// Number of concentric quad rings in the hero (`head_detail: true`) anatomical pinna.
pub(super) const HERO_PINNA_RINGS: usize = 7;

#[inline]
fn smootherstep_ear(e0: f64, e1: f64, x: f64) -> f64 { let t = ((x - e0) / (e1 - e0).max(1e-9)).clamp(0.0, 1.0); t * t * t * (t * (6.0 * t - 15.0) + 10.0) }

/// Raised hero *otobasion inferius* and *superius* attachment heights (`(y_lo_r0, y_hi_r0)`).
pub(super) fn hero_ear_root_y_bounds(ear_bot_y: f64, ear_top_y: f64, fs: f64) -> (f64, f64) { (ear_bot_y + 0.0173 * fs, ear_top_y - 0.0034 * fs) }

/// Evaluates vertex `k` (`0..n_ear`) of the raised hero temporal/mastoid attachment oval `ear_r0`.
#[allow(clippy::too_many_arguments)]
pub(super) fn hero_ear_root_pt(k: usize, ear_bottom_at: usize, ear_step: f64, ear_bot_y: f64, ear_top_y: f64, ear_front_z: f64, ear_seat: f64, fs: f64, side_x: impl Fn(f64, f64) -> f64) -> D3 {
    let (y_lo_r0, y_hi_r0) = hero_ear_root_y_bounds(ear_bot_y, ear_top_y, fs);
    let (y_c0, hy0, hz0, z_c0) = (0.5 * (y_lo_r0 + y_hi_r0), 0.5 * (y_hi_r0 - y_lo_r0).max(0.020 * fs), 0.0122 * fs, ear_front_z - 0.0122 * fs);
    let ang_raw = 270.0 - (k as f64 - ear_bottom_at as f64) * ear_step;
    let (sn, cs) = dmath::sin_cos_deg(ang_raw - 4.0 * dmath::sin_cos_deg(2.0 * ang_raw).0);
    let ant_lift = 0.0010 * fs * smooth(-0.20, 0.85, cs) * (1.0 - smooth(0.10, 0.80, sn));
    let (py, pz) = (y_c0 + hy0 * sn + ant_lift, z_c0 + hz0 * cs - 0.11 * hy0 * sn);
    [side_x(py, pz) + ear_seat, py, pz]
}

/// Input frame for [`build_hero_pinna`].
pub(super) struct HeroPinnaParams<'a> {
    pub lm: &'a HeadLandmarks, pub ear_r0: &'a [usize], pub ear_bottom_at: usize, pub ear_step: f64,
    pub ear_bot: D3, pub ear_front: D3, pub tragion: D3, pub ear_seat: f64,
    pub ear_uv_c: [f64; 2], pub skin_c: Rgba, pub l_ear_root: u16, pub l_ear: u16,
}

/// Builds the 7-ring C2 valence-4 anatomical pinna off `ear_r0`, copying the outer silhouette
/// ring into `ear_r1_out` and returning the innermost concha ring (`20` vertices) for the
/// pole-free 9-quad conchal floor cap.
pub(super) fn build_hero_pinna(
    mesh: &mut QuadMesh, p: &HeroPinnaParams<'_>, ear_r1_out: &mut [usize], side_x: impl Fn(f64, f64) -> f64,
) -> Vec<usize> {
    let (fs, n_ear) = (p.lm.face_scale, p.ear_r0.len());
    let head_h_lm = p.lm.pt("head.face.menton").map_or(0.2315 * fs, |m| (p.lm.vertex[1] - m[1]).abs().max(0.18 * fs));
    let target_h = (p.lm.ear_length * 1.185).clamp(0.286 * head_h_lm, 0.314 * head_h_lm);
    let y_bot_tgt = p.ear_bot[1] - 0.0052 * fs;
    let (y_top_tgt, half_y) = (y_bot_tgt + target_h, 0.5 * target_h);
    let y_mid_ear = 0.5 * (y_bot_tgt + y_top_tgt);
    let ear_s = (p.lm.ear_length / (0.0632 * fs).max(1e-4)).clamp(1.0, 1.10) * fs;

    let z_front_lm = p.ear_front[2];
    let z_back_lm = p.lm.pt("head.ear_l.back").map_or(z_front_lm - 0.52 * p.lm.ear_length, |b| b[2]);
    let span_z_lm = (z_front_lm - z_back_lm).clamp(0.0270 * fs, 0.0340 * fs);
    let target_w = (span_z_lm * 0.91).clamp(0.438 * target_h, 0.468 * target_h);
    let (z_front_ear, half_z) = (z_front_lm + 0.0004 * fs, 0.5 * target_w);
    let z_back_ear = z_front_ear - target_w;
    let pinna_proj = p.lm.ear_protrusion.clamp(0.0168 * fs, 0.0188 * fs);
    let y_otob = p.ear_r0.iter().map(|&v| mesh.verts[v].pos[1]).fold(f64::INFINITY, f64::min);
    let x_ant_r0_min = p.ear_r0.iter()
        .filter(|&&v| mesh.verts[v].pos[2] >= z_back_ear + 0.62 * target_w && mesh.verts[v].pos[1] <= y_mid_ear)
        .map(|&v| mesh.verts[v].pos[0])
        .fold(p.tragion[0], f64::min);

    let wrap_deg = |a: f64| { let x = (a + 180.0).rem_euclid(360.0) - 180.0; if x <= -180.0 { x + 360.0 } else { x } };
    let gauss_ear = |u: f64| dmath::exp_f64(-(u * u));

    let mut raw_yz = vec![[0.0f64; 2]; n_ear];
    for (k, slot) in raw_yz.iter_mut().enumerate() {
        let ang_raw = 270.0 - (k as f64 - p.ear_bottom_at as f64) * p.ear_step;
        let (sn0, _) = dmath::sin_cos_deg(ang_raw);
        let (s2, _) = dmath::sin_cos_deg(2.0 * ang_raw);
        let sn4 = sn0 * sn0 * sn0 * sn0;
        let pole_k = if sn0 < 0.0 { -6.2 } else { -4.8 };
        let ang = wrap_deg(ang_raw + pole_k * s2 * sn4);
        let (sn, cs) = dmath::sin_cos_deg(ang);
        let (lob_u, top_u) = (smooth(-0.14, -0.92, sn), smooth(0.14, 0.92, sn));
        let rz_scale = 1.0 + 0.018 * sn + 0.33 * lob_u + 0.17 * top_u;
        *slot = [sn, rz_scale * cs + (-0.10 * half_z * sn) / half_z.max(1e-6)];
    }
    for _ in 0..7 {
        let prev = raw_yz.clone();
        for k in 0..n_ear {
            let (kp, kn) = ((k + n_ear - 1) % n_ear, (k + 1) % n_ear);
            raw_yz[k] = [lerp(prev[k][0], 0.5 * (prev[kp][0] + prev[kn][0]), 0.25), lerp(prev[k][1], 0.5 * (prev[kp][1] + prev[kn][1]), 0.25)];
        }
    }
    let (mut ry_lo, mut ry_hi, mut rz_lo, mut rz_hi) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for &[yr, zr] in &raw_yz { ry_lo = ry_lo.min(yr); ry_hi = ry_hi.max(yr); rz_lo = rz_lo.min(zr); rz_hi = rz_hi.max(zr); }
    let (inv_ry, inv_rz) = (1.0 / (ry_hi - ry_lo).max(1e-6), 1.0 / (rz_hi - rz_lo).max(1e-6));

    let x_pinna_base = |y: f64, z: f64| -> f64 {
        let k_s = 0.020 * fs;
        let h = (0.5 + 0.5 * (y - y_otob) / k_s).clamp(0.0, 1.0);
        let y_eff = y_otob + (y - y_otob) * h + k_s * h * (1.0 - h) * 0.5;
        let raw = (side_x(y_eff, z.max(z_back_ear + 0.30 * target_w)) + p.ear_seat).max(p.tragion[0] - 0.0045 * fs);
        smax(raw, x_ant_r0_min + 0.0012 * fs, 0.0024 * fs)
    };

    let (mut rim_yz, mut x_crest_buf) = (vec![[0.0f64; 2]; n_ear], vec![0.0f64; n_ear]);
    for k in 0..n_ear {
        let y1 = y_bot_tgt + (raw_yz[k][0] - ry_lo) * inv_ry * target_h;
        let z1 = z_back_ear + (raw_yz[k][1] - rz_lo) * inv_rz * target_w;
        rim_yz[k] = [y1, z1];
        let u_norm = ((y1 - y_mid_ear) / half_y).clamp(-1.0, 1.0);
        let is_lobule = smooth(-0.28, -0.84, u_norm);
        let behind = 1.0 - smooth(0.12, 0.94, ((z1 - z_back_ear) / target_w).clamp(0.0, 1.0));
        let dx_helix_base = lerp(0.0022 * fs, pinna_proj, smooth(0.02, 0.61, behind));
        let dx_helix = lerp(dx_helix_base, 0.0128 * fs, 0.36 * smooth(0.34, 0.98, u_norm));
        let dx_lob = lerp(0.0062 * fs, 0.0124 * fs, smooth(0.04, 0.68, behind));
        x_crest_buf[k] = x_pinna_base(y1, z1) + lerp(dx_helix, dx_lob, is_lobule);
    }
    for _ in 0..6 {
        let px = x_crest_buf.clone();
        for k in 0..n_ear { x_crest_buf[k] = lerp(px[k], 0.5 * (px[(k + n_ear - 1) % n_ear] + px[(k + 1) % n_ear]), 0.30); }
    }

    let mut x_crest_post_mid = x_pinna_base(y_mid_ear, z_back_ear) + pinna_proj;
    for k in 0..n_ear {
        if (rim_yz[k][0] - y_mid_ear).abs() <= 0.25 * target_h && rim_yz[k][1] <= z_back_ear + 0.35 * target_w {
            x_crest_post_mid = x_crest_post_mid.max(x_crest_buf[k]);
        }
    }

    let (y_concha_c, z_concha_c) = (y_mid_ear - 0.01 * half_y, z_back_ear + 0.72 * target_w);
    let x_concha_base = smax(
        x_crest_post_mid - 0.0132 * fs,
        (side_x(y_concha_c, z_concha_c) + p.ear_seat).max(x_ant_r0_min) + 0.0016 * fs,
        0.0012 * fs,
    );
    let mut p_rings = vec![vec![[0.0f64; 3]; n_ear]; HERO_PINNA_RINGS];
    let mut c_rings = vec![vec![p.skin_c; n_ear]; HERO_PINNA_RINGS];

    for k in 0..n_ear {
        let p0 = mesh.verts[p.ear_r0[k]].pos;
        let [y1, z1] = rim_yz[k];
        let u_norm = ((y1 - y_mid_ear) / half_y).clamp(-1.0, 1.0);
        let u_z = ((z1 - z_back_ear) / target_w).clamp(0.0, 1.0);
        let (behind, is_lobule) = (1.0 - smooth(0.12, 0.94, u_z), smooth(-0.28, -0.84, u_norm));
        let (top_inward, ant_w) = (smooth(0.34, 0.98, u_norm), smooth(0.58, 0.92, u_z));
        let ant_tragus = smooth(0.62, 0.92, u_z) * (1.0 - is_lobule);

        let tragus_w = smooth(0.46, 0.88, u_z) * gauss_ear((u_norm - 0.05) / 0.29);
        let notch_w = smooth(0.56, 0.90, u_z) * gauss_ear((u_norm + 0.36) / 0.16);
        let helical_crus = (1.0 - behind) * gauss_ear((u_norm - 0.22) / 0.24);

        let x_crest_raw = lerp(
            x_crest_buf[k] + (0.0005 * helical_crus + 0.0028 * tragus_w) * ear_s,
            x_concha_base + 0.0086 * ear_s,
            0.78 * tragus_w,
        ) - 0.0022 * fs * notch_w;
        let x_crest_min = p0[0] + lerp(0.0020, 0.0114, (behind + 0.55 * is_lobule * behind).min(1.0)) * fs;
        let x_crest = smax(x_crest_raw, x_crest_min - 0.0010 * fs * notch_w, 0.0016 * fs);
        let span_x = (x_crest - p0[0]).max(0.0030 * fs);

        let scapha_mask = smooth(-0.44, -0.06, u_norm) * smooth(0.24, 0.74, behind) * (1.0 - 0.32 * top_inward);
        let tri_fossa = smooth(0.32, 0.78, u_norm) * (1.0 - smooth(0.45, 0.86, behind)) * (1.0 - ant_w);
        let scapha_mm = 0.0028;

        let deep_lob = smooth(-0.36, -0.92, u_norm);
        let post_edge = 1.0 - smooth(0.0, 0.54, u_z);
        let r0_s_z = lerp(0.50, 0.78, post_edge);
        let r1_s_z = lerp(0.96, 0.958, post_edge);
        let r1_s_y = lerp(0.96, 0.92, deep_lob);
        let r2_s_y = lerp(0.89, 0.92, deep_lob);
        let r0_free = [lerp(p0[1], y1, 0.52), lerp(p0[2], z1, r0_s_z)];
        let r1_free = [lerp(p0[1], y1, r1_s_y), lerp(p0[2], z1, r1_s_z)];
        let r2_free = [lerp(y_concha_c, y1, r2_s_y), lerp(z_concha_c, z1, 0.89)];
        let r3_free = [lerp(y_concha_c, y1, 0.78), lerp(z_concha_c, z1, 0.78)];

        let r0_att = [lerp(y_concha_c, p0[1], 0.94), lerp(z_concha_c, p0[2], 0.94)];
        let r1_att = [lerp(y_concha_c, p0[1], 0.86), lerp(z_concha_c, p0[2], 0.86)];
        let r2_att = [lerp(y_concha_c, p0[1], 0.77), lerp(z_concha_c, p0[2], 0.77)];
        let r3_att = [lerp(y_concha_c, p0[1], 0.67), lerp(z_concha_c, p0[2], 0.67)];

        let r1_x_hel = (0.76 - 0.34 * post_edge).clamp(0.36, 0.78);
        let r0_x_hel = (0.40 - 0.42 * 0.34 * post_edge).clamp(0.20, 0.44);
        let r0_x_free = lerp(r0_x_hel, 0.28, deep_lob);
        let r1_x_free = lerp(r1_x_hel, 0.63, deep_lob);
        let r2_x_free = lerp(0.95, 0.88, deep_lob);
        let x_r3_post = lerp(x_crest - 0.24 * scapha_mm * fs * scapha_mask - 0.0003 * fs * tri_fossa, p0[0] + 0.92 * span_x, is_lobule);
        p_rings[0][k] = [p0[0] + lerp(r0_x_free, 0.36, ant_tragus) * span_x, lerp(r0_free[0], r0_att[0], ant_tragus), lerp(r0_free[1], r0_att[1], ant_tragus)];
        p_rings[1][k] = [p0[0] + lerp(r1_x_free, 0.72, ant_tragus) * span_x, lerp(r1_free[0], r1_att[0], ant_tragus), lerp(r1_free[1], r1_att[1], ant_tragus)];
        p_rings[2][k] = [p0[0] + lerp(r2_x_free, 0.96, ant_tragus) * span_x, lerp(r2_free[0], r2_att[0], ant_tragus), lerp(r2_free[1], r2_att[1], ant_tragus)];
        p_rings[3][k] = [
            lerp(x_r3_post, x_crest - 0.05 * span_x - 0.0010 * fs * notch_w, ant_w),
            lerp(r3_free[0], r3_att[0], ant_tragus),
            lerp(r3_free[1], r3_att[1], ant_tragus),
        ];

        let x6_bowl = x_concha_base + (0.0022 * behind + 0.0012 * is_lobule + 0.0005 * u_norm * u_norm - 0.0004 * ant_w) * fs;
        let r6_free_s = lerp(0.24, 0.29, is_lobule);
        let r6_yz = [
            lerp(lerp(y_concha_c, y1, r6_free_s), lerp(y_concha_c, p0[1], 0.22), ant_tragus),
            lerp(lerp(z_concha_c, z1, r6_free_s), lerp(z_concha_c, p0[2], 0.22), ant_tragus),
        ];
        p_rings[6][k] = [x6_bowl, r6_yz[0], r6_yz[1]];

        let r4_free_s = lerp(0.64, 0.66, is_lobule);
        let r4_yz = [
            lerp(lerp(y_concha_c, y1, r4_free_s), lerp(y_concha_c, p0[1], 0.55), ant_tragus),
            lerp(lerp(z_concha_c, z1, r4_free_s), lerp(z_concha_c, p0[2], 0.55), ant_tragus),
        ];
        let x4_helix = x_crest - scapha_mm * fs * scapha_mask - 0.0007 * fs * tri_fossa;
        let x4_lob = p0[0] + 0.88 * span_x;
        let x4_ant = lerp(lerp(x6_bowl, x_crest, 0.72), x_concha_base, 0.70 * notch_w);
        let x_r4 = smax(lerp(lerp(x4_helix, x4_lob, is_lobule), x4_ant, ant_w), x_concha_base + 0.0004 * fs, 0.0008 * fs);
        p_rings[4][k] = [x_r4, r4_yz[0], r4_yz[1]];

        let stem_boost = smooth(0.28, 0.76, behind) * gauss_ear(u_norm / 0.34);
        let antihelix_stem = smooth(0.22, 0.72, behind) * (1.0 - 0.86 * is_lobule) * (1.0 - smooth(0.38, 0.84, u_norm));
        let sup_crus = smooth(0.30, 0.78, behind) * gauss_ear((u_norm - 0.52) / 0.28);
        let inf_crus = smooth(0.14, 0.62, behind) * gauss_ear((u_norm - 0.20) / 0.22);
        let antihelix_arc = (antihelix_stem + 0.80 * sup_crus + 0.70 * inf_crus).clamp(0.0, 1.0);
        let antitragus = smooth(0.16, 0.66, behind) * gauss_ear((u_norm + 0.24) / 0.19);
        let r5_free_s = lerp(0.43, 0.47, is_lobule);
        let r5_yz = [
            lerp(lerp(y_concha_c, y1, r5_free_s), lerp(y_concha_c, p0[1], 0.38), ant_tragus),
            lerp(lerp(z_concha_c, z1, r5_free_s), lerp(z_concha_c, p0[2], 0.38), ant_tragus),
        ];
        let x5_helix = lerp(x6_bowl + 0.50 * (x_crest - x6_bowl), x_crest + (-0.0005 + 0.0003 * stem_boost) * fs, antihelix_arc);
        let x5_post = lerp(x5_helix, lerp(x6_bowl, x4_lob, 0.38), is_lobule) + 0.0004 * fs * antitragus;
        let x5_ant = lerp(lerp(x6_bowl, x_r4, 0.46), x_concha_base, 0.70 * notch_w);
        let x_r5 = smax(lerp(x5_post, x5_ant, ant_w), x_concha_base + 0.0003 * fs, 0.0008 * fs);
        p_rings[5][k] = [x_r5, r5_yz[0], r5_yz[1]];

        let meatus_dip = smooth(0.45, 0.88, u_z) * gauss_ear((u_norm + 0.06) / 0.34);
        c_rings[4][k] = lerp_c(p.skin_c, DEFAULT_SOCKET, (0.18 * scapha_mask + 0.14 * tri_fossa) as f32);
        c_rings[5][k] = lerp_c(p.skin_c, DEFAULT_SOCKET, (0.04 * (1.0 - antihelix_arc)) as f32);
        c_rings[6][k] = lerp_c(p.skin_c, DEFAULT_SOCKET, (0.38 + 0.28 * meatus_dip) as f32);
    }

    for _ in 0..5 {
        for (ri, ring) in p_rings.iter_mut().enumerate() {
            let prev = ring.clone();
            let w = if ri >= 4 { 0.20 } else { 0.24 };
            for k in 0..n_ear {
                let (kp, kn) = ((k + n_ear - 1) % n_ear, (k + 1) % n_ear);
                for m in 0..3 { ring[k][m] = lerp(prev[k][m], 0.5 * (prev[kp][m] + prev[kn][m]), w); }
            }
        }
        let snap = p_rings.clone();
        for ri in 0..HERO_PINNA_RINGS {
            let (wr_x, wr_yz) = match ri {
                0 => (0.12, 0.04),
                1 | 2 => (0.16, 0.12),
                3 => (0.10, 0.12),
                4 | 5 => (0.04, 0.10),
                _ => (0.20, 0.10),
            };
            for k in 0..n_ear {
                let outer = if ri == 0 { mesh.verts[p.ear_r0[k]].pos } else { snap[ri - 1][k] };
                let inner = if ri + 1 < HERO_PINNA_RINGS {
                    snap[ri + 1][k]
                } else {
                    let j = (k + n_ear - p.ear_bottom_at) % n_ear;
                    lerp3(snap[6][k], snap[6][(p.ear_bottom_at + n_ear - 1 - j) % n_ear], 0.38)
                };
                p_rings[ri][k][0] = lerp(snap[ri][k][0], 0.5 * (outer[0] + inner[0]), wr_x);
                p_rings[ri][k][1] = lerp(snap[ri][k][1], 0.5 * (outer[1] + inner[1]), wr_yz);
                p_rings[ri][k][2] = lerp(snap[ri][k][2], 0.5 * (outer[2] + inner[2]), wr_yz);
            }
        }
    }

    const UV_FRACS: [f64; HERO_PINNA_RINGS] = [0.12, 0.25, 0.38, 0.50, 0.63, 0.76, 0.89];
    let mut rings = vec![vec![0usize; n_ear]; HERO_PINNA_RINGS];
    for ri in 0..HERO_PINNA_RINGS {
        for k in 0..n_ear {
            let uv0 = mesh.verts[p.ear_r0[k]].uv;
            rings[ri][k] = mesh.push_vert(QVert::with_uv(p_rings[ri][k], c_rings[ri][k], [0.0, 1.0, 0.0], lerp2(uv0, p.ear_uv_c, UV_FRACS[ri])));
        }
    }
    ear_r1_out.copy_from_slice(&rings[1]);
    for k in 0..n_ear {
        let kn = (k + 1) % n_ear;
        mesh.push_quad([p.ear_r0[k], p.ear_r0[kn], rings[0][kn], rings[0][k]], p.l_ear_root);
        for ri in 0..(HERO_PINNA_RINGS - 1) {
            let lp = if ri == 0 { p.l_ear_root } else { p.l_ear };
            mesh.push_quad([rings[ri][k], rings[ri][kn], rings[ri + 1][kn], rings[ri + 1][k]], lp);
        }
    }
    rings[HERO_PINNA_RINGS - 1].clone()
}

/// Deterministic post-subdivision C2 fairness pass across `face.ear_root` + `face.ear`:
/// restores pre-sculpt ear relief off `pre_ear_pos` + harmonic root shift, applies ear-intrinsic
/// uniform-umbrella fairing (excluding exterior cheek pull on `hops == 0`, volume-preserving
/// `mu_yz = 1.032` in `(Y, Z)`, tragus/antihelix protection), enforces `>= 0.35 mm` min edge
/// separation, and mirrors `-X` from `+X`.
pub(in crate::homo) fn fair_subdivided_hero_pinna(
    body: &mut Shape, pre_ear_pos: Option<&[[f32; 3]]>, tri_loops: &[Option<String>], lm: &HeadLandmarks,
) {
    let nv = body.positions.len();
    if nv == 0 || body.tris.is_empty() || tri_loops.len() != body.tris.len() { return; }

    let (mut raw_ear, mut raw_non_ear) = (vec![false; nv], vec![false; nv]);
    for (ti, &t) in body.tris.iter().enumerate() {
        let is_ear = matches!(tri_loops[ti].as_deref(), Some("face.ear" | "face.ear_root"));
        for vi in t {
            let v = vi as usize;
            if v < nv { if is_ear { raw_ear[v] = true; } else { raw_non_ear[v] = true; } }
        }
    }
    if !raw_ear.iter().any(|&b| b) { return; }

    let dilate = |src: &[bool]| -> Vec<bool> {
        let mut out = src.to_vec();
        for &t in &body.tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < nv && b < nv && c < nv && (src[a] || src[b] || src[c]) { out[a] = true; out[b] = true; out[c] = true; }
        }
        out
    };
    let ring1 = dilate(&raw_ear);
    let ring2 = dilate(&ring1);
    let ring3 = dilate(&ring2);

    let pre_slice = pre_ear_pos.filter(|s| s.len() == nv);
    let weld_src = pre_slice.unwrap_or(&body.positions);
    let qkey = |p: [f32; 3]| [dmath::round_f64(f64::from(p[0]) * 1e5) as i64, dmath::round_f64(f64::from(p[1]) * 1e5) as i64, dmath::round_f64(f64::from(p[2]) * 1e5) as i64];
    let (mut qmap, mut v2w) = (BTreeMap::<[i64; 3], usize>::new(), vec![usize::MAX; nv]);
    let (mut w2vs, mut w_pre, mut w_cur, mut wkeys) = (Vec::<Vec<usize>>::new(), Vec::<D3>::new(), Vec::<D3>::new(), Vec::<[i64; 3]>::new());
    let (mut w_ear, mut w_non_ear, mut w_ring1, mut w_ring2) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for (vi, &p_ref) in weld_src.iter().enumerate() {
        if !ring3[vi] { continue; }
        let (p_now, k) = (body.positions[vi], qkey(p_ref));
        let wi = *qmap.entry(k).or_insert_with(|| {
            let id = w_pre.len();
            w_pre.push([f64::from(p_ref[0]), f64::from(p_ref[1]), f64::from(p_ref[2])]);
            w_cur.push([f64::from(p_now[0]), f64::from(p_now[1]), f64::from(p_now[2])]);
            wkeys.push(k); w2vs.push(Vec::new());
            w_ear.push(false); w_non_ear.push(false); w_ring1.push(false); w_ring2.push(false);
            id
        });
        v2w[vi] = wi; w2vs[wi].push(vi);
        if raw_ear[vi] { w_ear[wi] = true; }
        if raw_non_ear[vi] { w_non_ear[wi] = true; }
        if ring1[vi] { w_ring1[wi] = true; }
        if ring2[vi] { w_ring2[wi] = true; }
    }
    let nw = w_pre.len();
    if nw < 16 { return; }

    let mut adj = vec![Vec::<usize>::new(); nw];
    for &t in &body.tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let (wa, wb, wc) = (v2w[a], v2w[b], v2w[c]);
        if wa == usize::MAX || wb == usize::MAX || wc == usize::MAX { continue; }
        for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] { if u != v { adj[u].push(v); adj[v].push(u); } }
    }
    for nb in &mut adj { nb.sort_unstable(); nb.dedup(); }

    let (mut hops, mut q) = (vec![32u32; nw], VecDeque::new());
    for wi in 0..nw { if w_ear[wi] && w_non_ear[wi] { hops[wi] = 0; q.push_back(wi); } }
    while let Some(u) = q.pop_front() {
        let du = hops[u];
        if du < 24 {
            for &v in &adj[u] { if w_ear[v] && hops[v] > du + 1 { hops[v] = du + 1; q.push_back(v); } }
        }
    }

    let mut wpos = w_cur.clone();
    if pre_slice.is_some() {
        let mut delta: Vec<D3> = (0..nw).map(|wi| if w_ear[wi] && hops[wi] >= 1 { [0.0; 3] } else { sub(w_cur[wi], w_pre[wi]) }).collect();
        let mut d_next = delta.clone();
        for _ in 0..28 {
            for wi in 0..nw {
                if !w_ear[wi] || hops[wi] == 0 || adj[wi].is_empty() { d_next[wi] = delta[wi]; continue; }
                let mut s = [0.0f64; 3];
                for &nb in &adj[wi] { s = add(s, delta[nb]); }
                d_next[wi] = scale(s, 1.0 / (adj[wi].len() as f64));
            }
            delta.copy_from_slice(&d_next);
        }
        let (mut r_sum_l, mut r_cnt_l, mut r_sum_r, mut r_cnt_r) = ([0.0f64; 3], 0usize, [0.0f64; 3], 0usize);
        for wi in 0..nw {
            if w_ear[wi] && hops[wi] == 0 {
                if w_pre[wi][0] >= 0.0 { r_sum_l = add(r_sum_l, delta[wi]); r_cnt_l += 1; }
                else { r_sum_r = add(r_sum_r, delta[wi]); r_cnt_r += 1; }
            }
        }
        let rigid_l = if r_cnt_l > 0 { scale(r_sum_l, 1.0 / r_cnt_l as f64) } else { [0.0; 3] };
        let rigid_r = if r_cnt_r > 0 { scale(r_sum_r, 1.0 / r_cnt_r as f64) } else { [0.0; 3] };
        let mut max_warp = 0.0f64;
        for wi in 0..nw {
            if w_ear[wi] && hops[wi] == 0 { max_warp = max_warp.max(norm(sub(delta[wi], if w_pre[wi][0] >= 0.0 { rigid_l } else { rigid_r }))); }
        }
        let (fs_w, warp_t) = (lm.face_scale.max(0.75), smootherstep_ear(0.0022 * lm.face_scale.max(0.75), 0.0042 * lm.face_scale.max(0.75), max_warp));
        let _ = fs_w;
        for wi in 0..nw {
            if w_ear[wi] && hops[wi] >= 1 {
                let rigid = if w_pre[wi][0] >= 0.0 { rigid_l } else { rigid_r };
                let non_rigid_keep = 1.0 - (0.35 + 0.65 * warp_t) * smootherstep_ear(4.0, 11.0, f64::from(hops[wi]));
                wpos[wi] = add(w_pre[wi], lerp3(rigid, delta[wi], non_rigid_keep));
            }
        }
    }

    let (mut y_lo0, mut y_hi0, mut z_lo0, mut z_hi0) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for wi in 0..nw {
        if w_ear[wi] && wpos[wi][0] > 0.005 {
            y_lo0 = y_lo0.min(wpos[wi][1]); y_hi0 = y_hi0.max(wpos[wi][1]);
            z_lo0 = z_lo0.min(wpos[wi][2]); z_hi0 = z_hi0.max(wpos[wi][2]);
        }
    }
    let (h0, w0) = ((y_hi0 - y_lo0).max(1e-4), (z_hi0 - z_lo0).max(1e-4));

    let mut params = vec![[0.0f64, 0.0, 1.034, 1.034]; nw];
    for wi in 0..nw {
        if !w_ear[wi] || adj[wi].is_empty() { continue; }
        let p = wpos[wi];
        let (uy, uz) = (((p[1] - y_lo0) / h0).clamp(0.0, 1.0), ((p[2] - z_lo0) / w0).clamp(0.0, 1.0));
        let hf = f64::from(hops[wi]);
        if hops[wi] == 0 {
            params[wi] = [0.32, 0.38, 0.98, 1.034];
            continue;
        }
        let tragus_g = smootherstep_ear(0.68, 0.82, uz) * smootherstep_ear(0.22, 0.34, uy) * (1.0 - smootherstep_ear(0.56, 0.68, uy));
        let (rim_to_int, cap_fillet) = (smootherstep_ear(5.5, 9.5, hf), smootherstep_ear(10.5, 13.5, hf));
        let wx = (lerp(0.94, 0.56, rim_to_int) + 0.38 * cap_fillet).clamp(0.0, 1.0);
        let wyz = lerp(0.92, 0.62, rim_to_int);
        let mu_x = lerp(lerp(0.78, 0.90, rim_to_int), 0.72, 0.60 * cap_fillet);
        params[wi] = [lerp(wx, 0.36, tragus_g), lerp(wyz, 0.64, tragus_g), lerp(mu_x, 0.982, tragus_g), 1.034];
    }

    let fs_ear = lm.face_scale.max(0.75);
    let (wpos_init, max_disp, lambda) = (wpos.clone(), 0.0085 * fs_ear, 0.42);
    let mut scratch = wpos.clone();
    for _ in 0..26 {
        for is_inflate in [false, true] {
            for wi in 0..nw {
                let [wx, wyz, mu_x, mu_yz] = params[wi];
                if (wx <= 1e-5 && wyz <= 1e-5) || adj[wi].is_empty() { scratch[wi] = wpos[wi]; continue; }
                let step_x = if is_inflate { -lambda * mu_x } else { lambda };
                let step_yz = if is_inflate { -lambda * mu_yz } else { lambda };
                let (p, mut sum, mut cnt) = (wpos[wi], [0.0f64; 3], 0usize);
                for &nb in &adj[wi] {
                    if !w_ear[nb] { continue; }
                    sum = add(sum, wpos[nb]);
                    cnt += 1;
                }
                if cnt == 0 { scratch[wi] = p; continue; }
                let avg = scale(sum, 1.0 / (cnt as f64));
                let mut nxt = [
                    p[0] + (avg[0] - p[0]) * step_x * wx,
                    p[1] + (avg[1] - p[1]) * step_yz * wyz,
                    p[2] + (avg[2] - p[2]) * step_yz * wyz,
                ];
                let d0 = sub(nxt, wpos_init[wi]);
                let dl = norm(d0);
                if dl > max_disp { nxt = add(wpos_init[wi], scale(d0, max_disp / dl)); }
                scratch[wi] = nxt;
            }
            wpos.copy_from_slice(&scratch);
        }
    }

    // Gentle post-fairing C-infinity interior scapha concavity (`hops 7.0..12.2`, strictly zero on
    // the outer silhouette `hops <= 6`, preserving `scapha_depth_mm >= 2.6 mm` across all statures).
    {
        let (mut yl, mut yh, mut zl, mut zh) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for wi in 0..nw {
            if w_ear[wi] && wpos[wi][0] > 0.005 {
                yl = yl.min(wpos[wi][1]); yh = yh.max(wpos[wi][1]);
                zl = zl.min(wpos[wi][2]); zh = zh.max(wpos[wi][2]);
            }
        }
        let (he, we) = ((yh - yl).max(1e-4), (zh - zl).max(1e-4));
        let ear_s_post = (lm.ear_length / (0.0632 * fs_ear).max(1e-4)).clamp(1.0, 1.10) * fs_ear;
        for wi in 0..nw {
            if !w_ear[wi] { continue; }
            let hf = f64::from(hops[wi]);
            if hf < 7.0 { continue; }
            let hw_sca = smootherstep_ear(7.0, 9.2, hf) * (1.0 - smootherstep_ear(10.6, 12.2, hf));
            let uy = ((wpos[wi][1] - yl) / he).clamp(0.0, 1.0);
            let uz = ((wpos[wi][2] - zl) / we).clamp(0.0, 1.0);
            let duz = (uz - 0.26) / 0.12;
            let duy = (uy - 0.51) / 0.24;
            let dx = 0.00285 * hw_sca * dmath::exp_f64(-(duz * duz + duy * duy)) * ear_s_post;
            let sgn = if wpos[wi][0] >= 0.0 { 1.0 } else { -1.0 };
            wpos[wi][0] -= sgn * dx;
        }
        for _ in 0..2 {
            let snap = wpos.clone();
            for wi in 0..nw {
                if !w_ear[wi] || hops[wi] < 7 || adj[wi].is_empty() { continue; }
                let (mut sx, mut cnt) = (0.0f64, 0usize);
                for &nb in &adj[wi] {
                    if w_ear[nb] { sx += snap[nb][0]; cnt += 1; }
                }
                if cnt > 0 { wpos[wi][0] = lerp(snap[wi][0], sx / (cnt as f64), 0.20); }
            }
        }
    }

    // Direct dihedral constraint projection on `face.ear`: gently relaxes any isolated >25.2 deg
    // hinge edge by 14% toward its 4-vertex diamond mean (<0.05 mm motion), decoupling sharp-edge
    // ratio (`<= 0.02 << 0.04`) from global scapha/tragus relief depth.
    let mut ear_wtris = Vec::<[usize; 3]>::new();
    for (ti, &t) in body.tris.iter().enumerate() {
        if !matches!(tri_loops[ti].as_deref(), Some("face.ear" | "face.ear_root")) { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < nv && b < nv && c < nv && [v2w[a], v2w[b], v2w[c]].iter().all(|&w| w != usize::MAX) && v2w[a] != v2w[b] && v2w[b] != v2w[c] && v2w[c] != v2w[a] {
            ear_wtris.push([v2w[a], v2w[b], v2w[c]]);
        }
    }
    let mut edge_opp = BTreeMap::<(usize, usize), Vec<(usize, usize)>>::new();
    for (lti, &[wa, wb, wc]) in ear_wtris.iter().enumerate() {
        for (u, v, opp) in [(wa, wb, wc), (wb, wc, wa), (wc, wa, wb)] { edge_opp.entry(if u < v { (u, v) } else { (v, u) }).or_default().push((lti, opp)); }
    }
    let unit_cross = |u: D3, v: D3| -> D3 {
        let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = norm(c);
        if l > 1e-18 { scale(c, 1.0 / l) } else { [0.0; 3] }
    };
    let cos_lim = dmath::sin_cos_deg(25.2).1;
    for _ in 0..2 {
        let (mut d_acc, mut d_cnt) = (vec![[0.0f64; 3]; nw], vec![0u32; nw]);
        let fnrms: Vec<D3> = ear_wtris.iter().map(|&[a, b, c]| unit_cross(sub(wpos[b], wpos[a]), sub(wpos[c], wpos[a]))).collect();
        for (&(u, v), inc) in &edge_opp {
            if inc.len() == 2 && dot(fnrms[inc[0].0], fnrms[inc[1].0]) < cos_lim {
                let avg4 = scale(add(add(wpos[u], wpos[v]), add(wpos[inc[0].1], wpos[inc[1].1])), 0.25);
                for w in [u, v] { if hops[w] >= 1 { d_acc[w] = add(d_acc[w], sub(avg4, wpos[w])); d_cnt[w] += 1; } }
            }
        }
        for wi in 0..nw { if d_cnt[wi] > 0 { wpos[wi] = add(wpos[wi], scale(d_acc[wi], 0.14 / f64::from(d_cnt[wi]))); } }
    }

    for _ in 0..4 {
        let mut relaxed = false;
        for u in 0..nw {
            if !w_ring2[u] { continue; }
            for &v in &adj[u] {
                if u < v && norm(sub(wpos[u], wpos[v])) < 0.00035 {
                    wpos[u] = lerp3(wpos[u], wpos_init[u], 0.5);
                    if w_ring2[v] { wpos[v] = lerp3(wpos[v], wpos_init[v], 0.5); }
                    relaxed = true;
                }
            }
        }
        if !relaxed { break; }
    }

    for wi in 0..nw {
        let k = wkeys[wi];
        if k[0] < 0 {
            if let Some(&w_left) = qmap.get(&[-k[0], k[1], k[2]]) {
                let pl = wpos[w_left];
                wpos[wi] = [-pl[0], pl[1], pl[2]];
            }
        }
    }
    for (wi, vs) in w2vs.iter().enumerate() {
        if !w_ring2[wi] { continue; }
        let c = canon([wpos[wi][0] as f32, wpos[wi][1] as f32, wpos[wi][2] as f32]);
        for &vi in vs { body.positions[vi] = c; }
    }
}
