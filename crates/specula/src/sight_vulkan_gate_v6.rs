//! Sight v6 live-Vulkan `auto_audit` presets (`translucent_fringe`, `loop_buckling`,
//! `silhouette_smoothness`, `stripe_audit`) and additive S6-1/S6-2 enrichments for `chin_beard`
//! and `viseme_oo`. Operates strictly on locked [`StreamSnapshot`] CPU buffers (zero GPU/disk/unsafe/prints).

use std::collections::{BTreeMap, BTreeSet};

use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_sight::passes::loop_buckling::{
    audit_annular_normal_buckling, audit_silhouette_angularity, AnnularBucklingConfig,
    SilhouetteAngularityConfig,
};
use specula_sight::passes::surface_continuity::{audit_surface_continuity, SurfaceContinuityConfig};
use specula_sight::passes::translucent_fringe::{
    audit_aperture_fringe_tears, audit_translucent_fringe, ApertureFringeConfig, FringeHotspot,
    TranslucentFringeConfig,
};

use crate::sight_probe::{unproject_reversed_z, DrawProvenance};
use crate::sight_stream::StreamSnapshot;
use crate::sight_vulkan_gate::{
    clamp_roi, collect_ids, finish, hotspots_to_pins, ids_bbox, make_pin_at, missing,
    prov_handle_at, px_uv, r3, r4, AutoAuditRequest, AutoAuditResult, CandidatePin, MAX_AUTO_PINS,
};

const MIN_STRIPE_EVAL_PX: u64 = 64;
const STRIPE_EXCESS_MIN: f32 = 6.0;
const STRIPE_JUMP_MIN: f32 = 2.4;
const STRIPE_BAND_LIMIT: f32 = 0.42;

/// Dispatches Sight v6 `auto_audit` presets (`S6-1`, `S6-2`, `S6-6`).
pub(crate) fn run_v6_auto_audit(
    snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4, inv_cols: &[[f32; 4]; 4],
) -> Option<AutoAuditResult> {
    Some(match req.preset.as_str() {
        "translucent_fringe" => run_translucent_fringe(snap, req, inv_cols),
        "loop_buckling" => run_loop_buckling(snap, req, inv_vp),
        "silhouette_smoothness" => run_silhouette_smoothness(snap, req, inv_vp),
        "stripe_audit" => run_stripe_audit(snap, req, inv_vp, inv_cols),
        _ => return None,
    })
}

/// S6-1 enrichment attached to `chin_beard`, propagating `translucent_fringe` & `aperture_tears` failures into `res.failures`/`res.passed`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn enrich_chin_beard(
    snap: &StreamSnapshot, req: &AutoAuditRequest, beard_ids: &[u32], skin_ids: &[u32],
    oral_ids: &[u32], inv_cols: &[[f32; 4]; 4], metrics: &mut Json,
    failures: &mut Vec<String>, pins: &mut Vec<CandidatePin>,
) {
    if let (Some(alb), Some(no_a)) = (aov_slice(snap, "albedo"), aov_slice(snap, "albedo_no_alpha")) {
        let cfg = TranslucentFringeConfig { target_draw_ids: beard_ids.to_vec(), host_draw_ids: skin_ids.to_vec(), roi: req.roi, ..Default::default() };
        let rep = audit_translucent_fringe(snap.width, snap.height, alb, no_a, &snap.draw_ids, &snap.depth, inv_cols, &cfg);
        metrics.set("edge_speckle_px", Json::from(rep.edge_speckle_px));
        metrics.set("edge_speckle_ratio", Json::from(r4(rep.edge_speckle_ratio)));
        metrics.set("max_speckle_component_px", Json::from(rep.max_speckle_component_px));
        metrics.set("translucent_fringe", rep.to_json());
        if !rep.passed {
            failures.extend(rep.failures.iter().map(|f| format!("translucent_fringe: {f}")));
            pins.extend(fringe_pins(snap, &rep.hotspots));
        }
    }
    if !oral_ids.is_empty() {
        if let (Some(col), Some(roi)) = (aov_slice(snap, "albedo").or_else(|| (!snap.pbr_rgba.is_empty()).then_some(snap.pbr_rgba.as_slice())), perioral_roi(snap, oral_ids, req.roi)) {
            let cfg = ApertureFringeConfig { target_draw_ids: beard_ids.to_vec(), cavity_draw_ids: oral_ids.to_vec(), roi: Some(roi), ..Default::default() };
            let rep = audit_aperture_fringe_tears(snap.width, snap.height, col, &snap.draw_ids, &snap.depth, inv_cols, &cfg);
            metrics.set("aperture_intrusion_px", Json::from(rep.aperture_intrusion_px));
            metrics.set("tear_slit_px", Json::from(rep.tear_slit_px));
            metrics.set("tear_count", Json::from(rep.tear_count));
            metrics.set("aperture_tears", rep.to_json());
            if !rep.passed {
                failures.extend(rep.failures.iter().map(|f| format!("aperture_tears: {f}")));
                pins.extend(fringe_pins(snap, &rep.hotspots));
            }
        }
    }
}

