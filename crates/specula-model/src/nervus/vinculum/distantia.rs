//! How far a mesh's point is from the surface its body's field gives (*distantia*: NERVUS.md, "The
//! mesh tied to the field", section 1, V1 to V3, D1 and D2; build-list item 6).
//!
//! **The surface (T3).** `Z` is the zero set of `H`, the exact field of this flesh's stored numbers,
//! in the field's frame, mapped into the model by the part's transform `A` ([`ToModel`]); given B
//! (DISTANCE_FIELDS 7.15 E0: `|H| ≤ dist(·, Z)` and `H` 1-Lipschitz) and given the reading. A mesh
//! point `y` (model frame) is read at `q = fl₃₂(A⁻¹ y)`.
//!
//! **One reading function.** Every place here reads the field through one function, `side(q) ->
//! [lo, hi]` ([`Value`]): today `[F̃(q) − σ(q), F̃(q) + σ(q)]`, `F̃` caro's `f32` value and `σ` its
//! counted slack ([`side`]); after DISTANCE_FIELDS 7.15's item 9, the enclosure. A point is certified
//! inside where `hi < 0`, outside where `lo > 0`, else unknown ([`Sided`]); an unbounded enclosure is
//! unknown, never a side. The functions that take the reading as an argument ([`off_by`],
//! [`bracket_by`]) are the crate's own, so that a test can give a field in closed form or a reading
//! pushed by `σ` (T14), and so that the cover (8a.3) shares the bracket; outside the crate the
//! reading is always the flesh's.
//!
//! **D1 (how far at least).** Where `side(q)` is certified, `dist(q, Z) ≥ |H(q)| ≥ min(|lo|, |hi|)`
//! (the free ball), so `d_lo = s_min · max(0, min(|lo|, |hi|) − ρ)`; 0 where the side is unknown.
//!
//! **D2 (how far at most, by a bracket).** On the line `q + t u`, certified opposite signs at `t_a`
//! and `t_b` (both on one side of 0, or either side) put a zero of the continuous `H` between, so
//! `dist(q, Z) ≤ max(|t_a|, |t_b|)` plus the ends' rounding (`ρ_ends`: the segment between the two
//! points as read, in `f32`, lies within the larger of their distances from `q`), and `d_hi = s_max ·
//! (max(|t_a|, |t_b|) + ρ + ρ_ends)`. The search is `cujus::within`'s steps (doubling from 0.25 mm to
//! 1.6 cm, under the caller's cap), then **bisection** between the last certified point of the
//! vertex's own side and the first of the other, until a midpoint is unknown (or [`MAX_BISECTIONS`],
//! or the midpoint rounds to an end in `f32`). Where `side(q)` is unknown (T4 (a)) the bracket is
//! two-sided: certified points of opposite sides at `−e` and `e`, no bisection. No bracket under the
//! cap: `d_hi` is **not measured** (far), never the cap. `d_hi` bounds the distance to *any* sheet
//! of `Z` (T4 (c)).
//!
//! **`A`'s singular values (T2).** No similarity is asked for: a distance `δ` in the field's frame
//! is at least `s_min δ` and at most `s_max δ` in the model. `s_min² ` and `s_max²` are the least
//! and greatest eigenvalues of `AᵀA`, found by bisection on a certificate, a fixed 64 steps each:
//! `λ I − AᵀA` (or `AᵀA − λ I`) is proved positive definite by Sylvester's criterion on the matrix
//! computed in `f64`, each leading minor beyond its own rounding bound (3 u and 8 u of the sum of
//! its products' sizes), with `λ` moved by `η` first, `η` twice the most row sum of the Gram
//! matrix's rounding bounds (3 u of each entry's products, which are exact) and of `2 u (|λ| +
//! max |G_ii|)`: then the difference between the exact matrix and the one tested is diagonally
//! dominant with a non-negative diagonal, so positive semidefinite (Gershgorin). The bisection
//! keeps only certified ends: `s_max = √λ_hi` rounded up, `s_min = √λ_lo` rounded down. A transform
//! that is not finite, or whose `AᵀA` is not certified positive definite at `λ = 0` (singular, or
//! too near it for `f64`), is refused: not measured, the part's transform cannot be inverted.
//!
//! **`ρ(y)`**, the rounding of `q` from the exact preimage: `2⁻²² |q|₁` (cujus's `rounding`) plus
//! `8 u |A⁻¹| |y|` for the `f64` inverse, the text's term, with `|A⁻¹| = 1/s_min` and `|y|` read as
//! `|y| + |t|` (`A y = M y + t`: the text writes `|y|` for a linear `A`), rounded up.
//!
//! Bounded: at most [`MAX_VERTEX_READINGS`] readings a vertex (the field's slope, the point, the
//! doubling and [`MAX_BISECTIONS`]), and [`MAX_TIE_READINGS`] a call over a mesh, refused before it
//! would pass with the share done ([`NotTied::Ceiling`]); a mesh of more than
//! [`crate::nervus::MAX_TRIANGLES`] triangles is refused. Deterministic (F2): vertices in index
//! order, basic operations and square roots in `f64`, no hashed containers.

