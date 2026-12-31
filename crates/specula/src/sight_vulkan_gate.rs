//! Worker-offloaded live-Vulkan veto gate evaluators for `sight_stream action="auto_audit"` (`S5-4`/`S5-6`).
//!
//! Operates strictly on locked [`StreamSnapshot`] CPU buffers (RGBA8 AOVs, DrawIDs, reversed-Z
//! depth, and world-scope-filtered [`DrawProvenance`]s). Zero GPU calls, zero disk I/O, zero
//! `png::encode`, zero `thread::spawn`, zero `unsafe`, zero prints.

use std::collections::VecDeque;

use specula_core::math::Mat4;
use specula_core::Json;
use specula_sight::passes::boundary_contrast::{audit_pre_seam_boundary, audit_shingle_periodicity, audit_skin_roughness_realism, BoundaryContrastConfig};
use specula_sight::passes::semantic_optical::{apply_pass2_fringe_exclusion, classify_part};
use specula_sight::passes::surface_continuity::{audit_surface_continuity, RidgeHotspot, SurfaceContinuityConfig, SurfaceContinuityReport};

use crate::sight_probe::{resolve_provenance_handle, unproject_reversed_z, DrawProvenance};
use crate::sight_stream::StreamSnapshot;

/// Maximum number of `EngineMeasured` auto-pins emitted per `auto_audit` call.
pub const MAX_AUTO_PINS: usize = 8;
const MIN_EVAL_PX: u64 = 64;
const MIN_CHEEK_EVAL_PX: u64 = 150;
const ORGANIC_P99_LIMIT: f32 = 2.6;

/// Request parameters for [`run_stream_auto_audit`].
#[derive(Clone, Debug, Default)]
pub struct AutoAuditRequest { pub preset: String, pub roi: Option<[u32; 4]>, pub forbidden_angle_band_deg: Option<[f32; 2]>, pub auto_pin: bool, pub exempt_mask: Option<Vec<bool>>, pub require_coherent_cluster: bool }

/// Engine-measured spatial defect pin candidate produced by [`run_stream_auto_audit`].
#[derive(Clone, Debug, PartialEq)]
pub struct CandidatePin { pub pixel_uv: [f32; 2], pub world_pos: [f32; 3], pub provenance_handle: String, pub defect_class: String, pub note: String }

/// Bounded worker result returned to the engine thread for `sight_stream action="auto_audit"`.
#[derive(Clone, Debug)]
pub struct AutoAuditResult { pub preset: String, pub passed: bool, pub missing_channel: Option<String>, pub metrics: Json, pub failures: Vec<String>, pub candidate_pins: Vec<CandidatePin> }

/// Runs the requested live-Vulkan gate preset against a locked [`StreamSnapshot`].
pub fn run_stream_auto_audit(snap: &StreamSnapshot, req: &AutoAuditRequest) -> AutoAuditResult {
    let inv_vp = snap.camera.view_proj(snap.width, snap.height).inverse().unwrap_or(Mat4::IDENTITY);
    let inv_cols = inv_vp.cols;
    match req.preset.as_str() {
        "general" => run_surface_preset(snap, req, &inv_cols, None, None, "surface_ridge"),
        "back_trap" => {
            let skin = collect_ids(&snap.draw_provenances, is_skin);
            let band = req.forbidden_angle_band_deg.map(|[c, hw]| (c, hw)).or(Some((0.0, 18.0)));
            let roi = req.roi.or_else(|| Some([snap.width / 8, snap.height / 4, snap.width * 3 / 4, snap.height * 5 / 8]));
            run_organic_surface_preset(snap, req, roi, &inv_cols, band, Some(skin), None, "back_trap_ridge")
        }
        "eye_macro" => {
            let skin = collect_ids(&snap.draw_provenances, is_skin);
            let band = req.forbidden_angle_band_deg.map(|[c, hw]| (c, hw)).or(Some((0.0, 18.0)));
            // Mask 4 px around Pass-2 brow/hair/beard cards + 3 px tarsal roll-in rim around
            // eye/lash draws (matching `viseme_oo` / `d3_eye_zebra`), keeping eyelids & orbit unmasked.
            let fringe = mask_hair_fringe_ids(snap);
            run_organic_surface_preset(snap, req, req.roi, &inv_cols, band, Some(skin), fringe.as_deref(), "eyelid_horizontal_ridge")
        }
        "viseme_oo" => run_viseme_oo(snap, req, &inv_vp, &inv_cols),
        "chin_beard" => run_chin_beard(snap, req, &inv_vp),
        "hairline" => run_hairline(snap, req, &inv_cols),
        "crown_shingle" => run_crown_shingle(snap, req, &inv_vp),
        "wrist_grip" => run_wrist_grip(snap, req, &inv_vp, &inv_cols),
        other => crate::sight_vulkan_gate_v6::run_v6_auto_audit(snap, req, &inv_vp, &inv_cols)
            .or_else(|| crate::sight_vulkan_gate_v7::run_v7_auto_audit(snap, req, &inv_vp, &inv_cols))
            .unwrap_or_else(|| finish(other, Json::Null, vec![format!("unknown preset '{other}'")], Vec::new())),
    }
}

pub(crate) fn missing(preset: &str, ch: &str) -> AutoAuditResult {
    AutoAuditResult { preset: preset.to_owned(), passed: false, missing_channel: Some(ch.to_owned()), metrics: Json::Null, failures: vec![format!("missing_channel:{ch}")], candidate_pins: Vec::new() }
}

