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

/// Applies deterministic 3D facial bone & muscular plane relief along base normals.
pub(in super::super) fn apply_face_sculpture(
    mesh: &mut BodyQuadMesh,
    lm: &HeadLandmarks,
    muscle: f64,
) {
    let k = muscle.clamp(0.0, 1.0);
    if k <= 1e-4 {
        return;
    }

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
    let s = lm.face_scale.max(0.5);

    // Mark oral vertices so we never disturb the watertight mouth seam or interior oral cavity.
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
    let y_min = lm.neck_bottom_y + 0.010 * s;
    let y_max = lm.vertex[1];
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_ry = (0.5 * (eu[1] - el[1])).max(0.005 * s);

    for (vi, v) in mesh.verts.iter_mut().enumerate() {
        if is_oral[vi] {
            continue;
        }
        let p = v.pos;
        if p[1] < y_min || p[1] > y_max || p[2] < gon[2] - 0.025 * s {
            continue;
        }
        let ax = p[0].abs();
        let n = nrms[vi];
        let front_n = smoothstep_f64(-0.15, 0.35, n[2]);

        // Protect the immediate eyelid opening seam and lip-closure seam from displacement.
        let dex = (ax - eye_c[0]) / (eye_rx * 1.18);
        let dey = (p[1] - eye_c[1]) / (eye_ry * 1.65);
        let eye_guard = smoothstep_f64(0.85, 1.38, (dex * dex + dey * dey).sqrt());
        let dmx = ax / (mc[0] * 1.08).max(0.016 * s);
        let dmy = (p[1] - stom[1]) / (0.0085 * s);
        let mouth_guard = smoothstep_f64(0.85, 1.40, (dmx * dmx + dmy * dmy).sqrt());

        let mut d = 0.0f64;

        // 1. Supraorbital brow ridge shelf, glabellar plane recess & lateral temporal crest.
        //    Smooth vertical window (no hard cutoff at `eu[1]`) so the brow plane blends C1-smoothly
        //    into the upper orbital rim with zero horizontal shading seam.
        if p[1] >= el[1] - 0.015 * s && p[1] <= glab[1] + 0.085 * s && p[2] > eo[2] - 0.055 * s {
            let above_lid = smoothstep_f64(eu[1] - 0.004 * s, eu[1] + 0.009 * s, p[1]);
            let brow_shelf = gauss2(ax, p[1], brow_pk[0] * 0.92, brow_pk[1] - 0.001 * s, 0.025 * s, 0.0105 * s)
                * front_n
                * above_lid;
            let glab_dip = gauss2(ax, p[1], 0.0, glab[1] - 0.002 * s, 0.0085 * s, 0.011 * s)
                * front_n
                * above_lid;
            let temp_crest = gauss2(ax, p[1], eo[0] + 0.014 * s, glab[1] + 0.022 * s, 0.009 * s, 0.024 * s)
                * above_lid;
            let temp_hollow = gauss2(ax, p[1], eo[0] + 0.028 * s, glab[1] + 0.016 * s, 0.013 * s, 0.024 * s)
                * above_lid;
            d += (0.0018 * brow_shelf - 0.0008 * glab_dip + 0.0010 * temp_crest - 0.0011 * temp_hollow) * s * eye_guard;
        }

        // 2. Infraorbital tear-trough hollow separating lower eyelid from zygomatic cheek plane.
        if p[1] >= cheek[1] - 0.010 * s && p[1] <= el[1] && p[2] > eo[2] - 0.025 * s {
            let trough_y = el[1] - 0.0075 * s - 0.003 * s * smoothstep_f64(ei[0], eo[0], ax);
            let trough = gauss2(ax, p[1], eye_c[0], trough_y, eye_rx * 0.92, 0.0042 * s) * front_n;
            d -= 0.0014 * s * trough * eye_guard;
        }

        // 3. Zygomatic arch (cheekbone ridge), submalar buccal hollow & crisp mandibular jawline.
        if p[1] >= gon[1] - 0.025 * s && p[1] <= eo[1] + 0.010 * s {
            let malar = gauss2(ax, p[1], cheek[0] + 0.006 * s, cheek[1] + 0.002 * s, 0.019 * s, 0.012 * s);
            let arch = gauss2(ax, p[1], zygo[0], zygo[1], 0.012 * s, 0.011 * s)
                * smoothstep_f64(gon[2] - 0.005 * s, cheek[2], p[2]);
            let buccal_y = stom[1] + 0.42 * (cheek[1] - stom[1]);
            let buccal_x = 0.56 * cheek[0] + 0.44 * gon[0];
            let buccal = gauss2(ax, p[1], buccal_x, buccal_y, 0.018 * s, 0.015 * s)
                * smoothstep_f64(mc[0] + 0.008 * s, mc[0] + 0.024 * s, ax);
            let jaw_corner = gauss2(ax, p[1], gon[0], gon[1] + 0.004 * s, 0.014 * s, 0.013 * s)
                * gauss(p[2], gon[2] + 0.008 * s, 0.018 * s);
            d += (0.0020 * malar + 0.0014 * arch - 0.0021 * buccal + 0.0018 * jaw_corner) * s * eye_guard;
        }

        // 4. Carved 16 mm nasal bridge dorsum bevel, lateral nasal wall recession & alar crease.
        if p[1] >= sub[1] - 0.004 * s && p[1] <= sel[1] + 0.004 * s && ax <= ala[0] * 1.45 && p[2] > ala[2] - 0.010 * s {
            let y_t = ((p[1] - tip[1]) / (sel[1] - tip[1]).max(0.020 * s)).clamp(0.0, 1.0);
            let mid_span = smoothstep_f64(tip[1] - 0.002 * s, tip[1] + 0.006 * s, p[1])
                * (1.0 - smoothstep_f64(sel[1] - 0.005 * s, sel[1] + 0.002 * s, p[1]));
            let dorsum = gauss(ax, 0.0, 0.0052 * s) * mid_span * front_n;
            let wall_x = (0.0082 - 0.0012 * y_t) * s;
            let wall = gauss(ax, wall_x, 0.0032 * s) * mid_span * front_n;
            let alar = gauss2(ax, p[1], ala[0] * 1.06, sub[1] + 0.0045 * s, 0.0032 * s, 0.0055 * s);
            d += (0.0010 * dorsum - 0.0009 * wall - 0.0013 * alar) * s;
        }

        // 5. Athletic squared chin pad (`pogonion`), mentolabial sulcus & philtrum twin columns.
        if p[1] >= pog[1] - 0.018 * s && p[1] <= sub[1] + 0.002 * s && p[2] > mc[2] - 0.020 * s {
            let chin_pad = gauss2(ax, p[1], 0.009 * s, pog[1] + 0.002 * s, 0.015 * s, 0.010 * s) * front_n;
            let mento = gauss2(ax, p[1], 0.0, sublab[1], 0.017 * s, 0.0042 * s) * front_n;
            let py = smoothstep_f64(ul[1] + 0.001 * s, ul[1] + 0.004 * s, p[1])
                * (1.0 - smoothstep_f64(sub[1] - 0.003 * s, sub[1], p[1]));
            let phil_col = gauss(ax, 0.0055 * s, 0.0022 * s) * py * front_n;
            let phil_dip = gauss(ax, 0.0, 0.0028 * s) * py * front_n;
            d += (0.0016 * chin_pad - 0.0012 * mento + 0.0006 * phil_col - 0.0007 * phil_dip) * s * mouth_guard;
        }

        if d.abs() > 1e-9 {
            let mut moved = add(p, scale(n, (d * k).clamp(-0.0032 * s, 0.0032 * s)));
            if v.on_midline {
                moved[0] = 0.0;
            }
            v.pos = moved;
        }
    }
}
