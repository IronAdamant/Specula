//! Leg, ankle, heel, instep, and 5-toe foot cage builder.

use super::*;

mod hero_foot;
mod standard_foot;

/// Left leg UV island: `u in [0.52, 0.74]` (inner-medial seam at `k = 1`), `v in [0.02, 0.30]`.
pub(super) const LEG_U0: f64 = 0.52;
pub(super) const LEG_U1: f64 = 0.74;
pub(super) const LEG_SEAM_K: usize = 1;

// Branch: Leg (12-vert rings) + Foot + 5 Distinct Toes

#[allow(clippy::too_many_arguments)]
pub(super) fn build_leg_and_foot(
    mesh: &mut BodyQuadMesh,
    nails: &mut BodyQuadMesh,
    r0: [usize; 12],
    sk: &MorphedSkeleton,
    foot: &pes::Foot,
    y_crotch: f64,
    hip_x: f64,
    s_h: f64,
    t_furrow: f64,
    t_lower: f64,
    subdiv: u32,
    thigh_r_raw: f64,
    lower_thigh_r_raw: f64,
    calf_r_raw: f64,
    ankle_r_raw: f64,
    malleoli_rx_raw: f64,
    inner_x: f64,
    skin_c: Rgba,
    hero_detail: bool,
) -> ([usize; 12], [[usize; 12]; 2]) {
    // Ring angles matching `r0[0..12]` order (inner-front -> inner -> inner-back -> back -> outer -> front):
    // (dx_coeff along +X lateral, dz_coeff along +Z forward).
    const LEG_ANG: [f64; 12] = [
        145.0, 180.0, 215.0, // 0,1,2: medial (inner thigh: -X)
        248.0, 282.0, 315.0, // 3,4,5: posterior (-Z)
        350.0, 25.0,         // 6,7: lateral (+X)
        52.0, 78.0, 102.0, 124.0, // 8,9,10,11: anterior (+Z)
    ];
    // Ankle malleoli: distinct medial (k=1) & lateral (k=6) malleoli + posterior Achilles + recessed retromalleolar hollows (k=2,5).
    const PROF_MALLEOLI: [f64; 12] = [0.96, 1.05, 0.88, 1.0, 1.0, 0.88, 1.05, 0.98, 0.99, 1.03, 1.03, 0.97];
    // ESTIMATE (FORM_MEND 2.4, judged on the clay pictures): the kneecap as a boss in front
    // (k = 9, 10), the hollows beside it (k = 8, 11), the condyles at the sides (k = 1, 6).
    const PROF_PATELLA: [f64; 12] = [1.0, 1.03, 1.0, 1.0, 1.0, 1.0, 1.03, 1.0, 0.98, 1.05, 1.05, 0.98];
    // Domain 1 anatomical 12-gon leg cross-section profiles (hero tier only; perimeter-normalized
    // via `ring_tape_after` so ANSUR II thigh/calf/ankle girths stay exact):
    // - Mid-thigh: rectus femoris crown (k=9,10), vastus lateralis sweep (k=6,7), flanking grooves (k=8,11).
    const PROF_THIGH_MID: [f64; 12] = [0.98, 0.99, 0.99, 1.00, 1.00, 1.00, 1.04, 1.04, 0.95, 1.06, 1.05, 0.95];
    // - Lower thigh VMO: distinct vastus medialis teardrop bulge (k=0,1,11) above medial patella.
    const PROF_THIGH_VMO: [f64; 12] = [1.06, 1.06, 1.00, 0.99, 0.99, 0.99, 1.02, 1.01, 0.96, 1.04, 1.03, 1.04];
    // - Upper/mid calf: bilobed medial (k=2,3) & lateral (k=5) gastrocnemius heads + central cleft (k=4) + tibial crest (k=9).
    const PROF_CALF_GASTROC: [f64; 12] = [0.98, 1.02, 1.04, 1.08, 0.96, 1.10, 1.00, 0.98, 0.97, 1.04, 1.02, 0.98];
    // - Mid-lower calf soleus transition.
    const PROF_CALF_SOLEUS: [f64; 12] = [0.98, 1.01, 1.02, 1.04, 0.98, 1.04, 1.00, 0.98, 0.97, 1.04, 1.02, 0.98];
    // - Lower shin / Achilles: narrow posterior Achilles ridge (k=4) + retro-malleolar hollows (k=2,3,5) + anterior tibial crest (k=9).
    const PROF_CALF_ACHILLES: [f64; 12] = [0.97, 1.00, 0.91, 0.93, 1.06, 0.91, 1.00, 0.98, 0.98, 1.04, 1.02, 0.98];

    // Exact 12-gon Catmull-Clark horizontal radial pre-boost computed directly from `LEG_ANG`
    // (the malleoli's ring, which is not fitted to a tape).
    let cc_leg = cc_ring_factor(&LEG_ANG, subdiv);
    let ankle_r = ankle_r_raw * cc_leg;
    let malleoli_rx = malleoli_rx_raw * cc_leg;
    // MEASURED girths (ANSUR II) that the leg's tapes hold after subdivision.
    let tau = 2.0 * dmath::PI;
    let g_thigh = tau * thigh_r_raw;
    let g_lower = tau * lower_thigh_r_raw;
    let g_calf = tau * calf_r_raw;
    let g_ankle = tau * ankle_r_raw;
    let thigh_vec = sub(sk.knee, sk.hip);
    let shin_vec = sub(sk.ankle, sk.knee);
    let leg_u = |k: usize| LEG_U0 + (LEG_U1 - LEG_U0) * (((k + 12 - LEG_SEAM_K) % 12) as f64 / 12.0);

    // A ring's section (FORM_MEND 2.4): half sizes out (+X) and in (−X), in front (+Z) and
    // behind (−Z), and squareness `p`, as a superellipse quadrant by quadrant.
    #[derive(Clone, Copy)]
    struct LegSec {
        out: f64,
        inn: f64,
        front: f64,
        back: f64,
        p: f64,
    }
    let sec_pts = |s: LegSec, prof: Option<&[f64; 12]>| -> [[f64; 2]; 12] {
        let pow = |v: f64| {
            let a = v.abs();
            if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / s.p) }
        };
        let mut out = [[0.0; 2]; 12];
        for (k, &deg) in LEG_ANG.iter().enumerate() {
            let (sn, cs) = dmath::sin_cos_deg(deg); // cs = +X, sn = +Z
            let a = if cs >= 0.0 { s.out } else { s.inn };
            let b = if sn >= 0.0 { s.front } else { s.back };
            let m = prof.map_or(1.0, |p| p[k]);
            out[k] = [a * pow(cs) * m, b * pow(sn) * m];
        }
        out
    };
    let push_ring = |mesh: &mut BodyQuadMesh, c: [f64; 2], y: f64, pts: &[[f64; 2]; 12], y_malleoli: bool, wgt: &[(u8, f64)], v_uv: f64| -> [usize; 12] {
        let mut ring = [0usize; 12];
        for k in 0..12 {
            let x = (c[0] + pts[k][0]).max(inner_x * 0.85);
            let z = c[1] + pts[k][1];
            let mut yk = y;
            if y_malleoli {
                // Anatomical asymmetry: medial malleolus sits slightly higher (+3.5 mm), lateral lower (-3.5 mm).
                if k == 1 {
                    yk += 0.0035 * s_h;
                } else if k == 6 {
                    yk -= 0.0035 * s_h;
                }
            }
            ring[k] = mesh.push_vert(BVert::new_uv([x, yk, z], skin_c, wgt, [leg_u(k), v_uv]));
        }
        ring
    };

    // The rings from the gluteal furrow to the ankle. `T0` (the thigh's top) is as broad as the
    // half hip allows; every other ring is a shape of unit size centred on the bone, moved by
    // `(dx, dz)` of its radius and scaled until its tape after subdivision is its girth.
    let thigh_at = |t: f64| add(sk.hip, scale(thigh_vec, t));
    let shin_at = |t: f64| add(sk.knee, scale(shin_vec, t));
    let mut t0 = thigh_at(t_furrow);
    t0[1] = t0[1].min(y_crotch - 0.014 * s_h);
    // ESTIMATE: the thigh is fullest in its upper half (FORM_MEND 2.4), 0.4 of the way from the
    // furrow to the lower thigh's station.
    let t_mid = t_furrow + 0.40 * (t_lower - t_furrow);
    let mut t1 = thigh_at(t_mid);
    t1[1] = t1[1].min(t0[1] - 0.032 * s_h);

    struct LegStation<'a> {
        at: D3,
        sec: LegSec,
        dx: f64,
        dz: f64,
        girth: f64,
        prof: Option<&'a [f64; 12]>,
        wgt: &'a [(u8, f64)],
        v: f64,
    }
    let sec = |out: f64, inn: f64, front: f64, back: f64, p: f64| LegSec { out, inn, front, back, p };
    let (stations, knee_station): (Vec<LegStation<'_>>, usize) = if !hero_detail {
        (
            vec![
                LegStation { at: t1, sec: sec(1.0, 1.0, 1.10, 1.0, 2.0), dx: -0.12, dz: 0.11, girth: 0.60 * g_thigh + 0.40 * g_lower, prof: None, wgt: &[(BONE_HIPS, 0.04), (BONE_THIGH_L, 0.96)], v: 0.252 },
                LegStation { at: thigh_at(t_lower), sec: sec(0.94, 1.08, 1.03, 0.94, 2.0), dx: 0.0, dz: 0.03, girth: g_lower, prof: None, wgt: &[(BONE_THIGH_L, 0.94), (BONE_SHIN_L, 0.06)], v: 0.228 },
                LegStation { at: thigh_at(t_lower + 0.35 * (1.0 - t_lower)), sec: sec(1.0, 1.06, 1.02, 0.92, 2.2), dx: 0.0, dz: 0.05, girth: 0.975 * g_lower, prof: None, wgt: &[(BONE_THIGH_L, 0.82), (BONE_SHIN_L, 0.18)], v: 0.208 },
                LegStation { at: sk.knee, sec: sec(1.0, 1.0, 0.98, 0.80, 2.3), dx: 0.0, dz: 0.06, girth: 0.93 * g_lower, prof: Some(&PROF_PATELLA), wgt: &[(BONE_THIGH_L, 0.50), (BONE_SHIN_L, 0.50)], v: 0.192 },
                LegStation { at: shin_at(0.11), sec: sec(0.92, 0.95, 0.92, 1.02, 2.0), dx: 0.0, dz: -0.02, girth: 0.94 * g_calf, prof: None, wgt: &[(BONE_THIGH_L, 0.18), (BONE_SHIN_L, 0.82)], v: 0.175 },
                LegStation { at: shin_at(0.30), sec: sec(0.92, 1.10, 0.86, 1.20, 2.0), dx: 0.0, dz: -0.06, girth: g_calf, prof: None, wgt: &[(BONE_THIGH_L, 0.05), (BONE_SHIN_L, 0.95)], v: 0.152 },
                LegStation { at: shin_at(0.47), sec: sec(0.84, 1.10, 0.86, 1.10, 2.0), dx: 0.0, dz: -0.05, girth: 0.86 * g_calf, prof: None, wgt: &[(BONE_SHIN_L, 1.0)], v: 0.140 },
                LegStation { at: shin_at(0.68), sec: sec(0.90, 0.92, 0.98, 1.10, 2.0), dx: 0.0, dz: 0.0, girth: 1.15 * g_ankle, prof: None, wgt: &[(BONE_SHIN_L, 1.0)], v: 0.124 },
                LegStation { at: shin_at(0.92), sec: sec(0.80, 0.82, 1.02, 1.12, 2.0), dx: 0.0, dz: 0.0, girth: g_ankle, prof: None, wgt: &[(BONE_SHIN_L, 0.80), (BONE_FOOT_L, 0.20)], v: 0.110 },
            ],
            3,
        )
    } else {
        let p_low = thigh_at(t_lower);
        let p_ta = lerp3(t0, p_low, 0.33);
        let p_tb = lerp3(t0, p_low, 0.67);
        (
            vec![
                LegStation { at: p_ta, sec: sec(1.02, 1.00, 1.11, 1.00, 2.0), dx: -0.10, dz: 0.10, girth: 0.70 * g_thigh + 0.30 * g_lower, prof: Some(&PROF_THIGH_MID), wgt: &[(BONE_HIPS, 0.05), (BONE_THIGH_L, 0.95)], v: 0.260 },
                LegStation { at: p_tb, sec: sec(1.00, 1.02, 1.08, 0.97, 2.0), dx: -0.05, dz: 0.07, girth: 0.36 * g_thigh + 0.64 * g_lower, prof: Some(&PROF_THIGH_MID), wgt: &[(BONE_THIGH_L, 1.0)], v: 0.244 },
                LegStation { at: p_low, sec: sec(0.96, 1.08, 1.04, 0.94, 2.0), dx: 0.0, dz: 0.03, girth: g_lower, prof: Some(&PROF_THIGH_VMO), wgt: &[(BONE_THIGH_L, 0.94), (BONE_SHIN_L, 0.06)], v: 0.228 },
                LegStation { at: thigh_at(t_lower + 0.45 * (1.0 - t_lower)), sec: sec(0.99, 1.07, 1.02, 0.90, 2.15), dx: 0.0, dz: 0.05, girth: 0.97 * g_lower, prof: Some(&PROF_THIGH_VMO), wgt: &[(BONE_THIGH_L, 0.80), (BONE_SHIN_L, 0.20)], v: 0.209 },
                LegStation { at: sk.knee, sec: sec(1.0, 1.0, 0.98, 0.80, 2.3), dx: 0.0, dz: 0.06, girth: 0.93 * g_lower, prof: Some(&PROF_PATELLA), wgt: &[(BONE_THIGH_L, 0.50), (BONE_SHIN_L, 0.50)], v: 0.190 },
                LegStation { at: shin_at(0.13), sec: sec(0.92, 0.96, 0.92, 1.04, 2.0), dx: 0.0, dz: -0.02, girth: 0.95 * g_calf, prof: Some(&PROF_CALF_SOLEUS), wgt: &[(BONE_THIGH_L, 0.16), (BONE_SHIN_L, 0.84)], v: 0.178 },
                LegStation { at: shin_at(0.28), sec: sec(0.94, 1.10, 0.86, 1.20, 2.0), dx: 0.0, dz: -0.06, girth: g_calf, prof: Some(&PROF_CALF_GASTROC), wgt: &[(BONE_THIGH_L, 0.03), (BONE_SHIN_L, 0.97)], v: 0.164 },
                LegStation { at: shin_at(0.42), sec: sec(0.90, 1.11, 0.86, 1.16, 2.0), dx: 0.0, dz: -0.06, girth: 0.93 * g_calf, prof: Some(&PROF_CALF_GASTROC), wgt: &[(BONE_SHIN_L, 1.0)], v: 0.151 },
                LegStation { at: shin_at(0.58), sec: sec(0.87, 0.98, 0.93, 1.09, 2.0), dx: 0.0, dz: -0.02, girth: 0.74 * g_calf, prof: Some(&PROF_CALF_SOLEUS), wgt: &[(BONE_SHIN_L, 1.0)], v: 0.137 },
                LegStation { at: shin_at(0.68), sec: sec(0.88, 0.91, 0.97, 1.10, 2.0), dx: 0.0, dz: 0.0, girth: 1.18 * g_ankle, prof: Some(&PROF_CALF_ACHILLES), wgt: &[(BONE_SHIN_L, 1.0)], v: 0.128 },
                LegStation { at: shin_at(0.76), sec: sec(0.86, 0.88, 0.99, 1.11, 2.0), dx: 0.0, dz: 0.0, girth: 1.10 * g_ankle, prof: Some(&PROF_CALF_ACHILLES), wgt: &[(BONE_SHIN_L, 0.98), (BONE_FOOT_L, 0.02)], v: 0.121 },
                LegStation { at: shin_at(0.83), sec: sec(0.84, 0.86, 1.00, 1.11, 2.0), dx: 0.0, dz: 0.0, girth: 1.05 * g_ankle, prof: Some(&PROF_CALF_ACHILLES), wgt: &[(BONE_SHIN_L, 0.92), (BONE_FOOT_L, 0.08)], v: 0.114 },
                LegStation { at: shin_at(0.89), sec: sec(0.82, 0.84, 1.01, 1.12, 2.0), dx: 0.0, dz: 0.0, girth: 1.02 * g_ankle, prof: Some(&PROF_CALF_ACHILLES), wgt: &[(BONE_SHIN_L, 0.84), (BONE_FOOT_L, 0.16)], v: 0.109 },
                LegStation { at: shin_at(0.95), sec: sec(0.80, 0.82, 1.02, 1.12, 2.0), dx: 0.0, dz: 0.0, girth: g_ankle, prof: Some(&PROF_CALF_ACHILLES), wgt: &[(BONE_SHIN_L, 0.72), (BONE_FOOT_L, 0.28)], v: 0.103 },
            ],
            4,
        )
    };
    // The malleoli's ring (not fitted): MEASURED bimalleolar breadth across, the ankle deep.
    let mal_pts = {
        let mut p = sec_pts(sec(malleoli_rx, malleoli_rx, ankle_r * 1.03, ankle_r * 0.97, 2.0), Some(&PROF_MALLEOLI));
        let base = sec_pts(sec(malleoli_rx, malleoli_rx, ankle_r * 1.03, ankle_r * 0.97, 2.0), None);
        normalize_ring_perimeter(&base, &mut p);
        p
    };

    // Tapes before the vertical stencil: the girth each ring must have so that, after one step's
    // (1/8, 6/8, 1/8) mix with the rings above and below, its tape is its target. Solved by a few
    // Jacobi sweeps from the targets, the furrow's row and the malleoli's ring held.
    let r0_tape = {
        let pts: Vec<[f64; 2]> = r0.iter().map(|&id| [mesh.verts[id].pos[0], mesh.verts[id].pos[2]]).collect();
        hull_perimeter_2d(&pts)
    };
    let mal_tape = ring_tape_after(&mal_pts, subdiv);
    let n_ctrl = stations.len() + 1;
    let mut targets = vec![0.0f64; n_ctrl];
    targets[0] = g_thigh;
    for (i, st) in stations.iter().enumerate() {
        targets[i + 1] = st.girth;
    }
    let mut ctrl = targets.clone();
    if subdiv > 0 {
        let mut ys = vec![0.0f64; n_ctrl];
        ys[0] = t0[1];
        for (i, st) in stations.iter().enumerate() {
            ys[i + 1] = st.at[1];
        }
        let r0_y = r0.iter().map(|&id| mesh.verts[id].pos[1]).sum::<f64>() / 12.0;
        let mal_y = sk.ankle[1];
        let last_ctrl = n_ctrl - 1;
        let predict = |c: &[f64], i: usize| -> f64 {
            let (gu, yu) = if i == 0 { (r0_tape, r0_y) } else { (c[i - 1], ys[i - 1]) };
            let (gd, yd) = if i == last_ctrl { (mal_tape, mal_y) } else { (c[i + 1], ys[i + 1]) };
            let (g, y) = (c[i], ys[i]);
            let (gv, yv) = (0.125 * gu + 0.75 * g + 0.125 * gd, 0.125 * yu + 0.75 * y + 0.125 * yd);
            let (ge, ye) = if yv >= y { (0.5 * (g + gd), 0.5 * (y + yd)) } else { (0.5 * (g + gu), 0.5 * (y + yu)) };
            if (yv - ye).abs() < 1e-9 {
                gv
            } else {
                let s = ((yv - y) / (yv - ye)).clamp(0.0, 1.0);
                gv + (ge - gv) * s
            }
        };
        for _ in 0..12 {
            let prev = ctrl.clone();
            for i in 0..n_ctrl {
                let step = (targets[i] - predict(&prev, i)) / 0.70;
                ctrl[i] = (prev[i] + step).clamp(0.86 * targets[i], 1.14 * targets[i]);
            }
        }
    }

    let t1_out = {
        let st = &stations[0];
        let unit = sec_pts(st.sec, st.prof);
        let r = ctrl[1] / ring_tape_after(&unit, subdiv).max(1e-9);
        st.at[0] + st.dx * r + unit.iter().fold(0.0f64, |m, p| m.max(p[0] * r))
    };
    let x_want = {
        if t1_out >= hip_x {
            hip_x
        } else if subdiv > 0 {
            hip_x + (hip_x - t1_out) / 6.0
        } else {
            hip_x
        }
    };
    let x_in = inner_x * 0.40;
    const PROF_T0: [f64; 12] = [1.10, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.04, 1.12];
    let t0_sec = |a: f64, b: f64, p: f64| sec(a, a, 1.06 * b, 0.94 * b, p);
    let tape0 = |a: f64, b: f64, p: f64| ring_tape_after(&sec_pts(t0_sec(a, b, p), Some(&PROF_T0)), subdiv);
    let want0 = ctrl[0];
    let bisect = |lo: f64, hi: f64, f: &dyn Fn(f64) -> f64| -> f64 {
        let (mut lo, mut hi) = (lo, hi);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if f(mid) < want0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    const T0_P_MAX: f64 = 2.2;
    let solve0 = |half: f64| -> (f64, f64, f64) {
        let (mut a0, mut b0, mut p0) = (half, half / 1.04, 2.0);
        if tape0(a0, b0, p0) > want0 {
            b0 = bisect(half / 1.25, b0, &|b| tape0(half, b, 2.0));
            if tape0(a0, b0, p0) > want0 + 1e-9 {
                let k = bisect(0.3, 1.0, &|k| tape0(half * k, b0 * k, 2.0));
                a0 = half * k;
                b0 *= k;
            }
        } else {
            p0 = bisect(2.0, T0_P_MAX, &|p| tape0(half, b0, p));
            if tape0(a0, b0, p0) < want0 - 1e-9 {
                b0 = bisect(b0, 2.5 * half, &|b| tape0(half, b, T0_P_MAX));
            }
        }
        (a0, b0, p0)
    };
    let out_after = |pts: &[[f64; 2]; 12], a: f64| -> f64 {
        if subdiv == 0 || a <= 1e-12 {
            return 1.0;
        }
        let mut after = 0.0f64;
        for i in 0..12 {
            let (p, c, n) = (pts[(i + 11) % 12], pts[i], pts[(i + 1) % 12]);
            after = after.max(0.125 * p[0] + 0.75 * c[0] + 0.125 * n[0]).max(0.5 * (c[0] + n[0]));
        }
        after / a
    };
    let mut half = 0.5 * (x_want - x_in).max(0.02 * s_h);
    let (mut a0, mut b0, mut p0) = solve0(half);
    for _ in 0..3 {
        let f = out_after(&sec_pts(t0_sec(a0, b0, p0), Some(&PROF_T0)), a0);
        half = ((x_want - x_in) / (1.0 + f)).max(0.01 * s_h);
        (a0, b0, p0) = solve0(half);
    }
    let x_out = x_in + 2.0 * half;
    let t0_c = [0.5 * (x_out + x_in), t0[2] + 0.0 * b0];
    let l_thigh = mesh.intern_loop("limb.thigh");
    let l_calf = mesh.intern_loop("limb.calf");
    let l_foot = mesh.intern_loop("limb.foot");
    let mut prev = r0;
    let mut v_prev = 0.295;
    {
        let pts = sec_pts(t0_sec(a0, b0, p0), Some(&PROF_T0));
        let v_cur = 0.275;
        let mut cur = [0usize; 12];
        for k in 0..12 {
            let x = (t0_c[0] + pts[k][0]).max(x_in);
            let z = t0_c[1] + pts[k][1];
            let wgt: &[(u8, f64)] = if k < 3 { &[(BONE_HIPS, 0.46), (BONE_THIGH_L, 0.54)] } else if k >= 10 { &[(BONE_HIPS, 0.40), (BONE_THIGH_L, 0.60)] } else { &[(BONE_HIPS, 0.30), (BONE_THIGH_L, 0.70)] };
            cur[k] = mesh.push_vert(BVert::new_uv([x, t0[1], z], skin_c, wgt, [leg_u(k), v_cur]));
        }
        push_limb_strip(mesh, prev, cur, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, v_cur, l_thigh);
        prev = cur;
        v_prev = v_cur;
    }

    // The ring at the knee's own station (`sk.knee`), the relief's knee seam.
    let mut knee_ring = [usize::MAX; 12];
    let mut thigh_top = [prev, [usize::MAX; 12]];
    for (i, st) in stations.iter().enumerate() {
        let unit = sec_pts(st.sec, st.prof);
        let r = ctrl[i + 1] / ring_tape_after(&unit, subdiv).max(1e-9);
        let pts = unit.map(|p| [p[0] * r, p[1] * r]);
        let cur = push_ring(mesh, [st.at[0] + st.dx * r, st.at[2] + st.dz * r], st.at[1], &pts, false, st.wgt, st.v);
        if i == 0 {
            thigh_top[1] = cur;
        }
        if i == knee_station {
            knee_ring = cur;
        }
        let strip_lp = if i <= knee_station { l_thigh } else { l_calf };
        push_limb_strip(mesh, prev, cur, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, st.v, strip_lp);
        prev = cur;
        v_prev = st.v;
    }
    {
        let v_cur = 0.096;
        let cur = push_ring(mesh, [sk.ankle[0], sk.ankle[2]], sk.ankle[1], &mal_pts, true, &[(BONE_SHIN_L, 0.45), (BONE_FOOT_L, 0.55)], v_cur);
        push_limb_strip(mesh, prev, cur, LEG_SEAM_K, LEG_U0, LEG_U1, v_prev, v_cur, l_calf);
        prev = cur;
        v_prev = v_cur;
    }

    if !hero_detail {
        standard_foot::append_standard_foot(mesh, prev, v_prev, sk, foot, skin_c, l_foot);
    } else {
        hero_foot::append_hero_foot(mesh, nails, prev, v_prev, sk, foot, ankle_r, skin_c, l_foot);
    }
    (knee_ring, thigh_top)
}
