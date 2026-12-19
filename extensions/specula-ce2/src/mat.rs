//! Starfield (Creation Engine 2) layered `.mat` JSON exporter using `specula_core::Json`.
//!
//! Maps canonical [`MaterialSlotIR`] PBR metallic-roughness factors and texture references
//! (`_color.dds`, `_normal.dds`, `_rough.dds`, `_metal.dds`, `_ao.dds`, `_emissive.dds`) into
//! deterministic CE2 layered `.mat` `Components` JSON. Emits one base `.mat` sidecar per
//! material slot plus one faction swap `.mat` sidecar for every entry in
//! [`MaterialSlotIR::material_swaps`].

use std::collections::BTreeSet;

use specula_asset_ir::{
    canon_f32, validate_sidecar_path, AlphaModeIR, AssetIR, CodecError, MaterialSlotIR,
    MaterialSwapRef, TextureIR,
};
use specula_core::hash::StableHasher;
use specula_core::Json;

/// Default Creation Engine 2 parent layered shader template for standard metallic-roughness PBR.
pub const CE2_LAYERED_STANDARD_PARENT: &str = "materials/layered/rootmaterials/layeredstandard.mat";

/// Emitted `.mat` sidecar artifact (base or faction swap).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ce2MaterialArtifact {
    pub sidecar_path: String,
    pub material_name: String,
    pub slot_index: usize,
    pub swap_key: Option<String>,
    pub target_material: Option<String>,
    pub json_bytes: Vec<u8>,
}

/// Complete material export output for an [`AssetIR`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialExportSet {
    /// Base `.mat` path indexed by `MaterialSlotIR` slot index.
    pub base_paths: Vec<String>,
    /// All emitted `.mat` sidecars (base materials + faction swaps) in deterministic order.
    pub artifacts: Vec<Ce2MaterialArtifact>,
}

/// Deterministic lowercase ASCII path segment sanitizer safe for [`validate_sidecar_path`].
pub fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if (ch == '_' || ch == '-' || ch == ' ' || ch == '.' || ch == '/' || ch == '\\')
            && !out.is_empty()
            && !prev_sep
        {
            out.push('_');
            prev_sep = true;
        }
    }
    let trimmed = out.trim_matches('_').to_owned();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed
    }
}

fn deterministic_material_id(path: &str) -> String {
    let mut h1 = StableHasher::with_seed(0x4345_324D_4154_3031); // "CE2MAT01"
    h1.write_str(path);
    let a = h1.finish();
    let mut h2 = StableHasher::with_seed(0x4345_324D_4154_3032); // "CE2MAT02"
    h2.write_str(path);
    h2.write_u64(a);
    let b = h2.finish();
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (a >> 32) as u32,
        ((a >> 16) & 0xffff) as u16,
        (a & 0xffff) as u16,
        ((b >> 48) & 0xffff) as u16,
        b & 0xffff_ffff_ffff
    )
}

fn texture_stem(tex: Option<&TextureIR>, fallback_stem: &str) -> String {
    if let Some(t) = tex {
        if let Some(uri) = &t.uri {
            let file = uri.rsplit(['/', '\\']).next().unwrap_or(uri);
            let no_ext = file.split('.').next().unwrap_or(file);
            return sanitize_slug(no_ext, fallback_stem);
        }
        if !t.name.is_empty() {
            let no_ext = t.name.split('.').next().unwrap_or(&t.name);
            return sanitize_slug(no_ext, fallback_stem);
        }
    }
    fallback_stem.to_owned()
}

fn dds_path(asset_slug: &str, stem: &str, suffix: &str) -> String {
    let trimmed = stem
        .strip_suffix("_color")
        .or_else(|| stem.strip_suffix("_normal"))
        .or_else(|| stem.strip_suffix("_rough"))
        .or_else(|| stem.strip_suffix("_metal"))
        .or_else(|| stem.strip_suffix("_ao"))
        .or_else(|| stem.strip_suffix("_emissive"))
        .unwrap_or(stem);
    let clean = sanitize_slug(trimmed, "surface");
    format!("textures/{asset_slug}/{clean}{suffix}")
}

/// Resolved Creation Engine 2 `.dds` texture slot paths for one material.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ce2TextureSlots {
    pub color: Option<String>,
    pub normal: Option<String>,
    pub rough: Option<String>,
    pub metal: Option<String>,
    pub ao: Option<String>,
    pub emissive: Option<String>,
}

