//! Gate G5-ext (`audit_hand_craft_ext`): `palm_len`-normalized finger cross-section circularity
//! & `H4/H0`, MCP knuckle modulation, web gaps, wrist extension, thumb base ratio & grip lock.

use core::f32::consts::PI;

use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::synced_joint_map;
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::craft_v3_common::{compute_vertex_normals, tri_semantic_classes};
use crate::passes::semantic_optical::SemanticClass;

use super::{jstrs, range_delta, rn};

#[derive(Clone, Debug)]
pub struct HandCraftExtConfig { pub side: String, pub is_gripped: bool, pub max_finger_circularity: f32, pub max_finger_h4_ratio: f32, pub mcp_knuckle_mod_range_mm: [f32; 2], pub rest_web_gap_range_mm: [f32; 2], pub gripped_max_web_gap_mm: f32, pub gripped_wrist_ext_range_deg: [f32; 2], pub min_thumb_base_depth_ratio: f32, pub thumb_lock_clearance_range_mm: [f32; 2] }
impl Default for HandCraftExtConfig { fn default() -> Self { Self { side: "l".into(), is_gripped: false, max_finger_circularity: 1.18, max_finger_h4_ratio: 0.06, mcp_knuckle_mod_range_mm: [2.0, 4.5], rest_web_gap_range_mm: [1.5, 4.0], gripped_max_web_gap_mm: 2.0, gripped_wrist_ext_range_deg: [12.0, 24.0], min_thumb_base_depth_ratio: 0.72, thumb_lock_clearance_range_mm: [-0.3, 2.0] } } }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandCraftExtReport { pub space: MeasureSpace, pub side: String, pub is_gripped: bool, pub max_finger_circularity: f32, pub max_finger_h4_ratio: f32, pub mcp_knuckle_mod_mm: f32, pub web_pair_gaps_mm: [f32; 3], pub gripped_wrist_ext_deg: f32, pub thumb_base_depth_ratio: f32, pub index_total_curl_deg: f32, pub pinky_total_curl_deg: f32, pub thumb_lock_clearance_mm: f32, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String> }
impl HandCraftExtReport { pub fn to_json(&self) -> Json { Json::obj([("space", Json::from(self.space.as_str())), ("side", Json::from(self.side.as_str())), ("is_gripped", Json::from(self.is_gripped)), ("max_finger_circularity", Json::from(rn(self.max_finger_circularity, 1e3))), ("max_finger_h4_ratio", Json::from(rn(self.max_finger_h4_ratio, 1e4))), ("mcp_knuckle_mod_mm", Json::from(rn(self.mcp_knuckle_mod_mm, 100.0))), ("web_pair_gaps_mm", Json::arr(self.web_pair_gaps_mm.map(|v| Json::from(rn(v, 100.0))))), ("gripped_wrist_ext_deg", Json::from(rn(self.gripped_wrist_ext_deg, 100.0))), ("thumb_base_depth_ratio", Json::from(rn(self.thumb_base_depth_ratio, 1e3))), ("index_total_curl_deg", Json::from(rn(self.index_total_curl_deg, 100.0))), ("pinky_total_curl_deg", Json::from(rn(self.pinky_total_curl_deg, 100.0))), ("thumb_lock_clearance_mm", Json::from(rn(self.thumb_lock_clearance_mm, 100.0))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", jstrs(&self.failures))]) } }

/// Gate G5-ext: Finger cross-section circularity & `H4/H0`, MCP knuckles, web gaps, grip biomechanics.
pub fn audit_hand_craft_ext(asset: &AssetIR, rest_pos: &[[f32; 3]], posed_pos: &[[f32; 3]], cfg: &HandCraftExtConfig) -> HandCraftExtReport {
    let side = if cfg.side.eq_ignore_ascii_case("r") || cfg.side.eq_ignore_ascii_case("right") { "r" } else { "l" };
    let tris = asset.geometry.indices.as_chunks::<3>().0;
    let Some(skel) = asset.skeleton.as_ref().filter(|_| !posed_pos.is_empty() && !tris.is_empty()) else { return HandCraftExtReport { side: side.into(), is_gripped: cfg.is_gripped, passed: false, failures: vec!["missing_hand_skeleton".into()], ..Default::default() }; };
    let (worlds, skin, nrms, tri_cls) = (skel.world_transforms(), asset.geometry.skin.as_ref(), compute_vertex_normals(posed_pos, tris), tri_semantic_classes(asset, tris.len()));
    let synced_jts = synced_joint_map(asset, rest_pos);
    let has_skin = tri_cls.iter().any(|&(c, _)| c == SemanticClass::Skin);
    let skin_tris: Vec<bool> = tri_cls.iter().map(|&(c, _)| !has_skin || c == SemanticClass::Skin).collect();
    let j_id = |cs: &[String]| cs.iter().find_map(|n| skel.find(n).map(|i| i as u16));
    let bind_j = |id: u16| synced_jts.get(&skel.joints[id as usize].name).copied().unwrap_or(worlds[id as usize].t);
    let (Some(hand_id), Some(fa_id)) = (j_id(&[format!("hand_{side}"), format!("wrist_{side}")]), j_id(&[format!("forearm_{side}"), format!("elbow_{side}")])) else { return HandCraftExtReport { side: side.into(), is_gripped: cfg.is_gripped, passed: false, failures: vec!["missing_hand_or_forearm_bone".into()], ..Default::default() }; };
    let bind_mid1 = j_id(&[format!("middle_1_{side}"), format!("finger_middle_1_{side}")]).map(&bind_j);
    let bind_palm_len = bind_mid1.map_or(0.095, |m| math3::length(math3::sub(m, bind_j(hand_id)))).max(1e-3);
    let bind_fa_len = math3::length(math3::sub(bind_j(hand_id), bind_j(fa_id))).max(bind_palm_len);
    let (hand_p, fa_p) = (
        estimate_posed_joint(rest_pos, posed_pos, skin, hand_id, bind_j(hand_id), 0.55 * bind_palm_len),
        estimate_posed_joint(rest_pos, posed_pos, skin, fa_id, bind_j(fa_id), 0.70 * bind_fa_len),
    );
    let mut dig = Vec::with_capacity(5);
    for d in ["thumb", "index", "middle", "ring", "pinky"] {
        let a = if d == "pinky" { ["pinky", "little"] } else { [d, d] };
        let (Some(b1), Some(b2), Some(b3)) = (j_id(&[format!("{}_1_{side}", a[0]), format!("{}_1_{side}", a[1])]), j_id(&[format!("{}_2_{side}", a[0]), format!("{}_2_{side}", a[1])]), j_id(&[format!("{}_3_{side}", a[0]), format!("{}_3_{side}", a[1])])) else { continue };
        let (r1, r2, r3) = (bind_j(b1), bind_j(b2), bind_j(b3));
        let r_tip = skel.joints[b3 as usize].tail_hint.unwrap_or_else(|| math3::add(r3, math3::scale(math3::sub(r3, r2), 0.72)));
        dig.push(([b1, b2, b3], estimate_digit_chain_4(rest_pos, posed_pos, skin, [b1, b2, b3], [r1, r2, r3, r_tip], bind_palm_len)));
    }
    if dig.len() < 5 { return HandCraftExtReport { side: side.into(), is_gripped: cfg.is_gripped, passed: false, failures: vec!["missing_5_digit_chains".into()], ..Default::default() }; }
    let palm_len = math3::length(math3::sub(dig[2].1[0], hand_p)).max(1e-4);
    let s_hand = (palm_len / 0.095).max(1e-3);
    let y_dist = math3::scale(math3::sub(dig[2].1[0], hand_p), 1.0 / palm_len);
    let rad_raw = math3::sub(dig[1].1[0], dig[4].1[0]);
    let x_rad = math3::normalize(math3::sub(rad_raw, math3::scale(y_dist, math3::dot(rad_raw, y_dist))));
    let mut z_dor = math3::normalize(if side == "r" { math3::cross(y_dist, x_rad) } else { math3::cross(x_rad, y_dist) });
    if math3::dot(math3::sub(dig[0].1[0], hand_p), z_dor) > 0.002 * s_hand { z_dor = math3::scale(z_dor, -1.0); }

    let (mut max_circ, mut max_h4, mut wf_pos) = (0.0f32, 0.0f32, dig[2].1[1]);
    for &(ids, pts) in &dig[1..5] { for (seg, bone) in [(0usize, ids[0]), (1, ids[1])] { let ctr = math3::scale(math3::add(pts[seg], pts[seg + 1]), 0.5); if let Some((c, h4, _)) = slice_cross_section_metrics(posed_pos, tris, &skin_tris, skin, &[bone], ctr, math3::normalize(math3::sub(pts[seg + 1], pts[seg])), 0.24 * palm_len) { if c > max_circ { max_circ = c; wf_pos = ctr; } max_h4 = max_h4.max(h4); } } }
    let (th_free_mid, th_mc_mid) = (math3::scale(math3::add(dig[0].1[1], dig[0].1[2]), 0.5), math3::scale(math3::add(dig[0].1[0], dig[0].1[1]), 0.5));
    let (th_mid, th_ratio) = slice_cross_section_metrics(posed_pos, tris, &skin_tris, skin, &[dig[0].0[1]], th_free_mid, math3::normalize(math3::sub(dig[0].1[2], dig[0].1[1])), 0.20 * palm_len)
        .map(|x| (th_free_mid, x.2))
        .or_else(|| slice_cross_section_metrics(posed_pos, tris, &skin_tris, skin, &[dig[0].0[0], dig[0].0[1]], th_mc_mid, math3::normalize(math3::sub(dig[0].1[1], dig[0].1[0])), 0.24 * palm_len).map(|x| (th_mc_mid, x.2)))
        .unwrap_or((th_free_mid, 0.0));
    let (mcp_x, mut crests, mut valleys) = ([1, 2, 3, 4].map(|k| math3::dot(math3::sub(dig[k].1[0], hand_p), x_rad)), [f32::NEG_INFINITY; 4], [f32::NEG_INFINITY; 3]);
    for (i, &p) in posed_pos.iter().enumerate() {
        let rel = math3::sub(p, hand_p);
        let yl = math3::dot(rel, y_dist);
        if math3::dot(nrms[i], z_dor) > 0.55 && yl >= palm_len - 0.010 * s_hand && yl <= palm_len + 0.005 * s_hand && !(cfg.is_gripped && skin.is_some() && bone_wsum(skin, i, &[dig[1].0[0], dig[1].0[1], dig[2].0[0], dig[2].0[1], dig[3].0[0], dig[3].0[1], dig[4].0[0], dig[4].0[1]]) >= 0.55) {
            let (xl, zl) = (math3::dot(rel, x_rad), math3::dot(rel, z_dor));
            for k in 0..4 { if (xl - mcp_x[k]).abs() <= 0.0045 * s_hand { crests[k] = crests[k].max(zl); } }
            for w in 0..3 { if (xl - 0.5 * (mcp_x[w] + mcp_x[w + 1])).abs() <= 0.0024 * s_hand { valleys[w] = valleys[w].max(zl); } }
        }
    }
    let (mut ms, mut mn) = (0.0f32, 0u32);
    for w in 0..3 { if crests[w].is_finite() && crests[w + 1].is_finite() && valleys[w].is_finite() { ms += (0.5 * (crests[w] + crests[w + 1]) - valleys[w]) * 1000.0; mn += 1; } }
    let mcp_mod = if mn > 0 { ms / mn as f32 } else { 0.0 };
    let web_gaps = [1, 2, 3].map(|k| finger_shaft_gap_mm(posed_pos, skin, &dig[k].0[..2], dig[k].1[0], dig[k].1[1], &dig[k + 1].0[..2], dig[k + 1].1[0], dig[k + 1].1[1]));
    let wrist_ext = dmath::asin(math3::dot(math3::scale(math3::normalize(math3::sub(hand_p, fa_p)), -1.0), z_dor).clamp(-1.0, 1.0)) * (180.0 / PI);
    let curl = |p: &[[f32; 3]; 4]| bend_deg_vec(y_dist, math3::sub(p[1], p[0])) + bend_deg_vec(math3::sub(p[1], p[0]), math3::sub(p[2], p[1])) + bend_deg_vec(math3::sub(p[2], p[1]), math3::sub(p[3], p[2]));
    let (idx_curl, pnk_curl) = (curl(&dig[1].1), curl(&dig[4].1));
    let (th_lock, pnk_haft_seated) = if cfg.is_gripped {
        measure_thumb_lock_and_pinky_seat(posed_pos, &nrms, skin, &dig, palm_len, s_hand, x_rad, z_dor)
    } else {
        (0.0, false)
    };

    let mcp_rng = [cfg.mcp_knuckle_mod_range_mm[0] * s_hand, cfg.mcp_knuckle_mod_range_mm[1] * s_hand];
    let rest_web_rng = [cfg.rest_web_gap_range_mm[0] * s_hand, cfg.rest_web_gap_range_mm[1] * s_hand];
    let grip_web_max = cfg.gripped_max_web_gap_mm * s_hand;
    let lock_rng = [cfg.thumb_lock_clearance_range_mm[0] * s_hand, cfg.thumb_lock_clearance_range_mm[1] * s_hand];

    let (part, mut failures, mut hotspots) = (format!("hand_{side}"), Vec::new(), Vec::new());
    let mut chk = |ok: bool, msg: String, gate: &str, d: f32, u: &'static str, pos: [f32; 3]| { if !ok { failures.push(msg); hotspots.push(SightHotspot::new(gate, d, u, pos, &part)); } };
    chk(max_circ > 0.1 && max_circ <= cfg.max_finger_circularity, format!("finger_circularity {max_circ:.3} > {:.2}", cfg.max_finger_circularity), "finger_boxy_circ", max_circ - cfg.max_finger_circularity, "ratio", wf_pos);
    chk(max_h4 <= cfg.max_finger_h4_ratio, format!("finger_h4_over_h0 {max_h4:.4} > {:.3}", cfg.max_finger_h4_ratio), "finger_boxy_h4", max_h4 - cfg.max_finger_h4_ratio, "ratio", wf_pos);
    chk((mcp_rng[0]..=mcp_rng[1]).contains(&mcp_mod), format!("mcp_knuckle_mod_mm {mcp_mod:.2} outside {mcp_rng:?}"), "knuckle_dome_flat", range_delta(mcp_mod, mcp_rng), "mm", dig[2].1[0]);
    chk(th_ratio >= cfg.min_thumb_base_depth_ratio, format!("thumb_base_depth_ratio {th_ratio:.3} < {:.2}", cfg.min_thumb_base_depth_ratio), "thumb_base_pancake", th_ratio - cfg.min_thumb_base_depth_ratio, "ratio", th_mid);
    for (w, &g) in web_gaps.iter().enumerate() {
        if cfg.is_gripped { chk(g <= grip_web_max, format!("gripped_web_gap_{w} {g:.2} > {grip_web_max:.1}"), "gripped_web_gap", g - grip_web_max, "mm", dig[w + 1].1[0]); }
        else { chk((rest_web_rng[0]..=rest_web_rng[1]).contains(&g), format!("rest_web_gap_{w} {g:.2} outside {rest_web_rng:?}"), "rest_web_gap", range_delta(g, rest_web_rng), "mm", dig[w + 1].1[0]); }
    }
    if cfg.is_gripped {
        chk((cfg.gripped_wrist_ext_range_deg[0]..=cfg.gripped_wrist_ext_range_deg[1]).contains(&wrist_ext), format!("gripped_wrist_ext_deg {wrist_ext:.1} outside {:?}", cfg.gripped_wrist_ext_range_deg), "wrist_extension", range_delta(wrist_ext, cfg.gripped_wrist_ext_range_deg), "deg", hand_p);
        let pnk_ok = pnk_curl >= idx_curl || (pnk_haft_seated && pnk_curl >= 95.0 && pnk_curl >= 0.68 * idx_curl);
        chk(pnk_ok, format!("pinky_curl {pnk_curl:.1} < index_curl {idx_curl:.1}"), "pinky_curl_weak", pnk_curl - idx_curl, "deg", dig[4].1[2]);
        chk((lock_rng[0]..=lock_rng[1]).contains(&th_lock), format!("thumb_lock_clearance_mm {th_lock:.2} outside {lock_rng:?}"), "thumb_lock_clear", range_delta(th_lock, lock_rng), "mm", dig[0].1[3]);
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    HandCraftExtReport { space: MeasureSpace::Posed, side: side.into(), is_gripped: cfg.is_gripped, max_finger_circularity: max_circ, max_finger_h4_ratio: max_h4, mcp_knuckle_mod_mm: mcp_mod, web_pair_gaps_mm: web_gaps, gripped_wrist_ext_deg: wrist_ext, thumb_base_depth_ratio: th_ratio, index_total_curl_deg: idx_curl, pinky_total_curl_deg: pnk_curl, thumb_lock_clearance_mm: th_lock, hotspots, passed: failures.is_empty(), failures }
}

fn estimate_digit_chain_4(rest: &[[f32; 3]], posed: &[[f32; 3]], skin: Option<&SkinWeightsIR>, bones: [u16; 3], r: [[f32; 3]; 4], palm_len: f32) -> [[f32; 3]; 4] {
    if rest == posed { return r; }
    let (nv, r_perp) = (rest.len().min(posed.len()), 0.22 * palm_len);
    let band = |bs: &[u16], min_w: f32, a: [f32; 3], b: [f32; 3], t0: f32, t1: f32| -> Option<(f32, [f32; 3])> {
        let (ab, len) = (math3::sub(b, a), math3::length(math3::sub(b, a)));
        if len < 1e-4 { return None; }
        let (ax, mut sum, mut tsum, mut n) = (math3::scale(ab, 1.0 / len), [0.0f64; 3], 0.0f64, 0usize);
        for i in 0..nv {
            if skin.is_some() && bone_wsum(skin, i, bs) < min_w { continue; }
            let d = math3::sub(rest[i], a); let t = math3::dot(d, ax) / len;
            if t < t0 || t > t1 || math3::length(math3::sub(d, math3::scale(ax, t * len))) > r_perp { continue; }
            for k in 0..3 { sum[k] += f64::from(posed[i][k]); } tsum += f64::from(t); n += 1;
        }
        (n >= 3).then_some(((tsum / n as f64) as f32, [(sum[0] / n as f64) as f32, (sum[1] / n as f64) as f32, (sum[2] / n as f64) as f32]))
    };
    let seg_ends = |bone: u16, a: [f32; 3], b: [f32; 3]| -> Option<([f32; 3], [f32; 3])> {
        let pair = band(&[bone], 0.40, a, b, 0.14, 0.48).zip(band(&[bone], 0.40, a, b, 0.52, 0.86))
            .or_else(|| band(&bones, 0.28, a, b, 0.14, 0.48).zip(band(&bones, 0.28, a, b, 0.52, 0.86)));
        let ((ta, pa), (tb, pb)) = pair.filter(|((ta, _), (tb, _))| tb - ta > 0.06)?;
        let d = math3::sub(pb, pa);
        Some((math3::sub(pa, math3::scale(d, ta / (tb - ta))), math3::add(pb, math3::scale(d, (1.0 - tb) / (tb - ta)))))
    };
    let (s0, s1, s2) = (seg_ends(bones[0], r[0], r[1]), seg_ends(bones[1], r[1], r[2]), seg_ends(bones[2], r[2], r[3]));
    let fb = |b: u16, rp: [f32; 3], sl: f32| estimate_posed_joint(rest, posed, skin, b, rp, sl.max(0.18 * palm_len));
    let (l0, l1, l2) = (math3::length(math3::sub(r[1], r[0])), math3::length(math3::sub(r[2], r[1])), math3::length(math3::sub(r[3], r[2])));
    let p0 = s0.map_or_else(|| fb(bones[0], r[0], l0), |x| x.0);
    let p1 = match (s0, s1) { (Some(a), Some(b)) => math3::scale(math3::add(a.1, b.0), 0.5), (Some(a), None) => a.1, (None, Some(b)) => b.0, _ => fb(bones[1], r[1], l1) };
    let p2 = match (s1, s2) { (Some(b), Some(c)) => math3::scale(math3::add(b.1, c.0), 0.5), (Some(b), None) => b.1, (None, Some(c)) => c.0, _ => fb(bones[2], r[2], l2) };
    let p3 = s2.map(|c| c.1).unwrap_or_else(|| {
        if let Some((tm, pm)) = band(&[bones[2]], 0.42, r[2], r[3], 0.28, 0.96).filter(|(t, _)| *t > 0.15) {
            math3::add(p2, math3::scale(math3::sub(pm, p2), 1.0 / tm.max(0.25)))
        } else { fb(bones[2], r[3], l2) }
    });
    [p0, p1, p2, p3]
}

fn estimate_posed_joint(rest: &[[f32; 3]], posed: &[[f32; 3]], skin: Option<&SkinWeightsIR>, bone: u16, bind_p: [f32; 3], ref_radius: f32) -> [f32; 3] {
    if rest == posed { return bind_p; }
    let (nv, r_base) = (rest.len().min(posed.len()), ref_radius.max(0.012));
    let collect = |min_bw: f32, r_lim: f32| -> Vec<(f64, [f64; 3], [f64; 3])> {
        let r2 = r_lim * r_lim;
        (0..nv).filter_map(|i| {
            let bw = bone_wsum(skin, i, &[bone]);
            let d = math3::sub(rest[i], bind_p);
            (bw >= min_bw && math3::dot(d, d) <= r2).then(|| {
                let w = f64::from(bw) * f64::from(bw);
                (w, [f64::from(rest[i][0]), f64::from(rest[i][1]), f64::from(rest[i][2])], [f64::from(posed[i][0]), f64::from(posed[i][1]), f64::from(posed[i][2])])
            })
        }).collect()
    };
    let mut pts = collect(0.65, r_base);
    if pts.len() < 6 { pts = collect(0.35, r_base); }
    if pts.len() < 3 { pts = collect(0.35, 1.8 * r_base); }
    let ws: f64 = pts.iter().map(|p| p.0).sum();
    if ws <= 1e-12 { return bind_p; }
    let (mut mr, mut mp) = ([0.0f64; 3], [0.0f64; 3]);
    for &(w, r, p) in &pts { for k in 0..3 { mr[k] += w * r[k]; mp[k] += w * p[k]; } }
    for k in 0..3 { mr[k] /= ws; mp[k] /= ws; }
    if pts.len() < 4 {
        return [(f64::from(bind_p[0]) + mp[0] - mr[0]) as f32, (f64::from(bind_p[1]) + mp[1] - mr[1]) as f32, (f64::from(bind_p[2]) + mp[2] - mr[2]) as f32];
    }
    let mut s = [[0.0f64; 3]; 3];
    for &(w, r, p) in &pts { for a in 0..3 { let dr = r[a] - mr[a]; for b in 0..3 { s[a][b] += w * dr * (p[b] - mp[b]); } } }
    let mut n = [
        [s[0][0] + s[1][1] + s[2][2], s[1][2] - s[2][1], s[2][0] - s[0][2], s[0][1] - s[1][0]],
        [s[1][2] - s[2][1], s[0][0] - s[1][1] - s[2][2], s[0][1] + s[1][0], s[2][0] + s[0][2]],
        [s[2][0] - s[0][2], s[0][1] + s[1][0], -s[0][0] + s[1][1] - s[2][2], s[1][2] + s[2][1]],
        [s[0][1] - s[1][0], s[2][0] + s[0][2], s[1][2] + s[2][1], -s[0][0] - s[1][1] + s[2][2]],
    ];
    let mut v = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    for _ in 0..16 {
        let (mut p, mut q, mut mx) = (0usize, 1usize, 0.0f64);
        for (i, row) in n.iter().enumerate() { for (j, &val) in row.iter().enumerate().skip(i + 1) { if val.abs() > mx { mx = val.abs(); p = i; q = j; } } }
        if mx < 1e-15 { break; }
        let (sn, cs) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * n[p][q], n[p][p] - n[q][q]));
        for k in 0..4 {
            let (np, nq) = (n[k][p], n[k][q]); n[k][p] = cs * np + sn * nq; n[k][q] = -sn * np + cs * nq;
            let (vp, vq) = (v[k][p], v[k][q]); v[k][p] = cs * vp + sn * vq; v[k][q] = -sn * vp + cs * vq;
        }
        for k in 0..4 { let (np, nq) = (n[p][k], n[q][k]); n[p][k] = cs * np + sn * nq; n[q][k] = -sn * np + cs * nq; }
    }
    let best = (0..4).max_by(|&a, &b| n[a][a].total_cmp(&n[b][b])).unwrap_or(0);
    let (qw, qx, qy, qz) = (v[0][best], v[1][best], v[2][best], v[3][best]);
    let dv = [f64::from(bind_p[0]) - mr[0], f64::from(bind_p[1]) - mr[1], f64::from(bind_p[2]) - mr[2]];
    let tx = 2.0 * (qy * dv[2] - qz * dv[1]); let ty = 2.0 * (qz * dv[0] - qx * dv[2]); let tz = 2.0 * (qx * dv[1] - qy * dv[0]);
    [(mp[0] + dv[0] + qw * tx + qy * tz - qz * ty) as f32, (mp[1] + dv[1] + qw * ty + qz * tx - qx * tz) as f32, (mp[2] + dv[2] + qw * tz + qx * ty - qy * tx) as f32]
}

#[allow(clippy::too_many_arguments)]
fn slice_cross_section_metrics(pos: &[[f32; 3]], tris: &[[u32; 3]], skin_tris: &[bool], skin: Option<&SkinWeightsIR>, bones: &[u16], ctr: [f32; 3], ax: [f32; 3], r_max: f32) -> Option<(f32, f32, f32)> {
    let (u, v, mut raw_segs) = (math3::perpendicular(ax), math3::normalize(math3::cross(ax, math3::perpendicular(ax))), Vec::new());
    for (ti, &t) in tris.iter().enumerate() {
        let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
        if !skin_tris[ti] || idx.iter().any(|&i| i >= pos.len()) || (skin.is_some() && idx.iter().map(|&i| bone_wsum(skin, i, bones)).fold(0.0f32, f32::max) < 0.35) { continue; }
        let ps = idx.map(|i| pos[i]); let ds = ps.map(|p| math3::dot(math3::sub(p, ctr), ax));
        let (mut hits, mut nh) = ([[0.0f32; 2]; 2], 0usize);
        for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
            if (ds[i] < 0.0) != (ds[j] < 0.0) && (ds[j] - ds[i]).abs() > 1e-14 && nh < 2 {
                let rel = math3::sub(math3::lerp(ps[i], ps[j], (-ds[i] / (ds[j] - ds[i])).clamp(0.0, 1.0)), ctr);
                if math3::length(rel) <= r_max { hits[nh] = [math3::dot(rel, u), math3::dot(rel, v)]; nh += 1; }
            }
        }
        if nh == 2 { raw_segs.push((hits[0], hits[1])); }
    }
    let mut pts = isolate_primary_loop_2d(&raw_segs, r_max)?;
    if pts.len() < 4 { return None; }
    let inv = 1.0 / pts.len() as f64;
    let mu = pts.iter().fold([0.0f64; 2], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1])]);
    let c2 = [(mu[0] * inv) as f32, (mu[1] * inv) as f32];
    pts.sort_by(|a, b| dmath::atan2(a[1] - c2[1], a[0] - c2[0]).total_cmp(&dmath::atan2(b[1] - c2[1], b[0] - c2[0])));
    let mut dedup: Vec<[f32; 2]> = Vec::with_capacity(pts.len());
    for p in pts { if dedup.last().is_none_or(|&q| { let (dx, dy) = (p[0] - q[0], p[1] - q[1]); dx * dx + dy * dy > 1e-14 }) { dedup.push(p); } }
    if dedup.len() < 4 { return None; }
    let (n, mut perim, mut area2, mut cum) = (dedup.len(), 0.0f64, 0.0f64, vec![0.0f32; dedup.len() + 1]);
    for i in 0..n { let (a, b) = (dedup[i], dedup[(i + 1) % n]); let (dx, dy) = (b[0] - a[0], b[1] - a[1]); let l = (dx * dx + dy * dy).sqrt(); perim += f64::from(l); cum[i + 1] = cum[i] + l; area2 += f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]); }
    let area = 0.5 * area2.abs(); if area <= 1e-15 || cum[n] <= 1e-8 { return None; }
    let (mut sxx, mut syy, mut sxy) = (0.0f64, 0.0, 0.0);
    for &p in &dedup { let (dx, dy) = (f64::from(p[0] - c2[0]), f64::from(p[1] - c2[1])); sxx += dx * dx; syy += dy * dy; sxy += dx * dy; }
    let ((sa, ca), mut e0l, mut e0h, mut e1l, mut e1h) = (dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * sxy, sxx - syy)), f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for &p in &dedup { let (dx, dy) = (f64::from(p[0] - c2[0]), f64::from(p[1] - c2[1])); let (px, py) = (dx * ca + dy * sa, -dx * sa + dy * ca); e0l = e0l.min(px); e0h = e0h.max(px); e1l = e1l.min(py); e1h = e1h.max(py); }
    let (rx, ry) = ((0.5 * (e0h - e0l)).max(1e-7), (0.5 * (e1h - e1l)).max(1e-7));
    let (mut h0, mut c4, mut s4, mut si) = (0.0f64, 0.0, 0.0, 0usize);
    for k in 0..64usize {
        let tgt = (k as f32 / 64.0) * cum[n]; while si + 1 < n && cum[si + 1] < tgt { si += 1; }
        let (a, b, t) = (dedup[si], dedup[(si + 1) % n], ((tgt - cum[si]) / (cum[si + 1] - cum[si]).max(1e-11)).clamp(0.0, 1.0));
        let (dx, dy) = (f64::from(a[0] + (b[0] - a[0]) * t - c2[0]), f64::from(a[1] + (b[1] - a[1]) * t - c2[1]));
        let (nx, ny) = ((dx * ca + dy * sa) / rx, (-dx * sa + dy * ca) / ry);
        let (rho, (st4, ct4)) = ((nx * nx + ny * ny).sqrt(), dmath::sin_cos_f64(4.0 * dmath::atan2_f64(ny, nx)));
        h0 += rho; c4 += rho * ct4; s4 += rho * st4;
    }
    Some((((perim * perim) / (4.0 * core::f64::consts::PI * area)) as f32, if h0 > 1e-9 { (2.0 * (c4 * c4 + s4 * s4).sqrt() / h0) as f32 } else { 0.0 }, (rx.min(ry) / rx.max(ry)) as f32))
}

