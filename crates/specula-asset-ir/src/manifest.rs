//! Deterministic asset manifest (`specula.mod_manifest.v1`) emitting both canonical JSON
//! (`specula_core::Json`) and valid TOML 1.0 text.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use specula_core::Json;

use crate::audit::AuditReport;
use crate::ir::{AssetIR, MaterialSwapRef, MetaValue};

/// Schema identifier for emitted asset manifests.
pub const MANIFEST_SCHEMA: &str = "specula.mod_manifest.v1";

/// Compact geometric and resource counts recorded in a manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct ManifestMetrics {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub submesh_count: usize,
    pub lod_count: usize,
    pub joint_count: usize,
    pub socket_count: usize,
    pub material_count: usize,
    pub texture_count: usize,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub extents: [f32; 3],
    pub bounding_sphere_radius: f32,
    pub surface_area_m2: f64,
    pub signed_volume_m3: f64,
    pub is_watertight: bool,
}

/// Socket entry recorded in a manifest with resolved world transform and clearance metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct ManifestSocket {
    pub name: String,
    pub parent_joint: Option<String>,
    pub local_position: [f32; 3],
    pub local_rotation: [f32; 4],
    pub world_position: [f32; 3],
    pub world_rotation: [f32; 4],
    pub radius_m: f32,
    pub signed_clearance_m: f32,
    pub clip_depth_mm: f32,
    pub tags: BTreeMap<String, String>,
}

/// Compact summary of the audit outcome embedded in a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestAuditSummary {
    pub profile: String,
    pub passed: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub finding_codes: Vec<String>,
}

/// Portable, deterministic manifest pairing an asset's fingerprint, exports, metrics,
/// sockets, material swaps, generic record hints, and audit summary.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetManifest {
    pub schema: String,
    pub asset_id: String,
    pub generator: String,
    pub content_hash: String,
    pub export_paths: BTreeMap<String, String>,
    pub metrics: ManifestMetrics,
    pub sockets: Vec<ManifestSocket>,
    pub material_swaps: BTreeMap<String, BTreeMap<String, MaterialSwapRef>>,
    pub record_hints: BTreeMap<String, MetaValue>,
    pub audit_summary: ManifestAuditSummary,
}

impl AssetManifest {
    /// Builds a manifest from a canonical [`AssetIR`] and its [`AuditReport`].
    pub fn from_ir_and_audit(
        ir: &AssetIR,
        audit: &AuditReport,
        export_paths: BTreeMap<String, String>,
        record_hints: BTreeMap<String, MetaValue>,
    ) -> AssetManifest {
        let mut socket_tags: BTreeMap<&str, &BTreeMap<String, String>> = BTreeMap::new();
        for s in &ir.sockets {
            socket_tags.insert(s.name.as_str(), &s.tags);
        }

        let sockets = audit
            .sockets
            .entries
            .iter()
            .map(|e| ManifestSocket {
                name: e.name.clone(),
                parent_joint: e.parent_joint.clone(),
                local_position: e.local_position,
                local_rotation: e.local_rotation,
                world_position: e.world_position,
                world_rotation: e.world_rotation,
                radius_m: e.radius_m,
                signed_clearance_m: e.signed_clearance_m,
                clip_depth_mm: e.clip_depth_mm,
                tags: socket_tags.get(e.name.as_str()).map(|t| (*t).clone()).unwrap_or_default(),
            })
            .collect();

        let mut material_swaps = BTreeMap::new();
        for mat in &ir.materials {
            if !mat.material_swaps.is_empty() {
                material_swaps.insert(mat.name.clone(), mat.material_swaps.clone());
            }
        }

        let mut finding_codes: Vec<String> = audit.findings.iter().map(|f| f.code.clone()).collect();
        finding_codes.sort();
        finding_codes.dedup();

        AssetManifest {
            schema: MANIFEST_SCHEMA.to_owned(),
            asset_id: ir.id.clone(),
            generator: format!("specula-asset-ir/{}", env!("CARGO_PKG_VERSION")),
            content_hash: ir.content_hash_hex(),
            export_paths,
            metrics: ManifestMetrics {
                vertex_count: audit.topology.vertex_count,
                triangle_count: audit.topology.triangle_count,
                submesh_count: audit.topology.submesh_count,
                lod_count: 1 + ir.lods.len(),
                joint_count: ir.skeleton.as_ref().map_or(0, |s| s.len()),
                socket_count: ir.sockets.len(),
                material_count: ir.materials.len(),
                texture_count: ir.textures.len(),
                aabb_min: audit.spatial.aabb_min,
                aabb_max: audit.spatial.aabb_max,
                extents: audit.spatial.extents,
                bounding_sphere_radius: audit.spatial.bounding_sphere_radius,
                surface_area_m2: audit.spatial.surface_area_m2,
                signed_volume_m3: audit.geometry.signed_volume_m3,
                is_watertight: audit.geometry.is_watertight,
            },
            sockets,
            material_swaps,
            record_hints,
            audit_summary: ManifestAuditSummary {
                profile: audit.profile_name.clone(),
                passed: audit.passed,
                error_count: audit.error_count,
                warning_count: audit.warning_count,
                info_count: audit.info_count,
                finding_codes,
            },
        }
    }

