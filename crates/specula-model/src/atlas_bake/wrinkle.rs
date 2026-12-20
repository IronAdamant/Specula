//! Dynamic 4-zone procedural FACS wrinkle atlas (`atlas_bake/wrinkle.rs`).
//!
//! Evaluates 4 landmark-anchored anatomical crease height & cavity-AO zones directly in UV/model
//! space alongside [`super::facies_detail::FaceMicro`]:
//! - Zone 0 (`w_forehead`, AU1+AU2): 3 horizontal frontalis forehead furrows.
//! - Zone 1 (`w_glabella`, AU4+AU9): twin 8 mm vertical glabellar corrugator creases + horizontal
//!   procerus nasal-root crease + oblique nasalis bunny lines.
//! - Zone 2 (`w_crowsfeet`, AU6+AU7): radiating `-25°, 0°, +25°` (14 mm) outer-canthus crow's-feet
//!   + infraorbital lower-lid crease.
//! - Zone 3 (`w_nasolabial`, AU10+AU12+AU17+AU20): alar-to-commissure nasolabial furrow + chin
//!   peau-d'orange dimpling.
//!
//! At rest (`weights == [0.0; 4]`) zero creases are drawn (preserving smooth youthful 20yo skin);
//! as AUs fire, live normal-map perturbations and subtle cavity AO darkening appear dynamically.
//! Strictly deterministic `f32` (`dmath`), zero external assets, `#![forbid(unsafe_code)]`.

