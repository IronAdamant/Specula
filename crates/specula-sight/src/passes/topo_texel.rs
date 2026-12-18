//! Pass 6 — Topology & Texel-Density Heatmap (`topo_texel`).
//!
//! Renders a split viewport:
//! - Left: triangle density hotspot heatmap (tiny/dense triangles glow hot red).
//! - Right: UV texel density heatmap (blue = under-dense, green = target, red = over-dense `px/m`).
//!
//! Computes `vertex_budget_pct`, rasterized `[0,1]^2` `uv_utilization_pct`,
//! `texel_density_min_max_px_per_m`, and `sub_mm_degenerate_tri_count`.

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::asset_bounds;
use crate::raster::{heatmap_bgr, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [18, 20, 26, 255];
const NO_UV_GRAY: Rgba8 = [110, 114, 124, 255];
const LIGHT_DIR: [f32; 3] = [0.42, 0.78, 0.46];
const DEFAULT_VERTEX_BUDGET: usize = 65_535;
const DEFAULT_TEX_RES: f32 = 1024.0;
const SUB_MM_AREA_M2: f32 = 1e-6;
const SUB_MM_EDGE_M: f32 = 1e-3;
const UV_GRID: usize = 128;

/// Renders Pass 6 (Topology & Texel-Density split pass) at `size × (size/2)`.
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let width = size.clamp(128, 2048);
    let half_w = width / 2;
    let height = half_w.max(64);
    let geom = &asset.geometry;
    let pos = &geom.positions;
    let uvs = geom.uv_channels.first();
    let tex_res = asset
        .textures
        .first()
        .map(|t| t.width.max(t.height).max(64) as f32)
        .unwrap_or(DEFAULT_TEX_RES);

    let tris: &[[u32; 3]] = geom.indices.as_chunks::<3>().0;
    let mut areas_3d = Vec::with_capacity(tris.len());
    let mut densities_px_m: Vec<Option<f32>> = Vec::with_capacity(tris.len());
    let mut sub_mm_degenerate_tri_count = 0usize;

    let mut uv_grid = vec![false; UV_GRID * UV_GRID];
    let mut min_td = f32::INFINITY;
    let mut max_td = 0.0f32;
    let mut sum_td = 0.0f64;
    let mut td_count = 0usize;

    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() {
            areas_3d.push(0.0);
            densities_px_m.push(None);
            continue;
        }
        let (pa, pb, pc) = (pos[a], pos[b], pos[c]);
        let area = 0.5 * math3::length(math3::tri_normal(pa, pb, pc));
        let e0 = math3::length(math3::sub(pb, pa));
        let e1 = math3::length(math3::sub(pc, pb));
        let e2 = math3::length(math3::sub(pa, pc));
        let max_edge = e0.max(e1).max(e2);
        if area < SUB_MM_AREA_M2 || max_edge < SUB_MM_EDGE_M || !area.is_finite() {
            sub_mm_degenerate_tri_count += 1;
        }
        areas_3d.push(area);

        if let Some(ch) = uvs {
            if a < ch.len() && b < ch.len() && c < ch.len() {
                let (ua, ub, uc) = (ch[a], ch[b], ch[c]);
                rasterize_uv_tri(&mut uv_grid, ua, ub, uc);
                let uv_area = 0.5
                    * ((ub[0] - ua[0]) * (uc[1] - ua[1]) - (ub[1] - ua[1]) * (uc[0] - ua[0])).abs();
                if area > 1e-12 && uv_area.is_finite() {
                    let td = tex_res * (uv_area / area).sqrt();
                    if td.is_finite() {
                        if td < min_td {
                            min_td = td;
                        }
                        if td > max_td {
                            max_td = td;
                        }
                        sum_td += f64::from(td);
                        td_count += 1;
                        densities_px_m.push(Some(td));
                        continue;
                    }
                }
            }
        }
        densities_px_m.push(None);
    }

    if !min_td.is_finite() {
        min_td = 0.0;
    }
    let mean_td = if td_count > 0 { (sum_td / td_count as f64) as f32 } else { 0.0 };

    // Reference triangle area (median of non-zero areas) for log-scale density hotspots.
    let mut nonzero_areas: Vec<f32> =
        areas_3d.iter().copied().filter(|&a| a > 1e-12 && a.is_finite()).collect();
    nonzero_areas.sort_by(f32::total_cmp);
    let median_area = nonzero_areas.get(nonzero_areas.len() / 2).copied().unwrap_or(1e-3);

    let covered_uv_cells = uv_grid.iter().filter(|&&b| b).count();
    let uv_utilization_pct = (covered_uv_cells as f64 * 100.0) / (UV_GRID * UV_GRID) as f64;
    let vertex_budget_pct = (geom.vertex_count() as f64 * 100.0) / DEFAULT_VERTEX_BUDGET as f64;

    let (_, _, center, radius) = asset_bounds(asset);
    let cam = Camera::from_orbit(center, radius, 35.0, 20.0, 42.0);
    let mut left = Canvas::new(half_w, height, BG);
    let mut right = Canvas::new(width - half_w, height, BG);
    let target_td = mean_td.max(1.0);

    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() {
            continue;
        }
        let pts = [pos[a], pos[b], pos[c]];

        // Left: topology density hotspot (higher ratio median/area => hotter red).
        let area = areas_3d[ti].max(1e-12);
        let rel = (median_area / area).clamp(0.1, 100.0);
        let topo_t = ((dmath::ln(rel) + 2.3) / 6.9).clamp(0.0, 1.0);
        let topo_col = if area < SUB_MM_AREA_M2 { [255, 30, 30, 255] } else { heatmap_bgr(topo_t) };
        left.draw_triangle_lit(&cam, pts, topo_col, LIGHT_DIR);

        // Right: texel density (blue = under-dense, green = nominal, red = over-dense).
        let td_col = match densities_px_m[ti] {
            Some(td) => {
                let ratio = td / target_td;
                if ratio < 0.5 {
                    [50, 110, 245, 255]
                } else if ratio <= 1.5 {
                    [65, 215, 105, 255]
                } else {
                    [245, 55, 45, 255]
                }
            }
            None => NO_UV_GRAY,
        };
        right.draw_triangle_lit(&cam, pts, td_col, LIGHT_DIR);
    }

    left.draw_label_badge(6, 6, "TOPO DENSITY", [240, 244, 250, 255], [12, 14, 18, 220]);
    right.draw_label_badge(6, 6, "TEXEL PX/M", [240, 244, 250, 255], [12, 14, 18, 220]);

    let mut canvas = Canvas::new(width, height, BG);
    canvas.blit(0, 0, &left);
    canvas.blit(half_w, 0, &right);
    canvas.draw_line_2d(half_w as i32, 0, half_w as i32, height as i32 - 1, [85, 92, 110, 255]);

    let metrics = Json::obj([
        ("pass", Json::from("topo_texel")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("vertex_count", Json::from(geom.vertex_count())),
        ("triangle_count", Json::from(geom.triangle_count())),
        ("vertex_budget_cap", Json::from(DEFAULT_VERTEX_BUDGET)),
        ("vertex_budget_pct", Json::from(vertex_budget_pct)),
        ("uv_utilization_pct", Json::from(uv_utilization_pct)),
        ("reference_texture_px", Json::from(tex_res)),
        (
            "texel_density_min_max_px_per_m",
            Json::arr([Json::from(min_td), Json::from(max_td)]),
        ),
        ("texel_density_mean_px_per_m", Json::from(mean_td)),
        ("sub_mm_degenerate_tri_count", Json::from(sub_mm_degenerate_tri_count)),
    ]);

    SightPassOutput::from_canvas("topo_texel", &canvas, metrics)
}