    /// Emits deterministic JSON (`specula.mod_manifest.v1`).
    pub fn to_json(&self) -> Json {
        let v3 = |v: [f32; 3]| Json::arr([Json::from(v[0]), Json::from(v[1]), Json::from(v[2])]);
        let v4 = |v: [f32; 4]| {
            Json::arr([Json::from(v[0]), Json::from(v[1]), Json::from(v[2]), Json::from(v[3])])
        };
        Json::obj([
            ("schema", Json::from(self.schema.as_str())),
            ("asset_id", Json::from(self.asset_id.as_str())),
            ("generator", Json::from(self.generator.as_str())),
            ("content_hash", Json::from(self.content_hash.as_str())),
            (
                "export_paths",
                Json::obj(self.export_paths.iter().map(|(k, v)| (k.as_str(), Json::from(v.as_str())))),
            ),
            (
                "metrics",
                Json::obj([
                    ("vertex_count", Json::from(self.metrics.vertex_count)),
                    ("triangle_count", Json::from(self.metrics.triangle_count)),
                    ("submesh_count", Json::from(self.metrics.submesh_count)),
                    ("lod_count", Json::from(self.metrics.lod_count)),
                    ("joint_count", Json::from(self.metrics.joint_count)),
                    ("socket_count", Json::from(self.metrics.socket_count)),
                    ("material_count", Json::from(self.metrics.material_count)),
                    ("texture_count", Json::from(self.metrics.texture_count)),
                    ("aabb_min", v3(self.metrics.aabb_min)),
                    ("aabb_max", v3(self.metrics.aabb_max)),
                    ("extents", v3(self.metrics.extents)),
                    ("bounding_sphere_radius", Json::from(self.metrics.bounding_sphere_radius)),
                    ("surface_area_m2", Json::from(self.metrics.surface_area_m2)),
                    ("signed_volume_m3", Json::from(self.metrics.signed_volume_m3)),
                    ("is_watertight", Json::from(self.metrics.is_watertight)),
                ]),
            ),
            (
                "sockets",
                Json::arr(self.sockets.iter().map(|s| {
                    Json::obj([
                        ("name", Json::from(s.name.as_str())),
                        ("parent_joint", s.parent_joint.as_deref().map_or(Json::Null, Json::from)),
                        ("local_position", v3(s.local_position)),
                        ("local_rotation", v4(s.local_rotation)),
                        ("world_position", v3(s.world_position)),
                        ("world_rotation", v4(s.world_rotation)),
                        ("radius_m", Json::from(s.radius_m)),
                        ("signed_clearance_m", Json::from(s.signed_clearance_m)),
                        ("clip_depth_mm", Json::from(s.clip_depth_mm)),
                        ("tags", Json::obj(s.tags.iter().map(|(k, v)| (k.as_str(), Json::from(v.as_str()))))),
                    ])
                })),
            ),
            (
                "material_swaps",
                Json::obj(self.material_swaps.iter().map(|(slot, swaps)| {
                    (
                        slot.as_str(),
                        Json::obj(swaps.iter().map(|(k, swap)| {
                            (
                                k.as_str(),
                                Json::obj([
                                    ("target_material", Json::from(swap.target_material.as_str())),
                                    ("label", swap.label.as_deref().map_or(Json::Null, Json::from)),
                                    (
                                        "tags",
                                        Json::obj(swap.tags.iter().map(|(tk, tv)| (tk.as_str(), Json::from(tv.as_str())))),
                                    ),
                                ]),
                            )
                        })),
                    )
                })),
            ),
            (
                "record_hints",
                Json::obj(self.record_hints.iter().map(|(k, v)| (k.as_str(), v.to_json()))),
            ),
            (
                "audit_summary",
                Json::obj([
                    ("profile", Json::from(self.audit_summary.profile.as_str())),
                    ("passed", Json::from(self.audit_summary.passed)),
                    ("error_count", Json::from(self.audit_summary.error_count)),
                    ("warning_count", Json::from(self.audit_summary.warning_count)),
                    ("info_count", Json::from(self.audit_summary.info_count)),
                    (
                        "finding_codes",
                        Json::arr(self.audit_summary.finding_codes.iter().map(|c| Json::from(c.as_str()))),
                    ),
                ]),
            ),
        ])
    }

