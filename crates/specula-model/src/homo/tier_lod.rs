//! Unified Hero (`head_detail: true`) and Standard (`head_detail: false`) parametric layout
//! helpers for hands, digits, and feet (`DISC-B5`).
//!
//! Ensures standard crowd-LOD cages (`HALF_BODY_OWN_QUADS == 671`, bit-exact `predict_triangles`)
//! and hero close-up cages share one mathematical parameterization for:
//! - Sex-specific `2D:4D` index-to-ring digit ratios (`0.975` Male, `1.000` Female) while keeping
//!   middle-finger reach and ANSUR II hand length invariant.
//! - Across-palm knuckle & interdigital web stations (`PALM_U_COL_13` -> 5 standard bay dividers).
//! - Transverse forefoot toe-bay dividers and Alabi (2016) inter-toe web commissure stations.

#![forbid(unsafe_code)]

use super::{manus, pes};
use crate::dmath;

type D3 = [f64; 3];

/// Normalized across-palm column stations (`+1.0` radial -> `-1.0` ulnar) for the 13-column
/// anatomical palmar/dorsal quad grid (`i = 2, 5, 8, 11` are MCP knuckle crest centers;
/// `3..4`, `6..7`, `9..10` are interdigital web valleys).
pub const PALM_U_COL_13: [f64; 13] = [
    1.000, 0.855, 0.640, 0.425, 0.375, 0.165, -0.045, -0.095, -0.295, -0.495, -0.525, -0.720, -1.000,
];

/// Relaxed anatomical thumb radial abduction band (`30..=35°`) shared between skeleton & mesh.
pub const REST_THUMB_RADIAL_TURN_MIN_DEG: f64 = 30.0;
pub const REST_THUMB_RADIAL_TURN_MAX_DEG: f64 = 35.0;

/// Anthropometric sex-specific `2D:4D` index-to-ring digit chain length ratios (`DISC-B4`).
pub const MALE_2D_4D_RATIO: f64 = 0.975;
pub const FEMALE_2D_4D_RATIO: f64 = 1.000;

/// Canonical transverse forefoot toe width shares (`hallux .. toe_5`, summing to `1.000`).
pub const TOE_WIDTH_SHARES: [f64; 5] = [0.285, 0.215, 0.192, 0.168, 0.140];

fn add(a: D3, b: D3) -> D3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn scale(a: D3, s: f64) -> D3 { [a[0] * s, a[1] * s, a[2] * s] }

fn smoothstep_f64(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span.abs() < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Standard-tier (`!head_detail`) 5-column palm knuckle layout derived directly from
/// [`HandDigitLayout`] and [`PALM_U_COL_13`] so standard 4-sided finger bays align 1:1 with the
/// shared 15-bone/hand digit chains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandardPalmLayout {
    pub u_col_5: [f64; 5],
    pub along_dor_5: [f64; 5],
    pub along_pal_5: [f64; 5],
    pub finger_mcp_u: [f64; 4],
}

impl StandardPalmLayout {
    /// Half the distance to the nearest other knuckle in normalised palm coordinates.
    pub(super) fn half_pitch(&self, finger: usize) -> f64 {
        let centre = self.finger_mcp_u[finger];
        self.finger_mcp_u.iter().enumerate()
            .filter(|(other, _)| *other != finger)
            .map(|(_, u)| (centre - u).abs() * 0.5)
            .fold(f64::INFINITY, f64::min)
    }
}

/// Shared deterministic hand & digit layout used identically by skeleton (`compute_hand_frame_l`),
/// hero 28-vert palm (`head_detail: true`), and standard 10-vert palm (`head_detail: false`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandDigitLayout {
    pub palm_len: f64,
    pub palm_hw_kn: f64,
    pub f_mcp: [f64; 4],
    pub along_dor: [f64; 13],
    pub along_pal: [f64; 13],
    pub thumb_segs: [f64; 3],
    pub finger_segs: [[f64; 3]; 4],
    pub finger_turns: [f64; 4],
    pub ratio_2d4d: f64,
}

