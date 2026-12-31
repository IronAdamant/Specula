//! Superhuman Elastic Soft-Tissue & Strain Distribution Audit (`elastic_audit`).
//!
//! Evaluates wide facial expressions (shout/smile) and perioral sphincter contractions (`Viseme::O`)
//! on an [`AssetIR`] to catch localized tearing, frozen cheeks while mouth corners stretch, area
//! collapse, triangle flips, and lip-over-teeth dental clipping. Enforces anisotropic physiological
//! sphincter membrane bounds (`l_u / l0_u in [0.24, 1.50]`, `l_v / l0_v in [0.78, 1.55]`,
//! `A / A0 >= 0.26`, `0` flips) on perioral sphincter rings while keeping strict isotropic
//! `l / l0 >= 0.50` on non-sphincter facial skin (`specula_core::dmath`, `BTreeMap` only).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::geom::resolve_socket_world;
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};

/// High-strain triangle hotspot pinpointed by loop provenance, triangle index, and posed mm xyz.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrainHotspot {
    pub loop_id: String,
    pub tri_idx: usize,
    pub xyz_mm: [f32; 3],
    pub edge_strain_pct: f32,
    pub tri_area_ratio: f32,
}

impl StrainHotspot {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("loop_id", Json::from(self.loop_id.as_str())),
            ("tri_idx", Json::from(self.tri_idx)),
            ("xyz_mm", Json::arr(self.xyz_mm.map(|v| Json::from(r2(v))))),
            ("edge_strain_pct", Json::from(r2(self.edge_strain_pct))),
            ("tri_area_ratio", Json::from(r3(self.tri_area_ratio))),
        ])
    }
}

/// Elastic deformation summary for one facial loop or landmark region.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegionElasticStats {
    pub region: String,
    pub tri_count: usize,
    pub max_edge_strain_pct: f32,
    pub p95_edge_strain_pct: f32,
    pub min_tri_area_ratio: f32,
    pub max_tri_area_ratio: f32,
    pub mean_disp_mm: f32,
    pub tangential_slide_mm: f32,
}

impl RegionElasticStats {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("region", Json::from(self.region.as_str())), ("tri_count", Json::from(self.tri_count)),
            ("max_edge_strain_pct", Json::from(r2(self.max_edge_strain_pct))),
            ("p95_edge_strain_pct", Json::from(r2(self.p95_edge_strain_pct))),
            ("min_tri_area_ratio", Json::from(r3(self.min_tri_area_ratio))),
            ("max_tri_area_ratio", Json::from(r3(self.max_tri_area_ratio))),
            ("mean_disp_mm", Json::from(r2(self.mean_disp_mm))),
            ("tangential_slide_mm", Json::from(r2(self.tangential_slide_mm))),
        ])
    }
}

/// Complete facial soft-tissue elasticity, cheek-sharing balance, and dental-arch clearance report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElasticAuditReport {
    pub space: MeasureSpace,
    pub max_edge_strain_pct: f32,
    pub p95_edge_strain_pct: f32,
    pub min_tri_area_ratio: f32,
    pub max_tri_area_ratio: f32,
    pub commissure_max_strain_pct: f32,
    pub buccal_cheek_mean_disp_mm: f32,
    pub buccal_cheek_p95_strain_pct: f32,
    pub commissure_over_cheek_strain_ratio: f32,
    pub dental_arch_clip_mm: f32,
    pub dental_arch_mean_clear_mm: f32,
    pub sphincter_min_circ_ratio: f32,
    pub sphincter_max_circ_ratio: f32,
    pub sphincter_min_radial_ratio: f32,
    pub sphincter_max_radial_ratio: f32,
    pub non_sphincter_min_edge_ratio: f32,
    pub flipped_tri_count: usize,
    pub regions: BTreeMap<String, RegionElasticStats>,
    pub top_hotspots: Vec<StrainHotspot>,
    pub hotspots: Vec<SightHotspot>,
    pub passed_strain_gate: bool,
}

impl ElasticAuditReport {
    pub fn to_json(&self) -> Json {
        let regs: Vec<(&str, Json)> = self.regions.iter().map(|(k, v)| (k.as_str(), v.to_json())).collect();
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("max_edge_strain_pct", Json::from(r2(self.max_edge_strain_pct))),
            ("p95_edge_strain_pct", Json::from(r2(self.p95_edge_strain_pct))),
            ("min_tri_area_ratio", Json::from(r3(self.min_tri_area_ratio))),
            ("max_tri_area_ratio", Json::from(r3(self.max_tri_area_ratio))),
            ("commissure_max_strain_pct", Json::from(r2(self.commissure_max_strain_pct))),
            ("buccal_cheek_mean_disp_mm", Json::from(r2(self.buccal_cheek_mean_disp_mm))),
            ("buccal_cheek_p95_strain_pct", Json::from(r2(self.buccal_cheek_p95_strain_pct))),
            ("commissure_over_cheek_strain_ratio", Json::from(r2(self.commissure_over_cheek_strain_ratio))),
            ("dental_arch_clip_mm", Json::from(r2(self.dental_arch_clip_mm))),
            ("dental_arch_mean_clear_mm", Json::from(r2(self.dental_arch_mean_clear_mm))),
            ("sphincter_min_circ_ratio", Json::from(r3(self.sphincter_min_circ_ratio))),
            ("sphincter_max_circ_ratio", Json::from(r3(self.sphincter_max_circ_ratio))),
            ("sphincter_min_radial_ratio", Json::from(r3(self.sphincter_min_radial_ratio))),
            ("sphincter_max_radial_ratio", Json::from(r3(self.sphincter_max_radial_ratio))),
            ("non_sphincter_min_edge_ratio", Json::from(r3(self.non_sphincter_min_edge_ratio))),
            ("flipped_tri_count", Json::from(self.flipped_tri_count)),
            ("regions", Json::obj(regs)),
            ("top_hotspots", Json::arr(self.top_hotspots.iter().map(StrainHotspot::to_json))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed_strain_gate", Json::from(self.passed_strain_gate)),
        ])
    }
}

struct RegAcc { strains: Vec<f32>, max_s: f32, min_a: f32, max_a: f32, disp_mm: f64, slide_mm: f64 }

struct SphincterFrame {
    stom: [f32; 3],
    e_right: [f32; 3],
    e_up: [f32; 3],
    half_mw: f32,
    corner_droop: f32,
}

