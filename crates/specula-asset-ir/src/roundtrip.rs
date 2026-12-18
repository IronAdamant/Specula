//! Deterministic round-trip fidelity comparator (`RoundTripDiff` & `FormatTolerance`)
//! verifying `AssetIR` vs `AssetIR'` across export/import or conversion pipelines.

use std::collections::BTreeMap;

use specula_anim::math as amath;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::ir::{AssetIR, SocketIR};

/// Numeric drift tolerances for a specific format or pipeline round-trip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormatTolerance {
    pub max_vertex_count_delta: usize,
    pub max_triangle_count_delta: usize,
    pub max_aabb_drift_m: f32,
    pub max_position_drift_m: f32,
    pub max_normal_angle_deg: f32,
    pub max_uv_drift: f32,
    pub max_socket_pos_drift_mm: f32,
    pub max_socket_rot_drift_deg: f32,
    pub max_skin_weight_sum_drift: f32,
    pub require_exact_submesh_count: bool,
    pub require_exact_socket_names: bool,
}

impl Default for FormatTolerance {
    fn default() -> Self {
        FormatTolerance::strict()
    }
}

impl FormatTolerance {
    /// Tight tolerances for full-precision binary or in-memory round-trips.
    pub fn strict() -> Self {
        FormatTolerance {
            max_vertex_count_delta: 0,
            max_triangle_count_delta: 0,
            max_aabb_drift_m: 1e-4,
            max_position_drift_m: 1e-4,
            max_normal_angle_deg: 0.5,
            max_uv_drift: 1e-4,
            max_socket_pos_drift_mm: 0.5,
            max_socket_rot_drift_deg: 0.25,
            max_skin_weight_sum_drift: 1e-2,
            require_exact_submesh_count: true,
            require_exact_socket_names: true,
        }
    }

    /// Relaxed tolerances appropriate for 16-bit half-float / snorm-packed vertex formats.
    pub fn quantized() -> Self {
        FormatTolerance {
            max_vertex_count_delta: 0,
            max_triangle_count_delta: 0,
            max_aabb_drift_m: 2e-3,
            max_position_drift_m: 2e-3,
            max_normal_angle_deg: 2.0,
            max_uv_drift: 2e-3,
            max_socket_pos_drift_mm: 1.5,
            max_socket_rot_drift_deg: 1.0,
            max_skin_weight_sum_drift: 2e-2,
            require_exact_submesh_count: true,
            require_exact_socket_names: true,
        }
    }
}

/// Structured pass/fail comparison of two [`AssetIR`] snapshots (`source` vs `target`).
#[derive(Clone, Debug, PartialEq)]
pub struct RoundTripDiff {
    pub passed: bool,
    pub source_hash: String,
    pub target_hash: String,
    pub vertex_count_source: usize,
    pub vertex_count_target: usize,
    pub vertex_count_delta: usize,
    pub triangle_count_source: usize,
    pub triangle_count_target: usize,
    pub triangle_count_delta: usize,
    pub submesh_count_source: usize,
    pub submesh_count_target: usize,
    pub aabb_drift_m: f32,
    pub max_position_drift_m: Option<f32>,
    pub max_normal_angle_deg: Option<f32>,
    pub max_uv_drift: Option<f32>,
    pub max_socket_pos_drift_mm: f32,
    pub max_socket_rot_drift_deg: f32,
    pub missing_sockets: Vec<String>,
    pub extra_sockets: Vec<String>,
    pub max_skin_weight_sum_drift: f32,
    pub failures: Vec<String>,
}

