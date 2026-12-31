//! Dense 3D anatomical surface-plane, matched-slice chord-deviation, signed normal hair
//! clearance, anterior temple coverage, CC0 MakeHuman traced-trunk RMS error, and true posed
//! expression dental-arch wrap diagnostics (`diagnostic_anatomy3d`).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap` only, `#![forbid(unsafe_code)]`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, SkeletonIR, SkinWeightsIR};
use specula_core::dmath;
use specula_model::homo::vestigium::{self, truncus_data};
use specula_model::math3;

use crate::passes::diagnostic_slice::{classify_submesh_layer, SliceLayer};

/// Computes dense 3D face-plane chord deviations, signed hair-to-skin clearance, pre-auricular
/// temple coverage, posed dental-arch wrap & teeth exposure, posterior back relief, and CC0
/// MakeHuman traced-trunk RMS error on `posed_pos`. Returns a list of any expected sensors that
/// failed to fire (zero silent blind spots).
pub fn extract_anatomy3d_calipers(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    posed_pos: &[[f32; 3]],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) -> Vec<String> {
    let mut missing = Vec::new();
    let nv = posed_pos.len();
    if nv == 0 {
        missing.push("empty_mesh".into());
        return missing;
    }
    let layers = classify_vertices(asset, nv);
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let rest_nrms = compute_vertex_normals(rest_pos, tris);

    extract_face_3d_planes(asset, posed_pos, tris, &layers, lm, out);
    extract_hair_boundary_audit(asset, rest_pos, &rest_nrms, &layers, lm, out);
    extract_expression_dental_wrap(asset, posed_pos, &layers, lm, out);
    extract_back_3d_relief(asset, rest_pos, tris, &layers, out);
    extract_traced_trunk_error(asset, rest_pos, &layers, out);

    // Explicitly flag any core sensor that failed to emit on a human skeleton/head asset.
    if lm.contains_key("head.face.glabella") {
        for key in [
            "orbital_socket_depth_mm",
            "temporal_fossa_recess_mm",
            "zygomatic_arch_step_mm",
            "nasal_alar_crease_depth_mm",
            "brow_signed_clear_mm",
            "temple_bare_coverage_pct",
        ] {
            if !out.contains_key(key) {
                missing.push(key.to_owned());
            }
        }
    }
    if asset.skeleton.as_ref().is_some_and(|s| s.find("pelvis").is_some()) {
        for key in ["back_edge_median_mm", "trunk_ref_rms_mm", "trunk_back_ref_rms_mm"] {
            if !out.contains_key(key) {
                missing.push(key.to_owned());
            }
        }
    }
    missing
}

/// Computes per-vertex surface normal angle deviation (degrees, `0..180`) against `reference`.
pub fn compute_normal_error_deg(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    reference: Option<&AssetIR>,
    focus_box: Option<([f32; 3], [f32; 3])>,
) -> Vec<f32> {
    let nv = posed_pos.len();
    let mut out = vec![0.0f32; nv];
    let Some(ref_ir) = reference else {
        return out;
    };
    let ref_pos = &ref_ir.geometry.positions;
    let ref_nrm = &ref_ir.geometry.normals;
    if ref_pos.is_empty() || ref_nrm.len() != ref_pos.len() {
        return out;
    }
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;
    let nrms = compute_vertex_normals(posed_pos, tris);
    let stride = (ref_pos.len() / 6000).max(1);
    for i in 0..nv {
        let p = posed_pos[i];
        if let Some((lo, hi)) = focus_box {
            if p[0] < lo[0] || p[0] > hi[0] || p[1] < lo[1] || p[1] > hi[1] || p[2] < lo[2] || p[2] > hi[2] {
                continue;
            }
        }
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
            let dot = math3::dot(nrms[i], math3::normalize(ref_nrm[best_k])).clamp(-1.0, 1.0);
            out[i] = dmath::acos(dot) * (180.0 / core::f32::consts::PI);
        }
    }
    out
}

