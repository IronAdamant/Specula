//! The `gait` and `idle` generators: walk, trot, pace, canter, gallop, bound, sprawl, hop,
//! tripod, tetrapod, wave, and spider cycles, plus standing idle.
//!
//! Legacy two-bone specs (without `pattern`, `froude`, `duties`, `foot_posture`, multi-segment
//! legs, or spine-flex parameters) run the original two-bone path verbatim so existing clips
//! stay bit-for-bit identical.

use super::*;
use crate::clip::FootfallSpec;
use crate::gait_patterns::{self, GaitPattern, StrideLaw};
use crate::human_curves::{self, JointSample};

/// Optional measured human locomotion styles (`"style"` field on a `gait` spec).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HumanStyle {
    /// Nuckols 2020 level walking curves (1.25 m/s) + H1 pelvis/trunk + Killeen 2017 arm swing.
    Walk,
    /// Nuckols 2020 level running curves (2.25 m/s) + double-float spring-mass + bent-arm swing.
    Run,
    /// Stair/incline ascent using Nuckols 2020 `up15` curves + elevated riser foot clearance.
    Stairs,
}

fn sample_human(hs: HumanStyle, p: f32) -> JointSample {
    match hs {
        HumanStyle::Walk => human_curves::sample_walk(p),
        HumanStyle::Run => human_curves::sample_run(p),
        HumanStyle::Stairs => human_curves::sample_walk_up15(p),
    }
}

/// Standing flat-foot offset `shin_world + ankle_delta` in Nuckols 2020 (degrees):
/// Nuckols expresses `ankle_deg` relative to heel strike `0%` (`ankle(0%) - ankle(t)`), where
/// mid-stance flat-foot (`foot_pitch == 0`) sits at `-6.6°` for walking and `-9.8°` for running.
fn human_neutral_offset(hs: HumanStyle) -> f32 {
    match hs {
        HumanStyle::Walk => -6.6,
        HumanStyle::Run => -9.8,
        HumanStyle::Stairs => -7.0,
    }
}

/// Exact sagittal shin pitch (deg, `+Z` from `-Y` downward) produced by two-bone IK for
/// hip-to-ankle offset `(dz, dy = y_hip - y_ankle)` and segment lengths `(l1, l2)`.
fn solved_shin_deg(dz: f32, dy: f32, l1: f32, l2: f32) -> f32 {
    let d = (dz * dz + dy * dy).sqrt().clamp((l1 - l2).abs() + 1e-4, (l1 + l2) * 0.9999);
    let alpha = specula_core::dmath::atan2(dz, dy.max(1e-4));
    let cos_b2 = ((l2 * l2 + d * d - l1 * l1) / (2.0 * l2 * d)).clamp(-1.0, 1.0);
    let beta_2 = specula_core::dmath::acos(cos_b2);
    (alpha - beta_2).to_degrees()
}

/// Target world foot pitch (+X rotation: `+` pitches toe down / plantarflexion, `-` pitches
/// toe up / dorsiflexion) achieving Nuckols 2020's sagittal ankle curve for a given `shin_world`.
fn human_pitch_for_shin(hs: HumanStyle, js: JointSample, shin_world: f32) -> f32 {
    (-shin_world - js.ankle_deg + human_neutral_offset(hs)).clamp(-42.0, 70.0)
}

/// Target world foot pitch from Nuckols's nominal `shin_world = hip_deg - knee_deg`.
fn human_desired_pitch(hs: HumanStyle, js: JointSample) -> f32 {
    human_pitch_for_shin(hs, js, js.hip_deg - js.knee_deg)
}

/// Plantigrade foot geometry relative to the ankle joint (metres).
#[derive(Clone, Copy)]
struct FootGeom {
    ankle_h: f32,
    toe_fwd: f32,
    heel_back: f32,
}

/// Minimum ankle vertical lift above rest `l.plant[1]` required so that rotating a plantigrade
/// foot by `pitch_deg` about the ankle keeps both toe (`+toe_fwd`) and heel (`-heel_back`) at
/// `y >= 0`.
fn sole_rise(pitch_deg: f32, fg: FootGeom) -> f32 {
    let (sp, cp) = specula_core::dmath::sin_cos(pitch_deg.to_radians());
    let toe_need = fg.toe_fwd * sp - fg.ankle_h * (1.0 - cp);
    let heel_need = -fg.heel_back * sp - fg.ankle_h * (1.0 - cp);
    toe_need.max(heel_need).max(0.0)
}

