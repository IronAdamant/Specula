//! Digit/chain-isolated cross-section taper & profile analyzer (`S5-3`).
//!
//! Slices a posed or unrigged mesh perpendicularly along a polyline axis with parallel-transported
//! `(U, V)` frames, isolating either rigged bone chains via combined skin weight `>= 0.35` on
//! `chain_joint_ids` or unrigged polylines via local capsule pre-filtering (`<= r_bound_m`) and
//! strict minimum-area origin-enclosing 2D closed-loop selection.
//! Strictly deterministic (`specula_core::dmath`, no `HashMap`/`HashSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;

use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::geom::bounds_of_positions;
use crate::raster::{Camera, Canvas, Projection};
use crate::SightPassOutput;

/// Measured geometric cross-section at one arc-length station `t in (0, 1)`.
#[derive(Clone, Debug, PartialEq)]
pub struct TaperSliceMetric {
    pub t: f32,
    pub center: [f32; 3],
    pub width_mm: f32,
    pub depth_mm: f32,
    pub area_mm2: f32,
    pub perimeter_mm: f32,
}

impl TaperSliceMetric {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("t", Json::from(rn(self.t, 10000.0))),
            ("center", Json::arr(self.center.map(|v| Json::from(rn(v, 10000.0))))),
            ("width_mm", Json::from(rn(self.width_mm, 100.0))),
            ("depth_mm", Json::from(rn(self.depth_mm, 100.0))),
            ("area_mm2", Json::from(rn(self.area_mm2, 100.0))),
            ("perimeter_mm", Json::from(rn(self.perimeter_mm, 100.0))),
        ])
    }
}

/// Pass/fail taper bounds for [`analyze_polyline_taper`] and [`analyze_rigged_chain_taper`].
#[derive(Clone, Debug)]
pub struct TaperBounds {
    pub min_taper_ratio: f32,
    pub max_taper_ratio: f32,
    pub max_bulbous_tip_ratio: f32,
    pub max_monotonicity_violations: u32,
}

impl Default for TaperBounds {
    fn default() -> Self {
        Self { min_taper_ratio: 1.18, max_taper_ratio: 1.48, max_bulbous_tip_ratio: 0.92, max_monotonicity_violations: 2 }
    }
}

/// Quantitative cross-section taper & monotonicity report for one chain or polyline.
#[derive(Clone, Debug)]
pub struct TaperProfileReport {
    pub label: String,
    pub slices: Vec<TaperSliceMetric>,
    pub proximal_width_mm: f32,
    pub mid_width_mm: f32,
    pub distal_width_mm: f32,
    pub proximal_to_distal_taper_ratio: f32,
    pub bulbous_tip_ratio: f32,
    pub joint_bulge_ratios: Vec<f32>,
    pub monotonicity_violations: u32,
    pub passed: bool,
    pub failures: Vec<String>,
}

impl TaperProfileReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("label", Json::from(self.label.as_str())),
            ("slices", Json::arr(self.slices.iter().map(TaperSliceMetric::to_json))),
            ("proximal_width_mm", Json::from(rn(self.proximal_width_mm, 100.0))),
            ("mid_width_mm", Json::from(rn(self.mid_width_mm, 100.0))),
            ("distal_width_mm", Json::from(rn(self.distal_width_mm, 100.0))),
            ("proximal_to_distal_taper_ratio", Json::from(rn(self.proximal_to_distal_taper_ratio, 1000.0))),
            ("bulbous_tip_ratio", Json::from(rn(self.bulbous_tip_ratio, 1000.0))),
            ("joint_bulge_ratios", Json::arr(self.joint_bulge_ratios.iter().map(|&v| Json::from(rn(v, 1000.0))))),
            ("monotonicity_violations", Json::from(self.monotonicity_violations)),
            ("passed", Json::from(self.passed)),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

