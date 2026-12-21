//! Superhuman Hand Topology, Flexion Hinge & Multi-Prop Contact Audit (`hand_audit`).
//!
//! Slices perpendicular cross-sections at mid-proximal shaft, PIP/IP joint, and mid-middle shaft
//! to distinguish 4-sided box tubes (raw or subdivided) from >=8-sided sculpted digits, measure
//! palmar flatness, flexion volume preservation (`volar_pinch_ratio`), dorsal knuckle break
//! crispness, thumb-index web saddle quality, and signed-distance contact against a
//! [`CylinderHandle`]. Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use specula_asset_ir::{AssetIR, SkeletonIR, SkinWeightsIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::passes::semantic_optical::{classify_semantic_submesh, SemanticClass};

/// Held cylindrical grip prop (e.g. spear shaft, sword hilt, tool handle) in model space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CylinderHandle { pub axis_origin: [f32; 3], pub axis_dir: [f32; 3], pub radius_m: f32, pub half_len_m: f32 }

/// Per-digit topology, flexion volume, knuckle sharpness, and prop-contact metrics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DigitFlexionMetrics {
    pub digit: String, pub cross_section_ring_verts: usize, pub palmar_flatness_ratio: f32,
    pub volar_pinch_ratio: f32, pub dorsal_knuckle_break_deg: f32,
    pub prop_contact_pct: f32, pub prop_max_penetration_mm: f32, pub prop_min_gap_mm: f32,
}

impl DigitFlexionMetrics {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("digit", Json::from(self.digit.as_str())), ("cross_section_ring_verts", Json::from(self.cross_section_ring_verts)),
            ("palmar_flatness_ratio", Json::from(r3(self.palmar_flatness_ratio))), ("volar_pinch_ratio", Json::from(r3(self.volar_pinch_ratio))),
            ("dorsal_knuckle_break_deg", Json::from(r2(self.dorsal_knuckle_break_deg))), ("prop_contact_pct", Json::from(r2(self.prop_contact_pct))),
            ("prop_max_penetration_mm", Json::from(r2(self.prop_max_penetration_mm))), ("prop_min_gap_mm", Json::from(r2(self.prop_min_gap_mm))),
        ])
    }
}

/// Complete hand topology, flexion hinge, thumb-web, and prop-grip report for one hand side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandAuditReport {
    pub side: String, pub min_digit_ring_verts: usize, pub thumb_web_min_edge_ratio: f32,
    pub mean_volar_pinch_ratio: f32, pub mean_dorsal_knuckle_break_deg: f32,
    pub overall_prop_contact_pct: f32, pub max_prop_penetration_mm: f32,
    pub digits: Vec<DigitFlexionMetrics>, pub passed_anatomical_hand_gate: bool,
}

impl HandAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("side", Json::from(self.side.as_str())), ("min_digit_ring_verts", Json::from(self.min_digit_ring_verts)),
            ("thumb_web_min_edge_ratio", Json::from(r3(self.thumb_web_min_edge_ratio))), ("mean_volar_pinch_ratio", Json::from(r3(self.mean_volar_pinch_ratio))),
            ("mean_dorsal_knuckle_break_deg", Json::from(r2(self.mean_dorsal_knuckle_break_deg))), ("overall_prop_contact_pct", Json::from(r2(self.overall_prop_contact_pct))),
            ("max_prop_penetration_mm", Json::from(r2(self.max_prop_penetration_mm))), ("digits", Json::arr(self.digits.iter().map(DigitFlexionMetrics::to_json))),
            ("passed_anatomical_hand_gate", Json::from(self.passed_anatomical_hand_gate)),
        ])
    }
}

struct SliceInfo { ring_verts: usize, thick_m: f32, palmar_flat: f32, dorsal_pt: [f32; 3] }

