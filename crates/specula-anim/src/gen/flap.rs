//! Winged flight (`"kind": "flap"`) and soaring (`"kind": "glide"`) generators.
//!
//! Biometry and stroke mechanics follow `docs/research/library/C3-birds.md`:
//! - **Pennycuick (1996) wingbeat frequency** (§3):
//!   `f = m^(3/8) * g_eff^(1/2) * b^(-23/24) * S^(-1/3) * rho^(-3/8)` with bounding-flight
//!   correction `g_eff = g / q`.
//! - **Nudds, Taylor & Thomas (2004) stroke angle** (§3): `theta = 67 * b^(-0.24)` deg.
//! - **Alerstam et al. (2007) cruising speed** (§2.3): `U_e = 15.9 * m^0.13` m/s.
//! - **Downstroke / upstroke asymmetry & elbow/wrist fold** (§4, Tobalske 2007, Dial 1992):
//!   extended, pronated downstroke for lift + thrust; flexed-wing (or tip-reversal) upstroke
//!   folding elbow and wrist backward to reduce drag.
//! - **Avian Z-fold wing tuck** (§5, Vazquez 1994, Stowers et al. 2017): `"fold": 0..=1`
//!   tucks humerus back, forearm forward, and primaries back along the flanks; when grounded
//!   (`fold >= 0.5`), feet stay planted via the rig's leg IK.

use specula_core::dmath;

use super::{
    apply_wobbles, child_of, cos_turns, err, frac, num, opt_bone, planted, qaxis, qeuler,
    req_bone, sin_turns, solve_all, AnimError, AnimErrorCode, Body, Event, Frame, LoopMode, Obj,
    Out, Skeleton,
};

/// Standard gravitational acceleration (m/s²), Pennycuick (1996).
pub const GRAVITY_MS2: f32 = 9.81;
/// Standard sea-level air density (kg/m³), Pennycuick (1996).
pub const SEA_LEVEL_RHO: f32 = 1.23;

/// Pennycuick (1996, *J. Exp. Biol.* 199:1613) reference wingbeat frequency in Hz (C3 §3):
/// `f = m^(3/8) * (g / q)^(1/2) * b^(-23/24) * S^(-1/3) * rho^(-3/8)`.
///
/// When `wingspan_m` or `wing_area_m2` is omitted, uses isometric/allometric bird defaults
/// (`b = 1.15 * m^0.33`, `S = 0.17 * m^0.67`) so mass alone still scales deterministically.
pub fn pennycuick_freq_hz(
    mass_kg: f32,
    wingspan_m: Option<f32>,
    wing_area_m2: Option<f32>,
    air_density: f32,
    flap_fraction: f32,
) -> f32 {
    let m = mass_kg.max(1e-4);
    let q = flap_fraction.clamp(0.1, 1.0);
    let g_eff = GRAVITY_MS2 / q;
    let rho = air_density.clamp(0.1, 5.0);
    let b = wingspan_m.unwrap_or_else(|| 1.15 * dmath::pow(m, 0.33)).max(0.02);
    let s = wing_area_m2.unwrap_or_else(|| 0.17 * dmath::pow(m, 0.67)).max(1e-4);
    dmath::pow(m, 3.0 / 8.0)
        * g_eff.sqrt()
        * dmath::pow(b, -23.0 / 24.0)
        * dmath::pow(s, -1.0 / 3.0)
        * dmath::pow(rho, -3.0 / 8.0)
}

/// Nudds, Taylor & Thomas (2004, *Proc. R. Soc. B* 271:S207) stroke angle in degrees (C3 §3):
/// `theta = 67 * b^(-0.24)`, clamped to a physically playable `[35°, 125°]` range.
pub fn stroke_angle_deg(wingspan_m: f32) -> f32 {
    (67.0 * dmath::pow(wingspan_m.max(0.05), -0.24)).clamp(35.0, 125.0)
}

