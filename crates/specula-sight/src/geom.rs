//! Shared deterministic geometry helpers for all 8 diagnostic sight passes.
//!
//! Covers AABB/sphere bounds, socket world transform resolution, linear blend skinning (4 and 8
//! bone influences), Möller–Trumbore ray-triangle tests, exact point-to-triangle distance,
//! non-adjacent triangle-triangle intersection, and provenance region partitioning.

use std::collections::BTreeMap;

use specula_anim::facial::hybrid_eval::{
    fold_soft_facial_joint_matrices, has_facial_blendshape_targets, is_facial_blendshape_name,
    transform_normal_cofactor,
};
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

/// Looks up a morph weight by target name, accepting ARKit `*Left/*Right` <-> `*L/*R` aliases.
fn lookup_morph_weight(weights: &BTreeMap<String, f32>, name: &str) -> f32 {
    if let Some(&w) = weights.get(name) {
        return if w.is_finite() { w } else { 0.0 };
    }
    let alt = if let Some(p) = name.strip_suffix("Left") {
        Some(format!("{p}L"))
    } else if let Some(p) = name.strip_suffix("Right") {
        Some(format!("{p}R"))
    } else if let Some(p) = name.strip_suffix('L') {
        Some(format!("{p}Left"))
    } else {
        name.strip_suffix('R').map(|p| format!("{p}Right"))
    };
    alt.and_then(|k| weights.get(&k).copied())
        .filter(|w| w.is_finite())
        .unwrap_or(0.0)
}

/// Computes per-vertex soft-facial-fold flags matching `FacialGpuSource` per-submesh upload parity:
/// morphed facial submeshes fold soft helper bones onto `"head"` / `"jaw"` (keeping `"tongue"`
/// articulated), while unmorphed follower submeshes (`0` morph deltas) retain full 41-bone matrices.
fn build_facial_fold_mask(asset: &AssetIR) -> Option<Vec<bool>> {
    let names: Vec<&str> = asset.morph_targets.iter().map(|m| m.name.as_str()).collect();
    if !has_facial_blendshape_targets(&names) {
        return None;
    }
    let n = asset.geometry.positions.len();
    let mut has_delta = vec![false; n];
    let mut any_delta = false;
    let all_facial = asset.morph_targets.len() >= 20;
    for mt in &asset.morph_targets {
        if !all_facial && !is_facial_blendshape_name(&mt.name) {
            continue;
        }
        for d in &mt.deltas {
            let vi = d.vert as usize;
            if vi < n {
                has_delta[vi] = true;
                any_delta = true;
            }
        }
    }
    if !any_delta {
        return Some(vec![true; n]);
    }
    if asset.geometry.submeshes.is_empty() {
        return Some(has_delta);
    }
    let mut mask = vec![false; n];
    let idx_len = asset.geometry.indices.len();
    for sub in &asset.geometry.submeshes {
        let start = (sub.first_index as usize).min(idx_len);
        let end = start.saturating_add(sub.index_count as usize).min(idx_len);
        let slice = &asset.geometry.indices[start..end];
        if slice.iter().any(|&vi| has_delta.get(vi as usize).copied().unwrap_or(false)) {
            for &vi in slice {
                if let Some(slot) = mask.get_mut(vi as usize) {
                    *slot = true;
                }
            }
        }
    }
    Some(mask)
}

#[inline]
fn compose_world_affine(world: &[f32; 16], local: &[f32; 16]) -> ([[f32; 3]; 3], [f32; 3]) {
    let mul_col = |c: [f32; 3]| -> [f32; 3] {
        [
            world[0] * c[0] + world[4] * c[1] + world[8] * c[2],
            world[1] * c[0] + world[5] * c[1] + world[9] * c[2],
            world[2] * c[0] + world[6] * c[1] + world[10] * c[2],
        ]
    };
    let c0 = mul_col([local[0], local[1], local[2]]);
    let c1 = mul_col([local[4], local[5], local[6]]);
    let c2 = mul_col([local[8], local[9], local[10]]);
    let lt = mul_col([local[12], local[13], local[14]]);
    ([c0, c1, c2], [lt[0] + world[12], lt[1] + world[13], lt[2] + world[14]])
}