impl RoundTripDiff {
    /// Compares `source` against `target` under `tol` using strictly deterministic arithmetic.
    pub fn compare(source: &AssetIR, target: &AssetIR, tol: &FormatTolerance) -> RoundTripDiff {
        let mut failures = Vec::new();

        let vertex_count_source = source.geometry.vertex_count();
        let vertex_count_target = target.geometry.vertex_count();
        let vertex_count_delta = vertex_count_source.abs_diff(vertex_count_target);
        if vertex_count_delta > tol.max_vertex_count_delta {
            failures.push(format!(
                "vertex_count_delta {vertex_count_delta} ({vertex_count_source} -> {vertex_count_target}) exceeds {}",
                tol.max_vertex_count_delta
            ));
        }

        let triangle_count_source = source.geometry.triangle_count();
        let triangle_count_target = target.geometry.triangle_count();
        let triangle_count_delta = triangle_count_source.abs_diff(triangle_count_target);
        if triangle_count_delta > tol.max_triangle_count_delta {
            failures.push(format!(
                "triangle_count_delta {triangle_count_delta} ({triangle_count_source} -> {triangle_count_target}) exceeds {}",
                tol.max_triangle_count_delta
            ));
        }

        let submesh_count_source = source.geometry.submeshes.len();
        let submesh_count_target = target.geometry.submeshes.len();
        if tol.require_exact_submesh_count && submesh_count_source != submesh_count_target {
            failures.push(format!(
                "submesh_count mismatch ({submesh_count_source} -> {submesh_count_target})"
            ));
        }

        let aabb_drift_m = match (source.geometry.aabb(), target.geometry.aabb()) {
            (Some((smin, smax)), Some((tmin, tmax))) => {
                let mut d = 0.0f32;
                for k in 0..3 {
                    d = d.max((smin[k] - tmin[k]).abs()).max((smax[k] - tmax[k]).abs());
                }
                d
            }
            (None, None) => 0.0,
            _ => f32::INFINITY,
        };
        if !aabb_drift_m.is_finite() || aabb_drift_m > tol.max_aabb_drift_m {
            failures.push(format!(
                "aabb_drift_m {aabb_drift_m:.6} exceeds {:.6}",
                tol.max_aabb_drift_m
            ));
        }

        let same_vcount = vertex_count_source == vertex_count_target;
        let max_position_drift_m = if same_vcount {
            let mut max_d = 0.0f32;
            for (&a, &b) in source.geometry.positions.iter().zip(&target.geometry.positions) {
                let d = math3::length(math3::sub(a, b));
                if !d.is_finite() || d > max_d {
                    max_d = d;
                }
            }
            if !max_d.is_finite() || max_d > tol.max_position_drift_m {
                failures.push(format!(
                    "max_position_drift_m {max_d:.6} exceeds {:.6}",
                    tol.max_position_drift_m
                ));
            }
            Some(max_d)
        } else {
            None
        };

        let max_normal_angle_deg = if same_vcount
            && source.geometry.normals.len() == vertex_count_source
            && target.geometry.normals.len() == vertex_count_target
        {
            let mut max_deg = 0.0f32;
            for (&na, &nb) in source.geometry.normals.iter().zip(&target.geometry.normals) {
                let ua = math3::normalize(na);
                let ub = math3::normalize(nb);
                let dot = math3::dot(ua, ub).clamp(-1.0, 1.0);
                let deg = dmath::acos(dot).to_degrees();
                if !deg.is_finite() || deg > max_deg {
                    max_deg = deg;
                }
            }
            if !max_deg.is_finite() || max_deg > tol.max_normal_angle_deg {
                failures.push(format!(
                    "max_normal_angle_deg {max_deg:.4} exceeds {:.4}",
                    tol.max_normal_angle_deg
                ));
            }
            Some(max_deg)
        } else {
            None
        };

        let shared_uv_channels =
            source.geometry.uv_channels.len().min(target.geometry.uv_channels.len());
        let max_uv_drift = if same_vcount && shared_uv_channels > 0 {
            let mut max_u = 0.0f32;
            for ci in 0..shared_uv_channels {
                for (&ua, &ub) in source.geometry.uv_channels[ci]
                    .iter()
                    .zip(&target.geometry.uv_channels[ci])
                {
                    let du = ua[0] - ub[0];
                    let dv = ua[1] - ub[1];
                    let d = (du * du + dv * dv).sqrt();
                    if !d.is_finite() || d > max_u {
                        max_u = d;
                    }
                }
            }
            if !max_u.is_finite() || max_u > tol.max_uv_drift {
                failures.push(format!("max_uv_drift {max_u:.6} exceeds {:.6}", tol.max_uv_drift));
            }
            Some(max_u)
        } else {
            None
        };

        // Socket comparison by name.
        let src_sockets: BTreeMap<&str, &SocketIR> =
            source.sockets.iter().map(|s| (s.name.as_str(), s)).collect();
        let dst_sockets: BTreeMap<&str, &SocketIR> =
            target.sockets.iter().map(|s| (s.name.as_str(), s)).collect();
        let mut missing_sockets = Vec::new();
        let mut extra_sockets = Vec::new();
        let mut max_socket_pos_drift_mm = 0.0f32;
        let mut max_socket_rot_drift_deg = 0.0f32;

        for (&name, &s_sock) in &src_sockets {
            match dst_sockets.get(name) {
                None => missing_sockets.push(name.to_owned()),
                Some(&t_sock) => {
                    let pos_mm = math3::length(math3::sub(s_sock.position, t_sock.position)) * 1000.0;
                    if !pos_mm.is_finite() || pos_mm > max_socket_pos_drift_mm {
                        max_socket_pos_drift_mm = pos_mm;
                    }
                    let q_diff = amath::qmul(
                        amath::qconj(amath::qnorm(s_sock.rotation)),
                        amath::qnorm(t_sock.rotation),
                    );
                    let rot_deg = amath::qangle_deg(q_diff);
                    if !rot_deg.is_finite() || rot_deg > max_socket_rot_drift_deg {
                        max_socket_rot_drift_deg = rot_deg;
                    }
                }
            }
        }
        for &name in dst_sockets.keys() {
            if !src_sockets.contains_key(name) {
                extra_sockets.push(name.to_owned());
            }
        }
        if tol.require_exact_socket_names && (!missing_sockets.is_empty() || !extra_sockets.is_empty()) {
            failures.push(format!(
                "socket name mismatch (missing: {missing_sockets:?}, extra: {extra_sockets:?})"
            ));
        }
        if !max_socket_pos_drift_mm.is_finite() || max_socket_pos_drift_mm > tol.max_socket_pos_drift_mm {
            failures.push(format!(
                "max_socket_pos_drift_mm {max_socket_pos_drift_mm:.4} exceeds {:.4}",
                tol.max_socket_pos_drift_mm
            ));
        }
        if !max_socket_rot_drift_deg.is_finite() || max_socket_rot_drift_deg > tol.max_socket_rot_drift_deg {
            failures.push(format!(
                "max_socket_rot_drift_deg {max_socket_rot_drift_deg:.4} exceeds {:.4}",
                tol.max_socket_rot_drift_deg
            ));
        }

        // Skin weight sum drift.
        let mut max_skin_weight_sum_drift = 0.0f32;
        match (&source.geometry.skin, &target.geometry.skin) {
            (Some(s_skin), Some(t_skin)) => {
                if s_skin.vertex_count() == t_skin.vertex_count() {
                    for v in 0..s_skin.vertex_count() {
                        let sa = s_skin.weight_sum(v).unwrap_or(0.0);
                        let sb = t_skin.weight_sum(v).unwrap_or(0.0);
                        let d = (sa - sb).abs().max((sb - 1.0).abs());
                        if !d.is_finite() || d > max_skin_weight_sum_drift {
                            max_skin_weight_sum_drift = d;
                        }
                    }
                } else {
                    for v in 0..t_skin.vertex_count() {
                        let sb = t_skin.weight_sum(v).unwrap_or(0.0);
                        let d = (sb - 1.0).abs();
                        if !d.is_finite() || d > max_skin_weight_sum_drift {
                            max_skin_weight_sum_drift = d;
                        }
                    }
                }
            }
            (Some(_), None) | (None, Some(_)) => {
                max_skin_weight_sum_drift = 1.0;
                failures.push("skinning presence changed across round-trip".to_owned());
            }
            (None, None) => {}
        }
        if !max_skin_weight_sum_drift.is_finite()
            || max_skin_weight_sum_drift > tol.max_skin_weight_sum_drift
        {
            failures.push(format!(
                "max_skin_weight_sum_drift {max_skin_weight_sum_drift:.6} exceeds {:.6}",
                tol.max_skin_weight_sum_drift
            ));
        }

        RoundTripDiff {
            passed: failures.is_empty(),
            source_hash: source.content_hash_hex(),
            target_hash: target.content_hash_hex(),
            vertex_count_source,
            vertex_count_target,
            vertex_count_delta,
            triangle_count_source,
            triangle_count_target,
            triangle_count_delta,
            submesh_count_source,
            submesh_count_target,
            aabb_drift_m,
            max_position_drift_m,
            max_normal_angle_deg,
            max_uv_drift,
            max_socket_pos_drift_mm,
            max_socket_rot_drift_deg,
            missing_sockets,
            extra_sockets,
            max_skin_weight_sum_drift,
            failures,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("passed", Json::from(self.passed)),
            ("source_hash", Json::from(self.source_hash.as_str())),
            ("target_hash", Json::from(self.target_hash.as_str())),
            ("vertex_count_source", Json::from(self.vertex_count_source)),
            ("vertex_count_target", Json::from(self.vertex_count_target)),
            ("vertex_count_delta", Json::from(self.vertex_count_delta)),
            ("triangle_count_source", Json::from(self.triangle_count_source)),
            ("triangle_count_target", Json::from(self.triangle_count_target)),
            ("triangle_count_delta", Json::from(self.triangle_count_delta)),
            ("submesh_count_source", Json::from(self.submesh_count_source)),
            ("submesh_count_target", Json::from(self.submesh_count_target)),
            ("aabb_drift_m", Json::from(self.aabb_drift_m)),
            ("max_position_drift_m", self.max_position_drift_m.map_or(Json::Null, Json::from)),
            ("max_normal_angle_deg", self.max_normal_angle_deg.map_or(Json::Null, Json::from)),
            ("max_uv_drift", self.max_uv_drift.map_or(Json::Null, Json::from)),
            ("max_socket_pos_drift_mm", Json::from(self.max_socket_pos_drift_mm)),
            ("max_socket_rot_drift_deg", Json::from(self.max_socket_rot_drift_deg)),
            (
                "missing_sockets",
                Json::arr(self.missing_sockets.iter().map(|s| Json::from(s.as_str()))),
            ),
            ("extra_sockets", Json::arr(self.extra_sockets.iter().map(|s| Json::from(s.as_str())))),
            ("max_skin_weight_sum_drift", Json::from(self.max_skin_weight_sum_drift)),
            ("failures", Json::arr(self.failures.iter().map(|f| Json::from(f.as_str())))),
        ])
    }
}
