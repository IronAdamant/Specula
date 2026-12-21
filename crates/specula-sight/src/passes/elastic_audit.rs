//! Superhuman Elastic Soft-Tissue & Strain Distribution Audit (`elastic_audit`).
//!
//! Evaluates wide facial expressions (shout/smile) on an [`AssetIR`] to catch localized tearing,
//! frozen cheeks while mouth corners stretch, area collapse, and lip-over-teeth dental clipping.
//! Reads `"loop::<name>"` `HandleKind::DrivenBy` provenance entries when present, falling back to
//! deterministic facial-landmark geometry otherwise (`specula_core::dmath`, `BTreeMap` only).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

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
    pub regions: BTreeMap<String, RegionElasticStats>,
    pub top_hotspots: Vec<StrainHotspot>,
    pub passed_strain_gate: bool,
}

impl ElasticAuditReport {
    pub fn to_json(&self) -> Json {
        let regs: Vec<(&str, Json)> = self.regions.iter().map(|(k, v)| (k.as_str(), v.to_json())).collect();
        Json::obj([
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
            ("regions", Json::obj(regs)),
            ("top_hotspots", Json::arr(self.top_hotspots.iter().map(StrainHotspot::to_json))),
            ("passed_strain_gate", Json::from(self.passed_strain_gate)),
        ])
    }
}

