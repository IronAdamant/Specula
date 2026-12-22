//! Shared deterministic helpers for Phase 10 Superhuman Sight v3 sensors (`V3-1..V3-6`).
//!
//! Provides semantic + true-alpha software rasterization, loop-provenance triangle maps,
//! canonical `head.hair.trichion` resolution with anatomical fallback, and fast deterministic
//! spatial-grid signed-clearance queries (`specula_core::dmath`, `BTreeMap` only).

use std::collections::BTreeMap;

use specula_asset_ir::{AlphaModeIR, AssetIR, HandleKind};
use specula_core::dmath;
use specula_model::math3;

use crate::geom::resolve_socket_world;
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};
use crate::raster::Camera;

#[inline]
pub(crate) fn round_n(v: f32, scale: f32) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    f64::from(dmath::round(v * scale) / scale)
}

/// Resolves all sockets on `asset` into model-space positions.
pub(crate) fn socket_map(asset: &AssetIR) -> BTreeMap<String, [f32; 3]> {
    asset
        .sockets
        .iter()
        .map(|s| (s.name.clone(), resolve_socket_world(asset, s).0))
        .collect()
}

/// Resolves canonical `head.hair.trichion` if present, otherwise computes the anatomical
/// `pilus.rs` fallback from `head.face.glabella` and `head.vertex`.
pub(crate) fn canonical_trichion(lm: &BTreeMap<String, [f32; 3]>) -> Option<([f32; 3], bool)> {
    if let Some(&tr) = lm.get("head.hair.trichion") {
        return Some((tr, true));
    }
    let glab = *lm.get("head.face.glabella")?;
    let vert = *lm.get("head.vertex")?;
    let head_rz = lm
        .get("head.face.tragion_l")
        .map_or(0.095, |t| (glab[2] - t[2]).abs().clamp(0.06, 0.14));
    let tr = [glab[0], glab[1] + 0.44 * (vert[1] - glab[1]), glab[2] - 0.10 * head_rz];
    Some((tr, false))
}

/// Returns per-triangle `(SemanticClass, submesh_index)` for `asset`.
pub(crate) fn tri_semantic_classes(asset: &AssetIR, tri_count: usize) -> Vec<(SemanticClass, usize)> {
    let mut out = vec![(SemanticClass::Other, 0usize); tri_count];
    for (si, sm) in asset.geometry.submeshes.iter().enumerate() {
        let mat_name = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        let cls = classify_semantic_submesh(&sm.name, mat_name);
        let s = ((sm.first_index as usize) / 3).min(tri_count);
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count);
        for slot in &mut out[s..e] {
            *slot = (cls, si);
        }
    }
    out
}

/// Maps every triangle index to its semantic `"loop::<name>"` provenance label, if any.
pub(crate) fn build_tri_loop_map(asset: &AssetIR, tri_count: usize) -> Vec<Option<String>> {
    let mut out = vec![None; tri_count];
    let Some(prov) = asset.provenance.as_ref() else {
        return out;
    };
    for entry in &prov.entries {
        let HandleKind::DrivenBy(ref h) = entry.handle else {
            continue;
        };
        let Some(name) = h.strip_prefix("loop::") else {
            continue;
        };
        for &(s, e) in &entry.triangle_ranges {
            for slot in out.iter_mut().take((e as usize).min(tri_count)).skip((s as usize).min(tri_count)) {
                *slot = Some(name.to_owned());
            }
        }
    }
    out
}

/// Computes area-weighted unit vertex normals deterministically from `positions` and `tris`.
pub(crate) fn compute_vertex_normals(positions: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; positions.len()];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < positions.len() && b < positions.len() && c < positions.len() {
            let n = math3::tri_normal(positions[a], positions[b], positions[c]);
            acc[a] = math3::add(acc[a], n);
            acc[b] = math3::add(acc[b], n);
            acc[c] = math3::add(acc[c], n);
        }
    }
    acc.into_iter()
        .map(|n| {
            let l = math3::length(n);
            if l > 1e-8 { math3::scale(n, 1.0 / l) } else { [0.0, 1.0, 0.0] }
        })
        .collect()
}

/// Uniform-grid accelerated nearest-point query for deterministic O(1) signed clearance queries.
pub(crate) struct SpatialSkinGrid {
    cell_m: f32,
    ids: Vec<usize>,
    pts: Vec<([f32; 3], [f32; 3])>,
    cells: BTreeMap<[i32; 3], Vec<usize>>,
}

