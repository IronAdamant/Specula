//! Index-Invariant LOD Chain Surface, Silhouette & Normal Drift Pass (`lod_diff`).
//!
//! Compares `LOD0` against one or more `LODk` meshes using index-invariant closest-surface
//! deltas (`retopo_diff`), 4-view orthographic silhouette IoU (`silhouette_diff`), and centroid
//! closest-surface normal angular drift, rendering a deterministic 2×2 comparison [`Canvas`] and
//! structured [`LodDiffReport`] JSON (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, GeometryIR, SubmeshIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::{bounds_of_positions, point_triangle_distance_sq};
use crate::passes::{retopo_diff, silhouette_diff};
use crate::raster::{compose_2x2, heatmap_bgr, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [16, 18, 24, 255];
const BAR_BG: Rgba8 = [12, 14, 20, 255];
const DIVIDER: Rgba8 = [72, 82, 102, 255];

/// Per-LOD comparison metrics against `LOD0`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LodLevelReport {
    pub label: String,
    pub vert_count: usize,
    pub tri_count: usize,
    pub tri_ratio_vs_lod0: f32,
    pub rms_surface_delta_mm: f32,
    pub p95_surface_delta_mm: f32,
    pub hausdorff_max_mm: f32,
    pub silhouette_iou_pct: f32,
    pub max_contour_drift_mm: f32,
    pub rms_normal_drift_deg: f32,
    pub p95_normal_drift_deg: f32,
    pub passed: bool,
    pub failure_reasons: Vec<String>,
}

impl LodLevelReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("label", Json::from(self.label.as_str())),
            ("vert_count", Json::from(self.vert_count)),
            ("tri_count", Json::from(self.tri_count)),
            ("tri_ratio_vs_lod0", Json::from(rn(self.tri_ratio_vs_lod0, 1000.0))),
            ("rms_surface_delta_mm", Json::from(rn(self.rms_surface_delta_mm, 1000.0))),
            ("p95_surface_delta_mm", Json::from(rn(self.p95_surface_delta_mm, 1000.0))),
            ("hausdorff_max_mm", Json::from(rn(self.hausdorff_max_mm, 1000.0))),
            ("silhouette_iou_pct", Json::from(rn(self.silhouette_iou_pct, 100.0))),
            ("max_contour_drift_mm", Json::from(rn(self.max_contour_drift_mm, 100.0))),
            ("rms_normal_drift_deg", Json::from(rn(self.rms_normal_drift_deg, 100.0))),
            ("p95_normal_drift_deg", Json::from(rn(self.p95_normal_drift_deg, 100.0))),
            ("passed", Json::from(self.passed)),
            ("failure_reasons", Json::arr(self.failure_reasons.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Aggregated LOD-chain surface, silhouette, and normal-drift audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LodDiffReport {
    pub base_label: String,
    pub base_vert_count: usize,
    pub base_tri_count: usize,
    pub levels: Vec<LodLevelReport>,
    pub worst_rms_surface_delta_mm: f32,
    pub worst_silhouette_iou_pct: f32,
    pub worst_p95_normal_drift_deg: f32,
    pub passed: bool,
}

impl LodDiffReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("pass", Json::from("lod_diff")),
            ("base_label", Json::from(self.base_label.as_str())),
            ("base_vert_count", Json::from(self.base_vert_count)),
            ("base_tri_count", Json::from(self.base_tri_count)),
            ("levels", Json::arr(self.levels.iter().map(LodLevelReport::to_json))),
            ("worst_rms_surface_delta_mm", Json::from(rn(self.worst_rms_surface_delta_mm, 1000.0))),
            ("worst_silhouette_iou_pct", Json::from(rn(self.worst_silhouette_iou_pct, 100.0))),
            ("worst_p95_normal_drift_deg", Json::from(rn(self.worst_p95_normal_drift_deg, 100.0))),
            ("passed", Json::from(self.passed)),
        ])
    }
}

