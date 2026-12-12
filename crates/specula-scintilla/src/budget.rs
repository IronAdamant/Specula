//! The frame's particle budget, shared out deterministically (docs/design/VFX.md, "Budgets, LOD
//! and culling"): distance LOD first, then `max_particles` and the CPU work budget by priority
//! and distance, then the fill-rate cap, biggest screen contributors thinned first. Scratch is the caller's and reused.

use specula_core::dmath;

/// The most a thinned emitter's particles grow to keep its weight (the size boost's cap).
pub const MAX_SIZE_BOOST: f32 = 1.5;

/// One visible emitter, as the budget sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub priority: f32,
    /// Metres from the camera.
    pub distance: f32,
    /// Ties: entity id and emitter index, so the order never depends on anything else.
    pub key: u64,
    /// Particles expected alive now (analytic).
    pub expected: f32,
    /// Estimated screen pixels one of its particles covers.
    pub px_per_particle: f32,
    /// CPU work one of its particles costs ([`crate::eval::work_per_particle`]).
    pub work: f32,
    /// Fraction its distance LOD keeps.
    pub lod_keep: f32,
}

/// What one emitter keeps: [`crate::eval::EmitterPlan`]'s `keep`, `size_boost`, `fade_top` and
/// `fade_band`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub keep: f32,
    pub size_boost: f32,
    pub fade_top: f32,
    pub fade_band: f32,
}

impl Share {
    /// `keep` of it, unfaded.
    pub fn whole(keep: f32) -> Share {
        Share { keep, size_boost: 1.0, fade_top: f32::INFINITY, fade_band: 0.0 }
    }
}

/// Scratch for [`allocate_steady`], the caller's and reused.
#[derive(Debug, Default)]
pub struct Scratch {
    order: Vec<u32>,
    values: Vec<f32>,
    unit: Vec<f32>,
    at: Vec<f32>,
    /// What the cap keeps of each candidate at each moment sampled (moment-major).
    q: Vec<f32>,
}

/// Totals of one allocation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BudgetStats {
    /// Expected particles before any thinning.
    pub expected: f32,
    /// After LOD, the particle budget and the fill cap.
    pub kept: f32,
    /// Estimated pixels covered after thinning, and before the fill cap.
    pub fill_px: f32,
    pub fill_px_before_cap: f32,
    /// Expected CPU work after thinning.
    pub work: f32,
    /// The particle budget, the work budget or the fill cap cut something.
    pub over_particles: bool,
    pub over_work: bool,
    pub over_fill: bool,
}

/// Pixels one of `m`'s particles covers, on the mean over its life ([`Candidate::px_per_particle`]),
/// in `inst` at `px_per_m` pixels a metre (at the instance's distance) in a view of `screen`
/// pixels: the mean of size² × alpha (a spiking size curve counts by its square), times the
/// instance's size and scale squared; a beam's segments as long as its path to its target, cut
/// in its segments; never more than the view (camera-facing or flat). The engine's frame and the
/// measured check both share the fill cap by it.
pub fn px_per_particle(inst: &crate::eval::Instance, m: &crate::effect::Emitter, px_per_m: f32, screen: f32) -> f32 {
    let px_m = inst.params.size * inst.placement.scale * px_per_m;
    let area = match (&m.beam, inst.target) {
        (Some(b), Some(_)) => {
            let (a, z) = crate::eval::beam_ends(inst, m, b);
            let len = ((z[0] - a[0]) * (z[0] - a[0]) + (z[1] - a[1]) * (z[1] - a[1]) + (z[2] - a[2]) * (z[2] - a[2])).sqrt();
            m.mean_area_at(len / (inst.params.size * inst.placement.scale).max(1e-6))
        }
        _ => m.mean_area(),
    };
    // A quad larger than the view covers the view: it cannot draw a pixel twice.
    (area * px_m * px_m).min(screen)
}

/// Distance LOD: 1 up to `start`, falling linearly to `min` at `end`.
pub fn lod_keep(distance: f32, lod: &crate::effect::Lod) -> f32 {
    if distance <= lod.start {
        return 1.0;
    }
    let f = ((distance - lod.start) / (lod.end - lod.start)).clamp(0.0, 1.0);
    1.0 + (lod.min - 1.0) * f
}

