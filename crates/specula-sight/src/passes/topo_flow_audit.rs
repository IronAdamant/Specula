//! Topology Flow, Adjacent Density-Cliff & Pole-Zone Hard Gate (`topo_flow_audit`).
//!
//! Operates directly on `AssetIR::provenance` (`loop::*` handles) and welded quad-reconstructed
//! mesh connectivity to enforce all three Phase 6C topology invariants:
//! 1. Adjacent semantic-loop median edge length ratio (`max_adjacent_edge_ratio <= 2.2`).
//! 2. Edge-flow alignment on high-strain loops (`face.nasolabial`, `face.mouth_*`,
//!    `face.eyelid_*`, `hand.*_pip`) against fold/concentric tangents (`mean_alignment_score >= 0.78`).
//! 3. Pole-zone hard gate (`max_organic_skin_valence <= 5`, `poles_on_critical_margins == 0`,
//!    `neck_collar_pole_count <= 8`). Strictly deterministic (`dmath`, `BTreeMap`/`BTreeSet`).

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::resolve_socket_world;
use crate::passes::quad_topology::{build_tri_submesh_ids, detect_quad_diagonals, weld_positions};
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};

const MAX_ADJACENT_RATIO_GATE: f32 = 2.2;
const MIN_ALIGNMENT_GATE: f32 = 0.78;
const MAX_SKIN_VALENCE_GATE: usize = 5;
const MAX_NECK_COLLAR_POLES_GATE: usize = 8;

/// Median edge-length density ratio across one adjacent pair of semantic `loop::*` regions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AdjacentEdgeRatio {
    pub loop_a: String,
    pub loop_b: String,
    pub median_edge_a_mm: f32,
    pub median_edge_b_mm: f32,
    pub ratio: f32,
}

impl AdjacentEdgeRatio {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("loop_a", Json::from(self.loop_a.as_str())), ("loop_b", Json::from(self.loop_b.as_str())),
            ("median_edge_a_mm", Json::from(rn(self.median_edge_a_mm, 100.0))),
            ("median_edge_b_mm", Json::from(rn(self.median_edge_b_mm, 100.0))),
            ("ratio", Json::from(rn(self.ratio, 1000.0))),
        ])
    }
}

/// Edge-flow tangent alignment score for one high-strain deformation loop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoopFlowAlignment {
    pub loop_name: String,
    pub edge_count: usize,
    pub alignment_score: f32,
}

impl LoopFlowAlignment {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("loop_name", Json::from(self.loop_name.as_str())),
            ("edge_count", Json::from(self.edge_count)),
            ("alignment_score", Json::from(rn(self.alignment_score, 10000.0))),
        ])
    }
}

/// One offending irregular pole recorded on a critical margin or high-valence skin vertex.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopoPoleFinding {
    pub xyz_mm: [f32; 3],
    pub valence: usize,
    pub loop_name: String,
}

impl TopoPoleFinding {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("xyz_mm", Json::arr(self.xyz_mm.map(|v| Json::from(rn(v, 100.0))))),
            ("valence", Json::from(self.valence)), ("loop_name", Json::from(self.loop_name.as_str())),
        ])
    }
}

/// Organic skin pole-zone audit summary (reconstructed quad-edge valence).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoleZoneAudit {
    pub max_organic_skin_valence: usize,
    pub poles_on_critical_margins: usize,
    pub neck_collar_pole_count: usize,
    pub total_organic_poles: usize,
    pub critical_margin_poles: Vec<TopoPoleFinding>,
    pub passed_pole_zone_gate: bool,
}

impl PoleZoneAudit {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("max_organic_skin_valence", Json::from(self.max_organic_skin_valence)),
            ("poles_on_critical_margins", Json::from(self.poles_on_critical_margins)),
            ("neck_collar_pole_count", Json::from(self.neck_collar_pole_count)),
            ("total_organic_poles", Json::from(self.total_organic_poles)),
            ("critical_margin_poles", Json::arr(self.critical_margin_poles.iter().map(TopoPoleFinding::to_json))),
            ("passed_pole_zone_gate", Json::from(self.passed_pole_zone_gate)),
        ])
    }
}