/// Audits facial skin elasticity, cheek load-sharing, and lip-over-teeth dental-arch clearance.
pub fn audit_facial_elasticity(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
) -> ElasticAuditReport {
    let nv = rest_pos.len().min(posed_pos.len());
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    if nv == 0 || tris.is_empty() {
        return ElasticAuditReport {
            space: MeasureSpace::Posed,
            min_tri_area_ratio: 1.0, max_tri_area_ratio: 1.0,
            sphincter_min_circ_ratio: 1.0, sphincter_max_circ_ratio: 1.0,
            sphincter_min_radial_ratio: 1.0, sphincter_max_radial_ratio: 1.0,
            non_sphincter_min_edge_ratio: 1.0, passed_strain_gate: true,
            ..ElasticAuditReport::default()
        };
    }

    let (tri_cls, vert_cls, has_skin) = classify_semantics(asset, tris.len(), nv);
    let lm: BTreeMap<&str, [f32; 3]> =
        asset.sockets.iter().map(|s| (s.name.as_str(), resolve_socket_world(asset, s).0)).collect();
    let face_bbox = compute_face_bbox(&lm);
    let loop_map = build_loop_map(asset, tris);

    let (mut sph_samples, mut weld_map, mut weld_id) = (Vec::new(), BTreeMap::<[i64; 3], usize>::new(), vec![0usize; nv]);
    let mut r_scale = 0.0f64;
    for &p in rest_pos {
        if is_finite3(p) { r_scale = r_scale.max(f64::from(p[0].abs().max(p[1].abs()).max(p[2].abs()))); }
    }
    let q_weld = 1e5 / r_scale.max(1e-3);
    for (vi, &p) in rest_pos.iter().enumerate() {
        if is_finite3(p) {
            let key = [dmath::round_f64(f64::from(p[0]) * q_weld) as i64, dmath::round_f64(f64::from(p[1]) * q_weld) as i64, dmath::round_f64(f64::from(p[2]) * q_weld) as i64];
            let next = weld_map.len();
            weld_id[vi] = *weld_map.entry(key).or_insert(next);
        }
    }
    for (ti, &t) in tris.iter().enumerate() {
        if !(tri_cls[ti] == SemanticClass::Skin || (!has_skin && tri_cls[ti] == SemanticClass::Other)) { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let (r0, r1, r2, p0, p1, p2) = (rest_pos[a], rest_pos[b], rest_pos[c], posed_pos[a], posed_pos[b], posed_pos[c]);
        if ![r0, r1, r2, p0, p1, p2].iter().all(|v| is_finite3(*v)) { continue; }
        let c_rest = math3::scale(math3::add(math3::add(r0, r1), r2), 1.0 / 3.0);
        if let Some((lo, hi)) = face_bbox {
            if c_rest[0] < lo[0] || c_rest[0] > hi[0] || c_rest[1] < lo[1] || c_rest[1] > hi[1]
                || c_rest[2] < lo[2] || c_rest[2] > hi[2] { continue; }
        }
        let rn_raw = math3::cross(math3::sub(r1, r0), math3::sub(r2, r0));
        let r_area = 0.5 * math3::length(rn_raw);
        if !r_area.is_finite() || r_area <= 1e-10 { continue; }
        let reg = loop_map[ti].as_deref().unwrap_or_else(|| classify_region_geom(c_rest, &lm));
        sph_samples.push((c_rest, rn_raw, math3::sub(r1, r0), r_area, is_sphincter_region(&reg.to_ascii_lowercase())));
    }
    let sph_frame = build_sphincter_frame(&lm, &sph_samples);

    let (mut all_s, mut hotspots, mut reg_map) = (Vec::new(), Vec::new(), BTreeMap::<String, RegAcc>::new());
    let (mut max_s, mut min_a, mut max_a, mut gate_max_s, mut gate_min_a, mut non_finite_tris) =
        (0.0f32, f32::INFINITY, 0.0f32, 0.0f32, f32::INFINITY, 0usize);
    let (mut sph_min_u, mut sph_max_u, mut sph_min_v, mut sph_max_v) = (f32::INFINITY, 0.0f32, f32::INFINITY, 0.0f32);
    let (mut non_sph_min_e, mut non_sph_max_e) = (f32::INFINITY, 0.0f32);
    let (mut sph_bounds_ok, mut flipped_tris) = (true, 0usize);
    type DihedralEntry = ([f32; 3], [f32; 3], u8);
    let mut edge_dihedrals: BTreeMap<(usize, usize), Vec<DihedralEntry>> = BTreeMap::new();
    let (mut perioral_mask, mut oral_cavity_mask) = (vec![false; nv], vec![false; nv]);

    for (ti, &t) in tris.iter().enumerate() {
        if !(tri_cls[ti] == SemanticClass::Skin || (!has_skin && tri_cls[ti] == SemanticClass::Other)) { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let (r0, r1, r2) = (rest_pos[a], rest_pos[b], rest_pos[c]);
        let (p0, p1, p2) = (posed_pos[a], posed_pos[b], posed_pos[c]);
        if ![r0, r1, r2, p0, p1, p2].iter().all(|v| is_finite3(*v)) {
            non_finite_tris += 1;
            continue;
        }
        let c_rest = math3::scale(math3::add(math3::add(r0, r1), r2), 1.0 / 3.0);
        if let Some((lo, hi)) = face_bbox {
            if c_rest[0] < lo[0] || c_rest[0] > hi[0] || c_rest[1] < lo[1] || c_rest[1] > hi[1]
                || c_rest[2] < lo[2] || c_rest[2] > hi[2] { continue; }
        }
        let re = [elen(r0, r1), elen(r1, r2), elen(r2, r0)];
        let rn_raw = math3::cross(math3::sub(r1, r0), math3::sub(r2, r0));
        let r_area = 0.5 * math3::length(rn_raw);
        if !re[0].is_finite() || !re[1].is_finite() || !re[2].is_finite() || !r_area.is_finite()
            || re[0] <= 1e-5 || re[1] <= 1e-5 || re[2] <= 1e-5 || r_area <= 1e-10 { continue; }

        let pe = [elen(p0, p1), elen(p1, p2), elen(p2, p0)];
        let er = [pe[0] / re[0], pe[1] / re[1], pe[2] / re[2]];
        let tri_s = ((pe[0] - re[0]).abs() / re[0] * 100.0)
            .max((pe[1] - re[1]).abs() / re[1] * 100.0)
            .max((pe[2] - re[2]).abs() / re[2] * 100.0);
        let pn_raw = math3::cross(math3::sub(p1, p0), math3::sub(p2, p0));
        let p_area = 0.5 * math3::length(pn_raw);
        let ar = p_area / r_area;
        if !tri_s.is_finite() || !ar.is_finite() { non_finite_tris += 1; continue; }
        let rn = math3::scale(rn_raw, 1.0 / (2.0 * r_area));
        let region = loop_map[ti].clone().unwrap_or_else(|| classify_region_geom(c_rest, &lm).to_owned());
        let rlow = region.to_ascii_lowercase();
        let is_internal_sac = rlow.contains("oral_cavity") || rlow.contains("oral") || rlow.contains("mucosa") || rlow.contains("eye_socket");
        if p_area <= 1e-11 {
            if !is_internal_sac { flipped_tris += 1; }
        } else if !is_internal_sac {
            let pn_u = math3::scale(pn_raw, 1.0 / (2.0 * p_area));
            let slit_side = if rlow.contains("upper_lip") || rlow.contains("eyelid_upper") {
                1u8
            } else if rlow.contains("lower_lip") || rlow.contains("eyelid_lower") {
                2u8
            } else if rlow.contains("commissure") || rlow.contains("mouth_corner") {
                let rel = math3::sub(c_rest, sph_frame.stom);
                let tx = (math3::dot(rel, sph_frame.e_right).abs() / sph_frame.half_mw.max(1e-5)).clamp(0.0, 1.0);
                if math3::dot(rel, sph_frame.e_up) >= sph_frame.corner_droop * tx * tx { 1u8 } else { 2u8 }
            } else {
                0u8
            };
            let (wa, wb, wc) = (weld_id[a], weld_id[b], weld_id[c]);
            for (wu, wv) in [(wa, wb), (wb, wc), (wc, wa)] {
                if wu != wv {
                    edge_dihedrals.entry(if wu < wv { (wu, wv) } else { (wv, wu) }).or_default().push((rn, pn_u, slit_side));
                }
            }
        }
        let c_posed = math3::scale(math3::add(math3::add(p0, p1), p2), 1.0 / 3.0);
        let disp = math3::sub(c_posed, c_rest);
        let disp_mm = math3::length(disp) * 1000.0;
        let slide_mm = math3::length(math3::sub(disp, math3::scale(rn, math3::dot(disp, rn)))) * 1000.0;
        if rlow.contains("oral_cavity") || rlow.contains("oral") || rlow.contains("mucosa") {
            oral_cavity_mask[a] = true; oral_cavity_mask[b] = true; oral_cavity_mask[c] = true;
        } else if is_perioral_dental_region(&rlow) {
            perioral_mask[a] = true; perioral_mask[b] = true; perioral_mask[c] = true;
        }
        if !is_internal_sac {
            gate_max_s = gate_max_s.max(tri_s);
            gate_min_a = gate_min_a.min(ar);
            if is_sphincter_region(&rlow) {
                let (lam_u, lam_v) = eval_sphincter_stretches(&sph_frame, c_rest, rn, &rlow, [r0, r1, r2], [p0, p1, p2]);
                sph_min_u = sph_min_u.min(lam_u); sph_max_u = sph_max_u.max(lam_u);
                sph_min_v = sph_min_v.min(lam_v); sph_max_v = sph_max_v.max(lam_v);
                let rad_lo = if lam_u <= 1.0 { 0.78 } else { 0.78 / dmath::pow(lam_u, 0.55) };
                let (e_min, e_max) = (er[0].min(er[1]).min(er[2]), er[0].max(er[1]).max(er[2]));
                if !(0.24..=1.50).contains(&lam_u) || lam_v < rad_lo || lam_v > 1.55 || e_min < 0.22 || e_max > 1.60 {
                    sph_bounds_ok = false;
                }
            } else {
                let (e_min, e_max) = (er[0].min(er[1]).min(er[2]), er[0].max(er[1]).max(er[2]));
                non_sph_min_e = non_sph_min_e.min(e_min);
                non_sph_max_e = non_sph_max_e.max(e_max);
            }
        }

        all_s.push(tri_s);
        max_s = max_s.max(tri_s); min_a = min_a.min(ar); max_a = max_a.max(ar);
        let acc = reg_map.entry(region.clone()).or_insert_with(|| RegAcc {
            strains: Vec::new(), max_s: 0.0, min_a: f32::INFINITY, max_a: 0.0, disp_mm: 0.0, slide_mm: 0.0,
        });
        acc.strains.push(tri_s);
        acc.max_s = acc.max_s.max(tri_s); acc.min_a = acc.min_a.min(ar); acc.max_a = acc.max_a.max(ar);
        acc.disp_mm += disp_mm as f64; acc.slide_mm += slide_mm as f64;
        hotspots.push(StrainHotspot {
            loop_id: region, tri_idx: ti, xyz_mm: math3::scale(c_posed, 1000.0),
            edge_strain_pct: tri_s, tri_area_ratio: ar,
        });
    }

    for ns in edge_dihedrals.values() {
        if ns.len() == 2 {
            let cross_slit = (ns[0].2 == 1 && ns[1].2 == 2) || (ns[0].2 == 2 && ns[1].2 == 1);
            if !cross_slit && math3::dot(ns[0].0, ns[1].0) > 0.75 && math3::dot(ns[0].1, ns[1].1) < -0.985 {
                flipped_tris += 1;
            }
        }
    }
    if !min_a.is_finite() { min_a = 1.0; max_a = 1.0; }
    if !gate_min_a.is_finite() { gate_min_a = min_a; gate_max_s = max_s; }
    if !sph_min_u.is_finite() { sph_min_u = 1.0; sph_max_u = 1.0; sph_min_v = 1.0; sph_max_v = 1.0; }
    let has_non_sph = non_sph_min_e.is_finite();
    if !has_non_sph { non_sph_min_e = 1.0; non_sph_max_e = 1.0; }
    let non_sph_ok = !has_non_sph || (non_sph_min_e >= 0.50 && non_sph_max_e <= 1.95);
    all_s.sort_by(|a, b| a.total_cmp(b));
    let p95 = percentile(&all_s, 0.95);

    let (mut regions, mut cheek_s) = (BTreeMap::new(), Vec::new());
    let (mut comm_max, mut cheek_disp, mut cheek_n) = (0.0f32, 0.0f64, 0usize);
    for (name, mut acc) in reg_map {
        acc.strains.sort_by(|a, b| a.total_cmp(b));
        let n = acc.strains.len();
        let low = name.to_ascii_lowercase();
        if low.contains("commissure") || low.contains("mouth_corner") || low.contains("lip_corner") {
            comm_max = comm_max.max(acc.max_s);
        }
        if low.contains("buccal") || low.contains("cheek") {
            cheek_s.extend_from_slice(&acc.strains); cheek_disp += acc.disp_mm; cheek_n += n;
        }
        regions.insert(name.clone(), RegionElasticStats {
            region: name, tri_count: n, max_edge_strain_pct: acc.max_s,
            p95_edge_strain_pct: percentile(&acc.strains, 0.95),
            min_tri_area_ratio: if acc.min_a.is_finite() { acc.min_a } else { 1.0 },
            max_tri_area_ratio: acc.max_a,
            mean_disp_mm: if n > 0 { (acc.disp_mm / n as f64) as f32 } else { 0.0 },
            tangential_slide_mm: if n > 0 { (acc.slide_mm / n as f64) as f32 } else { 0.0 },
        });
    }

    cheek_s.sort_by(|a, b| a.total_cmp(b));
    let cheek_p95 = percentile(&cheek_s, 0.95);
    let cheek_mean = if cheek_n > 0 { (cheek_disp / cheek_n as f64) as f32 } else { 0.0 };
    let comm_ratio = if comm_max <= 0.0 { 0.0 } else { comm_max / cheek_p95.max(1.0) };
    hotspots.sort_by(|a, b| b.edge_strain_pct.total_cmp(&a.edge_strain_pct).then_with(|| a.tri_idx.cmp(&b.tri_idx)));
    hotspots.truncate(5);
    let dental_skin_mask: Vec<bool> = (0..nv).map(|i| perioral_mask[i] && !oral_cavity_mask[i]).collect();
    let (dental_clip, dental_clear, dental_spot) = measure_dental_clearance(posed_pos, tris, &vert_cls, &dental_skin_mask);
    let mut sight_hotspots: Vec<SightHotspot> = hotspots
        .iter()
        .filter(|h| h.edge_strain_pct > 0.0 || h.tri_area_ratio < 0.25)
        .map(|h| {
            let verts = tris.get(h.tri_idx).map_or_else(Vec::new, |t| vec![t[0], t[1], t[2]]);
            SightHotspot::new("edge_strain", h.edge_strain_pct, "pct", math3::scale(h.xyz_mm, 0.001), "face_skin")
                .with_loop_tag(h.loop_id.strip_prefix("loop::").unwrap_or(h.loop_id.as_str()))
                .with_verts(verts)
        })
        .collect();
    if let Some((clip_v, clip_pos, clip_mm)) = dental_spot {
        sight_hotspots.push(
            SightHotspot::new("dental_clip", clip_mm, "mm", clip_pos, "lip_skin").with_verts(vec![clip_v]),
        );
    }
    sort_hotspots(&mut sight_hotspots, ResponseMode::Full.hotspot_cap());
    let passed_strain_gate = non_finite_tris == 0
        && !all_s.is_empty()
        && flipped_tris == 0
        && sph_bounds_ok
        && non_sph_ok
        && gate_max_s <= 95.0
        && gate_min_a >= 0.26
        && dental_clip <= 0.5;

    ElasticAuditReport {
        space: MeasureSpace::Posed,
        max_edge_strain_pct: max_s, p95_edge_strain_pct: p95,
        min_tri_area_ratio: min_a, max_tri_area_ratio: max_a,
        commissure_max_strain_pct: comm_max, buccal_cheek_mean_disp_mm: cheek_mean,
        buccal_cheek_p95_strain_pct: cheek_p95, commissure_over_cheek_strain_ratio: comm_ratio,
        dental_arch_clip_mm: dental_clip, dental_arch_mean_clear_mm: dental_clear,
        sphincter_min_circ_ratio: sph_min_u, sphincter_max_circ_ratio: sph_max_u,
        sphincter_min_radial_ratio: sph_min_v, sphincter_max_radial_ratio: sph_max_v,
        non_sphincter_min_edge_ratio: non_sph_min_e, flipped_tri_count: flipped_tris,
        regions, top_hotspots: hotspots, hotspots: sight_hotspots,
        passed_strain_gate,
    }
}

fn is_sphincter_region(low: &str) -> bool {
    low.contains("lip") || low.contains("commissure") || low.contains("mouth_corner")
        || low.contains("oral_cavity") || low.contains("oral") || low.contains("mucosa")
        || low.contains("sphincter")
}

type SphSample = ([f32; 3], [f32; 3], [f32; 3], f32, bool);

fn build_sphincter_frame(
    lm: &BTreeMap<&str, [f32; 3]>,
    samples: &[SphSample],
) -> SphincterFrame {
    let gl = lm.get("head.face.glabella").or_else(|| lm.get("head.glabella")).copied();
    let up_lm = gl.zip(find_stomion(lm)).map(|(g, s)| math3::sub(g, s)).or_else(|| {
        lm.get("head.mouth.upper_mid").zip(lm.get("head.mouth.lower_mid")).map(|(&u, &l)| math3::sub(u, l))
    });
    if let (Some(st), Some(up_raw)) = (find_stomion(lm), up_lm) {
        let lr_opt = match (lm.get("head.mouth.corner_l"), lm.get("head.mouth.corner_r")) {
            (Some(&cl), Some(&cr)) => Some((math3::sub(cl, cr), 0.5, math3::scale(math3::add(cl, cr), 0.5))),
            (Some(&cl), None) => Some((math3::sub(cl, st), 1.0, cl)),
            (None, Some(&cr)) => Some((math3::sub(st, cr), 1.0, cr)),
            (None, None) => None,
        };
        if let Some((lr_raw, half_k, c_avg)) = lr_opt {
            let up_u = if math3::length(up_raw) > 1e-5 { math3::normalize(up_raw) } else { [0.0, 1.0, 0.0] };
            let lr = math3::sub(lr_raw, math3::scale(up_u, math3::dot(lr_raw, up_u)));
            let lr_len = math3::length(lr);
            if lr_len > 1e-5 {
                let e_right = math3::scale(lr, 1.0 / lr_len);
                let up_orth = math3::sub(up_u, math3::scale(e_right, math3::dot(up_u, e_right)));
                if math3::length(up_orth) > 1e-5 {
                    let e_up = math3::normalize(up_orth);
                    return SphincterFrame {
                        stom: st,
                        e_right,
                        e_up,
                        half_mw: (half_k * lr_len).max(1e-4),
                        corner_droop: math3::dot(math3::sub(c_avg, st), e_up),
                    };
                }
            }
        }
    }
    // Intrinsic mesh-covariant 2D PCA fallback when sockets are omitted (exact SE(3)+scale+mirror invariance).
    let use_sph = samples.iter().filter(|s| s.4).count() >= 2;
    let (mut c_acc, mut n_acc, mut w_sum, mut e_seed) = ([0.0f64; 3], [0.0f64; 3], 0.0f64, None);
    for &(c, rn_raw, edge0, area, is_sph) in samples {
        if use_sph && !is_sph { continue; }
        let w = f64::from(area);
        for k in 0..3 { c_acc[k] += f64::from(c[k]) * w; n_acc[k] += f64::from(rn_raw[k]); }
        w_sum += w;
        if e_seed.is_none() && math3::length(edge0) > 1e-6 { e_seed = Some(edge0); }
    }
    if w_sum <= 1e-16 {
        return SphincterFrame { stom: [0.0; 3], e_right: [1.0, 0.0, 0.0], e_up: [0.0, 1.0, 0.0], half_mw: 0.026, corner_droop: 0.0 };
    }
    let stom = c_acc.map(|v| (v / w_sum) as f32);
    let nl = (n_acc[0] * n_acc[0] + n_acc[1] * n_acc[1] + n_acc[2] * n_acc[2]).sqrt();
    let n_fwd = if nl > 1e-12 { n_acc.map(|v| (v / nl) as f32) } else { [0.0, 0.0, 1.0] };
    let seed = e_seed.unwrap_or(if n_fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] });
    let s_proj = math3::sub(seed, math3::scale(n_fwd, math3::dot(seed, n_fwd)));
    let e_a = if math3::length(s_proj) > 1e-6 { math3::normalize(s_proj) } else { math3::normalize(math3::cross(if n_fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }, n_fwd)) };
    let e_b = math3::normalize(math3::cross(n_fwd, e_a));
    let (mut cxx, mut cxy, mut cyy) = (0.0f64, 0.0f64, 0.0f64);
    for &(c, _, _, area, is_sph) in samples {
        if use_sph && !is_sph { continue; }
        let d = math3::sub(c, stom);
        let (u, v, w) = (f64::from(math3::dot(d, e_a)), f64::from(math3::dot(d, e_b)), f64::from(area));
        cxx += w * u * u; cxy += w * u * v; cyy += w * v * v;
    }
    let (sa, ca) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * cxy, cxx - cyy));
    let v0 = math3::normalize(math3::add(math3::scale(e_a, ca as f32), math3::scale(e_b, sa as f32)));
    let v1 = math3::normalize(math3::add(math3::scale(e_a, -sa as f32), math3::scale(e_b, ca as f32)));
    let l0 = ca * ca * cxx + 2.0 * ca * sa * cxy + sa * sa * cyy;
    let l1 = sa * sa * cxx - 2.0 * ca * sa * cxy + ca * ca * cyy;
    let (e_right, e_up, l_maj) = if l0 >= l1 { (v0, v1, l0) } else { (v1, v0, l1) };
    let half_mw = (1.732 * (l_maj / w_sum).max(1e-10).sqrt() as f32).max(1e-4);
    SphincterFrame { stom, e_right, e_up, half_mw, corner_droop: 0.0 }
}

