//! Pass 3 — Target-vs-Generated Silhouette Diff (`silhouette_diff`).
//!
//! Renders a 2×2 orthographic grid (Front, Side, Back, Top) overlaying the green target contour
//! against the magenta generated contour with a quadrant grid (`NW`, `NE`, `SW`, `SE`) and
//! deterministic IoU overlap + max contour drift in millimetres per quadrant.

use specula_asset_ir::AssetIR;
use specula_core::Json;
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::raster::{compose_2x2, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [16, 18, 24, 255];
const BOTH_FILL: Rgba8 = [68, 80, 92, 255];
const TARGET_FILL: Rgba8 = [34, 155, 62, 255];
const GEN_FILL: Rgba8 = [175, 40, 165, 255];
const TARGET_EDGE: Rgba8 = [60, 255, 110, 255];
const GEN_EDGE: Rgba8 = [255, 70, 245, 255];
const GRID_LINE: Rgba8 = [95, 105, 125, 180];

const VIEWS: [(&str, f32, f32); 4] = [
    ("FRONT", 0.0, 0.0),
    ("SIDE", 90.0, 0.0),
    ("BACK", 180.0, 0.0),
    ("TOP", 0.0, 89.9),
];

/// Renders Pass 3 comparing `target` vs `generated` across Front/Side/Back/Top at `size × size`.
pub fn run(target: &AssetIR, generated: &AssetIR, size: u32) -> SightPassOutput {
    let sheet_size = size.clamp(128, 2048);
    let tile_size = (sheet_size / 2).max(64);

    // Shared world bounds so target and generated occupy identical orthographic scale.
    let mut combined = Vec::with_capacity(
        target.geometry.positions.len() + generated.geometry.positions.len(),
    );
    combined.extend_from_slice(&target.geometry.positions);
    combined.extend_from_slice(&generated.geometry.positions);
    let (bmin, bmax, center, radius) = bounds_of_positions(&combined);
    let max_ext = (bmax[0] - bmin[0]).max(bmax[1] - bmin[1]).max(bmax[2] - bmin[2]).max(1e-3);
    let half_height = max_ext * 0.65;
    let dist = (radius * 4.0).max(2.0);
    let meters_per_px = (half_height * 2.0) / tile_size as f32;

    let mut tiles = Vec::with_capacity(4);
    let mut view_reports = Vec::with_capacity(4);
    let mut total_inter = 0u64;
    let mut total_union = 0u64;
    let mut overall_quad_max = [0.0f32; 4]; // NW, NE, SW, SE

    for &(label, az, el) in &VIEWS {
        let cam = Camera::from_orbit_ortho(center, half_height, dist, az, el);
        let t_mask = rasterize_mask(target, &cam, tile_size);
        let g_mask = rasterize_mask(generated, &cam, tile_size);

        let t_contour = extract_contour(&t_mask, tile_size);
        let g_contour = extract_contour(&g_mask, tile_size);

        let mut tile = Canvas::new(tile_size, tile_size, BG);
        let mut inter = 0u64;
        let mut union = 0u64;
        let w = tile_size as usize;

        for y in 0..w {
            for x in 0..w {
                let idx = y * w + x;
                let tc = t_mask[idx];
                let gc = g_mask[idx];
                if tc && gc {
                    inter += 1;
                    union += 1;
                    tile.put_pixel(x as i32, y as i32, BOTH_FILL);
                } else if tc {
                    union += 1;
                    tile.put_pixel(x as i32, y as i32, TARGET_FILL);
                } else if gc {
                    union += 1;
                    tile.put_pixel(x as i32, y as i32, GEN_FILL);
                }
            }
        }
        // Highlight crisp contours on top of filled regions.
        for &(x, y) in &t_contour {
            tile.put_pixel(x, y, TARGET_EDGE);
        }
        for &(x, y) in &g_contour {
            tile.put_pixel(x, y, GEN_EDGE);
        }

        // Compute per-quadrant max symmetric Hausdorff contour drift in mm.
        let quad_mm = quadrant_contour_drift_mm(&t_contour, &g_contour, tile_size, meters_per_px);
        let mut view_max_mm = 0.0f32;
        for q in 0..4 {
            if quad_mm[q] > view_max_mm {
                view_max_mm = quad_mm[q];
            }
            if quad_mm[q] > overall_quad_max[q] {
                overall_quad_max[q] = quad_mm[q];
            }
        }

        // Draw quadrant gridlines & labels.
        let mid = (tile_size / 2) as i32;
        tile.draw_line_2d(mid, 0, mid, tile_size as i32 - 1, GRID_LINE);
        tile.draw_line_2d(0, mid, tile_size as i32 - 1, mid, GRID_LINE);
        tile.draw_label_badge(4, 4, label, [240, 245, 255, 255], [10, 12, 16, 215]);
        tile.draw_text(mid + 4, 4, "NE", [170, 180, 200, 220], 1);
        tile.draw_text(4, mid + 4, "SW", [170, 180, 200, 220], 1);
        tile.draw_text(mid + 4, mid + 4, "SE", [170, 180, 200, 220], 1);

        let iou_pct = if union > 0 { (inter as f64 * 100.0) / union as f64 } else { 100.0 };
        total_inter += inter;
        total_union += union;

        view_reports.push(Json::obj([
            ("view", Json::from(label)),
            ("iou_overlap_pct", Json::from(iou_pct)),
            ("max_contour_drift_mm", Json::from(view_max_mm)),
            (
                "quadrants_mm",
                Json::obj([
                    ("NW", Json::from(quad_mm[0])),
                    ("NE", Json::from(quad_mm[1])),
                    ("SW", Json::from(quad_mm[2])),
                    ("SE", Json::from(quad_mm[3])),
                ]),
            ),
        ]));
        tiles.push(tile);
    }

    let sheet = compose_2x2([&tiles[0], &tiles[1], &tiles[2], &tiles[3]], [110, 120, 140, 255]);
    let overall_iou =
        if total_union > 0 { (total_inter as f64 * 100.0) / total_union as f64 } else { 100.0 };
    let overall_max_mm = overall_quad_max.iter().copied().fold(0.0f32, f32::max);

    let metrics = Json::obj([
        ("pass", Json::from("silhouette_diff")),
        ("target_asset_id", Json::from(target.id.as_str())),
        ("generated_asset_id", Json::from(generated.id.as_str())),
        ("iou_overlap_pct", Json::from(overall_iou)),
        ("max_contour_drift_mm", Json::from(overall_max_mm)),
        (
            "quadrant_max_drift_mm",
            Json::obj([
                ("NW", Json::from(overall_quad_max[0])),
                ("NE", Json::from(overall_quad_max[1])),
                ("SW", Json::from(overall_quad_max[2])),
                ("SE", Json::from(overall_quad_max[3])),
            ]),
        ),
        ("views", Json::Arr(view_reports)),
    ]);

    SightPassOutput::from_canvas("silhouette_diff", &sheet, metrics)
}

fn rasterize_mask(asset: &AssetIR, cam: &Camera, size: u32) -> Vec<bool> {
    let mut c = Canvas::new(size, size, [0, 0, 0, 255]);
    let mut id_buf = vec![0u32; (size as usize) * (size as usize)];
    let pos = &asset.geometry.positions;
    for tri in asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, d) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < pos.len() && b < pos.len() && d < pos.len() {
            // Skip degenerate triangles.
            let n = math3::tri_normal(pos[a], pos[b], pos[d]);
            if math3::dot(n, n) > 1e-18 {
                c.draw_triangle_flat(cam, [pos[a], pos[b], pos[d]], [255, 255, 255, 255], Some((&mut id_buf, 1)));
            }
        }
    }
    id_buf.into_iter().map(|v| v != 0).collect()
}

