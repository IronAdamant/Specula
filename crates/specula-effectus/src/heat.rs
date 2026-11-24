//! Colour from temperature: what a hot thing looks like as it cools.
//!
//! A particle of flame, a spark or a fireball is hot gas or a hot body that cools from the
//! moment it is made. Its temperature, as a fraction θ of the hottest it starts at, falls as
//! Newton's law of cooling has it:
//!
//! ```text
//! θ(u) = θa + (1 − θa) · e^(−k·u)      u = age / lifetime, θa the fraction it cools towards
//! ```
//!
//! Its hue follows θ along the stops an entry gives (by default a blackbody's: white-yellow,
//! orange, deep red, dark soot; each stop is a colour role, so a project's palette still decides
//! the look), and its brightness falls as a power of θ (radiance rises as T⁴; `power` softens it
//! to what a frame's exposure keeps visible). So a flame's colour comes from its age because it
//! is cooling, not from a gradient picked by hand. The result is an ordinary colour curve the
//! particle system takes (up to 16 keys).

use crate::args::{hex, hex_of};
use specula_core::dmath;
use specula_core::Json;

/// How a part cools: `k` the rate over its life, `ambient` the fraction θ falls towards,
/// `power` the brightness against θ.
#[derive(Clone, Copy, Debug)]
pub struct Cooling {
    pub k: f32,
    pub ambient: f32,
    pub power: f32,
}

/// θ at `u` (0..1 of a life).
pub fn theta(c: Cooling, u: f32) -> f32 {
    c.ambient + (1.0 - c.ambient) * dmath::exp(-c.k * u)
}

/// A colour curve of `n` keys (2..16): the stops are `(θ, "#rrggbb")` from the hottest (θ = 1)
/// down, and a key's colour is the stops' colour at its θ times θ^power.
pub fn curve(stops: &[(f32, &str)], c: Cooling, n: usize) -> Json {
    let n = n.clamp(2, 16);
    let stops: Vec<(f32, [f32; 3])> = stops.iter().map(|(t, s)| (*t, hex(s).unwrap_or([1.0; 3]))).collect();
    let at = |t: f32| -> [f32; 3] {
        let first = stops[0];
        if t >= first.0 {
            return first.1;
        }
        for w in stops.windows(2) {
            let ((t0, c0), (t1, c1)) = (w[0], w[1]);
            if t >= t1 {
                let f = (t - t1) / (t0 - t1).max(1e-6);
                return [c1[0] + (c0[0] - c1[0]) * f, c1[1] + (c0[1] - c1[1]) * f, c1[2] + (c0[2] - c1[2]) * f];
            }
        }
        stops[stops.len() - 1].1
    };
    Json::arr((0..n).map(|i| {
        let u = i as f32 / (n - 1) as f32;
        let t = theta(c, u);
        let b = dmath::pow(t.max(1e-4), c.power);
        let col = at(t).map(|x| x * b);
        Json::arr([Json::from(dmath::round_f64(f64::from(u) * 1000.0) / 1000.0), Json::from(hex_of(col).as_str())])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cooling_part_darkens_and_reddens_with_age() {
        let c = Cooling { k: 1.6, ambient: 0.2, power: 1.5 };
        let j = curve(&[(1.0, "#ffe6b0"), (0.6, "#ff8a2a"), (0.3, "#a02808")], c, 6);
        let keys = j.as_array().unwrap();
        assert_eq!(keys.len(), 6);
        let col = |i: usize| hex(keys[i].as_array().unwrap()[1].as_str().unwrap()).unwrap();
        let lum = |c: [f32; 3]| c[0] + c[1] + c[2];
        for i in 1..6 {
            assert!(lum(col(i)) < lum(col(i - 1)), "key {i} is not darker");
        }
        // Green falls faster than red: the hue moves from yellow to red, never to pink or blue.
        let (a, b) = (col(0), col(5));
        assert!(a[1] / a[0] > b[1] / b[0]);
        assert!(b[2] <= b[1] + 0.01);
        assert!(theta(c, 0.0) == 1.0 && theta(c, 1.0) > 0.2);
    }
}
