//! Pass 7 — Socket Axes, Collision & Sweep-Envelope Pass (`socket_sweep`).
//!
//! Renders the clay mesh overlaid with wireframe `ColliderIR` hulls, RGB `X/Y/Z` socket
//! orientation triads, and translucent kinematic sweep-volume cones from
//! `SocketIR::sweep_envelope`. Measures `collision_overhang_mm`, `socket_axis_alignment_deg`,
//! and `sweep_clipping_volume_cm3`.

use specula_asset_ir::{AssetIR, ColliderIR, SweepEnvelope};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::{asset_bounds, point_inside_mesh, resolve_socket_world};
use crate::raster::{Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG: Rgba8 = [18, 20, 26, 255];
const CLAY: Rgba8 = [165, 172, 182, 255];
const COLLIDER_CYAN: Rgba8 = [45, 225, 250, 255];
const SWEEP_OK: Rgba8 = [245, 205, 55, 95];
const SWEEP_CLIP: Rgba8 = [255, 45, 45, 130];
const LIGHT_DIR: [f32; 3] = [0.45, 0.78, 0.44];

/// Renders Pass 7 (Socket Axes, Colliders & Sweep Envelopes) at `size × size`.
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let size = size.clamp(64, 2048);
    let pos = &asset.geometry.positions;
    let (bmin, bmax, center, radius) = asset_bounds(asset);
    let cam = Camera::from_orbit(center, radius, 35.0, 20.0, 42.0);
    let mut canvas = Canvas::new(size, size, BG);

    // 1. Clay base mesh.
    for tri in asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < pos.len() && b < pos.len() && c < pos.len() {
            canvas.draw_triangle_lit(&cam, [pos[a], pos[b], pos[c]], CLAY, LIGHT_DIR);
        }
    }

    // 2. Wireframe ColliderIR hulls + collision overhang metric.
    let mut collision_overhang_mm = 0.0f32;
    for col in &asset.colliders {
        draw_collider_wireframe(&mut canvas, &cam, col);
        let oh = collider_overhang_m(col, bmin, bmax) * 1000.0;
        if oh > collision_overhang_mm {
            collision_overhang_mm = oh;
        }
    }

    // 3. Socket RGB triads, axis alignment, and kinematic sweep-envelope cones.
    let triad_len = (radius * 0.22).max(0.04);
    let mut max_axis_align_deg = 0.0f32;
    let mut total_sweep_clip_cm3 = 0.0f64;
    let mut sweep_socket_count = 0usize;
    let mut socket_rows = Vec::with_capacity(asset.sockets.len());

    for sock in &asset.sockets {
        let (origin, basis, _) = resolve_socket_world(asset, sock);
        canvas.draw_axis_triad(&cam, origin, basis, triad_len);
        let align_deg = axis_alignment_deviation_deg(basis);
        if align_deg > max_axis_align_deg {
            max_axis_align_deg = align_deg;
        }

        let mut clip_cm3 = 0.0f64;
        if let Some(env) = &sock.sweep_envelope {
            sweep_socket_count += 1;
            clip_cm3 = sweep_clipping_volume_cm3(asset, origin, basis, env);
            total_sweep_clip_cm3 += clip_cm3;
            let cone_col = if clip_cm3 > 0.01 { SWEEP_CLIP } else { SWEEP_OK };
            draw_sweep_envelope(&mut canvas, &cam, origin, basis, env, cone_col);
        }

        if let Some(sp) = cam.project(origin, size, size) {
            let lim = size as f32;
            if sp.x.is_finite()
                && sp.y.is_finite()
                && sp.x >= -128.0
                && sp.x <= lim + 128.0
                && sp.y >= -128.0
                && sp.y <= lim + 128.0
            {
                let lx = (dmath::round(sp.x) as i32).saturating_add(4);
                let ly = (dmath::round(sp.y) as i32).saturating_sub(6);
                let short: String = sock.name.chars().take(12).collect();
                canvas.draw_label_badge(lx, ly, &short, [245, 245, 255, 255], [10, 12, 18, 200]);
            }
        }

        socket_rows.push(Json::obj([
            ("name", Json::from(sock.name.as_str())),
            ("axis_alignment_deg", Json::from(align_deg)),
            ("has_sweep_envelope", Json::from(sock.sweep_envelope.is_some())),
            ("sweep_clipping_volume_cm3", Json::from(clip_cm3)),
        ]));
    }

    canvas.draw_label_badge(6, 6, "PASS 7: SOCKETS & SWEEP", [245, 225, 130, 255], [12, 14, 20, 220]);

    let metrics = Json::obj([
        ("pass", Json::from("socket_sweep")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("collider_count", Json::from(asset.colliders.len())),
        ("socket_count", Json::from(asset.sockets.len())),
        ("sweep_socket_count", Json::from(sweep_socket_count)),
        ("collision_overhang_mm", Json::from(collision_overhang_mm)),
        ("socket_axis_alignment_deg", Json::from(max_axis_align_deg)),
        ("sweep_clipping_volume_cm3", Json::from(total_sweep_clip_cm3)),
        ("sockets", Json::Arr(socket_rows)),
    ]);

    SightPassOutput::from_canvas("socket_sweep", &canvas, metrics)
}

