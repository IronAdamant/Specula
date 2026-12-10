//! **Turned faces**: every triangle of a mesh that faces the wrong way, with its place and size
//! (NERVUS.md, N3). Pure and deterministic (only `+ − × ÷`, `sqrt` and `dmath`), and bounded in
//! its answer: at most [`LISTED_MOST`] faces are listed, the true count beside them.
//!
//! **What "turned" means** depends on what the mesh is the surface of, and is said exactly:
//!
//! - **Against a field** ([`against_field`]: a mesh made from a distance field, negative inside,
//!   which is the surface's truth). A triangle's front is the side its corners go round
//!   counter-clockwise (the right-hand rule, as the renderer and [`crate::mesh::MeshData`] read
//!   it). The triangle is **turned** when its front's normal `n` and the field's gradient `g` at
//!   its centroid point into opposite half-spaces: `n · g < 0`, the angle between them over 90
//!   degrees. The gradient is the field's central differences a step `h` either side of the
//!   centroid along each axis, `h` a ten-thousandth of the diagonal of the mesh's box (so a
//!   body 1.8 m tall is asked 0.18 mm either side), and never less than [`STEP_ULPS`] spacings
//!   of an `f32` at the mesh's largest coordinate (the field is asked at `f32` places, and a
//!   step under one spacing moves no coordinate: a 2 cm piece 1 km from the origin). By how
//!   much it is turned is that angle (90 to 180 degrees).
//!
//!   **At a crease the centroid's slope may be another surface's.** Where two surfaces meet at
//!   a sharp edge (a box less a ball, where the ball's cut meets the box's face), a face of one
//!   of them can have its centroid where the field is nearer the other and takes that one's
//!   slope: a face of the cut a few millimetres inside the box's face is "turned" against the
//!   box's slope while it faces as the cut does. So the field is also asked a quarter of the
//!   face's longest edge in front of and behind its centroid along its normal, and where it is
//!   not there what the centroid's slope says (off by more than [`CREASE_BEND`] of the change
//!   that slope makes over that distance: the slope changes direction across the face), the
//!   face is judged instead against **the slope where the surface it lies against crosses its
//!   normal**: the nearest place along the line through its centroid, in front or behind
//!   within its longest edge, where the field changes sign. Off a crease that place has the
//!   centroid's slope, and the verdict is the same either way. A face at a crease with no
//!   crossing within reach, or two equally near, is not judged.
//!
//!   A triangle with no area (its normal undefined), whose gradient is zero or not finite
//!   where it is judged, or where the field is not finite at its centroid or a quarter of its
//!   longest edge in front or behind (the crease check not read), is **not judged**: counted and the first named, never passed in
//!   silence.
//! - **By its winding** ([`by_winding`]: a mesh with no field). The mesh's corners are first
//!   joined where their positions are the same (as every reader of a mesh joins them). Two
//!   triangles that share an edge agree when they go along it opposite ways. Across every edge
//!   shared by exactly two triangles, agreement splits each connected piece into the faces that
//!   go one way and the faces that go the other. A **closed** piece (every edge shared by two)
//!   bounds a solid when no other closed piece holds it, and a hollow inside one (a cavity,
//!   whose faces face into the hollow: the inner sheet of a shell) when one does; in general
//!   its **depth** is how many other closed pieces hold it, told by the winding number of each
//!   about a point of the piece (more than 3/4 round: held; under 1/4: not). At an even depth
//!   the faces whose way makes the piece's signed volume negative are turned, at an odd depth
//!   those that make it positive (the volume with every face as the piece's first face goes,
//!   and its sign, decide which). A piece whose depth cannot be told (a winding number between
//!   1/4 and 3/4: its point on or beside another piece) is not judged. **That a held piece is
//!   a hollow is an assumption the caller states** ([`Nested`]): it is true of a mesh from one
//!   distance field (every sheet a crossing of one field: [`Nested::Hollow`], what the
//!   sculpt's callers pass), and false of a mesh of separate parts, one inside another, each
//!   wound outward (an eye in a head), whose inner part would be called turned in every face.
//!   Where it is not known ([`Nested::Unknown`]) a closed piece held by another is not judged.
//!   In an open
//!   piece the way with less area is turned, and an equal split is not judged. A piece that
//!   cannot be split so (a face that must go both ways: a Möbius band) is not judged. Each turned
//!   face is turned by 180 degrees. **This finds faces wound against their neighbours or a whole
//!   piece wound inside out; it does not find a fold** (a face wound like its neighbours whose
//!   place has carried it over to face inward): that is told only against the field, or by a
//!   winding number (the shape library's `face_turned_in`, rule 4, on its own branch).
//!
//! Why these and not the two fold checks written before (both in `specula-formae`, on unmerged
//! branches): both stop at the first face they find, so neither can list or count, and both
//! judge a face by the winding number at a point just in front of it, which on a mesh from a
//! field asks every triangle about every other (about `faces × triangles` steps) to learn what
//! the field says with six samples. Against the field the definition is the surface's own and
//! costs nine evaluations a triangle (and a walk along its normal at a crease). With no field,
//! the edge rule here is `face_turned_in`'s rule 1 (an edge gone along the same way twice),
//! made to say which faces are the turned ones rather than that one is.