/// S6-1/S6-2 enrichment attached to `viseme_oo`, propagating `lip_ring_buckling` & `perioral_tears` failures into `res.failures`/`res.passed`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn enrich_viseme_oo(
    snap: &StreamSnapshot, req: &AutoAuditRequest, gn: &[u8], skin_ids: &[u32],
    oral_ids: &[u32], beard_ids: &[u32], inv_cols: &[[f32; 4]; 4], metrics: &mut Json,
    failures: &mut Vec<String>, pins: &mut Vec<CandidatePin>,
) {
    if oral_ids.is_empty() { return; }
    let (camera_right, camera_up) = camera_right_up(&snap.camera);
    let bcfg = AnnularBucklingConfig {
        cavity_draw_ids: oral_ids.to_vec(), mask_draw_ids: beard_ids.to_vec(), mask_erode_px: 4,
        allowed_draw_ids: (!skin_ids.is_empty()).then(|| skin_ids.to_vec()), camera_right, camera_up, ..Default::default()
    };
    let brep = audit_annular_normal_buckling(snap.width, snap.height, gn, &snap.depth, &snap.draw_ids, &bcfg);
    if !brep.passed {
        failures.extend(brep.failures.iter().map(|f| format!("lip_ring_buckling: {f}")));
    }
    metrics.set("lip_ring_buckling", brep.to_json());
    if !beard_ids.is_empty() {
        if let (Some(col), Some(roi)) = (aov_slice(snap, "albedo").or_else(|| (!snap.pbr_rgba.is_empty()).then_some(snap.pbr_rgba.as_slice())), perioral_roi(snap, oral_ids, req.roi)) {
            let acfg = ApertureFringeConfig { target_draw_ids: beard_ids.to_vec(), cavity_draw_ids: oral_ids.to_vec(), roi: Some(roi), ..Default::default() };
            let arep = audit_aperture_fringe_tears(snap.width, snap.height, col, &snap.draw_ids, &snap.depth, inv_cols, &acfg);
            if !arep.passed {
                failures.extend(arep.failures.iter().map(|f| format!("perioral_tears: {f}")));
                pins.extend(fringe_pins(snap, &arep.hotspots));
            }
            metrics.set("perioral_tears", arep.to_json());
        }
    }
}

fn camera_right_up(camera: &crate::sight::Camera) -> ([f32; 3], [f32; 3]) {
    let diff = camera.target - camera.eye;
    let len = diff.length();
    if !len.is_finite() || len <= 1e-6 { return ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]); }
    let f = diff * (1.0 / len);
    let up_ref = if f.cross(Vec3::Y).length() > 1e-6 { Vec3::Y } else { Vec3::new(0.0, 0.0, -1.0) };
    let r0 = f.cross(up_ref).normalize();
    let u0 = r0.cross(f).normalize();
    let (r, u) = if camera.roll_deg.is_finite() && camera.roll_deg != 0.0 {
        let (s, c) = camera.roll_deg.to_radians().sin_cos();
        (r0 * c - u0 * s, u0 * c + r0 * s)
    } else { (r0, u0) };
    ([r.x, r.y, r.z], [u.x, u.y, u.z])
}

fn perioral_roi(snap: &StreamSnapshot, oral_ids: &[u32], req_roi: Option<[u32; 4]>) -> Option<[u32; 4]> {
    req_roi.or_else(|| {
        ids_bbox(snap.width, snap.height, &snap.draw_ids, oral_ids, None).map(|[bx, by, bw, bh]| {
            let (px, pt, pb) = (28u32, 24u32, 32u32);
            let (x0, y0) = (bx.saturating_sub(px), by.saturating_sub(pt));
            let (x1, y1) = (bx.saturating_add(bw).saturating_add(px).min(snap.width), by.saturating_add(bh).saturating_add(pb).min(snap.height));
            [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)]
        })
    })
}

fn aov_slice<'a>(snap: &'a StreamSnapshot, k: &str) -> Option<&'a [u8]> {
    snap.aovs.get(k).filter(|b| !b.is_empty()).map(|b| b.as_slice())
}

fn fringe_pins(snap: &StreamSnapshot, spots: &[FringeHotspot]) -> Vec<CandidatePin> {
    spots.iter().map(|hs| CandidatePin {
        pixel_uv: hs.uv, world_pos: hs.world_pos, provenance_handle: prov_handle_at(snap, hs.pixel[0], hs.pixel[1]),
        defect_class: hs.defect_class.clone(), note: format!("{} ({} px, score {:.3})", hs.defect_class, hs.component_px, hs.contrast),
    }).collect()
}

fn run_translucent_fringe(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let Some(alb) = aov_slice(snap, "albedo") else { return missing(&req.preset, "albedo"); };
    let Some(no_a) = aov_slice(snap, "albedo_no_alpha") else { return missing(&req.preset, "albedo_no_alpha"); };
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }

    let (target_ids, host_ids, cavity_ids) = classify_fringe_draw_ids(snap, Some((alb, no_a)), req.roi);
    let fcfg = TranslucentFringeConfig { target_draw_ids: target_ids.clone(), host_draw_ids: host_ids.clone(), roi: req.roi, ..Default::default() };
    let frep = audit_translucent_fringe(snap.width, snap.height, alb, no_a, &snap.draw_ids, &snap.depth, inv_cols, &fcfg);
    let mut failures = frep.failures.clone();
    if frep.target_px == 0 { failures.push("insufficient_subject_coverage: target_px == 0".into()); }
    let mut pins = if frep.passed { Vec::new() } else { fringe_pins(snap, &frep.hotspots) };
    let mut metrics = frep.to_json();
    metrics.set("target_draw_ids", Json::arr(target_ids.iter().map(|&d| Json::from(d))));
    metrics.set("host_draw_ids", Json::arr(host_ids.iter().map(|&d| Json::from(d))));
    if !cavity_ids.is_empty() {
        let acfg = ApertureFringeConfig { target_draw_ids: target_ids, cavity_draw_ids: cavity_ids, roi: req.roi, ..Default::default() };
        let arep = audit_aperture_fringe_tears(snap.width, snap.height, alb, &snap.draw_ids, &snap.depth, inv_cols, &acfg);
        failures.extend(arep.failures.iter().cloned());
        if !arep.passed { pins.extend(fringe_pins(snap, &arep.hotspots)); }
        metrics.set("aperture_intrusion_px", Json::from(arep.aperture_intrusion_px));
        metrics.set("tear_slit_px", Json::from(arep.tear_slit_px));
        metrics.set("tear_count", Json::from(arep.tear_count));
        metrics.set("aperture_tears", arep.to_json());
    }
    pins.truncate(MAX_AUTO_PINS);
    finish(&req.preset, metrics, failures, pins)
}

