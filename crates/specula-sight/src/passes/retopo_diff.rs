//! Index-Invariant Surface-to-Surface & Topology/Retopo Diff Pass (`retopo_diff`).
//!
//! Compares any two meshes (`asset_a` vs `asset_b`) regardless of vertex/triangle counts, packing
//! order, winding rotation, or full retopology. Evaluates bidirectional closest-point-on-triangle
//! surface deltas via a deterministic uniform spatial hash grid (`BTreeMap<[i32; 3], Vec<usize>>`)
//! with expanding shell pruning, audits welded topological poles against high-strain facial/hand
//! landmarks, and diffs `"loop::..."` provenance regions (`specula_core::dmath`, zero `unsafe`).

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::resolve_socket_world;
use crate::passes::quad_topology::{build_tri_submesh_ids, detect_quad_diagonals, weld_positions};
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};

const MAX_SURFACE_SAMPLES: usize = 8_000;
const MAX_HIGH_STRAIN_POLES: usize = 16;

/// One welded non-regular interior vertex (topological pole) audited against strain landmarks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoleZoneFinding {
    pub xyz_mm: [f32; 3],
    pub valence: usize,
    pub near_landmark: String,
    pub in_high_strain_zone: bool,
}

impl PoleZoneFinding {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("xyz_mm", Json::arr(self.xyz_mm.map(|v| Json::from(rn(v, 100.0))))), ("valence", Json::from(self.valence)),
            ("near_landmark", Json::from(self.near_landmark.as_str())), ("in_high_strain_zone", Json::from(self.in_high_strain_zone)),
        ])
    }
}

/// Surface-to-surface delta summary for one named `loop::` provenance region on mesh B.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegionSurfaceDelta {
    pub region: String,
    pub sample_count: usize,
    pub rms_mm: f32,
    pub p95_mm: f32,
    pub max_mm: f32,
    pub mean_signed_mm: f32,
}

impl RegionSurfaceDelta {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("region", Json::from(self.region.as_str())), ("sample_count", Json::from(self.sample_count)),
            ("rms_mm", Json::from(rn(self.rms_mm, 1000.0))), ("p95_mm", Json::from(rn(self.p95_mm, 1000.0))),
            ("max_mm", Json::from(rn(self.max_mm, 1000.0))), ("mean_signed_mm", Json::from(rn(self.mean_signed_mm, 1000.0))),
        ])
    }
}

/// Complete index-invariant surface-to-surface, loop provenance, and pole-placement diff report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RetopoDiffReport {
    pub vert_count_a: usize,
    pub vert_count_b: usize,
    pub tri_count_a: usize,
    pub tri_count_b: usize,
    pub rms_surface_delta_mm: f32,
    pub p95_surface_delta_mm: f32,
    pub hausdorff_max_mm: f32,
    pub mean_signed_delta_mm: f32,
    pub loop_count_a: usize,
    pub loop_count_b: usize,
    pub added_loops: Vec<String>,
    pub removed_loops: Vec<String>,
    pub pole_count_a: usize,
    pub pole_count_b: usize,
    pub poles_in_high_strain_zones_a: usize,
    pub poles_in_high_strain_zones_b: usize,
    pub high_strain_poles_b: Vec<PoleZoneFinding>,
    pub per_loop_surface_deltas: BTreeMap<String, RegionSurfaceDelta>,
    pub is_surface_equivalent: bool,
}

impl RetopoDiffReport {
    pub fn to_json(&self) -> Json {
        let per_loop: Vec<(&str, Json)> = self.per_loop_surface_deltas.iter().map(|(k, v)| (k.as_str(), v.to_json())).collect();
        Json::obj([
            ("vert_count_a", Json::from(self.vert_count_a)), ("vert_count_b", Json::from(self.vert_count_b)),
            ("tri_count_a", Json::from(self.tri_count_a)), ("tri_count_b", Json::from(self.tri_count_b)),
            ("rms_surface_delta_mm", Json::from(rn(self.rms_surface_delta_mm, 1000.0))), ("p95_surface_delta_mm", Json::from(rn(self.p95_surface_delta_mm, 1000.0))),
            ("hausdorff_max_mm", Json::from(rn(self.hausdorff_max_mm, 1000.0))), ("mean_signed_delta_mm", Json::from(rn(self.mean_signed_delta_mm, 1000.0))),
            ("loop_count_a", Json::from(self.loop_count_a)), ("loop_count_b", Json::from(self.loop_count_b)),
            ("added_loops", Json::arr(self.added_loops.iter().map(|s| Json::from(s.as_str())))),
            ("removed_loops", Json::arr(self.removed_loops.iter().map(|s| Json::from(s.as_str())))),
            ("pole_count_a", Json::from(self.pole_count_a)), ("pole_count_b", Json::from(self.pole_count_b)),
            ("poles_in_high_strain_zones_a", Json::from(self.poles_in_high_strain_zones_a)), ("poles_in_high_strain_zones_b", Json::from(self.poles_in_high_strain_zones_b)),
            ("high_strain_poles_b", Json::arr(self.high_strain_poles_b.iter().map(PoleZoneFinding::to_json))),
            ("per_loop_surface_deltas", Json::obj(per_loop)), ("is_surface_equivalent", Json::from(self.is_surface_equivalent)),
        ])
    }
}

