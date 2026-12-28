//! Sight v7 S7-5 pure-CPU mouth, gingival, corneal catchlight & hairline alpha-veil sensors.
//!
//! 1. [`audit_aperture_circularity`]: Euclidean midpoint-contour `4π·Area/P² >= 0.65` & solidity `>= 0.80`.
//! 2. [`audit_commissure_white_spikes`]: bridged oral aperture (`M_ap`, close + row-wise fill) flagging
//!    outer-20% corner teeth spikes (`luma > 0.35`), pale skin webs in `erode(M_ap, 2)` (`luma > 0.25`),
//!    and central-60% bright non-tooth/non-oral intrusions (`commissure_spike_px == 0` hard veto).
//! 3. [`audit_gingival_chromaticity`]: arch-separated upper/lower gingival chromaticity via
//!    [`is_mouth_tongue_name`], `inv_view_proj` `px_per_mm`, strictly above upper / below lower teeth
//!    (never inter-arch!), `<= 5.0 mm` 3D & `<= 3.5 mm` posterior depth.
//! 4. [`audit_corneal_catchlight`]: pupil-anchored eye-color-invariant catchlight (caruncle-rejecting),
//!    preferring `specular` AOV directly (fallback `pbr_peak >= 0.45 && contrast >= 0.28`).
//! 5. [`audit_hairline_alpha_veil`]: `|albedo - albedo_no_alpha|` in `6..20 px` forehead band below hair.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::VecDeque;

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::loop_buckling::trace_grid_contours;
use crate::passes::surface_continuity::{clamp_roi, unproject_reversed_z};
use crate::passes::translucent_fringe::morph_dilate;

/// Dedicated predicate matching `__specula_mouth_tongue` / gingiva / tongue submeshes while
/// strictly excluding `__specula_oral` (dark cavity) and `__specula_teeth`.
pub fn is_mouth_tongue_name(part_name: &str, material_name: &str) -> bool {
    let (pn, mn) = (part_name.to_ascii_lowercase(), material_name.to_ascii_lowercase());
    let (pb, mb) = (pn.split(':').next().unwrap_or(""), mn.split('+').next().unwrap_or(""));
    if pn.contains("__specula_oral") || mn.contains("__specula_oral") || pb == "__specula_oral" || mb == "__specula_oral" { return false; }
    if pn.contains("__specula_teeth") || mn.contains("__specula_teeth") || pb == "__specula_teeth" || mb == "__specula_teeth" { return false; }
    let has_mt = ["__specula_mouth_tongue", "mouth_tongue", "gingiv", "gum", "tongue"].iter().any(|k| pn.contains(k) || mn.contains(k));
    has_mt && !((pn.contains("teeth") || mn.contains("teeth")) && !pn.contains("mouth_tongue") && !mn.contains("mouth_tongue"))
}

/// Configuration for [`audit_aperture_circularity`].
#[derive(Clone, Debug)]
pub struct ApertureCircularityConfig { pub cavity_draw_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub min_circularity: f32, pub min_solidity: f32, pub min_area_px: u32 }
impl Default for ApertureCircularityConfig { fn default() -> Self { Self { cavity_draw_ids: Vec::new(), roi: None, min_circularity: 0.65, min_solidity: 0.80, min_area_px: 16 } } }

