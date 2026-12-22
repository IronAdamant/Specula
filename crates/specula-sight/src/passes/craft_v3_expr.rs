//! Superhuman Sight v3 Expression Sensor V3-4: `Viseme::O`, `LEFT WINK` & 3D Brow `AU4`
//! (`craft_v3_expr`).
//!
//! Uses `SemanticClass::{Teeth, Eye, FacialHair}` rasterization + 3D anatomical bounds with
//! anti-gaming checks rejecting closed `Viseme::PP` masquerading as `O` and double-blink
//! masquerading as `LEFT WINK`. Strictly deterministic (`dmath`, `BTreeMap`, zero `unsafe`).

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::craft_v3_common::{
    build_tri_loop_map, compute_vertex_normals, rasterize_semantic_alpha, round_n, socket_map,
    tri_semantic_classes, SpatialSkinGrid,
};
use crate::passes::semantic_optical::SemanticClass;
use crate::raster::{Camera, Projection};

/// Posed vertex buffers required to run V3-4 (`rest`, `Viseme::O`, `LEFT WINK`, and `AU4` furrow).
pub struct ExpressionV3Input<'a> {
    pub rest_pos: &'a [[f32; 3]],
    pub viseme_o_pos: &'a [[f32; 3]],
    pub left_wink_pos: &'a [[f32; 3]],
    pub brow_au4_pos: &'a [[f32; 3]],
}

/// V3-4 report for `Viseme::O`, `LEFT WINK`, and 3D `AU4` brow furrow tracking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExpressionV3Report {
    pub viseme_oo_teeth_semantic_px: u32,
    pub oral_aperture_h_mm: f32,
    pub oral_aperture_w_mm: f32,
    pub oral_aperture_aspect: f32,
    pub upper_lip_midline_min_y_mm: f32,
    pub upper_incisor_min_y_mm: f32,
    pub upper_lip_covers_incisors: bool,
    pub passed_viseme_o_gate: bool,

    pub wink_left_eye_semantic_px: u32,
    pub wink_right_eye_semantic_px: u32,
    pub neutral_right_eye_semantic_px: u32,
    pub wink_right_eye_open_ratio: f32,
    pub wink_left_lid_gap_mm: f32,
    pub wink_cornea_clear_mm: f32,
    pub lash_follow_err_mm: f32,
    pub passed_left_wink_gate: bool,

    pub has_3d_brows: bool,
    pub brow_3d_au4_drop_mm: f32,
    pub au4_root_float_mm: f32,
    pub passed_brow_au4_gate: bool,

    pub passed_v3_4_gate: bool,
}

impl ExpressionV3Report {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("viseme_oo_teeth_semantic_px", Json::from(self.viseme_oo_teeth_semantic_px)),
            ("oral_aperture_h_mm", Json::from(round_n(self.oral_aperture_h_mm, 100.0))),
            ("oral_aperture_w_mm", Json::from(round_n(self.oral_aperture_w_mm, 100.0))),
            ("oral_aperture_aspect", Json::from(round_n(self.oral_aperture_aspect, 1000.0))),
            ("upper_lip_midline_min_y_mm", Json::from(round_n(self.upper_lip_midline_min_y_mm, 100.0))),
            ("upper_incisor_min_y_mm", Json::from(round_n(self.upper_incisor_min_y_mm, 100.0))),
            ("upper_lip_covers_incisors", Json::from(self.upper_lip_covers_incisors)),
            ("passed_viseme_o_gate", Json::from(self.passed_viseme_o_gate)),
            ("wink_left_eye_semantic_px", Json::from(self.wink_left_eye_semantic_px)),
            ("wink_right_eye_semantic_px", Json::from(self.wink_right_eye_semantic_px)),
            ("neutral_right_eye_semantic_px", Json::from(self.neutral_right_eye_semantic_px)),
            ("wink_right_eye_open_ratio", Json::from(round_n(self.wink_right_eye_open_ratio, 1000.0))),
            ("wink_left_lid_gap_mm", Json::from(round_n(self.wink_left_lid_gap_mm, 100.0))),
            ("wink_cornea_clear_mm", Json::from(round_n(self.wink_cornea_clear_mm, 100.0))),
            ("lash_follow_err_mm", Json::from(round_n(self.lash_follow_err_mm, 100.0))),
            ("passed_left_wink_gate", Json::from(self.passed_left_wink_gate)),
            ("has_3d_brows", Json::from(self.has_3d_brows)),
            ("brow_3d_au4_drop_mm", Json::from(round_n(self.brow_3d_au4_drop_mm, 100.0))),
            ("au4_root_float_mm", Json::from(round_n(self.au4_root_float_mm, 100.0))),
            ("passed_brow_au4_gate", Json::from(self.passed_brow_au4_gate)),
            ("passed_v3_4_gate", Json::from(self.passed_v3_4_gate)),
        ])
    }
}

