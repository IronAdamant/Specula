//! Superhuman Sight v3 Sensor V3-3: Beard Continuity, Pose-Drift Stray Cards & 2D Disconnected
//! Beard-Pixel Islands (`craft_v3_beard`), evaluated in [`AnatomicalFrame::from_head`] for `< 1e-4`
//! SE(3) and `head_h` scale invariance.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, zero `unsafe`).

use std::collections::{BTreeMap, VecDeque};

use specula_asset_ir::{AlphaModeIR, AssetIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_socket_map, AnatomicalFrame};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{
    compute_vertex_normals, rasterize_semantic_alpha, round_n, tri_semantic_classes,
};
use crate::passes::craft_v3_hairline::build_head_skin_grid;
use crate::passes::semantic_optical::SemanticClass;
use crate::raster::Camera;

/// V3-3 report: circumferential chin-to-cheek beard gradient, opaque cheek protrusion,
/// `28.8°` jaw-open pose-induced clearance drift, 2D disconnected beard islands, and corner gap.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeardContinuityV3Report {
    pub space: MeasureSpace,
    pub has_beard: bool,
    pub max_dthick_du: f32,
    pub max_cheek_prot_mm: f32,
    pub max_pose_drift_mm: f32,
    pub drift_gt_4_5mm_verts: usize,
    pub disconnected_beard_islands: usize,
    pub mustache_to_beard_gap_mm: f32,
    pub hotspots: Vec<SightHotspot>,
    pub passed_v3_3_gate: bool,
}

impl BeardContinuityV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("has_beard", Json::from(self.has_beard)),
            ("max_dthick_du", Json::from(round_n(self.max_dthick_du, 1000.0))),
            ("max_cheek_prot_mm", Json::from(round_n(self.max_cheek_prot_mm, 100.0))),
            ("max_pose_drift_mm", Json::from(round_n(self.max_pose_drift_mm, 100.0))),
            ("drift_gt_4_5mm_verts", Json::from(self.drift_gt_4_5mm_verts)),
            ("disconnected_beard_islands", Json::from(self.disconnected_beard_islands)),
            ("mustache_to_beard_gap_mm", Json::from(round_n(self.mustache_to_beard_gap_mm, 100.0))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed_v3_3_gate", Json::from(self.passed_v3_3_gate)),
        ])
    }
}

