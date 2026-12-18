//! Zero-dependency, `#![forbid(unsafe_code)]`, simulation-deterministic universal interchange
//! codecs (`Wavefront OBJ/MTL` and `Binary/ASCII STL`) operating directly on
//! [`specula_asset_ir::AssetIR`].

#![forbid(unsafe_code)]

pub mod obj;
pub mod stl;

pub use obj::ObjCodec;
pub use stl::{detect_stl_format, StlAsciiCodec, StlBinaryCodec, StlCodec, StlFormat};

use specula_asset_ir::codec::{CodecError, CodecRegistry};

/// Registers all built-in interchange codecs (`obj`, `stl`, `stl_ascii`) into `registry`.
pub fn register_interchange_codecs(registry: &mut CodecRegistry) -> Result<(), CodecError> {
    registry.register_exporter(Box::new(ObjCodec))?;
    registry.register_importer(Box::new(ObjCodec))?;
    registry.register_exporter(Box::new(StlBinaryCodec))?;
    registry.register_exporter(Box::new(StlAsciiCodec))?;
    registry.register_importer(Box::new(StlCodec))?;
    Ok(())
}
