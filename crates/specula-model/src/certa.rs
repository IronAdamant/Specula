//! **A field's value and slope proved over a box**: an instrument for the sculpt (built on the
//! proof lane `m6-probatio`; DISTANCE_FIELDS.md 7.14). It is a measure only: **no mesher uses
//! it** (meshing from the proof is parked, and its code is not on this line), nothing in the
//! engine calls it yet, and it changes nothing that exists.
//!
//! The sculpt's mesher ([`crate::sdf::mesh`]) reads the field at a grid's corners and guesses
//! between them. This module instead encloses, over a whole axis-aligned box, the field's value
//! and each component of its gradient, with [`specula_core::intervallum`]'s outward-rounded
//! intervals, for a small family of nodes that give **the same field as the sculpt**:
//!
//! - [`Cone`]: the sculpt's `RoundCone` (Quilez's round cone, the exact distance to the hull of
//!   two balls; `sdf.rs`'s `round_cone`), in the same three cases (the ball about `b`, the
//!   ball about `a`, the cone's side) chosen by the same tests;
//! - [`Certum::Join`]: the sculpt's polynomial smooth union of two children (`sdf.rs`'s `smin`,
//!   with its raw width `k`: a dip of at most `k/4`, DISTANCE_FIELDS.md 5.1);
//! - [`Certum::Placed`]: a rigid move and turn, with the sculpt's own turn matrix
//!   ([`crate::math3::Affine::rotate_euler_deg`], degrees X then Y then Z).
//!
//! Then it classifies a box for a [`Limb`] (one to [`MOST_LINKS`] round cones joined in order,
//! as the sculpt joins a group's children) with [`classify`], and descends an octree
//! ([`descend`]), counting its work.
//!
//! # Which field is proved
//!
//! **The exact field of the stored `f32` parameters.** Every constructor rounds its numbers to
//! `f32` (what the sculpt's tree holds: [`Certum::sdf`]); the field proved is the real-number
//! round cone, join and placement of those numbers, with no rounding anywhere. The cone's
//! derived quantities (its length `l`, axis `u`, the side's sine `s` and cosine `c`, the
//! projector across the axis `I − u uᵀ`) are **enclosed as intervals**, not rounded, so the
//! field is the true distance to the hull of the two balls: continuous everywhere, its side's
//! gradient `c e + s u` a unit vector with `e ⟂ u`. (A placement's matrix is the sculpt's own
//! `f32` matrix, its entries taken exactly: very nearly, not exactly, a rotation.)
//!
//! **And the sculpt's own `f32` value beside it** ([`Over::sculpt`]): an interval that holds
//! the value the sculpt's `f32` code computes at every `f32` point of the box. It is the same
//! code re-evaluated over the box with every operation's rounding bounded (see "The sculpt's
//! rounding" below). The two differ by `f32` rounding: up to about 4e-8 m near the limb's
//! surface (measured by the first review), more near a cone's axis, deep inside.
//!
//! # What is proved
//!
//! For a node `N` and a closed box `X`, [`Certum::over`] returns a value interval `V`, three
//! gradient intervals `G` and the sculpt's interval `S` such that:
//!
//! 1. *The value.* For every point `p` of `X`, the exact field at `p` lies in `V`. Each case's
//!    formula is evaluated with interval arithmetic over the box; a case is evaluated wherever
//!    the box may meet it (edges closed), and the hull is taken. The join's value rises with
//!    each child's (its partial derivatives are shares of one, DISTANCE_FIELDS.md 5.2), so its
//!    range is its value at the children's low ends and at their high ends, rounded outward.
//! 2. *The slope.* At every point of `X` where the field is differentiable, its gradient lies
//!    in `G`. (A case's own gradient where it is undefined, on a cone's axis or at a ball's
//!    middle, is the direction of a box of vectors holding zero: every limit of unit vectors
//!    there is held, see [`Iv3::direction`].)
//! 3. *The sculpt.* For every `f32` point `p` of `X`, the sculpt's `f32` value at `p` lies in
//!    `S`.
//!
//! **What the slope gives** (for a box with a non-empty inside: every side wider than zero).
//! The field `f` is Lipschitz (a distance, and smooth joins and rigid moves of distances, 5.3
//! and 2.4) and continuous. Take two points `x`, `y` of `X`, either of them on a face (a cell
//! of the descent may have a face on a case's edge or on the limb's plane). Take segments
//! `[x′, y′]` parallel to `y − x` through the inside of `X`, with `x′ → x` and `y′ → y`. By
//! Rademacher's theorem `f` is differentiable but on a null set, and by Fubini almost every
//! such segment meets that set in a null set of its own length; along it `f` is Lipschitz,
//! so `f(y′) − f(x′) = ∫ ∇f · (y′ − x′)`, with `∇f` in `G` wherever it is taken. So
//! `f(y′) − f(x′)` lies in `G · (y′ − x′)`, and by continuity of `f` (which needs the exact
//! field: rounded constants made it jump at the case edges, the first review's finding)
//! `f(y) − f(x)` lies in `G · (y − x)`. No point of Lebourg's theorem, which may fall on a
//! face where limits from outside the box enter, is used.
//!
//! **What is assumed**: IEEE arithmetic rounded to nearest, in `f64` here and in `f32` in the
//! sculpt (see `intervallum`). **What is not claimed**: that the intervals are tight (by how
//! much they are not is measured: [`tightness`]); anything of the sculpt's field but its value
//! (it is not monotone at the scale of its rounding: a sheet proved for the exact field may be
//! crossed more than once by the sculpt's, within `S`'s width of it).
//!
//! # The sculpt's rounding
//!
//! The sculpt's code is evaluated a second time over the box, each quantity carried as an
//! interval holding its exact value and a bound `e` on how far the sculpt's computed value of
//! it may be from that ([`Fe`]). An operation on computed operands is the exact operation on
//! values each within `e` of its exact one (the error carried: `e₁ + e₂` for a sum, `|a| e₂ +
//! |b| e₁ + e₁ e₂` for a product, `min(√e, e / √lo)` for a root), and then one rounding to
//! `f32`, at most `2⁻²⁴` of the result's size plus half the least subnormal; this takes twice
//! that ([`F32_SLACK`], [`F32_TINY`]). The sculpt's constants (`b − a`, `|b − a|²`, `ra − rb`,
//! ...) are computed in `f32` exactly as the sculpt computes them, and their distance from the
//! exact constants is their `e`. Where an exact quantity is better known by a tighter form
//! (the sculpt's `x2` is `l⁴ w²`), its interval is narrowed to it.
//!
//! The sculpt chooses a cone's case by comparing two computed numbers, `L` and `K`, whose exact
//! difference is `l⁶` times the exact test; so a case it may choose is one whose exact test
//! may be within `(e_L + e_K) / l⁶` of its edge. `S` is the hull, over every case the sculpt
//! may choose in the box, of that case's exact value over the box widened by its `e`. A join's
//! `S` is its children's taken through the join's monotone formula and widened by the join's
//! own rounding; a placement's is its child's over the local box widened by the local point's
//! `e`.
//!
//! # The classifier
//!
//! A box is [`Class::Empty`] when `V` and `S` are both above zero all over it, and
//! [`Class::Solid`] when both are below: no surface of either field is in it. When `V` is clear
//! of zero and `S` is not, it is [`Class::Skin`]: the exact field has no surface there, the
//! sculpt's may. Otherwise the box may hold the exact field's surface, and one of two sheet
//! tests ([`SheetTest`]) is asked of `G`:
//!
//! **The pairwise test** ([`sheet`]): `(G · G).lo > c · |G|²_hi`, with `c` the cosine of the
//! stated angle (`c = 0.5`, 60°). Here `G · G` is evaluated with the two factors independent,
//! so its low end is at most `g · g′` for **any two** vectors `g`, `g′` of `G`, and `|G|²_hi`
//! is at least `|g|²` for every one; so `g · g′ > c |g| |g′|` for all of them: **any two
//! gradients in the box make an angle under `acos c`**, and none is zero. Taking `n` any of
//! them, `f` rises strictly along every line through the box in the direction `n` (by "What
//! the slope gives", with `ζ · n > 0` for every `ζ` of `G`).
//!
//! **The fixed-direction test** ([`fixed_sheet`]): `(G · n).lo > 0` for one fixed vector `n`,
//! taken as the field's gradient at the box's centre (the middle of its enclosure there,
//! normalised; any fixed `n` would do, the proof does not use where it came from). *What it
//! gives:* for every `x`, `y = x + s n` in the box with `s > 0`, `f(y) − f(x)` lies in
//! `s (G · n)`, whose low end is above zero: **`f` rises strictly along every line along `n`
//! through the box, so the zero set meets each such line at most once**: the surface in the
//! box is the graph of a function over part of the plane across `n`, with no fold along `n`
//! and no second sheet stacked along it. *What it does not give:* any bound on how far the
//! normals spread (the graph may be steep: a normal may lean nearly 90° from `n`), nor that
//! the part of the plane it lies over is connected: **the graph may be in several pieces**
//! (two links side by side, each crossing the box: the second review's example). So its
//! answer is its own class, [`Class::Graph`], never [`Class::OneSheet`], which is the
//! pairwise test's alone (one piece, normals within the stated angle). It is weaker than the
//! pairwise test (which implies it with `n` any gradient of the box), so it proves more boxes.
//!
//! A box whose whole field fails is judged by its links: each is [`Link::Absent`] (its own
//! value above zero all over the box), [`Link::OneSheet`] (it passes the same test alone) or
//! [`Link::Fails`]. With none failing and one present, it is [`Class::TwoParts`]; with every
//! link absent the surface there is the join's alone, a web between the links, and it is
//! [`Class::Web`] if the web test below proves it, else [`Class::Unproved`].
//!
//! **The web test** (DISTANCE_FIELDS.md 5.2). The join's partial derivatives with respect to
//! its children are shares `w` and `1 − w`, both in `[0, 1]`; through nested joins every link
//! gets a share in `[0, 1]`, the shares summing to one, and a link whose value is past the
//! join's reach from the rest all over the box gets none. So wherever the field is
//! differentiable its gradient is a mix `Σ wᵢ ∇fᵢ` of the gradients of the links that may
//! share (the box's *live* links), with weights of sum one. If one fixed `n` has
//! `(Gᵢ · n).lo > 0` for the enclosure `Gᵢ` of every live link's gradient, every such mix has a
//! positive component along `n` (a sum of positive numbers with weights of sum one is
//! positive), and the argument of "What the slope gives" holds with the mixes' interval: `f`
//! rises strictly along `n`, a graph along `n` (possibly in pieces) as for the fixed-direction
//! test. `n` is the normalised
//! sum of the live links' gradients at the box's centre. It cannot hold where two live links'
//! gradients oppose (a true pinch, the two sides of a gap closing): those stay unproved.
//!
//! # The work
//!
//! [`descend`] counts **evaluations of the limb over a box** (every link and every join once;
//! one a box classified) and **evaluations at a point** (the box's centre, for the
//! fixed-direction and web tests' `n`), each charged before it runs, and stops when the next
//! would pass its cap. The order of descent is fixed (children in a fixed order, depth first),
//! so the counts are the same in every build.

