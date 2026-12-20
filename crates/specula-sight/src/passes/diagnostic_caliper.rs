//! Exact millimeter caliper, bone-weight span, displacement & signed-error analyzer
//! (`diagnostic_caliper`).
//!
//! Computes deterministic per-vertex scalar fields for wireframe heatmaps alongside exact
//! machine-readable millimeter measurements (`CaliperReport`) extracted directly from posed 3D
//! mesh geometry, skin weights, named landmarks/sockets, and sagittal midline slices.

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::geom::{bounds_of_positions, resolve_socket_world};
use crate::passes::diagnostic_anatomy3d::{compute_normal_error_deg, extract_anatomy3d_calipers};
use crate::passes::diagnostic_anthro::extract_anthro_calipers;
use crate::passes::diagnostic_slice::{SliceData, SliceLayer};

/// Which scalar quantity drives Panel 01's wireframe heatmap (`01 LAGRANGIAN MESH`).
#[derive(Clone, Debug, PartialEq)]
pub enum HeatmapField {
    /// Per-vertex displacement magnitude `||p_posed - p_rest||` in millimetres.
    DisplacementMm,
    /// Per-vertex skinning weight (`0..100 %`) of a specific named skeleton bone (e.g. `"lip_up"`).
    BoneWeight(String),
    /// Signed nearest-surface deviation (mm) against a reference mesh (`+` outward, `-` sunken).
    SignedErrorMm,
    /// Per-vertex surface normal angle deviation (degrees) against a reference mesh.
    NormalErrorDeg,
    /// Local mean-curvature / geometric detail magnitude (mm⁻¹ scaled) for unposed static meshes.
    SurfaceCurvature,
}

impl HeatmapField {
    pub fn title(&self) -> String {
        match self {
            HeatmapField::DisplacementMm => "DISPLACEMENT MAGNITUDE".to_owned(),
            HeatmapField::BoneWeight(b) => format!("BONE WEIGHT: {}", b.to_ascii_uppercase()),
            HeatmapField::SignedErrorMm => "SIGNED ERROR VS REF".to_owned(),
            HeatmapField::NormalErrorDeg => "NORMAL ERROR VS REF".to_owned(),
            HeatmapField::SurfaceCurvature => "SURFACE CURVATURE".to_owned(),
        }
    }

    pub fn unit(&self) -> &'static str {
        match self {
            HeatmapField::DisplacementMm | HeatmapField::SignedErrorMm => "mm",
            HeatmapField::NormalErrorDeg => "deg",
            HeatmapField::BoneWeight(_) => "%",
            HeatmapField::SurfaceCurvature => "curv",
        }
    }
}

/// One measured anatomical or geometric caliper with optional target & delta (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct CaliperEntry {
    pub name: String,
    pub measured_mm: f32,
    pub target_mm: Option<f32>,
    pub delta_mm: Option<f32>,
}

/// Complete numerical evaluation returned alongside the diagnostic sight board PNG.
#[derive(Clone, Debug, Default)]
pub struct CaliperReport {
    pub field_title: String,
    pub field_unit: String,
    pub vertex_values: Vec<f32>,
    pub field_min: f32,
    pub field_max: f32,
    pub field_p95: f32,
    pub hotspot_xyz_mm: [f32; 3],
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub joint_count: usize,
    pub edge_median_mm: f32,
    pub edge_p95_mm: f32,
    pub calipers: Vec<CaliperEntry>,
    pub ranked_deviations: Vec<CaliperEntry>,
    pub missing_sensors: Vec<String>,
}

