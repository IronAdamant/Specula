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
    let legend_indices = legend_order(&entries, &px_counts);
    for (slot, &ei) in legend_indices.iter().enumerate() {
        let entry = &entries[ei];
        let col = (slot % 2) as i32;
        let row = (slot / 2) as i32;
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

/// Selects up to 8 legend region indices ordered by descending visible pixel coverage,
/// tie-breaking alphabetically by handle name.
fn legend_order(entries: &[specula_asset_ir::provenance::ProvenanceEntry], px_counts: &[u64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by(|&a, &b| {
        px_counts[b]
            .cmp(&px_counts[a])
            .then_with(|| entries[a].handle.as_str().cmp(entries[b].handle.as_str()))
    });
    order.truncate(8);
    order
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let stripped = s.strip_prefix("import::").unwrap_or(s);
    if stripped.chars().count() <= max_chars {
        stripped.to_owned()
    } else {
        stripped.chars().take(max_chars).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::ir::{GeometryIR, SubmeshIR};
    use specula_asset_ir::provenance::{HandleKind, ProvenanceEntry, ProvenanceTableIR};

    #[test]
    fn legend_orders_by_descending_pixel_coverage_with_alpha_tiebreak() {
        let mut entries_owned = Vec::new();
        for (i, name) in [
            "a_tiny_0",
            "a_tiny_1",
            "a_tiny_2",
            "a_tiny_3",
            "a_tiny_4",
            "a_tiny_5",
            "a_tiny_6",
            "a_tiny_7",
            "chest",
            "shin_l",
            "thigh_l",
        ]
        .iter()
        .enumerate()
        {
            entries_owned.push(ProvenanceEntry {
                handle: HandleKind::DrivenBy((*name).to_owned()),
                triangle_ranges: vec![(i as u32, i as u32 + 1)],
                vertex_ranges: vec![(i as u32 * 3, i as u32 * 3 + 3)],
                triangle_count: 1,
                vertex_count: 3,
            });
        }
        // Give chest/thigh_l/shin_l the highest coverage, plus an exact tie between thigh_l and shin_l.
        let px = vec![1, 0, 2, 0, 3, 0, 0, 0, 500, 250, 250];
        let order = legend_order(&entries_owned, &px);
        assert_eq!(order.len(), 8);
        let names: Vec<&str> = order.iter().map(|&i| entries_owned[i].handle.as_str()).collect();
        assert_eq!(
            names,
            vec!["chest", "shin_l", "thigh_l", "a_tiny_4", "a_tiny_2", "a_tiny_0", "a_tiny_1", "a_tiny_3"]
        );
    }

    #[test]
    fn run_draws_top_coverage_swatch_first_in_legend_footer() {
        // Build 10 regions: 8 tiny alphabetically-first regions ("a_0".."a_7") and 2 large regions
        // ("chest", "thigh_l") so alphabetical order would exclude both major regions.
        let mut geom = GeometryIR::default();
        let mut prov_entries = Vec::new();
        let add_quad = |geom: &mut GeometryIR, x0: f32, x1: f32, y0: f32, y1: f32, z: f32| -> (u32, u32, u32) {
            let base = geom.positions.len() as u32;
            let first_tri = (geom.indices.len() / 3) as u32;
            geom.positions.extend_from_slice(&[[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]]);
            geom.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 4]);
            geom.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            (base, first_tri, first_tri + 2)
        };
        for i in 0..8 {
            let x = -0.8 + i as f32 * 0.03;
            let (vb, t0, t1) = add_quad(&mut geom, x, x + 0.01, -0.8, -0.79, -0.5);
            geom.submeshes.push(SubmeshIR {
                name: format!("a_{i}"),
                material_index: 0,
                first_index: t0 * 3,
                index_count: (t1 - t0) * 3,
                zone_bit: None,
            });
            prov_entries.push(ProvenanceEntry {
                handle: HandleKind::DrivenBy(format!("a_{i}")),
                triangle_ranges: vec![(t0, t1)],
                vertex_ranges: vec![(vb, vb + 4)],
                triangle_count: (t1 - t0) as usize,
                vertex_count: 4,
            });
        }
        // Large "chest" quad (biggest) and medium "thigh_l" quad (second biggest).
        let (cvb, ct0, ct1) = add_quad(&mut geom, -0.5, 0.5, 0.0, 0.9, 0.0);
        geom.submeshes.push(SubmeshIR {
            name: "chest".into(),
            material_index: 0,
            first_index: ct0 * 3,
            index_count: (ct1 - ct0) * 3,
            zone_bit: None,
        });
        prov_entries.push(ProvenanceEntry {
            handle: HandleKind::DrivenBy("chest".into()),
            triangle_ranges: vec![(ct0, ct1)],
            vertex_ranges: vec![(cvb, cvb + 4)],
            triangle_count: (ct1 - ct0) as usize,
            vertex_count: 4,
        });
        let (tvb, tt0, tt1) = add_quad(&mut geom, -0.4, 0.4, -0.6, -0.05, 0.0);
        geom.submeshes.push(SubmeshIR {
            name: "thigh_l".into(),
            material_index: 0,
            first_index: tt0 * 3,
            index_count: (tt1 - tt0) * 3,
            zone_bit: None,
        });
        prov_entries.push(ProvenanceEntry {
            handle: HandleKind::DrivenBy("thigh_l".into()),
            triangle_ranges: vec![(tt0, tt1)],
            vertex_ranges: vec![(tvb, tvb + 4)],
            triangle_count: (tt1 - tt0) as usize,
            vertex_count: 4,
        });

        let mut asset = AssetIR::new("legend_order_test");
        asset.geometry = geom;
        asset.provenance = Some(ProvenanceTableIR { entries: prov_entries });

        let size = 256u32;
        let out = run(&asset, size);
        // Decode PNG and verify slot 0 swatch matches "chest" (entry index 8) and slot 1 matches "thigh_l" (index 9).
        let decoded = specula_core::png::decode(&out.png_bytes).expect("valid region_id png");
        let legend_h = ((10usize.clamp(1, 8) as u32).div_ceil(2) * 14 + 14).min(size / 3);
        let view_h = size.saturating_sub(legend_h).max(32);
        let col_w = (size / 2).max(60) as usize;
        let px_at = |x: usize, y: usize| -> [u8; 4] {
            let off = (y * decoded.width as usize + x) * 4;
            [decoded.rgba[off], decoded.rgba[off + 1], decoded.rgba[off + 2], decoded.rgba[off + 3]]
        };
        let slot0_rgb = px_at(8 + 5, view_h as usize + 6 + 4);
        let slot1_rgb = px_at(8 + col_w + 5, view_h as usize + 6 + 4);
        assert_eq!(slot0_rgb, region_palette(8), "slot 0 swatch must be largest visible region (chest)");
        assert_eq!(slot1_rgb, region_palette(9), "slot 1 swatch must be second largest visible region (thigh_l)");
    }
}