use specula_core::intervallum::{Iv, Iv3};
use specula_core::numerus::{exact_sign, two_prod, two_sum};

use crate::sdf::{Combine, Kind, Modifiers, Prim, SdfNode};


/// The exact sign of `|b − a|² − (ra − rb)²` for numbers held in `f64` (−1, 0 or 1): each
/// difference split exactly into two `f64`s ([`two_sum`]), each square of a split exactly into
/// six ([`two_prod`]: no product of `f32` values here underflows or overflows), and the sign of
/// their exact sum ([`exact_sign`]).
fn a2_sign(a: P3, b: P3, ra: f64, rb: f64) -> i8 {
    let mut terms = Vec::with_capacity(24);
    let mut square = |x: f64, y: f64, s: f64| {
        let (h, e) = two_sum(x, -y);
        for (u, v) in [(h, h), (2.0 * h, e), (e, e)] {
            let (p, q) = two_prod(u, v);
            terms.push(s * p);
            terms.push(s * q);
        }
    };
    for i in 0..3 {
        square(b[i], a[i], 1.0);
    }
    square(ra, rb, -1.0);
    exact_sign(&terms).unwrap_or(0)
}

/// A point in metres.
pub type P3 = [f64; 3];

/// The most links a [`Limb`] has.
pub const MOST_LINKS: usize = 4;
/// The finest resolution [`Descent::matching`] takes (the sculpt's own is at most 160).
pub const MOST_RESOLUTION: u32 = 1 << 16;
/// The deepest a descent's floor may be.
pub const MOST_DEPTH: u32 = 24;

/// What `f32` rounding may add to a result, relative to its size: `2⁻²³`, twice the unit
/// roundoff of round-to-nearest (a margin).
pub const F32_SLACK: f64 = 1.0 / 8_388_608.0;
/// And absolutely, for a result in `f32`'s subnormal range: `2⁻¹⁴⁸`, four times half the least
/// subnormal.
pub const F32_TINY: f64 = f64::from_bits(875u64 << 52);

/// A refusal, as data: what was asked, and the limit it passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CertaError {
    /// `resolution`, `floor_depth`, `target_depth`, `links` or `root`.
    pub code: &'static str,
    pub asked: u64,
    pub most: u64,
}

impl std::fmt::Display for CertaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "certa: {} {} is past the limit {}", self.code, self.asked, self.most)
    }
}

impl std::error::Error for CertaError {}

fn f32x(x: f64) -> f64 {
    f64::from(x as f32)
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `x|x|`, the pointwise twin of [`Iv::signed_sqr`].
fn signed_sqr(x: f64) -> f64 {
    x * x.abs()
}

/// A point's unit direction (zero for the zero vector: a point never asks it there but on a
/// cone's axis or a ball's middle, where the gradient is undefined).
fn direction(d: P3) -> P3 {
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if n > 0.0 {
        [d[0] / n, d[1] / n, d[2] / n]
    } else {
        [0.0; 3]
    }
}

fn mag(x: Iv) -> f64 {
    x.lo().abs().max(x.hi().abs())
}

/// An error bound's sum. Error bounds are sums, products, quotients and roots of numbers at or
/// above zero, never a difference, each operation rounded within `2⁻⁵³` of its value, a few
/// hundred deep at most: so a computed bound is within a relative `1e-12` of the true one, and
/// [`safe`] takes it up by more than that where it is used.
fn up_add(a: f64, b: f64) -> f64 {
    a + b
}

/// An error bound's product (see [`up_add`]).
fn up_mul(a: f64, b: f64) -> f64 {
    a * b
}

/// An error bound as used: taken up by a relative `1e-9` (see [`up_add`]); a NaN is no bound.
fn safe(e: f64) -> f64 {
    if e.is_nan() {
        f64::INFINITY
    } else {
        e * (1.0 + 1e-9)
    }
}

/// The interval widened by the error bound `e` each way ([`safe`]), rounded outward.
fn widen(x: Iv, e: f64) -> Iv {
    let e = safe(e);
    let w = Iv::new(-e, e).unwrap_or(Iv::ENTIRE);
    x + w
}

/// How each of the sculpt's operations rounds (the module's "The sculpt's rounding").
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Round {
    rel: f64,
    tiny: f64,
}

impl Round {
    /// `f32`, with the module's margins.
    const F32: Round = Round { rel: F32_SLACK, tiny: F32_TINY };
    /// No rounding at all (`S = V`): the exact pass of [`judge`], and for the tests, to show a
    /// check fails without the rounding.
    pub(crate) const NONE: Round = Round { rel: 0.0, tiny: 0.0 };

    fn none(self) -> bool {
        self.rel == 0.0 && self.tiny == 0.0
    }

    /// The quantity whose exact value is in `x`, computed from operands whose own errors bring
    /// the exact operation on them within `prop` of `x`'s value, then rounded once.
    fn after(self, x: Iv, prop: f64) -> Fe {
        let size = up_add(mag(x), prop);
        // Past this the sculpt's f32 may overflow: no bound is claimed.
        if size.is_nan() || size >= 1e37 {
            return Fe { x, e: f64::INFINITY };
        }
        Fe { x, e: up_add(up_add(prop, up_mul(self.rel, size)), self.tiny) }
    }

    fn add(self, a: Fe, b: Fe) -> Fe {
        self.after(a.x + b.x, up_add(a.e, b.e))
    }

    fn sub(self, a: Fe, b: Fe) -> Fe {
        self.after(a.x - b.x, up_add(a.e, b.e))
    }

    fn mul(self, a: Fe, b: Fe) -> Fe {
        let prop = up_add(up_add(up_mul(mag(a.x), b.e), up_mul(mag(b.x), a.e)), up_mul(a.e, b.e));
        self.after(a.x * b.x, prop)
    }

    /// `a × a`, its exact range taken as a square (never below zero).
    fn sqr(self, a: Fe) -> Fe {
        let prop = up_add(up_mul(2.0, up_mul(mag(a.x), a.e)), up_mul(a.e, a.e));
        self.after(a.x.sqr(), prop)
    }

    /// `√a` of a computed `a` that is never below zero (a sum of squares and products of
    /// positive numbers): `|√a′ − √a| ≤ √|a′ − a|`, and `≤ |a′ − a| / √a` where `a > 0`.
    fn sqrt(self, a: Fe) -> Fe {
        let x = a.x.sqrt().unwrap_or(Iv::ZERO);
        let root = a.e.sqrt();
        let prop = if a.x.lo() > 0.0 { root.min(a.e / a.x.lo().sqrt()) } else { root };
        self.after(x, prop)
    }

    /// `a / k` for a constant `k ≠ 0` the sculpt holds exactly.
    fn div_const(self, a: Fe, k: f64) -> Fe {
        self.after(a.x / Iv::point(k), a.e / k.abs())
    }
}

/// A quantity of the sculpt's code over a box: an interval holding its exact value, and how far
/// the sculpt's computed value may be from that (the module's "The sculpt's rounding").
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fe {
    x: Iv,
    e: f64,
}

impl Fe {
    fn exact(x: Iv) -> Fe {
        Fe { x, e: 0.0 }
    }

    /// A constant whose exact value is in `exact` and which the sculpt computed as `computed`.
    fn konst(exact: Iv, computed: f32) -> Fe {
        Fe { x: exact, e: (Iv::point(f64::from(computed)) - exact).abs().hi() }
    }

    fn narrow(self, tight: Iv) -> Fe {
        Fe { x: self.x.narrow(tight), e: self.e }
    }

    /// The interval holding every computed value.
    fn held(self) -> Iv {
        widen(self.x, self.e)
    }
}

/// Which formula a round cone's value came from at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Case {
    /// The ball about `b`.
    EndB,
    /// The ball about `a`.
    EndA,
    /// The cone's side.
    Side,
    /// One ball holds the other: the larger ball alone.
    Ball,
}

