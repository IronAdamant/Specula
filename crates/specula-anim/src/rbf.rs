//! Quaternion Geodesic RBF Pose-Space Corrective Solver (`rbf`, `M5-7`).
//!
//! Solves `(Phi + ridge * I) * Lambda = Y` in deterministic `f64` using Gaussian elimination with
//! partial pivoting over exact unit-quaternion geodesic distance
//! `d(q, q_k) = 2 * acos(min(1, |q . q_k|))` and Gaussian kernel `exp(-(eps * d)^2)`.
//! Runtime evaluation is zero-allocation (`f32`/`f64` IEEE basics + `specula_core::dmath`).

use specula_core::dmath;

use crate::math::{qaxis, qconj, qmul, qnorm, QID};

/// Tikhonov ridge added to the kernel matrix diagonal for unconditional numerical stability.
const RIDGE: f64 = 1.0e-6;

/// One training pose sample pairing a rest-relative unit quaternion with target corrective weights.
#[derive(Clone, Debug)]
pub struct RbfPoseSample {
    pub quat: [f32; 4],
    pub weights: Vec<f32>,
}

/// Fitted quaternion geodesic radial-basis-function interpolator.
#[derive(Clone, Debug)]
pub struct QuatRbfSolver {
    centers: Vec<[f64; 4]>,
    /// Row-major `[sample_idx * out_dim + col]` solved RBF coefficients `Lambda`.
    lambda: Vec<f64>,
    out_dim: usize,
    eps_sq: f64,
}

#[inline]
fn norm_q64(q: [f32; 4]) -> [f64; 4] {
    let a = [f64::from(q[0]), f64::from(q[1]), f64::from(q[2]), f64::from(q[3])];
    let l2 = a[0] * a[0] + a[1] * a[1] + a[2] * a[2] + a[3] * a[3];
    if !l2.is_finite() || l2 <= 1.0e-24 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / l2.sqrt();
    [a[0] * inv, a[1] * inv, a[2] * inv, a[3] * inv]
}

/// Geodesic angle (radians in `[0, pi]`) between two unit quaternions, antipodally invariant
/// (`q` and `-q` represent the exact same SO(3) rotation).
#[inline]
fn quat_geodesic(a: [f64; 4], b: [f64; 4]) -> f64 {
    let d = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]).abs().min(1.0);
    2.0 * dmath::acos_f64(d)
}

/// Rest-relative unit quaternion `q_rest^{-1} * q_pose`, normalized with shortest-path hemisphere.
pub fn quat_relative(q_rest: [f32; 4], q_pose: [f32; 4]) -> [f32; 4] {
    let rel = qnorm(qmul(qconj(qnorm(q_rest)), qnorm(q_pose)));
    if rel[3] < 0.0 {
        [-rel[0], -rel[1], -rel[2], -rel[3]]
    } else {
        rel
    }
}

/// Solves `A * X = B` (`n x n` matrix `a`, `n x m` RHS `b`) via Gaussian elimination with partial
/// pivoting. Returns row-major `n x m` solution `X`.
fn solve_linear(n: usize, m: usize, mut a: Vec<f64>, mut b: Vec<f64>) -> Result<Vec<f64>, String> {
    for col in 0..n {
        let mut piv_row = col;
        let mut piv_val = a[col * n + col].abs();
        for r in (col + 1)..n {
            let v = a[r * n + col].abs();
            if v > piv_val {
                piv_val = v;
                piv_row = r;
            }
        }
        if !piv_val.is_finite() || piv_val <= 1.0e-12 {
            return Err(format!("singular RBF kernel matrix at pivot {col}"));
        }
        if piv_row != col {
            for k in col..n {
                a.swap(col * n + k, piv_row * n + k);
            }
            for k in 0..m {
                b.swap(col * m + k, piv_row * m + k);
            }
        }
        let diag = a[col * n + col];
        for r in (col + 1)..n {
            let factor = a[r * n + col] / diag;
            if factor == 0.0 {
                continue;
            }
            a[r * n + col] = 0.0;
            for k in (col + 1)..n {
                a[r * n + k] -= factor * a[col * n + k];
            }
            for k in 0..m {
                b[r * m + k] -= factor * b[col * m + k];
            }
        }
    }
    let mut x = vec![0.0f64; n * m];
    for r in (0..n).rev() {
        let diag = a[r * n + r];
        for k in 0..m {
            let mut sum = b[r * m + k];
            for c in (r + 1)..n {
                sum -= a[r * n + c] * x[c * m + k];
            }
            x[r * m + k] = sum / diag;
        }
    }
    Ok(x)
}

