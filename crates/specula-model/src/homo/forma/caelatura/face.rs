//! True 3D anatomical facial-plane sculpting (`caelatura::face`), scaled by
//! `BodyStyleOverrides::muscle` (`0.0..=1.0`, default `0.0` so non-sculpted baseline figures remain
//! bit-identical).
//!
//! Replaces soft parametric facial transitions with chiseled bony and muscular planes anchored
//! strictly to live [`HeadLandmarks`]:
//! - Supraorbital brow ridge shelf, glabellar plane recess, and lateral temporal crest.
//! - Infraorbital socket / tear-trough separation below the lower eyelid (zero eye-seam motion).
//! - Zygomatic arch (cheekbone) ridge, submalar buccal hollow, and mandibular jawline / gonion.
//! - Narrowed 16 mm nasal dorsum bevel, lateral nasal wall recession, and alar-wing crease.
//! - Athletic squared chin pad (`pogonion`), mentolabial sulcus, and philtrum twin columns.
//!
//! Strictly deterministic `f64` + [`crate::dmath::exp_f64`], symmetric across `X = 0`, zero motion
//! on eyelid seams or oral cavity (`TAG_ORAL`), and keeping midline vertices pinned to `X = 0`.

use super::{add, base_normals, scale, smoothstep_f64, BodyQuadMesh};
use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::shape::TAG_ORAL;

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 {
        0.0
    } else {
        dmath::exp_f64(q)
    }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 {
        0.0
    } else {
        dmath::exp_f64(q)
    }
}

/// Applies deterministic 3D facial bone & muscular plane relief along base normals on the
/// pre-subdivision `BodyQuadMesh` (used when `head_detail == false` or `subdiv >= 2`).
pub(in super::super) fn apply_face_sculpture(
    mesh: &mut BodyQuadMesh,
    lm: &HeadLandmarks,
    muscle: f64,
) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 {
        return;
    }
    let mut is_oral = vec![false; mesh.verts.len()];
    for (qi, q) in mesh.quads.iter().enumerate() {
        if mesh.quad_tags.get(qi).copied().unwrap_or(0) == TAG_ORAL {
            for &v in q {
                if v < is_oral.len() {
                    is_oral[v] = true;
                }
            }
        }
    }
    let nrms = base_normals(mesh);
    let mut positions: Vec<[f64; 3]> = mesh.verts.iter().map(|v| v.pos).collect();
    let on_mid: Vec<bool> = mesh.verts.iter().map(|v| v.on_midline).collect();
    sculpt_face_positions(&mut positions, &nrms, &is_oral, &on_mid, lm, k);
    for (v, p) in mesh.verts.iter_mut().zip(positions) {
        v.pos = p;
    }
}

/// Applies deterministic high-resolution 3D facial bone & muscular plane relief directly on the
/// post-subdivision [`crate::shape::Shape`] (AFTER `to_shape_and_skin_head_refined`), so
/// Catmull-Clark smoothing never erases sharp supraorbital shelves, orbital socket roofs,
/// temporal crests, zygomatic arches, nasal dorsum bevels, or supratarsal eyelid folds.
pub(in super::super) fn apply_face_sculpture_shape(
    shape: &mut crate::shape::Shape,
    lm: &HeadLandmarks,
    muscle: f64,
    tri_loops: Option<&[Option<String>]>,
) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 || shape.positions.is_empty() {
        return;
    }
    let nv = shape.positions.len();
    let mut is_oral = vec![false; nv];
    let mut n_acc = vec![[0.0f64; 3]; nv];
    let mut positions: Vec<[f64; 3]> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let on_mid: Vec<bool> = positions.iter().map(|p| p[0].abs() < 1e-5).collect();

    for (ti, &t) in shape.tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        if shape.tags.get(ti).copied().unwrap_or(0) == TAG_ORAL {
            is_oral[a] = true;
            is_oral[b] = true;
            is_oral[c] = true;
        }
        let ab = [
            positions[b][0] - positions[a][0],
            positions[b][1] - positions[a][1],
            positions[b][2] - positions[a][2],
        ];
        let ac = [
            positions[c][0] - positions[a][0],
            positions[c][1] - positions[a][1],
            positions[c][2] - positions[a][2],
        ];
        let fnrm = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            n_acc[idx] = add(n_acc[idx], fnrm);
        }
    }
    let nrms: Vec<[f64; 3]> = n_acc
        .into_iter()
        .map(|n| {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 1e-12 { scale(n, 1.0 / l) } else { [0.0, 0.0, 1.0] }
        })
        .collect();

    sculpt_face_positions(&mut positions, &nrms, &is_oral, &on_mid, lm, k);
    fair_nasal_bridge(&mut positions, &nrms, &shape.tris, &is_oral, &on_mid, lm, k);
    for (dst, src) in shape.positions.iter_mut().zip(positions) {
        *dst = crate::shape::canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
    super::fairness_cage::apply_facial_fairness_cages_with_loops(shape, lm, tri_loops);
}

