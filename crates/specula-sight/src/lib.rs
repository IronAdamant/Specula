//! Specula Superhuman Sight (`specula-sight`): zero-dependency, `#![forbid(unsafe_code)]`,
//! simulation-deterministic CPU software rasterizer, 8 diagnostic sight passes, and 2×2 headless
//! turnaround snapshotter operating directly on [`specula_asset_ir::AssetIR`].
//!
//! Every pass produces both a bit-identical RGBA8/PNG image and structured `specula_core::Json`
//! metrics with zero GPU required.

#![forbid(unsafe_code)]

pub mod anatomical_frame;
pub mod diagnostic;
mod font5x7;
pub mod geom;
pub mod param_sweep;
pub mod passes;
pub mod raster;
pub mod roi_3d;
pub mod scorecard;
pub mod turnaround;

use specula_asset_ir::{AssetIR, CodecError, CodecRegistry};
use specula_core::Json;
use specula_gltf::{GlbCodec, GltfCodec};
use specula_interchange::register_interchange_codecs;
use specula_model::math3;

pub use anatomical_frame::{
    hair_loft_bounds_mm_for, infer_hair_style_family, AnatomicalFrame, HairStyleFamily,
    ReferenceScale,
};
pub use diagnostic::{MeasureSpace, ResponseMode, SightDiagnosticEnvelope, SightHotspot};
pub use roi_3d::{
    project_cheek_nasolabial_roi, project_ear_roi, project_eye_roi, project_forehead_hairline_roi,
    project_loop_roi, project_mouth_roi, project_point, project_points_roi, PixelRoi, ViewProj,
};
pub use geom::{parse_live_pose_snapshot, skin_positions_live, JointOverride, LivePoseEntity, PoseSpec};
pub use passes::anatomy_gates::{
    audit_ear_morphology, audit_eyelid_cornea_geo, audit_forehead_brow_fury, audit_hand_craft_ext,
    compute_hair_silhouette_breakup, EarMorphologyConfig, EarMorphologyReport,
    EyelidCorneaGeoConfig, EyelidCorneaGeoReport, ForeheadBrowFuryConfig, ForeheadBrowFuryReport,
    HandCraftExtConfig, HandCraftExtReport,
};
pub use passes::aov_audit::{
    audit_aov_channels, compose_aov_sheet, AovAuditReport, AovChannelSet,
};
pub use passes::boundary_contrast::{
    audit_pre_seam_boundary, audit_shingle_periodicity, audit_skin_roughness_realism,
    BoundaryContrastConfig, BoundaryContrastReport, BoundaryHotspot,
};
pub use passes::camera_framing::{
    frame_landmark_camera, frame_landmark_camera_posed, frame_target_camera, ray_bundle_occlusion,
    FramedCamera, LandmarkCameraOptions, LandmarkCameraTarget, LandmarkFramedCamera,
};
pub use passes::contact_graph::{
    audit_contact_graph, ContactGraphConfig, ContactGraphReport, ContactPairReport,
    ContactPartMesh, ContactPin, ExpectedContactRule, ForbiddenPenRule, GROUND_PART_NAME,
    MAX_GRAPH_PAIRS, MAX_GRAPH_PARTS,
};
pub use passes::contour_mode::{
    audit_contour_mode, audit_organic_alpha_canvas, render_organic_contour_canvas,
    run_contour_mode, ContourMode, ContourModeReport,
};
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
pub use passes::dihedral_fairness::{
    audit_dihedral_fairness, audit_hair_card_planks, audit_multi_angle_silhouette_3d,
    audit_multi_angle_silhouette_3d_in_frame, audit_silhouette_views, DihedralFairnessConfig,
    DihedralFairnessReport, DihedralHotspot, FairnessMode, HairCardHotspot, HairCardPlankConfig,
    HairCardPlankReport, MultiAngleSilhouetteConfig, MultiAngleSilhouetteReport,
    SilhouetteViewInput, SilhouetteViewReport,
};
pub use passes::elastic_audit::{
    audit_facial_elasticity, ElasticAuditReport, RegionElasticStats, StrainHotspot,
};
pub use passes::envelope_audit::{
    audit_deformation_envelope, render_five_angle_blueprint, BlueprintOptions,
    EnvelopeAuditReport, EnvelopePoseRow, EnvelopeRowResult, DEFAULT_FACIAL_ENVELOPE_TARGETS,
};
pub use passes::feature_audit::{audit_features_3d_and_pixels, FeatureContinuityReport};
pub use passes::foot_proportions::{
    audit_foot_proportions, FootProportionsConfig, FootProportionsReport,
};
pub use passes::frequency_audit::{
    audit_spatial_frequency, FrequencyAuditReport, FrequencyTargetBand,
};
pub use passes::hand_audit::{
    audit_hand_grip, CylinderHandle, DigitFlexionMetrics, HandAuditReport,
};
pub use passes::hand_proportions::{
    audit_hand_proportions, DigitProportionMetric, HandProportionsConfig, HandProportionsInput,
    HandProportionsReport,
};
pub use passes::lit_shelf::{
    audit_lit_shadow_shelf, audit_lit_shadow_shelf_with_exempt, LitShelfConfig, LitShelfHotspot,
    LitShelfReport,
};
pub use passes::lod_diff::{audit_lod_chain, LodDiffReport, LodLevelReport};
pub use passes::loop_buckling::{
    audit_annular_normal_buckling, audit_mesh_loop_buckling, audit_projected_loop_angularity,
    audit_silhouette_angularity, AnnularBucklingConfig, AnnularBucklingReport, BucklingHotspot,
    MeshLoopBucklingConfig, MeshLoopBucklingReport, SilhouetteAngularityConfig,
    SilhouetteAngularityReport,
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
pub use passes::mouth_optical_v7::{
    audit_aperture_circularity, audit_commissure_white_spikes, audit_corneal_catchlight,
    audit_corneal_catchlight_v8, audit_gingival_chromaticity, audit_hairline_alpha_veil,
    audit_oral_depth_and_tongue, is_mouth_tongue_name, measure_oral_3d_geometry,
    ApertureCircularityConfig, ApertureCircularityReport, CommissureSpikeConfig,
    CommissureSpikeReport, CornealCatchlightConfig, CornealCatchlightReport,
    GingivaChromaticityConfig, GingivaChromaticityReport, HairlineAlphaVeilConfig,
    HairlineAlphaVeilReport, OralDepthTongueConfig, OralDepthTongueReport,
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
pub use passes::relief_floor::{
    audit_relief_floor, is_exempt_crease_loop, ReliefFloorConfig, ReliefFloorReport,
    EXEMPT_CREASE_LOOPS,
};
pub use passes::retopo_diff::{
    diff_retopo_surface, PoleZoneFinding, RegionSurfaceDelta, RetopoDiffReport,
};
pub use passes::seam_audit::{audit_character_seams, audit_part_pair, SeamPairReport};
pub use passes::seam_cone::{
    audit_seam_cone, render_seam_cone_sheet, SeamBasis, SeamConeOptions, SeamConeReport,
    SeamConeViewReport, SeamExpectation, SEAM_CONE_ANGLES,
};
pub use passes::semantic_optical::{
    apply_pass2_fringe_exclusion, audit_live_scene_semantic_optical, audit_semantic_optical,
    build_pass2_fringe_exclusion_mask, classify_part, classify_semantic_submesh,
    is_pass2_translucent_fringe_part, rasterize_loop_exempt_mask, SemanticClass,
    SemanticOpticalReport, SubmeshOpticalStats,
};
pub use passes::snapshot_diff::{
    audit_seed_divergence, compose_visual_delta_strip, diff_metric_tables, flatten_json_numbers,
    MetricDiffEntry, MetricDiffReport, MetricDiffRule, MetricDiffStatus, MetricPolarity,
    SeedDivergenceConfig, SeedDivergenceReport, SeedPairMetric, SeedSnapshotInput,
    VisualDiffOutput,
};
pub use passes::spec_check::{
    evaluate_spec_sheet, render_spec_blueprint, resolve_endpoint, ResolvedEndpoint,
    SpecCheckReport, SpecRule, SpecRuleKind, SpecRuleResult, SpecSheetV1, SpecSubjectMesh,
    MAX_SPEC_RULES,
};
pub use passes::spec_check_arc::lookup_part_verts;
pub use passes::specular_craft::{
    audit_specular_craft, audit_specular_craft_multi, SpecularCraftConfig, SpecularCraftFrame,
    SpecularCraftReport,
};
pub use passes::surface_continuity::{
    audit_surface_continuity, RidgeHotspot, SurfaceContinuityConfig, SurfaceContinuityReport,
};
pub use passes::taper_profile::{
    analyze_polyline_taper, analyze_rigged_chain_taper, TaperBounds, TaperProfileReport,
    TaperSliceMetric,
};
pub use passes::temporal_sight::{
    evaluate_temporal_motion, evaluate_temporal_positions, TemporalFrameMetrics, TemporalReport,
};
pub use passes::temporal_vulkan::{
    audit_temporal_lod_sweep, audit_temporal_motion, audit_temporal_orbit, linear_depth_m,
    LodStepMetric, TemporalFrameInput, TemporalLodConfig, TemporalLodReport, TemporalMotionConfig,
    TemporalMotionReport, TemporalOrbitConfig, TemporalOrbitReport, DEFAULT_NEAR_M, ORTHO_FAR_M,
};
pub use passes::topo_flow_audit::{
    audit_topo_flow, AdjacentEdgeRatio, LoopFlowAlignment, PoleZoneAudit, TopoFlowAuditReport,
    TopoPoleFinding,
};
pub use passes::translucent_fringe::{
    audit_alpha_card_host_clip, audit_aperture_fringe_tears, audit_translucent_fringe,
    ApertureFringeConfig, ApertureFringeReport, CardHostClipConfig, CardHostClipReport,
    FringeHotspot, TranslucentFringeConfig, TranslucentFringeReport,
};
pub use passes::zebra_isophote::{
    audit_zebra_isophote, audit_zebra_isophote_with_exempt, render_zebra_isophote_sheet,
    ZebraHotspot, ZebraIsophoteConfig, ZebraIsophoteReport,
};
pub use raster::{Camera, Canvas, Projection, Rgba8, TURNAROUND_VIEWS};
pub use scorecard::{
    validate_two_sided, CustomGateSpec, GatePolarity, GateSample, ScorecardProfile,
    ScorecardResult, SightScorecard,
};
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
    CurvatureZebra,
    LoopOverlay,
    RetopoDiff,
    SeamAudit,
    LodDiff,
    ContourMode,
    SurfaceContinuity,
    TaperProfile,
}

impl PassKind {
    pub const ALL: [PassKind; 18] = [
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
        PassKind::CurvatureZebra,
        PassKind::LoopOverlay,
        PassKind::RetopoDiff,
        PassKind::SeamAudit,
        PassKind::LodDiff,
        PassKind::ContourMode,
        PassKind::SurfaceContinuity,
        PassKind::TaperProfile,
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
            PassKind::CurvatureZebra => "curvature_zebra",
            PassKind::LoopOverlay => "loop_overlay",
            PassKind::RetopoDiff => "retopo_diff",
            PassKind::SeamAudit => "seam_audit",
            PassKind::LodDiff => "lod_diff",
            PassKind::ContourMode => "contour_mode",
            PassKind::SurfaceContinuity => "surface_continuity",
            PassKind::TaperProfile => "taper_profile",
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
            "curvature_zebra" => Some(PassKind::CurvatureZebra),
            "loop_overlay" => Some(PassKind::LoopOverlay),
            "retopo_diff" => Some(PassKind::RetopoDiff),
            "seam_audit" => Some(PassKind::SeamAudit),
            "lod_diff" => Some(PassKind::LodDiff),
            "contour_mode" => Some(PassKind::ContourMode),
            "surface_continuity" => Some(PassKind::SurfaceContinuity),
            "taper_profile" => Some(PassKind::TaperProfile),
            _ => None,
        }
    }
}

