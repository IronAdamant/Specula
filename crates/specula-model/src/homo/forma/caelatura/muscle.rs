//! Build 2 of the body relief (`caelatura`): true 3D deterministic muscular & skeletal surface
//! sculpting along base normals, scaled by `BodyStyleOverrides::muscle` (`0.0..=1.0`, default
//! `0.0`).
//!
//! Traced directly to the 20-year-old athletic male reference measurements:
//! - Anterior torso: clavicles, suprasternal notch, squared pectoralis major shelves, sternal and
//!   deltopectoral grooves, 6-pack rectus abdominis + linea alba + semilunaris, serratus sweeps,
//!   oblique shelf and iliac V-furrow.
//! - Posterior torso: C7-L5 spinal furrow, erector spinae columns, upper trapezius shelf,
//!   scapular ridges, latissimus dorsi V-flare, and gluteal/trochanteric planes.
//! - Limbs: deltoid cap + insertion V-groove, biceps belly, triceps horseshoe, brachioradialis
//!   forearm flare, rectus femoris, vastus lateralis/medialis teardrop, IT-band furrow, patella
//!   and peripatellar hollows, twin gastrocnemius heads, and narrow Achilles tendon with
//!   retro-malleolar hollows.
//!
//! Every displacement multiplies by [`super::mask`] (strictly `0` on head, hands, and feet),
//! mirrors across `X = 0` for exact L/R symmetry, keeps midline vertices on `X = 0`, and uses
//! deterministic `f64` + [`crate::dmath::exp_f64`] only.

use super::{
    add, base_normals, cross, dot, left_weights, mask, norm, scale, smoothstep_f64, sub, unit,
    BodyQuadMesh, MorphedSkeleton, BONE_CHEST, BONE_FOREARM_L, BONE_HIPS, BONE_SHIN_L, BONE_SPINE,
    BONE_THIGH_L, BONE_UPPERARM_L, D3,
};
use crate::dmath;

/// Deterministic 1D Gaussian bell `exp(-0.5 * ((x - c) / s)^2)`.
#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 {
        0.0
    } else {
        dmath::exp_f64(q)
    }
}

/// Deterministic 2D anisotropic Gaussian `exp(-0.5 * ((dx/sx)^2 + (dy/sy)^2))`.
#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 {
        0.0
    } else {
        dmath::exp_f64(q)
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
        // Right-handed `cross(u1, ax)`: points superior/lateral (+X/+Y) on the left arm and
        // lateral (+X) on the left leg (where `ax` points downward and `u1` points anterior +Z).
        let u2 = unit(cross(u1, ax));
        Self { a, ax, u1, u2, len }
    }

    /// Projects point `p` into `(t_along, d_u1, d_u2, radial_dist)` in metres (except `t_along` in `0..1`).
    #[inline]
    fn project(&self, p: D3) -> (f64, f64, f64, f64) {
        let d = sub(p, self.a);
        let along = dot(d, self.ax);
        let t = along / self.len;
        let c1 = dot(d, self.u1);
        let c2 = dot(d, self.u2);
        let r = (c1 * c1 + c2 * c2).sqrt().max(1e-6);
        (t, c1 / r, c2 / r, r)
    }
}