impl HandDigitLayout {
    /// Derives the unified hand & phalanx layout for `hand`, applying sex-specific `2D:4D` index
    /// scaling (`hand.row == 0` Male `0.975`, `hand.row == 1` Female `1.000`) while keeping middle
    /// finger reach (`palm_len + finger_budget`) invariant for ANSUR II hand length & arm span.
    pub fn of(hand: &manus::Hand, palm_hw_raw: f64, cc_arm: f64) -> Self {
        let total_hand = hand.length.max(0.155);
        let palm_len = total_hand * 0.542;
        let finger_budget = (total_hand - palm_len).max(0.055);
        let s_h = total_hand / 0.1955;

        const INDEX_RAW_MM: [f64; 3] = [39.78, 22.38, 15.82];
        const MIDDLE_RAW_MM: [f64; 3] = [44.63, 26.33, 17.40];
        const RING_RAW_MM: [f64; 3] = [41.37, 25.65, 17.30];
        const LITTLE_RAW_MM: [f64; 3] = [32.74, 18.11, 15.96];
        let index_sum = INDEX_RAW_MM[0] + INDEX_RAW_MM[1] + INDEX_RAW_MM[2];
        let middle_sum = MIDDLE_RAW_MM[0] + MIDDLE_RAW_MM[1] + MIDDLE_RAW_MM[2];
        let ring_sum = RING_RAW_MM[0] + RING_RAW_MM[1] + RING_RAW_MM[2];

        let ratio_2d4d = if hand.row == 1 { FEMALE_2D_4D_RATIO } else { MALE_2D_4D_RATIO };
        let idx_mult = ratio_2d4d * (ring_sum / index_sum);
        let f_scale = finger_budget / middle_sum;
        let finger_segs = [
            INDEX_RAW_MM.map(|v| v * idx_mult * f_scale),
            MIDDLE_RAW_MM.map(|v| v * f_scale),
            RING_RAW_MM.map(|v| v * f_scale),
            LITTLE_RAW_MM.map(|v| v * f_scale),
        ];

        let th_len = (0.1005 * s_h).clamp(0.49 * total_hand, 0.56 * total_hand);
        let th_sum = 46.22 + 31.57 + 21.67;
        let thumb_segs = [46.22 / th_sum * th_len, 31.57 / th_sum * th_len, 21.67 / th_sum * th_len];

        let f_mcp = [palm_len - 0.0022 * s_h, palm_len, palm_len - 0.0038 * s_h, palm_len - 0.0072 * s_h];
        let v_im = 0.5 * (f_mcp[0] + f_mcp[1]) - 0.0018 * s_h;
        let v_mr = 0.5 * (f_mcp[1] + f_mcp[2]) - 0.0018 * s_h;
        let v_rl = 0.5 * (f_mcp[2] + f_mcp[3]) - 0.0018 * s_h;
        let along_dor = [
            f_mcp[0] - 0.0085 * s_h, f_mcp[0] - 0.0018 * s_h, f_mcp[0], v_im, v_im, f_mcp[1],
            v_mr, v_mr, f_mcp[2], v_rl, v_rl, f_mcp[3], f_mcp[3] - 0.0020 * s_h,
        ];

        let w_im = (hand.webs[0][0] * 0.89).clamp(f_mcp[0] + 0.0062 * s_h, f_mcp[0] + 0.0076 * s_h);
        let w_mr = (hand.webs[1][0] * 0.89).clamp(f_mcp[1] + 0.0062 * s_h, f_mcp[1] + 0.0076 * s_h);
        let w_rl = (hand.webs[2][0] * 0.89).clamp(f_mcp[3] + 0.0048 * s_h, f_mcp[3] + 0.0060 * s_h);
        let along_pal = [
            f_mcp[0] - 0.0030 * s_h, f_mcp[0] + 0.0042 * s_h, f_mcp[0] + 0.0058 * s_h, w_im, w_im,
            f_mcp[1] + 0.0062 * s_h, w_mr, w_mr, f_mcp[2] + 0.0058 * s_h, w_rl, w_rl,
            f_mcp[3] + 0.0044 * s_h, f_mcp[3] + 0.0028 * s_h,
        ];
        let palm_hw_kn = (hand.breadth * 0.5).max(palm_hw_raw) * cc_arm * 0.930;
        let finger_turns = [2.8, 0.4, -1.6, -3.2];
        Self { palm_len, palm_hw_kn, f_mcp, along_dor, along_pal, thumb_segs, finger_segs, finger_turns, ratio_2d4d }
    }