/// Runs any [`PassKind`] on `asset` at `size` (optional comparison `target` for `SilhouetteDiff`,
/// `DiagnosticBoard`, `RetopoDiff`, and `LodDiff`; optional `pose` for `PoseStrain`,
/// `DiagnosticBoard`, and `LoopOverlay`).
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
        PassKind::CurvatureZebra => passes::curvature_sight::run(asset, size),
        PassKind::LoopOverlay => run_loop_overlay_pass(asset, pose, size),
        PassKind::RetopoDiff => run_retopo_diff_pass(asset, target, size),
        PassKind::SeamAudit => passes::seam_audit::run(asset, size),
        PassKind::LodDiff => passes::lod_diff::run(asset, target, size),
        PassKind::ContourMode => passes::contour_mode::run_default(asset, size),
        PassKind::SurfaceContinuity => passes::surface_continuity::run(asset, size),
        PassKind::TaperProfile => passes::taper_profile::run(asset, size),
    }
}

fn run_loop_overlay_pass(asset: &AssetIR, pose: Option<&PoseSpec>, size: u32) -> SightPassOutput {
    let sz = size.clamp(128, 2048);
    let posed = pose.map(|p| geom::skin_positions(asset, p));
    let pos = posed.as_deref().unwrap_or(&asset.geometry.positions);
    let (_, _, center, radius) = geom::bounds_of_positions(pos);
    let cam = Camera::from_orbit(center, radius, 25.0, 14.0, 35.0);
    let opts = LoopOverlayOptions {
        width: sz,
        height: sz,
        camera: cam,
        highlight_tris: Vec::new(),
        title: format!("LOOP OVERLAY: {}", asset.id),
        hide_hair_cards: false,
    };
    let (canvas, summary) = render_loop_overlay(asset, pos, &opts);
    SightPassOutput::from_canvas("loop_overlay", &canvas, summary.to_json())
}