fn draw_collider_wireframe(canvas: &mut Canvas, cam: &Camera, col: &ColliderIR) {
    match col {
        ColliderIR::Aabb { min, max } => {
            let corners = [
                [min[0], min[1], min[2]],
                [max[0], min[1], min[2]],
                [max[0], max[1], min[2]],
                [min[0], max[1], min[2]],
                [min[0], min[1], max[2]],
                [max[0], min[1], max[2]],
                [max[0], max[1], max[2]],
                [min[0], max[1], max[2]],
            ];
            let edges = [
                (0, 1), (1, 2), (2, 3), (3, 0),
                (4, 5), (5, 6), (6, 7), (7, 4),
                (0, 4), (1, 5), (2, 6), (3, 7),
            ];
            for (u, v) in edges {
                canvas.draw_line_3d(cam, corners[u], corners[v], COLLIDER_CYAN, false, 0.0);
            }
        }
        ColliderIR::Capsule { a, b, radius } => {
            let axis = math3::normalize(math3::sub(*b, *a));
            let ax = if math3::dot(axis, axis) < 0.5 { [0.0, 1.0, 0.0] } else { axis };
            let u = math3::perpendicular(ax);
            let v = math3::normalize(math3::cross(ax, u));
            let segs = 12usize;
            for i in 0..segs {
                let th0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                let th1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                let (s0, c0) = dmath::sin_cos(th0);
                let (s1, c1) = dmath::sin_cos(th1);
                let off0 = math3::scale(math3::add(math3::scale(u, c0), math3::scale(v, s0)), *radius);
                let off1 = math3::scale(math3::add(math3::scale(u, c1), math3::scale(v, s1)), *radius);
                canvas.draw_line_3d(cam, math3::add(*a, off0), math3::add(*a, off1), COLLIDER_CYAN, false, 0.0);
                canvas.draw_line_3d(cam, math3::add(*b, off0), math3::add(*b, off1), COLLIDER_CYAN, false, 0.0);
                if i % 3 == 0 {
                    canvas.draw_line_3d(cam, math3::add(*a, off0), math3::add(*b, off0), COLLIDER_CYAN, false, 0.0);
                }
            }
        }
        ColliderIR::ConvexHull { points, indices } | ColliderIR::TriangleMesh { positions: points, indices } => {
            for tri in indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if i0 < points.len() && i1 < points.len() && i2 < points.len() {
                    canvas.draw_line_3d(cam, points[i0], points[i1], COLLIDER_CYAN, false, 0.0);
                    canvas.draw_line_3d(cam, points[i1], points[i2], COLLIDER_CYAN, false, 0.0);
                    canvas.draw_line_3d(cam, points[i2], points[i0], COLLIDER_CYAN, false, 0.0);
                }
            }
        }
    }
}

