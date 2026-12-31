//! Superhuman Sight v3 Sensor V3-6: Clothed Sprint Stride & Loincloth Drape (`craft_v3_sprint_drape`),
//! evaluated in [`AnatomicalFrame::from_whole_body`] for SE(3) and `stature` scale invariance.
//!
//! Evaluates clothed `vestis` loincloth + `human_run` stride + `secondary` physics stepping:
//! dynamic `sprint_thigh_pen_mm <= 0.5 * s_body mm`, `high_freq_energy_ratio <= 0.25` AND anti-gaming
//! `primary_drape_amp_mm / s_body in [4.0, 12.0] mm`, plus off-hand guard curl & torso clearance.

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_joint_map, AnatomicalFrame};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{
    compute_vertex_normals, round_n, tri_semantic_classes, SpatialSkinGrid,
};
use crate::passes::semantic_optical::SemanticClass;

/// One posed stride frame supplied to V3-6 (`stride_phase` in `0.0..=1.0`).
pub struct SprintDrapeFrame<'a> {
    pub stride_phase: f32,
    pub posed_pos: &'a [[f32; 3]],
}

/// V3-6 report: clothed `vestis` loincloth dynamic sprint thigh penetration, high-frequency
/// corrugation ratio vs primary drape amplitude, and off-hand guard curl & torso clearance.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SprintDrapeV3Report {
    pub space: MeasureSpace,
    pub has_cloth: bool,
    pub frame_count: usize,
    pub rest_thigh_pen_mm: f32,
    pub sprint_thigh_pen_mm: f32,
    pub worst_stride_phase: f32,
    pub high_freq_energy_ratio: f32,
    pub primary_drape_amp_mm: f32,
    pub off_hand_side: String,
    pub off_hand_curl_deg: f32,
    pub off_hand_torso_clear_mm: f32,
    pub hotspots: Vec<SightHotspot>,
    pub passed_cloth_pen_gate: bool,
    pub passed_drape_gate: bool,
    pub passed_off_hand_gate: bool,
    pub passed_v3_6_gate: bool,
}

impl SprintDrapeV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("has_cloth", Json::from(self.has_cloth)),
            ("frame_count", Json::from(self.frame_count)),
            ("rest_thigh_pen_mm", Json::from(round_n(self.rest_thigh_pen_mm, 100.0))),
            ("sprint_thigh_pen_mm", Json::from(round_n(self.sprint_thigh_pen_mm, 100.0))),
            ("worst_stride_phase", Json::from(round_n(self.worst_stride_phase, 1000.0))),
            ("high_freq_energy_ratio", Json::from(round_n(self.high_freq_energy_ratio, 1000.0))),
            ("primary_drape_amp_mm", Json::from(round_n(self.primary_drape_amp_mm, 100.0))),
            ("off_hand_side", Json::from(self.off_hand_side.as_str())),
            ("off_hand_curl_deg", Json::from(round_n(self.off_hand_curl_deg, 100.0))),
            ("off_hand_torso_clear_mm", Json::from(round_n(self.off_hand_torso_clear_mm, 100.0))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed_cloth_pen_gate", Json::from(self.passed_cloth_pen_gate)),
            ("passed_drape_gate", Json::from(self.passed_drape_gate)),
            ("passed_off_hand_gate", Json::from(self.passed_off_hand_gate)),
            ("passed_v3_6_gate", Json::from(self.passed_v3_6_gate)),
        ])
    }
}