/// Runs V3-4 audit across `Viseme::O`, `LEFT WINK`, and `AU4` brow furrow.
pub fn audit_expression_v3(asset: &AssetIR, input: &ExpressionV3Input<'_>) -> ExpressionV3Report {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if input.rest_pos.is_empty() || tris.is_empty() {
        return ExpressionV3Report::default();
    }
    let lm = socket_map(asset);
    let tri_cls = tri_semantic_classes(asset, tris.len());
    let tri_loop = build_tri_loop_map(asset, tris.len());

    let vo = audit_viseme_o(asset, input.viseme_o_pos, tris, &tri_cls, &tri_loop, &lm);
    let wk = audit_left_wink(asset, input.rest_pos, input.left_wink_pos, tris, &tri_cls, &tri_loop, &lm);
    let br = audit_brow_au4(asset, input.rest_pos, input.brow_au4_pos, tris, &tri_cls, &lm);

    ExpressionV3Report {
        viseme_oo_teeth_semantic_px: vo.teeth_px, oral_aperture_h_mm: vo.ap_h_mm,
        oral_aperture_w_mm: vo.ap_w_mm, oral_aperture_aspect: vo.aspect,
        upper_lip_midline_min_y_mm: vo.up_lip_min_y_mm, upper_incisor_min_y_mm: vo.incisor_min_y_mm,
        upper_lip_covers_incisors: vo.lip_covers, passed_viseme_o_gate: vo.passed,
        wink_left_eye_semantic_px: wk.left_px, wink_right_eye_semantic_px: wk.right_px,
        neutral_right_eye_semantic_px: wk.neutral_right_px, wink_right_eye_open_ratio: wk.right_open_ratio,
        wink_left_lid_gap_mm: wk.lid_gap_mm, wink_cornea_clear_mm: wk.cornea_clear_mm,
        lash_follow_err_mm: wk.lash_err_mm, passed_left_wink_gate: wk.passed,
        has_3d_brows: br.has_brows, brow_3d_au4_drop_mm: br.drop_mm,
        au4_root_float_mm: br.float_mm, passed_brow_au4_gate: br.passed,
        passed_v3_4_gate: vo.passed && wk.passed && br.passed,
    }
}

struct VisemeORes {
    teeth_px: u32, ap_h_mm: f32, ap_w_mm: f32, aspect: f32,
    up_lip_min_y_mm: f32, incisor_min_y_mm: f32, lip_covers: bool, passed: bool,
}

