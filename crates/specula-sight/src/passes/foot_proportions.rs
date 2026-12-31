//! Gate G6: SE(3) & Scale-Invariant Anatomical Foot Proportions, Arch Clearance & Toe Cascade (`foot_proportions`).
//!
//! Projects geometry into an intrinsic plantar-contact + heel-to-ball [`AnatomicalFrame`] so
//! arbitrary 3D rotations, `±10 m` translations, and `0.25x..2.5x` uniform scales evaluate with
//! `< 1e-4` invariance without external vertex un-rotation, normalizing `mm` gates by `foot_len`.
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::{AnatomicalFrame, REF_FOOT_LEN_M};
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{build_tri_loop_map, compute_vertex_normals, tri_semantic_classes};
use crate::passes::quad_topology::{weld_subset_eps, DEFAULT_WELD_EPS_M};
use crate::passes::semantic_optical::SemanticClass;

/// Threshold configuration for [`audit_foot_proportions`] (Gate G6).
#[derive(Clone, Debug)]
pub struct FootProportionsConfig {
    pub side: String, pub min_arch_clearance_mm: f32, pub max_arch_clearance_mm: f32,
    pub max_lateral_border_mm: f32, pub hallux_free_ratio: [f32; 2], pub toe2_free_ratio: [f32; 2],
    pub toe5_free_ratio: [f32; 2], pub max_inter_toe_gap_mm: f32, pub max_toe_pulp_y_mm: f32,
    pub max_nail_to_toe_width_ratio: f32, pub max_ball_to_web_slope_deg: f32,
}
impl Default for FootProportionsConfig {
    fn default() -> Self {
        Self {
            side: "l".into(), min_arch_clearance_mm: 12.0, max_arch_clearance_mm: 23.0, max_lateral_border_mm: 3.0,
            hallux_free_ratio: [0.15, 0.21], toe2_free_ratio: [0.11, 0.16], toe5_free_ratio: [0.06, 0.11],
            max_inter_toe_gap_mm: 2.2, max_toe_pulp_y_mm: 1.2, max_nail_to_toe_width_ratio: 0.85, max_ball_to_web_slope_deg: 38.0,
        }
    }
}

