//! **The cover and the sampler** (*tegmen*: NERVUS.md section 8a, part 1 (b), build item 8a.3):
//! a cover of the field's surface `Z` by cubes, refined where the surface is, that bounds how far
//! every point of `A Z` lies from a built mesh `M` (`D′`, the converse bound, one way), and a
//! sampler that brackets a point of `Z` in each cube not settled and proves a lower bound of that
//! point's distance from `M`. An instrument: it reads a mesh against its field and changes nothing
//! of how a mesh is made (T12).
//!
//! # The cube, the free test and the bound (Lemma C)
//!
//! "Let `Q` be a closed cube of side `g` in the field's frame and `o` its centre. (i) Every point of
//! `Q` lies within `(√3/2) g` of `o`. (ii) If `side(fl₃₂(o))` is certified and `r = min(|lo|, |hi|)
//! − ρ(o) > (√3/2) g`, then `Q` holds no point of `Z`. (iii) For every point `p` of `Q`, `dist(A p,
//! M) ≤ dist(A o, M) + s_max (√3/2) g`."
//!
//! **The cubes are exact.** The text leaves how a cube's corners and centre are computed to the
//! code ("a centre computed in `f64` adds its own, counted there"). Here every corner and centre is
//! an integer multiple of `2⁻⁴¹` m held exactly in `f64`: the start box's low corner is taken down to
//! a multiple of [`QUANTUM`] (`2⁻⁴⁰` m), `g_min` is taken as the nearest whole number of quanta
//! (it moves by at most `2⁻⁴¹` m: under a picometre), and `g₀` as `g_min · 2ᵏ`, the least such at
//! or above the `g₀` asked. Below [`MOST_COORDINATE`] (1024 m) those integers stay under `2⁵³`, so a
//! centre adds no rounding of its own, and `ρ(o)` is only its reading in `f32` (cujus's
//! `rounding`: `2⁻²² |o|₁`). The engine's choice, not the text's; reported to the lead.
//!
//! # The cover
//!
//! "Start from a box `B₀` that holds `Z`: `Flesh::reach_box(0)`." "Cut `B₀` into cubes of side
//! `g₀`, each split into eight while it is not settled, down to `g_min`. At each cube, one reading at
//! its centre, then the first of these that holds:"
//!
//! 1. **free**: Lemma C (ii) holds; the cube is dropped ([`Counts::freed`]);
//! 2. **clean**: "`u(Q) = dist(A o, M) + s_max (√3/2) g + η_M ≤ T`" ([`Cover::clean`]);
//! 3. **a fault**, where `g ≤ g_sample`: "a bracket from `o` (below) proves a point of `Z` farther
//!    than `T` from the mesh", **capped at the cube's scale** (`√3 g + 2σ(o) + ρ(o)`) and with
//!    its middle lying within the cube widened by its reach (`|m_c − o_c| ≤ g/2 + reach`) so a
//!    cube never stops on a far point outside itself; each fault is reported at its bracketed
//!    point (`Kept::place == sample.middle`, `rev-tegmen/1` M1) ([`Cover::faults`]);
//! 4. "else split, or at `g_min` kept as **unsettled**, with `u(Q)` and the bracket's lower reading"
//!    ([`Cover::unsettled`]).
//!
//! `dist(A o, M)` is 8a.1's reading ([`Proximus::nearest`]) at `y = A o` computed in `f64`
//! ([`ToModel::apply`]), and `η_M` is that reading's half-width plus `ρ_A(o)`, the rounding of `A o`
//! itself (part 1 (c); [`ToModel::apply_rounding`]).
//!
//! **The bound.** "Every point of `A Z` lies within `D′ = max u(Q)` of the mesh, the most over the
//! cubes kept (clean, faults and unsettled)" ([`Cover::d_prime`]): proved given the reading and B.
//! **A certificate, not a measurement**: where every kept cube is clean `D′` sits under `T` whatever
//! the truth below it, and at a fault it stands above the truth by up to `s_max √3 g_sample`.
//!
//! # The sampler
//!
//! "At a kept cube whose `u(Q)` passes `T`, one bracket from its centre along the slope estimated
//! there (D2's search, shared, not copied: any unit direction is sound, the slope only makes it
//! tighter)": [`bracket_by`], under the lesser of the caller's cap and the cube-scale cap
//! `√3 g + 2σ(o) + ρ(o)` (`rev-tegmen/1` M1), along the slope the caller's
//! [`Field::slope`] gives at `o` (`+Y` where it gives none, said by [`Sample::no_slope`]). "With
//! `m` the segment's middle and `w = t_b − t_a`, **`dist(A z*, M) ≥ dist(A m, M) − s_max w/2 −
//! η_M`** (with the ends' rounding as D2 counts it)": here `w/2` is taken with the direction's own
//! length (`(w/2)(1 + 2⁻⁵⁰)`), the ends' rounding is the bracket's `ρ_ends`, and the middle's own
//! rounding in `f64` is `4u (|o|₁ + 2 max(|t_a|, |t_b|))`; all three are multiplied by `s_max`
//! ([`Sample::lower`]). "Each such reading proves that **this** point of `Z` is at least that far
//! from the mesh; it says nothing of the points between samples, which only `D′` bounds."
//!
//! A bracket is sought at every cube not free and not clean whose `g ≤ g_sample` (with `g_sample =
//! g_min`, at `g_min` only), so at most one a cube. No bracket under the cap: the cube keeps its
//! upper bound only ([`Kept::sample`] is `None`).
//!
//! # What it costs, and its ceilings
//!
//! Every cube visited is a reading at its centre; each bracket is the slope (counted as six
//! readings, as the tie counts `Flesh::normal_at`) and the bracket's own readings. "Past the
//! ceiling the call is refused with the share done" ([`Refused::Ceiling`]): a cube is visited only
//! while the readings so far and the most one cube can take ([`MAX_VERTEX_READINGS`]) are within the
//! caller's [`Options::most_readings`] (section 5's 50 million by default). Each nearest reading has
//! 8a.1's own ceiling. Each kept-cube list (`clean_cubes`, `faults`, `unsettled`) is bounded to
//! [`Options::most_listed`] (at most [`MAX_LISTED`], AGENTS rule 15; `rev-tegmen/1` M2), keeping
//! the worst cubes (by `sample.lower`, then `u`) and counting every cube in [`Cover::counts`],
//! [`Cover::by_level`] and `*_omitted`. The cubes are walked depth first from the start cubes in
//! index order and their eight children in a fixed order: deterministic (F2), with no hashed
//! container, no thread and no clock.

