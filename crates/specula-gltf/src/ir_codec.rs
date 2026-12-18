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
