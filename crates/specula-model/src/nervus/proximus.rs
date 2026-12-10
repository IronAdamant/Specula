//! **The nearest point on a mesh** (NERVUS.md, section 8a, build item 8a.1, as part 1 (c) gives
//! it): for a point `y`, the nearest face of a triangle mesh `M`, the region of that face the
//! nearest point is in, and `d̂`, the distance computed in `f64`, with an interval that holds the
//! true `dist(y, M)` and its half-width `η_M`; a bucket grid of the faces whose search by shells
//! names the face, and gives the `d̂`, that reading every face gives, to the bit; the first hit of a
//! ray, watertight; and the winding number of a closed mesh about a point, judged. It reads a mesh
//! and changes nothing of how a mesh is made (T12). Deterministic: `f64` arithmetic in a fixed
//! order, `dmath` for the one transcendental (`atan2`, in the winding number), ordered containers,
//! ties to the lower face index; no threads, no clock.
//!
//! # One face: its seven regions, decided as the least of candidates
//!
//! The regions are the three corners, the three edges' insides and the face's inside, and no
//! branch on a sign that rounding could flip chooses among them. `u = 2⁻⁵³`; the corners are `f32`,
//! exact in `f64`; a length is computed and rounded up (`(1 + 2⁻⁵⁰)` and a step); `a ⊠ b` is the
//! cross product of the vectors of absolute values with each `−` made `+`, so `|a × b| ≤ |a ⊠ b| ≤
//! √2 |a||b|`.
//!
//! - **An edge** `[a, b]`, `e = b − a`, `f = y − a`: `t = f·e / e·e` clamped to `[0, 1]` (`t = 0`
//!   where `e·e = 0`, which in `f64` is only `e = 0`), `d̂_e = |f − t e|`. **Lemma E:**
//!   `|d̂_e − dist(y, [a, b])| ≤ e_e = 2⁻⁴⁸ (|f| + |e|)`: the computed `t` is in `[0, 1]`, so
//!   `a + t e` is a point of the edge; `D(t) = |f − t e|` is read within `5u|f| + 6u|e|`; `D` is
//!   `|e|`-Lipschitz in `t` and `|e||t − t*| ≤ 11u|f|`. No division by an edge's length survives, so
//!   an edge of any length, 0 included, reads within `e_e`. A corner's region is an edge's clamped
//!   end. The roundings counted are relative: where a product or a sum falls below `2⁻¹⁰²²`, `e_e`
//!   is taken at least `2⁻⁵⁰⁰` m (`UNDERFLOW_FLOOR`, the engine's own, with its derivation).
//! - **The face.** `n = (v₁ − v₀) × (v₂ − v₀)` computed (`n̂`), `Ñ = |(v₁ − v₀) ⊠ (v₂ − v₀)|`, and
//!   the face's number `κ = Ñ / (|n̂| − 2⁻⁵⁰ Ñ)` rounded up (`|n̂ − n| ≤ 8uÑ`), infinite where that
//!   denominator is not positive (no area certified). `κ` is the cross product's condition as it is
//!   computed in the model's axes, not the face's shape: at most about `√2` over the sine of the
//!   angle at `v₀`, so large only for a thin face, but 1 for a face however thin whose edges lie in
//!   a coordinate plane with one along an axis (nothing cancels there, and the certified test is
//!   rightly used). For each edge `i` (`v_i → v_{i+1}`), `s_i = n · ((v_{i+1} − v_i) × (y − v_i))`, all
//!   three positive exactly when the foot of `y` on the face's plane lies inside the face; computed
//!   within `ε_i = 2⁻⁴⁸ Ñ |(v_{i+1} − v_i) ⊠ (y − v_i)|`. **Certified inside** where `κ ≤ κ₀ = 2²⁰`
//!   and every `ŝ_i > ε_i`: the nearest point is the foot, `d̂_T = |n̂ · f| / |n̂|` (`f = y − v₀`),
//!   and `[lo_T, hi_T] = d̂_T ∓ 2⁻⁴⁸ κ |f|`, that spread taken at least `UNDERFLOW_FLOOR` too.
//! - **Otherwise the edges:** `d̂_T = min d̂_{e_i}`, `hi_T = min (d̂_{e_i} + e_{e_i})`, `lo_T = min
//!   (d̂_{e_i} − e_{e_i}) − b_T`. **Lemma B:** `dist(y, T) ≥ dist(y, ∂T) − b_T`, `b_T = min(r̄, min over
//!   the sides not certified of 2⁻⁴⁶ κ |y − v_i|)` where the face test was tried and `b_T = r̄` where
//!   it was not (`κ > κ₀`), `r̄ = (|n̂| + 2⁻⁵⁰ Ñ) / (2 ℓ̂)` rounded up (`ℓ̂` the longest edge rounded
//!   down; `r̄ = 0` where `ℓ̂ = 0`): when the foot is inside, `dist(y, ∂T) ≤ h + δ`, `δ` its distance
//!   in the plane to the boundary, at most the inradius `≤ |n|/(2ℓ)`, and at most `2ε_i / (|n||v_{i+1}
//!   − v_i|) ≤ 2⁻⁴⁶ κ |y − v_i|` from a side whose `ŝ_i ≤ ε_i`.
//!
//! **A face of zero or near-zero area is read by its edges, never refused**, and no division by its
//! area is made: its edges are points of it, so it is never read nearer than it is (`hi_T`) and at
//! most `b_T ≤ 2⁻²⁰ ℓ` farther (`lo_T`). Refusing it would blind the instrument where the mesher is
//! worst. Such faces at the mesh's own coordinates are counted ([`Proximus::thin_faces`]).
//!
//! # The mesh, its `η_M`, and the grid's exact search
//!
//! `d̂ = min d̂_T` (ties to the lower face: the face named); `dist(y, M) ∈ [min lo_T, min hi_T]` over
//! the faces read; **`η_M = max(min hi_T − d̂, d̂ − min lo_T)`**, rounded up. The text's `η_M` also
//! adds `ρ_A`, the rounding of a `y` computed as `A o` from a field-frame point; this module is
//! given `y` itself, for which `ρ_A` is 0, so [`Nearest::eta`] leaves it out and a caller that
//! computed `y` (item 8a.2's `MeshAt`) adds its own `ρ_A(o)` to it (`dist(·, M)` is 1-Lipschitz).
//! Leaving it out here is never unsafe for the `y` this module is given; adding it here would
//! need `A` and `o`, which this module never sees.
//!
//! Each face is listed in every cell of a uniform grid its box meets (in face order). A query reads
//! shells of cells at Chebyshev distance `k = 0, 1, …` about its own cell (clamped into the grid).
//! A face past shell `k` lies at least `s_k = √(|o|² + (k g − pad)²)` from `y` (rounded down; `g`
//! the cell, `o` the gap per axis from `y` to the grid's box, `pad = 2⁻²⁸ g` for the rounding of a
//! cell index, which is monotone in the coordinate). The search **stops after shell `k` only when
//! `s_k (1 − 2⁻²⁷) − 2⁻²⁷ ℓ_max > d̂`** over the faces seen so far (`ℓ_max` the mesh's longest
//! edge): a face not yet seen then reads `d̂_T ≥ hi_T − (2⁻²⁸ (dist + ℓ_max) + 2⁻⁴⁸ ℓ_max)` above the
//! best, so the search names the face reading every face names
//! ([`Proximus::nearest_by_every_face`]), with the same `d̂` to the bit; and it lies farther than
//! `d̂ ≥ min lo_T`, so the interval from the faces read holds `dist(y, M)`. A face whose own box is
//! that far is skipped by the same rule.
//!
//! # The first hit of a ray, watertight
//!
//! Woop, Benthin and Wald's test (2013), in `f64`: the corners are moved to the ray's origin,
//! sheared so the ray runs along an axis, and the three edge functions are signed areas in that
//! plane. An edge shared by two faces gives them exactly opposite values (the same two products,
//! subtracted the other way), so a ray never passes between them. An edge function exactly 0 (the
//! ray through an edge or a corner) counts only on a **top-left** edge, a fixed rule on the edge's
//! direction in that plane (the point taken as moved by a fixed infinitesimal vector), so a ray
//! through a shared edge, or through a corner of a fan of consistently wound faces, hits one face,
//! once. A ray that grazes a fold's edge (one face toward it, its neighbour away) hits both or
//! neither, which keeps a count of crossings right. **The hit's `t` is the one computed, and its
//! rounding is not bounded**: the text (part 1 (c), 8a.1) bounds the nearest point's rounding and
//! says only "exact but for the hit's rounding" of the error along a ray (part 2); a bound on it is
//! owed to item 8a.2's text, which reads `t_M`, and none is derived here. Which faces are hit, and
//! how many times, is exact in the sense above (the sheared corners' rounding is the same for two
//! faces that share them).
//!
//! # The winding number, judged
//!
//! The crate's one winding number ([`crate::inversa::winding_number`]: the faces' signed solid
//! angles over `4π`, Van Oosterom and Strackee's formula with `dmath::atan2_f64`), summed over every
//! face as it is wound, in order. [`Proximus::side`] names its judgement: the integer `k` nearest
//! the sum, where the sum lies within 1/4 of it (the engine's choice, not derived) and the point is
//! farther than `η_M` from every face; else **not judged**, with which of the two failed. `k = 1`
//! **inside**, `k = 0` **outside**, any other `k` **wrapped `k` times** (2 or more: a fold or two
//! sheets over one place; −1: inside a piece wound inside out), never called inside or outside.
//!
//! "Farther than `η_M` from every face" is read as **proved** farther: the interval's low end, a
//! proved lower bound of `dist(y, M)` rounded down, is above `η_M` (`lo > η_M`). That is the safe
//! direction: a point the text would judge only on its computed distance (`d̂ > η_M`) and whose true
//! distance could still be under `η_M` is not judged. (The first coder wrote `d̂ − η_M > η_M`, the
//! same proof with one more rounding in it, a subtraction that may round up; `lo ≥ d̂ − η_M` by
//! `η_M`'s definition, so `lo > η_M` holds wherever the exact `d̂ − η_M > η_M` does.)
//! The text does not say which of `d̂` and `lo` it means: reported to the lead.
//!
//! # What each reading costs, and its ceiling
//!
//! - [`Proximus::nearest`]: the cells of the shells it reads and the faces listed in them, counted
//!   as steps; past [`MOST_STEPS`] it is refused ([`Refused::TooMuchWork`]). The shells' loops are
//!   clamped to the grid and never walk a plane or a row with no cell of the shell in it, so they
//!   pass at most three times for each cell read, and every shell read reads at least one cell:
//!   a reading is at most [`MOST_STEPS`] steps and one face reading an entry, however thin the
//!   grid. The loops' passes are at most `3 · (MOST_STEPS + one shell)`, a shell at most
//!   [`MOST_CELLS`] cells: once the steps pass [`MOST_STEPS`] no further cell is read, but the
//!   shell under way is walked to its end, uncounted (rev-prox/2, finding 4). (Before rev-prox/1 the loops walked every
//!   row of `[−k, k]²` and skipped those outside the grid uncounted: on a grid one cell thick the
//!   work grew as the square of the cells along it while the steps grew as their number, 9.7 s
//!   at 65,535 cells and never refused.)
//! - [`Proximus::hits`]: every cell of the segment's box and every face listed in it, counted as
//!   steps before any face is tried (a long diagonal ray reads most of the grid); past
//!   [`MOST_STEPS`] it is refused. Each face is then tried once. **Owed (rev-prox/1, finding 7;
//!   F3), not built:** a walk of the grid along the ray (cell to cell, as a 3D DDA does) in place
//!   of the box, so that a long ray reads the cells it crosses, linear in its length: on the full
//!   person's diagonal the box costs 210,352 steps where the ray crosses about 100 cells. Nothing
//!   calls `hits` on a hot path yet.
//! - [`Proximus::side`]: a nearest reading, then one solid angle (one `dmath::atan2_f64`) a face of
//!   the mesh, every face: at most [`MOST_TRIANGLES`] of them, the mesh's own ceiling, checked when
//!   the mesh was read.

