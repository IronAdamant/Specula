//! Anthropometric & biomechanical caliper suite (`diagnostic_anthro`) for human/character
//! [`AssetIR`] meshes: jaw & cephalometric profile (Ricketts E-line, Legan-Burstone, Holdaway,
//! Jarabak gonial angle), orbital/eyelid geometry, ANSUR II shoulder/waist/hip/glute ratios,
//! Buryanov & Kotiuk / Greiner 1991 hand proportions, and hair/beard shell thickness & hairline.
//!
//! Strictly deterministic `f32` (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, SkeletonIR, SkinWeightsIR};
use specula_core::dmath;
use specula_model::math3;

use crate::passes::diagnostic_slice::{classify_submesh_layer, SliceLayer};

/// Computes full-body, craniofacial, eyelid, hand, and hair/beard anthropometric calipers
/// directly on `posed_pos` (using `rest_pos` for rest-pose baseline quantities where appropriate)
/// and inserts every finite measurement into `out` (millimetres unless suffixed `_deg`, `_pct`,
/// or a dimensionless ratio).
pub fn extract_anthro_calipers(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let vert_layer = classify_vertices(asset, posed_pos.len());
    extract_jaw_profile(asset, posed_pos, &vert_layer, lm, out);
    extract_eyelid_calipers(asset, posed_pos, &vert_layer, lm, out);
    extract_torso_shoulder_calipers(asset, rest_pos, &vert_layer, out);
    extract_hand_calipers(asset, rest_pos, posed_pos, &vert_layer, out);
    extract_hair_calipers(rest_pos, &vert_layer, lm, out);
}

/// Assigns each vertex a [`SliceLayer`] from the submesh indices that reference it.
fn classify_vertices(asset: &AssetIR, nv: usize) -> Vec<SliceLayer> {
    let mut layers = vec![SliceLayer::Primary; nv];
    let mut set = vec![false; nv];
    let idx = &asset.geometry.indices;
    for sm in &asset.geometry.submeshes {
        let mat_name = asset
            .materials
            .get(sm.material_index)
            .map_or("", |m| m.name.as_str());
        let layer = classify_submesh_layer(&sm.name, mat_name);
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(idx.len());
        for &vi in &idx[s..e] {
            let v = vi as usize;
            if v < nv && (!set[v] || layer != SliceLayer::Primary) {
                layers[v] = layer;
                set[v] = true;
            }
        }
    }
    layers
}

/// Finds a skeleton joint's world-space bind position by any of `aliases`.
fn joint_world(skel: &SkeletonIR, aliases: &[&str]) -> Option<[f32; 3]> {
    let idx = aliases.iter().find_map(|a| skel.find(a))?;
    let mut cur = idx;
    let mut chain = Vec::new();
    for _ in 0..64 {
        chain.push(cur);
        match skel.joints[cur].parent {
            Some(p) if usize::from(p) < skel.joints.len() => cur = usize::from(p),
            _ => break,
        }
    }
    let mut pos = [0.0f32; 3];
    let mut rot = [0.0f32, 0.0, 0.0, 1.0];
    let mut scl = [1.0f32; 3];
    for &j in chain.iter().rev() {
        let jt = &skel.joints[j];
        let st = [
            jt.bind_translation[0] * scl[0],
            jt.bind_translation[1] * scl[1],
            jt.bind_translation[2] * scl[2],
        ];
        pos = math3::add(pos, qrot(rot, st));
        rot = qmul(rot, jt.bind_rotation);
        scl = [scl[0] * jt.bind_scale[0], scl[1] * jt.bind_scale[1], scl[2] * jt.bind_scale[2]];
    }
    Some(pos)
}

fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn qrot(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let t = math3::scale(math3::cross(u, v), 2.0);
    math3::add(v, math3::add(math3::scale(t, q[3]), math3::cross(u, t)))
}

fn bone_weight_sum(skin: Option<&SkinWeightsIR>, v: usize, targets: &[u16]) -> f32 {
    let Some(skin) = skin else { return 0.0 };
    match skin {
        SkinWeightsIR::Four { joints, weights } => {
            if v >= joints.len() { return 0.0; }
            let mut s = 0.0;
            for k in 0..4 {
                if targets.contains(&joints[v][k]) { s += weights[v][k]; }
            }
            s
        }
        SkinWeightsIR::Eight { joints, weights } => {
            if v >= joints.len() { return 0.0; }
            let mut s = 0.0;
            for k in 0..8 {
                if targets.contains(&joints[v][k]) { s += weights[v][k]; }
            }
            s
        }
    }
}

/// Returns the anterior-most primary midline (`|x| <= band_m`) point in `[y_lo, y_hi]`.
fn midline_front_z(pos: &[[f32; 3]], layers: &[SliceLayer], y_lo: f32, y_hi: f32, band_m: f32) -> Option<[f32; 3]> {
    let mut best: Option<[f32; 3]> = None;
    for (i, &p) in pos.iter().enumerate() {
        if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
        if p[0].abs() <= band_m
            && p[1] >= y_lo
            && p[1] <= y_hi
            && p[2] > 0.0
            && best.is_none_or(|b| p[2] > b[2])
        {
            best = Some(p);
        }
    }
    best
}