pub(crate) fn finish(preset: &str, metrics: Json, failures: Vec<String>, candidate_pins: Vec<CandidatePin>) -> AutoAuditResult {
    AutoAuditResult { preset: preset.to_owned(), passed: failures.is_empty(), missing_channel: None, metrics, failures, candidate_pins }
}

fn run_surface_preset(
    snap: &StreamSnapshot, req: &AutoAuditRequest, inv_cols: &[[f32; 4]; 4],
    band: Option<(f32, f32)>, allowed_ids: Option<Vec<u32>>, defect_class: &str,
) -> AutoAuditResult {
    let Some(gn) = snap.aovs.get("geo_normals").filter(|b| !b.is_empty()) else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let cfg = SurfaceContinuityConfig {
        roi: req.roi, forbidden_angle_band_deg: band.or_else(|| req.forbidden_angle_band_deg.map(|[c, hw]| (c, hw))),
        allowed_draw_ids: allowed_ids, ..Default::default()
    };
    let rep = audit_surface_continuity(snap.width, snap.height, gn, &snap.depth, (!snap.draw_ids.is_empty()).then_some(snap.draw_ids.as_slice()), inv_cols, &cfg);
    let mut failures = rep.failures.clone();
    if rep.evaluated_px < MIN_EVAL_PX { failures.push(format!("insufficient_subject_coverage: evaluated_px={} < {MIN_EVAL_PX}", rep.evaluated_px)); }
    let pins = if failures.is_empty() { Vec::new() } else { hotspots_to_pins(snap, &rep.hotspots, defect_class) };
    finish(&req.preset, rep.to_json(), failures, pins)
}

#[allow(clippy::too_many_arguments)]
fn run_organic_surface_preset(
    snap: &StreamSnapshot, req: &AutoAuditRequest, roi: Option<[u32; 4]>, inv_cols: &[[f32; 4]; 4],
    band: Option<(f32, f32)>, allowed_ids: Option<Vec<u32>>, ids_override: Option<&[u32]>, defect_class: &str,
) -> AutoAuditResult {
    let Some(gn) = snap.aovs.get("geo_normals").filter(|b| !b.is_empty()) else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let eff_band = band.or_else(|| req.forbidden_angle_band_deg.map(|[c, hw]| (c, hw)));
    let cfg = SurfaceContinuityConfig { roi, forbidden_angle_band_deg: eff_band, allowed_draw_ids: allowed_ids, ..Default::default() };
    let masked_ids: Option<Vec<u32>> = req.exempt_mask.as_deref().map(|ex| {
        let base = ids_override.unwrap_or(&snap.draw_ids);
        base.iter().enumerate().map(|(i, &d)| if ex.get(i).copied().unwrap_or(false) { 0 } else { d }).collect()
    });
    let ids_in = masked_ids.as_deref().or(ids_override).unwrap_or(&snap.draw_ids);
    let rep = audit_surface_continuity(snap.width, snap.height, gn, &snap.depth, Some(ids_in), inv_cols, &cfg);
    let mut failures = rep.failures.clone();
    if rep.evaluated_px < MIN_EVAL_PX { failures.push(format!("insufficient_subject_coverage: evaluated_px={} < {MIN_EVAL_PX}", rep.evaluated_px)); }
    if rep.p99_ridge_jump > ORGANIC_P99_LIMIT { failures.push(format!("p99_ridge_jump {:.2} exceeds organic limit {:.2}", rep.p99_ridge_jump, ORGANIC_P99_LIMIT)); }
    let pins = if failures.is_empty() { Vec::new() } else { hotspots_to_pins(snap, &rep.hotspots, defect_class) };
    finish(&req.preset, rep.to_json(), failures, pins)
}

fn cheek_fails(rep: &SurfaceContinuityReport) -> bool {
    !rep.passed || !rep.failures.is_empty() || rep.p99_ridge_jump > ORGANIC_P99_LIMIT
}

