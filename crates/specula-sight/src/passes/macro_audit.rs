//! 4× Macro Close-Up Framing Helpers, Pixel/3D Audits & 2×2 Sheet Compositor (`macro_audit`).
//!
//! Tight 512×512 macro camera framers and strict Phase 6D audits for eyes, mouth/teeth,
//! hairline/brows, and hand/knuckles, plus `compose_macro_quad_sheet` (`dmath`, `BTreeMap` only).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::{bounds_of_positions, point_triangle_distance_sq, resolve_socket_world};
use crate::passes::camera_framing::frame_target_camera;
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};
use crate::raster::{Camera, Canvas, Projection, Rgba8};

const BG: Rgba8 = [14, 16, 22, 255]; const DIVIDER: Rgba8 = [74, 84, 102, 255]; const BADGE_BG: Rgba8 = [10, 12, 18, 222];
const PASS_FG: Rgba8 = [112, 240, 152, 255]; const FAIL_FG: Rgba8 = [255, 118, 104, 255]; const TITLE_FG: Rgba8 = [240, 245, 252, 255];

/// Bundle of all 4 tight macro cameras (`eye`, `mouth`, `hairline`, `hand`).
#[derive(Clone, Copy, Debug)]
pub struct MacroCameraRig { pub eye: Camera, pub mouth: Camera, pub hairline: Camera, pub hand: Camera }

/// Four rendered RGBA8 macro close-up frames (`width × height`, typically `512×512` each).
#[derive(Clone, Copy, Debug)]
pub struct MacroQuadFrames<'a> { pub width: u32, pub height: u32, pub eye_rgba: &'a [u8], pub mouth_rgba: &'a [u8], pub hairline_rgba: &'a [u8], pub hand_rgba: &'a [u8] }

/// Phase 6D Eye macro audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EyeMacroReport { pub corneal_catchlight_peak: f32, pub upper_lid_shadow_drop: f32, pub tear_line_spec_luma: f32, pub limbal_ring_contrast: f32, pub eyelid_cornea_gap_mm: f32, pub passed: bool }
impl EyeMacroReport { pub fn to_json(&self) -> Json { Json::obj([("corneal_catchlight_peak", Json::from(rn(self.corneal_catchlight_peak, 100.0))), ("upper_lid_shadow_drop", Json::from(rn(self.upper_lid_shadow_drop, 10000.0))), ("tear_line_spec_luma", Json::from(rn(self.tear_line_spec_luma, 100.0))), ("limbal_ring_contrast", Json::from(rn(self.limbal_ring_contrast, 10000.0))), ("eyelid_cornea_gap_mm", Json::from(rn(self.eyelid_cornea_gap_mm, 100.0))), ("passed", Json::from(self.passed))]) } }

/// Phase 6D Mouth & Teeth macro audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MouthTeethMacroReport { pub rest_lip_cavity_leak_px: u32, pub visible_tooth_crowns: u32, pub gingiva_contrast: f32, pub oral_interior_darkness: f32, pub passed: bool }
impl MouthTeethMacroReport { pub fn to_json(&self) -> Json { Json::obj([("rest_lip_cavity_leak_px", Json::from(self.rest_lip_cavity_leak_px)), ("visible_tooth_crowns", Json::from(self.visible_tooth_crowns)), ("gingiva_contrast", Json::from(rn(self.gingiva_contrast, 10000.0))), ("oral_interior_darkness", Json::from(rn(self.oral_interior_darkness, 10000.0))), ("passed", Json::from(self.passed))]) } }

/// Phase 6D Hairline & Brow macro audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HairlineBrowMacroReport { pub hairline_alpha_ramp_px: f32, pub silhouette_spike_count: u32, pub brow_root_max_float_mm: f32, pub passed: bool }
impl HairlineBrowMacroReport { pub fn to_json(&self) -> Json { Json::obj([("hairline_alpha_ramp_px", Json::from(rn(self.hairline_alpha_ramp_px, 100.0))), ("silhouette_spike_count", Json::from(self.silhouette_spike_count)), ("brow_root_max_float_mm", Json::from(rn(self.brow_root_max_float_mm, 100.0))), ("passed", Json::from(self.passed))]) } }

/// Phase 6D Hand & Knuckle macro audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandKnuckleMacroReport { pub knuckle_arch_monotonic: bool, pub dorsal_tendon_contrast: f32, pub thumb_web_seam_dark_ratio: f32, pub passed: bool }
impl HandKnuckleMacroReport { pub fn to_json(&self) -> Json { Json::obj([("knuckle_arch_monotonic", Json::from(self.knuckle_arch_monotonic)), ("dorsal_tendon_contrast", Json::from(rn(self.dorsal_tendon_contrast, 10000.0))), ("thumb_web_seam_dark_ratio", Json::from(rn(self.thumb_web_seam_dark_ratio, 10000.0))), ("passed", Json::from(self.passed))]) } }

/// Combined 4× macro audit suite summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MacroAuditSuite { pub eye: EyeMacroReport, pub mouth_teeth: MouthTeethMacroReport, pub hairline_brow: HairlineBrowMacroReport, pub hand_knuckle: HandKnuckleMacroReport, pub all_passed: bool }
impl MacroAuditSuite {
    pub fn new(eye: EyeMacroReport, mouth_teeth: MouthTeethMacroReport, hairline_brow: HairlineBrowMacroReport, hand_knuckle: HandKnuckleMacroReport) -> Self { Self { all_passed: eye.passed && mouth_teeth.passed && hairline_brow.passed && hand_knuckle.passed, eye, mouth_teeth, hairline_brow, hand_knuckle } }
    pub fn to_json(&self) -> Json { Json::obj([("eye", self.eye.to_json()), ("mouth_teeth", self.mouth_teeth.to_json()), ("hairline_brow", self.hairline_brow.to_json()), ("hand_knuckle", self.hand_knuckle.to_json()), ("all_passed", Json::from(self.all_passed))]) }
}

/// Frames a tight macro camera on one eye (`side`: `"l"` or `"r"`).
pub fn frame_eye_macro_camera(asset: &AssetIR, posed_pos: &[[f32; 3]], side: &str) -> Camera {
    let (s, lm) = (norm_side(side), socket_map(asset));
    let tgt = lm.get(&format!("head.eye_{s}.pupil")).or_else(|| lm.get(&format!("head.eye_{s}.center"))).copied().unwrap_or_else(|| bounds_of_positions(posed_pos).2);
    let dir = math3::normalize([if s == "l" { 0.12 } else { -0.12 }, 0.04, 1.0]);
    Camera::look_at(math3::add(tgt, math3::scale(dir, 0.19)), tgt, [0.0, 1.0, 0.0], Projection::Perspective { fov_y_deg: 22.0, near: 0.02, far: 2.0 })
}

