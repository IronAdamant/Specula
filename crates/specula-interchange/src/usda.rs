//! Zero-dependency, `#![forbid(unsafe_code)]`, simulation-deterministic bidirectional
//! OpenUSD ASCII (`.usda`, `#usda 1.0`) codec operating directly on
//! [`specula_asset_ir::AssetIR`].
//!
//! Supported features:
//! - Stage metadata (`metersPerUnit = 1`, `upAxis = "Y" | "Z"`, `defaultPrim`, `customLayerData`)
//! - `def Mesh` (`points`, `faceVertexCounts`, `faceVertexIndices`, `normals`,
//!   `primvars:st`, `primvars:st1..`, `primvars:tangents`, `primvars:displayColor`,
//!   `primvars:displayOpacity`, `def GeomSubset` per submesh material slot)
//! - `def SkelRoot` / `def Skeleton` (`joints`, `bindTransforms`, `restTransforms`,
//!   `primvars:skel:jointIndices`, `primvars:skel:jointWeights` for 4 or 8 influences)
//! - Named `def Xform "AP_*"` socket prims (`xformOp:translate`, `xformOp:orient` in USD
//!   `(w, x, y, z)` order, `xformOp:scale`, plus `customData` for `radius_m`, `sweep_envelope`,
//!   `tags`, and parent joint)
//! - `def Material` / `UsdPreviewSurface` PBR slots with `UsdUVTexture` wiring
//! - `ColliderIR` prims (`Aabb`, `Capsule`, `ConvexHull`, `TriangleMesh`)
//! - Modular `variantSets` (`variantSet "tier"` from metadata and `variantSet "faction"` from
//!   `MaterialSlotIR::material_swaps`)
//! - Safe bounded recursive-descent parsing enforcing [`specula_asset_ir::CodecLimits`] and
//!   deterministic synthetic provenance generation on import.

use std::collections::BTreeMap;

use specula_asset_ir::codec::{
    AssetExporter, AssetImporter, CodecError, ExportArtifact, ExportOptions, FormatCapabilities,
    ImportOptions, ImportOutcome,
};
use specula_asset_ir::ir::{canon_f32, AssetIR};
use specula_asset_ir::provenance::ProvenanceTableIR;

use crate::usda_build::parse_usda;
use crate::usda_write::write_usda;

/// OpenUSD ASCII (`.usda`) bidirectional codec.
#[derive(Clone, Copy, Debug, Default)]
pub struct UsdaCodec;

impl UsdaCodec {
    /// Returns the declared capabilities for `.usda`.
    pub fn caps() -> FormatCapabilities {
        FormatCapabilities {
            format_id: "usda".to_owned(),
            display_name: "OpenUSD ASCII (.usda)".to_owned(),
            file_extensions: vec!["usda".to_owned()],
            supports_import: true,
            supports_export: true,
            supports_skinning: true,
            max_skin_influences: 8,
            max_uv_channels: 8,
            supports_vertex_colors: true,
            supports_tangents: true,
            supports_sockets: true,
            supports_colliders: true,
            supports_material_swaps: true,
            max_vertices_per_submesh: None,
        }
    }
}

impl AssetExporter for UsdaCodec {
    fn capabilities(&self) -> FormatCapabilities {
        UsdaCodec::caps()
    }

    fn export(&self, asset: &AssetIR, options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        options.limits.validate_ir(asset)?;
        let (text, warnings) = write_usda(asset, options)?;
        let bytes = text.into_bytes();
        if bytes.len() as u64 > options.limits.max_output_bytes {
            return Err(CodecError::limit_exceeded(
                "usda",
                format!(
                    "USDA output {} bytes exceeds limit {}",
                    bytes.len(),
                    options.limits.max_output_bytes
                ),
            ));
        }
        Ok(ExportArtifact {
            format_id: "usda".to_owned(),
            primary_extension: "usda".to_owned(),
            primary_bytes: bytes,
            sidecars: BTreeMap::new(),
            warnings,
        })
    }
}

impl AssetImporter for UsdaCodec {
    fn capabilities(&self) -> FormatCapabilities {
        UsdaCodec::caps()
    }

    fn import(
        &self,
        primary_bytes: &[u8],
        _sidecars: &BTreeMap<String, Vec<u8>>,
        options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        if primary_bytes.len() as u64 > options.limits.max_input_bytes {
            return Err(CodecError::limit_exceeded(
                "usda",
                format!(
                    "USDA input {} bytes exceeds limit {}",
                    primary_bytes.len(),
                    options.limits.max_input_bytes
                ),
            ));
        }
        if crate::usdc::is_usdc_magic(primary_bytes) {
            return Err(CodecError::invalid_data(
                "usda",
                "input begins with PXR-USDC binary crate magic; use UsdcCodec (Stage B.2) instead of UsdaCodec",
            ));
        }
        if primary_bytes.is_empty() {
            return Err(CodecError::invalid_data("usda", "empty USDA payload"));
        }
        let text = std::str::from_utf8(primary_bytes).map_err(|e| {
            CodecError::invalid_data("usda", format!("invalid UTF-8 at byte {}: {e}", e.valid_up_to()))
        })?;

        let (mut asset, warnings) = parse_usda(text, options)?;
        if options.canonicalize {
            asset.canonicalize();
        }
        options.limits.validate_ir(&asset)?;
        asset.provenance = Some(ProvenanceTableIR::generate_synthetic(&asset));
        Ok(ImportOutcome { asset, warnings })
    }
}

