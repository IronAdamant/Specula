//! Per-Submesh 3D Dihedral Smoothness, Hair-Plank Width & Multi-Angle Silhouette Audit (`S7-3`).
//!
//! 1. [`audit_dihedral_fairness`]: welds duplicate UV-seam vertices strictly within each
//!    `(submesh_group, material)` at `0.01 mm` (dropping `NaN`/`Inf`, never welding across parts),
//!    evaluates manifold edges (`inc.len() == 2`, reporting `non_manifold_edge_count` separately)
//!    in `Organic` mode (no `face.ear` exemption; flags `> 26 deg` dihedrals where welded vertex
//!    normals agree within `15 deg`) or `HardSurface` mode (splits smooth patches at authored
//!    split-normal creases `> crease_angle_deg`).
//! 2. [`audit_hair_card_planks`]: filters strictly to `__pilus_cards_` (NEVER `__pilus_mass_`),
//!    splits cards into connected components, slices perpendicular to each card's PCA length axis
//!    for true ribbon width (`max <= 12.0 mm`, `p95 <= 10.5 mm`), transverse U-profile curvature
//!    angle, and max scalp float distance (`<= 6.0 mm`).
//! 3. [`audit_silhouette_views`] & [`audit_multi_angle_silhouette_3d`]: multi-angle ear/crown
//!    silhouette angularity (`chord_px = 4.0`, `max_corner_limit_deg = 24.0 deg`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use specula_asset_ir::{AssetIR, HandleKind};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::{
    diagnostic::MeasureSpace, geom::point_triangle_distance_sq,
    passes::{
        quad_topology::{weld_subset_eps, DEFAULT_WELD_EPS_M},
        semantic_optical::{classify_semantic_submesh, SemanticClass},
        surface_continuity::clamp_roi, translucent_fringe::morph_dilate,
    },
    raster::{Camera, Canvas, Projection},
};

const MAX_HOTSPOTS: usize = 8;

/// Surface smoothness mode for [`audit_dihedral_fairness`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum FairnessMode { Organic, HardSurface }

/// Configuration for [`audit_dihedral_fairness`].
#[derive(Clone, Debug)] pub struct DihedralFairnessConfig { pub mode: FairnessMode, pub sharp_dihedral_deg: f32, pub normal_agree_deg: f32, pub crease_angle_deg: f32, pub max_p95_dihedral_deg: f32, pub max_sharp_edge_ratio: f32, pub submesh_filter: Option<Vec<String>>, pub loop_filter: Option<String>, pub exempt_crease_loops: Vec<String> }
impl Default for DihedralFairnessConfig { fn default() -> Self { Self { mode: FairnessMode::Organic, sharp_dihedral_deg: 26.0, normal_agree_deg: 15.0, crease_angle_deg: 30.0, max_p95_dihedral_deg: 24.0, max_sharp_edge_ratio: 0.04, submesh_filter: None, loop_filter: None, exempt_crease_loops: Vec::new() } } }

/// Localized sharp dihedral edge hotspot.
#[derive(Clone, Debug, PartialEq)] pub struct DihedralHotspot { pub submesh_group: String, pub material: String, pub midpoint: [f32; 3], pub dihedral_deg: f32, pub vertex_normal_diff_deg: f32 }
impl DihedralHotspot { pub fn to_json(&self) -> Json { Json::obj([("submesh_group", Json::from(self.submesh_group.as_str())), ("material", Json::from(self.material.as_str())), ("midpoint", Json::arr(self.midpoint.map(|v| Json::from(rn(v, 1e4))))), ("dihedral_deg", Json::from(rn(self.dihedral_deg, 100.0))), ("vertex_normal_diff_deg", Json::from(rn(self.vertex_normal_diff_deg, 100.0)))]) } }