fn eval_sphincter_stretches(
    fr: &SphincterFrame,
    c_rest: [f32; 3],
    rn: [f32; 3],
    rlow: &str,
    r: [[f32; 3]; 3],
    p: [[f32; 3]; 3],
) -> (f32, f32) {
    let d = math3::sub(c_rest, fr.stom);
    let dx = math3::dot(d, fr.e_right);
    let dy_raw = math3::dot(d, fr.e_up);
    let eps = 0.04 * fr.half_mw;
    let dy = if dy_raw.abs() >= eps {
        dy_raw
    } else if rlow.contains("upper") {
        eps
    } else if rlow.contains("lower") {
        -eps
    } else if dy_raw >= 0.0 {
        eps
    } else {
        -eps
    };
    let f = 0.98 * fr.half_mw;
    let n2 = |x: f32, y: f32| {
        let l = (x * x + y * y).sqrt();
        if l > 1e-8 { (x / l, y / l) } else { (0.0, 1.0) }
    };
    let ((u1x, u1y), (u2x, u2y)) = (n2(dx + f, dy), n2(dx - f, dy));
    let (rx, ry) = n2(u1x + u2x, u1y + u2y);
    let u_3d = math3::add(math3::scale(fr.e_right, -ry), math3::scale(fr.e_up, rx));
    let u_proj = math3::sub(u_3d, math3::scale(rn, math3::dot(u_3d, rn)));
    let dr1 = math3::sub(r[1], r[0]);
    let dr2 = math3::sub(r[2], r[0]);
    let t_u = if math3::length(u_proj) > 1e-5 { math3::normalize(u_proj) } else { math3::normalize(dr1) };
    let t_v = math3::normalize(math3::cross(rn, t_u));
    let (u1, v1, u2, v2) = (math3::dot(dr1, t_u), math3::dot(dr1, t_v), math3::dot(dr2, t_u), math3::dot(dr2, t_v));
    let det = u1 * v2 - u2 * v1;
    if det.abs() <= 1e-12 { return (1.0, 1.0); }
    let inv = 1.0 / det;
    let (dp1, dp2) = (math3::sub(p[1], p[0]), math3::sub(p[2], p[0]));
    let fu = math3::scale(math3::sub(math3::scale(dp1, v2), math3::scale(dp2, v1)), inv);
    let fv = math3::scale(math3::sub(math3::scale(dp2, u1), math3::scale(dp1, u2)), inv);
    let (lam_u, lam_v) = (math3::length(fu), math3::length(fv));
    let w_mod = if rlow.contains("commissure") || rlow.contains("mouth_corner") {
        1.0
    } else {
        ((dx.abs() / fr.half_mw.max(1e-5) - 0.84) / 0.16).clamp(0.0, 1.0)
    };
    if w_mod <= 1e-4 {
        return (lam_u, lam_v);
    }
    let (c11, c22, c12) = (math3::dot(fu, fu), math3::dot(fv, fv), math3::dot(fu, fv));
    let tr = c11 + c22;
    let disc = ((c11 - c22) * (c11 - c22) + 4.0 * c12 * c12).max(0.0).sqrt();
    let sig_min = (0.5 * (tr - disc)).max(0.0).sqrt();
    let sig_max = (0.5 * (tr + disc)).max(0.0).sqrt();
    (lam_u * (1.0 - w_mod) + sig_min * w_mod, lam_v * (1.0 - w_mod) + sig_max * w_mod)
}

