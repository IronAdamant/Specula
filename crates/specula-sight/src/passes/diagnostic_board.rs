//! Unified FEM-style 4-Panel Diagnostic Sight Board (`diagnostic_board`).
//!
//! Pairs three analytical engineering views (`01 LAGRANGIAN MESH` wireframe + per-vertex heatmap,
//! `02 CLAY FORM + NODES` untextured geometry, `03 SAGITTAL / AXIAL SECTION` 10-mm grid slice),
//! a structured exact-caliper telemetry strip, and a full-width `IN-GAME · REAL TIME` render
//! panel — emitting both a deterministic PNG and machine-readable `specula_core::Json` calipers.

use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::geom::{bounds_of_positions, resolve_socket_world, skin_positions, PoseSpec};
use crate::passes::diagnostic_caliper::{evaluate_calipers, CaliperReport, HeatmapField};
use crate::passes::diagnostic_slice::{
    classify_submesh_layer, extract_slice, render_slice_panel, SliceLayer, SlicePlane,
};
use crate::passes::optical_audit::audit_realtime_frame;
use crate::raster::{heatmap_bgr, Camera, Canvas, Rgba8};
use crate::SightPassOutput;

const BG_OUTER: Rgba8 = [10, 12, 17, 255];
const BG_PANEL: Rgba8 = [14, 17, 24, 255];
const BORDER: Rgba8 = [45, 56, 72, 255];
const AMBER: Rgba8 = [242, 198, 86, 255];
const CYAN: Rgba8 = [85, 222, 242, 255];
const MUTED: Rgba8 = [150, 168, 192, 255];
const CLAY_BASE: Rgba8 = [196, 200, 208, 255];
const LIGHT_KEY: [f32; 3] = [0.42, 0.72, 0.55];
const WIRE_COLOR: Rgba8 = [215, 245, 255, 88];
const NODE_COLOR: Rgba8 = [255, 92, 92, 255];

/// Optional injected real-time RGBA8 frame (e.g. from Specula's Vulkan renderer).
#[derive(Clone, Copy, Debug)]
pub struct RealtimeFrame<'a> {
    pub rgba: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub caption: &'a str,
}

/// Configuration for [`render_diagnostic_board`].
#[derive(Clone, Debug)]
pub struct DiagnosticOptions<'a> {
    /// Total board width in pixels (clamped `768..=1920`, default `1536`).
    pub width: u32,
    /// Optional pose applied via LBS before measurement and rendering.
    pub pose: Option<&'a PoseSpec>,
    /// Scalar field driving Panel `01 LAGRANGIAN MESH`.
    pub field: HeatmapField,
    /// Optional 3D focus box `(min_m, max_m)` (e.g. head/hand region) so cameras and metrics zoom cleanly.
    pub focus_box: Option<([f32; 3], [f32; 3])>,
    /// Optional explicit camera orbit `(azimuth_deg, elevation_deg, fov_y_deg)` for Panels 01 & 02.
    pub view_orbit_deg: (f32, f32, f32),
    /// Cutting plane for Panel `03` (defaults to `SagittalX(focus_center_x)`).
    pub slice_plane: Option<SlicePlane>,
    /// Optional reference asset for signed-error heatmap and magenta slice contour overlay.
    pub reference: Option<&'a AssetIR>,
    /// Optional target millimeter calipers for automatic delta ranking.
    pub targets_mm: BTreeMap<String, f32>,
    /// Optional real-time Vulkan PBR frame displayed in the bottom `IN-GAME · REAL TIME` panel.
    pub realtime: Option<RealtimeFrame<'a>>,
    /// If true, hide hair/beard layers in Panel 02 (Clay) so bare anatomical skin/skull form is 100% unobstructed.
    pub clay_hide_hair: bool,
}

