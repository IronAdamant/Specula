//! Deterministic coordinate-system and basis conversion between Specula canonical space
//! (`RightHandedYUpMeters`: +X right, +Y up, +Z toward viewer / -Z camera forward) and
//! Creation Engine 2 (`RightHandedZUpMeters`: +X right, +Y forward, +Z up).
//!
//! # Mathematical Derivation
//!
//! The basis change matrix `C = Rx(+90°)` maps:
//! - Specula `(x, y, z) -> CE2 (x, -z, y)`
//!
//! Because `det(C) = +1` (`C ∈ SO(3)`):
//! - Right-handedness is strictly preserved.
//! - Outward CCW triangle winding and positive signed volume are strictly preserved without
//!   reversing triangle index order.
//! - Tangent bitangent handedness `T.w ∈ {-1, +1}` is strictly preserved (`C(N) × C(T) = C(N × T)`).
//! - Any rotation `R` conjugates cleanly as `R_ce2 = C * R * C^T`, whose unit quaternion is simply
//!   `[qx, -qz, qy, qw]` (exact, zero transcendental rounding loss).
//! - Any non-uniform scale `diag(sx, sy, sz)` conjugates cleanly to `diag(sx, sz, sy)`.
//! - Any column-major 4×4 inverse-bind matrix `M` transforms as `C4 * M * C4^T` (with translation
//!   scaled by `unit_scale` when targeting non-metre Bethesda NIF dialects such as FO4/Skyrim SE).

use specula_asset_ir::{canon_f32, CoordinateSystem, SocketIR};

/// Canonicalizes a 3-vector (`-0.0 -> +0.0`).
#[inline]
pub fn canon_v3(v: [f32; 3]) -> [f32; 3] {
    [canon_f32(v[0]), canon_f32(v[1]), canon_f32(v[2])]
}

/// Normalizes a quaternion to unit length and canonical hemisphere (`w >= 0`, `-0.0 -> +0.0`).
pub fn normalize_quat(q: [f32; 4]) -> [f32; 4] {
    let len2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if !len2.is_finite() || len2 <= 1e-24 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / len2.sqrt();
    let mut out = [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv];
    let flip = out[3] < 0.0
        || (out[3] == 0.0
            && (out[2] < 0.0
                || (out[2] == 0.0 && (out[1] < 0.0 || (out[1] == 0.0 && out[0] < 0.0)))));
    if flip {
        out = [-out[0], -out[1], -out[2], -out[3]];
    }
    [canon_f32(out[0]), canon_f32(out[1]), canon_f32(out[2]), canon_f32(out[3])]
}

/// Converts a 3D point from `source_space` into CE2 `+Z` up space, scaled by `unit_scale`.
#[inline]
pub fn point_to_ce2(p: [f32; 3], source_space: CoordinateSystem, unit_scale: f32) -> [f32; 3] {
    let v = match source_space {
        CoordinateSystem::RightHandedYUpMeters => [p[0], -p[2], p[1]],
        CoordinateSystem::RightHandedZUpMeters => p,
    };
    canon_v3([v[0] * unit_scale, v[1] * unit_scale, v[2] * unit_scale])
}

/// Converts a unit direction vector (normal or tangent XYZ) from `source_space` to CE2 space.
#[inline]
pub fn dir_to_ce2(v: [f32; 3], source_space: CoordinateSystem) -> [f32; 3] {
    let r = match source_space {
        CoordinateSystem::RightHandedYUpMeters => [v[0], -v[2], v[1]],
        CoordinateSystem::RightHandedZUpMeters => v,
    };
    let len2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
    if !len2.is_finite() || len2 <= 1e-24 {
        return [0.0, 0.0, 1.0];
    }
    let inv = 1.0 / len2.sqrt();
    canon_v3([r[0] * inv, r[1] * inv, r[2] * inv])
}

/// Converts a MikkTSpace tangent `[tx, ty, tz, w]` into CE2 space, preserving `w` handedness.
#[inline]
pub fn tangent_to_ce2(t: [f32; 4], source_space: CoordinateSystem) -> [f32; 4] {
    let xyz = dir_to_ce2([t[0], t[1], t[2]], source_space);
    let w = if t[3] < 0.0 { -1.0 } else { 1.0 };
    [xyz[0], xyz[1], xyz[2], w]
}