struct TriRec { v: [u32; 3], nrm: [f32; 3], lo: [f32; 3], hi: [f32; 3] }
struct WeldedMesh { v2w: Vec<Option<usize>>, pos: Vec<[f32; 3]>, nrm: Vec<[f32; 3]>, deg: Vec<u32>, tris: Vec<TriRec>, poles: Vec<(usize, usize)> }
struct SpatialTriGrid { origin: [f32; 3], h: f32, inv_h: f32, cmin: [i32; 3], cmax: [i32; 3], cells: BTreeMap<[i32; 3], Vec<usize>>, overflow: Vec<usize> }
struct QueryBest { p: [f32; 3], cur: u32, d2: f32, ti: usize, q: [f32; 3], b: [f32; 3], found: bool }

/// Computes an index-invariant surface, loop, and topological-pole diff between `asset_a` and `asset_b`.
pub fn diff_retopo_surface(asset_a: &AssetIR, pos_a: &[[f32; 3]], asset_b: &AssetIR, pos_b: &[[f32; 3]]) -> RetopoDiffReport {
    let (ta_raw, tb_raw) = (asset_a.geometry.indices.as_chunks::<3>().0, asset_b.geometry.indices.as_chunks::<3>().0);
    let (lta, ltb) = (extract_tri_loop_names(asset_a, ta_raw), extract_tri_loop_names(asset_b, tb_raw));
    let (sa_ok, sb_ok) = (skin_submeshes_aligned(asset_a, ta_raw.len(), &lta), skin_submeshes_aligned(asset_b, tb_raw.len(), &ltb));
    let use_submesh_skin = sa_ok && sb_ok;
    let (ma, mb) = (WeldedMesh::build(asset_a, pos_a, ta_raw, &lta, use_submesh_skin), WeldedMesh::build(asset_b, pos_b, tb_raw, &ltb, use_submesh_skin));
    let (la, lb) = (extract_loop_welds(asset_a, ta_raw, &ma), extract_loop_welds(asset_b, tb_raw, &mb));
    let (za, zb) = (collect_high_strain_zones(asset_a), collect_high_strain_zones(asset_b));
    let (poles_hs_a, _) = audit_poles_in_zones(&ma, if za.is_empty() { &zb } else { &za });
    let (poles_hs_b, high_strain_poles_b) = audit_poles_in_zones(&mb, if zb.is_empty() { &za } else { &zb });
    let mut rep = RetopoDiffReport {
        vert_count_a: pos_a.len(), vert_count_b: pos_b.len(), tri_count_a: ta_raw.len(), tri_count_b: tb_raw.len(),
        loop_count_a: la.len(), loop_count_b: lb.len(),
        added_loops: lb.keys().filter(|k| !la.contains_key(*k)).cloned().collect(),
        removed_loops: la.keys().filter(|k| !lb.contains_key(*k)).cloned().collect(),
        pole_count_a: ma.poles.len(), pole_count_b: mb.poles.len(),
        poles_in_high_strain_zones_a: poles_hs_a, poles_in_high_strain_zones_b: poles_hs_b,
        high_strain_poles_b, ..RetopoDiffReport::default()
    };
    if ma.tris.is_empty() || mb.tris.is_empty() { rep.is_surface_equivalent = ma.tris.is_empty() && mb.tris.is_empty(); return rep; }

    let (ga, gb) = (SpatialTriGrid::build(&ma), SpatialTriGrid::build(&mb));
    let (mut sta, mut ida, mut stb, mut idb) = (vec![0u32; ma.tris.len()], 0u32, vec![0u32; mb.tris.len()], 0u32);
    let act_a: Vec<usize> = (0..ma.pos.len()).filter(|&w| ma.deg[w] > 0).collect();
    let act_b: Vec<usize> = (0..mb.pos.len()).filter(|&w| mb.deg[w] > 0).collect();
    let (mut dists, mut sum_sq, mut sum_sgn) = (Vec::new(), 0.0f64, 0.0f64);
    for &w in act_a.iter().step_by(sample_stride(act_a.len())) {
        if let Some((d, s)) = gb.closest(&mb, ma.pos[w], &mut stb, &mut idb) {
            dists.push(d); sum_sq += (d as f64) * (d as f64); sum_sgn += -(s as f64); // A behind B => B grew outward
        }
    }
    let mut b_to_a: Vec<Option<(f32, f32)>> = vec![None; mb.pos.len()];
    for &w in act_b.iter().step_by(sample_stride(act_b.len())) {
        if let Some((d, s)) = ga.closest(&ma, mb.pos[w], &mut sta, &mut ida) {
            b_to_a[w] = Some((d, s)); dists.push(d); sum_sq += (d as f64) * (d as f64); sum_sgn += s as f64;
        }
    }
    if !dists.is_empty() {
        let (rms, p95, max_d, mean_s) = summarize_deltas(&mut dists, sum_sq, sum_sgn);
        rep.rms_surface_delta_mm = rms; rep.p95_surface_delta_mm = p95; rep.hausdorff_max_mm = max_d;
        rep.mean_signed_delta_mm = mean_s; rep.is_surface_equivalent = rms < 0.05 && max_d < 0.15;
    }
    for (name, wids) in &lb {
        let (mut ld, mut lq, mut ls) = (Vec::new(), 0.0f64, 0.0f64);
        for &w in wids.iter().step_by(sample_stride(wids.len())) {
            let res = b_to_a[w].or_else(|| { let q = ga.closest(&ma, mb.pos[w], &mut sta, &mut ida); b_to_a[w] = q; q });
            if let Some((d, s)) = res { ld.push(d); lq += (d as f64) * (d as f64); ls += s as f64; }
        }
        if !ld.is_empty() {
            let (rms_mm, p95_mm, max_mm, mean_signed_mm) = summarize_deltas(&mut ld, lq, ls);
            rep.per_loop_surface_deltas.insert(name.clone(), RegionSurfaceDelta { region: name.clone(), sample_count: ld.len(), rms_mm, p95_mm, max_mm, mean_signed_mm });
        }
    }
    rep
}

