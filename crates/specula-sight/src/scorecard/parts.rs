//! Recipe-part provenance resolution, contact-graph enforcement, world-socket `SpecSubjectMesh`
//! builder, and custom-gate evaluation for [`super::SightScorecard`] (`DISC-D4`).

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{AssetIR, HandleKind, SkeletonIR, SkinWeightsIR};
use specula_core::dmath;
use specula_model::math3;

use crate::diagnostic::SightHotspot;
use crate::passes::contact_graph::{
    audit_contact_graph, ContactGraphConfig, ContactPartMesh, ExpectedContactRule,
    ForbiddenPenRule, GROUND_PART_NAME, MAX_GRAPH_PARTS,
};
use crate::passes::dihedral_fairness::{audit_dihedral_fairness, DihedralFairnessConfig};
use crate::passes::spec_check::{evaluate_spec_sheet, SpecRuleKind, SpecSheetV1, SpecSubjectMesh};

use super::{bbox_extents_mm, radial_relief_mm, CustomGateSpec, GatePolarity, GateSample};

fn is_ground_part(name: &str) -> bool { matches!(name, GROUND_PART_NAME | "ground") }
fn norm_contact_part(name: &str) -> &str { if is_ground_part(name) { GROUND_PART_NAME } else { name } }

pub(super) fn collect_part_triangle_map(asset: &AssetIR) -> BTreeMap<String, Vec<u32>> {
    let idx = &asset.geometry.indices;
    let tris = idx.as_chunks::<3>().0;
    let mut map: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for sm in &asset.geometry.submeshes {
        let s = (sm.first_index as usize).min(idx.len());
        let e = s.saturating_add(sm.index_count as usize).min(idx.len());
        let slice = &idx[s..s + ((e - s) / 3) * 3];
        if !slice.is_empty() && !sm.name.is_empty() { map.entry(sm.name.clone()).or_default().extend_from_slice(slice); }
    }
    let prefixes: Vec<(String, Vec<u32>)> = map.iter().filter_map(|(k, v)| {
        k.split(['+', ':']).next().filter(|&b| !b.is_empty() && b != k && !map.contains_key(b)).map(|b| (b.to_owned(), v.clone()))
    }).collect();
    for (b, v) in prefixes { map.entry(b).or_default().extend_from_slice(&v); }
    if let Some(prov) = asset.provenance.as_ref() {
        for e in &prov.entries {
            if let HandleKind::DrivenBy(tag) = &e.handle {
                if let Some(pn) = tag.strip_prefix("part::").filter(|s| !s.is_empty()) {
                    let mut p_idx = Vec::new();
                    for &(s0, e0) in &e.triangle_ranges {
                        for tri in &tris[(s0 as usize).min(tris.len())..(e0 as usize).min(tris.len())] { p_idx.extend_from_slice(tri); }
                    }
                    if !p_idx.is_empty() {
                        map.insert(format!("part::{pn}"), p_idx.clone());
                        map.insert(pn.to_owned(), p_idx);
                    }
                }
            }
        }
    }
    if idx.len() >= 3 && !map.contains_key("body") { map.insert("body".into(), idx[..(idx.len() / 3) * 3].to_vec()); }
    map
}

fn valid_part_names(map: &BTreeMap<String, Vec<u32>>) -> Vec<String> {
    map.keys().filter(|k| !k.starts_with("part::")).cloned().collect()
}

fn emit_unknown_part(missing: &str, map: &BTreeMap<String, Vec<u32>>, ctr: [f32; 3], emitted: &mut BTreeSet<String>, gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    let gname = format!("unknown_part_{missing}");
    if emitted.insert(gname.clone()) {
        gates.push(GateSample::min(gname.clone(), 0.0, 1.0, 1.0, false));
        spots.push(SightHotspot::new(gname, -1.0, "part", ctr, format!("missing '{missing}' (valid: {})", valid_part_names(map).join(", "))));
    }
}

fn build_contact_part_mesh(name: &str, tri_indices: &[u32], pos: &[[f32; 3]], nrms: &[[f32; 3]]) -> Option<ContactPartMesh> {
    if tri_indices.len() < 3 { return None; }
    let (mut remap, mut p_out, mut n_out, mut i_out) = (BTreeMap::<u32, u32>::new(), Vec::new(), Vec::new(), Vec::with_capacity(tri_indices.len()));
    for &vi in tri_indices {
        let Some(&p) = pos.get(vi as usize) else { continue };
        let ni = *remap.entry(vi).or_insert_with(|| { let id = p_out.len() as u32; p_out.push(p); if let Some(&n) = nrms.get(vi as usize) { n_out.push(n); } id });
        i_out.push(ni);
    }
    (i_out.len() >= 3).then(|| ContactPartMesh { name: name.to_owned(), positions: p_out, normals: n_out, indices: i_out })
}