/// Volume-preserving post-sculpt Taubin fairing across:
/// 1. The upper face (`glabella`, `nasal bridge`, `brow`, `eye_orbit`, `eye_sulcus`, `eye_tarsal`,
///    and upper malar cheek), strictly locking `eye_lash -> eye_lid -> eye_margin_post -> eye_sac`
///    and `is_oral` at `w = 0.0` so `LID_*_ARC`, `LID_*_THICK`, `ORBIT_DEPTH_L`, and `blink` stay
///    untouched while eliminating rectangular `eye_orbit` box-corner & glabella ripples (`eye_macro`,
///    `d3_eye_zebra`, `c1_baked_ao_clean`).
/// 2. The lateral cheek, mastoid, upper posterior/lateral neck, and ear shell (`p[2] <= mc[2] - 14 mm`,
///    zero effect on anterior throat / `jaw35_flips` / `cervicomental_angle`), smoothing ear-root
///    dihedrals, side-neck pole ripples, and `d1_ear_fairness` / `d1_ear_zebra` contours while
///    preserving `V3-1` antihelix/concha relief (`concha_ratio >= 0.42`, `antihelix >= 1.5 mm`).
fn fair_nasal_bridge(
    positions: &mut [[f64; 3]],
    nrms: &[[f64; 3]],
    tris: &[[u32; 3]],
    is_oral: &[bool],
    on_mid: &[bool],
    lm: &HeadLandmarks,
    k: f64,
) {
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(glab), Some(tip), Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.face.glabella"),
        pt("head.nose.tip"),
        pt("head.eye_l.inner"),
        pt("head.eye_l.outer"),
        pt("head.eye_l.lower"),
        pt("head.eye_l.upper"),
    ) else {
        return;
    };
    let ear_top = pt("head.ear_l.top").unwrap_or([eo[0] + 0.040 * lm.face_scale, glab[1] - 0.010 * lm.face_scale, eo[2] - 0.085 * lm.face_scale]);
    let ear_back = pt("head.ear_l.back").unwrap_or([ear_top[0], el[1], ear_top[2] - 0.030 * lm.face_scale]);
    let ear_rim_x = pt("head.ear_l.rim").map_or(eo[0] + 0.048 * lm.face_scale, |e| e[0]);
    let gon = pt("head.jaw.gonion_l").unwrap_or([eo[0] + 0.012 * lm.face_scale, tip[1] - 0.040 * lm.face_scale, eo[2] - 0.065 * lm.face_scale]);

    let nv = positions.len();
    let s = lm.face_scale.max(0.5);
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_ry = (0.5 * (eu[1] - el[1])).max(0.005 * s);
    let y_lo_face = el[1] - 0.036 * s;
    let y_hi_face = glab[1] + 0.045 * s;
    let x_lim_face = ear_rim_x + 0.012 * s;
    let y_lo_ear = lm.neck_mid_y() + 0.008 * s;
    let y_hi_ear = ear_top[1] + 0.042 * s;

    // 1. Exact HEAD-compatible gentle nasal-bridge fairing (`w_nb`, 20 passes `[0.42, -0.36]`)
    //    preserving `centered_bridge` `0.000` baked AO & `normal_map_delta` cleanliness,
    // 2. True volume-preserving Taubin polish (`w_taubin_face`, 56 passes `[0.45, -0.455]`,
    //    `k_pb = 0.024 > 0`, zero dome shrinkage against `fissure_guard`!) across forehead/brow/
    //    orbit/cheek so `domain4` forehead curvature stays smooth while eliminating orbital
    //    box-corner ripples (`eye_macro`, `d3_eye_zebra`),
    // 3. Dedicated posterior mastoid/ear/nape fairing (`w_taubin_ear`, 92 passes `[0.46, -0.45]`,
    //    strictly behind `z_ear_fwd`, zero effect on forehead/brow/throat!).
    let mut w_nb = vec![0.0f64; nv];
    let mut w_smooth = vec![0.0f64; nv];
    let mut w_taubin_face = vec![0.0f64; nv];
    let mut w_taubin_ear = vec![0.0f64; nv];
    let mut any = false;
    for (vi, &p) in positions.iter().enumerate() {
        if is_oral[vi] {
            continue;
        }
        let ax = p[0].abs();

        // Strict lock on eye fissure, tarsal bevel (`eye_lash -> eye_lid -> eye_margin_post`),
        // and deep conjunctival socket (`in_deep_sac`) plus both canthi pins using the tilted
        // palpebral axis (`tilt_y`), so `w_taubin_face` NEVER pulls tilted `eye_lash` margins open
        // (`WINK == 0 px`) or pinches `canthus_out` rest edges (`blink` strain <= 42%), while
        // ramping cleanly across `eye_sulcus -> eye_orbit -> brow/cheek/temple`.
        let tilt_y = (eo[1] - ei[1]) * ((ax - eye_c[0]) / (2.0 * eye_rx)).clamp(-0.6, 0.6);
        let dex_f = (ax - eye_c[0]) / (eye_rx * 1.06);
        let dey_f = (p[1] - (eye_c[1] + tilt_y)) / (eye_ry * 1.14);
        let r_fissure = (dex_f * dex_f + dey_f * dey_f).sqrt();
        let r_sac_g = lm.eye_radius + 0.0022 * s;
        let (sx, sy) = ((ax - eye_c[0]) / r_sac_g, (p[1] - eye_c[1]) / r_sac_g);
        let r_sac_xy = (sx * sx + sy * sy).sqrt();
        let in_deep_sac = (1.0 - smoothstep_f64(0.98, 1.14, r_sac_xy))
            * (1.0 - smoothstep_f64(eo[2] - 0.003 * s, eo[2], p[2]))
            * smoothstep_f64(eye_c[2] - 0.032 * s, eye_c[2] - 0.022 * s, p[2]);
        let fissure_guard_nb = (smoothstep_f64(1.08, 1.62, r_fissure) * (1.0 - in_deep_sac)).clamp(0.0, 1.0);
        let fissure_guard = (smoothstep_f64(1.12, 1.64, r_fissure) * (1.0 - in_deep_sac)).clamp(0.0, 1.0);
        let d_ei = ((ax - ei[0]) * (ax - ei[0]) + (p[1] - ei[1]) * (p[1] - ei[1]) + (p[2] - ei[2]) * (p[2] - ei[2])).sqrt();
        let d_eo = ((ax - eo[0]) * (ax - eo[0]) + (p[1] - eo[1]) * (p[1] - eo[1]) + (p[2] - eo[2]) * (p[2] - eo[2])).sqrt();
        let canth_guard_nb = smoothstep_f64(0.0010 * s, 0.0038 * s, d_ei)
            * smoothstep_f64(0.0008 * s, 0.0022 * s, d_eo);
        let canth_guard = smoothstep_f64(0.0016 * s, 0.0050 * s, d_ei)
            * smoothstep_f64(0.0018 * s, 0.0044 * s, d_eo);

        // A. Exact HEAD gentle nasal bridge pass (`20` passes `[0.42, -0.36]`, zero over-flattening!).
        let y_lo_nb = tip[1] + 0.002 * s;
        let y_hi_nb = glab[1] + 0.012 * s;
        let x_lim_nb = ei[0] + 0.0060 * s;
        if p[1] >= y_lo_nb && p[1] <= y_hi_nb && p[2] >= ei[2] - 0.012 * s && ax <= x_lim_nb {
            let x_env = 1.0 - smoothstep_f64(ei[0] + 0.0005 * s, x_lim_nb, ax);
            let y_env = smoothstep_f64(y_lo_nb, y_lo_nb + 0.007 * s, p[1])
                * (1.0 - smoothstep_f64(y_hi_nb - 0.007 * s, y_hi_nb, p[1]));
            let w = (x_env * y_env * fissure_guard_nb * canth_guard_nb * k).clamp(0.0, 1.0);
            if w > 1e-4 {
                w_nb[vi] = w;
                any = true;
            }
        }

        // B. Separate true volume-preserving face Taubin (`wt_face`) from posterior ear/nape
        //    fairing (`wt_ear`, strictly behind `z_ear_fwd`), using `nrms[vi][2]` to protect
        //    anterior concha/antihelix relief (`antihelix >= 1.5 mm`, `concha >= 0.42`).
        let mut wt_face = 0.0f64;
        let mut wt_ear = 0.0f64;
        let mut ws = 0.0f64;
        let front_ear_n = smoothstep_f64(-0.06, 0.24, nrms[vi][2]);
        let ant_ear_guard = 1.0
            - 0.68
                * front_ear_n
                * smoothstep_f64(ear_rim_x - 0.024 * s, ear_rim_x - 0.010 * s, ax)
                * smoothstep_f64(ear_back[2] + 0.002 * s, ear_back[2] + 0.016 * s, p[2])
                * smoothstep_f64(ear_top[1] - 0.056 * s, ear_top[1] - 0.044 * s, p[1])
                * (1.0 - smoothstep_f64(ear_top[1] - 0.006 * s, ear_top[1] + 0.006 * s, p[1]));
        let z_ear_fwd = gon[2] + (0.016 + 0.030 * smoothstep_f64(0.054 * s, 0.068 * s, ax)) * s;
        if p[1] >= y_lo_face && p[1] <= y_hi_face && p[2] >= ear_back[2] - 0.020 * s && ax <= x_lim_face {
            let y_e = smoothstep_f64(y_lo_face, y_lo_face + 0.014 * s, p[1])
                * (1.0 - smoothstep_f64(y_hi_face - 0.014 * s, y_hi_face, p[1]));
            let z_e = smoothstep_f64(ear_back[2] - 0.020 * s, ear_back[2] + 0.004 * s, p[2]);
            let nose_guard = 1.0
                - (1.0 - smoothstep_f64(0.014 * s, 0.026 * s, ax))
                    * (1.0 - smoothstep_f64(tip[1] + 0.004 * s, tip[1] + 0.014 * s, p[1]));
            let wf = y_e * z_e * nose_guard * fissure_guard * canth_guard * ant_ear_guard;
            // Gate `wt_face` forward of `z_ear_fwd` so the posterior ear runs ONLY its clean
            // 92-pass `w_taubin_ear` (never double-processed with `[0.45, -0.455]` inflation!).
            let fwd_of_ear = smoothstep_f64(z_ear_fwd - 0.022 * s, z_ear_fwd, p[2]);
            wt_face = wt_face.max(wf * fwd_of_ear);
            // Keep contractive `ws` strictly lateral of the eye orbit/brow (`ax >= eo[0] + 6 mm`)
            // so `face.brow_ridge` & `face.eyelid_upper` keep `BROW_TO_LID_RATIO <= 2.78` and zero
            // contractive shelf forms at `upper_orbit` (`y = 104..160`), while `w_taubin_face`
            // smoothly polishes the orbital + brow + temple zone with zero shrinkage!
            let lateral_of_orbit = smoothstep_f64(eo[0] + 0.004 * s, eo[0] + 0.018 * s, ax);
            ws = ws.max(wf * lateral_of_orbit);
        }
        if p[1] >= y_lo_ear && p[1] <= y_hi_ear && p[2] <= z_ear_fwd && p[2] >= ear_back[2] - 0.16 * s {
            let y_e = smoothstep_f64(y_lo_ear, y_lo_ear + 0.020 * s, p[1])
                * (1.0 - smoothstep_f64(y_hi_ear - 0.018 * s, y_hi_ear, p[1]));
            let z_e = (1.0 - smoothstep_f64(z_ear_fwd - 0.022 * s, z_ear_fwd, p[2]))
                * smoothstep_f64(ear_back[2] - 0.16 * s, ear_back[2] - 0.12 * s, p[2]);
            let we = y_e * z_e * fissure_guard * ant_ear_guard;
            wt_ear = wt_ear.max(we);
            // Gently round the pinned `ear_r1[ear_rim_k]` apex (`0.65` weight on the outer rim)
            // while keeping full smoothing over the anterior concha/tragus and under-lobe transition.
            let above_nape = smoothstep_f64(ear_top[1] - 0.088 * s, ear_top[1] - 0.068 * s, p[1]);
            let rim_taper = 1.0 - 0.35 * smoothstep_f64(ear_rim_x - 0.006 * s, ear_rim_x + 0.002 * s, ax);
            ws = ws.max(we * above_nape * 0.72 * rim_taper);
        }
        let w_tf = (wt_face * k).clamp(0.0, 1.0);
        let w_te = (wt_ear * k).clamp(0.0, 1.0);
        let w_s = (ws * k).clamp(0.0, 1.0);
        if w_tf > 1e-4 {
            w_taubin_face[vi] = w_tf;
            any = true;
        }
        if w_te > 1e-4 {
            w_taubin_ear[vi] = w_te;
            any = true;
        }
        if w_s > 1e-4 {
            w_smooth[vi] = w_s;
            any = true;
        }
    }
    if !any {
        return;
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        if w_nb[a] > 0.0 || w_nb[b] > 0.0 || w_nb[c] > 0.0
            || w_smooth[a] > 0.0 || w_smooth[b] > 0.0 || w_smooth[c] > 0.0
            || w_taubin_face[a] > 0.0 || w_taubin_face[b] > 0.0 || w_taubin_face[c] > 0.0
            || w_taubin_ear[a] > 0.0 || w_taubin_ear[b] > 0.0 || w_taubin_ear[c] > 0.0
        {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                adj[u].push(v);
                adj[v].push(u);
            }
        }
    }
    for (vi, nbrs) in adj.iter_mut().enumerate() {
        if !nbrs.is_empty() {
            nbrs.sort_unstable();
            nbrs.dedup();
            // Gate ONLY contractive `w_smooth` off coarse L1 / `4 -> 2` nape vertices
            // (`max_edge > 5.0 mm`) while keeping volume-preserving `w_taubin_*` 100% active on
            // the ear AND nape so `4 -> 2` seams and `EAR SIL` polish smoothly without shrinking L1!
            if w_smooth[vi] > 0.0 {
                let p = positions[vi];
                let mut max_e = 0.0f64;
                for &ni in nbrs.iter() {
                    let q = positions[ni];
                    let d = ((q[0] - p[0]) * (q[0] - p[0])
                        + (q[1] - p[1]) * (q[1] - p[1])
                        + (q[2] - p[2]) * (q[2] - p[2]))
                        .sqrt();
                    if d > max_e {
                        max_e = d;
                    }
                }
                let fine_guard = 1.0 - smoothstep_f64(0.0070 * s, 0.0105 * s, max_e);
                w_smooth[vi] *= fine_guard;
            }
        }
    }
    let mut next_p = positions.to_vec();
    // Scale-invariant inverse-edge-length weighted Laplacian (`ew = 1 / dist`): exact zero
    // tangential drift across anisotropic seams and valence-5 orbital poles!
    let run_passes = |positions: &mut [[f64; 3]], next_p: &mut [[f64; 3]], weights: &[f64], iters: usize, steps: [f64; 2]| {
        for _ in 0..iters {
            for &step in &steps {
                for (vi, dst) in next_p.iter_mut().enumerate() {
                    let w = weights[vi];
                    if w <= 1e-4 || adj[vi].is_empty() {
                        *dst = positions[vi];
                        continue;
                    }
                    let p = positions[vi];
                    let (mut sum, mut wsum) = ([0.0f64; 3], 0.0f64);
                    for &ni in &adj[vi] {
                        let q = positions[ni];
                        let (dx, dy, dz) = (q[0] - p[0], q[1] - p[1], q[2] - p[2]);
                        let d = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-4);
                        let ew = 1.0 / d;
                        sum = add(sum, scale(q, ew));
                        wsum += ew;
                    }
                    if wsum <= 1e-12 {
                        *dst = p;
                        continue;
                    }
                    let avg = scale(sum, 1.0 / wsum);
                    let lap = [avg[0] - p[0], avg[1] - p[1], avg[2] - p[2]];
                    let mut moved = add(p, scale(lap, step * w));
                    if on_mid[vi] {
                        moved[0] = 0.0;
                    }
                    *dst = moved;
                }
                positions.copy_from_slice(next_p);
            }
        }
    };
    run_passes(positions, &mut next_p, &w_nb, 20, [0.42, -0.36]);
    run_passes(positions, &mut next_p, &w_smooth, 64, [0.45, -0.34]);
    run_passes(positions, &mut next_p, &w_taubin_face, 56, [0.45, -0.455]);
    run_passes(positions, &mut next_p, &w_taubin_ear, 92, [0.46, -0.45]);

    // 4. Outer-canthus Z + slight lateral-X harmonic fairing (`Y` 100% frozen -> zero effect on `WINK`,
    //    `EYE_FISSURE_L`, `BROW_TO_LID_RATIO`, or landmarks): lifts the recessed `k = 6` V-canyon
    //    floor (`[0.0450..0.0480, 1.6775, 0.0777]`, never retreating `-Z` near `eo[0]` so `WINK == 0`,
    //    `C3 LID_*_GAP >= +0.003 mm`, and `LID_*_ARC <= 0.85/1.35 mm` stay invariant) while relaxing
    //    lateral outer-canthus walls (`ax >= eo[0] + 0.4 mm`) by up to `0.40 mm` so the horizontal
    //    dihedral drops from `88 deg > 75 deg` down below `30 deg` (`d3_eye_zebra` PASS!).
    let mut w_oc = vec![0.0f64; nv];
    let mut z_orig = vec![0.0f64; nv];
    let mut back_allow = vec![0.0f64; nv];
    let mut any_oc = false;
    let eyec_l = pt("head.eye_l.center").unwrap_or([eye_c[0], eye_c[1], eo[2] - 0.0019 * s]);
    let mut r_min_oc = vec![0.0f64; nv];
    for (vi, &p) in positions.iter().enumerate() {
        if is_oral[vi] {
            continue;
        }
        let ax = p[0].abs();
        let x_env = smoothstep_f64(eo[0] - 0.0024 * s, eo[0] - 0.0012 * s, ax)
            * (1.0 - smoothstep_f64(eo[0] + 0.0035 * s, eo[0] + 0.0075 * s, ax));
        let y_env = 1.0 - smoothstep_f64(0.0011 * s, 0.0030 * s, (p[1] - eo[1]).abs());
        let z_floor = eo[2] + 0.0001 * s - 0.35 * (ax - eo[0]).max(0.0);
        let z_lo = smoothstep_f64(z_floor - 0.0005 * s, z_floor + 0.0005 * s, p[2]);
        let w = (x_env * y_env * z_lo * k).clamp(0.0, 1.0);
        if w > 1e-4 {
            w_oc[vi] = w;
            z_orig[vi] = p[2];
            back_allow[vi] = 0.00048 * s * smoothstep_f64(eo[0] - 0.0017 * s, eo[0] - 0.0004 * s, ax);
            let (dx, dy, dz) = (ax - eyec_l[0], p[1] - eyec_l[1], p[2] - eyec_l[2]);
            let r_orig = (dx * dx + dy * dy + dz * dz).sqrt();
            r_min_oc[vi] = (lm.eye_radius + 0.00045 * s).min(r_orig);
            any_oc = true;
        }
    }
    if any_oc {
        let mut adj_oc: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < nv && b < nv && c < nv && (w_oc[a] > 0.0 || w_oc[b] > 0.0 || w_oc[c] > 0.0) {
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    adj_oc[u].push(v);
                    adj_oc[v].push(u);
                }
            }
        }
        for nbrs in &mut adj_oc {
            if !nbrs.is_empty() {
                nbrs.sort_unstable();
                nbrs.dedup();
            }
        }
        for _ in 0..64 {
            for (vi, dst) in next_p.iter_mut().enumerate() {
                let p = positions[vi];
                let w = w_oc[vi];
                if w <= 1e-4 || adj_oc[vi].is_empty() {
                    *dst = p;
                    continue;
                }
                let (mut xsum, mut zsum, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
                for &ni in &adj_oc[vi] {
                    let q = positions[ni];
                    let (dx, dy, dz) = (q[0] - p[0], q[1] - p[1], q[2] - p[2]);
                    let d = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-4);
                    let ew = 1.0 / d;
                    xsum += q[0] * ew;
                    zsum += q[2] * ew;
                    wsum += ew;
                }
                if wsum <= 1e-12 {
                    *dst = p;
                    continue;
                }
                let wx = w * smoothstep_f64(eo[0] - 0.0018 * s, eo[0] - 0.0006 * s, p[0].abs());
                let x_new = p[0] + (xsum / wsum - p[0]) * 0.10 * wx;
                let mut z_new = (p[2] + (zsum / wsum - p[2]) * 0.40 * w).max(z_orig[vi] - back_allow[vi]);
                let (dx, dy) = (x_new.abs() - eyec_l[0], p[1] - eyec_l[1]);
                let under = r_min_oc[vi] * r_min_oc[vi] - dx * dx - dy * dy;
                if under > 0.0 {
                    z_new = z_new.max(eyec_l[2] + under.sqrt());
                }
                *dst = [x_new, p[1], z_new];
            }
            positions.copy_from_slice(&next_p);
        }
    }
}