use crate::dmath;
use crate::math3::V3;

/// The most turned faces an answer lists (the worst first); [`Turned::count`] has them all.
pub const LISTED_MOST: usize = 64;

/// The step of the field's central differences, as a share of the diagonal of the mesh's box.
pub const STEP_SHARE: f64 = 1e-4;

/// The least step, in spacings of an `f32` at the mesh's largest coordinate (taken as that
/// coordinate times `f32::EPSILON`, which is at least one spacing there).
pub const STEP_ULPS: f64 = 8.0;

/// How far in front of and behind a face its field is asked whether the centroid's slope holds
/// across it, as a share of its longest edge.
pub const CREASE_SHARE: f64 = 0.25;

/// The share of the change the centroid's slope makes over [`CREASE_SHARE`] past which the
/// field there is off that slope (summed over both sides): the slope changes direction across
/// the face, and it is judged at the surface it lies against instead.
pub const CREASE_BEND: f64 = 0.25;

/// Steps of the walk, each way along a face's normal, to the nearest crossing of the surface.
const WALK_STEPS: usize = 32;

/// Halvings of the step in which the crossing was found.
const HALVINGS: usize = 24;

/// How a face was judged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Truth {
    /// Against a field's gradient at each face's centroid, taken `step` metres either side.
    Field { step: f64 },
    /// By the agreement of the faces' windings across their shared edges.
    Winding,
}

/// What a closed piece held inside another closed piece is, for [`by_winding`]: the caller
/// says, since a mesh with no field cannot tell a cavity from a separate part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nested {
    /// A cavity of the same solid (the inner sheet of a shell), whose faces face into the
    /// hollow: what a sculpt's field makes, where every sheet is a crossing of one field. A
    /// separate part wound outward inside another (an eye in a head) is then read as a cavity
    /// wound the wrong way, and every face of it is called turned.
    Hollow,
    /// Not known (an imported mesh, an asset with inner parts): a closed piece held by another
    /// is not judged, its faces counted as such; only pieces nothing holds, and open pieces,
    /// are judged.
    Unknown,
}

/// One turned face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnedFace {
    /// The triangle's index (its corners are `indices[3 t ..][..3]`).
    pub triangle: u32,
    /// Its centroid.
    pub centroid: [f64; 3],
    /// Its area (square metres).
    pub area: f64,
    /// The angle between its front's normal and the outward direction (degrees, over 90).
    pub degrees: f64,
}

/// What [`against_field`] or [`by_winding`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Turned {
    pub truth: Truth,
    /// Every turned face (the true count).
    pub count: usize,
    /// Their area together (square metres).
    pub area: f64,
    /// At most [`LISTED_MOST`] of them, the most turned first (ties: the lower index).
    pub faces: Vec<TurnedFace>,
    /// Triangles judged.
    pub judged: usize,
    /// Triangles not judged (see the module's documentation for why one is not).
    pub unjudged: usize,
    /// The first triangle not judged.
    pub first_unjudged: Option<u32>,
}

impl Turned {
    /// Something was judged, nothing is turned, and nothing went unjudged.
    pub fn holds(&self) -> bool {
        self.judged > 0 && self.count == 0 && self.unjudged == 0
    }

