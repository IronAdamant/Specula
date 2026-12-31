//! Superhuman Sight v3 Sensor V3-1: Ear Pinna Relief & Cervicomental Profile (`craft_v3_profile`),
//! evaluated in [`AnatomicalFrame::from_head`] for SE(3) and `head_h` scale invariance.
//!
//! Operates strictly on bare `SemanticClass::Skin` (`hide_hair_cards: true`) to measure:
//! - 3D ear axial cross-section relief (`helix_crest_mm`, `scapha_trough_mm`, `antihelix_ridge_mm`,
//!   `concha_depth_mm`, `concha_depth_ratio`), posterior pinna perforation count, and `ear_boxes`
//!   hair-card collisions.
//! - Sagittal midline rest cervicomental angle (`deg`), submental sag (`mm`), and `+35°` pure-LBS
//!   submental/neck-zone triangle flips.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, zero `unsafe`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_socket_map, AnatomicalFrame};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{build_tri_loop_map, round_n, tri_semantic_classes};
use crate::passes::semantic_optical::SemanticClass;

/// V3-1 report covering 3D ear pinna relief and sagittal cervicomental profile + `+35°` LBS flips.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EarCervicomentalV3Report {
    pub space: MeasureSpace,
    pub ear_protrusion_mm: f32,
    pub ear_thickness_mm: f32,
    pub helix_crest_mm: f32,
    pub scapha_trough_mm: f32,
    pub antihelix_ridge_mm: f32,
    pub concha_depth_mm: f32,
    pub concha_depth_ratio: f32,
    pub posterior_perf_count: usize,
    pub ear_hair_hits: usize,
    pub cervicomental_angle_deg: f32,
    pub submental_sag_mm: f32,
    pub jaw35_submental_flips: usize,
    pub hotspots: Vec<SightHotspot>,
    pub passed_ear_gate: bool,
    pub passed_cervicomental_gate: bool,
    pub passed_v3_1_gate: bool,
}

impl EarCervicomentalV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("ear_protrusion_mm", Json::from(round_n(self.ear_protrusion_mm, 100.0))),
            ("ear_thickness_mm", Json::from(round_n(self.ear_thickness_mm, 100.0))),
            ("helix_crest_mm", Json::from(round_n(self.helix_crest_mm, 100.0))),
            ("scapha_trough_mm", Json::from(round_n(self.scapha_trough_mm, 100.0))),
            ("antihelix_ridge_mm", Json::from(round_n(self.antihelix_ridge_mm, 100.0))),
            ("concha_depth_mm", Json::from(round_n(self.concha_depth_mm, 100.0))),
            ("concha_depth_ratio", Json::from(round_n(self.concha_depth_ratio, 1000.0))),
            ("posterior_perf_count", Json::from(self.posterior_perf_count)),
            ("ear_hair_hits", Json::from(self.ear_hair_hits)),
            ("cervicomental_angle_deg", Json::from(round_n(self.cervicomental_angle_deg, 100.0))),
            ("submental_sag_mm", Json::from(round_n(self.submental_sag_mm, 100.0))),
            ("jaw35_submental_flips", Json::from(self.jaw35_submental_flips)),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed_ear_gate", Json::from(self.passed_ear_gate)),
            ("passed_cervicomental_gate", Json::from(self.passed_cervicomental_gate)),
            ("passed_v3_1_gate", Json::from(self.passed_v3_1_gate)),
        ])
    }
}

