//! Sight v7 live-Vulkan `auto_audit` presets (`zebra_curvature`, `lit_shelf`, `silhouette_v7`,
//! `viseme_oo_v7`, `commissure_spikes`, `gingiva_chromaticity`, `corneal_catchlight`,
//! `hairline_veil`). Operates strictly on locked [`StreamSnapshot`] CPU buffers: zero GPU,
//! zero disk, zero `unsafe`, zero prints.

use std::collections::BTreeSet;

use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_sight::passes::dihedral_fairness::{
    audit_silhouette_views, MultiAngleSilhouetteConfig, SilhouetteViewInput,
};
use specula_sight::passes::lit_shelf::{audit_lit_shadow_shelf, LitShelfConfig};
use specula_sight::passes::loop_buckling::{audit_annular_normal_buckling, AnnularBucklingConfig};
use specula_sight::passes::mouth_optical_v7::{
    audit_aperture_circularity, audit_commissure_white_spikes, audit_corneal_catchlight,
    audit_gingival_chromaticity, audit_hairline_alpha_veil,
    ApertureCircularityConfig, CommissureSpikeConfig, CornealCatchlightConfig,
    GingivaChromaticityConfig, HairlineAlphaVeilConfig,
};
use specula_sight::passes::semantic_optical::{classify_part, is_pass2_translucent_fringe_part};
use specula_sight::passes::surface_continuity::{audit_surface_continuity, SurfaceContinuityConfig};
use specula_sight::passes::zebra_isophote::{audit_zebra_isophote, ZebraIsophoteConfig};
use specula_sight::Projection as SightProjection;

use crate::sight::{Camera, Projection, NEAR, ORTHO_FAR};
use crate::sight_probe::DrawProvenance;
use crate::sight_stream::StreamSnapshot;
use crate::sight_vulkan_gate::{
    clamp_roi, collect_ids, finish, make_pin_at, missing, prov_handle_at, r4,
    AutoAuditRequest, AutoAuditResult, CandidatePin, MAX_AUTO_PINS,
};

const MIN_EVAL_PX: u64 = 64;
const MAX_SMOOTH_CREASE_RATIO: f32 = 0.012;

/// Dispatches Sight v7 `auto_audit` presets (`S7-1`, `S7-2`, `S7-3`, `S7-5`).
pub(crate) fn run_v7_auto_audit(
    snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4, inv_cols: &[[f32; 4]; 4],
) -> Option<AutoAuditResult> {
    Some(match req.preset.as_str() {
        "zebra_curvature" => run_zebra_curvature(snap, req, inv_cols),
        "lit_shelf" => run_lit_shelf(snap, req, inv_cols),
        "silhouette_v7" => run_silhouette_v7(snap, req, inv_vp),
        "viseme_oo_v7" => run_viseme_oo_v7(snap, req, inv_vp),
        "commissure_spikes" => run_commissure_spikes(snap, req, inv_vp),
        "gingiva_chromaticity" => run_gingiva_chromaticity(snap, req, inv_vp, inv_cols),
        "corneal_catchlight" => run_corneal_catchlight(snap, req, inv_vp),
        "hairline_veil" => run_hairline_veil(snap, req, inv_vp),
        _ => return None,
    })
}

