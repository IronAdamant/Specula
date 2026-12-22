//! Specula Superhuman Sight (`specula-sight`): zero-dependency, `#![forbid(unsafe_code)]`,
//! simulation-deterministic CPU software rasterizer, 8 diagnostic sight passes, and 2×2 headless
//! turnaround snapshotter operating directly on [`specula_asset_ir::AssetIR`].
//!
//! Every pass produces both a bit-identical RGBA8/PNG image and structured `specula_core::Json`
//! metrics with zero GPU required.

#![forbid(unsafe_code)]

mod font5x7;
pub mod geom;
pub mod passes;
pub mod raster;
pub mod turnaround;

use specula_asset_ir::{AssetIR, CodecError, CodecRegistry};
use specula_core::Json;
use specula_gltf::{GlbCodec, GltfCodec};
use specula_interchange::register_interchange_codecs;

pub use geom::{parse_live_pose_snapshot, skin_positions_live, JointOverride, LivePoseEntity, PoseSpec};
pub use passes::aov_audit::{
    audit_aov_channels, compose_aov_sheet, AovAuditReport, AovChannelSet,
};
pub use passes::camera_framing::{frame_target_camera, ray_bundle_occlusion, FramedCamera};
pub use passes::contour_sight::{evaluate_contours, ContourReport};
pub use passes::craft_v3_beard::{audit_beard_continuity_v3, BeardContinuityV3Report};
pub use passes::craft_v3_expr::{audit_expression_v3, ExpressionV3Input, ExpressionV3Report};
pub use passes::craft_v3_hairline::{audit_hairline_nape_v3, HairlineNapeV3Report};
pub use passes::craft_v3_profile::{audit_ear_cervicomental_v3, EarCervicomentalV3Report};
pub use passes::craft_v3_sprint_drape::{
    analyze_drape_profile_mm, audit_sprint_drape_v3, SprintDrapeFrame, SprintDrapeV3Report,
};
pub use passes::craft_v3_wrist_hand::{
    audit_wrist_dorsal_hand_v3, measure_dorsal_grid_tendon_contrast, WristDorsalHandV3Report,
};
pub use passes::curvature_sight::{
    audit_curvature_fairness, compute_vertex_curvature, render_curvature_zebra_sheet,
    CurvatureAuditReport, CurvatureSheetOptions, VertexCurvatureField,
};
pub use passes::diagnostic_board::{render_diagnostic_board, DiagnosticOptions, RealtimeFrame};
pub use passes::diagnostic_caliper::{CaliperEntry, CaliperReport, HeatmapField};
pub use passes::diagnostic_slice::{SliceData, SliceLayer, SlicePlane, SliceSegment};
pub use passes::elastic_audit::{
    audit_facial_elasticity, ElasticAuditReport, RegionElasticStats, StrainHotspot,
};
pub use passes::envelope_audit::{
    audit_deformation_envelope, render_five_angle_blueprint, BlueprintOptions,
    EnvelopeAuditReport, EnvelopePoseRow, EnvelopeRowResult, DEFAULT_FACIAL_ENVELOPE_TARGETS,
};
pub use passes::feature_audit::{audit_features_3d_and_pixels, FeatureContinuityReport};
pub use passes::frequency_audit::{
    audit_spatial_frequency, FrequencyAuditReport, FrequencyTargetBand,
};
pub use passes::hand_audit::{
    audit_hand_grip, CylinderHandle, DigitFlexionMetrics, HandAuditReport,
};
pub use passes::loop_overlay::{render_loop_overlay, LoopOverlayOptions, LoopOverlaySummary};
pub use passes::macro_audit::{
    audit_eye_macro, audit_hairline_brow_macro, audit_hand_knuckle_macro, audit_mouth_teeth_macro,
    compose_macro_quad_sheet, frame_all_macro_cameras, frame_eye_macro_camera,
    frame_hairline_brow_macro_camera, frame_hand_knuckle_macro_camera,
    frame_mouth_teeth_macro_camera, EyeMacroReport, HairlineBrowMacroReport,
    HandKnuckleMacroReport, MacroAuditSuite, MacroCameraRig, MacroQuadFrames,
    MouthTeethMacroReport,
};
pub use passes::optical_audit::{
    audit_portrait_frame, audit_projected_portrait, audit_realtime_frame, check_camera_visibility,
    OpticalAuditReport,
};
pub use passes::photometric_audit::{
    audit_skin_photometry, PhotometricAuditReport, ZoneColorStats,
};
pub use passes::reference_sight::{compare_against_reference, ReferenceCompareReport};
pub use passes::regression_diff::{
    default_human_rules, diff_calipers, MetricRule, RegressionAlert, RegressionReport,
};
pub use passes::retopo_diff::{
    diff_retopo_surface, PoleZoneFinding, RegionSurfaceDelta, RetopoDiffReport,
};
pub use passes::seam_audit::{audit_character_seams, audit_part_pair, SeamPairReport};
pub use passes::semantic_optical::{
    audit_live_scene_semantic_optical, audit_semantic_optical, classify_semantic_submesh,
    SemanticClass, SemanticOpticalReport, SubmeshOpticalStats,
};
pub use passes::temporal_sight::{
    evaluate_temporal_motion, evaluate_temporal_positions, TemporalFrameMetrics, TemporalReport,
};
pub use passes::topo_flow_audit::{
    audit_topo_flow, AdjacentEdgeRatio, LoopFlowAlignment, PoleZoneAudit, TopoFlowAuditReport,
    TopoPoleFinding,
};
pub use raster::{Camera, Canvas, Projection, Rgba8, TURNAROUND_VIEWS};
pub use turnaround::{
    render_turnaround_bundle, render_turnaround_bundle_with, TurnaroundBundle, TurnaroundOptions,
};