impl CaliperReport {
    pub fn to_json(&self) -> Json {
        let mut cal_map = Vec::with_capacity(self.calipers.len());
        for c in &self.calipers {
            let mut fields = vec![("measured_mm", Json::from(round2(c.measured_mm)))];
            if let Some(t) = c.target_mm {
                fields.push(("target_mm", Json::from(round2(t))));
            }
            if let Some(d) = c.delta_mm {
                fields.push(("delta_mm", Json::from(round2(d))));
            }
            cal_map.push((c.name.as_str(), Json::obj(fields)));
        }
        let ranked = self
            .ranked_deviations
            .iter()
            .take(8)
            .map(|c| {
                Json::obj([
                    ("caliper", Json::from(c.name.as_str())),
                    ("measured_mm", Json::from(round2(c.measured_mm))),
                    ("target_mm", Json::from(round2(c.target_mm.unwrap_or(0.0)))),
                    ("delta_mm", Json::from(round2(c.delta_mm.unwrap_or(0.0)))),
                ])
            })
            .collect::<Vec<_>>();

        Json::obj([
            ("field", Json::from(self.field_title.as_str())),
            ("unit", Json::from(self.field_unit.as_str())),
            ("field_min", Json::from(round2(self.field_min))),
            ("field_max", Json::from(round2(self.field_max))),
            ("field_p95", Json::from(round2(self.field_p95))),
            (
                "hotspot_xyz_mm",
                Json::arr([
                    Json::from(round2(self.hotspot_xyz_mm[0])),
                    Json::from(round2(self.hotspot_xyz_mm[1])),
                    Json::from(round2(self.hotspot_xyz_mm[2])),
                ]),
            ),
            ("vertex_count", Json::from(self.vertex_count)),
            ("triangle_count", Json::from(self.triangle_count)),
            ("joint_count", Json::from(self.joint_count)),
            ("edge_median_mm", Json::from(round2(self.edge_median_mm))),
            ("edge_p95_mm", Json::from(round2(self.edge_p95_mm))),
            ("calipers", Json::obj(cal_map)),
            ("top_deviations", Json::arr(ranked)),
            (
                "missing_sensors",
                Json::arr(self.missing_sensors.iter().map(|s| Json::from(s.as_str())).collect::<Vec<_>>()),
            ),
        ])
    }
}