/// Audits an ordered LOD chain (`lods[0]` is `LOD0`; subsequent entries are `LOD1..LODn`),
/// returning a deterministic 2×2 comparison [`Canvas`] and structured [`LodDiffReport`].
pub fn audit_lod_chain(lods: &[(&str, &AssetIR)], size: u32) -> (Canvas, LodDiffReport) {
    let sheet_size = size.clamp(128, 2048);
    let tile_size = (sheet_size / 2).max(64);
    if lods.is_empty() {
        return (Canvas::new(sheet_size, sheet_size, BG), LodDiffReport::default());
    }
    let (base_label, base) = lods[0];
    let base_tris = base.geometry.indices.len() / 3;
    let targets: Vec<(&str, &AssetIR)> = if lods.len() > 1 { lods[1..].to_vec() } else { vec![("SELF_BASELINE", base)] };

    let (mut levels, mut worst_rms, mut worst_iou, mut worst_nrm) = (Vec::with_capacity(targets.len()), 0.0f32, 100.0f32, 0.0f32);
    let (mut focus_idx, mut focus_score) = (0usize, -1.0f32);
    for (idx, &(lbl, lod)) in targets.iter().enumerate() {
        let retopo = retopo_diff::diff_retopo_surface(base, &base.geometry.positions, lod, &lod.geometry.positions);
        let sil = silhouette_diff::run(base, lod, tile_size.max(128));
        let iou = sil.metrics.get("iou_overlap_pct").and_then(Json::as_f64).unwrap_or(100.0) as f32;
        let drift_mm = sil.metrics.get("max_contour_drift_mm").and_then(Json::as_f64).unwrap_or(0.0) as f32;
        let (rms_nrm, p95_nrm) = compute_normal_drift_deg(base, lod);

        let mut reasons = Vec::new();
        if iou < 90.0 { reasons.push(format!("silhouette_iou_low({iou:.1}%<90.0%)")); }
        if retopo.rms_surface_delta_mm > 8.0 { reasons.push(format!("surface_rms_high({:.2}>8.0mm)", retopo.rms_surface_delta_mm)); }
        if retopo.hausdorff_max_mm > 25.0 { reasons.push(format!("hausdorff_high({:.2}>25.0mm)", retopo.hausdorff_max_mm)); }
        if p95_nrm > 20.0 { reasons.push(format!("normal_drift_high({p95_nrm:.1}>20.0deg)")); }

        let score = retopo.rms_surface_delta_mm + (100.0 - iou) + p95_nrm;
        if score >= focus_score { focus_score = score; focus_idx = idx; }
        worst_rms = worst_rms.max(retopo.rms_surface_delta_mm);
        worst_iou = worst_iou.min(iou);
        worst_nrm = worst_nrm.max(p95_nrm);

        let lod_tris = lod.geometry.indices.len() / 3;
        levels.push(LodLevelReport {
            label: lbl.to_owned(),
            vert_count: lod.geometry.positions.len(),
            tri_count: lod_tris,
            tri_ratio_vs_lod0: if base_tris > 0 { lod_tris as f32 / base_tris as f32 } else { 1.0 },
            rms_surface_delta_mm: retopo.rms_surface_delta_mm,
            p95_surface_delta_mm: retopo.p95_surface_delta_mm,
            hausdorff_max_mm: retopo.hausdorff_max_mm,
            silhouette_iou_pct: iou,
            max_contour_drift_mm: drift_mm,
            rms_normal_drift_deg: rms_nrm,
            p95_normal_drift_deg: p95_nrm,
            passed: reasons.is_empty(),
            failure_reasons: reasons,
        });
    }

    let report = LodDiffReport {
        base_label: base_label.to_owned(),
        base_vert_count: base.geometry.positions.len(),
        base_tri_count: base_tris,
        passed: levels.iter().all(|l| l.passed),
        levels,
        worst_rms_surface_delta_mm: worst_rms,
        worst_silhouette_iou_pct: worst_iou,
        worst_p95_normal_drift_deg: worst_nrm,
    };
    let (focus_label, focus_lod) = targets[focus_idx];
    (render_lod_sheet(base, base_label, focus_lod, focus_label, &report, tile_size), report)
}

/// Runs `lod_diff`: compares `base` vs `target` when provided, otherwise detects `lod0`/`lod1`/...
/// submesh groups on `base` (falling back cleanly to a self-baseline audit).
pub fn run(base: &AssetIR, target: Option<&AssetIR>, size: u32) -> SightPassOutput {
    if let Some(lod) = target {
        let (canvas, report) = audit_lod_chain(&[("LOD0", base), ("LOD1", lod)], size);
        return SightPassOutput::from_canvas("lod_diff", &canvas, report.to_json());
    }
    let extracted = extract_submesh_lod_groups(base);
    if extracted.len() >= 2 {
        let refs: Vec<(&str, &AssetIR)> = extracted.iter().map(|(k, a)| (k.as_str(), a)).collect();
        let (canvas, report) = audit_lod_chain(&refs, size);
        return SightPassOutput::from_canvas("lod_diff", &canvas, report.to_json());
    }
    let (canvas, report) = audit_lod_chain(&[("LOD0", base)], size);
    SightPassOutput::from_canvas("lod_diff", &canvas, report.to_json())
}

