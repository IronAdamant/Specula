//! OpenUSD Binary Crate (`.usdc`) codec boundary stub for Stage B.2.
//!
//! Specula strictly forbids third-party dependencies and C++ SDK linkage (no Pixar OpenUSD SDK).
//! A pure-Rust Crate v0.8+ binary reader/writer (table of contents, LZ4 decompression, integer
//! coding, structural specs, field sets, and path/token deduplication) is planned for Stage B.2.
//! Until then, [`UsdcCodec`] exposes accurate [`FormatCapabilities`] and returns structured
//! [`CodecError`] values at the codec boundary.

use std::collections::BTreeMap;

use specula_asset_ir::codec::{
    AssetExporter, AssetImporter, CodecError, CodecErrorCode, ExportArtifact, ExportOptions,
    FormatCapabilities, ImportOptions, ImportOutcome,
};
use specula_asset_ir::ir::AssetIR;

/// Eight-byte magic header prefix of OpenUSD Binary Crate (`.usdc`) files.
pub const USDC_MAGIC: &[u8; 8] = b"PXR-USDC";

/// Returns `true` when `bytes` begins with the OpenUSD Binary Crate (`PXR-USDC`) magic header.
pub fn is_usdc_magic(bytes: &[u8]) -> bool {
    bytes.len() >= USDC_MAGIC.len() && &bytes[..USDC_MAGIC.len()] == USDC_MAGIC
}

const USDC_BOUNDARY_MSG: &str = "OpenUSD binary Crate (.usdc, v0.8+) codec is not yet implemented \
(Stage B.2 pure-Rust boundary; zero C++ Pixar SDK); use ASCII .usda via UsdaCodec";

/// Boundary placeholder for the future zero-dependency OpenUSD Binary Crate (`.usdc`) codec.
#[derive(Clone, Copy, Debug, Default)]
pub struct UsdcCodec;

impl UsdcCodec {
    /// Returns the declared capabilities for `.usdc`.
    ///
    /// Both `supports_import` and `supports_export` report `false` until Stage B.2 implements
    /// the pure-Rust Crate v0.8+ binary codec.
    pub fn caps() -> FormatCapabilities {
        FormatCapabilities {
            format_id: "usdc".to_owned(),
            display_name: "OpenUSD Binary Crate (.usdc)".to_owned(),
            file_extensions: vec!["usdc".to_owned()],
            supports_import: false,
            supports_export: false,
            supports_skinning: false,
            max_skin_influences: 0,
            max_uv_channels: 0,
            supports_vertex_colors: false,
            supports_tangents: false,
            supports_sockets: false,
            supports_colliders: false,
            supports_material_swaps: false,
            max_vertices_per_submesh: None,
        }
    }
}

impl AssetExporter for UsdcCodec {
    fn capabilities(&self) -> FormatCapabilities {
        UsdcCodec::caps()
    }

    fn export(&self, _asset: &AssetIR, _options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        Err(CodecError::new(CodecErrorCode::UnsupportedFormat, "usdc", USDC_BOUNDARY_MSG))
    }
}

impl AssetImporter for UsdcCodec {
    fn capabilities(&self) -> FormatCapabilities {
        UsdcCodec::caps()
    }

    fn import(
        &self,
        _primary_bytes: &[u8],
        _sidecars: &BTreeMap<String, Vec<u8>>,
        _options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        Err(CodecError::new(CodecErrorCode::UnsupportedFormat, "usdc", USDC_BOUNDARY_MSG))
    }
}