/// Complete Phase 6C topology-flow, density-cliff, and pole-zone hard-gate report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopoFlowAuditReport {
    pub adjacent_edge_ratios: Vec<AdjacentEdgeRatio>,
    pub max_adjacent_edge_ratio: f32,
    pub edge_flow_alignment: Vec<LoopFlowAlignment>,
    pub mean_alignment_score: f32,
    pub pole_zone_audit: PoleZoneAudit,
    pub passed_density_cliff_gate: bool,
    pub passed_edge_flow_gate: bool,
    pub passed_topo_flow_gate: bool,
}

impl TopoFlowAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("adjacent_edge_ratios", Json::arr(self.adjacent_edge_ratios.iter().map(AdjacentEdgeRatio::to_json))),
            ("max_adjacent_edge_ratio", Json::from(rn(self.max_adjacent_edge_ratio, 1000.0))),
            ("edge_flow_alignment", Json::arr(self.edge_flow_alignment.iter().map(LoopFlowAlignment::to_json))),
            ("mean_alignment_score", Json::from(rn(self.mean_alignment_score, 10000.0))),
            ("pole_zone_audit", self.pole_zone_audit.to_json()),
            ("passed_density_cliff_gate", Json::from(self.passed_density_cliff_gate)),
            ("passed_edge_flow_gate", Json::from(self.passed_edge_flow_gate)),
            ("passed_topo_flow_gate", Json::from(self.passed_topo_flow_gate)),
        ])
    }
}

