//! Specula Asset IR (`specula-asset-ir`): zero-dependency, `#![forbid(unsafe_code)]`,
//! simulation-deterministic canonical intermediate representation for 3D assets, composable
//! codec traits, multi-category geometry/UV/socket auditing, manifest emission, and round-trip
//! fidelity diffing.
//!
//! Conventions follow Specula's right-handed +Y up, +Z forward, metres coordinate system,
//! column-major matrices, CCW outward triangles, and linear vertex/material colours.

#![forbid(unsafe_code)]

pub mod audit;
pub mod bridge;
pub mod codec;
pub mod ir;
pub mod manifest;
pub mod provenance;
pub mod roundtrip;

pub use audit::{
    AuditCategory, AuditEngine, AuditFinding, AuditProfile, AuditReport, AuditSeverity,
    GeometryAudit, SocketAudit, SocketAuditEntry, SocketSymmetryPair, SpatialAudit,
    SubmeshTopology, TopologyAudit, UvChannelAudit, UvMaterialAudit, AUDIT_SCHEMA,
};
pub use bridge::{basis_to_quat, linear_to_srgb8, quat_to_basis, srgb8_to_linear, BridgeError};
pub use codec::{
    validate_sidecar_path, AssetExporter, AssetImporter, CodecError, CodecErrorCode, CodecLimits,
    CodecRegistry, CodecWarning, ExportArtifact, ExportOptions, FormatCapabilities, ImportOptions,
    ImportOutcome,
};
pub use ir::{
    canon_f32, canon_f64, AlphaModeIR, AssetIR, ColliderIR, CoordinateSystem, GeometryIR, JointIR,
    MaterialSlotIR, MaterialSwapRef, MetaValue, MorphDeltaIR, MorphTargetIR, SkeletonIR,
    SkinWeightsIR, SocketIR, SubmeshIR, SweepEnvelope, TextureColorSpace, TextureIR,
    TextureSemantic, ASSET_IR_VERSION,
};
pub use manifest::{
    AssetManifest, ManifestAuditSummary, ManifestMetrics, ManifestSocket, MANIFEST_SCHEMA,
};
pub use provenance::{HandleKind, ProvenanceEntry, ProvenanceTableIR};
pub use roundtrip::{FormatTolerance, RoundTripDiff};