use super::cujus::rounding;
use super::proximus::{self, Nearest, Proximus};
use super::vinculum::{bracket_by, Bracket, ToModel, Value, FAR_CAP, MAX_TIE_READINGS, MAX_VERTEX_READINGS};
use crate::caro::Flesh;
use crate::dmath;
use specula_core::numerus::{up, U};
use std::cell::RefCell;
use std::fmt;

/// The cubes' quantum: every corner of a cube is an integer multiple of it (`2⁻⁴⁰` m).
pub const QUANTUM: f64 = 1.0 / 1_099_511_627_776.0;

/// The largest coordinate, metres, the start box may reach: below it every centre is exact.
pub const MOST_COORDINATE: f64 = 1024.0;

/// The most levels from `g₀` down to `g_min` (`g₀ ≤ 2⁴⁰ g_min`).
pub const MOST_LEVELS: u32 = 40;

/// Readings a bracket's slope is counted as (`Flesh::normal_at`'s six, as the tie counts it).
pub const SLOPE_READINGS: usize = 6;

/// Default ceiling on each kept-cube list (`clean_cubes`, `faults`, `unsettled`; AGENTS rule 15).
pub const DEFAULT_MOST_LISTED: usize = 4_096;

/// Hard upper bound on [`Options::most_listed`] (AGENTS rule 15; `rev-tegmen/1` M2).
pub const MAX_LISTED: usize = 65_536;

/// `√3/2`, the half-diagonal of a unit cube, as `f64` reads it (a product with it is rounded up
/// by three steps).
const HALF_ROOT3: f64 = 0.866_025_403_784_438_6;

fn down(x: f64, n: u32) -> f64 {
    (0..n).fold(x, |x, _| x.next_down())
}
fn norm1(a: [f64; 3]) -> f64 {
    a[0].abs() + a[1].abs() + a[2].abs()
}
fn f32s(p: [f64; 3]) -> [f32; 3] {
    p.map(|x| x as f32)
}

