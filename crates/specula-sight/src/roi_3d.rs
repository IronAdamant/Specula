#![forbid(unsafe_code)]

//! 3D landmark and `ProvenanceTableIR` loop screen-space ROI projector (`roi_3d`, `DISC-D1`).
//!
//! Projects 3D anatomical sockets and `loop::*` vertex sets through a column-major `4×4`
//! [`ViewProj`] matrix into clamped `[x0, y0, x1, y1]` pixel ROIs. All anatomical margins are
//! applied in **3D metres (`* head_h`) prior to projection** — never as multiples of 2D mouth or
//! skin bounding-box pixels — so a `2 px` mouth width change shifts the cheek ROI by `0 px` and
//! never walks onto the vertical nasal-ala wall.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`).

use std::collections::BTreeSet;

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::dmath;
use specula_core::math::{Mat4, Vec3};
use specula_model::math3;

use crate::anatomical_frame::{synced_socket_map, AnatomicalFrame};
use crate::raster::{Camera, Projection};

/// Half-open clamped viewport pixel rectangle `[x0, y0, x1, y1]` (`0 <= x0 < x1 <= width`).
pub type PixelRoi = [u32; 4];

/// Minimum clip-space `w` in metres accepted in front of the camera (`q_w > 0.05`).
pub const MIN_CLIP_W: f32 = 0.05;

/// Column-major `4×4` view-projection matrix (`cols[c][r]`, Vulkan clip: `+X` right, `+Y` down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewProj {
    pub cols: [[f32; 4]; 4],
}

impl ViewProj {
    #[inline] pub const fn from_cols(cols: [[f32; 4]; 4]) -> Self { Self { cols } }
    #[inline]
    pub const fn from_cols_array(m: [f32; 16]) -> Self {
        Self { cols: [[m[0], m[1], m[2], m[3]], [m[4], m[5], m[6], m[7]], [m[8], m[9], m[10], m[11]], [m[12], m[13], m[14], m[15]]] }
    }

    /// Builds a Vulkan-convention [`ViewProj`] matching [`Camera::project`] on `(width, height)`.
    pub fn from_raster_camera(cam: &Camera, width: u32, height: u32) -> Self {
        let aspect = (width.max(1) as f32) / (height.max(1) as f32);
        let view = Mat4::look_at_rh(Vec3::new(cam.eye[0], cam.eye[1], cam.eye[2]), Vec3::new(cam.target[0], cam.target[1], cam.target[2]), Vec3::new(cam.up[0], cam.up[1], cam.up[2]));
        let proj = match cam.projection {
            Projection::Perspective { fov_y_deg, near, .. } => Mat4::perspective_vk_reverse_z(fov_y_deg.to_radians(), aspect, near.max(1e-3)),
            Projection::Ortho { half_height, near, far } => {
                let hh = half_height.max(1e-3);
                Mat4::orthographic_vk_reverse_z(-hh * aspect, hh * aspect, -hh, hh, near, far.max(near + 0.01))
            }
        };
        Self { cols: (proj * view).cols }
    }
}

