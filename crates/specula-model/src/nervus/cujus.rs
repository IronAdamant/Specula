//! Whose surface a point near a built body is: the bone's own, joined, or another part's
//! (docs/design/NERVUS.md, "Whose surface: own, joined, another's"). One rule for both outline
//! instruments: the field outline labels its rays' crossings by it, the mesh instrument its loop's
//! points. Derived from DISTANCE_FIELDS.md 7.8 and 7.9: a part has no share in the join where
//! another reads the pair's width below it (`K` within a group, or beside a part alone in its
//! group, or in a body with no seam; `2K` across groups), and no part outside the bone's own has a
//! share where each reads at least its width above. A label is certain only with `2(δ + σ)` to
//! spare (each part's field is 1-Lipschitz, read within caro's slack `σ`); else the point is
//! uncertain and counted with joined.

use crate::caro::{Flesh, MAX_PARTS};

/// What a point's surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Certainly the bone's own parts' alone (its bone and the swells on it).
    Own,
    /// Joined with another part, or not certainly own nor another's.
    Joined,
    /// Certainly another's: none of the bone's own parts takes part in the join there.
    Another,
}

/// One point's label: what it is, and the part read least outside the bone's own (the bone's
/// own part where no other part was read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label {
    pub whose: Whose,
    pub part: usize,
}

/// Seeded faults of the rule, for the calibration's seeds only.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Faults {
    /// The width taken as half the body's.
    pub half_width: bool,
    /// The `2(δ + σ)` margin dropped.
    pub no_margin: bool,
    /// (A3)'s width across groups taken as `K`, not `2K`.
    pub a3_one_width: bool,
    /// The own bound for a part in a group of `n ≥ 2` taken as `o + K`, not `o + K(1 + (1 − 1/n)/2)`.
    pub group_bound_k: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { half_width: false, no_margin: false, a3_one_width: false, group_bound_k: false }) };
}