struct RegAcc { strains: Vec<f32>, max_s: f32, min_a: f32, max_a: f32, disp_mm: f64, slide_mm: f64 }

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
            min_tri_area_ratio: 1.0, max_tri_area_ratio: 1.0, passed_strain_gate: true,
            ..ElasticAuditReport::default()
        };
    }

    let (tri_cls, vert_cls, has_skin) = classify_semantics(asset, tris.len(), nv);
    let lm: BTreeMap<&str, [f32; 3]> =
        asset.sockets.iter().map(|s| (s.name.as_str(), resolve_socket_world(asset, s).0)).collect();
    let face_bbox = compute_face_bbox(&lm);
    let loop_map = build_loop_map(asset, tris);

    let (mut all_s, mut hotspots, mut reg_map) = (Vec::new(), Vec::new(), BTreeMap::<String, RegAcc>::new());
    let (mut max_s, mut min_a, mut max_a) = (0.0f32, f32::INFINITY, 0.0f32);
    let (mut perioral_mask, mut oral_cavity_mask) = (vec![false; nv], vec![false; nv]);

    for (ti, &t) in tris.iter().enumerate() {
        if !(tri_cls[ti] == SemanticClass::Skin || (!has_skin && tri_cls[ti] == SemanticClass::Other)) { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        let (r0, r1, r2) = (rest_pos[a], rest_pos[b], rest_pos[c]);
        let c_rest = math3::scale(math3::add(math3::add(r0, r1), r2), 1.0 / 3.0);
        if let Some((lo, hi)) = face_bbox {
            if c_rest[0] < lo[0] || c_rest[0] > hi[0] || c_rest[1] < lo[1] || c_rest[1] > hi[1]
                || c_rest[2] < lo[2] || c_rest[2] > hi[2] { continue; }
        }
        let re = [elen(r0, r1), elen(r1, r2), elen(r2, r0)];
        let rn_raw = math3::cross(math3::sub(r1, r0), math3::sub(r2, r0));
        let r_area = 0.5 * math3::length(rn_raw);
        if re[0] <= 1e-5 || re[1] <= 1e-5 || re[2] <= 1e-5 || r_area <= 1e-10 { continue; }

        let (p0, p1, p2) = (posed_pos[a], posed_pos[b], posed_pos[c]);
        let pe = [elen(p0, p1), elen(p1, p2), elen(p2, p0)];
        let tri_s = ((pe[0] - re[0]).abs() / re[0] * 100.0)
            .max((pe[1] - re[1]).abs() / re[1] * 100.0)
            .max((pe[2] - re[2]).abs() / re[2] * 100.0);
        let ar = (0.5 * math3::length(math3::cross(math3::sub(p1, p0), math3::sub(p2, p0)))) / r_area;
        let rn = math3::scale(rn_raw, 1.0 / (2.0 * r_area));
        let c_posed = math3::scale(math3::add(math3::add(p0, p1), p2), 1.0 / 3.0);
        let disp = math3::sub(c_posed, c_rest);
        let disp_mm = math3::length(disp) * 1000.0;
        let slide_mm = math3::length(math3::sub(disp, math3::scale(rn, math3::dot(disp, rn)))) * 1000.0;
        let region = loop_map[ti].clone().unwrap_or_else(|| classify_region_geom(c_rest, &lm).to_owned());
        let rlow = region.to_ascii_lowercase();
        if rlow.contains("oral_cavity") || rlow.contains("oral") || rlow.contains("mucosa") {
            oral_cavity_mask[a] = true; oral_cavity_mask[b] = true; oral_cavity_mask[c] = true;
        } else if is_perioral_dental_region(&rlow) {
            perioral_mask[a] = true; perioral_mask[b] = true; perioral_mask[c] = true;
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

    if !min_a.is_finite() { min_a = 1.0; max_a = 1.0; }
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
    let (dental_clip, dental_clear) = measure_dental_clearance(posed_pos, tris, &vert_cls, &dental_skin_mask);

    ElasticAuditReport {
        max_edge_strain_pct: max_s, p95_edge_strain_pct: p95,
        min_tri_area_ratio: min_a, max_tri_area_ratio: max_a,
        commissure_max_strain_pct: comm_max, buccal_cheek_mean_disp_mm: cheek_mean,
        buccal_cheek_p95_strain_pct: cheek_p95, commissure_over_cheek_strain_ratio: comm_ratio,
        dental_arch_clip_mm: dental_clip, dental_arch_mean_clear_mm: dental_clear,
        regions, top_hotspots: hotspots,
        passed_strain_gate: max_s <= 95.0 && min_a >= 0.25 && dental_clip <= 0.5,
    }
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

fn measure_dental_clearance(
    posed: &[[f32; 3]], tris: &[[u32; 3]], vert_cls: &[SemanticClass], skin_mask: &[bool],
) -> (f32, f32) {
    let teeth_ids: Vec<usize> = (0..vert_cls.len()).filter(|&i| vert_cls[i] == SemanticClass::Teeth).collect();
    if teeth_ids.is_empty() { return (0.0, 0.0); }
    let mut nrms = vec![[0.0f32; 3]; posed.len()];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < posed.len() && b < posed.len() && c < posed.len() {
            let n = math3::cross(math3::sub(posed[b], posed[a]), math3::sub(posed[c], posed[a]));
            nrms[a] = math3::add(nrms[a], n); nrms[b] = math3::add(nrms[b], n); nrms[c] = math3::add(nrms[c], n);
        }
    }
    let (mut tmin, mut tmax, mut sum_x) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], 0.0f64);
    for &ti in &teeth_ids { tmin = math3::vmin(tmin, posed[ti]); tmax = math3::vmax(tmax, posed[ti]); sum_x += posed[ti][0] as f64; }
    let (arch_cx, z_cut) = ((sum_x / teeth_ids.len() as f64) as f32, tmin[2] + 0.35 * (tmax[2] - tmin[2]));
    type LabialTri = ([[f32; 3]; 3], [f32; 3]);
    let mut labial_tris: Vec<LabialTri> = Vec::new();
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= vert_cls.len() || b >= vert_cls.len() || c >= vert_cls.len() { continue; }
        if vert_cls[a] != SemanticClass::Teeth || vert_cls[b] != SemanticClass::Teeth || vert_cls[c] != SemanticClass::Teeth { continue; }
        let (pa, pb, pc) = (posed[a], posed[b], posed[c]);
        let tn = math3::normalize(math3::cross(math3::sub(pb, pa), math3::sub(pc, pa)));
        if math3::length(tn) < 0.5 || tn[2] < 0.15 { continue; }
        let ctr = math3::scale(math3::add(math3::add(pa, pb), pc), 1.0 / 3.0);
        let radial = math3::normalize([ctr[0] - arch_cx, 0.0, ctr[2] - (tmin[2] - 0.010)]);
        if ctr[2] < z_cut && math3::dot(tn, radial) < 0.25 { continue; }
        if math3::dot(tn, radial) < 0.15 { continue; }
        labial_tris.push(([pa, pb, pc], tn));
    }
    if labial_tris.is_empty() { return (0.0, 0.0); }

    let (mut max_clip, mut clear_sum, mut clear_n) = (0.0f32, 0.0f64, 0usize);
    for (si, &is_skin) in skin_mask.iter().enumerate() {
        if !is_skin { continue; }
        let p = posed[si];
        // Require strict vertical overlap with the dental arch (prevents mentolabial-sulcus vertices
        // sitting 5+ mm below the teeth from falsely projecting onto lower-gum margins).
        if p[0] < tmin[0] - 0.004 || p[0] > tmax[0] + 0.004 || p[1] < tmin[1] || p[1] > tmax[1]
            || p[2] < tmin[2] - 0.015 || p[2] > tmax[2] + 0.025 { continue; }
        let sn = math3::normalize(nrms[si]);
        if math3::length(sn) > 0.5 && sn[2] < 0.15 { continue; }
        let mut best = (f32::INFINITY, [0.0f32; 3], [0.0f32, 0.0, 1.0]);
        for &([pa, pb, pc], tn) in &labial_tris {
            let (d2, q) = closest_pt_tri(p, pa, pb, pc);
            if d2 < best.0 { best = (d2, q, tn); }
        }
        if (p[0] - best.1[0]).abs() <= 0.004 && (p[1] - best.1[1]).abs() <= 0.003 {
            let c_mm = math3::dot(math3::sub(p, best.1), best.2) * 1000.0;
            clear_sum += c_mm as f64; clear_n += 1;
            if c_mm < 0.0 { max_clip = max_clip.max(-c_mm); }
        }
    }
    (max_clip, if clear_n > 0 { (clear_sum / clear_n as f64) as f32 } else { 0.0 })
}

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
}