/// Analyzes a rigged bone chain by pre-filtering triangles with combined skin weight `>= 0.35`
/// on `chain_joint_ids`, then slicing along `joint_world_positions`.
#[allow(clippy::too_many_arguments)]
pub fn analyze_rigged_chain_taper(
    label: &str, positions: &[[f32; 3]], indices: &[u32], skin_joints: &[[u16; 4]],
    skin_weights: &[[f32; 4]], chain_joint_ids: &[u16], joint_world_positions: &[[f32; 3]],
    slice_count: usize, r_bound_m: f32, bounds: &TaperBounds,
) -> TaperProfileReport {
    let vert_w = |vi: usize| -> f32 {
        let (Some(js), Some(ws)) = (skin_joints.get(vi), skin_weights.get(vi)) else { return 0.0 };
        (0..4).filter(|&k| ws[k] > 0.0 && chain_joint_ids.contains(&js[k])).map(|k| ws[k]).sum()
    };
    let mut filtered = Vec::new();
    for t in indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= positions.len() || b >= positions.len() || c >= positions.len() { continue; }
        let (wa, wb, wc) = (vert_w(a), vert_w(b), vert_w(c));
        let strong = u8::from(wa >= 0.35) + u8::from(wb >= 0.35) + u8::from(wc >= 0.35);
        if strong >= 2 || (wa + wb + wc) >= 1.05 { filtered.extend_from_slice(t); }
    }
    analyze_polyline_taper(label, positions, &filtered, joint_world_positions, slice_count, r_bound_m, bounds)
}