impl<'a> Default for DiagnosticOptions<'a> {
    fn default() -> Self {
        Self {
            width: 1536,
            pose: None,
            field: HeatmapField::SurfaceCurvature,
            focus_box: None,
            view_orbit_deg: (22.0, 6.0, 28.0),
            slice_plane: None,
            reference: None,
            targets_mm: BTreeMap::new(),
            realtime: None,
            clay_hide_hair: true,
        }
    }
}

/// Default entry point used by `PassKind::DiagnosticBoard` (pure CPU, works on any `AssetIR`).
pub fn run(
    asset: &AssetIR,
    target: Option<&AssetIR>,
    pose: Option<&PoseSpec>,
    size: u32,
) -> SightPassOutput {
    let field = if target.is_some() {
        HeatmapField::SignedErrorMm
    } else if pose.is_some() {
        HeatmapField::DisplacementMm
    } else {
        HeatmapField::SurfaceCurvature
    };
    let opts = DiagnosticOptions {
        width: size.saturating_mul(2).clamp(768, 1536),
        pose,
        field,
        reference: target,
        ..DiagnosticOptions::default()
    };
    render_diagnostic_board(asset, &opts)
}

/// Renders the complete 4-panel FEM-style Diagnostic Sight Board + exact millimeter caliper JSON.
pub fn render_diagnostic_board(asset: &AssetIR, opts: &DiagnosticOptions<'_>) -> SightPassOutput {
    let total_w = opts.width.clamp(768, 1920);
    let panel_w = total_w / 3;
    let board_w = panel_w * 3;
    let header_h = 44u32;
    let top_h = ((panel_w as f32) * 0.84) as u32;
    let strip_h = 116u32;
    let bottom_h = opts
        .realtime
        .map_or(((board_w as f32) * 0.30) as u32, |rt| {
            let max_h = ((board_w as f32) * 0.44) as u32;
            let scaled = if rt.width > 0 {
                ((rt.height as u64 * (board_w - 24) as u64) / rt.width as u64) as u32
            } else {
                max_h
            };
            scaled.clamp(240, max_h) + 32
        });
    let board_h = header_h + top_h + strip_h + bottom_h;

    let rest_pos = &asset.geometry.positions;
    let posed_pos = match opts.pose {
        Some(p) => skin_positions(asset, p),
        None => rest_pos.clone(),
    };
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;

    // Classify every triangle into Skin/Oral/Hair/Prop so Clay view can strip hair camouflage cleanly.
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

    // Compute camera framing around focus_box (or full mesh bounds).
    let (bmin, bmax, center, radius) = match opts.focus_box {
        Some((lo, hi)) => {
            let c = math3::scale(math3::add(lo, hi), 0.5);
            let r = (math3::length(math3::sub(hi, lo)) * 0.5).max(0.02);
            (lo, hi, c, r)
        }
        None => bounds_of_positions(&posed_pos),
    };
    let _ = (bmin, bmax);
    let (az, el, fov) = opts.view_orbit_deg;
    let cam = Camera::from_orbit(center, radius * 0.92, az, el, fov);

    // Resolve landmark sockets for node overlays & sagittal annotations.
    let landmarks: Vec<(&str, [f32; 3])> = asset
        .sockets
        .iter()
        .map(|s| {
            let (p, _, _) = resolve_socket_world(asset, s);
            (s.name.as_str(), p)
        })
        .collect();

    // Panel 03: Exact mathematical plane slice.
    let plane = opts.slice_plane.unwrap_or(SlicePlane::SagittalX(center[0]));
    let ref_slice = opts.reference.map(|r| (r, r.geometry.positions.as_slice()));
    let slice = extract_slice(asset, &posed_pos, plane, opts.focus_box, ref_slice);
    let p03 = render_slice_panel(&slice, panel_w, top_h, &landmarks, "03 CROSS-SECTION SLICE");

    // Exact millimeter calipers + per-vertex heatmap scalar field.
    let report = evaluate_calipers(
        asset,
        rest_pos,
        &posed_pos,
        &opts.field,
        opts.focus_box,
        Some(&slice),
        opts.reference,
        &opts.targets_mm,
    );

    // Panel 01: Wireframe + Smooth Per-Vertex Heatmap (`01 LAGRANGIAN MESH`).
    let p01 = render_heatmap_wireframe_panel(
        &posed_pos,
        tris,
        &tri_layer,
        &report,
        &cam,
        panel_w,
        top_h,
        opts.focus_box,
        opts.clay_hide_hair,
        &landmarks,
    );

    // Panel 02: Untextured Sculpt Clay + Landmark Nodes (`02 CLAY FORM + NODES`).
    let p02 = render_clay_panel(
        &posed_pos,
        tris,
        &tri_layer,
        &cam,
        panel_w,
        top_h,
        opts.focus_box,
        opts.clay_hide_hair,
        &landmarks,
    );

    // Assemble unified board.
    let mut board = Canvas::new(board_w, board_h, BG_OUTER);
    draw_header_bar(&mut board, asset, opts, &report, board_w, header_h);
    board.blit(0, header_h, &p01);
    board.blit(panel_w, header_h, &p02);
    board.blit(panel_w * 2, header_h, &p03);
    draw_telemetry_strip(&mut board, &report, 0, header_h + top_h, board_w, strip_h);
    draw_bottom_realtime(
        &mut board,
        &posed_pos,
        tris,
        &tri_layer,
        center,
        radius,
        opts.realtime,
        0,
        header_h + top_h + strip_h,
        board_w,
        bottom_h,
    );

    let mut metric_fields = vec![
        ("asset_id", Json::from(asset.id.as_str())),
        ("pose", Json::from(opts.pose.map_or("rest", |p| p.name.as_str()))),
        ("board_width", Json::from(board_w)),
        ("board_height", Json::from(board_h)),
        ("calipers_report", report.to_json()),
        ("slice", slice.to_json()),
    ];
    if let Some(rt) = opts.realtime {
        let opt = audit_realtime_frame(rt);
        metric_fields.push(("optical_audit", opt.to_json()));
    }
    let metrics = Json::obj(metric_fields);
    SightPassOutput::from_canvas("diagnostic_board", &board, metrics)
}