/// Runs V3-1 ear pinna relief and cervicomental profile audit on `world_rest_pos` and optional
/// `+35°` pure-LBS jaw-open `world_jaw35_lbs_pos` in canonical head-frame coordinates.
pub fn audit_ear_cervicomental_v3(
    asset: &AssetIR,
    world_rest_pos: &[[f32; 3]],
    world_jaw35_lbs_pos: Option<&[[f32; 3]]>,
) -> EarCervicomentalV3Report {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if world_rest_pos.is_empty() || tris.is_empty() {
        return EarCervicomentalV3Report::default();
    }
    let frame = AnatomicalFrame::from_head(asset, world_rest_pos);
    let s_h = frame.scale.head_scale().max(1e-4);
    let inv_s = 1.0 / s_h;
    let map_buf = |buf: &[[f32; 3]]| -> Vec<[f32; 3]> {
        buf.iter().map(|&p| math3::scale(frame.to_local(p), inv_s)).collect()
    };
    let to_world = |cp: [f32; 3]| frame.to_world(math3::scale(cp, s_h));

    let rest_pos = map_buf(world_rest_pos);
    let jaw35_c = world_jaw35_lbs_pos.map(map_buf);
    let lm: BTreeMap<String, [f32; 3]> = synced_socket_map(asset, world_rest_pos)
        .into_iter()
        .map(|(k, v)| (k, math3::scale(frame.to_local(v), inv_s)))
        .collect();

    let tri_cls = tri_semantic_classes(asset, tris.len());
    let tri_loop = build_tri_loop_map(asset, tris.len());

    let ear = measure_ear_pinna(&rest_pos, tris, &tri_cls, &tri_loop, &lm);
    let (cervicomental_angle_deg, sag_canon_mm) =
        measure_cervicomental_sagittal(&rest_pos, tris, &tri_cls, &lm);
    let (jaw35_submental_flips, flip_hit) = jaw35_c.as_deref().map_or((0, None), |p35| {
        count_jaw35_submental_flips(asset, &rest_pos, p35, tris, &tri_cls, &tri_loop, &lm)
    });

    let passed_ear_gate = ear.concha_depth_ratio >= 0.42
        && ear.antihelix_ridge_mm >= 1.5
        && ear.posterior_perf_count == 0
        && ear.ear_hair_hits == 0;
    let passed_cervicomental_gate = (106.0..=122.0).contains(&cervicomental_angle_deg)
        && sag_canon_mm <= 2.5
        && jaw35_submental_flips == 0;

    let ear_pos = to_world(lm.get("head.ear_l.front").or_else(|| lm.get("head.ear_l.top")).copied().unwrap_or([0.075, 0.0, 0.0]));
    let menton_pos = to_world(lm.get("head.face.menton").copied().unwrap_or([0.0, -0.09, 0.08]));
    let mut hotspots = Vec::new();
    if ear.concha_depth_ratio < 0.42 {
        hotspots.push(SightHotspot::new("ear_concha_ratio", ear.concha_depth_ratio - 0.42, "ratio", ear_pos, "ear_l").with_loop_tag("face.ear"));
    }
    if ear.antihelix_ridge_mm < 1.5 {
        hotspots.push(SightHotspot::new("ear_antihelix", (ear.antihelix_ridge_mm - 1.5) * s_h, "mm", ear_pos, "ear_l").with_loop_tag("face.ear"));
    }
    if ear.posterior_perf_count > 0 {
        hotspots.push(SightHotspot::new("ear_posterior_perf", ear.posterior_perf_count as f32, "px", ear_pos, "ear_l").with_loop_tag("face.ear"));
    }
    if !(106.0..=122.0).contains(&cervicomental_angle_deg) {
        let d = if cervicomental_angle_deg > 122.0 { cervicomental_angle_deg - 122.0 } else { cervicomental_angle_deg - 106.0 };
        hotspots.push(SightHotspot::new("cervicomental_angle", d, "deg", menton_pos, "neck").with_loop_tag("face.neck"));
    }
    if sag_canon_mm > 2.5 {
        hotspots.push(SightHotspot::new("submental_sag", (sag_canon_mm - 2.5) * s_h, "mm", menton_pos, "neck").with_loop_tag("face.neck"));
    }
    if let Some((fpos_c, fverts)) = flip_hit {
        hotspots.push(SightHotspot::new("jaw35_flip", jaw35_submental_flips as f32, "px", to_world(fpos_c), "neck").with_loop_tag("face.neck").with_verts(fverts));
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    let space = if world_jaw35_lbs_pos.is_some() { MeasureSpace::Posed } else { MeasureSpace::Rest };

    EarCervicomentalV3Report {
        space,
        ear_protrusion_mm: ear.protrusion_mm * s_h,
        ear_thickness_mm: ear.thickness_mm * s_h,
        helix_crest_mm: ear.helix_crest_mm * s_h,
        scapha_trough_mm: ear.scapha_trough_mm * s_h,
        antihelix_ridge_mm: ear.antihelix_ridge_mm * s_h,
        concha_depth_mm: ear.concha_depth_mm * s_h,
        concha_depth_ratio: ear.concha_depth_ratio,
        posterior_perf_count: ear.posterior_perf_count,
        ear_hair_hits: ear.ear_hair_hits,
        cervicomental_angle_deg,
        submental_sag_mm: sag_canon_mm * s_h,
        jaw35_submental_flips,
        hotspots,
        passed_ear_gate,
        passed_cervicomental_gate,
        passed_v3_1_gate: passed_ear_gate && passed_cervicomental_gate,
    }
}

#[derive(Default)]
struct EarMetrics {
    protrusion_mm: f32,
    thickness_mm: f32,
    helix_crest_mm: f32,
    scapha_trough_mm: f32,
    antihelix_ridge_mm: f32,
    concha_depth_mm: f32,
    concha_depth_ratio: f32,
    posterior_perf_count: usize,
    ear_hair_hits: usize,
}

fn measure_ear_pinna(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    tri_loop: &[Option<String>],
    lm: &BTreeMap<String, [f32; 3]>,
) -> EarMetrics {
    let Some(&ear_top) = lm.get("head.ear_l.top") else { return EarMetrics::default() };
    let Some(&ear_bot) = lm.get("head.ear_l.bottom") else { return EarMetrics::default() };
    let ear_front = lm.get("head.ear_l.front").or_else(|| lm.get("head.face.tragion_l")).copied().unwrap_or([
        ear_top[0],
        0.5 * (ear_top[1] + ear_bot[1]),
        ear_top[2] + 0.014,
    ]);
    let ear_back = lm.get("head.ear_l.back").copied().unwrap_or([
        ear_top[0] + 0.012,
        0.5 * (ear_top[1] + ear_bot[1]),
        ear_front[2] - 0.032,
    ]);
    let base_x = lm.get("head.face.tragion_l").map_or(ear_front[0], |p| p[0]);

    let y_lo = ear_bot[1].min(ear_top[1]);
    let y_hi = ear_bot[1].max(ear_top[1]);
    let y_mid = 0.5 * (y_lo + y_hi);
    let z_back = ear_back[2].min(ear_front[2]);
    let z_front = ear_back[2].max(ear_front[2]);
    let ap_span = (z_front - z_back).max(0.018);

    let has_ear_loop = tri_loop.iter().any(|l| l.as_deref() == Some("face.ear"));
    let mut ear_tris: Vec<(usize, [f32; 3])> = Vec::new();
    let mut max_ear_x = base_x;
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let ctr = math3::scale(math3::add(math3::add(pos[a], pos[b]), pos[c]), 1.0 / 3.0);
        if ctr[0] <= 0.01 { continue; }
        let in_box = ctr[0] >= base_x - 0.018
            && ctr[1] >= y_lo - 0.010
            && ctr[1] <= y_hi + 0.010
            && ctr[2] >= z_back - 0.014
            && ctr[2] <= z_front + 0.010;
        let is_ear = if has_ear_loop {
            matches!(tri_loop[ti].as_deref(), Some("face.ear" | "face.ear_root")) && in_box
        } else {
            in_box
        };
        if !is_ear { continue; }
        let n = math3::normalize(math3::tri_normal(pos[a], pos[b], pos[c]));
        for &p in &[pos[a], pos[b], pos[c]] { max_ear_x = max_ear_x.max(p[0]); }
        ear_tris.push((ti, n));
    }

    let mut ear_hair_hits = 0usize;
    let mut seen_hair = vec![false; pos.len()];
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Hair { continue; }
        for &vi in &t {
            let v = vi as usize;
            if v >= pos.len() || seen_hair[v] { continue; }
            seen_hair[v] = true;
            let p = pos[v];
            let ax = p[0].abs();
            if ax >= base_x + 0.002
                && ax <= max_ear_x - 0.001
                && p[1] >= y_lo + 0.003
                && p[1] <= y_hi - 0.003
                && p[2] >= z_back + 0.002
                && p[2] <= z_front - 0.002
            {
                ear_hair_hits += 1;
            }
        }
    }

    const NBINS: usize = 24;
    let mut lat_max = [f32::NEG_INFINITY; NBINS];
    let mut med_min = [f32::INFINITY; NBINS];

    for &(ti, n) in &ear_tris {
        let t = tris[ti];
        let pts = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
        let Some((sa, sb)) = intersect_tri_y(pts[0], pts[1], pts[2], y_mid) else { continue };
        let ua = ((sa[2] - z_back) / ap_span).clamp(0.0, 0.9999);
        let ub = ((sb[2] - z_back) / ap_span).clamp(0.0, 0.9999);
        let ha = (sa[0] - base_x) * 1000.0;
        let hb = (sb[0] - base_x) * 1000.0;
        let steps = (((ub - ua).abs() * NBINS as f32 * 2.0) as usize).max(2);
        for k in 0..=steps {
            let frac = k as f32 / steps as f32;
            let u = ua + (ub - ua) * frac;
            let h_mm = ha + (hb - ha) * frac;
            let b = (dmath::floor(u * NBINS as f32) as usize).min(NBINS - 1);
            if n[0] > 0.10 { lat_max[b] = lat_max[b].max(h_mm); }
            else if n[0] < -0.15 { med_min[b] = med_min[b].min(h_mm); }
        }
    }

    fill_profile_gaps(&mut lat_max);

    let protrusion_mm = ((max_ear_x - base_x) * 1000.0).max(0.0);
    let mut thick_samples = Vec::new();
    let mut posterior_perf_count = 0usize;
    for b in 1..(NBINS - 2) {
        if lat_max[b].is_finite() && med_min[b].is_finite() {
            let dt = lat_max[b] - med_min[b];
            if dt < -0.10 { posterior_perf_count += 1; }
            else if dt > 0.0 { thick_samples.push(dt); }
        }
    }
    thick_samples.sort_by(|a, b| a.total_cmp(b));
    let thickness_mm = if !thick_samples.is_empty() {
        thick_samples[thick_samples.len() / 2].max(2.0)
    } else {
        (protrusion_mm * 0.45).max(3.0)
    };

    let h_post = lat_max.iter().copied().find(|v| v.is_finite()).unwrap_or(0.0);
    let h_ant = lat_max.iter().rev().copied().find(|v| v.is_finite()).unwrap_or(0.0);
    let mut rel = [f32::NEG_INFINITY; NBINS];
    for b in 0..NBINS {
        if lat_max[b].is_finite() {
            let u = (b as f32 + 0.5) / NBINS as f32;
            rel[b] = lat_max[b] - (h_post + (h_ant - h_post) * u);
        }
    }
    let bin_range = |u0: f32, u1: f32| -> (usize, usize) {
        let a = (dmath::floor(u0 * NBINS as f32) as usize).min(NBINS - 1);
        let b = (dmath::ceil(u1 * NBINS as f32) as usize).min(NBINS);
        (a, b.max(a + 1).min(NBINS))
    };
    let max_rel = |u0: f32, u1: f32| -> Option<f32> {
        let (a, b) = bin_range(u0, u1);
        rel[a..b].iter().copied().filter(|v| v.is_finite()).fold(None, |acc, v| Some(acc.map_or(v, |m: f32| m.max(v))))
    };
    let min_rel = |u0: f32, u1: f32| -> Option<f32> {
        let (a, b) = bin_range(u0, u1);
        rel[a..b].iter().copied().filter(|v| v.is_finite()).fold(None, |acc, v| Some(acc.map_or(v, |m: f32| m.min(v))))
    };

    let helix_crest_mm = lat_max[0..4].iter().copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max).max(0.0);
    let helix_rel = max_rel(0.00, 0.16).unwrap_or(0.0);
    let scapha_min = min_rel(0.16, 0.34).unwrap_or(helix_rel);
    let scapha_trough_mm = (helix_rel - scapha_min).max(0.0);
    let antihelix_peak = max_rel(0.36, 0.58).unwrap_or(scapha_min);
    let concha_min = min_rel(0.60, 0.88).unwrap_or(antihelix_peak);
    let antihelix_ridge_mm = (antihelix_peak - scapha_min).min(antihelix_peak - concha_min).max(0.0);
    let concha_depth_mm = (antihelix_peak.max(helix_rel) - concha_min).max(0.0);
    let concha_depth_ratio = if thickness_mm > 1e-3 { concha_depth_mm / thickness_mm } else { 0.0 };

    EarMetrics {
        protrusion_mm, thickness_mm, helix_crest_mm, scapha_trough_mm,
        antihelix_ridge_mm, concha_depth_mm, concha_depth_ratio, posterior_perf_count, ear_hair_hits,
    }
}

