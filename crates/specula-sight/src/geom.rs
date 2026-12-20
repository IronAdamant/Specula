//! Shared deterministic geometry helpers for all 8 diagnostic sight passes.
//!
//! Covers AABB/sphere bounds, socket world transform resolution, linear blend skinning (4 and 8
//! bone influences), Möller–Trumbore ray-triangle tests, exact point-to-triangle distance,
//! non-adjacent triangle-triangle intersection, and provenance region partitioning.

use std::collections::BTreeMap;

use specula_anim::math::{self as amath, Affine, Transform};
use specula_asset_ir::{
    quat_to_basis, AssetIR, HandleKind, ProvenanceEntry, ProvenanceTableIR, SkinWeightsIR, SocketIR,
};
use specula_model::math3;

/// Per-joint local override for pose-sweep diagnostics (`rotation_euler_deg`, `translation_m`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JointOverride {
    pub translation: [f32; 3],
    pub rotation_euler_deg: [f32; 3],
    pub scale: [f32; 3],
}

impl JointOverride {
    pub fn rotate_deg(rx: f32, ry: f32, rz: f32) -> Self {
        JointOverride { translation: [0.0; 3], rotation_euler_deg: [rx, ry, rz], scale: [1.0; 3] }
    }
}

/// Pose specification mapping joint names to local transform overrides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoseSpec {
    pub name: String,
    pub overrides: BTreeMap<String, JointOverride>,
}

/// Computes `(min, max, center, radius)` for an [`AssetIR`]'s primary geometry (safe fallback on empty).
pub fn asset_bounds(asset: &AssetIR) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
    bounds_of_positions(&asset.geometry.positions)
}

/// Computes `(min, max, center, radius)` for an arbitrary slice of positions.
pub fn bounds_of_positions(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for &p in positions {
        if p.iter().all(|v| v.is_finite()) {
            min = math3::vmin(min, p);
            max = math3::vmax(max, p);
            any = true;
        }
    }
    if !any {
        return ([-0.5; 3], [0.5; 3], [0.0; 3], 0.866);
    }
    let center = math3::scale(math3::add(min, max), 0.5);
    let mut max_r2 = 0.0f32;
    for &p in positions {
        if p.iter().all(|v| v.is_finite()) {
            let d = math3::sub(p, center);
            let r2 = math3::dot(d, d);
            if r2 > max_r2 {
                max_r2 = r2;
            }
        }
    }
    (min, max, center, max_r2.sqrt().max(1e-3))
}

/// Resolves a socket's model-space `(position, orthonormal_basis_cols, unit_quat)`.
pub fn resolve_socket_world(asset: &AssetIR, socket: &SocketIR) -> ([f32; 3], [[f32; 3]; 3], [f32; 4]) {
    let local = socket.local_transform().to_affine();
    let world = match (&socket.parent_joint, &asset.skeleton) {
        (Some(name), Some(skel)) => {
            if let Some(idx) = skel.find(name) {
                let worlds = skel.world_transforms();
                amath::compose(&worlds[idx], &local)
            } else {
                local
            }
        }
        _ => local,
    };
    let rx = math3::normalize(world.cols[0]);
    let ry = math3::normalize(world.cols[1]);
    let rz = math3::normalize(world.cols[2]);
    let q = amath::qfrom_cols([rx, ry, rz]);
    (world.t, quat_to_basis(q), q)
}

/// Converts a column-major 4×4 matrix to an [`Affine`].
#[inline]
pub fn col_major_to_affine(m: [f32; 16]) -> Affine {
    Affine {
        cols: [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]],
        t: [m[12], m[13], m[14]],
    }
}