impl SpatialSkinGrid {
    pub(crate) fn build(pts: Vec<([f32; 3], [f32; 3])>, cell_m: f32) -> Self {
        let indexed = pts.into_iter().enumerate().map(|(i, (p, n))| (i, p, n)).collect();
        Self::build_indexed(indexed, cell_m)
    }

    pub(crate) fn build_indexed(pts_with_id: Vec<(usize, [f32; 3], [f32; 3])>, cell_m: f32) -> Self {
        let cell = cell_m.max(0.004);
        let mut ids = Vec::with_capacity(pts_with_id.len());
        let mut pts = Vec::with_capacity(pts_with_id.len());
        let mut cells: BTreeMap<[i32; 3], Vec<usize>> = BTreeMap::new();
        for (orig_id, p, n) in pts_with_id {
            let local_i = pts.len();
            ids.push(orig_id);
            pts.push((p, n));
            if p.iter().all(|v| v.is_finite()) {
                cells.entry(cell_key(p, cell)).or_default().push(local_i);
            }
        }
        Self { cell_m: cell, ids, pts, cells }
    }

    /// Nearest `(orig_vertex_id, position, outward_normal, distance_m)` to `p`.
    pub(crate) fn nearest_indexed(&self, p: [f32; 3]) -> Option<(usize, [f32; 3], [f32; 3], f32)> {
        if self.pts.is_empty() {
            return None;
        }
        let base = cell_key(p, self.cell_m);
        let mut best_d2 = f32::INFINITY;
        let mut best_i = usize::MAX;
        for rad in 1i32..=3 {
            for dz in -rad..=rad {
                for dy in -rad..=rad {
                    for dx in -rad..=rad {
                        if rad > 1 && dx.abs().max(dy.abs()).max(dz.abs()) < rad {
                            continue;
                        }
                        if let Some(bucket) = self.cells.get(&[base[0] + dx, base[1] + dy, base[2] + dz]) {
                            for &i in bucket {
                                let d = math3::sub(p, self.pts[i].0);
                                let d2 = math3::dot(d, d);
                                if d2 < best_d2 {
                                    best_d2 = d2;
                                    best_i = i;
                                }
                            }
                        }
                    }
                }
            }
            let bound = (rad as f32) * self.cell_m;
            if best_i != usize::MAX && best_d2 <= bound * bound {
                return Some((self.ids[best_i], self.pts[best_i].0, self.pts[best_i].1, best_d2.sqrt()));
            }
        }
        for (i, &(q, _)) in self.pts.iter().enumerate() {
            let d = math3::sub(p, q);
            let d2 = math3::dot(d, d);
            if d2 < best_d2 {
                best_d2 = d2;
                best_i = i;
            }
        }
        (best_i != usize::MAX).then(|| (self.ids[best_i], self.pts[best_i].0, self.pts[best_i].1, best_d2.sqrt()))
    }

    /// Nearest `(position, outward_normal, distance_m)` to `p` (searches expanding rings, then full fallback).
    pub(crate) fn nearest(&self, p: [f32; 3]) -> Option<([f32; 3], [f32; 3], f32)> {
        self.nearest_indexed(p).map(|(_, q, n, d)| (q, n, d))
    }

    /// Signed outward clearance in millimetres `dot(p - bp, bn) * 1000.0`.
    pub(crate) fn signed_clear_mm(&self, p: [f32; 3]) -> Option<f32> {
        let (bp, bn, _) = self.nearest(p)?;
        Some(math3::dot(math3::sub(p, bp), bn) * 1000.0)
    }
}

#[inline]
fn cell_key(p: [f32; 3], cell: f32) -> [i32; 3] {
    [
        dmath::floor(p[0] / cell) as i32,
        dmath::floor(p[1] / cell) as i32,
        dmath::floor(p[2] / cell) as i32,
    ]
}

/// Result of deterministic semantic + true-alpha software rasterization.
pub(crate) struct SemanticRaster {
    pub(crate) solid_class: Vec<SemanticClass>,
    /// Accumulated front-of-solid opacity (`0..=1`) for selected overlay submeshes (e.g. hair/beard).
    pub(crate) overlay_opacity: Vec<f32>,
}

