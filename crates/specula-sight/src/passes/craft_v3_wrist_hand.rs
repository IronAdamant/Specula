//! Superhuman Sight v3 Sensor V3-5: Wrist Seam (`"limb.forearm"` <-> `"hand.palm"`) & Dorsal
//! Hand Metacarpal Tendon Contrast in SE(3)- & Scale-Invariant `HandFrame` Space (`craft_v3_wrist_hand`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, zero `unsafe`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_joint_map, synced_socket_map, AnatomicalFrame};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{
    build_tri_loop_map, compute_vertex_normals, round_n, tri_semantic_classes,
};
use crate::passes::quad_topology::weld_positions_eps;
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};

/// V3-5 report: `"limb.forearm"` <-> `"hand.palm"` wrist UV/normal seam continuity and
/// 3D `HandFrame` dorsal metacarpal extensor tendon ridge-vs-valley contrast.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WristDorsalHandV3Report {
    pub space: MeasureSpace,
    pub side: String,
    pub wrist_boundary_verts: usize,
    pub wrist_uv_jump: f32,
    pub wrist_normal_jump_deg: f32,
    pub dorsal_sample_count: usize,
    pub dorsal_longitudinal_coherence: f32,
    pub metacarpal_ridge_valley_contrast: f32,
    pub hotspots: Vec<SightHotspot>,
    pub passed_wrist_seam_gate: bool,
    pub passed_dorsal_tendon_gate: bool,
    pub passed_v3_5_gate: bool,
}

impl WristDorsalHandV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("side", Json::from(self.side.as_str())),
            ("wrist_boundary_verts", Json::from(self.wrist_boundary_verts)),
            ("wrist_uv_jump", Json::from(round_n(self.wrist_uv_jump, 10000.0))),
            ("wrist_normal_jump_deg", Json::from(round_n(self.wrist_normal_jump_deg, 100.0))),
            ("dorsal_sample_count", Json::from(self.dorsal_sample_count)),
            ("dorsal_longitudinal_coherence", Json::from(round_n(self.dorsal_longitudinal_coherence, 1000.0))),
            ("metacarpal_ridge_valley_contrast", Json::from(round_n(self.metacarpal_ridge_valley_contrast, 1000.0))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed_wrist_seam_gate", Json::from(self.passed_wrist_seam_gate)),
            ("passed_dorsal_tendon_gate", Json::from(self.passed_dorsal_tendon_gate)),
            ("passed_v3_5_gate", Json::from(self.passed_v3_5_gate)),
        ])
    }
}