fn audit_viseme_o(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    tri_loop: &[Option<String>],
    lm: &BTreeMap<String, [f32; 3]>,
) -> VisemeORes {
    let stom = lm.get("head.mouth.stomion").copied().unwrap_or([0.0, 1.59, 0.095]);
    let mw = match (lm.get("head.mouth.corner_l"), lm.get("head.mouth.corner_r")) {
        (Some(l), Some(r)) => (l[0] - r[0]).abs().max(0.032),
        _ => 0.052,
    };
    let cam = Camera::look_at(
        [stom[0], stom[1] - 0.004, stom[2] + 0.35],
        [stom[0], stom[1] - 0.004, stom[2] - 0.02],
        [0.0, 1.0, 0.0],
        Projection::Ortho { half_height: (mw * 0.72).clamp(0.028, 0.055), near: 0.05, far: 1.5 },
    );
    let rast = rasterize_semantic_alpha(
        asset,
        pos,
        &cam,
        192,
        128,
        |_, _, c| matches!(c, SemanticClass::Skin | SemanticClass::Teeth | SemanticClass::MouthInterior),
        |_, _, _| false,
        0.5,
    );
    let teeth_px = rast.solid_class.iter().filter(|&&c| c == SemanticClass::Teeth).count() as u32;

    // 3D midline lip & upper incisor bounds (including edge crossings at `x = 0` for coarse/wide quads).
    let mut up_lip_ys = Vec::new();
    let mut lo_lip_ys = Vec::new();
    let mut lip_xs = Vec::new();
    let mut teeth_ys = Vec::new();
    let has_lip_loops = tri_loop.iter().any(|l| l.as_deref() == Some("face.mouth_upper_lip"));
    for (ti, &t) in tris.iter().enumerate() {
        let cls = tri_cls[ti].0;
        let lp = tri_loop[ti].as_deref();
        let pts_opt = [t[0] as usize, t[1] as usize, t[2] as usize];
        if pts_opt.iter().any(|&v| v >= pos.len()) { continue; }
        let pts = [pos[pts_opt[0]], pos[pts_opt[1]], pos[pts_opt[2]]];
        let mut samples: Vec<[f32; 3]> = pts.to_vec();
        for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
            if (pts[i][0] <= 0.0 && pts[j][0] >= 0.0) || (pts[j][0] <= 0.0 && pts[i][0] >= 0.0) {
                let d = pts[j][0] - pts[i][0];
                let u = if d.abs() > 1e-6 { (-pts[i][0] / d).clamp(0.0, 1.0) } else { 0.5 };
                samples.push(math3::add(pts[i], math3::scale(math3::sub(pts[j], pts[i]), u)));
            }
        }
        for p in samples {
            if cls == SemanticClass::Teeth && p[0].abs() <= 0.012 {
                teeth_ys.push(p[1]);
            }
            if cls == SemanticClass::Skin {
                let is_up = if has_lip_loops {
                    lp == Some("face.mouth_upper_lip")
                } else {
                    p[2] >= stom[2] - 0.020 && p[1] >= stom[1] - 0.008 && p[1] <= stom[1] + 0.020 && p[0].abs() <= mw * 0.6
                };
                let is_lo = if has_lip_loops {
                    lp == Some("face.mouth_lower_lip")
                } else {
                    p[2] >= stom[2] - 0.020 && p[1] >= stom[1] - 0.032 && p[1] < stom[1] - 0.002 && p[0].abs() <= mw * 0.6
                };
                if is_up && p[0].abs() <= 0.009 { up_lip_ys.push(p[1]); }
                if is_lo && p[0].abs() <= 0.009 { lo_lip_ys.push(p[1]); }
                if (is_up || is_lo) && p[0].abs() <= mw * 0.6 { lip_xs.push((p[0], p[1])); }
            }
        }
    }

    let up_min_y = up_lip_ys.iter().copied().fold(f32::INFINITY, f32::min);
    let lo_max_y = lo_lip_ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let ap_h_mm = if up_min_y.is_finite() && lo_max_y.is_finite() {
        ((up_min_y - lo_max_y) * 1000.0).max(0.0)
    } else {
        0.0
    };

    // Horizontal aperture width: span of X columns strictly inside the oral commissure span
    // (`corner_r..corner_l`) where MouthInterior/Teeth/Background is vertically enclosed by Skin,
    // preventing exterior background outside narrow cheeks/jaws from inflating `ap_w_mm`.
    let mut ap_w_mm = 0.0f32;
    let (mut open_px_x0, mut open_px_x1) = (usize::MAX, 0usize);
    let cl = lm.get("head.mouth.corner_l").copied().unwrap_or([stom[0] + mw * 0.5, stom[1], stom[2]]);
    let cr = lm.get("head.mouth.corner_r").copied().unwrap_or([stom[0] - mw * 0.5, stom[1], stom[2]]);
    let c_x0 = cam.project(cr, 192, 128).map_or(24.0, |s| s.x);
    let c_x1 = cam.project(cl, 192, 128).map_or(168.0, |s| s.x);
    let mx0 = dmath::floor(c_x0.min(c_x1)).max(4.0) as usize;
    let mx1 = (dmath::ceil(c_x0.max(c_x1)) as usize).min(187);
    for py in 5..124usize {
        for px in mx0..=mx1 {
            let c = rast.solid_class[py * 192 + px];
            if matches!(c, SemanticClass::MouthInterior | SemanticClass::Teeth | SemanticClass::Background)
                && (0..py).any(|uy| rast.solid_class[uy * 192 + px] == SemanticClass::Skin)
                && ((py + 1)..128).any(|dy| rast.solid_class[dy * 192 + px] == SemanticClass::Skin)
            {
                open_px_x0 = open_px_x0.min(px);
                open_px_x1 = open_px_x1.max(px);
            }
        }
    }
    if open_px_x1 > open_px_x0 {
        let half_h = (mw * 0.72).clamp(0.028, 0.055);
        let mm_per_px = (2.0 * half_h / 128.0) * 1000.0;
        ap_w_mm = (open_px_x1 - open_px_x0 + 1) as f32 * mm_per_px;
    } else if !lip_xs.is_empty() && ap_h_mm > 1.5 {
        ap_w_mm = ap_h_mm;
    }
    let aspect = if ap_w_mm > 0.5 { ap_h_mm / ap_w_mm } else { 0.0 };

    // Upper central incisors = teeth vertices in top half of teeth band.
    let (up_lip_min_y_mm, incisor_min_y_mm, lip_covers) = if !teeth_ys.is_empty() && up_min_y.is_finite() {
        let t_min = teeth_ys.iter().copied().fold(f32::INFINITY, f32::min);
        let t_max = teeth_ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let t_mid = 0.5 * (t_min + t_max);
        let upper_inc_min = teeth_ys
            .iter()
            .copied()
            .filter(|&y| y >= t_mid - 0.002)
            .fold(f32::INFINITY, f32::min);
        let inc_y = if upper_inc_min.is_finite() { upper_inc_min } else { t_min };
        (up_min_y * 1000.0, inc_y * 1000.0, up_min_y <= inc_y + 1e-4)
    } else {
        (if up_min_y.is_finite() { up_min_y * 1000.0 } else { 0.0 }, 0.0, true)
    };

    let passed = teeth_px == 0
        && ap_h_mm >= 6.0
        && (0.65..=1.45).contains(&aspect)
        && lip_covers;

    VisemeORes {
        teeth_px,
        ap_h_mm,
        ap_w_mm,
        aspect,
        up_lip_min_y_mm,
        incisor_min_y_mm,
        lip_covers,
        passed,
    }
}

