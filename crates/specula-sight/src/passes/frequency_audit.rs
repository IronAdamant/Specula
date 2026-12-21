//! 3-Band Spatial Frequency Realism Meter (`frequency_audit`).
//!
//! Decomposes any RGBA8 image + optional ROI mask into three exact zero-drift spatial frequency
//! bands via ROI-normalized separable two-pass box (tent) filtering:
//! - **Low band** (`B_coarse - mean`): broad silhouette & macro tonal shading.
//! - **Mid band** (`B_fine - B_coarse`): sculpted secondary anatomy (folds, ridges, lock clumps).
//! - **High band** (`L - B_fine`): skin pores, fine wrinkles, stubble, and fine hair strands.
//!
//! Evaluates against photographic skin/hair spectral targets to output `plasticity_score_0_100`.
//! Strictly deterministic (`specula_core::dmath`, zero `unsafe`, zero external crates).

use specula_core::{dmath, Json};

/// Reference photographic spectral target band for a surface class (skin or hair).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrequencyTargetBand {
    pub name: &'static str,
    pub min_mid_to_low: f32,
    pub max_mid_to_low: f32,
    pub min_high_to_low: f32,
    pub max_high_to_low: f32,
    pub min_high_energy: f32,
    pub max_plasticity_score: f32,
}

impl FrequencyTargetBand {
    /// Reference photographic skin target band (macro modeling + sculpted creases + subtle pores).
    pub const fn photographic_skin() -> Self {
        Self {
            name: "photographic_skin",
            min_mid_to_low: 0.10,
            max_mid_to_low: 0.65,
            min_high_to_low: 0.04,
            max_high_to_low: 0.35,
            min_high_energy: 0.004,
            max_plasticity_score: 35.0,
        }
    }

    /// Reference photographic hair target band (higher mid-lock + high-strand energy than skin).
    pub const fn photographic_hair() -> Self {
        Self {
            name: "photographic_hair",
            min_mid_to_low: 0.14,
            max_mid_to_low: 0.85,
            min_high_to_low: 0.08,
            max_high_to_low: 0.65,
            min_high_energy: 0.008,
            max_plasticity_score: 35.0,
        }
    }
}

/// 3-band Laplacian/box-pyramid spatial frequency realism audit report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrequencyAuditReport {
    pub target_name: String,
    pub roi_pixel_count: u32,
    pub low_band_energy: f32,
    pub mid_band_energy: f32,
    pub high_band_energy: f32,
    pub mid_to_low_ratio: f32,
    pub high_to_low_ratio: f32,
    pub plasticity_score_0_100: f32,
    pub passed_frequency_gate: bool,
}

impl FrequencyAuditReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("target_name", Json::from(self.target_name.as_str())),
            ("roi_pixel_count", Json::from(self.roi_pixel_count)),
            ("low_band_energy", Json::from(rn(self.low_band_energy, 100000.0))),
            ("mid_band_energy", Json::from(rn(self.mid_band_energy, 100000.0))),
            ("high_band_energy", Json::from(rn(self.high_band_energy, 100000.0))),
            ("mid_to_low_ratio", Json::from(rn(self.mid_to_low_ratio, 10000.0))),
            ("high_to_low_ratio", Json::from(rn(self.high_to_low_ratio, 10000.0))),
            ("plasticity_score_0_100", Json::from(rn(self.plasticity_score_0_100, 100.0))),
            ("passed_frequency_gate", Json::from(self.passed_frequency_gate)),
        ])
    }
}

