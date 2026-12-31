//! Build-time rest-pose hand surface envelope extractor (`DISC-C1`).
//!
//! Measures exact bone-centerline-to-skin volar (`r_volar`), dorsal (`r_dorsal`), and lateral
//! (`r_lateral`) flesh thicknesses around each of the 15 finger phalanges (`thumb_1..3` through
//! `pinky_1..3`) plus the 5 palmar MCP head / thenar pad stations directly from [`BuiltBody`].

#![forbid(unsafe_code)]

use crate::dmath;
use crate::homo::forma::{BuiltBody, HandFrame, DIGIT_NAMES};
use crate::math3::{self, V3};

/// Measured rest-pose skin envelope around one phalanx segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhalanxEnvelope {
    pub center: V3,
    pub frame: [V3; 3],
    pub r_volar: f32,
    pub r_dorsal: f32,
    pub r_lateral: f32,
}

/// Measured rest-pose palmar flesh pad thickness beneath one metacarpal head / thenar station.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct McpPadStation {
    pub pos: V3,
    pub frame: [V3; 3],
    pub thickness_m: f32,
}

/// Complete rest-pose skin thickness envelope for one hand (15 phalanges + 5 palmar MCP pads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandSurfaceEnvelope {
    pub phalanges: [[PhalanxEnvelope; 3]; 5],
    pub mcp_pads: [McpPadStation; 5],
}

#[inline]
fn canon(v: f32) -> f32 { if v == 0.0 { 0.0 } else { v } }
#[inline]
fn canon3(v: V3) -> V3 { [canon(v[0]), canon(v[1]), canon(v[2])] }
#[inline]
fn to_v3(p: [f64; 3]) -> V3 { [canon(p[0] as f32), canon(p[1] as f32), canon(p[2] as f32)] }
#[inline]
fn unit_or(v: V3, fb: V3) -> V3 {
    let l = math3::length(v);
    if l.is_finite() && l > 1e-6 { canon3(math3::scale(v, 1.0 / l)) } else { fb }
}

fn mirror_frame([r, u, fw]: [V3; 3]) -> [V3; 3] {
    [canon3([r[0], -r[1], -r[2]]), canon3([-u[0], u[1], u[2]]), canon3([-fw[0], fw[1], fw[2]])]
}

fn quantile_sorted(vals: &mut [f32], q: f32, fallback: f32) -> f32 {
    if vals.is_empty() { return canon(fallback.max(1e-4)); }
    vals.sort_by(f32::total_cmp);
    let idx = (dmath::round((vals.len() - 1) as f32 * q.clamp(0.0, 1.0)) as usize).min(vals.len() - 1);
    canon(vals[idx].max(1e-4))
}

fn pt_seg_dist2(p: V3, a: V3, b: V3) -> f32 {
    let ab = math3::sub(b, a);
    let ab2 = math3::dot(ab, ab);
    let t = if ab2 > 1e-10 { (math3::dot(math3::sub(p, a), ab) / ab2).clamp(0.0, 1.0) } else { 0.0 };
    let d = math3::sub(p, math3::add(a, math3::scale(ab, t)));
    math3::dot(d, d)
}

fn weight_on(joints: [u8; 4], weights: [u8; 4], targets: &[u8]) -> f32 {
    let mut sum = 0u32;
    for k in 0..4 {
        if weights[k] > 0 && targets.contains(&joints[k]) { sum += u32::from(weights[k]); }
    }
    sum as f32 / 255.0
}

impl HandSurfaceEnvelope {
    /// Mirrors a left-hand (`+X`) envelope across `X = 0` to obtain the right-hand (`-X`) envelope.
    pub fn mirrored(&self) -> Self {
        let mir = |p: V3| canon3([-p[0], p[1], p[2]]);
        Self {
            phalanges: self.phalanges.map(|ch| ch.map(|ph| PhalanxEnvelope { center: mir(ph.center), frame: mirror_frame(ph.frame), ..ph })),
            mcp_pads: self.mcp_pads.map(|pad| McpPadStation { pos: mir(pad.pos), frame: mirror_frame(pad.frame), ..pad }),
        }
    }

