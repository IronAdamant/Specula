//! Measured human sagittal gait curves and arm-swing ranges for bipedal walking, running,
//! and incline/stair ascent (docs/research/library/H10-joint-curves-walk-run-and-arm-swing.md,
//! H1-human-gait.md, H7-running-joint-angles-and-motion-additions.md).
//!
//! Primary data sources (CC0 public domain datasets):
//! - **Nuckols et al. 2020** (*PLoS ONE* 15(8): e0231996, Dryad/Zenodo 3986714, CC0): 8 adults,
//!   treadmill walk at 1.25 m/s (`level` and `up15` 15% grade) and run at 2.25 m/s (`level`),
//!   time-normalised from heel-strike to heel-strike (`H10-data/nuckols2020-{walk,run}-angle-deg.csv`).
//! - **Killeen et al. 2017** (*R. Soc. Open Sci.* 4: 160993, Dryad/Zenodo 4977170, CC0): n = 85
//!   walking arm-swing ranges (`31.2°` shoulder ROM, `26.8°` elbow ROM).
//! - **Senden et al. 2024** (*Data in Brief* 53:110230, OSF `t72cw`, H1 §2a): pelvic tilt,
//!   obliquity, pelvic rotation and trunk counter-rotation ranges during comfortable walking.

use specula_core::dmath;

use crate::blend::{sample, Base};
use crate::clip::Clip;
use crate::math::{frac, math3, Affine};
use crate::skeleton::Skeleton;

/// One sagittal joint-angle sample (degrees: hip flexion `+`, knee flexion `+`, ankle
/// dorsiflexion `+` relative to heel-strike neutral, with between-subject standard deviations).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointSample {
    pub hip_deg: f32,
    pub hip_sd: f32,
    pub knee_deg: f32,
    pub knee_sd: f32,
    pub ankle_deg: f32,
    pub ankle_sd: f32,
}

/// Measured walking arm-swing ranges (Killeen et al. 2017, H10 §H10-2, CC0, mean of L/R).
pub const WALK_SHOULDER_ROM_DEG: f32 = 31.2;
pub const WALK_ELBOW_ROM_DEG: f32 = 26.8;
pub const WALK_ELBOW_BASE_DEG: f32 = 14.0;

/// Measured comfortable-walk pelvic/trunk amplitudes (Senden et al. 2024, H1 §2a, young adults).
pub const WALK_PELVIS_TILT_DEG: f32 = 5.5;
pub const WALK_PELVIS_OBLIQUITY_DEG: f32 = 5.0;
pub const WALK_PELVIS_ROT_DEG: f32 = 3.0;
pub const WALK_TRUNK_ROT_DEG: f32 = 4.5;

/// Measured walking duty factor (Senden et al. 2024 comfortable 60.7%; Nuckols 2020 ~62%).
pub const WALK_DEFAULT_DUTY: f32 = 0.61;
/// Measured running duty factor (Novacheck 1998 H1 §1: 39% at 3.2 m/s; Nuckols 2020 ~38-40%).
pub const RUN_DEFAULT_DUTY: f32 = 0.39;

