//! Pass 4 — X-Ray Clearance & Wall-Thickness Pass (`xray_clearance`).
//!
//! Renders a translucent X-ray shell colored by inward-raycast wall thickness (thin walls hot red,
//! thick walls cool blue/cyan), overlays bright-red highlights on internally intersecting
//! triangles, and measures socket clearance in millimetres.

use specula_asset_ir::AssetIR;
use specula_core::Json;
use specula_model::math3;

use crate::geom::{
    aabb_overlaps, asset_bounds, point_inside_mesh, point_triangle_distance_sq,
    ray_triangle_intersect, resolve_socket_world, tri_aabb, tri_tri_intersect_depth,
    triangles_share_vertex,
};
use crate::raster::{heatmap_bgr, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [12, 16, 24, 255];
const INTERSECT_RED: Rgba8 = [255, 24, 24, 255];
const MAX_PAIRWISE_TRIS: usize = 1200;

/// Renders Pass 4 (X-Ray Clearance & Wall Thickness) at `size × size`.
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let size = size.clamp(64, 2048);
    let pos = &asset.geometry.positions;
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let (_, _, center, radius) = asset_bounds(asset);
    let cam = Camera::from_orbit(center, radius, 35.0, 20.0, 42.0);

    let mut tri_pts = Vec::with_capacity(tris.len());
    let mut tri_aabbs = Vec::with_capacity(tris.len());
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && c < pos.len() {
            let pts = [pos[a], pos[b], pos[c]];
            tri_pts.push(Some(pts));
            tri_aabbs.push(tri_aabb(pts));
        } else {
            tri_pts.push(None);
            tri_aabbs.push(([0.0; 3], [0.0; 3]));
        }
    }

    // 1. Inward-raycast wall thickness per triangle.
    let mut wall_mm: Vec<Option<f32>> = vec![None; tris.len()];
    let mut min_wall_mm = f32::INFINITY;
    let mut sum_wall_mm = 0.0f64;
    let mut hit_count = 0usize;
    let scan_n = tris.len().min(MAX_PAIRWISE_TRIS);

    for i in 0..scan_n {
        let Some(t1) = tri_pts[i] else { continue };
        let raw_n = math3::tri_normal(t1[0], t1[1], t1[2]);
        let n = math3::normalize(raw_n);
        if math3::dot(n, n) < 0.5 {
            continue;
        }
        let centroid = math3::scale(math3::add(math3::add(t1[0], t1[1]), t1[2]), 1.0 / 3.0);
        let dir = math3::scale(n, -1.0);
        let origin = math3::add(centroid, math3::scale(dir, 1e-4));

        let mut nearest = f32::INFINITY;
        for (j, opt_t2) in tri_pts.iter().enumerate() {
            if i == j {
                continue;
            }
            let Some(t2) = opt_t2 else { continue };
            if let Some(t) = ray_triangle_intersect(origin, dir, t2[0], t2[1], t2[2], 1e-5) {
                if t < nearest {
                    nearest = t;
                }
            }
        }
        if nearest.is_finite() {
            let mm = (nearest + 1e-4) * 1000.0;
            wall_mm[i] = Some(mm);
            if mm < min_wall_mm {
                min_wall_mm = mm;
            }
            sum_wall_mm += f64::from(mm);
            hit_count += 1;
        }
    }
    if !min_wall_mm.is_finite() {
        min_wall_mm = 0.0;
    }
    let mean_wall_mm = if hit_count > 0 { sum_wall_mm / hit_count as f64 } else { 0.0 };

    // 2. Internal triangle-triangle intersections.
    let mut intersect_flags = vec![false; tris.len()];
    let mut internal_intersection_count = 0usize;
    for i in 0..scan_n {
        let Some(t1) = tri_pts[i] else { continue };
        for j in (i + 1)..scan_n {
            let Some(t2) = tri_pts[j] else { continue };
            if !aabb_overlaps(tri_aabbs[i], tri_aabbs[j], 1e-6) {
                continue;
            }
            if triangles_share_vertex(tris[i], tris[j], pos) {
                continue;
            }
            if tri_tri_intersect_depth(t1, t2).is_some() {
                internal_intersection_count += 1;
                intersect_flags[i] = true;
                intersect_flags[j] = true;
            }
        }
    }

    // 3. Socket clearance measurement (signed distance minus radius_m, in mm).
    let mut socket_rows = Vec::with_capacity(asset.sockets.len());
    let mut min_socket_clearance_mm: Option<f32> = None;
    for sock in &asset.sockets {
        let (wpos, _, _) = resolve_socket_world(asset, sock);
        let mut best_d2 = f32::INFINITY;
        for pts in tri_pts.iter().flatten() {
            let d2 = point_triangle_distance_sq(wpos, pts[0], pts[1], pts[2]);
            if d2 < best_d2 {
                best_d2 = d2;
            }
        }
        let dist_m = if best_d2.is_finite() { best_d2.sqrt() } else { 0.0 };
        let inside = point_inside_mesh(wpos, pos, &asset.geometry.indices);
        let signed_m = if inside { -dist_m } else { dist_m } - sock.radius_m.max(0.0);
        let clearance_mm = signed_m * 1000.0;
        min_socket_clearance_mm = Some(match min_socket_clearance_mm {
            Some(cur) => cur.min(clearance_mm),
            None => clearance_mm,
        });
        socket_rows.push(Json::obj([
            ("name", Json::from(sock.name.as_str())),
            ("clearance_mm", Json::from(clearance_mm)),
            ("radius_mm", Json::from(sock.radius_m * 1000.0)),
            ("inside_shell", Json::from(inside)),
        ]));
    }

    // 4. Render translucent X-ray shell sorted back-to-front by view depth, then bright-red hits.
    let mut canvas = Canvas::new(size, size, BG);
    let mut order: Vec<(usize, f32)> = tri_pts
        .iter()
        .enumerate()
        .filter_map(|(i, opt)| {
            let pts = (*opt)?;
            let c = math3::scale(math3::add(math3::add(pts[0], pts[1]), pts[2]), 1.0 / 3.0);
            Some((i, cam.to_view(c)[2]))
        })
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let ref_thick_mm = (radius * 2000.0).clamp(10.0, 200.0);
    for (ti, _) in order {
        let Some(pts) = tri_pts[ti] else { continue };
        if intersect_flags[ti] {
            continue;
        }
        let heat = match wall_mm[ti] {
            Some(mm) => {
                // Thin walls (< 2 mm) glow red (t -> 1.0); thick walls cool cyan/blue (t -> 0.0).
                let norm = (mm / ref_thick_mm).clamp(0.0, 1.0);
                let inv = if mm < 2.0 { 1.0 } else { 1.0 - norm };
                heatmap_bgr(inv)
            }
            None => [70, 145, 210, 255],
        };
        let xray = [heat[0], heat[1], heat[2], 95];
        canvas.draw_triangle_xray(&cam, pts, xray);
    }

    // Overlay bright-red opaque highlights on internally intersecting triangles.
    for (ti, &hit) in intersect_flags.iter().enumerate() {
        if hit {
            if let Some(pts) = tri_pts[ti] {
                canvas.draw_triangle_flat(&cam, pts, INTERSECT_RED, None);
            }
        }
    }

    // Overlay socket markers.
    for sock in &asset.sockets {
        let (wpos, basis, _) = resolve_socket_world(asset, sock);
        canvas.draw_axis_triad(&cam, wpos, basis, (radius * 0.14).max(0.02));
    }

    canvas.draw_label_badge(6, 6, "PASS 4: X-RAY CLEARANCE", [160, 235, 255, 255], [10, 14, 22, 220]);

    let metrics = Json::obj([
        ("pass", Json::from("xray_clearance")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("min_wall_thickness_mm", Json::from(min_wall_mm)),
        ("mean_wall_thickness_mm", Json::from(mean_wall_mm)),
        ("measured_triangles", Json::from(hit_count)),
        ("internal_intersection_count", Json::from(internal_intersection_count)),
        (
            "socket_clearance_mm",
            min_socket_clearance_mm.map_or(Json::Null, Json::from),
        ),
        ("sockets", Json::Arr(socket_rows)),
    ]);

    SightPassOutput::from_canvas("xray_clearance", &canvas, metrics)
}