/// Clamps `raw_pitch` toward `0°` just enough that `y_ankle - sole_rise(pitch) >= min_sole`.
fn clamp_pitch_for_sole(raw_pitch: f32, y_ankle: f32, min_sole: f32, fg: FootGeom) -> f32 {
    if y_ankle - sole_rise(raw_pitch, fg) >= min_sole {
        return raw_pitch;
    }
    if y_ankle < min_sole {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0f32, raw_pitch);
    for _ in 0..12 {
        let mid = 0.5 * (lo + hi);
        if y_ankle - sole_rise(mid, fg) >= min_sole {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Target hip-above-plant vertical height driven directly by Nuckols 2020 stance kinematics.
/// Preserves the exact Nuckols leg length `d_want(p) = hypot(fk_dz, fk_dy)` against the actual
/// constant-speed stance offset `dz_stance(p)` (`dy_want = sqrt(d_want^2 - dz_stance^2)`) so
/// two-bone IK reproduces Nuckols's exact stance knee flexion without overstretching.
fn human_hip_above_plant(
    hs: HumanStyle,
    u: f32,
    d0: f32,
    stride: f32,
    z_bias: f32,
    lens: (f32, f32),
    fg: FootGeom,
) -> f32 {
    let (l1, l2) = lens;
    let d_eff = human_effective_duty(hs, d0);
    let stance_eff = stride * d_eff;
    let stance_h = |p: f32| -> f32 {
        let js = sample_human(hs, p);
        let (fk_dz, fk_dy) = human_curves::fk_ankle_offset(l1, l2, js);
        let pitch = human_desired_pitch(hs, js);
        let sr = sole_rise(pitch, fg).min(0.28 * (l1 + l2));
        let d_want = (fk_dz * fk_dz + fk_dy * fk_dy).sqrt().min(0.998 * (l1 + l2));
        let dz_st = stance_eff * (0.5 - p / d_eff.max(1e-4)) + z_bias;
        let dy_want = (d_want * d_want - dz_st * dz_st).max(0.25 * (l1 + l2) * (l1 + l2)).sqrt();
        (dy_want + sr + 0.002).min(0.998 * (l1 + l2) + sr)
    };
    let reach_h = |p: f32, lim_frac: f32| -> f32 {
        let js = sample_human(hs, p);
        let pitch = human_desired_pitch(hs, js);
        let sr = sole_rise(pitch, fg).min(0.28 * (l1 + l2));
        let dz_st = stance_eff * (0.5 - p / d_eff.max(1e-4)) + z_bias;
        let lim = lim_frac * (l1 + l2);
        let dy_max = (lim * lim - dz_st * dz_st).max(0.25 * (l1 + l2) * (l1 + l2)).sqrt();
        dy_max + sr + 0.001
    };
    match hs {
        HumanStyle::Walk => {
            let p = 0.5 * u;
            let mut h_cur = stance_h(p).min(reach_h(p, 0.995));
            let p_other = 0.5 + p;
            if p_other <= d_eff {
                // Keep trailing stance leg bent close to Nuckols late-stance knee flexion without
                // locking straight at 1.6 deg during double support.
                h_cur = h_cur.min(reach_h(p_other, 0.988));
            }
            let h0 = stance_h(0.0).min(reach_h(0.0, 0.995)).min(reach_h(0.5, 0.988));
            if u > 0.90 {
                let w = smoothstep(((u - 0.90) / 0.10).clamp(0.0, 1.0));
                (h_cur + (h0 - h_cur) * w).min(reach_h(p, 0.995))
            } else {
                h_cur
            }
        }
        HumanStyle::Run => {
            let u_to = (2.0 * d_eff).clamp(0.45, 0.92);
            if u <= u_to {
                stance_h(0.5 * u)
            } else {
                let f = ((u - u_to) / (1.0 - u_to).max(1e-4)).clamp(0.0, 1.0);
                let h_to = stance_h(0.5 * u_to);
                let h_td = stance_h(0.0);
                let lin = h_to + (h_td - h_to) * f;
                (lin + 0.020 * (l1 + l2) * 4.0 * f * (1.0 - f)).min(0.992 * (l1 + l2))
            }
        }
        HumanStyle::Stairs => {
            let dip_u = 0.5 * (1.0 - cos_turns(u));
            (l1 + l2) * (0.966 - 0.024 * dip_u)
        }
    }
}

/// Evaluates Nuckols-aligned stance ankle height and foot pitch at phase `p <= d_eff`.
/// Keeps `sole_y = y_ankle - sole_rise(pitch)` strictly inside `[0.001 m, 0.006 m]`:
/// zero ground penetration AND continuous contact inside `MotionRules::contact_m` (3 cm).
fn human_stance_y_pitch(hs: HumanStyle, p: f32, dz: f32, y_hip_above_plant: f32, l1: f32, l2: f32, fg: FootGeom) -> (f32, f32) {
    let js = sample_human(hs, p);
    let max_sr = 0.28 * (l1 + l2);
    let p0 = human_desired_pitch(hs, js);
    let sr0 = sole_rise(p0, fg).min(max_sr);
    let (_, fk_dy) = human_curves::fk_ankle_offset(l1, l2, js);
    let y_ankle = (y_hip_above_plant + fk_dy).max(0.0).clamp(sr0 + 0.001, sr0 + 0.006);
    let shin = solved_shin_deg(dz, (y_hip_above_plant - y_ankle).max(0.05), l1, l2);
    let raw_p = human_pitch_for_shin(hs, js, shin);
    let pitch = clamp_pitch_for_sole(raw_p, y_ankle, 0.001, fg);
    (y_ankle, pitch)
}

/// Effective flat-contact stance duration for measured human styles: models real heel-to-toe
/// rocker liftoff before toe-off so the ankle sweep matches Nuckols 2020 `fk_dz` while keeping
/// measured foot contact well within `MotionRules::footfalls_duty`.
fn human_effective_duty(hs: HumanStyle, d_i: f32) -> f32 {
    match hs {
        HumanStyle::Walk => (d_i - 0.050).clamp(0.45, d_i),
        HumanStyle::Run => (d_i - 0.025).clamp(0.30, d_i),
        HumanStyle::Stairs => d_i,
    }
}

/// Asymmetric zero-ground-speed Hermite swing trajectory along Z with exact `-v` speed across
/// `[0, clear_lo]` (toe-off) and `[1 - clear_hi, 1]` (terminal-swing ground-speed matching).
fn swing_z_asym(q: f32, stance_len: f32, duty: f32, clear_lo: f32, clear_hi: f32) -> f32 {
    let m = -stance_len * (1.0 - duty) / duty;
    let za = -0.5 * stance_len + m * clear_lo;
    let zb = 0.5 * stance_len - m * clear_hi;
    if q < clear_lo {
        -0.5 * stance_len + m * q
    } else if q > 1.0 - clear_hi {
        0.5 * stance_len + m * (q - 1.0)
    } else {
        let span = (1.0 - clear_lo - clear_hi).max(1e-6);
        let u = (q - clear_lo) / span;
        let mu = m * span;
        let (u2, u3) = (u * u, u * u * u);
        (2.0 * u3 - 3.0 * u2 + 1.0) * za
            + (u3 - 2.0 * u2 + u) * mu
            + (-2.0 * u3 + 3.0 * u2) * zb
            + (u3 - u2) * mu
    }
}

/// Reads optional `duties` as either an array of per-leg duty factors or `{"fore", "hind"}`.
fn parse_duties(o: &mut Obj, keys: &[&str]) -> Result<Option<Vec<f32>>, AnimError> {
    let p = o.at("duties");
    let Some(v) = o.get("duties") else { return Ok(None) };
    match v {
        Json::Arr(items) => {
            if items.len() != keys.len() {
                return Err(err(&p, AnimErrorCode::OutOfRange, format!("duties has {} entries for {} legs", items.len(), keys.len())).with_numbers(items.len() as f64, keys.len() as f64));
            }
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                out.push(num(item, &format!("{p}[{i}]"), 0.15, 0.95)?);
            }
            Ok(Some(out))
        }
        Json::Obj(_) => {
            let mut d = Obj::new(v, &p, "fore/hind duties")?;
            let fore = d.req_num("fore", 0.15, 0.95)?;
            let hind = d.req_num("hind", 0.15, 0.95)?;
            d.finish("fore, hind")?;
            Ok(Some(keys.iter().map(|k| if gait_patterns::is_fore_key(k) { fore } else { hind }).collect()))
        }
        _ => Err(err(&p, AnimErrorCode::WrongType, "expected a list of per-leg duties or {\"fore\", \"hind\"}")),
    }
}

fn pattern_leg_hint(pat: &GaitPattern) -> &'static str {
    match pat.kind {
        gait_patterns::PatternKind::Quadruped => "4",
        gait_patterns::PatternKind::Biped => "2",
        gait_patterns::PatternKind::Hexapod => "6",
        gait_patterns::PatternKind::Octopod => "8",
        gait_patterns::PatternKind::ArthropodWave => "6 or 8",
    }
}

/// Evaluates the zero-ground-speed Hermite swing trajectory along Z for swing progress `q in [0, 1]`.
fn swing_z(q: f32, stance_len: f32, duty: f32, clear: f32) -> f32 {
    let m = -stance_len * (1.0 - duty) / duty;
    let (za, zb) = (-0.5 * stance_len + m * clear, 0.5 * stance_len - m * clear);
    if q < clear {
        -0.5 * stance_len + m * q
    } else if q > 1.0 - clear {
        0.5 * stance_len + m * (q - 1.0)
    } else {
        let span = (1.0 - 2.0 * clear).max(1e-6);
        let u = (q - clear) / span;
        let mu = m * span;
        let (u2, u3) = (u * u, u * u * u);
        (2.0 * u3 - 3.0 * u2 + 1.0) * za + (u3 - 2.0 * u2 + u) * mu + (-2.0 * u3 + 3.0 * u2) * zb + (u3 - u2) * mu
    }
}

/// Computes the automatic frontal-plane adduction angle (deg) needed to bring an A-pose or
/// T-pose abducted arm down to natural side-hanging clearance (~10.0–17.5° from vertical, scaled up
/// automatically when hip/thigh width requires wider lateral clearance so hands never clip thighs).
///
/// - Honours explicit `"adduct"` in the arm spec verbatim (`a.adduct_explicit`).
/// - Returns `0.0` for arms that already hang near vertical (`rest_abduct <= min_detect_deg`) or
///   reach predominantly forward/backward (`|dz| >= 0.55 * len`), preserving legacy non-A-pose rigs.
fn resolved_arm_adduct(skel: &Skeleton, body: &Body, a: &Arm, min_detect_deg: f32) -> f32 {
    if a.adduct_explicit {
        return a.adduct;
    }
    let sh = skel.heads[a.upper];
    let el = a.fore.map_or(skel.tails[a.upper], |f| skel.heads[f]);
    let u = math3::sub(el, sh);
    let lu = math3::length(u);
    if lu < 1e-4 {
        return 0.0;
    }
    // Exclude forward- or backward-reaching arms (e.g. shambler reaching poses).
    if u[2].abs() >= 0.55 * lu {
        return 0.0;
    }
    let side = if sh[0] < 0.0 { -1.0_f32 } else { 1.0_f32 };
    let out_x = u[0] * side;
    let down_y = -u[1];
    if out_x <= 0.0 || down_y <= 0.0 {
        return 0.0;
    }
    let rest_abduct_deg = specula_core::dmath::atan2(out_x, down_y).to_degrees();
    if rest_abduct_deg <= min_detect_deg {
        return 0.0;
    }
    // Total arm reach from shoulder to wrist/hand tip (metres).
    let fore_len = a.fore.map_or(0.0, |f| {
        let fl = math3::length(math3::sub(skel.tails[f], skel.heads[f]));
        // Include child hand length if present beneath the forearm.
        let hand_len = (0..skel.len())
            .find(|&b| skel.parents[b] == Some(f as u16))
            .map_or(0.0, |h| math3::length(math3::sub(skel.tails[h], skel.heads[h])));
        fl + hand_len
    });
    let arm_len = (lu + fore_len).max(lu);
    // Estimate lateral clearance needed past the ipsilateral hip/upper-thigh flesh + hand half-width.
    let hip_x = body
        .legs
        .iter()
        .find(|l| skel.heads[l.thigh][0] * side > 0.0)
        .or_else(|| body.legs.first())
        .map_or(sh[0].abs() * 0.5, |l| skel.heads[l.thigh][0].abs());
    let est_hip_outer_x = hip_x * 2.55;
    let min_hand_x = est_hip_outer_x + 0.090 * arm_len;
    let need_dx = (min_hand_x - sh[0].abs()).max(0.0);
    let clearance_deg = specula_core::dmath::asin((need_dx / arm_len.max(0.05)).clamp(0.0, 0.45)).to_degrees();
    let target_deg = clearance_deg.clamp(10.0, 17.5);
    (rest_abduct_deg - target_deg).max(0.0)
}

/// Applies upper-arm adduction + sagittal swing + roll and forearm elbow flexion aligned to the
/// adducted sagittal plane so elbows bend cleanly forward without flaring outward during walk/run.
fn apply_arm_pose(
    f: &mut Frame,
    skel: &Skeleton,
    a: &Arm,
    arm_swing_deg: f32,
    elbow_deg: f32,
    roll_deg: f32,
    eff_adduct_deg: f32,
) {
    let q_swing = qeuler([-arm_swing_deg, 0.0, roll_deg]);
    let (q_upper, q_adduct) = if eff_adduct_deg.abs() > 1e-5 {
        let side = if skel.heads[a.upper][0] < 0.0 { -1.0 } else { 1.0 };
        let qa = qaxis([0.0, 0.0, 1.0], -eff_adduct_deg * side);
        (qmul(q_swing, qa), qa)
    } else {
        (q_swing, QID)
    };
    f.rot(a.upper, q_upper);
    if let Some(fo) = a.fore {
        // Conjugate the +X elbow hinge axis into the rest-unadducted local frame so
        // `q_adduct * q_fore = qaxis([1,0,0], -elbow_deg) * q_adduct`: pure sagittal bend.
        let axis = if eff_adduct_deg.abs() > 1e-5 {
            qrot(qconj(q_adduct), [1.0, 0.0, 0.0])
        } else {
            [1.0, 0.0, 0.0]
        };
        f.rot(fo, qaxis(axis, -elbow_deg));
    }
}

/// Applies a natural, strictly L/R-symmetric athletic semi-fist finger curl (~45–65° PIP flexion
/// with ulnar cascade + relaxed thumb tuck) to a 71-bone humanoid hand during `HumanStyle::Run`.
/// No-op on rigs without articulated phalanx bones; weapon-holding hands are overridden cleanly by
/// `InteractionContract::Grip` IK after clip evaluation.
fn apply_run_semi_fist_hands(f: &mut Frame, skel: &Skeleton, a: &Arm) {
    let uname = skel.names[a.upper].as_str();
    let (suf, side_sign) = if uname.ends_with("_l") {
        ("l", 1.0_f32)
    } else if uname.ends_with("_r") {
        ("r", -1.0_f32)
    } else {
        return;
    };
    let (Some(hand_idx), Some(idx1), Some(pnk1)) = (
        skel.find(&format!("hand_{suf}")),
        skel.find(&format!("index_1_{suf}")),
        skel.find(&format!("pinky_1_{suf}")),
    ) else {
        return;
    };
    let unit_or = |v: V3, fb: V3| -> V3 {
        let l = math3::length(v);
        if l > 1e-5 { math3::scale(v, 1.0 / l) } else { fb }
    };
    let distal = unit_or(math3::sub(skel.tails[hand_idx], skel.heads[hand_idx]), [0.0, -1.0, 0.0]);
    let radial_raw = math3::sub(skel.heads[idx1], skel.heads[pnk1]);
    let radial_proj = math3::sub(radial_raw, math3::scale(distal, math3::dot(radial_raw, distal)));
    let radial = unit_or(radial_proj, [0.0, 0.0, 1.0]);
    // Outward palmar normal points medially toward the body in rest A-pose on both L and R hands.
    let palmar = unit_or(math3::scale(math3::cross(distal, radial), side_sign), [-side_sign, 0.0, 0.0]);
    let base_flex = unit_or(math3::cross(distal, palmar), math3::scale(radial, -side_sign));

    // Relaxed athletic runner semi-fist with natural radial-to-ulnar flexion cascade.
    const DIGITS: [&str; 4] = ["index", "middle", "ring", "pinky"];
    const MCP_DEG: [f32; 4] = [38.0, 42.0, 46.0, 50.0];
    const PIP_DEG: [f32; 4] = [44.0, 48.0, 52.0, 56.0];
    const DIP_DEG: [f32; 4] = [28.0, 32.0, 36.0, 40.0];
    for (di, dname) in DIGITS.iter().enumerate() {
        let (Some(b1), Some(b2), Some(b3)) = (
            skel.find(&format!("{dname}_1_{suf}")),
            skel.find(&format!("{dname}_2_{suf}")),
            skel.find(&format!("{dname}_3_{suf}")),
        ) else {
            continue;
        };
        let seg1 = unit_or(math3::sub(skel.tails[b1], skel.heads[b1]), distal);
        let flex_axis = unit_or(math3::cross(seg1, palmar), base_flex);
        f.rot(b1, qaxis(flex_axis, MCP_DEG[di]));
        f.rot(b2, qaxis(flex_axis, PIP_DEG[di]));
        f.rot(b3, qaxis(flex_axis, DIP_DEG[di]));
    }

    // Relaxed athletic thumb tuck alongside the radial face of the curled index finger.
    if let (Some(t1), Some(t2), Some(t3)) = (
        skel.find(&format!("thumb_1_{suf}")),
        skel.find(&format!("thumb_2_{suf}")),
        skel.find(&format!("thumb_3_{suf}")),
    ) {
        let t1_dir = unit_or(math3::sub(skel.tails[t1], skel.heads[t1]), distal);
        let thumb_in = unit_or(math3::add(math3::scale(palmar, 0.65), math3::scale(radial, -0.76)), palmar);
        let t_flex = unit_or(math3::cross(t1_dir, thumb_in), base_flex);
        f.rot(t1, qaxis(t_flex, 16.0));
        f.rot(t2, qaxis(t_flex, 24.0));
        f.rot(t3, qaxis(t_flex, 22.0));
    }
}

pub(super) fn gait(o: &mut Obj, skel: &Skeleton, body: &Body, times: &[f32], duration: f32, idle: bool, looping: LoopMode) -> Result<Out, AnimError> {
    let style_str = o.str("style")?;
    let turn_deg_opt = match o.get("turn_deg") {
        Some(v) => Some(num(v, &o.at("turn_deg"), -360.0, 360.0)?),
        None => None,
    };
    let pat = match o.str("pattern")? {
        None => None,
        Some(name) => {
            let p = gait_patterns::pattern(name).ok_or_else(|| err(&o.at("pattern"), AnimErrorCode::UnknownName, format!("unknown gait pattern '{name}' ({})", gait_patterns::pattern_names())))?;
            if !p.accepts_legs(body.legs.len()) {
                return Err(err(&o.at("pattern"), AnimErrorCode::OutOfRange, format!("pattern '{}' requires {} legs, got {}", p.name, pattern_leg_hint(p), body.legs.len())).with_numbers(body.legs.len() as f64, p.phases.len() as f64));
            }
            Some(p)
        }
    };
    let froude = match o.get("froude") {
        Some(v) => Some(num(v, &o.at("froude"), 0.01, 20.0)?),
        None => None,
    };
    let stride_law = match o.str("stride_law")? {
        None => StrideLaw::Cursorial,
        Some(name) => StrideLaw::parse(name).ok_or_else(|| {
            err(
                &o.at("stride_law"),
                AnimErrorCode::UnknownName,
                format!("unknown stride_law '{name}' (cursorial, non_cursorial, elephant)"),
            )
        })?,
    };
    let hip_height_opt = match o.get("hip_height") {
        Some(v) => Some(num(v, &o.at("hip_height"), 0.01, 100.0)?),
        None => None,
    };
    let spine_flex_opt = match o.get("spine_flex") {
        Some(v) => Some(num(v, &o.at("spine_flex"), -90.0, 90.0)?),
        None => None,
    };
    let spine_lateral_opt = match o.get("spine_lateral") {
        Some(v) => Some(num(v, &o.at("spine_lateral"), -90.0, 90.0)?),
        None => None,
    };
    let has_duties_spec = o.get("duties").is_some();
    let enhanced = body.enhanced || pat.is_some() || froude.is_some() || stride_law != StrideLaw::Cursorial || has_duties_spec || hip_height_opt.is_some() || spine_flex_opt.is_some() || spine_lateral_opt.is_some() || style_str.is_some() || turn_deg_opt.is_some();

    if !enhanced {
        return gait_legacy(o, skel, body, times, duration, idle);
    }

    if let Some(st) = style_str {
        if !matches!(st, "measured" | "human_walk" | "human_run" | "turn" | "stairs") {
            return Err(err(&o.at("style"), AnimErrorCode::UnknownName, format!("unknown gait style '{st}' (measured, human_walk, human_run, turn, stairs)")));
        }
    }
    if style_str == Some("turn") {
        return gait_turn(o, skel, body, times, duration, looping, turn_deg_opt.unwrap_or(90.0), hip_height_opt);
    }

    let leg_entries: Vec<(&str, V3)> = body.legs.iter().map(|l| {
        let root = l.coxa.unwrap_or(l.thigh);
        (skel.names[root].as_str(), skel.heads[root])
    }).collect();
    let keys = gait_patterns::classify_legs(&leg_entries);
    let duties_from_spec = parse_duties(o, &keys)?;

    let hip_h = hip_height_opt.unwrap_or_else(|| body.hip_height(skel));
    let leg_ref = body.mean_leg_length();
    let walk_class = match style_str {
        Some("human_walk" | "stairs") => true,
        Some("human_run") => false,
        _ => pat.map_or_else(|| froude.is_none_or(|fr| fr < 0.5), |p| p.walk),
    };
    let cycle = if idle { None } else { froude.map(|fr| gait_patterns::froude_cycle_for(fr, hip_h, walk_class, stride_law)) };

    let stride = if idle {
        0.0
    } else if let Some(v) = o.get("stride") {
        num(v, &o.at("stride"), 0.0, 50.0)?
    } else if let Some(c) = cycle {
        c.stride
    } else if style_str == Some("stairs") {
        0.70 * hip_h
    } else {
        return Err(err(&o.at("stride"), AnimErrorCode::MissingField, "missing \"stride\" (or give \"froude\")"));
    };

    let duty_given = o.get("duty").is_some();
    let default_duty_for_style = match style_str {
        Some("human_walk") => human_curves::WALK_DEFAULT_DUTY,
        Some("human_run") => human_curves::RUN_DEFAULT_DUTY,
        Some("stairs") => 0.62,
        _ => pat.map_or(0.6, |p| p.default_duty),
    };
    let duty_scalar = o.num("duty", default_duty_for_style, 0.15, 0.95)?;
    let phases: Vec<f32> = body
        .legs
        .iter()
        .enumerate()
        .map(|(i, l)| match pat {
            Some(p) if !l.phase_explicit => {
                let table = p.phases_for(body.legs.len());
                table.iter().find(|&&(k, _)| k == keys[i]).map_or(l.phase, |&(_, ph)| ph)
            }
            _ => l.phase,
        })
        .collect();
    let duties: Vec<f32> = body
        .legs
        .iter()
        .enumerate()
        .map(|(i, l)| {
            l.duty
                .or_else(|| duties_from_spec.as_ref().map(|ds| ds[i]))
                .or_else(|| duty_given.then_some(duty_scalar))
                .or(match style_str {
                    Some("human_walk") => Some(human_curves::WALK_DEFAULT_DUTY),
                    Some("human_run") => Some(human_curves::RUN_DEFAULT_DUTY),
                    Some("stairs") => Some(0.62),
                    _ => None,
                })
                .or_else(|| cycle.map(|c| if gait_patterns::is_fore_key(keys[i]) { c.duty_fore } else { c.duty_hind }))
                .or_else(|| pat.map(|p| p.default_duty))
                .unwrap_or(0.6)
        })
        .collect();
    let mean_duty = if duties.is_empty() { duty_scalar } else { duties.iter().sum::<f32>() / duties.len() as f32 };
    let human_style = if idle {
        None
    } else {
        match style_str {
            Some("human_walk") => Some(HumanStyle::Walk),
            Some("human_run") => Some(HumanStyle::Run),
            Some("stairs") => Some(HumanStyle::Stairs),
            Some("measured") => Some(if mean_duty >= 0.5 { HumanStyle::Walk } else { HumanStyle::Run }),
            _ => None,
        }
    };
    let is_hop = pat.is_some_and(|p| p.name == "hop");
    let is_asym = pat.is_some_and(|p| p.asymmetrical);
    let is_splayed = pat.is_some_and(GaitPattern::uses_leg_length) || body.legs.iter().any(|l| matches!(l.solver, LegSolver::Four(_)));
    let walk = match human_style {
        Some(HumanStyle::Walk | HumanStyle::Stairs) => true,
        Some(HumanStyle::Run) => false,
        _ => pat.map_or(mean_duty >= 0.5, |p| p.walk),
    };

    let clear_def = match human_style {
        Some(HumanStyle::Walk | HumanStyle::Stairs) => 0.055,
        Some(HumanStyle::Run) => 0.055,
        None => if mean_duty >= 0.5 { 0.10 } else { 0.05 },
    };
    let clear = o.num("clear", clear_def, 0.0, 0.4)?;
    let lift_def = if idle {
        0.0
    } else if matches!(human_style, Some(HumanStyle::Stairs)) {
        (0.24 * hip_h).clamp(0.10_f32.min(0.45 * leg_ref), 0.35)
    } else if matches!(human_style, Some(HumanStyle::Run)) {
        (0.18 * hip_h).clamp(0.05_f32.min(0.45 * leg_ref), 0.35)
    } else if matches!(human_style, Some(HumanStyle::Walk)) {
        (0.085 * hip_h).clamp(0.045_f32.min(0.45 * leg_ref), 0.18)
    } else if is_hop {
        (0.25 * hip_h).clamp(0.045_f32.min(0.45 * leg_ref), 0.5)
    } else if is_splayed {
        (0.20 * leg_ref).clamp(0.045_f32.min(0.45 * leg_ref), 0.35)
    } else {
        (0.16 * hip_h).clamp(0.045_f32.min(0.45 * leg_ref), 0.35)
    };
    let lift = o.num("lift", lift_def, 0.0, 3.0)?;
    let bounce_def = if idle {
        (0.0015 * hip_h).clamp(0.0005, 0.0015)
    } else if matches!(human_style, Some(HumanStyle::Walk)) {
        (0.022 * hip_h).clamp(0.008, 0.045)
    } else if matches!(human_style, Some(HumanStyle::Run)) {
        (0.052 * hip_h).clamp(0.016, 0.095)
    } else if matches!(human_style, Some(HumanStyle::Stairs)) {
        (0.032 * hip_h).clamp(0.010, 0.065)
    } else if is_hop {
        (0.22 * hip_h).clamp(0.02, 0.40)
    } else if is_splayed {
        (0.015 * hip_h).clamp(0.002, 0.03)
    } else if is_asym {
        (0.05 * hip_h).clamp(0.01, 0.15)
    } else {
        (0.03 * hip_h).clamp(0.005, 0.10)
    };
    let bounce = o.num("bounce", bounce_def, 0.0, 2.0)?;
    let sway_def = if idle {
        (0.0045 * hip_h).clamp(0.001, 0.0045)
    } else if is_splayed || is_hop {
        (0.005 * hip_h).clamp(0.001, 0.01)
    } else if matches!(human_style, Some(HumanStyle::Run)) {
        (0.010 * hip_h).clamp(0.002, 0.025)
    } else {
        (0.015 * hip_h).clamp(0.002, 0.04)
    };
    let sway = o.num("sway", sway_def, 0.0, 2.0)?;
    let roll_def = if idle {
        0.4
    } else {
        match human_style {
            Some(HumanStyle::Walk | HumanStyle::Stairs) => human_curves::WALK_PELVIS_OBLIQUITY_DEG,
            Some(HumanStyle::Run) => 3.5,
            _ => if is_splayed || is_hop { 1.0 } else if body.legs.len() >= 4 { 2.5 } else { 4.0 },
        }
    };
    let roll = o.num("roll", roll_def, -60.0, 60.0)?;
    let twist_def = match human_style {
        Some(HumanStyle::Walk | HumanStyle::Stairs) => human_curves::WALK_PELVIS_ROT_DEG,
        Some(HumanStyle::Run) => 5.5,
        _ => if idle || is_splayed || is_hop { 0.0 } else if body.legs.len() >= 4 { 3.0 } else { 6.0 },
    };
    let twist = o.num("twist", twist_def, -60.0, 60.0)?;
    let lean_def = match human_style {
        Some(HumanStyle::Run) => 7.0,
        Some(HumanStyle::Stairs) => 8.0,
        _ => 0.0,
    };
    let lean = o.num("lean", lean_def, -80.0, 80.0)?;
    let nod = o.num("nod", if idle || is_splayed { 1.0 } else { 3.0 }, -45.0, 45.0)?;
    let limp = o.num("limp", 0.0, 0.0, 1.0)?;
    let breathe = o.num("breathe", if idle { 2.5 } else { 0.0 }, 0.0, 30.0)?;
    let breathe_scale = o.num("breathe_scale", if idle { 0.02 } else { 0.0 }, 0.0, 0.3)?;
    let breaths = o.num("breaths", 1.0, 0.0, 32.0)?;
    let look = o.num("look", 0.0, -90.0, 90.0)?;
    let spine_flex = spine_flex_opt.unwrap_or_else(|| if idle { 0.0 } else { pat.map_or(0.0, |p| p.spine_flex_deg) });
    let spine_lateral = spine_lateral_opt.unwrap_or_else(|| if idle { 0.0 } else { pat.map_or(0.0, |p| p.spine_lateral_deg) });
    let fixed_crouch = match o.get("crouch") {
        Some(v) => Some(num(v, &o.at("crouch"), 0.0, max_crouch(skel, body))?),
        None => None,
    };
    let step_name = match o.get("footstep") {
        None => (!idle).then(|| "footstep".to_string()),
        Some(Json::Bool(false)) => None,
        Some(Json::Str(s)) if !s.is_empty() => Some(s.clone()),
        Some(_) => return Err(err(&o.at("footstep"), AnimErrorCode::WrongType, "an event name, or false for none")),
    };
    if breaths != specula_core::dmath::round(breaths) {
        return Err(err(&o.at("breaths"), AnimErrorCode::OutOfRange, "breaths per loop must be a whole number"));
    }

    let s0 = phases.first().copied().unwrap_or(0.0);
    let d0 = duties.first().copied().unwrap_or(mean_duty);
    let side0 = body.legs.first().map_or(1.0, |l| if l.ankle[0] < 0.0 { -1.0 } else { 1.0 });
    // Lumbar/thoracic split: bend across spine bones below the pectoral girdle (chest, where
    // forelegs attach) and counter-rotate above it so shoulders and head stay level.
    let split = if body.spine.is_empty() {
        0
    } else {
        let pectoral = body.legs.iter().filter_map(|l| skel.parents[l.coxa.unwrap_or(l.thigh)]).filter_map(|p| body.spine.iter().position(|&sb| sb == p as usize)).min();
        match pectoral {
            Some(idx) if idx > 0 => idx,
            _ => body.spine.len().div_ceil(2),
        }
    };
    let rest_spine = body.spine.len().saturating_sub(split);

    let mean_reach = if body.legs.is_empty() {
        hip_h
    } else {
        body.legs.iter().map(|l| l.reach_len).sum::<f32>() / body.legs.len() as f32
    };
    let (mean_l1, mean_l2, mean_rest_leg_h, mean_fg) = if body.legs.is_empty() {
        (
            0.5 * hip_h,
            0.5 * hip_h,
            hip_h,
            FootGeom { ankle_h: 0.06 * hip_h, toe_fwd: 0.18 * hip_h, heel_back: 0.07 * hip_h },
        )
    } else {
        let nf = body.legs.len() as f32;
        let l1 = body.legs.iter().map(|l| math3::length(l.a)).sum::<f32>() / nf;
        let l2 = body.legs.iter().map(|l| math3::length(l.b)).sum::<f32>() / nf;
        let rh = body.legs.iter().map(|l| (skel.heads[l.thigh][1] - l.plant[1]).max(0.1)).sum::<f32>() / nf;
        let ah = body.legs.iter().map(|l| l.plant[1].max(0.04 * hip_h)).sum::<f32>() / nf;
        let tf = body
            .legs
            .iter()
            .map(|l| {
                // Human foot bones end at the metatarsal ball (`homo.rs`), while the skinned
                // forefoot sole extends ~1.45x further forward (~0.21 * hip_h).
                let bz = l
                    .foot
                    .map_or(0.14 * hip_h, |fb| (skel.tails[fb][2] - skel.heads[fb][2]).abs().max(0.10 * hip_h));
                (bz * 1.45).max(0.20 * hip_h).min(0.26 * hip_h)
            })
            .sum::<f32>()
            / nf;
        (l1, l2, rh, FootGeom { ankle_h: ah, toe_fwd: tf, heel_back: (0.24 * tf).max(0.048 * hip_h) })
    };
    // Per-leg stance Z center bias aligning the constant-speed stance sweep to Nuckols 2020's
    // sagittal hip/knee trajectory (mean of `fk_dz(p)` over effective stance `[0, d_eff]`).
    let human_z_biases: Vec<f32> = body
        .legs
        .iter()
        .enumerate()
        .map(|(i, l)| match human_style {
            Some(hs) => {
                let (l1, l2) = (math3::length(l.a), math3::length(l.b));
                let d_eff = human_effective_duty(hs, duties[i]);
                let samples = 16usize;
                let mut sum = 0.0f32;
                for k in 0..=samples {
                    let p = d_eff * (k as f32 / samples as f32);
                    let (dz, _) = human_curves::fk_ankle_offset(l1, l2, sample_human(hs, p));
                    sum += dz;
                }
                let mean_dz = sum / (samples + 1) as f32;
                let lim_hi = if hs == HumanStyle::Stairs { 0.20 * (l1 + l2) } else { 0.04 * (l1 + l2) };
                mean_dz.clamp(-0.14 * (l1 + l2), lim_hi)
            }
            None => 0.0,
        })
        .collect();
    let human_pelvis_tilt = match human_style {
        Some(HumanStyle::Walk) => human_curves::WALK_PELVIS_TILT_DEG,
        Some(HumanStyle::Run) => 8.5,
        Some(HumanStyle::Stairs) => 9.5,
        _ => 0.0,
    };

    let make_with_drop = |t: f32, crouch: f32, extra_drop: f32| -> Frame {
        let s = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());
        let m = s - s0 - d0 * 0.5;
        let w1 = 0.5 - 0.5 * cos_turns(m);
        let u_half = frac(2.0 * (s - s0));
        let z_bias0 = human_z_biases.first().copied().unwrap_or(0.0);
        let y_hip_human = human_style.map(|hs| {
            human_hip_above_plant(hs, u_half, d0, stride, z_bias0, (mean_l1, mean_l2), mean_fg) - extra_drop
        });
        let roll_z = roll * side0 * cos_turns(m) * (1.0 + limp * w1);
        let hip_half_x = body
            .legs
            .first()
            .zip(body.pelvis)
            .map_or(0.0, |(l, p)| (skel.heads[l.thigh][0] - skel.heads[p][0]).abs());
        // Vertical offset of the active stance hip joint caused by pelvic obliquity (`roll_z`).
        let dy_roll_stance = hip_half_x * specula_core::dmath::sin((roll * cos_turns(m).abs()).to_radians());
        let vert = if is_hop && !idle {
            let p = frac(s - s0);
            if p < d0 {
                -0.35 * bounce * specula_core::dmath::sin(std::f32::consts::PI * p / d0.max(1e-4)) - crouch
            } else {
                let q = (p - d0) / (1.0 - d0).max(1e-4);
                bounce * 4.0 * q * (1.0 - q) - crouch
            }
        } else if is_asym && !idle {
            // Asymmetrical gaits (canter, gallop, bound): one vertical cycle per stride.
            -bounce * cos_turns(m) - limp * bounce * 2.5 * w1 * w1 - crouch
        } else if let Some(yh) = y_hip_human.filter(|_| !idle) {
            (yh - mean_rest_leg_h) - dy_roll_stance - limp * bounce * 2.5 * w1 * w1 - crouch
        } else if idle {
            // Downward-only subtle breathing settle (`[-bounce, 0]`) so standing idle never
            // lifts the pelvis above rest leg reach or induces an unwanted knee squat.
            -bounce * (0.5 - 0.5 * cos_turns(2.0 * m)) - limp * bounce * 2.5 * w1 * w1 - crouch
        } else {
            bounce * cos_turns(2.0 * m) * if walk { 1.0 } else { -1.0 } - limp * bounce * 2.5 * w1 * w1 - crouch
        };
        let lateral = sway * side0 * cos_turns(m) * (1.0 + 0.8 * limp * w1);
        let yaw = -twist * side0 * sin_turns(m);
        // Sagittal spine flexion/extension (C2 §4) and lateral standing wave (C6 §5).
        let flex = if !body.spine.is_empty() { spine_flex * cos_turns(s - s0 + 0.05) } else { 0.0 };
        let lat_wave = if !body.spine.is_empty() { spine_lateral * sin_turns(s - s0) } else { 0.0 };
        if let Some(p) = body.pelvis {
            f.mov(p, [lateral, vert, 0.0]);
            f.rot(p, qeuler([human_pelvis_tilt - 0.5 * flex, yaw - 0.5 * lat_wave, roll_z]));
        }
        let ns = body.spine.len().max(1) as f32;
        let breath = sin_turns(breaths * s);
        let trunk_counter_yaw = match human_style {
            Some(HumanStyle::Walk | HumanStyle::Stairs) => -(human_curves::WALK_TRUNK_ROT_DEG / twist.abs().max(1.0)).clamp(0.9, 1.6),
            Some(HumanStyle::Run) => -1.35,
            _ => -0.9,
        };
        for (k, &b) in body.spine.iter().enumerate() {
            let last = k + 1 == body.spine.len();
            let bob = 0.25 * bounce * 40.0 * cos_turns(2.0 * m + 0.1) * if walk { 1.0 } else { -1.0 };
            let flex_k = if k < split { flex / split.max(1) as f32 } else { -0.5 * flex / rest_spine.max(1) as f32 };
            let lat_k = if k < split { lat_wave / split.max(1) as f32 } else { -0.5 * lat_wave / rest_spine.max(1) as f32 };
            let tilt_comp = -0.5 * human_pelvis_tilt / ns;
            f.rot(b, qeuler([lean / ns + tilt_comp + bob / ns + flex_k - if last { breathe * breath } else { 0.0 }, trunk_counter_yaw * yaw / ns + lat_k, -0.6 * roll_z / ns]));
            if last && breathe_scale > 0.0 {
                f.scale(b, [1.0 + breathe_scale * breath, 1.0 + 0.5 * breathe_scale * breath, 1.0 + breathe_scale * breath]);
            }
        }
        if let Some(h) = body.head {
            let head_flex = if rest_spine == 0 { -0.5 * flex } else { 0.0 };
            let head_lat = if rest_spine == 0 { -0.5 * lat_wave } else { 0.0 };
            f.rot(h, qeuler([-0.5 * lean - 0.5 * human_pelvis_tilt + head_flex + nod * cos_turns(2.0 * m - 0.15), 0.4 * yaw + head_lat + look * sin_turns(s), -0.5 * roll_z]));
        }
        for a in &body.arms {
            let c = cos_turns(s - a.phase - a.lag);
            let default_auto_arm = (a.swing - 12.0).abs() < 1e-3 && (a.bend - 10.0).abs() < 1e-3;
            let (arm_swing, elbow_deg) = match human_style {
                Some(HumanStyle::Walk | HumanStyle::Stairs) if default_auto_arm => {
                    // Killeen et al. 2017 (H10-2, CC0): 31.2° shoulder ROM, 26.8° elbow ROM.
                    let sw = 0.5 * human_curves::WALK_SHOULDER_ROM_DEG;
                    let el = (human_curves::WALK_ELBOW_BASE_DEG + 0.5 * human_curves::WALK_ELBOW_ROM_DEG * c).max(1.0);
                    (sw, el)
                }
                Some(HumanStyle::Run) if default_auto_arm => {
                    // Running bent-arm swing (engine own: H10 notes Killeen is walking only).
                    (36.0, 68.0 + 20.0 * c)
                }
                _ => (a.swing, a.bend * (0.7 + 0.3 * c)),
            };
            let eff_adduct = resolved_arm_adduct(skel, body, a, 12.0);
            apply_arm_pose(&mut f, skel, a, arm_swing * c, elbow_deg, a.roll * cos_turns(m - a.lag) * side0, eff_adduct);
            if matches!(human_style, Some(HumanStyle::Run)) {
                apply_run_semi_fist_hands(&mut f, skel, a);
            }
        }
        for (i, l) in body.legs.iter().enumerate() {
            let d_i = duties[i];
            let stance_i = stride * d_i;
            let p = frac(s - phases[i]);
            let z_bias = human_z_biases[i];
            // Narrow wide A-pose splay into a natural sagittal gait track on measured human clips
            // while keeping X strictly constant through stance (zero lateral foot sliding).
            let foot_x = if human_style.is_some() {
                let hip_x = skel.heads[l.thigh][0];
                hip_x + 0.25 * (l.plant[0] - hip_x)
            } else {
                l.plant[0]
            };
            let (dz, y, pitch) = if idle {
                (0.0, 0.0, 0.0)
            } else if let Some(hs) = human_style {
                let (l1, l2) = (math3::length(l.a), math3::length(l.b));
                let ankle_h = l.plant[1].max(0.04 * hip_h);
                let bone_z = l
                    .foot
                    .map_or(0.14 * hip_h, |fb| (skel.tails[fb][2] - skel.heads[fb][2]).abs().max(0.10 * hip_h));
                let toe_stance = (bone_z * 1.32).max(0.18 * hip_h).min(0.24 * hip_h);
                let toe_swing = (bone_z * 1.54).max(0.21 * hip_h).min(0.235 * hip_h);
                let fg_stance = FootGeom { ankle_h, toe_fwd: toe_stance, heel_back: (0.24 * toe_stance).max(0.048 * hip_h) };
                let fg_swing = FootGeom { ankle_h, toe_fwd: toe_swing, heel_back: (0.38 * toe_swing).max(0.090 * hip_h) };
                let rest_leg_h = (skel.heads[l.thigh][1] - l.plant[1]).max(0.1);
                let dy_roll_i = body
                    .pelvis
                    .map_or(0.0, |p_b| (skel.heads[l.thigh][0] - skel.heads[p_b][0]) * specula_core::dmath::sin(roll_z.to_radians()));
                let y_hip_here = rest_leg_h + vert + dy_roll_i;
                let d_eff = if limp > 0.05 { d_i } else { human_effective_duty(hs, d_i) };
                let stance_eff = stride * d_eff;
                if p < d_eff {
                    let dz = stance_eff * (0.5 - p / d_eff) + z_bias;
                    // For high-duty limping/shambling walks (e.g. zombie duty 0.68 > Nuckols 0.61),
                    // scale stance phase onto Nuckols's grounded [0, 0.56] stance window so the
                    // planted foot never samples swing-phase toe-off pitch while still in stance.
                    let p_st = if hs == HumanStyle::Walk && d_eff > 0.58 {
                        p * (0.56 / d_eff)
                    } else {
                        p
                    };
                    let (y, pitch) = human_stance_y_pitch(hs, p_st, dz, y_hip_here, l1, l2, fg_stance);
                    (dz, y, pitch)
                } else {
                    let q = (p - d_eff) / (1.0 - d_eff);
                    let clear_lo = clear;
                    let clear_hi = match hs {
                        HumanStyle::Walk if limp <= 0.05 => 0.095_f32.max(clear),
                        HumanStyle::Run => 0.045_f32.min(clear),
                        _ => clear,
                    };
                    let z_h = swing_z_asym(q, stance_eff, d_eff, clear_lo, clear_hi) + z_bias;
                    let js = sample_human(hs, p);
                    let (fk_dz, fk_dy) = human_curves::fk_ankle_offset(l1, l2, js);
                    let ramp_lo = 0.08_f32;
                    let ramp_hi = 0.06_f32;
                    let blend = smoothstep(((q - clear_lo) / ramp_lo).clamp(0.0, 1.0))
                        * smoothstep(((1.0 - clear_hi - q) / ramp_hi).clamp(0.0, 1.0));
                    let dz = z_h + (fk_dz - z_h) * blend;

                    let s_up = specula_core::dmath::sin(std::f32::consts::PI * q);
                    let riser_boost = if hs == HumanStyle::Stairs { 0.08 * hip_h * s_up } else { 0.0 };
                    let fk_y = (y_hip_here + fk_dy).max(0.0) + riser_boost;
                    // Toe-off boundary rises swiftly to 4.8 cm by `q = clear_lo`, holds 3.3 cm
                    // through mid-swing, and descends cleanly inside `[1 - clear_hi, 1]` where
                    // `swing_z_asym` already matches `-v` ground speed (zero sliding!).
                    let env_lo = smoothstep((q / clear_lo.max(1e-4)).clamp(0.0, 1.0));
                    let env_hi = smoothstep(((1.0 - q) / clear_hi.max(1e-4)).clamp(0.0, 1.0));
                    let mid_relax = smoothstep(((q - clear_lo) / 0.14).clamp(0.0, 1.0));
                    let term_taper = if hs == HumanStyle::Walk && limp <= 0.05 {
                        1.0 - 0.70 * smoothstep(((q - (1.0 - clear_hi - 0.005)) / 0.075).clamp(0.0, 1.0))
                    } else {
                        1.0
                    };
                    let target_clear = (0.048 - 0.015 * mid_relax) * term_taper;
                    let clear_env = 0.002 + (target_clear - 0.002).max(0.0) * env_lo * env_hi;
                    // Preserve endpoint continuity with stance at q = 0 (toe-off) and q = 1 (heel-strike).
                    let (y_end, _) = human_stance_y_pitch(hs, d_eff, -0.5 * stance_eff + z_bias, y_hip_here, l1, l2, fg_stance);
                    let (y_start, _) = human_stance_y_pitch(hs, 0.0, 0.5 * stance_eff + z_bias, y_hip_here, l1, l2, fg_stance);
                    let y_cont = if q < clear_lo {
                        let w = smoothstep((q / clear_lo.max(1e-4)).clamp(0.0, 1.0));
                        y_end + (fk_y - y_end) * w
                    } else if q > 1.0 - clear_hi {
                        let w = smoothstep(((1.0 - q) / clear_hi.max(1e-4)).clamp(0.0, 1.0));
                        y_start + (fk_y - y_start) * w
                    } else {
                        fk_y
                    };
                    let shin_est = solved_shin_deg(dz, (y_hip_here - y_cont).max(0.05), l1, l2);
                    let raw_p = human_pitch_for_shin(hs, js, shin_est);
                    let sr_raw = sole_rise(raw_p, fg_swing);
                    // Allow gentle ankle lift (+2.2 cm) only in early/mid swing; in terminal swing
                    // (`q > 0.70`) hold `y` down at `max(y_cont, clear_env)` so the knee extends
                    // naturally to heel strike instead of spiking.
                    let late_fade = if hs == HumanStyle::Walk && limp <= 0.05 {
                        smoothstep(((0.76 - q) / 0.14).clamp(0.0, 1.0))
                    } else {
                        env_hi
                    };
                    let lift_allow = 0.022 * late_fade;
                    let need_y = sr_raw + clear_env;
                    let max_y = (y_hip_here - 0.08 * (l1 + l2)).max(clear_env);
                    let mut y = if y_cont >= need_y {
                        y_cont.min(max_y)
                    } else {
                        need_y.min(y_cont + lift_allow).max(clear_env).min(max_y)
                    };
                    // Ensure `(dz, y_hip_here - y)` stays inside two-bone reach (`0.995` on walk
                    // allows natural terminal-swing knee extension; `0.978` on run keeps high-Froude
                    // flight comfortably inside 3D reach with pelvis tilt/roll/yaw).
                    let reach_lim = if hs == HumanStyle::Run { 0.978 } else { 0.995 } * (l1 + l2);
                    let dx_lat = foot_x - skel.heads[l.thigh][0];
                    let horiz2 = dz * dz + dx_lat * dx_lat;
                    if horiz2 < reach_lim * reach_lim {
                        let max_dy = (reach_lim * reach_lim - horiz2).sqrt();
                        let min_y_reach = (y_hip_here - max_dy).max(0.0);
                        if y < min_y_reach {
                            y = min_y_reach.min(max_y);
                        }
                    }
                    let shin_final = solved_shin_deg(dz, (y_hip_here - y).max(0.05), l1, l2);
                    let raw_p_final = human_pitch_for_shin(hs, js, shin_final);
                    // Inside `[1 - clear_hi, 1]` the foot is already ground-speed-matched (`-v`),
                    // so only ground penetration (`>= 1 mm`) needs guarding, keeping exact heel-strike dorsiflexion.
                    let pitch_floor = if q >= 1.0 - clear_hi { 0.001 } else { clear_env };
                    let pitch = clamp_pitch_for_sole(raw_p_final, y, pitch_floor, fg_swing);
                    (dz, y, pitch)
                }
            } else if p < d_i {
                (stance_i * (0.5 - p / d_i), 0.0, 0.0)
            } else {
                let q = (p - d_i) / (1.0 - d_i);
                // Steep quartic lift profile (`1 - (1 - sin(pi*q))^4`) clears `contact_m` before
                // the Hermite accelerates forward at `q = clear`, preventing gallop/trot skating.
                let s_up = specula_core::dmath::sin(std::f32::consts::PI * q);
                let t_up = 1.0 - s_up;
                let t2 = t_up * t_up;
                let up = 1.0 - t2 * t2;
                let z = swing_z(q, stance_i, d_i, clear);
                let has_end = match &l.solver {
                    LegSolver::Two => true,
                    LegSolver::Three(ch) => ch.end.is_some(),
                    LegSolver::Four(ch) => ch.leg.end.is_some(),
                };
                let pitch_deg = if has_end {
                    let base = match l.posture {
                        FootPosture::Plantigrade => -14.0,
                        FootPosture::Digitigrade => -10.0,
                        FootPosture::Unguligrade => -6.0,
                    };
                    base * up * (lift * l.lift / 0.1).min(1.0)
                } else {
                    0.0
                };
                (z, lift * l.lift * up, pitch_deg)
            };
            let foot_z0 = if human_style.is_some() {
                skel.heads[l.thigh][2]
            } else if !idle && !is_splayed && stride > 0.0 && body.legs.len() >= 4 && l.metapodial.is_some() {
                l.scapula.map_or(skel.heads[l.thigh][2], |sc| skel.heads[sc][2])
            } else {
                l.plant[2]
            };
            f.feet[i] = Some(([foot_x, l.plant[1] + y, foot_z0 + dz], pitch));
        }
        apply_wobbles(&mut f, body, s);
        f
    };

    let make = |t: f32, crouch: f32| make_with_drop(t, crouch, 0.0);
    let (frames, _crouch) = match fixed_crouch {
        Some(c) => solve_all(skel, body, &|t, _| make(t, c), times, false, "crouch")?,
        None if human_style.is_some() => {
            // Keep Nuckols 2020 hip height unmodified whenever legs stay inside 1.012 reach
            // (two-bone IK smoothly straightens tiny <=1% heel-strike peaks without crouching the
            // entire cycle); only add minimal drop if a high-Froude stride genuinely overstretches.
            let mut drop = 0.0f32;
            let drop_limit = max_crouch(skel, body);
            let mut solved = None;
            for _ in 0..10 {
                let mut trial: Vec<Frame> = times.iter().map(|&t| make_with_drop(t, 0.0, drop)).collect();
                let worst = trial.iter_mut().map(|f| solve(skel, body, f)).fold(0.0f32, f32::max);
                if worst <= 1.005 {
                    solved = Some(trial);
                    break;
                }
                let next = drop + ((worst - 0.998) * mean_reach).max(0.003);
                if next > drop_limit {
                    break;
                }
                drop = next;
            }
            match solved {
                Some(tr) => (tr, 0.0),
                None => super::solve_all_with_reach(
            skel,
            body,
            &make,
            times,
            true,
            if idle { super::IDLE_MAX_REACH } else { super::MAX_REACH },
            "stride",
        )?,
            }
        }
        None => super::solve_all_with_reach(
            skel,
            body,
            &make,
            times,
            true,
            if idle { super::IDLE_MAX_REACH } else { super::MAX_REACH },
            "stride",
        )?,
    };
    let events = match step_name {
        Some(nm) => footstep_events(body, skel, &phases, duration, &nm, 0.0),
        None => Vec::new(),
    };
    let gait_meta = (!idle && (pat.is_some() || froude.is_some())).then(|| GaitMeta {
        pattern: pat.map(|p| p.name.to_string()),
        froude,
        hip_height: Some(hip_h),
        legs: body
            .legs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let ph = frac(phases[i]);
                FootfallSpec { bone: skel.names[l.contact_bone].clone(), phase: if ph >= 1.0 { 0.0 } else { ph }, duty: duties[i] }
            })
            .collect(),
    });
    Ok(Out { looping: LoopMode::Loop, distance: stride, events, curves: Vec::new(), frames, gait: gait_meta, off_ground: false })
}