/// Frames a tight macro camera centered on the lips & anterior teeth.
pub fn frame_mouth_teeth_macro_camera(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> Camera {
    let lm = socket_map(asset);
    let tgt = lm.get("head.mouth.stomion").copied()
        .or_else(|| lm.get("head.mouth.corner_l").zip(lm.get("head.mouth.corner_r")).map(|(&a, &b)| math3::scale(math3::add(a, b), 0.5)))
        .unwrap_or_else(|| bounds_of_positions(posed_pos).2);
    Camera::look_at(math3::add(tgt, [0.015, -0.005, 0.24]), tgt, [0.0, 1.0, 0.0], Projection::Perspective { fov_y_deg: 22.0, near: 0.02, far: 2.0 })
}

/// Frames a tight macro camera spanning brows, forehead, and frontal hairline.
pub fn frame_hairline_brow_macro_camera(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> Camera {
    let lm = socket_map(asset);
    let tgt = match (lm.get("head.face.glabella"), lm.get("head.hair.trichion")) {
        (Some(&g), Some(&t)) => math3::scale(math3::add(g, t), 0.5),
        (Some(&g), None) => [g[0], g[1] + 0.032, g[2]],
        _ => bounds_of_positions(posed_pos).2,
    };
    Camera::look_at(math3::add(tgt, [0.03, 0.02, 0.34]), tgt, [0.0, 1.0, 0.0], Projection::Perspective { fov_y_deg: 24.0, near: 0.02, far: 2.5 })
}

/// Frames an unobstructed dorsal macro camera over the knuckles & thumb-index web.
pub fn frame_hand_knuckle_macro_camera(asset: &AssetIR, posed_pos: &[[f32; 3]], side: &str) -> Camera {
    let s = norm_side(side);
    let tgt = asset.skeleton.as_ref().and_then(|skel| {
        let (w, mut sum, mut n) = (skel.world_transforms(), [0.0f32; 3], 0.0f32);
        for name in [format!("hand_{s}"), format!("index_1_{s}"), format!("middle_1_{s}"), format!("thumb_2_{s}")] {
            if let Some(i) = skel.find(&name) { sum = math3::add(sum, w[i].t); n += 1.0; }
        }
        (n > 0.0).then(|| math3::scale(sum, 1.0 / n))
    }).unwrap_or_else(|| bounds_of_positions(posed_pos).2);
    let f = frame_target_camera(asset, posed_pos, tgt, 0.065, [if s == "r" { -0.35 } else { 0.35 }, 0.45, 0.82], 24.0, 0.65);
    Camera::look_at(f.eye, f.target, [0.0, 1.0, 0.0], Projection::Perspective { fov_y_deg: f.fov_y_deg, near: 0.02, far: 2.5 })
}

/// Convenience constructor framing all 4 macro cameras deterministically.
pub fn frame_all_macro_cameras(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> MacroCameraRig {
    MacroCameraRig { eye: frame_eye_macro_camera(asset, posed_pos, "l"), mouth: frame_mouth_teeth_macro_camera(asset, posed_pos), hairline: frame_hairline_brow_macro_camera(asset, posed_pos), hand: frame_hand_knuckle_macro_camera(asset, posed_pos, "r") }
}

/// Audits a tight eye macro frame (`512×512`) and 3D inner eyelid-margin to cornea air gap.
pub fn audit_eye_macro(asset: &AssetIR, posed_pos: &[[f32; 3]], rgba: &[u8], width: u32, height: u32, camera: &Camera, side: &str) -> EyeMacroReport {
    let (s, lm, w, h) = (norm_side(side), socket_map(asset), width as usize, height as usize);
    let gap_mm = measure_eyelid_cornea_gap_mm(asset, posed_pos, &lm, s);
    if w < 8 || h < 8 || rgba.len() < w * h * 4 { return EyeMacroReport { eyelid_cornea_gap_mm: gap_mm, ..EyeMacroReport::default() }; }
    let (x0, x1, y0, y1) = eye_roi_bounds(&lm, s, width, height, camera);
    let (cx, cy, rx, ry) = (0.5 * (x0 + x1) as f32, 0.5 * (y0 + y1) as f32, (0.5 * (x1 - x0) as f32).max(2.0), (0.5 * (y1 - y0) as f32).max(2.0));
    let (upper_cut, tear_y0) = (y0 + ((y1.saturating_sub(y0)) * 25 / 100).max(1), y1.saturating_sub(((y1.saturating_sub(y0)) * 14 / 100).max(2)));
    let (mut tear_l, mut up, mut lo) = (Vec::new(), (0.0f64, 0u32), (0.0f64, 0u32));
    for y in y0..=y1 { let ny = (y as f32 - cy) / ry; for x in x0..=x1 {
        let nx = (x as f32 - cx) / rx; if nx * nx + ny * ny > 1.0 { continue; }
        let l = luma(sample_rgb(rgba, w, x, y));
        if y >= tear_y0 && nx.abs() <= 0.78 { tear_l.push(l); }
        if y <= upper_cut { up.0 += f64::from(l); up.1 += 1; } else { lo.0 += f64::from(l); lo.1 += 1; }
    }}
    tear_l.sort_by(f32::total_cmp);
    let tear_spec = percentile(&tear_l, 0.95);
    let shadow_drop = if up.1 > 0 && lo.1 > 0 { let (u, l) = (up.0 / f64::from(up.1), lo.0 / f64::from(lo.1)); if l > 1.0 { ((l - u) / l).clamp(-1.0, 1.0) as f32 } else { 0.0 } } else { 0.0 };
    let pupil_hint = lm.get(&format!("head.eye_{s}.pupil")).and_then(|&p| camera.project(p, width, height)).filter(|sp| (x0..=x1).contains(&(dmath::round(sp.x) as usize)) && (y0..=y1).contains(&(dmath::round(sp.y) as usize))).map(|sp| (sp.x, sp.y));
    let (limbal, peak, iris_mean) = analyze_iris_and_cornea(rgba, w, h, (x0, x1, y0, y1), upper_cut, (cx, cy, rx, ry), pupil_hint);
    let catchlight_ok = (peak >= 180.0 && peak >= iris_mean + 60.0) || (peak >= 120.0 && peak >= iris_mean + 80.0);
    EyeMacroReport { corneal_catchlight_peak: peak, upper_lid_shadow_drop: shadow_drop, tear_line_spec_luma: tear_spec, limbal_ring_contrast: limbal, eyelid_cornea_gap_mm: gap_mm, passed: catchlight_ok && shadow_drop >= 0.20 && tear_spec >= 110.0 && limbal >= 0.15 && gap_mm <= 0.6 }
}

/// Locates the pupil/iris center, computes a catchlight-immune per-radius **median** radial
/// profile for limbal ring contrast, and samples `corneal_catchlight_peak` + background
/// `iris_mean` strictly inside the iris/cornea dome (never outer white sclera).
fn analyze_iris_and_cornea(rgba: &[u8], w: usize, h: usize, roi: (usize, usize, usize, usize), y_top: usize, ell: (f32, f32, f32, f32), pupil_hint: Option<(f32, f32)>) -> (f32, f32, f32) {
    let ((x0, x1, y0, y1), (cx, cy, rx, ry)) = (roi, ell);
    let fallback = |ix: f32, iy: f32, cr: f32| -> (f32, f32, f32) { let (pk, im) = sample_cornea_peak(rgba, w, h, (x0, x1, y0, y1), (ix, iy), cr, false); (0.0, pk, im) };
    let (icx, icy) = if let Some(p) = pupil_hint { p } else {
        let mut core_pts = Vec::new();
        for y in (y_top + 1)..=y1 { let ny = (y as f32 - cy) / ry; for x in x0..=x1 { let nx = (x as f32 - cx) / rx; if nx.abs() <= 0.28 && ny.abs() <= 0.55 { core_pts.push((luma(sample_rgb(rgba, w, x, y)), x as f32, y as f32)); } } }
        if core_pts.len() < 16 { return fallback(cx, cy, (ry * 0.55).min(rx * 0.40).max(2.0)); }
        core_pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let p_cut = (core_pts[0].0 + 12.0).max(core_pts[(core_pts.len() / 15).max(3)].0).min(38.0);
        let (mut px_s, mut py_s, mut pn) = (0.0f64, 0.0f64, 0u32);
        for &(l, x, y) in &core_pts { if l <= p_cut { px_s += f64::from(x); py_s += f64::from(y); pn += 1; } }
        if pn == 0 { return fallback(cx, cy, (ry * 0.55).min(rx * 0.40).max(2.0)); }
        ((px_s / f64::from(pn)) as f32, (py_s / f64::from(pn)) as f32)
    };
    let r_max = (dmath::ceil(rx * 1.1) as usize).clamp(8, 256);
    let mut bins: Vec<Vec<f32>> = vec![Vec::new(); r_max + 1];
    for y in (y_top + 1)..=y1 { let ny = (y as f32 - cy) / ry; for x in x0..=x1 {
        let nx = (x as f32 - cx) / rx; if nx * nx + ny * ny > 1.0 { continue; }
        let (dx, dy) = (x as f32 - icx, y as f32 - icy);
        let (r, rgb) = ((dx * dx + dy * dy).sqrt(), sample_rgb(rgba, w, x, y));
        let l = luma(rgb);
        if dy < -0.22 * r || (l > 110.0 && saturation(rgb) < 0.22 && r < ry * 0.85) { continue; }
        let ri = dmath::round(r) as usize; if ri <= r_max { bins[ri].push(l); }
    }}
    let raw: Vec<(usize, f32)> = (1..=r_max).filter_map(|r| { let b = &mut bins[r]; if b.len() < 3 { return None; } b.sort_by(f32::total_cmp); Some((r, b[b.len() / 2])) }).collect();
    if raw.len() < 8 { return fallback(icx, icy, (ry * 0.55).min(rx * 0.40).max(2.0)); }
    let prof: Vec<(usize, f32)> = (0..raw.len()).map(|i| (raw[i].0, if i == 0 || i + 1 == raw.len() { raw[i].1 } else { 0.25 * raw[i - 1].1 + 0.5 * raw[i].1 + 0.25 * raw[i + 1].1 })).collect();
    let (lo_v, hi_v) = prof.iter().fold((f32::INFINITY, 0.0f32), |(a, b), &(_, v)| (a.min(v), b.max(v)));
    let s_idx = if hi_v >= 115.0 && hi_v - lo_v >= 30.0 { prof.iter().position(|&(_, v)| v >= lo_v + 0.58 * (hi_v - lo_v)) } else { None };
    let Some(s_idx) = s_idx.filter(|&i| i >= 4) else { return fallback(icx, icy, (ry * 0.55).min(rx * 0.40).max(2.0)) };
    let sc_end = (s_idx + 12).min(prof.len());
    let sc_mean = prof[s_idx..sc_end].iter().map(|&(_, v)| v).sum::<f32>() / (sc_end - s_idx) as f32;
    let (mut best, mut limbal_r) = (0.0f32, prof[s_idx].0.saturating_sub(2));
    for st_i in 1..(s_idx - 1) {
        if prof[st_i].1 <= lo_v + 8.0 { continue; }
        let (li_r, li_v) = prof[(st_i + 1)..=s_idx].iter().copied().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(prof[s_idx]);
        let score = ((prof[st_i].1 - li_v).max(0.0) / prof[st_i].1.max(1.0)).min((sc_mean - li_v).max(0.0) / sc_mean.max(1.0));
        if score > best { best = score; limbal_r = li_r; }
    }
    let cornea_r = ((limbal_r as f32) * 0.94).min(prof[s_idx].0 as f32 - 2.5).max(3.0);
    let (peak, iris_mean) = sample_cornea_peak(rgba, w, h, (x0, x1, y0, y1), (icx, icy), cornea_r, true);
    (best.clamp(0.0, 1.0), peak, iris_mean)
}

fn sample_cornea_peak(rgba: &[u8], w: usize, h: usize, roi: (usize, usize, usize, usize), ctr: (f32, f32), cornea_r: f32, guard_sclera: bool) -> (f32, f32) {
    let ((x0, x1, y0, y1), (icx, icy), mut vals) = (roi, ctr, Vec::new());
    for y in y0..=y1 { let dy = y as f32 - icy; if dy.abs() > cornea_r { continue; } for x in x0..=x1 {
        let (dx, r) = (x as f32 - icx, ((x as f32 - icx) * (x as f32 - icx) + dy * dy).sqrt());
        if r > cornea_r { continue; }
        if guard_sclera && r > cornea_r * 0.78 && r > 1.0 {
            let (ox, oy) = (dmath::round(x as f32 + dx / r * 4.0).clamp(0.0, (w - 1) as f32) as usize, dmath::round(y as f32 + dy / r * 4.0).clamp(0.0, (h - 1) as f32) as usize);
            if luma(sample_rgb(rgba, w, ox, oy)) >= 165.0 { continue; }
        }
        vals.push(luma(sample_rgb(rgba, w, x, y)));
    }}
    if vals.is_empty() { return (0.0, 0.0); }
    vals.sort_by(f32::total_cmp);
    let bg_n = (vals.len() * 85 / 100).max(1);
    (vals[vals.len() - 1], (vals[..bg_n].iter().map(|&v| f64::from(v)).sum::<f64>() / bg_n as f64) as f32)
}

/// Audits a tight mouth & teeth macro frame (`is_rest_closed` switches closed-lip vs open-teeth gate).
pub fn audit_mouth_teeth_macro(asset: &AssetIR, posed_pos: &[[f32; 3]], rgba: &[u8], width: u32, height: u32, camera: &Camera, is_rest_closed: bool) -> MouthTeethMacroReport {
    let (w, h) = (width as usize, height as usize);
    if w < 8 || h < 8 || rgba.len() < w * h * 4 { return MouthTeethMacroReport::default(); }
    let (x0, x1, y0, y1, y_stom) = mouth_roi_bounds(asset, posed_pos, width, height, camera, is_rest_closed);
    let (mw, by0, by1) = (x1.saturating_sub(x0).max(4), y_stom.saturating_sub(3).max(y0), (y_stom + 3).min(y1));
    let (ky0, ky1, mut leak_px) = (y_stom.saturating_sub(2).max(y0), (y_stom + 2).min(y1), 0u32);
    for x in (x0 + mw * 22 / 100)..=(x1.saturating_sub(mw * 22 / 100)) {
        let mut dark_run = 0u32;
        for y in by0..=by1 {
            let rgb = sample_rgb(rgba, w, x, y);
            let (l, sat) = (luma(rgb), saturation(rgb));
            if l < 18.0 { dark_run += 1; } else { if dark_run >= 3 { leak_px += dark_run; } dark_run = 0; }
            if (ky0..=ky1).contains(&y) && ((l > 165.0 && sat < 0.16) || (rgb[0] >= 70.0 && rgb[0] > rgb[1] * 3.5 && rgb[0] > rgb[2] * 3.5 && sat > 0.72 && l < 75.0)) { leak_px += 1; }
        }
        if dark_run >= 3 { leak_px += dark_run; }
    }
    let (mut row_enamel, mut en, mut dark_l) = (Vec::new(), (0.0f64, 0.0f64, 0u32), Vec::new());
    for y in y0..=y1 { let (mut rx0, mut rx1, mut cnt) = (usize::MAX, 0usize, 0usize); for x in x0..=x1 {
        let rgb = sample_rgb(rgba, w, x, y); let l = luma(rgb);
        if l >= 120.0 && saturation(rgb) <= 0.25 { en.0 += f64::from(l); en.1 += f64::from(redness(rgb)); en.2 += 1; rx0 = rx0.min(x); rx1 = rx1.max(x); cnt += 1; } else { dark_l.push(l); }
    } if cnt >= 4 { row_enamel.push((y, rx0, rx1)); } }
    // Isolate widest contiguous enamel arch band; widen +/-20% horizontally for shaded curved canines.
    let best_arch = find_widest_enamel_arch(&row_enamel);
    let (crowns, ex0, ex1, ey0, ey1) = if let Some((ay0, ay1, ax0, ax1)) = best_arch.filter(|&(a, b, c, d)| b >= a && d > c + 4) {
        let pad_x = ((ax1 - ax0) * 20 / 100).max(4);
        let (sx0, sx1) = (ax0.saturating_sub(pad_x).max(x0), (ax1 + pad_x).min(x1));
        let (my0, my1) = (ay0 + (ay1 - ay0) / 5, ay1.saturating_sub((ay1 - ay0) / 5).max(ay0 + (ay1 - ay0) / 5));
        let raw_p: Vec<f32> = (sx0..=sx1).map(|x| (my0..=my1).map(|y| luma(sample_rgb(rgba, w, x, y))).sum::<f32>() / (my1 - my0 + 1) as f32).collect();
        let prof: Vec<f32> = (0..raw_p.len()).map(|i| if i == 0 || i + 1 == raw_p.len() { raw_p[i] } else { 0.25 * raw_p[i - 1] + 0.5 * raw_p[i] + 0.25 * raw_p[i + 1] }).collect();
        (count_crown_peaks(&prof), sx0, sx1, ay0, ay1)
    } else { (0, 0, 0, 0, 0) };
    let mut gi = (0.0f64, 0.0f64, 0u32);
    if best_arch.is_some() { for y in ey0.saturating_sub(14).max(y0)..=(ey1 + 14).min(y1) { if (ey0..=ey1).contains(&y) { continue; } for x in ex0..=ex1 {
        let rgb = sample_rgb(rgba, w, x, y); let l = luma(rgb);
        if rgb[0] > rgb[1] + 10.0 && rgb[0] > rgb[2] + 8.0 && (50.0..=210.0).contains(&l) { gi.0 += f64::from(l); gi.1 += f64::from(redness(rgb)); gi.2 += 1; }
    }}}
    let gingiva_contrast = if en.2 > 0 && gi.2 > 0 { ((((en.0 / f64::from(en.2)) - (gi.0 / f64::from(gi.2))).abs() / 255.0) + ((gi.1 / f64::from(gi.2)) - (en.1 / f64::from(en.2))).max(0.0)).clamp(0.0, 1.0) as f32 } else { 0.0 };
    dark_l.sort_by(f32::total_cmp);
    let oral_dark = if dark_l.is_empty() { 0.0 } else { (1.0 - percentile(&dark_l, 0.10) / 255.0).clamp(0.0, 1.0) };
    MouthTeethMacroReport { rest_lip_cavity_leak_px: leak_px, visible_tooth_crowns: crowns, gingiva_contrast, oral_interior_darkness: oral_dark, passed: if is_rest_closed { leak_px == 0 } else { crowns >= 6 && gingiva_contrast >= 0.12 && oral_dark >= 0.60 } }
}

fn find_widest_enamel_arch(rows: &[(usize, usize, usize)]) -> Option<(usize, usize, usize, usize)> {
    let (mut best, mut best_score, mut i) = (None, 0usize, 0usize);
    while i < rows.len() {
        let (mut j, mut ax0, mut ax1) = (i, rows[i].1, rows[i].2);
        while j + 1 < rows.len() && rows[j + 1].0 <= rows[j].0 + 2 { j += 1; ax0 = ax0.min(rows[j].1); ax1 = ax1.max(rows[j].2); }
        let score = ax1.saturating_sub(ax0).saturating_mul((j - i + 1).min(40));
        if score > best_score { best_score = score; best = Some((rows[i].0, rows[j].0, ax0, ax1)); }
        i = j + 1;
    }
    best
}

/// Audits a tight hairline & brow macro frame + 3D brow-root flushness against skin.
pub fn audit_hairline_brow_macro(asset: &AssetIR, posed_pos: &[[f32; 3]], rgba: &[u8], width: u32, height: u32, camera: &Camera) -> HairlineBrowMacroReport {
    let (brow_float, w, h) = (measure_brow_root_max_float_mm(asset, posed_pos), width as usize, height as usize);
    if w < 8 || h < 8 || rgba.len() < w * h * 4 { return HairlineBrowMacroReport { brow_root_max_float_mm: brow_float, ..HairlineBrowMacroReport::default() }; }
    let (ramp_px, spikes) = (measure_hairline_ramp_px(&socket_map(asset), rgba, width, height, camera), count_silhouette_spikes(rgba, w, h));
    HairlineBrowMacroReport { hairline_alpha_ramp_px: ramp_px, silhouette_spike_count: spikes, brow_root_max_float_mm: brow_float, passed: ramp_px >= 12.0 && spikes == 0 && brow_float <= 3.0 }
}

/// Audits a tight hand & knuckle macro frame + 3D MCP knuckle arch profile.
pub fn audit_hand_knuckle_macro(asset: &AssetIR, _posed_pos: &[[f32; 3]], rgba: &[u8], width: u32, height: u32, _camera: &Camera, side: &str) -> HandKnuckleMacroReport {
    let (s, w, h) = (norm_side(side), width as usize, height as usize);
    let arch_ok = check_knuckle_arch_monotonic(asset, s, rgba, w, h);
    if w < 8 || h < 8 || rgba.len() < w * h * 4 { return HandKnuckleMacroReport { knuckle_arch_monotonic: arch_ok, ..HandKnuckleMacroReport::default() }; }
    let (bg, mut fg_l, mut mid_l, mut lower_l) = (corner_bg_rgb(rgba, w, h), Vec::new(), Vec::new(), Vec::new());
    for y in 0..h {
        let (mut xl, mut xr) = (None::<usize>, 0usize);
        for x in 0..w { let o = (y * w + x) * 4; if rgba[o + 3] >= 128 && rgb_dist([rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32], bg) >= 18.0 { if xl.is_none() { xl = Some(x); } xr = x; } }
        let Some(x0) = xl else { continue };
        for x in x0..=xr {
            let o = (y * w + x) * 4; if rgba[o + 3] < 128 { continue; }
            let l = luma([rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32]); fg_l.push(l);
            if (h * 25 / 100..=h * 75 / 100).contains(&y) && (w * 20 / 100..=w * 80 / 100).contains(&x) { mid_l.push(l); }
            if y >= h / 2 { lower_l.push(l); }
        }
    }
    fg_l.sort_by(f32::total_cmp); mid_l.sort_by(f32::total_cmp);
    let seam_cut = percentile(&fg_l, 0.50).max(1.0) * 0.35;
    let tendon = if mid_l.len() >= 16 { let m = mid_l.iter().map(|&v| f64::from(v)).sum::<f64>() as f32 / mid_l.len() as f32; ((percentile(&mid_l, 0.90) - percentile(&mid_l, 0.10)) / m.max(1.0)).clamp(0.0, 2.0) } else { 0.0 };
    let seam_ratio = if lower_l.is_empty() { 0.0 } else { lower_l.iter().filter(|&&l| l < seam_cut).count() as f32 / lower_l.len() as f32 };
    HandKnuckleMacroReport { knuckle_arch_monotonic: arch_ok, dorsal_tendon_contrast: tendon, thumb_web_seam_dark_ratio: seam_ratio, passed: arch_ok && tendon >= 0.08 && seam_ratio <= 0.05 }
}

/// Composes all 4 macro close-up frames into a labeled 2×2 PNG [`Canvas`].
pub fn compose_macro_quad_sheet(frames: &MacroQuadFrames<'_>, suite: Option<&MacroAuditSuite>, tile_size: u32) -> Canvas {
    let (ts, header_h) = (tile_size.clamp(64, 1024), 22u32);
    let (out_w, out_h) = (ts.saturating_mul(2), header_h.saturating_add(ts.saturating_mul(2)));
    let mut sheet = Canvas::new(out_w, out_h, BG);
    sheet.draw_text(8, 7, "4X MACRO CLOSE-UP AUDIT SHEET (2X2)", TITLE_FG, 1);
    sheet.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);
    let tiles = [("01 EYE MACRO", frames.eye_rgba, suite.map(|s| s.eye.passed)), ("02 MOUTH & TEETH", frames.mouth_rgba, suite.map(|s| s.mouth_teeth.passed)), ("03 HAIRLINE & BROW", frames.hairline_rgba, suite.map(|s| s.hairline_brow.passed)), ("04 HAND & KNUCKLES", frames.hand_rgba, suite.map(|s| s.hand_knuckle.passed))];
    for (idx, (label, buf, st)) in tiles.into_iter().enumerate() {
        let (ox, oy) = (((idx % 2) as u32) * ts, header_h + ((idx / 2) as u32) * ts);
        blit_scaled(&mut sheet, ox, oy, ts, ts, buf, frames.width, frames.height);
        let text = match st { Some(true) => format!("{label} [PASS]"), Some(false) => format!("{label} [FAIL]"), None => label.to_owned() };
        sheet.draw_label_badge(ox as i32 + 6, oy as i32 + 6, &text, match st { Some(true) => PASS_FG, Some(false) => FAIL_FG, None => TITLE_FG }, BADGE_BG);
    }
    sheet.draw_line_2d(ts as i32, header_h as i32, ts as i32, out_h as i32 - 1, DIVIDER);
    sheet.draw_line_2d(0, (header_h + ts) as i32, out_w as i32 - 1, (header_h + ts) as i32, DIVIDER);
    sheet
}

/// Measures exact inner eyelid-margin clearance (mm) to the eyeball/cornea surface triangles.
fn measure_eyelid_cornea_gap_mm(asset: &AssetIR, posed_pos: &[[f32; 3]], lm: &BTreeMap<String, [f32; 3]>, side: &str) -> f32 {
    if posed_pos.is_empty() || asset.geometry.submeshes.is_empty() { return 0.0; }
    let eye_ref = lm.get(&format!("head.eye_{side}.pupil")).or_else(|| lm.get(&format!("head.eye_{side}.center"))).copied();
    let (tris, side_sgn) = (asset.geometry.indices.as_chunks::<3>().0, if side == "l" { 1.0f32 } else { -1.0f32 });
    let (mut eye_tris, mut skin_ids, mut lid_ids) = (Vec::new(), Vec::new(), Vec::new());
    for sm in &asset.geometry.submeshes {
        let cls = classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        if cls != SemanticClass::Eye && cls != SemanticClass::Skin { continue; }
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len()));
        for &t in &tris[s..e] {
            let (Some(&p0), Some(&p1), Some(&p2)) = (posed_pos.get(t[0] as usize), posed_pos.get(t[1] as usize), posed_pos.get(t[2] as usize)) else { continue };
            if cls == SemanticClass::Eye { if eye_ref.is_none_or(|_| (p0[0] + p1[0] + p2[0]) * side_sgn >= -0.006) { eye_tris.push([p0, p1, p2]); } }
            else { for &vi in &t { if posed_pos.get(vi as usize).is_some_and(|&p| eye_ref.is_none_or(|c| math3::length(math3::sub(p, c)) <= 0.022)) { skin_ids.push(vi); } } }
        }
    }
    if eye_tris.is_empty() { return 0.0; }
    if let Some(prov) = &asset.provenance { for e in &prov.entries {
        if matches!(&e.handle, HandleKind::DrivenBy(h) if h.contains("eyelid_")) {
            for &(a, b) in &e.triangle_ranges { for &t in &tris[(a as usize).min(tris.len())..(b as usize).min(tris.len())] { for &vi in &t { if posed_pos.get(vi as usize).is_some_and(|&p| eye_ref.is_none_or(|_| p[0] * side_sgn >= -0.002)) { lid_ids.push(vi); } } } }
        }
    }}
    let query = if lid_ids.is_empty() { &mut skin_ids } else { &mut lid_ids };
    query.sort_unstable(); query.dedup();
    let mut gaps: Vec<f32> = query.iter().map(|&vi| eye_tris.iter().map(|&et| point_triangle_distance_sq(posed_pos[vi as usize], et[0], et[1], et[2])).fold(f32::INFINITY, f32::min).sqrt() * 1000.0).filter(|v| v.is_finite()).collect();
    gaps.sort_by(f32::total_cmp);
    let k = gaps.len().min(6);
    if k == 0 { 0.0 } else { gaps[..k].iter().sum::<f32>() / k as f32 }
}