    /// Evaluates the 13-column palmar and dorsal MCP knuckle bridge rings (`kn_pal`, `kn_dor`).
    pub fn palm_knuckle_ring_13(&self, wrist: D3, h_ax: D3, h_fwd: D3, h_out: D3, palm_thick: f64, s_h: f64) -> ([D3; 13], [D3; 13]) {
        let ht_kn = palm_thick * 0.92;
        let palm_hw = self.palm_hw_kn;
        let mut kn_pal = [[0.0; 3]; 13];
        let mut kn_dor = [[0.0; 3]; 13];
        for i in 0..13 {
            let u = PALM_U_COL_13[i];
            let dome = 1.0 - 0.14 * u * u;
            let mcp_head_m = match i {
                2 | 8 => 0.00185 * s_h,
                5 => 0.00205 * s_h,
                11 => 0.00165 * s_h,
                1 | 12 => -0.00045 * s_h,
                _ => -0.00075 * s_h,
            };
            let arch_dor = 0.18 * ht_kn * (1.0 - u * u) + mcp_head_m;
            let pal_pad = 0.08 * ht_kn * (1.0 - 0.45 * u * u);
            let base_p = add(wrist, scale(h_ax, self.along_pal[i]));
            let base_d = add(wrist, scale(h_ax, self.along_dor[i]));
            kn_pal[i] = add(base_p, add(scale(h_fwd, palm_hw * u), scale(h_out, -(ht_kn * dome + pal_pad) + 0.24 * ht_kn)));
            kn_dor[i] = add(base_d, add(scale(h_fwd, palm_hw * u), scale(h_out, ht_kn * dome + arch_dor + 0.24 * ht_kn)));
        }
        (kn_pal, kn_dor)
    }

    /// Projects the 13-column hero knuckle bridge onto the 5 bay-divider columns of the standard
    /// 10-vertex palm (`!head_detail`) so both tiers share exact interdigital web & MCP stations.
    pub fn standard_palm(&self) -> StandardPalmLayout {
        let proj5 = |a: &[f64; 13]| [a[0], 0.5 * (a[3] + a[4]), 0.5 * (a[6] + a[7]), 0.5 * (a[9] + a[10]), a[12]];
        StandardPalmLayout {
            u_col_5: proj5(&PALM_U_COL_13),
            along_dor_5: proj5(&self.along_dor),
            along_pal_5: proj5(&self.along_pal),
            finger_mcp_u: [PALM_U_COL_13[2], PALM_U_COL_13[5], PALM_U_COL_13[8], PALM_U_COL_13[11]],
        }
    }
}

/// Unified transverse toe-bay and Alabi (2016) interdigital web parameterization shared between
/// standard 12-vertex feet (`6` dividers) and hero 24/20-vertex feet (`10` columns).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootWebLayout {
    pub x_dividers_6: [f64; 6],
    pub x_ball_10: [f64; 10],
    pub z_ball_6: [f64; 6],
    pub z_ball_10: [f64; 10],
    pub z_web_ideal: [f64; 5],
    pub z_web_6: [f64; 6],
    pub z_web_10: [f64; 10],
    pub toe_heights: [f64; 5],
}

