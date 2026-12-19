//! Isolated, zero-dependency, native-Rust Starfield (Creation Engine 2) asset exporter
//! (`specula-ce2`) with modular Bethesda `.nif` extensibility (`BSVersion 172` Starfield,
//! `BSVersion 130` Fallout 4, `BSVersion 100` Skyrim SE).
//!
//! Publicly **export-only**: implements [`specula_asset_ir::AssetExporter`] via
//! [`StarfieldExporter`] and emits:
//! - Primary binary `.nif` (`BSVersion 172`, `BSFadeNode`, bone & `AP_*` socket `NiNode`s,
//!   `BSConnectPoint::Parents`, `BSGeometry`, `SkinAttach`, `BSSkin::BoneData`,
//!   `BSLightingShaderProperty`).
//! - External binary `.mesh` geometry sidecars (`<= 65,535` vertices, spatial-locality meshlets
//!   `<= 64` vertices / `<= 126` triangles, quantized positions, 10-10-10-2 normals & tangents,
//!   IEEE-754 `f16` UVs, RGBA8 colors, 4/8-influence skinning).
//! - Layered `.mat` JSON base materials and faction swap `.mat` sidecars.
//! - `specula.mod_manifest.v1` JSON and TOML sidecars with `SF1Edit`/CK2 `OMOD`/`COBJ`/`KYWD`
//!   record hints.
//!
//! An internal `#[cfg(test)]` binary reader verifies round-trip geometric, socket, material,
//! and byte-determinism invariants strictly during automated test runs.

#![forbid(unsafe_code)]

pub mod mat;
pub mod mesh_ce2;
pub mod mesh_pack;
pub mod nif;
pub mod space;

#[cfg(test)]
pub(crate) mod test_reader;

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{
    validate_sidecar_path, AssetExporter, AssetIR, AssetManifest, CodecError, ExportArtifact,
    ExportOptions, FormatCapabilities, MetaValue,
};

use crate::mat::{export_materials, sanitize_slug, MaterialExportSet};
use crate::mesh_ce2::{
    encode_ce2_meshes, run_prewrite_audit, EncodedCe2Mesh, SubmeshPartitionMode,
    CE2_MAX_VERTICES_PER_MESH,
};
use crate::nif::{
    write_nif_scene, NifGeometryInput, NifLodMeshRef, StarfieldNifCodec, STARFIELD_BS_VERSION,
};

/// Configuration knobs for [`StarfieldExporter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ce2ExportConfig {
    /// Policy when a mesh exceeds 65,535 vertices (`Reject` by default, or `Partition`).
    pub partition_mode: SubmeshPartitionMode,
    /// Reject UVs outside `[0, 1]` during the pre-write `AuditEngine` pass.
    pub strict_uv_unit_square: bool,
    /// Emit `specula.mod_manifest.v1` JSON sidecar (`manifests/<slug>.manifest.json`).
    pub emit_manifest_json: bool,
    /// Emit `specula.mod_manifest.v1` TOML sidecar (`manifests/<slug>.manifest.toml`).
    pub emit_manifest_toml: bool,
    /// Prefix used for `SF1Edit` / Creation Kit 2 EditorID hints (`OMOD`/`COBJ`/`KYWD`).
    pub editor_id_prefix: String,
}

impl Default for Ce2ExportConfig {
    fn default() -> Self {
        Ce2ExportConfig {
            partition_mode: SubmeshPartitionMode::Reject,
            strict_uv_unit_square: false,
            emit_manifest_json: true,
            emit_manifest_toml: true,
            editor_id_prefix: "SPECULA".to_owned(),
        }
    }
}

/// Publicly export-only Starfield (Creation Engine 2) [`AssetExporter`].
#[derive(Clone, Debug, Default)]
pub struct StarfieldExporter {
    config: Ce2ExportConfig,
}

impl StarfieldExporter {
    pub fn new() -> Self {
        StarfieldExporter::default()
    }

    pub fn with_config(config: Ce2ExportConfig) -> Self {
        StarfieldExporter { config }
    }

    pub fn config(&self) -> &Ce2ExportConfig {
        &self.config
    }
}