/// In-place 2-step pivot turn (`"style": "turn"`): pelvis turns smoothly by `turn_deg` around +Y
/// while feet alternate cleanly between planted stance (zero sliding) and lifted circular arc
/// steps to the rotated footprint.
#[allow(clippy::too_many_arguments)]
fn gait_turn(
    o: &mut Obj,
    skel: &Skeleton,
    body: &Body,
    times: &[f32],
    duration: f32,
    looping: LoopMode,
    turn_deg: f32,
    hip_height_opt: Option<f32>,
) -> Result<Out, AnimError> {
    let hip_h = hip_height_opt.unwrap_or_else(|| body.hip_height(skel));
    let lift = o.num("lift", (0.09 * hip_h).clamp(0.035, 0.22), 0.0, 2.0)?;
    let lean = o.num("lean", 0.0, -45.0, 45.0)?;
    let fixed_crouch = match o.get("crouch") {
        Some(v) => Some(num(v, &o.at("crouch"), 0.0, max_crouch(skel, body))?),
        None => None,
    };
    let step_name = match o.get("footstep") {
        None => Some("footstep".to_string()),
        Some(Json::Bool(false)) => None,
        Some(Json::Str(s)) if !s.is_empty() => Some(s.clone()),
        Some(_) => return Err(err(&o.at("footstep"), AnimErrorCode::WrongType, "an event name, or false for none")),
    };
    // Center of support in XZ (pivot point for the turn).
    let (cx, cz) = if body.legs.is_empty() {
        (0.0, 0.0)
    } else {
        let n = body.legs.len() as f32;
        (
            body.legs.iter().map(|l| l.plant[0]).sum::<f32>() / n,
            body.legs.iter().map(|l| l.plant[2]).sum::<f32>() / n,
        )
    };
    let rot_xz = |p: V3, deg: f32| -> V3 {
        let (sn, cs) = specula_core::dmath::sin_cos(deg.to_radians());
        let dx = p[0] - cx;
        let dz = p[2] - cz;
        [cx + dx * cs + dz * sn, p[1], cz - dx * sn + dz * cs]
    };
    let is_loop = looping == LoopMode::Loop;
    let step_arc = |u: f32, t0: f32, t1: f32, a0: f32, a1: f32| -> (f32, f32) {
        if u <= t0 {
            (a0, 0.0)
        } else if u >= t1 {
            (a1, 0.0)
        } else {
            let q = (u - t0) / (t1 - t0);
            let s_up = specula_core::dmath::sin(std::f32::consts::PI * q);
            let t_up = 1.0 - s_up;
            let t2 = t_up * t_up;
            let up = 1.0 - t2 * t2;
            // Clear contact_m before swinging angle, then settle angle before landing.
            let q_ang = smoothstep(((q - 0.10) / 0.80).clamp(0.0, 1.0));
            (a0 + (a1 - a0) * q_ang, up)
        }
    };

    let make = |t: f32, crouch: f32| -> Frame {
        let s = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());
        let (body_yaw, leg_states): (f32, Vec<(f32, f32)>) = if !is_loop {
            let by = turn_deg * smoothstep(s);
            let states = body
                .legs
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    if i % 2 == 1 {
                        step_arc(s, 0.08, 0.46, 0.0, turn_deg)
                    } else {
                        step_arc(s, 0.54, 0.92, 0.0, turn_deg)
                    }
                })
                .collect();
            (by, states)
        } else if s < 0.5 {
            let u = 2.0 * s;
            let by = turn_deg * smoothstep(u);
            let states = body
                .legs
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    if i % 2 == 1 {
                        step_arc(u, 0.08, 0.46, 0.0, turn_deg)
                    } else {
                        step_arc(u, 0.54, 0.92, 0.0, turn_deg)
                    }
                })
                .collect();
            (by, states)
        } else {
            let u = 2.0 * (s - 0.5);
            let by = turn_deg * (1.0 - smoothstep(u));
            let states = body
                .legs
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    if i % 2 == 0 {
                        step_arc(u, 0.08, 0.46, turn_deg, 0.0)
                    } else {
                        step_arc(u, 0.54, 0.92, turn_deg, 0.0)
                    }
                })
                .collect();
            (by, states)
        };

        let any_lift = leg_states.iter().map(|&(_, up)| up).fold(0.0f32, f32::max);
        let vert = -0.015 * hip_h * any_lift - crouch;
        if let Some(p) = body.pelvis {
            f.mov(p, [0.0, vert, 0.0]);
            f.rot(p, qeuler([0.0, body_yaw, 0.0]));
        }
        let ns = body.spine.len().max(1) as f32;
        for &b in &body.spine {
            f.rot(b, qeuler([lean / ns, 0.0, 0.0]));
        }
        if let Some(h) = body.head {
            // Head leads the turn slightly into the target direction.
            let head_lead = if !is_loop {
                0.15 * turn_deg * specula_core::dmath::sin(std::f32::consts::PI * s)
            } else {
                0.0
            };
            f.rot(h, qeuler([-0.5 * lean, head_lead, 0.0]));
        }
        for a in &body.arms {
            let eff_adduct = resolved_arm_adduct(skel, body, a, 12.0);
            apply_arm_pose(&mut f, skel, a, 0.0, 12.0, 0.0, eff_adduct);
        }
        for (i, l) in body.legs.iter().enumerate() {
            let (ang, up) = leg_states[i];
            let mut tgt = rot_xz(l.plant, ang);
            tgt[1] += lift * l.lift * up;
            f.feet[i] = Some((tgt, 0.0));
            f.foot_yaws[i] = ang;
        }
        apply_wobbles(&mut f, body, s);
        f
    };

    let (frames, _crouch) = match fixed_crouch {
        Some(c) => solve_all(skel, body, &|t, _| make(t, c), times, false, "crouch")?,
        None => solve_all(skel, body, &make, times, true, "turn_deg")?,
    };
    let events = match step_name {
        Some(nm) => body
            .legs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let frac_t = if is_loop {
                    if i % 2 == 1 { 0.23 } else { 0.46 }
                } else if i % 2 == 1 {
                    0.46
                } else {
                    0.92
                };
                Event { name: nm.clone(), time: frac_t * duration, data: skel.names[l.contact_bone].clone() }
            })
            .collect(),
        None => Vec::new(),
    };
    Ok(Out { looping, distance: 0.0, events, curves: Vec::new(), frames, gait: None, off_ground: false })
}

