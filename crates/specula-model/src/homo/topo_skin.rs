//! Topological Provenance Skinning for Hands/Digits and Orbital/Perioral Facial Loops (`DISC-B4`).
//!
//! Replaces 3D Euclidean Voronoi segment/ball guessing in `forma.rs`:
//! 1. **Hands & Digits:** [`VertexTopoTag`] is attached directly to wrist, palm, thumb, finger, and
//!    nail vertices at control-cage build time and interpolated cleanly through Catmull-Clark
//!    subdivision and quad refinement. Digit `d` (`0..=4`) binds **strictly** to digit `d`'s own
//!    3-phalanx bone chain along smooth axial coordinate `s_axial`, guaranteeing zero cross-finger
//!    bone hijacking at any finger breadth or tier.
//! 2. **Eyelid / Orbital Fornix & Perioral Loops:** [`apply_expression_weights_topo`] uses mesh
//!    loop provenance (`body_tri_loops`) and multi-source topological ring-hop BFS so rear orbital
//!    fornix rings (`face.eye_socket` / `eye_sac`) follow upper/lower eyelid bones by topological
//!    ring index — never freezing behind a hardcoded `fornix_z` coordinate box when eyeball radius
//!    or eye proportions mutate — and isolating upper/lower lip, chin, and oral-floor tongue loops.

#![forbid(unsafe_code)]

use std::collections::VecDeque;

use super::caput::{self, HeadLandmarks};
use super::forma::*;
use crate::dmath;
use crate::math3::V3;
use crate::shape::{TAG_FACE, TAG_ORAL};

/// Sentinel indicating a vertex is not owned by any digit tube (`thumb..pinky` use `0..=4`).
pub const NO_DIGIT: u8 = u8::MAX;

/// Per-vertex topological provenance carried from control-cage construction through Catmull-Clark
/// subdivision and selective `2×2` quad refinement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VertexTopoTag {
    pub hand_side: i8,
    pub digit: u8,
    pub digit_alpha: f32,
    pub s_axial: f32,
    pub volar: f32,
}

impl Default for VertexTopoTag {
    fn default() -> Self { Self::NONE }
}

impl VertexTopoTag {
    pub const NONE: Self = Self { hand_side: 0, digit: NO_DIGIT, digit_alpha: 0.0, s_axial: 0.0, volar: 0.0 };
    pub const fn wrist_palm(side: i8) -> Self { Self { hand_side: side, ..Self::NONE } }
    pub const fn digit_ring(side: i8, digit: u8, digit_alpha: f32, s_axial: f32, volar: f32) -> Self {
        Self { hand_side: side, digit, digit_alpha, s_axial, volar }
    }
    pub const fn digit_nail(side: i8, digit: u8) -> Self {
        Self { hand_side: side, digit, digit_alpha: 1.0, s_axial: 2.75, volar: -1.0 }
    }
    pub const fn mirrored(self) -> Self { Self { hand_side: -self.hand_side, ..self } }

    /// Interpolates topological provenance across positive Catmull-Clark or biquadratic weights,
    /// keeping single-digit tubes 100% pure and damping shared interdigital web clefts onto the palm.
    pub fn blend_weighted(items: &[(Self, f64)]) -> Self {
        if items.iter().all(|&(t, _)| t.hand_side == 0) {
            return Self::NONE;
        }
        let (mut w_tot, mut side_acc) = (0.0f64, 0.0f64);
        let (mut d_alpha, mut d_w, mut d_s, mut d_vol) = ([0.0f64; 5], [0.0f64; 5], [0.0f64; 5], [0.0f64; 5]);
        for &(t, w) in items {
            if w <= 0.0 { continue; }
            w_tot += w;
            side_acc += w * f64::from(t.hand_side);
            if (t.digit as usize) < 5 {
                let (d, a) = (t.digit as usize, f64::from(t.digit_alpha).clamp(0.0, 1.0));
                let sw = w * a.max(0.05);
                d_alpha[d] += w * a;
                d_w[d] += sw;
                d_s[d] += sw * f64::from(t.s_axial);
                d_vol[d] += sw * f64::from(t.volar);
            }
        }
        if w_tot <= 1e-12 || side_acc.abs() <= 1e-6 { return Self::NONE; }
        let side = if side_acc > 0.0 { 1i8 } else { -1i8 };
        let thumb_a = d_alpha[0] / w_tot;
        let mut best_fg = NO_DIGIT;
        let mut best_fg_a = 0.0f64;
        let mut sum_fg_a = 0.0f64;
        for (fg, &da) in d_alpha.iter().enumerate().skip(1) {
            let a = da / w_tot;
            sum_fg_a += a;
            if a > best_fg_a { best_fg_a = a; best_fg = fg as u8; }
        }
        // Damp ONLY across the orthogonal thumb-vs-finger Web-1 cleft (`thumb_a` vs `sum_fg_a`);
        // inter-finger web saddles (`1..=4`) preserve full `sum_fg_a` on the dominant finger bay
        // so parallel MCP flexion never pins the interdigital web membrane back onto `hand`.
        let (best_d, net_alpha) = if thumb_a >= sum_fg_a {
            (0u8, (thumb_a - sum_fg_a).clamp(0.0, 1.0))
        } else {
            (best_fg, (sum_fg_a - thumb_a).clamp(0.0, 1.0))
        };
        if best_d == NO_DIGIT || net_alpha <= 1e-5 { return Self::wrist_palm(side); }
        let (di, denom) = (best_d as usize, d_w[best_d as usize].max(1e-12));
        Self::digit_ring(side, best_d, net_alpha as f32, (d_s[di] / denom) as f32, (d_vol[di] / denom).clamp(-1.0, 1.0) as f32)
    }
}

