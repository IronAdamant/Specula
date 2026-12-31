//! Dynamic 4-zone (legacy) and Split Left/Right 6-zone procedural FACS wrinkle atlases
//! (`atlas_bake/wrinkle.rs`, `aaa_sight_retopo_blendshape_plan.md` §7D).
//!
//! Evaluates landmark-anchored anatomical crease height & cavity-AO zones directly in UV/model
//! space alongside [`super::facies_detail::FaceMicro`]:
//! - Zone 0 (`forehead_l/r`, AU1+AU2): 3 horizontal frontalis forehead furrows (split L/R).
//! - Zone 1 (`glabella`, AU4+AU9): twin 8 mm vertical glabellar corrugator creases + horizontal
//!   procerus nasal-root crease + oblique nasalis bunny lines.
//! - Zone 2 (`crowsfeet_l/r`, AU6+AU7): radiating `-25°, 0°, +25°` (14 mm) outer-canthus crow's-feet
//!   + infraorbital lower-lid crease (split L/R).
//! - Zone 3 (`nasolabial_l/r`, AU10+AU12+AU17+AU20): alar-to-commissure nasolabial furrow (split L/R).
//! - Zone 4 (`lip_pucker_radial`, AU18+AU22): vertical radial perioral purse-string lip creases.
//! - Zone 5 (`neck_platysma_l/r`, AU20+AU27+AU16): oblique sternocleidomastoid (SCM) cords and
//!   vertical platysma neck tension bands during shouting rage (split L/R).
//!
//! At rest (`weights == 0`) zero creases are drawn (preserving smooth youthful skin); unilateral
//! winks/sneers crease strictly the active half. Strictly deterministic `f32` (`dmath`), zero
//! external assets, `#![forbid(unsafe_code)]`.

use super::{AtlasConfig, AtlasError, AtlasLandmark, AtlasMesh, Texel, GUTTER};
use crate::dmath;
use crate::math3::{self, V3};

#[inline]
fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn gauss(x: f32, c: f32, s: f32) -> f32 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -16.0 { 0.0 } else { dmath::exp(q) }
}

#[inline]
fn encode_signed(v: f32) -> u8 {
    (128.0 + v.clamp(-1.0, 1.0) * 127.0) as u8
}

#[inline]
fn decode_signed(b: u8) -> f32 {
    (f32::from(b) - 128.0) / 127.0
}

/// Exact Barré-Brisebois & Hill Reoriented Normal Mapping (RNM) blending a unit tangent-space
/// base normal `n_base` (`n_base.z >= 1e-4`) with a tangent-space detail normal `n_detail`.
///
/// Rotates `n_detail` from `+Z` into the frame aligned with `n_base` via minimal quaternion
/// reorientation, preserving crease slope amplitude and base surface tilt without UDN flattening.
#[inline]
fn rnm_blend(n_base: V3, n_detail: V3) -> V3 {
    let t = [n_base[0], n_base[1], n_base[2] + 1.0];
    let u = [-n_detail[0], -n_detail[1], n_detail[2]];
    let d = math3::dot(t, u);
    math3::normalize([
        t[0] * d - u[0] * t[2],
        t[1] * d - u[1] * t[2],
        t[2] * d - u[2] * t[2],
    ])
}