/// Quantitative report for [`audit_aperture_circularity`].
#[derive(Clone, Debug, Default)]
pub struct ApertureCircularityReport { pub cavity_px: u64, pub component_count: u32, pub area_px: f32, pub perimeter_px: f32, pub convex_hull_area_px: f32, pub circularity: f32, pub solidity: f32, pub aspect_ratio: f32, pub passed: bool, pub failures: Vec<String> }
impl ApertureCircularityReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("cavity_px", Json::from(self.cavity_px)), ("component_count", Json::from(self.component_count)), ("area_px", Json::from(rn(self.area_px, 1e2))), ("perimeter_px", Json::from(rn(self.perimeter_px, 1e2))), ("convex_hull_area_px", Json::from(rn(self.convex_hull_area_px, 1e2))), ("circularity", Json::from(rn(self.circularity, 1e4))), ("solidity", Json::from(rn(self.solidity, 1e4))), ("aspect_ratio", Json::from(rn(self.aspect_ratio, 1e3))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_commissure_white_spikes`].
#[derive(Clone, Debug)]
pub struct CommissureSpikeConfig { pub oral_ids: Vec<u32>, pub teeth_ids: Vec<u32>, pub mouth_tongue_ids: Vec<u32>, pub skin_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub corner_fraction: f32, pub teeth_corner_luma: f32, pub skin_web_luma: f32, pub central_intrusion_luma: f32, pub max_commissure_spike_px: u32 }
impl Default for CommissureSpikeConfig { fn default() -> Self { Self { oral_ids: Vec::new(), teeth_ids: Vec::new(), mouth_tongue_ids: Vec::new(), skin_ids: Vec::new(), roi: None, corner_fraction: 0.20, teeth_corner_luma: 0.35, skin_web_luma: 0.25, central_intrusion_luma: 0.25, max_commissure_spike_px: 0 } } }

/// Quantitative report for [`audit_commissure_white_spikes`].
#[derive(Clone, Debug, Default)]
pub struct CommissureSpikeReport { pub aperture_px: u64, pub bridged_aperture_px: u64, pub commissure_spike_px: u32, pub commissure_teeth_spike_px: u32, pub commissure_skin_web_px: u32, pub central_intrusion_px: u32, pub hotspot_pixels: Vec<[u32; 2]>, pub passed: bool, pub failures: Vec<String> }
impl CommissureSpikeReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("aperture_px", Json::from(self.aperture_px)), ("bridged_aperture_px", Json::from(self.bridged_aperture_px)), ("commissure_spike_px", Json::from(self.commissure_spike_px)), ("commissure_teeth_spike_px", Json::from(self.commissure_teeth_spike_px)), ("commissure_skin_web_px", Json::from(self.commissure_skin_web_px)), ("central_intrusion_px", Json::from(self.central_intrusion_px)), ("hotspot_pixels", Json::arr(self.hotspot_pixels.iter().map(|p| Json::arr([Json::from(p[0]), Json::from(p[1])])))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_gingival_chromaticity`].
#[derive(Clone, Debug)]
pub struct GingivaChromaticityConfig { pub teeth_ids: Vec<u32>, pub mouth_tongue_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub max_vertical_mm: f32, pub max_3d_dist_mm: f32, pub max_posterior_mm: f32, pub min_gingiva_px: u32, pub min_r_minus_g: f32, pub min_r_minus_b: f32, pub min_mean_luma: f32 }
impl Default for GingivaChromaticityConfig { fn default() -> Self { Self { teeth_ids: Vec::new(), mouth_tongue_ids: Vec::new(), roi: None, max_vertical_mm: 4.5, max_3d_dist_mm: 5.0, max_posterior_mm: 3.5, min_gingiva_px: 12, min_r_minus_g: 0.08, min_r_minus_b: 0.04, min_mean_luma: 0.16 } } }

/// Quantitative report for [`audit_gingival_chromaticity`].
#[derive(Clone, Debug, Default)]
pub struct GingivaChromaticityReport { pub teeth_px: u64, pub upper_arch_px: u64, pub lower_arch_px: u64, pub px_per_mm: f32, pub gingiva_px: u32, pub rejected_inter_arch_px: u32, pub rejected_depth_px: u32, pub mean_rgb: [f32; 3], pub r_minus_g: f32, pub r_minus_b: f32, pub mean_luma: f32, pub passed: bool, pub failures: Vec<String> }
impl GingivaChromaticityReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("teeth_px", Json::from(self.teeth_px)), ("upper_arch_px", Json::from(self.upper_arch_px)), ("lower_arch_px", Json::from(self.lower_arch_px)), ("px_per_mm", Json::from(rn(self.px_per_mm, 1e3))), ("gingiva_px", Json::from(self.gingiva_px)), ("rejected_inter_arch_px", Json::from(self.rejected_inter_arch_px)), ("rejected_depth_px", Json::from(self.rejected_depth_px)), ("mean_rgb", Json::arr(self.mean_rgb.map(|v| Json::from(rn(v, 1e4))))), ("r_minus_g", Json::from(rn(self.r_minus_g, 1e4))), ("r_minus_b", Json::from(rn(self.r_minus_b, 1e4))), ("mean_luma", Json::from(rn(self.mean_luma, 1e4))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Configuration for [`audit_corneal_catchlight`].
#[derive(Clone, Debug)]
pub struct CornealCatchlightConfig { pub eye_ids: Vec<u32>, pub roi: Option<[u32; 4]>, pub pupil_albedo_max_luma: f32, pub iris_radius_mult: f32, pub sclera_luma_thresh: f32, pub sclera_sat_thresh: f32, pub min_specular_peak: f32, pub min_specular_contrast: f32, pub min_pbr_peak: f32, pub min_pbr_contrast: f32, pub min_pupil_px: u32 }
impl Default for CornealCatchlightConfig { fn default() -> Self { Self { eye_ids: Vec::new(), roi: None, pupil_albedo_max_luma: 0.12, iris_radius_mult: 2.4, sclera_luma_thresh: 0.72, sclera_sat_thresh: 0.16, min_specular_peak: 0.38, min_specular_contrast: 0.22, min_pbr_peak: 0.45, min_pbr_contrast: 0.28, min_pupil_px: 4 } } }

/// Quantitative report for [`audit_corneal_catchlight`].
#[derive(Clone, Debug, Default)]
pub struct CornealCatchlightReport { pub pupil_px: u32, pub pupil_center: [f32; 2], pub r_pupil_px: f32, pub iris_pupil_px: u32, pub used_specular_aov: bool, pub specular_peak: Option<f32>, pub specular_median: Option<f32>, pub pbr_peak: f32, pub iris_median: f32, pub pbr_contrast: f32, pub catchlight_pixel: Option<[u32; 2]>, pub passed: bool, pub failures: Vec<String> }
impl CornealCatchlightReport {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("pupil_px", Json::from(self.pupil_px)), ("pupil_center", Json::arr([Json::from(rn(self.pupil_center[0], 1e2)), Json::from(rn(self.pupil_center[1], 1e2))])), ("r_pupil_px", Json::from(rn(self.r_pupil_px, 1e2))), ("iris_pupil_px", Json::from(self.iris_pupil_px)), ("used_specular_aov", Json::from(self.used_specular_aov)), ("pbr_peak", Json::from(rn(self.pbr_peak, 1e4))), ("iris_median", Json::from(rn(self.iris_median, 1e4))), ("pbr_contrast", Json::from(rn(self.pbr_contrast, 1e4))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]);
        if let Some(v) = self.specular_peak { o.set("specular_peak", Json::from(rn(v, 1e4))); }
        if let Some(v) = self.specular_median { o.set("specular_median", Json::from(rn(v, 1e4))); }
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
impl HairlineAlphaVeilReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("hairline_columns", Json::from(self.hairline_columns)), ("band_px", Json::from(self.band_px)), ("median_veil_delta", Json::from(rn(self.median_veil_delta, 1e4))), ("p75_veil_delta", Json::from(rn(self.p75_veil_delta, 1e4))), ("p95_veil_delta", Json::from(rn(self.p95_veil_delta, 1e4))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))])
    }
}

