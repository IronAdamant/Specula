//! Anti-Gaming 9-View Perspective Seam Cone & 3D Rim Clearance Pass (`seam_cone`).
//!
//! Evaluates inter-part seams across a 9-view perspective cone (`0°`, `±10°` pitch, `±15°` yaw,
//! and all 4 `(±10°, ±15°)` diagonals) anchored to the seam's local SE(3)-invariant OBB frame:
//! - Hard resolution floor `px_per_mm >= min_px_per_mm` (default `2.0`); reports explicit
//!   `under_resolved: true` and `passed: false` when below floor (never a false 0-px pass).
//! - Strictly part/semantic ID + depth buffer leak detection (immune to RGB camouflage).
//! - Direct 3D rim-to-rim clearance, signed adjacent-pixel depth-step (`seam_band_step_mm` vs
//!   `tile_step_mm`), interpenetration, and normal-flip checks with full 3D [`SightHotspot`]s.
//! - Compact [`SeamBasis`] (`n, t, b, yaw_pos, pitch_pos`) unit vectors for unambiguous orientation.
//! - Typed [`SeamExpectation`]: `SealedOccluder`, `ContactBand`, and `GapBand`.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet` only, `#![forbid(unsafe_code)]`).

#[path = "seam_cone_geom.rs"]
mod geom_impl;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};

use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::raster::{Canvas, Rgba8};
use geom_impl::{
    assign_tri_part_ids, build_seam_frame, collect_part_tris, compute_3d_rim_metrics,
    make_cone_camera, rasterize_cone_tile, rasterize_target_area,
};

/// 9-view perspective cone layout `(label, yaw_deg, pitch_deg)` arranged as a 3×3 contact sheet.
pub const SEAM_CONE_ANGLES: [(&str, f32, f32); 9] = [
    ("Y-15_P+10", -15.0, 10.0),
    ("Y0_P+10", 0.0, 10.0),
    ("Y+15_P+10", 15.0, 10.0),
    ("Y-15_P0", -15.0, 0.0),
    ("CENTER_0_0", 0.0, 0.0),
    ("Y+15_P0", 15.0, 0.0),
    ("Y-15_P-10", -15.0, -10.0),
    ("Y0_P-10", 0.0, -10.0),
    ("Y+15_P-10", 15.0, -10.0),
];

const BAR_BG: Rgba8 = [12, 14, 20, 255];
const DIVIDER: Rgba8 = [72, 82, 102, 255];

/// Compact local orthonormal seam frame unit vectors (`n, t, b`) and camera sweep directions
/// (`yaw_pos`, `pitch_pos`), eliminating medial/lateral or pitch sign ambiguity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamBasis {
    pub n: [f32; 3],
    pub t: [f32; 3],
    pub b: [f32; 3],
    pub yaw_pos: [f32; 3],
    pub pitch_pos: [f32; 3],
}

impl Default for SeamBasis {
    fn default() -> Self {
        Self {
            n: [0.0, 0.0, 1.0],
            t: [1.0, 0.0, 0.0],
            b: [0.0, -1.0, 0.0],
            yaw_pos: [1.0, 0.0, 0.0],
            pitch_pos: [0.0, -1.0, 0.0],
        }
    }
}

impl SeamBasis {
    pub fn to_json(&self) -> Json {
        let jv = |v: [f32; 3]| Json::arr([Json::from(rn(v[0], 1e4)), Json::from(rn(v[1], 1e4)), Json::from(rn(v[2], 1e4))]);
        Json::obj([
            ("n", jv(self.n)),
            ("t", jv(self.t)),
            ("b", jv(self.b)),
            ("yaw_pos", jv(self.yaw_pos)),
            ("pitch_pos", jv(self.pitch_pos)),
        ])
    }
}