const CASES: [Case; 4] = [Case::EndB, Case::EndA, Case::Side, Case::Ball];

/// A round cone's exact constants, enclosed.
#[derive(Clone, Debug, PartialEq)]
struct Exact {
    ba: Iv3,
    l2: Iv,
    l: Iv,
    l6: Iv,
    il2: Iv,
    u: Iv3,
    rr: Iv,
    a2: Iv,
    s: Iv,
    c: Iv,
    c2: Iv,
    ss: Iv,
    /// `σ rr²`, `σ` the sign of `rr`.
    kappa: Iv,
    across: [Iv3; 3],
    /// The exact field may be the larger ball alone (`a2 ≤ 0` possible) / the cone (`a2 > 0`
    /// possible).
    ball_may: bool,
    cone_may: bool,
}

/// The sculpt's own `f32` constants for a round cone, computed as `round_cone` computes them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sculpted {
    ba: [f32; 3],
    l2: f32,
    rr: f32,
    a2: f32,
    il2: f32,
    kappa: f32,
}

/// The sculpt's round cone: the hull of the ball of radius `ra` about `a` and of `rb` about `b`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cone {
    pub a: P3,
    pub b: P3,
    pub ra: f64,
    pub rb: f64,
    /// Rounded `f64` constants for [`Cone::at`] (a pointwise evaluation, not a bound): `|b − a|`,
    /// the axis, the side's sine and cosine, `c²`, `s|s|`, `I − u uᵀ`, and the larger ball when
    /// one holds the other.
    l: f64,
    u: P3,
    s: f64,
    c: f64,
    c2: f64,
    ss: f64,
    across: [P3; 3],
    ball: Option<(P3, f64)>,
    /// The larger ball (the exact field's when `a2 ≤ 0`).
    big: (P3, f64),
    /// Whether `a2 = |b − a|² − (ra − rb)² ≤ 0`, decided exactly ([`a2_sign`]): one ball holds
    /// the other, and the exact field is the larger ball alone.
    ball_exact: bool,
    exact: Exact,
    f: Sculpted,
}

impl Cone {
    /// The round cone between two balls, every number rounded to `f32` (the sculpt's). Radii
    /// are at least zero; `a` and `b` may coincide.
    pub fn new(a: P3, b: P3, ra: f64, rb: f64) -> Cone {
        let (a, b, ra, rb) = (a.map(f32x), b.map(f32x), f32x(ra.max(0.0)), f32x(rb.max(0.0)));
        // Rounded constants, for `at`.
        let ba = sub(b, a);
        let l2 = dot(ba, ba);
        let rr = ra - rb;
        let a2 = l2 - rr * rr;
        let big = if ra >= rb { (a, ra) } else { (b, rb) };
        // Which formula the exact field is, decided exactly: with `a == b` and `ra == rb` the
        // enclosure of `a2` below holds zero (outward rounding of `0 − 0`), and taking the cone's
        // side in beside the ball hulled a side of zero length in (review 3, defect 1).
        let ball_exact = a2_sign(a, b, ra, rb) <= 0;
        let ball = ball_exact.then_some(big);
        let l = l2.sqrt();
        let u = if l > 0.0 { [ba[0] / l, ba[1] / l, ba[2] / l] } else { [0.0, 1.0, 0.0] };
        let (s, c) = if !ball_exact && l > 0.0 { (rr / l, a2.max(0.0).sqrt() / l) } else { (0.0, 1.0) };
        let across = std::array::from_fn(|i| std::array::from_fn(|j| f64::from(u8::from(i == j)) - u[i] * u[j]));
        // Exact constants, enclosed.
        let eba = Iv3(std::array::from_fn(|i| Iv::point(b[i]) - Iv::point(a[i])));
        let el2 = eba.sqr_len();
        let el = el2.sqrt().unwrap_or(Iv::ZERO);
        let err = Iv::point(ra) - Iv::point(rb);
        let ea2 = el2 - err.sqr();
        let ea2 = if ball_exact { ea2 } else { ea2.narrow(Iv::new(0.0, f64::INFINITY).unwrap_or(Iv::ENTIRE)) };
        let eu = Iv3(eba.0.map(|v| (v / el).narrow(Iv::UNIT)));
        let es = (err / el).narrow(Iv::UNIT);
        let ec = (ea2.sqrt().unwrap_or(Iv::ZERO) / el).narrow(Iv::new(0.0, 1.0).unwrap_or(Iv::UNIT));
        let eacross = std::array::from_fn(|i| Iv3(std::array::from_fn(|j| if i == j { Iv::ONE - eu.0[i].sqr() } else { -(eu.0[i] * eu.0[j]) })));
        let sigma = if rr > 0.0 {
            1.0
        } else if rr < 0.0 {
            -1.0
        } else {
            0.0
        };
        let exact = Exact {
            ba: eba,
            l2: el2,
            l: el,
            l6: el2 * el2 * el2,
            il2: Iv::ONE / el2,
            u: eu,
            rr: err,
            a2: ea2,
            s: es,
            c: ec,
            c2: ec.sqr(),
            ss: es.signed_sqr(),
            kappa: err.sqr().scale(sigma),
            across: eacross,
            ball_may: ball_exact,
            cone_may: !ball_exact,
        };
        // The sculpt's constants, as `round_cone` computes them in f32.
        let (a32, b32) = (a.map(|v| v as f32), b.map(|v| v as f32));
        let ba32 = crate::math3::sub(b32, a32);
        let l2_32 = crate::math3::dot(ba32, ba32);
        let rr32 = ra as f32 - rb as f32;
        let sign32 = if rr32 > 0.0 {
            1.0f32
        } else if rr32 < 0.0 {
            -1.0
        } else {
            0.0
        };
        let f = Sculpted { ba: ba32, l2: l2_32, rr: rr32, a2: l2_32 - rr32 * rr32, il2: 1.0 / l2_32, kappa: sign32 * rr32 * rr32 };
        Cone { a, b, ra, rb, l, u, s, c, c2: c * c, ss: signed_sqr(s), across, ball, big, ball_exact, exact, f }
    }

    /// Whether the exact field is the larger ball alone (`a2 ≤ 0`, decided exactly).
    pub fn ball_exact(&self) -> bool {
        self.ball_exact
    }

    /// Value, gradient and case at a point (`f64`; the formulas [`Cone::over`] encloses).
    pub fn at(&self, p: P3) -> Punctum {
        if let Some((m, r)) = self.ball {
            let d = sub(p, m);
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            return Punctum { value: n - r, grad: direction(d), case: Case::Ball as u32, axis: n };
        }
        let pa = sub(p, self.a);
        let t = dot(pa, self.u);
        let v = [dot(self.across[0], pa), dot(self.across[1], pa), dot(self.across[2], pa)];
        let w2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        let zb = t - self.l;
        let test_b = signed_sqr(zb) * self.c2 - self.ss * w2;
        let test_a = signed_sqr(t) * self.c2 - self.ss * w2;
        let w = w2.sqrt();
        if test_b > 0.0 {
            let d = sub(p, self.b);
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            Punctum { value: n - self.rb, grad: direction(d), case: Case::EndB as u32, axis: w.min(n) }
        } else if test_a < 0.0 {
            let n = (pa[0] * pa[0] + pa[1] * pa[1] + pa[2] * pa[2]).sqrt();
            Punctum { value: n - self.ra, grad: direction(pa), case: Case::EndA as u32, axis: w.min(n) }
        } else {
            let e = direction(v);
            let grad = std::array::from_fn(|k| self.c * e[k] + self.s * self.u[k]);
            Punctum { value: w * self.c + t * self.s - self.ra, grad, case: Case::Side as u32, axis: w }
        }
    }