/// The reading function the cover reads `Z` through, and the slope a bracket is sought along. The
/// crate's own (a test gives a field in closed form or a reading pushed by `σ`, T14); outside the
/// crate the reading is always the flesh's ([`cover`]).
pub(crate) struct Field<'a> {
    /// `side(q) -> [lo, hi]` holding `H(q)`.
    pub(crate) read: &'a dyn Fn([f32; 3]) -> Value,
    /// The field's slope at a field-frame point (any direction is sound; `None`: `+Y`).
    pub(crate) slope: &'a dyn Fn([f64; 3]) -> Option<[f64; 3]>,
}

/// What a cover is asked: `T` and the cubes' sizes (NERVUS.md 8a part 5: `T₀` = 2 mm under the
/// slack, `g_min = T/4`, `g_sample = g_min` for every run a rule reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// `T`, metres (model frame): a cube is clean when `u(Q) ≤ T`, a sample a fault when its lower
    /// reading passes `T`.
    pub t: f64,
    /// The smallest cube's side, metres (field frame).
    pub g_min: f64,
    /// The start cubes' side asked, metres (field frame): taken as `g_min · 2ᵏ`, the least at or
    /// above it.
    pub g0: f64,
    /// Cubes of side at most this are bracketed (field frame; taken, as `g_min` is, to the nearest
    /// whole number of quanta, so that `g_sample = g_min` brackets the cubes of side `g_min`).
    pub g_sample: f64,
    /// The cap a bracket is sought under (field frame).
    pub cap: f64,
    /// The ceiling: the most readings of the field the call may take.
    pub most_readings: usize,
    /// Hard ceiling on each kept-cube list (`clean_cubes`, `faults`, `unsettled`), at most
    /// [`MAX_LISTED`] (AGENTS rule 15). The worst cubes (by `sample.lower`, then `u`) are kept;
    /// every cube is still counted in [`Cover::counts`], [`Cover::by_level`] and `*_omitted`.
    pub most_listed: usize,
    /// Whether clean cubes are listed up to [`Options::most_listed`] (else they are counted only).
    pub list_clean: bool,
}

impl Options {
    /// A run at `T` = `t` from start cubes of about `g0`: `g_min = T/4`, `g_sample = g_min`, the
    /// tie's cap ([`FAR_CAP`]), section 5's ceiling ([`MAX_TIE_READINGS`]) and
    /// [`DEFAULT_MOST_LISTED`] entries per list; clean cubes counted.
    pub fn at(t: f64, g0: f64) -> Options {
        Options { t, g_min: t / 4.0, g0, g_sample: t / 4.0, cap: FAR_CAP, most_readings: MAX_TIE_READINGS, most_listed: DEFAULT_MOST_LISTED, list_clean: false }
    }
}

/// Why a cover was not made: each with the numbers that decided it.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// An option is not a finite positive number, or outside what the cubes can be (`what` names it).
    Option { what: &'static str, value: f64 },
    /// The start box is not finite, is inverted, or reaches past [`MOST_COORDINATE`].
    Box { lo: [f64; 3], hi: [f64; 3] },
    /// The flesh gives no box holding its surface (`reach_box(0)` is `None`: 0 is at or past its
    /// held level).
    NoBox,
    /// A nearest reading on the mesh was refused (8a.1's own ceiling or a bad point).
    Nearest { point: [f64; 3], why: proximus::Refused },
    /// The next cube could pass the ceiling: refused with the share done.
    /// The next cube could pass the ceiling: refused with the share done (`counts`: what was spent,
    /// by kind).
    Ceiling { readings: usize, most: usize, cubes: u64, roots_done: u64, roots: u64, counts: Box<Counts> },
}

impl Refused {
    /// A short machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Refused::Option { .. } => "option",
            Refused::Box { .. } => "start_box",
            Refused::NoBox => "no_start_box",
            Refused::Nearest { .. } => "nearest_refused",
            Refused::Ceiling { .. } => "ceiling",
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Option { what, value } => write!(f, "the cover's {what} of {value} is not one it can take"),
            Refused::Box { lo, hi } => write!(f, "the start box {lo:?} to {hi:?} is not finite, is inverted or reaches past {MOST_COORDINATE} m"),
            Refused::NoBox => write!(f, "the flesh gives no box holding its surface at level 0"),
            Refused::Nearest { point, why } => write!(f, "the nearest reading at {point:?} was refused: {}", why.code()),
            Refused::Ceiling { readings, most, cubes, roots_done, roots, .. } => {
                write!(f, "{cubes} cubes visited and {roots_done} of {roots} start cubes done in {readings} readings: the next cube could pass the ceiling of {most}")
            }
        }
    }
}