/// Measures max per-card brow root float distance (mm) against unstrided AABB-filtered skin triangles.
fn measure_brow_root_max_float_mm(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> f32 {
    if posed_pos.is_empty() || asset.geometry.submeshes.is_empty() { return 0.0; }
    let (tris, mut brow_tris, mut skin_tris) = (asset.geometry.indices.as_chunks::<3>().0, Vec::new(), Vec::new());
    for sm in &asset.geometry.submeshes {
        let (sn, mn) = (sm.name.to_ascii_lowercase(), asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()).to_ascii_lowercase());
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len()));
        if (sn.contains("brow") || mn.contains("brow")) && !sn.contains("lash") { brow_tris.extend_from_slice(&tris[s..e]); }
        else if classify_semantic_submesh(&sm.name, &mn) == SemanticClass::Skin { skin_tris.extend_from_slice(&tris[s..e]); }
    }
    if brow_tris.is_empty() || skin_tris.is_empty() { return 0.0; }
    let (mut bmin, mut bmax, mut brow_v_set) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], BTreeMap::<u32, usize>::new());
    for &t in &brow_tris { for &vi in &t { if let Some(&p) = posed_pos.get(vi as usize) { bmin = math3::vmin(bmin, p); bmax = math3::vmax(bmax, p); let n = brow_v_set.len(); brow_v_set.entry(vi).or_insert(n); } } }
    let (lo, hi) = ([bmin[0] - 0.022, bmin[1] - 0.022, bmin[2] - 0.022], [bmax[0] + 0.022, bmax[1] + 0.022, bmax[2] + 0.022]);
    let near_skin: Vec<[[f32; 3]; 3]> = skin_tris.into_iter().filter_map(|t| {
        let (p0, p1, p2) = (*posed_pos.get(t[0] as usize)?, *posed_pos.get(t[1] as usize)?, *posed_pos.get(t[2] as usize)?);
        let (tlo, thi) = (math3::vmin(math3::vmin(p0, p1), p2), math3::vmax(math3::vmax(p0, p1), p2));
        (tlo[0] <= hi[0] && thi[0] >= lo[0] && tlo[1] <= hi[1] && thi[1] >= lo[1] && tlo[2] <= hi[2] && thi[2] >= lo[2]).then_some([p0, p1, p2])
    }).collect();
    if near_skin.is_empty() { return 0.0; }
    let mut parent: Vec<usize> = (0..brow_v_set.len()).collect();
    let find = |par: &mut [usize], mut x: usize| { while par[x] != x { par[x] = par[par[x]]; x = par[x]; } x };
    for &t in &brow_tris { if let (Some(&a), Some(&b), Some(&c)) = (brow_v_set.get(&t[0]), brow_v_set.get(&t[1]), brow_v_set.get(&t[2])) { let (ra, rb) = (find(&mut parent, a), find(&mut parent, b)); parent[rb] = ra; let (ra, rc) = (find(&mut parent, a), find(&mut parent, c)); parent[rc] = ra; } }
    let mut comp_min = BTreeMap::<usize, f32>::new();
    for (&vi, &li) in &brow_v_set {
        let d_mm = near_skin.iter().map(|&st| point_triangle_distance_sq(posed_pos[vi as usize], st[0], st[1], st[2])).fold(f32::INFINITY, f32::min).sqrt() * 1000.0;
        let slot = comp_min.entry(find(&mut parent, li)).or_insert(f32::INFINITY);
        if d_mm < *slot { *slot = d_mm; }
    }
    comp_min.values().copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max)
}