    /// The indices of every listed face, in triangle order.
    pub fn listed(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.faces.iter().map(|f| f.triangle).collect();
        v.sort_unstable();
        v
    }

    fn new(truth: Truth) -> Self {
        Turned { truth, count: 0, area: 0.0, faces: Vec::new(), judged: 0, unjudged: 0, first_unjudged: None }
    }

    fn not_judged(&mut self, t: u32) {
        self.unjudged += 1;
        self.first_unjudged = Some(self.first_unjudged.map_or(t, |f| f.min(t)));
    }

    fn finish(mut self, mut all: Vec<TurnedFace>) -> Self {
        self.count = all.len();
        self.area = all.iter().map(|f| f.area).sum();
        all.sort_by(|a, b| b.degrees.total_cmp(&a.degrees).then(a.triangle.cmp(&b.triangle)));
        all.truncate(LISTED_MOST);
        self.faces = all;
        self
    }
}

type D3 = [f64; 3];

fn d3(p: V3) -> D3 {
    p.map(f64::from)
}

fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: D3) -> f64 {
    dot(a, a).sqrt()
}

/// A triangle's corners, its normal (twice its area along its unit normal, taken across its
/// widest corner, whose two edges are the least parallel: a sliver's cross product at another
/// corner is mostly rounding) and its centroid.
fn face(positions: &[V3], t: [u32; 3]) -> Option<([D3; 3], D3, D3)> {
    let p = t.map(|v| positions.get(v as usize).copied().map(d3));
    let [Some(a), Some(b), Some(c)] = p else { return None };
    let p = [a, b, c];
    let i = (0..3).max_by(|&x, &y| len(sub(p[(x + 1) % 3], p[x])).total_cmp(&len(sub(p[(y + 1) % 3], p[y])))).unwrap_or(0);
    let k = (i + 2) % 3;
    let n = cross(sub(p[(k + 1) % 3], p[k]), sub(p[(k + 2) % 3], p[k]));
    let g = [0, 1, 2].map(|j| (p[0][j] + p[1][j] + p[2][j]) / 3.0);
    Some((p, n, g))
}

fn triangles(indices: &[u32]) -> impl Iterator<Item = (u32, [u32; 3])> + '_ {
    indices.as_chunks::<3>().0.iter().enumerate().map(|(i, t)| (i as u32, *t))
}

/// The box round the positions the triangles use (`None` for none).
fn bounds(positions: &[V3], indices: &[u32]) -> Option<(D3, D3)> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &v in indices {
        if let Some(p) = positions.get(v as usize) {
            for k in 0..3 {
                lo[k] = lo[k].min(f64::from(p[k]));
                hi[k] = hi[k].max(f64::from(p[k]));
            }
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// The step of the central differences for these triangles (see [`STEP_SHARE`] and
/// [`STEP_ULPS`]; 0 for none): the step [`against_field`] judges every face of a mesh with, and
/// the one to give [`judge`] for a face of it.
pub(crate) fn step_for(positions: &[V3], indices: &[u32]) -> f64 {
    let Some((lo, hi)) = bounds(positions, indices) else { return 0.0 };
    let most = (0..3).map(|k| lo[k].abs().max(hi[k].abs())).fold(0.0f64, f64::max);
    (STEP_SHARE * len(sub(hi, lo))).max(STEP_ULPS * f64::from(f32::EPSILON) * most)
}

fn along(c: D3, u: D3, t: f64) -> D3 {
    [c[0] + t * u[0], c[1] + t * u[1], c[2] + t * u[2]]
}

/// Why [`judge`] did not judge a face (the module's documentation: "not judged"), in the order
/// it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unjudged {
    /// A corner's index is past the positions.
    Corner,
    /// The triangle has no area, or its normal is not finite: it faces no way.
    NoArea,
    /// The step of the slope is not a finite number above 0 (a mesh with no extent), or is
    /// under [`STEP_ULPS`] spacings of an `f32` at the centroid's largest coordinate (taken as
    /// [`step_for`] takes them), where a difference across it is rounding.
    NoStep,
    /// The field's slope at the centroid is zero or not finite.
    NoSlopeAtCentroid,
    /// The field is not finite at the centroid or at the crease check's two points (in front
    /// of the face and behind it, along its normal): whether the centroid's slope holds across
    /// the face was not read.
    FieldNotFinite,
    /// At a crease (the centroid's slope does not hold across the face), no crossing of the
    /// surface within the face's longest edge in front or behind, or one each way equally near.
    NoCrossing,
    /// At a crease, the field's slope where the surface crosses the normal is zero or not
    /// finite.
    NoSlopeAtCrossing,
}

/// What a judged face was judged from: the readings [`judge`] made its verdict with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// The triangle's centroid.
    pub centroid: [f64; 3],
    /// Its front's normal, twice its area long (taken across its widest corner).
    pub normal: [f64; 3],
    /// Its area (square metres): half the normal's length.
    pub area: f64,
    /// The field's slope the face was judged by, as central differences: the field a step
    /// either side along each axis, the far side less the near (the gradient times twice the
    /// step).
    pub slope: [f64; 3],
    /// Where along the face's unit normal, from its centroid, the slope was read (metres):
    /// `None` at the centroid; `Some(t)` at a crease, where the surface it lies against crosses
    /// the normal.
    pub crossing: Option<f64>,
    /// The cosine of the angle between the normal and the slope: below 0 is turned.
    pub cos: f64,
    /// That angle (degrees, 0 to 180): over 90 is turned.
    pub degrees: f64,
}

