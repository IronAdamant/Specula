//! Composable `AssetExporter` / `AssetImporter` extension traits, capabilities, untrusted-boundary
//! limits, structured errors, and deterministic `CodecRegistry` (see `docs/design/EXTENSIONS.md`).

use std::collections::BTreeMap;
use std::fmt;

use specula_core::Json;

use crate::ir::{AlphaModeIR, AssetIR, ColliderIR, GeometryIR, MetaValue, SkinWeightsIR};

/// Declared format capabilities for an exporter or importer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatCapabilities {
    pub format_id: String,
    pub display_name: String,
    /// Lowercase extensions without leading dots (e.g. `["glb", "gltf"]`).
    pub file_extensions: Vec<String>,
    pub supports_import: bool,
    pub supports_export: bool,
    pub supports_skinning: bool,
    /// Maximum bone influences per vertex (`0`, `4`, or `8`).
    pub max_skin_influences: u8,
    pub max_uv_channels: u8,
    pub supports_vertex_colors: bool,
    pub supports_tangents: bool,
    pub supports_sockets: bool,
    pub supports_colliders: bool,
    pub supports_material_swaps: bool,
    /// Optional hard vertex cap per submesh (e.g. `Some(65_535)` for 16-bit index formats).
    pub max_vertices_per_submesh: Option<u32>,
}

/// Hard resource ceilings enforced at the codec boundary (untrusted input/output discipline).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecLimits {
    pub max_input_bytes: u64,
    pub max_output_bytes: u64,
    pub max_vertices: usize,
    pub max_triangles: usize,
    pub max_submeshes: usize,
    pub max_joints: usize,
    pub max_sockets: usize,
    pub max_textures: usize,
    pub max_sidecars: usize,
    pub max_texture_bytes: u64,
}

impl Default for CodecLimits {
    fn default() -> Self {
        CodecLimits {
            max_input_bytes: 256 << 20,
            max_output_bytes: 256 << 20,
            max_vertices: 2_000_000,
            max_triangles: 4_000_000,
            max_submeshes: 1024,
            max_joints: 1024,
            max_sockets: 2048,
            max_textures: 256,
            max_sidecars: 256,
            max_texture_bytes: 256 << 20,
        }
    }
}