/// Evaluates anterior & posterior trunk muscular relief in metres.
fn trunk_relief(p: D3, n: D3, sk: &MorphedSkeleton, s: f64, is_female: bool) -> f64 {
    let x = p[0]; // >= 0 (mirrored to left side)
    let y = p[1];
    let nz = n[2];
    let nx = n[0]; // outward lateral normal on +X side

    let y_pelv = sk.pelvis[1];
    let y_waist = sk.waist[1];
    let y_chest = sk.chest[1];
    let y_neck = sk.neck[1];
    let y_sh = sk.shoulder[1];
    let half_sh = sk.shoulder[0].max(0.14 * s);
    let trunk_h = (y_neck - y_pelv).max(0.35 * s);
    let front = smoothstep_f64(-0.10, 0.30, nz);
    let back = smoothstep_f64(-0.10, 0.30, -nz);
    let side = smoothstep_f64(0.15, 0.65, nx);
    // Continuous 3D superior-to-middle trapezius hood (`-0.38..0.72` on `n[1]`): broad smooth
    // normal ramp + wide lateral taper (`0.42..1.04 * half_sh`) eliminates the `(±0.144, 1.485)`
    // grazing-rim ridge hotspot while preserving strong heroic trapezius fullness.
    let top_up = smoothstep_f64(-0.38, 0.72, n[1]);

    let mut d = 0.0;

    // ---- SUPERIOR-TO-MIDDLE TRAPEZIUS HOOD (visible front & back) ----
    // Sweeps continuously from the mid-neck sides down to the acromion and blends smoothly into
    // the upper-middle back without a horizontal step or sharp ~115° neck-to-trapezius corner.
    if top_up > 1e-4 && y >= y_sh - 0.115 * s && y <= y_neck + 0.095 * s {
        let trap_y = smoothstep_f64(y_sh - 0.115 * s, y_sh + 0.045 * s, y)
            * (1.0 - smoothstep_f64(y_neck + 0.042 * s, y_neck + 0.095 * s, y));
        let trap_x = smoothstep_f64(0.016 * s, 0.050 * s, x)
            * (1.0 - smoothstep_f64(half_sh * 0.42, half_sh * 1.04, x));
        let trap_t = ((x - 0.032 * s) / (half_sh * 0.92).max(0.06 * s)).clamp(0.0, 1.0);
        let trap_rise = (1.0 - trap_t) * (1.0 - 0.18 * trap_t);
        d += 0.0106 * s * trap_x * trap_y * trap_rise * top_up;
    }

    // ---- ANTERIOR TORSO (Sheet 03) ----
    if front > 1e-4 {
        let mut ant = 0.0;

        // Subtle sternocleidomastoid (SCM) V-cords descending from neck sides to suprasternal notch.
        if y >= y_neck - 0.06 * trunk_h && y <= y_neck + 0.07 * s {
            let scm_t = ((y - (y_neck - 0.045 * trunk_h)) / (0.10 * s)).clamp(0.0, 1.0);
            let scm_x = 0.016 * s + 0.044 * s * scm_t;
            ant += 0.0026 * s * gauss(x, scm_x, 0.011 * s)
                * smoothstep_f64(y_neck - 0.055 * trunk_h, y_neck - 0.02 * trunk_h, y);
        }

        // Clavicle ridge (sternoclavicular joint -> acromion) + suprasternal & infraclavicular hollows.
        let clav_t = ((x - 0.018 * s) / (half_sh * 0.88 - 0.018 * s).max(0.05 * s)).clamp(0.0, 1.0);
        let clav_y = (y_neck - 0.040 * trunk_h) + clav_t * (y_sh + 0.018 * s - (y_neck - 0.040 * trunk_h));
        let clav_span = smoothstep_f64(0.008 * s, 0.028 * s, x) * (1.0 - smoothstep_f64(half_sh * 0.84, half_sh * 1.00, x));
        ant += 0.0036 * s * gauss(y, clav_y, 0.010 * s) * clav_span;
        ant -= 0.0046 * s * gauss2(x, y, 0.0, y_neck - 0.048 * trunk_h, 0.018 * s, 0.015 * s);
        ant -= 0.0026 * s * gauss2(x, y, half_sh * 0.66, clav_y - 0.020 * s, 0.028 * s, 0.014 * s);

        // Pectoralis major (Sheet 03): curved sweeping anatomical chest fan (NEVER a Cartesian
        // rectangle!). Suppressed on females so natural breast drape from `forma.rs` is preserved.
        // On males, the lower border arches smoothly UP toward the sternum (rounded inferomedial
        // corner over the xiphoid), dips fullest across the lower-mid chest, and curves smoothly
        // UP-AND-OUTWARD into the rounded anterior axillary fold inserting beneath anterior deltoid.
        let px = (x / half_sh.max(0.14 * s)).clamp(0.0, 1.35);
        let sternal_arch = 1.0 - smoothstep_f64(0.02, 0.44, px);
        let axilla_t = smoothstep_f64(0.40, 0.96, px);
        let axilla_sweep = axilla_t * (0.40 + 0.60 * axilla_t);
        let pec_lo = y_chest - 0.044 * s
            + 0.032 * s * sternal_arch * sternal_arch
            + 0.068 * s * axilla_sweep;
        let pec_hi = clav_y - 0.012 * s;
        let pec_h = (pec_hi - pec_lo).max(0.036 * s);
        let pec_v = (y - pec_lo) / pec_h;
        if !is_female {
            // Smooth organic fan envelope: broad across sternocostal chest, curving smoothly
            // upward medially toward sternum and laterally into the anterior axillary fold with
            // a soft lower roll (zero sharp horizontal shelf on clay).
            let pec_u = smoothstep_f64(0.05, 0.25, px) * (1.0 - smoothstep_f64(0.66, 1.02, px));
            let lat_round = 0.14 * smoothstep_f64(0.54, 0.94, px);
            let pec_band = smoothstep_f64(-0.28 + lat_round, 0.44 + lat_round, pec_v)
                * (1.0 - smoothstep_f64(0.62, 1.14, pec_v));
            // Broad convex sternocostal belly fullness tapering gracefully toward clavicle,
            // sternum, and anterior axillary tendon.
            let pec_belly = 0.62
                + 0.46 * gauss(pec_v, 0.36, 0.38) * (0.65 + 0.35 * gauss(px, 0.44, 0.30));
            ant += 0.0070 * s * pec_u * pec_band * pec_belly;
            // Soft curved inferior pectoral shadow following `pec_lo(x)` across the mid-outer
            // belly with a wider gentle falloff so it reads as soft anatomical shading, not a step.
            let sulcus_u = smoothstep_f64(0.18, 0.38, px) * (1.0 - smoothstep_f64(0.58, 0.82, px));
            ant -= 0.0014 * s * gauss(y, pec_lo - 0.010 * s, 0.018 * s) * sulcus_u;
            // Gentle rounded sternal valley between left and right pectoral heads.
            ant -= 0.0028 * s * gauss(x, 0.0, 0.015 * s)
                * smoothstep_f64(pec_lo - 0.014 * s, pec_lo + 0.022 * s, y)
                * (1.0 - smoothstep_f64(pec_hi - 0.014 * s, pec_hi + 0.016 * s, y));
            // Continuous oblique deltopectoral separation flowing smoothly into anterior deltoid.
            let dp_x = half_sh * (0.76 + 0.14 * pec_v.clamp(0.0, 1.0));
            ant -= 0.0021 * s * gauss(x, dp_x, 0.016 * s)
                * smoothstep_f64(pec_lo, pec_lo + 0.032 * s, y)
                * (1.0 - smoothstep_f64(clav_y - 0.010 * s, clav_y + 0.022 * s, y));
        }

        // Rectus abdominis: lean, organic 20-year-old athletic tone on males; soft subtle core
        // tone on females (no hard male 6-pack blocks or hard inguinal shelf).
        let ab_lo = y_pelv + 0.025 * s;
        let ab_hi = pec_lo - 0.016 * s;
        let ab_h = (ab_hi - ab_lo).max(0.16 * s);
        let ab_env = smoothstep_f64(ab_lo - 0.02 * s, ab_lo + 0.03 * s, y)
            * (1.0 - smoothstep_f64(ab_hi - 0.015 * s, ab_hi + 0.02 * s, y));
        let ab_sex = if is_female { 0.25 } else { 1.0 };
        if ab_env > 1e-4 {
            let ab_w = (0.064 * s) * (0.74 + 0.26 * smoothstep_f64(ab_lo, ab_hi, y));
            let belly_x = smoothstep_f64(0.008 * s, 0.024 * s, x) * (1.0 - smoothstep_f64(ab_w - 0.010 * s, ab_w + 0.016 * s, x));
            let y1 = ab_lo + 0.78 * ab_h;
            let y2 = ab_lo + 0.54 * ab_h;
            let y3 = ab_lo + 0.32 * ab_h;
            let y4 = ab_lo + 0.12 * ab_h;
            let pads = gauss(y, y1, 0.024 * s)
                + gauss(y, y2, 0.025 * s)
                + gauss(y, y3, 0.026 * s)
                + 0.65 * gauss(y, y4, 0.028 * s);
            ant += 0.0029 * s * belly_x * pads * ab_env * ab_sex;
            let t_int = gauss(y, ab_lo + 0.66 * ab_h, 0.009 * s)
                + gauss(y, ab_lo + 0.43 * ab_h, 0.009 * s);
            ant -= 0.0017 * s * belly_x * t_int * ab_env * ab_sex;
            ant -= 0.0022 * s * gauss(x, 0.0, 0.011 * s) * ab_env * (if is_female { 0.45 } else { 1.0 });
            ant -= 0.0025 * s * gauss(x, ab_w + 0.005 * s, 0.014 * s) * ab_env * ab_sex;
            let arch_y = ab_hi - 0.030 * s * smoothstep_f64(0.02 * s, 0.11 * s, x);
            ant -= 0.0016 * s * gauss(y, arch_y, 0.011 * s)
                * smoothstep_f64(0.02 * s, 0.05 * s, x)
                * (1.0 - smoothstep_f64(0.11 * s, 0.14 * s, x))
                * ab_sex;
        }

        // Iliac / Apollo's belt V-furrow + external oblique roll over the iliac crest (scaled back on females).
        let v_y = y_pelv + 0.008 * s + 0.56 * (x - 0.032 * s).max(0.0);
        let v_span = smoothstep_f64(0.026 * s, 0.058 * s, x) * (1.0 - smoothstep_f64(0.140 * s, 0.172 * s, x));
        ant -= 0.0044 * s * gauss(y, v_y, 0.013 * s) * v_span * ab_sex;
        ant += 0.0052 * s * gauss(y, v_y + 0.030 * s, 0.024 * s) * v_span * ab_sex;

        d += ant * front;
    }

    // ---- LATERAL RIBCAGE, WAIST TAPER & EXTERNAL OBLIQUE SHELF (Fix 4) ----
    if side > 1e-4 {
        let mut lat = 0.0;
        let ser_env = smoothstep_f64(y_waist + 0.02 * s, y_waist + 0.07 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.02 * s, y_chest + 0.03 * s, y))
            * smoothstep_f64(-0.10, 0.55, nz + 0.35);
        if ser_env > 1e-4 {
            let s1 = gauss(y, y_chest - 0.045 * s, 0.010 * s);
            let s2 = gauss(y, y_chest - 0.078 * s, 0.010 * s);
            let s3 = gauss(y, y_chest - 0.110 * s, 0.010 * s);
            lat += 0.0028 * s * (s1 + s2 + 0.85 * s3) * ser_env;
        }
        // Athletic narrow waist pinch between lower costal arch and iliac crest (`waist_min`),
        // transitioning smoothly into the rolled external oblique shelf above the iliac crest, plus
        // lateral latissimus dorsi flare visible below the posterior axillary fold (V-taper).
        let waist_pinch_y = y_waist + 0.028 * s;
        lat -= 0.0072 * s * gauss(y, waist_pinch_y, 0.042 * s) * smoothstep_f64(0.09 * s, 0.13 * s, x);
        lat += 0.0046 * s * gauss(y, y_pelv + 0.055 * s, 0.024 * s)
            * smoothstep_f64(-0.15, 0.55, nz + 0.30);
        let lat_side_env = smoothstep_f64(y_waist + 0.03 * s, y_chest - 0.03 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.01 * s, y_chest + 0.05 * s, y))
            * smoothstep_f64(-0.20, 0.45, -nz + 0.20);
        lat += 0.0042 * s * lat_side_env * smoothstep_f64(0.11 * s, 0.15 * s, x);
        d += lat * side;
    }

    // ---- POSTERIOR TORSO (Sheet 03 back view) ----
    if back > 1e-4 {
        let mut post = 0.0;

        // C7-L5 spinal furrow (shallow natural dorsal midline channel fading out cleanly BELOW C7
        // so overhead noon / grazing rim lighting never excavates a dark pit at the neck base) +
        // soft twin erector spinae columns.
        let spine_env = smoothstep_f64(y_pelv - 0.01 * s, y_pelv + 0.05 * s, y)
            * (1.0 - smoothstep_f64(y_neck - 0.088 * s, y_neck - 0.034 * s, y));
        post -= 0.0044 * s * gauss(x, 0.0, 0.021 * s) * spine_env;
        let erector_env = smoothstep_f64(y_pelv + 0.01 * s, y_pelv + 0.07 * s, y)
            * (1.0 - smoothstep_f64(y_chest - 0.02 * s, y_chest + 0.05 * s, y));
        post += 0.0044 * s * gauss(x, 0.038 * s, 0.026 * s) * erector_env;

        // Upper trapezius shelf (neck base -> acromion) blending organically into mid-back & scapulae
        // with a wide lateral & downward ramp so `(±0.144, 1.485)`, C7, and the mid-scapular plane
        // stay continuous and ridge-free across front-key, grazing-rim, and overhead-noon light.
        let trap_t = ((x - 0.018 * s) / (half_sh * 0.92).max(0.06 * s)).clamp(0.0, 1.0);
        let trap_y = (y_neck - 0.008 * s) - trap_t * (y_neck - y_sh + 0.014 * s);
        post += 0.0062 * s * gauss(y, trap_y, 0.086 * s)
            * smoothstep_f64(0.014 * s, 0.044 * s, x)
            * (1.0 - smoothstep_f64(half_sh * 0.58, half_sh * 1.02, x));

        // Scapular spine & infraspinatus plane (broad vertical roll blending smoothly into upper
        // trapezius & latissimus so OVERHEAD NOON +10/78 never casts a horizontal mid-back shelf!).
        post += 0.0032 * s * gauss2(x, y, 0.095 * s, y_chest + 0.038 * s, 0.058 * s, 0.096 * s);
        post -= 0.0005 * s * gauss2(x, y, 0.052 * s, y_chest + 0.030 * s, 0.038 * s, 0.072 * s);

        // Latissimus dorsi V-taper flare (Sheet 03: lat breadth 31 cm, posterior axillary fold).
        let lat_x = 0.115 * s + 0.048 * s * smoothstep_f64(y_waist, y_chest + 0.02 * s, y);
        post += 0.0078 * s * gauss2(x, y, lat_x, y_chest - 0.042 * s, 0.052 * s, 0.106 * s);

        // Rounded athletic glutes (gluteus maximus dome + upper medius shelf), crisp intergluteal
        // cleft, lateral trochanteric dimple, and distinct subgluteal fold above the hamstring (Fix 4).
        let glute_y = y_pelv - 0.046 * s;
        post -= 0.0074 * s * gauss2(x, y, 0.0, glute_y, 0.016 * s, 0.076 * s);
        post += 0.0058 * s * gauss2(x, y, 0.068 * s, glute_y + 0.004 * s, 0.048 * s, 0.056 * s);
        post += 0.0042 * s * gauss2(x, y, 0.102 * s, y_pelv + 0.012 * s, 0.034 * s, 0.036 * s);
        post -= 0.0054 * s * gauss2(x, y, 0.138 * s, glute_y - 0.008 * s, 0.026 * s, 0.042 * s);
        let subglute_y = y_pelv - 0.106 * s + 0.020 * s * smoothstep_f64(0.030 * s, 0.115 * s, x);
        let subglute_span = smoothstep_f64(0.010 * s, 0.030 * s, x)
            * (1.0 - smoothstep_f64(0.110 * s, 0.145 * s, x));
        post -= 0.0064 * s * gauss(y, subglute_y, 0.013 * s) * subglute_span;

        d += post * back;
    }

    d
}