/// Runs V3-5 Wrist Seam (`"limb.forearm"` <-> `"hand.palm"`) and 3D `HandFrame` Dorsal Hand
/// Metacarpal Tendon Contrast audit on `side` (`"l"` or `"r"`).
pub fn audit_wrist_dorsal_hand_v3(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    side: &str,
) -> WristDorsalHandV3Report {
    let s = if side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right") { "r" } else { "l" };
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if rest_pos.is_empty() || tris.is_empty() {
        return WristDorsalHandV3Report { side: s.into(), ..WristDorsalHandV3Report::default() };
    }
    let tri_cls = tri_semantic_classes(asset, tris.len());
    let tri_loop = build_tri_loop_map(asset, tris.len());
    let (wrist_boundary_verts, wrist_uv_jump, wrist_normal_jump_deg, seam_uv_hit, seam_nrm_hit) =
        measure_wrist_seam(asset, rest_pos, tris, &tri_cls, &tri_loop, s);
    let (dorsal_sample_count, dorsal_longitudinal_coherence, metacarpal_ridge_valley_contrast) =
        measure_dorsal_tendon_contrast(asset, rest_pos, tris, &tri_cls, s);

    let passed_wrist_seam_gate = wrist_boundary_verts > 0 && wrist_uv_jump <= 0.005 && wrist_normal_jump_deg <= 6.0;
    let passed_dorsal_tendon_gate =
        dorsal_longitudinal_coherence >= 0.45 && metacarpal_ridge_valley_contrast >= 0.015;

    let mut hotspots = Vec::new();
    let fallback_pos = seam_nrm_hit.as_ref().or(seam_uv_hit.as_ref()).map_or([0.0; 3], |(pos, _)| *pos);
    if let Some((pos, verts)) = seam_uv_hit.filter(|_| wrist_uv_jump > 0.005) {
        hotspots.push(
            SightHotspot::new("wrist_uv_jump", wrist_uv_jump - 0.005, "ratio", pos, format!("hand_{s}"))
                .with_loop_tag("limb.forearm")
                .with_verts(verts),
        );
    }
    if let Some((pos, verts)) = seam_nrm_hit.filter(|_| wrist_normal_jump_deg > 6.0) {
        hotspots.push(
            SightHotspot::new("wrist_normal_jump", wrist_normal_jump_deg - 6.0, "deg", pos, format!("hand_{s}"))
                .with_loop_tag("limb.forearm")
                .with_verts(verts),
        );
    }
    if !passed_dorsal_tendon_gate {
        hotspots.push(SightHotspot::new("dorsal_tendon", metacarpal_ridge_valley_contrast - 0.015, "ratio", fallback_pos, format!("hand_{s}")));
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());

    WristDorsalHandV3Report {
        space: MeasureSpace::Rest,
        side: s.into(),
        wrist_boundary_verts,
        wrist_uv_jump,
        wrist_normal_jump_deg,
        dorsal_sample_count,
        dorsal_longitudinal_coherence,
        metacarpal_ridge_valley_contrast,
        hotspots,
        passed_wrist_seam_gate,
        passed_dorsal_tendon_gate,
        passed_v3_5_gate: passed_wrist_seam_gate && passed_dorsal_tendon_gate,
    }
}

type SeamHit = Option<([f32; 3], Vec<u32>)>;

fn measure_wrist_seam(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    tri_loop: &[Option<String>],
    side: &str,
) -> (usize, f32, f32, SeamHit, SeamHit) {
    let body_frame = AnatomicalFrame::from_whole_body(asset, pos);
    let weld_eps = (1e-4 * body_frame.scale.body_scale()).max(1e-6);
    let (v2w, wpos) = weld_positions_eps(pos, f64::from(weld_eps));
    let (mut forearm_ws, mut palm_ws) = (BTreeMap::<usize, Vec<usize>>::new(), BTreeMap::<usize, Vec<usize>>::new());
    let side_ok = |p: [f32; 3]| {
        let lx = body_frame.to_local(p)[0];
        if side == "l" { lx > 0.0 } else { lx < 0.0 }
    };

    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let target = match tri_loop[ti].as_deref() {
            Some("limb.forearm") => &mut forearm_ws,
            Some("hand.palm") => &mut palm_ws,
            _ => continue,
        };
        for &vi in &t {
            let v = vi as usize;
            if let Some(Some(w)) = v2w.get(v) {
                if side_ok(wpos[*w]) {
                    let list = target.entry(*w).or_default();
                    if !list.contains(&v) { list.push(v); }
                }
            }
        }
    }

    let uvs = asset.geometry.uv_channels.first().map(Vec::as_slice).unwrap_or(&[]);
    let nrms = &asset.geometry.normals;
    let (mut boundary_verts, mut max_uv_jump, mut max_nrm_deg) = (0usize, 0.0f32, 0.0f32);
    let (mut uv_hit, mut nrm_hit): (SeamHit, SeamHit) = (None, None);

    for (&w, fa_vs) in &forearm_ws {
        let Some(pl_vs) = palm_ws.get(&w) else { continue };
        boundary_verts += 1;
        let (mut best_uv, mut best_uv_pair) = (f32::INFINITY, [0u32; 2]);
        let (mut best_nrm, mut best_nrm_pair) = (f32::INFINITY, [0u32; 2]);
        for &va in fa_vs {
            for &vb in pl_vs {
                if let (Some(&ua), Some(&ub)) = (uvs.get(va), uvs.get(vb)) {
                    let raw_du = (ua[0] - ub[0]).abs().rem_euclid(1.0);
                    let du = raw_du.min(1.0 - raw_du);
                    let dv = (ua[1] - ub[1]).abs();
                    let d = (du * du + dv * dv).sqrt();
                    if d < best_uv { best_uv = d; best_uv_pair = [va as u32, vb as u32]; }
                }
                if let (Some(&na), Some(&nb)) = (nrms.get(va), nrms.get(vb)) {
                    let d = math3::dot(math3::normalize(na), math3::normalize(nb)).clamp(-1.0, 1.0);
                    let deg = dmath::acos(d) * (180.0 / core::f32::consts::PI);
                    if deg < best_nrm { best_nrm = deg; best_nrm_pair = [va as u32, vb as u32]; }
                }
            }
        }
        if best_uv.is_finite() && best_uv > max_uv_jump { max_uv_jump = best_uv; uv_hit = Some((wpos[w], best_uv_pair.to_vec())); }
        if best_nrm.is_finite() && best_nrm > max_nrm_deg { max_nrm_deg = best_nrm; nrm_hit = Some((wpos[w], best_nrm_pair.to_vec())); }
    }
    (boundary_verts, max_uv_jump, max_nrm_deg, uv_hit, nrm_hit)
}

