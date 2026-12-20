//! Per-entity runtime FACS blendshape deformation and dynamic 4-zone wrinkle normal/ORM
//! compositing for live Vulkan draws (`GpuModels`).
//!
//! Only models with non-empty [`specula_model::ModelExtras::morphs`] or `wrinkle_maps` allocate
//! a [`FacialGpuSource`]; static props, garments, terrain, and buildings carry `None` (zero cost).
//! Per-entity GPU handles are cached by quantized `(morph_weights_q8, wrinkle_weights_q8)`, so
//! steady frames perform zero CPU morphing, zero mip generation, and zero GPU uploads.

use std::collections::BTreeMap;
use std::sync::Arc;

use specula_anim::facial::{solve_morph_weights, solve_wrinkle_weights, AuState};
use specula_gpu::{
    generate_mips_owned, Gpu, MeshId, MeshStreams, TextureFilter, TextureFormat, TextureId,
    TextureSampler, TextureWrap,
};
use specula_model::atlas_bake::wrinkle::WrinkleAtlas;
use specula_model::morph::{MorphDelta, MorphTarget, ALL_MORPH_NAMES};
use specula_model::MaterialKind;

use crate::models::{part_mesh, Built, PartMesh};

/// One LOD0 skin part's base vertex buffers + local-index-remapped FACS & grip-pad morph targets.
pub(crate) struct MorphedPartSource {
    pub(crate) part_idx: usize,
    pub(crate) base: PartMesh,
    /// Up to 10 sparse morph targets indexed in [`ALL_MORPH_NAMES`] order, vertex indices local to `base`.
    pub(crate) morphs: [Vec<MorphDelta>; 10],
}

/// CPU base normal + ORM level-0 pixels alongside the 4-zone procedural [`WrinkleAtlas`].
pub(crate) struct WrinkleSource {
    pub(crate) size: u32,
    pub(crate) base_normal: Vec<u8>,
    pub(crate) base_orm: Vec<u8>,
    pub(crate) wrinkle: Arc<WrinkleAtlas>,
}

/// Retained CPU source for one uploaded character [`crate::models::GpuModel`].
pub(crate) struct FacialGpuSource {
    pub(crate) parts: Vec<MorphedPartSource>,
    pub(crate) wrinkle: Option<WrinkleSource>,
}

/// Live cached GPU mesh & dynamic wrinkle texture overrides for one entity.
pub(crate) struct EntityFacialGpu {
    pub(crate) build_id: u64,
    pub(crate) key: ([u8; 10], [u8; 4]),
    pub(crate) part_meshes: BTreeMap<usize, MeshId>,
    pub(crate) normal_tex: Option<TextureId>,
    pub(crate) mr_tex: Option<TextureId>,
}

impl EntityFacialGpu {
    pub(crate) fn retire(self, gpu: &mut Gpu) {
        for m in self.part_meshes.into_values() {
            gpu.retire_mesh(m);
        }
        if let Some(t) = self.normal_tex {
            gpu.retire_texture(t);
        }
        if let Some(t) = self.mr_tex {
            gpu.retire_texture(t);
        }
    }
}

/// Builds a [`FacialGpuSource`] from `built` when `model.extras.morphs` or `wrinkle_maps` is non-empty.
pub(crate) fn build_facial_gpu_source(built: &Built) -> Option<Arc<FacialGpuSource>> {
    let model = &built.model;
    if model.extras.morphs.is_empty() && model.extras.wrinkle_maps.is_empty() {
        return None;
    }
    let lod0 = model.lods.first()?;

    // Pick the first skin wrinkle atlas + its matching level-0 base normal & ORM texture bytes.
    let mut wrinkle_mat_key: Option<String> = None;
    let mut wrinkle_src: Option<WrinkleSource> = None;
    for (mat_key, wm) in &model.extras.wrinkle_maps {
        if let Some((_, ts)) = model.extras.textures.iter().find(|(k, _)| k == mat_key) {
            if let Some(ref base_nrm) = ts.normal {
                wrinkle_mat_key = Some(mat_key.clone());
                wrinkle_src = Some(WrinkleSource {
                    size: ts.size,
                    base_normal: base_nrm.clone(),
                    base_orm: ts.metallic_roughness.clone(),
                    wrinkle: Arc::clone(wm),
                });
                break;
            }
        }
    }

    // Index global morph deltas by `ALL_MORPH_NAMES` slot (8 FACS + 2 hand grip-pad).
    let mut global_morphs: [Option<&MorphTarget>; 10] = [None; 10];
    for mt in &model.extras.morphs {
        if let Some(slot) = ALL_MORPH_NAMES.iter().position(|&n| n == mt.name) {
            global_morphs[slot] = Some(mt);
        }
    }

    let mut parts = Vec::new();
    let mut draw_idx = 0usize;
    for (i, part) in lod0.parts.iter().enumerate() {
        let Some(preset) = model.materials.iter().find(|(n, _)| *n == part.material).map(|(_, p)| p) else {
            continue;
        };
        let textured = built
            .materials
            .get(&part.material)
            .filter(|m| m.textured() && !lod0.uvs.is_empty() && preset.kind == MaterialKind::Standard);
        let pm = part_mesh(lod0, i, textured.is_some());
        if pm.indices.is_empty() {
            continue;
        }
        let this_draw_idx = draw_idx;
        draw_idx += 1;

        let has_wrinkle = wrinkle_mat_key.as_deref() == Some(part.material.as_str());
        // Build global -> part-local vertex map matching `part_mesh`'s exact insertion order.
        let src_idx = lod0.part_indices(i);
        let mut remap = vec![u32::MAX; lod0.positions.len()];
        let mut next_local = 0u32;
        for &v in src_idx {
            let slot = &mut remap[v as usize];
            if *slot == u32::MAX {
                *slot = next_local;
                next_local += 1;
            }
        }

        let mut local_morphs: [Vec<MorphDelta>; 10] = std::array::from_fn(|_| Vec::new());
        let mut any_delta = false;
        for slot in 0..10 {
            if let Some(mt) = global_morphs[slot] {
                for d in &mt.deltas {
                    let lv = remap.get(d.vert as usize).copied().unwrap_or(u32::MAX);
                    if lv != u32::MAX {
                        local_morphs[slot].push(MorphDelta { vert: lv, dpos: d.dpos, dnrm: d.dnrm });
                        any_delta = true;
                    }
                }
            }
        }

        if any_delta || has_wrinkle {
            parts.push(MorphedPartSource {
                part_idx: this_draw_idx,
                base: pm,
                morphs: local_morphs,
            });
        }
    }

    if parts.is_empty() && wrinkle_src.is_none() {
        return None;
    }
    Some(Arc::new(FacialGpuSource { parts, wrinkle: wrinkle_src }))
}