fn rasterize_uv_tri(grid: &mut [bool], a: [f32; 2], b: [f32; 2], c: [f32; 2]) {
    let g = UV_GRID as f32;
    let (ax, ay) = (a[0] * g, a[1] * g);
    let (bx, by) = (b[0] * g, b[1] * g);
    let (cx, cy) = (c[0] * g, c[1] * g);
    let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    if area.abs() < 1e-8 || !area.is_finite() {
        return;
    }
    let min_x = dmath::floor(ax.min(bx).min(cx)).max(0.0) as i32;
    let max_x = dmath::ceil(ax.max(bx).max(cx)).min((UV_GRID - 1) as f32) as i32;
    let min_y = dmath::floor(ay.min(by).min(cy)).max(0.0) as i32;
    let max_y = dmath::ceil(ay.max(by).max(cy)).min((UV_GRID - 1) as f32) as i32;
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let e0 = ((bx - ax) * (fy - ay) - (by - ay) * (fx - ax)) * sign;
            let e1 = ((cx - bx) * (fy - by) - (cy - by) * (fx - bx)) * sign;
            let e2 = ((ax - cx) * (fy - cy) - (ay - cy) * (fx - cx)) * sign;
            if e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0 {
                grid[py as usize * UV_GRID + px as usize] = true;
            }
        }
    }
}