/// Evaluates 3-band spatial frequency energy and plasticity score over `rgba` (`width × height`)
/// masked by optional `roi_mask` against `target`.
pub fn audit_spatial_frequency(
    rgba: &[u8],
    width: u32,
    height: u32,
    roi_mask: Option<&[bool]>,
    target: FrequencyTargetBand,
) -> FrequencyAuditReport {
    let (w, h) = (width as usize, height as usize);
    let n = w.saturating_mul(h);
    if w < 8 || h < 8 || rgba.len() < n.saturating_mul(4) {
        return FrequencyAuditReport { target_name: target.name.to_owned(), plasticity_score_0_100: 100.0, ..FrequencyAuditReport::default() };
    }

    let mut luma = vec![0.0f64; n];
    let mut mask = vec![0.0f64; n];
    let (mut roi_sum, mut roi_n) = (0.0f64, 0u32);
    for i in 0..n {
        let o = i * 4;
        let in_roi = rgba[o + 3] >= 128 && roi_mask.is_none_or(|m| m.get(i).copied().unwrap_or(false));
        if in_roi {
            let l = (0.2126 * f64::from(rgba[o]) + 0.7152 * f64::from(rgba[o + 1]) + 0.0722 * f64::from(rgba[o + 2])) / 255.0;
            luma[i] = l;
            mask[i] = 1.0;
            roi_sum += l;
            roi_n += 1;
        }
    }
    if roi_n < 16 {
        return FrequencyAuditReport {
            target_name: target.name.to_owned(),
            roi_pixel_count: roi_n,
            plasticity_score_0_100: 100.0,
            ..FrequencyAuditReport::default()
        };
    }

    let min_dim = w.min(h);
    let r_fine = ((min_dim / 128).max(1) * 2).min(4);
    let r_coarse = (r_fine * 4).min(min_dim / 6).max(r_fine + 2);

    // Two-pass ROI-normalized box blur (tent kernel) prevents ROI boundary edge ringing.
    let b_fine = tent_blur_masked(&luma, &mask, w, h, r_fine);
    let b_coarse = tent_blur_masked(&luma, &mask, w, h, r_coarse);
    let roi_mean = roi_sum / f64::from(roi_n);

    let (mut sq_lo, mut sq_mid, mut sq_hi) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..n {
        if mask[i] < 0.5 { continue; }
        let hi = luma[i] - b_fine[i];
        let mid = b_fine[i] - b_coarse[i];
        let lo = b_coarse[i] - roi_mean;
        sq_hi += hi * hi;
        sq_mid += mid * mid;
        sq_lo += lo * lo;
    }

    let inv_n = 1.0 / f64::from(roi_n);
    let low_e = (sq_lo * inv_n).sqrt() as f32;
    let mid_e = (sq_mid * inv_n).sqrt() as f32;
    let high_e = (sq_hi * inv_n).sqrt() as f32;
    let mid_to_low = if low_e > 1e-6 { mid_e / low_e } else { 0.0 };
    let high_to_low = if low_e > 1e-6 { high_e / low_e } else { 0.0 };

    // Plasticity score (0 = natural photographic micro-detail, 100 = uniform/waxy plastic).
    let high_ratio_def = ((target.min_high_to_low - high_to_low) / target.min_high_to_low.max(1e-4)).clamp(0.0, 1.0);
    let high_abs_def = ((target.min_high_energy - high_e) / target.min_high_energy.max(1e-4)).clamp(0.0, 1.0);
    let high_def = high_ratio_def.max(high_abs_def);
    let mid_def = if low_e <= 1e-5 && mid_e < target.min_high_energy {
        1.0
    } else {
        ((target.min_mid_to_low - mid_to_low) / target.min_mid_to_low.max(1e-4)).clamp(0.0, 1.0)
    };
    let plasticity = ((0.65 * high_def + 0.35 * mid_def) * 100.0).clamp(0.0, 100.0);

    let passed = mid_to_low >= target.min_mid_to_low
        && mid_to_low <= target.max_mid_to_low
        && high_to_low >= target.min_high_to_low
        && high_to_low <= target.max_high_to_low
        && high_e >= target.min_high_energy
        && plasticity <= target.max_plasticity_score;

    FrequencyAuditReport {
        target_name: target.name.to_owned(),
        roi_pixel_count: roi_n,
        low_band_energy: low_e,
        mid_band_energy: mid_e,
        high_band_energy: high_e,
        mid_to_low_ratio: mid_to_low,
        high_to_low_ratio: high_to_low,
        plasticity_score_0_100: plasticity,
        passed_frequency_gate: passed,
    }
}

/// Two-pass symmetric-paired ROI box blur (tent filter with zero linear-slope bias at ROI edges).
fn tent_blur_masked(src: &[f64], mask: &[f64], w: usize, h: usize, radius: usize) -> Vec<f64> {
    let pass1 = sym_box_blur_once(src, mask, w, h, radius);
    sym_box_blur_once(&pass1, mask, w, h, radius)
}

fn sym_box_blur_once(src: &[f64], mask: &[f64], w: usize, h: usize, radius: usize) -> Vec<f64> {
    let n = w * h;
    let mut tmp = vec![0.0f64; n];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let idx = row + x;
            if mask[idx] < 0.5 {
                tmp[idx] = src[idx];
                continue;
            }
            let mut sum = src[idx];
            let mut cnt = 1.0f64;
            let max_d = radius.min(x).min(w - 1 - x);
            for d in 1..=max_d {
                let (li, ri) = (idx - d, idx + d);
                if mask[li] >= 0.5 && mask[ri] >= 0.5 {
                    sum += src[li] + src[ri];
                    cnt += 2.0;
                } else {
                    break;
                }
            }
            tmp[idx] = sum / cnt;
        }
    }

    let mut out = vec![0.0f64; n];
    for y in 0..h {
        let row = y * w;
        let max_dy = radius.min(y).min(h - 1 - y);
        for x in 0..w {
            let idx = row + x;
            if mask[idx] < 0.5 {
                out[idx] = tmp[idx];
                continue;
            }
            let mut sum = tmp[idx];
            let mut cnt = 1.0f64;
            for d in 1..=max_dy {
                let (ui, di) = ((y - d) * w + x, (y + d) * w + x);
                if mask[ui] >= 0.5 && mask[di] >= 0.5 {
                    sum += tmp[ui] + tmp[di];
                    cnt += 2.0;
                } else {
                    break;
                }
            }
            out[idx] = sum / cnt;
        }
    }
    out
}