/// Analyzes cross-section taper along an arbitrary 3D polyline `axis_points` using local capsule
/// filtering (`<= r_bound_m`) and strict minimum-area origin-enclosing closed-loop selection.
pub fn analyze_polyline_taper(
    label: &str, positions: &[[f32; 3]], indices: &[u32], axis_points: &[[f32; 3]],
    slice_count: usize, r_bound_m: f32, bounds: &TaperBounds,
) -> TaperProfileReport {
    if axis_points.len() < 2 || positions.is_empty() || indices.len() < 3 {
        return failed_empty(label, "insufficient_input_geometry_or_axis");
    }
    if !r_bound_m.is_finite()
        || ![bounds.min_taper_ratio, bounds.max_taper_ratio, bounds.max_bulbous_tip_ratio].iter().all(|v| v.is_finite())
        || !axis_points.iter().all(|p| p.iter().all(|c| c.is_finite()))
    {
        return failed_empty(label, "non_finite_taper_config_or_axis");
    }
    let mut cum = Vec::with_capacity(axis_points.len());
    cum.push(0.0f32);
    for i in 1..axis_points.len() { cum.push(cum[i - 1] + math3::length(math3::sub(axis_points[i], axis_points[i - 1]))); }
    let total_len = *cum.last().unwrap_or(&0.0);
    if !total_len.is_finite() || total_len < 1e-6 { return failed_empty(label, "degenerate_zero_length_axis"); }

    let (n, r_bound, tris) = (slice_count.clamp(3, 64), r_bound_m.max(1e-4), indices.as_chunks::<3>().0);
    let (mut slices, mut prev_u) = (Vec::with_capacity(n), None);
    for s in 0..n {
        let t = 0.06 + (0.88 * s as f32) / (n - 1) as f32;
        let (center, tang, seg_a, seg_b) = sample_polyline(axis_points, &cum, total_len, t);
        let (u_ax, v_ax) = parallel_frame(tang, prev_u);
        prev_u = Some(u_ax);
        let mut segs: Vec<([f32; 2], [f32; 2])> = Vec::new();
        for &tri in tris {
            let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if ia >= positions.len() || ib >= positions.len() || ic >= positions.len() { continue; }
            let (p0, p1, p2) = (positions[ia], positions[ib], positions[ic]);
            if !p0.iter().chain(&p1).chain(&p2).all(|v| v.is_finite()) { continue; }
            let cent = math3::scale(math3::add(math3::add(p0, p1), p2), 1.0 / 3.0);
            let min_vd = math3::length(math3::sub(p0, center)).min(math3::length(math3::sub(p1, center)).min(math3::length(math3::sub(p2, center))));
            if point_segment_dist(cent, seg_a, seg_b) > r_bound * 2.0 && min_vd > r_bound * 1.5 { continue; }
            if let Some((qa, qb)) = intersect_tri_plane(p0, p1, p2, center, tang) {
                let (da, db) = (math3::sub(qa, center), math3::sub(qb, center));
                let (a2, b2) = ([math3::dot(da, u_ax), math3::dot(da, v_ax)], [math3::dot(db, u_ax), math3::dot(db, v_ax)]);
                let dlen = ((b2[0] - a2[0]) * (b2[0] - a2[0]) + (b2[1] - a2[1]) * (b2[1] - a2[1])).sqrt();
                let mid_r = (0.25 * (a2[0] + b2[0]) * (a2[0] + b2[0]) + 0.25 * (a2[1] + b2[1]) * (a2[1] + b2[1])).sqrt();
                if dlen > 1e-6 && mid_r <= r_bound * 1.35 { segs.push((a2, b2)); }
            }
        }
        if let Some((width_mm, depth_mm, area_mm2, perimeter_mm)) = measure_origin_loop(&segs, r_bound) {
            slices.push(TaperSliceMetric { t, center, width_mm, depth_mm, area_mm2, perimeter_mm });
        }
    }
    if slices.len() < 3 { return failed_empty(label, "insufficient_valid_cross_section_slices"); }

    let proximal = band_mean_width(&slices, 0.10, 0.25).unwrap_or(slices[0].width_mm);
    // Mid shaft over t in [0.40, 0.60]; distal phalanx shaft over t in [0.80, 0.90] (strictly
    // past the DIP/IP knuckle at t <= 0.78 and before the hemispherical tip cap at t > 0.90).
    let mid = band_mean_width(&slices, 0.40, 0.60).unwrap_or(slices[slices.len() / 2].width_mm);
    let distal = band_mean_width(&slices, 0.80, 0.90).unwrap_or(slices[slices.len() - 1].width_mm);
    let taper_ratio = proximal / distal.max(1e-4);
    // Compare true distal shaft (t >= 0.80) against mid shaft so an anatomical IP knuckle at
    // t in [0.70, 0.77] is not mistaken for a bulbous fingertip, while swollen tips still fail.
    let max_distal_q = slices.iter().filter(|s| s.t >= 0.80).map(|s| s.width_mm).fold(0.0f32, f32::max);
    let bulbous_tip_ratio = if max_distal_q > 0.0 { max_distal_q / mid.max(1e-4) } else { distal / mid.max(1e-4) };

    let joint_ts: Vec<f32> = if axis_points.len() > 2 { cum[1..axis_points.len() - 1].iter().map(|&c| c / total_len).collect() } else { Vec::new() };
    let joint_bulge_ratios: Vec<f32> = joint_ts.iter().map(|&jt| {
        let (jw, lo, hi) = (nearest_slice_width(&slices, jt), nearest_slice_width(&slices, (jt - 0.12).max(0.06)), nearest_slice_width(&slices, (jt + 0.12).min(0.94)));
        jw / (0.5 * (lo + hi)).max(1e-4)
    }).collect();

    // Compute median slice area so degenerate extreme-end open slivers (e.g. a CMC base where
    // proximal bone weights fade out leaving a shallow open arc) cannot poison `running_min`.
    let mut areas: Vec<f32> = slices.iter().map(|s| s.area_mm2).collect();
    areas.sort_by(f32::total_cmp);
    let median_area = areas[areas.len() / 2];
    let is_end_sliver = |s: &TaperSliceMetric| -> bool {
        (s.t < 0.12 || s.t > 0.92)
            && (s.area_mm2 < 0.25 * median_area || s.depth_mm < 0.35 * s.width_mm)
    };

    let mut mono = 0u32;
    let mut prev_w: Option<f32> = None;
    let mut running_min: Option<f32> = None;
    for s in &slices {
        if is_end_sliver(s) {
            continue;
        }
        let near_j = joint_ts.iter().any(|&jt| (s.t - jt).abs() < 0.06);
        let w = s.width_mm;
        if let (Some(pw), Some(rmin)) = (prev_w, running_min) {
            if !near_j && (w > pw * 1.06 || w > rmin * 1.06) {
                mono += 1;
            }
            if !near_j && w < rmin {
                running_min = Some(w);
            }
        } else {
            running_min = Some(w);
        }
        prev_w = Some(w);
    }

    let mut failures = Vec::new();
    if taper_ratio < bounds.min_taper_ratio { failures.push(format!("proximal_to_distal_taper_ratio {:.3} < min {:.3}", taper_ratio, bounds.min_taper_ratio)); }
    if taper_ratio > bounds.max_taper_ratio { failures.push(format!("proximal_to_distal_taper_ratio {:.3} > max {:.3}", taper_ratio, bounds.max_taper_ratio)); }
    if bulbous_tip_ratio > bounds.max_bulbous_tip_ratio { failures.push(format!("bulbous_tip_ratio {:.3} > max {:.3}", bulbous_tip_ratio, bounds.max_bulbous_tip_ratio)); }
    if mono > bounds.max_monotonicity_violations { failures.push(format!("monotonicity_violations {} > max {}", mono, bounds.max_monotonicity_violations)); }

    TaperProfileReport {
        label: label.to_owned(), slices, proximal_width_mm: proximal, mid_width_mm: mid, distal_width_mm: distal,
        proximal_to_distal_taper_ratio: taper_ratio, bulbous_tip_ratio, joint_bulge_ratios,
        monotonicity_violations: mono, passed: failures.is_empty(), failures,
    }
}