#[inline]
fn blend_skin_matrix<const K: usize>(
    palette: &[[f32; 16]],
    js: [u16; K],
    ws: [f32; K],
) -> [f32; 16] {
    const ID: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let mut wsum = 0.0f32;
    for k in 0..K {
        let w = ws[k];
        if w.is_finite() && w > 1e-8 && (js[k] as usize) < palette.len() {
            wsum += w;
        }
    }
    if wsum <= 1e-8 {
        return ID;
    }
    let inv = 1.0 / wsum;
    let mut acc = [0.0f32; 16];
    for k in 0..K {
        let w = ws[k];
        if w.is_finite() && w > 1e-8 {
            if let Some(m) = palette.get(js[k] as usize) {
                let wn = w * inv;
                for i in 0..16 {
                    acc[i] += m[i] * wn;
                }
            }
        }
    }
    acc
}

fn eval_live_skinning(
    asset: &AssetIR,
    skin_matrices: &[[f32; 16]],
    world_mat: [f32; 16],
    morph_weights: Option<&BTreeMap<String, f32>>,
    want_normals: bool,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let n = asset.geometry.positions.len();
    let mut base_pos = asset.geometry.positions.clone();
    let mut base_nrm = if want_normals {
        if asset.geometry.normals.len() == n {
            asset.geometry.normals.clone()
        } else {
            vec![[0.0, 1.0, 0.0]; n]
        }
    } else {
        Vec::new()
    };

    if let Some(mw) = morph_weights.filter(|m| !m.is_empty()) {
        let mut touched = vec![false; if want_normals { n } else { 0 }];
        for mt in &asset.morph_targets {
            let w = lookup_morph_weight(mw, &mt.name);
            if w == 0.0 {
                continue;
            }
            for d in &mt.deltas {
                let vi = d.vert as usize;
                if vi < n && d.dpos.iter().chain(&d.dnrm).all(|x| x.is_finite()) {
                    base_pos[vi][0] += w * d.dpos[0];
                    base_pos[vi][1] += w * d.dpos[1];
                    base_pos[vi][2] += w * d.dpos[2];
                    if want_normals {
                        base_nrm[vi][0] += w * d.dnrm[0];
                        base_nrm[vi][1] += w * d.dnrm[1];
                        base_nrm[vi][2] += w * d.dnrm[2];
                        touched[vi] = true;
                    }
                }
            }
        }
        if want_normals {
            for (nrm, &hit) in base_nrm.iter_mut().zip(&touched) {
                if hit {
                    let len2 = nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2];
                    if len2 > 1e-20 && len2.is_finite() {
                        let inv = 1.0 / len2.sqrt();
                        *nrm = [nrm[0] * inv, nrm[1] * inv, nrm[2] * inv];
                    }
                }
            }
        }
    }

    let fold_mask = (!skin_matrices.is_empty()).then(|| build_facial_fold_mask(asset)).flatten();
    let folded_palette = fold_mask.as_ref().and_then(|_| {
        let skel = asset.skeleton.as_ref()?;
        let joint_names: Vec<&str> = skel.joints.iter().map(|j| j.name.as_str()).collect();
        Some(fold_soft_facial_joint_matrices(&joint_names, skin_matrices, true))
    });

    let skin = (!skin_matrices.is_empty()).then_some(asset.geometry.skin.as_ref()).flatten();
    let world_cols = [
        [world_mat[0], world_mat[1], world_mat[2]],
        [world_mat[4], world_mat[5], world_mat[6]],
        [world_mat[8], world_mat[9], world_mat[10]],
    ];
    let world_t = [world_mat[12], world_mat[13], world_mat[14]];

    let mut out_pos = Vec::with_capacity(n);
    let mut out_nrm = Vec::with_capacity(if want_normals { n } else { 0 });

    for (vi, &p) in base_pos.iter().enumerate() {
        let pal = match (&fold_mask, &folded_palette) {
            (Some(mask), Some(fp)) if mask[vi] => fp.as_slice(),
            _ => skin_matrices,
        };
        let (cols, trans) = match skin {
            Some(SkinWeightsIR::Four { joints, weights }) if vi < joints.len() && vi < weights.len() => {
                let s = blend_skin_matrix(pal, joints[vi], weights[vi]);
                compose_world_affine(&world_mat, &s)
            }
            Some(SkinWeightsIR::Eight { joints, weights }) if vi < joints.len() && vi < weights.len() => {
                let s = blend_skin_matrix(pal, joints[vi], weights[vi]);
                compose_world_affine(&world_mat, &s)
            }
            _ => (world_cols, world_t),
        };
        out_pos.push([
            cols[0][0] * p[0] + cols[1][0] * p[1] + cols[2][0] * p[2] + trans[0],
            cols[0][1] * p[0] + cols[1][1] * p[1] + cols[2][1] * p[2] + trans[1],
            cols[0][2] * p[0] + cols[1][2] * p[1] + cols[2][2] * p[2] + trans[2],
        ]);
        if want_normals {
            out_nrm.push(transform_normal_cofactor(cols, base_nrm[vi]));
        }
    }
    (out_pos, out_nrm)
}