/// Audits loop density cliffs, high-strain edge-flow alignment, and organic skin pole zones.
pub fn audit_topo_flow(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> TopoFlowAuditReport {
    let (tris, nv) = (asset.geometry.indices.as_chunks::<3>().0, posed_pos.len());
    if nv == 0 || tris.is_empty() {
        return TopoFlowAuditReport {
            max_adjacent_edge_ratio: 1.0, mean_alignment_score: 1.0,
            pole_zone_audit: PoleZoneAudit { passed_pole_zone_gate: true, ..PoleZoneAudit::default() },
            passed_density_cliff_gate: true, passed_edge_flow_gate: true, passed_topo_flow_gate: true,
            ..TopoFlowAuditReport::default()
        };
    }

    let (org_tri, tri_loop) = (organic_tri_mask(asset, tris.len()), extract_tri_loop_names(asset, tris));
    let tri_sub = build_tri_submesh_ids(asset, tris.len());
    let (v2w, wpos) = weld_positions(posed_pos);
    let nw = wpos.len();
    let (mut wtris, mut edge_to_wtris) = (Vec::with_capacity(tris.len()), BTreeMap::<(usize, usize), Vec<usize>>::new());
    let (mut vert_loops, mut wnrm) = (vec![BTreeSet::<String>::new(); nw], vec![[0.0f64; 3]; nw]);

    for (ti, &t) in tris.iter().enumerate() {
        if !org_tri[ti] { continue; }
        let (Some(a), Some(b), Some(c)) = (v2w.get(t[0] as usize).copied().flatten(), v2w.get(t[1] as usize).copied().flatten(), v2w.get(t[2] as usize).copied().flatten()) else { continue };
        if a == b || b == c || c == a { continue; }
        let rn = math3::tri_normal(wpos[a], wpos[b], wpos[c]);
        let nl = math3::length(rn);
        if nl <= 1e-12 { continue; }
        let wti = wtris.len();
        wtris.push((ti, [a, b, c], math3::scale(rn, 1.0 / nl)));
        for v in [a, b, c] {
            for k in 0..3 { wnrm[v][k] += f64::from(rn[k]); }
            if let Some(ln) = &tri_loop[ti] { vert_loops[v].insert(ln.clone()); }
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            edge_to_wtris.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(wti);
        }
    }
    let w_normals: Vec<[f32; 3]> = wnrm.into_iter().map(|a| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        if l > 1e-16 { [(a[0] / l) as f32, (a[1] / l) as f32, (a[2] / l) as f32] } else { [0.0, 0.0, 1.0] }
    }).collect();

    let tri_groups: Vec<(u32, Option<&str>)> = (0..tris.len()).map(|ti| (tri_sub[ti], tri_loop[ti].as_deref())).collect();
    let quad_diags = detect_quad_diagonals(&wpos, &wtris, &tri_groups, &edge_to_wtris);
    let (mut deg, mut border) = (vec![0usize; nw], vec![false; nw]);
    let (mut loop_edges, mut adj_pairs) = (BTreeMap::<String, Vec<(usize, usize)>>::new(), BTreeSet::<(String, String)>::new());

    for (&(u, v), inc) in &edge_to_wtris {
        if inc.len() == 1 { border[u] = true; border[v] = true; }
        if quad_diags.contains(&(u, v)) { continue; }
        deg[u] += 1; deg[v] += 1;
        let e_loops: BTreeSet<&str> = inc.iter().filter_map(|&wti| tri_loop[wtris[wti].0].as_deref()).collect();
        for &ln in &e_loops { loop_edges.entry(ln.to_owned()).or_default().push((u, v)); }
        insert_pairs(&e_loops, &mut adj_pairs);
    }
    for vl in &vert_loops {
        let ls: BTreeSet<&str> = vl.iter().map(String::as_str).collect();
        insert_pairs(&ls, &mut adj_pairs);
    }

    let mut loop_med_mm = BTreeMap::new();
    for (ln, edges) in &loop_edges {
        let mut lens: Vec<f32> = edges.iter().map(|&(u, v)| math3::length(math3::sub(wpos[v], wpos[u])) * 1000.0).collect();
        lens.sort_by(f32::total_cmp);
        if !lens.is_empty() { loop_med_mm.insert(ln.clone(), percentile(&lens, 0.50)); }
    }
    let mut adjacent_edge_ratios: Vec<AdjacentEdgeRatio> = adj_pairs.into_iter().filter_map(|(la, lb)| {
        let (ma, mb) = (*loop_med_mm.get(&la)?, *loop_med_mm.get(&lb)?);
        (ma > 1e-4 && mb > 1e-4).then(|| AdjacentEdgeRatio { loop_a: la, loop_b: lb, median_edge_a_mm: ma, median_edge_b_mm: mb, ratio: ma.max(mb) / ma.min(mb) })
    }).collect();
    adjacent_edge_ratios.sort_by(|a, b| b.ratio.total_cmp(&a.ratio).then_with(|| a.loop_a.cmp(&b.loop_a)).then_with(|| a.loop_b.cmp(&b.loop_b)));
    let max_adjacent_edge_ratio = adjacent_edge_ratios.first().map_or(1.0, |r| r.ratio);

    let lm: BTreeMap<String, [f32; 3]> = asset.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(asset, s).0)).collect();
    let (edge_flow_alignment, mean_alignment_score) = compute_edge_flow_alignment(asset, &wpos, &w_normals, &loop_edges, &lm);

    let (mut max_val, mut crit_poles, mut neck_poles, mut total_poles) = (0usize, Vec::new(), 0usize, 0usize);
    for w in 0..nw {
        if border[w] || deg[w] == 0 { continue; }
        max_val = max_val.max(deg[w]);
        if deg[w] == 4 { continue; }
        total_poles += 1;
        if vert_loops[w].iter().any(|l| is_neck_collar_loop(l)) { neck_poles += 1; }
        if let Some(cl) = vert_loops[w].iter().find(|l| is_critical_margin_loop(l)) {
            crit_poles.push(TopoPoleFinding { xyz_mm: math3::scale(wpos[w], 1000.0), valence: deg[w], loop_name: cl.clone() });
        }
    }
    crit_poles.sort_by(|a, b| b.valence.cmp(&a.valence).then_with(|| a.loop_name.cmp(&b.loop_name)));
    let poles_on_critical_margins = crit_poles.len();
    let pole_ok = max_val <= MAX_SKIN_VALENCE_GATE && poles_on_critical_margins == 0 && neck_poles <= MAX_NECK_COLLAR_POLES_GATE;
    let density_ok = max_adjacent_edge_ratio <= MAX_ADJACENT_RATIO_GATE;
    let flow_ok = edge_flow_alignment.is_empty() || mean_alignment_score >= MIN_ALIGNMENT_GATE;

    TopoFlowAuditReport {
        adjacent_edge_ratios, max_adjacent_edge_ratio, edge_flow_alignment, mean_alignment_score,
        pole_zone_audit: PoleZoneAudit {
            max_organic_skin_valence: max_val, poles_on_critical_margins, neck_collar_pole_count: neck_poles,
            total_organic_poles: total_poles, critical_margin_poles: crit_poles, passed_pole_zone_gate: pole_ok,
        },
        passed_density_cliff_gate: density_ok, passed_edge_flow_gate: flow_ok,
        passed_topo_flow_gate: density_ok && flow_ok && pole_ok,
    }
}