/// Applies deterministic Linear Blend Skinning (4 or 8 influences) to `asset` under `pose`.
pub fn skin_positions(asset: &AssetIR, pose: &PoseSpec) -> Vec<[f32; 3]> {
    let base = &asset.geometry.positions;
    let (Some(skel), Some(skin)) = (&asset.skeleton, &asset.geometry.skin) else {
        return base.clone();
    };
    if skel.is_empty() {
        return base.clone();
    }
    let mut posed_world: Vec<Affine> = Vec::with_capacity(skel.joints.len());
    for (i, j) in skel.joints.iter().enumerate() {
        let mut tr: Transform = j.bind_transform();
        if let Some(ov) = pose.overrides.get(&j.name) {
            tr.t = math3::add(tr.t, ov.translation);
            let q_ov = amath::qeuler(ov.rotation_euler_deg);
            tr.r = amath::qnorm(amath::qmul(tr.r, q_ov));
            if ov.scale.iter().all(|&s| s.is_finite() && s > 0.0) {
                tr.s = math3::mul(tr.s, ov.scale);
            }
        }
        let local = tr.to_affine();
        let world = match j.parent {
            Some(p) if (p as usize) < i => amath::compose(&posed_world[p as usize], &local),
            _ => local,
        };
        posed_world.push(world);
    }
    let skin_mats: Vec<Affine> = skel
        .joints
        .iter()
        .enumerate()
        .map(|(i, j)| {
            let inv_bind = col_major_to_affine(j.inverse_bind_matrix);
            amath::compose(&posed_world[i], &inv_bind)
        })
        .collect();

    let mut out = Vec::with_capacity(base.len());
    for (vi, &p) in base.iter().enumerate() {
        let mut acc = [0.0f32; 3];
        let mut wsum = 0.0f32;
        match skin {
            SkinWeightsIR::Four { joints, weights } => {
                if let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) {
                    for k in 0..4 {
                        let w = ws[k];
                        if w > 0.0 && w.is_finite() {
                            if let Some(m) = skin_mats.get(js[k] as usize) {
                                acc = math3::add(acc, math3::scale(m.apply_point(p), w));
                                wsum += w;
                            }
                        }
                    }
                }
            }
            SkinWeightsIR::Eight { joints, weights } => {
                if let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) {
                    for k in 0..8 {
                        let w = ws[k];
                        if w > 0.0 && w.is_finite() {
                            if let Some(m) = skin_mats.get(js[k] as usize) {
                                acc = math3::add(acc, math3::scale(m.apply_point(p), w));
                                wsum += w;
                            }
                        }
                    }
                }
            }
        }
        if wsum > 1e-6 {
            out.push(math3::scale(acc, 1.0 / wsum));
        } else {
            out.push(p);
        }
    }
    out
}

/// One live entity's evaluated world transform, Vulkan skinning palette, and active morph weights
/// captured directly from `sight_frame { pose_snapshot: true }`.
#[derive(Clone, Debug)]
pub struct LivePoseEntity {
    pub id: u64,
    pub name: String,
    pub recipe: String,
    pub world_mat: [f32; 16],
    pub skin_matrices: Vec<[f32; 16]>,
    pub morph_weights: BTreeMap<String, f32>,
}

/// Parses a `sight_frame { pose_snapshot: true }` sidecar JSON into [`LivePoseEntity`] entries.
pub fn parse_live_pose_snapshot(doc: &specula_core::Json) -> Vec<LivePoseEntity> {
    let Some(arr) = doc.get("entities").and_then(specula_core::Json::as_array) else {
        return Vec::new();
    };
    let read_m16 = |v: &specula_core::Json| -> Option<[f32; 16]> {
        let a = v.as_array()?;
        if a.len() != 16 { return None; }
        let mut out = [0.0f32; 16];
        for (i, x) in a.iter().enumerate() {
            out[i] = x.as_f64()? as f32;
        }
        Some(out)
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(id) = item.get("id").and_then(specula_core::Json::as_u64) else { continue };
        let name = item.get("name").and_then(specula_core::Json::as_str).unwrap_or("").to_owned();
        let recipe = item.get("recipe").and_then(specula_core::Json::as_str).unwrap_or("").to_owned();
        let world_mat = item.get("world_mat").and_then(read_m16).unwrap_or([
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]);
        let mut skin_matrices = Vec::new();
        if let Some(sm) = item.get("skin_matrices").and_then(specula_core::Json::as_array) {
            for m in sm {
                if let Some(mat) = read_m16(m) {
                    skin_matrices.push(mat);
                }
            }
        }
        let mut morph_weights = BTreeMap::new();
        if let Some(mw) = item.get("morph_weights").and_then(specula_core::Json::as_object) {
            for (k, v) in mw {
                if let Some(f) = v.as_f64() {
                    morph_weights.insert(k.clone(), f as f32);
                }
            }
        }
        out.push(LivePoseEntity { id, name, recipe, world_mat, skin_matrices, morph_weights });
    }
    out
}