fn extract_submesh_lod_groups(asset: &AssetIR) -> Vec<(String, AssetIR)> {
    let mut by_lod: BTreeMap<u32, Vec<&SubmeshIR>> = BTreeMap::new();
    for sm in &asset.geometry.submeshes {
        let low = sm.name.to_ascii_lowercase();
        if let Some(idx) = low.find("lod") {
            let digits: String = low[idx + 3..].chars().take_while(char::is_ascii_digit).collect();
            if let Ok(lvl) = digits.parse::<u32>() {
                by_lod.entry(lvl).or_default().push(sm);
            }
        }
    }
    if by_lod.len() < 2 { return Vec::new(); }
    by_lod
        .into_iter()
        .map(|(lvl, sms)| {
            let mut g = GeometryIR {
                positions: asset.geometry.positions.clone(),
                normals: asset.geometry.normals.clone(),
                ..GeometryIR::default()
            };
            for sm in sms {
                let s = sm.first_index as usize;
                let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
                if s < e {
                    let first = g.indices.len() as u32;
                    g.indices.extend_from_slice(&asset.geometry.indices[s..e]);
                    g.submeshes.push(SubmeshIR {
                        name: sm.name.clone(),
                        material_index: sm.material_index,
                        first_index: first,
                        index_count: (e - s) as u32,
                        zone_bit: sm.zone_bit,
                    });
                }
            }
            let mut a = AssetIR::new(format!("{}_lod{lvl}", asset.id));
            a.geometry = g;
            a.materials = asset.materials.clone();
            (format!("LOD{lvl}"), a)
        })
        .collect()
}

struct TriSpatialGrid {
    origin: [f32; 3],
    cell: f32,
    cells: BTreeMap<[i32; 3], Vec<usize>>,
    overflow: Vec<usize>,
    tri_nrms: Vec<[f32; 3]>,
}