/// Evaluates 3-head deltoid cap relief across the glenohumeral shoulder seam (active over both
/// `upperarm_l` and the lateral shoulder portion of `chest` so the cap rounds smoothly over the
/// acromion and holds its dome during arm elevation / spear-holding poses).
fn deltoid_cap_relief(p: D3, ua: &LimbFrame, s: f64) -> f64 {
    let (tu, fu, su, _) = ua.project(p);
    if !(-0.14..=0.58).contains(&tu) {
        return 0.0;
    }
    // Three distinct deltoid heads converging toward the deltoid tuberosity at `tu ≈ 0.46`
    // (~50% of acromion-radiale):
    // 1. Lateral (acromial) head: taut outer plane (`su > 0.25`, centered on `fu = 0`), tuned so
    //    bideltoid sits cleanly inside 520 +/- 20 mm instead of looking puffy at the outer cap.
    let lat_env = smoothstep_f64(0.18, 0.72, su) * gauss(fu, 0.0, 0.54);
    let lat_head = 0.0086 * s * gauss(tu, 0.16, 0.155) * lat_env;
    // 2. Anterior (clavicular) head: front-outer fan (`fu > 0.15`, `su > -0.25`).
    let ant_env = smoothstep_f64(0.18, 0.78, fu) * smoothstep_f64(-0.35, 0.35, su);
    let ant_head = 0.0108 * s * gauss(tu, 0.19, 0.145) * ant_env;
    // 3. Posterior (spinal) head: back-outer fan (`fu < -0.15`, `su > -0.25`).
    let post_env = smoothstep_f64(0.18, 0.78, -fu) * smoothstep_f64(-0.35, 0.35, su);
    let post_head = 0.0104 * s * gauss(tu, 0.18, 0.145) * post_env;

    // Distinct anatomical inter-head planes/grooves separating anterior/lateral and lateral/posterior
    // heads so the deltoid reads as 3 sculpted muscle planes rather than a smooth sphere on clay.
    let groove_env = gauss(tu, 0.18, 0.120) * smoothstep_f64(0.08, 0.52, su);
    let ant_lat_sep = -0.0038 * s * groove_env * gauss(fu, 0.60, 0.14);
    let post_lat_sep = -0.0038 * s * groove_env * gauss(fu, -0.62, 0.14);

    // Crisp deltoid insertion V-step (~50% acromion->radiale, `tu ≈ 0.46`) narrowing cleanly onto
    // the lateral humerus shaft between biceps and triceps (`shoulder_cap_over_upper_arm > 1.15`).
    let delt_v = -0.0064 * s * gauss(tu, 0.46, 0.072) * smoothstep_f64(-0.15, 0.55, su);

    lat_head + ant_head + post_head + ant_lat_sep + post_lat_sep + delt_v
}

