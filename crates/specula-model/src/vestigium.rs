//! General-purpose traced cross-section mathematics (`vestigium`, Latin: trace / footprint).
//!
//! Any closed star-shaped cross-section loop — a human trunk or limb, a quadruped ribcage or
//! muzzle, a bird wing, a sword blade, a tailored garment sleeve, or an architectural column —
//! normalized by its bounding box `(half_u, half_v)` is represented in polar form as:
//!
//! ```text
//! rho(theta) = a_0 + sum_{k=1..=K} [ a_k cos(k * theta) + b_k sin(k * theta) ]
//! ```
//!
//! Why Fourier polar harmonics + Fritsch-Butland monotone cubics along arc-length `s in [0, 1]`:
//! 1. **10x-16x compression with sub-millimeter accuracy:** 144 raw polar samples collapse to
//!    `K <= 8` coefficients (9 floats symmetric, 17 floats full) with exact Parseval energy bounds.
//! 2. **Exact analytical angular derivatives** (`d rho / d theta`) for smooth normals without
//!    finite-difference noise.
//! 3. **Linear Hilbert-space morphing:** blending two traced archetypes (`horse_warmblood` <->
//!    `horse_draft`, `realistic` <-> `anime`) is a convex linear combination of coefficients.
//! 4. **Zero overshoot along a bone/spine:** Fritsch-Butland monotone cubics interpolate `off_u`,
//!    `off_v`, `half_u`, `half_v`, and each harmonic along `s` with C1 continuity and zero ringing.
//! 5. **Drop-in compatibility:** `HarmonicProfile::unit()` evaluates to `1.0` everywhere, so
//!    multiplying any existing ellipse/superellipse ring radius by `rho(theta)` is a bit-exact
//!    no-op until traced harmonics are attached.
//!
//! Deterministic (F2): `f64` basic operations, `sqrt`, and `specula_core::dmath` only.

pub mod frame;
pub mod spine;

pub use frame::{bishop_frames, loft_spine, BishopFrame};
pub use spine::{ProfileSpine, SpineStation};

use core::f64::consts::TAU;
use specula_core::{dmath, Json};

/// Maximum Fourier harmonic order supported in recipes and traced tables.
pub const MAX_HARMONICS: usize = 12;

/// Maximum stations permitted in a [`ProfileSpine`] loaded from JSON.
pub const MAX_SPINE_STATIONS: usize = 256;

/// Safe radial clamp when evaluating traced harmonics on mesh rings (prevents winding inversion
/// or unbounded spikes from malformed agent recipes).
pub const RHO_MIN: f64 = 0.25;
pub const RHO_MAX: f64 = 2.25;

/// Format tag for serialized [`ProfileSpine`] JSON files (`specula.trace.v1`).
pub const TRACE_FORMAT: &str = "specula.trace.v1";

/// Residual error summary returned by [`HarmonicProfile::fit_polar`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FitError {
    /// Root-mean-square error in normalized box units (multiply by box radius for metres).
    pub rms: f64,
    /// Worst-case absolute deviation in normalized box units.
    pub max_abs: f64,
    /// Fraction of signal variance captured by the retained harmonics (`0.0..=1.0`).
    pub energy_ratio: f64,
}

/// Truncated Fourier polar cross-section profile `rho(theta)`.
///
/// - When `symmetric == true`, `b` is empty (`b_k == 0` for all `k`), guaranteeing exact bilateral
///   mirror symmetry `rho(theta) == rho(-theta)`.
/// - When `symmetric == false`, `a.len() == b.len() == order`.
#[derive(Clone, Debug, PartialEq)]
pub struct HarmonicProfile {
    /// Constant term `a_0` (`1.0` for a pure ellipse).
    pub a0: f64,
    /// Cosine harmonics `a_1 ..= a_K`.
    pub a: Vec<f64>,
    /// Sine harmonics `b_1 ..= b_K` (empty when bilaterally symmetric).
    pub b: Vec<f64>,
    /// Bilateral symmetry flag (`rho(theta) == rho(-theta)`).
    pub symmetric: bool,
}

impl Default for HarmonicProfile {
    fn default() -> Self {
        Self::unit()
    }
}

impl HarmonicProfile {
    /// Identity profile: `rho(theta) = 1.0` for all angles (pure ellipse/superellipse).
    pub fn unit() -> Self {
        Self { a0: 1.0, a: Vec::new(), b: Vec::new(), symmetric: true }
    }