fn insert_pairs(set: &BTreeSet<&str>, out: &mut BTreeSet<(String, String)>) {
    let ls: Vec<&str> = set.iter().copied().collect();
    for i in 0..ls.len() { for j in (i + 1)..ls.len() { out.insert((ls[i].to_owned(), ls[j].to_owned())); } }
}

fn compute_edge_flow_alignment(
    asset: &AssetIR, wpos: &[[f32; 3]], wnrm: &[[f32; 3]],
    loop_edges: &BTreeMap<String, Vec<(usize, usize)>>, lm: &BTreeMap<String, [f32; 3]>,
) -> (Vec<LoopFlowAlignment>, f32) {
    let (mut out, mut w_sum, mut w_tot) = (Vec::new(), 0.0f64, 0usize);
    for (name, edges) in loop_edges {
        if !is_high_strain_flow_loop(name) || edges.is_empty() { continue; }
        let low = name.to_ascii_lowercase();
        let verts: BTreeSet<usize> = edges.iter().flat_map(|&(u, v)| [u, v]).collect();
        let centroid = |side: Option<f32>| -> [f32; 3] {
            let (mut s, mut n) = ([0.0f64; 3], 0usize);
            for &v in &verts {
                if side.is_some_and(|sgn| wpos[v][0] * sgn < 0.0) { continue; }
                for k in 0..3 { s[k] += f64::from(wpos[v][k]); }
                n += 1;
            }
            if n > 0 { [(s[0] / n as f64) as f32, (s[1] / n as f64) as f32, (s[2] / n as f64) as f32] } else { [0.0; 3] }
        };
        let (mut score_sum, mut count) = (0.0f64, 0usize);
        for &(u, v) in edges {
            let ev = math3::sub(wpos[v], wpos[u]);
            let el = math3::length(ev);
            if el <= 1e-7 { continue; }
            let (edir, mid) = (math3::scale(ev, 1.0 / el), math3::scale(math3::add(wpos[u], wpos[v]), 0.5));
            let mut n = math3::normalize(math3::add(wnrm[u], wnrm[v]));
            if math3::length(n) < 0.5 { n = [0.0, 0.0, 1.0]; }
            let sfx = if mid[0] >= 0.0 { "l" } else { "r" };
            let side_s = if mid[0] >= 0.0 { 1.0 } else { -1.0 };
            let t_ref = if low.contains("nasolabial") {
                match (lm.get(&format!("head.nose.ala_{sfx}")), lm.get(&format!("head.mouth.corner_{sfx}"))) {
                    (Some(&a), Some(&c)) => math3::normalize(math3::sub(c, a)),
                    _ => principal_axis_3d(&verts, wpos, Some(side_s)),
                }
            } else if low.contains("mouth") {
                tangent_concentric(mid, lm.get("head.mouth.stomion").copied().unwrap_or_else(|| centroid(None)), n)
            } else if low.contains("eyelid") {
                let ctr = lm.get(&format!("head.eye_{sfx}.pupil")).or_else(|| lm.get(&format!("head.eye_{sfx}.center"))).copied().unwrap_or_else(|| centroid(Some(side_s)));
                tangent_concentric(mid, ctr, n)
            } else {
                digit_bone_axis(asset, &low, mid[0] >= 0.0).unwrap_or_else(|| principal_axis_3d(&verts, wpos, Some(side_s)))
            };
            let t_proj = ortho_tangent(t_ref, n);
            let b_proj = math3::normalize(math3::cross(n, t_proj));
            score_sum += f64::from(math3::dot(edir, t_proj).abs().max(math3::dot(edir, b_proj).abs()).clamp(0.0, 1.0));
            count += 1;
        }
        if count > 0 {
            out.push(LoopFlowAlignment { loop_name: name.clone(), edge_count: count, alignment_score: (score_sum / count as f64) as f32 });
            w_sum += score_sum; w_tot += count;
        }
    }
    (out, if w_tot > 0 { (w_sum / w_tot as f64) as f32 } else { 1.0 })
}

