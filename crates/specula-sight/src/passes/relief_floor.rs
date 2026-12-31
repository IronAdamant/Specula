//! Intentional-Crease Exemption Registry & SE(3)/Scale-Invariant Muscular Relief Floor (`relief_floor`).
//!
//! 1. [`EXEMPT_CREASE_LOOPS`] / [`is_exempt_crease_loop`]: canonical intentional anatomical
//!    creases exempt from smoothness upper-bound ceilings.
//! 2. [`audit_relief_floor`]: transforms geometry into [`AnatomicalFrame::from_whole_body`],
//!    normalizes relief floors by `chest_depth` + `(sex, build, muscle)` dimorphic envelopes
//!    (`DISC-D2`), and resolves unrigged (`asset.skeleton == None`) limb regions from
//!    `asset.provenance` (`loop::limb.*`) and `asset.sockets` (`bone.*` / `body.*`) (`DISC-D3`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, HandleKind, MetaValue, SkinWeightsIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{synced_joint_map, synced_socket_map, AnatomicalFrame, REF_TORSO_H_M};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{compute_vertex_normals, tri_semantic_classes};
use crate::passes::semantic_optical::SemanticClass;

mod limb_relief;

use limb_relief::{measure_arm_balance, measure_gastroc_cleft, measure_quad_relief};

/// Canonical intentional anatomical crease loops exempt from smoothness upper-bound ceilings.
pub const EXEMPT_CREASE_LOOPS: [&str; 6] = [
    "face.eyelid_crease", "body.sternal_valley", "body.spinal_furrow",
    "body.pec_sulcus", "body.deltopectoral", "body.ear_concha_rim",
];

/// Returns `true` when `name` (with optional `"loop::"`/`"loop:"` prefix, case-insensitive)
/// matches one of [`EXEMPT_CREASE_LOOPS`].
pub fn is_exempt_crease_loop(name: &str) -> bool {
    let core = name.trim().strip_prefix("loop::").or_else(|| name.trim().strip_prefix("loop:")).unwrap_or(name.trim());
    EXEMPT_CREASE_LOOPS.iter().any(|&ex| core.eq_ignore_ascii_case(ex))
}

/// Configuration & two-sided thresholds for [`audit_relief_floor`].
#[derive(Clone, Debug)]
pub struct ReliefFloorConfig { pub muscle: f32, pub min_muscle_threshold: f32, pub torso_envelope_radius_mm: f32, pub limb_envelope_radius_mm: f32, pub min_pec_belly_proj_mm: f32, pub min_sternal_cleft_depth_mm: f32, pub min_pec_sulcus_depth_mm: f32, pub min_spinal_furrow_depth_mm: f32, pub min_biceps_to_forearm_width_ratio: f32, pub min_elbow_to_biceps_girth_ratio: f32, pub min_quad_rectus_relief_mm: f32, pub min_gastroc_bilobe_cleft_mm: f32 }
impl Default for ReliefFloorConfig { fn default() -> Self { Self { muscle: 0.75, min_muscle_threshold: 0.35, torso_envelope_radius_mm: 45.0, limb_envelope_radius_mm: 25.0, min_pec_belly_proj_mm: 4.5, min_sternal_cleft_depth_mm: 1.8, min_pec_sulcus_depth_mm: 1.5, min_spinal_furrow_depth_mm: 3.0, min_biceps_to_forearm_width_ratio: 0.92, min_elbow_to_biceps_girth_ratio: 0.78, min_quad_rectus_relief_mm: 3.0, min_gastroc_bilobe_cleft_mm: 1.5 } } }