fn collider_overhang_m(col: &ColliderIR, bmin: [f32; 3], bmax: [f32; 3]) -> f32 {
    let point_overhang = |p: [f32; 3]| -> f32 {
        let dx = (bmin[0] - p[0]).max(p[0] - bmax[0]).max(0.0);
        let dy = (bmin[1] - p[1]).max(p[1] - bmax[1]).max(0.0);
        let dz = (bmin[2] - p[2]).max(p[2] - bmax[2]).max(0.0);
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    match col {
        ColliderIR::Aabb { min, max } => {
            let mut oh = 0.0f32;
            for k in 0..3 {
                oh = oh.max((bmin[k] - min[k]).max(0.0)).max((max[k] - bmax[k]).max(0.0));
            }
            oh
        }
        ColliderIR::Capsule { a, b, radius } => {
            let r = radius.max(0.0);
            let mut oh = 0.0f32;
            for p in [*a, *b] {
                for k in 0..3 {
                    oh = oh.max((bmin[k] - (p[k] - r)).max(0.0)).max(((p[k] + r) - bmax[k]).max(0.0));
                }
            }
            oh
        }
        ColliderIR::ConvexHull { points, .. } | ColliderIR::TriangleMesh { positions: points, .. } => {
            points.iter().copied().map(point_overhang).fold(0.0f32, f32::max)
        }
    }
}

/// Angular deviation (deg) of socket's +Y and +Z axes from nearest world cardinal axes.
fn axis_alignment_deviation_deg(basis: [[f32; 3]; 3]) -> f32 {
    let cardinals = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut worst = 0.0f32;
    for axis in [basis[1], basis[2]] {
        let u = math3::normalize(axis);
        let best_dot = cardinals
            .iter()
            .map(|&c| math3::dot(u, c).abs().clamp(0.0, 1.0))
            .fold(0.0f32, f32::max);
        let deg = dmath::acos(best_dot).to_degrees();
        if deg > worst {
            worst = deg;
        }
    }
    worst
}

/// Evaluates direction on a socket's local hemisphere for `(yaw_deg, pitch_deg)` around local `+Z`.
fn sweep_dir(basis: [[f32; 3]; 3], yaw_deg: f32, pitch_deg: f32) -> [f32; 3] {
    let (sy, cy) = dmath::sin_cos(yaw_deg.to_radians());
    let (sp, cp) = dmath::sin_cos(pitch_deg.to_radians());
    let lx = cp * sy;
    let ly = sp;
    let lz = cp * cy;
    math3::normalize(math3::add(
        math3::add(math3::scale(basis[0], lx), math3::scale(basis[1], ly)),
        math3::scale(basis[2], lz),
    ))
}

fn draw_sweep_envelope(
    canvas: &mut Canvas,
    cam: &Camera,
    origin: [f32; 3],
    basis: [[f32; 3]; 3],
    env: &SweepEnvelope,
    color: Rgba8,
) {
    let r = env.swept_radius_m.max(0.01);
    let y0 = env.yaw_deg[0].min(env.yaw_deg[1]);
    let y1 = env.yaw_deg[0].max(env.yaw_deg[1]).max(y0 + 10.0);
    let p0 = env.pitch_deg[0].min(env.pitch_deg[1]);
    let p1 = env.pitch_deg[0].max(env.pitch_deg[1]).max(p0 + 10.0);
    let steps = 6usize;

    // Fan triangles across the yaw-pitch arc boundary.
    let mut ring = Vec::with_capacity(steps * 4);
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        ring.push(math3::add(origin, math3::scale(sweep_dir(basis, y0 + (y1 - y0) * t, p0), r)));
    }
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        ring.push(math3::add(origin, math3::scale(sweep_dir(basis, y1, p0 + (p1 - p0) * t), r)));
    }
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        ring.push(math3::add(origin, math3::scale(sweep_dir(basis, y1 - (y1 - y0) * t, p1), r)));
    }
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        ring.push(math3::add(origin, math3::scale(sweep_dir(basis, y0, p1 - (p1 - p0) * t), r)));
    }
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        canvas.draw_triangle_xray(cam, [origin, a, b], color);
        canvas.draw_line_3d(cam, a, b, [color[0], color[1], color[2], 210], false, 0.0);
    }
}

/// Deterministic spherical-sector quadrature estimating volume (cm³) of `SweepEnvelope` that clips
/// inside the asset mesh.
fn sweep_clipping_volume_cm3(
    asset: &AssetIR,
    origin: [f32; 3],
    basis: [[f32; 3]; 3],
    env: &SweepEnvelope,
) -> f64 {
    let r_max = env.swept_radius_m.max(0.0);
    if r_max <= 1e-5 || asset.geometry.indices.len() < 3 {
        return 0.0;
    }
    let y0 = env.yaw_deg[0].min(env.yaw_deg[1]);
    let y1 = env.yaw_deg[0].max(env.yaw_deg[1]);
    let p0 = env.pitch_deg[0].min(env.pitch_deg[1]);
    let p1 = env.pitch_deg[0].max(env.pitch_deg[1]);
    let dy_rad = f64::from((y1 - y0).max(5.0).to_radians());
    let dp_rad = f64::from((p1 - p0).max(5.0).to_radians());

    const NR: usize = 5;
    const NY: usize = 6;
    const NP: usize = 6;
    let dr = f64::from(r_max) / NR as f64;
    let mut vol_m3 = 0.0f64;

    for ir in 0..NR {
        let r = (ir as f64 + 0.5) * dr;
        for ip in 0..NP {
            let tp = (ip as f32 + 0.5) / NP as f32;
            let pitch = p0 + (p1 - p0).max(5.0) * tp;
            let cos_p = f64::from(dmath::cos(pitch.to_radians())).abs();
            let d_vol = r * r * cos_p * dr * (dy_rad / NY as f64) * (dp_rad / NP as f64);
            for iy in 0..NY {
                let ty = (iy as f32 + 0.5) / NY as f32;
                let yaw = y0 + (y1 - y0).max(5.0) * ty;
                let dir = sweep_dir(basis, yaw, pitch);
                let sample = math3::add(origin, math3::scale(dir, r as f32));
                if point_inside_mesh(sample, &asset.geometry.positions, &asset.geometry.indices) {
                    vol_m3 += d_vol;
                }
            }
        }
    }
    vol_m3 * 1_000_000.0 // m³ -> cm³
}
