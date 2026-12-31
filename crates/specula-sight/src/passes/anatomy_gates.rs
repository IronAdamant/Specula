//! SE(3) & Dimensionless Anatomical Geometry Gates G1, G2-geo, G4, G5-ext & G7-geo (`anatomy_gates`).
//!
//! - **G1 ([`audit_forehead_brow_fury`]):** forehead dihedral fairness, facial thirds, sex-aware
//!   brow overhang, rest brow gap & band, and Fury AU4 drop/V-tilt/knit/dz in [`AnatomicalFrame`].
//! - **G2-geo ([`audit_eyelid_cornea_geo`]):** supratarsal crease concavity, pretarsal wrap gap,
//!   lower orbicularis roll, and dimensionless `eye_r / head_h` (`[0.048, 0.058]`) + corneal dome.
//! - **G4 ([`audit_ear_morphology`]):** dimensionless `ear_h / head_h` (`[0.245, 0.305]`), hanging
//!   lobule below otobasion & intertragic notch, lateral cheek clearance, concha/scapha & tragus.
//! - **G5-ext ([`audit_hand_craft_ext`]):** `palm_len`-normalized finger circularity & `H4/H0`,
//!   MCP knuckle modulation, web gaps, wrist extension, thumb base ratio, pinky curl & thumb lock.
//! - **G7-geo ([`compute_hair_silhouette_breakup`]):** head-frame combined `__pilus_mass_ +
//!   __pilus_cards_` crown silhouette strand breakup rejecting smooth bathing-cap domes.
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

#[cfg(test)]
use core::f32::consts::PI;
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::BTreeSet;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_socket_map, AnatomicalFrame};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{build_tri_loop_map, canonical_trichion, compute_vertex_normals, tri_semantic_classes};
use crate::passes::dihedral_fairness::{audit_dihedral_fairness, DihedralFairnessConfig};
use crate::passes::semantic_optical::SemanticClass;
use crate::raster::{Camera, Canvas, Projection};

mod hand_craft_ext;
mod head_feature_probes;

pub use hand_craft_ext::{audit_hand_craft_ext, HandCraftExtConfig, HandCraftExtReport};
use head_feature_probes::{
    collect_eye_verts, collect_loop_verts, collect_submesh_verts, fit_sclera_and_cornea,
    is_female_character, measure_fury_au4, measure_rest_brow, region_dihedral_stats,
};

// ===================================== G1: FOREHEAD & BROW FURY ====================================