impl std::error::Error for Refused {}

/// One bracket's sample: a point `z*` of `Z` proved on the segment between `ends`, and the lower
/// bound of its distance from the mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The unit direction (field frame) the bracket was sought along.
    pub direction: [f64; 3],
    /// Whether `direction` is the `+Y` fallback: the field gave no slope at the centre.
    pub no_slope: bool,
    /// D2's bracket from the cube's centre.
    pub bracket: Bracket,
    /// The bracket's ends as read (`f32`, field frame): `z*` lies on the segment between.
    pub ends: [[f32; 3]; 2],
    /// `m`, the segment's middle (field frame, computed in `f64`).
    pub middle: [f64; 3],
    /// `dist(A m, M)` computed (`d̂`), and its face.
    pub near: f64,
    pub face: u32,
    /// `η_M` at `m`: the reading's half-width and `ρ_A(m)`.
    pub eta: f64,
    /// How far `z*` may be from `m` (field frame): `(w/2)(1 + 2⁻⁵⁰) + ρ_ends + m`'s rounding.
    pub reach: f64,
    /// The lower reading: `dist(A z*, M)` is at least this (model frame, metres).
    pub lower: f64,
    /// The readings this bracket took (its slope's six and its own).
    pub readings: usize,
}

/// A cube kept: clean, a fault or unsettled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kept {
    /// `o`, the centre (field frame, exact).
    pub centre: [f64; 3],
    /// Where the kept cube is reported (field frame): the bracketed point [`Sample::middle`] when
    /// a sample was found (always for a fault, `rev-tegmen/1` M1), else the cube's centre `o`.
    pub place: [f64; 3],
    /// `g`, the side (field frame).
    pub side: f64,
    /// Its level: 0 a start cube, each split one more.
    pub level: u32,
    /// The reading at `fl₃₂(o)`.
    pub value: Value,
    /// `dist(A o, M)` computed (`d̂`) and its face.
    pub near: f64,
    pub face: u32,
    /// `η_M`: the reading's half-width and `ρ_A(o)`.
    pub eta: f64,
    /// `u(Q)`: every point of `A (Z ∩ Q)` lies within it of the mesh.
    pub u: f64,
    /// The bracket's sample, where one was sought and found.
    pub sample: Option<Sample>,
}

/// Kept cubes counted at one level of the cover (level 0 is `g₀`, `levels` is `g_min`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelCounts {
    pub clean: u64,
    pub faults: u64,
    pub unsettled: u64,
}

/// The clean cubes, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clean {
    /// How many.
    pub count: u64,
    /// Their extent, `Σ g²` (part 4's measure; field frame, square metres).
    pub extent: f64,
    /// The most `u(Q)` among them.
    pub most_u: f64,
}

/// What the cover spent, by kind (test (ix) reports them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Cubes visited (each one reading at its centre).
    pub visited: u64,
    /// Cubes dropped as free.
    pub freed: u64,
    /// Cubes split into eight.
    pub parents: u64,
    /// Cubes kept clean, as faults, unsettled.
    pub clean: u64,
    pub faults: u64,
    pub unsettled: u64,
    /// Brackets sought, and found under the cap.
    pub brackets: u64,
    pub bracketed: u64,
    /// Nearest readings on the mesh.
    pub nearest: u64,
    /// Readings of the field: at centres, counted for slopes, and by the brackets.
    pub centre_readings: usize,
    pub slope_readings: usize,
    pub bracket_readings: usize,
}

impl Counts {
    /// Every reading of the field the cover took.
    pub fn readings(&self) -> usize {
        self.centre_readings + self.slope_readings + self.bracket_readings
    }
}