fn run_viseme_oo(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let Some(gn) = snap.aovs.get("geo_normals").filter(|b| !b.is_empty()) else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let ((w, h), (x0, y0, x1, y1)) = ((snap.width, snap.height), clamp_roi(snap.width, snap.height, req.roi));
    let (teeth_ids, oral_ids, skin_ids) = (collect_ids(&snap.draw_provenances, is_teeth), collect_ids(&snap.draw_provenances, is_oral), collect_ids(&snap.draw_provenances, is_skin));
    let (mut teeth_px, mut tsx, mut tsy, mut oral_px) = (0u64, 0u64, 0u64, 0u64);
    let mut teeth_coords: Vec<(u32, u32)> = Vec::new();
    let (mut ox0, mut oy0, mut ox1, mut oy1) = (w, h, 0u32, 0u32);
    for py in y0..y1 {
        for px in x0..x1 {
            let did = snap.draw_ids.get((py * w + px) as usize).copied().unwrap_or(0);
            if did == 0 { continue; }
            if teeth_ids.contains(&did) {
                teeth_px += 1; tsx += u64::from(px); tsy += u64::from(py);
                teeth_coords.push((px, py));
            }
            if oral_ids.contains(&did) { oral_px += 1; ox0 = ox0.min(px); oy0 = oy0.min(py); ox1 = ox1.max(px + 1); oy1 = oy1.max(py + 1); }
        }
    }
    let aspect = if oral_px > 0 && oy1 > oy0 { (ox1 - ox0) as f32 / (oy1 - oy0) as f32 } else { 1.0 };
    let mut cheek_rois: Vec<Option<[u32; 4]>> = Vec::new();
    if let Some(r) = req.roi {
        cheek_rois.push(Some(r));
    } else if oral_px > 0 && ox1 > ox0 && oy1 > oy0 {
        let (ow, oh) = ((ox1 - ox0).max(16), (oy1 - oy0).max(16));
        // Anchor lateral cheek bands to the outer thirds of the stable head/face skin bbox
        // (excluding the central nasal-ala column `[cx - ow*0.65, cx + ow*0.65]` and bounded
        // strictly above `mouth_top - 4 px`) so 2 px mouth-width jitter cannot walk onto the ala.
        let head_win = Some([x0, y0, x1 - x0, oy1.saturating_add(oh).min(y1).saturating_sub(y0).max(1)]);
        let [fx0, fy0, fw, _] = ids_bbox(w, h, &snap.draw_ids, &skin_ids, head_win)
            .or_else(|| ids_bbox(w, h, &snap.draw_ids, &skin_ids, None))
            .unwrap_or([x0, y0, x1 - x0, y1 - y0]);
        let (fx1, third, cx, ala_hw) = (fx0.saturating_add(fw).min(w), fw / 3, 0.5 * (ox0 + ox1) as f32, ow as f32 * 0.65);
        let (ala_l, ala_r) = ((cx - ala_hw).floor().max(0.0) as u32, (cx + ala_hw).ceil().max(0.0) as u32);
        let cy1 = oy0.saturating_sub(4).min(h);
        let eye_ids = collect_ids(&snap.draw_provenances, is_eye_or_lash);
        let orbit_floor = ids_bbox(w, h, &snap.draw_ids, &eye_ids, head_win)
            .map(|[_, ey, _, eh]| ey.saturating_add(eh).saturating_add(4))
            .filter(|&ef| ef + 12 <= cy1)
            .unwrap_or(fy0);
        let cy0 = cy1.saturating_sub(((fw * 22) / 100).max(44)).max(orbit_floor);
        let ch = cy1.saturating_sub(cy0);
        let lx1 = fx0.saturating_add(third).min(ala_l).min(w);
        if lx1.saturating_sub(fx0) >= 4 && ch >= 4 { cheek_rois.push(Some([fx0, cy0, lx1 - fx0, ch])); }
        let rx0 = fx1.saturating_sub(third).max(ala_r).min(w);
        if fx1.saturating_sub(rx0) >= 4 && ch >= 4 { cheek_rois.push(Some([rx0, cy0, fx1 - rx0, ch])); }
    }
    if cheek_rois.is_empty() { cheek_rois.push(None); }
    let bands = match req.forbidden_angle_band_deg { Some([c, hw]) => vec![(c, hw)], None => vec![(35.0, 25.0), (-35.0, 25.0)] };
    // Erode skin mask by 4 px from non-skin draws so alpha-blended translucent hair-card fringes
    // (beard/mustache tips that blend onto `geo_normals` without overwriting opaque `draw_ids`)
    // never contaminate bare-cheek surface continuity.
    let mut clean_ids = snap.draw_ids.as_ref().clone();
    if !skin_ids.is_empty() && clean_ids.len() >= (w as usize).saturating_mul(h as usize) {
        let is_skin_px: Vec<bool> = clean_ids.iter().map(|&d| d != 0 && skin_ids.contains(&d)).collect();
        for (i, &keep) in morph_disk(&is_skin_px, w as usize, h as usize, 4, false).iter().enumerate() { if !keep { clean_ids[i] = 0; } }
    }
    let mut worst_cheek = None::<SurfaceContinuityReport>;
    for roi in cheek_rois {
        for &(center, hw) in &bands {
            let rep = audit_surface_continuity(w, h, gn, &snap.depth, Some(&clean_ids), inv_cols, &SurfaceContinuityConfig {
                roi, forbidden_angle_band_deg: Some((center, hw)), allowed_draw_ids: Some(skin_ids.clone()), ..Default::default()
            });
            let worse = worst_cheek.as_ref().is_none_or(|cur| {
                let (rf, cf) = (cheek_fails(&rep), cheek_fails(cur));
                if rf != cf { return rf; }
                let (rok, cok) = (rep.evaluated_px >= MIN_CHEEK_EVAL_PX, cur.evaluated_px >= MIN_CHEEK_EVAL_PX);
                if rok != cok { return rok; }
                let (rs, cs) = (rep.p99_ridge_jump.max(rep.max_ridge_jump * 0.5), cur.p99_ridge_jump.max(cur.max_ridge_jump * 0.5));
                rs > cs || (rs == cs && rep.forbidden_band_energy_ratio.max(rep.linear_band_score) > cur.forbidden_band_energy_ratio.max(cur.linear_band_score))
            });
            if worse { worst_cheek = Some(rep); }
        }
    }
    let cheek = worst_cheek.expect("non-empty cheek_rois");
    let (mut failures, mut pins) = (Vec::new(), Vec::new());
    if !oral_ids.is_empty() && teeth_ids.is_empty() { failures.push("missing_provenance:teeth".into()); }
    if oral_px == 0 { failures.push("insufficient_subject_coverage: oral_px == 0".into()); }
    if let (Some(mx_u), Some(my_u)) = (tsx.checked_div(teeth_px), tsy.checked_div(teeth_px)) {
        let (mx, my) = (mx_u as i64, my_u as i64);
        let (tpx, tpy) = teeth_coords.iter().copied().min_by_key(|&(px, py)| {
            let (dx, dy) = (i64::from(px) - mx, i64::from(py) - my);
            dx * dx + dy * dy
        }).unwrap_or((mx as u32, my as u32));
        failures.push(format!("live_viseme_oo_teeth_px={teeth_px} > 0"));
        pins.push(make_pin_at(snap, tpx, tpy, inv_vp, "viseme_oo_teeth_visible", format!("teeth visible in VISEME OO ({teeth_px} px at [{tpx},{tpy}])")));
    }
    if oral_px > 0 && !(0.68..=1.38).contains(&aspect) {
        failures.push(format!("mouth aperture_aspect={aspect:.3} outside [0.68, 1.38]"));
        pins.push(make_pin_at(snap, (ox0 + ox1) / 2, (oy0 + oy1) / 2, inv_vp, "viseme_oo_aperture", format!("mouth aperture aspect {aspect:.2} out of roundness range")));
    }
    if cheek.evaluated_px < MIN_CHEEK_EVAL_PX { failures.push(format!("insufficient_subject_coverage: cheek evaluated_px={} < {MIN_CHEEK_EVAL_PX}", cheek.evaluated_px)); }
    if cheek_fails(&cheek) {
        failures.push(format!("viseme_oo cheek trench max={:.2} p99={:.2} band={:.2} forbidden={:.2}", cheek.max_ridge_jump, cheek.p99_ridge_jump, cheek.linear_band_score, cheek.forbidden_band_energy_ratio));
        failures.extend(cheek.failures.iter().map(|f| format!("viseme_oo cheek: {f}")));
        pins.extend(hotspots_to_pins(snap, &cheek.hotspots, "viseme_oo_cheek_trench"));
    }
    let beard_ids = collect_ids(&snap.draw_provenances, is_beard);
    let mut metrics = Json::obj([("live_viseme_oo_teeth_px", Json::from(teeth_px)), ("oral_aperture_px", Json::from(oral_px)), ("aperture_aspect", Json::from(r3(aspect))), ("cheek_continuity", cheek.to_json())]);
    crate::sight_vulkan_gate_v6::enrich_viseme_oo(snap, req, gn, &skin_ids, &oral_ids, &beard_ids, inv_cols, &mut metrics, &mut failures, &mut pins);
    pins.truncate(MAX_AUTO_PINS);
    finish(&req.preset, metrics, failures, pins)
}