fn check_knuckle_arch_monotonic(asset: &AssetIR, side: &str, rgba: &[u8], w: usize, h: usize) -> bool {
    if let Some(skel) = &asset.skeleton {
        let (worlds, jp) = (skel.world_transforms(), |n: &str| skel.find(n));
        if let (Some(hw), Some(i), Some(m), Some(r), Some(p)) = (jp(&format!("hand_{side}")).or_else(|| jp(&format!("wrist_{side}"))), jp(&format!("index_1_{side}")), jp(&format!("middle_1_{side}")), jp(&format!("ring_1_{side}")), jp(&format!("pinky_1_{side}")).or_else(|| jp(&format!("little_1_{side}")))) {
            let (hp, axis) = (worlds[hw].t, math3::normalize(math3::sub(worlds[m].t, worlds[hw].t)));
            let proj = |j: usize| math3::dot(math3::sub(worlds[j].t, hp), axis);
            let (di, dm, dr, dp) = (proj(i), proj(m), proj(r), proj(p));
            return dm >= di - 0.002 && dm >= dr + 0.0005 && dr >= dp + 0.0005;
        }
    }
    if w < 8 || h < 8 || rgba.len() < w * h * 4 { return false; }
    let bg = corner_bg_rgb(rgba, w, h);
    let top_y: Vec<usize> = (0..w).map(|x| (0..h).find(|&y| { let o = (y * w + x) * 4; rgba[o + 3] >= 128 && rgb_dist([rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32], bg) >= 18.0 }).unwrap_or(h)).collect();
    let valid: Vec<usize> = (0..w).filter(|&x| top_y[x] < h).collect();
    if valid.len() < 8 { return false; }
    let (x0, x1) = (valid[0], valid[valid.len() - 1]);
    let span = (x1 - x0).max(4);
    top_y[x0 + span / 2] < top_y[x0 + span / 8].max(top_y[x1 - span / 8])
}

