//! Socket transform resolution, mirror symmetry, and hull/triangle clearance audit pass.

use std::collections::BTreeMap;

use specula_anim::math::{self as amath, Affine};
use specula_model::math3;

use crate::audit::topo_geom::push_finding;
use crate::audit::{
    AuditCategory, AuditFinding, AuditProfile, AuditSeverity, GeometryAudit, SocketAudit,
    SocketAuditEntry, SocketSymmetryPair, SpatialAudit,
};
use crate::ir::{canon_quat, AssetIR, GeometryIR, SkeletonIR};

/// Exact 3D point-to-triangle closest point (Ericson, Real-Time Collision Detection §5.1.5).
fn closest_point_on_triangle(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ab = math3::sub(b, a);
    let ac = math3::sub(c, a);
    let ap = math3::sub(p, a);
    let d1 = math3::dot(ab, ap);
    let d2 = math3::dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = math3::sub(p, b);
    let d3 = math3::dot(ab, bp);
    let d4 = math3::dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-20);
        return math3::add(a, math3::scale(ab, v));
    }
    let cp = math3::sub(p, c);
    let d5 = math3::dot(ab, cp);
    let d6 = math3::dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-20);
        return math3::add(a, math3::scale(ac, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20);
        return math3::add(b, math3::scale(math3::sub(c, b), w));
    }
    let denom = 1.0 / (va + vb + vc).max(1e-20);
    let v = vb * denom;
    let w = vc * denom;
    math3::add(a, math3::add(math3::scale(ab, v), math3::scale(ac, w)))
}

fn aabb_signed_distance(p: [f32; 3], min: [f32; 3], max: [f32; 3]) -> f32 {
    let mut outside_d2 = 0.0f32;
    let mut inside_min = f32::INFINITY;
    for k in 0..3 {
        if p[k] < min[k] {
            let d = min[k] - p[k];
            outside_d2 += d * d;
        } else if p[k] > max[k] {
            let d = p[k] - max[k];
            outside_d2 += d * d;
        } else {
            inside_min = inside_min.min(p[k] - min[k]).min(max[k] - p[k]);
        }
    }
    if outside_d2 > 0.0 {
        outside_d2.sqrt()
    } else if inside_min.is_finite() {
        -inside_min
    } else {
        0.0
    }
}