/// Runs V3-3 Beard Continuity, Pose-Drift Stray Cards (`28.8°` jaw open), and 2D Disconnected
/// Beard-Pixel Island audit in canonical head-frame coordinates.
pub fn audit_beard_continuity_v3(
    asset: &AssetIR,
    world_rest_pos: &[[f32; 3]],
    world_jaw_open_pos: &[[f32; 3]],
) -> BeardContinuityV3Report {
    let nv = world_rest_pos.len().min(world_jaw_open_pos.len());
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if nv == 0 || tris.is_empty() {
        return BeardContinuityV3Report::default();
    }
    let tri_cls = tri_semantic_classes(asset, tris.len());

    let (mut is_beard_v, mut is_opaque_beard_v, mut beard_verts) = (vec![false; nv], vec![false; nv], Vec::new());
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index);
        let sn = sm.name.to_ascii_lowercase();
        let mn = mat.map_or("", |m| m.name.as_str()).to_ascii_lowercase();
        if !is_beard_submesh(&sn, &mn) { continue; }
        let is_opaque = matches!(mat.map(|m| m.alpha_mode), None | Some(AlphaModeIR::Opaque))
            && mat.map_or(1.0, |m| m.base_color_factor[3]) >= 0.5;
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
        for &vi in &asset.geometry.indices[s..e] {
            let v = vi as usize;
            if v < nv {
                if !is_beard_v[v] { is_beard_v[v] = true; beard_verts.push(v); }
                if is_opaque { is_opaque_beard_v[v] = true; }
            }
        }
    }
    if beard_verts.is_empty() {
        return BeardContinuityV3Report { has_beard: false, passed_v3_3_gate: true, ..BeardContinuityV3Report::default() };
    }

    let frame = AnatomicalFrame::from_head(asset, world_rest_pos);
    let s_h = frame.scale.head_scale().max(1e-4);
    let inv_s = 1.0 / s_h;
    let to_canon = |p: [f32; 3]| math3::scale(frame.to_local(p), inv_s);
    let to_world = |cp: [f32; 3]| frame.to_world(math3::scale(cp, s_h));

    let rest_pos: Vec<[f32; 3]> = world_rest_pos[..nv].iter().map(|&p| to_canon(p)).collect();
    let jaw_open_pos: Vec<[f32; 3]> = world_jaw_open_pos[..nv].iter().map(|&p| to_canon(p)).collect();
    let lm: BTreeMap<String, [f32; 3]> = synced_socket_map(asset, world_rest_pos)
        .into_iter()
        .map(|(k, v)| (k, to_canon(v)))
        .collect();

    let menton = lm.get("head.face.menton").copied().unwrap_or([0.0, -0.09, 0.08]);
    let stom = lm.get("head.mouth.stomion").copied().unwrap_or([0.0, menton[1] + 0.042, menton[2] + 0.008]);
    let ul = lm.get("head.mouth.upper_mid").copied().unwrap_or([0.0, stom[1] + 0.008, stom[2]]);
    let head_cz = lm.get("head.face.tragion_l").map_or(menton[2] - 0.09, |t| t[2]);

    let rest_skin = build_head_skin_grid(&rest_pos, tris, &tri_cls, menton[1] - 0.018, stom[1] + 0.14);
    let posed_nrms = compute_vertex_normals(&jaw_open_pos, tris);

    let mut bins: BTreeMap<i32, Vec<f32>> = BTreeMap::new();
    let (mut max_cheek_canon, mut max_drift_canon, mut drift_gt_4_5mm_verts) = (0.0f32, 0.0f32, 0usize);
    let (mut worst_drift_v, mut worst_cheek_v): (Option<usize>, Option<usize>) = (None, None);

    for &v in &beard_verts {
        let (pr, pp) = (rest_pos[v], jaw_open_pos[v]);
        let (c_rest, c_posed) = if let Some((sr, bp, bn, _)) = rest_skin.nearest_indexed(pr) {
            let cr = math3::dot(math3::sub(pr, bp), bn) * 1000.0;
            let cp = math3::dot(math3::sub(pp, jaw_open_pos[sr]), posed_nrms[sr]) * 1000.0;
            (cr, cp)
        } else {
            (0.0, 0.0)
        };
        let drift = (c_posed - c_rest).abs();
        if drift > max_drift_canon { max_drift_canon = drift; worst_drift_v = Some(v); }
        if drift > 4.5 { drift_gt_4_5mm_verts += 1; }

        if pr[1] >= menton[1] - 0.012 && pr[1] <= stom[1] + 0.015 && pr[2] > head_cz - 0.04 {
            let ax_mm = pr[0].abs() * 1000.0;
            if ax_mm <= 78.0 {
                bins.entry(dmath::floor(ax_mm / 5.0) as i32).or_default().push(c_rest.max(0.0));
            }
        }
        if is_opaque_beard_v[v]
            && (0.042..=0.078).contains(&pr[0].abs())
            && pr[1] >= ul[1] - 0.020
            && pr[1] <= ul[1] + 0.018
            && pr[2] > ul[2] - 0.055
            && c_rest.max(0.0) > max_cheek_canon
        {
            max_cheek_canon = c_rest.max(0.0);
            worst_cheek_v = Some(v);
        }
    }

    let mut bin_thick: Vec<(f32, f32)> = Vec::new();
    for (&b, vals) in &mut bins {
        if vals.len() < 3 { continue; }
        vals.sort_by(|a, c| a.total_cmp(c));
        bin_thick.push(((b as f32 + 0.5) * 5.0, vals[((vals.len() - 1) * 85) / 100]));
    }
    let mut max_dthick_du = 0.0f32;
    for w in bin_thick.windows(2) {
        let du = (w[1].0 - w[0].0).abs();
        if du >= 1.0 { max_dthick_du = max_dthick_du.max((w[1].1 - w[0].1).abs() / du); }
    }

    let gap_canon_mm = measure_corner_gap_mm(&rest_pos, &beard_verts, &lm);
    let disconnected_beard_islands = count_disconnected_beard_islands(asset, &jaw_open_pos, menton, stom, head_cz);

    let max_cheek_prot_mm = max_cheek_canon * s_h;
    let max_pose_drift_mm = max_drift_canon * s_h;
    let mustache_to_beard_gap_mm = gap_canon_mm * s_h;

    let passed_v3_3_gate = max_dthick_du <= 0.35
        && max_cheek_canon <= 2.4
        && drift_gt_4_5mm_verts == 0
        && disconnected_beard_islands == 0
        && gap_canon_mm <= 1.8;

    let mut hotspots = Vec::new();
    if let Some(v) = worst_drift_v.filter(|_| max_drift_canon > 4.5) {
        hotspots.push(SightHotspot::new("beard_pose_drift", (max_drift_canon - 4.5) * s_h, "mm", world_jaw_open_pos[v], "beard").with_verts(vec![v as u32]));
    }
    if let Some(v) = worst_cheek_v.filter(|_| max_cheek_canon > 2.4) {
        hotspots.push(SightHotspot::new("beard_cheek_prot", (max_cheek_canon - 2.4) * s_h, "mm", world_rest_pos[v], "beard").with_verts(vec![v as u32]));
    }
    if gap_canon_mm > 1.8 {
        hotspots.push(SightHotspot::new("mustache_gap", (gap_canon_mm - 1.8) * s_h, "mm", to_world(stom), "beard"));
    }
    if disconnected_beard_islands > 0 {
        hotspots.push(SightHotspot::new("beard_island", disconnected_beard_islands as f32, "px", to_world(menton), "beard"));
    }
    if max_dthick_du > 0.35 {
        hotspots.push(SightHotspot::new("beard_dthick_du", max_dthick_du - 0.35, "ratio", to_world(menton), "beard"));
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());

    BeardContinuityV3Report {
        space: MeasureSpace::Posed,
        has_beard: true,
        max_dthick_du,
        max_cheek_prot_mm,
        max_pose_drift_mm,
        drift_gt_4_5mm_verts,
        disconnected_beard_islands,
        mustache_to_beard_gap_mm,
        hotspots,
        passed_v3_3_gate,
    }
}