/// Result of running one diagnostic sight pass: deterministic RGBA8 pixels, PNG bytes, and JSON metrics.
#[derive(Clone, Debug)]
pub struct SightPassOutput {
    pub pass: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub metrics: Json,
}

impl SightPassOutput {
    /// Packages a rendered [`Canvas`] and its structured metrics into a [`SightPassOutput`].
    pub fn from_canvas(pass: &str, canvas: &Canvas, metrics: Json) -> Self {
        let png_bytes = canvas.to_png();
        SightPassOutput {
            pass: pass.to_owned(),
            width: canvas.width,
            height: canvas.height,
            rgba: canvas.rgba.clone(),
            png_bytes,
            metrics,
        }
    }
}

/// All named passes supported by `specula sight --pass <name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassKind {
    Turnaround,
    RegionId,
    PoseStrain,
    SilhouetteDiff,
    XrayClearance,
    SymmetryDiff,
    TopoTexel,
    SocketSweep,
    DistanceStrip,
    DiagnosticBoard,
}

impl PassKind {
    pub const ALL: [PassKind; 10] = [
        PassKind::Turnaround,
        PassKind::RegionId,
        PassKind::PoseStrain,
        PassKind::SilhouetteDiff,
        PassKind::XrayClearance,
        PassKind::SymmetryDiff,
        PassKind::TopoTexel,
        PassKind::SocketSweep,
        PassKind::DistanceStrip,
        PassKind::DiagnosticBoard,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PassKind::Turnaround => "turnaround",
            PassKind::RegionId => "region_id",
            PassKind::PoseStrain => "pose_strain",
            PassKind::SilhouetteDiff => "silhouette_diff",
            PassKind::XrayClearance => "xray_clearance",
            PassKind::SymmetryDiff => "symmetry_diff",
            PassKind::TopoTexel => "topo_texel",
            PassKind::SocketSweep => "socket_sweep",
            PassKind::DistanceStrip => "distance_strip",
            PassKind::DiagnosticBoard => "diagnostic_board",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "turnaround" => Some(PassKind::Turnaround),
            "region_id" => Some(PassKind::RegionId),
            "pose_strain" => Some(PassKind::PoseStrain),
            "silhouette_diff" => Some(PassKind::SilhouetteDiff),
            "xray_clearance" => Some(PassKind::XrayClearance),
            "symmetry_diff" => Some(PassKind::SymmetryDiff),
            "topo_texel" => Some(PassKind::TopoTexel),
            "socket_sweep" => Some(PassKind::SocketSweep),
            "distance_strip" => Some(PassKind::DistanceStrip),
            "diagnostic_board" => Some(PassKind::DiagnosticBoard),
            _ => None,
        }
    }
}

/// Runs any [`PassKind`] on `asset` at `size` (optional comparison `target` for `SilhouetteDiff`
/// / `DiagnosticBoard` and optional `pose` for `PoseStrain` / `DiagnosticBoard`).
pub fn run_pass(
    kind: PassKind,
    asset: &AssetIR,
    size: u32,
    target: Option<&AssetIR>,
    pose: Option<&PoseSpec>,
) -> SightPassOutput {
    match kind {
        PassKind::Turnaround => turnaround::run_as_pass(asset, size, true),
        PassKind::RegionId => passes::region_id::run(asset, size),
        PassKind::PoseStrain => passes::pose_strain::run(asset, pose, size),
        PassKind::SilhouetteDiff => {
            passes::silhouette_diff::run(target.unwrap_or(asset), asset, size)
        }
        PassKind::XrayClearance => passes::xray_clearance::run(asset, size),
        PassKind::SymmetryDiff => passes::symmetry_diff::run(asset, size),
        PassKind::TopoTexel => passes::topo_texel::run(asset, size),
        PassKind::SocketSweep => passes::socket_sweep::run(asset, size),
        PassKind::DistanceStrip => passes::distance_strip::run(asset, size),
        PassKind::DiagnosticBoard => passes::diagnostic_board::run(asset, target, pose, size),
    }
}

/// Builds a unified [`CodecRegistry`] pre-registered with `glb`, `gltf`, `obj`, `stl`, and `stl_ascii`.
pub fn build_default_codec_registry() -> Result<CodecRegistry, CodecError> {
    let mut reg = CodecRegistry::new();
    reg.register_exporter(Box::new(GlbCodec))?;
    reg.register_importer(Box::new(GlbCodec))?;
    reg.register_exporter(Box::new(GltfCodec))?;
    reg.register_importer(Box::new(GltfCodec))?;
    register_interchange_codecs(&mut reg)?;
    Ok(reg)
}