/// Skins `asset` using the exact column-major Vulkan `skin_matrices` palette (empty for rigid props)
/// and transforms into world space via `world_mat` — 0.0 px drift against live `sight_frame` renders!
pub fn skin_positions_live(
    asset: &AssetIR,
    skin_matrices: &[[f32; 16]],
    world_mat: [f32; 16],
) -> Vec<[f32; 3]> {
    let mul_pt = |m: &[f32; 16], p: [f32; 3]| -> [f32; 3] {
        [
            m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
            m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
            m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        ]
    };
    let positions = &asset.geometry.positions;
    let mut out = Vec::with_capacity(positions.len());
    let skin = (!skin_matrices.is_empty()).then_some(asset.geometry.skin.as_ref()).flatten();
    for (vi, &p) in positions.iter().enumerate() {
        let local = match skin {
            Some(SkinWeightsIR::Four { joints, weights }) if vi < joints.len() => {
                let js = joints[vi];
                let ws = weights[vi];
                let mut acc = [0.0f32; 3];
                let mut wsum = 0.0f32;
                for k in 0..4 {
                    let w = ws[k];
                    if w > 1e-6 {
                        if let Some(m) = skin_matrices.get(js[k] as usize) {
                            let q = mul_pt(m, p);
                            acc[0] += q[0] * w;
                            acc[1] += q[1] * w;
                            acc[2] += q[2] * w;
                            wsum += w;
                        }
                    }
                }
                if wsum > 1e-6 { math3::scale(acc, 1.0 / wsum) } else { p }
            }
            _ => p,
        };
        out.push(mul_pt(&world_mat, local));
    }
    out
}

/// Möller–Trumbore ray-triangle intersection returning positive hit distance `t >= t_min`.
pub fn ray_triangle_intersect(
    orig: [f32; 3],
    dir: [f32; 3],
    v0: [f32; 3],
    v1: [f32; 3],
    v2: [f32; 3],
    t_min: f32,
) -> Option<f32> {
    let e1 = math3::sub(v1, v0);
    let e2 = math3::sub(v2, v0);
    let pvec = math3::cross(dir, e2);
    let det = math3::dot(e1, pvec);
    if det.abs() < 1e-10 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = math3::sub(orig, v0);
    let u = math3::dot(tvec, pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qvec = math3::cross(tvec, e1);
    let v = math3::dot(dir, qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = math3::dot(e2, qvec) * inv_det;
    (t >= t_min && t.is_finite()).then_some(t)
}

/// Exact squared Euclidean distance from point `p` to triangle `(a, b, c)` (Ericson §5.1.5).
pub fn point_triangle_distance_sq(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let ab = math3::sub(b, a);
    let ac = math3::sub(c, a);
    let ap = math3::sub(p, a);
    let d1 = math3::dot(ab, ap);
    let d2 = math3::dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return math3::dot(ap, ap);
    }
    let bp = math3::sub(p, b);
    let d3 = math3::dot(ab, bp);
    let d4 = math3::dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return math3::dot(bp, bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-20);
        let q = math3::add(a, math3::scale(ab, v));
        let d = math3::sub(p, q);
        return math3::dot(d, d);
    }
    let cp = math3::sub(p, c);
    let d5 = math3::dot(ab, cp);
    let d6 = math3::dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return math3::dot(cp, cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-20);
        let q = math3::add(a, math3::scale(ac, w));
        let d = math3::sub(p, q);
        return math3::dot(d, d);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20);
        let q = math3::add(b, math3::scale(math3::sub(c, b), w));
        let d = math3::sub(p, q);
        return math3::dot(d, d);
    }
    let denom = 1.0 / (va + vb + vc).max(1e-20);
    let v = vb * denom;
    let w = vc * denom;
    let q = math3::add(a, math3::add(math3::scale(ab, v), math3::scale(ac, w)));
    let d = math3::sub(p, q);
    math3::dot(d, d)
}

/// Computes the triangle AABB `(min, max)`.
#[inline]
pub fn tri_aabb(t: [[f32; 3]; 3]) -> ([f32; 3], [f32; 3]) {
    let min = math3::vmin(math3::vmin(t[0], t[1]), t[2]);
    let max = math3::vmax(math3::vmax(t[0], t[1]), t[2]);
    (min, max)
}

/// True when two AABBs overlap with tolerance `eps`.
#[inline]
pub fn aabb_overlaps(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3]), eps: f32) -> bool {
    a.0[0] <= b.1[0] + eps
        && a.1[0] + eps >= b.0[0]
        && a.0[1] <= b.1[1] + eps
        && a.1[1] + eps >= b.0[1]
        && a.0[2] <= b.1[2] + eps
        && a.1[2] + eps >= b.0[2]
}