fn is_beard_submesh(sn: &str, mn: &str) -> bool {
    let has_bd = sn.contains("beard") || sn.contains("barba") || sn.contains("mustache")
        || sn.contains("stache") || mn.contains("beard") || mn.contains("mustache");
    has_bd && !sn.contains("brow") && !sn.contains("lash")
}

fn measure_corner_gap_mm(pos: &[[f32; 3]], beard_verts: &[usize], lm: &BTreeMap<String, [f32; 3]>) -> f32 {
    let (Some(&cl), Some(&cr)) = (lm.get("head.mouth.corner_l"), lm.get("head.mouth.corner_r")) else { return 99.0 };
    let stom_y = lm.get("head.mouth.stomion").map_or(0.5 * (cl[1] + cr[1]), |s| s[1]);
    let corner_z = 0.5 * (cl[2] + cr[2]);
    let hw = 0.5 * (cl[0] - cr[0]).abs().max(0.016);
    let (mut st_z, mut bd_z) = (Vec::new(), Vec::new());
    for &v in beard_verts {
        let p = pos[v];
        let in_st = p[1] >= stom_y - 0.004 && p[1] <= stom_y + 0.026 && p[0].abs() <= hw + 0.008 && p[2] >= corner_z - 0.018;
        if in_st && p[0].abs() >= hw * 0.50 { st_z.push(p); }
        else if !in_st && (p[0].abs() > hw + 0.008 || (p[1] < stom_y - 0.004 && p[0].abs() > hw * 0.55)) { bd_z.push(p); }
    }
    if st_z.is_empty() || bd_z.is_empty() { return 99.0; }
    let mut worst = 0.0f32;
    for sgn in [1.0f32, -1.0] {
        let ms: Vec<[f32; 3]> = st_z.iter().copied().filter(|p| p[0] * sgn >= -0.001).collect();
        let bs: Vec<[f32; 3]> = bd_z.iter().copied().filter(|p| p[0] * sgn >= -0.001).collect();
        if ms.is_empty() || bs.is_empty() { continue; }
        let mut best_d2 = f32::INFINITY;
        for &a in ms.iter().step_by((ms.len() / 500).max(1)) {
            for &b in bs.iter().step_by((bs.len() / 1000).max(1)) {
                let d = math3::sub(a, b);
                best_d2 = best_d2.min(math3::dot(d, d));
            }
        }
        if best_d2.is_finite() { worst = worst.max(best_d2.sqrt() * 1000.0); }
    }
    worst
}

