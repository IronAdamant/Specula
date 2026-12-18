//! Pass 2 — Pose-Sweep & Strain Heatmap (`pose_strain`).
//!
//! Renders a side-by-side strip (left = Rest pose clay, right = Posed mesh colored by edge
//! stretch/compression strain with `> ±20%` highlighted) and detects posed self-intersections
//! tagged by provenance region.

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::Json;
use specula_model::math3;

use crate::geom::{
    aabb_overlaps, bounds_of_positions, primary_provenance_entries, skin_positions, tri_aabb,
    tri_tri_intersect_depth, triangle_region_map, triangles_share_vertex, JointOverride, PoseSpec,
};
use crate::raster::{heatmap_bgr, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [20, 22, 28, 255];
const CLAY: Rgba8 = [178, 184, 194, 255];
const LIGHT_DIR: [f32; 3] = [0.45, 0.78, 0.44];
const STRAIN_ALERT_PCT: f32 = 20.0;
const MAX_SELF_INTERSECT_TRIS: usize = 1200;

/// Builds a deterministic default pose sweep when callers do not pass explicit joint overrides.
pub fn default_pose_spec(asset: &AssetIR) -> PoseSpec {
    let mut overrides = BTreeMap::new();
    if let Some(skel) = &asset.skeleton {
        if let Some(j) = skel.joints.iter().find(|j| j.parent.is_some()) {
            overrides.insert(j.name.clone(), JointOverride::rotate_deg(0.0, 0.0, 35.0));
        } else if let Some(j) = skel.joints.first() {
            overrides.insert(j.name.clone(), JointOverride::rotate_deg(0.0, 0.0, 25.0));
        }
    }
    PoseSpec { name: "default_sweep".to_owned(), overrides }
}

/// Renders Pass 2 (Pose-Sweep & Strain Heatmap) as a side-by-side strip of `size × (size/2)`.
pub fn run(asset: &AssetIR, pose: Option<&PoseSpec>, size: u32) -> SightPassOutput {
    let width = size.clamp(128, 2048);
    let half_w = width / 2;
    let height = half_w.max(64);
    let owned_pose;
    let pose_spec = match pose {
        Some(p) => p,
        None => {
            owned_pose = default_pose_spec(asset);
            &owned_pose
        }
    };

    let rest_pos = &asset.geometry.positions;
    let posed_pos = skin_positions(asset, pose_spec);
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let entries = primary_provenance_entries(asset);
    let tri_region = triangle_region_map(tris.len(), &entries);

    // Combined bounds keep Rest and Posed framed at identical scale.
    let mut combined = Vec::with_capacity(rest_pos.len() + posed_pos.len());
    combined.extend_from_slice(rest_pos);
    combined.extend_from_slice(&posed_pos);
    let (_, _, center, radius) = bounds_of_positions(&combined);
    let cam = Camera::from_orbit(center, radius, 25.0, 15.0, 42.0);

    // Compute per-triangle edge stretch/compression strain.
    let mut tri_signed_strain = vec![0.0f32; tris.len()];
    let mut max_abs_strain_pct = 0.0f32;
    let mut max_stretch_pct = 0.0f32;
    let mut max_compression_pct = 0.0f32;
    let mut high_strain_tri_count = 0usize;

    #[derive(Default)]
    struct RegionAccum {
        max_strain_pct: f32,
        high_strain_tris: usize,
        self_intersections: usize,
        max_penetration_mm: f32,
    }
    let mut by_region: BTreeMap<String, RegionAccum> = BTreeMap::new();
    for e in &entries {
        by_region.entry(e.handle.as_str().to_owned()).or_default();
    }

    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= rest_pos.len()
            || b >= rest_pos.len()
            || c >= rest_pos.len()
            || a >= posed_pos.len()
            || b >= posed_pos.len()
            || c >= posed_pos.len()
        {
            continue;
        }
        let edges = [(a, b), (b, c), (c, a)];
        let mut worst_signed = 0.0f32;
        for (u, v) in edges {
            let l0 = math3::length(math3::sub(rest_pos[u], rest_pos[v]));
            let l1 = math3::length(math3::sub(posed_pos[u], posed_pos[v]));
            if l0 > 1e-6 {
                let pct = ((l1 - l0) / l0) * 100.0;
                if pct.abs() > worst_signed.abs() {
                    worst_signed = pct;
                }
                if pct > max_stretch_pct {
                    max_stretch_pct = pct;
                }
                if pct < max_compression_pct {
                    max_compression_pct = pct;
                }
            }
        }
        tri_signed_strain[ti] = worst_signed;
        let abs_s = worst_signed.abs();
        if abs_s > max_abs_strain_pct {
            max_abs_strain_pct = abs_s;
        }
        if abs_s > STRAIN_ALERT_PCT {
            high_strain_tri_count += 1;
        }
        let rname = region_name_for(ti, &tri_region, &entries);
        let acc = by_region.entry(rname).or_default();
        if abs_s > acc.max_strain_pct {
            acc.max_strain_pct = abs_s;
        }
        if abs_s > STRAIN_ALERT_PCT {
            acc.high_strain_tris += 1;
        }
    }

    // Detect posed non-adjacent self-intersections with AABB broadphase.
    let mut posed_tris = Vec::with_capacity(tris.len());
    let mut posed_aabbs = Vec::with_capacity(tris.len());
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < posed_pos.len() && b < posed_pos.len() && c < posed_pos.len() {
            let pts = [posed_pos[a], posed_pos[b], posed_pos[c]];
            posed_tris.push(Some(pts));
            posed_aabbs.push(tri_aabb(pts));
        } else {
            posed_tris.push(None);
            posed_aabbs.push(([0.0; 3], [0.0; 3]));
        }
    }

    let mut self_intersect_flags = vec![false; tris.len()];
    let mut pose_self_intersection_count = 0usize;
    let mut max_penetration_mm = 0.0f32;
    let scan_n = tris.len().min(MAX_SELF_INTERSECT_TRIS);

    for i in 0..scan_n {
        let Some(t1) = posed_tris[i] else { continue };
        for j in (i + 1)..scan_n {
            let Some(t2) = posed_tris[j] else { continue };
            if !aabb_overlaps(posed_aabbs[i], posed_aabbs[j], 1e-6) {
                continue;
            }
            if triangles_share_vertex(tris[i], tris[j], &posed_pos) {
                continue;
            }
            if let Some(depth_m) = tri_tri_intersect_depth(t1, t2) {
                let pen_mm = depth_m * 1000.0;
                pose_self_intersection_count += 1;
                self_intersect_flags[i] = true;
                self_intersect_flags[j] = true;
                if pen_mm > max_penetration_mm {
                    max_penetration_mm = pen_mm;
                }
                for ti in [i, j] {
                    let rname = region_name_for(ti, &tri_region, &entries);
                    let acc = by_region.entry(rname).or_default();
                    acc.self_intersections += 1;
                    if pen_mm > acc.max_penetration_mm {
                        acc.max_penetration_mm = pen_mm;
                    }
                }
            }
        }
    }

    // Render left (Rest) and right (Posed strain heatmap) tiles.
    let mut left = Canvas::new(half_w, height, BG);
    let mut right = Canvas::new(width - half_w, height, BG);

    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= rest_pos.len() || b >= rest_pos.len() || c >= rest_pos.len() {
            continue;
        }
        left.draw_triangle_lit(&cam, [rest_pos[a], rest_pos[b], rest_pos[c]], CLAY, LIGHT_DIR);
        if let Some(pts) = posed_tris[ti] {
            let color = if self_intersect_flags[ti] {
                [255, 25, 190, 255]
            } else {
                strain_color(tri_signed_strain[ti])
            };
            right.draw_triangle_lit(&cam, pts, color, LIGHT_DIR);
        }
    }

    left.draw_label_badge(6, 6, "REST", [235, 240, 248, 255], [12, 14, 18, 220]);
    right.draw_label_badge(6, 6, "POSED STRAIN", [255, 225, 120, 255], [12, 14, 18, 220]);

    let mut canvas = Canvas::new(width, height, BG);
    canvas.blit(0, 0, &left);
    canvas.blit(half_w, 0, &right);
    canvas.draw_line_2d(half_w as i32, 0, half_w as i32, height as i32 - 1, [85, 92, 110, 255]);

    let regions_json: Vec<Json> = by_region
        .into_iter()
        .map(|(handle, acc)| {
            Json::obj([
                ("handle", Json::from(handle.as_str())),
                ("max_edge_strain_pct", Json::from(acc.max_strain_pct)),
                ("high_strain_tri_count", Json::from(acc.high_strain_tris)),
                ("pose_self_intersection_count", Json::from(acc.self_intersections)),
                ("max_penetration_mm", Json::from(acc.max_penetration_mm)),
            ])
        })
        .collect();

    let metrics = Json::obj([
        ("pass", Json::from("pose_strain")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("pose_name", Json::from(pose_spec.name.as_str())),
        ("max_edge_strain_pct", Json::from(max_abs_strain_pct)),
        ("max_stretch_pct", Json::from(max_stretch_pct)),
        ("max_compression_pct", Json::from(max_compression_pct)),
        ("strain_threshold_pct", Json::from(STRAIN_ALERT_PCT)),
        ("high_strain_tri_count", Json::from(high_strain_tri_count)),
        ("pose_self_intersection_count", Json::from(pose_self_intersection_count)),
        ("max_penetration_mm", Json::from(max_penetration_mm)),
        ("regions", Json::Arr(regions_json)),
    ]);

    SightPassOutput::from_canvas("pose_strain", &canvas, metrics)
}

fn strain_color(signed_pct: f32) -> Rgba8 {
    let abs_pct = signed_pct.abs();
    if abs_pct > STRAIN_ALERT_PCT {
        if signed_pct >= 0.0 {
            [255, 45, 35, 255] // hot red: excessive stretch (> +20%)
        } else {
            [240, 45, 235, 255] // hot magenta: excessive compression (< -20%)
        }
    } else {
        heatmap_bgr((abs_pct / STRAIN_ALERT_PCT).clamp(0.0, 0.72))
    }
}

fn region_name_for(
    ti: usize,
    tri_region: &[Option<usize>],
    entries: &[specula_asset_ir::ProvenanceEntry],
) -> String {
    tri_region
        .get(ti)
        .copied()
        .flatten()
        .and_then(|ei| entries.get(ei))
        .map(|e| e.handle.as_str().to_owned())
        .unwrap_or_else(|| "unassigned".to_owned())
}