/// Quantitative report returned by [`audit_relief_floor`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReliefFloorReport { pub space: MeasureSpace, pub muscle: f32, pub skipped_low_muscle: bool, pub pec_belly_proj_mm: f32, pub sternal_cleft_depth_mm: f32, pub pec_sulcus_depth_mm: f32, pub spinal_furrow_depth_mm: f32, pub biceps_coronal_width_mm: f32, pub forearm_max_width_mm: f32, pub biceps_to_forearm_width_ratio: f32, pub elbow_girth_mm: f32, pub biceps_girth_mm: f32, pub elbow_to_biceps_girth_ratio: f32, pub quad_rectus_relief_mm: f32, pub gastroc_bilobe_cleft_mm: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl ReliefFloorReport {
    pub fn to_json(&self) -> Json { Json::obj([("space", Json::from(self.space.as_str())), ("muscle", Json::from(rn(self.muscle, 1e3))), ("skipped_low_muscle", Json::from(self.skipped_low_muscle)), ("pec_belly_proj_mm", Json::from(rn(self.pec_belly_proj_mm, 100.0))), ("sternal_cleft_depth_mm", Json::from(rn(self.sternal_cleft_depth_mm, 100.0))), ("pec_sulcus_depth_mm", Json::from(rn(self.pec_sulcus_depth_mm, 100.0))), ("spinal_furrow_depth_mm", Json::from(rn(self.spinal_furrow_depth_mm, 100.0))), ("biceps_coronal_width_mm", Json::from(rn(self.biceps_coronal_width_mm, 100.0))), ("forearm_max_width_mm", Json::from(rn(self.forearm_max_width_mm, 100.0))), ("biceps_to_forearm_width_ratio", Json::from(rn(self.biceps_to_forearm_width_ratio, 1e3))), ("elbow_girth_mm", Json::from(rn(self.elbow_girth_mm, 100.0))), ("biceps_girth_mm", Json::from(rn(self.biceps_girth_mm, 100.0))), ("elbow_to_biceps_girth_ratio", Json::from(rn(self.elbow_to_biceps_girth_ratio, 1e3))), ("quad_rectus_relief_mm", Json::from(rn(self.quad_rectus_relief_mm, 100.0))), ("gastroc_bilobe_cleft_mm", Json::from(rn(self.gastroc_bilobe_cleft_mm, 100.0))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str()))))]) }
}