fn measure_hairline_ramp_px(lm: &BTreeMap<String, [f32; 3]>, rgba: &[u8], w: u32, h: u32, cam: &Camera) -> f32 {
    let (cx, hw, y_skin, y_hair) = match (lm.get("head.face.glabella").and_then(|&p| cam.project(p, w, h)), lm.get("head.hair.trichion").and_then(|&p| cam.project(p, w, h))) {
        (Some(pg), Some(pt)) => (pg.x, ((pg.y - pt.y).abs() * 0.55).max(8.0), pg.y, (pt.y - (pg.y - pt.y).abs() * 0.45).max(0.0)),
        _ => (0.5 * w as f32, 0.25 * w as f32, 0.72 * h as f32, 0.08 * h as f32),
    };
    let (wu, steps, mut sum, mut hits) = (w as usize, dmath::ceil((y_skin - y_hair).abs()).clamp(8.0, 512.0) as usize, 0.0f32, 0u32);
    for k in 0..9 {
        let x = dmath::round(cx + ((k as f32 / 8.0) * 2.0 - 1.0) * hw).clamp(0.0, (w - 1) as f32) as usize;
        let (sx0, sx1) = (x.saturating_sub(6), (x + 6).min(wu - 1));
        let inv_n = 1.0 / (sx1 - sx0 + 1) as f32;
        let line: Vec<f32> = (0..=steps).map(|s| {
            let y = dmath::round(y_skin + (y_hair - y_skin) * (s as f32 / steps as f32)).clamp(0.0, (h - 1) as f32) as usize;
            (sx0..=sx1).map(|xx| luma(sample_rgb(rgba, wu, xx, y))).sum::<f32>() * inv_n
        }).collect();
        if let Some(ew) = edge_width_10_90(&line, 25.0) { sum += ew; hits += 1; }
    }
    if hits > 0 { sum / hits as f32 } else { 0.0 }
}