/// The rule's seeded faults: each `false` outside the seeds' tests.
fn faults() -> Faults {
    #[cfg(test)]
    {
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// Runs `f` with the rule's faults set to `faults` (the seeds' tests).
#[cfg(test)]
pub(crate) fn with_faults<R>(faults: Faults, f: impl FnOnce() -> R) -> R {
    let old = FAULTS.with(|c| c.replace(faults));
    let r = f();
    FAULTS.with(|c| c.set(old));
    r
}

/// The rule for one bone of one body, counting the parts' readings it takes.
pub struct Rule<'a> {
    flesh: &'a Flesh,
    /// The bone's own part.
    bone: usize,
    /// Each part: whether it is the bone's own (its bone part or a swell on it).
    own: [bool; MAX_PARTS],
    /// Each group's count of parts.
    size: [u8; MAX_PARTS],
    grouped: bool,
    near: Vec<u16>,
    /// Readings of single parts' fields taken.
    pub evals: usize,
}

impl<'a> Rule<'a> {
    /// The rule for skeleton bone `bone`'s parts in `flesh`, or `None` where that bone has no
    /// flesh of its own.
    pub fn of(flesh: &'a Flesh, bone: usize) -> Option<Rule<'a>> {
        let n = flesh.parts().min(MAX_PARTS);
        let part = (0..n).find(|&i| flesh.part_of(i) == crate::caro::PartOf::Bone(bone))?;
        let mut own = [false; MAX_PARTS];
        let mut size = [0u8; MAX_PARTS];
        for (i, o) in own.iter_mut().enumerate().take(n) {
            *o = flesh.part_bone(i) == bone;
            let g = usize::from(flesh.part_group(i));
            size[g] = size[g].saturating_add(1);
        }
        Some(Rule { flesh, bone: part, own, size, grouped: flesh.two_levels(), near: Vec::new(), evals: 0 })
    }

    /// The bone's own part.
    pub fn bone_part(&self) -> usize {
        self.bone
    }

    /// The label at `x`, a point within `delta` metres of the body's surface. A `delta` that is
    /// not a distance (not finite, or negative) bounds nothing: the point is uncertain
    /// ([`Whose::Joined`], naming the bone's own part), and no part is read.
    pub fn label(&mut self, x: [f32; 3], delta: f64) -> Label {
        if !(delta.is_finite() && delta >= 0.0) {
            return Label { whose: Whose::Joined, part: self.bone };
        }
        let faults = faults();
        let f = self.flesh;
        let k = f64::from(f.smooth()) * if faults.half_width { 0.5 } else { 1.0 };
        let sigma = f64::from(f.slack(x));
        let margin = if faults.no_margin { 0.0 } else { 2.0 * (delta + sigma) };
        let n = f.parts().min(MAX_PARTS);
        f.meets(x, 0.0, &mut self.near);
        // The values read: every part `meets` names, and every part of the bone's own.
        let mut value = [f64::INFINITY; MAX_PARTS];
        let mut read = [false; MAX_PARTS];
        for &j in &self.near {
            let j = usize::from(j);
            if j < n {
                read[j] = true;
            }
        }
        for (j, r) in read.iter_mut().enumerate().take(n) {
            if self.own[j] {
                *r = true;
            }
        }
        for j in 0..n {
            if read[j] {
                value[j] = f64::from(f.part_field(j, x));
                self.evals += 1;
            }
        }
        let group = |j: usize| usize::from(f.part_group(j));
        let alone = |j: usize| !self.grouped || self.size[group(j)] <= 1;
        let o = (0..n).filter(|&j| self.own[j]).map(|j| value[j]).fold(f64::INFINITY, f64::min);
        let ab = value[self.bone];
        let least_other = (0..n).filter(|&j| read[j] && !self.own[j]).min_by(|&a, &b| value[a].total_cmp(&value[b]).then(a.cmp(&b)));
        let part = least_other.unwrap_or(self.bone);

        // (ii) Another's: every part of the bone's own is left out of the join.
        let left_out = |i: usize| {
            (0..n).filter(|&j| read[j] && j != i).any(|j| {
                let width = if (self.grouped && group(j) == group(i)) || alone(i) || faults.a3_one_width { k } else { 2.0 * k };
                value[j] <= value[i] - width - margin
            })
        };
        if least_other.is_some() && (0..n).filter(|&i| self.own[i]).all(left_out) {
            return Label { whose: Whose::Another, part };
        }

        // (i) The bone's own: no part outside it takes part. A part not read reads at least
        // caro's reach there (its capsule term is past it, and the field is at least that term).
        let reach = f64::from(f.reach());
        let own = (0..n).filter(|&j| !self.own[j]).all(|j| {
            let (v, need) = if !read[j] {
                let worst = if self.grouped { (o + 1.5 * k).max(ab + k) } else { o + k };
                (reach, worst)
            } else if self.grouped && group(j) == group(self.bone) {
                (value[j], ab + k)
            } else if alone(j) || faults.group_bound_k {
                (value[j], o + k)
            } else {
                let size = f64::from(self.size[group(j)]);
                (value[j], o + k * (1.0 + (1.0 - 1.0 / size) / 2.0))
            };
            v >= need + margin
        });
        Label { whose: if own { Whose::Own } else { Whose::Joined }, part }
    }
}

/// The half-lengths [`within`] tries, metres: from a quarter of a millimetre, doubling to 1.6 cm.
/// The tie's bracket (`vinculum`, D2) doubles through the same steps.
pub(crate) const STEPS: [f64; 7] = [2.5e-4, 5.0e-4, 1.0e-3, 2.0e-3, 4.0e-3, 8.0e-3, 1.6e-2];

/// How near the surface a point is, as [`within`] found it: certified from the field, or the
/// caller's cap where nothing under it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Near {
    /// Certified from the body's field: a surface point lies within this many metres (resting on
    /// caro's slack, as every reading of the field does). It may exceed the cap by the points'
    /// rounding, and is never cut to it.
    Certified(f64),
    /// No distance under the cap was certified: the cap as the caller gave it, which is the
    /// caller's own (a mesh's `δ_P` is an estimate), not this function's.
    Cap(f64),
}

impl Near {
    /// The distance either way, metres.
    pub fn metres(self) -> f64 {
        match self {
            Near::Certified(m) | Near::Cap(m) => m,
        }
    }
}

/// How near the body's surface `x` is: [`Near::Certified`] at the least of [`STEPS`] under `cap`
/// for which the body's field reads with opposite certified signs (each beyond caro's slack
/// there) at `x ∓ e·dir`, so that the surface crosses that segment within `e` of `x` (the field
/// is continuous), plus the rounding of those points and of `x`; else [`Near::Cap`]. `dir` a
/// unit direction. Refused for a `cap` that is not a distance (NaN or negative). At most 14
/// readings of the body's field, counted into `evals`.
pub fn within(flesh: &Flesh, x: [f64; 3], dir: [f64; 3], cap: f64, evals: &mut usize) -> Result<Near, String> {
    if cap.is_nan() || cap < 0.0 {
        return Err(format!("a cap of {cap} m is not a distance"));
    }
    for e in STEPS {
        if e >= cap {
            break;
        }
        let ends = [-e, e].map(|s| [0, 1, 2].map(|k| (x[k] + s * dir[k]) as f32));
        let read = ends.map(|q| (f64::from(flesh.value(q)), f64::from(flesh.slack(q))));
        *evals += 2;
        let certain = read.iter().all(|&(v, sg)| v.abs() > sg);
        if certain && (read[0].0 < 0.0) != (read[1].0 < 0.0) {
            let off = ends.iter().map(|q| rounding(q.map(f64::from))).fold(0.0, f64::max);
            return Ok(Near::Certified(e + off + rounding(x)));
        }
    }
    Ok(Near::Cap(cap))
}

/// The rounding of a point read in `f32` from one worked in `f64`, as a distance: at most half a
/// unit in the last place of each coordinate, counted generously as `2⁻²² |x|₁`.
pub fn rounding(x: [f64; 3]) -> f64 {
    (x[0].abs() + x[1].abs() + x[2].abs()) * (1.0 / 4_194_304.0)
}

#[cfg(test)]
mod tests;