fn resolve_texture_slots(
    asset_slug: &str,
    mat_slug: &str,
    slot: &MaterialSlotIR,
    textures: &[TextureIR],
) -> Ce2TextureSlots {
    let get = |idx: Option<usize>| idx.and_then(|i| textures.get(i));
    let color = slot
        .base_color_texture
        .map(|i| dds_path(asset_slug, &texture_stem(get(Some(i)), mat_slug), "_color.dds"));
    let normal = slot
        .normal_texture
        .map(|i| dds_path(asset_slug, &texture_stem(get(Some(i)), mat_slug), "_normal.dds"));
    let (rough, metal) = match slot.metallic_roughness_texture {
        Some(i) => {
            let stem = texture_stem(get(Some(i)), mat_slug);
            (
                Some(dds_path(asset_slug, &stem, "_rough.dds")),
                Some(dds_path(asset_slug, &stem, "_metal.dds")),
            )
        }
        None => (None, None),
    };
    let ao = slot
        .occlusion_texture
        .map(|i| dds_path(asset_slug, &texture_stem(get(Some(i)), mat_slug), "_ao.dds"));
    let emissive = slot
        .emissive_texture
        .map(|i| dds_path(asset_slug, &texture_stem(get(Some(i)), mat_slug), "_emissive.dds"));
    Ce2TextureSlots { color, normal, rough, metal, ao, emissive }
}

fn texture_component(index: usize, binding: &str, path: &str) -> Json {
    Json::obj([
        ("Type", Json::from("BSMaterial::TextureFile")),
        ("Index", Json::from(index)),
        (
            "Data",
            Json::obj([
                ("Slot", Json::from(binding)),
                ("FileName", Json::from(path)),
            ]),
        ),
    ])
}

fn build_components(
    slot: &MaterialSlotIR,
    tex_slots: &Ce2TextureSlots,
    swap_info: Option<(&str, &MaterialSwapRef)>,
) -> Vec<Json> {
    let mut comps = Vec::new();
    let (alpha_mode_str, alpha_cutoff) = match slot.alpha_mode {
        AlphaModeIR::Opaque => ("Opaque", 0.0f32),
        AlphaModeIR::Mask { cutoff } => ("Mask", canon_f32(cutoff)),
        AlphaModeIR::Blend => ("Blend", 0.0f32),
    };

    comps.push(Json::obj([
        ("Type", Json::from("BSMaterial::ShaderModelComponent")),
        ("Index", Json::from(0u32)),
        (
            "Data",
            Json::obj([
                ("FileName", Json::from("1LayerStandard")),
                ("DoubleSided", Json::from(slot.double_sided)),
                ("AlphaMode", Json::from(alpha_mode_str)),
                ("AlphaTestThreshold", Json::from(alpha_cutoff)),
            ]),
        ),
    ]));

    comps.push(Json::obj([
        ("Type", Json::from("BSMaterial::Color")),
        ("Index", Json::from(0u32)),
        (
            "Data",
            Json::obj([
                ("r", Json::from(canon_f32(slot.base_color_factor[0]))),
                ("g", Json::from(canon_f32(slot.base_color_factor[1]))),
                ("b", Json::from(canon_f32(slot.base_color_factor[2]))),
                ("a", Json::from(canon_f32(slot.base_color_factor[3]))),
            ]),
        ),
    ]));

    comps.push(Json::obj([
        ("Type", Json::from("BSMaterial::MaterialParamFloat")),
        ("Index", Json::from(0u32)),
        (
            "Data",
            Json::obj([
                ("Roughness", Json::from(canon_f32(slot.roughness_factor))),
                ("Metallic", Json::from(canon_f32(slot.metallic_factor))),
                ("Specular", Json::from(canon_f32(slot.specular_factor))),
            ]),
        ),
    ]));

    comps.push(Json::obj([
        ("Type", Json::from("BSMaterial::EmissiveSettingsComponent")),
        ("Index", Json::from(0u32)),
        (
            "Data",
            Json::obj([
                ("Enabled", Json::from(slot.emissive_strength > 0.0 || tex_slots.emissive.is_some())),
                (
                    "EmissiveTint",
                    Json::obj([
                        ("r", Json::from(canon_f32(slot.emissive_factor[0]))),
                        ("g", Json::from(canon_f32(slot.emissive_factor[1]))),
                        ("b", Json::from(canon_f32(slot.emissive_factor[2]))),
                    ]),
                ),
                ("EmissiveScale", Json::from(canon_f32(slot.emissive_strength))),
            ]),
        ),
    ]));

    let bindings: [(&str, Option<&str>); 6] = [
        ("Color", tex_slots.color.as_deref()),
        ("Normal", tex_slots.normal.as_deref()),
        ("Roughness", tex_slots.rough.as_deref()),
        ("Metalness", tex_slots.metal.as_deref()),
        ("AO", tex_slots.ao.as_deref()),
        ("Emissive", tex_slots.emissive.as_deref()),
    ];
    for (idx, (binding, maybe_path)) in bindings.into_iter().enumerate() {
        if let Some(p) = maybe_path {
            comps.push(texture_component(idx, binding, p));
        }
    }

    if let Some((swap_key, swap_ref)) = swap_info {
        let tags_json = Json::obj(
            swap_ref.tags.iter().map(|(k, v)| (k.as_str(), Json::from(v.as_str()))),
        );
        comps.push(Json::obj([
            ("Type", Json::from("BSMaterial::MaterialSwapComponent")),
            ("Index", Json::from(0u32)),
            (
                "Data",
                Json::obj([
                    ("SwapKey", Json::from(swap_key)),
                    ("TargetMaterial", Json::from(swap_ref.target_material.as_str())),
                    ("Label", swap_ref.label.as_deref().map_or(Json::Null, Json::from)),
                    ("Tags", tags_json),
                ]),
            ),
        ]));
    }

    comps
}

