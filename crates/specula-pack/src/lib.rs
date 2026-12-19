//! Specula asset packs (`SPAK` v1), deterministic delta patches, Part-9-ready layered VFS,
//! optional OS SHA-256 pack seals, and hard export licence enforcement (`specula.licenses.v1`).
//!
//! Zero third-party dependencies (`specula-core` and `specula-sys` only), zero `unsafe` code.

#![forbid(unsafe_code)]

pub mod error;
pub mod format;
pub mod license;
pub mod mods;
pub mod path;
pub mod reader;
pub mod seal;
pub mod spdx;
pub mod vfs;
pub mod writer;

pub use error::PackError;
pub use format::{
    Compression, EntryOp, PackEntry, PackHeader, FLAG_DELTA, HEADER_LEN, KNOWN_FLAGS, MAGIC,
    MAX_ENTRIES, MAX_ENTRY_RAW_LEN, MAX_TOC_LEN, MAX_TOTAL_RAW_BYTES,
};
pub use license::{
    audit_licenses, audit_manifest_rules, render_notices, verify_licenses, CoveredAsset,
    LicenseAudit, LicenseEntry, LicenseInfo, LicenseIssue, LicenseIssueKind, LicenseManifest,
    LicenseMatcher, LICENSE_MANIFEST_FORMAT,
};
pub use mods::{
    inspect_mod_pack, inspect_mod_reader, is_valid_mod_id, pack_mod_dir, resolve_load_order,
    ModKind, ModManifest, ModOrderConfig, ModPlan, ModPolicy, ModRejection, MAX_MODS,
    MAX_MOD_CONFLICTS, MAX_MOD_DEPENDS, MAX_MOD_MANIFEST_BYTES, MOD_API_VERSION,
    MOD_MANIFEST_FORMAT, MOD_MANIFEST_PATH, MOD_ORDER_FORMAT, MOD_ORDER_PATH, REJ_API_MISMATCH,
    REJ_CODE_MODS_DISABLED, REJ_CONFLICT, REJ_DEPENDENCY_CYCLE, REJ_DISABLED_BY_CONFIG,
    REJ_DUPLICATE_ID, REJ_INVALID_MANIFEST, REJ_MISSING_DEPENDENCY, REJ_MODS_DISABLED,
    REJ_NATIVE_CODE_MODS_DISABLED,
};
pub use path::{
    is_ignored_component, is_shippable_asset_path, should_store_uncompressed, validate_asset_path,
    validate_prefix, walk_shippable_files, MAX_PATH_LEN,
};
pub use reader::PackReader;
pub use seal::{
    seal_bytes, seal_pack, verify_and_open, verify_seal, verify_seal_bytes, PackSeal, SealStatus,
    MAX_SEAL_BYTES,
};
pub use spdx::{
    is_standard_spdx_id, is_valid_license_ref, validate_spdx_expression, SpdxError,
    MAX_SPDX_DEPTH, STANDARD_SPDX_EXCEPTIONS, STANDARD_SPDX_IDS,
};
pub use vfs::{AssetSource, LayerOverride, LooseDir, ModConflict, OverrideKind, PackOrigin, PackStack};
pub use writer::{
    diff_to_delta, diff_to_delta_bytes, pack_dir, pack_dir_with_options, DeltaStats, PackBuilder,
    PackOptions, PackStats,
};