fn run_chin_beard(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let (w, (x0, y0, x1, y1)) = (snap.width, clamp_roi(snap.width, snap.height, req.roi));
    let ((rw, rh), empty_m) = (((x1 - x0) as usize, (y1 - y0) as usize), Json::obj([("beard_px", Json::from(0)), ("enclosed_skin_px", Json::from(0)), ("raw_enclosed_px", Json::from(0)), ("island_count", Json::from(0))]));
    let n = rw * rh;
    if n == 0 { return finish(&req.preset, empty_m, vec!["insufficient_subject_coverage: beard_px == 0".into()], Vec::new()); }
    let (beard_ids, skin_ids, oral_ids) = (collect_ids(&snap.draw_provenances, is_beard), collect_ids(&snap.draw_provenances, is_skin), collect_ids(&snap.draw_provenances, is_oral));
    let (mut beard, mut is_oral_px, mut beard_px, mut oral_max_y) = (vec![false; n], vec![false; n], 0u64, None::<u32>);
    for ly in 0..rh {
        let py = y0 + ly as u32;
        for lx in 0..rw {
            let did = snap.draw_ids.get((py * w + (x0 + lx as u32)) as usize).copied().unwrap_or(0);
            if did == 0 { continue; }
            let i = ly * rw + lx;
            if oral_ids.contains(&did) { is_oral_px[i] = true; oral_max_y = Some(oral_max_y.map_or(py, |m| m.max(py))); continue; }
            if beard_ids.contains(&did) { beard[i] = true; beard_px += 1; }
        }
    }
    if beard_px == 0 { return finish(&req.preset, empty_m, vec!["insufficient_subject_coverage: beard_px == 0".into()], Vec::new()); }
    let y_cut = oral_max_y.map_or(y0, |m| (m + 2).min(y1));
    let mut closed = morph_disk(&morph_disk(&beard, rw, rh, 2, true), rw, rh, 2, false);
    for (i, &oral) in is_oral_px.iter().enumerate() { if oral { closed[i] = false; } }
    let (mut exterior, mut q) = (vec![false; n], VecDeque::new());
    for ly in 0..rh {
        for lx in 0..rw {
            let i = ly * rw + lx;
            if closed[i] { continue; }
            let did = snap.draw_ids.get(((y0 + ly as u32) * w + (x0 + lx as u32)) as usize).copied().unwrap_or(0);
            if lx == 0 || ly == 0 || lx + 1 == rw || ly + 1 == rh || did == 0 || is_oral_px[i] { exterior[i] = true; q.push_back((lx, ly)); }
        }
    }
    while let Some((lx, ly)) = q.pop_front() {
        for (nx, ny) in [(lx.wrapping_sub(1), ly), (lx + 1, ly), (lx, ly.wrapping_sub(1)), (lx, ly + 1)] {
            if nx < rw && ny < rh { let ni = ny * rw + nx; if !exterior[ni] && !closed[ni] { exterior[ni] = true; q.push_back((nx, ny)); } }
        }
    }
    let beard_hull: Vec<bool> = exterior.iter().map(|&e| !e).collect();
    let eroded_beard_hull = morph_disk(&beard_hull, rw, rh, 2, false);
    let (mut enclosed, mut raw_enclosed_px) = (vec![false; n], 0u64);
    for ly in 0..rh {
        let py = y0 + ly as u32;
        if py < y_cut { continue; }
        for lx in 0..rw {
            let i = ly * rw + lx;
            if !eroded_beard_hull[i] || beard[i] { continue; }
            let did = snap.draw_ids.get((py * w + (x0 + lx as u32)) as usize).copied().unwrap_or(0);
            if did != 0 && skin_ids.contains(&did) { enclosed[i] = true; raw_enclosed_px += 1; }
        }
    }
    let islands = connected_components(&enclosed, rw, rh, x0, y0, 4);
    let enclosed_skin_px: u64 = islands.iter().map(|i| i.0).sum();
    let mut pins: Vec<CandidatePin> = islands.iter().take(3).map(|&(cnt, cx, cy)| make_pin_at(snap, cx, cy, inv_vp, "chin_beard_skin_bleed", format!("enclosed chin skin island ({cnt} px) inside beard"))).collect();
    let mut failures = if enclosed_skin_px > 0 { vec![format!("enclosed_chin_skin_px={enclosed_skin_px} > 0 ({} island(s), raw={raw_enclosed_px})", islands.len())] } else { Vec::new() };
    let mut metrics = Json::obj([("beard_px", Json::from(beard_px)), ("enclosed_skin_px", Json::from(enclosed_skin_px)), ("raw_enclosed_px", Json::from(raw_enclosed_px)), ("island_count", Json::from(islands.len()))]);
    crate::sight_vulkan_gate_v6::enrich_chin_beard(snap, req, &beard_ids, &skin_ids, &oral_ids, &inv_vp.cols, &mut metrics, &mut failures, &mut pins);
    pins.truncate(MAX_AUTO_PINS);
    finish(&req.preset, metrics, failures, pins)
}