/// A cover of `Z` and its bound `D′`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    /// `B₀` as given (field frame).
    pub start: ([f64; 3], [f64; 3]),
    /// The cubes' corner (a multiple of [`QUANTUM`] at or below `B₀`'s low corner).
    pub anchor: [f64; 3],
    /// `g₀` and `g_min` as taken (field frame).
    pub g0: f64,
    pub g_min: f64,
    /// Levels below the start cubes (`g₀ = g_min · 2^levels`).
    pub levels: u32,
    /// The start cubes along each axis.
    pub roots: [u64; 3],
    /// `s_max` of `A`, as `u(Q)` took it.
    pub s_max: f64,
    /// `T` as asked.
    pub t: f64,
    /// `D′ = max u(Q)` over the kept cubes (0 where none is kept: no point of `Z` in `B₀`).
    pub d_prime: f64,
    /// The clean cubes, counted.
    pub clean: Clean,
    /// The ceiling applied to each kept-cube list (`clean_cubes`, `faults`, `unsettled`).
    pub most_listed: usize,
    /// At most `most_listed` worst clean cubes, where [`Options::list_clean`] asked for them.
    pub clean_cubes: Vec<Kept>,
    /// Clean cubes not in `clean_cubes` (all of them when `list_clean` is `false`).
    pub clean_omitted: u64,
    /// At most `most_listed` worst faults (by `sample.lower`, then `u`).
    pub faults: Vec<Kept>,
    /// Fault cubes not in `faults`.
    pub faults_omitted: u64,
    /// At most `most_listed` worst cubes kept unsettled at `g_min` (by `sample.lower`, then `u`).
    pub unsettled: Vec<Kept>,
    /// Unsettled cubes not in `unsettled`.
    pub unsettled_omitted: u64,
    /// Kept cubes counted by level (`0..=levels`, at most `MOST_LEVELS + 1` entries).
    pub by_level: Vec<LevelCounts>,
    /// What it spent.
    pub counts: Counts,
}

/// The cubes' lattice for a start box (the module's text, "The cubes are exact"): the anchor in
/// quanta, `g_min` in quanta, the levels and the start cubes along each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lattice {
    pub(crate) anchor: [i64; 3],
    pub(crate) g_min: i64,
    pub(crate) levels: u32,
    pub(crate) roots: [u64; 3],
    /// `g_sample` in whole quanta.
    pub(crate) sample: i64,
}

impl Lattice {
    /// The lattice for `B₀` and the options, or why not.
    pub(crate) fn of(lo: [f64; 3], hi: [f64; 3], opts: &Options) -> Result<Lattice, Refused> {
        let positive = |what: &'static str, v: f64| if v.is_finite() && v > 0.0 { Ok(()) } else { Err(Refused::Option { what, value: v }) };
        positive("t", opts.t)?;
        positive("g_min", opts.g_min)?;
        positive("g0", opts.g0)?;
        if !(opts.g_sample.is_finite() && opts.g_sample >= opts.g_min) {
            return Err(Refused::Option { what: "g_sample", value: opts.g_sample });
        }
        if opts.cap.is_nan() || opts.cap < 0.0 {
            return Err(Refused::Option { what: "cap", value: opts.cap });
        }
        if opts.most_listed > MAX_LISTED {
            return Err(Refused::Option { what: "most_listed", value: opts.most_listed as f64 });
        }
        let inside = |v: f64| v.is_finite() && v.abs() <= MOST_COORDINATE;
        if !(lo.iter().chain(hi.iter()).all(|&v| inside(v)) && (0..3).all(|c| lo[c] <= hi[c])) {
            return Err(Refused::Box { lo, hi });
        }
        // g_min in whole quanta (a division by a power of two is exact).
        let g_min = dmath::round_f64(opts.g_min / QUANTUM);
        if !(1.0..=MOST_COORDINATE / QUANTUM).contains(&g_min) {
            return Err(Refused::Option { what: "g_min", value: opts.g_min });
        }
        let g_min = g_min as i64;
        let mut levels = 0u32;
        while ((g_min << levels) as f64) * QUANTUM < opts.g0 {
            levels += 1;
            if levels > MOST_LEVELS || (g_min << levels) as f64 * QUANTUM > 2.0 * MOST_COORDINATE {
                return Err(Refused::Option { what: "g0", value: opts.g0 });
            }
        }
        let side = g_min << levels;
        let anchor = lo.map(|v| dmath::floor_f64(v / QUANTUM) as i64);
        let roots = [0, 1, 2].map(|c| {
            let span = dmath::ceil_f64(hi[c] / QUANTUM) as i64 - anchor[c];
            (span.max(1) as u64).div_ceil(side as u64)
        });
        let sample = dmath::round_f64(opts.g_sample / QUANTUM).min(i64::MAX as f64) as i64;
        Ok(Lattice { anchor, g_min, levels, roots, sample })
    }

