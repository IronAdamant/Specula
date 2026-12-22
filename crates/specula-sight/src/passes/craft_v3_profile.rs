//! Superhuman Sight v3 Sensor V3-1: Ear Pinna Relief & Cervicomental Profile (`craft_v3_profile`).
//!
//! Operates strictly on bare `SemanticClass::Skin` (`hide_hair_cards: true`) to measure:
//! - 3D ear axial cross-section relief (`helix_crest_mm`, `scapha_trough_mm`, `antihelix_ridge_mm`,
//!   `concha_depth_mm`, `concha_depth_ratio`), posterior pinna perforation count, and `ear_boxes`
//!   hair-card collisions.
//! - `x = 0` sagittal rest cervicomental angle (`deg`), submental sag (`mm`), and `+35°` pure-LBS
//!   submental/neck-zone triangle flips.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, zero `unsafe`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::craft_v3_common::{
    build_tri_loop_map, round_n, socket_map, tri_semantic_classes,
};
use crate::passes::semantic_optical::SemanticClass;

/// V3-1 report covering 3D ear pinna relief and sagittal cervicomental profile + `+35°` LBS flips.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EarCervicomentalV3Report {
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
    pub passed_ear_gate: bool,
    pub passed_cervicomental_gate: bool,
    pub passed_v3_1_gate: bool,
}

impl EarCervicomentalV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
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
            ("passed_ear_gate", Json::from(self.passed_ear_gate)),
            ("passed_cervicomental_gate", Json::from(self.passed_cervicomental_gate)),
            ("passed_v3_1_gate", Json::from(self.passed_v3_1_gate)),
        ])
    }
}