fn run_zebra_curvature(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let Some(gn) = aov_slice(snap, "geo_normals") else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let skin_ids = collect_ids(&snap.draw_provenances, is_skin);
    let hair_beard_ids = collect_ids(&snap.draw_provenances, is_hair_beard);
    let lash_ids = collect_ids(&snap.draw_provenances, is_lash);
    let allowed = (!skin_ids.is_empty()).then_some(skin_ids.clone());
    let lash_erode = if req.roi.is_some_and(|[_, _, rw, rh]| rw.min(rh) < 64) { 1 } else { 2 };
    let cfg = ZebraIsophoteConfig {
        eye: [snap.camera.eye.x, snap.camera.eye.y, snap.camera.eye.z],
        target: [snap.camera.target.x, snap.camera.target.y, snap.camera.target.z],
        projection: to_sight_projection(&snap.camera),
        roi: req.roi,
        allowed_draw_ids: allowed.clone(),
        hair_beard_draw_ids: hair_beard_ids,
        lash_draw_ids: lash_ids,
        lash_erode_px: lash_erode,
        exempt_mask: req.exempt_mask.clone(),
        ..Default::default()
    };
    let rep = audit_zebra_isophote(snap.width, snap.height, gn, &snap.depth, Some(&snap.draw_ids), inv_cols, &cfg);
    let sc_cfg = SurfaceContinuityConfig {
        roi: req.roi,
        allowed_draw_ids: allowed,
        max_interior_crease_ratio: Some(MAX_SMOOTH_CREASE_RATIO),
        ..Default::default()
    };
    let sc = audit_surface_continuity(snap.width, snap.height, gn, &snap.depth, Some(&snap.draw_ids), inv_cols, &sc_cfg);
    let mut failures = rep.failures.clone();
    if rep.evaluated_px < MIN_EVAL_PX {
        failures.push(format!("insufficient_subject_coverage: evaluated_px={} < {MIN_EVAL_PX}", rep.evaluated_px));
    }
    if sc.excluded_crease_ratio > MAX_SMOOTH_CREASE_RATIO {
        failures.push(format!("interior_crease_ratio {:.4} > {:.4} (excluded_px={} max_run={}px)", sc.excluded_crease_ratio, MAX_SMOOTH_CREASE_RATIO, sc.excluded_crease_px, sc.max_crease_run_px));
    }
    let pins: Vec<CandidatePin> = if failures.is_empty() { Vec::new() } else {
        rep.hotspots.iter().take(MAX_AUTO_PINS).map(|hs| CandidatePin {
            pixel_uv: hs.uv, world_pos: hs.world_pos,
            provenance_handle: prov_handle_at(snap, hs.pixel[0], hs.pixel[1]),
            defect_class: "zebra_curvature_kink".into(),
            note: format!("zebra {} kink={:.1}deg dH={:.1} ch={}px", hs.family, hs.kink_deg, hs.delta_h_m_inv, hs.chord_px),
        }).collect()
    };
    let mut metrics = rep.to_json();
    metrics.set("interior_crease_excluded_px", Json::from(sc.excluded_crease_px));
    metrics.set("interior_crease_excluded_ratio", Json::from(r4(sc.excluded_crease_ratio)));
    metrics.set("interior_crease_max_run_px", Json::from(sc.max_crease_run_px));
    finish(&req.preset, metrics, failures, pins)
}