fn tangent_concentric(p: [f32; 3], center: [f32; 3], n: [f32; 3]) -> [f32; 3] {
    let t = math3::normalize(math3::cross(n, ortho_tangent(math3::sub(p, center), n)));
    if math3::length(t) > 0.5 { t } else { ortho_tangent([1.0, 0.0, 0.0], n) }
}
fn ortho_tangent(v: [f32; 3], n: [f32; 3]) -> [f32; 3] {
    let p = math3::sub(v, math3::scale(n, math3::dot(v, n)));
    let l = math3::length(p);
    if l > 1e-5 { math3::scale(p, 1.0 / l) } else { math3::normalize(math3::cross(n, if n[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] })) }
}
fn digit_bone_axis(asset: &AssetIR, low: &str, left: bool) -> Option<[f32; 3]> {
    let skel = asset.skeleton.as_ref()?;
    let (worlds, side) = (skel.world_transforms(), if left { "l" } else { "r" });
    let digit = ["index", "middle", "ring", "little", "pinky", "thumb"].into_iter().find(|d| low.contains(d))?;
    let d = math3::sub(worlds[skel.find(&format!("{digit}_2_{side}"))?].t, worlds[skel.find(&format!("{digit}_1_{side}"))?].t);
    (math3::length(d) > 1e-5).then(|| math3::normalize(d))
}
fn principal_axis_3d(verts: &BTreeSet<usize>, pos: &[[f32; 3]], side: Option<f32>) -> [f32; 3] {
    let pts: Vec<[f32; 3]> = verts.iter().copied().filter(|&v| side.is_none_or(|s| pos[v][0] * s >= -1e-4)).map(|v| pos[v]).collect();
    if pts.len() < 2 { return [1.0, 0.0, 0.0]; }
    let inv = 1.0 / pts.len() as f64;
    let s = pts.iter().fold([0.0f64; 3], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1]), a[2] + f64::from(p[2])]);
    let c = [s[0] * inv, s[1] * inv, s[2] * inv];
    let mut cov = [[0.0f64; 3]; 3];
    for p in &pts {
        let d = [f64::from(p[0]) - c[0], f64::from(p[1]) - c[1], f64::from(p[2]) - c[2]];
        for r in 0..3 { for col in 0..3 { cov[r][col] += d[r] * d[col]; } }
    }
    let mut v = [0.577_350_27f64; 3];
    for _ in 0..16 {
        let nv = [0, 1, 2].map(|r| cov[r][0] * v[0] + cov[r][1] * v[1] + cov[r][2] * v[2]);
        let l = (nv[0] * nv[0] + nv[1] * nv[1] + nv[2] * nv[2]).sqrt();
        if l <= 1e-18 { break; }
        v = [nv[0] / l, nv[1] / l, nv[2] / l];
    }
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn is_high_strain_flow_loop(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("nasolabial") || l.contains("mouth_") || l.contains("eyelid_") || l.ends_with("_pip") || l.contains("thumb_ip")
}
fn is_critical_margin_loop(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("mouth_commissure") || l.contains("mouth_upper_lip") || l.contains("mouth_lower_lip")
        || l.contains("eyelid_upper") || l.contains("eyelid_lower")
        || (l.contains("hand.") && (l.ends_with("_pip") || l.ends_with("_dip") || l.contains("thumb_ip")))
}
fn is_neck_collar_loop(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l == "face.neck" || l.ends_with(".neck") || l.contains("neck_collar")
}