/// Typed seam engineering contract checked by [`audit_seam_cone`] and [`render_seam_cone_sheet`].
#[derive(Clone, Debug, PartialEq)]
pub enum SeamExpectation {
    /// Two occluders must seal completely against an interior target across all 9 cone angles,
    /// with zero semantic-ID leaks, tight 3D rim-to-rim closure, and verified target visibility.
    SealedOccluder {
        occluder_a: String,
        occluder_b: String,
        interior_target: String,
        min_target_area_px: u32,
    },
    /// Two parts must sit within a tight contact band `[0..max_gap_mm]` without exceeding `max_pen_mm`.
    ContactBand {
        part_a: String,
        part_b: String,
        max_gap_mm: f32,
        max_pen_mm: f32,
    },
    /// Two parts must maintain an intentional shutline / panel gap in `[min_gap_mm..max_gap_mm]`.
    GapBand {
        part_a: String,
        part_b: String,
        min_gap_mm: f32,
        max_gap_mm: f32,
    },
}

impl SeamExpectation {
    fn kind_str(&self) -> &'static str {
        match self {
            SeamExpectation::SealedOccluder { .. } => "sealed_occluder",
            SeamExpectation::ContactBand { .. } => "contact_band",
            SeamExpectation::GapBand { .. } => "gap_band",
        }
    }

    fn part_names(&self) -> (&str, &str, Option<&str>) {
        match self {
            SeamExpectation::SealedOccluder { occluder_a, occluder_b, interior_target, .. } => {
                (occluder_a.as_str(), occluder_b.as_str(), Some(interior_target.as_str()))
            }
            SeamExpectation::ContactBand { part_a, part_b, .. }
            | SeamExpectation::GapBand { part_a, part_b, .. } => (part_a.as_str(), part_b.as_str(), None),
        }
    }
}

/// Configuration for [`audit_seam_cone`] and [`render_seam_cone_sheet`].
#[derive(Clone, Debug, PartialEq)]
pub struct SeamConeOptions {
    pub tile_size: u32,
    pub fov_y_deg: f32,
    pub min_px_per_mm: f32,
    pub seam_normal: Option<[f32; 3]>,
    pub seam_tangent: Option<[f32; 3]>,
    pub zone_box: Option<([f32; 3], [f32; 3])>,
    pub max_sealed_rim_gap_mm: f32,
    pub max_sealed_pen_mm: f32,
    pub title: String,
}

impl Default for SeamConeOptions {
    fn default() -> Self {
        Self {
            tile_size: 256,
            fov_y_deg: 32.0,
            min_px_per_mm: 2.0,
            seam_normal: None,
            seam_tangent: None,
            zone_box: None,
            max_sealed_rim_gap_mm: 0.75,
            max_sealed_pen_mm: 0.5,
            title: String::new(),
        }
    }
}

/// Per-angle metrics for one view of the 9-view seam cone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeamConeViewReport {
    pub label: String,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub leak_px: u32,
    pub baffle_px: u32,
    pub unoccluded_target_area_px: u32,
    pub border_depth_step_mm: f32,
    pub signed_border_depth_step_mm: f32,
    pub seam_band_step_mm: f32,
    pub tile_step_mm: f32,
    pub px_per_mm: f32,
}

impl SeamConeViewReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("label", Json::from(self.label.as_str())),
            ("yaw_deg", Json::from(rn(self.yaw_deg, 100.0))),
            ("pitch_deg", Json::from(rn(self.pitch_deg, 100.0))),
            ("leak_px", Json::from(self.leak_px)),
            ("baffle_px", Json::from(self.baffle_px)),
            ("unoccluded_target_area_px", Json::from(self.unoccluded_target_area_px)),
            ("border_depth_step_mm", Json::from(rn(self.border_depth_step_mm, 100.0))),
            ("signed_border_depth_step_mm", Json::from(rn(self.signed_border_depth_step_mm, 100.0))),
            ("seam_band_step_mm", Json::from(rn(self.seam_band_step_mm, 100.0))),
            ("tile_step_mm", Json::from(rn(self.tile_step_mm, 100.0))),
            ("px_per_mm", Json::from(rn(self.px_per_mm, 100.0))),
        ])
    }
}