use crate::dmath;
use crate::inversa;
use crate::math3::V3;

/// The most triangles a mesh may have ([`super::MAX_TRIANGLES`]).
pub const MOST_TRIANGLES: usize = super::MAX_TRIANGLES;

/// The largest coordinate, in metres, a corner, a query point or a ray's end may have (2²⁴): the
/// grid's indices and the bounds' terms are derived below it.
pub const MOST_COORDINATE: f64 = 16_777_216.0;

/// The most cells the grid may have; the cell is doubled until the grid fits.
pub const MOST_CELLS: usize = 1 << 22;

/// The most (face, cell) entries the grid may hold; the cell is doubled until the grid fits.
pub const MOST_ENTRIES: usize = 1 << 25;

/// The most steps one query may take (a step is a cell visited or a face entry looked at); past
/// it the query is refused ([`Refused::TooMuchWork`]). A nearest search's loops pass at most three
/// times a cell visited (`Grid::shell`), and the shell under way when the steps pass this is walked
/// to its end without reading a cell, so its whole work is at most `3 · (MOST_STEPS + MOST_CELLS)`
/// passes.
pub const MOST_STEPS: u64 = 1 << 24;

/// `κ₀`: the largest shape number at which a face's own region is tried (2²⁰, the engine's
/// choice; it keeps the face's term under `2⁻²⁸ |f|`).
pub const KAPPA_MOST: f64 = 1_048_576.0;