impl WeldedMesh {
    /// Welds coincident vertices on a `1e5` per-metre integer grid in canonical spatial order so
    /// UV seam splits never create fake poles, and reconstructs true quad-boundary valence (`!= 4`)
    /// on organic skin via `quad_topology::detect_quad_diagonals` (matching `topo_flow_audit`).
    fn build(asset: &AssetIR, pos: &[[f32; 3]], raw_tris: &[[u32; 3]], tri_loop: &[Option<String>], use_submesh_skin: bool) -> Self {
        let (v2w, wpos) = weld_positions(pos);
        let nw = wpos.len();
        let org_tri = organic_pole_tri_mask(asset, raw_tris.len(), tri_loop, use_submesh_skin);
        let tri_sub = if use_submesh_skin { build_tri_submesh_ids(asset, raw_tris.len()) } else { vec![0u32; raw_tris.len()] };
        let (mut nacc, mut deg, mut tris) = (vec![[0.0f64; 3]; nw], vec![0u32; nw], Vec::with_capacity(raw_tris.len()));
        let mut org_wtris = Vec::with_capacity(raw_tris.len());
        for (ti, &t) in raw_tris.iter().enumerate() {
            let (Some(wa), Some(wb), Some(wc)) = (v2w.get(t[0] as usize).copied().flatten(), v2w.get(t[1] as usize).copied().flatten(), v2w.get(t[2] as usize).copied().flatten()) else { continue };
            if wa == wb || wb == wc || wc == wa { continue; }
            let (pa, pb, pc) = (wpos[wa], wpos[wb], wpos[wc]);
            let rn = math3::tri_normal(pa, pb, pc);
            let nl = math3::length(rn);
            if nl <= 1e-14 { continue; }
            let unit_n = math3::scale(rn, 1.0 / nl);
            for w in [wa, wb, wc] { deg[w] += 1; for (a, &r) in nacc[w].iter_mut().zip(&rn) { *a += r as f64; } }
            tris.push(TriRec { v: [wa as u32, wb as u32, wc as u32], nrm: unit_n, lo: math3::vmin(math3::vmin(pa, pb), pc), hi: math3::vmax(math3::vmax(pa, pb), pc) });
            if org_tri[ti] && nl > 1e-12 { org_wtris.push((ti, [wa, wb, wc], unit_n)); }
        }
        let nrm = nacc.into_iter().map(|a| {
            let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
            if l > 1e-18 { [(a[0] / l) as f32, (a[1] / l) as f32, (a[2] / l) as f32] } else { [0.0; 3] }
        }).collect();
        // Canonicalize reversed triangle streams so stream-paired quad reconstruction is invariant to full reversals.
        let tc = raw_tris.len();
        let rev_stream = (0..(org_wtris.len() / 2)).find_map(|k| {
            let a = canon_tri_key(org_wtris[k].1);
            let b = canon_tri_key(org_wtris[org_wtris.len() - 1 - k].1);
            (a != b).then_some(a > b)
        }).unwrap_or(false);
        let mut tri_groups: Vec<(u32, Option<&str>)> = (0..tc).map(|ti| (tri_sub[ti], tri_loop[ti].as_deref())).collect();
        if rev_stream {
            org_wtris.reverse();
            for rec in &mut org_wtris { rec.0 = (tc - 1) - rec.0; }
            tri_groups.reverse();
        }
        let mut edge_to_wtris = BTreeMap::<(usize, usize), Vec<usize>>::new();
        for (wti, &(_, [wa, wb, wc], _)) in org_wtris.iter().enumerate() {
            for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
                edge_to_wtris.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(wti);
            }
        }
        let quad_diags = detect_quad_diagonals(&wpos, &org_wtris, &tri_groups, &edge_to_wtris);
        let (mut qdeg, mut border) = (vec![0usize; nw], vec![false; nw]);
        for (&(u, v), inc) in &edge_to_wtris {
            if inc.len() == 1 { border[u] = true; border[v] = true; }
            if quad_diags.contains(&(u, v)) { continue; }
            qdeg[u] += 1; qdeg[v] += 1;
        }
        let poles = (0..nw).filter(|&w| !border[w] && qdeg[w] > 0 && qdeg[w] != 4).map(|w| (w, qdeg[w])).collect();
        WeldedMesh { v2w, pos: wpos, nrm, deg, tris, poles }
    }
}

