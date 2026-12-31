//! Discrete Curvature & Reflective Zebra-Stripe Surface Fairness Sight (`curvature_sight`).
//!
//! Computes welded discrete cotangent-Laplacian Mean Curvature (`H`, m⁻¹) and angle-defect
//! Gaussian Curvature (`K`, m⁻²) directly on `AssetIR` triangles (Meyer et al. 2003), quantifies
//! `flat_slab_facet_ratio` and `pole_curvature_spike_p99`, and renders a GPU-free 3-panel clay
//! fairness board (`3-Axis Raking Clay | Mean Curvature Heatmap | Reflective Zebra Stripes`).
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::passes::quad_topology::{build_tri_submesh_ids, detect_quad_diagonals, weld_positions};
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};
use crate::raster::{Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [16, 18, 24, 255];
const BAR_BG: Rgba8 = [12, 14, 20, 255];
const DIVIDER: Rgba8 = [68, 78, 96, 255];
const BADGE_BG: Rgba8 = [10, 12, 18, 215];
const BADGE_FG: Rgba8 = [240, 245, 252, 255];

/// Per-vertex discrete mean (`H`) and Gaussian (`K`) curvature field aligned with `posed_pos`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VertexCurvatureField {
    pub mean_h: Vec<f32>,
    pub gaussian_k: Vec<f32>,
    pub vertex_normals: Vec<[f32; 3]>,
    pub is_pole: Vec<bool>,
    pub is_boundary: Vec<bool>,
}

/// Quantitative surface-fairness report catching flat slabs and pinched topological poles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurvatureAuditReport {
    pub interior_vertex_count: usize,
    pub pole_vertex_count: usize,
    pub organic_tri_count: usize,
    pub flat_slab_tri_count: usize,
    pub flat_slab_facet_ratio: f32,
    pub mean_abs_curvature_m_inv: f32,
    pub mean_curvature_spike_p99: f32,
    pub pole_curvature_spike_p99: f32,
    pub gaussian_curvature_p95: f32,
    pub passed_fairness_gate: bool,
}

impl CurvatureAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("interior_vertex_count", Json::from(self.interior_vertex_count)),
            ("pole_vertex_count", Json::from(self.pole_vertex_count)),
            ("organic_tri_count", Json::from(self.organic_tri_count)),
            ("flat_slab_tri_count", Json::from(self.flat_slab_tri_count)),
            ("flat_slab_facet_ratio", Json::from(rn(self.flat_slab_facet_ratio, 10000.0))),
            ("mean_abs_curvature_m_inv", Json::from(rn(self.mean_abs_curvature_m_inv, 100.0))),
            ("mean_curvature_spike_p99", Json::from(rn(self.mean_curvature_spike_p99, 100.0))),
            ("pole_curvature_spike_p99", Json::from(rn(self.pole_curvature_spike_p99, 100.0))),
            ("gaussian_curvature_p95", Json::from(rn(self.gaussian_curvature_p95, 100.0))),
            ("passed_fairness_gate", Json::from(self.passed_fairness_gate)),
        ])
    }
}

/// Configuration for [`render_curvature_zebra_sheet`].
#[derive(Clone, Debug)]
pub struct CurvatureSheetOptions {
    pub panel_size: u32,
    pub camera: Camera,
    pub title: String,
    pub zebra_frequency: f32,
    pub hide_hair_cards: bool,
}