fn ray_hits_triangle(orig: [f64; 3], dir: [f64; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> bool {
    let a = [f64::from(a[0]), f64::from(a[1]), f64::from(a[2])];
    let e1 = [f64::from(b[0]) - a[0], f64::from(b[1]) - a[1], f64::from(b[2]) - a[2]];
    let e2 = [f64::from(c[0]) - a[0], f64::from(c[1]) - a[1], f64::from(c[2]) - a[2]];
    let h = [
        dir[1] * e2[2] - dir[2] * e2[1],
        dir[2] * e2[0] - dir[0] * e2[2],
        dir[0] * e2[1] - dir[1] * e2[0],
    ];
    let det = e1[0] * h[0] + e1[1] * h[1] + e1[2] * h[2];
    if det.abs() < 1e-12 {
        return false;
    }
    let inv = 1.0 / det;
    let s = [orig[0] - a[0], orig[1] - a[1], orig[2] - a[2]];
    let u = inv * (s[0] * h[0] + s[1] * h[1] + s[2] * h[2]);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = [
        s[1] * e1[2] - s[2] * e1[1],
        s[2] * e1[0] - s[0] * e1[2],
        s[0] * e1[1] - s[1] * e1[0],
    ];
    let v = inv * (dir[0] * q[0] + dir[1] * q[1] + dir[2] * q[2]);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = inv * (e2[0] * q[0] + e2[1] * q[1] + e2[2] * q[2]);
    t > 1e-9
}

fn point_inside_watertight_mesh(p: [f32; 3], geom: &GeometryIR) -> bool {
    const DIRS: [[f64; 3]; 3] = [
        [1.0, 0.137_193, 0.293_741],
        [-0.311_729, 1.0, 0.173_917],
        [0.219_403, -0.271_828, 1.0],
    ];
    let orig = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
    let mut inside_votes = 0u32;
    for dir in DIRS {
        let mut hits = 0u32;
        for &[ia, ib, ic] in geom.indices.as_chunks::<3>().0 {
            let (a, b, c) = (ia as usize, ib as usize, ic as usize);
            if a < geom.positions.len()
                && b < geom.positions.len()
                && c < geom.positions.len()
                && ray_hits_triangle(orig, dir, geom.positions[a], geom.positions[b], geom.positions[c])
            {
                hits += 1;
            }
        }
        if hits % 2 == 1 {
            inside_votes += 1;
        }
    }
    inside_votes >= 2
}

fn split_side_suffix(name: &str) -> Option<(String, bool)> {
    for (suf, is_left) in [("_L", true), ("_R", false), ("_l", true), ("_r", false), (".L", true), (".R", false)] {
        if let Some(base) = name.strip_suffix(suf) {
            return Some((base.to_owned(), is_left));
        }
    }
    None
}

fn mirror_quat_x(q: [f32; 4]) -> [f32; 4] {
    canon_quat([q[0], -q[1], -q[2], q[3]])
}

pub(crate) fn check_sockets(
    asset: &AssetIR,
    geom_audit: &GeometryAudit,
    spatial: &SpatialAudit,
    profile: &AuditProfile,
    findings: &mut Vec<AuditFinding>,
) -> SocketAudit {
    let geom = &asset.geometry;
    let has_mesh = geom.triangle_count() > 0 && geom.aabb().is_some();
    let world_bones: Vec<Affine> = asset
        .skeleton
        .as_ref()
        .map(SkeletonIR::world_transforms)
        .unwrap_or_default();

    let mut entries = Vec::with_capacity(asset.sockets.len());
    for socket in &asset.sockets {
        let local_rot = canon_quat(amath::qnorm(socket.rotation));
        let (world_pos, world_rot, parent_resolved) = match (&socket.parent_joint, &asset.skeleton) {
            (Some(parent_name), Some(skel)) => match skel.find(parent_name) {
                Some(idx) => {
                    let local_aff = socket.local_transform().to_affine();
                    let w_aff = amath::compose(&world_bones[idx], &local_aff);
                    (w_aff.t, canon_quat(amath::rotation_of(&w_aff)), true)
                }
                None => {
                    push_finding(
                        findings,
                        AuditCategory::Sockets,
                        AuditSeverity::Error,
                        "socket_missing_parent_joint",
                        socket.name.clone(),
                        format!("parent joint '{parent_name}' not found in skeleton"),
                    );
                    (socket.position, local_rot, false)
                }
            },
            (Some(parent_name), None) => {
                push_finding(
                    findings,
                    AuditCategory::Sockets,
                    AuditSeverity::Error,
                    "socket_missing_parent_joint",
                    socket.name.clone(),
                    format!("parent joint '{parent_name}' referenced without a skeleton"),
                );
                (socket.position, local_rot, false)
            }
            (None, _) => (socket.position, local_rot, true),
        };

        let (aabb_signed_distance_m, nearest_triangle_distance_m, signed_clearance_m) = if has_mesh
            && world_pos.iter().all(|v| v.is_finite())
        {
            let aabb_sd = aabb_signed_distance(world_pos, spatial.aabb_min, spatial.aabb_max);
            let mut best_d2 = f32::INFINITY;
            let mut best_closest = [0.0; 3];
            let mut best_normal = [0.0, 1.0, 0.0];
            for &[ia, ib, ic] in geom.indices.as_chunks::<3>().0 {
                let (a, b, c) = (ia as usize, ib as usize, ic as usize);
                if a >= geom.positions.len() || b >= geom.positions.len() || c >= geom.positions.len() {
                    continue;
                }
                let (pa, pb, pc) = (geom.positions[a], geom.positions[b], geom.positions[c]);
                if !pa.iter().chain(&pb).chain(&pc).all(|v| v.is_finite()) {
                    continue;
                }
                let cp = closest_point_on_triangle(world_pos, pa, pb, pc);
                let diff = math3::sub(world_pos, cp);
                let d2 = math3::dot(diff, diff);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_closest = cp;
                    best_normal = math3::normalize(math3::tri_normal(pa, pb, pc));
                }
            }
            let dist = if best_d2.is_finite() { best_d2.sqrt() } else { 0.0 };
            let inside = if aabb_sd < 0.0 {
                if geom_audit.is_watertight {
                    point_inside_watertight_mesh(world_pos, geom)
                } else {
                    math3::dot(math3::sub(world_pos, best_closest), best_normal) < -1e-6
                }
            } else {
                false
            };
            let signed = if inside { -dist } else { dist };
            (aabb_sd, dist, signed)
        } else {
            (0.0, 0.0, 0.0)
        };

        let clip_depth_mm = (-signed_clearance_m).max(0.0) * 1000.0;
        let is_clipping = clip_depth_mm > profile.max_socket_clip_mm;
        if is_clipping {
            push_finding(
                findings,
                AuditCategory::Sockets,
                AuditSeverity::Error,
                "socket_clipping",
                socket.name.clone(),
                format!(
                    "socket penetrates hull by {clip_depth_mm:.2} mm (limit {:.2} mm)",
                    profile.max_socket_clip_mm
                ),
            );
        }

        entries.push(SocketAuditEntry {
            name: socket.name.clone(),
            parent_joint: socket.parent_joint.clone(),
            parent_resolved,
            local_position: socket.position,
            local_rotation: local_rot,
            world_position: world_pos,
            world_rotation: world_rot,
            radius_m: socket.radius_m,
            aabb_signed_distance_m,
            nearest_triangle_distance_m,
            signed_clearance_m,
            clip_depth_mm,
            is_clipping,
        });
    }

    let mut by_base: BTreeMap<String, (Option<usize>, Option<usize>)> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        if let Some((base, is_left)) = split_side_suffix(&e.name) {
            let slot = by_base.entry(base).or_insert((None, None));
            if is_left {
                slot.0 = Some(i);
            } else {
                slot.1 = Some(i);
            }
        }
    }

    let mut symmetry_pairs = Vec::new();
    for (base, (l_opt, r_opt)) in by_base {
        match (l_opt, r_opt) {
            (Some(li), Some(ri)) => {
                let l = &entries[li];
                let r = &entries[ri];
                let exp_pos = [-l.world_position[0], l.world_position[1], l.world_position[2]];
                let pos_finite = l.world_position.iter().all(|v| v.is_finite())
                    && r.world_position.iter().all(|v| v.is_finite());
                let pos_delta_mm = if pos_finite {
                    math3::length(math3::sub(r.world_position, exp_pos)) * 1000.0
                } else {
                    f32::NAN
                };
                let exp_rot = mirror_quat_x(l.world_rotation);
                let q_diff = amath::qmul(amath::qconj(exp_rot), r.world_rotation);
                let rot_finite = l.world_rotation.iter().all(|v| v.is_finite())
                    && r.world_rotation.iter().all(|v| v.is_finite());
                let rot_delta_deg = if rot_finite { amath::qangle_deg(q_diff) } else { f32::NAN };
                let pos_bad = !pos_delta_mm.is_finite() || pos_delta_mm > profile.symmetry_pos_mm;
                let rot_bad = !rot_delta_deg.is_finite() || rot_delta_deg > profile.symmetry_rot_deg;
                let within_tolerance = !pos_bad && !rot_bad;
                if pos_bad {
                    let msg = if pos_delta_mm.is_finite() {
                        format!(
                            "mirror position delta {pos_delta_mm:.2} mm exceeds tolerance {:.2} mm",
                            profile.symmetry_pos_mm
                        )
                    } else {
                        "non-finite socket position in mirror symmetry check".to_owned()
                    };
                    push_finding(
                        findings,
                        AuditCategory::Sockets,
                        AuditSeverity::Error,
                        "socket_asymmetry_pos",
                        format!("{}/{}", l.name, r.name),
                        msg,
                    );
                }
                if rot_bad {
                    let msg = if rot_delta_deg.is_finite() {
                        format!(
                            "mirror rotation delta {rot_delta_deg:.2} deg exceeds tolerance {:.2} deg",
                            profile.symmetry_rot_deg
                        )
                    } else {
                        "non-finite socket rotation in mirror symmetry check".to_owned()
                    };
                    push_finding(
                        findings,
                        AuditCategory::Sockets,
                        AuditSeverity::Error,
                        "socket_asymmetry_rot",
                        format!("{}/{}", l.name, r.name),
                        msg,
                    );
                }
                symmetry_pairs.push(SocketSymmetryPair {
                    base_name: base,
                    left_socket: l.name.clone(),
                    right_socket: r.name.clone(),
                    pos_delta_mm,
                    rot_delta_deg,
                    within_tolerance,
                });
            }
            (Some(idx), None) | (None, Some(idx)) => {
                let solo = &entries[idx];
                push_finding(
                    findings,
                    AuditCategory::Sockets,
                    AuditSeverity::Warning,
                    "socket_unpaired_symmetry",
                    solo.name.clone(),
                    format!("sided socket '{}' has no mirror counterpart for base '{base}'", solo.name),
                );
            }
            (None, None) => {}
        }
    }

    SocketAudit { socket_count: entries.len(), entries, symmetry_pairs }
}
