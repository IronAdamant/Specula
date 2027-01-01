//! Surface-closed-loop multi-prop SDF hand grip solver (`DISC-C1`).
//!
//! Solves 15-bone hand wrap & opposed thumb against exact local prop cross-section SDFs
//! ([`GripShape`]) using build-time mesh-measured phalanx volar/dorsal/lateral & palmar MCP pad
//! envelopes, radius-adaptive distal palmar seating, torsion-free parallel-convergent curl planes,
//! 1D monotone volar-surface SDF bisection (`14..45 mm`), and honest skin-surface telemetry.

#![forbid(unsafe_code)]

use specula_core::dmath;
use specula_model::ModelLandmark;
use crate::ik;
use crate::interact::{ortho_frame, turn_model, unit_or, GripKind, HandSide};
use crate::math::{math3, qangle_deg, qarc, qaxis_rad, qmul, qnorm, qrot, rotation_of, Affine, V3};
use crate::skeleton::{Pose, Skeleton};

const DIGIT_NAMES: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];
const SEG_SAMPLES: [f32; 6] = [0.18, 0.34, 0.50, 0.66, 0.82, 0.94];
const KISS_CLEARANCE_M: f32 = 0.00025; const PALM_CLEARANCE_M: f32 = 0.00035;
const ULNAR_DEG: f32 = -10.0; const MCP_IDX_HI: f32 = 68.0;
const S_OFF_THICK: f32 = 0.08; const S_OFF_THIN: f32 = -0.04;
const THUMB_BASE_LIFT_M: f32 = 0.0024; const THUMB_IP_LIFT_M: f32 = 0.0018;

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 { let t = if (e1 - e0).abs() > 1e-7 { ((x - e0) / (e1 - e0)).clamp(0.0, 1.0) } else { 0.0 }; t * t * (3.0 - 2.0 * t) }

