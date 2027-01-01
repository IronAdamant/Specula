//! Per-entity zero-stall GPU compute FACS/ARKit-52 blendshape deformation and dynamic split L/R
//! 6-zone wrinkle normal/ORM compositing for live Vulkan draws (`GpuModels`).
//!
//! Only models with non-empty [`specula_model::ModelExtras::blendshapes`], `morphs`,
//! `wrinkle_maps_lr`, or `wrinkle_maps` allocate a [`FacialGpuSource`]; static props, garments,
//! terrain, and buildings carry `None` (zero cost).
//!
//! Each morphed LOD0 part's base mesh and packed per-vertex CSR delta table upload ONCE at model
//! upload time via [`Gpu::upload_morph_source`] (`MorphSourceId`). Each active entity allocates
//! persistent morphed [`MeshId`] buffers ONCE via [`Gpu::alloc_morphed_mesh`] and updates them in
//! place via [`Gpu::dispatch_morph`] — zero CPU vertex cloning and zero per-frame PCIe re-uploads.
//! Morph and wrinkle dirty keys are tracked independently so steady frames do zero work and pure
//! morph changes (blinks, speech, gaze, grips) never re-composite or re-upload wrinkle textures.

use std::collections::BTreeMap;
use std::sync::Arc;

use specula_anim::facial::{
    hybrid_eval::{build_soft_facial_remap, solve_hybrid_blendshape_weights},
    solve_morph_weights, solve_wrinkle_zones_lr, AuState, BlendshapeWeights, WrinkleWeightsLr,
    ATOMIC_SHAPES, CORRECTIVE_SHAPES,
};
use specula_anim::rbf::{quat_relative, BodyPsdRbfBank};
use specula_anim::{Pose, Skeleton};
use specula_gpu::{generate_mips_owned, Gpu, MeshId, MeshStreams, MorphDeltaInput, MorphSourceId, SkinVertex, TextureFilter, TextureFormat, TextureId, TextureSampler, TextureWrap, MAX_MORPH_SHAPES};
use specula_model::atlas_bake::wrinkle::{WrinkleAtlas, WrinkleAtlasLr};
use specula_model::morph::{CorrectiveDriver, CorrectiveTarget, MorphDelta, ALL_MORPH_NAMES};
use specula_model::texgraph::TextureSet;
use specula_model::MaterialKind;

use crate::models::{part_has_real_uvs, part_mesh, Built};

/// Number of consecutive `window == true` frames an entity must stay at `LOD1+` before its
/// resident `EntityFacialGpu` buffers are retired.
pub(crate) const FACIAL_LOD_HYSTERESIS_FRAMES: u8 = 8;