    /// The cases of the exact field a box may meet (closed: a box touching a case's edge
    /// counts it).
    pub fn cases(&self, x: Iv3) -> Vec<Case> {
        let mask = self.over_with(x, Round::F32).1;
        CASES.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, c)| *c).collect()
    }

    /// Value, gradient and the sculpt's value over a box (the module's "What is proved").
    pub fn over(&self, x: Iv3) -> Over {
        self.over_with(x, Round::F32).0
    }

    /// [`Cone::over`], and the exact cases met as a mask (bit `i` for [`CASES`]`[i]`).
    fn over_with(&self, x: Iv3, r: Round) -> (Over, u8) {
        let k = &self.exact;
        let ball_over = |m: P3, rad: f64| {
            let d = x.sub_point(m);
            (d.len() - Iv::point(rad), d.direction())
        };
        let mut mask = 0u8;
        let mut out: Option<(Iv, Iv3)> = None;
        let mut take = |o: (Iv, Iv3), bit: u8| {
            mask |= 1 << bit;
            out = Some(match out {
                None => o,
                Some(p) => (p.0.hull(o.0), p.1.hull(o.1)),
            });
        };
        if k.ball_may {
            take(ball_over(self.big.0, self.big.1), 3);
        }
        let (t, v, w2, zb, test_b, test_a) = self.parts(x);
        let side_value = || w2.sqrt().unwrap_or(Iv::ZERO) * k.c + t * k.s - Iv::point(self.ra);
        if k.cone_may {
            let (b_may, not_b_may) = (test_b.hi() >= 0.0, test_b.lo() <= 0.0);
            let (a_may, not_a_may) = (not_b_may && test_a.lo() <= 0.0, not_b_may && test_a.hi() >= 0.0);
            if b_may {
                take(ball_over(self.b, self.rb), 0);
            }
            if a_may {
                take(ball_over(self.a, self.ra), 1);
            }
            if not_a_may {
                let e = v.direction();
                // `c e + s u` is a unit vector (e ⟂ u, c² + s² = 1, both exact), and so is every
                // limit of it on the axis: each component is in [-1, 1].
                let grad = Iv3(std::array::from_fn(|i| (e.0[i] * k.c + k.s * k.u.0[i]).narrow(Iv::UNIT)));
                take((side_value(), grad), 2);
            }
        }
        // Some case always holds: the tests are complementary over the closed box.
        let (value, grad) = out.unwrap_or((Iv::ENTIRE, Iv3([Iv::UNIT; 3])));
        let sculpt = if r.none() { value } else { self.sculpt(x, r, (t, v, w2, zb, test_b, test_a), side_value) };
        (Over { value, grad, sculpt }, mask)
    }

    /// The exact quantities over a box: the offset along the axis `t`, across it `v`, `|v|²`,
    /// `t − l`, and the two cases' tests.
    fn parts(&self, x: Iv3) -> (Iv, Iv3, Iv, Iv, Iv, Iv) {
        let k = &self.exact;
        let pa = x.sub_point(self.a);
        let t = pa.dot(k.u);
        let v = Iv3([pa.dot(k.across[0]), pa.dot(k.across[1]), pa.dot(k.across[2])]);
        let w2 = v.sqr_len();
        let zb = t - k.l;
        let ssw = k.ss * w2;
        (t, v, w2, zb, zb.signed_sqr() * k.c2 - ssw, t.signed_sqr() * k.c2 - ssw)
    }

    /// The sculpt's `f32` value over a box alone ([`Over::sculpt`]).
    fn sculpt_only(&self, x: Iv3) -> Iv {
        let parts = self.parts(x);
        let (t, w2) = (parts.0, parts.2);
        let k = &self.exact;
        self.sculpt(x, Round::F32, parts, || w2.sqrt().unwrap_or(Iv::ZERO) * k.c + t * k.s - Iv::point(self.ra))
    }

    /// The sculpt's `f32` value over a box (the module's "The sculpt's rounding").
    fn sculpt(&self, x: Iv3, r: Round, tight: (Iv, Iv3, Iv, Iv, Iv, Iv), side_value: impl Fn() -> Iv) -> Iv {
        let (t, v, w2, zb, test_b, test_a) = tight;
        let k = &self.exact;
        let f = &self.f;
        let p: [Fe; 3] = x.0.map(Fe::exact);
        let pt = |m: P3| -> [Fe; 3] { std::array::from_fn(|i| r.sub(p[i], Fe::exact(Iv::point(m[i])))) };
        // `length(sub(p, m)) - rad`, the sculpt's ball.
        let ball = |m: P3, rad: f64| -> Iv {
            let d = pt(m);
            let s = r.add(r.add(r.sqr(d[0]), r.sqr(d[1])), r.sqr(d[2]));
            let exact = x.sub_point(m).len() - Iv::point(rad);
            widen(exact, r.sub(r.sqrt(s), Fe::exact(Iv::point(rad))).e)
        };
        if f.a2 <= 0.0 {
            let (m, rad) = if f.rr >= 0.0 { (self.a, self.ra) } else { (self.b, self.rb) };
            return ball(m, rad);
        }
        let l2 = Fe::konst(k.l2, f.l2);
        let il2 = Fe::konst(k.il2, f.il2);
        let a2 = Fe::konst(k.a2, f.a2);
        let rrk = Fe::konst(k.rr, f.rr);
        let kap = Fe::konst(k.kappa, f.kappa);
        let ba: [Fe; 3] = std::array::from_fn(|i| Fe::konst(k.ba.0[i], f.ba[i]));
        let pa = pt(self.a);
        let y = r.add(r.add(r.mul(pa[0], ba[0]), r.mul(pa[1], ba[1])), r.mul(pa[2], ba[2])).narrow(k.l * t);
        let z = r.sub(y, l2).narrow(k.l * zb);
        let across: [Fe; 3] = std::array::from_fn(|i| r.sub(r.mul(pa[i], l2), r.mul(ba[i], y)).narrow(k.l2 * v.0[i]));
        let l4 = k.l2.sqr();
        let x2 = r.add(r.add(r.sqr(across[0]), r.sqr(across[1])), r.sqr(across[2])).narrow(l4 * w2);
        let y2 = r.mul(r.sqr(y), l2);
        let z2 = r.mul(r.sqr(z), l2);
        let kk = r.mul(kap, x2);
        // The sculpt compares `sign(q) a2 q2` with `kk`: within `e_L + e_K` of their exact
        // difference, `l⁶` times the exact test. Where `q`'s computed sign may differ from its
        // exact one, `|q| ≤ e_q`, and the product is at most `a2 l2 e_q²` either way.
        let tau = |q: Fe, q2: Fe| -> f64 {
            let prod = r.mul(a2, q2);
            let mut e = up_add(prod.e, kk.e);
            if q.x.lo() <= q.e && q.x.hi() >= -q.e {
                e = up_add(e, up_mul(2.0, up_mul(up_mul(k.a2.hi().max(0.0), k.l2.hi()), up_mul(q.e, q.e))));
            }
            safe(e / k.l6.lo())
        };
        let (tau_b, tau_a) = (tau(z, z2), tau(y, y2));
        let b_may = test_b.hi() >= -tau_b;
        let not_b_may = test_b.lo() <= tau_b;
        let a_may = not_b_may && test_a.lo() <= tau_a;
        let side_may = not_b_may && test_a.hi() >= -tau_a;
        let end = |q2: Fe, m: P3, rad: f64| -> Iv {
            let d = x.sub_point(m).sqr_len();
            let sum = r.add(x2, q2).narrow(l4 * d);
            let value = r.sub(r.mul(r.sqrt(sum), il2), Fe::exact(Iv::point(rad)));
            widen(d.sqrt().unwrap_or(Iv::ZERO) - Iv::point(rad), value.e)
        };
        let mut s: Option<Iv> = None;
        let mut hull = |i: Iv| s = Some(s.map_or(i, |p: Iv| p.hull(i)));
        if b_may {
            hull(end(z2, self.b, self.rb));
        }
        if a_may {
            hull(end(y2, self.a, self.ra));
        }
        if side_may {
            let inner = r.mul(r.mul(x2, a2), il2).narrow(l4 * k.c2 * w2);
            let root = r.sqrt(inner);
            let value = r.sub(r.mul(r.add(root, r.mul(y, rrk)), il2), Fe::exact(Iv::point(self.ra)));
            hull(widen(side_value(), value.e));
        }
        s.unwrap_or(Iv::ENTIRE)
    }
}

