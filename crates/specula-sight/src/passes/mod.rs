//! Superhuman Diagnostic Sight Passes (`region_id`, `pose_strain`, `silhouette_diff`,
//! `xray_clearance`, `symmetry_diff`, `topo_texel`, `socket_sweep`, `distance_strip`, and the
//! FEM-style unified 4-panel `diagnostic_board` with exact millimeter calipers & plane slices).

pub mod diagnostic_anatomy3d;
pub mod diagnostic_anthro;
pub mod diagnostic_board;
pub mod diagnostic_caliper;
pub mod diagnostic_slice;
pub mod distance_strip;
pub mod optical_audit;
pub mod pose_strain;
pub mod region_id;
pub mod silhouette_diff;
pub mod socket_sweep;
pub mod symmetry_diff;
pub mod topo_texel;
pub mod xray_clearance;