/// Converts a local rotation quaternion `[x, y, z, w]` from `source_space` to CE2 space.
#[inline]
pub fn quat_to_ce2(q: [f32; 4], source_space: CoordinateSystem) -> [f32; 4] {
    let q = normalize_quat(q);
    match source_space {
        CoordinateSystem::RightHandedYUpMeters => normalize_quat([q[0], -q[2], q[1], q[3]]),
        CoordinateSystem::RightHandedZUpMeters => q,
    }
}

/// Converts a local scale vector `[sx, sy, sz]` from `source_space` to CE2 space.
#[inline]
pub fn scale_to_ce2(s: [f32; 3], source_space: CoordinateSystem) -> [f32; 3] {
    match source_space {
        CoordinateSystem::RightHandedYUpMeters => canon_v3([s[0], s[2], s[1]]),
        CoordinateSystem::RightHandedZUpMeters => canon_v3(s),
    }
}

/// Converts a column-major 4×4 affine/inverse-bind matrix `M` into CE2 space via similarity
/// `C4 * M * C4^T`, scaling its translation column by `unit_scale`.
pub fn mat4_to_ce2(m: [f32; 16], source_space: CoordinateSystem, unit_scale: f32) -> [f32; 16] {
    if source_space == CoordinateSystem::RightHandedZUpMeters {
        let mut out = m;
        out[12] = canon_f32(out[12] * unit_scale);
        out[13] = canon_f32(out[13] * unit_scale);
        out[14] = canon_f32(out[14] * unit_scale);
        for v in &mut out {
            *v = canon_f32(*v);
        }
        return out;
    }

    // Column-major 4x4 basis change C (Rx(+90°)):
    // col 0 = [1, 0, 0, 0], col 1 = [0, 0, 1, 0], col 2 = [0, -1, 0, 0], col 3 = [0, 0, 0, 1]
    const C: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, // col 0
        0.0, 0.0, 1.0, 0.0, // col 1
        0.0, -1.0, 0.0, 0.0, // col 2
        0.0, 0.0, 0.0, 1.0, // col 3
    ];
    const CT: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, // col 0
        0.0, 0.0, -1.0, 0.0, // col 1
        0.0, 1.0, 0.0, 0.0, // col 2
        0.0, 0.0, 0.0, 1.0, // col 3
    ];

    let cm = mul_mat4_col_major(&C, &m);
    let mut out = mul_mat4_col_major(&cm, &CT);
    out[12] = canon_f32(out[12] * unit_scale);
    out[13] = canon_f32(out[13] * unit_scale);
    out[14] = canon_f32(out[14] * unit_scale);
    for v in &mut out {
        *v = canon_f32(*v);
    }
    out
}

/// Converts a [`SocketIR`] local transform `(position, rotation, uniform_scale)` into CE2 space.
pub fn socket_transform_to_ce2(
    socket: &SocketIR,
    source_space: CoordinateSystem,
    unit_scale: f32,
) -> ([f32; 3], [f32; 4], f32) {
    let pos = point_to_ce2(socket.position, source_space, unit_scale);
    let rot = quat_to_ce2(socket.rotation, source_space);
    let sc = scale_to_ce2(socket.scale, source_space);
    let uniform = canon_f32((sc[0] + sc[1] + sc[2]) / 3.0);
    (pos, rot, uniform)
}

/// Converts a unit quaternion `[x, y, z, w]` to a row-major 3×3 rotation matrix `[[f32; 3]; 3]`
/// matching Bethesda NIF `Matrix33` (`v' = R * v`, where `R[row][col]`).
pub fn quat_to_mat3_row_major(q: [f32; 4]) -> [[f32; 3]; 3] {
    let [x, y, z, w] = normalize_quat(q);
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;

    [
        canon_v3([1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy)]),
        canon_v3([2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx)]),
        canon_v3([2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy)]),
    ]
}

/// Column-major 4×4 matrix multiplication `A * B`.
pub(crate) fn mul_mat4_col_major(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = canon_f32(sum);
        }
    }
    out
}