    /// A corner of the lattice along axis `c`, `i` smallest cubes from the anchor, metres (exact).
    pub(crate) fn corner(&self, c: usize, i: i64) -> f64 {
        (self.anchor[c] + i * self.g_min) as f64 * QUANTUM
    }

    /// The centre of the cube whose low corner is `i` smallest cubes from the anchor and whose side
    /// is `2^s` smallest cubes, metres (exact: an integer of `2⁻⁴¹` m under `2⁵³`).
    fn centre(&self, i: [i64; 3], s: u32) -> [f64; 3] {
        [0, 1, 2].map(|c| (2 * (self.anchor[c] + i[c] * self.g_min) + (self.g_min << s)) as f64 * (QUANTUM / 2.0))
    }
}

/// The cover of `flesh`'s surface against the mesh `mesh` (model frame, through `a`), from `B₀ =
/// flesh.reach_box(0)`, read through the flesh's own reading (`vinculum::side`) and slope
/// (`Flesh::normal_at`).
pub fn cover(flesh: &Flesh, a: &ToModel, mesh: &Proximus, opts: &Options) -> Result<Cover, Refused> {
    let (lo, hi) = flesh.reach_box(0.0).ok_or(Refused::NoBox)?;
    let near = RefCell::new(Vec::new());
    let read = |q: [f32; 3]| super::vinculum::side(flesh, q);
    let slope = |o: [f64; 3]| flesh.normal_at(o, &mut near.borrow_mut()).map(|n| n.map(f64::from));
    cover_by(&Field { read: &read, slope: &slope }, a, mesh, (lo.map(f64::from), hi.map(f64::from)), opts)
}

/// [`cover`] read through `field`, from the start box `b0` (field frame), which the caller says
/// holds `Z`.
pub(crate) fn cover_by(field: &Field, a: &ToModel, mesh: &Proximus, b0: ([f64; 3], [f64; 3]), opts: &Options) -> Result<Cover, Refused> {
    let lattice = Lattice::of(b0.0, b0.1, opts)?;
    let s_max = a.s_max();
    let mut out = Cover {
        start: b0,
        anchor: [0, 1, 2].map(|c| lattice.corner(c, 0)),
        g0: (lattice.g_min << lattice.levels) as f64 * QUANTUM,
        g_min: lattice.g_min as f64 * QUANTUM,
        levels: lattice.levels,
        roots: lattice.roots,
        s_max,
        t: opts.t,
        d_prime: 0.0,
        clean: Clean::default(),
        most_listed: opts.most_listed,
        clean_cubes: Vec::new(),
        clean_omitted: 0,
        faults: Vec::new(),
        faults_omitted: 0,
        unsettled: Vec::new(),
        unsettled_omitted: 0,
        by_level: vec![LevelCounts::default(); lattice.levels as usize + 1],
        counts: Counts::default(),
    };
    let roots = lattice.roots.iter().fold(1u64, |n, &r| n.saturating_mul(r));
    let step = 1i64 << lattice.levels;
    let mut stack: Vec<([i64; 3], u32)> = Vec::new();
    let mut done = 0u64;
    for iz in 0..lattice.roots[2] as i64 {
        for iy in 0..lattice.roots[1] as i64 {
            for ix in 0..lattice.roots[0] as i64 {
                stack.push(([ix * step, iy * step, iz * step], lattice.levels));
                while let Some((at, s)) = stack.pop() {
                    if out.counts.readings() + MAX_VERTEX_READINGS > opts.most_readings {
                        return Err(Refused::Ceiling { readings: out.counts.readings(), most: opts.most_readings, cubes: out.counts.visited, roots_done: done, roots, counts: Box::new(out.counts) });
                    }
                    if visit(field, a, mesh, opts, &lattice, at, s, &mut out)? {
                        // Split: the eight children, pushed so that they are visited in order.
                        let half = 1i64 << (s - 1);
                        for b in (0..8u32).rev() {
                            let d = [b & 1, (b >> 1) & 1, b >> 2].map(|x| i64::from(x) * half);
                            stack.push(([at[0] + d[0], at[1] + d[1], at[2] + d[2]], s - 1));
                        }
                    }
                }
                done += 1;
            }
        }
    }
    finish_kept(&mut out.clean_cubes, opts.most_listed);
    finish_kept(&mut out.faults, opts.most_listed);
    finish_kept(&mut out.unsettled, opts.most_listed);
    out.clean_omitted = out.counts.clean.saturating_sub(out.clean_cubes.len() as u64);
    out.faults_omitted = out.counts.faults.saturating_sub(out.faults.len() as u64);
    out.unsettled_omitted = out.counts.unsettled.saturating_sub(out.unsettled.len() as u64);
    Ok(out)
}

