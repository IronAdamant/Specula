//! Sight v7/Next pure-CPU mouth, gingival, corneal catchlight, oral depth/tongue & hairline sensors.
//!
//! 1. [`audit_aperture_circularity`]: Euclidean midpoint-contour `4π·Area/P² >= 0.65` & solidity `>= 0.80`.
//! 2. [`audit_commissure_white_spikes`]: bridged oral aperture (`M_ap`, close + row-wise fill) flagging
//!    outer-20% corner teeth spikes, pale skin webs, and central bright intrusions (`== 0` hard veto).
//! 3. [`audit_gingival_chromaticity`]: arch-separated upper/lower gingival chromaticity via
//!    [`is_mouth_tongue_name`], `inv_view_proj` `px_per_mm`, strictly above upper / below lower teeth.
//! 4. [`audit_corneal_catchlight`] & [`audit_corneal_catchlight_v8`] (G2-opt): pupil-anchored
//!    catchlight; Sight Next closes the 1-px loophole requiring a coherent cluster (`>= 6 px` at
//!    `spec >= 0.35`, compact aspect, centered on visible cornea).
//! 5. [`audit_hairline_alpha_veil`]: `|albedo - albedo_no_alpha|` in `6..20 px` forehead band below hair.
//! 6. [`audit_oral_depth_and_tongue`] & [`measure_oral_3d_geometry`] (G3): 3D intra-oral depth
//!    (`>= 40 mm` incisor-to-throat, `>= 18 mm` teeth-to-tongue), prominent sculpted tongue
//!    (`>= 22%`, luma `[55, 165]`, `std(N) >= 0.14`), non-black shaded throat (`p10..p90 >= 22`,
//!    `mean_luma >= 38`, wet mucosa roughness `<= 0.28`), and taut wide-shout lip wrap (`<= 7.5 mm`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::VecDeque;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::AnatomicalFrame;
use crate::diagnostic::{sort_hotspots, MeasureSpace, SightHotspot};
use crate::passes::{craft_v3_common::{build_tri_loop_map, socket_map}, loop_buckling::trace_grid_contours, semantic_optical::{classify_part, SemanticClass}, surface_continuity::{clamp_roi, unproject_reversed_z}, translucent_fringe::morph_dilate};

/// Dedicated single-source predicate matching `__specula_mouth_tongue` / gingiva / tongue
/// submeshes while strictly excluding `__specula_oral` and `__specula_teeth`.
pub fn is_mouth_tongue_name(part_name: &str, material_name: &str) -> bool { classify_part(part_name, material_name).is_mouth_tongue() }

/// Configuration for [`audit_aperture_circularity`].
#[derive(Clone, Debug)]
pub struct ApertureCircularityConfig { pub cavity_draw_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub min_circularity: f32, pub min_solidity: f32, pub min_area_px: u32 }
impl Default for ApertureCircularityConfig { fn default() -> Self { Self { cavity_draw_ids: Vec::new(), roi: None, min_circularity: 0.65, min_solidity: 0.80, min_area_px: 16 } } }