/// Audits digit cross-sections, flexion volume preservation, dorsal knuckle break sharpness,
/// thumb-index web quality, and optional cylindrical handle contact on `side` (`"l"` or `"r"`).
pub fn audit_hand_grip(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    side: &str,
    handle: Option<CylinderHandle>,
) -> HandAuditReport {
    let s = if side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right") { "r" } else { "l" };
    let (nv, tris) = (rest_pos.len().min(posed_pos.len()), asset.geometry.indices.as_chunks::<3>().0);
    let Some(skel) = asset.skeleton.as_ref().filter(|_| nv > 0 && !tris.is_empty()) else {
        return HandAuditReport { side: s.into(), thumb_web_min_edge_ratio: 1.0, ..HandAuditReport::default() };
    };
    let (skin_tris, worlds) = (build_skin_tri_mask(asset, tris.len()), skel.world_transforms());
    let find_j = |names: &[String]| names.iter().find_map(|n| skel.find(n).map(|i| (i as u16, worlds[i].t)));
    let palm_volar = derive_palm_volar(
        find_j(&[format!("hand_{s}"), format!("wrist_{s}")]).map(|x| x.1),
        find_j(&[format!("index_1_{s}"), format!("finger_index_1_{s}")]).map(|x| x.1),
        find_j(&[format!("middle_1_{s}"), format!("finger_middle_1_{s}")]).map(|x| x.1),
        find_j(&[format!("pinky_1_{s}"), format!("little_1_{s}"), format!("finger_pinky_1_{s}")]).map(|x| x.1),
        s,
    );
    let defs = [("thumb", ["thumb", "thumb"]), ("index", ["index", "finger_index"]),
                ("middle", ["middle", "finger_middle"]), ("ring", ["ring", "finger_ring"]), ("pinky", ["pinky", "little"])];
    let (skin, mut digits, mut tot_v, mut tot_c) = (asset.geometry.skin.as_ref(), Vec::new(), 0usize, 0usize);

    for (label, pf) in defs {
        let find_seg = |k: u8| find_j(&[format!("{}_{k}_{s}", pf[0]), format!("{}_{k}_{s}", pf[1])]);
        let (Some((id1, p1_r)), Some((id2, p2_r)), Some((id3, p3_r))) = (find_seg(1), find_seg(2), find_seg(3)) else { continue };
        let tip3_r = skel.joints[id3 as usize].tail_hint.filter(|&t| math3::length(math3::sub(t, p3_r)) > 1e-3);
        let (b_prox, b_mid, r1, r2, r3, c_bones, finger_tip_r) = if label == "thumb" {
            if let Some(tip_r) = tip3_r { (id2, id3, p2_r, p3_r, tip_r, [id2, id3, id3], None) }
            else { (id1, id2, p1_r, p2_r, p3_r, [id1, id2, id3], None) }
        } else { (id1, id2, p1_r, p2_r, p3_r, [id1, id2, id3], tip3_r) };
        let (p1, p2, p3) = estimate_posed_chain(rest_pos, posed_pos, skin, &c_bones, r1, r2, r3);
        let (prox_ax, med_ax) = (math3::normalize(math3::sub(p2, p1)), math3::normalize(math3::sub(p3, p2)));
        if math3::length(prox_ax) < 0.5 || math3::length(med_ax) < 0.5 { continue; }
        let bis_raw = math3::add(prox_ax, med_ax);
        let bis_ax = if math3::length(bis_raw) > 0.05 { math3::normalize(bis_raw) } else { prox_ax };
        let vb = derive_digit_volar(prox_ax, med_ax, p2, palm_volar, handle);
        let (vp, vpip, vm) = (perp_unit(vb, prox_ax), perp_unit(vb, bis_ax), perp_unit(vb, med_ax));
        let p4 = finger_tip_r.map(|tr| estimate_posed_tip(rest_pos, posed_pos, skin, id3, p3_r, tr, p3));
        let vd_dist = p4.map(|tip| { let dax = math3::normalize(math3::sub(tip, p3)); perp_unit(derive_digit_volar(med_ax, dax, p3, Some(vm), handle), dax) });
        let sp = slice_digit_ring(posed_pos, tris, &skin_tris, skin, &[b_prox], mid(p1, p2), prox_ax, vp);
        let sj = slice_digit_ring(posed_pos, tris, &skin_tris, skin, &[b_prox, b_mid], p2, bis_ax, vpip);
        let sm = slice_digit_ring(posed_pos, tris, &skin_tris, skin, &[b_mid], mid(p2, p3), med_ax, vm);
        let ring_v = match (&sp, &sm) { (Some(a), Some(b)) => a.ring_verts.min(b.ring_verts), _ => sp.as_ref().or(sm.as_ref()).or(sj.as_ref()).map_or(0, |x| x.ring_verts) };
        let p_flat = pair_mean(sp.as_ref().map(|x| x.palmar_flat), sm.as_ref().map(|x| x.palmar_flat)).unwrap_or_else(|| sj.as_ref().map_or(0.0, |x| x.palmar_flat));
        let sh_t = pair_mean(sp.as_ref().map(|x| x.thick_m), sm.as_ref().map(|x| x.thick_m)).unwrap_or(0.0);
        let pinch = sj.as_ref().filter(|_| sh_t > 1e-4).map_or(1.0, |x| x.thick_m / sh_t);
        let brk = match (&sp, &sj, &sm) {
            (Some(a), Some(b), Some(c)) => {
                let (v1, v2) = (math3::normalize(math3::sub(b.dorsal_pt, a.dorsal_pt)), math3::normalize(math3::sub(c.dorsal_pt, b.dorsal_pt)));
                if math3::length(v1) > 0.5 && math3::length(v2) > 0.5 { dmath::acos(math3::dot(v1, v2).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI) } else { 0.0 }
            }
            _ => 0.0,
        };
        let (c_pct, m_pen, m_gap, hits, tot) = handle.map_or((0.0, 0.0, 0.0, 0, 0), |cyl| measure_prop_contact(posed_pos, skin, &c_bones, p1, p2, p3, p4, vp, vm, vd_dist, cyl));
        tot_c += hits; tot_v += tot;
        digits.push(DigitFlexionMetrics { digit: label.into(), cross_section_ring_verts: ring_v, palmar_flatness_ratio: p_flat, volar_pinch_ratio: pinch, dorsal_knuckle_break_deg: brk, prop_contact_pct: c_pct, prop_max_penetration_mm: m_pen, prop_min_gap_mm: m_gap });
    }

    let (web_ratio, min_ring, dn) = (measure_thumb_web(skel, &worlds, rest_pos, posed_pos, tris, &skin_tris, s), digits.iter().map(|d| d.cross_section_ring_verts).min().unwrap_or(0), digits.len().max(1) as f32);
    let mean_pinch = if digits.is_empty() { 0.0 } else { digits.iter().map(|d| d.volar_pinch_ratio).sum::<f32>() / dn };
    let mean_brk = if digits.is_empty() { 0.0 } else { digits.iter().map(|d| d.dorsal_knuckle_break_deg).sum::<f32>() / dn };
    let overall_pct = if tot_v > 0 { (tot_c as f32 / tot_v as f32) * 100.0 } else { 0.0 };
    let max_pen = digits.iter().map(|d| d.prop_max_penetration_mm).fold(0.0f32, f32::max);
    let thumb_gap_ok = digits.iter().find(|d| d.digit == "thumb").is_none_or(|t| t.prop_min_gap_mm <= 2.5);
    let prop_ok = handle.is_none() || (max_pen <= 1.5 && overall_pct >= 20.0 && thumb_gap_ok);

    HandAuditReport {
        side: s.into(), min_digit_ring_verts: min_ring, thumb_web_min_edge_ratio: web_ratio,
        mean_volar_pinch_ratio: mean_pinch, mean_dorsal_knuckle_break_deg: mean_brk,
        overall_prop_contact_pct: overall_pct, max_prop_penetration_mm: max_pen,
        passed_anatomical_hand_gate: !digits.is_empty() && min_ring >= 8 && mean_pinch >= 0.72 && web_ratio >= 0.40 && prop_ok,
        digits,
    }
}

