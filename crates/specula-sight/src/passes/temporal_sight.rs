//! Multi-Frame Temporal Deformation Continuity Sight (`temporal_sight`).
//!
//! Evaluates a full sequence of posed frames `t = 0..N-1` (e.g. blink sweep, rage shout,
//! speech phonemes, gait stride, elbow/knee flexion) on any [`AssetIR`] and detects defects
//! invisible to single-frame snapshots:
//! - Peak edge strain (%) across the transition.
//! - Surface area preservation (`min_tri_area_ratio` / `max_tri_area_ratio`: catches collapse/fold
//!   `< 0.15` or ballooning `> 2.5`).
//! - Frame-to-frame vertex acceleration (`peak_vertex_accel_mm`: 2nd-order finite difference
//!   catching IK flips, gimbal pops, and sudden snapping).
//! - Cross-layer interpenetration sweep (`max_eye_lid_pen_mm`: skin intersecting eyeball globe
//!   mid-blink; `max_lip_teeth_pen_mm`: skin intersecting teeth mid-expression).
//!
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::geom::{skin_positions, PoseSpec};
use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};

/// Per-frame summary inside a [`TemporalReport`].
#[derive(Clone, Debug, Default)]
pub struct TemporalFrameMetrics {
    pub frame_idx: usize,
    pub pose_name: String,
    pub max_edge_strain_pct: f32,
    pub min_tri_area_ratio: f32,
    pub max_tri_area_ratio: f32,
    pub eye_lid_pen_mm: f32,
    pub lip_teeth_pen_mm: f32,
}

impl TemporalFrameMetrics {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("frame_idx", Json::from(self.frame_idx)),
            ("pose_name", Json::from(self.pose_name.as_str())),
            ("max_edge_strain_pct", Json::from(round2(self.max_edge_strain_pct))),
            ("min_tri_area_ratio", Json::from(round3(self.min_tri_area_ratio))),
            ("max_tri_area_ratio", Json::from(round3(self.max_tri_area_ratio))),
            ("eye_lid_pen_mm", Json::from(round2(self.eye_lid_pen_mm))),
            ("lip_teeth_pen_mm", Json::from(round2(self.lip_teeth_pen_mm))),
        ])
    }
}

/// Complete temporal continuity & mid-motion deformation report across `N` posed frames.
#[derive(Clone, Debug, Default)]
pub struct TemporalReport {
    pub frame_count: usize,
    pub peak_edge_strain_pct: f32,
    pub min_tri_area_ratio: f32,
    pub max_tri_area_ratio: f32,
    pub peak_vertex_accel_mm: f32,
    pub max_eye_lid_pen_mm: f32,
    pub max_lip_teeth_pen_mm: f32,
    pub worst_strain_frame: usize,
    pub worst_accel_frame: usize,
    pub frames: Vec<TemporalFrameMetrics>,
}

impl TemporalReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("frame_count", Json::from(self.frame_count)),
            ("peak_edge_strain_pct", Json::from(round2(self.peak_edge_strain_pct))),
            ("min_tri_area_ratio", Json::from(round3(self.min_tri_area_ratio))),
            ("max_tri_area_ratio", Json::from(round3(self.max_tri_area_ratio))),
            ("peak_vertex_accel_mm", Json::from(round2(self.peak_vertex_accel_mm))),
            ("max_eye_lid_pen_mm", Json::from(round2(self.max_eye_lid_pen_mm))),
            ("max_lip_teeth_pen_mm", Json::from(round2(self.max_lip_teeth_pen_mm))),
            ("worst_strain_frame", Json::from(self.worst_strain_frame)),
            ("worst_accel_frame", Json::from(self.worst_accel_frame)),
            ("frames", Json::arr(self.frames.iter().map(TemporalFrameMetrics::to_json))),
        ])
    }
}

/// Sweeps `frames` on `asset` (optionally restricted to `focus_box`) and computes peak strain,
/// area-preservation ratios, 2nd-order acceleration pops, and mid-motion cross-layer penetrations.
pub fn evaluate_temporal_motion(
    asset: &AssetIR,
    frames: &[PoseSpec],
    focus_box: Option<([f32; 3], [f32; 3])>,
) -> TemporalReport {
    let seq: Vec<(String, Vec<[f32; 3]>)> = frames
        .iter()
        .map(|p| (p.name.clone(), skin_positions(asset, p)))
        .collect();
    evaluate_temporal_positions(asset, &seq, focus_box)
}