/// A field's value and gradient at a point, which formula gave them (a cone's [`Case`] as a
/// number, a join's two children's as `4 × first + second`), and the distance from the point to
/// the nearest cone's axis or ball middle it used (where the gradient is undefined).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Punctum {
    pub value: f64,
    pub grad: P3,
    pub case: u32,
    pub axis: f64,
}

/// A value interval and a gradient box over a box of points (the exact field's), and the
/// interval holding the sculpt's `f32` value at every `f32` point of the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over {
    pub value: Iv,
    pub grad: Iv3,
    pub sculpt: Iv,
}

/// A rigid placement: a point `p` of the world is `q (p − at)` in the child's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub at: P3,
    /// Degrees about X, then Y, then Z (the sculpt's `rotate`).
    pub turn_deg: P3,
    /// World to local: the sculpt's own matrix (`Affine::rotate_euler_deg(turn).cols`, its
    /// `f32` entries taken exactly).
    q: [P3; 3],
}

impl Placement {
    /// A move to `at` and a turn by `turn_deg`, both rounded to `f32` (the sculpt's numbers).
    pub fn new(at: P3, turn_deg: P3) -> Placement {
        let (at, turn_deg) = (at.map(f32x), turn_deg.map(f32x));
        let r = crate::math3::Affine::rotate_euler_deg(turn_deg);
        Placement { at, turn_deg, q: r.cols.map(|c| c.map(f64::from)) }
    }

    fn local(&self, p: P3) -> P3 {
        let d = sub(p, self.at);
        [dot(self.q[0], d), dot(self.q[1], d), dot(self.q[2], d)]
    }

    fn world_grad(&self, g: P3) -> P3 {
        std::array::from_fn(|j| self.q[0][j] * g[0] + self.q[1][j] * g[1] + self.q[2][j] * g[2])
    }
}

/// A node of the proved family.
#[derive(Clone, Debug, PartialEq)]
pub enum Certum {
    Cone(Box<Cone>),
    /// The sculpt's polynomial smooth union of two children, of raw width `k ≥ 0` (`k = 0`:
    /// the plain lesser). The width is taken as the `f32` the sculpt holds (`k as f32`).
    Join(Box<Certum>, Box<Certum>, f64),
    Placed(Placement, Box<Certum>),
}

/// The join's value at a point (the sculpt's `smin`, in `f64`).
pub fn smin(a: f64, b: f64, k: f64) -> f64 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// The share of the first child in the join's gradient: `clamp(½ + (b − a)/(2k), 0, 1)`
/// (DISTANCE_FIELDS.md 5.2: `1 − h/2` where `a < b`, `h/2` where `a > b`).
pub fn share(a: f64, b: f64, k: f64) -> f64 {
    if k <= 0.0 {
        return if a <= b { 1.0 } else { 0.0 };
    }
    (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0)
}

/// [`smin`] over intervals of its two arguments, evaluated with interval arithmetic.
fn smin_iv(a: Iv, b: Iv, k: f64) -> Iv {
    if k <= 0.0 {
        return a.min(b);
    }
    let kk = Iv::point(k);
    let h = ((kk - (a - b).abs()).max(Iv::ZERO)) / kk;
    a.min(b) - h.sqr() * kk * Iv::point(0.25)
}

/// The join's range from its arguments' ranges: at their low ends and at their high ends (it
/// rises with each).
fn smin_range(a: Iv, b: Iv, k: f64) -> Iv {
    let lo = smin_iv(Iv::point(a.lo()), Iv::point(b.lo()), k).lo();
    let hi = smin_iv(Iv::point(a.hi()), Iv::point(b.hi()), k).hi();
    Iv::new(lo, hi).unwrap_or(Iv::ENTIRE)
}

/// The sculpt's `smin` of two computed values in `a` and `b`: the exact join of them, within
/// its own rounding.
fn smin_sculpt(a: Iv, b: Iv, k: f64, r: Round) -> Iv {
    let range = smin_range(a, b, k);
    if k <= 0.0 || r.none() {
        return range;
    }
    let (fa, fb, fk) = (Fe::exact(a), Fe::exact(b), Fe::exact(Iv::point(k)));
    let d = r.sub(fa, fb);
    let ad = Fe { x: d.x.abs(), e: d.e };
    let km = r.sub(fk, ad);
    let hp = Fe { x: km.x.max(Iv::ZERO), e: km.e };
    let h = r.div_const(hp, k);
    let hk = r.mul(r.sqr(h), fk);
    // `× 0.25` is exact but in the subnormal range.
    let dip = Fe { x: hk.x * Iv::point(0.25), e: up_add(up_mul(hk.e, 0.25), r.tiny) };
    let res = r.sub(Fe::exact(a.min(b)), dip);
    widen(range, res.e)
}

/// The join over a box from its children's: the value from their low ends and their high ends
/// (the join rises with each), the gradient as the children's mixed by the share's range and
/// held to their hull (a mix of two vectors lies between them, component by component), the
/// sculpt's value through the sculpt's own `smin`. `k` is taken as the `f32` the sculpt holds.
pub fn join_over(a: Over, b: Over, k: f64) -> Over {
    join_with(a, b, f32x(k), Round::F32)
}

fn join_with(a: Over, b: Over, k: f64, r: Round) -> Over {
    let value = smin_range(a.value, b.value, k);
    let w = if k <= 0.0 {
        let d = b.value - a.value;
        if d.lo() > 0.0 {
            Iv::ONE
        } else if d.hi() < 0.0 {
            Iv::ZERO
        } else {
            Iv::new(0.0, 1.0).unwrap_or(Iv::ENTIRE)
        }
    } else {
        (Iv::point(0.5) + Iv::point(0.5) * (b.value - a.value) / Iv::point(k)).clamp(0.0, 1.0)
    };
    // Two sound forms of one mix (`w a + (1 − w) b` and `b + w (a − b)`), each loose in its
    // own way; their meet and the hull of the two children hold it.
    let mix = a.grad.times(w) + b.grad.times(Iv::ONE - w);
    let diff = Iv3(std::array::from_fn(|i| a.grad.0[i] - b.grad.0[i]));
    let lean = b.grad + diff.times(w);
    let sculpt = if r.none() { value } else { smin_sculpt(a.sculpt, b.sculpt, k, r) };
    Over { value, grad: mix.narrow(lean).narrow(a.grad.hull(b.grad)), sculpt }
}

impl Certum {
    /// A join, its width rounded to `f32` (the sculpt's).
    pub fn join(a: Certum, b: Certum, k: f64) -> Certum {
        Certum::Join(Box::new(a), Box::new(b), f32x(k.max(0.0)))
    }

    /// Value and gradient at a point.
    pub fn at(&self, p: P3) -> Punctum {
        match self {
            Certum::Cone(c) => c.at(p),
            Certum::Join(a, b, k) => {
                let (x, y, k) = (a.at(p), b.at(p), f32x(*k));
                let w = share(x.value, y.value, k);
                Punctum {
                    value: smin(x.value, y.value, k),
                    grad: std::array::from_fn(|i| w * x.grad[i] + (1.0 - w) * y.grad[i]),
                    case: x.case * 4 + y.case,
                    axis: x.axis.min(y.axis),
                }
            }
            Certum::Placed(m, kid) => {
                let r = kid.at(m.local(p));
                Punctum { grad: m.world_grad(r.grad), ..r }
            }
        }
    }

    /// Value interval, gradient box and the sculpt's interval over the box `x` (the module's
    /// "What is proved").
    pub fn over(&self, x: Iv3) -> Over {
        self.over_with(x, Round::F32)
    }

    fn over_with(&self, x: Iv3, r: Round) -> Over {
        match self {
            Certum::Cone(c) => c.over_with(x, r).0,
            Certum::Join(a, b, k) => join_with(a.over_with(x, r), b.over_with(x, r), f32x(*k), r),
            Certum::Placed(m, kid) => {
                // The sculpt's local point: `dot(row, p − at)` in f32, each row the matrix's
                // (exact f32 entries); the child is asked over the local box widened by how far
                // that point may be from the exact one, which holds both.
                let d: [Fe; 3] = std::array::from_fn(|i| r.sub(Fe::exact(x.0[i]), Fe::exact(Iv::point(m.at[i]))));
                let local = Iv3(std::array::from_fn(|j| {
                    let row = m.q[j].map(|v| Fe::exact(Iv::point(v)));
                    let q = r.add(r.add(r.mul(row[0], d[0]), r.mul(row[1], d[1])), r.mul(row[2], d[2]));
                    if r.none() {
                        q.x
                    } else {
                        q.held()
                    }
                }));
                let o = kid.over_with(local, r);
                let g = o.grad;
                let grad = Iv3(std::array::from_fn(|j| g.dot_point([m.q[0][j], m.q[1][j], m.q[2][j]])));
                Over { value: o.value, grad, sculpt: o.sculpt }
            }
        }
    }