impl CodecLimits {
    /// Verifies that `asset` fits within every configured count and byte ceiling.
    pub fn validate_ir(&self, asset: &AssetIR) -> Result<(), CodecError> {
        let mut total_verts = asset.geometry.vertex_count();
        let mut total_tris = asset.geometry.triangle_count();
        let mut total_submeshes = asset.geometry.submeshes.len();
        for lod in &asset.lods {
            total_verts = total_verts.saturating_add(lod.vertex_count());
            total_tris = total_tris.saturating_add(lod.triangle_count());
            total_submeshes = total_submeshes.saturating_add(lod.submeshes.len());
        }
        if total_verts > self.max_vertices {
            return Err(CodecError::limit_exceeded(
                "geometry.positions",
                format!("vertex count {total_verts} exceeds limit {}", self.max_vertices),
            ));
        }
        if total_tris > self.max_triangles {
            return Err(CodecError::limit_exceeded(
                "geometry.indices",
                format!("triangle count {total_tris} exceeds limit {}", self.max_triangles),
            ));
        }
        if total_submeshes > self.max_submeshes {
            return Err(CodecError::limit_exceeded(
                "geometry.submeshes",
                format!("submesh count {total_submeshes} exceeds limit {}", self.max_submeshes),
            ));
        }
        if let Some(skel) = &asset.skeleton {
            if skel.len() > self.max_joints {
                return Err(CodecError::limit_exceeded(
                    "skeleton.joints",
                    format!("joint count {} exceeds limit {}", skel.len(), self.max_joints),
                ));
            }
        }
        if asset.sockets.len() > self.max_sockets {
            return Err(CodecError::limit_exceeded(
                "sockets",
                format!("socket count {} exceeds limit {}", asset.sockets.len(), self.max_sockets),
            ));
        }
        if asset.textures.len() > self.max_textures {
            return Err(CodecError::limit_exceeded(
                "textures",
                format!("texture count {} exceeds limit {}", asset.textures.len(), self.max_textures),
            ));
        }
        let tex_bytes: u64 = asset
            .textures
            .iter()
            .fold(0u64, |acc, t| acc.saturating_add(t.rgba8.len() as u64));
        if tex_bytes > self.max_texture_bytes {
            return Err(CodecError::limit_exceeded(
                "textures",
                format!("texture bytes {tex_bytes} exceeds limit {}", self.max_texture_bytes),
            ));
        }

        validate_geometry_finite(&asset.geometry, "geometry")?;
        for (li, lod) in asset.lods.iter().enumerate() {
            validate_geometry_finite(lod, &format!("lods[{li}]"))?;
        }
        if asset.lod_ratios.iter().any(|r| !r.is_finite()) {
            return Err(CodecError::validation_failed(
                "lod_ratios",
                "non-finite LOD ratio",
            ));
        }
        let lod0_verts = asset.geometry.vertex_count();
        for (ti, mt) in asset.morph_targets.iter().enumerate() {
            if !mt.default_weight.is_finite() {
                return Err(CodecError::validation_failed(
                    format!("morph_targets[{ti}].default_weight"),
                    "non-finite morph target default_weight",
                ));
            }
            for (di, d) in mt.deltas.iter().enumerate() {
                if (d.vert as usize) >= lod0_verts {
                    return Err(CodecError::validation_failed(
                        format!("morph_targets[{ti}].deltas[{di}].vert"),
                        format!("morph delta vertex {} out of bounds ({lod0_verts})", d.vert),
                    ));
                }
                if !d.dpos.iter().all(|v| v.is_finite()) || !d.dnrm.iter().all(|v| v.is_finite()) {
                    return Err(CodecError::validation_failed(
                        format!("morph_targets[{ti}].deltas[{di}]"),
                        "non-finite morph target delta",
                    ));
                }
            }
        }
        if let Some(skel) = &asset.skeleton {
            for (ji, j) in skel.joints.iter().enumerate() {
                if !j.bind_translation.iter().all(|v| v.is_finite())
                    || !j.bind_rotation.iter().all(|v| v.is_finite())
                    || !j.bind_scale.iter().all(|v| v.is_finite())
                    || !j.inverse_bind_matrix.iter().all(|v| v.is_finite())
                    || j.tail_hint.is_some_and(|t| !t.iter().all(|v| v.is_finite()))
                {
                    return Err(CodecError::validation_failed(
                        format!("skeleton.joints[{ji}]"),
                        "non-finite joint transform",
                    ));
                }
            }
        }
        for (si, s) in asset.sockets.iter().enumerate() {
            let sweep_ok = s.sweep_envelope.as_ref().is_none_or(|env| {
                env.pitch_deg.iter().all(|v| v.is_finite())
                    && env.yaw_deg.iter().all(|v| v.is_finite())
                    && env.fold_deg.iter().all(|v| v.is_finite())
                    && env.swept_radius_m.is_finite()
            });
            if !s.position.iter().all(|v| v.is_finite())
                || !s.rotation.iter().all(|v| v.is_finite())
                || !s.scale.iter().all(|v| v.is_finite())
                || !s.radius_m.is_finite()
                || !sweep_ok
            {
                return Err(CodecError::validation_failed(
                    format!("sockets[{si}]"),
                    "non-finite socket transform or envelope",
                ));
            }
        }
        for (mi, m) in asset.materials.iter().enumerate() {
            let cutoff_ok = match m.alpha_mode {
                AlphaModeIR::Mask { cutoff } => cutoff.is_finite(),
                AlphaModeIR::Opaque | AlphaModeIR::Blend => true,
            };
            if !m.base_color_factor.iter().all(|v| v.is_finite())
                || !m.metallic_factor.is_finite()
                || !m.roughness_factor.is_finite()
                || !m.emissive_factor.iter().all(|v| v.is_finite())
                || !m.emissive_strength.is_finite()
                || !m.specular_factor.is_finite()
                || !cutoff_ok
            {
                return Err(CodecError::validation_failed(
                    format!("materials[{mi}]"),
                    "non-finite material parameter",
                ));
            }
        }
        for (ci, c) in asset.colliders.iter().enumerate() {
            let ok = match c {
                ColliderIR::Aabb { min, max } => {
                    min.iter().all(|v| v.is_finite()) && max.iter().all(|v| v.is_finite())
                }
                ColliderIR::Capsule { a, b, radius } => {
                    a.iter().all(|v| v.is_finite())
                        && b.iter().all(|v| v.is_finite())
                        && radius.is_finite()
                }
                ColliderIR::ConvexHull { points, .. } => {
                    points.iter().all(|p| p.iter().all(|v| v.is_finite()))
                }
                ColliderIR::TriangleMesh { positions, .. } => {
                    positions.iter().all(|p| p.iter().all(|v| v.is_finite()))
                }
            };
            if !ok {
                return Err(CodecError::validation_failed(
                    format!("colliders[{ci}]"),
                    "non-finite collider coordinates",
                ));
            }
        }
        Ok(())
    }
}