/// Evaluates upper-arm and forearm muscular relief in metres.
fn arm_relief(p: D3, ua: &LimbFrame, fa: &LimbFrame, s: f64) -> f64 {
    let mut d = 0.0;

    // Upper arm: u1 ≈ anterior (+Z), u2 ≈ superior/lateral.
    let (tu, fu, su, _) = ua.project(p);
    if (-0.12..=1.08).contains(&tu) {
        // Lean athletic biceps brachii + brachialis lateral wedge below the deltoid insertion.
        let bic_dir = smoothstep_f64(0.12, 0.72, fu);
        let bic = 0.0052 * s * gauss(tu, 0.60, 0.16) * bic_dir;
        let brachialis = 0.0026 * s * gauss(tu, 0.74, 0.11) * smoothstep_f64(0.20, 0.85, su) * smoothstep_f64(-0.25, 0.45, fu);
        let bic_sulc = -0.0034 * s * gauss(tu, 0.60, 0.17) * gauss(fu, 0.10, 0.24) * smoothstep_f64(-0.2, 0.6, su.abs());

        // Triceps brachii lateral & long head horseshoe tapering into the distal triceps tendon
        // above the sculpted olecranon elbow tip.
        let tri_dir = smoothstep_f64(0.15, 0.75, -fu);
        let tri = 0.0050 * s * gauss(tu, 0.52, 0.15) * tri_dir;
        let tri_tendon = -0.0030 * s * gauss(tu, 0.82, 0.09) * tri_dir;
        let olecranon = 0.0034 * s * gauss(tu, 0.99, 0.055) * smoothstep_f64(0.45, 0.90, -fu);
        // Cubital fossa (anterior elbow crease hollow, 7.8 cm width).
        let cubital = -0.0028 * s * gauss(tu, 0.96, 0.060) * smoothstep_f64(0.45, 0.90, fu);

        d += bic + brachialis + bic_sulc + tri + tri_tendon + olecranon + cubital;
    }

    // Forearm (25.8 cm): brachioradialis bulge (14.5 cm x 5.2 cm) sweeping from lateral distal
    // humerus into radial forearm + flexor/extensor bellies tapering to lean 5.8 cm wrist.
    let (tf, ff, sf, _) = fa.project(p);
    if (-0.08..=0.95).contains(&tf) {
        let brachio = 0.0056 * s * gauss(tf, 0.22, 0.17) * smoothstep_f64(-0.05, 0.68, ff * 0.65 + sf * 0.75);
        let ext = 0.0034 * s * gauss(tf, 0.28, 0.16) * smoothstep_f64(0.15, 0.78, -ff) * smoothstep_f64(-0.10, 0.65, sf);
        let flex = 0.0036 * s * gauss(tf, 0.30, 0.17) * smoothstep_f64(0.05, 0.70, -sf);
        let wrist_taper = -0.0028 * s * smoothstep_f64(0.66, 0.92, tf);
        d += brachio + ext + flex + wrist_taper;
    }

    d
}