fn measure_cervicomental_sagittal(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    lm: &BTreeMap<String, [f32; 3]>,
) -> (f32, f32) {
    let Some(&menton) = lm.get("head.face.menton") else { return (0.0, 0.0) };
    let (y_lo, y_hi) = (menton[1] - 0.105, menton[1] + 0.006);
    let (z_lo, z_hi) = (menton[2] - 0.115, menton[2] + 0.025);

    let mut pts: Vec<[f32; 2]> = Vec::new();
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        let (p0, p1, p2) = (pos[a], pos[b], pos[c]);
        if p0[0].min(p1[0]).min(p2[0]) > 0.001 || p0[0].max(p1[0]).max(p2[0]) < -0.001 { continue; }
        if p0[1].max(p1[1]).max(p2[1]) < y_lo || p0[1].min(p1[1]).min(p2[1]) > y_hi { continue; }
        if let Some((sa, sb)) = intersect_tri_x0(p0, p1, p2) {
            for p in [sa, sb, math3::scale(math3::add(sa, sb), 0.5)] {
                if p[1] >= y_lo && p[1] <= y_hi && p[2] >= z_lo && p[2] <= z_hi {
                    pts.push([p[2] * 1000.0, p[1] * 1000.0]);
                }
            }
        }
    }
    if pts.len() < 6 { return (0.0, 0.0); }

    let (menton_y_mm, menton_z_mm) = (menton[1] * 1000.0, menton[2] * 1000.0);
    let mut bins: BTreeMap<i32, f32> = BTreeMap::new();
    for &[z, y] in &pts {
        let dy = (menton_y_mm - y).clamp(0.0, 100.0);
        let key = dmath::round(dy * 0.5) as i32;
        bins.entry(key).and_modify(|e| *e = e.max(z)).or_insert(z);
    }
    let env: Vec<[f32; 2]> = bins.iter().map(|(&k, &z)| [z, menton_y_mm - (k as f32) * 2.0]).collect();
    if env.len() < 6 { return (0.0, 0.0); }

    let p_menton = env.iter().copied().filter(|p| (p[1] - menton_y_mm).abs() <= 6.0)
        .max_by(|a, b| a[0].total_cmp(&b[0])).unwrap_or([menton_z_mm, menton_y_mm]);
    let p_neck = env.iter().copied().filter(|p| p[1] <= menton_y_mm - 62.0 && p[1] >= menton_y_mm - 96.0)
        .min_by(|a, b| (a[1] - (menton_y_mm - 80.0)).abs().total_cmp(&(b[1] - (menton_y_mm - 80.0)).abs()))
        .unwrap_or(*env.last().unwrap());

    let chord = [p_neck[0] - p_menton[0], p_neck[1] - p_menton[1]];
    let chord_len = (chord[0] * chord[0] + chord[1] * chord[1]).sqrt().max(1.0);
    let post_n = [chord[1] / chord_len, -chord[0] / chord_len];
    let p_cerv = env.iter().copied().filter(|p| p[1] <= menton_y_mm - 10.0 && p[1] >= menton_y_mm - 56.0)
        .max_by(|a, b| {
            let da = (a[0] - p_menton[0]) * post_n[0] + (a[1] - p_menton[1]) * post_n[1];
            let db = (b[0] - p_menton[0]) * post_n[0] + (b[1] - p_menton[1]) * post_n[1];
            da.total_cmp(&db)
        })
        .unwrap_or(env[env.len() / 2]);

    let v1 = [p_menton[0] - p_cerv[0], p_menton[1] - p_cerv[1]];
    let v2 = [p_neck[0] - p_cerv[0], p_neck[1] - p_cerv[1]];
    let l1 = (v1[0] * v1[0] + v1[1] * v1[1]).sqrt();
    let l2 = (v2[0] * v2[0] + v2[1] * v2[1]).sqrt();
    let angle_deg = if l1 > 1.0 && l2 > 1.0 {
        let cos_a = ((v1[0] * v2[0] + v1[1] * v2[1]) / (l1 * l2)).clamp(-1.0, 1.0);
        dmath::acos(cos_a) * (180.0 / core::f32::consts::PI)
    } else {
        180.0
    };

    let sub = [p_cerv[0] - p_menton[0], p_cerv[1] - p_menton[1]];
    let sub_len = (sub[0] * sub[0] + sub[1] * sub[1]).sqrt().max(1.0);
    let sag_n = [-sub[1] / sub_len, sub[0] / sub_len];
    let mut max_sag = 0.0f32;
    for &[z, y] in &pts {
        if z < p_cerv[0] - 1.0 || z > p_menton[0] + 1.0 { continue; }
        if y < p_cerv[1] - 15.0 || y > p_menton[1] + 2.0 { continue; }
        let t = ((z - p_menton[0]) * sub[0] + (y - p_menton[1]) * sub[1]) / (sub_len * sub_len);
        if (0.08..=0.92).contains(&t) {
            let proj_sag = (z - p_menton[0]) * sag_n[0] + (y - p_menton[1]) * sag_n[1];
            if proj_sag > max_sag { max_sag = proj_sag; }
        }
    }
    (angle_deg, max_sag)
}