impl FootWebLayout {
    /// Derives both standard (`6`-col) and hero (`10`-col) forefoot stations from one mathematical
    /// parameterization over `foot` (Domínguez-Maldonado 2014 MTP joints + Alabi 2016 free toes).
    pub fn of(foot: &pes::Foot) -> Self {
        let fl = foot.length;
        let half_b = foot.breadth * 0.5;
        let web_half = 0.004 * foot.breadth;
        let mut x_dividers_6 = [0.0f64; 6];
        let mut x_ball_10 = [0.0f64; 10];
        x_dividers_6[0] = -half_b;
        x_dividers_6[5] = half_b;
        x_ball_10[0] = -half_b;
        x_ball_10[9] = half_b;
        let mut cum_sh = 0.0;
        for w in 0..4 {
            cum_sh += TOE_WIDTH_SHARES[w];
            let xm = -half_b + foot.breadth * cum_sh;
            x_dividers_6[w + 1] = xm;
            x_ball_10[2 * w + 1] = xm - web_half;
            x_ball_10[2 * w + 2] = xm + web_half;
        }

        let j: [f64; 5] = std::array::from_fn(|k| foot.toes[k].joint);
        let z_ball_10 = [
            j[0], 0.72 * j[0] + 0.28 * j[1], 0.28 * j[0] + 0.72 * j[1],
            0.72 * j[1] + 0.28 * j[2], 0.28 * j[1] + 0.72 * j[2],
            0.72 * j[2] + 0.28 * j[3], 0.28 * j[2] + 0.72 * j[3],
            0.72 * j[3] + 0.28 * j[4], 0.28 * j[3] + 0.72 * j[4], j[4],
        ];
        let proj6 = |a: &[f64; 10]| [a[0], 0.5 * (a[1] + a[2]), 0.5 * (a[3] + a[4]), 0.5 * (a[5] + a[6]), 0.5 * (a[7] + a[8]), a[9]];
        let z_ball_6 = proj6(&z_ball_10);

        let l_free_alabi = foot.alabi_free_lengths();
        let z_web_ideal: [f64; 5] = std::array::from_fn(|k| {
            (foot.toes[k].tip - l_free_alabi[k] + 0.008 * fl).max(foot.toes[k].joint + 0.018 * fl)
        });
        let z_web_10 = [
            z_web_ideal[0], z_web_ideal[1] - 0.002 * fl, z_web_ideal[1], z_web_ideal[1] - 0.004 * fl,
            z_web_ideal[2], 0.5 * (z_web_ideal[2] + z_web_ideal[3]) + 0.004 * fl,
            0.5 * (z_web_ideal[2] + z_web_ideal[3]), z_web_ideal[3] - 0.004 * fl,
            z_web_ideal[3] - 0.008 * fl, z_web_ideal[4],
        ];
        let z_web_6 = proj6(&z_web_10);
        let toe_heights = [foot.heights[0], foot.heights[1], foot.heights[1] * 0.88, foot.heights[1] * 0.78, foot.heights[1] * 0.68];
        Self { x_dividers_6, x_ball_10, z_ball_6, z_ball_10, z_web_ideal, z_web_6, z_web_10, toe_heights }
    }

    /// Expands the 10-column hero forefoot (`2` cols/toe) into `15` columns (`3` cols/toe: medial,
    /// crest center, lateral) for direct 8-to-8 pole-free hero toe sockets while keeping exact
    /// toe bay boundaries and Alabi web stations.
    pub fn hero_cols_15(&self, fl: f64) -> ([f64; 15], [f64; 15], [f64; 15]) {
        let (mut x15, mut zb15, mut zw15) = ([0.0; 15], [0.0; 15], [0.0; 15]);
        for k in 0..5 {
            let (x0, x1) = (self.x_ball_10[2 * k], self.x_ball_10[2 * k + 1]);
            let (b0, b1) = (self.z_ball_10[2 * k], self.z_ball_10[2 * k + 1]);
            let (w0, w1) = (self.z_web_10[2 * k], self.z_web_10[2 * k + 1]);
            x15[3 * k] = x0;
            x15[3 * k + 1] = 0.5 * (x0 + x1);
            x15[3 * k + 2] = x1;
            zb15[3 * k] = b0;
            zb15[3 * k + 1] = 0.5 * (b0 + b1);
            zb15[3 * k + 2] = b1;
            zw15[3 * k] = w0;
            zw15[3 * k + 1] = 0.5 * (w0 + w1) - 0.0008 * fl;
            zw15[3 * k + 2] = w1;
        }
        (x15, zb15, zw15)
    }