/// Applies a pre-weighted scalar crease height field `h` (`n × n`) onto copies of `base_normal`
/// and `base_orm`, perturbing tangent-space normals via exact RNM and deepening crease cavity AO.
fn composite_height_field(
    n: usize,
    h: &[f32],
    base_normal: &[u8],
    base_orm: &[u8],
) -> (Vec<u8>, Vec<u8>) {
    let mut out_nrm = base_normal.to_vec();
    let mut out_orm = base_orm.to_vec();
    let slope_scale = 2.80f32;
    for y in 0..n {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(n - 1);
        for x in 0..n {
            let idx = y * n + x;
            let hc = h[idx];
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(n - 1);
            let dhx = (h[y * n + xp] - h[y * n + xm]) * 0.5 * slope_scale;
            // Top-row-first image coordinates (`y = 0` at top = `+V` in `layers::height_normal`,
            // matching `mesh_frag.spesh`'s `b = -∂p/∂v`): upward height derivative is `h[y-1] - h[y+1]`.
            let dhy = (h[ym * n + x] - h[yp * n + x]) * 0.5 * slope_scale;
            if dhx.abs() < 1e-4 && dhy.abs() < 1e-4 && hc.abs() < 0.02 {
                continue;
            }
            let b = idx * 4;
            if b + 3 < out_nrm.len() {
                let nx0 = (f32::from(out_nrm[b]) / 255.0) * 2.0 - 1.0;
                let ny0 = (f32::from(out_nrm[b + 1]) / 255.0) * 2.0 - 1.0;
                let nz0 = ((f32::from(out_nrm[b + 2]) / 255.0) * 2.0 - 1.0).max(1e-4);
                let n_base = math3::normalize([nx0, ny0, nz0]);
                let n_detail = math3::normalize([-dhx, -dhy, 1.0]);
                let nn = rnm_blend(n_base, n_detail);
                out_nrm[b] = ((nn[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                out_nrm[b + 1] = ((nn[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                out_nrm[b + 2] = ((nn[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            }
            if hc < -0.02 && b < out_orm.len() {
                let ao_mul = (1.0 + hc * 0.34).clamp(0.58, 1.0);
                out_orm[b] = (f32::from(out_orm[b]) * ao_mul).clamp(0.0, 255.0) as u8;
            }
            // Ridge specular contrast: tighten roughness slightly along raised compressed crease
            // ridges (`hc > 0.04`) and soften slightly inside deep troughs (`hc < -0.04`).
            if hc.abs() > 0.04 && b + 1 < out_orm.len() {
                let r_mul = if hc > 0.0 {
                    (1.0 - hc * 0.12).clamp(0.84, 1.0)
                } else {
                    (1.0 - hc * 0.06).clamp(1.0, 1.08)
                };
                out_orm[b + 1] = (f32::from(out_orm[b + 1]) * r_mul).clamp(0.0, 255.0) as u8;
            }
        }
    }
    (out_nrm, out_orm)
}

/// Pre-baked 4-zone dynamic wrinkle height atlas (1 byte per zone per texel, `size × size`,
/// encoded as signed `128 + round(dh_norm * 127)` where `< 128` = recessed crease valley,
/// `> 128` = adjacent skin ridge).
#[derive(Clone, Debug, PartialEq)]
pub struct WrinkleAtlas {
    pub size: u32,
    /// Interleaved 4-channel RGBA8 height deltas `[forehead, glabella, crowsfeet, nasolabial]`.
    pub zones: Vec<u8>,
}

impl WrinkleAtlas {
    /// Evaluates the 4 primary wrinkle zone height offsets `[-1.0..=1.0]` at mirrored 3D point `q`
    /// (`q[0] >= 0`) with outward normal `n` and scale `s = h / 0.12`.
    pub(super) fn eval_point(landmarks: &[AtlasLandmark], h: f32, q: V3, n: V3) -> [f32; 4] {
        let s = (h / 0.12).clamp(0.4, 2.5);
        let front = ss(-0.10, 0.35, n[2]);
        if front < 0.01 {
            return [0.0; 4];
        }
        let pt = |name: &str| -> Option<V3> {
            landmarks.iter().find(|m| m.name == name).map(|m| [m.pos[0].abs(), m.pos[1], m.pos[2]])
        };
        let mut out = [0.0f32; 4];

        // Zone 0: Anatomical gull-wing frontalis arches (AU1+AU2 + roaring AU4*AU26 strain),
        // reading cleanly across `y ∈ [glab + 20 mm, trichion - 6 mm]` above the clamped "11"
        // glabella folds, dipping slightly at midline and arching over each brow peak (`y_warp(x)`).
        if let (Some(glab), Some(eo)) = (pt("head.face.glabella"), pt("head.eye_l.outer")) {
            let y_trich = pt("head.hair.trichion").map_or(glab[1] + 0.056 * s, |t| t[1]);
            let y0 = glab[1] + 0.017 * s;
            let y1 = (y_trich - 0.003 * s).clamp(glab[1] + 0.044 * s, glab[1] + 0.060 * s);
            if q[1] >= y0 && q[1] <= y1 && q[0] <= eo[0] + 0.022 * s && q[2] > eo[2] - 0.038 * s {
                let env = ss(y0, y0 + 0.005 * s, q[1])
                    * (1.0 - ss(y1 - 0.008 * s, y1, q[1]))
                    * (1.0 - ss(eo[0] * 0.68, eo[0] + 0.020 * s, q[0]))
                    * front;
                let gx0 = q[0] / (0.016 * s);
                let gx1 = (q[0] - 0.030 * s) / (0.018 * s);
                let y_warp = q[1]
                    - 0.0030 * s * dmath::exp(-(gx0 * gx0))
                    + 0.0024 * s * dmath::exp(-(gx1 * gx1));
                let phase = ((y_warp - y0) / (0.0112 * s)) * 2.0 * core::f32::consts::PI;
                let (sw, _) = dmath::sin_cos(phase);
                // Smooth C∞ asymmetric frontalis fold (no infinite-derivative `sqrt` kink!):
                // soft sculpted valleys and gently rounded skin cushions without ink-crack lines.
                let c2 = 1.0 - 2.0 * sw * sw;
                let crease = -0.56 * sw + 0.10 * c2;
                out[0] = (crease * 0.52 * env).clamp(-1.0, 1.0);
            }
        }

        // Zone 1: Compact twin "11" glabellar valleys (`±6.0 mm`) clamped strictly to lower glabella
        // (`y ∈ [sel.y, glab.y + 18 mm]`, smoothstep fading to `0.0` by `glab.y + 22 mm`), flanking
        // corrugator ridges (`±10.5 mm`), procerus horizontal fold (`±13 mm`), secondary `au9`
        // nasal-bridge fold, and lateral C1 nasalis bunny lines.
        if let (Some(sel), Some(glab), Some(tip)) =
            (pt("head.face.sellion"), pt("head.face.glabella"), pt("head.nose.tip"))
        {
            if q[1] >= tip[1] && q[1] <= glab[1] + 0.024 * s && q[0] <= 0.032 * s && q[2] > sel[2] - 0.022 * s {
                let t_splay = ((q[1] - glab[1]) / (0.018 * s)).clamp(0.0, 1.0);
                let x_11 = (0.0060 + 0.0014 * t_splay) * s;
                let glab_11_env = ss(sel[1] - 0.002 * s, sel[1] + 0.003 * s, q[1])
                    * (1.0 - ss(glab[1] + 0.015 * s, glab[1] + 0.022 * s, q[1]));
                let gy = gauss(q[1], glab[1] + 0.005 * s, 0.0078 * s) * glab_11_env * front;
                let corr_v = gauss(q[0], x_11, 0.0026 * s) * gy;
                let corr_r = (0.78 * gauss(q[0], x_11 + 0.0045 * s, 0.0042 * s)
                    + 0.42 * gauss(q[0], 0.0, 0.0032 * s))
                    * gy;
                let proc_v = gauss(q[1], sel[1] + 0.0025 * s, 0.0024 * s) * gauss(q[0], 0.0, 0.0130 * s) * front;
                let bridge_v = gauss(q[1], sel[1] - 0.0055 * s, 0.0024 * s) * gauss(q[0], 0.0, 0.0105 * s) * front;
                let bunny_y = 0.52 * tip[1] + 0.48 * sel[1];
                let bunny_env = gauss(q[0], 0.0115 * s, 0.0052 * s)
                    * ss(0.0045 * s, 0.0090 * s, q[0])
                    * gauss(q[1], bunny_y, 0.0075 * s)
                    * front;
                let (sb, _) = dmath::sin_cos(((q[1] - tip[1] - 0.42 * q[0]) / (0.0074 * s)) * 2.0 * core::f32::consts::PI);
                let sb_pos = sb.max(0.0);
                let bunny = -0.26 * (sb_pos * sb_pos) * bunny_env;
                out[1] = (-1.15 * corr_v + corr_r - 1.05 * proc_v - 0.55 * bridge_v + bunny).clamp(-1.0, 1.0);
            }
        }

        // Zone 2: Soft natural outer-canthus crow's-feet fan (-32°, -8°, +16°, 14 mm) + infraorbital lower-lid fold (AU6+AU7).
        if let (Some(ei), Some(eo), Some(el)) =
            (pt("head.eye_l.inner"), pt("head.eye_l.outer"), pt("head.eye_l.lower"))
        {
            let mut z2 = 0.0f32;
            if q[0] >= eo[0] + 0.001 * s && q[0] <= eo[0] + 0.016 * s && (q[1] - eo[1]).abs() <= 0.011 * s && q[2] > eo[2] - 0.016 * s {
                let rx = q[0] - eo[0];
                let ry = q[1] - eo[1];
                let r_env = ss(0.001 * s, 0.004 * s, rx) * (1.0 - ss(0.010 * s, 0.016 * s, rx)) * front;
                let mut rays = 0.0f32;
                // Fan naturally outward at -32°, -8°, +16° (no flat 0.0° horizontal slash!)
                // with wider `0.0024 * s` sigma and gentle `-0.35` depth.
                for slope in [-0.6249_f32, -0.1405, 0.2867] {
                    rays = rays.max(gauss(ry, rx * slope, 0.0024 * s));
                }
                z2 -= 0.35 * rays * r_env;
            }
            if q[0] >= ei[0] - 0.002 * s && q[0] <= eo[0] + 0.006 * s && q[1] >= el[1] - 0.012 * s && q[1] <= el[1] + 0.001 * s {
                let fold = gauss(q[1], el[1] - 0.0048 * s, 0.0016 * s)
                    * ss(ei[0] - 0.001 * s, ei[0] + 0.005 * s, q[0])
                    * (1.0 - ss(eo[0] - 0.002 * s, eo[0] + 0.006 * s, q[0]))
                    * front;
                z2 -= 0.72 * fold;
            }
            out[2] = z2.clamp(-1.0, 1.0);
        }

        // Zone 3: Nasolabial furrow (alar wing -> mouth corner).
        if let (Some(ala), Some(sub), Some(stom), Some(mc)) = (
            pt("head.nose.ala_l"),
            pt("head.face.subnasale"),
            pt("head.mouth.stomion"),
            pt("head.mouth.corner_l"),
        ) {
            if q[1] >= stom[1] - 0.012 * s && q[1] <= sub[1] + 0.014 * s && q[0] <= mc[0] + 0.026 * s && q[2] > mc[2] - 0.016 * s {
                let t = ((sub[1] + 0.004 * s - q[1]) / (sub[1] + 0.004 * s - (stom[1] - 0.006 * s)).max(0.015 * s)).clamp(0.0, 1.0);
                let nl_x = (ala[0] * 1.08) * (1.0 - t) + (mc[0] + 0.010 * s) * t;
                let env = ss(stom[1] - 0.010 * s, stom[1] + 0.002 * s, q[1])
                    * (1.0 - ss(sub[1] + 0.002 * s, sub[1] + 0.012 * s, q[1]))
                    * front;
                let groove = gauss(q[0], nl_x, 0.0024 * s) * env;
                let ridge = gauss(q[0], nl_x + 0.0052 * s, 0.0036 * s) * env;
                out[3] = (-groove + 0.45 * ridge).clamp(-1.0, 1.0);
            }
        }
        out
    }

    /// Encodes 4 signed `[-1, 1]` zone heights into RGBA8 bytes (`128` = neutral).
    #[inline]
    pub(super) fn encode(z: [f32; 4]) -> [u8; 4] {
        [encode_signed(z[0]), encode_signed(z[1]), encode_signed(z[2]), encode_signed(z[3])]
    }

    /// Composites dynamic wrinkle normal perturbations & cavity AO darkening onto copies of
    /// `base_normal` and `base_orm` driven by live `weights = [forehead, glabella, crowsfeet, nasolabial]`.
    pub fn composite_normal_orm(
        &self,
        base_normal: &[u8],
        base_orm: &[u8],
        weights: [f32; 4],
    ) -> (Vec<u8>, Vec<u8>) {
        let w_max = weights.iter().copied().fold(0.0f32, f32::max);
        if w_max < 0.01 || self.size < 4 || self.zones.len() != (self.size * self.size * 4) as usize {
            return (base_normal.to_vec(), base_orm.to_vec());
        }
        let n = self.size as usize;
        let mut h = vec![0.0f32; n * n];
        for (i, h_slot) in h.iter_mut().enumerate() {
            let b = i * 4;
            let mut sum = 0.0f32;
            for (c, &w) in weights.iter().enumerate() {
                if w > 0.005 {
                    sum += decode_signed(self.zones[b + c]) * w;
                }
            }
            *h_slot = sum.clamp(-1.4, 1.4);
        }
        composite_height_field(n, &h, base_normal, base_orm)
    }

    /// Composites split Left/Right dynamic wrinkle perturbations onto copies of `base_nrm` and
    /// `base_orm` using Specula's mirrored head UV convention (`u > 0.5` = Left `+X`, `u < 0.5` =
    /// Right `-X`) for `weights_lr = [forehead_l, forehead_r, glabella, crowsfeet_l, crowsfeet_r,
    /// nasolabial_l, nasolabial_r, extra]`.
    ///
    /// For full 6-zone support including `lip_pucker_radial` and `neck_platysma_l/r` on arbitrary
    /// UV layouts, use [`WrinkleAtlasLr::composite_normal_orm_lr`].
    pub fn composite_normal_orm_lr(
        &self,
        base_nrm: &[u8],
        base_orm: &[u8],
        weights_lr: [f32; 8],
    ) -> (Vec<u8>, Vec<u8>) {
        let w_max = weights_lr[..7].iter().copied().fold(0.0f32, f32::max);
        if w_max < 0.01 || self.size < 4 || self.zones.len() != (self.size * self.size * 4) as usize {
            return (base_nrm.to_vec(), base_orm.to_vec());
        }
        let n = self.size as usize;
        let inv_n = 1.0 / n as f32;
        let mut h = vec![0.0f32; n * n];
        for y in 0..n {
            for x in 0..n {
                let u = (x as f32 + 0.5) * inv_n;
                // Smooth 1.6% UV feather across the u = 0.50 midline avoids any vertical crease cliff.
                let ml = ss(0.492, 0.508, u);
                let mr = 1.0 - ml;
                let w0 = ml * weights_lr[0] + mr * weights_lr[1];
                let w1 = weights_lr[2];
                let w2 = ml * weights_lr[3] + mr * weights_lr[4];
                let w3 = ml * weights_lr[5] + mr * weights_lr[6];
                let idx = y * n + x;
                let b = idx * 4;
                let mut sum = 0.0f32;
                if w0 > 0.005 { sum += decode_signed(self.zones[b]) * w0; }
                if w1 > 0.005 { sum += decode_signed(self.zones[b + 1]) * w1; }
                if w2 > 0.005 { sum += decode_signed(self.zones[b + 2]) * w2; }
                if w3 > 0.005 { sum += decode_signed(self.zones[b + 3]) * w3; }
                h[idx] = sum.clamp(-1.4, 1.4);
            }
        }
        composite_height_field(n, &h, base_nrm, base_orm)
    }
}

/// Pre-baked 6-zone Split Left/Right dynamic wrinkle atlas (`aaa_sight_retopo_blendshape_plan.md` §7D).
///
/// Packs two GPU-ready RGBA8 planes at `size × size`:
/// - `zones_primary`: `[forehead, glabella, crowsfeet, nasolabial]` (signed `128 ± 127`, identical
///   to [`WrinkleAtlas::zones`]).
/// - `zones_extra`: `[lip_pucker_radial, neck_platysma, side_left_mask, 255]` where
///   `side_left_mask` (`0` = Right `-X`, `128` = midline, `255` = Left `+X`) is baked directly
///   from the rasterized 3D model-space `p.x` so unilateral winks, sneers, and unilateral neck
///   tension crease strictly the active side regardless of UV island orientation.
#[derive(Clone, Debug, PartialEq)]
pub struct WrinkleAtlasLr {
    pub size: u32,
    /// Interleaved RGBA8 `[forehead, glabella, crowsfeet, nasolabial]` (`128` = neutral).
    pub zones_primary: Vec<u8>,
    /// Interleaved RGBA8 `[lip_pucker_radial, neck_platysma, side_left_mask, 255]`.
    pub zones_extra: Vec<u8>,
}

impl WrinkleAtlasLr {
    /// Evaluates all 6 anatomical wrinkle zone heights `[-1.0..=1.0]` plus the smooth Left-side
    /// mask `left_mask ∈ [0.0..=1.0]` (`1.0` on Left `+X > 4 mm`, `0.5` on midline, `0.0` on Right
    /// `-X < -4 mm`) at signed 3D model-space point `p_signed` with outward normal `n_signed`.
    ///
    /// Returns `([forehead, glabella, crowsfeet, nasolabial, lip_pucker_radial, neck_platysma], left_mask)`.
    pub fn eval_point_lr(
        landmarks: &[AtlasLandmark],
        h: f32,
        p_signed: V3,
        n_signed: V3,
    ) -> ([f32; 6], f32) {
        let s = (h / 0.12).clamp(0.4, 2.5);
        let q = [p_signed[0].abs(), p_signed[1], p_signed[2]];
        let n = [if p_signed[0] < 0.0 { -n_signed[0] } else { n_signed[0] }, n_signed[1], n_signed[2]];
        let left_mask = ss(-0.004 * s, 0.004 * s, p_signed[0]);

        let z4 = WrinkleAtlas::eval_point(landmarks, h, q, n);
        let mut out = [z4[0], z4[1], z4[2], z4[3], 0.0, 0.0];

        let pt = |name: &str| -> Option<V3> {
            landmarks.iter().find(|m| m.name == name).map(|m| [m.pos[0].abs(), m.pos[1], m.pos[2]])
        };

        // Zone 4: Radial perioral lip-pucker creases (AU18 / AU22 vertical purse-string lines),
        // strictly gated above the chin (`q[1] > chin_y`) so it stays 100% disjoint from neck platysma.
        let front = ss(-0.10, 0.35, n[2]);
        if front > 0.01 {
            if let (Some(sub), Some(stom), Some(ul), Some(ll), Some(mc)) = (
                pt("head.face.subnasale"),
                pt("head.mouth.stomion"),
                pt("head.mouth.upper_mid"),
                pt("head.mouth.lower_mid"),
                pt("head.mouth.corner_l"),
            ) {
                let chin_y = pt("head.chin.pogonion").map_or(ll[1] - 0.012 * s, |p| p[1] + 0.002 * s);
                let y_lo = (ll[1] - 0.009 * s).max(chin_y);
                let y_hi = sub[1] + 0.002 * s;
                let half_w = mc[0].max(0.020 * s);
                if q[1] > y_lo && q[1] <= y_hi && q[0] <= half_w + 0.008 * s && q[2] > mc[2] - 0.014 * s {
                    let chin_gate = ss(chin_y, ll[1] - 0.003 * s, q[1]);
                    let dy = q[1] - stom[1];
                    // Elliptical radial distance from mouth center: creases peak on the vermilion
                    // roll & white-roll border and fade cleanly into chin/philtrum and corners.
                    let rx = (half_w * 0.92).max(0.016 * s);
                    let ry = if dy >= 0.0 {
                        (ul[1] - stom[1]).abs().max(0.007 * s)
                    } else {
                        (stom[1] - ll[1]).abs().max(0.008 * s)
                    };
                    let ex = q[0] / rx;
                    let ey = dy / ry;
                    let r_ell = (ex * ex + ey * ey).sqrt();
                    let ring_env = ss(0.32, 0.68, r_ell)
                        * (1.0 - ss(1.12, 1.52, r_ell))
                        * (1.0 - ss(half_w * 0.68, half_w + 0.004 * s, q[0]))
                        * chin_gate
                        * front;
                    if ring_env > 1e-3 {
                        // Soft C∞ sinusoidal lip gathers (~62% gentler amplitude and lower frequency
                        // than harsh accordion spokes, keeping pursed lips smooth and organic).
                        let theta = dmath::atan2(q[0], dy.abs() + 0.014 * s);
                        let (sv, _) = dmath::sin_cos(theta * 14.0);
                        let crease = -0.38 * sv;
                        out[4] = (crease * ring_env).clamp(-1.0, 1.0);
                    }
                }
            }
        }

        // Zone 5: Sternocleidomastoid (SCM) diagonal cord + vertical platysma neck tension bands
        // (matching intense shouting rage anatomy on anterolateral neck), strictly below `jaw_y`.
        let neck_vis = ss(-0.35, 0.22, n[2]);
        if neck_vis > 0.01 {
            if let (Some(gon), Some(pog)) = (pt("head.jaw.gonion_l"), pt("head.chin.pogonion")) {
                let menton = pt("head.face.menton").unwrap_or([0.0, pog[1] - 0.014 * s, pog[2] - 0.008 * s]);
                let t_jaw = (q[0] / gon[0].max(0.03 * s)).clamp(0.0, 1.0);
                let jaw_y = menton[1] * (1.0 - t_jaw) + gon[1] * t_jaw;
                let y_top = jaw_y - 0.018 * s;
                let y_bot = menton[1] - 0.115 * s;
                if q[1] >= y_bot && q[1] < y_top && q[0] <= gon[0] * 1.18 && q[2] > gon[2] - 0.045 * s {
                    let y_env = ss(y_bot, y_bot + 0.018 * s, q[1])
                        * (1.0 - ss(jaw_y - 0.036 * s, jaw_y - 0.018 * s, q[1]));
                    if y_env > 1e-3 {
                        let t_y = ((gon[1] - q[1]) / (gon[1] - y_bot).max(0.05 * s)).clamp(0.0, 1.0);
                        // 1) Broad soft sternocleidomastoid cord from mastoid/gonion to sternal notch
                        //    (~35% softened amplitude, fading cleanly to 0 by `jaw_y - 18 mm`).
                        let x_scm = (gon[0] * 0.90) * (1.0 - t_y) + (0.015 * s) * t_y;
                        let scm_ridge = gauss(q[0], x_scm, 0.0085 * s);
                        let scm_med_hollow = gauss(q[0], x_scm - 0.0125 * s, 0.0075 * s);
                        let scm_lat_hollow = gauss(q[0], x_scm + 0.0135 * s, 0.0080 * s);
                        let scm = (0.30 * scm_ridge - 0.24 * scm_med_hollow - 0.18 * scm_lat_hollow) * y_env * neck_vis;

                        // 2) Wide gentle C∞ platysma neck tension bands (`20 mm` period, zero jaw-seam shred).
                        let plat_env = ss(0.010 * s, 0.020 * s, q[0])
                            * (1.0 - ss(gon[0] * 0.78, gon[0] * 1.05, q[0]))
                            * ss(y_bot + 0.008 * s, y_bot + 0.028 * s, q[1])
                            * (1.0 - ss(jaw_y - 0.038 * s, jaw_y - 0.018 * s, q[1]))
                            * ss(-0.05, 0.35, n[2]);
                        let plat = if plat_env > 1e-3 {
                            let fan_x = q[0] / (1.0 + 0.22 * t_y);
                            let (sp, _) = dmath::sin_cos((fan_x / (0.020 * s)) * 2.0 * core::f32::consts::PI);
                            let band = -0.18 * sp;
                            band * plat_env
                        } else {
                            0.0
                        };
                        out[5] = (scm + plat).clamp(-1.0, 1.0);
                    }
                }
            }
        }

        (out, left_mask)
    }

    /// Bakes a complete 6-zone Split Left/Right dynamic wrinkle atlas aligned 1:1 with the human
    /// skin UV atlas. Calling [`Self::to_legacy_4zone`] yields bits identical to
    /// [`super::bake_skin_wrinkle_atlas`].
    pub fn bake(
        mesh: &AtlasMesh,
        landmarks: &[AtlasLandmark],
        cfg: &AtlasConfig,
    ) -> Result<Self, AtlasError> {
        mesh.check()?;
        let s = cfg.size as usize;
        let mut g = super::rasterize(mesh, s, cfg.threads, [0.5, 0.5, 0.5, 1.0]);
        for pass in 1..=GUTTER as u8 {
            let src = g;
            g = super::rows(s, cfg.threads, &|y, row: &mut [Texel]| {
                super::layers::dilate_row(&src, s, y, pass, row)
            });
        }
        let h = landmarks
            .iter()
            .find(|m| m.name == "head.face.vertex")
            .zip(landmarks.iter().find(|m| m.name == "head.face.menton"))
            .map_or(0.12f32, |(v, m)| ((v.pos[1] - m.pos[1]) * 0.52).clamp(0.06, 0.25));

        let encoded: Vec<([u8; 4], [u8; 4])> = super::rows(s, cfg.threads, &|y, row: &mut [([u8; 4], [u8; 4])]| {
            for (x, o) in row.iter_mut().enumerate() {
                let t = &g[y * s + x];
                if t.ring == 0 {
                    *o = ([128, 128, 128, 128], [128, 128, 128, 255]);
                } else {
                    let (z6, left_mask) = Self::eval_point_lr(landmarks, h, t.p, t.n);
                    let prim = WrinkleAtlas::encode([z6[0], z6[1], z6[2], z6[3]]);
                    let lm_u8 = (left_mask.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    let extra = [encode_signed(z6[4]), encode_signed(z6[5]), lm_u8, 255];
                    *o = (prim, extra);
                }
            }
        });

        let mut zones_primary = Vec::with_capacity(s * s * 4);
        let mut zones_extra = Vec::with_capacity(s * s * 4);
        for (p, e) in encoded {
            zones_primary.extend_from_slice(&p);
            zones_extra.extend_from_slice(&e);
        }
        Ok(Self { size: cfg.size, zones_primary, zones_extra })
    }

    /// Extracts the backward-compatible 4-zone [`WrinkleAtlas`].
    pub fn to_legacy_4zone(&self) -> WrinkleAtlas {
        WrinkleAtlas { size: self.size, zones: self.zones_primary.clone() }
    }

    /// Composites split Left/Right dynamic wrinkle normal perturbations & cavity AO darkening onto
    /// copies of `base_nrm` and `base_orm` using the legacy 8-channel layout
    /// `[forehead_l, forehead_r, glabella, crowsfeet_l, crowsfeet_r, nasolabial_l, nasolabial_r, lip_pucker]`.
    ///
    /// Slot 7 drives strictly `lip_pucker` (never `neck_platysma`) to prevent the Zone-7 collision
    /// where shouting neck tension painted radial pucker lines onto stretched lips. Use
    /// [`Self::composite_normal_orm_lr9`] or [`Self::composite_normal_orm_lr10`] to drive both
    /// `lip_pucker` and `neck_platysma` independently.
    pub fn composite_normal_orm_lr(
        &self,
        base_nrm: &[u8],
        base_orm: &[u8],
        weights_lr: [f32; 8],
    ) -> (Vec<u8>, Vec<u8>) {
        self.composite_normal_orm_lr10(
            base_nrm,
            base_orm,
            [
                weights_lr[0],
                weights_lr[1],
                weights_lr[2],
                weights_lr[3],
                weights_lr[4],
                weights_lr[5],
                weights_lr[6],
                weights_lr[7],
                0.0,
                0.0,
            ],
        )
    }

    /// Composites all 9 unmerged split Left/Right wrinkle channels (`WrinkleWeightsLr::to_array9`):
    /// `[forehead_l, forehead_r, glabella, crowsfeet_l, crowsfeet_r, nasolabial_l, nasolabial_r,
    /// lip_pucker_radial, neck_platysma]`.
    pub fn composite_normal_orm_lr9(
        &self,
        base_nrm: &[u8],
        base_orm: &[u8],
        weights_lr9: [f32; 9],
    ) -> (Vec<u8>, Vec<u8>) {
        self.composite_normal_orm_lr10(
            base_nrm,
            base_orm,
            [
                weights_lr9[0],
                weights_lr9[1],
                weights_lr9[2],
                weights_lr9[3],
                weights_lr9[4],
                weights_lr9[5],
                weights_lr9[6],
                weights_lr9[7],
                weights_lr9[8],
                weights_lr9[8],
            ],
        )
    }

    /// Composites all 10 unmerged split Left/Right wrinkle channels onto copies of `base_nrm` and
    /// `base_orm`: `[forehead_l, forehead_r, glabella, crowsfeet_l, crowsfeet_r, nasolabial_l,
    /// nasolabial_r, lip_pucker_radial, neck_platysma_l, neck_platysma_r]`.
    pub fn composite_normal_orm_lr10(
        &self,
        base_nrm: &[u8],
        base_orm: &[u8],
        weights_lr10: [f32; 10],
    ) -> (Vec<u8>, Vec<u8>) {
        let w_max = weights_lr10.iter().copied().fold(0.0f32, f32::max);
        let expect = (self.size * self.size * 4) as usize;
        if w_max < 0.01
            || self.size < 4
            || self.zones_primary.len() != expect
            || self.zones_extra.len() != expect
        {
            return (base_nrm.to_vec(), base_orm.to_vec());
        }
        let n = self.size as usize;
        let mut h = vec![0.0f32; n * n];
        for (i, h_slot) in h.iter_mut().enumerate() {
            let b = i * 4;
            let ml = f32::from(self.zones_extra[b + 2]) / 255.0;
            let mr = 1.0 - ml;
            let w0 = ml * weights_lr10[0] + mr * weights_lr10[1];
            let w1 = weights_lr10[2];
            let w2 = ml * weights_lr10[3] + mr * weights_lr10[4];
            let w3 = ml * weights_lr10[5] + mr * weights_lr10[6];
            let w4 = weights_lr10[7];
            let w5 = ml * weights_lr10[8] + mr * weights_lr10[9];
            let mut sum = 0.0f32;
            if w0 > 0.005 { sum += decode_signed(self.zones_primary[b]) * w0; }
            if w1 > 0.005 { sum += decode_signed(self.zones_primary[b + 1]) * w1; }
            if w2 > 0.005 { sum += decode_signed(self.zones_primary[b + 2]) * w2; }
            if w3 > 0.005 { sum += decode_signed(self.zones_primary[b + 3]) * w3; }
            if w4 > 0.005 { sum += decode_signed(self.zones_extra[b]) * w4; }
            if w5 > 0.005 { sum += decode_signed(self.zones_extra[b + 1]) * w5; }
            *h_slot = sum.clamp(-1.4, 1.4);
        }
        composite_height_field(n, &h, base_nrm, base_orm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_landmarks() -> Vec<AtlasLandmark> {
        let lm = |name: &str, pos: [f32; 3]| AtlasLandmark { name: name.into(), pos, radius_m: 0.0 };
        vec![
            lm("head.face.vertex", [0.0, 1.80, 0.00]),
            lm("head.face.menton", [0.0, 1.56, 0.08]),
            lm("head.face.glabella", [0.0, 1.69, 0.095]),
            lm("head.face.sellion", [0.0, 1.675, 0.092]),
            lm("head.nose.tip", [0.0, 1.64, 0.112]),
            lm("head.nose.ala_l", [0.018, 1.635, 0.095]),
            lm("head.face.subnasale", [0.0, 1.63, 0.096]),
            lm("head.eye_l.inner", [0.016, 1.668, 0.086]),
            lm("head.eye_l.outer", [0.045, 1.670, 0.078]),
            lm("head.eye_l.lower", [0.031, 1.662, 0.085]),
            lm("head.mouth.upper_mid", [0.0, 1.617, 0.097]),
            lm("head.mouth.stomion", [0.0, 1.608, 0.095]),
            lm("head.mouth.lower_mid", [0.0, 1.596, 0.095]),
            lm("head.mouth.corner_l", [0.026, 1.608, 0.086]),
            lm("head.chin.pogonion", [0.0, 1.574, 0.092]),
            lm("head.jaw.gonion_l", [0.056, 1.588, 0.028]),
        ]
    }

    #[test]
    fn eval_point_lr_activates_all_6_zones_and_splits_left_right() {
        let lms = sample_landmarks();
        let h = 0.125f32;
        // 1. Left crow's-feet vs Right crow's-feet: identical height, opposite side_mask.
        let (zl, ml) = WrinkleAtlasLr::eval_point_lr(&lms, h, [0.051, 1.670, 0.076], [0.2, 0.0, 0.98]);
        let (zr, mr) = WrinkleAtlasLr::eval_point_lr(&lms, h, [-0.051, 1.670, 0.076], [-0.2, 0.0, 0.98]);
        assert!(zl[2].abs() > 0.25, "crow's-feet must respond: {}", zl[2]);
        assert!((zl[2] - zr[2]).abs() < 1e-6, "L/R symmetry in zone height");
        assert!(ml > 0.99 && mr < 0.01, "L/R side mask must separate +X ({ml}) vs -X ({mr})");

        // 2. Lip pucker radial crease zone responds on upper vermilion / white roll.
        let mut max_pucker = 0.0f32;
        for ix in 0..24 {
            let x = (ix as f32 - 12.0) * 0.0018;
            let (z, _) = WrinkleAtlasLr::eval_point_lr(&lms, h, [x, 1.617, 0.097], [0.0, 0.0, 1.0]);
            max_pucker = max_pucker.max(z[4].abs());
        }
        assert!(max_pucker > 0.30, "lip_pucker_radial must generate radial creases (got {max_pucker})");

        // 3. Neck platysma / SCM tension bands respond on anterolateral neck.
        let mut max_neck = 0.0f32;
        for ix in 1..20 {
            let x = ix as f32 * 0.003;
            let (z, m) = WrinkleAtlasLr::eval_point_lr(&lms, h, [x, 1.520, 0.055], [0.35, 0.0, 0.93]);
            max_neck = max_neck.max(z[5].abs());
            if x > 0.010 {
                assert!(m > 0.99);
            }
        }
        assert!(max_neck > 0.30, "neck_platysma must generate SCM/platysma bands (got {max_neck})");
    }

    #[test]
    fn composite_normal_orm_lr_creases_only_active_side() {
        let size = 32u32;
        let n = size as usize;
        let mut prim = vec![128u8; n * n * 4];
        let mut extra = vec![128u8; n * n * 4];
        // Paint identical strong crow's-feet (zone 2) & neck platysma (zone 5) stripes on both sides:
        // left side at x in 18..28 (side_left_mask = 255), right side at x in 4..14 (side_left_mask = 0).
        for y in 0..n {
            for x in 0..n {
                let b = (y * n + x) * 4;
                let is_left = x >= n / 2;
                extra[b + 2] = if is_left { 255 } else { 0 };
                extra[b + 3] = 255;
                let lx = if is_left { x - n / 2 } else { n / 2 - 1 - x };
                if (4..=10).contains(&lx) && (8..=22).contains(&y) {
                    let v = if lx == 7 { 30u8 } else { 90u8 };
                    prim[b + 2] = v; // crowsfeet
                    extra[b + 1] = v; // neck_platysma
                }
            }
        }
        let atlas = WrinkleAtlasLr { size, zones_primary: prim, zones_extra: extra };
        let base_nrm: Vec<u8> = [128u8, 128, 255, 255].repeat(n * n);
        let base_orm: Vec<u8> = [240u8, 140, 0, 255].repeat(n * n);

        // Activate ONLY left crow's-feet (`weights_lr[3] = 1.0`).
        let (out_nrm, out_orm) = atlas.composite_normal_orm_lr(
            &base_nrm,
            &base_orm,
            [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        );
        let mut left_diff = 0usize;
        let mut right_diff = 0usize;
        for y in 0..n {
            for x in 0..n {
                let b = (y * n + x) * 4;
                let changed = out_nrm[b..b + 3] != base_nrm[b..b + 3] || out_orm[b] != base_orm[b];
                if x > n / 2 && changed {
                    left_diff += 1;
                } else if x + 1 < n / 2 && changed {
                    right_diff += 1;
                }
            }
        }
        assert!(left_diff > 20, "left side must crease when crowsfeet_l = 1 (changed={left_diff})");
        assert_eq!(right_diff, 0, "right side must remain untouched when only crowsfeet_l = 1");

        // Also test unilateral left neck platysma via lr10 (`weights_lr10[8] = 1.0`).
        let (n_nrm, n_orm) = atlas.composite_normal_orm_lr10(
            &base_nrm,
            &base_orm,
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        );
        let mut l2 = 0usize;
        let mut r2 = 0usize;
        for y in 0..n {
            for x in 0..n {
                let b = (y * n + x) * 4;
                let changed = n_nrm[b..b + 3] != base_nrm[b..b + 3] || n_orm[b] != base_orm[b];
                if x > n / 2 && changed { l2 += 1; }
                if x + 1 < n / 2 && changed { r2 += 1; }
            }
        }
        assert!(l2 > 20 && r2 == 0, "unilateral neck_platysma_l must crease only left side (l={l2}, r={r2})");
    }

    #[test]
    fn rnm_blend_preserves_tilted_base_orientation_and_unit_length() {
        // 1. Flat base + detail = exact detail; tilted base + flat detail = exact base.
        let det = math3::normalize([-0.35, 0.22, 1.0]);
        let r_flat = rnm_blend([0.0, 0.0, 1.0], det);
        assert!(math3::length(math3::sub(r_flat, det)) < 1e-6);

        let base = math3::normalize([0.65, -0.25, 0.72]);
        let r_ident = rnm_blend(base, [0.0, 0.0, 1.0]);
        assert!(math3::length(math3::sub(r_ident, base)) < 1e-6);

        // 2. Under a steeply tilted base normal, symmetric +/- detail perturbations stay unit
        //    length and average strictly back onto `base` (no UDN flattening toward +Z!).
        let d_pos = math3::normalize([-0.45, 0.0, 1.0]);
        let d_neg = math3::normalize([0.45, 0.0, 1.0]);
        let r_pos = rnm_blend(base, d_pos);
        let r_neg = rnm_blend(base, d_neg);
        assert!((math3::length(r_pos) - 1.0).abs() < 1e-5);
        assert!((math3::length(r_neg) - 1.0).abs() < 1e-5);
        let avg = math3::normalize(math3::add(r_pos, r_neg));
        assert!(
            math3::dot(avg, base) > 0.9999,
            "RNM symmetric perturbations must preserve tilted base orientation (dot={})",
            math3::dot(avg, base)
        );
        // Also verify Y-slope sign convention matches `n_detail = normalize([-dhx, -dhy, 1.0])`.
        let slope_y = rnm_blend([0.0, 0.0, 1.0], math3::normalize([0.0, -0.5, 1.0]));
        assert!(slope_y[1] < -0.4 && slope_y[2] > 0.8);
    }

    #[test]
    fn composite_height_field_horizontal_valley_tilts_normals_into_valley() {
        let n = 16usize;
        let y0 = 8usize;
        let mut h = vec![0.0f32; n * n];
        // Horizontal valley along row `y0` (recessed height = -1.0).
        for x in 0..n {
            h[y0 * n + x] = -1.0;
        }
        let base_nrm: Vec<u8> = [128u8, 128, 255, 255].repeat(n * n);
        let base_orm: Vec<u8> = [240u8, 140, 0, 255].repeat(n * n);
        let (out_nrm, _) = composite_height_field(n, &h, &base_nrm, &base_orm);
        let ny_at = |x: usize, y: usize| -> f32 {
            let b = (y * n + x) * 4;
            (f32::from(out_nrm[b + 1]) / 255.0) * 2.0 - 1.0
        };
        // Row `y0 + 1` is BELOW the valley in top-down image coords -> normal tilts UP (`n.y > 0`) INTO valley.
        let ny_below = ny_at(8, y0 + 1);
        // Row `y0 - 1` is ABOVE the valley in top-down image coords -> normal tilts DOWN (`n.y < 0`) INTO valley.
        let ny_above = ny_at(8, y0 - 1);
        assert!(ny_below > 0.35, "row below horizontal valley must tilt upward into valley (n.y={ny_below})");
        assert!(ny_above < -0.35, "row above horizontal valley must tilt downward into valley (n.y={ny_above})");
    }

    #[test]
    fn zone7_split_has_zero_lip_pucker_leak_during_shout_neck_platysma() {
        let size = 32u32;
        let n = size as usize;
        let prim = vec![128u8; n * n * 4];
        let mut extra = vec![128u8; n * n * 4];
        // Upper band (y in 4..12): lip_pucker_radial (`zones_extra[R]`).
        // Lower band (y in 20..28): neck_platysma (`zones_extra[G]`).
        for y in 0..n {
            for x in 0..n {
                let b = (y * n + x) * 4;
                extra[b + 2] = if x >= n / 2 { 255 } else { 0 };
                extra[b + 3] = 255;
                if (4..=12).contains(&y) && (10..=22).contains(&x) {
                    extra[b] = if x % 3 == 0 { 24 } else { 158 };
                }
                if (20..=28).contains(&y) && (6..=26).contains(&x) {
                    extra[b + 1] = if x % 4 == 0 { 28 } else { 156 };
                }
            }
        }
        let atlas = WrinkleAtlasLr { size, zones_primary: prim, zones_extra: extra };
        let base_nrm: Vec<u8> = [128u8, 128, 255, 255].repeat(n * n);
        let base_orm: Vec<u8> = [240u8, 140, 0, 255].repeat(n * n);

        // Shout state: neck_platysma = 1.0, lip_pucker = 0.0 -> ZERO lip pixels may change!
        let (sh_nrm, sh_orm) = atlas.composite_normal_orm_lr9(
            &base_nrm,
            &base_orm,
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        );
        let (mut lip_changed, mut neck_changed) = (0usize, 0usize);
        for y in 0..n {
            for x in 0..n {
                let b = (y * n + x) * 4;
                let diff = sh_nrm[b..b + 3] != base_nrm[b..b + 3] || sh_orm[b..b + 2] != base_orm[b..b + 2];
                if (3..=13).contains(&y) && diff { lip_changed += 1; }
                if (19..=29).contains(&y) && diff { neck_changed += 1; }
            }
        }
        assert_eq!(lip_changed, 0, "shout neck_platysma leaked onto lips ({lip_changed} px)");
        assert!(neck_changed > 40, "shout neck_platysma must crease neck ({neck_changed} px)");

        // Pucker state: lip_pucker = 1.0, neck_platysma = 0.0 -> ZERO neck pixels may change!
        let (pk_nrm, pk_orm) = atlas.composite_normal_orm_lr9(
            &base_nrm,
            &base_orm,
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        );
        let (mut lip_pk, mut neck_pk) = (0usize, 0usize);
        for y in 0..n {
            for x in 0..n {
                let b = (y * n + x) * 4;
                let diff = pk_nrm[b..b + 3] != base_nrm[b..b + 3] || pk_orm[b..b + 2] != base_orm[b..b + 2];
                if (3..=13).contains(&y) && diff { lip_pk += 1; }
                if (19..=29).contains(&y) && diff { neck_pk += 1; }
            }
        }
        assert!(lip_pk > 30, "lip_pucker must crease lips ({lip_pk} px)");
        assert_eq!(neck_pk, 0, "lip_pucker leaked onto neck ({neck_pk} px)");

        // Verify Zone 1 widened glabellar valleys (±6.0 mm) + flanking ridges (±10.5 mm) + gull-wing Zone 0.
        let lms = sample_landmarks();
        let h = 0.125f32;
        let (z_glab_v, _) = WrinkleAtlasLr::eval_point_lr(&lms, h, [0.0063, 1.696, 0.095], [0.0, 0.0, 1.0]);
        let (z_glab_r, _) = WrinkleAtlasLr::eval_point_lr(&lms, h, [0.0110, 1.696, 0.095], [0.0, 0.0, 1.0]);
        assert!(z_glab_v[1] < -0.55, "widened glabellar valley at ±6 mm must recess strongly: {}", z_glab_v[1]);
        assert!(z_glab_r[1] > 0.30, "flanking corrugator ridge at ±10.5 mm must rise: {}", z_glab_r[1]);
    }
}