/// The winding number is judged only within this of an integer (the engine's choice).
pub const WINDING_MARGIN: f64 = 0.25;

/// 2^k, exactly (normal range).
fn two_to(k: i64) -> f64 {
    f64::from_bits(((k + 1023) as u64) << 52)
}

type D3 = [f64; 3];

fn d3(p: V3) -> D3 {
    p.map(f64::from)
}

fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: D3, t: f64) -> D3 {
    [a[0] * t, a[1] * t, a[2] * t]
}

fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `a ⊠ b`: the cross product of the absolute values with every `−` made `+`.
fn abs_cross(a: D3, b: D3) -> D3 {
    let (a, b) = (a.map(f64::abs), b.map(f64::abs));
    [a[1] * b[2] + a[2] * b[1], a[2] * b[0] + a[0] * b[2], a[0] * b[1] + a[1] * b[0]]
}

/// Rounded up: at least `x` and at least the true value `x` was computed for, within the 2.6u of
/// a computed length (and any single rounding).
fn up(x: f64) -> f64 {
    (x * (1.0 + two_to(-50))).next_up()
}

/// Rounded down, likewise.
fn down(x: f64) -> f64 {
    if x > 0.0 { (x * (1.0 - two_to(-50))).next_down() } else { (x * (1.0 + two_to(-50))).next_down() }
}

/// A length, computed and rounded up.
fn len_up(a: D3) -> f64 {
    up(dot(a, a).sqrt())
}

/// Why a mesh or a query was refused: each with the numbers that decided it.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// The index list's length is not a multiple of 3.
    NotTriangles { indices: usize },
    /// No triangles.
    NoTriangles,
    /// More triangles than [`MOST_TRIANGLES`].
    TooManyTriangles { triangles: usize, most: usize },
    /// A face names a corner past the positions.
    IndexOutOfRange { face: u32, index: u32, vertices: usize },
    /// A corner a face uses is not finite or lies past [`MOST_COORDINATE`].
    BadCorner { vertex: u32, coordinate: f32 },
    /// The grid could not be made to fit [`MOST_CELLS`] and [`MOST_ENTRIES`].
    GridTooLarge { cells: u64, entries: u64 },
    /// A query's point, direction or reach is not finite, is past [`MOST_COORDINATE`], or a ray's
    /// direction is zero: `what` names which.
    BadQuery { what: &'static str },
    /// The query took more than `most` steps.
    TooMuchWork { steps: u64, most: u64 },
}

impl Refused {
    /// A short machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Refused::NotTriangles { .. } => "not_triangles",
            Refused::NoTriangles => "no_triangles",
            Refused::TooManyTriangles { .. } => "too_many_triangles",
            Refused::IndexOutOfRange { .. } => "index_out_of_range",
            Refused::BadCorner { .. } => "bad_corner",
            Refused::GridTooLarge { .. } => "grid_too_large",
            Refused::BadQuery { .. } => "bad_query",
            Refused::TooMuchWork { .. } => "too_much_work",
        }
    }
}

/// Which of a face's seven regions holds the nearest point. Corners are numbered as the face
/// lists them; edge `k` runs from corner `k` to corner `(k + 1) % 3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Corner(u8),
    Edge(u8),
    Face,
}

/// What one face gives one query: `d̂_T`, the interval `[lo, hi]` that holds `dist(y, T)`, the
/// region and the nearest point computed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceRead {
    pub distance: f64,
    pub lo: f64,
    pub hi: f64,
    pub region: Region,
    /// The nearest point computed, less the query.
    pub offset: [f64; 3],
    /// Its barycentric coordinates, in the face's corner order.
    pub bary: [f64; 3],
    /// The face's shape number `κ` (infinite where no area is certified).
    pub kappa: f64,
}

/// The nearest point of the mesh to a query point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    /// The nearest face (ties to the lower index).
    pub face: u32,
    /// The region of that face the point is in.
    pub region: Region,
    /// `d̂`, metres.
    pub distance: f64,
    /// An interval that holds the true `dist(y, M)` (the faces read: their least `lo_T` and least
    /// `hi_T`).
    pub lo: f64,
    pub hi: f64,
    /// `η_M = max(hi − d̂, d̂ − lo)`, rounded up: for the point given, **without `ρ_A`**. NERVUS
    /// 8a's `η_M` includes `ρ_A(o)`, the rounding of a point computed as `A o` from a field-frame
    /// point; this field does not. A caller that computed the point (item 8a.2's `MeshAt`) adds
    /// its own `ρ_A(o)` to this value by name before using it as `η_M` (`dist(·, M)` is
    /// 1-Lipschitz, so that sum bounds the distance from the true `A o`). Used as it is, it is the
    /// `η_M` of the point given only.
    pub eta: f64,
    /// The nearest point computed (model frame).
    pub point: [f64; 3],
    /// Its barycentric coordinates on the face, in the face's corner order.
    pub bary: [f64; 3],
}

/// One edge's reading (Lemma E): `d̂_e`, `e_e`, the point less the query, and `t`.
fn edge(a: D3, b: D3, y: D3) -> (f64, f64, D3, f64) {
    let e = sub(b, a);
    let f = sub(y, a);
    let ee = dot(e, e);
    let t = if ee > 0.0 {
        let raw = dot(f, e) / ee;
        if raw > 0.0 {
            if raw < 1.0 { raw } else { 1.0 }
        } else {
            0.0
        }
    } else {
        0.0
    };
    let w = sub(f, scale(e, t));
    let d = dot(w, w).sqrt();
    // Lemma E's e_e, never below UNDERFLOW_FLOOR (the constant's documentation).
    let err = up(two_to(-48) * (len_up(f) + len_up(e))).max(UNDERFLOW_FLOOR);
    (d, err, scale(w, -1.0), t)
}

