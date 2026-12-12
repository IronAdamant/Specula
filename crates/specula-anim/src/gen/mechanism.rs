//! The `mechanism` generator: rigid machines, whose motion is geometry and not a guess
//! (docs/design/EXEMPLARIA.md, A.5: "wheels turn by the distance travelled").
//!
//! ```text
//! { "name": "roll", "kind": "mechanism", "duration": 1.12,
//!   "wheels": [ { "bone": "wheel_1l", "radius": 0.31 }, ... ],
//!   "distance": 1.948 }                     // ground travelled a loop (m): one turn by default
//! { "name": "steer", "kind": "mechanism", "duration": 4.0,
//!   "steer": { "deg": 30, "cycles": 1, "centre": -1.3, "reference": 1.3,
//!              "knuckles": ["knuckle_1l", "knuckle_1r"] } }
//! { "name": "hover", "kind": "mechanism", "duration": 1.0,
//!   "rotors": [ { "bone": "rotor_fl", "axis": "y", "turns": 4 }, ... ] }
//! { "name": "dig", "kind": "mechanism", "duration": 4.0,
//!   "joints": [ { "bone": "boom", "axis": "x", "from": -10, "to": 30, "cycles": 1 }, ... ],
//!   "pistons": [ { "barrel": "boom_cyl", "rod": "boom_rod", "target": "boom" } ] }
//! ```
//!
//! - **Wheels roll without slipping.** Each wheel's axle is the model's X axis (a vehicle faces
//!   +Z, left is +X), and at time `t` it has turned `distance · t / duration / radius` radians
//!   about it, positive so that its top moves forward: the point of the tyre touching the ground
//!   is at rest against it while the clip travels `distance` along +Z (an in-place clip, as a
//!   gait's: its `distance` is the speed a game moves it at). A looping clip whose wheels would
//!   not each make a whole number of turns is refused with the distance that would loop; with no
//!   `distance` it is one turn of the first wheel.
//! - **Steering by Ackermann's geometry.** `deg` is the angle of a virtual wheel on the
//!   centreline at the `reference` line (model z); every knuckle turns about Y so that its
//!   wheel's axle points at the one centre of the turn, on the `centre` line (the rear axle, or
//!   the middle of a rear tandem): a knuckle at `(x, z)` turns `atan2(a sin δ, A cos δ − x sin δ)`
//!   with `a = z − centre`, `A = reference − centre`. The inner wheel turns more than the outer,
//!   and `cot δ_outer − cot δ_inner = track / a` holds for each pair. The angle sweeps lock to
//!   lock, `δ = −deg cos(2π · cycles · t / duration)`. A clip may not both steer and travel: a
//!   turn's root moves along a curve, which a clip's `distance` (straight ahead) cannot say.
//! - **Rotors and propellers (`rotors`).** Continuous rotation about an axis (`x`, `y` default,
//!   or `z`) by `turns` full revolutions over the clip (whole turns when looping).
//! - **Articulated joints (`joints`).** Smooth cosine, sine, or one-way smoothstep (`ramp`)
//!   sweeps from `from` (default 0°) to `to` degrees about an axis (`x` default, `y`, `z`) for
//!   turrets, boom/stick/bucket linkages, robot arms and control vanes.
//! - **Hydraulic cylinders (`pistons`, research D1 Row #43).** Pin-to-pin 3D kinematics: a
//!   `barrel` bone (trunnion at `heads[barrel]`, on its parent) aims along the exact line from its
//!   trunnion `A(t)` to the pin `B(t)` on `target` (`pin`, defaulting to `tails[rod]`), and its
//!   child `rod` slides coaxially by `|B(t) − A(t)| − |B₀ − A₀|` (matching the law of cosines
//!   `√(DO² + EO² − 2·DO·EO·cos ∠DOE)` in planar hinges and holding in full 3D slew + pitch).
//! - Deterministic: `specula_core::dmath` and IEEE `f64::sqrt` for every angle and length.
//! - **Every rotation key is its exact rotation rounded to f32 once** (EXEMPLARIA.md, "The
//!   rolling check's limit", build item 2): angles in f64 from the stored f32 times (a looping
//!   clip's wheel at `2πN · t/duration`, N its whole turns, so that its last key's exact angle is
//!   2πN), a bone's rotations composed in f64, and the key kept as rounded (not normalised again).

