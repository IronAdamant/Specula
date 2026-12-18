//! Pass 5 — Bilateral Symmetry Diff Pass (`symmetry_diff`).
//!
//! Mirrors vertices across the `X = 0` plane, measures shortest surface distance to the
//! original mesh in millimetres, renders a Front-view signed-distance heatmap with an `X = 0`
//! symmetry axis line, and computes bilateral socket position & orientation deltas.

use std::collections::BTreeMap;

use specula_anim::math as amath;
use specula_asset_ir::AssetIR;
use specula_core::Json;
use specula_model::math3;

use crate::geom::{asset_bounds, point_triangle_distance_sq, resolve_socket_world};
use crate::raster::{heatmap_bgr, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [18, 20, 26, 255];
const LIGHT_DIR: [f32; 3] = [0.25, 0.72, 0.65];
const DRIFT_SAT_MM: f32 = 15.0;

/// Renders Pass 5 (Bilateral Symmetry Diff across `X = 0`) at `size × size`.
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let size = size.clamp(64, 2048);
    let pos = &asset.geometry.positions;
    let tris: Vec<[[f32; 3]; 3]> = asset
        .geometry
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|c| {
            let (a, b, d) = (c[0] as usize, c[1] as usize, c[2] as usize);
            if a < pos.len() && b < pos.len() && d < pos.len() {
                Some([pos[a], pos[b], pos[d]])
            } else {
                None
            }
        })
        .collect();

    // Compute per-vertex mirror drift across X = 0 (distance from [-x, y, z] to nearest triangle).
    let mut vert_drift_mm = vec![0.0f32; pos.len()];
    let mut max_drift_mm = 0.0f32;
    let mut sum_drift_mm = 0.0f64;

    if !tris.is_empty() {
        for (vi, &p) in pos.iter().enumerate() {
            let mirrored = [-p[0], p[1], p[2]];
            let mut best_d2 = f32::INFINITY;
            for t in &tris {
                let d2 = point_triangle_distance_sq(mirrored, t[0], t[1], t[2]);
                if d2 < best_d2 {
                    best_d2 = d2;
                    if best_d2 <= 1e-12 {
                        break;
                    }
                }
            }
            let mm = if best_d2.is_finite() { best_d2.sqrt() * 1000.0 } else { 0.0 };
            vert_drift_mm[vi] = mm;
            if mm > max_drift_mm {
                max_drift_mm = mm;
            }
            sum_drift_mm += f64::from(mm);
        }
    }
    let mean_drift_mm = if !pos.is_empty() { sum_drift_mm / pos.len() as f64 } else { 0.0 };

    // Pair bilateral sockets (_L/_R, .l/.r, left/right) and compute mirror position & angle deltas.
    let socket_deltas = compute_bilateral_socket_deltas(asset);

    // Front camera so bilateral symmetry across X = 0 is directly legible.
    let (bmin, bmax, center, radius) = asset_bounds(asset);
    let cam = Camera::from_orbit([0.0, center[1], center[2]], radius, 0.0, 5.0, 42.0);
    let mut canvas = Canvas::new(size, size, BG);

    for tri in asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, d) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= pos.len() || b >= pos.len() || d >= pos.len() {
            continue;
        }
        let tri_drift = vert_drift_mm[a].max(vert_drift_mm[b]).max(vert_drift_mm[d]);
        let color = if tri_drift < 0.25 {
            [60, 210, 120, 255] // crisp green = bilaterally symmetric
        } else {
            let t = (tri_drift / DRIFT_SAT_MM).clamp(0.0, 1.0);
            heatmap_bgr(0.45 + 0.55 * t)
        };
        canvas.draw_triangle_lit(&cam, [pos[a], pos[b], pos[d]], color, LIGHT_DIR);
    }

    // Draw X = 0 symmetry plane line.
    let y_lo = bmin[1] - radius * 0.15;
    let y_hi = bmax[1] + radius * 0.15;
    canvas.draw_line_3d(
        &cam,
        [0.0, y_lo, center[2]],
        [0.0, y_hi, center[2]],
        [240, 245, 255, 210],
        false,
        0.0,
    );
    canvas.draw_label_badge(6, 6, "PASS 5: SYMMETRY X=0", [235, 245, 255, 255], [12, 14, 20, 220]);

    let metrics = Json::obj([
        ("pass", Json::from("symmetry_diff")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("max_symmetry_drift_mm", Json::from(max_drift_mm)),
        ("mean_symmetry_drift_mm", Json::from(mean_drift_mm)),
        ("bilateral_socket_deltas", Json::Arr(socket_deltas)),
    ]);

    SightPassOutput::from_canvas("symmetry_diff", &canvas, metrics)
}

fn split_side_name(name: &str) -> Option<(String, bool)> {
    let lower = name.to_ascii_lowercase();
    for (suf, is_left) in [
        ("_l", true),
        ("_r", false),
        (".l", true),
        (".r", false),
        ("_left", true),
        ("_right", false),
        (".left", true),
        (".right", false),
    ] {
        if lower.ends_with(suf) {
            let base = name[..name.len() - suf.len()].to_owned();
            return Some((base, is_left));
        }
    }
    None
}

fn compute_bilateral_socket_deltas(asset: &AssetIR) -> Vec<Json> {
    let mut lefts: BTreeMap<String, (&str, [f32; 3], [f32; 4])> = BTreeMap::new();
    let mut rights: BTreeMap<String, (&str, [f32; 3], [f32; 4])> = BTreeMap::new();

    for sock in &asset.sockets {
        if let Some((base, is_left)) = split_side_name(&sock.name) {
            let (wpos, _, wrot) = resolve_socket_world(asset, sock);
            if is_left {
                lefts.insert(base, (sock.name.as_str(), wpos, wrot));
            } else {
                rights.insert(base, (sock.name.as_str(), wpos, wrot));
            }
        }
    }

    let mut out = Vec::new();
    for (base, (lname, lpos, lrot)) in &lefts {
        if let Some((rname, rpos, rrot)) = rights.get(base) {
            let mirrored_l = [-lpos[0], lpos[1], lpos[2]];
            let pos_delta_mm = math3::length(math3::sub(mirrored_l, *rpos)) * 1000.0;
            // Mirror quaternion across YZ plane (negate y and z components of rotation vector).
            let mirrored_q = amath::qnorm([lrot[0], -lrot[1], -lrot[2], lrot[3]]);
            let q_diff = amath::qmul(amath::qconj(mirrored_q), amath::qnorm(*rrot));
            let rot_delta_deg = amath::qangle_deg(q_diff);
            out.push(Json::obj([
                ("base_name", Json::from(base.as_str())),
                ("left_socket", Json::from(*lname)),
                ("right_socket", Json::from(*rname)),
                ("pos_delta_mm", Json::from(pos_delta_mm)),
                ("rot_delta_deg", Json::from(rot_delta_deg)),
            ]));
        }
    }
    out
}