fn run_lit_shelf(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    if snap.pbr_rgba.is_empty() { return missing(&req.preset, "pbr"); }
    let Some(gn) = aov_slice(snap, "geo_normals") else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let (cam_r, cam_u, cam_b) = camera_basis(&snap.camera);
    let skin_ids = collect_ids(&snap.draw_provenances, is_skin);
    let allowed = (!skin_ids.is_empty()).then_some(skin_ids);
    let live_sun = snap.numbers.get("sun_direction").and_then(Json::as_array).and_then(|a| {
        if a.len() != 3 { return None; }
        let s = [a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32];
        (s[0] * s[0] + s[1] * s[1] + s[2] * s[2] > 1e-6).then_some(s)
    });
    let probes: Vec<[f32; 3]> = match live_sun {
        Some(s) => vec![s],
        None => vec![
            [0.17f32, 0.98, 0.10],
            [-0.64, 0.56, 0.52],
            [cam_b[0] * 0.6 + cam_u[0] * 0.8, cam_b[1] * 0.6 + cam_u[1] * 0.8, cam_b[2] * 0.6 + cam_u[2] * 0.8],
        ],
    };
    let mut best = None::<specula_sight::LitShelfReport>;
    for sun_dir in probes {
        let cfg = LitShelfConfig {
            sun_dir, camera_right: cam_r, camera_up: cam_u, camera_back: Some(cam_b),
            roi: req.roi, allowed_draw_ids: allowed.clone(), exempt_mask: req.exempt_mask.clone(), ..Default::default()
        };
        let rep = audit_lit_shadow_shelf(snap.width, snap.height, &snap.pbr_rgba, gn, &snap.depth, &snap.draw_ids, inv_cols, &cfg);
        if best.as_ref().is_none_or(|b| (!rep.passed && b.passed) || (rep.passed == b.passed && rep.max_geo_shelf_contrast > b.max_geo_shelf_contrast)) {
            best = Some(rep);
        }
    }
    let rep = best.expect("non-empty probes");
    let sc = audit_surface_continuity(snap.width, snap.height, gn, &snap.depth, Some(&snap.draw_ids), inv_cols, &SurfaceContinuityConfig {
        roi: req.roi, allowed_draw_ids: allowed, max_interior_crease_ratio: Some(MAX_SMOOTH_CREASE_RATIO), ..Default::default()
    });
    let mut failures = rep.failures.clone();
    if rep.evaluated_px < MIN_EVAL_PX {
        failures.push(format!("insufficient_subject_coverage: evaluated_px={} < {MIN_EVAL_PX}", rep.evaluated_px));
    }
    if sc.excluded_crease_ratio > MAX_SMOOTH_CREASE_RATIO {
        failures.push(format!("interior_crease_ratio {:.4} > {:.4}", sc.excluded_crease_ratio, MAX_SMOOTH_CREASE_RATIO));
    }
    let pins: Vec<CandidatePin> = if failures.is_empty() { Vec::new() } else {
        rep.hotspots.iter().take(MAX_AUTO_PINS).map(|hs| CandidatePin {
            pixel_uv: hs.uv, world_pos: hs.world_pos,
            provenance_handle: prov_handle_at(snap, hs.pixel[0], hs.pixel[1]),
            defect_class: "lit_shadow_shelf".into(),
            note: format!("lit_shelf contrast={:.3} corr={:.2} sigma={}px", hs.geo_shelf_contrast, hs.correlation, hs.scale_sigma_px),
        }).collect()
    };
    let mut metrics = rep.to_json();
    metrics.set("interior_crease_excluded_px", Json::from(sc.excluded_crease_px));
    metrics.set("interior_crease_excluded_ratio", Json::from(r4(sc.excluded_crease_ratio)));
    metrics.set("interior_crease_max_run_px", Json::from(sc.max_crease_run_px));
    finish(&req.preset, metrics, failures, pins)
}

fn run_silhouette_v7(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let target_ids = all_foreground_ids(snap, req.roi);
    let view = SilhouetteViewInput {
        label: "stream_view", width: snap.width, height: snap.height,
        draw_ids: &snap.draw_ids, depth: &snap.depth, target_draw_ids: &target_ids, roi: req.roi,
    };
    let cfg = MultiAngleSilhouetteConfig::default();
    let rep = audit_silhouette_views(&[view], &cfg);
    let mut failures = rep.failures.clone();
    let eval_v = rep.views.first().map_or(0, |v| v.evaluated_vertices);
    if eval_v == 0 { failures.push("insufficient_subject_coverage: evaluated_vertices == 0".into()); }
    let pins = if failures.is_empty() { Vec::new() } else {
        let (x0, y0, x1, y1) = clamp_roi(snap.width, snap.height, req.roi);
        vec![make_pin_at(snap, (x0 + x1) / 2, (y0 + y1) / 2, inv_vp, "silhouette_v7_corner", format!("max_corner_deg={:.1} sharp={}", rep.max_corner_deg, rep.sharp_vertex_count))]
    };
    finish(&req.preset, rep.to_json(), failures, pins)
}