#[inline]
fn canon_tri_key(mut t: [usize; 3]) -> [usize; 3] { t.sort_unstable(); t }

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
            for (ti, &t) in tris.iter().enumerate() { if t.iter().filter(|&&v| vr.iter().any(|&(s, e)| v >= s && v < e)).count() >= 2 { out[ti] = Some(name.to_owned()); } }
        }
    }
    out
}

fn skin_submeshes_aligned(asset: &AssetIR, tri_count: usize, tri_loop: &[Option<String>]) -> bool {
    if asset.geometry.submeshes.is_empty() { return false; }
    let (mut skin_n, mut loop_n, mut both_n) = (0usize, 0usize, 0usize);
    let mut skin = vec![false; tri_count];
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if classify_semantic_submesh(&sm.name, mat) == SemanticClass::Skin {
            let (s, e) = (((sm.first_index as usize) / 3).min(tri_count), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count));
            for slot in &mut skin[s..e] { *slot = true; }
        }
    }
    for ti in 0..tri_count {
        if skin[ti] { skin_n += 1; }
        if tri_loop[ti].is_some() { loop_n += 1; if skin[ti] { both_n += 1; } }
    }
    skin_n > 0 && (loop_n == 0 || both_n * 10 >= loop_n * 9)
}

fn organic_pole_tri_mask(asset: &AssetIR, tri_count: usize, tri_loop: &[Option<String>], use_submesh_skin: bool) -> Vec<bool> {
    if use_submesh_skin {
        let mut mask = vec![false; tri_count];
        for sm in &asset.geometry.submeshes {
            let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
            if classify_semantic_submesh(&sm.name, mat) == SemanticClass::Skin {
                let (s, e) = (((sm.first_index as usize) / 3).min(tri_count), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count));
                for slot in &mut mask[s..e] { *slot = true; }
            }
        }
        return mask;
    }
    if tri_loop.iter().any(Option::is_some) { return tri_loop.iter().map(Option::is_some).collect(); }
    vec![true; tri_count]
}

impl QueryBest {
    #[inline]
    fn test(&mut self, mesh: &WeldedMesh, ti: usize, stamps: &mut [u32]) {
        if stamps[ti] == self.cur { return; }
        stamps[ti] = self.cur;
        let tr = &mesh.tris[ti];
        if aabb_dist_sq(self.p, tr.lo, tr.hi) >= self.d2 { return; }
        let (d2, q, b) = closest_point_on_tri(self.p, mesh.pos[tr.v[0] as usize], mesh.pos[tr.v[1] as usize], mesh.pos[tr.v[2] as usize]);
        if d2 < self.d2 { self.d2 = d2; self.ti = ti; self.q = q; self.b = b; self.found = true; }
    }
}

impl SpatialTriGrid {
    fn build(mesh: &WeldedMesh) -> Self {
        let (mut bmin, mut bmax) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for tr in &mesh.tris { bmin = math3::vmin(bmin, tr.lo); bmax = math3::vmax(bmax, tr.hi); }
        let h = (math3::length(math3::sub(bmax, bmin)) / (mesh.tris.len() as f32).sqrt().clamp(2.0, 96.0)).max(1e-4);
        let (inv_h, origin) = (1.0 / h, bmin);
        let v_cell: Vec<[i32; 3]> = mesh.pos.iter().map(|&p| [0, 1, 2].map(|k| dmath::floor((p[k] - origin[k]) * inv_h) as i32)).collect();
        let (mut cmin, mut cmax, mut overflow) = ([i32::MAX; 3], [i32::MIN; 3], Vec::new());
        let mut pairs: Vec<([i32; 3], u32)> = Vec::with_capacity(mesh.tris.len() * 2);
        for (ti, tr) in mesh.tris.iter().enumerate() {
            let (ca, cb, cc) = (v_cell[tr.v[0] as usize], v_cell[tr.v[1] as usize], v_cell[tr.v[2] as usize]);
            let (lo, hi) = ([0, 1, 2].map(|k| ca[k].min(cb[k]).min(cc[k])), [0, 1, 2].map(|k| ca[k].max(cb[k]).max(cc[k])));
            if (0..3).fold(1i64, |acc, k| acc.saturating_mul(hi[k] as i64 - lo[k] as i64 + 1)) > 64 { overflow.push(ti); continue; }
            for k in 0..3 { cmin[k] = cmin[k].min(lo[k]); cmax[k] = cmax[k].max(hi[k]); }
            for cx in lo[0]..=hi[0] { for cy in lo[1]..=hi[1] { for cz in lo[2]..=hi[2] { pairs.push(([cx, cy, cz], ti as u32)); } } }
        }
        pairs.sort_unstable_by_key(|x| x.0);
        let (mut cells, mut i) = (BTreeMap::<[i32; 3], Vec<usize>>::new(), 0usize);
        while i < pairs.len() {
            let mut j = i + 1;
            while j < pairs.len() && pairs[j].0 == pairs[i].0 { j += 1; }
            cells.insert(pairs[i].0, pairs[i..j].iter().map(|x| x.1 as usize).collect());
            i = j;
        }
        SpatialTriGrid { origin, h, inv_h, cmin, cmax, cells, overflow }
    }