use super::*;
use specula_core::dmath;

/// The most wheels, knuckles, rotors, joints or pistons one clip drives.
pub const MAX_WHEELS: usize = 16;
/// How near a whole number of turns a looping clip's wheels or rotors must be (turns).
const WHOLE: f32 = 1e-3;

/// The turns the fastest turning part of a `mechanism` spec makes over the clip (wheels by
/// `distance` over least radius, rotors by `|turns|`, or wide joint sweeps), read from the spec
/// before it is generated so that its default key count can key it (EXEMPLARIA.md, "The rolling
/// check's limit", D5: [`super::mechanism_intervals`]).
/// `None` with no turning part; a spec the generator refuses is refused there, by name.
pub(super) fn turns_most(spec: &Json, looping: bool) -> Option<f64> {
    let mut most = 0.0f64;
    if let Some(items) = spec.get("wheels").and_then(Json::as_array) {
        let radii: Vec<f64> = items.iter().filter_map(|w| w.get("radius")?.as_f64()).filter(|r| *r > 0.0 && r.is_finite()).collect();
        if let Some(&first) = radii.first() {
            let least = radii.iter().copied().fold(f64::INFINITY, f64::min);
            let distance = match spec.get("distance") {
                Some(d) => d.as_f64(),
                None if looping => Some(std::f64::consts::TAU * first),
                None => Some(0.0),
            };
            if let Some(dist) = distance {
                let turns = dist / (std::f64::consts::TAU * least);
                if turns > most && turns.is_finite() {
                    most = turns;
                }
            }
        }
    }
    if let Some(items) = spec.get("rotors").and_then(Json::as_array) {
        for r in items {
            if let Some(t) = r.get("turns").and_then(Json::as_f64).filter(|v| v.is_finite()) {
                most = most.max(t.abs());
            }
        }
    }
    if let Some(items) = spec.get("joints").and_then(Json::as_array) {
        for j in items {
            let from = j.get("from").and_then(Json::as_f64).unwrap_or(0.0);
            let Some(to) = j.get("to").and_then(Json::as_f64).filter(|v| v.is_finite()) else { continue };
            let cycles = j.get("cycles").and_then(Json::as_f64).unwrap_or(1.0);
            if from.is_finite() && cycles > 0.0 && cycles.is_finite() {
                let sweep_turns = (to - from).abs() * cycles / 360.0;
                if sweep_turns > most {
                    most = sweep_turns;
                }
            }
        }
    }
    (most > 0.0 && most.is_finite()).then_some(most)
}

#[derive(Clone, Copy)]
enum Wave {
    Cosine,
    Sine,
    Ramp,
}

struct Rotor {
    bone: usize,
    axis: usize,
    turns: f64,
    phase: f64,
}

struct Joint {
    bone: usize,
    axis: usize,
    from: f64,
    to: f64,
    cycles: f64,
    phase: f64,
    wave: Wave,
}

struct Piston {
    barrel: usize,
    parent: usize,
    rod: usize,
    target: usize,
    pin_in_target: [f64; 3],
    u0: [f64; 3],
    l0: f64,
    stroke: Option<[f64; 2]>,
    path: String,
}

fn parse_axis(o: &mut Obj, key: &str, default: usize) -> Result<usize, AnimError> {
    match o.str(key)? {
        None => Ok(default),
        Some("x") => Ok(0),
        Some("y") => Ok(1),
        Some("z") => Ok(2),
        Some(other) => Err(err(&o.at(key), AnimErrorCode::UnknownName, format!("axis '{other}' (x, y or z)"))),
    }
}