/// 20 evenly-spaced stride samples (`0%, 5%, ..., 95%`, cyclic) from
/// `H10-data/nuckols2020-walk-angle-deg.csv` (`level`, 1.25 m/s, ankle expressed as
/// dorsiflexion `+` = `ankle(0%) - ankle(t)` with `ankle(0%) = -68.385°`).
pub const WALK_LEVEL: [[f32; 6]; 20] = [
    // [hip_mean, hip_sd, knee_mean, knee_sd, ankle_delta_mean, ankle_sd]
    [22.540, 4.439, 6.968, 5.877, 0.000, 4.940],   // 0%
    [21.149, 4.110, 12.908, 5.540, -6.842, 4.397], // 5%
    [18.732, 4.382, 19.627, 5.480, -4.147, 3.280], // 10%
    [13.580, 4.524, 20.164, 5.495, 0.251, 3.425],  // 15%
    [8.617, 4.506, 18.000, 5.451, 2.880, 3.505],   // 20%
    [3.779, 4.711, 15.086, 5.361, 4.708, 3.544],   // 25%
    [-0.898, 4.597, 12.365, 4.853, 6.484, 3.613],  // 30%
    [-5.032, 4.188, 10.339, 4.325, 8.263, 3.511],  // 35%
    [-8.649, 4.017, 9.318, 4.217, 10.267, 3.719],  // 40%
    [-11.835, 4.266, 10.578, 4.539, 12.326, 4.094], // 45%
    [-13.633, 4.455, 15.953, 5.024, 13.220, 4.463], // 50%
    [-13.509, 4.660, 25.447, 5.808, 9.229, 5.309],  // 55%
    [-9.346, 4.887, 40.775, 6.096, -4.551, 6.192],  // 60%
    [-1.049, 4.881, 57.128, 5.875, -18.482, 6.044], // 65%
    [8.026, 4.970, 66.500, 6.207, -12.889, 5.794],  // 70%
    [16.068, 4.957, 66.460, 6.527, -7.168, 4.658],  // 75%
    [21.712, 4.994, 57.987, 6.356, -2.586, 4.262],  // 80%
    [24.468, 4.701, 41.706, 5.857, -1.041, 4.577],  // 85%
    [24.161, 4.407, 19.672, 5.118, -1.310, 5.047],  // 90%
    [22.279, 4.254, 2.404, 4.524, -0.417, 4.967],   // 95%
];

/// 20 evenly-spaced stride samples (`0%, 5%, ..., 95%`, cyclic) from
/// `H10-data/nuckols2020-walk-angle-deg.csv` (`up15`, 15% incline at 1.25 m/s,
/// `ankle(0%) = -77.929°`), used for incline and stair-ascent locomotion.
pub const WALK_UP15: [[f32; 6]; 20] = [
    [51.445, 2.284, 39.099, 7.614, 0.000, 5.677],   // 0%
    [48.425, 2.262, 43.795, 7.110, 1.439, 5.736],   // 5%
    [43.235, 2.314, 44.454, 7.064, 5.852, 5.469],   // 10%
    [36.564, 2.466, 40.834, 7.042, 8.863, 5.433],   // 15%
    [29.364, 2.362, 34.751, 6.450, 10.002, 5.068],  // 20%
    [21.951, 2.215, 27.354, 5.431, 9.932, 4.471],   // 25%
    [14.777, 2.357, 20.633, 4.536, 9.543, 3.926],   // 30%
    [8.211, 2.787, 15.171, 4.152, 9.243, 3.669],    // 35%
    [2.229, 3.565, 11.183, 4.551, 9.222, 3.989],    // 40%
    [-3.002, 4.145, 10.046, 5.074, 9.459, 4.580],   // 45%
    [-7.018, 4.540, 12.363, 5.649, 8.327, 5.368],   // 50%
    [-7.908, 4.691, 18.888, 6.149, 2.739, 5.888],   // 55%
    [-3.185, 4.572, 32.573, 5.810, -10.703, 5.900], // 60%
    [6.242, 4.608, 50.230, 6.014, -25.436, 5.941],  // 65%
    [16.877, 4.512, 63.378, 7.352, -21.337, 6.187], // 70%
    [27.721, 4.247, 68.139, 8.670, -14.076, 4.236], // 75%
    [37.512, 4.037, 65.697, 9.154, -7.550, 3.595],  // 80%
    [45.392, 3.620, 57.269, 8.899, -3.917, 3.446],  // 85%
    [50.481, 2.883, 45.456, 9.026, -2.527, 4.437],  // 90%
    [52.728, 2.527, 36.971, 8.777, -0.781, 5.231],  // 95%
];