    fn visit_shell(&self, mesh: &WeldedMesh, cs: [i32; 3], r: i32, best: &mut QueryBest, stamps: &mut [u32]) {
        if r == 0 {
            if let Some(l) = self.cells.get(&cs) { for &ti in l { best.test(mesh, ti, stamps); } }
            return;
        }
        let lo = [0, 1, 2].map(|k| cs[k].saturating_sub(r).max(self.cmin[k]));
        let hi = [0, 1, 2].map(|k| cs[k].saturating_add(r).min(self.cmax[k]));
        let (p, eps) = (best.p, 1e-5 * self.h);
        let axis_d = |k: usize, c: i32| {
            let a = self.origin[k] + c as f32 * self.h;
            (if p[k] < a { a - p[k] } else if p[k] > a + self.h { p[k] - (a + self.h) } else { 0.0 } - eps).max(0.0)
        };
        for cx in lo[0]..=hi[0] {
            let dx = axis_d(0, cx);
            if dx * dx >= best.d2 { continue; }
            let on_x = (cx - cs[0]).abs() == r;
            for cy in lo[1]..=hi[1] {
                let dy = axis_d(1, cy);
                let dxy2 = dx * dx + dy * dy;
                if dxy2 >= best.d2 { continue; }
                let mut check_z = |cz: i32| {
                    let dz = axis_d(2, cz);
                    if dxy2 + dz * dz < best.d2 { if let Some(l) = self.cells.get(&[cx, cy, cz]) { for &ti in l { best.test(mesh, ti, stamps); } } }
                };
                if on_x || (cy - cs[1]).abs() == r { for cz in lo[2]..=hi[2] { check_z(cz); } }
                else { for cz in [cs[2].saturating_sub(r), cs[2].saturating_add(r)] { if (lo[2]..=hi[2]).contains(&cz) { check_z(cz); } } }
            }
        }
    }

    /// Exact closest-point-on-triangle distance and signed normal projection `(dist_mm, signed_mm)`.
    fn closest(&self, mesh: &WeldedMesh, p: [f32; 3], stamps: &mut [u32], stamp_id: &mut u32) -> Option<(f32, f32)> {
        if mesh.tris.is_empty() { return None; }
        if *stamp_id == u32::MAX { stamps.fill(0); *stamp_id = 0; }
        *stamp_id += 1;
        let mut best = QueryBest { p, cur: *stamp_id, d2: f32::INFINITY, ti: 0, q: [0.0; 3], b: [1.0, 0.0, 0.0], found: false };
        for &ti in &self.overflow { best.test(mesh, ti, stamps); }
        let mut proved = self.cells.is_empty();
        if !proved {
            let cs = [0, 1, 2].map(|k| (dmath::floor((p[k] - self.origin[k]) * self.inv_h) as i32).clamp(self.cmin[k], self.cmax[k]));
            for r in 0..=5i32 {
                self.visit_shell(mesh, cs, r, &mut best, stamps);
                let (mut min_out, mut covered) = (f32::INFINITY, true);
                for k in 0..3 {
                    let (lc, hc) = (cs[k].saturating_sub(r), cs[k].saturating_add(r));
                    if lc > self.cmin[k] { covered = false; min_out = min_out.min((p[k] - (self.origin[k] + lc as f32 * self.h)).max(0.0)); }
                    if hc < self.cmax[k] { covered = false; min_out = min_out.min((self.origin[k] + hc.saturating_add(1) as f32 * self.h - p[k]).max(0.0)); }
                }
                let safe = (min_out - 1e-5 * self.h).max(0.0);
                if covered || (best.found && (best.d2 == 0.0 || safe * safe >= best.d2)) { proved = true; break; }
            }
        }
        if !proved { for ti in 0..mesh.tris.len() { best.test(mesh, ti, stamps); } }
        if !best.found { return None; }
        let tr = &mesh.tris[best.ti];
        let n_eff = if best.b[0] > 1e-4 && best.b[1] > 1e-4 && best.b[2] > 1e-4 { tr.nrm } else {
            let bn = (0..3).fold([0.0; 3], |acc, k| math3::add(acc, math3::scale(mesh.nrm[tr.v[k] as usize], best.b[k])));
            if math3::length(bn) > 1e-4 { math3::normalize(bn) } else { tr.nrm }
        };
        Some((best.d2.sqrt() * 1000.0, math3::dot(math3::sub(p, best.q), n_eff) * 1000.0))
    }
}