    /// The same field as a sculpt tree (`f32`: the sculpt's own numbers).
    pub fn sdf(&self) -> SdfNode {
        let f = |p: P3| p.map(|x| x as f32);
        match self {
            Certum::Cone(c) => SdfNode { kind: Kind::Prim(Prim::RoundCone { a: f(c.a), b: f(c.b), ra: c.ra as f32, rb: c.rb as f32 }), m: Modifiers::default() },
            Certum::Join(a, b, k) => SdfNode { kind: Kind::Group { op: Combine::Union, kids: vec![a.sdf(), b.sdf()], smooth: *k as f32 }, m: Modifiers::default() },
            Certum::Placed(m, kid) => SdfNode {
                kind: Kind::Group { op: Combine::Union, kids: vec![kid.sdf()], smooth: 0.0 },
                m: Modifiers { at: f(m.at), rotate: f(m.turn_deg), ..Modifiers::default() },
            },
        }
    }
}

/// A limb: one to [`MOST_LINKS`] round cones joined in order with one width, as the sculpt joins
/// a group's children (`((l₀ ⊕ l₁) ⊕ l₂) ⊕ l₃`).
#[derive(Clone, Debug, PartialEq)]
pub struct Limb {
    pub links: Vec<Cone>,
    /// The joins' raw width (the sculpt's `smooth`), an `f32`.
    pub k: f64,
}

impl Limb {
    /// A limb of `links`, joined with width `k` (rounded to `f32`; below zero taken as zero).
    pub fn new(links: Vec<Cone>, k: f64) -> Result<Limb, CertaError> {
        if links.is_empty() || links.len() > MOST_LINKS {
            return Err(CertaError { code: "links", asked: links.len() as u64, most: MOST_LINKS as u64 });
        }
        Ok(Limb { links, k: f32x(if k.is_finite() { k.max(0.0) } else { 0.0 }) })
    }

    /// The test limb, bent at the elbow by `angle_deg` (0 straight; 150 folded tight) in the
    /// XY plane: shoulder at the origin (radius 0.05 m), elbow 0.3 m along X (0.04 m), wrist
    /// 0.27 m on from the elbow (0.03 m); joined with `k` = 0.03 m (a dip of at most 7.5 mm).
    pub fn bent(angle_deg: f64) -> Limb {
        let (s, c) = crate::dmath::sin_cos_deg(angle_deg);
        let elbow = [0.3, 0.0, 0.0];
        let wrist = [elbow[0] + 0.27 * c, 0.27 * s, 0.0];
        Limb { links: vec![Cone::new([0.0; 3], elbow, 0.05, 0.04), Cone::new(elbow, wrist, 0.04, 0.03)], k: f32x(0.03) }
    }

    /// The limb as a node: its links joined in order.
    pub fn certum(&self) -> Certum {
        let mut it = self.links.iter().map(|c| Certum::Cone(Box::new(c.clone())));
        let first = it.next().unwrap_or_else(|| Certum::Cone(Box::new(Cone::new([0.0; 3], [0.0; 3], 0.0, 0.0))));
        it.fold(first, |acc, c| Certum::Join(Box::new(acc), Box::new(c), self.k))
    }

    /// A box holding the limb: every link's balls, widened by the joins' greatest dip (`k/4`
    /// each: the links are exact outside, so each join thickens them by at most that, 5.4).
    pub fn bounds(&self) -> (P3, P3) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let grow = self.k * 0.25 * self.links.len().saturating_sub(1) as f64;
        for c in &self.links {
            for (m, r) in [(c.a, c.ra), (c.b, c.rb)] {
                for i in 0..3 {
                    lo[i] = lo[i].min(m[i] - r - grow);
                    hi[i] = hi[i].max(m[i] + r + grow);
                }
            }
        }
        (lo, hi)
    }
}

/// The limb over a box: each link's, the joined field's, whether any join may blend there, and
/// which links may share in the joined gradient (bit `i` for link `i`).
#[derive(Clone, Copy, Debug)]
struct LimbOver {
    links: [Over; MOST_LINKS],
    n: usize,
    joined: Over,
    blend: bool,
    live: u8,
}

fn limb_over(limb: &Limb, x: Iv3, r: Round) -> LimbOver {
    let none = Over { value: Iv::ENTIRE, grad: Iv3([Iv::UNIT; 3]), sculpt: Iv::ENTIRE };
    let mut links = [none; MOST_LINKS];
    let n = limb.links.len().min(MOST_LINKS);
    for (slot, c) in links.iter_mut().zip(&limb.links) {
        *slot = c.over_with(x, r).0;
    }
    let k = limb.k;
    let (mut acc, mut live, mut blend) = (links[0], 1u8, false);
    for (i, b) in links.iter().enumerate().take(n).skip(1) {
        let d = b.value - acc.value;
        // A child gets no share where the other is past the join's reach below it all over the
        // box; the join blends where the two may be within its reach (for k = 0: where their
        // difference may change sign: a crease of both).
        let (acc_out, b_out, mix) = if k > 0.0 { (d.hi() <= -k, d.lo() >= k, d.lo() < k && d.hi() > -k) } else { (d.hi() < 0.0, d.lo() > 0.0, d.lo() <= 0.0 && d.hi() >= 0.0) };
        blend |= mix;
        live = (if acc_out { 0 } else { live }) | (if b_out { 0 } else { 1 << i });
        acc = join_with(acc, *b, k, r);
    }
    LimbOver { links, n, joined: acc, blend, live }
}

/// Whether any two gradients of the box make an angle under `acos(cos_bound)`, none zero
/// (`cos_bound ≥ 0`; the module's pairwise test).
pub fn sheet(g: Iv3, cos_bound: f64) -> bool {
    let dot = g.dot(g);
    let most = g.sqr_len().hi();
    dot.lo() > 0.0 && dot.lo() > (Iv::point(cos_bound) * Iv::point(most)).hi()
}

/// Whether every gradient of the box has a positive component along `n` (the module's
/// fixed-direction test).
pub fn fixed_sheet(g: Iv3, n: P3) -> bool {
    g.dot_point(n).lo() > 0.0
}

/// Which sheet test a box is asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SheetTest {
    /// Any two gradients within `acos` of this cosine of each other ([`sheet`]).
    Pairwise(f64),
    /// Every gradient positive along the gradient at the box's centre ([`fixed_sheet`]).
    Fixed,
}

/// The middle of a gradient's enclosure, normalised (a fixed direction; `None` for zero).
fn unit_mid(g: Iv3) -> Option<P3> {
    let m = g.0.map(Iv::mid);
    let l = dot(m, m).sqrt();
    (l > 0.0 && l.is_finite()).then(|| m.map(|v| v / l))
}

fn passes(g: Iv3, test: SheetTest, n: Option<P3>) -> bool {
    match test {
        SheetTest::Pairwise(c) => sheet(g, c),
        SheetTest::Fixed => n.is_some_and(|n| fixed_sheet(g, n)),
    }
}

/// One link's state in a box the whole limb does not prove.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Link {
    /// Its value is above zero all over the box: its surface is not in it.
    Absent,
    /// Its own field passes the sheet test in the box.
    OneSheet,
    /// Neither.
    Fails,
}

/// What a box is, for the limb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// The exact value and the sculpt's are above zero all over the box: no surface.
    Empty,
    /// Both below zero all over: no surface.
    Solid,
    /// The exact value may be zero and the whole field passes the **pairwise** test: one sheet,
    /// proved, every two of its normals within the stated angle of each other.
    OneSheet,
    /// The whole field fails the sheet test, each link alone is absent or passes it, and
    /// `sheets` links' surfaces may be in the box (at least one); `blend`: whether a join may
    /// be blending there (two links' values within `k` of each other; for `k = 0`, their
    /// difference may change sign). Where none may, the field is one link's all over the box
    /// (each join's two sides keep their order over a connected box), so whatever surface is
    /// there is that link's proved sheet. Where one may, **nothing is proved of the blended
    /// surface**: only that the links' own are single sheets.
    TwoParts { sheets: u8, blend: bool },
    /// Nothing above holds.
    Unproved,
    /// The exact value is clear of zero over the box and the sculpt's may not be: the exact
    /// field has no surface here, the sculpt's `f32` field may.
    Skin,
    /// Every link is absent, the join may be zero (its own web between links), and the web test
    /// proves that surface a graph along a fixed direction (possibly in pieces, as
    /// [`Class::Graph`]).
    Web,
    /// The exact value may be zero and the whole field passes the **fixed-direction** test: the
    /// surface in the box is a graph along one fixed direction, **not necessarily one piece**,
    /// with no bound on how far its normals spread (the module's "The fixed-direction test").
    Graph,
}