struct WinkRes {
    left_px: u32,
    right_px: u32,
    neutral_right_px: u32,
    right_open_ratio: f32,
    lid_gap_mm: f32,
    cornea_clear_mm: f32,
    lash_err_mm: f32,
    passed: bool,
}

fn audit_left_wink(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    wink_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    tri_loop: &[Option<String>],
    lm: &BTreeMap<String, [f32; 3]>,
) -> WinkRes {
    let pupil_l = lm.get("head.eye_l.pupil").copied().unwrap_or([0.032, 1.650, 0.085]);
    let pupil_r = lm.get("head.eye_r.pupil").copied().unwrap_or([-pupil_l[0], pupil_l[1], pupil_l[2]]);
    let eye_mid = math3::scale(math3::add(pupil_l, pupil_r), 0.5);
    let ipd = (pupil_l[0] - pupil_r[0]).abs().max(0.045);

    let cam = Camera::look_at(
        [eye_mid[0], eye_mid[1], eye_mid[2] + 0.40],
        [eye_mid[0], eye_mid[1], eye_mid[2] - 0.02],
        [0.0, 1.0, 0.0],
        Projection::Ortho { half_height: (ipd * 0.48).clamp(0.025, 0.055), near: 0.05, far: 1.5 },
    );
    let count_lr_eye_px = |p: &[[f32; 3]]| -> (u32, u32) {
        let r = rasterize_semantic_alpha(
            asset,
            p,
            &cam,
            256,
            128,
            |_, _, c| matches!(c, SemanticClass::Skin | SemanticClass::Eye),
            |_, _, _| false,
            0.5,
        );
        // Camera looks from `+Z` toward `-Z`, so `+X` (left eye) projects to LEFT half (`px < 128`)
        // in right-handed look_at (`right = cross(forward=(0,0,-1), up=(0,1,0)) = (-1,0,0)` -> `+X` is negative screen-right!).
        let mid_px = cam.project(eye_mid, 256, 128).map_or(128.0, |s| s.x);
        let l_is_small_x = cam.project(pupil_l, 256, 128).is_none_or(|s| s.x < mid_px);
        let (mut l_cnt, mut r_cnt) = (0u32, 0u32);
        for py in 0..128usize {
            for px in 0..256usize {
                if r.solid_class[py * 256 + px] == SemanticClass::Eye {
                    let is_left = if l_is_small_x { (px as f32) < mid_px } else { (px as f32) >= mid_px };
                    if is_left { l_cnt += 1; } else { r_cnt += 1; }
                }
            }
        }
        (l_cnt, r_cnt)
    };
    let (_, neutral_right_px) = count_lr_eye_px(rest_pos);
    let (left_px, right_px) = count_lr_eye_px(wink_pos);
    let right_open_ratio = if neutral_right_px > 0 { right_px as f32 / neutral_right_px as f32 } else { 0.0 };

    // 3D Left Eyelid gap (no negative crossing!) + cornea clearance + 3D lash follow-through.
    let has_lid_loops = tri_loop.iter().any(|l| l.as_deref() == Some("face.eyelid_upper"));
    let (mut up_lid_verts, mut lo_lid_verts) = (Vec::new(), Vec::new());
    let mut eye_l_verts = Vec::new();
    let mut seen_up = vec![false; wink_pos.len()];
    let mut seen_lo = vec![false; wink_pos.len()];
    let mut seen_ey = vec![false; wink_pos.len()];
    for (ti, &t) in tris.iter().enumerate() {
        let cls = tri_cls[ti].0;
        let lp = tri_loop[ti].as_deref();
        for &vi in &t {
            let v = vi as usize;
            if v >= wink_pos.len() || v >= rest_pos.len() { continue; }
            let pr = rest_pos[v];
            if pr[0] <= 0.005 { continue; }
            if cls == SemanticClass::Eye && !seen_ey[v] {
                seen_ey[v] = true;
                eye_l_verts.push(v);
            }
            if cls == SemanticClass::Skin {
                let is_up = if has_lid_loops {
                    lp == Some("face.eyelid_upper")
                } else {
                    (pr[0] - pupil_l[0]).abs() <= 0.015 && pr[1] >= pupil_l[1] && pr[1] <= pupil_l[1] + 0.018 && pr[2] >= pupil_l[2] - 0.015
                };
                let is_lo = if has_lid_loops {
                    lp == Some("face.eyelid_lower")
                } else {
                    (pr[0] - pupil_l[0]).abs() <= 0.015 && pr[1] <= pupil_l[1] && pr[1] >= pupil_l[1] - 0.018 && pr[2] >= pupil_l[2] - 0.015
                };
                if is_up && !seen_up[v] { seen_up[v] = true; up_lid_verts.push(v); }
                if is_lo && !seen_lo[v] { seen_lo[v] = true; lo_lid_verts.push(v); }
            }
        }
    }

    // Isolate true anterior palpebral lid-margin vertices at rest (`|x - pupil_l.x| <= 5 mm`,
    // lowest front-facing band of upper lid & highest front-facing band of lower lid) so deep
    // orbital folds or posterior socket walls never masquerade as lid margin crossing.
    let band_x = 0.006f32;
    let z_front_cut = pupil_l[2] - 0.004;
    let up_band: Vec<usize> = up_lid_verts
        .iter()
        .copied()
        .filter(|&v| (rest_pos[v][0] - pupil_l[0]).abs() <= band_x && rest_pos[v][2] >= z_front_cut)
        .collect();
    let lo_band: Vec<usize> = lo_lid_verts
        .iter()
        .copied()
        .filter(|&v| (rest_pos[v][0] - pupil_l[0]).abs() <= band_x && rest_pos[v][2] >= z_front_cut)
        .collect();
    let up_rest_min_y = up_band.iter().map(|&v| rest_pos[v][1]).fold(f32::INFINITY, f32::min);
    let lo_rest_max_y = lo_band.iter().map(|&v| rest_pos[v][1]).fold(f32::NEG_INFINITY, f32::max);
    let mut up_min_y = up_band
        .iter()
        .copied()
        .filter(|&v| rest_pos[v][1] <= up_rest_min_y + 0.0025)
        .map(|v| wink_pos[v][1])
        .fold(f32::INFINITY, f32::min);
    let mut lo_max_y = lo_band
        .iter()
        .copied()
        .filter(|&v| rest_pos[v][1] >= lo_rest_max_y - 0.0025)
        .map(|v| wink_pos[v][1])
        .fold(f32::NEG_INFINITY, f32::max);
    // Fallback for coarse synthetic quads spanning across `x = pupil_l.x`.
    if !up_min_y.is_finite() || !lo_max_y.is_finite() {
        for (ti, &t) in tris.iter().enumerate() {
            if tri_cls[ti].0 != SemanticClass::Skin { continue; }
            let lp = tri_loop[ti].as_deref();
            if !matches!(lp, Some("face.eyelid_upper" | "face.eyelid_lower")) { continue; }
            let idx3 = [t[0] as usize, t[1] as usize, t[2] as usize];
            if idx3.iter().any(|&v| v >= wink_pos.len()) { continue; }
            let pts = [wink_pos[idx3[0]], wink_pos[idx3[1]], wink_pos[idx3[2]]];
            for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
                let (dx0, dx1) = (pts[i][0] - pupil_l[0], pts[j][0] - pupil_l[0]);
                if (dx0 <= 0.0 && dx1 >= 0.0) || (dx1 <= 0.0 && dx0 >= 0.0) {
                    let d = dx1 - dx0;
                    let u = if d.abs() > 1e-6 { (-dx0 / d).clamp(0.0, 1.0) } else { 0.5 };
                    let y = pts[i][1] + u * (pts[j][1] - pts[i][1]);
                    if lp == Some("face.eyelid_upper") { up_min_y = up_min_y.min(y); }
                    else { lo_max_y = lo_max_y.max(y); }
                }
            }
        }
    }
    let lid_gap_mm = if up_min_y.is_finite() && lo_max_y.is_finite() {
        (up_min_y - lo_max_y) * 1000.0
    } else {
        99.0
    };

    // Cornea clearance: minimum radial clearance of anterior corneal-hemisphere eyelid vertices
    // outside left eyeball globe sphere. Reconstruct the globe from its orthogonal extrema
    // (`eye_r = 0.5*(y_max - y_min)`, `ctr = [x_max - eye_r, mid_y, z_max - eye_r]` on a 3D globe)
    // so dense anterior iris/cornea triangulation and medial caruncle never pull `ctr` forward.
    let cornea_clear_mm = if !eye_l_verts.is_empty() {
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
        for &v in &eye_l_verts {
            let p = wink_pos[v];
            min_x = min_x.min(p[0]); max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]); max_y = max_y.max(p[1]);
            min_z = min_z.min(p[2]); max_z = max_z.max(p[2]);
        }
        let eye_r = (0.5 * (max_y - min_y)).max(0.004);
        let cx = if (max_z - min_z) > 0.004 { max_x - eye_r } else { 0.5 * (min_x + max_x) };
        let ctr = [cx, 0.5 * (min_y + max_y), max_z - eye_r];
        let mut min_clr = f32::INFINITY;
        for &v in up_lid_verts.iter().chain(lo_lid_verts.iter()) {
            let p = wink_pos[v];
            if p[2] < ctr[2] + 0.55 * eye_r { continue; }
            min_clr = min_clr.min((math3::length(math3::sub(p, ctr)) - eye_r) * 1000.0);
        }
        if min_clr.is_finite() { min_clr } else { 0.0 }
    } else {
        1.0
    };

    // 3D Eyelash follow-through error: anchor each left lash vertex to its nearest rest upper-eyelid
    // vertex and measure rigid-offset drift in `wink_pos`.
    let mut lash_verts = Vec::new();
    let mut seen_lash = vec![false; wink_pos.len()];
    for sm in &asset.geometry.submeshes {
        let sn = sm.name.to_ascii_lowercase();
        if !sn.contains("lash") { continue; }
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
        for &vi in &asset.geometry.indices[s..e] {
            let v = vi as usize;
            if v < wink_pos.len() && v < rest_pos.len() && rest_pos[v][0] > 0.005 && !seen_lash[v] {
                seen_lash[v] = true;
                lash_verts.push(v);
            }
        }
    }
    let lash_err_mm = if !lash_verts.is_empty() && !up_lid_verts.is_empty() {
        let mut err_sum = 0.0f64;
        let mut cnt = 0usize;
        for &lv in &lash_verts {
            let pr = rest_pos[lv];
            // Only evaluate upper lashes (above pupil midline at rest).
            if pr[1] < pupil_l[1] - 0.002 { continue; }
            let host = up_lid_verts.iter().copied().min_by(|&a, &b| {
                let da = math3::sub(pr, rest_pos[a]);
                let db = math3::sub(pr, rest_pos[b]);
                math3::dot(da, da).total_cmp(&math3::dot(db, db))
            });
            if let Some(hv) = host {
                let expected_disp = math3::sub(wink_pos[hv], rest_pos[hv]);
                let actual_disp = math3::sub(wink_pos[lv], rest_pos[lv]);
                err_sum += f64::from(math3::length(math3::sub(actual_disp, expected_disp)) * 1000.0);
                cnt += 1;
            }
        }
        if cnt > 0 { (err_sum / cnt as f64) as f32 } else { 0.0 }
    } else {
        0.0
    };

    let passed = left_px == 0
        && right_open_ratio >= 0.85
        && (0.0..=0.25).contains(&lid_gap_mm)
        && cornea_clear_mm >= 0.40
        && lash_err_mm <= 0.80;

    WinkRes { left_px, right_px, neutral_right_px, right_open_ratio, lid_gap_mm, cornea_clear_mm, lash_err_mm, passed }
}