use super::AtlasLandmark;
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
    /// Evaluates the 4 wrinkle zone height offsets `[-1.0..=1.0]` at mirrored 3D point `q`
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

        // Zone 0: Forehead horizontal furrows (AU1+AU2).
        if let (Some(glab), Some(eo)) = (pt("head.face.glabella"), pt("head.eye_l.outer")) {
            let y0 = glab[1] + 0.014 * s;
            let y1 = glab[1] + 0.056 * s;
            if q[1] >= y0 && q[1] <= y1 && q[0] <= eo[0] + 0.020 * s && q[2] > eo[2] - 0.035 * s {
                let env = ss(y0, y0 + 0.008 * s, q[1])
                    * (1.0 - ss(y1 - 0.010 * s, y1, q[1]))
                    * (1.0 - ss(eo[0] * 0.72, eo[0] + 0.018 * s, q[0]))
                    * front;
                let phase = ((q[1] - y0) / (0.0115 * s)) * 2.0 * core::f32::consts::PI;
                let (sw, _) = dmath::sin_cos(phase);
                // Sharp valleys (creases) with soft broad ridges between them.
                let crease = -(sw.max(0.0) * sw.max(0.0)) + 0.32 * (-sw).max(0.0);
                out[0] = (crease * env).clamp(-1.0, 1.0);
            }
        }

        // Zone 1: Twin 8 mm vertical glabellar creases + procerus horizontal root + bunny lines (AU4+AU9).
        if let (Some(sel), Some(glab), Some(tip)) =
            (pt("head.face.sellion"), pt("head.face.glabella"), pt("head.nose.tip"))
        {
            if q[1] >= tip[1] && q[1] <= glab[1] + 0.030 * s && q[0] <= 0.026 * s && q[2] > sel[2] - 0.020 * s {
                let gy = gauss(q[1], glab[1] + 0.004 * s, 0.0095 * s) * front;
                let corr_v = gauss(q[0], 0.0040 * s, 0.0015 * s) * gy;
                let corr_r = (gauss(q[0], 0.0, 0.0020 * s) + gauss(q[0], 0.0082 * s, 0.0028 * s)) * 0.45 * gy;
                let proc_v = gauss(q[1], sel[1] + 0.003 * s, 0.0017 * s) * gauss(q[0], 0.0, 0.010 * s) * front;
                let bunny_y = 0.5 * (tip[1] + sel[1]);
                let bunny_env = gauss(q[0], 0.0095 * s, 0.0055 * s) * gauss(q[1], bunny_y, 0.0085 * s) * front;
                let (sb, _) = dmath::sin_cos(((q[1] - tip[1] - 0.35 * q[0]) / (0.0052 * s)) * 2.0 * core::f32::consts::PI);
                let bunny = -0.55 * sb.max(0.0) * bunny_env;
                out[1] = (-corr_v + corr_r - 0.85 * proc_v + bunny).clamp(-1.0, 1.0);
            }
        }

        // Zone 2: Outer-canthus crow's-feet (-25°, 0°, +25°, 14 mm) + infraorbital lower-lid fold (AU6+AU7).
        if let (Some(ei), Some(eo), Some(el)) =
            (pt("head.eye_l.inner"), pt("head.eye_l.outer"), pt("head.eye_l.lower"))
        {
            let mut z2 = 0.0f32;
            if q[0] >= eo[0] + 0.001 * s && q[0] <= eo[0] + 0.016 * s && (q[1] - eo[1]).abs() <= 0.011 * s && q[2] > eo[2] - 0.016 * s {
                let rx = q[0] - eo[0];
                let ry = q[1] - eo[1];
                let r_env = ss(0.001 * s, 0.004 * s, rx) * (1.0 - ss(0.010 * s, 0.016 * s, rx)) * front;
                let mut rays = 0.0f32;
                for slope in [-0.466_f32, 0.0, 0.466] {
                    rays = rays.max(gauss(ry, rx * slope, 0.0011 * s));
                }
                z2 -= 0.90 * rays * r_env;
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

        // Zone 3: Nasolabial furrow (alar wing -> mouth corner) + AU17 chin dimpling.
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
        let _ = math3::length([0.0; 3]);
        out
    }

    /// Encodes 4 signed `[-1, 1]` zone heights into RGBA8 bytes (`128` = neutral).
    #[inline]
    pub(super) fn encode(z: [f32; 4]) -> [u8; 4] {
        [
            (128.0 + z[0].clamp(-1.0, 1.0) * 127.0) as u8,
            (128.0 + z[1].clamp(-1.0, 1.0) * 127.0) as u8,
            (128.0 + z[2].clamp(-1.0, 1.0) * 127.0) as u8,
            (128.0 + z[3].clamp(-1.0, 1.0) * 127.0) as u8,
        ]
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
                    let v = (f32::from(self.zones[b + c]) - 128.0) / 127.0;
                    sum += v * w;
                }
            }
            *h_slot = sum.clamp(-1.4, 1.4);
        }
        let mut out_nrm = base_normal.to_vec();
        let mut out_orm = base_orm.to_vec();
        let slope_scale = 2.6f32;
        for y in 0..n {
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(n - 1);
            for x in 0..n {
                let idx = y * n + x;
                let hc = h[idx];
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(n - 1);
                let dhx = (h[y * n + xp] - h[y * n + xm]) * 0.5 * slope_scale;
                let dhy = (h[yp * n + x] - h[ym * n + x]) * 0.5 * slope_scale;
                if dhx.abs() < 1e-4 && dhy.abs() < 1e-4 && hc >= -0.02 {
                    continue;
                }
                let b = idx * 4;
                if b + 3 < out_nrm.len() {
                    let nx0 = (f32::from(out_nrm[b]) / 255.0) * 2.0 - 1.0;
                    let ny0 = (f32::from(out_nrm[b + 1]) / 255.0) * 2.0 - 1.0;
                    let nz0 = (f32::from(out_nrm[b + 2]) / 255.0) * 2.0 - 1.0;
                    let nn = math3::normalize([nx0 - dhx, ny0 - dhy, nz0.max(0.2)]);
                    out_nrm[b] = ((nn[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    out_nrm[b + 1] = ((nn[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    out_nrm[b + 2] = ((nn[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                }
                if hc < -0.02 && b < out_orm.len() {
                    let ao_mul = (1.0 + hc * 0.28).clamp(0.62, 1.0);
                    out_orm[b] = (f32::from(out_orm[b]) * ao_mul).clamp(0.0, 255.0) as u8;
                }
            }
        }
        (out_nrm, out_orm)
    }
}