/// One face's verdict against a field ([`judge`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Verdict {
    /// Its front faces the way the field rises (the cosine 0 or above).
    Right(Reading),
    /// Its front faces against it (the cosine below 0).
    Turned(Reading),
    /// Not judged, and why.
    NotJudged(Unjudged),
}

impl Verdict {
    /// Judged and turned.
    pub fn is_turned(&self) -> bool {
        matches!(self, Verdict::Turned(_))
    }

    /// The readings of a judged face (`None` for one not judged).
    pub fn reading(&self) -> Option<&Reading> {
        match self {
            Verdict::Right(r) | Verdict::Turned(r) => Some(r),
            Verdict::NotJudged(_) => None,
        }
    }
}

/// **One triangle against a field** (`field` negative inside): its corners `t` into
/// `positions`, judged with the slope's `step` (a mesh's is [`step_for`] its triangles; what
/// [`against_field`] gives every face). See the module's documentation for the definition: the
/// rule is [`against_field`]'s, which is this over every triangle. Costs nine evaluations of the
/// field (six for the slope, three along the normal), and at a crease at most
/// `2 × WALK_STEPS + 2 × HALVINGS + 6` more (118): two a step of the walk, one each way; the
/// halving of both directions when both cross in the same step; and six for the slope at the
/// crossing.
pub(crate) fn judge(positions: &[V3], t: [u32; 3], step: f64, field: impl Fn(V3) -> f32) -> Verdict {
    let fld = |q: D3| f64::from(field(q.map(|x| x as f32)));
    // The slope at `q`, times twice the step.
    let slope = |q: D3| -> D3 {
        [0, 1, 2].map(|k| {
            let (mut a, mut b) = (q, q);
            a[k] += step;
            b[k] -= step;
            fld(a) - fld(b)
        })
    };
    let Some((p, n, c)) = face(positions, t) else {
        return Verdict::NotJudged(Unjudged::Corner);
    };
    let an = len(n);
    if !(an > 0.0 && an.is_finite()) {
        return Verdict::NotJudged(Unjudged::NoArea);
    }
    // Under STEP_ULPS spacings of an `f32` at the centroid a difference across the step is
    // rounding. [`step_for`]'s step is never under it: its floor is the same expression at the
    // largest coordinate of the box round the corners, and the centroid's coordinates, as
    // computed (sums and a division, each rounded to nearest), are no larger than the corners'.
    let most = c.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    if !(step > 0.0 && step.is_finite()) || step < STEP_ULPS * f64::from(f32::EPSILON) * most {
        return Verdict::NotJudged(Unjudged::NoStep);
    }
    let mut g = slope(c);
    let ag = len(g);
    if !(ag > 0.0 && ag.is_finite()) {
        return Verdict::NotJudged(Unjudged::NoSlopeAtCentroid);
    }
    // Whether the centroid's slope holds a quarter of the face's longest edge in front and
    // behind; where it does not, the slope where the surface crosses the normal.
    let u = n.map(|x| x / an);
    let long = (0..3).map(|k| len(sub(p[(k + 1) % 3], p[k]))).fold(0.0f64, f64::max);
    let d = (CREASE_SHARE * long).max(4.0 * step);
    let f0 = fld(c);
    let rate = dot(u, g) / (2.0 * step);
    let off = (fld(along(c, u, d)) - (f0 + d * rate)).abs() + (fld(along(c, u, -d)) - (f0 - d * rate)).abs();
    if !(f0.is_finite() && off.is_finite()) {
        return Verdict::NotJudged(Unjudged::FieldNotFinite);
    }
    let mut crossing = None;
    if f0 != 0.0 && off > CREASE_BEND * d * ag / (2.0 * step) {
        let Some(t) = nearest_crossing(&fld, c, u, f0, long) else {
            return Verdict::NotJudged(Unjudged::NoCrossing);
        };
        g = slope(along(c, u, t));
        crossing = Some(t);
    }
    let ag = len(g);
    if !(ag > 0.0 && ag.is_finite()) {
        return Verdict::NotJudged(Unjudged::NoSlopeAtCrossing);
    }
    let cos = dot(n, g) / (an * ag);
    let degrees = dmath::acos_f64(cos.clamp(-1.0, 1.0)).to_degrees();
    let r = Reading { centroid: c, normal: n, area: 0.5 * an, slope: g, crossing, cos, degrees };
    if cos < 0.0 { Verdict::Turned(r) } else { Verdict::Right(r) }
}

