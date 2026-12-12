//! **Thinning that does not flicker** (docs/design/VFX.md, "Budgets, LOD and culling"). Where
//! what is drawn is thinned (distance LOD, the particle and work budgets, the fill cap), whether a
//! particle is drawn is a function of its own identity and of how much is thinned, never of the
//! frame or the time:
//!
//! - **Its rank** ([`rank`]): a number in [0, 1) fixed for its whole life and the same on every
//!   machine, from its index in its emitter's stream (its birth, or its burst cycle and place) and
//!   its own hash. A particle is drawn when its rank is below the emitter's keep fraction, so the
//!   rule is **monotone**: one dropped at a lesser thinning stays dropped at a greater one, and as
//!   the thinning rises and falls the drawn set changes at its edge only: between two frames, by
//!   at most the particles whose rank lies between the two keep fractions. The ranks are uniform
//!   and nested by powers of two ([`stride`]): an emitter thinned to `keep` visits at most twice
//!   the indices it keeps, and the indices visited at a greater thinning are among those visited
//!   at a lesser one (the visiting by a plain stride of `1/keep` was not nested: indices dropped at
//!   a keep of a half came back at a third).
//! - **The fill cap's share is held steady** ([`crate::budget::allocate_steady`]): the fraction
//!   the fill cap keeps of an emitter is computed at fixed moments [`STEP_S`] apart (anchored at
//!   multiples of it, so the same tick gives the same answer on any machine, at any frame rate),
//!   each moment taking the least of what the cap needs at every moment near it, held flat for
//!   [`HOLD_S`] either side and allowed to change by at most [`RATE`] a second beyond that; between
//!   two moments it is interpolated. So it falls **before** a burst that needs it (never at once
//!   as the burst comes), rises slowly after, and never has a dip narrower than `2 × HOLD_S`: a
//!   particle drawn in one frame, dropped in the next and drawn again in the one after cannot
//!   happen while the view stands still.
//! - **The edge fades** ([`weight`]): the particles whose rank lies within [`FADE`] of the edge
//!   are drawn with their alpha scaled down towards it, so a particle leaves (and comes back) by
//!   fading, over at least `FADE / ((1 + FADE) × RATE)` seconds (0.2 s, twelve frames at 60 Hz),
//!   never at full opacity. A fade is one change of light, not two: one particle's thinning can
//!   make at most one flash (a fade out and a fade back) in `2 × 0.2` seconds, under the three a
//!   second the flash rule allows, and only while the fill passes the cap. To keep the cap with
//!   the faded particles counted, the share is computed against the cap divided by `1 + FADE`:
//!   the fade begins there, and particles are dropped only past the cap itself.
//! - **What was evaluated is cut by rank too** ([`fill_cut`]): where the particles drawn pass the
//!   cap though the expected fill did not (a size curve spiking in a burst, more than the mean
//!   counted), the highest ranks are dropped. This cut is per frame: it is the one place a
//!   particle's being drawn can still change from one frame to the next, at its edge, and it acts
//!   only where the expectation misses (the governor's case: an eye inside an effect).
//!
//! The engine's draw path and the measured check ([`crate::pictura`]) both thin through this
//! module and [`crate::budget::allocate_steady`]: the same function, so the check draws what the
//! engine draws.

use specula_core::dmath;

/// The width of the fade at the edge of what is kept, as a share of the ranks kept.
pub const FADE: f32 = 0.25;
/// The most the fill cap's share of an emitter changes in a second (beyond [`HOLD_S`]).
pub const RATE: f32 = 1.0;
/// Seconds the fill cap's share is held flat either side of a moment that needs it.
pub const HOLD_S: f64 = 0.1;
/// Seconds between the moments the fill cap's share is computed at (from time zero).
pub const STEP_S: f64 = 0.05;