    pub fn to_json_pretty(&self) -> String {
        self.to_json().to_pretty()
    }

    /// Emits deterministic TOML 1.0 text parseable by `specula_core::toml::parse`.
    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "schema = {}", toml_str(&self.schema));
        let _ = writeln!(out, "asset_id = {}", toml_str(&self.asset_id));
        let _ = writeln!(out, "generator = {}", toml_str(&self.generator));
        let _ = writeln!(out, "content_hash = {}", toml_str(&self.content_hash));

        if !self.export_paths.is_empty() {
            let _ = writeln!(out, "\n[export_paths]");
            for (k, v) in &self.export_paths {
                let _ = writeln!(out, "{} = {}", toml_key(k), toml_str(v));
            }
        }

        let _ = writeln!(out, "\n[metrics]");
        let _ = writeln!(out, "vertex_count = {}", self.metrics.vertex_count);
        let _ = writeln!(out, "triangle_count = {}", self.metrics.triangle_count);
        let _ = writeln!(out, "submesh_count = {}", self.metrics.submesh_count);
        let _ = writeln!(out, "lod_count = {}", self.metrics.lod_count);
        let _ = writeln!(out, "joint_count = {}", self.metrics.joint_count);
        let _ = writeln!(out, "socket_count = {}", self.metrics.socket_count);
        let _ = writeln!(out, "material_count = {}", self.metrics.material_count);
        let _ = writeln!(out, "texture_count = {}", self.metrics.texture_count);
        let _ = writeln!(out, "aabb_min = {}", toml_f32_slice(&self.metrics.aabb_min));
        let _ = writeln!(out, "aabb_max = {}", toml_f32_slice(&self.metrics.aabb_max));
        let _ = writeln!(out, "extents = {}", toml_f32_slice(&self.metrics.extents));
        let _ = writeln!(out, "bounding_sphere_radius = {}", toml_f32(self.metrics.bounding_sphere_radius));
        let _ = writeln!(out, "surface_area_m2 = {}", toml_f64(self.metrics.surface_area_m2));
        let _ = writeln!(out, "signed_volume_m3 = {}", toml_f64(self.metrics.signed_volume_m3));
        let _ = writeln!(out, "is_watertight = {}", self.metrics.is_watertight);

        let _ = writeln!(out, "\n[audit_summary]");
        let _ = writeln!(out, "profile = {}", toml_str(&self.audit_summary.profile));
        let _ = writeln!(out, "passed = {}", self.audit_summary.passed);
        let _ = writeln!(out, "error_count = {}", self.audit_summary.error_count);
        let _ = writeln!(out, "warning_count = {}", self.audit_summary.warning_count);
        let _ = writeln!(out, "info_count = {}", self.audit_summary.info_count);
        let codes: Vec<String> = self.audit_summary.finding_codes.iter().map(|c| toml_str(c)).collect();
        let _ = writeln!(out, "finding_codes = [{}]", codes.join(", "));

        if !self.record_hints.is_empty() {
            let _ = writeln!(out, "\n[record_hints]");
            for (k, v) in &self.record_hints {
                if let Some(rendered) = toml_meta_value(v) {
                    let _ = writeln!(out, "{} = {rendered}", toml_key(k));
                }
            }
        }

        for (slot, swaps) in &self.material_swaps {
            for (swap_key, swap) in swaps {
                let _ = writeln!(out, "\n[material_swaps.{}.{}]", toml_key(slot), toml_key(swap_key));
                let _ = writeln!(out, "target_material = {}", toml_str(&swap.target_material));
                if let Some(label) = &swap.label {
                    let _ = writeln!(out, "label = {}", toml_str(label));
                }
                if !swap.tags.is_empty() {
                    let _ = writeln!(out, "tags = {}", toml_str_map(&swap.tags));
                }
            }
        }

        for s in &self.sockets {
            let _ = writeln!(out, "\n[[sockets]]");
            let _ = writeln!(out, "name = {}", toml_str(&s.name));
            if let Some(pj) = &s.parent_joint {
                let _ = writeln!(out, "parent_joint = {}", toml_str(pj));
            }
            let _ = writeln!(out, "local_position = {}", toml_f32_slice(&s.local_position));
            let _ = writeln!(out, "local_rotation = {}", toml_f32_slice(&s.local_rotation));
            let _ = writeln!(out, "world_position = {}", toml_f32_slice(&s.world_position));
            let _ = writeln!(out, "world_rotation = {}", toml_f32_slice(&s.world_rotation));
            let _ = writeln!(out, "radius_m = {}", toml_f32(s.radius_m));
            let _ = writeln!(out, "signed_clearance_m = {}", toml_f32(s.signed_clearance_m));
            let _ = writeln!(out, "clip_depth_mm = {}", toml_f32(s.clip_depth_mm));
            if !s.tags.is_empty() {
                let _ = writeln!(out, "tags = {}", toml_str_map(&s.tags));
            }
        }

        out
    }
}