    /// Constructs a bilaterally symmetric profile from `[a_0, a_1, ..., a_K]`.
    pub fn from_symmetric(coeffs: &[f64]) -> Result<Self, String> {
        if coeffs.is_empty() {
            return Ok(Self::unit());
        }
        let order = coeffs.len() - 1;
        if order > MAX_HARMONICS {
            return Err(format!("harmonic order {order} exceeds max {MAX_HARMONICS}"));
        }
        if coeffs.iter().any(|x| !x.is_finite()) {
            return Err("harmonic coefficients must be finite".to_owned());
        }
        Ok(Self { a0: coeffs[0], a: coeffs[1..].to_vec(), b: Vec::new(), symmetric: true })
    }

    /// Constructs a full (possibly asymmetric) profile from `[a_0, a_1, b_1, ..., a_K, b_K]`.
    pub fn from_interleaved(coeffs: &[f64]) -> Result<Self, String> {
        if coeffs.is_empty() {
            return Ok(Self::unit());
        }
        if !(coeffs.len() - 1).is_multiple_of(2) {
            return Err(format!(
                "interleaved full harmonics must have 1 + 2*K entries, got {}",
                coeffs.len()
            ));
        }
        let order = (coeffs.len() - 1) / 2;
        if order > MAX_HARMONICS {
            return Err(format!("harmonic order {order} exceeds max {MAX_HARMONICS}"));
        }
        if coeffs.iter().any(|x| !x.is_finite()) {
            return Err("harmonic coefficients must be finite".to_owned());
        }
        let mut a = Vec::with_capacity(order);
        let mut b = Vec::with_capacity(order);
        for k in 0..order {
            a.push(coeffs[1 + 2 * k]);
            b.push(coeffs[2 + 2 * k]);
        }
        Ok(Self { a0: coeffs[0], a, b, symmetric: false })
    }

    /// Harmonic order `K`.
    pub fn order(&self) -> usize {
        self.a.len()
    }

    /// Packs coefficients into a compact vector:
    /// - Symmetric: `[a_0, a_1, ..., a_K]`
    /// - Full: `[a_0, a_1, b_1, ..., a_K, b_K]`
    pub fn to_compact_vec(&self) -> Vec<f64> {
        if self.symmetric {
            let mut out = Vec::with_capacity(1 + self.a.len());
            out.push(self.a0);
            out.extend_from_slice(&self.a);
            out
        } else {
            let mut out = Vec::with_capacity(1 + 2 * self.a.len());
            out.push(self.a0);
            for k in 0..self.a.len() {
                out.push(self.a[k]);
                out.push(self.b.get(k).copied().unwrap_or(0.0));
            }
            out
        }
    }

    /// Evaluates raw `rho(theta)` at angle `theta` (radians) using angle-addition recurrence so
    /// only a single deterministic `dmath::sin_cos_f64` call is needed regardless of order `K`.
    pub fn eval(&self, theta: f64) -> f64 {
        let mut sum = self.a0;
        if self.a.is_empty() {
            return sum;
        }
        let (s1, c1) = dmath::sin_cos_f64(theta);
        let (mut ck, mut sk) = (c1, s1);
        for k in 0..self.a.len() {
            sum += self.a[k] * ck;
            if !self.symmetric {
                if let Some(&bk) = self.b.get(k) {
                    sum += bk * sk;
                }
            }
            if k + 1 < self.a.len() {
                let next_c = ck * c1 - sk * s1;
                let next_s = sk * c1 + ck * s1;
                ck = next_c;
                sk = next_s;
            }
        }
        sum
    }

    /// Evaluates `rho(theta)` clamped to `[RHO_MIN, RHO_MAX]` for safe mesh generation.
    pub fn eval_clamped(&self, theta: f64) -> f64 {
        self.eval(theta).clamp(RHO_MIN, RHO_MAX)
    }

    /// Exact analytical angular derivative `d(rho)/d(theta)` at angle `theta` (radians).
    pub fn eval_deriv(&self, theta: f64) -> f64 {
        if self.a.is_empty() {
            return 0.0;
        }
        let (s1, c1) = dmath::sin_cos_f64(theta);
        let (mut ck, mut sk) = (c1, s1);
        let mut sum = 0.0;
        for k in 0..self.a.len() {
            let kf = (k + 1) as f64;
            let bk = if self.symmetric { 0.0 } else { self.b.get(k).copied().unwrap_or(0.0) };
            sum += kf * (-self.a[k] * sk + bk * ck);
            if k + 1 < self.a.len() {
                let next_c = ck * c1 - sk * s1;
                let next_s = sk * c1 + ck * s1;
                ck = next_c;
                sk = next_s;
            }
        }
        sum
    }