use super::super::cujus::{rounding, STEPS};
use super::{FAR, NEAR};
use crate::caro::{Flesh, SLACK};
use crate::math3::Affine;
use crate::mesh::MeshData;
use specula_core::numerus::{not_measured, up, Case, Measured, U};
use std::collections::BTreeMap;
use std::fmt;

/// Most bisection steps one bracket takes after its doubling (each one reading).
pub const MAX_BISECTIONS: usize = 40;
/// Most readings of the field one vertex takes: the point, the slope (six), the doubling (two a
/// step) and the bisection.
pub const MAX_VERTEX_READINGS: usize = 1 + 6 + 2 * STEPS.len() + MAX_BISECTIONS;
/// Most readings of the field one call over a mesh takes (NERVUS.md section 5's ceiling).
pub const MAX_TIE_READINGS: usize = 50_000_000;
/// The cap a mesh's vertices are bracketed under, metres: twice the last of `within`'s steps, so
/// every step is tried (a step is tried while it is under the cap).
pub const FAR_CAP: f64 = 3.2e-2;
/// Bisection steps for each of `AᵀA`'s two extreme eigenvalues.
const EIGEN_STEPS: usize = 64;

/// What every reading here rests on.
const RESTS_ON: &str = "rests on caro's slack (counted and tested, not proved) and on the field's bound B (7.15 E0)";

/// The seeded faults the tests are shown to fail on: each `false` here.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Faults {
    /// D1 without the slack: `|F̃| − ρ` for `min(|lo|, |hi|) − ρ` (T14's seed).
    pub(super) sigma_dropped: bool,
    /// `d_hi` from the bracket's near end (the last certified step of the vertex's own side), not
    /// its far end.
    pub(super) far_near_end: bool,
    /// `d_hi` from the last point the search read (the unknown midpoint where bisection stopped,
    /// or the far end), not the bracket's far end.
    pub(super) far_last_read: bool,
    /// `s_max` taken as `s_min`.
    pub(super) no_s_max: bool,
}

#[cfg(test)]
thread_local! {
    pub(super) static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { sigma_dropped: false, far_near_end: false, far_last_read: false, no_s_max: false }) };
}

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

fn down(x: f64, n: u32) -> f64 {
    (0..n).fold(x, |x, _| x.next_down())
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn f32s(p: [f64; 3]) -> [f32; 3] {
    p.map(|x| x as f32)
}
fn f64s(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

/// Why a distance was not read.
#[derive(Clone, Debug, PartialEq)]
pub enum NotTied {
    /// The part's transform has an entry that is not a finite number.
    NotFinite,
    /// The part's transform cannot be inverted: `AᵀA` is not certified positive definite (its
    /// least eigenvalue is not shown above its rounding).
    Singular,
    /// The direction of the bracket is not a direction (zero or not finite).
    NoDirection,
    /// The cap is not a distance (NaN or negative).
    Cap { cap: f64 },
    /// The mesh has more triangles than [`crate::nervus::MAX_TRIANGLES`].
    Mesh { triangles: usize },
    /// The next vertex could pass [`MAX_TIE_READINGS`]: refused with the share done.
    Ceiling { done: usize, of: usize, readings: usize },
}

impl NotTied {
    /// A short machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            NotTied::NotFinite => "transform_not_finite",
            NotTied::Singular => "transform_singular",
            NotTied::NoDirection => "no_direction",
            NotTied::Cap { .. } => "cap",
            NotTied::Mesh { .. } => "mesh_too_large",
            NotTied::Ceiling { .. } => "ceiling",
        }
    }
}

impl fmt::Display for NotTied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotTied::NotFinite => write!(f, "not measured: the part's transform is not finite"),
            NotTied::Singular => write!(f, "not measured: the part's transform cannot be inverted"),
            NotTied::NoDirection => write!(f, "the bracket's direction is not a direction"),
            NotTied::Cap { cap } => write!(f, "a cap of {cap} m is not a distance"),
            NotTied::Mesh { triangles } => write!(f, "a mesh of {triangles} triangles: at most {}", crate::nervus::MAX_TRIANGLES),
            NotTied::Ceiling { done, of, readings } => write!(f, "{done} of {of} vertices read in {readings} readings: the next could pass the ceiling of {MAX_TIE_READINGS}"),
        }
    }
}

impl std::error::Error for NotTied {}

/// The part's transform `A` from the field's frame to the model's (`y = M x + t`), its inverse's
/// cofactors and its least and greatest singular values, certified (T2; the module's text).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToModel {
    cols: [[f64; 3]; 3],
    t: [f64; 3],
    cof: [[f64; 3]; 3],
    det: f64,
    s_min: f64,
    s_max: f64,
}

