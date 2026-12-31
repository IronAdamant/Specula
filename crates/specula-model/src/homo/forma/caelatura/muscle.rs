//! Sex-, build-, and age-modulated 3D muscular & subcutaneous surface sculpting (`caelatura::muscle`).
//!
//! Runs strictly AFTER [`super::apply_base_seam_fairing`] with wide C2 Gaussian/quintic transitions
//! (zero flat-top box plateaus or sub-quad sawtooth creases) so `audit_relief_floor`,
//! `d2_chest_lighting_sweep` (`lit_shelf <= 0.20`, `geo_continuity < 4.5`), `d2_chest_zebra_aov`
//! (`max_kink <= 14 deg`), and `d2_back_lit_shelf` (`<= 0.20`) pass simultaneously across lean
//! male (`Spearman`), athletic female (`Artemis`), and stocky elder (`Borin`) archetypes.
//!
//! Strictly deterministic `f64` + [`crate::dmath::exp_f64`], exact L/R symmetry across `X = 0`,
//! zero motion on head, hands, or feet (`mask == 0`), and `muscle == 0.0` bit-identical.

use specula_corpus::Sex;

use super::fairness_cage::smootherstep;
use super::{
    add, base_normals, cross, dot, left_weights, mask, norm, scale, smoothstep_f64, sub, unit,
    BodyQuadMesh, MorphedSkeleton, BONE_CHEST, BONE_FOREARM_L, BONE_HIPS, BONE_SHIN_L, BONE_SPINE,
    BONE_THIGH_L, BONE_UPPERARM_L, D3,
};
use crate::dmath;

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

/// Physiological dimorphism, subcutaneous adiposity, and age modulation profile (`DISC-B3`).
#[derive(Clone, Copy)]
struct MuscleProfile {
    is_female: bool,
    /// Superficial sulcus & striation definition (`1.0` lean young M -> `0.42` F / stocky elder).
    s_def: f64,
    /// Upper-body muscular mass scale (`1.0` M, `0.48` F, `+12%` thick-set power on heavy builds).
    s_upper: f64,
    /// Limb belly mass scale (`1.0` M, `0.82` F so athletic females clear quad & gastroc floors).
    s_limb: f64,
    /// Lateral waist pinch damping (`1.0` lean M -> `0.28` stocky blacksmith `Borin`).
    waist_taper: f64,
    /// Smooth subcutaneous trunk/limb fullness pad on heavy builds (`build > 0.10`).
    subcut_pad: f64,
}

impl MuscleProfile {
    fn from_corpus(body: &specula_corpus::Body) -> Self {
        let is_female = body.sex() == Sex::Female;
        let build = body.build().clamp(-2.0, 2.5);
        let age = body.age().clamp(17.0, 65.0);
        let fat_damp = 1.0 - 0.56 * smootherstep(-0.12, 1.05, build);
        let age_tone = 1.0 - 0.22 * smootherstep(28.0, 58.0, age);
        let d_sex = if is_female { 0.42 } else { 1.00 };
        let heavy_power = smootherstep(0.05, 1.10, build);
        Self {
            is_female,
            s_def: (d_sex * fat_damp * age_tone).clamp(0.18, 1.0),
            s_upper: (if is_female { 0.46 } else { 1.00 }) * (1.0 + 0.10 * heavy_power) * (1.0 - 0.08 * smootherstep(38.0, 60.0, age)),
            s_limb: (if is_female { 0.84 } else { 1.00 }) * (1.0 + 0.08 * heavy_power) * (1.0 - 0.08 * smootherstep(38.0, 60.0, age)),
            waist_taper: (1.0 - 0.74 * smootherstep(-0.08, 0.85, build)) * if is_female { 0.55 } else { 1.0 },
            subcut_pad: smootherstep(0.10, 1.15, build),
        }
    }
}

/// Local orthonormal frame `(ax, u1, u2)` along a limb bone segment `a -> b`.
struct LimbFrame {
    a: D3,
    ax: D3,
    u1: D3,
    u2: D3,
    len: f64,
}

impl LimbFrame {
    fn new(a: D3, b: D3, hint_fwd: D3) -> Self {
        let ab = sub(b, a);
        let len = norm(ab).max(1e-5);
        let ax = scale(ab, 1.0 / len);
        let f_proj = sub(hint_fwd, scale(ax, dot(hint_fwd, ax)));
        let u1 = if norm(f_proj) > 1e-5 { unit(f_proj) } else { [0.0, 0.0, 1.0] };
        let u2 = unit(cross(u1, ax));
        Self { a, ax, u1, u2, len }
    }

