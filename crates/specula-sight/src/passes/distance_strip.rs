//! Pass 8 — Multi-Distance Readability Strip (`distance_strip`).
//!
//! Renders a 3-column × 2-row horizontal strip at native perspective pixel scale for `2 m`
//! (workbench), `15 m` (combat), and `50 m` (distant):
//! - Top row: clay-shaded render at native distance.
//! - Bottom row: pure black-on-white silhouette row.
//!
//! Reports `subpixel_tri_ratio` per distance and `silhouette_aspect_stability`.

use specula_asset_ir::AssetIR;
use specula_core::Json;

use crate::geom::asset_bounds;
use crate::raster::{Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG_CLAY: Rgba8 = [22, 24, 30, 255];
const CLAY: Rgba8 = [185, 190, 200, 255];
const WHITE: Rgba8 = [255, 255, 255, 255];
const BLACK: Rgba8 = [0, 0, 0, 255];
const LIGHT_DIR: [f32; 3] = [0.45, 0.78, 0.44];
const FOV_Y_DEG: f32 = 50.0;

const DISTANCES: [(&str, &str, f32); 3] = [
    ("2m", "2M WORKBENCH", 2.0),
    ("15m", "15M COMBAT", 15.0),
    ("50m", "50M DISTANT", 50.0),
];

/// Renders Pass 8 (Multi-Distance Readability Strip) as a 3×2 strip scaled from `size`.
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let tile = (size.clamp(128, 2048) / 3).max(64);
    let strip_w = tile * 3;
    let strip_h = tile * 2;

    let (_, _, center, _) = asset_bounds(asset);
    let pos = &asset.geometry.positions;
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;

    let mut canvas = Canvas::new(strip_w, strip_h, BG_CLAY);
    let mut subpixel_fields = Vec::with_capacity(3);
    let mut distance_rows = Vec::with_capacity(3);
    let mut aspect_ratios = Vec::with_capacity(3);

    for (col_idx, &(key, label, dist_m)) in DISTANCES.iter().enumerate() {
        let cam = Camera::from_orbit_distance(center, dist_m, 35.0, 15.0, FOV_Y_DEG);
        let mut clay_tile = Canvas::new(tile, tile, BG_CLAY);
        let mut sil_tile = Canvas::new(tile, tile, WHITE);
        let mut id_buf = vec![0u32; (tile as usize) * (tile as usize)];

        let mut projected_tris = 0usize;
        let mut subpixel_tris = 0usize;

        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a >= pos.len() || b >= pos.len() || c >= pos.len() {
                continue;
            }
            let pts = [pos[a], pos[b], pos[c]];
            clay_tile.draw_triangle_lit(&cam, pts, CLAY, LIGHT_DIR);
            sil_tile.draw_triangle_flat(&cam, pts, BLACK, Some((&mut id_buf, 1)));

            if let (Some(p0), Some(p1), Some(p2)) = (
                cam.project(pts[0], tile, tile),
                cam.project(pts[1], tile, tile),
                cam.project(pts[2], tile, tile),
            ) {
                projected_tris += 1;
                let area_px = 0.5
                    * ((p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x)).abs();
                if area_px < 1.0 {
                    subpixel_tris += 1;
                }
            }
        }

        let subpixel_ratio =
            if projected_tris > 0 { subpixel_tris as f64 / projected_tris as f64 } else { 0.0 };

        // Measure silhouette bounding box and aspect ratio.
        let mut min_x = tile;
        let mut max_x = 0u32;
        let mut min_y = tile;
        let mut max_y = 0u32;
        let mut sil_px = 0u64;
        for y in 0..tile {
            for x in 0..tile {
                if id_buf[(y as usize) * (tile as usize) + (x as usize)] != 0 {
                    sil_px += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        let (bbox_w, bbox_h, aspect) = if sil_px > 0 {
            let bw = max_x - min_x + 1;
            let bh = max_y - min_y + 1;
            let ar = bw as f64 / bh.max(1) as f64;
            aspect_ratios.push(ar);
            (bw, bh, Some(ar))
        } else {
            (0, 0, None)
        };

        clay_tile.draw_label_badge(4, 4, label, [240, 245, 255, 255], [10, 12, 18, 220]);
        sil_tile.draw_label_badge(4, 4, key, [255, 255, 255, 255], [20, 22, 28, 220]);

        let ox = col_idx as u32 * tile;
        canvas.blit(ox, 0, &clay_tile);
        canvas.blit(ox, tile, &sil_tile);

        subpixel_fields.push((key.to_owned(), Json::from(subpixel_ratio)));
        distance_rows.push(Json::obj([
            ("key", Json::from(key)),
            ("distance_m", Json::from(dist_m)),
            ("subpixel_tri_ratio", Json::from(subpixel_ratio)),
            ("silhouette_pixels", Json::from(sil_px)),
            ("silhouette_bbox_px", Json::arr([Json::from(bbox_w), Json::from(bbox_h)])),
            ("aspect_ratio", aspect.map_or(Json::Null, Json::from)),
        ]));
    }

    // Crisp panel dividers.
    for col in 1..3 {
        let x = (col * tile) as i32;
        canvas.draw_line_2d(x, 0, x, strip_h as i32 - 1, [90, 98, 114, 255]);
    }
    canvas.draw_line_2d(0, tile as i32, strip_w as i32 - 1, tile as i32, [90, 98, 114, 255]);

    // Aspect stability in [0.0, 1.0]: 1.0 means identical aspect across visible distances.
    let silhouette_aspect_stability = if aspect_ratios.len() >= 2 {
        let base = aspect_ratios[0].max(1e-6);
        let mut max_rel_diff = 0.0f64;
        for &ar in &aspect_ratios[1..] {
            let rel = (ar - base).abs() / base;
            if rel > max_rel_diff {
                max_rel_diff = rel;
            }
        }
        (1.0 - max_rel_diff).clamp(0.0, 1.0)
    } else if aspect_ratios.len() == 1 {
        1.0
    } else {
        0.0
    };

    let metrics = Json::obj([
        ("pass", Json::from("distance_strip")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("subpixel_tri_ratio", Json::Obj(subpixel_fields)),
        ("silhouette_aspect_stability", Json::from(silhouette_aspect_stability)),
        ("distances", Json::Arr(distance_rows)),
    ]);

    SightPassOutput::from_canvas("distance_strip", &canvas, metrics)
}
