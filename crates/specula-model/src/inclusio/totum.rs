//! **Build item 5: the body's enclosure** (DISTANCE_FIELDS.md 7.15, rows R14 to R19): the
//! parts' enclosures (item 4) joined as caro's field joins them, in reals: the cull at the
//! exact `ε` (R14), each seam's distance and softened width (R15, R16, written once over the
//! number), a group's width over every seam of the group (R17, I4), the joins (R18, I4), and the
//! hold and the divisor (R19, written once over the number).
//!
//! [`Body::value`] (culled) and [`Body::whole`] (every part) are enclosures of the same `E`: the
//! cull drops only parts that cannot change it (7.6 with 7.9's `ε`). An enclosure that is
//! [`Iv::ENTIRE`] or has an infinite end is **"not proved"** at that box ([`proved`]), never a
//! side: an unbounded box, or a part whose enclosure is unbounded, gives one.
//!
//! The joins are I4 on intervals and have no `f64` expression of their own, so the `f64`
//! instance ([`Body::instance`]) is the same expression in `f64` up to the joins (the parts,
//! the seams' widths) and from there I4 on its own points: a narrow interval that holds the
//! exact join of the instance's numbers, which every enclosure over a box holding the point also
//! holds (I4 is monotone in its values and its width). So "holds the `f64` instance" is read as:
//! the two intervals meet.

use super::pars::Num;
use super::{join, Derived, Parts};
use crate::caro::{Flesh, SeamNumbers, MAX_PARTS, WIDTH_SLOPE, WIDTH_SOFT};
use specula_core::intervallum::{Iv, Iv3};

/// The seeded faults of build item 5, which the tests show failing (each `false` here). They
/// act on the `Iv` path only, never on the `f64` instance.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Faults {
    /// The cull at `T` in place of `T + 3K/2` (`T + 7K/2` with seams).
    pub(crate) cull_at_keep: bool,
    /// Seam 0 left out of its group's width (wherever its ball holds the point, too).
    pub(crate) seam_left_out: bool,
    /// The divisor `1 + Λ/2` dropped.
    pub(crate) divisor_dropped: bool,
    /// Seam 0's group's width exchanged with the next group's present at the point.
    pub(crate) widths_exchanged: bool,
    /// R14's cull read at the capsule term's high end: a part dropped where any point of the
    /// box is past `ε` (the kept branch dropped).
    pub(crate) cull_at_high_end: bool,
}

#[cfg(test)]
static FAULTS_ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    pub(crate) static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { cull_at_keep: false, seam_left_out: false, divisor_dropped: false, widths_exchanged: false, cull_at_high_end: false }) };
}