/// Quantitative report returned by [`audit_foot_proportions`] (Gate G6).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FootProportionsReport {
    pub space: MeasureSpace, pub side: String, pub foot_length_mm: f32, pub foot_breadth_mm: f32,
    pub ground_y_mm: f32, pub medial_arch_clearance_mm: f32, pub lateral_border_clearance_mm: f32,
    pub toe_count_detected: u32, pub toe_free_len_mm: [f32; 5], pub toe_free_ratios: [f32; 5],
    pub toe_widths_mm: [f32; 5], pub inter_toe_gaps_mm: [f32; 4], pub max_inter_toe_gap_mm: f32,
    pub monotonic_length_cascade: bool, pub monotonic_width_cascade: bool, pub toe_pulp_y_mm: [f32; 5],
    pub max_toe_pulp_y_mm: f32, pub nail_width_ratios: [f32; 5], pub max_nail_width_ratio: f32,
    pub dorsal_ball_to_web_slope_deg: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl FootProportionsReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())), ("side", Json::from(self.side.as_str())),
            ("foot_length_mm", Json::from(rn(self.foot_length_mm, 100.0))), ("foot_breadth_mm", Json::from(rn(self.foot_breadth_mm, 100.0))),
            ("ground_y_mm", Json::from(rn(self.ground_y_mm, 100.0))),
            ("medial_arch_clearance_mm", Json::from(rn(self.medial_arch_clearance_mm, 100.0))),
            ("lateral_border_clearance_mm", Json::from(rn(self.lateral_border_clearance_mm, 100.0))),
            ("toe_count_detected", Json::from(self.toe_count_detected)),
            ("toe_free_len_mm", Json::arr(self.toe_free_len_mm.map(|v| Json::from(rn(v, 100.0))))),
            ("toe_free_ratios", Json::arr(self.toe_free_ratios.map(|v| Json::from(rn(v, 1e3))))),
            ("toe_widths_mm", Json::arr(self.toe_widths_mm.map(|v| Json::from(rn(v, 100.0))))),
            ("inter_toe_gaps_mm", Json::arr(self.inter_toe_gaps_mm.map(|v| Json::from(rn(v, 100.0))))),
            ("max_inter_toe_gap_mm", Json::from(rn(self.max_inter_toe_gap_mm, 100.0))),
            ("monotonic_length_cascade", Json::from(self.monotonic_length_cascade)),
            ("monotonic_width_cascade", Json::from(self.monotonic_width_cascade)),
            ("toe_pulp_y_mm", Json::arr(self.toe_pulp_y_mm.map(|v| Json::from(rn(v, 100.0))))),
            ("max_toe_pulp_y_mm", Json::from(rn(self.max_toe_pulp_y_mm, 100.0))),
            ("nail_width_ratios", Json::arr(self.nail_width_ratios.map(|v| Json::from(rn(v, 1e3))))),
            ("max_nail_width_ratio", Json::from(rn(self.max_nail_width_ratio, 1e3))),
            ("dorsal_ball_to_web_slope_deg", Json::from(rn(self.dorsal_ball_to_web_slope_deg, 100.0))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed", Json::from(self.passed)), ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

struct ToeCluster { verts: Vec<usize>, x_lat_mid: f32, z_web: f32, z_tip: f32, free_len_mm: f32, width_mm: f32, tip_width_mm: f32, pulp_y_mm: f32, centroid: [f32; 3] }

/// Runs Gate G6 SE(3) & scale-invariant anatomical foot & toe audit on `side` (`"l"` or `"r"`).
pub fn audit_foot_proportions(asset: &AssetIR, posed_pos: &[[f32; 3]], cfg: &FootProportionsConfig) -> FootProportionsReport {
    let side = if cfg.side.eq_ignore_ascii_case("r") || cfg.side.eq_ignore_ascii_case("right") { "r" } else { "l" };
    let cfg_ok = [
        cfg.min_arch_clearance_mm, cfg.max_arch_clearance_mm, cfg.max_lateral_border_mm,
        cfg.hallux_free_ratio[0], cfg.hallux_free_ratio[1], cfg.toe2_free_ratio[0], cfg.toe2_free_ratio[1],
        cfg.toe5_free_ratio[0], cfg.toe5_free_ratio[1], cfg.max_inter_toe_gap_mm, cfg.max_toe_pulp_y_mm,
        cfg.max_nail_to_toe_width_ratio, cfg.max_ball_to_web_slope_deg,
    ].iter().all(|v| v.is_finite());
    if !cfg_ok { return fail_report(side, "non_finite_config"); }
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    if posed_pos.is_empty() || tris.is_empty() { return fail_report(side, "empty_mesh"); }

    let frame = AnatomicalFrame::from_foot(asset, posed_pos, side);
    let loc_pos = frame.map_positions(posed_pos);
    let (tri_cls, tri_loop, lat_sign) = (tri_semantic_classes(asset, tris.len()), build_tri_loop_map(asset, tris.len()), if side == "r" { -1.0f32 } else { 1.0f32 });
    let (foot_verts, toe_tri_ids) = collect_foot_subset(asset, posed_pos, &loc_pos, tris, &tri_cls, &tri_loop, side);
    if foot_verts.len() < 16 { return fail_report(side, &format!("missing_foot_geometry_{side}")); }

    let (mut z_heel, mut z_tip, mut xl_lo, mut xl_hi) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for &vi in &foot_verts {
        let p = loc_pos[vi]; z_heel = z_heel.min(p[2]); z_tip = z_tip.max(p[2]);
        let xl = p[0] * lat_sign; xl_lo = xl_lo.min(xl); xl_hi = xl_hi.max(xl);
    }
    let fl_m = z_tip - z_heel;
    if !fl_m.is_finite() || fl_m < 0.005 { return fail_report(side, "degenerate_foot_length"); }
    let s_foot = (fl_m / REF_FOOT_LEN_M).max(1e-3);
    let (fl_mm, fb_mm) = (fl_m * 1000.0, (xl_hi - xl_lo).max(0.0) * 1000.0);

    let mut sole_ys: Vec<f32> = foot_verts.iter().filter_map(|&vi| (loc_pos[vi][2] <= z_heel + 0.74 * fl_m).then_some(loc_pos[vi][1])).collect();
    sole_ys.sort_by(f32::total_cmp);
    let y_ground = if sole_ys.is_empty() { 0.0 } else { sole_ys[(sole_ys.len() / 50).min(sole_ys.len() - 1)] };

    let (arch_mm, lat_border_mm, arch_pos) = measure_arch_and_lateral(&loc_pos, &foot_verts, z_heel, fl_m, lat_sign, y_ground);
    let toes = extract_five_toes(&loc_pos, tris, &foot_verts, &toe_tri_ids, z_heel, fl_m, lat_sign, y_ground, s_foot);

    let (min_arch, max_arch) = (cfg.min_arch_clearance_mm * s_foot, cfg.max_arch_clearance_mm * s_foot);
    let (max_lat, max_gap, max_pulp) = (cfg.max_lateral_border_mm * s_foot, cfg.max_inter_toe_gap_mm * s_foot, cfg.max_toe_pulp_y_mm * s_foot);

    let (part, mut failures, mut hotspots) = (format!("foot_{side}"), Vec::new(), Vec::new());
    if !(min_arch..=max_arch).contains(&arch_mm) {
        failures.push(format!("medial_arch_clearance_mm {arch_mm:.2} outside [{min_arch:.1}, {max_arch:.1}]"));
        let d = if arch_mm < min_arch { arch_mm - min_arch } else { arch_mm - max_arch };
        hotspots.push(SightHotspot::new("foot_medial_arch", d, "mm", frame.to_world(arch_pos), &part).with_loop_tag("limb.foot"));
    }
    if lat_border_mm > max_lat {
        failures.push(format!("lateral_border_clearance_mm {lat_border_mm:.2} > {max_lat:.1}"));
        hotspots.push(SightHotspot::new("foot_lateral_hover", lat_border_mm - max_lat, "mm", frame.to_world([xl_hi * lat_sign, y_ground + lat_border_mm * 0.001, z_heel + 0.48 * fl_m]), &part).with_loop_tag("limb.foot"));
    }

    let (mut t_len, mut t_rat, mut t_w, mut t_pulp, mut gaps, mut nail_r) = ([0.0; 5], [0.0; 5], [0.0; 5], [0.0; 5], [0.0; 4], [0.0; 5]);
    let (mut mono_len, mut mono_w) = (false, false);
    let z_web_ref = if toes.len() == 5 {
        for (k, tc) in toes.iter().enumerate() { t_len[k] = tc.free_len_mm; t_rat[k] = tc.free_len_mm / fl_mm; t_w[k] = tc.width_mm; t_pulp[k] = tc.pulp_y_mm; }
        for (k, name, rng) in [(0usize, "hallux", cfg.hallux_free_ratio), (1, "toe_2", cfg.toe2_free_ratio), (4, "toe_5", cfg.toe5_free_ratio)] {
            if !(rng[0]..=rng[1]).contains(&t_rat[k]) {
                failures.push(format!("{name}_free_ratio {:.3} outside [{:.2}, {:.2}]", t_rat[k], rng[0], rng[1]));
                let d = if t_rat[k] < rng[0] { t_rat[k] - rng[0] } else { t_rat[k] - rng[1] };
                hotspots.push(SightHotspot::new("toe_free_ratio", d, "ratio", frame.to_world(toes[k].centroid), format!("{part}.{name}")).with_loop_tag("foot.toes"));
            }
        }
        for w in 0..4usize {
            let (g_mm, g_pos) = measure_toe_pair_gap(&loc_pos, &toes[w], &toes[w + 1], lat_sign, s_foot);
            gaps[w] = g_mm;
            if g_mm > max_gap {
                failures.push(format!("inter_toe_gap_{}_{} {g_mm:.2}mm > {max_gap:.1}mm", w + 1, w + 2));
                hotspots.push(SightHotspot::new("inter_toe_gap", g_mm - max_gap, "mm", frame.to_world(g_pos), &part).with_loop_tag("foot.toes"));
            }
        }
        mono_len = (0..4).all(|k| t_len[k] > t_len[k + 1] - 0.5 * s_foot && toes[k].z_tip >= toes[k + 1].z_tip - 0.002 * s_foot) && t_len[0] > t_len[4];
        mono_w = t_w[0] > t_w[1] && (1..4).all(|k| t_w[k] >= t_w[k + 1] - 0.6 * s_foot) && t_w[0] > t_w[4];
        if !mono_len { failures.push(format!("non_monotonic_toe_length_cascade {:?}", t_len.map(|v| rn(v, 10.0)))); hotspots.push(SightHotspot::new("toe_length_cascade", t_len[4] - t_len[0], "mm", frame.to_world(toes[4].centroid), &part).with_loop_tag("foot.toes")); }
        if !mono_w { failures.push(format!("non_monotonic_toe_width_cascade {:?}", t_w.map(|v| rn(v, 10.0)))); hotspots.push(SightHotspot::new("toe_width_cascade", t_w[4] - t_w[0], "mm", frame.to_world(toes[4].centroid), &part).with_loop_tag("foot.toes")); }
        for k in 0..5usize {
            if t_pulp[k] > max_pulp {
                failures.push(format!("toe_{}_pulp_hover {:.2}mm > {max_pulp:.1}mm", k + 1, t_pulp[k]));
                hotspots.push(SightHotspot::new("toe_pulp_hover", t_pulp[k] - max_pulp, "mm", frame.to_world([toes[k].centroid[0], y_ground + t_pulp[k] * 0.001, toes[k].z_tip]), &part).with_loop_tag("foot.toes"));
            }
        }
        nail_r = measure_toenail_ratios(asset, &loc_pos, tris, &tri_loop, &toes, z_heel, z_tip, y_ground, lat_sign, s_foot);
        for k in 0..5usize {
            if nail_r[k] > cfg.max_nail_to_toe_width_ratio {
                failures.push(format!("toenail_{}_overhang_ratio {:.3} > {:.2}", k + 1, nail_r[k], cfg.max_nail_to_toe_width_ratio));
                hotspots.push(SightHotspot::new("toenail_overhang", nail_r[k] - cfg.max_nail_to_toe_width_ratio, "ratio", frame.to_world(toes[k].centroid), &part).with_loop_tag("foot.nails"));
            }
        }
        toes[0].z_web.min(toes[1].z_web).min(toes[2].z_web)
    } else {
        failures.push(format!("expected_5_toes_found_{}", toes.len()));
        hotspots.push(SightHotspot::new("toe_count", toes.len() as f32 - 5.0, "ratio", frame.to_world([0.5 * (xl_lo + xl_hi) * lat_sign, y_ground + 0.02 * s_foot, z_tip]), &part).with_loop_tag("foot.toes"));
        z_heel + 0.74 * fl_m
    };

    let loc_nrms = compute_vertex_normals(&loc_pos, tris);
    let (slope_deg, slope_pos) = measure_dorsal_ball_to_web_slope(&loc_pos, &loc_nrms, &foot_verts, z_heel, fl_m, z_web_ref, xl_lo, xl_hi, lat_sign, y_ground, s_foot);
    if slope_deg > cfg.max_ball_to_web_slope_deg {
        failures.push(format!("dorsal_ball_to_web_slope_deg {slope_deg:.1} > {:.1}", cfg.max_ball_to_web_slope_deg));
        hotspots.push(SightHotspot::new("dorsal_ball_cliff", slope_deg - cfg.max_ball_to_web_slope_deg, "deg", frame.to_world(slope_pos), &part).with_loop_tag("limb.foot"));
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    let world_ground_y = frame.to_world([0.0, y_ground, 0.0])[1] * 1000.0;
    FootProportionsReport {
        space: MeasureSpace::Posed, side: side.into(), foot_length_mm: fl_mm, foot_breadth_mm: fb_mm,
        ground_y_mm: world_ground_y, medial_arch_clearance_mm: arch_mm, lateral_border_clearance_mm: lat_border_mm,
        toe_count_detected: toes.len() as u32, toe_free_len_mm: t_len, toe_free_ratios: t_rat, toe_widths_mm: t_w,
        inter_toe_gaps_mm: gaps, max_inter_toe_gap_mm: gaps.iter().copied().fold(0.0f32, f32::max),
        monotonic_length_cascade: mono_len, monotonic_width_cascade: mono_w, toe_pulp_y_mm: t_pulp,
        max_toe_pulp_y_mm: t_pulp.iter().copied().fold(0.0f32, f32::max), nail_width_ratios: nail_r,
        max_nail_width_ratio: nail_r.iter().copied().fold(0.0f32, f32::max), dorsal_ball_to_web_slope_deg: slope_deg,
        hotspots, passed: failures.is_empty(), failures,
    }
}

fn collect_foot_subset(asset: &AssetIR, posed_pos: &[[f32; 3]], loc_pos: &[[f32; 3]], tris: &[[u32; 3]], tri_cls: &[(SemanticClass, usize)], tri_loop: &[Option<String>], side: &str) -> (Vec<usize>, Vec<usize>) {
    let (has_skin, has_lp) = (tri_cls.iter().any(|&(c, _)| c == SemanticClass::Skin), tri_loop.iter().any(|l| matches!(l.as_deref(), Some("limb.foot" | "foot.toes"))));
    let (foot_bone, skin) = (asset.skeleton.as_ref().and_then(|s| s.find(&format!("foot_{side}"))).map(|i| i as u16), asset.geometry.skin.as_ref());
    let mut cand_tris = Vec::new();
    for (ti, &t) in tris.iter().enumerate() {
        if if has_skin { tri_cls[ti].0 != SemanticClass::Skin } else { tri_cls[ti].0.is_alpha_hair() } { continue; }
        let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
        if idx.iter().any(|&v| v >= loc_pos.len() || !loc_pos[v].iter().all(|c| c.is_finite())) { continue; }
        let lp = tri_loop[ti].as_deref();
        let in_foot = if let (Some(fb), Some(sk)) = (foot_bone, skin) { idx.iter().any(|&v| bone_w(sk, v, fb) >= 0.45) }
            else if has_lp { matches!(lp, Some("limb.foot" | "foot.toes")) } else { true };
        if in_foot { cand_tris.push(ti); }
    }
    if foot_bone.is_none() && (!asset.sockets.is_empty() || asset.skeleton.is_some()) && !cand_tris.is_empty() {
        let bf = AnatomicalFrame::from_whole_body(asset, posed_pos);
        let has_l = cand_tris.iter().any(|&ti| bf.to_local(posed_pos[tris[ti][0] as usize])[0] > 0.015);
        let has_r = cand_tris.iter().any(|&ti| bf.to_local(posed_pos[tris[ti][0] as usize])[0] < -0.015);
        if has_l && has_r {
            let is_r = side == "r";
            cand_tris.retain(|&ti| {
                let lx = bf.to_local(posed_pos[tris[ti][0] as usize])[0];
                if is_r { lx <= 0.005 } else { lx >= -0.005 }
            });
        }
    }
    let (mut fverts, mut toe_tris) = (BTreeSet::new(), Vec::new());
    for &ti in &cand_tris {
        for &v in &tris[ti] { fverts.insert(v as usize); }
        if tri_loop[ti].as_deref() == Some("foot.toes") { toe_tris.push(ti); }
    }
    (fverts.into_iter().collect(), toe_tris)
}

fn measure_arch_and_lateral(pos: &[[f32; 3]], fverts: &[usize], z_heel: f32, fl_m: f32, lat_sign: f32, y_ground: f32) -> (f32, f32, [f32; 3]) {
    let (mut arch_peak, mut lat_mins, mut arch_pos) = (0.0f32, Vec::new(), [0.0, y_ground, z_heel + 0.46 * fl_m]);
    for s in 0..5usize {
        let (z0, z1) = (z_heel + (0.34 + 0.052 * s as f32) * fl_m, z_heel + (0.398 + 0.052 * s as f32) * fl_m);
        let band: Vec<[f32; 3]> = fverts.iter().map(|&v| pos[v]).filter(|p| p[2] >= z0 && p[2] <= z1).collect();
        if band.len() < 4 { continue; }
        let (xl_min, xl_max) = band.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| { let x = p[0] * lat_sign; (a.min(x), b.max(x)) });
        let (span, mut m_min, mut m_fb, mut l_min, mut m_pt, mut fb_pt) = ((xl_max - xl_min).max(1e-4), f32::INFINITY, f32::INFINITY, f32::INFINITY, arch_pos, arch_pos);
        for &p in &band {
            let u = (p[0] * lat_sign - xl_min) / span;
            if u <= 0.10 && p[1] < m_min { m_min = p[1]; m_pt = p; }
            if u <= 0.16 && p[1] < m_fb { m_fb = p[1]; fb_pt = p; }
            if u >= 0.74 && p[1] < l_min { l_min = p[1]; }
        }
        let (mv, mp) = if m_min.is_finite() { (m_min, m_pt) } else { (m_fb, fb_pt) };
        if mv.is_finite() { let clr = (mv - y_ground) * 1000.0; if clr > arch_peak { arch_peak = clr; arch_pos = mp; } }
        if l_min.is_finite() { lat_mins.push((l_min - y_ground) * 1000.0); }
    }
    lat_mins.sort_by(f32::total_cmp);
    (arch_peak, if lat_mins.is_empty() { 0.0 } else { lat_mins[lat_mins.len() / 2] }, arch_pos)
}

#[allow(clippy::too_many_arguments)]
fn extract_five_toes(pos: &[[f32; 3]], tris: &[[u32; 3]], fverts: &[usize], toe_tri_ids: &[usize], z_heel: f32, fl_m: f32, lat_sign: f32, y_ground: f32, s_foot: f32) -> Vec<ToeCluster> {
    let mut cand: Vec<[u32; 3]> = toe_tri_ids.iter().map(|&ti| tris[ti]).collect();
    if cand.is_empty() {
        let (fset, z_cut) = (fverts.iter().map(|&v| v as u32).collect::<BTreeSet<_>>(), z_heel + 0.73 * fl_m);
        for &t in tris { if t.iter().all(|v| fset.contains(v) && pos[*v as usize][2] >= z_cut) { cand.push(t); } }
    }
    if cand.is_empty() { return Vec::new(); }
    let (v2w, _) = weld_subset_eps(pos, &cand.iter().flat_map(|t| t.iter().copied()).collect(), DEFAULT_WELD_EPS_M * f64::from(s_foot.min(1.0)));
    let (mut adj, mut orig) = (BTreeMap::<usize, Vec<usize>>::new(), BTreeMap::<usize, Vec<usize>>::new());
    for (&vi, opt_w) in &v2w { if let Some(w) = *opt_w { orig.entry(w).or_default().push(vi as usize); } }
    for &t in &cand {
        let (Some(&Some(a)), Some(&Some(b)), Some(&Some(c))) = (v2w.get(&t[0]), v2w.get(&t[1]), v2w.get(&t[2])) else { continue };
        for (u, v) in [(a, b), (b, c), (c, a)] { if u != v { adj.entry(u).or_default().push(v); adj.entry(v).or_default().push(u); } }
    }
    let (mut seen, mut comps) = (BTreeSet::new(), Vec::new());
    for &st in orig.keys() {
        if !seen.insert(st) { continue; }
        let (mut q, mut vs) = (VecDeque::from([st]), Vec::new());
        while let Some(u) = q.pop_front() {
            if let Some(os) = orig.get(&u) { vs.extend_from_slice(os); }
            if let Some(nbs) = adj.get(&u) { for &v in nbs { if seen.insert(v) { q.push_back(v); } } }
        }
        if vs.len() >= 6 { comps.push(vs); }
    }
    comps.sort_by_key(|c| std::cmp::Reverse(c.len())); comps.truncate(5);
    let mut toes: Vec<ToeCluster> = comps.into_iter().map(|vs| summarize_toe(pos, vs, lat_sign, y_ground)).collect();
    toes.sort_by(|a, b| a.x_lat_mid.total_cmp(&b.x_lat_mid));
    toes
}

fn summarize_toe(pos: &[[f32; 3]], verts: Vec<usize>, lat_sign: f32, y_ground: f32) -> ToeCluster {
    let (mut z_lo, mut z_hi, mut sum) = (f32::INFINITY, f32::NEG_INFINITY, [0.0f64; 3]);
    for &v in &verts { let p = pos[v]; z_lo = z_lo.min(p[2]); z_hi = z_hi.max(p[2]); for k in 0..3 { sum[k] += f64::from(p[k]); } }
    let span = (z_hi - z_lo).max(1e-5);
    let (mut w_lo, mut w_hi, mut tw_lo, mut tw_hi, mut pulp_y) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
    for &v in &verts {
        let (p, t, xl) = (pos[v], (pos[v][2] - z_lo) / span, pos[v][0] * lat_sign);
        if (0.15..=0.75).contains(&t) { w_lo = w_lo.min(xl); w_hi = w_hi.max(xl); }
        if t >= 0.55 { tw_lo = tw_lo.min(xl); tw_hi = tw_hi.max(xl); }
        if t >= 0.65 { pulp_y = pulp_y.min(p[1]); }
    }
    let inv = 1.0 / verts.len() as f64;
    let ctr = [(sum[0] * inv) as f32, (sum[1] * inv) as f32, (sum[2] * inv) as f32];
    let width_mm = if w_lo.is_finite() { (w_hi - w_lo).max(0.0) * 1000.0 } else { 0.0 };
    ToeCluster {
        verts, x_lat_mid: ctr[0] * lat_sign, z_web: z_lo, z_tip: z_hi, free_len_mm: span * 1000.0, width_mm,
        tip_width_mm: if tw_lo.is_finite() { (tw_hi - tw_lo).max(0.0) * 1000.0 } else { width_mm },
        pulp_y_mm: if pulp_y.is_finite() { (pulp_y - y_ground) * 1000.0 } else { 0.0 }, centroid: ctr,
    }
}

fn measure_toe_pair_gap(pos: &[[f32; 3]], a: &ToeCluster, b: &ToeCluster, lat_sign: f32, s_foot: f32) -> (f32, [f32; 3]) {
    let pad = 0.15 * a.free_len_mm.min(b.free_len_mm) * 0.001;
    let (z0, z1) = (a.z_web.max(b.z_web) + pad, a.z_tip.min(b.z_tip) - pad);
    let (z_lo, z_hi) = (z0.min(z1), z0.max(z1));
    let pa: Vec<[f32; 3]> = a.verts.iter().map(|&v| pos[v]).filter(|p| p[2] >= z_lo && p[2] <= z_hi).collect();
    let pb: Vec<[f32; 3]> = b.verts.iter().map(|&v| pos[v]).filter(|p| p[2] >= z_lo && p[2] <= z_hi).collect();
    let mid = math3::scale(math3::add(a.centroid, b.centroid), 0.5);
    if pa.is_empty() || pb.is_empty() { return (0.0, mid); }
    let (mut best_gap, mut best_mid) = (f32::INFINITY, mid);
    for s in 0..4usize {
        let zc = z_lo + (z_hi - z_lo) * ((s as f32 + 0.5) / 4.0);
        let hz = ((z_hi - z_lo) * 0.28).max(0.005 * s_foot);
        let a_max = pa.iter().filter(|p| (p[2] - zc).abs() <= hz).map(|p| p[0] * lat_sign).fold(f32::NEG_INFINITY, f32::max);
        let b_min = pb.iter().filter(|p| (p[2] - zc).abs() <= hz).map(|p| p[0] * lat_sign).fold(f32::INFINITY, f32::min);
        if a_max.is_finite() && b_min.is_finite() {
            let g = (b_min - a_max).max(0.0) * 1000.0;
            if g < best_gap { best_gap = g; best_mid = [0.5 * (a_max + b_min) * lat_sign, 0.5 * (a.centroid[1] + b.centroid[1]), zc]; }
        }
    }
    (if best_gap.is_finite() { best_gap } else { 0.0 }, best_mid)
}

#[allow(clippy::too_many_arguments)]
fn measure_toenail_ratios(asset: &AssetIR, pos: &[[f32; 3]], tris: &[[u32; 3]], tri_loop: &[Option<String>], toes: &[ToeCluster], z_heel: f32, z_tip: f32, y_ground: f32, lat_sign: f32, s_foot: f32) -> [f32; 5] {
    let mut nvs = BTreeSet::new();
    for sm in &asset.geometry.submeshes {
        let (sn, mn) = (sm.name.to_ascii_lowercase(), asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()).to_ascii_lowercase());
        if sn.contains("nail") || mn.contains("nail") {
            let s = sm.first_index as usize; let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
            for &vi in &asset.geometry.indices[s..e] { nvs.insert(vi as usize); }
        }
    }
    for (ti, &t) in tris.iter().enumerate() { if tri_loop[ti].as_deref() == Some("foot.nails") { for &vi in &t { nvs.insert(vi as usize); } } }
    let mut rng = [(f32::INFINITY, f32::NEG_INFINITY); 5];
    for vi in nvs {
        let Some(&p) = pos.get(vi).filter(|p| p.iter().all(|c| c.is_finite())) else { continue };
        if p[1] > y_ground + 0.08 * s_foot || p[2] < z_heel || p[2] > z_tip + 0.015 * s_foot { continue; }
        let xl = p[0] * lat_sign;
        if let Some((k, _)) = toes.iter().enumerate().min_by(|(_, a), (_, b)| (a.x_lat_mid - xl).abs().total_cmp(&(b.x_lat_mid - xl).abs())) {
            if (toes[k].x_lat_mid - xl).abs() <= toes[k].width_mm * 0.001 * 0.85 { rng[k].0 = rng[k].0.min(xl); rng[k].1 = rng[k].1.max(xl); }
        }
    }
    std::array::from_fn(|k| if rng[k].0.is_finite() && toes[k].tip_width_mm > 0.2 * s_foot { ((rng[k].1 - rng[k].0) * 1000.0) / toes[k].tip_width_mm } else { 0.0 })
}