/// Counts 2D beard-pixel islands (>= 12 px) separated by >= 2 px of bare `Skin` from the main beard.
fn count_disconnected_beard_islands(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    menton: [f32; 3],
    stom: [f32; 3],
    head_cz: f32,
) -> usize {
    let center = [0.0, 0.5 * (menton[1] + stom[1]) - 0.015, head_cz + 0.02];
    let (w, h) = (192u32, 192u32);
    let mut max_islands = 0usize;

    for az_deg in [0.0f32, 35.0] {
        let cam = Camera::from_orbit_ortho(center, 0.125, 1.2, az_deg, 0.0);
        let rast = rasterize_semantic_alpha(
            asset, posed_pos, &cam, w, h,
            |_, _, c| matches!(c, SemanticClass::Skin | SemanticClass::Teeth | SemanticClass::MouthInterior),
            |sn, mn, _| is_beard_submesh(sn, mn),
        );
        let (wu, hu) = (w as usize, h as usize);
        let mut label = vec![0usize; wu * hu];
        let mut comps: Vec<Vec<(usize, usize)>> = Vec::new();
        for y in 0..hu {
            for x in 0..wu {
                let idx = y * wu + x;
                if rast.overlay_opacity[idx] < 0.35 || label[idx] != 0 { continue; }
                let cid = comps.len() + 1;
                let (mut q, mut px_list) = (VecDeque::new(), Vec::new());
                label[idx] = cid;
                q.push_back((x, y));
                while let Some((cx, cy)) = q.pop_front() {
                    px_list.push((cx, cy));
                    for dy in -1i32..=1 {
                        for dx in -1i32..=1 {
                            if dx == 0 && dy == 0 { continue; }
                            let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 { continue; }
                            let nidx = ny as usize * wu + nx as usize;
                            if rast.overlay_opacity[nidx] >= 0.35 && label[nidx] == 0 {
                                label[nidx] = cid;
                                q.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
                comps.push(px_list);
            }
        }
        let Some((main_idx, _)) = comps.iter().enumerate().max_by_key(|(_, c)| c.len()) else { continue };
        let mut main_near = vec![false; wu * hu];
        for &(mx, my) in &comps[main_idx] {
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let (nx, ny) = (mx as i32 + dx, my as i32 + dy);
                    if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                        main_near[ny as usize * wu + nx as usize] = true;
                    }
                }
            }
        }
        let mut islands = 0usize;
        for (ci, comp) in comps.iter().enumerate() {
            if ci == main_idx || comp.len() < 12 || comp.iter().any(|&(x, y)| main_near[y * wu + x]) { continue; }
            let touches_skin = comp.iter().any(|&(x, y)| {
                let idx = y * wu + x;
                rast.solid_class[idx] == SemanticClass::Skin
                    || (x > 0 && rast.solid_class[idx - 1] == SemanticClass::Skin)
                    || (x + 1 < wu && rast.solid_class[idx + 1] == SemanticClass::Skin)
            });
            if touches_skin { islands += 1; }
        }
        max_islands = max_islands.max(islands);
    }
    max_islands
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
    fn v3_3_negative_control_passes_44mm_beard_and_rejects_detached_card() {
        let build_scene = |with_stray: bool| -> (AssetIR, Vec<[f32; 3]>) {
            let (mut pos, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new());
            push_quad(&mut pos, &mut uv, &mut idx, [[-0.075, 1.48, 0.080], [0.075, 1.48, 0.080], [0.075, 1.66, 0.080], [-0.075, 1.66, 0.080]]);
            let skin_ic = idx.len() as u32;
            let bd_fi = idx.len() as u32;
            let cols = 120usize;
            for c in 0..cols {
                let x0 = -0.060 + 0.120 * (c as f32 / cols as f32);
                let x1 = -0.060 + 0.120 * ((c + 1) as f32 / cols as f32);
                let z_at = |x: f32| 0.080 + 0.0015 + 0.0025 * (1.0 - (x.abs() / 0.060).min(1.0));
                let y_bot = |x: f32| 1.506 + 0.036 * (x.abs() / 0.060).min(1.0);
                push_quad(&mut pos, &mut uv, &mut idx, [[x0, y_bot(x0), z_at(x0)], [x1, y_bot(x1), z_at(x1)], [x1, 1.595, z_at(x1)], [x0, 1.595, z_at(x0)]]);
            }
            let stray_start_v = pos.len();
            if with_stray {
                push_quad(&mut pos, &mut uv, &mut idx, [[0.035, 1.622, 0.083], [0.052, 1.622, 0.083], [0.052, 1.638, 0.083], [0.035, 1.638, 0.083]]);
            }
            let bd_ic = idx.len() as u32 - bd_fi;
            let n = pos.len();
            let mut posed = pos.clone();
            for (i, p) in posed.iter_mut().enumerate() {
                if with_stray && i >= stray_start_v { p[2] += 0.009; }
                else if p[1] < 1.60 { p[1] -= 0.014; }
            }
            let mut asset = AssetIR::new("v3_3_test");
            asset.geometry = GeometryIR {
                positions: pos, normals: vec![[0.0, 0.0, 1.0]; n], uv_channels: vec![uv], indices: idx,
                submeshes: vec![
                    SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: skin_ic, zone_bit: None },
                    SubmeshIR { name: "beard".into(), material_index: 1, first_index: bd_fi, index_count: bd_ic, zone_bit: None },
                ],
                ..GeometryIR::default()
            };
            asset.materials = vec![
                MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() },
                MaterialSlotIR { name: "beard_dark".into(), base_color_factor: [0.12, 0.08, 0.06, 1.0], ..MaterialSlotIR::default() },
            ];
            asset.sockets = vec![
                sock("head.face.menton", [0.0, 1.550, 0.080]),
                sock("head.mouth.stomion", [0.0, 1.588, 0.080]),
                sock("head.mouth.upper_mid", [0.0, 1.596, 0.080]),
                sock("head.mouth.corner_l", [0.026, 1.588, 0.080]),
                sock("head.mouth.corner_r", [-0.026, 1.588, 0.080]),
                sock("head.face.tragion_l", [0.072, 1.610, 0.000]),
            ];
            (asset, posed)
        };

        let (valid_ir, valid_posed) = build_scene(false);
        let rep_ok = audit_beard_continuity_v3(&valid_ir, &valid_ir.geometry.positions, &valid_posed);
        assert!(rep_ok.passed_v3_3_gate, "valid 44 mm full beard must pass V3-3: {rep_ok:?}");

        let (stray_ir, stray_posed) = build_scene(true);
        let rep_bad = audit_beard_continuity_v3(&stray_ir, &stray_ir.geometry.positions, &stray_posed);
        assert!(rep_bad.drift_gt_4_5mm_verts >= 4, "must flag stray card pose-drift: {rep_bad:?}");
        assert!(rep_bad.disconnected_beard_islands >= 1, "must flag detached 2D beard island: {rep_bad:?}");
        assert!(!rep_bad.passed_v3_3_gate, "V3-3 MUST reject single detached card: {rep_bad:?}");
    }
}