/// The number of classes ([`Class::index`]).
pub const CLASSES: usize = 8;

impl Class {
    /// An index for tallies: Empty, Solid, OneSheet, TwoParts, Unproved, Skin, Web, Graph.
    pub fn index(self) -> usize {
        match self {
            Class::Empty => 0,
            Class::Solid => 1,
            Class::OneSheet => 2,
            Class::TwoParts { .. } => 3,
            Class::Unproved => 4,
            Class::Skin => 5,
            Class::Web => 6,
            Class::Graph => 7,
        }
    }

    /// Whether the box's surface (if any) is proved one sheet with bounded normals: `OneSheet`
    /// (the pairwise test) alone.
    pub fn proved_sheet(self) -> bool {
        self == Class::OneSheet
    }

    /// Whether the box's surface (if any) is proved a graph along one direction, possibly in
    /// pieces: `OneSheet`, `Graph` or `Web`.
    pub fn proved_graph(self) -> bool {
        matches!(self, Class::OneSheet | Class::Graph | Class::Web)
    }
}

/// Classifies a box for the limb with the pairwise test at `cos_bound` (one evaluation of the
/// limb over the box).
pub fn classify(limb: &Limb, x: Iv3, cos_bound: f64) -> Class {
    judge(limb, x, SheetTest::Pairwise(cos_bound), false, Round::F32, &mut || true).unwrap_or(Class::Unproved)
}

/// Classifies a box for the limb with either test, and the web test where every link is absent
/// when `web` (an evaluation over the box, and one at its centre where a test needs it).
pub fn classify_with(limb: &Limb, x: Iv3, test: SheetTest, web: bool) -> Class {
    judge(limb, x, test, web, Round::F32, &mut || true).unwrap_or(Class::Unproved)
}

/// The sculpt's value over a box for the limb ([`Over::sculpt`] of its joined field).
fn limb_sculpt(limb: &Limb, x: Iv3) -> Iv {
    let mut it = limb.links.iter().map(|c| c.sculpt_only(x));
    let first = it.next().unwrap_or(Iv::ENTIRE);
    it.fold(first, |acc, b| smin_sculpt(acc, b, limb.k, Round::F32))
}

/// Judges a box (the module's "The classifier"): the exact field first, and the sculpt's value
/// only where the exact one is clear of zero (the one place it is asked); `r` the sculpt's
/// rounding (`Round::NONE` only in the tests: the sculpt's value taken as the exact one).
fn judge(limb: &Limb, x: Iv3, test: SheetTest, web: bool, r: Round, charge: &mut dyn FnMut() -> bool) -> Option<Class> {
    judge_live(limb, x, test, web, r, charge).map(|(c, _)| c)
}

/// [`judge`], and which links may share in the joined gradient over the box (bit `i` for link
/// `i`: the links that are not past a join's reach above the rest all over it).
pub(crate) fn judge_live(limb: &Limb, x: Iv3, test: SheetTest, web: bool, r: Round, charge: &mut dyn FnMut() -> bool) -> Option<(Class, u8)> {
    judge_grad(limb, x, test, web, r, charge).map(|(c, live, _)| (c, live))
}

/// [`judge_live`], and the joined field's gradient box over `x` (the exact field's).
pub(crate) fn judge_grad(limb: &Limb, x: Iv3, test: SheetTest, web: bool, r: Round, charge: &mut dyn FnMut() -> bool) -> Option<(Class, u8, Iv3)> {
    let o = limb_over(limb, x, Round::NONE);
    let live = o.live;
    judge_over(limb, x, &o, test, web, r, charge).map(|c| (c, live, o.joined.grad))
}

fn judge_over(limb: &Limb, x: Iv3, o: &LimbOver, test: SheetTest, web: bool, r: Round, charge: &mut dyn FnMut() -> bool) -> Option<Class> {
    let v = o.joined.value;
    if v.lo() > 0.0 || v.hi() < 0.0 {
        let s = if r.none() { v } else { limb_sculpt(limb, x) };
        return Some(match (v.lo() > 0.0, s.lo() > 0.0, s.hi() < 0.0) {
            (true, true, _) => Class::Empty,
            (false, _, true) => Class::Solid,
            _ => Class::Skin,
        });
    }
    let needs_centre = test == SheetTest::Fixed;
    let centre = if needs_centre {
        if !charge() {
            return None;
        }
        Some(limb_over(limb, Iv3::point(x.0.map(Iv::mid)), Round::NONE))
    } else {
        None
    };
    if passes(o.joined.grad, test, centre.and_then(|c| unit_mid(c.joined.grad))) {
        return Some(if test == SheetTest::Fixed { Class::Graph } else { Class::OneSheet });
    }
    let mut states = [Link::Absent; MOST_LINKS];
    for i in 0..o.n {
        let l = o.links[i];
        states[i] = if l.value.lo() > 0.0 {
            Link::Absent
        } else if passes(l.grad, test, centre.and_then(|c| unit_mid(c.links[i].grad))) {
            Link::OneSheet
        } else {
            Link::Fails
        };
    }
    let states = &states[..o.n];
    if states.contains(&Link::Fails) {
        return Some(Class::Unproved);
    }
    if states.iter().all(|s| *s == Link::Absent) {
        if !web {
            return Some(Class::Unproved);
        }
        let c = match centre {
            Some(c) => c,
            None => {
                if !charge() {
                    return None;
                }
                limb_over(limb, Iv3::point(x.0.map(Iv::mid)), Round::NONE)
            }
        };
        let live = |i: usize| o.live & (1 << i) != 0;
        let mut sum = [0.0; 3];
        for i in (0..o.n).filter(|i| live(*i)) {
            if let Some(g) = unit_mid(c.links[i].grad) {
                sum = [sum[0] + g[0], sum[1] + g[1], sum[2] + g[2]];
            }
        }
        let n = unit_mid(Iv3::point(sum));
        let proved = n.is_some_and(|n| (0..o.n).filter(|i| live(*i)).all(|i| fixed_sheet(o.links[i].grad, n)));
        return Some(if proved { Class::Web } else { Class::Unproved });
    }
    let sheets = states.iter().filter(|s| **s == Link::OneSheet).count() as u8;
    Some(Class::TwoParts { sheets, blend: o.blend })
}

/// How [`descend`] goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Descent {
    /// The root cube's least corner and side.
    pub root_lo: P3,
    pub root_side: f64,
    /// `OneSheet`, `Graph` and `Web` cells are split while shallower than this depth (the target cell
    /// is `root_side / 2^target_depth`).
    pub target_depth: u32,
    /// `TwoParts`, `Unproved` and `Skin` cells are split while shallower than this (at most
    /// [`MOST_DEPTH`]).
    pub floor_depth: u32,
    pub test: SheetTest,
    /// Whether the web test is asked of a box where every link is absent.
    pub web: bool,
    /// The most evaluations (over a box and at a point, together).
    pub max_evaluations: u64,
    /// The most floor cells listed (all are counted).
    pub max_listed: usize,
}

impl Descent {
    /// The descent that matches the mesher at `resolution` on `bounds`: the mesher's cell is
    /// the bounds' longest side over the resolution; the root is the cube of `2^d` such cells
    /// (`2^d` the least power of two at or above the resolution) about the bounds' middle, so
    /// the cells at depth `d` are the mesher's cell exactly (in size: the mesher's grid starts
    /// elsewhere). The floor is two depths below. Refused past [`MOST_RESOLUTION`].
    pub fn matching(bounds: (P3, P3), resolution: u32) -> Result<Descent, CertaError> {
        if resolution == 0 || resolution > MOST_RESOLUTION {
            return Err(CertaError { code: "resolution", asked: u64::from(resolution), most: u64::from(MOST_RESOLUTION) });
        }
        let (lo, hi) = bounds;
        let longest = (0..3).map(|i| hi[i] - lo[i]).fold(0.0f64, f64::max);
        let cell = longest / f64::from(resolution);
        let depth = 32 - (resolution - 1).leading_zeros();
        let side = cell * (1u64 << depth) as f64;
        let root_lo = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5 - side * 0.5);
        Ok(Descent { root_lo, root_side: side, target_depth: depth, floor_depth: depth + 2, test: SheetTest::Pairwise(0.5), web: false, max_evaluations: 4_000_000, max_listed: 4096 })
    }

    /// The side of a cell at `depth`.
    pub fn cell(&self, depth: u32) -> f64 {
        self.root_side / (1u64 << depth.min(63)) as f64
    }
}