impl QuatRbfSolver {
    /// Fits a geodesic Gaussian RBF solver to `samples` with shape parameter `epsilon > 0`.
    pub fn solve(samples: &[RbfPoseSample], epsilon: f32) -> Result<Self, String> {
        if samples.is_empty() {
            return Err("RBF solver requires at least one pose sample".to_owned());
        }
        if !epsilon.is_finite() || epsilon <= 0.0 {
            return Err(format!("RBF epsilon must be finite and > 0, got {epsilon}"));
        }
        let out_dim = samples[0].weights.len();
        if out_dim == 0 {
            return Err("RBF pose sample weights must be non-empty".to_owned());
        }
        for (i, s) in samples.iter().enumerate() {
            if s.weights.len() != out_dim {
                return Err(format!("sample {i} weight len {} != {out_dim}", s.weights.len()));
            }
            for (c, &w) in s.weights.iter().enumerate() {
                if !w.is_finite() {
                    return Err(format!("sample {i} weight[{c}] must be finite, got {w}"));
                }
            }
            let q64 = [f64::from(s.quat[0]), f64::from(s.quat[1]), f64::from(s.quat[2]), f64::from(s.quat[3])];
            let q_len2 = q64[0] * q64[0] + q64[1] * q64[1] + q64[2] * q64[2] + q64[3] * q64[3];
            if !q64.iter().all(|v| v.is_finite()) || !q_len2.is_finite() || q_len2 <= 1.0e-24 {
                return Err(format!("sample {i} quat must be finite with norm^2 > 1e-24, got {:?}", s.quat));
            }
        }
        let n = samples.len();
        let centers: Vec<[f64; 4]> = samples.iter().map(|s| norm_q64(s.quat)).collect();
        let eps = f64::from(epsilon);
        let eps_sq = eps * eps;

        let mut phi = vec![0.0f64; n * n];
        for i in 0..n {
            phi[i * n + i] = 1.0 + RIDGE;
            for j in (i + 1)..n {
                let d = quat_geodesic(centers[i], centers[j]);
                let k = dmath::exp_f64(-eps_sq * d * d);
                phi[i * n + j] = k;
                phi[j * n + i] = k;
            }
        }
        let mut rhs = vec![0.0f64; n * out_dim];
        for (i, s) in samples.iter().enumerate() {
            for (c, &w) in s.weights.iter().enumerate() {
                rhs[i * out_dim + c] = f64::from(w);
            }
        }
        let lambda = solve_linear(n, out_dim, phi, rhs)?;
        Ok(Self { centers, lambda, out_dim, eps_sq })
    }

    /// Evaluates the fitted RBF at rest-relative quaternion `q_rel` into `out` (zero allocations,
    /// full `f64` per-channel accumulation before the final `as f32` cast).
    pub fn evaluate(&self, q_rel: [f32; 4], out: &mut [f32]) {
        let m = out.len().min(self.out_dim);
        if m == 0 {
            return;
        }
        let q = norm_q64(q_rel);
        const CHUNK: usize = 64;
        let mut col_start = 0usize;
        while col_start < m {
            let col_end = (col_start + CHUNK).min(m);
            let width = col_end - col_start;
            let mut acc = [0.0f64; CHUNK];
            for (i, &c) in self.centers.iter().enumerate() {
                let d = quat_geodesic(q, c);
                let k = dmath::exp_f64(-self.eps_sq * d * d);
                let base = i * self.out_dim + col_start;
                for j in 0..width {
                    acc[j] += k * self.lambda[base + j];
                }
            }
            for j in 0..width {
                out[col_start + j] = acc[j] as f32;
            }
            col_start = col_end;
        }
    }