fn editor_id_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "Asset".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn build_record_hints(
    asset: &AssetIR,
    prefix: &str,
    nif_rel_path: &str,
    mats: &MaterialExportSet,
) -> BTreeMap<String, MetaValue> {
    let mut hints = BTreeMap::new();
    let asset_tok = editor_id_token(&asset.id);
    let prefix_tok = editor_id_token(prefix);

    hints.insert("target".to_owned(), MetaValue::Str("starfield_ce2".to_owned()));
    hints.insert("bs_version".to_owned(), MetaValue::Int(i64::from(STARFIELD_BS_VERSION)));
    hints.insert("coordinate_system".to_owned(), MetaValue::Str("right_handed_z_up_meters".to_owned()));
    hints.insert("unit_scale".to_owned(), MetaValue::Float(1.0));
    hints.insert("primary_nif".to_owned(), MetaValue::Str(nif_rel_path.to_owned()));
    hints.insert(
        "sf1edit_record_types".to_owned(),
        MetaValue::Array(vec![
            MetaValue::Str("OMOD".to_owned()),
            MetaValue::Str("COBJ".to_owned()),
            MetaValue::Str("KYWD".to_owned()),
        ]),
    );

    // KYWD attach-point hints for every socket (AP_* / Bone_*).
    let mut kywd_entries = Vec::new();
    for s in &asset.sockets {
        let mut entry = BTreeMap::new();
        entry.insert("record_type".to_owned(), MetaValue::Str("KYWD".to_owned()));
        entry.insert(
            "editor_id".to_owned(),
            MetaValue::Str(format!("KYWD_{prefix_tok}_{asset_tok}_{}", editor_id_token(&s.name))),
        );
        entry.insert("attach_point".to_owned(), MetaValue::Str(s.name.clone()));
        if let Some(pj) = &s.parent_joint {
            entry.insert("parent_bone".to_owned(), MetaValue::Str(pj.clone()));
        }
        kywd_entries.push(MetaValue::Map(entry));
    }
    hints.insert("kywd_attach_points".to_owned(), MetaValue::Array(kywd_entries));

    // OMOD + COBJ hints for every faction material swap.
    let mut omod_entries = Vec::new();
    let mut cobj_entries = Vec::new();
    for art in &mats.artifacts {
        let Some(swap_key) = &art.swap_key else {
            continue;
        };
        let swap_tok = editor_id_token(swap_key);
        let slot_tok = editor_id_token(&art.material_name);
        let omod_edid = format!("OMOD_{prefix_tok}_{asset_tok}_{slot_tok}_{swap_tok}");
        let cobj_edid = format!("COBJ_{prefix_tok}_{asset_tok}_{slot_tok}_{swap_tok}");
        let base_mat = mats.base_paths.get(art.slot_index).cloned().unwrap_or_default();

        let mut omod = BTreeMap::new();
        omod.insert("record_type".to_owned(), MetaValue::Str("OMOD".to_owned()));
        omod.insert("editor_id".to_owned(), MetaValue::Str(omod_edid.clone()));
        omod.insert("material_slot".to_owned(), MetaValue::Str(art.material_name.clone()));
        omod.insert("swap_key".to_owned(), MetaValue::Str(swap_key.clone()));
        omod.insert("base_material".to_owned(), MetaValue::Str(base_mat));
        omod.insert("swap_material".to_owned(), MetaValue::Str(art.sidecar_path.clone()));
        if let Some(target_mat) = &art.target_material {
            omod.insert("target_material".to_owned(), MetaValue::Str(target_mat.clone()));
        }
        omod_entries.push(MetaValue::Map(omod));

        let mut cobj = BTreeMap::new();
        cobj.insert("record_type".to_owned(), MetaValue::Str("COBJ".to_owned()));
        cobj.insert("editor_id".to_owned(), MetaValue::Str(cobj_edid));
        cobj.insert("created_object_omod".to_owned(), MetaValue::Str(omod_edid));
        cobj.insert("workbench_keyword".to_owned(), MetaValue::Str("WorkbenchSpacesuitKeyword".to_owned()));
        cobj_entries.push(MetaValue::Map(cobj));
    }
    hints.insert("omod_material_swaps".to_owned(), MetaValue::Array(omod_entries));
    hints.insert("cobj_recipes".to_owned(), MetaValue::Array(cobj_entries));

    hints
}

fn resolve_partition_mode(config: &Ce2ExportConfig, options: &ExportOptions) -> SubmeshPartitionMode {
    match options.extra.get("ce2.partition_oversized_mesh") {
        Some(MetaValue::Bool(true)) => SubmeshPartitionMode::Partition,
        Some(MetaValue::Bool(false)) => SubmeshPartitionMode::Reject,
        _ => config.partition_mode,
    }
}

fn resolve_strict_uv(config: &Ce2ExportConfig, options: &ExportOptions) -> bool {
    match options.extra.get("ce2.strict_uv_unit_square") {
        Some(MetaValue::Bool(v)) => *v,
        _ => config.strict_uv_unit_square,
    }
}