/// A cell left `TwoParts`, `Unproved` or `Skin` at the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloorCell {
    pub centre: P3,
    pub depth: u32,
    pub class: Class,
}

/// What a descent found.
#[derive(Clone, Debug, PartialEq)]
pub struct Tally {
    /// Cells classified at each depth, by [`Class::index`].
    pub by_depth: Vec<[u64; CLASSES]>,
    /// Cells not split (leaves) at each depth, by class.
    pub leaves_by_depth: Vec<[u64; CLASSES]>,
    /// The floor's `TwoParts`, `Unproved` and `Skin` cells (the first [`Descent::max_listed`]).
    pub floor: Vec<FloorCell>,
    /// How many of each there are at the floor: `TwoParts`, `Unproved`, `Skin`.
    pub floor_count: [u64; 3],
    /// `TwoParts` cells at the floor where two links' surfaces or more may be.
    pub floor_many_sheets: u64,
    /// Evaluations of the limb over a box, and at a box's centre, each charged before it ran.
    pub evaluations: u64,
    pub points: u64,
    /// False when the cap stopped the descent.
    pub complete: bool,
}

/// Descends an octree from the root cube (module doc, "The work"). Refused when the floor is
/// deeper than [`MOST_DEPTH`] or the target below the floor.
pub fn descend(limb: &Limb, d: &Descent) -> Result<Tally, CertaError> {
    if d.floor_depth > MOST_DEPTH {
        return Err(CertaError { code: "floor_depth", asked: u64::from(d.floor_depth), most: u64::from(MOST_DEPTH) });
    }
    if d.target_depth > d.floor_depth {
        return Err(CertaError { code: "target_depth", asked: u64::from(d.target_depth), most: u64::from(d.floor_depth) });
    }
    if !(d.root_side > 0.0 && d.root_side.is_finite() && d.root_lo.iter().all(|v| v.is_finite())) {
        return Err(CertaError { code: "root", asked: 0, most: 0 });
    }
    let n = d.floor_depth as usize + 1;
    let mut t = Tally { by_depth: vec![[0; CLASSES]; n], leaves_by_depth: vec![[0; CLASSES]; n], floor: Vec::new(), floor_count: [0; 3], floor_many_sheets: 0, evaluations: 0, points: 0, complete: true };
    visit(limb, d, d.root_lo, d.root_side, 0, &mut t);
    Ok(t)
}

fn visit(limb: &Limb, d: &Descent, lo: P3, side: f64, depth: u32, t: &mut Tally) {
    if !t.complete {
        return;
    }
    if t.evaluations + t.points >= d.max_evaluations {
        t.complete = false;
        return;
    }
    t.evaluations += 1;
    let hi = [lo[0] + side, lo[1] + side, lo[2] + side];
    let x = Iv3::new(lo, hi).unwrap_or(Iv3([Iv::ENTIRE; 3]));
    let cap = d.max_evaluations;
    let (ev, pts) = (t.evaluations, &mut t.points);
    let mut charge = || {
        if ev + *pts >= cap {
            return false;
        }
        *pts += 1;
        true
    };
    let Some(class) = judge(limb, x, d.test, d.web, Round::F32, &mut charge) else {
        t.complete = false;
        return;
    };
    t.by_depth[depth as usize][class.index()] += 1;
    let split = match class {
        Class::Empty | Class::Solid => false,
        Class::OneSheet | Class::Graph | Class::Web => depth < d.target_depth,
        Class::TwoParts { .. } | Class::Unproved | Class::Skin => depth < d.floor_depth,
    };
    if !split {
        t.leaves_by_depth[depth as usize][class.index()] += 1;
        if depth == d.floor_depth && matches!(class, Class::TwoParts { .. } | Class::Unproved | Class::Skin) {
            let which = match class {
                Class::TwoParts { .. } => 0,
                Class::Unproved => 1,
                _ => 2,
            };
            t.floor_count[which] += 1;
            if let Class::TwoParts { sheets: 2.., .. } = class {
                t.floor_many_sheets += 1;
            }
            if t.floor.len() < d.max_listed {
                let half = side * 0.5;
                t.floor.push(FloorCell { centre: [lo[0] + half, lo[1] + half, lo[2] + half], depth, class });
            }
        }
        return;
    }
    let half = side * 0.5;
    for child in 0..8u32 {
        let o = [child & 1, (child >> 1) & 1, (child >> 2) & 1].map(|b| f64::from(b) * half);
        visit(limb, d, [lo[0] + o[0], lo[1] + o[1], lo[2] + o[2]], half, depth + 1, t);
    }
}

/// How loose the ranges are at one box size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tightness {
    pub side: f64,
    pub boxes: u32,
    /// The value interval's width over the spread of the sampled values (at least the true
    /// ratio: the sampled spread is at most the true one), mean and worst.
    pub value_mean: f64,
    pub value_worst: f64,
    /// The same for each gradient component, over boxes and components whose sampled spread is
    /// above 1e-9.
    pub grad_mean: f64,
    pub grad_worst: f64,
    /// Each gradient component's width less its sampled spread (unitless; a unit vector's
    /// component spans at most 2), mean and worst over boxes and components: the ratio above is
    /// large wherever the true spread is near nothing, this says by how much it is loose.
    pub grad_excess_mean: f64,
    pub grad_excess_worst: f64,
    /// Boxes in which the limb's value interval holds zero (the surface may be in them).
    pub surface_boxes: u32,
}

/// Measures [`Tightness`] for boxes of side `side` whose middles are near the limb's surface:
/// `boxes` boxes, each sampled on a grid of `per_axis³` points. Seeded; no time is read.
pub fn tightness(limb: &Limb, side: f64, boxes: u32, per_axis: u32, seed: u64) -> Tightness {
    let f = limb.certum();
    let (lo, hi) = limb.bounds();
    let mut s = seed;
    let mut next = move || {
        s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = s;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / 9_007_199_254_740_992.0
    };
    let (mut vsum, mut vworst, mut gsum, mut gworst, mut gn, mut surface) = (0.0, 0.0f64, 0.0, 0.0f64, 0u32, 0u32);
    let (mut xsum, mut xworst) = (0.0, 0.0f64);
    for _ in 0..boxes {
        // A point near the surface: a random point pulled onto it by a few steps of the field.
        let mut p: P3 = std::array::from_fn(|i| lo[i] + (hi[i] - lo[i]) * next());
        for _ in 0..8 {
            let r = f.at(p);
            p = std::array::from_fn(|i| p[i] - r.value * r.grad[i]);
        }
        let c: P3 = std::array::from_fn(|i| p[i] + (next() - 0.5) * side);
        let x = Iv3::new(c.map(|v| v - side * 0.5), c.map(|v| v + side * 0.5)).unwrap_or(Iv3([Iv::ENTIRE; 3]));
        let o = f.over(x);
        if o.value.contains_zero() {
            surface += 1;
        }
        let mut vmin = f64::INFINITY;
        let mut vmax = f64::NEG_INFINITY;
        let mut gmin = [f64::INFINITY; 3];
        let mut gmax = [f64::NEG_INFINITY; 3];
        let m = per_axis.max(2);
        for i in 0..m * m * m {
            let ijk = [i % m, (i / m) % m, i / (m * m)];
            let q: P3 = std::array::from_fn(|k| x.0[k].lo() + (x.0[k].hi() - x.0[k].lo()) * f64::from(ijk[k]) / f64::from(m - 1));
            let r = f.at(q);
            vmin = vmin.min(r.value);
            vmax = vmax.max(r.value);
            for k in 0..3 {
                gmin[k] = gmin[k].min(r.grad[k]);
                gmax[k] = gmax[k].max(r.grad[k]);
            }
        }
        let ratio = o.value.width() / (vmax - vmin).max(1e-300);
        vsum += ratio;
        vworst = vworst.max(ratio);
        for k in 0..3 {
            let spread = gmax[k] - gmin[k];
            let excess = o.grad.0[k].width() - spread;
            xsum += excess;
            xworst = xworst.max(excess);
            if spread > 1e-9 {
                let r = o.grad.0[k].width() / spread;
                gsum += r;
                gworst = gworst.max(r);
                gn += 1;
            }
        }
    }
    Tightness {
        side,
        boxes,
        value_mean: vsum / f64::from(boxes.max(1)),
        value_worst: vworst,
        grad_mean: gsum / f64::from(gn.max(1)),
        grad_worst: gworst,
        grad_excess_mean: xsum / f64::from(3 * boxes.max(1)),
        grad_excess_worst: xworst,
        surface_boxes: surface,
    }
}

#[cfg(test)]
pub(crate) mod tests;