/// The least `e_e` (2⁻⁵⁰⁰ m): Lemma E counts relative roundings only, and below `2⁻¹⁰²²` a product
/// or a sum is rounded by up to `2⁻¹⁰⁷⁵` absolutely. With it, an edge whose `e·e` underflows has
/// `|e| < 2⁻⁵¹¹`, and any `t` in `[0, 1]` reads within `|e|`; otherwise `f·e` read within `2⁻¹⁰⁷³`
/// moves the reading by under `2⁻¹⁰⁷³ / |e| ≤ 2⁻⁵⁶²`; `w·w` read within `2⁻¹⁰⁷²` moves its root by under `2⁻⁵³⁶`. So
/// every reading is within `2⁻⁵¹⁰` of Lemma E's, under the floor (rev-prox/1, finding 5: a face of
/// one point and a query 1e-200 m from it read `d̂ = 0` in `[−1.5e-323, 1e-323]`).
///
/// **The certified path** (rev-prox/2, finding 1) takes the same floor on its spread. With `f32`
/// corners each component of `n` is an exact multiple of `2⁻²⁹⁸` (a difference of products of
/// differences of `f32` values), so `|n| ≥ 2⁻²⁹⁸` when the face has any area. `n·f`'s three
/// products, when subnormal, are each rounded by up to `2⁻¹⁰⁷⁵` absolutely (a sum of subnormals is
/// exact), so `n·f` is off by under `2⁻¹⁰⁷³` beyond Lemma F's relative count, and `d̂ = |n·f| / |n|`
/// by under `2⁻¹⁰⁷³ / 2⁻²⁹⁸ = 2⁻⁷⁷⁵`. A side test `s_i` misjudged by its own subnormal roundings
/// (under `2⁻¹⁰⁷³` in `e_i × g_i`, then in `n·(…)`) puts the foot outside its face by under
/// `2⁻¹⁰⁷³ / |e_i| + 2⁻¹⁰⁷³ / (|n| |e_i|) ≤ 2⁻⁹²⁴ + 2⁻⁷⁷⁵`, which is how far the plane's distance
/// can then be from the face's. Both are far under the floor (a face of 2⁻¹⁰ m and a query a few
/// `1e-308` m from its corner read intervals that missed the distance by about `2⁻¹⁰⁵⁵` m before:
/// `a_certified_reading_whose_products_underflow_is_still_held`).
///
/// The engine's own derivation (NERVUS 8a.1, Lemma E's floor). It moves no reading of a face whose
/// edges and query distances are above about `2⁻⁴⁵²` m.
const UNDERFLOW_FLOOR: f64 = f64::from_bits((1023 - 500) << 52);

/// One face's reading by its seven regions (the module's documentation).
pub fn read_face(v: [[f64; 3]; 3], y: [f64; 3]) -> FaceRead {
    let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
    let big_n = len_up(abs_cross(sub(v[1], v[0]), sub(v[2], v[0])));
    let len_n = dot(n, n).sqrt();
    // κ must be at least Ñ / |n| (n the exact normal), so its denominator is a lower bound of
    // |n| ≥ |n̂| − 8uÑ: |n̂| rounded down, 2⁻⁵⁰ Ñ (Ñ already rounded up) rounded up, the difference
    // rounded down. The text says only "rounded up" of κ; a κ too large is the safe side (the
    // face's term widens, and a face past κ₀ is read by its edges, which needs no κ).
    let below = down(down(len_n) - (two_to(-50) * big_n).next_up());
    let kappa = if below > 0.0 { up(big_n / below) } else { f64::INFINITY };
    let tried = kappa <= KAPPA_MOST;
    let mut s = [0.0; 3];
    let mut certified = [false; 3];
    if tried {
        for i in 0..3 {
            let (vi, vj) = (v[i], v[(i + 1) % 3]);
            let (ei, gi) = (sub(vj, vi), sub(y, vi));
            s[i] = dot(n, cross(ei, gi));
            let eps = up(two_to(-48) * big_n * len_up(abs_cross(ei, gi)));
            certified[i] = s[i] > eps;
        }
    }
    if tried && certified.iter().all(|&c| c) {
        let f = sub(y, v[0]);
        let nf = dot(n, f);
        let d = nf.abs() / len_n;
        // Never below UNDERFLOW_FLOOR: n·f's products may be subnormal (the constant's documentation).
        let spread = up(two_to(-48) * kappa * len_up(f)).max(UNDERFLOW_FLOOR);
        let total = s[0] + s[1] + s[2];
        // Corner i + 2 is opposite edge i: its weight is that edge's share of the area.
        let bary = [s[1] / total, s[2] / total, s[0] / total];
        return FaceRead {
            distance: d,
            lo: down(d - spread),
            hi: up(d + spread),
            region: Region::Face,
            offset: scale(n, -nf / (len_n * len_n)),
            bary,
            kappa,
        };
    }
    // The edges (the corners as their clamped ends).
    let mut best: Option<(f64, Region, D3, D3)> = None;
    let (mut hi, mut lo) = (f64::INFINITY, f64::INFINITY);
    let mut longest = 0.0f64;
    for k in 0..3 {
        let q = (k + 1) % 3;
        let (d, err, offset, t) = edge(v[k], v[q], y);
        hi = hi.min(up(d + err));
        lo = lo.min(down(d - err));
        longest = longest.max(dot(sub(v[q], v[k]), sub(v[q], v[k])));
        let (region, bary) = if t <= 0.0 {
            (Region::Corner(k as u8), unit(k))
        } else if t >= 1.0 {
            (Region::Corner(q as u8), unit(q))
        } else {
            let mut b = [0.0; 3];
            b[k] = 1.0 - t;
            b[q] = t;
            (Region::Edge(k as u8), b)
        };
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, region, offset, bary));
        }
    }
    // Lemma B's b_T. r̄ must be at least the inradius |n| / P ≤ |n| / (2ℓ), so its numerator is an
    // upper bound of |n| ≤ |n̂| + 8uÑ (|n̂| rounded up) and its ℓ̂ a lower bound of the longest
    // edge (rounded down, as the text says), the quotient rounded up: a b_T too large only lowers
    // lo_T, the safe side.
    let l_hat = down(longest.sqrt());
    let r_bar = if l_hat > 0.0 { up((up(len_n) + up(two_to(-50) * big_n)) / (2.0 * l_hat)) } else { 0.0 };
    let mut b_t = r_bar;
    if tried {
        for i in 0..3 {
            if !certified[i] {
                b_t = b_t.min(up(two_to(-46) * kappa * len_up(sub(y, v[i]))));
            }
        }
    }
    lo = down(lo - b_t);
    let (distance, region, offset, bary) = best.expect("three edges");
    FaceRead { distance, lo, hi, region, offset, bary, kappa }
}