/// Runs V3-6 Clothed Sprint Stride & Loincloth Drape audit across `frames` (`t = 0.0..=1.0`).
pub fn audit_sprint_drape_v3(
    asset: &AssetIR,
    world_rest_pos: &[[f32; 3]],
    frames: &[SprintDrapeFrame<'_>],
    off_hand_side: &str,
) -> SprintDrapeV3Report {
    let s = if off_hand_side.eq_ignore_ascii_case("r") || off_hand_side.eq_ignore_ascii_case("right") { "r" } else { "l" };
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if world_rest_pos.is_empty() || tris.is_empty() {
        return SprintDrapeV3Report { off_hand_side: s.into(), ..SprintDrapeV3Report::default() };
    }
    let tri_cls = tri_semantic_classes(asset, tris.len());
    let (mut is_cloth_v, mut cloth_verts) = (vec![false; world_rest_pos.len()], Vec::new());
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Cloth { continue; }
        for &vi in &t {
            let v = vi as usize;
            if v < world_rest_pos.len() && !is_cloth_v[v] { is_cloth_v[v] = true; cloth_verts.push(v); }
        }
    }
    if cloth_verts.is_empty() {
        return SprintDrapeV3Report {
            has_cloth: false, frame_count: frames.len(), off_hand_side: s.into(),
            passed_cloth_pen_gate: true, passed_drape_gate: true, passed_off_hand_gate: true, passed_v3_6_gate: true,
            ..SprintDrapeV3Report::default()
        };
    }

    let frame = AnatomicalFrame::from_whole_body(asset, world_rest_pos);
    let s_b = frame.scale.body_scale().max(1e-4);
    let inv_s = 1.0 / s_b;
    let map_buf = |buf: &[[f32; 3]]| -> Vec<[f32; 3]> {
        buf.iter().map(|&p| math3::scale(frame.to_local(p), inv_s)).collect()
    };
    let rest_pos = map_buf(world_rest_pos);
    let rest_jts: BTreeMap<String, [f32; 3]> = synced_joint_map(asset, world_rest_pos)
        .into_iter()
        .map(|(k, v)| (k, math3::scale(frame.to_local(v), inv_s)))
        .collect();

    let (rest_pen_canon, rest_pen_v) = measure_cloth_thigh_pen_mm(&rest_pos, tris, &tri_cls, &cloth_verts);
    let (mut sprint_pen_canon, mut worst_stride_phase) = (0.0f32, 0.0f32);
    let mut sprint_pen_hit: Option<(usize, [f32; 3])> = None;
    let (mut curl_sum, mut curl_n, mut min_torso_clear_canon) = (0.0f32, 0usize, f32::INFINITY);

    for f in frames {
        if f.posed_pos.len() < rest_pos.len() { continue; }
        let posed_c = map_buf(f.posed_pos);
        let (pen, hit_v) = measure_cloth_thigh_pen_mm(&posed_c, tris, &tri_cls, &cloth_verts);
        if pen > sprint_pen_canon {
            sprint_pen_canon = pen;
            worst_stride_phase = f.stride_phase;
            sprint_pen_hit = hit_v.map(|v| (v, f.posed_pos[v]));
        }
        if let Some(c) = estimate_off_hand_curl_deg(asset, &rest_pos, &posed_c, &rest_jts, s) {
            curl_sum += c; curl_n += 1;
        }
        if let Some(clr) = estimate_off_hand_torso_clear_mm(asset, &posed_c, tris, &tri_cls, s) {
            min_torso_clear_canon = min_torso_clear_canon.min(clr);
        }
    }
    let off_hand_curl_deg = if curl_n > 0 { curl_sum / curl_n as f32 } else { 0.0 };
    let clear_canon = if min_torso_clear_canon.is_finite() { min_torso_clear_canon } else { 0.0 };
    let (high_freq_energy_ratio, amp_canon_mm) = measure_loincloth_drape_spectrum(&rest_pos, tris, &cloth_verts);

    let rest_thigh_pen_mm = rest_pen_canon * s_b;
    let sprint_thigh_pen_mm = sprint_pen_canon * s_b;
    let primary_drape_amp_mm = amp_canon_mm * s_b;
    let off_hand_torso_clear_mm = clear_canon * s_b;

    let passed_cloth_pen_gate = sprint_pen_canon <= 0.5 && rest_pen_canon <= 1.5;
    let passed_drape_gate = high_freq_energy_ratio <= 0.25 && (4.0..=12.0).contains(&amp_canon_mm);
    let passed_off_hand_gate = (20.0..=95.0).contains(&off_hand_curl_deg) && clear_canon >= 10.0;

    let cloth_ctr = world_rest_pos[cloth_verts[0]];
    let mut hotspots = Vec::new();
    if sprint_pen_canon > 0.5 {
        let (hp, hv) = sprint_pen_hit.map_or((cloth_ctr, Vec::new()), |(v, p)| (p, vec![v as u32]));
        hotspots.push(
            SightHotspot::new("sprint_thigh_pen", (sprint_pen_canon - 0.5) * s_b, "mm", hp, "cloth")
                .with_view(format!("phase_{:.2}", worst_stride_phase))
                .with_verts(hv),
        );
    }
    if rest_pen_canon > 1.5 {
        let (hp, hv) = rest_pen_v.map_or((cloth_ctr, Vec::new()), |v| (world_rest_pos[v], vec![v as u32]));
        hotspots.push(SightHotspot::new("rest_thigh_pen", (rest_pen_canon - 1.5) * s_b, "mm", hp, "cloth").with_verts(hv));
    }
    if high_freq_energy_ratio > 0.25 {
        hotspots.push(SightHotspot::new("drape_hf_corrugation", high_freq_energy_ratio - 0.25, "ratio", cloth_ctr, "cloth"));
    }
    if !(4.0..=12.0).contains(&amp_canon_mm) {
        let d = if amp_canon_mm > 12.0 { amp_canon_mm - 12.0 } else { amp_canon_mm - 4.0 };
        hotspots.push(SightHotspot::new("drape_amp", d * s_b, "mm", cloth_ctr, "cloth"));
    }
    if clear_canon < 10.0 {
        hotspots.push(SightHotspot::new("off_hand_clear", (clear_canon - 10.0) * s_b, "mm", cloth_ctr, format!("hand_{s}")));
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());

    SprintDrapeV3Report {
        space: MeasureSpace::Posed,
        has_cloth: true,
        frame_count: frames.len(),
        rest_thigh_pen_mm,
        sprint_thigh_pen_mm,
        worst_stride_phase,
        high_freq_energy_ratio,
        primary_drape_amp_mm,
        off_hand_side: s.into(),
        off_hand_curl_deg,
        off_hand_torso_clear_mm,
        hotspots,
        passed_cloth_pen_gate,
        passed_drape_gate,
        passed_off_hand_gate,
        passed_v3_6_gate: passed_cloth_pen_gate && passed_drape_gate && passed_off_hand_gate,
    }
}