/// Runs V3-1 ear pinna relief and cervicomental profile audit on `rest_pos` and optional
/// `+35°` pure-LBS jaw-open `jaw35_lbs_pos`.
pub fn audit_ear_cervicomental_v3(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    jaw35_lbs_pos: Option<&[[f32; 3]]>,
) -> EarCervicomentalV3Report {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if rest_pos.is_empty() || tris.is_empty() {
        return EarCervicomentalV3Report::default();
    }
    let lm = socket_map(asset);
    let tri_cls = tri_semantic_classes(asset, tris.len());
    let tri_loop = build_tri_loop_map(asset, tris.len());

    let ear = measure_ear_pinna(rest_pos, tris, &tri_cls, &tri_loop, &lm);
    let (cervicomental_angle_deg, submental_sag_mm) =
        measure_cervicomental_sagittal(rest_pos, tris, &tri_cls, &lm);
    let jaw35_submental_flips = jaw35_lbs_pos.map_or(0, |p35| {
        count_jaw35_submental_flips(asset, rest_pos, p35, tris, &tri_cls, &tri_loop, &lm)
    });

    let passed_ear_gate = ear.concha_depth_ratio >= 0.42
        && ear.antihelix_ridge_mm >= 1.5
        && ear.posterior_perf_count == 0
        && ear.ear_hair_hits == 0;
    let passed_cervicomental_gate = (106.0..=122.0).contains(&cervicomental_angle_deg)
        && submental_sag_mm <= 2.5
        && jaw35_submental_flips == 0;

    EarCervicomentalV3Report {
        ear_protrusion_mm: ear.protrusion_mm,
        ear_thickness_mm: ear.thickness_mm,
        helix_crest_mm: ear.helix_crest_mm,
        scapha_trough_mm: ear.scapha_trough_mm,
        antihelix_ridge_mm: ear.antihelix_ridge_mm,
        concha_depth_mm: ear.concha_depth_mm,
        concha_depth_ratio: ear.concha_depth_ratio,
        posterior_perf_count: ear.posterior_perf_count,
        ear_hair_hits: ear.ear_hair_hits,
        cervicomental_angle_deg,
        submental_sag_mm,
        jaw35_submental_flips,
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

    // Collect bare SemanticClass::Skin triangles belonging to left ear (prefer `face.ear` provenance).
    let has_ear_loop = tri_loop.iter().any(|l| l.as_deref() == Some("face.ear"));
    let mut ear_tris: Vec<(usize, [f32; 3])> = Vec::new();
    let mut max_ear_x = base_x;
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin {
            continue;
        }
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
            tri_loop[ti].as_deref() == Some("face.ear") && in_box
        } else {
            in_box
        };
        if !is_ear { continue; }
        let n = math3::normalize(math3::tri_normal(pos[a], pos[b], pos[c]));
        for &p in &[pos[a], pos[b], pos[c]] {
            max_ear_x = max_ear_x.max(p[0]);
        }
        ear_tris.push((ti, n));
    }

    // Check hair collisions inside left & right `ear_boxes`.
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

    // Slice mid-ear axial cross-section (`y_mid`) using exact interpolated triangle-plane segments
    // on lateral-facing (`n[0] > 0.10`) vs medial-facing (`n[0] < -0.15`) pinna triangles so sparse
    // 2-ring ears never suffer bin dropouts or cranial-wall contamination.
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
            if n[0] > 0.10 {
                lat_max[b] = lat_max[b].max(h_mm);
            } else if n[0] < -0.15 {
                med_min[b] = med_min[b].min(h_mm);
            }
        }
    }

    // Fill any single empty boundary bins by linear interpolation from valid pinna bins.
    fill_profile_gaps(&mut lat_max);

    let protrusion_mm = ((max_ear_x - base_x) * 1000.0).max(0.0);
    let mut thick_samples = Vec::new();
    let mut posterior_perf_count = 0usize;
    for b in 1..(NBINS - 2) {
        if lat_max[b].is_finite() && med_min[b].is_finite() {
            let dt = lat_max[b] - med_min[b];
            if dt < -0.10 {
                posterior_perf_count += 1;
            } else if dt > 0.0 {
                thick_samples.push(dt);
            }
        }
    }
    thick_samples.sort_by(|a, b| a.total_cmp(b));
    let thickness_mm = if !thick_samples.is_empty() {
        thick_samples[thick_samples.len() / 2].max(2.0)
    } else {
        (protrusion_mm * 0.45).max(3.0)
    };

    let bin_range = |u0: f32, u1: f32| -> (usize, usize) {
        let a = (dmath::floor(u0 * NBINS as f32) as usize).min(NBINS - 1);
        let b = (dmath::ceil(u1 * NBINS as f32) as usize).min(NBINS);
        (a, b.max(a + 1).min(NBINS))
    };
    let max_in = |u0: f32, u1: f32| -> Option<f32> {
        let (a, b) = bin_range(u0, u1);
        lat_max[a..b].iter().copied().filter(|v| v.is_finite()).fold(None, |acc, v| Some(acc.map_or(v, |m: f32| m.max(v))))
    };
    let min_in = |u0: f32, u1: f32| -> Option<f32> {
        let (a, b) = bin_range(u0, u1);
        lat_max[a..b].iter().copied().filter(|v| v.is_finite()).fold(None, |acc, v| Some(acc.map_or(v, |m: f32| m.min(v))))
    };

    let helix_crest_mm = max_in(0.00, 0.26).unwrap_or(0.0).max(0.0);
    let scapha_min = min_in(0.16, 0.44).unwrap_or(helix_crest_mm);
    let scapha_trough_mm = (helix_crest_mm - scapha_min).max(0.0);
    let antihelix_peak = max_in(0.32, 0.64).unwrap_or(scapha_min);
    let concha_min = min_in(0.56, 0.90).unwrap_or(antihelix_peak);
    // Antihelix must rise cleanly above BOTH scapha groove behind it and concha bowl ahead of it.
    let antihelix_ridge_mm = (antihelix_peak - scapha_min).min(antihelix_peak - concha_min).max(0.0);
    let concha_depth_mm = (antihelix_peak.max(helix_crest_mm) - concha_min).max(0.0);
    let concha_depth_ratio = if thickness_mm > 1e-3 { concha_depth_mm / thickness_mm } else { 0.0 };

    EarMetrics {
        protrusion_mm,
        thickness_mm,
        helix_crest_mm,
        scapha_trough_mm,
        antihelix_ridge_mm,
        concha_depth_mm,
        concha_depth_ratio,
        posterior_perf_count,
        ear_hair_hits,
    }
}