fn validate_geometry_finite(geom: &GeometryIR, prefix: &str) -> Result<(), CodecError> {
    if geom.positions.iter().any(|p| !p.iter().all(|v| v.is_finite())) {
        return Err(CodecError::validation_failed(
            format!("{prefix}.positions"),
            "non-finite vertex position",
        ));
    }
    if geom.normals.iter().any(|n| !n.iter().all(|v| v.is_finite())) {
        return Err(CodecError::validation_failed(
            format!("{prefix}.normals"),
            "non-finite vertex normal",
        ));
    }
    if geom.tangents.iter().any(|t| !t.iter().all(|v| v.is_finite())) {
        return Err(CodecError::validation_failed(
            format!("{prefix}.tangents"),
            "non-finite vertex tangent",
        ));
    }
    if geom.bitangents.iter().any(|b| !b.iter().all(|v| v.is_finite())) {
        return Err(CodecError::validation_failed(
            format!("{prefix}.bitangents"),
            "non-finite vertex bitangent",
        ));
    }
    for (ci, ch) in geom.uv_channels.iter().enumerate() {
        if ch.iter().any(|uv| !uv[0].is_finite() || !uv[1].is_finite()) {
            return Err(CodecError::validation_failed(
                format!("{prefix}.uv_channels[{ci}]"),
                "non-finite UV coordinate",
            ));
        }
    }
    if geom.colors.iter().any(|c| !c.iter().all(|v| v.is_finite())) {
        return Err(CodecError::validation_failed(
            format!("{prefix}.colors"),
            "non-finite vertex color",
        ));
    }
    if let Some(skin) = &geom.skin {
        let non_finite = match skin {
            SkinWeightsIR::Four { weights, .. } => {
                weights.iter().any(|w| !w.iter().all(|v| v.is_finite()))
            }
            SkinWeightsIR::Eight { weights, .. } => {
                weights.iter().any(|w| !w.iter().all(|v| v.is_finite()))
            }
        };
        if non_finite {
            return Err(CodecError::validation_failed(
                format!("{prefix}.skin"),
                "non-finite skinning weight",
            ));
        }
    }
    Ok(())
}

/// Options supplied to an [`AssetExporter`].
#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub limits: CodecLimits,
    pub canonicalize: bool,
    pub embed_textures: bool,
    pub include_colliders: bool,
    pub include_sockets: bool,
    pub extra: BTreeMap<String, MetaValue>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            limits: CodecLimits::default(),
            canonicalize: true,
            embed_textures: true,
            include_colliders: true,
            include_sockets: true,
            extra: BTreeMap::new(),
        }
    }
}