fn measure_cloth_thigh_pen_mm(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    cloth_verts: &[usize],
) -> (f32, Option<usize>) {
    let (mut c_ymin, mut c_ymax) = (f32::INFINITY, f32::NEG_INFINITY);
    for &v in cloth_verts { c_ymin = c_ymin.min(pos[v][1]); c_ymax = c_ymax.max(pos[v][1]); }
    let nrms = compute_vertex_normals(pos, tris);
    let mut is_skin = vec![false; pos.len()];
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        for &vi in &t {
            let v = vi as usize;
            if v < pos.len() && pos[v][1] >= c_ymin - 0.05 && pos[v][1] <= c_ymax + 0.05 { is_skin[v] = true; }
        }
    }
    let skin_pts: Vec<([f32; 3], [f32; 3])> = (0..pos.len()).filter(|&i| is_skin[i]).map(|i| (pos[i], nrms[i])).collect();
    if skin_pts.is_empty() { return (0.0, None); }
    let grid = SpatialSkinGrid::build(skin_pts, 0.018);

    let (mut max_pen, mut worst_v) = (0.0f32, None);
    for &v in cloth_verts {
        let Some((bp, bn, dist)) = grid.nearest(pos[v]) else { continue };
        if dist > 0.045 || math3::dot(nrms[v], bn) <= 0.20 { continue; }
        let sc = math3::dot(math3::sub(pos[v], bp), bn) * 1000.0;
        if sc < 0.0 && -sc > max_pen { max_pen = -sc; worst_v = Some(v); }
    }
    (max_pen, worst_v)
}

