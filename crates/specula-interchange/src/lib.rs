//! Zero-dependency, `#![forbid(unsafe_code)]`, simulation-deterministic universal interchange
//! codecs (`Wavefront OBJ/MTL`, `Binary/ASCII STL`, OpenUSD ASCII `.usda`, and the `.usdc`
//! binary Crate v0.8+ boundary) operating directly on [`specula_asset_ir::AssetIR`].

#![forbid(unsafe_code)]

pub mod obj;
pub mod stl;
pub mod usda;
mod usda_build;
mod usda_parse;
mod usda_write;
pub mod usdc;

pub use obj::ObjCodec;
pub use stl::{detect_stl_format, StlAsciiCodec, StlBinaryCodec, StlCodec, StlFormat};
pub use usda::UsdaCodec;
pub use usdc::{is_usdc_magic, UsdcCodec, USDC_MAGIC};

use specula_asset_ir::codec::{CodecError, CodecRegistry};

/// Registers all active built-in interchange codecs (`obj`, `stl`, `stl_ascii`, `usda`) into
/// `registry`.
///
/// [`UsdcCodec`] is exposed publicly as the Stage B.2 binary Crate v0.8+ boundary but is not
/// registered until its capabilities report import/export support.
pub fn register_interchange_codecs(registry: &mut CodecRegistry) -> Result<(), CodecError> {
    registry.register_exporter(Box::new(ObjCodec))?;
    registry.register_importer(Box::new(ObjCodec))?;
    registry.register_exporter(Box::new(StlBinaryCodec))?;
    registry.register_exporter(Box::new(StlAsciiCodec))?;
    registry.register_importer(Box::new(StlCodec))?;
    registry.register_exporter(Box::new(UsdaCodec))?;
    registry.register_importer(Box::new(UsdaCodec))?;
    Ok(())
}