/// Complete anti-gaming 9-view seam cone + 3D rim clearance audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeamConeReport {
    pub space: MeasureSpace,
    pub expectation_kind: String,
    pub basis: SeamBasis,
    pub views: Vec<SeamConeViewReport>,
    pub worst_leak_px: u32,
    pub worst_leak_view: String,
    pub min_unoccluded_target_area_px: u32,
    pub rim_min_gap_mm: f32,
    pub rim_gap_mm: f32,
    pub rim_max_pen_mm: f32,
    pub border_depth_step_mm: f32,
    pub signed_border_depth_step_mm: f32,
    pub seam_band_step_mm: f32,
    pub tile_step_mm: f32,
    pub normal_flip_count: usize,
    pub px_per_mm: f32,
    pub under_resolved: bool,
    pub hotspots: Vec<SightHotspot>,
    pub passed: bool,
    pub failure_reasons: Vec<String>,
}

impl SeamConeReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("expectation_kind", Json::from(self.expectation_kind.as_str())),
            ("basis", self.basis.to_json()),
            ("views", Json::arr(self.views.iter().map(SeamConeViewReport::to_json))),
            ("worst_leak_px", Json::from(self.worst_leak_px)),
            ("worst_leak_view", Json::from(self.worst_leak_view.as_str())),
            ("min_unoccluded_target_area_px", Json::from(self.min_unoccluded_target_area_px)),
            ("rim_min_gap_mm", Json::from(rn(self.rim_min_gap_mm, 100.0))),
            ("rim_gap_mm", Json::from(rn(self.rim_gap_mm, 100.0))),
            ("rim_max_pen_mm", Json::from(rn(self.rim_max_pen_mm, 100.0))),
            ("border_depth_step_mm", Json::from(rn(self.border_depth_step_mm, 100.0))),
            ("signed_border_depth_step_mm", Json::from(rn(self.signed_border_depth_step_mm, 100.0))),
            ("seam_band_step_mm", Json::from(rn(self.seam_band_step_mm, 100.0))),
            ("tile_step_mm", Json::from(rn(self.tile_step_mm, 100.0))),
            ("normal_flip_count", Json::from(self.normal_flip_count)),
            ("px_per_mm", Json::from(rn(self.px_per_mm, 100.0))),
            ("under_resolved", Json::from(self.under_resolved)),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed", Json::from(self.passed)),
            ("failure_reasons", Json::arr(self.failure_reasons.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Evaluates a seam across the 9-view perspective cone and 3D rim-to-rim checks without keeping
/// the rendered 3×3 contact sheet.
pub fn audit_seam_cone(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    expectation: &SeamExpectation,
    opts: &SeamConeOptions,
) -> SeamConeReport {
    render_seam_cone_sheet(asset, posed_pos, expectation, opts).1
}

/// Evaluates the 9-view perspective seam cone + 3D rim checks and renders a deterministic 3×3
/// contact sheet [`Canvas`] with semantic-ID coloring and vivid crimson leak highlights.
pub fn render_seam_cone_sheet(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    expectation: &SeamExpectation,
    opts: &SeamConeOptions,
) -> (Canvas, SeamConeReport) {
    let tile_size = opts.tile_size.clamp(32, 1024);
    let opts_finite = [opts.fov_y_deg, opts.min_px_per_mm, opts.max_sealed_rim_gap_mm, opts.max_sealed_pen_mm]
        .iter()
        .all(|v| v.is_finite());
    if !opts_finite {
        let rep = SeamConeReport {
            space: MeasureSpace::Posed,
            expectation_kind: expectation.kind_str().to_owned(),
            passed: false,
            failure_reasons: vec!["non_finite_options".to_owned()],
            ..SeamConeReport::default()
        };
        return (Canvas::new(tile_size.saturating_mul(3), 22 + tile_size.saturating_mul(3), BAR_BG), rep);
    }
    let fov_y_deg = opts.fov_y_deg.clamp(12.0, 80.0);
    let min_px_per_mm = opts.min_px_per_mm.max(0.1);
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let (name_a, name_b, name_t) = expectation.part_names();
    let tri_part = assign_tri_part_ids(asset, tris.len(), name_a, name_b, name_t);

    let (tris_a, tris_b, tris_t) = collect_part_tris(posed_pos, tris, &tri_part, opts.zone_box);
    let frame = build_seam_frame(posed_pos, tris, &tris_a, &tris_b, &tris_t, opts, tile_size, fov_y_deg);
    let rim = compute_3d_rim_metrics(posed_pos, tris, &tris_a, &tris_b, &frame, name_a, name_b);

    let mut tiles = Vec::with_capacity(9);
    let mut views = Vec::with_capacity(9);
    let (mut worst_leak_px, mut worst_leak_view) = (0u32, String::new());
    let (mut min_unocc, mut center_step_mm, mut worst_step_mm, mut worst_step_view) = (u32::MAX, 0.0f32, 0.0f32, String::new());
    let (mut worst_signed_step_mm, mut worst_seam_band_mm, mut worst_tile_step_mm) = (0.0f32, 0.0f32, 0.0f32);
    let (mut worst_leak_spot, mut worst_step_spot): (Option<SightHotspot>, Option<SightHotspot>) = (None, None);
    let has_target = name_t.is_some();

    for &(label, yaw_deg, pitch_deg) in &SEAM_CONE_ANGLES {
        let cam = make_cone_camera(&frame, yaw_deg, pitch_deg, fov_y_deg);
        let unocc_px = if has_target {
            rasterize_target_area(posed_pos, tris, &tri_part, &cam, tile_size)
        } else {
            0
        };
        let eval = rasterize_cone_tile(
            posed_pos, tris, &tri_part, &tris_a, &tris_b, &frame, &cam, tile_size,
            opts.zone_box, (name_a, name_b, name_t), label,
        );
        if eval.leak_px > worst_leak_px || (eval.leak_px == worst_leak_px && worst_leak_view.is_empty()) {
            worst_leak_px = eval.leak_px;
            worst_leak_view = label.to_owned();
            if eval.leak_hotspot.is_some() {
                worst_leak_spot = eval.leak_hotspot;
            }
        }
        if has_target { min_unocc = min_unocc.min(unocc_px); }
        if yaw_deg == 0.0 && pitch_deg == 0.0 { center_step_mm = eval.border_step_mm; }
        if eval.border_step_mm > worst_step_mm || (eval.border_step_mm == worst_step_mm && worst_step_view.is_empty()) {
            worst_step_mm = eval.border_step_mm;
            worst_step_view = label.to_owned();
            worst_signed_step_mm = eval.signed_step_mm;
            if eval.step_hotspot.is_some() {
                worst_step_spot = eval.step_hotspot;
            }
        }
        worst_seam_band_mm = worst_seam_band_mm.max(eval.seam_band_step_mm);
        worst_tile_step_mm = worst_tile_step_mm.max(eval.tile_step_mm);
        views.push(SeamConeViewReport {
            label: label.to_owned(),
            yaw_deg,
            pitch_deg,
            leak_px: eval.leak_px,
            baffle_px: eval.baffle_px,
            unoccluded_target_area_px: unocc_px,
            border_depth_step_mm: eval.border_step_mm,
            signed_border_depth_step_mm: eval.signed_step_mm,
            seam_band_step_mm: eval.seam_band_step_mm,
            tile_step_mm: eval.tile_step_mm,
            px_per_mm: frame.px_per_mm,
        });
        tiles.push(eval.tile);
    }

    let min_unoccluded_target_area_px = if has_target && min_unocc != u32::MAX { min_unocc } else { 0 };
    let under_resolved = frame.px_per_mm < min_px_per_mm;
    let mut reasons = Vec::new();
    if tris_a.is_empty() || tris_b.is_empty() {
        reasons.push(format!("missing_part_geometry(a={},b={})", tris_a.len(), tris_b.len()));
    }
    if under_resolved {
        reasons.push(format!("under_resolved({:.2}<{:.2}px/mm)", frame.px_per_mm, min_px_per_mm));
    }
    if rim.normal_flips > 0 {
        reasons.push(format!("normal_flips({})", rim.normal_flips));
    }
    evaluate_expectation(
        expectation,
        opts,
        tris_t.len(),
        min_unoccluded_target_area_px,
        worst_leak_px,
        &worst_leak_view,
        &rim,
        center_step_mm,
        worst_step_mm,
        &worst_step_view,
        &mut reasons,
    );

    let mut hotspots = Vec::new();
    if let Some(ls) = worst_leak_spot { hotspots.push(ls); }
    if let Some(ss) = worst_step_spot { hotspots.push(ss); }
    for fh in rim.flip_hits.iter().take(4) {
        hotspots.push(
            SightHotspot::new("normal_flip", fh.dot, "ratio", fh.midpoint, fh.part.as_str())
                .with_verts(vec![fh.verts[0], fh.verts[1]]),
        );
    }
    let part_pair = format!("{name_a}|{name_b}");
    let mut station_idx: Vec<usize> = (0..rim.stations.len()).collect();
    station_idx.sort_by(|&i, &j| {
        rim.stations[j].gap_mm.abs().total_cmp(&rim.stations[i].gap_mm.abs()).then_with(|| i.cmp(&j))
    });
    for &si in station_idx.iter().take(3) {
        let st = &rim.stations[si];
        hotspots.push(
            SightHotspot::new("rim_gap", st.gap_mm, "mm", st.pos, part_pair.as_str())
                .with_verts(st.verts.clone()),
        );
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());

    let report = SeamConeReport {
        space: MeasureSpace::Posed,
        expectation_kind: expectation.kind_str().to_owned(),
        basis: frame.basis(),
        views,
        worst_leak_px,
        worst_leak_view,
        min_unoccluded_target_area_px,
        rim_min_gap_mm: rim.min_gap_mm,
        rim_gap_mm: rim.rim_gap_mm,
        rim_max_pen_mm: rim.max_pen_mm,
        border_depth_step_mm: worst_step_mm,
        signed_border_depth_step_mm: worst_signed_step_mm,
        seam_band_step_mm: worst_seam_band_mm,
        tile_step_mm: worst_tile_step_mm,
        normal_flip_count: rim.normal_flips,
        px_per_mm: frame.px_per_mm,
        under_resolved,
        hotspots,
        passed: reasons.is_empty(),
        failure_reasons: reasons,
    };
    let sheet = compose_3x3_sheet(&tiles, &report, &opts.title);
    (sheet, report)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_expectation(
    expectation: &SeamExpectation,
    opts: &SeamConeOptions,
    target_tris: usize,
    min_unocc_px: u32,
    worst_leak_px: u32,
    worst_leak_view: &str,
    rim: &geom_impl::RimMetrics,
    center_step_mm: f32,
    worst_step_mm: f32,
    worst_step_view: &str,
    reasons: &mut Vec<String>,
) {
    match expectation {
        SeamExpectation::SealedOccluder { min_target_area_px, .. } => {
            if target_tris == 0 { reasons.push("missing_interior_target".to_owned()); }
            if *min_target_area_px > 0 && min_unocc_px < *min_target_area_px {
                reasons.push(format!("target_area_too_small({min_unocc_px}<{min_target_area_px}px)"));
            }
            if worst_leak_px > 0 {
                reasons.push(format!("cone_leak({worst_leak_px}px@{worst_leak_view})"));
            }
            if rim.rim_gap_mm > opts.max_sealed_rim_gap_mm {
                reasons.push(format!("rim_gap_exceeded({:.2}>{:.2}mm)", rim.rim_gap_mm, opts.max_sealed_rim_gap_mm));
            }
            let center_limit = opts.max_sealed_rim_gap_mm.max(1.0);
            let oblique_limit = center_limit * 2.0;
            if center_step_mm > center_limit {
                reasons.push(format!("border_depth_step_exceeded({center_step_mm:.2}>{center_limit:.2}mm@CENTER_0_0)"));
            } else if worst_step_mm > oblique_limit {
                reasons.push(format!("border_depth_step_exceeded({worst_step_mm:.2}>{oblique_limit:.2}mm@{worst_step_view})"));
            }
            if rim.max_pen_mm > opts.max_sealed_pen_mm {
                reasons.push(format!("rim_penetration_exceeded({:.2}>{:.2}mm)", rim.max_pen_mm, opts.max_sealed_pen_mm));
            }
            if rim.min_gap_mm < -opts.max_sealed_pen_mm {
                reasons.push(format!("rim_crossing_exceeded({:.2}<-{:.2}mm)", rim.min_gap_mm, opts.max_sealed_pen_mm));
            }
        }
        SeamExpectation::ContactBand { max_gap_mm, max_pen_mm, .. } => {
            if rim.rim_gap_mm > *max_gap_mm {
                reasons.push(format!("contact_gap_exceeded({:.2}>{:.2}mm)", rim.rim_gap_mm, max_gap_mm));
            }
            if rim.max_pen_mm > *max_pen_mm {
                reasons.push(format!("contact_pen_exceeded({:.2}>{:.2}mm)", rim.max_pen_mm, max_pen_mm));
            }
            if rim.min_gap_mm < -*max_pen_mm {
                reasons.push(format!("contact_crossing_exceeded({:.2}<-{:.2}mm)", rim.min_gap_mm, max_pen_mm));
            }
        }
        SeamExpectation::GapBand { min_gap_mm, max_gap_mm, .. } => {
            if rim.min_gap_mm < *min_gap_mm {
                reasons.push(format!("gap_too_narrow({:.2}<{:.2}mm)", rim.min_gap_mm, min_gap_mm));
            }
            if rim.rim_gap_mm > *max_gap_mm {
                reasons.push(format!("gap_too_wide({:.2}>{:.2}mm)", rim.rim_gap_mm, max_gap_mm));
            }
            if rim.max_pen_mm > 0.05 {
                reasons.push(format!("gap_interpenetration({:.2}mm)", rim.max_pen_mm));
            }
        }
    }
}

fn compose_3x3_sheet(tiles: &[Canvas], report: &SeamConeReport, title: &str) -> Canvas {
    let (tw, th, header_h) = (tiles[0].width, tiles[0].height, 22u32);
    let (out_w, out_h) = (tw.saturating_mul(3), header_h.saturating_add(th.saturating_mul(3)));
    let mut out = Canvas::new(out_w, out_h, BAR_BG);
    for (i, tile) in tiles.iter().enumerate().take(9) {
        out.blit(((i % 3) as u32) * tw, header_h + ((i / 3) as u32) * th, tile);
    }
    out.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, DIVIDER);
    for k in 1..3u32 {
        out.draw_line_2d((k * tw) as i32, header_h as i32, (k * tw) as i32, out_h as i32 - 1, DIVIDER);
        out.draw_line_2d(0, (header_h + k * th) as i32, out_w as i32 - 1, (header_h + k * th) as i32, DIVIDER);
    }
    let hdr = if title.trim().is_empty() { "SEAM CONE 9-VIEW" } else { title };
    let status = if report.passed { "PASS" } else { "FAIL" };
    let st_col = if report.passed { [92, 232, 130, 255] } else { [255, 86, 98, 255] };
    out.draw_text(8, 7, hdr, [240, 245, 252, 255], 1);
    let stats = format!(
        "{status} LEAK:{}px RIM:{:.2}mm PEN:{:.2}mm {:.1}px/mm",
        report.worst_leak_px, report.rim_gap_mm, report.rim_max_pen_mm, report.px_per_mm
    );
    out.draw_text((out_w as i32 - (stats.chars().count() as i32) * 6 - 8).max(8), 7, &stats, st_col, 1);
    out
}

#[inline]
fn rn(v: f32, scale: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * scale) / scale) as f64 }
}

#[cfg(test)]
#[path = "seam_cone_tests.rs"]
mod tests;