/// **Every triangle turned against a field** (`field` negative inside): [`judge`] over each
/// triangle, with the step [`step_for`] them. `indices` are triangles, three a triangle, as
/// [`crate::mesh::MeshData`] keeps them (a [`crate::shape::Shape`]'s `tris.as_flattened()`).
/// Costs what [`judge`] costs, a triangle.
pub fn against_field(positions: &[V3], indices: &[u32], field: impl Fn(V3) -> f32) -> Turned {
    let step = step_for(positions, indices);
    let mut out = Turned::new(Truth::Field { step });
    let mut all = Vec::new();
    for (i, t) in triangles(indices) {
        match judge(positions, t, step, &field) {
            Verdict::NotJudged(_) => out.not_judged(i),
            Verdict::Right(_) => out.judged += 1,
            Verdict::Turned(r) => {
                out.judged += 1;
                all.push(TurnedFace { triangle: i, centroid: r.centroid, area: r.area, degrees: r.degrees });
            }
        }
    }
    out.finish(all)
}

/// The nearest `t` within `reach` either way where the field along `c + t u` has another sign
/// than `f0` (its value at `c`): found by steps of `reach / WALK_STEPS`, then halved. `None`
/// when there is none, or one each way equally near.
fn nearest_crossing(fld: &impl Fn(D3) -> f64, c: D3, u: D3, f0: f64, reach: f64) -> Option<f64> {
    let inside = f0 < 0.0;
    let crosses = |t: f64| (fld(along(c, u, t)) < 0.0) != inside;
    let s = reach / WALK_STEPS as f64;
    if !(s > 0.0 && s.is_finite()) {
        return None;
    }
    // The crossing between `a` (same sign as the centroid) and `b` (the other), halved.
    let halve = |mut a: f64, mut b: f64| {
        for _ in 0..HALVINGS {
            let m = 0.5 * (a + b);
            if crosses(m) {
                b = m;
            } else {
                a = m;
            }
        }
        0.5 * (a + b)
    };
    for k in 1..=WALK_STEPS {
        let (fore, back) = (crosses(k as f64 * s), crosses(-(k as f64) * s));
        let tf = fore.then(|| halve((k - 1) as f64 * s, k as f64 * s));
        let tb = back.then(|| halve(-((k - 1) as f64) * s, -(k as f64) * s));
        match (tf, tb) {
            (Some(f), Some(b)) => {
                return match f.total_cmp(&-b) {
                    std::cmp::Ordering::Less => Some(f),
                    std::cmp::Ordering::Greater => Some(b),
                    std::cmp::Ordering::Equal => None,
                };
            }
            (Some(f), None) => return Some(f),
            (None, Some(b)) => return Some(b),
            (None, None) => {}
        }
    }
    None
}

