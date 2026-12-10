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

use super::*;
use crate::math::qaxis_rad;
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
            Some((deg.to_radians(), cycles, centre, span, knuckles))
        }
        None => None,
    };
    if steer.is_some() && distance > 0.0 {
        return Err(err(&o.at("distance"), AnimErrorCode::OutOfRange, "a clip either steers or travels: a turn's root moves along a curve, which a clip's distance (straight ahead) cannot say"));
    }
    if looping {
        for &(b, r) in &wheels {
            let turns = distance / (std::f32::consts::TAU * r);
            if (turns - dmath::round(turns)).abs() > WHOLE {
                let near = dmath::round(turns).max(1.0) * std::f32::consts::TAU * r;
                return Err(err(&o.at("distance"), AnimErrorCode::OutOfRange, format!("'{}' would make {turns} turns a loop: a looping clip's wheels each make whole turns ({near} m loops it)", skel.names[b])));
            }
        }
    }
    let frames = times
        .iter()
        .map(|&t| {
            let s = t / duration;
            let mut f = Frame::new(skel.len(), body.legs.len());
            for &(b, r) in &wheels {
                f.rot(b, qaxis_rad([1.0, 0.0, 0.0], distance * s / r));
            }
            if let Some((lock, cycles, centre, span, knuckles)) = &steer {
                let d = -lock * cos_turns(cycles * s);
                for &k in knuckles {
                    f.rot(k, qaxis_rad([0.0, 1.0, 0.0], ackermann(d, *span, skel.heads[k][2] - centre, skel.heads[k][0])));
                }
            }
            apply_wobbles(&mut f, body, s);
            f
        })
        .collect();
    Ok(Out { looping: LoopMode::Loop, distance, events: Vec::new(), curves: Vec::new(), frames })
}

/// The angle (radians, positive turning left about +Y) of a wheel whose knuckle is `x` left of
/// the centreline and `a` ahead of the turn's centre line, when a virtual wheel on the centreline
/// `span` ahead of it is at `d`: its axle points at the turn's centre.
pub(super) fn ackermann(d: f32, span: f32, a: f32, x: f32) -> f32 {
    let (s, c) = dmath::sin_cos(d);
    dmath::atan2(a * s, span * c - x * s)
}

#[cfg(test)]
mod tests {
    use super::ackermann;

    /// Each pair of a steered axle meets at one centre: `cot δo − cot δi = track / a`, the inner
    /// wheel turning more; at zero they are straight ahead.
    #[test]
    fn ackermann_meets_at_one_centre() {
        let (span, track) = (2.6f32, 1.45f32);
        for deg in [5.0f32, 20.0, 35.0] {
            let d = deg.to_radians();
            let inner = ackermann(d, span, span, track / 2.0);
            let outer = ackermann(d, span, span, -track / 2.0);
            assert!(inner > d && d > outer && outer > 0.0, "{deg}: {inner} {outer}");
            let cot = |x: f32| specula_core::dmath::cos(x) / specula_core::dmath::sin(x);
            assert!((cot(outer) - cot(inner) - track / span).abs() < 1e-4, "{deg}");
        }
        assert_eq!(ackermann(0.0, span, span, 0.7), 0.0);
        // A turn to the right is the mirror of one to the left.
        assert!((ackermann(-0.3, span, span, 0.7) + ackermann(0.3, span, span, -0.7)).abs() < 1e-6);
    }
}
