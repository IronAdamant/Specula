//! Deltoid collar, multi-station upper-arm and forearm cross-sections, Catmull-Clark girth
//! pre-compensation, and `12 -> 10` distal forearm pure-quad ring reduction to the wrist.

use super::super::*;

// Left arm UV island: u ∈ [0.77, 0.98] (underside-medial seam at k = 1), v ∈ [0.02, 0.30].
pub(super) const ARM_U0: f64 = 0.77;
pub(super) const ARM_U1: f64 = 0.98;
pub(super) const ARM_SEAM_K: usize = 1;

/// Pre-interned semantic hand loop IDs preserving the exact loop-table registration sequence.
pub(super) struct HandLoopIds {
    pub(super) palm: u16,
    pub(super) thenar_web: u16,
    pub(super) thumb_mcp: u16,
    pub(super) thumb_ip: u16,
    pub(super) thumb_dist: u16,
    pub(super) finger_loops: [(u16, u16); 4],
    pub(super) fingertip: u16,
}

/// Distal 10-vertex wrist ring and hand local coordinate basis produced by [`build_arm_segments`].
pub(super) struct ArmWristOut {
    pub(super) wrist_ring: [usize; 10],
    pub(super) v_prev: f64,
    pub(super) cc_arm: f64,
    pub(super) h_ax: D3,
    pub(super) h_fwd: D3,
    pub(super) h_out: D3,
    pub(super) loops: HandLoopIds,
}