fn build_mat_json(
    mat_path: &str,
    parent_path: &str,
    slot_name: &str,
    components: Vec<Json>,
) -> Json {
    Json::obj([
        ("Version", Json::from(1u32)),
        (
            "Objects",
            Json::arr([Json::obj([
                ("ID", Json::from(deterministic_material_id(mat_path))),
                ("Name", Json::from(slot_name)),
                ("Parent", Json::from(parent_path)),
                ("Components", Json::arr(components)),
            ])]),
        ),
    ])
}

fn allocate_unique_mat_path(
    used_paths: &mut BTreeSet<String>,
    asset_slug: &str,
    stem: &str,
) -> Result<(String, String), CodecError> {
    let mut candidate_stem = stem.to_owned();
    let mut candidate_path = format!("materials/{asset_slug}/{candidate_stem}.mat");
    if !used_paths.insert(candidate_path.clone()) {
        let mut suffix = 1usize;
        loop {
            candidate_stem = format!("{stem}_{suffix}");
            candidate_path = format!("materials/{asset_slug}/{candidate_stem}.mat");
            if used_paths.insert(candidate_path.clone()) {
                break;
            }
            suffix += 1;
        }
    }
    validate_sidecar_path(&candidate_path)?;
    Ok((candidate_stem, candidate_path))
}