/// Evaluates temporal continuity directly on pre-posed world/model vertex sequences
/// `(pose_name, positions)` — supports exact FACS-morphed + skinned or live-engine trajectories!
pub fn evaluate_temporal_positions(
    asset: &AssetIR,
    posed_frames: &[(String, Vec<[f32; 3]>)],
    focus_box: Option<([f32; 3], [f32; 3])>,
) -> TemporalReport {
    let mut rep = TemporalReport {
        frame_count: posed_frames.len(),
        min_tri_area_ratio: 1.0,
        max_tri_area_ratio: 1.0,
        ..TemporalReport::default()
    };
    let rest = &asset.geometry.positions;
    let nv = rest.len();
    if nv == 0 || posed_frames.is_empty() {
        return rep;
    }

    let in_focus = |p: [f32; 3]| -> bool {
        let Some((lo, hi)) = focus_box else { return true };
        p[0] >= lo[0] && p[0] <= hi[0] && p[1] >= lo[1] && p[1] <= hi[1] && p[2] >= lo[2] && p[2] <= hi[2]
    };

    // Classify vertices into Skin, Eye, Teeth for cross-layer penetration monitoring.
    let mut v_cls = vec![SemanticClass::Other; nv];
    let idx = &asset.geometry.indices;
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        let cls = classify_semantic_submesh(&sm.name, mat);
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(idx.len());
        for &vi in &idx[s..e] {
            let v = vi as usize;
            if v < nv { v_cls[v] = cls; }
        }
    }

    // Pre-select focus primary-skin triangles with non-degenerate rest area & edges.
    let tris: &[[u32; 3]] = idx.as_chunks::<3>().0;
    let mut focus_tris: Vec<([usize; 3], [f32; 3], f32)> = Vec::new();
    let tri_stride = (tris.len() / 6000).max(1);
    let mut ti = 0usize;
    while ti < tris.len() {
        let t = tris[ti];
        ti += tri_stride;
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        if v_cls[a] != SemanticClass::Skin || !in_focus(rest[a]) { continue; }
        let e0 = math3::length(math3::sub(rest[b], rest[a]));
        let e1 = math3::length(math3::sub(rest[c], rest[b]));
        let e2 = math3::length(math3::sub(rest[a], rest[c]));
        let area = 0.5 * math3::length(math3::cross(math3::sub(rest[b], rest[a]), math3::sub(rest[c], rest[a])));
        if e0 > 1e-4 && e1 > 1e-4 && e2 > 1e-4 && area > 1e-8 {
            focus_tris.push(([a, b, c], [e0, e1, e2], area));
        }
    }

    let focus_skin_ids: Vec<usize> = (0..nv)
        .filter(|&i| v_cls[i] == SemanticClass::Skin && in_focus(rest[i]))
        .collect();
    let eye_ids: Vec<usize> = (0..nv).filter(|&i| v_cls[i] == SemanticClass::Eye && in_focus(rest[i])).collect();
    let teeth_ids: Vec<usize> = (0..nv).filter(|&i| v_cls[i] == SemanticClass::Teeth && in_focus(rest[i])).collect();

    let rest_eye_base = measure_sphere_pen_mm(rest, &eye_ids, &focus_skin_ids);
    let rest_teeth_base = measure_teeth_skin_pen_mm(rest, &teeth_ids, &focus_skin_ids);
    let mut posed_seq: Vec<&[[f32; 3]]> = Vec::with_capacity(posed_frames.len());
    let mut global_min_area = f32::INFINITY;
    let mut global_max_area = 0.0f32;

    for (fi, (pose_name, posed)) in posed_frames.iter().enumerate() {
        if posed.len() < nv { continue; }
        let mut max_strain = 0.0f32;
        let mut min_ar = f32::INFINITY;
        let mut max_ar = 0.0f32;

        for &([a, b, c], re, r_area) in &focus_tris {
            let e0 = math3::length(math3::sub(posed[b], posed[a]));
            let e1 = math3::length(math3::sub(posed[c], posed[b]));
            let e2 = math3::length(math3::sub(posed[a], posed[c]));
            let s0 = ((e0 - re[0]).abs() / re[0]) * 100.0;
            let s1 = ((e1 - re[1]).abs() / re[1]) * 100.0;
            let s2 = ((e2 - re[2]).abs() / re[2]) * 100.0;
            max_strain = max_strain.max(s0).max(s1).max(s2);
            let p_area = 0.5 * math3::length(math3::cross(math3::sub(posed[b], posed[a]), math3::sub(posed[c], posed[a])));
            let ar = p_area / r_area;
            min_ar = min_ar.min(ar);
            max_ar = max_ar.max(ar);
        }
        if !min_ar.is_finite() { min_ar = 1.0; max_ar = 1.0; }

        // Dynamic mid-motion penetration strictly BEYOND rest-pose baseline (eliminates rest-lid/mucosa bias).
        let eye_lid_pen_mm = (measure_sphere_pen_mm(posed, &eye_ids, &focus_skin_ids) - rest_eye_base).max(0.0);
        let lip_teeth_pen_mm = (measure_teeth_skin_pen_mm(posed, &teeth_ids, &focus_skin_ids) - rest_teeth_base).max(0.0);

        if max_strain > rep.peak_edge_strain_pct {
            rep.peak_edge_strain_pct = max_strain;
            rep.worst_strain_frame = fi;
        }
        global_min_area = global_min_area.min(min_ar);
        global_max_area = global_max_area.max(max_ar);
        rep.max_eye_lid_pen_mm = rep.max_eye_lid_pen_mm.max(eye_lid_pen_mm);
        rep.max_lip_teeth_pen_mm = rep.max_lip_teeth_pen_mm.max(lip_teeth_pen_mm);

        rep.frames.push(TemporalFrameMetrics {
            frame_idx: fi,
            pose_name: pose_name.clone(),
            max_edge_strain_pct: max_strain,
            min_tri_area_ratio: min_ar,
            max_tri_area_ratio: max_ar,
            eye_lid_pen_mm,
            lip_teeth_pen_mm,
        });
        posed_seq.push(posed.as_slice());
    }

    if global_min_area.is_finite() {
        rep.min_tri_area_ratio = global_min_area;
        rep.max_tri_area_ratio = global_max_area;
    }

    // 2nd-order finite-difference acceleration `||p[t+1] - 2*p[t] + p[t-1]||` (catches frame pops!).
    if posed_seq.len() >= 3 {
        let stride_v = (focus_skin_ids.len() / 2500).max(1);
        for fi in 1..(posed_seq.len() - 1) {
            let mut k = 0usize;
            while k < focus_skin_ids.len() {
                let vi = focus_skin_ids[k];
                k += stride_v;
                let p0 = posed_seq[fi - 1][vi];
                let p1 = posed_seq[fi][vi];
                let p2 = posed_seq[fi + 1][vi];
                let acc = [
                    p2[0] - 2.0 * p1[0] + p0[0],
                    p2[1] - 2.0 * p1[1] + p0[1],
                    p2[2] - 2.0 * p1[2] + p0[2],
                ];
                let acc_mm = math3::length(acc) * 1000.0;
                if acc_mm > rep.peak_vertex_accel_mm {
                    rep.peak_vertex_accel_mm = acc_mm;
                    rep.worst_accel_frame = fi;
                }
            }
        }
    }

    rep
}

