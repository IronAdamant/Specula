//! The `gait` and `idle` generators: walk, trot, pace, canter, gallop, bound, sprawl, hop,
//! tripod, tetrapod, wave, and spider cycles, plus standing idle.
//!
//! Legacy two-bone specs (without `pattern`, `froude`, `duties`, `foot_posture`, multi-segment
//! legs, or spine-flex parameters) run the original two-bone path verbatim so existing clips
//! stay bit-for-bit identical.

use super::*;
use crate::clip::FootfallSpec;
use crate::gait_patterns::{self, GaitPattern};
use crate::human_curves;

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
    let enhanced = body.enhanced || pat.is_some() || froude.is_some() || has_duties_spec || hip_height_opt.is_some() || spine_flex_opt.is_some() || spine_lateral_opt.is_some() || style_str.is_some() || turn_deg_opt.is_some();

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
    let cycle = if idle { None } else { froude.map(|fr| gait_patterns::froude_cycle(fr, hip_h, walk_class)) };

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
        Some(HumanStyle::Run) => 0.045,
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
        (0.006 * hip_h).clamp(0.001, 0.02)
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
    let sway_def = if is_splayed || is_hop {
        (0.005 * hip_h).clamp(0.001, 0.01)
    } else if matches!(human_style, Some(HumanStyle::Run)) {
        (0.010 * hip_h).clamp(0.002, 0.025)
    } else {
        (0.015 * hip_h).clamp(0.002, 0.04)
    };
    let sway = o.num("sway", sway_def, 0.0, 2.0)?;
    let roll_def = match human_style {
        Some(HumanStyle::Walk | HumanStyle::Stairs) => human_curves::WALK_PELVIS_OBLIQUITY_DEG,
        Some(HumanStyle::Run) => 3.5,
        _ => if is_splayed || is_hop { 1.0 } else if body.legs.len() >= 4 { 2.5 } else { 4.0 },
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
    let half_stance = 0.5 * stride * d0 + clear * stride * (1.0 - d0);
    let need_td_dip = if human_style.is_some() && half_stance < 0.95 * mean_reach {
        (mean_reach - (0.985 * 0.985 * mean_reach * mean_reach - half_stance * half_stance).max(0.0).sqrt()).max(0.0)
    } else {
        0.0
    };
    let walk_mid_drop = match human_style {
        Some(HumanStyle::Walk) => 0.015 * mean_reach,
        Some(HumanStyle::Stairs) => 0.034 * mean_reach,
        _ => 0.0,
    };
    // Exact cosine factor `(1 - cos(2m))/2` at touchdown/takeoff (`m = +-d0/2`).
    let td_cos = cos_turns(d0);
    let walk_td_factor = (0.5 * (1.0 - td_cos)).max(0.35);
    let base_pendulum_amp = ((need_td_dip - walk_mid_drop).max(0.0) / walk_td_factor).max(bounce);
    let run_spring_amp = (0.044 * hip_h).max(0.5 * bounce);
    let human_pelvis_tilt = match human_style {
        Some(HumanStyle::Walk) => human_curves::WALK_PELVIS_TILT_DEG,
        Some(HumanStyle::Run) => 8.5,
        Some(HumanStyle::Stairs) => 9.5,
        _ => 0.0,
    };

    let make_with_amp = |t: f32, crouch: f32, pend_amp: f32| -> Frame {
        let s = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());
        let m = s - s0 - d0 * 0.5;
        let w1 = 0.5 - 0.5 * cos_turns(m);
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
        } else if matches!(human_style, Some(HumanStyle::Walk | HumanStyle::Stairs)) && !idle {
            // Inverted-pendulum human walk: upright near mid-stance (m=0, knee ~10-15 deg per H10)
            // and dipping smoothly through double-support/touchdown so global crouch stays zero.
            let dip_u = 0.5 * (1.0 - cos_turns(2.0 * m));
            -walk_mid_drop - pend_amp * dip_u - limp * bounce * 2.5 * w1 * w1 - crouch
        } else if human_style == Some(HumanStyle::Run) && !idle {
            // Spring-mass human running (Blickhan 1989 / H10): dips at mid-stance (m=0, knee ~43 deg),
            // hits exact reach at touchdown/takeoff (`cos(2m) = td_cos`) with zero global crouch,
            // and rises cleanly during mid-flight (`cos(2m) = -1`).
            let td_drop = (pend_amp * walk_td_factor).max(need_td_dip).max(0.02 * mean_reach);
            -td_drop - run_spring_amp * (cos_turns(2.0 * m) - td_cos) - limp * bounce * 2.5 * w1 * w1 - crouch
        } else {
            bounce * cos_turns(2.0 * m) * if walk { 1.0 } else { -1.0 } - limp * bounce * 2.5 * w1 * w1 - crouch
        };
        let lateral = sway * side0 * cos_turns(m) * (1.0 + 0.8 * limp * w1);
        let roll_z = roll * side0 * cos_turns(m) * (1.0 + limp * w1);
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
            let q = qeuler([-arm_swing * c, 0.0, a.roll * cos_turns(m - a.lag) * side0]);
            let q = if a.adduct != 0.0 {
                let side = if skel.heads[a.upper][0] < 0.0 { -1.0 } else { 1.0 };
                qmul(q, qaxis([0.0, 0.0, 1.0], -a.adduct * side))
            } else {
                q
            };
            f.rot(a.upper, q);
            if let Some(fo) = a.fore {
                f.rot(fo, qaxis([1.0, 0.0, 0.0], -elbow_deg));
            }
        }
        for (i, l) in body.legs.iter().enumerate() {
            let d_i = duties[i];
            let stance_i = stride * d_i;
            let p = frac(s - phases[i]);
            let z_bias = match human_style {
                Some(HumanStyle::Walk) => -0.035 * stance_i,
                _ => 0.0,
            };
            let (dz, y, pitch) = if idle || p < d_i {
                (stance_i * (0.5 - p / d_i) + z_bias, 0.0, 0.0)
            } else if let Some(hs) = human_style {
                let q = (p - d_i) / (1.0 - d_i);
                let s_up = specula_core::dmath::sin(std::f32::consts::PI * q);
                let t_up = 1.0 - s_up;
                let t2 = t_up * t_up;
                let up = 1.0 - t2 * t2;
                let z_h = swing_z(q, stance_i, d_i, clear) + z_bias;
                let js = match hs {
                    HumanStyle::Walk => human_curves::sample_walk(p),
                    HumanStyle::Run => human_curves::sample_run(p),
                    HumanStyle::Stairs => human_curves::sample_walk_up15(p),
                };
                let (l1, l2) = (math3::length(l.a), math3::length(l.b));
                let (fk_dz, fk_dy) = human_curves::fk_ankle_offset(l1, l2, js);
                let hip_above = (l1 + l2) + vert;
                let fk_y = (hip_above + fk_dy).max(0.0);
                // Preserve exact zero-ground-speed Hermite velocity while foot is below contact_m,
                // then blend cleanly onto Nuckols 2020's measured swing FK curve across mid-swing.
                let ramp = 0.14_f32.min(0.45 * (1.0 - 2.0 * clear).max(0.05));
                let blend = smoothstep(((q - clear) / ramp.max(1e-4)).clamp(0.0, 1.0))
                    * smoothstep(((1.0 - clear - q) / ramp.max(1e-4)).clamp(0.0, 1.0));
                let dz = z_h + (fk_dz - z_h) * blend;
                let min_clear = if q <= 0.45 {
                    lift * l.lift * up
                } else {
                    // Terminal swing descends smoothly toward 3.5 cm (strictly above contact_m)
                    // so the knee can extend naturally toward heel-strike (H10 85-95% cycle).
                    let desc = lift * l.lift * s_up;
                    let floor_clear = (0.035 * up).min(lift * l.lift * up);
                    desc.max(floor_clear)
                };
                let riser_boost = if hs == HumanStyle::Stairs { 0.08 * hip_h * up } else { 0.0 };
                let y = (min_clear + (fk_y.max(min_clear) + riser_boost - min_clear) * blend).max(min_clear);
                // Clamp plantarflexion/dorsiflexion against actual forefoot (~0.24*hip_h) and heel
                // (~0.10*hip_h) reach so neither toe nor heel dips into contact_m during swing.
                let shin_world = js.hip_deg - js.knee_deg;
                let raw_pitch = (-shin_world - js.ankle_deg).clamp(-22.0, 22.0);
                let avail = (y - 0.032).max(0.0);
                let max_pos = if avail > 0.0 {
                    specula_core::dmath::asin((avail / (0.24 * hip_h).max(0.05)).min(0.95)).to_degrees()
                } else {
                    0.0
                };
                let max_neg = if avail > 0.0 {
                    specula_core::dmath::asin((avail / (0.10 * hip_h).max(0.03)).min(0.95)).to_degrees()
                } else {
                    0.0
                };
                (dz, y, raw_pitch.clamp(-max_neg, max_pos))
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
            f.feet[i] = Some(([l.plant[0], l.plant[1] + y, l.plant[2] + dz], pitch));
        }
        apply_wobbles(&mut f, body, s);
        f
    };

    let make = |t: f32, crouch: f32| make_with_amp(t, crouch, base_pendulum_amp);
    let (frames, _crouch) = match fixed_crouch {
        Some(c) => solve_all(skel, body, &|t, _| make(t, c), times, false, "crouch")?,
        None if human_style.is_some() => {
            // Solve minimal double-support pendulum amplitude so mid-stance stays upright (~12 deg
            // knee per Nuckols H10) while touchdown/toe-off never exceed 0.992 reach.
            let mut amp = base_pendulum_amp;
            let amp_limit = max_crouch(skel, body) / walk_td_factor;
            let mut solved = None;
            for _ in 0..8 {
                let mut trial: Vec<Frame> = times.iter().map(|&t| make_with_amp(t, 0.0, amp)).collect();
                let worst = trial.iter_mut().map(|f| solve(skel, body, f)).fold(0.0f32, f32::max);
                if worst <= 0.996 {
                    solved = Some(trial);
                    break;
                }
                let next = amp + ((worst - 0.990) * mean_reach / walk_td_factor).max(0.004);
                if next > amp_limit {
                    break;
                }
                amp = next;
            }
            match solved {
                Some(tr) => (tr, 0.0),
                None => solve_all(skel, body, &make, times, true, "stride")?,
            }
        }
        None => solve_all(skel, body, &make, times, true, "stride")?,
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
            f.rot(a.upper, qeuler([0.0, 0.0, 0.0]));
            if let Some(fo) = a.fore {
                f.rot(fo, qaxis([1.0, 0.0, 0.0], -12.0));
            }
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
    let bounce = o.num("bounce", if idle { 0.006 } else { 0.03 }, 0.0, 2.0)?;
    let sway = o.num("sway", if idle { 0.015 } else { 0.02 }, 0.0, 2.0)?;
    let roll = o.num("roll", if idle { 1.5 } else { 4.0 }, -60.0, 60.0)?;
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
        let vert = bounce * cos_turns(2.0 * m) * if walk { 1.0 } else { -1.0 } - limp * bounce * 2.5 * w1 * w1 - crouch;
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
            let q = qeuler([-a.swing * c, 0.0, a.roll * cos_turns(m - a.lag) * side0]);
            let q = if a.adduct != 0.0 {
                let side = if skel.heads[a.upper][0] < 0.0 { -1.0 } else { 1.0 };
                qmul(q, qaxis([0.0, 0.0, 1.0], -a.adduct * side))
            } else {
                q
            };
            f.rot(a.upper, q);
            if let Some(fo) = a.fore {
                f.rot(fo, qaxis([1.0, 0.0, 0.0], -a.bend * (0.7 + 0.3 * c)));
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
        None => solve_all(skel, body, &make, times, true, "stride")?,
    };
    let phases: Vec<f32> = body.legs.iter().map(|l| l.phase).collect();
    let events = match step_name {
        Some(nm) => footstep_events(body, skel, &phases, duration, &nm, 0.0),
        None => Vec::new(),
    };
    Ok(Out { looping: LoopMode::Loop, distance: stride, events, curves: Vec::new(), frames, gait: None, off_ground: false })
}