fn build_skin_tri_mask(asset: &AssetIR, tri_n: usize) -> Vec<bool> {
    if asset.geometry.submeshes.is_empty() { return vec![true; tri_n]; }
    let (mut cls_t, mut has_skin, idx) = (vec![SemanticClass::Other; tri_n], false, &asset.geometry.indices);
    for sm in &asset.geometry.submeshes {
        let cls = classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        if cls == SemanticClass::Skin { has_skin = true; }
        let (t0, t1) = ((sm.first_index as usize) / 3, ((sm.first_index as usize + sm.index_count as usize).min(idx.len())) / 3);
        for slot in &mut cls_t[t0.min(tri_n)..t1.min(tri_n)] { *slot = cls; }
    }
    cls_t.into_iter().map(|c| c == SemanticClass::Skin || (!has_skin && c == SemanticClass::Other)).collect()
}

fn derive_palm_volar(w: Option<[f32; 3]>, i1: Option<[f32; 3]>, m1: Option<[f32; 3]>, p1: Option<[f32; 3]>, side: &str) -> Option<[f32; 3]> {
    let (w, i1, p1) = (w?, i1?, p1?);
    let (ax, ac) = (math3::normalize(math3::sub(m1.unwrap_or_else(|| mid(i1, p1)), w)), math3::normalize(math3::sub(i1, p1)));
    let n = math3::normalize(if side == "l" { math3::cross(ax, ac) } else { math3::cross(ac, ax) });
    (math3::length(n) > 0.5).then_some(n)
}

fn derive_digit_volar(prox: [f32; 3], med: [f32; 3], p2: [f32; 3], palm: Option<[f32; 3]>, h: Option<CylinderHandle>) -> [f32; 3] {
    let bend = math3::sub(med, math3::scale(prox, math3::dot(med, prox)));
    if math3::length(bend) > 0.12 { return math3::normalize(bend); }
    if let Some(pv) = palm { return pv; }
    if let Some(cyl) = h {
        let d = math3::normalize(cyl.axis_dir);
        let tw = math3::normalize(math3::sub(math3::add(cyl.axis_origin, math3::scale(d, math3::dot(math3::sub(p2, cyl.axis_origin), d))), p2));
        if math3::length(tw) > 0.5 { return tw; }
    }
    [0.0, -1.0, 0.0]
}

/// Estimates posed joint positions `(p1, p2, p3)` by extrapolating rigid shaft band centroids.
fn estimate_posed_chain(rest: &[[f32; 3]], posed: &[[f32; 3]], skin: Option<&SkinWeightsIR>, bones: &[u16; 3], p1_r: [f32; 3], p2_r: [f32; 3], p3_r: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let nv = rest.len().min(posed.len());
    let disp_near = |ctr: [f32; 3], sa: [f32; 3], sb: [f32; 3]| -> [f32; 3] {
        let (mut ws, mut acc) = (0.0f64, [0.0f64; 3]);
        for i in 0..nv {
            if skin.is_some() && bone_wsum(skin, i, bones) < 0.25 { continue; }
            let d2 = math3::dot(math3::sub(rest[i], ctr), math3::sub(rest[i], ctr));
            if d2 > 0.018 * 0.018 && dist_pt_seg(rest[i], sa, sb) > 0.016 { continue; }
            let (w, dp) = (1.0 / (d2 as f64 + 1e-5), math3::sub(posed[i], rest[i]));
            acc = [acc[0] + w * dp[0] as f64, acc[1] + w * dp[1] as f64, acc[2] + w * dp[2] as f64]; ws += w;
        }
        if ws > 0.0 { math3::add(ctr, [(acc[0] / ws) as f32, (acc[1] / ws) as f32, (acc[2] / ws) as f32]) } else { ctr }
    };
    let band = |a: [f32; 3], b: [f32; 3], t0: f32, t1: f32| -> Option<(f32, [f32; 3])> {
        let (ab, len) = (math3::sub(b, a), math3::length(math3::sub(b, a)));
        if len < 1e-4 { return None; }
        let (ax, mut sum, mut tsum, mut n) = (math3::scale(ab, 1.0 / len), [0.0f64; 3], 0.0f64, 0usize);
        for i in 0..nv {
            if skin.is_some() && bone_wsum(skin, i, bones) < 0.25 { continue; }
            let (d, t) = (math3::sub(rest[i], a), math3::dot(math3::sub(rest[i], a), ax) / len);
            if t < t0 || t > t1 || math3::length(math3::sub(d, math3::scale(ax, t * len))) > 0.020 { continue; }
            sum = [sum[0] + posed[i][0] as f64, sum[1] + posed[i][1] as f64, sum[2] + posed[i][2] as f64]; tsum += t as f64; n += 1;
        }
        (n >= 3).then_some(((tsum / n as f64) as f32, [(sum[0] / n as f64) as f32, (sum[1] / n as f64) as f32, (sum[2] / n as f64) as f32]))
    };
    let pr = band(p1_r, p2_r, 0.15, 0.48).zip(band(p1_r, p2_r, 0.52, 0.85)).filter(|((ta, _), (tb, _))| tb - ta > 0.05);
    let md = band(p2_r, p3_r, 0.15, 0.48).zip(band(p2_r, p3_r, 0.52, 0.85)).filter(|((ta, _), (tb, _))| tb - ta > 0.05);
    let p1 = pr.map_or_else(|| disp_near(p1_r, p1_r, p2_r), |((ta, a), (tb, b))| math3::sub(a, math3::scale(math3::sub(b, a), ta / (tb - ta))));
    let p3 = md.map_or_else(|| disp_near(p3_r, p2_r, p3_r), |((ta, a), (tb, b))| math3::add(b, math3::scale(math3::sub(b, a), (1.0 - tb) / (tb - ta))));
    let p2 = match (pr, md) {
        (Some(((ta, pa), (tb, pb))), Some(((tc, ma), (td, mb)))) => mid(math3::add(pb, math3::scale(math3::sub(pb, pa), (1.0 - tb) / (tb - ta))), math3::sub(ma, math3::scale(math3::sub(mb, ma), tc / (td - tc)))),
        _ => disp_near(p2_r, p1_r, p3_r),
    };
    (p1, p2, p3)
}