/// Evaluates DFT spectral energy split between natural primary drape (`k = 1..=3`, `<= 3*pi`)
/// and high-frequency corrugation (`k = 4..=15`) on an `N`-sample horizontal drape profile (mm).
pub fn analyze_drape_profile_mm(profile_mm: &[f32]) -> (f32, f32) {
    let n = profile_mm.len();
    if n < 16 { return (1.0, 0.0); }
    let (mut s0, mut s2, mut s4) = (0.0f64, 0.0, 0.0);
    let (mut y0, mut y1, mut y2) = (0.0f64, 0.0, 0.0);
    for (i, &z) in profile_mm.iter().enumerate() {
        let v = (i as f64 / (n - 1) as f64) * 2.0 - 1.0;
        let v2 = v * v;
        s0 += 1.0; s2 += v2; s4 += v2 * v2;
        y0 += f64::from(z); y1 += f64::from(z) * v; y2 += f64::from(z) * v2;
    }
    let b = if s2 > 1e-9 { y1 / s2 } else { 0.0 };
    let det = s0 * s4 - s2 * s2;
    let (a, c) = if det.abs() > 1e-9 { ((y0 * s4 - y2 * s2) / det, (s0 * y2 - s2 * y0) / det) } else { (y0 / s0.max(1.0), 0.0) };
    let resid: Vec<f32> = profile_mm.iter().enumerate().map(|(i, &z)| {
        let v = (i as f64 / (n - 1) as f64) * 2.0 - 1.0;
        (f64::from(z) - (a + b * v + c * v * v)) as f32
    }).collect();

    let (mut e_low, mut e_high) = (0.0f32, 0.0f32);
    let mut low_recon = vec![0.0f32; n];
    for k in 1..=(n / 2).min(15) {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, &r) in resid.iter().enumerate() {
            let (sn, cs) = dmath::sin_cos(2.0 * core::f32::consts::PI * (k as f32) * (i as f32) / (n as f32));
            re += r * cs; im -= r * sn;
        }
        let mag2 = (re * re + im * im) / ((n * n) as f32);
        if k <= 3 {
            e_low += mag2;
            let scale = if k * 2 == n { 1.0 } else { 2.0 } / (n as f32);
            for (i, slot) in low_recon.iter_mut().enumerate() {
                let (sn, cs) = dmath::sin_cos(2.0 * core::f32::consts::PI * (k as f32) * (i as f32) / (n as f32));
                *slot += scale * (re * cs - im * sn);
            }
        } else {
            e_high += mag2;
        }
    }
    let hf_ratio = if e_low + e_high > 1e-6 { e_high / (e_low + e_high) } else { 0.0 };
    let lo = low_recon.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = low_recon.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    (hf_ratio, if hi.is_finite() && lo.is_finite() { hi - lo } else { 0.0 })
}

fn measure_loincloth_drape_spectrum(pos: &[[f32; 3]], tris: &[[u32; 3]], cloth_verts: &[usize]) -> (f32, f32) {
    let nrms = compute_vertex_normals(pos, tris);
    let (mut y_min, mut y_max, mut z_sum) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64);
    for &v in cloth_verts {
        y_min = y_min.min(pos[v][1]); y_max = y_max.max(pos[v][1]); z_sum += f64::from(pos[v][2]);
    }
    let z_mid = (z_sum / cloth_verts.len().max(1) as f64) as f32;
    let cloth_h = (y_max - y_min).max(0.10);
    let (y0, y1) = (y_min + 0.10 * cloth_h, y_min + 0.38 * cloth_h);
    let front_all: Vec<[f32; 3]> = cloth_verts.iter()
        .filter(|&&v| pos[v][1] >= y0 && pos[v][1] <= y1 && pos[v][2] > z_mid && nrms[v][2] > 0.35)
        .map(|&v| pos[v]).collect();
    if front_all.len() < 16 { return (0.0, 0.0); }
    let x_lo_raw = front_all.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
    let x_hi_raw = front_all.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
    let trim = (x_hi_raw - x_lo_raw) * 0.09;
    let (x_min, x_max) = (x_lo_raw + trim, x_hi_raw - trim);
    let front: Vec<[f32; 3]> = front_all.into_iter().filter(|p| p[0] >= x_min && p[0] <= x_max).collect();
    if front.len() < 16 { return (0.0, 0.0); }
    let x_span = (x_max - x_min).max(0.05);

    const N: usize = 32;
    let (mut sums, mut cnts) = ([0.0f64; N], [0usize; N]);
    for p in &front {
        let b = (dmath::floor(((p[0] - x_min) / x_span).clamp(0.0, 0.9999) * N as f32) as usize).min(N - 1);
        sums[b] += f64::from(p[2] * 1000.0); cnts[b] += 1;
    }
    let mut prof = [f32::NAN; N];
    for i in 0..N { if cnts[i] > 0 { prof[i] = (sums[i] / cnts[i] as f64) as f32; } }
    for i in 0..N {
        if prof[i].is_finite() { continue; }
        let l = (0..i).rev().find(|&j| prof[j].is_finite());
        let r = ((i + 1)..N).find(|&j| prof[j].is_finite());
        prof[i] = match (l, r) {
            (Some(a), Some(b)) => prof[a] + (prof[b] - prof[a]) * ((i - a) as f32 / (b - a) as f32),
            (Some(a), None) => prof[a],
            (None, Some(b)) => prof[b],
            (None, None) => 0.0,
        };
    }
    analyze_drape_profile_mm(&prof)
}