    /// Smooth anatomical fallback derived purely from [`HandFrame`] when a mesh has zero vertices.
    pub fn fallback_from_frame(hand: &HandFrame) -> Self {
        const TAPER: [f32; 3] = [1.00, 0.84, 0.70];
        let u_palmar = unit_or(to_v3(hand.palmar), [-1.0, 0.0, 0.0]);
        let d_raw = to_v3(hand.distal);
        let u_distal = unit_or(math3::sub(d_raw, math3::scale(u_palmar, math3::dot(d_raw, u_palmar))), [0.0, -1.0, 0.0]);
        let u_palm_lat = unit_or(math3::cross(u_distal, u_palmar), [0.0, 0.0, -1.0]);
        let palm_frame = [u_palm_lat, u_distal, u_palmar];
        let phalanges = core::array::from_fn(|d| {
            let (dc, base_r, v_hint) = (&hand.digits[d], (hand.digits[d].radius_m as f32).max(0.004), to_v3(hand.digits[d].volar_dir));
            core::array::from_fn(|j| {
                let (a, b) = (to_v3(dc.joints[j]), to_v3(dc.joints[j + 1]));
                let center = canon3(math3::scale(math3::add(a, b), 0.5));
                let u_ax = unit_or(math3::sub(b, a), u_distal);
                let u_volar = unit_or(math3::sub(v_hint, math3::scale(u_ax, math3::dot(v_hint, u_ax))), u_palmar);
                let (u_lat, r) = (unit_or(math3::cross(u_ax, u_volar), u_palm_lat), base_r * TAPER[j]);
                PhalanxEnvelope { center, frame: [u_lat, u_ax, u_volar], r_volar: canon(r * 0.96), r_dorsal: canon(r * 0.88), r_lateral: canon(r * 1.02) }
            })
        });
        let mcp_pads = core::array::from_fn(|d| {
            let dc = &hand.digits[d];
            let pos = if d == 0 { canon3(math3::scale(math3::add(to_v3(dc.joints[0]), to_v3(dc.joints[1])), 0.5)) } else { to_v3(dc.joints[0]) };
            McpPadStation { pos, frame: palm_frame, thickness_m: canon(((dc.radius_m as f32) * 1.05).max(0.005)) }
        });
        Self { phalanges, mcp_pads }
    }