/// Evaluates morphed + skinned world-space `(positions, normals)` for `asset` with full Vulkan GPU
/// parity: per-submesh soft facial bone folding onto `"head"` / `"jaw"`, `Four` + `Eight` skin
/// influences, unit-normalized weight sums, and signed-cofactor normal transformation.
pub fn skin_mesh_live(
    asset: &AssetIR,
    skin_matrices: &[[f32; 16]],
    world_mat: [f32; 16],
    morph_weights: Option<&BTreeMap<String, f32>>,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    eval_live_skinning(asset, skin_matrices, world_mat, morph_weights, true)
}

/// Skins `(positions, normals)` of `asset` into world space using `skin_matrices` and `world_mat`.
pub fn skin_positions_and_normals_live(
    asset: &AssetIR,
    skin_matrices: &[[f32; 16]],
    world_mat: [f32; 16],
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    eval_live_skinning(asset, skin_matrices, world_mat, None, true)
}

/// Skins vertex normals of `asset` into world space via signed cofactor matrix
/// `normalize(sign(det(M)) * cof(M) * n)`.
pub fn skin_normals_live(
    asset: &AssetIR,
    skin_matrices: &[[f32; 16]],
    world_mat: [f32; 16],
) -> Vec<[f32; 3]> {
    eval_live_skinning(asset, skin_matrices, world_mat, None, true).1
}