fn quartic_falloff(d_norm: f64) -> f64 { if d_norm >= 1.0 { 0.0 } else { let t = 1.0 - d_norm * d_norm; t * t } }
fn ellip_dist(p: D3, c: D3, rx: f64, ry: f64, rz: f64) -> f64 {
    let (dx, dy, dz) = ((p[0] - c[0]) / rx, (p[1] - c[1]) / ry, (p[2] - c[2]) / rz);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn unpack_weights(dst: &mut [f64], js: &[u8; 4], ws: &[u8; 4]) {
    dst.fill(0.0);
    for (&b, &w) in js.iter().zip(ws) {
        if w > 0 && (b as usize) < dst.len() { dst[b as usize] += f64::from(w) / 255.0; }
    }
}

/// Quantizes arbitrary bone weights (root bone `0` ignored) to top-4 influences summing to `255`.
pub fn quantize_weights_slice(raw: &[f64]) -> ([u8; 4], [u8; 4]) {
    let mut active: Vec<(u8, f64)> = raw.iter().enumerate().skip(1).filter(|&(_, &w)| w > 1e-12).map(|(b, &w)| (b as u8, w)).collect();
    if active.is_empty() { return ([BONE_HIPS, 0, 0, 0], [255, 0, 0, 0]); }
    active.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    active.truncate(4);
    let sum: f64 = active.iter().map(|x| x.1).sum();
    let mut slots: Vec<(u8, u32, f64)> = active.into_iter().map(|(b, w)| {
        let x = 255.0 * (w / sum);
        let fl = dmath::floor_f64(x);
        (b, fl as u32, x - fl)
    }).collect();
    let left = 255u32.saturating_sub(slots.iter().map(|s| s.1).sum());
    let mut by_rem: Vec<usize> = (0..slots.len()).collect();
    by_rem.sort_by(|&a, &b| slots[b].2.total_cmp(&slots[a].2).then(slots[a].0.cmp(&slots[b].0)));
    for at in 0..(left as usize) { slots[by_rem[at % by_rem.len()]].1 += 1; }
    slots.retain(|s| s.1 > 0);
    slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let (mut j, mut u) = ([0u8; 4], [0u8; 4]);
    for (i, (b, units, _)) in slots.into_iter().take(4).enumerate() { j[i] = b; u[i] = units.min(255) as u8; }
    (j, u)
}

/// Assigns smooth C2 wrist (`forearm <-> hand`) and strictly topological per-digit phalanx skin
/// weights from [`VertexTopoTag`] provenance (zero 3D Voronoi cross-finger hijacking).
pub fn apply_hand_weights_topo(
    positions: &[V3], topo: &[VertexTopoTag], hand_l: &HandFrame, hand_base: usize, hero_detail: bool,
    joints: &mut [[u8; 4]], weights: &mut [[u8; 4]],
) {
    let hand_r = hand_l.mirrored();
    let total_bones = hand_base + HAND_BONE_COUNT;
    let mut raw = vec![0.0f64; total_bones];
    let (hand_ax_l, hand_ax_r) = (unit(sub(hand_l.digits[2].joints[0], hand_l.wrist)), unit(sub(hand_r.digits[2].joints[0], hand_r.wrist)));

    for (vi, &pos) in positions.iter().enumerate() {
        let tag = topo.get(vi).copied().unwrap_or_default();
        let (mut w_fl, mut w_hl, mut w_fr, mut w_hr) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for (&b, &w) in joints[vi].iter().zip(&weights[vi]) {
            let wf = f64::from(w) / 255.0;
            match b {
                BONE_FOREARM_L => w_fl += wf, BONE_HAND_L => w_hl += wf,
                BONE_FOREARM_R => w_fr += wf, BONE_HAND_R => w_hr += wf, _ => {}
            }
        }
        let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];

        if tag.s_axial < 0.30 {
            let side_opt = if (w_fl + w_hl) >= (w_fr + w_hr) && (w_fl + w_hl) > 0.50 {
                Some((true, w_fl + w_hl, hand_l, BONE_FOREARM_L as usize, BONE_HAND_L as usize, hand_ax_l))
            } else if (w_fr + w_hr) > 0.50 {
                Some((false, w_fr + w_hr, &hand_r, BONE_FOREARM_R as usize, BONE_HAND_R as usize, hand_ax_r))
            } else { None };
            if let Some((is_l, w_fh, hf_w, fore_b, hand_b, h_ax)) = side_opt {
                let d_w = sub(p, hf_w.wrist);
                let s_w = dot(d_w, h_ax);
                if (-0.068..=0.050).contains(&s_w) && norm(sub(d_w, scale(h_ax, s_w))) < 0.085 {
                    let t_hand = smoothstep_f64(-0.048, 0.032, s_w);
                    unpack_weights(&mut raw, &joints[vi], &weights[vi]);
                    raw[fore_b] = w_fh * (1.0 - t_hand);
                    raw[hand_b] = w_fh * t_hand;
                    (joints[vi], weights[vi]) = quantize_weights_slice(&raw);
                    if is_l { w_hl = w_fh * t_hand; } else { w_hr = w_fh * t_hand; }
                }
            }
        }

        let di = tag.digit as usize;
        let _ = hero_detail;
        if tag.hand_side == 0 || di >= 5 || tag.digit_alpha <= 1e-4 { continue; }
        let (w_hand, hf, hand_bone, side_off, h_ax) = if tag.hand_side > 0 {
            (w_hl, hand_l, BONE_HAND_L as usize, 0, hand_ax_l)
        } else {
            (w_hr, &hand_r, BONE_HAND_R as usize, 15, hand_ax_r)
        };
        if w_hand <= 0.02 { continue; }

        // Evaluate smooth C2 axial parameter `s_param` and `volar_s` strictly along `tag.digit`'s
        // OWN bone chain `hf.digits[di]` (zero cross-finger Voronoi competition).
        let dc = &hf.digits[di];
        let rad = dc.radius_m.max(0.005);
        let (mut d_min, mut best_seg, mut best_u, mut best_q) = (f64::INFINITY, 0usize, 0.0f64, p);
        for seg in 0..3 {
            let ab = sub(dc.joints[seg + 1], dc.joints[seg]);
            let t = (dot(sub(p, dc.joints[seg]), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
            let q = add(dc.joints[seg], scale(ab, t));
            let dn = norm(sub(p, q)) / rad;
            if dn < d_min { d_min = dn; best_seg = seg; best_u = t; best_q = q; }
        }
        let is_free = tag.s_axial >= 0.30;
        if !is_free && d_min > if di == 0 { 3.00 } else { 2.15 } { continue; }

        let s_param = if best_seg == 0 && best_u <= 1e-6 {
            let ab = sub(dc.joints[1], dc.joints[0]);
            dot(sub(p, dc.joints[0]), ab) / dot(ab, ab).max(1e-12)
        } else {
            best_seg as f64 + best_u
        };
        let volar_s = (dot(sub(p, best_q), dc.volar_dir) / rad).clamp(-1.0, 1.0);
        let t_volar = smoothstep_f64(if di == 0 { -0.85 } else { -0.60 }, if di == 0 { 0.85 } else { 0.60 }, volar_s);
        let (root_lo, root_hi) = if di == 0 { (0.22 - 0.16 * t_volar, 1.24 + 0.04 * t_volar) } else { (-0.40 - 0.08 * t_volar, 0.54 + 0.08 * t_volar) };
        let rad_fade = if is_free { 1.0 } else if di == 0 { 1.0 - smoothstep_f64(1.20, 3.00, d_min) } else { 1.0 - smoothstep_f64(1.45, 2.15, d_min) };
        let wrist_guard = if di == 0 && !is_free { smoothstep_f64(0.000, 0.036, dot(sub(p, hf.wrist), h_ax)) } else { 1.0 };
        let alpha_base = smoothstep_f64(root_lo, root_hi, s_param) * rad_fade * wrist_guard * f64::from(tag.digit_alpha).clamp(0.0, 1.0);
        // Thumb distal lock: past the MCP (`s >= 1.05..1.60`) the thumb phalanges own 100% of the skin, so no
        // residual `hand` weight drags the IP crease back toward the unflexed rest thumb under opposition.
        let alpha = if di == 0 { alpha_base.max(smoothstep_f64(1.05, 1.60, s_param)) } else { alpha_base };
        if alpha <= 1e-4 { continue; }

        let (hw_12, hw_23) = if di == 0 { (0.30 + 0.14 * t_volar, 0.56 + 0.14 * t_volar) } else { (0.13 + 0.16 * t_volar, 0.13 + 0.16 * t_volar) };
        let j_shift = 0.03 * (1.0 - t_volar);
        // Volar thumb IP crease stays `thumb_2`-dominant (`>= 0.5`) through the joint line.
        let j_shift23 = if di == 0 { j_shift + 0.06 * t_volar } else { j_shift };
        let w12 = smoothstep_f64(1.0 + j_shift - hw_12, 1.0 + j_shift + hw_12, s_param);
        let w23 = smoothstep_f64(2.0 + j_shift23 - hw_23, 2.0 + j_shift23 + hw_23, s_param);
        unpack_weights(&mut raw, &joints[vi], &weights[vi]);
        let take = w_hand * alpha;
        raw[hand_bone] = (raw[hand_bone] - take).max(0.0);
        let b0 = hand_base + side_off + di * 3;
        raw[b0] += take * (1.0 - w12);
        raw[b0 + 1] += take * w12 * (1.0 - w23);
        raw[b0 + 2] += take * w23;
        (joints[vi], weights[vi]) = quantize_weights_slice(&raw);
    }
}

const M_LID_UP: u16 = 1 << 0;
const M_LID_LO: u16 = 1 << 1;
const M_LID_CR: u16 = 1 << 2;
const M_EYE_SOCK: u16 = 1 << 3;
const M_BROW: u16 = 1 << 4;
const M_FOREHEAD: u16 = 1 << 5;
const M_NOSE: u16 = 1 << 6;
const M_CHEEK: u16 = 1 << 7;
const M_NASOLAB: u16 = 1 << 8;
const M_LIP_UP: u16 = 1 << 9;
const M_LIP_LO: u16 = 1 << 10;
const M_COMM: u16 = 1 << 11;
const M_ORAL: u16 = 1 << 12;
const M_CHIN: u16 = 1 << 13;
const M_JAW: u16 = 1 << 14;

fn loop_bit(name: &str) -> u16 {
    match name {
        "face.eyelid_upper" => M_LID_UP, "face.eyelid_lower" => M_LID_LO, "face.eyelid_crease" => M_LID_CR,
        "face.eye_socket" => M_EYE_SOCK, "face.brow_ridge" => M_BROW, "face.forehead" => M_FOREHEAD,
        "face.nose" => M_NOSE, "face.cheek_buccal" => M_CHEEK, "face.nasolabial" => M_NASOLAB,
        "face.mouth_upper_lip" => M_LIP_UP, "face.mouth_lower_lip" => M_LIP_LO, "face.mouth_commissure" => M_COMM,
        "face.oral_cavity" => M_ORAL, "face.chin" => M_CHIN, "face.jaw_border" => M_JAW, _ => 0,
    }
}

fn bfs_hops(nv: usize, adj: &[Vec<u32>], max_hops: u8, seed: impl Fn(usize) -> bool) -> Vec<u8> {
    let mut dist = vec![u8::MAX; nv];
    let mut q = VecDeque::new();
    for (v, slot) in dist.iter_mut().enumerate() {
        if seed(v) { *slot = 0; q.push_back(v as u32); }
    }
    while let Some(u) = q.pop_front() {
        let d = dist[u as usize];
        if d < max_hops {
            for &nb in &adj[u as usize] {
                if dist[nb as usize] == u8::MAX { dist[nb as usize] = d + 1; q.push_back(nb); }
            }
        }
    }
    dist
}

#[allow(clippy::too_many_arguments)]
fn eyelid_topo_weight(vm: u16, my_bit: u16, opp_bit: u16, h_me: u8, h_opp: u8, h_sk: u8, h_out: u8, is_lower: bool) -> f64 {
    let (base, amp, canth, sac_w, cr_w) = if is_lower {
        (0.18, 0.70, 0.36, [0.78, 0.52, 0.30, 0.10], 0.14)
    } else {
        (0.20, 0.74, 0.38, [0.86, 0.62, 0.38, 0.14], 0.16)
    };
    let wins = if is_lower { h_me < h_opp } else { h_me <= h_opp };
    if (vm & my_bit) != 0 {
        let ring_t = (f64::from(h_out) / f64::from(h_out.saturating_add(h_sk)).max(1.0)).clamp(0.0, 1.0);
        (base + amp * smoothstep_f64(0.0, 0.85, ring_t)) * if (vm & opp_bit) != 0 { canth } else { 1.0 }
    } else if (vm & M_EYE_SOCK) != 0 && wins && h_me <= 3 {
        sac_w[h_me as usize]
    } else if (vm & M_LID_CR) != 0 && h_me == 1 && wins {
        cr_w
    } else {
        0.0
    }
}

/// Assigns 29-bone or 41-bone facial expression skinning weights using topological loop membership
/// and multi-source ring-hop distances (`body_tri_loops`) so orbital fornix rings (`eye_sac`),
/// upper/lower eyelids, lips, commissures, chin, and oral-floor tongue never cross-bleed or freeze
/// behind hardcoded 3D coordinate boxes when proportions mutate.
#[allow(clippy::too_many_arguments)]
pub fn apply_expression_weights_topo(
    positions: &[V3], tris: &[[u32; 3]], tri_tags: &[u8], tri_loops: &[Option<String>],
    lm: &HeadLandmarks, joints: &mut [[u8; 4]], weights: &mut [[u8; 4]], full: bool,
) {
    let nv = positions.len();
    let (mut v_mask, mut v_oral_tag, mut v_face_tag) = (vec![0u16; nv], vec![false; nv], vec![false; nv]);
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); nv];

    for (ti, &t) in tris.iter().enumerate() {
        let bit = tri_loops.get(ti).and_then(|o| o.as_deref()).map_or(0, loop_bit);
        let tag = tri_tags.get(ti).copied().unwrap_or(TAG_FACE);
        if bit == 0 && tag != TAG_ORAL { continue; }
        for &v in &[t[0] as usize, t[1] as usize, t[2] as usize] {
            v_mask[v] |= bit;
            if tag == TAG_ORAL { v_oral_tag[v] = true; } else if tag == TAG_FACE { v_face_tag[v] = true; }
        }
        for &(u, v) in &[(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] { adj[u as usize].push(v); adj[v as usize].push(u); }
    }
    for nbrs in &mut adj { if !nbrs.is_empty() { nbrs.sort_unstable(); nbrs.dedup(); } }

    let hop_lid_up = bfs_hops(nv, &adj, 5, |v| (v_mask[v] & M_LID_UP) != 0);
    let hop_lid_lo = bfs_hops(nv, &adj, 5, |v| (v_mask[v] & M_LID_LO) != 0);
    let hop_sock = bfs_hops(nv, &adj, 6, |v| (v_mask[v] & M_EYE_SOCK) != 0);
    let hop_lid_out = bfs_hops(nv, &adj, 6, |v| (v_mask[v] & (M_LID_CR | M_BROW | M_NOSE | M_CHEEK)) != 0);
    let hop_ext = bfs_hops(nv, &adj, 5, |v| v_face_tag[v]);

    let s = lm.face_scale.max(0.25);
    let mir = |p: D3| [-p[0], p[1], p[2]];
    let pt = |n: &str| lm.pt(n).unwrap_or(lm.head_origin);
    let (pupil_l, eye_in_l, eye_up_l, eye_lo_l) = (pt("head.eye_l.pupil"), pt("head.eye_l.inner"), pt("head.eye_l.upper"), pt("head.eye_l.lower"));
    let (brow_in_l, brow_pk_l, brow_out_l) = (pt("head.brow_l.inner"), pt("head.brow_l.peak"), pt("head.brow_l.outer"));
    let brow_orb_l = lm.pt("head.brow_l.orbit").unwrap_or([brow_pk_l[0], brow_pk_l[1] - 0.008 * s, brow_pk_l[2]]);
    let (cheek_l, nose_ala_l, nose_tip, subnasale) = (pt("head.cheek_l.apex"), pt("head.nose.ala_l"), pt("head.nose.tip"), pt("head.nose.subnasale"));
    let (m_corner_l, stomion, m_upper, m_lower) = (pt("head.mouth.corner_l"), pt("head.mouth.stomion"), pt("head.mouth.upper_mid"), pt("head.mouth.lower_mid"));
    let pogonion = pt("head.chin.pogonion");
    let sublab = lm.pt("head.chin.sublabiale").unwrap_or([0.0, 0.5 * (m_lower[1] + pogonion[1]), m_lower[2]]);
    let eyec_l = [pupil_l[0], pupil_l[1], pupil_l[2] - lm.eye_radius - caput::eye_seat_back(s)];
    let (eye_half_open, m_corner_x) = ((0.52 * lm.eye_opening).max(0.008 * s), m_corner_l[0].abs().max(0.015 * s));
    let bone_limit = if full { FULL_EXPRESSION_BONE_COUNT } else { EXPRESSION_BONE_COUNT };
    let mut raw = [0.0f64; FULL_EXPRESSION_BONE_COUNT];

    for (vi, &pos) in positions.iter().enumerate() {
        let vm = v_mask[vi];
        if vm == 0 && !v_oral_tag[vi] { continue; }
        let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        unpack_weights(&mut raw[..bone_limit], &joints[vi], &weights[vi]);
        let (w_head, w_jaw) = (raw[BONE_HEAD as usize], raw[BONE_JAW as usize]);
        if w_head + w_jaw < 0.05 { continue; }

        let (mut head_taken, mut mouth_l_share, mut mouth_r_share) = (0.0f64, 0.0f64, 0.0f64);
        let (h_up, h_lo, h_sk, h_out) = (hop_lid_up[vi], hop_lid_lo[vi], hop_sock[vi], hop_lid_out[vi]);
        let on_tarsal = (vm & (M_LID_UP | M_LID_LO | M_EYE_SOCK)) != 0 && h_sk <= 2;

        for (is_left, sign) in [(true, 1.0f64), (false, -1.0f64)] {
            let x_s = p[0] * sign;
            let side_p = |q: D3| if is_left { q } else { mir(q) };
            let [b_brow, b_lid, b_cheek, b_bi, b_bo, b_llo, b_no] = if is_left {
                [BONE_BROW_L, BONE_EYELID_L, BONE_CHEEK_L, BONE_BROW_IN_L, BONE_BROW_OUT_L, BONE_EYELID_LO_L, BONE_NOSE_L]
            } else {
                [BONE_BROW_R, BONE_EYELID_R, BONE_CHEEK_R, BONE_BROW_IN_R, BONE_BROW_OUT_R, BONE_EYELID_LO_R, BONE_NOSE_R]
            };

            let (bi, bp, bo) = (side_p(brow_in_l), side_p(brow_pk_l), side_p(brow_out_l));
            let brow_y = smoothstep_f64(eye_up_l[1] + 0.0025 * s, brow_orb_l[1] + 0.001 * s, p[1]);
            let brow_side = smoothstep_f64(-0.008 * s, 0.008 * s, x_s);
            let f_brow_base = if !on_tarsal && (vm & (M_BROW | M_FOREHEAD | M_LID_CR | M_NOSE)) != 0 {
                let d_brow = ellip_dist(p, closest_on_seg(p, bi, bp), 0.017 * s, 0.016 * s, 0.024 * s)
                    .min(ellip_dist(p, closest_on_seg(p, bp, bo), 0.017 * s, 0.016 * s, 0.024 * s));
                0.85 * quartic_falloff(d_brow) * brow_side * brow_y
            } else { 0.0 };

            let ec = side_p(eyec_l);
            let canthus_arch = if x_s > 0.001 * s { quartic_falloff((((p[0] - ec[0]) / eye_half_open).abs()) * 0.58) } else { 0.0 };
            let sac_gate = if (vm & M_EYE_SOCK) != 0 { smoothstep_f64(0.002 * s, 0.010 * s, x_s) } else { 0.0 };
            let f_lid = eyelid_topo_weight(vm, M_LID_UP, M_LID_LO, h_up, h_lo, h_sk, h_out, false) * canthus_arch.max(0.35 * sac_gate);
            let cheek_y = 1.0 - smoothstep_f64(eye_lo_l[1] - 0.002 * s, ec[1], p[1]);
            let f_cheek = if !on_tarsal && (vm & (M_CHEEK | M_NASOLAB | M_LID_CR)) != 0 {
                0.68 * quartic_falloff(ellip_dist(p, side_p(cheek_l), 0.028 * s, 0.024 * s, 0.028 * s)) * smoothstep_f64(0.005 * s, 0.018 * s, x_s) * cheek_y
            } else { 0.0 };

            let (mut f_brow, mut f_brow_in, mut f_brow_out, mut f_lid_lo, mut f_nose) = (f_brow_base, 0.0, 0.0, 0.0, 0.0);
            if full {
                if f_brow_base > 0.0 || (!on_tarsal && (vm & (M_BROW | M_FOREHEAD | M_NOSE)) != 0) {
                    let span_bx = (brow_out_l[0] - brow_in_l[0]).abs().max(0.020 * s);
                    let t_bx = ((x_s - brow_in_l[0].abs()) / span_bx).clamp(0.0, 1.0);
                    let (s_in, s_out) = (1.0 - smoothstep_f64(0.18, 0.54, t_bx), smoothstep_f64(0.48, 0.84, t_bx));
                    f_brow_in = 0.82 * quartic_falloff(ellip_dist(p, bi, 0.018 * s, 0.016 * s, 0.024 * s)) * brow_side * brow_y * s_in;
                    f_brow_out = 0.82 * quartic_falloff(ellip_dist(p, bo, 0.018 * s, 0.016 * s, 0.024 * s)) * smoothstep_f64(0.006 * s, 0.018 * s, x_s) * brow_y * s_out;
                    f_brow = f_brow_base * (1.0 - (s_in + s_out).min(1.0));
                }
                f_lid_lo = eyelid_topo_weight(vm, M_LID_LO, M_LID_UP, h_lo, h_up, h_sk, h_out, true) * canthus_arch.max(0.30 * sac_gate);
                if !on_tarsal && (vm & (M_NOSE | M_NASOLAB | M_CHEEK)) != 0 && (vm & M_LIP_UP) == 0 {
                    let nose_y = smoothstep_f64(m_upper[1] + 0.002 * s, subnasale[1], p[1]) * (1.0 - smoothstep_f64(nose_tip[1] + 0.008 * s, eye_in_l[1], p[1]));
                    f_nose = 0.78 * quartic_falloff(ellip_dist(p, side_p(nose_ala_l), 0.015 * s, 0.014 * s, 0.018 * s)) * smoothstep_f64(0.002 * s, 0.010 * s, x_s) * nose_y;
                }
            }

            if w_head > 1e-6 {
                let sum_h = f_brow + f_lid + f_cheek + f_brow_in + f_brow_out + f_lid_lo + f_nose;
                if sum_h > 1e-6 {
                    let cap = sum_h.min(0.92);
                    let k = w_head * (cap / sum_h);
                    raw[b_brow as usize] += f_brow * k;
                    raw[b_lid as usize] += f_lid * k;
                    raw[b_cheek as usize] += f_cheek * k;
                    if full {
                        raw[b_bi as usize] += f_brow_in * k;
                        raw[b_bo as usize] += f_brow_out * k;
                        raw[b_llo as usize] += f_lid_lo * k;
                        raw[b_no as usize] += f_nose * k;
                    }
                    head_taken += cap;
                }
            }

            if (vm & (M_COMM | M_LIP_UP | M_LIP_LO | M_NASOLAB | M_CHEEK | M_ORAL | M_CHIN | M_JAW)) != 0 || v_oral_tag[vi] {
                let f_m = 0.76 * quartic_falloff(ellip_dist(p, side_p(m_corner_l), 0.022 * s, 0.019 * s, 0.024 * s))
                    * smoothstep_f64(0.36 * m_corner_x, 0.78 * m_corner_x, x_s);
                if is_left { mouth_l_share = f_m; } else { mouth_r_share = f_m; }
            }
        }

        let head_dom = smoothstep_f64(0.45, 0.78, w_head);
        let lat_x = 1.0 - smoothstep_f64(0.58 * m_corner_x, 0.94 * m_corner_x, p[0].abs());
        if full && head_dom > 1e-4 && (vm & M_LIP_LO) == 0 && ((vm & (M_LIP_UP | M_COMM | M_NASOLAB | M_NOSE | M_ORAL)) != 0 || v_oral_tag[vi]) {
            let lu_c = [0.0, 0.5 * (m_upper[1] + stomion[1]), m_upper[2] - 0.002 * s];
            let d_lu = ellip_dist(p, lu_c, 0.042 * s, 0.018 * s, 0.026 * s);
            let lu_y = smoothstep_f64(stomion[1] - 0.004 * s, stomion[1] - 0.0005 * s, p[1]) * (1.0 - smoothstep_f64(subnasale[1] - 0.001 * s, nose_tip[1], p[1]));
            let in_y = smoothstep_f64(stomion[1] - 0.002 * s, stomion[1] + 0.0005 * s, p[1]) * (1.0 - smoothstep_f64(m_upper[1] + 0.001 * s, subnasale[1] - 0.002 * s, p[1]));
            let in_z = if (vm & M_ORAL) != 0 || v_oral_tag[vi] { smoothstep_f64(stomion[2] - 0.018 * s, stomion[2] - 0.009 * s, p[2]) } else { 0.0 };
            let f_lu = head_dom * (0.90 * quartic_falloff(d_lu) * lu_y * lat_x).max(0.92 * in_y * in_z * lat_x);
            if f_lu > 1e-6 { raw[BONE_LIP_UP as usize] += w_head * f_lu; head_taken += f_lu; }
        }

        if head_taken > 1e-6 {
            let head_children: &[u8] = if full {
                &[
                    BONE_BROW_L, BONE_BROW_R, BONE_EYELID_L, BONE_EYELID_R, BONE_CHEEK_L, BONE_CHEEK_R,
                    BONE_BROW_IN_L, BONE_BROW_IN_R, BONE_BROW_OUT_L, BONE_BROW_OUT_R,
                    BONE_EYELID_LO_L, BONE_EYELID_LO_R, BONE_NOSE_L, BONE_NOSE_R, BONE_LIP_UP,
                ]
            } else {
                &[BONE_BROW_L, BONE_BROW_R, BONE_EYELID_L, BONE_EYELID_R, BONE_CHEEK_L, BONE_CHEEK_R]
            };
            let total_added: f64 = head_children.iter().map(|&b| raw[b as usize]).sum();
            if total_added > w_head * 0.92 {
                let shrink = (w_head * 0.92) / total_added;
                for &b in head_children { raw[b as usize] *= shrink; }
            }
            raw[BONE_HEAD as usize] = w_head * (1.0 - head_taken.min(0.92)).max(0.0);
        }

        if full && w_jaw > 1e-6 {
            let jaw_dom = smoothstep_f64(0.45, 0.78, w_jaw);
            let f_ll = if (vm & M_LIP_UP) == 0 && ((vm & (M_LIP_LO | M_COMM | M_CHIN | M_ORAL)) != 0 || v_oral_tag[vi]) {
                let ll_c = [0.0, 0.5 * (m_lower[1] + stomion[1]), m_lower[2] - 0.002 * s];
                let d_ll = ellip_dist(p, ll_c, 0.042 * s, 0.018 * s, 0.026 * s);
                let ll_y = (1.0 - smoothstep_f64(stomion[1] + 0.0005 * s, stomion[1] + 0.004 * s, p[1])) * smoothstep_f64(sublab[1] - 0.002 * s, m_lower[1] - 0.002 * s, p[1]);
                let ll_z = smoothstep_f64(stomion[2] - 0.018 * s, stomion[2] - 0.008 * s, p[2]);
                let in_y = (1.0 - smoothstep_f64(stomion[1] - 0.0005 * s, stomion[1] + 0.002 * s, p[1])) * smoothstep_f64(sublab[1] + 0.001 * s, m_lower[1] - 0.001 * s, p[1]);
                let in_m = if (vm & M_ORAL) != 0 || v_oral_tag[vi] { 0.92 * in_y * ll_z * lat_x } else { 0.0 };
                jaw_dom * (0.90 * quartic_falloff(d_ll) * ll_y * lat_x * ll_z).max(in_m)
            } else { 0.0 };
            let f_ch = if v_face_tag[vi] && (vm & (M_CHIN | M_JAW | M_LIP_LO)) != 0 {
                0.78 * quartic_falloff(ellip_dist(p, pogonion, 0.024 * s, 0.018 * s, 0.024 * s))
                    * (1.0 - smoothstep_f64(sublab[1] - 0.001 * s, m_lower[1], p[1]))
            } else { 0.0 };
            let f_tg = if v_oral_tag[vi] && !v_face_tag[vi] && hop_ext[vi] >= 1 && w_jaw >= 0.40 {
                (match hop_ext[vi] { 1 => 0.45, 2 => 0.80, _ => 0.86 }) * (1.0 - smoothstep_f64(0.42 * m_corner_x, 0.96 * m_corner_x, p[0].abs()))
            } else { 0.0 };
            let sum_j = f_ll + f_ch + f_tg;
            if sum_j > 1e-6 {
                let cap = sum_j.min(0.90);
                let k = w_jaw * (cap / sum_j);
                raw[BONE_LIP_LO as usize] += f_ll * k;
                raw[BONE_CHIN as usize] += f_ch * k;
                raw[BONE_TONGUE as usize] += f_tg * k;
                raw[BONE_JAW as usize] = w_jaw * (1.0 - cap);
            }
        }

        let m_tot = (mouth_l_share + mouth_r_share).min(0.85);
        if m_tot > 1e-6 {
            let pool = raw[BONE_HEAD as usize] + raw[BONE_JAW as usize] + if full { raw[BONE_LIP_UP as usize] + raw[BONE_LIP_LO as usize] } else { 0.0 };
            if pool > 1e-6 {
                let k_norm = pool * (m_tot / (mouth_l_share + mouth_r_share));
                raw[BONE_MOUTH_L as usize] += mouth_l_share * k_norm;
                raw[BONE_MOUTH_R as usize] += mouth_r_share * k_norm;
                let keep = (1.0 - m_tot).max(0.0);
                raw[BONE_HEAD as usize] *= keep;
                raw[BONE_JAW as usize] *= keep;
                if full { raw[BONE_LIP_UP as usize] *= keep; raw[BONE_LIP_LO as usize] *= keep; }
            }
        }

        (joints[vi], weights[vi]) = quantize_weights_slice(&raw[..bone_limit]);
    }
}