/// Evaluates thigh, knee, calf, and Achilles muscular relief in metres (Sheets 04 & 05).
fn leg_relief(p: D3, th: &LimbFrame, sh: &LimbFrame, s: f64) -> f64 {
    let mut d = 0.0;

    // Thigh: ax = downward (hip -> knee), u1 = anterior (+Z), u2 = lateral (+X on left leg).
    let (tt, ft, lt, _) = th.project(p);
    if (0.04..=1.10).contains(&tt) {
        // Rectus femoris (anterior ridge).
        let rf = 0.0068 * s * gauss(tt, 0.48, 0.21) * smoothstep_f64(0.35, 0.88, ft);
        // Vastus lateralis (sweeping outer thigh) + IT-band lateral furrow.
        let vl = 0.0074 * s * gauss(tt, 0.46, 0.20) * smoothstep_f64(0.25, 0.82, lt) * smoothstep_f64(-0.35, 0.35, ft);
        let itb = -0.0040 * s * gauss(tt, 0.55, 0.22) * gauss(ft, -0.15, 0.24) * smoothstep_f64(0.45, 0.92, lt);
        // Vastus medialis teardrop (just above inner knee — hallmark of athletic leg).
        let vm = 0.0076 * s * gauss(tt, 0.77, 0.11) * smoothstep_f64(0.20, 0.80, -lt) * smoothstep_f64(0.05, 0.65, ft);
        // Posterior hamstring cleft.
        let ham = -0.0046 * s * gauss(tt, 0.56, 0.22) * gauss(lt, 0.0, 0.28) * smoothstep_f64(0.45, 0.90, -ft);
        // Patella cap & peripatellar hollows + popliteal fossa behind knee.
        let pat = 0.0042 * s * gauss(tt, 0.98, 0.065) * smoothstep_f64(0.65, 0.95, ft);
        let pat_hol = -0.0038 * s * gauss(tt, 0.98, 0.075) * gauss(ft, 0.45, 0.26) * smoothstep_f64(0.35, 0.85, lt.abs());
        let pop = -0.0052 * s * gauss(tt, 0.99, 0.075) * smoothstep_f64(0.55, 0.92, -ft);
        d += rf + vl + itb + vm + ham + pat + pat_hol + pop;
    }

    // Shin & calf: ax = downward (knee -> ankle), u1 = anterior (+Z), u2 = lateral (+X on left leg).
    let (ts, fs, ls, _) = sh.project(p);
    if (-0.06..=0.98).contains(&ts) {
        // Tibialis anterior lateral-anterior ridge.
        let tib = 0.0046 * s * gauss(ts, 0.36, 0.20) * smoothstep_f64(0.25, 0.82, fs) * smoothstep_f64(0.10, 0.75, ls);
        // Twin gastrocnemius heads (Sheet 05: max calf 38.5 cm, medial lower than lateral) + central cleft.
        let back_s = smoothstep_f64(0.25, 0.82, -fs);
        let g_med = 0.0086 * s * gauss(ts, 0.35, 0.12) * smoothstep_f64(0.10, 0.70, -ls) * back_s;
        let g_lat = 0.0082 * s * gauss(ts, 0.28, 0.11) * smoothstep_f64(0.10, 0.70, ls) * back_s;
        let g_cleft = -0.0044 * s * gauss(ts, 0.30, 0.11) * gauss(ls, 0.0, 0.24) * back_s;
        // Narrow sculpted 1.6 cm Achilles tendon flanked by deep retro-malleolar hollows.
        let ach_env = smoothstep_f64(0.54, 0.68, ts) * (1.0 - smoothstep_f64(0.92, 0.99, ts));
        let ach_cord = 0.0032 * s * gauss(ls, 0.0, 0.24) * smoothstep_f64(0.65, 0.95, -fs) * ach_env;
        let ach_hol = -0.0062 * s * gauss(ls.abs(), 0.56, 0.24) * smoothstep_f64(0.20, 0.80, -fs) * ach_env;
        d += tib + g_med + g_lat + g_cleft + ach_cord + ach_hol;
    }

    d
}