/// Pure-CPU deterministic `PassKind::TaperProfile` pass (rigged chain or unrigged principal axis).
pub fn run(asset: &AssetIR, size: u32) -> SightPassOutput {
    let (pw, header_h, pos) = ((size / 2).clamp(64, 512), 22u32, &asset.geometry.positions);
    let (bmin, bmax, center, radius) = bounds_of_positions(pos);
    let bounds = TaperBounds::default();
    let (report, axis_pts) = match detect_rigged_chain(asset) {
        Some((label, jids, jpos, r_bound)) => {
            let (sj, sw) = extract_skin_four(asset);
            (analyze_rigged_chain_taper(&label, pos, &asset.geometry.indices, &sj, &sw, &jids, &jpos, 16, r_bound, &bounds), jpos)
        }
        None => {
            let ext = math3::sub(bmax, bmin);
            let ax = if ext[1] >= ext[0] && ext[1] >= ext[2] { 1 } else if ext[0] >= ext[2] { 0 } else { 2 };
            let (mut p0, mut p1) = (center, center);
            p0[ax] = bmin[ax]; p1[ax] = bmax[ax];
            let cross_r = match ax { 0 => ext[1].max(ext[2]), 1 => ext[0].max(ext[2]), _ => ext[0].max(ext[1]) };
            (analyze_polyline_taper(&asset.id, pos, &asset.geometry.indices, &[p0, p1], 16, (cross_r * 0.85).max(0.02), &bounds), vec![p0, p1])
        }
    };

    let mut left = Canvas::new(pw, pw, [16, 18, 24, 255]);
    let cam = Camera::look_at(
        [center[0], center[1], center[2] + radius * 3.0], center, [0.0, 1.0, 0.0],
        Projection::Ortho { half_height: radius * 1.25, near: 0.01, far: radius * 12.0 },
    );
    let light = math3::normalize([0.35, 0.75, 0.55]);
    for t in asset.geometry.indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && c < pos.len() { left.draw_triangle_lit(&cam, [pos[a], pos[b], pos[c]], [185, 188, 196, 255], light); }
    }
    for i in 1..axis_pts.len() { left.draw_line_3d(&cam, axis_pts[i - 1], axis_pts[i], [80, 230, 245, 255], false, 0.0); }
    left.draw_label_badge(4, 4, "AXIS & MESH", [240, 245, 252, 255], [10, 12, 18, 215]);

    let right = render_profile_plot(&report, pw, pw);
    let (out_w, out_h) = (pw.saturating_mul(2), header_h.saturating_add(pw));
    let mut board = Canvas::new(out_w, out_h, [12, 14, 20, 255]);
    board.blit(0, header_h, &left); board.blit(pw, header_h, &right);
    board.draw_line_2d(0, header_h as i32 - 1, out_w as i32 - 1, header_h as i32 - 1, [68, 78, 96, 255]);
    board.draw_line_2d(pw as i32, header_h as i32, pw as i32, out_h as i32 - 1, [68, 78, 96, 255]);
    board.draw_text(6, 7, "TAPER PROFILE", [240, 245, 252, 255], 1);
    let stats = format!("RATIO:{:.2} TIP:{:.2} MONO:{}", report.proximal_to_distal_taper_ratio, report.bulbous_tip_ratio, report.monotonicity_violations);
    board.draw_text((out_w as i32 - (stats.chars().count() as i32) * 6 - 6).max(6), 7, &stats, [130, 224, 245, 255], 1);
    SightPassOutput::from_canvas("taper_profile", &board, report.to_json())
}