fn unit(k: usize) -> D3 {
    let mut b = [0.0; 3];
    b[k] = 1.0;
    b
}

/// Whether every face at least `lower` (a proved lower bound of its distance, rounded down) from
/// the query certainly reads farther than `best` (part 1 (c)'s stop, which counts the rounding).
fn beyond(lower: f64, best: f64, longest: f64) -> bool {
    down(down(lower * (1.0 - two_to(-27))) - up(two_to(-27) * longest)) > best
}

/// A lower bound of the distance from `y` to the box `[lo, hi]` (0 inside), rounded down, and the
/// gaps per axis.
fn box_gap(y: D3, lo: D3, hi: D3) -> (f64, D3) {
    let mut g = [0.0; 3];
    for i in 0..3 {
        g[i] = if y[i] < lo[i] {
            down(lo[i] - y[i])
        } else if y[i] > hi[i] {
            down(y[i] - hi[i])
        } else {
            0.0
        };
    }
    (down(dot(g, g).sqrt()), g)
}

/// A ray in Woop, Benthin and Wald's sheared frame.
struct RayFrame {
    org: D3,
    k: [usize; 3],
    sx: f64,
    sy: f64,
    sz: f64,
}

impl RayFrame {
    fn new(org: D3, dir: D3) -> RayFrame {
        let mut kz = 0;
        for i in 1..3 {
            if dir[i].abs() > dir[kz].abs() {
                kz = i;
            }
        }
        let mut kx = (kz + 1) % 3;
        let mut ky = (kx + 1) % 3;
        if dir[kz] < 0.0 {
            std::mem::swap(&mut kx, &mut ky);
        }
        RayFrame { org, k: [kx, ky, kz], sx: dir[kx] / dir[kz], sy: dir[ky] / dir[kz], sz: 1.0 / dir[kz] }
    }

    /// A corner in the sheared plane, with its height along the ray.
    fn at(&self, c: D3) -> (f64, f64, f64) {
        let a = sub(c, self.org);
        let [kx, ky, kz] = self.k;
        (a[kx] - self.sx * a[kz], a[ky] - self.sy * a[kz], self.sz * a[kz])
    }
}

/// An edge function exactly 0 counts only for a top-left edge `p → q` of a face whose edge
/// functions have the sign `s`: the face's inside is to the right of its edges where `s > 0`, so
/// the edge's direction with the inside on its left is `−s (q − p)`, and it is top-left when that
/// direction points up, or exactly left (the point taken as moved by `(−1, −ε)`).
fn top_left(p: (f64, f64), q: (f64, f64), s: f64) -> bool {
    let (dx, dy) = if s > 0.0 { (p.0 - q.0, p.1 - q.1) } else { (q.0 - p.0, q.1 - p.1) };
    dy > 0.0 || (dy == 0.0 && dx < 0.0)
}

/// One hit of a ray on a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub face: u32,
    /// The ray's parameter at the hit, as computed (its rounding is not bounded: owed to item
    /// 8a.2's text); the point is `origin + t · dir`.
    pub t: f64,
    /// Barycentric coordinates of the hit, in the face's corner order.
    pub bary: [f64; 3],
    /// The ray crosses the face from its front (the side its corners go round counter-clockwise)
    /// to its back: on an outward-wound closed mesh, it enters.
    pub entering: bool,
}

/// What a ray met along `[0, t_max]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hits {
    /// Faces hit (each face once; a shared edge or corner counted once by the top-left rule).
    pub count: usize,
    /// The nearest hit (least `t`, ties to the lower face).
    pub first: Option<Hit>,
    /// The steps the reading took (the cells of the segment's box and the face entries listed in
    /// them): at most [`MOST_STEPS`], past which it is refused.
    pub steps: u64,
}

fn hit_face(f: &RayFrame, corners: [D3; 3], t_max: f64) -> Option<(f64, D3, bool)> {
    let [a, b, c] = corners.map(|x| f.at(x));
    // Edge functions: `u` for b → c (a's weight), `v` for c → a, `w` for a → b; each is
    // `q.x p.y − q.y p.x` for its edge p → q, so a shared edge gives its two faces opposite values.
    let u = c.0 * b.1 - c.1 * b.0;
    let v = a.0 * c.1 - a.1 * c.0;
    let w = b.0 * a.1 - b.1 * a.0;
    if (u < 0.0 || v < 0.0 || w < 0.0) && (u > 0.0 || v > 0.0 || w > 0.0) {
        return None;
    }
    let det = u + v + w;
    if det == 0.0 {
        return None;
    }
    let s = det.signum();
    let (pa, pb, pc) = ((a.0, a.1), (b.0, b.1), (c.0, c.1));
    if (u == 0.0 && !top_left(pb, pc, s)) || (v == 0.0 && !top_left(pc, pa, s)) || (w == 0.0 && !top_left(pa, pb, s)) {
        return None;
    }
    let tt = u * a.2 + v * b.2 + w * c.2;
    if s > 0.0 {
        if tt < 0.0 || tt > t_max * det {
            return None;
        }
    } else if tt > 0.0 || tt < t_max * det {
        return None;
    }
    Some((tt / det, [u / det, v / det, w / det], det > 0.0))
}

/// Why a winding number was not judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unjudged {
    /// The point is not proved farther than `η_M` from every face (the interval's low end is at
    /// most `η_M`).
    NearFace,
    /// The number lies more than [`WINDING_MARGIN`] from every integer (an open mesh, or rounding).
    OffInteger,
}

/// How a point stands to a closed mesh, by its winding number ([`Proximus::side`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judged {
    /// The nearest integer is 1.
    Inside,
    /// It is 0.
    Outside,
    /// Any other integer `k` (2 or more: a fold or two sheets; −1: inside a piece wound inside
    /// out): a finding, never inside or outside.
    Wrapped { times: i64 },
    NotJudged(Unjudged),
}

/// The winding number about a point and its judgement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub winding: f64,
    pub nearest: Nearest,
    pub judged: Judged,
}

/// A mesh read for nearest points, rays and windings: its positions and indices (borrowed) and a
/// bucket grid of its faces.
pub struct Proximus<'m> {
    positions: &'m [V3],
    tris: &'m [[u32; 3]],
    /// The faces' box.
    lo: D3,
    hi: D3,
    /// The grid's cell and counts, and per cell its faces (`start` into `items`); its corner is `lo`.
    cell: f64,
    n: [usize; 3],
    start: Vec<u32>,
    items: Vec<u32>,
    /// The longest edge of any face, rounded up.
    longest: f64,
    thin: usize,
}

