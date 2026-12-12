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
//! - Deterministic: `specula_core::dmath` for every angle.
//! - **Every rotation key is its exact rotation rounded to f32 once** (EXEMPLARIA.md, "The
//!   rolling check's limit", build item 2): angles in f64 from the stored f32 times (a looping
//!   clip's wheel at `2πN · t/duration`, N its whole turns, so that its last key's exact angle is
//!   2πN), a bone's rotations composed in f64, and the key kept as rounded (not normalised again).

use super::*;
use specula_core::dmath;

/// The most wheels or knuckles one clip turns.
pub const MAX_WHEELS: usize = 16;
/// How near a whole number of turns a looping clip's wheels must be (turns).
const WHOLE: f32 = 1e-3;

/// The turns the fastest wheel of a `mechanism` spec makes over the clip (its `distance`, or one
/// turn of the first wheel when a looping clip gives none, over the least radius), read from the
/// spec before it is generated so that its default key count can key it (EXEMPLARIA.md, "The
/// rolling check's limit", D5: [`super::mechanism_intervals`]).
/// `None` with no wheel or no travel; a spec the generator refuses is refused there, by name.
pub(super) fn turns_most(spec: &Json, looping: bool) -> Option<f64> {
    let radii: Vec<f64> = spec.get("wheels")?.as_array()?.iter().filter_map(|w| w.get("radius")?.as_f64()).filter(|r| *r > 0.0 && r.is_finite()).collect();
    let least = radii.iter().copied().fold(f64::INFINITY, f64::min);
    let distance = match spec.get("distance") {
        Some(d) => d.as_f64()?,
        None if looping => std::f64::consts::TAU * *radii.first()?,
        None => 0.0,
    };
    let turns = distance / (std::f64::consts::TAU * least);
    (turns > 0.0 && turns.is_finite()).then_some(turns)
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
    let frames = times
        .iter()
        .map(|&t| {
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
            for w in body.wobbles.iter().filter(|w| w.deg != 0.0) {
                // The wobble's angle, deg · sin(2π(cycles · t/duration + phase)), in radians.
                let k = dmath::sin_f64(tau * (f64::from(w.cycles) * (t64 / dur) + f64::from(w.phase)));
                turn64(&mut q[w.bone], qaxis64(w.axis, (f64::from(w.deg) * k).to_radians()));
            }
            for (b, q) in q.iter().enumerate() {
                if let Some(q) = q {
                    f.d[b].r = q.map(|x| x as f32);
                }
            }
            apply_wobble_scales(&mut f, body, s);
            f
        })
        .collect();
    Ok(Out { looping: LoopMode::Loop, distance, events: Vec::new(), curves: Vec::new(), frames, gait: None })
}

/// A quaternion in f64, `[x, y, z, w]`.
type Q64 = [f64; 4];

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
}
