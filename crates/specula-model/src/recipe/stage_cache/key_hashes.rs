//! Deterministic content-hashed stage keys for the 6-stage [`super::StageCache`] pipeline.

use std::collections::BTreeMap;

use specula_core::hash::StableHasher;

use crate::homo::caput::HeadLandmarks;
use crate::homo::forma::caelatura::facs_morphs::{attach_part_tag, is_skin_material, FacialAttachBindings};
use crate::mesh::MeshData;
use crate::pilus::{HairAnchorSet, HairParams};
use crate::recipe::{BuildParams, Recipe};
use crate::rig::Rig;
use crate::vestis::GarmentParams;

#[inline] fn hf32s(h: &mut StableHasher, xs: &[f32]) { for &v in xs { h.write_f32(v + 0.0); } }
#[inline] fn hf64s(h: &mut StableHasher, xs: &[f64]) { for &v in xs { h.write_f64(v + 0.0); } }

/// Full transitive build-level dependency digest (`Style` subset, `dna`, `library`, `seed`,
/// resolved `vars`, `coarse`, `edits`, `tally.caps`, `adapter_is_discrete`, `geometry_only`).
pub fn hash_transitive_build_key(
    recipe: &Recipe, params: &BuildParams, vars: &BTreeMap<String, f64>, seed: u64, coarse: bool, caps: &BTreeMap<String, (u32, u32)>,
) -> u64 {
    let mut h = StableHasher::with_seed(0x7472_616e_7369_7469);
    h.write_str(&recipe.name); h.write_str(recipe.dna.as_deref().unwrap_or(""));
    h.write_u64(seed); h.write_bool(coarse); h.write_bool(params.adapter_is_discrete); h.write_bool(params.geometry_only);
    h.write_u64(vars.len() as u64);
    for (k, &v) in vars { h.write_str(k); h.write_f64(v + 0.0); }
    h.write_u8(params.style.surface_tier.map_or(0, |t| t as u8 + 1)); h.write_u32(params.style.atlas_size.unwrap_or(0));
    for p in &recipe.parts {
        if let Some(m) = &p.material {
            h.write_str(m);
            if let Some(pr) = params.style.materials.get(m) {
                h.write_u8(pr.kind as u8); hf32s(&mut h, &pr.color);
                hf32s(&mut h, &[pr.roughness, pr.metallic, pr.emissive, pr.specular, pr.opacity]);
            }
        }
        if let Some(c) = &p.color { h.write_str(c); if let Some(rgba) = params.style.color(c) { hf32s(&mut h, &rgba); } }
    }
    h.write_u64(params.library.map_or(0, BTreeMap::len) as u64);
    if let Some(lib) = params.library { for (k, v) in lib { h.write_str(k); h.write_str(v); } }
    h.write_u64(recipe.edits.len() as u64);
    for ed in &recipe.edits {
        hf32s(&mut h, &ed.at); h.write_f32(ed.radius + 0.0); h.write_str(&ed.color);
        if let Some(c) = params.style.color(&ed.color) { hf32s(&mut h, &c); }
        h.write_f32(ed.amount + 0.0);
    }
    h.write_u64(caps.len() as u64);
    for (k, &(r, m)) in caps { h.write_str(k); h.write_u32(r); h.write_u32(m); }
    h.finish()
}