/// Quantitative report returned by [`audit_dihedral_fairness`].
#[derive(Clone, Debug, Default, PartialEq)] pub struct DihedralFairnessReport { pub space: MeasureSpace, pub evaluated_submesh_buckets: u32, pub manifold_edge_count: u64, pub boundary_edge_count: u64, pub non_manifold_edge_count: u64, pub non_finite_vertex_count: u64, pub authored_crease_edge_count: u64, pub smooth_patch_count: u32, pub p95_dihedral_deg: f32, pub max_dihedral_deg: f32, pub sharp_edge_count: u64, pub sharp_edge_ratio: f32, pub hotspots: Vec<DihedralHotspot>, pub passed: bool, pub failures: Vec<String> }
impl DihedralFairnessReport { pub fn to_json(&self) -> Json { Json::obj([("space", Json::from(self.space.as_str())), ("evaluated_submesh_buckets", Json::from(self.evaluated_submesh_buckets)), ("manifold_edge_count", Json::from(self.manifold_edge_count)), ("boundary_edge_count", Json::from(self.boundary_edge_count)), ("non_manifold_edge_count", Json::from(self.non_manifold_edge_count)), ("non_finite_vertex_count", Json::from(self.non_finite_vertex_count)), ("authored_crease_edge_count", Json::from(self.authored_crease_edge_count)), ("smooth_patch_count", Json::from(self.smooth_patch_count)), ("p95_dihedral_deg", Json::from(rn(self.p95_dihedral_deg, 100.0))), ("max_dihedral_deg", Json::from(rn(self.max_dihedral_deg, 100.0))), ("sharp_edge_count", Json::from(self.sharp_edge_count)), ("sharp_edge_ratio", Json::from(rn(self.sharp_edge_ratio, 1e4))), ("hotspots", Json::arr(self.hotspots.iter().map(DihedralHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Configuration for [`audit_hair_card_planks`].
#[derive(Clone, Debug)] pub struct HairCardPlankConfig { pub card_match_tokens: Vec<String>, pub exclude_tokens: Vec<String>, pub max_card_width_mm_limit: f32, pub p95_card_width_mm_limit: f32, pub max_scalp_float_mm_limit: f32, pub min_cross_section_curve_deg: Option<f32>, pub max_root_anchor_float_mm: Option<f32>, pub min_p90_tip_loft_mm: Option<f32>, pub max_tip_loft_mm: Option<f32>, pub max_cross_section_curve_deg: Option<f32>, pub min_silhouette_strand_breakup: Option<f32> }
impl Default for HairCardPlankConfig { fn default() -> Self { Self { card_match_tokens: vec!["__pilus_cards_".into()], exclude_tokens: vec!["__pilus_mass_".into()], max_card_width_mm_limit: 12.0, p95_card_width_mm_limit: 10.5, max_scalp_float_mm_limit: 6.0, min_cross_section_curve_deg: None, max_root_anchor_float_mm: None, min_p90_tip_loft_mm: None, max_tip_loft_mm: None, max_cross_section_curve_deg: None, min_silhouette_strand_breakup: None } } }
impl HairCardPlankConfig { pub fn sight_next_volumetric() -> Self { Self { max_root_anchor_float_mm: Some(2.5), min_p90_tip_loft_mm: Some(6.0), max_tip_loft_mm: Some(16.0), max_cross_section_curve_deg: Some(160.0), min_silhouette_strand_breakup: Some(0.018), ..Self::default() } } }

/// Per-card plank hotspot.
#[derive(Clone, Debug, PartialEq)] pub struct HairCardHotspot { pub card_index: u32, pub submesh: String, pub centroid: [f32; 3], pub width_mm: f32, pub cross_section_curve_deg: f32, pub scalp_float_mm: f32 }
impl HairCardHotspot { pub fn to_json(&self) -> Json { Json::obj([("card_index", Json::from(self.card_index)), ("submesh", Json::from(self.submesh.as_str())), ("centroid", Json::arr(self.centroid.map(|v| Json::from(rn(v, 1e4))))), ("width_mm", Json::from(rn(self.width_mm, 100.0))), ("cross_section_curve_deg", Json::from(rn(self.cross_section_curve_deg, 100.0))), ("scalp_float_mm", Json::from(rn(self.scalp_float_mm, 100.0)))]) } }

/// Quantitative report returned by [`audit_hair_card_planks`].
#[derive(Clone, Debug, Default, PartialEq)] pub struct HairCardPlankReport { pub card_count: u32, pub excluded_mass_submeshes: u32, pub max_card_width_mm: f32, pub p95_card_width_mm: f32, pub mean_cross_section_curve_deg: f32, pub min_cross_section_curve_deg: f32, pub max_scalp_float_mm: f32, pub max_root_anchor_float_mm: f32, pub p90_tip_loft_mm: f32, pub max_tip_loft_mm: f32, pub silhouette_strand_breakup: f32, pub hotspots: Vec<HairCardHotspot>, pub passed: bool, pub failures: Vec<String> }
impl HairCardPlankReport { pub fn to_json(&self) -> Json { Json::obj([("card_count", Json::from(self.card_count)), ("excluded_mass_submeshes", Json::from(self.excluded_mass_submeshes)), ("max_card_width_mm", Json::from(rn(self.max_card_width_mm, 100.0))), ("p95_card_width_mm", Json::from(rn(self.p95_card_width_mm, 100.0))), ("mean_cross_section_curve_deg", Json::from(rn(self.mean_cross_section_curve_deg, 100.0))), ("min_cross_section_curve_deg", Json::from(rn(self.min_cross_section_curve_deg, 100.0))), ("max_scalp_float_mm", Json::from(rn(self.max_scalp_float_mm, 100.0))), ("max_root_anchor_float_mm", Json::from(rn(self.max_root_anchor_float_mm, 100.0))), ("p90_tip_loft_mm", Json::from(rn(self.p90_tip_loft_mm, 100.0))), ("max_tip_loft_mm", Json::from(rn(self.max_tip_loft_mm, 100.0))), ("silhouette_strand_breakup", Json::from(rn(self.silhouette_strand_breakup, 1e4))), ("hotspots", Json::arr(self.hotspots.iter().map(HairCardHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Configuration for [`audit_silhouette_views`] and [`audit_multi_angle_silhouette_3d`].
#[derive(Clone, Debug)] pub struct MultiAngleSilhouetteConfig { pub size: u32, pub border_margin_px: u32, pub chord_px: f32, pub max_corner_limit_deg: f32, pub sharp_vertex_limit: u32, pub loop_filter: Option<String> }
impl Default for MultiAngleSilhouetteConfig { fn default() -> Self { Self { size: 384, border_margin_px: 4, chord_px: 4.0, max_corner_limit_deg: 24.0, sharp_vertex_limit: 0, loop_filter: None } } }

/// One rasterized view input for [`audit_silhouette_views`].
pub struct SilhouetteViewInput<'a> { pub label: &'a str, pub width: u32, pub height: u32, pub draw_ids: &'a [u32], pub depth: &'a [f32], pub target_draw_ids: &'a [u32], pub roi: Option<[u32; 4]> }

/// Per-angle silhouette summary.
#[derive(Clone, Debug, Default, PartialEq)] pub struct SilhouetteViewReport { pub label: String, pub evaluated_vertices: u32, pub max_corner_deg: f32, pub p95_turning_deg: f32, pub sharp_vertex_count: u32, pub passed: bool }
impl SilhouetteViewReport { pub fn to_json(&self) -> Json { Json::obj([("label", Json::from(self.label.as_str())), ("evaluated_vertices", Json::from(self.evaluated_vertices)), ("max_corner_deg", Json::from(rn(self.max_corner_deg, 100.0))), ("p95_turning_deg", Json::from(rn(self.p95_turning_deg, 100.0))), ("sharp_vertex_count", Json::from(self.sharp_vertex_count)), ("passed", Json::from(self.passed))]) } }

/// Aggregated multi-angle ear/crown silhouette report.
#[derive(Clone, Debug, Default, PartialEq)] pub struct MultiAngleSilhouetteReport { pub views: Vec<SilhouetteViewReport>, pub max_corner_deg: f32, pub p95_turning_deg: f32, pub sharp_vertex_count: u32, pub passed: bool, pub failures: Vec<String> }
impl MultiAngleSilhouetteReport { pub fn to_json(&self) -> Json { Json::obj([("views", Json::arr(self.views.iter().map(SilhouetteViewReport::to_json))), ("max_corner_deg", Json::from(rn(self.max_corner_deg, 100.0))), ("p95_turning_deg", Json::from(rn(self.p95_turning_deg, 100.0))), ("sharp_vertex_count", Json::from(self.sharp_vertex_count)), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Audits per-submesh 3D dihedral smoothness (`Organic` with zero `face.ear` exemption vs
/// `HardSurface` smooth-patch splitting across authored split-normal creases).
pub fn audit_dihedral_fairness(asset: &AssetIR, posed_pos: &[[f32; 3]], posed_normals: Option<&[[f32; 3]]>, cfg: &DihedralFairnessConfig) -> DihedralFairnessReport {
    if ![cfg.sharp_dihedral_deg, cfg.normal_agree_deg, cfg.crease_angle_deg, cfg.max_p95_dihedral_deg, cfg.max_sharp_edge_ratio].iter().all(|v| v.is_finite()) {
        return DihedralFairnessReport { passed: false, failures: vec!["non_finite_config".into()], ..Default::default() };
    }
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if posed_pos.is_empty() || tris.is_empty() { return DihedralFairnessReport { passed: false, failures: vec!["empty_mesh".into()], ..Default::default() }; }
    let vnorms = posed_normals.or_else(|| (asset.geometry.normals.len() == posed_pos.len()).then_some(asset.geometry.normals.as_slice()));
    let non_finite = posed_pos.iter().filter(|p| !p.iter().all(|c| c.is_finite())).count() as u64;
    let loop_mask = cfg.loop_filter.as_deref().map(|lf| build_loop_tri_mask(asset, tris, lf));
    let exempt_mask = (!cfg.exempt_crease_loops.is_empty()).then(|| build_multi_loop_mask(asset, tris, &cfg.exempt_crease_loops));
    let buckets = collect_submesh_buckets(asset, tris.len(), cfg);
    let (mut man_n, mut bnd_n, mut nm_n, mut cr_n, mut sh_n, mut patches) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u32);
    let (mut dihs, mut spots) = (Vec::new(), Vec::new());

    for ((grp, mat), tri_ids) in &buckets {
        let kept: Vec<usize> = tri_ids.iter().copied().filter(|&ti| loop_mask.as_ref().is_none_or(|m| m[ti])).collect();
        let ltris: Vec<[u32; 3]> = kept.iter().map(|&ti| tris[ti]).collect();
        if ltris.is_empty() { continue; }
        let (v2w, wpos) = weld_subset_0_01mm(posed_pos, &ltris);
        let (mut face_n, mut face_ex, mut edges) = (Vec::with_capacity(ltris.len()), Vec::with_capacity(ltris.len()), BTreeMap::<(usize, usize), Vec<(usize, u32, u32)>>::new());
        for (&ti, &t) in kept.iter().zip(ltris.iter()) {
            let (Some(&Some(wa)), Some(&Some(wb)), Some(&Some(wc))) = (v2w.get(&t[0]), v2w.get(&t[1]), v2w.get(&t[2])) else { continue };
            if wa == wb || wb == wc || wc == wa { continue; }
            let Some(n) = tri_unit_normal_f64(wpos[wa], wpos[wb], wpos[wc]) else { continue };
            let lti = face_n.len(); face_n.push(n); face_ex.push(exempt_mask.as_ref().is_some_and(|m| m[ti]));
            for ((wu, ru), (wv, rv)) in [((wa, t[0]), (wb, t[1])), ((wb, t[1]), (wc, t[2])), ((wc, t[2]), (wa, t[0]))] {
                let (key, pair) = if wu < wv { ((wu, wv), (lti, ru, rv)) } else { ((wv, wu), (lti, rv, ru)) };
                edges.entry(key).or_default().push(pair);
            }
        }
        let mut adj = vec![Vec::new(); face_n.len()];
        for (&(wu, wv), inc) in &edges {
            if inc.len() == 1 { bnd_n += 1; continue; }
            if inc.len() > 2 { nm_n += 1; continue; }
            let ((t0, u0, v0), (t1, u1, v1)) = (inc[0], inc[1]);
            if face_ex[t0] || face_ex[t1] { cr_n += 1; continue; }
            let (dih, vnd) = (angle_deg_f64(face_n[t0], face_n[t1]), edge_vnorm_diff_deg(vnorms, u0, u1, v0, v1));
            if cfg.mode == FairnessMode::HardSurface && vnd.map_or(dih > cfg.crease_angle_deg, |d| d > cfg.crease_angle_deg) { cr_n += 1; continue; }
            adj[t0].push(t1); adj[t1].push(t0); man_n += 1; dihs.push(dih);
            if dih > cfg.sharp_dihedral_deg && vnd.is_none_or(|d| d <= cfg.normal_agree_deg) {
                sh_n += 1;
                spots.push(DihedralHotspot { submesh_group: grp.clone(), material: mat.clone(), midpoint: math3::scale(math3::add(wpos[wu], wpos[wv]), 0.5), dihedral_deg: dih, vertex_normal_diff_deg: vnd.unwrap_or(0.0) });
            }
        }
        patches += count_components(&adj);
    }
    dihs.sort_by(f32::total_cmp);
    let (p95, max_d, ratio) = (percentile(&dihs, 0.95), dihs.last().copied().unwrap_or(0.0), if man_n > 0 { sh_n as f32 / man_n as f32 } else { 0.0 });
    spots.sort_by(|a, b| b.dihedral_deg.total_cmp(&a.dihedral_deg).then_with(|| a.submesh_group.cmp(&b.submesh_group))); spots.truncate(MAX_HOTSPOTS);
    let mut failures = Vec::new();
    if man_n == 0 { failures.push("no_manifold_edges_evaluated".into()); }
    if p95 > cfg.max_p95_dihedral_deg { failures.push(format!("p95_dihedral_deg {p95:.2} > {:.2}", cfg.max_p95_dihedral_deg)); }
    if ratio > cfg.max_sharp_edge_ratio { failures.push(format!("sharp_edge_ratio {ratio:.4} > {:.4}", cfg.max_sharp_edge_ratio)); }
    DihedralFairnessReport { space: MeasureSpace::Posed, evaluated_submesh_buckets: buckets.len() as u32, manifold_edge_count: man_n, boundary_edge_count: bnd_n, non_manifold_edge_count: nm_n, non_finite_vertex_count: non_finite, authored_crease_edge_count: cr_n, smooth_patch_count: patches, p95_dihedral_deg: p95, max_dihedral_deg: max_d, sharp_edge_count: sh_n, sharp_edge_ratio: ratio, hotspots: spots, passed: failures.is_empty(), failures }
}

/// Audits hair-card planks strictly on `__pilus_cards_` (NEVER `__pilus_mass_`): per-card width
/// perpendicular to PCA length axis, cross-section U-curvature angle, and scalp float distance.
pub fn audit_hair_card_planks(asset: &AssetIR, posed_pos: &[[f32; 3]], cfg: &HairCardPlankConfig) -> HairCardPlankReport {
    let opt_bad = [cfg.min_cross_section_curve_deg, cfg.max_root_anchor_float_mm, cfg.min_p90_tip_loft_mm, cfg.max_tip_loft_mm, cfg.max_cross_section_curve_deg, cfg.min_silhouette_strand_breakup].into_iter().flatten().any(|v| !v.is_finite());
    if ![cfg.max_card_width_mm_limit, cfg.p95_card_width_mm_limit, cfg.max_scalp_float_mm_limit].iter().all(|v| v.is_finite()) || opt_bad {
        return HairCardPlankReport { passed: false, failures: vec!["non_finite_config".into()], ..Default::default() };
    }
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if posed_pos.is_empty() || tris.is_empty() { return HairCardPlankReport { passed: false, failures: vec!["empty_mesh".into()], ..Default::default() }; }
    let has_skin = asset.geometry.submeshes.iter().any(|sm| classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str())) == SemanticClass::Skin);
    let (mut card_sm, mut host_tris, mut excl_mass) = (Vec::new(), Vec::new(), 0u32);
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        let (sl, ml) = (sm.name.to_ascii_lowercase(), mat.to_ascii_lowercase());
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len()));
        if cfg.exclude_tokens.iter().any(|tk| { let t = tk.to_ascii_lowercase(); sl.contains(&t) || ml.contains(&t) }) {
            excl_mass += 1;
            for &t in &tris[s..e] { if t.iter().all(|&i| posed_pos.get(i as usize).is_some_and(|p| p.iter().all(|c| c.is_finite()))) { host_tris.push([posed_pos[t[0] as usize], posed_pos[t[1] as usize], posed_pos[t[2] as usize]]); } }
            continue;
        }
        if cfg.card_match_tokens.iter().any(|tk| { let t = tk.to_ascii_lowercase(); sl.contains(&t) || ml.contains(&t) }) { card_sm.push((sm.name.clone(), &tris[s..e])); }
        else if !has_skin || classify_semantic_submesh(&sm.name, mat) == SemanticClass::Skin {
            for &t in &tris[s..e] { if t.iter().all(|&i| posed_pos.get(i as usize).is_some_and(|p| p.iter().all(|c| c.is_finite()))) { host_tris.push([posed_pos[t[0] as usize], posed_pos[t[1] as usize], posed_pos[t[2] as usize]]); } }
        }
    }
    let host_grid = build_host_grid(&host_tris, 0.015);
    let (mut widths, mut curves, mut root_flts, mut tip_lofts, mut max_float, mut spots, mut cid) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), 0.0f32, Vec::new(), 0u32);
    for (sm_name, sm_tris) in &card_sm {
        let (v2w, wpos) = weld_subset_0_01mm(posed_pos, sm_tris);
        let wtris: Vec<[usize; 3]> = sm_tris.iter().filter_map(|&t| { let (a, b, c) = ((*v2w.get(&t[0])?)?, (*v2w.get(&t[1])?)?, (*v2w.get(&t[2])?)?); (a != b && b != c && c != a).then_some([a, b, c]) }).collect();
        for comp in tri_components(&wtris) {
            let (w_mm, curve, ctr, flt, r_flt, t_loft) = measure_card(&wpos, &wtris, &comp, &host_tris, &host_grid);
            if w_mm <= 0.0 { continue; }
            widths.push(w_mm); curves.push(curve); root_flts.push(r_flt); tip_lofts.push(t_loft); max_float = max_float.max(flt);
            spots.push(HairCardHotspot { card_index: cid, submesh: sm_name.clone(), centroid: ctr, width_mm: w_mm, cross_section_curve_deg: curve, scalp_float_mm: flt }); cid += 1;
        }
    }
    widths.sort_by(f32::total_cmp); tip_lofts.sort_by(f32::total_cmp);
    let (max_w, p95_w) = (widths.last().copied().unwrap_or(0.0), percentile(&widths, 0.95));
    let (max_root_f, p90_tip, max_tip) = (root_flts.iter().copied().fold(0.0f32, f32::max), percentile(&tip_lofts, 0.90), tip_lofts.last().copied().unwrap_or(0.0));
    let mean_c = if curves.is_empty() { 0.0 } else { (curves.iter().map(|&v| f64::from(v)).sum::<f64>() / curves.len() as f64) as f32 };
    let min_c = curves.iter().copied().fold(f32::INFINITY, f32::min); let min_c = if min_c.is_finite() { min_c } else { 0.0 };
    let sil_breakup = crate::passes::anatomy_gates::compute_hair_silhouette_breakup(asset, posed_pos);
    spots.sort_by(|a, b| b.width_mm.total_cmp(&a.width_mm).then_with(|| b.scalp_float_mm.total_cmp(&a.scalp_float_mm)).then_with(|| a.card_index.cmp(&b.card_index))); spots.truncate(MAX_HOTSPOTS);
    let mut failures = Vec::new();
    if widths.is_empty() { failures.push("no_hair_cards_evaluated".into()); }
    if max_w > cfg.max_card_width_mm_limit { failures.push(format!("max_card_width_mm {max_w:.2} > {:.2}", cfg.max_card_width_mm_limit)); }
    if p95_w > cfg.p95_card_width_mm_limit { failures.push(format!("p95_card_width_mm {p95_w:.2} > {:.2}", cfg.p95_card_width_mm_limit)); }
    if cfg.max_root_anchor_float_mm.is_none() && cfg.max_tip_loft_mm.is_none() && max_float > cfg.max_scalp_float_mm_limit { failures.push(format!("max_scalp_float_mm {max_float:.2} > {:.2}", cfg.max_scalp_float_mm_limit)); }
    if let Some(lim) = cfg.max_root_anchor_float_mm { if max_root_f > lim { failures.push(format!("max_root_anchor_float_mm {max_root_f:.2} > {lim:.2}")); } }
    if let Some(lim) = cfg.min_p90_tip_loft_mm { if !widths.is_empty() && p90_tip < lim { failures.push(format!("p90_tip_loft_mm {p90_tip:.2} < {lim:.2}")); } }
    if let Some(lim) = cfg.max_tip_loft_mm { if max_tip > lim { failures.push(format!("max_tip_loft_mm {max_tip:.2} > {lim:.2}")); } }
    if let Some(mc) = cfg.min_cross_section_curve_deg { if !widths.is_empty() && mean_c < mc { failures.push(format!("mean_cross_section_curve_deg {mean_c:.2} < {mc:.2}")); } }
    if let Some(xc) = cfg.max_cross_section_curve_deg { if !widths.is_empty() && mean_c > xc { failures.push(format!("mean_cross_section_curve_deg {mean_c:.2} > {xc:.2}")); } }
    if let Some(sb) = cfg.min_silhouette_strand_breakup { if sil_breakup < sb { failures.push(format!("silhouette_strand_breakup {sil_breakup:.4} < {sb:.4}")); } }
    HairCardPlankReport { card_count: widths.len() as u32, excluded_mass_submeshes: excl_mass, max_card_width_mm: max_w, p95_card_width_mm: p95_w, mean_cross_section_curve_deg: mean_c, min_cross_section_curve_deg: min_c, max_scalp_float_mm: max_float, max_root_anchor_float_mm: max_root_f, p90_tip_loft_mm: p90_tip, max_tip_loft_mm: max_tip, silhouette_strand_breakup: sil_breakup, hotspots: spots, passed: failures.is_empty(), failures }
}

/// Multi-angle ear/crown silhouette helper over caller-supplied raster views (`chord_px = 4.0`, `max_corner_limit_deg = 24.0 deg`).
pub fn audit_silhouette_views(views: &[SilhouetteViewInput<'_>], cfg: &MultiAngleSilhouetteConfig) -> MultiAngleSilhouetteReport {
    if !cfg.chord_px.is_finite() || !cfg.max_corner_limit_deg.is_finite() { return MultiAngleSilhouetteReport { passed: false, failures: vec!["non_finite_config".into()], ..Default::default() }; }
    if views.is_empty() { return MultiAngleSilhouetteReport { passed: false, failures: vec!["no_silhouette_views".into()], ..Default::default() }; }
    let reps: Vec<_> = views.iter().map(|v| eval_silhouette_view_cov(v, None, cfg.chord_px.clamp(2.0, 256.0), cfg)).collect();
    aggregate_silhouette_reports(reps)
}

fn aggregate_silhouette_reports(reps: Vec<(SilhouetteViewReport, Vec<f32>)>) -> MultiAngleSilhouetteReport {
    let (mut v_reps, mut all_turn, mut worst_c, mut sharp_tot, mut eval_tot, mut failures) = (Vec::with_capacity(reps.len()), Vec::new(), 0.0f32, 0u32, 0u32, Vec::new());
    for (rep, turns) in reps {
        worst_c = worst_c.max(rep.max_corner_deg); sharp_tot = sharp_tot.saturating_add(rep.sharp_vertex_count); eval_tot = eval_tot.saturating_add(rep.evaluated_vertices); all_turn.extend_from_slice(&turns);
        if !rep.passed { failures.push(format!("{}: eval={} max_corner_deg={:.2} sharp={}", rep.label, rep.evaluated_vertices, rep.max_corner_deg, rep.sharp_vertex_count)); }
        v_reps.push(rep);
    }
    if eval_tot == 0 && failures.is_empty() { failures.push("no_silhouette_vertices_evaluated".into()); }
    all_turn.sort_by(f32::total_cmp);
    MultiAngleSilhouetteReport { views: v_reps, max_corner_deg: worst_c, p95_turning_deg: percentile(&all_turn, 0.95), sharp_vertex_count: sharp_tot, passed: failures.is_empty(), failures }
}

/// Pure-CPU 4-angle ear/crown silhouette audit (`rear_3q`, `front_3q`, `side`, `top_down`) with
/// `chord_px = 4.0`, `max_corner_limit_deg = 24.0 deg`, using an SE(3)-invariant local PCA
/// turntable basis when target geometry is anisotropic (world basis fallback on isotropic spheres/cubes).
pub fn audit_multi_angle_silhouette_3d(asset: &AssetIR, posed_pos: &[[f32; 3]], focus_center: [f32; 3], focus_radius_m: f32, cfg: &MultiAngleSilhouetteConfig) -> MultiAngleSilhouetteReport {
    if !focus_center.iter().all(|c| c.is_finite()) || !focus_radius_m.is_finite() {
        return MultiAngleSilhouetteReport { passed: false, failures: vec!["non_finite_focus".into()], ..Default::default() };
    }
    let basis = infer_turntable_basis(asset, posed_pos, focus_center, focus_radius_m, cfg.loop_filter.as_deref());
    audit_multi_angle_silhouette_3d_in_frame(asset, posed_pos, focus_center, focus_radius_m, basis, cfg)
}

/// Pure-CPU 4-angle silhouette audit orbiting in an explicit orthonormal turntable `basis`
/// (`[right, up, forward]`) with gimbal-safe `top_down` up fallback.
pub fn audit_multi_angle_silhouette_3d_in_frame(
    asset: &AssetIR, posed_pos: &[[f32; 3]], focus_center: [f32; 3], focus_radius_m: f32,
    basis: [[f32; 3]; 3], cfg: &MultiAngleSilhouetteConfig,
) -> MultiAngleSilhouetteReport {
    if !focus_center.iter().all(|c| c.is_finite()) || !focus_radius_m.is_finite() || !basis.iter().all(|v| v.iter().all(|c| c.is_finite())) {
        return MultiAngleSilhouetteReport { passed: false, failures: vec!["non_finite_focus".into()], ..Default::default() };
    }
    if !cfg.chord_px.is_finite() || !cfg.max_corner_limit_deg.is_finite() {
        return MultiAngleSilhouetteReport { passed: false, failures: vec!["non_finite_config".into()], ..Default::default() };
    }
    const ANGLES: [(&str, f32, f32); 4] = [("rear_3q", 135.0, 10.0), ("front_3q", 45.0, 10.0), ("side", 90.0, 5.0), ("top_down", 0.0, 88.0)];
    let (sz, r, tris, chord) = (cfg.size.clamp(64, 512), focus_radius_m.max(0.01), asset.geometry.indices.as_chunks::<3>().0, cfg.chord_px.clamp(2.0, 256.0));
    let (ss, szu) = (sz.saturating_mul(4), sz as usize);
    let ssu = ss as usize;
    let loop_mask = cfg.loop_filter.as_deref().map(|lf| build_loop_tri_mask(asset, tris, lf));
    let tri_id = |ti: usize, is_hair: bool| -> u32 {
        match &loop_mask { Some(m) if m[ti] => 1, Some(_) => if is_hair { 3 } else { 2 }, None => 1 }
    };
    let mut solid_tris: Vec<([u32; 3], u32)> = Vec::new();
    if asset.geometry.submeshes.is_empty() {
        for (ti, &t) in tris.iter().enumerate() { solid_tris.push((t, tri_id(ti, false))); }
    } else {
        for sm in &asset.geometry.submeshes {
            let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
            let (sl, ml) = (sm.name.to_ascii_lowercase(), mat.to_ascii_lowercase());
            if sl.contains("__pilus_cards_") || ml.contains("__pilus_cards_") { continue; }
            let is_hair = sl.contains("__pilus_mass_") || ml.contains("__pilus_mass_") || classify_semantic_submesh(&sm.name, mat).is_alpha_hair();
            let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len()));
            for (ti, &t) in tris.iter().enumerate().take(e).skip(s) { solid_tris.push((t, tri_id(ti, is_hair))); }
        }
    }
    let (ortho_b, mut reps) = (orthonormalize_basis(basis), Vec::with_capacity(4));
    for &(label, az, el) in &ANGLES {
        let cam = orbit_ortho_in_basis(focus_center, r * 1.35, (r * 8.0).max(1.5), az, el, ortho_b);
        let (mut canvas, mut s_ids) = (Canvas::new(ss, ss, [0, 0, 0, 255]), vec![0u32; ssu * ssu]);
        for &(t, did) in &solid_tris { if t.iter().all(|&i| posed_pos.get(i as usize).is_some_and(|p| p.iter().all(|v| v.is_finite()))) { canvas.draw_triangle_flat(&cam, [posed_pos[t[0] as usize], posed_pos[t[1] as usize], posed_pos[t[2] as usize]], [255; 4], Some((&mut s_ids, did))); } }
        let (mut ids, mut dep, mut cov) = (vec![0u32; szu * szu], vec![0.0f32; szu * szu], vec![0.0f32; szu * szu]);
        for py in 0..szu { for px in 0..szu {
            let (mut hits, mut t_d, mut o_id, mut o_d) = (0u32, 0.0f32, 0u32, 0.0f32);
            for dy in 0..4usize { for dx in 0..4usize {
                let si = (py * 4 + dy) * ssu + (px * 4 + dx);
                let z = canvas.depth[si];
                if !z.is_finite() { continue; }
                let idp = (1.0 / (1.0 + z.max(0.0))).clamp(1e-4, 1.0);
                if s_ids[si] == 1 { hits += 1; t_d = t_d.max(idp); } else if s_ids[si] != 0 && idp > o_d { o_d = idp; o_id = s_ids[si]; }
            } }
            let gi = py * szu + px;
            cov[gi] = hits as f32 * (1.0 / 16.0);
            if hits >= 8 { ids[gi] = 1; dep[gi] = t_d; } else if o_id != 0 { ids[gi] = o_id; dep[gi] = o_d; }
        } }
        let view = SilhouetteViewInput { label, width: sz, height: sz, draw_ids: &ids, depth: &dep, target_draw_ids: &[1], roi: None };
        reps.push(eval_silhouette_view_cov(&view, Some(&cov), chord, cfg));
    }
    aggregate_silhouette_reports(reps)
}

fn orthonormalize_basis(basis: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut u = math3::normalize(basis[1]);
    if math3::dot(u, u) < 0.5 { u = [0.0, 1.0, 0.0]; }
    let f_raw = math3::sub(basis[2], math3::scale(u, math3::dot(basis[2], u)));
    let f = if math3::length(f_raw) > 1e-4 { math3::normalize(f_raw) } else if u[2].abs() < 0.9 { math3::normalize(math3::sub([0.0, 0.0, 1.0], math3::scale(u, u[2]))) } else { [1.0, 0.0, 0.0] };
    let r = math3::normalize(math3::cross(u, f));
    [r, u, f]
}

fn orbit_ortho_in_basis(center: [f32; 3], half_height: f32, distance: f32, az_deg: f32, el_deg: f32, basis: [[f32; 3]; 3]) -> Camera {
    let ([right_b, up_b, fwd_b], d) = (basis, distance.max(1.0));
    let ((s_az, c_az), (s_el, c_el)) = (dmath::sin_cos(az_deg.to_radians()), dmath::sin_cos(el_deg.to_radians()));
    let dir = math3::add(math3::add(math3::scale(right_b, c_el * s_az), math3::scale(up_b, s_el)), math3::scale(fwd_b, c_el * c_az));
    let eye = math3::add(center, math3::scale(dir, d));
    let world_up = if el_deg.abs() > 85.0 { math3::scale(fwd_b, -1.0) } else { up_b };
    Camera::look_at(eye, center, world_up, Projection::Ortho { half_height: half_height.max(1e-3), near: 0.01, far: d * 4.0 })
}

fn infer_turntable_basis(asset: &AssetIR, pos: &[[f32; 3]], focus_center: [f32; 3], focus_radius_m: f32, loop_filter: Option<&str>) -> [[f32; 3]; 3] {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let (loop_mask, mut pts, mut seen, r2) = (loop_filter.map(|lf| build_loop_tri_mask(asset, tris, lf)), Vec::new(), BTreeSet::new(), (focus_radius_m.max(0.01) * 2.0) * (focus_radius_m.max(0.01) * 2.0));
    for (ti, &t) in tris.iter().enumerate() {
        if loop_mask.as_ref().is_some_and(|m| !m[ti]) { continue; }
        for &vi in &t { if seen.insert(vi) { if let Some(&p) = pos.get(vi as usize).filter(|p| p.iter().all(|c| c.is_finite())) { let d = math3::sub(p, focus_center); if loop_mask.is_some() || math3::dot(d, d) <= r2 { pts.push(p); } } } }
    }
    if pts.len() < 4 { return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; }
    let inv = 1.0 / pts.len() as f64;
    let mu = pts.iter().fold([0.0f64; 3], |a, p| [a[0] + f64::from(p[0]) * inv, a[1] + f64::from(p[1]) * inv, a[2] + f64::from(p[2]) * inv]);
    let (e0, e1, _e2, vals) = pca_axes_eigen(&pts, mu);
    if vals[0] <= vals[1] * 1.08 || vals[1] <= vals[2] * 1.08 { return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; }
    let orient = |mut ax: [f32; 3]| -> [f32; 3] {
        let m3: f64 = pts.iter().map(|p| { let d = (f64::from(p[0]) - mu[0]) * f64::from(ax[0]) + (f64::from(p[1]) - mu[1]) * f64::from(ax[1]) + (f64::from(p[2]) - mu[2]) * f64::from(ax[2]); d * d * d }).sum();
        if m3 < -1e-12 { ax = math3::scale(ax, -1.0); }
        ax
    };
    let (up, fwd) = (orient(e0), orient(e1));
    [math3::normalize(math3::cross(up, fwd)), up, fwd]
}

fn eval_silhouette_view_cov(v: &SilhouetteViewInput<'_>, cov: Option<&[f32]>, chord: f32, cfg: &MultiAngleSilhouetteConfig) -> (SilhouetteViewReport, Vec<f32>) {
    let n_px = (v.width as usize).saturating_mul(v.height as usize);
    if v.width == 0 || v.height == 0 || v.draw_ids.len() < n_px || v.depth.len() < n_px { return (SilhouetteViewReport { label: v.label.into(), passed: false, ..Default::default() }, Vec::new()); }
    let ((rx0, ry0, rx1, ry1), wu, hu, margin) = (clamp_roi(v.width, v.height, v.roi), v.width as usize, v.height as usize, cfg.border_margin_px.max(2) as usize);
    let (rw, rh) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize);
    if rw == 0 || rh == 0 { return (SilhouetteViewReport { label: v.label.into(), passed: false, ..Default::default() }, Vec::new()); }
    let (mut fg, mut excl_seed) = (vec![false; rw * rh], vec![false; rw * rh]);
    for ly in 0..rh { for lx in 0..rw {
        let (px, py, li) = (rx0 as usize + lx, ry0 as usize + ly, ly * rw + lx); let gi = py * wu + px;
        let is_t = v.depth[gi].is_finite() && v.depth[gi] > 1e-6 && v.draw_ids[gi] != 0 && v.target_draw_ids.contains(&v.draw_ids[gi]);
        fg[li] = is_t;
        let (mut ids, mut cnt, mut occ) = ([0u32; 9], 0usize, false);
        for dy in -1i32..=1 { for dx in -1i32..=1 {
            let (nx, ny) = (px as i32 + dx, py as i32 + dy); if nx < 0 || ny < 0 || nx >= wu as i32 || ny >= hu as i32 { continue; }
            let ngi = ny as usize * wu + nx as usize; let id = v.draw_ids[ngi];
            if !ids[..cnt].contains(&id) { ids[cnt] = id; cnt += 1; }
            let seam_eps = (v.depth[gi] * v.depth[gi] * 0.004).max(1e-5);
            if is_t && id != 0 && !v.target_draw_ids.contains(&id) && v.depth[ngi].is_finite() && v.depth[ngi] >= v.depth[gi] - seam_eps { occ = true; }
        } }
        if cnt >= 3 || occ { excl_seed[li] = true; }
    } }
    let mut excl = morph_dilate(rw, rh, &excl_seed, margin);
    for ly in 0..rh { for lx in 0..rw { if lx < margin || lx + margin >= rw || ly < margin || ly + margin >= rh { excl[ly * rw + lx] = true; } } }
    let (mut turns, mut max_c, mut sharp) = (Vec::new(), 0.0f32, 0u32);
    for lp in trace_contours(rw, rh, &fg) {
        let lp_pts: Vec<[f32; 2]> = if let Some(cv) = cov.filter(|c| c.len() >= n_px) {
            let m = lp.len();
            (0..m).map(|i| {
                let ((a, b), sample) = ((lp[i], lp[(i + 1) % m]), |x: i32, y: i32, def: f32| if x >= 0 && y >= 0 && (x as usize) < rw && (y as usize) < rh { cv[(ry0 as usize + y as usize) * wu + (rx0 as usize + x as usize)] } else { def });
                let (ox, oy, mx, my) = (-(b.1 as i32 - a.1 as i32), b.0 as i32 - a.0 as i32, 0.5 * (a.0 + b.0) as f32, 0.5 * (a.1 + b.1) as f32);
                let (ix, iy) = ((mx - 0.5 * ox as f32) as i32, (my - 0.5 * oy as f32) as i32);
                let (ci, co) = (sample(ix, iy, 0.5), sample(ix + ox, iy + oy, 0.0));
                let t = ((ci - 0.5) / (ci - co).max(1e-4)).clamp(0.0, 1.0);
                [mx + (t - 0.5) * ox as f32, my + (t - 0.5) * oy as f32]
            }).collect()
        } else { lp.iter().map(|&(gx, gy)| [gx as f32, gy as f32]).collect() };
        let keep: Vec<bool> = lp.iter().map(|&(gx, gy)| !excl[gy.min(rh - 1) * rw + gx.min(rw - 1)]).collect();
        for (run, closed) in split_runs(&keep, 5) {
            let mut sm: Vec<[f32; 2]> = run.into_iter().map(|i| lp_pts[i]).collect();
            for _ in 0..4 { sm = smooth_2d(&sm, closed); }
            let (n, nms, mut angs, mut ok, mut taken) = (sm.len(), (dmath::ceil(chord) as usize).max(3), vec![0.0f32; sm.len()], vec![false; sm.len()], vec![false; sm.len()]);
            for i in 0..n { if let (Some(pb), Some(pf)) = (walk_chord(&sm, i, -1, chord, closed), walk_chord(&sm, i, 1, chord, closed)) { let a = turn_deg_2d(pb, sm[i], pf); angs[i] = a; ok[i] = true; max_c = max_c.max(a); turns.push(a); } }
            let mut ord: Vec<usize> = (0..n).filter(|&i| ok[i] && angs[i] > cfg.max_corner_limit_deg).collect();
            ord.sort_by(|&a, &b| angs[b].total_cmp(&angs[a]).then_with(|| a.cmp(&b)));
            for idx in ord { if !taken[idx] { sharp += 1; for off in -(nms as isize)..=(nms as isize) { if let Some(j) = step_idx(idx, off, n, closed) { taken[j] = true; } } } }
        }
    }
    turns.sort_by(f32::total_cmp);
    (SilhouetteViewReport { label: v.label.into(), evaluated_vertices: turns.len() as u32, max_corner_deg: max_c, p95_turning_deg: percentile(&turns, 0.95), sharp_vertex_count: sharp, passed: max_c <= cfg.max_corner_limit_deg && sharp <= cfg.sharp_vertex_limit }, turns)
}

fn collect_submesh_buckets(asset: &AssetIR, tri_count: usize, cfg: &DihedralFairnessConfig) -> BTreeMap<(String, String), Vec<usize>> {
    let mut out = BTreeMap::<(String, String), Vec<usize>>::new();
    if asset.geometry.submeshes.is_empty() { out.insert(("mesh".into(), String::new()), (0..tri_count).collect()); return out; }
    let has_skin = asset.geometry.submeshes.iter().any(|sm| classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str())) == SemanticClass::Skin);
    for sm in &asset.geometry.submeshes {
        let mat = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        let cls = classify_semantic_submesh(&sm.name, mat);
        if let Some(flt) = &cfg.submesh_filter { let (sl, ml) = (sm.name.to_ascii_lowercase(), mat.to_ascii_lowercase()); if !flt.iter().any(|k| { let kl = k.to_ascii_lowercase(); sl.contains(&kl) || ml.contains(&kl) }) { continue; } }
        else if cls.is_alpha_hair() || (cfg.mode == FairnessMode::Organic && has_skin && cls != SemanticClass::Skin) { continue; }
        let (s, e) = (((sm.first_index as usize) / 3).min(tri_count), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tri_count));
        out.entry((sm.name.split(':').next().unwrap_or(sm.name.as_str()).to_owned(), mat.to_owned())).or_default().extend(s..e);
    }
    out
}

fn build_loop_tri_mask(asset: &AssetIR, tris: &[[u32; 3]], target: &str) -> Vec<bool> { build_multi_loop_mask(asset, tris, &[target.to_owned()]) }

fn build_multi_loop_mask(asset: &AssetIR, tris: &[[u32; 3]], targets: &[String]) -> Vec<bool> {
    let needles: Vec<String> = targets.iter().map(|t| t.strip_prefix("loop::").or_else(|| t.strip_prefix("loop:")).unwrap_or(t).to_ascii_lowercase()).collect();
    let mut mask = vec![false; tris.len()];
    let Some(prov) = &asset.provenance else { return mask };
    for e in &prov.entries {
        if let HandleKind::DrivenBy(s) = &e.handle {
            if !s.strip_prefix("loop::").is_some_and(|n| needles.iter().any(|k| n.eq_ignore_ascii_case(k) || (k == "face.ear" && n.eq_ignore_ascii_case("face.ear_root")))) { continue; }
            if !e.triangle_ranges.is_empty() { for &(s0, e0) in &e.triangle_ranges { for slot in &mut mask[(s0 as usize).min(tris.len())..(e0 as usize).min(tris.len())] { *slot = true; } } }
            else { for (ti, &t) in tris.iter().enumerate() { if t.iter().filter(|&&v| e.vertex_ranges.iter().any(|&(s0, e0)| v >= s0 && v < e0)).count() >= 2 { mask[ti] = true; } } }
        }
    }
    mask
}

fn weld_subset_0_01mm(pos: &[[f32; 3]], tris: &[[u32; 3]]) -> (BTreeMap<u32, Option<usize>>, Vec<[f32; 3]>) {
    let uniq: BTreeSet<u32> = tris.iter().flat_map(|t| t.iter().copied()).collect();
    weld_subset_eps(pos, &uniq, DEFAULT_WELD_EPS_M)
}

fn edge_vnorm_diff_deg(vnorms: Option<&[[f32; 3]]>, u0: u32, u1: u32, v0: u32, v1: u32) -> Option<f32> {
    let vn = vnorms?;
    let pair = |a: u32, b: u32| { let (na, nb) = (*vn.get(a as usize)?, *vn.get(b as usize)?); let (la, lb) = (math3::length(na), math3::length(nb)); (la.is_finite() && lb.is_finite() && la > 1e-6 && lb > 1e-6).then(|| angle_deg(math3::scale(na, 1.0 / la), math3::scale(nb, 1.0 / lb))) };
    Some(pair(u0, u1)?.max(pair(v0, v1)?))
}

fn count_components(adj: &[Vec<usize>]) -> u32 {
    let (mut vis, mut cnt, mut q) = (vec![false; adj.len()], 0u32, VecDeque::new());
    for i in 0..adj.len() { if !vis[i] { vis[i] = true; q.push_back(i); cnt += 1; while let Some(c) = q.pop_front() { for &nb in &adj[c] { if !vis[nb] { vis[nb] = true; q.push_back(nb); } } } } }
    cnt
}

fn tri_components(wtris: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut e2t = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (ti, &t) in wtris.iter().enumerate() { for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] { e2t.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(ti); } }
    let (mut vis, mut comps, mut q) = (vec![false; wtris.len()], Vec::new(), VecDeque::new());
    for st in 0..wtris.len() { if !vis[st] {
        vis[st] = true; q.push_back(st); let mut comp = Vec::new();
        while let Some(cur) = q.pop_front() { comp.push(cur); let t = wtris[cur]; for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] { if let Some(inc) = e2t.get(&if u < v { (u, v) } else { (v, u) }) { for &nb in inc { if !vis[nb] { vis[nb] = true; q.push_back(nb); } } } } }
        comps.push(comp);
    } }
    comps
}

fn measure_card(wpos: &[[f32; 3]], wtris: &[[usize; 3]], comp: &[usize], host_tris: &[[[f32; 3]; 3]], host_grid: &HostGrid) -> (f32, f32, [f32; 3], f32, f32, f32) {
    let pts: Vec<[f32; 3]> = comp.iter().flat_map(|&ti| wtris[ti]).collect::<BTreeSet<_>>().into_iter().map(|v| wpos[v]).collect();
    if pts.len() < 3 { return (0.0, 180.0, [0.0; 3], 0.0, 0.0, 0.0); }
    let inv = 1.0 / pts.len() as f64;
    let mu = pts.iter().fold([0.0f64; 3], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1]), a[2] + f64::from(p[2])]);
    let mu64 = [mu[0] * inv, mu[1] * inv, mu[2] * inv];
    let (ctr, (e0, e1, e2, _)) = ([mu64[0] as f32, mu64[1] as f32, mu64[2] as f32], pca_axes_eigen(&pts, mu64));
    let (tmin, tmax) = pts.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &p| { let t = math3::dot(math3::sub(p, ctr), e0); (lo.min(t), hi.max(t)) });
    let len = tmax - tmin; if len <= 1e-6 { return (0.0, 180.0, ctr, 0.0, 0.0, 0.0); }
    let (mut max_w_m, mut angs) = (0.0f32, Vec::new());
    for &frac in &[0.18f32, 0.34, 0.50, 0.66, 0.82] {
        let (ts, mut spts) = (tmin + len * frac, Vec::<[f32; 2]>::new());
        for &ti in comp {
            let (pa, pb, pc) = (wpos[wtris[ti][0]], wpos[wtris[ti][1]], wpos[wtris[ti][2]]);
            let (ta, tb, tc) = (math3::dot(math3::sub(pa, ctr), e0), math3::dot(math3::sub(pb, ctr), e0), math3::dot(math3::sub(pc, ctr), e0));
            for ((p0, t0), (p1, t1)) in [((pa, ta), (pb, tb)), ((pb, tb), (pc, tc)), ((pc, tc), (pa, ta))] {
                if (t0 - ts) * (t1 - ts) <= 0.0 && (t1 - t0).abs() > 1e-7 { let dq = math3::sub(math3::lerp(p0, p1, ((ts - t0) / (t1 - t0)).clamp(0.0, 1.0)), ctr); spts.push([math3::dot(dq, e1), math3::dot(dq, e2)]); }
            }
        }
        let (mut bd2, mut bi, mut bj) = (0.0f32, 0usize, 0usize);
        for i in 0..spts.len() { for j in (i + 1)..spts.len() { let d2 = dist2(spts[i], spts[j]); if d2 > bd2 { bd2 = d2; bi = i; bj = j; } } }
        let sw = bd2.sqrt(); max_w_m = max_w_m.max(sw);
        if sw > 1e-4 {
            let (pl, pr) = (spts[bi], spts[bj]);
            let (mid, wh, mut cs, mut cn, mut es, mut en) = ([0.5 * (pl[0] + pr[0]), 0.5 * (pl[1] + pr[1])], [(pr[0] - pl[0]) / sw, (pr[1] - pl[1]) / sw], 0.0f32, 0u32, 0.0f32, 0u32);
            for &q in &spts { let (dx, dy) = (q[0] - mid[0], q[1] - mid[1]); let (u, v) = ((dx * wh[0] + dy * wh[1]).abs(), -dx * wh[1] + dy * wh[0]); if u <= 0.22 * sw { cs += v; cn += 1; } else if u >= 0.35 * sw { es += v; en += 1; } }
            if cn > 0 && en > 0 { angs.push((180.0 - 2.0 * dmath::atan2(((cs / cn as f32) - (es / en as f32)).abs(), 0.5 * sw) * (180.0 / PI)).clamp(20.0, 180.0)); }
        }
    }
    angs.sort_by(f32::total_cmp);
    let (mut max_f, mut e0m, mut e1m) = (0.0f32, f32::INFINITY, f32::INFINITY);
    if !host_tris.is_empty() { for &p in &pts { let (d, t) = (nearest_host_dist_mm(p, host_tris, host_grid), (math3::dot(math3::sub(p, ctr), e0) - tmin) / len); max_f = max_f.max(d); if t <= 0.20 { e0m = e0m.min(d); } else if t >= 0.80 { e1m = e1m.min(d); } } }
    (max_w_m * 1000.0, if angs.is_empty() { 180.0 } else { angs[angs.len() / 2] }, ctr, max_f, if e0m.is_finite() || e1m.is_finite() { e0m.min(e1m) } else { 0.0 }, max_f)
}

