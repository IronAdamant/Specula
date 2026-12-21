//! Direct `AssetIR` ↔ glTF 2.0 (`.glb` and `.gltf`) codecs implementing
//! [`specula_asset_ir::AssetExporter`] and [`specula_asset_ir::AssetImporter`].
//!
//! Preserves multi-channel UVs (`TEXCOORD_0..3`), MikkTSpace `TANGENT`, linear RGBA `COLOR_0`,
//! 4- and 8-influence skinning (`JOINTS_0`/`1`, `WEIGHTS_0`/`1`), named [`SocketIR`] scene nodes
//! parented to joints or root (with `extras.specula_socket`), `MaterialSlotIR::material_swaps`
//! (both `KHR_materials_variants` and `extras.specula_asset_ir`), and [`ColliderIR`].

mod export_ir;
mod import_ir;

use std::collections::BTreeMap;

use specula_asset_ir::codec::{
    AssetExporter, AssetImporter, CodecError, ExportArtifact, ExportOptions, FormatCapabilities,
    ImportOptions, ImportOutcome,
};
use specula_asset_ir::ir::AssetIR;

/// Binary glTF 2.0 (`.glb`) codec operating directly on [`AssetIR`].
#[derive(Clone, Copy, Debug, Default)]
pub struct GlbCodec;

/// JSON + binary sidecar (`.gltf` + `.bin`) glTF 2.0 codec operating directly on [`AssetIR`].
#[derive(Clone, Copy, Debug, Default)]
pub struct GltfCodec;

fn caps(format_id: &str, display_name: &str, ext: &str) -> FormatCapabilities {
    FormatCapabilities {
        format_id: format_id.to_owned(),
        display_name: display_name.to_owned(),
        file_extensions: vec![ext.to_owned()],
        supports_import: true,
        supports_export: true,
        supports_skinning: true,
        max_skin_influences: 8,
        max_uv_channels: 4,
        supports_vertex_colors: true,
        supports_tangents: true,
        supports_sockets: true,
        supports_colliders: true,
        supports_material_swaps: true,
        max_vertices_per_submesh: None,
    }
}

impl AssetExporter for GlbCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("glb", "glTF 2.0 Binary (.glb)", "glb")
    }

    fn export(&self, asset: &AssetIR, options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        export_ir::export_asset(asset, options, true)
    }
}

impl AssetImporter for GlbCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("glb", "glTF 2.0 Binary (.glb)", "glb")
    }

    fn import(
        &self,
        primary_bytes: &[u8],
        sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        import_ir::import_asset(primary_bytes, sidecars, options)
    }
}

impl AssetExporter for GltfCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("gltf", "glTF 2.0 JSON (.gltf)", "gltf")
    }

    fn export(&self, asset: &AssetIR, options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        export_ir::export_asset(asset, options, false)
    }
}

impl AssetImporter for GltfCodec {
    fn capabilities(&self) -> FormatCapabilities {
        caps("gltf", "glTF 2.0 JSON (.gltf)", "gltf")
    }

    fn import(
        &self,
        primary_bytes: &[u8],
        sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        import_ir::import_asset(primary_bytes, sidecars, options)
    }
}

#[cfg(test)]
mod morph_ir_codec_tests {
    use super::*;
    use specula_asset_ir::ir::{MaterialSlotIR, MorphDeltaIR, MorphTargetIR, SubmeshIR};

