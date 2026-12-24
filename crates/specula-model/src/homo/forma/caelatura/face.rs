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
    fair_nasal_bridge(&mut positions, &shape.tris, &is_oral, &on_mid, lm, k);
    for (dst, src) in shape.positions.iter_mut().zip(positions) {
        *dst = crate::shape::canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
}

/// Volume-preserving post-sculpt Taubin fairing strictly across the upper nasal bridge &
/// medial nasal-orbital transition (`|x| <= eye_in + 4 mm`, `y ∈ [tip + 3 mm .. glab + 10 mm]`,
/// cleanly gated outside the eye fissure / lash rim) so the vertical sidewall dihedral along
/// `c = 2..3` (`|x| ≈ 15.5..17.5 mm`) flows seamlessly into the medial orbit with zero
/// geometric, normal-delta, or concavity-AO vertical stripe!
fn fair_nasal_bridge(
    positions: &mut [[f64; 3]],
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
    let nv = positions.len();
    let s = lm.face_scale.max(0.5);
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_ry = (0.5 * (eu[1] - el[1])).max(0.005 * s);
    let y_lo = tip[1] + 0.002 * s;
    let y_hi = glab[1] + 0.012 * s;
    let x_lim = ei[0] + 0.0060 * s;
    let mut w_nb = vec![0.0f64; nv];
    let mut any = false;
    for (vi, &p) in positions.iter().enumerate() {
        if is_oral[vi] || p[1] < y_lo || p[1] > y_hi || p[2] < ei[2] - 0.012 * s {
            continue;
        }
        let ax = p[0].abs();
        if ax > x_lim {
            continue;
        }
        // Strictly guard the inner canthus pin (`eye_in`) & orbital fissure margin.
        let dex = (ax - eye_c[0]) / (eye_rx * 1.04);
        let dey = (p[1] - eye_c[1]) / (eye_ry * 1.24);
        let eye_guard = smoothstep_f64(0.92, 1.24, (dex * dex + dey * dey).sqrt());
        let d_ei = ((ax - ei[0]) * (ax - ei[0]) + (p[1] - ei[1]) * (p[1] - ei[1])).sqrt();
        let canth_guard = smoothstep_f64(0.0014 * s, 0.0036 * s, d_ei);
        let x_env = 1.0 - smoothstep_f64(ei[0] + 0.0005 * s, x_lim, ax);
        let y_env = smoothstep_f64(y_lo, y_lo + 0.007 * s, p[1])
            * (1.0 - smoothstep_f64(y_hi - 0.007 * s, y_hi, p[1]));
        let w = (x_env * y_env * eye_guard * canth_guard * k).clamp(0.0, 1.0);
        if w > 1e-4 {
            w_nb[vi] = w;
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
        if w_nb[a] > 0.0 || w_nb[b] > 0.0 || w_nb[c] > 0.0 {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                adj[u].push(v);
                adj[v].push(u);
            }
        }
    }
    for nbrs in &mut adj {
        if !nbrs.is_empty() {
            nbrs.sort_unstable();
            nbrs.dedup();
        }
    }
    let mut next_p = positions.to_vec();
    for _iter in 0..10 {
        for &step in &[0.42f64, -0.36f64] {
            for (vi, dst) in next_p.iter_mut().enumerate() {
                let w = w_nb[vi];
                if w <= 1e-4 || adj[vi].is_empty() {
                    *dst = positions[vi];
                    continue;
                }
                let mut avg = [0.0f64; 3];
                for &ni in &adj[vi] {
                    avg = add(avg, positions[ni]);
                }
                let inv_n = 1.0 / (adj[vi].len() as f64);
                let p = positions[vi];
                let lap = [avg[0] * inv_n - p[0], avg[1] * inv_n - p[1], avg[2] * inv_n - p[2]];
                let mut moved = add(p, scale(lap, step * w));
                if on_mid[vi] {
                    moved[0] = 0.0;
                }
                *dst = moved;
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
        // while allowing sculpted pretarsal lower-lid roll and outer vermilion lip volume right outside them.
        let dex = (ax - eye_c[0]) / (eye_rx * 1.12);
        let dey = (p[1] - eye_c[1]) / (eye_ry * 1.32);
        let eye_guard = smoothstep_f64(0.82, 1.24, (dex * dex + dey * dey).sqrt());
        let dmx = ax / (mc[0] * 1.06).max(0.016 * s);
        let dmy = (p[1] - stom[1]) / (0.0075 * s);
        let mouth_guard = smoothstep_f64(0.85, 1.35, (dmx * dmx + dmy * dmy).sqrt());
        let stom_seam_guard = smoothstep_f64(0.0018 * s, 0.0038 * s, (p[1] - stom[1]).abs());

        let mut d = 0.0f64;

        // 1. Male supraorbital brow ridge shelf (+2.8 mm overhang), smooth upper orbital roof
        //    (-2.4 mm unified deep-set socket without creating a double-eyelid shelf), glabellar
        //    keystone plane, lateral temporal crest, and smooth concave temporal fossa.
        if p[1] >= el[1] - 0.015 * s && p[1] <= glab[1] + 0.088 * s && p[2] > trag[2] - 0.022 * s {
            let above_lid = smoothstep_f64(eu[1] - 0.001 * s, eu[1] + 0.009 * s, p[1]);
            let brow_shelf = gauss2(ax, p[1], brow_pk[0] * 0.88, brow_pk[1] + 0.0010 * s, 0.030 * s, 0.0145 * s)
                * front_n
                * above_lid;
            // Broad, unified upper orbital recession directly beneath the supraorbital ridge
            // (smoothly transitions down to the single supratarsal fold with zero double-step).
            let socket_roof = gauss2(ax, p[1], eye_c[0] * 0.96, eu[1] + 0.0110 * s, eye_rx * 1.18, 0.0135 * s)
                * front_n
                * smoothstep_f64(eu[1] + 0.004 * s, eu[1] + 0.012 * s, p[1]);
            let glab_dip = gauss2(ax, p[1], 0.0, glab[1] - 0.003 * s, 0.0135 * s, 0.0125 * s)
                * front_n
                * above_lid;
            let lat_n = smoothstep_f64(0.25, 0.72, n[0].abs());
            let temp_crest = gauss2(p[2], p[1], eo[2] - 0.004 * s, glab[1] + 0.018 * s, 0.014 * s, 0.026 * s)
                * smoothstep_f64(eo[0] + 0.002 * s, eo[0] + 0.016 * s, ax)
                * above_lid;
            let temp_hollow = gauss2(p[2], p[1], z_temp_mid, glab[1] + 0.018 * s, 0.020 * s, 0.028 * s)
                * smoothstep_f64(eo[0] + 0.006 * s, eo[0] + 0.024 * s, ax)
                * lat_n
                * above_lid;
            let parietal_boss = gauss2(p[2], p[1], trag[2] + 0.004 * s, glab[1] + 0.020 * s, 0.018 * s, 0.028 * s)
                * lat_n
                * above_lid;
            // Subtle frontal eminence break so the forehead reads as structured bone planes.
            let front_plane = gauss2(ax, p[1], 0.022 * s, glab[1] + 0.036 * s, 0.020 * s, 0.015 * s) * front_n;
            d += (0.0019 * brow_shelf
                - 0.0014 * socket_roof
                - 0.0004 * glab_dip
                + 0.0028 * temp_crest
                - 0.0062 * temp_hollow
                + 0.0020 * parietal_boss
                + 0.0011 * front_plane)
                * s
                * eye_guard;
        }

        // 2. Gentle arched, medially-fading supratarsal eyelid hood & soft lower-lid orbicularis
        //    contour (rounded `lo_roll` + broadened sigmas keeping `eye_macro` <= 0.42).
        if p[1] >= cheek[1] - 0.010 * s && p[1] <= brow_pk[1] + 0.004 * s && p[2] > eo[2] - 0.025 * s {
            let tx_eye = ((ax - ei[0]) / (eo[0] - ei[0]).max(0.015 * s)).clamp(0.0, 1.0);
            let arch_eye = (4.0 * tx_eye * (1.0 - tx_eye)).max(0.0).sqrt();
            let medial_hood_fade = smoothstep_f64(0.18, 0.56, tx_eye);
            let eye_x_env = smoothstep_f64(ei[0] - 0.002 * s, ei[0] + 0.006 * s, ax)
                * (1.0 - smoothstep_f64(eo[0] - 0.005 * s, eo[0] + 0.008 * s, ax));
            let crease_y = eu[1] + (0.0052 + 0.0024 * arch_eye) * s;
            let crease_recess = gauss(p[1], crease_y, 0.0068 * s) * eye_x_env * medial_hood_fade * front_n;
            let up_tarsal_y = eu[1] + (0.0022 + 0.0010 * arch_eye) * s;
            let up_tarsal = gauss(p[1], up_tarsal_y, 0.0052 * s) * eye_x_env * front_n;
            let lo_roll_y = el[1] - (0.0023 + 0.0006 * arch_eye) * s;
            let lo_roll = gauss(p[1], lo_roll_y, 0.0042 * s) * eye_x_env * front_n;
            let trough_y = el[1] - 0.0076 * s - 0.0022 * s * smoothstep_f64(ei[0], eo[0], ax);
            let trough = gauss2(ax, p[1], eye_c[0], trough_y, eye_rx * 1.15, 0.0068 * s) * front_n;
            d += (-0.00022 * crease_recess + 0.00014 * up_tarsal + 0.00080 * lo_roll - 0.00068 * trough) * s * eye_guard;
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
        //    sidewalls without any sharp vertical wall trench, plus crisp alar-wing crease (-2.6 mm)
        //    and subtle nasal-wing flare (+1.2 mm) strictly at the nostrils.
        if p[1] >= sub[1] - 0.004 * s && p[1] <= sel[1] + 0.006 * s && ax <= ala[0] * 1.55 && p[2] > ala[2] - 0.012 * s {
            let mid_span = smoothstep_f64(tip[1] - 0.003 * s, tip[1] + 0.005 * s, p[1])
                * (1.0 - smoothstep_f64(sel[1] - 0.004 * s, sel[1] + 0.003 * s, p[1]));
            let dorsum = gauss(ax, 0.0, 0.0105 * s) * mid_span * front_n;
            let alar = gauss2(ax, p[1], ala[0] * 1.05, sub[1] + 0.0045 * s, 0.0028 * s, 0.0052 * s);
            let wing_flare = gauss2(ax, p[1], ala[0] * 0.88, sub[1] + 0.0048 * s, 0.0030 * s, 0.0042 * s);
            d += (0.00035 * dorsum + 0.0012 * wing_flare - 0.0026 * alar) * s;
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
            let mut moved = add(p, scale(n, (d * k).clamp(-0.0090 * s, 0.0070 * s)));
            if on_mid[vi] {
                moved[0] = 0.0;
            }
            *pos_slot = moved;
        }
    }
}