fn pca_axes_eigen(pts: &[[f32; 3]], mu: [f64; 3]) -> ([f32; 3], [f32; 3], [f32; 3], [f64; 3]) {
    let (mut a, mut v) = ([[0.0f64; 3]; 3], [[1.0f64, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    for &p in pts { let d = [f64::from(p[0]) - mu[0], f64::from(p[1]) - mu[1], f64::from(p[2]) - mu[2]]; for r in 0..3 { for c in 0..3 { a[r][c] += d[r] * d[c]; } } }
    for _ in 0..12 { for (p, q) in [(0, 1), (0, 2), (1, 2)] {
        if a[p][q].abs() <= 1e-18 { continue; }
        let tau = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
        let (c, s, r) = (1.0 / (1.0 + t * t).sqrt(), t / (1.0 + t * t).sqrt(), 3 - p - q);
        let (app, aqq, apq, arp, arq) = (a[p][p], a[q][q], a[p][q], a[r][p], a[r][q]);
        a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq; a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq; a[p][q] = 0.0; a[q][p] = 0.0;
        a[r][p] = c * arp - s * arq; a[p][r] = a[r][p]; a[r][q] = s * arp + c * arq; a[q][r] = a[r][q];
        for row in &mut v { let (vp, vq) = (row[p], row[q]); row[p] = c * vp - s * vq; row[q] = s * vp + c * vq; }
    } }
    let mut ord = [0usize, 1, 2]; ord.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]).then_with(|| i.cmp(&j)));
    let col = |i: usize| math3::normalize([v[0][i] as f32, v[1][i] as f32, v[2][i] as f32]);
    let (e0, e1) = (col(ord[0]), col(ord[1]));
    (e0, e1, math3::normalize(math3::cross(e0, e1)), [a[ord[0]][ord[0]], a[ord[1]][ord[1]], a[ord[2]][ord[2]]])
}