fn run_viseme_oo_v7(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    let Some(gn) = aov_slice(snap, "geo_normals") else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let skin_ids = collect_ids(&snap.draw_provenances, is_skin);
    let oral_all = collect_ids(&snap.draw_provenances, is_oral_all);
    let teeth_ids = collect_ids(&snap.draw_provenances, is_teeth);
    let beard_ids = collect_ids(&snap.draw_provenances, is_beard);

    let (x0, y0, x1, y1) = clamp_roi(snap.width, snap.height, req.roi);
    let (mut teeth_px, mut first_t) = (0u64, None::<[u32; 2]>);
    for py in y0..y1 {
        for px in x0..x1 {
            let did = snap.draw_ids.get((py * snap.width + px) as usize).copied().unwrap_or(0);
            if did != 0 && teeth_ids.contains(&did) { teeth_px += 1; if first_t.is_none() { first_t = Some([px, py]); } }
        }
    }
    let circ_cfg = ApertureCircularityConfig { cavity_draw_ids: oral_all.clone(), roi: req.roi, ..Default::default() };
    let circ = audit_aperture_circularity(snap.width, snap.height, &snap.draw_ids, &snap.depth, &circ_cfg);
    let (cam_r, cam_u, _) = camera_basis(&snap.camera);
    let bcfg = AnnularBucklingConfig {
        cavity_draw_ids: oral_all, mask_draw_ids: beard_ids, mask_erode_px: 4,
        allowed_draw_ids: (!skin_ids.is_empty()).then_some(skin_ids),
        camera_right: cam_r, camera_up: cam_u, ..Default::default()
    };
    let buck = audit_annular_normal_buckling(snap.width, snap.height, gn, &snap.depth, &snap.draw_ids, &bcfg);
    let (mut failures, mut pins) = (Vec::new(), Vec::new());
    if teeth_px > 0 {
        failures.push(format!("live_viseme_oo_teeth_px={teeth_px} > 0"));
        if let Some([tx, ty]) = first_t { pins.push(make_pin_at(snap, tx, ty, inv_vp, "viseme_oo_teeth", format!("teeth visible in viseme_oo ({teeth_px} px)"))); }
    }
    failures.extend(circ.failures.iter().cloned());
    failures.extend(buck.failures.iter().cloned());
    if buck.valid_bins == 0 { failures.push("insufficient_subject_coverage: valid_bins == 0".into()); }
    for hs in buck.hotspots.iter().take(MAX_AUTO_PINS) {
        if let Some([px, py]) = hs.pixel { pins.push(make_pin_at(snap, px, py, inv_vp, "viseme_oo_buckling", format!("lip buckling jump {:.3}", hs.value))); }
    }
    pins.truncate(MAX_AUTO_PINS);
    let metrics = Json::obj([
        ("live_viseme_oo_teeth_px", Json::from(teeth_px)),
        ("aperture_circularity", circ.to_json()),
        ("lip_ring_buckling", buck.to_json()),
    ]);
    finish(&req.preset, metrics, failures, pins)
}

fn run_commissure_spikes(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    let color = if !snap.pbr_rgba.is_empty() { snap.pbr_rgba.as_slice() } else if let Some(a) = aov_slice(snap, "albedo") { a } else { return missing(&req.preset, "pbr"); };
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let cfg = CommissureSpikeConfig {
        oral_ids: collect_ids(&snap.draw_provenances, is_oral_cavity_only),
        teeth_ids: collect_ids(&snap.draw_provenances, is_teeth),
        mouth_tongue_ids: collect_ids(&snap.draw_provenances, is_mouth_tongue),
        skin_ids: collect_ids(&snap.draw_provenances, is_skin),
        roi: req.roi,
        ..Default::default()
    };
    let rep = audit_commissure_white_spikes(snap.width, snap.height, color, &snap.draw_ids, &snap.depth, &cfg);
    let pins: Vec<CandidatePin> = if rep.passed { Vec::new() } else {
        rep.hotspot_pixels.iter().take(MAX_AUTO_PINS).map(|&[px, py]| {
            make_pin_at(snap, px, py, inv_vp, "commissure_white_spike", format!("commissure spike ({} px)", rep.commissure_spike_px))
        }).collect()
    };
    finish(&req.preset, rep.to_json(), rep.failures, pins)
}

fn run_gingiva_chromaticity(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let color = if !snap.pbr_rgba.is_empty() { snap.pbr_rgba.as_slice() } else if let Some(a) = aov_slice(snap, "albedo") { a } else { return missing(&req.preset, "pbr"); };
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let cfg = GingivaChromaticityConfig {
        teeth_ids: collect_ids(&snap.draw_provenances, is_teeth),
        mouth_tongue_ids: collect_ids(&snap.draw_provenances, is_mouth_tongue),
        roi: req.roi,
        ..Default::default()
    };
    let rep = audit_gingival_chromaticity(snap.width, snap.height, color, &snap.draw_ids, &snap.depth, inv_cols, &cfg);
    let pins = if !rep.passed {
        let (x0, y0, x1, y1) = clamp_roi(snap.width, snap.height, req.roi);
        vec![make_pin_at(snap, (x0 + x1) / 2, (y0 + y1) / 2, inv_vp, "gingiva_chromaticity_fail", rep.failures.join("; "))]
    } else { Vec::new() };
    finish(&req.preset, rep.to_json(), rep.failures, pins)
}