/// Evaluates 4-ray transverse extensor tendon ridge-vs-valley contrast and longitudinal coherence
/// on a `rows_along × cols_across` dorsal hand signal grid (`rows >= 3`, `cols >= 16`).
pub fn measure_dorsal_grid_tendon_contrast(grid: &[Vec<f32>]) -> (f32, f32) {
    let rows = grid.len();
    let cols = grid.first().map_or(0, Vec::len);
    if rows < 3 || cols < 16 { return (0.0, 0.0); }

    let col_mean: Vec<f32> = (0..cols)
        .map(|c| (0..rows).map(|r| grid[r][c]).sum::<f32>() / rows as f32)
        .collect();
    let g_mean = col_mean.iter().sum::<f32>() / cols as f32;
    let var_profile = col_mean.iter().map(|&v| (v - g_mean) * (v - g_mean)).sum::<f32>() / cols as f32;
    let mut row_var_sum = 0.0f32;
    for row in grid {
        let rm = row.iter().sum::<f32>() / cols as f32;
        row_var_sum += row.iter().map(|&v| (v - rm) * (v - rm)).sum::<f32>() / cols as f32;
    }
    let mean_row_var = row_var_sum / rows as f32;
    let coherence = if mean_row_var > 1e-8 { (var_profile / mean_row_var).clamp(0.0, 1.0) } else { 0.0 };

    let sample_band = |u0: f32, u1: f32| -> f32 {
        let c0 = (dmath::floor(u0 * cols as f32) as usize).min(cols - 1);
        let c1 = (dmath::ceil(u1 * cols as f32) as usize).clamp(c0 + 1, cols);
        col_mean[c0..c1].iter().sum::<f32>() / (c1 - c0) as f32
    };
    let ridges = 0.25 * (
        sample_band(0.09, 0.19) + sample_band(0.33, 0.43)
            + sample_band(0.57, 0.67) + sample_band(0.81, 0.91)
    );
    let valleys = (sample_band(0.21, 0.31) + sample_band(0.45, 0.55) + sample_band(0.69, 0.79)) / 3.0;
    (coherence, (ridges - valleys).max(0.0) * coherence)
}