fn classify_semantics(asset: &AssetIR, tri_n: usize, nv: usize) -> (Vec<SemanticClass>, Vec<SemanticClass>, bool) {
    if asset.geometry.submeshes.is_empty() {
        return (vec![SemanticClass::Skin; tri_n], vec![SemanticClass::Skin; nv], true);
    }
    let (mut t_cls, mut v_cls, mut has_skin) = (vec![SemanticClass::Other; tri_n], vec![SemanticClass::Other; nv], false);
    let idx = &asset.geometry.indices;
    for sm in &asset.geometry.submeshes {
        let cls = classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        if cls == SemanticClass::Skin { has_skin = true; }
        let (s, e) = (sm.first_index as usize, (sm.first_index as usize + sm.index_count as usize).min(idx.len()));
        for slot in &mut t_cls[(s / 3).min(tri_n)..(e / 3).min(tri_n)] { *slot = cls; }
        for &vi in &idx[s..e] { if (vi as usize) < nv { v_cls[vi as usize] = cls; } }
    }
    (t_cls, v_cls, has_skin)
}

/// Maps each triangle to its narrowest `"loop::..."` provenance handle when present.
fn build_loop_map(asset: &AssetIR, tris: &[[u32; 3]]) -> Vec<Option<String>> {
    let mut out = vec![None; tris.len()];
    let Some(prov) = &asset.provenance else { return out };
    let mut entries: Vec<_> = prov.entries.iter().filter_map(|e| match &e.handle {
        HandleKind::DrivenBy(s) if s.strip_prefix("loop::").is_some() => {
            Some((s.as_str(), e.triangle_ranges.as_slice(), e.vertex_ranges.as_slice(), e.triangle_count))
        }
        _ => None,
    }).collect();
    entries.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(b.0)));
    for (name, tr, vr, _) in entries {
        if !tr.is_empty() {
            for &(s, e) in tr {
                for slot in &mut out[(s as usize).min(tris.len())..(e as usize).min(tris.len())] { *slot = Some(name.to_owned()); }
            }
        } else if !vr.is_empty() {
            for (ti, &t) in tris.iter().enumerate() {
                if t.iter().filter(|&&v| vr.iter().any(|&(s, e)| v >= s && v < e)).count() >= 2 { out[ti] = Some(name.to_owned()); }
            }
        }
    }
    out
}