/// Extracts bare-skin `x = 0` sagittal contour from menton down the anterior neck to compute
/// cervicomental angle (`deg`) and submental sag (`mm`).
fn measure_cervicomental_sagittal(
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    lm: &BTreeMap<String, [f32; 3]>,
) -> (f32, f32) {
    let Some(&menton) = lm.get("head.face.menton") else { return (0.0, 0.0) };
    let y_lo = menton[1] - 0.105;
    let y_hi = menton[1] + 0.006;
    let z_lo = menton[2] - 0.115;
    let z_hi = menton[2] + 0.025;

    // Collect `x = 0` plane intersection points `(z_mm, y_mm)` on bare `SemanticClass::Skin`.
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
    if pts.len() < 6 {
        return (0.0, 0.0);
    }

    // Build anterior envelope `z_front(y)` in 2 mm vertical bins from `menton` down 96 mm.
    let menton_y_mm = menton[1] * 1000.0;
    let menton_z_mm = menton[2] * 1000.0;
    let mut bins: BTreeMap<i32, f32> = BTreeMap::new();
    for &[z, y] in &pts {
        let dy = (menton_y_mm - y).clamp(0.0, 100.0);
        let key = dmath::round(dy * 0.5) as i32; // 2 mm vertical resolution
        bins.entry(key).and_modify(|e| *e = e.max(z)).or_insert(z);
    }
    let env: Vec<[f32; 2]> = bins
        .iter()
        .map(|(&k, &z)| [z, menton_y_mm - (k as f32) * 2.0])
        .collect();
    if env.len() < 6 {
        return (0.0, 0.0);
    }

    // Menton anchor: front-most point near `menton_y`.
    let p_menton = env
        .iter()
        .copied()
        .filter(|p| (p[1] - menton_y_mm).abs() <= 6.0)
        .max_by(|a, b| a[0].total_cmp(&b[0]))
        .unwrap_or([menton_z_mm, menton_y_mm]);

    // Lower anterior neck anchor: 65..95 mm below menton.
    let p_neck = env
        .iter()
        .copied()
        .filter(|p| p[1] <= menton_y_mm - 62.0 && p[1] >= menton_y_mm - 96.0)
        .min_by(|a, b| (a[1] - (menton_y_mm - 80.0)).abs().total_cmp(&(b[1] - (menton_y_mm - 80.0)).abs()))
        .unwrap_or(*env.last().unwrap());

    // Cervical point (hyoid notch): point in `[menton_y - 56, menton_y - 10]` maximizing
    // posterior perpendicular distance behind the `p_menton -> p_neck` chord.
    let chord = [p_neck[0] - p_menton[0], p_neck[1] - p_menton[1]];
    let chord_len = (chord[0] * chord[0] + chord[1] * chord[1]).sqrt().max(1.0);
    // Inward (posterior) normal of downward chord `(dz, dy)` where `dy < 0`: `(+dy, -dz) / len` points `-Z`.
    let post_n = [chord[1] / chord_len, -chord[0] / chord_len];
    let p_cerv = env
        .iter()
        .copied()
        .filter(|p| p[1] <= menton_y_mm - 10.0 && p[1] >= menton_y_mm - 56.0)
        .max_by(|a, b| {
            let da = (a[0] - p_menton[0]) * post_n[0] + (a[1] - p_menton[1]) * post_n[1];
            let db = (b[0] - p_menton[0]) * post_n[0] + (b[1] - p_menton[1]) * post_n[1];
            da.total_cmp(&db)
        })
        .unwrap_or(env[env.len() / 2]);

    // Angle at `p_cerv` between ray `p_cerv -> p_menton` and ray `p_cerv -> p_neck`.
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

    // Submental sag: max outward (`-Y / +Z`) bulge below the taut `p_menton -> p_cerv` segment.
    let sub = [p_cerv[0] - p_menton[0], p_cerv[1] - p_menton[1]];
    let sub_len = (sub[0] * sub[0] + sub[1] * sub[1]).sqrt().max(1.0);
    // Outward-downward normal to `p_menton -> p_cerv` (which goes `-Z, -Y`): `(sub[1], -sub[0])` has `-Z`?
    // Wait: `sub = (dz < 0, dy < 0)`, so `(-sub[1], sub[0])` = `(+|dy|, -|dz|)` points `+Z, -Y` (outward & downward!).
    let sag_n = [-sub[1] / sub_len, sub[0] / sub_len];
    let mut max_sag = 0.0f32;
    for &[z, y] in &pts {
        if z < p_cerv[0] - 1.0 || z > p_menton[0] + 1.0 { continue; }
        if y < p_cerv[1] - 15.0 || y > p_menton[1] + 2.0 { continue; }
        let t = ((z - p_menton[0]) * sub[0] + (y - p_menton[1]) * sub[1]) / (sub_len * sub_len);
        if (0.08..=0.92).contains(&t) {
            let proj_sag = (z - p_menton[0]) * sag_n[0] + (y - p_menton[1]) * sag_n[1];
            if proj_sag > max_sag {
                max_sag = proj_sag;
            }
        }
    }
    (angle_deg, max_sag)
}