/// Exact closest point and barycentric weights on triangle `(a, b, c)` (Ericson §5.1.5).
fn closest_point_on_tri(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> (f32, [f32; 3], [f32; 3]) {
    let d2 = |q: [f32; 3]| { let d = math3::sub(p, q); math3::dot(d, d) };
    let (ab, ac, ap) = (math3::sub(b, a), math3::sub(c, a), math3::sub(p, a));
    let (d1, d2a) = (math3::dot(ab, ap), math3::dot(ac, ap));
    if d1 <= 0.0 && d2a <= 0.0 { return (math3::dot(ap, ap), a, [1.0, 0.0, 0.0]); }
    let bp = math3::sub(p, b);
    let (d3, d4) = (math3::dot(ab, bp), math3::dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return (math3::dot(bp, bp), b, [0.0, 1.0, 0.0]); }
    let vc = d1 * d4 - d3 * d2a;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { let v = d1 / (d1 - d3).max(1e-20); let q = math3::add(a, math3::scale(ab, v)); return (d2(q), q, [1.0 - v, v, 0.0]); }
    let cp = math3::sub(p, c);
    let (d5, d6) = (math3::dot(ab, cp), math3::dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return (math3::dot(cp, cp), c, [0.0, 0.0, 1.0]); }
    let vb = d5 * d2a - d1 * d6;
    if vb <= 0.0 && d2a >= 0.0 && d6 <= 0.0 { let w = d2a / (d2a - d6).max(1e-20); let q = math3::add(a, math3::scale(ac, w)); return (d2(q), q, [1.0 - w, 0.0, w]); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 { let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20); let q = math3::add(b, math3::scale(math3::sub(c, b), w)); return (d2(q), q, [0.0, 1.0 - w, w]); }
    let inv = 1.0 / (va + vb + vc).max(1e-20);
    let (v, w) = (vb * inv, vc * inv);
    let q = math3::add(a, math3::add(math3::scale(ab, v), math3::scale(ac, w)));
    (d2(q), q, [(1.0 - v - w).max(0.0), v, w])
}

#[inline]
fn aabb_dist_sq(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    (0..3).fold(0.0f32, |s, k| { let d = if p[k] < lo[k] { lo[k] - p[k] } else if p[k] > hi[k] { p[k] - hi[k] } else { 0.0 }; s + d * d })
}

fn extract_loop_welds(asset: &AssetIR, raw_tris: &[[u32; 3]], mesh: &WeldedMesh) -> BTreeMap<String, Vec<usize>> {
    let Some(prov) = &asset.provenance else { return BTreeMap::new() };
    let mut map: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for e in &prov.entries {
        let HandleKind::DrivenBy(s) = &e.handle else { continue };
        let Some(name) = s.strip_prefix("loop::").filter(|n| !n.is_empty()) else { continue };
        let set = map.entry(name.to_owned()).or_default();
        let mut push_v = |vi: usize| { if let Some(w) = mesh.v2w.get(vi).copied().flatten().filter(|&w| mesh.deg[w] > 0) { set.insert(w); } };
        if !e.triangle_ranges.is_empty() {
            for &(a, b) in &e.triangle_ranges { for &t in &raw_tris[(a as usize).min(raw_tris.len())..(b as usize).min(raw_tris.len())] { for &vi in &t { push_v(vi as usize); } } }
        } else {
            for &(a, b) in &e.vertex_ranges { for vi in (a as usize).min(mesh.v2w.len())..(b as usize).min(mesh.v2w.len()) { push_v(vi); } }
        }
    }
    map.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect()
}

fn collect_high_strain_zones(asset: &AssetIR) -> Vec<(String, [f32; 3], f32)> {
    let mut zones: Vec<_> = asset.sockets.iter().filter_map(|s| high_strain_radius(&s.name.to_ascii_lowercase()).map(|r| (s.name.clone(), resolve_socket_world(asset, s).0, r))).collect();
    if let Some(skel) = &asset.skeleton {
        for (j, w) in skel.joints.iter().zip(skel.world_transforms()) {
            if let Some(r) = high_strain_radius(&j.name.to_ascii_lowercase()) { zones.push((j.name.clone(), w.t, r)); }
        }
    }
    zones.sort_by(|a, b| a.0.cmp(&b.0));
    zones
}

fn high_strain_radius(low: &str) -> Option<f32> {
    if low.contains("commissure") || (low.contains("mouth") && low.contains("corner")) { return Some(0.015); }
    if low.contains("mouth") || low.contains("lip") || low.contains("stomion") { return Some(0.014); }
    if low.contains("eyelid") || low.contains("canthus") || (low.contains("eye") && ["upper", "lower", "inner", "outer", "lid", "margin"].iter().any(|k| low.contains(k))) { return Some(0.010); }
    let digit = ["thumb", "index", "middle", "ring", "pinky", "little", "finger"].iter().any(|k| low.contains(k));
    if low.contains("pip") || low.contains("dip") || (digit && ["_2", "_3", ".2", ".3"].iter().any(|k| low.contains(k))) { return Some(0.010); }
    None
}

fn audit_poles_in_zones(mesh: &WeldedMesh, zones: &[(String, [f32; 3], f32)]) -> (usize, Vec<PoleZoneFinding>) {
    if zones.is_empty() || mesh.poles.is_empty() { return (0, Vec::new()); }
    let mut hits: Vec<(f32, PoleZoneFinding)> = mesh.poles.iter().filter_map(|&(w, valence)| {
        let p = mesh.pos[w];
        let (d, lm) = zones.iter().filter_map(|(n, zp, r)| { let d = math3::length(math3::sub(p, *zp)); (d <= *r).then_some((d, n.as_str())) })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)))?;
        Some((d, PoleZoneFinding { xyz_mm: math3::scale(p, 1000.0), valence, near_landmark: lm.to_owned(), in_high_strain_zone: true }))
    }).collect();
    let total = hits.len();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.valence.abs_diff(4).cmp(&a.1.valence.abs_diff(4))).then_with(|| a.1.near_landmark.cmp(&b.1.near_landmark)));
    hits.truncate(MAX_HIGH_STRAIN_POLES);
    (total, hits.into_iter().map(|(_, f)| f).collect())
}