#[inline]
fn quantize_w<const N: usize>(w: [f32; N]) -> [u8; N] {
    let mut out = [0u8; N];
    for i in 0..N {
        out[i] = (w[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    out
}

/// Evaluates `au` and `grip_lr` (`[grip_pad_l, grip_pad_r]` in `0..=1`) against `src` and updates
/// `cache_slot` on `gpu` only when quantized weights change.
pub(crate) fn sync_entity_facial(
    gpu: &mut Gpu,
    build_id: u64,
    src: &FacialGpuSource,
    au: &AuState,
    grip_lr: [f32; 2],
    cache_slot: &mut Option<EntityFacialGpu>,
) {
    let fmw = solve_morph_weights(au);
    let mw: [f32; 10] = [
        fmw[0], fmw[1], fmw[2], fmw[3], fmw[4], fmw[5], fmw[6], fmw[7], grip_lr[0], grip_lr[1],
    ];
    let ww = solve_wrinkle_weights(au);
    let key = (quantize_w(mw), quantize_w(ww));

    if let Some(existing) = cache_slot.as_ref() {
        if existing.build_id == build_id && existing.key == key {
            return;
        }
    }

    let any_m = key.0.iter().any(|&v| v > 1);
    let any_w = key.1.iter().any(|&v| v > 2);
    if !any_m && !any_w {
        if let Some(old) = cache_slot.take() {
            old.retire(gpu);
        }
        return;
    }

    let mut new_meshes = BTreeMap::new();
    if any_m {
        for mp in &src.parts {
            let mut verts = mp.base.vertices.clone();
            let mut touched = vec![false; verts.len()];
            for slot in 0..10 {
                let w = mw[slot];
                if w < 0.005 || mp.morphs[slot].is_empty() {
                    continue;
                }
                for d in &mp.morphs[slot] {
                    let vi = d.vert as usize;
                    if vi >= verts.len() {
                        continue;
                    }
                    verts[vi].position[0] += d.dpos[0] * w;
                    verts[vi].position[1] += d.dpos[1] * w;
                    verts[vi].position[2] += d.dpos[2] * w;
                    verts[vi].normal[0] += d.dnrm[0] * w;
                    verts[vi].normal[1] += d.dnrm[1] * w;
                    verts[vi].normal[2] += d.dnrm[2] * w;
                    touched[vi] = true;
                }
            }
            for (vi, &hit) in touched.iter().enumerate() {
                if hit {
                    let n = verts[vi].normal;
                    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    if len > 1e-6 {
                        verts[vi].normal = [n[0] / len, n[1] / len, n[2] / len];
                    }
                }
            }
            let streams = MeshStreams {
                skin: mp.base.skin.as_deref(),
                uvs: mp.base.uvs.as_deref(),
                tangents: mp.base.tangents.as_deref(),
            };
            if let Ok(mid) = gpu.queue_mesh(&verts, &mp.base.indices, &streams) {
                new_meshes.insert(mp.part_idx, mid);
            }
        }
    }

    let mut new_nrm = None;
    let mut new_mr = None;
    if any_w {
        if let Some(ws) = &src.wrinkle {
            let sampler = TextureSampler {
                mag: TextureFilter::Linear,
                min: TextureFilter::Linear,
                mipmap: TextureFilter::Linear,
                wrap_u: TextureWrap::ClampToEdge,
                wrap_v: TextureWrap::ClampToEdge,
                anisotropy: true,
            };
            let (nrm_px, orm_px) = ws.wrinkle.composite_normal_orm(&ws.base_normal, &ws.base_orm, ww);
            if let Ok(mips) = generate_mips_owned(ws.size, ws.size, TextureFormat::Rgba8Unorm, nrm_px) {
                let refs: Vec<&[u8]> = mips.iter().map(Vec::as_slice).collect();
                if let Ok(tid) = gpu.queue_texture_levels(ws.size, ws.size, TextureFormat::Rgba8Unorm, &refs, sampler) {
                    new_nrm = Some(tid);
                }
            }
            if let Ok(mips) = generate_mips_owned(ws.size, ws.size, TextureFormat::Rgba8Unorm, orm_px) {
                let refs: Vec<&[u8]> = mips.iter().map(Vec::as_slice).collect();
                if let Ok(tid) = gpu.queue_texture_levels(ws.size, ws.size, TextureFormat::Rgba8Unorm, &refs, sampler) {
                    new_mr = Some(tid);
                }
            }
        }
    }

    if let Some(old) = cache_slot.replace(EntityFacialGpu {
        build_id,
        key,
        part_meshes: new_meshes,
        normal_tex: new_nrm,
        mr_tex: new_mr,
    }) {
        old.retire(gpu);
    }
}