impl ToModel {
    /// `a`'s singular values certified, or why not: not finite, or not invertible.
    pub fn of(a: &Affine) -> Result<ToModel, NotTied> {
        if !(a.cols.iter().flatten().chain(a.t.iter()).all(|x| x.is_finite())) {
            return Err(NotTied::NotFinite);
        }
        let cols = a.cols.map(f64s);
        let (s_min, s_max) = singular(&cols).ok_or(NotTied::Singular)?;
        let cof = [cross(cols[1], cols[2]), cross(cols[2], cols[0]), cross(cols[0], cols[1])];
        let det = dot(cols[0], cof[0]);
        if !(det.is_finite() && det != 0.0) {
            return Err(NotTied::Singular);
        }
        Ok(ToModel { cols, t: f64s(a.t), cof, det, s_min, s_max })
    }
    /// The identity (a part not moved).
    pub fn identity() -> ToModel {
        ToModel::of(&Affine::IDENTITY).unwrap_or_else(|_| unreachable!("the identity is invertible"))
    }
    /// `A`'s least singular value, rounded down: a field-frame distance `δ` is at least `s_min δ`
    /// in the model.
    pub fn s_min(&self) -> f64 {
        self.s_min
    }
    /// `A`'s greatest singular value, rounded up: a field-frame distance `δ` is at most `s_max δ`
    /// in the model.
    pub fn s_max(&self) -> f64 {
        if faults().no_s_max {
            self.s_min
        } else {
            self.s_max
        }
    }
    /// `A x` in `f64` (a field-frame point mapped to the model; no bound claimed).
    pub fn apply(&self, x: [f64; 3]) -> [f64; 3] {
        let c = &self.cols;
        [0, 1, 2].map(|k| c[0][k] * x[0] + c[1][k] * x[1] + c[2][k] * x[2] + self.t[k])
    }
    /// `A`'s linear part applied to a direction `d` in `f64` (no bound claimed): the model line
    /// `A c + t A d` of a field-frame ray `c + t d`.
    pub fn linear(&self, d: [f64; 3]) -> [f64; 3] {
        let c = &self.cols;
        [0, 1, 2].map(|k| c[0][k] * d[0] + c[1][k] * d[1] + c[2][k] * d[2])
    }
    /// `ρ_A(o)`: how far [`ToModel::apply`]'s `A o` may be from the exact one (NERVUS 8a, part 1
    /// (c)): `2⁻⁵⁰ √3 (a |o|₁ + |t|_∞)`, `a` the largest `|A_ij|` and `t` `A`'s translation (a
    /// coordinate is a sum of four terms in that order, so within `γ₄ < 2⁻⁵⁰` of their sizes), rounded
    /// up.
    pub fn apply_rounding(&self, o: [f64; 3]) -> f64 {
        let a = self.cols.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
        let t = self.t.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let o1 = up(o[0].abs() + o[1].abs() + o[2].abs(), 2);
        // 2⁻⁵⁰ exactly; √3 correctly rounded, so within a step (the last `up` covers it).
        up(3.0f64.sqrt() * up(up(a * o1, 1) + t, 1) / 1_125_899_906_842_624.0, 3)
    }
    /// The model point `y` in the field's frame: `q = fl₃₂(A⁻¹ y)` and `ρ(y)`, how far `q` may be
    /// from the exact preimage (the module's text).
    pub fn to_field(&self, y: [f32; 3]) -> ([f32; 3], f64) {
        let yd = f64s(y);
        let d = [0, 1, 2].map(|k| yd[k] - self.t[k]);
        let x = [0, 1, 2].map(|k| dot(self.cof[k], d) / self.det);
        let q = f32s(x);
        let inverse = up(8.0 * U * (norm(yd) + norm(self.t)), 2) / self.s_min;
        (q, up(rounding(f64s(q)) + inverse, 3))
    }
}

/// `MᵀM`'s entries (columns `c`) and a bound of each one's rounding: the products of `f32`s are
/// exact in `f64`, and two additions round by at most `2 u (1 + u)` of the products' sizes.
fn gram(c: &[[f64; 3]; 3]) -> ([[f64; 3]; 3], [[f64; 3]; 3]) {
    let mut g = [[0.0; 3]; 3];
    let mut e = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            g[i][j] = c[i][0] * c[j][0] + c[i][1] * c[j][1] + c[i][2] * c[j][2];
            e[i][j] = up(3.0 * U * ((c[i][0] * c[j][0]).abs() + (c[i][1] * c[j][1]).abs() + (c[i][2] * c[j][2]).abs()), 1);
        }
    }
    (g, e)
}