/// Matched-slice chord-deviation 3D facial plane metrology (eliminates box curvature inflation).
fn extract_face_3d_planes(
    asset: &AssetIR,
    pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    layers: &[SliceLayer],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let Some(&glab) = lm.get("head.face.glabella") else { return };
    let eye_c = lm.get("head.eye_l.center").or_else(|| lm.get("head.eye_l.pupil")).copied();
    let eye_out = lm.get("head.eye_l.outer").copied();
    let trag = lm.get("head.face.tragion_l").copied();
    let cheek = lm.get("head.cheek_l.apex").copied();
    let ala = lm.get("head.nose.ala_l").or_else(|| lm.get("head.nose.wing_l")).copied();

    // 1. Orbital socket depth & brow overhang at matched pupil X (`|x - ec.x| <= 6.0 mm`, zero lateral curve lie).
    //    Anchor roof (`y_up + 3..13 mm`) and supraorbital ridge (`y_up + 13..28 mm`) to `head.eye_l.upper`
    //    (matching Sight Next G2 `anatomy_gates.rs`) while clamping `p[2] > ec[2] - 0.008` so internal
    //    conjunctival fornix vertices behind the upper lid never inflate the socket depth.
    if let Some(ec) = eye_c {
        let y_up = lm.get("head.eye_l.upper").map_or(ec[1] + 0.0052, |p| p[1]);
        let mut brow_z = f32::NEG_INFINITY;
        let mut roof_z = f32::INFINITY;
        for (i, &p) in pos.iter().enumerate() {
            if layers[i] != SliceLayer::Primary { continue; }
            if (p[0] - ec[0]).abs() <= 0.0060 && p[2] > ec[2] - 0.008 {
                if p[1] >= y_up + 0.013 && p[1] <= y_up + 0.028 {
                    brow_z = brow_z.max(p[2]);
                }
                if p[1] >= y_up + 0.003 && p[1] <= y_up + 0.013 {
                    roof_z = roof_z.min(p[2]);
                }
            }
        }
        if brow_z.is_finite() && roof_z.is_finite() {
            out.insert("orbital_socket_depth_mm".into(), (brow_z - roof_z).max(0.0) * 1000.0);
        }
        let mut cornea_z = ec[2] + 0.012;
        for sm in &asset.geometry.submeshes {
            if sm.name.to_ascii_lowercase().contains("eye") {
                let s = sm.first_index as usize;
                let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
                for &vi in &asset.geometry.indices[s..e] {
                    if let Some(&p) = pos.get(vi as usize) {
                        if p[0] > 0.0 {
                            cornea_z = cornea_z.max(p[2]);
                        }
                    }
                }
            }
        }
        if brow_z.is_finite() {
            out.insert("brow_overhang_over_cornea_mm".into(), (brow_z - cornea_z) * 1000.0);
        }
    }

    // 2. Temporal fossa concavity: true signed chord dip on axial slice `y = glab.y + 18 mm`
    //    between lateral orbital rim (`eo.z`) and parietal boss (`trag.z`).
    if let (Some(eo), Some(tr)) = (eye_out, trag) {
        let y_sl = glab[1] + 0.018;
        let mut x_front = 0.0f32;
        let mut x_back = 0.0f32;
        let mut mid_x_max = 0.0f32;
        let z_mid = 0.5 * (eo[2] + tr[2]);
        for (i, &p) in pos.iter().enumerate() {
            if layers[i] != SliceLayer::Primary || p[0] <= 0.035 { continue; }
            if (p[1] - y_sl).abs() > 0.007 { continue; }
            if (p[2] - (eo[2] - 0.004)).abs() <= 0.009 {
                x_front = x_front.max(p[0]);
            }
            if (p[2] - (tr[2] + 0.004)).abs() <= 0.012 {
                x_back = x_back.max(p[0]);
            }
            if (p[2] - z_mid).abs() <= 0.009 {
                mid_x_max = mid_x_max.max(p[0]);
            }
        }
        if x_front > 0.04 && x_back > 0.04 && mid_x_max > 0.04 {
            let chord_x = 0.5 * (x_front + x_back);
            // Positive = true concave temporal fossa; negative = convex ballooned temple!
            out.insert("temporal_fossa_recess_mm".into(), (chord_x - mid_x_max) * 1000.0);
        }
    }

    // 3. Zygomatic-to-submalar step at matched Z (`|z - (cheek.z - 12 mm)| <= 8 mm`).
    if let Some(ch) = cheek {
        let z_ref = ch[2] - 0.012;
        let mut zyg_x = 0.0f32;
        let mut sub_x = 0.0f32;
        for (i, &p) in pos.iter().enumerate() {
            if layers[i] != SliceLayer::Primary || p[0] <= 0.035 { continue; }
            if (p[2] - z_ref).abs() > 0.008 { continue; }
            if (p[1] - ch[1]).abs() <= 0.008 {
                zyg_x = zyg_x.max(p[0]);
            }
            if (p[1] - (ch[1] - 0.025)).abs() <= 0.008 {
                sub_x = sub_x.max(p[0]);
            }
        }
        if zyg_x > 0.04 && sub_x > 0.04 {
            out.insert("zygomatic_arch_step_mm".into(), (zyg_x - sub_x) * 1000.0);
        }
    }

    // 4. Nasal alar crease depth at matched Y (`|y - ala.y| <= 4 mm`): wing peak Z vs groove Z 3..8 mm lateral.
    if let Some(al) = ala {
        let mut wing_z = f32::NEG_INFINITY;
        let mut groove_z = f32::INFINITY;
        for (i, &p) in pos.iter().enumerate() {
            if layers[i] != SliceLayer::Primary { continue; }
            if (p[1] - al[1]).abs() <= 0.004 && p[2] > al[2] - 0.015 {
                if p[0] >= al[0] - 0.004 && p[0] <= al[0] + 0.002 {
                    wing_z = wing_z.max(p[2]);
                }
                if p[0] >= al[0] + 0.003 && p[0] <= al[0] + 0.008 {
                    groove_z = groove_z.min(p[2]);
                }
            }
        }
        if wing_z.is_finite() && groove_z.is_finite() {
            out.insert("nasal_alar_crease_depth_mm".into(), (wing_z - groove_z).max(0.0) * 1000.0);
        }
    }

    // 5. Front-face edge resolution & dihedral normal contrast (p90 deg).
    let mut face_edges = Vec::new();
    let mut face_tri_nrm: Vec<(usize, [f32; 3])> = Vec::new();
    for (ti, &t) in tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= pos.len() || b >= pos.len() || c >= pos.len() { continue; }
        if layers[a] != SliceLayer::Primary || layers[b] != SliceLayer::Primary || layers[c] != SliceLayer::Primary {
            continue;
        }
        let cent = math3::scale(math3::add(math3::add(pos[a], pos[b]), pos[c]), 1.0 / 3.0);
        if cent[0].abs() <= 0.078 && cent[1] >= glab[1] - 0.125 && cent[1] <= glab[1] + 0.035 && cent[2] >= glab[2] - 0.060 {
            face_edges.push(math3::length(math3::sub(pos[a], pos[b])) * 1000.0);
            face_edges.push(math3::length(math3::sub(pos[b], pos[c])) * 1000.0);
            face_edges.push(math3::length(math3::sub(pos[c], pos[a])) * 1000.0);
            let n = math3::normalize(math3::cross(math3::sub(pos[b], pos[a]), math3::sub(pos[c], pos[a])));
            face_tri_nrm.push((ti, n));
        }
    }
    if !face_edges.is_empty() {
        face_edges.sort_by(|a, b| a.total_cmp(b));
        out.insert("face_edge_median_mm".into(), percentile(&face_edges, 0.50));
    }
    if face_tri_nrm.len() >= 8 {
        let mut edge_to_nrm: BTreeMap<(u32, u32), [f32; 3]> = BTreeMap::new();
        let mut dihedrals = Vec::new();
        for &(ti, n) in &face_tri_nrm {
            let t = tris[ti];
            for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let key = if u < v { (u, v) } else { (v, u) };
                if let Some(&prev) = edge_to_nrm.get(&key) {
                    let ang = dmath::acos(math3::dot(prev, n).clamp(-1.0, 1.0)) * (180.0 / core::f32::consts::PI);
                    dihedrals.push(ang);
                } else {
                    edge_to_nrm.insert(key, n);
                }
            }
        }
        if !dihedrals.is_empty() {
            dihedrals.sort_by(|a, b| a.total_cmp(b));
            out.insert("face_normal_contrast_deg".into(), percentile(&dihedrals, 0.90));
        }
    }
}