/// Exports all base `.mat` files and faction swap `.mat` sidecars for `asset`.
pub fn export_materials(asset: &AssetIR) -> Result<MaterialExportSet, CodecError> {
    let asset_slug = sanitize_slug(&asset.id, "asset");
    let fallback_slot;
    let slots: &[MaterialSlotIR] = if asset.materials.is_empty() {
        fallback_slot = MaterialSlotIR { name: "default".to_owned(), ..MaterialSlotIR::default() };
        std::slice::from_ref(&fallback_slot)
    } else {
        &asset.materials
    };

    let mut used_paths: BTreeSet<String> = BTreeSet::new();
    let mut base_paths = Vec::with_capacity(slots.len());
    let mut artifacts = Vec::new();

    for (slot_idx, slot) in slots.iter().enumerate() {
        let raw_slug = sanitize_slug(&slot.name, &format!("mat_{slot_idx}"));
        let (mat_slug, base_path) =
            allocate_unique_mat_path(&mut used_paths, &asset_slug, &raw_slug)?;

        let tex_slots = resolve_texture_slots(&asset_slug, &mat_slug, slot, &asset.textures);
        let base_components = build_components(slot, &tex_slots, None);
        let base_json = build_mat_json(
            &base_path,
            CE2_LAYERED_STANDARD_PARENT,
            if slot.name.is_empty() { &mat_slug } else { &slot.name },
            base_components,
        );
        let base_bytes = format!("{}\n", base_json.to_pretty()).into_bytes();

        base_paths.push(base_path.clone());
        artifacts.push(Ce2MaterialArtifact {
            sidecar_path: base_path.clone(),
            material_name: slot.name.clone(),
            slot_index: slot_idx,
            swap_key: None,
            target_material: None,
            json_bytes: base_bytes,
        });

        for (swap_key, swap_ref) in &slot.material_swaps {
            let swap_slug = sanitize_slug(swap_key, "swap");
            let swap_stem = format!("{mat_slug}_swap_{swap_slug}");
            let (_, swap_path) =
                allocate_unique_mat_path(&mut used_paths, &asset_slug, &swap_stem)?;

            let target_stem = sanitize_slug(&swap_ref.target_material, &format!("{mat_slug}_{swap_slug}"));
            let swap_tex = Ce2TextureSlots {
                color: tex_slots.color.as_ref().map(|_| dds_path(&asset_slug, &target_stem, "_color.dds")),
                normal: tex_slots.normal.clone(),
                rough: tex_slots.rough.as_ref().map(|_| dds_path(&asset_slug, &target_stem, "_rough.dds")),
                metal: tex_slots.metal.as_ref().map(|_| dds_path(&asset_slug, &target_stem, "_metal.dds")),
                ao: tex_slots.ao.clone(),
                emissive: tex_slots
                    .emissive
                    .as_ref()
                    .map(|_| dds_path(&asset_slug, &target_stem, "_emissive.dds")),
            };

            let swap_components = build_components(slot, &swap_tex, Some((swap_key.as_str(), swap_ref)));
            let swap_json = build_mat_json(
                &swap_path,
                &base_path,
                &swap_ref.target_material,
                swap_components,
            );
            let swap_bytes = format!("{}\n", swap_json.to_pretty()).into_bytes();
            artifacts.push(Ce2MaterialArtifact {
                sidecar_path: swap_path,
                material_name: slot.name.clone(),
                slot_index: slot_idx,
                swap_key: Some(swap_key.clone()),
                target_material: Some(swap_ref.target_material.clone()),
                json_bytes: swap_bytes,
            });
        }
    }

    Ok(MaterialExportSet { base_paths, artifacts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use specula_asset_ir::{TextureColorSpace, TextureSemantic};

    #[test]
    fn emits_base_and_faction_swap_mat_json_with_all_six_dds_slots() {
        let mut ir = AssetIR::new("starborn_mech");
        ir.textures = vec![
            TextureIR {
                name: "hull_albedo".into(),
                width: 4,
                height: 4,
                color_space: TextureColorSpace::Srgb,
                semantic: TextureSemantic::BaseColor,
                rgba8: vec![255; 64],
                uri: None,
            },
            TextureIR {
                name: "hull_nrm".into(),
                width: 4,
                height: 4,
                color_space: TextureColorSpace::Linear,
                semantic: TextureSemantic::Normal,
                rgba8: vec![128; 64],
                uri: None,
            },
            TextureIR {
                name: "hull_orm".into(),
                width: 4,
                height: 4,
                color_space: TextureColorSpace::Linear,
                semantic: TextureSemantic::MetallicRoughness,
                rgba8: vec![128; 64],
                uri: None,
            },
            TextureIR {
                name: "hull_occ".into(),
                width: 4,
                height: 4,
                color_space: TextureColorSpace::Linear,
                semantic: TextureSemantic::Occlusion,
                rgba8: vec![255; 64],
                uri: None,
            },
            TextureIR {
                name: "hull_glow".into(),
                width: 4,
                height: 4,
                color_space: TextureColorSpace::Srgb,
                semantic: TextureSemantic::Emissive,
                rgba8: vec![0; 64],
                uri: None,
            },
        ];

        let mut swaps = BTreeMap::new();
        swaps.insert(
            "crimson_fleet".into(),
            MaterialSwapRef {
                target_material: "hull_crimson_fleet".into(),
                label: Some("Crimson Fleet".into()),
                tags: BTreeMap::from([("faction".into(), "crimson_fleet".into())]),
            },
        );
        swaps.insert(
            "uc_vanguard".into(),
            MaterialSwapRef {
                target_material: "hull_uc_vanguard".into(),
                label: Some("UC Vanguard".into()),
                tags: BTreeMap::from([("faction".into(), "uc_vanguard".into())]),
            },
        );

        ir.materials.push(MaterialSlotIR {
            name: "Armor_Hull".into(),
            base_color_factor: [0.75, 0.8, 0.85, 1.0],
            metallic_factor: 0.85,
            roughness_factor: 0.35,
            emissive_factor: [0.1, 0.4, 0.9],
            emissive_strength: 2.5,
            specular_factor: 0.6,
            alpha_mode: AlphaModeIR::Mask { cutoff: 0.5 },
            double_sided: true,
            base_color_texture: Some(0),
            normal_texture: Some(1),
            metallic_roughness_texture: Some(2),
            occlusion_texture: Some(3),
            emissive_texture: Some(4),
            material_swaps: swaps,
            extra: BTreeMap::new(),
        });

        let out = export_materials(&ir).expect("export materials");
        assert_eq!(out.base_paths.len(), 1);
        assert_eq!(out.artifacts.len(), 3); // 1 base + 2 faction swaps
        let base_text = std::str::from_utf8(&out.artifacts[0].json_bytes).unwrap();
        for suffix in ["_color.dds", "_normal.dds", "_rough.dds", "_metal.dds", "_ao.dds", "_emissive.dds"] {
            assert!(base_text.contains(suffix), "missing {suffix} in:\n{base_text}");
        }
        let parsed = Json::parse(base_text).expect("valid JSON");
        assert!(parsed.get("Objects").and_then(Json::as_array).is_some());
    }
}