/// Counts flipped/inverted `SemanticClass::Skin` triangles in the submental/neck zone at `+35°`
/// pure LBS, comparing posed normal against the skinned-frame expected normal (matching `bend.rs`).
fn count_jaw35_submental_flips(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    tri_loop: &[Option<String>],
    lm: &BTreeMap<String, [f32; 3]>,
) -> usize {
    let nv = rest_pos.len().min(posed_pos.len());
    let menton = lm.get("head.face.menton").copied().unwrap_or([0.0, 1.56, 0.08]);
    let jaw_bone = asset.skeleton.as_ref().and_then(|s| s.find("jaw")).map(|i| i as u16);
    let jaw_weight = |vi: usize| -> f32 {
        let (Some(jb), Some(skin)) = (jaw_bone, asset.geometry.skin.as_ref()) else { return 0.0 };
        match skin {
            specula_asset_ir::SkinWeightsIR::Four { joints, weights } => {
                joints.get(vi).zip(weights.get(vi)).map_or(0.0, |(js, ws)| {
                    (0..4).filter(|&k| js[k] == jb).map(|k| ws[k]).sum()
                })
            }
            specula_asset_ir::SkinWeightsIR::Eight { joints, weights } => {
                joints.get(vi).zip(weights.get(vi)).map_or(0.0, |(js, ws)| {
                    (0..8).filter(|&k| js[k] == jb).map(|k| ws[k]).sum()
                })
            }
        }
    };
    let rot_x = |v: [f32; 3], deg: f32| -> [f32; 3] {
        let (sn, cs) = dmath::sin_cos(deg.to_radians());
        [v[0], v[1] * cs - v[2] * sn, v[1] * sn + v[2] * cs]
    };
    let mut flips = 0usize;
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let ctr = math3::scale(math3::add(math3::add(rest_pos[a], rest_pos[b]), rest_pos[c]), 1.0 / 3.0);
        let in_loop = matches!(tri_loop[ti].as_deref(), Some("face.neck" | "face.jaw_border"));
        let in_zone = (in_loop || (ctr[1] >= menton[1] - 0.105 && ctr[1] <= menton[1] + 0.025))
            && ctr[1] <= menton[1] + 0.025
            && ctr[1] >= menton[1] - 0.105
            && ctr[2] >= menton[2] - 0.12;
        if !in_zone { continue; }
        let n0 = math3::tri_normal(rest_pos[a], rest_pos[b], rest_pos[c]);
        let n1 = math3::tri_normal(posed_pos[a], posed_pos[b], posed_pos[c]);
        let l0 = math3::length(n0);
        let l1 = math3::length(n1);
        if l0 < 1e-8 { continue; }
        let avg_jw = ((jaw_weight(a) + jaw_weight(b) + jaw_weight(c)) / 3.0).clamp(0.0, 1.0);
        let expected = rot_x(n0, 35.0 * avg_jw);
        if l1 < 1e-10 || math3::dot(expected, n1) <= 0.0 {
            flips += 1;
        }
    }
    flips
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
mod tests {
    use super::*;
    use specula_asset_ir::{GeometryIR, MaterialSlotIR, SocketIR, SubmeshIR};

    #[test]
    fn v3_1_detects_cervicomental_sag_and_submental_flips() {
        let build_profile = |sag_mm: f32| -> AssetIR {
            let prof = [[0.090, 1.560], [0.067, 1.546 - sag_mm * 0.001], [0.044, 1.532], [0.046, 1.500], [0.050, 1.472]];
            let (mut positions, mut indices) = (Vec::new(), Vec::new());
            for &[z, y] in &prof { positions.push([-0.02, y, z]); positions.push([0.02, y, z]); }
            for r in 0..4u32 { let a = r * 2; indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]); }
            let n = positions.len();
            let mut asset = AssetIR::new("cerv_test");
            asset.geometry = GeometryIR {
                positions, normals: vec![[0.0, 0.0, 1.0]; n], indices,
                submeshes: vec![SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: 24, zone_bit: None }],
                ..GeometryIR::default()
            };
            asset.materials = vec![MaterialSlotIR { name: "skin_warrior".into(), ..MaterialSlotIR::default() }];
            asset.sockets = vec![SocketIR {
                name: "head.face.menton".into(), parent_joint: None, position: [0.0, 1.560, 0.090],
                rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new(),
            }];
            asset
        };
        let taut = build_profile(0.0);
        let rep_taut = audit_ear_cervicomental_v3(&taut, &taut.geometry.positions, Some(&taut.geometry.positions));
        assert!(rep_taut.passed_cervicomental_gate && rep_taut.submental_sag_mm <= 0.5, "taut failed: {rep_taut:?}");
        let saggy = build_profile(9.0);
        let rep_saggy = audit_ear_cervicomental_v3(&saggy, &saggy.geometry.positions, None);
        assert!(!rep_saggy.passed_cervicomental_gate && rep_saggy.submental_sag_mm > 5.0, "saggy failed: {rep_saggy:?}");
        let mut flipped = taut.geometry.positions.clone();
        flipped.swap(2, 4);
        flipped.swap(3, 5);
        let rep_flip = audit_ear_cervicomental_v3(&taut, &taut.geometry.positions, Some(&flipped));
        assert!(rep_flip.jaw35_submental_flips >= 2 && !rep_flip.passed_cervicomental_gate, "flip failed: {rep_flip:?}");
    }
}