/// Whether the symmetric `s` (exact `f64` entries) is positive definite, by Sylvester's criterion
/// with each leading minor beyond its rounding bound.
fn sylvester(s: &[[f64; 3]; 3]) -> bool {
    // Each test refuses a NaN as well as a value not over its bound.
    if s[0][0].is_nan() || s[0][0] <= 0.0 {
        return false;
    }
    let (a, b) = (s[0][0] * s[1][1], s[0][1] * s[0][1]);
    let (m2, bound) = (a - b, up(3.0 * U * (a.abs() + b), 1));
    if m2.is_nan() || bound.is_nan() || m2 <= bound {
        return false;
    }
    let c0 = s[1][1] * s[2][2] - s[1][2] * s[1][2];
    let c1 = s[0][1] * s[2][2] - s[1][2] * s[0][2];
    let c2 = s[0][1] * s[1][2] - s[1][1] * s[0][2];
    let m3 = s[0][0] * c0 - s[0][1] * c1 + s[0][2] * c2;
    let size = s[0][0].abs() * ((s[1][1] * s[2][2]).abs() + s[1][2] * s[1][2])
        + s[0][1].abs() * ((s[0][1] * s[2][2]).abs() + (s[1][2] * s[0][2]).abs())
        + s[0][2].abs() * ((s[0][1] * s[1][2]).abs() + (s[1][1] * s[0][2]).abs());
    m3 > up(8.0 * U * size, 2)
}

/// Whether `λ I − MᵀM` (`above`) or `MᵀM − λ I` is certified positive definite, from the computed
/// Gram matrix `g` and its rounding bounds `e` (the module's text: `λ` moved by `η` first).
fn certified(g: &[[f64; 3]; 3], e: &[[f64; 3]; 3], lambda: f64, above: bool) -> bool {
    let row = (0..3).map(|i| e[i][0] + e[i][1] + e[i][2]).fold(0.0, f64::max);
    let diag = (0..3).map(|i| g[i][i].abs()).fold(0.0, f64::max);
    let eta = up(2.0 * (row + 2.0 * U * (lambda.abs() + diag)), 2);
    let mut s = [[0.0; 3]; 3];
    let l = if above { lambda - eta } else { lambda + eta };
    for i in 0..3 {
        for j in 0..3 {
            s[i][j] = match (i == j, above) {
                (true, true) => l - g[i][i],
                (true, false) => g[i][i] - l,
                (false, true) => -g[i][j],
                (false, false) => g[i][j],
            };
        }
    }
    s.iter().flatten().all(|x| x.is_finite()) && sylvester(&s)
}

/// `M`'s least and greatest singular values (columns `c`), the least rounded down and the greatest
/// up; `None` where `MᵀM` is not certified positive definite.
fn singular(c: &[[f64; 3]; 3]) -> Option<(f64, f64)> {
    let (g, e) = gram(c);
    let trace = g[0][0] + g[1][1] + g[2][2];
    let spread: f64 = e.iter().flatten().sum();
    let mut hi = up(2.0 * (trace + spread) + f64::MIN_POSITIVE, 2);
    if !(hi.is_finite() && certified(&g, &e, hi, true) && certified(&g, &e, 0.0, false)) {
        return None;
    }
    let mut lo = 0.0;
    for _ in 0..EIGEN_STEPS {
        let mid = lo + (hi - lo) / 2.0;
        if certified(&g, &e, mid, true) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let s_max = up(hi.sqrt(), 1);
    let (mut lo, mut top) = (0.0, hi);
    for _ in 0..EIGEN_STEPS {
        let mid = lo + (top - lo) / 2.0;
        if certified(&g, &e, mid, false) {
            lo = mid;
        } else {
            top = mid;
        }
    }
    let s_min = down(lo.sqrt(), 1);
    (s_min > 0.0).then_some((s_min, s_max))
}

/// Which side of the surface a reading certifies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sided {
    /// `hi < 0`.
    Inside,
    /// `lo > 0`.
    Outside,
    /// Neither, or the reading is unbounded.
    Unknown,
}

impl Sided {
    fn other(self) -> Sided {
        match self {
            Sided::Inside => Sided::Outside,
            Sided::Outside => Sided::Inside,
            Sided::Unknown => Sided::Unknown,
        }
    }
}

/// What the reading function says of `H(q)`: an interval `[lo, hi]` holding it (V2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    /// The least `H(q)` may be.
    pub lo: f64,
    /// The most `H(q)` may be.
    pub hi: f64,
}