fn toml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn toml_key(k: &str) -> String {
    if !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        k.to_owned()
    } else {
        toml_str(k)
    }
}

fn toml_f32(v: f32) -> String {
    if !v.is_finite() {
        return "0.0".to_owned();
    }
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') { s } else { format!("{s}.0") }
}

fn toml_f64(v: f64) -> String {
    if !v.is_finite() {
        return "0.0".to_owned();
    }
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') { s } else { format!("{s}.0") }
}

fn toml_f32_slice(vals: &[f32]) -> String {
    let parts: Vec<String> = vals.iter().copied().map(toml_f32).collect();
    format!("[{}]", parts.join(", "))
}

fn toml_str_map(map: &BTreeMap<String, String>) -> String {
    let parts: Vec<String> = map.iter().map(|(k, v)| format!("{} = {}", toml_key(k), toml_str(v))).collect();
    format!("{{ {} }}", parts.join(", "))
}

fn toml_meta_value(v: &MetaValue) -> Option<String> {
    match v {
        MetaValue::Null => None,
        MetaValue::Bool(b) => Some(b.to_string()),
        MetaValue::Int(i) => Some(i.to_string()),
        MetaValue::Float(f) => Some(toml_f64(*f)),
        MetaValue::Str(s) => Some(toml_str(s)),
        MetaValue::Array(items) => {
            let rendered: Vec<String> = items.iter().filter_map(toml_meta_value).collect();
            Some(format!("[{}]", rendered.join(", ")))
        }
        MetaValue::Map(map) => {
            let parts: Vec<String> = map
                .iter()
                .filter_map(|(k, val)| toml_meta_value(val).map(|r| format!("{} = {r}", toml_key(k))))
                .collect();
            Some(format!("{{ {} }}", parts.join(", ")))
        }
    }
}