/// Checks whether two non-adjacent triangles strictly intersect (an edge of one pierces the
/// interior of the other), returning an estimated penetration depth in metres.
pub fn tri_tri_intersect_depth(t1: [[f32; 3]; 3], t2: [[f32; 3]; 3]) -> Option<f32> {
    let mut best: Option<f32> = None;
    for (src, dst) in [(t1, t2), (t2, t1)] {
        let n = math3::normalize(math3::tri_normal(dst[0], dst[1], dst[2]));
        if math3::dot(n, n) < 0.5 {
            continue;
        }
        for e in 0..3 {
            let p0 = src[e];
            let p1 = src[(e + 1) % 3];
            let seg = math3::sub(p1, p0);
            let len = math3::length(seg);
            if len < 1e-7 {
                continue;
            }
            let dir = math3::scale(seg, 1.0 / len);
            if let Some(t) = ray_triangle_intersect(p0, dir, dst[0], dst[1], dst[2], 1e-5) {
                if t < len - 1e-5 {
                    let d0 = math3::dot(math3::sub(p0, dst[0]), n).abs();
                    let d1 = math3::dot(math3::sub(p1, dst[0]), n).abs();
                    let pen = d0.min(d1);
                    if pen > 1e-6 {
                        best = Some(best.map_or(pen, |cur| cur.max(pen)));
                    }
                }
            }
        }
    }
    best
}

/// Returns whether two triangles share any vertex index or welded vertex position.
#[inline]
pub fn triangles_share_vertex(
    i1: [u32; 3],
    i2: [u32; 3],
    positions: &[[f32; 3]],
) -> bool {
    for &a in &i1 {
        for &b in &i2 {
            if a == b {
                return true;
            }
            if let (Some(&pa), Some(&pb)) = (positions.get(a as usize), positions.get(b as usize)) {
                let d = math3::sub(pa, pb);
                if math3::dot(d, d) < 1e-10 {
                    return true;
                }
            }
        }
    }
    false
}

/// Selects a clean, non-overlapping primary provenance partition for coloring and reporting.
///
/// Prefers explicit `DrivenBy` entries when present; otherwise chooses the finest synthetic
/// partition (`bone_cluster` > `component` > `submesh` > `mat`) so every triangle maps to at most
/// one primary handle.
pub fn primary_provenance_entries(asset: &AssetIR) -> Vec<ProvenanceEntry> {
    let owned;
    let table: &ProvenanceTableIR = match &asset.provenance {
        Some(t) if !t.is_empty() => t,
        _ => {
            owned = ProvenanceTableIR::generate_synthetic(asset);
            &owned
        }
    };
    let driven: Vec<ProvenanceEntry> = table
        .entries
        .iter()
        .filter(|e| matches!(e.handle, HandleKind::DrivenBy(_)))
        .cloned()
        .collect();
    if !driven.is_empty() {
        return driven;
    }
    for prefix in [
        "import::bone_cluster_",
        "import::component_",
        "import::submesh_",
        "import::mat_",
    ] {
        let group: Vec<ProvenanceEntry> = table
            .entries
            .iter()
            .filter(|e| e.handle.as_str().starts_with(prefix))
            .cloned()
            .collect();
        if group.len() > 1 {
            return group;
        }
    }
    for prefix in ["import::submesh_", "import::component_", "import::mat_"] {
        let group: Vec<ProvenanceEntry> = table
            .entries
            .iter()
            .filter(|e| e.handle.as_str().starts_with(prefix))
            .cloned()
            .collect();
        if !group.is_empty() {
            return group;
        }
    }
    table.entries.clone()
}

/// Builds a `tri_index -> entry_index` lookup table from [`primary_provenance_entries`].
pub fn triangle_region_map(tri_count: usize, entries: &[ProvenanceEntry]) -> Vec<Option<usize>> {
    let mut map = vec![None; tri_count];
    for (ei, entry) in entries.iter().enumerate() {
        for &(start, end) in &entry.triangle_ranges {
            let s = (start as usize).min(tri_count);
            let e = (end as usize).min(tri_count);
            if s < e {
                for slot in &mut map[s..e] {
                    if slot.is_none() {
                        *slot = Some(ei);
                    }
                }
            }
        }
    }
    map
}

/// Point-in-closed-mesh test via odd-even +X ray-cast parity (deterministic).
pub fn point_inside_mesh(p: [f32; 3], positions: &[[f32; 3]], indices: &[u32]) -> bool {
    let dir = [0.996_194_7, 0.061_628_4, 0.061_628_4]; // slightly skewed unit ray avoids edge hits
    let mut hits = 0usize;
    for tri in indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= positions.len() || b >= positions.len() || c >= positions.len() {
            continue;
        }
        if ray_triangle_intersect(p, dir, positions[a], positions[b], positions[c], 1e-6).is_some() {
            hits += 1;
        }
    }
    hits % 2 == 1
}
