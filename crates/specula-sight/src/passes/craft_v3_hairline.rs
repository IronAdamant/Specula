//! Superhuman Sight v3 Sensor V3-2: Visual Hairline & Nape Contour (`craft_v3_hairline`),
//! evaluated in [`AnatomicalFrame::from_head`] with dimensionless `hairline / upper_third` ratios.
//!
//! Reads canonical `head.hair.trichion` (with anatomical fallback on baseline) to measure 3D
//! frontal card-tip height above glabella (`frontal_card_tip / upper_third in [0.84, 1.10]`),
//! rendered 50%-opacity visual hairline elevation relative to trichion (`[-0.075, 0.190] * upper_third`),
//! temple baby-hair transition width (`>= 0.090 * upper_third`), posterior nape thickness step
//! (`<= 0.056 * upper_third`), and frontal burial (`<= 0.5%`), while reporting real `*_mm` fields.

use std::collections::BTreeMap;

use specula_asset_ir::{AlphaModeIR, AssetIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_socket_map, AnatomicalFrame, REF_UPPER_THIRD_M};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{
    canonical_trichion, compute_vertex_normals, rasterize_semantic_alpha, round_n,
    tri_semantic_classes, SpatialSkinGrid,
};
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};
use crate::raster::{Camera, Projection};

/// V3-2 report: 3D card-tip hairline, rendered 50%-opacity visual hairline, temple baby-hair
/// transition band, posterior nape thickness step, and frontal hair burial.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HairlineNapeV3Report {
    pub space: MeasureSpace,
    pub trichion_from_socket: bool,
    pub frontal_card_tip_mm: f32,
    pub visual_hairline_rel_trichion_mm: f32,
    pub baby_hair_band_mm: f32,
    pub nape_step_mm: f32,
    pub front_bur_pct: f32,
    pub hotspots: Vec<SightHotspot>,
    pub passed_v3_2_gate: bool,
}

impl HairlineNapeV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("trichion_from_socket", Json::from(self.trichion_from_socket)),
            ("frontal_card_tip_mm", Json::from(round_n(self.frontal_card_tip_mm, 100.0))),
            ("visual_hairline_rel_trichion_mm", Json::from(round_n(self.visual_hairline_rel_trichion_mm, 100.0))),
            ("baby_hair_band_mm", Json::from(round_n(self.baby_hair_band_mm, 100.0))),
            ("nape_step_mm", Json::from(round_n(self.nape_step_mm, 100.0))),
            ("front_bur_pct", Json::from(round_n(self.front_bur_pct, 100.0))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed_v3_2_gate", Json::from(self.passed_v3_2_gate)),
        ])
    }
}

