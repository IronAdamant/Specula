//! Pure deterministic 3D mesh geometry helpers for `sight_nodes` modern inspection:
//! exact point-to-triangle surface distance (`mesh_surface_dist_mm`), 3-ray majority-vote
//! point-in-volume containment (`bone_inside_mesh`), and horizontal cross-section breadth probes.

use specula_model::MeshData;

/// Exact Euclidean distance from `p` to triangle `(a, b, c)` (Ericson, Real-Time Collision Detection §5.1.5).
pub(crate) fn point_triangle_dist_sq(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let sub = |u: [f64; 3], v: [f64; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let add_s = |u: [f64; 3], v: [f64; 3], s: f64| [u[0] + v[0] * s, u[1] + v[1] * s, u[2] + v[2] * s];

    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return dot(ap, ap);
    }

    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return dot(bp, bp);
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        let v = if denom.abs() > 1e-18 { d1 / denom } else { 0.0 };
        let q = add_s(a, ab, v);
        let d = sub(p, q);
        return dot(d, d);
    }

    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return dot(cp, cp);
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        let w = if denom.abs() > 1e-18 { d2 / denom } else { 0.0 };
        let q = add_s(a, ac, w);
        let d = sub(p, q);
        return dot(d, d);
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        let w = if denom.abs() > 1e-18 { (d4 - d3) / denom } else { 0.0 };
        let q = add_s(b, sub(c, b), w);
        let d = sub(p, q);
        return dot(d, d);
    }

    let sum = va + vb + vc;
    if sum.abs() <= 1e-18 {
        return dot(ap, ap).min(dot(bp, bp)).min(dot(cp, cp));
    }
    let denom = 1.0 / sum;
    let v = vb * denom;
    let w = vc * denom;
    let q = [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ];
    let d = sub(p, q);
    dot(d, d)
}

/// Exact point-to-mesh surface distance in millimetres (AABB quick-reject accelerated).
pub(crate) fn point_to_mesh_dist_mm(p: [f64; 3], mesh: &MeshData) -> f64 {
    if mesh.indices.len() < 3 || mesh.positions.is_empty() {
        return 0.0;
    }
    let mut best_sq = f64::MAX;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= mesh.positions.len() || i1 >= mesh.positions.len() || i2 >= mesh.positions.len() {
            continue;
        }
        let a = mesh.positions[i0].map(f64::from);
        let b = mesh.positions[i1].map(f64::from);
        let c = mesh.positions[i2].map(f64::from);
        // Quick triangle AABB lower-bound reject.
        let mut lb_sq = 0.0;
        for k in 0..3 {
            let lo = a[k].min(b[k]).min(c[k]);
            let hi = a[k].max(b[k]).max(c[k]);
            let d = if p[k] < lo { lo - p[k] } else if p[k] > hi { p[k] - hi } else { 0.0 };
            lb_sq += d * d;
        }
        if lb_sq >= best_sq {
            continue;
        }
        let dsq = point_triangle_dist_sq(p, a, b, c);
        if dsq < best_sq {
            best_sq = dsq;
        }
    }
    if best_sq.is_finite() {
        best_sq.sqrt() * 1000.0
    } else {
        0.0
    }
}

fn ray_hits_triangle(orig: [f64; 3], dir: [f64; 3], v0: [f64; 3], v1: [f64; 3], v2: [f64; 3]) -> bool {
    let sub = |u: [f64; 3], v: [f64; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let cross = |u: [f64; 3], v: [f64; 3]| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];

    let e1 = sub(v1, v0);
    let e2 = sub(v2, v0);
    let h = cross(dir, e2);
    let a = dot(e1, h);
    if a.abs() < 1e-12 {
        return false;
    }
    let f = 1.0 / a;
    let s = sub(orig, v0);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cross(s, e1);
    let v = f * dot(dir, q);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = f * dot(e2, q);
    t > 1e-7
}