#[allow(clippy::too_many_arguments)]
fn render_heatmap_wireframe_panel(
    positions: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_layer: &[SliceLayer],
    report: &CaliperReport,
    cam: &Camera,
    width: u32,
    height: u32,
    focus_box: Option<([f32; 3], [f32; 3])>,
    hide_hair: bool,
    landmarks: &[(&str, [f32; 3])],
) -> Canvas {
    let mut c = Canvas::new(width, height, BG_PANEL);
    let nv = positions.len();
    let v_lo = if report.field_min < 0.0 { report.field_min } else { 0.0 };
    let v_hi = report.field_max.max(v_lo + 1e-4);
    let span = (v_hi - v_lo).max(1e-4);

    let in_focus = |p: [f32; 3]| -> bool {
        let Some((bmin, bmax)) = focus_box else {
            return true;
        };
        let pad = 0.04;
        p[0] >= bmin[0] - pad
            && p[0] <= bmax[0] + pad
            && p[1] >= bmin[1] - pad
            && p[1] <= bmax[1] + pad
            && p[2] >= bmin[2] - pad
            && p[2] <= bmax[2] + pad
    };

    // Pass 1: Smooth lit per-vertex heatmap fill.
    let mut drawn_tris: Vec<[usize; 3]> = Vec::new();
    for (ti, &t) in tris.iter().enumerate() {
        if hide_hair && tri_layer[ti] == SliceLayer::Hair {
            continue;
        }
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || d >= nv {
            continue;
        }
        if !in_focus(positions[a]) && !in_focus(positions[b]) && !in_focus(positions[d]) {
            continue;
        }
        let ca = heatmap_bgr((report.vertex_values[a] - v_lo) / span);
        let cb = heatmap_bgr((report.vertex_values[b] - v_lo) / span);
        let cd = heatmap_bgr((report.vertex_values[d] - v_lo) / span);
        c.draw_triangle_heatmap_lit(cam, [positions[a], positions[b], positions[d]], [ca, cb, cd], LIGHT_KEY);
        drawn_tris.push([a, b, d]);
    }

    // Pass 2: Crisp Z-biased triangle wireframe edges (throttled safely if > 24k tris).
    let wire_stride = (drawn_tris.len() / 16_000).max(1);
    for (i, &[a, b, d]) in drawn_tris.iter().enumerate() {
        if i % wire_stride != 0 {
            continue;
        }
        c.draw_line_3d(cam, positions[a], positions[b], WIRE_COLOR, true, 0.0018);
        c.draw_line_3d(cam, positions[b], positions[d], WIRE_COLOR, true, 0.0018);
        c.draw_line_3d(cam, positions[d], positions[a], WIRE_COLOR, true, 0.0018);
    }

    // Pass 3: Highlight field hotspot + key landmark dots.
    draw_landmark_dots(&mut c, cam, landmarks, focus_box);
    let hot_m = math3::scale(report.hotspot_xyz_mm, 0.001);
    if let Some(sp) = cam.project_view(cam.to_view(hot_m), width, height) {
        let hx = dmath::round(sp.x) as i32;
        let hy = dmath::round(sp.y) as i32;
        c.draw_rect_outline(hx - 4, hy - 4, 9, 9, [255, 255, 255, 255]);
        c.fill_rect(hx - 2, hy - 2, 5, 5, [255, 65, 65, 255]);
    }

    // Header & colorbar.
    c.draw_text(10, 8, "01 LAGRANGIAN MESH", AMBER, 1);
    c.draw_text(10, 20, &report.field_title, MUTED, 1);
    let lo_lbl = format!("{:.1}", v_lo);
    let hi_lbl = format!("{:.1} {}", v_hi, report.field_unit);
    c.draw_colorbar(12, height as i32 - 26, (width as i32 / 2).clamp(90, 180), 8, &lo_lbl, &hi_lbl);
    let readout = format!("MAX {:.1} {}", report.field_max, report.field_unit);
    let rw = (readout.chars().count() as i32) * 6;
    c.draw_text(width as i32 - rw - 10, height as i32 - 20, &readout, CYAN, 1);
    c.draw_rect_outline(0, 0, width as i32, height as i32, BORDER);
    c
}