/// Shares out `max_particles`, `max_work` (CPU work units) and `fill_cap_px` among `cands` into
/// `out` (one per candidate, in their order), for candidates that stay as they are: each one's
/// [`Candidate::expected`] at every moment ([`allocate_steady`] with nothing changing over time).
/// `order` and `values` are scratch.
#[allow(clippy::too_many_arguments)]
pub fn allocate(cands: &[Candidate], max_particles: f32, max_work: f32, fill_cap_px: f32, order: &mut Vec<u32>, values: &mut Vec<f32>, out: &mut Vec<Share>) -> BudgetStats {
    let mut scratch = Scratch { order: std::mem::take(order), values: std::mem::take(values), ..Scratch::default() };
    let mut still = |_: f64, e: &mut [f32]| e.iter_mut().zip(cands).for_each(|(x, c)| *x = c.expected);
    let stats = allocate_steady(cands, max_particles, max_work, fill_cap_px, 0.0, &mut still, &mut scratch, out);
    (*order, *values) = (scratch.order, scratch.values);
    stats
}

/// The water level `c` with `Σ min(v_i, c) = cap` over `values` (the fill cap's cut: every value
/// above it is cut to it), or infinite when they are within the cap. `order` is scratch.
pub fn fill_level(values: &[f32], cap: f32, order: &mut Vec<u32>) -> f32 {
    let total: f32 = values.iter().sum();
    if total <= cap || cap < 0.0 {
        return f32::INFINITY;
    }
    order.clear();
    order.extend(0..values.len() as u32);
    order.sort_unstable_by(|&a, &b| values[b as usize].total_cmp(&values[a as usize]).then(a.cmp(&b)));
    // The k biggest are capped when c = (cap − Σ the rest) / k lies at or above the next value.
    let n = order.len();
    let mut prefix = 0.0f32;
    for k in 1..=n {
        prefix += values[order[k - 1] as usize];
        let c = (cap - (total - prefix)) / k as f32;
        let next = if k < n { values[order[k] as usize] } else { 0.0 };
        if c >= next {
            return c.max(0.0);
        }
    }
    0.0
}