/// Measures max inward skin penetration into the left/right eyeball sphere (mm).
fn measure_sphere_pen_mm(posed: &[[f32; 3]], eye_ids: &[usize], skin_ids: &[usize]) -> f32 {
    if eye_ids.len() < 8 || skin_ids.is_empty() {
        return 0.0;
    }
    let mut max_pen = 0.0f32;
    for &side in &[1.0f32, -1.0f32] {
        let mut sum = [0.0f64; 3];
        let mut n = 0u32;
        for &ei in eye_ids {
            let p = posed[ei];
            if p[0] * side > 0.005 {
                sum[0] += p[0] as f64;
                sum[1] += p[1] as f64;
                sum[2] += p[2] as f64;
                n += 1;
            }
        }
        if n < 6 { continue; }
        let c = [(sum[0] / n as f64) as f32, (sum[1] / n as f64) as f32, (sum[2] / n as f64) as f32];
        let mut r_sum = 0.0f64;
        for &ei in eye_ids {
            let p = posed[ei];
            if p[0] * side > 0.005 {
                r_sum += math3::length(math3::sub(p, c)) as f64;
            }
        }
        let rad = (r_sum / n as f64) as f32;
        if rad < 0.006 { continue; }
        for &si in skin_ids {
            let p = posed[si];
            // Only test anterior eyelid skin in front of eyeball equator (`p.z > c.z + 2 mm`).
            if p[0] * side > 0.004 && p[2] > c[2] + 0.002 {
                let d = math3::length(math3::sub(p, c));
                if d < rad - 0.0004 {
                    max_pen = max_pen.max((rad - d) * 1000.0);
                }
            }
        }
    }
    max_pen
}

/// Measures whether external lip skin penetrates inside the anterior teeth arch box (mm).
fn measure_teeth_skin_pen_mm(posed: &[[f32; 3]], teeth_ids: &[usize], skin_ids: &[usize]) -> f32 {
    if teeth_ids.len() < 8 || skin_ids.is_empty() {
        return 0.0;
    }
    let mut z_max = f32::NEG_INFINITY;
    let mut y_min = f32::INFINITY;
    let mut y_max = f32::NEG_INFINITY;
    let mut x_abs_max = 0.0f32;
    for &ti in teeth_ids {
        let p = posed[ti];
        z_max = z_max.max(p[2]);
        y_min = y_min.min(p[1]);
        y_max = y_max.max(p[1]);
        x_abs_max = x_abs_max.max(p[0].abs());
    }
    if !z_max.is_finite() || x_abs_max < 0.008 {
        return 0.0;
    }
    let inner_x = x_abs_max * 0.72;
    let mut max_pen = 0.0f32;
    for &si in skin_ids {
        let p = posed[si];
        // Anterior lip vertices strictly overlapping the anterior enamel slab.
        if p[0].abs() < inner_x
            && p[1] > y_min + 0.002
            && p[1] < y_max - 0.002
            && p[2] < z_max - 0.0005
            && p[2] > z_max - 0.0045
        {
            max_pen = max_pen.max((z_max - p[2]) * 1000.0);
        }
    }
    max_pen
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 }
}

#[inline]
fn round3(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 1000.0) / 1000.0) as f64 }
}