impl Value {
    /// `[v − σ, v + σ]`, each end rounded outward by a step.
    pub fn about(v: f64, sigma: f64) -> Value {
        Value { lo: down(v - sigma, 1), hi: up(v + sigma, 1) }
    }
    /// The side it certifies: unknown where it is not finite at both ends.
    pub fn side(&self) -> Sided {
        if !(self.lo.is_finite() && self.hi.is_finite()) {
            Sided::Unknown
        } else if self.lo > 0.0 {
            Sided::Outside
        } else if self.hi < 0.0 {
            Sided::Inside
        } else {
            Sided::Unknown
        }
    }
    /// The radius of the ball about the point that the reading certifies free of the surface:
    /// `min(|lo|, |hi|)` where the side is certified, else 0.
    pub fn free(&self) -> f64 {
        let r = match self.side() {
            Sided::Outside => self.lo,
            Sided::Inside => -self.hi,
            Sided::Unknown => 0.0,
        };
        if faults().sigma_dropped && self.side() != Sided::Unknown {
            ((self.lo + self.hi) / 2.0).abs()
        } else {
            r
        }
    }
}

/// The body's reading at `q`: `[F̃(q) − σ(q), F̃(q) + σ(q)]`, `σ(q) = 2⁻¹⁴ (|q|₁ + W)` computed
/// in `f64` and rounded up (as `ambitus` reads it).
pub fn side(flesh: &Flesh, q: [f32; 3]) -> Value {
    let v = f64::from(flesh.value(q));
    let qd = f64s(q);
    let sigma = up(qd[0].abs() + qd[1].abs() + qd[2].abs() + f64::from(flesh.scale()), 2) * f64::from(SLACK);
    Value::about(v, sigma)
}

/// A certified bracket on the line `q + t u` (D2): the side is certified with opposite signs at
/// `q + t_a u` and `q + t_b u` as read in `f32`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bracket {
    /// The near end: the last certified point of the vertex's own side (0 for the vertex
    /// itself), or `−e` for a two-sided bracket.
    pub t_a: f64,
    /// The far end: the first certified point of the other side.
    pub t_b: f64,
    /// `ρ_ends`: how far each end as read (in `f32`) may be from `q + t u`.
    pub ends: f64,
    /// Whether the bracket is two-sided (the vertex's side unknown, T4 (a)).
    pub two_sided: bool,
    /// The bisection's steps taken.
    pub bisections: usize,
    /// The last point the search read along the line (a seed reads it).
    last: f64,
}

impl Bracket {
    /// `max(|t_a|, |t_b|)`.
    pub fn reach(&self) -> f64 {
        let f = faults();
        if f.far_near_end && !self.two_sided {
            self.t_a.abs()
        } else if f.far_last_read {
            self.last.abs()
        } else {
            self.t_a.abs().max(self.t_b.abs())
        }
    }
    /// How far the field-frame point `q` is at most from the surface: `reach + ρ_ends`, rounded up
    /// (add the point's own `ρ` for a preimage).
    pub fn bound(&self) -> f64 {
        up(self.reach() + self.ends, 1)
    }
}

/// D2's search from `q` (field frame) along the unit `u`, whose own reading `at` is `read(fl₃₂(q))`:
/// `within`'s steps under `cap`, then bisection where `at` is certified (the module's text). At most
/// `2 · STEPS + MAX_BISECTIONS` readings, counted into `evals`. `None`: no bracket under the cap.
pub(crate) fn bracket_by(read: &dyn Fn([f32; 3]) -> Value, q: [f64; 3], at: Value, u: [f64; 3], cap: f64, evals: &mut usize) -> Option<Bracket> {
    let point = |t: f64| f32s([0, 1, 2].map(|k| q[k] + t * u[k]));
    let own = at.side();
    if own == Sided::Unknown {
        for e in STEPS {
            if e >= cap {
                break;
            }
            let ends = [point(-e), point(e)];
            let sides = ends.map(|z| read(z).side());
            *evals += 2;
            if sides[0] != Sided::Unknown && sides[1] == sides[0].other() {
                let ends = rounding(f64s(ends[0])).max(rounding(f64s(ends[1])));
                return Some(Bracket { t_a: -e, t_b: e, ends, two_sided: true, bisections: 0, last: e });
            }
        }
        return None;
    }
    let other = own.other();
    let start = rounding(f64s(point(0.0)));
    let mut last = [(0.0, start); 2];
    let mut found = None;
    'steps: for e in STEPS {
        if e >= cap {
            break;
        }
        for (k, t) in [-e, e].into_iter().enumerate() {
            let z = point(t);
            let s = read(z).side();
            *evals += 1;
            if s == own {
                last[k] = (t, rounding(f64s(z)));
            } else if s == other {
                found = Some((last[k], (t, rounding(f64s(z)))));
                break 'steps;
            }
        }
    }
    let ((mut near, mut rn), (mut far, mut rf)) = found?;
    let mut lastread = far;
    let mut bisections = 0;
    while bisections < MAX_BISECTIONS {
        let mid = near + (far - near) / 2.0;
        let z = point(mid);
        if z == point(near) || z == point(far) {
            break;
        }
        bisections += 1;
        let s = read(z).side();
        *evals += 1;
        lastread = mid;
        if s == own {
            (near, rn) = (mid, rounding(f64s(z)));
        } else if s == other {
            (far, rf) = (mid, rounding(f64s(z)));
        } else {
            break;
        }
    }
    Some(Bracket { t_a: near, t_b: far, ends: rn.max(rf), two_sided: false, bisections, last: lastread })
}