/// Exact inverse helpers compiled strictly in `#[cfg(test)]` for round-trip verification.
#[cfg(test)]
pub(crate) mod inverse {
    use super::{canon_f32, canon_v3, mul_mat4_col_major, normalize_quat};
    use specula_asset_ir::CoordinateSystem;

    pub(crate) fn point_from_ce2(
        p: [f32; 3],
        target_space: CoordinateSystem,
        unit_scale: f32,
    ) -> [f32; 3] {
        let inv_scale = if unit_scale.abs() > 1e-12 { 1.0 / unit_scale } else { 1.0 };
        let scaled = [p[0] * inv_scale, p[1] * inv_scale, p[2] * inv_scale];
        match target_space {
            CoordinateSystem::RightHandedYUpMeters => canon_v3([scaled[0], scaled[2], -scaled[1]]),
            CoordinateSystem::RightHandedZUpMeters => canon_v3(scaled),
        }
    }

    pub(crate) fn dir_from_ce2(v: [f32; 3], target_space: CoordinateSystem) -> [f32; 3] {
        match target_space {
            CoordinateSystem::RightHandedYUpMeters => canon_v3([v[0], v[2], -v[1]]),
            CoordinateSystem::RightHandedZUpMeters => canon_v3(v),
        }
    }

    pub(crate) fn tangent_from_ce2(t: [f32; 4], target_space: CoordinateSystem) -> [f32; 4] {
        let xyz = dir_from_ce2([t[0], t[1], t[2]], target_space);
        [xyz[0], xyz[1], xyz[2], if t[3] < 0.0 { -1.0 } else { 1.0 }]
    }

    pub(crate) fn quat_from_ce2(q: [f32; 4], target_space: CoordinateSystem) -> [f32; 4] {
        let q = normalize_quat(q);
        match target_space {
            CoordinateSystem::RightHandedYUpMeters => normalize_quat([q[0], q[2], -q[1], q[3]]),
            CoordinateSystem::RightHandedZUpMeters => q,
        }
    }

    pub(crate) fn scale_from_ce2(s: [f32; 3], target_space: CoordinateSystem) -> [f32; 3] {
        match target_space {
            CoordinateSystem::RightHandedYUpMeters => canon_v3([s[0], s[2], s[1]]),
            CoordinateSystem::RightHandedZUpMeters => canon_v3(s),
        }
    }

