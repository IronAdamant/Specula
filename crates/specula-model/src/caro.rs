//! Flesh on a skeleton as one field (`caro`, flesh): the base surface of a person or a
//! creature ([FABRICA.md], step 3), as a field that is **1-Lipschitz by construction** and
//! whose cull is **exact**. The statements and their proofs are in
//! `docs/design/DISTANCE_FIELDS.md`, section 7; this module is what they are about.
//!
//! - **A bone** ([`Bone`]) is a segment with sections along it (`[t, half breadth, half
//!   depth]`, `t` a share of its length, as the sculpt's `column` takes) and one squareness
//!   `p` (2 an ellipse, up to 12 a rounded box). Its field ([`Flesh::part_field`]) is
//!   `max(ψ / L, c)`: `ψ = m (min(n, 2) − 1)`, `n` the gauge of the section at the nearest
//!   station along the bone (with a cap of length `m` past each end), `m` the section's least
//!   half size, `L = √(1 + (g + 2k)²)` from how fast the sizes and the proportions change
//!   (7.1, 7.3), and `c` the distance to its axis less the largest half size it reaches. It is
//!   a bound of its flesh on both sides; its zero set is exactly the sections and the caps.
//! - **A swell** ([`Swell`]) is an ellipsoid in a bone's frame (7.4).
//! - **The body** ([`Flesh`]) joins its parts' values by a join of any number of values that
//!   does not depend on their order (7.9: for two values the quadratic join of width `smooth`),
//!   and holds the result at most `keep` (7.5). [`Flesh::value`] joins only the parts whose
//!   capsule, widened by [`Flesh::reach`] (`keep + 3 smooth / 2`, and a little for rounding),
//!   holds the point, and is the same number as [`Flesh::whole`], which joins them all (7.6,
//!   7.9).
//!
//! - **A joint** ([`Joint`], found by [`joints_of`]) is two bones meeting end to end; with
//!   [`Flesh::jointed`] the join's width falls from `smooth` to nothing as the two run straight
//!   on, near the joint only, changing by at most [`WIDTH_SLOPE`] a metre, and the joined value
//!   is divided by `1 + WIDTH_SLOPE / 2` so that it stays 1-Lipschitz (7.8, 7.9): no ring at a
//!   spine's or a tail's joints, the body's width at a bend.
//!
//! The sculpt's `body` node ([`crate::sdf::Prim::Body`]) asks [`Flesh::value_among`] with the
//! list a block got from [`Flesh::meets`], and [`Flesh::range`] over a ball.
//!
//! **In `f32`, and what each allowance covers** (7.6, "In `f32`"). With `u = 2⁻²⁴` the unit
//! roundoff and `W` = [`Flesh::scale`], every value is within [`Flesh::slack`]
//! `σ(x) = 2⁻¹⁴ (|x|₁ + W)` of the exact field of the numbers this module stores. Counted:
//! - *the point in the part's frame* ([`Part::local`]): three differences (`u |d|₁`), three
//!   dot products of three terms (`3 u` of each), and a frame that is a turn only to within a
//!   few `u` of each component (it is made in `f64` and rounded): the point is evaluated as if
//!   moved by at most `12 u |d|`, `|d| ≤ |x|₁ + |a|₁`, and the exact field moves by no more;
//! - *the profile*: the share `f` along a piece (two roundings) and the cubic (eight products
//!   and sums of numbers at most six times the piece's greatest size): about `50 u` of the
//!   greatest size for `A`, as much relative for `q`, and `ψ` changes by at most twice a change
//!   of `A` or `B` where `n ≤ 2`: under `300 u R`;
//! - *the gauge and `ψ`*: a division each way, the norm (a root, or two correctly rounded
//!   powers), `e`, `n` and the product: under `25 u m`; the capsule: under `4 u (|d| + R)`;
//! - *the join of up to 64 values* (7.9), a level: the least exact, each difference to it one
//!   rounding of a number under `smooth`, `λ` (a sum of up to 64 of them, over their count)
//!   within `64 u smooth`, the squares' sum within `32 u smooth` of its share: under
//!   `u (100 smooth + |value|)` a level, two levels, with `|value| ≤ keep + smooth + R`;
//! - *7.8's width*: a seam's distance in a few roundings of numbers under `|d| + ball`, so the
//!   width is within `10 u (|x|₁ + W)` of the exact one, and the joined value moves by at most
//!   half as much (7.9 (2)); the division by `1 + Λ/2` one rounding.
//!
//! That is under `400 u` of `|x|₁ + W` with `W` = the greatest `|a|₁ + R` of the parts plus
//! `9 smooth + keep`; `2⁻¹⁴` is `1024 u`. The numbers `L`, `R` and a swell's radii are worked
//! out in `f64` from the numbers stored and rounded the safe way, so each holds for the profile
//! this module evaluates; the tests hold `σ` against a reference in `f64`.
//!
//! **Determinism (F2):** basic operations, `sqrt`, and [`crate::dmath::pow`] (correctly
//! rounded) only; no hash maps; a join sorts the values it is given, so it is one number in
//! whatever order they come.
//!
//! [FABRICA.md]: ../../../docs/design/FABRICA.md

use crate::dmath;
use crate::math3::V3;

/// Most parts (bones with flesh, and swells) in one body.
pub const MAX_PARTS: usize = 64;
/// Most sections on one bone.
pub const MAX_STATIONS: usize = 8;
/// Most swells in one body.
pub const MAX_SWELLS: usize = 24;
/// How square a bone's sections may be (2 an ellipse; under 2 the gauge exceeds the length,
/// DISTANCE_FIELDS.md 7.2).
pub const SQUARE: (f32, f32) = (2.0, 12.0);
/// A half breadth, half depth or a swell's radius, metres.
pub const SIZE: (f32, f32) = (0.0005, 5.0);
/// Where along its bone a section may be (0 its head, 1 its tail; a station may sit exactly at
/// either end, and up to one length past it).
pub const ALONG: (f32, f32) = (-1.0, 2.0);
/// A bone takes a divisor local to its pieces (7.13) where the greatest of its pieces' own
/// (and its caps') is more than this many times the least: one steep step in a bone no longer
/// weakens its whole field. Below it the bone keeps one divisor, as before 7.13.
pub const LOCAL_FROM: f64 = 1.25;
/// Most knots of a bone's local divisor (7.13), over all its pieces.
pub const MAX_KNOTS: usize = 48;
/// How far a swell may sit off its bone's line, metres.
pub const OFFSET: f32 = 5.0;
/// How fast a section's middle may move off its bone (7.12): metres sideways per metre along,
/// between two neighbouring stations (20 is a lean of 87 degrees). The move is a term of `L`
/// itself, and a middle that swings metres over millimetres makes a field of about 1e-9 m near
/// its bone, below what `f32` holds: such a bone is refused, not built.
pub const OFFSET_SLOPE: f32 = 20.0;
/// The body's smoothing width, metres (0: a plain union).
pub const SMOOTH: (f32, f32) = (0.0, 0.5);
/// The level up to which the culled field is the whole field, metres (7.6's `T`).
pub const KEEP: (f32, f32) = (0.0005, 1.0);
/// How far from the origin any place may be, metres.
pub const EXTENT: f32 = crate::recipe::MAX_EXTENT_M;
/// Shorter than this a bone is a point: one section, two caps.
pub const LEAST_LENGTH: f32 = 1e-6;
/// The least gap between two stations, as a share of the bone.
pub const LEAST_GAP: f32 = 1e-3;
/// The gauge is held from this many sections out (7.3): eased over one more section to level,
/// and past it the capsule carries the field.
const CLAMP: f32 = 2.0;

/// 7.3's gauge held, eased: `n` up to [`CLAMP`], then `n − (n − 2)²/2` to `2.5` at `3`, level
/// beyond. Its slope falls from 1 to 0 without a step, so a part held where a join acts brings
/// no break of slope into the joined surface (a hard hold at 2 broke the biped's neck base by
/// 2.5 degrees where the head, held, took part in the neck's join; DISTANCE_FIELDS.md 7.3).
#[inline]
fn eased(n: f32) -> f32 {
    if n <= CLAMP {
        n
    } else if n < CLAMP + 1.0 {
        let o = n - CLAMP;
        n - 0.5 * o * o
    } else {
        CLAMP + 0.5
    }
}
/// The step (metres) of the central differences a body's vertex normals are taken by
/// ([`Flesh::normal_at`]; DISTANCE_FIELDS.md 7.10): a tenth of a millimetre. Their error is
/// about `h²/(6 r²)` of a radian round a curve of radius `r` (under 0.1 degree from `r` = 1 mm)
/// and the field's `f32` rounding over `2h` (a few thousandths of a degree).
pub const NORMAL_STEP: f32 = 1e-4;
/// `2⁻¹⁴`: the slack's share of `|x|₁ + W` (see the module's doc). The field outline
/// (`nervus::ambitus`) and its calibration take it from here, so that a change of it moves them.
pub(crate) const SLACK: f32 = 1.0 / 16384.0;

/// One bone and its flesh. A bone with no sections has none (it may still carry swells).
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub head: V3,
    pub tail: V3,
    /// Toward which the breadth is measured: X unless the bone runs nearly along X, then Z.
    pub side: Option<V3>,
    pub square: f32,
    /// `[t, half breadth, half depth]`, `t` rising, at least [`LEAST_GAP`] apart. The half
    /// depth is toward the front (across, `e × side`); [`Bone::forms`] gives the back's.
    pub sections: Vec<[f32; 3]>,
    /// Each section's own form (DISTANCE_FIELDS.md 7.12), one a section, or none: then every
    /// section is as deep behind as in front, centred on the bone, of the bone's squareness.
    pub forms: Vec<Form>,
}

/// What a station adds to its section `[t, half breadth, half depth]` (7.12): its half depth
/// behind (toward `−(e × side)`), where its middle sits off the bone (`[toward the side,
/// across]`, metres), and its own squareness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    pub back: f32,
    pub offset: [f32; 2],
    pub square: f32,
}

/// An ellipsoid on a bone: `at` is `[t along the bone, metres toward its side, metres
/// across]`; `radii` are along the bone, toward its side and across.
#[derive(Clone, Debug, PartialEq)]
pub struct Swell {
    pub bone: usize,
    pub at: V3,
    pub radii: V3,
}

/// A group of a body's parts with a metric join width of its own (DISTANCE_FIELDS.md 7.16):
/// its parts are joined among themselves at the value width `k_g = ↓(width / μ_g)` (`μ_g` at
/// least each member's ratio: P6's per-piece bound of a bone, never above its safe `L R₀ / m_min`, and `r_max / r_min` of a
/// swell), and the group is then joined to the rest of the body at the body's width. `width`
/// is in metres, from 0 to the body's width; a part is in at most one group.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub members: Vec<PartOf>,
    pub width: f32,
}

/// What a body made of a group it was given ([`Flesh::named`]): the group's index (its least
/// part), its metric width, its ratio `μ_g` (rounded up) and the part that sets it, its value
/// width `k_g` (rounded down), the ratio the safe bound alone would have given (7.16 (i) (A)),
/// and each member's ratios. A group of one part is **inert** (7.16 (c): `V = F` at any width):
/// its `value_width` is `None`, it takes no `k_g` and no B7, and its given width is not used; a
/// second member makes the width act.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupFacts {
    pub group: u8,
    pub members: usize,
    pub width: f32,
    pub ratio: f32,
    pub ratio_part: usize,
    pub value_width: Option<f32>,
    /// The greatest of the members' safe ratios (`L R₀ / m_min` of a bone): `μ_g` before (B).
    pub safe_ratio: f32,
    /// Each member's ratios, by part (rising).
    pub parts: Vec<MemberRatio>,
}

/// One member's ratios (7.16 (i) (B)): the part, the ratio used (P6's per-piece bound of a bone,
/// never above its safe ratio; a swell's `r_max / r_min`), the safe ratio, and `β_i` (a bone's
/// `m_min / L`; infinite for a swell), which B7 holds `3 k_g / 2` under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberRatio {
    pub part: usize,
    pub ratio: f32,
    pub safe: f32,
    pub beta: f32,
}

/// Why a body could not be made: a code, the bone or swell it is about (or the group of 7.8,
/// named by its first bone), and the number that failed with its limits.
#[derive(Clone, Debug, PartialEq)]
pub struct CaroError {
    pub code: &'static str,
    pub bone: Option<usize>,
    pub swell: Option<usize>,
    /// The group (7.8: bones joined through seams) the refusal is about, by its first bone; for
    /// a refusal of a named group (7.16, [`Group`]), its index in the list the body was given.
    pub group: Option<usize>,
    /// The section of the bone the refusal is about, where it is one.
    pub section: Option<u32>,
    /// The second thing a refusal names, by index: `group_seam_across`'s second bone (the first
    /// is `bone`), `group_part_in_two`'s other named group (the first is `group`). Never a
    /// measurement.
    pub other: Option<u32>,
    pub measured: Option<f64>,
    pub limits: Option<(f64, f64)>,
}

impl std::fmt::Display for CaroError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "caro: {}", self.code)?;
        if let Some(g) = self.group {
            write!(f, " (the group of bone {g})")?;
        } else if let Some(b) = self.bone {
            write!(f, " (bone {b})")?;
        }
        if let Some(j) = self.section {
            write!(f, " (section {j})")?;
        }
        if let Some(s) = self.swell {
            write!(f, " (swell {s})")?;
        }
        if let Some(m) = self.measured {
            write!(f, ": {m}")?;
        }
        if let Some((lo, hi)) = self.limits {
            write!(f, " not in [{lo}, {hi}]")?;
        }
        Ok(())
    }
}

impl std::error::Error for CaroError {}

fn fail(code: &'static str, bone: Option<usize>, swell: Option<usize>, measured: Option<f64>, limits: Option<(f32, f32)>) -> CaroError {
    CaroError { code, bone, swell, group: None, section: None, other: None, measured, limits: limits.map(|(a, b)| (f64::from(a), f64::from(b))) }
}

/// Which bone or swell a part of the body is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartOf {
    Bone(usize),
    Swell(usize),
}

/// One piece of a profile between two stations: `[A0, A1, Δ s0, Δ s1]` for the half breadth
/// and the same for the proportion `q = B / A` (7.1), from `t0` over `span` metres.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Piece {
    pub(crate) a: [f32; 4],
    pub(crate) q: [f32; 4],
    pub(crate) t0: f32,
    pub(crate) span: f32,
    /// 7.12's own forms (read where the bone is not plain): the proportion behind `B⁻ / A`,
    /// the offset toward the side and across (metres), and the squareness.
    pub(crate) qb: [f32; 4],
    pub(crate) ou: [f32; 4],
    pub(crate) ov: [f32; 4],
    pub(crate) p: [f32; 4],
    /// 7.13's local divisor: the piece's segments, and its first knot.
    pub(crate) sub: u8,
    pub(crate) base: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gauge {
    Two,
    Four,
    Eight,
    /// `p` and `1 / p`.
    Power(f32, f32),
}

#[derive(Clone, Debug)]
struct Shaft {
    origin: V3,
    frame: [V3; 3],
    /// The first and the last station, metres along the bone from its head.
    t0: f32,
    t1: f32,
    stations: [f32; MAX_STATIONS],
    count: usize,
    pieces: [Piece; MAX_STATIONS - 1],
    gauge: Gauge,
    /// 7.3's `L` (at least 1).
    lip: f32,
    /// 7.3's `R`: at least every section's farthest point from the axis, and every cap's.
    radius: f32,
    /// 7.3's `σ` of the tilted cap at the head and at the tail (0 for a level end), and
    /// `1 + σ²` as stored.
    cap: [f32; 2],
    cap_one: [f32; 2],
    /// The least half size anywhere along the bone (at most every station's `m`).
    least: f32,
    /// Every section as deep behind as in front, centred, of the bone's squareness: the field
    /// is evaluated as before 7.12, bit for bit.
    plain: bool,
    /// One squareness all along (the gauge is `gauge`); else each point's own (7.12).
    one_square: bool,
    /// 7.13: the field is `ψ · r(τ)`, `r` linear between `knots`, in place of `ψ / L`.
    local: bool,
    knots: [f32; MAX_KNOTS],
}

#[derive(Clone, Debug)]
struct Egg {
    origin: V3,
    frame: [V3; 3],
    inv: V3,
    least: f32,
    most: f32,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant, reason = "parts sit in one Vec and are asked at every sample; a box would add a step to each, and swells are few")]
enum Part {
    Bone(Shaft),
    Egg(Egg),
}

impl Part {
    /// The point in the part's frame.
    #[inline]
    fn local(&self, x: V3) -> V3 {
        let (o, f) = match self {
            Part::Bone(b) => (b.origin, &b.frame),
            Part::Egg(e) => (e.origin, &e.frame),
        };
        let d = [x[0] - o[0], x[1] - o[1], x[2] - o[2]];
        let dot = |a: V3| d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
        [dot(f[0]), dot(f[1]), dot(f[2])]
    }