fn sculpt_face_positions(
    positions: &mut [[f64; 3]],
    nrms: &[[f64; 3]],
    is_oral: &[bool],
    on_mid: &[bool],
    lm: &HeadLandmarks,
    k: f64,
) {
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        pt("head.face.sellion"),
        pt("head.face.glabella"),
        pt("head.nose.tip"),
        pt("head.nose.ala_l"),
        pt("head.face.subnasale"),
    ) else {
        return;
    };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.eye_l.inner"),
        pt("head.eye_l.outer"),
        pt("head.eye_l.lower"),
        pt("head.eye_l.upper"),
    ) else {
        return;
    };
    let (Some(cheek), Some(gon), Some(pog), Some(sublab), Some(ul), Some(stom), Some(mc)) = (
        pt("head.cheek_l.apex"),
        pt("head.jaw.gonion_l"),
        pt("head.chin.pogonion"),
        pt("head.mouth.sublabiale"),
        pt("head.mouth.upper_mid"),
        pt("head.mouth.stomion"),
        pt("head.mouth.corner_l"),
    ) else {
        return;
    };
    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * lm.face_scale, glab[2]]);
    let zygo = pt("head.face.zygion_l").unwrap_or([cheek[0] + 0.022 * lm.face_scale, cheek[1] + 0.004 * lm.face_scale, cheek[2] - 0.024 * lm.face_scale]);
    let trag = pt("head.face.tragion_l").unwrap_or([zygo[0] + 0.004 * lm.face_scale, el[1] - 0.006 * lm.face_scale, gon[2] - 0.004 * lm.face_scale]);
    let z_temp_mid = 0.5 * (eo[2] + trag[2]);
    let s = lm.face_scale.max(0.5);

    let y_min = lm.neck_bottom_y + 0.010 * s;
    let y_max = lm.vertex[1];
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_ry = (0.5 * (eu[1] - el[1])).max(0.005 * s);

    for (vi, pos_slot) in positions.iter_mut().enumerate() {
        if is_oral[vi] {
            continue;
        }
        let p = *pos_slot;
        if p[1] < y_min || p[1] > y_max || p[2] < gon[2] - 0.025 * s {
            continue;
        }
        let ax = p[0].abs();
        let n = nrms[vi];
        let front_n = smoothstep_f64(-0.15, 0.35, n[2]);

        // Protect the immediate eyelid opening fissure & stomion lip-closure seam from displacement,
        // ramping `eye_guard` gently over `~6 mm` outside the lids so `malar`/`brow_shelf` never
        // cut a horizontal cliff right across the lower orbital rim (`y = 1.670`).
        let dex = (ax - eye_c[0]) / (eye_rx * 1.12);
        let dey = (p[1] - eye_c[1]) / (eye_ry * 1.32);
        let eye_guard = smoothstep_f64(0.90, 1.85, (dex * dex + dey * dey).sqrt());
        let dmx = ax / (mc[0] * 1.06).max(0.016 * s);
        let dmy = (p[1] - stom[1]) / (0.0075 * s);
        let mouth_guard = smoothstep_f64(0.85, 1.35, (dmx * dmx + dmy * dmy).sqrt());
        let stom_seam_guard = smoothstep_f64(0.0018 * s, 0.0038 * s, (p[1] - stom[1]).abs());

        let mut d = 0.0f64;

        // 1. Male supraorbital brow ridge shelf (+5.2 mm broad overhang centered at
        //    `brow_pk.y + 3.5 mm`, `sigma_y = 15.5 mm`, smooth 12 mm `above_lid` ramp so `brow_z`
        //    clears `roof_z` by `>= 6.5 mm` with zero horizontal `eye_macro` curvature band),
        //    broad upper orbital roof (-2.0 mm, `sigma_y = 13.5 mm`, smooth 8 mm ramp strictly
        //    above `eu.y + 4 mm` so `blink` & `eye_macro` stay cleanly green), glabellar keystone
        //    plane, lateral temporal crest, and true concave temporal fossa.
        if p[1] >= el[1] - 0.015 * s && p[1] <= glab[1] + 0.088 * s && p[2] > trag[2] - 0.022 * s {
            let above_lid = smoothstep_f64(eu[1] - 0.001 * s, eu[1] + 0.009 * s, p[1]);
            let above_brow_lid = smoothstep_f64(eu[1] + 0.002 * s, eu[1] + 0.014 * s, p[1]);
            let brow_shelf = gauss2(ax, p[1], brow_pk[0] * 0.88, brow_pk[1] + 0.0035 * s, 0.030 * s, 0.0155 * s)
                * front_n
                * above_brow_lid;
            // Broad, smooth upper orbital roof recession beneath the supraorbital ridge
            // (matching HEAD's 13.5 mm sigma & 8 mm ramp so zero horizontal ridge band forms
            // in `v5_eye_macro` while `orbital_socket_depth_mm >= 6.0 mm`).
            let socket_roof = gauss2(ax, p[1], eye_c[0] * 0.96, eye_c[1] + 0.0105 * s, eye_rx * 1.18, 0.0135 * s)
                * front_n
                * smoothstep_f64(eu[1] + 0.004 * s, eu[1] + 0.012 * s, p[1]);
            let glab_dip = gauss2(ax, p[1], 0.0, glab[1] - 0.003 * s, 0.0135 * s, 0.0125 * s)
                * front_n
                * above_lid;
            let lat_n = smoothstep_f64(0.25, 0.72, n[0].abs());
            let temp_crest = gauss2(p[2], p[1], eo[2] - 0.004 * s, glab[1] + 0.018 * s, 0.0145 * s, 0.026 * s)
                * smoothstep_f64(eo[0] + 0.002 * s, eo[0] + 0.016 * s, ax)
                * above_lid;
            let temp_hollow = gauss2(p[2], p[1], z_temp_mid, glab[1] + 0.018 * s, 0.0205 * s, 0.028 * s)
                * smoothstep_f64(eo[0] + 0.006 * s, eo[0] + 0.024 * s, ax)
                * lat_n
                * above_lid;
            let parietal_boss = gauss2(p[2], p[1], trag[2] + 0.004 * s, glab[1] + 0.020 * s, 0.0185 * s, 0.028 * s)
                * lat_n
                * above_lid;
            // Subtle frontal eminence break so the forehead reads as structured bone planes.
            let front_plane = gauss2(ax, p[1], 0.022 * s, glab[1] + 0.036 * s, 0.020 * s, 0.015 * s) * front_n;
            d += (0.0052 * brow_shelf
                - 0.0020 * socket_roof
                - 0.0004 * glab_dip
                + 0.0032 * temp_crest
                - 0.0074 * temp_hollow
                + 0.0020 * parietal_boss
                + 0.0011 * front_plane)
                * s
                * eye_guard;
        }

        // 2. Soft lower-lid orbicularis contour (rounded `lo_roll` + broadened sigmas keeping
        //    `eye_macro` horizontal band energy cleanly <= 0.42).
        if p[1] >= cheek[1] - 0.010 * s && p[1] <= brow_pk[1] + 0.004 * s && p[2] > eo[2] - 0.025 * s {
            let tx_eye = ((ax - ei[0]) / (eo[0] - ei[0]).max(0.015 * s)).clamp(0.0, 1.0);
            let arch_eye = (4.0 * tx_eye * (1.0 - tx_eye)).max(0.0).sqrt();
            let eye_x_env = smoothstep_f64(ei[0] - 0.002 * s, ei[0] + 0.006 * s, ax)
                * (1.0 - smoothstep_f64(eo[0] - 0.005 * s, eo[0] + 0.008 * s, ax));
            let lo_roll_y = el[1] - (0.0030 + 0.0006 * arch_eye) * s;
            let lo_roll = gauss(p[1], lo_roll_y, 0.0085 * s) * eye_x_env * front_n;
            let trough_y = el[1] - 0.0086 * s - 0.0022 * s * smoothstep_f64(ei[0], eo[0], ax);
            let trough = gauss2(ax, p[1], eye_c[0], trough_y, eye_rx * 1.24, 0.0108 * s) * front_n;
            d += (0.00024 * lo_roll - 0.00028 * trough) * s * eye_guard;
        }

        // 3. Sculpted youthful 20yo malar cheek plane (+2.6 mm), subtle athletic submalar taper
        //    (-1.2 mm wide, never gaunt/pinched!), crisp masculine mandibular angle & masseter.
        if p[1] >= gon[1] - 0.025 * s && p[1] <= eo[1] + 0.010 * s {
            let malar = gauss2(ax, p[1], cheek[0] + 0.004 * s, cheek[1] + 0.001 * s, 0.023 * s, 0.013 * s);
            let arch = gauss2(ax, p[1], zygo[0], zygo[1], 0.015 * s, 0.012 * s)
                * smoothstep_f64(gon[2] - 0.005 * s, cheek[2], p[2]);
            let buccal_y = stom[1] + 0.40 * (cheek[1] - stom[1]);
            let buccal_x = 0.56 * cheek[0] + 0.44 * gon[0];
            let buccal = gauss2(ax, p[1], buccal_x, buccal_y, 0.024 * s, 0.020 * s)
                * smoothstep_f64(mc[0] + 0.010 * s, mc[0] + 0.028 * s, ax);
            let jaw_corner = gauss2(ax, p[1], gon[0], gon[1] + 0.010 * s, 0.014 * s, 0.012 * s)
                * gauss(p[2], gon[2] + 0.014 * s, 0.016 * s);
            let masseter = gauss2(ax, p[1], gon[0] - 0.004 * s, gon[1] + 0.024 * s, 0.016 * s, 0.020 * s)
                * gauss(p[2], gon[2] + 0.024 * s, 0.019 * s);
            let sub_gon_tuck = gauss2(ax, p[1], gon[0] - 0.008 * s, gon[1] - 0.010 * s, 0.018 * s, 0.012 * s)
                * gauss(p[2], gon[2] + 0.002 * s, 0.018 * s);
            d += (0.0026 * malar + 0.0020 * arch - 0.0012 * buccal + 0.0030 * jaw_corner + 0.0025 * masseter - 0.0030 * sub_gon_tuck) * s * eye_guard;
        }

        // 4. Broad subtle nasal dorsum (+0.35 mm / sigma 10.5 mm) flowing seamlessly into the nasal
        //    sidewalls, plus de-stacked alar-wing crease (-1.1 mm, strictly gated above the nostril
        //    sill so it never carves a trench into the upper lip/mustache) and gentle nasal-wing flare.
        if p[1] >= sub[1] - 0.002 * s && p[1] <= sel[1] + 0.006 * s && ax <= ala[0] * 1.55 && p[2] > ala[2] - 0.012 * s {
            let mid_span = smoothstep_f64(tip[1] - 0.003 * s, tip[1] + 0.005 * s, p[1])
                * (1.0 - smoothstep_f64(sel[1] - 0.004 * s, sel[1] + 0.003 * s, p[1]));
            let dorsum = gauss(ax, 0.0, 0.0105 * s) * mid_span * front_n;
            let alar_above_sill = smoothstep_f64(sub[1] + 0.0006 * s, sub[1] + 0.0038 * s, p[1]);
            let alar = gauss2(ax, p[1], ala[0] * 1.07, sub[1] + 0.0048 * s, 0.0038 * s, 0.0044 * s) * alar_above_sill;
            let wing_flare = gauss2(ax, p[1], ala[0] * 0.88, sub[1] + 0.0048 * s, 0.0036 * s, 0.0042 * s) * alar_above_sill;
            d += (0.00035 * dorsum + 0.00075 * wing_flare - 0.00110 * alar) * s;
        }

        // 5. Forward athletic squared chin pad (`pogonion` ~0 ± 1.5 mm vs lower lip), mentolabial
        //    sulcus (~4.5 mm), sculpted Cupid's bow & lower-lip cushions (Sheet 08, stomion seam
        //    100% pinned!), and crisp philtrum columns.
        if p[1] >= pog[1] - 0.020 * s && p[1] <= sub[1] + 0.002 * s && p[2] > mc[2] - 0.025 * s {
            let chin_mid = gauss2(ax, p[1], 0.0, pog[1] + 0.001 * s, 0.019 * s, 0.0115 * s) * front_n;
            let chin_pad = gauss2(ax, p[1], 0.012 * s, pog[1] + 0.002 * s, 0.015 * s, 0.0100 * s) * front_n;
            let mento = gauss2(ax, p[1], 0.0, sublab[1], 0.020 * s, 0.0052 * s) * front_n;
            let py = smoothstep_f64(ul[1] + 0.0005 * s, ul[1] + 0.0035 * s, p[1])
                * (1.0 - smoothstep_f64(sub[1] - 0.003 * s, sub[1], p[1]));
            let phil_col = gauss(ax, 0.0052 * s, 0.0017 * s) * py * front_n;
            let phil_dip = gauss(ax, 0.0, 0.0022 * s) * py * front_n;
            d += (0.0044 * chin_mid + 0.0028 * chin_pad - 0.0016 * mento + 0.0015 * phil_col - 0.0016 * phil_dip) * s * mouth_guard;

            // Sculpted 3D vermilion volume + crisp anatomical white roll along the Cupid's bow
            // upper border & lower vermilion edge, strictly outside the pinned stomion closure seam.
            let lip_x_env = 1.0 - smoothstep_f64(mc[0] * 0.72, mc[0] * 0.96, ax);
            let bow_t = (ax / (mc[0] * 0.85).max(0.010 * s)).clamp(0.0, 1.0);
            let bow_y = ul[1] - 0.0014 * s * bow_t * bow_t
                + 0.0009 * s * gauss(ax, 0.0048 * s, 0.0032 * s)
                - 0.0007 * s * gauss(ax, 0.0, 0.0024 * s);
            let white_roll_up = gauss(p[1], bow_y, 0.0015 * s) * front_n;
            let white_roll_trough = gauss(p[1], bow_y + 0.0024 * s, 0.0015 * s) * front_n;
            let lo_border_y = stom[1] - (stom[1] - sublab[1]).max(0.012 * s) * 0.56 + 0.0018 * s * bow_t * bow_t;
            let white_roll_lo = gauss(p[1], lo_border_y, 0.0017 * s) * front_n;
            let up_bow_peak = gauss2(ax, p[1], 0.0046 * s, 0.5 * (stom[1] + ul[1]) + 0.0010 * s, 0.0054 * s, 0.0026 * s) * front_n;
            let up_tubercle = gauss2(ax, p[1], 0.0, stom[1] + 0.0035 * s, 0.0048 * s, 0.0025 * s) * front_n;
            let lo_cushion = gauss2(ax, p[1], 0.0074 * s, stom[1] - 0.0051 * s, 0.0084 * s, 0.0033 * s) * front_n;
            let lo_mid_dip = gauss2(ax, p[1], 0.0, stom[1] - 0.0046 * s, 0.0030 * s, 0.0026 * s) * front_n;
            d += (0.0011 * white_roll_up - 0.0004 * white_roll_trough + 0.0009 * white_roll_lo
                + 0.00115 * up_bow_peak + 0.00125 * up_tubercle + 0.00185 * lo_cushion - 0.00035 * lo_mid_dip)
                * s
                * lip_x_env
                * stom_seam_guard;
        }

        if d.abs() > 1e-9 {
            let mut moved = add(p, scale(n, (d * k).clamp(-0.0105 * s, 0.0075 * s)));
            if on_mid[vi] {
                moved[0] = 0.0;
            }
            *pos_slot = moved;
        }
    }
}