/// Signed normal hair-to-skin clearance (detects BOTH buried poke-through `< 0 mm` and floating
/// `> 3 mm`) + true anterior pre-auricular bare-temple coverage percentage.
fn extract_hair_boundary_audit(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    rest_nrms: &[[f32; 3]],
    layers: &[SliceLayer],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let Some(&glab) = lm.get("head.face.glabella") else { return };
    let ul = lm.get("head.mouth.upper_mid").copied();
    let ear_f = lm.get("head.ear_l.front").or_else(|| lm.get("head.face.tragion_l")).copied();
    let ear_t = lm.get("head.ear_l.top").copied();
    let ear_b = lm.get("head.ear_l.bottom").copied();
    let brow_in = lm.get("head.brow_l.inner").copied();
    let brow_out = lm.get("head.brow_l.outer").copied();

    let mut is_opaque_hair_cap = vec![false; rest_pos.len()];
    let mut is_brow_vert = vec![false; rest_pos.len()];
    let mut is_beard_vert = vec![false; rest_pos.len()];
    let mut is_scalp_hair = vec![false; rest_pos.len()];
    let mut is_any_hair = vec![false; rest_pos.len()];
    for sm in &asset.geometry.submeshes {
        let name = sm.name.to_ascii_lowercase();
        let mat = asset
            .materials
            .get(sm.material_index)
            .map_or("", |m| m.name.as_str())
            .to_ascii_lowercase();
        let is_card = name.contains("card") || name.contains("fringe") || mat.contains("card");
        let is_brow = name.contains("brow");
        let is_beard = name.contains("beard") || name.contains("mustache") || name.contains("stubble");
        let is_hair = is_brow || is_beard || name.contains("hair") || name.contains("cap") || mat.contains("hair");
        let s = sm.first_index as usize;
        let e = (s + sm.index_count as usize).min(asset.geometry.indices.len());
        for &vi in &asset.geometry.indices[s..e] {
            let v = vi as usize;
            if v >= rest_pos.len() { continue; }
            if is_hair { is_any_hair[v] = true; }
            if is_brow { is_brow_vert[v] = true; }
            if is_beard { is_beard_vert[v] = true; }
            if is_hair && !is_brow && !is_beard { is_scalp_hair[v] = true; }
            if is_hair && !is_card && !is_brow {
                is_opaque_hair_cap[v] = true;
            }
        }
    }

    let skin_face: Vec<([f32; 3], [f32; 3])> = rest_pos
        .iter()
        .enumerate()
        .filter(|(i, p)| layers[*i] == SliceLayer::Primary && p[1] >= glab[1] - 0.16 && p[1] <= glab[1] + 0.12)
        .map(|(i, &p)| (p, rest_nrms[i]))
        .collect();
    if skin_face.is_empty() {
        return;
    }

    // 1. Opaque mustache & cheek cap protrusion + signed mustache card clearance/buried %.
    if let Some(u) = ul {
        let mut max_prot = 0.0f32;
        let mut max_cheek_prot = 0.0f32;
        let mut must_sum = 0.0f32;
        let mut must_buried = 0u32;
        let mut must_n = 0u32;
        for (i, &p) in rest_pos.iter().enumerate() {
            if p[0].abs() <= 0.032 && p[1] >= u[1] - 0.004 && p[1] <= u[1] + 0.017 && p[2] > u[2] - 0.020 {
                let sc = signed_skin_clear_mm(p, &skin_face);
                if is_opaque_hair_cap[i] {
                    max_prot = max_prot.max(sc.max(0.0));
                } else if is_beard_vert[i] {
                    must_sum += sc;
                    if sc < -0.2 { must_buried += 1; }
                    must_n += 1;
                }
            }
            if is_opaque_hair_cap[i]
                && is_beard_vert[i]
                && p[0].abs() >= 0.042
                && p[0].abs() <= 0.078
                && p[1] >= u[1] - 0.012
                && p[1] <= u[1] + 0.018
                && p[2] > u[2] - 0.055
            {
                max_cheek_prot = max_cheek_prot.max(signed_skin_clear_mm(p, &skin_face).max(0.0));
            }
        }
        out.insert("mustache_opaque_shell_protrusion_mm".into(), max_prot);
        out.insert("beard_cheek_opaque_protrusion_mm".into(), max_cheek_prot);
        if must_n > 0 {
            out.insert("mustache_signed_clear_mm".into(), must_sum / must_n as f32);
            out.insert("mustache_buried_pct".into(), (must_buried as f32 / must_n as f32) * 100.0);
        }
    }

    // 2. Signed brow clearance & buried poke-through % (immediately catches brow skin clipping!).
    if let (Some(bi), Some(bo)) = (brow_in, brow_out) {
        let y_lo = bi[1].min(bo[1]) - 0.012;
        let y_hi = bi[1].max(bo[1]) + 0.014;
        let mut sum_s = 0.0f32;
        let mut sum_abs = 0.0f32;
        let mut buried = 0u32;
        let mut cnt = 0u32;
        for (i, &p) in rest_pos.iter().enumerate() {
            let is_b = is_brow_vert[i]
                || (layers[i] == SliceLayer::Hair
                    && p[0].abs() <= bo[0].abs() + 0.010
                    && p[1] >= y_lo
                    && p[1] <= y_hi
                    && p[2] >= glab[2] - 0.035);
            if is_b {
                let sc = signed_skin_clear_mm(p, &skin_face);
                sum_s += sc;
                sum_abs += sc.abs();
                if sc < -0.2 { buried += 1; }
                cnt += 1;
            }
        }
        if cnt > 0 {
            out.insert("brow_signed_clear_mm".into(), sum_s / cnt as f32);
            out.insert("brow_buried_pct".into(), (buried as f32 / cnt as f32) * 100.0);
            out.insert("brow_seat_gap_mm".into(), sum_abs / cnt as f32);
        }
    }

    // 3. True pre-auricular anterior temple bare-skin coverage % (strictly ahead of the ear,
    //    NOT behind-ear nape hair!).
    if let Some(ef) = ear_f {
        let y_mid = ear_t.zip(ear_b).map_or(ef[1], |(t, b)| 0.5 * (t[1] + b[1]));
        let y_top = ear_t.map_or(ef[1] + 0.030, |t| t[1] + 0.008);
        let side_hair: Vec<[f32; 3]> = rest_pos
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                is_any_hair[*i]
                    && p[0] > 0.048
                    && p[2] >= ef[2] - 0.002
                    && p[2] <= ef[2] + 0.034
                    && p[1] >= y_mid - 0.015
                    && p[1] <= y_top + 0.025
            })
            .map(|(_, &p)| p)
            .collect();
        let mut total_skin = 0u32;
        let mut bare_skin = 0u32;
        for &(sp, _) in &skin_face {
            if sp[0] > 0.052
                && sp[2] >= ef[2] + 0.003
                && sp[2] <= ef[2] + 0.024
                && sp[1] >= y_mid
                && sp[1] <= y_top
            {
                total_skin += 1;
                let covered = side_hair.iter().any(|&hp| {
                    let d = math3::sub(hp, sp);
                    math3::dot(d, d) <= 0.0075 * 0.0075
                });
                if !covered {
                    bare_skin += 1;
                }
            }
        }
        if total_skin > 0 {
            out.insert("temple_bare_coverage_pct".into(), (bare_skin as f32 / total_skin as f32) * 100.0);
        }
    }
}