fn run_corneal_catchlight(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    if snap.pbr_rgba.is_empty() { return missing(&req.preset, "pbr"); }
    let Some(alb) = aov_slice(snap, "albedo") else { return missing(&req.preset, "albedo"); };
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let spec = aov_slice(snap, "specular");
    let eye_ids = collect_ids(&snap.draw_provenances, is_eye);
    let mut cfg = if req.require_coherent_cluster {
        CornealCatchlightConfig::sight_next(eye_ids)
    } else {
        CornealCatchlightConfig { eye_ids, ..Default::default() }
    };
    cfg.roi = req.roi;
    let rep = audit_corneal_catchlight(snap.width, snap.height, &snap.pbr_rgba, alb, spec, &snap.draw_ids, &snap.depth, &cfg);
    let pins = if !rep.passed && rep.pupil_px > 0 {
        let (px, py) = ((rep.pupil_center[0] as u32).min(snap.width.saturating_sub(1)), (rep.pupil_center[1] as u32).min(snap.height.saturating_sub(1)));
        vec![make_pin_at(snap, px, py, inv_vp, "corneal_catchlight_missing", rep.failures.join("; "))]
    } else { Vec::new() };
    finish(&req.preset, rep.to_json(), rep.failures, pins)
}

fn run_hairline_veil(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    let Some(alb) = aov_slice(snap, "albedo") else { return missing(&req.preset, "albedo"); };
    let Some(no_a) = aov_slice(snap, "albedo_no_alpha") else { return missing(&req.preset, "albedo_no_alpha"); };
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let cfg = HairlineAlphaVeilConfig {
        skin_ids: collect_ids(&snap.draw_provenances, is_skin),
        scalp_hair_ids: collect_ids(&snap.draw_provenances, is_scalp_hair),
        roi: req.roi,
        ..Default::default()
    };
    let rep = audit_hairline_alpha_veil(snap.width, snap.height, alb, no_a, &snap.draw_ids, &snap.depth, &cfg);
    let pins = if !rep.passed {
        let (x0, y0, x1, y1) = clamp_roi(snap.width, snap.height, req.roi);
        vec![make_pin_at(
            snap, (x0 + x1) / 2, (y0 + y1) / 2, inv_vp, "hairline_alpha_veil",
            format!("forehead veil median={:.4} p75={:.4}", rep.median_veil_delta, rep.p75_veil_delta),
        )]
    } else { Vec::new() };
    finish(&req.preset, rep.to_json(), rep.failures, pins)
}

fn aov_slice<'a>(snap: &'a StreamSnapshot, k: &str) -> Option<&'a [u8]> {
    snap.aovs.get(k).filter(|b| !b.is_empty()).map(|b| b.as_slice())
}

fn to_sight_projection(camera: &Camera) -> SightProjection {
    match camera.projection {
        Projection::Perspective => SightProjection::Perspective { fov_y_deg: camera.fov_y_deg, near: NEAR, far: 1000.0 },
        Projection::Ortho { height_m } => SightProjection::Ortho { half_height: height_m * 0.5, near: NEAR, far: ORTHO_FAR },
    }
}

fn camera_basis(camera: &Camera) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let diff = camera.eye - camera.target;
    let len = diff.length();
    if !len.is_finite() || len <= 1e-6 { return ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]); }
    let b = diff * (1.0 / len);
    let up_ref = if b.dot(Vec3::Y).abs() > 0.999 { Vec3::new(0.0, 0.0, -1.0) } else { Vec3::Y };
    let r0 = up_ref.cross(b).normalize();
    let u0 = b.cross(r0).normalize();
    let (r, u) = if camera.roll_deg.is_finite() && camera.roll_deg != 0.0 {
        let (s, c) = camera.roll_deg.to_radians().sin_cos();
        (r0 * c - u0 * s, u0 * c + r0 * s)
    } else { (r0, u0) };
    ([r.x, r.y, r.z], [u.x, u.y, u.z], [b.x, b.y, b.z])
}

