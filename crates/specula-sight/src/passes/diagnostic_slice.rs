//! Exact plane cross-section slicer & millimeter-grid plotter (`diagnostic_slice`).
//!
//! Intersects every triangle of a posed [`AssetIR`] (and optional reference [`AssetIR`]) against
//! an orthogonal cutting plane (`SagittalX`, `AxialY`, or `CoronalZ`), yielding exact 2D contour
//! line segments in millimetres, per-submesh layer colouring (skin vs. oral/teeth vs. hair/prop),
//! and calibrated 10 mm engineering grid rendering.

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;

use crate::raster::{Canvas, Rgba8};

/// Orthogonal cutting plane in model space (metres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlicePlane {
    /// Sagittal cut `X = x_m` (horizontal axis `u = +Z` anterior, vertical axis `v = +Y` up).
    SagittalX(f32),
    /// Axial / transverse cut `Y = y_m` (horizontal axis `u = +X` left, vertical axis `v = +Z` front).
    AxialY(f32),
    /// Coronal / frontal cut `Z = z_m` (horizontal axis `u = +X` left, vertical axis `v = +Y` up).
    CoronalZ(f32),
}

impl SlicePlane {
    pub fn name(self) -> &'static str {
        match self {
            SlicePlane::SagittalX(_) => "SAGITTAL X",
            SlicePlane::AxialY(_) => "AXIAL Y",
            SlicePlane::CoronalZ(_) => "CORONAL Z",
        }
    }

    pub fn axis_labels(self) -> (&'static str, &'static str) {
        match self {
            SlicePlane::SagittalX(_) => ("+Z ANT (MM)", "+Y UP (MM)"),
            SlicePlane::AxialY(_) => ("+X LEFT (MM)", "+Z ANT (MM)"),
            SlicePlane::CoronalZ(_) => ("+X LEFT (MM)", "+Y UP (MM)"),
        }
    }

    pub fn offset_mm(self) -> f32 {
        match self {
            SlicePlane::SagittalX(v) | SlicePlane::AxialY(v) | SlicePlane::CoronalZ(v) => v * 1000.0,
        }
    }

    #[inline]
    fn signed_dist(self, p: [f32; 3]) -> f32 {
        match self {
            SlicePlane::SagittalX(x0) => p[0] - x0,
            SlicePlane::AxialY(y0) => p[1] - y0,
            SlicePlane::CoronalZ(z0) => p[2] - z0,
        }
    }

    /// Projects a 3D point on the plane into 2D millimetres `(u_mm, v_mm)`.
    #[inline]
    pub fn project_mm(self, p: [f32; 3]) -> [f32; 2] {
        match self {
            SlicePlane::SagittalX(_) => [p[2] * 1000.0, p[1] * 1000.0],
            SlicePlane::AxialY(_) => [p[0] * 1000.0, p[2] * 1000.0],
            SlicePlane::CoronalZ(_) => [p[0] * 1000.0, p[1] * 1000.0],
        }
    }
}

/// Visual/semantic category of a sliced mesh submesh for clear layer separation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SliceLayer {
    Primary,
    Oral,
    Hair,
    Prop,
    Reference,
}

impl SliceLayer {
    pub fn color(self) -> Rgba8 {
        match self {
            SliceLayer::Primary => [75, 225, 245, 255],   // crisp cyan: main skin/hull
            SliceLayer::Oral => [255, 240, 175, 255],     // bright ivory-gold: teeth/tongue/oral
            SliceLayer::Hair => [245, 145, 65, 255],      // warm amber: hair/beard/brows
            SliceLayer::Prop => [145, 235, 115, 255],     // mint green: held weapon/prop
            SliceLayer::Reference => [235, 90, 215, 255], // magenta: reference contour
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SliceLayer::Primary => "skin/body",
            SliceLayer::Oral => "oral/teeth",
            SliceLayer::Hair => "hair/beard",
            SliceLayer::Prop => "prop/gear",
            SliceLayer::Reference => "reference",
        }
    }
}

/// One exact 2D contour line segment on the cutting plane (in millimetres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceSegment {
    pub a_mm: [f32; 2],
    pub b_mm: [f32; 2],
    pub layer: SliceLayer,
}

/// Complete cross-section extraction result.
#[derive(Clone, Debug)]
pub struct SliceData {
    pub plane: SlicePlane,
    pub segments: Vec<SliceSegment>,
    pub u_min_mm: f32,
    pub u_max_mm: f32,
    pub v_min_mm: f32,
    pub v_max_mm: f32,
    pub layer_counts: BTreeMap<SliceLayer, usize>,
}

impl SliceData {
    pub fn span_u_mm(&self) -> f32 {
        (self.u_max_mm - self.u_min_mm).max(0.0)
    }