fn extract_contact_parts_with_refs(map: &BTreeMap<String, Vec<u32>>, asset: &AssetIR, pos: &[[f32; 3]], refs: &BTreeSet<&str>) -> Vec<ContactPartMesh> {
    let nrms = if asset.geometry.normals.len() == pos.len() { asset.geometry.normals.as_slice() } else { &[] };
    let (mut out, mut added) = (Vec::new(), BTreeSet::new());
    for &rk in refs {
        if let Some(tris) = map.get(rk) {
            if let Some(pm) = build_contact_part_mesh(rk, tris, pos, nrms) { added.insert(rk.to_owned()); out.push(pm); }
        }
    }
    for (k, tris) in map {
        if out.len() >= MAX_GRAPH_PARTS { break; }
        if !k.starts_with("part::") && !added.contains(k) {
            if let Some(pm) = build_contact_part_mesh(k, tris, pos, nrms) { added.insert(k.clone()); out.push(pm); }
        }
    }
    for (k, tris) in map {
        if out.len() >= MAX_GRAPH_PARTS { break; }
        if k.starts_with("part::") && !added.contains(k) {
            if let Some(pm) = build_contact_part_mesh(k, tris, pos, nrms) { out.push(pm); }
        }
    }
    out
}

#[allow(dead_code)]
pub(super) fn extract_contact_parts(asset: &AssetIR, pos: &[[f32; 3]]) -> Vec<ContactPartMesh> {
    extract_contact_parts_with_refs(&collect_part_triangle_map(asset), asset, pos, &BTreeSet::new())
}

fn estimate_mesh_support_tilt_deg(tri_indices: &[u32], pos: &[[f32; 3]]) -> f32 {
    let mut min_y = f32::INFINITY;
    for &vi in tri_indices { if let Some(&p) = pos.get(vi as usize).filter(|p| p[1].is_finite()) { min_y = min_y.min(p[1]); } }
    if !min_y.is_finite() { return 0.0; }
    let cap_y = min_y + 0.010;
    let mut acc = [0.0f64; 3];
    for t in tri_indices.as_chunks::<3>().0 {
        let (Some(&a), Some(&b), Some(&c)) = (pos.get(t[0] as usize), pos.get(t[1] as usize), pos.get(t[2] as usize)) else { continue };
        let rn = math3::tri_normal(a, b, c); let len = math3::length(rn);
        if len.is_finite() && len > 1e-12 && (rn[1] / len) < -0.5 && (a[1] <= cap_y || b[1] <= cap_y || c[1] <= cap_y) {
            for k in 0..3 { acc[k] -= f64::from(rn[k]) * 0.5; }
        }
    }
    let l = (acc[0] * acc[0] + acc[1] * acc[1] + acc[2] * acc[2]).sqrt();
    if l > 1e-12 { dmath::acos(((acc[1] / l) as f32).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI) } else { 0.0 }
}