fn extract_tri_loop_names(asset: &AssetIR, tris: &[[u32; 3]]) -> Vec<Option<String>> {
    let mut out = vec![None; tris.len()];
    let Some(prov) = &asset.provenance else { return out };
    let mut entries: Vec<_> = prov.entries.iter().filter_map(|e| match &e.handle {
        HandleKind::DrivenBy(s) => s.strip_prefix("loop::").map(|n| (n, e.triangle_ranges.as_slice(), e.vertex_ranges.as_slice(), e.triangle_count)),
        _ => None,
    }).collect();
    entries.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(b.0)));
    for (name, tr, vr, _) in entries {
        if !tr.is_empty() {
            for &(s, e) in tr { for slot in &mut out[(s as usize).min(tris.len())..(e as usize).min(tris.len())] { *slot = Some(name.to_owned()); } }
        } else if !vr.is_empty() {
            for (ti, &t) in tris.iter().enumerate() {
                if t.iter().filter(|&&v| vr.iter().any(|&(s, e)| v >= s && v < e)).count() >= 2 { out[ti] = Some(name.to_owned()); }
            }
        }
    }
    out
}

fn organic_tri_mask(asset: &AssetIR, tri_count: usize) -> Vec<bool> {
    if asset.geometry.submeshes.is_empty() { return vec![true; tri_count]; }
    let (mut mask, mut any) = (vec![false; tri_count], false);
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if classify_semantic_submesh(&sm.name, mat) == SemanticClass::Skin {
            let (s, e) = (((sm.first_index as usize) / 3).min(tri_count), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count));
            for slot in &mut mask[s..e] { *slot = true; any = true; }
        }
    }
    if any { mask } else { vec![true; tri_count] }
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
}
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{ProvenanceEntry, ProvenanceTableIR, SocketIR};

    fn loop_ent(name: &str, r: (u32, u32)) -> ProvenanceEntry {
        ProvenanceEntry { handle: HandleKind::DrivenBy(format!("loop::{name}")), triangle_ranges: vec![r], vertex_ranges: vec![], triangle_count: (r.1 - r.0) as usize, vertex_count: 0 }
    }
    fn two_bands(dx_a: f32, dx_b: f32) -> (AssetIR, Vec<[f32; 3]>) {
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        for iy in 0..=3 { for ix in 0..=3 { pos.push([ix as f32 * dx_a, iy as f32 * dx_a, 0.0]); } }
        for iy in 0..3u32 { for ix in 0..3u32 { let v = iy * 4 + ix; idx.extend_from_slice(&[v, v + 1, v + 5, v, v + 5, v + 4]); } }
        let (a_end, base_b, x0) = ((idx.len() / 3) as u32, pos.len() as u32, 3.0 * dx_a);
        for iy in 0..=3 { for ix in 0..=3 { pos.push([x0 + ix as f32 * dx_b, if ix == 0 { iy as f32 * dx_a } else { iy as f32 * dx_b }, 0.0]); } }
        for iy in 0..3u32 { for ix in 0..3u32 { let v = base_b + iy * 4 + ix; idx.extend_from_slice(&[v, v + 1, v + 5, v, v + 5, v + 4]); } }
        let mut a = AssetIR::new("bands"); a.geometry.positions = pos.clone(); a.geometry.indices = idx;
        a.provenance = Some(ProvenanceTableIR { entries: vec![loop_ent("face.neck", (0, a_end)), loop_ent("torso.pectoral", (a_end, (a.geometry.indices.len() / 3) as u32))] });
        (a, pos)
    }

    #[test]
    fn clean_quad_topology_passes_while_cliff_45deg_star_and_neck_necklace_fail() {
        let (a_ok, p_ok) = two_bands(0.010, 0.014);
        let r_ok = audit_topo_flow(&a_ok, &p_ok);
        assert!(r_ok.passed_topo_flow_gate && r_ok.max_adjacent_edge_ratio <= 1.6 && r_ok.pole_zone_audit.max_organic_skin_valence == 4);

        let (a_cliff, p_cliff) = two_bands(0.005, 0.022);
        let r_cliff = audit_topo_flow(&a_cliff, &p_cliff);
        assert!(!r_cliff.passed_density_cliff_gate && r_cliff.max_adjacent_edge_ratio > 3.0);

        let (mut a_flow, p_flow) = two_bands(0.010, 0.010);
        a_flow.provenance = Some(ProvenanceTableIR { entries: vec![loop_ent("face.nasolabial", (0, (a_flow.geometry.indices.len() / 3) as u32))] });
        let mk = |n: &str, p: [f32; 3]| SocketIR { name: n.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
        a_flow.sockets = vec![mk("head.nose.ala_l", [0.0, 0.04, 0.0]), mk("head.mouth.corner_l", [0.04, 0.0, 0.0])];
        let r_flow = audit_topo_flow(&a_flow, &p_flow);
        assert!(!r_flow.passed_edge_flow_gate && r_flow.mean_alignment_score < 0.75);

        let (mut a_pole, mut p_pole) = (a_flow, p_flow);
        let base = p_pole.len() as u32;
        p_pole.push([0.10, 0.0, 0.0]);
        for i in 0..9 { let (s, c) = dmath::sin_cos((i as f32 / 9.0) * 2.0 * core::f32::consts::PI); p_pole.push([0.10 + 0.015 * c, 0.015 * s, 0.0]); }
        let ts = (a_pole.geometry.indices.len() / 3) as u32;
        for i in 0..9u32 { a_pole.geometry.indices.extend_from_slice(&[base, base + 1 + i, base + 1 + (i + 1) % 9]); }
        a_pole.geometry.positions = p_pole.clone();
        a_pole.provenance.as_mut().unwrap().entries.push(loop_ent("face.mouth_commissure", (ts, (a_pole.geometry.indices.len() / 3) as u32)));
        let r_pole = audit_topo_flow(&a_pole, &p_pole);
        assert!(!r_pole.pole_zone_audit.passed_pole_zone_gate && r_pole.pole_zone_audit.max_organic_skin_valence == 9 && r_pole.pole_zone_audit.poles_on_critical_margins == 1);
    }

    #[test]
    fn curved_and_zone_split_quad_grid_reports_zero_false_poles_and_exact_valence() {
        // 6x6 curved saddle quad grid triangulated along the SHORTER diagonal (diag/cross < 0.75)
        // with two adjacent quads split across submesh boundaries (simulating hit-zone partitioning).
        let (mut pos, mut sub0, mut sub1) = (Vec::new(), Vec::new(), Vec::new());
        for iy in 0..=5 {
            for ix in 0..=5 {
                let (u, v) = (ix as f32 * 0.01, iy as f32 * 0.01);
                let z = 0.008 * dmath::sin(u * 45.0) * dmath::cos(v * 45.0) + 0.012 * ((u - 0.025) * (u - 0.025) - (v - 0.025) * (v - 0.025)) * 100.0;
                pos.push([u, v, z]);
            }
        }
        for iy in 0..5u32 {
            for ix in 0..5u32 {
                let (a, b, c, d) = (iy * 6 + ix, iy * 6 + ix + 1, (iy + 1) * 6 + ix + 1, (iy + 1) * 6 + ix);
                let dac = math3::length(math3::sub(pos[a as usize], pos[c as usize]));
                let dbd = math3::length(math3::sub(pos[b as usize], pos[d as usize]));
                let (t0, t1) = if dac < dbd { ([a, b, c], [a, c, d]) } else { ([a, b, d], [b, c, d]) };
                if iy == 2 && (ix == 1 || ix == 2) {
                    sub0.extend_from_slice(&t0);
                    sub1.extend_from_slice(&t1);
                } else if iy < 3 {
                    sub0.extend_from_slice(&t0); sub0.extend_from_slice(&t1);
                } else {
                    sub1.extend_from_slice(&t0); sub1.extend_from_slice(&t1);
                }
            }
        }
        let s0_n = sub0.len() as u32;
        let s1_n = sub1.len() as u32;
        let mut idx = sub0; idx.extend_from_slice(&sub1);
        let mut a = AssetIR::new("curved_zone_split_quads");
        a.geometry.positions = pos.clone();
        a.geometry.indices = idx;
        a.geometry.submeshes = vec![
            specula_asset_ir::SubmeshIR { name: "skin_a".into(), material_index: 0, first_index: 0, index_count: s0_n, zone_bit: Some(0) },
            specula_asset_ir::SubmeshIR { name: "skin_b".into(), material_index: 0, first_index: s0_n, index_count: s1_n, zone_bit: Some(1) },
        ];
        a.materials = vec![specula_asset_ir::MaterialSlotIR { name: "skin".into(), ..specula_asset_ir::MaterialSlotIR::default() }];
        a.provenance = Some(ProvenanceTableIR { entries: vec![loop_ent("face.cheek_buccal", (0, (s0_n + s1_n) / 3))] });
        let rep = audit_topo_flow(&a, &pos);
        assert_eq!(rep.pole_zone_audit.total_organic_poles, 0, "curved zone-split pure-quad grid must have 0 false poles: {:?}", rep.pole_zone_audit);
        assert_eq!(rep.pole_zone_audit.max_organic_skin_valence, 4);
        assert!(rep.passed_topo_flow_gate);

        // Append a genuine 8-valence fan component -> must report exact valence 8 without fusing.
        let base = pos.len() as u32;
        pos.push([0.12, 0.025, 0.0]);
        for i in 0..8 {
            let (s, c) = dmath::sin_cos((i as f32 / 8.0) * 2.0 * core::f32::consts::PI);
            pos.push([0.12 + 0.015 * c, 0.025 + 0.015 * s, 0.0]);
        }
        let fan_start = a.geometry.indices.len() as u32;
        for i in 0..8u32 { a.geometry.indices.extend_from_slice(&[base, base + 1 + i, base + 1 + (i + 1) % 8]); }
        a.geometry.positions = pos.clone();
        a.geometry.submeshes.push(specula_asset_ir::SubmeshIR { name: "skin_c".into(), material_index: 0, first_index: fan_start, index_count: 24, zone_bit: Some(2) });
        let rep8 = audit_topo_flow(&a, &pos);
        assert_eq!(rep8.pole_zone_audit.max_organic_skin_valence, 8);
        assert!(!rep8.pole_zone_audit.passed_pole_zone_gate);
    }
}