/// Worst kept cube first: higher proved lower reading, then higher `u`, then level and centre
/// for total deterministic order.
fn worst_first(a: &Kept, b: &Kept) -> std::cmp::Ordering {
    let la = a.sample.map_or(f64::NEG_INFINITY, |s| s.lower);
    let lb = b.sample.map_or(f64::NEG_INFINITY, |s| s.lower);
    lb.total_cmp(&la)
        .then_with(|| b.u.total_cmp(&a.u))
        .then_with(|| a.level.cmp(&b.level))
        .then_with(|| a.centre[0].total_cmp(&b.centre[0]))
        .then_with(|| a.centre[1].total_cmp(&b.centre[1]))
        .then_with(|| a.centre[2].total_cmp(&b.centre[2]))
}

/// Keeps at most `cap` worst entries in `list`, compacting at `2 * cap` so peak memory is bounded.
fn push_kept(list: &mut Vec<Kept>, item: Kept, cap: usize) {
    if cap == 0 {
        return;
    }
    list.push(item);
    if list.len() >= cap.saturating_mul(2) {
        list.sort_by(worst_first);
        list.truncate(cap);
    }
}

fn finish_kept(list: &mut Vec<Kept>, cap: usize) {
    if cap == 0 {
        list.clear();
        return;
    }
    list.sort_by(worst_first);
    list.truncate(cap);
}

/// Whether the bracket's middle lies within the cube widened by the bracket's reach: by the
/// triangle inequality, any crossing `z*` inside `Q` satisfies `|m_c − o_c| ≤ g/2 + reach`.
fn in_cube(sm: &Sample, o: [f64; 3], g: f64) -> bool {
    let limit = up(g / 2.0 + sm.reach, 1);
    (0..3).all(|c| (sm.middle[c] - o[c]).abs() <= limit)
}

/// One cube: its reading, then free, clean, a fault, or split (`true`) or kept unsettled.
#[allow(clippy::too_many_arguments, reason = "the cover's state, threaded through one cube")]
fn visit(field: &Field, a: &ToModel, mesh: &Proximus, opts: &Options, lattice: &Lattice, at: [i64; 3], s: u32, out: &mut Cover) -> Result<bool, Refused> {
    let g = (lattice.g_min << s) as f64 * QUANTUM;
    let level = lattice.levels - s;
    let o = lattice.centre(at, s);
    let value = (field.read)(f32s(o));
    out.counts.visited += 1;
    out.counts.centre_readings += 1;
    // Lemma C (ii): ρ(o) is the reading's rounding only, the centre being exact.
    let rho = rounding(o);
    let half = up(HALF_ROOT3 * g, 3);
    let r = down(value.free() - rho, 1);
    if r > half {
        out.counts.freed += 1;
        return Ok(false);
    }
    let s_max = out.s_max;
    let (n, eta) = nearest(a, mesh, o, &mut out.counts)?;
    // u(Q) = dist(A o, M) + s_max (√3/2) g + η_M, rounded up.
    let u = up(up(n.distance + eta, 1) + up(s_max * half, 1), 1);
    let kept = |sample: Option<Sample>| {
        let place = sample.map_or(o, |sm| sm.middle);
        Kept { centre: o, place, side: g, level, value, near: n.distance, face: n.face, eta, u, sample }
    };
    if u <= opts.t {
        out.counts.clean += 1;
        out.by_level[level as usize].clean += 1;
        out.clean.count += 1;
        out.clean.extent += g * g;
        out.clean.most_u = out.clean.most_u.max(u);
        out.d_prime = out.d_prime.max(u);
        if opts.list_clean {
            push_kept(&mut out.clean_cubes, kept(None), opts.most_listed);
        }
        return Ok(false);
    }
    let mut sample = None;
    if lattice.g_min << s <= lattice.sample {
        // Cap the bracket at the cube's scale: √3 g + 2σ(o) + ρ(o) (`rev-tegmen/1` M1).
        let width = if value.lo.is_finite() && value.hi.is_finite() { (value.hi - value.lo).max(0.0) } else { 0.0 };
        let cube_cap = up(up(2.0 * half + width, 1) + rho, 1);
        let cap = opts.cap.min(cube_cap);
        sample = sampled(field, a, mesh, cap, o, value, &mut out.counts)?;
        if sample.is_some_and(|sm: Sample| sm.lower > opts.t && in_cube(&sm, o, g)) {
            out.counts.faults += 1;
            out.by_level[level as usize].faults += 1;
            out.d_prime = out.d_prime.max(u);
            push_kept(&mut out.faults, kept(sample), opts.most_listed);
            return Ok(false);
        }
    }
    if s > 0 {
        out.counts.parents += 1;
        return Ok(true);
    }
    out.counts.unsettled += 1;
    out.by_level[level as usize].unsettled += 1;
    out.d_prime = out.d_prime.max(u);
    push_kept(&mut out.unsettled, kept(sample), opts.most_listed);
    Ok(false)
}