impl<'m> Proximus<'m> {
    /// Reads `indices` (three a face) over `positions` and lists the faces in a grid. Refused by
    /// name: a length not a multiple of 3, no faces, more than [`MOST_TRIANGLES`], a corner out of
    /// range, a corner not finite or past [`MOST_COORDINATE`], a grid past its ceilings.
    pub fn new(positions: &'m [V3], indices: &'m [u32]) -> Result<Proximus<'m>, Refused> {
        Self::with_cell(positions, indices, None)
    }

    /// As [`Proximus::new`], with the grid's cell asked for (a test's; it is still doubled until
    /// the grid fits).
    pub(crate) fn with_cell(positions: &'m [V3], indices: &'m [u32], asked: Option<f64>) -> Result<Proximus<'m>, Refused> {
        if !indices.len().is_multiple_of(3) {
            return Err(Refused::NotTriangles { indices: indices.len() });
        }
        let tris = indices.as_chunks::<3>().0;
        if tris.is_empty() {
            return Err(Refused::NoTriangles);
        }
        if tris.len() > MOST_TRIANGLES {
            return Err(Refused::TooManyTriangles { triangles: tris.len(), most: MOST_TRIANGLES });
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let (mut longest, mut sum_long, mut thin) = (0.0f64, 0.0f64, 0usize);
        for (f, t) in tris.iter().enumerate() {
            for &v in t {
                let Some(p) = positions.get(v as usize) else {
                    return Err(Refused::IndexOutOfRange { face: f as u32, index: v, vertices: positions.len() });
                };
                for &x in p {
                    if !x.is_finite() || f64::from(x).abs() > MOST_COORDINATE {
                        return Err(Refused::BadCorner { vertex: v, coordinate: x });
                    }
                }
                for i in 0..3 {
                    lo[i] = lo[i].min(f64::from(p[i]));
                    hi[i] = hi[i].max(f64::from(p[i]));
                }
            }
            let c = t.map(|v| d3(positions[v as usize]));
            let long = (0..3).map(|k| len_up(sub(c[(k + 1) % 3], c[k]))).fold(0.0f64, f64::max);
            longest = longest.max(long);
            sum_long += long;
            if read_face(c, c[0]).kappa > KAPPA_MOST {
                thin += 1;
            }
        }
        let extent = (0..3).map(|i| hi[i] - lo[i]).fold(0.0f64, f64::max);
        // The cell: the faces' mean longest edge (or as asked), at least 2⁻²⁰ of the extent and
        // never 0, doubled until the grid fits.
        let mut cell = asked.unwrap_or(sum_long / tris.len() as f64).max(extent * two_to(-20)).max(two_to(-40));
        loop {
            let n = [0, 1, 2].map(|i| ((hi[i] - lo[i]) / cell) as u64 + 1);
            let cells = n[0].saturating_mul(n[1]).saturating_mul(n[2]);
            let mut entries = 0u64;
            let g = Grid { origin: lo, cell, n: n.map(|x| x as usize) };
            if cells <= MOST_CELLS as u64 {
                for t in tris {
                    let (a, b) = g.span(t.map(|v| d3(positions[v as usize])));
                    entries = entries.saturating_add((0..3).map(|i| (b[i] - a[i] + 1) as u64).product());
                }
                if entries <= MOST_ENTRIES as u64 {
                    let (start, items) = g.fill(positions, tris, entries as usize);
                    return Ok(Proximus { positions, tris, lo, hi, cell, n: g.n, start, items, longest, thin });
                }
            }
            if cell > extent * 4.0 {
                return Err(Refused::GridTooLarge { cells, entries });
            }
            cell *= 2.0;
        }
    }

    /// The faces.
    pub fn triangles(&self) -> usize {
        self.tris.len()
    }

    /// The grid's cell, metres.
    pub fn cell(&self) -> f64 {
        self.cell
    }

    /// The mesh's longest edge, rounded up (`ℓ_max`).
    pub fn longest_edge(&self) -> f64 {
        self.longest
    }

    /// Faces whose own region is never tried at their own coordinates (`κ > κ₀`, faces of no area
    /// among them): read by their edges.
    pub fn thin_faces(&self) -> usize {
        self.thin
    }

    fn corners(&self, f: usize) -> [D3; 3] {
        self.tris[f].map(|v| d3(self.positions[v as usize]))
    }

    fn grid(&self) -> Grid {
        Grid { origin: self.lo, cell: self.cell, n: self.n }
    }

    /// The nearest point of the mesh to `y`, by the grid: the same face and `d̂`, to the bit, as
    /// [`Proximus::nearest_by_every_face`], with the interval of the faces it read.
    pub fn nearest(&self, y: [f64; 3]) -> Result<Nearest, Refused> {
        self.nearest_within(y, MOST_STEPS)
    }

    pub(crate) fn nearest_within(&self, y: [f64; 3], most: u64) -> Result<Nearest, Refused> {
        self.nearest_counted(y, most).map(|(n, _)| n)
    }

    /// As [`Proximus::nearest_within`], with the search's own count of what it walked: its steps
    /// and the passes of the shells' loops (`Grid::shell`: at most three times the cells walked, which after a refusal include the rest of
    /// the shell under way, walked and not read).
    pub(crate) fn nearest_counted(&self, y: [f64; 3], most: u64) -> Result<(Nearest, Walk), Refused> {
        check_point(y, "point")?;
        let g = self.grid();
        let c = g.index(y);
        let (_, o) = box_gap(y, g.origin, g.end());
        let o2 = dot(o, o);
        let reach = (0..3).map(|i| c[i].max(g.n[i] - 1 - c[i])).max().unwrap_or(0);
        let mut acc = Acc::default();
        let mut steps = 0u64;
        let mut walk = Walk::default();
        for k in 0..=reach {
            let mut work = Ok(());
            walk.shells += 1;
            walk.passes += g.shell(c, k, |cell| {
                if work.is_err() {
                    return;
                }
                let list = &self.items[self.start[cell] as usize..self.start[cell + 1] as usize];
                steps += 1 + list.len() as u64;
                if steps > most {
                    work = Err(Refused::TooMuchWork { steps, most });
                    return;
                }
                for &f in list {
                    self.consider(y, f, &mut acc);
                }
            });
            work?;
            if let Some((b, _)) = acc.best {
                // Every face past shell k is at least s_k away.
                let side = down(down(k as f64 * self.cell) - up(two_to(-28) * self.cell)).max(0.0);
                let s_k = down((o2 + side * side).sqrt());
                if beyond(s_k, b.distance, self.longest) {
                    break;
                }
            }
        }
        walk.steps = steps;
        Ok((acc.finish(y), walk))
    }

    /// Reads face `f` unless its box is certainly beyond the best found.
    fn consider(&self, y: D3, f: u32, acc: &mut Acc) {
        let corners = self.corners(f as usize);
        if let Some((b, _)) = acc.best {
            let lo = [0, 1, 2].map(|i| corners[0][i].min(corners[1][i]).min(corners[2][i]));
            let hi = [0, 1, 2].map(|i| corners[0][i].max(corners[1][i]).max(corners[2][i]));
            if beyond(box_gap(y, lo, hi).0, b.distance, self.longest) {
                return;
            }
        }
        acc.add(read_face(corners, y), f);
    }

    /// The nearest point by reading every face, in order (the reference the grid is held to;
    /// costs one reading a face).
    pub fn nearest_by_every_face(&self, y: [f64; 3]) -> Result<Nearest, Refused> {
        check_point(y, "point")?;
        let mut acc = Acc::default();
        for f in 0..self.tris.len() {
            acc.add(read_face(self.corners(f), y), f as u32);
        }
        Ok(acc.finish(y))
    }

    /// The faces a ray meets along `origin + t · dir`, `t` in `[0, t_max]`, watertight (the module's
    /// documentation). `dir` need not be a unit vector; `t` is in its units. The faces read are
    /// those listed in the cells of the segment's box: a long diagonal ray reads most of the grid,
    /// and a reading past [`MOST_STEPS`] is refused before any face is tried.
    pub fn hits(&self, origin: [f64; 3], dir: [f64; 3], t_max: f64) -> Result<Hits, Refused> {
        self.hits_within(origin, dir, t_max, MOST_STEPS)
    }

    pub(crate) fn hits_within(&self, origin: [f64; 3], dir: [f64; 3], t_max: f64, most: u64) -> Result<Hits, Refused> {
        check_point(origin, "origin")?;
        if !dir.iter().all(|x| x.is_finite()) || dir == [0.0; 3] {
            return Err(Refused::BadQuery { what: "direction" });
        }
        if !t_max.is_finite() || t_max < 0.0 {
            return Err(Refused::BadQuery { what: "t_max" });
        }
        let end = add(origin, scale(dir, t_max));
        check_point(end, "end")?;
        let pad = two_to(-40) * (1.0 + origin.iter().chain(end.iter()).fold(0.0f64, |m, x| m.max(x.abs())));
        let lo = [0, 1, 2].map(|i| origin[i].min(end[i]) - pad);
        let hi = [0, 1, 2].map(|i| origin[i].max(end[i]) + pad);
        let mut out = Hits { count: 0, first: None, steps: 0 };
        if (0..3).any(|i| hi[i] < self.lo[i] || lo[i] > self.hi[i]) {
            return Ok(out);
        }
        let g = self.grid();
        let (a, b) = (g.index(lo), g.index(hi));
        let mut steps = 0u64;
        let mut faces: Vec<u32> = Vec::new();
        for z in a[2]..=b[2] {
            for yy in a[1]..=b[1] {
                for x in a[0]..=b[0] {
                    let cell = g.flat([x, yy, z]);
                    let list = &self.items[self.start[cell] as usize..self.start[cell + 1] as usize];
                    steps += 1 + list.len() as u64;
                    if steps > most {
                        return Err(Refused::TooMuchWork { steps, most });
                    }
                    faces.extend_from_slice(list);
                }
            }
        }
        out.steps = steps;
        faces.sort_unstable();
        faces.dedup();
        let frame = RayFrame::new(origin, dir);
        for f in faces {
            if let Some((t, bary, entering)) = hit_face(&frame, self.corners(f as usize), t_max) {
                out.count += 1;
                if out.first.is_none_or(|h| t < h.t) {
                    out.first = Some(Hit { face: f, t, bary, entering });
                }
            }
        }
        Ok(out)
    }

    /// The winding number of the mesh about `y` (every face as wound, in order;
    /// [`inversa::winding_number`]) and its judgement (the module's documentation). Costs one solid
    /// angle a face.
    pub fn side(&self, y: [f64; 3]) -> Result<Side, Refused> {
        let nearest = self.nearest(y)?;
        let winding = self.winding(y);
        let judged = judge(winding, nearest.lo, nearest.eta);
        Ok(Side { winding, nearest, judged })
    }

    /// The winding number of the mesh about `y`: every face as wound, in order
    /// ([`inversa::winding_number`]). Costs one solid angle a face.
    pub(crate) fn winding(&self, y: [f64; 3]) -> f64 {
        inversa::winding_number(y, (0..self.tris.len()).map(|f| self.corners(f)))
    }
}