pub(super) fn eval_contacts(asset: &AssetIR, pos: &[[f32; 3]], ground_y: Option<f32>, expected: &[ExpectedContactRule], forbidden: &[ForbiddenPenRule], gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    let map = collect_part_triangle_map(asset);
    let (_, ctr) = bbox_extents_mm(pos);
    let (mut emitted_missing, mut refs, mut uses_ground) = (BTreeSet::new(), BTreeSet::new(), false);
    let (mut valid_exp, mut valid_forb) = (Vec::new(), Vec::new());
    for r in expected {
        let (mut ok, na, nb) = (true, norm_contact_part(&r.part_a), norm_contact_part(&r.part_b));
        for raw in [&r.part_a, &r.part_b] {
            if is_ground_part(raw) { uses_ground = true; }
            else if map.contains_key(raw.as_str()) { refs.insert(raw.as_str()); }
            else { emit_unknown_part(raw, &map, ctr, &mut emitted_missing, gates, spots); ok = false; }
        }
        if ok && na == nb { gates.push(GateSample::min(format!("invalid_self_contact_{}", r.part_a), 0.0, 1.0, 1.0, false)); ok = false; }
        if ok { valid_exp.push((r, ExpectedContactRule { part_a: na.into(), part_b: nb.into(), ..r.clone() })); }
    }
    for r in forbidden {
        let (mut ok, na, nb) = (true, norm_contact_part(&r.part_a), norm_contact_part(&r.part_b));
        for raw in [&r.part_a, &r.part_b] {
            if is_ground_part(raw) { uses_ground = true; }
            else if map.contains_key(raw.as_str()) { refs.insert(raw.as_str()); }
            else { emit_unknown_part(raw, &map, ctr, &mut emitted_missing, gates, spots); ok = false; }
        }
        if ok && na == nb { gates.push(GateSample::min(format!("invalid_self_contact_{}", r.part_a), 0.0, 1.0, 1.0, false)); ok = false; }
        if ok { valid_forb.push((r, ForbiddenPenRule { part_a: na.into(), part_b: nb.into(), ..r.clone() })); }
    }
    if valid_exp.is_empty() && valid_forb.is_empty() { return; }
    let parts = extract_contact_parts_with_refs(&map, asset, pos, &refs);
    let eff_gy = if uses_ground { ground_y.or(Some(0.0)) } else { ground_y };
    let rep = audit_contact_graph(&parts, &ContactGraphConfig {
        ground_y: eff_gy, expected_contacts: valid_exp.iter().map(|(_, n)| n.clone()).collect(),
        forbidden_penetrations: valid_forb.iter().map(|(_, n)| n.clone()).collect(), ..Default::default()
    });
    let find = |a: &str, b: &str| rep.pairs.iter().find(|p| (p.part_a == a && p.part_b == b) || (p.part_a == b && p.part_b == a));
    for (orig, norm) in &valid_exp {
        let tag = format!("{}_{}", orig.part_a, orig.part_b);
        let Some(p) = find(&norm.part_a, &norm.part_b) else {
            gates.push(GateSample::min(format!("unevaluated_contact_{tag}"), 0.0, 1.0, 1.0, false));
            continue;
        };
        let (gap, pen) = (f64::from(p.min_signed_mm.max(0.0).max(p.mean_gap_mm)), f64::from(p.max_pen_mm));
        gates.push(GateSample::max(format!("contact_gap_{tag}_mm"), gap, f64::from(orig.max_gap_mm), f64::from(orig.max_gap_mm.max(2.0)), false));
        gates.push(GateSample::max(format!("contact_pen_{tag}_mm"), pen, f64::from(orig.max_pen_mm), f64::from(orig.max_pen_mm.max(2.0)), false));
        if orig.min_contact_pct > 0.0 {
            gates.push(GateSample::min(format!("contact_pct_{tag}"), f64::from(p.contact_area_pct), f64::from(orig.min_contact_pct), f64::from(orig.min_contact_pct.max(5.0)), false));
        }
        if let Some(lim_deg) = orig.max_support_tilt_deg {
            let tilt = p.support_tilt_deg.unwrap_or_else(|| map.get(&orig.part_a).map_or(0.0, |ts| estimate_mesh_support_tilt_deg(ts, pos)));
            gates.push(GateSample::max(format!("support_tilt_{tag}_deg"), f64::from(tilt), f64::from(lim_deg), f64::from(lim_deg.max(2.0)), false));
        }
    }
    for (orig, norm) in &valid_forb {
        let tag = format!("{}_{}", orig.part_a, orig.part_b);
        let Some(p) = find(&norm.part_a, &norm.part_b) else {
            gates.push(GateSample::min(format!("unevaluated_forbid_{tag}"), 0.0, 1.0, 1.0, false));
            continue;
        };
        gates.push(GateSample::max(format!("forbid_pen_{tag}_mm"), f64::from(p.max_pen_mm), f64::from(orig.max_pen_mm), f64::from(orig.max_pen_mm.max(2.0)), false));
        if orig.min_clearance_mm > 0.0 { gates.push(GateSample::min(format!("forbid_clear_{tag}_mm"), f64::from(p.min_signed_mm), f64::from(orig.min_clearance_mm), f64::from(orig.min_clearance_mm.max(2.0)), true)); }
    }
    spots.extend(rep.hotspots);
}