impl AssetExporter for StarfieldExporter {
    fn capabilities(&self) -> FormatCapabilities {
        FormatCapabilities {
            format_id: "starfield_ce2".to_owned(),
            display_name: "Starfield (Creation Engine 2 NIF + MESH + MAT)".to_owned(),
            file_extensions: vec!["nif".to_owned()],
            supports_import: false,
            supports_export: true,
            supports_skinning: true,
            max_skin_influences: 8,
            max_uv_channels: 2,
            supports_vertex_colors: true,
            supports_tangents: true,
            supports_sockets: true,
            supports_colliders: false,
            supports_material_swaps: true,
            max_vertices_per_submesh: Some(CE2_MAX_VERTICES_PER_MESH as u32),
        }
    }

    fn export(&self, asset: &AssetIR, options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        options.limits.validate_ir(asset)?;
        if let Some(skel) = &asset.skeleton {
            skel.validate().map_err(|e| CodecError::validation_failed("skeleton", e))?;
        }

        let mut working = asset.clone();
        if options.canonicalize {
            working.canonicalize();
        }
        if !options.include_sockets {
            working.sockets.clear();
        }

        let partition_mode = resolve_partition_mode(&self.config, options);
        let strict_uv = resolve_strict_uv(&self.config, options);
        let (audit_report, warnings) = run_prewrite_audit(&working, partition_mode, strict_uv)?;

        let asset_slug = sanitize_slug(&working.id, "asset");
        let primary_nif_rel = format!("meshes/{asset_slug}/{asset_slug}.nif");
        validate_sidecar_path(&primary_nif_rel)?;

        // 1. Export layered `.mat` base & faction swap sidecars.
        let mat_set = export_materials(&working)?;

        // 2. Encode primary geometry (and optional LODs) into external `.mesh` binaries.
        let lod0_parts: Vec<EncodedCe2Mesh> =
            encode_ce2_meshes(&working.geometry, working.coordinate_system, partition_mode)?;

        let mut sidecars: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut emitted_sidecars: BTreeSet<String> = BTreeSet::new();
        let mut export_paths: BTreeMap<String, String> = BTreeMap::new();
        export_paths.insert("primary_nif".to_owned(), primary_nif_rel.clone());

        let mut insert_sidecar =
            |sidecars: &mut BTreeMap<String, Vec<u8>>, path: String, bytes: Vec<u8>| -> Result<(), CodecError> {
                validate_sidecar_path(&path)?;
                if !emitted_sidecars.insert(path.clone()) {
                    return Err(CodecError::invalid_path(
                        path,
                        "duplicate sidecar path emitted during CE2 export",
                    ));
                }
                sidecars.insert(path, bytes);
                Ok(())
            };

        let mut part_paths: Vec<String> = Vec::with_capacity(lod0_parts.len());
        for part in &lod0_parts {
            let mesh_path = if lod0_parts.len() == 1 {
                format!("geometries/{asset_slug}/{asset_slug}.mesh")
            } else {
                format!("geometries/{asset_slug}/{asset_slug}_part{}.mesh", part.part_index)
            };
            insert_sidecar(&mut sidecars, mesh_path.clone(), part.bytes.clone())?;
            export_paths.insert(format!("mesh_lod0_part{}", part.part_index), mesh_path.clone());
            part_paths.push(mesh_path);
        }

        // Encode optional coarser LOD meshes; reject multi-part LODs explicitly rather than dropping parts.
        let mut extra_lod_refs: Vec<NifLodMeshRef> = Vec::new();
        for (li, lod_geom) in working.lods.iter().enumerate() {
            let encoded_lods = encode_ce2_meshes(lod_geom, working.coordinate_system, partition_mode)?;
            if encoded_lods.len() > 1 {
                return Err(CodecError::limit_exceeded(
                    format!("lods[{li}]"),
                    format!(
                        "LOD {} partitioned into {} parts; CE2 external LOD slots require <= {CE2_MAX_VERTICES_PER_MESH} vertices in a single .mesh",
                        li + 1,
                        encoded_lods.len()
                    ),
                ));
            }
            if let Some(first) = encoded_lods.first() {
                let lod_path = format!("geometries/{asset_slug}/{asset_slug}_lod{}.mesh", li + 1);
                insert_sidecar(&mut sidecars, lod_path.clone(), first.bytes.clone())?;
                export_paths.insert(format!("mesh_lod{}", li + 1), lod_path.clone());
                extra_lod_refs.push(NifLodMeshRef {
                    mesh_path: lod_path,
                    mesh_hash: first.content_hash,
                    vertex_count: first.vertex_count,
                    triangle_count: first.triangle_count,
                    meshlet_count: first.meshlet_count,
                });
            }
        }

        // Register all `.mat` sidecars.
        for mat_art in &mat_set.artifacts {
            insert_sidecar(&mut sidecars, mat_art.sidecar_path.clone(), mat_art.json_bytes.clone())?;
            let base_key = match &mat_art.swap_key {
                None => format!("mat_base_{}", mat_art.slot_index),
                Some(sk) => format!("mat_swap_{}_{}", mat_art.slot_index, sanitize_slug(sk, "swap")),
            };
            let key = if !export_paths.contains_key(&base_key) {
                base_key
            } else {
                let mut suffix = 1usize;
                loop {
                    let cand = format!("{base_key}_{suffix}");
                    if !export_paths.contains_key(&cand) {
                        break cand;
                    }
                    suffix += 1;
                }
            };
            export_paths.insert(key, mat_art.sidecar_path.clone());
        }

        // 3. Build NIF geometry descriptors linking each submesh to its `.mesh` and `.mat`.
        let mut nif_geoms: Vec<NifGeometryInput<'_>> = Vec::new();
        for (part, mesh_path) in lod0_parts.iter().zip(part_paths.iter()) {
            let mut lod_refs = Vec::with_capacity(1 + extra_lod_refs.len());
            lod_refs.push(NifLodMeshRef {
                mesh_path: mesh_path.clone(),
                mesh_hash: part.content_hash,
                vertex_count: part.vertex_count,
                triangle_count: part.triangle_count,
                meshlet_count: part.meshlet_count,
            });
            if lod0_parts.len() == 1 {
                lod_refs.extend(extra_lod_refs.iter().cloned());
            }

            let sphere = [
                part.sphere_center[0],
                part.sphere_center[1],
                part.sphere_center[2],
                part.sphere_radius,
            ];

            if part.submeshes.is_empty() {
                let mat_path = mat_set
                    .base_paths
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("materials/{asset_slug}/default.mat"));
                nif_geoms.push(NifGeometryInput {
                    node_name: format!("{asset_slug}_geom_{}", part.part_index),
                    submesh_index: 0,
                    first_index: 0,
                    index_count: part.triangle_count * 3,
                    material_slot_index: 0,
                    material_path: mat_path,
                    bounding_sphere: sphere,
                    geometry: &working.geometry,
                    lod_meshes: lod_refs,
                });
            } else {
                for (si, sub) in part.submeshes.iter().enumerate() {
                    let mat_idx = sub.material_index.min(mat_set.base_paths.len().saturating_sub(1));
                    let mat_path = mat_set.base_paths[mat_idx].clone();
                    let node_name = if sub.name.is_empty() {
                        format!("{asset_slug}_submesh_{si}")
                    } else if lod0_parts.len() == 1 {
                        sub.name.clone()
                    } else {
                        format!("{}_part{}", sub.name, part.part_index)
                    };
                    nif_geoms.push(NifGeometryInput {
                        node_name,
                        submesh_index: si as u32,
                        first_index: sub.first_index,
                        index_count: sub.index_count,
                        material_slot_index: mat_idx,
                        material_path: mat_path,
                        bounding_sphere: sphere,
                        geometry: &working.geometry,
                        lod_meshes: lod_refs.clone(),
                    });
                }
            }
        }