struct HostGrid { cell_m: f32, inv: f32, cells: BTreeMap<[i32; 3], Vec<usize>>, overflow: Vec<usize> }

fn build_host_grid(tris: &[[[f32; 3]; 3]], cell_m: f32) -> HostGrid {
    let (cell_m, inv, mut cells, mut overflow) = (cell_m.max(1e-4), 1.0 / cell_m.max(1e-4), BTreeMap::<[i32; 3], Vec<usize>>::new(), Vec::new());
    for (i, t) in tris.iter().enumerate() {
        let (lo, hi) = (math3::vmin(math3::vmin(t[0], t[1]), t[2]), math3::vmax(math3::vmax(t[0], t[1]), t[2]));
        let (lc, hc) = ([0, 1, 2].map(|k| dmath::floor(lo[k] * inv) as i32), [0, 1, 2].map(|k| dmath::floor(hi[k] * inv) as i32));
        if (0..3).fold(1i64, |a, k| a.saturating_mul(hc[k] as i64 - lc[k] as i64 + 1)) <= 64 { for x in lc[0]..=hc[0] { for y in lc[1]..=hc[1] { for z in lc[2]..=hc[2] { cells.entry([x, y, z]).or_default().push(i); } } } } else { overflow.push(i); }
    }
    HostGrid { cell_m, inv, cells, overflow }
}