/// [`allocate`] at `t` seconds (the frame's time, on the clock `expected_at` reads), with the fill
/// cap's share **held steady** ([`crate::rarus`]). Distance LOD, the particle budget and the work
/// budget as `cands` say now; then the fill cap, from what it needs at the moments
/// [`STEP_S`](crate::rarus::STEP_S) apart (multiples of it) about `t`: `expected_at(s, out)`
/// writes each candidate's expected particles at moment `s`, the view as it is now. At each
/// moment the cap (divided by `1 + FADE`: the fade's room) is shared by water-filling, the biggest
/// contributions cut first; an emitter's share at a moment is the least, over the moments near
/// it, of what those need plus [`RATE`](crate::rarus::RATE) a second beyond
/// [`HOLD_S`](crate::rarus::HOLD_S) away; at `t` it is interpolated between the two moments either
/// side. A share `f` below one draws ranks below `(1 + FADE) × f` (times what LOD and the
/// budgets keep), the top `FADE` of them fading.
#[allow(clippy::too_many_arguments)]
pub fn allocate_steady(cands: &[Candidate], max_particles: f32, max_work: f32, fill_cap_px: f32, t: f64, expected_at: &mut dyn FnMut(f64, &mut [f32]), scratch: &mut Scratch, out: &mut Vec<Share>) -> BudgetStats {
    use crate::rarus::{FADE, HOLD_S, RATE, STEP_S};
    out.clear();
    let order = &mut scratch.order;
    order.clear();
    let mut stats = BudgetStats::default();
    for c in cands {
        stats.expected += c.expected;
        out.push(Share::whole(c.lod_keep.clamp(0.0, 1.0)));
    }
    // Most important first: priority, then nearness, then key.
    order.extend(0..cands.len() as u32);
    order.sort_unstable_by(|&a, &b| {
        let (x, y) = (&cands[a as usize], &cands[b as usize]);
        y.priority.total_cmp(&x.priority).then(x.distance.total_cmp(&y.distance)).then(x.key.cmp(&y.key))
    });
    let (mut left, mut work_left) = (max_particles.max(0.0), max_work.max(0.0));
    for &i in order.iter() {
        let (c, s) = (&cands[i as usize], &mut out[i as usize]);
        let want = c.expected * s.keep;
        if want <= left {
            left -= want;
        } else {
            s.keep *= if want > 0.0 { left / want } else { 0.0 };
            left = 0.0;
            stats.over_particles = true;
        }
        // The CPU work budget (noise and `stick` cost more per particle).
        let want = c.expected * s.keep * c.work.max(0.0);
        if want <= work_left {
            work_left -= want;
        } else {
            s.keep *= if want > 0.0 { work_left / want } else { 0.0 };
            work_left = 0.0;
            stats.over_work = true;
        }
    }
    // Survivors of LOD and the particle budget grow a little, so a thinned effect keeps some of
    // its weight (the fill cap below counts their bigger size).
    for s in out.iter_mut() {
        if s.keep > 0.0 && s.keep < 1.0 {
            s.size_boost = dmath::pow(s.keep, -0.25).min(MAX_SIZE_BOOST);
        }
    }
    // The fill one expected particle of each brings, and what all bring now.
    let n = cands.len();
    scratch.unit.clear();
    scratch.unit.extend(out.iter().zip(cands).map(|(s, c)| s.keep * c.px_per_particle.max(0.0) * s.size_boost * s.size_boost));
    stats.fill_px_before_cap = cands.iter().zip(&scratch.unit).map(|(c, u)| c.expected * u).sum();
    // What the cap (less the fade's room) keeps of each at the moments near `t`: past
    // `HOLD_S + 1 / RATE` a moment can no longer lower the share at either moment beside `t`.
    let cap = fill_cap_px / (1.0 + FADE);
    let reach = HOLD_S + f64::from(1.0 / RATE) + STEP_S;
    let j0 = dmath::floor_f64(t / STEP_S) as i64;
    let (lo, hi) = (dmath::floor_f64((t - reach) / STEP_S) as i64, dmath::ceil_f64((t + reach) / STEP_S) as i64);
    scratch.q.clear();
    scratch.at.clear();
    scratch.at.resize(n, 0.0);
    scratch.values.clear();
    scratch.values.resize(n, 0.0);
    let mut over = false;
    if fill_cap_px >= 0.0 && n > 0 {
        for j in lo..=hi {
            expected_at(j as f64 * STEP_S, &mut scratch.at);
            for k in 0..n {
                scratch.values[k] = scratch.at[k].max(0.0) * scratch.unit[k];
            }
            let level = fill_level(&scratch.values, cap, order);
            over |= level.is_finite();
            scratch.q.extend(scratch.values.iter().map(|&v| if v > level { level / v } else { 1.0 }));
        }
    }
    if over {
        let moments = (hi - lo + 1) as usize;
        let q = &scratch.q;
        // The share at moment `g`: the least over the moments s of q(s) + RATE × (|s − g| − HOLD_S)⁺.
        let share_at = |g: i64, k: usize| -> f32 {
            let mut f = 1.0f32;
            for m in 0..moments {
                let gap = ((lo + m as i64 - g).unsigned_abs() as f64 * STEP_S - HOLD_S).max(0.0);
                f = f.min(q[m * n + k] + RATE * gap as f32);
            }
            f
        };
        let x = ((t - j0 as f64 * STEP_S) / STEP_S).clamp(0.0, 1.0) as f32;
        for (k, s) in out.iter_mut().enumerate() {
            let f = share_at(j0, k) * (1.0 - x) + share_at(j0 + 1, k) * x;
            if f < 1.0 {
                stats.over_fill = true;
                let (pre, tau) = (s.keep, (1.0 + FADE) * f);
                *s = Share { keep: pre * tau.min(1.0), size_boost: s.size_boost, fade_top: pre * tau, fade_band: pre * FADE };
            }
        }
    }
    for (c, s) in cands.iter().zip(out.iter()) {
        stats.kept += c.expected * s.keep;
        stats.work += c.expected * s.keep * c.work.max(0.0);
        stats.fill_px += c.expected * s.keep * c.px_per_particle.max(0.0) * s.size_boost * s.size_boost;
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::Lod;

    fn cand(priority: f32, distance: f32, key: u64, expected: f32, px: f32) -> Candidate {
        Candidate { priority, distance, key, expected, px_per_particle: px, work: 1.0, lod_keep: 1.0 }
    }

    fn run(cands: &[Candidate], max: f32, fill: f32) -> (Vec<Share>, BudgetStats) {
        let (mut order, mut values, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let s = allocate(cands, max, f32::MAX, fill, &mut order, &mut values, &mut out);
        (out, s)
    }

    #[test]
    fn expensive_particles_are_thinned_to_the_work_budget() {
        // Two emitters of 100 particles: one plain (11 units each), one with noise and stick
        // (179 each). 15,000 units can't pay for both: the farther, dearer one thins.
        let mut a = cand(1.0, 5.0, 1, 100.0, 1.0);
        a.work = 11.0;
        let mut b = cand(1.0, 6.0, 2, 100.0, 1.0);
        b.work = 179.0;
        let (mut order, mut values, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let s = allocate(&[a, b], 1.0e6, 15_000.0, 1.0e9, &mut order, &mut values, &mut out);
        assert!(s.over_work && !s.over_particles);
        assert_eq!(out[0].keep, 1.0);
        assert!((out[1].keep - (15_000.0 - 1_100.0) / 17_900.0).abs() < 1e-4, "{:?}", out[1]);
        assert!(s.work <= 15_000.0 + 1e-2);
    }

    #[test]
    fn lod_falls_from_start_to_end() {
        let lod = Lod { start: 10.0, end: 30.0, min: 0.2 };
        assert_eq!(lod_keep(5.0, &lod), 1.0);
        assert!((lod_keep(20.0, &lod) - 0.6).abs() < 1e-6);
        assert!((lod_keep(99.0, &lod) - 0.2).abs() < 1e-6);
    }

    #[test]
    fn the_budget_goes_to_the_important_and_near_first() {
        let cands = [cand(1.0, 50.0, 1, 600.0, 1.0), cand(1.0, 5.0, 2, 600.0, 1.0), cand(5.0, 90.0, 3, 300.0, 1.0)];
        let (out, s) = run(&cands, 1000.0, f32::MAX);
        assert!(s.over_particles);
        assert_eq!(out[2].keep, 1.0, "highest priority, however far");
        assert_eq!(out[1].keep, 1.0, "then the nearest");
        assert!((out[0].keep - 100.0 / 600.0).abs() < 1e-5);
        assert!((s.kept - 1000.0).abs() < 1e-2);
        assert!(out[0].size_boost > 1.0 && out[0].size_boost <= 1.5);
        assert_eq!(run(&cands, 1000.0, f32::MAX).0, out, "the same input, the same shares");
    }

    #[test]
    fn the_fill_cap_thins_the_biggest_contributors() {
        // Fill: 100 × 50 = 5000 px and 100 × 1 = 100 px; cap 2100: the big one goes to 2000.
        let cands = [cand(1.0, 1.0, 1, 100.0, 50.0), cand(1.0, 2.0, 2, 100.0, 1.0)];
        // The share is computed against the cap less the fade's room (2100 / 1.25 = 1680): the
        // big one's share is (1680 − 100) / 5000 = 0.316, of which 1.25 times is drawn (0.395),
        // the top quarter of it fading; drawn, 1975 + 100 px, within the cap.
        let (out, s) = run(&cands, 1e9, 2100.0);
        assert!(s.over_fill && !s.over_particles);
        assert_eq!(out[1], Share::whole(1.0), "the small one is untouched");
        assert!((out[0].keep - 0.395).abs() < 1e-4, "{:?}", out[0]);
        assert!((out[0].fade_top - 0.395).abs() < 1e-4 && (out[0].fade_band - 0.25).abs() < 1e-6, "{:?}", out[0]);
        assert!((s.fill_px_before_cap - 5100.0).abs() < 1e-2);
        assert!((s.fill_px - 2075.0).abs() < 0.1 && s.fill_px <= 2100.0, "{}", s.fill_px);
        // Two equal big ones share the cut.
        let cands = [cand(1.0, 1.0, 1, 100.0, 10.0), cand(1.0, 2.0, 2, 100.0, 10.0)];
        let (out, _) = run(&cands, 1e9, 1000.0);
        assert!((out[0].keep - 0.5).abs() < 1e-5 && (out[1].keep - 0.5).abs() < 1e-5);
    }

    #[test]
    fn nothing_over_budget_changes_nothing() {
        let (out, s) = run(&[cand(1.0, 1.0, 1, 10.0, 4.0)], 100.0, 1000.0);
        assert_eq!(out[0], Share::whole(1.0));
        assert!(!s.over_fill && !s.over_particles);
    }
}
