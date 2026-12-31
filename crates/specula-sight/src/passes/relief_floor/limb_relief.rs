//! Upper-limb balance, quadriceps rectus relief, and bilobed gastrocnemius cleft probes
//! for [`super::audit_relief_floor`] (supporting both rigged skeletons and unrigged loop provenance).

use specula_asset_ir::{SkeletonIR, SkinWeightsIR};
use specula_core::dmath;
use specula_model::math3;

use super::{bone_wsum, local_geodesic_relief_mm, percentile, LimbLoopMasks};

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_arm_balance<F: Fn(&[&str]) -> Option<[f32; 3]>>(
    pos: &[[f32; 3]], skin_v: &[bool], skel: Option<&SkeletonIR>,
    skin_w: Option<&SkinWeightsIR>, jpt: &F, loops: &LimbLoopMasks, s: f32,
) -> (f32, f32, f32, f32, [f32; 3], bool) {
    let ua_b = skel.and_then(|sk| ["upperarm_l", "upper_arm_l", "shoulder_l"].iter().find_map(|n| sk.find(n).map(|i| i as u16)));
    let fa_b = skel.and_then(|sk| ["forearm_l", "elbow_l"].iter().find_map(|n| sk.find(n).map(|i| i as u16)));
    let ends = jpt(&["upperarm_l", "upper_arm_l", "shoulder_l"])
        .zip(jpt(&["forearm_l", "elbow_l"]))
        .zip(jpt(&["hand_l", "wrist_l"]))
        .map(|((sh, el), wr)| (sh, el, wr))
        .or_else(|| derive_two_seg_ends(pos, &loops.ua_l, &loops.fa_l));
    let Some((sh, el, wr)) = ends else { return (0.0, 0.0, 0.0, 0.0, [0.0; 3], false) };
    let has_arm_lp = loops.ua_l.iter().any(|&b| b) && loops.fa_l.iter().any(|&b| b);
    let r_cap2 = (0.11 * s) * (0.11 * s);

    let slice = |a: [f32; 3], b: [f32; 3], t0: f32, t1: f32, hw: f32, bones: &[u16], lmask_a: &[bool], lmask_b: &[bool]| -> (f32, f32, f32) {
        let len = math3::length(math3::sub(b, a));
        if len < 0.01 * s { return (0.0, 0.0, 0.0); }
        let ax = math3::scale(math3::sub(b, a), 1.0 / len);
        let fwd_r = math3::sub([0.0, 0.0, 1.0], math3::scale(ax, ax[2]));
        let fwd = if math3::length(fwd_r) > 1e-4 { math3::normalize(fwd_r) } else { [0.0, 1.0, 0.0] };
        let cor = math3::normalize(math3::cross(ax, fwd));
        let (mut mw, mut max_g, mut min_g) = (0.0f32, 0.0f32, f32::INFINITY);
        for st in 0..5usize {
            let (tc, mut lo, mut hi, mut pts) = (t0 + (t1 - t0) * (st as f32 / 4.0), f32::INFINITY, f32::NEG_INFINITY, Vec::new());
            for (i, &p) in pos.iter().enumerate() {
                if !skin_v[i] { continue; }
                let own = if !bones.is_empty() && skin_w.is_some() { bone_wsum(skin_w, i, bones) >= 0.45 }
                    else if has_arm_lp { lmask_a[i] || lmask_b[i] } else { true };
                if !own { continue; }
                let rel = math3::sub(p, a);
                if (math3::dot(rel, ax) / len - tc).abs() > hw { continue; }
                let (cu, fu) = (math3::dot(rel, cor), math3::dot(rel, fwd));
                if cu * cu + fu * fu <= r_cap2 { lo = lo.min(cu); hi = hi.max(cu); pts.push([cu, fu]); }
            }
            if lo.is_finite() && pts.len() >= 4 {
                let g = convex_hull_perimeter(&pts) * 1000.0;
                mw = mw.max((hi - lo) * 1000.0); max_g = max_g.max(g); min_g = min_g.min(g);
            }
        }
        (mw, max_g, if min_g.is_finite() { min_g } else { 0.0 })
    };
    let ua_bs: Vec<u16> = ua_b.into_iter().collect();
    let fa_bs: Vec<u16> = fa_b.into_iter().collect();
    let both_bs: Vec<u16> = ua_b.into_iter().chain(fa_b).collect();
    let (bic_w, bic_g, _) = slice(sh, el, 0.42, 0.72, 0.06, &ua_bs, &loops.ua_l, &loops.ua_l);
    let (fa_w, _, _) = slice(el, wr, 0.14, 0.48, 0.06, &fa_bs, &loops.fa_l, &loops.fa_l);
    let (_, _, egu) = slice(sh, el, 0.90, 1.00, 0.035, &both_bs, &loops.ua_l, &loops.fa_l);
    let (_, _, egf) = slice(el, wr, 0.00, 0.08, 0.035, &both_bs, &loops.ua_l, &loops.fa_l);
    let el_g = if egu > 0.2 * s && egf > 0.2 * s { egu.min(egf) } else { egu.max(egf) };
    (bic_w, fa_w, bic_g, el_g, math3::lerp(sh, el, 0.58), bic_w > 0.2 * s && fa_w > 0.2 * s)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_quad_relief<F: Fn(&[&str]) -> Option<[f32; 3]>>(
    pos: &[[f32; 3]], nrms: &[[f32; 3]], skin_v: &[bool], skel: Option<&SkeletonIR>,
    skin_w: Option<&SkinWeightsIR>, jpt: &F, loops: &LimbLoopMasks, r_env_m: f32, s: f32,
) -> (f32, [f32; 3], bool) {
    let bone = skel.and_then(|sk| sk.find("thigh_l").map(|i| i as u16));
    let ends = jpt(&["thigh_l", "hip_l"]).zip(jpt(&["shin_l", "knee_l"]))
        .or_else(|| derive_one_seg_ends(pos, &loops.thigh_l, Some(&loops.calf_l)));
    let Some((hip, knee)) = ends else { return (0.0, [0.0; 3], false) };
    let len = math3::length(math3::sub(knee, hip));
    if len < 0.02 * s { return (0.0, hip, false); }
    let has_lp = loops.thigh_l.iter().any(|&b| b);
    let ax = math3::scale(math3::sub(knee, hip), 1.0 / len);
    let fwd = math3::normalize(math3::sub([0.0, 0.0, 1.0], math3::scale(ax, ax[2])));
    let lat = math3::normalize(math3::cross(fwd, ax));
    let r_cap2 = (0.16 * s) * (0.16 * s);
    let (mut roi, mut cross) = (Vec::new(), Vec::new());
    for (i, &p) in pos.iter().enumerate() {
        if !skin_v[i] { continue; }
        let own = if let (Some(b), Some(_)) = (bone, skin_w) { bone_wsum(skin_w, i, &[b]) >= 0.45 }
            else if has_lp { loops.thigh_l[i] } else { true };
        if !own { continue; }
        let rel = math3::sub(p, hip); let t = math3::dot(rel, ax) / len;
        if !(0.28..=0.76).contains(&t) { continue; }
        let (x, z) = (math3::dot(rel, lat), math3::dot(rel, fwd));
        if x * x + z * z > r_cap2 { continue; }
        if z > 0.0 && math3::dot(nrms[i], fwd) > 0.15 { roi.push((p, nrms[i])); }
        if (0.40..=0.64).contains(&t) { cross.push([x, z]); }
    }
    if cross.len() < 12 || roi.len() < 8 { return (0.0, math3::lerp(hip, knee, 0.50), false); }
    let ell = ellipse_anterior_residual_mm(&cross);
    let geo = local_geodesic_relief_mm(&roi, r_env_m).into_iter().fold(0.0f32, f32::max);
    (ell.min(geo.max(ell * 0.85)), math3::lerp(hip, knee, 0.50), true)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_gastroc_cleft<F: Fn(&[&str]) -> Option<[f32; 3]>>(
    pos: &[[f32; 3]], nrms: &[[f32; 3]], skin_v: &[bool], skel: Option<&SkeletonIR>,
    skin_w: Option<&SkinWeightsIR>, jpt: &F, loops: &LimbLoopMasks, s: f32,
) -> (f32, [f32; 3], bool) {
    let bone = skel.and_then(|sk| sk.find("shin_l").or_else(|| sk.find("knee_l")).map(|i| i as u16));
    let ends = jpt(&["shin_l", "knee_l"]).zip(jpt(&["foot_l", "ankle_l"]))
        .or_else(|| derive_one_seg_ends(pos, &loops.calf_l, None));
    let Some((knee, ankle)) = ends else { return (0.0, [0.0; 3], false) };
    let len = math3::length(math3::sub(ankle, knee));
    if len < 0.02 * s { return (0.0, knee, false); }
    let has_lp = loops.calf_l.iter().any(|&b| b);
    let ax = math3::scale(math3::sub(ankle, knee), 1.0 / len);
    let fwd = math3::normalize(math3::sub([0.0, 0.0, 1.0], math3::scale(ax, ax[2])));
    let lat = math3::normalize(math3::cross(fwd, ax));
    let r_cap2 = (0.12 * s) * (0.12 * s);
    let mut clefts = Vec::new();
    for st in 0..4usize {
        let (tc, mut rmax, mut band) = (0.22 + 0.08 * st as f32, 0.0f32, Vec::new());
        for (i, &p) in pos.iter().enumerate() {
            if !skin_v[i] { continue; }
            let own = if let (Some(b), Some(_)) = (bone, skin_w) { bone_wsum(skin_w, i, &[b]) >= 0.45 }
                else if has_lp { loops.calf_l[i] } else { true };
            if !own { continue; }
            let rel = math3::sub(p, knee);
            if (math3::dot(rel, ax) / len - tc).abs() > 0.06 { continue; }
            let (x, z) = (math3::dot(rel, lat), math3::dot(rel, fwd));
            if x * x + z * z <= r_cap2 { rmax = rmax.max(x.abs()); if z < 0.0 && math3::dot(nrms[i], fwd) < -0.15 { band.push((x, z)); } }
        }
        if rmax < 0.004 * s || band.len() < 6 { continue; }
        let (mut cz, mut mz, mut lz) = (Vec::new(), Vec::new(), Vec::new());
        for (x, z) in band { let u = x / rmax; if u.abs() <= 0.18 { cz.push(z); } else if (-0.75..=-0.22).contains(&u) { mz.push(z); } else if (0.22..=0.75).contains(&u) { lz.push(z); } }
        if cz.is_empty() || mz.is_empty() || lz.is_empty() { continue; }
        cz.sort_by(f32::total_cmp); mz.sort_by(f32::total_cmp); lz.sort_by(f32::total_cmp);
        let zc = percentile(&cz, 0.50);
        clefts.push((zc - percentile(&mz, 0.15)).min(zc - percentile(&lz, 0.15)) * 1000.0);
    }
    if clefts.is_empty() { (0.0, math3::lerp(knee, ankle, 0.32), false) } else { (clefts.into_iter().fold(f32::NEG_INFINITY, f32::max), math3::lerp(knee, ankle, 0.32), true) }
}

fn derive_two_seg_ends(pos: &[[f32; 3]], prox: &[bool], dist: &[bool]) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
    let (sh, el_a) = derive_one_seg_ends(pos, prox, Some(dist))?;
    let (el_b, wr) = derive_one_seg_ends(pos, dist, None)?;
    let seam: Vec<[f32; 3]> = (0..pos.len()).filter(|&i| prox[i] && dist[i]).map(|i| pos[i]).collect();
    let el = if !seam.is_empty() { mean_pts(&seam) } else { math3::scale(math3::add(el_a, el_b), 0.5) };
    Some((sh, el, wr))
}

fn derive_one_seg_ends(pos: &[[f32; 3]], mask: &[bool], next: Option<&[bool]>) -> Option<([f32; 3], [f32; 3])> {
    let pts: Vec<(usize, [f32; 3])> = pos.iter().enumerate().filter(|&(i, p)| mask[i] && p.iter().all(|c| c.is_finite())).map(|(i, &p)| (i, p)).collect();
    if pts.len() < 8 { return None; }
    let (mut y_lo, mut y_hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for &(_, p) in &pts { y_lo = y_lo.min(p[1]); y_hi = y_hi.max(p[1]); }
    let span = (y_hi - y_lo).max(1e-4);
    let top: Vec<[f32; 3]> = pts.iter().filter(|&&(_, p)| p[1] >= y_hi - 0.12 * span).map(|&(_, p)| p).collect();
    let seam: Vec<[f32; 3]> = next.map_or(Vec::new(), |nm| pts.iter().filter(|&&(i, _)| nm[i]).map(|&(_, p)| p).collect());
    let bot: Vec<[f32; 3]> = if !seam.is_empty() { seam } else { pts.iter().filter(|&&(_, p)| p[1] <= y_lo + 0.12 * span).map(|&(_, p)| p).collect() };
    (!top.is_empty() && !bot.is_empty()).then(|| (mean_pts(&top), mean_pts(&bot)))
}

fn mean_pts(pts: &[[f32; 3]]) -> [f32; 3] {
    let mut s = [0.0f64; 3];
    for &p in pts { for k in 0..3 { s[k] += f64::from(p[k]); } }
    let inv = 1.0 / pts.len().max(1) as f64;
    [(s[0] * inv) as f32, (s[1] * inv) as f32, (s[2] * inv) as f32]
}

fn ellipse_anterior_residual_mm(pts: &[[f32; 2]]) -> f32 {
    const B: usize = 24;
    let inv = 1.0 / pts.len() as f64;
    let c = pts.iter().fold([0.0f64; 2], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1])]);
    let (cx, cz, mut sum_r, mut wt) = ((c[0] * inv) as f32, (c[1] * inv) as f32, [0.0f64; B], [0.0f64; B]);
    for &[x, z] in pts {
        let (dx, dz) = (f64::from(x) - f64::from(cx), f64::from(z) - f64::from(cz));
        let r = (dx * dx + dz * dz).sqrt();
        let u = (dmath::atan2_f64(dz, dx).rem_euclid(core::f64::consts::TAU) / core::f64::consts::TAU) * B as f64 - 0.5;
        let uf = dmath::floor_f64(u);
        let b0 = (uf as isize).rem_euclid(B as isize) as usize;
        let b1 = (b0 + 1) % B;
        let w1 = (u - uf).clamp(0.0, 1.0);
        let w0 = 1.0 - w1;
        sum_r[b0] += r * w0; wt[b0] += w0;
        sum_r[b1] += r * w1; wt[b1] += w1;
    }
    let (mut r_bin, mut valid, mut r_mean) = ([0.0f64; B], 0usize, 0.0f64);
    for b in 0..B { if wt[b] > 1e-6 { r_bin[b] = sum_r[b] / wt[b]; r_mean += r_bin[b]; valid += 1; } }
    if valid < 12 { return 0.0; }
    r_mean /= valid as f64;
    for b in 0..B { if wt[b] <= 1e-6 { r_bin[b] = r_mean; } }
    let (mut a0, mut a1, mut b1, mut a2, mut b2) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
    for (k, &rv) in r_bin.iter().enumerate() {
        let th = (k as f64 + 0.5) * (core::f64::consts::TAU / B as f64);
        let ((s1, c1), (s2, c2)) = (dmath::sin_cos_f64(th), dmath::sin_cos_f64(2.0 * th));
        a0 += rv; a1 += rv * c1; b1 += rv * s1; a2 += rv * c2; b2 += rv * s2;
    }
    let nb = B as f64; (a0, a1, b1, a2, b2) = (a0 / nb, 2.0 * a1 / nb, 2.0 * b1 / nb, 2.0 * a2 / nb, 2.0 * b2 / nb);
    let (mut peak, mut trough) = (0.0f64, 0.0f64);
    for (k, &rv) in r_bin.iter().enumerate() {
        let th = (k as f64 + 0.5) * (core::f64::consts::TAU / B as f64);
        if th <= 0.15 || th >= core::f64::consts::PI - 0.15 { continue; }
        let ((s1, c1), (s2, c2)) = (dmath::sin_cos_f64(th), dmath::sin_cos_f64(2.0 * th));
        let res = (rv - (a0 + a1 * c1 + b1 * s1 + a2 * c2 + b2 * s2)) * 1000.0;
        peak = peak.max(res); trough = trough.min(res);
    }
    (peak - trough) as f32
}

fn convex_hull_perimeter(pts: &[[f32; 2]]) -> f32 {
    if pts.len() < 3 { return 0.0; }
    let mut s = pts.to_vec(); s.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    let x2 = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let (mut lo, mut hi) = (Vec::new(), Vec::new());
    for &p in &s { while lo.len() >= 2 && x2(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0.0 { lo.pop(); } lo.push(p); }
    for &p in s.iter().rev() { while hi.len() >= 2 && x2(hi[hi.len() - 2], hi[hi.len() - 1], p) <= 0.0 { hi.pop(); } hi.push(p); }
    lo.pop(); hi.pop(); lo.extend(hi);
    if lo.len() < 3 { return 0.0; }
    (0..lo.len()).map(|i| { let (a, b) = (lo[i], lo[(i + 1) % lo.len()]); let (dx, dy) = (b[0] - a[0], b[1] - a[1]); (dx * dx + dy * dy).sqrt() }).sum()
}