    /// Fits an order-`order` Fourier [`HarmonicProfile`] to `rho` sampled uniformly over `[0, 2*pi)`
    /// (`theta_j = j * 2*pi / N`). Returns the profile and exact reconstruction [`FitError`].
    pub fn fit_polar(rho: &[f64], order: usize, symmetric: bool) -> (Self, FitError) {
        let n = rho.len();
        if n == 0 {
            return (Self::unit(), FitError::default());
        }
        let k_max = order.min(MAX_HARMONICS).min(n / 2);
        let inv_n = 1.0 / (n as f64);

        let mut samples = Vec::with_capacity(n);
        if symmetric {
            for j in 0..n {
                let opp = (n - j) % n;
                samples.push(0.5 * (rho[j] + rho[opp]));
            }
        } else {
            samples.extend_from_slice(rho);
        }

        let a0 = samples.iter().copied().sum::<f64>() * inv_n;
        let mut a = vec![0.0; k_max];
        let mut b = if symmetric { Vec::new() } else { vec![0.0; k_max] };

        for (j, &r) in samples.iter().enumerate() {
            let th = TAU * (j as f64) * inv_n;
            let (s1, c1) = dmath::sin_cos_f64(th);
            let (mut ck, mut sk) = (c1, s1);
            for k in 0..k_max {
                a[k] += r * ck;
                if !symmetric {
                    b[k] += r * sk;
                }
                if k + 1 < k_max {
                    let next_c = ck * c1 - sk * s1;
                    let next_s = sk * c1 + ck * s1;
                    ck = next_c;
                    sk = next_s;
                }
            }
        }
        let scale = 2.0 * inv_n;
        for ak in &mut a {
            *ak *= scale;
        }
        for bk in &mut b {
            *bk *= scale;
        }

        let prof = Self { a0, a, b, symmetric };
        let mut sq_err = 0.0;
        let mut max_abs = 0.0f64;
        let mut total_var = 0.0;
        for (j, &r) in rho.iter().enumerate() {
            let th = TAU * (j as f64) * inv_n;
            let pred = prof.eval(th);
            let err = (pred - r).abs();
            sq_err += err * err;
            max_abs = max_abs.max(err);
            let dv = r - a0;
            total_var += dv * dv;
        }
        let rms = (sq_err * inv_n).sqrt();
        let energy_ratio = if total_var <= 1e-18 {
            1.0
        } else {
            (1.0 - sq_err / total_var).clamp(0.0, 1.0)
        };
        (prof, FitError { rms, max_abs, energy_ratio })
    }

    /// Linearly blends two profiles in Fourier coefficient space (`t = 0` -> `self`, `t = 1` -> `other`).
    pub fn blend(&self, other: &Self, t: f64) -> Self {
        let s = 1.0 - t;
        let order = self.a.len().max(other.a.len());
        let symmetric = self.symmetric && other.symmetric;
        let a0 = s * self.a0 + t * other.a0;
        let mut a = Vec::with_capacity(order);
        let mut b = if symmetric { Vec::new() } else { Vec::with_capacity(order) };
        for k in 0..order {
            let ak = s * self.a.get(k).copied().unwrap_or(0.0)
                + t * other.a.get(k).copied().unwrap_or(0.0);
            a.push(ak);
            if !symmetric {
                let bk0 = if self.symmetric { 0.0 } else { self.b.get(k).copied().unwrap_or(0.0) };
                let bk1 = if other.symmetric { 0.0 } else { other.b.get(k).copied().unwrap_or(0.0) };
                b.push(s * bk0 + t * bk1);
            }
        }
        Self { a0, a, b, symmetric }
    }

    /// Serializes to compact JSON.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("symmetric", Json::from(self.symmetric)),
            ("coeffs", Json::arr(self.to_compact_vec().into_iter().map(Json::from))),
        ])
    }

    /// Deserializes from JSON (accepts either `{ "symmetric", "coeffs" }` or a plain array).
    pub fn from_json(j: &Json, default_symmetric: bool) -> Result<Self, String> {
        if let Some(arr) = j.as_array() {
            let vals = parse_f64_array(arr)?;
            return if default_symmetric {
                Self::from_symmetric(&vals)
            } else {
                Self::from_interleaved(&vals)
            };
        }
        let symmetric = j.get("symmetric").and_then(Json::as_bool).unwrap_or(default_symmetric);
        let arr = j
            .get("coeffs")
            .and_then(Json::as_array)
            .ok_or_else(|| "harmonic profile missing 'coeffs' array".to_owned())?;
        let vals = parse_f64_array(arr)?;
        if symmetric { Self::from_symmetric(&vals) } else { Self::from_interleaved(&vals) }
    }
}

fn parse_f64_array(arr: &[Json]) -> Result<Vec<f64>, String> {
    let mut vals = Vec::with_capacity(arr.len());
    for v in arr {
        let Some(x) = v.as_f64() else {
            return Err("harmonic coefficient must be a number".to_owned());
        };
        if !x.is_finite() {
            return Err("harmonic coefficient must be finite".to_owned());
        }
        vals.push(x);
    }
    Ok(vals)
}