fn run_loop_buckling(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    let Some(gn) = aov_slice(snap, "geo_normals") else { return missing(&req.preset, "geo_normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let (mask_ids, host_ids, cavity_ids) = classify_fringe_draw_ids(snap, aov_slice(snap, "albedo").zip(aov_slice(snap, "albedo_no_alpha")), req.roi);
    let center_box = req.roi.or_else(|| {
        if !cavity_ids.is_empty() && ids_bbox(snap.width, snap.height, &snap.draw_ids, &cavity_ids, None).is_some() { return None; }
        let fg_ids = all_foreground_ids(snap, None);
        ids_bbox(snap.width, snap.height, &snap.draw_ids, &fg_ids, None).map(|[x, y, bw, bh]| {
            let (cw, ch) = ((bw * 4 / 10).max(4), (bh * 4 / 10).max(4));
            [x + bw.saturating_sub(cw) / 2, y + bh.saturating_sub(ch) / 2, cw, ch]
        })
    });
    let (camera_right, camera_up) = camera_right_up(&snap.camera);
    let cfg = AnnularBucklingConfig {
        center_box, cavity_draw_ids: cavity_ids, mask_draw_ids: mask_ids, mask_erode_px: 4,
        allowed_draw_ids: (!host_ids.is_empty()).then_some(host_ids), camera_right, camera_up, ..Default::default()
    };
    let rep = audit_annular_normal_buckling(snap.width, snap.height, gn, &snap.depth, &snap.draw_ids, &cfg);
    let mut failures = rep.failures.clone();
    if rep.valid_bins == 0 { failures.push("insufficient_subject_coverage: valid_bins == 0".into()); }
    let pins = if failures.is_empty() { Vec::new() } else {
        rep.hotspots.iter().take(MAX_AUTO_PINS).filter_map(|hs| {
            let [px, py] = hs.pixel?;
            Some(make_pin_at(snap, px, py, inv_vp, &hs.defect_class, format!("annular normal pleat jump {:.3} at bin {}", hs.value, hs.index)))
        }).collect()
    };
    finish(&req.preset, rep.to_json(), failures, pins)
}

fn run_silhouette_smoothness(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4) -> AutoAuditResult {
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    let fg_ids = all_foreground_ids(snap, req.roi);
    let opaque_fg: Vec<u32> = fg_ids.iter().copied().filter(|&did| {
        snap.draw_provenances.get((did.saturating_sub(1)) as usize).is_none_or(|p| !is_translucent_prov(p))
    }).collect();
    let target_ids = if opaque_fg.is_empty() { fg_ids } else { opaque_fg };
    let roi = req.roi.unwrap_or_else(|| {
        ids_bbox(snap.width, snap.height, &snap.draw_ids, &target_ids, None).map(|[x, y, bw, bh]| {
            let (x0, y0) = (x.saturating_sub(6), y.saturating_sub(6));
            [x0, y0, x.saturating_add(bw + 6).min(snap.width).saturating_sub(x0), y.saturating_add(bh + 6).min(snap.height).saturating_sub(y0)]
        }).unwrap_or([0, 0, snap.width, snap.height])
    });
    let cfg = SilhouetteAngularityConfig { target_draw_ids: target_ids, roi, border_margin_px: 4, chord_px: 6.0, ..Default::default() };
    let rep = audit_silhouette_angularity(snap.width, snap.height, &snap.draw_ids, &snap.depth, &cfg);
    let mut failures = rep.failures.clone();
    if rep.evaluated_vertices == 0 { failures.push("insufficient_subject_coverage: evaluated_vertices == 0".into()); }
    let pins = if failures.is_empty() { Vec::new() } else {
        rep.hotspots.iter().take(MAX_AUTO_PINS).filter_map(|hs| {
            let [px, py] = hs.pixel?;
            Some(make_pin_at(snap, px.min(snap.width.saturating_sub(1)), py.min(snap.height.saturating_sub(1)), inv_vp, "silhouette_corner", format!("sharp silhouette corner {:.1} deg", hs.value)))
        }).collect()
    };
    finish(&req.preset, rep.to_json(), failures, pins)
}

fn run_stripe_audit(snap: &StreamSnapshot, req: &AutoAuditRequest, inv_vp: &Mat4, inv_cols: &[[f32; 4]; 4]) -> AutoAuditResult {
    let Some(gn) = aov_slice(snap, "geo_normals") else { return missing(&req.preset, "geo_normals"); };
    let Some(sn) = aov_slice(snap, "normals") else { return missing(&req.preset, "normals"); };
    if snap.depth.is_empty() { return missing(&req.preset, "depth"); }
    if snap.draw_ids.is_empty() { return missing(&req.preset, "draw_ids"); }
    let Some(orm) = aov_slice(snap, "orm") else { return missing(&req.preset, "orm"); };

    let (w, h, band) = (snap.width, snap.height, req.forbidden_angle_band_deg.map(|[c, hw]| (c, hw)));
    let n_px = (w as usize).saturating_mul(h as usize);
    let opaque_ids: Vec<u32> = snap.draw_provenances.iter()
        .filter(|p| !p.entity_path.is_empty() && !is_translucent_prov(p))
        .map(|p| (p.draw_index + 1) as u32)
        .collect();
    let allowed = (!snap.draw_provenances.is_empty()).then_some(opaque_ids);
    let geo_ids: Vec<u32> = if let Some(ref ids) = allowed {
        let (wu, hu) = (w as usize, h as usize);
        let mut excl = vec![false; n_px];
        for py in 0..hu {
            for px in 0..wu {
                let d = snap.draw_ids[py * wu + px];
                if d != 0 && !ids.contains(&d) {
                    for ny in py.saturating_sub(6)..=(py + 6).min(hu.saturating_sub(1)) {
                        for nx in px.saturating_sub(6)..=(px + 6).min(wu.saturating_sub(1)) {
                            excl[ny * wu + nx] = true;
                        }
                    }
                }
            }
        }
        snap.draw_ids.iter().enumerate().map(|(i, &d)| {
            if excl[i] || req.exempt_mask.as_ref().is_some_and(|m| m.get(i).copied().unwrap_or(false)) { 0 } else { d }
        }).collect()
    } else {
        snap.draw_ids.iter().enumerate().map(|(i, &d)| {
            if req.exempt_mask.as_ref().is_some_and(|m| m.get(i).copied().unwrap_or(false)) { 0 } else { d }
        }).collect()
    };
    let geo_rep = audit_surface_continuity(w, h, gn, &snap.depth, Some(&geo_ids), inv_cols, &SurfaceContinuityConfig { roi: req.roi, forbidden_angle_band_deg: band, allowed_draw_ids: allowed.clone(), ..Default::default() });
    let ao_field: Vec<f32> = (0..n_px).map(|i| f32::from(orm.get(i * 4).copied().unwrap_or(255)) / 255.0).collect();
    let ao_scan = scan_scalar_stripes(w, h, &ao_field, gn, &snap.depth, &snap.draw_ids, allowed.as_deref(), inv_vp, req.roi, band, 0.005, 0.04);
    let nrm_scan = (sn.len() >= n_px.saturating_mul(4)).then(|| {
        let delta: Vec<f32> = (0..n_px).map(|i| { let (a, b) = (decode_norm(gn, i), decode_norm(sn, i)); (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0).acos() }).collect();
        scan_scalar_stripes(w, h, &delta, gn, &snap.depth, &snap.draw_ids, allowed.as_deref(), inv_vp, req.roi, band, 0.012, 0.06)
    });

    let (mut failures, mut combined, mut pins) = (Vec::new(), Vec::new(), Vec::new());
    if geo_rep.evaluated_px < MIN_STRIPE_EVAL_PX { failures.push(format!("insufficient_subject_coverage: evaluated_px={} < {MIN_STRIPE_EVAL_PX}", geo_rep.evaluated_px)); }
    failures.extend(geo_rep.failures.iter().map(|f| format!("geo: {f}")));
    if !geo_rep.passed {
        pins.extend(hotspots_to_pins(snap, &geo_rep.hotspots, "surface_or_baked_stripe"));
        for hs in &geo_rep.hotspots {
            combined.push(Json::obj([("source", Json::from("geo_normals")), ("pixel", Json::arr([Json::from(hs.pixel[0]), Json::from(hs.pixel[1])])), ("world_pos", Json::arr(hs.world_pos.map(|v| Json::from(r4(v))))), ("score", Json::from(r3(hs.ridge_jump))), ("angle_deg", Json::from(r3(hs.orientation_deg)))]));
        }
    }
    for (src, scan) in std::iter::once(("baked_ao", &ao_scan)).chain(nrm_scan.as_ref().map(|s| ("normal_map_delta", s))) {
        if !scan.failed { continue; }
        failures.push(format!("{src}_stripe: score={:.2} max_jump={:.2} contrast={:.3} band={:.2} at {:.1} deg", scan.stripe_score, scan.max_jump, scan.max_contrast, scan.band_ratio, scan.dominant_angle_deg));
        for hs in &scan.hotspots {
            combined.push(Json::obj([("source", Json::from(src)), ("pixel", Json::arr([Json::from(hs.pixel[0]), Json::from(hs.pixel[1])])), ("world_pos", Json::arr(hs.world_pos.map(|v| Json::from(r4(v))))), ("score", Json::from(r3(hs.jump))), ("angle_deg", Json::from(r3(hs.angle_deg)))]));
            pins.push(CandidatePin { pixel_uv: px_uv(hs.pixel[0], hs.pixel[1], w, h), world_pos: hs.world_pos, provenance_handle: prov_handle_at(snap, hs.pixel[0], hs.pixel[1]), defect_class: "surface_or_baked_stripe".into(), note: format!("{src} stripe jump={:.2} angle={:.1}deg", hs.jump, hs.angle_deg) });
        }
    }
    pins.truncate(MAX_AUTO_PINS);
    let metrics = Json::obj([
        ("geo_continuity", geo_rep.to_json()),
        ("baked_ao_stripe_score", Json::from(r4(ao_scan.stripe_score))),
        ("baked_ao_max_jump", Json::from(r3(ao_scan.max_jump))),
        ("baked_ao_max_contrast", Json::from(r4(ao_scan.max_contrast))),
        ("baked_ao_dominant_angle_deg", Json::from(r3(ao_scan.dominant_angle_deg))),
        ("normal_map_delta_stripe_score", Json::from(r4(nrm_scan.as_ref().map_or(0.0, |s| s.stripe_score)))),
        ("normal_map_delta_checked", Json::Bool(nrm_scan.is_some())),
        ("combined_stripe_hotspots", Json::Arr(combined)),
    ]);
    finish(&req.preset, metrics, failures, pins)
}

struct ScalarHotspot { pixel: [u32; 2], world_pos: [f32; 3], jump: f32, angle_deg: f32 }
struct ScalarStripeScan { stripe_score: f32, max_jump: f32, max_contrast: f32, band_ratio: f32, dominant_angle_deg: f32, failed: bool, hotspots: Vec<ScalarHotspot> }

#[allow(clippy::too_many_arguments)]
fn scan_scalar_stripes(
    w: u32, h: u32, field: &[f32], gn: &[u8], depth: &[f32], draw_ids: &[u32], allowed_ids: Option<&[u32]>, inv_vp: &Mat4,
    roi: Option<[u32; 4]>, band: Option<(f32, f32)>, eps: f32, min_contrast: f32,
) -> ScalarStripeScan {
    let ((rx0, ry0, rx1, ry1), wu, n_px) = (clamp_roi(w, h, roi), w as usize, (w as usize).saturating_mul(h as usize));
    if rx0 >= rx1 || ry0 >= ry1 || field.len() < n_px || gn.len() < n_px.saturating_mul(4) || depth.len() < n_px || draw_ids.len() < n_px {
        return ScalarStripeScan { stripe_score: 0.0, max_jump: 0.0, max_contrast: 0.0, band_ratio: 0.0, dominant_angle_deg: 0.0, failed: false, hotspots: Vec::new() };
    }
    let ((bx0, by0), (bx1, by1)) = ((rx0.saturating_sub(10), ry0.saturating_sub(10)), (rx1.saturating_add(10).min(w), ry1.saturating_add(10).min(h)));
    let (bw, bh) = ((bx1 - bx0) as usize, (by1 - by0) as usize);
    let (mut interior, mut grad, mut orient, mut wpos) = (vec![false; bw * bh], vec![0.0f32; bw * bh], vec![0.0f32; bw * bh], vec![[0.0f32; 3]; bw * bh]);
    // Exclude Pass-2 BLENDED translucent hair/brow fringe (`0.11 < alpha < cutoff`) that paints
    // onto opaque pixels within 6 px of any excluded translucent draw without overwriting `draw_ids`.
    let mut near_excl = vec![false; bw * bh];
    if let Some(ids) = allowed_ids {
        for ly in 0..bh {
            let py = by0 as usize + ly;
            for lx in 0..bw {
                let d = draw_ids[py * wu + bx0 as usize + lx];
                if d != 0 && !ids.contains(&d) {
                    let (y0, y1) = (ly.saturating_sub(6), (ly + 6).min(bh - 1));
                    let (x0, x1) = (lx.saturating_sub(6), (lx + 6).min(bw - 1));
                    for ny in y0..=y1 { for nx in x0..=x1 { near_excl[ny * bw + nx] = true; } }
                }
            }
        }
    }
    for ly in 1..bh.saturating_sub(1) {
        let py = by0 + ly as u32;
        for lx in 1..bw.saturating_sub(1) {
            if near_excl[ly * bw + lx] { continue; }
            let (px, gi) = (bx0 + lx as u32, py as usize * wu + (bx0 + lx as u32) as usize);
            let (did, d) = (draw_ids[gi], depth[gi]);
            if did == 0 || !d.is_finite() || d <= 1e-6 || d > 1.0 { continue; }
            if allowed_ids.is_some_and(|ids| !ids.contains(&did)) { continue; }
            if [gi - 1, gi + 1, gi - wu, gi + wu].iter().any(|&ni| draw_ids[ni] != did || depth[ni] <= 1e-6) { continue; }
            let Some(p0) = unproject_reversed_z(px, py, w, h, d, inv_vp) else { continue };
            let n0 = decode_norm(gn, gi);
            let (mut dists, mut poff, mut ok_n) = ([0.0f32; 4], [0.0f32; 4], true);
            for (k, &(nx, ny, ni)) in [(px - 1, py, gi - 1), (px + 1, py, gi + 1), (px, py - 1, gi - wu), (px, py + 1, gi + wu)].iter().enumerate() {
                let Some(pn) = unproject_reversed_z(nx, ny, w, h, depth[ni], inv_vp) else { ok_n = false; break; };
                let dp = pn - p0;
                dists[k] = dp.length();
                poff[k] = (dp.x * n0[0] + dp.y * n0[1] + dp.z * n0[2]).abs();
            }
            if !ok_n { continue; }
            let mut ds = dists; ds.sort_by(f32::total_cmp);
            let med_d = 0.5 * (ds[1] + ds[2]);
            let (max_d, max_p) = (0.008f32.max(3.0 * med_d), 0.008f32.max(0.5 * med_d));
            if (0..4).any(|k| dists[k] > max_d || poff[k] > max_p) { continue; }
            let bi = ly * bw + lx;
            interior[bi] = true; wpos[bi] = [p0.x, p0.y, p0.z];
            let (gx, gy) = (0.5 * (field[gi + 1] - field[gi - 1]), 0.5 * (field[gi + wu] - field[gi - wu]));
            grad[bi] = (gx * gx + gy * gy).sqrt();
            if grad[bi] > 1e-6 {
                let mut deg = (-gx).atan2(gy).to_degrees() % 180.0;
                if deg < 0.0 { deg += 180.0; }
                orient[bi] = if deg >= 180.0 { 0.0 } else { deg };
            }
        }
    }
    let (mut hist, mut max_jump, mut max_contrast, mut cands) = ([0.0f32; 36], 0.0f32, 0.0f32, Vec::new());
    for py in ry0..ry1 {
        let ly = (py - by0) as usize;
        for px in rx0..rx1 {
            let (lx, gi) = ((px - bx0) as usize, py as usize * wu + px as usize);
            let bi = ly * bw + lx;
            if !interior[bi] { continue; }
            let Some((bg_g, bg_f)) = coarse_ring_medians(lx, ly, bw, bh, bx0, by0, wu, &interior, &grad, field) else { continue };
            max_contrast = max_contrast.max((field[gi] - bg_f).abs());
            let jump = grad[bi] / (bg_g + eps);
            max_jump = max_jump.max(jump);
            let excess = (jump - 1.5).max(0.0);
            if excess > 0.0 && grad[bi] >= eps * 1.4 {
                hist[((orient[bi] / 5.0).floor() as usize).min(35)] += excess;
                cands.push((px, py, bi, jump, orient[bi]));
            }
        }
    }
    let total: f32 = hist.iter().copied().sum();
    let (best_b, best_w) = (0..36).map(|b| (b, hist[(b + 35) % 36] + hist[b] + hist[(b + 1) % 36])).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
    let lin = if total > 1e-6 { (best_w / total).clamp(0.0, 1.0) } else { 0.0 };
    let band_ratio = match band {
        Some((c, hw)) if total > 1e-6 => {
            let c0 = (c % 180.0 + 180.0) % 180.0;
            let sum: f32 = hist.iter().enumerate().filter(|(b, _)| { let d = (((*b as f32 + 0.5) * 5.0) - c0).abs() % 180.0; d.min(180.0 - d) <= hw.max(0.0) }).map(|(_, &v)| v).sum();
            (sum / total).clamp(0.0, 1.0)
        }
        _ => lin,
    };
    let failed = max_jump > STRIPE_JUMP_MIN && total > STRIPE_EXCESS_MIN && max_contrast >= min_contrast && band_ratio > STRIPE_BAND_LIMIT;
    cands.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.1.cmp(&b.1)).then(a.0.cmp(&b.0)));
    let mut hotspots: Vec<ScalarHotspot> = Vec::new();
    for (px, py, bi, jump, angle_deg) in cands {
        if hotspots.len() >= 3 { break; }
        if !hotspots.iter().any(|h| (h.pixel[0] as i64 - px as i64).pow(2) + (h.pixel[1] as i64 - py as i64).pow(2) < 36) {
            hotspots.push(ScalarHotspot { pixel: [px, py], world_pos: wpos[bi], jump, angle_deg });
        }
    }
    ScalarStripeScan { stripe_score: if total > STRIPE_EXCESS_MIN { band_ratio * (max_jump / 3.0).min(2.0) } else { 0.0 }, max_jump, max_contrast, band_ratio, dominant_angle_deg: (best_b as f32 + 0.5) * 5.0, failed, hotspots }
}