fn find_stomion(lm: &BTreeMap<&str, [f32; 3]>) -> Option<[f32; 3]> {
    lm.get("head.mouth.stomion").copied()
        .or_else(|| lm.get("head.mouth.upper_mid").zip(lm.get("head.mouth.lower_mid")).map(|(&u, &l)| math3::scale(math3::add(u, l), 0.5)))
        .or_else(|| lm.get("head.mouth.corner_l").zip(lm.get("head.mouth.corner_r")).map(|(&l, &r)| math3::scale(math3::add(l, r), 0.5)))
}

fn compute_face_bbox(lm: &BTreeMap<&str, [f32; 3]>) -> Option<([f32; 3], [f32; 3])> {
    let gl = lm.get("head.face.glabella").or_else(|| lm.get("head.glabella")).copied();
    match (find_stomion(lm), gl) {
        (Some(s), Some(g)) => {
            let (fh, cx) = ((g[1] - s[1]).abs().max(0.055), 0.5 * (g[0] + s[0]));
            Some(([cx - fh * 1.45, s[1] - fh * 1.15, s[2].min(g[2]) - fh * 1.65],
                  [cx + fh * 1.45, g[1] + fh * 0.85, s[2].max(g[2]) + fh]))
        }
        (Some(s), None) => Some(([s[0] - 0.11, s[1] - 0.085, s[2] - 0.12], [s[0] + 0.11, s[1] + 0.14, s[2] + 0.08])),
        (None, Some(g)) => Some(([g[0] - 0.11, g[1] - 0.16, g[2] - 0.12], [g[0] + 0.11, g[1] + 0.06, g[2] + 0.08])),
        (None, None) => None,
    }
}

fn classify_region_geom(c: [f32; 3], lm: &BTreeMap<&str, [f32; 3]>) -> &'static str {
    let g = |k: &str| lm.get(k).copied();
    let glab = g("head.face.glabella").or_else(|| g("head.glabella"));
    let Some(st) = find_stomion(lm).or_else(|| glab.map(|p| [p[0], p[1] - 0.075, p[2]])) else { return "face.other" };
    let (cl, cr) = (g("head.mouth.corner_l").unwrap_or([st[0] + 0.026, st[1], st[2] - 0.008]), g("head.mouth.corner_r").unwrap_or([st[0] - 0.026, st[1], st[2] - 0.008]));
    let (ul, ll) = (g("head.mouth.upper_mid").unwrap_or([st[0], st[1] + 0.008, st[2] + 0.004]), g("head.mouth.lower_mid").unwrap_or([st[0], st[1] - 0.009, st[2] + 0.003]));
    let (al, ar) = (g("head.nose.ala_l").or_else(|| g("head.nose.wing_l")).unwrap_or([st[0] + 0.018, st[1] + 0.024, st[2] + 0.005]),
                    g("head.nose.ala_r").or_else(|| g("head.nose.wing_r")).unwrap_or([st[0] - 0.018, st[1] + 0.024, st[2] + 0.005]));
    let ch_y = g("head.cheek_l.apex").or_else(|| g("head.cheek_r.apex")).map_or(st[1] + 0.014, |p| p[1]);
    let chin = g("head.chin.pogonion").or_else(|| g("head.face.menton")).unwrap_or([st[0], st[1] - 0.044, st[2] - 0.006]);
    let (gl, gr) = (g("head.jaw.gonion_l").unwrap_or([st[0] + 0.056, st[1] - 0.028, st[2] - 0.062]), g("head.jaw.gonion_r").unwrap_or([st[0] - 0.056, st[1] - 0.028, st[2] - 0.062]));

    if elen(c, cl) <= 0.014 || elen(c, cr) <= 0.014 { return "face.mouth_commissure"; }
    let half_mw = (0.5 * (cl[0] - cr[0]).abs()).max(0.018);
    if (c[0] - st[0]).abs() <= half_mw + 0.004 && c[2] >= 0.5 * (cl[2] + cr[2]) - 0.012 {
        if c[1] >= st[1] && c[1] <= ul[1] + 0.014 { return "face.mouth_upper_lip"; }
        if c[1] < st[1] && c[1] >= ll[1] - 0.016 { return "face.mouth_lower_lip"; }
    }
    if dist_pt_seg(c, al, cl) <= 0.012 || dist_pt_seg(c, ar, cr) <= 0.012 { return "face.nasolabial"; }
    let ax = (c[0] - st[0]).abs();
    if ax >= half_mw * 0.85 && ax <= 0.075 && c[1] >= ll[1] - 0.012 && c[1] <= ch_y + 0.020 && c[2] >= st[2] - 0.068 {
        return "face.cheek_buccal";
    }
    if dist_pt_seg(c, chin, gl) <= 0.020 || dist_pt_seg(c, chin, gr) <= 0.020 || c[1] <= chin[1] + 0.014 {
        return "face.jaw_border";
    }
    "face.other"
}