fn measure_dorsal_tendon_contrast(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    side: &str,
) -> (usize, f32, f32) {
    let jts = synced_joint_map(asset, pos);
    let lm = synced_socket_map(asset, pos);
    let jpt = |names: &[String]| {
        names.iter().find_map(|n| jts.get(n).copied().or_else(|| lm.get(&format!("bone.{n}")).copied()))
    };
    let (Some(wrist), Some(i1), Some(m1), Some(p1)) = (
        jpt(&[format!("hand_{side}"), format!("wrist_{side}")]),
        jpt(&[format!("index_1_{side}"), format!("finger_index_1_{side}")]),
        jpt(&[format!("middle_1_{side}"), format!("finger_middle_1_{side}")]),
        jpt(&[format!("pinky_1_{side}"), format!("little_1_{side}"), format!("finger_pinky_1_{side}")]),
    ) else { return (0, 0.0, 0.0) };

    let palm_len = math3::length(math3::sub(m1, wrist)).max(1e-4);
    let ax = math3::scale(math3::sub(m1, wrist), 1.0 / palm_len);
    let rad_raw = math3::sub(i1, p1);
    let rad = math3::normalize(math3::sub(rad_raw, math3::scale(ax, math3::dot(rad_raw, ax))));
    let palm_w = math3::length(rad_raw).max(1e-4);
    let palmar = math3::normalize(if side == "l" { math3::cross(ax, rad) } else { math3::cross(rad, ax) });
    let dorsal = math3::scale(palmar, -1.0);

    let nrms = compute_vertex_normals(pos, tris);
    let uvs = asset.geometry.uv_channels.first().map(Vec::as_slice).unwrap_or(&[]);
    let skin_tex = asset.geometry.submeshes.iter().find_map(|sm| {
        let mat = asset.materials.get(sm.material_index)?;
        if classify_semantic_submesh(&sm.name, &mat.name) != SemanticClass::Skin { return None; }
        asset.textures.get(mat.base_color_texture?).filter(|t| !t.rgba8.is_empty() && t.width > 0 && t.height > 0)
    });

    const ROWS: usize = 8;
    const COLS: usize = 32;
    let (mut sum_g, mut cnt_g, mut samples) = (vec![vec![0.0f64; COLS]; ROWS], vec![vec![0usize; COLS]; ROWS], 0usize);
    let has_hand_uv = !uvs.is_empty() && uvs.iter().any(|u| (0.048..=0.102).contains(&u[1]));

    let mut record = |p: [f32; 3], n: [f32; 3], uv: [f32; 2]| {
        if math3::dot(n, dorsal) <= 0.25 || (has_hand_uv && !(0.048..=0.102).contains(&uv[1])) { return; }
        let d_w = math3::sub(p, wrist);
        let along = math3::dot(d_w, ax) / palm_len;
        if !(0.22..=0.88).contains(&along) { return; }
        let across = math3::dot(math3::sub(p, p1), rad) / palm_w;
        if !(-0.08..=1.08).contains(&across) { return; }
        let r = (dmath::floor(((along - 0.22) / 0.66) * ROWS as f32) as usize).min(ROWS - 1);
        let c = (dmath::floor(((across + 0.08) / 1.16) * COLS as f32) as usize).min(COLS - 1);
        let sig = if let Some(tex) = skin_tex {
            let tx = (dmath::floor(uv[0].rem_euclid(1.0) * tex.width as f32) as usize).min(tex.width as usize - 1);
            let ty = (dmath::floor(uv[1].rem_euclid(1.0) * tex.height as f32) as usize).min(tex.height as usize - 1);
            let o = (ty * tex.width as usize + tx) * 4;
            (0.2126 * tex.rgba8[o] as f32 + 0.7152 * tex.rgba8[o + 1] as f32 + 0.0722 * tex.rgba8[o + 2] as f32) / 255.0
        } else {
            (math3::dot(d_w, dorsal) / palm_len) * 9.5
        };
        sum_g[r][c] += f64::from(sig);
        cnt_g[r][c] += 1;
        samples += 1;
    };

    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let (ia, ib, ic) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if ia >= pos.len() || ib >= pos.len() || ic >= pos.len() { continue; }
        let (pa, pb, pc) = (pos[ia], pos[ib], pos[ic]);
        let ctr = math3::scale(math3::add(math3::add(pa, pb), pc), 1.0 / 3.0);
        if math3::length(math3::sub(ctr, wrist)) > palm_len * 1.45 { continue; }
        let (na, nb, nc) = (nrms[ia], nrms[ib], nrms[ic]);
        let (ua, ub, uc) = (uvs.get(ia).copied().unwrap_or([0.0; 2]), uvs.get(ib).copied().unwrap_or([0.0; 2]), uvs.get(ic).copied().unwrap_or([0.0; 2]));
        for su in 0..=4u32 {
            for sv in 0..=(4 - su) {
                let (w0, w1) = (su as f32 * 0.25, sv as f32 * 0.25);
                let w2 = 1.0 - w0 - w1;
                record(
                    [0, 1, 2].map(|k| w0 * pa[k] + w1 * pb[k] + w2 * pc[k]),
                    math3::normalize([0, 1, 2].map(|k| w0 * na[k] + w1 * nb[k] + w2 * nc[k])),
                    [w0 * ua[0] + w1 * ub[0] + w2 * uc[0], w0 * ua[1] + w1 * ub[1] + w2 * uc[1]],
                );
            }
        }
    }

    if samples < 32 { return (samples, 0.0, 0.0); }
    let mut grid = vec![vec![0.0f32; COLS]; ROWS];
    let (mut g_sum, mut g_n) = (0.0f64, 0usize);
    for r in 0..ROWS {
        for c in 0..COLS {
            if cnt_g[r][c] > 0 {
                let v = (sum_g[r][c] / cnt_g[r][c] as f64) as f32;
                grid[r][c] = v;
                g_sum += f64::from(v);
                g_n += 1;
            }
        }
    }
    let fill = if g_n > 0 { (g_sum / g_n as f64) as f32 } else { 0.0 };
    for r in 0..ROWS { for c in 0..COLS { if cnt_g[r][c] == 0 { grid[r][c] = fill; } } }
    let (coherence, contrast) = measure_dorsal_grid_tendon_contrast(&grid);
    (samples, coherence, contrast)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_5_negative_control_rejects_isotropic_noise_as_dorsal_tendons() {
        let (rows, cols) = (8usize, 32usize);
        let mut rng = 0x1234_5678_9ABC_DEF1_u64;
        let mut noise = vec![vec![0.0f32; cols]; rows];
        for row in &mut noise {
            for cell in row {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let u = ((rng >> 33) as f32) / (u32::MAX as f32 * 0.5);
                *cell = 0.50 + (u - 0.5) * 0.35;
            }
        }
        let (noise_coh, noise_ctr) = measure_dorsal_grid_tendon_contrast(&noise);
        assert!(noise_coh < 0.35 || noise_ctr < 0.015, "V3-5 MUST reject isotropic noise: coh={noise_coh:.3} ctr={noise_ctr:.4}");

        let mut tendons = vec![vec![0.50f32; cols]; rows];
        for row in &mut tendons {
            for (c, cell) in row.iter_mut().enumerate() {
                let u = (c as f32 + 0.5) / cols as f32;
                let ridge = [0.14f32, 0.38, 0.62, 0.86].iter()
                    .map(|&mu| { let d = (u - mu) / 0.045; dmath::exp(-0.5 * d * d) }).fold(0.0f32, f32::max);
                let valley = [0.26f32, 0.50, 0.74].iter()
                    .map(|&mu| { let d = (u - mu) / 0.045; dmath::exp(-0.5 * d * d) }).fold(0.0f32, f32::max);
                *cell = 0.52 + 0.055 * ridge - 0.040 * valley;
            }
        }
        let (tend_coh, tend_ctr) = measure_dorsal_grid_tendon_contrast(&tendons);
        assert!(tend_coh >= 0.90 && tend_ctr >= 0.05, "coherent tendons must pass: coh={tend_coh:.3} ctr={tend_ctr:.4}");
    }
}