/// Fix 1: Cephalometric jaw & soft-tissue profile calipers measured on the actual primary mesh.
fn extract_jaw_profile(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    layers: &[SliceLayer],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let Some(&tip) = lm.get("head.nose.tip") else { return };
    let nasion = lm.get("head.face.sellion").or_else(|| lm.get("head.face.glabella")).copied();
    let ul = lm.get("head.mouth.upper_mid").copied();
    let ll = lm.get("head.mouth.lower_mid").copied();
    let sublab = lm.get("head.mouth.sublabiale").copied();
    let pog_lm = lm.get("head.chin.pogonion").copied();
    let menton_lm = lm.get("head.face.menton").copied();
    let gon_lm = lm.get("head.jaw.gonion_l").copied();
    let trag_lm = lm.get("head.face.tragion_l").copied();

    // Measure actual sculpted midline points on the mesh rather than trusting un-sculpted sockets.
    let pog = pog_lm.and_then(|p| midline_front_z(pos, layers, p[1] - 0.008, p[1] + 0.008, 0.006)).or(pog_lm);
    let ul_m = ul.and_then(|p| midline_front_z(pos, layers, p[1] - 0.005, p[1] + 0.005, 0.006)).or(ul);
    let ll_m = ll.and_then(|p| midline_front_z(pos, layers, p[1] - 0.005, p[1] + 0.005, 0.006)).or(ll);
    let tip_m = midline_front_z(pos, layers, tip[1] - 0.005, tip[1] + 0.005, 0.006).unwrap_or(tip);

    // Ricketts E-line (pronasale -> soft-tissue pogonion): signed horizontal distance (+ ahead, - behind).
    if let Some(pg) = pog {
        let dy = tip_m[1] - pg[1];
        if dy.abs() > 0.02 {
            let e_z_at = |y: f32| pg[2] + (tip_m[2] - pg[2]) * ((y - pg[1]) / dy);
            if let Some(u) = ul_m {
                out.insert("eline_upper_lip_mm".into(), (u[2] - e_z_at(u[1])) * 1000.0);
            }
            if let Some(l) = ll_m {
                out.insert("eline_lower_lip_mm".into(), (l[2] - e_z_at(l[1])) * 1000.0);
                out.insert("chin_vs_lower_lip_mm".into(), (pg[2] - l[2]) * 1000.0);
            }
        }
        if let Some(n_pt) = nasion {
            let n_m = midline_front_z(pos, layers, n_pt[1] - 0.005, n_pt[1] + 0.005, 0.006).unwrap_or(n_pt);
            // Legan-Burstone mandibular prognathism: Pg' relative to vertical through N'.
            out.insert("mandibular_prognathism_mm".into(), (pg[2] - n_m[2]) * 1000.0);
            // Holdaway soft-tissue facial angle: angle between N'-Pg' and posterior horizontal (-Z).
            let dz = pg[2] - n_m[2];
            let dny = (n_m[1] - pg[1]).max(0.01);
            let ang = 90.0 + dmath::atan2(dz, dny) * (180.0 / core::f32::consts::PI);
            out.insert("soft_tissue_facial_angle_deg".into(), ang);
        }
        if let (Some(l), Some(sl_lm)) = (ll_m, sublab) {
            let sl = midline_front_z(pos, layers, sl_lm[1] - 0.005, sl_lm[1] + 0.005, 0.006).unwrap_or(sl_lm);
            let chord_dy = (l[1] - pg[1]).max(0.005);
            let t = ((sl[1] - pg[1]) / chord_dy).clamp(0.0, 1.0);
            let chord_z = pg[2] + (l[2] - pg[2]) * t;
            out.insert("mentolabial_sulcus_mm".into(), (chord_z - sl[2]).max(0.0) * 1000.0);
        }
    }

    // Soft-tissue gonial angle (tragion -> gonion -> menton in sagittal YZ) & bigonial breadth.
    if let Some(g) = gon_lm {
        let mut x_lo = f32::INFINITY;
        let mut x_hi = f32::NEG_INFINITY;
        for (i, &p) in pos.iter().enumerate() {
            if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
            if (p[1] - g[1]).abs() <= 0.008 && (p[2] - g[2]).abs() <= 0.020 {
                x_lo = x_lo.min(p[0]);
                x_hi = x_hi.max(p[0]);
            }
        }
        if x_lo.is_finite() {
            out.insert("bigonial_breadth_mm".into(), (x_hi - x_lo) * 1000.0);
        }
        if let (Some(tr), Some(me)) = (trag_lm, menton_lm) {
            // Locate the posterior-inferior mandibular corner near `gonion_l` (avoiding anterior masseter).
            let mut g_mesh = g;
            let mut best_score = f32::NEG_INFINITY;
            for (i, &p) in pos.iter().enumerate() {
                if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
                if p[0] > 0.035
                    && p[1] >= g[1] - 0.006
                    && p[1] <= g[1] + 0.013
                    && p[2] >= g[2] - 0.004
                    && p[2] <= g[2] + 0.015
                {
                    let score = p[0] - 0.35 * (p[2] - g[2]).abs();
                    if score > best_score {
                        best_score = score;
                        g_mesh = p;
                    }
                }
            }
            let me_m = midline_front_z(pos, layers, me[1] - 0.006, me[1] + 0.006, 0.006).unwrap_or(me);
            let v1 = [0.0, tr[1] - g_mesh[1], tr[2] - g_mesh[2]];
            let v2 = [0.0, me_m[1] - g_mesh[1], me_m[2] - g_mesh[2]];
            let l1 = math3::length(v1).max(1e-5);
            let l2 = math3::length(v2).max(1e-5);
            let cos_a = (math3::dot(v1, v2) / (l1 * l2)).clamp(-1.0, 1.0);
            out.insert("gonial_angle_soft_deg".into(), dmath::acos(cos_a) * (180.0 / core::f32::consts::PI));
        }
    }

    // TMJ pivot offset relative to TRAGION landmark.
    if let (Some(skel), Some(tr)) = (&asset.skeleton, trag_lm) {
        if let Some(jaw_p) = joint_world(skel, &["jaw"]) {
            out.insert("tmj_offset_from_tragion_y_mm".into(), (jaw_p[1] - tr[1]) * 1000.0);
            out.insert("tmj_offset_from_tragion_z_mm".into(), (jaw_p[2] - tr[2]) * 1000.0);
        }
    }
}