fn render_profile_plot(rep: &TaperProfileReport, w: u32, h: u32) -> Canvas {
    let (mut c, pad) = (Canvas::new(w, h, [14, 17, 23, 255]), 18i32);
    let (pw, ph) = ((w as i32 - pad * 2).max(16) as f32, (h as i32 - pad * 2 - 12).max(16) as f32);
    c.draw_rect_outline(pad, pad + 8, pw as i32, ph as i32, [48, 58, 76, 255]);
    let max_mm = rep.slices.iter().map(|s| s.width_mm.max(s.depth_mm)).fold(1.0f32, f32::max) * 1.15;
    let to_xy = |t: f32, mm: f32| -> (i32, i32) {
        (pad + dmath::round(t.clamp(0.0, 1.0) * pw) as i32, pad + 8 + ph as i32 - dmath::round((mm / max_mm).clamp(0.0, 1.0) * ph) as i32)
    };
    for i in 1..rep.slices.len() {
        let ((x0, y0), (x1, y1)) = (to_xy(rep.slices[i - 1].t, rep.slices[i - 1].width_mm), to_xy(rep.slices[i].t, rep.slices[i].width_mm));
        c.draw_line_2d(x0, y0, x1, y1, [85, 225, 245, 255]);
        let ((dx0, dy0), (dx1, dy1)) = (to_xy(rep.slices[i - 1].t, rep.slices[i - 1].depth_mm), to_xy(rep.slices[i].t, rep.slices[i].depth_mm));
        c.draw_line_2d(dx0, dy0, dx1, dy1, [245, 175, 85, 255]);
    }
    c.draw_label_badge(4, 4, "WIDTH/DEPTH MM", [240, 245, 252, 255], [10, 12, 18, 215]);
    c
}

type DetectedChain = (String, Vec<u16>, Vec<[f32; 3]>, f32);
type ScoredLoop = Option<(f32, Vec<[f32; 2]>)>;

fn detect_rigged_chain(asset: &AssetIR) -> Option<DetectedChain> {
    let skel = asset.skeleton.as_ref()?;
    asset.geometry.skin.as_ref()?;
    if skel.joints.len() < 2 { return None; }
    let (worlds, mut best) = (skel.world_transforms(), Vec::new());
    for i in 0..skel.joints.len() {
        let (mut chain, mut cur) = (vec![i], i);
        while let Some(p) = skel.joints[cur].parent {
            let pu = p as usize;
            if pu >= skel.joints.len() || chain.contains(&pu) { break; }
            chain.push(pu); cur = pu;
        }
        chain.reverse();
        if chain.len() > best.len() { best = chain; }
    }
    if best.len() < 2 { return None; }
    let jids: Vec<u16> = best.iter().map(|&i| i as u16).collect();
    let jpos: Vec<[f32; 3]> = best.iter().map(|&i| worlds[i].t).collect();
    let len: f32 = (1..jpos.len()).map(|i| math3::length(math3::sub(jpos[i], jpos[i - 1]))).sum();
    (len >= 1e-4).then(|| (skel.joints[*best.last().unwrap()].name.clone(), jids, jpos, (len * 0.45).clamp(0.015, 0.5)))
}

fn extract_skin_four(asset: &AssetIR) -> (Vec<[u16; 4]>, Vec<[f32; 4]>) {
    match &asset.geometry.skin {
        Some(SkinWeightsIR::Four { joints, weights }) => (joints.clone(), weights.clone()),
        Some(SkinWeightsIR::Eight { joints, weights }) => (
            joints.iter().map(|j| [j[0], j[1], j[2], j[3]]).collect(),
            weights.iter().map(|w| [w[0], w[1], w[2], w[3]]).collect(),
        ),
        None => (Vec::new(), Vec::new()),
    }
}

fn sample_polyline(pts: &[[f32; 3]], cum: &[f32], total_len: f32, t: f32) -> ([f32; 3], [f32; 3], [f32; 3], [f32; 3]) {
    let (target, mut seg) = (t.clamp(0.0, 1.0) * total_len, 0usize);
    while seg + 2 < pts.len() && cum[seg + 1] < target { seg += 1; }
    let (a, b) = (pts[seg], pts[seg + 1]);
    let u = ((target - cum[seg]) / (cum[seg + 1] - cum[seg]).max(1e-8)).clamp(0.0, 1.0);
    let mut tang = math3::normalize(math3::sub(b, a));
    if math3::dot(tang, tang) < 0.5 { tang = [0.0, 1.0, 0.0]; }
    (math3::lerp(a, b, u), tang, a, b)
}