/// True posed expression dental-arch wrap & upper/lower teeth exposure check (never uses rest-pose
/// `lm` Y-coords for posed mouth opening!).
fn extract_expression_dental_wrap(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    layers: &[SliceLayer],
    lm: &BTreeMap<String, [f32; 3]>,
    out: &mut BTreeMap<String, f32>,
) {
    let Some(&ul_rest) = lm.get("head.mouth.upper_mid") else { return };
    let Some(skel) = &asset.skeleton else { return };
    let head_j = skel.find("head").map(|i| i as u16);
    let jaw_j = skel.find("jaw").map(|i| i as u16);

    // Collect anterior upper & lower teeth vertices (separated by head vs jaw bone skinning).
    let mut oral_front_z = f32::NEG_INFINITY;
    let mut oral_pts: Vec<(usize, [f32; 3])> = Vec::new();
    for (i, &p) in posed_pos.iter().enumerate() {
        if layers[i] == SliceLayer::Oral && p[0].abs() <= 0.018 && p[2] > ul_rest[2] - 0.045 {
            oral_front_z = oral_front_z.max(p[2]);
            oral_pts.push((i, p));
        }
    }
    if !oral_front_z.is_finite() {
        return;
    }

    let mut up_y_lo = f32::INFINITY;
    let mut up_y_hi = f32::NEG_INFINITY;
    let mut up_z_max = f32::NEG_INFINITY;
    let mut lo_y_lo = f32::INFINITY;
    let mut lo_y_hi = f32::NEG_INFINITY;
    for &(vi, p) in &oral_pts {
        if p[2] < oral_front_z - 0.012 { continue; }
        let (wh, wj) = match &asset.geometry.skin {
            Some(SkinWeightsIR::Four { joints, weights }) if vi < joints.len() => (
                head_j.map_or(0.0, |hj| (0..4).filter(|&k| joints[vi][k] == hj).map(|k| weights[vi][k]).sum()),
                jaw_j.map_or(0.0, |jj| (0..4).filter(|&k| joints[vi][k] == jj).map(|k| weights[vi][k]).sum()),
            ),
            _ => (0.0, 0.0),
        };
        if wh >= 0.80 {
            up_y_lo = up_y_lo.min(p[1]);
            up_y_hi = up_y_hi.max(p[1]);
            up_z_max = up_z_max.max(p[2]);
        } else if wj >= 0.80 {
            lo_y_lo = lo_y_lo.min(p[1]);
            lo_y_hi = lo_y_hi.max(p[1]);
        }
    }
    if !up_z_max.is_finite() {
        return;
    }

    // Use posed upper-teeth / lower-teeth midpoint as the true dynamic mouth split line!
    let split_y = if lo_y_hi.is_finite() { 0.5 * (up_y_lo + lo_y_hi) } else { up_y_lo - 0.004 };
    let y_band_lo = if lo_y_lo.is_finite() { lo_y_lo - 0.024 } else { split_y - 0.030 };
    let y_band_hi = up_y_hi + 0.024;

    let mut lip_z_max = f32::NEG_INFINITY;
    let mut upper_lip_inner_y = f32::INFINITY;
    let mut lower_lip_inner_y = f32::NEG_INFINITY;
    for (i, &p) in posed_pos.iter().enumerate() {
        if layers[i] != SliceLayer::Primary { continue; }
        if p[0].abs() <= 0.012 && p[1] >= y_band_lo && p[1] <= y_band_hi && p[2] >= up_z_max - 0.008 {
            lip_z_max = lip_z_max.max(p[2]);
            if p[1] >= split_y {
                upper_lip_inner_y = upper_lip_inner_y.min(p[1]);
            } else {
                lower_lip_inner_y = lower_lip_inner_y.max(p[1]);
            }
        }
    }

    if lip_z_max.is_finite() {
        out.insert("expr_lip_flare_over_teeth_mm".into(), (lip_z_max - up_z_max) * 1000.0);
    }
    if upper_lip_inner_y.is_finite() && lower_lip_inner_y.is_finite() {
        let ap_h = (upper_lip_inner_y - lower_lip_inner_y).max(0.0) * 1000.0;
        out.insert("expr_mouth_aperture_height_mm".into(), ap_h);
        // True exposed upper tooth height: teeth hanging cleanly below upper lip inner edge!
        let up_exp = (upper_lip_inner_y.min(up_y_hi) - up_y_lo.max(lower_lip_inner_y)).max(0.0) * 1000.0;
        out.insert("expr_upper_teeth_exposed_mm".into(), up_exp);
        if lo_y_hi.is_finite() && lo_y_lo.is_finite() {
            let lo_exp = (lo_y_hi.min(upper_lip_inner_y) - lower_lip_inner_y.max(lo_y_lo)).max(0.0) * 1000.0;
            out.insert("expr_lower_teeth_exposed_mm".into(), lo_exp);
        }
    }
    // Posed mouth corner width from vertices heavily weighted to `mouth_l` / `mouth_r`.
    if let (Some(ml), Some(mr)) = (skel.find("mouth_l").map(|i| i as u16), skel.find("mouth_r").map(|i| i as u16)) {
        let mut xl = f32::NEG_INFINITY;
        let mut xr = f32::INFINITY;
        for (i, &p) in posed_pos.iter().enumerate() {
            if layers[i] != SliceLayer::Primary { continue; }
            if let Some(SkinWeightsIR::Four { joints, weights }) = &asset.geometry.skin {
                if i < joints.len() {
                    let wl: f32 = (0..4).filter(|&k| joints[i][k] == ml).map(|k| weights[i][k]).sum();
                    let wr: f32 = (0..4).filter(|&k| joints[i][k] == mr).map(|k| weights[i][k]).sum();
                    if wl >= 0.45 && (p[1] - split_y).abs() <= 0.018 { xl = xl.max(p[0]); }
                    if wr >= 0.45 && (p[1] - split_y).abs() <= 0.018 { xr = xr.min(p[0]); }
                }
            }
        }
        if xl.is_finite() && xr.is_finite() && xl > xr {
            out.insert("expr_mouth_aperture_width_mm".into(), (xl - xr) * 1000.0);
        }
    }
}

/// Upper & lower back 3D surface relief (with matched-slice chord subgluteal fold).
fn extract_back_3d_relief(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    layers: &[SliceLayer],
    out: &mut BTreeMap<String, f32>,
) {
    let Some(skel) = &asset.skeleton else { return };
    let Some(pelvis) = joint_world(skel, &["pelvis", "hips", "root"]) else { return };
    let Some(chest) = joint_world(skel, &["chest", "spine_2", "spine2", "upper_chest"]) else { return };
    let Some(neck) = joint_world(skel, &["neck"]) else { return };
    let span = (neck[1] - pelvis[1]).max(0.25);

    let y_back_lo = pelvis[1] + span * 0.25;
    let y_back_hi = neck[1] - 0.02;
    let mut back_edges = Vec::new();
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= rest_pos.len() || b >= rest_pos.len() || c >= rest_pos.len() { continue; }
        if layers[a] != SliceLayer::Primary || layers[b] != SliceLayer::Primary || layers[c] != SliceLayer::Primary {
            continue;
        }
        let cent = math3::scale(math3::add(math3::add(rest_pos[a], rest_pos[b]), rest_pos[c]), 1.0 / 3.0);
        if cent[0].abs() <= 0.16 && cent[1] >= y_back_lo && cent[1] <= y_back_hi && cent[2] < pelvis[2] - 0.04 {
            back_edges.push(math3::length(math3::sub(rest_pos[a], rest_pos[b])) * 1000.0);
            back_edges.push(math3::length(math3::sub(rest_pos[b], rest_pos[c])) * 1000.0);
            back_edges.push(math3::length(math3::sub(rest_pos[c], rest_pos[a])) * 1000.0);
        }
    }
    if !back_edges.is_empty() {
        back_edges.sort_by(|a, b| a.total_cmp(b));
        out.insert("back_edge_median_mm".into(), percentile(&back_edges, 0.50));
    }

    let min_z_band = |x_lo: f32, x_hi: f32, y_lo: f32, y_hi: f32| -> Option<f32> {
        let mut best = f32::INFINITY;
        for (i, &p) in rest_pos.iter().enumerate() {
            if layers[i] != SliceLayer::Primary { continue; }
            if p[2] < pelvis[2] - 0.02 && p[0].abs() >= x_lo && p[0].abs() <= x_hi && p[1] >= y_lo && p[1] <= y_hi {
                best = best.min(p[2]);
            }
        }
        if best.is_finite() { Some(best) } else { None }
    };

    let y_fur_lo = pelvis[1] + span * 0.22;
    let y_fur_hi = pelvis[1] + span * 0.62;
    if let (Some(mid_z), Some(para_z)) = (
        min_z_band(0.0, 0.015, y_fur_lo, y_fur_hi),
        min_z_band(0.032, 0.095, y_fur_lo, y_fur_hi),
    ) {
        out.insert("spinal_furrow_depth_mm".into(), (mid_z - para_z).max(0.0) * 1000.0);
    }

    let y_scap_lo = chest[1] - 0.03;
    let y_scap_hi = neck[1] - 0.04;
    if let (Some(mid_z), Some(scap_z)) = (
        min_z_band(0.0, 0.018, y_scap_lo, y_scap_hi),
        min_z_band(0.055, 0.145, y_scap_lo, y_scap_hi),
    ) {
        out.insert("scapula_relief_mm".into(), (mid_z - scap_z).max(0.0) * 1000.0);
    }

    let z_thor = min_z_band(0.0, 0.06, chest[1] - 0.04, neck[1] - 0.05);
    let z_lumb = min_z_band(0.0, 0.04, pelvis[1] + span * 0.15, pelvis[1] + span * 0.36);
    let z_glut = min_z_band(0.045, 0.085, pelvis[1] - 0.075, pelvis[1] - 0.025);
    if let (Some(zt), Some(zl), Some(zg)) = (z_thor, z_lumb, z_glut) {
        let chord = 0.5 * (zt + zg);
        out.insert("lumbar_lordosis_depth_mm".into(), (zl - chord).max(0.0) * 1000.0);
    }

    // Matched-slice sagittal chord dip at `x ≈ 65 mm` between buttock apex & posterior thigh.
    let z_fold = min_z_band(0.045, 0.085, pelvis[1] - 0.122, pelvis[1] - 0.095);
    let z_thigh = min_z_band(0.045, 0.085, pelvis[1] - 0.180, pelvis[1] - 0.150);
    if let (Some(zg), Some(zf), Some(zt)) = (z_glut, z_fold, z_thigh) {
        let chord = 0.5 * (zg + zt);
        out.insert("subgluteal_fold_depth_mm".into(), (zf - chord).max(0.0) * 1000.0);
    }
}

/// Compares horizontal torso slices directly against Specula's compiled CC0 MakeHuman `MEN`
/// traced trunk table (`specula_model::homo::vestigium::truncus_data::MEN`).
fn extract_traced_trunk_error(
    asset: &AssetIR,
    rest_pos: &[[f32; 3]],
    layers: &[SliceLayer],
    out: &mut BTreeMap<String, f32>,
) {
    let Some(skel) = &asset.skeleton else { return };
    let Some(pelvis) = joint_world(skel, &["pelvis", "hips", "root"]) else { return };
    let Some(sh_l) = joint_world(skel, &["upperarm_l", "upper_arm_l", "shoulder_l", "clavicle_l"]) else { return };
    let y_crotch = pelvis[1] - 0.095;
    let y_armpit = sh_l[1] - 0.095;
    if y_armpit <= y_crotch + 0.22 {
        return;
    }
    let table = &truncus_data::MEN;

    let mut sq_all = 0.0f64;
    let mut n_all = 0u32;
    let mut sq_back = 0.0f64;
    let mut n_back = 0u32;
    let mut errs_mm: Vec<f32> = Vec::new();

    for st in 1..11 {
        let f = st as f64 / 11.0;
        let y = (y_crotch as f64 + f * (y_armpit - y_crotch) as f64) as f32;
        let mut pts = Vec::new();
        for (i, &p) in rest_pos.iter().enumerate() {
            if layers[i] == SliceLayer::Primary && (p[1] - y).abs() <= 0.022 && p[0].abs() <= 0.23 {
                pts.push(p);
            }
        }
        if pts.len() < 16 {
            continue;
        }
        let (mut x_hi, mut z_lo, mut z_hi) = (0.0f32, f32::INFINITY, f32::NEG_INFINITY);
        for &p in &pts {
            x_hi = x_hi.max(p[0].abs());
            z_lo = z_lo.min(p[2]);
            z_hi = z_hi.max(p[2]);
        }
        let b_m = x_hi as f64;
        let d_m = 0.5 * (z_hi - z_lo) as f64;
        let z_mid = 0.5 * (z_lo + z_hi) as f64;
        if b_m < 0.06 || d_m < 0.05 {
            continue;
        }
        for &p in &pts {
            let nx = p[0] as f64 / b_m;
            let nz = (p[2] as f64 - z_mid) / d_m;
            let r_meas = (nx * nx + nz * nz).sqrt();
            if r_meas < 0.25 {
                continue;
            }
            let theta = dmath::atan2_f64(nx.abs(), nz);
            let r_ref = vestigium::rho(table, f, theta);
            let err_m = (r_meas - r_ref).abs() * (0.5 * (b_m + d_m));
            let err_mm = (err_m * 1000.0) as f32;
            sq_all += (err_mm as f64) * (err_mm as f64);
            n_all += 1;
            errs_mm.push(err_mm);
            if nz < -0.15 {
                sq_back += (err_mm as f64) * (err_mm as f64);
                n_back += 1;
            }
        }
    }

    if n_all > 0 {
        out.insert("trunk_ref_rms_mm".into(), (sq_all / n_all as f64).sqrt() as f32);
        errs_mm.sort_by(|a, b| a.total_cmp(b));
        out.insert("trunk_ref_p95_mm".into(), percentile(&errs_mm, 0.95));
    }
    if n_back > 0 {
        out.insert("trunk_back_ref_rms_mm".into(), (sq_back / n_back as f64).sqrt() as f32);
    }
}

/// Signed normal-projected clearance in mm (`< 0` = buried inside skin / poke-through!).
fn signed_skin_clear_mm(p: [f32; 3], skin: &[([f32; 3], [f32; 3])]) -> f32 {
    let mut best_d2 = f32::INFINITY;
    let mut best_idx = 0usize;
    for (idx, &(s, _)) in skin.iter().enumerate() {
        let d = math3::sub(p, s);
        let d2 = math3::dot(d, d);
        if d2 < best_d2 {
            best_d2 = d2;
            best_idx = idx;
        }
    }
    if !best_d2.is_finite() {
        return 0.0;
    }
    let (sp, sn) = skin[best_idx];
    math3::dot(math3::sub(p, sp), sn) * 1000.0
}

fn compute_vertex_normals(pos: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; pos.len()];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a < pos.len() && b < pos.len() && c < pos.len() {
            let n = math3::cross(math3::sub(pos[b], pos[a]), math3::sub(pos[c], pos[a]));
            acc[a] = math3::add(acc[a], n);
            acc[b] = math3::add(acc[b], n);
            acc[c] = math3::add(acc[c], n);
        }
    }
    acc.into_iter().map(math3::normalize).collect()
}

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
        let u = [rot[0], rot[1], rot[2]];
        let t = math3::scale(math3::cross(u, st), 2.0);
        let r_st = math3::add(st, math3::add(math3::scale(t, rot[3]), math3::cross(u, t)));
        pos = math3::add(pos, r_st);
        let b = jt.bind_rotation;
        rot = [
            rot[3] * b[0] + rot[0] * b[3] + rot[1] * b[2] - rot[2] * b[1],
            rot[3] * b[1] - rot[0] * b[2] + rot[1] * b[3] + rot[2] * b[0],
            rot[3] * b[2] + rot[0] * b[1] - rot[1] * b[0] + rot[2] * b[3],
            rot[3] * b[3] - rot[0] * b[0] - rot[1] * b[1] - rot[2] * b[2],
        ];
        scl = [scl[0] * jt.bind_scale[0], scl[1] * jt.bind_scale[1], scl[2] * jt.bind_scale[2]];
    }
    Some(pos)
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = dmath::round((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize;
    sorted[idx.min(sorted.len() - 1)]
}