/// Audits Viseme OO oral aperture circularity (`4πA/P²`) and convex-hull solidity (`A/HullA`).
pub fn audit_aperture_circularity(
    width: u32, height: u32, draw_ids: &[u32], depth: &[f32], cfg: &ApertureCircularityConfig,
) -> ApertureCircularityReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || draw_ids.len() < n_px || depth.len() < n_px { return ApertureCircularityReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return ApertureCircularityReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let ((rw, rh, wu), mut cavity_px) = (((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize), 0u64);
    let mut mask = vec![false; rw * rh];
    for ly in 0..rh { for lx in 0..rw {
        let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
        if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.cavity_draw_ids.contains(&draw_ids[gi]) { mask[ly * rw + lx] = true; cavity_px += 1; }
    } }
    if cavity_px < u64::from(cfg.min_area_px) { return ApertureCircularityReport { cavity_px, failures: vec![format!("insufficient_cavity_coverage: {cavity_px} < {}", cfg.min_area_px)], ..Default::default() }; }
    let comps = connected_components(&mask, rw, rh);
    let Some(primary) = comps.first() else { return ApertureCircularityReport { cavity_px, failures: vec!["no_cavity_component".into()], ..Default::default() }; };
    let (mut pmask, mut x0, mut x1, mut y0, mut y1) = (vec![false; rw * rh], rw, 0usize, rh, 0usize);
    for &idx in primary { pmask[idx] = true; let (lx, ly) = (idx % rw, idx / rw); x0 = x0.min(lx); x1 = x1.max(lx); y0 = y0.min(ly); y1 = y1.max(ly); }
    let aspect = (x1 - x0 + 1) as f32 / (y1 - y0 + 1).max(1) as f32;
    let loops: Vec<Vec<[f32; 2]>> = trace_grid_contours(rw, rh, &pmask).into_iter().map(|lp| lp.into_iter().map(|(x, y)| [x as f32, y as f32]).collect()).collect();
    let Some(outer) = loops.into_iter().max_by(|a, b| poly_area(a).total_cmp(&poly_area(b))) else {
        return ApertureCircularityReport { cavity_px, component_count: comps.len() as u32, failures: vec!["no_outer_contour".into()], ..Default::default() };
    };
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
pub fn audit_commissure_white_spikes(
    width: u32, height: u32, rgba: &[u8], draw_ids: &[u32], depth: &[f32], cfg: &CommissureSpikeConfig,
) -> CommissureSpikeReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px { return CommissureSpikeReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if ![cfg.corner_fraction, cfg.teeth_corner_luma, cfg.skin_web_luma, cfg.central_intrusion_luma].iter().all(|v| v.is_finite()) { return CommissureSpikeReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return CommissureSpikeReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let is_ap_id = |d: u32| d != 0 && (cfg.oral_ids.contains(&d) || cfg.teeth_ids.contains(&d) || cfg.mouth_tongue_ids.contains(&d));
    let (mut m_raw, mut ap_px, mut ax0, mut ax1, mut ay0, mut ay1) = (vec![false; rw * rh], 0u64, rw, 0usize, rh, 0usize);
    for ly in 0..rh { for lx in 0..rw {
        let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
        if is_fg(depth[gi]) && is_ap_id(draw_ids[gi]) { m_raw[ly * rw + lx] = true; ap_px += 1; ax0 = ax0.min(lx); ax1 = ax1.max(lx); ay0 = ay0.min(ly); ay1 = ay1.max(ly); }
    } }
    if ap_px == 0 { return CommissureSpikeReport { failures: vec!["insufficient_aperture_coverage: aperture_px == 0".into()], ..Default::default() }; }
    let r_close = ((ax1 - ax0 + 1).min(ay1 - ay0 + 1) / 6).clamp(2, 10);
    let mut m_ap = morph_erode_local(rw, rh, &morph_dilate(rw, rh, &m_raw, r_close), r_close);
    for (dst, &src) in m_ap.iter_mut().zip(&m_raw) { *dst |= src; }
    for ly in 0..rh {
        let row = ly * rw;
        if let (Some(l), Some(r)) = ((0..rw).find(|&lx| m_ap[row + lx]), (0..rw).rev().find(|&lx| m_ap[row + lx])) {
            for lx in l..=r { m_ap[row + lx] = true; }
        }
    }
    let m_eroded = morph_erode_local(rw, rh, &m_ap, 2);
    let (mut bx0, mut bx1, mut bridged_px) = (rw, 0usize, 0u64);
    for ly in 0..rh { for lx in 0..rw { if m_ap[ly * rw + lx] { bridged_px += 1; bx0 = bx0.min(lx); bx1 = bx1.max(lx); } } }
    let bw = (bx1 - bx0 + 1) as f32;
    let cf = cfg.corner_fraction.clamp(0.05, 0.45);
    let (left_cut, right_cut) = (bx0 + dmath::round(bw * cf) as usize, bx1.saturating_sub(dmath::round(bw * cf) as usize));
    let (mut teeth_sp, mut skin_sp, mut cent_sp, mut spots) = (0u32, 0u32, 0u32, Vec::new());
    for ly in 0..rh { for lx in 0..rw {
        let li = ly * rw + lx;
        if !m_ap[li] { continue; }
        let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
        let did = draw_ids[gi];
        if !is_fg(depth[gi]) || did == 0 { continue; }
        let luma = srgb_luma(rgba, gi);
        let hit = if lx < left_cut || lx > right_cut {
            if cfg.teeth_ids.contains(&did) && luma > cfg.teeth_corner_luma { teeth_sp += 1; true }
            else if m_eroded[li] && cfg.skin_ids.contains(&did) && luma > cfg.skin_web_luma { skin_sp += 1; true } else { false }
        } else if m_eroded[li] && !is_ap_id(did) && luma > cfg.central_intrusion_luma { cent_sp += 1; true } else { false };
        if hit && spots.len() < 8 { spots.push([rx0 + lx as u32, ry0 + ly as u32]); }
    } }
    let total = teeth_sp.saturating_add(skin_sp).saturating_add(cent_sp);
    let failures = if total > cfg.max_commissure_spike_px { vec![format!("commissure_spike_px {total} > {} (teeth={teeth_sp}, skin_web={skin_sp}, central={cent_sp})", cfg.max_commissure_spike_px)] } else { Vec::new() };
    CommissureSpikeReport { aperture_px: ap_px, bridged_aperture_px: bridged_px, commissure_spike_px: total, commissure_teeth_spike_px: teeth_sp, commissure_skin_web_px: skin_sp, central_intrusion_px: cent_sp, hotspot_pixels: spots, passed: failures.is_empty(), failures }
}

/// Arch-separated upper/lower gingival chromaticity audit excluding both rear & anterior dark tongue.
#[allow(clippy::too_many_arguments)]
pub fn audit_gingival_chromaticity(
    width: u32, height: u32, color_rgba: &[u8], draw_ids: &[u32], depth: &[f32],
    inv_vp: &[[f32; 4]; 4], cfg: &GingivaChromaticityConfig,
) -> GingivaChromaticityReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || color_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px { return GingivaChromaticityReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() }; }
    if ![cfg.max_vertical_mm, cfg.max_3d_dist_mm, cfg.max_posterior_mm, cfg.min_r_minus_g, cfg.min_r_minus_b, cfg.min_mean_luma].iter().all(|v| v.is_finite()) { return GingivaChromaticityReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() }; }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return GingivaChromaticityReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let (mut t_depths, mut row_has_t, mut t_sx, mut t_sy, mut min_ty, mut max_ty) = (Vec::new(), vec![false; rh], 0u64, 0u64, rh, 0usize);
    for (ly, row_flag) in row_has_t.iter_mut().enumerate() { for lx in 0..rw {
        let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
        if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.teeth_ids.contains(&draw_ids[gi]) {
            t_depths.push(depth[gi]); *row_flag = true; min_ty = min_ty.min(ly); max_ty = max_ty.max(ly);
            t_sx += (rx0 as usize + lx) as u64; t_sy += (ry0 as usize + ly) as u64;
        }
    } }
    let teeth_px = t_depths.len() as u64;
    if teeth_px == 0 { return GingivaChromaticityReport { failures: vec!["insufficient_teeth_coverage: teeth_px == 0".into()], ..Default::default() }; }
    t_depths.sort_by(f32::total_cmp);
    let Some((px_per_mm, post_dir)) = camera_scale_and_posterior((t_sx / teeth_px) as u32, (t_sy / teeth_px) as u32, width, height, t_depths[t_depths.len() / 2], inv_vp) else {
        return GingivaChromaticityReport { teeth_px, failures: vec!["invalid_inv_view_proj_at_teeth".into()], ..Default::default() };
    };
    let (mut y_mid, gap_len) = find_inter_arch_split(&row_has_t, min_ty, max_ty);
    if gap_len < 2 && (max_ty - min_ty + 1) as f32 / px_per_mm < 11.5 {
        let (mut mt_above, mut mt_below) = (0u64, 0u64);
        for ly in 0..rh { for lx in 0..rw {
            let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
            if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.mouth_tongue_ids.contains(&draw_ids[gi]) {
                if ly < min_ty { mt_above += 1; } else if ly > max_ty { mt_below += 1; }
            }
        } }
        y_mid = if mt_below > mt_above { rh } else { 0 };
    }
    let (mut upper_top, mut upper_bot, mut lower_top, mut lower_bot) = (vec![None::<(usize, [f32; 3])>; rw], vec![None::<usize>; rw], vec![None::<usize>; rw], vec![None::<(usize, [f32; 3])>; rw]);
    let (mut upper_px, mut lower_px) = (0u64, 0u64);
    for ly in 0..rh { for lx in 0..rw {
        let (px, py) = (rx0 + lx as u32, ry0 + ly as u32);
        let gi = py as usize * wu + px as usize;
        if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.teeth_ids.contains(&draw_ids[gi]) { continue; }
        let Some(wp) = unproject_reversed_z(px, py, width, height, depth[gi], inv_vp) else { continue };
        if ly < y_mid { upper_px += 1; if upper_top[lx].is_none() { upper_top[lx] = Some((ly, wp)); } upper_bot[lx] = Some(ly); }
        else { lower_px += 1; if lower_top[lx].is_none() { lower_top[lx] = Some(ly); } lower_bot[lx] = Some((ly, wp)); }
    } }
    let max_dy = (dmath::round(cfg.max_vertical_mm * px_per_mm) as usize).clamp(1, 64);
    let (mut g_px, mut rej_inter, mut rej_depth, mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32, 0.0f64, 0.0f64, 0.0f64);
    for ly in 0..rh { for lx in 0..rw {
        let (px, py) = (rx0 + lx as u32, ry0 + ly as u32);
        let gi = py as usize * wu + px as usize;
        if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.mouth_tongue_ids.contains(&draw_ids[gi]) { continue; }
        let (below_up, above_lo) = (upper_bot[lx].is_some_and(|ub| ly >= ub), lower_top[lx].is_some_and(|lt| ly <= lt));
        if (below_up && above_lo) || (below_up && lower_top[lx].is_none()) || (above_lo && upper_bot[lx].is_none()) { rej_inter += 1; continue; }
        let Some(t_wp) = find_gingiva_anchor(lx, ly, max_dy, rw, &upper_top, &lower_bot) else { rej_inter += 1; continue };
        let Some(g_wp) = unproject_reversed_z(px, py, width, height, depth[gi], inv_vp) else { continue };
        let delta = math3::sub(g_wp, t_wp);
        if math3::length(delta) * 1000.0 > cfg.max_3d_dist_mm || math3::dot(delta, post_dir) * 1000.0 > cfg.max_posterior_mm { rej_depth += 1; continue; }
        let o = gi * 4;
        sr += f64::from(color_rgba[o]) / 255.0; sg += f64::from(color_rgba[o + 1]) / 255.0; sb += f64::from(color_rgba[o + 2]) / 255.0; g_px += 1;
    } }
    let mut failures = Vec::new();
    if g_px == 0 || g_px < cfg.min_gingiva_px {
        failures.push(format!("insufficient_gingiva_px {g_px} < {}", cfg.min_gingiva_px.max(1)));
        return GingivaChromaticityReport { teeth_px, upper_arch_px: upper_px, lower_arch_px: lower_px, px_per_mm, gingiva_px: g_px, rejected_inter_arch_px: rej_inter, rejected_depth_px: rej_depth, passed: false, failures, ..Default::default() };
    }
    let inv = 1.0 / f64::from(g_px);
    let (mr, mg, mb) = ((sr * inv) as f32, (sg * inv) as f32, (sb * inv) as f32);
    let (rg, rb, luma) = (mr - mg, mr - mb, 0.2126 * mr + 0.7152 * mg + 0.0722 * mb);
    if rg < cfg.min_r_minus_g { failures.push(format!("gingiva R-G {rg:.4} < {:.4}", cfg.min_r_minus_g)); }
    if rb < cfg.min_r_minus_b { failures.push(format!("gingiva R-B {rb:.4} < {:.4}", cfg.min_r_minus_b)); }
    if luma < cfg.min_mean_luma { failures.push(format!("gingiva mean_luma {luma:.4} < {:.4}", cfg.min_mean_luma)); }
    GingivaChromaticityReport { teeth_px, upper_arch_px: upper_px, lower_arch_px: lower_px, px_per_mm, gingiva_px: g_px, rejected_inter_arch_px: rej_inter, rejected_depth_px: rej_depth, mean_rgb: [mr, mg, mb], r_minus_g: rg, r_minus_b: rb, mean_luma: luma, passed: failures.is_empty(), failures }
}