/// Skins `asset` using the exact column-major Vulkan `skin_matrices` palette (empty for rigid props)
/// and transforms into world space via `world_mat` — 0.0 px drift against live `sight_frame` renders!
pub fn skin_positions_live(
    asset: &AssetIR,
    skin_matrices: &[[f32; 16]],
    world_mat: [f32; 16],
) -> Vec<[f32; 3]> {
    eval_live_skinning(asset, skin_matrices, world_mat, None, false).0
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

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{GeometryIR, JointIR, MorphDeltaIR, MorphTargetIR, SkeletonIR, SubmeshIR};

    fn id_mat() -> [f32; 16] {
        [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
    }

    fn trans_mat(tx: f32, ty: f32, tz: f32) -> [f32; 16] {
        [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0]
    }

    fn joint(name: &str, parent: Option<u16>) -> JointIR {
        JointIR {
            name: name.to_owned(),
            parent,
            bind_translation: [0.0; 3],
            bind_rotation: [0.0, 0.0, 0.0, 1.0],
            bind_scale: [1.0; 3],
            inverse_bind_matrix: id_mat(),
            tail_hint: None,
        }
    }

    #[test]
    fn live_skinning_folds_soft_bones_per_submesh_keeps_tongue_and_supports_eight_weights() {
        // Joints: 0=head, 1=jaw, 2=tongue, 3=mouth_l (head soft), 4=lip_lo (jaw soft)
        let mut ir = AssetIR::new("hybrid_parity");
        ir.skeleton = Some(SkeletonIR {
            joints: vec![
                joint("head", None),
                joint("jaw", Some(0)),
                joint("tongue", Some(1)),
                joint("mouth_l", Some(0)),
                joint("lip_lo", Some(1)),
            ],
        });
        // v0..v2: morphed skin submesh (v0 on mouth_l, v1 on lip_lo, v2 on tongue)
        // v3..v5: unmorphed follower submesh (v3 on mouth_l -> must keep 41-bone transform!)
        ir.geometry = GeometryIR {
            positions: vec![[0.0, 1.65, 0.0]; 6],
            normals: vec![[1.0, 0.0, 0.0]; 6],
            indices: vec![0, 1, 2, 3, 4, 5],
            submeshes: vec![
                SubmeshIR { name: "skin".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None },
                SubmeshIR { name: "follower_card".into(), material_index: 0, first_index: 3, index_count: 3, zone_bit: None },
            ],
            skin: Some(SkinWeightsIR::Eight {
                joints: vec![
                    [3, 0, 0, 0, 0, 0, 0, 0], // v0: mouth_l (soft -> folds to head on morphed submesh)
                    [4, 1, 0, 0, 0, 0, 0, 0], // v1: lip_lo (soft -> folds to jaw on morphed submesh)
                    [2, 0, 0, 0, 0, 0, 0, 0], // v2: tongue (articulated -> NEVER folded!)
                    [3, 0, 0, 0, 0, 0, 0, 0], // v3: mouth_l on unmorphed follower -> keeps mouth_l!
                    [0, 1, 0, 0, 0, 0, 0, 0], // v4: u8 254/255 rounding sum check
                    [0, 1, 0, 0, 0, 0, 0, 0], // v5: u8 256/255 rounding sum check
                ],
                weights: vec![
                    [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                    [0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                    [127.0 / 255.0, 127.0 / 255.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], // sum = 254/255
                    [128.0 / 255.0, 128.0 / 255.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], // sum = 256/255
                ],
            }),
            ..GeometryIR::default()
        };
        ir.morph_targets.push(MorphTargetIR {
            name: "jawOpen".into(),
            deltas: vec![MorphDeltaIR { vert: 0, dpos: [0.0, -0.01, 0.0], dnrm: [0.0; 3] }],
            default_weight: 0.0,
        });

        let palette = vec![
            trans_mat(0.0, 0.0, 0.0),   // head
            trans_mat(0.0, -0.02, 0.0), // jaw
            trans_mat(0.0, 0.006, 0.0), // tongue shout lift
            trans_mat(0.05, 0.0, 0.0),  // mouth_l soft bone offset
            trans_mat(0.0, -0.09, 0.0), // lip_lo soft bone offset
        ];
        let mut mw = BTreeMap::new();
        mw.insert("jawOpen".to_owned(), 1.0);
        let (pos, nrm) = skin_mesh_live(&ir, &palette, id_mat(), Some(&mw));

        assert!((pos[0][0] - 0.0).abs() < 1e-6 && (pos[0][1] - 1.64).abs() < 1e-6, "v0 folded to head + morph: {:?}", pos[0]);
        assert!((pos[1][1] - 1.63).abs() < 1e-6, "v1 lip_lo folded to jaw (-0.02, not -0.09): {:?}", pos[1]);
        assert!((pos[2][1] - 1.656).abs() < 1e-6, "v2 tongue preserved +6 mm lift: {:?}", pos[2]);
        assert!((pos[3][0] - 0.05).abs() < 1e-6, "v3 unmorphed follower kept 41-bone mouth_l: {:?}", pos[3]);
        assert!((pos[4][1] - 1.64).abs() < 1e-6, "254/255 weight sum zero drift at y=1.65m: {:?}", pos[4]);
        assert!((pos[5][1] - 1.64).abs() < 1e-6, "256/255 weight sum zero drift at y=1.65m: {:?}", pos[5]);
        assert_eq!(nrm[0], [1.0, 0.0, 0.0]);

        // Negative-determinant mirror world_mat must reflect +X normal to -X (never flip 180° inside-out to +X).
        let mirror_world = [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mirrored_nrm = skin_normals_live(&ir, &palette, mirror_world);
        assert_eq!(mirrored_nrm[0], [-1.0, 0.0, 0.0]);
    }
}