/// Alerstam et al. (2007, *PLoS Biology* 5:e197) cruising flight speed in m/s (C3 §2.3):
/// `U_e = 15.9 * m^0.13`.
pub fn cruise_speed_ms(mass_kg: f32) -> f32 {
    15.9 * dmath::pow(mass_kg.max(1e-4), 0.13)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recovery {
    Flexed,
    TipReversal,
    Extended,
}

impl Recovery {
    fn parse(s: &str, path: &str) -> Result<Self, AnimError> {
        match s {
            "flexed" => Ok(Self::Flexed),
            "tip_reversal" => Ok(Self::TipReversal),
            "extended" => Ok(Self::Extended),
            other => Err(err(
                path,
                AnimErrorCode::UnknownName,
                format!("unknown recovery style '{other}' (flexed, tip_reversal, extended)"),
            )),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Wing {
    upper: usize,
    lower: Option<usize>,
    tip: Option<usize>,
    /// `+1.0` for left (`+X`) wing, `-1.0` for right (`-X`) wing.
    side: f32,
}

fn infer_side(skel: &Skeleton, bone: usize) -> f32 {
    let name = &skel.names[bone];
    if name.ends_with("_l") {
        1.0
    } else if name.ends_with("_r") {
        -1.0
    } else if skel.tails[bone][0] >= skel.heads[bone][0] {
        1.0
    } else {
        -1.0
    }
}

fn auto_wings(skel: &Skeleton) -> Vec<Wing> {
    const PATTERNS: [(&str, &str, &str); 3] = [
        ("wing_upper", "wing_lower", "wing_tip"),
        ("humerus", "ulna", "carpometacarpus"),
        ("wing_base", "wing_mid", "wing_tip"),
    ];
    let mut out = Vec::new();
    for &(u_pre, l_pre, t_pre) in &PATTERNS {
        for &(suf, side) in &[("_l", 1.0f32), ("_r", -1.0f32)] {
            let uname = format!("{u_pre}{suf}");
            if let Some(upper) = skel.find(&uname) {
                let lower = skel.find(&format!("{l_pre}{suf}")).filter(|&b| skel.parents[b] == Some(upper as u16));
                let tip = lower.and_then(|lb| {
                    skel.find(&format!("{t_pre}{suf}")).filter(|&b| skel.parents[b] == Some(lb as u16))
                });
                out.push(Wing { upper, lower, tip, side });
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    out
}

fn parse_wings(o: &mut Obj, skel: &Skeleton) -> Result<Vec<Wing>, AnimError> {
    let Some(items) = o.arr("wings")? else {
        let found = auto_wings(skel);
        if found.is_empty() {
            return Err(err(
                "wings",
                AnimErrorCode::MissingField,
                "no wings given and none auto-detected (expected wing_upper_l/r or humerus_l/r)",
            ));
        }
        return Ok(found);
    };
    let base = o.at("wings");
    if items.is_empty() || items.len() > super::MAX_LIMBS {
        return Err(err(&base, AnimErrorCode::OutOfRange, format!("wings needs 1..={} entries", super::MAX_LIMBS)));
    }
    let mut out = Vec::with_capacity(items.len());
    for (i, v) in items.iter().enumerate() {
        let p = format!("{base}[{i}]");
        let mut wo = Obj::new(v, &p, "a wing")?;
        let upper = req_bone(&mut wo, "upper", skel)?;
        let lower = opt_bone(&mut wo, "lower", skel)?;
        if let Some(l) = lower {
            child_of(skel, l, upper, &wo.at("lower"))?;
        }
        let tip = opt_bone(&mut wo, "tip", skel)?;
        if let Some(t) = tip {
            let parent = lower.ok_or_else(|| err(&wo.at("tip"), AnimErrorCode::MissingField, "wing tip requires \"lower\""))?;
            child_of(skel, t, parent, &wo.at("tip"))?;
        }
        let side = match wo.get("side") {
            Some(v) => {
                let s = num(v, &wo.at("side"), -1.0, 1.0)?;
                if s >= 0.0 { 1.0 } else { -1.0 }
            }
            None => infer_side(skel, upper),
        };
        wo.finish("upper, lower, tip, side")?;
        out.push(Wing { upper, lower, tip, side });
    }
    Ok(out)
}

fn rig_wingspan(skel: &Skeleton, wings: &[Wing]) -> f32 {
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    for w in wings {
        let end = w.tip.or(w.lower).unwrap_or(w.upper);
        for &p in &[skel.heads[w.upper], skel.tails[end]] {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
        }
    }
    if max_x > min_x { (max_x - min_x).max(0.05) } else { 0.8 }
}

fn auto_tail(o: &mut Obj, skel: &Skeleton) -> Result<Option<usize>, AnimError> {
    if let Some(b) = opt_bone(o, "tail", skel)? {
        return Ok(Some(b));
    }
    Ok(skel.find("tail").or_else(|| skel.find("tail_0")))
}

/// Tucks avian legs backward and upward under the tail during flight so feet streamline cleanly
/// well above the ground plane.
fn tuck_flight_legs(f: &mut Frame, body: &Body) {
    for l in &body.legs {
        f.rot(l.thigh, qaxis([1.0, 0.0, 0.0], 80.0));
        f.rot(l.shin, qaxis([1.0, 0.0, 0.0], 15.0));
        if let Some(m) = l.metapodial {
            f.rot(m, qaxis([1.0, 0.0, 0.0], -5.0));
        }
        if let Some(ft) = l.foot {
            f.rot(ft, qaxis([1.0, 0.0, 0.0], 75.0));
        }
    }
}

/// Applies the avian Z-fold wing tuck (C3 §5, Vazquez 1994, Stowers et al. 2017) blended by `fold in [0, 1]`.
///
/// Order of rotations on `wing_upper` places the dorsal feather plane flush along the flank
/// facing outward, tilted down toward the tail (`Rx` pitch after `Rz` bank after `Ry` sweep),
/// and then folds `wing_lower` forward and `wing_tip` backward inside that flank-hugging plane.
fn apply_wing_fold(f: &mut Frame, w: Wing, fold: f32, breathe_deg: f32) {
    let s = w.side;
    let q_sweep = qaxis([0.0, 1.0, 0.0], s * 78.0 * fold);
    let q_bank = qaxis([0.0, 0.0, 1.0], s * (-74.0 * fold + breathe_deg));
    let q_pitch = qaxis([1.0, 0.0, 0.0], -12.0 * fold);
    f.rot(w.upper, super::qmul(q_pitch, super::qmul(q_bank, q_sweep)));
    // Forearm folds tightly forward inside the flank-hugging wing plane (Z-fold).
    if let Some(l) = w.lower {
        f.rot(l, qeuler([4.0 * fold, s * (-152.0 * fold), s * (4.0 * fold)]));
    }
    // Carpometacarpus + primaries sweep back smoothly along the rump and tail base.
    if let Some(t) = w.tip {
        f.rot(t, qeuler([-2.0 * fold, s * (158.0 * fold), s * (-3.0 * fold)]));
    }
}

/// Computes auto-duration in seconds from Pennycuick (1996) parameters when `duration` is omitted
/// on a `"flap"` spec.
pub(super) fn pennycuick_auto_duration(o: &mut Obj, skel: &Skeleton) -> Result<f32, AnimError> {
    let mass = o.req_num("mass_kg", 0.002, 500.0)?;
    let wingspan = match o.get("wingspan") {
        Some(v) => Some(num(v, &o.at("wingspan"), 0.05, 20.0)?),
        None => {
            let ws = auto_wings(skel);
            if ws.is_empty() { None } else { Some(rig_wingspan(skel, &ws)) }
        }
    };
    let wing_area = match o.get("wing_area") {
        Some(v) => Some(num(v, &o.at("wing_area"), 0.0005, 50.0)?),
        None => None,
    };
    let rho = o.num("air_density", SEA_LEVEL_RHO, 0.2, 3.0)?;
    let q = o.num("flap_fraction", 1.0, 0.15, 1.0)?;
    let cycles = o.num("cycles", 1.0, 0.25, 32.0)?;
    let freq = pennycuick_freq_hz(mass, wingspan, wing_area, rho, q);
    Ok((cycles / freq.max(0.1)).clamp(0.05, 60.0))
}

/// C¹-continuous asymmetric wingbeat elevation in `[-1, +1]` (`+1` = top of downstroke,
/// `-1` = bottom of downstroke) plus smooth downstroke/upstroke activity bells in `[0, 1]`.
fn stroke_phase(phase: f32, down_frac: f32) -> (f32, f32, f32) {
    let u = frac(phase);
    if u <= down_frac {
        let p = u / down_frac;
        let elev = cos_turns(0.5 * p);
        let s = sin_turns(0.5 * p);
        (elev, s * s, 0.0)
    } else {
        let q = (u - down_frac) / (1.0 - down_frac);
        let elev = -cos_turns(0.5 * q);
        let s = sin_turns(0.5 * q);
        (elev, 0.0, s * s)
    }
}

pub(super) fn flap(
    o: &mut Obj,
    skel: &Skeleton,
    body: &Body,
    times: &[f32],
    duration: f32,
    looping: bool,
) -> Result<Out, AnimError> {
    let wings = parse_wings(o, skel)?;
    let inferred_span = rig_wingspan(skel, &wings);

    let mass_kg = match o.get("mass_kg") {
        Some(v) => Some(num(v, &o.at("mass_kg"), 0.002, 500.0)?),
        None => None,
    };
    let wingspan = o.num("wingspan", inferred_span, 0.05, 20.0)?;
    let _wing_area = match o.get("wing_area") {
        Some(v) => Some(num(v, &o.at("wing_area"), 0.0005, 50.0)?),
        None => None,
    };
    let _rho = o.num("air_density", SEA_LEVEL_RHO, 0.2, 3.0)?;
    let _q = o.num("flap_fraction", 1.0, 0.15, 1.0)?;

    let fold = o.num("fold", 0.0, 0.0, 1.0)?;
    let is_grounded = fold >= 0.5;
    let cycles = o.num("cycles", 1.0, 0.0, 32.0)?;
    if looping && cycles != dmath::round(cycles) {
        return Err(err(&o.at("cycles"), AnimErrorCode::OutOfRange, "a looping flap clip needs a whole number of cycles"));
    }
    let recovery = match o.str("recovery")? {
        None => Recovery::Flexed,
        Some(s) => Recovery::parse(s, &o.at("recovery"))?,
    };
    let stroke = o.num("stroke", stroke_angle_deg(wingspan), 0.0, 150.0)?;
    let dihedral = o.num("dihedral", 6.0, -45.0, 45.0)?;
    let down_frac = o.num("down_frac", 0.55, 0.30, 0.75)?;
    let (def_elbow, def_wrist, def_sup) = match recovery {
        Recovery::Flexed => (32.0, 52.0, 18.0),
        Recovery::TipReversal => (22.0, 36.0, 44.0),
        Recovery::Extended => (8.0, 12.0, 10.0),
    };
    let elbow_fold = o.num("elbow_fold", def_elbow, 0.0, 110.0)?;
    let wrist_fold = o.num("wrist_fold", def_wrist, 0.0, 130.0)?;
    let pronation = o.num("pronation", 22.0, 0.0, 70.0)?;
    let supination = o.num("supination", def_sup, 0.0, 80.0)?;
    let lag = o.num("lag", 10.0, 0.0, 45.0)?;
    let bob = o.num("bob", if is_grounded { 0.0 } else { (0.04 * wingspan).clamp(0.01, 0.14) }, 0.0, 2.0)?;
    let pitch = o.num("pitch", if is_grounded { 0.0 } else { 10.0 }, -45.0, 45.0)?;
    let tail = auto_tail(o, skel)?;
    let tuck_legs = match o.get("tuck_legs") {
        Some(v) => v.as_bool().ok_or_else(|| err(&o.at("tuck_legs"), AnimErrorCode::WrongType, "true or false"))?,
        None => !is_grounded,
    };
    let distance = match o.get("distance") {
        Some(v) => num(v, &o.at("distance"), 0.0, 500.0)?,
        None => {
            if is_grounded {
                0.0
            } else {
                mass_kg.map_or(0.0, |m| cruise_speed_ms(m) * duration)
            }
        }
    };

    let mut events = Vec::new();
    if !is_grounded && cycles >= 1.0 {
        let count = dmath::round(cycles) as usize;
        for c in 0..count {
            let t_ev = ((c as f32 + 0.5 * down_frac) / cycles) * duration;
            if t_ev <= duration {
                events.push(Event { name: "wingbeat".to_string(), time: t_ev, data: String::new() });
            }
        }
    }

    let make = |t: f32, crouch: f32| -> Frame {
        let u = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());

        if is_grounded {
            // Grounded perched/standing idle with C3 §5 folded wings, breathing, and alert look.
            let breathe = sin_turns(u);
            if let Some(p) = body.pelvis {
                let bh = (0.008 * wingspan).clamp(0.002, 0.018);
                f.mov(p, [0.0, -crouch + bh * (0.5 + 0.5 * breathe), 0.0]);
                f.rot(p, qaxis([1.0, 0.0, 0.0], pitch + 1.2 * breathe));
            }
            for &b in &body.spine {
                f.rot(b, qaxis([1.0, 0.0, 0.0], -breathe / (body.spine.len().max(1) as f32)));
            }
            if let Some(hd) = body.head {
                f.rot(hd, qeuler([-breathe, 7.0 * sin_turns(u + 0.15), 0.0]));
            }
            if let Some(tb) = tail {
                f.rot(tb, qaxis([1.0, 0.0, 0.0], 2.5 * breathe));
            }
            for &w in &wings {
                apply_wing_fold(&mut f, w, fold, 1.2 * breathe);
            }
            if tuck_legs {
                tuck_flight_legs(&mut f, body);
            } else {
                planted(&mut f, body);
            }
        } else {
            // Active flight wingbeat cycle (C3 §3-§4).
            let (elev_norm, down_bell, up_bell) = stroke_phase(cycles * u, down_frac);
            let half_stroke = 0.5 * stroke;
            let active = 1.0 - fold;
            // Elevation in degrees (+up, -down) blended with any partial fold.
            let elev_deg = active * (dihedral + half_stroke * elev_norm);
            // Pronation on downstroke (+X pitches leading edge down); supination on upstroke (-X).
            let twist_deg = active * (pronation * down_bell - supination * up_bell);
            // Slight forward sweep on downstroke, backward recovery sweep on upstroke.
            let upper_sweep = active * (-8.0 * down_bell + 14.0 * up_bell);
            // Downward aeroelastic lag during downstroke is upward bend (+Z); during upstroke is droop (-Z).
            let lag_dir = down_bell - up_bell;

            // Body counter-heave (rises cleanly on downstroke, >= 0 so nothing dips below ground).
            if let Some(p) = body.pelvis {
                let heave = bob * (0.5 - 0.5 * elev_norm);
                f.mov(p, [0.0, heave, 0.0]);
                f.rot(p, qaxis([1.0, 0.0, 0.0], pitch - 3.5 * down_bell + 2.0 * up_bell));
            }
            if let Some(hd) = body.head {
                // Counter-stabilise head against body pitch heave.
                f.rot(hd, qaxis([1.0, 0.0, 0.0], -0.6 * pitch + 2.5 * down_bell - 1.5 * up_bell));
            }
            if let Some(tb) = tail {
                f.rot(tb, qaxis([1.0, 0.0, 0.0], -5.0 * down_bell + 4.0 * up_bell));
            }

            for &w in &wings {
                let s = w.side;
                let u_rx = twist_deg + 10.0 * fold;
                let u_ry = s * (upper_sweep + 86.0 * fold);
                let u_rz = s * (elev_deg - 16.0 * fold);
                f.rot(w.upper, qeuler([u_rx, u_ry, u_rz]));

                if let Some(l) = w.lower {
                    let l_rx = 0.4 * twist_deg - 6.0 * fold;
                    let l_ry = s * (active * elbow_fold * up_bell - 158.0 * fold);
                    let l_rz = s * (active * (0.65 * lag * lag_dir - 8.0 * up_bell) + 14.0 * fold);
                    f.rot(l, qeuler([l_rx, l_ry, l_rz]));
                }
                if let Some(t) = w.tip {
                    let tip_sup = if recovery == Recovery::TipReversal { -18.0 * up_bell } else { 0.0 };
                    let t_rx = active * (0.3 * twist_deg + tip_sup);
                    let t_ry = s * (active * wrist_fold * up_bell + 152.0 * fold);
                    let t_rz = s * (active * (lag * lag_dir - 12.0 * up_bell) - 6.0 * fold);
                    f.rot(t, qeuler([t_rx, t_ry, t_rz]));
                }
            }

            if tuck_legs {
                tuck_flight_legs(&mut f, body);
            }
        }

        apply_wobbles(&mut f, body, u);
        f
    };

    let frames = if is_grounded && !tuck_legs && !body.legs.is_empty() {
        solve_all(skel, body, &make, times, true, "fold")?.0
    } else {
        times.iter().map(|&t| make(t, 0.0)).collect()
    };

    Ok(Out {
        looping: LoopMode::Loop,
        distance,
        events,
        curves: Vec::new(),
        frames,
        gait: None,
        off_ground: !is_grounded || tuck_legs,
    })
}

pub(super) fn glide(
    o: &mut Obj,
    skel: &Skeleton,
    body: &Body,
    times: &[f32],
    duration: f32,
    looping: bool,
) -> Result<Out, AnimError> {
    let wings = parse_wings(o, skel)?;
    let mass_kg = match o.get("mass_kg") {
        Some(v) => Some(num(v, &o.at("mass_kg"), 0.002, 500.0)?),
        None => None,
    };
    let cycles = o.num("cycles", 1.0, 0.0, 32.0)?;
    if looping && cycles != dmath::round(cycles) {
        return Err(err(&o.at("cycles"), AnimErrorCode::OutOfRange, "a looping glide clip needs a whole number of cycles"));
    }
    let dihedral = o.num("dihedral", 7.0, -30.0, 45.0)?;
    let wrist_sweep = o.num("wrist_sweep", 10.0, 0.0, 60.0)?;
    let bank = o.num("bank", 12.0, -45.0, 45.0)?;
    let bob = o.num("bob", 0.04, 0.0, 2.0)?;
    let tip_flex = o.num("tip_flex", 4.0, 0.0, 25.0)?;
    let pitch = o.num("pitch", 4.0, -30.0, 30.0)?;
    let tail = auto_tail(o, skel)?;
    let tuck_legs = match o.get("tuck_legs") {
        Some(v) => v.as_bool().ok_or_else(|| err(&o.at("tuck_legs"), AnimErrorCode::WrongType, "true or false"))?,
        None => true,
    };
    let distance = match o.get("distance") {
        Some(v) => num(v, &o.at("distance"), 0.0, 500.0)?,
        None => mass_kg.map_or(0.0, |m| cruise_speed_ms(m) * duration),
    };

    let mut frames = Vec::with_capacity(times.len());
    for &t in times {
        let u = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());
        let s1 = sin_turns(cycles * u);
        let c1 = cos_turns(cycles * u);

        // Gentle thermal heave (>= 0 so nothing drops below rest) and soaring bank roll + coupled yaw.
        let roll_deg = bank * s1;
        let yaw_deg = 0.25 * bank * s1;
        if let Some(p) = body.pelvis {
            f.mov(p, [0.0, bob * (0.5 - 0.5 * c1), 0.0]);
            f.rot(p, qeuler([pitch + 1.5 * c1, yaw_deg, roll_deg]));
        }
        if let Some(hd) = body.head {
            // Horizon-level head stabilisation during soaring bank.
            f.rot(hd, qeuler([-0.6 * pitch, -0.65 * yaw_deg, -0.65 * roll_deg]));
        }
        if let Some(tb) = tail {
            f.rot(tb, qeuler([-2.0 * c1, -0.35 * bank * s1, 0.3 * roll_deg]));
        }

        for &w in &wings {
            let s = w.side;
            // Subtle asymmetric aileron trim on the banking turn + gentle thermal wingtip flex.
            let aileron = -2.5 * s * s1;
            let flex = tip_flex * (0.5 + 0.5 * c1);
            f.rot(w.upper, qeuler([aileron, s * 4.0, s * (dihedral + 0.35 * flex)]));
            if let Some(l) = w.lower {
                f.rot(l, qeuler([0.0, s * (0.45 * wrist_sweep), s * (0.5 * flex)]));
            }
            if let Some(t) = w.tip {
                f.rot(t, qeuler([0.5 * aileron, s * wrist_sweep, s * (1.2 * flex)]));
            }
        }

        if tuck_legs {
            tuck_flight_legs(&mut f, body);
        }
        apply_wobbles(&mut f, body, u);
        frames.push(f);
    }

    Ok(Out {
        looping: LoopMode::Loop,
        distance,
        events: Vec::new(),
        curves: Vec::new(),
        frames,
        gait: None,
        off_ground: true,
    })
}