#[allow(clippy::too_many_arguments)]
fn measure_dorsal_ball_to_web_slope(pos: &[[f32; 3]], nrms: &[[f32; 3]], fverts: &[usize], z_heel: f32, fl_m: f32, z_web_ref: f32, xl_lo: f32, xl_hi: f32, lat_sign: f32, y_ground: f32, s_foot: f32) -> (f32, [f32; 3]) {
    let step_z = (0.008 * s_foot).max(1e-4);
    let (span_x, z0, z1) = ((xl_hi - xl_lo).max(1e-4), z_heel + 0.60 * fl_m, (z_web_ref + 0.006 * s_foot).min(z_heel + 0.90 * fl_m));
    let mut bins: BTreeMap<i32, (f32, [f32; 3])> = BTreeMap::new();
    for &vi in fverts {
        let p = pos[vi];
        if p[2] < z0 || p[2] > z1 || p[1] <= y_ground + 0.0045 * s_foot || nrms.get(vi).is_some_and(|n| n[1] <= 0.10) || !(0.10..=0.55).contains(&((p[0] * lat_sign - xl_lo) / span_x)) { continue; }
        let b = dmath::floor((p[2] - z0) / step_z) as i32;
        bins.entry(b).and_modify(|e| if p[1] > e.0 { *e = (p[1], p); }).or_insert((p[1], p));
    }
    let pts: Vec<(f32, f32, [f32; 3])> = bins.iter().map(|(&b, &(y, p))| (z0 + (b as f32 + 0.5) * step_z, y, p)).collect();
    let (mut max_deg, mut best) = (0.0f32, [0.5 * (xl_lo + xl_hi) * lat_sign, 0.03 * s_foot, z_web_ref]);
    for w in pts.windows(2) {
        let deg = dmath::atan2((w[0].1 - w[1].1).max(0.0), (w[1].0 - w[0].0).max(1e-5)) * (180.0 / PI);
        if deg > max_deg { max_deg = deg; best = w[1].2; }
    }
    (max_deg, best)
}