impl From<[[f32; 4]; 4]> for ViewProj { #[inline] fn from(cols: [[f32; 4]; 4]) -> Self { Self { cols } } }
impl From<[f32; 16]> for ViewProj { #[inline] fn from(m: [f32; 16]) -> Self { Self::from_cols_array(m) } }
impl From<Mat4> for ViewProj { #[inline] fn from(m: Mat4) -> Self { Self { cols: m.cols } } }

/// Projects a single 3D world/posed point `p` into continuous screen pixels `[u, v]` (`q_w > 0.05`).
#[inline]
pub fn project_point(vp: &ViewProj, p: [f32; 3], width: u32, height: u32) -> Option<[f32; 2]> {
    if width == 0 || height == 0 || !p.iter().all(|c| c.is_finite()) { return None; }
    let c = &vp.cols;
    let qx = c[0][0] * p[0] + c[1][0] * p[1] + c[2][0] * p[2] + c[3][0];
    let qy = c[0][1] * p[0] + c[1][1] * p[1] + c[2][1] * p[2] + c[3][1];
    let qw = c[0][3] * p[0] + c[1][3] * p[1] + c[2][3] * p[2] + c[3][3];
    if !qx.is_finite() || !qy.is_finite() || !qw.is_finite() || qw <= MIN_CLIP_W { return None; }
    let inv_w = 1.0 / qw;
    let (u, v) = (0.5 * (width as f32) * (1.0 + qx * inv_w), 0.5 * (height as f32) * (1.0 + qy * inv_w));
    (u.is_finite() && v.is_finite()).then_some([u, v])
}

/// Projects a set of 3D points expanded by `pad_3d_m` in 3D metres along `frame` axes BEFORE
/// projection, returning a clamped `[x0, y0, x1, y1]` [`PixelRoi`].
pub fn project_points_roi(vp: &ViewProj, points: &[[f32; 3]], pad_3d_m: f32, frame: Option<&AnatomicalFrame>, width: u32, height: u32) -> Option<PixelRoi> {
    if width == 0 || height == 0 || points.is_empty() || !pad_3d_m.is_finite() { return None; }
    let (pad, f) = (pad_3d_m.max(0.0), frame.copied().unwrap_or_else(AnatomicalFrame::identity));
    let axes = [f.e_right, f.e_up, f.e_fwd];
    let (mut u_lo, mut u_hi, mut v_lo, mut v_hi, mut any) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, false);
    let mut acc = |pt: [f32; 3]| {
        if let Some([u, v]) = project_point(vp, pt, width, height) {
            u_lo = u_lo.min(u); u_hi = u_hi.max(u); v_lo = v_lo.min(v); v_hi = v_hi.max(v); any = true;
        }
    };
    for &p in points {
        if !p.iter().all(|c| c.is_finite()) { continue; }
        acc(p);
        if pad > 1e-6 { for ax in axes { let off = math3::scale(ax, pad); acc(math3::add(p, off)); acc(math3::sub(p, off)); } }
    }
    any.then(|| clamp_roi(u_lo, v_lo, u_hi, v_hi, width, height)).flatten()
}

/// Projects `ProvenanceTableIR` `"loop::<name>"` vertex sets padded in 3D by `pad_head_frac * head_h`.
pub fn project_loop_roi(asset: &AssetIR, pos: &[[f32; 3]], loop_names: &[&str], pad_head_frac: f32, vp: &ViewProj, width: u32, height: u32) -> Option<PixelRoi> {
    let frame = AnatomicalFrame::from_head(asset, pos);
    let pts = collect_loop_points(asset, pos, loop_names, None, &frame);
    if pts.is_empty() { return None; }
    project_points_roi(vp, &pts, pad_head_frac.max(0.0) * frame.scale.effective_head_h(), Some(&frame), width, height)
}

/// Projects a pose-stable 3D cheek / nasolabial ROI for `side` (`"l"`, `"r"`, or `"both"`),
/// anchored strictly to craniofacial sockets (`cheilion` & `alar_base`) + `head_h` so posed mouth
/// width changes shift the cheek ROI by **`0 px`** and never touch the nasal ala.
pub fn project_cheek_nasolabial_roi(asset: &AssetIR, pos: &[[f32; 3]], side: &str, vp: &ViewProj, width: u32, height: u32) -> Option<PixelRoi> {
    let frame = AnatomicalFrame::from_head(asset, pos);
    let hh = frame.scale.effective_head_h();
    let lm = frame.map_landmarks(&synced_socket_map(asset, pos));
    let stom = lm.get("head.mouth.stomion").copied().unwrap_or([0.0, -0.34 * hh, 0.40 * hh]);
    let alar_y = lm.get("head.nose.alar_l").or_else(|| lm.get("head.face.subnasale")).map_or(stom[1] + 0.115 * hh, |p| p[1]);
    let alar_x = lm.get("head.nose.alar_l").map_or(0.076 * hh, |p| p[0].abs());
    let cheil_x = lm.get("head.mouth.corner_l").map_or(0.112 * hh, |p| p[0].abs());

    let x_inner = (cheil_x + 0.015 * hh).max(alar_x + 0.024 * hh);
    let x_outer = (cheil_x + 0.125 * hh).max(x_inner + 0.055 * hh);
    let y_hi = alar_y - 0.015 * hh;
    let y_lo = (stom[1] - 0.055 * hh).min(y_hi - 0.045 * hh);
    let (z_back, z_front) = (stom[2] - 0.095 * hh, stom[2] - 0.010 * hh);

    let signs: &[f32] = if side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right") { &[-1.0] }
        else if side.eq_ignore_ascii_case("both") || side.eq_ignore_ascii_case("all") { &[1.0, -1.0] }
        else { &[1.0] };
    let mut corners = Vec::with_capacity(signs.len() * 8);
    for &sgn in signs {
        for &x in &[sgn * x_inner, sgn * x_outer] {
            for &y in &[y_lo, y_hi] { for &z in &[z_back, z_front] { corners.push(frame.to_world([x, y, z])); } }
        }
    }
    project_points_roi(vp, &corners, 0.0, Some(&frame), width, height)
}

/// Projects the 3D forehead & frontal hairline ROI (`glabella -> trichion + 0.085 * head_h`),
/// decoupled from 2D neck/ear/beard skin bounding-box height.
pub fn project_forehead_hairline_roi(asset: &AssetIR, pos: &[[f32; 3]], vp: &ViewProj, width: u32, height: u32) -> Option<PixelRoi> {
    let frame = AnatomicalFrame::from_head(asset, pos);
    let hh = frame.scale.effective_head_h();
    let lm = frame.map_landmarks(&synced_socket_map(asset, pos));
    let glab = lm.get("head.face.glabella").copied();
    let trich = lm.get("head.hair.trichion").copied().or_else(|| glab.map(|g| [g[0], g[1] + 0.24 * hh, g[2] - 0.03 * hh]));
    if let (Some(g), Some(tr)) = (glab, trich) {
        let (hx, y0, y1, z0, z1) = (0.23 * hh, g[1] + 0.015 * hh, tr[1] + 0.085 * hh, tr[2] - 0.06 * hh, g[2] + 0.02 * hh);
        let mut pts = Vec::with_capacity(8);
        for &x in &[-hx, hx] { for &y in &[y0, y1] { for &z in &[z0, z1] { pts.push(frame.to_world([x, y, z])); } } }
        return project_points_roi(vp, &pts, 0.0, Some(&frame), width, height);
    }
    project_loop_roi(asset, pos, &["face.forehead", "face.brow_ridge"], 0.035, vp, width, height)
}

/// Projects the 3D ear pinna ROI on `side` (`"l"` or `"r"`), padded by `0.025 * head_h` in 3D.
pub fn project_ear_roi(asset: &AssetIR, pos: &[[f32; 3]], side: &str, vp: &ViewProj, width: u32, height: u32) -> Option<PixelRoi> {
    let frame = AnatomicalFrame::from_head(asset, pos);
    let is_r = side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right");
    let s = if is_r { "r" } else { "l" };
    let mut pts = collect_loop_points(asset, pos, &["face.ear", "face.ear_root"], Some(!is_r), &frame);
    if pts.is_empty() {
        let lm = synced_socket_map(asset, pos);
        for k in ["top", "bottom", "front", "back", "rim"] { if let Some(&p) = lm.get(&format!("head.ear_{s}.{k}")) { pts.push(p); } }
        if let Some(&p) = lm.get(&format!("head.face.tragion_{s}")) { pts.push(p); }
    }
    project_points_roi(vp, &pts, 0.025 * frame.scale.effective_head_h(), Some(&frame), width, height)
}

/// Projects the 3D orbital / eyelid ROI on `side` (`"l"` or `"r"`), padded by `0.032 * head_h` in 3D.
pub fn project_eye_roi(asset: &AssetIR, pos: &[[f32; 3]], side: &str, vp: &ViewProj, width: u32, height: u32) -> Option<PixelRoi> {
    let frame = AnatomicalFrame::from_head(asset, pos);
    let is_r = side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right");
    let s = if is_r { "r" } else { "l" };
    let mut pts = collect_loop_points(asset, pos, &["face.eyelid_upper", "face.eyelid_lower", "face.eye_socket", "face.eyelid_crease"], Some(!is_r), &frame);
    let lm = synced_socket_map(asset, pos);
    for k in ["pupil", "center", "inner", "outer", "upper", "lower"] { if let Some(&p) = lm.get(&format!("head.eye_{s}.{k}")) { pts.push(p); } }
    project_points_roi(vp, &pts, 0.032 * frame.scale.effective_head_h(), Some(&frame), width, height)
}

/// Projects the 3D oral / perioral lip ROI padded by `0.030 * head_h` in 3D metres.
pub fn project_mouth_roi(asset: &AssetIR, pos: &[[f32; 3]], vp: &ViewProj, width: u32, height: u32) -> Option<PixelRoi> {
    let frame = AnatomicalFrame::from_head(asset, pos);
    let mut pts = collect_loop_points(asset, pos, &["face.mouth_upper_lip", "face.mouth_lower_lip", "face.mouth_commissure", "face.lip_outer"], None, &frame);
    let lm = synced_socket_map(asset, pos);
    for k in ["stomion", "corner_l", "corner_r", "upper_mid", "lower_mid", "sublabiale"] { if let Some(&p) = lm.get(&format!("head.mouth.{k}")) { pts.push(p); } }
    project_points_roi(vp, &pts, 0.030 * frame.scale.effective_head_h(), Some(&frame), width, height)
}

fn collect_loop_points(asset: &AssetIR, pos: &[[f32; 3]], loop_names: &[&str], left_side: Option<bool>, frame: &AnatomicalFrame) -> Vec<[f32; 3]> {
    let Some(prov) = asset.provenance.as_ref() else { return Vec::new() };
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let mut vset = BTreeSet::new();
    for entry in &prov.entries {
        let HandleKind::DrivenBy(ref h) = entry.handle else { continue };
        let core = h.strip_prefix("loop::").unwrap_or(h.as_str());
        if !loop_names.iter().any(|&want| want.strip_prefix("loop::").unwrap_or(want) == core) { continue; }
        for &(vs, ve) in &entry.vertex_ranges { for vi in (vs as usize)..(ve as usize).min(pos.len()) { vset.insert(vi); } }
        for &(ts, te) in &entry.triangle_ranges {
            for &t in &tris[(ts as usize).min(tris.len())..(te as usize).min(tris.len())] {
                for vi in t { if (vi as usize) < pos.len() { vset.insert(vi as usize); } }
            }
        }
    }
    vset.into_iter().map(|vi| pos[vi]).filter(|&p| {
        p.iter().all(|c| c.is_finite()) && left_side.is_none_or(|want_l| { let lx = frame.to_local(p)[0]; if want_l { lx >= -0.002 } else { lx <= 0.002 } })
    }).collect()
}

fn clamp_roi(u_lo: f32, v_lo: f32, u_hi: f32, v_hi: f32, width: u32, height: u32) -> Option<PixelRoi> {
    let x0 = (dmath::floor(u_lo).max(0.0) as u32).min(width);
    let y0 = (dmath::floor(v_lo).max(0.0) as u32).min(height);
    let x1 = (dmath::ceil(u_hi).max(0.0) as u32).min(width);
    let y1 = (dmath::ceil(v_hi).max(0.0) as u32).min(height);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use specula_asset_ir::{GeometryIR, ProvenanceEntry, ProvenanceTableIR, SocketIR, SubmeshIR};

    fn mk_sock(name: &str, p: [f32; 3]) -> SocketIR {
        SocketIR { name: name.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() }
    }

    #[test]
    fn cheek_roi_shifts_zero_pixels_under_mouth_width_contraction_and_excludes_nasal_ala() {
        let mut a = AssetIR::new("roi_head");
        a.geometry = GeometryIR {
            positions: vec![[-0.026, 1.59, 0.095], [0.026, 1.59, 0.095], [0.0, 1.60, 0.096], [0.075, 1.62, 0.0]],
            indices: vec![0, 1, 2],
            submeshes: vec![SubmeshIR { name: "skin".into(), material_index: 0, first_index: 0, index_count: 3, zone_bit: None }],
            ..Default::default()
        };
        a.provenance = Some(ProvenanceTableIR { entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("loop::face.mouth_upper_lip".into()),
            triangle_ranges: vec![(0, 1)], vertex_ranges: vec![(0, 3)], triangle_count: 1, vertex_count: 3,
        }] });
        a.sockets = vec![
            mk_sock("head.vertex", [0.0, 1.770, 0.020]), mk_sock("head.face.menton", [0.0, 1.5385, 0.080]),
            mk_sock("head.face.glabella", [0.0, 1.660, 0.095]), mk_sock("head.hair.trichion", [0.0, 1.714, 0.088]),
            mk_sock("head.nose.alar_l", [0.0175, 1.616, 0.098]), mk_sock("head.nose.alar_r", [-0.0175, 1.616, 0.098]),
            mk_sock("head.mouth.stomion", [0.0, 1.590, 0.095]), mk_sock("head.mouth.corner_l", [0.026, 1.590, 0.092]),
            mk_sock("head.mouth.corner_r", [-0.026, 1.590, 0.092]), mk_sock("head.eye_l.pupil", [0.032, 1.648, 0.086]),
            mk_sock("head.eye_r.pupil", [-0.032, 1.648, 0.086]), mk_sock("head.ear_l.top", [0.075, 1.650, -0.005]),
            mk_sock("head.ear_l.bottom", [0.075, 1.588, -0.005]),
        ];
        let cam = Camera::look_at([0.0, 1.63, 0.55], [0.0, 1.63, 0.0], [0.0, 1.0, 0.0], Projection::Perspective { fov_y_deg: 34.0, near: 0.05, far: 10.0 });
        let vp = ViewProj::from_raster_camera(&cam, 512, 512);