/// Options supplied to an [`AssetImporter`].
#[derive(Clone, Debug, PartialEq)]
pub struct ImportOptions {
    pub limits: CodecLimits,
    pub canonicalize: bool,
    pub strict: bool,
    pub extra: BTreeMap<String, MetaValue>,
}

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions {
            limits: CodecLimits::default(),
            canonicalize: true,
            strict: false,
            extra: BTreeMap::new(),
        }
    }
}

/// Machine-readable non-fatal codec diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecWarning {
    pub code: String,
    pub path: String,
    pub message: String,
}

impl CodecWarning {
    pub fn new(code: impl Into<String>, path: impl Into<String>, message: impl Into<String>) -> Self {
        CodecWarning { code: code.into(), path: path.into(), message: message.into() }
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("code", Json::from(self.code.as_str())),
            ("path", Json::from(self.path.as_str())),
            ("message", Json::from(self.message.as_str())),
        ])
    }
}

/// Machine-readable error category for codec operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecErrorCode {
    UnsupportedFormat,
    UnsupportedFeature,
    InvalidData,
    LimitExceeded,
    InvalidPath,
    MissingSidecar,
    ValidationFailed,
    IoError,
    InternalError,
}

impl CodecErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            CodecErrorCode::UnsupportedFormat => "unsupported_format",
            CodecErrorCode::UnsupportedFeature => "unsupported_feature",
            CodecErrorCode::InvalidData => "invalid_data",
            CodecErrorCode::LimitExceeded => "limit_exceeded",
            CodecErrorCode::InvalidPath => "invalid_path",
            CodecErrorCode::MissingSidecar => "missing_sidecar",
            CodecErrorCode::ValidationFailed => "validation_failed",
            CodecErrorCode::IoError => "io_error",
            CodecErrorCode::InternalError => "internal_error",
        }
    }
}

/// Structured error returned by all codec trait methods and registry helpers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecError {
    pub code: CodecErrorCode,
    pub path: String,
    pub message: String,
}

impl CodecError {
    pub fn new(code: CodecErrorCode, path: impl Into<String>, message: impl Into<String>) -> Self {
        CodecError { code, path: path.into(), message: message.into() }
    }

    pub fn unsupported_format(format_id: &str) -> Self {
        CodecError::new(
            CodecErrorCode::UnsupportedFormat,
            format_id,
            format!("no codec registered for format '{format_id}'"),
        )
    }

    pub fn invalid_data(path: impl Into<String>, message: impl Into<String>) -> Self {
        CodecError::new(CodecErrorCode::InvalidData, path, message)
    }

    pub fn limit_exceeded(path: impl Into<String>, message: impl Into<String>) -> Self {
        CodecError::new(CodecErrorCode::LimitExceeded, path, message)
    }

    pub fn invalid_path(path: impl Into<String>, message: impl Into<String>) -> Self {
        CodecError::new(CodecErrorCode::InvalidPath, path, message)
    }

    pub fn validation_failed(path: impl Into<String>, message: impl Into<String>) -> Self {
        CodecError::new(CodecErrorCode::ValidationFailed, path, message)
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("code", Json::from(self.code.as_str())),
            ("path", Json::from(self.path.as_str())),
            ("message", Json::from(self.message.as_str())),
        ])
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}: {}", self.code.as_str(), self.message)
        } else {
            write!(f, "{} ({}): {}", self.code.as_str(), self.path, self.message)
        }
    }
}

impl std::error::Error for CodecError {}