/// Estimates the posed distal fingertip endpoint from vertices weighted to the distal phalanx.
fn estimate_posed_tip(rest: &[[f32; 3]], posed: &[[f32; 3]], skin: Option<&SkinWeightsIR>, dist_bone: u16, p3_r: [f32; 3], tip_r: [f32; 3], p3: [f32; 3]) -> [f32; 3] {
    let (nv, ab, len) = (rest.len().min(posed.len()), math3::sub(tip_r, p3_r), math3::length(math3::sub(tip_r, p3_r)));
    if len < 1e-4 { return p3; }
    let (ax, mut sum, mut tsum, mut n) = (math3::scale(ab, 1.0 / len), [0.0f64; 3], 0.0f64, 0usize);
    for i in 0..nv {
        if skin.is_some() && bone_wsum(skin, i, &[dist_bone]) < 0.45 { continue; }
        let (d, t) = (math3::sub(rest[i], p3_r), math3::dot(math3::sub(rest[i], p3_r), ax) / len);
        if !(0.30..=0.95).contains(&t) || math3::length(math3::sub(d, math3::scale(ax, t * len))) > 0.016 { continue; }
        sum = [sum[0] + posed[i][0] as f64, sum[1] + posed[i][1] as f64, sum[2] + posed[i][2] as f64]; tsum += t as f64; n += 1;
    }
    if n >= 3 && tsum > 0.1 {
        let pm = [(sum[0] / n as f64) as f32, (sum[1] / n as f64) as f32, (sum[2] / n as f64) as f32];
        math3::add(p3, math3::scale(math3::sub(pm, p3), 1.0 / ((tsum / n as f64) as f32).max(0.25)))
    } else { math3::add(p3, ab) }
}