    pub(crate) fn mat4_from_ce2(
        m: [f32; 16],
        target_space: CoordinateSystem,
        unit_scale: f32,
    ) -> [f32; 16] {
        let inv_scale = if unit_scale.abs() > 1e-12 { 1.0 / unit_scale } else { 1.0 };
        let mut unscaled = m;
        unscaled[12] *= inv_scale;
        unscaled[13] *= inv_scale;
        unscaled[14] *= inv_scale;
        if target_space == CoordinateSystem::RightHandedZUpMeters {
            for v in &mut unscaled {
                *v = canon_f32(*v);
            }
            return unscaled;
        }
        const C: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0, // col 0
            0.0, 0.0, 1.0, 0.0, // col 1
            0.0, -1.0, 0.0, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ];
        const CT: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0, // col 0
            0.0, 0.0, -1.0, 0.0, // col 1
            0.0, 1.0, 0.0, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ];
        let tmp = mul_mat4_col_major(&CT, &unscaled);
        mul_mat4_col_major(&tmp, &C)
    }

    /// Converts a row-major 3×3 rotation matrix back to a canonical unit quaternion `[x, y, z, w]`.
    pub(crate) fn mat3_row_major_to_quat(m: [[f32; 3]; 3]) -> [f32; 4] {
        let trace = m[0][0] + m[1][1] + m[2][2];
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
        } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
            let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
            [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
        } else if m[1][1] > m[2][2] {
            let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
            [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
        } else {
            let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
            [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
        };
        normalize_quat(q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::dmath;

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn rotate_vec_by_mat3(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
        [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ]
    }

    #[test]
    fn basis_conversion_preserves_right_handed_ccw_winding_and_roundtrips() {
        let cs = CoordinateSystem::RightHandedYUpMeters;
        // Outward +Y face of a cube in Specula Y-up space.
        let v0 = [0.0, 1.0, 0.0];
        let v1 = [0.0, 1.0, 1.0];
        let v2 = [1.0, 1.0, 0.0];

        let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
        let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
        let n_spec = cross(e1, e2);
        assert_eq!(n_spec, [0.0, 1.0, 0.0]);

        let c0 = point_to_ce2(v0, cs, 1.0);
        let c1 = point_to_ce2(v1, cs, 1.0);
        let c2 = point_to_ce2(v2, cs, 1.0);
        let ce1 = [c1[0] - c0[0], c1[1] - c0[1], c1[2] - c0[2]];
        let ce2 = [c2[0] - c0[0], c2[1] - c0[1], c2[2] - c0[2]];
        let n_ce2 = cross(ce1, ce2);
        assert_eq!(n_ce2, dir_to_ce2(n_spec, cs));
        assert_eq!(n_ce2, [0.0, 0.0, 1.0]);

        assert_eq!(inverse::point_from_ce2(c0, cs, 1.0), v0);
        assert_eq!(inverse::point_from_ce2(c1, cs, 1.0), v1);
        assert_eq!(inverse::point_from_ce2(c2, cs, 1.0), v2);
    }

    #[test]
    fn quaternion_and_mat3_transform_vectors_equivalently() {
        let cs = CoordinateSystem::RightHandedYUpMeters;
        let half = 0.37_f32;
        let (s, c) = dmath::sin_cos(half);
        let axis = [0.3_f32, 0.5, 0.8];
        let norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        let q_spec = normalize_quat([axis[0] / norm * s, axis[1] / norm * s, axis[2] / norm * s, c]);

        let q_ce2 = quat_to_ce2(q_spec, cs);
        let m_spec = quat_to_mat3_row_major(q_spec);
        let m_ce2 = quat_to_mat3_row_major(q_ce2);

        let p = [1.25_f32, -0.75, 2.5];
        let lhs = point_to_ce2(rotate_vec_by_mat3(m_spec, p), cs, 1.0);
        let rhs = rotate_vec_by_mat3(m_ce2, point_to_ce2(p, cs, 1.0));
        for k in 0..3 {
            assert!((lhs[k] - rhs[k]).abs() < 1e-5, "axis {k}: {lhs:?} vs {rhs:?}");
        }

        let q_back = inverse::quat_from_ce2(inverse::mat3_row_major_to_quat(m_ce2), cs);
        let q_dot = q_spec[0] * q_back[0] + q_spec[1] * q_back[1] + q_spec[2] * q_back[2] + q_spec[3] * q_back[3];
        assert!((q_dot.abs() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn inverse_bind_matrix_roundtrips_with_unit_scale() {
        let cs = CoordinateSystem::RightHandedYUpMeters;
        let q = normalize_quat([0.2, -0.4, 0.3, 0.8]);
        let r = quat_to_mat3_row_major(q);
        let m = [
            r[0][0], r[1][0], r[2][0], 0.0,
            r[0][1], r[1][1], r[2][1], 0.0,
            r[0][2], r[1][2], r[2][2], 0.0,
            0.4, 1.2, -0.7, 1.0,
        ];
        let ce2 = mat4_to_ce2(m, cs, 69.99125);
        let back = inverse::mat4_from_ce2(ce2, cs, 69.99125);
        for i in 0..16 {
            assert!((m[i] - back[i]).abs() < 1e-4, "m[{i}]: {} vs {}", m[i], back[i]);
        }
        // Check tangent handedness preserved.
        let t = tangent_to_ce2([1.0, 0.0, 0.0, -1.0], cs);
        assert_eq!(inverse::tangent_from_ce2(t, cs), [1.0, 0.0, 0.0, -1.0]);
        let sc = scale_to_ce2([1.0, 2.0, 3.0], cs);
        assert_eq!(inverse::scale_from_ce2(sc, cs), [1.0, 2.0, 3.0]);
        let n = dir_to_ce2([0.0, 1.0, 0.0], cs);
        assert!((dot(n, [0.0, 0.0, 1.0]) - 1.0).abs() < 1e-6);
    }
}