fn summarize_deltas(dists: &mut [f32], sum_sq: f64, sum_sgn: f64) -> (f32, f32, f32, f32) {
    dists.sort_by(|a, b| a.total_cmp(b));
    let (n, p95) = (dists.len() as f64, dists[(dmath::round((dists.len() - 1) as f32 * 0.95) as usize).min(dists.len() - 1)]);
    ((sum_sq / n).sqrt() as f32, p95, dists[dists.len() - 1], (sum_sgn / n) as f32)
}
#[inline] fn sample_stride(n: usize) -> usize { if n <= MAX_SURFACE_SAMPLES { 1 } else { n.div_ceil(MAX_SURFACE_SAMPLES) } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{ProvenanceEntry, ProvenanceTableIR, SocketIR};

    fn make_ico() -> (AssetIR, Vec<[f32; 3]>) {
        let phi = (1.0 + 5.0f32.sqrt()) * 0.5;
        let raw = [[-1.0, phi, 0.0], [1.0, phi, 0.0], [-1.0, -phi, 0.0], [1.0, -phi, 0.0], [0.0, -1.0, phi], [0.0, 1.0, phi],
            [0.0, -1.0, -phi], [0.0, 1.0, -phi], [phi, 0.0, -1.0], [phi, 0.0, 1.0], [-phi, 0.0, -1.0], [-phi, 0.0, 1.0]];
        let pos: Vec<[f32; 3]> = raw.into_iter().map(|v| math3::scale(math3::normalize(v), 0.10)).collect();
        let idx = vec![0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8,
            3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9, 4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9, 8, 1];
        let mut a = AssetIR::new("ico"); a.geometry.positions = pos.clone(); a.geometry.indices = idx; (a, pos)
    }

    fn make_plane(n: usize, size_m: f32, z_m: f32) -> (AssetIR, Vec<[f32; 3]>) {
        let (mut pos, mut idx, s) = (Vec::new(), Vec::new(), (n + 1) as u32);
        for iy in 0..=n { for ix in 0..=n { pos.push([ix as f32 / n as f32 * size_m, iy as f32 / n as f32 * size_m, z_m]); } }
        for iy in 0..n as u32 { for ix in 0..n as u32 { let v = iy * s + ix; idx.extend_from_slice(&[v, v + 1, v + s + 1, v, v + s + 1, v + s]); } }
        let mut a = AssetIR::new("plane"); a.geometry.positions = pos.clone(); a.geometry.indices = idx; (a, pos)
    }

    fn loop_entry(name: &str, r: (u32, u32)) -> ProvenanceEntry {
        ProvenanceEntry { handle: HandleKind::DrivenBy(format!("loop::{name}")), triangle_ranges: vec![r], vertex_ranges: vec![], triangle_count: (r.1 - r.0) as usize, vertex_count: 0 }
    }

    #[test]
    fn permuted_vertex_and_triangle_order_yields_exact_zero_diff() {
        let (a, pos_a) = make_ico();
        let (n, mut perm, mut rng) = (pos_a.len(), (0..pos_a.len()).collect::<Vec<_>>(), 0x5EED_1234u64);
        for i in (1..n).rev() { rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1); perm.swap(i, (rng as usize) % (i + 1)); }
        let (mut inv, mut pos_b) = (vec![0u32; n], perm.iter().map(|&old| pos_a[old]).collect::<Vec<_>>());
        for (ni, &oi) in perm.iter().enumerate() { inv[oi] = ni as u32; }
        let seam = pos_b.len() as u32;
        pos_b.push(pos_a[0]); // UV-seam duplicate welds cleanly without creating a fake pole.
        let mut idx_b = Vec::new();
        for (k, &t) in a.geometry.indices.as_chunks::<3>().0.iter().rev().enumerate() {
            let mut m = [inv[t[0] as usize], inv[t[1] as usize], inv[t[2] as usize]];
            if k == 0 && t[0] == 0 { m[0] = seam; }
            idx_b.extend_from_slice(&[m[k % 3], m[(k + 1) % 3], m[(k + 2) % 3]]);
        }
        let mut b = AssetIR::new("ico_perm"); b.geometry.positions = pos_b.clone(); b.geometry.indices = idx_b;
        let rep = diff_retopo_surface(&a, &pos_a, &b, &pos_b);
        assert_eq!((rep.rms_surface_delta_mm, rep.p95_surface_delta_mm, rep.hausdorff_max_mm, rep.mean_signed_delta_mm), (0.0, 0.0, 0.0, 0.0));
        assert_eq!((rep.pole_count_a, rep.pole_count_b), (12, 12));
        assert!(rep.is_surface_equivalent && rep.to_json() == diff_retopo_surface(&a, &pos_a, &b, &pos_b).to_json());
    }

    #[test]
    fn retopologized_subdivided_surface_reports_small_delta_while_shifted_surface_measures_exact_mm() {
        let (a, pos_a) = make_plane(2, 0.10, 0.0);
        let (b_same, pos_same) = make_plane(8, 0.10, 0.0);
        let r_same = diff_retopo_surface(&a, &pos_a, &b_same, &pos_same);
        assert!(r_same.rms_surface_delta_mm < 0.001 && r_same.hausdorff_max_mm < 0.001 && r_same.is_surface_equivalent);
        let (b_out, pos_out) = make_plane(8, 0.10, 0.004);
        let r_out = diff_retopo_surface(&a, &pos_a, &b_out, &pos_out);
        assert!((3.9..=4.1).contains(&r_out.rms_surface_delta_mm) && (3.9..=4.1).contains(&r_out.mean_signed_delta_mm) && !r_out.is_surface_equivalent);
        let (b_in, pos_in) = make_plane(8, 0.10, -0.004);
        let r_in = diff_retopo_surface(&a, &pos_a, &b_in, &pos_in);
        assert!((3.9..=4.1).contains(&r_in.rms_surface_delta_mm) && (-4.1..=-3.9).contains(&r_in.mean_signed_delta_mm));
    }

    #[test]
    fn detects_pole_migration_and_loop_changes() {
        let corner = [0.025, 1.560, 0.085];
        let sock = SocketIR { name: "head.mouth.corner_l".into(), parent_joint: None, position: corner, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
        let (mut a, mut pos_a) = make_plane(3, 0.03, 0.0);
        for p in &mut pos_a { p[0] += corner[0] - 0.015; p[1] += corner[1] - 0.015; p[2] = corner[2]; }
        a.geometry.positions = pos_a.clone(); a.sockets = vec![sock.clone()];
        a.provenance = Some(ProvenanceTableIR { entries: vec![loop_entry("orbicularis", (0, 9)), loop_entry("legacy_band", (9, 18))] });
        let mut pos_b = vec![[corner[0], corner[1], corner[2] + 0.002]];
        for i in 0..5 { let (s, c) = dmath::sin_cos((i as f32 / 5.0) * 2.0 * core::f32::consts::PI); pos_b.push([corner[0] + 0.015 * c, corner[1] + 0.015 * s, corner[2] + 0.002]); }
        let mut b = AssetIR::new("face_b");
        b.geometry.positions = pos_b.clone(); b.geometry.indices = (0..5u32).flat_map(|i| [0, 1 + i, 1 + (i + 1) % 5]).collect();
        b.sockets = vec![sock];
        b.provenance = Some(ProvenanceTableIR { entries: vec![loop_entry("orbicularis", (0, 3)), loop_entry("nasolabial", (3, 5))] });
        let rep = diff_retopo_surface(&a, &pos_a, &b, &pos_b);
        assert_eq!((rep.loop_count_a, rep.loop_count_b, rep.added_loops.as_slice(), rep.removed_loops.as_slice()), (2, 2, &["nasolabial".to_owned()][..], &["legacy_band".to_owned()][..]));
        assert_eq!((rep.pole_count_a, rep.pole_count_b, rep.poles_in_high_strain_zones_a, rep.poles_in_high_strain_zones_b), (0, 1, 0, 1));
        assert_eq!((rep.high_strain_poles_b.len(), rep.high_strain_poles_b[0].valence, rep.high_strain_poles_b[0].near_landmark.as_str(), rep.high_strain_poles_b[0].in_high_strain_zone), (1, 5, "head.mouth.corner_l", true));
        assert!(rep.per_loop_surface_deltas.contains_key("orbicularis") && rep.per_loop_surface_deltas.contains_key("nasolabial"));
        assert!((rep.per_loop_surface_deltas["orbicularis"].mean_signed_mm - 2.0).abs() < 0.1);
        assert_eq!(rep.to_json().get("poles_in_high_strain_zones_b").and_then(Json::as_u64), Some(1));
    }
}