/// A particle's rank: uniform in [0, 1), from its index in its emitter's stream and `unit` (its own
/// hash as a number in [0, 1)). An index with `j` trailing zero bits ranks in
/// `[2^-(j+1), 2^-j)`: half of all indices (the odd) rank in the top half, a quarter in the next
/// quarter, and so on, each spread over its interval by its hash, so the ranks are uniform and
/// those below `2^-j` are all multiples of `2^j` ([`stride`]).
pub fn rank(index: u64, unit: f32) -> f32 {
    let j = index.trailing_zeros().min(100);
    // 2^-(j+1), exactly (an f32's exponent bits; j + 1 at most 101, within the normal range).
    let scale = f32::from_bits((127 - (j + 1)) << 23);
    ((1.0 + unit.clamp(0.0, 1.0)) * scale).min(1.0 - f32::EPSILON)
}

/// The power of two whose multiples hold every index ranked below `keep` (so an emitter thinned to
/// `keep` visits only those, at most twice what it keeps): 1 for a keep above a half.
pub fn stride(keep: f32) -> u64 {
    let mut s = 1u64;
    // Indices with `j` trailing zeros rank at least 2^-(j+1): visit those whose least rank is
    // below keep.
    while s < (1 << 40) && 1.0 / (2.0 * s as f32) >= keep {
        s *= 2;
    }
    s
}

/// The weight (alpha multiplier) of a particle of `rank` drawn under `top` and `band`
/// ([`crate::eval::EmitterPlan::fade_top`], `fade_band`): one below `top - band`, falling to none
/// at `top`.
pub fn weight(rank: f32, top: f32, band: f32) -> f32 {
    if band <= 0.0 || !top.is_finite() {
        return 1.0;
    }
    ((top - rank) / band).clamp(0.0, 1.0)
}

/// What the fill cap knows of a view: where the eye is and looks, and how it projects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub eye: [f32; 3],
    /// Unit vector.
    pub forward: [f32; 3],
    /// An orthographic view's height in metres; `None`: perspective.
    pub ortho: Option<f32>,
    pub fov_y_deg: f32,
    pub width: u32,
    pub height: u32,
}

impl Sight {
    /// The measured check's view ([`crate::pictura`]): 3 m back along +Z, looking down −Z.
    pub fn check() -> Sight {
        use crate::pictura::{EYE_DISTANCE, FOV_Y_DEG, HEIGHT, WIDTH};
        Sight { eye: [0.0, 0.0, EYE_DISTANCE], forward: [0.0, 0.0, -1.0], ortho: None, fov_y_deg: FOV_Y_DEG, width: WIDTH, height: HEIGHT }
    }

    /// Screen pixels a metre at `distance` metres.
    pub fn px_per_m(&self, distance: f32) -> f32 {
        match self.ortho {
            Some(h) => self.height as f32 / h.max(1e-3),
            None => {
                let half = dmath::tan(self.fov_y_deg.to_radians() * 0.5).max(1e-3);
                self.height as f32 * 0.5 / (half * distance.max(0.05))
            }
        }
    }

    /// Pixels in the view.
    pub fn screen(&self) -> f32 {
        (self.width * self.height) as f32
    }
}

/// Pixels a drawn particle counts against the fill cap, weighted by its alpha: a camera-facing
/// quad at `ppm` pixels a metre (its instance's distance), with its streak when `long`; a flat
/// one at its own depth and slant, never more than the view.
pub fn quad_px(q: &crate::eval::Particle, ppm: f32, long: bool, sight: &Sight) -> f32 {
    if q.facing != [0.0; 3] {
        let p = q.position;
        let n = q.facing;
        let to_eye = match sight.ortho {
            Some(_) => [-sight.forward[0], -sight.forward[1], -sight.forward[2]],
            None => [sight.eye[0] - p[0], sight.eye[1] - p[1], sight.eye[2] - p[2]],
        };
        let d = (to_eye[0] * to_eye[0] + to_eye[1] * to_eye[1] + to_eye[2] * to_eye[2]).sqrt().max(1e-3);
        let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let slant = ((n[0] * to_eye[0] + n[1] * to_eye[1] + n[2] * to_eye[2]) / (d * nl)).abs();
        let along = ((p[0] - sight.eye[0]) * sight.forward[0] + (p[1] - sight.eye[1]) * sight.forward[1] + (p[2] - sight.eye[2]) * sight.forward[2]).max(0.05);
        let k = sight.px_per_m(along);
        return (q.size * k * q.size * k * slant).min(sight.screen()) * q.color[3];
    }
    let side = q.size * ppm;
    // A quad larger than the view covers the view.
    let px = if long {
        let l = (q.stretch[0] * q.stretch[0] + q.stretch[1] * q.stretch[1] + q.stretch[2] * q.stretch[2]).sqrt();
        side * (q.size + l) * ppm
    } else {
        side * side
    };
    px.min(sight.screen()) * q.color[3]
}