/// V1 to V3 of one mesh point: how far it is from the surface, both ways.
#[derive(Clone, Debug, PartialEq)]
pub struct Off {
    /// V1: the point as stored (model frame).
    pub place: [f32; 3],
    /// Where it is read: `q = fl₃₂(A⁻¹ y)` (field frame).
    pub q: [f32; 3],
    /// `ρ(y)`: how far `q` may be from the exact preimage.
    pub rho: f64,
    /// V2: `side(q)`.
    pub value: Value,
    /// The side `side(q)` certifies.
    pub side: Sided,
    /// The unit direction (field frame) the bracket was sought along.
    pub direction: [f64; 3],
    /// Whether `direction` is the `+Y` fallback of a mesh's tie, not the field's slope: the field
    /// gave no slope at `q` (or the tie was given none to read). The interval is as sound along it
    /// (D2 holds for any unit direction, T4 (c)), only less tight; a `[0, 1, 0]` with this `false` is
    /// a slope or a caller's direction.
    pub no_slope: bool,
    /// D1: `dist(y, Z)` is at least this (model frame, metres; 0 where the side is unknown).
    pub near: f64,
    /// D2's bracket, where one was found under the cap.
    pub bracket: Option<Bracket>,
    /// D2: `dist(y, Z)` is at most this (model frame); `None`: not measured (far).
    pub far: Option<f64>,
    /// D2 in the field's frame (before `s_max`; T1: the `δ` cujus's label takes).
    pub far_field: Option<f64>,
    /// The readings of the field this point took.
    pub readings: usize,
}

impl Off {
    /// `tie.near`: `dist(y, Z)` as `d_lo` within `d_hi − d_lo` (the interval's lower end, with the
    /// interval's width as its bound: the record has no one-sided reading). Not measured where
    /// `d_hi` is not.
    pub fn near_reading(&self) -> Measured {
        match self.far {
            Some(hi) => NEAR.within(self.near, up(hi - self.near, 1), format!("a mesh's point, D1 at q {:?}; {RESTS_ON}", self.q)),
            None => not_measured(format!("far: no bracket under the cap at q {:?}, so no upper end (d_lo = {:e} m)", self.q, self.near)),
        }
    }
    /// `tie.far`: `dist(y, Z)` as `d_hi` within `d_hi − d_lo`. Not measured where no bracket was
    /// found under the cap.
    pub fn far_reading(&self) -> Measured {
        match self.far {
            Some(hi) => FAR.within(hi, up(hi - self.near, 1), format!("a mesh's point, D2 at q {:?}; {RESTS_ON}", self.q)),
            None => not_measured(format!("far: no bracket under the cap at q {:?}", self.q)),
        }
    }
}

/// The unit direction of `u`, or why not.
fn unit(u: [f64; 3]) -> Result<[f64; 3], NotTied> {
    let n = norm(u);
    if !(n.is_finite() && n > 1.0e-12) {
        return Err(NotTied::NoDirection);
    }
    Ok(u.map(|x| x / n))
}

fn cap_ok(cap: f64) -> Result<(), NotTied> {
    if cap.is_nan() || cap < 0.0 {
        return Err(NotTied::Cap { cap });
    }
    Ok(())
}

/// V1 to V3 of the model point `y` against `flesh` through `a`, its bracket sought along `u`
/// (field frame; any direction is sound, the field's slope is tightest) under `cap`.
pub fn off(flesh: &Flesh, a: &ToModel, y: [f32; 3], u: [f64; 3], cap: f64) -> Result<Off, NotTied> {
    off_by(&|q| side(flesh, q), a, y, u, cap)
}

/// [`off`] read through `read` (the crate's own: a closed-form field, a pushed reading, the cover).
pub(crate) fn off_by(read: &dyn Fn([f32; 3]) -> Value, a: &ToModel, y: [f32; 3], u: [f64; 3], cap: f64) -> Result<Off, NotTied> {
    cap_ok(cap)?;
    let u = unit(u)?;
    let (q, rho) = a.to_field(y);
    let value = read(q);
    let mut readings = 1;
    // Rounded down, and never under 0 (a step down from 0 is a negative subnormal).
    let near = down(a.s_min() * down(value.free() - rho, 1), 1).max(0.0);
    let bracket = bracket_by(read, f64s(q), value, u, cap, &mut readings);
    let far_field = bracket.map(|b| up(b.bound() + rho, 1));
    let far = far_field.map(|d| up(a.s_max() * d, 1));
    Ok(Off { place: y, q, rho, value, side: value.side(), direction: u, no_slope: false, near, bracket, far, far_field, readings })
}