/// One connected piece of a mesh whose faces split into two ways.
struct Piece {
    /// Its faces, in order.
    faces: Vec<u32>,
    /// Its faces with an area: index, centroid, area.
    judged: Vec<(u32, D3, f64)>,
    closed: bool,
    /// Its signed volume with every face going as its first face goes.
    volume: f64,
    /// The area of the faces going each way.
    area: [f64; 2],
    lo: D3,
    hi: D3,
}

/// The winding number of a piece's faces (each as the piece's first face goes) about `q`: the
/// sum of their solid angles over 4π (Van Oosterom and Strackee's formula), ±1 inside a closed
/// piece and 0 outside.
fn winding(positions: &[V3], tris: &[(u32, [u32; 3])], way: &[u8], faces: &[u32], q: D3) -> f64 {
    winding_number(
        q,
        faces.iter().map(|&f| {
            let mut t = tris[f as usize].1;
            if way[f as usize] == 1 {
                t.swap(1, 2);
            }
            t.map(|v| d3(positions[v as usize]))
        }),
    )
}

/// **The crate's one winding number** (NERVUS.md 8a, part 2: shared, not copied): the winding
/// number about `q` of triangles given by their corners as wound, the sum of their signed solid
/// angles over 4π (Van Oosterom and Strackee's formula, with `dmath::atan2_f64`), summed in the
/// order given. An integer for a closed, consistently wound mesh away from it: 1 inside an
/// outward-wound one, 0 outside. [`by_winding`] and `nervus::proximus` both read it.
pub(crate) fn winding_number(q: D3, triangles: impl Iterator<Item = [D3; 3]>) -> f64 {
    let mut sum = 0.0f64;
    for t in triangles {
        let [a, b, c] = t.map(|p| sub(p, q));
        let (la, lb, lc) = (len(a), len(b), len(c));
        let num = dot(a, cross(b, c));
        let den = la * lb * lc + dot(a, b) * lc + dot(a, c) * lb + dot(b, c) * la;
        sum += 2.0 * dmath::atan2_f64(num, den);
    }
    sum / (4.0 * std::f64::consts::PI)
}