fn run_retopo_diff_pass(asset: &AssetIR, target: Option<&AssetIR>, size: u32) -> SightPassOutput {
    let sz = size.clamp(128, 2048);
    let ref_asset = target.unwrap_or(asset);
    let (pa, pb) = (&ref_asset.geometry.positions, &asset.geometry.positions);
    let report = diff_retopo_surface(ref_asset, pa, asset, pb);

    let mut combined = Vec::with_capacity(pa.len() + pb.len());
    combined.extend_from_slice(pa);
    combined.extend_from_slice(pb);
    let (_, _, center, radius) = geom::bounds_of_positions(&combined);
    let cam = Camera::from_orbit(center, radius, 30.0, 16.0, 35.0);
    let light = math3::normalize([0.38, 0.72, 0.58]);
    let pw = (sz / 2).max(64);
    let header_h = 22u32;

    let mut left = Canvas::new(pw, pw, [16, 18, 24, 255]);
    for t in ref_asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pa.len() && b < pa.len() && c < pa.len() {
            left.draw_triangle_lit(&cam, [pa[a], pa[b], pa[c]], [192, 188, 182, 255], light);
        }
    }
    left.draw_label_badge(4, 4, "REF CLAY", [240, 245, 252, 255], [10, 12, 18, 215]);

    let mut right = Canvas::new(pw, pw, [16, 18, 24, 255]);
    let atris = ref_asset.geometry.indices.as_chunks::<3>().0;
    let stride = (atris.len() / 256).max(1);
    let mut vcols = vec![raster::heatmap_bgr(0.0); pb.len()];
    for (vi, &p) in pb.iter().enumerate() {
        let mut best_d2 = f32::INFINITY;
        for &t in atris.iter().step_by(stride) {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < pa.len() && b < pa.len() && c < pa.len() {
                best_d2 = best_d2.min(geom::point_triangle_distance_sq(p, pa[a], pa[b], pa[c]));
            }
        }
        let mm = if best_d2.is_finite() { best_d2.sqrt() * 1000.0 } else { 0.0 };
        vcols[vi] = raster::heatmap_bgr((mm / 5.0).clamp(0.0, 1.0));
    }
    for t in asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pb.len() && b < pb.len() && c < pb.len() {
            right.draw_triangle_heatmap_lit(&cam, [pb[a], pb[b], pb[c]], [vcols[a], vcols[b], vcols[c]], light);
        }
    }
    right.draw_label_badge(4, 4, "DELTA (0-5MM)", [240, 245, 252, 255], [10, 12, 18, 215]);

    let out_w = pw.saturating_mul(2);
    let out_h = header_h.saturating_add(pw);
    let mut board = Canvas::new(out_w, out_h, [12, 14, 20, 255]);
    board.blit(0, header_h, &left);
    board.blit(pw, header_h, &right);
    board.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, [72, 82, 102, 255]);
    board.draw_line_2d(pw as i32, header_h as i32, pw as i32, out_h as i32 - 1, [72, 82, 102, 255]);
    board.draw_text(6, 7, "RETOPO DIFF", [240, 245, 252, 255], 1);
    let stats = format!("RMS:{:.2}mm MAX:{:.2}mm", report.rms_surface_delta_mm, report.hausdorff_max_mm);
    board.draw_text((out_w as i32 - (stats.chars().count() as i32) * 6 - 6).max(6), 7, &stats, [130, 224, 245, 255], 1);
    SightPassOutput::from_canvas("retopo_diff", &board, report.to_json())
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