/// The judgement of a winding number `winding` about a point whose distance from the mesh is
/// proved at least `lo`, with `eta` the `η_M` it is judged against (the module's documentation):
/// judged only where `lo > eta` and the number lies within [`WINDING_MARGIN`] of an integer.
/// [`Proximus::side`] gives its nearest reading's own `lo` and `eta`; a caller whose point was
/// computed (NERVUS 8a.2: `A o`) gives `lo` less its `ρ_A` and `eta` plus it.
pub(crate) fn judge(winding: f64, lo: f64, eta: f64) -> Judged {
    let k = dmath::round_f64(winding);
    if lo <= eta {
        Judged::NotJudged(Unjudged::NearFace)
    } else if (winding - k).abs() > WINDING_MARGIN {
        Judged::NotJudged(Unjudged::OffInteger)
    } else if k == 1.0 {
        Judged::Inside
    } else if k == 0.0 {
        Judged::Outside
    } else {
        Judged::Wrapped { times: k as i64 }
    }
}

/// What a nearest search walked: the shells, the passes of their loops, and the steps counted
/// against [`MOST_STEPS`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Walk {
    pub(crate) shells: u64,
    pub(crate) passes: u64,
    pub(crate) steps: u64,
}

/// The faces read so far: the best (least `d̂`, ties to the lower face) and the least `lo` and `hi`.
#[derive(Default)]
struct Acc {
    best: Option<(FaceRead, u32)>,
    lo: f64,
    hi: f64,
}