/// Eye-color-invariant pupil-anchored corneal catchlight audit (prefers `specular` AOV directly).
#[allow(clippy::too_many_arguments)]
pub fn audit_corneal_catchlight(
    width: u32, height: u32, pbr_rgba: &[u8], albedo_rgba: &[u8], specular_rgba: Option<&[u8]>,
    draw_ids: &[u32], depth: &[f32], cfg: &CornealCatchlightConfig,
) -> CornealCatchlightReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || pbr_rgba.len() < n_px.saturating_mul(4) || albedo_rgba.len() < n_px.saturating_mul(4) || specular_rgba.is_some_and(|b| b.len() < n_px.saturating_mul(4)) || draw_ids.len() < n_px || depth.len() < n_px {
        return CornealCatchlightReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    if cfg.iris_radius_mult <= 0.0 || ![cfg.pupil_albedo_max_luma, cfg.iris_radius_mult, cfg.sclera_luma_thresh, cfg.sclera_sat_thresh, cfg.min_specular_peak, cfg.min_specular_contrast, cfg.min_pbr_peak, cfg.min_pbr_contrast].iter().all(|v| v.is_finite()) {
        return CornealCatchlightReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() };
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return CornealCatchlightReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let (rw, rh, wu) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize, width as usize);
    let mut pupil_mask = vec![false; rw * rh];
    for ly in 0..rh { for lx in 0..rw {
        let gi = (ry0 as usize + ly) * wu + (rx0 as usize + lx);
        if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.eye_ids.contains(&draw_ids[gi]) && srgb_luma(albedo_rgba, gi) < cfg.pupil_albedo_max_luma { pupil_mask[ly * rw + lx] = true; }
    } }
    let comps = connected_components(&pupil_mask, rw, rh);
    let Some(primary) = comps.first().filter(|c| c.len() >= cfg.min_pupil_px as usize) else { return CornealCatchlightReport { failures: vec!["insufficient_pupil_px".into()], ..Default::default() }; };
    let (pupil_px, (sx, sy)) = (primary.len() as u32, primary.iter().fold((0.0f64, 0.0f64), |(ax, ay), &i| (ax + f64::from(rx0 + (i % rw) as u32) + 0.5, ay + f64::from(ry0 + (i / rw) as u32) + 0.5)));
    let (pcx, pcy, r_pupil) = ((sx / f64::from(pupil_px)) as f32, (sy / f64::from(pupil_px)) as f32, ((pupil_px as f32) / PI).sqrt().max(1.5));
    let (max_r2, spec_buf) = ((cfg.iris_radius_mult * r_pupil) * (cfg.iris_radius_mult * r_pupil), specular_rgba.filter(|b| b.len() >= n_px.saturating_mul(4)));
    let (mut pbr_vals, mut spec_vals, mut best_score, mut best_px) = (Vec::new(), Vec::new(), -1.0f32, None::<[u32; 2]>);
    for ly in 0..rh {
        let (py, dy) = (ry0 + ly as u32, (ry0 + ly as u32) as f32 + 0.5 - pcy);
        if dy * dy > max_r2 { continue; }
        for lx in 0..rw {
            let (px, dx) = (rx0 + lx as u32, (rx0 + lx as u32) as f32 + 0.5 - pcx);
            if dx * dx + dy * dy > max_r2 { continue; }
            let gi = py as usize * wu + px as usize;
            if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.eye_ids.contains(&draw_ids[gi]) { continue; }
            if srgb_luma(albedo_rgba, gi) > cfg.sclera_luma_thresh && srgb_sat(albedo_rgba, gi) < cfg.sclera_sat_thresh { continue; }
            let pl = srgb_luma(pbr_rgba, gi); pbr_vals.push(pl);
            let sc = if let Some(sb) = spec_buf { let sl = srgb_luma(sb, gi); spec_vals.push(sl); sl } else { pl };
            if sc > best_score { best_score = sc; best_px = Some([px, py]); }
        }
    }
    if pbr_vals.len() < 8 { return CornealCatchlightReport { pupil_px, pupil_center: [pcx, pcy], r_pupil_px: r_pupil, iris_pupil_px: pbr_vals.len() as u32, failures: vec!["insufficient_iris_pupil_px".into()], ..Default::default() }; }
    pbr_vals.sort_by(f32::total_cmp);
    let (pbr_peak, iris_median) = (pbr_vals[pbr_vals.len() - 1], pbr_vals[pbr_vals.len() / 2]);
    let (pbr_contrast, mut failures) = (pbr_peak - iris_median, Vec::new());
    let (used_spec, spec_peak, spec_med) = if !spec_vals.is_empty() {
        spec_vals.sort_by(f32::total_cmp);
        let (sp, sm) = (spec_vals[spec_vals.len() - 1], spec_vals[spec_vals.len() / 2]);
        if sp < cfg.min_specular_peak { failures.push(format!("specular_peak {sp:.4} < {:.4}", cfg.min_specular_peak)); }
        if (sp - sm) < cfg.min_specular_contrast { failures.push(format!("specular_contrast {:.4} < {:.4}", sp - sm, cfg.min_specular_contrast)); }
        (true, Some(sp), Some(sm))
    } else {
        if pbr_peak < cfg.min_pbr_peak { failures.push(format!("pbr_peak {pbr_peak:.4} < {:.4}", cfg.min_pbr_peak)); }
        if pbr_contrast < cfg.min_pbr_contrast { failures.push(format!("pbr_contrast {pbr_contrast:.4} < {:.4}", cfg.min_pbr_contrast)); }
        (false, None, None)
    };
    CornealCatchlightReport { pupil_px, pupil_center: [pcx, pcy], r_pupil_px: r_pupil, iris_pupil_px: pbr_vals.len() as u32, used_specular_aov: used_spec, specular_peak: spec_peak, specular_median: spec_med, pbr_peak, iris_median, pbr_contrast, catchlight_pixel: best_px, passed: failures.is_empty(), failures }
}