/// Audits SE(3) & scale-invariant muscular relief floors on bare `SemanticClass::Skin` geometry.
pub fn audit_relief_floor(asset: &AssetIR, posed_pos: &[[f32; 3]], cfg: &ReliefFloorConfig) -> ReliefFloorReport {
    let vals = [
        cfg.muscle, cfg.min_muscle_threshold, cfg.torso_envelope_radius_mm, cfg.limb_envelope_radius_mm,
        cfg.min_pec_belly_proj_mm, cfg.min_sternal_cleft_depth_mm, cfg.min_pec_sulcus_depth_mm,
        cfg.min_spinal_furrow_depth_mm, cfg.min_biceps_to_forearm_width_ratio,
        cfg.min_elbow_to_biceps_girth_ratio, cfg.min_quad_rectus_relief_mm, cfg.min_gastroc_bilobe_cleft_mm,
    ];
    if !vals.iter().all(|v| v.is_finite()) { return ReliefFloorReport { passed: false, failures: vec!["non_finite_config".into()], ..Default::default() }; }
    if cfg.muscle < cfg.min_muscle_threshold {
        return ReliefFloorReport { space: MeasureSpace::Posed, muscle: cfg.muscle, skipped_low_muscle: true, passed: true, ..Default::default() };
    }
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if posed_pos.is_empty() || tris.is_empty() {
        return ReliefFloorReport { muscle: cfg.muscle, passed: false, failures: vec!["empty_mesh".into()], ..Default::default() };
    }

    let frame = AnatomicalFrame::from_whole_body(asset, posed_pos);
    let loc_pos = frame.map_positions(posed_pos);
    let nrms = compute_vertex_normals(&loc_pos, tris);
    let skin_v = build_skin_vert_mask(asset, loc_pos.len(), tris);
    let lm = frame.map_landmarks(&synced_socket_map(asset, posed_pos));
    let jts = frame.map_landmarks(&synced_joint_map(asset, posed_pos));
    let jpt = |al: &[&str]| al.iter().find_map(|a| {
        jts.get(*a).copied()
            .or_else(|| lm.get(&format!("bone.{a}")).copied())
            .or_else(|| lm.get(&format!("body.{a}")).copied())
            .or_else(|| lm.get(*a).copied())
    });

    let (y_hips, y_chest, y_neck, half_sh, z_mid) = resolve_torso_frame(&loc_pos, &skin_v, &jpt);
    let torso_h = (y_neck - y_hips).max(1e-3);
    let s_torso = (torso_h / REF_TORSO_H_M).max(1e-3);
    let chest_depth_m = measure_chest_depth_m(&loc_pos, &skin_v, y_chest, half_sh, s_torso).unwrap_or(0.236 * s_torso);
    let s_chest = (chest_depth_m / 0.236).max(1e-3);
    let floor_mod = compute_dimorphic_floor_mod(asset, &loc_pos, &skin_v, &lm, y_hips, half_sh, chest_depth_m, torso_h, cfg.muscle);
    let f_scl = s_chest * floor_mod;

    let skel = asset.skeleton.as_ref();
    let trunk_bones: Vec<u16> = skel.map_or(Vec::new(), |s| ["hips", "pelvis", "spine", "spine1", "spine2", "chest", "neck"].iter().filter_map(|n| s.find(n).map(|i| i as u16)).collect());
    let skin_w = asset.geometry.skin.as_ref();
    let loops = build_limb_loop_masks(asset, &loc_pos, tris);

    let (pec_proj, sternal_cleft, pec_sulcus, chest_pos) = measure_anterior_chest(
        &loc_pos, &nrms, &skin_v, skin_w, &trunk_bones, &loops.trunk, y_chest, y_neck, half_sh, z_mid,
        cfg.torso_envelope_radius_mm * 0.001 * s_torso, s_torso,
    );
    let (spinal_furrow, spine_pos) = measure_spinal_furrow(&loc_pos, &nrms, &skin_v, skin_w, &trunk_bones, &loops.trunk, y_hips, y_chest, half_sh, z_mid, s_torso);
    let (bic_w, fa_w, bic_g, el_g, arm_pos, has_arms) = measure_arm_balance(&loc_pos, &skin_v, skel, skin_w, &jpt, &loops, s_torso);
    let (bic_to_fa, el_to_bic) = (if fa_w > 1e-4 { bic_w / fa_w } else { 0.0 }, if bic_g > 1e-4 { el_g / bic_g } else { 0.0 });
    let (quad_rel, quad_pos, has_thigh) = measure_quad_relief(&loc_pos, &nrms, &skin_v, skel, skin_w, &jpt, &loops, cfg.limb_envelope_radius_mm * 0.001 * s_torso, s_torso);
    let (gastroc_cleft, calf_pos, has_calf) = measure_gastroc_cleft(&loc_pos, &nrms, &skin_v, skel, skin_w, &jpt, &loops, s_torso);

    let (min_pec, min_stern, min_sulc, min_spin, min_quad, min_gast) = (
        cfg.min_pec_belly_proj_mm * f_scl, cfg.min_sternal_cleft_depth_mm * f_scl,
        cfg.min_pec_sulcus_depth_mm * f_scl, cfg.min_spinal_furrow_depth_mm * f_scl,
        cfg.min_quad_rectus_relief_mm * f_scl, cfg.min_gastroc_bilobe_cleft_mm * f_scl,
    );

    let (mut failures, mut hotspots) = (Vec::new(), Vec::new());
    let mut chk = |ok: bool, msg: String, gate: &str, d: f32, unit: &'static str, lpos: [f32; 3], part: &str, lp: Option<&str>| {
        if !ok {
            failures.push(msg);
            let mut h = SightHotspot::new(gate, d, unit, frame.to_world(lpos), part);
            if let Some(t) = lp { h = h.with_loop_tag(t); }
            hotspots.push(h);
        }
    };
    chk(pec_proj >= min_pec, format!("pec_belly_proj_mm {pec_proj:.2} < {min_pec:.2}"), "pec_belly_low", pec_proj - min_pec, "mm", chest_pos, "torso.chest", None);
    chk(sternal_cleft >= min_stern, format!("sternal_cleft_depth_mm {sternal_cleft:.2} < {min_stern:.2}"), "sternal_cleft_flat", sternal_cleft - min_stern, "mm", [0.0, chest_pos[1], chest_pos[2]], "torso.chest", Some("body.sternal_valley"));
    chk(pec_sulcus >= min_sulc, format!("pec_sulcus_depth_mm {pec_sulcus:.2} < {min_sulc:.2}"), "pec_sulcus_flat", pec_sulcus - min_sulc, "mm", [chest_pos[0], chest_pos[1] - 0.045 * s_torso, chest_pos[2]], "torso.chest", Some("body.pec_sulcus"));
    chk(spinal_furrow >= min_spin, format!("spinal_furrow_depth_mm {spinal_furrow:.2} < {min_spin:.2}"), "spinal_furrow_flat", spinal_furrow - min_spin, "mm", spine_pos, "torso.back", Some("body.spinal_furrow"));
    if has_arms {
        chk(bic_to_fa >= cfg.min_biceps_to_forearm_width_ratio, format!("biceps_to_forearm_width_ratio {bic_to_fa:.3} < {:.2} ({bic_w:.1}/{fa_w:.1}mm)", cfg.min_biceps_to_forearm_width_ratio), "arm_width_inversion", bic_to_fa - cfg.min_biceps_to_forearm_width_ratio, "ratio", arm_pos, "limb.upper_arm", None);
        chk(el_to_bic >= cfg.min_elbow_to_biceps_girth_ratio, format!("elbow_to_biceps_girth_ratio {el_to_bic:.3} < {:.2} ({el_g:.1}/{bic_g:.1}mm)", cfg.min_elbow_to_biceps_girth_ratio), "elbow_pinch", el_to_bic - cfg.min_elbow_to_biceps_girth_ratio, "ratio", arm_pos, "limb.elbow", None);
    }
    if has_thigh { chk(quad_rel >= min_quad, format!("quad_rectus_relief_mm {quad_rel:.2} < {min_quad:.2}"), "quad_relief_low", quad_rel - min_quad, "mm", quad_pos, "limb.thigh", None); }
    if has_calf { chk(gastroc_cleft >= min_gast, format!("gastroc_bilobe_cleft_mm {gastroc_cleft:.2} < {min_gast:.2}"), "gastroc_cleft_flat", gastroc_cleft - min_gast, "mm", calf_pos, "limb.calf", None); }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    ReliefFloorReport {
        space: MeasureSpace::Posed, muscle: cfg.muscle, skipped_low_muscle: false,
        pec_belly_proj_mm: pec_proj, sternal_cleft_depth_mm: sternal_cleft, pec_sulcus_depth_mm: pec_sulcus,
        spinal_furrow_depth_mm: spinal_furrow, biceps_coronal_width_mm: bic_w, forearm_max_width_mm: fa_w,
        biceps_to_forearm_width_ratio: bic_to_fa, elbow_girth_mm: el_g, biceps_girth_mm: bic_g,
        elbow_to_biceps_girth_ratio: el_to_bic, quad_rectus_relief_mm: quad_rel, gastroc_bilobe_cleft_mm: gastroc_cleft,
        hotspots, passed: failures.is_empty(), failures,
    }
}