impl Acc {
    fn add(&mut self, r: FaceRead, f: u32) {
        match self.best {
            None => {
                self.lo = r.lo;
                self.hi = r.hi;
                self.best = Some((r, f));
            }
            Some((b, bf)) => {
                self.lo = self.lo.min(r.lo);
                self.hi = self.hi.min(r.hi);
                if r.distance < b.distance || (r.distance == b.distance && f < bf) {
                    self.best = Some((r, f));
                }
            }
        }
    }

    fn finish(self, y: D3) -> Nearest {
        let (r, face) = self.best.expect("a mesh has a face");
        let eta = up((self.hi - r.distance).max(r.distance - self.lo));
        Nearest { face, region: r.region, distance: r.distance, lo: self.lo, hi: self.hi, eta, point: add(y, r.offset), bary: r.bary }
    }
}

fn check_point(y: D3, what: &'static str) -> Result<(), Refused> {
    if y.iter().all(|x| x.is_finite() && x.abs() <= MOST_COORDINATE) {
        Ok(())
    } else {
        Err(Refused::BadQuery { what })
    }
}

/// The grid's arithmetic: a cell index is `⌊(x − origin)/cell⌋` computed, clamped into the grid
/// (monotone in `x`, which is all the search's bound uses).
struct Grid {
    origin: D3,
    cell: f64,
    n: [usize; 3],
}

impl Grid {
    fn axis(&self, i: usize, x: f64) -> usize {
        let q = (x - self.origin[i]) / self.cell;
        let top = (self.n[i] - 1) as f64;
        if q <= 0.0 {
            0
        } else if q >= top {
            self.n[i] - 1
        } else {
            q as usize
        }
    }

    fn index(&self, y: D3) -> [usize; 3] {
        [0, 1, 2].map(|i| self.axis(i, y[i]))
    }

    fn end(&self) -> D3 {
        [0, 1, 2].map(|i| self.origin[i] + self.n[i] as f64 * self.cell)
    }

    fn flat(&self, c: [usize; 3]) -> usize {
        (c[2] * self.n[1] + c[1]) * self.n[0] + c[0]
    }

    /// The cells a face's box meets: its least and greatest index per axis.
    fn span(&self, c: [D3; 3]) -> ([usize; 3], [usize; 3]) {
        let lo = [0, 1, 2].map(|i| c[0][i].min(c[1][i]).min(c[2][i]));
        let hi = [0, 1, 2].map(|i| c[0][i].max(c[1][i]).max(c[2][i]));
        (self.index(lo), self.index(hi))
    }

    /// Each cell's faces, in face order.
    fn fill(&self, positions: &[V3], tris: &[[u32; 3]], entries: usize) -> (Vec<u32>, Vec<u32>) {
        let cells = self.n[0] * self.n[1] * self.n[2];
        let mut count = vec![0u32; cells + 1];
        let spans: Vec<([usize; 3], [usize; 3])> = tris.iter().map(|t| self.span(t.map(|v| d3(positions[v as usize])))).collect();
        for (a, b) in &spans {
            for z in a[2]..=b[2] {
                for y in a[1]..=b[1] {
                    for x in a[0]..=b[0] {
                        count[self.flat([x, y, z]) + 1] += 1;
                    }
                }
            }
        }
        for i in 0..cells {
            count[i + 1] += count[i];
        }
        let start = count.clone();
        let mut at = count;
        let mut items = vec![0u32; entries];
        for (f, (a, b)) in spans.iter().enumerate() {
            for z in a[2]..=b[2] {
                for y in a[1]..=b[1] {
                    for x in a[0]..=b[0] {
                        let c = self.flat([x, y, z]);
                        items[at[c] as usize] = f as u32;
                        at[c] += 1;
                    }
                }
            }
        }
        (start, items)
    }

    /// Visits, in a fixed order (`z`, then `y`, then `x`, each ascending), the cells at Chebyshev
    /// distance exactly `k` from `c` inside the grid, and returns how many times its loops ran (each
    /// plane, row and cell walked). Every offset is clamped to the grid, and a plane or a row that
    /// holds no cell at distance `k` inside the grid is never walked: every plane walked holds a
    /// row walked and every row walked a cell visited, so the count is at most three times the
    /// cells visited, and a shell `k` up to the search's reach visits at least one cell.
    fn shell(&self, c: [usize; 3], k: usize, mut visit: impl FnMut(usize)) -> u64 {
        let k = k as i64;
        let c = c.map(|x| x as i64);
        let n = self.n.map(|x| x as i64);
        // The offsets that stay in the grid, per axis, and whether the ends at −k and +k do.
        let r = [0, 1, 2].map(|i| ((-k).max(-c[i]), k.min(n[i] - 1 - c[i])));
        let (low, high) = ([0, 1, 2].map(|i| r[i].0 == -k), [0, 1, 2].map(|i| r[i].1 == k));
        let mut walked = 0u64;
        // A row at (dy, dz): every cell in it where it is on the shell's rim, else its two ends.
        let mut row = |dy: i64, dz: i64, rim: bool| {
            walked += 1;
            let (y, z) = ((c[1] + dy) as usize, (c[2] + dz) as usize);
            let mut cell = |dx: i64| {
                walked += 1;
                visit(self.flat([(c[0] + dx) as usize, y, z]));
            };
            if rim || k == 0 {
                for dx in r[0].0..=r[0].1 {
                    cell(dx);
                }
            } else {
                if low[0] {
                    cell(-k);
                }
                if high[0] {
                    cell(k);
                }
            }
        };
        let x_ends = low[0] || high[0];
        let mut plane = |dz: i64, walked_planes: &mut u64| {
            *walked_planes += 1;
            if k == 0 || dz.abs() == k {
                for dy in r[1].0..=r[1].1 {
                    row(dy, dz, true);
                }
            } else if x_ends {
                for dy in r[1].0..=r[1].1 {
                    row(dy, dz, dy.abs() == k);
                }
            } else {
                // Off the rim in z with neither end in x inside the grid: only the rim rows in y.
                if low[1] {
                    row(-k, dz, true);
                }
                if high[1] {
                    row(k, dz, true);
                }
            }
        };
        let mut planes = 0u64;
        if k == 0 || x_ends || low[1] || high[1] {
            for dz in r[2].0..=r[2].1 {
                plane(dz, &mut planes);
            }
        } else {
            // Neither end in x nor in y inside the grid: only the planes at dz = ±k hold cells.
            if low[2] {
                plane(-k, &mut planes);
            }
            if high[2] {
                plane(k, &mut planes);
            }
        }
        walked + planes
    }
}

#[cfg(test)]
mod tests;
