//! Deterministic multi-category asset auditor (`AuditEngine`), configurable engine-agnostic
//! [`AuditProfile`]s, and structured [`AuditReport`] with JSON (`specula.asset_audit.v1`)
//! and Markdown emitters.

mod sockets;
mod spatial_uv;
mod topo_geom;

use std::fmt::Write as _;

use specula_core::Json;

use crate::ir::AssetIR;

/// JSON schema identifier for emitted audit reports.
pub const AUDIT_SCHEMA: &str = "specula.asset_audit.v1";

/// Built-in preset kind for an [`AuditProfile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditProfileKind {
    Universal,
    SolidPrintable,
    Custom,
}

/// Configurable numeric policy parameters governing an [`AuditEngine`] pass.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditProfile {
    pub kind: AuditProfileKind,
    pub name: String,
    pub max_vertices_per_submesh: Option<u32>,
    pub max_total_triangles: Option<u32>,
    pub require_watertight: bool,
    pub strict_uv_unit_square: bool,
    pub symmetry_pos_mm: f32,
    pub symmetry_rot_deg: f32,
    pub max_socket_clip_mm: f32,
    pub duplicate_vertex_eps_m: f32,
    pub min_triangle_area_m2: f32,
    pub normal_unit_tol: f32,
    pub tangent_unit_tol: f32,
    pub ground_snap_tol_m: f32,
}

impl Default for AuditProfile {
    fn default() -> Self {
        AuditProfile::universal()
    }
}

impl AuditProfile {
    /// General-purpose engine-agnostic audit profile.
    pub fn universal() -> Self {
        AuditProfile {
            kind: AuditProfileKind::Universal,
            name: "universal".to_owned(),
            max_vertices_per_submesh: None,
            max_total_triangles: None,
            require_watertight: false,
            strict_uv_unit_square: false,
            symmetry_pos_mm: 2.0,
            symmetry_rot_deg: 2.0,
            max_socket_clip_mm: 0.5,
            duplicate_vertex_eps_m: 1e-5,
            min_triangle_area_m2: 1e-10,
            normal_unit_tol: 1e-3,
            tangent_unit_tol: 1e-3,
            ground_snap_tol_m: 1e-3,
        }
    }

    /// Watertight solid-manifold profile suitable for closed shells and physical fabrication.
    pub fn solid_printable() -> Self {
        AuditProfile {
            kind: AuditProfileKind::SolidPrintable,
            name: "solid_printable".to_owned(),
            require_watertight: true,
            ..AuditProfile::universal()
        }
    }

    /// Custom named profile starting from universal defaults.
    pub fn custom(name: impl Into<String>) -> Self {
        AuditProfile { kind: AuditProfileKind::Custom, name: name.into(), ..AuditProfile::universal() }
    }

    pub fn max_vertices_per_submesh(mut self, cap: u32) -> Self {
        self.max_vertices_per_submesh = Some(cap);
        self
    }

    pub fn max_total_triangles(mut self, cap: u32) -> Self {
        self.max_total_triangles = Some(cap);
        self
    }

    pub fn require_watertight(mut self, require: bool) -> Self {
        self.require_watertight = require;
        self
    }

    pub fn strict_uv_unit_square(mut self, strict: bool) -> Self {
        self.strict_uv_unit_square = strict;
        self
    }

    pub fn symmetry_pos_mm(mut self, mm: f32) -> Self {
        self.symmetry_pos_mm = mm;
        self
    }

    pub fn symmetry_rot_deg(mut self, deg: f32) -> Self {
        self.symmetry_rot_deg = deg;
        self
    }