    pub fn span_v_mm(&self) -> f32 {
        (self.v_max_mm - self.v_min_mm).max(0.0)
    }

    pub fn to_json(&self) -> Json {
        let mut layers = Vec::new();
        for (&layer, &count) in &self.layer_counts {
            layers.push((layer.label(), Json::from(count)));
        }
        Json::obj([
            ("plane", Json::from(self.plane.name())),
            ("plane_offset_mm", Json::from(round2(self.plane.offset_mm()))),
            ("segment_count", Json::from(self.segments.len())),
            ("u_min_mm", Json::from(round2(self.u_min_mm))),
            ("u_max_mm", Json::from(round2(self.u_max_mm))),
            ("v_min_mm", Json::from(round2(self.v_min_mm))),
            ("v_max_mm", Json::from(round2(self.v_max_mm))),
            ("span_u_mm", Json::from(round2(self.span_u_mm()))),
            ("span_v_mm", Json::from(round2(self.span_v_mm()))),
            ("layers", Json::obj(layers)),
        ])
    }
}

/// Classifies a submesh/material name into its diagnostic [`SliceLayer`].
pub fn classify_submesh_layer(submesh_name: &str, mat_name: &str) -> SliceLayer {
    let s = submesh_name.to_ascii_lowercase();
    let m = mat_name.to_ascii_lowercase();
    if s.contains("oral") || m.contains("oral") || s.contains("teeth") || s.contains("tongue") {
        SliceLayer::Oral
    } else if s.contains("hair")
        || s.contains("beard")
        || s.contains("brow")
        || s.contains("lash")
        || s.contains("pilus")
        || m.contains("hair")
        || m.contains("beard")
        || m.contains("pilus")
    {
        SliceLayer::Hair
    } else if s.contains("spear")
        || s.contains("weapon")
        || s.contains("cloth")
        || s.contains("loin")
        || m.contains("wood")
        || m.contains("bronze")
        || m.contains("linen")
    {
        SliceLayer::Prop
    } else {
        SliceLayer::Primary
    }
}

/// Extracts exact triangle-plane intersection segments from `positions` + `asset.geometry.indices`
/// (optionally clipped to a 3D focus box `focus_box = (min_m, max_m)`).
pub fn extract_slice(
    asset: &AssetIR,
    positions: &[[f32; 3]],
    plane: SlicePlane,
    focus_box: Option<([f32; 3], [f32; 3])>,
    reference: Option<(&AssetIR, &[[f32; 3]])>,
) -> SliceData {
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let mut tri_layer = vec![SliceLayer::Primary; tris.len()];
    for sm in &asset.geometry.submeshes {
        let mat_name = asset
            .materials
            .get(sm.material_index)
            .map_or("", |m| m.name.as_str());
        let layer = classify_submesh_layer(&sm.name, mat_name);
        let start = (sm.first_index / 3) as usize;
        let end = ((sm.first_index + sm.index_count) / 3) as usize;
        for slot in tri_layer.iter_mut().take(end.min(tris.len())).skip(start) {
            *slot = layer;
        }
    }

    let mut segments = Vec::new();
    let mut layer_counts: BTreeMap<SliceLayer, usize> = BTreeMap::new();
    let mut u_min = f32::INFINITY;
    let mut u_max = f32::NEG_INFINITY;
    let mut v_min = f32::INFINITY;
    let mut v_max = f32::NEG_INFINITY;

    let mut push_tri_slice = |p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], layer: SliceLayer| {
        if let Some((bmin, bmax)) = focus_box {
            let tmin = [p0[0].min(p1[0]).min(p2[0]), p0[1].min(p1[1]).min(p2[1]), p0[2].min(p1[2]).min(p2[2])];
            let tmax = [p0[0].max(p1[0]).max(p2[0]), p0[1].max(p1[1]).max(p2[1]), p0[2].max(p1[2]).max(p2[2])];
            if tmax[0] < bmin[0] || tmin[0] > bmax[0] || tmax[1] < bmin[1] || tmin[1] > bmax[1] || tmax[2] < bmin[2] || tmin[2] > bmax[2] {
                return;
            }
        }
        if let Some((a, b)) = intersect_tri_plane(p0, p1, p2, plane) {
            let a_mm = plane.project_mm(a);
            let b_mm = plane.project_mm(b);
            let du = b_mm[0] - a_mm[0];
            let dv = b_mm[1] - a_mm[1];
            if du * du + dv * dv < 1e-6 {
                return;
            }
            u_min = u_min.min(a_mm[0]).min(b_mm[0]);
            u_max = u_max.max(a_mm[0]).max(b_mm[0]);
            v_min = v_min.min(a_mm[1]).min(b_mm[1]);
            v_max = v_max.max(a_mm[1]).max(b_mm[1]);
            *layer_counts.entry(layer).or_insert(0) += 1;
            segments.push(SliceSegment { a_mm, b_mm, layer });
        }
    };

    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < positions.len() && b < positions.len() && c < positions.len() {
            push_tri_slice(positions[a], positions[b], positions[c], tri_layer[ti]);
        }
    }

    if let Some((ref_asset, ref_pos)) = reference {
        for &t in ref_asset.geometry.indices.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < ref_pos.len() && b < ref_pos.len() && c < ref_pos.len() {
                push_tri_slice(ref_pos[a], ref_pos[b], ref_pos[c], SliceLayer::Reference);
            }
        }
    }

    if !u_min.is_finite() {
        u_min = -50.0;
        u_max = 50.0;
        v_min = -50.0;
        v_max = 50.0;
    }

    SliceData { plane, segments, u_min_mm: u_min, u_max_mm: u_max, v_min_mm: v_min, v_max_mm: v_max, layer_counts }
}