/// Validates that a sidecar relative path is canonical, forward-slash UTF-8 without traversal,
/// drive letters, backslashes, or control characters.
pub fn validate_sidecar_path(path: &str) -> Result<(), CodecError> {
    if path.is_empty() || path.starts_with('/') || path.ends_with('/') {
        return Err(CodecError::invalid_path(path, "sidecar path must be a non-empty relative path"));
    }
    if path.contains('\\') || path.contains(':') || path.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(CodecError::invalid_path(path, "sidecar path contains disallowed characters"));
    }
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(CodecError::invalid_path(path, "sidecar path contains invalid segment"));
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(CodecError::invalid_path(
                path,
                "sidecar path segment must not end with '.' or space",
            ));
        }
        let stem = seg.split('.').next().unwrap_or(seg).to_ascii_lowercase();
        let is_dos_device = matches!(
            stem.as_str(),
            "con"
                | "prn"
                | "aux"
                | "nul"
                | "com1"
                | "com2"
                | "com3"
                | "com4"
                | "com5"
                | "com6"
                | "com7"
                | "com8"
                | "com9"
                | "lpt1"
                | "lpt2"
                | "lpt3"
                | "lpt4"
                | "lpt5"
                | "lpt6"
                | "lpt7"
                | "lpt8"
                | "lpt9"
        );
        if is_dos_device {
            return Err(CodecError::invalid_path(
                path,
                "sidecar path contains Windows reserved DOS device name",
            ));
        }
    }
    Ok(())
}

/// Output of an [`AssetExporter`]: primary payload bytes plus optional sidecar files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportArtifact {
    pub format_id: String,
    pub primary_extension: String,
    pub primary_bytes: Vec<u8>,
    pub sidecars: BTreeMap<String, Vec<u8>>,
    pub warnings: Vec<CodecWarning>,
}

impl ExportArtifact {
    pub fn total_bytes(&self) -> u64 {
        let sidecar_bytes: u64 = self.sidecars.values().map(|v| v.len() as u64).sum();
        (self.primary_bytes.len() as u64).saturating_add(sidecar_bytes)
    }

    pub fn validate(&self, limits: &CodecLimits) -> Result<(), CodecError> {
        if self.sidecars.len() > limits.max_sidecars {
            return Err(CodecError::limit_exceeded(
                "sidecars",
                format!("sidecar count {} exceeds limit {}", self.sidecars.len(), limits.max_sidecars),
            ));
        }
        for path in self.sidecars.keys() {
            validate_sidecar_path(path)?;
        }
        let total = self.total_bytes();
        if total > limits.max_output_bytes {
            return Err(CodecError::limit_exceeded(
                "artifact",
                format!("export output {total} bytes exceeds limit {}", limits.max_output_bytes),
            ));
        }
        Ok(())
    }
}

/// Output of an [`AssetImporter`]: decoded canonical `AssetIR` plus non-fatal warnings.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportOutcome {
    pub asset: AssetIR,
    pub warnings: Vec<CodecWarning>,
}

/// Compile-time extension trait for exporting an [`AssetIR`] to an external format.
pub trait AssetExporter: Send + Sync {
    fn capabilities(&self) -> FormatCapabilities;
    fn export(&self, asset: &AssetIR, options: &ExportOptions) -> Result<ExportArtifact, CodecError>;
}

/// Compile-time extension trait for importing raw bytes (+ optional sidecars) into [`AssetIR`].
pub trait AssetImporter: Send + Sync {
    fn capabilities(&self) -> FormatCapabilities;
    fn import(
        &self,
        primary_bytes: &[u8],
        sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError>;
}

/// Deterministic registry of [`AssetExporter`] and [`AssetImporter`] implementations.
#[derive(Default)]
pub struct CodecRegistry {
    exporters: BTreeMap<String, Box<dyn AssetExporter>>,
    importers: BTreeMap<String, Box<dyn AssetImporter>>,
}

impl CodecRegistry {
    pub fn new() -> Self {
        CodecRegistry::default()
    }

    pub fn register_exporter(&mut self, exporter: Box<dyn AssetExporter>) -> Result<(), CodecError> {
        let caps = exporter.capabilities();
        if caps.format_id.is_empty() {
            return Err(CodecError::invalid_data("format_id", "exporter format_id must not be empty"));
        }
        if !caps.supports_export {
            return Err(CodecError::validation_failed(
                &caps.format_id,
                "exporter capabilities report supports_export = false",
            ));
        }
        self.exporters.insert(caps.format_id, exporter);
        Ok(())
    }