    /// Evaluates the first scalar output channel at `q_rel` (zero allocations).
    pub fn evaluate_scalar(&self, q_rel: [f32; 4]) -> f32 {
        let mut val = [0.0f32; 1];
        self.evaluate(q_rel, &mut val);
        val[0]
    }

    /// Number of scalar corrective channels driven by this solver.
    pub fn output_dim(&self) -> usize {
        self.out_dim
    }
}

/// Standard 6-channel body PSD RBF bank driving:
/// `[wristTwistPadL, wristTwistPadR, shoulderRaisePadL, shoulderRaisePadR, hipFlexPadL, hipFlexPadR]`.
#[derive(Clone, Debug)]
pub struct BodyPsdRbfBank {
    wrist_l: QuatRbfSolver,
    wrist_r: QuatRbfSolver,
    shoulder_l: QuatRbfSolver,
    shoulder_r: QuatRbfSolver,
    hip_l: QuatRbfSolver,
    hip_r: QuatRbfSolver,
}

fn build_joint_bank(axes_deg: &[([f32; 3], f32, f32)], epsilon: f32) -> QuatRbfSolver {
    let mut samples = Vec::with_capacity(1 + axes_deg.len());
    samples.push(RbfPoseSample { quat: QID, weights: vec![0.0] });
    for &(axis, deg, weight) in axes_deg {
        samples.push(RbfPoseSample { quat: qnorm(qaxis(axis, deg)), weights: vec![weight] });
    }
    QuatRbfSolver::solve(&samples, epsilon).expect("standard BodyPsdRbfBank samples are well-posed")
}

impl BodyPsdRbfBank {
    /// Builds the calibrated 6-joint human PSD RBF bank (`0.0` at rest identity, rising smoothly
    /// to `1.0` at wrist pronation/supination/radial flexion `~40..65 deg`, shoulder abduction /
    /// elevation `~60..120 deg`, and hip flexion `~50..100 deg`).
    pub fn standard() -> Self {
        let wrist_samples: [([f32; 3], f32, f32); 6] = [
            ([0.0, 1.0, 0.0], 55.0, 1.0),
            ([0.0, 1.0, 0.0], -55.0, 1.0),
            ([1.0, 0.0, 0.0], 50.0, 1.0),
            ([1.0, 0.0, 0.0], -50.0, 1.0),
            ([0.0, 0.0, 1.0], 45.0, 1.0),
            ([0.0, 0.0, 1.0], -45.0, 1.0),
        ];
        let shoulder_samples: [([f32; 3], f32, f32); 6] = [
            ([0.0, 0.0, 1.0], 75.0, 1.0),
            ([0.0, 0.0, 1.0], -75.0, 1.0),
            ([1.0, 0.0, 0.0], 75.0, 1.0),
            ([1.0, 0.0, 0.0], -75.0, 1.0),
            ([0.0, 0.0, 1.0], 115.0, 1.0),
            ([0.0, 0.0, 1.0], -115.0, 1.0),
        ];
        let hip_samples: [([f32; 3], f32, f32); 6] = [
            ([1.0, 0.0, 0.0], 60.0, 1.0),
            ([1.0, 0.0, 0.0], -60.0, 1.0),
            ([1.0, 0.0, 0.0], 95.0, 1.0),
            ([1.0, 0.0, 0.0], -95.0, 1.0),
            ([0.0, 0.0, 1.0], 55.0, 1.0),
            ([0.0, 0.0, 1.0], -55.0, 1.0),
        ];
        Self {
            wrist_l: build_joint_bank(&wrist_samples, 1.45),
            wrist_r: build_joint_bank(&wrist_samples, 1.45),
            shoulder_l: build_joint_bank(&shoulder_samples, 1.05),
            shoulder_r: build_joint_bank(&shoulder_samples, 1.05),
            hip_l: build_joint_bank(&hip_samples, 1.15),
            hip_r: build_joint_bank(&hip_samples, 1.15),
        }
    }