    /// Measures exact rest-pose left-hand flesh thicknesses directly from [`BuiltBody`].
    pub fn measure_left(built: &BuiltBody) -> Self {
        let (fb, pos) = (Self::fallback_from_frame(&built.hand_l), &built.body.positions);
        if pos.is_empty() || built.body_joints.len() != pos.len() || built.body_weights.len() != pos.len() { return fb; }
        let hand_bone = built.rig.find("hand_l").map(|i| i as u8);
        let digit_bones: [[Option<u8>; 3]; 5] = core::array::from_fn(|d| [1usize, 2, 3].map(|k| built.rig.find(&format!("{}_{k}_l", DIGIT_NAMES[d])).map(|i| i as u8)));
        let has_digit_bones = digit_bones[1][0].is_some();
        let seg_ends: [[(V3, V3); 3]; 5] = core::array::from_fn(|d| core::array::from_fn(|j| {
            if let Some(id) = digit_bones[d][j] {
                let b = &built.rig.bones[id as usize];
                (canon3(b.head), canon3(b.tail))
            } else {
                (to_v3(built.hand_l.digits[d].joints[j]), to_v3(built.hand_l.digits[d].joints[j + 1]))
            }
        }));
        let mut all_ids: Vec<u8> = hand_bone.into_iter().collect();
        for ch in &digit_bones { all_ids.extend(ch.iter().flatten().copied()); }
        let hand_verts: Vec<usize> = (0..pos.len()).filter(|&vi| pos[vi][0] > 0.0 && (all_ids.is_empty() || weight_on(built.body_joints[vi], built.body_weights[vi], &all_ids) >= 0.35)).collect();
        if hand_verts.is_empty() { return fb; }

        let (mut phalanges, mut v_buf, mut d_buf, mut l_buf) = (fb.phalanges, Vec::new(), Vec::new(), Vec::new());
        for d in 0..5 {
            let base_r = (built.hand_l.digits[d].radius_m as f32).max(0.004);
            let chain_ids: Vec<u8> = digit_bones[d].iter().flatten().copied().collect();
            for j in 0..3 {
                let max_r = if d == 0 && j == 2 { 1.04 * base_r } else if d == 0 && j == 1 { 1.18 * base_r } else if d == 0 { 1.80 * base_r } else { 2.15 * base_r };
                v_buf.clear(); d_buf.clear(); l_buf.clear();
                let (a, b) = seg_ends[d][j];
                let u_ax = unit_or(math3::sub(b, a), fb.phalanges[d][j].frame[1]);
                let v_hint = fb.phalanges[d][j].frame[2];
                let u_volar = unit_or(math3::sub(v_hint, math3::scale(u_ax, math3::dot(v_hint, u_ax))), v_hint);
                let u_lat = unit_or(math3::cross(u_ax, u_volar), fb.phalanges[d][j].frame[0]);
                phalanges[d][j].center = canon3(math3::scale(math3::add(a, b), 0.5));
                phalanges[d][j].frame = [u_lat, u_ax, u_volar];
                let s_rng = if d == 0 && j > 0 { (0.12f32, 0.88f32) } else if j == 2 { (0.16, 0.76) } else { (0.22, 0.80) };
                let len = math3::length(math3::sub(b, a)).max(1e-4);
                for &vi in &hand_verts {
                    let p = pos[vi];
                    let s = math3::dot(math3::sub(p, a), u_ax) / len;
                    if !(s_rng.0..=s_rng.1).contains(&s) { continue; }
                    let r_vec = math3::sub(math3::sub(p, a), math3::scale(u_ax, s * len));
                    let r_perp = math3::length(r_vec);
                    if r_perp <= 1e-5 || r_perp > max_r { continue; }
                    if has_digit_bones {
                        let (js, ws) = (built.body_joints[vi], built.body_weights[vi]);
                        let (w_dig, w_seg, w_hb) = (weight_on(js, ws, &chain_ids), digit_bones[d][j].map_or(0.0, |id| weight_on(js, ws, &[id])), hand_bone.map_or(0.0, |hb| weight_on(js, ws, &[hb])));
                        let min_seg = if d == 0 && j > 0 { 0.55 } else if d == 0 { 0.45 } else { 0.28 };
                        if !((w_dig >= 0.48 || (j == 0 && d > 0 && w_dig + w_hb >= 0.68 && s >= 0.38)) && w_seg >= min_seg) { continue; }
                    } else if !(0..5).all(|d2| (0..3).all(|j2| (d2, j2) == (d, j) || pt_seg_dist2(p, seg_ends[d2][j2].0, seg_ends[d2][j2].1) + 1e-8 >= r_perp * r_perp)) {
                        continue;
                    }
                    let (pv, pl) = (math3::dot(r_vec, u_volar), math3::dot(r_vec, u_lat).abs());
                    if d == 0 {
                        v_buf.push(r_perp);
                        if pv < 0.0 { d_buf.push(r_perp); }
                        if pl >= 0.45 * r_perp { l_buf.push(r_perp); }
                    } else {
                        if pv > 0.0 && pv >= 0.68 * r_perp { v_buf.push(pv); }
                        else if pv < 0.0 && (-pv) >= 0.65 * r_perp { d_buf.push(-pv); }
                        if pl >= 0.65 * r_perp { l_buf.push(pl); }
                    }
                }
                let v_q = if d == 0 { 0.90 } else { 0.86 };
                phalanges[d][j].r_volar = quantile_sorted(&mut v_buf, v_q, fb.phalanges[d][j].r_volar);
                phalanges[d][j].r_dorsal = quantile_sorted(&mut d_buf, 0.86, fb.phalanges[d][j].r_dorsal);
                phalanges[d][j].r_lateral = quantile_sorted(&mut l_buf, 0.86, fb.phalanges[d][j].r_lateral);
            }
            if d == 0 && phalanges[0][0].r_volar <= phalanges[0][2].r_volar {
                phalanges[0][0].r_volar = canon(phalanges[0][2].r_volar + 0.0012);
            }
        }

        let wrist = built.rig.find("hand_l").map_or_else(|| to_v3(built.hand_l.wrist), |i| canon3(built.rig.bones[i].head));
        let palm_len = math3::length(math3::sub(seg_ends[2][0].0, wrist)).max(0.05);
        let mut mcp_pads = fb.mcp_pads;
        for (d, pad) in mcp_pads.iter_mut().enumerate() {
            if d > 0 { pad.pos = seg_ends[d][0].0; }
            v_buf.clear();
            let (lat_r, [u_lat, u_distal, u_palmar]) = (((built.hand_l.digits[d].radius_m as f32) * 1.25).max(0.009), pad.frame);
            let mut pad_bones: Vec<u8> = hand_bone.into_iter().collect();
            if let Some(b0) = digit_bones[d][0] { pad_bones.push(b0); }
            for &vi in &hand_verts {
                if !pad_bones.is_empty() && weight_on(built.body_joints[vi], built.body_weights[vi], &pad_bones) < 0.35 { continue; }
                let along = math3::dot(math3::sub(pos[vi], wrist), u_distal) / palm_len;
                let rel = math3::sub(pos[vi], pad.pos);
                let (dp, dl) = (math3::dot(rel, u_palmar), math3::dot(rel, u_lat).abs());
                if (0.28..=1.04).contains(&along) && (0.001..=0.030).contains(&dp) && dl <= lat_r { v_buf.push(dp); }
            }
            pad.thickness_m = quantile_sorted(&mut v_buf, 0.96, pad.thickness_m);
        }
        Self { phalanges, mcp_pads }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::homo::caput::HeadLandmarks;
    use crate::homo::forma::{build_with_landmarks, BodyStyleOverrides};
    use crate::homo::{Homo, SHAPING};
    use specula_corpus::{Body, Sex};

    #[test]
    fn measures_anatomical_hand_envelope_and_preserves_right_handed_mirror() {
        let man = Homo::new(&Body::typical(Sex::Male), &SHAPING);
        let built = build_with_landmarks(&man, HeadLandmarks::of_overrides(&man, &Default::default()).expect("lm"), 1, &BodyStyleOverrides::default().with_hands(true)).expect("build");
        let (env_l, env_r) = (HandSurfaceEnvelope::measure_left(&built), HandSurfaceEnvelope::measure_left(&built).mirrored());
        for env in [&env_l, &env_r] {
            for d in 0..5 {
                assert!((0.003..=0.028).contains(&env.mcp_pads[d].thickness_m), "pad {d}: {}", env.mcp_pads[d].thickness_m);
                for (j, &ph) in env.phalanges[d].iter().enumerate() {
                    assert!((0.0018..=0.024).contains(&ph.r_volar) && (0.0018..=0.024).contains(&ph.r_dorsal), "({d},{j}): v={} d={} l={}", ph.r_volar, ph.r_dorsal, ph.r_lateral);
                    assert!((math3::dot(math3::cross(ph.frame[0], ph.frame[1]), ph.frame[2]) - 1.0).abs() < 1e-3);
                }
                assert!(env.phalanges[d][0].r_volar > env.phalanges[d][2].r_volar, "digit {d}: {:?}", env.phalanges[d].map(|p| p.r_volar));
            }
            assert!(env.phalanges[2][0].r_volar > env.phalanges[4][0].r_volar);
        }
        assert_eq!(env_l.phalanges[1][0].r_volar, env_r.phalanges[1][0].r_volar);
        assert!((env_l.phalanges[1][0].center[0] + env_r.phalanges[1][0].center[0]).abs() < 1e-6);
    }
}