/// Deterministic 3-ray majority-vote odd-parity point-in-mesh containment test.
/// Uses three irrational-slope unit directions (with per-triangle slab AABB quick-reject) so
/// edge/vertex grazing never flips a verdict and large meshes evaluate in microseconds.
pub(crate) fn point_inside_mesh(p: [f64; 3], mesh: &MeshData) -> bool {
    if mesh.indices.len() < 3 || mesh.positions.is_empty() {
        return false;
    }
    const RAW_DIRS: [[f64; 3]; 3] = [
        [0.918_391_42, 0.341_018_73, 0.200_463_19],
        [-0.264_182_91, 0.901_358_44, 0.343_162_87],
        [0.173_812_55, -0.300_441_12, 0.937_829_51],
    ];
    let inv_dirs: [[f64; 3]; 3] = RAW_DIRS.map(|d| [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]]);
    let mut hits = [0u32; 3];
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= mesh.positions.len() || i1 >= mesh.positions.len() || i2 >= mesh.positions.len() {
            continue;
        }
        let v0 = mesh.positions[i0].map(f64::from);
        let v1 = mesh.positions[i1].map(f64::from);
        let v2 = mesh.positions[i2].map(f64::from);
        let lo = [v0[0].min(v1[0]).min(v2[0]), v0[1].min(v1[1]).min(v2[1]), v0[2].min(v1[2]).min(v2[2])];
        let hi = [v0[0].max(v1[0]).max(v2[0]), v0[1].max(v1[1]).max(v2[1]), v0[2].max(v1[2]).max(v2[2])];
        for r in 0..3 {
            let inv = inv_dirs[r];
            let tx1 = (lo[0] - p[0]) * inv[0];
            let tx2 = (hi[0] - p[0]) * inv[0];
            let mut tmin = tx1.min(tx2);
            let mut tmax = tx1.max(tx2);
            let ty1 = (lo[1] - p[1]) * inv[1];
            let ty2 = (hi[1] - p[1]) * inv[1];
            tmin = tmin.max(ty1.min(ty2));
            tmax = tmax.min(ty1.max(ty2));
            if tmax < 0.0 || tmin > tmax {
                continue;
            }
            let tz1 = (lo[2] - p[2]) * inv[2];
            let tz2 = (hi[2] - p[2]) * inv[2];
            tmin = tmin.max(tz1.min(tz2));
            tmax = tmax.min(tz1.max(tz2));
            if tmax < 0.0 || tmin > tmax {
                continue;
            }
            if ray_hits_triangle(p, RAW_DIRS[r], v0, v1, v2) {
                hits[r] += 1;
            }
        }
    }
    let inside_votes = hits.iter().filter(|&&h| h % 2 == 1).count();
    inside_votes >= 2
}

/// Computes `[min, max]` AABB of `mesh.positions` in metres.
pub(crate) fn mesh_aabb(mesh: &MeshData) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in &mesh.positions {
        for k in 0..3 {
            let v = f64::from(p[k]);
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    if lo[0] > hi[0] {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

/// Measures the lateral (`X`) span `[min_x, max_x]` of mesh vertices within a vertical band
/// `[y - half_band, y + half_band]`, optionally restricting to vertices whose dominant skin bone
/// is in `allowed_bones` (excluding hanging arms when measuring torso breadths).
pub(crate) fn band_x_span_bones(
    mesh: &MeshData,
    y: f64,
    half_band: f64,
    max_abs_x: f64,
    allowed_bones: &[u8],
) -> Option<([f64; 3], [f64; 3])> {
    let has_skin = !allowed_bones.is_empty()
        && mesh.joints.len() == mesh.positions.len()
        && mesh.weights.len() == mesh.positions.len();
    let mut min_p: Option<[f64; 3]> = None;
    let mut max_p: Option<[f64; 3]> = None;
    for (vi, p) in mesh.positions.iter().enumerate() {
        let [x, py, z] = p.map(f64::from);
        if (py - y).abs() > half_band || x.abs() > max_abs_x {
            continue;
        }
        if has_skin {
            let mut best_k = 0usize;
            for k in 1..4 {
                if mesh.weights[vi][k] > mesh.weights[vi][best_k] {
                    best_k = k;
                }
            }
            if !allowed_bones.contains(&mesh.joints[vi][best_k]) {
                continue;
            }
        }
        if min_p.is_none_or(|m| x < m[0]) {
            min_p = Some([x, y, z]);
        }
        if max_p.is_none_or(|m| x > m[0]) {
            max_p = Some([x, y, z]);
        }
    }
    Some((max_p?, min_p?))
}

/// Measures the anteroposterior (`Z`) depth span `[min_z, max_z]` of mesh vertices near `y`.
pub(crate) fn band_z_span(mesh: &MeshData, y: f64, half_band: f64, max_abs_x: f64) -> Option<([f64; 3], [f64; 3])> {
    let mut min_p: Option<[f64; 3]> = None;
    let mut max_p: Option<[f64; 3]> = None;
    for p in &mesh.positions {
        let [x, py, z] = p.map(f64::from);
        if (py - y).abs() <= half_band && x.abs() <= max_abs_x {
            if min_p.is_none_or(|m| z < m[2]) {
                min_p = Some([0.0, y, z]);
            }
            if max_p.is_none_or(|m| z > m[2]) {
                max_p = Some([0.0, y, z]);
            }
        }
    }
    Some((max_p?, min_p?))
}

#[inline]
pub(crate) fn dist_mm(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt() * 1000.0
}