/// One vertex of a mesh, its copies read once (V1 to V3).
#[derive(Clone, Debug, PartialEq)]
pub struct TiedVertex {
    /// The lowest index among the vertices at this place.
    pub index: u32,
    /// How many vertices are at this place (welded and split copies read alike).
    pub copies: u32,
    /// The distances.
    pub off: Off,
}

/// Every vertex of one mesh read against its body's field.
#[derive(Clone, Debug, PartialEq)]
pub struct Tied {
    /// One entry a place, in the order of its lowest index.
    pub vertices: Vec<TiedVertex>,
    /// The readings of the field taken.
    pub readings: usize,
}

impl Tied {
    /// The `n` vertices certified farthest off the surface (by `d_lo`, the lower index first
    /// among equals).
    pub fn farthest(&self, n: usize) -> Vec<&TiedVertex> {
        let mut all: Vec<&TiedVertex> = self.vertices.iter().collect();
        all.sort_by(|a, b| b.off.near.total_cmp(&a.off.near).then(a.index.cmp(&b.index)));
        all.truncate(n);
        all
    }
}

/// Every vertex of `mesh` (model frame) against `flesh` through `a`: V1 to V3, each bracket along
/// the field's slope at `q` (`Flesh::normal_at`; `+Y` where it has none, said by [`Off::no_slope`]),
/// under `cap`.
pub fn tie_vertices(flesh: &Flesh, a: &ToModel, mesh: &MeshData, cap: f64) -> Result<Tied, NotTied> {
    vertices_within(&|q| side(flesh, q), Some(flesh), a, mesh, cap, MAX_TIE_READINGS)
}

/// [`tie_vertices`] read through `read`, the slope from `slope` where given (else `+Y`), under the
/// ceiling `limit`.
pub(super) fn vertices_within(read: &dyn Fn([f32; 3]) -> Value, slope: Option<&Flesh>, a: &ToModel, mesh: &MeshData, cap: f64, limit: usize) -> Result<Tied, NotTied> {
    cap_ok(cap)?;
    let triangles = mesh.indices.len() / 3;
    if triangles > crate::nervus::MAX_TRIANGLES {
        return Err(NotTied::Mesh { triangles });
    }
    let mut seen: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut out: Vec<TiedVertex> = Vec::new();
    let mut readings = 0usize;
    let mut near = Vec::new();
    for (i, y) in mesh.positions.iter().enumerate() {
        let key = y.map(f32::to_bits);
        if let Some(&at) = seen.get(&key) {
            out[at].copies += 1;
            continue;
        }
        if readings + MAX_VERTEX_READINGS > limit {
            return Err(NotTied::Ceiling { done: out.len(), of: mesh.positions.len(), readings });
        }
        let (off, taken) = sloped(read, slope, a, *y, cap, &mut near)?;
        readings += taken;
        seen.insert(key, out.len());
        out.push(TiedVertex { index: i as u32, copies: 1, off });
    }
    Ok(Tied { vertices: out, readings })
}

/// V1 to V3 of the model point `y`, its bracket along the field's slope at `q` where `slope` is
/// given and gives one (`+Y` else, said by [`Off::no_slope`]); with the readings taken, the
/// slope's six included where it was sought. The tie's reading of a vertex, and NERVUS 8a.2's of
/// a node's point (the field's depth there).
pub(super) fn sloped(read: &dyn Fn([f32; 3]) -> Value, slope: Option<&Flesh>, a: &ToModel, y: [f32; 3], cap: f64, near: &mut Vec<u16>) -> Result<(Off, usize), NotTied> {
    let (q, _) = a.to_field(y);
    let mut readings = 0;
    let u = match slope {
        Some(f) => {
            readings += 6;
            f.normal_at(f64s(q), near).map(f64s)
        }
        None => None,
    };
    let mut off = off_by(read, a, y, u.unwrap_or([0.0, 1.0, 0.0]), cap)?;
    off.no_slope = u.is_none();
    readings += off.readings;
    Ok((off, readings))
}

// ── calibration ──────────────────────────────────────────────────────────────────────────

/// The radius of the cases' ball and capsule, metres (as `f32` reads it).
const R: f32 = 0.05;
/// How far the cases' moved vertices are moved, metres.
const EPS: f64 = 2.0e-3;

/// The ball of the cases: a caro point bone of round section `R` at `centre` (its field is the
/// distance less the radius).
pub(super) fn ball(centre: [f32; 3]) -> Flesh {
    let bone = crate::caro::Bone { sections: vec![[0.0, R, R]], ..super::cases::round_bone(centre, centre, R) };
    super::cases::body(&[("ball", bone)], 0.0).0
}

/// The centre of the cases' ball.
pub(super) const CENTRE: [f32; 3] = [0.1, 0.2, 0.3];