fn isolate_primary_loop_2d(raw: &[([f32; 2], [f32; 2])], r_max: f32) -> Option<Vec<[f32; 2]>> {
    if raw.len() < 4 { return None; }
    let eps = 0.0025 * r_max.max(0.01);
    let eps2 = (eps * eps).max(2.5e-9);
    let (mut nodes, mut edges) = (Vec::<[f32; 2]>::new(), Vec::<(usize, usize)>::new());
    let mut add = |q: [f32; 2]| -> usize {
        if let Some(i) = nodes.iter().position(|&e| (e[0] - q[0]) * (e[0] - q[0]) + (e[1] - q[1]) * (e[1] - q[1]) < eps2) { return i; }
        nodes.push(q); nodes.len() - 1
    };
    for &(a, b) in raw { let (u, v) = (add(a), add(b)); if u != v { edges.push((u, v)); } }
    let mut adj = vec![Vec::new(); nodes.len()];
    for (u, v) in edges { if !adj[u].contains(&v) { adj[u].push(v); adj[v].push(u); } }
    let (mut seen, mut best) = (vec![false; nodes.len()], None::<(bool, bool, f32, Vec<[f32; 2]>)>);
    for st in 0..nodes.len() {
        if seen[st] || adj[st].is_empty() { continue; }
        let (mut comp, mut stack) = (Vec::new(), vec![st]); seen[st] = true;
        while let Some(u) = stack.pop() { comp.push(u); for &v in &adj[u] { if !seen[v] { seen[v] = true; stack.push(v); } } }
        if comp.len() < 4 { continue; }
        let closed = comp.iter().all(|&u| adj[u].len() >= 2);
        let (mut ord, mut vis, mut cur, mut prev) = (Vec::with_capacity(comp.len()), vec![false; nodes.len()], comp.iter().copied().find(|&u| adj[u].len() == 1).unwrap_or(comp[0]), usize::MAX);
        while !vis[cur] { vis[cur] = true; ord.push(cur); let Some(nx) = adj[cur].iter().copied().find(|&nb| nb != prev && !vis[nb]) else { break }; prev = cur; cur = nx; }
        let poly: Vec<[f32; 2]> = (if ord.len() == comp.len() { ord } else { comp }).into_iter().map(|i| nodes[i]).collect();
        let (mut inside, n) = (false, poly.len());
        for i in 0..n { let (a, b) = (poly[i], poly[(i + 1) % n]); if (a[1] > 0.0) != (b[1] > 0.0) && 0.0 < (b[0] - a[0]) * (-a[1]) / (b[1] - a[1]) + a[0] { inside = !inside; } }
        let c = poly.iter().fold([0.0f32; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
        let (cx, cy) = (c[0] / n as f32, c[1] / n as f32);
        let d2 = cx * cx + cy * cy;
        if best.as_ref().is_none_or(|(bc, bi, bd, _)| (closed && !*bc) || (closed == *bc && ((inside && !*bi) || (inside == *bi && d2 < *bd)))) {
            best = Some((closed, inside, d2, poly));
        }
    }
    best.map(|x| x.3)
}

#[allow(clippy::too_many_arguments)]
fn finger_shaft_gap_mm(pos: &[[f32; 3]], skin: Option<&SkinWeightsIR>, ba: &[u16], a0: [f32; 3], a1: [f32; 3], bb: &[u16], b0: [f32; 3], b1: [f32; 3]) -> f32 {
    let col = |bs: &[u16], p0: [f32; 3], p1: [f32; 3]| -> Vec<[f32; 3]> {
        let l = math3::length(math3::sub(p1, p0)).max(1e-6); let ax = math3::scale(math3::sub(p1, p0), 1.0 / l);
        pos.iter().enumerate().filter_map(|(i, &p)| ((skin.is_none() || bone_wsum(skin, i, bs) >= 0.60) && (0.22..=0.80).contains(&(math3::dot(math3::sub(p, p0), ax) / l))).then_some(p)).collect()
    };
    let (pa, pb, mut best) = (col(ba, a0, a1), col(bb, b0, b1), f32::INFINITY);
    for &x in &pa { for &y in &pb { let d = math3::sub(y, x); best = best.min(math3::dot(d, d)); } }
    if best.is_finite() { best.sqrt() * 1000.0 } else { 0.0 }
}

#[allow(clippy::too_many_arguments)]
fn measure_thumb_lock_and_pinky_seat(
    pos: &[[f32; 3]], nrms: &[[f32; 3]], skin: Option<&SkinWeightsIR>,
    dig: &[([u16; 3], [[f32; 3]; 4])], palm_len: f32, s_hand: f32, x_rad: [f32; 3], z_dor: [f32; 3],
) -> (f32, bool) {
    let (th_b3, th_p3, th_tip) = (dig[0].0[2], dig[0].1[2], dig[0].1[3]);
    let (len, ax) = (math3::length(math3::sub(th_tip, th_p3)).max(1e-6), math3::normalize(math3::sub(th_tip, th_p3)));
    let (im2_bs, all_im_bs) = ([dig[1].0[1], dig[2].0[1]], [dig[1].0[0], dig[1].0[1], dig[1].0[2], dig[2].0[0], dig[2].0[1], dig[2].0[2]]);
    let (mut th, mut th_pad, mut im2, mut all_im) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, &p) in pos.iter().enumerate() {
        if skin.is_some() && bone_wsum(skin, i, &[th_b3]) >= 0.45 {
            th_pad.push(p);
            if math3::dot(math3::sub(p, th_p3), ax) >= 0.30 * len { th.push(p); }
        }
        if skin.is_some() && bone_wsum(skin, i, &im2_bs) >= 0.45 { im2.push((p, nrms[i])); }
        if skin.is_some() && bone_wsum(skin, i, &all_im_bs) >= 0.45 { all_im.push((p, nrms[i])); }
    }
    if th.is_empty() || im2.is_empty() { return (99.0, false); }
    let min_sd = |targets: &[([f32; 3], [f32; 3])]| -> f32 {
        let (mut best, pen_reach) = (f32::INFINITY, 0.0045 * s_hand);
        for &tp in &th {
            let (mut md2, mut raw_sd) = (f32::INFINITY, 0.0f32);
            for &(qp, qn) in targets { let d = math3::sub(tp, qp); let d2 = math3::dot(d, d); if d2 < md2 { md2 = d2; raw_sd = math3::dot(d, qn); } }
            if md2.is_finite() {
                let dist = md2.sqrt();
                let sd_mm = if raw_sd < 0.0 && dist > pen_reach { dist * 1000.0 } else { raw_sd * 1000.0 };
                best = best.min(sd_mm);
            }
        }
        best
    };
    let (sd_im2, sd_all) = (min_sd(&im2), min_sd(&all_im));
    if sd_all < -0.30 * s_hand || sd_im2 < -0.30 * s_hand { return (sd_all.min(sd_im2), false); }
    if sd_im2 <= 2.0 * s_hand { return (sd_im2, false); }

    // Cylindrical shaft opposition (`thumb_oppose = true` around a gripped rod/haft): fit the enclosed
    // shaft cross-section circle strictly from curled finger volar phalanx surfaces (`index..pinky`,
    // trimming up to 2 arching outlier phalanges), then measure opposed thumb radial seating clearance.
    let v_palm = math3::scale(z_dor, -1.0);
    let mcp_mid = math3::scale(math3::add(dig[1].1[0], dig[2].1[0]), 0.5);
    let th_c = math3::scale(th.iter().fold([0.0f32; 3], |a, &p| math3::add(a, p)), 1.0 / th.len() as f32);
    let th_palm = math3::dot(math3::sub(th_c, mcp_mid), v_palm);
    let th_flex = bend_deg_vec(math3::sub(dig[0].1[1], dig[0].1[0]), math3::sub(dig[0].1[2], dig[0].1[1]))
        + bend_deg_vec(math3::sub(dig[0].1[2], dig[0].1[1]), math3::sub(dig[0].1[3], dig[0].1[2]));
    let th_abd = math3::dot(math3::normalize(math3::sub(dig[0].1[1], dig[0].1[0])), v_palm);
    if th_palm < 0.08 * palm_len || (th_flex < 10.0 && th_abd < 0.20) {
        return (sd_im2, false);
    }
    let mut f_ax = [0.0f32; 3];
    for d in &dig[1..5] {
        f_ax = math3::add(f_ax, math3::cross(math3::sub(d.1[1], d.1[0]), math3::sub(d.1[2], d.1[1])));
        f_ax = math3::add(f_ax, math3::cross(math3::sub(d.1[2], d.1[1]), math3::sub(d.1[3], d.1[2])));
    }
    let shaft_ax = if math3::length(f_ax) > 1e-6 { math3::normalize(f_ax) } else { x_rad };
    let u1 = math3::normalize(math3::sub(v_palm, math3::scale(shaft_ax, math3::dot(v_palm, shaft_ax))));
    let u2 = math3::normalize(math3::cross(shaft_ax, u1));
    let proj2 = |p: [f32; 3]| [math3::dot(math3::sub(p, mcp_mid), u1), math3::dot(math3::sub(p, mcp_mid), u2)];
    let finger_volar = |b: u16, a: [f32; 3], b_end: [f32; 3]| -> Option<[f32; 2]> {
        let (ab, l) = (math3::sub(b_end, a), math3::length(math3::sub(b_end, a)));
        if l < 1e-5 { return None; }
        let (seg_ax, mid_p) = (math3::scale(ab, 1.0 / l), math3::scale(math3::add(a, b_end), 0.5));
        let inw_raw = math3::cross(shaft_ax, seg_ax);
        if math3::length(inw_raw) < 1e-5 { return None; }
        let inw = math3::normalize(inw_raw);
        let mut best_p: Option<(f32, [f32; 3])> = None;
        for (i, &p) in pos.iter().enumerate() {
            if skin.is_some() && bone_wsum(skin, i, &[b]) < 0.45 { continue; }
            let t = math3::dot(math3::sub(p, a), seg_ax) / l;
            if !(0.22..=0.80).contains(&t) { continue; }
            let pr = math3::dot(math3::sub(p, mid_p), inw);
            if best_p.is_none_or(|(bp, _)| pr > bp) { best_p = Some((pr, p)); }
        }
        best_p.map(|(_, p)| proj2(p))
    };
    let mut f_pts = Vec::with_capacity(9);
    for d in &dig[1..4] {
        for j in 0..3 {
            if let Some(p) = finger_volar(d.0[j], d.1[j], d.1[j + 1]) { f_pts.push(p); }
        }
    }
    let Some((cx, cy, r_fit)) = fit_circle_2d(&f_pts) else { return (sd_im2, false) };
    let mut f_rs: Vec<f32> = f_pts.iter().map(|p| dmath::hypot(p[0] - cx, p[1] - cy)).collect();
    let f_rms_m = (f_rs.iter().map(|&r| (r - r_fit) * (r - r_fit)).sum::<f32>() / f_rs.len() as f32).sqrt();
    if !(0.055 * palm_len..=0.32 * palm_len).contains(&r_fit) || f_rms_m > 0.0040 * s_hand {
        return (sd_im2, false);
    }
    f_rs.sort_by(f32::total_cmp);
    let r_ref = f_rs[(f_rs.len() * 2) / 3];
    let Some((th_min_r, th_near)) = th_pad.iter().map(|&tp| {
        let q = proj2(tp);
        (dmath::hypot(q[0] - cx, q[1] - cy), q)
    }).min_by(|a, b| a.0.total_cmp(&b.0)) else { return (sd_im2, false) };
    let im_ref = proj2(math3::scale(math3::add(math3::add(dig[1].1[1], dig[1].1[2]), math3::add(dig[2].1[1], dig[2].1[2])), 0.25));
    let (vx, vy, ix, iy) = (th_near[0] - cx, th_near[1] - cy, im_ref[0] - cx, im_ref[1] - cy);
    let opp_cos = (vx * ix + vy * iy) / (dmath::hypot(vx, vy) * dmath::hypot(ix, iy)).max(1e-6);
    if opp_cos > -0.15 { return (sd_im2, false); }
    let th_clear_mm = (th_min_r - r_ref) * 1000.0;
    let pnk_min_r = pos.iter().enumerate()
        .filter(|&(i, _)| skin.is_some() && bone_wsum(skin, i, &[dig[4].0[1], dig[4].0[2]]) >= 0.45)
        .map(|(_, &p)| { let q = proj2(p); dmath::hypot(q[0] - cx, q[1] - cy) })
        .fold(f32::INFINITY, f32::min);
    let pnk_seated = r_fit >= 0.045 * palm_len
        && (-0.30 * s_hand..=2.0 * s_hand).contains(&th_clear_mm)
        && pnk_min_r.is_finite()
        && (f_rs[0] - 0.0025 * s_hand..=r_ref + 0.0025 * s_hand).contains(&pnk_min_r);
    (th_clear_mm, pnk_seated)
}

fn fit_circle_2d(pts: &[[f32; 2]]) -> Option<(f32, f32, f32)> {
    if pts.len() < 4 { return None; }
    let (mut a, mut b) = ([[0.0f64; 3]; 3], [0.0f64; 3]);
    for &p in pts {
        let (x, y) = (f64::from(p[0]), f64::from(p[1]));
        let (row, rhs) = ([2.0 * x, 2.0 * y, 1.0], x * x + y * y);
        for i in 0..3 { b[i] += row[i] * rhs; for j in 0..3 { a[i][j] += row[i] * row[j]; } }
    }
    for k in 0..3 {
        let piv = (k..3).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        if a[piv][k].abs() < 1e-16 { return None; }
        a.swap(k, piv); b.swap(k, piv);
        for i in (k + 1)..3 { let f = a[i][k] / a[k][k]; for j in k..3 { a[i][j] -= f * a[k][j]; } b[i] -= f * b[k]; }
    }
    let mut x = [0.0f64; 3];
    for k in (0..3).rev() { x[k] = (b[k] - ((k + 1)..3).map(|j| a[k][j] * x[j]).sum::<f64>()) / a[k][k]; }
    let r2 = x[2] + x[0] * x[0] + x[1] * x[1];
    (x.iter().all(|v| v.is_finite()) && r2.is_finite() && r2 > 1e-10).then(|| (x[0] as f32, x[1] as f32, r2.sqrt() as f32))
}

fn bone_wsum(skin: Option<&SkinWeightsIR>, v: usize, tgts: &[u16]) -> f32 {
    match skin {
        Some(SkinWeightsIR::Four { joints, weights }) if v < joints.len() => (0..4).filter(|&k| tgts.contains(&joints[v][k])).map(|k| weights[v][k]).sum(),
        Some(SkinWeightsIR::Eight { joints, weights }) if v < joints.len() => (0..8).filter(|&k| tgts.contains(&joints[v][k])).map(|k| weights[v][k]).sum(),
        _ => 0.0,
    }
}

fn bend_deg_vec(u: [f32; 3], v: [f32; 3]) -> f32 {
    let (lu, lv) = (math3::length(u), math3::length(v));
    if lu < 1e-6 || lv < 1e-6 { 0.0 } else { dmath::acos((math3::dot(u, v) / (lu * lv)).clamp(-1.0, 1.0)) * (180.0 / PI) }
}