fn nearest_host_dist_mm(p: [f32; 3], tris: &[[[f32; 3]; 3]], g: &HostGrid) -> f32 {
    let (c, mut best) = ([0, 1, 2].map(|k| (dmath::floor(p[k] * g.inv) as i32).clamp(i32::MIN + 1, i32::MAX - 1)), f32::INFINITY);
    for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 { if let Some(list) = g.cells.get(&[c[0].saturating_add(dx), c[1].saturating_add(dy), c[2].saturating_add(dz)]) { for &ti in list { best = best.min(point_triangle_distance_sq(p, tris[ti][0], tris[ti][1], tris[ti][2])); } } } } }
    for &ti in &g.overflow { best = best.min(point_triangle_distance_sq(p, tris[ti][0], tris[ti][1], tris[ti][2])); }
    if !best.is_finite() || best > g.cell_m * g.cell_m { for t in tris { best = best.min(point_triangle_distance_sq(p, t[0], t[1], t[2])); } }
    if best.is_finite() { best.sqrt() * 1000.0 } else { 0.0 }
}

fn trace_contours(rw: usize, rh: usize, fg: &[bool]) -> Vec<Vec<(usize, usize)>> {
    let is_f = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < rw && (y as usize) < rh && fg[y as usize * rw + x as usize];
    let mut ne = BTreeMap::<(usize, usize), Vec<(usize, usize)>>::new();
    for y in 0..rh { for x in 0..rw {
        if !fg[y * rw + x] { continue; }
        let (xi, yi) = (x as i32, y as i32);
        for (ox, oy, a, b) in [(0, -1, (x + 1, y), (x, y)), (-1, 0, (x, y), (x, y + 1)), (0, 1, (x, y + 1), (x + 1, y + 1)), (1, 0, (x + 1, y + 1), (x + 1, y))] {
            if !is_f(xi + ox, yi + oy) { ne.entry(a).or_default().push(b); }
        }
    } }
    let (mut used, mut loops, keys) = (BTreeSet::new(), Vec::new(), ne.keys().copied().collect::<Vec<_>>());
    for st in keys { while let Some(nx) = ne.get(&st).and_then(|v| v.iter().copied().find(|&w| !used.contains(&(st, w)))) {
        let (mut lp, mut prev, mut cur) = (vec![st], st, nx); used.insert((st, nx));
        while cur != st {
            lp.push(cur); let Some(cands) = ne.get(&cur) else { break };
            let (dx, dy) = (cur.0 as i32 - prev.0 as i32, cur.1 as i32 - prev.1 as i32);
            let Some(w) = cands.iter().copied().filter(|&w| !used.contains(&(cur, w))).min_by_key(|&w| { let d = (w.0 as i32 - cur.0 as i32, w.1 as i32 - cur.1 as i32); if d == (-dy, dx) { 0u8 } else if d == (dx, dy) { 1 } else { 2 } }) else { break };
            used.insert((cur, w)); prev = cur; cur = w;
        }
        if lp.len() >= 4 { loops.push(lp); }
    } }
    loops
}