pub(super) fn eval_spec(asset: &AssetIR, pos: &[[f32; 3]], sheet: &SpecSheetV1, gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    let rep = evaluate_spec_sheet(&build_spec_subject(asset, pos), sheet);
    fn band(gates: &mut Vec<GateSample>, id: &str, v: f64, lo: f64, hi: f64, sc: f64, fl: bool) {
        gates.push(GateSample::min(format!("{id}_min"), v, lo, sc, fl));
        gates.push(GateSample::max(format!("{id}_max"), v, hi, sc, false));
    }
    for (rule, res) in sheet.rules.iter().zip(&rep.results) {
        let v = f64::from(res.actual);
        match &rule.kind {
            SpecRuleKind::DistanceMm { target_mm, tol_mm, .. } | SpecRuleKind::AxisSpanMm { target_mm, tol_mm, .. } => band(gates, &rule.id, v, f64::from(target_mm - tol_mm), f64::from(target_mm + tol_mm), f64::from(tol_mm.max(1.0)), true),
            SpecRuleKind::AngleDeg { target_deg, tol_deg, .. } => band(gates, &rule.id, v, f64::from(target_deg - tol_deg), f64::from(target_deg + tol_deg), f64::from(tol_deg.max(1.0)), true),
            SpecRuleKind::Ratio { target, tol, .. } => band(gates, &rule.id, v, f64::from(target - tol), f64::from(target + tol), f64::from(tol.max(0.02)), true),
            SpecRuleKind::SurfaceGapMm { min_mm, max_mm, .. } => band(gates, &rule.id, v, f64::from(*min_mm), f64::from(*max_mm), f64::from((max_mm - min_mm).abs().max(1.0)), *min_mm > 0.0),
            SpecRuleKind::SignedAxisDeltaMm { min_mm, max_mm, .. } | SpecRuleKind::MarginThicknessMm { min_mm, max_mm, .. } => band(gates, &rule.id, v, f64::from(*min_mm), f64::from(*max_mm), f64::from((max_mm - min_mm).abs().max(1.0)), true),
            SpecRuleKind::SpanRatio { min_ratio, max_ratio, .. } => band(gates, &rule.id, v, f64::from(*min_ratio), f64::from(*max_ratio), f64::from((max_ratio - min_ratio).abs().max(0.05)), true),
            SpecRuleKind::ArcGapProfileMm { max_p95_mm, .. } => gates.push(GateSample::max(format!("{}_p95_max", rule.id), v, f64::from(*max_p95_mm), f64::from(max_p95_mm.max(0.5)), false)),
        }
    }
    spots.extend(rep.hotspots);
}