/// Applies true 3D deterministic muscular sculpting (`strength` in `0.0..=1.0`) along the
/// subdivided body's base normals. Leaves head, hands, feet, UVs, weights, and topology untouched.
pub(in crate::homo::forma) fn apply_muscle(mesh: &mut BodyQuadMesh, sk: &MorphedSkeleton, strength: f64, is_female: bool) {
    let str = strength.clamp(0.0, 1.0);
    if str <= 1e-4 {
        return;
    }
    let s = (sk.vertex[1] / 1.75).clamp(0.70, 1.35);
    let n0 = base_normals(mesh);

    let ua = LimbFrame::new(sk.shoulder, sk.elbow, [0.0, 0.0, 1.0]);
    let fa = LimbFrame::new(sk.elbow, sk.wrist, [0.0, 0.0, 1.0]);
    let th = LimbFrame::new(sk.hip, sk.knee, [0.0, 0.0, 1.0]);
    let sh = LimbFrame::new(sk.knee, sk.ankle, [0.0, 0.0, 1.0]);

    let min_disp = -0.0135 * s;
    let max_disp = 0.0185 * s;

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
        // Seam-spanning shoulder weight so the 3-head deltoid cap domes continuously over the
        // acromion seam (`BONE_CHEST` + `BONE_UPPERARM_L`).
        let w_delt = (w[BONE_UPPERARM_L as usize]
            + w[BONE_CHEST as usize] * smoothstep_f64(sk.shoulder[0] * 0.72, sk.shoulder[0] * 0.96, p[0]))
            .min(1.0);

        let mut disp = 0.0;
        if w_trunk > 1e-4 {
            disp += w_trunk * trunk_relief(p, n_mir, sk, s, is_female);
        }
        if w_delt > 1e-4 {
            disp += w_delt * deltoid_cap_relief(p, &ua, s);
        }
        if w_arm > 1e-4 {
            disp += w_arm * arm_relief(p, &ua, &fa, s);
        }
        if w_leg > 1e-4 {
            disp += w_leg * leg_relief(p, &th, &sh, s);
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