#[allow(clippy::too_many_arguments)]
fn render_clay_panel(
    positions: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_layer: &[SliceLayer],
    cam: &Camera,
    width: u32,
    height: u32,
    focus_box: Option<([f32; 3], [f32; 3])>,
    hide_hair: bool,
    landmarks: &[(&str, [f32; 3])],
) -> Canvas {
    let mut c = Canvas::new(width, height, BG_PANEL);
    let nv = positions.len();
    let in_focus = |p: [f32; 3]| -> bool {
        let Some((bmin, bmax)) = focus_box else {
            return true;
        };
        let pad = 0.04;
        p[0] >= bmin[0] - pad
            && p[0] <= bmax[0] + pad
            && p[1] >= bmin[1] - pad
            && p[1] <= bmax[1] + pad
            && p[2] >= bmin[2] - pad
            && p[2] <= bmax[2] + pad
    };

    for (ti, &t) in tris.iter().enumerate() {
        if hide_hair && tri_layer[ti] == SliceLayer::Hair {
            continue;
        }
        let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || d >= nv {
            continue;
        }
        if !in_focus(positions[a]) && !in_focus(positions[b]) && !in_focus(positions[d]) {
            continue;
        }
        let base = match tri_layer[ti] {
            SliceLayer::Oral => [242, 234, 210, 255],
            SliceLayer::Hair => [118, 108, 102, 255],
            _ => CLAY_BASE,
        };
        c.draw_triangle_lit(cam, [positions[a], positions[b], positions[d]], base, LIGHT_KEY);
    }

    draw_landmark_dots(&mut c, cam, landmarks, focus_box);
    c.draw_text(10, 8, "02 CLAY FORM + NODES", AMBER, 1);
    let sub = if hide_hair {
        "UNTEXTURED ANATOMY (HAIR STRIPPED)"
    } else {
        "UNTEXTURED GEOMETRY + LANDMARKS"
    };
    c.draw_text(10, 20, sub, MUTED, 1);
    c.draw_rect_outline(0, 0, width as i32, height as i32, BORDER);
    c
}