pub(super) fn eval_custom(asset: &AssetIR, pos: &[[f32; 3]], ground_y: Option<f32>, specs: &[CustomGateSpec], gates: &mut Vec<GateSample>, spots: &mut Vec<SightHotspot>) {
    let map = collect_part_triangle_map(asset);
    let (_, ctr) = bbox_extents_mm(pos);
    let mut emitted_missing = BTreeSet::new();
    let mut refs = BTreeSet::new();
    for s in specs {
        if let CustomGateSpec::ContactGapMax { part_a, part_b, .. } | CustomGateSpec::ContactPenMax { part_a, part_b, .. } = s {
            for p in [part_a.as_str(), part_b.as_str()] { if !is_ground_part(p) && map.contains_key(p) { refs.insert(p); } }
        }
    }
    let parts = (!refs.is_empty() || specs.iter().any(|s| matches!(s, CustomGateSpec::ContactGapMax { .. } | CustomGateSpec::ContactPenMax { .. }))).then(|| extract_contact_parts_with_refs(&map, asset, pos, &refs));
    for spec in specs {
        match spec {
            CustomGateSpec::DihedralP95Max { name, mode, limit_deg, scale_deg } => gates.push(GateSample::max(name.as_str(), f64::from(audit_dihedral_fairness(asset, pos, None, &DihedralFairnessConfig { mode: *mode, max_p95_dihedral_deg: *limit_deg as f32, ..Default::default() }).p95_dihedral_deg), *limit_deg, *scale_deg, false)),
            CustomGateSpec::SharpEdgeRatioMax { name, mode, limit, scale } => gates.push(GateSample::max(name.as_str(), f64::from(audit_dihedral_fairness(asset, pos, None, &DihedralFairnessConfig { mode: *mode, max_sharp_edge_ratio: *limit as f32, ..Default::default() }).sharp_edge_ratio), *limit, *scale, false)),
            CustomGateSpec::ContactGapMax { name, part_a, part_b, limit_mm, scale_mm } => {
                let mut ok = true;
                for p in [part_a.as_str(), part_b.as_str()] {
                    if !is_ground_part(p) && !map.contains_key(p) { emit_unknown_part(p, &map, ctr, &mut emitted_missing, gates, spots); ok = false; }
                }
                if !ok { continue; }
                let (na, nb) = (norm_contact_part(part_a), norm_contact_part(part_b));
                let eff_gy = if is_ground_part(part_a) || is_ground_part(part_b) { ground_y.or(Some(0.0)) } else { ground_y };
                let rule = ExpectedContactRule { part_a: na.into(), part_b: nb.into(), min_contact_pct: 1.0, max_gap_mm: *limit_mm as f32, max_pen_mm: 1000.0, max_support_tilt_deg: None };
                let rep = audit_contact_graph(parts.as_deref().unwrap_or(&[]), &ContactGraphConfig { ground_y: eff_gy, expected_contacts: vec![rule], ..Default::default() });
                match rep.pairs.first() {
                    Some(p) => gates.push(GateSample::max(name.as_str(), f64::from(p.min_signed_mm.max(0.0).max(p.mean_gap_mm)), *limit_mm, *scale_mm, false)),
                    None => gates.push(GateSample::min(format!("unevaluated_contact_{name}"), 0.0, 1.0, 1.0, false)),
                }
                spots.extend(rep.hotspots);
            }
            CustomGateSpec::ContactPenMax { name, part_a, part_b, limit_mm, scale_mm } => {
                let mut ok = true;
                for p in [part_a.as_str(), part_b.as_str()] {
                    if !is_ground_part(p) && !map.contains_key(p) { emit_unknown_part(p, &map, ctr, &mut emitted_missing, gates, spots); ok = false; }
                }
                if !ok { continue; }
                let (na, nb) = (norm_contact_part(part_a), norm_contact_part(part_b));
                let eff_gy = if is_ground_part(part_a) || is_ground_part(part_b) { ground_y.or(Some(0.0)) } else { ground_y };
                let rule = ForbiddenPenRule { part_a: na.into(), part_b: nb.into(), max_pen_mm: *limit_mm as f32, min_clearance_mm: 0.0 };
                let rep = audit_contact_graph(parts.as_deref().unwrap_or(&[]), &ContactGraphConfig { ground_y: eff_gy, forbidden_penetrations: vec![rule], ..Default::default() });
                match rep.pairs.first() {
                    Some(p) => gates.push(GateSample::max(name.as_str(), f64::from(p.max_pen_mm), *limit_mm, *scale_mm, false)),
                    None => gates.push(GateSample::min(format!("unevaluated_forbid_{name}"), 0.0, 1.0, 1.0, false)),
                }
                spots.extend(rep.hotspots);
            }
            CustomGateSpec::PartAxisSpan { name, part, axis, polarity, limit_mm, scale_mm, is_form_floor } => {
                let Some(span) = part_axis_span_mm_from_map(&map, pos, part, usize::from(*axis).min(2)) else {
                    emit_unknown_part(part, &map, ctr, &mut emitted_missing, gates, spots);
                    continue;
                };
                gates.push(match polarity { GatePolarity::Min => GateSample::min(name.as_str(), span, *limit_mm, *scale_mm, *is_form_floor), GatePolarity::Max => GateSample::max(name.as_str(), span, *limit_mm, *scale_mm, *is_form_floor) });
            }
            CustomGateSpec::SurfaceReliefMin { name, limit_mm, scale_mm } => gates.push(GateSample::min(name.as_str(), radial_relief_mm(pos), *limit_mm, *scale_mm, true)),
        }
    }
}