    /// Smoothly interpolates the 10-column MTP ball Z coordinate across `t in [0.0, 1.0]`.
    pub fn z_ball_at_t(&self, hz: f64, t: f64) -> f64 {
        let u = (t * 9.0).clamp(0.0, 9.0);
        let i0 = (u as usize).min(8);
        let f = u - i0 as f64;
        hz + self.z_ball_10[i0] * (1.0 - f) + self.z_ball_10[i0 + 1] * f
    }

    /// Asymmetric medial instep crest peaking at `t = 0.28` (1st cuneiform / navicular ridge).
    pub fn instep_dome(t: f64) -> f64 {
        if t <= 1e-6 || t >= 1.0 - 1e-6 {
            0.0
        } else {
            dmath::exp_f64(0.75 * dmath::ln_f64(t / 0.28) + 1.45 * dmath::ln_f64((1.0 - t) / 0.72)).min(1.15)
        }
    }

    /// Medial longitudinal arch clearance tapering strictly to `0.0` at lateral border `t >= 0.54`.
    pub fn medial_arch_y(fl: f64, t: f64, z_bell: f64) -> f64 {
        let m = 1.0 - smoothstep_f64(0.08, 0.54, t);
        0.068 * fl * z_bell * m * m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::homo::{Homo, SHAPING};
    use specula_corpus::{Body, Sex};

    #[test]
    fn sex_specific_2d4d_and_tier_layouts_align_strictly() {
        let m_homo = Homo::new(&Body::typical(Sex::Male), &SHAPING);
        let f_homo = Homo::new(&Body::typical(Sex::Female), &SHAPING);
        let m_hand = manus::Hand::of(&m_homo).unwrap();
        let f_hand = manus::Hand::of(&f_homo).unwrap();
        let m_lay = HandDigitLayout::of(&m_hand, m_hand.breadth * 0.5, 1.0);
        let f_lay = HandDigitLayout::of(&f_hand, f_hand.breadth * 0.5, 1.0);

        let sum3 = |s: [f64; 3]| s[0] + s[1] + s[2];
        let m_2d4d = sum3(m_lay.finger_segs[0]) / sum3(m_lay.finger_segs[2]);
        let f_2d4d = sum3(f_lay.finger_segs[0]) / sum3(f_lay.finger_segs[2]);
        assert!((m_2d4d - MALE_2D_4D_RATIO).abs() < 1e-12, "male 2D:4D={m_2d4d}");
        assert!((f_2d4d - FEMALE_2D_4D_RATIO).abs() < 1e-12, "female 2D:4D={f_2d4d}");
        assert!(sum3(m_lay.finger_segs[1]) > sum3(m_lay.finger_segs[0]));
        assert!(sum3(f_lay.finger_segs[1]) > sum3(f_lay.finger_segs[0]));

        let std_p = m_lay.standard_palm();
        for fi in 0..4 {
            let (u_hi, u_lo, u_mcp) = (std_p.u_col_5[fi], std_p.u_col_5[fi + 1], std_p.finger_mcp_u[fi]);
            assert!(u_mcp < u_hi && u_mcp > u_lo, "digit {fi} MCP {u_mcp} outside bay [{u_lo}, {u_hi}]");
            let pitch = std_p.half_pitch(fi);
            assert!(pitch > 0.0);
            if fi > 0 {
                let gap = std_p.finger_mcp_u[fi - 1] - u_mcp;
                assert!(pitch + std_p.half_pitch(fi - 1) <= gap);
            }
        }
        assert!(std_p.half_pitch(3) < std_p.half_pitch(0));

        let flay = FootWebLayout::of(&pes::Foot::of(&m_homo).unwrap());
        assert_eq!(flay.x_dividers_6[0], flay.x_ball_10[0]);
        assert_eq!(flay.x_dividers_6[5], flay.x_ball_10[9]);
        for w in 0..4 {
            assert!((flay.x_dividers_6[w + 1] - 0.5 * (flay.x_ball_10[2 * w + 1] + flay.x_ball_10[2 * w + 2])).abs() < 1e-12);
            assert!((flay.z_web_6[w + 1] - 0.5 * (flay.z_web_10[2 * w + 1] + flay.z_web_10[2 * w + 2])).abs() < 1e-12);
        }
    }
}