struct BrowRes { has_brows: bool, drop_mm: f32, float_mm: f32, passed: bool }

fn audit_brow_au4(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    au4_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_cls: &[(SemanticClass, usize)],
    lm: &BTreeMap<String, [f32; 3]>,
) -> BrowRes {
    let nv = rest_pos.len().min(au4_pos.len());
    let mut brow_verts = Vec::new();
    let mut seen = vec![false; nv];
    for sm in &asset.geometry.submeshes {
        let sn = sm.name.to_ascii_lowercase();
        let mn = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()).to_ascii_lowercase();
        if !sn.contains("brow") && !mn.contains("brow") { continue; }
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
        for &vi in &asset.geometry.indices[s..e] {
            let v = vi as usize;
            if v < nv && !seen[v] { seen[v] = true; brow_verts.push(v); }
        }
    }
    if brow_verts.is_empty() {
        return BrowRes { has_brows: false, drop_mm: 0.0, float_mm: 0.0, passed: true };
    }
    let inner_x = lm.get("head.brow_l.inner").map_or(0.014, |p| p[0].abs());
    let medial_lim = inner_x + 0.018;
    let mut drops = Vec::new();
    for &v in &brow_verts {
        if rest_pos[v][0].abs() <= medial_lim {
            drops.push((rest_pos[v][1] - au4_pos[v][1]) * 1000.0);
        }
    }
    let drop_mm = if !drops.is_empty() {
        drops.iter().sum::<f32>() / drops.len() as f32
    } else {
        0.0
    };

    // Furrowed brow root float against posed facial skin.
    let brow_y = lm.get("head.brow_l.inner").map_or(rest_pos[brow_verts[0]][1], |p| p[1]);
    let nrms = compute_vertex_normals(au4_pos, tris);
    let mut skin_v = vec![false; nv];
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 != SemanticClass::Skin { continue; }
        for &vi in &t {
            let v = vi as usize;
            if v < nv && (au4_pos[v][1] - brow_y).abs() <= 0.05 { skin_v[v] = true; }
        }
    }
    let grid = SpatialSkinGrid::build(
        (0..nv).filter(|&i| skin_v[i]).map(|i| (au4_pos[i], nrms[i])).collect(),
        0.010,
    );
    let mut clears: Vec<f32> = brow_verts.iter().filter_map(|&v| grid.signed_clear_mm(au4_pos[v])).collect();
    let float_mm = if !clears.is_empty() {
        clears.sort_by(|a, b| a.total_cmp(b));
        clears[((clears.len() - 1) * 95) / 100].max(0.0)
    } else {
        0.0
    };
    BrowRes { has_brows: true, drop_mm, float_mm, passed: drop_mm >= 3.5 && float_mm <= 3.0 }
}

#[cfg(test)]
#[path = "craft_v3_expr_tests.rs"]
mod tests;