/// The fill cap on what was evaluated (an estimate can't see a size curve spiking in a burst):
/// `items` are each particle's (rank, pixels); the particles of lowest rank are kept while their
/// pixels fit within `cap`, and the rest dropped (every effect alike). Returns the rank from which
/// particles are dropped (infinite when all fit). Monotone: the particles kept under a smaller
/// cap are among those kept under a larger. **This one is per frame** (what was drawn, not what is
/// expected): it acts only where the expected fill misses what is drawn, as where the eye stands
/// inside an effect, and there its edge can move from one frame to the next (the governor's case).
pub fn fill_cut(items: &mut [(f32, f32)], cap: f32) -> f32 {
    let total: f32 = items.iter().map(|x| x.1).sum();
    if total <= cap {
        return f32::INFINITY;
    }
    items.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut sum = 0.0f32;
    for &(r, px) in items.iter() {
        if sum + px > cap {
            return r;
        }
        sum += px;
    }
    f32::INFINITY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(i: u64) -> f32 {
        (crate::noise::hash3(0x5EED, i as u32, (i >> 32) as u32) >> 8) as f32 / 16_777_216.0
    }

    #[test]
    fn ranks_are_uniform_and_nested_by_their_strides() {
        let n = 1u64 << 16;
        let ranks: Vec<f32> = (0..n).map(|i| rank(i, unit(i))).collect();
        assert!(ranks.iter().all(|r| (0.0..1.0).contains(r)));
        for keep in [0.9f32, 0.6, 0.5, 0.37, 0.25, 0.1, 0.03, 0.004] {
            let kept = ranks.iter().filter(|r| **r < keep).count() as f64 / n as f64;
            assert!((kept - f64::from(keep)).abs() < 0.01 + f64::from(keep) * 0.05, "keep {keep}: {kept}");
            // Every index ranked below keep is a multiple of its stride, and the stride visits
            // at most twice what it keeps.
            let s = stride(keep);
            assert!(ranks.iter().enumerate().all(|(i, r)| *r >= keep || (i as u64).is_multiple_of(s)), "keep {keep}, stride {s}");
            assert!((n / s) as f64 <= 2.0 * f64::from(keep) * n as f64 + 2.0, "keep {keep}: stride {s} visits {} of {n}", n / s);
        }
    }

    #[test]
    fn what_is_dropped_at_a_lesser_thinning_stays_dropped_at_a_greater() {
        let ranks: Vec<f32> = (0..4096u64).map(|i| rank(i, unit(i))).collect();
        let keeps = [1.0f32, 0.8, 0.51, 0.5, 0.49, 0.34, 0.33, 0.2, 0.05];
        for w in keeps.windows(2) {
            let (more, less) = (w[0], w[1]);
            for (i, r) in ranks.iter().enumerate() {
                assert!(!(*r < less && *r >= more), "index {i} is drawn at keep {less} but not at {more}");
            }
        }
    }

    #[test]
    fn the_edge_fades() {
        assert_eq!(weight(0.1, f32::INFINITY, 0.0), 1.0);
        assert_eq!(weight(0.1, 0.5, 0.125), 1.0);
        assert!((weight(0.45, 0.5, 0.125) - 0.4).abs() < 1e-6);
        assert_eq!(weight(0.5, 0.5, 0.125), 0.0);
    }
}
