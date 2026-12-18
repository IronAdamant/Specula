//! Pass 1 — `driven_by` / Synthetic Region-ID Pass (`region_id`).
//!
//! Renders flat-shaded distinct categorical colours per [`ProvenanceTableIR`] handle with a
//! compact bottom legend bar and exact pixel coverage + triangle counts per handle.

use specula_asset_ir::AssetIR;
use specula_core::Json;

use crate::geom::{asset_bounds, primary_provenance_entries, triangle_region_map};
use crate::raster::{region_palette, Camera, Canvas};
use crate::SightPassOutput;

const BG: [u8; 4] = [20, 22, 28, 255];
const UNASSIGNED_COLOR: [u8; 4] = [120, 125, 135, 255];

/// Renders Pass 1 (Region-ID) at `size × size` (minimum 64 px).
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let size = size.clamp(64, 2048);
    let entries = primary_provenance_entries(asset);
    let geom = &asset.geometry;
    let tris = geom.indices.as_chunks::<3>().0.iter();
    let tri_count = geom.triangle_count();
    let tri_region = triangle_region_map(tri_count, &entries);

    // Reserve a compact bottom legend strip so labels never occlude the silhouette.
    let legend_h = ((entries.len().clamp(1, 8) as u32).div_ceil(2) * 14 + 14).min(size / 3);
    let view_h = size.saturating_sub(legend_h).max(32);

    let (_, _, center, radius) = asset_bounds(asset);
    let cam = Camera::from_orbit(center, radius, 35.0, 20.0, 42.0);

    let mut view = Canvas::new(size, view_h, BG);
    let mut id_buf = vec![0u32; (size as usize) * (view_h as usize)];

    for (ti, tri) in tris.enumerate() {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len() {
            continue;
        }
        let (color, region_id) = match tri_region[ti] {
            Some(ei) => (region_palette(ei), (ei + 1) as u32),
            None => (UNASSIGNED_COLOR, 0),
        };
        view.draw_triangle_flat(
            &cam,
            [geom.positions[a], geom.positions[b], geom.positions[c]],
            color,
            Some((&mut id_buf, region_id)),
        );
    }
    view.draw_label_badge(6, 6, "PASS 1: REGION ID", [240, 244, 250, 255], [12, 14, 18, 220]);

    // Count exact pixel coverage per region ID.
    let mut px_counts = vec![0u64; entries.len()];
    let mut foreground_px = 0u64;
    for &id in &id_buf {
        if id > 0 {
            let ei = (id - 1) as usize;
            if ei < px_counts.len() {
                px_counts[ei] += 1;
                foreground_px += 1;
            }
        }
    }

    // Compose viewport + compact color legend bar.
    let mut canvas = Canvas::new(size, size, [14, 16, 22, 255]);
    canvas.blit(0, 0, &view);
    canvas.draw_line_2d(0, view_h as i32, size as i32 - 1, view_h as i32, [65, 72, 86, 255]);

    let col_w = (size / 2).max(60) as i32;
    let max_legend = entries.len().min(8);
    for (ei, entry) in entries.iter().take(max_legend).enumerate() {
        let col = (ei % 2) as i32;
        let row = (ei / 2) as i32;
        let lx = 8 + col * col_w;
        let ly = view_h as i32 + 6 + row * 14;
        let sw = region_palette(ei);
        canvas.fill_rect(lx, ly, 10, 9, sw);
        canvas.draw_rect_outline(lx, ly, 10, 9, [230, 234, 242, 255]);
        let short = truncate_label(entry.handle.as_str(), ((col_w - 22) / 6).max(4) as usize);
        canvas.draw_text(lx + 14, ly + 1, &short, [225, 230, 240, 255], 1);
    }

    let mut cov_fields = Vec::with_capacity(entries.len());
    let mut tri_fields = Vec::with_capacity(entries.len());
    let mut handle_rows = Vec::with_capacity(entries.len());

    for (ei, entry) in entries.iter().enumerate() {
        let pct = if foreground_px > 0 {
            (px_counts[ei] as f64 * 100.0) / foreground_px as f64
        } else {
            0.0
        };
        let c = region_palette(ei);
        let name = entry.handle.as_str();
        cov_fields.push((name.to_owned(), Json::from(pct)));
        tri_fields.push((name.to_owned(), Json::from(entry.triangle_count)));
        handle_rows.push(Json::obj([
            ("id", Json::from((ei + 1) as u32)),
            ("handle", Json::from(name)),
            ("kind", Json::from(entry.handle.kind_tag())),
            (
                "color_rgb",
                Json::arr([
                    Json::from(u32::from(c[0])),
                    Json::from(u32::from(c[1])),
                    Json::from(u32::from(c[2])),
                ]),
            ),
            ("triangle_count", Json::from(entry.triangle_count)),
            ("pixel_count", Json::from(px_counts[ei])),
            ("pixel_coverage_pct", Json::from(pct)),
        ]));
    }

    let metrics = Json::obj([
        ("pass", Json::from("region_id")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("region_count", Json::from(entries.len())),
        ("foreground_pixels", Json::from(foreground_px)),
        ("region_pixel_coverage_pct", Json::Obj(cov_fields)),
        ("region_tri_count", Json::Obj(tri_fields)),
        ("handle_id", Json::Arr(handle_rows)),
    ]);

    SightPassOutput::from_canvas("region_id", &canvas, metrics)
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let stripped = s.strip_prefix("import::").unwrap_or(s);
    if stripped.chars().count() <= max_chars {
        stripped.to_owned()
    } else {
        stripped.chars().take(max_chars).collect()
    }
}
