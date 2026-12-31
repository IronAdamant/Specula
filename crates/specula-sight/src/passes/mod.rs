//! Superhuman Diagnostic Sight Passes (`region_id`, `pose_strain`, `silhouette_diff`,
//! `xray_clearance`, `symmetry_diff`, `topo_texel`, `socket_sweep`, `distance_strip`, and the
//! FEM-style unified 4-panel `diagnostic_board` with exact millimeter calipers & plane slices).

pub mod anatomy_gates;
pub mod aov_audit;
pub mod boundary_contrast;
pub mod camera_framing;
pub mod contact_graph;
#[cfg(test)]
mod contact_graph_tests;
pub mod contour_mode;
pub mod contour_sight;
pub mod craft_v3_beard;
pub(crate) mod craft_v3_common;
pub mod craft_v3_expr;
pub mod craft_v3_hairline;
pub mod craft_v3_profile;
pub mod craft_v3_sprint_drape;
pub mod craft_v3_wrist_hand;
pub mod curvature_sight;
pub mod diagnostic_anatomy3d;
pub mod diagnostic_anthro;
pub mod diagnostic_board;
pub mod diagnostic_caliper;
pub mod diagnostic_slice;
pub mod dihedral_fairness;
pub mod distance_strip;
pub mod elastic_audit;
pub mod envelope_audit;
pub mod feature_audit;
pub mod foot_proportions;
pub mod frequency_audit;
pub mod hand_audit;
pub mod hand_proportions;
pub mod lit_shelf;
pub mod lod_diff;
pub mod loop_buckling;
#[cfg(test)]
mod loop_buckling_tests;
pub mod loop_overlay;
pub mod macro_audit;
pub mod mouth_optical_v7;
#[cfg(test)]
mod mouth_optical_v7_tests;
pub mod optical_audit;
pub mod photometric_audit;
pub mod pose_strain;
pub(crate) mod quad_topology;
pub mod reference_sight;
pub mod region_id;
pub mod regression_diff;
pub mod relief_floor;
pub mod retopo_diff;
pub mod seam_audit;
pub mod seam_cone;
pub mod semantic_optical;
pub mod silhouette_diff;
pub mod snapshot_diff;
#[cfg(test)]
mod snapshot_diff_tests;
pub mod socket_sweep;
pub mod spec_check;
pub mod spec_check_arc;
#[cfg(test)]
mod spec_check_arc_tests;
#[cfg(test)]
mod spec_check_tests;
pub mod specular_craft;
pub mod surface_continuity;
pub mod symmetry_diff;
pub mod taper_profile;
pub mod temporal_sight;
pub mod temporal_vulkan;
#[cfg(test)]
mod temporal_vulkan_tests;
pub mod topo_flow_audit;
pub mod topo_texel;
pub mod translucent_fringe;
#[cfg(test)]
mod translucent_fringe_tests;
pub mod xray_clearance;
pub mod zebra_isophote;