/// Rasterizes solid geometry into `solid_class`/`solid_depth`, and over-composites alpha-sampled
/// overlay submeshes matching `is_overlay(submesh_name_lower, mat_name_lower, class)` in front of
/// the solid surface so semi-transparent wispy cards accurately accumulate true visual opacity.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rasterize_semantic_alpha<F, G>(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    cam: &Camera,
    width: u32,
    height: u32,
    include_solid: F,
    is_overlay: G,
    overlay_cutoff: f32,
) -> SemanticRaster
where
    F: Fn(&str, &str, SemanticClass) -> bool,
    G: Fn(&str, &str, SemanticClass) -> bool,
{
    let n_px = (width as usize) * (height as usize);
    let mut solid_class = vec![SemanticClass::Background; n_px];
    let mut solid_depth = vec![f32::INFINITY; n_px];
    let mut overlay_trans = vec![1.0f32; n_px];
    let _ = overlay_cutoff;
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let uvs = asset.geometry.uv_channels.first().map(Vec::as_slice).unwrap_or(&[]);
    let proj: Vec<Option<[f32; 3]>> = pos
        .iter()
        .map(|&p| cam.project(p, width, height).map(|s| [s.x, s.y, s.depth]))
        .collect();
    let edge = |a: [f32; 3], b: [f32; 3], px: f32, py: f32| (px - a[0]) * (b[1] - a[1]) - (py - a[1]) * (b[0] - a[0]);

    // Pass 1: Solid opaque/masked geometry (skin, eyes, teeth, mouth interior, cloth).
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index);
        let sn = sm.name.to_ascii_lowercase();
        let mn = mat.map_or("", |m| m.name.as_str()).to_ascii_lowercase();
        let cls = classify_semantic_submesh(&sn, &mn);
        if is_overlay(&sn, &mn, cls) || !include_solid(&sn, &mn, cls) {
            continue;
        }
        let tex = mat
            .and_then(|m| m.base_color_texture)
            .and_then(|ti| asset.textures.get(ti))
            .filter(|t| !t.rgba8.is_empty() && t.width > 0 && t.height > 0);
        let cutoff = match mat.map(|m| m.alpha_mode) {
            Some(AlphaModeIR::Mask { cutoff }) => cutoff,
            _ => 0.0,
        };
        let s = ((sm.first_index as usize) / 3).min(tris.len());
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len());
        for &t in &tris[s..e] {
            let (ia, ib, ic) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) = (proj.get(ia), proj.get(ib), proj.get(ic)) else { continue };
            let area = edge(p0, p1, p2[0], p2[1]);
            if area.abs() < 1e-5 || !area.is_finite() { continue; }
            let (a, b, c, ia2, ib2, ic2, inv_a) = if area > 0.0 {
                (p0, p1, p2, ia, ib, ic, 1.0 / area)
            } else {
                (p0, p2, p1, ia, ic, ib, -1.0 / area)
            };
            let min_x = dmath::floor(a[0].min(b[0]).min(c[0])).max(0.0) as usize;
            let max_x = (dmath::ceil(a[0].max(b[0]).max(c[0])) as usize).min(width as usize - 1);
            let min_y = dmath::floor(a[1].min(b[1]).min(c[1])).max(0.0) as usize;
            let max_y = (dmath::ceil(a[1].max(b[1]).max(c[1])) as usize).min(height as usize - 1);
            let (ua, ub, uc) = (
                uvs.get(ia2).copied().unwrap_or([0.0; 2]),
                uvs.get(ib2).copied().unwrap_or([0.0; 2]),
                uvs.get(ic2).copied().unwrap_or([0.0; 2]),
            );
            for py in min_y..=max_y {
                let (fy, row) = (py as f32 + 0.5, py * width as usize);
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = edge(b, c, fx, fy);
                    if w0 < 0.0 { continue; }
                    let w1 = edge(c, a, fx, fy);
                    if w1 < 0.0 { continue; }
                    let w2 = edge(a, b, fx, fy);
                    if w2 < 0.0 { continue; }
                    let (l0, l1, l2) = (w0 * inv_a, w1 * inv_a, w2 * inv_a);
                    let z = l0 * a[2] + l1 * b[2] + l2 * c[2];
                    let pidx = row + px;
                    if z >= solid_depth[pidx] { continue; }
                    if cutoff > 0.0 {
                        let alpha = sample_alpha(mat, tex, [l0, l1, l2], [ua, ub, uc]);
                        if alpha < cutoff { continue; }
                    }
                    solid_depth[pidx] = z;
                    solid_class[pidx] = cls;
                }
            }
        }
    }

    // Pass 2: True-alpha overlay submeshes (hair / beard / brow / lash cards) depth-tested against solids.
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index);
        let sn = sm.name.to_ascii_lowercase();
        let mn = mat.map_or("", |m| m.name.as_str()).to_ascii_lowercase();
        let cls = classify_semantic_submesh(&sn, &mn);
        if !is_overlay(&sn, &mn, cls) {
            continue;
        }
        let tex = mat
            .and_then(|m| m.base_color_texture)
            .and_then(|ti| asset.textures.get(ti))
            .filter(|t| !t.rgba8.is_empty() && t.width > 0 && t.height > 0);
        let s = ((sm.first_index as usize) / 3).min(tris.len());
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len());
        for &t in &tris[s..e] {
            let (ia, ib, ic) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let (Some(&Some(p0)), Some(&Some(p1)), Some(&Some(p2))) = (proj.get(ia), proj.get(ib), proj.get(ic)) else { continue };
            let area = edge(p0, p1, p2[0], p2[1]);
            if area.abs() < 1e-5 || !area.is_finite() { continue; }
            let (a, b, c, ia2, ib2, ic2, inv_a) = if area > 0.0 {
                (p0, p1, p2, ia, ib, ic, 1.0 / area)
            } else {
                (p0, p2, p1, ia, ic, ib, -1.0 / area)
            };
            let min_x = dmath::floor(a[0].min(b[0]).min(c[0])).max(0.0) as usize;
            let max_x = (dmath::ceil(a[0].max(b[0]).max(c[0])) as usize).min(width as usize - 1);
            let min_y = dmath::floor(a[1].min(b[1]).min(c[1])).max(0.0) as usize;
            let max_y = (dmath::ceil(a[1].max(b[1]).max(c[1])) as usize).min(height as usize - 1);
            let (ua, ub, uc) = (
                uvs.get(ia2).copied().unwrap_or([0.0; 2]),
                uvs.get(ib2).copied().unwrap_or([0.0; 2]),
                uvs.get(ic2).copied().unwrap_or([0.0; 2]),
            );
            for py in min_y..=max_y {
                let (fy, row) = (py as f32 + 0.5, py * width as usize);
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = edge(b, c, fx, fy);
                    if w0 < 0.0 { continue; }
                    let w1 = edge(c, a, fx, fy);
                    if w1 < 0.0 { continue; }
                    let w2 = edge(a, b, fx, fy);
                    if w2 < 0.0 { continue; }
                    let (l0, l1, l2) = (w0 * inv_a, w1 * inv_a, w2 * inv_a);
                    let z = l0 * a[2] + l1 * b[2] + l2 * c[2];
                    let pidx = row + px;
                    // Allow tiny 1.5 mm depth tolerance for cards flush with skin.
                    if z > solid_depth[pidx] + 0.0015 { continue; }
                    let alpha = sample_alpha(mat, tex, [l0, l1, l2], [ua, ub, uc]);
                    if alpha <= 0.01 { continue; }
                    overlay_trans[pidx] *= (1.0 - alpha).clamp(0.0, 1.0);
                }
            }
        }
    }

    let overlay_opacity: Vec<f32> = overlay_trans
        .into_iter()
        .map(|tr| (1.0 - tr).clamp(0.0, 1.0))
        .collect();
    SemanticRaster { solid_class, overlay_opacity }
}

fn sample_alpha(
    mat: Option<&specula_asset_ir::MaterialSlotIR>,
    tex: Option<&specula_asset_ir::TextureIR>,
    bary: [f32; 3],
    uvs: [[f32; 2]; 3],
) -> f32 {
    let base_a = mat.map_or(1.0, |m| m.base_color_factor[3].clamp(0.0, 1.0));
    let Some(timg) = tex else {
        return base_a;
    };
    let u = (bary[0] * uvs[0][0] + bary[1] * uvs[1][0] + bary[2] * uvs[2][0]).rem_euclid(1.0);
    let v = (bary[0] * uvs[0][1] + bary[1] * uvs[1][1] + bary[2] * uvs[2][1]).rem_euclid(1.0);
    let tx = (dmath::floor(u * timg.width as f32) as usize).min(timg.width as usize - 1);
    let ty = (dmath::floor(v * timg.height as f32) as usize).min(timg.height as usize - 1);
    let o = (ty * timg.width as usize + tx) * 4;
    (timg.rgba8[o + 3] as f32 / 255.0) * base_a
}