/// Exact shortest Euclidean distance between two 3D line segments `[a0, a1]` and `[b0, b1]`.
pub fn seg_to_seg_dist(a0: V3, a1: V3, b0: V3, b1: V3) -> f32 {
    let (d1, d2, r) = (math3::sub(a1, a0), math3::sub(b1, b0), math3::sub(a0, b0));
    let (a, e, f, c) = (math3::dot(d1, d1), math3::dot(d2, d2), math3::dot(d2, r), math3::dot(d1, r));
    let (s, t) = if a <= 1e-12 && e <= 1e-12 { (0.0, 0.0) } else if a <= 1e-12 { (0.0, (f / e).clamp(0.0, 1.0)) } else if e <= 1e-12 { ((-c / a).clamp(0.0, 1.0), 0.0) } else {
        let (b, den) = (math3::dot(d1, d2), a * e - math3::dot(d1, d2) * math3::dot(d1, d2));
        let mut s = if den.abs() > 1e-12 { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
        let tn = b * s + f;
        let t = if tn < 0.0 { s = (-c / a).clamp(0.0, 1.0); 0.0 } else if tn > e { s = ((b - c) / a).clamp(0.0, 1.0); 1.0 } else { tn / e };
        (s, t)
    };
    math3::length(math3::sub(math3::add(a0, math3::scale(d1, s)), math3::add(b0, math3::scale(d2, t))))
}

/// Parametric local cross-section shape of a gripped handle, haft, hilt, or bow riser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GripShape { Cylinder { r: f32 }, TaperedHaft { r0: f32, r1: f32, span: f32 }, EllipticalHilt { rx: f32, rz: f32 }, CurvedRiser { r: f32, curvature: f32 } }

impl GripShape {
    pub fn check(&self) -> Result<(), String> {
        let ok_r = |r: f32| r.is_finite() && (0.001..=0.25).contains(&r);
        let ok = match *self {
            Self::Cylinder { r } => ok_r(r), Self::EllipticalHilt { rx, rz } => ok_r(rx) && ok_r(rz),
            Self::TaperedHaft { r0, r1, span } => ok_r(r0) && ok_r(r1) && span.is_finite() && (0.01..=5.0).contains(&span),
            Self::CurvedRiser { r, curvature } => ok_r(r) && curvature.is_finite() && curvature.abs() <= 25.0,
        };
        if ok { Ok(()) } else { Err("invalid GripShape parameters (radii in 0.001..=0.25 m, span in 0.01..=5.0 m, |curvature| <= 25 m^-1)".into()) }
    }
    pub fn effective_radius_m(&self) -> f32 {
        match *self { Self::Cylinder { r } | Self::CurvedRiser { r, .. } => r.max(0.002), Self::TaperedHaft { r0, r1, .. } => (0.5 * (r0 + r1)).max(0.002), Self::EllipticalHilt { rx, rz } => (0.5 * (rx + rz)).max(0.002) }
    }
    pub fn scaled(&self, inv_scale: f32) -> Self {
        let s = inv_scale.max(1e-4);
        match *self {
            Self::Cylinder { r } => Self::Cylinder { r: (r * s).max(0.002) }, Self::EllipticalHilt { rx, rz } => Self::EllipticalHilt { rx: (rx * s).max(0.002), rz: (rz * s).max(0.002) },
            Self::TaperedHaft { r0, r1, span } => Self::TaperedHaft { r0: (r0 * s).max(0.002), r1: (r1 * s).max(0.002), span: (span * s).max(0.01) },
            Self::CurvedRiser { r, curvature } => Self::CurvedRiser { r: (r * s).max(0.002), curvature: curvature / s },
        }
    }
    /// Exact local signed distance `phi_prop(p)` in prop frame (`+Y` longitudinal axis).
    pub fn phi_prop(&self, q: V3) -> f32 {
        match *self {
            Self::Cylinder { r } => dmath::hypot(q[0], q[2]) - r,
            Self::TaperedHaft { r0, r1, span } => { let l = span.max(1e-4); let (u, m) = ((q[1] / l + 0.5).clamp(0.0, 1.0), (r1 - r0) / l); (dmath::hypot(q[0], q[2]) - (r0 + (r1 - r0) * u)) / (1.0 + m * m).sqrt() }
            Self::EllipticalHilt { rx, rz } => {
                let (a, b, px, pz) = (rx.max(1e-4), rz.max(1e-4), q[0].abs().max(1e-9), q[2].abs().max(1e-9));
                let m2 = a.min(b) * a.min(b); let (ka, kb) = (a * a - m2, b * b - m2);
                let g = |s: f32| { let (u, v) = (a * px / (s + ka), b * pz / (s + kb)); u * u + v * v - 1.0 };
                let (mut lo, mut hi) = (1e-16f32, 2.0 * (a * px).max(b * pz) + m2 + 1e-6);
                for _ in 0..64 { let mid = (lo * hi).sqrt(); if g(mid) > 0.0 { lo = mid; } else { hi = mid; } }
                let s = (lo * hi).sqrt(); let dist = dmath::hypot(px - a * a * px / (s + ka), pz - b * b * pz / (s + kb));
                if (px / a) * (px / a) + (pz / b) * (pz / b) < 1.0 { -dist } else { dist }
            }
            Self::CurvedRiser { r, curvature } => if curvature.abs() <= 1e-4 { dmath::hypot(q[0], q[2]) - r } else { let ik = 1.0 / curvature; dmath::hypot(q[0], dmath::hypot(q[1], q[2] + ik) - ik.abs()) - r },
        }
    }
}

/// Model-space prop SDF field & seating helpers.
#[derive(Clone, Copy)]
pub struct PropField { pub center: V3, pub right: V3, pub axis: V3, pub fwd: V3, pub shape: GripShape }

impl PropField {
    pub fn new(center: V3, fwd_hint: V3, up_hint: V3, shape: GripShape) -> Self { let f = ortho_frame(fwd_hint, up_hint); Self { center, right: f[0], axis: f[1], fwd: f[2], shape } }
    pub fn to_local(&self, p: V3) -> V3 { let d = math3::sub(p, self.center); [math3::dot(d, self.right), math3::dot(d, self.axis), math3::dot(d, self.fwd)] }
    pub fn phi(&self, p: V3) -> f32 { self.shape.phi_prop(self.to_local(p)) }
    pub fn stand_off_along(&self, p_dir: V3, clear_m: f32) -> f32 { let mut rd = self.shape.effective_radius_m(); for _ in 0..3 { rd -= self.phi(math3::sub(self.center, math3::scale(p_dir, rd))); } rd.max(0.001) + clear_m }
    pub fn radial_from_axis(&self, p: V3) -> V3 {
        let q = self.to_local(p);
        let cx_z = match self.shape { GripShape::CurvedRiser { curvature, .. } if curvature.abs() > 1e-4 => { let ik = 1.0 / curvature; dmath::hypot(q[1], ik) * ik.signum() - ik } _ => 0.0 };
        math3::add(math3::scale(self.right, q[0]), math3::scale(self.fwd, q[2] - cx_z))
    }
}

/// Runtime-resolved phalanx volar/dorsal/lateral & palmar MCP pad radii (with bone-length fallback).
#[derive(Clone, Copy)]
pub struct RuntimeHandEnvelope { pub r_volar: [[f32; 3]; 5], pub r_dorsal: [[f32; 3]; 5], pub r_lateral: [[f32; 3]; 5], pub mcp_pad_pos: [Option<V3>; 5], pub mcp_pad_thick: [f32; 5], pub base_r: [f32; 5], pub palm_len: f32, pub thick_t: f32, pub ultra_t: f32, pub has_mesh_landmarks: bool, pub is_hero_hand: bool }

/// Prepared palmar seating target & wrist posture angles.
#[derive(Clone, Copy)]
pub struct PalmarSeatPlan { pub env: RuntimeHandEnvelope, pub seat_skin_rest: V3, pub palm_clear_m: f32, pub target_ext_deg: f32, pub ulnar_deg: f32, pub hand_scale: f32 }

impl RuntimeHandEnvelope {
    /// Like palm length and pad positions, landmark radii are already in rest model
    /// space. Only the external prop and world clearances need the inverse actor scale.
    pub fn resolve(landmarks: &[ModelLandmark], suf: &str, palm_len: f32, _actor_scale: f32) -> Self {
        const DIG_S: [f32; 5] = [1.06, 1.00, 1.03, 0.95, 0.84]; const SEG_S: [f32; 3] = [0.064, 0.050, 0.039];
        let find_lm = |name: &str| landmarks.iter().find(|l| l.name == name);
        let has_mesh_landmarks = find_lm(&format!("hand_{suf}.volar.middle_1")).is_some();
        let (mut r_volar, mut r_dorsal, mut r_lateral, mut mcp_pad_pos, mut mcp_pad_thick, mut base_r) = ([[0.0f32; 3]; 5], [[0.0f32; 3]; 5], [[0.0f32; 3]; 5], [None; 5], [0.0f32; 5], [0.0f32; 5]);
        for (d, dn) in DIGIT_NAMES.iter().enumerate() {
            let fb_pad = (palm_len * 0.070 * DIG_S[d]).max(0.002);
            if let Some(lm) = find_lm(&format!("hand_{suf}.mcp_pad.{dn}")) {
                mcp_pad_pos[d] = Some(lm.pos);
                mcp_pad_thick[d] = lm.radius_m.max(0.002);
            } else {
                mcp_pad_thick[d] = fb_pad;
            }
            base_r[d] = find_lm(&format!("{dn}.tip_{suf}")).map_or(fb_pad * 1.35, |l| l.radius_m.max(0.003));
            for j in 0..3 {
                let (seg, fb_v) = (j + 1, (palm_len * SEG_S[j] * DIG_S[d]).max(0.002));
                let radius = |side: &str, fallback| find_lm(&format!("hand_{suf}.{side}.{dn}_{seg}"))
                    .map_or(fallback, |l| l.radius_m.max(0.0015));
                r_volar[d][j] = radius("volar", fb_v);
                r_dorsal[d][j] = radius("dorsal", fb_v * 0.86);
                r_lateral[d][j] = radius("lateral", fb_v * 1.02);
            }
        }
        let is_hero_hand = has_mesh_landmarks && r_volar[2][1] < 0.82 * base_r[2];
        Self { r_volar, r_dorsal, r_lateral, mcp_pad_pos, mcp_pad_thick, base_r, palm_len, thick_t: 0.0, ultra_t: 0.0, has_mesh_landmarks, is_hero_hand }
    }

    pub fn volar_at(&self, d: usize, j: usize, s: f32, power_pad: bool, thin_t: f32, unit_scale: f32) -> f32 {
        const FLAT_M: [[f32; 3]; 5] = [[0.00095, 0.00145, 0.00025], [0.00070, 0.00130, 0.00010], [0.00110, 0.00130, 0.00145], [0.00060, 0.00125, 0.00025], [0.00095, 0.00115, 0.00010]];
        const HERO_WEB_K: [f32; 4] = [0.78, 0.93, 1.26, 1.56];
        let r_mid = self.r_volar[d][j];
        let (r_lo, r_hi, sc) = (if j > 0 { 0.5 * (self.r_volar[d][j - 1] + r_mid) } else { r_mid * 1.04 }, if j < 2 { 0.5 * (r_mid + self.r_volar[d][j + 1]) } else { r_mid * 0.84 }, s.clamp(0.0, 1.0));
        let r_taper = if sc <= 0.5 { r_lo + (r_mid - r_lo) * (sc * 2.0) } else { r_mid + (r_hi - r_mid) * ((sc - 0.5) * 2.0) };
        let flat_sub = FLAT_M[d][j] * unit_scale * (4.0 * sc * (1.0 - sc)).max(0.0).sqrt() * 0.80;
        if self.is_hero_hand && power_pad {
            if d == 0 && j > 0 {
                let ip_w = if j == 1 { smoothstep(0.45, 1.0, sc) } else { 1.0 - smoothstep(0.0, 0.55, sc) };
                let tip_taper = if j == 2 && sc > 0.62 { let u = (sc - 0.62) / 0.45; (1.0 - u * u).max(0.30).sqrt() } else { 1.0 };
                (r_taper.min(self.base_r[0] * (0.42 - 0.10 * thin_t - 0.076 * self.ultra_t + 0.03 * ip_w) * tip_taper) - flat_sub).max(0.0020 * unit_scale)
            } else {
                let pip_w = if j == 0 { smoothstep(0.68, 0.96, sc) } else if j == 1 { 1.0 - smoothstep(0.06, 0.38, sc) } else { 0.0 };
                let pip_pad = (1.0 - thin_t) * pip_w * unit_scale * match d { 2 => 0.00034 + 0.00016 * self.thick_t, 4 => 0.00140, _ => 0.0 };
                let k_vol = match (d, j) {
                    (4, 2) if sc >= 0.25 => 0.945 - 0.045 * thin_t - 0.065 * self.ultra_t,
                    (4, _) => 0.945 - 0.045 * thin_t,
                    (2, _) => 0.890 - 0.005 * thin_t + 0.028 * self.thick_t,
                    _ => 0.890 - 0.005 * thin_t,
                };
                let mut r_eff = r_taper * k_vol + pip_pad;
                if j == 0 && d > 0 { let web_w = 1.0 - smoothstep(0.05, if d == 4 { 0.43 } else { 0.32 }, sc); r_eff = r_eff.max(r_taper * (1.0 - web_w) + self.base_r[d] * HERO_WEB_K[d - 1] * (1.0 + 0.04 * thin_t) * web_w); }
                (r_eff - flat_sub).max(r_taper * 0.52)
            }
        } else if self.has_mesh_landmarks && power_pad {
            let f_scale = if d > 0 { 1.0 - 0.145 * thin_t } else { 1.0 };
            let lbs_lift = if d == 0 && j > 0 { let ip_w = if j == 1 { smoothstep(0.45, 1.0, sc) } else { 1.0 - smoothstep(0.0, 0.55, sc) }; (THUMB_BASE_LIFT_M + 0.00060 * thin_t + THUMB_IP_LIFT_M * ip_w) * unit_scale }
                else if j == 0 && d >= 3 { (1.0 - 0.65 * thin_t) * (if d == 4 { 0.0030 } else { 0.0016 }) * (1.0 - (sc / 0.70).min(1.0)) * unit_scale } else { 0.0 };
            (r_taper * f_scale + lbs_lift - flat_sub).max(r_taper * 0.52)
        } else { r_taper }
    }
}

/// Computes radius-adaptive distal palmar seating (`hand.palm -> distal MCP cradle`) & wrist angles.
#[allow(clippy::too_many_arguments)]
pub fn plan_palmar_seat(landmarks: &[ModelLandmark], hand: HandSide, wrist_rest: V3, palm_rest_local: V3, palmar_rest: V3, distal_rest: V3, radial_rest: V3, palm_len: f32, r_eff: f32, grip_kind: GripKind, actor_scale: f32) -> PalmarSeatPlan {
    const CUP_PAD_M: [f32; 4] = [0.0, 0.0, 0.0019, 0.0034];
    let (inv_scale, env) = (1.0 / actor_scale, RuntimeHandEnvelope::resolve(landmarks, hand.suffix(), palm_len, actor_scale));
    let (hand_scale, power_pad) = (if env.has_mesh_landmarks { (palm_len * actor_scale / 0.106).clamp(0.72, 1.35) } else { 1.0 }, matches!(grip_kind, GripKind::Power | GripKind::Rein));
    let r_norm = (r_eff / palm_len.max(1e-4)).clamp(0.03, 0.35);
    let (t_distal, s_pinky) = (smoothstep(0.185, 0.062, r_norm), env.mcp_pad_pos[4].map_or(0.93 * palm_len, |pp| math3::dot(math3::sub(pp, wrist_rest), distal_rest)));
    let (s_distal, h_skin) = if env.is_hero_hand {
        // `landmarks.rs` already places `hand_{side}.mcp_pad.*` on the unmorphed palmar skin surface;
        // add only posed `handGripPad` cupping lift (`4.1..6.8 mm`), decoupling thin rods (`thin_only`).
        let thick_seat = smoothstep(0.126, 0.163, r_norm);
        let (thin_only, s_base, lift_base) = (smoothstep(0.095, 0.068, r_norm), -0.02 - 0.12 * t_distal - 0.045 * thick_seat, 0.0041 + 0.0007 * t_distal - 0.00085 * thick_seat);
        let s_off = s_base + (-0.04 - s_base) * thin_only;
        let sd = if grip_kind == GripKind::Pinch { 0.96 * palm_len } else { (s_pinky - s_off * palm_len).clamp(0.68 * palm_len, 1.38 * palm_len) };
        let (mut hs, h_mid) = (math3::dot(palm_rest_local, palmar_rest), env.mcp_pad_pos[2].map(|pp| math3::dot(math3::sub(pp, wrist_rest), palmar_rest)));
        let cradle_lift = if power_pad { (lift_base + (0.0068 - lift_base) * thin_only) * hand_scale * inv_scale } else { 0.0 };
        for (d, &pp) in env.mcp_pad_pos.iter().enumerate().skip(1) {
            if let Some(pp) = pp {
                let mut h_d = math3::dot(math3::sub(pp, wrist_rest), palmar_rest);
                if d == 1 { if let Some(hm) = h_mid { h_d = h_d.min(hm + 0.0010 * inv_scale); } }
                hs = hs.max(h_d + cradle_lift);
            }
        }
        (sd, hs)
    } else {
        let s_off = S_OFF_THICK + (S_OFF_THIN - S_OFF_THICK) * t_distal;
        let sd = if grip_kind == GripKind::Pinch { 0.92 * palm_len } else { (s_pinky - s_off * palm_len).clamp(0.68 * palm_len, 0.92 * palm_len) };
        let mut hs = math3::dot(palm_rest_local, palmar_rest);
        if env.has_mesh_landmarks {
            for (d, &pp) in env.mcp_pad_pos.iter().enumerate().skip(1) {
                if let Some(pp) = pp {
                    let lift = if power_pad { (CUP_PAD_M[d - 1] + 0.0002) * hand_scale * inv_scale } else { 0.0 };
                    hs = hs.max(math3::dot(math3::sub(pp, wrist_rest), palmar_rest) + env.mcp_pad_thick[d] + lift);
                }
            }
        }
        (sd, hs)
    };
    let seat_skin_rest = math3::add(math3::add(math3::scale(distal_rest, s_distal), math3::scale(radial_rest, math3::dot(palm_rest_local, radial_rest))), math3::scale(palmar_rest, h_skin));
    PalmarSeatPlan { env, seat_skin_rest, palm_clear_m: PALM_CLEARANCE_M * inv_scale, target_ext_deg: 15.2 + 2.2 * (1.0 - t_distal), ulnar_deg: (ULNAR_DEG - 2.0 * (1.0 - t_distal)) * hand.sign(), hand_scale }
}

/// Computes honest skin-surface penetration (m) of a phalanx segment `[a, b]` against `phi_prop`.
pub fn segment_skin_penetration_m<F: Fn(f32) -> f32>(a: V3, b: V3, phi_at: impl Fn(V3) -> f32, r_volar: F) -> f32 { SEG_SAMPLES.iter().map(|&s| (r_volar(s) - phi_at(math3::lerp(a, b, s))).max(0.0)).fold(0.0f32, f32::max) }

fn kiss_m_for(prop: &PropField, env: &RuntimeHandEnvelope, actor_scale: f32) -> f32 {
    if env.is_hero_hand { return 0.00005 / actor_scale; }
    (KISS_CLEARANCE_M + if matches!(prop.shape, GripShape::EllipticalHilt { .. }) || prop.shape.effective_radius_m() * actor_scale >= 0.0195 { 0.0002 } else { 0.0 }) / actor_scale
}

/// Solves all 15 phalanges via 1D monotone volar-surface SDF bisection & 2-zone opposed thumb lock.
#[allow(clippy::too_many_arguments)]
pub fn solve_digits_sdf(skel: &Skeleton, pose: &mut Pose, model: &mut [Affine], hand: HandSide, hand_idx: usize, palmar_rest: V3, distal_rest: V3, prop: &PropField, env_in: &RuntimeHandEnvelope, grip_kind: GripKind, thumb_oppose: bool, hand_scale: f32, actor_scale: f32) -> (bool, Option<f32>, Option<f32>, f32) {
    let r_norm_d = prop.shape.effective_radius_m() / env_in.palm_len.max(1e-4);
    let mut env_buf = *env_in; env_buf.thick_t = smoothstep(0.126, 0.163, r_norm_d); env_buf.ultra_t = smoothstep(0.155, 0.165, r_norm_d); let env = &env_buf;
    let (suf, inv_scale, unit_scale) = (hand.suffix(), 1.0 / actor_scale, hand_scale / actor_scale);
    let (thin_t, kiss_m, power_pad) = (smoothstep(0.105, 0.060, prop.shape.effective_radius_m() / env.palm_len.max(1e-4)), kiss_m_for(prop, env, actor_scale), matches!(grip_kind, GripKind::Power | GripKind::Rein));
    let chains: [Option<[usize; 3]>; 5] = core::array::from_fn(|di| { let dn = DIGIT_NAMES[di]; Some([skel.find(&format!("{dn}_1_{suf}"))?, skel.find(&format!("{dn}_2_{suf}"))?, skel.find(&format!("{dn}_3_{suf}"))?]) });
    if chains.iter().all(Option::is_none) { return (false, None, None, 0.0); }

    let hand_rot = rotation_of(&model[hand_idx]);
    let (palmar_now, distal_now) = (unit_or(qrot(hand_rot, palmar_rest), prop.fwd), unit_or(qrot(hand_rot, distal_rest), [0.0, -1.0, 0.0]));
    let shaft_pl = unit_or(math3::sub(prop.axis, math3::scale(palmar_now, math3::dot(prop.axis, palmar_now))), prop.axis);
    let mut u_wrap = unit_or(math3::cross(palmar_now, shaft_pl), distal_now);
    if math3::dot(u_wrap, distal_now) < 0.0 { u_wrap = math3::scale(u_wrap, -1.0); }

    let conv_deg_arr: [f32; 4] = match (chains[1], chains[2], chains[3], chains[4]) {
        (Some([i1, i2, _]), Some([m1, _, _]), Some([r1, _, _]), Some([p1, p2, _])) if grip_kind != GripKind::Flat => {
            let z = [i1, m1, r1, p1].map(|b| math3::dot(model[b].t, shaft_pl));
            let (z_mid, w) = (0.5 * (z[1] + z[2]), [1usize, 2, 3, 4].map(|d| env.r_lateral[d][0] * 0.96));
            let l_ref = (0.26 * (math3::length(math3::sub(model[i2].t, model[i1].t)) + math3::length(math3::sub(model[p2].t, model[p1].t)))).max(0.015 * inv_scale);
            let want_z = [z_mid + w[1] + 1.04 * w[0], z_mid + w[1] * 0.98, z_mid - w[2] * 0.98, z_mid - w[2] - 1.04 * w[3]];
            core::array::from_fn(|k| dmath::atan2((want_z[k] - z[k]).clamp(-0.0045 * inv_scale, 0.0045 * inv_scale), l_ref).to_degrees().clamp(-4.5, 4.5))
        }
        _ => [0.0; 4],
    };
    const PIP_POWER_HI: [f32; 4] = [94.0, 99.0, 104.0, 108.0]; const DIP_POWER_HI: [f32; 4] = [68.0, 73.0, 78.0, 82.0]; const CMC_CUP_DEG: [f32; 4] = [0.0, 1.5, 4.0, 7.0];
    let mcp_idx_base = if env.is_hero_hand { MCP_IDX_HI + (88.0 - MCP_IDX_HI) * thin_t } else { MCP_IDX_HI };
    let mcp_power_hi = [mcp_idx_base, mcp_idx_base + 8.0, mcp_idx_base + 17.0, (mcp_idx_base + 28.0).min(98.0)];
    let (mut max_pen_m, mut finger_rad_sum, mut finger_count, mut finger_caps, mut prev_total_curl, mut prev_pip_deg) = (0.0f32, [0.0f32; 3], 0usize, [None; 6], 360.0f32, 180.0f32);
    let first_root_range = |lo0: f32, hi0: f32, steps: usize, f: &dyn Fn(f32) -> f32| -> f32 {
        let (mut start, mut best_t, mut best_v) = (false, lo0, f32::NEG_INFINITY);
        for k in 0..=steps {
            let t = lo0 + (hi0 - lo0) * (k as f32 / steps as f32); let v = f(t);
            if v > best_v { (best_v, best_t) = (v, t); }
            if !start { start = v >= 0.0; } else if v < 0.0 {
                let (mut lo, mut h) = (lo0 + (hi0 - lo0) * ((k - 1) as f32 / steps as f32), t);
                for _ in 0..10 { let mid = 0.5 * (lo + h); if f(mid) >= 0.0 { lo = mid; } else { h = mid; } }
                return lo;
            }
        }
        if start { hi0 } else { best_t }
    };

    for di in [4usize, 3, 2, 1] {
        let Some(bones @ [b1, b2, _]) = chains[di] else { continue };
        let (d_idx, mut u_dir_d) = (di - 1, u_wrap);
        if grip_kind != GripKind::Flat {
            let cur_p1 = unit_or(math3::sub(model[b2].t, model[b1].t), distal_now);
            let cur_pl = unit_or(math3::sub(cur_p1, math3::scale(palmar_now, math3::dot(cur_p1, palmar_now))), u_wrap);
            let conv_sgn = if math3::dot(math3::cross(palmar_now, u_wrap), shaft_pl) >= 0.0 { 1.0 } else { -1.0 };
            u_dir_d = unit_or(qrot(qaxis_rad(palmar_now, (conv_sgn * conv_deg_arr[d_idx]).to_radians()), u_wrap), u_wrap);
            turn_model(pose, model, b1, qarc(cur_pl, u_dir_d));
            if CMC_CUP_DEG[d_idx] > 0.0 && power_pad { turn_model(pose, model, b1, qaxis_rad(unit_or(math3::cross(u_dir_d, palmar_now), prop.axis), CMC_CUP_DEG[d_idx].to_radians())); }
            ik::fk_from(skel, pose, model, b1);
        }
        let (flex_axis, tls) = (unit_or(math3::cross(u_dir_d, palmar_now), prop.axis), core::array::from_fn::<V3, 3, _>(|k| skel.inverse_bind[bones[k]].apply_point(skel.tails[bones[k]])));
        let solve_one_link = |pose: &mut Pose, model: &mut [Affine], j: usize, f0_scale: Option<f32>| {
            let b = bones[j];
            let (j_pos, cur_vec) = (model[b].t, math3::sub(model[b].apply_point(tls[j]), model[b].t));
            let mut hi_deg = match grip_kind { GripKind::Flat => [6.0f32, 6.0, 4.0][j], GripKind::Pinch => [76.0, 96.0, 68.0][j], GripKind::Power | GripKind::Rein => [mcp_power_hi[d_idx], PIP_POWER_HI[d_idx], DIP_POWER_HI[d_idx]][j] };
            if power_pad && env.is_hero_hand && j == 1 { let b0 = [89.8f32, 99.0, 104.0, 108.0][d_idx]; hi_deg = b0 + (115.0 + d_idx as f32 * 5.0 - b0) * thin_t; }
            if power_pad && env.is_hero_hand && j == 2 {
                let pnk_dip = if d_idx == 3 { 12.0 * env.ultra_t } else { 0.0 };
                hi_deg = (hi_deg + 18.0 * thin_t + pnk_dip).min(44.0 + 44.0 * thin_t + pnk_dip + d_idx as f32 * 3.0);
            }
            if power_pad && di < 4 && j == 1 && !env.has_mesh_landmarks { hi_deg = hi_deg.min((prev_pip_deg + 0.5).max(30.0)); }
            if power_pad && di < 4 && j == 2 && !env.is_hero_hand { hi_deg = hi_deg.min((prev_total_curl - 1.5 - qangle_deg(pose.local[bones[0]].r) - qangle_deg(pose.local[bones[1]].r)).max(2.0)); }
            let lo_rad = if grip_kind == GripKind::Flat || j == 0 { 0.0 } else { (-24.0f32).to_radians() };
            let hi_rad = hi_deg.to_radians().max(lo_rad);
            let seg_clear = |th: f32| -> f32 {
                let tip = math3::add(j_pos, qrot(qaxis_rad(flex_axis, th), cur_vec));
                [0.10f32, 0.18, 0.34, 0.50, 0.66, 0.82, 0.94, 1.0].iter().filter(|&&s| if j == 0 { s >= 0.16 } else if di == 4 && j == 2 && env.ultra_t > 0.5 { s >= 0.30 } else { true }).map(|&s| {
                    let r_v = env.volar_at(di, j, s, power_pad, thin_t, unit_scale);
                    let r_eff_v = if j < 2 && s > 0.95 { r_v.max(env.volar_at(di, j + 1, 0.18, power_pad, thin_t, unit_scale) + 0.0005 * inv_scale) } else { r_v };
                    prop.phi(math3::lerp(j_pos, tip, s)) - r_eff_v - kiss_m
                }).fold(f32::MAX, f32::min)
            };
            let mut theta = if grip_kind == GripKind::Flat { if seg_clear(hi_rad) >= 0.0 { hi_rad } else { 0.0 } } else { first_root_range(lo_rad, hi_rad, 20, &seg_clear) };
            if let Some(sc) = f0_scale { let cand = theta * sc; if seg_clear(cand) >= 0.0 { theta = cand; } }
            turn_model(pose, model, b, qaxis_rad(flex_axis, theta)); ik::fk_from(skel, pose, model, b);
        };

        if env.is_hero_hand && power_pad && thin_t > 0.5 {
            // Coupled 3-link thin-handle wrap: test partial MCP closure so PIP lands near the rod tangent.
            let (saved_r, mut best_f0) = (bones.map(|b| pose.local[b].r), (f32::NEG_INFINITY, 1.0f32));
            for f0 in [0.42f32, 0.56, 0.70, 0.84, 1.00] {
                for k in 0..3 { pose.local[bones[k]].r = saved_r[k]; }
                ik::fk_from(skel, pose, model, bones[0]);
                for (j, sc) in [(0, Some(f0)), (1, None), (2, None)] { solve_one_link(pose, model, j, sc); }
                let (mut hits, mut gsum, mut gmin) = (0.0f32, 0.0f32, f32::MAX);
                for j in 0..3 {
                    let (a, b_end) = (model[bones[j]].t, model[bones[j]].apply_point(tls[j]));
                    for &s in &SEG_SAMPLES {
                        let g = (prop.phi(math3::lerp(a, b_end, s)) - env.volar_at(di, j, s, power_pad, thin_t, unit_scale)).max(0.0);
                        if g <= 0.0021 * inv_scale { hits += 1.0; }
                        gsum += g.min(0.012 * inv_scale); gmin = gmin.min(g);
                    }
                }
                let sc = if gmin <= 0.0012 * inv_scale { hits * 10.0 - gsum * 400.0 * actor_scale } else { -1e6 };
                if sc > best_f0.0 { best_f0 = (sc, f0); }
            }
            for k in 0..3 { pose.local[bones[k]].r = saved_r[k]; }
            ik::fk_from(skel, pose, model, bones[0]);
            for (j, sc) in [(0, Some(best_f0.1)), (1, None), (2, None)] { solve_one_link(pose, model, j, sc); }
        } else { for j in 0..3 { solve_one_link(pose, model, j, None); } }

        for j in 0..3 {
            let (b, tip_now) = (bones[j], model[bones[j]].apply_point(tls[j]));
            max_pen_m = max_pen_m.max(segment_skin_penetration_m(model[b].t, tip_now, |p| prop.phi(p), |s| env.volar_at(di, j, s, power_pad, thin_t, unit_scale)));
            if j == 0 && (di == 1 || di == 2) { let rv = prop.radial_from_axis(math3::lerp(model[b].t, tip_now, 0.5)); if math3::length(rv) > 1e-6 { finger_rad_sum = math3::add(finger_rad_sum, math3::normalize(rv)); finger_count += 1; } }
        }
        prev_pip_deg = qangle_deg(pose.local[bones[1]].r); prev_total_curl = bones.iter().map(|&b| qangle_deg(pose.local[b].r)).sum();
        if di == 1 || di == 2 {
            let slot = if di == 1 { 0 } else { 3 };
            for j in 0..3 {
                if env.is_hero_hand && j != 1 { continue; }
                let b = bones[j];
                let cap_r = if env.is_hero_hand { env.r_dorsal[di][j] * 0.45 } else { env.r_dorsal[di][j].max(env.r_lateral[di][j] * 0.92) + if env.has_mesh_landmarks && power_pad && j == 1 { 0.0009 * hand_scale * inv_scale } else { 0.0 } };
                finger_caps[slot + j] = Some((model[b].t, model[b].apply_point(skel.inverse_bind[b].apply_point(skel.tails[b])), cap_r));
            }
        }
    }

    let (mut thumb_wrap_mm, mut thumb_finger_dot) = (None, None);
    if let Some([t1, t2, t3]) = chains[0] {
        let f_rad = if finger_count > 0 && math3::length(finger_rad_sum) > 1e-5 { math3::normalize(finger_rad_sum) } else { unit_or(math3::add(u_wrap, palmar_now), prop.fwd) };
        let tail3 = skel.inverse_bind[t3].apply_point(skel.tails[t3]);
        if thumb_oppose && grip_kind != GripKind::Flat {
            let (tw, td, tp) = solve_opposed_thumb_sdf(skel, pose, model, [t1, t2, t3], tail3, palmar_now, u_wrap, f_rad, prop, env, &finger_caps, power_pad, thin_t, hand_scale, actor_scale);
            (thumb_wrap_mm, thumb_finger_dot, max_pen_m) = (Some(tw), Some(td), max_pen_m.max(tp));
        } else { max_pen_m = max_pen_m.max(segment_skin_penetration_m(model[t3].t, model[t3].apply_point(tail3), |p| prop.phi(p), |s| env.volar_at(0, 2, s, false, thin_t, unit_scale))); }
    }
    (true, thumb_wrap_mm, thumb_finger_dot, max_pen_m)
}

#[allow(clippy::too_many_arguments)]
fn solve_opposed_thumb_sdf(skel: &Skeleton, pose: &mut Pose, model: &mut [Affine], [t1, t2, t3]: [usize; 3], tail3: V3, palmar_now: V3, u_wrap: V3, f_rad: V3, prop: &PropField, env: &RuntimeHandEnvelope, finger_caps: &[Option<(V3, V3, f32)>; 6], power_pad: bool, thin_t: f32, hand_scale: f32, actor_scale: f32) -> (f32, f32, f32) {
    let (inv_scale, unit_scale) = (1.0 / actor_scale, hand_scale / actor_scale);
    let (kiss_m, finger_kiss_m, cmc) = (kiss_m_for(prop, env, actor_scale), (if env.has_mesh_landmarks { 0.00055 } else { 0.00095 }) * inv_scale, model[t1].t);
    let seg_len = |a: V3, b: V3| math3::length(math3::sub(b, a)).max(1e-4);
    let (l1, l2, l3) = (seg_len(cmc, model[t2].t), seg_len(model[t2].t, model[t3].t), seg_len(model[t3].t, model[t3].apply_point(tail3)));
    let t1_rest = unit_or(math3::sub(model[t2].t, cmc), palmar_now);
    let (t2_rest, t3_rest) = (unit_or(math3::sub(model[t3].t, model[t2].t), t1_rest), unit_or(math3::sub(model[t3].apply_point(tail3), model[t3].t), t1_rest));
    let v_raw = math3::sub(t3_rest, math3::scale(t1_rest, math3::dot(t3_rest, t1_rest)));
    let volar_rest = if math3::length(v_raw) > 0.02 { math3::normalize(v_raw) } else { unit_or(math3::sub(palmar_now, math3::scale(t1_rest, math3::dot(palmar_now, t1_rest))), palmar_now) };
    let p_perp = unit_or(math3::sub(palmar_now, math3::scale(prop.axis, math3::dot(palmar_now, prop.axis))), prop.fwd);
    let e_palm = unit_or(math3::sub(p_perp, math3::scale(t1_rest, math3::dot(p_perp, t1_rest))), u_wrap);
    let (e_ulnar, has_caps) = (unit_or(math3::cross(t1_rest, e_palm), prop.axis), finger_caps[1].is_some());
    let phi_fingers = |a: V3, b: V3, r_th: f32| finger_caps.iter().flatten().map(|&(fa, fb, fr)| seg_to_seg_dist(a, b, fa, fb) - (r_th + fr)).fold(f32::MAX, f32::min);
    let phi_dorsal_im2 = |a: V3, b: V3, r_th: f32| [finger_caps[1], finger_caps[4]].into_iter().flatten().map(|c| seg_to_seg_dist(a, b, c.0, c.1) - (r_th + c.2)).fold(f32::MAX, f32::min);
    let min_ip_cmc = if env.has_mesh_landmarks { (0.835 * (l1 + l2)).max(0.0685 * inv_scale).min(0.96 * (l1 + l2)) } else { 0.835 * (l1 + l2) };
    let (r_th2, r_th3) = (env.volar_at(0, 1, 0.5, power_pad, thin_t, unit_scale), env.volar_at(0, 2, 0.55, power_pad, thin_t, unit_scale));
    let measure_thumb = |p_mcp: V3, p_ip: V3, p_tip: V3| -> (f32, f32) {
        let (mut min_g, mut rad_acc) = (f32::MAX, [0.0f32; 3]);
        for &(a, b, dj, smp) in &[(p_mcp, p_ip, 1usize, [0.22f32, 0.52, 0.80, 0.98]), (p_ip, p_tip, 2usize, [0.05, 0.35, 0.62, 0.86])] {
            for &s in &smp { let p = math3::lerp(a, b, s); let g = (prop.phi(p) - env.volar_at(0, dj, s, power_pad, thin_t, unit_scale)).max(0.0); min_g = min_g.min(g); rad_acc = math3::add(rad_acc, math3::scale(unit_or(prop.radial_from_axis(p), palmar_now), 1.0 / (g * actor_scale + 0.0015))); }
        }
        (min_g, math3::dot(unit_or(rad_acc, palmar_now), f_rad))
    };

    let thick = prop.shape.effective_radius_m() * actor_scale > 0.019;
    // Modes: `0` = conservative ROM, `1` = clinical 3D power-grip opposition ROM, `2` = guaranteed
    // collision-free opposition fallback so `best_out` is never `None` (no unposed thumb skewering).
    let lims = |mode: u8| -> (f32, f32, f32, f32, f32) {
        if !env.has_mesh_landmarks { (64.0, 68.0, 19.0, 43.8, 48.8) } else if mode >= 2 { (51.2, 51.8, 9.5, 51.4, 59.2) }
        else if env.is_hero_hand { if mode == 1 { (50.5, 51.6, 11.0, 51.2, 59.0) } else { (46.0, 48.5, 13.5, 46.5, 53.0) } }
        else if mode == 1 { if thick { (50.5, 51.6, 10.5, 51.2, 59.0) } else { (50.0, 51.4, 11.5, 51.2, 59.0) } }
        else if thick { (48.0, 50.0, 15.0, 43.8, 48.8) } else { (39.5, 41.4, 12.5, 43.8, 48.8) }
    };
    let eval_cmc = |a_deg: f32, b_deg: f32, roll_deg: f32, mode: u8| -> Option<(f32, V3, V3, f32, f32, f32)> {
        let (max_sw_deg, max_cmc_deg, _, mcp_hi, ip_hi) = lims(mode);
        let (fallback, sw_deg) = (mode >= 2, dmath::hypot(a_deg, b_deg));
        if sw_deg > max_sw_deg { return None; }
        let t1_dir = if sw_deg < 1e-4 { t1_rest } else { let (ss, cs) = dmath::sin_cos(sw_deg.to_radians()); unit_or(math3::add(math3::scale(t1_rest, cs), math3::scale(math3::add(math3::scale(e_palm, a_deg / sw_deg), math3::scale(e_ulnar, b_deg / sw_deg)), ss)), t1_rest) };
        let mcp = math3::add(cmc, math3::scale(t1_dir, l1));
        let mcp_req = if env.is_hero_hand { let r0 = env.volar_at(0, 1, 0.18, power_pad, thin_t, unit_scale); if fallback { r0 * 0.88 } else { r0 + (0.0014 - 0.00105 * env.ultra_t) * inv_scale } }
            else if fallback { env.volar_at(0, 1, 0.0, power_pad, thin_t, unit_scale) * 0.78 } else { env.volar_at(0, 1, 0.0, power_pad, thin_t, unit_scale) + kiss_m };
        if prop.phi(mcp) < mcp_req { return None; }

        let q_sw = qarc(t1_rest, t1_dir);
        let vol_sw = unit_or(math3::sub(qrot(q_sw, volar_rest), math3::scale(t1_dir, math3::dot(qrot(q_sw, volar_rest), t1_dir))), p_perp);
        let inw_mcp = unit_or(math3::scale(prop.radial_from_axis(mcp), -1.0), math3::scale(p_perp, -1.0));
        let v_inw = unit_or(math3::sub(inw_mcp, math3::scale(t1_dir, math3::dot(inw_mcp, t1_dir))), vol_sw);
        let v_base = if env.is_hero_hand {
            let mut u_h = unit_or(math3::cross(t1_dir, prop.axis), v_inw);
            if math3::dot(u_h, math3::sub(inw_mcp, math3::scale(f_rad, 0.35))) < 0.0 { u_h = math3::scale(u_h, -1.0); }
            unit_or(math3::add(math3::scale(u_h, 0.80), math3::scale(v_inw, 0.20)), u_h)
        } else { v_inw };
        let (sr, cr) = dmath::sin_cos(roll_deg.to_radians());
        let v_flex0 = unit_or(math3::add(math3::scale(v_base, cr), math3::scale(unit_or(math3::cross(t1_dir, v_base), prop.axis), sr)), v_base);
        let max_tw = if env.is_hero_hand {
            let (ch_max, ch_sw) = (dmath::cos(0.5 * max_cmc_deg.to_radians()), dmath::cos(0.5 * sw_deg.to_radians()).max(1e-4));
            (if ch_sw > ch_max { 2.0 * dmath::acos((ch_max / ch_sw).clamp(-1.0, 1.0)) } else { 0.0 }).min(46.0f32.to_radians())
        } else { ((max_cmc_deg * max_cmc_deg - sw_deg * sw_deg).max(0.0).sqrt()).min(32.0).to_radians() };
        let tw_clamped = dmath::atan2(math3::dot(math3::cross(vol_sw, v_flex0), t1_dir), math3::dot(vol_sw, v_flex0)).clamp(-max_tw, max_tw);
        let q_cmc = qnorm(qmul(qaxis_rad(t1_dir, tw_clamped), q_sw));
        if qangle_deg(q_cmc) > max_cmc_deg + 0.05 { return None; }
        let v_flex = unit_or(qrot(qaxis_rad(t1_dir, tw_clamped), vol_sw), v_flex0);
        if env.is_hero_hand && !fallback && math3::dot(v_flex, prop.axis).abs() > 0.64 { return None; }

        let (min_span, max_ax) = (if fallback { min_ip_cmc * 0.84 } else if env.is_hero_hand { 0.72 * (l1 + l2) } else { min_ip_cmc }, if env.is_hero_hand { 0.92 } else if fallback { 0.82 } else { 0.68 });
        if env.is_hero_hand {
            let (t2_c, mut best_arch) = (qrot(q_cmc, t2_rest), None::<(f32, f32, f32)>);
            for ip_d in if thin_t > 0.5 && !fallback { [24.0f32, 34.0, 44.0, 54.0] } else { [16.0, 28.0, 40.0, 50.0] } {
                if ip_d > ip_hi { continue; }
                let eval_arch = |th: f32| -> (f32, V3, V3) {
                    let ((s2, c2), (s3, c3)) = (dmath::sin_cos(th.to_radians()), dmath::sin_cos((th + ip_d).to_radians()));
                    let (d2, d3) = (math3::add(math3::scale(t1_dir, c2), math3::scale(v_flex, s2)), math3::add(math3::scale(t1_dir, c3), math3::scale(v_flex, s3)));
                    let p_ip = math3::add(mcp, math3::scale(d2, l2));
                    let (p_tip, t3_cm) = (math3::add(p_ip, math3::scale(d3, l3)), qrot(qarc(t2_c, d2), qrot(q_cmc, t3_rest)));
                    if math3::length(math3::sub(p_ip, cmc)) < min_span || qangle_deg(qarc(t2_c, d2)) > mcp_hi + 0.4 || qangle_deg(qarc(t3_cm, d3)) > ip_hi + 0.6 || math3::dot(d3, prop.axis).abs() >= max_ax { return (-1.0, p_ip, p_tip); }
                    let cp2 = SEG_SAMPLES.iter().map(|&u| prop.phi(math3::lerp(mcp, p_ip, u)) - env.volar_at(0, 1, u, power_pad, thin_t, unit_scale) - kiss_m).fold(f32::MAX, f32::min);
                    let cp3 = SEG_SAMPLES.iter().map(|&u| prop.phi(math3::lerp(p_ip, p_tip, u)) - env.volar_at(0, 2, u, power_pad, thin_t, unit_scale) - kiss_m).fold(f32::MAX, f32::min);
                    (cp2.min(cp3), p_ip, p_tip)
                };
                let (lo0, hi0, mut started, mut th) = (-12.0f32, mcp_hi, false, None);
                for k in 0..=20 {
                    let t = lo0 + (hi0 - lo0) * (k as f32 / 20.0); let v = eval_arch(t).0;
                    if !started { if v >= 0.0 { started = true; th = Some(t); } } else if v >= 0.0 { th = Some(t); } else {
                        let (mut lo, mut hi) = (lo0 + (hi0 - lo0) * ((k - 1) as f32 / 20.0), t);
                        for _ in 0..8 { let mid = 0.5 * (lo + hi); if eval_arch(mid).0 >= 0.0 { lo = mid; } else { hi = mid; } }
                        th = Some(lo); break;
                    }
                }
                let Some(th) = th else { continue };
                let (cf, p_ip, p_tip) = eval_arch(th);
                let ((sm, cm), (si, ci)) = (dmath::sin_cos(th.to_radians()), dmath::sin_cos((th + ip_d).to_radians()));
                let (vp2, vp3) = (math3::add(math3::scale(t1_dir, -sm), math3::scale(v_flex, cm)), math3::add(math3::scale(t1_dir, -si), math3::scale(v_flex, ci)));
                let (pd2, pd3) = (math3::dot(vp2, unit_or(math3::scale(prop.radial_from_axis(math3::lerp(mcp, p_ip, 0.65)), -1.0), inw_mcp)), math3::dot(vp3, unit_or(math3::scale(prop.radial_from_axis(math3::lerp(p_ip, p_tip, 0.50)), -1.0), inw_mcp)));
                if pd2 < (if fallback { 0.08 } else { 0.14 }) || pd3 < (if fallback { -0.12 } else { -0.06 }) { continue; }
                let (min_g, _) = measure_thumb(mcp, p_ip, p_tip);
                let tip_opp = math3::dot(unit_or(prop.radial_from_axis(math3::lerp(p_ip, p_tip, 0.55)), palmar_now), f_rad);
                if tip_opp >= (if fallback { 0.20 } else { -0.22 }) { continue; }
                let gs = [(mcp, p_ip, 1usize, 0.45f32), (mcp, p_ip, 1, 0.72), (mcp, p_ip, 1, 0.94), (p_ip, p_tip, 2, 0.22), (p_ip, p_tip, 2, 0.52), (p_ip, p_tip, 2, 0.82)].map(|(a, b, dj, s)| (prop.phi(math3::lerp(a, b, s)) - env.volar_at(0, dj, s, power_pad, thin_t, unit_scale)).max(0.0));
                let (hits, pad_mean, f_pen, ax_pen) = (gs.iter().filter(|&&g| g <= 0.0020 * inv_scale).count() as f32, gs.iter().sum::<f32>() / 6.0, (-phi_fingers(p_ip, p_tip, r_th3 * 0.30)).max(0.0), math3::dot(v_flex, prop.axis).abs());
                let asc = (-cf).max(0.0) * 50000.0 + min_g * 700.0 + pad_mean * 2400.0 + (6.0 - hits) * 5.0 + f_pen * 15.0 + ax_pen * 3.0 + (0.80 - pd2).max(0.0) * 1.4 + (0.65 - pd3).max(0.0) * 0.4 + (tip_opp + 0.55).max(0.0) * 2.0 + 0.0006 * sw_deg;
                if best_arch.as_ref().is_none_or(|b| asc < b.0) { best_arch = Some((asc, th, ip_d)); }
            }
            let (asc, mcp_deg, ip_deg) = best_arch?;
            return Some((asc, t1_dir, v_flex, tw_clamped, mcp_deg, ip_deg));
        }

        let bisect_seg = |orig: V3, len: f32, base_deg: f32, lo0: f32, hi0: f32, dj: usize, r_th: f32, kin_ok: &dyn Fn(f32, V3, V3) -> bool| -> Option<(f32, V3, V3, f32)> {
            let eval = |deg: f32| -> (f32, V3, V3) {
                let (s, c) = dmath::sin_cos((base_deg + deg).to_radians());
                let dir = math3::add(math3::scale(t1_dir, c), math3::scale(v_flex, s));
                let end = math3::add(orig, math3::scale(dir, len));
                if !kin_ok(deg, dir, end) { return (-1.0, dir, end); }
                let u_lo = if dj == 1 && fallback { 0.16 } else { 0.02 };
                let cp = [0.02f32, 0.18, 0.34, 0.50, 0.66, 0.82, 0.94, 1.0].iter().filter(|&&u| u >= u_lo).map(|&u| prop.phi(math3::lerp(orig, end, u)) - env.volar_at(0, dj, u, power_pad, thin_t, unit_scale) - kiss_m).fold(f32::MAX, f32::min);
                (cp.min(phi_fingers(orig, end, r_th * 0.92) - finger_kiss_m), dir, end)
            };
            let c_lo = eval(lo0).0;
            if c_lo < 0.0 && !fallback { return None; }
            let best = if c_lo < 0.0 {
                let (mut bd, mut bc) = (lo0, c_lo);
                for k in 1..=12 { let d = lo0 + (hi0 - lo0) * (k as f32 / 12.0); let cv = eval(d).0; if cv > bc { (bc, bd) = (cv, d); } }
                if bc < -0.002 * inv_scale { return None; }
                bd
            } else if eval(hi0).0 >= 0.0 { hi0 } else {
                let (mut lo, mut hi) = (lo0, hi0);
                for _ in 0..10 { let mid = 0.5 * (lo + hi); if eval(mid).0 >= 0.0 { lo = mid; } else { hi = mid; } }
                lo
            };
            let (cf, dir, end) = eval(best);
            Some((best, dir, end, cf))
        };

        let t2_c = qrot(q_cmc, t2_rest);
        let (mcp_deg, t2_dir, ip, c1) = bisect_seg(mcp, l2, 0.0, if fallback { 0.0 } else { 2.0 }, mcp_hi, 1, r_th2, &|_, dir, end| math3::length(math3::sub(end, cmc)) >= min_span && qangle_deg(qarc(t2_c, dir)) <= mcp_hi + 0.4 && dmath::acos(math3::dot(t1_dir, dir).clamp(-1.0, 1.0)).to_degrees() <= mcp_hi + 0.4)?;
        let t3_cm = qrot(qarc(t2_c, t2_dir), qrot(q_cmc, t3_rest));
        let (ip_deg, t3_dir, tip, c2) = bisect_seg(ip, l3, mcp_deg, if fallback { 0.0 } else { 3.0 }, ip_hi, 2, r_th3, &|deg, dir, _| (!thick || deg <= 25.0 || math3::dot(dir, prop.axis).abs() < max_ax) && qangle_deg(qarc(t3_cm, dir)) <= ip_hi + 0.6 && dmath::acos(math3::dot(t2_dir, dir).clamp(-1.0, 1.0)).to_degrees() <= ip_hi + 0.6)?;
        if math3::dot(t3_dir, prop.axis).abs() >= max_ax { return None; }

        let (min_g, opp_dot) = measure_thumb(mcp, ip, tip);
        if opp_dot >= (if fallback { 0.15 } else { -0.25 }) { return None; }
        let dor_gap = if has_caps && env.has_mesh_landmarks { (phi_dorsal_im2(math3::lerp(ip, tip, 0.35), tip, r_th3 * 0.94) - finger_kiss_m).abs().min(0.004 * inv_scale) } else { 0.0 };
        let score = (-c1.min(c2)).max(0.0) * 50000.0 + min_g * 1400.0 + dor_gap * 240.0 + (opp_dot + 0.50).max(0.0) * 2.0 + 0.0012 * (mcp_deg - ip_deg).abs() + 0.0008 * sw_deg;
        Some((score, t1_dir, v_flex, tw_clamped, mcp_deg, ip_deg))
    };

    let (mut best_sc, mut best_out) = (f32::MAX, None);
    for mode in [0u8, 1, 2] {
        if mode == 1 && !env.has_mesh_landmarks { continue; }
        if mode == 2 && best_out.is_some() { break; }
        let (mut best_in, mut found, na0) = ((0.0f32, 0.0f32, 0.0f32), false, if mode >= 1 { 4i32 } else { 3i32 });
        for &(sa, sr, na, nr) in &[(lims(mode).2, 12.0f32, na0, 2i32), (4.5, 6.0, 2, 1), (1.5, 2.5, 2, 1)] {
            let ((ba, bb, br), mut stage_best) = (best_in, f32::MAX);
            for ia in -na..=na { for ib in -na..=na { for ir in -nr..=nr {
                let (a, b, r) = (ba + ia as f32 * sa, bb + ib as f32 * sa, (br + ir as f32 * sr).clamp(-36.0, 36.0));
                if let Some((sc, d1, vf, tw, md, id)) = eval_cmc(a, b, r, mode) {
                    if sc < stage_best { (stage_best, best_in, found) = (sc, (a, b, r), true); }
                    if sc < best_sc { (best_sc, best_out) = (sc, Some((d1, vf, tw, md, id))); }
                }
            }}}
            if !found { best_in = (18.0, 0.0, 0.0); }
        }
    }

    if let Some((t1_dir, v_flex, tw_rad, mcp_deg, ip_deg)) = best_out {
        turn_model(pose, model, t1, qnorm(qmul(qaxis_rad(t1_dir, tw_rad), qarc(t1_rest, t1_dir))));
        ik::fk_from(skel, pose, model, t1);
        for (bone, deg) in [(t2, mcp_deg), (t3, mcp_deg + ip_deg)] {
            let cur_end = if bone == t2 { model[t3].t } else { model[t3].apply_point(tail3) };
            let (s, c) = dmath::sin_cos(deg.to_radians());
            let want = math3::add(math3::scale(t1_dir, c), math3::scale(v_flex, s));
            turn_model(pose, model, bone, qarc(unit_or(math3::sub(cur_end, model[bone].t), want), want));
            ik::fk_from(skel, pose, model, bone);
        }
    }

    let tip_f = model[t3].apply_point(tail3);
    let pen2 = segment_skin_penetration_m(model[t2].t, model[t3].t, |p| prop.phi(p), |s| env.volar_at(0, 1, s, power_pad, thin_t, unit_scale));
    let pen3 = segment_skin_penetration_m(model[t3].t, tip_f, |p| prop.phi(p), |s| env.volar_at(0, 2, s, power_pad, thin_t, unit_scale));
    let (best_gap, opp_dot) = measure_thumb(model[t2].t, model[t3].t, tip_f);
    (best_gap * actor_scale * 1000.0, opp_dot, pen2.max(pen3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::Json;

    #[test]
    fn actor_scale_does_not_rescale_model_landmarks() {
        let landmarks = ["hand_r.mcp_pad.middle", "middle.tip_r", "hand_r.volar.middle_1",
            "hand_r.dorsal.middle_1", "hand_r.lateral.middle_1"].map(|name| ModelLandmark {
            name: name.into(), bone_idx: None, pos: [0.0, 0.095, 0.01], radius_m: 0.006,
            frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        });
        for scale in [0.5, 1.0, 2.0] {
            let plan = plan_palmar_seat(&landmarks, HandSide::Right, [0.0; 3], [0.0, 0.05, 0.0],
                [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 0.106, 0.014, GripKind::Power, scale);
            let env = plan.env;
            assert_eq!(env.mcp_pad_pos[2], Some(landmarks[0].pos));
            assert_eq!([env.mcp_pad_thick[2], env.base_r[2], env.r_volar[2][0],
                env.r_dorsal[2][0], env.r_lateral[2][0]], [0.006; 5]);
            assert_eq!(plan.palm_clear_m * scale, PALM_CLEARANCE_M);
        }
    }

    #[test]
    fn grip_shape_sdfs_and_json_round_trip_are_exact() {
        for s in [GripShape::Cylinder { r: 0.015 }, GripShape::TaperedHaft { r0: 0.012, r1: 0.018, span: 0.20 }, GripShape::EllipticalHilt { rx: 0.010, rz: 0.018 }, GripShape::CurvedRiser { r: 0.013, curvature: 2.5 }] { assert!(GripShape::from_json(&s.to_json(), 0.015).unwrap() == s && s.phi_prop([0.0, 0.0, 0.0]) < -0.008); }
        assert_eq!(GripShape::from_json(&Json::Null, 0.014).unwrap(), GripShape::Cylinder { r: 0.014 });
        let (ell, tap) = (GripShape::EllipticalHilt { rx: 0.010, rz: 0.018 }, GripShape::TaperedHaft { r0: 0.012, r1: 0.018, span: 0.20 });
        assert!((ell.phi_prop([0.014, 0.0, 0.0]) - 0.004).abs() < 1e-5 && (ell.phi_prop([0.0, 0.0, -0.021]) - 0.003).abs() < 1e-5);
        assert!(tap.phi_prop([0.015, -0.10, 0.0]) > 0.002 && tap.phi_prop([0.015, 0.10, 0.0]) < -0.002 && (GripShape::CurvedRiser { r: 0.012, curvature: 4.0 }.phi_prop([0.012, 0.0, 0.0])).abs() < 1e-5);
    }

    #[test]
    fn honest_skin_penetration_catches_volar_flesh_clip_when_bone_centerline_is_outside() {
        let pen_m = segment_skin_penetration_m([0.018, -0.02, 0.0], [0.018, 0.02, 0.0], |p| (GripShape::Cylinder { r: 0.015 }).phi_prop(p), |_| 0.006);
        assert!((pen_m * 1000.0 - 3.0).abs() < 1e-3, "expected 3.0 mm skin pen, got {:.3} mm", pen_m * 1000.0);
    }
}