fn all_foreground_ids(snap: &StreamSnapshot, roi: Option<[u32; 4]>) -> Vec<u32> {
    let mut ids: BTreeSet<u32> = snap.draw_provenances.iter().filter(|p| !p.entity_path.is_empty()).map(|p| (p.draw_index + 1) as u32).collect();
    if ids.is_empty() {
        let (x0, y0, x1, y1) = clamp_roi(snap.width, snap.height, roi);
        for py in y0..y1 { for px in x0..x1 { let d = snap.draw_ids.get((py * snap.width + px) as usize).copied().unwrap_or(0); if d != 0 { ids.insert(d); } } }
    }
    ids.into_iter().collect()
}

fn is_skin(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_skin() }
fn is_lash(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_lash() }
fn is_hair_beard(p: &DrawProvenance) -> bool {
    let c = classify_part(&p.part_name, &p.material_name);
    !c.is_lash() && !c.is_skin() && (c.is_scalp_hair() || c.is_beard() || c.is_brow() || is_pass2_translucent_fringe_part(&p.part_name, &p.material_name))
}
fn is_scalp_hair(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_scalp_hair() }
fn is_beard(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_beard() }
fn is_teeth(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_teeth() }
fn is_mouth_tongue(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_mouth_tongue() }
fn is_oral_cavity_only(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_oral_cavity() }
fn is_oral_all(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_oral_any() }
fn is_eye(p: &DrawProvenance) -> bool { classify_part(&p.part_name, &p.material_name).is_eye_or_cornea() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight_vulkan_gate::run_stream_auto_audit;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    fn mk_prov(idx: usize, part: &str, mat: &str) -> DrawProvenance {
        DrawProvenance { draw_index: idx, entity_id: 1, entity_path: "/hero".into(), part_idx: idx, part_name: part.into(), material_name: mat.into(), provenance_prefix: "recipe".into(), world_xform: Mat4::IDENTITY }
    }
    fn base_snap(w: u32, h: u32, ids: Vec<u32>, provs: Vec<DrawProvenance>) -> StreamSnapshot {
        let n = (w * h) as usize;
        StreamSnapshot { seq: 1, world_revision: 1, tick: 1, state_hash: 1, camera_version: 1, camera: Camera::new(Vec3::new(0.0, 1.5, 1.5), Vec3::new(0.0, 1.5, 0.0), 35.0), width: w, height: h, pbr_rgba: Arc::new(vec![128; n * 4]), draw_ids: Arc::new(ids), depth: Arc::new(vec![0.25; n]), draw_provenances: Arc::new(provs), aovs: BTreeMap::new(), numbers: Json::Null, nodes: Json::Null }
    }

    #[test]
    fn v7_presets_report_missing_channels_and_fail_closed_on_empty_frames() {
        let ((w, h), n) = ((32u32, 32u32), 32 * 32);
        let mut snap = base_snap(w, h, vec![0; n], vec![mk_prov(0, "body", "skin_warrior")]);
        let req = |p: &str| AutoAuditRequest { preset: p.into(), auto_pin: true, ..Default::default() };
        assert_eq!(run_stream_auto_audit(&snap, &req("zebra_curvature")).missing_channel.as_deref(), Some("geo_normals"));
        assert_eq!(run_stream_auto_audit(&snap, &req("lit_shelf")).missing_channel.as_deref(), Some("geo_normals"));
        assert_eq!(run_stream_auto_audit(&snap, &req("viseme_oo_v7")).missing_channel.as_deref(), Some("geo_normals"));
        assert_eq!(run_stream_auto_audit(&snap, &req("corneal_catchlight")).missing_channel.as_deref(), Some("albedo"));
        assert_eq!(run_stream_auto_audit(&snap, &req("hairline_veil")).missing_channel.as_deref(), Some("albedo"));

        snap.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
        snap.aovs.insert("albedo".into(), Arc::new([120, 100, 90, 255].repeat(n)));
        snap.aovs.insert("albedo_no_alpha".into(), Arc::new([120, 100, 90, 255].repeat(n)));
        for p in ["zebra_curvature", "lit_shelf", "silhouette_v7", "viseme_oo_v7", "commissure_spikes", "gingiva_chromaticity", "corneal_catchlight", "hairline_veil"] {
            let r = run_stream_auto_audit(&snap, &req(p));
            assert!(!r.passed && r.missing_channel.is_none(), "{p} must fail closed on empty scene: {:?}", r.failures);
        }
    }
}