pub(super) struct LimbLoopMasks {
    #[allow(dead_code)]
    pub(super) has_any: bool,
    pub(super) trunk: Vec<bool>,
    pub(super) ua_l: Vec<bool>,
    pub(super) fa_l: Vec<bool>,
    pub(super) thigh_l: Vec<bool>,
    pub(super) calf_l: Vec<bool>,
}

fn build_limb_loop_masks(asset: &AssetIR, loc_pos: &[[f32; 3]], tris: &[[u32; 3]]) -> LimbLoopMasks {
    let nv = loc_pos.len();
    let mut m = LimbLoopMasks { has_any: false, trunk: vec![false; nv], ua_l: vec![false; nv], fa_l: vec![false; nv], thigh_l: vec![false; nv], calf_l: vec![false; nv] };
    let Some(prov) = asset.provenance.as_ref() else { return m };
    for entry in &prov.entries {
        let HandleKind::DrivenBy(ref h) = entry.handle else { continue };
        let Some(lp) = h.strip_prefix("loop::") else { continue };
        let kind = if lp == "limb.upper_arm" { 1 } else if lp == "limb.forearm" { 2 } else if lp == "limb.thigh" { 3 } else if lp == "limb.calf" { 4 }
            else if lp.starts_with("torso.") || lp.starts_with("body.") { 5 } else { 0 };
        if kind == 0 { continue; }
        m.has_any = true;
        let mut mark = |vi: usize| {
            if vi >= nv { return; }
            match kind {
                1 if loc_pos[vi][0] >= -0.01 => m.ua_l[vi] = true,
                2 if loc_pos[vi][0] >= -0.01 => m.fa_l[vi] = true,
                3 if loc_pos[vi][0] >= -0.01 => m.thigh_l[vi] = true,
                4 if loc_pos[vi][0] >= -0.01 => m.calf_l[vi] = true,
                5 => m.trunk[vi] = true,
                _ => {}
            }
        };
        for &(vs, ve) in &entry.vertex_ranges { for vi in (vs as usize)..(ve as usize) { mark(vi); } }
        for &(ts, te) in &entry.triangle_ranges {
            for &t in &tris[(ts as usize).min(tris.len())..(te as usize).min(tris.len())] { for v in t { mark(v as usize); } }
        }
    }
    m
}