    fn sample_morphed_ir() -> AssetIR {
        let mut ir = AssetIR::new("blendshape_head");
        ir.geometry.positions = vec![
            [0.0, 0.0, 0.0],
            [0.1, 0.0, 0.0],
            [0.1, 0.1, 0.0],
            [0.0, 0.1, 0.0],
        ];
        ir.geometry.normals = vec![[0.0, 0.0, 1.0]; 4];
        ir.geometry.indices = vec![0, 1, 2, 0, 2, 3];
        ir.geometry.submeshes = vec![
            SubmeshIR { name: "skin_top".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None },
            SubmeshIR { name: "skin_bot".into(), material_index: 0, first_index: 3, index_count: 3, zone_bit: None },
        ];
        ir.materials.push(MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() });
        ir.morph_targets = vec![
            MorphTargetIR {
                name: "browInnerUp".into(),
                default_weight: 0.35,
                deltas: vec![
                    MorphDeltaIR { vert: 2, dpos: [0.001, 0.009, 0.002], dnrm: [0.01, -0.04, 0.02] },
                    MorphDeltaIR { vert: 3, dpos: [-0.001, 0.009, 0.002], dnrm: [-0.01, -0.04, 0.02] },
                ],
            },
            MorphTargetIR {
                name: "cheekSquintL".into(),
                default_weight: 0.125,
                deltas: vec![
                    MorphDeltaIR { vert: 1, dpos: [0.004, 0.005, 0.003], dnrm: [0.05, 0.02, -0.01] },
                ],
            },
        ];
        ir.canonicalize();
        ir
    }

    #[test]
    fn ir_codec_glb_and_gltf_roundtrip_morph_targets_bit_accurately() {
        let src = sample_morphed_ir();
        let exp_opts = ExportOptions::default();
        let imp_opts = ImportOptions::default();

        // GLB round-trip.
        let glb_art = GlbCodec.export(&src, &exp_opts).expect("GLB export");
        let glb_out = GlbCodec.import(&glb_art.primary_bytes, &glb_art.sidecars, &imp_opts).expect("GLB import");
        assert!(glb_out.warnings.is_empty(), "{:?}", glb_out.warnings);

        // glTF + sidecar .bin round-trip.
        let gltf_art = GltfCodec.export(&src, &exp_opts).expect("glTF export");
        let gltf_out = GltfCodec.import(&gltf_art.primary_bytes, &gltf_art.sidecars, &imp_opts).expect("glTF import");
        assert!(gltf_out.warnings.is_empty(), "{:?}", gltf_out.warnings);

        for (label, dst) in [("glb", &glb_out.asset), ("gltf", &gltf_out.asset)] {
            assert_eq!(dst.morph_targets.len(), src.morph_targets.len(), "{label}");
            for (st, dt) in src.morph_targets.iter().zip(&dst.morph_targets) {
                assert_eq!(dt.name, st.name, "{label}");
                assert!((dt.default_weight - st.default_weight).abs() < 1e-5, "{label}/{} weight", st.name);
                assert_eq!(dt.deltas.len(), st.deltas.len(), "{label}/{} delta count", st.name);
                for (sd, dd) in st.deltas.iter().zip(&dt.deltas) {
                    assert_eq!(dd.vert, sd.vert, "{label}/{}", st.name);
                    for k in 0..3 {
                        assert!((dd.dpos[k] - sd.dpos[k]).abs() < 1e-5, "{label}/{} dpos", st.name);
                        assert!((dd.dnrm[k] - sd.dnrm[k]).abs() < 1e-5, "{label}/{} dnrm", st.name);
                    }
                }
            }
        }
        assert_eq!(glb_out.asset.content_hash(), gltf_out.asset.content_hash());
    }

    #[test]
    fn ir_codec_imports_gltf_sparse_morph_target_accessors() {
        // Build a valid glTF 2.0 JSON with a bufferView-less sparse accessor for morph POSITION.
        let mut bin = Vec::new();
        for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in p { bin.extend_from_slice(&c.to_le_bytes()); }
        }
        let idx_off = bin.len();
        bin.extend_from_slice(&2u16.to_le_bytes());
        while !bin.len().is_multiple_of(4) { bin.push(0); }
        let val_off = bin.len();
        for c in [0.0f32, 0.05, 0.02] { bin.extend_from_slice(&c.to_le_bytes()); }

        let gltf = format!(
            r#"{{
                "asset": {{"version": "2.0"}},
                "buffers": [{{"uri": "sparse.bin", "byteLength": {}}}],
                "bufferViews": [
                    {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                    {{"buffer": 0, "byteOffset": {idx_off}, "byteLength": 2}},
                    {{"buffer": 0, "byteOffset": {val_off}, "byteLength": 12}}
                ],
                "accessors": [
                    {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                    {{"componentType": 5126, "count": 3, "type": "VEC3",
                      "sparse": {{"count": 1,
                        "indices": {{"bufferView": 1, "componentType": 5123}},
                        "values": {{"bufferView": 2}}}}}}
                ],
                "meshes": [{{
                    "name": "sparse_morph",
                    "weights": [0.5],
                    "extras": {{"targetNames": ["tipLift"]}},
                    "primitives": [{{"attributes": {{"POSITION": 0}}, "targets": [{{"POSITION": 1}}]}}]
                }}]
            }}"#,
            bin.len()
        );
        let mut sidecars = BTreeMap::new();
        sidecars.insert("sparse.bin".to_owned(), bin);
        let out = GltfCodec.import(gltf.as_bytes(), &sidecars, &ImportOptions::default()).expect("sparse morph import");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert_eq!(out.asset.morph_targets.len(), 1);
        let mt = &out.asset.morph_targets[0];
        assert_eq!(mt.name, "tipLift");
        assert!((mt.default_weight - 0.5).abs() < 1e-6);
        assert_eq!(mt.deltas.len(), 1);
        assert_eq!(mt.deltas[0].vert, 2);
        assert!((mt.deltas[0].dpos[1] - 0.05).abs() < 1e-6);
        assert!((mt.deltas[0].dpos[2] - 0.02).abs() < 1e-6);
    }
}