#[cfg(test)]
pub(crate) fn with_faults<R>(f: Faults, run: impl FnOnce() -> R) -> R {
    FAULTS_ACTIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let old = FAULTS.with(|c| c.replace(f));
    struct Restore(Faults);
    impl Drop for Restore {
        fn drop(&mut self) {
            FAULTS.with(|c| c.set(self.0));
            FAULTS_ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _r = Restore(old);
    run()
}

#[inline]
fn faults() -> Faults {
    #[cfg(test)]
    {
        if FAULTS_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return Faults::default();
        }
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// Whether an enclosure proves anything: bounded at both ends (T12). An unbounded one, or
/// [`Iv::ENTIRE`], is "not proved" at that box.
pub fn proved(e: Iv) -> bool {
    e.is_bounded()
}

/// **R15 and R16: a seam's width at `x`**, written once over the number. `z = (x − c)·ν̂`,
/// `ρ = √((|x − c|² − z²) ∨ 0)`, `d = √(((|z| − half)⁺)² + ((ρ − radius)⁺)²)`, and the width
/// `K_j + Λ φ(d)`, `φ(d) = d²/(2 soft)` under `soft` and `d − soft/2` from it: continuous and
/// non-decreasing, so taken at `d`'s two ends (I3). No ball is asked.
pub(crate) fn seam_width<N: Num>(s: &SeamNumbers, normal: [N; 3], x: [N; 3]) -> N {
    let c = s.centre.map(|v| N::of(f64::from(v)));
    let d = [x[0] - c[0], x[1] - c[1], x[2] - c[2]];
    let r2 = d[0].sqr() + d[1].sqr() + d[2].sqr();
    let z = d[0] * normal[0] + d[1] * normal[1] + d[2] * normal[2];
    let zero = N::of(0.0);
    let rho = (r2 - z.sqr()).max(zero).sqrt();
    let dz = (z.abs() - N::of(f64::from(s.half))).max(zero);
    let dr = (rho - N::of(f64::from(s.radius))).max(zero);
    let dist = (dz.sqr() + dr.sqr()).sqrt();
    let soft = f64::from(s.soft);
    // (`2 soft` and `soft/2` are exact: a power of two times a stored number.)
    let phi = dist.rising(move |d: N| if d.ends().0 < soft { d.sqr() / N::of(2.0 * soft) } else { d - N::of(0.5 * soft) });
    N::of(f64::from(s.width)) + N::of(f64::from(WIDTH_SLOPE)) * phi
}

/// **R19: the hold and the divisor**, written once over the number: `(G ∧ T)/(1 + Λ/2)`, by 1
/// with no seam (the stored divisor: exactly 1.25 or 1).
pub(crate) fn hold<N: Num>(g: N, keep: f64, divisor: f64) -> N {
    let h = g.min(N::of(keep));
    if divisor == 1.0 {
        h
    } else {
        h / N::of(divisor)
    }
}

/// **A body ready to be enclosed at any box** (build item 5): its parts (item 4), its seams'
/// stored numbers and enclosed normals, its groups, `T`, `K` and the divisor, once a body.
#[derive(Clone, Debug)]
pub struct Body {
    parts: Parts,
    seams: Vec<SeamNumbers>,
    normals: Vec<[Iv; 3]>,
    /// The normals' middles: the `f64` instance's.
    normals_mid: Vec<[f64; 3]>,
    group: Vec<u8>,
    keep: f64,
    smooth: f64,
    divisor: f64,
}

/// Why [`Body::of`] refused a body: a code and the number that decides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    /// `named_group`: the body names a group of its own width (DISTANCE_FIELDS.md 7.16),
    /// which R17 and R18 do not take yet, so `E` would not be the body's field.
    pub code: &'static str,
    /// How many groups the body names.
    pub groups: usize,
}

impl Body {
    /// `flesh`'s body, its derived numbers enclosed by [`Derived::of`]; refused (`named_group`)
    /// where the body names a group that acts (7.16 P6: until R17 and R18 take a named group's
    /// width; an inert group of one part leaves the plain body's field, 7.16 (c)).
    pub fn of(flesh: &Flesh) -> Result<Body, Refused> {
        let acting = flesh.named().iter().filter(|n| n.value_width.is_some()).count();
        if acting > 0 {
            return Err(Refused { code: "named_group", groups: acting });
        }
        let derived = Derived::of(flesh);
        let parts = Parts::of(flesh, &derived);
        let seams: Vec<SeamNumbers> = (0..flesh.seams()).map(|j| flesh.seam_numbers(j)).collect();
        let normals: Vec<[Iv; 3]> = derived.seam_normals.iter().map(|n| n.0).collect();
        let normals_mid = normals.iter().map(|n| n.map(Iv::mid)).collect();
        let group = (0..parts.len()).map(|i| flesh.part_group(i)).collect();
        Ok(Body { parts, seams, normals, normals_mid, group, keep: f64::from(flesh.keep()), smooth: f64::from(flesh.smooth()), divisor: f64::from(flesh.divisor()) })
    }

    /// The parts (item 4).
    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    /// **`[E]` over the box `x`, culled as [`Flesh::value`] culls** (R14 to R19): part `i` is
    /// dropped where `↓c_i > ↑ε`, `ε = T + 3K/2` (`T + 7K/2` with seams). "Not proved" where
    /// not [`proved`].
    pub fn value(&self, x: Iv3) -> Iv {
        self.enclose(x, true)
    }

    /// **`[E]` over the box `x`, every part joined** (as [`Flesh::whole`]): the same `E` as
    /// [`Body::value`].
    pub fn whole(&self, x: Iv3) -> Iv {
        self.enclose(x, false)
    }

    /// [`Body::value`] at a point.
    pub fn value_at(&self, x: [f64; 3]) -> Iv {
        self.value(Iv3::point(x))
    }

    /// [`Body::whole`] at a point.
    pub fn whole_at(&self, x: [f64; 3]) -> Iv {
        self.whole(Iv3::point(x))
    }

    /// R14's `↑ε`.
    fn epsilon(&self, f: Faults) -> f64 {
        if f.cull_at_keep {
            return self.keep;
        }
        let share = if self.seams.is_empty() { 1.5 } else { 3.5 };
        (Iv::point(self.keep) + Iv::point(self.smooth) * Iv::point(share)).hi()
    }

    fn enclose(&self, x: Iv3, cull: bool) -> Iv {
        let f = faults();
        let eps = self.epsilon(f);
        let mut values = Vec::with_capacity(self.parts.len());
        for i in 0..self.parts.len() {
            // R14: dropped only where every point of the box is past `ε` (an unbounded `c`
            // keeps its part), before its value is asked.
            if cull && {
                let c = self.parts.capsule(i, x);
                if f.cull_at_high_end { c.hi() } else { c.lo() }
            } > eps
            {
                continue;
            }
            values.push((self.parts.part(i, x), self.group[i]));
        }
        let widths: Vec<Iv> = self.seams.iter().zip(&self.normals).map(|(s, n)| seam_width::<Iv>(s, *n, x.0)).collect();
        self.combine(&values, &widths, f)
    }

    /// **The `f64` instance** at the point `x` (every part, as `E` joins all): the parts'
    /// values ([`Parts::part_f64`]) and the seams' widths ([`seam_width`] in `f64`) in `f64`,
    /// then I4 and R19 on those points, with no fault. Its interval holds the exact join of
    /// those numbers, which any enclosure over a box holding `x` holds too: the two meet.
    pub fn instance(&self, x: [f64; 3]) -> Iv {
        let values: Vec<(Iv, u8)> = (0..self.parts.len()).map(|i| (Iv::point(self.parts.part_f64(i, x)), self.group[i])).collect();
        let widths: Vec<Iv> = self.seams.iter().zip(&self.normals_mid).map(|(s, n)| Iv::point(seam_width::<f64>(s, *n, x))).collect();
        self.combine(&values, &widths, Faults::default())
    }

    /// R17 to R19 from the parts' values (with their groups) and every seam's width.
    pub(crate) fn combine(&self, values: &[(Iv, u8)], seam_widths: &[Iv], f: Faults) -> Iv {
        let k = Iv::point(self.smooth);
        // No part asked: the join of none is `+∞`, so the hold is `T` (as caro's).
        if values.is_empty() {
            return hold(Iv::point(self.keep), self.keep, self.divisor);
        }
        let g = if self.seams.is_empty() {
            // One level: every group is one part (R18 with each group's join its value).
            let all: Vec<Iv> = values.iter().map(|v| v.0).collect();
            join(&all, k)
        } else {
            let widths = self.widths(seam_widths, values, f);
            // R18: `J_{W_g}` in each group (rising group order), `J_K` across.
            let mut present = [false; MAX_PARTS];
            values.iter().for_each(|&(_, g)| present[usize::from(g)] = true);
            let mut outer = Vec::new();
            let mut inner = Vec::new();
            for g in (0..MAX_PARTS).filter(|&g| present[g]) {
                inner.clear();
                inner.extend(values.iter().filter(|v| usize::from(v.1) == g).map(|v| v.0));
                outer.push(join(&inner, widths[g]));
            }
            join(&outer, k)
        };
        let divisor = if f.divisor_dropped { 1.0 } else { self.divisor };
        hold(g, self.keep, divisor)
    }

    /// **R17: each group's width**, `J_{K/8}(K, w_j …) ∨ 0` over every seam `j` of the group
    /// (`K` where the group has none). At most [`crate::caro::MAX_GROUP_SEAMS`] seams a group,
    /// so at most [`MAX_PARTS`] values a join.
    fn widths(&self, seam_widths: &[Iv], values: &[(Iv, u8)], f: Faults) -> [Iv; MAX_PARTS] {
        let k = Iv::point(self.smooth);
        let soft = k * Iv::point(f64::from(WIDTH_SOFT));
        let mut out = [k; MAX_PARTS];
        let mut has = [false; MAX_PARTS];
        self.seams.iter().for_each(|s| has[usize::from(s.group)] = true);
        let mut each = Vec::new();
        for g in (0..MAX_PARTS).filter(|&g| has[g]) {
            each.clear();
            each.push(k);
            for (j, (s, &w)) in self.seams.iter().zip(seam_widths).enumerate() {
                if usize::from(s.group) == g && !(f.seam_left_out && j == 0) {
                    each.push(w);
                }
            }
            out[g] = join(&each, soft).max(Iv::ZERO);
        }
        if f.widths_exchanged {
            let first = usize::from(self.seams[0].group);
            if let Some(other) = values.iter().map(|v| usize::from(v.1)).filter(|&g| g != first).min() {
                out.swap(first, other);
            }
        }
        out
    }
}