/// 20 evenly-spaced stride samples (`0%, 5%, ..., 95%`, cyclic) from
/// `H10-data/nuckols2020-run-angle-deg.csv` (`level`, 2.25 m/s, ankle expressed as
/// dorsiflexion `+` = `ankle(0%) - ankle(t)` with `ankle(0%) = -72.124°`).
pub const RUN_LEVEL: [[f32; 6]; 20] = [
    [24.053, 4.364, 18.157, 6.499, 0.000, 5.484],    // 0%
    [23.063, 3.818, 30.133, 7.394, 2.280, 3.609],    // 5%
    [21.903, 2.595, 41.309, 6.781, 10.124, 3.640],   // 10%
    [17.628, 2.340, 43.309, 6.940, 15.937, 4.348],   // 15%
    [12.244, 2.433, 40.721, 7.341, 17.796, 5.222],   // 20%
    [6.136, 2.819, 35.295, 7.546, 14.402, 6.519],    // 25%
    [0.306, 3.078, 28.881, 7.034, 5.375, 7.707],     // 30%
    [-4.249, 3.232, 24.014, 6.302, -6.785, 8.093],   // 35%
    [-6.426, 3.687, 24.249, 6.077, -17.501, 6.685],  // 40%
    [-5.618, 4.301, 32.175, 7.045, -23.124, 5.651],  // 45%
    [-3.239, 4.346, 45.777, 8.152, -23.295, 6.011],  // 50%
    [-0.917, 3.815, 60.663, 9.281, -20.015, 6.178],  // 55%
    [3.593, 4.263, 73.887, 10.391, -15.486, 6.251],  // 60%
    [12.200, 5.349, 82.926, 11.205, -10.288, 5.866], // 65%
    [20.941, 5.714, 83.991, 11.581, -5.755, 5.049],  // 70%
    [27.269, 5.794, 76.146, 11.295, -2.370, 4.497],  // 75%
    [30.692, 5.486, 61.221, 10.621, -0.643, 4.237],  // 80%
    [30.678, 4.801, 41.989, 9.044, 0.168, 4.152],    // 85%
    [28.251, 4.065, 23.581, 6.338, 1.195, 4.252],    // 90%
    [26.074, 3.890, 14.242, 4.987, 1.961, 4.993],    // 95%
];