fn estimate_off_hand_curl_deg(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    rest_jts: &BTreeMap<String, [f32; 3]>,
    side: &str,
) -> Option<f32> {
    let (skel, skin) = (asset.skeleton.as_ref()?, asset.geometry.skin.as_ref()?);
    let bone_pos_posed = |bname: &str| -> Option<[f32; 3]> {
        let bi = skel.find(bname)? as u16;
        let rest_j = *rest_jts.get(bname)?;
        let (mut disp, mut wtot) = ([0.0f64; 3], 0.0f64);
        let check = |vi: usize, js: &[u16], ws: &[f32], disp: &mut [f64; 3], wtot: &mut f64| {
            for k in 0..js.len() {
                if js[k] == bi && ws[k] >= 0.45 {
                    let (w, d) = (f64::from(ws[k]), math3::sub(posed_pos[vi], rest_pos[vi]));
                    disp[0] += f64::from(d[0]) * w; disp[1] += f64::from(d[1]) * w; disp[2] += f64::from(d[2]) * w;
                    *wtot += w;
                }
            }
        };
        let nv = rest_pos.len().min(posed_pos.len());
        match skin {
            SkinWeightsIR::Four { joints, weights } => { for vi in 0..nv.min(joints.len()) { check(vi, &joints[vi], &weights[vi], &mut disp, &mut wtot); } }
            SkinWeightsIR::Eight { joints, weights } => { for vi in 0..nv.min(joints.len()) { check(vi, &joints[vi], &weights[vi], &mut disp, &mut wtot); } }
        }
        (wtot > 1e-4).then(|| [rest_j[0] + (disp[0] / wtot) as f32, rest_j[1] + (disp[1] / wtot) as f32, rest_j[2] + (disp[2] / wtot) as f32])
    };
    let (mut sum_deg, mut cnt) = (0.0f32, 0usize);
    for digit in ["index", "middle", "ring", "pinky"] {
        let (Some(p1), Some(p2), Some(p3)) = (
            bone_pos_posed(&format!("{digit}_1_{side}")),
            bone_pos_posed(&format!("{digit}_2_{side}")),
            bone_pos_posed(&format!("{digit}_3_{side}")),
        ) else { continue };
        let (v1, v2) = (math3::normalize(math3::sub(p2, p1)), math3::normalize(math3::sub(p3, p2)));
        if math3::length(v1) > 0.5 && math3::length(v2) > 0.5 {
            sum_deg += dmath::acos(math3::dot(v1, v2).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
            cnt += 1;
        }
    }
    (cnt > 0).then(|| sum_deg / cnt as f32)
}

fn estimate_off_hand_torso_clear_mm(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    side: &str,
) -> Option<f32> {
    let (skel, skin) = (asset.skeleton.as_ref()?, asset.geometry.skin.as_ref()?);
    let hand_bones: Vec<u16> = [format!("hand_{side}"), format!("thumb_2_{side}"), format!("index_2_{side}"), format!("middle_2_{side}"), format!("ring_2_{side}"), format!("pinky_2_{side}")]
        .iter().filter_map(|b| skel.find(b).map(|i| i as u16)).collect();
    let torso_bones: Vec<u16> = ["hips", "spine", "spine1", "spine2", "chest"]
        .iter().filter_map(|b| skel.find(b).map(|i| i as u16)).collect();
    if hand_bones.is_empty() || torso_bones.is_empty() { return None; }

    let mut is_skin = vec![false; posed_pos.len()];
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        for &vi in &t { if (vi as usize) < posed_pos.len() { is_skin[vi as usize] = true; } }
    }
    let (mut hand_pts, mut torso_pts) = (Vec::new(), Vec::new());
    let classify = |vi: usize, js: &[u16], ws: &[f32], hp: &mut Vec<[f32; 3]>, tp: &mut Vec<[f32; 3]>| {
        if !is_skin[vi] { return; }
        let (mut hw, mut tw) = (0.0f32, 0.0f32);
        for k in 0..js.len() {
            if hand_bones.contains(&js[k]) { hw += ws[k]; }
            if torso_bones.contains(&js[k]) { tw += ws[k]; }
        }
        if hw >= 0.55 { hp.push(posed_pos[vi]); } else if tw >= 0.65 { tp.push(posed_pos[vi]); }
    };
    match skin {
        SkinWeightsIR::Four { joints, weights } => { for vi in 0..posed_pos.len().min(joints.len()) { classify(vi, &joints[vi], &weights[vi], &mut hand_pts, &mut torso_pts); } }
        SkinWeightsIR::Eight { joints, weights } => { for vi in 0..posed_pos.len().min(joints.len()) { classify(vi, &joints[vi], &weights[vi], &mut hand_pts, &mut torso_pts); } }
    }
    if hand_pts.is_empty() || torso_pts.is_empty() { return None; }
    let mut min_d2 = f32::INFINITY;
    for &hp in hand_pts.iter().step_by((hand_pts.len() / 200).max(1)) {
        for &tp in torso_pts.iter().step_by((torso_pts.len() / 400).max(1)) {
            let d = math3::sub(hp, tp);
            min_d2 = min_d2.min(math3::dot(d, d));
        }
    }
    min_d2.is_finite().then(|| min_d2.sqrt() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_6_negative_control_rejects_flat_board_and_corrugated_washboard() {
        let n = 32usize;
        let flat_board: Vec<f32> = (0..n).map(|i| { let v = (i as f32 / (n - 1) as f32) * 2.0 - 1.0; 80.0 - 18.0 * v * v }).collect();
        let (_, flat_amp) = analyze_drape_profile_mm(&flat_board);
        assert!(flat_amp < 0.5 && !(4.0..=12.0).contains(&flat_amp), "V3-6 MUST reject flat unpleated board (amp={flat_amp:.2})");

        let washboard: Vec<f32> = (0..n).map(|i| {
            let v = (i as f32 / (n - 1) as f32) * 2.0 - 1.0;
            80.0 - 18.0 * v * v + 3.5 * dmath::cos(v * core::f32::consts::PI * 8.0)
        }).collect();
        let (wb_hf, _) = analyze_drape_profile_mm(&washboard);
        assert!(wb_hf > 0.50, "V3-6 MUST reject washboard corrugation (hf_ratio={wb_hf:.3})");

        let soft_linen: Vec<f32> = (0..n).map(|i| {
            let v = (i as f32 / (n - 1) as f32) * 2.0 - 1.0;
            80.0 - 18.0 * v * v + 3.2 * dmath::cos(v * core::f32::consts::PI * 2.0) + 1.2 * dmath::cos(v * core::f32::consts::PI * 3.0)
        }).collect();
        let (sl_hf, sl_amp) = analyze_drape_profile_mm(&soft_linen);
        assert!(sl_hf <= 0.25 && (4.0..=12.0).contains(&sl_amp), "soft draped linen must pass: hf={sl_hf:.3} amp={sl_amp:.2}mm");
    }
}