/// Renders [`SliceData`] onto a calibrated engineering millimeter-grid [`Canvas`].
pub fn render_slice_panel(
    slice: &SliceData,
    width: u32,
    height: u32,
    landmarks_3d: &[(&str, [f32; 3])],
    title: &str,
) -> Canvas {
    let mut c = Canvas::new(width, height, [13, 16, 22, 255]);
    let pad_l = 18i32;
    let pad_r = 16i32;
    let pad_t = 34i32;
    let pad_b = 34i32;
    let plot_w = (width as i32 - pad_l - pad_r).max(32) as f32;
    let plot_h = (height as i32 - pad_t - pad_b).max(32) as f32;

    let uc = 0.5 * (slice.u_min_mm + slice.u_max_mm);
    let vc = 0.5 * (slice.v_min_mm + slice.v_max_mm);
    let span_u = slice.span_u_mm().max(20.0) * 1.18;
    let span_v = slice.span_v_mm().max(20.0) * 1.18;
    let px_per_mm = (plot_w / span_u).min(plot_h / span_v).max(1e-3);
    let cx = pad_l as f32 + plot_w * 0.5;
    let cy = pad_t as f32 + plot_h * 0.5;

    let to_px = |u_mm: f32, v_mm: f32| -> (i32, i32) {
        (
            dmath::round(cx + (u_mm - uc) * px_per_mm) as i32,
            dmath::round(cy - (v_mm - vc) * px_per_mm) as i32,
        )
    };

    // Adaptive millimeter grid spacing: 10 mm major (or 25/50/100 mm for huge spans).
    let major_mm = if span_u.max(span_v) > 600.0 {
        100.0
    } else if span_u.max(span_v) > 260.0 {
        50.0
    } else if span_u.max(span_v) > 120.0 {
        20.0
    } else {
        10.0
    };
    let u_lo = uc - (plot_w * 0.5) / px_per_mm;
    let u_hi = uc + (plot_w * 0.5) / px_per_mm;
    let v_lo = vc - (plot_h * 0.5) / px_per_mm;
    let v_hi = vc + (plot_h * 0.5) / px_per_mm;

    let mut gu = dmath::floor(u_lo / major_mm) * major_mm;
    while gu <= u_hi {
        let (gx, _) = to_px(gu, vc);
        let col = if gu.abs() < 0.01 { [55, 72, 95, 255] } else { [26, 33, 45, 255] };
        c.draw_line_2d(gx, pad_t, gx, height as i32 - pad_b, col);
        gu += major_mm;
    }
    let mut gv = dmath::floor(v_lo / major_mm) * major_mm;
    while gv <= v_hi {
        let (_, gy) = to_px(uc, gv);
        let col = if gv.abs() < 0.01 { [55, 72, 95, 255] } else { [26, 33, 45, 255] };
        c.draw_line_2d(pad_l, gy, width as i32 - pad_r, gy, col);
        gv += major_mm;
    }

    // Draw contour segments layered so oral/teeth and reference sit visibly over skin.
    for layer in [
        SliceLayer::Hair,
        SliceLayer::Prop,
        SliceLayer::Primary,
        SliceLayer::Oral,
        SliceLayer::Reference,
    ] {
        let col = layer.color();
        for seg in &slice.segments {
            if seg.layer != layer {
                continue;
            }
            let (x0, y0) = to_px(seg.a_mm[0], seg.a_mm[1]);
            let (x1, y1) = to_px(seg.b_mm[0], seg.b_mm[1]);
            c.draw_line_2d(x0, y0, x1, y1, col);
            if matches!(layer, SliceLayer::Primary | SliceLayer::Oral) {
                // Crisp 2px readability on hero anatomical contours.
                c.draw_line_2d(x0 + 1, y0, x1 + 1, y1, col);
            }
        }
    }

    // Plot nearby landmarks projected onto the slice plane with bilateral deduplication on
    // near-midline sagittal cuts and generous vertical staggering so every callout stays legible.
    let is_mid_sagittal = matches!(slice.plane, SlicePlane::SagittalX(x0) if x0.abs() < 0.005);
    let max_plane_dist = if is_mid_sagittal { 0.015 } else { 0.020 };
    let mut placed: Vec<(&str, i32, i32)> = Vec::new();
    for &(name, p) in landmarks_3d {
        if slice.plane.signed_dist(p).abs() > max_plane_dist {
            continue;
        }
        // Skip duplicate right-side landmarks on midline sagittal views (`_r` mirrors `_l`).
        if is_mid_sagittal && (name.ends_with("_r") || name.contains("_r.")) {
            continue;
        }
        let uv = slice.plane.project_mm(p);
        let (lx, ly) = to_px(uv[0], uv[1]);
        if lx < pad_l || lx > width as i32 - pad_r || ly < pad_t || ly > height as i32 - pad_b {
            continue;
        }
        // Skip duplicate labels landing on virtually the same projected pixel.
        if placed.iter().any(|&(_, px, py)| (px - lx).abs() <= 3 && (py - ly).abs() <= 3) {
            continue;
        }
        c.fill_rect(lx - 2, ly - 2, 5, 5, [255, 95, 95, 255]);
        let short = name.rsplit('.').next().unwrap_or(name);
        placed.push((short, lx, ly));
    }
    placed.sort_by_key(|&(_, _, y)| y);
    let mut last_label_y = pad_t - 12;
    for (short, lx, ly) in placed {
        let draw_y = (ly - 3).max(last_label_y + 11);
        if draw_y > height as i32 - pad_b - 9 {
            continue;
        }
        last_label_y = draw_y;
        let tx = (lx + 10).min(width as i32 - pad_r - (short.len() as i32) * 6 - 2).max(pad_l + 2);
        if (draw_y - (ly - 3)).abs() > 2 || tx > lx + 4 {
            c.draw_line_2d(lx + 2, ly, tx - 2, draw_y + 3, [95, 115, 138, 255]);
        }
        c.draw_text(tx, draw_y, short, [235, 210, 140, 255], 1);
    }

    // Header & footer callouts.
    let (ax_u, ax_v) = slice.plane.axis_labels();
    c.draw_text(10, 8, title, [242, 200, 95, 255], 1);
    let sub = format!(
        "{} = {:.1} MM | GRID {:.0} MM | {} SEGS",
        slice.plane.name(),
        slice.plane.offset_mm(),
        major_mm,
        slice.segments.len()
    );
    c.draw_text(10, 20, &sub, [155, 175, 200, 255], 1);
    let foot = format!(
        "{ax_u} {:.1} | {ax_v} {:.1}",
        slice.span_u_mm(),
        slice.span_v_mm()
    );
    c.draw_text(10, height as i32 - 22, &foot, [185, 210, 235, 255], 1);
    // Compact layer legend at bottom right.
    c.fill_rect(width as i32 - 148, height as i32 - 12, 8, 6, SliceLayer::Primary.color());
    c.draw_text(width as i32 - 137, height as i32 - 13, "SKIN", [185, 205, 225, 255], 1);
    c.fill_rect(width as i32 - 102, height as i32 - 12, 8, 6, SliceLayer::Oral.color());
    c.draw_text(width as i32 - 91, height as i32 - 13, "TEETH", [245, 230, 170, 255], 1);
    c.fill_rect(width as i32 - 48, height as i32 - 12, 8, 6, SliceLayer::Hair.color());
    c.draw_text(width as i32 - 37, height as i32 - 13, "HAIR", [245, 165, 95, 255], 1);
    c.draw_rect_outline(0, 0, width as i32, height as i32, [45, 56, 72, 255]);
    c
}

/// Exact intersection segment of triangle `(p0, p1, p2)` with `plane` (`None` if non-crossing).
fn intersect_tri_plane(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], plane: SlicePlane) -> Option<([f32; 3], [f32; 3])> {
    let d0 = plane.signed_dist(p0);
    let d1 = plane.signed_dist(p1);
    let d2 = plane.signed_dist(p2);
    let mut hits = [[0.0f32; 3]; 3];
    let mut n = 0usize;
    let edges = [(p0, d0, p1, d1), (p1, d1, p2, d2), (p2, d2, p0, d0)];
    for (a, da, b, db) in edges {
        if (da >= 0.0 && db < 0.0) || (da < 0.0 && db >= 0.0) {
            let denom = da - db;
            if denom.abs() > 1e-12 {
                let t = (da / denom).clamp(0.0, 1.0);
                hits[n] = [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ];
                n += 1;
                if n == 2 {
                    return Some((hits[0], hits[1]));
                }
            }
        }
    }
    None
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (dmath::round(v * 100.0) / 100.0) as f64
}