/// Sanitizes an arbitrary label into a valid USD prim identifier (`[A-Za-z_][A-Za-z0-9_]*`).
pub(crate) fn sanitize_usd_ident(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len().max(fallback.len()));
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        return fallback.to_owned();
    }
    if out.as_bytes()[0].is_ascii_digit() {
        out.insert(0, '_');
    }
    out
}

/// Formats a string literal safely escaped for OpenUSD ASCII double-quoted strings.
pub(crate) fn escape_usd_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Sanitizes an asset path for emission inside OpenUSD `@...@` delimiters.
pub(crate) fn sanitize_usd_asset_path(s: &str) -> String {
    s.chars()
        .map(|ch| {
            if ch == '@' || ch == '\n' || ch == '\r' || (ch as u32) < 0x20 || ch == '\x7f' {
                '_'
            } else {
                ch
            }
        })
        .collect()
}

/// Formats an `f32` deterministically without `-0`, `NaN`, or `inf`.
#[inline]
pub(crate) fn fmt_f32(v: f32) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    let c = canon_f32(v);
    format!("{c}")
}

/// Formats an `f64` deterministically without `-0`, `NaN`, or `inf`.
#[inline]
pub(crate) fn fmt_f64(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    let c = if v == 0.0 { 0.0 } else { v };
    format!("{c}")
}

/// Converts a Specula `Affine` (`cols` + translation `t`) to a flat 16-element matrix
/// shared by Specula column-major layout and USD row-vector `matrix4d` layout.
pub(crate) fn affine_to_mat16(a: &specula_anim::math::Affine) -> [f32; 16] {
    [
        canon_f32(a.cols[0][0]),
        canon_f32(a.cols[0][1]),
        canon_f32(a.cols[0][2]),
        0.0,
        canon_f32(a.cols[1][0]),
        canon_f32(a.cols[1][1]),
        canon_f32(a.cols[1][2]),
        0.0,
        canon_f32(a.cols[2][0]),
        canon_f32(a.cols[2][1]),
        canon_f32(a.cols[2][2]),
        0.0,
        canon_f32(a.t[0]),
        canon_f32(a.t[1]),
        canon_f32(a.t[2]),
        1.0,
    ]
}

/// Converts a flat 16-element column-major / USD row-vector matrix into a Specula `Affine`.
pub(crate) fn mat16_to_affine(m: &[f32; 16]) -> specula_anim::math::Affine {
    specula_anim::math::Affine {
        cols: [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]],
        t: [m[12], m[13], m[14]],
    }
}

/// Decomposes a flat 16-element affine matrix into `(translation, quat_xyzw, scale)`, handling
/// reflections (`det < 0`) by negating `sx` and the first basis column so `qfrom_cols` receives
/// a right-handed rotation matrix.
pub(crate) fn decompose_mat16(m: &[f32; 16]) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let affine = mat16_to_affine(m);
    let t = affine.t;
    let mut sx = specula_model::math3::length(affine.cols[0]).max(1e-8);
    let sy = specula_model::math3::length(affine.cols[1]).max(1e-8);
    let sz = specula_model::math3::length(affine.cols[2]).max(1e-8);
    let mut c0 = specula_model::math3::scale(affine.cols[0], 1.0 / sx);
    let c1 = specula_model::math3::scale(affine.cols[1], 1.0 / sy);
    let c2 = specula_model::math3::scale(affine.cols[2], 1.0 / sz);
    if specula_model::math3::dot(specula_model::math3::cross(c0, c1), c2) < 0.0 {
        sx = -sx;
        c0 = specula_model::math3::scale(c0, -1.0);
    }
    let r = specula_anim::math::qfrom_cols([c0, c1, c2]);
    (t, r, [sx, sy, sz])
}

/// Inverts a flat 16-element affine matrix using `specula_anim::math::inverse`, returning identity
/// if singular.
pub(crate) fn invert_mat16(m: &[f32; 16]) -> [f32; 16] {
    match specula_anim::math::inverse(&mat16_to_affine(m)) {
        Some(inv) => affine_to_mat16(&inv),
        None => [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
    }
}

/// Maps `specula_asset_ir::TextureSemantic` to a stable lowercase tag.
pub(crate) fn texture_semantic_str(s: specula_asset_ir::ir::TextureSemantic) -> &'static str {
    use specula_asset_ir::ir::TextureSemantic;
    match s {
        TextureSemantic::BaseColor => "base_color",
        TextureSemantic::Normal => "normal",
        TextureSemantic::MetallicRoughness => "metallic_roughness",
        TextureSemantic::Occlusion => "occlusion",
        TextureSemantic::Emissive => "emissive",
        TextureSemantic::Custom => "custom",
    }
}

/// Parses a lowercase texture semantic tag.
pub(crate) fn parse_texture_semantic(s: &str) -> specula_asset_ir::ir::TextureSemantic {
    use specula_asset_ir::ir::TextureSemantic;
    match s {
        "base_color" => TextureSemantic::BaseColor,
        "normal" => TextureSemantic::Normal,
        "metallic_roughness" => TextureSemantic::MetallicRoughness,
        "occlusion" => TextureSemantic::Occlusion,
        "emissive" => TextureSemantic::Emissive,
        _ => TextureSemantic::Custom,
    }
}