fn measure_chest_depth_m(pos: &[[f32; 3]], skin_v: &[bool], y_chest: f32, half_sh: f32, s_torso: f32) -> Option<f32> {
    let mut zs: Vec<f32> = pos.iter().enumerate()
        .filter(|&(i, p)| skin_v[i] && p.iter().all(|c| c.is_finite()) && (p[1] - y_chest).abs() <= 0.08 * s_torso && p[0].abs() <= half_sh * 0.68)
        .map(|(_, p)| p[2]).collect();
    if zs.len() < 12 { return None; }
    zs.sort_by(f32::total_cmp);
    let d = percentile(&zs, 0.96) - percentile(&zs, 0.04);
    (d > 1e-3).then_some(d)
}

#[allow(clippy::too_many_arguments)]
fn compute_dimorphic_floor_mod(
    asset: &AssetIR, pos: &[[f32; 3]], skin_v: &[bool], lm: &BTreeMap<String, [f32; 3]>,
    y_hips: f32, half_sh: f32, chest_depth_m: f32, torso_h: f32, muscle: f32,
) -> f32 {
    let muscle_mod = ((muscle - 0.25) / 0.60).clamp(0.58, 1.0);
    let girth_ratio = chest_depth_m / torso_h.max(1e-4);
    let adipose_mod = (1.0 - 1.8 * (girth_ratio - 0.46).max(0.0)).clamp(0.72, 1.0);
    let meta_female = asset.metadata.get("sex").or_else(|| asset.metadata.get("specula.sex"))
        .is_some_and(|v| matches!(v, MetaValue::Str(s) if s.eq_ignore_ascii_case("female")));
    let sock_female = lm.contains_key("body.sex_female");
    let has_head_lms = lm.contains_key("head.face.glabella") && lm.contains_key("head.face.menton");
    let mut hip_half_w = 0.0f32;
    if has_head_lms {
        let band = 0.05 * (torso_h / REF_TORSO_H_M).max(1e-3);
        for (i, &p) in pos.iter().enumerate() {
            if skin_v[i] && (p[1] - y_hips).abs() <= band && p[0].abs() <= half_sh * 1.15 {
                hip_half_w = hip_half_w.max(p[0].abs());
            }
        }
    }
    let is_female = meta_female || sock_female || (has_head_lms && hip_half_w > 0.0 && half_sh / hip_half_w < 1.14);
    let sex_mod = if is_female { 0.78 } else { 1.0 };
    muscle_mod * adipose_mod * sex_mod
}

fn build_skin_vert_mask(asset: &AssetIR, nv: usize, tris: &[[u32; 3]]) -> Vec<bool> {
    if asset.geometry.submeshes.is_empty() { return vec![true; nv]; }
    let tri_cls = tri_semantic_classes(asset, tris.len());
    let has_skin = tri_cls.iter().any(|&(c, _)| c == SemanticClass::Skin);
    let mut mask = vec![false; nv];
    for (ti, &t) in tris.iter().enumerate() {
        if if has_skin { tri_cls[ti].0 == SemanticClass::Skin } else { !tri_cls[ti].0.is_alpha_hair() } {
            for &vi in &t { if (vi as usize) < nv { mask[vi as usize] = true; } }
        }
    }
    mask
}