/// Unit directions of a coarse lat-long ball: the 26 points of a 3 × 3 × 3 grid's surface, made
/// unit (no trigonometry: the points are exact up to `f32`, and every case's truth is computed
/// from the vertex as stored).
pub(super) fn ball_directions() -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for i in -1i32..=1 {
        for j in -1i32..=1 {
            for k in -1i32..=1 {
                if (i, j, k) != (0, 0, 0) {
                    let d = [f64::from(i), f64::from(j), f64::from(k)];
                    let n = norm(d);
                    out.push(d.map(|x| x / n));
                }
            }
        }
    }
    out
}

/// A vertex on the ball's sphere of radius `r` along `d`, as stored in `f32`.
pub(super) fn on_ball(d: [f64; 3], r: f64) -> [f32; 3] {
    [0, 1, 2].map(|k| (f64::from(CENTRE[k]) + r * d[k]) as f32)
}

/// The true distance of `y` from the ball's sphere (`| |y − c| − R |`, in `f64`: a few u).
pub(super) fn ball_truth(y: [f32; 3]) -> f64 {
    (norm([0, 1, 2].map(|k| f64::from(y[k]) - f64::from(CENTRE[k]))) - f64::from(R)).abs()
}

/// The true distance of `y` from the cases' capsule (radius `R` round the Z axis from 0 to 0.4).
pub(super) fn capsule_truth(y: [f32; 3]) -> f64 {
    let p = f64s(y);
    let z = p[2].clamp(0.0, f64::from(0.4f32));
    (norm([p[0], p[1], p[2] - z]) - f64::from(R)).abs()
}

/// The points of the cases: on the ball's sphere, on the capsule (its side and both caps), and
/// moved off each along the normal by `EPS`, out and in; with the truth of each.
struct Point {
    name: String,
    off: Result<Off, NotTied>,
    truth: f64,
    /// The doubling's step at which a bracket can be found here, at most (T4 (b)): the bound's
    /// width cannot pass it (and the rounding).
    step: f64,
}

fn points() -> Vec<Point> {
    let mut out = Vec::new();
    let a = ToModel::identity();
    let ball = ball(CENTRE);
    let r = f64::from(R);
    let normal = |f: &Flesh, y: [f32; 3]| f.normal_at(f64s(y), &mut Vec::new()).map_or([0.0, 1.0, 0.0], f64s);
    for (i, d) in ball_directions().into_iter().enumerate().step_by(5) {
        let y = on_ball(d, r);
        out.push(Point { name: format!("ball r 0.05, vertex {i} on the sphere"), off: off(&ball, &a, y, normal(&ball, y), FAR_CAP), truth: ball_truth(y), step: STEPS[0] });
    }
    for (name, eps) in [("out", EPS), ("in", -EPS)] {
        let y = on_ball([0.6, 0.0, 0.8], r + eps);
        out.push(Point { name: format!("ball r 0.05, a vertex moved {name} by 2 mm"), off: off(&ball, &a, y, normal(&ball, y), FAR_CAP), truth: ball_truth(y), step: 2.0 * EPS });
    }
    let (capsule, _) = super::cases::capsule();
    let on = [[r, 0.0, 0.2], [0.0, r, 0.1], [-0.6 * r, 0.8 * r, 0.3], [0.0, 0.0, -r], [0.0, 0.0, 0.4 + r]];
    for (i, p) in on.into_iter().enumerate() {
        let y = f32s(p);
        out.push(Point { name: format!("capsule r 0.05, ring point {i} on the surface"), off: off(&capsule, &a, y, normal(&capsule, y), FAR_CAP), truth: capsule_truth(y), step: STEPS[0] });
    }
    for (name, eps) in [("out", EPS), ("in", -EPS)] {
        let y = f32s([0.0, -(r + eps), 0.25]);
        out.push(Point { name: format!("capsule r 0.05, a ring point moved {name} by 2 mm"), off: off(&capsule, &a, y, normal(&capsule, y), FAR_CAP), truth: capsule_truth(y), step: 2.0 * EPS });
    }
    out
}

/// A case: the truth computed in `f64` from the point as stored (a few u: the allowance).
fn case(p: &Point, reading: Measured) -> Case {
    let tight = up(p.step + 1.0e-6, 1);
    Case { name: p.name.clone(), reading, truth: p.truth, truth_low: 0.0, allowance: 1.0e-15, tight, why: "the distance from the sphere or the capsule in closed form, from the vertex as stored in f32".to_owned() }
}

/// The cases of `tie.near`.
pub(super) fn near_cases() -> Vec<Case> {
    points().iter().map(|p| case(p, p.off.as_ref().map_or_else(|e| not_measured(e.to_string()), Off::near_reading))).collect()
}

/// The cases of `tie.far`.
pub(super) fn far_cases() -> Vec<Case> {
    points().iter().map(|p| case(p, p.off.as_ref().map_or_else(|e| not_measured(e.to_string()), Off::far_reading))).collect()
}

#[cfg(test)]
mod tests;