#[allow(clippy::too_many_arguments)]
fn slice_digit_ring(
    pos: &[[f32; 3]], tris: &[[u32; 3]], skin_tris: &[bool], skin: Option<&SkinWeightsIR>,
    bones: &[u16], origin: [f32; 3], axis: [f32; 3], volar: [f32; 3],
) -> Option<SliceInfo> {
    let (u_dir, mut raw_segs) = (math3::normalize(math3::cross(axis, volar)), Vec::new());
    for (ti, &t) in tris.iter().enumerate() {
        if !skin_tris[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        if skin.is_some() && bone_wsum(skin, a, bones).max(bone_wsum(skin, b, bones)).max(bone_wsum(skin, c, bones)) < 0.35 { continue; }
        let ps = [pos[a], pos[b], pos[c]];
        let ds = ps.map(|p| math3::dot(math3::sub(p, origin), axis));
        let (mut hits, mut nh) = ([[0.0f32; 3]; 2], 0usize);
        for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
            if (ds[i] < 0.0) != (ds[j] < 0.0) && (ds[j] - ds[i]).abs() > 1e-12 && nh < 2 {
                hits[nh] = math3::lerp(ps[i], ps[j], (-ds[i] / (ds[j] - ds[i])).clamp(0.0, 1.0));
                nh += 1;
            }
        }
        if nh != 2 || math3::length(math3::sub(hits[1], hits[0])) < 1e-6 { continue; }
        let (d0, d1) = (math3::sub(hits[0], origin), math3::sub(hits[1], origin));
        if math3::length(d0) > 0.016 || math3::length(d1) > 0.016 { continue; }
        let (q0, q1) = ([math3::dot(d0, u_dir), math3::dot(d0, volar)], [math3::dot(d1, u_dir), math3::dot(d1, volar)]);
        raw_segs.push((q0, hits[0], q1, hits[1]));
    }
    if raw_segs.len() < 3 { return None; }
    // Chain slice segments into connected contours and isolate the single digit ring enclosing
    // the bone axis `[0, 0]` so tightly curled fingertips/neighbor folds never mix into the loop.
    let (mut pts, segs, dorsal_pt) = select_primary_slice_loop(&raw_segs, origin)?;
    if pts.len() < 3 { return None; }

    let (mut ulo, mut uhi, mut vlo, mut vhi) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for &p in &pts { ulo = ulo.min(p[0]); uhi = uhi.max(p[0]); vlo = vlo.min(p[1]); vhi = vhi.max(p[1]); }
    let (du, dv, ctr) = ((uhi - ulo).max(1e-5), (vhi - vlo).max(1e-5), [0.5 * (ulo + uhi), 0.5 * (vlo + vhi)]);
    if pts.len() < 4 || !is_simple_loop(&pts) {
        pts.sort_by(|a, b| dmath::atan2(a[1] - ctr[1], a[0] - ctr[0]).total_cmp(&dmath::atan2(b[1] - ctr[1], b[0] - ctr[0])));
    }

    let (n, mut ring_verts, mut sharp_n, mut sharp_sum) = (pts.len(), 0usize, 0usize, 0.0f32);
    for i in 0..n {
        let (pr, cu, nx) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (e1, e2) = ([cu[0] - pr[0], cu[1] - pr[1]], [nx[0] - cu[0], nx[1] - cu[1]]);
        let (l1, l2) = ((e1[0] * e1[0] + e1[1] * e1[1]).sqrt(), (e2[0] * e2[0] + e2[1] * e2[1]).sqrt());
        if l1 <= 1e-6 || l2 <= 1e-6 { continue; }
        let turn = dmath::acos(((e1[0] * e2[0] + e1[1] * e2[1]) / (l1 * l2)).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
        if turn >= 4.0 { ring_verts += 1; if turn >= 50.0 { sharp_n += 1; sharp_sum += turn; } }
    }
    if ring_verts >= 5 && is_boxy_fourfold(&pts, ctr, 0.5 * du, 0.5 * dv, sharp_n, sharp_sum) { ring_verts = 4; }

    let (v_cut, mut plo, mut phi) = (vhi - 0.10 * dv, f32::INFINITY, f32::NEG_INFINITY);
    for &(a, b) in &segs {
        if a[1] >= v_cut { plo = plo.min(a[0]); phi = phi.max(a[0]); }
        if b[1] >= v_cut { plo = plo.min(b[0]); phi = phi.max(b[0]); }
        if (a[1] < v_cut) != (b[1] < v_cut) {
            let ux = a[0] + (b[0] - a[0]) * ((v_cut - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0);
            plo = plo.min(ux); phi = phi.max(ux);
        }
    }
    let palmar_flat = if plo.is_finite() && phi >= plo { ((phi - plo) / du).clamp(0.0, 1.0) } else { 0.0 };
    Some(SliceInfo { ring_verts, thick_m: dv, palmar_flat, dorsal_pt })
}

type RawSliceSeg = ([f32; 2], [f32; 3], [f32; 2], [f32; 3]);
type SliceSeg2d = ([f32; 2], [f32; 2]);
type SliceLoop = (Vec<[f32; 2]>, Vec<SliceSeg2d>, [f32; 3]);

/// Chains plane-triangle intersection segments into connected components and selects the contour
/// enclosing (or nearest to) the local bone axis `[0, 0]`.
fn select_primary_slice_loop(raw: &[RawSliceSeg], fallback: [f32; 3]) -> Option<SliceLoop> {
    let mut nodes: Vec<[f32; 2]> = Vec::new();
    let mut p3s: Vec<[f32; 3]> = Vec::new();
    let mut raw_e: Vec<(usize, usize)> = Vec::with_capacity(raw.len());
    let mut add = |q: [f32; 2], p3: [f32; 3]| -> usize {
        if let Some(i) = nodes.iter().position(|&e| (e[0] - q[0]) * (e[0] - q[0]) + (e[1] - q[1]) * (e[1] - q[1]) < 2.5e-9) { return i; }
        nodes.push(q); p3s.push(p3); nodes.len() - 1
    };
    for &(q0, p0, q1, p1) in raw { let (u, v) = (add(q0, p0), add(q1, p1)); if u != v { raw_e.push((u, v)); } }
    let (mut adj, mut edges) = (vec![Vec::new(); nodes.len()], Vec::with_capacity(raw_e.len()));
    for (u, v) in raw_e { if !adj[u].contains(&v) { adj[u].push(v); adj[v].push(u); edges.push((u, v)); } }
    let mut seen = vec![false; nodes.len()];
    let mut best: Option<(bool, f32, Vec<usize>)> = None;
    for s in 0..nodes.len() {
        if seen[s] || adj[s].is_empty() { continue; }
        let (mut comp, mut stack) = (Vec::new(), vec![s]);
        seen[s] = true;
        while let Some(u) = stack.pop() { comp.push(u); for &v in &adj[u] { if !seen[v] { seen[v] = true; stack.push(v); } } }
        if comp.len() < 3 { continue; }
        let (mut ord, mut vis) = (Vec::with_capacity(comp.len()), vec![false; nodes.len()]);
        let (mut cur, mut prev) = (comp.iter().copied().find(|&u| adj[u].len() == 1).unwrap_or(comp[0]), usize::MAX);
        while !vis[cur] {
            vis[cur] = true; ord.push(cur);
            let Some(nx) = adj[cur].iter().copied().find(|&nb| nb != prev && !vis[nb]) else { break };
            prev = cur; cur = nx;
        }
        if ord.len() < comp.len() { ord = comp; }
        let poly: Vec<[f32; 2]> = ord.iter().map(|&i| nodes[i]).collect();
        let (inside, c) = (point_in_poly_2d([0.0, 0.0], &poly), poly.iter().fold([0.0f32; 2], |a, p| [a[0] + p[0], a[1] + p[1]]));
        let (cx, cy) = (c[0] / poly.len() as f32, c[1] / poly.len() as f32);
        let d2 = cx * cx + cy * cy;
        if best.as_ref().is_none_or(|(bi, bd, _)| (inside && !*bi) || (inside == *bi && d2 < *bd)) { best = Some((inside, d2, ord)); }
    }
    let (_, _, ord) = best?;
    let mut in_comp = vec![false; nodes.len()];
    for &u in &ord { in_comp[u] = true; }
    let segs: Vec<SliceSeg2d> = edges.into_iter().filter(|&(u, v)| in_comp[u] && in_comp[v]).map(|(u, v)| (nodes[u], nodes[v])).collect();
    let (mut dorsal_pt, mut dorsal_v) = (fallback, f32::INFINITY);
    let pts: Vec<[f32; 2]> = ord.iter().map(|&i| { if nodes[i][1] < dorsal_v { dorsal_v = nodes[i][1]; dorsal_pt = p3s[i]; } nodes[i] }).collect();
    Some((pts, segs, dorsal_pt))
}

fn point_in_poly_2d(p: [f32; 2], poly: &[[f32; 2]]) -> bool {
    let (n, mut inside) = (poly.len(), false);
    for i in 0..n { let (a, b) = (poly[i], poly[(i + 1) % n]); if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] { inside = !inside; } }
    inside
}

fn is_simple_loop(poly: &[[f32; 2]]) -> bool {
    let (n, mut sum) = (poly.len(), 0.0f32);
    for i in 0..n {
        let (pr, cu, nx) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
        let (e1, e2) = ([cu[0] - pr[0], cu[1] - pr[1]], [nx[0] - cu[0], nx[1] - cu[1]]);
        let (l1, l2) = ((e1[0] * e1[0] + e1[1] * e1[1]).sqrt(), (e2[0] * e2[0] + e2[1] * e2[1]).sqrt());
        if l1 <= 1e-6 || l2 <= 1e-6 { return false; }
        let turn = dmath::acos(((e1[0] * e2[0] + e1[1] * e2[1]) / (l1 * l2)).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
        if turn >= 115.0 { return false; }
        sum += turn;
    }
    sum < 460.0
}

/// Detects 4-sided box tubes even after 1x subdivision via dominant 4-fold radial Fourier harmonic
/// `h4` over 2-fold ovality `h2` and 1-fold palmar asymmetry `h1`.
fn is_boxy_fourfold(ord: &[[f32; 2]], ctr: [f32; 2], rx: f32, ry: f32, sharp_n: usize, sharp_sum: f32) -> bool {
    if sharp_n == 4 && sharp_sum >= 270.0 { return true; }
    let (n, mut cum) = (ord.len(), vec![0.0f32]);
    for i in 0..n { let (a, b) = (ord[i], ord[(i + 1) % n]); cum.push(cum[i] + ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt()); }
    if cum[n] <= 1e-6 { return false; }
    let (mut rs, mut c1, mut s1, mut c2, mut s2, mut c4, mut s4, mut si) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize);
    for k in 0..64usize {
        let tgt = (k as f32 / 64.0) * cum[n];
        while si + 1 < n && cum[si + 1] < tgt { si += 1; }
        let t = ((tgt - cum[si]) / (cum[si + 1] - cum[si]).max(1e-9)).clamp(0.0, 1.0);
        let (a, b) = (ord[si], ord[(si + 1) % n]);
        let (nx, ny) = ((a[0] + (b[0] - a[0]) * t - ctr[0]) / rx.max(1e-5), (a[1] + (b[1] - a[1]) * t - ctr[1]) / ry.max(1e-5));
        let (rho, th) = ((nx * nx + ny * ny).sqrt() as f64, dmath::atan2(ny, nx));
        let ((st1, ct1), (st2, ct2), (st4, ct4)) = (dmath::sin_cos(th), dmath::sin_cos(2.0 * th), dmath::sin_cos(4.0 * th));
        rs += rho; c1 += rho * ct1 as f64; s1 += rho * st1 as f64; c2 += rho * ct2 as f64; s2 += rho * st2 as f64; c4 += rho * ct4 as f64; s4 += rho * st4 as f64;
    }
    if rs <= 1e-9 { return false; }
    let (h1, h2, h4) = (2.0 * (c1 * c1 + s1 * s1).sqrt() / rs, 2.0 * (c2 * c2 + s2 * s2).sqrt() / rs, 2.0 * (c4 * c4 + s4 * s4).sqrt() / rs);
    h4 > 0.065 && h4 > 2.0 * h2 && h1 < 0.04
}

#[allow(clippy::too_many_arguments)]
fn measure_prop_contact(
    posed: &[[f32; 3]], skin: Option<&SkinWeightsIR>, bones: &[u16; 3],
    p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], p4: Option<[f32; 3]>,
    vp: [f32; 3], vm: [f32; 3], vd_dist: Option<[f32; 3]>, cyl: CylinderHandle,
) -> (f32, f32, f32, usize, usize) {
    let (dir, ax1, ax2) = (math3::normalize(cyl.axis_dir), math3::normalize(math3::sub(p2, p1)), math3::normalize(math3::sub(p3, p2)));
    let (l1, l2) = (math3::length(math3::sub(p2, p1)).max(1e-4), math3::length(math3::sub(p3, p2)).max(1e-4));
    let seg3 = p4.zip(vd_dist).map(|(tip, vd)| {
        let d = math3::sub(tip, p3);
        (tip, math3::normalize(d), math3::length(d).max(1e-4), vd)
    });
    let (mut vn, mut cn, mut max_pen, mut min_gap) = (0usize, 0usize, 0.0f32, f32::INFINITY);
    for (i, &p) in posed.iter().enumerate() {
        if skin.is_some() && bone_wsum(skin, i, bones) < 0.35 { continue; }
        let (d1, d2) = (dist_pt_seg(p, p1, p2), dist_pt_seg(p, p2, p3));
        let d3 = seg3.map_or(f32::INFINITY, |(tip, _, _, _)| dist_pt_seg(p, p3, tip));
        let (rad, vd) = if d3 < d1 && d3 < d2 {
            if d3 > 0.018 { continue; }
            let (_, ax3, l3, vd3) = seg3.unwrap();
            (math3::sub(p, math3::add(p3, math3::scale(ax3, math3::dot(math3::sub(p, p3), ax3).clamp(0.0, l3)))), vd3)
        } else if d1 <= d2 {
            let s1 = math3::dot(math3::sub(p, p1), ax1);
            if d1 > 0.022 || s1 < -0.001 { continue; }
            (math3::sub(p, math3::add(p1, math3::scale(ax1, s1.clamp(0.0, l1)))), vp)
        } else {
            if d2 > 0.022 { continue; }
            (math3::sub(p, math3::add(p2, math3::scale(ax2, math3::dot(math3::sub(p, p2), ax2).clamp(0.0, l2)))), vm)
        };
        if math3::dot(math3::normalize(rad), vd) < 0.45 { continue; }
        vn += 1;
        let sd_mm = signed_dist_cyl(p, cyl.axis_origin, dir, cyl.radius_m, cyl.half_len_m) * 1000.0;
        if (-1.2..=2.2).contains(&sd_mm) { cn += 1; }
        if sd_mm < 0.0 { max_pen = max_pen.max(-sd_mm); min_gap = 0.0; } else { min_gap = min_gap.min(sd_mm); }
    }
    (if vn > 0 { (cn as f32 / vn as f32) * 100.0 } else { 0.0 }, max_pen, if min_gap.is_finite() { min_gap } else { 0.0 }, cn, vn)
}