/// Evaluates the per-vertex heatmap scalar field and exact millimeter calipers on `posed_pos`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_calipers(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    field: &HeatmapField,
    focus_box: Option<([f32; 3], [f32; 3])>,
    slice: Option<&SliceData>,
    reference: Option<&AssetIR>,
    targets_mm: &BTreeMap<String, f32>,
) -> CaliperReport {
    let nv = posed_pos.len();
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let in_focus = |p: [f32; 3]| -> bool {
        let Some((bmin, bmax)) = focus_box else {
            return true;
        };
        p[0] >= bmin[0] && p[0] <= bmax[0] && p[1] >= bmin[1] && p[1] <= bmax[1] && p[2] >= bmin[2] && p[2] <= bmax[2]
    };

    // 1. Per-vertex scalar field.
    let mut values = vec![0.0f32; nv];
    match field {
        HeatmapField::DisplacementMm => {
            for i in 0..nv.min(rest_pos.len()) {
                values[i] = math3::length(math3::sub(posed_pos[i], rest_pos[i])) * 1000.0;
            }
        }
        HeatmapField::BoneWeight(bone_name) => {
            if let (Some(skel), Some(skin)) = (&asset.skeleton, &asset.geometry.skin) {
                if let Some(target_j) = skel.find(bone_name) {
                    let tj = target_j as u16;
                    for (i, slot) in values.iter_mut().enumerate() {
                        *slot = vertex_bone_weight(skin, i, tj) * 100.0;
                    }
                }
            }
        }
        HeatmapField::SignedErrorMm => {
            if let Some(ref_ir) = reference {
                let ref_pos = &ref_ir.geometry.positions;
                let ref_nrm = &ref_ir.geometry.normals;
                // Deterministic stride sampling if reference is huge, exact when <= 12k verts.
                let stride = (ref_pos.len() / 6000).max(1);
                for i in 0..nv {
                    if !in_focus(posed_pos[i]) {
                        continue;
                    }
                    let p = posed_pos[i];
                    let mut best_d2 = f32::INFINITY;
                    let mut best_k = 0usize;
                    let mut k = 0usize;
                    while k < ref_pos.len() {
                        let d = math3::sub(p, ref_pos[k]);
                        let d2 = math3::dot(d, d);
                        if d2 < best_d2 {
                            best_d2 = d2;
                            best_k = k;
                        }
                        k += stride;
                    }
                    if best_d2.is_finite() {
                        let d = math3::sub(p, ref_pos[best_k]);
                        let sign = ref_nrm
                            .get(best_k)
                            .map_or(1.0, |rn| if math3::dot(d, *rn) >= 0.0 { 1.0 } else { -1.0 });
                        values[i] = sign * best_d2.sqrt() * 1000.0;
                    }
                }
            }
        }
        HeatmapField::NormalErrorDeg => {
            values = compute_normal_error_deg(asset, posed_pos, reference, focus_box);
        }
        HeatmapField::SurfaceCurvature => {
            let mut sum = vec![[0.0f32; 3]; nv];
            let mut deg = vec![0u32; nv];
            for &t in tris {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                if a < nv && b < nv && c < nv {
                    for (u, v) in [(a, b), (b, c), (c, a)] {
                        sum[u] = math3::add(sum[u], posed_pos[v]);
                        deg[u] += 1;
                        sum[v] = math3::add(sum[v], posed_pos[u]);
                        deg[v] += 1;
                    }
                }
            }
            for i in 0..nv {
                if deg[i] > 0 {
                    let avg = math3::scale(sum[i], 1.0 / deg[i] as f32);
                    values[i] = math3::length(math3::sub(posed_pos[i], avg)) * 1000.0;
                }
            }
        }
    }

    // 2. Focus statistics & hotspot.
    let mut focus_vals: Vec<f32> = Vec::new();
    let mut f_min = f32::INFINITY;
    let mut f_max = f32::NEG_INFINITY;
    let mut hot_val = f32::NEG_INFINITY;
    let mut hotspot = [0.0f32; 3];
    let mut focus_positions: Vec<[f32; 3]> = Vec::new();
    for i in 0..nv {
        let p = posed_pos[i];
        if !in_focus(p) {
            continue;
        }
        focus_positions.push(p);
        let v = values[i];
        focus_vals.push(v.abs());
        if v < f_min {
            f_min = v;
        }
        if v > f_max {
            f_max = v;
        }
        if v.abs() > hot_val {
            hot_val = v.abs();
            hotspot = math3::scale(p, 1000.0);
        }
    }
    if !f_min.is_finite() {
        f_min = 0.0;
        f_max = 0.0;
    }
    focus_vals.sort_by(|a, b| a.total_cmp(b));
    let field_p95 = percentile(&focus_vals, 0.95);

    // 3. Edge-length resolution metrics inside focus box.
    let mut edge_lens: Vec<f32> = Vec::new();
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < nv && b < nv && c < nv && (in_focus(posed_pos[a]) || in_focus(posed_pos[b]) || in_focus(posed_pos[c])) {
            edge_lens.push(math3::length(math3::sub(posed_pos[a], posed_pos[b])) * 1000.0);
            edge_lens.push(math3::length(math3::sub(posed_pos[b], posed_pos[c])) * 1000.0);
            edge_lens.push(math3::length(math3::sub(posed_pos[c], posed_pos[a])) * 1000.0);
        }
    }
    edge_lens.sort_by(|a, b| a.total_cmp(b));
    let edge_median_mm = percentile(&edge_lens, 0.50);
    let edge_p95_mm = percentile(&edge_lens, 0.95);

    // 4. Exact millimeter calipers.
    let mut raw_cals: BTreeMap<String, f32> = BTreeMap::new();
    let (bmin, bmax, _, _) = if focus_positions.is_empty() {
        bounds_of_positions(posed_pos)
    } else {
        bounds_of_positions(&focus_positions)
    };
    raw_cals.insert("focus_width_mm".into(), (bmax[0] - bmin[0]) * 1000.0);
    raw_cals.insert("focus_height_mm".into(), (bmax[1] - bmin[1]) * 1000.0);
    raw_cals.insert("focus_depth_mm".into(), (bmax[2] - bmin[2]) * 1000.0);
    raw_cals.insert("edge_median_mm".into(), edge_median_mm);

    if let HeatmapField::BoneWeight(_) = field {
        let (mut x_lo50, mut x_hi50) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut y_lo50, mut y_hi50) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut x_lo25, mut x_hi25) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..nv {
            if !in_focus(posed_pos[i]) {
                continue;
            }
            let w = values[i];
            if w >= 50.0 {
                x_lo50 = x_lo50.min(posed_pos[i][0]);
                x_hi50 = x_hi50.max(posed_pos[i][0]);
                y_lo50 = y_lo50.min(posed_pos[i][1]);
                y_hi50 = y_hi50.max(posed_pos[i][1]);
            }
            if w >= 25.0 {
                x_lo25 = x_lo25.min(posed_pos[i][0]);
                x_hi25 = x_hi25.max(posed_pos[i][0]);
            }
        }
        if x_lo50.is_finite() {
            raw_cals.insert("bone_ge50_width_mm".into(), (x_hi50 - x_lo50) * 1000.0);
            raw_cals.insert("bone_ge50_height_mm".into(), (y_hi50 - y_lo50) * 1000.0);
        }
        if x_lo25.is_finite() {
            raw_cals.insert("bone_ge25_width_mm".into(), (x_hi25 - x_lo25) * 1000.0);
        }
    }

    // Landmark-based anatomical calipers (works automatically on any human/character AssetIR).
    let mut lm_map: BTreeMap<String, [f32; 3]> = BTreeMap::new();
    for s in &asset.sockets {
        let (p, _, _) = resolve_socket_world(asset, s);
        lm_map.insert(s.name.clone(), p);
    }
    let get_lm = |k: &str| lm_map.get(k).copied();
    if let (Some(bl), Some(br)) = (get_lm("head.brow_l.inner"), get_lm("head.brow_r.inner")) {
        raw_cals.insert("brow_gap_mm".into(), (bl[0] - br[0]).abs() * 1000.0);
    }
    if let (Some(bi), Some(bo)) = (get_lm("head.brow_l.inner"), get_lm("head.brow_l.outer")) {
        raw_cals.insert("brow_length_mm".into(), math3::length(math3::sub(bo, bi)) * 1000.0);
    }
    if let (Some(cl), Some(cr)) = (get_lm("head.mouth.corner_l"), get_lm("head.mouth.corner_r")) {
        raw_cals.insert("mouth_rest_width_mm".into(), (cl[0] - cr[0]).abs() * 1000.0);
    }
    if let (Some(et), Some(eb)) = (get_lm("head.ear_l.top"), get_lm("head.ear_l.bottom")) {
        raw_cals.insert("ear_height_mm".into(), (et[1] - eb[1]).abs() * 1000.0);
    }
    if let (Some(er), Some(ef)) = (get_lm("head.ear_l.rim"), get_lm("head.ear_l.front")) {
        raw_cals.insert("ear_projection_mm".into(), (er[0] - ef[0]).abs() * 1000.0);
    }

    // Full-body, cephalometric, eyelid, hand & hair/beard anthropometric calipers.
    extract_anthro_calipers(asset, rest_pos, posed_pos, &lm_map, &mut raw_cals);
    // Dense 3D face-plane, hair-boundary, expression dental-wrap, back-relief & traced-trunk audit.
    let missing_sensors = extract_anatomy3d_calipers(asset, rest_pos, posed_pos, &lm_map, &mut raw_cals);

    // Sagittal slice mouth/lip/teeth exact calipers when oral & primary layers exist.
    if let Some(sl) = slice {
        extract_sagittal_oral_calipers(sl, &mut raw_cals);
    }

    let mut calipers = Vec::with_capacity(raw_cals.len());
    let mut ranked_deviations = Vec::new();
    for (name, measured_mm) in raw_cals {
        let target_mm = targets_mm.get(&name).copied();
        let delta_mm = target_mm.map(|t| measured_mm - t);
        let entry = CaliperEntry { name, measured_mm, target_mm, delta_mm };
        if delta_mm.is_some() {
            ranked_deviations.push(entry.clone());
        }
        calipers.push(entry);
    }
    ranked_deviations.sort_by(|a, b| {
        b.delta_mm
            .unwrap_or(0.0)
            .abs()
            .total_cmp(&a.delta_mm.unwrap_or(0.0).abs())
    });

    CaliperReport {
        field_title: field.title(),
        field_unit: field.unit().to_owned(),
        vertex_values: values,
        field_min: f_min,
        field_max: f_max,
        field_p95,
        hotspot_xyz_mm: hotspot,
        vertex_count: nv,
        triangle_count: tris.len(),
        joint_count: asset.skeleton.as_ref().map_or(0, |s| s.joints.len()),
        edge_median_mm,
        edge_p95_mm,
        calipers,
        ranked_deviations,
        missing_sensors,
    }
}