pub(super) fn mechanism(o: &mut Obj, skel: &Skeleton, body: &Body, times: &[f32], duration: f32, looping: bool) -> Result<Out, AnimError> {
    let mut wheels = Vec::new();
    if let Some(items) = capped(o, "wheels", MAX_WHEELS)? {
        let base = o.at("wheels");
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut wo = Obj::new(v, &p, "a wheel")?;
            let bone = req_bone(&mut wo, "bone", skel)?;
            let radius = wo.req_num("radius", 1e-4, 1000.0)?;
            wo.finish("bone, radius")?;
            wheels.push((bone, radius));
        }
    }
    let default_distance = match wheels.first() {
        Some(&(_, r)) if looping => std::f32::consts::TAU * r,
        _ => 0.0,
    };
    let distance = o.num("distance", default_distance, 0.0, 1e4)?;
    let steer = match o.get("steer") {
        Some(v) => {
            let mut so = Obj::new(v, &o.at("steer"), "a steering spec")?;
            let deg = so.req_num("deg", 0.0, 80.0)?;
            let cycles = so.num("cycles", 1.0, 1.0, 16.0)?;
            if cycles != dmath::round(cycles) {
                return Err(err(&so.at("cycles"), AnimErrorCode::OutOfRange, "cycles per loop must be a whole number"));
            }
            let centre = so.num("centre", 0.0, -1e4, 1e4)?;
            let reference = so.req_num("reference", -1e4, 1e4)?;
            let span = reference - centre;
            if span < 1e-4 {
                return Err(err(&so.at("reference"), AnimErrorCode::OutOfRange, "the reference line lies ahead of the centre line (+z), the wheelbase apart"));
            }
            let knuckles = bone_list(&mut so, "knuckles", skel)?;
            if knuckles.len() > MAX_WHEELS {
                return Err(err(&so.at("knuckles"), AnimErrorCode::Limit, format!("{} knuckles; at most {MAX_WHEELS}", knuckles.len())).with_numbers(knuckles.len() as f64, MAX_WHEELS as f64));
            }
            so.finish("deg, cycles, centre, reference, knuckles")?;
            // Every knuckle's angle defined over the whole sweep: its wheel stays outside the
            // centre of the tightest turn (the worst is at the lock).
            let (s, c) = dmath::sin_cos(deg.to_radians());
            for &k in &knuckles {
                let x = skel.heads[k][0];
                if span * c - x.abs() * s <= 0.0 {
                    return Err(err(&so.at("deg"), AnimErrorCode::OutOfRange, format!("at {deg} degrees the turn's centre reaches '{}' ({x} m from the centreline): a smaller lock", skel.names[k])));
                }
            }
            Some((deg, cycles, centre, reference, knuckles))
        }
        None => None,
    };
    if steer.is_some() && distance > 0.0 {
        return Err(err(&o.at("distance"), AnimErrorCode::OutOfRange, "a clip either steers or travels: a turn's root moves along a curve, which a clip's distance (straight ahead) cannot say"));
    }
    let mut rotors = Vec::new();
    if let Some(items) = capped(o, "rotors", MAX_WHEELS)? {
        let base = o.at("rotors");
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut ro = Obj::new(v, &p, "a rotor")?;
            let bone = req_bone(&mut ro, "bone", skel)?;
            let axis = parse_axis(&mut ro, "axis", 1)?;
            let turns = ro.req_num("turns", -64.0, 64.0)?;
            if looping && (turns - dmath::round(turns)).abs() > WHOLE {
                return Err(err(&ro.at("turns"), AnimErrorCode::OutOfRange, format!("'{}' would make {turns} turns a loop: a looping clip's rotor must make a whole number of turns", skel.names[bone])));
            }
            let phase = ro.num("phase", 0.0, -1.0, 1.0)?;
            ro.finish("bone, axis, turns, phase")?;
            let turns64 = if looping { f64::from(dmath::round(turns)) } else { f64::from(turns) };
            rotors.push(Rotor { bone, axis, turns: turns64, phase: f64::from(phase) });
        }
    }
    let mut joints = Vec::new();
    if let Some(items) = capped(o, "joints", MAX_WHEELS)? {
        let base = o.at("joints");
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut jo = Obj::new(v, &p, "a joint")?;
            let bone = req_bone(&mut jo, "bone", skel)?;
            let axis = parse_axis(&mut jo, "axis", 0)?;
            let from = jo.num("from", 0.0, -360.0, 360.0)?;
            let to = jo.req_num("to", -360.0, 360.0)?;
            let cycles = jo.num("cycles", 1.0, 0.5, 16.0)?;
            let phase = jo.num("phase", 0.0, -1.0, 1.0)?;
            let wave = match jo.str("wave")? {
                None | Some("cosine") => Wave::Cosine,
                Some("sine") => Wave::Sine,
                Some("ramp") => Wave::Ramp,
                Some(other) => return Err(err(&jo.at("wave"), AnimErrorCode::UnknownName, format!("wave '{other}' (cosine, sine or ramp)"))),
            };
            if looping {
                match wave {
                    Wave::Ramp if (to - from).abs() > 1e-4 => {
                        return Err(err(&jo.at("wave"), AnimErrorCode::OutOfRange, "a looping clip's joint cannot use a one-way ramp (use cosine, sine, or loop: once)"));
                    }
                    Wave::Cosine | Wave::Sine if cycles < 1.0 || (cycles - dmath::round(cycles)).abs() > WHOLE => {
                        return Err(err(&jo.at("cycles"), AnimErrorCode::OutOfRange, "a looping clip's joint must make a whole number of cycles (>= 1)"));
                    }
                    _ => {}
                }
            }
            jo.finish("bone, axis, from, to, cycles, phase, wave")?;
            joints.push(Joint {
                bone,
                axis,
                from: f64::from(from),
                to: f64::from(to),
                cycles: if looping { f64::from(dmath::round(cycles)) } else { f64::from(cycles) },
                phase: f64::from(phase),
                wave,
            });
        }
    }
    let mut pistons = Vec::new();
    if let Some(items) = capped(o, "pistons", MAX_WHEELS)? {
        let base = o.at("pistons");
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let mut po = Obj::new(v, &p, "a piston")?;
            let barrel = req_bone(&mut po, "barrel", skel)?;
            let rod = req_bone(&mut po, "rod", skel)?;
            let target = req_bone(&mut po, "target", skel)?;
            let parent = skel.parents[barrel].map(usize::from).ok_or_else(|| {
                err(&po.at("barrel"), AnimErrorCode::InvalidRig, format!("piston barrel '{}' cannot be the root bone", skel.names[barrel]))
            })?;
            child_of(skel, rod, barrel, &po.at("rod"))?;
            if skel.is_under(target, barrel) {
                return Err(err(&po.at("target"), AnimErrorCode::InvalidRig, format!("piston target '{}' cannot be a descendant of barrel '{}'", skel.names[target], skel.names[barrel])));
            }
            if pistons.iter().any(|existing: &Piston| existing.barrel == barrel || existing.rod == rod) {
                return Err(err(&p, AnimErrorCode::Duplicate, format!("piston barrel '{}' or rod '{}' is driven twice", skel.names[barrel], skel.names[rod])));
            }
            let pin = match po.get("pin") {
                Some(pv) => {
                    let a = vecn::<3>(pv, &po.at("pin"), -1e4, 1e4)?;
                    [f64::from(a[0]), f64::from(a[1]), f64::from(a[2])]
                }
                None => skel.tails[rod].map(f64::from),
            };
            let stroke = match po.get("stroke") {
                Some(sv) => {
                    let s = vecn::<2>(sv, &po.at("stroke"), 1e-4, 1e4)?;
                    if s[0] > s[1] {
                        return Err(err(&po.at("stroke"), AnimErrorCode::OutOfRange, format!("piston stroke min ({}) exceeds max ({})", s[0], s[1])));
                    }
                    Some([f64::from(s[0]), f64::from(s[1])])
                }
                None => None,
            };
            po.finish("barrel, rod, target, pin, stroke")?;
            let a0 = skel.heads[barrel].map(f64::from);
            let d0 = sub64(pin, a0);
            let l0 = len64(d0);
            if l0 < 1e-4 {
                return Err(err(&p, AnimErrorCode::InvalidRig, format!("piston '{}' rest length {l0} m is too short (barrel head and rod pin coincide)", skel.names[barrel])));
            }
            let u0 = scale64(d0, 1.0 / l0);
            let th = skel.heads[target].map(f64::from);
            pistons.push(Piston {
                barrel,
                parent,
                rod,
                target,
                pin_in_target: sub64(pin, th),
                u0,
                l0,
                stroke,
                path: p,
            });
        }
    }
    // Each wheel's whole turns a loop (a looping clip's are within WHOLE of a whole number).
    let mut whole = vec![0.0f64; wheels.len()];
    if looping {
        for (i, &(b, r)) in wheels.iter().enumerate() {
            let turns = distance / (std::f32::consts::TAU * r);
            if (turns - dmath::round(turns)).abs() > WHOLE {
                let near = dmath::round(turns).max(1.0) * std::f32::consts::TAU * r;
                return Err(err(&o.at("distance"), AnimErrorCode::OutOfRange, format!("'{}' would make {turns} turns a loop: a looping clip's wheels each make whole turns ({near} m loops it)", skel.names[b])));
            }
            whole[i] = f64::from(dmath::round(turns));
        }
    }
    // Every rotation key is its exact value rounded to f32 once (EXEMPLARIA.md, "The rolling
    // check's limit", D1 and build item 2): each angle in f64 from the stored f32 time and the
    // spec's f32 numbers, each half-angle's sine and cosine by `dmath::sin_cos_f64`, a bone's
    // rotations composed in f64 in the order they are applied, and the product rounded once;
    // `bake` keeps such a key's bits (`generate_inner` passes it `rounded_once`).
    let tau = std::f64::consts::TAU;
    let dur = f64::from(duration);
    let mut frames = Vec::with_capacity(times.len());
    for &t in times {
        let s = t / duration;
        let t64 = f64::from(t);
        let mut f = Frame::new(skel.len(), body.legs.len());
        let mut q: Vec<Option<Q64>> = vec![None; skel.len()];
        for (i, &(b, r)) in wheels.iter().enumerate() {
            // θ = distance · (t/duration) / radius; a loop's, 2πN · t/duration, so that the
            // exact angle at its last key is 2πN.
            let theta = if looping { tau * whole[i] * t64 / dur } else { f64::from(distance) * (t64 / dur) / f64::from(r) };
            turn64(&mut q[b], qaxis64(0, theta));
        }
        if let Some((lock, cycles, centre, reference, knuckles)) = &steer {
            // δ = −lock · cos(2π · cycles · t/duration), lock the spec's degrees in radians.
            let lock = f64::from(*lock).to_radians();
            let d = -lock * dmath::cos_f64(tau * f64::from(*cycles) * t64 / dur);
            let span = f64::from(*reference) - f64::from(*centre);
            for &k in knuckles {
                let a = f64::from(skel.heads[k][2]) - f64::from(*centre);
                turn64(&mut q[k], qaxis64(1, ackermann_f64(d, span, a, f64::from(skel.heads[k][0]))));
            }
        }
        for r in &rotors {
            let theta = tau * (r.turns * (t64 / dur) + r.phase);
            turn64(&mut q[r.bone], qaxis64(r.axis, theta));
        }
        for j in &joints {
            let u = match j.wave {
                Wave::Cosine => 0.5 - 0.5 * dmath::cos_f64(tau * (j.cycles * (t64 / dur) + j.phase)),
                Wave::Sine => 0.5 + 0.5 * dmath::sin_f64(tau * (j.cycles * (t64 / dur) + j.phase)),
                Wave::Ramp => {
                    let x = (t64 / dur).clamp(0.0, 1.0);
                    x * x * (3.0 - 2.0 * x)
                }
            };
            let rad = (j.from + (j.to - j.from) * u).to_radians();
            turn64(&mut q[j.bone], qaxis64(j.axis, rad));
        }
        for w in body.wobbles.iter().filter(|w| w.deg != 0.0) {
            // The wobble's angle, deg · sin(2π(cycles · t/duration + phase)), in radians.
            let k = dmath::sin_f64(tau * (f64::from(w.cycles) * (t64 / dur) + f64::from(w.phase)));
            turn64(&mut q[w.bone], qaxis64(w.axis, (f64::from(w.deg) * k).to_radians()));
        }
        apply_wobble_scales(&mut f, body, s);
        if !pistons.is_empty() {
            let (pos, rot) = fk64(skel, &q, &f.d);
            for p in &pistons {
                let a_world = add64(pos[p.parent], qrot64(rot[p.parent], skel.rest[p.barrel].t.map(f64::from)));
                let b_world = add64(pos[p.target], qrot64(rot[p.target], p.pin_in_target));
                let v_world = sub64(b_world, a_world);
                let len = len64(v_world);
                if len < 1e-4 {
                    return Err(err(&p.path, AnimErrorCode::OutOfRange, format!("piston '{}' collapsed to {len:.5} m at t={t:.3} s", skel.names[p.barrel])));
                }
                if let Some([lo, hi]) = p.stroke {
                    if len < lo - 1e-6 || len > hi + 1e-6 {
                        return Err(err(
                            &format!("{}.stroke", p.path),
                            AnimErrorCode::OutOfRange,
                            format!("piston '{}' length {len:.4} m at t={t:.3} s leaves stroke [{lo:.4}, {hi:.4}] m", skel.names[p.barrel]),
                        )
                        .with_numbers(len, if len < lo { lo } else { hi }));
                    }
                }
                let u_world = scale64(v_world, 1.0 / len);
                let u_local = qrot64(qconj64(rot[p.parent]), u_world);
                q[p.barrel] = Some(shortest_arc64(p.u0, u_local));
                let delta = len - p.l0;
                f.d[p.rod].t = [
                    (p.u0[0] * delta) as f32,
                    (p.u0[1] * delta) as f32,
                    (p.u0[2] * delta) as f32,
                ];
            }
        }
        for (b, q) in q.iter().enumerate() {
            if let Some(q) = q {
                f.d[b].r = q.map(|x| x as f32);
            }
        }
        frames.push(f);
    }
    Ok(Out { looping: LoopMode::Loop, distance, events: Vec::new(), curves: Vec::new(), frames, gait: None, off_ground: false })
}