fn parallel_frame(tang: [f32; 3], prev_u: Option<[f32; 3]>) -> ([f32; 3], [f32; 3]) {
    let u_raw = match prev_u {
        Some(pu) => math3::sub(pu, math3::scale(tang, math3::dot(pu, tang))),
        None => math3::cross(tang, if tang[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }),
    };
    let mut u = math3::normalize(u_raw);
    if math3::dot(u, u) < 0.5 { u = math3::normalize(math3::cross(tang, if tang[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] })); }
    (u, math3::normalize(math3::cross(tang, u)))
}

fn intersect_tri_plane(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], origin: [f32; 3], normal: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    let (d0, d1, d2) = (math3::dot(math3::sub(p0, origin), normal), math3::dot(math3::sub(p1, origin), normal), math3::dot(math3::sub(p2, origin), normal));
    let (mut hits, mut n) = ([[0.0f32; 3]; 3], 0usize);
    for (a, da, b, db) in [(p0, d0, p1, d1), (p1, d1, p2, d2), (p2, d2, p0, d0)] {
        if (da >= 0.0 && db < 0.0) || (da < 0.0 && db >= 0.0) {
            let denom = da - db;
            if denom.abs() > 1e-12 {
                hits[n] = math3::lerp(a, b, (da / denom).clamp(0.0, 1.0));
                n += 1;
                if n == 2 { return Some((hits[0], hits[1])); }
            }
        }
    }
    None
}

fn weld_2d(verts: &mut Vec<[f32; 2]>, p: [f32; 2], tol2: f32) -> usize {
    for (i, &q) in verts.iter().enumerate() {
        let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
        if dx * dx + dy * dy <= tol2 { return i; }
    }
    verts.push(p);
    verts.len() - 1
}

fn measure_origin_loop(segs: &[([f32; 2], [f32; 2])], r_bound: f32) -> Option<(f32, f32, f32, f32)> {
    if segs.len() < 3 { return None; }
    let tol = (r_bound * 0.02).clamp(1e-5, 1e-3);
    let (mut verts, mut edges) = (Vec::new(), Vec::with_capacity(segs.len()));
    for &(a, b) in segs {
        let (ia, ib) = (weld_2d(&mut verts, a, tol * tol), weld_2d(&mut verts, b, tol * tol));
        if ia != ib { edges.push((ia, ib)); }
    }
    let mut adj = vec![Vec::new(); verts.len()];
    for (eid, &(ia, ib)) in edges.iter().enumerate() { adj[ia].push(eid); adj[ib].push(eid); }

    let (mut used, mut loops) = (vec![false; edges.len()], Vec::new());
    for se in 0..edges.len() {
        if used[se] { continue; }
        used[se] = true;
        let (v0, mut cur) = edges[se];
        let (mut chain, mut closed) = (vec![verts[v0], verts[cur]], false);
        for _ in 0..edges.len() {
            if cur == v0 { closed = true; break; }
            let Some(eid) = adj[cur].iter().copied().find(|&e| !used[e]) else { break };
            used[eid] = true;
            let (ea, eb) = edges[eid];
            cur = if ea == cur { eb } else { ea };
            if cur == v0 { closed = true; break; }
            chain.push(verts[cur]);
        }
        if closed && chain.len() >= 3 { loops.push(chain); }
    }

    let (mut best_enc, mut best_fb): (ScoredLoop, ScoredLoop) = (None, None);
    for poly in loops {
        let area = polygon_area_2d(&poly);
        if area < 1e-10 { continue; }
        if point_in_polygon_origin(&poly) {
            if best_enc.as_ref().is_none_or(|(a, _)| area < *a) { best_enc = Some((area, poly)); }
        } else {
            let c = polygon_centroid(&poly);
            let d2 = c[0] * c[0] + c[1] * c[1];
            if d2 <= r_bound * r_bound && best_fb.as_ref().is_none_or(|(bd, _)| d2 < *bd) { best_fb = Some((d2, poly)); }
        }
    }

    let pts = match best_enc.or(best_fb).map(|(_, p)| p) {
        Some(p) => p,
        None => {
            if verts.len() < 3 { return None; }
            let c = polygon_centroid(&verts);
            verts.sort_by(|a, b| {
                let aa = dmath::atan2_f64(f64::from(a[1] - c[1]), f64::from(a[0] - c[0]));
                let ba = dmath::atan2_f64(f64::from(b[1] - c[1]), f64::from(b[0] - c[0]));
                aa.total_cmp(&ba).then(a[0].total_cmp(&b[0])).then(a[1].total_cmp(&b[1]))
            });
            verts
        }
    };
    let (major_m, minor_m) = pca_extents_2d(&pts);
    Some((major_m * 1000.0, minor_m * 1000.0, polygon_area_2d(&pts) * 1e6, polygon_perimeter_2d(&pts) * 1000.0))
}

