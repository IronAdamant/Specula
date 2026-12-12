//! The `gait` and `idle` generators: walk, trot, pace, canter, gallop, bound, sprawl, hop,
//! tripod, tetrapod, wave, and spider cycles, plus standing idle.
//!
//! Legacy two-bone specs (without `pattern`, `froude`, `duties`, `foot_posture`, multi-segment
//! legs, or spine-flex parameters) run the original two-bone path verbatim so existing clips
//! stay bit-for-bit identical.

use super::*;
use crate::clip::FootfallSpec;
use crate::gait_patterns::{self, GaitPattern};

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

pub(super) fn gait(o: &mut Obj, skel: &Skeleton, body: &Body, times: &[f32], duration: f32, idle: bool) -> Result<Out, AnimError> {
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
    let enhanced = body.enhanced || pat.is_some() || froude.is_some() || has_duties_spec || hip_height_opt.is_some() || spine_flex_opt.is_some() || spine_lateral_opt.is_some();

    if !enhanced {
        return gait_legacy(o, skel, body, times, duration, idle);
    }

    let leg_entries: Vec<(&str, V3)> = body.legs.iter().map(|l| {
        let root = l.coxa.unwrap_or(l.thigh);
        (skel.names[root].as_str(), skel.heads[root])
    }).collect();
    let keys = gait_patterns::classify_legs(&leg_entries);
    let duties_from_spec = parse_duties(o, &keys)?;

    let hip_h = hip_height_opt.unwrap_or_else(|| body.hip_height(skel));
    let leg_ref = body.mean_leg_length();
    let walk_class = pat.map_or_else(|| froude.is_none_or(|fr| fr < 0.5), |p| p.walk);
    let cycle = if idle { None } else { froude.map(|fr| gait_patterns::froude_cycle(fr, hip_h, walk_class)) };

    let stride = if idle {
        0.0
    } else if let Some(v) = o.get("stride") {
        num(v, &o.at("stride"), 0.0, 50.0)?
    } else if let Some(c) = cycle {
        c.stride
    } else {
        return Err(err(&o.at("stride"), AnimErrorCode::MissingField, "missing \"stride\" (or give \"froude\")"));
    };

    let duty_given = o.get("duty").is_some();
    let duty_scalar = o.num("duty", pat.map_or(0.6, |p| p.default_duty), 0.15, 0.95)?;
    let phases: Vec<f32> = body
        .legs
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if l.phase_explicit || pat.is_none() {
                l.phase
            } else {
                let table = pat.expect("checked").phases_for(body.legs.len());
                table.iter().find(|&&(k, _)| k == keys[i]).map_or(l.phase, |&(_, ph)| ph)
            }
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
                .or_else(|| cycle.map(|c| if gait_patterns::is_fore_key(keys[i]) { c.duty_fore } else { c.duty_hind }))
                .or_else(|| pat.map(|p| p.default_duty))
                .unwrap_or(0.6)
        })
        .collect();
    let mean_duty = if duties.is_empty() { duty_scalar } else { duties.iter().sum::<f32>() / duties.len() as f32 };
    let is_hop = pat.is_some_and(|p| p.name == "hop");
    let is_asym = pat.is_some_and(|p| p.asymmetrical);
    let is_splayed = pat.is_some_and(GaitPattern::uses_leg_length) || body.legs.iter().any(|l| matches!(l.solver, LegSolver::FourBone(_)));
    let walk = pat.map_or(mean_duty >= 0.5, |p| p.walk);

    let clear = o.num("clear", if mean_duty >= 0.5 { 0.10 } else { 0.05 }, 0.0, 0.4)?;
    let lift_def = if idle {
        0.0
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
    } else {
        (0.015 * hip_h).clamp(0.002, 0.04)
    };
    let sway = o.num("sway", sway_def, 0.0, 2.0)?;
    let roll = o.num("roll", if is_splayed || is_hop { 1.0 } else if body.legs.len() >= 4 { 2.5 } else { 4.0 }, -60.0, 60.0)?;
    let twist = o.num("twist", if idle || is_splayed || is_hop { 0.0 } else if body.legs.len() >= 4 { 3.0 } else { 6.0 }, -60.0, 60.0)?;
    let lean = o.num("lean", 0.0, -80.0, 80.0)?;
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

    let make = |t: f32, crouch: f32| -> Frame {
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
            f.rot(p, qeuler([-0.5 * flex, yaw - 0.5 * lat_wave, roll_z]));
        }
        let ns = body.spine.len().max(1) as f32;
        let breath = sin_turns(breaths * s);
        for (k, &b) in body.spine.iter().enumerate() {
            let last = k + 1 == body.spine.len();
            let bob = 0.25 * bounce * 40.0 * cos_turns(2.0 * m + 0.1) * if walk { 1.0 } else { -1.0 };
            let flex_k = if k < split { flex / split.max(1) as f32 } else { -0.5 * flex / rest_spine.max(1) as f32 };
            let lat_k = if k < split { lat_wave / split.max(1) as f32 } else { -0.5 * lat_wave / rest_spine.max(1) as f32 };
            f.rot(b, qeuler([lean / ns + bob / ns + flex_k - if last { breathe * breath } else { 0.0 }, -0.9 * yaw / ns + lat_k, -0.6 * roll_z / ns]));
            if last && breathe_scale > 0.0 {
                f.scale(b, [1.0 + breathe_scale * breath, 1.0 + 0.5 * breathe_scale * breath, 1.0 + breathe_scale * breath]);
            }
        }
        if let Some(h) = body.head {
            let head_flex = if rest_spine == 0 { -0.5 * flex } else { 0.0 };
            let head_lat = if rest_spine == 0 { -0.5 * lat_wave } else { 0.0 };
            f.rot(h, qeuler([-0.5 * lean + head_flex + nod * cos_turns(2.0 * m - 0.15), 0.4 * yaw + head_lat + look * sin_turns(s), -0.5 * roll_z]));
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
            let d_i = duties[i];
            let stance_i = stride * d_i;
            let p = frac(s - phases[i]);
            let (dz, y, pitch) = if idle || p < d_i {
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
                    LegSolver::TwoBone => true,
                    LegSolver::ThreeBone(ch) => ch.end.is_some(),
                    LegSolver::FourBone(ch) => ch.leg.end.is_some(),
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

    let (frames, _crouch) = match fixed_crouch {
        Some(c) => solve_all(skel, body, &|t, _| make(t, c), times, false, "crouch")?,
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
    Ok(Out { looping: LoopMode::Loop, distance: stride, events, curves: Vec::new(), frames, gait: gait_meta })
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
    Ok(Out { looping: LoopMode::Loop, distance: stride, events, curves: Vec::new(), frames, gait: None })
}