fn signed_dist_cyl(p: [f32; 3], orig: [f32; 3], udir: [f32; 3], rad: f32, half_l: f32) -> f32 {
    let (d, z) = (math3::sub(p, orig), math3::dot(math3::sub(p, orig), udir));
    let (dr, dz) = (math3::length(math3::sub(d, math3::scale(udir, z))) - rad, z.abs() - half_l);
    if dr <= 0.0 && dz <= 0.0 { dr.max(dz) } else { let (er, ez) = (dr.max(0.0), dz.max(0.0)); (er * er + ez * ez).sqrt() }
}

fn measure_thumb_web(
    skel: &SkeletonIR, worlds: &[specula_anim::math::Affine], rest: &[[f32; 3]], posed: &[[f32; 3]],
    tris: &[[u32; 3]], skin_tris: &[bool], side: &str,
) -> f32 {
    let th = skel.find(&format!("thumb_2_{side}")).or_else(|| skel.find(&format!("thumb_1_{side}"))).map(|i| worlds[i].t);
    let ix = skel.find(&format!("index_1_{side}")).or_else(|| skel.find(&format!("finger_index_1_{side}"))).map(|i| worlds[i].t);
    let (Some(th), Some(ix)) = (th, ix) else { return 1.0 };
    let (wc, wr, nv, mut min_r) = (mid(th, ix), (0.35 * math3::length(math3::sub(ix, th))).max(0.015), rest.len().min(posed.len()), f32::INFINITY);
    for (ti, &t) in tris.iter().enumerate() {
        if !skin_tris[ti] { continue; }
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv { continue; }
        if math3::length(math3::sub(math3::scale(math3::add(math3::add(rest[a], rest[b]), rest[c]), 1.0 / 3.0), wc)) > wr { continue; }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let l0 = math3::length(math3::sub(rest[u], rest[v]));
            if l0 > 1e-4 { min_r = min_r.min(math3::length(math3::sub(posed[u], posed[v])) / l0); }
        }
    }
    if min_r.is_finite() { min_r } else { 1.0 }
}