fn bone_w(skin: &SkinWeightsIR, v: usize, bone: u16) -> f32 {
    match skin {
        SkinWeightsIR::Four { joints, weights } if v < joints.len() => (0..4).filter(|&k| joints[v][k] == bone).map(|k| weights[v][k]).sum(),
        SkinWeightsIR::Eight { joints, weights } if v < joints.len() => (0..8).filter(|&k| joints[v][k] == bone).map(|k| weights[v][k]).sum(),
        _ => 0.0,
    }
}
fn fail_report(side: &str, reason: &str) -> FootProportionsReport { FootProportionsReport { space: MeasureSpace::Posed, side: side.into(), passed: false, failures: vec![reason.into()], ..Default::default() } }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
#[path = "foot_proportions_tests.rs"]
mod tests;

#[cfg(test)]
mod se3_scale_tests {
    use super::*;
    use specula_asset_ir::{GeometryIR, HandleKind, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SubmeshIR};
    use specula_core::math::{Quat, Vec3};

    fn build_se3_foot() -> AssetIR {
        let (mut g, fl, fb, x0, mut prov) = (GeometryIR::default(), 0.270f32, 0.100f32, 0.050f32, Vec::new());
        let zs = [0.000f32, 0.030, 0.065, 0.095, 0.118, 0.140, 0.165, 0.186, 0.204, 0.220];
        for &z in &zs {
            let uz = z / fl;
            let bell = if (0.30..=0.64).contains(&uz) { let s = dmath::sin(((uz - 0.30) / 0.34) * PI); s * s } else { 0.0 };
            let dh = if z <= 0.165 { 0.036 + 0.012 * (1.0 - z / 0.165) } else { let t = ((z - 0.165) / 0.055).clamp(0.0, 1.0); 0.036 * (1.0 - t) + 0.022 * t };
            for c in 0..10usize { let u = c as f32 / 9.0; let yb = if u <= 0.45 { 0.018 * bell * (1.0 - u / 0.45) } else if u >= 0.72 { 0.0005 * bell } else { 0.0 }; g.positions.push([x0 + u * fb, yb, z]); }
            for c in 0..10usize { let u = (9 - c) as f32 / 9.0; g.positions.push([x0 + u * fb, dh, z]); }
        }
        for r in 0..(zs.len() - 1) as u32 { for k in 0..20u32 { let kn = (k + 1) % 20; let (a, b, c, d) = (r * 20 + k, r * 20 + kn, (r + 1) * 20 + k, (r + 1) * 20 + kn); g.indices.extend_from_slice(&[a, b, d, a, d, c]); } }
        let t_foot = (g.indices.len() / 3) as u32;
        prov.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::limb.foot".into()), triangle_ranges: vec![(0, t_foot)], vertex_ranges: vec![], triangle_count: t_foot as usize, vertex_count: 0 });
        let (shares, z_tips, ratios, mut xc, mut nails) = ([0.28f32, 0.21, 0.19, 0.17, 0.15], [fl, fl * 0.985, fl * 0.950, fl * 0.895, fl * 0.825], [0.184f32, 0.137, 0.113, 0.095, 0.082], x0, Vec::new());
        for k in 0..5usize {
            let sw = fb * shares[k]; let hw = ((sw - 0.001) * 0.5).max(0.003); let cx = xc + sw * 0.5; xc += sw;
            let (len, zt, hm, base) = (ratios[k] * fl, z_tips[k], 0.018 - 0.0015 * k as f32, g.positions.len() as u32);
            for s in 0..=4usize {
                let f = s as f32 / 4.0; let z = (zt - len) + len * f; let sc = if s == 4 { 0.82 } else { 1.0 };
                let yo = if f >= 0.60 { 0.0003 } else { 0.001 }; let cy = yo + hm * 0.5 * sc;
                for j in 0..8usize { let (st, ct) = dmath::sin_cos((j as f32 / 8.0) * core::f32::consts::TAU); g.positions.push([cx + hw * sc * ct, (cy + hm * 0.5 * sc * st).max(yo), z]); }
            }
            for s in 0..4u32 { for j in 0..8u32 { let jn = (j + 1) % 8; let (a, b, c, d) = (base + s * 8 + j, base + s * 8 + jn, base + (s + 1) * 8 + j, base + (s + 1) * 8 + jn); g.indices.extend_from_slice(&[a, b, d, a, d, c]); } }
            let (nw, yn) = (hw * 1.44, 0.0003 + hm * 0.92);
            nails.push([[cx - nw * 0.5, yn, zt - len * 0.35], [cx + nw * 0.5, yn, zt - len * 0.35], [cx + nw * 0.5, yn, zt - 0.001], [cx - nw * 0.5, yn, zt - 0.001]]);
        }
        let t_toe = (g.indices.len() / 3) as u32;
        prov.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::foot.toes".into()), triangle_ranges: vec![(t_foot, t_toe)], vertex_ranges: vec![], triangle_count: (t_toe - t_foot) as usize, vertex_count: 0 });
        g.submeshes.push(SubmeshIR { name: "body:foot".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
        let ni0 = g.indices.len() as u32;
        for q in nails { let nb = g.positions.len() as u32; g.positions.extend_from_slice(&q); g.indices.extend_from_slice(&[nb, nb + 1, nb + 2, nb, nb + 2, nb + 3]); }
        let t_nail = (g.indices.len() / 3) as u32;
        prov.push(ProvenanceEntry { handle: HandleKind::DrivenBy("loop::foot.nails".into()), triangle_ranges: vec![(t_toe, t_nail)], vertex_ranges: vec![], triangle_count: (t_nail - t_toe) as usize, vertex_count: 0 });
        g.submeshes.push(SubmeshIR { name: "__specula_nails".into(), material_index: 1, first_index: ni0, index_count: g.indices.len() as u32 - ni0, zone_bit: None });
        let mut a = AssetIR::new("se3_foot");
        a.geometry = g;
        a.materials = vec![MaterialSlotIR { name: "skin".into(), ..Default::default() }, MaterialSlotIR { name: "__specula_nails".into(), ..Default::default() }];
        a.provenance = Some(ProvenanceTableIR { entries: prov });
        a
    }

    fn xform_foot(ir: &AssetIR, yaw_deg: f32, pitch_deg: f32, tr: [f32; 3], scl: f32) -> AssetIR {
        let q = Quat::from_euler_xyz_deg(pitch_deg, yaw_deg, 14.0);
        let mut out = ir.clone();
        for p in &mut out.geometry.positions {
            let v = q.rotate(Vec3::new(p[0] * scl, p[1] * scl, p[2] * scl));
            *p = [v.x + tr[0], v.y + tr[1], v.z + tr[2]];
        }
        out
    }

    #[test]
    fn foot_proportions_is_se3_and_scale_invariant_below_1e4() {
        let base_ir = build_se3_foot();
        let cfg = FootProportionsConfig::default();
        let r0 = audit_foot_proportions(&base_ir, &base_ir.geometry.positions, &cfg);
        assert!(r0.passed, "baseline foot must pass: {:?}", r0.failures);

        for (lbl, yaw, pitch, tr, scl) in [
            ("se3_37y_22p_10m", 37.0f32, 22.0f32, [-10.0f32, 4.0, 7.0], 1.0f32),
            ("scale_0.25x", 37.0, 22.0, [-2.5, 1.0, 1.75], 0.25),
            ("scale_2.5x", -41.0, 19.0, [6.0, -5.0, 8.0], 2.5),
        ] {
            let xir = xform_foot(&base_ir, yaw, pitch, tr, scl);
            let rx = audit_foot_proportions(&xir, &xir.geometry.positions, &cfg);
            assert!(rx.passed, "{lbl} must pass without threshold scaling: {:?}", rx.failures);
            for (k, a, b) in [
                ("foot_len", r0.foot_length_mm, rx.foot_length_mm / scl),
                ("foot_br", r0.foot_breadth_mm, rx.foot_breadth_mm / scl),
                ("arch", r0.medial_arch_clearance_mm, rx.medial_arch_clearance_mm / scl),
                ("hallux_r", r0.toe_free_ratios[0], rx.toe_free_ratios[0]),
                ("toe5_r", r0.toe_free_ratios[4], rx.toe_free_ratios[4]),
                ("slope", r0.dorsal_ball_to_web_slope_deg, rx.dorsal_ball_to_web_slope_deg),
            ] {
                let rel = (a - b).abs() / a.abs().max(1.0);
                assert!(rel < 1e-4, "{lbl}/{k}: base={a:.6} got={b:.6} rel={rel:.7} >= 1e-4");
            }
        }
    }
}