fn split_runs(mask: &[bool], min_len: usize) -> Vec<(Vec<usize>, bool)> {
    let n = mask.len();
    if mask.iter().all(|&v| v) { return if n >= min_len { vec![((0..n).collect(), true)] } else { Vec::new() }; }
    let Some(fg) = mask.iter().position(|&v| !v) else { return Vec::new() };
    let (mut runs, mut cur) = (Vec::new(), Vec::new());
    for off in 1..=n { let i = (fg + off) % n; if mask[i] { cur.push(i); } else { if cur.len() >= min_len { runs.push((cur.clone(), false)); } cur.clear(); } }
    runs
}

fn smooth_2d(pts: &[[f32; 2]], closed: bool) -> Vec<[f32; 2]> { let n = pts.len(); (0..n).map(|i| if !closed && (i == 0 || i + 1 == n) { pts[i] } else { let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]); [0.25 * a[0] + 0.5 * b[0] + 0.25 * c[0], 0.25 * a[1] + 0.5 * b[1] + 0.25 * c[1]] }).collect() }

fn walk_chord(pts: &[[f32; 2]], start: usize, dir: isize, chord: f32, closed: bool) -> Option<[f32; 2]> {
    let (n, orig, t2, mut prev) = (pts.len(), pts[start], chord * chord, pts[start]);
    for s in 1..=(if closed { n / 2 } else { n }) {
        let cur = pts[step_idx(start, dir * s as isize, n, closed)?]; let d2 = dist2(orig, cur);
        if d2 >= t2 { let (dp, dc) = (dist2(orig, prev).sqrt(), d2.sqrt()); let t = ((chord - dp) / (dc - dp).max(1e-6)).clamp(0.0, 1.0); return Some([prev[0] + (cur[0] - prev[0]) * t, prev[1] + (cur[1] - prev[1]) * t]); }
        prev = cur;
    }
    None
}