/// Audits `|albedo - albedo_no_alpha|` in the `6..20 px` forehead `skin_ids` band immediately
/// below `scalp_hair_ids` (lighting & Fitzpatrick I–VI skin-tone invariant).
#[allow(clippy::too_many_arguments)]
pub fn audit_hairline_alpha_veil(
    width: u32, height: u32, albedo_rgba: &[u8], albedo_no_alpha_rgba: &[u8],
    draw_ids: &[u32], depth: &[f32], cfg: &HairlineAlphaVeilConfig,
) -> HairlineAlphaVeilReport {
    let n_px = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || albedo_rgba.len() < n_px.saturating_mul(4) || albedo_no_alpha_rgba.len() < n_px.saturating_mul(4) || draw_ids.len() < n_px || depth.len() < n_px {
        return HairlineAlphaVeilReport { failures: vec!["invalid_buffer_dimensions".into()], ..Default::default() };
    }
    if !cfg.max_median_veil_delta.is_finite() || !cfg.max_p75_veil_delta.is_finite() {
        return HairlineAlphaVeilReport { failures: vec!["non_finite_config_threshold".into()], ..Default::default() };
    }
    let (rx0, ry0, rx1, ry1) = clamp_roi(width, height, cfg.roi);
    if rx0 >= rx1 || ry0 >= ry1 { return HairlineAlphaVeilReport { failures: vec!["empty_roi".into()], ..Default::default() }; }
    let ((wu, b_lo, b_hi), mut deltas, mut cols) = ((width as usize, cfg.band_min_px.max(1), cfg.band_max_px.max(cfg.band_min_px.max(1))), Vec::new(), 0u32);
    for px in rx0..rx1 {
        let (mut hair_run, mut trans_y) = (0u32, None::<u32>);
        for py in ry0..ry1.saturating_sub(b_lo) {
            let gi = py as usize * wu + px as usize;
            if is_fg(depth[gi]) && draw_ids[gi] != 0 && cfg.scalp_hair_ids.contains(&draw_ids[gi]) {
                hair_run += 1;
                if hair_run >= 2 && (1..=b_lo).all(|dy| {
                    let ngi = (py + dy) as usize * wu + px as usize;
                    is_fg(depth[ngi]) && draw_ids[ngi] != 0 && cfg.skin_ids.contains(&draw_ids[ngi])
                }) { trans_y = Some(py); break; }
            } else { hair_run = 0; }
        }
        let Some(yh) = trans_y else { continue };
        let mut added = false;
        for dy in 1..=b_hi {
            let py = yh + dy; if py >= ry1 { break; }
            let gi = py as usize * wu + px as usize;
            if !is_fg(depth[gi]) || draw_ids[gi] == 0 || !cfg.skin_ids.contains(&draw_ids[gi]) { break; }
            if dy >= b_lo {
                let o = gi * 4;
                let d2: f32 = (0..3).map(|k| { let d = (f32::from(albedo_rgba[o + k]) - f32::from(albedo_no_alpha_rgba[o + k])) / 255.0; d * d }).sum();
                deltas.push((d2 / 3.0).sqrt()); added = true;
            }
        }
        if added { cols += 1; }
    }
    if deltas.is_empty() || deltas.len() < cfg.min_band_px as usize {
        return HairlineAlphaVeilReport { hairline_columns: cols, band_px: deltas.len() as u64, failures: vec![format!("insufficient_forehead_band_px {} < {}", deltas.len(), cfg.min_band_px.max(1))], ..Default::default() };
    }
    deltas.sort_by(f32::total_cmp);
    let (med, p75, p95, mut failures) = (pct(&deltas, 0.50), pct(&deltas, 0.75), pct(&deltas, 0.95), Vec::new());
    if med > cfg.max_median_veil_delta { failures.push(format!("median_veil_delta {med:.4} > {:.4}", cfg.max_median_veil_delta)); }
    if p75 > cfg.max_p75_veil_delta { failures.push(format!("p75_veil_delta {p75:.4} > {:.4}", cfg.max_p75_veil_delta)); }
    HairlineAlphaVeilReport { hairline_columns: cols, band_px: deltas.len() as u64, median_veil_delta: med, p75_veil_delta: p75, p95_veil_delta: p95, passed: failures.is_empty(), failures }
}