#[inline]
fn rn(v: f32, s: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_image(w: u32, h: u32, low_amp: f32, mid_amp: f32, high_amp: f32) -> Vec<u8> {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / w as f32;
                let fy = y as f32 / h as f32;
                let low = low_amp * dmath::sin(fx * core::f32::consts::PI);
                let mid = mid_amp * dmath::sin(fx * 2.0 * core::f32::consts::PI * 5.0) * dmath::cos(fy * 2.0 * core::f32::consts::PI * 4.0);
                let high = high_amp * if (x + y) % 2 == 0 { 1.0 } else { -1.0 };
                let l = (0.50 + low + mid + high).clamp(0.0, 1.0);
                let v = dmath::round(l * 255.0) as u8;
                let o = ((y * w + x) * 4) as usize;
                buf[o..o + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        buf
    }

    #[test]
    fn photographic_skin_passes_while_plastic_gradient_and_harsh_noise_fail() {
        let (w, h) = (128u32, 128u32);
        let skin = synth_image(w, h, 0.28, 0.055, 0.016);
        let r_skin = audit_spatial_frequency(&skin, w, h, None, FrequencyTargetBand::photographic_skin());
        assert!(r_skin.passed_frequency_gate, "expected skin pass: {}", r_skin.to_json().to_pretty());
        assert!(r_skin.plasticity_score_0_100 < 5.0);

        let plastic = synth_image(w, h, 0.28, 0.0, 0.0);
        let r_plastic = audit_spatial_frequency(&plastic, w, h, None, FrequencyTargetBand::photographic_skin());
        assert!(!r_plastic.passed_frequency_gate);
        assert!(r_plastic.plasticity_score_0_100 > 70.0, "expected high plasticity, got {}", r_plastic.plasticity_score_0_100);

        let noisy = synth_image(w, h, 0.10, 0.01, 0.25);
        let r_noisy = audit_spatial_frequency(&noisy, w, h, None, FrequencyTargetBand::photographic_skin());
        assert!(!r_noisy.passed_frequency_gate && r_noisy.high_to_low_ratio > 1.0);
    }

    #[test]
    fn roi_mask_isolates_skin_from_sharp_black_background_boundary() {
        let (w, h) = (128u32, 128u32);
        let mut img = vec![0u8; (w * h * 4) as usize];
        let mut mask = vec![false; (w * h) as usize];
        for y in 24..104 {
            for x in 24..104 {
                let i = (y * w + x) as usize;
                mask[i] = true;
                // Perfectly flat plastic square surrounded by pitch-black background!
                img[i * 4..i * 4 + 4].copy_from_slice(&[190, 155, 135, 255]);
            }
        }
        let r_masked = audit_spatial_frequency(&img, w, h, Some(&mask), FrequencyTargetBand::photographic_skin());
        assert!(r_masked.high_band_energy < 1e-4, "ROI mask must prevent background step leakage: {}", r_masked.high_band_energy);
        assert!(r_masked.plasticity_score_0_100 >= 99.0);
        assert_eq!(r_masked, audit_spatial_frequency(&img, w, h, Some(&mask), FrequencyTargetBand::photographic_skin()));
        assert_eq!(r_masked.to_json().get("target_name").and_then(Json::as_str), Some("photographic_skin"));
    }

    #[test]
    fn photographic_hair_target_distinguishes_strand_detail_from_helmet_blob() {
        let (w, h) = (128u32, 128u32);
        let hair_strands = synth_image(w, h, 0.22, 0.070, 0.032);
        let r_ok = audit_spatial_frequency(&hair_strands, w, h, None, FrequencyTargetBand::photographic_hair());
        assert!(r_ok.passed_frequency_gate, "expected hair pass: {}", r_ok.to_json().to_pretty());

        let helmet = synth_image(w, h, 0.22, 0.010, 0.001);
        let r_bad = audit_spatial_frequency(&helmet, w, h, None, FrequencyTargetBand::photographic_hair());
        assert!(!r_bad.passed_frequency_gate && r_bad.plasticity_score_0_100 > 60.0);
    }
}