/// Stage-4a content key over ONLY body-local geometry, canonical part roles, skinning weights,
/// eye UVs, loop tags, head landmarks, and base rig (100% invariant to hair/beard/garment/material).
pub(crate) fn hash_stage4a_key(body_mesh: &MeshData, lm: &HeadLandmarks, base_rig: Option<&Rig>) -> u64 {
    let mut h = StableHasher::with_seed(0x7374_6167_6534_6100);
    h.write_u64(body_mesh.positions.len() as u64);
    for p in &body_mesh.positions { hf32s(&mut h, p); }
    for n in &body_mesh.normals { hf32s(&mut h, n); }
    h.write_u64(body_mesh.indices.len() as u64);
    for &idx in &body_mesh.indices { h.write_u32(idx); }
    h.write_u64(body_mesh.parts.len() as u64);
    let has_uvs = body_mesh.uvs.len() == body_mesh.positions.len();
    for p in &body_mesh.parts {
        let ml = p.material.to_ascii_lowercase();
        let role: u8 = u8::from(is_skin_material(&p.material)) | (u8::from(ml.contains("eye")) << 1)
            | (u8::from(ml.contains("oral")) << 2)
            | (u8::from(ml.contains("teeth") || ml.contains("tooth") || ml.contains("enamel") || ml.contains("dental")) << 3)
            | (u8::from(p.material == "__specula_teeth") << 4);
        h.write_u8(role); h.write_u32(p.first_index); h.write_u32(p.index_count); h.write_u8(p.zone_bit.unwrap_or(255));
        if has_uvs && ml.contains("eye") {
            let e0 = (p.first_index as usize + p.index_count as usize).min(body_mesh.indices.len());
            for &vi in &body_mesh.indices[p.first_index as usize..e0] {
                if let Some(uv) = body_mesh.uvs.get(vi as usize) { h.write_f32(uv[1] + 0.0); }
            }
        }
    }
    h.write_u64(body_mesh.joints.len() as u64);
    for (j, w) in body_mesh.joints.iter().zip(&body_mesh.weights) { h.write_bytes(j); h.write_bytes(w); }
    h.write_u64(body_mesh.tri_loops.len() as u64);
    for lp in &body_mesh.tri_loops { h.write_str(lp.as_deref().unwrap_or("")); }
    let HeadLandmarks {
        points, head_origin, vertex, neck_head, neck_base_half, neck_mid_radius, neck_bottom_y,
        head_half, head_square, eye_radius, eye_opening, eye_height, nose_root,
        ear_length, ear_breadth, ear_protrusion, ear_thickness, face_scale,
    } = lm;
    h.write_u64(points.len() as u64);
    for (k, &v) in points { h.write_str(k); hf64s(&mut h, &v); }
    hf64s(&mut h, head_origin);
    hf64s(&mut h, vertex);
    hf64s(&mut h, neck_head);
    hf64s(&mut h, neck_base_half);
    hf64s(&mut h, head_half);
    hf64s(&mut h, &[
        *neck_mid_radius, *neck_bottom_y, *head_square, *eye_radius, *eye_opening, *eye_height,
        *nose_root, *ear_length, *ear_breadth, *ear_protrusion, *ear_thickness, *face_scale,
    ]);
    if let Some(r) = base_rig { h.write_u8(1); r.hash_into(&mut h); } else { h.write_u8(0); }
    h.finish()
}