fn find_inter_arch_split(row_has_t: &[bool], min_ty: usize, max_ty: usize) -> (usize, usize) {
    let (mut best_len, mut best_mid, mut cur) = (0usize, (min_ty + max_ty).div_ceil(2), None::<usize>);
    for (ly, &has) in row_has_t.iter().enumerate().take(max_ty + 1).skip(min_ty) {
        if !has { if cur.is_none() { cur = Some(ly); } }
        else if let Some(st) = cur.take() { if ly - st > best_len { best_len = ly - st; best_mid = st + (ly - st) / 2; } }
    }
    (best_mid, best_len)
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
    let p0 = unproject_reversed_z(cx, cy, w, h, d_med, inv_vp)?;
    let (mut sum_m, mut cnt) = (0.0f32, 0u32);
    for (qx, qy) in [((cx + 1).min(w - 1), cy), (cx, (cy + 1).min(h - 1))] {
        if let Some(q) = unproject_reversed_z(qx, qy, w, h, d_med, inv_vp) { let l = math3::length(math3::sub(q, p0)); if l > 1e-8 { sum_m += l; cnt += 1; } }
    }
    if cnt == 0 { return None; }
    let p_near = unproject_reversed_z(cx, cy, w, h, (d_med * 1.05).min(0.9999), inv_vp)?;
    let p_far = unproject_reversed_z(cx, cy, w, h, (d_med * 0.95).max(1e-5), inv_vp)?;
    let post = math3::normalize(math3::sub(p_far, p_near));
    (math3::length(post) > 0.5).then_some((1.0 / ((sum_m / cnt as f32) * 1000.0).max(1e-4), post))
}
fn connected_components(mask: &[bool], rw: usize, rh: usize) -> Vec<Vec<usize>> {
    let (mut vis, mut q, mut comps) = (vec![false; rw * rh], VecDeque::new(), Vec::new());
    for i in 0..rw * rh {
        if !mask[i] || vis[i] { continue; }
        vis[i] = true; q.push_back(i); let mut comp = Vec::new();
        while let Some(c) = q.pop_front() {
            comp.push(c); let (cx, cy) = (c % rw, c / rw);
            for (nx, ny) in [(cx.wrapping_sub(1), cy), (cx + 1, cy), (cx, cy.wrapping_sub(1)), (cx, cy + 1)] {
                if nx < rw && ny < rh { let ni = ny * rw + nx; if mask[ni] && !vis[ni] { vis[ni] = true; q.push_back(ni); } }
            }
        }
        comps.push(comp);
    }
    comps.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0]))); comps
}
fn convex_hull_2d(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut s = pts.to_vec();
    s.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    s.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    if s.len() < 3 { return s; }
    let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let (mut lo, mut hi) = (Vec::new(), Vec::new());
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