        let neutral_pos = a.geometry.positions.clone();
        let mut viseme_o_pos = neutral_pos.clone();
        viseme_o_pos[0][0] = -0.006;
        viseme_o_pos[1][0] = 0.006;

        let cheek_neutral = project_cheek_nasolabial_roi(&a, &neutral_pos, "l", &vp, 512, 512).expect("cheek neutral");
        let cheek_viseme_o = project_cheek_nasolabial_roi(&a, &viseme_o_pos, "l", &vp, 512, 512).expect("cheek viseme_o");
        assert_eq!(cheek_neutral, cheek_viseme_o, "3D cheek ROI must shift 0 px when mouth narrows!");

        let alar_px = project_point(&vp, [0.0175, 1.616, 0.098], 512, 512).expect("alar px");
        let inside_cheek = (alar_px[0] >= cheek_neutral[0] as f32 && alar_px[0] <= cheek_neutral[2] as f32)
            && (alar_px[1] >= cheek_neutral[1] as f32 && alar_px[1] <= cheek_neutral[3] as f32);
        assert!(!inside_cheek, "3D cheek ROI {cheek_neutral:?} must exclude nasal ala {alar_px:?}");

        assert!(project_forehead_hairline_roi(&a, &neutral_pos, &vp, 512, 512).is_some());
        assert!(project_ear_roi(&a, &neutral_pos, "l", &vp, 512, 512).is_some());
        assert!(project_eye_roi(&a, &neutral_pos, "l", &vp, 512, 512).is_some());
        assert!(project_mouth_roi(&a, &neutral_pos, &vp, 512, 512).is_some());
        assert!(project_loop_roi(&a, &neutral_pos, &["face.mouth_upper_lip"], 0.02, &vp, 512, 512).is_some());
    }
}