    /// 7.3's `c` (7.4's for a swell): the distance to its axis (its middle) less its reach.
    #[inline]
    fn capsule(&self, l: V3) -> f32 {
        match self {
            Part::Bone(b) => {
                let along = l[0] - l[0].clamp(b.t0, b.t1);
                (along * along + l[1] * l[1] + l[2] * l[2]).sqrt() - b.radius
            }
            Part::Egg(e) => (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt() - e.most,
        }
    }

    /// The part's field, given its capsule term `c` at the same point.
    #[inline]
    fn field(&self, l: V3, c: f32) -> f32 {
        match self {
            Part::Bone(b) => {
                let (psi, i, f) = b.psi(l);
                b.divided(psi, i, f).max(c)
            }
            Part::Egg(e) => e.field(l, c),
        }
    }

    /// The part's field `F` and its undivided value `Q = max(ψ, c)` (FABRICA.md, "The skin
    /// bound to the bones, derived", T3) from one evaluation of `ψ`: `F` by exactly
    /// [`Part::field`]'s operations in its order, so its bits are the field's. A swell's `Q` is
    /// its `F` (its value has no divisor, 7.4). `faults` are the seeds' (tests only).
    #[inline]
    fn field_undivided(&self, l: V3, c: f32, faults: ShareFaults) -> (f32, f32) {
        match self {
            Part::Bone(b) => {
                let (psi, i, f) = b.psi(l);
                let f_value = if faults.f_reordered && !b.local { (psi * (1.0 / b.lip)).max(c) } else { b.divided(psi, i, f).max(c) };
                let q = if faults.q_as_divisor_f {
                    if b.local {
                        f_value / b.ratio(i, f)
                    } else {
                        f_value * b.lip
                    }
                } else if faults.q_as_f || (faults.q_local_as_f && b.local) {
                    f_value
                } else {
                    psi.max(c)
                };
                (f_value, q)
            }
            Part::Egg(e) => {
                let v = e.field(l, c);
                (v, v)
            }
        }
    }

    fn reach_of(&self) -> f32 {
        match self {
            Part::Bone(b) => b.radius,
            Part::Egg(e) => e.most,
        }
    }

    fn origin(&self) -> V3 {
        match self {
            Part::Bone(b) => b.origin,
            Part::Egg(e) => e.origin,
        }
    }
}

impl Egg {
    /// 7.4's field of a swell, given its capsule term `c`.
    #[inline]
    fn field(&self, l: V3, c: f32) -> f32 {
        let (x, y, z) = (l[0] * self.inv[0], l[1] * self.inv[1], l[2] * self.inv[2]);
        (self.least * ((x * x + y * y + z * z).sqrt() - 1.0)).max(c)
    }
}

impl Shaft {
    /// 7.3's `ψ = m (eased(n) − 1)` at the point `l` in the bone's frame (7.12's section where the
    /// bone has forms), with the piece and share its divisor is read at.
    #[inline]
    fn psi(&self, l: V3) -> (f32, usize, f32) {
        let b = self;
        let tau = l[0].clamp(b.t0, b.t1);
        let (i, f) = b.locate(tau);
        let (m, e, ns) = if b.plain {
            let (a, bb) = b.sizes_at(i, f);
            let m = a.min(bb);
            (m, (l[0] - tau) / m, gauge(b.gauge, l[1].abs() / a, l[2].abs() / bb))
        } else {
            // 7.12: the section about its own middle, as deep behind as its back says, of its
            // own squareness; `m` the least of its three half sizes.
            let [a, front, back, ou, ov, sq] = b.forms_at(i, f);
            let m = a.min(front).min(back);
            let (u, v) = (l[1] - ou, l[2] - ov);
            let depth = if v >= 0.0 { front } else { back };
            let g = if b.one_square { b.gauge } else { Gauge::Power(sq, 1.0 / sq) };
            (m, (l[0] - tau) / m, gauge(g, u.abs() / a, v.abs() / depth))
        };
        // Past an end its cap, tilted by the end's `σ` (7.3; `e` is 0 between the ends, and a
        // level end's numbers, 1 and 0, change no bit).
        let end = usize::from(l[0] > b.t1);
        let n = (b.cap_one[end] * e * e + ns * ns).sqrt() - b.cap[end] * e.abs();
        (m * (eased(n) - 1.0), i, f)
    }

    /// `ψ` divided as 7.3 (or 7.13's local divisor) divides it, before the greater with `c`.
    #[inline]
    fn divided(&self, psi: f32, i: usize, f: f32) -> f32 {
        if self.local {
            psi * self.ratio(i, f)
        } else {
            psi / self.lip
        }
    }

    /// The piece `tau` metres along the bone (in `[t0, t1]`) is on, and its share of that
    /// piece (0 for a bone of one section).
    #[inline]
    fn locate(&self, tau: f32) -> (usize, f32) {
        let mut i = 0;
        while i + 2 < self.count && tau > self.stations[i + 1] {
            i += 1;
        }
        if self.count == 1 {
            return (0, 0.0);
        }
        let p = &self.pieces[i];
        (i, ((tau - p.t0) / p.span).clamp(0.0, 1.0))
    }

    /// The half breadth and half depth at the share `f` of piece `i`.
    #[inline]
    fn sizes_at(&self, i: usize, f: f32) -> (f32, f32) {
        let p = &self.pieces[i];
        if self.count == 1 {
            return (p.a[0], p.q[0] * p.a[0]);
        }
        let a = hermite(p.a, f);
        (a, hermite(p.q, f) * a)
    }

    /// 7.12's section at the share `f` of piece `i`: `[A, B⁺, B⁻, offset toward the side,
    /// offset across, squareness]` (the squareness held to [`SQUARE`]).
    #[inline]
    fn forms_at(&self, i: usize, f: f32) -> [f32; 6] {
        let p = &self.pieces[i];
        if self.count == 1 {
            return [p.a[0], p.q[0] * p.a[0], p.qb[0] * p.a[0], p.ou[0], p.ov[0], p.p[0]];
        }
        let a = hermite(p.a, f);
        [a, hermite(p.q, f) * a, hermite(p.qb, f) * a, hermite(p.ou, f), hermite(p.ov, f), hermite(p.p, f).clamp(SQUARE.0, SQUARE.1)]
    }