type FlipHotspot = ([f32; 3], Vec<u32>);

fn count_jaw35_submental_flips(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    tri_loop: &[Option<String>],
    lm: &BTreeMap<String, [f32; 3]>,
) -> (usize, Option<FlipHotspot>) {
    let nv = rest_pos.len().min(posed_pos.len());
    let menton = lm.get("head.face.menton").copied().unwrap_or([0.0, -0.09, 0.08]);
    let jaw_bone = asset.skeleton.as_ref().and_then(|s| s.find("jaw")).map(|i| i as u16);
    let jaw_weight = |vi: usize| -> f32 {
        let (Some(jb), Some(skin)) = (jaw_bone, asset.geometry.skin.as_ref()) else { return 0.0 };
        match skin {
            specula_asset_ir::SkinWeightsIR::Four { joints, weights } => {
                joints.get(vi).zip(weights.get(vi)).map_or(0.0, |(js, ws)| (0..4).filter(|&k| js[k] == jb).map(|k| ws[k]).sum())
            }
            specula_asset_ir::SkinWeightsIR::Eight { joints, weights } => {
                joints.get(vi).zip(weights.get(vi)).map_or(0.0, |(js, ws)| (0..8).filter(|&k| js[k] == jb).map(|k| ws[k]).sum())
            }
        }
    };
    let rot_x = |v: [f32; 3], deg: f32| -> [f32; 3] {
        let (sn, cs) = dmath::sin_cos(deg.to_radians());
        [v[0], v[1] * cs - v[2] * sn, v[1] * sn + v[2] * cs]
    };
    let (mut flips, mut first_hit) = (0usize, None);
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let ctr = math3::scale(math3::add(math3::add(rest_pos[a], rest_pos[b]), rest_pos[c]), 1.0 / 3.0);
        let in_zone = ctr[1] >= menton[1] - 0.105 && ctr[1] <= menton[1] + 0.025 && ctr[2] >= menton[2] - 0.12;
        if !in_zone && !matches!(tri_loop[ti].as_deref(), Some("face.neck" | "face.jaw_border")) { continue; }
        if !in_zone { continue; }
        let n0 = math3::tri_normal(rest_pos[a], rest_pos[b], rest_pos[c]);
        let n1 = math3::tri_normal(posed_pos[a], posed_pos[b], posed_pos[c]);
        let (l0, l1) = (math3::length(n0), math3::length(n1));
        if l0 < 1e-8 { continue; }
        let avg_jw = ((jaw_weight(a) + jaw_weight(b) + jaw_weight(c)) / 3.0).clamp(0.0, 1.0);
        let expected = rot_x(n0, 35.0 * avg_jw);
        if l1 < 1e-10 || math3::dot(expected, n1) <= 0.0 {
            flips += 1;
            if first_hit.is_none() {
                let p_ctr = math3::scale(math3::add(math3::add(posed_pos[a], posed_pos[b]), posed_pos[c]), 1.0 / 3.0);
                first_hit = Some((p_ctr, vec![t[0], t[1], t[2]]));
            }
        }
    }
    (flips, first_hit)
}