fn is_perioral_dental_region(low: &str) -> bool {
    low.contains("mouth_upper_lip") || low.contains("mouth_lower_lip")
        || low.contains("mouth_commissure") || low.contains("cheek_buccal")
        || low.contains("nasolabial") || low.contains("lip")
}

type DentalClipHit = (u32, [f32; 3], f32);

fn measure_dental_clearance(
    posed: &[[f32; 3]], tris: &[[u32; 3]], vert_cls: &[SemanticClass], skin_mask: &[bool],
) -> (f32, f32, Option<DentalClipHit>) {
    let teeth_ids: Vec<usize> = (0..vert_cls.len()).filter(|&i| vert_cls[i] == SemanticClass::Teeth && is_finite3(posed[i])).collect();
    if teeth_ids.is_empty() { return (0.0, 0.0, None); }
    let mut nrms = vec![[0.0f32; 3]; posed.len()];
    let (mut teeth_n_acc, mut teeth_area2, mut skin_n_acc) = ([0.0f64; 3], 0.0f64, [0.0f64; 3]);
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < posed.len() && b < posed.len() && c < posed.len()
            && is_finite3(posed[a]) && is_finite3(posed[b]) && is_finite3(posed[c])
        {
            let n = math3::cross(math3::sub(posed[b], posed[a]), math3::sub(posed[c], posed[a]));
            nrms[a] = math3::add(nrms[a], n); nrms[b] = math3::add(nrms[b], n); nrms[c] = math3::add(nrms[c], n);
            if a < vert_cls.len() && b < vert_cls.len() && c < vert_cls.len()
                && vert_cls[a] == SemanticClass::Teeth && vert_cls[b] == SemanticClass::Teeth && vert_cls[c] == SemanticClass::Teeth
            {
                for k in 0..3 { teeth_n_acc[k] += f64::from(n[k]); }
                teeth_area2 += f64::from(math3::length(n));
            } else if skin_mask.get(a).copied().unwrap_or(false)
                || skin_mask.get(b).copied().unwrap_or(false)
                || skin_mask.get(c).copied().unwrap_or(false)
            {
                for k in 0..3 { skin_n_acc[k] += f64::from(n[k]); }
            }
        }
    }
    // SE(3)-invariant local dental arch frame: closed 3D tooth crowns have ∮ n dA == 0 by the
    // divergence theorem, so use open-sheet anterior perioral skin normals whenever tooth normals cancel.
    let tn_len = (teeth_n_acc[0] * teeth_n_acc[0] + teeth_n_acc[1] * teeth_n_acc[1] + teeth_n_acc[2] * teeth_n_acc[2]).sqrt();
    let sn_len = (skin_n_acc[0] * skin_n_acc[0] + skin_n_acc[1] * skin_n_acc[1] + skin_n_acc[2] * skin_n_acc[2]).sqrt();
    let arch_fwd = if tn_len.is_finite() && tn_len > 0.05 * teeth_area2.max(1e-10) {
        [(teeth_n_acc[0] / tn_len) as f32, (teeth_n_acc[1] / tn_len) as f32, (teeth_n_acc[2] / tn_len) as f32]
    } else if sn_len.is_finite() && sn_len > 1e-12 {
        [(skin_n_acc[0] / sn_len) as f32, (skin_n_acc[1] / sn_len) as f32, (skin_n_acc[2] / sn_len) as f32]
    } else {
        [0.0, 0.0, 1.0]
    };
    let inv_t = 1.0 / teeth_ids.len() as f64;
    let t_ctr = teeth_ids.iter().fold([0.0f64; 3], |acc, &i| [acc[0] + f64::from(posed[i][0]), acc[1] + f64::from(posed[i][1]), acc[2] + f64::from(posed[i][2])]).map(|v| (v * inv_t) as f32);
    let e_a = math3::normalize(math3::cross(if arch_fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }, arch_fwd));
    let e_b = math3::normalize(math3::cross(arch_fwd, e_a));
    let (mut cxx, mut cxy, mut cyy) = (0.0f64, 0.0f64, 0.0f64);
    for &ti in &teeth_ids { let d = math3::sub(posed[ti], t_ctr); let (u, v) = (f64::from(math3::dot(d, e_a)), f64::from(math3::dot(d, e_b))); cxx += u * u; cxy += u * v; cyy += v * v; }
    let (sa, ca) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * cxy, cxx - cyy));
    let (v0, v1) = (math3::normalize(math3::add(math3::scale(e_a, ca as f32), math3::scale(e_b, sa as f32))), math3::normalize(math3::add(math3::scale(e_a, -sa as f32), math3::scale(e_b, ca as f32))));
    let (arch_right, arch_up) = if ca * ca * cxx + 2.0 * ca * sa * cxy + sa * sa * cyy >= sa * sa * cxx - 2.0 * ca * sa * cxy + ca * ca * cyy { (v0, v1) } else { (v1, v0) };
    let to_local = |p: [f32; 3]| { let d = math3::sub(p, t_ctr); [math3::dot(d, arch_right), math3::dot(d, arch_up), math3::dot(d, arch_fwd)] };

    let (mut lmin, mut lmax) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for &ti in &teeth_ids { let lp = to_local(posed[ti]); lmin = math3::vmin(lmin, lp); lmax = math3::vmax(lmax, lp); }
    let (z_cut, pad_x, pad_y, pad_z_lo, pad_z_hi) = (lmin[2] + 0.35 * (lmax[2] - lmin[2]), ((lmax[0] - lmin[0]) * 0.18).max(0.002), ((lmax[1] - lmin[1]) * 0.22).max(0.0015), ((lmax[0] - lmin[0]) * 0.65).max(0.008), ((lmax[0] - lmin[0]) * 1.10).max(0.012));

    type LabialTri = ([[f32; 3]; 3], [f32; 3]);
    let mut labial_tris: Vec<LabialTri> = Vec::new();
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= vert_cls.len() || b >= vert_cls.len() || c >= vert_cls.len() { continue; }
        if vert_cls[a] != SemanticClass::Teeth || vert_cls[b] != SemanticClass::Teeth || vert_cls[c] != SemanticClass::Teeth { continue; }
        let (pa, pb, pc) = (posed[a], posed[b], posed[c]);
        let tn = math3::normalize(math3::cross(math3::sub(pb, pa), math3::sub(pc, pa)));
        if math3::length(tn) < 0.5 || math3::dot(tn, arch_fwd) < 0.15 { continue; }
        let ctr = math3::scale(math3::add(math3::add(pa, pb), pc), 1.0 / 3.0);
        let lctr = to_local(ctr);
        let rad_local = math3::normalize([lctr[0], 0.0, lctr[2] - (lmin[2] - 0.010)]);
        let radial = math3::normalize(math3::add(math3::scale(arch_right, rad_local[0]), math3::scale(arch_fwd, rad_local[2])));
        if lctr[2] < z_cut && math3::dot(tn, radial) < 0.25 { continue; }
        if math3::dot(tn, radial) < 0.15 { continue; }
        labial_tris.push(([pa, pb, pc], tn));
    }
    if labial_tris.is_empty() { return (0.0, 0.0, None); }

    let (mut max_clip, mut clear_sum, mut clear_n) = (0.0f32, 0.0f64, 0usize);
    let mut worst_clip: Option<(u32, [f32; 3], f32)> = None;
    for (si, &is_skin) in skin_mask.iter().enumerate() {
        if !is_skin || !is_finite3(posed[si]) { continue; }
        let p = posed[si];
        let lp = to_local(p);
        if lp[0] < lmin[0] - pad_x || lp[0] > lmax[0] + pad_x || lp[1] < lmin[1] || lp[1] > lmax[1]
            || lp[2] < lmin[2] - pad_z_lo || lp[2] > lmax[2] + pad_z_hi { continue; }
        let sn = math3::normalize(nrms[si]);
        if math3::length(sn) > 0.5 && math3::dot(sn, arch_fwd) < 0.15 { continue; }
        let mut best = (f32::INFINITY, [0.0f32; 3], arch_fwd);
        for &([pa, pb, pc], tn) in &labial_tris {
            let (d2, q) = closest_pt_tri(p, pa, pb, pc);
            if d2 < best.0 { best = (d2, q, tn); }
        }
        let lq = to_local(best.1);
        if (lp[0] - lq[0]).abs() <= pad_x && (lp[1] - lq[1]).abs() <= pad_y {
            let c_mm = math3::dot(math3::sub(p, best.1), best.2) * 1000.0;
            clear_sum += c_mm as f64; clear_n += 1;
            if c_mm < 0.0 && -c_mm > max_clip {
                max_clip = -c_mm;
                worst_clip = Some((si as u32, p, max_clip));
            }
        }
    }
    (max_clip, if clear_n > 0 { (clear_sum / clear_n as f64) as f32 } else { 0.0 }, worst_clip)
}