/// Original two-bone gait generator, preserved verbatim for bit-exact backward compatibility.
fn gait_legacy(o: &mut Obj, skel: &Skeleton, body: &Body, times: &[f32], duration: f32, idle: bool) -> Result<Out, AnimError> {
    let stride = if idle { 0.0 } else { o.req_num("stride", 0.0, 50.0)? };
    let duty = o.num("duty", 0.6, 0.2, 0.9)?;
    let clear = o.num("clear", if duty >= 0.5 { 0.12 } else { 0.06 }, 0.0, 0.4)?;
    let lift = o.num("lift", if idle { 0.0 } else { 0.1 }, 0.0, 3.0)?;
    let bounce = o.num("bounce", if idle { 0.0014 } else { 0.03 }, 0.0, 2.0)?;
    let sway = o.num("sway", if idle { 0.0045 } else { 0.02 }, 0.0, 2.0)?;
    let roll = o.num("roll", if idle { 0.4 } else { 4.0 }, -60.0, 60.0)?;
    let twist = o.num("twist", if idle { 0.0 } else { 6.0 }, -60.0, 60.0)?;
    let lean = o.num("lean", 0.0, -80.0, 80.0)?;
    let nod = o.num("nod", if idle { 1.0 } else { 3.0 }, -45.0, 45.0)?;
    let limp = o.num("limp", 0.0, 0.0, 1.0)?;
    let breathe = o.num("breathe", if idle { 2.5 } else { 0.0 }, 0.0, 30.0)?;
    let breathe_scale = o.num("breathe_scale", if idle { 0.02 } else { 0.0 }, 0.0, 0.3)?;
    let breaths = o.num("breaths", 1.0, 0.0, 32.0)?;
    let look = o.num("look", 0.0, -90.0, 90.0)?;
    let fixed_crouch = match o.get("crouch") {
        Some(v) => Some(num(v, &o.at("crouch"), 0.0, max_crouch(skel, body))?),
        None => None,
    };
    let step_name = match o.get("footstep") {
        None => (!idle).then(|| "footstep".to_string()),
        Some(Json::Bool(false)) => None,
        Some(Json::Str(s)) if !s.is_empty() => Some(s.clone()),
        Some(_) => return Err(err(&o.at("footstep"), AnimErrorCode::WrongType, "an event name, or false for none")),
    };
    if breaths != specula_core::dmath::round(breaths) {
        return Err(err(&o.at("breaths"), AnimErrorCode::OutOfRange, "breaths per loop must be a whole number"));
    }
    let s0 = body.legs.first().map_or(0.0, |l| l.phase);
    let side0 = body.legs.first().map_or(1.0, |l| if l.ankle[0] < 0.0 { -1.0 } else { 1.0 });
    let walk = duty >= 0.5;
    let stance_len = stride * duty;
    let make = |t: f32, crouch: f32| -> Frame {
        let s = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());
        let m = s - s0 - duty * 0.5; // 0 at leg 0's mid-stance
        let w1 = 0.5 - 0.5 * cos_turns(m); // 1 at the other leg's mid-stance
        let vert = if idle {
            // Downward-only subtle breathing settle (`[-bounce, 0]`) so standing idle stays grounded.
            -bounce * (0.5 - 0.5 * cos_turns(2.0 * m)) - limp * bounce * 2.5 * w1 * w1 - crouch
        } else {
            bounce * cos_turns(2.0 * m) * if walk { 1.0 } else { -1.0 } - limp * bounce * 2.5 * w1 * w1 - crouch
        };
        let lateral = sway * side0 * cos_turns(m) * (1.0 + 0.8 * limp * w1);
        let roll_z = roll * side0 * cos_turns(m) * (1.0 + limp * w1);
        let yaw = -twist * side0 * sin_turns(m);
        if let Some(p) = body.pelvis {
            f.mov(p, [lateral, vert, 0.0]);
            f.rot(p, qeuler([0.0, yaw, roll_z]));
        }
        let ns = body.spine.len().max(1) as f32;
        let breath = sin_turns(breaths * s);
        for (k, &b) in body.spine.iter().enumerate() {
            let last = k + 1 == body.spine.len();
            let bob = 0.25 * bounce * 40.0 * cos_turns(2.0 * m + 0.1) * if walk { 1.0 } else { -1.0 };
            f.rot(b, qeuler([lean / ns + bob / ns - if last { breathe * breath } else { 0.0 }, -0.9 * yaw / ns, -0.6 * roll_z / ns]));
            if last && breathe_scale > 0.0 {
                f.scale(b, [1.0 + breathe_scale * breath, 1.0 + 0.5 * breathe_scale * breath, 1.0 + breathe_scale * breath]);
            }
        }
        if let Some(h) = body.head {
            f.rot(h, qeuler([-0.5 * lean + nod * cos_turns(2.0 * m - 0.15), 0.4 * yaw + look * sin_turns(s), -0.5 * roll_z]));
        }
        for a in &body.arms {
            let c = cos_turns(s - a.phase - a.lag);
            // Keep non-A-pose legacy creatures (e.g. Sepulcra, rest abduction <= 18°) bit-identical;
            // auto-adduct only clearly A-posed rigs (>= 22° rest spread) without explicit `adduct`.
            let eff_adduct = if a.adduct_explicit {
                a.adduct
            } else {
                resolved_arm_adduct(skel, body, a, 22.0)
            };
            if a.adduct_explicit {
                let q = qeuler([-a.swing * c, 0.0, a.roll * cos_turns(m - a.lag) * side0]);
                let q = if eff_adduct != 0.0 {
                    let side = if skel.heads[a.upper][0] < 0.0 { -1.0 } else { 1.0 };
                    qmul(q, qaxis([0.0, 0.0, 1.0], -eff_adduct * side))
                } else {
                    q
                };
                f.rot(a.upper, q);
                if let Some(fo) = a.fore {
                    f.rot(fo, qaxis([1.0, 0.0, 0.0], -a.bend * (0.7 + 0.3 * c)));
                }
            } else if eff_adduct > 0.0 {
                apply_arm_pose(&mut f, skel, a, a.swing * c, a.bend * (0.7 + 0.3 * c), a.roll * cos_turns(m - a.lag) * side0, eff_adduct);
            } else {
                let q = qeuler([-a.swing * c, 0.0, a.roll * cos_turns(m - a.lag) * side0]);
                f.rot(a.upper, q);
                if let Some(fo) = a.fore {
                    f.rot(fo, qaxis([1.0, 0.0, 0.0], -a.bend * (0.7 + 0.3 * c)));
                }
            }
        }
        for (i, l) in body.legs.iter().enumerate() {
            let p = frac(s - l.phase);
            let (dz, y, pitch) = if p < duty {
                (stance_len * (0.5 - p / duty), 0.0, 0.0)
            } else {
                let q = (p - duty) / (1.0 - duty);
                let up = specula_core::dmath::sin(std::f32::consts::PI * q);
                let z = swing_z(q, stance_len, duty, clear);
                (z, lift * l.lift * up, -14.0 * up * (lift * l.lift / 0.1).min(1.0))
            };
            f.feet[i] = Some(([l.plant[0], l.plant[1] + y, l.plant[2] + dz], pitch));
        }
        apply_wobbles(&mut f, body, s);
        f
    };
    let (frames, _crouch) = match fixed_crouch {
        Some(c) => solve_all(skel, body, &|t, _| make(t, c), times, false, "crouch")?,
        None => super::solve_all_with_reach(
            skel,
            body,
            &make,
            times,
            true,
            if idle { super::IDLE_MAX_REACH } else { super::MAX_REACH },
            "stride",
        )?,
    };
    let phases: Vec<f32> = body.legs.iter().map(|l| l.phase).collect();
    let events = match step_name {
        Some(nm) => footstep_events(body, skel, &phases, duration, &nm, 0.0),
        None => Vec::new(),
    };
    Ok(Out { looping: LoopMode::Loop, distance: stride, events, curves: Vec::new(), frames, gait: None, off_ground: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blend::{sample, Base};
    use specula_model::{Bone, Rig};

    fn symmetric_71_hand_biped() -> Skeleton {
        let mut bones = vec![
            Bone { name: "root".into(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 0.10, 0.0] },
            Bone { name: "hips".into(), parent: Some(0), head: [0.0, 0.95, 0.0], tail: [0.0, 1.05, 0.0] },
            Bone { name: "spine".into(), parent: Some(1), head: [0.0, 1.05, 0.0], tail: [0.0, 1.25, 0.0] },
            Bone { name: "chest".into(), parent: Some(2), head: [0.0, 1.25, 0.0], tail: [0.0, 1.48, 0.0] },
            Bone { name: "head".into(), parent: Some(3), head: [0.0, 1.48, 0.0], tail: [0.0, 1.72, 0.0] },
        ];
        for (suf, s) in [("l", 1.0_f32), ("r", -1.0_f32)] {
            let th = bones.len();
            bones.push(Bone { name: format!("thigh_{suf}"), parent: Some(1), head: [0.10 * s, 0.92, 0.0], tail: [0.10 * s, 0.49, 0.02] });
            let sh = bones.len();
            bones.push(Bone { name: format!("shin_{suf}"), parent: Some(th), head: [0.10 * s, 0.49, 0.02], tail: [0.10 * s, 0.07, 0.0] });
            bones.push(Bone { name: format!("foot_{suf}"), parent: Some(sh), head: [0.10 * s, 0.07, 0.0], tail: [0.10 * s, 0.07, 0.14] });
            let ua = bones.len();
            bones.push(Bone { name: format!("upperarm_{suf}"), parent: Some(3), head: [0.20 * s, 1.44, 0.0], tail: [0.34 * s, 1.18, 0.0] });
            let fa = bones.len();
            bones.push(Bone { name: format!("forearm_{suf}"), parent: Some(ua), head: [0.34 * s, 1.18, 0.0], tail: [0.44 * s, 0.94, 0.0] });
            let hd = bones.len();
            bones.push(Bone { name: format!("hand_{suf}"), parent: Some(fa), head: [0.44 * s, 0.94, 0.0], tail: [0.47 * s, 0.85, 0.0] });
            for (di, (dn, z_off)) in [("thumb", 0.045_f32), ("index", 0.032), ("middle", 0.010), ("ring", -0.012), ("pinky", -0.034)].into_iter().enumerate() {
                let y0 = if di == 0 { 0.90 } else { 0.85 };
                let x0 = (0.47 + if di == 0 { 0.0 } else { 0.01 }) * s;
                let b1 = bones.len();
                bones.push(Bone { name: format!("{dn}_1_{suf}"), parent: Some(hd), head: [x0, y0, z_off], tail: [x0 + 0.01 * s, y0 - 0.035, z_off] });
                let b2 = bones.len();
                bones.push(Bone { name: format!("{dn}_2_{suf}"), parent: Some(b1), head: [x0 + 0.01 * s, y0 - 0.035, z_off], tail: [x0 + 0.018 * s, y0 - 0.062, z_off] });
                bones.push(Bone { name: format!("{dn}_3_{suf}"), parent: Some(b2), head: [x0 + 0.018 * s, y0 - 0.062, z_off], tail: [x0 + 0.024 * s, y0 - 0.082, z_off] });
            }
        }
        Skeleton::from_rig(&Rig { bones }).expect("valid biped rig")
    }

    #[test]
    fn human_run_curls_both_hands_into_symmetric_semi_fists() {
        let skel = symmetric_71_hand_biped();
        let spec = Json::parse(r#"{"name":"run","kind":"gait","body":"auto","style":"human_run","duration":0.68,"stride":1.40}"#).unwrap();
        let clip = generate(&spec, "run", &skel).expect("generate run");
        let tb: Vec<u16> = clip.tracks.iter().map(|t| skel.find(&t.bone).unwrap() as u16).collect();
        let mut pose = skel.rest_pose();
        sample(&skel, &clip, &tb, 0.20, Base::Rest, &mut pose);
        let mut model = Vec::new();
        skel.model_space(&pose, &mut model);

        let pip_angle = |dn: &str, suf: &str| -> f32 {
            let b1 = skel.find(&format!("{dn}_1_{suf}")).unwrap();
            let b2 = skel.find(&format!("{dn}_2_{suf}")).unwrap();
            let b3 = skel.find(&format!("{dn}_3_{suf}")).unwrap();
            let v1 = math3::normalize(math3::sub(model[b2].t, model[b1].t));
            let v2 = math3::normalize(math3::sub(model[b3].t, model[b2].t));
            specula_core::dmath::acos(math3::dot(v1, v2).clamp(-1.0, 1.0)).to_degrees()
        };
        for dn in ["index", "middle", "ring", "pinky"] {
            let al = pip_angle(dn, "l");
            let ar = pip_angle(dn, "r");
            assert!((40.0..=65.0).contains(&al), "{dn}_l PIP curl {al:.1}° out of athletic semi-fist band");
            assert!((al - ar).abs() < 0.25, "{dn} L/R asymmetry: L={al:.2}° vs R={ar:.2}°");
        }
    }

    #[test]
    fn idle_stands_tall_with_soft_knee_and_flat_untwisted_feet() {
        let skel = symmetric_71_hand_biped();
        for (label, json_str) in [
            ("legacy_idle", r#"{"name":"idle","kind":"idle","body":"auto","duration":2.4,"loop":"loop"}"#),
            ("enhanced_idle", r#"{"name":"idle_enh","kind":"idle","body":"auto","foot_posture":"plantigrade","duration":2.4,"loop":"loop"}"#),
        ] {
            let spec = Json::parse(json_str).unwrap();
            let clip = generate(&spec, label, &skel).expect("generate idle");
            let tb: Vec<u16> = clip.tracks.iter().map(|t| skel.find(&t.bone).unwrap() as u16).collect();
            let hips = skel.find("hips").unwrap();
            let rest_hips_y = skel.heads[hips][1];
            let mut rest_m = Vec::new();
            skel.model_space(&skel.rest_pose(), &mut rest_m);

            let mut max_knee_deg = 0.0f32;
            let mut max_foot_tilt_deg = 0.0f32;
            let mut max_foot_float_mm = 0.0f32;
            let mut max_hip_rise_mm = 0.0f32;
            let mut max_hip_drop_mm = 0.0f32;

            for step in 0..=24 {
                let t = 2.4 * (step as f32 / 24.0);
                let mut pose = skel.rest_pose();
                sample(&skel, &clip, &tb, t, Base::Rest, &mut pose);
                let mut model = Vec::new();
                skel.model_space(&pose, &mut model);

                let dy_mm = (model[hips].t[1] - rest_hips_y) * 1000.0;
                max_hip_rise_mm = max_hip_rise_mm.max(dy_mm);
                max_hip_drop_mm = max_hip_drop_mm.max(-dy_mm);

                for suf in ["l", "r"] {
                    let th = skel.find(&format!("thigh_{suf}")).unwrap();
                    let sh = skel.find(&format!("shin_{suf}")).unwrap();
                    let ft = skel.find(&format!("foot_{suf}")).unwrap();
                    let v_th = math3::normalize(math3::sub(model[sh].t, model[th].t));
                    let v_sh = math3::normalize(math3::sub(model[ft].t, model[sh].t));
                    let knee_deg = specula_core::dmath::acos(math3::dot(v_th, v_sh).clamp(-1.0, 1.0)).to_degrees();
                    max_knee_deg = max_knee_deg.max(knee_deg);

                    // Foot float relative to rest ankle height.
                    let float_mm = (model[ft].t[1] - rest_m[ft].t[1]).abs() * 1000.0;
                    max_foot_float_mm = max_foot_float_mm.max(float_mm);

                    // Foot sole tilt (pitch/roll deviation of local +Y from world +Y).
                    let foot_up = math3::normalize(model[ft].apply_vector([0.0, 1.0, 0.0]));
                    let tilt_deg = specula_core::dmath::acos(foot_up[1].clamp(-1.0, 1.0)).to_degrees();
                    max_foot_tilt_deg = max_foot_tilt_deg.max(tilt_deg);
                }
            }
            // At `IDLE_MAX_REACH = 0.994`, analytic 2-bone IK holds a soft relaxed standing knee
            // (`2 * acos(0.994) = 12.6°`, up to `~15°` at peak 2 mm breathing settle, eliminating the
            // ~28–30° forced squat of `MAX_REACH = 0.97` while never locking straight at `0°`).
            assert!(
                (3.0..=15.5).contains(&max_knee_deg),
                "{label}: idle knee flexion {max_knee_deg:.1}° outside relaxed 3..=15.5° standing band (hip_drop={max_hip_drop_mm:.1} mm)"
            );
            assert!(
                max_hip_drop_mm <= 7.5,
                "{label}: idle hip drop {max_hip_drop_mm:.1} mm > 7.5 mm (forced crouch)"
            );
            assert!(
                max_foot_tilt_deg <= 2.0,
                "{label}: idle foot tilt {max_foot_tilt_deg:.2}° > 2.0° (twisted rear foot)"
            );
            assert!(
                max_foot_float_mm <= 1.0,
                "{label}: idle foot float {max_foot_float_mm:.2} mm > 1.0 mm"
            );
            assert!(
                max_hip_rise_mm <= 0.5,
                "{label}: idle pelvis rose +{max_hip_rise_mm:.2} mm (bounce must be downward-only)"
            );
        }
    }
}