        // 4. Emit binary Starfield `.nif` (`BSVersion 172`).
        let nif_codec = StarfieldNifCodec;
        let nif_out = write_nif_scene(&working, &nif_geoms, &nif_codec)?;

        // 5. Emit `specula.mod_manifest.v1` JSON & TOML sidecars for SF1Edit/CK2.
        let json_manifest_path = format!("manifests/{asset_slug}.manifest.json");
        let toml_manifest_path = format!("manifests/{asset_slug}.manifest.toml");
        if self.config.emit_manifest_json {
            validate_sidecar_path(&json_manifest_path)?;
            export_paths.insert("manifest_json".to_owned(), json_manifest_path.clone());
        }
        if self.config.emit_manifest_toml {
            validate_sidecar_path(&toml_manifest_path)?;
            export_paths.insert("manifest_toml".to_owned(), toml_manifest_path.clone());
        }

        let record_hints = build_record_hints(
            &working,
            &self.config.editor_id_prefix,
            &primary_nif_rel,
            &mat_set,
        );
        let manifest = AssetManifest::from_ir_and_audit(
            &working,
            &audit_report,
            export_paths,
            record_hints,
        );
        if self.config.emit_manifest_json {
            insert_sidecar(
                &mut sidecars,
                json_manifest_path,
                format!("{}\n", manifest.to_json_pretty()).into_bytes(),
            )?;
        }
        if self.config.emit_manifest_toml {
            insert_sidecar(&mut sidecars, toml_manifest_path, manifest.to_toml().into_bytes())?;
        }

        let artifact = ExportArtifact {
            format_id: "starfield_ce2".to_owned(),
            primary_extension: "nif".to_owned(),
            primary_bytes: nif_out.bytes,
            sidecars,
            warnings,
        };
        artifact.validate(&options.limits)?;
        Ok(artifact)
    }
}