fn count_silhouette_spikes(rgba: &[u8], w: usize, h: usize) -> u32 {
    let (bg, mut left, mut right) = (corner_bg_rgb(rgba, w, h), vec![None; h], vec![None; h]);
    for y in 0..h { for x in 0..w {
        let o = (y * w + x) * 4;
        if rgba[o + 3] >= 128 && rgb_dist([rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32], bg) >= 18.0 { if left[y].is_none() { left[y] = Some(x); } right[y] = Some(x); }
    }}
        let count_side = |edge: &[Option<usize>], is_left: bool| -> u32 {
        let (hw, mut spikes, mut run) = (8usize.min(h / 4), 0u32, 0u32);
        for y in hw..h.saturating_sub(hw) {
            let Some(cur) = edge[y] else { if (1..=10).contains(&run) { spikes += 1; } run = 0; continue; };
            let mut win: Vec<usize> = ((y - hw)..=(y + hw)).filter_map(|r| edge[r]).collect();
            if win.len() < 5 { run = 0; continue; }
            win.sort_unstable(); let med = win[win.len() / 2];
            if (if is_left { med.saturating_sub(cur) } else { cur.saturating_sub(med) }) >= 5 { run += 1; } else { if (1..=10).contains(&run) { spikes += 1; } run = 0; }
        }
        if (1..=10).contains(&run) { spikes += 1; }
        spikes
    };
    count_side(&left, true) + count_side(&right, false)
}

fn eye_roi_bounds(lm: &BTreeMap<String, [f32; 3]>, s: &str, w: u32, h: u32, cam: &Camera) -> (usize, usize, usize, usize) {
    let p = |k: &str| lm.get(k).and_then(|&v| cam.project(v, w, h));
    if let (Some(pu), Some(pl)) = (p(&format!("head.eye_{s}.upper")), p(&format!("head.eye_{s}.lower"))) {
        let (y0, y1) = (pu.y.min(pl.y), pu.y.max(pl.y));
        let (x0, x1) = match (p(&format!("head.eye_{s}.inner")), p(&format!("head.eye_{s}.outer"))) { (Some(a), Some(b)) => (a.x.min(b.x), a.x.max(b.x)), _ => { let (cx, hw) = (0.5 * (pu.x + pl.x), (y1 - y0).max(4.0) * 1.4); (cx - hw, cx + hw) } };
        return (dmath::floor(x0).clamp(0.0, (w - 1) as f32) as usize, dmath::ceil(x1).clamp(0.0, (w - 1) as f32) as usize, dmath::floor(y0).clamp(0.0, (h - 1) as f32) as usize, dmath::ceil(y1).clamp(0.0, (h - 1) as f32) as usize);
    }
    ((w as usize) / 6, (w as usize) * 5 / 6, (h as usize) / 4, (h as usize) * 3 / 4)
}