fn run_hairline(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let Some(alb) = snap.aovs.get("albedo_no_alpha").filter(|b| !b.is_empty()) else { return missing(&req.preset, "albedo_no_alpha"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let (skin_ids, hair_ids) = (collect_ids(&snap.draw_provenances, is_skin), collect_ids(&snap.draw_provenances, is_scalp_hair));
    let (brow_eye_ids, eye_ids, oral_ids) = (collect_ids(&snap.draw_provenances, is_brow_or_eye), collect_ids(&snap.draw_provenances, is_eye_or_lash), collect_ids(&snap.draw_provenances, is_oral));
    let skin_bbox = ids_bbox(snap.width, snap.height, &snap.draw_ids, &skin_ids, req.roi);
    let hair_bbox = ids_bbox(snap.width, snap.height, &snap.draw_ids, &hair_ids, req.roi);
    let orbit_bbox = ids_bbox(snap.width, snap.height, &snap.draw_ids, &brow_eye_ids, req.roi);
    let hairline_roi = req.roi.or_else(|| skin_bbox.map(|[sx0, sy0, sw, sh]| {
        let top = hair_bbox.map_or(sy0, |[_, hy0, _, _]| sy0.min(hy0));
        let bot = orbit_bbox.map(|[_, oy, _, oh]| oy.saturating_add(oh / 2)).filter(|&cut| cut > sy0 + 6).unwrap_or_else(|| sy0.saturating_add(((sh * 55) / 100).max(1)));
        [sx0, top, sw, bot.saturating_sub(top).max(1)]
    }));
    let mut rep = audit_pre_seam_boundary(snap.width, snap.height, alb, &snap.depth, &snap.draw_ids, inv_cols, &skin_ids, &hair_ids, &BoundaryContrastConfig { roi: hairline_roi, ..Default::default() });
    if rep.boundary_samples == 0 { rep.passed = false; rep.failures.push("insufficient_subject_coverage: boundary_samples == 0".into()); }
    if let (Some(orm), Some([sx0, sy0, sw, sh])) = (snap.aovs.get("orm").filter(|b| !b.is_empty()), skin_bbox) {
        if sh >= 6 {
            let fh_h = orbit_bbox.map(|[_, oy, _, _]| oy).filter(|&oy| oy > sy0 + 6).map_or_else(|| (sh / 3).max(1), |oy| oy.saturating_sub(sy0));
            let eye_bot = ids_bbox(snap.width, snap.height, &snap.draw_ids, &eye_ids, req.roi).or(orbit_bbox).map(|[_, ey, _, eh]| ey.saturating_add(eh).saturating_add(2));
            let oral_bbox = ids_bbox(snap.width, snap.height, &snap.draw_ids, &oral_ids, req.roi);
            let cy0 = eye_bot.filter(|&eb| eb + 4 < sy0 + sh).unwrap_or(sy0 + sh / 3);
            let cy1 = oral_bbox.map(|[_, my0, _, _]| my0.saturating_sub(4)).filter(|&mc| mc > cy0 + 4).unwrap_or_else(|| cy0.saturating_add(fh_h.max(sh / 3)).min(sy0 + sh));
            let cheek_roi = [sx0, cy0, sw, cy1.saturating_sub(cy0).max(1)];
            let mut masked_ids: Option<Vec<u32>> = None;
            if sw >= 18 {
                let (third, mut buf) = (sw / 3, snap.draw_ids.as_ref().clone());
                let (mut ex_l, mut ex_r) = (sx0 + third, sx0 + sw - third);
                if let Some([mx, _, mw, _]) = oral_bbox {
                    let (cx, ahw) = (mx as f32 + 0.5 * mw as f32, mw.max(16) as f32 * 0.65);
                    ex_l = ex_l.min((cx - ahw).floor().max(0.0) as u32);
                    ex_r = ex_r.max((cx + ahw).ceil().max(0.0) as u32);
                }
                let mut kept = 0u64;
                for py in cy0..cy1.min(snap.height) {
                    for px in sx0..(sx0 + sw).min(snap.width) {
                        let gi = (py * snap.width + px) as usize;
                        if px >= ex_l && px < ex_r { buf[gi] = 0; } else if buf[gi] != 0 && skin_ids.contains(&buf[gi]) { kept += 1; }
                    }
                }
                if kept >= 16 { masked_ids = Some(buf); }
            }
            let ids_for_rough = masked_ids.as_deref().unwrap_or(&snap.draw_ids);
            let (fh_m, ch_m, r_std, r_ok, r_fail) = audit_skin_roughness_realism(snap.width, snap.height, orm, ids_for_rough, &skin_ids, [sx0, sy0, sw, fh_h.max(1)], cheek_roi);
            rep.forehead_roughness_mean = Some(fh_m); rep.cheek_roughness_mean = Some(ch_m); rep.roughness_std = Some(r_std);
            if !r_ok { rep.passed = false; rep.failures.extend(r_fail); }
        }
    }
    let pins = if rep.passed { Vec::new() } else {
        rep.hotspots.iter().take(MAX_AUTO_PINS).map(|hs| CandidatePin {
            pixel_uv: px_uv(hs.pixel[0], hs.pixel[1], snap.width, snap.height), world_pos: hs.world_pos,
            provenance_handle: prov_handle_at(snap, hs.pixel[0], hs.pixel[1]), defect_class: "hairline_pre_seam_band".into(),
            note: format!("pre-seam band {:.2} mm (step {:.3})", hs.band_mm, hs.albedo_step),
        }).collect()
    };
    finish(&req.preset, rep.to_json(), rep.failures, pins)
}

fn run_crown_shingle(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    let Some(buf) = snap.aovs.get("geo_normals").or_else(|| snap.aovs.get("geo_clay")).filter(|b| !b.is_empty()) else { return missing(&req.preset, "geo_normals"); };
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let (hair_ids, (x0, y0, x1, y1)) = (collect_ids(&snap.draw_provenances, is_scalp_hair), clamp_roi(snap.width, snap.height, req.roi));
    let mut hair_px = 0u64;
    for py in y0..y1 {
        for px in x0..x1 {
            let did = snap.draw_ids.get((py * snap.width + px) as usize).copied().unwrap_or(0);
            if did != 0 && hair_ids.contains(&did) { hair_px += 1; }
        }
    }
    let (score, _, mut failures) = audit_shingle_periodicity(snap.width, snap.height, buf, &snap.draw_ids, &hair_ids, req.roi, 0.38);
    if hair_px == 0 { failures.push("insufficient_subject_coverage: hair_px == 0".into()); }
    let pins = if !failures.is_empty() && hair_px > 0 {
        ids_bbox(snap.width, snap.height, &snap.draw_ids, &hair_ids, req.roi)
            .map(|[bx, by, bw, bh]| vec![make_pin_at(snap, bx + bw / 2, by + bh / 2, inv_vp, "crown_shingle_periodicity", format!("periodic shingle tiers score={score:.3}"))])
            .unwrap_or_default()
    } else { Vec::new() };
    finish(&req.preset, Json::obj([("shingle_periodicity_score", Json::from(r4(score))), ("hair_px", Json::from(hair_px)), ("hair_draw_ids", Json::from(hair_ids.len()))]), failures, pins)
}

fn run_wrist_grip(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let Some(gn) = snap.aovs.get("geo_normals").filter(|b| !b.is_empty()) else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.pbr_rgba.is_empty() { return missing(&req.preset, "pbr"); }
    let ((w, h), n_px) = ((snap.width, snap.height), (snap.width as usize).saturating_mul(snap.height as usize));
    if snap.pbr_rgba.len() < n_px.saturating_mul(4) || snap.draw_ids.len() < n_px || snap.depth.len() < n_px {
        return finish(&req.preset, Json::Null, vec!["invalid_buffer_dimensions".into()], Vec::new());
    }
    let skin_ids = collect_ids(&snap.draw_provenances, is_skin);
    let eff_band = req.forbidden_angle_band_deg.map(|[c, hw]| (c, hw));
    let rep = audit_surface_continuity(w, h, gn, &snap.depth, Some(&snap.draw_ids), inv_cols, &SurfaceContinuityConfig { roi: req.roi, forbidden_angle_band_deg: eff_band, allowed_draw_ids: Some(skin_ids.clone()), ..Default::default() });
    let (x0, y0, x1, y1) = clamp_roi(w, h, req.roi);
    let (rw, rh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let (mut skin_mask, mut lumas, mut skin_vals) = (vec![false; rw * rh], vec![0.0f32; rw * rh], Vec::new());
    for ly in 0..rh {
        let py = y0 + ly as u32;
        for lx in 0..rw {
            let idx = (py * w + (x0 + lx as u32)) as usize;
            let did = snap.draw_ids[idx];
            if did == 0 || !skin_ids.contains(&did) || snap.depth[idx] <= 1e-6 { continue; }
            let o = idx * 4;
            let l = (0.2126 * f32::from(snap.pbr_rgba[o]) + 0.7152 * f32::from(snap.pbr_rgba[o + 1]) + 0.0722 * f32::from(snap.pbr_rgba[o + 2])) / 255.0;
            skin_mask[ly * rw + lx] = true; lumas[ly * rw + lx] = l; skin_vals.push(l);
        }
    }
    let (skin_px, mid) = (skin_vals.len() as u64, skin_vals.len() / 2);
    let global_med = if skin_vals.is_empty() { 0.0 } else { *skin_vals.select_nth_unstable_by(mid, f32::total_cmp).1 };
    let (mut dark_mask, mut dark_px) = (vec![false; rw * rh], 0u64);
    for ly in 0..rh {
        for lx in 0..rw {
            let i = ly * rw + lx;
            if !skin_mask[i] { continue; }
            let (mut win, mut wn) = ([0.0f32; 81], 0usize);
            for dy in -4isize..=4 {
                let ny = ly as isize + dy;
                if ny < 0 || ny >= rh as isize { continue; }
                let row = ny as usize * rw;
                for dx in -4isize..=4 {
                    let nx = lx as isize + dx;
                    if nx >= 0 && nx < rw as isize && skin_mask[row + nx as usize] { win[wn] = lumas[row + nx as usize]; wn += 1; }
                }
            }
            let local_med = if wn >= 9 { *win[..wn].select_nth_unstable_by(wn / 2, f32::total_cmp).1 } else { global_med };
            if lumas[i] < local_med * 0.45 { dark_mask[i] = true; dark_px += 1; }
        }
    }
    let (dark_ratio, dark_comps) = (if skin_px == 0 { 0.0 } else { dark_px as f32 / skin_px as f32 }, connected_components(&dark_mask, rw, rh, x0, y0, 1));
    let max_dark_comp = dark_comps.first().map_or(0, |c| c.0);
    let mut failures: Vec<String> = rep.failures.iter().map(|f| format!("wrist_grip: {f}")).collect();
    if rep.evaluated_px < MIN_EVAL_PX || skin_px < MIN_EVAL_PX { failures.push(format!("insufficient_subject_coverage: evaluated_px={} skin_px={} < {MIN_EVAL_PX}", rep.evaluated_px, skin_px)); }
    if rep.p99_ridge_jump > ORGANIC_P99_LIMIT { failures.push(format!("wrist_grip p99_ridge_jump={:.2} > {:.2}", rep.p99_ridge_jump, ORGANIC_P99_LIMIT)); }
    if max_dark_comp >= 8 { failures.push(format!("wrist_grip dark_crease_component_px={max_dark_comp} >= 8")); }
    if dark_ratio > 0.004 { failures.push(format!("wrist_grip dark_crease_ratio={dark_ratio:.4} > 0.0040")); }
    let mut metrics = rep.to_json();
    metrics.set("skin_px", Json::from(skin_px));
    metrics.set("dark_crease_ratio", Json::from(r4(dark_ratio)));
    metrics.set("max_dark_component_px", Json::from(max_dark_comp));
    let mut pins = if failures.is_empty() { Vec::new() } else { hotspots_to_pins(snap, &rep.hotspots, "wrist_grip_crease") };
    if max_dark_comp >= 8 {
        pins.extend(dark_comps.iter().filter(|c| c.0 >= 8).take(3).map(|&(cnt, cx, cy)| make_pin_at(snap, cx, cy, inv_vp, "wrist_grip_dark_crease", format!("dark skin crease component ({cnt} px)"))));
    }
    pins.truncate(MAX_AUTO_PINS);
    finish(&req.preset, metrics, failures, pins)
}

fn connected_components(mask: &[bool], rw: usize, rh: usize, x0: u32, y0: u32, min_px: u64) -> Vec<(u64, u32, u32)> {
    let (mut seen, mut q, mut comps) = (vec![false; rw * rh], VecDeque::new(), Vec::new());
    for ly in 0..rh {
        for lx in 0..rw {
            let s = ly * rw + lx;
            if !mask[s] || seen[s] { continue; }
            let (mut cnt, mut sx, mut sy) = (0u64, 0u64, 0u64);
            seen[s] = true; q.push_back((lx, ly));
            while let Some((cx, cy)) = q.pop_front() {
                cnt += 1; sx += u64::from(x0 + cx as u32); sy += u64::from(y0 + cy as u32);
                for (nx, ny) in [(cx.wrapping_sub(1), cy), (cx + 1, cy), (cx, cy.wrapping_sub(1)), (cx, cy + 1)] {
                    if nx < rw && ny < rh { let ni = ny * rw + nx; if mask[ni] && !seen[ni] { seen[ni] = true; q.push_back((nx, ny)); } }
                }
            }
            if cnt >= min_px { comps.push((cnt, (sx / cnt) as u32, (sy / cnt) as u32)); }
        }
    }
    comps.sort_by_key(|a| std::cmp::Reverse(a.0));
    comps
}

fn morph_disk(src: &[bool], w: usize, h: usize, r: isize, dilate: bool) -> Vec<bool> {
    let (mut out, r2) = (vec![!dilate; w * h], r * r);
    for y in 0..h as isize {
        for x in 0..w as isize {
            let mut hit = !dilate;
            'outer: for dy in -r..=r {
                let ny = y + dy;
                if ny < 0 || ny >= h as isize { if !dilate { hit = false; break; } else { continue; } }
                for dx in -r..=r {
                    if dx * dx + dy * dy > r2 { continue; }
                    let nx = x + dx;
                    if nx < 0 || nx >= w as isize { if !dilate { hit = false; break 'outer; } else { continue; } }
                    let v = src[ny as usize * w + nx as usize];
                    if (dilate && v) || (!dilate && !v) { hit = dilate; break 'outer; }
                }
            }
            out[y as usize * w + x as usize] = hit;
        }
    }
    out
}

pub(crate) fn collect_ids(provs: &[DrawProvenance], pred: fn(&DrawProvenance) -> bool) -> Vec<u32> {
    provs.iter().filter(|p| !p.entity_path.is_empty() && pred(p)).map(|p| (p.draw_index + 1) as u32).collect()
}
fn is_teeth(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_teeth() }
fn is_oral(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_oral_any() }
fn is_scalp_hair(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_scalp_hair() }
fn is_beard(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_beard() }
fn is_skin(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_skin() }
fn is_brow_hair_beard(p: &DrawProvenance) -> bool { let c = classify_part(&p.part_name, &p.material_name); c.is_scalp_hair() || c.is_beard() || c.is_brow() }
fn is_eye_or_lash(p: &DrawProvenance) -> bool { let c = classify_part(&p.part_name, &p.material_name); c.is_eye_or_cornea() || c.is_lash() }
fn is_brow_or_eye(p: &DrawProvenance) -> bool { let c = classify_part(&p.part_name, &p.material_name); c.is_brow() || c.is_eye_or_cornea() || c.is_lash() }
fn mask_hair_fringe_ids(snap: &StreamSnapshot) -> Option<Vec<u32>> {
    let (bh, el) = (collect_ids(&snap.draw_provenances, is_brow_hair_beard), collect_ids(&snap.draw_provenances, is_eye_or_lash));
    apply_pass2_fringe_exclusion(snap.width, snap.height, &snap.draw_ids, &bh, 6, &el, 4)
}

pub(crate) fn clamp_roi(w: u32, h: u32, roi: Option<[u32; 4]>) -> (u32, u32, u32, u32) {
    match roi { Some([x, y, rw, rh]) => { let (x0, y0) = (x.min(w), y.min(h)); (x0, y0, x0.saturating_add(rw).min(w), y0.saturating_add(rh).min(h)) } None => (0, 0, w, h) }
}
pub(crate) fn ids_bbox(w: u32, h: u32, draw_ids: &[u32], target: &[u32], roi: Option<[u32; 4]>) -> Option<[u32; 4]> {
    let ((x0, y0, x1, y1), (mut bx0, mut by0, mut bx1, mut by1, mut any)) = (clamp_roi(w, h, roi), (w, h, 0u32, 0u32, false));
    for py in y0..y1 {
        for px in x0..x1 {
            let did = draw_ids.get((py * w + px) as usize).copied().unwrap_or(0);
            if did != 0 && target.contains(&did) { any = true; bx0 = bx0.min(px); by0 = by0.min(py); bx1 = bx1.max(px + 1); by1 = by1.max(py + 1); }
        }
    }
    any.then(|| [bx0, by0, bx1 - bx0, by1 - by0])
}
pub(crate) fn px_uv(px: u32, py: u32, w: u32, h: u32) -> [f32; 2] { [((px as f32 + 0.5) / w.max(1) as f32).clamp(0.0, 1.0), ((py as f32 + 0.5) / h.max(1) as f32).clamp(0.0, 1.0)] }
pub(crate) fn prov_handle_at(snap: &StreamSnapshot, px: u32, py: u32) -> String {
    let did = snap.draw_ids.get((py * snap.width + px) as usize).copied().unwrap_or(0);
    if did == 0 { return String::new(); }
    snap.draw_provenances.get((did - 1) as usize).filter(|p| !p.entity_path.is_empty()).map_or_else(String::new, |p| resolve_provenance_handle(p, u32::MAX, None, None))
}
pub(crate) fn make_pin_at(snap: &StreamSnapshot, px: u32, py: u32, inv_vp: &Mat4, class: &str, note: String) -> CandidatePin {
    let wp = unproject_reversed_z(px, py, snap.width, snap.height, snap.depth.get((py * snap.width + px) as usize).copied().unwrap_or(0.0), inv_vp).map_or([0.0; 3], |v| [v.x, v.y, v.z]);
    CandidatePin { pixel_uv: px_uv(px, py, snap.width, snap.height), world_pos: wp, provenance_handle: prov_handle_at(snap, px, py), defect_class: class.into(), note }
}
pub(crate) fn hotspots_to_pins(snap: &StreamSnapshot, spots: &[RidgeHotspot], class: &str) -> Vec<CandidatePin> {
    spots.iter().take(MAX_AUTO_PINS).map(|h| CandidatePin { pixel_uv: px_uv(h.pixel[0], h.pixel[1], snap.width, snap.height), world_pos: h.world_pos, provenance_handle: prov_handle_at(snap, h.pixel[0], h.pixel[1]), defect_class: class.into(), note: format!("ridge_jump={:.2} angle={:.1}deg", h.ridge_jump, h.orientation_deg) }).collect()
}
pub(crate) fn r3(v: f32) -> f64 { (f64::from(v) * 1e3).round() / 1e3 }
pub(crate) fn r4(v: f32) -> f64 { (f64::from(v) * 1e4).round() / 1e4 }

#[cfg(test)]
mod tests;