    pub fn register_importer(&mut self, importer: Box<dyn AssetImporter>) -> Result<(), CodecError> {
        let caps = importer.capabilities();
        if caps.format_id.is_empty() {
            return Err(CodecError::invalid_data("format_id", "importer format_id must not be empty"));
        }
        if !caps.supports_import {
            return Err(CodecError::validation_failed(
                &caps.format_id,
                "importer capabilities report supports_import = false",
            ));
        }
        self.importers.insert(caps.format_id, importer);
        Ok(())
    }

    pub fn exporter(&self, format_id: &str) -> Option<&dyn AssetExporter> {
        self.exporters.get(format_id).map(Box::as_ref)
    }

    pub fn importer(&self, format_id: &str) -> Option<&dyn AssetImporter> {
        self.importers.get(format_id).map(Box::as_ref)
    }

    pub fn exporter_for_extension(&self, ext: &str) -> Option<&dyn AssetExporter> {
        let needle = ext.trim_start_matches('.').to_ascii_lowercase();
        self.exporters
            .values()
            .find(|e| e.capabilities().file_extensions.iter().any(|x| x.eq_ignore_ascii_case(&needle)))
            .map(Box::as_ref)
    }

    pub fn importer_for_extension(&self, ext: &str) -> Option<&dyn AssetImporter> {
        let needle = ext.trim_start_matches('.').to_ascii_lowercase();
        self.importers
            .values()
            .find(|i| i.capabilities().file_extensions.iter().any(|x| x.eq_ignore_ascii_case(&needle)))
            .map(Box::as_ref)
    }

    pub fn exporter_ids(&self) -> Vec<&str> {
        self.exporters.keys().map(String::as_str).collect()
    }

    pub fn importer_ids(&self) -> Vec<&str> {
        self.importers.keys().map(String::as_str).collect()
    }

    /// Exports via the named codec while enforcing input IR limits, optional canonicalization,
    /// and output artifact path/size ceilings at the boundary.
    pub fn export_checked(
        &self,
        format_id: &str,
        asset: &AssetIR,
        options: &ExportOptions,
    ) -> Result<ExportArtifact, CodecError> {
        let exporter = self.exporter(format_id).ok_or_else(|| CodecError::unsupported_format(format_id))?;
        options.limits.validate_ir(asset)?;
        let artifact = if options.canonicalize {
            let mut canonical = asset.clone();
            canonical.canonicalize();
            exporter.export(&canonical, options)?
        } else {
            exporter.export(asset, options)?
        };
        artifact.validate(&options.limits)?;
        Ok(artifact)
    }

    /// Imports via the named codec while enforcing input byte/sidecar path ceilings, optional
    /// canonicalization, and output IR limits at the boundary.
    pub fn import_checked(
        &self,
        format_id: &str,
        primary_bytes: &[u8],
        sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        let importer = self.importer(format_id).ok_or_else(|| CodecError::unsupported_format(format_id))?;
        if sidecars.len() > options.limits.max_sidecars {
            return Err(CodecError::limit_exceeded(
                "sidecars",
                format!("sidecar count {} exceeds limit {}", sidecars.len(), options.limits.max_sidecars),
            ));
        }
        let mut total_in = primary_bytes.len() as u64;
        for (path, bytes) in sidecars {
            validate_sidecar_path(path)?;
            total_in = total_in.saturating_add(bytes.len() as u64);
        }
        if total_in > options.limits.max_input_bytes {
            return Err(CodecError::limit_exceeded(
                "input",
                format!("input {total_in} bytes exceeds limit {}", options.limits.max_input_bytes),
            ));
        }
        let mut outcome = importer.import(primary_bytes, sidecars, options)?;
        if options.canonicalize {
            outcome.asset.canonicalize();
        }
        options.limits.validate_ir(&outcome.asset)?;
        Ok(outcome)
    }
}