/// Evaluates a cyclic 20-point curve table with smooth Catmull-Rom interpolation for means
/// and linear interpolation for positive standard deviations.
fn eval_table(table: &[[f32; 6]; 20], phase: f32) -> JointSample {
    let n = table.len();
    let u = frac(phase) * n as f32;
    let i1 = (dmath::floor(u) as usize) % n;
    let i0 = (i1 + n - 1) % n;
    let i2 = (i1 + 1) % n;
    let i3 = (i1 + 2) % n;
    let t = u - dmath::floor(u);
    let t2 = t * t;
    let t3 = t2 * t;
    let catmull = |col: usize| -> f32 {
        let p0 = table[i0][col];
        let p1 = table[i1][col];
        let p2 = table[i2][col];
        let p3 = table[i3][col];
        0.5 * ((2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
    };
    let lerp = |col: usize| -> f32 { table[i1][col] + (table[i2][col] - table[i1][col]) * t };
    JointSample {
        hip_deg: catmull(0),
        hip_sd: lerp(1).max(0.5),
        knee_deg: catmull(2).max(0.0),
        knee_sd: lerp(3).max(0.5),
        ankle_deg: catmull(4),
        ankle_sd: lerp(5).max(0.5),
    }
}

/// Samples the Nuckols 2020 level walking curves (1.25 m/s) at cyclic stride phase `phase in [0, 1)`.
pub fn sample_walk(phase: f32) -> JointSample {
    eval_table(&WALK_LEVEL, phase)
}

/// Samples the Nuckols 2020 15%-incline walking curves (1.25 m/s) at cyclic stride phase `phase`.
pub fn sample_walk_up15(phase: f32) -> JointSample {
    eval_table(&WALK_UP15, phase)
}

/// Samples the Nuckols 2020 level running curves (2.25 m/s) at cyclic stride phase `phase in [0, 1)`.
pub fn sample_run(phase: f32) -> JointSample {
    eval_table(&RUN_LEVEL, phase)
}

/// Forward-kinematic ankle position `(dz, dy)` relative to the hip joint in the sagittal plane
/// for thigh length `l1`, shin length `l2`, and Nuckols sagittal angles `s`.
/// `+Z` is forward, `+Y` is up (so `dy < 0`).
pub fn fk_ankle_offset(l1: f32, l2: f32, s: JointSample) -> (f32, f32) {
    let (sh, ch) = dmath::sin_cos(s.hip_deg.to_radians());
    let shin_ang = (s.hip_deg - s.knee_deg).to_radians();
    let (ss, cs) = dmath::sin_cos(shin_ang);
    let dz = l1 * sh + l2 * ss;
    let dy = -(l1 * ch + l2 * cs);
    (dz, dy)
}

/// Measured sagittal leg-angle comparison between a generated clip and a Nuckols 2020 reference.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveFidelity {
    pub hip_peak_flex_deg: f32,
    pub hip_peak_ext_deg: f32,
    pub knee_peak_swing_deg: f32,
    pub knee_min_deg: f32,
    pub hip_rmse_deg: f32,
    pub knee_rmse_deg: f32,
    pub ankle_rmse_deg: f32,
    pub hip_mean_z: f32,
    pub knee_mean_z: f32,
    pub ankle_mean_z: f32,
    /// Fraction of sampled cycle phases lying within ±1 between-subject SD of the H10 mean.
    pub hip_in_1sd_frac: f32,
    pub knee_in_1sd_frac: f32,
    pub ankle_in_1sd_frac: f32,
}

/// Evaluates `clip` on `skel` for one leg (`thigh`, `shin`, and optional child `foot`) at
/// `samples` evenly spaced cycle phases (starting from `phase_offset`) and compares sagittal
/// hip, knee, and ankle angles against `reference` (`sample_walk` or `sample_run`).
pub fn measure_leg_fidelity(
    skel: &Skeleton,
    clip: &Clip,
    thigh: usize,
    shin: usize,
    phase_offset: f32,
    samples: usize,
    reference: fn(f32) -> JointSample,
) -> CurveFidelity {
    let n = samples.max(16);
    let track_bones: Vec<u16> = clip
        .tracks
        .iter()
        .map(|t| skel.find(&t.bone).unwrap_or(0) as u16)
        .collect();
    let mut pose = skel.rest_pose();
    let mut model: Vec<Affine> = Vec::with_capacity(skel.len());
    let mut hip_max = f32::MIN;
    let mut hip_min = f32::MAX;
    let mut knee_max = f32::MIN;
    let mut knee_min = f32::MAX;
    let (mut hip_sq, mut knee_sq, mut ankle_sq) = (0.0f32, 0.0f32, 0.0f32);
    let (mut hip_z, mut knee_z, mut ankle_z) = (0.0f32, 0.0f32, 0.0f32);
    let (mut hip_in, mut knee_in, mut ankle_in) = (0usize, 0usize, 0usize);

    // Measure rest-pose sagittal angles so bone offsets from vertical are zero-referenced cleanly.
    let mut rest_m = Vec::with_capacity(skel.len());
    skel.model_space(&pose, &mut rest_m);
    let seg_pitch = |m: &[Affine], b: usize, child: Option<usize>| -> f32 {
        let p0 = m[b].t;
        let p1 = match child {
            Some(c) => m[c].t,
            None => m[b].apply_point(math3::sub(skel.tails[b], skel.heads[b])),
        };
        let d = math3::sub(p1, p0);
        // Forward-swing angle (+Z from -Y downward axis) in degrees.
        dmath::atan2(d[2], -d[1]).to_degrees()
    };
    let foot_pitch = |m: &[Affine], b: usize| -> f32 {
        let p0 = m[b].t;
        let p1 = m[b].apply_point(math3::sub(skel.tails[b], skel.heads[b]));
        let d = math3::sub(p1, p0);
        // Positive when toe pitches down (-Y from +Z forward axis), matching +X rotation.
        dmath::atan2(-d[1], d[2]).to_degrees()
    };
    let foot = skel.parents.iter().position(|&p| p == Some(shin as u16));
    let hip_rest = seg_pitch(&rest_m, thigh, Some(shin));
    let shin_rest = seg_pitch(&rest_m, shin, foot);
    let knee_rest = hip_rest - shin_rest;
    let foot_rest = foot.map(|fb| foot_pitch(&rest_m, fb));
    let mut dorsi_0 = 0.0f32;

    for i in 0..n {
        let p = i as f32 / n as f32;
        let t = frac(p + phase_offset) * clip.duration;
        sample(skel, clip, &track_bones, t, Base::Rest, &mut pose);
        skel.model_space(&pose, &mut model);
        let thigh_deg = seg_pitch(&model, thigh, Some(shin)) - hip_rest;
        let shin_deg = seg_pitch(&model, shin, foot) - shin_rest;
        let knee_deg = (thigh_deg - shin_deg) + knee_rest;
        // Anatomical ankle dorsiflexion (+) = -shin_deg - delta_foot_pitch; zero-referenced to
        // heel strike (0% cycle) matching Nuckols 2020 `ankle(0%) - ankle(t)`.
        let d_foot = foot.zip(foot_rest).map_or(0.0, |(fb, fr)| foot_pitch(&model, fb) - fr);
        let dorsi_raw = -shin_deg - d_foot;
        if i == 0 {
            dorsi_0 = dorsi_raw;
        }
        let ankle_deg = dorsi_raw - dorsi_0;

        hip_max = hip_max.max(thigh_deg);
        hip_min = hip_min.min(thigh_deg);
        knee_max = knee_max.max(knee_deg);
        knee_min = knee_min.min(knee_deg);

        let r = reference(p);
        let dh = (thigh_deg - r.hip_deg).abs();
        let dk = (knee_deg - r.knee_deg).abs();
        let da = (ankle_deg - r.ankle_deg).abs();
        hip_sq += dh * dh;
        knee_sq += dk * dk;
        ankle_sq += da * da;
        hip_z += dh / r.hip_sd;
        knee_z += dk / r.knee_sd;
        ankle_z += da / r.ankle_sd;
        if dh <= r.hip_sd {
            hip_in += 1;
        }
        if dk <= r.knee_sd {
            knee_in += 1;
        }
        if da <= r.ankle_sd {
            ankle_in += 1;
        }
    }

    let nf = n as f32;
    CurveFidelity {
        hip_peak_flex_deg: hip_max,
        hip_peak_ext_deg: hip_min,
        knee_peak_swing_deg: knee_max,
        knee_min_deg: knee_min,
        hip_rmse_deg: (hip_sq / nf).sqrt(),
        knee_rmse_deg: (knee_sq / nf).sqrt(),
        ankle_rmse_deg: (ankle_sq / nf).sqrt(),
        hip_mean_z: hip_z / nf,
        knee_mean_z: knee_z / nf,
        ankle_mean_z: ankle_z / nf,
        hip_in_1sd_frac: hip_in as f32 / nf,
        knee_in_1sd_frac: knee_in as f32 / nf,
        ankle_in_1sd_frac: ankle_in as f32 / nf,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h10_walk_and_run_landmarks_match_nuckols_csv() {
        // Walk landmarks (H10 §H10-1): hip 22.5° at 0%, min ~-13.9° near 52%, max ~24.7° near 87%;
        // knee stance peak ~20.6° near 13%, swing peak ~67.5° near 72%.
        let w0 = sample_walk(0.0);
        assert!((w0.hip_deg - 22.54).abs() < 0.1 && (w0.knee_deg - 6.97).abs() < 0.1);
        let w52 = sample_walk(0.52);
        assert!(w52.hip_deg < -13.0 && w52.hip_deg > -14.8, "w52={w52:?}");
        let w72 = sample_walk(0.725);
        assert!(w72.knee_deg > 65.5 && w72.knee_deg < 69.5, "w72={w72:?}");
        let w65 = sample_walk(0.65);
        assert!(w65.ankle_deg < -17.0 && w65.ankle_deg > -20.0, "w65={w65:?}");

        // Run landmarks (H10 §H10-1): hip max ~31.1° near 82%, knee stance ~43.4° near 14%,
        // swing peak ~84.7° near 68%, toe-off plantarflexion ~-23.3° near 48-50%.
        let r0 = sample_run(0.0);
        assert!((r0.hip_deg - 24.05).abs() < 0.1 && (r0.knee_deg - 18.16).abs() < 0.1);
        let r15 = sample_run(0.15);
        assert!(r15.knee_deg > 42.0 && r15.knee_deg < 45.0, "r15={r15:?}");
        let r68 = sample_run(0.68);
        assert!(r68.knee_deg > 83.0 && r68.knee_deg < 86.5, "r68={r68:?}");
        let r82 = sample_run(0.825);
        assert!(r82.hip_deg > 30.0 && r82.hip_deg < 32.5, "r82={r82:?}");

        // Exact cyclic wrap: sample(0.0) == sample(1.0).
        assert_eq!(sample_walk(0.0), sample_walk(1.0));
        assert_eq!(sample_run(0.0), sample_run(1.0));
        assert_eq!(sample_walk_up15(0.0), sample_walk_up15(1.0));
    }
}