pub(super) fn build_spec_subject(asset: &AssetIR, pos: &[[f32; 3]]) -> SpecSubjectMesh {
    let landmarks = asset.sockets.iter().map(|s| (s.name.clone(), crate::geom::resolve_socket_world(asset, s).0)).collect();
    let mut bones = BTreeMap::new();
    if let Some(sk) = asset.skeleton.as_ref() { for (j, w) in sk.joints.iter().zip(SkeletonIR::world_transforms(sk)) { bones.insert(j.name.clone(), w.t); } }
    let tri_map = collect_part_triangle_map(asset);
    let mut part_verts: BTreeMap<String, Vec<usize>> = tri_map.into_iter().map(|(k, idxs)| {
        let mut s = BTreeSet::new();
        for vi in idxs { if (vi as usize) < pos.len() { s.insert(vi as usize); } }
        (k, s.into_iter().collect())
    }).collect();
    part_verts.entry("body".into()).or_insert_with(|| (0..pos.len()).collect());
    let mut part_bone_verts = BTreeMap::new();
    if let (Some(sk), Some(skin)) = (asset.skeleton.as_ref(), asset.geometry.skin.as_ref()) {
        let mut bone_vsets: Vec<Vec<usize>> = vec![Vec::new(); sk.joints.len()];
        for vi in 0..pos.len() {
            let mut acc: BTreeMap<u16, f32> = BTreeMap::new();
            let mut sum = 0.0f32;
            match skin {
                SkinWeightsIR::Four { joints, weights } => if let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) {
                    for k in 0..4 { if ws[k].is_finite() && ws[k] > 0.0 { *acc.entry(js[k]).or_insert(0.0) += ws[k]; sum += ws[k]; } }
                },
                SkinWeightsIR::Eight { joints, weights } => if let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) {
                    for k in 0..8 { if ws[k].is_finite() && ws[k] > 0.0 { *acc.entry(js[k]).or_insert(0.0) += ws[k]; sum += ws[k]; } }
                },
            }
            if sum > 1e-6 {
                for (bi, w) in acc { if w >= sum * 0.35 { if let Some(slot) = bone_vsets.get_mut(bi as usize) { slot.push(vi); } } }
            }
        }
        for (p_name, pvs) in &part_verts {
            for (bi, j) in sk.joints.iter().enumerate() {
                let bv = &bone_vsets[bi];
                if bv.is_empty() { continue; }
                let matched: Vec<usize> = bv.iter().copied().filter(|vi| pvs.binary_search(vi).is_ok()).collect();
                if !matched.is_empty() { part_bone_verts.insert((p_name.clone(), j.name.clone()), matched); }
            }
        }
    }
    let (mut lsets, mut loop_tris, tris) = (BTreeMap::<String, BTreeSet<usize>>::new(), BTreeMap::<String, Vec<usize>>::new(), asset.geometry.indices.as_chunks::<3>().0);
    if let Some(prov) = asset.provenance.as_ref() {
        for e in &prov.entries {
            if let HandleKind::DrivenBy(tag) = &e.handle { if let Some(ln) = tag.strip_prefix("loop::") {
                for &(s0, e0) in &e.triangle_ranges {
                    let (lo, hi) = ((s0 as usize).min(tris.len()), (e0 as usize).min(tris.len()));
                    for (off, tri) in tris[lo..hi].iter().enumerate() {
                        loop_tris.entry(ln.to_owned()).or_default().push(lo + off);
                        for &vi in tri { if (vi as usize) < pos.len() { lsets.entry(ln.to_owned()).or_default().insert(vi as usize); } }
                    }
                }
            } }
        }
    }
    SpecSubjectMesh { name: asset.id.clone(), positions: pos.to_vec(), indices: asset.geometry.indices.clone(), landmarks, bones, part_verts, loop_verts: lsets.into_iter().map(|(k, s)| (k, s.into_iter().collect())).collect(), loop_tris, part_bone_verts }
}

fn part_axis_span_mm_from_map(map: &BTreeMap<String, Vec<u32>>, pos: &[[f32; 3]], part: &str, axis: usize) -> Option<f64> {
    let idxs = map.get(part).or_else(|| part.strip_prefix("part:").and_then(|s| map.get(s.trim_start_matches(':'))))?;
    let (mut lo, mut hi, mut hit) = (f32::INFINITY, f32::NEG_INFINITY, false);
    for &vi in idxs { if let Some(&p) = pos.get(vi as usize).filter(|p| p[axis].is_finite()) { lo = lo.min(p[axis]); hi = hi.max(p[axis]); hit = true; } }
    Some(if hit { f64::from(hi - lo) * 1000.0 } else { 0.0 })
}

#[allow(dead_code)]
pub(super) fn part_axis_span_mm(asset: &AssetIR, pos: &[[f32; 3]], part: &str, axis: usize) -> f64 {
    part_axis_span_mm_from_map(&collect_part_triangle_map(asset), pos, part, axis).unwrap_or(0.0)
}