/// `dist(A x, M)`'s reading at the field-frame point `x` and its `η_M` (the reading's half-width and
/// `ρ_A(x)`, rounded up).
fn nearest(a: &ToModel, mesh: &Proximus, x: [f64; 3], counts: &mut Counts) -> Result<(Nearest, f64), Refused> {
    let y = a.apply(x);
    counts.nearest += 1;
    let n = mesh.nearest(y).map_err(|why| Refused::Nearest { point: y, why })?;
    Ok((n, up(n.eta + a.apply_rounding(x), 1)))
}

/// The sampler at the centre `o` (field frame) whose reading is `value`: one bracket along the
/// slope under `cap`, and its lower reading (the module's text). `None`: no bracket under the cap.
fn sampled(field: &Field, a: &ToModel, mesh: &Proximus, cap: f64, o: [f64; 3], value: Value, counts: &mut Counts) -> Result<Option<Sample>, Refused> {
    counts.brackets += 1;
    counts.slope_readings += SLOPE_READINGS;
    let (direction, no_slope) = match (field.slope)(o).and_then(unit) {
        Some(u) => (u, false),
        None => ([0.0, 1.0, 0.0], true),
    };
    let mut evals = 0usize;
    let found = bracket_by(field.read, o, value, direction, cap, &mut evals);
    counts.bracket_readings += evals;
    let Some(bracket) = found else { return Ok(None) };
    counts.bracketed += 1;
    // The ends as bracket_by reads them.
    let point = |t: f64| f32s([0, 1, 2].map(|k| o[k] + t * direction[k]));
    let ends = [point(bracket.t_a), point(bracket.t_b)];
    let mid = bracket.t_a + (bracket.t_b - bracket.t_a) / 2.0;
    let middle = [0, 1, 2].map(|k| o[k] + mid * direction[k]);
    // w = |t_b − t_a|: the far end lies on either side of the centre.
    let w = up((bracket.t_b - bracket.t_a).abs(), 1);
    let own = up(4.0 * U * (norm1(o) + 2.0 * bracket.t_a.abs().max(bracket.t_b.abs())), 2);
    let half_w = up(w / 2.0 * (1.0 + 1.0 / 1_125_899_906_842_624.0), 1);
    let reach = up(up(half_w + bracket.ends, 1) + own, 1);
    let (n, eta) = nearest(a, mesh, middle, counts)?;
    // dist(A z*, M) ≥ dist(A m, M) − s_max |z* − m| − η_M.
    let lower = down(down(n.distance - eta, 1) - up(a.s_max() * reach, 1), 1);
    Ok(Some(Sample { direction, no_slope, bracket, ends, middle, near: n.distance, face: n.face, eta, reach, lower, readings: SLOPE_READINGS + evals }))
}

/// The unit direction of `v`, or `None`.
fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n.is_finite() && n > 1.0e-12).then(|| v.map(|x| x / n))
}

#[cfg(test)]
mod tests;