/// Shift-invariant Stage-4b wrap key over `stage4a_key`, compact facial-attachment topology/verts,
/// body-relative `FacialAttachBindings`, and referenced rig bones (100% hit on scalp hair, garment,
/// prop, material, and part-reordering edits!).
#[allow(clippy::too_many_arguments)]
pub(crate) fn hash_stage4b_key(
    stage4a_key: u64, body_vertex_offset: u32, body_vertex_count: usize, assembled: &MeshData,
    attach_verts: &[u32], attach: Option<&FacialAttachBindings>, rig: Option<&Rig>, base_bone_count: usize,
) -> Option<u64> {
    let body_end = body_vertex_offset.checked_add(body_vertex_count as u32)?;
    if attach_verts.iter().any(|&v| v >= body_vertex_offset && v < body_end) { return None; }
    let mut h = StableHasher::with_seed(0x7374_6167_6534_6200);
    h.write_u64(stage4a_key);
    match attach {
        Some(b) => { h.write_u8(1); if !b.hash_relative_into(&mut h, body_vertex_offset, body_vertex_count, attach_verts) { return None; } }
        None => h.write_u8(0),
    }
    for p in &assembled.parts {
        let Some(tag) = attach_part_tag(&p.material) else { continue };
        h.write_u8(tag); h.write_u32(p.index_count);
        let e0 = (p.first_index as usize + p.index_count as usize).min(assembled.indices.len());
        for &vi in &assembled.indices[p.first_index as usize..e0] { h.write_u32(attach_verts.binary_search(&vi).ok()? as u32); }
    }
    let mut extra_bones: Vec<u8> = Vec::new();
    h.write_u64(attach_verts.len() as u64);
    for &vi in attach_verts {
        let i = vi as usize;
        hf32s(&mut h, &assembled.positions[i]); hf32s(&mut h, &assembled.normals[i]);
        if i < assembled.joints.len() {
            h.write_bytes(&assembled.joints[i]); h.write_bytes(&assembled.weights[i]);
            for k in 0..4 { if assembled.weights[i][k] > 0 && assembled.joints[i][k] as usize >= base_bone_count { extra_bones.push(assembled.joints[i][k]); } }
        }
    }
    if let Some(r) = rig {
        let base_n = base_bone_count.min(r.bones.len());
        h.write_u8(1); h.write_u64(base_n as u64);
        for b in &r.bones[..base_n] { h.write_str(&b.name); hf32s(&mut h, &b.head); hf32s(&mut h, &b.tail); }
        extra_bones.sort_unstable(); extra_bones.dedup();
        h.write_u64(extra_bones.len() as u64);
        for bi in extra_bones {
            if let Some(b) = r.bones.get(bi as usize) {
                h.write_u8(bi); h.write_str(&b.name); h.write_u64(b.parent.map_or(u64::MAX, |p| p as u64));
                hf32s(&mut h, &b.head); hf32s(&mut h, &b.tail);
            }
        }
    } else { h.write_u8(0); }
    Some(h.finish())
}

/// Stage-5 key for a `pilus` hair/beard/brow/lash build.
pub(crate) fn hash_pilus_key(params: &HairParams, anchors: &HairAnchorSet, lod: usize, path: &str, coarse: bool) -> u64 {
    let mut h = StableHasher::with_seed(0x7374_6167_6535_7069);
    h.write_str(path); h.write_bool(coarse); h.write_u64(lod as u64); h.write_str(params.style.as_str());
    hf64s(&mut h, &[params.length_m, params.density, params.volume, params.eumelanin, params.pheomelanin]);
    h.write_str(params.curl_class.as_str());
    h.write_u8(params.part as u8); h.write_u8(params.whorl as u8); h.write_u8(params.morph as u8);
    h.write_u8(match params.cards { None => 0, Some(false) => 1, Some(true) => 2 });
    if let Some(d) = params.dye_tint { h.write_u8(1); hf32s(&mut h, &d); } else { h.write_u8(0); }
    h.write_u64(params.seed); h.write_u64(anchors.content_hash());
    h.finish()
}

/// Stage-5 key for a `garment` build anchored to a host body hash.
pub(crate) fn hash_garment_key(host_hash: u64, gp: &GarmentParams, path: &str, coarse: bool) -> u64 {
    let mut h = StableHasher::with_seed(0x7374_6167_6535_6761);
    h.write_u64(host_hash); h.write_str(path); h.write_bool(coarse); h.write_str(gp.preset.as_str());
    for opt in [gp.ease_m, gp.thickness_m, gp.hem, gp.sleeve_len] {
        if let Some(v) = opt { h.write_u8(1); h.write_f32(v + 0.0); } else { h.write_u8(0); }
    }
    h.write_u8(gp.collar as u8); h.write_u8(gp.fabric.map_or(255, |f| f as u8)); h.write_u8(gp.side as u8);
    h.write_bool(gp.chains); hf32s(&mut h, &gp.color);
    if let Some(tc) = gp.trim_color { h.write_u8(1); hf32s(&mut h, &tc); } else { h.write_u8(0); }
    h.finish()
}