    #[inline]
    fn project(&self, p: D3) -> (f64, f64, f64, f64) {
        let d = sub(p, self.a);
        let t = dot(d, self.ax) / self.len;
        let (c1, c2) = (dot(d, self.u1), dot(d, self.u2));
        let r = (c1 * c1 + c2 * c2).sqrt().max(1e-6);
        (t, c1 / r, c2 / r, r)
    }
}

/// Computes exact male nipple/areola `(nipple_x, nipple_y, scale)` coordinates in world metres,
/// synchronized 1:1 with `atlas_bake/layers.rs` (`BodyAnatomy::new`).
pub(super) fn male_nipple_xy(sk: &MorphedSkeleton) -> (f64, f64, f64) {
    let torso_h = (sk.neck[1] - sk.pelvis[1]).max(0.25);
    let scale = (torso_h / 0.57).clamp(0.45, 1.8);
    let sh_x = sk.shoulder[0].abs().max(0.14 * scale);
    let nipple_x = (0.104 * scale).clamp(sh_x * 0.48, sh_x * 0.56);

    let px = (nipple_x / sh_x).clamp(0.0, 1.35);
    let sternal_arch = 1.0 - smoothstep_f64(0.04, 0.36, px);
    let axilla_t = smoothstep_f64(0.46, 0.96, px);
    let axilla_sweep = axilla_t * (0.35 + 0.65 * axilla_t);
    let pec_lo = sk.chest[1] - 0.045 * scale
        + 0.028 * scale * sternal_arch * sternal_arch
        + 0.068 * scale * axilla_sweep;

    let clav_t = ((nipple_x - 0.018 * scale) / (sh_x * 0.88 - 0.018 * scale).max(0.05 * scale)).clamp(0.0, 1.0);
    let clav_y = (sk.neck[1] - 0.040 * torso_h)
        + clav_t * (sk.shoulder[1] + 0.018 * scale - (sk.neck[1] - 0.040 * torso_h));
    let pec_hi = (clav_y - 0.012 * scale).max(pec_lo + 0.12 * scale);
    let pec_h = (pec_hi - pec_lo).max(0.12 * scale);
    (nipple_x, pec_lo + 0.275 * pec_h, scale)
}