/// Quantitative report for [`audit_aperture_circularity`].
#[derive(Clone, Debug, Default)]
pub struct ApertureCircularityReport { pub cavity_px: u64, pub component_count: u32, pub area_px: f32, pub perimeter_px: f32, pub convex_hull_area_px: f32, pub circularity: f32, pub solidity: f32, pub aspect_ratio: f32, pub passed: bool, pub failures: Vec<String> }
impl ApertureCircularityReport { pub fn to_json(&self) -> Json { Json::obj([("cavity_px", Json::from(self.cavity_px)), ("component_count", Json::from(self.component_count)), ("area_px", Json::from(rn(self.area_px, 1e2))), ("perimeter_px", Json::from(rn(self.perimeter_px, 1e2))), ("convex_hull_area_px", Json::from(rn(self.convex_hull_area_px, 1e2))), ("circularity", Json::from(rn(self.circularity, 1e4))), ("solidity", Json::from(rn(self.solidity, 1e4))), ("aspect_ratio", Json::from(rn(self.aspect_ratio, 1e3))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Configuration for [`audit_commissure_white_spikes`].
#[derive(Clone, Debug)]
pub struct CommissureSpikeConfig { pub oral_ids: Vec<u32>, pub teeth_ids: Vec<u32>, pub mouth_tongue_ids: Vec<u32>, pub skin_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub corner_fraction: f32, pub teeth_corner_luma: f32, pub skin_web_luma: f32, pub central_intrusion_luma: f32, pub max_commissure_spike_px: u32 }
impl Default for CommissureSpikeConfig { fn default() -> Self { Self { oral_ids: Vec::new(), teeth_ids: Vec::new(), mouth_tongue_ids: Vec::new(), skin_ids: Vec::new(), roi: None, corner_fraction: 0.20, teeth_corner_luma: 0.35, skin_web_luma: 0.25, central_intrusion_luma: 0.25, max_commissure_spike_px: 0 } } }

/// Quantitative report for [`audit_commissure_white_spikes`].
#[derive(Clone, Debug, Default)]
pub struct CommissureSpikeReport { pub aperture_px: u64, pub bridged_aperture_px: u64, pub commissure_spike_px: u32, pub commissure_teeth_spike_px: u32, pub commissure_skin_web_px: u32, pub central_intrusion_px: u32, pub hotspot_pixels: Vec<[u32; 2]>, pub passed: bool, pub failures: Vec<String> }
impl CommissureSpikeReport { pub fn to_json(&self) -> Json { Json::obj([("aperture_px", Json::from(self.aperture_px)), ("bridged_aperture_px", Json::from(self.bridged_aperture_px)), ("commissure_spike_px", Json::from(self.commissure_spike_px)), ("commissure_teeth_spike_px", Json::from(self.commissure_teeth_spike_px)), ("commissure_skin_web_px", Json::from(self.commissure_skin_web_px)), ("central_intrusion_px", Json::from(self.central_intrusion_px)), ("hotspot_pixels", Json::arr(self.hotspot_pixels.iter().map(|p| Json::arr([Json::from(p[0]), Json::from(p[1])])))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Configuration for [`audit_gingival_chromaticity`].
#[derive(Clone, Debug)]
pub struct GingivaChromaticityConfig { pub teeth_ids: Vec<u32>, pub mouth_tongue_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub max_vertical_mm: f32, pub max_3d_dist_mm: f32, pub max_posterior_mm: f32, pub min_gingiva_px: u32, pub min_r_minus_g: f32, pub min_r_minus_b: f32, pub min_mean_luma: f32 }
impl Default for GingivaChromaticityConfig { fn default() -> Self { Self { teeth_ids: Vec::new(), mouth_tongue_ids: Vec::new(), roi: None, max_vertical_mm: 4.5, max_3d_dist_mm: 5.0, max_posterior_mm: 3.5, min_gingiva_px: 12, min_r_minus_g: 0.08, min_r_minus_b: 0.04, min_mean_luma: 0.16 } } }

/// Quantitative report for [`audit_gingival_chromaticity`].
#[derive(Clone, Debug, Default)]
pub struct GingivaChromaticityReport { pub teeth_px: u64, pub upper_arch_px: u64, pub lower_arch_px: u64, pub px_per_mm: f32, pub gingiva_px: u32, pub rejected_inter_arch_px: u32, pub rejected_depth_px: u32, pub mean_rgb: [f32; 3], pub r_minus_g: f32, pub r_minus_b: f32, pub mean_luma: f32, pub passed: bool, pub failures: Vec<String> }
impl GingivaChromaticityReport { pub fn to_json(&self) -> Json { Json::obj([("teeth_px", Json::from(self.teeth_px)), ("upper_arch_px", Json::from(self.upper_arch_px)), ("lower_arch_px", Json::from(self.lower_arch_px)), ("px_per_mm", Json::from(rn(self.px_per_mm, 1e3))), ("gingiva_px", Json::from(self.gingiva_px)), ("rejected_inter_arch_px", Json::from(self.rejected_inter_arch_px)), ("rejected_depth_px", Json::from(self.rejected_depth_px)), ("mean_rgb", Json::arr(self.mean_rgb.map(|v| Json::from(rn(v, 1e4))))), ("r_minus_g", Json::from(rn(self.r_minus_g, 1e4))), ("r_minus_b", Json::from(rn(self.r_minus_b, 1e4))), ("mean_luma", Json::from(rn(self.mean_luma, 1e4))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Configuration for [`audit_corneal_catchlight`] and [`audit_corneal_catchlight_v8`].
#[derive(Clone, Debug)]
pub struct CornealCatchlightConfig { pub eye_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub pupil_albedo_max_luma: f32, pub iris_radius_mult: f32, pub sclera_luma_thresh: f32, pub sclera_sat_thresh: f32, pub min_specular_peak: f32, pub min_specular_contrast: f32, pub min_pbr_peak: f32, pub min_pbr_contrast: f32, pub min_pupil_px: u32, pub require_coherent_cluster: bool, pub min_cluster_px: u32, pub cluster_spec_thresh: f32, pub max_cluster_aspect: f32, pub max_cluster_center_ratio: f32 }
impl Default for CornealCatchlightConfig { fn default() -> Self { Self { eye_ids: Vec::new(), roi: None, pupil_albedo_max_luma: 0.12, iris_radius_mult: 2.4, sclera_luma_thresh: 0.72, sclera_sat_thresh: 0.16, min_specular_peak: 0.38, min_specular_contrast: 0.22, min_pbr_peak: 0.45, min_pbr_contrast: 0.28, min_pupil_px: 4, require_coherent_cluster: false, min_cluster_px: 6, cluster_spec_thresh: 0.35, max_cluster_aspect: 2.8, max_cluster_center_ratio: 0.80 } } }
impl CornealCatchlightConfig {
    /// Sight Next G2-opt preset closing the 1-px corneal catchlight loophole (`>= 6 px`, `spec >= 0.35`).
    pub fn sight_next(eye_ids: Vec<u32>) -> Self { Self { eye_ids, require_coherent_cluster: true, ..Self::default() } }
}

/// Quantitative report for [`audit_corneal_catchlight`] and [`audit_corneal_catchlight_v8`].
#[derive(Clone, Debug, Default)]
pub struct CornealCatchlightReport { pub pupil_px: u32, pub pupil_center: [f32; 2], pub r_pupil_px: f32, pub iris_pupil_px: u32, pub used_specular_aov: bool, pub specular_peak: Option<f32>, pub specular_median: Option<f32>, pub pbr_peak: f32, pub iris_median: f32, pub pbr_contrast: f32, pub catchlight_pixel: Option<[u32; 2]>, pub catchlight_cluster_px: u32, pub catchlight_cluster_aspect: f32, pub catchlight_center_dist_ratio: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl CornealCatchlightReport {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("pupil_px", Json::from(self.pupil_px)), ("pupil_center", Json::arr([Json::from(rn(self.pupil_center[0], 1e2)), Json::from(rn(self.pupil_center[1], 1e2))])), ("r_pupil_px", Json::from(rn(self.r_pupil_px, 1e2))), ("iris_pupil_px", Json::from(self.iris_pupil_px)), ("used_specular_aov", Json::from(self.used_specular_aov)), ("pbr_peak", Json::from(rn(self.pbr_peak, 1e4))), ("iris_median", Json::from(rn(self.iris_median, 1e4))), ("pbr_contrast", Json::from(rn(self.pbr_contrast, 1e4))), ("catchlight_cluster_px", Json::from(self.catchlight_cluster_px)), ("catchlight_cluster_aspect", Json::from(rn(self.catchlight_cluster_aspect, 1e3))), ("catchlight_center_dist_ratio", Json::from(rn(self.catchlight_center_dist_ratio, 1e3))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]);
        for (k, val) in [("specular_peak", self.specular_peak), ("specular_median", self.specular_median)] { if let Some(v) = val { o.set(k, Json::from(rn(v, 1e4))); } }
        if let Some(p) = self.catchlight_pixel { o.set("catchlight_pixel", Json::arr([Json::from(p[0]), Json::from(p[1])])); }
        o
    }
}

/// Configuration for [`audit_hairline_alpha_veil`].
#[derive(Clone, Debug)]
pub struct HairlineAlphaVeilConfig { pub skin_ids: Vec<u32>, pub scalp_hair_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub band_min_px: u32, pub band_max_px: u32, pub max_median_veil_delta: f32, pub max_p75_veil_delta: f32, pub min_band_px: u32 }
impl Default for HairlineAlphaVeilConfig { fn default() -> Self { Self { skin_ids: Vec::new(), scalp_hair_ids: Vec::new(), roi: None, band_min_px: 6, band_max_px: 20, max_median_veil_delta: 0.035, max_p75_veil_delta: 0.035, min_band_px: 16 } } }

/// Quantitative report for [`audit_hairline_alpha_veil`].
#[derive(Clone, Debug, Default)]
pub struct HairlineAlphaVeilReport { pub hairline_columns: u32, pub band_px: u64, pub median_veil_delta: f32, pub p75_veil_delta: f32, pub p95_veil_delta: f32, pub passed: bool, pub failures: Vec<String> }
impl HairlineAlphaVeilReport { pub fn to_json(&self) -> Json { Json::obj([("hairline_columns", Json::from(self.hairline_columns)), ("band_px", Json::from(self.band_px)), ("median_veil_delta", Json::from(rn(self.median_veil_delta, 1e4))), ("p75_veil_delta", Json::from(rn(self.p75_veil_delta, 1e4))), ("p95_veil_delta", Json::from(rn(self.p95_veil_delta, 1e4))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Configuration for Sight Next Gate G3 ([`audit_oral_depth_and_tongue`]).
#[derive(Clone, Debug)]
pub struct OralDepthTongueConfig { pub oral_cavity_ids: Vec<u32>, pub teeth_ids: Vec<u32>, pub tongue_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub min_incisor_to_throat_depth_mm: f32, pub min_teeth_to_tongue_depth_mm: f32, pub min_tongue_area_ratio: f32, pub min_tongue_mean_luma: f32, pub max_tongue_mean_luma: f32, pub min_tongue_normal_std: f32, pub min_oral_luma_spread: f32, pub min_oral_wall_mean_luma: f32, pub max_mucosa_roughness: f32, pub max_lip_flare_over_teeth_mm: f32, pub expr_lip_flare_over_teeth_mm: Option<f32>, pub head_height_m: Option<f32> }
impl Default for OralDepthTongueConfig { fn default() -> Self { Self { oral_cavity_ids: Vec::new(), teeth_ids: Vec::new(), tongue_ids: Vec::new(), roi: None, min_incisor_to_throat_depth_mm: 40.0, min_teeth_to_tongue_depth_mm: 18.0, min_tongue_area_ratio: 0.22, min_tongue_mean_luma: 55.0, max_tongue_mean_luma: 165.0, min_tongue_normal_std: 0.14, min_oral_luma_spread: 22.0, min_oral_wall_mean_luma: 38.0, max_mucosa_roughness: 0.28, max_lip_flare_over_teeth_mm: 7.5, expr_lip_flare_over_teeth_mm: None, head_height_m: None } } }
impl OralDepthTongueConfig {
    /// Scales millimetre depth/flare bounds proportionally with `asset` head height (`head_h / 0.225`).
    pub fn with_asset_head_scale(mut self, asset: &AssetIR, posed_pos: &[[f32; 3]]) -> Self { let hs = measure_oral_head_scale(asset, posed_pos); self.min_incisor_to_throat_depth_mm *= hs; self.min_teeth_to_tongue_depth_mm *= hs; self.max_lip_flare_over_teeth_mm *= hs; self.head_height_m = None; self }
}

/// Quantitative report for Sight Next Gate G3 ([`audit_oral_depth_and_tongue`]).
#[derive(Clone, Debug, Default)]
pub struct OralDepthTongueReport { pub open_mouth_px: u64, pub oral_wall_px: u64, pub teeth_px: u64, pub tongue_px: u64, pub incisor_to_throat_depth_mm: f32, pub teeth_to_tongue_depth_mm: f32, pub tongue_area_ratio: f32, pub tongue_mean_luma: f32, pub tongue_normal_std: f32, pub oral_luma_p10: f32, pub oral_luma_p90: f32, pub oral_luma_spread: f32, pub oral_wall_mean_luma: f32, pub mucosa_roughness_median: f32, pub expr_lip_flare_over_teeth_mm: Option<f32>, pub space: MeasureSpace, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl OralDepthTongueReport {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("open_mouth_px", Json::from(self.open_mouth_px)), ("oral_wall_px", Json::from(self.oral_wall_px)), ("teeth_px", Json::from(self.teeth_px)), ("tongue_px", Json::from(self.tongue_px)), ("incisor_to_throat_depth_mm", Json::from(rn(self.incisor_to_throat_depth_mm, 1e2))), ("teeth_to_tongue_depth_mm", Json::from(rn(self.teeth_to_tongue_depth_mm, 1e2))), ("tongue_area_ratio", Json::from(rn(self.tongue_area_ratio, 1e4))), ("tongue_mean_luma", Json::from(rn(self.tongue_mean_luma, 1e2))), ("tongue_normal_std", Json::from(rn(self.tongue_normal_std, 1e4))), ("oral_luma_p10", Json::from(rn(self.oral_luma_p10, 1e2))), ("oral_luma_p90", Json::from(rn(self.oral_luma_p90, 1e2))), ("oral_luma_spread", Json::from(rn(self.oral_luma_spread, 1e2))), ("oral_wall_mean_luma", Json::from(rn(self.oral_wall_mean_luma, 1e2))), ("mucosa_roughness_median", Json::from(rn(self.mucosa_roughness_median, 1e4))), ("space", Json::from(self.space.as_str())), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]);
        if let Some(v) = self.expr_lip_flare_over_teeth_mm { o.set("expr_lip_flare_over_teeth_mm", Json::from(rn(v, 1e2))); } o
    }
}

/// Audits Viseme OO oral aperture circularity (`4πA/P²`) and convex-hull solidity (`A/HullA`).
pub fn audit_aperture_circularity(width: u32, height: u32, draw_ids: &[u32], depth: &[f32], cfg: &ApertureCircularityConfig) -> ApertureCircularityReport {
    let (n_px, (rx0, ry0, rx1, ry1)) = ((width as usize).saturating_mul(height as usize), clamp_roi(width, height, cfg.roi));
    if width == 0 || height == 0 || draw_ids.len() < n_px || depth.len() < n_px { return ApertureCircularityReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if rx0 >= rx1 || ry0 >= ry1 { return ApertureCircularityReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let ((rw, rh, wu), mut cavity_px) = (((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize), 0u64);
    let mut mask = vec![false; rw * rh];
    for ly in 0..rh { for lx in 0..rw { let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx); if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.cavity_draw_ids.contains(&draw_ids[gi]) { mask[ly * rw + lx] = true; cavity_px += 1; } } }
    if cavity_px < u64::from(cfg.min_area_px) { return ApertureCircularityReport { cavity_px, failures: vec![format!("insufficient_cavity_coverage: {cavity_px} < {}", cfg.min_area_px)], ..Default::default() }; }
    let comps = connected_components(&mask, rw, rh);
    let Some(primary) = comps.first() else { return ApertureCircularityReport { cavity_px, failures: vec!["no_cavity_component".into()], ..Default::default() }; };
    let (mut pmask, mut x0, mut x1, mut y0, mut y1) = (vec![false; rw * rh], rw, 0usize, rh, 0usize);
    for &idx in primary { pmask[idx] = true; let (lx, ly) = (idx % rw, idx / rw); x0 = x0.min(lx); x1 = x1.max(lx); y0 = y0.min(ly); y1 = y1.max(ly); }
    let aspect = (x1 - x0 + 1) as f32 / (y1 - y0 + 1).max(1) as f32;
    let loops: Vec<Vec<[f32; 2]>> = trace_grid_contours(rw, rh, &pmask).into_iter().map(|lp| lp.into_iter().map(|(x, y)| [x as f32, y as f32]).collect()).collect();
    let Some(outer) = loops.into_iter().max_by(|a, b| poly_area(a).total_cmp(&poly_area(b))) else { return ApertureCircularityReport { cavity_px, component_count: comps.len() as u32, failures: vec!["no_outer_contour".into()], ..Default::default() }; };
    let smooth: Vec<[f32; 2]> = (0..outer.len()).map(|i| { let (a, b) = (outer[i], outer[(i + 1) % outer.len()]); [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])] }).collect();
    let (area, perim) = ((primary.len() as f32).min(poly_area(&smooth)).max(0.0), poly_perim(&smooth));
    let hull_a = poly_area(&convex_hull_2d(&smooth)).max(area).max(1e-6);
    let (circ, solid) = (if perim > 1e-6 { ((4.0 * PI * area) / (perim * perim)).clamp(0.0, 1.0) } else { 0.0 }, (area / hull_a).clamp(0.0, 1.0));
    let mut failures = Vec::new();
    if !cfg.min_circularity.is_finite() || circ < cfg.min_circularity { failures.push(format!("aperture_circularity {circ:.4} < {:.4}", cfg.min_circularity)); }
    if !cfg.min_solidity.is_finite() || solid < cfg.min_solidity { failures.push(format!("aperture_solidity {solid:.4} < {:.4}", cfg.min_solidity)); }
    ApertureCircularityReport { cavity_px, component_count: comps.len() as u32, area_px: area, perimeter_px: perim, convex_hull_area_px: hull_a, circularity: circ, solidity: solid, aspect_ratio: aspect, passed: failures.is_empty(), failures }
}

/// Bridged-aperture commissure white-spike & central bright-intrusion hard-veto detector.
pub fn audit_commissure_white_spikes(width: u32, height: u32, rgba: &[u8], draw_ids: &[u32], depth: &[f32], cfg: &CommissureSpikeConfig) -> CommissureSpikeReport {
    let (n_px, (rx0, ry0, rx1, ry1)) = ((width as usize).saturating_mul(height as usize), clamp_roi(width, height, cfg.roi));
    if width == 0 || height == 0 || rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px { return CommissureSpikeReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if ![cfg.corner_fraction, cfg.teeth_corner_luma, cfg.skin_web_luma, cfg.central_intrusion_luma].iter().all(|v| v.is_finite()) { return CommissureSpikeReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    if rx0 >= rx1 || ry0 >= ry1 { return CommissureSpikeReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let is_ap_id = |d: u32| d != 0 && (cfg.oral_ids.contains(&d) || cfg.teeth_ids.contains(&d) || cfg.mouth_tongue_ids.contains(&d));
    let (mut m_raw, mut ap_px, mut ax0, mut ax1, mut ay0, mut ay1) = (vec![false; rw * rh], 0u64, rw, 0usize, rh, 0usize);
    for ly in 0..rh { for lx in 0..rw { let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx); if is_fg(depth[gi]) && is_ap_id(draw_ids[gi]) { m_raw[ly * rw + lx] = true; ap_px += 1; ax0 = ax0.min(lx); ax1 = ax1.max(lx); ay0 = ay0.min(ly); ay1 = ay1.max(ly); } } }
    if ap_px == 0 { return CommissureSpikeReport { failures: vec!["insufficient_aperture_coverage: aperture_px == 0".into()], ..Default::default() }; }
    let r_close = ((ax1 - ax0 + 1).min(ay1 - ay0 + 1) / 6).clamp(2, 10);
    let mut m_ap = morph_erode_local(rw, rh, &morph_dilate(rw, rh, &m_raw, r_close), r_close);
    for (dst, &src) in m_ap.iter_mut().zip(&m_raw) { *dst |= src; }
    for ly in 0..rh { let row = ly * rw; if let (Some(l), Some(r)) = ((0..rw).find(|&lx| m_ap[row + lx]), (0..rw).rev().find(|&lx| m_ap[row + lx])) { for lx in l..=r { m_ap[row + lx] = true; } } }
    let (mut bx0, mut bx1, mut bridged_px) = (rw, 0usize, 0u64);
    for ly in 0..rh { for lx in 0..rw { if m_ap[ly * rw + lx] { bridged_px += 1; bx0 = bx0.min(lx); bx1 = bx1.max(lx); } } }
    let (bw, cf) = ((bx1 - bx0 + 1) as f32, cfg.corner_fraction.clamp(0.05, 0.45));
    let (left_cut, right_cut) = (bx0 + dmath::round(bw * cf) as usize, bx1.saturating_sub(dmath::round(bw * cf) as usize));

    // Label 8-connected bright components without blind 2-px erosion so 1..4 px rim shelves & slivers
    // cannot hide: (A) bright `teeth_ids` crowns vs isolated slivers/commissure needles, (B) `!teeth_ids` shelves/webs.
    let (mut bright_teeth, mut bright_non_ap, mut lumas, mut hit_kind) = (vec![false; rw * rh], vec![false; rw * rh], vec![0.0f32; rw * rh], vec![0u8; rw * rh]);
    for ly in 0..rh { for lx in 0..rw {
        let li = ly * rw + lx; let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx); let did = draw_ids[gi];
        if !m_ap[li] || !is_fg(depth[gi]) || did == 0 { continue; }
        let luma = srgb_luma(rgba, gi); lumas[li] = luma;
        if cfg.teeth_ids.contains(&did) { if luma > cfg.teeth_corner_luma { bright_teeth[li] = true; } }
        else if !is_ap_id(did) && luma > if (lx < left_cut || lx > right_cut) && cfg.skin_ids.contains(&did) { cfg.skin_web_luma } else { cfg.central_intrusion_luma } { bright_non_ap[li] = true; }
    } }
    let (t_comps, mut teeth_sp, mut skin_sp, mut cent_sp, mut spots) = (connected_components_n(&bright_teeth, rw, rh, true), 0u32, 0u32, 0u32, Vec::new());
    let has_main_arch = t_comps.first().is_some_and(|c| c.len() > 12);
    for (ci, comp) in t_comps.iter().enumerate() {
        let (mut x0, mut x1, mut y0, mut y1) = (rw, 0usize, rh, 0usize);
        for &li in comp { let (lx, ly) = (li % rw, li / rw); x0 = x0.min(lx); x1 = x1.max(lx); y0 = y0.min(ly); y1 = y1.max(ly); }
        let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
        let detached = comp.len() <= 6 || (ci > 0 && has_main_arch && comp.len() <= 12 && cw.min(ch) <= 2 && cw.max(ch) >= 4);
        for &li in comp { let lx = li % rw; if detached || lx < left_cut || lx > right_cut { hit_kind[li] = 1; } }
    }
    let adj8 = |li: usize, pred: &dyn Fn(usize, usize) -> bool| -> bool { let (lx, ly) = ((li % rw) as isize, (li / rw) as isize); (-1..=1).any(|dy| (-1..=1).any(|dx| (dx != 0 || dy != 0) && { let (nx, ny) = (lx + dx, ly + dy); nx >= 0 && ny >= 0 && (nx as usize) < rw && (ny as usize) < rh && pred(nx as usize, ny as usize) })) };
    for comp in connected_components_n(&bright_non_ap, rw, rh, true) {
        let borders_ap = comp.iter().any(|&li| adj8(li, &|nx, ny| m_raw[ny * rw + nx]));
        let touches_rim = comp.iter().any(|&li| { let (lx, ly) = (li % rw, li / rw); lx == 0 || ly == 0 || lx + 1 == rw || ly + 1 == rh || adj8(li, &|nx, ny| !m_ap[ny * rw + nx]) });
        let touches_teeth = comp.iter().any(|&li| adj8(li, &|nx, ny| cfg.teeth_ids.contains(&draw_ids[(ry0 as usize + ny) * wu + (rx0 as usize + nx)])));
        let (in_corner, peak_luma) = (comp.iter().any(|&li| { let lx = li % rw; lx < left_cut || lx > right_cut }), comp.iter().fold(0.0f32, |m, &li| m.max(lumas[li])));
        if !((borders_ap && comp.len() >= 4) || (in_corner && (comp.len() >= 2 || peak_luma > cfg.teeth_corner_luma)) || (!touches_rim && !touches_teeth)) { continue; }
        for &li in &comp { let (lx, ly) = (li % rw, li / rw); hit_kind[li] = if (lx < left_cut || lx > right_cut) && cfg.skin_ids.contains(&draw_ids[(ry0 as usize + ly) * wu + (rx0 as usize + lx)]) { 2 } else { 3 }; }
    }
    for ly in 0..rh { for lx in 0..rw { let hk = hit_kind[ly * rw + lx]; if hk != 0 { match hk { 1 => teeth_sp += 1, 2 => skin_sp += 1, _ => cent_sp += 1 } if spots.len() < 8 { spots.push([rx0 + lx as u32, ry0 + ly as u32]); } } } }
    let total = teeth_sp.saturating_add(skin_sp).saturating_add(cent_sp);
    let failures = if total > cfg.max_commissure_spike_px { vec![format!("commissure_spike_px {total} > {} (teeth={teeth_sp}, skin_web={skin_sp}, central={cent_sp})", cfg.max_commissure_spike_px)] } else { Vec::new() };
    CommissureSpikeReport { aperture_px: ap_px, bridged_aperture_px: bridged_px, commissure_spike_px: total, commissure_teeth_spike_px: teeth_sp, commissure_skin_web_px: skin_sp, central_intrusion_px: cent_sp, hotspot_pixels: spots, passed: failures.is_empty(), failures }
}

/// Arch-separated upper/lower gingival chromaticity audit excluding both rear & anterior dark tongue.
#[allow(clippy::too_many_arguments)]
pub fn audit_gingival_chromaticity(width: u32, height: u32, color_rgba: &[u8], draw_ids: &[u32], depth: &[f32], inv_vp: &[[f32; 4]; 4], cfg: &GingivaChromaticityConfig) -> GingivaChromaticityReport {
    let (n_px, (rx0, ry0, rx1, ry1)) = ((width as usize).saturating_mul(height as usize), clamp_roi(width, height, cfg.roi));
    if width == 0 || height == 0 || color_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px { return GingivaChromaticityReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if ![cfg.max_vertical_mm, cfg.max_3d_dist_mm, cfg.max_posterior_mm, cfg.min_r_minus_g, cfg.min_r_minus_b, cfg.min_mean_luma].iter().all(|v| v.is_finite()) { return GingivaChromaticityReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    if rx0 >= rx1 || ry0 >= ry1 { return GingivaChromaticityReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let (mut t_depths, mut row_has_t, mut t_sx, mut t_sy, mut min_ty, mut max_ty) = (Vec::new(), vec![false; rh], 0u64, 0u64, rh, 0usize);
    for (ly, row_flag) in row_has_t.iter_mut().enumerate() { for lx in 0..rw {
        let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
        if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.teeth_ids.contains(&draw_ids[gi]) { t_depths.push(depth[gi]); *row_flag = true; min_ty = min_ty.min(ly); max_ty = max_ty.max(ly); t_sx += (rx0 as usize + lx) as u64; t_sy += (ry0 as usize + ly) as u64; }
    } }
    let teeth_px = t_depths.len() as u64;
    if teeth_px == 0 { return GingivaChromaticityReport { failures: vec!["insufficient_teeth_coverage: teeth_px == 0".into()], ..Default::default() }; }
    t_depths.sort_by(f32::total_cmp);
    let Some((px_per_mm, post_dir)) = camera_scale_and_posterior((t_sx / teeth_px) as u32, (t_sy / teeth_px) as u32, width, height, t_depths[t_depths.len() / 2], inv_vp) else { return GingivaChromaticityReport { teeth_px, failures: vec!["invalid_inv_view_proj_at_teeth".into()], ..Default::default() }; };
    let (mut y_mid, gap_len) = find_inter_arch_split(&row_has_t, min_ty, max_ty);
    if gap_len < 2 && (max_ty - min_ty + 1) as f32 / px_per_mm < 11.5 {
        let (mut ma, mut mb) = (0u64, 0u64);
        for ly in 0..rh { for lx in 0..rw { let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx); if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.mouth_tongue_ids.contains(&draw_ids[gi]) { if ly < min_ty { ma += 1; } else if ly > max_ty { mb += 1; } } } }
        y_mid = if mb > ma { rh } else { 0 };
    }
    let (mut upper_top, mut upper_bot, mut lower_top, mut lower_bot, mut upper_px, mut lower_px) = (vec![None::<(usize, [f32; 3])>; rw], vec![None::<usize>; rw], vec![None::<usize>; rw], vec![None::<(usize, [f32; 3])>; rw], 0u64, 0u64);
    for ly in 0..rh { for lx in 0..rw {
        let (px, py) = (rx0 + lx as u32, ry0 + ly as u32); let gi = py as usize * wu + px as usize;
        if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.teeth_ids.contains(&draw_ids[gi]) { continue; }
        let Some(wp) = unproject_reversed_z(px, py, width, height, depth[gi], inv_vp) else { continue };
        if ly < y_mid { upper_px += 1; if upper_top[lx].is_none() { upper_top[lx] = Some((ly, wp)); } upper_bot[lx] = Some(ly); } else { lower_px += 1; if lower_top[lx].is_none() { lower_top[lx] = Some(ly); } lower_bot[lx] = Some((ly, wp)); }
    } }
    let (max_dy, mut g_px, mut rej_inter, mut rej_depth, mut sr, mut sg, mut sb) = ((dmath::round(cfg.max_vertical_mm * px_per_mm) as usize).clamp(1, 64), 0u32, 0u32, 0u32, 0.0f64, 0.0f64, 0.0f64);
    for ly in 0..rh { for lx in 0..rw {
        let (px, py) = (rx0 + lx as u32, ry0 + ly as u32); let gi = py as usize * wu + px as usize;
        if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.mouth_tongue_ids.contains(&draw_ids[gi]) { continue; }
        let (below_up, above_lo) = (upper_bot[lx].is_some_and(|ub| ly >= ub), lower_top[lx].is_some_and(|lt| ly <= lt));
        if (below_up && above_lo) || (below_up && lower_top[lx].is_none()) || (above_lo && upper_bot[lx].is_none()) { rej_inter += 1; continue; }
        let Some(t_wp) = find_gingiva_anchor(lx, ly, max_dy, rw, &upper_top, &lower_bot) else { rej_inter += 1; continue };
        let Some(g_wp) = unproject_reversed_z(px, py, width, height, depth[gi], inv_vp) else { continue };
        let delta = math3::sub(g_wp, t_wp);
        if math3::length(delta) * 1000.0 > cfg.max_3d_dist_mm || math3::dot(delta, post_dir) * 1000.0 > cfg.max_posterior_mm { rej_depth += 1; continue; }
        let o = gi * 4; sr += f64::from(color_rgba[o]) / 255.0; sg += f64::from(color_rgba[o + 1]) / 255.0; sb += f64::from(color_rgba[o + 2]) / 255.0; g_px += 1;
    } }
    let mut failures = Vec::new();
    if g_px == 0 || g_px < cfg.min_gingiva_px { failures.push(format!("insufficient_gingiva_px {g_px} < {}", cfg.min_gingiva_px.max(1))); return GingivaChromaticityReport { teeth_px, upper_arch_px: upper_px, lower_arch_px: lower_px, px_per_mm, gingiva_px: g_px, rejected_inter_arch_px: rej_inter, rejected_depth_px: rej_depth, passed: false, failures, ..Default::default() }; }
    let inv = 1.0 / f64::from(g_px); let (mr, mg, mb) = ((sr * inv) as f32, (sg * inv) as f32, (sb * inv) as f32); let (rg, rb, luma) = (mr - mg, mr - mb, 0.2126 * mr + 0.7152 * mg + 0.0722 * mb);
    for (ok, m) in [(rg >= cfg.min_r_minus_g, format!("gingiva R-G {rg:.4} < {:.4}", cfg.min_r_minus_g)), (rb >= cfg.min_r_minus_b, format!("gingiva R-B {rb:.4} < {:.4}", cfg.min_r_minus_b)), (luma >= cfg.min_mean_luma, format!("gingiva mean_luma {luma:.4} < {:.4}", cfg.min_mean_luma))] { if !ok { failures.push(m); } }
    GingivaChromaticityReport { teeth_px, upper_arch_px: upper_px, lower_arch_px: lower_px, px_per_mm, gingiva_px: g_px, rejected_inter_arch_px: rej_inter, rejected_depth_px: rej_depth, mean_rgb: [mr, mg, mb], r_minus_g: rg, r_minus_b: rb, mean_luma: luma, passed: failures.is_empty(), failures }
}

/// Eye-color-invariant pupil-anchored corneal catchlight audit (prefers `specular` AOV directly).
/// Set `cfg.require_coherent_cluster = true` (or call [`audit_corneal_catchlight_v8`]) to enforce
/// Sight Next G2-opt (`>= 6 px` cluster at `spec >= 0.35`, compact aspect, centered on cornea).
#[allow(clippy::too_many_arguments)]
pub fn audit_corneal_catchlight(width: u32, height: u32, pbr_rgba: &[u8], albedo_rgba: &[u8], specular_rgba: Option<&[u8]>, draw_ids: &[u32], depth: &[f32], cfg: &CornealCatchlightConfig) -> CornealCatchlightReport {
    let (n_px, (rx0, ry0, rx1, ry1)) = ((width as usize).saturating_mul(height as usize), clamp_roi(width, height, cfg.roi));
    if width == 0 || height == 0 || pbr_rgba.len() < n_px.saturating_mul(4) || albedo_rgba.len() < n_px.saturating_mul(4) || specular_rgba.is_some_and(|b| b.len() < n_px.saturating_mul(4)) || draw_ids.len() < n_px || depth.len() < n_px { return CornealCatchlightReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if cfg.iris_radius_mult <= 0.0 || ![cfg.pupil_albedo_max_luma, cfg.iris_radius_mult, cfg.sclera_luma_thresh, cfg.sclera_sat_thresh, cfg.min_specular_peak, cfg.min_specular_contrast, cfg.min_pbr_peak, cfg.min_pbr_contrast, cfg.cluster_spec_thresh, cfg.max_cluster_aspect, cfg.max_cluster_center_ratio].iter().all(|v| v.is_finite()) { return CornealCatchlightReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    if rx0 >= rx1 || ry0 >= ry1 { return CornealCatchlightReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let mut pupil_mask = vec![false; rw * rh];
    for ly in 0..rh { for lx in 0..rw { let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx); if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.eye_ids.contains(&draw_ids[gi]) && srgb_luma(albedo_rgba, gi) < cfg.pupil_albedo_max_luma { pupil_mask[ly * rw + lx] = true; } } }
    let comps = connected_components(&pupil_mask, rw, rh);
    let Some(primary) = comps.first().filter(|c| c.len() >= cfg.min_pupil_px as usize) else { return CornealCatchlightReport { failures: vec!["insufficient_pupil_px".into()], ..Default::default() }; };
    let (pupil_px, (sx, sy)) = (primary.len() as u32, primary.iter().fold((0.0f64, 0.0f64), |(ax, ay), &i| (ax + f64::from(rx0 + (i % rw) as u32) + 0.5, ay + f64::from(ry0 + (i / rw) as u32) + 0.5)));
    let (pcx, pcy, r_pupil) = ((sx / f64::from(pupil_px)) as f32, (sy / f64::from(pupil_px)) as f32, ((pupil_px as f32) / PI).sqrt().max(1.5));
    let (max_r, spec_buf) = (cfg.iris_radius_mult * r_pupil, specular_rgba.filter(|b| b.len() >= n_px.saturating_mul(4)));
    let (max_r2, mut cl_mask) = (max_r * max_r, vec![false; rw * rh]);
    let (mut pbr_vals, mut spec_vals, mut best_score, mut best_px) = (Vec::new(), Vec::new(), -1.0f32, None::<[u32; 2]>);
    for ly in 0..rh {
        let (py, dy) = (ry0 + ly as u32, (ry0 + ly as u32) as f32 + 0.5 - pcy); if dy * dy > max_r2 { continue; }
        for lx in 0..rw {
            let (px, dx) = (rx0 + lx as u32, (rx0 + lx as u32) as f32 + 0.5 - pcx); let gi = py as usize * wu + px as usize;
            if dx * dx + dy * dy > max_r2 || !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.eye_ids.contains(&draw_ids[gi]) || (srgb_luma(albedo_rgba, gi) > cfg.sclera_luma_thresh && srgb_sat(albedo_rgba, gi) < cfg.sclera_sat_thresh) { continue; }
            let pl = srgb_luma(pbr_rgba, gi); pbr_vals.push(pl);
            let sc = if let Some(sb) = spec_buf { let sl = srgb_luma(sb, gi); spec_vals.push(sl); sl } else { pl };
            if sc >= cfg.cluster_spec_thresh { cl_mask[ly * rw + lx] = true; }
            if sc > best_score { best_score = sc; best_px = Some([px, py]); }
        }
    }
    if pbr_vals.len() < 8 { return CornealCatchlightReport { pupil_px, pupil_center: [pcx, pcy], r_pupil_px: r_pupil, iris_pupil_px: pbr_vals.len() as u32, failures: vec!["insufficient_iris_pupil_px".into()], ..Default::default() }; }
    pbr_vals.sort_by(f32::total_cmp);
    let (pbr_peak, iris_median, mut failures, mut hotspots) = (pbr_vals[pbr_vals.len() - 1], pbr_vals[pbr_vals.len() / 2], Vec::new(), Vec::new());
    let (pbr_contrast, (cl_px, cl_aspect, cl_dist_r, cl_cent)) = (pbr_peak - iris_median, analyze_catchlight_cluster(&cl_mask, rw, rh, rx0, ry0, pcx, pcy, max_r));
    let (used_spec, spec_peak, spec_med) = if !spec_vals.is_empty() {
        spec_vals.sort_by(f32::total_cmp); let (sp, sm) = (spec_vals[spec_vals.len() - 1], spec_vals[spec_vals.len() / 2]);
        if sp < cfg.min_specular_peak { failures.push(format!("specular_peak {sp:.4} < {:.4}", cfg.min_specular_peak)); }
        if (sp - sm) < cfg.min_specular_contrast { failures.push(format!("specular_contrast {:.4} < {:.4}", sp - sm, cfg.min_specular_contrast)); }
        (true, Some(sp), Some(sm))
    } else {
        if pbr_peak < cfg.min_pbr_peak { failures.push(format!("pbr_peak {pbr_peak:.4} < {:.4}", cfg.min_pbr_peak)); }
        if pbr_contrast < cfg.min_pbr_contrast { failures.push(format!("pbr_contrast {pbr_contrast:.4} < {:.4}", cfg.min_pbr_contrast)); }
        (false, None, None)
    };
    if cfg.require_coherent_cluster {
        let spx = cl_cent.or(best_px).unwrap_or([pcx as u32, pcy as u32]);
        if cl_px < cfg.min_cluster_px { failures.push(format!("corneal_catchlight_cluster_px {cl_px} < {} (at spec >= {:.2})", cfg.min_cluster_px, cfg.cluster_spec_thresh)); hotspots.push(SightHotspot::new("corneal_cluster_px", cl_px as f32 - cfg.min_cluster_px as f32, "px", [0.0; 3], "cornea").with_px(spx)); }
        if cl_px >= 2 && cl_aspect > cfg.max_cluster_aspect { failures.push(format!("corneal_catchlight_aspect {cl_aspect:.2} > {:.2}", cfg.max_cluster_aspect)); hotspots.push(SightHotspot::new("corneal_cluster_aspect", cl_aspect - cfg.max_cluster_aspect, "ratio", [0.0; 3], "cornea").with_px(spx)); }
        if cl_px > 0 && cl_dist_r > cfg.max_cluster_center_ratio { failures.push(format!("corneal_catchlight_off_center {cl_dist_r:.2} > {:.2}", cfg.max_cluster_center_ratio)); hotspots.push(SightHotspot::new("corneal_cluster_center", cl_dist_r - cfg.max_cluster_center_ratio, "ratio", [0.0; 3], "cornea").with_px(spx)); }
    }
    CornealCatchlightReport { pupil_px, pupil_center: [pcx, pcy], r_pupil_px: r_pupil, iris_pupil_px: pbr_vals.len() as u32, used_specular_aov: used_spec, specular_peak: spec_peak, specular_median: spec_med, pbr_peak, iris_median, pbr_contrast, catchlight_pixel: best_px, catchlight_cluster_px: cl_px, catchlight_cluster_aspect: cl_aspect, catchlight_center_dist_ratio: cl_dist_r, hotspots, passed: failures.is_empty(), failures }
}

/// Sight Next G2-opt corneal catchlight audit unconditionally enforcing coherent cluster criteria
/// (`>= 6 px` with `spec >= 0.35`, compact aspect ratio, centered on visible cornea).
#[allow(clippy::too_many_arguments)]
pub fn audit_corneal_catchlight_v8(width: u32, height: u32, pbr_rgba: &[u8], albedo_rgba: &[u8], specular_rgba: Option<&[u8]>, draw_ids: &[u32], depth: &[f32], cfg: &CornealCatchlightConfig) -> CornealCatchlightReport {
    let mut c = cfg.clone(); c.require_coherent_cluster = true;
    audit_corneal_catchlight(width, height, pbr_rgba, albedo_rgba, specular_rgba, draw_ids, depth, &c)
}

/// Audits Sight Next Gate G3: 3D intra-oral depth span (`>= 40 mm` incisor-to-throat, `>= 18 mm`
/// teeth-to-tongue), prominent sculpted tongue (`>= 22%`, luma `[55, 165]`, `std(N) >= 0.14`),
/// non-black shaded oral/throat interior (`p90 - p10 >= 22`, `mean_luma >= 38`, wet mucosa
/// roughness `<= 0.28`), and taut wide-shout lip wrap (`<= 7.5 mm`).
#[allow(clippy::too_many_arguments)]
pub fn audit_oral_depth_and_tongue(width: u32, height: u32, pbr_rgba: &[u8], normals_rgba: &[u8], orm_rgba: &[u8], draw_ids: &[u32], depth: &[f32], inv_vp: &[[f32; 4]; 4], cfg: &OralDepthTongueConfig) -> OralDepthTongueReport {
    let (n_px, (rx0, ry0, rx1, ry1)) = ((width as usize).saturating_mul(height as usize), clamp_roi(width, height, cfg.roi));
    if width == 0 || height == 0 || pbr_rgba.len() < n_px.saturating_mul(4) || normals_rgba.len() < n_px.saturating_mul(4) || orm_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px { return OralDepthTongueReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if ![cfg.min_incisor_to_throat_depth_mm, cfg.min_teeth_to_tongue_depth_mm, cfg.min_tongue_area_ratio, cfg.min_tongue_mean_luma, cfg.max_tongue_mean_luma, cfg.min_tongue_normal_std, cfg.min_oral_luma_spread, cfg.min_oral_wall_mean_luma, cfg.max_mucosa_roughness, cfg.max_lip_flare_over_teeth_mm].iter().all(|v| v.is_finite()) || cfg.expr_lip_flare_over_teeth_mm.is_some_and(|v| !v.is_finite()) || cfg.head_height_m.is_some_and(|v| !v.is_finite() || v <= 0.0) { return OralDepthTongueReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    if rx0 >= rx1 || ry0 >= ry1 { return OralDepthTongueReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (hs, wu) = (cfg.head_height_m.map_or(1.0, |h| h / 0.225), width as usize);
    let (min_throat_mm, min_tongue_mm, max_flare_mm) = (cfg.min_incisor_to_throat_depth_mm * hs, cfg.min_teeth_to_tongue_depth_mm * hs, cfg.max_lip_flare_over_teeth_mm * hs);
    let (mut t_pts, mut tg_pts, mut or_pts, mut tg_lumas, mut tg_nrms, mut or_lumas, mut muc_r) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut ref_sx, mut ref_sy, mut ref_d, mut first_or, mut first_tg) = (0u64, 0u64, Vec::new(), None::<[u32; 2]>, None::<[u32; 2]>);
    for py in ry0..ry1 { for px in rx0..rx1 {
        let gi = py as usize * wu + px as usize; if !is_fg(depth[gi]) || draw_ids[gi] == 0 { continue; }
        let did = draw_ids[gi];
        let (is_t, is_tg, is_or) = (cfg.teeth_ids.contains(&did), cfg.tongue_ids.contains(&did), cfg.oral_cavity_ids.contains(&did));
        if !is_t && !is_tg && !is_or { continue; }
        let Some(wp) = unproject_reversed_z(px, py, width, height, depth[gi], inv_vp) else { continue };
        let (l255, rough) = (srgb_luma(pbr_rgba, gi) * 255.0, f32::from(orm_rgba[gi * 4 + 1]) / 255.0);
        if is_t { t_pts.push(wp); ref_sx += u64::from(px); ref_sy += u64::from(py); ref_d.push(depth[gi]); }
        else if is_tg {
            tg_pts.push(wp); tg_lumas.push(l255); muc_r.push(rough); first_tg.get_or_insert([px, py]);
            let o = gi * 4; let n0 = [f32::from(normals_rgba[o]) / 127.5 - 1.0, f32::from(normals_rgba[o + 1]) / 127.5 - 1.0, f32::from(normals_rgba[o + 2]) / 127.5 - 1.0];
            let nl = math3::length(n0); if nl.is_finite() && nl > 0.05 { tg_nrms.push(math3::scale(n0, 1.0 / nl)); }
        } else if is_or { or_pts.push(wp); or_lumas.push(l255); muc_r.push(rough); first_or.get_or_insert([px, py]); }
    } }
    let (teeth_px, tongue_px, oral_wall_px) = (t_pts.len() as u64, tg_pts.len() as u64, or_pts.len() as u64);
    let open_mouth_px = teeth_px + tongue_px + oral_wall_px;
    if open_mouth_px == 0 { return OralDepthTongueReport { failures: vec!["insufficient_open_mouth_coverage: open_mouth_px == 0".into()], ..Default::default() }; }
    let (cx, cy, d_ref) = if !ref_d.is_empty() { ref_d.sort_by(f32::total_cmp); ((ref_sx / teeth_px) as u32, (ref_sy / teeth_px) as u32, ref_d[ref_d.len() / 2]) } else { let p = first_or.or(first_tg).unwrap_or([(rx0 + rx1) / 2, (ry0 + ry1) / 2]); (p[0], p[1], depth[p[1] as usize * wu + p[0] as usize]) };
    let Some((_, post_dir)) = camera_scale_and_posterior(cx, cy, width, height, d_ref, inv_vp) else { return OralDepthTongueReport { open_mouth_px, oral_wall_px, teeth_px, tongue_px, failures: vec!["invalid_inv_view_proj_at_mouth".into()], ..Default::default() }; };
    let proj_mm = |pts: &[[f32; 3]]| -> Vec<f32> { let mut v: Vec<f32> = pts.iter().map(|&p| math3::dot(p, post_dir) * 1000.0).collect(); v.sort_by(f32::total_cmp); v };
    let (t_s, tg_s, or_s) = (proj_mm(&t_pts), proj_mm(&tg_pts), proj_mm(&or_pts));
    let s_inc = if !t_s.is_empty() { pct(&t_s, 0.05) } else { tg_s.first().copied().into_iter().chain(or_s.first().copied()).fold(f32::INFINITY, f32::min) };
    let (depth_throat, depth_tongue) = (if !or_s.is_empty() && s_inc.is_finite() { (pct(&or_s, 0.95) - s_inc).max(0.0) } else { 0.0 }, if !tg_s.is_empty() && s_inc.is_finite() { (pct(&tg_s, 0.90) - s_inc).max(0.0) } else { 0.0 });
    let (tg_ratio, tg_luma, tg_nstd) = (tongue_px as f32 / open_mouth_px as f32, mean_f32(&tg_lumas), vec3_std(&tg_nrms));
    or_lumas.sort_by(f32::total_cmp); muc_r.sort_by(f32::total_cmp);
    let (or_p10, or_p90, or_mean, muc_med) = (pct(&or_lumas, 0.10), pct(&or_lumas, 0.90), mean_f32(&or_lumas), if !muc_r.is_empty() { pct(&muc_r, 0.50) } else { 1.0 });
    let or_spread = (or_p90 - or_p10).max(0.0);
    let (mut failures, mut hotspots) = (Vec::new(), Vec::new());
    let mut push_fail = |msg: String, gate: &str, delta: f32, unit: &'static str, px: Option<[u32; 2]>, part: &str| { let p = px.unwrap_or([(rx0 + rx1) / 2, (ry0 + ry1) / 2]); let wp = unproject_reversed_z(p[0], p[1], width, height, depth[p[1] as usize * wu + p[0] as usize], inv_vp).unwrap_or([0.0; 3]); failures.push(msg); hotspots.push(SightHotspot::new(gate, delta, unit, wp, part).with_px(p)); };
    if depth_throat < min_throat_mm { push_fail(format!("incisor_to_throat_depth_mm {depth_throat:.2} < {min_throat_mm:.2}"), "oral_throat_depth", depth_throat - min_throat_mm, "mm", first_or, "oral_cavity"); }
    if depth_tongue < min_tongue_mm { push_fail(format!("teeth_to_tongue_depth_mm {depth_tongue:.2} < {min_tongue_mm:.2}"), "oral_tongue_depth", depth_tongue - min_tongue_mm, "mm", first_tg.or(first_or), "tongue"); }
    if tg_ratio < cfg.min_tongue_area_ratio { push_fail(format!("tongue_area_ratio {tg_ratio:.3} < {:.3}", cfg.min_tongue_area_ratio), "tongue_area_ratio", tg_ratio - cfg.min_tongue_area_ratio, "ratio", first_tg.or(first_or), "tongue"); }
    if tg_luma < cfg.min_tongue_mean_luma || tg_luma > cfg.max_tongue_mean_luma { push_fail(format!("tongue_mean_luma {tg_luma:.1} outside [{:.1}, {:.1}]", cfg.min_tongue_mean_luma, cfg.max_tongue_mean_luma), "tongue_luma", if tg_luma < cfg.min_tongue_mean_luma { tg_luma - cfg.min_tongue_mean_luma } else { tg_luma - cfg.max_tongue_mean_luma }, "ratio", first_tg.or(first_or), "tongue"); }
    if tg_nstd < cfg.min_tongue_normal_std { push_fail(format!("tongue_normal_std {tg_nstd:.3} < {:.3}", cfg.min_tongue_normal_std), "tongue_normal_std", tg_nstd - cfg.min_tongue_normal_std, "ratio", first_tg.or(first_or), "tongue"); }
    if or_spread < cfg.min_oral_luma_spread { push_fail(format!("oral_luma_spread {or_spread:.1} < {:.1}", cfg.min_oral_luma_spread), "oral_flat_black", or_spread - cfg.min_oral_luma_spread, "ratio", first_or, "oral_cavity"); }
    if or_mean < cfg.min_oral_wall_mean_luma { push_fail(format!("oral_wall_mean_luma {or_mean:.1} < {:.1}", cfg.min_oral_wall_mean_luma), "oral_wall_dark", or_mean - cfg.min_oral_wall_mean_luma, "ratio", first_or, "oral_cavity"); }
    if muc_med > cfg.max_mucosa_roughness { push_fail(format!("mucosa_roughness_median {muc_med:.3} > {:.3}", cfg.max_mucosa_roughness), "mucosa_dry_chalk", muc_med - cfg.max_mucosa_roughness, "ratio", first_or.or(first_tg), "oral_cavity"); }
    if let Some(fl) = cfg.expr_lip_flare_over_teeth_mm { if fl > max_flare_mm { push_fail(format!("expr_lip_flare_over_teeth_mm {fl:.2} > {max_flare_mm:.2}"), "expr_lip_flare", fl - max_flare_mm, "mm", first_or, "lips"); } }
    sort_hotspots(&mut hotspots, 16);
    OralDepthTongueReport { open_mouth_px, oral_wall_px, teeth_px, tongue_px, incisor_to_throat_depth_mm: depth_throat, teeth_to_tongue_depth_mm: depth_tongue, tongue_area_ratio: tg_ratio, tongue_mean_luma: tg_luma, tongue_normal_std: tg_nstd, oral_luma_p10: or_p10, oral_luma_p90: or_p90, oral_luma_spread: or_spread, oral_wall_mean_luma: or_mean, mucosa_roughness_median: muc_med, expr_lip_flare_over_teeth_mm: cfg.expr_lip_flare_over_teeth_mm, space: MeasureSpace::Posed, hotspots, passed: failures.is_empty(), failures }
}

/// Returns head scale `head_h / 0.225` when head height landmarks exist (`1.0` adult default).
pub fn measure_oral_head_scale(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> f32 { resolve_oral_head_frame(asset, posed_pos).3 }

/// Scales the `40.0 mm` (`0.040 m`) oral pharyngeal depth floor proportionally with head scale
/// (`40.0 * (head_h / 0.225)` when head height landmarks exist, defaulting to `40.0 mm` at adult scale).
pub fn oral_depth_floor_mm(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> f32 { 40.0 * measure_oral_head_scale(asset, posed_pos) }

/// Pure-CPU 3D oral geometry metrics directly from a posed `AssetIR` evaluated in the head's
/// local `(right, up, forward)` frame: returns `(incisor_to_throat_depth_mm, teeth_to_tongue_depth_mm, expr_lip_flare_over_teeth_mm)`.
pub fn measure_oral_3d_geometry(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> (f32, f32, f32) {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if posed_pos.is_empty() || tris.is_empty() { return (0.0, 0.0, 0.0); }
    let tri_loop = build_tri_loop_map(asset, tris.len());
    let ((e_lat, e_up, e_fwd, hs), mut is_lip_v, mut has_lip_loops) = (resolve_oral_head_frame(asset, posed_pos), vec![false; posed_pos.len()], false);
    for (ti, &t) in tris.iter().enumerate() { if matches!(tri_loop[ti].as_deref(), Some("face.mouth_upper_lip" | "face.mouth_lower_lip")) { has_lip_loops = true; for &vi in &t { if (vi as usize) < is_lip_v.len() { is_lip_v[vi as usize] = true; } } } }
    let to_loc = |p: [f32; 3]| [math3::dot(p, e_lat), math3::dot(p, e_up), math3::dot(p, e_fwd)];
    let (mut t_max_z, mut or_min_z, mut tg_only_min_z, mut ging_min_z, mut t_lo, mut t_hi, mut skin_v) =
        (f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY, f32::INFINITY, [f32::INFINITY; 3], [f32::NEG_INFINITY; 3], Vec::new());
    let idx = &asset.geometry.indices;
    for sm in &asset.geometry.submeshes {
        let cls = classify_part(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        for &vi in &idx[sm.first_index as usize..(sm.first_index as usize + sm.index_count as usize).min(idx.len())] {
            let v = vi as usize; let Some(&pw) = posed_pos.get(v) else { continue }; if !pw.iter().all(|c| c.is_finite()) { continue; }
            let p = to_loc(pw);
            match cls {
                SemanticClass::Teeth => { t_max_z = t_max_z.max(p[2]); for k in 0..3 { t_lo[k] = t_lo[k].min(p[k]); t_hi[k] = t_hi[k].max(p[k]); } }
                SemanticClass::OralCavity => or_min_z = or_min_z.min(p[2]),
                SemanticClass::Tongue => tg_only_min_z = tg_only_min_z.min(p[2]),
                SemanticClass::Gingiva => ging_min_z = ging_min_z.min(p[2]),
                SemanticClass::Skin if !has_lip_loops || is_lip_v[v] => skin_v.push(p), _ => {}
            }
        }
    }
    if !t_max_z.is_finite() { return (0.0, 0.0, 0.0); }
    let tg_min_z = if tg_only_min_z.is_finite() { tg_only_min_z } else { ging_min_z };
    let (cx, y_lo, y_hi) = (0.5 * (t_lo[0] + t_hi[0]), t_lo[1] - 0.018 * hs, t_hi[1] + 0.015 * hs);
    let lip_z = skin_v.iter().filter(|p| (p[0] - cx).abs() <= 0.024 * hs && (has_lip_loops || (p[1] >= y_lo && p[1] <= y_hi)) && p[2] >= t_lo[2] - 0.015 * hs).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
    (if or_min_z.is_finite() { ((t_max_z - or_min_z) * 1000.0).max(0.0) } else { 0.0 }, if tg_min_z.is_finite() { ((t_max_z - tg_min_z) * 1000.0).max(0.0) } else { 0.0 }, if lip_z.is_finite() { ((lip_z - t_max_z) * 1000.0).max(0.0) } else { 0.0 })
}

fn resolve_oral_head_frame(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
    if socket_map(asset).keys().any(|s| s.starts_with("head.")) || asset.skeleton.as_ref().is_some_and(|sk| sk.find("head").is_some()) {
        let f = AnatomicalFrame::from_head(asset, posed_pos);
        let hs = if f.scale.head_h.is_finite() && f.scale.head_h > 1e-3 { f.scale.head_h / 0.225 } else { 1.0 };
        return (f.e_right, f.e_up, f.e_fwd, hs);
    }
    let (idx, mut t_sum, mut t_n, mut o_sum, mut o_n, mut skin_nrm, mut teeth_nrm, mut t_pts) =
        (&asset.geometry.indices, [0.0f32; 3], 0u32, [0.0f32; 3], 0u32, [0.0f32; 3], [0.0f32; 3], Vec::new());
    for sm in &asset.geometry.submeshes {
        let cls = classify_part(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        for &vi in &idx[sm.first_index as usize..(sm.first_index as usize + sm.index_count as usize).min(idx.len())] {
            let v = vi as usize; let Some(&p) = posed_pos.get(v) else { continue }; if !p.iter().all(|c| c.is_finite()) { continue; }
            match cls {
                SemanticClass::Teeth => { t_sum = math3::add(t_sum, p); t_n += 1; t_pts.push(p); if let Some(&n) = asset.geometry.normals.get(v).filter(|n| n.iter().all(|c| c.is_finite())) { teeth_nrm = math3::add(teeth_nrm, n); } }
                SemanticClass::OralCavity => { o_sum = math3::add(o_sum, p); o_n += 1; }
                SemanticClass::Tongue | SemanticClass::Gingiva if o_n == 0 => { o_sum = math3::add(o_sum, p); o_n += 1; }
                SemanticClass::Skin => if let Some(&n) = asset.geometry.normals.get(v).filter(|n| n.iter().all(|c| c.is_finite())) { skin_nrm = math3::add(skin_nrm, n); },
                _ => {}
            }
        }
    }
    let e_fwd = if math3::length(skin_nrm) > 1e-3 { math3::normalize(skin_nrm) }
        else if math3::length(teeth_nrm) > 1e-3 { math3::normalize(teeth_nrm) }
        else if t_n > 0 && o_n > 0 { let d = math3::sub(math3::scale(t_sum, 1.0 / t_n as f32), math3::scale(o_sum, 1.0 / o_n as f32)); if math3::length(d) > 1e-4 { math3::normalize(d) } else { [0.0, 0.0, 1.0] } }
        else { [0.0, 0.0, 1.0] };
    let (ref_lat, fb) = (if !t_pts.is_empty() { principal_axis_perp(&t_pts, e_fwd) } else { [1.0, 0.0, 0.0] }, if e_fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] });
    let e_lat = if math3::length(ref_lat) > 0.5 { ref_lat } else { math3::normalize(math3::cross(fb, e_fwd)) };
    (e_lat, math3::normalize(math3::cross(e_fwd, e_lat)), e_fwd, 1.0)
}

fn principal_axis_perp(pts: &[[f32; 3]], n: [f32; 3]) -> [f32; 3] {
    let u = math3::normalize(math3::cross(if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }, n));
    let (v, c) = (math3::normalize(math3::cross(n, u)), math3::scale(pts.iter().fold([0.0f32; 3], |a, &p| math3::add(a, p)), 1.0 / pts.len() as f32));
    let (mut cxx, mut cxy, mut cyy) = (0.0f32, 0.0f32, 0.0f32);
    for &p in pts { let d = math3::sub(p, c); let (x, y) = (math3::dot(d, u), math3::dot(d, v)); cxx += x * x; cxy += x * y; cyy += y * y; }
    let (sa, ca) = dmath::sin_cos(0.5 * dmath::atan2(2.0 * cxy, cxx - cyy));
    math3::normalize(math3::add(math3::scale(u, ca), math3::scale(v, sa)))
}

/// Audits `|albedo - albedo_no_alpha|` in the `6..20 px` forehead `skin_ids` band immediately
/// below `scalp_hair_ids` (lighting & Fitzpatrick I–VI skin-tone invariant).
#[allow(clippy::too_many_arguments)]
pub fn audit_hairline_alpha_veil(width: u32, height: u32, albedo_rgba: &[u8], albedo_no_alpha_rgba: &[u8], draw_ids: &[u32], depth: &[f32], cfg: &HairlineAlphaVeilConfig) -> HairlineAlphaVeilReport {
    let (n_px, (rx0, ry0, rx1, ry1)) = ((width as usize).saturating_mul(height as usize), clamp_roi(width, height, cfg.roi));
    if width == 0 || height == 0 || albedo_rgba.len() < n_px.saturating_mul(4) || albedo_no_alpha_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px { return HairlineAlphaVeilReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if !cfg.max_median_veil_delta.is_finite() || !cfg.max_p75_veil_delta.is_finite() { return HairlineAlphaVeilReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    if rx0 >= rx1 || ry0 >= ry1 { return HairlineAlphaVeilReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let ((wu, b_lo, b_hi), mut deltas, mut cols) = ((width as usize, cfg.band_min_px.max(1), cfg.band_max_px.max(cfg.band_min_px.max(1))), Vec::new(), 0u32);
    for px in rx0..rx1 {
        let (mut hair_run, mut trans_y) = (0u32, None::<u32>);
        for py in ry0..ry1.saturating_sub(b_lo) {
            let gi = py as usize * wu + px as usize;
            if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.scalp_hair_ids.contains(&draw_ids[gi]) {
                hair_run += 1;
                if hair_run >= 2 && (1..=b_lo).all(|dy| { let ngi = (py + dy) as usize * wu + px as usize; is_fg(depth[ngi]) && draw_ids[ngi] != 0 && cfg.skin_ids.contains(&draw_ids[ngi]) }) { trans_y = Some(py); break; }
            } else { hair_run = 0; }
        }
        let Some(yh) = trans_y else { continue };
        let mut added = false;
        for dy in 1..=b_hi {
            let py = yh + dy; if py >= ry1 { break; }
            let gi = py as usize * wu + px as usize; if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.skin_ids.contains(&draw_ids[gi]) { break; }
            if dy >= b_lo { let o = gi * 4; let d2: f32 = (0..3).map(|k| { let d = (f32::from(albedo_rgba[o + k]) - f32::from(albedo_no_alpha_rgba[o + k])) / 255.0; d * d }).sum(); deltas.push((d2 / 3.0).sqrt()); added = true; }
        }
        if added { cols += 1; }
    }
    if deltas.is_empty() || deltas.len() < cfg.min_band_px as usize { return HairlineAlphaVeilReport { hairline_columns: cols, band_px: deltas.len() as u64, failures: vec![format!("insufficient_forehead_band_px {} < {}", deltas.len(), cfg.min_band_px.max(1))], ..Default::default() }; }
    deltas.sort_by(f32::total_cmp);
    let (med, p75, p95, mut failures) = (pct(&deltas, 0.50), pct(&deltas, 0.75), pct(&deltas, 0.95), Vec::new());
    if med > cfg.max_median_veil_delta { failures.push(format!("median_veil_delta {med:.4} > {:.4}", cfg.max_median_veil_delta)); }
    if p75 > cfg.max_p75_veil_delta { failures.push(format!("p75_veil_delta {p75:.4} > {:.4}", cfg.max_p75_veil_delta)); }
    HairlineAlphaVeilReport { hairline_columns: cols, band_px: deltas.len() as u64, median_veil_delta: med, p75_veil_delta: p75, p95_veil_delta: p95, passed: failures.is_empty(), failures }
}

#[allow(clippy::too_many_arguments)]
fn analyze_catchlight_cluster(mask: &[bool], rw: usize, rh: usize, rx0: u32, ry0: u32, pcx: f32, pcy: f32, max_r: f32) -> (u32, f32, f32, Option<[u32; 2]>) {
    let comps = connected_components(mask, rw, rh); let Some(c) = comps.first() else { return (0, 0.0, 0.0, None); };
    let (mut x0, mut x1, mut y0, mut y1, mut sx, mut sy) = (rw, 0usize, rh, 0usize, 0.0f64, 0.0f64);
    for &i in c { let (lx, ly) = (i % rw, i / rw); x0 = x0.min(lx); x1 = x1.max(lx); y0 = y0.min(ly); y1 = y1.max(ly); sx += f64::from(rx0 + lx as u32) + 0.5; sy += f64::from(ry0 + ly as u32) + 0.5; }
    let (bw, bh, ccx, ccy) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32, (sx / c.len() as f64) as f32, (sy / c.len() as f64) as f32);
    let (dx, dy) = (ccx - pcx, ccy - pcy);
    (c.len() as u32, bw.max(bh) / bw.min(bh).max(1.0), (dx * dx + dy * dy).sqrt() / max_r.max(1.0), Some([ccx as u32, ccy as u32]))
}
fn mean_f32(v: &[f32]) -> f32 { if v.is_empty() { 0.0 } else { (v.iter().map(|&x| f64::from(x)).sum::<f64>() / v.len() as f64) as f32 } }
fn vec3_std(ns: &[[f32; 3]]) -> f32 {
    if ns.len() < 2 { return 0.0; }
    let (inv, m) = (1.0 / ns.len() as f64, ns.iter().fold([0.0f64; 3], |a, n| [a[0] + f64::from(n[0]), a[1] + f64::from(n[1]), a[2] + f64::from(n[2])]));
    let mean = [m[0] * inv, m[1] * inv, m[2] * inv]; (ns.iter().map(|n| (0..3).map(|k| { let d = f64::from(n[k]) - mean[k]; d * d }).sum::<f64>()).sum::<f64>() * inv).max(0.0).sqrt() as f32
}
fn find_inter_arch_split(row_has_t: &[bool], min_ty: usize, max_ty: usize) -> (usize, usize) {
    let (mut best_len, mut best_mid, mut cur) = (0usize, (min_ty + max_ty).div_ceil(2), None::<usize>);
    for (ly, &has) in row_has_t.iter().enumerate().take(max_ty + 1).skip(min_ty) { if !has { if cur.is_none() { cur = Some(ly); } } else if let Some(st) = cur.take() { if ly - st > best_len { best_len = ly - st; best_mid = st + (ly - st) / 2; } } } (best_mid, best_len)
}
fn find_gingiva_anchor(lx: usize, ly: usize, max_dy: usize, rw: usize, upper_top: &[Option<(usize, [f32; 3])>], lower_bot: &[Option<(usize, [f32; 3])>]) -> Option<[f32; 3]> {
    let mut best: Option<(usize, [f32; 3])> = None;
    for dx in [-1isize, 0, 1] {
        let nx = lx as isize + dx; if nx < 0 || nx >= rw as isize { continue; }
        if let Some((ty, wp)) = upper_top[nx as usize] { if ly < ty && (ty - ly) <= max_dy && best.is_none_or(|(b, _)| ty - ly < b) { best = Some((ty - ly, wp)); } }
        if let Some((by, wp)) = lower_bot[nx as usize] { if ly > by && (ly - by) <= max_dy && best.is_none_or(|(b, _)| ly - by < b) { best = Some((ly - by, wp)); } }
    }
    best.map(|(_, wp)| wp)
}
fn camera_scale_and_posterior(cx: u32, cy: u32, w: u32, h: u32, d_med: f32, inv_vp: &[[f32; 4]; 4]) -> Option<(f32, [f32; 3])> {
    let (p0, mut sum_m, mut cnt) = (unproject_reversed_z(cx, cy, w, h, d_med, inv_vp)?, 0.0f32, 0u32);
    for (qx, qy) in [((cx + 1).min(w - 1), cy), (cx, (cy + 1).min(h - 1))] { if let Some(q) = unproject_reversed_z(qx, qy, w, h, d_med, inv_vp) { let l = math3::length(math3::sub(q, p0)); if l > 1e-8 { sum_m += l; cnt += 1; } } }
    if cnt == 0 { return None; }
    let post = math3::normalize(math3::sub(unproject_reversed_z(cx, cy, w, h, (d_med * 0.95).max(1e-5), inv_vp)?, unproject_reversed_z(cx, cy, w, h, (d_med * 1.05).min(0.9999), inv_vp)?));
    (math3::length(post) > 0.5).then_some((1.0 / ((sum_m / cnt as f32) * 1000.0).max(1e-4), post))
}
fn connected_components(mask: &[bool], rw: usize, rh: usize) -> Vec<Vec<usize>> { connected_components_n(mask, rw, rh, false) }
fn connected_components_n(mask: &[bool], rw: usize, rh: usize, diag: bool) -> Vec<Vec<usize>> {
    let (mut vis, mut q, mut comps) = (vec![false; rw * rh], VecDeque::new(), Vec::new());
    for i in 0..rw * rh {
        if !mask[i] || vis[i] { continue; }
        vis[i] = true; q.push_back(i); let mut comp = Vec::new();
        while let Some(c) = q.pop_front() {
            comp.push(c); let (cx, cy) = ((c % rw) as isize, (c / rw) as isize);
            for dy in -1..=1 { for dx in -1..=1 { if (dx == 0 && dy == 0) || (!diag && dx != 0 && dy != 0) { continue; } let (nx, ny) = (cx + dx, cy + dy); if nx >= 0 && ny >= 0 && (nx as usize) < rw && (ny as usize) < rh { let ni = ny as usize * rw + nx as usize; if mask[ni] && !vis[ni] { vis[ni] = true; q.push_back(ni); } } } }
        }
        comps.push(comp);
    }
    comps.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0]))); comps
}
fn convex_hull_2d(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut s = pts.to_vec(); s.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1]))); s.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    if s.len() < 3 { return s; }
    let (cross, mut lo, mut hi) = (|o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]), Vec::new(), Vec::new());
    for &p in &s { while lo.len() >= 2 && cross(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0.0 { lo.pop(); } lo.push(p); }
    for &p in s.iter().rev() { while hi.len() >= 2 && cross(hi[hi.len() - 2], hi[hi.len() - 1], p) <= 0.0 { hi.pop(); } hi.push(p); }
    lo.pop(); hi.pop(); lo.extend(hi); lo
}
fn poly_area(pts: &[[f32; 2]]) -> f32 { (0.5 * (0..pts.len()).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % pts.len()]); f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]) }).sum::<f64>().abs()) as f32 }
fn poly_perim(pts: &[[f32; 2]]) -> f32 { (0..pts.len()).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % pts.len()]); let (dx, dy) = (f64::from(b[0] - a[0]), f64::from(b[1] - a[1])); (dx * dx + dy * dy).sqrt() }).sum::<f64>() as f32 }
fn morph_erode_local(rw: usize, rh: usize, src: &[bool], rad: usize) -> Vec<bool> {
    let inv: Vec<bool> = src.iter().map(|&b| !b).collect();
    let mut out: Vec<bool> = morph_dilate(rw, rh, &inv, rad).into_iter().map(|b| !b).collect();
    for y in 0..rh { for x in 0..rw { if x < rad || x + rad >= rw || y < rad || y + rad >= rh { out[y * rw + x] = false; } } }
    out
}
#[inline] fn is_fg(d: f32) -> bool { d.is_finite() && d > 1e-6 && d <= 1.0 }
#[inline] fn srgb_luma(rgba: &[u8], i: usize) -> f32 { let o = i * 4; (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])) / 255.0 }
#[inline] fn srgb_sat(rgba: &[u8], i: usize) -> f32 { let o = i * 4; let (r, g, b) = (f32::from(rgba[o]), f32::from(rgba[o + 1]), f32::from(rgba[o + 2])); let mx = r.max(g).max(b); if mx <= 1e-4 { 0.0 } else { (mx - r.min(g).min(b)) / mx } }
#[inline] fn pct(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q) as usize).min(sorted.len() - 1)] } }
#[inline] fn jstrs(v: &[String]) -> Json { Json::arr(v.iter().map(|s| Json::from(s.as_str()))) }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }
