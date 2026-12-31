//! 3D head, brow, eyelid, and corneal sphere probes for Gates G1 and G2-geo.

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{AssetIR, MetaValue};
use specula_core::dmath;
use specula_model::math3;

use crate::anatomical_frame::{synced_joint_map, AnatomicalFrame};
use crate::passes::quad_topology::{weld_subset_eps, DEFAULT_WELD_EPS_M};
use crate::passes::semantic_optical::SemanticClass;

use super::percentile;

pub(super) fn is_female_character(asset: &AssetIR, pos: &[[f32; 3]], raw_lm: &BTreeMap<String, [f32; 3]>) -> bool {
    if asset.metadata.get("sex").or_else(|| asset.metadata.get("specula.sex"))
        .is_some_and(|v| matches!(v, MetaValue::Str(s) if s.eq_ignore_ascii_case("female")))
        || raw_lm.contains_key("body.sex_female")
    {
        return true;
    }
    let body_f = AnatomicalFrame::from_whole_body(asset, pos);
    if body_f.scale.stature <= 0.0 { return false; }
    let jts = synced_joint_map(asset, pos);
    let get = |a: &str, b: &str| jts.get(a).or_else(|| raw_lm.get(b)).copied();
    if let (Some(sl), Some(sr)) = (get("upperarm_l", "bone.upperarm_l"), get("upperarm_r", "bone.upperarm_r")) {
        let sh_w = math3::length(math3::sub(sl, sr));
        if sh_w / body_f.scale.stature < 0.218 { return true; }
    }
    false
}

pub(super) fn region_dihedral_stats<F: Fn([f32; 3]) -> bool>(
    pos: &[[f32; 3]], tris: &[[u32; 3]], tri_cls: &[(SemanticClass, usize)], s_h: f32, pred: F,
) -> (f32, f32) {
    let has_skin = tri_cls.iter().any(|&(c, _)| c == SemanticClass::Skin);
    let sub: Vec<[u32; 3]> = tris.iter().enumerate().filter_map(|(ti, &t)| {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        ((!has_skin || tri_cls[ti].0 == SemanticClass::Skin) && a < pos.len() && b < pos.len() && c < pos.len() && pred(math3::scale(math3::add(math3::add(pos[a], pos[b]), pos[c]), 1.0 / 3.0))).then_some(t)
    }).collect();
    if sub.len() < 2 { return (0.0, 0.0); }
    let (v2w, wpos) = weld_subset_eps(pos, &sub.iter().flat_map(|t| t.iter().copied()).collect(), DEFAULT_WELD_EPS_M * f64::from(s_h.min(1.0)));
    let (mut fnrms, mut edges) = (Vec::with_capacity(sub.len()), BTreeMap::<(usize, usize), Vec<usize>>::new());
    for &t in &sub {
        let (Some(&Some(a)), Some(&Some(b)), Some(&Some(c))) = (v2w.get(&t[0]), v2w.get(&t[1]), v2w.get(&t[2])) else { continue };
        let n = math3::tri_normal(wpos[a], wpos[b], wpos[c]); let l = math3::length(n);
        if l > 1e-14 { let idx = fnrms.len(); fnrms.push(math3::scale(n, 1.0 / l)); for (u, v) in [(a, b), (b, c), (c, a)] { edges.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(idx); } }
    }
    let (mut dihs, mut sharp) = (Vec::new(), 0u64);
    for inc in edges.values() { if inc.len() == 2 { let a = dmath::acos(math3::dot(fnrms[inc[0]], fnrms[inc[1]]).clamp(-1.0, 1.0)) * (180.0 / PI); dihs.push(a); if a > 26.0 { sharp += 1; } } }
    dihs.sort_by(f32::total_cmp);
    (percentile(&dihs, 0.95), if dihs.is_empty() { 0.0 } else { sharp as f32 / dihs.len() as f32 })
}

pub(super) fn collect_eye_verts(asset: &AssetIR, loc_pos: &[[f32; 3]], left_only: bool, s_h: f32) -> Vec<usize> {
    collect_submesh_verts(asset, loc_pos.len(), |s, m| (s.contains("eye") || s.contains("cornea") || m.contains("eye") || m.contains("cornea")) && !s.contains("lid"))
        .into_iter().filter(|&v| !left_only || loc_pos[v][0] > 0.002 * s_h).collect()
}

pub(super) fn fit_sclera_and_cornea(
    pos: &[[f32; 3]], eye_vs: &[usize], lm: &BTreeMap<String, [f32; 3]>, s_h: f32,
) -> ([f32; 3], f32, f32) {
    let fb_c = lm.get("head.eye_l.center").or_else(|| lm.get("head.eye_l.pupil")).copied().unwrap_or([0.032 * s_h, 0.0, 0.0]);
    if eye_vs.len() < 12 { return (fb_c, 0.012 * s_h, 0.0); }
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for &v in eye_vs { lo = math3::vmin(lo, pos[v]); hi = math3::vmax(hi, pos[v]); }
    let sclera: Vec<[f32; 3]> = eye_vs.iter().map(|&v| pos[v]).filter(|p| p[2] <= hi[2] - 0.18 * (hi[2] - lo[2])).collect();
    let fb_pts = [lo, hi];
    let (ctr, r_s) = fit_sphere_lsq(if sclera.len() >= 8 { &sclera } else { &fb_pts }, math3::scale(math3::add(lo, hi), 0.5), 0.5 * (hi[1] - lo[1]), s_h);
    (ctr, r_s, (eye_vs.iter().map(|&v| math3::length(math3::sub(pos[v], ctr))).fold(r_s, f32::max) - r_s) * 1000.0)
}

fn fit_sphere_lsq(pts: &[[f32; 3]], fb_c: [f32; 3], fb_r: f32, s_h: f32) -> ([f32; 3], f32) {
    let min_r = 0.004 * s_h.min(1.0);
    if pts.len() < 8 { return (fb_c, fb_r.max(min_r)); }
    let (mut a, mut b) = ([[0.0f64; 4]; 4], [0.0f64; 4]);
    for &p in pts { let (x, y, z) = (f64::from(p[0] - fb_c[0]), f64::from(p[1] - fb_c[1]), f64::from(p[2] - fb_c[2])); let (row, rhs) = ([2.0 * x, 2.0 * y, 2.0 * z, 1.0], x * x + y * y + z * z); for i in 0..4 { b[i] += row[i] * rhs; for j in 0..4 { a[i][j] += row[i] * row[j]; } } }
    for k in 0..4 {
        let Some(piv) = (k..4).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs())) else { return (fb_c, fb_r.max(min_r)) };
        if a[piv][k].abs() < 1e-16 { return (fb_c, fb_r.max(min_r)); }
        a.swap(k, piv); b.swap(k, piv);
        for i in (k + 1)..4 { let f = a[i][k] / a[k][k]; for j in k..4 { a[i][j] -= f * a[k][j]; } b[i] -= f * b[k]; }
    }
    let mut x = [0.0f64; 4]; for k in (0..4).rev() { x[k] = (b[k] - ((k + 1)..4).map(|j| a[k][j] * x[j]).sum::<f64>()) / a[k][k]; }
    let r2 = x[3] + x[0] * x[0] + x[1] * x[1] + x[2] * x[2];
    if !x.iter().all(|v| v.is_finite()) || !r2.is_finite() || r2 <= 1e-12 { (fb_c, fb_r.max(min_r)) } else { ([fb_c[0] + x[0] as f32, fb_c[1] + x[1] as f32, fb_c[2] + x[2] as f32], r2.sqrt() as f32) }
}

pub(super) fn collect_submesh_verts<F: Fn(&str, &str) -> bool>(asset: &AssetIR, nv: usize, pred: F) -> Vec<usize> {
    let mut out = BTreeSet::new();
    for sm in &asset.geometry.submeshes {
        let (sn, mn) = (sm.name.to_ascii_lowercase(), asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str()).to_ascii_lowercase());
        if pred(&sn, &mn) { let s = sm.first_index as usize; let e = (s + sm.index_count as usize).min(asset.geometry.indices.len()); for &vi in &asset.geometry.indices[s..e] { if (vi as usize) < nv { out.insert(vi as usize); } } }
    }
    out.into_iter().collect()
}

pub(super) fn collect_loop_verts(tris: &[[u32; 3]], tri_loop: &[Option<String>], target: &str) -> Vec<usize> {
    let mut out = BTreeSet::new();
    for (ti, &t) in tris.iter().enumerate() { if tri_loop[ti].as_deref() == Some(target) { for &vi in &t { out.insert(vi as usize); } } }
    out.into_iter().collect()
}

pub(super) fn measure_rest_brow(brow_vs: &[usize], pos: &[[f32; 3]], lm: &BTreeMap<String, [f32; 3]>, s_h: f32) -> (f32, f32) {
    if !brow_vs.is_empty() {
        let (mut l_min, mut r_max, mut lxs) = (f32::INFINITY, f32::NEG_INFINITY, Vec::new());
        for &v in brow_vs { let p = pos[v]; if p[0] > 0.0 { l_min = l_min.min(p[0]); lxs.push(p[0]); } else { r_max = r_max.max(p[0]); } }
        let gap = if l_min.is_finite() && r_max.is_finite() { (l_min - r_max).max(0.0) * 1000.0 } else if l_min.is_finite() { 2.0 * l_min * 1000.0 } else { 0.0 };
        lxs.sort_by(f32::total_cmp);
        let mid_x = if lxs.is_empty() { 0.03 * s_h } else { lxs[lxs.len() / 2] };
        let mut ys: Vec<f32> = brow_vs.iter().map(|&v| pos[v]).filter(|p| p[0] > 0.0 && (p[0] - mid_x).abs() <= 0.008 * s_h).map(|p| p[1]).collect();
        ys.sort_by(f32::total_cmp);
        return (gap, if ys.len() >= 2 { (ys[ys.len() - 1] - ys[0]) * 1000.0 } else { 0.0 });
    }
    (match (lm.get("head.brow_l.inner"), lm.get("head.brow_r.inner")) { (Some(l), Some(r)) => (l[0] - r[0]).abs() * 1000.0, (Some(l), None) => 2.0 * l[0].abs() * 1000.0, _ => 0.0 }, 0.0)
}

pub(super) fn measure_fury_au4(
    vs: &[usize], rest: &[[f32; 3]], fury: &[[f32; 3]], lm: &BTreeMap<String, [f32; 3]>, s_h: f32,
) -> (f32, f32, f32, f32) {
    let nv = rest.len().min(fury.len());
    let xs: Vec<f32> = vs.iter().filter(|&&v| v < nv).map(|&v| rest[v][0].abs()).collect();
    if xs.len() < 4 { return (0.0, 0.0, 0.0, 0.0); }
    let x_min = xs.iter().copied().fold(f32::INFINITY, f32::min).max(lm.get("head.brow_l.inner").map_or(0.0, |p| p[0].abs() * 0.5));
    let (span, mut ds, mut ks, mut zs, mut mn, mut ln) = ((xs.iter().copied().fold(f32::NEG_INFINITY, f32::max) - x_min).max(0.015 * s_h), 0.0f64, 0.0f64, 0.0f64, 0usize, 0usize);
    let (mut rm, mut rl, mut fm, mut fl) = ([0.0f64; 2], [0.0f64; 2], [0.0f64; 2], [0.0f64; 2]);
    for &v in vs {
        if v >= nv { continue; }
        let (pr, pf, u) = (rest[v], fury[v], (rest[v][0].abs() - x_min) / span);
        if u <= 0.38 { ds += f64::from((pr[1] - pf[1]) * 1000.0); ks += f64::from((pr[0].abs() - pf[0].abs()) * 1000.0); zs += f64::from((pf[2] - pr[2]) * 1000.0); rm[0] += f64::from(pr[0].abs()); rm[1] += f64::from(pr[1]); fm[0] += f64::from(pf[0].abs()); fm[1] += f64::from(pf[1]); mn += 1; }
        else if u >= 0.65 { rl[0] += f64::from(pr[0].abs()); rl[1] += f64::from(pr[1]); fl[0] += f64::from(pf[0].abs()); fl[1] += f64::from(pf[1]); ln += 1; }
    }
    if mn == 0 { return (0.0, 0.0, 0.0, 0.0); }
    let tilt = if ln > 0 { let (m, l) = (mn as f64, ln as f64); (dmath::atan2((fl[1] / l - fm[1] / m) as f32, (fl[0] / l - fm[0] / m).max(1e-6) as f32) - dmath::atan2((rl[1] / l - rm[1] / m) as f32, (rl[0] / l - rm[0] / m).max(1e-6) as f32)) * (180.0 / PI) } else { 0.0 };
    ((ds / mn as f64) as f32, tilt, (ks / mn as f64) as f32, (zs / mn as f64) as f32)
}