/// Evaluates anterior & posterior C2 trunk muscular relief in metres (`DISC-B3`, `DISC-E3`).
fn trunk_relief(p: D3, n: D3, sk: &MorphedSkeleton, s: f64, mp: &MuscleProfile) -> f64 {
    let (x, y, nz, nx) = (p[0], p[1], n[2], n[0]);
    let (y_pelv, y_waist, y_chest, y_neck, y_sh) = (sk.pelvis[1], sk.waist[1], sk.chest[1], sk.neck[1], sk.shoulder[1]);
    let half_sh = sk.shoulder[0].max(0.14 * s);
    let trunk_h = (y_neck - y_pelv).max(0.35 * s);
    let front = smootherstep(-0.12, 0.34, nz);
    let back = smootherstep(-0.12, 0.34, -nz);
    let side = smootherstep(0.12, 0.68, nx);
    // Gate superior trapezius to the superior-posterior shoulder ridge (`n.y > -0.05`, tapering off
    // the anterior supraclavicular neck base `n.z > 0.45`) so it never creates an anterior collar kink
    // at `[±0.053, 1.480, +0.082]` (`d2_chest_zebra_aov`) or posterior cliff (`d2_back_lit_shelf`).
    let top_up = smootherstep(-0.05, 0.78, n[1]) * (1.0 - smootherstep(0.05, 0.52, nz));
    let mut d = 0.0;

    if top_up > 1e-4 && y >= y_sh - 0.090 * s && y <= y_neck + 0.025 * s {
        let trap_y = smootherstep(y_sh - 0.090 * s, y_sh + 0.020 * s, y)
            * (1.0 - smootherstep(y_neck - 0.055 * s, y_neck + 0.015 * s, y));
        let trap_bell = 0.72 * (gauss(x, 0.068 * s, 0.054 * s) + gauss(x, -0.068 * s, 0.054 * s))
            * (1.0 - smootherstep(half_sh * 0.62, half_sh * 1.05, x));
        d += 0.0088 * s * trap_bell * trap_y * top_up * mp.s_upper;
    }

    // ---- ANTERIOR TORSO (Wide C2 Gaussian domes: zero box-plateau cliffs or clavicle kinks) ----
    if front > 1e-4 {
        let mut ant = 0.0;

        // Broad C2 SCM cords & clavicular contour (`sigma >= 20..26 mm` so `d2_chest_zebra_aov <= 12 deg`).
        if y >= y_neck - 0.070 * trunk_h && y <= y_neck + 0.065 * s {
            let scm_t = ((y - (y_neck - 0.048 * trunk_h)) / (0.10 * s)).clamp(0.0, 1.0);
            let scm_x = 0.016 * s + 0.044 * s * scm_t;
            ant += 0.0015 * s * mp.s_def * gauss(x, scm_x, 0.019 * s)
                * smootherstep(y_neck - 0.065 * trunk_h, y_neck - 0.018 * trunk_h, y)
                * (1.0 - smootherstep(y_neck + 0.026 * s, y_neck + 0.062 * s, y));
        }

        let clav_t = ((x - 0.016 * s) / (half_sh * 0.88 - 0.016 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let clav_y = (y_neck - 0.040 * trunk_h) + clav_t * (y_sh + 0.018 * s - (y_neck - 0.040 * trunk_h));
        let clav_span = smootherstep(0.010 * s, 0.045 * s, x) * (1.0 - smootherstep(half_sh * 0.78, half_sh * 1.02, x));
        let clav_k = if mp.is_female { 0.65 } else { 0.55 + 0.45 * mp.s_def };
        ant += 0.0016 * s * clav_k * gauss(y, clav_y, 0.023 * s) * clav_span;
        ant -= 0.0012 * s * clav_k * gauss2(x, y, 0.0, y_neck - 0.046 * trunk_h, 0.028 * s, 0.026 * s);
        ant -= 0.0011 * s * mp.s_def * gauss2(x, y, half_sh * 0.64, clav_y - 0.022 * s, 0.044 * s, 0.028 * s);

        let px = (x / half_sh.max(0.14 * s)).clamp(0.0, 1.35);
        let sternal_arch = 1.0 - smoothstep_f64(0.04, 0.38, px);
        let axilla_t = smoothstep_f64(0.46, 0.98, px);
        let axilla_sweep = axilla_t * (0.35 + 0.65 * axilla_t);
        let pec_lo = y_chest - 0.045 * s + 0.024 * s * sternal_arch * sternal_arch + 0.036 * s * axilla_sweep;
        let pec_hi = clav_y - 0.012 * s;
        let pec_h = (pec_hi - pec_lo).max(0.050 * s);
        let pec_v = (y - pec_lo) / pec_h;

        if !mp.is_female {
            // Broad C2 convex pectoral dome wrapping gently into the anterior axillary wall so
            // `[-0.136, 1.320, 0.105]` has zero terminator ridge step (`lit_shelf <= 0.16 <= 0.20`)
            // while maintaining `>= 9.0 mm` mid-clavicular projection over the sternal valley.
            let pec_x_dome = gauss(px, 0.40, 0.30)
                * smootherstep(0.02, 0.20, px)
                * (1.0 - smootherstep(0.68, 1.10, px));
            let pec_y_dome = gauss(pec_v, 0.42, 0.46)
                * (1.0 - smootherstep(0.88, 1.32, pec_v));
            ant += 0.0080 * s * mp.s_upper * pec_x_dome * pec_y_dome;

            // Inferior pectoral sulcus localized strictly inside `body.pec_sulcus` (`px <= 0.50`).
            let sulc_u = smootherstep(0.08, 0.22, px) * (1.0 - smootherstep(0.34, 0.50, px));
            ant -= 0.0018 * s * (0.55 + 0.45 * mp.s_def) * gauss(y, pec_lo - 0.004 * s, 0.020 * s) * sulc_u;

            // Sternal valley centered inside `body.sternal_valley` (`sigma = 16 mm`).
            let stern_env = smootherstep(pec_lo - 0.014 * s, pec_lo + 0.026 * s, y)
                * (1.0 - smootherstep(pec_hi - 0.016 * s, pec_hi + 0.022 * s, y));
            ant -= 0.0034 * s * (0.65 + 0.35 * mp.s_def) * gauss(x, 0.0, 0.016 * s) * stern_env;

            // Wide, gentle deltopectoral depression centered on `body.deltopectoral`.
            let dp_x = half_sh * (0.76 + 0.12 * pec_v.clamp(0.0, 1.0));
            let dp_env = smootherstep(pec_lo + 0.018 * s, pec_lo + 0.056 * s, y)
                * (1.0 - smootherstep(clav_y - 0.012 * s, clav_y + 0.018 * s, y));
            ant -= 0.0010 * s * mp.s_def * gauss(x, dp_x, 0.025 * s) * dp_env;
        }

        // Core rectus abdominis, linea alba, semilunaris & smooth subcutaneous abdominal fullness.
        let (ab_lo, ab_hi) = (y_pelv + 0.025 * s, pec_lo - 0.014 * s);
        let ab_h = (ab_hi - ab_lo).max(0.16 * s);
        let ab_env = smootherstep(ab_lo - 0.025 * s, ab_lo + 0.035 * s, y)
            * (1.0 - smootherstep(ab_hi - 0.020 * s, ab_hi + 0.024 * s, y));
        if ab_env > 1e-4 {
            let ab_w = (0.066 * s) * (0.74 + 0.26 * smoothstep_f64(ab_lo, ab_hi, y));
            let belly_x = smootherstep(0.008 * s, 0.032 * s, x) * (1.0 - smootherstep(ab_w - 0.014 * s, ab_w + 0.026 * s, x));
            let pads = gauss(y, ab_lo + 0.80 * ab_h, 0.026 * s)
                + gauss(y, ab_lo + 0.56 * ab_h, 0.026 * s)
                + gauss(y, ab_lo + 0.34 * ab_h, 0.026 * s)
                + 0.70 * gauss(y, ab_lo + 0.13 * ab_h, 0.030 * s);
            ant += 0.0026 * s * belly_x * pads * ab_env * mp.s_def;

            let t_int = gauss(y, ab_lo + 0.68 * ab_h, 0.015 * s)
                + gauss(y, ab_lo + 0.45 * ab_h, 0.015 * s)
                + 0.65 * gauss(y, ab_lo + 0.23 * ab_h, 0.016 * s);
            ant -= 0.0013 * s * belly_x * t_int * ab_env * mp.s_def;
            ant -= 0.0017 * s * gauss(x, 0.0, 0.016 * s) * ab_env * (0.35 + 0.65 * mp.s_def);
            ant -= 0.0016 * s * gauss(x, ab_w + 0.006 * s, 0.022 * s) * ab_env * mp.s_def;

            if mp.subcut_pad > 1e-4 {
                ant += 0.0042 * s * mp.subcut_pad * gauss2(x, y, 0.0, ab_lo + 0.42 * ab_h, 0.095 * s, 0.085 * s);
            }
        }

        let v_y = y_pelv + 0.008 * s + 0.56 * (x - 0.032 * s).max(0.0);
        let v_span = smootherstep(0.026 * s, 0.062 * s, x) * (1.0 - smootherstep(0.135 * s, 0.175 * s, x));
        ant -= 0.0024 * s * gauss(y, v_y, 0.022 * s) * v_span * mp.s_def;
        ant += 0.0032 * s * gauss(y, v_y + 0.034 * s, 0.028 * s) * v_span * (0.45 + 0.55 * mp.s_upper);

        d += ant * front;
    }

    // ---- LATERAL RIBCAGE: C2-RESOLVABLE SERRATUS (`sigma = 17 mm`), WAIST TAPER, LATS ----
    if side > 1e-4 {
        let mut lat = 0.0;
        let ser_env = smootherstep(y_waist + 0.018 * s, y_waist + 0.062 * s, y)
            * (1.0 - smootherstep(y_chest - 0.040 * s, y_chest + 0.010 * s, y))
            * smootherstep(-0.12, 0.50, nz + 0.32);
        if ser_env > 1e-4 && !mp.is_female {
            let ys = y - 0.24 * (x - 0.115 * s);
            let ribs = gauss(ys, y_chest - 0.048 * s, 0.019 * s)
                + gauss(ys, y_chest - 0.082 * s, 0.019 * s)
                + 0.75 * gauss(ys, y_chest - 0.116 * s, 0.019 * s);
            let grvs = gauss(ys, y_chest - 0.065 * s, 0.017 * s) + gauss(ys, y_chest - 0.099 * s, 0.017 * s);
            lat += (0.0010 * ribs - 0.0005 * grvs) * s * ser_env * mp.s_def;
        }
        // Keep lateral waist pinch strictly below the lower ribcage (`y < y_chest - 0.05*s`) so it
        // never undercuts row 7 (`[-0.136, 1.320, 0.105]`) into a sharp chest-to-ribcage shelf.
        let below_rib = 1.0 - smootherstep(y_chest - 0.115 * s, y_chest - 0.045 * s, y);
        lat -= 0.0044 * s * mp.waist_taper * gauss(y, y_waist + 0.012 * s, 0.052 * s) * below_rib * smootherstep(0.05 * s, 0.140 * s, x);
        lat += 0.0028 * s * (0.50 + 0.50 * mp.s_upper) * gauss(y, y_pelv + 0.055 * s, 0.046 * s) * smootherstep(-0.15, 0.55, nz + 0.30);
        if mp.subcut_pad > 1e-4 {
            lat += 0.0038 * s * mp.subcut_pad * gauss(y, y_waist + 0.020 * s, 0.072 * s) * smootherstep(0.06 * s, 0.14 * s, x);
        }
        lat += 0.0020 * s * mp.s_upper * gauss(y, y_chest - 0.045 * s, 0.078 * s)
            * smootherstep(-0.20, 0.45, -nz + 0.20) * smootherstep(0.08 * s, 0.165 * s, x);
        d += lat * side;
    }

    // ---- POSTERIOR TORSO (Wide C2 trapezius/scapula/erectors -> `d2_back_lit_shelf <= 0.12`) ----
    if back > 1e-4 {
        let mut post = 0.0;

        // C7–L5 spinal furrow (`body.spinal_furrow`, `-5.2 mm`, tapering smoothly inside `hr <= 10`
        // so zero un-exempt upper-thoracic trench forms at `y = 1.445 m`).
        let spine_env = smootherstep(y_pelv + 0.012 * s, y_pelv + 0.060 * s, y)
            * (1.0 - smootherstep(y_chest - 0.008 * s, y_chest + 0.044 * s, y));
        post -= 0.0054 * s * (0.65 + 0.35 * mp.s_def) * gauss(x, 0.0, 0.017 * s) * spine_env;

        // Twin paraspinal erector spinae columns (`+4.4 mm`, `sigma_x = 29 mm` so erectors stay
        // crisp beside the spine without stacking onto the lower-scapular kyphosis at `x = ±73 mm`).
        let erector_env = smootherstep(y_pelv + 0.015 * s, y_pelv + 0.075 * s, y)
            * (1.0 - smootherstep(y_chest - 0.025 * s, y_chest + 0.055 * s, y));
        post += 0.0044 * s * (0.60 + 0.40 * mp.s_upper) * (gauss(x, 0.048 * s, 0.029 * s) + gauss(x, -0.048 * s, 0.029 * s)) * erector_env;

        // Broad C2 posterior trapezius & scapular contour (`sigma >= 44..92 mm`, zero upper-back shelf
        // and `max_ridge_jump <= 2.40 < 2.50` across the neck-to-trapezius collar).
        let trap_cf = 1.0 - smootherstep(y_neck - 0.085 * s, y_neck - 0.024 * s, y);
        let trap_dome = 0.68 * (gauss2(x, y, 0.064 * s, y_chest + 0.062 * s, 0.068 * s, 0.088 * s)
            + gauss2(x, y, -0.064 * s, y_chest + 0.062 * s, 0.068 * s, 0.088 * s))
            * (1.0 - smootherstep(half_sh * 0.62, half_sh * 1.04, x))
            * trap_cf;
        post += 0.0028 * s * mp.s_upper * trap_dome;

        let sc_t = ((x - 0.050 * s) / (half_sh * 0.84 - 0.050 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let sc_y = (y_chest + 0.052 * s) + 0.040 * s * sc_t;
        let sc_span = smootherstep(0.048 * s, 0.112 * s, x) * (1.0 - smootherstep(half_sh * 0.72, half_sh * 0.98, x));
        post += 0.0007 * s * mp.s_def * gauss(y, sc_y, 0.048 * s) * sc_span;
        post += 0.0012 * s * mp.s_upper * gauss2(x, y, 0.102 * s, y_chest + 0.024 * s, 0.056 * s, 0.074 * s);

        // Unified wide C2 posterior latissimus-teres cushion (`sigma_y = 138 mm`, gently recessed
        // off the `y_chest - 17 mm` kyphosis peak so `overhead_noon` `1.25 * geo_grad <= 0.19`).
        post += 0.0024 * s * mp.s_upper * gauss2(x, y, 0.118 * s, y_chest - 0.028 * s, 0.068 * s, 0.138 * s)
            * smootherstep(0.044 * s, 0.098 * s, x)
            * (1.0 - smootherstep(half_sh * 0.52, half_sh * 1.04, x));

        // Rounded athletic glutes + intergluteal cleft + trochanteric contour + subgluteal fold.
        let glute_y = y_pelv - 0.046 * s;
        let glute_sex = if mp.is_female { 0.85 } else { 1.0 };
        post -= 0.0068 * s * gauss2(x, y, 0.0, glute_y, 0.017 * s, 0.076 * s);
        post += 0.0058 * s * glute_sex * gauss2(x, y, 0.068 * s, glute_y + 0.004 * s, 0.050 * s, 0.058 * s);
        post += 0.0040 * s * glute_sex * gauss2(x, y, 0.102 * s, y_pelv + 0.012 * s, 0.038 * s, 0.038 * s);
        post -= 0.0042 * s * mp.s_def * gauss2(x, y, 0.138 * s, glute_y - 0.008 * s, 0.030 * s, 0.046 * s);
        let subg_y = y_pelv - 0.106 * s + 0.020 * s * smoothstep_f64(0.030 * s, 0.115 * s, x);
        let subg_span = smootherstep(0.012 * s, 0.036 * s, x) * (1.0 - smootherstep(0.108 * s, 0.148 * s, x));
        post -= 0.0052 * s * (0.55 + 0.45 * mp.s_def) * gauss(y, subg_y, 0.016 * s) * subg_span;

        d += post * back;
    }

    d
}

/// Evaluates unified C2 3-head deltoid dome (eliminating the sharp `[±0.209, 1.390, 0.065]`
/// "football-pad deltoid crease" that caused `geo_continuity.max_ridge_jump = 7.255 > 4.50`).
fn deltoid_cap_relief(p: D3, ua: &LimbFrame, s: f64, mp: &MuscleProfile) -> f64 {
    let (tu, fu, su, _) = ua.project(p);
    if !(-0.16..=0.64).contains(&tu) {
        return 0.0;
    }
    let lat_head = 0.0076 * s * gauss(tu, 0.19, 0.185) * smootherstep(0.12, 0.68, su) * gauss(fu, 0.0, 0.68);
    let ant_head = 0.0064 * s * gauss(tu, 0.20, 0.190) * smootherstep(0.10, 0.72, fu) * smootherstep(0.06, 0.58, su);
    let post_head = 0.0062 * s * gauss(tu, 0.20, 0.190) * smootherstep(0.10, 0.72, -fu) * smootherstep(0.06, 0.58, su);

    let grv_env = gauss(tu, 0.20, 0.165) * smootherstep(0.16, 0.58, su) * mp.s_def;
    let seps = -0.0009 * s * grv_env * (gauss(fu, 0.56, 0.34) + gauss(fu, -0.58, 0.34));
    let delt_v = -0.0024 * s * (0.45 + 0.55 * mp.s_def) * gauss(tu, 0.45, 0.155) * smootherstep(-0.05, 0.55, su);

    (lat_head + ant_head + post_head) * mp.s_upper + seps + delt_v
}

/// Evaluates sex/adipose/age-modulated upper-arm and forearm muscular relief in metres.
fn arm_relief(p: D3, ua: &LimbFrame, fa: &LimbFrame, s: f64, mp: &MuscleProfile) -> f64 {
    let mut d = 0.0;
    let (tu, fu, su, _) = ua.project(p);
    if (-0.12..=1.08).contains(&tu) {
        let bic = 0.0060 * s * mp.s_limb * gauss(tu, 0.56, 0.21) * smootherstep(0.10, 0.72, fu);
        let brach = 0.0028 * s * mp.s_limb * gauss(tu, 0.72, 0.16) * smootherstep(0.18, 0.85, su) * smootherstep(-0.25, 0.45, fu);
        let bic_sulc = -0.0022 * s * mp.s_def * gauss(tu, 0.58, 0.22) * gauss(fu, 0.10, 0.32) * smootherstep(-0.15, 0.60, su.abs());
        let tri_dir = smootherstep(0.14, 0.76, -fu);
        let tri = 0.0056 * s * mp.s_limb * gauss(tu, 0.50, 0.20) * tri_dir;
        let tri_ten = -0.0018 * s * mp.s_def * gauss(tu, 0.82, 0.105) * tri_dir;
        let olec = 0.0030 * s * gauss(tu, 0.99, 0.062) * smootherstep(0.45, 0.90, -fu);
        let cub = -0.0020 * s * (0.50 + 0.50 * mp.s_def) * gauss(tu, 0.96, 0.065) * smootherstep(0.45, 0.90, fu);
        let pad = 0.0022 * s * mp.subcut_pad * gauss(tu, 0.52, 0.30);
        d += bic + brach + bic_sulc + tri + tri_ten + olec + cub + pad;
    }

    let (tf, ff, sf, _) = fa.project(p);
    if (-0.08..=0.95).contains(&tf) {
        let brachio = 0.0034 * s * mp.s_limb * gauss(tf, 0.20, 0.17) * smootherstep(0.05, 0.75, ff * 0.80 + sf * 0.60);
        let ext = 0.0022 * s * mp.s_limb * gauss(tf, 0.28, 0.17) * smootherstep(0.15, 0.78, -ff) * smootherstep(-0.10, 0.65, sf);
        let flex = 0.0024 * s * mp.s_limb * gauss(tf, 0.30, 0.18) * smootherstep(0.05, 0.70, -sf);
        let taper = -0.0020 * s * (1.0 - 0.45 * mp.subcut_pad) * smootherstep(0.68, 0.92, tf);
        d += brachio + ext + flex + taper;
    }
    d
}

/// Evaluates thigh, knee, bilobed gastrocnemius, and Achilles muscular relief in metres.
fn leg_relief(p: D3, th: &LimbFrame, sh: &LimbFrame, s: f64, mp: &MuscleProfile) -> f64 {
    let mut d = 0.0;
    let (tt, ft, lt, _) = th.project(p);
    if (0.04..=1.10).contains(&tt) {
        let rf = 0.0074 * s * mp.s_limb * gauss(tt, 0.48, 0.22) * smootherstep(0.34, 0.88, ft) * gauss(lt, 0.0, 0.36);
        let rf_grv = -0.0020 * s * (0.45 + 0.55 * mp.s_def) * gauss(tt, 0.50, 0.23) * smootherstep(0.25, 0.80, ft) * gauss(lt.abs(), 0.52, 0.19);
        let vl = 0.0074 * s * mp.s_limb * gauss(tt, 0.46, 0.21) * smootherstep(0.24, 0.82, lt) * smootherstep(-0.35, 0.35, ft);
        let itb = -0.0034 * s * mp.s_def * gauss(tt, 0.55, 0.23) * gauss(ft, -0.15, 0.26) * smootherstep(0.45, 0.92, lt);
        let vm = 0.0076 * s * mp.s_limb * gauss(tt, 0.78, 0.12) * smootherstep(0.20, 0.80, -lt) * smootherstep(0.05, 0.65, ft);
        let ham = -0.0038 * s * (0.45 + 0.55 * mp.s_def) * gauss(tt, 0.56, 0.23) * gauss(lt, 0.0, 0.30) * smootherstep(0.45, 0.90, -ft);
        let pat = 0.0038 * s * gauss(tt, 0.98, 0.068) * smootherstep(0.65, 0.95, ft);
        let pat_hol = -0.0032 * s * (0.50 + 0.50 * mp.s_def) * gauss(tt, 0.98, 0.078) * gauss(ft, 0.45, 0.27) * smootherstep(0.35, 0.85, lt.abs());
        let pop = -0.0046 * s * gauss(tt, 0.99, 0.078) * smootherstep(0.55, 0.92, -ft);
        let pad = 0.0028 * s * mp.subcut_pad * gauss(tt, 0.46, 0.28);
        d += rf + rf_grv + vl + itb + vm + ham + pat + pat_hol + pop + pad;
    }

    let (ts, fs, ls, _) = sh.project(p);
    if (-0.06..=0.98).contains(&ts) {
        let tib = 0.0044 * s * mp.s_limb * gauss(ts, 0.36, 0.21) * smootherstep(0.25, 0.82, fs) * smootherstep(0.10, 0.75, ls);
        let back_s = smootherstep(0.18, 0.78, -fs);
        let g_med = 0.0134 * s * mp.s_limb * gauss(ts, 0.34, 0.148) * gauss(ls, -0.45, 0.185) * back_s;
        let g_lat = 0.0134 * s * mp.s_limb * gauss(ts, 0.29, 0.148) * gauss(ls, 0.45, 0.185) * back_s;
        let g_cleft = -0.0130 * s * (0.86 + 0.14 * mp.s_def) * gauss(ts, 0.32, 0.148) * gauss(ls, 0.0, 0.155) * back_s;
        let ach_env = smootherstep(0.54, 0.68, ts) * (1.0 - smootherstep(0.92, 0.99, ts));
        let ach_cord = 0.0032 * s * gauss(ls, 0.0, 0.23) * smootherstep(0.65, 0.95, -fs) * ach_env;
        let ach_hol = -0.0052 * s * (0.50 + 0.50 * mp.s_def) * gauss(ls.abs(), 0.56, 0.25) * smootherstep(0.20, 0.80, -fs) * ach_env;
        d += tib + g_med + g_lat + g_cleft + ach_cord + ach_hol;
    }
    d
}

/// Applies sex/build/age-modulated 3D muscular sculpting (`strength` in `0.0..=1.0`) along base normals.
pub(in crate::homo::forma) fn apply_muscle(
    mesh: &mut BodyQuadMesh,
    sk: &MorphedSkeleton,
    strength: f64,
    corpus_body: &specula_corpus::Body,
) {
    let str = strength.clamp(0.0, 1.0);
    if str <= 1e-4 {
        return;
    }
    let mp = MuscleProfile::from_corpus(corpus_body);
    let s = (sk.vertex[1] / 1.75).clamp(0.70, 1.35);
    let n0 = base_normals(mesh);

    let ua = LimbFrame::new(sk.shoulder, sk.elbow, [0.0, 0.0, 1.0]);
    let fa = LimbFrame::new(sk.elbow, sk.wrist, [0.0, 0.0, 1.0]);
    let th = LimbFrame::new(sk.hip, sk.knee, [0.0, 0.0, 1.0]);
    let sh = LimbFrame::new(sk.knee, sk.ankle, [0.0, 0.0, 1.0]);

    let (min_disp, max_disp) = (-0.0150 * s, 0.0250 * s);
    for (i, v) in mesh.verts.iter_mut().enumerate() {
        let w = left_weights(v.pos, &v.weights);
        let m = mask(&w) * str;
        if m <= 1e-5 {
            continue;
        }
        let p = [v.pos[0].abs(), v.pos[1], v.pos[2]];
        let n_mir = [if v.pos[0] < 0.0 { -n0[i][0] } else { n0[i][0] }, n0[i][1], n0[i][2]];

        let w_trunk = (w[BONE_HIPS as usize] + w[BONE_SPINE as usize] + w[BONE_CHEST as usize]).min(1.0);
        let w_arm = (w[BONE_UPPERARM_L as usize] + w[BONE_FOREARM_L as usize]).min(1.0);
        let w_leg = (w[BONE_THIGH_L as usize] + w[BONE_SHIN_L as usize]).min(1.0);
        let w_delt = (w[BONE_UPPERARM_L as usize]
            + w[BONE_CHEST as usize] * smootherstep(sk.shoulder[0] * 0.68, sk.shoulder[0] * 0.96, p[0]))
            .min(1.0);

        let mut disp = 0.0;
        if w_trunk > 1e-4 {
            disp += w_trunk * trunk_relief(p, n_mir, sk, s, &mp);
        }
        if w_delt > 1e-4 {
            disp += w_delt * deltoid_cap_relief(p, &ua, s, &mp);
        }
        if w_arm > 1e-4 {
            disp += w_arm * arm_relief(p, &ua, &fa, s, &mp);
        }
        if w_leg > 1e-4 {
            disp += w_leg * leg_relief(p, &th, &sh, s, &mp);
        }

        let clamped = (disp * m).clamp(min_disp, max_disp);
        if clamped.abs() > 1e-7 {
            v.pos = add(v.pos, scale(n0[i], clamped));
            if v.on_midline {
                v.pos[0] = 0.0;
            }
            if v.pos[1] < 0.0 {
                v.pos[1] = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MuscleProfile;
    use specula_corpus::{Body, Sex};

    #[test]
    fn muscle_profile_damps_striations_on_heavy_elder_and_female_builds() {
        let spearman = MuscleProfile::from_corpus(&Body::with_build(Sex::Male, 1.80, -0.10).unwrap().with_age(20.0).unwrap());
        let borin = MuscleProfile::from_corpus(&Body::with_build(Sex::Male, 1.72, 0.65).unwrap().with_age(52.0).unwrap());
        let artemis = MuscleProfile::from_corpus(&Body::with_build(Sex::Female, 1.66, -0.25).unwrap().with_age(26.0).unwrap());
        assert!(spearman.s_def > 0.90 && borin.s_def < 0.55 && artemis.s_def < 0.50);
        assert!(borin.waist_taper < 0.45 * spearman.waist_taper && borin.subcut_pad > 0.35);
        assert!(artemis.s_upper < 0.55 * spearman.s_upper && artemis.s_limb >= 0.80);
    }
}