fn extract_contour(mask: &[bool], size: u32) -> Vec<(i32, i32)> {
    let w = size as usize;
    let mut pts = Vec::new();
    for y in 0..w {
        for x in 0..w {
            if !mask[y * w + x] {
                continue;
            }
            let edge = x == 0
                || y == 0
                || x + 1 == w
                || y + 1 == w
                || !mask[y * w + (x - 1)]
                || !mask[y * w + (x + 1)]
                || !mask[(y - 1) * w + x]
                || !mask[(y + 1) * w + x];
            if edge {
                pts.push((x as i32, y as i32));
            }
        }
    }
    pts
}

fn quadrant_contour_drift_mm(
    a: &[(i32, i32)],
    b: &[(i32, i32)],
    size: u32,
    meters_per_px: f32,
) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    if a.is_empty() && b.is_empty() {
        return out;
    }
    let mid = (size / 2) as i32;
    let quad_of = |x: i32, y: i32| -> usize {
        match (x >= mid, y >= mid) {
            (false, false) => 0, // NW
            (true, false) => 1,  // NE
            (false, true) => 2,  // SW
            (true, true) => 3,   // SE
        }
    };
    let max_fallback_mm = (size as f32) * meters_per_px * 1000.0;
    for (src, dst) in [(a, b), (b, a)] {
        for &(sx, sy) in src {
            let q = quad_of(sx, sy);
            if dst.is_empty() {
                out[q] = out[q].max(max_fallback_mm);
                continue;
            }
            let mut best_d2 = i32::MAX;
            for &(dx, dy) in dst {
                let ex = sx - dx;
                let ey = sy - dy;
                let d2 = ex * ex + ey * ey;
                if d2 < best_d2 {
                    best_d2 = d2;
                    if best_d2 == 0 {
                        break;
                    }
                }
            }
            let mm = (best_d2 as f32).sqrt() * meters_per_px * 1000.0;
            if mm > out[q] {
                out[q] = mm;
            }
        }
    }
    out
}