/// Runs V3-2 Visual Hairline & Nape Contour audit on `world_posed_pos` in [`AnatomicalFrame::from_head`].
pub fn audit_hairline_nape_v3(asset: &AssetIR, world_posed_pos: &[[f32; 3]]) -> HairlineNapeV3Report {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if world_posed_pos.is_empty() || tris.is_empty() {
        return HairlineNapeV3Report::default();
    }
    let frame = AnatomicalFrame::from_head(asset, world_posed_pos);
    let lm_local = frame.map_landmarks(&synced_socket_map(asset, world_posed_pos));
    let Some((trich_local, trichion_from_socket)) = canonical_trichion(&lm_local) else {
        return HairlineNapeV3Report::default();
    };
    let s_h = frame.scale.head_scale().max(1e-4);
    let glab_local = lm_local
        .get("head.face.glabella")
        .copied()
        .unwrap_or([trich_local[0], trich_local[1] - 0.052 * s_h, trich_local[2] + 0.008 * s_h]);
    let upper_third_m = dmath::hypot(trich_local[1] - glab_local[1], trich_local[2] - glab_local[2]).max(1e-4);
    let s_ut = (upper_third_m / REF_UPPER_THIRD_M).max(1e-4);
    let inv_s = 1.0 / s_ut;
    let to_world = |cp: [f32; 3]| frame.to_world(math3::scale(cp, s_ut));

    let posed_pos: Vec<[f32; 3]> = world_posed_pos
        .iter()
        .map(|&p| math3::scale(frame.to_local(p), inv_s))
        .collect();
    let lm: BTreeMap<String, [f32; 3]> = lm_local
        .into_iter()
        .map(|(k, v)| (k, math3::scale(v, inv_s)))
        .collect();
    let trichion = math3::scale(trich_local, inv_s);
    let glab = math3::scale(glab_local, inv_s);
    let vertex = lm.get("head.vertex").copied().unwrap_or([trichion[0], trichion[1] + 0.072, trichion[2] - 0.06]);
    let head_cz = lm.get("head.face.tragion_l").map_or(glab[2] - 0.090, |t| t[2]);

    let tri_cls = tri_semantic_classes(asset, tris.len());
    let skin_grid = build_head_skin_grid(&posed_pos, tris, &tri_cls, glab[1] - 0.16, vertex[1] + 0.04);

    let mut is_hair_v = vec![false; posed_pos.len()];
    let mut is_opaque_hair_v = vec![false; posed_pos.len()];
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index);
        let sn = sm.name.to_ascii_lowercase();
        let mn = mat.map_or("", |m| m.name.as_str()).to_ascii_lowercase();
        if classify_semantic_submesh(&sn, &mn) != SemanticClass::Hair { continue; }
        let is_opaque = matches!(mat.map(|m| m.alpha_mode), None | Some(AlphaModeIR::Opaque))
            && mat.map_or(1.0, |m| m.base_color_factor[3]) >= 0.5;
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
        for &vi in &asset.geometry.indices[s..e] {
            let v = vi as usize;
            if v < posed_pos.len() {
                is_hair_v[v] = true;
                if is_opaque { is_opaque_hair_v[v] = true; }
            }
        }
    }

    let mut lowest_front_tip: Option<[f32; 3]> = None;
    let (mut front_tot, mut front_bur) = (0usize, 0usize);
    let mut worst_bur: Option<(usize, f32)> = None;
    let mut nape_pts: Vec<(usize, [f32; 3])> = Vec::new();
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Hair { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= posed_pos.len() || b >= posed_pos.len() || c >= posed_pos.len() { continue; }
        let pts = [posed_pos[a], posed_pos[b], posed_pos[c]];
        for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
            let (p0, p1) = (pts[i], pts[j]);
            if (p0[0] <= 0.0 && p1[0] >= 0.0) || (p1[0] <= 0.0 && p0[0] >= 0.0) {
                let denom = p1[0] - p0[0];
                let u = if denom.abs() > 1e-6 { (-p0[0] / denom).clamp(0.0, 1.0) } else { 0.5 };
                let pm = math3::add(p0, math3::scale(math3::sub(p1, p0), u));
                if pm[2] > head_cz + 0.015 && pm[1] >= glab[1] + 0.015
                    && lowest_front_tip.is_none_or(|cur| pm[1] < cur[1])
                {
                    lowest_front_tip = Some(pm);
                }
            }
        }
    }
    for (vi, &p) in posed_pos.iter().enumerate() {
        if !is_hair_v[vi] { continue; }
        if p[2] > head_cz + 0.015 && p[1] >= glab[1] + 0.015 {
            if p[0].abs() <= 0.028 && lowest_front_tip.is_none_or(|cur| p[1] < cur[1]) {
                lowest_front_tip = Some(p);
            }
            if p[0].abs() <= 0.055 {
                front_tot += 1;
                if let Some(sc) = skin_grid.signed_clear_mm(p) {
                    if sc < -0.5 {
                        front_bur += 1;
                        if worst_bur.is_none_or(|(_, cur)| sc < cur) { worst_bur = Some((vi, sc)); }
                    }
                }
            }
        }
        if p[2] < head_cz - 0.025 && p[0].abs() <= 0.065 && p[1] <= glab[1] + 0.02 {
            nape_pts.push((vi, p));
        }
    }
    let tip_canon_mm = lowest_front_tip.map_or(0.0, |tip| dmath::hypot(tip[1] - glab[1], tip[2] - glab[2]) * 1000.0);
    let frontal_card_tip_mm = tip_canon_mm * s_ut;
    let front_bur_pct = if front_tot > 0 { (front_bur as f32 / front_tot as f32) * 100.0 } else { 0.0 };

    let half_h = ((vertex[1] - glab[1]) * 0.72).clamp(0.075, 0.14);
    let cam_cy = 0.5 * (glab[1] + vertex[1]) + 0.005;
    let cam = Camera::look_at(
        [glab[0], cam_cy, glab[2] + 0.45],
        [glab[0], cam_cy, head_cz],
        [0.0, 1.0, 0.0],
        Projection::Ortho { half_height: half_h, near: 0.05, far: 2.0 },
    );
    let (rw, rh) = (256u32, 256u32);
    let rast = rasterize_semantic_alpha(
        asset, &posed_pos, &cam, rw, rh,
        |_, _, c| c == SemanticClass::Skin,
        |_, _, c| c == SemanticClass::Hair,
    );
    let px_to_y = |py: usize| cam_cy + half_h * (1.0 - 2.0 * ((py as f32 + 0.5) / rh as f32));
    let px_to_x = |px: usize| glab[0] + half_h * (2.0 * ((px as f32 + 0.5) / rw as f32) - 1.0);

    let (mut vis50_ys, mut band_widths) = (Vec::new(), Vec::new());
    for px in 0..(rw as usize) {
        let ax = (px_to_x(px) - glab[0]).abs();
        if ax > 0.052 { continue; }
        let (mut lowest_50, mut lowest_80, mut lowest_10) = (None, None, None);
        for py in 0..(rh as usize) {
            if px_to_y(py) < glab[1] + 0.008 { break; }
            let idx = py * (rw as usize) + px;
            if rast.solid_class[idx] != SemanticClass::Skin && rast.overlay_opacity[idx] < 0.05 { continue; }
            let op = rast.overlay_opacity[idx];
            if op >= 0.80 { lowest_80 = Some(py); }
            if op >= 0.50 { lowest_50 = Some(py); }
            if op >= 0.10 { lowest_10 = Some(py); }
        }
        if ax <= 0.026 {
            if let Some(py50) = lowest_50 { vis50_ys.push(px_to_y(py50)); }
        }
        if let (Some(py80), Some(py10)) = (lowest_80, lowest_10) {
            if py10 >= py80 { band_widths.push((px_to_y(py80) - px_to_y(py10)).max(0.0) * 1000.0); }
        }
    }
    let vis_canon_mm = if !vis50_ys.is_empty() {
        vis50_ys.sort_by(|a, b| a.total_cmp(b));
        (vis50_ys[vis50_ys.len() / 2] - trichion[1]) * 1000.0
    } else {
        99.0
    };
    let baby_canon_mm = if !band_widths.is_empty() {
        band_widths.sort_by(|a, b| a.total_cmp(b));
        band_widths[band_widths.len() / 2]
    } else {
        0.0
    };

    let mut worst_nape: Option<(usize, f32)> = None;
    let nape_canon_mm = if !nape_pts.is_empty() {
        let min_y = nape_pts.iter().map(|(_, p)| p[1]).fold(f32::INFINITY, f32::min);
        let mut clears: Vec<(f32, usize)> = nape_pts
            .iter()
            .filter(|(_, p)| p[1] <= min_y + 0.012)
            .filter_map(|&(vi, p)| skin_grid.signed_clear_mm(p).map(|c| (c.max(0.0), vi)))
            .collect();
        if clears.is_empty() { 99.0 } else {
            clears.sort_by(|a, b| a.0.total_cmp(&b.0));
            let rec = clears[((clears.len() - 1) * 90) / 100];
            worst_nape = Some((rec.1, rec.0));
            rec.0
        }
    } else {
        99.0
    };

    let visual_hairline_rel_trichion_mm = vis_canon_mm * s_ut;
    let baby_hair_band_mm = baby_canon_mm * s_ut;
    let nape_step_mm = nape_canon_mm * s_ut;

    // Dimensionless upper-third ratios (`upper_third_mm = upper_third_m * 1000.0`):
    // `frontal_card_tip / upper_third in [0.84, 1.10]`, `vis_rel / upper_third in [-0.075, 0.190]`,
    // `baby_band / upper_third >= 0.090`, `nape_step / upper_third <= 0.056`.
    let upper_third_mm = upper_third_m * 1000.0;
    let tip_ratio = frontal_card_tip_mm / upper_third_mm;
    let vis_ratio = visual_hairline_rel_trichion_mm / upper_third_mm;
    let baby_ratio = baby_hair_band_mm / upper_third_mm;
    let nape_ratio = nape_step_mm / upper_third_mm;

    let passed_v3_2_gate = (0.84..=1.10).contains(&tip_ratio)
        && (-0.075..=0.190).contains(&vis_ratio)
        && baby_ratio >= 0.090
        && nape_ratio <= 0.056
        && front_bur_pct <= 0.5;

    let tip_world = to_world(lowest_front_tip.unwrap_or(trichion));
    let trich_world = to_world(trichion);
    let mut hotspots = Vec::new();
    if !(-0.075..=0.190).contains(&vis_ratio) {
        let d = if vis_ratio > 0.190 {
            visual_hairline_rel_trichion_mm - 0.190 * upper_third_mm
        } else {
            visual_hairline_rel_trichion_mm + 0.075 * upper_third_mm
        };
        hotspots.push(SightHotspot::new("visual_hairline", d, "mm", tip_world, "hair"));
    }
    if !(0.84..=1.10).contains(&tip_ratio) {
        let d = if tip_ratio > 1.10 {
            frontal_card_tip_mm - 1.10 * upper_third_mm
        } else {
            frontal_card_tip_mm - 0.84 * upper_third_mm
        };
        hotspots.push(SightHotspot::new("frontal_card_tip", d, "mm", tip_world, "hair"));
    }
    if nape_ratio > 0.056 {
        let (np, nv) = worst_nape.map_or((trich_world, Vec::new()), |(vi, _)| (world_posed_pos[vi], vec![vi as u32]));
        hotspots.push(SightHotspot::new("nape_step", nape_step_mm - 0.056 * upper_third_mm, "mm", np, "hair").with_verts(nv));
    }
    if front_bur_pct > 0.5 {
        let (bp, bv) = worst_bur.map_or((trich_world, Vec::new()), |(vi, _)| (world_posed_pos[vi], vec![vi as u32]));
        hotspots.push(SightHotspot::new("hair_burial", front_bur_pct - 0.5, "pct", bp, "hair").with_verts(bv));
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());

    HairlineNapeV3Report {
        space: MeasureSpace::Posed,
        trichion_from_socket,
        frontal_card_tip_mm,
        visual_hairline_rel_trichion_mm,
        baby_hair_band_mm,
        nape_step_mm,
        front_bur_pct,
        hotspots,
        passed_v3_2_gate,
    }
}