/// Builds the deltoid collar, upper-arm, elbow, and forearm quad strips from `r0` (`10` standard
/// or `12` hero armhole vertices) down to the 10-vertex wrist ring.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_arm_segments(
    mesh: &mut BodyQuadMesh,
    r0: &[usize],
    sk: &MorphedSkeleton,
    subdiv: u32,
    bideltoid_rx: f64,
    biceps_r_raw: f64,
    forearm_r_raw: f64,
    wrist_r_raw: f64,
    palm_hw_raw: f64,
    chest_wall_rx: f64,
    y_chest: f64,
    y_axilla: f64,
    s_h: f64,
    skin_c: Rgba,
    hero_detail: bool,
    muscle: f64,
) -> ArmWristOut {
    const ARM_ANG: [f64; 10] = [
        -45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0,
    ];
    const ARM_ANG_12: [f64; 12] = [
        -45.0, -78.0, -112.0, -145.0, -168.0, 166.0, 138.0, 106.0, 74.0, 42.0, 16.0, -16.0,
    ];
    const ARM_ANG_12_WRIST: [f64; 12] = [
        -45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 116.0, 96.0, 74.0, 45.0, 18.0, -18.0,
    ];
    const PROF_DELTOID_12: [f64; 12] = [1.06, 1.00, 1.04, 1.12, 1.08, 1.02, 1.02, 1.00, 1.00, 1.00, 1.00, 1.00];

    let cc_arm = cc_ring_factor(&ARM_ANG, subdiv);
    let cc_arm_12 = cc_ring_factor(&ARM_ANG_12, subdiv);
    let biceps_r = biceps_r_raw * if hero_detail { cc_arm_12 } else { cc_arm };

    let (_, u_fwd, u_out) = arm_frame(sk.shoulder, sk.elbow);
    let (_, f_fwd0, f_out0) = arm_frame(sk.elbow, sk.wrist);
    let (h_ax, h_fwd0, h_out0) = arm_frame(sk.wrist, sk.knuckle);
    let rot_frame = |fwd: D3, out: D3, deg: f64| -> (D3, D3) {
        let (s, c) = dmath::sin_cos_deg(deg);
        (
            unit(add(scale(fwd, c), scale(out, s))),
            unit(add(scale(out, c), scale(fwd, -s))),
        )
    };
    let (h_fwd, h_out) = rot_frame(h_fwd0, h_out0, 12.0);
    let ua_at = |t: f64| lerp3(sk.shoulder, sk.elbow, t);
    let fa_at = |t: f64| lerp3(sk.elbow, sk.wrist, t);

    #[derive(Clone, Copy)]
    struct ArmSec {
        out: f64,
        inn: f64,
        front: f64,
        back: f64,
        p: f64,
    }
    let sec = |out: f64, inn: f64, front: f64, back: f64, p: f64| ArmSec { out, inn, front, back, p };
    let arm_sec_pts_n = |s: ArmSec, angs: &[f64]| -> Vec<[f64; 2]> {
        let pow = |v: f64| {
            let a = v.abs();
            if a <= 1e-12 { 0.0 } else { v.signum() * dmath::exp_f64(dmath::ln_f64(a) * 2.0 / s.p) }
        };
        angs.iter()
            .map(|&deg| {
                let (sn, cs) = dmath::sin_cos_deg(deg);
                let a = if sn >= 0.0 { s.out } else { s.inn };
                let b = if cs >= 0.0 { s.front } else { s.back };
                [b * pow(cs), a * pow(sn)]
            })
            .collect()
    };
    let ring_tape_slice = |pts: &[[f64; 2]]| -> f64 {
        let mut ring = pts.to_vec();
        for _ in 0..subdiv.min(1) {
            let m = ring.len();
            let mut next = Vec::with_capacity(m * 2);
            for i in 0..m {
                let (im, ip) = ((i + m - 1) % m, (i + 1) % m);
                next.push([
                    0.125 * ring[im][0] + 0.75 * ring[i][0] + 0.125 * ring[ip][0],
                    0.125 * ring[im][1] + 0.75 * ring[i][1] + 0.125 * ring[ip][1],
                ]);
                next.push([0.5 * (ring[i][0] + ring[ip][0]), 0.5 * (ring[i][1] + ring[ip][1])]);
            }
            ring = next;
        }
        hull_perimeter_2d(&ring)
    };
    #[derive(Clone, Copy)]
    struct ArmStation<'a> {
        at: D3,
        fwd: D3,
        out: D3,
        sec: ArmSec,
        d_out: f64,
        d_fwd: f64,
        girth: f64,
        wgt: &'a [(u8, f64)],
        v: f64,
    }
    let tau = 2.0 * dmath::PI;
    let g_biceps = tau * biceps_r_raw;
    let g_fore = tau * forearm_r_raw;
    let g_wrist = tau * wrist_r_raw;
    let use_athletic = hero_detail || muscle > 1e-6;
    let g_elbow = if use_athletic { (0.96 * g_fore).max(0.895 * g_biceps) } else { 0.86 * g_fore };
    let g_fa0 = (0.60 * g_elbow + 0.40 * g_fore.max(g_elbow)).max(g_elbow);
    let g_fa1 = (0.30 * g_elbow + 0.70 * g_fore.max(g_elbow * 0.97)).max(0.97 * g_elbow);
    let fa_frame = |deg: f64| rot_frame(f_fwd0, f_out0, deg);
    let (f0_fwd, f0_out) = fa_frame(0.75);
    let (f0b_fwd, f0b_out) = fa_frame(1.5);
    let (f0c_fwd, f0c_out) = fa_frame(2.25);
    let (f1_fwd, f1_out) = fa_frame(if use_athletic { 3.0 } else { 2.0 });
    let (f1b_fwd, f1b_out) = fa_frame(3.75);
    let (f2_fwd, f2_out) = fa_frame(if use_athletic { 4.5 } else { 4.0 });
    let (f2b_fwd, f2b_out) = fa_frame(5.3);
    let (f2c_fwd, f2c_out) = fa_frame(6.3);
    let (f3_fwd, f3_out) = fa_frame(if use_athletic { 7.4 } else { 7.0 });
    let (f3b_fwd, f3b_out) = fa_frame(8.5);
    let (f3c_fwd, f3c_out) = fa_frame(9.35);
    let (f4_fwd, f4_out) = fa_frame(10.2);

    let stations_hero: [ArmStation<'_>; 18] = [
        ArmStation { at: ua_at(0.24), fwd: u_fwd, out: u_out, sec: sec(1.08, 0.98, 1.14, 1.16, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 1.12 * g_biceps, wgt: &[(BONE_CHEST, 0.14), (BONE_UPPERARM_L, 0.86)], v: 0.252 },
        ArmStation { at: ua_at(0.42), fwd: u_fwd, out: u_out, sec: sec(0.94, 1.00, 1.10, 1.08, 2.0), d_out: -0.02, d_fwd: 0.0, girth: 1.02 * g_biceps, wgt: &[(BONE_CHEST, 0.04), (BONE_UPPERARM_L, 0.96)], v: 0.236 },
        ArmStation { at: ua_at(0.58), fwd: u_fwd, out: u_out, sec: sec(0.96, 1.02, 1.14, 1.12, 2.0), d_out: -0.02, d_fwd: 0.0, girth: 1.02 * g_biceps, wgt: &[(BONE_UPPERARM_L, 1.0)], v: 0.220 },
        ArmStation { at: ua_at(0.82), fwd: u_fwd, out: u_out, sec: sec(1.02, 1.04, 0.92, 1.06, 2.1), d_out: -0.01, d_fwd: 0.0, girth: 0.45 * g_biceps + 0.55 * g_elbow, wgt: &[(BONE_UPPERARM_L, 0.84), (BONE_FOREARM_L, 0.16)], v: 0.204 },
        ArmStation { at: sk.elbow, fwd: f_fwd0, out: f_out0, sec: sec(1.08, 1.10, 0.90, 1.02, 2.2), d_out: 0.0, d_fwd: -0.04, girth: g_elbow, wgt: &[(BONE_UPPERARM_L, 0.50), (BONE_FOREARM_L, 0.50)], v: 0.188 },
        ArmStation { at: fa_at(0.075), fwd: f0_fwd, out: f0_out, sec: sec(1.06, 1.05, 1.02, 0.99, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_fa0, wgt: &[(BONE_UPPERARM_L, 0.25), (BONE_FOREARM_L, 0.75)], v: 0.182 },
        ArmStation { at: fa_at(0.155), fwd: f0b_fwd, out: f0b_out, sec: sec(1.05, 1.04, 1.08, 0.97, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_fa1, wgt: &[(BONE_UPPERARM_L, 0.15), (BONE_FOREARM_L, 0.85)], v: 0.175 },
        ArmStation { at: fa_at(0.235), fwd: f0c_fwd, out: f0c_out, sec: sec(1.04, 1.02, 1.12, 0.95, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_fore.max(0.95 * g_elbow), wgt: &[(BONE_UPPERARM_L, 0.07), (BONE_FOREARM_L, 0.93)], v: 0.169 },
        ArmStation { at: fa_at(0.315), fwd: f1_fwd, out: f1_out, sec: sec(1.02, 1.00, 1.10, 0.95, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_fore, wgt: &[(BONE_UPPERARM_L, 0.02), (BONE_FOREARM_L, 0.98)], v: 0.162 },
        ArmStation { at: fa_at(0.395), fwd: f1b_fwd, out: f1b_out, sec: sec(0.98, 0.97, 1.08, 0.96, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.90 * g_fore + 0.10 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.155 },
        ArmStation { at: fa_at(0.475), fwd: f2_fwd, out: f2_out, sec: sec(0.94, 0.94, 1.07, 0.98, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.76 * g_fore + 0.24 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.148 },
        ArmStation { at: fa_at(0.555), fwd: f2b_fwd, out: f2b_out, sec: sec(0.91, 0.91, 1.07, 1.00, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.62 * g_fore + 0.38 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.141 },
        ArmStation { at: fa_at(0.635), fwd: f2c_fwd, out: f2c_out, sec: sec(0.88, 0.88, 1.09, 1.04, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.48 * g_fore + 0.52 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.135 },
        ArmStation { at: fa_at(0.715), fwd: f3_fwd, out: f3_out, sec: sec(0.85, 0.85, 1.11, 1.07, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.34 * g_fore + 0.66 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.128 },
        ArmStation { at: fa_at(0.79), fwd: f3b_fwd, out: f3b_out, sec: sec(0.83, 0.83, 1.14, 1.11, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.20 * g_fore + 0.80 * g_wrist, wgt: &[(BONE_FOREARM_L, 0.97), (BONE_HAND_L, 0.03)], v: 0.121 },
        ArmStation { at: fa_at(0.865), fwd: f3c_fwd, out: f3c_out, sec: sec(0.82, 0.82, 1.16, 1.15, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.09 * g_fore + 0.91 * g_wrist, wgt: &[(BONE_FOREARM_L, 0.90), (BONE_HAND_L, 0.10)], v: 0.115 },
        ArmStation { at: fa_at(0.935), fwd: f4_fwd, out: f4_out, sec: sec(0.82, 0.82, 1.18, 1.18, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 1.02 * g_wrist, wgt: &[(BONE_FOREARM_L, 0.80), (BONE_HAND_L, 0.20)], v: 0.108 },
        ArmStation { at: sk.wrist, fwd: h_fwd, out: h_out, sec: sec(0.82, 0.82, 1.18, 1.18, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_wrist, wgt: &[(BONE_FOREARM_L, 0.42), (BONE_HAND_L, 0.58)], v: 0.102 },
    ];
    let stations_athletic_10: [ArmStation<'_>; 10] = [
        stations_hero[0], stations_hero[1], stations_hero[2], stations_hero[3], stations_hero[4],
        stations_hero[8], stations_hero[10], stations_hero[13], stations_hero[16], stations_hero[17],
    ];
    let stations_crowd: [ArmStation<'_>; 10] = [
        ArmStation { at: ua_at(0.28), fwd: u_fwd, out: u_out, sec: sec(0.72, 0.90, 1.24, 1.26, 2.0), d_out: -0.06, d_fwd: 0.0, girth: 1.10 * g_biceps, wgt: &[(BONE_CHEST, 0.14), (BONE_UPPERARM_L, 0.86)], v: 0.252 },
        ArmStation { at: ua_at(0.45), fwd: u_fwd, out: u_out, sec: sec(0.66, 1.06, 1.12, 1.00, 2.0), d_out: -0.08, d_fwd: 0.0, girth: g_biceps, wgt: &[(BONE_CHEST, 0.04), (BONE_UPPERARM_L, 0.96)], v: 0.236 },
        ArmStation { at: ua_at(0.66), fwd: u_fwd, out: u_out, sec: sec(0.84, 0.96, 0.98, 1.14, 2.0), d_out: -0.06, d_fwd: 0.0, girth: 0.95 * g_biceps, wgt: &[(BONE_UPPERARM_L, 1.0)], v: 0.220 },
        ArmStation { at: ua_at(0.86), fwd: u_fwd, out: u_out, sec: sec(0.92, 1.00, 0.74, 1.08, 2.1), d_out: -0.06, d_fwd: 0.0, girth: 0.30 * g_biceps + 0.70 * g_elbow, wgt: &[(BONE_UPPERARM_L, 0.84), (BONE_FOREARM_L, 0.16)], v: 0.204 },
        ArmStation { at: sk.elbow, fwd: f_fwd0, out: f_out0, sec: sec(1.02, 1.10, 0.76, 0.98, 2.3), d_out: 0.0, d_fwd: -0.06, girth: g_elbow, wgt: &[(BONE_UPPERARM_L, 0.50), (BONE_FOREARM_L, 0.50)], v: 0.188 },
        ArmStation { at: fa_at(0.25), fwd: f1_fwd, out: f1_out, sec: sec(1.26, 1.12, 0.94, 0.78, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_fore, wgt: &[(BONE_UPPERARM_L, 0.14), (BONE_FOREARM_L, 0.86)], v: 0.170 },
        ArmStation { at: fa_at(0.48), fwd: f2_fwd, out: f2_out, sec: sec(1.04, 0.98, 1.00, 0.90, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.70 * g_fore + 0.30 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.152 },
        ArmStation { at: fa_at(0.72), fwd: f3_fwd, out: f3_out, sec: sec(0.80, 0.80, 1.14, 1.06, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 0.26 * g_fore + 0.74 * g_wrist, wgt: &[(BONE_FOREARM_L, 1.0)], v: 0.134 },
        ArmStation { at: fa_at(0.90), fwd: f4_fwd, out: f4_out, sec: sec(0.82, 0.82, 1.18, 1.18, 2.0), d_out: 0.0, d_fwd: 0.0, girth: 1.02 * g_wrist, wgt: &[(BONE_FOREARM_L, 0.82), (BONE_HAND_L, 0.18)], v: 0.118 },
        ArmStation { at: sk.wrist, fwd: h_fwd, out: h_out, sec: sec(0.82, 0.82, 1.18, 1.18, 2.0), d_out: 0.0, d_fwd: 0.0, girth: g_wrist, wgt: &[(BONE_FOREARM_L, 0.42), (BONE_HAND_L, 0.58)], v: 0.102 },
    ];
    let use_stations: Vec<&ArmStation<'_>> = if hero_detail {
        stations_hero.iter().collect()
    } else if use_athletic {
        stations_athletic_10.iter().collect()
    } else {
        stations_crowd.iter().collect()
    };
    let n_st = use_stations.len();
    let station_angs = |i: usize| -> Vec<f64> {
        if !hero_detail || i >= n_st - 2 {
            ARM_ANG.to_vec()
        } else {
            let t = if i + 4 < n_st { 0.0 } else if i + 4 == n_st { 0.5 } else { 1.0 };
            (0..12)
                .map(|k| {
                    let a0 = ARM_ANG_12[k];
                    let mut a1 = ARM_ANG_12_WRIST[k];
                    if (a1 - a0).abs() > 180.0 {
                        if a1 > a0 { a1 -= 360.0; } else { a1 += 360.0; }
                    }
                    a0 + t * (a1 - a0)
                })
                .collect()
        }
    };
    let units: Vec<Vec<[f64; 2]>> = use_stations
        .iter()
        .enumerate()
        .map(|(i, st)| arm_sec_pts_n(st.sec, &station_angs(i)))
        .collect();
    let unit_tape: Vec<f64> = units.iter().map(|u| ring_tape_slice(u).max(1e-9)).collect();
    let palm_tape = 4.0 * (0.96 * palm_hw_raw + 1.02 * 0.38 * palm_hw_raw);

    let want_deltoid = (bideltoid_rx - sk.shoulder[0]).max(0.0);
    let top_k0 = if hero_detail { 7 } else { 6 };
    let deltoid_at = |next_out: f64| -> f64 {
        if subdiv == 0 {
            want_deltoid.clamp(0.12 * biceps_r, 2.20 * biceps_r)
        } else {
            const H_DELT: f64 = 0.9267766952966369;
            let prev_out = dot(sub(mesh.verts[r0[top_k0]].pos, sk.shoulder), u_out);
            ((want_deltoid - 0.125 * prev_out - 0.125 * H_DELT * next_out) / (0.75 * H_DELT))
                .clamp(0.12 * biceps_r, 2.20 * biceps_r)
        }
    };
    let delt_pts_n = |lat: f64| -> Vec<[f64; 2]> {
        let angs: &[f64] = if hero_detail { &ARM_ANG_12 } else { &ARM_ANG };
        let prof: &[f64] = if hero_detail { &PROF_DELTOID_12 } else { &PROF_DELTOID };
        angs.iter()
            .enumerate()
            .map(|(k, &deg)| {
                let (s, c) = dmath::sin_cos_deg(deg);
                let ro = if s >= 0.0 { lat } else { biceps_r * DELT_INN };
                let rf = biceps_r * if c >= 0.0 { DELT_FRONT } else { DELT_BACK };
                [rf * c * prof[k], ro * s * prof[k]]
            })
            .collect()
    };

    let targets: Vec<f64> = use_stations.iter().map(|st| st.girth).collect();
    let mut ctrl = targets.clone();
    let next_out0 = |girth: f64| (units[0][top_k0][1] + use_stations[0].d_out) * girth / unit_tape[0];
    let mut deltoid_lat = deltoid_at(next_out0(targets[0]));
    for _round in 0..2 {
        let delt_tape = hull_perimeter_2d(&delt_pts_n(deltoid_lat));
        if subdiv > 0 {
            for _ in 0..6 {
                let prev_c = ctrl.clone();
                for i in 0..n_st {
                    let up = if i == 0 { delt_tape } else { prev_c[i - 1] };
                    let down = if i + 1 == n_st { palm_tape } else { prev_c[i + 1] };
                    ctrl[i] = ((8.0 * targets[i] - up - down) / 6.0).clamp(0.86 * targets[i], 1.14 * targets[i]);
                }
            }
        }
        deltoid_lat = deltoid_at(next_out0(ctrl[0]));
    }

    let l_deltoid = mesh.intern_loop("torso.deltoid");
    let l_upper_arm = mesh.intern_loop("limb.upper_arm");
    let l_forearm = mesh.intern_loop("limb.forearm");
    let l_palm = mesh.intern_loop("hand.palm");
    let l_thenar_web = mesh.intern_loop("hand.thenar_web");
    let l_thumb_mcp = mesh.intern_loop("hand.thumb_mcp");
    let l_thumb_ip = mesh.intern_loop("hand.thumb_ip");
    let l_thumb_dist = mesh.intern_loop("hand.thumb_dist");
    let finger_loops: [(u16, u16); 4] = [
        (mesh.intern_loop("hand.index_pip"), mesh.intern_loop("hand.index_dip")),
        (mesh.intern_loop("hand.middle_pip"), mesh.intern_loop("hand.middle_dip")),
        (mesh.intern_loop("hand.ring_pip"), mesh.intern_loop("hand.ring_dip")),
        (mesh.intern_loop("hand.little_pip"), mesh.intern_loop("hand.little_dip")),
    ];

    let push_strip_slice = |mesh: &mut BodyQuadMesh, p: &[usize], c: &[usize], v_p: f64, v_c: f64, lp: u16| {
        let n = p.len();
        debug_assert_eq!(n, c.len());
        let inv = 1.0 / n as f64;
        for k in 0..n {
            let kn = (k + 1) % n;
            let idx0 = (k + n - ARM_SEAM_K) % n;
            let ua = ARM_U0 + (ARM_U1 - ARM_U0) * (idx0 as f64 * inv);
            let ub = ARM_U0 + (ARM_U1 - ARM_U0) * ((idx0 + 1) as f64 * inv);
            mesh.push_quad_uv([p[k], p[kn], c[kn], c[k]], [[ua, v_p], [ub, v_p], [ub, v_c], [ua, v_c]], lp);
        }
    };

    let mut prev_ring: Vec<usize> = r0.to_vec();
    let mut v_prev = 0.295;
    {
        let a_pose = (sk.elbow[0] - sk.shoulder[0]) > 0.05 * s_h;
        let mk = muscle.clamp(0.0, 1.0);
        let delt_back_eff = if a_pose && mk > 0.0 {
            DELT_BACK + (1.24 - DELT_BACK) * mk
        } else {
            DELT_BACK
        };
        let angs: &[f64] = if hero_detail { &ARM_ANG_12 } else { &ARM_ANG };
        let n_d = angs.len();
        let mut prof_delt: Vec<f64> = if hero_detail { PROF_DELTOID_12.to_vec() } else { PROF_DELTOID.to_vec() };
        if a_pose && mk > 0.0 {
            if hero_detail {
                prof_delt[3] += (1.05 - prof_delt[3]) * mk;
                prof_delt[4] += (1.04 - prof_delt[4]) * mk;
            } else {
                prof_delt[2] += (1.05 - prof_delt[2]) * mk;
                prof_delt[3] += (1.04 - prof_delt[3]) * mk;
            }
        }
        let delt_ctr = ua_at(T_DELTOID);
        let delt_wgt = &[(BONE_CHEST, 0.38), (BONE_UPPERARM_L, 0.62)];
        let ax = unit(sub(sk.elbow, sk.shoulder));
        let mut cur = Vec::with_capacity(n_d);
        for (k, &deg) in angs.iter().enumerate() {
            let (s, c) = dmath::sin_cos_deg(deg);
            let ro = if s >= 0.0 { deltoid_lat } else { biceps_r * DELT_INN };
            let rf = biceps_r * if c >= 0.0 { DELT_FRONT } else { delt_back_eff };
            let mut p = add(delt_ctr, add(scale(u_fwd, rf * c * prof_delt[k]), scale(u_out, ro * s * prof_delt[k])));
            if a_pose && mk > 0.0 {
                p[2] -= 0.008 * s_h * mk;
            }
            if s > 0.0 {
                p = sub(p, scale(ax, 0.30 * biceps_r * s));
            }
            let u = ARM_U0 + (ARM_U1 - ARM_U0) * (((k + n_d - ARM_SEAM_K) % n_d) as f64 / n_d as f64);
            cur.push(mesh.push_vert(BVert::new_uv(p, skin_c, delt_wgt, [u, 0.268])));
        }
        push_strip_slice(mesh, &prev_ring, &cur, v_prev, 0.268, l_deltoid);
        prev_ring = cur;
        v_prev = 0.268;
    }
    for (i, st) in use_stations.iter().enumerate() {
        let r = ctrl[i] / unit_tape[i];
        let c = add(st.at, add(scale(st.out, st.d_out * r), scale(st.fwd, st.d_fwd * r)));
        let n_k = units[i].len();
        let a_pose = (sk.elbow[0] - sk.shoulder[0]) > 0.05 * s_h;
        let clamp_x = a_pose && i <= 2 && c[1] <= y_axilla + 0.02 * s_h && c[1] >= y_chest - 0.14 * s_h;
        let want_x = chest_wall_rx + 0.010 * s_h;
        let ring_dx = if clamp_x {
            let min_x = (0..n_k)
                .map(|k| c[0] + st.fwd[0] * (units[i][k][0] * r) + st.out[0] * (units[i][k][1] * r))
                .fold(f64::INFINITY, f64::min);
            (want_x - min_x).max(0.0)
        } else {
            0.0
        };
        let mk = muscle.clamp(0.0, 1.0);
        let ring_dz = if a_pose && mk > 0.0 {
            match i {
                0 => -0.007 * s_h * mk,
                1 => -0.004 * s_h * mk,
                2 => -0.002 * s_h * mk,
                _ => 0.0,
            }
        } else {
            0.0
        };
        let mut cur = Vec::with_capacity(n_k);
        let wrist_topo = if i + 3 >= n_st { VertexTopoTag::wrist_palm(1) } else { VertexTopoTag::NONE };
        for (k, &uk) in units[i].iter().enumerate() {
            let mut p = add(c, add(scale(st.fwd, uk[0] * r), scale(st.out, uk[1] * r)));
            p[0] += ring_dx;
            p[2] += ring_dz;
            let u = ARM_U0 + (ARM_U1 - ARM_U0) * (((k + n_k - ARM_SEAM_K) % n_k) as f64 / n_k as f64);
            cur.push(mesh.push_vert_topo(BVert::new_uv(p, skin_c, st.wgt, [u, st.v]), wrist_topo));
        }
        let strip_lp = if i == 0 {
            l_deltoid
        } else if i <= 4 {
            l_upper_arm
        } else {
            l_forearm
        };
        if prev_ring.len() == cur.len() {
            push_strip_slice(mesh, &prev_ring, &cur, v_prev, st.v, strip_lp);
        } else {
            push_ring_reduce(mesh, &prev_ring, &cur, &[5], ARM_U0, ARM_U1, v_prev, st.v, |_| strip_lp);
        }
        prev_ring = cur;
        v_prev = st.v;
    }
    let wrist_ring: [usize; 10] = std::array::from_fn(|k| prev_ring[k]);
    let fingertip = mesh.intern_loop("hand.fingertip");

    ArmWristOut {
        wrist_ring,
        v_prev,
        cc_arm,
        h_ax,
        h_fwd,
        h_out,
        loops: HandLoopIds {
            palm: l_palm,
            thenar_web: l_thenar_web,
            thumb_mcp: l_thumb_mcp,
            thumb_ip: l_thumb_ip,
            thumb_dist: l_thumb_dist,
            finger_loops,
            fingertip,
        },
    }
}