fn bone_wsum(skin: Option<&SkinWeightsIR>, v: usize, tgts: &[u16]) -> f32 {
    match skin {
        Some(SkinWeightsIR::Four { joints, weights }) if v < joints.len() => (0..4).filter(|&k| tgts.contains(&joints[v][k])).map(|k| weights[v][k]).sum(),
        Some(SkinWeightsIR::Eight { joints, weights }) if v < joints.len() => (0..8).filter(|&k| tgts.contains(&joints[v][k])).map(|k| weights[v][k]).sum(),
        _ => 0.0,
    }
}
fn dist_pt_seg(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let (ab, l2) = (math3::sub(b, a), math3::dot(math3::sub(b, a), math3::sub(b, a)));
    if l2 <= 1e-10 { return math3::length(math3::sub(p, a)); }
    math3::length(math3::sub(p, math3::add(a, math3::scale(ab, (math3::dot(math3::sub(p, a), ab) / l2).clamp(0.0, 1.0)))))
}
#[inline] fn mid(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { math3::scale(math3::add(a, b), 0.5) }
#[inline] fn perp_unit(v: [f32; 3], ax: [f32; 3]) -> [f32; 3] { let p = math3::sub(v, math3::scale(ax, math3::dot(v, ax))); if math3::length(p) > 1e-4 { math3::normalize(p) } else { math3::perpendicular(ax) } }
#[inline] fn pair_mean(a: Option<f32>, b: Option<f32>) -> Option<f32> { match (a, b) { (Some(x), Some(y)) => Some(0.5 * (x + y)), (Some(x), None) | (None, Some(x)) => Some(x), _ => None } }
#[inline] fn r2(v: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 } }
#[inline] fn r3(v: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * 1000.0) / 1000.0) as f64 } }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_asset_ir::JointIR;

    const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    fn jt(name: &str, parent: Option<u16>, t: [f32; 3]) -> JointIR { JointIR { name: name.into(), parent, bind_translation: t, bind_rotation: [0.0, 0.0, 0.0, 1.0], bind_scale: [1.0; 3], inverse_bind_matrix: ID, tail_hint: None } }

    fn make_digit(sides: usize, flex_deg: f32, pip_scl: f32, subdiv_box: bool) -> (AssetIR, Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let mut asset = AssetIR::new("digit_test");
        asset.skeleton = Some(SkeletonIR { joints: vec![jt("hand_l", None, [-0.07, 0.0, 0.0]), jt("index_1_l", Some(0), [0.07, 0.0, 0.0]), jt("index_2_l", Some(1), [0.036, 0.0, 0.0]), jt("index_3_l", Some(2), [0.026, 0.0, 0.0])] });
        let mut prof: Vec<[f32; 2]> = (0..sides).map(|k| {
            let (s, c) = dmath::sin_cos((k as f32 / sides as f32) * 2.0 * core::f32::consts::PI + core::f32::consts::FRAC_PI_4);
            [0.008 * c, if sides >= 8 { (0.008 * s).max(-0.0068) } else { 0.008 * s }]
        }).collect();
        if subdiv_box && sides == 4 {
            let mut sub = Vec::with_capacity(8);
            for i in 0..4 { let (a, b) = (prof[i], prof[(i + 1) % 4]); sub.push([0.82 * a[0] + 0.18 * b[0], 0.82 * a[1] + 0.18 * b[1]]); sub.push([0.18 * a[0] + 0.82 * b[0], 0.18 * a[1] + 0.82 * b[1]]); }
            prof = sub;
        }
        let (m, xs, (sf, cf)) = (prof.len(), [0.000f32, 0.009, 0.018, 0.027, 0.036, 0.044, 0.052, 0.062], dmath::sin_cos(flex_deg * (core::f32::consts::PI / 180.0)));
        let (mut rest, mut posed, mut idx) = (Vec::new(), Vec::new(), Vec::new());
        for (ri, &x) in xs.iter().enumerate() {
            let ys = if ri == 4 { pip_scl } else { 1.0 };
            for &[pz, py] in &prof { rest.push([x, py, pz]); posed.push(if x <= 0.036 { [x, py * ys, pz] } else { [0.036 + (x - 0.036) * cf + py * ys * sf, -(x - 0.036) * sf + py * ys * cf, pz] }); }
        }
        for r in 0..(xs.len() - 1) { for k in 0..m { let (a, b, c, d) = ((r * m + k) as u32, (r * m + (k + 1) % m) as u32, ((r + 1) * m + k) as u32, ((r + 1) * m + (k + 1) % m) as u32); idx.extend_from_slice(&[a, c, d, a, d, b]); } }
        asset.geometry.positions = rest.clone(); asset.geometry.indices = idx;
        (asset, rest, posed)
    }

    #[test]
    fn distinguishes_box_tube_and_subdivided_box_from_sculpted_digit() {
        let (b, rb, pb) = make_digit(4, 0.0, 1.0, false);
        let r_box = audit_hand_grip(&b, &rb, &pb, "l", None);
        assert!(r_box.min_digit_ring_verts == 4 && !r_box.passed_anatomical_hand_gate);
        let (s, rs, ps) = make_digit(4, 0.0, 1.0, true);
        let r_sub = audit_hand_grip(&s, &rs, &ps, "l", None);
        assert!(r_sub.min_digit_ring_verts == 4 && !r_sub.passed_anatomical_hand_gate);
        let (o, ro, po) = make_digit(12, 0.0, 1.0, false);
        let r_oct = audit_hand_grip(&o, &ro, &po, "l", None);
        assert!(r_oct.min_digit_ring_verts >= 8 && r_oct.digits[0].palmar_flatness_ratio > 0.60 && r_oct.passed_anatomical_hand_gate);

        // Tightly curled 16-vert rounded digit with a nearby neighbor loop crossing the same slice
        // plane (as on a 14 mm cup grip pinky) must isolate the primary ring instead of reading 4.
        let (mut curl, mut rc, mut pc) = make_digit(16, 40.0, 1.0, false);
        let base = rc.len() as u32;
        for &p in &rc.clone() { rc.push([p[0], p[1] - 0.011, p[2] + 0.004]); }
        for &p in &pc.clone() { pc.push([p[0], p[1] - 0.011, p[2] + 0.004]); }
        let orig_idx = curl.geometry.indices.clone();
        curl.geometry.indices.extend(orig_idx.into_iter().map(|i| i + base));
        curl.geometry.positions = rc.clone();
        let r_curl = audit_hand_grip(&curl, &rc, &pc, "l", None);
        assert!(r_curl.min_digit_ring_verts >= 14 && r_curl.passed_anatomical_hand_gate, "curled 16-vert digit with neighbor loop must isolate primary ring: {:?}", r_curl.digits);
    }

    #[test]
    fn detects_pinched_vs_volume_preserving_flexed_joint() {
        let (p, rp, pp) = make_digit(12, 65.0, 0.45, false);
        let r_p = audit_hand_grip(&p, &rp, &pp, "l", None);
        assert!(r_p.mean_volar_pinch_ratio < 0.72 && !r_p.passed_anatomical_hand_gate);
        let (v, rv, pv) = make_digit(12, 65.0, 1.0, false);
        let r_v = audit_hand_grip(&v, &rv, &pv, "l", None);
        assert!(r_v.mean_volar_pinch_ratio >= 0.72 && r_v.mean_dorsal_knuckle_break_deg > 35.0 && r_v.passed_anatomical_hand_gate);
    }

    #[test]
    fn measures_cylinder_handle_flush_clipping_and_hover() {
        let (asset, rest, posed) = make_digit(12, 65.0, 1.0, false);
        let flush = CylinderHandle { axis_origin: [0.0172, -0.0292, 0.0], axis_dir: [0.0, 0.0, 1.0], radius_m: 0.022, half_len_m: 0.050 };
        let r_fl = audit_hand_grip(&asset, &rest, &posed, "l", Some(flush));
        assert!(r_fl.overall_prop_contact_pct >= 25.0, "got {}", r_fl.overall_prop_contact_pct);
        assert!(r_fl.max_prop_penetration_mm <= 1.5 && r_fl.passed_anatomical_hand_gate);
        let r_cl = audit_hand_grip(&asset, &rest, &posed, "l", Some(CylinderHandle { radius_m: 0.027, ..flush }));
        assert!(r_cl.max_prop_penetration_mm > 3.0 && !r_cl.passed_anatomical_hand_gate);
        let r_hv = audit_hand_grip(&asset, &rest, &posed, "l", Some(CylinderHandle { axis_origin: [0.0172, -0.055, 0.0], ..flush }));
        assert!(r_hv.overall_prop_contact_pct == 0.0 && r_hv.digits[0].prop_min_gap_mm > 10.0 && !r_hv.passed_anatomical_hand_gate);
        let r_fl2 = audit_hand_grip(&asset, &rest, &posed, "l", Some(flush));
        assert_eq!(r_fl, r_fl2);
        assert_eq!(r_fl.to_json().to_string(), r_fl2.to_json().to_string());
    }
}