/// **Every triangle wound against its piece of the mesh**: see the module's documentation for
/// the definition. `nested` says what a closed piece inside another is ([`Nested`]). Costs a
/// sort of the mesh's edges and a walk of its pieces.
pub fn by_winding(positions: &[V3], indices: &[u32], nested: Nested) -> Turned {
    let mut out = Turned::new(Truth::Winding);
    // Corners joined where their positions are the same.
    let mut keyed: Vec<([u32; 3], u32)> = positions.iter().enumerate().map(|(i, p)| (p.map(|x| (x + 0.0).to_bits()), i as u32)).collect();
    keyed.sort_unstable();
    let mut one = vec![0u32; positions.len()];
    let mut id = 0u32;
    for (n, w) in keyed.iter().enumerate() {
        if n > 0 && keyed[n - 1].0 != w.0 {
            id += 1;
        }
        one[w.1 as usize] = id;
    }
    let tris: Vec<(u32, [u32; 3])> = triangles(indices).collect();
    let count = tris.len();
    // A triangle with a corner out of range or two corners at one place has no winding to
    // compare: not judged, and left out of the pieces.
    let mut usable = vec![true; count];
    let mut edges: Vec<(u32, u32, u32, bool)> = Vec::with_capacity(3 * count);
    for &(i, t) in &tris {
        if t.iter().any(|&v| v as usize >= positions.len()) {
            usable[i as usize] = false;
            continue;
        }
        let v = t.map(|x| one[x as usize]);
        if v[0] == v[1] || v[1] == v[2] || v[2] == v[0] {
            usable[i as usize] = false;
            continue;
        }
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            edges.push((a.min(b), a.max(b), i, a < b));
        }
    }
    edges.sort_unstable();
    // Across each edge shared by exactly two: (other, whether they agree). An edge with one or
    // more than two marks its triangles' piece as open.
    let mut across: Vec<Vec<(u32, bool)>> = vec![Vec::new(); count];
    let mut open = vec![false; count];
    for run in edges.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
        if let [x, y] = run {
            let agree = x.3 != y.3;
            across[x.2 as usize].push((y.2, agree));
            across[y.2 as usize].push((x.2, agree));
        } else {
            for e in run {
                open[e.2 as usize] = true;
            }
        }
    }
    let mut way = vec![u8::MAX; count];
    let mut all = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    for seed in 0..count {
        if !usable[seed] || way[seed] != u8::MAX {
            continue;
        }
        // The piece, each face's way relative to the seed (0 as the seed goes, 1 the other).
        let mut piece = vec![seed as u32];
        way[seed] = 0;
        let (mut at, mut split, mut closed) = (0, true, true);
        while at < piece.len() {
            let f = piece[at] as usize;
            at += 1;
            closed &= !open[f];
            for &(g, agree) in &across[f] {
                let w = way[f] ^ u8::from(!agree);
                if way[g as usize] == u8::MAX {
                    way[g as usize] = w;
                    piece.push(g);
                } else if way[g as usize] != w {
                    split = false;
                }
            }
        }
        piece.sort_unstable();
        if !split {
            for &f in &piece {
                out.not_judged(f);
            }
            continue;
        }
        let mut volume = 0.0f64;
        let mut area = [0.0f64; 2];
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let faces: Vec<(u32, D3, f64)> = piece
            .iter()
            .filter_map(|&f| {
                let (p, n, c) = face(positions, tris[f as usize].1)?;
                let w = way[f as usize] as usize;
                let v = dot(p[0], cross(p[1], p[2]));
                volume += if w == 0 { v } else { -v };
                area[w] += 0.5 * len(n);
                for q in p {
                    for k in 0..3 {
                        lo[k] = lo[k].min(q[k]);
                        hi[k] = hi[k].max(q[k]);
                    }
                }
                Some((f, c, 0.5 * len(n)))
            })
            .collect();
        pieces.push(Piece { faces: piece, judged: faces, closed, volume, area, lo, hi });
    }
    // How many other closed pieces hold each closed piece (`None`: not told).
    let depth: Vec<Option<usize>> = pieces
        .iter()
        .enumerate()
        .map(|(a, pa)| {
            if !pa.closed {
                return Some(0);
            }
            // A point of the piece: the centroid of its widest face.
            let at = pa.judged.iter().max_by(|x, y| x.2.total_cmp(&y.2).then(y.0.cmp(&x.0)))?.1;
            let mut held = 0;
            for (b, pb) in pieces.iter().enumerate() {
                if b == a || !pb.closed || (0..3).any(|k| pa.lo[k] < pb.lo[k] || pa.hi[k] > pb.hi[k]) {
                    continue;
                }
                let w = winding(positions, &tris, &way, &pb.faces, at).abs();
                if w > 0.75 {
                    held += 1;
                } else if w >= 0.25 || !w.is_finite() {
                    return None;
                }
            }
            Some(held)
        })
        .collect();
    for (pc, depth) in pieces.into_iter().zip(depth) {
        let turned_way = match (pc.closed, depth) {
            (true, None) => 2,
            (true, Some(d)) if d > 0 && nested == Nested::Unknown => 2,
            (true, Some(d)) => {
                let v = if d % 2 == 1 { -pc.volume } else { pc.volume };
                if v > 0.0 {
                    1
                } else if v < 0.0 {
                    0
                } else {
                    2
                }
            }
            (false, _) if pc.area[0] > pc.area[1] => 1,
            (false, _) if pc.area[1] > pc.area[0] => 0,
            (false, _) => 2,
        };
        if turned_way == 2 {
            for &f in &pc.faces {
                out.not_judged(f);
            }
            continue;
        }
        out.judged += pc.faces.len();
        for (f, c, a) in pc.judged {
            if way[f as usize] == turned_way {
                all.push(TurnedFace { triangle: f, centroid: c, area: a, degrees: 180.0 });
            }
        }
    }
    for (i, u) in usable.iter().enumerate() {
        if !u {
            out.not_judged(i as u32);
        }
    }
    out.finish(all)
}

#[cfg(test)]
mod tests;