    /// Evaluates the 6 body PSD corrective blendshape weights (clamped to `[0.0, 1.0]`) from
    /// optional rest-relative joint rotations (`None` yields `0.0`).
    pub fn evaluate_body_6(
        &self,
        wrist_l: Option<[f32; 4]>,
        wrist_r: Option<[f32; 4]>,
        shoulder_l: Option<[f32; 4]>,
        shoulder_r: Option<[f32; 4]>,
        hip_l: Option<[f32; 4]>,
        hip_r: Option<[f32; 4]>,
    ) -> [f32; 6] {
        let eval = |s: &QuatRbfSolver, q: Option<[f32; 4]>| -> f32 {
            q.map_or(0.0, |qr| s.evaluate_scalar(qr).clamp(0.0, 1.0))
        };
        [
            eval(&self.wrist_l, wrist_l),
            eval(&self.wrist_r, wrist_r),
            eval(&self.shoulder_l, shoulder_l),
            eval(&self.shoulder_r, shoulder_r),
            eval(&self.hip_l, hip_l),
            eval(&self.hip_r, hip_r),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_target_antipodal_and_smooth_interpolation() {
        let q_target = qaxis([0.0, 1.0, 0.0], 60.0);
        let q_mid = qaxis([0.0, 1.0, 0.0], 30.0);
        let solver = QuatRbfSolver::solve(
            &[
                RbfPoseSample { quat: QID, weights: vec![0.0, 0.0] },
                RbfPoseSample { quat: q_target, weights: vec![1.0, 0.5] },
            ],
            1.5,
        )
        .unwrap();
        assert_eq!(solver.output_dim(), 2);

        let mut rest_out = [0.0f32; 2];
        solver.evaluate(QID, &mut rest_out);
        assert!(rest_out[0].abs() < 1e-4 && rest_out[1].abs() < 1e-4, "rest={rest_out:?}");

        let mut tgt_out = [0.0f32; 2];
        solver.evaluate(q_target, &mut tgt_out);
        assert!((tgt_out[0] - 1.0).abs() < 1e-4 && (tgt_out[1] - 0.5).abs() < 1e-4, "tgt={tgt_out:?}");

        // Exact antipodal invariance: q and -q produce bit-identical outputs.
        let neg_q = [-q_mid[0], -q_mid[1], -q_mid[2], -q_mid[3]];
        let w_pos = solver.evaluate_scalar(q_mid);
        let w_neg = solver.evaluate_scalar(neg_q);
        assert_eq!(w_pos.to_bits(), w_neg.to_bits(), "antipodal mismatch: {w_pos} vs {w_neg}");
        assert!(w_pos > 0.15 && w_pos < 0.85, "expected smooth mid weight, got {w_pos}");
    }

    #[test]
    fn quat_relative_and_standard_body_bank_deterministic() {
        let rest = qaxis([0.0, 0.0, 1.0], 20.0);
        let pose = qaxis([0.0, 0.0, 1.0], 95.0);
        let rel = quat_relative(rest, pose);
        let expected = qaxis([0.0, 0.0, 1.0], 75.0);
        for k in 0..4 {
            assert!((rel[k] - expected[k]).abs() < 1e-5, "k={k}: {rel:?} vs {expected:?}");
        }

        let bank = BodyPsdRbfBank::standard();
        let at_rest = bank.evaluate_body_6(Some(QID), Some(QID), Some(QID), Some(QID), Some(QID), Some(QID));
        assert!(at_rest.iter().all(|&v| v < 1e-4), "rest weights should be ~0: {at_rest:?}");

        let active = bank.evaluate_body_6(
            Some(qaxis([0.0, 1.0, 0.0], 55.0)),
            None,
            Some(rel),
            Some(qaxis([1.0, 0.0, 0.0], 35.0)),
            Some(qaxis([1.0, 0.0, 0.0], 60.0)),
            Some(qaxis([1.0, 0.0, 0.0], -95.0)),
        );
        assert!((active[0] - 1.0).abs() < 1e-3, "wrist_l={}", active[0]);
        assert_eq!(active[1], 0.0);
        assert!((active[2] - 1.0).abs() < 1e-3, "shoulder_l={}", active[2]);
        assert!(active[3] > 0.15 && active[3] < 0.90, "shoulder_r mid={}", active[3]);
        assert!((active[4] - 1.0).abs() < 1e-3, "hip_l={}", active[4]);
        assert!((active[5] - 1.0).abs() < 1e-3, "hip_r={}", active[5]);

        // Deterministic bit equality across repeated calls.
        let active2 = bank.evaluate_body_6(
            Some(qaxis([0.0, 1.0, 0.0], 55.0)),
            None,
            Some(rel),
            Some(qaxis([1.0, 0.0, 0.0], 35.0)),
            Some(qaxis([1.0, 0.0, 0.0], 60.0)),
            Some(qaxis([1.0, 0.0, 0.0], -95.0)),
        );
        for k in 0..6 {
            assert_eq!(active[k].to_bits(), active2[k].to_bits());
        }
    }

    #[test]
    fn rejects_non_finite_zero_inputs_and_singular_matrices() {
        // Non-finite weights rejected.
        assert!(QuatRbfSolver::solve(&[RbfPoseSample { quat: QID, weights: vec![f32::NAN] }], 1.0).is_err());
        assert!(QuatRbfSolver::solve(&[RbfPoseSample { quat: QID, weights: vec![f32::INFINITY] }], 1.0).is_err());

        // Zero and non-finite quaternions rejected.
        assert!(QuatRbfSolver::solve(&[RbfPoseSample { quat: [0.0; 4], weights: vec![1.0] }], 1.0).is_err());
        assert!(QuatRbfSolver::solve(&[RbfPoseSample { quat: [1e-15, 0.0, 0.0, 0.0], weights: vec![1.0] }], 1.0).is_err());
        assert!(QuatRbfSolver::solve(&[RbfPoseSample { quat: [f32::NAN, 0.0, 0.0, 1.0], weights: vec![1.0] }], 1.0).is_err());
        assert!(QuatRbfSolver::solve(&[RbfPoseSample { quat: [0.0, f32::INFINITY, 0.0, 1.0], weights: vec![1.0] }], 1.0).is_err());

        // Singular linear system rejected cleanly.
        let singular = solve_linear(2, 1, vec![1.0, 2.0, 2.0, 4.0], vec![1.0, 2.0]);
        assert!(singular.is_err(), "singular 2x2 matrix must be rejected");
        let zero_diag = solve_linear(2, 1, vec![0.0, 0.0, 0.0, 1.0], vec![0.0, 1.0]);
        assert!(zero_diag.is_err(), "zero-column matrix must be rejected");

        // Tightly clustered samples with large canceling lambdas stay accurate under f64 accumulation.
        let s1 = qaxis([0.0, 1.0, 0.0], 0.5);
        let s2 = qaxis([0.0, 1.0, 0.0], 1.0);
        let solver = QuatRbfSolver::solve(
            &[
                RbfPoseSample { quat: QID, weights: vec![0.0] },
                RbfPoseSample { quat: s1, weights: vec![0.5] },
                RbfPoseSample { quat: s2, weights: vec![1.0] },
            ],
            0.25,
        )
        .unwrap();
        let at_s1 = solver.evaluate_scalar(s1);
        assert!((at_s1 - 0.5).abs() < 1e-3, "f64 accumulation must avoid cancellation drift, got {at_s1}");
    }
}