pub(crate) fn build_head_skin_grid(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    y_lo: f32,
    y_hi: f32,
) -> SpatialSkinGrid {
    let nrms = compute_vertex_normals(pos, tris);
    let mut is_skin = vec![false; pos.len()];
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        for &vi in &t {
            let v = vi as usize;
            if v < pos.len() && pos[v][1] >= y_lo && pos[v][1] <= y_hi { is_skin[v] = true; }
        }
    }
    let pts: Vec<(usize, [f32; 3], [f32; 3])> =
        (0..pos.len()).filter(|&i| is_skin[i]).map(|i| (i, pos[i], nrms[i])).collect();
    SpatialSkinGrid::build_indexed(pts, 0.012)
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{GeometryIR, MaterialSlotIR, SocketIR, SubmeshIR};

    fn sock(name: &str, pos: [f32; 3]) -> SocketIR {
        SocketIR {
            name: name.into(), parent_joint: None, position: pos,
            rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0,
            sweep_envelope: None, tags: BTreeMap::new(),
        }
    }

    fn push_quad(pos: &mut Vec<[f32; 3]>, uv: &mut Vec<[f32; 2]>, idx: &mut Vec<u32>, pts: [[f32; 3]; 4]) {
        let b = pos.len() as u32;
        pos.extend_from_slice(&pts);
        uv.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    #[test]
    fn v3_2_negative_control_rejects_wispy_tips_over_receding_dome() {
        let (mut pos, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new());
        push_quad(&mut pos, &mut uv, &mut idx, [[-0.07, 1.60, 0.090], [0.07, 1.60, 0.090], [0.07, 1.78, 0.090], [-0.07, 1.78, 0.090]]);
        let skin_ic = idx.len() as u32;
        let dome_fi = idx.len() as u32;
        push_quad(&mut pos, &mut uv, &mut idx, [[-0.06, 1.720, 0.093], [0.06, 1.720, 0.093], [0.06, 1.780, 0.093], [-0.06, 1.780, 0.093]]);
        let dome_ic = idx.len() as u32 - dome_fi;
        let wisp_fi = idx.len() as u32;
        push_quad(&mut pos, &mut uv, &mut idx, [[-0.04, 1.691, 0.094], [0.04, 1.691, 0.094], [0.04, 1.725, 0.094], [-0.04, 1.725, 0.094]]);
        let wisp_ic = idx.len() as u32 - wisp_fi;

        let n = pos.len();
        let mut asset = AssetIR::new("v3_2_cheat");
        asset.geometry = GeometryIR {
            positions: pos, normals: vec![[0.0, 0.0, 1.0]; n], uv_channels: vec![uv], indices: idx,
            submeshes: vec![
                SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: skin_ic, zone_bit: None },
                SubmeshIR { name: "hair_dome".into(), material_index: 1, first_index: dome_fi, index_count: dome_ic, zone_bit: None },
                SubmeshIR { name: "hair_wisps".into(), material_index: 2, first_index: wisp_fi, index_count: wisp_ic, zone_bit: None },
            ],
            ..GeometryIR::default()
        };
        asset.materials = vec![
            MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() },
            MaterialSlotIR { name: "hair_opaque".into(), base_color_factor: [0.1, 0.08, 0.06, 1.0], ..MaterialSlotIR::default() },
            MaterialSlotIR { name: "hair_wispy".into(), base_color_factor: [0.1, 0.08, 0.06, 0.08], alpha_mode: AlphaModeIR::Blend, ..MaterialSlotIR::default() },
        ];
        asset.sockets = vec![
            sock("head.face.glabella", [0.0, 1.640, 0.090]),
            sock("head.hair.trichion", [0.0, 1.696, 0.090]),
            sock("head.vertex", [0.0, 1.770, 0.020]),
            sock("head.face.tragion_l", [0.070, 1.610, 0.000]),
        ];
        let rep = audit_hairline_nape_v3(&asset, &asset.geometry.positions);
        assert!((47.0..=57.0).contains(&rep.frontal_card_tip_mm), "3D tip cheats into band: {rep:?}");
        assert!(rep.visual_hairline_rel_trichion_mm > 15.0, "visual 50%-opacity hairline must expose receding dome: {rep:?}");
        assert!(!rep.passed_v3_2_gate, "V3-2 MUST reject wispy invisible tips over receding dome: {rep:?}");
    }
}