    /// 7.13's `r` at the share `f` of piece `i`: linear between the piece's knots.
    #[inline]
    fn ratio(&self, i: usize, f: f32) -> f32 {
        let p = &self.pieces[i];
        let sub = usize::from(p.sub.max(1));
        let s = f * sub as f32;
        let k = (s as usize).min(sub - 1);
        let w = s - k as f32;
        let at = usize::from(p.base) + k;
        let (r0, r1) = (self.knots[at], self.knots[at + 1]);
        r0 + w * (r1 - r0)
    }
}

/// A Hermite piece `[y0, y1, Δ s0, Δ s1]` at the share `f` of its span.
#[inline]
fn hermite(c: [f32; 4], f: f32) -> f32 {
    let g = 1.0 - f;
    let h00 = (1.0 + 2.0 * f) * g * g;
    let h01 = f * f * (3.0 - 2.0 * f);
    let h10 = f * g * g;
    let h11 = -(f * f * g);
    h00 * c[0] + h01 * c[1] + h10 * c[2] + h11 * c[3]
}

/// `N_p(a, b)` for `a, b ≥ 0`.
#[inline]
fn gauge(g: Gauge, a: f32, b: f32) -> f32 {
    if g == Gauge::Two {
        return (a * a + b * b).sqrt();
    }
    let w = a.max(b);
    if w == 0.0 {
        return 0.0;
    }
    let r = a.min(b) / w;
    let s = match g {
        Gauge::Four => {
            let r2 = r * r;
            (1.0 + r2 * r2).sqrt().sqrt()
        }
        Gauge::Eight => {
            let r4 = r * r * (r * r);
            (1.0 + r4 * r4).sqrt().sqrt().sqrt()
        }
        Gauge::Power(p, ip) => dmath::pow(1.0 + dmath::pow(r, p), ip),
        Gauge::Two => unreachable!("handled above"),
    };
    w * s
}

/// 7.5's join of any number of values at width `k` (DISTANCE_FIELDS.md 7.9): with `m` the
/// least and `d_i = v_i − m` for the values within `k` of it, sorted, `λ` the level at which
/// the shares `(λ − d_i) ∨ 0` add to `k`, it is `m + λ − k/2 − Σ (λ − d_i)² / (2k)`. A
/// function of the values alone, not of their order; for two values the quadratic join of
/// section 5; a value `k` or more above the least changes nothing. `+∞` for none.
fn blend(values: &[f32], k: f32) -> f32 {
    let Some(m) = values.iter().copied().reduce(f32::min) else { return f32::INFINITY };
    if k <= 0.0 {
        return m;
    }
    // The values within the width of the least (a difference of `k` or more rounds to at
    // least `k`, so a value past it is never seen), sorted: the least first, as 0.
    let mut d = [0.0f32; MAX_PARTS];
    let mut n = 0;
    for &v in values.iter().take(MAX_PARTS) {
        let e = v - m;
        if e < k {
            let mut j = n;
            while j > 0 && d[j - 1] > e {
                d[j] = d[j - 1];
                j -= 1;
            }
            d[j] = e;
            n += 1;
        }
    }
    // One value within the width is the least itself (so a value left out never makes a
    // difference of a rounding: the cull is bit for bit).
    if n == 1 {
        return m;
    }
    // The shares' support is the first `s` of them (7.9, the support).
    let (mut sum, mut lambda, mut s) = (0.0f32, k, 1usize);
    for (i, &e) in d[..n].iter().enumerate().skip(1) {
        let next = sum + e;
        let l = (k + next) / (i + 1) as f32;
        if e < l {
            (sum, lambda, s) = (next, l, i + 1);
        } else {
            break;
        }
    }
    let mut sq = 0.0f32;
    for &e in &d[..s] {
        let w = lambda - e;
        sq += w * w;
    }
    m + ((lambda - 0.5 * k) - sq / (2.0 * k))
}

/// The least `f32` at or above `x`.
fn up(x: f64) -> f32 {
    let f = x as f32;
    if f64::from(f) < x {
        f.next_up()
    } else {
        f
    }
}

/// The greatest `f32` at or below `x`.
fn down(x: f64) -> f32 {
    let f = x as f32;
    if f64::from(f) > x {
        f.next_down()
    } else {
        f
    }
}

type D3 = [f64; 3];

fn d3(v: V3) -> D3 {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}
fn dsub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn ddot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn dlen(a: D3) -> f64 {
    ddot(a, a).sqrt()
}
fn dscale(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dcross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn f3(v: D3) -> V3 {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

/// A bone's frame in `f64`: its direction (+Y for a point), toward its side, and across.
fn frame_of(bone: &Bone) -> ([D3; 3], f64) {
    let (frame, length, _) = frame_and_facts(bone);
    (frame, length)
}

/// [`frame_of`], with the decisions it took kept as facts (DISTANCE_FIELDS.md 7.15, build item
/// 1): the side it chose (the bone's own, or the fallback where that runs along the bone) and
/// whether the bone is a point (its `f64` length under [`LEAST_LENGTH`]). The frame and the
/// length are computed exactly as before.
fn frame_and_facts(bone: &Bone) -> ([D3; 3], f64, Facts) {
    let along = dsub(d3(bone.tail), d3(bone.head));
    let length = dlen(along);
    let point = length < f64::from(LEAST_LENGTH);
    let e = if length >= f64::from(LEAST_LENGTH) { dscale(along, 1.0 / length) } else { [0.0, 1.0, 0.0] };
    let fallback = if e[0].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let pick = |side: D3| {
        let s = dsub(side, dscale(e, ddot(side, e)));
        let l = dlen(s);
        (l > 1e-6 * dlen(side).max(1e-30)).then(|| dscale(s, 1.0 / l))
    };
    let own = bone.side.and_then(|v| pick(d3(v)).map(|s| (s, v)));
    let (s, side) = own.or_else(|| pick(fallback).map(|s| (s, f3(fallback)))).unwrap_or(([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    let w = dcross(e, s);
    ([e, s, w], if length >= f64::from(LEAST_LENGTH) { length } else { 0.0 }, Facts { head: bone.head, tail: bone.tail, side, point })
}

/// What a part's frame is made from, kept as stored facts (DISTANCE_FIELDS.md 7.15, "What is
/// enclosed", and build item 1): its bone's head and tail as given, the side [`frame_of`]
/// chose, and whether the bone is a point (then its direction is +Y). The exact frame of the
/// stored numbers (`crate::inclusio`) is made from these; the frame the field reads is
/// [`frame_of`]'s, rounded to `f32`, and does not change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Facts {
    pub(crate) head: V3,
    pub(crate) tail: V3,
    pub(crate) side: V3,
    pub(crate) point: bool,
}

/// A bone part's stored numbers, copied (DISTANCE_FIELDS.md 7.15, build item 4: what `E` takes
/// exactly): [`Flesh::part_numbers`]. The field never reads these copies.
#[derive(Clone, Debug)]
pub(crate) struct ShaftNumbers {
    /// The bone's head (the frame's origin).
    pub(crate) origin: V3,
    /// The first and the last station, metres along the bone.
    pub(crate) t0: f32,
    pub(crate) t1: f32,
    pub(crate) stations: [f32; MAX_STATIONS],
    /// How many stations (one: a bone of one station, whose piece is its constant values).
    pub(crate) count: usize,
    /// The Hermite pieces (`count − 1`, or one for a bone of one station).
    pub(crate) pieces: [Piece; MAX_STATIONS - 1],
    /// The bone's squareness as its gauge holds it, read where the bone is plain or of one
    /// squareness (else each point has its own, `clamp(H_p(f), 2, 12)`).
    pub(crate) square: f32,
    /// 7.3's `L`, `R`, the caps' `σ` and `1 + σ²` as stored, and the least half size.
    pub(crate) lip: f32,
    pub(crate) radius: f32,
    pub(crate) cap: [f32; 2],
    pub(crate) cap_one: [f32; 2],
    #[allow(dead_code, reason = "a stored bound of B (DISTANCE_FIELDS.md 7.15), for build item 7's check; E does not read it")]
    pub(crate) least: f32,
    /// Plain (7.3 bit for bit), one squareness, 7.13's local divisor.
    pub(crate) plain: bool,
    pub(crate) one_square: bool,
    pub(crate) local: bool,
    /// 7.13's knots.
    pub(crate) knots: [f32; MAX_KNOTS],
}

/// A swell's stored numbers, copied: its origin, `inv` (its half axes are `1/inv`), `least`
/// and `most` (7.4).
#[derive(Clone, Debug)]
pub(crate) struct EggNumbers {
    pub(crate) origin: V3,
    pub(crate) inv: V3,
    pub(crate) least: f32,
    pub(crate) most: f32,
}

/// A part's stored numbers: a bone's or a swell's.
#[derive(Clone, Debug)]
pub(crate) enum PartNumbers {
    Bone(Box<ShaftNumbers>),
    Swell(EggNumbers),
}

/// A seam's stored numbers as its width reads them (7.8; DISTANCE_FIELDS.md 7.15, R15 to R17):
/// its centre, half thickness, radius, own width, softening and group. A copy: read only by the
/// enclosure of the exact field (`crate::inclusio`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SeamNumbers {
    pub(crate) centre: V3,
    pub(crate) half: f32,
    pub(crate) radius: f32,
    pub(crate) width: f32,
    pub(crate) soft: f32,
    pub(crate) group: u8,
}

/// A bone's frame as its field takes it: its direction (+Y for a point), toward its side, and
/// across.
pub fn bone_frame(bone: &Bone) -> [V3; 3] {
    frame_of(bone).0.map(f3)
}

/// The greatest of `|dP/df|` on `[0, 1]` for a Hermite piece, in `f64` from its stored numbers
/// (a quadratic: at an end or where it turns).
fn slope_most(c: [f32; 4]) -> f64 {
    let [y0, y1, m0, m1] = c.map(f64::from);
    let (c2, c1, c0) = (6.0 * y0 + 3.0 * m0 - 6.0 * y1 + 3.0 * m1, -6.0 * y0 - 4.0 * m0 + 6.0 * y1 - 2.0 * m1, m0);
    let p = |f: f64| c0 + c1 * f + c2 * f * f;
    let mut most = p(0.0).abs().max(p(1.0).abs());
    if c2 != 0.0 {
        let f = -c1 / (2.0 * c2);
        if f > 0.0 && f < 1.0 {
            most = most.max(p(f).abs());
        }
    }
    most
}

/// The least and the greatest of a Hermite piece on `[0, 1]`, in `f64` (at an end or where its
/// slope is nothing).
fn value_span(c: [f32; 4]) -> (f64, f64) {
    let [y0, y1, m0, m1] = c.map(f64::from);
    let at = |f: f64| {
        let g = 1.0 - f;
        (1.0 + 2.0 * f) * g * g * y0 + f * f * (3.0 - 2.0 * f) * y1 + f * g * g * m0 - f * f * g * m1
    };
    let (c2, c1, c0) = (6.0 * y0 + 3.0 * m0 - 6.0 * y1 + 3.0 * m1, -6.0 * y0 - 4.0 * m0 + 6.0 * y1 - 2.0 * m1, m0);
    let mut lo = y0.min(y1);
    let mut hi = y0.max(y1);
    let mut look = |f: f64| {
        if f > 0.0 && f < 1.0 {
            let v = at(f);
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    if c2 != 0.0 {
        let disc = c1 * c1 - 4.0 * c2 * c0;
        if disc >= 0.0 {
            let r = disc.sqrt();
            look((-c1 + r) / (2.0 * c2));
            look((-c1 - r) / (2.0 * c2));
        }
    } else if c1 != 0.0 {
        look(-c0 / c1);
    }
    // A little to spare for the f64 roundings of the search itself.
    (lo - 1e-12 * lo.abs(), hi + 1e-12 * hi.abs())
}

/// The slopes of 7.1 at the stations `ts` (metres) of the values `ys`: 0 at both ends; between,
/// the harmonic mean of the two rises when they have one sign, else 0.
fn slopes(ts: &[f64], ys: &[f64]) -> Vec<f64> {
    let n = ts.len();
    let rise = |j: usize| (ys[j + 1] - ys[j]) / (ts[j + 1] - ts[j]);
    (0..n)
        .map(|j| {
            if j == 0 || j + 1 == n {
                return 0.0;
            }
            let (r0, r1) = (rise(j - 1), rise(j));
            if r0 * r1 > 0.0 {
                2.0 * r0 * r1 / (r0 + r1)
            } else {
                0.0
            }
        })
        .collect()
}

fn finite(v: V3) -> bool {
    v.iter().all(|c| c.is_finite())
}

fn in_extent(v: V3) -> bool {
    finite(v) && v.iter().all(|c| c.abs() <= EXTENT)
}

/// `1/e` rounded up: the most of `x^p |ln x|` on `[0, 1]` is `1/(e p)` (7.12, a changing
/// squareness).
const INV_E: f64 = 0.367_879_442;

fn shaft(bone: &Bone, index: usize, ends: [f64; 2]) -> Result<Shaft, CaroError> {
    let err = |code, measured: Option<f64>, limits| fail(code, Some(index), None, measured, limits);
    let at = |j: usize, code, measured: Option<f64>, limits| CaroError { section: Some(j as u32), ..err(code, measured, limits) };
    if !(in_extent(bone.head) && in_extent(bone.tail)) {
        return Err(err("bone_extent", None, Some((-EXTENT, EXTENT))));
    }
    let n = bone.sections.len();
    if n > MAX_STATIONS {
        return Err(err("bone_sections", Some(n as f64), Some((1.0, MAX_STATIONS as f32))));
    }
    if !(bone.square >= SQUARE.0 && bone.square <= SQUARE.1) {
        return Err(err("square", Some(f64::from(bone.square)), Some(SQUARE)));
    }
    let (frame, length) = frame_of(bone);
    for (j, s) in bone.sections.iter().enumerate() {
        if !(s[0] >= ALONG.0 && s[0] <= ALONG.1) {
            return Err(at(j, "section_along", Some(f64::from(s[0])), Some(ALONG)));
        }
        for &h in &s[1..] {
            if !(h >= SIZE.0 && h <= SIZE.1) {
                return Err(at(j, "section_size", Some(f64::from(h)), Some(SIZE)));
            }
        }
        if j > 0 && s[0] - bone.sections[j - 1][0] < LEAST_GAP {
            return Err(at(j, "section_order", Some(f64::from(s[0] - bone.sections[j - 1][0])), Some((LEAST_GAP, ALONG.1 - ALONG.0))));
        }
    }
    // 7.12's forms: none, or one a section, each word within its limits.
    if !bone.forms.is_empty() && bone.forms.len() != n {
        return Err(err("section_forms", Some(bone.forms.len() as f64), Some((n as f32, n as f32))));
    }
    for (j, f) in bone.forms.iter().enumerate() {
        if !(f.back >= SIZE.0 && f.back <= SIZE.1) {
            return Err(at(j, "section_back", Some(f64::from(f.back)), Some(SIZE)));
        }
        if let Some(&o) = f.offset.iter().find(|o| o.is_nan() || o.abs() > OFFSET) {
            return Err(at(j, "section_offset", Some(f64::from(o)), Some((-OFFSET, OFFSET))));
        }
        if !(f.square >= SQUARE.0 && f.square <= SQUARE.1) {
            return Err(at(j, "section_square", Some(f64::from(f.square)), Some(SQUARE)));
        }
    }
    if length == 0.0 && n > 1 {
        return Err(err("point_bone_sections", Some(n as f64), Some((1.0, 1.0))));
    }
    let form = |j: usize| bone.forms.get(j).copied().unwrap_or(Form { back: bone.sections[j][2], offset: [0.0; 2], square: bone.square });
    // Plain: as before 7.12, bit for bit.
    let plain = (0..n).all(|j| {
        let f = form(j);
        f.back == bone.sections[j][2] && f.offset == [0.0, 0.0] && f.square == bone.square
    });
    let one_square = (0..n).all(|j| form(j).square == form(0).square);
    let square = if n > 0 && one_square { form(0).square } else { bone.square };
    // The stations in metres, as stored: the profile is defined by these numbers.
    let stations: Vec<f32> = bone.sections.iter().map(|s| (f64::from(s[0]) * length) as f32).collect();
    if stations.windows(2).any(|w| w[1] <= w[0]) {
        return Err(err("section_order", None, None));
    }
    // 7.12: a middle that moves faster than `OFFSET_SLOPE` between two stations is refused.
    for j in 1..n {
        let (o0, o1) = (form(j - 1).offset, form(j).offset);
        let (du, dv) = (f64::from(o1[0]) - f64::from(o0[0]), f64::from(o1[1]) - f64::from(o0[1]));
        let slope = (du * du + dv * dv).sqrt() / (f64::from(stations[j]) - f64::from(stations[j - 1]));
        if slope > f64::from(OFFSET_SLOPE) {
            return Err(at(j, "section_offset_slope", Some(slope), Some((0.0, OFFSET_SLOPE))));
        }
    }
    let ts: Vec<f64> = stations.iter().map(|&t| f64::from(t)).collect();
    let a: Vec<f64> = bone.sections.iter().map(|s| f64::from(s[1])).collect();
    let q: Vec<f64> = bone.sections.iter().map(|s| f64::from(s[2]) / f64::from(s[1])).collect();
    let qb: Vec<f64> = (0..n).map(|j| f64::from(form(j).back) / f64::from(bone.sections[j][1])).collect();
    let ou: Vec<f64> = (0..n).map(|j| f64::from(form(j).offset[0])).collect();
    let ov: Vec<f64> = (0..n).map(|j| f64::from(form(j).offset[1])).collect();
    let ps: Vec<f64> = (0..n).map(|j| f64::from(form(j).square)).collect();
    let (sa, sq) = (slopes(&ts, &a), slopes(&ts, &q));
    let (sqb, sou, sov, sp) = (slopes(&ts, &qb), slopes(&ts, &ou), slopes(&ts, &ov), slopes(&ts, &ps));
    // 7.1: a station at a joint that runs on takes the slope it is given, held to `[0, 2δ]` of
    // its own piece's rise `δ`, so that the piece still runs one way.
    let mut sa = sa;
    if n >= 2 {
        for (j, near, given) in [(0, 1, ends[0]), (n - 1, n - 2, ends[1])] {
            let (lo, hi) = (j.min(near), j.max(near));
            let d = (a[hi] - a[lo]) / (ts[hi] - ts[lo]);
            sa[j] = if given * d > 0.0 { given.signum() * given.abs().min(2.0 * d.abs()) } else { 0.0 };
        }
    }
    let one = |v: &[f64]| [v[0] as f32, v[0] as f32, 0.0, 0.0];
    let mut pieces = [Piece::default(); MAX_STATIONS - 1];
    if n == 1 {
        let (a0, q0) = (a[0] as f32, q[0] as f32);
        pieces[0] = Piece { a: [a0, a0, 0.0, 0.0], q: [q0, q0, 0.0, 0.0], t0: stations[0], span: 1.0, qb: one(&qb), ou: one(&ou), ov: one(&ov), p: one(&ps), sub: 1, base: 0 };
    }
    for j in 0..n.saturating_sub(1) {
        let span = ts[j + 1] - ts[j];
        let cubic = |v: &[f64], s: &[f64]| [v[j] as f32, v[j + 1] as f32, (s[j] * span) as f32, (s[j + 1] * span) as f32];
        pieces[j] = Piece {
            a: [a[j] as f32, a[j + 1] as f32, (sa[j] * span) as f32, (sa[j + 1] * span) as f32],
            q: [q[j] as f32, q[j + 1] as f32, (sq[j] * span) as f32, (sq[j + 1] * span) as f32],
            t0: stations[j],
            span: (stations[j + 1] - stations[j]),
            qb: cubic(&qb, &sqb),
            ou: cubic(&ou, &sou),
            ov: cubic(&ov, &sov),
            p: cubic(&ps, &sp),
            sub: 1,
            base: j as u8,
        };
    }
    // 7.1's g and k, and 7.3's R, from the stored numbers, piece by piece; and each piece's own
    // bound on how fast `ψ` changes along the bone (7.13's `D_j`) and on `|ψ|` (its `P_j`).
    let (mut g, mut k, mut radius, mut least) = (0.0f64, 0.0f64, 0.0f64, f64::INFINITY);
    let mut need = [0.0f64; MAX_STATIONS - 1];
    let mut most_psi = [0.0f64; MAX_STATIONS - 1];
    let pieces_n = n.saturating_sub(1).max(1);
    for (j, p) in pieces[..pieces_n].iter().enumerate() {
        let (alo, ahi) = value_span(p.a);
        let (qlo, qhi) = value_span(p.q);
        let (blo, bhi) = if plain { (qlo, qhi) } else { value_span(p.qb) };
        if !(alo > 0.0 && qlo > 0.0 && blo > 0.0) {
            return Err(err("profile_not_positive", Some(alo.min(qlo).min(blo)), None));
        }
        let span = if n == 1 { 1.0 } else { ts[j + 1] - ts[j] };
        let (da, dq) = if n == 1 { (0.0, 0.0) } else { (slope_most(p.a) / span, slope_most(p.q) / span) };
        let db = dq * ahi + qhi * da;
        let (gj, kj) = if plain {
            let gj = if qlo >= 1.0 {
                da
            } else if qhi <= 1.0 {
                db
            } else {
                da.max(db)
            };
            (gj, ahi * dq)
        } else {
            // 7.12: `m` is the least of three half sizes; its slope is at most the greatest of
            // theirs, and `A |q′|` of either side bounds `k`.
            let dqb = if n == 1 { 0.0 } else { slope_most(p.qb) / span };
            (da.max(db).max(dqb * ahi + bhi * da), ahi * dq.max(dqb))
        };
        g = g.max(gj);
        least = least.min(alo.min(alo * qlo).min(alo * blo));
        k = k.max(kj);
        let r = if plain {
            if square == 2.0 {
                ahi * qhi.max(1.0)
            } else {
                ahi * (1.0 + qhi * qhi).sqrt()
            }
        } else {
            let (ulo, uhi) = value_span(p.ou);
            let (vlo, vhi) = value_span(p.ov);
            let (u, v) = (ulo.abs().max(uhi.abs()), vlo.abs().max(vhi.abs()));
            let deep = qhi.max(bhi);
            let round = p.p == [2.0, 2.0, 0.0, 0.0];
            let from_middle = if round { ahi * deep.max(1.0) } else { ahi * (1.0 + deep * deep).sqrt() };
            from_middle + (u * u + v * v).sqrt()
        };
        radius = radius.max(r);
        need[j] = if plain {
            1.5 * gj + 2.0 * kj
        } else {
            let (du, dv) = if n == 1 { (0.0, 0.0) } else { (slope_most(p.ou) / span, slope_most(p.ov) / span) };
            let (plo, _) = value_span(p.p);
            let plo = plo.max(f64::from(SQUARE.0));
            let dp = if n == 1 { 0.0 } else { slope_most(p.p) / span };
            1.5 * gj + 4.0 * kj + (du * du + dv * dv).sqrt() + 4.0 * ahi * dp * INV_E / (plo * plo)
        };
        most_psi[j] = 1.5 * ahi * qhi.min(bhi).min(1.0);
    }
    // 7.3's tilted caps: `σ = m A′ / A` outward at each end (`q`'s end slope is 0), and what
    // each asks of `L` and `R`, from the numbers stored.
    // (7.3 with the eased clamp: `|∂ψ/∂t| ≤ 2k + (3/2) g`; 7.12: `4k`, `|o′|` and the
    // squareness's term, piece by piece.)
    let most_need = need[..pieces_n].iter().copied().fold(0.0f64, f64::max);
    let mut lip = if plain { (1.0 + (1.5 * g + 2.0 * k) * (1.5 * g + 2.0 * k)).sqrt() * (1.0 + 1e-6) } else { (1.0 + most_need * most_need).sqrt() * (1.0 + 1e-6) };
    let (mut cap, mut cap_one) = ([0.0f32; 2], [1.0f32; 2]);
    let mut cap_need = [1.0f64; 2];
    if n >= 2 {
        for (s, (j, out)) in [(0, -sa[0]), (n - 1, sa[n - 1])].into_iter().enumerate() {
            let q_least = if plain { q[j] } else { q[j].min(qb[j]) };
            cap[s] = (out * q_least.min(1.0)) as f32;
            let sigma = f64::from(cap[s]);
            cap_one[s] = (1.0 + sigma * sigma) as f32;
            let root = f64::from(cap_one[s]).sqrt();
            cap_need[s] = (root + (-sigma).max(0.0)) * (1.0 + 1e-6);
            lip = lip.max(cap_need[s]);
            let plus = sigma.max(0.0);
            let kappa = plus + (1.0 + plus * plus).sqrt();
            let (aj, qj) = (f64::from(a[j] as f32), f64::from(q[j] as f32));
            radius = radius.max(if plain {
                let reach = if square == 2.0 { aj * qj.max(1.0) } else { aj * (1.0 + qj * qj).sqrt() };
                reach * kappa
            } else {
                let deep = qj.max(f64::from(qb[j] as f32));
                let reach = if ps[j] == 2.0 { aj * deep.max(1.0) } else { aj * (1.0 + deep * deep).sqrt() };
                let (u, v) = (f64::from(ou[j] as f32), f64::from(ov[j] as f32));
                reach * kappa + (u * u + v * v).sqrt()
            });
        }
    }
    // 7.13: where one piece (or a cap) asks far more than another, a divisor local to the
    // pieces, so that one steep step does not weaken the whole bone's field.
    let mut knots = [0.0f32; MAX_KNOTS];
    let mut local = false;
    if n >= 2 {
        let req: Vec<f64> = need[..pieces_n].iter().map(|d| (1.0 + d * d).sqrt() * (1.0 + 1e-6)).collect();
        let best = req.iter().copied().fold(f64::INFINITY, f64::min);
        if lip > LOCAL_FROM * best {
            if let Some((table, worst)) = local_table(&ts, &need[..pieces_n], &most_psi[..pieces_n], cap_need, &mut pieces) {
                knots = table;
                local = true;
                // What reads the bone's `L` elsewhere (the reach's widening, 7.5's bounds) takes
                // the greatest local divisor.
                lip = f64::from(worst);
            }
        }
    }
    let gauge = if square == 2.0 {
        Gauge::Two
    } else if square == 4.0 {
        Gauge::Four
    } else if square == 8.0 {
        Gauge::Eight
    } else {
        Gauge::Power(square, 1.0 / square)
    };
    let mut st = [0.0f32; MAX_STATIONS];
    st[..n.max(1)].copy_from_slice(&stations[..n.max(1)]);
    Ok(Shaft {
        origin: bone.head,
        frame: frame.map(f3),
        t0: stations[0],
        t1: stations[n - 1],
        stations: st,
        count: n,
        pieces,
        gauge,
        lip: up(lip),
        radius: up(radius * (1.0 + 1e-6)),
        cap,
        cap_one,
        least: down(least),
        plain,
        one_square,
        local,
        knots,
    })
}

/// 7.13's largest `b` with `b² + (b D + P (b − a)/h)² ≤ T`, `a` the value at the other end of a
/// segment `h` long (a rising segment's top, given its foot `a ≤ b`).
fn rise_to(a: f64, d: f64, p: f64, h: f64, t: f64) -> f64 {
    let alpha = d + p / h;
    let gamma = p * a / h;
    let one = 1.0 + alpha * alpha;
    (alpha * gamma + (t * one - gamma * gamma).max(0.0).sqrt()) / one
}

/// 7.13's knots: each piece cut into segments of at most a quarter of its `P_j`, the greatest
/// values with every segment holding `hi² + (hi D_j + P_j |Δ| / h)² ≤ 1` (its top `hi`, its rise
/// `Δ` over its length `h`) and the end knots under their caps' `1 / L`, rounded down to `f32`
/// and checked again in `f64`. Sets each piece's segments and first knot. `None` where the
/// check fails (the bone then keeps one divisor), or the greatest divisor with the knots.
fn local_table(ts: &[f64], need: &[f64], most_psi: &[f64], cap_need: [f64; 2], pieces: &mut [Piece; MAX_STATIONS - 1]) -> Option<([f32; MAX_KNOTS], f32)> {
    let np = need.len();
    let mut sub: Vec<usize> = (0..np)
        .map(|j| {
            let h = (most_psi[j] / 4.0).max(1e-9);
            (dmath::ceil_f64((ts[j + 1] - ts[j]) / h).max(1.0) as usize).min(MAX_KNOTS - 1)
        })
        .collect();
    while sub.iter().sum::<usize>() > MAX_KNOTS - 1 {
        let j = (0..np).max_by_key(|&j| (sub[j], np - j))?;
        sub[j] -= 1;
    }
    let total: usize = sub.iter().sum();
    let target = (1.0 - 1e-6) * (1.0 - 1e-6);
    let mut cap = vec![f64::INFINITY; total + 1];
    let mut seg = vec![0usize; total];
    let mut at = 0;
    for j in 0..np {
        let own = (1.0 - 1e-6) / (1.0 + need[j] * need[j]).sqrt();
        for c in &mut cap[at..=at + sub[j]] {
            *c = c.min(own);
        }
        seg[at..at + sub[j]].iter_mut().for_each(|s| *s = j);
        at += sub[j];
    }
    cap[0] = cap[0].min((1.0 - 1e-6) / cap_need[0]);
    cap[total] = cap[total].min((1.0 - 1e-6) / cap_need[1]);
    let h = |s: usize| (ts[seg[s] + 1] - ts[seg[s]]) / sub[seg[s]] as f64;
    let mut r = cap.clone();
    for s in 0..total {
        let j = seg[s];
        r[s + 1] = r[s + 1].min(rise_to(r[s], need[j], most_psi[j], h(s), target));
    }
    for s in (0..total).rev() {
        let j = seg[s];
        r[s] = r[s].min(rise_to(r[s + 1], need[j], most_psi[j], h(s), target));
    }
    let mut knots = [0.0f32; MAX_KNOTS];
    for (kn, &v) in knots.iter_mut().zip(&r) {
        *kn = down(v);
    }
    // The check, on the numbers the field will read.
    for s in 0..total {
        let j = seg[s];
        let (r0, r1) = (f64::from(knots[s]), f64::from(knots[s + 1]));
        let hi = r0.max(r1);
        let rise = (r1 - r0).abs() / h(s);
        let lhs = hi * hi + (hi * need[j] + most_psi[j] * rise) * (hi * need[j] + most_psi[j] * rise);
        if !(r0 > 0.0 && r1 > 0.0 && lhs <= 1.0 - 1e-9) {
            return None;
        }
    }
    if !(f64::from(knots[0]) * cap_need[0] <= 1.0 && f64::from(knots[total]) * cap_need[1] <= 1.0) {
        return None;
    }
    let mut base = 0usize;
    for (j, p) in pieces.iter_mut().take(np).enumerate() {
        p.sub = sub[j] as u8;
        p.base = base as u8;
        base += sub[j];
    }
    let least = knots[..=total].iter().copied().fold(f32::INFINITY, f32::min);
    Some((knots, up(1.0 / f64::from(least))))
}

fn egg(bones: &[Bone], swell: &Swell, index: usize) -> Result<Egg, CaroError> {
    let err = |code, measured: Option<f64>, limits| fail(code, Some(swell.bone), Some(index), measured, limits);
    let Some(bone) = bones.get(swell.bone) else {
        return Err(fail("swell_bone", None, Some(index), Some(swell.bone as f64), Some((0.0, bones.len() as f32 - 1.0))));
    };
    if !(in_extent(bone.head) && in_extent(bone.tail)) {
        return Err(err("bone_extent", None, Some((-EXTENT, EXTENT))));
    }
    if !(swell.at[0] >= ALONG.0 && swell.at[0] <= ALONG.1) {
        return Err(err("swell_along", Some(f64::from(swell.at[0])), Some(ALONG)));
    }
    for &o in &swell.at[1..] {
        if o.is_nan() || o.abs() > OFFSET {
            return Err(err("swell_offset", Some(f64::from(o)), Some((-OFFSET, OFFSET))));
        }
    }
    for &r in &swell.radii {
        if !(r >= SIZE.0 && r <= SIZE.1) {
            return Err(err("swell_size", Some(f64::from(r)), Some(SIZE)));
        }
    }
    let (frame, length) = frame_of(bone);
    let at = d3(swell.at);
    let mut o = d3(bone.head);
    for (c, axis) in [at[0] * length, at[1], at[2]].into_iter().zip(frame) {
        o = [o[0] + c * axis[0], o[1] + c * axis[1], o[2] + c * axis[2]];
    }
    let inv = swell.radii.map(|r| 1.0 / r);
    // The ellipsoid evaluated is the one of half axes 1 / inv: least at most its least, most
    // at least its greatest (7.4).
    let axes = inv.map(|i| 1.0 / f64::from(i));
    let least = down(axes[0].min(axes[1]).min(axes[2]));
    let most = up(axes[0].max(axes[1]).max(axes[2]) * (1.0 + 1e-6));
    Ok(Egg { origin: f3(o), frame: frame.map(f3), inv, least, most })
}

/// Which end of a bone meets a joint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Head,
    Tail,
}

/// Two bones that meet end to end (DISTANCE_FIELDS.md 7.8): bone `bones[0]` at its end
/// `ends[0]` and bone `bones[1]` at `ends[1]`. `smooth` is the joint's own width where its body
/// says so (at most the body's, and at most the smaller reach of the two bones); else the width
/// falls from the body's as the two bones come into line ([`bend_share`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub bones: [usize; 2],
    pub ends: [End; 2],
    pub smooth: Option<f32>,
}

/// How fast the width may change a metre (7.8's `Λ`): the joined field is divided by `1 + Λ/2`
/// wherever a joint's width is under the body's.
pub const WIDTH_SLOPE: f32 = 0.5;
/// The width at which the seams' widths and the body's are joined (7.8, softened), as a share
/// of the body's: 7.9's join of them dips under the least by up to half this width, so where two
/// seams of nearly one width overlap (the biped's spine and chest joints) the half of the body's
/// width it was took a width of 4 mm to under 0.1 mm, and the bend there kept a break of about
/// 4 degrees; an eighth leaves at least 3 mm of it.
pub const WIDTH_SOFT: f32 = 0.125;
/// The bend (degrees) from which a joint has the body's whole width; under it the width falls
/// smoothly to nothing at a straight joint ([`bend_share`]).
pub const FULL_BEND: f64 = 40.0;
/// `1 − cos FULL_BEND`.
const FULL_BEND_ONE_LESS_COS: f64 = 1.0 - 0.766_044_443_118_978;

/// The share of the body's width a joint takes when its two bones run on from one another at
/// `cos_bend` (the cosine of the angle `θ` between the one's direction into the joint and the
/// other's out of it: 1 straight on): `s(u)`, `u = θ / 40°` held to `[0, 1]`, `s` the smooth
/// step `u² (3 − 2u)`. 0 straight on, 1 from 40 degrees of bend. (`u` grows with the angle
/// itself: a share that grew with `1 − cos θ` left a joint bent by a few degrees nearly no
/// width, and the union's crease of that angle round it.)
pub fn bend_share(cos_bend: f64) -> f64 {
    angle_share(dmath::acos_f64(cos_bend.clamp(-1.0, 1.0)))
}

/// [`bend_share`] of an angle in radians.
fn angle_share(radians: f64) -> f64 {
    let u = (radians / (FULL_BEND * dmath::PI / 180.0)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// The angle (radians) at which the two bones' own surfaces cross near a joint bent by
/// `theta` (7.8, "Where a tapering run bends"): `√(θ² + 2 (1 + σ²) |A′| θ (R/m)²)` with the
/// greater of the two ends' (`tilt[s]` an end's cap `σ` and its section `[A, B]`; `|A′| =
/// |σ| / min(q, 1)`, `R` and `m` the greater and the lesser half size). A tapering bone tilted
/// by `θ` moves its surface at the joint by `|A′| R θ`, and each end's cap rounds in at about
/// `(1 + σ²) R / m²`, so the two surfaces, alike in slope at the joint, cross where the caps
/// have turned. `θ` itself where neither end tapers.
fn crossing(theta: f64, tilt: [(f32, [f32; 3]); 2]) -> f64 {
    let most = tilt
        .iter()
        .map(|&(sigma, [a, b, c])| {
            let (sigma, a, b, c) = (f64::from(sigma), f64::from(a), f64::from(b), f64::from(c));
            if !(a > 0.0 && b > 0.0 && c > 0.0) {
                return 0.0;
            }
            // 7.12: the greatest and the least of the three half sizes, and the least depth.
            let (big, small) = (a.max(b).max(c), a.min(b).min(c));
            let slope = sigma.abs() / (b.min(c) / a).min(1.0);
            2.0 * (1.0 + sigma * sigma) * slope * (big / small) * (big / small)
        })
        .fold(0.0f64, f64::max);
    (theta * theta + most * theta).sqrt()
}

/// How far apart in size two bones' end sections may be (the greater difference of their half
/// breadths and half depths, over the greater) before a joint between them takes the body's
/// whole width: the engine's own estimate (2026-11-28), not a measured figure.
pub const FULL_STEP: f64 = 0.1;

/// The share of the body's width a joint takes for the step in size between its two bones'
/// sections at the joint (`[A, B]` of each): `s(u)`, `u` the step over [`FULL_STEP`] held to
/// `[0, 1]`. Two bones of one size running straight on need no width (7.8: no ring); a step
/// between them needs one, or the union leaves a crease round it.
pub fn step_share(a: [f32; 2], b: [f32; 2]) -> f64 {
    step_of([a[0], a[1], a[1]], [b[0], b[1], b[1]], 0.0)
}

/// [`step_share`] of two sections as 7.12 has them (`[A, B⁺, B⁻]`), whose middles are `gap`
/// metres apart: a step in place counts as one in size, over the greatest half size.
fn step_of(a: [f32; 3], b: [f32; 3], gap: f64) -> f64 {
    let step = (0..3).filter(|&i| a[i].max(b[i]) > 0.0).map(|i| (f64::from(a[i]) - f64::from(b[i])).abs() / f64::from(a[i].max(b[i]))).fold(0.0f64, f64::max);
    let most = f64::from(a.iter().chain(&b).copied().fold(0.0f32, f32::max));
    let shift = if most > 0.0 { gap / most } else { 0.0 };
    let u = (step.max(shift) / FULL_STEP).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// A bone's section at an end, as 7.12 has it: `[A, B⁺, B⁻]`, and where its middle sits off
/// the bone, in the world (nothing for a centred one).
fn end_form(b: &Bone, e: End) -> Option<([f32; 3], D3)> {
    let j = match e {
        End::Head => 0,
        End::Tail => b.sections.len().checked_sub(1)?,
    };
    let s = b.sections.get(j)?;
    let f = b.forms.get(j);
    let back = f.map_or(s[2], |f| f.back);
    let off = f.map_or([0.0; 2], |f| f.offset);
    let fr = frame_of(b).0;
    let o = [0, 1, 2].map(|c| f64::from(off[0]) * fr[1][c] + f64::from(off[1]) * fr[2][c]);
    Some(([s[1], s[2], back], o))
}

/// 7.1's slopes at the joints that run on: for each bone, the slope of its half breadth `A`
/// (a metre along it) at its first and its last station, 0 where its end is level. A joint
/// runs on where its two bones are bent by under [`FULL_BEND`], their end stations are at the
/// joint, their end sections differ by at most a quarter in each half size, and neither end is
/// in another such joint; its slope is the harmonic mean of the rises of the two pieces beside
/// it along the run (0 where they differ in sign), which both bones take.
fn end_slopes(bones: &[Bone], joints: &[Joint]) -> Vec<[f64; 2]> {
    let mut out = vec![[0.0f64; 2]; bones.len()];
    let side = |e: End| usize::from(e == End::Tail);
    // The rise of `A` a metre from the joint into bone `b` at its end `e`, where its end
    // station is at the joint.
    let rise = |b: &Bone, e: End| -> Option<f64> {
        let s = &b.sections;
        let length = frame_of(b).1;
        if s.len() < 2 || length == 0.0 {
            return None;
        }
        let (end, next) = match e {
            End::Head => (s[0], s[1]),
            End::Tail => (s[s.len() - 1], s[s.len() - 2]),
        };
        let at = if e == End::Head { 0.0 } else { 1.0 };
        (end[0] == at).then(|| (f64::from(next[1]) - f64::from(end[1])) / ((f64::from(next[0]) - f64::from(end[0])).abs() * length))
    };
    let outward = |b: &Bone, e: End| {
        let d = frame_of(b).0[0];
        if e == End::Head { d } else { dscale(d, -1.0) }
    };
    let cos_full = 1.0 - FULL_BEND_ONE_LESS_COS;
    let runs: Vec<&Joint> = joints
        .iter()
        .filter(|j| {
            let (Some(a), Some(b)) = (bones.get(j.bones[0]), bones.get(j.bones[1])) else { return false };
            if a.sections.is_empty() || b.sections.is_empty() || frame_of(a).1 == 0.0 || frame_of(b).1 == 0.0 {
                return false;
            }
            -ddot(outward(a, j.ends[0]), outward(b, j.ends[1])) > cos_full
        })
        .collect();
    let mut count = vec![[0u8; 2]; bones.len()];
    for j in &runs {
        for s in 0..2 {
            count[j.bones[s]][side(j.ends[s])] += 1;
        }
    }
    for j in runs {
        let ([b0, b1], [e0, e1]) = (j.bones, j.ends);
        if count[b0][side(e0)] != 1 || count[b1][side(e1)] != 1 {
            continue;
        }
        let (Some((n0, o0)), Some((n1, o1))) = (end_form(&bones[b0], e0), end_form(&bones[b1], e1)) else { continue };
        if (0..3).any(|i| (n0[i] - n1[i]).abs() > 0.25 * n0[i].max(n1[i])) {
            continue;
        }
        // 7.12: nor where their middles are a quarter of their size apart.
        if dlen(dsub(o0, o1)) > 0.25 * f64::from(n0.iter().chain(&n1).copied().fold(0.0f32, f32::max)) {
            continue;
        }
        let (Some(r0), Some(r1)) = (rise(&bones[b0], e0), rise(&bones[b1], e1)) else { continue };
        // Along the run, from the first bone through the joint into the second.
        let (p0, p1) = (-r0, r1);
        if p0 * p1 <= 0.0 {
            continue;
        }
        let run = 2.0 * p0 * p1 / (p0 + p1);
        // Outward of the first bone the slope is `run`, outward of the second `−run`; a head's
        // outward is back along the bone.
        let along = |e: End, outward: f64| if e == End::Tail { outward } else { -outward };
        out[b0][side(e0)] = along(e0, run);
        out[b1][side(e1)] = along(e1, -run);
    }
    out
}

/// The joints of a skeleton (`parents[i]` the parent of bone `i`): a bone and its parent where
/// the child's head is at the parent's tail (or head), and two children of one parent whose
/// heads are at one place; "at" is within a quarter of the smaller reach of the two. Bones
/// without flesh, and bones shorter than [`LEAST_LENGTH`], meet nothing.
pub fn joints_of(bones: &[Bone], parents: &[Option<usize>]) -> Vec<Joint> {
    let reach = |b: &Bone| b.sections.iter().enumerate().map(|(j, s)| s[1].max(s[2]).max(b.forms.get(j).map_or(0.0, |f| f.back))).fold(0.0f32, f32::max);
    let long = |b: &Bone| !b.sections.is_empty() && frame_of(b).1 > 0.0;
    let near = |p: V3, q: V3, tol: f32| {
        let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= tol
    };
    let mut out = Vec::new();
    for (i, b) in bones.iter().enumerate() {
        let Some(Some(p)) = parents.get(i) else { continue };
        let Some(pb) = bones.get(*p) else { continue };
        if !(long(b) && long(pb)) {
            continue;
        }
        let tol = 0.25 * reach(b).min(reach(pb));
        if near(b.head, pb.tail, tol) {
            out.push(Joint { bones: [*p, i], ends: [End::Tail, End::Head], smooth: None });
        } else if near(b.head, pb.head, tol) {
            out.push(Joint { bones: [*p, i], ends: [End::Head, End::Head], smooth: None });
        }
    }
    for (i, b) in bones.iter().enumerate() {
        for (k, c) in bones.iter().enumerate().skip(i + 1) {
            let (Some(pi), Some(pk)) = (parents.get(i).copied().flatten(), parents.get(k).copied().flatten()) else { continue };
            if pi != pk || !(long(b) && long(c)) {
                continue;
            }
            if near(b.head, c.head, 0.25 * reach(b).min(reach(c))) {
                out.push(Joint { bones: [i, k], ends: [End::Head, End::Head], smooth: None });
            }
        }
    }
    out
}

/// Where a joint's width is less than the body's (7.8): a disc about the joint, square to the
/// line the two bones run on, of radius `radius` and half thickness `half`; the width there is
/// `width`, and `width + Λ d` at a distance `d` from it. `ball` holds every point where that is
/// under the body's width, with room to spare for rounding.
#[derive(Clone, Copy, Debug)]
struct Seam {
    centre: V3,
    normal: V3,
    half: f32,
    radius: f32,
    width: f32,
    ball: f32,
    /// The distance over which the width starts to rise (the body's smoothing width).
    soft: f32,
    /// The parts of the joint's two bones, and the group they are in (7.8: the bones of the
    /// joints that run on are one group, and the seam's width is that group's alone).
    pair: [u8; 2],
    group: u8,
}

impl Seam {
    /// The seam's width at `x`, or `None` where it is the body's or more.
    #[inline]
    fn at(&self, x: V3) -> Option<f32> {
        let d = [x[0] - self.centre[0], x[1] - self.centre[1], x[2] - self.centre[2]];
        let r2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        if r2 > self.ball * self.ball {
            return None;
        }
        let z = d[0] * self.normal[0] + d[1] * self.normal[1] + d[2] * self.normal[2];
        let rho = (r2 - z * z).max(0.0).sqrt();
        let (dz, dr) = ((z.abs() - self.half).max(0.0), (rho - self.radius).max(0.0));
        let d = (dz * dz + dr * dr).sqrt();
        // `φ(d)`: level at the seam, then the distance less half the softening (7.8: so that
        // the width has a continuous slope where it starts to rise).
        let soft = if d < self.soft { d * d / (2.0 * self.soft) } else { d - 0.5 * self.soft };
        Some(self.width + WIDTH_SLOPE * soft)
    }
}

/// Most joints in one body.
pub const MAX_SEAMS: usize = 128;
/// Most seams in one group (7.8 (1)): a group's width joins the body's and every seam of the
/// group whose ball holds the point, at most [`MAX_PARTS`] values; a body that would give a
/// group more is refused (`group_seams`), so that no seam's width is ever left out.
pub const MAX_GROUP_SEAMS: usize = MAX_PARTS - 1;

/// The seams of `joints` (7.8): of each whose width is under the body's `smooth`, the disc
/// about it and its ball, worked out in `f64` and rounded the safe way.
fn make_seams(bones: &[Bone], parts: &[Part], of: &[PartOf], joints: &[Joint], smooth: f32) -> Result<Vec<Seam>, CaroError> {
    if joints.len() > MAX_SEAMS {
        return Err(fail("too_many_joints", None, None, Some(joints.len() as f64), Some((0.0, MAX_SEAMS as f32))));
    }
    let mut out = Vec::new();
    let k = f64::from(smooth);
    for j in joints {
        let mut reach = 0.0f64;
        let mut ends = [[0.0f64; 3]; 2];
        let mut outward = [[0.0f64; 3]; 2];
        let mut pair = [0u8; 2];
        let mut size = [[0.0f32; 3]; 2];
        let mut middle = [[0.0f64; 3]; 2];
        let mut tilt = [(0.0f32, [0.0f32; 3]); 2];
        for s in 0..2 {
            let b = j.bones[s];
            let Some(bone) = bones.get(b) else {
                return Err(fail("joint_bone", Some(b), None, Some(b as f64), Some((0.0, bones.len() as f32 - 1.0))));
            };
            let at = of.iter().position(|o| *o == PartOf::Bone(b));
            let Some(Part::Bone(shaft)) = at.map(|p| &parts[p]) else {
                return Err(fail("joint_flesh", Some(b), None, None, None));
            };
            pair[s] = at.map_or(0, |p| p as u8);
            let (frame, length) = frame_of(bone);
            if length == 0.0 {
                return Err(fail("joint_point", Some(b), None, None, None));
            }
            reach = reach.max(f64::from(shaft.radius));
            // The section at the station nearest the joint.
            (size[s], middle[s]) = end_form(bone, j.ends[s]).unwrap_or(([0.0; 3], [0.0; 3]));
            tilt[s] = (shaft.cap[usize::from(j.ends[s] == End::Tail)], size[s]);
            (ends[s], outward[s]) = match j.ends[s] {
                End::Head => (d3(bone.head), frame[0]),
                End::Tail => (d3(bone.tail), dscale(frame[0], -1.0)),
            };
        }
        let own = match j.smooth {
            Some(w) => {
                let most = k.min(reach);
                if !(f64::from(w) >= 0.0 && f64::from(w) <= most) {
                    return Err(fail("joint_smooth", Some(j.bones[1]), None, Some(f64::from(w)), Some((0.0, most as f32))));
                }
                f64::from(w)
            }
            // It falls as the two run on from one another (their outward directions opposite),
            // with the angle at which their surfaces cross (the bend's, more where a run tapers),
            // and rises again with a step in size between them at the joint (7.8).
            None => {
                let theta = dmath::acos_f64((-ddot(outward[0], outward[1])).clamp(-1.0, 1.0));
                k * angle_share(crossing(theta, tilt)).max(step_of(size[0], size[1], dlen(dsub(middle[0], middle[1]))))
            }
        };
        if own >= k {
            continue;
        }
        let centre = dscale([ends[0][0] + ends[1][0], ends[0][1] + ends[1][1], ends[0][2] + ends[1][2]], 0.5);
        let line = dsub(outward[1], outward[0]);
        let normal = if dlen(line) > 1e-3 { dscale(line, 1.0 / dlen(line)) } else { outward[1] };
        let gap = dlen(dsub(ends[0], ends[1]));
        let radius = reach + k + gap;
        let half = f64::from(WIDTH_SLOPE) * reach + gap;
        // Past the ball every point's width is the body's: there the seam's is at least `K`
        // and a half again, out of its softened join with `K` (7.8: `φ` loses half the softening).
        let ball = ((half * half + radius * radius).sqrt() + ((1.0 + f64::from(WIDTH_SOFT)) * k - own) / f64::from(WIDTH_SLOPE) + 0.5 * k) * (1.0 + 1e-3) + 1e-6;
        out.push(Seam { centre: f3(centre), normal: f3(normal), half: up(half), radius: up(radius), width: down(own), ball: up(ball), soft: smooth, pair, group: 0 });
    }
    Ok(out)
}

/// How many cuts each of a bone's pieces is read in for 7.16 (i) (B)'s ratio. On each cut every
/// profile's least and greatest are found in closed form ([`value_span_on`]), so the bound holds
/// between the stations as at them; more cuts only tighten it.
const RATIO_CUTS: usize = 64;

/// The relative spare a bone's `μ_i` carries for its `f64` roundings (as (A)'s `R₀` did), before
/// it is rounded up to an `f32`.
const RATIO_SPARE: f64 = 1e-6;

/// The least and the greatest of a Hermite piece on `[f0, f1]` within `[0, 1]`, in `f64` (at an
/// end of the cut or where its slope is nothing), with [`value_span`]'s spare.
fn value_span_on(c: [f32; 4], f0: f64, f1: f64) -> (f64, f64) {
    let [y0, y1, m0, m1] = c.map(f64::from);
    let at = |f: f64| {
        let g = 1.0 - f;
        (1.0 + 2.0 * f) * g * g * y0 + f * f * (3.0 - 2.0 * f) * y1 + f * g * g * m0 - f * f * g * m1
    };
    let (c2, c1, c0) = (6.0 * y0 + 3.0 * m0 - 6.0 * y1 + 3.0 * m1, -6.0 * y0 - 4.0 * m0 + 6.0 * y1 - 2.0 * m1, m0);
    let (a, b) = (at(f0), at(f1));
    let (mut lo, mut hi) = (a.min(b), a.max(b));
    let mut look = |f: f64| {
        if f > f0 && f < f1 {
            let v = at(f);
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    if c2 != 0.0 {
        let disc = c1 * c1 - 4.0 * c2 * c0;
        if disc >= 0.0 {
            let r = disc.sqrt();
            look((-c1 + r) / (2.0 * c2));
            look((-c1 - r) / (2.0 * c2));
        }
    } else if c1 != 0.0 {
        look(-c0 / c1);
    }
    (lo - 1e-12 * lo.abs(), hi + 1e-12 * hi.abs())
}

/// 7.16 (i) (B): a bone's `μ_i = L · max(sup_t M(t) / m(t), max_e κ_e M_e / m_e)` from P6's
/// per-piece bound, in `f64` before its rounding. On each cut of each piece `M / m` is at most
/// `max(1, Q) / min(1, q_min)` where the squareness is 2 all along and `√(1 + Q²) / min(1,
/// q_min)` elsewhere (7.12: the section lies in its box, each half of a round one in half an
/// ellipse), `Q` and `q_min` the greatest and least of `q⁺` and `q⁻` on the cut; past each end
/// its `κ` (7.3's tilted cap, [`cap_kappa`]) times its section's. `L` is the bone's divisor
/// (one over its least knot under 7.13).
fn bone_ratio(b: &Shaft) -> f64 {
    let faults = group_faults();
    let pieces = b.count.saturating_sub(1).max(1);
    let quotient = |round: bool, qlo: f64, qhi: f64| {
        let most = if round { qhi.max(1.0) } else { (1.0 + qhi * qhi).sqrt() };
        most / qlo.min(1.0)
    };
    let both = |p: &Piece, f0: f64, f1: f64| {
        let (qlo, qhi) = value_span_on(p.q, f0, f1);
        if b.plain || faults.back_dropped {
            return (qlo, qhi);
        }
        let (blo, bhi) = value_span_on(p.qb, f0, f1);
        (qlo.min(blo), qhi.max(bhi))
    };
    let round_at = |p: &Piece, f: Option<usize>| match (b.plain, f) {
        (true, _) => b.gauge == Gauge::Two,
        (false, Some(e)) => p.p[e] == 2.0,
        (false, None) => p.p == [2.0, 2.0, 0.0, 0.0],
    };
    let mut most = 0.0f64;
    for p in &b.pieces[..pieces] {
        let round = round_at(p, None);
        if faults.ratio_at_stations {
            for f in [0.0, 1.0] {
                let (lo, hi) = both(p, f, f);
                most = most.max(quotient(round, lo, hi));
            }
            continue;
        }
        for s in 0..RATIO_CUTS {
            let (lo, hi) = both(p, s as f64 / RATIO_CUTS as f64, (s + 1) as f64 / RATIO_CUTS as f64);
            most = most.max(quotient(round, lo, hi));
        }
    }
    for (side, (j, e)) in [(0usize, 0usize), (pieces - 1, 1usize)].into_iter().enumerate() {
        let p = &b.pieces[j];
        let kappa = if faults.kappa_dropped { 1.0 } else { cap_kappa(b.cap[side], b.cap_one[side]) };
        let (q, qb) = (f64::from(p.q[e]), f64::from(if b.plain || faults.back_dropped { p.q[e] } else { p.qb[e] }));
        most = most.max(kappa * quotient(round_at(p, Some(e)), q.min(qb), q.max(qb)));
    }
    f64::from(b.lip) * most
}

/// 7.3's tilted cap's `κ` from the numbers the field itself uses: past the end the cap's value
/// in a direction at `cos φ = c` from the axis is `√(one c² + 1 − c²) − σ c` of the distance
/// (`one` the stored `1 + σ²`, at least 1), least on the axis where `σ > 0`, so `κ = 1 / (√one − σ)`
/// (`σ⁺ + √(1 + σ⁺²)` when `one` is exact), and 1 where `σ ≤ 0`. Infinite where the stored
/// numbers leave no room (the safe ratio is then used).
fn cap_kappa(sigma: f32, one: f32) -> f64 {
    let (sigma, one) = (f64::from(sigma), f64::from(one));
    if sigma <= 0.0 {
        return 1.0;
    }
    let room = one.sqrt() - sigma;
    if room > 0.0 { 1.0 / room } else { f64::INFINITY }
}

/// A part's ratio for 7.16: `(μ_i, the safe ratio, β_i)`, from its stored numbers before the
/// reach is widened. A bone's `μ_i` is P6's per-piece bound ([`bone_ratio`], with a spare of
/// 10⁻⁶ for its `f64` roundings, rounded up), never above the safe ratio of 7.16 (i) (A), `L R₀ / m_min`
/// (rounded up; `L` its divisor, one over its least knot under 7.13); its `β_i` is `m_min / L`
/// (rounded down). A swell's both ratios are `r_max / r_min`, and it has no `β`. At least 1.
fn part_ratio(p: &Part) -> (f32, f32, f32) {
    match p {
        Part::Bone(b) => {
            let safe = up(f64::from(b.lip) * f64::from(b.radius) / f64::from(b.least)).max(1.0);
            let raw = bone_ratio(b);
            let piece = if group_faults().ratio_inward { down(raw) } else { up(raw * (1.0 + RATIO_SPARE)) };
            (piece.min(safe).max(1.0), safe, down(f64::from(b.least) / f64::from(b.lip)))
        }
        Part::Egg(e) => {
            let mu = up(f64::from(e.most) / f64::from(e.least)).max(1.0);
            (mu, mu, f32::INFINITY)
        }
    }
}

/// Each part's named group, and each named group's facts.
type Named = (Vec<Option<usize>>, Vec<GroupFacts>);

/// 7.16's named groups checked and measured: each part's named group (an index into `groups`),
/// and each group's facts (its index the least of its parts). Refusals: `group_width`,
/// `group_empty`, `group_part_unknown` (no bone or swell of that index), `group_part_no_flesh`
/// (a bone with no sections), `group_part_twice` (twice in one group), `group_part_in_two`
/// (`other` the group it is already in), `group_regime` (B7); `group_seam_across` is the
/// build's, once seams are made.
fn name_groups(parts: &[Part], of: &[PartOf], bones: usize, groups: &[Group], smooth: f32) -> Result<Named, CaroError> {
    let mut named_of: Vec<Option<usize>> = vec![None; parts.len()];
    let mut facts = Vec::with_capacity(groups.len());
    let who = |m: PartOf| match m {
        PartOf::Bone(b) => (Some(b), None),
        PartOf::Swell(s) => (None, Some(s)),
    };
    for (gi, g) in groups.iter().enumerate() {
        if !(g.width >= 0.0 && g.width <= smooth) {
            return Err(CaroError { group: Some(gi), ..fail("group_width", None, None, Some(f64::from(g.width)), Some((0.0, smooth))) });
        }
        if g.members.is_empty() {
            return Err(CaroError { group: Some(gi), ..fail("group_empty", None, None, None, None) });
        }
        // The greatest ratio, and the least part that has it (so that the order given does not
        // matter).
        let (mut least, mut ratio, mut ratio_part, mut safe_ratio) = (usize::MAX, 1.0f32, usize::MAX, 1.0f32);
        let mut ratios = Vec::with_capacity(g.members.len());
        for &m in &g.members {
            let (bone, swell) = who(m);
            let Some(p) = of.iter().position(|o| *o == m) else {
                let code = if matches!(m, PartOf::Bone(b) if b < bones) { "group_part_no_flesh" } else { "group_part_unknown" };
                return Err(CaroError { group: Some(gi), ..fail(code, bone, swell, None, None) });
            };
            match named_of[p] {
                Some(other) if other == gi => return Err(CaroError { group: Some(gi), ..fail("group_part_twice", bone, swell, None, None) }),
                Some(other) => return Err(CaroError { group: Some(gi), other: Some(other as u32), ..fail("group_part_in_two", bone, swell, None, None) }),
                None => {}
            }
            named_of[p] = Some(gi);
            least = least.min(p);
            let (mu, safe, beta) = part_ratio(&parts[p]);
            let mu = if group_faults().ratio_one { 1.0 } else { mu };
            if mu > ratio || (mu == ratio && p < ratio_part) {
                (ratio, ratio_part) = (mu, p);
            }
            safe_ratio = safe_ratio.max(safe);
            ratios.push(MemberRatio { part: p, ratio: mu, safe, beta });
        }
        ratios.sort_by_key(|r| r.part);
        let value_width = if group_faults().kg_up { up(f64::from(g.width) / f64::from(ratio)) } else { down(f64::from(g.width) / f64::from(ratio)) };
        let active = g.members.len() >= 2;
        if active {
            // B7: `3 k_g / 2` at most each member's `β_i`, so that Lemma 2 holds (M1, M2).
            for &m in &g.members {
                let p = of.iter().position(|o| *o == m).unwrap_or(0);
                let beta = ratios.iter().find(|r| r.part == p).map_or(f32::INFINITY, |r| r.beta);
                if f64::from(value_width) * 1.5 > f64::from(beta) {
                    let (bone, swell) = who(m);
                    return Err(CaroError { group: Some(gi), ..fail("group_regime", bone, swell, Some(1.5 * f64::from(value_width)), Some((0.0, beta))) });
                }
            }
        }
        // A group of one is inert (7.16 (c)): no `k_g`.
        facts.push(GroupFacts { group: least as u8, members: g.members.len(), width: g.width, ratio, ratio_part, value_width: active.then_some(value_width), safe_ratio, parts: ratios });
    }
    Ok((named_of, facts))
}

/// Seeded faults of 7.16's plumbing, for the seeds' tests only.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GroupFaults {
    /// The two levels chosen by the seams alone, as before 7.16.
    pub on_seams: bool,
    /// A named group's seams softened at an eighth of the body's width, not of its own.
    pub soft_at_k: bool,
    /// The outer join at the least group's width, not the body's.
    pub outer_at_group: bool,
    /// [`Flesh::with_keep`]'s reach chosen by the seams alone.
    pub keep_on_seams: bool,
    /// [`Flesh::shares`]' base widths left at the body's.
    pub shares_base_k: bool,
    /// Review 7's S1: every part's ratio taken as 1.
    pub ratio_one: bool,
    /// Review 7's S2: every seamed group's base the least named base.
    pub base_least: bool,
    /// Review 7's S3: [`Carnis`]' key without the named groups.
    pub key_plain: bool,
    /// Review 7's S4: the range's fall chosen by the seams alone.
    pub fall_on_seams: bool,
    /// Review 7's S5: `k_g` rounded up.
    pub kg_up: bool,
    /// (B): a bone's ratio read at its stations only, not between them.
    pub ratio_at_stations: bool,
    /// (B): a bone's ratio rounded down (inward), with no spare.
    pub ratio_inward: bool,
    /// (B): a formed bone's ratio read without its back (`q⁻` left out).
    pub back_dropped: bool,
    /// (B): `κ` past a tilted end taken as 1 (review 8).
    pub kappa_dropped: bool,
}

#[cfg(test)]
thread_local! {
    static GROUP_FAULTS: std::cell::Cell<GroupFaults> = const {
        std::cell::Cell::new(GroupFaults {
            on_seams: false,
            soft_at_k: false,
            outer_at_group: false,
            keep_on_seams: false,
            shares_base_k: false,
            ratio_one: false,
            base_least: false,
            key_plain: false,
            fall_on_seams: false,
            kg_up: false,
            ratio_at_stations: false,
            ratio_inward: false,
            back_dropped: false,
            kappa_dropped: false,
        })
    };
}

#[cfg(test)]
static GROUP_FAULTS_ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[inline]
fn group_faults() -> GroupFaults {
    #[cfg(test)]
    {
        if GROUP_FAULTS_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return GroupFaults::default();
        }
        GROUP_FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        GroupFaults::default()
    }
}

/// Runs `f` with 7.16's faults set to `faults` (the seeds' tests).
#[cfg(test)]
pub(crate) fn with_group_faults<R>(faults: GroupFaults, f: impl FnOnce() -> R) -> R {
    GROUP_FAULTS_ACTIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let old = GROUP_FAULTS.with(|c| c.replace(faults));
    struct Restore(GroupFaults);
    impl Drop for Restore {
        fn drop(&mut self) {
            GROUP_FAULTS.with(|c| c.set(self.0));
            GROUP_FAULTS_ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _restore = Restore(old);
    f()
}

/// 7.8's groups: the parts joined through seams, starting from `seed` (7.16: each part of a
/// named group in its least part's group, every other part its own); each part in the group of
/// the least part it is joined to so, and each seam told its group.
fn make_groups(seed: Vec<u8>, seams: &mut [Seam]) -> Vec<u8> {
    let mut group = seed;
    loop {
        let mut moved = false;
        for s in seams.iter() {
            let [a, b] = s.pair.map(usize::from);
            let least = group[a].min(group[b]);
            if group[a] != least || group[b] != least {
                let (ga, gb) = (group[a], group[b]);
                group.iter_mut().filter(|g| **g == ga || **g == gb).for_each(|g| *g = least);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    for s in seams.iter_mut() {
        s.group = group[usize::from(s.pair[0])];
    }
    group
}

/// 7.6's `ε` in `f32` for the held level `t` and the width `k`: at least
/// `(t + 3k/2 + 2⁻¹⁴ k) / (1 − 2⁻¹⁴)` where the parts are joined at one level, and
/// `(t + 7k/2 + 2⁻¹³ k) / (1 − 2⁻¹³)` where groups are joined first (7.9, the cull).
fn cull_reach(t: f64, k: f64, grouped: bool) -> f32 {
    let slack = f64::from(SLACK);
    if grouped {
        up((t + 3.5 * k + 2.0 * slack * k) / (1.0 - 2.0 * slack))
    } else {
        up((t + 1.5 * k + slack * k) / (1.0 - slack))
    }
}

/// A body's flesh: its bones' and swells' fields joined (DISTANCE_FIELDS.md 7.5), culled
/// exactly (7.6), with a width that falls at straight joints (7.8).
#[derive(Clone, Debug)]
pub struct Flesh {
    parts: Vec<Part>,
    of: Vec<PartOf>,
    /// Each part's bone: its own for a bone's, the bone it sits on for a swell's (`Swell::bone`).
    on: Vec<usize>,
    smooth: f32,
    keep: f32,
    reach: f32,
    scale: f32,
    seams: Vec<Seam>,
    /// Each part's group (7.8): its own index where no seam joins it.
    group: Vec<u8>,
    /// 7.9's `1 + Λ/2` where any seam narrows the width, else 1: what the joined value is
    /// divided by.
    div: f32,
    /// How far the join can fall below the least value: `K/2` at one level, `K` where groups
    /// are joined first (7.9).
    fall: f32,
    /// Whether groups are joined first (7.9, 7.16): the body has a seam or a named group of two
    /// or more parts.
    two_levels: bool,
    /// Each group's base width (indexed by group): the body's `K`, or a named group's `k_g`
    /// (7.16).
    base: [f32; MAX_PARTS],
    /// The groups the body was given (7.16), in the order given.
    named: Vec<GroupFacts>,
    /// Each part's frame facts (its bone's, for a swell): read only by the enclosure of the
    /// exact field (`crate::inclusio`), never by the field.
    facts: Vec<Facts>,
}

impl Flesh {
    /// The flesh of `bones` (those with sections) and `swells`, joined with width `smooth`,
    /// culled exactly below `keep` (7.6's `T`).
    pub fn new(bones: &[Bone], swells: &[Swell], smooth: f32, keep: f32) -> Result<Flesh, CaroError> {
        Flesh::jointed(bones, swells, smooth, keep, &[])
    }

    /// [`Flesh::new`], with the width at each of `joints` falling as its two bones come into
    /// line (7.8; [`joints_of`] finds a skeleton's).
    pub fn jointed(bones: &[Bone], swells: &[Swell], smooth: f32, keep: f32, joints: &[Joint]) -> Result<Flesh, CaroError> {
        Flesh::with_groups(bones, swells, smooth, keep, joints, &[])
    }

    /// [`Flesh::jointed`], with `groups` each joined at a metric width of its own
    /// (DISTANCE_FIELDS.md 7.16): refused `group_width` (a width not in `[0, K]`), `group_empty`
    /// (a group of none), `group_part_unknown`, `group_part_no_flesh`, `group_part_twice` and
    /// `group_part_in_two` (a member that is no part, a bone with no flesh, a part twice in one
    /// group, a part in two groups, the other as `other`), `group_seam_across` (a seam between a
    /// part of a named group of two or more and a part outside it (a group of one is inert), naming both bones, the second as `other`: give
    /// that joint `Joint::smooth = K`) and
    /// `group_regime` (7.16's B7: `3 k_g / 2` over a member's `m_min / L`). With no group, the body is [`Flesh::jointed`]'s
    /// bit for bit.
    pub fn with_groups(bones: &[Bone], swells: &[Swell], smooth: f32, keep: f32, joints: &[Joint], groups: &[Group]) -> Result<Flesh, CaroError> {
        if !(smooth >= SMOOTH.0 && smooth <= SMOOTH.1) {
            return Err(fail("smooth", None, None, Some(f64::from(smooth)), Some(SMOOTH)));
        }
        if !(keep >= KEEP.0 && keep <= KEEP.1) {
            return Err(fail("keep", None, None, Some(f64::from(keep)), Some(KEEP)));
        }
        if swells.len() > MAX_SWELLS {
            return Err(fail("too_many_swells", None, None, Some(swells.len() as f64), Some((0.0, MAX_SWELLS as f32))));
        }
        let fleshed = bones.iter().filter(|b| !b.sections.is_empty()).count();
        if fleshed + swells.len() > MAX_PARTS {
            return Err(fail("too_many_parts", None, None, Some((fleshed + swells.len()) as f64), Some((1.0, MAX_PARTS as f32))));
        }
        let slopes = end_slopes(bones, joints);
        let mut parts = Vec::new();
        let mut of = Vec::new();
        for (i, b) in bones.iter().enumerate() {
            if !b.sections.is_empty() {
                parts.push(Part::Bone(shaft(b, i, slopes[i])?));
                of.push(PartOf::Bone(i));
            }
        }
        for (i, s) in swells.iter().enumerate() {
            parts.push(Part::Egg(egg(bones, s, i)?));
            of.push(PartOf::Swell(i));
        }
        let on: Vec<usize> = of
            .iter()
            .map(|o| match *o {
                PartOf::Bone(b) => b,
                PartOf::Swell(k) => swells[k].bone,
            })
            .collect();
        // (Every part's bone exists: `egg` refused a swell on a bone that does not.)
        let facts: Vec<Facts> = on.iter().map(|&b| frame_and_facts(&bones[b]).2).collect();
        // 7.16: each named group's members, width and ratio, from the parts' stored numbers
        // before the reach is widened (`R₀`).
        let (named_of, named) = name_groups(&parts, &of, bones.len(), groups, smooth)?;
        // Each part's reach widened so that within `2K` of its surface, outside, its field is
        // its own and not the capsule's (7.9, "Where the capsule takes over"): the capsule's
        // break of slope then lies beyond where any join acts; at most `4K` wider, so that a
        // very flat part does not reach far (it then keeps its own field to a value of
        // `4K / (L R / m_min − 1)`).
        let k2 = 2.0 * f64::from(smooth);
        for p in &mut parts {
            match p {
                Part::Bone(b) => {
                    let spread = f64::from(b.lip) * f64::from(b.radius) / f64::from(b.least) - 1.0;
                    b.radius = up((f64::from(b.radius) + k2 * spread.clamp(0.0, 2.0)) * (1.0 + 1e-6));
                }
                Part::Egg(e) => {
                    let spread = f64::from(e.most) / f64::from(e.least) - 1.0;
                    e.most = up((f64::from(e.most) + k2 * spread.clamp(0.0, 2.0)) * (1.0 + 1e-6));
                }
            }
        }
        if parts.is_empty() {
            return Err(fail("no_flesh", None, None, None, None));
        }
        let (t, k) = (f64::from(keep), f64::from(smooth));
        let size = |v: V3| v[0].abs() + v[1].abs() + v[2].abs();
        let widest = parts.iter().map(|p| f64::from(size(p.origin())) + f64::from(p.reach_of())).fold(0.0f64, f64::max);
        let scale = up(widest + 9.0 * k + t);
        let mut seams = make_seams(bones, &parts, &of, joints, smooth)?;
        // 7.16: a seam across a named group's border is refused (its joint is to be given the
        // body's width, so that it makes no seam). A named group of one part is inert (7.16
        // (c)): it has no inside to keep apart, and its part is read as in no named group here.
        let acting = |i: usize| named_of[i].filter(|&g| named[g].members >= 2);
        for s in &seams {
            let [a, b] = s.pair.map(usize::from);
            if acting(a) != acting(b) {
                let g = acting(a).or(acting(b));
                // Both bones named: `bone` the one, `other` the other.
                return Err(CaroError { group: g, other: Some(on[b] as u32), ..fail("group_seam_across", Some(on[a]), None, None, None) });
            }
        }
        let mut seed: Vec<u8> = (0..parts.len()).map(|i| i as u8).collect();
        for (i, slot) in seed.iter_mut().enumerate() {
            if let Some(g) = named_of[i] {
                *slot = named[g].group;
            }
        }
        let group = make_groups(seed, &mut seams);
        // 7.8 (1) holds only where every seam of a group can be joined into its width.
        let mut count = [0usize; MAX_PARTS];
        for s in &seams {
            count[usize::from(s.group)] += 1;
        }
        if let Some(g) = count.iter().position(|&c| c > MAX_GROUP_SEAMS) {
            // A seam joins two bones, so a group with seams is named by a bone.
            let first = match of[g] {
                PartOf::Bone(b) => Some(b),
                PartOf::Swell(_) => None,
            };
            return Err(CaroError { group: first, bone: first, ..fail("group_seams", None, None, Some(count[g] as f64), Some((0.0, MAX_GROUP_SEAMS as f32))) });
        }
        let mut base = [smooth; MAX_PARTS];
        // A group of one is inert (its part's value at any width, 7.16 (c)): its base stays `K`.
        for n in &named {
            if let Some(kg) = n.value_width {
                base[usize::from(n.group)] = kg;
            }
        }
        let faults = group_faults();
        // 7.16 P4: the two levels for any seam or any named group of two or more parts; the
        // divisor from the seams alone.
        let two_levels = !seams.is_empty() || (!faults.on_seams && named.iter().any(|n| n.members >= 2));
        let reach = cull_reach(t, k, two_levels);
        let div = if seams.is_empty() { 1.0 } else { 1.0 + 0.5 * WIDTH_SLOPE };
        let fall = if two_levels && !(faults.fall_on_seams && seams.is_empty()) { smooth } else { 0.5 * smooth };
        Ok(Flesh { parts, of, on, smooth, keep, reach, scale, seams, group, div, fall, two_levels, base, named, facts })
    }

    /// 7.8's width at `x` of each group (indexed by group): the body's, or less within one of
    /// that group's seams' balls, the seams' widths and the body's joined softly (7.9's join
    /// at [`WIDTH_SOFT`] of the body's width, an eighth, and at least 0), so that the width has
    /// a continuous slope. `seams` rising indices into the body's seams, or every seam. No
    /// seam is left out: a group has at most [`MAX_GROUP_SEAMS`] (refused when made).
    #[inline]
    fn widths(&self, x: V3, seams: Option<&[u16]>, out: &mut [f32; MAX_PARTS]) {
        let mut seen = [(0u8, 0.0f32); MAX_SEAMS];
        let mut n = 0;
        let mut see = |s: &Seam| {
            if let Some(w) = s.at(x) {
                if n < MAX_SEAMS {
                    seen[n] = (s.group, w);
                    n += 1;
                }
            }
        };
        match seams {
            None => self.seams.iter().for_each(&mut see),
            Some(list) => list.iter().filter_map(|&i| self.seams.get(usize::from(i))).for_each(&mut see),
        }
        let mut done = 0u64;
        for i in 0..n {
            let g = seen[i].0;
            if done & (1 << g) != 0 {
                continue;
            }
            done |= 1 << g;
            // The group's base (the body's `K`, or a named group's `k_g`) and its softening at an
            // eighth of it (7.16 (c), its seams).
            let base = if group_faults().base_least { self.base.iter().copied().fold(self.smooth, f32::min) } else { self.base[usize::from(g)] };
            let soft = if group_faults().soft_at_k { self.smooth } else { base };
            let mut vals = [base; MAX_PARTS];
            let mut m = 1;
            for &(h, w) in &seen[i..n] {
                if h == g && m < MAX_PARTS {
                    vals[m] = w;
                    m += 1;
                }
            }
            out[usize::from(g)] = blend(&vals[..m], WIDTH_SOFT * soft).max(0.0);
        }
    }

    /// 7.8's `G` where groups exist: each group's values joined (7.9) at the group's own
    /// width, then the groups' values joined at the body's width (`tags[i]` the group of
    /// `values[i]`).
    fn grouped(&self, values: &[f32], tags: &[u8], x: V3, seams: Option<&[u16]>) -> f32 {
        let mut width = self.base;
        self.widths(x, seams, &mut width);
        let n = values.len().min(MAX_PARTS);
        // The values put in their groups' order (a count of each group, then each in place).
        let mut count = [0u8; MAX_PARTS];
        let mut seen = 0u64;
        for &t in &tags[..n] {
            count[usize::from(t)] += 1;
            seen |= 1 << t;
        }
        let mut at = [0u8; MAX_PARTS];
        let (mut bits, mut acc) = (seen, 0u8);
        while bits != 0 {
            let g = bits.trailing_zeros() as usize;
            at[g] = acc;
            acc += count[g];
            bits &= bits - 1;
        }
        let mut placed = [0.0f32; MAX_PARTS];
        let mut next = at;
        for (&v, &t) in values[..n].iter().zip(&tags[..n]) {
            let g = usize::from(t);
            placed[usize::from(next[g])] = v;
            next[g] += 1;
        }
        let mut outer = [0.0f32; MAX_PARTS];
        let mut m = 0;
        while seen != 0 {
            let g = seen.trailing_zeros() as usize;
            let from = usize::from(at[g]);
            outer[m] = blend(&placed[from..from + usize::from(count[g])], width[g]);
            m += 1;
            seen &= seen - 1;
        }
        let k = if group_faults().outer_at_group { self.base.iter().copied().fold(self.smooth, f32::min) } else { self.smooth };
        blend(&outer[..m], k)
    }

    /// The joined value of `n` part values at `x` (`tags` their groups), held at `keep` and
    /// divided by 7.8's factor.
    #[inline]
    fn joined(&self, values: &mut [f32], tags: &[u8], x: V3, seams: Option<&[u16]>) -> f32 {
        let g = if values.len() > 1 && self.two_levels { self.grouped(values, tags, x, seams) } else { blend(values, self.smooth) };
        let h = g.min(self.keep);
        if self.div == 1.0 {
            h
        } else {
            h / self.div
        }
    }

    /// The body's field at `x`: only the parts whose capsule widened by [`Flesh::reach`] holds
    /// `x` are asked, and the value is [`Flesh::whole`]'s (7.6).
    pub fn value(&self, x: V3) -> f32 {
        let mut values = [0.0f32; MAX_PARTS];
        let mut tags = [0u8; MAX_PARTS];
        let mut n = 0;
        for (p, &g) in self.parts.iter().zip(&self.group) {
            let l = p.local(x);
            let c = p.capsule(l);
            if c <= self.reach {
                values[n] = p.field(l, c);
                tags[n] = g;
                n += 1;
            }
        }
        self.joined(&mut values[..n], &tags[..n], x, None)
    }

    /// [`Flesh::value`] asking only the parts in `among` (rising, as [`Flesh::meets`] gives
    /// them; past the parts, the seams it gives): the same number wherever `among` holds every
    /// part [`Flesh::value`] would ask and every seam whose ball holds `x`.
    pub fn value_among(&self, x: V3, among: &[u16]) -> f32 {
        let mut values = [0.0f32; MAX_PARTS];
        let mut tags = [0u8; MAX_PARTS];
        let mut n = 0;
        let parts = self.parts.len();
        let split = among.partition_point(|&i| usize::from(i) < parts);
        for &i in among[..split].iter().take(MAX_PARTS) {
            let Some(p) = self.parts.get(usize::from(i)) else { continue };
            let l = p.local(x);
            let c = p.capsule(l);
            if c <= self.reach {
                values[n] = p.field(l, c);
                tags[n] = self.group[usize::from(i)];
                n += 1;
            }
        }
        let mut seams = [0u16; MAX_SEAMS];
        let mut m = 0;
        for &i in among[split..].iter().take(MAX_SEAMS) {
            seams[m] = i - parts as u16;
            m += 1;
        }
        self.joined(&mut values[..n], &tags[..n], x, Some(&seams[..m]))
    }

    /// The body's field asking every part: 7.5's `H` (7.8's, divided by its factor), what
    /// [`Flesh::value`] is defined to equal.
    pub fn whole(&self, x: V3) -> f32 {
        let mut values = [0.0f32; MAX_PARTS];
        for (v, p) in values.iter_mut().zip(&self.parts) {
            let l = p.local(x);
            *v = p.field(l, p.capsule(l));
        }
        let n = self.parts.len();
        self.joined(&mut values[..n], &self.group, x, None)
    }

    /// The parts any point of the ball of radius `r` about `o` can ask, rising, and after them
    /// (numbered from [`Flesh::parts`] on) the seams whose ball such a point can be in: every
    /// part and seam [`Flesh::value`] asks at such a point is among them.
    pub fn meets(&self, o: V3, r: f32, out: &mut Vec<u16>) {
        out.clear();
        let sb = self.slack_ball(o, r);
        let limit = self.reach + r + 2.0 * sb;
        for (i, p) in self.parts.iter().enumerate() {
            if p.capsule(p.local(o)) <= limit {
                out.push(i as u16);
            }
        }
        for (i, s) in self.seams.iter().enumerate() {
            let d = [o[0] - s.centre[0], o[1] - s.centre[1], o[2] - s.centre[2]];
            let room = (s.ball + r) * (1.0 + 1e-4) + 2.0 * sb;
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= room * room {
                out.push((self.parts.len() + i) as u16);
            }
        }
    }

    /// Bounds of [`Flesh::value`] over the ball of radius `r` about `o` (7.6, "Over a ball"):
    /// every value it takes there, in `f32`, lies between them.
    pub fn range(&self, o: V3, r: f32) -> (f32, f32) {
        let h = self.value(o);
        let s = self.slack_ball(o, r);
        let top = if self.div == 1.0 { self.keep } else { self.keep / self.div };
        let hi = (h + r + 2.0 * s).min(top);
        let least = self.parts.iter().map(|p| p.capsule(p.local(o))).fold(f32::INFINITY, f32::min);
        let low = (least - r - self.fall - s).min(self.keep);
        let far = if self.div == 1.0 { low } else { low / self.div } - s;
        ((h - r - 2.0 * s).max(far), hi)
    }

    /// [`Flesh::meets`] looking only among `among` (a list [`Flesh::meets`] gave for a ball
    /// holding this one; `None`: every part and seam).
    pub fn meets_among(&self, o: V3, r: f32, among: Option<&[u16]>, out: &mut Vec<u16>) {
        let Some(list) = among else { return self.meets(o, r, out) };
        out.clear();
        let sb = self.slack_ball(o, r);
        let limit = self.reach + r + 2.0 * sb;
        let parts = self.parts.len();
        for &i in list {
            let i = usize::from(i);
            if let Some(p) = self.parts.get(i) {
                if p.capsule(p.local(o)) <= limit {
                    out.push(i as u16);
                }
            } else if let Some(s) = self.seams.get(i - parts) {
                let d = [o[0] - s.centre[0], o[1] - s.centre[1], o[2] - s.centre[2]];
                let room = (s.ball + r) * (1.0 + 1e-4) + 2.0 * sb;
                if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= room * room {
                    out.push(i as u16);
                }
            }
        }
    }

    /// The same body held at another `keep` (7.6's `T`: the mesher's, from its cells).
    pub fn with_keep(&self, keep: f32) -> Result<Flesh, CaroError> {
        if !(keep >= KEEP.0 && keep <= KEEP.1) {
            return Err(fail("keep", None, None, Some(f64::from(keep)), Some(KEEP)));
        }
        let (t, k) = (f64::from(keep), f64::from(self.smooth));
        let size = |v: V3| v[0].abs() + v[1].abs() + v[2].abs();
        let widest = self.parts.iter().map(|p| f64::from(size(p.origin())) + f64::from(p.reach_of())).fold(0.0f64, f64::max);
        let two_levels = if group_faults().keep_on_seams { !self.seams.is_empty() } else { self.two_levels };
        Ok(Flesh { keep, reach: cull_reach(t, k, two_levels), scale: up(widest + 9.0 * k + t), ..self.clone() })
    }

    /// A box holding every point where [`Flesh::value`] is at most `level` (7.5 (2): there some
    /// part's capsule term is at most `level (1 + Λ/2) + K/2`, `+ K` with groups: 7.9), with the slack
    /// of its far corner;
    /// `None` where `level` is the held level or more (every point is then).
    pub fn reach_box(&self, level: f32) -> Option<(V3, V3)> {
        if !(level.is_finite() && level * self.div < self.keep) {
            return None;
        }
        let extra = (f64::from(level) * f64::from(self.div) + f64::from(self.fall)).max(0.0);
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &self.parts {
            let (a, b, r) = match p {
                Part::Bone(s) => {
                    let at = |t: f32| [0, 1, 2].map(|c| f64::from(s.origin[c]) + f64::from(t) * f64::from(s.frame[0][c]));
                    (at(s.t0), at(s.t1), f64::from(s.radius))
                }
                Part::Egg(e) => (d3(e.origin), d3(e.origin), f64::from(e.most)),
            };
            for c in 0..3 {
                lo[c] = lo[c].min(a[c].min(b[c]) - r - extra);
                hi[c] = hi[c].max(a[c].max(b[c]) + r + extra);
            }
        }
        let far = (0..3).map(|c| lo[c].abs().max(hi[c].abs())).sum::<f64>();
        let pad = 2.0 * f64::from(SLACK) * (far + f64::from(self.scale)) + 1e-6 * far;
        Some((lo.map(|v| down(v - pad)), hi.map(|v| up(v + pad))))
    }

    /// [`Flesh::range`], where every point of the ball asks only parts in `among` (a list
    /// [`Flesh::meets`] gave for a ball holding this one): the capsules' bound is taken over
    /// the list (a part left out of it has its capsule past `ε + r` at `o`, where the bound is
    /// the held level already).
    pub fn range_among(&self, o: V3, r: f32, among: Option<&[u16]>) -> (f32, f32) {
        let Some(list) = among else { return self.range(o, r) };
        let h = self.value_among(o, list);
        let s = self.slack_ball(o, r);
        let top = if self.div == 1.0 { self.keep } else { self.keep / self.div };
        let hi = (h + r + 2.0 * s).min(top);
        let least = list.iter().filter_map(|&i| self.parts.get(usize::from(i))).map(|p| p.capsule(p.local(o))).fold(f32::INFINITY, f32::min);
        let low = (least - r - self.fall - s).min(self.keep);
        let far = if self.div == 1.0 { low } else { low / self.div } - s;
        ((h - r - 2.0 * s).max(far), hi)
    }

    /// What a part's field weighs to evaluate: 0 a section by roots (squareness 2, 4 or 8), 1
    /// by powers (any other), 2 a swell.
    pub fn part_kind(&self, i: usize) -> usize {
        match &self.parts[i] {
            Part::Bone(b) if matches!(b.gauge, Gauge::Power(..)) => 1,
            Part::Bone(_) => 0,
            Part::Egg(_) => 2,
        }
    }

    /// How tightly the flesh turns at its tightest, metres: of each station's section the
    /// least radius of its ellipse (`min² / max` of its half sizes), of each swell its least
    /// radius squared over its greatest.
    pub fn tightest(&self) -> f32 {
        let mut t = f32::INFINITY;
        for p in &self.parts {
            match p {
                Part::Bone(b) => {
                    for piece in &b.pieces[..b.count.saturating_sub(1).max(1)] {
                        for end in 0..2 {
                            let (a, bb) = (piece.a[end], piece.q[end] * piece.a[end]);
                            t = t.min(a.min(bb) * a.min(bb) / a.max(bb));
                            if !b.plain {
                                let back = piece.qb[end] * piece.a[end];
                                t = t.min(a.min(back) * a.min(back) / a.max(back));
                            }
                        }
                    }
                }
                Part::Egg(e) => t = t.min(e.least * e.least / e.most),
            }
        }
        t
    }

    /// The reach (7.3's `R`) of bone `bone`'s flesh, or 0 for a bone without.
    pub fn part_reach_of_bone(&self, bone: usize) -> f32 {
        self.of.iter().position(|o| *o == PartOf::Bone(bone)).map_or(0.0, |i| self.parts[i].reach_of())
    }

    /// Where bone `bone`'s section has its middle `tau` metres along it from its head (7.12's
    /// offset `[toward the side, across]`, as the field interpolates it; past the first or the
    /// last station, that station's), or `[0, 0]` for a bone without flesh or a plain one.
    pub fn middle_of_bone(&self, bone: usize, tau: f32) -> [f32; 2] {
        match self.of.iter().position(|o| *o == PartOf::Bone(bone)).map(|i| &self.parts[i]) {
            Some(Part::Bone(b)) if !b.plain => {
                let (i, f) = b.locate(tau.clamp(b.t0, b.t1));
                let s = b.forms_at(i, f);
                [s[3], s[4]]
            }
            _ => [0.0, 0.0],
        }
    }

    /// How many seams (joints whose width is under the body's) the body has.
    pub fn seams(&self) -> usize {
        self.seams.len()
    }

    /// Whether the parts are joined in groups first (7.9, 7.16 P4): the body has a seam or a
    /// named group of two or more parts. What reads the join's two levels keys on this, never
    /// on the seams.
    pub fn two_levels(&self) -> bool {
        self.two_levels
    }

    /// The groups the body was given (7.16), in the order given: each one's index, metric
    /// width, ratio and the part that sets it, and value width.
    pub fn named(&self) -> &[GroupFacts] {
        &self.named
    }

    /// Group `g`'s base value width (indexed by group, its least part): the body's `K`, or a
    /// named group's `k_g` (7.16); a seam narrows it near its joint ([`Flesh::width_at`]).
    pub fn group_width(&self, g: usize) -> f32 {
        self.base.get(g).copied().unwrap_or(self.smooth)
    }

    /// 7.8's least width at `x` of any group (the body's smoothing, or less near a straight
    /// joint).
    pub fn width_at(&self, x: V3) -> f32 {
        let mut w = self.base;
        self.widths(x, None, &mut w);
        w.into_iter().fold(self.smooth, f32::min)
    }

    /// The field's slope at `x` made unit, by central differences [`NORMAL_STEP`] apart along
    /// each axis (DISTANCE_FIELDS.md 7.10): the surface's normal where `x` is on it, what a
    /// body's mesh takes for its vertex normals. Each difference is over the two points as
    /// rounded to `f32`, so the step's rounding is not taken for slope. Asks only the parts and
    /// seams near `x` (`near` is scratch), which gives [`Flesh::value`]'s bits. `None` where
    /// the slope is under a millionth (held at `keep`, or a point where it has no direction).
    pub fn normal_at(&self, x: D3, near: &mut Vec<u16>) -> Option<V3> {
        self.normal_near(x, near);
        self.normal_among(x, near)
    }

    /// The parts and seams [`Flesh::normal_at`] asks at `x` (into `near`): what its six samples
    /// are charged by before they are taken.
    pub fn normal_near(&self, x: D3, near: &mut Vec<u16>) {
        self.meets(f3(x), 2.0 * NORMAL_STEP, near);
    }

    /// [`Flesh::normal_at`] asking the list [`Flesh::normal_near`] gave at `x`.
    pub fn normal_among(&self, x: D3, near: &[u16]) -> Option<V3> {
        let h = f64::from(NORMAL_STEP);
        let mut g = [0.0f64; 3];
        for (c, gc) in g.iter_mut().enumerate() {
            let (mut a, mut b) = (x, x);
            a[c] += h;
            b[c] -= h;
            let (a, b) = (f3(a), f3(b));
            let run = f64::from(a[c]) - f64::from(b[c]);
            *gc = (f64::from(self.value_among(a, near)) - f64::from(self.value_among(b, near))) / run;
        }
        let len = dlen(g);
        (len > 1e-6).then(|| f3(dscale(g, 1.0 / len)))
    }

    /// What the joined value is divided by (7.9's `1 + Λ/2`, or 1 where no width changes).
    pub fn divisor(&self) -> f32 {
        self.div
    }

    /// How far a value at `x` may be from the exact field: `2⁻¹⁴ (|x|₁ + W)`.
    pub fn slack(&self, x: V3) -> f32 {
        SLACK * (x[0].abs() + x[1].abs() + x[2].abs() + self.scale)
    }

    /// [`Flesh::slack`] at the farthest point of a ball.
    fn slack_ball(&self, o: V3, r: f32) -> f32 {
        SLACK * (o[0].abs() + o[1].abs() + o[2].abs() + 1.732_051 * r + self.scale)
    }

    /// How many parts the body has.
    pub fn parts(&self) -> usize {
        self.parts.len()
    }

    /// Which bone or swell part `i` is.
    pub fn part_of(&self, i: usize) -> PartOf {
        self.of[i]
    }

    /// The bone part `i` belongs to: its own for a bone's part, the bone a swell sits on for a
    /// swell's (NERVUS.md, "Whose surface": a swell is its bone's flesh).
    pub(crate) fn part_bone(&self, i: usize) -> usize {
        self.on[i]
    }

    /// Part `i`'s group (7.8): its own index where no seam joins it. The body joins at one level
    /// where it has no seam ([`Flesh::seams`] 0), and every part is then a group of its own.
    pub(crate) fn part_group(&self, i: usize) -> u8 {
        self.group[i]
    }

    /// Part `i`'s own field at `x` (7.3, 7.4): 1-Lipschitz, a bound of its flesh.
    pub fn part_field(&self, i: usize, x: V3) -> f32 {
        let p = &self.parts[i];
        let l = p.local(x);
        p.field(l, p.capsule(l))
    }

    /// The body's join at `x` with every part `drop` names set out of reach (tests only: the
    /// whose-surface rule held against the join itself, NERVUS.md "Whose surface").
    #[cfg(test)]
    pub(crate) fn joined_without(&self, x: V3, drop: &dyn Fn(usize) -> bool) -> f32 {
        let n = self.parts.len();
        let mut v = [0.0f32; MAX_PARTS];
        for (i, slot) in v.iter_mut().enumerate().take(n) {
            *slot = if drop(i) { 1.0e3 } else { self.part_field(i, x) };
        }
        self.joined(&mut v[..n], &self.group, x, None)
    }

    /// Part `i`'s capsule term at `x` (7.6's `c_i`): at most its field.
    pub fn part_capsule(&self, i: usize, x: V3) -> f32 {
        let p = &self.parts[i];
        p.capsule(p.local(x))
    }

    /// Part `i`'s `L` of 7.3 (1 for a swell): how fast its `ψ` may change, which its field is
    /// divided by.
    pub fn part_lip(&self, i: usize) -> f32 {
        match &self.parts[i] {
            Part::Bone(b) => b.lip,
            Part::Egg(_) => 1.0,
        }
    }

    /// Part `i`'s frame facts (DISTANCE_FIELDS.md 7.15, build item 1): its bone's head and tail,
    /// the side its frame was made from and whether that bone is a point.
    pub(crate) fn part_facts(&self, i: usize) -> Facts {
        self.facts[i]
    }

    /// Part `i`'s frame as the field reads it (made in `f64`, rounded to `f32`; tests only).
    #[cfg(test)]
    pub(crate) fn part_frame(&self, i: usize) -> [V3; 3] {
        match &self.parts[i] {
            Part::Bone(b) => b.frame,
            Part::Egg(e) => e.frame,
        }
    }

    /// Part `i`'s stations, metres along its bone, as stored (none for a swell).
    pub(crate) fn part_stations(&self, i: usize) -> &[f32] {
        match &self.parts[i] {
            Part::Bone(b) => &b.stations[..b.count],
            Part::Egg(_) => &[],
        }
    }

    /// Part `i`'s caps' `σ` at its head and its tail, and `1 + σ²` as stored (`None` for a
    /// swell).
    pub(crate) fn part_caps(&self, i: usize) -> Option<([f32; 2], [f32; 2])> {
        match &self.parts[i] {
            Part::Bone(b) => Some((b.cap, b.cap_one)),
            Part::Egg(_) => None,
        }
    }

    /// Part `i`'s one squareness, where its sections share one (`None` for a swell, or where
    /// each point has its own, 7.12).
    pub(crate) fn part_square(&self, i: usize) -> Option<f32> {
        match &self.parts[i] {
            Part::Bone(b) if b.plain || b.one_square => Some(match b.gauge {
                Gauge::Two => 2.0,
                Gauge::Four => 4.0,
                Gauge::Eight => 8.0,
                Gauge::Power(p, _) => p,
            }),
            _ => None,
        }
    }

    /// Seam `j`'s normal as stored (of length one within a few roundings; 7.8).
    pub(crate) fn seam_normal(&self, j: usize) -> V3 {
        self.seams[j].normal
    }

    /// Seam `j`'s stored numbers, copied as its width reads them (DISTANCE_FIELDS.md 7.15, R15
    /// to R17: the parameters `E` takes exactly). Nothing the field computes reads this copy.
    pub(crate) fn seam_numbers(&self, j: usize) -> SeamNumbers {
        let s = &self.seams[j];
        SeamNumbers { centre: s.centre, half: s.half, radius: s.radius, width: s.width, soft: s.soft, group: s.group }
    }

    /// Part `i`'s stored numbers, copied as its field reads them (DISTANCE_FIELDS.md 7.15,
    /// build item 4: the parameters `E` takes exactly). Nothing the field computes reads these
    /// copies.
    pub(crate) fn part_numbers(&self, i: usize) -> PartNumbers {
        match &self.parts[i] {
            Part::Bone(b) => PartNumbers::Bone(Box::new(ShaftNumbers {
                origin: b.origin,
                t0: b.t0,
                t1: b.t1,
                stations: b.stations,
                count: b.count,
                pieces: b.pieces,
                square: match b.gauge {
                    Gauge::Two => 2.0,
                    Gauge::Four => 4.0,
                    Gauge::Eight => 8.0,
                    Gauge::Power(p, _) => p,
                },
                lip: b.lip,
                radius: b.radius,
                cap: b.cap,
                cap_one: b.cap_one,
                least: b.least,
                plain: b.plain,
                one_square: b.one_square,
                local: b.local,
                knots: b.knots,
            })),
            Part::Egg(e) => PartNumbers::Swell(EggNumbers { origin: e.origin, inv: e.inv, least: e.least, most: e.most }),
        }
    }

    /// The width a part's capsule is widened by for the cull (7.6's `ε`).
    pub fn reach(&self) -> f32 {
        self.reach
    }

    /// The level up to which the culled field is the whole field (7.6's `T`).
    pub fn keep(&self) -> f32 {
        self.keep
    }

    /// The smoothing width (7.5's `K`).
    pub fn smooth(&self) -> f32 {
        self.smooth
    }

    /// `W` of [`Flesh::slack`].
    pub fn scale(&self) -> f32 {
        self.scale
    }
}

// ---------------------------------------------------------------------------------------
// The one interface (NERVUS.md, "The mesh tied to the field", T13; its build list, item 1):
// every part's reading at a point, uncull'd, with its half width; each part's static data;
// the point in a part's frame; and 7.9's shares at both levels. The tie (`nervus::vinculum`)
// and FABRICA's skin binding read the same functions, and neither copies the other. Nothing
// the field computes goes through this block: `value`, `blend` and every number the field
// gives are as they were (a test holds the field equal to the join of these readings).

/// A part's static data (NERVUS.md, T13): what does not change from point to point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartData {
    /// The bone the part belongs to, as an index among the bones given (not among the parts:
    /// a bone without sections makes no part, so a bone's index and its part's may differ): its
    /// own for a bone's flesh, the bone a swell sits on. A caller that wants that bone's part
    /// (a swell's frame is its bone's) finds the part whose [`Flesh::part_of`] is
    /// `PartOf::Bone(bone)`.
    pub bone: usize,
    /// What the part is: a bone's flesh or a swell, with its index among those given.
    pub kind: PartOf,
    /// Its group (7.8): its own index where no seam joins it.
    pub group: u8,
}

/// 7.9's shares at a point, at both levels (DISTANCE_FIELDS.md 7.9 (5) and (7); 7.8, "Where
/// three or more bones meet"), worked out in `f64` from the parts' `f32` values and the widths
/// the field takes ([`Flesh::shares`]). Indexed by part where it says so, else by group (a
/// group's index is its least part's, so every index is under [`Flesh::parts`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Shares {
    /// Each part's share of the join, by part: its group's share times its own within the
    /// group (7.9 (5), the chain rule). At least 0; they add to one, to `f64` rounding.
    pub share: Vec<f64>,
    /// Each part's share within its group, by part (1 for a part alone in its group).
    pub inner: Vec<f64>,
    /// Each group's share of the outer join, by group (0 for an index that is no group).
    pub outer: Vec<f64>,
    /// Each group's joined value `V_g` in `f64`, by group (`+∞` for an index that is no group).
    pub group_value: Vec<f64>,
    /// Each group's width as the field takes it (`f32`, 7.8), by group: the body's smoothing
    /// where no seam's ball holds the point.
    pub width: Vec<f32>,
    /// How far each group's width may be from the exact width of the stored numbers, by group:
    /// the module's count, `10 u (|x|₁ + W)`, where a seam's ball holds the point; 0 where the
    /// width is the body's (NERVUS.md, S and T5: a `|Δk|` at the point). The count is counted,
    /// not proved, and its factor is not measured: its test (a width within its count of an
    /// `f64` reference) shows only that the rounding is not 0 (a count of 0 fails it); a factor
    /// of 1 in place of 10 passes it too.
    pub width_rounding: Vec<f64>,
    /// The outer join's value in `f64` (7.9's `J`), before the field holds it at
    /// [`Flesh::keep`] and divides it by [`Flesh::divisor`].
    pub value: f64,
    /// Whether the parts were joined in groups first (the body has seams).
    pub grouped: bool,
    /// Whether some join of two or more values had width 0: its shares are then a step, with
    /// no bound (NERVUS.md, T6): the least's share is 1, ties to the lowest index.
    pub step: bool,
}

/// Seeded faults of the one interface, for the seeds' tests only.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShareFaults {
    /// [`Flesh::part_values`] reads only the parts [`Flesh::value`]'s cull asks.
    pub culled: bool,
    /// The groups' level dropped: every part joined once, at the body's width.
    pub one_level: bool,
    /// A part's share taken as its share within its group, not times its group's.
    pub no_chain: bool,
    /// The shares' support cut one short of 7.9 (7)'s `s*`.
    pub support_short: bool,
    /// The width's rounding not counted (taken as 0).
    pub width_uncounted: bool,
    /// A join of width 0 not said to be a step.
    pub no_step: bool,
    /// [`Flesh::part_values_undivided`]'s `Q` taken as the divisor times `F` (`L F`).
    pub q_as_divisor_f: bool,
    /// [`Flesh::part_values_undivided`]'s `Q` taken as `F`.
    pub q_as_f: bool,
    /// [`Flesh::part_values_undivided`]'s `Q` taken as `F` (after the divisor) on a bone with
    /// 7.13's local divisor only.
    pub q_local_as_f: bool,
    /// [`Flesh::part_values_undivided`]'s `F` formed in another order (`ψ · (1/L)`).
    pub f_reordered: bool,
}

#[cfg(test)]
thread_local! {
    static SHARE_FAULTS: std::cell::Cell<ShareFaults> = const {
        std::cell::Cell::new(ShareFaults { culled: false, one_level: false, no_chain: false, support_short: false, width_uncounted: false, no_step: false, q_as_divisor_f: false, q_as_f: false, q_local_as_f: false, f_reordered: false })
    };
}

#[cfg(test)]
static SHARE_FAULTS_ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[inline]
fn share_faults() -> ShareFaults {
    #[cfg(test)]
    {
        if SHARE_FAULTS_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return ShareFaults::default();
        }
        SHARE_FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        ShareFaults::default()
    }
}

/// Runs `f` with the one interface's faults set to `faults` (the seeds' tests).
#[cfg(test)]
pub(crate) fn with_share_faults<R>(faults: ShareFaults, f: impl FnOnce() -> R) -> R {
    SHARE_FAULTS_ACTIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let old = SHARE_FAULTS.with(|c| c.replace(faults));
    struct Restore(ShareFaults);
    impl Drop for Restore {
        fn drop(&mut self) {
            SHARE_FAULTS.with(|c| c.set(self.0));
            SHARE_FAULTS_ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _restore = Restore(old);
    f()
}

/// 7.9 (7) in `f64`: the join of `values` (at most [`MAX_PARTS`]) at width `k`, and each
/// value's share into `out` (same length; they add to one). With `m` the least, the
/// differences `d_i = v_i − m` under `k` sorted (ties in the order given), `λ_s = (k + Σ_{i ≤ s}
/// d₍ᵢ₎) / s` and `s*` the largest `s` with `d₍ₛ₎ < λ_s`: `w_i = (λ − d_i) / k` for the first
/// `s*`, 0 beyond, and the join `m + λ − k/2 − Σ (λ − d_i)² / (2k)`. Where `k` is 0 (or there
/// is one value) the least's share is 1, ties to the first. Returns the join and whether it
/// was a step (width 0 over two or more values). `short` is the seed that cuts the support.
fn join_shares(values: &[f64], k: f64, out: &mut [f64], short: bool) -> (f64, bool) {
    let n = values.len().min(MAX_PARTS).min(out.len());
    out[..n].fill(0.0);
    if n == 0 {
        return (f64::INFINITY, false);
    }
    let mut least = 0;
    for (i, &v) in values[..n].iter().enumerate().skip(1) {
        if v < values[least] {
            least = i;
        }
    }
    let m = values[least];
    if k.is_nan() || k <= 0.0 || n == 1 {
        out[least] = 1.0;
        return (m, n > 1 && (k.is_nan() || k <= 0.0));
    }
    // The values within the width, by their difference to the least (stable: ties keep the
    // order given, so the least itself comes first among the zeros).
    let mut d = [0.0f64; MAX_PARTS];
    let mut at = [0usize; MAX_PARTS];
    let mut c = 0;
    for (i, &v) in values[..n].iter().enumerate() {
        let e = v - m;
        if e < k {
            let mut j = c;
            while j > 0 && d[j - 1] > e {
                d[j] = d[j - 1];
                at[j] = at[j - 1];
                j -= 1;
            }
            d[j] = e;
            at[j] = i;
            c += 1;
        }
    }
    let (mut sum, mut lambda, mut s) = (0.0f64, k, 1usize);
    for (i, &e) in d[..c].iter().enumerate().skip(1) {
        let next = sum + e;
        let l = (k + next) / (i + 1) as f64;
        if e < l {
            (sum, lambda, s) = (next, l, i + 1);
        } else {
            break;
        }
    }
    if short && s > 1 {
        s -= 1;
        sum -= d[s];
        lambda = (k + sum) / s as f64;
    }
    let mut sq = 0.0f64;
    for (&e, &i) in d[..s].iter().zip(&at[..s]) {
        let w = lambda - e;
        out[i] = w / k;
        sq += w * w;
    }
    (m + ((lambda - 0.5 * k) - sq / (2.0 * k)), false)
}

/// 7.9 (7)'s projection, public (FABRICA.md, "The skin bound to the bones, derived", build item
/// 0), so that a caller joins at its own widths through caro's one implementation: the join of
/// `values` at width `k` in `f64`, and each value's share into `out`. Only the first
/// `min(values.len(), out.len(), MAX_PARTS)` values are read and as many shares written; they
/// are at least 0 and add to one, to `f64` rounding. With `m` the least, the differences
/// `d_i = v_i − m` under `k` sorted (ties in the order given), `λ_s = (k + Σ_{i ≤ s} d₍ᵢ₎) / s`
/// and `s*` the largest `s` with `d₍ₛ₎ < λ_s`: `w_i = (λ − d_i) / k` for the first `s*`, 0
/// beyond, and the join is `m + λ − k/2 − Σ (λ − d_i)² / (2k)`. Where `k` is 0, negative or NaN
/// (or there is one value) the least's share is 1, ties to the first, and the join is the least:
/// a step, with no bound on how the shares move (NERVUS.md, T6). No values: `+∞`, no share. A
/// value of `+∞` is past any finite width: its share is 0.
///
/// Refused, with the join NaN and every share written 0 (so that they add to 0, not one, and no
/// share is NaN): a width of `+∞` (the join has no finite value there: it falls without bound as
/// the width grows over two or more values), and any value read that is NaN or `−∞`. A caller
/// tells a refusal by the join's `is_nan()`.
pub fn join_shares_of(values: &[f64], k: f64, out: &mut [f64]) -> f64 {
    let n = values.len().min(MAX_PARTS).min(out.len());
    if k == f64::INFINITY || values[..n].iter().any(|v| v.is_nan() || *v == f64::NEG_INFINITY) {
        out[..n].fill(0.0);
        return f64::NAN;
    }
    join_shares(values, k, out, false).0
}

impl Flesh {
    /// Every part's reading at `q` (field frame), **uncull'd** (NERVUS.md, T13): `(part, value,
    /// half_width)` for each part in order, `value` its own field ([`Flesh::part_field`], the
    /// bits the body's join reads) and `half_width` how far that reading may be from the exact
    /// value of the stored numbers (today caro's slack, [`Flesh::slack`], counted and tested,
    /// not proved). At most [`MAX_PARTS`] entries; one part's field a reading each.
    pub fn part_values(&self, q: V3) -> Vec<(usize, f32, f32)> {
        let faults = share_faults();
        let half = self.slack(q);
        let mut out = Vec::with_capacity(self.parts.len());
        for (i, p) in self.parts.iter().enumerate() {
            let l = p.local(q);
            let c = p.capsule(l);
            if faults.culled && c > self.reach {
                continue;
            }
            out.push((i, p.field(l, c), half));
        }
        out
    }

    /// Every part's reading at `q` (field frame), uncull'd, with its undivided value
    /// (FABRICA.md, "The skin bound to the bones, derived", T3 and build item 0): `(part, F, Q,
    /// half_width)` for each part in order. `F` is the bits [`Flesh::part_field`] gives (and
    /// [`Flesh::part_values`]); `Q = max(ψ, c)`, 7.3's `ψ = m (eased(n) − 1)` before its
    /// divisor (7.3's `L`, or 7.13's local one) and the capsule term `c`, from the same
    /// evaluation of `ψ`; a swell's `Q` is its `F`. `Q` has `F`'s sign and zero set, lies between
    /// `F` and the divisor times `F`, and is `L`-Lipschitz (FABRICA, T3 (1) and (2)).
    /// `half_width` is caro's slack for `F` ([`Flesh::slack`]); `Q`'s is the engine's estimate
    /// `L · slack` ([`Flesh::part_lip`]), an estimate, not proved. At most [`MAX_PARTS`]
    /// entries.
    pub fn part_values_undivided(&self, q: V3) -> Vec<(usize, f32, f32, f32)> {
        let faults = share_faults();
        let half = self.slack(q);
        self.parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let l = p.local(q);
                let (f, u) = p.field_undivided(l, p.capsule(l), faults);
                (i, f, u, half)
            })
            .collect()
    }

    /// Part `i`'s static data: its bone, its kind and its group (NERVUS.md, T13).
    pub fn part_data(&self, i: usize) -> PartData {
        PartData { bone: self.on[i], kind: self.of[i], group: self.group[i] }
    }

    /// The point `x` (field frame) in part `i`'s frame, as its field reads it: for a bone's
    /// flesh `[τ, toward the side, across]`, `τ` metres along the bone from its head and the two
    /// others in its frame ([`bone_frame`]); for a swell the same axes about its middle. A pure
    /// function of the point (NERVUS.md, T13), usable at a build and after it.
    pub fn part_local(&self, i: usize, x: V3) -> V3 {
        self.parts[i].local(x)
    }

    /// 7.9's shares at `x` (field frame), at both levels: each group's values joined at the
    /// group's width as the field takes it, then the groups' values at the body's width; in
    /// `f64` from the parts' `f32` values ([`Flesh::part_values`]) and the widths, the widths'
    /// rounding counted ([`Shares::width_rounding`]; NERVUS.md, T5). Where a join's width is 0
    /// its shares are a step ([`Shares::step`]; T6). One reading of every part and of every
    /// seam's width: a function of the point alone. Each call allocates the answer's six `Vec`s;
    /// a caller per vertex should take a form that writes into its own buffers, to be added with
    /// its first such caller.
    pub fn shares(&self, x: V3) -> Shares {
        let faults = share_faults();
        let n = self.parts.len().min(MAX_PARTS);
        let mut a = [0.0f64; MAX_PARTS];
        for (v, p) in a.iter_mut().zip(&self.parts[..n]) {
            let l = p.local(x);
            *v = f64::from(p.field(l, p.capsule(l)));
        }
        let k = f64::from(self.smooth);
        let mut width = if group_faults().shares_base_k { [self.smooth; MAX_PARTS] } else { self.base };
        let mut counted = [0.0f64; MAX_PARTS];
        let mut inner = vec![0.0f64; n];
        let mut outer = vec![0.0f64; n];
        let mut group_value = vec![f64::INFINITY; n];
        let mut share = vec![0.0f64; n];
        let grouped = self.two_levels && !faults.one_level;
        let mut step = false;
        let value;
        if grouped {
            self.widths(x, None, &mut width);
            // The module's count of a width's rounding (its doc: `10 u (|x|₁ + W)`), where a
            // seam's ball holds the point; the body's width is exact. Counted, not proved: its
            // test shows only that the rounding is not 0 ([`Shares::width_rounding`]).
            let rounding = 10.0 * f64::from(f32::EPSILON) * 0.5 * (f64::from(x[0].abs()) + f64::from(x[1].abs()) + f64::from(x[2].abs()) + f64::from(self.scale));
            for s in &self.seams {
                if s.at(x).is_some() && !faults.width_uncounted {
                    counted[usize::from(s.group)] = rounding;
                }
            }
            // Each group's values, in the parts' order, joined at its width.
            let mut members = [0usize; MAX_PARTS];
            let mut vals = [0.0f64; MAX_PARTS];
            let mut w = [0.0f64; MAX_PARTS];
            // The groups present, rising (a group's index is its least part's).
            let mut gs = [0usize; MAX_PARTS];
            let mut groups = 0;
            for (i, &h) in self.group[..n].iter().enumerate() {
                if usize::from(h) == i {
                    gs[groups] = i;
                    groups += 1;
                }
            }
            for &g in &gs[..groups] {
                let mut c = 0;
                for (i, &h) in self.group[..n].iter().enumerate() {
                    if usize::from(h) == g {
                        members[c] = i;
                        vals[c] = a[i];
                        c += 1;
                    }
                }
                let (v, st) = join_shares(&vals[..c], f64::from(width[g]), &mut w[..c], faults.support_short);
                step |= st;
                group_value[g] = v;
                for (&i, &wi) in members[..c].iter().zip(&w[..c]) {
                    inner[i] = wi;
                }
            }
            // The groups' values joined at the body's width.
            for (slot, &g) in vals.iter_mut().zip(&gs[..groups]) {
                *slot = group_value[g];
            }
            let (v, st) = join_shares(&vals[..groups], k, &mut w[..groups], faults.support_short);
            step |= st;
            value = v;
            for (&g, &wg) in gs[..groups].iter().zip(&w[..groups]) {
                outer[g] = wg;
            }
            for ((s, &wi), &h) in share.iter_mut().zip(&inner).zip(&self.group[..n]) {
                *s = if faults.no_chain { wi } else { outer[usize::from(h)] * wi };
            }
        } else {
            // One level: every part joined at the body's width (each its own group where the
            // body has no seam).
            let (v, st) = join_shares(&a[..n], k, &mut share, faults.support_short);
            step |= st;
            value = v;
            for (i, &h) in self.group[..n].iter().enumerate() {
                let g = usize::from(h);
                inner[i] = 1.0;
                outer[g] += share[i];
                group_value[g] = group_value[g].min(a[i]);
            }
        }
        Shares {
            share,
            inner,
            outer,
            group_value,
            width: width[..n].to_vec(),
            width_rounding: counted[..n].to_vec(),
            value,
            grouped,
            step: step && !faults.no_step,
        }
    }
}

/// A body as one node of a sculpt ([`crate::sdf::Prim::Body`]): its flesh, shared, and the parts
/// and seams the ball it was last pruned for can ask (`None`: all), so that a block's samples
/// ask its list and nothing else. Two are equal when their flesh's numbers and their lists are.
#[derive(Clone)]
pub struct Carnis {
    flesh: std::sync::Arc<Flesh>,
    among: Option<std::sync::Arc<[u16]>>,
    key: u64,
}

impl std::fmt::Debug for Carnis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Carnis {{ parts: {}, seams: {}, asked: {:?}, key: {:#x} }}", self.flesh.parts(), self.flesh.seams(), self.among.as_ref().map(|a| a.len()), self.key)
    }
}

impl PartialEq for Carnis {
    fn eq(&self, other: &Carnis) -> bool {
        self.key == other.key && self.among == other.among
    }
}

impl Carnis {
    /// The node of `flesh`, asking every part.
    pub fn new(flesh: Flesh) -> Carnis {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |v: f32| {
            h ^= u64::from(v.to_bits());
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        };
        for p in &flesh.parts {
            match p {
                Part::Bone(b) => {
                    b.origin.iter().chain(b.frame.iter().flatten()).for_each(|&v| eat(v));
                    [b.t0, b.t1, b.lip, b.radius].into_iter().for_each(&mut eat);
                    b.stations[..b.count].iter().for_each(|&v| eat(v));
                    for piece in &b.pieces[..b.count.saturating_sub(1).max(1)] {
                        piece.a.iter().chain(&piece.q).chain(&[piece.t0, piece.span]).for_each(|&v| eat(v));
                    }
                    eat(match b.gauge {
                        Gauge::Two => 2.0,
                        Gauge::Four => 4.0,
                        Gauge::Eight => 8.0,
                        Gauge::Power(p, _) => p,
                    });
                    // 7.12's forms and 7.13's knots (a plain bone with one divisor keeps the key
                    // it had before them), so that two bodies that differ only there differ.
                    if !b.plain {
                        eat(if b.one_square { 1.0 } else { 0.0 });
                        for piece in &b.pieces[..b.count.saturating_sub(1).max(1)] {
                            piece.qb.iter().chain(&piece.ou).chain(&piece.ov).chain(&piece.p).for_each(|&v| eat(v));
                        }
                    }
                    if b.local {
                        b.knots.iter().for_each(|&v| eat(v));
                        for piece in &b.pieces[..b.count.saturating_sub(1).max(1)] {
                            eat(f32::from(piece.sub));
                            eat(f32::from(piece.base));
                        }
                    }
                }
                Part::Egg(e) => e.origin.iter().chain(e.frame.iter().flatten()).chain(&e.inv).chain(&[e.least, e.most]).for_each(|&v| eat(v)),
            }
        }
        for s in &flesh.seams {
            s.centre.iter().chain(&s.normal).chain(&[s.half, s.radius, s.width, s.ball, s.soft, f32::from(s.group)]).for_each(|&v| eat(v));
        }
        [flesh.smooth, flesh.keep].into_iter().for_each(&mut eat);
        // 7.16's named groups that act (a body with none, or only inert ones, keeps the key it
        // had before them: its field is the plain body's), by their least part, so that the
        // order the groups were named in does not matter (7.16 (c), "Order").
        let mut acting: Vec<(u8, f32)> = flesh.named.iter().filter_map(|n| n.value_width.map(|kg| (n.group, kg))).collect();
        if !acting.is_empty() && !group_faults().key_plain {
            acting.sort_by_key(|&(g, _)| g);
            flesh.group.iter().for_each(|&g| eat(f32::from(g)));
            for (g, kg) in acting {
                [f32::from(g), kg].into_iter().for_each(&mut eat);
            }
        }
        Carnis { flesh: std::sync::Arc::new(flesh), among: None, key: h }
    }

    pub fn flesh(&self) -> &Flesh {
        &self.flesh
    }

    /// The field at `q` (in the node's frame), asking the node's list.
    #[inline]
    pub fn value(&self, q: V3) -> f32 {
        match &self.among {
            Some(list) => self.flesh.value_among(q, list),
            None => self.flesh.value(q),
        }
    }

    /// The node as it is for every point of the ball of radius `r` about `q`: its list cut to
    /// what such a point can ask ([`Flesh::meets_among`]); the same value at every such point.
    pub fn near(&self, q: V3, r: f32) -> Carnis {
        let mut out = Vec::new();
        self.flesh.meets_among(q, r, self.among.as_deref(), &mut out);
        Carnis { flesh: self.flesh.clone(), among: Some(out.into()), key: self.key }
    }

    /// Bounds of the node's field over the ball of radius `r` about `q` ([`Flesh::range_among`]).
    pub fn range(&self, q: V3, r: f32) -> (f32, f32) {
        self.flesh.range_among(q, r, self.among.as_deref())
    }

    /// The parts a sample asks, by [`Flesh::part_kind`], and the seams: the list's, or all.
    pub fn kinds_asked(&self) -> ([u64; 3], u64) {
        let mut k = [0u64; 3];
        let parts = self.flesh.parts();
        let mut seams = 0;
        let mut count = |i: usize| {
            if i < parts {
                k[self.flesh.part_kind(i)] += 1;
            } else {
                seams += 1;
            }
        };
        match &self.among {
            Some(list) => list.iter().for_each(|&i| count(usize::from(i))),
            None => (0..parts + self.flesh.seams()).for_each(count),
        }
        (k, seams)
    }

    /// How many parts and seams a sample asks the capsules of: the list's, or all.
    pub fn asked(&self) -> (usize, usize) {
        let parts = self.flesh.parts();
        match &self.among {
            Some(list) => {
                let split = list.partition_point(|&i| usize::from(i) < parts);
                (split, list.len() - split)
            }
            None => (parts, self.flesh.seams()),
        }
    }

    /// The same node with its flesh held at `keep` (the mesher's), asking every part.
    pub fn with_keep(&self, keep: f32) -> Result<Carnis, CaroError> {
        if keep == self.flesh.keep && self.among.is_none() {
            return Ok(self.clone());
        }
        Ok(Carnis::new(self.flesh.with_keep(keep)?))
    }
}

#[cfg(test)]
pub(crate) mod tests;