#[allow(clippy::too_many_arguments)]
fn coarse_ring_medians(lx: usize, ly: usize, bw: usize, bh: usize, bx0: u32, by0: u32, wu: usize, interior: &[bool], grad: &[f32], field: &[f32]) -> Option<(f32, f32)> {
    for rad in [8i32, 5, 3] {
        let diag = (rad * 7) / 10;
        let (mut gv, mut fv, mut n) = ([0.0f32; 8], [0.0f32; 8], 0usize);
        for (dx, dy) in [(rad, 0), (-rad, 0), (0, rad), (0, -rad), (diag, diag), (-diag, diag), (diag, -diag), (-diag, -diag)] {
            let (nx, ny) = (lx as i32 + dx, ly as i32 + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
                let ni = ny as usize * bw + nx as usize;
                if interior[ni] { gv[n] = grad[ni]; fv[n] = field[(by0 as usize + ny as usize) * wu + (bx0 as usize + nx as usize)]; n += 1; }
            }
        }
        if n >= 3 { gv[..n].sort_by(f32::total_cmp); fv[..n].sort_by(f32::total_cmp); return Some((gv[n / 2], fv[n / 2])); }
    }
    None
}

fn classify_fringe_draw_ids(snap: &StreamSnapshot, alb_pair: Option<(&[u8], &[u8])>, roi: Option<[u32; 4]>) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
    let cavity_ids = collect_ids(&snap.draw_provenances, is_cavity_prov);
    let mut target_set: BTreeSet<u32> = collect_ids(&snap.draw_provenances, is_translucent_prov).into_iter().collect();
    if let Some((alb, no_a)) = alb_pair {
        let ((x0, y0, x1, y1), wu, mut counts) = (clamp_roi(snap.width, snap.height, roi), snap.width as usize, BTreeMap::<u32, (u32, u32)>::new());
        for py in y0..y1 {
            for px in x0..x1 {
                let gi = py as usize * wu + px as usize;
                let did = snap.draw_ids.get(gi).copied().unwrap_or(0);
                if did == 0 || snap.depth.get(gi).copied().unwrap_or(0.0) <= 1e-6 { continue; }
                let e = counts.entry(did).or_insert((0, 0)); e.0 += 1;
                let o = gi * 4;
                if o + 2 < alb.len() && o + 2 < no_a.len() && (0..3).any(|k| alb[o + k].abs_diff(no_a[o + k]) > 8) { e.1 += 1; }
            }
        }
        for (did, (tot, diff)) in counts {
            if !cavity_ids.contains(&did) && diff >= 4 && u64::from(diff) * 5 >= u64::from(tot) { target_set.insert(did); }
        }
    }
    let host_ids: Vec<u32> = snap.draw_provenances.iter().filter(|p| !p.entity_path.is_empty())
        .map(|p| (p.draw_index + 1) as u32).filter(|d| !target_set.contains(d) && !cavity_ids.contains(d)).collect();
    (target_set.into_iter().collect(), host_ids, cavity_ids)
}