fn draw_landmark_dots(
    c: &mut Canvas,
    cam: &Camera,
    landmarks: &[(&str, [f32; 3])],
    focus_box: Option<([f32; 3], [f32; 3])>,
) {
    for &(_, p) in landmarks {
        if let Some((bmin, bmax)) = focus_box {
            if p[0] < bmin[0] || p[0] > bmax[0] || p[1] < bmin[1] || p[1] > bmax[1] || p[2] < bmin[2] || p[2] > bmax[2] {
                continue;
            }
        }
        let v = cam.to_view(p);
        if let Some(sp) = cam.project_view(v, c.width, c.height) {
            let px = dmath::round(sp.x) as i32;
            let py = dmath::round(sp.y) as i32;
            if px >= 2 && py >= 2 && px < c.width as i32 - 2 && py < c.height as i32 - 2 {
                let idx = py as usize * c.width as usize + px as usize;
                if sp.depth <= c.depth[idx] + 0.015 {
                    c.fill_rect(px - 1, py - 1, 3, 3, NODE_COLOR);
                }
            }
        }
    }
}

fn draw_header_bar(
    board: &mut Canvas,
    asset: &AssetIR,
    opts: &DiagnosticOptions<'_>,
    report: &CaliperReport,
    w: u32,
    h: u32,
) {
    board.fill_rect(0, 0, w as i32, h as i32, [12, 15, 21, 255]);
    let title = format!("SPECULA DIAGNOSTIC SIGHT :: {}", asset.id.to_ascii_uppercase());
    board.draw_text(12, 8, &title, [240, 245, 252, 255], 2);
    let sub = format!(
        "POSE: {}  |  FIELD: {}  |  HOTSPOT ({:.1}, {:.1}, {:.1}) MM",
        opts.pose.map_or("REST", |p| p.name.as_str()).to_ascii_uppercase(),
        report.field_title,
        report.hotspot_xyz_mm[0],
        report.hotspot_xyz_mm[1],
        report.hotspot_xyz_mm[2],
    );
    board.draw_text(12, 28, &sub, MUTED, 1);
    let stats = format!(
        "{} TRIS  |  {} VERTS  |  {} JOINTS  |  EDGE {:.1} MM",
        report.triangle_count, report.vertex_count, report.joint_count, report.edge_median_mm
    );
    let sw = (stats.chars().count() as i32) * 6;
    board.draw_text(w as i32 - sw - 12, 14, &stats, CYAN, 1);
    board.draw_line_2d(0, h as i32 - 1, w as i32 - 1, h as i32 - 1, BORDER);
}