impl TriSpatialGrid {
    fn build(pos: &[[f32; 3]], tris: &[[u32; 3]]) -> Self {
        let (lo, hi, _, _) = bounds_of_positions(pos);
        let ext = math3::sub(hi, lo);
        let cell = (ext[0].max(ext[1]).max(ext[2]) / 16.0).max(1e-3);
        let inv_c = 1.0 / cell;
        let to_c = |p: [f32; 3]| -> [i32; 3] {
            [
                dmath::floor((p[0] - lo[0]) * inv_c) as i32,
                dmath::floor((p[1] - lo[1]) * inv_c) as i32,
                dmath::floor((p[2] - lo[2]) * inv_c) as i32,
            ]
        };
        let mut cells: BTreeMap<[i32; 3], Vec<usize>> = BTreeMap::new();
        let mut overflow = Vec::new();
        let mut tri_nrms = vec![[0.0f32; 3]; tris.len()];
        for (ti, &t) in tris.iter().enumerate() {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
            tri_nrms[ti] = math3::normalize(math3::tri_normal(pos[a], pos[b], pos[c]));
            let tlo = math3::vmin(math3::vmin(pos[a], pos[b]), pos[c]);
            let thi = math3::vmax(math3::vmax(pos[a], pos[b]), pos[c]);
            let (c0, c1) = (to_c(tlo), to_c(thi));
            if c1[0] - c0[0] > 6 || c1[1] - c0[1] > 6 || c1[2] - c0[2] > 6 {
                overflow.push(ti);
                continue;
            }
            for x in c0[0]..=c1[0] {
                for y in c0[1]..=c1[1] {
                    for z in c0[2]..=c1[2] {
                        cells.entry([x, y, z]).or_default().push(ti);
                    }
                }
            }
        }
        Self { origin: lo, cell, cells, overflow, tri_nrms }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_tri(&self, ti: usize, p: [f32; 3], pos: &[[f32; 3]], tris: &[[u32; 3]], nl: Option<[f32; 3]>, best_d2: &mut f32, best_dot: &mut f32) {
        let bt = tris[ti];
        let (ba, bb, bc) = (bt[0] as usize, bt[1] as usize, bt[2] as usize);
        if ba >= pos.len() || bb >= pos.len() || bc >= pos.len() { return; }
        let d2 = point_triangle_distance_sq(p, pos[ba], pos[bb], pos[bc]);
        if let Some(n_q) = nl {
            let nb = self.tri_nrms[ti];
            if math3::dot(nb, nb) <= 0.5 { return; }
            if d2 < *best_d2 - 1e-10 {
                *best_d2 = d2;
                *best_dot = math3::dot(n_q, nb);
            } else if (d2 - *best_d2).abs() <= 1e-10 {
                *best_dot = best_dot.max(math3::dot(n_q, nb));
            }
        } else if d2 < *best_d2 {
            *best_d2 = d2;
        }
    }

    fn nearest(&self, p: [f32; 3], pos: &[[f32; 3]], tris: &[[u32; 3]], nl: Option<[f32; 3]>) -> (f32, f32) {
        let inv_c = 1.0 / self.cell;
        let cc = [
            dmath::floor((p[0] - self.origin[0]) * inv_c) as i32,
            dmath::floor((p[1] - self.origin[1]) * inv_c) as i32,
            dmath::floor((p[2] - self.origin[2]) * inv_c) as i32,
        ];
        let (mut best_d2, mut best_dot) = (f32::INFINITY, -2.0f32);
        for &ti in &self.overflow {
            self.eval_tri(ti, p, pos, tris, nl, &mut best_d2, &mut best_dot);
        }
        for r in 0..=16i32 {
            let min_shell = ((r - 1).max(0) as f32) * self.cell;
            if r > 0 && best_d2 <= min_shell * min_shell { break; }
            for x in (cc[0] - r)..=(cc[0] + r) {
                for y in (cc[1] - r)..=(cc[1] + r) {
                    for z in (cc[2] - r)..=(cc[2] + r) {
                        if r > 0 && (x - cc[0]).abs() < r && (y - cc[1]).abs() < r && (z - cc[2]).abs() < r { continue; }
                        if let Some(bucket) = self.cells.get(&[x, y, z]) {
                            for &ti in bucket { self.eval_tri(ti, p, pos, tris, nl, &mut best_d2, &mut best_dot); }
                        }
                    }
                }
            }
        }
        if !best_d2.is_finite() {
            for ti in 0..tris.len() { self.eval_tri(ti, p, pos, tris, nl, &mut best_d2, &mut best_dot); }
        }
        (best_d2, best_dot)
    }
}

/// Evaluates index-invariant closest-surface normal drift at LOD triangle centroids using a
/// spatial grid over ALL base triangles (zero coarse striding).
fn compute_normal_drift_deg(base: &AssetIR, lod: &AssetIR) -> (f32, f32) {
    let (bp, lp) = (&base.geometry.positions, &lod.geometry.positions);
    let (btris, ltris) = (base.geometry.indices.as_chunks::<3>().0, lod.geometry.indices.as_chunks::<3>().0);
    if bp.is_empty() || lp.is_empty() || btris.is_empty() || ltris.is_empty() {
        return (0.0, 0.0);
    }
    let grid = TriSpatialGrid::build(bp, btris);
    let stride_l = (ltris.len() / 2048).max(1);
    let mut degs = Vec::with_capacity(ltris.len() / stride_l + 1);
    let mut sum_sq = 0.0f64;

    for &lt in ltris.iter().step_by(stride_l) {
        let (la, lb, lc) = (lt[0] as usize, lt[1] as usize, lt[2] as usize);
        if la >= lp.len() || lb >= lp.len() || lc >= lp.len() { continue; }
        let nl = math3::normalize(math3::tri_normal(lp[la], lp[lb], lp[lc]));
        if math3::dot(nl, nl) < 0.5 { continue; }
        let cen = math3::scale(math3::add(math3::add(lp[la], lp[lb]), lp[lc]), 1.0 / 3.0);
        let (best_d2, best_dot) = grid.nearest(cen, bp, btris, Some(nl));
        if best_d2.is_finite() && best_dot >= -1.5 {
            let deg = dmath::acos(best_dot.clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
            degs.push(deg);
            sum_sq += (deg as f64) * (deg as f64);
        }
    }
    if degs.is_empty() { return (0.0, 0.0); }
    degs.sort_by(f32::total_cmp);
    let rms = (sum_sq / degs.len() as f64).sqrt() as f32;
    let idx95 = dmath::round((degs.len() - 1) as f32 * 0.95) as usize;
    (rms, degs[idx95.min(degs.len() - 1)])
}

fn render_lod_sheet(
    base: &AssetIR,
    base_label: &str,
    lod: &AssetIR,
    lod_label: &str,
    report: &LodDiffReport,
    tile_size: u32,
) -> Canvas {
    let mut combined = Vec::with_capacity(base.geometry.positions.len() + lod.geometry.positions.len());
    combined.extend_from_slice(&base.geometry.positions);
    combined.extend_from_slice(&lod.geometry.positions);
    let (_, _, center, radius) = bounds_of_positions(&combined);
    let cam = Camera::from_orbit(center, radius, 30.0, 16.0, 35.0);
    let light = math3::normalize([0.38, 0.72, 0.58]);

    let t0 = render_clay_tile(base, &cam, tile_size, [194, 190, 184, 255], light, &format!("{base_label} ({}T)", report.base_tri_count));
    let t1 = render_clay_tile(lod, &cam, tile_size, [168, 196, 214, 255], light, &format!("{lod_label} ({}T)", lod.geometry.indices.len() / 3));
    let t2 = render_delta_tile(base, lod, &cam, tile_size, light);
    let t3 = render_summary_tile(report, tile_size);

    let grid = compose_2x2([&t0, &t1, &t2, &t3], DIVIDER);
    let header_h = 22u32;
    let mut out = Canvas::new(grid.width, grid.height.saturating_add(header_h), BAR_BG);
    out.blit(0, header_h, &grid);
    out.draw_line_2d(0, header_h as i32 - 1, out.width as i32 - 1, header_h as i32 - 1, DIVIDER);
    let st = if report.passed { "PASS" } else { "FAIL" };
    let st_col = if report.passed { [92, 232, 130, 255] } else { [255, 86, 98, 255] };
    out.draw_text(8, 7, "LOD CHAIN DIFF", [240, 245, 252, 255], 1);
    let stats = format!(
        "{st} IOU:{:.1}% RMS:{:.2}mm NRM:{:.1}d",
        report.worst_silhouette_iou_pct, report.worst_rms_surface_delta_mm, report.worst_p95_normal_drift_deg
    );
    out.draw_text((out.width as i32 - (stats.chars().count() as i32) * 6 - 8).max(8), 7, &stats, st_col, 1);
    out
}

fn render_clay_tile(asset: &AssetIR, cam: &Camera, size: u32, col: Rgba8, light: [f32; 3], badge: &str) -> Canvas {
    let mut c = Canvas::new(size, size, BG);
    let pos = &asset.geometry.positions;
    for t in asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && d < pos.len() {
            c.draw_triangle_lit(cam, [pos[a], pos[b], pos[d]], col, light);
        }
    }
    c.draw_label_badge(4, 4, badge, [240, 245, 252, 255], [10, 12, 18, 215]);
    c
}

fn render_delta_tile(base: &AssetIR, lod: &AssetIR, cam: &Camera, size: u32, light: [f32; 3]) -> Canvas {
    let mut c = Canvas::new(size, size, BG);
    let (bp, lp) = (&base.geometry.positions, &lod.geometry.positions);
    let btris = base.geometry.indices.as_chunks::<3>().0;
    let grid = TriSpatialGrid::build(bp, btris);
    let mut vcols = vec![heatmap_bgr(0.0); lp.len()];
    for (vi, &p) in lp.iter().enumerate() {
        let (best_d2, _) = grid.nearest(p, bp, btris, None);
        let mm = if best_d2.is_finite() { best_d2.sqrt() * 1000.0 } else { 0.0 };
        vcols[vi] = heatmap_bgr((mm / 12.0).clamp(0.0, 1.0));
    }
    for t in lod.geometry.indices.as_chunks::<3>().0 {
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < lp.len() && b < lp.len() && d < lp.len() {
            c.draw_triangle_heatmap_lit(cam, [lp[a], lp[b], lp[d]], [vcols[a], vcols[b], vcols[d]], light);
        }
    }
    c.draw_label_badge(4, 4, "SURFACE DELTA (0-12MM)", [240, 245, 252, 255], [10, 12, 18, 215]);
    c
}

fn render_summary_tile(report: &LodDiffReport, size: u32) -> Canvas {
    let mut c = Canvas::new(size, size, BG);
    c.draw_label_badge(4, 4, "LOD METRICS", [240, 245, 252, 255], [10, 12, 18, 215]);
    let mut y = 22i32;
    for lvl in &report.levels {
        if y + 12 >= size as i32 { break; }
        let tag = if lvl.passed { "OK" } else { "NG" };
        let col = if lvl.passed { [110, 232, 145, 255] } else { [255, 100, 108, 255] };
        let line = format!("{} {} I:{:.0}% R:{:.1}", lvl.label, tag, lvl.silhouette_iou_pct, lvl.rms_surface_delta_mm);
        c.draw_text(6, y, &line, col, 1);
        y += 12;
    }
    c
}

#[inline]
fn rn(v: f32, scale: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * scale) / scale) as f64 }
}

#[cfg(test)]
#[path = "lod_diff_tests.rs"]
mod tests;