fn resolve_torso_frame<F: Fn(&[&str]) -> Option<[f32; 3]>>(pos: &[[f32; 3]], skin_v: &[bool], jpt: &F) -> (f32, f32, f32, f32, f32) {
    let (mut y_lo, mut y_hi, mut z_sum, mut zn) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64, 0usize);
    for (i, &p) in pos.iter().enumerate() {
        if skin_v[i] && p.iter().all(|c| c.is_finite()) { y_lo = y_lo.min(p[1]); y_hi = y_hi.max(p[1]); z_sum += f64::from(p[2]); zn += 1; }
    }
    let span = (y_hi - y_lo).max(1e-3);
    let y_hips = jpt(&["hips", "pelvis", "seat"]).map_or(y_lo + 0.52 * span, |p| p[1]);
    let y_chest = jpt(&["chest", "spine_upper", "spine2"]).map_or(y_lo + 0.73 * span, |p| p[1]);
    let y_neck = jpt(&["neck"]).map_or(y_chest + 0.10 * span, |p| p[1]);
    let s_est = ((y_neck - y_hips).max(1e-3) / REF_TORSO_H_M).max(1e-3);
    let half_sh = match (jpt(&["upperarm_l", "upper_arm_l", "shoulder_l"]), jpt(&["upperarm_r", "upper_arm_r", "shoulder_r"])) {
        (Some(l), Some(r)) => (0.5 * (l[0] - r[0]).abs()).max(0.08 * s_est),
        _ => 0.20 * s_est,
    };
    let z_mid = jpt(&["chest", "spine", "hips"]).map_or(if zn > 0 { (z_sum / zn as f64) as f32 } else { 0.0 }, |p| p[2]);
    (y_hips, y_chest, y_neck, half_sh, z_mid)
}

pub(super) fn local_geodesic_relief_mm(pts: &[([f32; 3], [f32; 3])], r_m: f32) -> Vec<f32> {
    let r = r_m.max(1e-4);
    let cell = (r * 0.5).max(5e-5);
    let (r2, inv_2s2) = (r * r, 1.0 / (2.0 * (0.52 * r) * (0.52 * r)));
    let key = |p: [f32; 3]| [dmath::floor(p[0] / cell) as i32, dmath::floor(p[1] / cell) as i32, dmath::floor(p[2] / cell) as i32];
    let mut grid: BTreeMap<[i32; 3], Vec<usize>> = BTreeMap::new();
    for (i, &(p, _)) in pts.iter().enumerate() { grid.entry(key(p)).or_default().push(i); }
    pts.iter().map(|&(pi, ni)| {
        let (bk, mut acc, mut ws) = (key(pi), [0.0f64; 3], 0.0f64);
        for dz in -2..=2 { for dy in -2..=2 { for dx in -2..=2 {
            if let Some(list) = grid.get(&[bk[0] + dx, bk[1] + dy, bk[2] + dz]) {
                for &j in list {
                    let (pj, nj) = pts[j];
                    if math3::dot(ni, nj) <= 0.25 { continue; }
                    let d = math3::sub(pj, pi); let d2 = math3::dot(d, d);
                    if d2 <= r2 { let w = f64::from(dmath::exp(-d2 * inv_2s2)); for k in 0..3 { acc[k] += f64::from(pj[k]) * w; } ws += w; }
                }
            }
        } } }
        if ws > 1e-6 { math3::dot(math3::sub(pi, [(acc[0] / ws) as f32, (acc[1] / ws) as f32, (acc[2] / ws) as f32]), ni) * 1000.0 } else { 0.0 }
    }).collect()
}