fn draw_telemetry_strip(
    board: &mut Canvas,
    report: &CaliperReport,
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
) {
    let xi = x0 as i32;
    let yi = y0 as i32;
    let wi = w as i32;
    let hi = h as i32;
    board.fill_rect(xi, yi, wi, hi, [13, 16, 23, 255]);
    board.draw_rect_outline(xi, yi, wi, hi, BORDER);
    let split = xi + (wi * 62) / 100;
    board.draw_line_2d(split, yi, split, yi + hi - 1, BORDER);

    board.draw_text(xi + 12, yi + 8, "EXACT 3D MILLIMETER CALIPERS (FOCUS-PRIORITIZED)", AMBER, 1);
    let col_w = ((split - xi - 24) / 2).max(160);
    // Prioritize high-signal expression, facial-plane, hair-clearance & back-reference calipers
    // instead of dumping the first 12 alphabetically (which hid face calipers behind body stats).
    const PRIORITY_KEYS: &[&str] = &[
        "expr_mouth_aperture_height_mm",
        "expr_mouth_aperture_width_mm",
        "expr_upper_teeth_exposed_mm",
        "expr_lower_teeth_exposed_mm",
        "expr_lip_flare_over_teeth_mm",
        "orbital_socket_depth_mm",
        "temporal_fossa_recess_mm",
        "brow_signed_clear_mm",
        "mustache_signed_clear_mm",
        "temple_bare_coverage_pct",
        "back_edge_median_mm",
        "trunk_back_ref_rms_mm",
    ];
    let mut display_cals: Vec<&crate::passes::diagnostic_caliper::CaliperEntry> = Vec::with_capacity(12);
    for &k in PRIORITY_KEYS {
        if let Some(c) = report.calipers.iter().find(|c| c.name == k) {
            display_cals.push(c);
        }
    }
    for c in &report.calipers {
        if display_cals.len() >= 12 {
            break;
        }
        if !display_cals.iter().any(|x| x.name == c.name) {
            display_cals.push(c);
        }
    }
    for (idx, cal) in display_cals.into_iter().take(12).enumerate() {
        let col = (idx / 6) as i32;
        let row = (idx % 6) as i32;
        let tx = xi + 12 + col * col_w;
        let ty = yi + 24 + row * 14;
        let unit = if cal.name.ends_with("_pct") {
            "%"
        } else if cal.name.ends_with("_deg") {
            "DEG"
        } else {
            "MM"
        };
        let line = if let (Some(t), Some(d)) = (cal.target_mm, cal.delta_mm) {
            format!("{:<24} {:6.1} {} (TGT {:5.1}, {:+5.1})", cal.name.to_ascii_uppercase(), cal.measured_mm, unit, t, d)
        } else {
            format!("{:<24} {:6.1} {}", cal.name.to_ascii_uppercase(), cal.measured_mm, unit)
        };
        let col_fg = match cal.delta_mm {
            Some(d) if d.abs() > 3.0 => [255, 110, 95, 255],
            Some(d) if d.abs() > 1.5 => AMBER,
            _ => [205, 220, 238, 255],
        };
        board.draw_text(tx, ty, &line, col_fg, 1);
    }

    board.draw_text(split + 12, yi + 8, "FIELD SUMMARY & TOP DEVIATIONS", AMBER, 1);
    let headline = format!(
        "P95: {:.2} {}   MAX: {:.2} {}",
        report.field_p95, report.field_unit, report.field_max, report.field_unit
    );
    board.draw_text(split + 12, yi + 24, &headline, CYAN, 2);
    if report.ranked_deviations.is_empty() {
        let note = format!(
            "EDGE RES: MEDIAN {:.2} MM  |  P95 {:.2} MM  |  NO TARGET SPECIFIED",
            report.edge_median_mm, report.edge_p95_mm
        );
        board.draw_text(split + 12, yi + 52, &note, MUTED, 1);
    } else {
        for (i, d) in report.ranked_deviations.iter().take(4).enumerate() {
            let line = format!(
                "#{}: {} {:+.1} MM (MEAS {:.1} VS {:.1})",
                i + 1,
                d.name.to_ascii_uppercase(),
                d.delta_mm.unwrap_or(0.0),
                d.measured_mm,
                d.target_mm.unwrap_or(0.0)
            );
            let fg = if d.delta_mm.unwrap_or(0.0).abs() > 3.0 {
                [255, 110, 95, 255]
            } else {
                AMBER
            };
            board.draw_text(split + 12, yi + 50 + (i as i32) * 14, &line, fg, 1);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bottom_realtime(
    board: &mut Canvas,
    positions: &[[f32; 3]],
    tris: &[[u32; 3]],
    tri_layer: &[SliceLayer],
    center: [f32; 3],
    radius: f32,
    realtime: Option<RealtimeFrame<'_>>,
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
) {
    board.fill_rect(x0 as i32, y0 as i32, w as i32, h as i32, [11, 13, 18, 255]);
    board.draw_rect_outline(x0 as i32, y0 as i32, w as i32, h as i32, BORDER);
    board.draw_label_badge(
        x0 as i32 + 12,
        y0 as i32 + 8,
        "IN-GAME · REAL TIME",
        [16, 18, 22, 255],
        AMBER,
    );

    if let Some(rt) = realtime {
        if !rt.caption.is_empty() {
            board.draw_text(x0 as i32 + 148, y0 as i32 + 10, rt.caption, MUTED, 1);
        }
        let dst_max_w = w.saturating_sub(24).max(1);
        let dst_max_h = h.saturating_sub(32).max(1);
        if rt.width > 0 && rt.height > 0 && rt.rgba.len() >= (rt.width as usize * rt.height as usize * 4) {
            let scale = (dst_max_w as f32 / rt.width as f32)
                .min(dst_max_h as f32 / rt.height as f32)
                .min(1.0);
            let dw = dmath::round(rt.width as f32 * scale).max(1.0) as u32;
            let dh = dmath::round(rt.height as f32 * scale).max(1.0) as u32;
            let ox = x0 + (w.saturating_sub(dw)) / 2;
            let oy = y0 + 26 + (dst_max_h.saturating_sub(dh)) / 2;
            for py in 0..dh {
                let sy = ((py as u64 * rt.height as u64) / dh as u64).min(rt.height as u64 - 1) as usize;
                for px in 0..dw {
                    let sx = ((px as u64 * rt.width as u64) / dw as u64).min(rt.width as u64 - 1) as usize;
                    let si = (sy * rt.width as usize + sx) * 4;
                    board.put_pixel(
                        (ox + px) as i32,
                        (oy + py) as i32,
                        [rt.rgba[si], rt.rgba[si + 1], rt.rgba[si + 2], 255],
                    );
                }
            }
        }
    } else {
        // Pure-CPU headless fallback: render clean Front / 3/4 / Side shaded strip.
        board.draw_text(x0 as i32 + 148, y0 as i32 + 10, "HEADLESS CPU SHADED TURNAROUND (FRONT / 3-4 / SIDE)", MUTED, 1);
        let tile_w = (w.saturating_sub(24)) / 3;
        let tile_h = h.saturating_sub(32).max(64);
        let views = [("FRONT", 0.0f32, 4.0f32), ("3/4", 35.0, 12.0), ("SIDE", 90.0, 2.0)];
        for (idx, (lbl, az, el)) in views.iter().enumerate() {
            let mut tile = Canvas::new(tile_w, tile_h, BG_PANEL);
            let cam = Camera::from_orbit(center, radius * 0.95, *az, *el, 32.0);
            for (ti, &t) in tris.iter().enumerate() {
                let (a, b, d) = (t[0] as usize, t[1] as usize, t[2] as usize);
                if a < positions.len() && b < positions.len() && d < positions.len() {
                    let col = match tri_layer[ti] {
                        SliceLayer::Oral => [240, 232, 212, 255],
                        SliceLayer::Hair => [72, 52, 42, 255],
                        SliceLayer::Prop => [175, 162, 138, 255],
                        _ => [202, 166, 144, 255],
                    };
                    tile.draw_triangle_lit(&cam, [positions[a], positions[b], positions[d]], col, LIGHT_KEY);
                }
            }
            tile.draw_text(8, 8, lbl, AMBER, 1);
            board.blit(x0 + 12 + tile_w * idx as u32, y0 + 26, &tile);
        }
    }
}