fn polygon_area_2d(pts: &[[f32; 2]]) -> f32 {
    let s: f64 = (0..pts.len()).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % pts.len()]); f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]) }).sum();
    (0.5 * s.abs()) as f32
}

fn polygon_perimeter_2d(pts: &[[f32; 2]]) -> f32 {
    (0..pts.len()).map(|i| { let (a, b) = (pts[i], pts[(i + 1) % pts.len()]); let (dx, dy) = (f64::from(b[0] - a[0]), f64::from(b[1] - a[1])); (dx * dx + dy * dy).sqrt() }).sum::<f64>() as f32
}

fn polygon_centroid(pts: &[[f32; 2]]) -> [f32; 2] {
    let inv = 1.0 / (pts.len().max(1) as f64);
    [(pts.iter().map(|p| f64::from(p[0])).sum::<f64>() * inv) as f32, (pts.iter().map(|p| f64::from(p[1])).sum::<f64>() * inv) as f32]
}

fn point_in_polygon_origin(pts: &[[f32; 2]]) -> bool {
    let sum: f64 = (0..pts.len()).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        dmath::atan2_f64(f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0]), f64::from(a[0]) * f64::from(b[0]) + f64::from(a[1]) * f64::from(b[1]))
    }).sum();
    sum.abs() > f64::from(PI)
}

fn pca_extents_2d(pts: &[[f32; 2]]) -> (f32, f32) {
    let (c, mut cxx, mut cxy, mut cyy) = (polygon_centroid(pts), 0.0f64, 0.0f64, 0.0f64);
    for p in pts { let (dx, dy) = (f64::from(p[0] - c[0]), f64::from(p[1] - c[1])); cxx += dx * dx; cxy += dx * dy; cyy += dy * dy; }
    let (st, ct) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * cxy, cxx - cyy));
    let (e0, e1) = ([ct as f32, st as f32], [-st as f32, ct as f32]);
    let (mut lo0, mut hi0, mut lo1, mut hi1) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for p in pts {
        let (u, v) = ((p[0] - c[0]) * e0[0] + (p[1] - c[1]) * e0[1], (p[0] - c[0]) * e1[0] + (p[1] - c[1]) * e1[1]);
        lo0 = lo0.min(u); hi0 = hi0.max(u); lo1 = lo1.min(v); hi1 = hi1.max(v);
    }
    let (s0, s1) = ((hi0 - lo0).max(0.0), (hi1 - lo1).max(0.0));
    if s0 >= s1 { (s0, s1) } else { (s1, s0) }
}

fn point_segment_dist(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let (ab, ab2) = (math3::sub(b, a), math3::dot(math3::sub(b, a), math3::sub(b, a)));
    if ab2 <= 1e-12 { return math3::length(math3::sub(p, a)); }
    math3::length(math3::sub(p, math3::lerp(a, b, (math3::dot(math3::sub(p, a), ab) / ab2).clamp(0.0, 1.0))))
}

fn band_mean_width(slices: &[TaperSliceMetric], lo: f32, hi: f32) -> Option<f32> {
    let (mut sum, mut n) = (0.0f64, 0usize);
    for s in slices { if s.t >= lo && s.t <= hi { sum += f64::from(s.width_mm); n += 1; } }
    (n > 0).then(|| (sum / n as f64) as f32)
}

fn nearest_slice_width(slices: &[TaperSliceMetric], t: f32) -> f32 {
    slices.iter().min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs())).map_or(0.0, |s| s.width_mm)
}

fn failed_empty(label: &str, reason: &str) -> TaperProfileReport {
    TaperProfileReport {
        label: label.to_owned(), slices: Vec::new(), proximal_width_mm: 0.0, mid_width_mm: 0.0, distal_width_mm: 0.0,
        proximal_to_distal_taper_ratio: 0.0, bulbous_tip_ratio: 0.0, joint_bulge_ratios: Vec::new(),
        monotonicity_violations: 0, passed: false, failures: vec![reason.to_owned()],
    }
}

#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }

#[cfg(test)]
#[path = "taper_profile_tests.rs"]
mod tests;