#[allow(clippy::too_many_arguments)]
fn measure_anterior_chest(
    pos: &[[f32; 3]], nrms: &[[f32; 3]], skin_v: &[bool], skin_w: Option<&SkinWeightsIR>,
    trunk_bones: &[u16], trunk_lp: &[bool], y_chest: f32, y_neck: f32, half_sh: f32, z_mid: f32,
    r_env_m: f32, s: f32,
) -> (f32, f32, f32, [f32; 3]) {
    let has_trunk_lp = trunk_lp.iter().any(|&b| b);
    let (x_lim, y_lo, y_hi) = (half_sh * 0.78, y_chest - 0.14 * s, (y_neck - 0.01 * s).max(y_chest + 0.12 * s));
    let roi: Vec<([f32; 3], [f32; 3])> = pos.iter().enumerate().filter_map(|(i, &p)| {
        let ok_own = if !trunk_bones.is_empty() && skin_w.is_some() { bone_wsum(skin_w, i, trunk_bones) >= 0.40 }
            else if has_trunk_lp { trunk_lp[i] } else { true };
        (skin_v[i] && p.iter().all(|c| c.is_finite()) && p[0].abs() <= x_lim && p[1] >= y_lo && p[1] <= y_hi
            && p[2] >= z_mid && nrms[i][2] > 0.25 && ok_own)
            .then_some((p, nrms[i]))
    }).collect();
    let mut def_pos = [0.065 * s, y_chest + 0.015 * s, z_mid + 0.11 * s];
    if roi.len() < 8 { return (0.0, 0.0, 0.0, def_pos); }
    let geo_rel = local_geodesic_relief_mm(&roi, r_env_m);
    let (pec_y_lo, pec_y_hi) = (y_chest - 0.045 * s, (y_neck - 0.045 * s).max(y_chest + 0.065 * s));
    let (mut pec_l, mut pec_r, mut stern_zs, mut best_pec, mut max_geo) = (Vec::new(), Vec::new(), Vec::new(), (f32::NEG_INFINITY, def_pos), f32::NEG_INFINITY);
    for (k, &(p, _)) in roi.iter().enumerate() {
        if p[1] >= pec_y_lo && p[1] <= pec_y_hi {
            if p[0] >= 0.032 * s && p[0] <= half_sh * 0.68 { pec_l.push(p[2]); max_geo = max_geo.max(geo_rel[k]); if p[2] > best_pec.0 { best_pec = (p[2], p); } }
            else if p[0] <= -0.032 * s && p[0] >= -half_sh * 0.68 { pec_r.push(p[2]); max_geo = max_geo.max(geo_rel[k]); }
            else if p[0].abs() <= 0.018 * s { stern_zs.push(p[2]); }
        }
    }
    if best_pec.0.is_finite() { def_pos = best_pec.1; }
    pec_l.sort_by(f32::total_cmp); pec_r.sort_by(f32::total_cmp); stern_zs.sort_by(f32::total_cmp);
    let z_pec = match (!pec_l.is_empty(), !pec_r.is_empty()) {
        (true, true) => 0.5 * (percentile(&pec_l, 0.90) + percentile(&pec_r, 0.90)),
        (true, false) => percentile(&pec_l, 0.90), (false, true) => percentile(&pec_r, 0.90), _ => return (0.0, 0.0, 0.0, def_pos),
    };
    let sternal_cleft = (z_pec - if stern_zs.is_empty() { z_pec } else { percentile(&stern_zs, 0.35) }) * 1000.0;
    let step_y = (0.01 * s).max(1e-5);
    let mut bins: BTreeMap<i32, f32> = BTreeMap::new();
    for &(p, _) in &roi {
        if p[0].abs() >= 0.042 * s && p[0].abs() <= (half_sh * 0.62).max(0.115 * s) {
            let b = dmath::round((p[1] - y_chest) / step_y) as i32;
            bins.entry(b).and_modify(|v| *v = v.max(p[2])).or_insert(p[2]);
        }
    }
    let prof: Vec<(f32, f32)> = bins.iter().map(|(&b, &z)| (y_chest + b as f32 * step_y, z)).collect();
    let (mut pec_proj, mut sulcus) = (0.0f32, 0.0f32);
    if let Some((y_pk, z_pk)) = (prof.len() >= 5).then(|| prof.iter().copied().filter(|&(y, _)| y >= pec_y_lo && y <= pec_y_hi).max_by(|a, b| a.1.total_cmp(&b.1))).flatten() {
        let up = prof.iter().copied().filter(|&(y, _)| y >= y_pk + 0.045 * s).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or(*prof.last().unwrap());
        let lo = prof.iter().copied().filter(|&(y, _)| y <= y_pk - 0.055 * s).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or(prof[0]);
        if (up.0 - lo.0).abs() > 0.04 * s {
            let sag = (z_pk - (lo.1 + ((y_pk - lo.0) / (up.0 - lo.0)).clamp(0.0, 1.0) * (up.1 - lo.1))) * 1000.0;
            pec_proj = if max_geo.is_finite() { sag.min(max_geo.max(sag * 0.85)) } else { sag };
        }
        let ab = prof.iter().copied().filter(|&(y, _)| y <= y_pk - 0.070 * s && y >= y_pk - 0.130 * s).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(lo);
        if y_pk - ab.0 > 0.035 * s {
            for &(y, z) in &prof {
                if y <= y_pk - 0.015 * s && y >= ab.0 + 0.010 * s { sulcus = sulcus.max(((ab.1 + ((y - ab.0) / (y_pk - ab.0)).clamp(0.0, 1.0) * (z_pk - ab.1)) - z) * 1000.0); }
            }
        }
    }
    (pec_proj, sternal_cleft, sulcus, def_pos)
}