fn mouth_roi_bounds(asset: &AssetIR, posed_pos: &[[f32; 3]], w: u32, h: u32, cam: &Camera, is_rest_closed: bool) -> (usize, usize, usize, usize, usize) {
    let (lm, p) = (socket_map(asset), |lm: &BTreeMap<String, [f32; 3]>, k: &str| lm.get(k).and_then(|&v| cam.project(v, w, h)));
    let (mut x0, mut x1, mut y0, mut y1, y_stom) = if let (Some(cl), Some(cr)) = (p(&lm, "head.mouth.corner_l"), p(&lm, "head.mouth.corner_r")) {
        let (lx, rx, st) = (cl.x.min(cr.x), cl.x.max(cr.x), p(&lm, "head.mouth.stomion").map_or(0.5 * (cl.y + cr.y), |s| s.y));
        let (ty, by) = match (p(&lm, "head.mouth.upper_mid"), p(&lm, "head.mouth.lower_mid")) { (Some(u), Some(d)) if (d.y - u.y).abs() >= 4.0 => (u.y.min(d.y), u.y.max(d.y)), _ => { let hh = ((rx - lx) * 0.30).max(6.0); (st - hh, st + hh) } };
        (lx, rx, ty, by, st)
    } else { (w as f32 / 6.0, w as f32 * 5.0 / 6.0, h as f32 / 4.0, h as f32 * 3.0 / 4.0, h as f32 * 0.5) };
    if !is_rest_closed {
        let mw = (x1 - x0).max(w as f32 * 0.35);
        x0 = (x0 - mw * 0.18).max(w as f32 * 0.04); x1 = (x1 + mw * 0.18).min(w as f32 * 0.96);
        y0 = (y0 - mw * 0.45).max(h as f32 * 0.06); y1 = (y1 + mw * 0.72).min(h as f32 * 0.94);
        for sm in &asset.geometry.submeshes {
            if classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str())) != SemanticClass::Teeth { continue; }
            let s = sm.first_index as usize;
            for &vi in &asset.geometry.indices[s..(s + sm.index_count as usize).min(asset.geometry.indices.len())] { if let Some(sp) = posed_pos.get(vi as usize).and_then(|&pt| cam.project(pt, w, h)) { x0 = x0.min(sp.x - 4.0); x1 = x1.max(sp.x + 4.0); y0 = y0.min(sp.y - 8.0); y1 = y1.max(sp.y + 8.0); } }
        }
    }
    (dmath::floor(x0).clamp(0.0, (w - 1) as f32) as usize, dmath::ceil(x1).clamp(0.0, (w - 1) as f32) as usize, dmath::floor(y0).clamp(0.0, (h - 1) as f32) as usize, dmath::ceil(y1).clamp(0.0, (h - 1) as f32) as usize, dmath::round(y_stom).clamp(0.0, (h - 1) as f32) as usize)
}

fn count_crown_peaks(prof: &[f32]) -> u32 {
    let (n, (lo, hi)) = (prof.len(), prof.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v))));
    if n < 3 || hi < 115.0 { return 0; }
    let (peak_floor, min_prom, mut peaks, mut i) = ((hi * 0.32).max(65.0), ((hi - lo) * 0.06).max(6.0), Vec::new(), 0usize);
    while i < n { let mut j = i; while j + 1 < n && (prof[j + 1] - prof[i]).abs() <= 0.5 { j += 1; } if (i == 0 || prof[i - 1] < prof[i] - 0.5) && (j + 1 == n || prof[j + 1] < prof[i] - 0.5) && prof[i] >= peak_floor { peaks.push(((i + j) / 2, prof[i])); } i = j + 1; }
    while peaks.len() > 1 {
        let mut merge: Option<(usize, f32)> = None;
        for k in 0..peaks.len() - 1 { let depth = peaks[k].1.min(peaks[k + 1].1) - prof[peaks[k].0..=peaks[k + 1].0].iter().copied().fold(f32::INFINITY, f32::min); if depth < min_prom && merge.is_none_or(|(_, d)| depth < d) { merge = Some((k, depth)); } }
        let Some((k, _)) = merge else { break };
        peaks.remove(if peaks[k].1 >= peaks[k + 1].1 { k + 1 } else { k });
    }
    peaks.len() as u32
}

fn edge_width_10_90(line: &[f32], min_d: f32) -> Option<f32> {
    if line.len() < 4 { return None; }
    let bi = (0..line.len() - 1).max_by(|&a, &b| (line[a] - line[a + 1]).total_cmp(&(line[b] - line[b + 1]))).unwrap_or(0);
    let (hi, lo) = (line[..=bi].iter().copied().fold(f32::NEG_INFINITY, f32::max), line[bi + 1..].iter().copied().fold(f32::INFINITY, f32::min));
    if hi - lo < min_d { return None; }
    let (t90, t10, mut i_hi, mut i_lo) = (lo + 0.90 * (hi - lo), lo + 0.10 * (hi - lo), bi, bi + 1);
    while i_hi > 0 && line[i_hi] < t90 { i_hi -= 1; } while i_lo + 1 < line.len() && line[i_lo] > t10 { i_lo += 1; }
    let lx = |a: usize, b: usize, thr: f32| { let d = line[a] - line[b]; if d.abs() < 1e-4 { a as f32 } else { a as f32 + ((line[a] - thr) / d).clamp(0.0, 1.0) } };
    let p90 = if i_hi + 1 < line.len() && line[i_hi] >= t90 && line[i_hi + 1] < t90 { lx(i_hi, i_hi + 1, t90) } else { i_hi as f32 };
    let p10 = if i_lo > 0 && line[i_lo - 1] > t10 && line[i_lo] <= t10 { lx(i_lo - 1, i_lo, t10) } else { i_lo as f32 };
    Some((p10 - p90).max(1.0))
}

#[allow(clippy::too_many_arguments)]
fn blit_scaled(dst: &mut Canvas, ox: u32, oy: u32, tw: u32, th: u32, src: &[u8], sw: u32, sh: u32) {
    if sw == 0 || sh == 0 || src.len() < (sw as usize).saturating_mul(sh as usize).saturating_mul(4) { dst.fill_rect(ox as i32, oy as i32, tw as i32, th as i32, [24, 26, 34, 255]); return; }
    for py in 0..th { let sy = ((u64::from(py) * u64::from(sh)) / u64::from(th)).min(u64::from(sh - 1)) as usize; for px in 0..tw { let sx = ((u64::from(px) * u64::from(sw)) / u64::from(tw)).min(u64::from(sw - 1)) as usize; let o = (sy * sw as usize + sx) * 4; dst.put_pixel((ox + px) as i32, (oy + py) as i32, [src[o], src[o + 1], src[o + 2], 255]); } }
}