#[derive(Clone, Debug)]
pub struct ForeheadBrowFuryConfig { pub max_forehead_p95_dihedral_deg: f32, pub max_forehead_sharp_edge_ratio: f32, pub facial_third_range: [f32; 2], pub brow_overhang_range_mm: [f32; 2], pub rest_brow_gap_range_mm: [f32; 2], pub min_brow_band_mm: f32, pub min_fury_drop_mm: f32, pub fury_v_tilt_range_deg: [f32; 2], pub min_fury_knit_mm: f32, pub min_fury_corrugator_dz_mm: f32 }
impl Default for ForeheadBrowFuryConfig { fn default() -> Self { Self { max_forehead_p95_dihedral_deg: 24.0, max_forehead_sharp_edge_ratio: 0.04, facial_third_range: [0.27, 0.34], brow_overhang_range_mm: [1.8, 5.5], rest_brow_gap_range_mm: [13.0, 17.5], min_brow_band_mm: 6.5, min_fury_drop_mm: 7.5, fury_v_tilt_range_deg: [14.0, 24.0], min_fury_knit_mm: 3.0, min_fury_corrugator_dz_mm: 1.5 } } }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForeheadBrowFuryReport { pub space: MeasureSpace, pub forehead_p95_dihedral_deg: f32, pub forehead_sharp_edge_ratio: f32, pub trichion_third_ratio: f32, pub brow_overhang_over_cornea_mm: f32, pub rest_brow_gap_mm: f32, pub rest_brow_band_mm: f32, pub fury_checked: bool, pub fury_medial_brow_drop_mm: f32, pub fury_brow_v_tilt_deg: f32, pub fury_medial_knit_mm: f32, pub fury_corrugator_dz_mm: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl ForeheadBrowFuryReport { pub fn to_json(&self) -> Json { Json::obj([("space", Json::from(self.space.as_str())), ("forehead_p95_dihedral_deg", Json::from(rn(self.forehead_p95_dihedral_deg, 100.0))), ("forehead_sharp_edge_ratio", Json::from(rn(self.forehead_sharp_edge_ratio, 1e4))), ("trichion_third_ratio", Json::from(rn(self.trichion_third_ratio, 1e3))), ("brow_overhang_over_cornea_mm", Json::from(rn(self.brow_overhang_over_cornea_mm, 100.0))), ("rest_brow_gap_mm", Json::from(rn(self.rest_brow_gap_mm, 100.0))), ("rest_brow_band_mm", Json::from(rn(self.rest_brow_band_mm, 100.0))), ("fury_checked", Json::from(self.fury_checked)), ("fury_medial_brow_drop_mm", Json::from(rn(self.fury_medial_brow_drop_mm, 100.0))), ("fury_brow_v_tilt_deg", Json::from(rn(self.fury_brow_v_tilt_deg, 100.0))), ("fury_medial_knit_mm", Json::from(rn(self.fury_medial_knit_mm, 100.0))), ("fury_corrugator_dz_mm", Json::from(rn(self.fury_corrugator_dz_mm, 100.0))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Gate G1: Forehead dihedral smoothness, facial thirds, brow overhang, rest brow, and Fury AU4.
pub fn audit_forehead_brow_fury(asset: &AssetIR, rest_pos: &[[f32; 3]], fury_pos: Option<&[[f32; 3]]>, cfg: &ForeheadBrowFuryConfig) -> ForeheadBrowFuryReport {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if rest_pos.is_empty() || tris.is_empty() { return ForeheadBrowFuryReport { passed: false, failures: vec!["empty_mesh".into()], ..Default::default() }; }
    let frame = AnatomicalFrame::from_head(asset, rest_pos);
    let s_h = frame.scale.head_scale();
    let loc_rest = frame.map_positions(rest_pos);
    let loc_fury = fury_pos.map(|fp| AnatomicalFrame::from_head(asset, fp).map_positions(fp));
    let raw_lm = synced_socket_map(asset, rest_pos);
    let (lm, tri_cls, tri_loop) = (frame.map_landmarks(&raw_lm), tri_semantic_classes(asset, tris.len()), build_tri_loop_map(asset, tris.len()));
    let (glab, menton) = (lm.get("head.face.glabella").copied().unwrap_or([0.0, 0.0, 0.0]), lm.get("head.face.menton").copied().unwrap_or([0.0, -0.130 * s_h, -0.015 * s_h]));
    let (eye_c, trag) = (lm.get("head.eye_l.center").or_else(|| lm.get("head.eye_l.pupil")).copied().unwrap_or([0.032 * s_h, glab[1] - 0.015 * s_h, glab[2] - 0.013 * s_h]), lm.get("head.face.tragion_l").copied().unwrap_or([0.072 * s_h, glab[1] - 0.040 * s_h, glab[2] - 0.095 * s_h]));

    let (fh_p95, fh_ratio) = if tri_loop.iter().any(|l| l.as_deref() == Some("face.forehead")) {
        let dr = audit_dihedral_fairness(asset, &loc_rest, None, &DihedralFairnessConfig { loop_filter: Some("face.forehead".into()), max_p95_dihedral_deg: cfg.max_forehead_p95_dihedral_deg, max_sharp_edge_ratio: cfg.max_forehead_sharp_edge_ratio, ..Default::default() });
        (dr.p95_dihedral_deg, dr.sharp_edge_ratio)
    } else {
        let y_hi = canonical_trichion(&lm).map_or(glab[1] + 0.075 * s_h, |(t, _)| t[1] + 0.015 * s_h);
        region_dihedral_stats(&loc_rest, tris, &tri_cls, s_h, |c| c[0].abs() <= 0.068 * s_h && c[1] >= glab[1] + 0.004 * s_h && c[1] <= y_hi && c[2] >= trag[2] + 0.025 * s_h)
    };
    let mut hair_hl_y = f32::INFINITY;
    for vi in collect_submesh_verts(asset, loc_rest.len(), |s, m| (s.contains("hair") || s.contains("pilus") || m.contains("hair") || m.contains("pilus")) && !s.contains("brow") && !s.contains("beard") && !s.contains("lash") && !m.contains("brow") && !m.contains("beard")) {
        let p = loc_rest[vi];
        if p[0].abs() <= 0.018 * s_h && p[1] >= glab[1] + 0.026 * s_h && p[2] >= glab[2] - 0.050 * s_h { hair_hl_y = hair_hl_y.min(p[1]); }
    }
    let trich_y = if hair_hl_y.is_finite() { hair_hl_y } else { canonical_trichion(&lm).map_or(glab[1] + 0.056 * s_h, |(t, _)| t[1]) };
    let trich_ratio = (trich_y - glab[1]) / (trich_y - menton[1]).max(1e-4);
    let eye_vs = collect_eye_verts(asset, &loc_rest, true, s_h);
    let mut brow_z = f32::NEG_INFINITY;
    let cornea_z = if eye_vs.is_empty() {
        lm.get("head.eye_l.pupil").map_or(eye_c[2] + 0.012 * s_h, |p| p[2])
    } else {
        eye_vs.iter().map(|&vi| loc_rest[vi][2]).fold(f32::NEG_INFINITY, f32::max)
    };
    for (ti, &t) in tris.iter().enumerate() {
        if tri_cls[ti].0 == SemanticClass::Skin { for &vi in &t { if let Some(&p) = loc_rest.get(vi as usize) { if (p[0] - eye_c[0]).abs() <= 0.006 * s_h && p[1] >= eye_c[1] + 0.013 * s_h && p[1] <= eye_c[1] + 0.028 * s_h && p[2] > eye_c[2] - 0.008 * s_h { brow_z = brow_z.max(p[2]); } } } }
    }
    let brow_overhang = if brow_z.is_finite() { (brow_z - cornea_z) * 1000.0 } else { -99.0 };
    let brow_vs = collect_submesh_verts(asset, loc_rest.len(), |s, m| s.contains("brow") || m.contains("brow"));
    let (brow_gap, brow_band) = measure_rest_brow(&brow_vs, &loc_rest, &lm, s_h);
    let (f_drop, f_tilt, f_knit, f_dz) = loc_fury.as_deref().map_or((0.0, 0.0, 0.0, 0.0), |fp| {
        let ev = if !brow_vs.is_empty() { brow_vs.clone() } else { collect_loop_verts(tris, &tri_loop, "face.brow_ridge") };
        measure_fury_au4(&ev, &loc_rest, fp, &lm, s_h)
    });

    let is_fem = is_female_character(asset, rest_pos, &raw_lm);
    let ov_base = if is_fem && cfg.brow_overhang_range_mm == [1.8, 5.5] { [-2.0, 5.5] } else { cfg.brow_overhang_range_mm };
    let band_base = if is_fem && (cfg.min_brow_band_mm - 6.5).abs() < 1e-5 { 4.8 } else { cfg.min_brow_band_mm };
    let ov_rng = [ov_base[0] * s_h, ov_base[1] * s_h];
    let gap_rng = [cfg.rest_brow_gap_range_mm[0] * s_h, cfg.rest_brow_gap_range_mm[1] * s_h];
    let (min_band, min_drop, min_knit, min_dz) = (band_base * s_h, cfg.min_fury_drop_mm * s_h, cfg.min_fury_knit_mm * s_h, cfg.min_fury_corrugator_dz_mm * s_h);

    let (mut failures, mut hotspots) = (Vec::new(), Vec::new());
    let mut push = |ok: bool, msg: String, gate: &str, d: f32, u: &'static str, lpos: [f32; 3], part: &str, lp: Option<&str>| {
        if !ok { failures.push(msg); let mut h = SightHotspot::new(gate, d, u, frame.to_world(lpos), part); if let Some(t) = lp { h = h.with_loop_tag(t); } hotspots.push(h); }
    };
    push(fh_p95 <= cfg.max_forehead_p95_dihedral_deg && fh_ratio <= cfg.max_forehead_sharp_edge_ratio, format!("forehead_dihedral p95={fh_p95:.1}deg sharp={fh_ratio:.4}"), "forehead_ridge", fh_p95 - cfg.max_forehead_p95_dihedral_deg, "deg", [0.0, glab[1] + 0.03 * s_h, glab[2]], "face.forehead", Some("face.forehead"));
    push((cfg.facial_third_range[0]..=cfg.facial_third_range[1]).contains(&trich_ratio), format!("trichion_third_ratio {trich_ratio:.3} outside {:?}", cfg.facial_third_range), "facial_third_forehead", range_delta(trich_ratio, cfg.facial_third_range), "ratio", [0.0, trich_y, glab[2]], "face.forehead", None);
    push((ov_rng[0]..=ov_rng[1]).contains(&brow_overhang), format!("brow_overhang_mm {brow_overhang:.2} outside {ov_rng:?}"), "brow_overhang", range_delta(brow_overhang, ov_rng), "mm", [eye_c[0], eye_c[1] + 0.018 * s_h, cornea_z], "face.brow_ridge", None);
    push((gap_rng[0]..=gap_rng[1]).contains(&brow_gap), format!("rest_brow_gap_mm {brow_gap:.2} outside {gap_rng:?}"), "brow_gap", range_delta(brow_gap, gap_rng), "mm", glab, "brow", None);
    push(brow_band >= min_band, format!("rest_brow_band_mm {brow_band:.2} < {min_band:.1}"), "brow_thin", brow_band - min_band, "mm", [eye_c[0], eye_c[1] + 0.02 * s_h, glab[2]], "brow", None);
    if fury_pos.is_some() {
        push(f_drop >= min_drop, format!("fury_medial_brow_drop_mm {f_drop:.2} < {min_drop:.1}"), "fury_brow_drop", f_drop - min_drop, "mm", glab, "brow", None);
        push((cfg.fury_v_tilt_range_deg[0]..=cfg.fury_v_tilt_range_deg[1]).contains(&f_tilt), format!("fury_brow_v_tilt_deg {f_tilt:.1} outside {:?}", cfg.fury_v_tilt_range_deg), "fury_brow_v_tilt", range_delta(f_tilt, cfg.fury_v_tilt_range_deg), "deg", glab, "brow", None);
        push(f_knit >= min_knit, format!("fury_medial_knit_mm {f_knit:.2} < {min_knit:.1}"), "fury_brow_knit", f_knit - min_knit, "mm", glab, "brow", None);
        push(f_dz >= min_dz, format!("fury_corrugator_dz_mm {f_dz:.2} < {min_dz:.1}"), "fury_corrugator_dz", f_dz - min_dz, "mm", glab, "brow", None);
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    ForeheadBrowFuryReport { space: if fury_pos.is_some() { MeasureSpace::Posed } else { MeasureSpace::Rest }, forehead_p95_dihedral_deg: fh_p95, forehead_sharp_edge_ratio: fh_ratio, trichion_third_ratio: trich_ratio, brow_overhang_over_cornea_mm: brow_overhang, rest_brow_gap_mm: brow_gap, rest_brow_band_mm: brow_band, fury_checked: fury_pos.is_some(), fury_medial_brow_drop_mm: f_drop, fury_brow_v_tilt_deg: f_tilt, fury_medial_knit_mm: f_knit, fury_corrugator_dz_mm: f_dz, hotspots, passed: failures.is_empty(), failures }
}

// ==================================== G2-GEO: EYELID & CORNEA ======================================

#[derive(Clone, Debug)]
pub struct EyelidCorneaGeoConfig { pub min_supratarsal_concavity_mm: f32, pub max_pretarsal_wrap_gap_mm: f32, pub min_lower_orbicularis_roll_mm: f32, pub cornea_dome_apex_range_mm: [f32; 2], pub sclera_radius_range_mm: [f32; 2] }
impl Default for EyelidCorneaGeoConfig { fn default() -> Self { Self { min_supratarsal_concavity_mm: 1.1, max_pretarsal_wrap_gap_mm: 0.85, min_lower_orbicularis_roll_mm: 0.7, cornea_dome_apex_range_mm: [0.6, 1.3], sclera_radius_range_mm: [11.5, 12.7] } } }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EyelidCorneaGeoReport { pub space: MeasureSpace, pub supratarsal_concavity_mm: f32, pub pretarsal_wrap_gap_mm: f32, pub lower_orbicularis_roll_mm: f32, pub sclera_radius_mm: f32, pub cornea_dome_apex_mm: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl EyelidCorneaGeoReport { pub fn to_json(&self) -> Json { Json::obj([("space", Json::from(self.space.as_str())), ("supratarsal_concavity_mm", Json::from(rn(self.supratarsal_concavity_mm, 100.0))), ("pretarsal_wrap_gap_mm", Json::from(rn(self.pretarsal_wrap_gap_mm, 100.0))), ("lower_orbicularis_roll_mm", Json::from(rn(self.lower_orbicularis_roll_mm, 100.0))), ("sclera_radius_mm", Json::from(rn(self.sclera_radius_mm, 100.0))), ("cornea_dome_apex_mm", Json::from(rn(self.cornea_dome_apex_mm, 100.0))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Gate G2-geo: Supratarsal crease concavity, pretarsal wrap gap, lower orbicularis roll & 3D corneal dome.
pub fn audit_eyelid_cornea_geo(asset: &AssetIR, pos: &[[f32; 3]], cfg: &EyelidCorneaGeoConfig) -> EyelidCorneaGeoReport {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if pos.is_empty() || tris.is_empty() { return EyelidCorneaGeoReport { passed: false, failures: vec!["empty_mesh".into()], ..Default::default() }; }
    let frame = AnatomicalFrame::from_head(asset, pos);
    let (has_hh, s_h) = (frame.scale.head_h > 1e-4, frame.scale.head_scale());
    let loc_pos = frame.map_positions(pos);
    let (lm, tri_cls, tri_loop) = (frame.map_landmarks(&synced_socket_map(asset, pos)), tri_semantic_classes(asset, tris.len()), build_tri_loop_map(asset, tris.len()));
    let eye_vs = collect_eye_verts(asset, &loc_pos, true, s_h);
    let (eye_c, r_s, cornea_apex) = fit_sclera_and_cornea(&loc_pos, &eye_vs, &lm, s_h);
    let (sclera_mm, eye_set, has_skin) = (r_s * 1000.0, eye_vs.iter().copied().collect::<BTreeSet<_>>(), tri_cls.iter().any(|&(c, _)| c == SemanticClass::Skin));
    let (mut up_lid, mut orb, mut seen) = (Vec::new(), Vec::new(), vec![false; loc_pos.len()]);
    for (ti, &t) in tris.iter().enumerate() {
        let is_up = tri_loop[ti].as_deref() == Some("face.eyelid_upper");
        if has_skin && tri_cls[ti].0 != SemanticClass::Skin { continue; }
        for &vi in &t { let v = vi as usize; if v < loc_pos.len() && !eye_set.contains(&v) { let p = loc_pos[v]; if (p[0] - eye_c[0]).abs() <= 0.010 * s_h && (p[1] - eye_c[1]).abs() <= 0.024 * s_h && p[2] >= eye_c[2] + 0.15 * r_s {
            if is_up { up_lid.push(p); }
            if !seen[v] { seen[v] = true; orb.push(p); }
        } } }
    }
    let y_up = lm.get("head.eye_l.upper").map(|p| p[1]).unwrap_or_else(|| up_lid.iter().filter(|p| (p[0] - eye_c[0]).abs() <= 0.005 * s_h).map(|p| p[1]).fold(eye_c[1] + 0.004 * s_h, f32::min));
    let y_lo = lm.get("head.eye_l.lower").map(|p| p[1]).unwrap_or(eye_c[1] - 0.005 * s_h);
    let (mut rt, mut yt, mut rs, mut ys, mut rf, mut yf) = (f64::NEG_INFINITY, y_up + 0.0025 * s_h, f64::INFINITY, y_up + 0.0065 * s_h, f64::NEG_INFINITY, y_up + 0.0115 * s_h);
    let (mut r_ll, mut r_lr, mut r_ls) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
    for &p in &orb {
        if (p[0] - eye_c[0]).abs() > 0.0055 * s_h { continue; }
        let (dx, dy, dz) = (f64::from(p[0]) - f64::from(eye_c[0]), f64::from(p[1]) - f64::from(eye_c[1]), f64::from(p[2]) - f64::from(eye_c[2]));
        let r64 = (dx * dx + dy * dy + dz * dz).sqrt();
        let (r, du, dl) = (r64 as f32, p[1] - y_up, y_lo - p[1]);
        if (0.0005 * s_h..=0.0045 * s_h).contains(&du) && r64 > rt { rt = r64; yt = p[1]; } else if (0.0040 * s_h..=0.0092 * s_h).contains(&du) && r64 < rs { rs = r64; ys = p[1]; }
        if (0.0085 * s_h..=0.0155 * s_h).contains(&du) && r64 > rf { rf = r64; yf = p[1]; }
        if (-0.001 * s_h..=0.0015 * s_h).contains(&dl) { r_ll = r_ll.min(r); } else if (0.0015 * s_h..=0.0055 * s_h).contains(&dl) { r_lr = r_lr.max(r); } else if (0.0058 * s_h..=0.0125 * s_h).contains(&dl) { r_ls = r_ls.min(r); }
    }
    let supra = if rt.is_finite() && rs.is_finite() && rf.is_finite() && yf > yt + 1e-5 * s_h { (((rt + f64::from(((ys - yt) / (yf - yt)).clamp(0.0, 1.0)) * (rf - rt)) - rs) * 1000.0) as f32 } else { 0.0 };
    let lo_roll = if r_lr.is_finite() && r_ls.is_finite() { (r_lr - if r_ll.is_finite() { 0.5 * (r_ll + r_ls) } else { r_ls }) * 1000.0 } else { 0.0 };
    let wrap_src = if !up_lid.is_empty() { &up_lid } else { &orb };
    let mut gaps = Vec::new();
    for s in -2i32..=2 {
        let (xs, mut mg) = (eye_c[0] + s as f32 * 0.003 * s_h, f32::INFINITY);
        for &p in wrap_src {
            if (p[0] - xs).abs() <= 0.002 * s_h && (y_up - 0.0015 * s_h..=y_up + 0.0035 * s_h).contains(&p[1]) {
                let d = if !eye_vs.is_empty() { eye_vs.iter().map(|&ev| math3::length(math3::sub(p, loc_pos[ev]))).fold(f32::INFINITY, f32::min) } else { (math3::length(math3::sub(p, eye_c)) - r_s).abs() };
                mg = mg.min(d * 1000.0);
            }
        }
        if mg.is_finite() { gaps.push(mg); }
    }
    gaps.sort_by(f32::total_cmp);
    let wrap = if gaps.is_empty() { 99.0 } else { percentile(&gaps, 0.90) };

    let sclera_rng = if has_hh && cfg.sclera_radius_range_mm == [11.5, 12.7] {
        let hh_mm = frame.scale.head_h * 1000.0;
        [0.048 * hh_mm, 0.058 * hh_mm]
    } else {
        [cfg.sclera_radius_range_mm[0] * s_h, cfg.sclera_radius_range_mm[1] * s_h]
    };
    let (min_supra, max_wrap, min_roll) = (cfg.min_supratarsal_concavity_mm * s_h, cfg.max_pretarsal_wrap_gap_mm * s_h, cfg.min_lower_orbicularis_roll_mm * s_h);
    let dome_rng = [cfg.cornea_dome_apex_range_mm[0] * s_h, cfg.cornea_dome_apex_range_mm[1] * s_h];

    let (mut failures, mut hotspots) = (Vec::new(), Vec::new());
    let mut chk = |ok: bool, msg: String, gate: &str, d: f32, lpos: [f32; 3], part: &str, lp: Option<&str>| {
        if !ok { failures.push(msg); let mut h = SightHotspot::new(gate, d, "mm", frame.to_world(lpos), part); if let Some(t) = lp { h = h.with_loop_tag(t); } hotspots.push(h); }
    };
    chk(supra >= min_supra, format!("supratarsal_concavity_mm {supra:.2} < {min_supra:.2}"), "eyelid_crease_flat", supra - min_supra, [eye_c[0], ys, eye_c[2] + r_s], "eyelid_l", Some("face.eyelid_crease"));
    chk(wrap <= max_wrap, format!("pretarsal_wrap_gap_mm {wrap:.2} > {max_wrap:.2}"), "pretarsal_gap", wrap - max_wrap, [eye_c[0], y_up, eye_c[2] + r_s], "eyelid_l", Some("face.eyelid_upper"));
    chk(lo_roll >= min_roll, format!("lower_orbicularis_roll_mm {lo_roll:.2} < {min_roll:.2}"), "lower_lid_flat", lo_roll - min_roll, [eye_c[0], y_lo - 0.003 * s_h, eye_c[2] + r_s], "eyelid_l", Some("face.eyelid_lower"));
    chk((sclera_rng[0]..=sclera_rng[1]).contains(&sclera_mm), format!("sclera_radius_mm {sclera_mm:.2} outside {sclera_rng:?}"), "sclera_radius", range_delta(sclera_mm, sclera_rng), eye_c, "eye_l", None);
    chk((dome_rng[0]..=dome_rng[1]).contains(&cornea_apex), format!("cornea_dome_apex_mm {cornea_apex:.2} outside {dome_rng:?}"), "cornea_dome_flat", range_delta(cornea_apex, dome_rng), [eye_c[0], eye_c[1], eye_c[2] + r_s], "cornea_l", None);
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    EyelidCorneaGeoReport { space: MeasureSpace::Posed, supratarsal_concavity_mm: supra, pretarsal_wrap_gap_mm: wrap, lower_orbicularis_roll_mm: lo_roll, sclera_radius_mm: sclera_mm, cornea_dome_apex_mm: cornea_apex, hotspots, passed: failures.is_empty(), failures }
}

// ==================================== G4: EAR MORPHOLOGY ===========================================

#[derive(Clone, Debug)]
pub struct EarMorphologyConfig { pub aspect_range: [f32; 2], pub height_range_mm: [f32; 2], pub width_range_mm: [f32; 2], pub min_lobule_hang_below_otobasion_mm: f32, pub lobule_below_intertragic_range_mm: [f32; 2], pub min_lobule_cheek_clearance_mm: f32, pub min_concha_depth_mm: f32, pub min_scapha_depth_mm: f32, pub min_tragus_proj_mm: f32 }
impl Default for EarMorphologyConfig { fn default() -> Self { Self { aspect_range: [1.65, 2.05], height_range_mm: [59.0, 67.0], width_range_mm: [31.0, 38.0], min_lobule_hang_below_otobasion_mm: 8.0, lobule_below_intertragic_range_mm: [13.0, 19.0], min_lobule_cheek_clearance_mm: 3.5, min_concha_depth_mm: 6.0, min_scapha_depth_mm: 2.5, min_tragus_proj_mm: 2.8 } } }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EarMorphologyReport { pub space: MeasureSpace, pub ear_height_mm: f32, pub ear_width_mm: f32, pub ear_aspect: f32, pub lobule_hang_below_otobasion_mm: f32, pub lobule_height_below_intertragic_mm: f32, pub lobule_cheek_clearance_mm: f32, pub concha_depth_mm: f32, pub scapha_depth_mm: f32, pub tragus_proj_mm: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl EarMorphologyReport { pub fn to_json(&self) -> Json { Json::obj([("space", Json::from(self.space.as_str())), ("ear_height_mm", Json::from(rn(self.ear_height_mm, 100.0))), ("ear_width_mm", Json::from(rn(self.ear_width_mm, 100.0))), ("ear_aspect", Json::from(rn(self.ear_aspect, 1e3))), ("lobule_hang_below_otobasion_mm", Json::from(rn(self.lobule_hang_below_otobasion_mm, 100.0))), ("lobule_height_below_intertragic_mm", Json::from(rn(self.lobule_height_below_intertragic_mm, 100.0))), ("lobule_cheek_clearance_mm", Json::from(rn(self.lobule_cheek_clearance_mm, 100.0))), ("concha_depth_mm", Json::from(rn(self.concha_depth_mm, 100.0))), ("scapha_depth_mm", Json::from(rn(self.scapha_depth_mm, 100.0))), ("tragus_proj_mm", Json::from(rn(self.tragus_proj_mm, 100.0))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Gate G4: Ear proportions (`ear_h / head_h`), free hanging earlobe, cheek clearance, concha, scapha, and tragus.
pub fn audit_ear_morphology(asset: &AssetIR, pos: &[[f32; 3]], cfg: &EarMorphologyConfig) -> EarMorphologyReport {
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if pos.is_empty() || tris.is_empty() { return EarMorphologyReport { passed: false, failures: vec!["empty_mesh".into()], ..Default::default() }; }
    let frame = AnatomicalFrame::from_head(asset, pos);
    let (has_hh, s_h) = (frame.scale.head_h > 1e-4, frame.scale.head_scale());
    let loc_pos = frame.map_positions(pos);
    let (tri_cls, tri_loop, nrms) = (tri_semantic_classes(asset, tris.len()), build_tri_loop_map(asset, tris.len()), compute_vertex_normals(&loc_pos, tris));
    let is_ear_tag = |l: Option<&str>| matches!(l, Some("face.ear" | "face.ear_root"));
    let (has_ear_lp, has_skin, mut ear_vs, mut non_ear) = (tri_loop.iter().any(|l| is_ear_tag(l.as_deref())), tri_cls.iter().any(|&(c, _)| c == SemanticClass::Skin), BTreeSet::new(), BTreeSet::new());
    for (ti, &t) in tris.iter().enumerate() {
        if has_skin && tri_cls[ti].0 != SemanticClass::Skin { continue; }
        let is_ear = !has_ear_lp || is_ear_tag(tri_loop[ti].as_deref());
        for &vi in &t { let v = vi as usize; if v < loc_pos.len() && loc_pos[v][0] > 0.005 * s_h { if is_ear { ear_vs.insert(v); } else { non_ear.insert(v); } } }
    }
    if ear_vs.len() < 8 { return EarMorphologyReport { passed: false, failures: vec!["missing_ear_geometry".into()], ..Default::default() }; }
    let (mut y_lo, mut y_hi, mut z_lo, mut z_hi, mut x_lo) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
    for &v in &ear_vs { let p = loc_pos[v]; y_lo = y_lo.min(p[1]); y_hi = y_hi.max(p[1]); z_lo = z_lo.min(p[2]); z_hi = z_hi.max(p[2]); x_lo = x_lo.min(p[0]); }
    let ((h_m, w_m), seam) = (((y_hi - y_lo).max(1e-5), (z_hi - z_lo).max(1e-5)), ear_vs.iter().copied().filter(|v| non_ear.contains(v)).collect::<Vec<_>>());
    let (h_mm, w_mm, aspect) = (h_m * 1000.0, w_m * 1000.0, h_m / w_m);
    let (y_otob, x_cheek) = if !seam.is_empty() {
        let yo = seam.iter().map(|&v| loc_pos[v][1]).fold(f32::INFINITY, f32::min);
        let xc = seam.iter().filter(|&&v| loc_pos[v][1] <= yo + 0.015 * s_h).map(|&v| loc_pos[v][0]).fold(f32::INFINITY, f32::min);
        (yo, if xc.is_finite() { xc.min(x_lo) } else { x_lo })
    } else {
        let yo = ear_vs.iter().filter(|&&v| loc_pos[v][0] <= x_lo + 0.0018 * s_h).map(|&v| loc_pos[v][1]).fold(f32::INFINITY, f32::min);
        (if yo.is_finite() { yo } else { y_lo }, x_lo)
    };
    let (lob_hang, y_mid) = (((y_otob - y_lo) * 1000.0).max(0.0), 0.5 * (y_lo + y_hi));
    let lob_clr = ((ear_vs.iter().filter(|&&v| loc_pos[v][1] <= y_lo + 0.25 * h_m).map(|&v| loc_pos[v][0]).fold(x_cheek, f32::max) - x_cheek) * 1000.0).max(0.0);
    let (mut hx, mut sx, mut ax, mut cx, mut tx, mut ty) = (f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, y_mid);
    let band_y = 0.143 * h_m;
    for &v in &ear_vs {
        if nrms[v][0] <= 0.05 { continue; }
        let (p, u) = (loc_pos[v], (loc_pos[v][2] - z_lo) / w_m);
        if (p[1] - y_mid).abs() <= band_y { hx = if u <= 0.22 { hx.max(p[0]) } else { hx }; sx = if (0.16..=0.38).contains(&u) { sx.min(p[0]) } else { sx }; ax = if (0.35..=0.62).contains(&u) { ax.max(p[0]) } else { ax }; cx = if (0.55..=0.86).contains(&u) { cx.min(p[0]) } else { cx }; }
        if u >= 0.78 && (y_lo + 0.26 * h_m..=y_lo + 0.58 * h_m).contains(&p[1]) && p[0] > tx { tx = p[0]; ty = p[1]; }
    }
    let scapha = if hx.is_finite() && ax.is_finite() && sx.is_finite() { (0.5 * (hx + ax) - sx).max(0.0) * 1000.0 } else { 0.0 };
    let concha = if ax.is_finite() && cx.is_finite() { (ax - cx).max(0.0) * 1000.0 } else { 0.0 };
    let tragus = if tx.is_finite() && cx.is_finite() { (tx - cx).max(0.0) * 1000.0 } else { 0.0 };
    let (mut notch_y, mut notch_x) = (y_otob, f32::INFINITY);
    if tragus >= 1.0 * s_h { for &v in &ear_vs { let p = loc_pos[v]; if nrms[v][0] > 0.05 && (p[2] - z_lo) / w_m >= 0.62 && p[1] >= y_lo + 0.14 * h_m && p[1] <= ty - 0.002 * s_h && p[0] < notch_x { notch_x = p[0]; notch_y = p[1]; } } }
    let lob_inter = ((notch_y - y_lo) * 1000.0).max(0.0);

    let (h_rng, w_rng) = if has_hh {
        let hh_mm = frame.scale.head_h * 1000.0;
        let hr = if cfg.height_range_mm == [59.0, 67.0] { [0.245 * hh_mm, 0.305 * hh_mm] } else { [cfg.height_range_mm[0] * s_h, cfg.height_range_mm[1] * s_h] };
        let wr = if cfg.width_range_mm == [31.0, 38.0] { [0.125 * hh_mm, 0.175 * hh_mm] } else { [cfg.width_range_mm[0] * s_h, cfg.width_range_mm[1] * s_h] };
        (hr, wr)
    } else {
        (cfg.height_range_mm, cfg.width_range_mm)
    };
    let lob_inter_rng = [cfg.lobule_below_intertragic_range_mm[0] * s_h, cfg.lobule_below_intertragic_range_mm[1] * s_h];
    let (min_hang, min_clr, min_con, min_sca, min_tra) = (
        cfg.min_lobule_hang_below_otobasion_mm * s_h, cfg.min_lobule_cheek_clearance_mm * s_h,
        cfg.min_concha_depth_mm * s_h, cfg.min_scapha_depth_mm * s_h, cfg.min_tragus_proj_mm * s_h,
    );

    let (ctr, mut failures, mut hotspots) = (frame.to_world([x_cheek + 0.012 * s_h, y_mid, 0.5 * (z_lo + z_hi)]), Vec::new(), Vec::new());
    let mut chk = |ok: bool, msg: String, gate: &str, d: f32, u: &'static str, lp: &str| { if !ok { failures.push(msg); hotspots.push(SightHotspot::new(gate, d, u, ctr, "ear_l").with_loop_tag(lp)); } };
    chk((cfg.aspect_range[0]..=cfg.aspect_range[1]).contains(&aspect), format!("ear_aspect {aspect:.3} outside {:?}", cfg.aspect_range), "ear_aspect", range_delta(aspect, cfg.aspect_range), "ratio", "face.ear");
    chk((h_rng[0]..=h_rng[1]).contains(&h_mm), format!("ear_height_mm {h_mm:.1} outside {h_rng:?}"), "ear_height", range_delta(h_mm, h_rng), "mm", "face.ear");
    chk((w_rng[0]..=w_rng[1]).contains(&w_mm), format!("ear_width_mm {w_mm:.1} outside {w_rng:?}"), "ear_width", range_delta(w_mm, w_rng), "mm", "face.ear");
    chk(lob_hang >= min_hang, format!("lobule_hang_below_otobasion_mm {lob_hang:.2} < {min_hang:.1}"), "lobule_glued", lob_hang - min_hang, "mm", "face.ear");
    chk((lob_inter_rng[0]..=lob_inter_rng[1]).contains(&lob_inter), format!("lobule_height_below_intertragic_mm {lob_inter:.2} outside {lob_inter_rng:?}"), "lobule_height", range_delta(lob_inter, lob_inter_rng), "mm", "face.ear");
    chk(lob_clr >= min_clr, format!("lobule_cheek_clearance_mm {lob_clr:.2} < {min_clr:.1}"), "lobule_cheek_crush", lob_clr - min_clr, "mm", "face.ear");
    chk(concha >= min_con, format!("concha_depth_mm {concha:.2} < {min_con:.1}"), "ear_concha_flat", concha - min_con, "mm", "body.ear_concha_rim");
    chk(scapha >= min_sca, format!("scapha_depth_mm {scapha:.2} < {min_sca:.1}"), "ear_scapha_flat", scapha - min_sca, "mm", "face.ear");
    chk(tragus >= min_tra, format!("tragus_proj_mm {tragus:.2} < {min_tra:.1}"), "ear_tragus_flat", tragus - min_tra, "mm", "face.ear");
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    EarMorphologyReport { space: MeasureSpace::Rest, ear_height_mm: h_mm, ear_width_mm: w_mm, ear_aspect: aspect, lobule_hang_below_otobasion_mm: lob_hang, lobule_height_below_intertragic_mm: lob_inter, lobule_cheek_clearance_mm: lob_clr, concha_depth_mm: concha, scapha_depth_mm: scapha, tragus_proj_mm: tragus, hotspots, passed: failures.is_empty(), failures }
}

// ======================= G7-GEO: COMBINED HAIR SILHOUETTE STRAND BREAKUP ===========================

/// Combined `__pilus_mass_ + __pilus_cards_` crown silhouette strand breakup across 3 local views.
pub fn compute_hair_silhouette_breakup(asset: &AssetIR, posed_pos: &[[f32; 3]]) -> f32 {
    let frame = AnatomicalFrame::from_head(asset, posed_pos);
    let (tris, mut htris, mut lo, mut hi) = (asset.geometry.indices.as_chunks::<3>().0, Vec::new(), [f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for sm in &asset.geometry.submeshes {
        let (sn, mn) = (sm.name.to_ascii_lowercase(), asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()).to_ascii_lowercase());
        if !(sn.contains("__pilus_mass_") || sn.contains("__pilus_cards_") || mn.contains("__pilus_mass_") || mn.contains("__pilus_cards_")) || sn.contains("beard") || sn.contains("brow") || sn.contains("lash") || mn.contains("beard") || mn.contains("brow") || mn.contains("lash") { continue; }
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len()));
        for &t in &tris[s..e] { if t.iter().all(|&i| posed_pos.get(i as usize).is_some_and(|p| p.iter().all(|c| c.is_finite()))) { let tri = [frame.to_local(posed_pos[t[0] as usize]), frame.to_local(posed_pos[t[1] as usize]), frame.to_local(posed_pos[t[2] as usize])]; for p in tri { lo = math3::vmin(lo, p); hi = math3::vmax(hi, p); } htris.push(tri); } }
    }
    if htris.is_empty() || !lo[0].is_finite() { return 0.0; }
    let (ctr, rad, sz, mut scores) = (math3::scale(math3::add(lo, hi), 0.5), (math3::length(math3::sub(hi, lo)) * 0.5).max(1e-3), 160u32, Vec::new());
    for &(az, el) in &[(0.0f32, 8.0f32), (90.0, 8.0), (145.0, 14.0)] {
        let ((saz, caz), (sel, cel)) = (dmath::sin_cos(az.to_radians()), dmath::sin_cos(el.to_radians()));
        let cam = Camera::look_at(math3::add(ctr, math3::scale([cel * saz, sel, cel * caz], rad * 6.0)), ctr, [0.0, 1.0, 0.0], Projection::Ortho { half_height: rad * 1.25, near: 0.001, far: rad * 20.0 });
        let (mut canvas, mut ids) = (Canvas::new(sz, sz, [0, 0, 0, 255]), vec![0u32; (sz * sz) as usize]);
        for &t in &htris { canvas.draw_triangle_flat(&cam, t, [255; 4], Some((&mut ids, 1))); }
        let (mut sx, mut sy, mut cnt) = (0.0f64, 0.0f64, 0usize);
        for py in 0..sz { for px in 0..sz { if ids[(py * sz + px) as usize] == 1 { sx += px as f64; sy += py as f64; cnt += 1; } } }
        if cnt < 48 { continue; }
        const B: usize = 72;
        let (cx, cy, mut rmax) = ((sx / cnt as f64) as f32, (sy / cnt as f64) as f32, [0.0f32; B]);
        for py in 0..sz { for px in 0..sz { if ids[(py * sz + px) as usize] == 1 { let (dx, dy) = (px as f32 - cx, py as f32 - cy); let b = (dmath::floor(dmath::atan2(dy, dx).rem_euclid(core::f32::consts::TAU) / core::f32::consts::TAU * B as f32) as usize).min(B - 1); rmax[b] = rmax[b].max((dx * dx + dy * dy).sqrt()); } } }
        let mut sm = rmax;
        for _ in 0..10 { let p = sm; for i in 0..B { sm[i] = 0.25 * p[(i + B - 1) % B] + 0.5 * p[i] + 0.25 * p[(i + 1) % B]; } }
        let rm = sm.iter().sum::<f32>() / B as f32;
        if rm > 6.0 { scores.push(((0..B).map(|i| { let d = rmax[i] - sm[i]; d * d }).sum::<f32>() / B as f32).sqrt() / rm); }
    }
    if scores.is_empty() { 0.0 } else { scores.iter().sum::<f32>() / scores.len() as f32 }
}

#[inline] pub(super) fn range_delta(v: f32, r: [f32; 2]) -> f32 { if v < r[0] { v - r[0] } else if v > r[1] { v - r[1] } else { 0.0 } }
pub(super) fn percentile(s: &[f32], q: f32) -> f32 { if s.is_empty() { 0.0 } else { s[(dmath::round((s.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(s.len() - 1)] } }
#[inline] pub(super) fn jstrs(v: &[String]) -> Json { Json::arr(v.iter().map(|s| Json::from(s.as_str()))) }
#[inline] pub(super) fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "anatomy_gates_tests.rs"]
mod tests;

#[cfg(test)]
mod se3_scale_tests;