#[allow(clippy::too_many_arguments)]
fn measure_spinal_furrow(
    pos: &[[f32; 3]], nrms: &[[f32; 3]], skin_v: &[bool], skin_w: Option<&SkinWeightsIR>,
    trunk_bones: &[u16], trunk_lp: &[bool], y_hips: f32, y_chest: f32, half_sh: f32, z_mid: f32, s: f32,
) -> (f32, [f32; 3]) {
    let has_trunk_lp = trunk_lp.iter().any(|&b| b);
    let (y0, y1) = (y_hips + 0.08 * s, (y_chest + 0.04 * s).max(y_hips + 0.18 * s));
    let mut slices = Vec::new();
    for step in 0..7usize {
        let yc = y0 + (y1 - y0) * ((step as f32 + 0.5) / 7.0);
        let (mut sp, mut el, mut er) = (Vec::new(), Vec::new(), Vec::new());
        for (i, &p) in pos.iter().enumerate() {
            if !skin_v[i] || (p[1] - yc).abs() > 0.018 * s || p[2] > z_mid || nrms[i][2] >= -0.25 || p[0].abs() > half_sh * 0.72 { continue; }
            let ok_own = if !trunk_bones.is_empty() && skin_w.is_some() { bone_wsum(skin_w, i, trunk_bones) >= 0.40 }
                else if has_trunk_lp { trunk_lp[i] } else { true };
            if !ok_own { continue; }
            if p[0].abs() <= 0.016 * s { sp.push(p[2]); }
            else if (0.028 * s..=0.080 * s).contains(&p[0]) { el.push(p[2]); }
            else if (-0.080 * s..=-0.028 * s).contains(&p[0]) { er.push(p[2]); }
        }
        if sp.is_empty() || (el.is_empty() && er.is_empty()) { continue; }
        sp.sort_by(f32::total_cmp); el.sort_by(f32::total_cmp); er.sort_by(f32::total_cmp);
        let z_sp = percentile(&sp, 0.50);
        let z_er = match (!el.is_empty(), !er.is_empty()) {
            (true, true) => 0.5 * (percentile(&el, 0.15) + percentile(&er, 0.15)),
            (true, false) => percentile(&el, 0.15), _ => percentile(&er, 0.15),
        };
        slices.push(((z_sp - z_er) * 1000.0, [0.0, yc, z_sp]));
    }
    if slices.is_empty() { return (0.0, [0.0, 0.5 * (y0 + y1), z_mid - 0.10 * s]); }
    slices.sort_by(|a, b| a.0.total_cmp(&b.0));
    (slices[slices.len() / 2].0, slices[0].1)
}

pub(super) fn bone_wsum(skin: Option<&SkinWeightsIR>, v: usize, tgts: &[u16]) -> f32 {
    match skin {
        Some(SkinWeightsIR::Four { joints, weights }) if v < joints.len() => (0..4).filter(|&k| tgts.contains(&joints[v][k])).map(|k| weights[v][k]).sum(),
        Some(SkinWeightsIR::Eight { joints, weights }) if v < joints.len() => (0..8).filter(|&k| tgts.contains(&joints[v][k])).map(|k| weights[v][k]).sum(),
        _ => 0.0,
    }
}

pub(super) fn percentile(s: &[f32], q: f32) -> f32 { if s.is_empty() { 0.0 } else { s[(dmath::round((s.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(s.len() - 1)] } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "relief_floor_tests.rs"]
mod tests;

#[cfg(test)]
mod se3_unrigged_tests;