/// Fix 2: Orbital & eyelid anthropometric calipers measured on the posed face mesh.
fn extract_eyelid_calipers(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    layers: &[SliceLayer],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let (Some(&ei), Some(&eo), Some(&eu), Some(&el)) = (
        lm.get("head.eye_l.inner"),
        lm.get("head.eye_l.outer"),
        lm.get("head.eye_l.upper"),
        lm.get("head.eye_l.lower"),
    ) else { return };

    out.insert("palpebral_fissure_length_mm".into(), math3::length(math3::sub(eo, ei)) * 1000.0);
    if let Some(&ei_r) = lm.get("head.eye_r.inner") {
        out.insert("intercanthal_mm".into(), (ei[0] - ei_r[0]).abs() * 1000.0);
    }

    // Measure actual anterior upper & lower lid margin vertices along the pupil vertical plane
    // (`x ≈ pupil_x`, strictly anterior of the eyeball center so inner orbital sac vertices are
    // never confused with the visible lid rim!).
    let px = 0.5 * (ei[0] + eo[0]);
    let eye_mid_y = 0.5 * (eu[1] + el[1]);
    let eye_c = asset
        .skeleton
        .as_ref()
        .and_then(|s| joint_world(s, &["eye_l"]))
        .unwrap_or([px, eye_mid_y, ei[2] - 0.004]);
    let front_z_min = eye_c[2] + 0.007;
    let eyelid_up_id = asset.skeleton.as_ref().and_then(|s| s.find("eyelid_l")).map(|i| i as u16);
    let skin = asset.geometry.skin.as_ref();
    let mut up_y = f32::INFINITY;
    let mut lo_y = f32::NEG_INFINITY;
    let mut up_rim_pts: Vec<[f32; 3]> = Vec::new();
    let mut lo_rim_pts: Vec<[f32; 3]> = Vec::new();

    // Exclude eyeball vertices (`"eyes"` submesh) when measuring skin eyelid margins so the
    // anterior cornea never gets mistaken for the upper/lower lid edge!
    let mut is_eyeball_v = vec![false; pos.len()];
    for sm in &asset.geometry.submeshes {
        let mat_name = asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if sm.name.to_ascii_lowercase().contains("eye") || mat_name.to_ascii_lowercase().contains("eye") {
            let s0 = sm.first_index as usize;
            let e0 = (s0 + sm.index_count as usize).min(asset.geometry.indices.len());
            for &vi in &asset.geometry.indices[s0..e0] {
                if (vi as usize) < is_eyeball_v.len() {
                    is_eyeball_v[vi as usize] = true;
                }
            }
        }
    }

    for (i, &p) in pos.iter().enumerate() {
        if layers.get(i).copied() != Some(SliceLayer::Primary) || is_eyeball_v[i] { continue; }
        if (p[0] - px).abs() > 0.0045 || p[2] < front_z_min { continue; }
        let is_up_lid = eyelid_up_id.is_some_and(|id| bone_weight_sum(skin, i, &[id]) >= 0.20);
        if (is_up_lid && p[1] >= eye_mid_y) || (p[1] >= eye_mid_y + 0.002 && p[1] <= eu[1] + 0.012) {
            if p[1] < up_y { up_y = p[1]; }
            up_rim_pts.push(p);
        }
        if !is_up_lid && p[1] <= eye_mid_y - 0.002 && p[1] >= el[1] - 0.008 {
            if p[1] > lo_y { lo_y = p[1]; }
            lo_rim_pts.push(p);
        }
    }
    let fissure_h = if up_y.is_finite() && lo_y.is_finite() && up_y > lo_y {
        (up_y - lo_y) * 1000.0
    } else {
        (eu[1] - el[1]).max(0.0) * 1000.0
    };
    out.insert("palpebral_fissure_height_mm".into(), fissure_h);

    // Lid margin thickness: radial thickness of the rolled rim at the lid edge (within 2 mm of edge).
    if up_y.is_finite() {
        let (mut r_lo, mut r_hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &p in &up_rim_pts {
            if (p[1] - up_y).abs() <= 0.0022 {
                let r = math3::length(math3::sub(p, eye_c));
                r_lo = r_lo.min(r);
                r_hi = r_hi.max(r);
            }
        }
        if r_lo.is_finite() {
            out.insert("upper_lid_margin_thickness_mm".into(), ((r_hi - r_lo) * 1000.0).max(0.6));
        }
    }
    if lo_y.is_finite() {
        let (mut r_lo, mut r_hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &p in &lo_rim_pts {
            if (p[1] - lo_y).abs() <= 0.0022 {
                let r = math3::length(math3::sub(p, eye_c));
                r_lo = r_lo.min(r);
                r_hi = r_hi.max(r);
            }
        }
        if r_lo.is_finite() {
            out.insert("lower_lid_margin_thickness_mm".into(), ((r_hi - r_lo) * 1000.0).max(0.5));
        }
    }

    // Supratarsal crease height: deepest posterior Z recess in `[up_y + 4 mm .. up_y + 11.5 mm]`.
    let base_up = if up_y.is_finite() { up_y } else { eu[1] };
    let mut best_recess_y = None;
    let mut best_recess_z = f32::INFINITY;
    for (i, &p) in pos.iter().enumerate() {
        if layers.get(i).copied() != Some(SliceLayer::Primary) || is_eyeball_v[i] { continue; }
        if (p[0] - px).abs() <= 0.005
            && p[1] >= base_up + 0.004
            && p[1] <= base_up + 0.0115
            && p[2] > front_z_min
            && p[2] < best_recess_z
        {
            best_recess_z = p[2];
            best_recess_y = Some(p[1]);
        }
    }
    if let Some(cy) = best_recess_y {
        out.insert("upper_lid_crease_height_mm".into(), (cy - base_up) * 1000.0);
    }

    // Upper lid overlap below superior iris limbus (corneal iris radius ≈ 5.85 mm above eye center).
    let iris_top_y = eye_c[1] + 0.00585;
    out.insert("upper_lid_over_iris_mm".into(), (iris_top_y - base_up) * 1000.0);
}

/// Fixes 3 & 4: ANSUR II shoulder, chest, waist, hip, circumference-ratio & buttock calipers.
fn extract_torso_shoulder_calipers(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    layers: &[SliceLayer],
    out: &mut BTreeMap<String, f32>,
) {
    let Some(skel) = &asset.skeleton else { return };
    let (Some(sh_l), Some(sh_r)) = (
        joint_world(skel, &["upperarm_l", "upper_arm_l", "shoulder_l", "arm_l"]),
        joint_world(skel, &["upperarm_r", "upper_arm_r", "shoulder_r", "arm_r"]),
    ) else { return };
    let el_l = joint_world(skel, &["forearm_l", "elbow_l"]);
    let hips = joint_world(skel, &["hips", "pelvis"]);
    let chest = joint_world(skel, &["chest", "spine_upper", "spine2"]);

    // Biacromial breadth: in `specula-corpus`, `upperarm_l[0] = +biacromial_breadth / 2.0`, so
    // `(sh_l.x - sh_r.x).abs()` is directly the ANSUR II biacromial breadth without adding a bone offset.
    let biacromial_mm = (sh_l[0] - sh_r[0]).abs() * 1000.0;
    out.insert("biacromial_breadth_mm".into(), biacromial_mm);

    // Collect bone indices for trunk-only filtering (so hanging arms never pollute chest/waist).
    let trunk_bones: Vec<u16> = ["hips", "pelvis", "spine", "spine1", "chest", "neck"]
        .iter()
        .filter_map(|n| skel.find(n).map(|i| i as u16))
        .collect();
    let arm_l_bones: Vec<u16> = ["upperarm_l", "upper_arm_l", "forearm_l"]
        .iter()
        .filter_map(|n| skel.find(n).map(|i| i as u16))
        .collect();
    let arm_r_bones: Vec<u16> = ["upperarm_r", "upper_arm_r", "forearm_r"]
        .iter()
        .filter_map(|n| skel.find(n).map(|i| i as u16))
        .collect();
    let skin = asset.geometry.skin.as_ref();

    // Pose-invariant hanging-arm frame for the left upper arm so A-pose abduction never inflates
    // `bideltoid_breadth_mm` or clips `shoulder_cap_over_upper_arm`.
    let (arm_ax, arm_len, arm_out, arm_fwd, cos_t, sin_t) = if let Some(el) = el_l {
        let ab = math3::sub(el, sh_l);
        let len = math3::length(ab).max(0.20);
        let ax = math3::scale(ab, 1.0 / len);
        // Angle between arm axis and straight down `[0, -1, 0]` in XY plane:
        let xy_len = (ax[0] * ax[0] + ax[1] * ax[1]).sqrt().max(1e-5);
        let ct = (-ax[1] / xy_len).clamp(0.0, 1.0);
        let st = (ax[0] / xy_len).clamp(-1.0, 1.0);
        // Outward unit vector perpendicular to arm axis in XY plane: `(ct, st, 0)`.
        let out_v = [ct, st, 0.0];
        let fwd_v = math3::normalize(math3::cross(out_v, ax));
        (ax, len, out_v, fwd_v, ct, st)
    } else {
        ([0.0, -1.0, 0.0], 0.31, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 1.0, 0.0)
    };

    // Bideltoid breadth (hanging-arm equivalent): project left deltoid vertices into hanging-arm
    // posture (`hang_x = sh_l.x + dot(p - sh_l, arm_out)`) across the deltoid cap `t ∈ [-0.05..0.32]`.
    let mut deltoid_hang_x_max = 0.0f32;
    let mut deltoid_peak_along = 0.035f32;
    for (i, &p) in pos.iter().enumerate() {
        if layers.get(i).copied() != Some(SliceLayer::Primary) || p[0] <= 0.08 { continue; }
        let rel = math3::sub(p, sh_l);
        let t = math3::dot(rel, arm_ax) / arm_len;
        if (-0.06..=0.32).contains(&t) {
            let lat = math3::dot(rel, arm_out);
            let hang_x = sh_l[0] + lat;
            if lat > 0.0 && hang_x > deltoid_hang_x_max {
                deltoid_hang_x_max = hang_x;
                deltoid_peak_along = (t * arm_len).clamp(0.0, 0.09);
            }
        }
    }
    let bideltoid_mm = 2.0 * deltoid_hang_x_max * 1000.0;
    if bideltoid_mm > 100.0 {
        out.insert("bideltoid_breadth_mm".into(), bideltoid_mm);
        out.insert("bideltoid_over_biacromial".into(), bideltoid_mm / biacromial_mm.max(1.0));
    }

    // Hanging-arm equivalent shoulder circumference at deltoid peak height `sh_l.y - deltoid_peak_along`.
    let sh_ring_y = sh_l[1] - deltoid_peak_along;
    let mut delt_ring: Vec<[f32; 2]> = Vec::new();
    for (i, &p) in pos.iter().enumerate() {
        if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
        let w_al = bone_weight_sum(skin, i, &arm_l_bones);
        let w_ar = bone_weight_sum(skin, i, &arm_r_bones);
        let p_hang = if w_al > 0.25 && p[0] > 0.0 {
            let rel = math3::sub(p, sh_l);
            let along = math3::dot(rel, arm_ax);
            let lat = math3::dot(rel, arm_out);
            [sh_l[0] + lat, sh_l[1] - along, p[2]]
        } else if w_ar > 0.25 && p[0] < 0.0 {
            let rel = math3::sub(p, sh_r);
            let arm_ax_r = [-arm_ax[0], arm_ax[1], arm_ax[2]];
            let arm_out_r = [-cos_t, sin_t, 0.0];
            let along = math3::dot(rel, arm_ax_r);
            let lat = math3::dot(rel, arm_out_r);
            [sh_r[0] - lat, sh_r[1] - along, p[2]]
        } else {
            p
        };
        if (p_hang[1] - sh_ring_y).abs() <= 0.016 {
            delt_ring.push([p_hang[0], p_hang[2]]);
        }
    }
    let sh_circ_mm = convex_hull_perimeter(&delt_ring) * 1000.0;

    // Deltoid cap breadth vs upper-arm shaft breadth just below deltoid insertion (~52..65% along
    // upper arm) + `deltoid_insertion_pct` (where lateral outer profile steps down onto humerus).
    if el_l.is_some() {
        let mut cap_lat_hi = f32::NEG_INFINITY;
        let mut cap_lat_lo = f32::INFINITY;
        let mut cap_fwd_hi = f32::NEG_INFINITY;
        let mut cap_fwd_lo = f32::INFINITY;
        let mut shaft_lat_hi = f32::NEG_INFINITY;
        let mut shaft_lat_lo = f32::INFINITY;
        let mut shaft_fwd_hi = f32::NEG_INFINITY;
        let mut shaft_fwd_lo = f32::INFINITY;
        // 16 lateral profile bins from `t = 0.06` to `t = 0.70` for deltoid insertion detection.
        let mut lat_bins = [f32::NEG_INFINITY; 16];
        for (i, &p) in pos.iter().enumerate() {
            if layers.get(i).copied() != Some(SliceLayer::Primary) || p[0] <= 0.08 { continue; }
            let w_arm = bone_weight_sum(skin, i, &arm_l_bones);
            let rel = math3::sub(p, sh_l);
            let t = math3::dot(rel, arm_ax) / arm_len;
            let lat = math3::dot(rel, arm_out);
            let fwd = math3::dot(rel, arm_fwd);
            if w_arm >= 0.25 && (0.04..=0.26).contains(&t) {
                cap_lat_hi = cap_lat_hi.max(lat);
                cap_lat_lo = cap_lat_lo.min(lat);
                cap_fwd_hi = cap_fwd_hi.max(fwd);
                cap_fwd_lo = cap_fwd_lo.min(fwd);
            }
            if w_arm >= 0.50 && (0.48..=0.64).contains(&t) {
                shaft_lat_hi = shaft_lat_hi.max(lat);
                shaft_lat_lo = shaft_lat_lo.min(lat);
                shaft_fwd_hi = shaft_fwd_hi.max(fwd);
                shaft_fwd_lo = shaft_fwd_lo.min(fwd);
            }
            if w_arm >= 0.25 && (0.06..=0.70).contains(&t) {
                let b = dmath::floor(((t - 0.06) / 0.64) * 16.0).clamp(0.0, 15.0) as usize;
                lat_bins[b] = lat_bins[b].max(lat);
            }
        }
        // Compare effective cross-sectional breadth (mean of lateral & AP breadths so both lateral cap
        // projection and anterior-posterior 3-head deltoid volume are measured honestly).
        let cap_lat = (cap_lat_hi - cap_lat_lo).max(0.0);
        let cap_fwd = (cap_fwd_hi - cap_fwd_lo).max(0.0);
        let shaft_lat = (shaft_lat_hi - shaft_lat_lo).max(0.0);
        let shaft_fwd = (shaft_fwd_hi - shaft_fwd_lo).max(0.0);
        let cap_w = 0.5 * (cap_lat + cap_fwd);
        let shaft_w = 0.5 * (shaft_lat + shaft_fwd);
        if cap_w > 0.03 && shaft_w > 0.03 {
            out.insert("shoulder_cap_over_upper_arm".into(), cap_w / shaft_w);
        }
        // Locate deltoid insertion as minimum lateral radius in `t ∈ [0.34..0.62]` (bins 7..14),
        // reported as % of `acromion -> radiale` (`acromion ≈ 35 mm` above glenohumeral joint).
        let mut min_lat = f32::INFINITY;
        let mut min_bin = 10usize;
        for (b, &val) in lat_bins.iter().enumerate().take(14).skip(7) {
            if val.is_finite() && val < min_lat {
                min_lat = val;
                min_bin = b;
            }
        }
        if min_lat.is_finite() {
            let t_ins = 0.06 + (min_bin as f32 + 0.5) * (0.64 / 16.0);
            let acro_above = 0.035 * cos_t;
            let pct = ((t_ins * arm_len + acro_above) / (arm_len + acro_above)) * 100.0;
            out.insert("deltoid_insertion_pct".into(), pct);
        }
    }

    // Chest breadth, narrowest waist breadth, hip breadth, waist circ & buttock depth (trunk-only!).
    let y_hips = hips.map_or(0.96, |h| h[1]);
    let y_chest = chest.map_or(sh_l[1] - 0.14, |c| c[1]);
    let trunk_slice_width = |y_c: f32, half_h: f32| -> (f32, f32, Vec<[f32; 2]>) {
        let mut x_max = 0.0f32;
        let mut z_min = f32::INFINITY;
        let mut z_max = f32::NEG_INFINITY;
        let mut pts = Vec::new();
        for (i, &p) in pos.iter().enumerate() {
            if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
            if (p[1] - y_c).abs() > half_h { continue; }
            if !trunk_bones.is_empty() && bone_weight_sum(skin, i, &trunk_bones) < 0.50 { continue; }
            x_max = x_max.max(p[0].abs());
            z_min = z_min.min(p[2]);
            z_max = z_max.max(p[2]);
            pts.push([p[0], p[2]]);
        }
        let depth = if z_min.is_finite() { (z_max - z_min).max(0.0) } else { 0.0 };
        (2.0 * x_max * 1000.0, depth * 1000.0, pts)
    };

    let (chest_b, _, _) = trunk_slice_width(y_chest, 0.018);
    if chest_b > 100.0 {
        out.insert("chest_breadth_mm".into(), chest_b);
    }

    // Scan from hips + 4 cm up to chest - 6 cm in 1 cm steps for narrowest waist.
    let mut waist_min = f32::INFINITY;
    let mut waist_pts: Vec<[f32; 2]> = Vec::new();
    let y0 = y_hips + 0.04;
    let y1 = (y_chest - 0.05).max(y0 + 0.04);
    for step in 0..=16 {
        let y = y0 + (y1 - y0) * (step as f32 / 16.0);
        let (w, _, pts) = trunk_slice_width(y, 0.012);
        if w > 120.0 && w < waist_min {
            waist_min = w;
            waist_pts = pts;
        }
    }
    if waist_min.is_finite() {
        out.insert("waist_min_breadth_mm".into(), waist_min);
        if chest_b > 100.0 {
            out.insert("waist_min_over_chest_breadth".into(), waist_min / chest_b);
        }
        let w_circ_mm = convex_hull_perimeter(&waist_pts) * 1000.0;
        if sh_circ_mm > 200.0 && w_circ_mm > 200.0 {
            out.insert("shoulder_to_waist_circumference".into(), sh_circ_mm / w_circ_mm);
        }
    }

    // Hip breadth & buttock depth across `[y_hips - 0.13 .. y_hips + 0.02]` (include thigh upper hip).
    let hip_bones: Vec<u16> = ["hips", "pelvis", "thigh_l", "thigh_r"]
        .iter()
        .filter_map(|n| skel.find(n).map(|i| i as u16))
        .collect();
    let mut hip_b_max = 0.0f32;
    let mut butt_d_max = 0.0f32;
    for step in 0..=10 {
        let y = (y_hips - 0.13) + 0.15 * (step as f32 / 10.0);
        let (mut xm, mut zlo, mut zhi) = (0.0f32, f32::INFINITY, f32::NEG_INFINITY);
        for (i, &p) in pos.iter().enumerate() {
            if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
            if (p[1] - y).abs() > 0.012 { continue; }
            if !hip_bones.is_empty() && bone_weight_sum(skin, i, &hip_bones) < 0.50 { continue; }
            xm = xm.max(p[0].abs());
            zlo = zlo.min(p[2]);
            zhi = zhi.max(p[2]);
        }
        hip_b_max = hip_b_max.max(2.0 * xm * 1000.0);
        if zlo.is_finite() {
            butt_d_max = butt_d_max.max((zhi - zlo) * 1000.0);
        }
    }
    if hip_b_max > 150.0 {
        out.insert("hip_breadth_mm".into(), hip_b_max);
        if bideltoid_mm > 100.0 {
            out.insert("hip_over_bideltoid".into(), hip_b_max / bideltoid_mm);
        }
    }
    if butt_d_max > 80.0 {
        out.insert("buttock_depth_mm".into(), butt_d_max);
    }
}

/// Fix 5: ANSUR II, Buryanov & Kotiuk (2010), and Greiner (1991) hand calipers (left hand rest).
fn extract_hand_calipers(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    _posed_pos: &[[f32; 3]],
    layers: &[SliceLayer],
    out: &mut BTreeMap<String, f32>,
) {
    let Some(skel) = &asset.skeleton else { return };
    let Some(wrist) = joint_world(skel, &["hand_l", "wrist_l"]) else { return };
    let Some(mid1) = joint_world(skel, &["middle_1_l", "finger_middle_1_l"]) else { return };
    let Some(mid2) = joint_world(skel, &["middle_2_l", "finger_middle_2_l"]) else { return };
    let Some(mid3) = joint_world(skel, &["middle_3_l", "finger_middle_3_l"]) else { return };

    let hand_ax = math3::normalize(math3::sub(mid1, wrist));
    if math3::length(hand_ax) < 0.5 { return; }
    let palm_len_mm = math3::dot(math3::sub(mid1, wrist), hand_ax) * 1000.0;
    out.insert("palm_length_mm".into(), palm_len_mm);

    // Find hand vertices (left hand & fingers; palm breadth excludes thumb so thumb spread never inflates it).
    let hand_bones: Vec<u16> = skel
        .joints
        .iter()
        .enumerate()
        .filter(|(_, j)| {
            j.name.ends_with("_l")
                && (j.name.starts_with("hand")
                    || j.name.starts_with("index")
                    || j.name.starts_with("middle")
                    || j.name.starts_with("ring")
                    || j.name.starts_with("pinky")
                    || j.name.starts_with("little"))
        })
        .map(|(i, _)| i as u16)
        .collect();
    let palm_bone: Vec<u16> = skel.find("hand_l").into_iter().map(|i| i as u16).collect();
    let skin = asset.geometry.skin.as_ref();
    if !hand_bones.is_empty() {
        let mut max_along = 0.0f32;
        let idx1 = joint_world(skel, &["index_1_l"]).unwrap_or(mid1);
        let pnk1 = joint_world(skel, &["pinky_1_l", "little_1_l"]).unwrap_or(mid1);
        let across = math3::normalize(math3::sub(idx1, pnk1));
        let mut acr_lo = f32::INFINITY;
        let mut acr_hi = f32::NEG_INFINITY;
        for (i, &p) in rest_pos.iter().enumerate() {
            if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
            if bone_weight_sum(skin, i, &hand_bones) < 0.45 { continue; }
            let d = math3::sub(p, wrist);
            let along = math3::dot(d, hand_ax);
            max_along = max_along.max(along);
            if !palm_bone.is_empty()
                && bone_weight_sum(skin, i, &palm_bone) >= 0.40
                && (along - palm_len_mm * 0.001).abs() <= 0.014
                && math3::length(across) > 0.5
            {
                let a = math3::dot(d, across);
                acr_lo = acr_lo.min(a);
                acr_hi = acr_hi.max(a);
            }
        }
        if max_along > 0.10 {
            out.insert("hand_length_mm".into(), max_along * 1000.0);
        }
        if acr_lo.is_finite() {
            out.insert("hand_breadth_mm".into(), (acr_hi - acr_lo) * 1000.0);
        }
    }

    // Per-finger chain length from MCP to fingertip + 2D:4D ratio + Buryanov phalanx ratio error
    // + Greiner 1991 PIP/DIP joint breadths & knuckle-over-shaft flare ratio.
    let fingers = [
        ("index", ["index_1_l", "index_2_l", "index_3_l"], [1.414f32, 2.515]),
        ("middle", ["middle_1_l", "middle_2_l", "middle_3_l"], [1.513, 2.565]),
        ("ring", ["ring_1_l", "ring_2_l", "ring_3_l"], [1.483, 2.391]),
        ("little", ["pinky_1_l", "pinky_2_l", "pinky_3_l"], [1.135, 2.051]),
    ];
    let idx1 = joint_world(skel, &["index_1_l"]).unwrap_or(mid1);
    let pnk1 = joint_world(skel, &["pinky_1_l", "little_1_l"]).unwrap_or(mid1);
    let hand_across = math3::normalize(math3::sub(idx1, pnk1));
    let mut flens = [0.0f32; 4];
    let mut max_ratio_err_pct = 0.0f32;
    let mut kn_ratio_sum = 0.0f32;
    let mut kn_ratio_n = 0u32;
    let _ = (mid2, mid3);

    // Helper: measure transverse finger breadth along `u_dir` at point `center` along axis `ax`.
    let slice_width_along = |center: [f32; 3], ax: [f32; 3], u_dir: [f32; 3], bone_ids: &[u16], half_l: f32| -> Option<f32> {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for (i, &p) in rest_pos.iter().enumerate() {
            if layers.get(i).copied() != Some(SliceLayer::Primary) { continue; }
            if bone_weight_sum(skin, i, bone_ids) < 0.45 { continue; }
            let d = math3::sub(p, center);
            if math3::dot(d, ax).abs() > half_l { continue; }
            let u = math3::dot(d, u_dir);
            lo = lo.min(u);
            hi = hi.max(u);
        }
        if lo.is_finite() && hi > lo { Some((hi - lo) * 1000.0) } else { None }
    };

    for (fi, (label, names, tgt_mp)) in fingers.iter().enumerate() {
        let (Some(p1), Some(p2), Some(p3)) = (
            joint_world(skel, &[names[0]]),
            joint_world(skel, &[names[1]]),
            joint_world(skel, &[names[2]]),
        ) else { continue };
        let l_prox = math3::length(math3::sub(p2, p1));
        let l_med = math3::length(math3::sub(p3, p2));
        // Estimate distal tip length from vertices weighted to distal bone along `p3 - p2` axis.
        let dist_ax = math3::normalize(math3::sub(p3, p2));
        let mut l_dist = l_med * 0.72;
        if let Some(d_id) = skel.find(names[2]).map(|i| i as u16) {
            let mut max_d = 0.0f32;
            for (i, &p) in rest_pos.iter().enumerate() {
                if bone_weight_sum(skin, i, &[d_id]) >= 0.50 {
                    max_d = max_d.max(math3::dot(math3::sub(p, p3), dist_ax));
                }
            }
            if max_d > 0.008 { l_dist = max_d; }
        }
        let total_mm = (l_prox + l_med + l_dist) * 1000.0;
        flens[fi] = total_mm;
        out.insert(format!("finger_length_{label}_mm"), total_mm);
        if l_dist > 0.005 {
            let r_m = l_med / l_dist;
            let r_p = l_prox / l_dist;
            let em = ((r_m - tgt_mp[0]) / tgt_mp[0]).abs() * 100.0;
            let ep = ((r_p - tgt_mp[1]) / tgt_mp[1]).abs() * 100.0;
            max_ratio_err_pct = max_ratio_err_pct.max(em).max(ep);
        }

        // Measure PIP & DIP joint breadths and mid-shaft breadths perpendicular to finger axis.
        let f_ids: Vec<u16> = names.iter().filter_map(|n| skel.find(n).map(|i| i as u16)).collect();
        let ax0 = math3::normalize(math3::sub(p2, p1));
        let u0 = math3::normalize(math3::sub(hand_across, math3::scale(ax0, math3::dot(hand_across, ax0))));
        if let Some(pip_b) = slice_width_along(p2, ax0, u0, &f_ids, 0.0035) {
            out.insert(format!("joint_breadth_{label}_pip_mm"), pip_b);
            let mid0 = math3::scale(math3::add(p1, p2), 0.5);
            if let Some(sh_b) = slice_width_along(mid0, ax0, u0, &f_ids, 0.0035) {
                if sh_b > 5.0 {
                    kn_ratio_sum += pip_b / sh_b;
                    kn_ratio_n += 1;
                }
            }
        }
        let ax1 = math3::normalize(math3::sub(p3, p2));
        let u1 = math3::normalize(math3::sub(hand_across, math3::scale(ax1, math3::dot(hand_across, ax1))));
        if let Some(dip_b) = slice_width_along(p3, ax1, u1, &f_ids, 0.0030) {
            out.insert(format!("joint_breadth_{label}_dip_mm"), dip_b);
        }
    }

    // Thumb IP breadth & Buryanov proximal/distal ratio (`target ≈ 1.5 ± 10%`).
    if let (Some(t1), Some(t2), Some(t3)) = (
        joint_world(skel, &["thumb_1_l"]),
        joint_world(skel, &["thumb_2_l"]),
        joint_world(skel, &["thumb_3_l"]),
    ) {
        let t_prox = math3::length(math3::sub(t3, t2));
        let t_ax = math3::normalize(math3::sub(t3, t2));
        let mut t_dist = t_prox / 1.46;
        if let Some(tid) = skel.find("thumb_3_l").map(|i| i as u16) {
            let mut md = 0.0f32;
            for (i, &p) in rest_pos.iter().enumerate() {
                if bone_weight_sum(skin, i, &[tid]) >= 0.50 {
                    md = md.max(math3::dot(math3::sub(p, t3), t_ax));
                }
            }
            if md > 0.008 { t_dist = md; }
        }
        if t_dist > 0.005 {
            let r_t = t_prox / t_dist;
            out.insert("thumb_prox_over_dist".into(), r_t);
            let et = ((r_t - 1.457) / 1.457).abs() * 100.0;
            max_ratio_err_pct = max_ratio_err_pct.max(et);
        }
        let t_ids: Vec<u16> = ["thumb_1_l", "thumb_2_l", "thumb_3_l"]
            .iter()
            .filter_map(|n| skel.find(n).map(|i| i as u16))
            .collect();
        let palm_n = math3::normalize(math3::cross(hand_ax, hand_across));
        let tu = math3::normalize(math3::cross(t_ax, palm_n));
        if let Some(tip_b) = slice_width_along(t3, t_ax, tu, &t_ids, 0.0040) {
            out.insert("joint_breadth_thumb_ip_mm".into(), tip_b);
        }
        let _ = t1;
    }

    if flens[0] > 30.0 && flens[2] > 30.0 {
        out.insert("digit_ratio_2d4d".into(), flens[0] / flens[2]);
    }
    if max_ratio_err_pct > 0.0 {
        out.insert("phalanx_ratio_err_max_pct".into(), max_ratio_err_pct);
    }
    if kn_ratio_n > 0 {
        out.insert("knuckle_over_shaft_ratio".into(), kn_ratio_sum / kn_ratio_n as f32);
    }
}

/// Fix 6: Hair shell thickness (top & side) and glabella-to-hairline height + temple asymmetry.
fn extract_hair_calipers(
    rest_pos: &[[f32; 3]],
    layers: &[SliceLayer],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let Some(&glab) = lm.get("head.face.glabella") else { return };
    let mut scalp_top_y = f32::NEG_INFINITY;
    let mut hair_top_y = f32::NEG_INFINITY;
    let mut scalp_side_x = 0.0f32;
    let mut hair_side_x = 0.0f32;
    let mut hl_mid_p: Option<[f32; 3]> = None;
    let mut hl_l_y = f32::INFINITY;
    let mut hl_r_y = f32::INFINITY;

    for (i, &p) in rest_pos.iter().enumerate() {
        let Some(&layer) = layers.get(i) else { continue };
        if p[1] < glab[1] { continue; }
        match layer {
            SliceLayer::Primary => {
                scalp_top_y = scalp_top_y.max(p[1]);
                if p[1] >= glab[1] + 0.020 && p[1] <= glab[1] + 0.080 && p[2] < glab[2] - 0.020 {
                    scalp_side_x = scalp_side_x.max(p[0].abs());
                }
            }
            SliceLayer::Hair => {
                hair_top_y = hair_top_y.max(p[1]);
                if p[1] >= glab[1] + 0.020 && p[1] <= glab[1] + 0.080 && p[2] < glab[2] - 0.020 {
                    hair_side_x = hair_side_x.max(p[0].abs());
                }
                if p[2] > glab[2] - 0.045 && p[1] > glab[1] + 0.044 {
                    if p[0].abs() <= 0.014 {
                        if hl_mid_p.is_none_or(|cur| p[1] < cur[1]) {
                            hl_mid_p = Some(p);
                        }
                    } else if p[0] >= 0.032 && p[0] <= 0.058 {
                        hl_l_y = hl_l_y.min(p[1]);
                    } else if p[0] <= -0.032 && p[0] >= -0.058 {
                        hl_r_y = hl_r_y.min(p[1]);
                    }
                }
            }
            _ => {}
        }
    }
    if scalp_top_y.is_finite() && hair_top_y.is_finite() {
        out.insert("hair_shell_thickness_top_mm".into(), (hair_top_y - scalp_top_y).max(0.0) * 1000.0);
    }
    if scalp_side_x > 0.04 && hair_side_x > 0.04 {
        out.insert("hair_shell_thickness_side_mm".into(), (hair_side_x - scalp_side_x).max(0.0) * 1000.0);
    }
    // Mid-frontal glabella-to-hairline surface caliper distance along the sloping forehead
    // (clinical anthropometry measures glabella -> trichion directly with calipers/tape).
    if let Some(mp) = hl_mid_p {
        out.insert("hairline_height_mm".into(), math3::length(math3::sub(mp, glab)) * 1000.0);
    }
    if hl_l_y.is_finite() && hl_r_y.is_finite() {
        out.insert("hairline_asymmetry_mm".into(), (hl_l_y - hl_r_y).abs() * 1000.0);
    }
}

/// 2D Andrew's monotone-chain convex hull perimeter (deterministic tape-measure circumference).
fn convex_hull_perimeter(pts: &[[f32; 2]]) -> f32 {
    if pts.len() < 3 { return 0.0; }
    let mut s = pts.to_vec();
    s.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    let cross2 = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<[f32; 2]> = Vec::new();
    for &p in &s {
        while lower.len() >= 2 && cross2(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<[f32; 2]> = Vec::new();
    for &p in s.iter().rev() {
        while upper.len() >= 2 && cross2(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    if lower.len() < 3 { return 0.0; }
    let mut perim = 0.0f32;
    for i in 0..lower.len() {
        let a = lower[i];
        let b = lower[(i + 1) % lower.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        perim += (dx * dx + dy * dy).sqrt();
    }
    perim
}