    pub fn max_socket_clip_mm(mut self, mm: f32) -> Self {
        self.max_socket_clip_mm = mm;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditSeverity {
    Info,
    Warning,
    Error,
}

impl AuditSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditSeverity::Info => "info",
            AuditSeverity::Warning => "warning",
            AuditSeverity::Error => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditCategory {
    Topology,
    Geometry,
    Spatial,
    UvMaterial,
    Sockets,
}

impl AuditCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditCategory::Topology => "topology",
            AuditCategory::Geometry => "geometry",
            AuditCategory::Spatial => "spatial",
            AuditCategory::UvMaterial => "uv_material",
            AuditCategory::Sockets => "sockets",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditFinding {
    pub category: AuditCategory,
    pub severity: AuditSeverity,
    pub code: String,
    pub target: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmeshTopology {
    pub name: String,
    pub material_index: usize,
    pub unique_vertex_count: usize,
    pub triangle_count: usize,
    pub zone_bit: Option<u8>,
    pub exceeds_vertex_cap: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopologyAudit {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub submesh_count: usize,
    pub index_count: usize,
    pub trailing_indices: usize,
    pub out_of_range_indices: usize,
    pub submesh_coverage_valid: bool,
    pub submesh_stats: Vec<SubmeshTopology>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeometryAudit {
    pub non_finite_positions: usize,
    pub non_finite_normals: usize,
    pub non_finite_attributes: usize,
    pub degenerate_triangles: usize,
    pub open_edges: usize,
    pub non_manifold_edges: usize,
    pub winding_conflicts: usize,
    pub is_watertight: bool,
    pub signed_volume_m3: f64,
    pub duplicate_positions: usize,
    pub duplicate_vertices: usize,
    pub non_unit_normals: usize,
    pub non_unit_tangents: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpatialAudit {
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub extents: [f32; 3],
    pub bounding_sphere_center: [f32; 3],
    pub bounding_sphere_radius: f32,
    pub surface_area_m2: f64,
    pub area_centroid: [f32; 3],
    pub volume_centroid: Option<[f32; 3]>,
    pub ground_delta_y: f32,
    pub origin_xz_offset: [f32; 2],
    pub is_ground_snapped: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvChannelAudit {
    pub channel: usize,
    pub out_of_unit_square_vertices: usize,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub island_count: usize,
    pub uv_area_coverage: f64,
    pub texel_density_cov: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvMaterialAudit {
    pub uv_channel_count: usize,
    pub missing_uvs: bool,
    pub missing_tangents: bool,
    pub channels: Vec<UvChannelAudit>,
    pub material_count: usize,
    pub invalid_material_refs: Vec<(String, usize)>,
    pub unassigned_material_slots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SocketAuditEntry {
    pub name: String,
    pub parent_joint: Option<String>,
    pub parent_resolved: bool,
    pub local_position: [f32; 3],
    pub local_rotation: [f32; 4],
    pub world_position: [f32; 3],
    pub world_rotation: [f32; 4],
    pub radius_m: f32,
    pub aabb_signed_distance_m: f32,
    pub nearest_triangle_distance_m: f32,
    pub signed_clearance_m: f32,
    pub clip_depth_mm: f32,
    pub is_clipping: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SocketSymmetryPair {
    pub base_name: String,
    pub left_socket: String,
    pub right_socket: String,
    pub pos_delta_mm: f32,
    pub rot_delta_deg: f32,
    pub within_tolerance: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SocketAudit {
    pub socket_count: usize,
    pub entries: Vec<SocketAuditEntry>,
    pub symmetry_pairs: Vec<SocketSymmetryPair>,
}

/// Complete deterministic audit output across all 5 inspection categories.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditReport {
    pub schema: String,
    pub asset_id: String,
    pub content_hash: String,
    pub profile_name: String,
    pub passed: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub topology: TopologyAudit,
    pub geometry: GeometryAudit,
    pub spatial: SpatialAudit,
    pub uv_material: UvMaterialAudit,
    pub sockets: SocketAudit,
    pub findings: Vec<AuditFinding>,
}

/// Stateless deterministic audit runner.
pub struct AuditEngine;

impl AuditEngine {
    pub fn audit(asset: &AssetIR, profile: &AuditProfile) -> AuditReport {
        let mut findings = Vec::new();
        let topology = topo_geom::check_topology(&asset.geometry, profile, &mut findings);
        let geometry = topo_geom::check_geometry(asset, profile, &mut findings);
        let spatial = spatial_uv::check_spatial(&asset.geometry, &geometry, profile);
        let uv_material = spatial_uv::check_uv_material(asset, profile, &mut findings);
        let sockets = sockets::check_sockets(asset, &geometry, &spatial, profile, &mut findings);

        let error_count = findings.iter().filter(|f| f.severity == AuditSeverity::Error).count();
        let warning_count = findings.iter().filter(|f| f.severity == AuditSeverity::Warning).count();
        let info_count = findings.iter().filter(|f| f.severity == AuditSeverity::Info).count();

        AuditReport {
            schema: AUDIT_SCHEMA.to_owned(),
            asset_id: asset.id.clone(),
            content_hash: asset.content_hash_hex(),
            profile_name: profile.name.clone(),
            passed: error_count == 0,
            error_count,
            warning_count,
            info_count,
            topology,
            geometry,
            spatial,
            uv_material,
            sockets,
            findings,
        }
    }
}

fn json_v2(v: [f32; 2]) -> Json {
    Json::arr([Json::from(v[0]), Json::from(v[1])])
}

fn json_v3(v: [f32; 3]) -> Json {
    Json::arr([Json::from(v[0]), Json::from(v[1]), Json::from(v[2])])
}

fn json_v4(v: [f32; 4]) -> Json {
    Json::arr([Json::from(v[0]), Json::from(v[1]), Json::from(v[2]), Json::from(v[3])])
}

impl AuditReport {
    pub fn has_finding_code(&self, code: &str) -> bool {
        self.findings.iter().any(|f| f.code == code)
    }

    /// Serializes the report as canonical `specula.asset_audit.v1` JSON.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("schema", Json::from(self.schema.as_str())),
            ("asset_id", Json::from(self.asset_id.as_str())),
            ("content_hash", Json::from(self.content_hash.as_str())),
            ("profile", Json::from(self.profile_name.as_str())),
            ("passed", Json::from(self.passed)),
            ("error_count", Json::from(self.error_count)),
            ("warning_count", Json::from(self.warning_count)),
            ("info_count", Json::from(self.info_count)),
            (
                "topology",
                Json::obj([
                    ("vertex_count", Json::from(self.topology.vertex_count)),
                    ("triangle_count", Json::from(self.topology.triangle_count)),
                    ("submesh_count", Json::from(self.topology.submesh_count)),
                    ("index_count", Json::from(self.topology.index_count)),
                    ("trailing_indices", Json::from(self.topology.trailing_indices)),
                    ("out_of_range_indices", Json::from(self.topology.out_of_range_indices)),
                    ("submesh_coverage_valid", Json::from(self.topology.submesh_coverage_valid)),
                    (
                        "submeshes",
                        Json::arr(self.topology.submesh_stats.iter().map(|s| {
                            Json::obj([
                                ("name", Json::from(s.name.as_str())),
                                ("material_index", Json::from(s.material_index)),
                                ("unique_vertex_count", Json::from(s.unique_vertex_count)),
                                ("triangle_count", Json::from(s.triangle_count)),
                                ("zone_bit", s.zone_bit.map_or(Json::Null, |z| Json::from(u32::from(z)))),
                                ("exceeds_vertex_cap", Json::from(s.exceeds_vertex_cap)),
                            ])
                        })),
                    ),
                ]),
            ),
            (
                "geometry",
                Json::obj([
                    ("non_finite_positions", Json::from(self.geometry.non_finite_positions)),
                    ("non_finite_normals", Json::from(self.geometry.non_finite_normals)),
                    ("non_finite_attributes", Json::from(self.geometry.non_finite_attributes)),
                    ("degenerate_triangles", Json::from(self.geometry.degenerate_triangles)),
                    ("open_edges", Json::from(self.geometry.open_edges)),
                    ("non_manifold_edges", Json::from(self.geometry.non_manifold_edges)),
                    ("winding_conflicts", Json::from(self.geometry.winding_conflicts)),
                    ("is_watertight", Json::from(self.geometry.is_watertight)),
                    ("signed_volume_m3", Json::from(self.geometry.signed_volume_m3)),
                    ("duplicate_positions", Json::from(self.geometry.duplicate_positions)),
                    ("duplicate_vertices", Json::from(self.geometry.duplicate_vertices)),
                    ("non_unit_normals", Json::from(self.geometry.non_unit_normals)),
                    ("non_unit_tangents", Json::from(self.geometry.non_unit_tangents)),
                ]),
            ),
            (
                "spatial",
                Json::obj([
                    ("aabb_min", json_v3(self.spatial.aabb_min)),
                    ("aabb_max", json_v3(self.spatial.aabb_max)),
                    ("extents", json_v3(self.spatial.extents)),
                    ("bounding_sphere_center", json_v3(self.spatial.bounding_sphere_center)),
                    ("bounding_sphere_radius", Json::from(self.spatial.bounding_sphere_radius)),
                    ("surface_area_m2", Json::from(self.spatial.surface_area_m2)),
                    ("area_centroid", json_v3(self.spatial.area_centroid)),
                    ("volume_centroid", self.spatial.volume_centroid.map_or(Json::Null, json_v3)),
                    ("ground_delta_y", Json::from(self.spatial.ground_delta_y)),
                    ("origin_xz_offset", json_v2(self.spatial.origin_xz_offset)),
                    ("is_ground_snapped", Json::from(self.spatial.is_ground_snapped)),
                ]),
            ),
            (
                "uv_material",
                Json::obj([
                    ("uv_channel_count", Json::from(self.uv_material.uv_channel_count)),
                    ("missing_uvs", Json::from(self.uv_material.missing_uvs)),
                    ("missing_tangents", Json::from(self.uv_material.missing_tangents)),
                    (
                        "channels",
                        Json::arr(self.uv_material.channels.iter().map(|c| {
                            Json::obj([
                                ("channel", Json::from(c.channel)),
                                ("out_of_unit_square_vertices", Json::from(c.out_of_unit_square_vertices)),
                                ("uv_min", json_v2(c.uv_min)),
                                ("uv_max", json_v2(c.uv_max)),
                                ("island_count", Json::from(c.island_count)),
                                ("uv_area_coverage", Json::from(c.uv_area_coverage)),
                                ("texel_density_cov", Json::from(c.texel_density_cov)),
                            ])
                        })),
                    ),
                    ("material_count", Json::from(self.uv_material.material_count)),
                    (
                        "invalid_material_refs",
                        Json::arr(self.uv_material.invalid_material_refs.iter().map(|(name, idx)| {
                            Json::obj([("submesh", Json::from(name.as_str())), ("material_index", Json::from(*idx))])
                        })),
                    ),
                    (
                        "unassigned_material_slots",
                        Json::arr(self.uv_material.unassigned_material_slots.iter().map(|s| Json::from(s.as_str()))),
                    ),
                ]),
            ),
            (
                "sockets",
                Json::obj([
                    ("socket_count", Json::from(self.sockets.socket_count)),
                    (
                        "entries",
                        Json::arr(self.sockets.entries.iter().map(|e| {
                            Json::obj([
                                ("name", Json::from(e.name.as_str())),
                                ("parent_joint", e.parent_joint.as_deref().map_or(Json::Null, Json::from)),
                                ("parent_resolved", Json::from(e.parent_resolved)),
                                ("local_position", json_v3(e.local_position)),
                                ("local_rotation", json_v4(e.local_rotation)),
                                ("world_position", json_v3(e.world_position)),
                                ("world_rotation", json_v4(e.world_rotation)),
                                ("radius_m", Json::from(e.radius_m)),
                                ("aabb_signed_distance_m", Json::from(e.aabb_signed_distance_m)),
                                ("nearest_triangle_distance_m", Json::from(e.nearest_triangle_distance_m)),
                                ("signed_clearance_m", Json::from(e.signed_clearance_m)),
                                ("clip_depth_mm", Json::from(e.clip_depth_mm)),
                                ("is_clipping", Json::from(e.is_clipping)),
                            ])
                        })),
                    ),
                    (
                        "symmetry_pairs",
                        Json::arr(self.sockets.symmetry_pairs.iter().map(|p| {
                            Json::obj([
                                ("base_name", Json::from(p.base_name.as_str())),
                                ("left_socket", Json::from(p.left_socket.as_str())),
                                ("right_socket", Json::from(p.right_socket.as_str())),
                                ("pos_delta_mm", Json::from(p.pos_delta_mm)),
                                ("rot_delta_deg", Json::from(p.rot_delta_deg)),
                                ("within_tolerance", Json::from(p.within_tolerance)),
                            ])
                        })),
                    ),
                ]),
            ),
            (
                "findings",
                Json::arr(self.findings.iter().map(|f| {
                    Json::obj([
                        ("category", Json::from(f.category.as_str())),
                        ("severity", Json::from(f.severity.as_str())),
                        ("code", Json::from(f.code.as_str())),
                        ("target", Json::from(f.target.as_str())),
                        ("message", Json::from(f.message.as_str())),
                    ])
                })),
            ),
        ])
    }

    /// Formats a concise deterministic Markdown audit report.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let status = if self.passed { "PASS" } else { "FAIL" };
        let _ = writeln!(out, "# Asset Audit: {} ({status})", self.asset_id);
        let _ = writeln!(
            out,
            "- Schema: `{}` | Profile: `{}` | Hash: `{}`",
            self.schema, self.profile_name, self.content_hash
        );
        let _ = writeln!(
            out,
            "- Findings: {} errors, {} warnings, {} info\n",
            self.error_count, self.warning_count, self.info_count
        );
        let _ = writeln!(out, "## 1. Topology & Budgets");
        let _ = writeln!(
            out,
            "- Vertices: {} | Triangles: {} | Submeshes: {} | Coverage valid: {}\n",
            self.topology.vertex_count,
            self.topology.triangle_count,
            self.topology.submesh_count,
            self.topology.submesh_coverage_valid
        );
        let _ = writeln!(out, "## 2. Geometry Integrity");
        let _ = writeln!(
            out,
            "- Watertight: {} | Signed volume: {:.6} m^3 | Open edges: {} | Non-manifold: {} | Winding conflicts: {} | Degenerate tris: {}\n",
            self.geometry.is_watertight,
            self.geometry.signed_volume_m3,
            self.geometry.open_edges,
            self.geometry.non_manifold_edges,
            self.geometry.winding_conflicts,
            self.geometry.degenerate_triangles
        );
        let _ = writeln!(out, "## 3. Spatial & Scale");
        let _ = writeln!(
            out,
            "- Extents: [{:.4}, {:.4}, {:.4}] m | Sphere R: {:.4} m | Surface area: {:.4} m^2 | Ground delta Y: {:.4} m\n",
            self.spatial.extents[0],
            self.spatial.extents[1],
            self.spatial.extents[2],
            self.spatial.bounding_sphere_radius,
            self.spatial.surface_area_m2,
            self.spatial.ground_delta_y
        );
        let _ = writeln!(out, "## 4. UV & Material Health");
        let _ = writeln!(
            out,
            "- UV channels: {} | Materials: {} | Invalid refs: {} | Unassigned slots: {}\n",
            self.uv_material.uv_channel_count,
            self.uv_material.material_count,
            self.uv_material.invalid_material_refs.len(),
            self.uv_material.unassigned_material_slots.len()
        );
        let _ = writeln!(out, "## 5. Sockets");
        let _ = writeln!(
            out,
            "- Sockets: {} | Symmetry pairs: {}\n",
            self.sockets.socket_count,
            self.sockets.symmetry_pairs.len()
        );
        if !self.findings.is_empty() {
            let _ = writeln!(out, "## Findings");
            for f in &self.findings {
                let _ = writeln!(
                    out,
                    "- [{}] `{}` (`{}` on `{}`): {}",
                    f.severity.as_str(),
                    f.code,
                    f.category.as_str(),
                    f.target,
                    f.message
                );
            }
        }
        out
    }
}