#[inline]
fn is_finite3(p: [f32; 3]) -> bool { p[0].is_finite() && p[1].is_finite() && p[2].is_finite() }

fn closest_pt_tri(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> (f32, [f32; 3]) {
    let d2 = |q: [f32; 3]| { let d = math3::sub(p, q); math3::dot(d, d) };
    let (ab, ac, ap) = (math3::sub(b, a), math3::sub(c, a), math3::sub(p, a));
    let (d1, d2a) = (math3::dot(ab, ap), math3::dot(ac, ap));
    if d1 <= 0.0 && d2a <= 0.0 { return (math3::dot(ap, ap), a); }
    let bp = math3::sub(p, b);
    let (d3, d4) = (math3::dot(ab, bp), math3::dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return (math3::dot(bp, bp), b); }
    let vc = d1 * d4 - d3 * d2a;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { let q = math3::add(a, math3::scale(ab, d1 / (d1 - d3).max(1e-20))); return (d2(q), q); }
    let cp = math3::sub(p, c);
    let (d5, d6) = (math3::dot(ab, cp), math3::dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return (math3::dot(cp, cp), c); }
    let vb = d5 * d2a - d1 * d6;
    if vb <= 0.0 && d2a >= 0.0 && d6 <= 0.0 { let q = math3::add(a, math3::scale(ac, d2a / (d2a - d6).max(1e-20))); return (d2(q), q); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 { let q = math3::add(b, math3::scale(math3::sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20))); return (d2(q), q); }
    let inv = 1.0 / (va + vb + vc).max(1e-20);
    let q = math3::add(a, math3::add(math3::scale(ab, vb * inv), math3::scale(ac, vc * inv)));
    (d2(q), q)
}

#[inline]
fn elen(a: [f32; 3], b: [f32; 3]) -> f32 { math3::length(math3::sub(b, a)) }
fn dist_pt_seg(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = math3::sub(b, a);
    let l2 = math3::dot(ab, ab);
    if l2 <= 1e-10 { return elen(p, a); }
    elen(p, math3::add(a, math3::scale(ab, (math3::dot(math3::sub(p, a), ab) / l2).clamp(0.0, 1.0))))
}
fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
}
#[inline]
fn r2(v: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 } }
#[inline]
fn r3(v: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * 1000.0) / 1000.0) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SocketIR, SubmeshIR};

    fn make_face_patch(with_loops: bool, with_teeth: bool) -> (AssetIR, Vec<[f32; 3]>) {
        let mut asset = AssetIR::new("test_face");
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        for iy in 0..=1 { for ix in 0..=4 { pos.push([0.020 + ix as f32 * 0.010, 1.560 + iy as f32 * 0.010, 0.085]); } }
        for ix in 0..4u32 { idx.extend_from_slice(&[ix, ix + 1, ix + 6, ix, ix + 6, ix + 5]); }
        let skin_n = idx.len() as u32;
        let mut subs = vec![SubmeshIR { name: "head_skin".into(), material_index: 0, first_index: 0, index_count: skin_n, zone_bit: None }];
        let mut mats = vec![MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() }];
        if with_teeth {
            let b = pos.len() as u32;
            pos.extend_from_slice(&[[0.018, 1.558, 0.080], [0.040, 1.558, 0.080], [0.040, 1.572, 0.080], [0.018, 1.572, 0.080]]);
            idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            subs.push(SubmeshIR { name: "teeth_upper".into(), material_index: 1, first_index: skin_n, index_count: 6, zone_bit: None });
            mats.push(MaterialSlotIR { name: "teeth_enamel".into(), ..MaterialSlotIR::default() });
        }
        asset.geometry.positions = pos.clone(); asset.geometry.indices = idx;
        asset.geometry.submeshes = subs; asset.materials = mats;
        if with_loops {
            asset.provenance = Some(ProvenanceTableIR { entries: vec![
                ProvenanceEntry { handle: HandleKind::DrivenBy("loop::mouth_commissure".into()), triangle_ranges: vec![(0, 4)], vertex_ranges: vec![(0, 3), (5, 8)], triangle_count: 4, vertex_count: 6 },
                ProvenanceEntry { handle: HandleKind::DrivenBy("loop::cheek_buccal".into()), triangle_ranges: vec![(4, 8)], vertex_ranges: vec![(2, 5), (7, 10)], triangle_count: 4, vertex_count: 6 },
            ]});
        } else {
            let sock = |n: &str, p: [f32; 3]| SocketIR { name: n.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
            asset.sockets = vec![sock("head.mouth.stomion", [0.0, 1.565, 0.088]), sock("head.mouth.corner_l", [0.028, 1.565, 0.085]),
                                 sock("head.face.glabella", [0.0, 1.640, 0.090]), sock("head.cheek_l.apex", [0.052, 1.572, 0.080])];
        }
        (asset, pos)
    }

    #[test]
    fn uniform_elastic_stretch_passes_gate_with_balanced_ratio() {
        let (asset, rest) = make_face_patch(true, true);
        let mut posed = rest.clone();
        for p in posed.iter_mut().take(10) { p[0] = 0.020 + (p[0] - 0.020) * 1.20; }
        let rep = audit_facial_elasticity(&asset, &rest, &posed);
        assert!(rep.passed_strain_gate && (rep.max_edge_strain_pct - 20.0).abs() < 0.5);
        assert!(rep.commissure_over_cheek_strain_ratio <= 1.25 && rep.buccal_cheek_mean_disp_mm > 1.0);
        assert_eq!(rep.dental_arch_clip_mm, 0.0);
        assert!((rep.dental_arch_mean_clear_mm - 5.0).abs() < 0.2);
        assert_eq!(rep.to_json().get("passed_strain_gate").and_then(Json::as_bool), Some(true));
    }

    #[test]
    fn localized_tearing_with_frozen_cheek_fails_and_pinpoints_hotspot() {
        let (asset, rest) = make_face_patch(true, true);
        let mut posed = rest.clone();
        posed[0][0] -= 0.045; posed[5][0] -= 0.045;
        let rep = audit_facial_elasticity(&asset, &rest, &posed);
        assert!(!rep.passed_strain_gate && rep.max_edge_strain_pct > 400.0);
        assert_eq!(rep.buccal_cheek_mean_disp_mm, 0.0);
        assert!(rep.commissure_over_cheek_strain_ratio > 400.0);
        assert_eq!(rep.top_hotspots[0].loop_id, "loop::mouth_commissure");
        assert!(rep.top_hotspots[0].tri_idx < 2 && rep.top_hotspots[0].xyz_mm[0] < 15.0);

        let mut clipped = rest.clone();
        for p in clipped.iter_mut().take(10) { p[2] = 0.077; }
        let clip_rep = audit_facial_elasticity(&asset, &rest, &clipped);
        assert!(!clip_rep.passed_strain_gate && (clip_rep.dental_arch_clip_mm - 3.0).abs() < 0.2);
    }

    #[test]
    fn rest_sulcus_below_dental_arch_and_oral_cavity_never_false_clip() {
        let (mut asset, mut rest) = make_face_patch(true, true);
        // Add recessed mentolabial-sulcus & oral_cavity quads behind z=0.080 (sulcus is 5 mm below teeth).
        let b = rest.len() as u32;
        rest.extend_from_slice(&[
            [0.020, 1.552, 0.077], [0.036, 1.552, 0.077], [0.036, 1.555, 0.078], [0.020, 1.555, 0.078],
            [0.020, 1.560, 0.074], [0.036, 1.560, 0.074], [0.036, 1.568, 0.074], [0.020, 1.568, 0.074],
        ]);
        let tri_start = (asset.geometry.indices.len() / 3) as u32;
        asset.geometry.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3, b + 4, b + 5, b + 6, b + 4, b + 6, b + 7]);
        asset.geometry.positions = rest.clone();
        asset.geometry.submeshes.push(SubmeshIR { name: "head_skin_extra".into(), material_index: 0, first_index: tri_start * 3, index_count: 12, zone_bit: None });
        asset.provenance.as_mut().unwrap().entries.extend([
            ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.mouth_lower_lip".into()), triangle_ranges: vec![(tri_start, tri_start + 2)], vertex_ranges: vec![], triangle_count: 2, vertex_count: 0 },
            ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.oral_cavity".into()), triangle_ranges: vec![(tri_start + 2, tri_start + 4)], vertex_ranges: vec![], triangle_count: 2, vertex_count: 0 },
        ]);
        let rep = audit_facial_elasticity(&asset, &rest, &rest);
        assert_eq!(rep.dental_arch_clip_mm, 0.0, "neutral rest sulcus + oral_cavity must never false-clip");
        assert!(rep.passed_strain_gate);
    }

    #[test]
    fn landmark_fallback_and_determinism_hold() {
        let (asset, rest) = make_face_patch(false, false);
        let mut posed = rest.clone();
        for p in &mut posed { p[0] = 0.020 + (p[0] - 0.020) * 1.15; p[1] += 0.002; }
        let (r1, r2) = (audit_facial_elasticity(&asset, &rest, &posed), audit_facial_elasticity(&asset, &rest, &posed));
        assert_eq!(r1, r2);
        assert_eq!(r1.to_json().to_string(), r2.to_json().to_string());
        assert!(r1.regions.contains_key("face.mouth_commissure") && r1.regions.contains_key("face.cheek_buccal") && r1.passed_strain_gate);
    }

    #[test]
    fn anisotropic_sphincter_allows_circumferential_trumpet_while_cheek_and_flips_fail() {
        let (mut asset, mut rest) = make_face_patch(false, false);
        // Position the 4x1 quad strip on the upper lip vermilion (`x in [-16, +16] mm, y in [1568, 1578] mm`)
        // above `stom = [0, 1565, 88] mm` inside `[corner_r = -28 mm, corner_l = +28 mm]`.
        rest.clear();
        for iy in 0..=1 {
            for ix in 0..=4 {
                rest.push([-0.016 + ix as f32 * 0.008, 1.568 + iy as f32 * 0.010, 0.085]);
            }
        }
        asset.geometry.positions = rest.clone();
        asset.sockets.push(SocketIR {
            name: "head.mouth.corner_r".into(),
            parent_joint: None,
            position: [-0.028, 1.565, 0.085],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            radius_m: 0.0,
            sweep_envelope: None,
            tags: BTreeMap::new(),
        });
        asset.provenance = Some(ProvenanceTableIR { entries: vec![
            ProvenanceEntry {
                handle: HandleKind::DrivenBy("loop::face.lip_vermilion".into()),
                triangle_ranges: vec![(0, 8)],
                vertex_ranges: vec![],
                triangle_count: 8,
                vertex_count: 10,
            },
        ]});
        // 0.30x circumferential (`[0.24, 1.50]`) x 0.92x radial (`[0.78, 1.55]`), A/A0 = 0.276 >= 0.26 -> PASS!
        let posed_oo: Vec<[f32; 3]> = rest.iter().map(|&p| {
            [p[0] * 0.30, 1.568 + (p[1] - 1.568) * 0.92, p[2]]
        }).collect();
        let rep_oo = audit_facial_elasticity(&asset, &rest, &posed_oo);
        assert!(rep_oo.passed_strain_gate, "physiological OO sphincter compression must pass: {:?}", rep_oo);
        assert!((rep_oo.sphincter_min_circ_ratio - 0.30).abs() < 0.04);
        assert!((rep_oo.sphincter_min_radial_ratio - 0.92).abs() < 0.04);
        assert_eq!(rep_oo.flipped_tri_count, 0);

        // Crushing radial lip thickness (`0.30x` radial Y, `0.92x` circ X) MUST fail (`lam_v < 0.78`)!
        let posed_crush: Vec<[f32; 3]> = rest.iter().map(|&p| {
            [p[0] * 0.92, 1.568 + (p[1] - 1.568) * 0.30, p[2]]
        }).collect();
        let rep_crush = audit_facial_elasticity(&asset, &rest, &posed_crush);
        assert!(!rep_crush.passed_strain_gate && rep_crush.sphincter_min_radial_ratio < 0.78);

        // Same 0.30x compression on non-sphincter cheek skin (`l/l0 < 0.50`) MUST fail!
        asset.provenance.as_mut().unwrap().entries[0].handle = HandleKind::DrivenBy("loop::face.cheek_buccal".into());
        let rep_cheek = audit_facial_elasticity(&asset, &rest, &posed_oo);
        assert!(!rep_cheek.passed_strain_gate && rep_cheek.non_sphincter_min_edge_ratio < 0.50);

        // Folding vertex 6 across edge (0, 5) flips triangle orientation -> MUST fail with flipped_tri_count > 0!
        asset.provenance.as_mut().unwrap().entries[0].handle = HandleKind::DrivenBy("loop::face.lip_vermilion".into());
        let mut flipped = rest.clone();
        flipped[6][0] = -0.024;
        let rep_flip = audit_facial_elasticity(&asset, &rest, &flipped);
        assert!(!rep_flip.passed_strain_gate && rep_flip.flipped_tri_count > 0);
    }
}