#[inline] fn norm_side(side: &str) -> &'static str { if side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right") { "r" } else { "l" } }
fn socket_map(asset: &AssetIR) -> BTreeMap<String, [f32; 3]> { asset.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(asset, s).0)).collect() }
fn corner_bg_rgb(rgba: &[u8], w: usize, h: usize) -> [f32; 3] { let s = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].into_iter().fold([0.0f32; 3], |a, (x, y)| { let c = sample_rgb(rgba, w, x, y); [a[0] + c[0], a[1] + c[1], a[2] + c[2]] }); [s[0] * 0.25, s[1] * 0.25, s[2] * 0.25] }
#[inline] fn sample_rgb(rgba: &[u8], w: usize, x: usize, y: usize) -> [f32; 3] { let o = (y * w + x) * 4; [rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32] }
#[inline] fn luma(rgb: [f32; 3]) -> f32 { 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] }
#[inline] fn saturation(rgb: [f32; 3]) -> f32 { let (mx, mn) = (rgb[0].max(rgb[1]).max(rgb[2]), rgb[0].min(rgb[1]).min(rgb[2])); if mx < 1.0 { 0.0 } else { (mx - mn) / mx } }
#[inline] fn redness(rgb: [f32; 3]) -> f32 { (rgb[0] - rgb[1]) / (rgb[0] + rgb[1] + rgb[2]).max(1.0) }
#[inline] fn rgb_dist(a: [f32; 3], b: [f32; 3]) -> f32 { (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() }
fn percentile(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::{MaterialSlotIR, SocketIR, SubmeshIR};

    #[test]
    fn calibrated_eye_limbal_mouth_canines_and_brow_root_pass_accurately() {
        let (sz, mut eye_rgba) = (128u32, vec![0u8; 128 * 128 * 4]);
        for y in 0..128usize { for x in 0..128usize {
            let (dx, dy) = (x as f32 - 64.0, y as f32 - 64.0); let r = (dx * dx + dy * dy).sqrt();
            let mut px = if y < 44 { [48, 44, 42, 255] } else if r < 7.0 { [14, 12, 12, 255] } else if r < 15.0 { [112, 76, 50, 255] } else if r < 19.0 { [32, 24, 20, 255] } else if dx.abs() > 38.0 { [95, 86, 82, 255] } else { [205, 198, 194, 255] };
            let cd = ((x as f32 - 57.0) * (x as f32 - 57.0) + (y as f32 - 60.0) * (y as f32 - 60.0)).sqrt();
            if cd <= 2.2 { px = [244, 242, 240, 255]; } else if cd <= 5.0 { px = [164, 160, 158, 255]; }
            if (84..=92).contains(&y) && (40..=88).contains(&x) { px = [180, 175, 172, 255]; }
            eye_rgba[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4].copy_from_slice(&px);
        }}
        let mut a = AssetIR::new("calib_macro");
        a.geometry.positions = vec![[0.03, 0.0, 0.0], [0.04, 0.0, 0.0], [0.035, 0.008, 0.0], [0.03, 0.0, 0.0003], [0.04, 0.0, 0.0003], [0.035, 0.008, 0.0003], [0.03, 0.015, 0.0012], [0.035, 0.015, 0.0012], [0.032, 0.015, 0.0075]];
        a.geometry.indices = vec![0, 1, 2, 3, 4, 5, 6, 7, 8];
        a.geometry.submeshes = vec![SubmeshIR { name: "eyes".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None }, SubmeshIR { name: "head_skin".into(), material_index: 1, first_index: 3, index_count: 3, zone_bit: None }, SubmeshIR { name: "brows".into(), material_index: 2, first_index: 6, index_count: 3, zone_bit: None }];
        a.materials = vec![MaterialSlotIR { name: "eye".into(), ..Default::default() }, MaterialSlotIR { name: "skin".into(), ..Default::default() }, MaterialSlotIR { name: "brow".into(), ..Default::default() }];
        let mk = |n: &str, p: [f32; 3]| SocketIR { name: n.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
        a.sockets = vec![mk("head.mouth.stomion", [0.0, 0.0, 0.0]), mk("head.mouth.corner_l", [0.025, 0.0, 0.0]), mk("head.mouth.corner_r", [-0.025, 0.0, 0.0])];
        let cam = Camera::look_at([0.0, 0.0, 0.22], [0.0; 3], [0.0, 1.0, 0.0], Projection::Perspective { fov_y_deg: 24.0, near: 0.02, far: 2.0 });
        let er = audit_eye_macro(&a, &a.geometry.positions, &eye_rgba, sz, sz, &cam, "l");
        assert!(er.passed && er.corneal_catchlight_peak >= 220.0 && er.limbal_ring_contrast >= 0.18 && er.eyelid_cornea_gap_mm <= 0.4, "eye failed: {er:?}");
        // Matte eye with bright white sclera (205) but NO corneal catchlight must fail (never read sclera).
        let mut matte_eye = eye_rgba.clone();
        for y in 52..=68usize { for x in 50..=64usize {
            let (dx, dy) = (x as f32 - 64.0, y as f32 - 64.0); let r = (dx * dx + dy * dy).sqrt();
            let px = if r < 7.0 { [14, 12, 12, 255] } else if r < 15.0 { [112, 76, 50, 255] } else { [32, 24, 20, 255] };
            matte_eye[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4].copy_from_slice(&px);
        }}
        let em = audit_eye_macro(&a, &a.geometry.positions, &matte_eye, sz, sz, &cam, "l");
        assert!(!em.passed && em.corneal_catchlight_peak < 120.0, "matte eye falsely read sclera: {em:?}");
        assert!(measure_brow_root_max_float_mm(&a, &a.geometry.positions) < 10.0);
        // Sealed closed lips with realistic shadowed overjet crease (luma 26..42 + 2px dark contact line) must pass (0 px),
        // while a >=3px black oral void or exposed white enamel along the kiss line must fail strictly.
        let mut sealed = vec![0u8; 128 * 128 * 4];
        for y in 0..128usize { for x in 0..128usize {
            let px = if (63..=64).contains(&y) { [16, 12, 12, 255] } else if (62..=66).contains(&y) { [60, 28, 26, 255] } else { [168, 112, 92, 255] };
            sealed[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4].copy_from_slice(&px);
        }}
        let r_seal = audit_mouth_teeth_macro(&a, &a.geometry.positions, &sealed, sz, sz, &cam, true);
        assert!(r_seal.passed && r_seal.rest_lip_cavity_leak_px == 0, "overjet shadow false leak: {r_seal:?}");
        let mut void_gap = sealed.clone();
        for y in 62..=65usize { for x in 48..80usize { void_gap[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4].copy_from_slice(&[8, 6, 6, 255]); } }
        assert!(!audit_mouth_teeth_macro(&a, &a.geometry.positions, &void_gap, sz, sz, &cam, true).passed);
        let mut tooth_leak = sealed;
        for x in 52..76usize { tooth_leak[(64 * 128 + x) * 4..(64 * 128 + x) * 4 + 4].copy_from_slice(&[224, 220, 214, 255]); }
        assert!(!audit_mouth_teeth_macro(&a, &a.geometry.positions, &tooth_leak, sz, sz, &cam, true).passed);
        let mut m_rgba = vec![14u8; 128 * 128 * 4];
        for i in (3..m_rgba.len()).step_by(4) { m_rgba[i] = 255; }
        for y in 44..54usize { for x in 20..108usize { m_rgba[(y * 128 + x) * 4..(y * 128 + x) * 4 + 3].copy_from_slice(&[145, 76, 72]); } }
        let peaks = [(28usize, 98u8), (42, 220), (56, 226), (72, 224), (86, 218), (100, 102)];
        for y in 55..70usize { for x in 20..108usize { let v = peaks.iter().map(|&(cx, h)| { let d = (x as f32 - cx as f32).abs(); if d < 6.0 { h as f32 * (1.0 - 0.11 * d) } else { 22.0 } }).fold(22.0f32, f32::max) as u8; m_rgba[(y * 128 + x) * 4..(y * 128 + x) * 4 + 3].copy_from_slice(&[v, v.saturating_sub(4), v.saturating_sub(10)]); } }
        let mr = audit_mouth_teeth_macro(&a, &a.geometry.positions, &m_rgba, sz, sz, &cam, false);
        assert!(mr.passed && mr.visible_tooth_crowns == 6, "mouth shout failed: {mr:?}");
        // Hard straight helmet-cut hairline must fail (< 3 px), while binary-cutout baby-hair strands staggered over 18 px vertically must pass (>= 12 px).
        let (mut helmet, mut baby) = (vec![20u8; 128 * 128 * 4], vec![20u8; 128 * 128 * 4]);
        for y in 0..128usize { for x in 24..104usize {
            let o = (y * 128 + x) * 4;
            helmet[o..o + 4].copy_from_slice(if y < 48 { &[36, 26, 20, 255] } else { &[198, 152, 128, 255] });
            let y_cut = 38 + ((x * 7) % 10) * 2;
            baby[o..o + 4].copy_from_slice(if y < y_cut { &[36, 26, 20, 255] } else { &[198, 152, 128, 255] });
        }}
        let (r_hlm, r_baby) = (audit_hairline_brow_macro(&AssetIR::new("h"), &[], &helmet, sz, sz, &cam), audit_hairline_brow_macro(&AssetIR::new("b"), &[], &baby, sz, sz, &cam));
        assert!(!r_hlm.passed && r_hlm.hairline_alpha_ramp_px <= 2.5 && r_baby.passed && r_baby.hairline_alpha_ramp_px >= 12.0, "helmet={r_hlm:?} baby={r_baby:?}");
    }
}