/// Evaluates the 6 body pose-space corrective RBF weights
/// (`[wristTwistPadL, wristTwistPadR, shoulderRaisePadL, shoulderRaisePadR, hipFlexPadL, hipFlexPadR]`)
/// from rest-relative local joint rotations `q_rest^{-1} * q_pose` (zero allocations).
pub(crate) fn evaluate_body_psd_rbf(bank: &BodyPsdRbfBank, skel: &Skeleton, pose: &Pose) -> [f32; 6] {
    let rel_of = |primary: &str, fallback: Option<&str>| -> Option<[f32; 4]> {
        let bi = skel
            .names
            .iter()
            .position(|n| n == primary)
            .or_else(|| fallback.and_then(|fb| skel.names.iter().position(|n| n == fb)))?;
        let r_rest = skel.rest.get(bi)?.r;
        let r_pose = pose.local.get(bi)?.r;
        Some(quat_relative(r_rest, r_pose))
    };
    let mut w = bank.evaluate_body_6(
        rel_of("hand_l", Some("wrist_l")),
        rel_of("hand_r", Some("wrist_r")),
        rel_of("upperarm_l", Some("shoulder_l")),
        rel_of("upperarm_r", Some("shoulder_r")),
        rel_of("thigh_l", None),
        rel_of("thigh_r", None),
    );
    for slot in &mut w {
        if !slot.is_finite() || *slot < 1e-4 {
            *slot = 0.0;
        }
    }
    w
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WeightBinding {
    Atomic(usize),
    Corrective(usize),
    Legacy(usize),
    CustomCorrective(usize),
    Zero,
}

fn canonicalize_driver_name(name: &str) -> String {
    match resolve_morph_name(name) {
        WeightBinding::Atomic(i) => ATOMIC_SHAPES[i].to_owned(),
        WeightBinding::Corrective(i) => CORRECTIVE_SHAPES[i].name.to_owned(),
        WeightBinding::Legacy(i) => ALL_MORPH_NAMES[i].to_owned(),
        WeightBinding::CustomCorrective(_) | WeightBinding::Zero => name.to_owned(),
    }
}

fn resolve_morph_name(name: &str) -> WeightBinding {
    if let Some(i) = BlendshapeWeights::atomic_index(name) { return WeightBinding::Atomic(i); }
    if let Some(i) = BlendshapeWeights::corrective_index(name) { return WeightBinding::Corrective(i); }
    if let Some(i) = ALL_MORPH_NAMES.iter().position(|&n| n == name) { return WeightBinding::Legacy(i); }
    if let Some((p, s)) = name.strip_suffix("Left").map(|p| (p, 'L')).or_else(|| name.strip_suffix("Right").map(|p| (p, 'R'))) {
        if let Some(i) = BlendshapeWeights::atomic_index(&format!("{p}{s}")) { return WeightBinding::Atomic(i); }
    }
    WeightBinding::Zero
}

fn remap_facial_skin_to_head(skin: &mut [SkinVertex], rig: &specula_model::Rig) {
    let names: Vec<&str> = rig.bones.iter().map(|b| b.name.as_str()).collect();
    let remap = build_soft_facial_remap(&names);
    if remap.iter().all(Option::is_none) {
        return;
    }
    for sv in skin {
        if !sv.joints.iter().zip(sv.weights).any(|(&j, w)| w > 0 && remap[j as usize].is_some()) { continue; }
        let (mut oj, mut ow, mut len) = ([0u8; 4], [0u16; 4], 0usize);
        for k in 0..4 {
            let w = u16::from(sv.weights[k]);
            if w == 0 { continue; }
            let j = remap[sv.joints[k] as usize].unwrap_or(sv.joints[k]);
            if let Some(s) = oj[..len].iter().position(|&e| e == j) { ow[s] += w; }
            else if len < 4 { oj[len] = j; ow[len] = w; len += 1; }
        }
        sv.joints = oj;
        sv.weights = ow.map(|w| w.min(255) as u8);
    }
}

/// One LOD0 part's immutable GPU compute morph source (base vertices + streams + CSR deltas).
pub(crate) struct MorphedPartSource {
    pub(crate) part_idx: usize,
    pub(crate) morph_src: MorphSourceId,
}

/// Dynamic wrinkle atlas backing: prefers 6-zone split L/R ([`WrinkleAtlasLr`]), falling back to
/// legacy 4-zone ([`WrinkleAtlas`]) when only `wrinkle_maps` is present.
pub(crate) enum WrinkleMapKind {
    SplitLr(Arc<WrinkleAtlasLr>),
    Legacy(Arc<WrinkleAtlas>),
}

/// CPU base normal + ORM level-0 pixels alongside the procedural dynamic wrinkle atlas.
pub(crate) struct WrinkleSource {
    pub(crate) size: u32,
    pub(crate) base_normal: Vec<u8>,
    pub(crate) base_orm: Vec<u8>,
    pub(crate) wrinkle: WrinkleMapKind,
}

/// Retained GPU compute morph sources and optional wrinkle source for one uploaded
/// [`crate::models::GpuModel`].
pub(crate) struct FacialGpuSource {
    pub(crate) parts: Vec<MorphedPartSource>,
    bindings: Vec<WeightBinding>,
    custom_correctives: Vec<CorrectiveTarget>,
    pub(crate) wrinkle: Option<WrinkleSource>,
    pub(crate) wrinkle_parts: Vec<usize>,
}

impl FacialGpuSource {
    pub(crate) fn retire(&self, gpu: &mut Gpu) {
        for part in &self.parts { gpu.retire_morph_source(part.morph_src); }
    }

    pub(crate) fn eval_weights(
        &self,
        au: &AuState,
        grip_lr: [f32; 2],
        jaw_override_deg: Option<f32>,
        body_psd: [f32; 6],
    ) -> Vec<f32> {
        if self.bindings.is_empty() { return Vec::new(); }
        let bw = solve_hybrid_blendshape_weights(au, grip_lr, jaw_override_deg, body_psd);
        let fmw = solve_morph_weights(au);
        let legacy = [fmw[0], fmw[1], fmw[2], fmw[3], fmw[4], fmw[5], fmw[6], fmw[7], grip_lr[0], grip_lr[1]];
        let custom_wmap = if self.custom_correctives.is_empty() {
            None
        } else {
            let mut m = bw.to_weight_map(0.0);
            for (&name, &w) in ALL_MORPH_NAMES.iter().zip(&legacy) {
                if w.is_finite() && w > 0.0 {
                    m.insert(name.to_owned(), w);
                }
            }
            Some(m)
        };
        let leaf = |b: WeightBinding| match b {
            WeightBinding::Atomic(i) => bw.atomic[i],
            WeightBinding::Corrective(i) => bw.corrective[i],
            WeightBinding::Legacy(i) => legacy[i],
            WeightBinding::CustomCorrective(_) | WeightBinding::Zero => 0.0,
        };
        self.bindings.iter().map(|&b| {
            let raw = match b {
                WeightBinding::CustomCorrective(ci) => custom_wmap
                    .as_ref()
                    .map_or(0.0, |m| self.custom_correctives[ci].eval_weight(m)),
                other => leaf(other),
            };
            let w = if raw.is_finite() { raw.clamp(-0.5, 1.5) } else { 0.0 };
            if w.abs() < 1e-6 { 0.0 } else { w }
        }).collect()
    }
}

/// Live persistent GPU morphed mesh buffers & dynamic wrinkle texture overrides for one entity.
pub(crate) struct EntityFacialGpu {
    pub(crate) build_id: u64,
    pub(crate) morph_key: Vec<i16>,
    pub(crate) wrinkle_key: [u8; 9],
    /// True while `part_meshes` carry non-zero deformation; false at rest so draws share the
    /// static base mesh for instancing while keeping `part_meshes` resident for zero-stall reuse.
    pub(crate) morph_active: bool,
    /// Consecutive `window == true` frames this entity stayed at `LOD1+` (retired at
    /// [`FACIAL_LOD_HYSTERESIS_FRAMES`]; `window == false` captures never increment it).
    pub(crate) lod_miss_frames: u8,
    pub(crate) part_meshes: BTreeMap<usize, MeshId>,
    pub(crate) wrinkle_parts: Vec<usize>,
    pub(crate) normal_tex: Option<TextureId>,
    pub(crate) mr_tex: Option<TextureId>,
}

impl EntityFacialGpu {
    pub(crate) fn retire(self, gpu: &mut Gpu) {
        self.part_meshes.into_values().for_each(|m| gpu.retire_mesh(m));
        if let Some(t) = self.normal_tex { gpu.retire_texture(t); }
        if let Some(t) = self.mr_tex { gpu.retire_texture(t); }
    }
}

fn pick_wrinkle<T>(
    map: &BTreeMap<String, Arc<T>>,
    textures: &[(String, Arc<TextureSet>)],
    wrap: fn(Arc<T>) -> WrinkleMapKind,
) -> Option<(String, WrinkleSource)> {
    let find = |prefer_head: bool| {
        map.iter().find_map(|(k, wm)| {
            if prefer_head && !k.contains("head") { return None; }
            let (_, ts) = textures.iter().find(|(tk, _)| tk == k)?;
            let base_normal = ts.normal.as_ref()?.clone();
            Some((k.clone(), WrinkleSource { size: ts.size, base_normal, base_orm: ts.metallic_roughness.clone(), wrinkle: wrap(Arc::clone(wm)) }))
        })
    };
    find(true).or_else(|| find(false))
}

fn collect_shape_bindings(model: &specula_model::Model) -> (Vec<WeightBinding>, Vec<&[MorphDelta]>, Vec<CorrectiveTarget>) {
    let (mut bindings, mut deltas, mut custom) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(lib) = model.extras.blendshapes.as_ref().filter(|l| !l.is_empty()) {
        for mt in lib.atomic.iter().take(MAX_MORPH_SHAPES) {
            bindings.push(resolve_morph_name(&mt.name));
            deltas.push(mt.deltas.as_slice());
        }
        for ct in lib.correctives.iter().take(MAX_MORPH_SHAPES.saturating_sub(bindings.len())) {
            let b = BlendshapeWeights::corrective_index(&ct.name).map_or_else(|| {
                let drivers = ct.drivers.iter().map(|d| match d {
                    CorrectiveDriver::Single(n) => CorrectiveDriver::Single(canonicalize_driver_name(n)),
                    CorrectiveDriver::MeanPair(l, r) => {
                        CorrectiveDriver::MeanPair(canonicalize_driver_name(l), canonicalize_driver_name(r))
                    }
                }).collect();
                custom.push(CorrectiveTarget { name: ct.name.clone(), drivers, deltas: Vec::new() });
                WeightBinding::CustomCorrective(custom.len() - 1)
            }, WeightBinding::Corrective);
            bindings.push(b);
            deltas.push(ct.deltas.as_slice());
        }
    } else {
        for mt in &model.extras.morphs {
            if bindings.len() >= MAX_MORPH_SHAPES { break; }
            let b = if mt.deltas.is_empty() { WeightBinding::Zero } else { resolve_morph_name(&mt.name) };
            if b != WeightBinding::Zero { bindings.push(b); deltas.push(mt.deltas.as_slice()); }
        }
    }
    (bindings, deltas, custom)
}

/// Builds a [`FacialGpuSource`] from `built` and uploads immutable GPU compute morph sources ONCE
/// at model upload time when `blendshapes`, `morphs`, `wrinkle_maps_lr`, or `wrinkle_maps` is
/// non-empty.
pub(crate) fn build_facial_gpu_source(gpu: &mut Gpu, built: &Built) -> Option<Arc<FacialGpuSource>> {
    let model = &built.model;
    let has_blend = model.extras.blendshapes.as_ref().is_some_and(|lib| !lib.is_empty());
    let has_wrinkles = !model.extras.wrinkle_maps_lr.is_empty() || !model.extras.wrinkle_maps.is_empty();
    if !has_blend && model.extras.morphs.is_empty() && !has_wrinkles {
        return None;
    }
    let lod0 = model.lods.first()?;
    let (wrinkle_mat_key, wrinkle_src) =
        pick_wrinkle(&model.extras.wrinkle_maps_lr, &model.extras.textures, WrinkleMapKind::SplitLr)
            .or_else(|| pick_wrinkle(&model.extras.wrinkle_maps, &model.extras.textures, WrinkleMapKind::Legacy))
            .map_or((None, None), |(k, s)| (Some(k), Some(s)));

    let (bindings, shape_deltas, custom_correctives) = collect_shape_bindings(model);
    let (mut parts, mut wrinkle_parts, mut draw_idx) = (Vec::new(), Vec::new(), 0usize);

    for (i, part) in lod0.parts.iter().enumerate() {
        let Some(preset) = model.materials.iter().find(|(n, _)| *n == part.material).map(|(_, p)| p) else {
            continue;
        };
        let textured = built
            .materials
            .get(&part.material)
            .filter(|m| m.textured() && part_has_real_uvs(lod0, i) && preset.kind == MaterialKind::Standard);
        let mut pm = part_mesh(lod0, i, textured.is_some());
        if pm.indices.is_empty() {
            continue;
        }
        let this_draw_idx = draw_idx;
        draw_idx += 1;
        if wrinkle_mat_key.as_deref() == Some(part.material.as_str()) {
            wrinkle_parts.push(this_draw_idx);
        }
        if shape_deltas.is_empty() {
            continue;
        }

        // Global -> part-local vertex remap matching `part_mesh`'s exact insertion order.
        let mut remap = vec![u32::MAX; lod0.positions.len()];
        let mut next_local = 0u32;
        for &v in lod0.part_indices(i) {
            let slot = &mut remap[v as usize];
            if *slot == u32::MAX {
                *slot = next_local;
                next_local += 1;
            }
        }

        let mut per_vert: Vec<Vec<MorphDeltaInput>> = vec![Vec::new(); pm.vertices.len()];
        let mut any_delta = false;
        for (shape_id, deltas) in shape_deltas.iter().enumerate() {
            let sid = shape_id as u32;
            for d in *deltas {
                let lv = remap.get(d.vert as usize).copied().unwrap_or(u32::MAX);
                if lv == u32::MAX || !d.dpos.iter().chain(&d.dnrm).all(|x| x.is_finite()) {
                    continue;
                }
                let list = &mut per_vert[lv as usize];
                if let Some(last) = list.last_mut().filter(|e| e.0 == sid) {
                    for k in 0..3 {
                        last.1[k] += d.dpos[k];
                        last.2[k] += d.dnrm[k];
                    }
                } else {
                    list.push((sid, d.dpos, d.dnrm));
                }
                any_delta = true;
            }
        }

        if any_delta {
            if has_blend {
                if let (Some(skin), Some(rig)) = (pm.skin.as_mut(), model.rig.as_ref()) {
                    remap_facial_skin_to_head(skin, rig);
                }
            }
            let slices: Vec<&[MorphDeltaInput]> = per_vert.iter().map(Vec::as_slice).collect();
            let streams = MeshStreams { skin: pm.skin.as_deref(), uvs: pm.uvs.as_deref(), tangents: pm.tangents.as_deref() };
            if let Ok(morph_src) = gpu.upload_morph_source(&pm.vertices, &pm.indices, &streams, &slices) {
                parts.push(MorphedPartSource { part_idx: this_draw_idx, morph_src });
            }
        }
    }

    if parts.is_empty() && wrinkle_src.is_none() {
        return None;
    }
    Some(Arc::new(FacialGpuSource { parts, bindings, custom_correctives, wrinkle: wrinkle_src, wrinkle_parts }))
}

#[inline]
fn quantize_morph_w(w: f32) -> i16 {
    let c = if w.is_finite() { w.clamp(-0.5, 1.5) } else { 0.0 };
    (c * 255.0 + if c >= 0.0 { 0.5 } else { -0.5 }) as i16
}

#[inline]
fn quantize_wrinkle_w<const N: usize>(w: [f32; N]) -> [u8; N] {
    std::array::from_fn(|i| {
        let c = if w[i].is_finite() { w[i].clamp(0.0, 1.0) } else { 0.0 };
        (c * 255.0 + 0.5) as u8
    })
}

fn upload_wrinkle_textures(gpu: &mut Gpu, ws: &WrinkleSource, ww_lr: WrinkleWeightsLr) -> (Option<TextureId>, Option<TextureId>) {
    let sampler = TextureSampler {
        mag: TextureFilter::Linear, min: TextureFilter::Linear, mipmap: TextureFilter::Linear,
        wrap_u: TextureWrap::ClampToEdge, wrap_v: TextureWrap::ClampToEdge, anisotropy: true,
    };
    let (nrm_px, orm_px) = match &ws.wrinkle {
        WrinkleMapKind::SplitLr(wm) => wm.composite_normal_orm_lr10(&ws.base_normal, &ws.base_orm, ww_lr.to_array10()),
        WrinkleMapKind::Legacy(wm) => wm.composite_normal_orm_lr(&ws.base_normal, &ws.base_orm, ww_lr.to_packed8()),
    };
    let mut upload_rgba = |px: Vec<u8>| -> Option<TextureId> {
        let mips = generate_mips_owned(ws.size, ws.size, TextureFormat::Rgba8Unorm, px).ok()?;
        let refs: Vec<&[u8]> = mips.iter().map(Vec::as_slice).collect();
        gpu.queue_texture_levels(ws.size, ws.size, TextureFormat::Rgba8Unorm, &refs, sampler).ok()
    };
    (upload_rgba(nrm_px), upload_rgba(orm_px))
}

/// Evaluates `au`, `grip_lr` (`[grip_l, grip_r]` in `0..=1`), and `body_psd` (6-channel
/// quaternion-RBF pose-space weights) against `src` and updates `cache_slot` on `gpu` only when
/// quantized morph or split L/R wrinkle weights change. Returns the number of `dispatch_morph`
/// calls issued during this update.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_entity_facial(
    gpu: &mut Gpu,
    build_id: u64,
    src: &FacialGpuSource,
    au: &AuState,
    grip_lr: [f32; 2],
    jaw_override_deg: Option<f32>,
    body_psd: [f32; 6],
    cache_slot: &mut Option<EntityFacialGpu>,
) -> u32 {
    let weights = src.eval_weights(au, grip_lr, jaw_override_deg, body_psd);
    let morph_key: Vec<i16> = weights.iter().map(|&w| quantize_morph_w(w)).collect();
    let ww_lr = solve_wrinkle_zones_lr(au);
    let wrinkle_key = quantize_wrinkle_w(ww_lr.to_array9());
    let any_m = !src.parts.is_empty() && morph_key.iter().any(|&q| q.abs() > 1);
    let any_w = src.wrinkle.is_some() && wrinkle_key.iter().any(|&v| v > 2);

    if cache_slot.as_ref().is_some_and(|e| e.build_id != build_id) {
        if let Some(old) = cache_slot.take() { old.retire(gpu); }
    }
    if cache_slot.is_none() && !any_m && !any_w { return 0; }

    let created = cache_slot.is_none();
    let state = cache_slot.get_or_insert_with(|| EntityFacialGpu {
        build_id, morph_key: Vec::new(), wrinkle_key: [0; 9], morph_active: false, lod_miss_frames: 0,
        part_meshes: BTreeMap::new(), wrinkle_parts: src.wrinkle_parts.clone(), normal_tex: None, mr_tex: None,
    });
    let (morph_dirty, wrinkle_dirty) = (created || state.morph_key != morph_key, created || state.wrinkle_key != wrinkle_key);
    if !morph_dirty && !wrinkle_dirty { return 0; }

    let mut dispatches = 0u32;
    if morph_dirty {
        if any_m {
            for mp in &src.parts {
                let mid = match state.part_meshes.get(&mp.part_idx).copied() {
                    Some(id) => id,
                    None => match gpu.alloc_morphed_mesh(mp.morph_src) {
                        Ok(id) => { state.part_meshes.insert(mp.part_idx, id); id }
                        Err(_) => continue,
                    },
                };
                if gpu.dispatch_morph(mp.morph_src, mid, &weights).is_ok() {
                    dispatches = dispatches.saturating_add(1);
                }
            }
            state.morph_active = !state.part_meshes.is_empty();
        } else if state.morph_active {
            for mp in &src.parts {
                if let Some(&mid) = state.part_meshes.get(&mp.part_idx) {
                    if gpu.dispatch_morph(mp.morph_src, mid, &[]).is_ok() {
                        dispatches = dispatches.saturating_add(1);
                    }
                }
            }
            state.morph_active = false;
        }
        state.morph_key = morph_key;
    }

    if wrinkle_dirty {
        if let Some(old) = state.normal_tex.take() { gpu.retire_texture(old); }
        if let Some(old) = state.mr_tex.take() { gpu.retire_texture(old); }
        if any_w {
            if let Some(ws) = &src.wrinkle {
                (state.normal_tex, state.mr_tex) = upload_wrinkle_textures(gpu, ws, ww_lr);
            }
        }
        state.wrinkle_key = wrinkle_key;
    }

    if state.part_meshes.is_empty() && state.normal_tex.is_none() && state.mr_tex.is_none() {
        *cache_slot = None;
    }
    dispatches
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_anim::facial::Au;
    use specula_gpu::GpuOptions;
    use specula_model::morph::{BlendshapeLibrary, CorrectiveTarget, MorphTarget};
    use specula_model::{Bounds, MaterialPreset, MeshData, Model, ModelExtras, Part};
    use std::path::PathBuf;

    fn sample_built(blendshapes: Option<BlendshapeLibrary>, morphs: Vec<MorphTarget>, wrinkle_mode: u8) -> Built {
        let mk = "skin+__atlas_skin_head_0001".to_owned();
        let mesh = MeshData {
            positions: vec![[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            colors: vec![[200, 160, 140, 255]; 3],
            indices: vec![0, 1, 2],
            parts: vec![Part { material: mk.clone(), first_index: 0, index_count: 3, zone_bit: None }],
            joints: Vec::new(), weights: Vec::new(),
            uvs: vec![[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]],
            tangents: Vec::new(), tri_loops: Vec::new(), ..MeshData::default()
        };
        let mut extras = ModelExtras { blendshapes, morphs, ..ModelExtras::default() };
        if wrinkle_mode > 0 {
            let (mut prim, mut extra) = (vec![128u8; 1024], vec![128u8; 1024]);
            for y in 0..16 {
                for x in 0..16 {
                    let b = (y * 16 + x) * 4;
                    extra[b + 2] = if x >= 8 { 255 } else { 0 };
                    extra[b + 3] = 255;
                    if (4..=12).contains(&y) && (x == 3 || x == 12) { prim[b + 2] = 40; }
                }
            }
            extras.textures.push((mk.clone(), Arc::new(TextureSet {
                name: mk.clone(), size: 16,
                base_color: [200u8, 160, 140, 255].repeat(256),
                normal: Some([128u8, 128, 255, 255].repeat(256)),
                metallic_roughness: [240u8, 140, 0, 255].repeat(256),
                emissive: None, alpha_cutoff: 0.0, hash: 1, work: 1,
            })));
            let wm_lr = Arc::new(WrinkleAtlasLr { size: 16, zones_primary: prim, zones_extra: extra });
            extras.wrinkle_maps.insert(mk.clone(), Arc::new(wm_lr.to_legacy_4zone()));
            if wrinkle_mode == 2 { extras.wrinkle_maps_lr.insert(mk.clone(), wm_lr); }
        }
        let preset = MaterialPreset {
            kind: MaterialKind::Standard, color: [0.8, 0.62, 0.52, 1.0],
            roughness: 0.5, metallic: 0.0, emissive: 0.0, specular: 0.5, opacity: 1.0,
        };
        Built {
            id: 42, content: 1, build_ms: 0.0, style: PathBuf::new(), anims: None, anim_note: None,
            textures: Vec::new(), materials: BTreeMap::new(), warnings: Vec::new(),
            model: Model {
                name: "test_char".into(), bounds: Bounds { min: [0.0; 3], max: [0.1, 0.1, 0.01] },
                open_edges: 0, lods: vec![mesh], lod_ratios: vec![1.0],
                collider: specula_model::Collider::None, materials: vec![(mk, preset)], hash: 1,
                params: Vec::new(), seed: 1, budget: (None, None), notes: Vec::new(), rig: None, extras, wind: None,
            },
        }
    }

    #[test]
    fn gpu_blendshape_library_reuses_persistent_mesh_and_fires_correctives() {
        let mut gpu = Gpu::new_null(&GpuOptions::default()).expect("null gpu");
        let mt = |n: &str, v: u32, d: [f32; 3]| MorphTarget { name: n.into(), deltas: vec![MorphDelta { vert: v, dpos: d, dnrm: [0.0; 3] }] };
        let ct = |n: &str, a: &str, b: &str, v: u32, d: [f32; 3]| CorrectiveTarget {
            name: n.into(),
            drivers: vec![CorrectiveDriver::Single(a.into()), CorrectiveDriver::Single(b.into())],
            deltas: vec![MorphDelta { vert: v, dpos: d, dnrm: [0.0; 3] }],
        };
        let lib = BlendshapeLibrary {
            atomic: vec![
                mt("jawOpen", 0, [0.0, -0.02, 0.0]), mt("mouthSmileL", 0, [0.01, 0.005, 0.0]),
                mt("handGripPadL", 1, [0.0, 0.0, -0.005]), mt("thumbOpposeWebL", 1, [0.004, 0.0, 0.0]),
            ],
            correctives: vec![
                ct("corr_jawOpen_smileL", "jawOpen", "mouthSmileL", 0, [0.0, 0.0, 0.008]),
                ct("corr_gripL_thumbL", "handGripPadL", "thumbOpposeWebL", 1, [0.0, 0.003, 0.0]),
            ],
        };
        let src = build_facial_gpu_source(&mut gpu, &sample_built(Some(lib), Vec::new(), 2)).expect("src");
        assert!(matches!(src.wrinkle.as_ref().map(|w| &w.wrinkle), Some(WrinkleMapKind::SplitLr(_))));

        let (mut slot, rest) = (None, AuState::zero());
        assert_eq!(sync_entity_facial(&mut gpu, 42, &src, &rest, [0.0, 0.0], None, [0.0; 6], &mut slot), 0);
        assert!(slot.is_none());

        let mut au = AuState::zero();
        au.set(Au::Au27, 1.0);
        au.set_lr(Au::Au12, 1.0, 0.0);
        au.set_lr(Au::Au6, 1.0, 0.0);
        assert_eq!(sync_entity_facial(&mut gpu, 42, &src, &au, [1.0, 0.0], None, [0.0; 6], &mut slot), 1);
        let first_mid = slot.as_ref().expect("slot").part_meshes[&0];
        let first_nrm = slot.as_ref().expect("slot").normal_tex.expect("wrinkle normal");
        let verts = gpu.read_morphed_vertices(first_mid).expect("readback");
        assert!(verts[0].position[1] < -0.01 && verts[0].position[2] > 0.005);
        assert!(verts[1].position[0] > 0.103 && verts[1].position[1] > 0.002);

        // Changing grip reuses the EXACT same persistent MeshId and leaves wrinkles untouched.
        assert_eq!(sync_entity_facial(&mut gpu, 42, &src, &au, [0.5, 0.0], None, [0.0; 6], &mut slot), 1);
        assert_eq!(slot.as_ref().expect("slot").part_meshes[&0], first_mid);
        assert_eq!(slot.as_ref().expect("slot").normal_tex, Some(first_nrm));

        // Returning to rest keeps persistent MeshId allocated while resetting vertices & clearing wrinkles.
        assert_eq!(sync_entity_facial(&mut gpu, 42, &src, &rest, [0.0, 0.0], None, [0.0; 6], &mut slot), 1);
        let s = slot.as_ref().expect("persistent slot");
        assert!(!s.morph_active && s.part_meshes[&0] == first_mid && s.normal_tex.is_none());
        assert_eq!(gpu.read_morphed_vertices(first_mid).expect("rest")[0].position, [0.0; 3]);

        // Explicit jaw_override_deg drives elastic companion jawOpen even at neutral AU.
        assert_eq!(sync_entity_facial(&mut gpu, 42, &src, &rest, [0.0, 0.0], Some(24.0), [0.0; 6], &mut slot), 1);
        assert!(gpu.read_morphed_vertices(first_mid).expect("jaw_deg")[0].position[1] < -0.015);

        slot.take().unwrap().retire(&mut gpu);
        src.retire(&mut gpu);
    }

    #[test]
    fn body_psd_rbf_drives_morph_without_facial_controller() {
        let mut gpu = Gpu::new_null(&GpuOptions::default()).expect("null gpu");
        let mt = |n: &str, v: u32, d: [f32; 3]| MorphTarget { name: n.into(), deltas: vec![MorphDelta { vert: v, dpos: d, dnrm: [0.0; 3] }] };
        let lib = BlendshapeLibrary {
            atomic: vec![
                mt("wristTwistPadL", 0, [0.0, 0.0, 0.010]),
                mt("shoulderRaisePadL", 1, [0.0, 0.012, 0.0]),
                mt("hipFlexPadR", 2, [0.0, 0.0, -0.014]),
            ],
            correctives: Vec::new(),
        };
        let src = build_facial_gpu_source(&mut gpu, &sample_built(Some(lib), Vec::new(), 0)).expect("rbf src");
        let mut slot = None;
        let rest = AuState::zero();
        let dispatches = sync_entity_facial(&mut gpu, 42, &src, &rest, [0.0, 0.0], None, [0.8, 0.0, 1.0, 0.0, 0.0, 0.5], &mut slot);
        assert_eq!(dispatches, 1);
        let mid = slot.as_ref().expect("slot").part_meshes[&0];
        let verts = gpu.read_morphed_vertices(mid).expect("readback");
        assert!(verts[0].position[2] > 0.007, "wristTwistPadL delta missing: {:?}", verts[0].position);
        assert!(verts[1].position[1] > 0.010, "shoulderRaisePadL delta missing: {:?}", verts[1].position);
        assert!(verts[2].position[2] < -0.006, "hipFlexPadR delta missing: {:?}", verts[2].position);
        slot.take().unwrap().retire(&mut gpu);
        src.retire(&mut gpu);
    }

    #[test]
    fn legacy_gltf_morphs_and_legacy_wrinkle_fallback_work() {
        let mut gpu = Gpu::new_null(&GpuOptions::default()).expect("null gpu");
        let morphs = vec![
            MorphTarget { name: "au12_smile_fold".into(), deltas: vec![MorphDelta { vert: 0, dpos: [0.02, 0.01, 0.0], dnrm: [0.0; 3] }] },
            MorphTarget { name: "eyeBlinkLeft".into(), deltas: vec![MorphDelta { vert: 2, dpos: [0.0, -0.01, 0.0], dnrm: [0.0; 3] }] },
        ];
        let src = build_facial_gpu_source(&mut gpu, &sample_built(None, morphs, 1)).expect("legacy/gltf");
        assert!(matches!(src.wrinkle.as_ref().map(|w| &w.wrinkle), Some(WrinkleMapKind::Legacy(_))));
        let (mut slot, mut au) = (None, AuState::zero());
        au.set(Au::Au12, 1.0);
        au.set_lr(Au::Au45, 1.0, 0.0);
        au.set_lr(Au::Au6, 1.0, 0.0);
        sync_entity_facial(&mut gpu, 42, &src, &au, [0.0, 0.0], None, [0.0; 6], &mut slot);
        let s = slot.as_ref().expect("slot");
        assert!(s.normal_tex.is_some() && s.mr_tex.is_some());
        let verts = gpu.read_morphed_vertices(s.part_meshes[&0]).expect("readback");
        assert!(verts[0].position[0] > 0.01 && verts[2].position[1] < 0.095);
        slot.take().unwrap().retire(&mut gpu);
        src.retire(&mut gpu);

        // Spherical blinks need the eyelid weights even on a vertex with a folded helper.
        let bone = |name: &str| specula_model::Bone { name: name.into(), parent: None, head: [0.0; 3], tail: [0.0, 0.1, 0.0] };
        let rig = specula_model::Rig {
            bones: vec![
                bone("neck"), bone("head"), bone("jaw"), bone("eyelid_l"),
                bone("chin"), bone("hand_l"), bone("tongue"), bone("lip_up"),
            ],
        };
        let mut skin = vec![
            SkinVertex { joints: [0, 2, 1, 3], weights: [60, 100, 50, 45] },
            SkinVertex { joints: [2, 4, 3, 0], weights: [120, 80, 55, 0] },
            SkinVertex { joints: [5, 0, 0, 0], weights: [255, 0, 0, 0] },
            SkinVertex { joints: [6, 2, 0, 0], weights: [200, 55, 0, 0] },
            SkinVertex { joints: [7, 1, 3, 0], weights: [60, 100, 95, 0] },
        ];
        remap_facial_skin_to_head(&mut skin, &rig);
        assert_eq!(skin[0], SkinVertex { joints: [0, 2, 1, 3], weights: [60, 100, 50, 45] });
        assert_eq!(skin[1], SkinVertex { joints: [2, 3, 0, 0], weights: [200, 55, 0, 0] });
        assert_eq!(skin[2], SkinVertex { joints: [5, 0, 0, 0], weights: [255, 0, 0, 0] });
        assert_eq!(skin[3], SkinVertex { joints: [6, 2, 0, 0], weights: [200, 55, 0, 0] }, "tongue must stay articulated");
        assert_eq!(skin[4], SkinVertex { joints: [1, 3, 0, 0], weights: [160, 95, 0, 0] });
    }

    #[test]
    fn custom_corrective_uses_geometric_mean_and_jaw_deg_normalizes_by_28_8() {
        let mut gpu = Gpu::new_null(&GpuOptions::default()).expect("null gpu");
        let mt = |n: &str| MorphTarget { name: n.into(), deltas: vec![MorphDelta { vert: 0, dpos: [0.01, 0.0, 0.0], dnrm: [0.0; 3] }] };
        let custom_ct = CorrectiveTarget {
            name: "corr_custom_jaw_smile_sneer".into(),
            drivers: vec![
                CorrectiveDriver::Single("jawOpen".into()),
                CorrectiveDriver::Single("mouthSmileLeft".into()),
                CorrectiveDriver::Single("noseSneerL".into()),
            ],
            deltas: vec![MorphDelta { vert: 0, dpos: [0.0, 0.02, 0.0], dnrm: [0.0; 3] }],
        };
        let lib = BlendshapeLibrary {
            atomic: vec![mt("jawOpen"), mt("mouthSmileL"), mt("noseSneerL")],
            correctives: vec![custom_ct.clone()],
        };
        let src = build_facial_gpu_source(&mut gpu, &sample_built(Some(lib), Vec::new(), 0)).expect("src");

        // At 28.8° jaw override, jawOpen must be 1.0 (NOT 28.8 / 24.0 = 1.20 overdrive!).
        let w_full_jaw = src.eval_weights(&AuState::zero(), [0.0; 2], Some(28.8), [0.0; 6]);
        assert!((w_full_jaw[0] - 1.0).abs() < 1e-6, "expected jawOpen=1.0 at 28.8°, got {}", w_full_jaw[0]);

        // At mid-blend (all 3 drivers = 0.5 via 14.4° jaw, AU12_L=0.5, AU9_L=0.5),
        // CustomCorrective must match `CorrectiveTarget::eval_weight` geometric mean `(0.5^3)^(1/3) = 0.5`, NOT `0.125`!
        let mut au = AuState::zero();
        au.set_lr(Au::Au12, 0.5, 0.0);
        au.set_lr(Au::Au9, 0.5, 0.0);
        let ws = src.eval_weights(&au, [0.0; 2], Some(14.4), [0.0; 6]);
        let mut ref_map = BTreeMap::new();
        ref_map.insert("jawOpen".into(), ws[0]);
        ref_map.insert("mouthSmileLeft".into(), ws[1]);
        ref_map.insert("noseSneerL".into(), ws[2]);
        let expected = custom_ct.eval_weight(&ref_map);
        assert!((expected - 0.5).abs() < 1e-5);
        assert!((ws[3] - expected).abs() < 1e-6, "CustomCorrective {} != geometric mean {}", ws[3], expected);
        src.retire(&mut gpu);
    }
}