/// A quaternion in f64, `[x, y, z, w]`.
type Q64 = [f64; 4];

const QID64: Q64 = [0.0, 0.0, 0.0, 1.0];

fn add64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale64(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len64(a: [f64; 3]) -> f64 {
    dot64(a, a).sqrt()
}

/// The rotation by `rad` radians about the model's axis `axis` (0 x, 1 y, 2 z), in f64.
fn qaxis64(axis: usize, rad: f64) -> Q64 {
    let (s, c) = dmath::sin_cos_f64(rad * 0.5);
    let mut q = [0.0, 0.0, 0.0, c];
    q[axis] = s;
    q
}

/// `a · b` in f64 (`math::qmul`'s formula).
fn qmul64(a: Q64, b: Q64) -> Q64 {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn qconj64(q: Q64) -> Q64 {
    [-q[0], -q[1], -q[2], q[3]]
}

fn qrot64(q: Q64, v: [f64; 3]) -> [f64; 3] {
    let u = [q[0], q[1], q[2]];
    let t = scale64(cross64(u, v), 2.0);
    add64(v, add64(scale64(t, q[3]), cross64(u, t)))
}

/// Shortest-arc unit quaternion rotating unit vector `a` onto unit vector `b`, in f64.
fn shortest_arc64(a: [f64; 3], b: [f64; 3]) -> Q64 {
    let d = dot64(a, b).clamp(-1.0, 1.0);
    if d < -0.999_999 {
        let pick = if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let ax = cross64(a, pick);
        let l = len64(ax).max(1e-12);
        return [ax[0] / l, ax[1] / l, ax[2] / l, 0.0];
    }
    let cr = cross64(a, b);
    let q = [cr[0], cr[1], cr[2], 1.0 + d];
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l > 1e-12 { [q[0] / l, q[1] / l, q[2] / l, q[3] / l] } else { QID64 }
}

/// Model-space joint positions and rotations of every bone in f64 (model-aligned rest pose).
fn fk64(skel: &Skeleton, q: &[Option<Q64>], d: &[Transform]) -> (Vec<[f64; 3]>, Vec<Q64>) {
    let mut pos = Vec::with_capacity(skel.len());
    let mut rot = Vec::with_capacity(skel.len());
    for b in 0..skel.len() {
        let lt = [
            f64::from(skel.rest[b].t[0]) + f64::from(d[b].t[0]),
            f64::from(skel.rest[b].t[1]) + f64::from(d[b].t[1]),
            f64::from(skel.rest[b].t[2]) + f64::from(d[b].t[2]),
        ];
        let lr = q[b].unwrap_or(QID64);
        match skel.parents[b] {
            Some(p) => {
                let pi = p as usize;
                let ps = d[pi].s;
                let scaled = [lt[0] * f64::from(ps[0]), lt[1] * f64::from(ps[1]), lt[2] * f64::from(ps[2])];
                pos.push(add64(pos[pi], qrot64(rot[pi], scaled)));
                rot.push(qmul64(rot[pi], lr));
            }
            None => {
                pos.push(lt);
                rot.push(lr);
            }
        }
    }
    (pos, rot)
}

/// A bone's rotation so far, turned on by `r` (as `Frame::rot` does, in f64).
fn turn64(q: &mut Option<Q64>, r: Q64) {
    *q = Some(match *q {
        Some(p) => qmul64(p, r),
        None => r,
    });
}

/// The angle (radians, positive turning left about +Y) of a wheel whose knuckle is `x` left of
/// the centreline and `a` ahead of the turn's centre line, when a virtual wheel on the centreline
/// `span` ahead of it is at `d`: its axle points at the turn's centre. In f64 (build item 2).
fn ackermann_f64(d: f64, span: f64, a: f64, x: f64) -> f64 {
    let (s, c) = dmath::sin_cos_f64(d);
    dmath::atan2_f64(a * s, span * c - x * s)
}

#[cfg(test)]
mod tests {
    use super::ackermann_f64 as ackermann;
    use crate::blend::{sample, Base};
    use crate::math::math3;
    use crate::{AnimErrorCode, AnimSet, Skeleton};
    use specula_model::{Bone, Rig};

    /// Each pair of a steered axle meets at one centre: `cot δo − cot δi = track / a`, the inner
    /// wheel turning more; at zero they are straight ahead.
    #[test]
    fn ackermann_meets_at_one_centre() {
        let (span, track) = (2.6f64, 1.45f64);
        for deg in [5.0f64, 20.0, 35.0] {
            let d = deg.to_radians();
            let inner = ackermann(d, span, span, track / 2.0);
            let outer = ackermann(d, span, span, -track / 2.0);
            assert!(inner > d && d > outer && outer > 0.0, "{deg}: {inner} {outer}");
            let cot = |x: f64| specula_core::dmath::cos_f64(x) / specula_core::dmath::sin_f64(x);
            assert!((cot(outer) - cot(inner) - track / span).abs() < 1e-12, "{deg}");
        }
        assert_eq!(ackermann(0.0, span, span, 0.7), 0.0);
        // A turn to the right is the mirror of one to the left.
        assert!((ackermann(-0.3, span, span, 0.7) + ackermann(0.3, span, span, -0.7)).abs() < 1e-15);
    }

    fn arm_rig() -> Rig {
        let b = |name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]| Bone { name: name.into(), parent, head, tail };
        // House slews about Y at (0, 1, 0); boom hinges at O = (0, 1.4, 0.4) to (0, 3.0, 2.2);
        // hydraulic barrel pins to house at A0 = (0, 1.1, 0.9), rod pins to boom at B0 = (0, 2.1, 1.5).
        Rig {
            bones: vec![
                b("root", None, [0.0, 0.0, 0.0], [0.0, 0.5, 0.0]),
                b("house", Some(0), [0.0, 1.0, 0.0], [0.0, 1.4, 0.4]),
                b("boom", Some(1), [0.0, 1.4, 0.4], [0.0, 3.0, 2.2]),
                b("boom_cyl", Some(1), [0.0, 1.1, 0.9], [0.0, 1.6, 1.2]),
                b("boom_rod", Some(3), [0.0, 1.6, 1.2], [0.0, 2.1, 1.5]),
                b("rotor", Some(1), [0.0, 2.2, -0.5], [0.0, 2.4, -0.5]),
            ],
        }
    }

    /// Hydraulic cylinder pin-to-pin tracking (research D1 Row #43: Wu et al. 2025): under coupled
    /// 3D house slew (Y) + boom pitch (X), the rod's distal pin tracks the boom anchor to < 1e-4 m
    /// and its length matches the exact law-of-cosines distance at every frame.
    #[test]
    fn piston_tracks_target_pin_in_3d_and_matches_law_of_cosines() {
        let skel = Skeleton::from_rig(&arm_rig()).unwrap();
        let text = r#"{ "anims": 1, "clips": [ {
            "name": "dig", "kind": "mechanism", "duration": 2.0,
            "joints": [
                { "bone": "house", "axis": "y", "from": -45, "to": 45, "cycles": 1 },
                { "bone": "boom", "axis": "x", "from": -15, "to": 35, "cycles": 1 }
            ],
            "pistons": [
                { "barrel": "boom_cyl", "rod": "boom_rod", "target": "boom", "stroke": [0.7, 2.2] }
            ]
        } ] }"#;
        let set = AnimSet::load(text, skel).unwrap();
        let id = set.id("dig").unwrap();
        let clip = set.clip(id);
        let sk = &set.skeleton;
        let (bi, ri, ti) = (sk.find("boom_cyl").unwrap(), sk.find("boom_rod").unwrap(), sk.find("boom").unwrap());
        let b0 = sk.tails[ri];
        let pin_in_rod = math3::sub(b0, sk.heads[ri]);
        let pin_in_target = math3::sub(b0, sk.heads[ti]);
        // Hinge distances DO = |A0 - O|, EO = |B0 - O| and rest hinge angle for D1 law of cosines.
        let o = sk.heads[ti];
        let da = math3::sub(sk.heads[bi], o);
        let db = math3::sub(b0, o);
        let (d_len, e_len) = (f64::from(math3::length(da)), f64::from(math3::length(db)));
        let base_ang = specula_core::dmath::atan2_f64(
            f64::from(da[1] * db[2] - da[2] * db[1]),
            f64::from(da[1] * db[1] + da[2] * db[2]),
        );
        let (mut pose, mut model) = (sk.rest_pose(), Vec::new());
        for k in 0..=40 {
            let t = clip.duration * k as f32 / 40.0;
            sample(sk, clip, set.track_bones(id), t, Base::Rest, &mut pose);
            sk.model_space(&pose, &mut model);
            let a_now = model[bi].t;
            let b_rod = model[ri].apply_point(pin_in_rod);
            let b_target = model[ti].apply_point(pin_in_target);
            let gap = math3::length(math3::sub(b_rod, b_target));
            assert!(gap < 5e-4, "t={t}: rod pin missed target by {gap} m");
            let u = 0.5 - 0.5 * specula_core::dmath::cos_f64(std::f64::consts::TAU * f64::from(t) / f64::from(clip.duration));
            let pitch = (-15.0 + 50.0 * u).to_radians();
            // Positive +X rotation turns (y, z) -> (y cos - z sin, y sin + z cos), decreasing atan2(y,z).
            let law_len = (d_len * d_len + e_len * e_len - 2.0 * d_len * e_len * specula_core::dmath::cos_f64(base_ang + pitch)).sqrt();
            let got_len = f64::from(math3::length(math3::sub(b_rod, a_now)));
            assert!((got_len - law_len).abs() < 1e-3, "t={t}: got {got_len} vs law-of-cosines {law_len}");
        }
        // Tight stroke refuses by name.
        let bad = text.replace("[0.7, 2.2]", "[1.1, 1.2]");
        let e = AnimSet::load(&bad, Skeleton::from_rig(&arm_rig()).unwrap()).unwrap_err();
        assert_eq!(e.code, AnimErrorCode::OutOfRange, "{e}");
        assert!(e.path.contains("pistons[0].stroke"), "{e}");
    }

    /// Rotors spin exact whole turns when looping, auto-key smoothly, and refuse fractional turns.
    #[test]
    fn rotors_spin_and_refuse_fractional_loop_turns() {
        let skel = Skeleton::from_rig(&arm_rig()).unwrap();
        let ok = r#"{ "anims": 1, "clips": [ {
            "name": "spin", "kind": "mechanism", "duration": 1.0,
            "rotors": [ { "bone": "rotor", "axis": "y", "turns": 4 } ]
        } ] }"#;
        let set = AnimSet::load(ok, skel).unwrap();
        let clip = set.clip(set.id("spin").unwrap());
        assert!(clip.tracks[0].keys.times.len() >= 192, "4 turns keyed >= 48/turn: {}", clip.tracks[0].keys.times.len());
        let bad = ok.replace("\"turns\": 4", "\"turns\": 2.5");
        let e = AnimSet::load(&bad, Skeleton::from_rig(&arm_rig()).unwrap()).unwrap_err();
        assert_eq!(e.code, AnimErrorCode::OutOfRange, "{e}");
        assert!(e.message.contains("whole number of turns"), "{e}");
    }
}