/// Computes welded discrete mean curvature (`H`) and Gaussian curvature (`K`) per vertex,
/// marking genuine topological quad poles (`quad_valence != 4`) via `quad_topology`.
pub fn compute_vertex_curvature(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> VertexCurvatureField {
    let (nv, tris) = (posed_pos.len(), asset.geometry.indices.as_chunks::<3>().0);
    if nv == 0 || tris.is_empty() { return VertexCurvatureField::default(); }
    let (v2w, wpos) = weld_positions(posed_pos);
    let nw = wpos.len();
    let (mut lap, mut area, mut angle_sum, mut nacc) = (vec![[0.0f64; 3]; nw], vec![0.0f64; nw], vec![0.0f64; nw], vec![[0.0f64; 3]; nw]);
    let (mut wtris, mut edge_to_wtris) = (Vec::with_capacity(tris.len()), BTreeMap::<(usize, usize), Vec<usize>>::new());

    for (ti, &t) in tris.iter().enumerate() {
        let (Some(a), Some(b), Some(c)) = (v2w.get(t[0] as usize).copied().flatten(), v2w.get(t[1] as usize).copied().flatten(), v2w.get(t[2] as usize).copied().flatten()) else { continue };
        if a == b || b == c || c == a { continue; }
        let (pa, pb, pc) = (to_f64(wpos[a]), to_f64(wpos[b]), to_f64(wpos[c]));
        let rn = cross64(sub64(pb, pa), sub64(pc, pa));
        let dbl_a = len64(rn);
        if dbl_a <= 1e-14 { continue; }
        let wti = wtris.len();
        wtris.push((ti, [a, b, c], [(rn[0] / dbl_a) as f32, (rn[1] / dbl_a) as f32, (rn[2] / dbl_a) as f32]));
        let tri_a = 0.5 * dbl_a;
        for w in [a, b, c] { area[w] += tri_a / 3.0; for k in 0..3 { nacc[w][k] += rn[k]; } }
        for (i, j, k, pi, pj, pk) in [(a, b, c, pa, pb, pc), (b, c, a, pb, pc, pa), (c, a, b, pc, pa, pb)] {
            let (e1, e2) = (sub64(pj, pi), sub64(pk, pi));
            let l12 = len64(e1) * len64(e2);
            if l12 > 1e-16 { angle_sum[i] += dmath::acos_f64((dot64(e1, e2) / l12).clamp(-1.0, 1.0)); }
            let cot_i = (dot64(e1, e2) / dbl_a).clamp(-50.0, 50.0);
            let djk = sub64(pk, pj);
            for c_ax in 0..3 { lap[j][c_ax] += cot_i * djk[c_ax]; lap[k][c_ax] -= cot_i * djk[c_ax]; }
            edge_to_wtris.entry(if j < k { (j, k) } else { (k, j) }).or_default().push(wti);
        }
    }

    let (tri_sub, tri_loop) = (build_tri_submesh_ids(asset, tris.len()), extract_tri_loop_names(asset, tris));
    let tri_groups: Vec<(u32, Option<&str>)> = (0..tris.len()).map(|ti| (tri_sub[ti], tri_loop[ti].as_deref())).collect();
    let quad_diags = if asset.geometry.positions.len() == nv {
        let mut rpos = wpos.clone();
        for (vi, &rp) in asset.geometry.positions.iter().enumerate() { if let Some(w) = v2w[vi] { rpos[w] = rp; } }
        let rtris: Vec<_> = wtris.iter().map(|&(ti, idx, n_fb)| {
            let rn = cross64(sub64(to_f64(rpos[idx[1]]), to_f64(rpos[idx[0]])), sub64(to_f64(rpos[idx[2]]), to_f64(rpos[idx[0]])));
            let rl = len64(rn);
            (ti, idx, if rl > 1e-14 { [(rn[0] / rl) as f32, (rn[1] / rl) as f32, (rn[2] / rl) as f32] } else { n_fb })
        }).collect();
        detect_quad_diagonals(&rpos, &rtris, &tri_groups, &edge_to_wtris)
    } else {
        detect_quad_diagonals(&wpos, &wtris, &tri_groups, &edge_to_wtris)
    };
    let (mut qdeg, mut w_border) = (vec![0u32; nw], vec![false; nw]);
    for (&(u, v), inc) in &edge_to_wtris {
        if inc.len() == 1 { w_border[u] = true; w_border[v] = true; }
        if quad_diags.contains(&(u, v)) { continue; }
        qdeg[u] += 1; qdeg[v] += 1;
    }
    let (mut w_nrm, mut w_h, mut w_k) = (vec![[0.0f32; 3]; nw], vec![0.0f32; nw], vec![0.0f32; nw]);
    for w in 0..nw {
        let nl = len64(nacc[w]);
        let nh = if nl > 1e-16 { [nacc[w][0] / nl, nacc[w][1] / nl, nacc[w][2] / nl] } else { [0.0, 1.0, 0.0] };
        w_nrm[w] = [nh[0] as f32, nh[1] as f32, nh[2] as f32];
        if !w_border[w] && area[w] > 1e-12 {
            let inv_4a = 1.0 / (4.0 * area[w]);
            w_h[w] = (-dot64([lap[w][0] * inv_4a, lap[w][1] * inv_4a, lap[w][2] * inv_4a], nh)) as f32;
            w_k[w] = ((2.0 * core::f64::consts::PI - angle_sum[w]) / area[w]) as f32;
        }
    }

    let mut field = VertexCurvatureField {
        mean_h: vec![0.0; nv], gaussian_k: vec![0.0; nv], vertex_normals: vec![[0.0, 1.0, 0.0]; nv],
        is_pole: vec![false; nv], is_boundary: vec![true; nv],
    };
    for vi in 0..nv {
        if let Some(w) = v2w[vi] {
            field.mean_h[vi] = w_h[w]; field.gaussian_k[vi] = w_k[w]; field.vertex_normals[vi] = w_nrm[w];
            field.is_boundary[vi] = w_border[w] || qdeg[w] == 0;
            field.is_pole[vi] = !w_border[w] && qdeg[w] > 0 && qdeg[w] != 4;
        }
    }
    field
}

/// Audits curvature fairness (`flat_slab_facet_ratio` and `pole_curvature_spike_p99`).
pub fn audit_curvature_fairness(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> CurvatureAuditReport {
    summarize_curvature(asset, posed_pos, &compute_vertex_curvature(asset, posed_pos))
}

/// Default `PassKind::CurvatureZebra` entry point framing `asset` and rendering the 3-panel
/// clay/curvature/zebra sheet alongside `CurvatureAuditReport` metrics.
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let pos = &asset.geometry.positions;
    let (_, _, center, radius) = bounds_of_positions(pos);
    let cam = Camera::from_orbit(center, radius, 32.0, 18.0, 35.0);
    let opts = CurvatureSheetOptions {
        panel_size: (size / 2).clamp(96, 512),
        camera: cam,
        title: format!("CURVATURE & ZEBRA: {}", asset.id),
        zebra_frequency: 10.0,
        hide_hair_cards: false,
    };
    let (sheet, report) = render_curvature_zebra_sheet(asset, pos, &opts);
    SightPassOutput::from_canvas("curvature_zebra", &sheet, report.to_json())
}

/// Renders the 3-panel surface-fairness diagnostic board (`3-Axis Raking Clay | Mean Curvature
/// Heatmap | Reflective Zebra Stripes`) on a pure-CPU [`Canvas`] alongside the curvature report.
pub fn render_curvature_zebra_sheet(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    opts: &CurvatureSheetOptions,
) -> (Canvas, CurvatureAuditReport) {
    let field = compute_vertex_curvature(asset, posed_pos);
    let report = summarize_curvature(asset, posed_pos, &field);
    let (pw, header_h) = (opts.panel_size.clamp(96, 1024), 22u32);
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let skip = if opts.hide_hair_cards { hair_tri_mask(asset, tris.len()) } else { vec![false; tris.len()] };

    let (mut p_clay, mut p_curv, mut p_zebra) = (Canvas::new(pw, pw, BG), Canvas::new(pw, pw, BG), Canvas::new(pw, pw, BG));
    let (h_scale, z_freq) = (report.mean_curvature_spike_p99.clamp(8.0, 200.0), opts.zebra_frequency.clamp(2.0, 32.0));
    for (ti, &t) in tris.iter().enumerate() {
        if skip[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= posed_pos.len() || b >= posed_pos.len() || c >= posed_pos.len() { continue; }
        raster_fairness_tri(
            &mut p_clay, &mut p_curv, &mut p_zebra, &opts.camera,
            [posed_pos[a], posed_pos[b], posed_pos[c]],
            [field.vertex_normals[a], field.vertex_normals[b], field.vertex_normals[c]],
            [field.mean_h[a], field.mean_h[b], field.mean_h[c]], h_scale, z_freq,
        );
    }
    p_clay.draw_label_badge(6, 6, "01 3-AXIS RAKING CLAY", BADGE_FG, BADGE_BG);
    p_curv.draw_label_badge(6, 6, "02 MEAN CURVATURE H", BADGE_FG, BADGE_BG);
    p_zebra.draw_label_badge(6, 6, "03 ZEBRA STRIPES", BADGE_FG, BADGE_BG);

    let (out_w, out_h) = (pw.saturating_mul(3), header_h.saturating_add(pw));
    let mut board = Canvas::new(out_w, out_h, BAR_BG);
    board.blit(0, header_h, &p_clay); board.blit(pw, header_h, &p_curv); board.blit(pw * 2, header_h, &p_zebra);
    board.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);
    board.draw_line_2d(pw as i32, header_h as i32, pw as i32, out_h as i32 - 1, DIVIDER);
    board.draw_line_2d((pw * 2) as i32, header_h as i32, (pw * 2) as i32, out_h as i32 - 1, DIVIDER);

    let title = if opts.title.trim().is_empty() { "CURVATURE & ZEBRA FAIRNESS" } else { opts.title.as_str() };
    board.draw_text(8, 7, title, BADGE_FG, 1);
    let stats = format!("SLAB:{:.1}% POLE_P99:{:.1} H_P99:{:.1}", report.flat_slab_facet_ratio * 100.0, report.pole_curvature_spike_p99, report.mean_curvature_spike_p99);
    board.draw_text((out_w as i32 - (stats.chars().count() as i32) * 6 - 8).max(8), 7, &stats, [130, 224, 245, 255], 1);
    (board, report)
}

fn summarize_curvature(asset: &AssetIR, posed_pos: &[[f32; 3]], field: &VertexCurvatureField) -> CurvatureAuditReport {
    let (tris, nv) = (asset.geometry.indices.as_chunks::<3>().0, posed_pos.len());
    if nv == 0 || tris.is_empty() { return CurvatureAuditReport::default(); }
    let (org_tri, tri_loop) = (organic_tri_mask(asset, tris.len()), extract_tri_loop_names(asset, tris));
    let (v2w, wpos) = weld_positions(posed_pos);
    let nw = wpos.len();
    let (mut org_vert, mut micro_tip_w, mut nose_w, mut face_nrm, mut tri_max_e, mut all_edges) = (
        vec![false; nv], vec![false; nw], vec![false; nw],
        vec![[0.0f32; 3]; tris.len()], vec![0.0f32; tris.len()], Vec::new(),
    );
    let mut edge_tris: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();

    for (ti, &t) in tris.iter().enumerate() {
        if !org_tri[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        org_vert[a] = true; org_vert[b] = true; org_vert[c] = true;
        if let Some(ln) = tri_loop[ti].as_deref() {
            if is_micro_radius_loop(ln) {
                for v in [a, b, c] { if let Some(w) = v2w[v] { micro_tip_w[w] = true; } }
            } else if ln.eq_ignore_ascii_case("face.nose") {
                for v in [a, b, c] { if let Some(w) = v2w[v] { nose_w[w] = true; } }
            }
        }
        let (pa, pb, pc) = (posed_pos[a], posed_pos[b], posed_pos[c]);
        let n = math3::normalize(math3::tri_normal(pa, pb, pc));
        if math3::dot(n, n) < 0.5 { continue; }
        face_nrm[ti] = n;
        let es = [math3::length(math3::sub(pb, pa)), math3::length(math3::sub(pc, pb)), math3::length(math3::sub(pa, pc))];
        tri_max_e[ti] = es[0].max(es[1]).max(es[2]);
        all_edges.extend_from_slice(&es);
        if let (Some(wa), Some(wb), Some(wc)) = (v2w[a], v2w[b], v2w[c]) {
            for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
                if u != v { edge_tris.entry(if u < v { (u as u32, v as u32) } else { (v as u32, u as u32) }).or_default().push(ti); }
            }
        }
    }

    let mut tri_max_dih = vec![-1.0f32; tris.len()];
    for inc in edge_tris.values() {
        if inc.len() < 2 { continue; }
        let deg = dmath::acos(math3::dot(face_nrm[inc[0]], face_nrm[inc[1]]).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
        tri_max_dih[inc[0]] = tri_max_dih[inc[0]].max(deg);
        tri_max_dih[inc[1]] = tri_max_dih[inc[1]].max(deg);
    }

    all_edges.sort_by(f32::total_cmp);
    let large_edge = (percentile(&all_edges, 0.50) * 0.85).max(0.003);
    let (mut org_n, mut flat_n) = (0usize, 0usize);
    for ti in 0..tris.len() {
        if !org_tri[ti] || tri_max_e[ti] <= 0.0 { continue; }
        org_n += 1;
        if tri_max_dih[ti] >= 0.0 && tri_max_dih[ti] < 2.0 && tri_max_e[ti] >= large_edge { flat_n += 1; }
    }
    let flat_ratio = if org_n > 0 { flat_n as f32 / org_n as f32 } else { 0.0 };

    let (mut h_abs, mut k_abs, mut pole_h, mut seen_w) = (Vec::new(), Vec::new(), Vec::new(), vec![false; nw]);
    for vi in 0..nv {
        if !org_vert[vi] || field.is_boundary[vi] { continue; }
        let Some(w) = v2w[vi] else { continue };
        if seen_w[w] { continue; }
        seen_w[w] = true;
        let ah = field.mean_h[vi].abs();
        h_abs.push(ah); k_abs.push(field.gaussian_k[vi].abs());
        // Exclude recessed downward-facing nostril cavity interior inside `face.nose` (R = 1-3 mm).
        let is_nostril_recess = nose_w[w] && field.vertex_normals[vi][1] < -0.35;
        if field.is_pole[vi] && !micro_tip_w[w] && !is_nostril_recess { pole_h.push(ah); }
    }
    h_abs.sort_by(f32::total_cmp); k_abs.sort_by(f32::total_cmp); pole_h.sort_by(f32::total_cmp);
    let mean_h = if h_abs.is_empty() { 0.0 } else { (h_abs.iter().map(|&v| f64::from(v)).sum::<f64>() / h_abs.len() as f64) as f32 };
    let (h_p99, pole_p99, k_p95) = (percentile(&h_abs, 0.99), percentile(&pole_h, 0.99), percentile(&k_abs, 0.95));

    CurvatureAuditReport {
        interior_vertex_count: h_abs.len(), pole_vertex_count: pole_h.len(),
        organic_tri_count: org_n, flat_slab_tri_count: flat_n, flat_slab_facet_ratio: flat_ratio,
        mean_abs_curvature_m_inv: mean_h, mean_curvature_spike_p99: h_p99,
        pole_curvature_spike_p99: pole_p99, gaussian_curvature_p95: k_p95,
        passed_fairness_gate: org_n > 0 && flat_ratio <= 0.15 && pole_p99 <= 250.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn raster_fairness_tri(
    p_clay: &mut Canvas, p_curv: &mut Canvas, p_zebra: &mut Canvas, cam: &Camera,
    tri_p: [[f32; 3]; 3], tri_n: [[f32; 3]; 3], tri_h: [f32; 3], h_scale: f32, zebra_freq: f32,
) {
    let (w, h) = (p_clay.width, p_clay.height);
    let (Some(s0), Some(s1), Some(s2)) = (cam.project(tri_p[0], w, h), cam.project(tri_p[1], w, h), cam.project(tri_p[2], w, h)) else { return };
    let area = edge_fn2(s0.x, s0.y, s1.x, s1.y, s2.x, s2.y);
    if area.abs() < 1e-5 || !area.is_finite() { return; }
    let (a, b, c, pa, pb, pc, na, nb, nc, ha, hb, hc, inv_a) = if area > 0.0 {
        (s0, s1, s2, tri_p[0], tri_p[1], tri_p[2], tri_n[0], tri_n[1], tri_n[2], tri_h[0], tri_h[1], tri_h[2], 1.0 / area)
    } else {
        (s0, s2, s1, tri_p[0], tri_p[2], tri_p[1], tri_n[0], tri_n[2], tri_n[1], tri_h[0], tri_h[2], tri_h[1], -1.0 / area)
    };
    let min_x = dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32;
    let max_x = dmath::ceil(a.x.max(b.x).max(c.x)).min((w as i32 - 1) as f32) as i32;
    let min_y = dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32;
    let max_y = dmath::ceil(a.y.max(b.y).max(c.y)).min((h as i32 - 1) as f32) as i32;
    let (l_top, l_left, l_right) = (math3::normalize([0.16, 0.92, 0.36]), math3::normalize([-0.92, 0.18, 0.34]), math3::normalize([0.92, 0.14, 0.36]));

    for py in min_y..=max_y {
        let (fy, row) = (py as f32 + 0.5, py as usize * w as usize);
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let w0 = edge_fn2(b.x, b.y, c.x, c.y, fx, fy);
            if w0 < 0.0 { continue; }
            let w1 = edge_fn2(c.x, c.y, a.x, a.y, fx, fy);
            if w1 < 0.0 { continue; }
            let w2 = edge_fn2(a.x, a.y, b.x, b.y, fx, fy);
            if w2 < 0.0 { continue; }
            let (l0, l1, l2) = (w0 * inv_a, w1 * inv_a, w2 * inv_a);
            let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
            let idx = row + px as usize;
            if z >= p_clay.depth[idx] { continue; }
            p_clay.depth[idx] = z; p_curv.depth[idx] = z; p_zebra.depth[idx] = z;

            let n = math3::normalize([l0 * na[0] + l1 * nb[0] + l2 * nc[0], l0 * na[1] + l1 * nb[1] + l2 * nc[1], l0 * na[2] + l1 * nb[2] + l2 * nc[2]]);
            let wp = [l0 * pa[0] + l1 * pb[0] + l2 * pc[0], l0 * pa[1] + l1 * pb[1] + l2 * pc[1], l0 * pa[2] + l1 * pb[2] + l2 * pc[2]];
            let vdir = math3::normalize(math3::sub(cam.eye, wp));
            let nf = if math3::dot(n, vdir) < 0.0 { math3::scale(n, -1.0) } else { n };

            let (k_top, k_l, k_r) = (math3::dot(nf, l_top).max(0.0), math3::dot(nf, l_left).max(0.0), math3::dot(nf, l_right).max(0.0));
            p_clay.put_pixel(px, py, to_rgba(0.14 + 0.56 * k_top + 0.14 * k_l + 0.34 * k_r, 0.14 + 0.55 * k_top + 0.24 * k_l + 0.26 * k_r, 0.15 + 0.52 * k_top + 0.36 * k_l + 0.16 * k_r));
            p_curv.put_pixel(px, py, diverging_h_color(((l0 * ha + l1 * hb + l2 * hc) / h_scale).clamp(-1.0, 1.0), (0.45 + 0.55 * k_top).clamp(0.35, 1.0)));
            let refl = math3::sub(math3::scale(nf, 2.0 * math3::dot(nf, vdir)), vdir);
            let band = ((dmath::sin((refl[1] * 0.82 + refl[0] * 0.57) * zebra_freq * core::f32::consts::PI) * 4.5).clamp(-1.0, 1.0) * 0.5 + 0.5) * 0.84 + 0.10;
            p_zebra.put_pixel(px, py, to_rgba(band, band * 0.99, band * 0.96));
        }
    }
}

fn diverging_h_color(t: f32, shade: f32) -> Rgba8 {
    let (r, g, b) = if t >= 0.0 { (0.86 + 0.14 * t, 0.86 * (1.0 - 0.72 * t), 0.84 * (1.0 - 0.82 * t)) }
        else { let u = -t; (0.86 * (1.0 - 0.82 * u), 0.86 * (1.0 - 0.36 * u), 0.86 + 0.14 * u) };
    to_rgba(r * shade, g * shade, b * shade)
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

fn hair_tri_mask(asset: &AssetIR, tri_count: usize) -> Vec<bool> {
    let mut mask = vec![false; tri_count];
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if classify_semantic_submesh(&sm.name, mat).is_alpha_hair() {
            let (s, e) = (((sm.first_index as usize) / 3).min(tri_count), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count));
            for slot in &mut mask[s..e] { *slot = true; }
        }
    }
    mask
}

fn is_micro_radius_loop(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("oral_cavity") || l.contains("eye_socket") || l == "face.ear" || l == "face.ear_root" || l.ends_with(".ear")
        || l.contains("hand.nails") || l.contains("fingertip") || l.contains("thumb_dist") || l.contains("limb.foot") || l.starts_with("foot.")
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

#[inline] fn to_f64(p: [f32; 3]) -> [f64; 3] { [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])] }
#[inline] fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline] fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
#[inline] fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline] fn len64(a: [f64; 3]) -> f64 { dot64(a, a).sqrt() }
#[inline] fn edge_fn2(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 { (px - ax) * (by - ay) - (py - ay) * (bx - ax) }
#[inline] fn to_rgba(r: f32, g: f32, b: f32) -> Rgba8 { [dmath::round(r.clamp(0.0, 1.0) * 255.0) as u8, dmath::round(g.clamp(0.0, 1.0) * 255.0) as u8, dmath::round(b.clamp(0.0, 1.0) * 255.0) as u8, 255] }
fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] }
}
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::ir::GeometryIR;
    use crate::raster::Projection;

    fn make_uv_sphere(stacks: usize, slices: usize, r: f32) -> (AssetIR, Vec<[f32; 3]>) {
        let mut g = GeometryIR::default();
        for i in 0..=stacks {
            let (sp, cp) = dmath::sin_cos((i as f32 / stacks as f32) * core::f32::consts::PI);
            for j in 0..=slices {
                let (st, ct) = dmath::sin_cos((j as f32 / slices as f32) * 2.0 * core::f32::consts::PI);
                g.positions.push([r * sp * st, r * cp, r * sp * ct]);
            }
        }
        let s = slices + 1;
        for i in 0..stacks { for j in 0..slices {
            let a = (i * s + j) as u32;
            if i > 0 { g.indices.extend_from_slice(&[a, a + s as u32, a + 1]); }
            if i + 1 < stacks { g.indices.extend_from_slice(&[a + 1, a + s as u32, a + s as u32 + 1]); }
        }}
        let pos = g.positions.clone();
        let mut a = AssetIR::new("sphere"); a.geometry = g; (a, pos)
    }

    #[test]
    fn analytic_sphere_curvature_and_three_panel_sheet_are_exact_and_deterministic() {
        let (asset, pos) = make_uv_sphere(18, 28, 0.10);
        let field = compute_vertex_curvature(&asset, &pos);
        let eq: Vec<(f32, f32)> = pos.iter().enumerate()
            .filter(|(i, p)| !field.is_boundary[*i] && p[1].abs() < 0.025)
            .map(|(i, _)| (field.mean_h[i], field.gaussian_k[i])).collect();
        let mean_h = eq.iter().map(|x| x.0).sum::<f32>() / eq.len() as f32;
        let mean_k = eq.iter().map(|x| x.1).sum::<f32>() / eq.len() as f32;
        assert!((mean_h - 10.0).abs() < 0.6 && (mean_k - 100.0).abs() < 8.0, "H={mean_h} K={mean_k}");

        let cam = Camera::look_at([0.0, 0.0, 0.45], [0.0; 3], [0.0, 1.0, 0.0], Projection::Ortho { half_height: 0.14, near: 0.01, far: 5.0 });
        let opts = CurvatureSheetOptions { panel_size: 128, camera: cam, title: "SPHERE".into(), zebra_frequency: 10.0, hide_hair_cards: false };
        let ((c1, r1), (c2, r2)) = (render_curvature_zebra_sheet(&asset, &pos, &opts), render_curvature_zebra_sheet(&asset, &pos, &opts));
        assert_eq!(c1.rgba, c2.rgba); assert_eq!(r1, r2);
        assert!(r1.passed_fairness_gate && r1.flat_slab_facet_ratio < 0.01);
        let dec = specula_core::png::decode(&c1.to_png()).expect("PNG");
        assert_eq!((dec.width, dec.height), (384, 150));
    }

    #[test]
    fn flat_slab_and_pinched_pole_fail_fairness_gate() {
        let (mut slab, s) = (AssetIR::new("slab"), 5u32);
        for iy in 0..5 { for ix in 0..5 { slab.geometry.positions.push([ix as f32 * 0.03, iy as f32 * 0.03, 0.0]); } }
        for iy in 0..4u32 { for ix in 0..4u32 { let v = iy * s + ix; slab.geometry.indices.extend_from_slice(&[v, v + 1, v + s + 1, v, v + s + 1, v + s]); } }
        let srep = audit_curvature_fairness(&slab, &slab.geometry.positions);
        assert!(!srep.passed_fairness_gate && srep.flat_slab_facet_ratio > 0.95);

        let mut spike = AssetIR::new("pinched_pole");
        let mut pos = vec![[0.0, 0.0, 0.0025]];
        for i in 0..7 { let (sn, cn) = dmath::sin_cos((i as f32 / 7.0) * 2.0 * core::f32::consts::PI); pos.push([0.0020 * cn, 0.0020 * sn, 0.0]); }
        spike.geometry.positions = pos.clone();
        spike.geometry.indices = (0..7u32).flat_map(|i| [0, 1 + i, 1 + (i + 1) % 7]).collect();
        let prep = audit_curvature_fairness(&spike, &pos);
        assert!(!prep.passed_fairness_gate && prep.pole_curvature_spike_p99 > 250.0);

        // Same pinched micro-pole inside an excluded anatomical micro-tip (`hand.nails`) is
        // ignored by the exterior skin pole gate, while exterior skin still enforces <= 250 m^-1.
        spike.provenance = Some(specula_asset_ir::ProvenanceTableIR {
            entries: vec![specula_asset_ir::ProvenanceEntry {
                handle: HandleKind::DrivenBy("loop::hand.nails".into()),
                triangle_ranges: vec![(0, 7)], vertex_ranges: vec![], triangle_count: 7, vertex_count: 0,
            }],
        });
        let nail_rep = audit_curvature_fairness(&spike, &pos);
        assert_eq!(nail_rep.pole_vertex_count, 0);
        assert_eq!(nail_rep.pole_curvature_spike_p99, 0.0);
    }
}