#[inline] fn step_idx(start: usize, off: isize, n: usize, closed: bool) -> Option<usize> { if closed { Some((start as isize + off).rem_euclid(n as isize) as usize) } else { let k = start as isize + off; (k >= 0 && (k as usize) < n).then_some(k as usize) } }
#[inline] fn jstrs(v: &[String]) -> Json { Json::arr(v.iter().map(|s| Json::from(s.as_str()))) }
#[inline] fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 { let (dx, dy) = (a[0] - b[0], a[1] - b[1]); dx * dx + dy * dy }
#[inline] fn turn_deg_2d(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 { let (ux, uy, vx, vy) = (b[0] - a[0], b[1] - a[1], c[0] - b[0], c[1] - b[1]); let (lu, lv) = ((ux * ux + uy * uy).sqrt(), (vx * vx + vy * vy).sqrt()); if lu <= 1e-6 || lv <= 1e-6 { 0.0 } else { dmath::acos(((ux * vx + uy * vy) / (lu * lv)).clamp(-1.0, 1.0)) * (180.0 / PI) } }
#[inline] fn angle_deg(a: [f32; 3], b: [f32; 3]) -> f32 { dmath::acos(math3::dot(a, b).clamp(-1.0, 1.0)) * (180.0 / PI) }
#[inline] fn tri_unit_normal_f64(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<[f64; 3]> {
    let (ab, ac) = ([f64::from(b[0]) - f64::from(a[0]), f64::from(b[1]) - f64::from(a[1]), f64::from(b[2]) - f64::from(a[2])], [f64::from(c[0]) - f64::from(a[0]), f64::from(c[1]) - f64::from(a[1]), f64::from(c[2]) - f64::from(a[2])]);
    let n = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
    let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    (nl.is_finite() && nl > 1e-18).then(|| [n[0] / nl, n[1] / nl, n[2] / nl])
}
#[inline] fn angle_deg_f64(a: [f64; 3], b: [f64; 3]) -> f32 { (dmath::acos_f64((a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0)) * (180.0 / core::f64::consts::PI)) as f32 }
fn percentile(sorted: &[f32], q: f32) -> f32 { if sorted.is_empty() { 0.0 } else { sorted[(dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(sorted.len() - 1)] } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "dihedral_fairness_tests.rs"]
mod tests;