fn all_foreground_ids(snap: &StreamSnapshot, roi: Option<[u32; 4]>) -> Vec<u32> {
    let mut ids: BTreeSet<u32> = snap.draw_provenances.iter().filter(|p| !p.entity_path.is_empty()).map(|p| (p.draw_index + 1) as u32).collect();
    if ids.is_empty() {
        let (x0, y0, x1, y1) = clamp_roi(snap.width, snap.height, roi);
        for py in y0..y1 { for px in x0..x1 { let d = snap.draw_ids.get((py * snap.width + px) as usize).copied().unwrap_or(0); if d != 0 { ids.insert(d); } } }
    }
    ids.into_iter().collect()
}

fn is_translucent_prov(p: &DrawProvenance) -> bool {
    let (pn, mn) = (p.part_name.to_ascii_lowercase(), p.material_name.to_ascii_lowercase());
    ["hair", "beard", "mustache", "brow", "lash", "pilus", "crinis", "foliage", "leaf", "leaves", "frond", "fringe", "fur", "feather", "grass", "canopy", "glass", "alpha", "cards"].iter().any(|k| pn.contains(k) || mn.contains(k))
}
fn is_cavity_prov(p: &DrawProvenance) -> bool {
    let (pn, mn) = (p.part_name.to_ascii_lowercase(), p.material_name.to_ascii_lowercase());
    ["__specula_oral", "__specula_mouth_tongue", "__specula_teeth", "oral", "tongue", "cavity", "aperture"].iter().any(|k| pn.contains(k) || mn.contains(k))
}
fn decode_norm(buf: &[u8], i: usize) -> [f32; 3] {
    let o = i * 4;
    let (x, y, z) = (f32::from(buf[o]) / 255.0 * 2.0 - 1.0, f32::from(buf[o + 1]) / 255.0 * 2.0 - 1.0, f32::from(buf[o + 2]) / 255.0 * 2.0 - 1.0);
    let l = (x * x + y * y + z * z).sqrt();
    if l > 1e-6 && l.is_finite() { [x / l, y / l, z / l] } else { [0.0, 0.0, 1.0] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight::Camera;
    use crate::sight_vulkan_gate::run_stream_auto_audit;
    use specula_core::math::Vec3;
    use std::sync::Arc;

    fn mk_prov(idx: usize, part: &str, mat: &str) -> DrawProvenance {
        DrawProvenance { draw_index: idx, entity_id: 1, entity_path: "/subj".into(), part_idx: idx, part_name: part.into(), material_name: mat.into(), provenance_prefix: "recipe".into(), world_xform: Mat4::IDENTITY }
    }
    fn snap_base(w: u32, h: u32, ids: Vec<u32>, provs: Vec<DrawProvenance>) -> StreamSnapshot {
        let n = (w * h) as usize;
        StreamSnapshot { seq: 1, world_revision: 1, tick: 1, state_hash: 1, camera_version: 1, camera: Camera::new(Vec3::new(0.0, 1.5, 1.5), Vec3::new(0.0, 1.5, 0.0), 40.0), width: w, height: h, pbr_rgba: Arc::new(vec![150; n * 4]), draw_ids: Arc::new(ids), depth: Arc::new(vec![0.25; n]), draw_provenances: Arc::new(provs), aovs: BTreeMap::new(), numbers: Json::Null, nodes: Json::Null }
    }

    #[test]
    fn stripe_audit_catches_baked_ao_and_normal_delta_stripes_with_smooth_geo() {
        let ((w, h), n) = ((64u32, 64u32), 64 * 64);
        let mut snap = snap_base(w, h, vec![1u32; n], vec![mk_prov(0, "body", "matte")]);
        let flat_n = [128u8, 128, 255, 255].repeat(n);
        let mut orm = [220u8, 140, 0, 255].repeat(n);
        snap.aovs.insert("geo_normals".into(), Arc::new(flat_n.clone()));
        snap.aovs.insert("orm".into(), Arc::new(orm.clone()));
        let req = AutoAuditRequest { preset: "stripe_audit".into(), roi: Some([8, 8, 48, 48]), forbidden_angle_band_deg: Some([90.0, 18.0]), auto_pin: true, ..Default::default() };
        assert_eq!(run_stream_auto_audit(&snap, &req).missing_channel.as_deref(), Some("normals"), "stripe_audit must require normals AOV");
        snap.aovs.insert("normals".into(), Arc::new(flat_n.clone()));
        assert!(run_stream_auto_audit(&snap, &req).passed);
        for y in 12..52 { for x in 24..40 { let d = (x as f32 - 32.0) / 2.5; orm[((y * w + x) * 4) as usize] = (220.0 - 24.0 * (-0.5 * d * d).exp()).round() as u8; } }
        snap.aovs.insert("orm".into(), Arc::new(orm));
        let bad = run_stream_auto_audit(&snap, &req);
        assert!(!bad.passed && bad.candidate_pins.iter().any(|p| p.defect_class == "surface_or_baked_stripe"));

        // Now reset AO flat and inject a vertical baked normal-map stripe while geo stays flat.
        snap.aovs.insert("orm".into(), Arc::new([220u8, 140, 0, 255].repeat(n)));
        let mut nrm = flat_n;
        for y in 12..52 { for x in 26..38 { let d = (x as f32 - 32.0) / 2.0; nrm[((y * w + x) * 4) as usize] = (128.0 + 60.0 * (-0.5 * d * d).exp()).round() as u8; } }
        snap.aovs.insert("normals".into(), Arc::new(nrm));
        let bad_n = run_stream_auto_audit(&snap, &req);
        assert!(!bad_n.passed && bad_n.metrics.get("normal_map_delta_checked").and_then(Json::as_bool) == Some(true));
    }

    #[test]
    fn stripe_audit_excludes_translucent_brow_cards_while_catching_opaque_ao_stripes() {
        let ((w, h), n) = ((64u32, 64u32), 64 * 64);
        let mut ids = vec![1u32; n];
        for y in 0..28 { for x in 32..64 { ids[(y * w + x) as usize] = 2; } }
        let mut snap = snap_base(w, h, ids, vec![mk_prov(0, "body", "skin_warrior"), mk_prov(1, "__pilus_cards_brows", "hair_dark")]);
        let flat_n = [128u8, 128, 255, 255].repeat(n);
        let mut orm = [220u8, 140, 0, 255].repeat(n);
        let mut nrm = flat_n.clone();
        for y in 4..26 { for x in 38..56 { let d = (x as f32 - 47.0) / 2.0; let g = (-0.5 * d * d).exp(); orm[((y * w + x) * 4) as usize] = (220.0 - 65.0 * g).round() as u8; nrm[((y * w + x) * 4) as usize] = (128.0 + 70.0 * g).round() as u8; } }
        // Simulate Pass-2 BLENDED brow-fringe halo bleeding 4 px past `did == 2` onto `did == 1`.
        for y in 28..32 { for x in 38..56 { let d = (x as f32 - 47.0) / 2.0; let g = (-0.5 * d * d).exp(); orm[((y * w + x) * 4) as usize] = (220.0 - 30.0 * g).round() as u8; } }
        snap.aovs.insert("geo_normals".into(), Arc::new(flat_n));
        snap.aovs.insert("normals".into(), Arc::new(nrm));
        snap.aovs.insert("orm".into(), Arc::new(orm.clone()));
        let req = AutoAuditRequest { preset: "stripe_audit".into(), roi: Some([8, 8, 48, 48]), forbidden_angle_band_deg: Some([90.0, 20.0]), auto_pin: true, ..Default::default() };
        let clean = run_stream_auto_audit(&snap, &req);
        assert!(clean.passed && clean.metrics.get("baked_ao_max_contrast").and_then(Json::as_f64).unwrap_or(1.0) < 0.05, "brow cards must not false-positive: {:?}", clean.failures);
        for y in 16..54 { for x in 12..26 { let d = (x as f32 - 19.0) / 2.0; orm[((y * w + x) * 4) as usize] = (220.0 - 30.0 * (-0.5 * d * d).exp()).round() as u8; } }
        snap.aovs.insert("orm".into(), Arc::new(orm));
        let bad = run_stream_auto_audit(&snap, &req);
        assert!(!bad.passed && bad.candidate_pins.iter().any(|p| p.defect_class == "surface_or_baked_stripe"));
    }

    #[test]
    fn v6_presets_report_missing_channel_and_fail_closed_on_empty_scene() {
        let ((w, h), n) = ((32u32, 32u32), 32 * 32);
        let mut snap = snap_base(w, h, vec![0; n], vec![mk_prov(0, "foliage_cards", "alpha_leaf")]);
        assert_eq!(run_stream_auto_audit(&snap, &AutoAuditRequest { preset: "translucent_fringe".into(), ..Default::default() }).missing_channel.as_deref(), Some("albedo"));
        snap.aovs.insert("albedo".into(), Arc::new([120, 140, 100, 255].repeat(n)));
        snap.aovs.insert("albedo_no_alpha".into(), Arc::new([120, 140, 100, 255].repeat(n)));
        snap.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
        snap.aovs.insert("normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
        snap.aovs.insert("orm".into(), Arc::new([220, 140, 0, 255].repeat(n)));
        for p in ["translucent_fringe", "loop_buckling", "silhouette_smoothness", "stripe_audit"] {
            let r = run_stream_auto_audit(&snap, &AutoAuditRequest { preset: p.into(), auto_pin: true, ..Default::default() });
            assert!(!r.passed && r.failures.iter().any(|f| f.contains("insufficient_subject_coverage")), "{p}: {:?}", r.failures);
        }
    }
}