fn fill_profile_gaps(vals: &mut [f32]) {
    let n = vals.len();
    for i in 0..n {
        if vals[i].is_finite() { continue; }
        let left = (0..i).rev().find(|&j| vals[j].is_finite());
        let right = ((i + 1)..n).find(|&j| vals[j].is_finite());
        vals[i] = match (left, right) {
            (Some(l), Some(r)) => {
                let t = (i - l) as f32 / (r - l) as f32;
                vals[l] * (1.0 - t) + vals[r] * t
            }
            (Some(l), None) => vals[l],
            (None, Some(r)) => vals[r],
            (None, None) => f32::NEG_INFINITY,
        };
    }
}

fn intersect_tri_x0(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    intersect_tri_plane_axis(p0, p1, p2, 0, 0.0)
}

fn intersect_tri_y(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], y0: f32) -> Option<([f32; 3], [f32; 3])> {
    intersect_tri_plane_axis(p0, p1, p2, 1, y0)
}

fn intersect_tri_plane_axis(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    axis: usize,
    val: f32,
) -> Option<([f32; 3], [f32; 3])> {
    let pts = [p0, p1, p2];
    let d = [p0[axis] - val, p1[axis] - val, p2[axis] - val];
    let mut hits = [[0.0f32; 3]; 3];
    let mut nh = 0usize;
    for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
        let (di, dj) = (d[i], d[j]);
        if di.abs() < 1e-7 {
            if nh < 3 { hits[nh] = pts[i]; nh += 1; }
        } else if (di < 0.0 && dj > 0.0) || (di > 0.0 && dj < 0.0) {
            let t = di / (di - dj);
            if nh < 3 {
                hits[nh] = math3::add(pts[i], math3::scale(math3::sub(pts[j], pts[i]), t));
                nh += 1;
            }
        }
    }
    if nh >= 2 { Some((hits[0], hits[1])) } else { None }
}

#[cfg(test)]
#[path = "craft_v3_profile_tests.rs"]
mod tests;
