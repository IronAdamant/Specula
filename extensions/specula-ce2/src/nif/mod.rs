//! Modular, version-parameterized Bethesda `.nif` binary scene container.
//!
//! - [`version`]: `NifTarget` (`StarfieldCe2`, `Fallout4`, `SkyrimSe`), `NifVersionCodec` trait,
//!   and sibling-target codecs (`Fallout4NifCodec`, `SkyrimSeNifCodec`).
//! - [`scene`]: Shared binary NIF header, string table, block-size table, `BSFadeNode`/`NiNode`
//!   scene & bone hierarchy, `AP_*` socket `NiNode`s, and `BSConnectPoint::Parents` extra data.
//! - [`starfield`]: `StarfieldNifCodec` (`BSVersion 172`, `BSGeometry` external `.mesh` links,
//!   `SkinAttach` + `BSSkin::BoneData`, `BSLightingShaderProperty` `.mat` links).

pub mod scene;
pub mod starfield;
pub mod version;

pub use scene::{
    write_nif_scene, NifGeometryInput, NifLodMeshRef, NifSceneOutput, NifStringTable,
};
pub use starfield::{StarfieldNifCodec, STARFIELD_BS_VERSION};
pub use version::{
    EncodedBlock, Fallout4NifCodec, GeometryBlockContext, MaterialBlockContext, NifTarget,
    NifVersionCodec, NifVersionHeader, SkyrimSeNifCodec, BETHESDA_LEGACY_UNIT_SCALE,
    FO4_BS_VERSION, NIF_FORMAT_VERSION_20_2_0_7, NIF_HEADER_STRING, SKYRIM_SE_BS_VERSION,
};