/// Extracts exact sagittal lip-to-teeth gap and oral aperture measurements from a midline slice.
fn extract_sagittal_oral_calipers(slice: &SliceData, out: &mut BTreeMap<String, f32>) {
    let mut oral_u_max = f32::NEG_INFINITY;
    let mut oral_v_min = f32::INFINITY;
    let mut oral_v_max = f32::NEG_INFINITY;
    for seg in &slice.segments {
        if seg.layer == SliceLayer::Oral {
            for p in [seg.a_mm, seg.b_mm] {
                oral_u_max = oral_u_max.max(p[0]);
                oral_v_min = oral_v_min.min(p[1]);
                oral_v_max = oral_v_max.max(p[1]);
            }
        }
    }
    if !oral_u_max.is_finite() {
        return;
    }
    out.insert("oral_arch_span_y_mm".into(), (oral_v_max - oral_v_min).max(0.0));
    // Find anterior primary-skin vertices vertically overlapping the oral band (lips!).
    let mut lip_u_max = f32::NEG_INFINITY;
    let mut upper_lip_min_v = f32::INFINITY;
    let mut lower_lip_max_v = f32::NEG_INFINITY;
    let oral_mid_v = 0.5 * (oral_v_min + oral_v_max);
    for seg in &slice.segments {
        if seg.layer != SliceLayer::Primary {
            continue;
        }
        for p in [seg.a_mm, seg.b_mm] {
            if p[0] >= oral_u_max - 14.0 && p[1] >= oral_v_min - 8.0 && p[1] <= oral_v_max + 7.0 {
                lip_u_max = lip_u_max.max(p[0]);
                if p[0] >= oral_u_max - 4.0 {
                    if p[1] >= oral_mid_v {
                        upper_lip_min_v = upper_lip_min_v.min(p[1]);
                    } else {
                        lower_lip_max_v = lower_lip_max_v.max(p[1]);
                    }
                }
            }
        }
    }
    if lip_u_max.is_finite() {
        out.insert("lip_anterior_over_teeth_mm".into(), lip_u_max - oral_u_max);
    }
    if upper_lip_min_v.is_finite() && lower_lip_max_v.is_finite() {
        out.insert("sagittal_mouth_gap_mm".into(), (upper_lip_min_v - lower_lip_max_v).max(0.0));
    }
}

fn vertex_bone_weight(skin: &SkinWeightsIR, vert: usize, target_joint: u16) -> f32 {
    match skin {
        SkinWeightsIR::Four { joints, weights } => {
            if vert >= joints.len() || vert >= weights.len() {
                return 0.0;
            }
            let mut sum = 0.0f32;
            for k in 0..4 {
                if joints[vert][k] == target_joint {
                    sum += weights[vert][k];
                }
            }
            sum
        }
        SkinWeightsIR::Eight { joints, weights } => {
            if vert >= joints.len() || vert >= weights.len() {
                return 0.0;
            }
            let mut sum = 0.0f32;
            for k in 0..8 {
                if joints[vert][k] == target_joint {
                    sum += weights[vert][k];
                }
            }
            sum
        }
    }
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (dmath::round(v * 100.0) / 100.0) as f64
}
